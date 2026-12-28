use alloc::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EnterResult {
    Acquired,
    Busy,
    Invalid,
}

#[derive(Default)]
pub struct CriticalSections {
    entries: BTreeMap<u64, (Option<u64>, u32)>,
}

impl CriticalSections {
    pub fn initialize(&mut self, address: u64) {
        self.entries.insert(address, (None, 0));
    }

    pub fn try_enter(&mut self, address: u64, tid: u64) -> EnterResult {
        let Some((owner, depth)) = self.entries.get_mut(&address) else {
            return EnterResult::Invalid;
        };
        if *owner == Some(tid) {
            if *depth == u32::MAX {
                return EnterResult::Invalid;
            }
            *depth += 1;
            return EnterResult::Acquired;
        }
        if owner.is_some() {
            return EnterResult::Busy;
        }
        *owner = Some(tid);
        *depth = 1;
        EnterResult::Acquired
    }

    pub fn leave(&mut self, address: u64, tid: u64) -> bool {
        let Some((owner, depth)) = self.entries.get_mut(&address) else {
            return false;
        };
        if *owner != Some(tid) || *depth == 0 {
            return false;
        }
        *depth -= 1;
        if *depth == 0 {
            *owner = None;
        }
        true
    }

    pub fn delete(&mut self, address: u64) {
        self.entries.remove(&address);
    }

    pub fn abandon(&mut self, tid: u64) {
        for (owner, depth) in self.entries.values_mut() {
            if *owner == Some(tid) {
                *owner = None;
                *depth = 0;
            }
        }
    }

    pub fn release_for_wait(&mut self, address: u64, tid: u64) -> bool {
        let Some((owner, depth)) = self.entries.get_mut(&address) else {
            return false;
        };
        if *owner != Some(tid) || *depth != 1 {
            return false;
        }
        *owner = None;
        *depth = 0;
        true
    }
}

#[derive(Default)]
pub struct SrwLocks {
    entries: BTreeMap<u64, (Option<u64>, BTreeMap<u64, u32>)>,
}

impl SrwLocks {
    pub fn initialize(&mut self, address: u64) {
        self.entries.remove(&address);
    }

    pub fn try_acquire(&mut self, address: u64, tid: u64, shared: bool) -> EnterResult {
        let (writer, readers) = self.entries.entry(address).or_default();
        if writer.is_some() {
            return EnterResult::Busy;
        }
        if shared {
            let depth = readers.entry(tid).or_insert(0);
            if *depth == u32::MAX {
                return EnterResult::Invalid;
            }
            *depth += 1;
        } else {
            if !readers.is_empty() {
                return EnterResult::Busy;
            }
            *writer = Some(tid);
        }
        EnterResult::Acquired
    }

    pub fn release(&mut self, address: u64, tid: u64, shared: bool) -> bool {
        let Some((writer, readers)) = self.entries.get_mut(&address) else {
            return false;
        };
        if shared {
            let Some(depth) = readers.get_mut(&tid) else {
                return false;
            };
            if *depth == 0 {
                return false;
            }
            *depth -= 1;
            if *depth == 0 {
                readers.remove(&tid);
            }
        } else if *writer == Some(tid) {
            *writer = None;
        } else {
            return false;
        }
        if writer.is_none() && readers.is_empty() {
            self.entries.remove(&address);
        }
        true
    }

    pub fn abandon(&mut self, tid: u64) {
        for (writer, readers) in self.entries.values_mut() {
            if *writer == Some(tid) {
                *writer = None;
            }
            readers.remove(&tid);
        }
        self.entries
            .retain(|_, (writer, readers)| writer.is_some() || !readers.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::{CriticalSections, EnterResult, SrwLocks};

    #[test]
    fn enter_requires_initialization_and_releases_only_ownership() {
        let mut sections = CriticalSections::default();
        assert_eq!(sections.try_enter(0x1000, 1), EnterResult::Invalid);

        sections.initialize(0x1000);
        assert_eq!(sections.try_enter(0x1000, 1), EnterResult::Acquired);
        assert_eq!(sections.try_enter(0x1000, 1), EnterResult::Acquired);
        assert_eq!(sections.try_enter(0x1000, 2), EnterResult::Busy);
        assert!(sections.leave(0x1000, 1));
        assert_eq!(sections.try_enter(0x1000, 2), EnterResult::Busy);
        assert!(sections.leave(0x1000, 1));
        assert_eq!(sections.try_enter(0x1000, 2), EnterResult::Acquired);
    }

    #[test]
    fn cleanup_and_condition_wait_preserve_initialized_state() {
        let mut sections = CriticalSections::default();
        sections.initialize(0x2000);
        assert_eq!(sections.try_enter(0x2000, 3), EnterResult::Acquired);
        assert!(!sections.release_for_wait(0x2000, 4));
        assert!(sections.release_for_wait(0x2000, 3));
        assert_eq!(sections.try_enter(0x2000, 4), EnterResult::Acquired);

        sections.abandon(4);
        assert_eq!(sections.try_enter(0x2000, 5), EnterResult::Acquired);
        sections.delete(0x2000);
        assert_eq!(sections.try_enter(0x2000, 5), EnterResult::Invalid);
    }

    #[test]
    fn srw_locks_coordinate_shared_exclusive_and_thread_cleanup() {
        let mut locks = SrwLocks::default();
        assert_eq!(locks.try_acquire(0x3000, 1, true), EnterResult::Acquired);
        assert_eq!(locks.try_acquire(0x3000, 2, true), EnterResult::Acquired);
        assert_eq!(locks.try_acquire(0x3000, 3, false), EnterResult::Busy);
        assert!(locks.release(0x3000, 1, true));
        assert_eq!(locks.try_acquire(0x3000, 3, false), EnterResult::Busy);
        assert!(locks.release(0x3000, 2, true));
        assert_eq!(locks.try_acquire(0x3000, 3, false), EnterResult::Acquired);
        assert_eq!(locks.try_acquire(0x3000, 3, false), EnterResult::Busy);

        locks.abandon(3);
        assert_eq!(locks.try_acquire(0x3000, 4, true), EnterResult::Acquired);
        assert!(!locks.release(0x3000, 3, false));
        assert!(locks.release(0x3000, 4, true));
    }
}
