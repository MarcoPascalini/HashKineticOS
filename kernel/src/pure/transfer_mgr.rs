//! Resilient Transfer Center, per-volume Recycle Bin journal, and File Operation Audit/Undo
//! (`no_std` + `alloc`, zero `unsafe`, zero floats, zero production `.unwrap()`/`panic!`).
//!
//! Covers HKUX-05-06, HKUX-05-07, HKUX-05-16, and HKUX-05-21.

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::crypto::{ct_eq, sha256};
use crate::namespace::{CanonicalObjectId, MetadataLossWarning};

/// Default bounded parallelism for concurrent transfer items.
pub const DEFAULT_MAX_PARALLEL: usize = 4;
/// Default bounded per-item transient retry budget.
pub const DEFAULT_ITEM_MAX_RETRIES: u32 = 3;
/// Default per-user bounded audit/recycle journal capacity.
pub const DEFAULT_JOURNAL_CAP_PER_USER: usize = 256;

/// Per-item conflict resolution policy (HKUX-05-16).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictPolicy {
    Replace,
    KeepBoth,
    Skip,
    Merge,
    Compare,
}

/// Outcome of evaluating a destination name conflict under a [`ConflictPolicy`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConflictResolution {
    Overwrite,
    RenameDestination(String),
    Skip,
    MergeDirectory,
    NeedsCompare {
        same_size: bool,
        same_sha256: Option<bool>,
    },
}

/// Transfer job operation kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferKind {
    Copy,
    Move,
}

/// Error recoverability class: only `Transient` failures are eligible for bounded per-item retry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorClass {
    Transient,
    Permanent,
}

/// Specific transfer error code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferErrorCode {
    TransientIo,
    NetworkInterrupted,
    LockedBusy,
    DiskFull,
    PermissionDenied,
    ReadOnlyDestination,
    SourceNotFound,
    SourceChanged,
    ByteCountMismatch,
    HashMismatch,
    ConflictUnresolved,
    InvalidTransition,
    Cancelled,
    MetadataBlocked,
}

/// Classified transfer failure with recoverability metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferError {
    pub class: ErrorClass,
    pub code: TransferErrorCode,
    pub message: String,
}

impl TransferError {
    pub fn transient(code: TransferErrorCode, message: impl Into<String>) -> Self {
        Self { class: ErrorClass::Transient, code, message: message.into() }
    }

    pub fn permanent(code: TransferErrorCode, message: impl Into<String>) -> Self {
        Self { class: ErrorClass::Permanent, code, message: message.into() }
    }
}

/// Fine-grained durability stage of an individual transfer item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferStage {
    Queued,
    SameVolumeAtomicRename,
    StagingCopy,
    VerifyingHash,
    CommittingAtomic,
    RemovingSource,
    Completed,
    Skipped,
    FailedPartialRetained,
    CancelledPartialRetained,
}

impl TransferStage {
    pub fn is_in_flight(self) -> bool {
        matches!(
            self,
            TransferStage::SameVolumeAtomicRename
                | TransferStage::StagingCopy
                | TransferStage::VerifyingHash
                | TransferStage::CommittingAtomic
                | TransferStage::RemovingSource
        )
    }

    pub fn is_terminal_ok(self) -> bool {
        matches!(self, TransferStage::Completed | TransferStage::Skipped)
    }
}

/// Aggregate lifecycle state of a [`TransferJob`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobState {
    Queued,
    Running,
    Paused,
    Completed,
    PartialCompleted,
    Failed,
    Cancelled,
}

/// Input descriptor for enqueuing one item into a [`TransferJob`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferItemSpec {
    pub source_id: CanonicalObjectId,
    pub source_path: String,
    pub dest_mount_id: u64,
    pub dest_path: String,
    pub total_bytes: u64,
    pub expected_sha256: Option<[u8; 32]>,
    pub conflict_policy: ConflictPolicy,
    pub metadata_warnings: Vec<MetadataLossWarning>,
}

/// Generate a non-colliding sibling path for [`ConflictPolicy::KeepBoth`] or restore conflicts.
pub fn suggest_alternate_path(dest_path: &str, suffix_idx: u32) -> String {
    let sep_pos = dest_path.rfind(['/', '\\']);
    let (dir, name) = match sep_pos {
        Some(pos) => (&dest_path[..=pos], &dest_path[pos + 1..]),
        None => ("", dest_path),
    };
    if let Some(dot) = name.rfind('.') {
        if dot > 0 {
            return format!("{}{} ({}){}", dir, &name[..dot], suffix_idx, &name[dot..]);
        }
    }
    format!("{}{} ({})", dir, name, suffix_idx)
}

/// Evaluate a destination conflict according to `policy`.
pub fn resolve_conflict(
    policy: ConflictPolicy,
    src_size: u64,
    src_hash: Option<[u8; 32]>,
    dest_path: &str,
    dst_size: u64,
    dst_hash: Option<[u8; 32]>,
    is_dir: bool,
) -> ConflictResolution {
    match policy {
        ConflictPolicy::Replace => ConflictResolution::Overwrite,
        ConflictPolicy::KeepBoth => ConflictResolution::RenameDestination(suggest_alternate_path(dest_path, 2)),
        ConflictPolicy::Skip => ConflictResolution::Skip,
        ConflictPolicy::Merge => {
            if is_dir {
                ConflictResolution::MergeDirectory
            } else {
                ConflictResolution::RenameDestination(suggest_alternate_path(dest_path, 2))
            }
        }
        ConflictPolicy::Compare => {
            let same_sha256 = match (src_hash, dst_hash) {
                (Some(a), Some(b)) => Some(ct_eq(&a, &b)),
                _ => None,
            };
            ConflictResolution::NeedsCompare {
                same_size: src_size == dst_size,
                same_sha256,
            }
        }
    }
}

/// Tracked single file/directory item within a transfer job.
/// Uses full `u64` byte counters (no hardcoded tiny quotas; supports >4 GiB / multi-TiB files).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferItem {
    pub item_id: u64,
    pub source_id: CanonicalObjectId,
    pub source_path: String,
    pub dest_mount_id: u64,
    pub dest_path: String,
    pub staged_path: Option<String>,
    pub total_bytes: u64,
    pub transferred_bytes: u64,
    pub expected_sha256: Option<[u8; 32]>,
    pub verified_sha256: Option<[u8; 32]>,
    pub conflict_policy: ConflictPolicy,
    pub stage: TransferStage,
    pub source_removed: bool,
    pub partial_dest_marked: bool,
    pub retry_count: u32,
    pub max_retries: u32,
    pub last_error: Option<TransferError>,
    pub metadata_warnings: Vec<MetadataLossWarning>,
}

impl TransferItem {
    /// True when source and destination reside on the same mounted volume (eligible for atomic rename).
    pub fn is_same_volume(&self) -> bool {
        self.source_id.mount_id == self.dest_mount_id
    }

    /// Integer completion percentage in tenths of a percent (`0..=1000`), safe for >4 GiB files.
    pub fn percent_x10(&self) -> u16 {
        if self.total_bytes == 0 {
            return if self.stage.is_terminal_ok() { 1000 } else { 0 };
        }
        let done = self.transferred_bytes.min(self.total_bytes) as u128;
        let scaled = done.checked_mul(1000).unwrap_or(u128::MAX);
        ((scaled / (self.total_bytes as u128)).min(1000)) as u16
    }

    /// True if this item failed with a transient error and still has retry budget remaining.
    pub fn can_retry(&self) -> bool {
        self.stage == TransferStage::FailedPartialRetained
            && self.retry_count < self.max_retries
            && self
                .last_error
                .as_ref()
                .is_some_and(|e| e.class == ErrorClass::Transient)
    }
}

/// Persistent multi-item transfer job with integer byte/file progress and ETA.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferJob {
    pub job_id: u64,
    pub owner_uid: u32,
    pub kind: TransferKind,
    pub state: JobState,
    pub items: Vec<TransferItem>,
    pub speed_bps: u64,
    pub created_tick: u64,
    pub updated_tick: u64,
}

impl TransferJob {
    pub fn total_bytes(&self) -> u64 {
        self.items.iter().fold(0u64, |acc, it| acc.saturating_add(it.total_bytes))
    }

    pub fn done_bytes(&self) -> u64 {
        self.items
            .iter()
            .fold(0u64, |acc, it| acc.saturating_add(it.transferred_bytes.min(it.total_bytes)))
    }

    pub fn total_files(&self) -> usize {
        self.items.len()
    }

    pub fn completed_files(&self) -> usize {
        self.items.iter().filter(|it| it.stage.is_terminal_ok()).count()
    }

    pub fn failed_files(&self) -> usize {
        self.items
            .iter()
            .filter(|it| it.stage == TransferStage::FailedPartialRetained)
            .count()
    }

    pub fn percent_x10(&self) -> u16 {
        let total = self.total_bytes();
        if total == 0 {
            return if self.state == JobState::Completed { 1000 } else { 0 };
        }
        let done = self.done_bytes().min(total) as u128;
        let scaled = done.checked_mul(1000).unwrap_or(u128::MAX);
        ((scaled / (total as u128)).min(1000)) as u16
    }

    /// Integer ceiling ETA in seconds (`None` when paused/not running or speed is 0).
    pub fn eta_seconds(&self) -> Option<u64> {
        if self.state == JobState::Completed {
            return Some(0);
        }
        if self.state != JobState::Running || self.speed_bps == 0 {
            return None;
        }
        let rem = self.total_bytes().saturating_sub(self.done_bytes());
        if rem == 0 {
            return Some(0);
        }
        let spd = self.speed_bps as u128;
        let num = (rem as u128).saturating_add(spd.saturating_sub(1));
        Some((num / spd).min(u64::MAX as u128) as u64)
    }

    /// IDs of failed items eligible for bounded transient retry (never completed or permanent errors).
    pub fn retryable_failed_items(&self) -> Vec<u64> {
        self.items
            .iter()
            .filter(|it| it.can_retry())
            .map(|it| it.item_id)
            .collect()
    }

    fn recompute_state(&mut self) {
        if self.state == JobState::Cancelled {
            return;
        }
        if self.items.is_empty() {
            self.state = JobState::Completed;
            return;
        }
        let any_active = self
            .items
            .iter()
            .any(|it| it.stage == TransferStage::Queued || it.stage.is_in_flight());
        if any_active {
            if self.state != JobState::Paused && self.state != JobState::Queued {
                self.state = JobState::Running;
            }
            return;
        }
        let ok = self.completed_files();
        let failed = self.failed_files();
        self.speed_bps = 0;
        if failed == 0 && ok == self.items.len() {
            self.state = JobState::Completed;
        } else if ok > 0 && failed > 0 {
            self.state = JobState::PartialCompleted;
        } else if failed > 0 {
            self.state = JobState::Failed;
        } else {
            self.state = JobState::Cancelled;
        }
    }
}

/// Deterministic fault injection hook for testing mid-transfer failures & rollback invariants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InjectedFault {
    None,
    MidCopyTransient { fail_at_bytes: u64 },
    MidCopyDiskFull { fail_at_bytes: u64 },
    CorruptStagedByte,
    CommitError,
}

/// Persistent Transfer Center managing bounded-parallelism copy/move jobs.
#[derive(Clone, Debug)]
pub struct TransferCenter {
    max_parallel: usize,
    next_job_id: u64,
    next_item_id: u64,
    jobs: Vec<TransferJob>,
}

impl TransferCenter {
    pub fn new(max_parallel: usize) -> Self {
        Self {
            max_parallel: max_parallel.max(1),
            next_job_id: 1,
            next_item_id: 1,
            jobs: Vec::new(),
        }
    }

    pub fn max_parallel(&self) -> usize {
        self.max_parallel
    }

    pub fn jobs(&self) -> &[TransferJob] {
        &self.jobs
    }

    pub fn job(&self, job_id: u64) -> Option<&TransferJob> {
        self.jobs.iter().find(|j| j.job_id == job_id)
    }

    pub fn active_in_flight_items(&self) -> usize {
        self.jobs
            .iter()
            .filter(|j| j.state == JobState::Running)
            .flat_map(|j| j.items.iter())
            .filter(|it| it.stage.is_in_flight())
            .count()
    }

    /// Enqueue a new persistent transfer job. Returns its stable `job_id`.
    pub fn enqueue_job(
        &mut self,
        owner_uid: u32,
        kind: TransferKind,
        specs: Vec<TransferItemSpec>,
        now_tick: u64,
    ) -> u64 {
        let job_id = self.next_job_id;
        self.next_job_id = self.next_job_id.saturating_add(1);
        let mut items = Vec::with_capacity(specs.len());
        for s in specs {
            let item_id = self.next_item_id;
            self.next_item_id = self.next_item_id.saturating_add(1);
            items.push(TransferItem {
                item_id,
                source_id: s.source_id,
                source_path: s.source_path,
                dest_mount_id: s.dest_mount_id,
                dest_path: s.dest_path,
                staged_path: None,
                total_bytes: s.total_bytes,
                transferred_bytes: 0,
                expected_sha256: s.expected_sha256,
                verified_sha256: None,
                conflict_policy: s.conflict_policy,
                stage: TransferStage::Queued,
                source_removed: false,
                partial_dest_marked: false,
                retry_count: 0,
                max_retries: DEFAULT_ITEM_MAX_RETRIES,
                last_error: None,
                metadata_warnings: s.metadata_warnings,
            });
        }
        let state = if items.is_empty() { JobState::Completed } else { JobState::Queued };
        self.jobs.push(TransferJob {
            job_id,
            owner_uid,
            kind,
            state,
            items,
            speed_bps: 0,
            created_tick: now_tick,
            updated_tick: now_tick,
        });
        job_id
    }

    /// Schedule queued items across non-paused jobs up to `max_parallel` in-flight items.
    /// Returns `(job_id, item_id)` pairs started in this scheduling step.
    pub fn schedule_next(&mut self, now_tick: u64) -> Vec<(u64, u64)> {
        let mut in_flight = self.active_in_flight_items();
        let mut started = Vec::new();
        for job in &mut self.jobs {
            if in_flight >= self.max_parallel {
                break;
            }
            if !matches!(job.state, JobState::Queued | JobState::Running) {
                continue;
            }
            let kind = job.kind;
            for item in &mut job.items {
                if in_flight >= self.max_parallel {
                    break;
                }
                if item.stage == TransferStage::Queued {
                    if kind == TransferKind::Move && item.is_same_volume() {
                        item.stage = TransferStage::SameVolumeAtomicRename;
                        item.staged_path = None;
                    } else {
                        item.stage = TransferStage::StagingCopy;
                        item.staged_path = Some(format!("{}.hkos-part.{}", item.dest_path, item.item_id));
                    }
                    item.partial_dest_marked = false;
                    item.last_error = None;
                    job.state = JobState::Running;
                    job.updated_tick = now_tick;
                    in_flight = in_flight.saturating_add(1);
                    started.push((job.job_id, item.item_id));
                }
            }
        }
        started
    }

    pub fn pause_job(&mut self, job_id: u64, now_tick: u64) -> bool {
        let Some(job) = self.jobs.iter_mut().find(|j| j.job_id == job_id) else {
            return false;
        };
        if !matches!(job.state, JobState::Running | JobState::Queued) {
            return false;
        }
        job.state = JobState::Paused;
        job.speed_bps = 0;
        job.updated_tick = now_tick;
        true
    }

    pub fn resume_job(&mut self, job_id: u64, now_tick: u64) -> bool {
        let Some(job) = self.jobs.iter_mut().find(|j| j.job_id == job_id) else {
            return false;
        };
        if job.state != JobState::Paused {
            return false;
        }
        let has_in_flight = job.items.iter().any(|it| it.stage.is_in_flight());
        job.state = if has_in_flight { JobState::Running } else { JobState::Queued };
        job.updated_tick = now_tick;
        true
    }

    /// Cancel a job; retains every source file and explicitly marks partial destinations.
    pub fn cancel_job(&mut self, job_id: u64, now_tick: u64) -> bool {
        let Some(job) = self.jobs.iter_mut().find(|j| j.job_id == job_id) else {
            return false;
        };
        if matches!(job.state, JobState::Completed | JobState::Cancelled) {
            return false;
        }
        for item in &mut job.items {
            if item.stage == TransferStage::Queued || item.stage.is_in_flight() {
                if item.staged_path.is_some() && item.transferred_bytes > 0 {
                    item.partial_dest_marked = true;
                }
                item.stage = TransferStage::CancelledPartialRetained;
                item.last_error = Some(TransferError::permanent(
                    TransferErrorCode::Cancelled,
                    "transfer cancelled by user; source retained",
                ));
            }
        }
        job.state = JobState::Cancelled;
        job.speed_bps = 0;
        job.updated_tick = now_tick;
        true
    }
}

impl TransferCenter {
    fn find_item_mut(&mut self, job_id: u64, item_id: u64) -> Option<(&mut TransferJob, usize)> {
        let job = self.jobs.iter_mut().find(|j| j.job_id == job_id)?;
        let idx = job.items.iter().position(|it| it.item_id == item_id)?;
        Some((job, idx))
    }

    /// Advance staged byte progress for a running item (supports full `u64` >4 GiB counts).
    pub fn advance_item_bytes(
        &mut self,
        job_id: u64,
        item_id: u64,
        transferred_bytes: u64,
        speed_bps: u64,
        now_tick: u64,
    ) -> Result<(), TransferError> {
        let (job, idx) = self.find_item_mut(job_id, item_id).ok_or_else(|| {
            TransferError::permanent(TransferErrorCode::InvalidTransition, "unknown job or item")
        })?;
        if job.state != JobState::Running {
            return Err(TransferError::permanent(TransferErrorCode::InvalidTransition, "job is not running"));
        }
        let item = &mut job.items[idx];
        if item.stage != TransferStage::StagingCopy {
            return Err(TransferError::permanent(TransferErrorCode::InvalidTransition, "item not in StagingCopy"));
        }
        item.transferred_bytes = transferred_bytes.min(item.total_bytes);
        job.speed_bps = speed_bps;
        job.updated_tick = now_tick;
        Ok(())
    }

    /// Complete a same-volume move via atomic rename (no cross-volume staging required).
    pub fn confirm_atomic_rename(
        &mut self,
        job_id: u64,
        item_id: u64,
        now_tick: u64,
    ) -> Result<(), TransferError> {
        let (job, idx) = self.find_item_mut(job_id, item_id).ok_or_else(|| {
            TransferError::permanent(TransferErrorCode::InvalidTransition, "unknown job or item")
        })?;
        let item = &mut job.items[idx];
        if item.stage != TransferStage::SameVolumeAtomicRename || !item.is_same_volume() {
            return Err(TransferError::permanent(
                TransferErrorCode::InvalidTransition,
                "atomic rename only permitted for same-volume moves",
            ));
        }
        item.transferred_bytes = item.total_bytes;
        item.source_removed = true;
        item.stage = TransferStage::Completed;
        job.updated_tick = now_tick;
        job.recompute_state();
        Ok(())
    }

    /// Verify staged byte count and SHA-256 digest before atomic commit.
    /// On any mismatch, fails the item, marks the partial destination, and NEVER removes the source.
    pub fn verify_and_commit_item(
        &mut self,
        job_id: u64,
        item_id: u64,
        observed_bytes: u64,
        staged_sha256: [u8; 32],
        expected_sha256: [u8; 32],
        now_tick: u64,
    ) -> Result<TransferStage, TransferError> {
        let (job, idx) = self.find_item_mut(job_id, item_id).ok_or_else(|| {
            TransferError::permanent(TransferErrorCode::InvalidTransition, "unknown job or item")
        })?;
        let kind = job.kind;
        let item = &mut job.items[idx];
        if item.stage != TransferStage::StagingCopy {
            return Err(TransferError::permanent(
                TransferErrorCode::InvalidTransition,
                "item must finish StagingCopy before verification",
            ));
        }
        item.stage = TransferStage::VerifyingHash;
        if observed_bytes != item.total_bytes {
            let err = TransferError::transient(
                TransferErrorCode::ByteCountMismatch,
                format!("staged bytes {} != expected {}", observed_bytes, item.total_bytes),
            );
            item.partial_dest_marked = true;
            item.source_removed = false;
            item.stage = TransferStage::FailedPartialRetained;
            item.last_error = Some(err.clone());
            job.updated_tick = now_tick;
            job.recompute_state();
            return Err(err);
        }
        if !ct_eq(&staged_sha256, &expected_sha256) {
            let err = TransferError::transient(
                TransferErrorCode::HashMismatch,
                "staged SHA-256 digest mismatch; source retained and partial destination marked",
            );
            item.partial_dest_marked = true;
            item.source_removed = false;
            item.stage = TransferStage::FailedPartialRetained;
            item.last_error = Some(err.clone());
            job.updated_tick = now_tick;
            job.recompute_state();
            return Err(err);
        }
        item.transferred_bytes = observed_bytes;
        item.expected_sha256 = Some(expected_sha256);
        item.verified_sha256 = Some(staged_sha256);
        item.stage = TransferStage::CommittingAtomic;
        item.partial_dest_marked = false;
        item.stage = match kind {
            TransferKind::Copy => TransferStage::Completed,
            TransferKind::Move => TransferStage::RemovingSource,
        };
        let next = item.stage;
        job.updated_tick = now_tick;
        job.recompute_state();
        Ok(next)
    }

    /// Confirm source removal for a cross-volume move ONLY after byte-count & SHA-256 verification succeeded.
    pub fn confirm_source_removed(
        &mut self,
        job_id: u64,
        item_id: u64,
        now_tick: u64,
    ) -> Result<(), TransferError> {
        let (job, idx) = self.find_item_mut(job_id, item_id).ok_or_else(|| {
            TransferError::permanent(TransferErrorCode::InvalidTransition, "unknown job or item")
        })?;
        let item = &mut job.items[idx];
        if item.stage != TransferStage::RemovingSource
            || item.verified_sha256.is_none()
            || item.transferred_bytes != item.total_bytes
        {
            return Err(TransferError::permanent(
                TransferErrorCode::InvalidTransition,
                "refusing source removal before verified atomic commit",
            ));
        }
        item.source_removed = true;
        item.stage = TransferStage::Completed;
        job.updated_tick = now_tick;
        job.recompute_state();
        Ok(())
    }

    /// Fail an individual item; retains source, marks partial destination, and isolates failure from sibling items.
    pub fn fail_item(
        &mut self,
        job_id: u64,
        item_id: u64,
        err: TransferError,
        now_tick: u64,
    ) -> bool {
        let Some((job, idx)) = self.find_item_mut(job_id, item_id) else {
            return false;
        };
        let item = &mut job.items[idx];
        if item.stage.is_terminal_ok() {
            return false;
        }
        item.source_removed = false;
        if item.staged_path.is_some() {
            item.partial_dest_marked = true;
        }
        item.stage = TransferStage::FailedPartialRetained;
        item.last_error = Some(err);
        job.updated_tick = now_tick;
        job.recompute_state();
        true
    }

    /// Retry ONLY failed items in `job_id` whose error is `Transient` and within retry budget.
    /// Completed items and `Permanent` failures are untouched.
    pub fn retry_failed_items(&mut self, job_id: u64, now_tick: u64) -> Vec<u64> {
        let Some(job) = self.jobs.iter_mut().find(|j| j.job_id == job_id) else {
            return Vec::new();
        };
        let mut retried = Vec::new();
        for item in &mut job.items {
            if item.can_retry() {
                item.retry_count = item.retry_count.saturating_add(1);
                item.transferred_bytes = 0;
                item.verified_sha256 = None;
                item.partial_dest_marked = false;
                item.last_error = None;
                item.stage = TransferStage::Queued;
                retried.push(item.item_id);
            }
        }
        if !retried.is_empty() {
            job.state = JobState::Queued;
            job.updated_tick = now_tick;
        }
        retried
    }

    /// Deterministic end-to-end helper exercising staged copy -> SHA-256 verification -> atomic commit
    /// -> post-verify source removal with optional injected fault.
    pub fn execute_staged_bytes(
        &mut self,
        job_id: u64,
        item_id: u64,
        source_bytes: &[u8],
        fault: InjectedFault,
        now_tick: u64,
    ) -> Result<Vec<u8>, TransferError> {
        let expected_hash = sha256(source_bytes);
        match fault {
            InjectedFault::MidCopyTransient { fail_at_bytes } => {
                let partial = fail_at_bytes.min(source_bytes.len() as u64);
                let _ = self.advance_item_bytes(job_id, item_id, partial, 1024, now_tick);
                let err = TransferError::transient(
                    TransferErrorCode::TransientIo,
                    "injected mid-transfer transient I/O error",
                );
                self.fail_item(job_id, item_id, err.clone(), now_tick);
                return Err(err);
            }
            InjectedFault::MidCopyDiskFull { fail_at_bytes } => {
                let partial = fail_at_bytes.min(source_bytes.len() as u64);
                let _ = self.advance_item_bytes(job_id, item_id, partial, 1024, now_tick);
                let err = TransferError::permanent(
                    TransferErrorCode::DiskFull,
                    "injected destination disk full error",
                );
                self.fail_item(job_id, item_id, err.clone(), now_tick);
                return Err(err);
            }
            _ => {}
        }

        let mut staged = source_bytes.to_vec();
        self.advance_item_bytes(job_id, item_id, staged.len() as u64, 4096, now_tick)?;
        if matches!(fault, InjectedFault::CorruptStagedByte) && !staged.is_empty() {
            staged[0] ^= 0xFF;
        }
        let staged_hash = sha256(&staged);
        let stage = self.verify_and_commit_item(
            job_id,
            item_id,
            staged.len() as u64,
            staged_hash,
            expected_hash,
            now_tick,
        )?;
        if matches!(fault, InjectedFault::CommitError) {
            let err = TransferError::transient(
                TransferErrorCode::TransientIo,
                "injected commit error before source removal",
            );
            // Roll back item to FailedPartialRetained; source is still untouched!
            if let Some((job, idx)) = self.find_item_mut(job_id, item_id) {
                job.items[idx].stage = TransferStage::FailedPartialRetained;
                job.items[idx].source_removed = false;
                job.items[idx].partial_dest_marked = true;
                job.items[idx].last_error = Some(err.clone());
                job.recompute_state();
            }
            return Err(err);
        }
        if stage == TransferStage::RemovingSource {
            self.confirm_source_removed(job_id, item_id, now_tick)?;
        }
        Ok(staged)
    }
}

impl TransferCenter {
    /// Persist recoverable jobs as a bounded line-oriented v1 text record.
    pub fn serialize_queue(&self) -> String {
        let mut out = format!("# HKOS TransferQueue v1 max_parallel={}\n", self.max_parallel);
        for job in &self.jobs {
            let kind = match job.kind { TransferKind::Copy => "copy", TransferKind::Move => "move" };
            let state = match job.state {
                JobState::Queued | JobState::Running => "queued",
                JobState::Paused => "paused",
                JobState::Completed => "completed",
                JobState::PartialCompleted => "partial",
                JobState::Failed => "failed",
                JobState::Cancelled => "cancelled",
            };
            out.push_str(&format!(
                "JOB {} {} {} {} {}\n",
                job.job_id, job.owner_uid, kind, state, job.created_tick
            ));
            for it in &job.items {
                let pol = match it.conflict_policy {
                    ConflictPolicy::Replace => "replace",
                    ConflictPolicy::KeepBoth => "keepboth",
                    ConflictPolicy::Skip => "skip",
                    ConflictPolicy::Merge => "merge",
                    ConflictPolicy::Compare => "compare",
                };
                let st = if it.stage.is_terminal_ok() { "done" } else { "pending" };
                out.push_str(&format!(
                    "ITEM {} {} {} {} {} {} {} {} {} {}\n",
                    it.item_id,
                    it.source_id.mount_id,
                    it.source_id.object_id,
                    it.dest_mount_id,
                    it.total_bytes,
                    pol,
                    st,
                    it.retry_count,
                    it.source_path,
                    it.dest_path
                ));
            }
        }
        out
    }

    /// Restore a persisted queue across restarts; in-flight items safely resume from `Queued`.
    pub fn deserialize_queue(text: &str) -> Self {
        let mut center = Self::new(DEFAULT_MAX_PARALLEL);
        for line in text.lines().take(4096) {
            if let Some(hdr) = line.strip_prefix("# HKOS TransferQueue v1 max_parallel=") {
                if let Ok(mp) = hdr.trim().parse::<usize>() {
                    center.max_parallel = mp.max(1);
                }
                continue;
            }
            let parts: Vec<&str> = line.split(' ').collect();
            if parts.first() == Some(&"JOB") && parts.len() >= 6 {
                let (Ok(job_id), Ok(uid), Ok(created)) = (
                    parts[1].parse::<u64>(),
                    parts[2].parse::<u32>(),
                    parts[5].parse::<u64>(),
                ) else {
                    continue;
                };
                let kind = if parts[3] == "move" { TransferKind::Move } else { TransferKind::Copy };
                let state = match parts[4] {
                    "paused" => JobState::Paused,
                    "completed" => JobState::Completed,
                    "partial" => JobState::PartialCompleted,
                    "failed" => JobState::Failed,
                    "cancelled" => JobState::Cancelled,
                    _ => JobState::Queued,
                };
                center.next_job_id = center.next_job_id.max(job_id.saturating_add(1));
                center.jobs.push(TransferJob {
                    job_id,
                    owner_uid: uid,
                    kind,
                    state,
                    items: Vec::new(),
                    speed_bps: 0,
                    created_tick: created,
                    updated_tick: created,
                });
            } else if parts.first() == Some(&"ITEM") && parts.len() >= 11 {
                let Some(job) = center.jobs.last_mut() else { continue };
                let (Ok(item_id), Ok(sm), Ok(so), Ok(dm), Ok(total), Ok(retries)) = (
                    parts[1].parse::<u64>(),
                    parts[2].parse::<u64>(),
                    parts[3].parse::<u64>(),
                    parts[4].parse::<u64>(),
                    parts[5].parse::<u64>(),
                    parts[8].parse::<u32>(),
                ) else {
                    continue;
                };
                let conflict_policy = match parts[6] {
                    "replace" => ConflictPolicy::Replace,
                    "keepboth" => ConflictPolicy::KeepBoth,
                    "skip" => ConflictPolicy::Skip,
                    "merge" => ConflictPolicy::Merge,
                    _ => ConflictPolicy::Compare,
                };
                let done = parts[7] == "done";
                center.next_item_id = center.next_item_id.max(item_id.saturating_add(1));
                job.items.push(TransferItem {
                    item_id,
                    source_id: CanonicalObjectId { mount_id: sm, object_id: so },
                    source_path: parts[9].to_string(),
                    dest_mount_id: dm,
                    dest_path: parts[10].to_string(),
                    staged_path: None,
                    total_bytes: total,
                    transferred_bytes: if done { total } else { 0 },
                    expected_sha256: None,
                    verified_sha256: None,
                    conflict_policy,
                    stage: if done { TransferStage::Completed } else { TransferStage::Queued },
                    source_removed: done && job.kind == TransferKind::Move,
                    partial_dest_marked: false,
                    retry_count: retries,
                    max_retries: DEFAULT_ITEM_MAX_RETRIES,
                    last_error: None,
                    metadata_warnings: Vec::new(),
                });
            }
        }
        center
    }
}

/// Kind of filesystem mutation recorded in [`FileOpAudit`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileOpKind {
    Create,
    Rename,
    Move,
    Copy,
    Recycle,
    Restore,
    PermanentDelete,
    MetadataChange,
}

/// Honest reversibility classification; never promises undo when data is absent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reversibility {
    Reversible,
    Irreversible(&'static str),
}

/// Bounded per-user, per-volume file operation audit entry (HKUX-05-21).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditEntry {
    pub entry_id: u64,
    pub owner_uid: u32,
    pub mount_id: u64,
    pub kind: FileOpKind,
    pub affected_objects: Vec<CanonicalObjectId>,
    pub source_path: String,
    pub dest_path: Option<String>,
    pub before_sha256: Option<[u8; 32]>,
    pub after_sha256: Option<[u8; 32]>,
    pub timestamp_tick: u64,
    pub reversibility: Reversibility,
    pub linked_recycle_id: Option<u64>,
    pub undone: bool,
}

/// Executable undo/compensation plan generated from an [`AuditEntry`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UndoPlan {
    RenameBack {
        object_id: CanonicalObjectId,
        from_path: String,
        to_path: String,
    },
    MoveBack {
        object_id: CanonicalObjectId,
        from_path: String,
        to_path: String,
        expected_sha256: Option<[u8; 32]>,
    },
    RestoreRecycled {
        recycle_id: u64,
        object_id: CanonicalObjectId,
        to_path: String,
    },
}

/// Reason an undo or audit query was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UndoError {
    NotFound,
    PermissionDenied,
    AlreadyUndone,
    Irreversible(&'static str),
    VolumeMissing(u64),
    NameConflict {
        target_path: String,
        suggested_alternate: String,
    },
}

/// Per-user, per-volume bounded file operation audit journal with undo planning.
#[derive(Clone, Debug)]
pub struct FileOpAudit {
    max_per_user: usize,
    next_entry_id: u64,
    entries: Vec<AuditEntry>,
}

impl FileOpAudit {
    pub fn new(max_per_user: usize) -> Self {
        Self {
            max_per_user: max_per_user.max(1),
            next_entry_id: 1,
            entries: Vec::new(),
        }
    }

    /// Record a file operation for `owner_uid`, evicting only that user's oldest entry if over cap.
    #[allow(clippy::too_many_arguments)]
    pub fn record(
        &mut self,
        owner_uid: u32,
        mount_id: u64,
        kind: FileOpKind,
        affected_objects: Vec<CanonicalObjectId>,
        source_path: &str,
        dest_path: Option<&str>,
        before_sha256: Option<[u8; 32]>,
        after_sha256: Option<[u8; 32]>,
        linked_recycle_id: Option<u64>,
        timestamp_tick: u64,
    ) -> u64 {
        let user_count = self.entries.iter().filter(|e| e.owner_uid == owner_uid).count();
        if user_count >= self.max_per_user {
            if let Some(oldest_pos) = self.entries.iter().position(|e| e.owner_uid == owner_uid) {
                self.entries.remove(oldest_pos);
            }
        }
        let reversibility = match kind {
            FileOpKind::Rename | FileOpKind::Move => Reversibility::Reversible,
            FileOpKind::Recycle if linked_recycle_id.is_some() => Reversibility::Reversible,
            FileOpKind::PermanentDelete => {
                Reversibility::Irreversible("permanent delete: data absent")
            }
            FileOpKind::Recycle => {
                Reversibility::Irreversible("recycle record unavailable")
            }
            FileOpKind::Create | FileOpKind::Copy | FileOpKind::Restore | FileOpKind::MetadataChange => {
                Reversibility::Irreversible("no automatic rollback snapshot recorded")
            }
        };
        let entry_id = self.next_entry_id;
        self.next_entry_id = self.next_entry_id.saturating_add(1);
        self.entries.push(AuditEntry {
            entry_id,
            owner_uid,
            mount_id,
            kind,
            affected_objects,
            source_path: source_path.to_string(),
            dest_path: dest_path.map(String::from),
            before_sha256,
            after_sha256,
            timestamp_tick,
            reversibility,
            linked_recycle_id,
            undone: false,
        });
        entry_id
    }

    pub fn entries_for_user(&self, caller_uid: u32, target_uid: u32) -> Result<Vec<&AuditEntry>, UndoError> {
        if caller_uid != 0 && caller_uid != target_uid {
            return Err(UndoError::PermissionDenied);
        }
        Ok(self.entries.iter().filter(|e| e.owner_uid == target_uid).collect())
    }

    pub fn purge_user_history(&mut self, caller_uid: u32, target_uid: u32) -> Result<usize, UndoError> {
        if caller_uid != 0 && caller_uid != target_uid {
            return Err(UndoError::PermissionDenied);
        }
        let before = self.entries.len();
        self.entries.retain(|e| e.owner_uid != target_uid);
        Ok(before.saturating_sub(self.entries.len()))
    }

    /// Build a verified undo plan for `entry_id`, explicitly surfacing irreversibility,
    /// missing volumes, permission denial, and destination name conflicts.
    pub fn plan_undo(
        &self,
        caller_uid: u32,
        entry_id: u64,
        mounted_volumes: &[u64],
        occupied_paths: &[&str],
    ) -> Result<UndoPlan, UndoError> {
        let entry = self
            .entries
            .iter()
            .find(|e| e.entry_id == entry_id)
            .ok_or(UndoError::NotFound)?;
        if caller_uid != 0 && caller_uid != entry.owner_uid {
            return Err(UndoError::PermissionDenied);
        }
        if entry.undone {
            return Err(UndoError::AlreadyUndone);
        }
        if let Reversibility::Irreversible(reason) = entry.reversibility {
            return Err(UndoError::Irreversible(reason));
        }
        if !mounted_volumes.contains(&entry.mount_id) {
            return Err(UndoError::VolumeMissing(entry.mount_id));
        }
        let Some(&obj) = entry.affected_objects.first() else {
            return Err(UndoError::Irreversible("no canonical object identity recorded"));
        };
        if !mounted_volumes.contains(&obj.mount_id) {
            return Err(UndoError::VolumeMissing(obj.mount_id));
        }
        if occupied_paths.iter().any(|&p| p == entry.source_path) {
            return Err(UndoError::NameConflict {
                target_path: entry.source_path.clone(),
                suggested_alternate: suggest_alternate_path(&entry.source_path, 2),
            });
        }
        match entry.kind {
            FileOpKind::Rename => {
                let from = entry.dest_path.clone().ok_or(UndoError::Irreversible("missing renamed path"))?;
                Ok(UndoPlan::RenameBack {
                    object_id: obj,
                    from_path: from,
                    to_path: entry.source_path.clone(),
                })
            }
            FileOpKind::Move => {
                let from = entry.dest_path.clone().ok_or(UndoError::Irreversible("missing destination path"))?;
                Ok(UndoPlan::MoveBack {
                    object_id: obj,
                    from_path: from,
                    to_path: entry.source_path.clone(),
                    expected_sha256: entry.after_sha256.or(entry.before_sha256),
                })
            }
            FileOpKind::Recycle => {
                let rid = entry
                    .linked_recycle_id
                    .ok_or(UndoError::Irreversible("recycle entry absent"))?;
                Ok(UndoPlan::RestoreRecycled {
                    recycle_id: rid,
                    object_id: obj,
                    to_path: entry.source_path.clone(),
                })
            }
            _ => Err(UndoError::Irreversible("operation is not reversible")),
        }
    }

    pub fn mark_undone(&mut self, caller_uid: u32, entry_id: u64) -> Result<(), UndoError> {
        let entry = self
            .entries
            .iter_mut()
            .find(|e| e.entry_id == entry_id)
            .ok_or(UndoError::NotFound)?;
        if caller_uid != 0 && caller_uid != entry.owner_uid {
            return Err(UndoError::PermissionDenied);
        }
        if entry.undone {
            return Err(UndoError::AlreadyUndone);
        }
        entry.undone = true;
        Ok(())
    }
}

/// Entry stored inside the per-user, per-volume Recycle Bin journal (HKUX-05-07).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecycleEntry {
    pub recycle_id: u64,
    pub owner_uid: u32,
    pub volume_mount_id: u64,
    pub object_id: CanonicalObjectId,
    pub original_path: String,
    pub recycle_path: String,
    pub size_bytes: u64,
    pub sha256: Option<[u8; 32]>,
    pub deleted_tick: u64,
}

/// Result of attempting to restore an item from [`RecycleJournal`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RestoreOutcome {
    Restored {
        object_id: CanonicalObjectId,
        restored_path: String,
        expected_sha256: Option<[u8; 32]>,
    },
    NameConflict {
        original_path: String,
        suggested_alternate: String,
    },
    VolumeMissing(u64),
    PermissionDenied,
    NotFound,
}

/// Per-user, per-volume bounded Recycle Bin journal with safe restore and honest permanent delete.
#[derive(Clone, Debug)]
pub struct RecycleJournal {
    max_per_user: usize,
    next_recycle_id: u64,
    entries: Vec<RecycleEntry>,
}

impl RecycleJournal {
    pub fn new(max_per_user: usize) -> Self {
        Self {
            max_per_user: max_per_user.max(1),
            next_recycle_id: 1,
            entries: Vec::new(),
        }
    }

    pub fn entries(&self) -> &[RecycleEntry] {
        &self.entries
    }

    /// Move an object into the per-volume Recycle Bin and record a reversible audit entry.
    #[allow(clippy::too_many_arguments)]
    pub fn recycle(
        &mut self,
        audit: &mut FileOpAudit,
        owner_uid: u32,
        object_id: CanonicalObjectId,
        original_path: &str,
        size_bytes: u64,
        content_sha256: Option<[u8; 32]>,
        now_tick: u64,
    ) -> (u64, u64) {
        let user_count = self.entries.iter().filter(|e| e.owner_uid == owner_uid).count();
        if user_count >= self.max_per_user {
            if let Some(pos) = self.entries.iter().position(|e| e.owner_uid == owner_uid) {
                self.entries.remove(pos);
            }
        }
        let recycle_id = self.next_recycle_id;
        self.next_recycle_id = self.next_recycle_id.saturating_add(1);
        let recycle_path = format!("/.hkos-recycle/vol-{}/uid-{}/{}", object_id.mount_id, owner_uid, recycle_id);
        self.entries.push(RecycleEntry {
            recycle_id,
            owner_uid,
            volume_mount_id: object_id.mount_id,
            object_id,
            original_path: original_path.to_string(),
            recycle_path: recycle_path.clone(),
            size_bytes,
            sha256: content_sha256,
            deleted_tick: now_tick,
        });
        let audit_id = audit.record(
            owner_uid,
            object_id.mount_id,
            FileOpKind::Recycle,
            vec![object_id],
            original_path,
            Some(&recycle_path),
            content_sha256,
            content_sha256,
            Some(recycle_id),
            now_tick,
        );
        (recycle_id, audit_id)
    }

    /// Permanently delete an item (optionally purging a recycled entry) and record an `Irreversible` audit entry.
    pub fn permanent_delete(
        &mut self,
        audit: &mut FileOpAudit,
        owner_uid: u32,
        object_id: CanonicalObjectId,
        path: &str,
        before_sha256: Option<[u8; 32]>,
        now_tick: u64,
    ) -> u64 {
        self.entries
            .retain(|e| !(e.owner_uid == owner_uid && e.object_id == object_id));
        audit.record(
            owner_uid,
            object_id.mount_id,
            FileOpKind::PermanentDelete,
            vec![object_id],
            path,
            None,
            before_sha256,
            None,
            None,
            now_tick,
        )
    }

    /// Restore a recycled item to its original path or `alternate_path`, handling missing volumes and conflicts.
    pub fn restore(
        &mut self,
        caller_uid: u32,
        recycle_id: u64,
        mounted_volumes: &[u64],
        occupied_paths: &[&str],
        alternate_path: Option<&str>,
    ) -> RestoreOutcome {
        let Some(pos) = self.entries.iter().position(|e| e.recycle_id == recycle_id) else {
            return RestoreOutcome::NotFound;
        };
        let entry = &self.entries[pos];
        if caller_uid != 0 && caller_uid != entry.owner_uid {
            return RestoreOutcome::PermissionDenied;
        }
        if !mounted_volumes.contains(&entry.volume_mount_id) {
            return RestoreOutcome::VolumeMissing(entry.volume_mount_id);
        }
        let target = alternate_path.unwrap_or(&entry.original_path).to_string();
        if occupied_paths.iter().any(|&p| p == target) {
            return RestoreOutcome::NameConflict {
                original_path: entry.original_path.clone(),
                suggested_alternate: suggest_alternate_path(&target, 2),
            };
        }
        let removed = self.entries.remove(pos);
        RestoreOutcome::Restored {
            object_id: removed.object_id,
            restored_path: target,
            expected_sha256: removed.sha256,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(
        src_mount: u64,
        src_obj: u64,
        src_path: &str,
        dst_mount: u64,
        dst_path: &str,
        bytes: u64,
        policy: ConflictPolicy,
    ) -> TransferItemSpec {
        TransferItemSpec {
            source_id: CanonicalObjectId { mount_id: src_mount, object_id: src_obj },
            source_path: src_path.into(),
            dest_mount_id: dst_mount,
            dest_path: dst_path.into(),
            total_bytes: bytes,
            expected_sha256: None,
            conflict_policy: policy,
            metadata_warnings: Vec::new(),
        }
    }

    #[test]
    fn multi_gib_progress_eta_pause_resume_and_bounded_parallelism() {
        let mut tc = TransferCenter::new(2);
        let twelve_gib: u64 = 12 * (1u64 << 30);
        let job_id = tc.enqueue_job(
            1000,
            TransferKind::Copy,
            vec![
                spec(1, 10, "/big1.iso", 2, "/mnt/usb/big1.iso", twelve_gib, ConflictPolicy::Replace),
                spec(1, 11, "/big2.iso", 2, "/mnt/usb/big2.iso", twelve_gib, ConflictPolicy::KeepBoth),
                spec(1, 12, "/big3.iso", 2, "/mnt/usb/big3.iso", 4096, ConflictPolicy::Skip),
            ],
            1,
        );

        let started = tc.schedule_next(2);
        assert_eq!(started.len(), 2, "bounded parallelism must cap in-flight items at 2");
        assert_eq!(tc.active_in_flight_items(), 2);

        // Advance >4 GiB (6 GiB) on item 1 with 1 GiB/s speed
        let six_gib: u64 = 6 * (1u64 << 30);
        tc.advance_item_bytes(job_id, started[0].1, six_gib, 1u64 << 30, 3).unwrap();
        let job = tc.job(job_id).unwrap();
        assert_eq!(job.items[0].percent_x10(), 500); // 50.0%
        assert_eq!(job.done_bytes(), six_gib);
        assert_eq!(job.eta_seconds(), Some(19)); // (18 GiB + 4096 B) / 1 GiB/s ceil = 19s

        // Pause clears speed & ETA, resume restores Running
        assert!(tc.pause_job(job_id, 4));
        assert_eq!(tc.job(job_id).unwrap().eta_seconds(), None);
        assert!(tc.resume_job(job_id, 5));
        assert_eq!(tc.job(job_id).unwrap().state, JobState::Running);

        // Persist and reload queue across restart
        let saved = tc.serialize_queue();
        let restored = TransferCenter::deserialize_queue(&saved);
        let rjob = restored.job(job_id).unwrap();
        assert_eq!(rjob.items.len(), 3);
        assert_eq!(rjob.items[0].total_bytes, twelve_gib);
        assert_eq!(rjob.items[0].stage, TransferStage::Queued);
    }

    #[test]
    fn same_volume_atomic_rename_vs_cross_volume_verified_move_and_fault_rollback() {
        let mut tc = TransferCenter::new(4);
        let payload_a = b"HashKineticOS critical cross-volume payload alpha";
        let payload_b = b"HashKineticOS critical cross-volume payload beta";
        let payload_c = b"HashKineticOS disk-full permanent failure item";

        // Same-volume move uses atomic rename
        let same_job = tc.enqueue_job(
            1000,
            TransferKind::Move,
            vec![spec(1, 20, "/a.txt", 1, "/b.txt", 128, ConflictPolicy::Replace)],
            10,
        );
        let s = tc.schedule_next(11);
        assert_eq!(tc.job(same_job).unwrap().items[0].stage, TransferStage::SameVolumeAtomicRename);
        tc.confirm_atomic_rename(same_job, s[0].1, 12).unwrap();
        assert_eq!(tc.job(same_job).unwrap().state, JobState::Completed);

        // Cross-volume batch move: item A succeeds, item B suffers mid-transfer transient fault + corrupt staged byte, item C hits permanent DiskFull
        let xjob = tc.enqueue_job(
            1000,
            TransferKind::Move,
            vec![
                spec(1, 30, "/a.bin", 2, "/mnt/usb/a.bin", payload_a.len() as u64, ConflictPolicy::Replace),
                spec(1, 31, "/b.bin", 2, "/mnt/usb/b.bin", payload_b.len() as u64, ConflictPolicy::Replace),
                spec(1, 32, "/c.bin", 2, "/mnt/usb/c.bin", payload_c.len() as u64, ConflictPolicy::Replace),
            ],
            20,
        );
        let xs = tc.schedule_next(21);
        assert_eq!(xs.len(), 3);
        let (id_a, id_b, id_c) = (xs[0].1, xs[1].1, xs[2].1);

        // Premature source removal BEFORE verification must be refused
        assert!(tc.confirm_source_removed(xjob, id_a, 22).is_err());

        // Item A succeeds cleanly with SHA-256 verification and post-verify source removal
        let out_a = tc.execute_staged_bytes(xjob, id_a, payload_a, InjectedFault::None, 23).unwrap();
        assert_eq!(out_a, payload_a);
        assert!(tc.job(xjob).unwrap().items[0].source_removed);
        assert_eq!(tc.job(xjob).unwrap().items[0].verified_sha256, Some(sha256(payload_a)));

        // Item B fails mid-copy (transient): source retained & partial dest marked
        let err_b = tc.execute_staged_bytes(xjob, id_b, payload_b, InjectedFault::MidCopyTransient { fail_at_bytes: 16 }, 24).unwrap_err();
        assert_eq!(err_b.class, ErrorClass::Transient);
        assert!(!tc.job(xjob).unwrap().items[1].source_removed);
        assert!(tc.job(xjob).unwrap().items[1].partial_dest_marked);

        // Item C fails with DiskFull (permanent): source retained & partial dest marked
        let err_c = tc.execute_staged_bytes(xjob, id_c, payload_c, InjectedFault::MidCopyDiskFull { fail_at_bytes: 8 }, 25).unwrap_err();
        assert_eq!(err_c.class, ErrorClass::Permanent);
        assert!(!tc.job(xjob).unwrap().items[2].source_removed);
        assert!(tc.job(xjob).unwrap().items[2].partial_dest_marked);
        assert_eq!(tc.job(xjob).unwrap().state, JobState::PartialCompleted);

        // Retry ONLY failed transient item B (not completed A, not permanent C)
        let retried = tc.retry_failed_items(xjob, 26);
        assert_eq!(retried, vec![id_b]);
        let started_retry = tc.schedule_next(27);
        assert_eq!(started_retry, vec![(xjob, id_b)]);

        // Inject corrupt staged byte on retry #1 -> SHA-256 mismatch retains source & marks partial
        let hash_err = tc.execute_staged_bytes(xjob, id_b, payload_b, InjectedFault::CorruptStagedByte, 28).unwrap_err();
        assert_eq!(hash_err.code, TransferErrorCode::HashMismatch);
        assert!(!tc.job(xjob).unwrap().items[1].source_removed);
        assert!(tc.job(xjob).unwrap().items[1].partial_dest_marked);

        // Retry #2 succeeds cleanly
        assert_eq!(tc.retry_failed_items(xjob, 29), vec![id_b]);
        tc.schedule_next(30);
        let out_b = tc.execute_staged_bytes(xjob, id_b, payload_b, InjectedFault::None, 31).unwrap();
        assert_eq!(out_b, payload_b);
        assert!(tc.job(xjob).unwrap().items[1].source_removed);
        assert_eq!(tc.job(xjob).unwrap().completed_files(), 2);
        assert_eq!(tc.job(xjob).unwrap().failed_files(), 1);
    }

    #[test]
    fn conflict_policies_and_cancel_retain_source() {
        let h1 = sha256(b"same");
        let h2 = sha256(b"diff");
        assert_eq!(
            resolve_conflict(ConflictPolicy::Replace, 4, Some(h1), "/d/a.txt", 4, Some(h2), false),
            ConflictResolution::Overwrite
        );
        assert_eq!(
            resolve_conflict(ConflictPolicy::KeepBoth, 4, Some(h1), "/d/a.txt", 4, Some(h2), false),
            ConflictResolution::RenameDestination("/d/a (2).txt".into())
        );
        assert_eq!(
            resolve_conflict(ConflictPolicy::Skip, 4, Some(h1), "/d/a.txt", 4, Some(h2), false),
            ConflictResolution::Skip
        );
        assert_eq!(
            resolve_conflict(ConflictPolicy::Merge, 0, None, "/d/folder", 0, None, true),
            ConflictResolution::MergeDirectory
        );
        assert_eq!(
            resolve_conflict(ConflictPolicy::Compare, 4, Some(h1), "/d/a.txt", 4, Some(h1), false),
            ConflictResolution::NeedsCompare { same_size: true, same_sha256: Some(true) }
        );

        let mut tc = TransferCenter::new(2);
        let j = tc.enqueue_job(1000, TransferKind::Move, vec![spec(1, 1, "/s", 2, "/t", 1000, ConflictPolicy::Replace)], 1);
        let s = tc.schedule_next(2);
        tc.advance_item_bytes(j, s[0].1, 500, 100, 3).unwrap();
        assert!(tc.cancel_job(j, 4));
        let it = &tc.job(j).unwrap().items[0];
        assert!(!it.source_removed);
        assert!(it.partial_dest_marked);
        assert_eq!(it.stage, TransferStage::CancelledPartialRetained);
    }

    #[test]
    fn recycle_restore_undo_and_irreversible_permanent_delete() {
        let mut audit = FileOpAudit::new(DEFAULT_JOURNAL_CAP_PER_USER);
        let mut recycle = RecycleJournal::new(DEFAULT_JOURNAL_CAP_PER_USER);
        let obj1 = CanonicalObjectId { mount_id: 1, object_id: 500 };
        let obj2 = CanonicalObjectId { mount_id: 2, object_id: 600 };
        let h1 = sha256(b"important doc");
        let h2 = sha256(b"gone forever");

        // Recycle obj1 -> reversible audit + recycle record
        let (rid, aid_recycle) = recycle.recycle(&mut audit, 1000, obj1, "/home/alice/doc.txt", 13, Some(h1), 10);

        // Cross-user cannot read or restore alice's journal
        assert_eq!(audit.entries_for_user(1001, 1000), Err(UndoError::PermissionDenied));
        assert_eq!(recycle.restore(1001, rid, &[1, 2], &[], None), RestoreOutcome::PermissionDenied);

        // Missing volume blocks restore honestly
        assert_eq!(recycle.restore(1000, rid, &[2], &[], None), RestoreOutcome::VolumeMissing(1));
        assert_eq!(audit.plan_undo(1000, aid_recycle, &[2], &[]), Err(UndoError::VolumeMissing(1)));

        // Name conflict on original path suggests alternate without clobbering
        assert_eq!(
            recycle.restore(1000, rid, &[1], &["/home/alice/doc.txt"], None),
            RestoreOutcome::NameConflict {
                original_path: "/home/alice/doc.txt".into(),
                suggested_alternate: "/home/alice/doc (2).txt".into(),
            }
        );

        // Restore to alternate path succeeds with expected SHA-256
        assert_eq!(
            recycle.restore(1000, rid, &[1], &["/home/alice/doc.txt"], Some("/home/alice/doc (2).txt")),
            RestoreOutcome::Restored {
                object_id: obj1,
                restored_path: "/home/alice/doc (2).txt".into(),
                expected_sha256: Some(h1),
            }
        );

        // Safe rename undo plan works
        let aid_rename = audit.record(
            1000,
            1,
            FileOpKind::Rename,
            vec![obj1],
            "/home/alice/old.txt",
            Some("/home/alice/new.txt"),
            Some(h1),
            Some(h1),
            None,
            20,
        );
        assert_eq!(
            audit.plan_undo(1000, aid_rename, &[1], &[]),
            Ok(UndoPlan::RenameBack {
                object_id: obj1,
                from_path: "/home/alice/new.txt".into(),
                to_path: "/home/alice/old.txt".into(),
            })
        );
        assert!(audit.mark_undone(1000, aid_rename).is_ok());
        assert_eq!(audit.plan_undo(1000, aid_rename, &[1], &[]), Err(UndoError::AlreadyUndone));

        // Permanent delete is explicitly marked Irreversible — never pretends undo exists!
        let aid_perm = recycle.permanent_delete(&mut audit, 1000, obj2, "/mnt/usb/tmp.bin", Some(h2), 30);
        let perm_entry = audit.entries_for_user(1000, 1000).unwrap().into_iter().find(|e| e.entry_id == aid_perm).unwrap();
        assert!(matches!(perm_entry.reversibility, Reversibility::Irreversible(_)));
        assert!(matches!(audit.plan_undo(1000, aid_perm, &[1, 2], &[]), Err(UndoError::Irreversible(_))));
    }
}
