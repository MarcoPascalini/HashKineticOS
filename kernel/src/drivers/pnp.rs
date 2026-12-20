//! Native driver lifecycle. Never hold STATE across a hardware operation.
use super::pci::{self, Device};
use crate::sync::SpinLock;
use alloc::{string::String, vec::Vec};
use hkos_kernel::{
    hw_fallback::DeviceSetupManager,
    kmod::{BusLocation, DeviceDiscoveryRegistry, DeviceIdentityInput},
};

struct State {
    bus: DeviceDiscoveryRegistry,
    setup: DeviceSetupManager,
}
static STATE: SpinLock<Option<State>> = SpinLock::new(None);
pub struct Binding {
    id: String,
    generation: u64,
    driver: &'static str,
}
fn pci_input(d: Device) -> DeviceIdentityInput {
    let read = |off| pci::read32(d.bus, d.dev, d.func, off);
    let sub = if (read(12) >> 16) & 127 == 0 {
        read(0x2c)
    } else {
        0
    };
    DeviceIdentityInput {
        location: BusLocation::Pci {
            segment: 0,
            bus: d.bus,
            device: d.dev,
            function: d.func,
        },
        parent_id: None,
        vendor_id: d.vendor,
        device_id: d.device,
        subsys_vendor_id: sub as u16,
        subsys_device_id: (sub >> 16) as u16,
        class: d.class,
        subclass: d.subclass,
        prog_if: d.prog_if,
        revision: read(8) as u8,
        serial: None,
        capabilities: Vec::new(),
    }
}
pub fn discover() {
    let devices = pci::DEVICES.lock().clone();
    let mut state = State {
        bus: DeviceDiscoveryRegistry::new(),
        setup: DeviceSetupManager::new(),
    };
    for d in devices {
        let (id, _) = state.bus.attach(pci_input(d));
        state.setup.on_detect(&id, "PCI");
    }
    crate::kprintln!(
        "HKOS_PNP_DISCOVER pci={}",
        state.bus.present_devices().len()
    );
    *STATE.lock() = Some(state);
}
pub fn stage(input: DeviceIdentityInput, driver: &'static str) -> Option<Binding> {
    let mut guard = STATE.lock();
    let state = guard.as_mut()?;
    let label = if driver.is_empty() {
        if input.class == 0xe0 {
            "Bluetooth HCI (transport pending)"
        } else {
            "USB (unbound)"
        }
    } else {
        driver
    };
    let (id, generation) = state.bus.attach(input);
    state.setup.on_detect(&id, label);
    // Only existing, compiled-in probe functions reach this path.
    if !driver.is_empty()
        && (!state.setup.begin_stage_driver(&id, driver, true) || !state.setup.begin_verify_io(&id))
    {
        return None;
    }
    Some(Binding {
        id,
        generation,
        driver,
    })
}
impl Binding {
    pub fn finish(&self, ok: bool) {
        let mut guard = STATE.lock();
        let Some(s) = guard.as_mut() else { return };
        if !s.bus.is_generation_current(&self.id, self.generation) {
            return;
        }
        let ready = s.setup.complete_verify_io(&self.id, ok)
            && s.bus
                .bind_driver(&self.id, self.generation, self.driver)
                .is_ok();
        drop(guard);
        crate::kprintln!(
            "HKOS_PNP_{} driver={} generation={} id={}",
            if ready { "READY" } else { "FAILED" },
            self.driver,
            self.generation,
            self.id
        );
    }
    pub fn unplug(self) {
        let mut guard = STATE.lock();
        let Some(s) = guard.as_mut() else { return };
        if !s.bus.is_generation_current(&self.id, self.generation) {
            return;
        }
        s.bus.detach(&self.id);
        s.setup.on_unplug(&self.id);
        drop(guard);
        crate::kprintln!("HKOS_PNP_REMOVED driver={} id={}", self.driver, self.id);
    }
}
pub fn install<T>(d: Device, driver: &'static str, probe: impl FnOnce() -> Option<T>) -> Option<T> {
    let input = pci_input(d);
    if pci::device_owner(&d).is_some() {
        return None;
    }
    let b = stage(input, driver)?;
    if !pci::claim_device(&d, driver) {
        b.finish(false);
        return None;
    }
    let result = probe();
    if result.is_none() {
        pci::release_device(&d, driver);
    }
    b.finish(result.is_some());
    result
}
pub fn lost(d: Device, driver: &'static str) {
    if pci::device_owner(&d) != Some(driver) {
        return;
    }
    let id = parent(d);
    let mut guard = STATE.lock();
    if let Some(s) = guard.as_mut() {
        s.bus.detach(&id);
        s.setup.on_unplug(&id);
    }
    drop(guard);
    pci::release_device(&d, driver);
    crate::kprintln!("HKOS_PNP_LOST driver={} id={}", driver, id);
}

pub fn candidate(d: Device, name: &str) {
    let id = parent(d);
    let mut guard = STATE.lock();
    if let Some(s) = guard.as_mut() {
        s.setup.set_candidate(&id, name);
    }
}
pub fn parent(d: Device) -> String {
    DeviceDiscoveryRegistry::compute_instance_id(&pci_input(d))
}
pub fn report() -> String {
    use core::fmt::Write;
    let mut text = String::new();
    let guard = STATE.lock();
    if let Some(s) = guard.as_ref() {
        for dev in s.bus.present_devices() {
            if let Some(e) = s.setup.get(&dev.instance_id) {
                let _ = writeln!(
                    text,
                    "{} {:?} {} gen={}",
                    dev.instance_id,
                    e.stage,
                    e.active_driver.as_deref().unwrap_or(&e.label),
                    dev.removal_generation
                );
            }
        }
    }
    text
}
/// Numeric identifiers only. No user supplied labels or USB strings enter the resolver.
pub fn unbound() -> String {
    use core::fmt::Write;
    use hkos_kernel::hw_fallback::DeviceSetupStage;
    let mut result = String::new();
    let guard = STATE.lock();
    if let Some(state) = guard.as_ref() {
        for dev in state.bus.present_devices() {
            let Some(entry) = state.setup.get(&dev.instance_id) else {
                continue;
            };
            if entry.active_driver.is_some()
                || dev.active_driver.is_some()
                || !matches!(
                    entry.stage,
                    DeviceSetupStage::Detected | DeviceSetupStage::FailedOffline
                )
            {
                continue;
            }
            let bus = match &dev.location {
                BusLocation::Pci { .. }
                    if dev.class != 6
                        && !(dev.vendor_id == 0x1af4
                            && matches!(dev.device_id, 0x1005 | 0x1044)) =>
                {
                    "pci"
                }
                BusLocation::Usb { .. } => "usb",
                _ => continue,
            };
            let _ = writeln!(
                result,
                "{}:{:04x}:{:04x}:{:02x}{:02x} {} {}",
                bus,
                dev.vendor_id,
                dev.device_id,
                dev.class,
                dev.subclass,
                dev.instance_id,
                dev.removal_generation
            );
        }
    }
    result
}
