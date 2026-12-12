// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! High-resolution kernel timers (nanosecond-granularity deadlines on TSC/HPET + tick dispatch).
use crate::sync::SpinLock;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

pub type TimerCallback = fn(u64);

struct TimerEntry {
    id: u64,
    deadline_ns: u64,
    period_ns: u64,
    callback: TimerCallback,
    arg: u64,
}

static TIMERS: SpinLock<Vec<TimerEntry>> = SpinLock::new(Vec::new());
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static FIRED: AtomicU64 = AtomicU64::new(0);
static CANCELLED: AtomicU64 = AtomicU64::new(0);

#[inline]
pub fn now_ns() -> u64 {
    crate::time::uptime_ns()
}

/// Schedule a one-shot timer to fire after `delay_ns`. Returns the timer ID.
pub fn schedule_after_ns(delay_ns: u64, callback: TimerCallback, arg: u64) -> u64 {
    schedule_internal(delay_ns, 0, callback, arg)
}

/// Schedule a repeating timer every `period_ns`. Returns the timer ID.
pub fn schedule_periodic_ns(period_ns: u64, callback: TimerCallback, arg: u64) -> Option<u64> {
    if period_ns == 0 {
        return None;
    }
    Some(schedule_internal(period_ns, period_ns, callback, arg))
}

fn schedule_internal(delay_ns: u64, period_ns: u64, callback: TimerCallback, arg: u64) -> u64 {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let deadline_ns = now_ns().saturating_add(delay_ns);
    let mut list = TIMERS.lock();
    if list.len() < 512 {
        list.push(TimerEntry { id, deadline_ns, period_ns, callback, arg });
    }
    id
}

pub fn cancel(id: u64) -> bool {
    let mut list = TIMERS.lock();
    let before = list.len();
    list.retain(|e| e.id != id);
    let removed = list.len() != before;
    if removed {
        CANCELLED.fetch_add(1, Ordering::Relaxed);
    }
    removed
}

/// Poll and execute any timers whose nanosecond deadline has passed.
/// Never holds the timer list lock while running callbacks.
pub fn poll() {
    let now = now_ns();
    let due: Vec<(TimerCallback, u64)> = {
        let Some(mut list) = TIMERS.try_lock() else { return; };
        let mut fired = Vec::new();
        let mut i = 0;
        while i < list.len() {
            if list[i].deadline_ns <= now {
                let entry = list[i].callback;
                let arg = list[i].arg;
                fired.push((entry, arg));
                if list[i].period_ns > 0 {
                    list[i].deadline_ns = now.saturating_add(list[i].period_ns);
                    i += 1;
                } else {
                    list.swap_remove(i);
                }
            } else {
                i += 1;
            }
        }
        fired
    };
    if !due.is_empty() {
        FIRED.fetch_add(due.len() as u64, Ordering::Relaxed);
        for (cb, arg) in due {
            cb(arg);
        }
    }
}

/// High-resolution sleep: blocks for whole ticks, then completes sub-tick remainder via TSC/HPET.
pub fn sleep_ns(ns: u64) {
    if ns == 0 {
        return;
    }
    let target = now_ns().saturating_add(ns);
    let tick_ns = 1_000_000_000 / crate::time::HZ;
    if ns >= tick_ns {
        let ms = (ns - tick_ns / 2) / 1_000_000;
        if ms > 0 {
            crate::sched::sleep_ms(ms);
        }
    }
    let rem = target.saturating_sub(now_ns());
    if rem > 0 && rem < tick_ns {
        let us = rem.div_ceil(1000).min(10_000);
        if crate::arch::hpet::available() {
            crate::arch::hpet::wait_us(us);
        } else {
            crate::time::busy_wait_us(us);
        }
    }
}

pub fn stats() -> (u64, u64, usize) {
    let active = TIMERS.try_lock().map(|l| l.len()).unwrap_or(0);
    (FIRED.load(Ordering::Relaxed), CANCELLED.load(Ordering::Relaxed), active)
}
