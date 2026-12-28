// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Local APIC (xAPIC MMIO or x2APIC MSR mode), timer and IPIs.
use super::cpu;
use crate::mm::paging::map_mmio_checked;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static BASE: AtomicU64 = AtomicU64::new(0);
static X2: AtomicBool = AtomicBool::new(false);
pub static TICKS_PER_10MS: AtomicU64 = AtomicU64::new(0);

pub const ID: u32 = 0x20; pub const VERSION: u32 = 0x30; pub const TPR: u32 = 0x80; pub const EOI: u32 = 0xB0;
pub const SVR: u32 = 0xF0; pub const ESR: u32 = 0x280; pub const ICR_LOW: u32 = 0x300; pub const ICR_HIGH: u32 = 0x310;
pub const LVT_TIMER: u32 = 0x320; pub const LVT_LINT0: u32 = 0x350; pub const LVT_LINT1: u32 = 0x360; pub const LVT_ERROR: u32 = 0x370;
pub const TIMER_INIT: u32 = 0x380; pub const TIMER_CURRENT: u32 = 0x390; pub const TIMER_DIV: u32 = 0x3E0;

pub fn read(reg: u32) -> u32 {
    if X2.load(Ordering::Relaxed) { unsafe { cpu::rdmsr(0x800 + (reg >> 4)) as u32 } }
    else { unsafe { core::ptr::read_volatile((BASE.load(Ordering::Relaxed) + reg as u64) as *const u32) } }
}
pub fn write(reg: u32, v: u32) {
    if X2.load(Ordering::Relaxed) { unsafe { cpu::wrmsr(0x800 + (reg >> 4), v as u64) } }
    else { unsafe { core::ptr::write_volatile((BASE.load(Ordering::Relaxed) + reg as u64) as *mut u32, v) } }
}
pub fn eoi() { if BASE.load(Ordering::Relaxed) != 0 || X2.load(Ordering::Relaxed) { write(EOI, 0); } }
pub fn id() -> u32 { if X2.load(Ordering::Relaxed) { read(ID) } else { read(ID) >> 24 } }
pub fn is_x2apic() -> bool { X2.load(Ordering::Relaxed) }

/// Select the access mode once (BSP): honour firmware-enabled x2APIC.
pub fn select_mode(physical_base: u64) -> Result<(), &'static str> {
    let msr = unsafe { cpu::rdmsr(cpu::MSR_APIC_BASE) };
    let x2 = msr & (1 << 10) != 0;
    if !x2 {
        if msr & 0x000f_ffff_ffff_f000 != physical_base {
            return Err("MADT and CPU disagree on local APIC address");
        }
        let base = map_mmio_checked(physical_base, 4096).map_err(|_| "invalid local APIC mapping")?;
        BASE.store(base, Ordering::SeqCst);
    }
    X2.store(x2, Ordering::SeqCst);
    Ok(())
}

/// Enable and configure the calling CPU's local APIC.
pub fn init_local(nmi_lint: Option<u8>) {
    unsafe {
        let mut msr = cpu::rdmsr(cpu::MSR_APIC_BASE);
        msr |= 1 << 11; if X2.load(Ordering::Relaxed) { msr |= 1 << 10; }
        cpu::wrmsr(cpu::MSR_APIC_BASE, msr);
    }
    write(TPR, 0);
    write(LVT_LINT0, 1 << 16);
    write(LVT_LINT1, 1 << 16);
    if let Some(l) = nmi_lint { write(if l == 0 { LVT_LINT0 } else { LVT_LINT1 }, 0x400); }
    write(LVT_ERROR, super::idt::VEC_APIC_ERROR as u32);
    write(ESR, 0); write(ESR, 0);
    write(SVR, 0x100 | super::idt::VEC_SPURIOUS as u32);
    write(LVT_TIMER, 1 << 16);
    eoi();
}

/// Measure the APIC timer against a 10 ms HPET/PIT window (median of 3 samples + CPUID TSC cross-check).
pub fn calibrate() -> (u64, u64) {
    let mut samples = [(0u64, 0u64); 3];
    for s in &mut samples {
        write(TIMER_DIV, 0x3); // divide by 16
        write(LVT_TIMER, 1 << 16);
        write(TIMER_INIT, u32::MAX);
        let t0 = cpu::rdtsc();
        if super::hpet::available() { super::hpet::wait_us(10_000); } else { super::pit::wait_10ms(); }
        let t1 = cpu::rdtsc();
        let elapsed = (u32::MAX - read(TIMER_CURRENT)) as u64;
        write(TIMER_INIT, 0);
        *s = (elapsed, t1.saturating_sub(t0));
    }
    samples.sort_unstable_by_key(|s| s.1);
    let (mut elapsed, tsc_delta) = samples[1];
    let mut tsc_hz = tsc_delta.saturating_mul(100);
    let max_leaf = cpu::cpuid(0, 0).0;
    let mut cpuid_tsc = 0u64;
    if max_leaf >= 0x15 {
        let (eax, ebx, ecx, _) = cpu::cpuid(0x15, 0);
        if eax != 0 && ebx != 0 && ecx != 0 {
            cpuid_tsc = (ecx as u64).saturating_mul(ebx as u64) / (eax as u64);
        }
    }
    if cpuid_tsc == 0 && max_leaf >= 0x16 {
        let (eax, _, _, _) = cpu::cpuid(0x16, 0);
        let mhz = (eax & 0xffff) as u64;
        if mhz != 0 { cpuid_tsc = mhz * 1_000_000; }
    }
    if cpuid_tsc >= 100_000_000 && tsc_hz > 0 && tsc_hz < cpuid_tsc / 2 {
        elapsed = (elapsed as u128 * cpuid_tsc as u128 / tsc_hz as u128) as u64;
        tsc_hz = cpuid_tsc;
    }
    TICKS_PER_10MS.store(elapsed, Ordering::SeqCst);
    (elapsed, tsc_hz)
}

/// Start a periodic timer at `hz` on the calling CPU.
pub fn start_timer(hz: u64) {
    let per = TICKS_PER_10MS.load(Ordering::Relaxed) * 100 / hz;
    write(TIMER_DIV, 0x3);
    write(LVT_TIMER, (1 << 17) | super::idt::VEC_TIMER as u32);
    write(TIMER_INIT, per.max(1) as u32);
}

fn wait_icr() { if !X2.load(Ordering::Relaxed) { let mut n = 0; while read(ICR_LOW) & (1 << 12) != 0 && n < 1_000_000 { n += 1; core::hint::spin_loop(); } } }
/// Send an IPI. `kind`: delivery mode bits (0x000 fixed, 0x400 NMI, 0x500 INIT, 0x600 SIPI).
pub fn send_ipi(dest: u32, vector: u8, kind: u32) {
    let low = kind | vector as u32 | (1 << 14);
    if X2.load(Ordering::Relaxed) { unsafe { cpu::wrmsr(0x830, ((dest as u64) << 32) | low as u64); } }
    else { wait_icr(); write(ICR_HIGH, dest << 24); write(ICR_LOW, low); wait_icr(); }
}
pub fn send_init(dest: u32) {
    if X2.load(Ordering::Relaxed) { unsafe { cpu::wrmsr(0x830, ((dest as u64) << 32) | 0x4500); } }
    else { wait_icr(); write(ICR_HIGH, dest << 24); write(ICR_LOW, 0x4500); wait_icr(); }
}
/// Broadcast to all CPUs except self (shorthand 11).
pub fn broadcast_others(vector: u8, kind: u32) {
    let low = (3 << 18) | (1 << 14) | kind | vector as u32;
    if X2.load(Ordering::Relaxed) { unsafe { cpu::wrmsr(0x830, low as u64); } }
    else { wait_icr(); write(ICR_HIGH, 0); write(ICR_LOW, low); wait_icr(); }
}

/// Read-only MSI-range bitmap, sampled on the calling CPU with IRQs disabled.
/// Each bank covers 32 vectors starting at 0x60; hardware may still deliver.
fn local_msi_bitmap() -> Option<(u32, [u32; 4], [u32; 4])> {
    let was_enabled = cpu::interrupts_enabled();
    cpu::disable_interrupts();
    let result = if (!is_x2apic() && BASE.load(Ordering::Relaxed) == 0) ||
        unsafe { cpu::rdmsr(cpu::MSR_APIC_BASE) } & (1 << 11) == 0 {
        None
    } else {
        let mut pending = [0; 4];
        let mut servicing = [0; 4];
        for bank in 3..=6 {
            let mask = if bank == 4 { !1u32 } else { u32::MAX };
            pending[(bank - 3) as usize] = read(0x200 + bank * 0x10) & mask;
            servicing[(bank - 3) as usize] = read(0x100 + bank * 0x10) & mask;
        }
        Some((id(), pending, servicing))
    };
    if was_enabled { cpu::enable_interrupts(); }
    result
}

pub fn local_msi_snapshot() -> Option<(u32, u32, u32)> {
    let (id, p, q) = local_msi_bitmap()?;
    Some((id, p.iter().map(|v| v.count_ones()).sum(), q.iter().map(|v| v.count_ones()).sum()))
}

// One atomic word per CPU: valid bit, local timer sequence, ISR and IRR counts.
// Periodic observations are asynchronous diagnostics, never a drain barrier.
static MSI_SAMPLES: [AtomicU64; super::percpu::MAX_CPUS] =
    [const { AtomicU64::new(0) }; super::percpu::MAX_CPUS];

pub fn sample_msi_on_tick(tick: u64) {
    if tick % 10 != 0 { return; }
    let index = super::percpu::index();
    if let Some(slot) = MSI_SAMPLES.get(index) {
        let value = local_msi_snapshot().map(|(_, pending, servicing)|
            (1u64 << 63) | ((tick & ((1u64 << 47) - 1)) << 16) |
            ((servicing as u64) << 8) | pending as u64).unwrap_or(0);
        slot.store(value, Ordering::Release);
    }
}

/// Returns counts and age in local timer ticks; absent/stale samples are not zero.
pub fn cpu_msi_sample(index: usize, tick: u64) -> Option<(u32, u32, u64)> {
    let value = MSI_SAMPLES.get(index)?.load(Ordering::Acquire);
    if value >> 63 == 0 { return None; }
    let mask = (1u64 << 47) - 1;
    let age = (tick & mask).wrapping_sub((value >> 16) & mask) & mask;
    Some(((value & 255) as u32, ((value >> 8) & 255) as u32, age))
}

// A common BSP-issued observation generation. Each online CPU acknowledges
// independently on its timer; no IPI, blocking wait, or drain authorization.
static MSI_PARTICIPANTS: AtomicU64 = AtomicU64::new(0);

pub fn msi_online_mask() -> u64 {
    let mut mask = 0u64;
    for index in 0..super::percpu::MAX_CPUS {
        if super::percpu::get(index).is_some_and(|c| c.online.load(Ordering::Acquire)) { mask |= 1u64 << index; }
    }
    mask
}

pub fn msi_participants() -> u64 { MSI_PARTICIPANTS.load(Ordering::Acquire) }

static MSI_EPOCH: AtomicU64 = AtomicU64::new(0);
static MSI_CLOCK_START: AtomicU64 = AtomicU64::new(0);
static MSI_CLOCK_VALID: AtomicBool = AtomicBool::new(false);
static MSI_ACKS: [AtomicU64; super::percpu::MAX_CPUS] =
    [const { AtomicU64::new(0) }; super::percpu::MAX_CPUS];

// Single writer per CPU. Invalidate the acknowledgment before replacing banks.
static MSI_PENDING: [[AtomicU64; 2]; super::percpu::MAX_CPUS] =
    [const { [const { AtomicU64::new(0) }; 2] }; super::percpu::MAX_CPUS];
static MSI_SERVICING: [[AtomicU64; 2]; super::percpu::MAX_CPUS] =
    [const { [const { AtomicU64::new(0) }; 2] }; super::percpu::MAX_CPUS];

// Each slot has a single writer: its CPU's local timer interrupt.
static CLOCK_LAST: [AtomicU64; super::percpu::MAX_CPUS] =
    [const { AtomicU64::new(0) }; super::percpu::MAX_CPUS];
static CLOCK_PROGRESS: [AtomicU64; super::percpu::MAX_CPUS] =
    [const { AtomicU64::new(0) }; super::percpu::MAX_CPUS];
static CLOCK_FAULT: AtomicBool = AtomicBool::new(false);

pub fn msi_clock_fault() -> bool { CLOCK_FAULT.load(Ordering::Acquire) }

fn monitor_clock(index: usize, tick: u64) {
    if tick == 0 || msi_clock_fault() { return; }
    let Some((now, _)) = super::hpet::observation_clock() else { return; };
    let (Some(last), Some(progress)) = (CLOCK_LAST.get(index), CLOCK_PROGRESS.get(index)) else { return; };
    let previous_tick = progress.load(Ordering::Relaxed);
    let previous = last.load(Ordering::Relaxed);
    if previous_tick != 0 && hkos_kernel::msi::observation_clock_fault(previous, now, previous_tick, tick) {
        CLOCK_FAULT.store(true, Ordering::Release);
        return;
    }
    if previous_tick == 0 || now != previous {
        last.store(now, Ordering::Relaxed);
        progress.store(tick, Ordering::Relaxed);
    }
}

pub fn observe_msi_epoch(tick: u64) {
    let index = super::percpu::index();
    monitor_clock(index, tick);
    if index == 0 && tick % hkos_kernel::msi::OBSERVATION_PERIOD == 0 {
        // Saturate rather than reuse an old generation.
        let next = tick / hkos_kernel::msi::OBSERVATION_PERIOD;
        if next > msi_observation_epoch() && next <= (u64::MAX >> 16) {
            // Invalidate the previous generation before replacing its membership.
            MSI_EPOCH.store(0, Ordering::SeqCst);
            MSI_PARTICIPANTS.store(msi_online_mask(), Ordering::SeqCst);
            let clock = super::hpet::observation_clock();
            MSI_CLOCK_START.store(clock.map_or(0, |(now, _)| now), Ordering::SeqCst);
            MSI_CLOCK_VALID.store(clock.is_some(), Ordering::SeqCst);
            MSI_EPOCH.store(next, Ordering::SeqCst);
        }
    }
    let epoch = MSI_EPOCH.load(Ordering::Acquire);
    if !msi_observation_open(epoch) || msi_participants() & (1u64 << index) == 0 { return; }
    if let Some(slot) = MSI_ACKS.get(index) {
        if slot.load(Ordering::Relaxed) >> 16 != epoch {
        if let Some((_, p, q)) = local_msi_bitmap() {
            if !msi_observation_open(epoch) || msi_observation_epoch() != epoch { return; }
            slot.store(0, Ordering::SeqCst);
            for i in 0..2 {
                MSI_PENDING[index][i].store(p[i*2] as u64 | ((p[i*2+1] as u64) << 32), Ordering::SeqCst);
                MSI_SERVICING[index][i].store(q[i*2] as u64 | ((q[i*2+1] as u64) << 32), Ordering::SeqCst);
            }
            let pending: u32 = p.iter().map(|v| v.count_ones()).sum();
            let servicing: u32 = q.iter().map(|v| v.count_ones()).sum();
            slot.store((epoch << 16) | ((servicing as u64) << 8) | pending as u64,
                Ordering::SeqCst);
        }
    }
    }
    // Timer context never waits for a diagnostic reader.
    let token = current_msi_request();
    if token != 0 && token >> 8 == epoch {
        if let Some(mut completion) = MSI_COMPLETION.try_lock() {
            if completion.is_none() {
                if let Some((members, ack, active)) = msi_request_status(token) {
                    if hkos_kernel::msi::observation_complete(members, ack, active) {
                        *completion = Some((token, members, active));
                    }
                }
            }
        }
    }
}

pub fn msi_observation_epoch() -> u64 { MSI_EPOCH.load(Ordering::Acquire) }

/// None means no independent clock or a concurrent generation transition.
pub fn msi_clock_open(epoch: u64) -> Option<bool> {
    if epoch == 0 || msi_observation_epoch() != epoch { return None; }
    if msi_clock_fault() { return Some(false); }
    if !MSI_CLOCK_VALID.load(Ordering::Acquire) { return None; }
    let start = MSI_CLOCK_START.load(Ordering::Acquire);
    let Some((now, period)) = super::hpet::observation_clock() else { return Some(false); };
    if msi_observation_epoch() != epoch { return None; }
    Some(!msi_clock_fault() && hkos_kernel::msi::hardware_observation_open(start, now, period))
}
/// BSP deadline plus independent HPET deadline where available.
pub fn msi_observation_open(epoch: u64) -> bool {
    let bsp_open = super::percpu::get(0).is_some_and(|bsp|
        hkos_kernel::msi::observation_open(epoch, bsp.ticks.load(Ordering::Acquire)));
    bsp_open && msi_clock_open(epoch) != Some(false) && msi_observation_epoch() == epoch
}

/// Counts only for the requested generation; missing acknowledgments are unknown.
pub fn msi_epoch_ack(index: usize, epoch: u64) -> Option<(u32, u32)> {
    if epoch == 0 { return None; }
    let value = MSI_ACKS.get(index)?.load(Ordering::Acquire);
    if value >> 16 != epoch { return None; }
    Some(((value & 255) as u32, ((value >> 8) & 255) as u32))
}

/// Per-vector observation, not a simultaneous hardware snapshot or drain proof.
pub fn msi_epoch_vector(index: usize, epoch: u64, vector: u8) -> Option<(bool, bool)> {
    let (word, mask) = hkos_kernel::msi::observation_vector_bit(vector)?;
    let slot = MSI_ACKS.get(index)?;
    if epoch == 0 || slot.load(Ordering::SeqCst) >> 16 != epoch { return None; }
    let p = MSI_PENDING[index][word].load(Ordering::SeqCst);
    let q = MSI_SERVICING[index][word].load(Ordering::SeqCst);
    if slot.load(Ordering::SeqCst) >> 16 != epoch || msi_observation_epoch() != epoch { return None; }
    Some((p & mask != 0, q & mask != 0))
}

/// Read all banks under one generation check. Missing or replaced samples are unknown.
pub fn msi_epoch_bitmap(index: usize, epoch: u64) -> Option<([u64; 2], [u64; 2])> {
    let slot = MSI_ACKS.get(index)?;
    if epoch == 0 || slot.load(Ordering::SeqCst) >> 16 != epoch { return None; }
    let p = core::array::from_fn(|i| MSI_PENDING[index][i].load(Ordering::SeqCst));
    let q = core::array::from_fn(|i| MSI_SERVICING[index][i].load(Ordering::SeqCst));
    if slot.load(Ordering::SeqCst) >> 16 != epoch || msi_observation_epoch() != epoch { return None; }
    Some((p, q))
}

// One outstanding diagnostic request; callers explicitly release their token.
static MSI_REQUEST: AtomicU64 = AtomicU64::new(0);
// Historical completion is retained only for the matching live token.
static MSI_COMPLETION: crate::sync::SpinLock<Option<(u64, u64, u64)>> =
    crate::sync::SpinLock::new(None);
static MSI_REQUEST_LAST_EPOCH: AtomicU64 = AtomicU64::new(0);

pub(crate) fn request_msi_observation(vector: u8) -> Option<u64> {
    let tick = super::percpu::get(0)?.ticks.load(Ordering::Acquire);
    let token = hkos_kernel::msi::observation_request(vector, tick)?;
    MSI_REQUEST.compare_exchange(0, token, Ordering::SeqCst, Ordering::SeqCst).ok()?;
    // Never reuse a token, even after cancellation within the same epoch.
    let epoch = token >> 8;
    if MSI_REQUEST_LAST_EPOCH.fetch_max(epoch, Ordering::SeqCst) >= epoch {
        release_msi_observation(token);
        return None;
    }
    // If publication raced the target epoch, reject rather than use old samples.
    if msi_observation_epoch() >= token >> 8 {
        release_msi_observation(token);
        return None;
    }
    Some(token)
}

pub(crate) fn release_msi_observation(token: u64) -> bool {
    let mut completion = MSI_COMPLETION.lock();
    if token == 0 || MSI_REQUEST.compare_exchange(token, 0, Ordering::SeqCst, Ordering::SeqCst).is_err() { return false; }
    *completion = None;
    true
}

/// Atomically consume a matching historical result and release its request.
/// A missing result leaves the request intact for polling or explicit cancellation.
pub(crate) fn take_msi_request_completion(token: u64) -> Option<(u64, u64)> {
    let mut completion = MSI_COMPLETION.lock();
    let (saved, members, active) = (*completion)?;
    if token == 0 || saved != token || !hkos_kernel::msi::observation_complete(members, members, active) { return None; }
    if MSI_REQUEST.compare_exchange(token, 0, Ordering::SeqCst, Ordering::SeqCst).is_err() { return None; }
    *completion = None;
    Some((members, active))
}

pub fn current_msi_request() -> u64 { MSI_REQUEST.load(Ordering::Acquire) }

/// Returns acknowledged and active CPU masks, never a hardware drain verdict.
pub fn msi_request_status(token: u64) -> Option<(u64, u64, u64)> {
    if token == 0 || current_msi_request() != token { return None; }
    let epoch = token >> 8;
    let vector = token as u8;
    if !msi_observation_open(epoch) { return None; }
    let members = msi_participants();
    if members == 0 || members != msi_online_mask() { return None; }
    let mut ack = 0;
    let mut active = 0;
    for index in 0..super::percpu::MAX_CPUS {
        let bit = 1u64 << index;
        if members & bit == 0 { continue; }
        if let Some((p, q)) = msi_epoch_vector(index, epoch, vector) {
            ack |= bit;
            if p || q { active |= bit; }
        }
    }
    if current_msi_request() != token || !msi_observation_open(epoch) ||
        members != msi_participants() || members != msi_online_mask() { return None; }
    Some((members, ack, active))
}

/// Historical diagnostic result, not a drain proof. Invalidated on release.
pub fn msi_request_completion(token: u64) -> Option<(u64, u64)> {
    let completion = MSI_COMPLETION.lock();
    let (saved, members, active) = (*completion)?;
    if saved != token || current_msi_request() != token { return None; }
    Some((members, active))
}

/// Live diagnostic status, distinct from historical completion.
pub fn msi_request_state(token: u64) -> &'static str {
    use hkos_kernel::msi::RequestPhase;
    if token == 0 || current_msi_request() != token { return "invalid or released"; }
    let Some(bsp) = super::percpu::get(0) else { return "BSP unavailable"; };
    let epoch = token >> 8;
    let state = match hkos_kernel::msi::request_phase(token, bsp.ticks.load(Ordering::Acquire)) {
        RequestPhase::Invalid => "invalid token",
        RequestPhase::Expired => "deadline expired",
        RequestPhase::Waiting => "awaiting target generation",
        RequestPhase::Open => {
            if msi_clock_fault() { "clock fault" }
            else if msi_clock_open(epoch) == Some(false) { "hardware deadline expired or clock invalid" }
            else if msi_observation_epoch() != epoch { "generation unavailable" }
            else if let Some((members, ack, active)) = msi_request_status(token) {
                if members != ack { "awaiting CPU acknowledgments" }
                else if active != 0 { "all observed; active interrupts" }
                else { "all observed; none active in samples" }
            } else { "observation unavailable or changed" }
        }
    };
    if current_msi_request() != token { "invalid or released" } else { state }
}

static DRAIN_LOCK: AtomicBool = AtomicBool::new(false);
static DRAIN_TARGET_VEC: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
static DRAIN_ACK_MASK: AtomicU64 = AtomicU64::new(0);
static DRAIN_ACTIVE_MASK: AtomicU64 = AtomicU64::new(0);

fn local_vector_active(vector: u8) -> bool {
    if (!is_x2apic() && BASE.load(Ordering::Relaxed) == 0) ||
        unsafe { cpu::rdmsr(cpu::MSR_APIC_BASE) } & (1 << 11) == 0 {
        return false;
    }
    let bank = u32::from(vector / 32);
    let bit = 1u32 << (vector % 32);
    let irr = read(0x200 + bank * 0x10);
    let isr = read(0x100 + bank * 0x10);
    (irr & bit) != 0 || (isr & bit) != 0
}

pub fn drain_ipi_ack() {
    let idx = super::percpu::index();
    let vec = DRAIN_TARGET_VEC.load(Ordering::Acquire);
    if vec != 0 && local_vector_active(vec) && idx < 64 {
        DRAIN_ACTIVE_MASK.fetch_or(1u64 << idx, Ordering::SeqCst);
    }
    if idx < 64 {
        DRAIN_ACK_MASK.fetch_or(1u64 << idx, Ordering::SeqCst);
    }
}

/// Cross-CPU synchronous interrupt drain barrier for a masked vector.
/// Call in task context with interrupts enabled and no IRQ/registry spinlock held.
pub fn drain_vector_barrier(vector: u8) -> Result<(), &'static str> {
    if !cpu::interrupts_enabled() { return Err("interrupts disabled during drain"); }
    if !hkos_kernel::msi::VectorRegistry::valid(vector) { return Err("invalid MSI vector"); }
    while DRAIN_LOCK.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
        core::hint::spin_loop();
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            DRAIN_TARGET_VEC.store(0, Ordering::Release);
            DRAIN_LOCK.store(false, Ordering::Release);
        }
    }
    let _guard = Guard;
    let online = msi_online_mask();
    if online == 0 { return Err("no online CPUs"); }
    DRAIN_TARGET_VEC.store(vector, Ordering::SeqCst);
    DRAIN_ACK_MASK.store(0, Ordering::SeqCst);
    DRAIN_ACTIVE_MASK.store(0, Ordering::SeqCst);

    // Sample calling CPU directly and broadcast barrier IPI to all other online CPUs.
    let self_idx = super::percpu::index();
    let was = cpu::interrupts_enabled();
    cpu::disable_interrupts();
    if local_vector_active(vector) && self_idx < 64 {
        DRAIN_ACTIVE_MASK.fetch_or(1u64 << self_idx, Ordering::SeqCst);
    }
    if self_idx < 64 {
        DRAIN_ACK_MASK.fetch_or(1u64 << self_idx, Ordering::SeqCst);
    }
    if was { cpu::enable_interrupts(); }

    let others = online & !(1u64 << self_idx);
    if others != 0 {
        broadcast_others(super::idt::VEC_IRQ_DRAIN, 0);
        let start_ms = crate::time::uptime_ms();
        while (DRAIN_ACK_MASK.load(Ordering::Acquire) & online) != online {
            if crate::time::uptime_ms().saturating_sub(start_ms) > 500 {
                return Err("CPU drain barrier timeout");
            }
            core::hint::spin_loop();
        }
    }
    if DRAIN_ACTIVE_MASK.load(Ordering::Acquire) != 0 {
        return Err("vector still active in APIC IRR/ISR");
    }
    Ok(())
}
