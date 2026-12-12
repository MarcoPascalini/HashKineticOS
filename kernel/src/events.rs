// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kernel event notification bus and waitable user-space Event capability objects.
use crate::sched::{self, WaitQueue};
use crate::sync::SpinLock;
use alloc::{string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
pub use hkos_kernel::events::{EventBus, EventTopic, KernelEvent};

static BUS: SpinLock<EventBus> = SpinLock::new(EventBus::new());
static WAITERS: WaitQueue = WaitQueue::new();

pub fn publish(topic: EventTopic, code: u64, message: String) -> u64 {
    let seq = {
        let mut bus = BUS.lock();
        bus.publish(crate::time::uptime_ms(), topic, code, message)
    };
    WAITERS.wake_all();
    seq
}

pub fn since(after_seq: u64, topic: Option<EventTopic>, max: usize) -> Vec<KernelEvent> {
    BUS.lock().since(after_seq, topic, max)
}

pub fn latest_seq() -> u64 {
    BUS.lock().latest_seq()
}

/// Waitable capability event object (manual-reset or auto-reset, plus generation counter).
pub struct EventObject {
    manual_reset: bool,
    signaled: AtomicBool,
    count: AtomicU64,
    waiters: WaitQueue,
}

impl EventObject {
    pub fn new(manual_reset: bool, initial_signaled: bool) -> Arc<Self> {
        Arc::new(Self {
            manual_reset,
            signaled: AtomicBool::new(initial_signaled),
            count: AtomicU64::new(if initial_signaled { 1 } else { 0 }),
            waiters: WaitQueue::new(),
        })
    }

    pub fn signal(&self) -> u64 {
        let seq = self.count.fetch_add(1, Ordering::AcqRel) + 1;
        self.signaled.store(true, Ordering::Release);
        if self.manual_reset {
            self.waiters.wake_all();
        } else {
            self.waiters.wake_one();
        }
        seq
    }

    pub fn reset(&self) {
        self.signaled.store(false, Ordering::Release);
    }

    pub fn is_signaled(&self) -> bool {
        self.signaled.load(Ordering::Acquire)
    }

    pub fn wait(&self, timeout_ms: Option<u64>) -> Result<u64, i64> {
        let deadline = timeout_ms.map(|ms| crate::time::ticks().saturating_add(crate::time::ms_to_ticks(ms).max(1)));
        loop {
            if self.manual_reset {
                if self.signaled.load(Ordering::Acquire) {
                    return Ok(self.count.load(Ordering::Acquire));
                }
            } else if self.signaled.swap(false, Ordering::AcqRel) {
                return Ok(self.count.load(Ordering::Acquire));
            }
            if let Some(d) = deadline {
                let now = crate::time::ticks();
                if now >= d {
                    return Err(crate::syscall::ETIMEDOUT);
                }
                self.waiters.prepare(Some(d - now));
            } else {
                self.waiters.prepare(None);
            }
            // Re-check after registration to close missed-wakeup window.
            if self.signaled.load(Ordering::Acquire) {
                self.waiters.remove(sched::current_tid());
                continue;
            }
            sched::schedule();
            if sched::current_killed() {
                self.waiters.remove(sched::current_tid());
                return Err(crate::syscall::EINTR);
            }
        }
    }
}
