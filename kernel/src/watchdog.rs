// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kernel watchdog: monitors per-CPU heartbeats for soft and hard lockups.
use crate::arch::percpu;
use crate::sync::SpinLock;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use hkos_kernel::events::{EventTopic, WatchdogState};

static ENABLED: AtomicBool = AtomicBool::new(false);
static LAST_CHECK_TICK: AtomicU64 = AtomicU64::new(0);
static STATE: SpinLock<WatchdogState> = SpinLock::new(WatchdogState::new(10_000, 30_000));

pub fn init() {
    let now = crate::time::uptime_ms();
    let mut s = STATE.lock();
    for i in 0..percpu::MAX_CPUS {
        if percpu::get(i).is_some_and(|c| c.online.load(Ordering::Relaxed)) {
            s.pet(i, now);
        }
    }
    ENABLED.store(true, Ordering::SeqCst);
    crate::kprintln!("HKOS_WATCHDOG_OK soft_ms=10000 hard_ms=30000");
}

#[inline]
pub fn pet(cpu: usize) {
    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    if let Some(mut s) = STATE.try_lock() {
        s.pet(cpu, crate::time::uptime_ms());
    }
}

/// Periodic check driven by CPU 0's timer tick (every 100 ticks / 1 s).
pub fn on_tick(tick: u64) {
    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let last = LAST_CHECK_TICK.load(Ordering::Relaxed);
    if tick.saturating_sub(last) < 100 {
        return;
    }
    if LAST_CHECK_TICK
        .compare_exchange(last, tick, Ordering::AcqRel, Ordering::Relaxed)
        .is_err()
    {
        return;
    }
    let mut online_mask = 0u64;
    for i in 0..percpu::MAX_CPUS.min(64) {
        if percpu::get(i).is_some_and(|c| c.online.load(Ordering::Relaxed)) {
            online_mask |= 1u64 << i;
        }
    }
    let alerts = {
        let Some(mut s) = STATE.try_lock() else { return; };
        s.check(crate::time::uptime_ms(), online_mask)
    };
    for a in alerts {
        crate::rawprintln!(
            "HKOS_WATCHDOG_ALERT cpu={} stalled_ms={} hard={}",
            a.cpu,
            a.stalled_ms,
            a.hard_lockup
        );
        if let Some(c) = percpu::get(a.cpu) {
            c.need_resched.store(true, Ordering::Relaxed);
        }
        let _ = crate::events::publish(
            EventTopic::WatchdogAlert,
            a.cpu as u64,
            alloc::format!("cpu {} stalled {} ms (hard={})", a.cpu, a.stalled_ms, a.hard_lockup),
        );
    }
}

pub fn total_trips() -> u64 {
    STATE.try_lock().map(|s| s.total_trips).unwrap_or(0)
}
