// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kernel time: periodic APIC tick, TSC-based monotonic clock, delays.
use crate::arch::{cpu, percpu};
use core::sync::atomic::{AtomicU64, Ordering};

pub const HZ: u64 = 100;
pub static TICKS: AtomicU64 = AtomicU64::new(0);
static TSC_HZ: AtomicU64 = AtomicU64::new(0);
static TSC_BOOT: AtomicU64 = AtomicU64::new(0);

pub fn set_tsc_hz(hz: u64) { TSC_HZ.store(hz, Ordering::SeqCst); TSC_BOOT.store(cpu::rdtsc(), Ordering::SeqCst); }
pub fn tsc_hz() -> u64 { TSC_HZ.load(Ordering::Relaxed) }

pub fn on_timer() {
    if percpu::ready() {
        let c = percpu::current();
        let tick = c.ticks.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        crate::arch::apic::sample_msi_on_tick(tick);
        crate::arch::apic::observe_msi_epoch(tick);
        if c.index == 0 {
            TICKS.fetch_add(1, Ordering::Relaxed);
            crate::timer::poll();
        }
    }
}
pub fn ticks() -> u64 { TICKS.load(Ordering::Relaxed) }
/// Milliseconds since calibration (TSC when available, else timer ticks).
pub fn uptime_ms() -> u64 {
    let hz = tsc_hz();
    if hz > 0 { (cpu::rdtsc() - TSC_BOOT.load(Ordering::Relaxed)) / (hz / 1000).max(1) } else { ticks() * 1000 / HZ }
}
pub fn uptime_ns() -> u64 {
    let hz = tsc_hz();
    if hz > 0 { let d = cpu::rdtsc() - TSC_BOOT.load(Ordering::Relaxed); ((d as u128) * 1_000_000_000 / hz as u128) as u64 } else { ticks() * (1_000_000_000 / HZ) }
}
pub fn busy_wait_us(us: u64) {
    let hz = tsc_hz();
    if hz == 0 { let mut left = us; while left > 0 { let n = left.min(5000); crate::arch::pit::wait_ticks(((n * 1193182) / 1_000_000).max(1) as u16); left -= n; } return; }
    let end = cpu::rdtsc() + us * hz / 1_000_000;
    while cpu::rdtsc() < end { core::hint::spin_loop(); }
}
pub fn ms_to_ticks(ms: u64) -> u64 { (ms * HZ).div_ceil(1000) }
