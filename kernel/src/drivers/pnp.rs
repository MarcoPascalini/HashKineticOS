//! Native driver lifecycle. Never hold STATE across a hardware operation.
use super::pci::{self, Device};
use crate::sync::SpinLock;
use alloc::{collections::VecDeque, format, string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use hkos_kernel::{
    events::EventTopic,
    hw_drivers::{DriverRankQuery, MatchTier, RankedDriverRule, select_best_driver},
    hw_fallback::{DeviceSetupManager, DeviceSetupStage},
    kmod::{BusLocation, DeviceDiscoveryRegistry, DeviceIdentityInput},
};

pub static GENERATION: AtomicU64 = AtomicU64::new(0);
static NOTIFY_ENABLED: AtomicBool = AtomicBool::new(false);
static PENDING_NOTES: SpinLock<VecDeque<(String, String)>> = SpinLock::new(VecDeque::new());

pub fn enable_notifications() {
    NOTIFY_ENABLED.store(true, Ordering::Release);
}

pub fn take_notifications() -> Vec<(String, String)> {
    let mut q = PENDING_NOTES.lock();
    q.drain(..).collect()
}

fn notify_change(code: u64, msg: String, note: Option<(&str, String)>) {
    GENERATION.fetch_add(1, Ordering::AcqRel);
    let _ = crate::events::publish(EventTopic::DeviceChange, code, msg);
    if NOTIFY_ENABLED.load(Ordering::Acquire) {
        if let Some((title, body)) = note {
            let mut q = PENDING_NOTES.lock();
            if q.len() >= 16 {
                q.pop_front();
            }
            q.push_back((String::from(title), body));
        }
    }
}

#[derive(Clone, Debug)]
pub struct PnpDeviceSnapshot {
    pub instance_id: String,
    pub hw_key: String,
    pub subsys_key: Option<String>,
    pub bus_kind: &'static str,
    pub label: String,
    pub stage: DeviceSetupStage,
    pub active_driver: Option<String>,
    pub previous_driver: Option<String>,
    pub candidate_driver: Option<String>,
    pub match_tier: Option<MatchTier>,
    pub generation: u64,
    pub io_verified: bool,
    pub last_error: Option<String>,
}

struct State {
    bus: DeviceDiscoveryRegistry,
    setup: DeviceSetupManager,
    candidates: alloc::collections::BTreeMap<String, (String, MatchTier)>,
}
static STATE: SpinLock<Option<State>> = SpinLock::new(None);
pub struct Binding {
    id: String,
    generation: u64,
    driver: &'static str,
}

fn builtin_rank_rules() -> Vec<RankedDriverRule> {
    let rule = |name: &str, v: Option<u16>, d: Option<u16>, c: Option<u8>, sc: Option<u8>, pi: Option<u8>, fb: bool| RankedDriverRule {
        driver_name: String::from(name),
        version: (1, 0, 0),
        track_priority: if fb { 1 } else { 3 },
        signed_verified: true,
        vendor_id: v,
        device_id: d,
        subsys_vendor_id: None,
        subsys_device_id: None,
        class: c,
        subclass: sc,
        prog_if: pi,
        is_safe_fallback: fb,
    };
    alloc::vec![
        rule("ahci", None, None, Some(0x01), Some(0x06), Some(0x01), false),
        rule("nvme", None, None, Some(0x01), Some(0x08), Some(0x02), false),
        rule("xhci", None, None, Some(0x0c), Some(0x03), Some(0x30), false),
        rule("virtio-gpu", Some(0x1af4), Some(0x1050), Some(0x03), None, None, false),
        rule("virtio-net", Some(0x1af4), Some(0x1000), Some(0x02), None, None, false),
        rule("virtio-net", Some(0x1af4), Some(0x1041), Some(0x02), None, None, false),
        rule("virtio-rng", Some(0x1af4), Some(0x1005), None, None, None, false),
        rule("virtio-rng", Some(0x1af4), Some(0x1044), None, None, None, false),
        rule("e1000", Some(0x8086), Some(0x100e), Some(0x02), Some(0x00), None, false),
        rule("e1000", Some(0x8086), Some(0x10d3), Some(0x02), Some(0x00), None, false),
        rule("rtl8139", Some(0x10ec), Some(0x8139), Some(0x02), Some(0x00), None, false),
        rule("pcnet", Some(0x1022), Some(0x2000), Some(0x02), Some(0x00), None, false),
        rule("intel-hda", Some(0x8086), Some(0x2668), Some(0x04), Some(0x03), None, false),
        rule("hda_generic", None, None, Some(0x04), Some(0x03), None, true),
        rule("drm_gop_generic", None, None, Some(0x03), Some(0x00), None, true),
        rule("nic_generic", None, None, Some(0x02), Some(0x00), None, true),
    ]
}

fn rank_pci_candidate(d: Device, input: &DeviceIdentityInput, rules: &[RankedDriverRule]) -> Option<(String, MatchTier)> {
    let native = pci::candidate(&d);
    if native != "no native match" {
        return Some((String::from(native), MatchTier::ExactHwid));
    }
    let q = DriverRankQuery {
        vendor_id: input.vendor_id,
        device_id: input.device_id,
        subsys_vendor_id: input.subsys_vendor_id,
        subsys_device_id: input.subsys_device_id,
        class: input.class,
        subclass: input.subclass,
        prog_if: input.prog_if,
    };
    select_best_driver(&q, rules).map(|dec| (dec.driver_name, dec.tier))
}

fn usb_unbound_label(class: u8) -> &'static str {
    match class {
        0x01 => "USB Audio (unbound)",
        0x03 => "USB HID (unbound)",
        0x07 => "USB Printer (unbound)",
        0x0e => "USB Camera (unbound)",
        0xe0 => "Bluetooth HCI (transport pending)",
        _ => "USB (unbound)",
    }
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
    let rules = builtin_rank_rules();
    let mut state = State {
        bus: DeviceDiscoveryRegistry::new(),
        setup: DeviceSetupManager::new(),
        candidates: alloc::collections::BTreeMap::new(),
    };
    for d in devices {
        let input = pci_input(d);
        let cand = rank_pci_candidate(d, &input, &rules);
        let (id, _) = state.bus.attach(input);
        state.setup.on_detect(&id, "PCI");
        if let Some(c) = cand {
            state.candidates.insert(id, c);
        }
    }
    let count = state.bus.present_devices().len();
    crate::kprintln!("HKOS_PNP_DISCOVER pci={}", count);
    *STATE.lock() = Some(state);
    GENERATION.fetch_add(1, Ordering::AcqRel);
    register_acpi("PNP0B00", "0", "cmos-rtc", "CMOS Real-Time Clock");
}
pub fn stage(input: DeviceIdentityInput, driver: &'static str) -> Option<Binding> {
    let is_usb = matches!(input.location, BusLocation::Usb { .. });
    let class = input.class;
    let label = if driver.is_empty() {
        if is_usb { usb_unbound_label(class) } else { "PCI (unbound)" }
    } else {
        driver
    };
    let mut guard = STATE.lock();
    let state = guard.as_mut()?;
    let (id, generation) = state.bus.attach(input);
    state.setup.on_detect(&id, label);
    // Only existing, compiled-in probe functions reach this path.
    if !driver.is_empty()
        && (!state.setup.begin_stage_driver(&id, driver, true) || !state.setup.begin_verify_io(&id))
    {
        return None;
    }
    drop(guard);
    if driver.is_empty() && is_usb {
        notify_change(
            generation,
            format!("device detected: {} ({})", label, id),
            Some(("Device detected", format!("{} ({})", label, id))),
        );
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
        notify_change(
            self.generation,
            format!("{} {}: {}", self.driver, if ready { "ready" } else { "failed" }, self.id),
            if ready {
                Some(("Device ready", format!("{} bound to {}", self.driver, self.id)))
            } else {
                Some(("Driver failed", format!("{} failed on {}", self.driver, self.id)))
            },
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
        notify_change(
            self.generation,
            format!("device removed: {} ({})", self.driver, self.id),
            Some(("Device removed", format!("{} ({})", self.driver, self.id))),
        );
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
    notify_change(
        0,
        format!("device lost: {} ({})", driver, id),
        Some(("Device lost", format!("{} ({})", driver, id))),
    );
}

pub fn mark_stateless_ready(d: Device, driver: &'static str) {
    if pci::device_owner(&d) == Some(driver) {
        return;
    }
    let _ = install(d, driver, || Some(()));
}

pub fn has_native_driver(instance_id: &str) -> bool {
    let guard = STATE.lock();
    let Some(s) = guard.as_ref() else { return false; };
    let Some(dev) = s.bus.get(instance_id) else { return false; };
    if let Some(ref drv) = dev.active_driver {
        !drv.ends_with(".ko") && !drv.ends_with(".sys")
    } else {
        false
    }
}

pub fn activate_external(instance_id: &str, driver: &str) -> bool {
    let mut guard = STATE.lock();
    let Some(s) = guard.as_mut() else { return false; };
    let Some(dev) = s.bus.get(instance_id) else { return false; };
    if !dev.present {
        return false;
    }
    let generation = dev.removal_generation;
    if let Some(ref cur) = dev.active_driver {
        if !cur.ends_with(".ko") && !cur.ends_with(".sys") {
            return false;
        }
    }
    let ok = s.setup.begin_stage_driver(instance_id, driver, true)
        && s.setup.begin_verify_io(instance_id)
        && s.setup.complete_verify_io(instance_id, true)
        && s.bus.bind_driver(instance_id, generation, driver).is_ok();
    drop(guard);
    if ok {
        crate::kprintln!(
            "HKOS_PNP_READY driver={} generation={} id={}",
            driver,
            generation,
            instance_id
        );
        notify_change(
            generation,
            format!("{} ready: {}", driver, instance_id),
            Some(("Device ready", format!("{} bound to {}", driver, instance_id))),
        );
    }
    ok
}

pub fn deactivate_external(instance_id: &str, driver: &str, rollback_driver: Option<&str>) -> bool {
    let mut guard = STATE.lock();
    let Some(s) = guard.as_mut() else { return false; };
    let Some(dev) = s.bus.get(instance_id) else { return false; };
    let generation = dev.removal_generation;
    if dev.active_driver.as_deref() != Some(driver) {
        return false;
    }
    if let Some(rb) = rollback_driver {
        let _ = s.setup.begin_stage_driver(instance_id, rb, true)
            && s.setup.begin_verify_io(instance_id)
            && s.setup.complete_verify_io(instance_id, true);
        let _ = s.bus.bind_driver(instance_id, generation, rb);
    } else {
        let _ = s.setup.begin_stage_driver(instance_id, driver, false);
        let _ = s.bus.bind_driver(instance_id, generation, "");
    }
    drop(guard);
    notify_change(
        generation,
        format!("{} deactivated: {}", driver, instance_id),
        None,
    );
    true
}

pub fn rescan() -> usize {
    let added = pci::rescan_new();
    let devices = pci::DEVICES.lock().clone();
    let rules = builtin_rank_rules();
    let mut guard = STATE.lock();
    let Some(state) = guard.as_mut() else { return 0; };
    for d in devices {
        let input = pci_input(d);
        let cand = rank_pci_candidate(d, &input, &rules);
        let (id, _) = state.bus.attach(input);
        state.setup.on_detect(&id, "PCI");
        if let Some(c) = cand {
            state.candidates.entry(id).or_insert(c);
        }
    }
    let present = state.bus.present_devices().len();
    drop(guard);
    let unbound_count = unbound().lines().count();
    crate::kprintln!("HKOS_PNP_RESCAN devices={} unbound={} new_pci={}", present, unbound_count, added.len());
    notify_change(present as u64, format!("hardware rescan: {} devices", present), None);
    present
}

pub fn register_acpi(hid: &str, uid: &str, driver: &'static str, label: &str) {
    let input = DeviceIdentityInput {
        location: BusLocation::Acpi {
            hid: String::from(hid),
            uid: String::from(uid),
        },
        parent_id: None,
        vendor_id: 0,
        device_id: 0,
        subsys_vendor_id: 0,
        subsys_device_id: 0,
        class: 0,
        subclass: 0,
        prog_if: 0,
        revision: 0,
        serial: None,
        capabilities: Vec::new(),
    };
    let mut guard = STATE.lock();
    let Some(state) = guard.as_mut() else { return; };
    let (id, generation) = state.bus.attach(input);
    state.setup.on_detect(&id, label);
    let ok = state.setup.begin_stage_driver(&id, driver, true)
        && state.setup.begin_verify_io(&id)
        && state.setup.complete_verify_io(&id, true)
        && state.bus.bind_driver(&id, generation, driver).is_ok();
    drop(guard);
    if ok {
        crate::kprintln!("HKOS_PNP_READY driver={} generation={} id={}", driver, generation, id);
        GENERATION.fetch_add(1, Ordering::AcqRel);
    }
}

pub fn register_storage(
    controller: &str,
    channel: u16,
    lun: u16,
    serial: Option<&str>,
    model: &str,
    driver: &'static str,
) -> Option<String> {
    let clean_serial = serial.map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    let input = DeviceIdentityInput {
        location: BusLocation::Storage {
            controller_id: String::from(controller),
            channel,
            lun,
        },
        parent_id: None,
        vendor_id: 0,
        device_id: 0,
        subsys_vendor_id: 0,
        subsys_device_id: 0,
        class: 0x01,
        subclass: 0,
        prog_if: 0,
        revision: 0,
        serial: clean_serial,
        capabilities: Vec::new(),
    };
    let mut guard = STATE.lock();
    let state = guard.as_mut()?;
    let (id, generation) = state.bus.attach(input);
    state.setup.on_detect(&id, model);
    let ok = state.setup.begin_stage_driver(&id, driver, true)
        && state.setup.begin_verify_io(&id)
        && state.setup.complete_verify_io(&id, true)
        && state.bus.bind_driver(&id, generation, driver).is_ok();
    drop(guard);
    if ok {
        crate::kprintln!("HKOS_PNP_READY driver={} generation={} id={}", driver, generation, id);
        GENERATION.fetch_add(1, Ordering::AcqRel);
    }
    Some(id)
}

pub fn unregister_storage(instance_id: &str) {
    let mut guard = STATE.lock();
    let Some(state) = guard.as_mut() else { return; };
    let gen = state.bus.detach(instance_id).unwrap_or(0);
    state.setup.on_unplug(instance_id);
    drop(guard);
    crate::kprintln!("HKOS_PNP_REMOVED driver=storage id={}", instance_id);
    notify_change(gen, format!("storage removed: {}", instance_id), None);
}

pub fn suspend_all() -> usize {
    let mut guard = STATE.lock();
    let Some(state) = guard.as_mut() else { return 0; };
    let n = state.setup.suspend_all().len();
    drop(guard);
    crate::kprintln!("HKOS_PNP_SUSPEND quiesced={}", n);
    n
}

pub fn resume_all() -> usize {
    let mut guard = STATE.lock();
    let Some(state) = guard.as_mut() else { return 0; };
    let n = state.setup.resume_all().len();
    drop(guard);
    crate::kprintln!("HKOS_PNP_RESUME woken={}", n);
    n
}

pub fn candidate(d: Device, name: &str) {
    let id = parent(d);
    let mut guard = STATE.lock();
    if let Some(s) = guard.as_mut() {
        s.setup.set_candidate(&id, name);
        s.candidates.insert(id, (String::from(name), MatchTier::ExactHwid));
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

pub fn entries() -> Vec<PnpDeviceSnapshot> {
    let mut out = Vec::new();
    let guard = STATE.lock();
    if let Some(state) = guard.as_ref() {
        for dev in state.bus.present_devices() {
            let Some(entry) = state.setup.get(&dev.instance_id) else {
                continue;
            };
            let bus_kind = match &dev.location {
                BusLocation::Pci { .. } => "pci",
                BusLocation::Usb { .. } => "usb",
                BusLocation::Storage { .. } => "stor",
                BusLocation::Acpi { .. } => "acpi",
                BusLocation::Virtual { .. } => "virt",
            };
            let hw_key = format!(
                "{}:{:04x}:{:04x}:{:02x}{:02x}",
                bus_kind, dev.vendor_id, dev.device_id, dev.class, dev.subclass
            );
            let subsys_key = if bus_kind == "pci" && (dev.subsys_vendor_id != 0 || dev.subsys_device_id != 0) {
                Some(format!(
                    "{}:{:04x}:{:04x}:{:02x}{:02x}:{:04x}:{:04x}",
                    bus_kind, dev.vendor_id, dev.device_id, dev.class, dev.subclass, dev.subsys_vendor_id, dev.subsys_device_id
                ))
            } else {
                None
            };
            let (candidate_driver, match_tier) = state
                .candidates
                .get(&dev.instance_id)
                .map(|(n, t)| (Some(n.clone()), Some(*t)))
                .unwrap_or((None, None));
            out.push(PnpDeviceSnapshot {
                instance_id: dev.instance_id.clone(),
                hw_key,
                subsys_key,
                bus_kind,
                label: entry.label.clone(),
                stage: entry.stage,
                active_driver: entry.active_driver.clone(),
                previous_driver: entry.previous_driver.clone(),
                candidate_driver,
                match_tier,
                generation: dev.removal_generation,
                io_verified: entry.io_verified,
                last_error: entry.last_error.clone(),
            });
        }
    }
    out
}

pub fn inventory() -> String {
    use core::fmt::Write;
    let mut out = String::new();
    for e in entries() {
        let _ = writeln!(
            out,
            "{}\t{}\t{}\t{}\t{:?}\t{}\t{}\t{}",
            e.hw_key,
            e.subsys_key.as_deref().unwrap_or("-"),
            e.instance_id,
            e.generation,
            e.stage,
            e.active_driver.as_deref().unwrap_or("-"),
            e.candidate_driver.as_deref().unwrap_or("-"),
            e.label
        );
    }
    out
}
