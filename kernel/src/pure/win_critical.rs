use alloc::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EnterResult {
    Acquired,
    Busy,
    Invalid,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConditionPoll {
    Pending,
    Woken,
    TimedOut,
    Invalid,
}

#[derive(Default)]
pub struct CriticalSections {
    entries: BTreeMap<u64, (Option<u64>, u32)>,
    condition_waiters: BTreeMap<u64, BTreeMap<u64, bool>>,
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
        for waiters in self.condition_waiters.values_mut() {
            waiters.remove(&tid);
        }
        self.condition_waiters
            .retain(|_, waiters| !waiters.is_empty());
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

    pub fn begin_condition_wait(&mut self, condition: u64, address: u64, tid: u64) -> bool {
        if !self.register_condition_wait(condition, tid) {
            return false;
        }
        if !self.release_for_wait(address, tid) {
            self.cancel_condition_wait(condition, tid);
            return false;
        }
        true
    }

    pub fn register_condition_wait(&mut self, condition: u64, tid: u64) -> bool {
        if self
            .condition_waiters
            .get(&condition)
            .is_some_and(|waiters| waiters.contains_key(&tid))
        {
            return false;
        }
        self.condition_waiters
            .entry(condition)
            .or_default()
            .insert(tid, false);
        true
    }

    pub fn cancel_condition_wait(&mut self, condition: u64, tid: u64) {
        let Some(waiters) = self.condition_waiters.get_mut(&condition) else {
            return;
        };
        waiters.remove(&tid);
        if waiters.is_empty() {
            self.condition_waiters.remove(&condition);
        }
    }

    pub fn wake_condition_one(&mut self, condition: u64) {
        if let Some(waiters) = self.condition_waiters.get_mut(&condition) {
            if let Some((_, notified)) = waiters.iter_mut().find(|(_, notified)| !**notified) {
                *notified = true;
            }
        }
    }

    pub fn wake_condition_all(&mut self, condition: u64) {
        if let Some(waiters) = self.condition_waiters.get_mut(&condition) {
            for notified in waiters.values_mut() {
                *notified = true;
            }
        }
    }

    pub fn poll_condition(
        &mut self,
        condition: u64,
        tid: u64,
        timeout: bool,
    ) -> ConditionPoll {
        let Some(waiters) = self.condition_waiters.get_mut(&condition) else {
            return ConditionPoll::Invalid;
        };
        let Some(notified) = waiters.get(&tid).copied() else {
            return ConditionPoll::Invalid;
        };
        if !notified && !timeout {
            return ConditionPoll::Pending;
        }
        waiters.remove(&tid);
        let result = if notified {
            ConditionPoll::Woken
        } else {
            ConditionPoll::TimedOut
        };
        if waiters.is_empty() {
            self.condition_waiters.remove(&condition);
        }
        result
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

    pub fn release_for_wait(&mut self, address: u64, tid: u64, shared: bool) -> bool {
        let Some((writer, readers)) = self.entries.get_mut(&address) else {
            return false;
        };
        if shared {
            if readers.get(&tid) != Some(&1) {
                return false;
            }
            readers.remove(&tid);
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MutexAcquireResult {
    Acquired,
    Abandoned,
    Busy,
    Invalid,
}

#[derive(Default)]
pub struct WindowsMutex {
    owner: Option<u64>,
    recursion: u32,
    abandoned: bool,
}

impl WindowsMutex {
    pub fn new(initial_owner: Option<u64>) -> Self {
        Self {
            owner: initial_owner,
            recursion: u32::from(initial_owner.is_some()),
            abandoned: false,
        }
    }

    pub fn try_acquire(&mut self, tid: u64) -> MutexAcquireResult {
        match self.owner {
            Some(owner) if owner == tid => {
                let Some(recursion) = self.recursion.checked_add(1) else {
                    return MutexAcquireResult::Invalid;
                };
                self.recursion = recursion;
                MutexAcquireResult::Acquired
            }
            Some(_) => MutexAcquireResult::Busy,
            None => {
                self.owner = Some(tid);
                self.recursion = 1;
                if core::mem::replace(&mut self.abandoned, false) {
                    MutexAcquireResult::Abandoned
                } else {
                    MutexAcquireResult::Acquired
                }
            }
        }
    }

    pub fn release(&mut self, tid: u64) -> bool {
        if self.owner != Some(tid) || self.recursion == 0 {
            return false;
        }
        self.recursion -= 1;
        if self.recursion == 0 {
            self.owner = None;
        }
        true
    }

    pub fn abandon(&mut self, tid: u64) {
        if self.owner == Some(tid) {
            self.owner = None;
            self.recursion = 0;
            self.abandoned = true;
        }
    }

    pub fn is_owned(&self) -> bool {
        self.owner.is_some()
    }

    pub fn is_owned_by(&self, tid: u64) -> bool {
        self.owner == Some(tid)
    }
}

#[derive(Default)]
pub struct CrtLocks {
    numbered: BTreeMap<i32, WindowsMutex>,
    files: BTreeMap<u64, WindowsMutex>,
    locales: WindowsMutex,
}

impl CrtLocks {
    pub fn try_numbered(&mut self, number:i32, tid:u64)->MutexAcquireResult {
        if number<0 {return MutexAcquireResult::Invalid;}
        if number==12 {return self.try_lock_locales(tid);}
        self.numbered.entry(number).or_default().try_acquire(tid)
    }

    pub fn release_numbered(&mut self, number:i32, tid:u64)->bool {
        if number==12 {return self.unlock_locales(tid);}
        let Some(lock)=self.numbered.get_mut(&number) else{return false;};
        if !lock.release(tid) {return false;}
        if !lock.is_owned() {self.numbered.remove(&number);}
        true
    }

    pub fn try_file_lock(&mut self, file: u64, tid: u64) -> MutexAcquireResult {
        if file == 0 {
            return MutexAcquireResult::Invalid;
        }
        self.files.entry(file).or_default().try_acquire(tid)
    }

    pub fn unlock_file(&mut self, file: u64, tid: u64) -> bool {
        self.files.get_mut(&file).is_some_and(|lock| lock.release(tid))
    }

    pub fn close_file(&mut self, file: u64, tid: u64) -> bool {
        if self.files.get(&file).is_some_and(|lock| lock.is_owned() && !lock.is_owned_by(tid)) {
            return false;
        }
        self.files.remove(&file);
        true
    }

    pub fn try_lock_locales(&mut self, tid: u64) -> MutexAcquireResult {
        self.locales.try_acquire(tid)
    }

    pub fn unlock_locales(&mut self, tid: u64) -> bool {
        self.locales.release(tid)
    }

    pub fn abandon_thread(&mut self, tid: u64) {
        for lock in self.files.values_mut() {
            lock.abandon(tid);
        }
        self.numbered.retain(|_,lock| {
            lock.abandon(tid);
            lock.is_owned()
        });
        self.locales.abandon(tid);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ConditionPoll, CrtLocks, CriticalSections, EnterResult, MutexAcquireResult, SrwLocks,
        WindowsMutex,
    };

    #[test]
    fn numbered_crt_locks_are_recursive_owned_and_reclaimed() {
        use MutexAcquireResult::*;
        let mut locks=CrtLocks::default();
        assert_eq!(locks.try_numbered(-1,1),Invalid);
        assert_eq!(locks.try_numbered(8,1),Acquired);
        assert_eq!(locks.try_numbered(8,1),Acquired);
        assert!(!locks.release_numbered(8,2));
        assert!(locks.release_numbered(8,1));
        assert_eq!(locks.try_numbered(8,2),Busy);
        assert_eq!(locks.try_numbered(9,2),Acquired);
        locks.abandon_thread(1);
        assert_eq!(locks.try_numbered(8,2),Acquired);
        assert!(locks.release_numbered(9,2));
        assert!(locks.release_numbered(8,2));
        assert!(locks.numbered.is_empty());
        assert_eq!(locks.try_numbered(12,1),Acquired);
        assert_eq!(locks.try_lock_locales(2),Busy);
        assert!(locks.release_numbered(12,1));
    }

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

    #[test]
    fn srw_condition_wait_requires_single_owned_lock_and_releases_it() {
        let mut locks = SrwLocks::default();
        assert_eq!(locks.try_acquire(0x3500, 1, true), EnterResult::Acquired);
        assert_eq!(locks.try_acquire(0x3500, 1, true), EnterResult::Acquired);
        assert!(!locks.release_for_wait(0x3500, 1, true));
        assert!(locks.release(0x3500, 1, true));
        assert!(locks.release_for_wait(0x3500, 1, true));
        assert_eq!(locks.try_acquire(0x3500, 2, false), EnterResult::Acquired);
        assert!(locks.release(0x3500, 2, false));
        assert_eq!(locks.try_acquire(0x3500, 1, true), EnterResult::Acquired);
        assert!(locks.release(0x3500, 1, true));

        assert_eq!(locks.try_acquire(0x3500, 3, false), EnterResult::Acquired);
        assert!(!locks.release_for_wait(0x3500, 4, false));
        assert!(locks.release_for_wait(0x3500, 3, false));
        assert_eq!(locks.try_acquire(0x3500, 4, true), EnterResult::Acquired);
        assert!(locks.release(0x3500, 4, true));
    }

    #[test]
    fn abandoned_mutex_is_reported_once_and_recursion_is_owned() {
        let mut mutex = WindowsMutex::new(Some(1));
        assert_eq!(mutex.try_acquire(2), MutexAcquireResult::Busy);
        assert_eq!(mutex.try_acquire(1), MutexAcquireResult::Acquired);
        assert!(mutex.release(1));
        mutex.abandon(1);

        assert_eq!(mutex.try_acquire(2), MutexAcquireResult::Abandoned);
        assert_eq!(mutex.try_acquire(3), MutexAcquireResult::Busy);
        assert_eq!(mutex.try_acquire(2), MutexAcquireResult::Acquired);
        assert!(mutex.release(2));
        assert!(mutex.release(2));
        assert!(!mutex.release(1));
        assert_eq!(mutex.try_acquire(3), MutexAcquireResult::Acquired);
    }

    #[test]
    fn crt_file_and_locale_locks_are_owned_recursive_and_recoverable() {
        let mut locks = CrtLocks::default();
        assert_eq!(locks.try_file_lock(0, 1), MutexAcquireResult::Invalid);
        assert_eq!(locks.try_file_lock(0x1000, 1), MutexAcquireResult::Acquired);
        assert_eq!(locks.try_file_lock(0x1000, 1), MutexAcquireResult::Acquired);
        assert_eq!(locks.try_file_lock(0x1000, 2), MutexAcquireResult::Busy);
        assert_eq!(locks.try_file_lock(0x2000, 2), MutexAcquireResult::Acquired);
        assert!(!locks.close_file(0x1000, 2));
        assert!(locks.unlock_file(0x1000, 1));
        assert!(!locks.close_file(0x1000, 2));
        assert!(locks.unlock_file(0x1000, 1));
        assert!(locks.close_file(0x1000, 2));
        assert!(locks.close_file(0x2000, 2));
        assert!(!locks.unlock_file(0x2000, 2));

        assert_eq!(locks.try_file_lock(0x3000, 1), MutexAcquireResult::Acquired);
        assert!(locks.close_file(0x3000, 1));
        assert!(!locks.unlock_file(0x3000, 1));

        assert_eq!(locks.try_lock_locales(1), MutexAcquireResult::Acquired);
        assert_eq!(locks.try_lock_locales(2), MutexAcquireResult::Busy);
        locks.abandon_thread(1);
        assert_eq!(locks.try_lock_locales(2), MutexAcquireResult::Abandoned);
        assert!(locks.unlock_locales(2));
    }

    #[test]
    fn condition_wakes_are_bound_to_registered_waiters() {
        let mut sections = CriticalSections::default();
        sections.initialize(0x4000);
        sections.wake_condition_one(0x5000);
        assert_eq!(
            sections.poll_condition(0x5000, 1, false),
            ConditionPoll::Invalid
        );

        assert_eq!(sections.try_enter(0x4000, 1), EnterResult::Acquired);
        assert!(!sections.begin_condition_wait(0x5000, 0x4000, 2));
        assert!(sections.begin_condition_wait(0x5000, 0x4000, 1));
        assert_eq!(
            sections.try_enter(0x4000, 2),
            EnterResult::Acquired
        );
        assert!(sections.leave(0x4000, 2));
        assert_eq!(
            sections.poll_condition(0x5000, 1, false),
            ConditionPoll::Pending
        );

        sections.wake_condition_one(0x5000);
        assert_eq!(
            sections.poll_condition(0x5000, 1, false),
            ConditionPoll::Woken
        );
        assert_eq!(sections.try_enter(0x4000, 1), EnterResult::Acquired);
        assert!(sections.leave(0x4000, 1));
        assert_eq!(sections.try_enter(0x4000, 1), EnterResult::Acquired);
        assert!(sections.begin_condition_wait(0x5000, 0x4000, 1));
        assert_eq!(
            sections.poll_condition(0x5000, 1, true),
            ConditionPoll::TimedOut
        );
        assert_eq!(sections.try_enter(0x4000, 1), EnterResult::Acquired);
        assert!(sections.begin_condition_wait(0x5000, 0x4000, 1));
        sections.abandon(1);
        assert_eq!(
            sections.poll_condition(0x5000, 1, false),
            ConditionPoll::Invalid
        );
    }

    #[test]
    fn wake_all_notifies_every_waiter_without_retaining_a_future_wake() {
        let mut sections = CriticalSections::default();
        sections.initialize(0x6000);
        assert_eq!(sections.try_enter(0x6000, 1), EnterResult::Acquired);
        assert!(sections.begin_condition_wait(0x7000, 0x6000, 1));
        assert_eq!(sections.try_enter(0x6000, 2), EnterResult::Acquired);
        assert!(sections.begin_condition_wait(0x7000, 0x6000, 2));

        sections.wake_condition_all(0x7000);
        assert_eq!(
            sections.poll_condition(0x7000, 1, false),
            ConditionPoll::Woken
        );
        assert_eq!(
            sections.poll_condition(0x7000, 2, false),
            ConditionPoll::Woken
        );
        sections.wake_condition_one(0x7000);
        assert_eq!(
            sections.poll_condition(0x7000, 3, false),
            ConditionPoll::Invalid
        );
    }
}
