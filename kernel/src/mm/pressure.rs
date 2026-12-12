// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Memory pressure notifications, quotas and OOM triage.
use crate::{sched::{self, WaitQueue}, sync::SpinLock};
use core::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use hkos_kernel::memory::{pressure as classify, Pressure};

static LEVEL: AtomicU8 = AtomicU8::new(Pressure::Normal as u8);
static LAST: SpinLock<u64> = SpinLock::new(0);
static WAITERS: WaitQueue = WaitQueue::new();
pub static EVENTS: AtomicU64 = AtomicU64::new(0);
pub static OOM_KILLS: AtomicU64 = AtomicU64::new(0);
pub static RECLAIMED: AtomicU64 = AtomicU64::new(0);

pub fn update() -> Pressure {
    let st = crate::mm::frame::stats();
    let p = classify(st.free, st.total); let old = LEVEL.swap(p as u8, Ordering::AcqRel);
    if old != p as u8 {
        *LAST.lock() = crate::time::uptime_ms(); EVENTS.fetch_add(1, Ordering::Relaxed); WAITERS.wake_all();
        crate::kprintln!("HKOS_MEMORY_PRESSURE level={} free={} total={}", p as u8, st.free, st.total);
    }
    p
}
pub fn level() -> u8 { LEVEL.load(Ordering::Acquire) }
pub fn wait_change(previous: u8, timeout_ms: u64) -> u8 {
    let until = crate::time::ticks().saturating_add(crate::time::ms_to_ticks(timeout_ms.min(60_000)));
    while level() == previous && crate::time::ticks() < until {
        WAITERS.prepare(Some(crate::time::ms_to_ticks(50))); sched::schedule();
        WAITERS.remove(sched::current_tid()); sched::reap();
        if sched::current_killed() { break; }
    }
    level()
}
/// Kill the largest eligible non-init process. The faulting process is excluded when another
/// candidate exists; if none exists the caller terminates itself on the unresolved fault.
pub fn triage(current: u64) -> Option<u64> {
    let list = crate::process::list();
    let candidates: alloc::vec::Vec<_> = list.iter().map(|i| (i.pid, i.pages, i.exited)).collect();
    let victim = hkos_kernel::memory::oom_victim(&candidates, current)?;
    crate::kprintln!("HKOS_OOM_VICTIM pid={} current={}", victim, current);
    crate::audit::log(&alloc::format!("oom kill pid={} requester={}", victim, current));
    if crate::process::kill(victim).is_ok() { OOM_KILLS.fetch_add(1, Ordering::Relaxed); Some(victim) } else { None }
}
pub fn stats() -> (u8, u64, u64, u64) { (level(), EVENTS.load(Ordering::Relaxed), OOM_KILLS.load(Ordering::Relaxed), RECLAIMED.load(Ordering::Relaxed)) }
