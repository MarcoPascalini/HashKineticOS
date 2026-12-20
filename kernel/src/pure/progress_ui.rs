//! Unified Rich Progress Center (`no_std` + `alloc`).
//! Tracks file copies/moves, OS/app updates, driver installs, and archive creation
//! using integer-only checked arithmetic (no floats, no `unsafe`).

extern crate alloc;

use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub use crate::notifications::InteractionState;

pub const DEFAULT_MAX_RETRIES: u32 = 3;

/// Category of background or foreground operation shown in the Progress Center.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpKind {
    FileCopy,
    FileMove,
    OsUpdate,
    AppUpdate,
    DriverInstall,
    ArchiveCreate,
}

/// Lifecycle state of a tracked operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpState {
    Pending,
    Running,
    Paused,
    Cancelling,
    Completed,
    Failed,
    Cancelled,
}

impl OpState {
    /// Returns `true` while the operation is still active (pending, running, paused, or cancelling).
    pub fn is_active(self) -> bool {
        matches!(self, OpState::Pending | OpState::Running | OpState::Paused | OpState::Cancelling)
    }
}

/// Single tracked operation in the Unified Progress Center.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgressTask {
    pub id: u64,
    pub kind: OpKind,
    pub label: String,
    pub state: OpState,
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub speed_bps: u64,
    pub last_error: Option<String>,
    pub retry_count: u32,
    pub max_retries: u32,
    pub cancel_hook_tag: Option<u32>,
}

impl ProgressTask {
    /// Create a new running progress task.
    pub fn new(id: u64, kind: OpKind, label: &str, total_bytes: u64) -> Self {
        Self {
            id,
            kind,
            label: label.to_string(),
            state: OpState::Running,
            done_bytes: 0,
            total_bytes,
            speed_bps: 0,
            last_error: None,
            retry_count: 0,
            max_retries: DEFAULT_MAX_RETRIES,
            cancel_hook_tag: None,
        }
    }

    /// Create a queued pending task that transitions to `Running` via [`Self::begin`].
    pub fn new_pending(id: u64, kind: OpKind, label: &str, total_bytes: u64) -> Self {
        let mut t = Self::new(id, kind, label, total_bytes);
        t.state = OpState::Pending;
        t
    }

    /// Transition a `Pending` task into `Running`.
    pub fn begin(&mut self) -> bool {
        if self.state != OpState::Pending {
            return false;
        }
        self.state = OpState::Running;
        true
    }

    /// Map lifecycle state into the unified [`InteractionState`].
    pub fn interaction_state(&self) -> InteractionState {
        match self.state {
            OpState::Pending | OpState::Running | OpState::Cancelling => InteractionState::Busy,
            OpState::Paused => InteractionState::Normal,
            OpState::Completed => InteractionState::Success,
            OpState::Failed => InteractionState::Error,
            OpState::Cancelled => InteractionState::Disabled,
        }
    }

    /// Integer completion percentage in tenths of a percent (`0..=1000`).
    pub fn percent_x10(&self) -> u16 {
        if self.total_bytes == 0 {
            return if self.state == OpState::Completed { 1000 } else { 0 };
        }
        let clamped = self.done_bytes.min(self.total_bytes) as u128;
        let scaled = clamped.checked_mul(1000).unwrap_or(u128::MAX);
        let pct = scaled / (self.total_bytes as u128);
        (pct.min(1000)) as u16
    }

    /// Estimated remaining seconds using integer ceiling division, or `None` if unknown.
    pub fn eta_seconds(&self) -> Option<u64> {
        if self.state == OpState::Completed {
            return Some(0);
        }
        if self.state != OpState::Running {
            return None;
        }
        let rem = self.total_bytes.checked_sub(self.done_bytes).unwrap_or(0);
        if rem == 0 {
            return Some(0);
        }
        if self.speed_bps == 0 {
            return None;
        }
        let num = (rem as u128)
            .checked_add((self.speed_bps as u128).saturating_sub(1))
            .unwrap_or(u128::MAX);
        let secs = num / (self.speed_bps as u128);
        Some(secs.min(u64::MAX as u128) as u64)
    }

    /// Advance progress and update instantaneous throughput (bytes/sec).
    pub fn update_progress(&mut self, done_bytes: u64, speed_bps: u64) {
        if self.state != OpState::Running {
            return;
        }
        self.done_bytes = done_bytes.min(self.total_bytes);
        self.speed_bps = speed_bps;
    }

    /// Pause a running task.
    pub fn pause(&mut self) -> bool {
        if self.state != OpState::Running {
            return false;
        }
        self.state = OpState::Paused;
        self.speed_bps = 0;
        true
    }

    /// Resume a paused task.
    pub fn resume(&mut self) -> bool {
        if self.state != OpState::Paused {
            return false;
        }
        self.state = OpState::Running;
        true
    }

    /// Cancel an active task immediately.
    pub fn cancel(&mut self) -> bool {
        if !self.state.is_active() {
            return false;
        }
        self.state = OpState::Cancelled;
        self.speed_bps = 0;
        true
    }

    /// Request cooperative cancellation: if a cancel hook is registered and the task is running/paused,
    /// enters [`OpState::Cancelling`] until [`Self::complete_cancel`] is called; otherwise cancels immediately.
    pub fn request_cancel(&mut self) -> bool {
        if !self.state.is_active() || self.state == OpState::Cancelling {
            return false;
        }
        self.speed_bps = 0;
        if self.cancel_hook_tag.is_some() && matches!(self.state, OpState::Running | OpState::Paused) {
            self.state = OpState::Cancelling;
        } else {
            self.state = OpState::Cancelled;
        }
        true
    }

    /// Acknowledge an in-flight cooperative cancellation hook.
    pub fn complete_cancel(&mut self) -> bool {
        if self.state != OpState::Cancelling {
            return false;
        }
        self.state = OpState::Cancelled;
        self.speed_bps = 0;
        true
    }

    /// Mark an active task as failed with a human-readable diagnostic message for inline retry UI.
    pub fn fail_with_error(&mut self, message: &str) -> bool {
        if !self.state.is_active() {
            return false;
        }
        self.state = OpState::Failed;
        self.speed_bps = 0;
        self.last_error = Some(message.to_string());
        true
    }

    /// Returns `true` when the failed task still has inline retry budget remaining.
    pub fn can_retry(&self) -> bool {
        self.state == OpState::Failed && self.retry_count < self.max_retries
    }

    /// Retry a failed task inline, clearing its error and restarting progress.
    pub fn retry(&mut self) -> bool {
        if !self.can_retry() {
            return false;
        }
        self.retry_count = self.retry_count.saturating_add(1);
        self.done_bytes = 0;
        self.speed_bps = 0;
        self.last_error = None;
        self.state = OpState::Running;
        true
    }

    /// Mark an active task as completed (or failed when `ok == false`).
    pub fn finish(&mut self, ok: bool) -> bool {
        if !self.state.is_active() {
            return false;
        }
        if ok {
            self.done_bytes = self.total_bytes;
            self.last_error = None;
            self.state = OpState::Completed;
        } else {
            self.state = OpState::Failed;
        }
        self.speed_bps = 0;
        true
    }
}

/// Manager for all concurrent progress tasks in the desktop shell.
#[derive(Clone, Debug, Default)]
pub struct ProgressCenter {
    next_id: u64,
    tasks: Vec<ProgressTask>,
}

impl ProgressCenter {
    /// Create an empty Progress Center.
    pub fn new() -> Self {
        Self { next_id: 1, tasks: Vec::new() }
    }

    /// Start and register a new task, returning its unique monotonic ID.
    pub fn start_task(&mut self, kind: OpKind, label: &str, total_bytes: u64) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1).unwrap_or(u64::MAX);
        self.tasks.push(ProgressTask::new(id, kind, label, total_bytes));
        id
    }

    /// Register a queued pending task (starts in [`OpState::Pending`]).
    pub fn start_pending_task(&mut self, kind: OpKind, label: &str, total_bytes: u64) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1).unwrap_or(u64::MAX);
        self.tasks.push(ProgressTask::new_pending(id, kind, label, total_bytes));
        id
    }

    pub fn begin(&mut self, id: u64) -> bool {
        self.get_mut(id).map_or(false, ProgressTask::begin)
    }

    pub fn register_cancel_hook(&mut self, id: u64, hook_tag: u32) -> bool {
        let Some(task) = self.get_mut(id) else { return false; };
        task.cancel_hook_tag = Some(hook_tag);
        true
    }

    pub fn request_cancel(&mut self, id: u64) -> bool {
        self.get_mut(id).map_or(false, ProgressTask::request_cancel)
    }

    pub fn complete_cancel(&mut self, id: u64) -> bool {
        self.get_mut(id).map_or(false, ProgressTask::complete_cancel)
    }

    /// Return `(task_id, hook_tag)` for all tasks awaiting cancellation hook completion.
    pub fn pending_cancel_hooks(&self) -> Vec<(u64, u32)> {
        self.tasks
            .iter()
            .filter_map(|t| {
                if t.state == OpState::Cancelling {
                    t.cancel_hook_tag.map(|tag| (t.id, tag))
                } else {
                    None
                }
            })
            .collect()
    }

    pub fn fail_with_error(&mut self, id: u64, message: &str) -> bool {
        self.get_mut(id).map_or(false, |t| t.fail_with_error(message))
    }

    pub fn retry(&mut self, id: u64) -> bool {
        self.get_mut(id).map_or(false, ProgressTask::retry)
    }

    /// Return all failed tasks that expose an inline retry action.
    pub fn retryable_tasks(&self) -> Vec<&ProgressTask> {
        self.tasks.iter().filter(|t| t.can_retry()).collect()
    }

    /// Immutable slice of all tracked tasks.
    pub fn tasks(&self) -> &[ProgressTask] {
        &self.tasks
    }

    /// Look up a task by ID.
    pub fn get(&self, id: u64) -> Option<&ProgressTask> {
        self.tasks.iter().find(|t| t.id == id)
    }

    /// Mutably look up a task by ID.
    pub fn get_mut(&mut self, id: u64) -> Option<&mut ProgressTask> {
        self.tasks.iter_mut().find(|t| t.id == id)
    }

    /// Count of currently active (`Running` or `Paused`) tasks.
    pub fn active_count(&self) -> usize {
        self.tasks.iter().filter(|t| t.state.is_active()).count()
    }

    pub fn update_progress(&mut self, id: u64, done_bytes: u64, speed_bps: u64) -> bool {
        let Some(task) = self.get_mut(id) else { return false };
        task.update_progress(done_bytes, speed_bps);
        true
    }

    pub fn pause(&mut self, id: u64) -> bool {
        self.get_mut(id).map_or(false, ProgressTask::pause)
    }

    pub fn resume(&mut self, id: u64) -> bool {
        self.get_mut(id).map_or(false, ProgressTask::resume)
    }

    pub fn cancel(&mut self, id: u64) -> bool {
        self.get_mut(id).map_or(false, ProgressTask::cancel)
    }

    pub fn finish(&mut self, id: u64, ok: bool) -> bool {
        self.get_mut(id).map_or(false, |t| t.finish(ok))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_speed_and_eta_integer_math() {
        let mut center = ProgressCenter::new();
        let id = center.start_task(OpKind::FileCopy, "Copying ISO", 10_000);
        assert_eq!(center.active_count(), 1);

        assert!(center.update_progress(id, 2_500, 1_000));
        let task = center.get(id).unwrap();
        assert_eq!(task.percent_x10(), 250);
        assert_eq!(task.eta_seconds(), Some(8)); // ceil(7500 / 1000) == 8

        assert!(center.update_progress(id, 20_000, 5_000));
        let task = center.get(id).unwrap();
        assert_eq!(task.done_bytes, 10_000);
        assert_eq!(task.percent_x10(), 1000);
        assert_eq!(task.eta_seconds(), Some(0));
    }

    #[test]
    fn pause_resume_cancel_and_finish_transitions() {
        let mut center = ProgressCenter::new();
        let t1 = center.start_task(OpKind::OsUpdate, "HKOS 2.1", 4_000);
        let t2 = center.start_task(OpKind::DriverInstall, "NVMe Driver", 2_000);
        let t3 = center.start_task(OpKind::ArchiveCreate, "backup.zip", 1_000);
        assert_eq!(center.active_count(), 3);

        assert!(center.pause(t1));
        assert_eq!(center.get(t1).unwrap().state, OpState::Paused);
        assert_eq!(center.get(t1).unwrap().eta_seconds(), None);
        assert!(center.resume(t1));
        assert_eq!(center.get(t1).unwrap().state, OpState::Running);

        assert!(center.finish(t1, true));
        assert_eq!(center.get(t1).unwrap().percent_x10(), 1000);
        assert!(center.finish(t2, false));
        assert_eq!(center.get(t2).unwrap().state, OpState::Failed);
        assert!(center.cancel(t3));
        assert_eq!(center.get(t3).unwrap().state, OpState::Cancelled);
        assert!(!center.pause(t3));
        assert_eq!(center.active_count(), 0);
    }

    #[test]
    fn pending_cancel_hooks_and_inline_retry() {
        let mut center = ProgressCenter::new();
        let id = center.start_pending_task(OpKind::AppUpdate, "Install pkg", 10_000);
        assert_eq!(center.get(id).unwrap().state, OpState::Pending);
        assert_eq!(center.get(id).unwrap().interaction_state(), InteractionState::Busy);
        assert_eq!(center.active_count(), 1);

        assert!(center.begin(id));
        assert!(center.update_progress(id, 4_000, 1_000));
        assert!(center.fail_with_error(id, "Connection reset"));
        assert_eq!(center.get(id).unwrap().interaction_state(), InteractionState::Error);
        assert_eq!(center.get(id).unwrap().last_error.as_deref(), Some("Connection reset"));
        assert_eq!(center.retryable_tasks().len(), 1);

        // Inline retry clears error and restarts progress up to max_retries.
        center.get_mut(id).unwrap().max_retries = 2;
        assert!(center.retry(id));
        assert_eq!(center.get(id).unwrap().state, OpState::Running);
        assert_eq!(center.get(id).unwrap().retry_count, 1);
        assert_eq!(center.get(id).unwrap().done_bytes, 0);
        assert!(center.get(id).unwrap().last_error.is_none());

        assert!(center.fail_with_error(id, "Timeout"));
        assert!(center.retry(id));
        assert!(center.fail_with_error(id, "Offline"));
        assert!(!center.get(id).unwrap().can_retry());
        assert!(!center.retry(id));

        // Cooperative cancel hook lifecycle.
        let c = center.start_task(OpKind::FileMove, "Move archive", 50_000);
        assert!(center.register_cancel_hook(c, 42));
        assert!(center.request_cancel(c));
        assert_eq!(center.get(c).unwrap().state, OpState::Cancelling);
        assert_eq!(center.pending_cancel_hooks(), alloc::vec![(c, 42)]);
        assert!(center.complete_cancel(c));
        assert_eq!(center.get(c).unwrap().state, OpState::Cancelled);
        assert!(center.pending_cancel_hooks().is_empty());
        assert_eq!(center.get(c).unwrap().interaction_state(), InteractionState::Disabled);
    }
}
