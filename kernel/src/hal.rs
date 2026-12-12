// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Hardware Abstraction Layer (HAL): isolates architecture-specific CPU, interrupt,
//! timer, and power control primitives behind a uniform kernel interface.
use crate::arch::{apic, cpu, idt, percpu};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arch {
    X86_64,
    Aarch64,
}

pub const fn current_arch() -> Arch {
    #[cfg(target_arch = "aarch64")]
    { Arch::Aarch64 }
    #[cfg(not(target_arch = "aarch64"))]
    { Arch::X86_64 }
}

pub mod cpu_ops {
    use super::*;
    #[inline] pub fn interrupts_enabled() -> bool { cpu::interrupts_enabled() }
    #[inline] pub fn disable_interrupts() { cpu::disable_interrupts(); }
    #[inline] pub fn enable_interrupts() { cpu::enable_interrupts(); }
    #[inline] pub fn irq_save() -> bool {
        let was = cpu::interrupts_enabled();
        cpu::disable_interrupts();
        was
    }
    #[inline] pub fn irq_restore(was: bool) {
        if was { cpu::enable_interrupts(); }
    }
    #[inline] pub fn halt() { cpu::halt(); }
    #[inline] pub fn enable_and_halt() { cpu::enable_and_halt(); }
    #[inline] pub fn cpu_index() -> usize { if percpu::ready() { percpu::index() } else { 0 } }
    #[inline] pub fn online_cpus() -> u32 { percpu::ONLINE.load(core::sync::atomic::Ordering::Acquire) }
    #[inline] pub fn timestamp() -> u64 { cpu::rdtsc() }
}

pub mod irq {
    use super::*;
    #[inline] pub fn eoi() { apic::eoi(); }
    #[inline] pub fn send_resched(cpu_idx: usize) {
        if let Some(c) = percpu::get(cpu_idx) {
            apic::send_ipi(c.apic_id, idt::VEC_RESCHED, 0);
        }
    }
    pub fn allocate_msi(owner: hkos_kernel::msi::MsiOwner) -> Option<u8> { crate::drivers::allocate_msi_vector(owner) }
    pub fn register_msi(owner: hkos_kernel::msi::MsiOwner, vec: u8, handler: fn()) -> bool { crate::drivers::register_msi(owner, vec, handler) }
    pub fn retire_unpublished_msi(owner: hkos_kernel::msi::MsiOwner, vec: u8) -> bool { crate::drivers::retire_unpublished_msi(owner, vec) }
    pub fn prepare_msi(owner: hkos_kernel::msi::MsiOwner, vec: u8, apic_id: u32) -> Option<(u64, u32)> { crate::drivers::prepare_msi(owner, vec, apic_id) }
    pub fn request_msi_observation(owner: hkos_kernel::msi::MsiOwner, vec: u8) -> Option<u64> { crate::drivers::request_owned_msi_observation(owner, vec) }
    pub fn release_msi_observation(owner: hkos_kernel::msi::MsiOwner, token: u64) -> bool { crate::drivers::release_owned_msi_observation(owner, token) }
    /// Historical CPU masks only; does not authorize hardware activation or reuse.
    pub fn msi_observation_completion(owner: hkos_kernel::msi::MsiOwner, token: u64) -> Option<(u64, u64)> { crate::drivers::owned_msi_observation_completion(owner, token) }
    pub fn finish_msi_observation(owner: hkos_kernel::msi::MsiOwner, token: u64) -> Option<(u64, u64)> { crate::drivers::finish_owned_msi_observation(owner, token) }
    pub fn activate_msi_qualified(owner: hkos_kernel::msi::MsiOwner, driver: &'static str, vec: u8, device_qualified: bool) -> bool {
        crate::drivers::activate_msi_qualified(owner, driver, vec, device_qualified)
    }
    pub fn quiesce_and_retire_msi(owner: hkos_kernel::msi::MsiOwner, vec: u8, mask_hw: impl FnOnce() -> bool) -> Result<(), &'static str> {
        crate::drivers::quiesce_and_retire_msi(owner, vec, mask_hw)
    }
    pub fn mask_legacy_gsi(gsi: u32) -> bool { crate::drivers::mask_legacy_gsi(gsi) }
    pub fn vector_count(vec: u8) -> u64 { idt::vector_count(vec) }
}

pub mod pci {
    pub fn claim(d: &crate::drivers::pci::Device, driver: &'static str) -> bool { crate::drivers::pci::claim_device(d, driver) }
    pub fn release(d: &crate::drivers::pci::Device, driver: &'static str) -> bool { crate::drivers::pci::release_device(d, driver) }
    pub fn map_bar(d: &crate::drivers::pci::Device, driver: &'static str, bar_index: u8) -> Option<(u64, u64)> { crate::drivers::pci::map_authorized_bar(d, driver, bar_index) }
    pub fn read_msix_pba(d: &crate::drivers::pci::Device, driver: &'static str, word: u16) -> Option<u64> { crate::drivers::pci::read_msix_pba_authorized(d, driver, word) }
    pub fn irq_route(d: &crate::drivers::pci::Device) -> Option<crate::aml::IrqRoute> { crate::aml::route_for_any(d.bus, d.dev, d.func) }
}

pub mod timer {
    #[inline] pub fn uptime_ns() -> u64 { crate::time::uptime_ns() }
    #[inline] pub fn uptime_ms() -> u64 { crate::time::uptime_ms() }
    #[inline] pub fn busy_wait_us(us: u64) { crate::time::busy_wait_us(us); }
    pub fn hpet_available() -> bool { crate::arch::hpet::available() }
}

pub mod power {
    pub fn shutdown() -> ! { crate::acpi::shutdown() }
    pub fn reboot() -> ! { crate::acpi::reboot() }
    pub fn sci_stats() -> (bool, u32, u64, u64, u64) { crate::acpi::sci_stats() }
    pub fn aml_temps() -> alloc::vec::Vec<(alloc::string::String, i32)> { crate::power_state::aml_temps() }
    pub fn batteries() -> alloc::vec::Vec<(alloc::string::String, hkos_kernel::power_thermal::AcpiBatteryStatus)> {
        crate::power_state::batteries()
    }
}
