// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kernel CSPRNG: seeded from RDSEED/RDRAND (health-checked) plus TSC jitter,
//! reseeded periodically. If no hardware source passes its checks the RNG
//! still runs on jitter but reports "degraded", and key generation refuses.
use crate::sync::SpinLock;
use core::sync::atomic::{AtomicU8, Ordering};
use hkos_kernel::crypto::Drbg;

static DRBG: SpinLock<Option<Drbg>> = SpinLock::new(None);
/// 0 = unseeded, 1 = degraded (jitter only), 2 = hardware-seeded, 3 = self-test failed.
pub static STATE: AtomicU8 = AtomicU8::new(0);

fn rdrand() -> Option<u64> {
    if crate::arch::cpu::cpuid(1, 0).2 & (1 << 30) == 0 { return None; }
    for _ in 0..10 { let v: u64; let ok: u8; unsafe { core::arch::asm!("rdrand {0}", "setc {1}", out(reg) v, out(reg_byte) ok) }; if ok == 1 { return Some(v); } }
    None
}
fn rdseed() -> Option<u64> {
    let (_, ebx, _, _) = crate::arch::cpu::cpuid(7, 0);
    if ebx & (1 << 18) == 0 { return None; }
    for _ in 0..100 { let v: u64; let ok: u8; unsafe { core::arch::asm!("rdseed {0}", "setc {1}", out(reg) v, out(reg_byte) ok) }; if ok == 1 { return Some(v); } core::hint::spin_loop(); }
    None
}
/// Collect `n` hardware words; reject stuck outputs (e.g. all-ones RDRAND bug).
fn hardware(n: usize, buf: &mut alloc::vec::Vec<u8>) -> bool {
    let mut last = None;
    for _ in 0..n {
        let Some(v) = rdseed().or_else(rdrand) else { return false; };
        if v == 0 || v == u64::MAX || Some(v) == last { return false; }
        last = Some(v); buf.extend_from_slice(&v.to_le_bytes());
    }
    true
}
fn jitter(buf: &mut alloc::vec::Vec<u8>) {
    let mut prev = crate::arch::cpu::rdtsc();
    for i in 0..4096u32 {
        let mut x = i; for _ in 0..(prev & 31) { x = x.wrapping_mul(2654435761).rotate_left(5); }
        let now = crate::arch::cpu::rdtsc(); buf.extend_from_slice(&(now.wrapping_sub(prev) as u16 ^ x as u16).to_le_bytes()); prev = now;
    }
}
pub fn init() {
    if let Err(t) = hkos_kernel::crypto::self_test() { STATE.store(3, Ordering::SeqCst); crate::kprintln!("HKOS_CRYPTO_SELFTEST_FAILED {} (random and crypto services disabled)", t); return; }
    crate::kprintln!("HKOS_CRYPTO_SELFTEST_OK provider=v{}", hkos_kernel::crypto::PROVIDER_VERSION);
    let mut seed = alloc::vec::Vec::with_capacity(16384);
    let mut hw = (0..3).any(|_| { seed.clear(); hardware(8, &mut seed) });
    if !hw { let mut bytes = [0u8;64]; if (0..3).any(|_| crate::drivers::virtio_rng::seed(&mut bytes)) { seed.clear(); seed.extend_from_slice(&bytes); hw = true; crate::kprintln!("HKOS_ENTROPY_VIRTIO_OK"); } }
    jitter(&mut seed);
    *DRBG.lock() = Some(Drbg::new(&seed));
    STATE.store(if hw { 2 } else { 1 }, Ordering::SeqCst);
    if hw { crate::kprintln!("HKOS_ENTROPY_OK source=hardware+jitter"); } else { crate::kprintln!("HKOS_ENTROPY_DEGRADED source=jitter-only (hardware RNG missing or failed health check)"); }
    crate::audit::log(if hw { "entropy: seeded from hardware RNG" } else { "entropy: DEGRADED, jitter only" });
}
/// Retry a degraded source, never promote jitter-only entropy.
pub fn try_recover() -> bool {
    if STATE.load(Ordering::Acquire) != 1 { return STATE.load(Ordering::Acquire) == 2; }
    // Limit expensive recovery attempts across all callers to once per second.
    static NEXT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    let now = crate::time::uptime_ms();
    let next = NEXT.load(Ordering::Relaxed);
    if now < next || NEXT.compare_exchange(next, now.saturating_add(1000), Ordering::AcqRel, Ordering::Relaxed).is_err() { return STATE.load(Ordering::Acquire) == 2; }
    let mut seed = alloc::vec::Vec::with_capacity(64);
    if !hardware(8, &mut seed) {
        let mut bytes = [0u8;64];
        if !crate::drivers::virtio_rng::seed(&mut bytes) { return STATE.load(Ordering::Acquire) == 2; }
        seed.clear(); seed.extend_from_slice(&bytes);
    }
    let mut g = DRBG.lock();
    if STATE.load(Ordering::Acquire) != 1 { return STATE.load(Ordering::Acquire) == 2; }
    let Some(d) = g.as_mut() else { return false; };
    d.reseed(&seed);
    STATE.store(2, Ordering::Release);
    drop(g);
    crate::kprintln!("HKOS_ENTROPY_RECOVERED source=hardware");
    crate::audit::log("entropy: recovered hardware source");
    true
}
/// Fill with random bytes; Err if the RNG is unavailable.
pub fn fill(out: &mut [u8]) -> Result<(), ()> {
    static CALLS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    let mut entropy = alloc::vec::Vec::new();
    if CALLS.fetch_add(1, Ordering::Relaxed) % 1024 == 1023 {
        if !hardware(4, &mut entropy) {
            entropy.clear();
            let mut bytes = [0u8;64];
            if crate::drivers::virtio_rng::seed(&mut bytes) { entropy.extend_from_slice(&bytes); }
        }
    }
    let mut g = DRBG.lock(); let d = g.as_mut().ok_or(())?;
    if !entropy.is_empty() {
        d.reseed(&entropy);
        let _ = STATE.compare_exchange(1, 2, Ordering::AcqRel, Ordering::Acquire);
    }
    d.fill(out); Ok(())
}
pub fn u64() -> u64 { let mut b = [0u8; 8]; if fill(&mut b).is_err() { return crate::arch::cpu::rdtsc(); } u64::from_le_bytes(b) }
/// Material for long-term keys requires hardware-seeded state.
pub fn key_material(out: &mut [u8]) -> Result<(), ()> { if !try_recover() { return Err(()); } fill(out) }
pub fn status() -> &'static str { match STATE.load(Ordering::SeqCst) { 2 => "hardware-seeded", 1 => "DEGRADED (jitter only)", 3 => "disabled (self-test failed)", _ => "unseeded" } }
