// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Fail-closed checks shared by destructive storage paths. A zero header is
//! never proof that a volume is empty: every byte must have been read.
pub const MAX_AUTOFORMAT_BYTES: u64 = 2 * 1024 * 1024 * 1024;
pub const SCAN_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scan { Blank, Occupied, Io, Invalid, RequiresExplicitFormat }

pub fn blank_region(start: u64, len: u64, device_len: u64,
    read: &mut dyn FnMut(u64, &mut [u8]) -> bool) -> Scan {
    if len == 0 || start.checked_add(len).is_none_or(|end| end > device_len) {
        return Scan::Invalid;
    }
    if len > MAX_AUTOFORMAT_BYTES { return Scan::RequiresExplicitFormat; }
    let mut buffer = alloc::vec![0u8; SCAN_BYTES];
    let mut done = 0;
    while done < len {
        let n = (len - done).min(SCAN_BYTES as u64) as usize;
        buffer[..n].fill(0xff);
        if !read(start + done, &mut buffer[..n]) { return Scan::Io; }
        if buffer[..n].iter().any(|&b| b != 0) { return Scan::Occupied; }
        done += n as u64;
    }
    Scan::Blank
}

/// Validate partition extents before either reads or writes; inclusive last LBA.
pub fn partition_sectors(first: u64, last: u64, disk_sectors: u64) -> Option<u64> {
    if first > last || last >= disk_sectors { return None; }
    last.checked_sub(first)?.checked_add(1)
}

/// All supported controller implementations expose the same 512-byte contract.
pub fn sector_io_valid(lba: u64, bytes: usize, sectors: u64) -> bool {
    bytes != 0 && bytes % 512 == 0
        && lba.checked_add((bytes / 512) as u64).is_some_and(|end| end <= sectors)
}

pub fn persistent_path(path: &str) -> bool {
    (path == "/home" || path == "/trash" || path.starts_with("/home/") || path.starts_with("/trash/"))
        && !path.contains('\0') && !path.contains('\\')
        && path.split('/').skip(1).all(|p| !p.is_empty() && p != "." && p != "..")
}

// --- FS-10 (050): Disk management & partition table health ---

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartitionExtent {
    pub id: u32,
    pub first_lba: u64,
    pub last_lba: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartitionHealth {
    Healthy,
    InvalidRange(u32),
    OutOfBounds(u32),
    Overlapping(u32, u32),
    Misaligned(u32),
}

/// Validate a partition table for bounds, range validity, pairwise non-overlap,
/// and optional 4 KiB (8-sector) alignment.
pub fn validate_partition_table(
    extents: &[PartitionExtent],
    disk_sectors: u64,
    require_4k_align: bool,
) -> PartitionHealth {
    for p in extents {
        if p.first_lba > p.last_lba {
            return PartitionHealth::InvalidRange(p.id);
        }
        if partition_sectors(p.first_lba, p.last_lba, disk_sectors).is_none() {
            return PartitionHealth::OutOfBounds(p.id);
        }
        if require_4k_align && p.first_lba % 8 != 0 {
            return PartitionHealth::Misaligned(p.id);
        }
    }
    for i in 0..extents.len() {
        for j in (i + 1)..extents.len() {
            let a = extents[i];
            let b = extents[j];
            if a.first_lba <= b.last_lba && b.first_lba <= a.last_lba {
                return PartitionHealth::Overlapping(a.id, b.id);
            }
        }
    }
    PartitionHealth::Healthy
}

// --- FS-11 (051): Persistence selection & flush durability ---

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PersistCandidate {
    pub disk_id: u32,
    pub is_usb: bool,
    pub is_live_media: bool,
    pub has_hkfs2: bool,
    pub is_blank: bool,
    pub capacity_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersistVerdict {
    Selected(u32),
    NoneEligible,
}

/// Select the safest persistence target: never live media, never USB unless
/// explicitly allowed, and always prefer an existing HKFS2 volume over a blank
/// disk to prevent accidental reformat.
pub fn select_persistence_disk(
    candidates: &[PersistCandidate],
    allow_usb: bool,
) -> PersistVerdict {
    let mut best_existing: Option<u32> = None;
    let mut best_blank: Option<u32> = None;
    for c in candidates {
        if c.is_live_media || c.capacity_bytes == 0 || (c.is_usb && !allow_usb) {
            continue;
        }
        if c.has_hkfs2 {
            best_existing = Some(best_existing.map_or(c.disk_id, |b| b.min(c.disk_id)));
        } else if c.is_blank {
            best_blank = Some(best_blank.map_or(c.disk_id, |b| b.min(c.disk_id)));
        }
    }
    match best_existing.or(best_blank) {
        Some(id) => PersistVerdict::Selected(id),
        None => PersistVerdict::NoneEligible,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlushStage {
    Data,
    Journal,
    Metadata,
    DeviceFlush,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommitOutcome {
    Committed,
    Poisoned(FlushStage),
}

/// Enforce strict ordered commit durability: any failure poisons the session at
/// the first failing stage so sync records are never published on partial writes.
pub fn verify_durable_commit(
    data_ok: bool,
    journal_ok: bool,
    metadata_ok: bool,
    flush_ok: bool,
) -> CommitOutcome {
    if !data_ok {
        return CommitOutcome::Poisoned(FlushStage::Data);
    }
    if !journal_ok {
        return CommitOutcome::Poisoned(FlushStage::Journal);
    }
    if !metadata_ok {
        return CommitOutcome::Poisoned(FlushStage::Metadata);
    }
    if !flush_ok {
        return CommitOutcome::Poisoned(FlushStage::DeviceFlush);
    }
    CommitOutcome::Committed
}

// --- G04-C (053): Device removal safety & foreign-filesystem fallback ---

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceState {
    Online,
    Quiescing,
    Removed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemovalAction {
    AllowIo,
    RefuseIoDrain,
    FenceAndAbort,
}

/// Fail-closed guard for hot-unplug / surprise device removal (USB MSC, VirtIO).
pub fn device_removal_guard(
    state: DeviceState,
    inflight_writes: u32,
    dirty_pages: u32,
) -> RemovalAction {
    match state {
        DeviceState::Online => RemovalAction::AllowIo,
        DeviceState::Quiescing => RemovalAction::RefuseIoDrain,
        DeviceState::Removed => {
            if inflight_writes > 0 || dirty_pages > 0 {
                RemovalAction::FenceAndAbort
            } else {
                RemovalAction::RefuseIoDrain
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FsProbeKind {
    Hkfs2,
    Fat32,
    Ext4,
    Ntfs,
    Btrfs,
    Xfs,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForeignFallback {
    NativeReadWrite,
    ReadOnlyFallback,
    RefuseUnsupported,
}

/// Foreign filesystem mount policy: HKFS2 is native R/W; FAT32/ext4/NTFS fall
/// back to read-only by default; Btrfs/XFS remain refused until qualified.
pub fn foreign_fs_policy(kind: FsProbeKind) -> ForeignFallback {
    match kind {
        FsProbeKind::Hkfs2 => ForeignFallback::NativeReadWrite,
        FsProbeKind::Fat32 | FsProbeKind::Ext4 | FsProbeKind::Ntfs => {
            ForeignFallback::ReadOnlyFallback
        }
        FsProbeKind::Btrfs | FsProbeKind::Xfs | FsProbeKind::Unknown => {
            ForeignFallback::RefuseUnsupported
        }
    }
}

// --- VB-04 (055): VirtualBox & controller disk safety checks ---

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControllerKind {
    AhciIch9,
    IdePiix4,
    VirtioBlk,
    Nvme,
    UsbMsc,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControllerSafety {
    Supported,
    UnsupportedController,
    UnsupportedBlockSize(u32),
    FlushRequired,
}

/// Validate VirtualBox (ICH9 AHCI / PIIX4 IDE) and standard storage controllers
/// against the 512-byte sector and cache-flush durability contract.
pub fn validate_controller_disk(
    kind: ControllerKind,
    logical_block_bytes: u32,
    supports_flush: bool,
    sectors: u64,
) -> ControllerSafety {
    if matches!(kind, ControllerKind::Unknown) || sectors == 0 {
        return ControllerSafety::UnsupportedController;
    }
    if logical_block_bytes != 512 {
        return ControllerSafety::UnsupportedBlockSize(logical_block_bytes);
    }
    if !supports_flush {
        return ControllerSafety::FlushRequired;
    }
    ControllerSafety::Supported
}

// --- HK-19-01: Disk identity, 512e/4Kn geometry, scheme validation & exclusive mutation tokens ---

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectorMode {
    Native512,
    Emulated512e,
    Native4Kn,
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SectorGeometry {
    pub logical_bytes: u32,
    pub physical_bytes: u32,
    pub total_sectors: u64,
}

impl SectorGeometry {
    pub const fn classify(&self) -> SectorMode {
        match (self.logical_bytes, self.physical_bytes) {
            (512, 512) => SectorMode::Native512,
            (512, 4096) => SectorMode::Emulated512e,
            (4096, 4096) => SectorMode::Native4Kn,
            _ => SectorMode::Unsupported,
        }
    }

    pub fn capacity_bytes(&self) -> Option<u64> {
        if self.classify() == SectorMode::Unsupported || self.total_sectors == 0 {
            return None;
        }
        self.total_sectors.checked_mul(self.logical_bytes as u64)
    }

    pub fn is_physical_aligned(&self, lba: u64) -> bool {
        if self.classify() == SectorMode::Unsupported {
            return false;
        }
        let ratio = (self.physical_bytes / self.logical_bytes) as u64;
        ratio > 0 && lba % ratio == 0
    }

    /// Checked byte offset & length for an inclusive `[first_lba, last_lba]` extent (supports 4 TiB / 8 TiB+ without overflow).
    pub fn lba_range_bytes(&self, first_lba: u64, last_lba: u64) -> Option<(u64, u64)> {
        let count = partition_sectors(first_lba, last_lba, self.total_sectors)?;
        let start = first_lba.checked_mul(self.logical_bytes as u64)?;
        let len = count.checked_mul(self.logical_bytes as u64)?;
        start.checked_add(len)?;
        Some((start, len))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartitionScheme {
    GptWithProtectiveMbr,
    MbrPrimary,
    MbrExtended { container_first_lba: u64, container_last_lba: u64 },
}

/// Validate partition extents under GPT+protective-MBR, MBR primary, or MBR extended container rules (`HK-19-01`).
pub fn validate_scheme_extents(
    scheme: PartitionScheme,
    extents: &[PartitionExtent],
    geom: &SectorGeometry,
) -> PartitionHealth {
    if geom.classify() == SectorMode::Unsupported || geom.total_sectors == 0 {
        return PartitionHealth::OutOfBounds(0);
    }
    let min_usable = match scheme {
        PartitionScheme::GptWithProtectiveMbr => {
            if geom.logical_bytes == 4096 { 6 } else { 34 }
        }
        PartitionScheme::MbrPrimary => 1,
        PartitionScheme::MbrExtended { container_first_lba, container_last_lba } => {
            if partition_sectors(container_first_lba, container_last_lba, geom.total_sectors).is_none() {
                return PartitionHealth::OutOfBounds(0);
            }
            container_first_lba
        }
    };
    let max_usable = match scheme {
        PartitionScheme::GptWithProtectiveMbr => {
            let reserve = if geom.logical_bytes == 4096 { 5 } else { 33 };
            geom.total_sectors.saturating_sub(reserve + 1)
        }
        PartitionScheme::MbrPrimary => geom.total_sectors.saturating_sub(1),
        PartitionScheme::MbrExtended { container_last_lba, .. } => container_last_lba,
    };
    for p in extents {
        if p.first_lba > p.last_lba {
            return PartitionHealth::InvalidRange(p.id);
        }
        if p.first_lba < min_usable || p.last_lba > max_usable {
            return PartitionHealth::OutOfBounds(p.id);
        }
        if !geom.is_physical_aligned(p.first_lba) {
            return PartitionHealth::Misaligned(p.id);
        }
    }
    validate_partition_table(extents, geom.total_sectors, false)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MutationToken {
    pub serial: alloc::string::String,
    pub capacity_bytes: u64,
    pub generation: u64,
    pub owner_id: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MutationError {
    NotExclusive,
    OwnerMismatch,
    StaleGeneration,
    IdentityMismatch,
    CapacityMismatch,
}

/// Stable disk identity binding requiring exclusive ownership and current generation for mutations (`HK-19-01`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskTargetBinding {
    pub serial: alloc::string::String,
    pub capacity_bytes: u64,
    pub generation: u64,
    pub exclusive_owner: Option<u64>,
}

impl DiskTargetBinding {
    pub fn new(serial: &str, capacity_bytes: u64) -> Self {
        Self {
            serial: alloc::string::String::from(serial),
            capacity_bytes,
            generation: 1,
            exclusive_owner: None,
        }
    }

    pub fn acquire_exclusive(&mut self, owner_id: u64) -> Result<MutationToken, MutationError> {
        if owner_id == 0 {
            return Err(MutationError::NotExclusive);
        }
        if let Some(cur) = self.exclusive_owner {
            if cur != owner_id {
                return Err(MutationError::NotExclusive);
            }
        }
        self.exclusive_owner = Some(owner_id);
        Ok(MutationToken {
            serial: self.serial.clone(),
            capacity_bytes: self.capacity_bytes,
            generation: self.generation,
            owner_id,
        })
    }

    pub fn release_exclusive(&mut self, owner_id: u64) -> bool {
        if self.exclusive_owner == Some(owner_id) {
            self.exclusive_owner = None;
            return true;
        }
        false
    }

    pub fn bump_generation(&mut self) {
        self.generation = self.generation.saturating_add(1);
    }

    pub fn verify_token(&self, token: &MutationToken) -> Result<(), MutationError> {
        if self.serial != token.serial {
            return Err(MutationError::IdentityMismatch);
        }
        if self.capacity_bytes != token.capacity_bytes {
            return Err(MutationError::CapacityMismatch);
        }
        if self.generation != token.generation {
            return Err(MutationError::StaleGeneration);
        }
        match self.exclusive_owner {
            None => Err(MutationError::NotExclusive),
            Some(o) if o != token.owner_id => Err(MutationError::OwnerMismatch),
            Some(_) => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn safety_nonzero_tail_is_not_blank() {
        let length = SCAN_BYTES as u64 * 2 + 512;
        assert_eq!(blank_region(0, length, length, &mut |offset, b| {
            b.fill(0); if offset + b.len() as u64 == length { b[b.len()-1] = 1; } true
        }), Scan::Occupied);
    }
    #[test] fn safety_read_failure_never_allows_format() {
        assert_eq!(blank_region(0, 512, 512, &mut |_, _| false), Scan::Io);
    }
    #[test] fn safety_every_byte_is_examined() {
        let mut read_bytes = 0;
        assert_eq!(blank_region(512, 65537, 66049, &mut |offset, b| {
            assert_eq!(offset, 512 + read_bytes); read_bytes += b.len() as u64;
            b.fill(0); true
        }), Scan::Blank);
        assert_eq!(read_bytes, 65537);
    }
    #[test] fn safety_large_disks_need_explicit_format() {
        assert_eq!(blank_region(0, MAX_AUTOFORMAT_BYTES + 1, MAX_AUTOFORMAT_BYTES + 1,
            &mut |_, _| panic!("must not scan without explicit format")), Scan::RequiresExplicitFormat);
    }
    #[test] fn safety_overflow_and_out_of_bounds_refused() {
        assert_eq!(blank_region(u64::MAX, 512, u64::MAX, &mut |_, _| true), Scan::Invalid);
        assert_eq!(partition_sectors(2048, 4096, 4096), None);
        assert_eq!(partition_sectors(4096, 2048, 8192), None);
        assert_eq!(partition_sectors(2048, 4095, 4096), Some(2048));
    }
    #[test] fn common_storage_contract_refuses_partial_and_out_of_range_io() {
        assert!(sector_io_valid(7, 512, 8));
        assert!(!sector_io_valid(8, 512, 8));
        assert!(!sector_io_valid(7, 1024, 8));
        assert!(!sector_io_valid(0, 511, 8));
        assert!(!sector_io_valid(0, 0, 8));
        assert!(!sector_io_valid(u64::MAX, 512, u64::MAX));
    }
    #[test] fn security_restore_cannot_escape_user_roots() {
        assert!(persistent_path("/home/user/legacy.txt"));
        assert!(persistent_path("/trash/file.txt"));
        for path in ["/bin/init", "/home/../bin/init", "/home//file", "/home/user\0/file", "/home/user\\..\\bin", "/homeevil/a"] {
            assert!(!persistent_path(path), "{path:?}");
        }
    }

    #[test] fn fs10_partition_table_health_detects_overlap_bounds_and_alignment() {
        let healthy = [
            PartitionExtent { id: 1, first_lba: 2048, last_lba: 4095 },
            PartitionExtent { id: 2, first_lba: 4096, last_lba: 8191 },
        ];
        assert_eq!(validate_partition_table(&healthy, 8192, true), PartitionHealth::Healthy);

        let overlap = [
            PartitionExtent { id: 1, first_lba: 2048, last_lba: 4096 },
            PartitionExtent { id: 2, first_lba: 4096, last_lba: 8191 },
        ];
        assert_eq!(validate_partition_table(&overlap, 8192, true), PartitionHealth::Overlapping(1, 2));

        let oob = [PartitionExtent { id: 3, first_lba: 2048, last_lba: 8192 }];
        assert_eq!(validate_partition_table(&oob, 8192, true), PartitionHealth::OutOfBounds(3));

        let misaligned = [PartitionExtent { id: 4, first_lba: 2049, last_lba: 4095 }];
        assert_eq!(validate_partition_table(&misaligned, 8192, true), PartitionHealth::Misaligned(4));
        assert_eq!(validate_partition_table(&misaligned, 8192, false), PartitionHealth::Healthy);
    }

    #[test] fn fs11_persistence_selection_and_flush_durability() {
        let cands = [
            PersistCandidate { disk_id: 0, is_usb: false, is_live_media: true, has_hkfs2: true, is_blank: false, capacity_bytes: 1 << 30 },
            PersistCandidate { disk_id: 1, is_usb: true, is_live_media: false, has_hkfs2: true, is_blank: false, capacity_bytes: 1 << 30 },
            PersistCandidate { disk_id: 2, is_usb: false, is_live_media: false, has_hkfs2: false, is_blank: true, capacity_bytes: 1 << 30 },
            PersistCandidate { disk_id: 3, is_usb: false, is_live_media: false, has_hkfs2: true, is_blank: false, capacity_bytes: 1 << 30 },
        ];
        // Live media ignored, USB ignored when allow_usb=false, existing HKFS2 (3) preferred over blank (2).
        assert_eq!(select_persistence_disk(&cands, false), PersistVerdict::Selected(3));
        // When USB is allowed, lowest existing HKFS2 (1) is selected.
        assert_eq!(select_persistence_disk(&cands, true), PersistVerdict::Selected(1));

        assert_eq!(verify_durable_commit(true, true, true, true), CommitOutcome::Committed);
        assert_eq!(verify_durable_commit(false, true, true, true), CommitOutcome::Poisoned(FlushStage::Data));
        assert_eq!(verify_durable_commit(true, false, true, true), CommitOutcome::Poisoned(FlushStage::Journal));
        assert_eq!(verify_durable_commit(true, true, false, true), CommitOutcome::Poisoned(FlushStage::Metadata));
        assert_eq!(verify_durable_commit(true, true, true, false), CommitOutcome::Poisoned(FlushStage::DeviceFlush));
    }

    #[test] fn g04c_device_removal_and_foreign_fs_fallback() {
        assert_eq!(device_removal_guard(DeviceState::Online, 2, 4), RemovalAction::AllowIo);
        assert_eq!(device_removal_guard(DeviceState::Quiescing, 0, 0), RemovalAction::RefuseIoDrain);
        assert_eq!(device_removal_guard(DeviceState::Removed, 0, 0), RemovalAction::RefuseIoDrain);
        assert_eq!(device_removal_guard(DeviceState::Removed, 1, 0), RemovalAction::FenceAndAbort);
        assert_eq!(device_removal_guard(DeviceState::Removed, 0, 3), RemovalAction::FenceAndAbort);

        assert_eq!(foreign_fs_policy(FsProbeKind::Hkfs2), ForeignFallback::NativeReadWrite);
        assert_eq!(foreign_fs_policy(FsProbeKind::Fat32), ForeignFallback::ReadOnlyFallback);
        assert_eq!(foreign_fs_policy(FsProbeKind::Ext4), ForeignFallback::ReadOnlyFallback);
        assert_eq!(foreign_fs_policy(FsProbeKind::Ntfs), ForeignFallback::ReadOnlyFallback);
        assert_eq!(foreign_fs_policy(FsProbeKind::Btrfs), ForeignFallback::RefuseUnsupported);
        assert_eq!(foreign_fs_policy(FsProbeKind::Xfs), ForeignFallback::RefuseUnsupported);
    }

    #[test] fn vb04_virtualbox_and_controller_disk_safety() {
        assert_eq!(validate_controller_disk(ControllerKind::AhciIch9, 512, true, 65536), ControllerSafety::Supported);
        assert_eq!(validate_controller_disk(ControllerKind::IdePiix4, 512, true, 65536), ControllerSafety::Supported);
        assert_eq!(validate_controller_disk(ControllerKind::VirtioBlk, 512, true, 65536), ControllerSafety::Supported);
        assert_eq!(validate_controller_disk(ControllerKind::AhciIch9, 4096, true, 65536), ControllerSafety::UnsupportedBlockSize(4096));
        assert_eq!(validate_controller_disk(ControllerKind::IdePiix4, 512, false, 65536), ControllerSafety::FlushRequired);
        assert_eq!(validate_controller_disk(ControllerKind::Unknown, 512, true, 65536), ControllerSafety::UnsupportedController);
        assert_eq!(validate_controller_disk(ControllerKind::Nvme, 512, true, 0), ControllerSafety::UnsupportedController);
    }

    #[test] fn hk_19_01_sparse_4tib_8tib_512e_4kn_and_exclusive_tokens() {
        // 4 TiB 512e disk and 8 TiB 4Kn disk without LBA/byte overflow.
        let tib4 = 4u64 * (1u64 << 40);
        let tib8 = 8u64 * (1u64 << 40);
        let g512e = SectorGeometry { logical_bytes: 512, physical_bytes: 4096, total_sectors: tib4 / 512 };
        let g4kn = SectorGeometry { logical_bytes: 4096, physical_bytes: 4096, total_sectors: tib8 / 4096 };
        assert_eq!(g512e.classify(), SectorMode::Emulated512e);
        assert_eq!(g4kn.classify(), SectorMode::Native4Kn);
        assert_eq!(g512e.capacity_bytes(), Some(tib4));
        assert_eq!(g4kn.capacity_bytes(), Some(tib8));

        let high_4t = PartitionExtent { id: 1, first_lba: g512e.total_sectors - 2048, last_lba: g512e.total_sectors - 64 };
        assert_eq!(validate_scheme_extents(PartitionScheme::GptWithProtectiveMbr, &[high_4t], &g512e), PartitionHealth::Healthy);
        let (off4, len4) = g512e.lba_range_bytes(high_4t.first_lba, high_4t.last_lba).unwrap();
        assert!(off4 > (3u64 << 40) && len4 > 0);

        let high_8t = PartitionExtent { id: 2, first_lba: g4kn.total_sectors - 1024, last_lba: g4kn.total_sectors - 16 };
        assert_eq!(validate_scheme_extents(PartitionScheme::GptWithProtectiveMbr, &[high_8t], &g4kn), PartitionHealth::Healthy);
        let (off8, len8) = g4kn.lba_range_bytes(high_8t.first_lba, high_8t.last_lba).unwrap();
        assert!(off8 > (7u64 << 40) && len8 > 0);

        // Extended MBR container bounds check.
        let ext_ok = PartitionExtent { id: 5, first_lba: 2048, last_lba: 4095 };
        let ext_oob = PartitionExtent { id: 6, first_lba: 4096, last_lba: 9000 };
        let scheme = PartitionScheme::MbrExtended { container_first_lba: 2048, container_last_lba: 8191 };
        assert_eq!(validate_scheme_extents(scheme, &[ext_ok], &g512e), PartitionHealth::Healthy);
        assert_eq!(validate_scheme_extents(scheme, &[ext_oob], &g512e), PartitionHealth::OutOfBounds(6));

        // Exclusive ownership + generation fencing.
        let mut target = DiskTargetBinding::new("NVME-SN-8T-001", tib8);
        let tok1 = target.acquire_exclusive(10).unwrap();
        assert_eq!(target.acquire_exclusive(20), Err(MutationError::NotExclusive));
        assert_eq!(target.verify_token(&tok1), Ok(()));
        target.bump_generation();
        assert_eq!(target.verify_token(&tok1), Err(MutationError::StaleGeneration));
        assert!(target.release_exclusive(10));
        let tok2 = target.acquire_exclusive(20).unwrap();
        assert_eq!(target.verify_token(&tok2), Ok(()));
    }
}