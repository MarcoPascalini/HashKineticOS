// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Device drivers and interrupt routing to them.
pub mod ps2;
pub mod pci;
pub mod pnp;
pub mod rtc;
pub mod ahci;
pub mod nvme;
pub mod block;
pub mod xhci;
pub mod e1000;
pub mod virtio_net;
pub mod virtio_rng;
mod virtio_rng_modern;
pub mod virtio_gpu;
pub mod display;
pub mod rtl8139;
pub mod nic;
pub mod pcnet;
pub mod hda;
pub mod gpu_hw;
pub mod wireless;
pub mod peripherals;
use crate::sync::SpinLock;

static HANDLERS: SpinLock<[hkos_kernel::irq_registry::Line; 32]> = SpinLock::new([hkos_kernel::irq_registry::Line::new(); 32]);
static MSI_HANDLERS: SpinLock<hkos_kernel::msi::VectorRegistry> = SpinLock::new(hkos_kernel::msi::VectorRegistry::new());

/// Reserve an exclusive line, program it masked, publish the callback, then activate.
/// The registry lock serializes ownership and hardware changes; dispatch snapshots
/// callbacks only after this transaction completes.
pub fn activate_isa(irq: u8, apic_id: u32, f: fn()) -> Option<u32> {
    let (gsi, low, level) = crate::arch::ioapic::resolve_isa(irq)?;
    let mut handlers = HANDLERS.lock();
    let line = handlers.get_mut(gsi as usize)?;
    let mut proposed = line.reserve_exclusive(f)?;
    if !crate::arch::ioapic::program_masked(gsi, apic_id, low, level) { return None; }
    proposed.bind_route(hkos_kernel::irq_registry::Route { apic_id, active_low: low, level });
    core::mem::swap(line, &mut proposed);
    if !crate::arch::ioapic::set_mask(gsi, false) {
        *line = proposed;
        return None;
    }
    Some(gsi)
}
/// Register a static, IRQ-safe callback on a level-triggered shared route.
/// Callers must clear their device interrupt source and provide storm containment
/// before enabling device interrupts. No device is opted in by this API alone.
pub fn activate_shared(gsi: u32, apic_id: u32, active_low: bool, f: fn()) -> bool {
    let mut handlers = HANDLERS.lock();
    let Some(line) = handlers.get_mut(gsi as usize) else { return false; };
    let route = hkos_kernel::irq_registry::Route { apic_id, active_low, level: true };
    let Some((mut proposed, first)) = line.reserve_shared(f, route) else { return false; };
    if first && !crate::arch::ioapic::program_masked(gsi, apic_id, active_low, true) { return false; }
    core::mem::swap(line, &mut proposed);
    if first && !crate::arch::ioapic::set_mask(gsi, false) {
        *line = proposed;
        return false;
    }
    true
}
/// Mask an active legacy IOAPIC GSI cleanly during driver teardown.
pub fn mask_legacy_gsi(gsi: u32) -> bool {
    crate::arch::ioapic::set_mask(gsi, true)
}
pub fn active_shared_gsis() -> alloc::vec::Vec<(u32, usize)> {
    let mut counts = [0usize; 32];
    { let lines = HANDLERS.lock(); for (i, line) in lines.iter().enumerate() {
        if line.is_shared() { counts[i] = line.count(); }
    } }
    counts.iter().enumerate().filter_map(|(i, n)| (*n != 0).then_some((i as u32, *n))).collect()
}
/// Snapshot of exclusively activated legacy lines (no PCI/SCI activation implied).
pub fn active_legacy_gsis() -> alloc::vec::Vec<u32> {
    let mut active = [false; 32];
    { let lines = HANDLERS.lock(); for (i, line) in lines.iter().enumerate() { active[i] = line.count() != 0 && !line.is_shared(); } }
    active.iter().enumerate().filter_map(|(i, present)| present.then_some(i as u32)).collect()
}
pub fn irq_handler_count(gsi: u32) -> Option<usize> {
    HANDLERS.lock().get(gsi as usize).map(|l| l.count())
}
pub fn irq_handler_present(gsi: u32) -> Option<bool> { irq_handler_count(gsi).map(|n| n != 0) }
pub fn irq(gsi: u32) {
    let handlers = HANDLERS.lock().get(gsi as usize).map(|l| l.snapshot());
    if let Some(handlers) = handlers { for f in handlers.into_iter().flatten() { f(); } }
}

/// Allocate a free dynamic MSI/MSI-X IDT vector (skips vector 0x80 SYSCALL).
pub fn allocate_msi_vector(owner: hkos_kernel::msi::MsiOwner) -> Option<u8> {
    MSI_HANDLERS.lock().reserve(owner)
}

pub fn register_msi(owner: hkos_kernel::msi::MsiOwner, vector: u8, f: fn()) -> bool {
    MSI_HANDLERS.lock().register(owner, vector, f)
}

pub fn retire_unpublished_msi(owner: hkos_kernel::msi::MsiOwner, vector: u8) -> bool {
    let mut registry = MSI_HANDLERS.lock();
    if !registry.retire_unpublished(owner, vector) { return false; }
    let token = crate::arch::apic::current_msi_request();
    if token != 0 && token as u8 == vector {
        crate::arch::apic::release_msi_observation(token);
    }
    true
}

/// Serialize request creation and cancellation with vector retirement.
pub fn request_owned_msi_observation(owner: hkos_kernel::msi::MsiOwner, vector: u8) -> Option<u64> {
    let registry = MSI_HANDLERS.lock();
    if !registry.owns_live(owner, vector) { return None; }
    crate::arch::apic::request_msi_observation(vector)
}
pub fn release_owned_msi_observation(owner: hkos_kernel::msi::MsiOwner, token: u64) -> bool {
    let registry = MSI_HANDLERS.lock();
    if token == 0 || !registry.owns_live(owner, token as u8) { return false; }
    crate::arch::apic::release_msi_observation(token)
}

/// Retrieve a historical observation without consuming it. Ownership and
/// retirement are serialized with the request lifecycle (registry -> APIC lock).
pub fn owned_msi_observation_completion(owner: hkos_kernel::msi::MsiOwner, token: u64) -> Option<(u64, u64)> {
    let registry = MSI_HANDLERS.lock();
    if !registry.owns_observation(owner, token) { return None; }
    crate::arch::apic::msi_request_completion(token)
}
/// Consume a completed observation exactly once. Not a hardware drain verdict.
pub fn finish_owned_msi_observation(owner: hkos_kernel::msi::MsiOwner, token: u64) -> Option<(u64, u64)> {
    let registry = MSI_HANDLERS.lock();
    if !registry.owns_observation(owner, token) { return None; }
    crate::arch::apic::take_msi_request_completion(token)
}

pub fn msi_vector_counts() -> (usize, usize, usize, usize, u64) {
    let registry = MSI_HANDLERS.lock();
    let (reserved, registered, retired) = registry.counts();
    (reserved, registered, retired, registry.published_count(), registry.in_flight_count())
}

/// Read-only preparation; does not publish a callback or program a device.
pub fn prepare_msi(owner: hkos_kernel::msi::MsiOwner, vector: u8, apic_id: u32) -> Option<(u64, u32)> {
    MSI_HANDLERS.lock().prepare(owner, vector, apic_id)
}

/// Publish a registered MSI callback ONLY when the caller exclusively owns the
/// conflict-free PCI function AND the hardware device is explicitly qualified.
pub fn activate_msi_qualified(
    owner: hkos_kernel::msi::MsiOwner,
    driver: &'static str,
    vector: u8,
    device_qualified: bool,
) -> bool {
    if !device_qualified || !pci::is_owned_and_clean(owner, driver) {
        return false;
    }
    MSI_HANDLERS.lock().publish_qualified(owner, vector, device_qualified)
}

/// Full interrupt teardown lifecycle:
/// 1. Transition slot to Quiescing (blocks new dispatches),
/// 2. Invoke caller's hardware mask closure (outside registry lock),
/// 3. Wait for in-flight handler references to drop to zero,
/// 4. Run cross-CPU APIC IRR/ISR drain barrier,
/// 5. Permanently retire the drained vector.
pub fn quiesce_and_retire_msi(
    owner: hkos_kernel::msi::MsiOwner,
    vector: u8,
    mask_hardware: impl FnOnce() -> bool,
) -> Result<(), &'static str> {
    if !MSI_HANDLERS.lock().begin_quiesce(owner, vector) {
        return Err("vector not published or wrong owner");
    }
    if !mask_hardware() {
        return Err("hardware mask failed; vector remains quiescing");
    }
    let start_ms = crate::time::uptime_ms();
    while MSI_HANDLERS.lock().in_flight_for(vector) != 0 {
        if crate::time::uptime_ms().saturating_sub(start_ms) > 500 {
            return Err("in-flight MSI handler drain timeout");
        }
        crate::sched::yield_now();
    }
    crate::arch::apic::drain_vector_barrier(vector)?;
    if !MSI_HANDLERS.lock().retire_drained(owner, vector, true) {
        return Err("retire_drained failed");
    }
    let token = crate::arch::apic::current_msi_request();
    if token != 0 && token as u8 == vector {
        crate::arch::apic::release_msi_observation(token);
    }
    Ok(())
}

pub fn msi_irq(vector: u8) {
    let h = MSI_HANDLERS.lock().begin_dispatch(vector);
    if let Some(f) = h {
        f();
        let completed = MSI_HANDLERS.lock().end_dispatch(vector);
        debug_assert!(completed);
    }
}

fn serial_irq() { while let Some(b) = crate::serial::try_read() { crate::console::input(if b == 0x7f { 0x08 } else { b }); } }

/// Route legacy devices through the IOAPIC to the boot CPU.
pub fn init(bsp_apic: u32) {
    if let Some(g) = activate_isa(4, bsp_apic, serial_irq) { crate::serial::enable_rx_interrupt(); crate::rawprintln!("HKOS_IRQ_ACTIVE serial gsi={}", g); } else { crate::rawprintln!("HKOS_IRQ_UNAVAILABLE serial"); }
    ps2::init(bsp_apic);
    hda::init();
    gpu_hw::init();
    wireless::init();
    peripherals::init();
}

/// Human-readable device inventory (PCI functions, disks, network).
pub fn describe() -> alloc::string::String {
    use core::fmt::Write; let mut s = alloc::string::String::new();
    let _ = writeln!(s, "PCI devices:");
    for d in pci::DEVICES.lock().iter() { let _ = writeln!(s, "  {:02x}:{:02x}.{}  {:04x}:{:04x}  {} [candidate: {}]", d.bus, d.dev, d.func, d.vendor, d.device, pci::class_name(d.class, d.subclass), pci::candidate(d)); }
    let _ = writeln!(s, "Graphics backend: {}", display::backend_name());
    let _ = writeln!(s, "Builtin GPUs: {}", gpu_hw::summary());
    for d in pci::DEVICES.lock().iter().filter(|d| d.class == 3) { let _ = writeln!(s, "  {} ({:04x}:{:04x})", display::adapter_name(d), d.vendor, d.device); }
    let _ = writeln!(s, "Disks:");
    for (i, d) in block::DISKS.lock().iter().enumerate() { let _ = writeln!(s, "  disk{}  {}", i, d.lock().describe()); }
    let _ = writeln!(s, "Network: {}", nic::driver().map(|d| alloc::format!("{} (eth0)", d)).unwrap_or_else(|| "none".into()));
    let _ = writeln!(s, "Wireless: {}", wireless::summary());
    let _ = writeln!(s, "Peripherals: {}", peripherals::summary());
    s
}
