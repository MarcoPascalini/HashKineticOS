use alloc::collections::BTreeSet;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InitOnceState {
    Uninitialized,
    Synchronous { owner: u64 },
    Asynchronous { owners: BTreeSet<u64> },
    Complete { context: u64, asynchronous: bool },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BeginResult {
    Started,
    Complete(u64),
    Pending,
    NotComplete,
    ModeMismatch,
    Reentrant,
}

impl Default for InitOnceState {
    fn default() -> Self {
        Self::Uninitialized
    }
}

impl InitOnceState {
    pub fn begin(&mut self, tid: u64, asynchronous: bool, check_only: bool) -> BeginResult {
        match self {
            Self::Uninitialized if check_only => BeginResult::NotComplete,
            Self::Uninitialized if asynchronous => {
                let mut owners = BTreeSet::new();
                owners.insert(tid);
                *self = Self::Asynchronous { owners };
                BeginResult::Started
            }
            Self::Uninitialized => {
                *self = Self::Synchronous { owner: tid };
                BeginResult::Started
            }
            Self::Synchronous { .. } if asynchronous => BeginResult::ModeMismatch,
            Self::Synchronous { owner } if *owner == tid && !check_only => BeginResult::Reentrant,
            Self::Synchronous { .. } => BeginResult::Pending,
            Self::Asynchronous { .. } if !asynchronous => BeginResult::ModeMismatch,
            Self::Asynchronous { .. } if check_only => BeginResult::Pending,
            Self::Asynchronous { owners } if owners.contains(&tid) => BeginResult::Reentrant,
            Self::Asynchronous { owners } => {
                owners.insert(tid);
                BeginResult::Started
            }
            Self::Complete {
                asynchronous: mode, ..
            } if *mode != asynchronous => BeginResult::ModeMismatch,
            Self::Complete { context, .. } => BeginResult::Complete(*context),
        }
    }

    pub fn complete(
        &mut self,
        tid: u64,
        asynchronous: bool,
        failed: bool,
        context: u64,
    ) -> bool {
        if context & 3 != 0 || (asynchronous && failed) || (failed && context != 0) {
            return false;
        }
        match self {
            Self::Synchronous { owner } if !asynchronous && *owner == tid => {
                *self = if failed {
                    Self::Uninitialized
                } else {
                    Self::Complete {
                        context,
                        asynchronous: false,
                    }
                };
                true
            }
            Self::Asynchronous { owners } if asynchronous => {
                if !owners.remove(&tid) {
                    return false;
                }
                *self = Self::Complete {
                    context,
                    asynchronous: true,
                };
                true
            }
            _ => false,
        }
    }

    pub fn abandon(&mut self, tid: u64) {
        match self {
            Self::Synchronous { owner } if *owner == tid => *self = Self::Uninitialized,
            Self::Asynchronous { owners } => {
                owners.remove(&tid);
                if owners.is_empty() {
                    *self = Self::Uninitialized;
                }
            }
            _ => {}
        }
    }

    pub fn is_uninitialized(&self) -> bool {
        matches!(self, Self::Uninitialized)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synchronous_initialization_serializes_and_publishes_context() {
        let mut once = InitOnceState::default();
        assert_eq!(once.begin(1, false, false), BeginResult::Started);
        assert_eq!(once.begin(2, false, false), BeginResult::Pending);
        assert_eq!(once.begin(3, false, true), BeginResult::Pending);
        assert!(once.complete(1, false, false, 0x1000));
        assert_eq!(once.begin(2, false, false), BeginResult::Complete(0x1000));
    }

    #[test]
    fn check_only_and_failed_initialization_do_not_create_false_completion() {
        let mut once = InitOnceState::default();
        assert_eq!(once.begin(1, false, true), BeginResult::NotComplete);
        assert!(once.is_uninitialized());
        assert_eq!(once.begin(1, false, false), BeginResult::Started);
        assert!(once.complete(1, false, true, 0));
        assert!(once.is_uninitialized());
        assert_eq!(once.begin(2, false, false), BeginResult::Started);
    }

    #[test]
    fn asynchronous_attempts_compete_and_reject_wrong_modes() {
        let mut once = InitOnceState::default();
        assert_eq!(once.begin(1, true, false), BeginResult::Started);
        assert_eq!(once.begin(2, true, false), BeginResult::Started);
        assert_eq!(once.begin(3, false, false), BeginResult::ModeMismatch);
        assert!(once.complete(2, true, false, 0x2000));
        assert!(!once.complete(1, true, false, 0x3000));
        assert_eq!(once.begin(4, true, false), BeginResult::Complete(0x2000));
    }

    #[test]
    fn abandoned_initializer_allows_a_new_attempt() {
        let mut once = InitOnceState::default();
        assert_eq!(once.begin(1, false, false), BeginResult::Started);
        once.abandon(1);
        assert!(once.is_uninitialized());
        assert_eq!(once.begin(2, false, false), BeginResult::Started);
    }
}
