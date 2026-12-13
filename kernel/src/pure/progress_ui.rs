//! Unified Rich Progress Center (`no_std` + `alloc`).
//! Tracks file copies/moves, OS/app updates, driver installs, and archive creation
//! using integer-only checked arithmetic (no floats, no `unsafe`).

extern crate alloc;

use alloc::string::{String, ToString};
use alloc::vec::Vec;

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
    Running,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

impl OpState {
    /// Returns `true` while the operation is still active (running or paused).
    pub fn is_active(self) -> bool {
        matches!(self, OpState::Running | OpState::Paused)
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

    /// Cancel an active task.
    pub fn cancel(&mut self) -> bool {
        if !self.state.is_active() {
            return false;
        }
        self.state = OpState::Cancelled;
        self.speed_bps = 0;
        true
    }

    /// Mark an active task as completed (or failed when `ok == false`).
    pub fn finish(&mut self, ok: bool) -> bool {
        if !self.state.is_active() {
            return false;
        }
        if ok {
            self.done_bytes = self.total_bytes;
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
}
