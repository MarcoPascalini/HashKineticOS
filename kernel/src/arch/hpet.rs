// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! HPET (High Precision Event Timer): used as the calibration reference when present,
//! because many modern PCs gate or omit the legacy PIT.
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{AtomicU64, Ordering};

static BASE: AtomicU64 = AtomicU64::new(0);
static PERIOD_FS: AtomicU64 = AtomicU64::new(0);

fn r(off: u64) -> u64 { unsafe { read_volatile((BASE.load(Ordering::Relaxed) + off) as *const u64) } }
fn w(off: u64, v: u64) { unsafe { write_volatile((BASE.load(Ordering::Relaxed) + off) as *mut u64, v) } }

/// Map and start the HPET main counter. Returns the counter frequency in Hz.
pub fn init(phys: u64) -> Option<u64> {
    if phys == 0 { return None; }
    let v = match crate::mm::paging::map_mmio(phys, 0x400) { Ok(v) => v, Err(_) => { crate::kprintln!("HKOS_HPET cannot map {:#x}", phys); return None; } };
    BASE.store(v, Ordering::SeqCst);
    let cap = r(0);
    let period = cap >> 32; // femtoseconds per tick
    if period == 0 || period > 100_000_000 { BASE.store(0, Ordering::SeqCst); return None; }
    PERIOD_FS.store(period, Ordering::SeqCst);
    w(0x10, r(0x10) | 1); // ENABLE_CNF (legacy replacement left off)
    let a = r(0xF0); for _ in 0..10000 { core::hint::spin_loop(); }
    if r(0xF0) == a { BASE.store(0, Ordering::SeqCst); return None; } // counter not running
    Some(1_000_000_000_000_000 / period)
}
pub fn available() -> bool { BASE.load(Ordering::Relaxed) != 0 }
pub fn counter() -> u64 { r(0xF0) }
/// Independent observation clock only on a running, 64-bit main counter.
/// No fallback to a CPU-local timer or ambiguous 32-bit wrap.
pub fn observation_clock() -> Option<(u64, u64)> {
    if !available() || r(0) & (1 << 13) == 0 { return None; }
    let period = PERIOD_FS.load(Ordering::Acquire);
    if period == 0 { return None; }
    Some((counter(), period))
}
/// Busy-wait `us` microseconds on the HPET counter.
pub fn wait_us(us: u64) {
    let ticks = us * 1_000_000_000 / PERIOD_FS.load(Ordering::Relaxed).max(1);
    let start = counter();
    while counter().wrapping_sub(start) < ticks { core::hint::spin_loop(); }
}
