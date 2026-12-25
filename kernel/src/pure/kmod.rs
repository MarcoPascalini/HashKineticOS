// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kernel module dependency graph, lifecycle state machine, and ELF64 relocatable validation.
use alloc::{collections::BTreeMap, string::String, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleState {
    Registered,
    Active,
    Unloaded,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleRecord {
    pub name: String,
    pub version: String,
    pub deps: Vec<String>,
    pub builtin: bool,
    pub state: ModuleState,
    pub refcount: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KmodError {
    Duplicate,
    NotFound,
    MissingDep,
    Cycle,
    InUse,
    InvalidElf,
    UnsupportedArch,
    NotRelocatable,
    UnsupportedReloc,
    UnknownSymbol,
    InvalidPe,
    BadModinfo,
}

#[derive(Default)]
pub struct ModuleTable {
    modules: BTreeMap<String, ModuleRecord>,
}

impl ModuleTable {
    pub const fn new() -> Self {
        Self { modules: BTreeMap::new() }
    }

    pub fn register(&mut self, name: &str, version: &str, deps: &[&str], builtin: bool) -> Result<(), KmodError> {
        if name.is_empty() || self.modules.contains_key(name) {
            return Err(KmodError::Duplicate);
        }
        for &d in deps {
            if d == name {
                return Err(KmodError::Cycle);
            }
            if !self.modules.get(d).is_some_and(|m| m.state == ModuleState::Active || m.state == ModuleState::Registered) {
                return Err(KmodError::MissingDep);
            }
        }
        if self.would_cycle(name, deps) {
            return Err(KmodError::Cycle);
        }
        let dep_vec: Vec<String> = deps.iter().map(|s| String::from(*s)).collect();
        for d in &dep_vec {
            if let Some(m) = self.modules.get_mut(d) {
                m.refcount = m.refcount.saturating_add(1);
            }
        }
        self.modules.insert(
            String::from(name),
            ModuleRecord {
                name: String::from(name),
                version: String::from(version),
                deps: dep_vec,
                builtin,
                state: ModuleState::Active,
                refcount: 0,
            },
        );
        Ok(())
    }

    fn would_cycle(&self, target: &str, deps: &[&str]) -> bool {
        let mut stack: Vec<String> = deps.iter().map(|s| String::from(*s)).collect();
        let mut seen: Vec<String> = Vec::new();
        while let Some(cur) = stack.pop() {
            if cur == target {
                return true;
            }
            if seen.contains(&cur) {
                continue;
            }
            seen.push(cur.clone());
            if let Some(m) = self.modules.get(&cur) {
                for d in &m.deps {
                    stack.push(d.clone());
                }
            }
        }
        false
    }

    pub fn unload(&mut self, name: &str) -> Result<(), KmodError> {
        let (builtin, refcount, state, deps) = {
            let m = self.modules.get(name).ok_or(KmodError::NotFound)?;
            (m.builtin, m.refcount, m.state, m.deps.clone())
        };
        if builtin || refcount > 0 || state != ModuleState::Active {
            return Err(KmodError::InUse);
        }
        for d in deps {
            if let Some(dep) = self.modules.get_mut(&d) {
                dep.refcount = dep.refcount.saturating_sub(1);
            }
        }
        if let Some(m) = self.modules.get_mut(name) {
            m.state = ModuleState::Unloaded;
        }
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&ModuleRecord> {
        self.modules.get(name)
    }

    pub fn list(&self) -> Vec<&ModuleRecord> {
        self.modules.values().collect()
    }

    pub fn mark_failed(&mut self, name: &str) -> Result<(), KmodError> {
        let m = self.modules.get_mut(name).ok_or(KmodError::NotFound)?;
        m.state = ModuleState::Failed;
        Ok(())
    }
}

/// Driver execution family (G05-A / G05-E). Concurrent families may bind different devices,
/// never the same PCI function simultaneously without an explicit filter/share model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriverFamily {
    Native,
    LinuxCompat,
    WindowsCompat,
}

/// Explicit IOMMU DMA isolation policy (G05-H). Never silently claim isolation when unavailable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IommuPolicy {
    HardwareIsolated { domain_id: u32 },
    RestrictedFallback,
}

/// PCI bus/device/function address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PciAddress {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
}

/// Reserved PCI BAR MMIO/PIO range (G05-G).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PciBarRange {
    pub bar_index: u8,
    pub base: u64,
    pub size: u64,
}

impl PciBarRange {
    pub fn is_valid(&self) -> bool {
        self.size > 0 && self.base.checked_add(self.size).is_some()
    }

    pub fn overlaps(&self, other: &Self) -> bool {
        if !self.is_valid() || !other.is_valid() {
            return false;
        }
        let a_end = self.base + self.size;
        let b_end = other.base + other.size;
        self.base < b_end && other.base < a_end
    }
}

/// Per-device matching rule for the driver broker (G05-A).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DriverMatchRule {
    pub vendor_id: Option<u16>,
    pub device_id: Option<u16>,
    pub class: Option<u8>,
    pub subclass: Option<u8>,
}

impl DriverMatchRule {
    pub fn matches(&self, vendor_id: u16, device_id: u16, class: u8, subclass: u8) -> bool {
        self.vendor_id.map_or(true, |v| v == vendor_id)
            && self.device_id.map_or(true, |d| d == device_id)
            && self.class.map_or(true, |c| c == class)
            && self.subclass.map_or(true, |s| s == subclass)
    }

    pub const fn specificity(&self) -> u8 {
        (self.vendor_id.is_some() as u8)
            + (self.device_id.is_some() as u8)
            + (self.class.is_some() as u8)
            + (self.subclass.is_some() as u8)
    }
}

/// Driver execution track for deterministic multi-track arbitration (ST-DRV-04).
/// Priority order: `NativeRust` > `LinuxKpi` > `WdmKmdf`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriverTrack {
    NativeRust,
    LinuxKpi,
    WdmKmdf,
}

impl DriverTrack {
    pub const fn priority(self) -> u8 {
        match self {
            Self::NativeRust => 3,
            Self::LinuxKpi => 2,
            Self::WdmKmdf => 1,
        }
    }

    pub const fn to_family(self) -> DriverFamily {
        match self {
            Self::NativeRust => DriverFamily::Native,
            Self::LinuxKpi => DriverFamily::LinuxCompat,
            Self::WdmKmdf => DriverFamily::WindowsCompat,
        }
    }

    pub const fn from_family(family: DriverFamily) -> Self {
        match family {
            DriverFamily::Native => Self::NativeRust,
            DriverFamily::LinuxCompat => Self::LinuxKpi,
            DriverFamily::WindowsCompat => Self::WdmKmdf,
        }
    }
}

/// Candidate driver entry for deterministic multi-track arbitration (ST-DRV-04).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriverCandidate {
    pub driver: String,
    pub track: DriverTrack,
    pub rule: DriverMatchRule,
}

/// Capability-scoped hardware resource grants for a bound driver (ST-DRV-01).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DriverCaps {
    pub pci_config: bool,
    pub mmio: bool,
    pub dma: bool,
    pub irq: bool,
    pub max_dma_bytes: u64,
}

impl DriverCaps {
    pub const fn none() -> Self {
        Self { pci_config: false, mmio: false, dma: false, irq: false, max_dma_bytes: 0 }
    }

    pub const fn standard(max_dma_bytes: u64) -> Self {
        Self { pci_config: true, mmio: true, dma: max_dma_bytes > 0, irq: true, max_dma_bytes }
    }
}

/// Fault-containment and quarantine state for a bound device (ST-DRV-01).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FaultState {
    Healthy,
    Degraded { fault_count: u32 },
    Quarantined { fault_count: u32, reason: String },
}

impl FaultState {
    pub const fn is_quarantined(&self) -> bool {
        matches!(self, Self::Quarantined { .. })
    }
}

/// Active device ownership record managed by `DriverBroker`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceBinding {
    pub addr: PciAddress,
    pub driver: String,
    pub family: DriverFamily,
    pub bars: Vec<PciBarRange>,
    pub irq_vector: Option<u8>,
    pub iommu: IommuPolicy,
    pub enabled: bool,
    pub previous_driver: Option<(String, DriverFamily)>,
    pub caps: DriverCaps,
    pub fault_state: FaultState,
    pub fault_threshold: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrokerError {
    AlreadyBound,
    BarConflict,
    InvalidBar,
    NotBound,
    NoRollbackTarget,
    CapabilityDenied,
    DeviceDisabled,
    Quarantined,
    AddressOverflow,
    OutOfBounds,
    InvalidRequest,
}

/// Arbitrates single device ownership, PCI BAR reservations, IRQ routing metadata,
/// IOMMU policy, safe enable/disable, and driver update/rollback (DRV-06, G05-A/E/G/H).
#[derive(Default)]
pub struct DriverBroker {
    bindings: BTreeMap<PciAddress, DeviceBinding>,
}

impl DriverBroker {
    pub const fn new() -> Self {
        Self { bindings: BTreeMap::new() }
    }

    pub fn bind_device(
        &mut self,
        addr: PciAddress,
        driver: &str,
        family: DriverFamily,
        bars: &[PciBarRange],
        irq_vector: Option<u8>,
        iommu: IommuPolicy,
    ) -> Result<(), BrokerError> {
        if self.bindings.contains_key(&addr) {
            return Err(BrokerError::AlreadyBound);
        }
        for (i, bar) in bars.iter().enumerate() {
            if !bar.is_valid() {
                return Err(BrokerError::InvalidBar);
            }
            for other in &bars[i + 1..] {
                if bar.overlaps(other) {
                    return Err(BrokerError::BarConflict);
                }
            }
            for existing in self.bindings.values() {
                if existing.bars.iter().any(|b| bar.overlaps(b)) {
                    return Err(BrokerError::BarConflict);
                }
            }
        }
        self.bindings.insert(
            addr,
            DeviceBinding {
                addr,
                driver: String::from(driver),
                family,
                bars: bars.to_vec(),
                irq_vector,
                iommu,
                enabled: true,
                previous_driver: None,
                caps: DriverCaps::none(),
                fault_state: FaultState::Healthy,
                fault_threshold: 3,
            },
        );
        Ok(())
    }

    pub fn unbind_device(&mut self, addr: PciAddress) -> Result<DeviceBinding, BrokerError> {
        self.bindings.remove(&addr).ok_or(BrokerError::NotBound)
    }

    pub fn set_enabled(&mut self, addr: PciAddress, enabled: bool) -> Result<(), BrokerError> {
        let b = self.bindings.get_mut(&addr).ok_or(BrokerError::NotBound)?;
        if enabled && b.fault_state.is_quarantined() {
            return Err(BrokerError::Quarantined);
        }
        b.enabled = enabled;
        Ok(())
    }

    pub fn grant_capabilities(&mut self, addr: PciAddress, caps: DriverCaps) -> Result<(), BrokerError> {
        let b = self.bindings.get_mut(&addr).ok_or(BrokerError::NotBound)?;
        if b.fault_state.is_quarantined() {
            return Err(BrokerError::Quarantined);
        }
        b.caps = caps;
        Ok(())
    }

    pub fn set_fault_threshold(&mut self, addr: PciAddress, threshold: u32) -> Result<(), BrokerError> {
        if threshold == 0 {
            return Err(BrokerError::InvalidRequest);
        }
        let b = self.bindings.get_mut(&addr).ok_or(BrokerError::NotBound)?;
        b.fault_threshold = threshold;
        Ok(())
    }

    fn require_active(&self, addr: PciAddress) -> Result<&DeviceBinding, BrokerError> {
        let b = self.bindings.get(&addr).ok_or(BrokerError::NotBound)?;
        if b.fault_state.is_quarantined() {
            return Err(BrokerError::Quarantined);
        }
        if !b.enabled {
            return Err(BrokerError::DeviceDisabled);
        }
        Ok(b)
    }

    pub fn check_pci_config_access(&self, addr: PciAddress) -> Result<(), BrokerError> {
        let b = self.require_active(addr)?;
        if !b.caps.pci_config {
            return Err(BrokerError::CapabilityDenied);
        }
        Ok(())
    }

    pub fn check_mmio_access(&self, addr: PciAddress, base: u64, len: u64) -> Result<(), BrokerError> {
        if len == 0 {
            return Err(BrokerError::InvalidRequest);
        }
        let b = self.require_active(addr)?;
        if !b.caps.mmio {
            return Err(BrokerError::CapabilityDenied);
        }
        let end = base.checked_add(len).ok_or(BrokerError::AddressOverflow)?;
        let in_bar = b.bars.iter().any(|bar| {
            bar.base
                .checked_add(bar.size)
                .is_some_and(|bar_end| base >= bar.base && end <= bar_end)
        });
        if !in_bar {
            return Err(BrokerError::OutOfBounds);
        }
        Ok(())
    }

    pub fn check_dma_grant(&self, addr: PciAddress, bytes: u64) -> Result<(), BrokerError> {
        if bytes == 0 {
            return Err(BrokerError::InvalidRequest);
        }
        let b = self.require_active(addr)?;
        if !b.caps.dma || bytes > b.caps.max_dma_bytes {
            return Err(BrokerError::CapabilityDenied);
        }
        Ok(())
    }

    pub fn check_irq_grant(&self, addr: PciAddress, vector: u8) -> Result<(), BrokerError> {
        let b = self.require_active(addr)?;
        if !b.caps.irq || b.irq_vector != Some(vector) {
            return Err(BrokerError::CapabilityDenied);
        }
        Ok(())
    }

    pub fn record_fault(&mut self, addr: PciAddress, reason: &str) -> Result<FaultState, BrokerError> {
        let b = self.bindings.get_mut(&addr).ok_or(BrokerError::NotBound)?;
        let prev = match &b.fault_state {
            FaultState::Healthy => 0,
            FaultState::Degraded { fault_count } | FaultState::Quarantined { fault_count, .. } => *fault_count,
        };
        let next = prev.saturating_add(1);
        if next >= b.fault_threshold {
            b.enabled = false;
            b.fault_state = FaultState::Quarantined {
                fault_count: next,
                reason: String::from(reason),
            };
        } else {
            b.fault_state = FaultState::Degraded { fault_count: next };
        }
        Ok(b.fault_state.clone())
    }

    pub fn quarantine_device(&mut self, addr: PciAddress, reason: &str) -> Result<(), BrokerError> {
        let b = self.bindings.get_mut(&addr).ok_or(BrokerError::NotBound)?;
        let count = match &b.fault_state {
            FaultState::Healthy => 1,
            FaultState::Degraded { fault_count } | FaultState::Quarantined { fault_count, .. } => {
                fault_count.saturating_add(1)
            }
        };
        b.enabled = false;
        b.fault_state = FaultState::Quarantined {
            fault_count: count,
            reason: String::from(reason),
        };
        Ok(())
    }

    pub fn clear_quarantine(&mut self, addr: PciAddress) -> Result<(), BrokerError> {
        let b = self.bindings.get_mut(&addr).ok_or(BrokerError::NotBound)?;
        b.fault_state = FaultState::Healthy;
        Ok(())
    }

    /// Deterministically select the highest-priority matching driver candidate.
    /// Order: `DriverTrack` priority (`NativeRust` > `LinuxKpi` > `WdmKmdf`),
    /// then `DriverMatchRule::specificity`, then lexicographically smallest driver name.
    pub fn arbitrate_candidates<'a>(
        candidates: &'a [DriverCandidate],
        vendor_id: u16,
        device_id: u16,
        class: u8,
        subclass: u8,
    ) -> Option<&'a DriverCandidate> {
        let mut best: Option<&'a DriverCandidate> = None;
        for cand in candidates {
            if !cand.rule.matches(vendor_id, device_id, class, subclass) {
                continue;
            }
            let replace = match best {
                None => true,
                Some(cur) => {
                    let cand_key = (cand.track.priority(), cand.rule.specificity());
                    let cur_key = (cur.track.priority(), cur.rule.specificity());
                    cand_key > cur_key || (cand_key == cur_key && cand.driver < cur.driver)
                }
            };
            if replace {
                best = Some(cand);
            }
        }
        best
    }

    pub fn update_driver(
        &mut self,
        addr: PciAddress,
        new_driver: &str,
        new_family: DriverFamily,
    ) -> Result<(), BrokerError> {
        let b = self.bindings.get_mut(&addr).ok_or(BrokerError::NotBound)?;
        b.previous_driver = Some((b.driver.clone(), b.family));
        b.driver = String::from(new_driver);
        b.family = new_family;
        Ok(())
    }

    pub fn rollback_driver(&mut self, addr: PciAddress) -> Result<(), BrokerError> {
        let b = self.bindings.get_mut(&addr).ok_or(BrokerError::NotBound)?;
        let (prev_name, prev_family) = b.previous_driver.take().ok_or(BrokerError::NoRollbackTarget)?;
        b.driver = prev_name;
        b.family = prev_family;
        Ok(())
    }

    pub fn get(&self, addr: PciAddress) -> Option<&DeviceBinding> {
        self.bindings.get(&addr)
    }

    pub fn list(&self) -> Vec<&DeviceBinding> {
        self.bindings.values().collect()
    }
}

/// PCI hardware device discovered during boot-time enumeration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DetectedDevice {
    pub addr: PciAddress,
    pub vendor_id: u16,
    pub device_id: u16,
    pub class: u8,
    pub subclass: u8,
    pub prog_if: u8,
    pub is_new_hardware: bool,
}

/// Catalog entry for a Linux KPI driver package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinuxDriverEntry {
    pub driver: String,
    pub package: String,
    pub open_source: bool,
    pub rule: DriverMatchRule,
}

/// Built-in open-source Linux KPI driver catalog for common laptop, desktop, and VM PCI hardware.
pub fn default_laptop_linux_driver_catalog() -> Vec<LinuxDriverEntry> {
    let entry = |driver: &str, package: &str, vendor_id: u16, device_id: Option<u16>, class: u8, subclass: u8| {
        LinuxDriverEntry {
            driver: String::from(driver),
            package: String::from(package),
            open_source: true,
            rule: DriverMatchRule {
                vendor_id: Some(vendor_id),
                device_id,
                class: Some(class),
                subclass: Some(subclass),
            },
        }
    };
    alloc::vec![
        // Captured laptop hardware (exact PCI IDs)
        entry("nouveau", "linux-drv-nouveau", 0x10DE, Some(0x1619), 0x03, 0x00), // NVIDIA GTX 965M
        entry("iwlwifi", "linux-drv-iwlwifi", 0x8086, Some(0x095A), 0x02, 0x80), // Intel Wireless AC 7265
        entry("r8169", "linux-drv-r8169", 0x10EC, Some(0x8168), 0x02, 0x00),     // Realtek RTL8111/8168 GBE
        // Common Intel / AMD / NVIDIA / Realtek / VM open-source drivers
        entry("nouveau", "linux-drv-nouveau", 0x10DE, None, 0x03, 0x00),
        entry("i915", "linux-drv-i915", 0x8086, None, 0x03, 0x00),
        entry("amdgpu", "linux-drv-amdgpu", 0x1002, None, 0x03, 0x00),
        entry("iwlwifi", "linux-drv-iwlwifi", 0x8086, Some(0x2723), 0x02, 0x80), // Intel Wi-Fi 6 AX200
        entry("iwlwifi", "linux-drv-iwlwifi", 0x8086, None, 0x02, 0x80),
        entry("e1000e", "linux-drv-e1000e", 0x8086, Some(0x100E), 0x02, 0x00),
        entry("r8169", "linux-drv-r8169", 0x10EC, Some(0x8125), 0x02, 0x00),     // Realtek 2.5GbE
        entry("rtw88", "linux-drv-rtw88", 0x10EC, Some(0xC821), 0x02, 0x80),     // Realtek 8821CE Wi-Fi
        entry("virtio_gpu", "linux-drv-virtio-gpu", 0x1AF4, Some(0x1050), 0x03, 0x00),
        entry("virtio_net", "linux-drv-virtio-net", 0x1AF4, Some(0x1000), 0x02, 0x00),
        entry("vmwgfx", "linux-drv-vmwgfx", 0x15AD, Some(0x0405), 0x03, 0x00),
    ]
}

/// Boot-time automatic driver resolution decision for a detected device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutoDriverAction {
    KeepInstalled { driver: String, family: DriverFamily },
    InstallLinuxOpenSource { driver: String, package: String },
    BindCompatibleFallback { driver: String, class_label: &'static str },
    Unsupported,
}

/// Boot-time hardware detector and automatic driver resolver.
pub struct AutoDriverResolver;

impl AutoDriverResolver {
    /// Resolve boot-time driver actions for all detected PCI devices:
    /// 1. Keep any already-installed driver binding in `installed`.
    /// 2. Select the most specific free/open-source Linux KPI driver from `linux_catalog`.
    /// 3. Fall back to a safe class-compatible generic driver when no exact driver exists.
    /// 4. Refuse unknown/unsupported device classes with `AutoDriverAction::Unsupported`.
    pub fn resolve_on_boot(
        detected: &[DetectedDevice],
        installed: &DriverBroker,
        linux_catalog: &[LinuxDriverEntry],
    ) -> Vec<(PciAddress, AutoDriverAction)> {
        let mut plan = Vec::with_capacity(detected.len());
        for dev in detected {
            let action = if let Some(binding) = installed.get(dev.addr) {
                AutoDriverAction::KeepInstalled {
                    driver: binding.driver.clone(),
                    family: binding.family,
                }
            } else if let Some(entry) = Self::best_open_source_linux(dev, linux_catalog) {
                AutoDriverAction::InstallLinuxOpenSource {
                    driver: entry.driver.clone(),
                    package: entry.package.clone(),
                }
            } else if let Some((driver, class_label)) =
                Self::compatible_fallback(dev.class, dev.subclass, dev.prog_if)
            {
                AutoDriverAction::BindCompatibleFallback {
                    driver: String::from(driver),
                    class_label,
                }
            } else {
                AutoDriverAction::Unsupported
            };
            plan.push((dev.addr, action));
        }
        plan
    }

    fn best_open_source_linux<'a>(
        dev: &DetectedDevice,
        linux_catalog: &'a [LinuxDriverEntry],
    ) -> Option<&'a LinuxDriverEntry> {
        let mut best: Option<&'a LinuxDriverEntry> = None;
        for entry in linux_catalog {
            if !entry.open_source
                || !entry.rule.matches(dev.vendor_id, dev.device_id, dev.class, dev.subclass)
            {
                continue;
            }
            let replace = match best {
                None => true,
                Some(cur) => {
                    let cand_spec = entry.rule.specificity();
                    let cur_spec = cur.rule.specificity();
                    cand_spec > cur_spec || (cand_spec == cur_spec && entry.driver < cur.driver)
                }
            };
            if replace {
                best = Some(entry);
            }
        }
        best
    }

    /// Safe class-compatible generic fallback drivers for standard PCI classes.
    pub const fn compatible_fallback(
        class: u8,
        subclass: u8,
        prog_if: u8,
    ) -> Option<(&'static str, &'static str)> {
        match (class, subclass, prog_if) {
            (0x01, 0x06, 0x01) => Some(("ahci_generic", "AHCI")),
            (0x01, 0x08, 0x02) => Some(("nvme_generic", "NVMe")),
            (0x0c, 0x03, 0x30) => Some(("xhci_generic", "xHCI")),
            (0x09, _, _) => Some(("hid_generic", "HID")),
            (0x04, 0x03, _) => Some(("hda_generic", "HDA")),
            (0x03, 0x00, _) => Some(("drm_gop_generic", "DRM-GOP")),
            (0x02, 0x00, _) => Some(("nic_generic", "generic-NIC")),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModuleElfSummary {
    pub sections: u16,
    pub total_bytes: usize,
}

/// Validate a relocatable ELF64 x86-64 object (`ET_REL`) before module binding.
pub fn validate_elf64_module(bytes: &[u8]) -> Result<ModuleElfSummary, KmodError> {
    if bytes.len() < 64 || &bytes[0..4] != b"\x7fELF" {
        return Err(KmodError::InvalidElf);
    }
    if bytes[4] != 2 || bytes[5] != 1 || bytes[6] != 1 {
        return Err(KmodError::InvalidElf);
    }
    let e_type = u16::from_le_bytes([bytes[16], bytes[17]]);
    if e_type != 1 {
        return Err(KmodError::NotRelocatable);
    }
    let e_machine = u16::from_le_bytes([bytes[18], bytes[19]]);
    if e_machine != 0x3E {
        return Err(KmodError::UnsupportedArch);
    }
    let e_shoff = u64::from_le_bytes(bytes[40..48].try_into().map_err(|_| KmodError::InvalidElf)?) as usize;
    let e_shentsize = u16::from_le_bytes([bytes[58], bytes[59]]) as usize;
    let e_shnum = u16::from_le_bytes([bytes[60], bytes[61]]);
    if e_shentsize < 64 || e_shnum == 0 || e_shnum > 256 {
        return Err(KmodError::InvalidElf);
    }
    let sh_end = e_shoff
        .checked_add((e_shnum as usize).checked_mul(e_shentsize).ok_or(KmodError::InvalidElf)?)
        .ok_or(KmodError::InvalidElf)?;
    if sh_end > bytes.len() {
        return Err(KmodError::InvalidElf);
    }
    Ok(ModuleElfSummary { sections: e_shnum, total_bytes: bytes.len() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_deps_and_refcounts() {
        let mut t = ModuleTable::new();
        assert_eq!(t.register("nvme", "1.0", &["pci"], false), Err(KmodError::MissingDep));
        t.register("pci", "1.0", &[], true).unwrap();
        t.register("nvme", "1.0", &["pci"], false).unwrap();
        t.register("nvme_test", "1.0", &["nvme"], false).unwrap();
        assert_eq!(t.unload("nvme"), Err(KmodError::InUse));
        t.unload("nvme_test").unwrap();
        t.unload("nvme").unwrap();
        assert_eq!(t.unload("pci"), Err(KmodError::InUse));
    }

    #[test]
    fn validates_relocatable_elf64() {
        let mut elf = alloc::vec![0u8; 64 + 64];
        elf[0..4].copy_from_slice(b"\x7fELF");
        elf[4] = 2; elf[5] = 1; elf[6] = 1;
        elf[16..18].copy_from_slice(&1u16.to_le_bytes()); // ET_REL
        elf[18..20].copy_from_slice(&0x3Eu16.to_le_bytes()); // EM_X86_64
        elf[40..48].copy_from_slice(&64u64.to_le_bytes());
        elf[58..60].copy_from_slice(&64u16.to_le_bytes());
        elf[60..62].copy_from_slice(&1u16.to_le_bytes());
        assert_eq!(validate_elf64_module(&elf), Ok(ModuleElfSummary { sections: 1, total_bytes: 128 }));
        elf[16..18].copy_from_slice(&2u16.to_le_bytes()); // ET_EXEC rejected
        assert_eq!(validate_elf64_module(&elf), Err(KmodError::NotRelocatable));
    }

    #[test]
    fn broker_enforces_single_owner_bar_isolation_and_rollback() {
        let mut broker = DriverBroker::new();
        let gpu = PciAddress { bus: 0, device: 2, function: 0 };
        let nic = PciAddress { bus: 0, device: 3, function: 0 };
        let audio = PciAddress { bus: 0, device: 4, function: 0 };

        let gpu_bar = [PciBarRange { bar_index: 0, base: 0xfe00_0000, size: 0x10_0000 }];
        broker.bind_device(gpu, "virtio_gpu", DriverFamily::Native, &gpu_bar, Some(34), IommuPolicy::HardwareIsolated { domain_id: 1 }).unwrap();

        // Competing driver on same function is rejected.
        assert_eq!(
            broker.bind_device(gpu, "linux_drm", DriverFamily::LinuxCompat, &gpu_bar, Some(34), IommuPolicy::RestrictedFallback),
            Err(BrokerError::AlreadyBound)
        );

        // Overlapping BAR on a different device is rejected and leaves no partial binding.
        let bad_bar = [PciBarRange { bar_index: 0, base: 0xfe08_0000, size: 0x1_0000 }];
        assert_eq!(
            broker.bind_device(nic, "e1000", DriverFamily::LinuxCompat, &bad_bar, Some(35), IommuPolicy::RestrictedFallback),
            Err(BrokerError::BarConflict)
        );
        assert!(broker.get(nic).is_none());

        // Concurrent driver families on distinct devices with non-overlapping BARs succeed.
        let nic_bar = [PciBarRange { bar_index: 0, base: 0xfebc_0000, size: 0x2_0000 }];
        let audio_bar = [PciBarRange { bar_index: 0, base: 0xfebe_0000, size: 0x4000 }];
        broker.bind_device(nic, "linux_e1000", DriverFamily::LinuxCompat, &nic_bar, Some(35), IommuPolicy::RestrictedFallback).unwrap();
        broker.bind_device(audio, "win_hda", DriverFamily::WindowsCompat, &audio_bar, Some(36), IommuPolicy::RestrictedFallback).unwrap();
        assert_eq!(broker.get(nic).unwrap().iommu, IommuPolicy::RestrictedFallback);

        // Safe enable/disable, update, and rollback.
        broker.set_enabled(nic, false).unwrap();
        assert!(!broker.get(nic).unwrap().enabled);
        broker.update_driver(nic, "hk_e1000", DriverFamily::Native).unwrap();
        assert_eq!(broker.get(nic).unwrap().driver, "hk_e1000");
        broker.rollback_driver(nic).unwrap();
        assert_eq!(broker.get(nic).unwrap().driver, "linux_e1000");
        assert_eq!(broker.get(nic).unwrap().family, DriverFamily::LinuxCompat);

        // Matching rule check.
        let rule = DriverMatchRule { vendor_id: Some(0x1af4), device_id: None, class: Some(0x03), subclass: None };
        assert!(rule.matches(0x1af4, 0x1050, 0x03, 0x00));
        assert!(!rule.matches(0x8086, 0x1050, 0x03, 0x00));
    }

    #[test]
    fn broker_capability_grants_and_quarantine() {
        let mut broker = DriverBroker::new();
        let nic = PciAddress { bus: 0, device: 5, function: 0 };
        let bars = [PciBarRange { bar_index: 0, base: 0xf000_0000, size: 0x4000 }];
        broker
            .bind_device(nic, "hk_nic", DriverFamily::Native, &bars, Some(40), IommuPolicy::HardwareIsolated { domain_id: 2 })
            .unwrap();

        // Default capabilities are none.
        assert_eq!(broker.check_pci_config_access(nic), Err(BrokerError::CapabilityDenied));
        assert_eq!(broker.check_mmio_access(nic, 0xf000_0000, 0x100), Err(BrokerError::CapabilityDenied));
        assert_eq!(broker.check_dma_grant(nic, 4096), Err(BrokerError::CapabilityDenied));
        assert_eq!(broker.check_irq_grant(nic, 40), Err(BrokerError::CapabilityDenied));

        // Grant capabilities and verify scoped checks.
        broker.grant_capabilities(nic, DriverCaps::standard(0x1_0000)).unwrap();
        assert_eq!(broker.check_pci_config_access(nic), Ok(()));
        assert_eq!(broker.check_mmio_access(nic, 0xf000_0100, 0x200), Ok(()));
        assert_eq!(broker.check_mmio_access(nic, 0xf000_3f00, 0x200), Err(BrokerError::OutOfBounds));
        assert_eq!(broker.check_mmio_access(nic, u64::MAX - 8, 16), Err(BrokerError::AddressOverflow));
        assert_eq!(broker.check_dma_grant(nic, 0x1_0000), Ok(()));
        assert_eq!(broker.check_dma_grant(nic, 0x1_0001), Err(BrokerError::CapabilityDenied));
        assert_eq!(broker.check_irq_grant(nic, 40), Ok(()));
        assert_eq!(broker.check_irq_grant(nic, 41), Err(BrokerError::CapabilityDenied));

        // Fault containment and quarantine.
        broker.set_fault_threshold(nic, 2).unwrap();
        assert_eq!(broker.record_fault(nic, "dma timeout").unwrap(), FaultState::Degraded { fault_count: 1 });
        assert_eq!(broker.check_mmio_access(nic, 0xf000_0000, 4), Ok(()));
        assert!(broker.record_fault(nic, "mmio parity").unwrap().is_quarantined());
        assert!(!broker.get(nic).unwrap().enabled);
        assert_eq!(broker.check_mmio_access(nic, 0xf000_0000, 4), Err(BrokerError::Quarantined));
        assert_eq!(broker.set_enabled(nic, true), Err(BrokerError::Quarantined));

        // Explicit recovery clears quarantine, then allows re-enable.
        broker.clear_quarantine(nic).unwrap();
        broker.set_enabled(nic, true).unwrap();
        assert_eq!(broker.check_mmio_access(nic, 0xf000_0000, 4), Ok(()));
    }

    #[test]
    fn broker_arbitrates_tracks_deterministically() {
        let generic_native = DriverCandidate {
            driver: String::from("hk_net_generic"),
            track: DriverTrack::NativeRust,
            rule: DriverMatchRule { vendor_id: None, device_id: None, class: Some(0x02), subclass: Some(0x00) },
        };
        let exact_linux = DriverCandidate {
            driver: String::from("linux_e1000e"),
            track: DriverTrack::LinuxKpi,
            rule: DriverMatchRule { vendor_id: Some(0x8086), device_id: Some(0x100e), class: Some(0x02), subclass: Some(0x00) },
        };
        let exact_wdm = DriverCandidate {
            driver: String::from("wdm_e1000"),
            track: DriverTrack::WdmKmdf,
            rule: DriverMatchRule { vendor_id: Some(0x8086), device_id: Some(0x100e), class: Some(0x02), subclass: Some(0x00) },
        };

        // NativeRust beats LinuxKpi and WdmKmdf regardless of input order.
        let cands = [exact_wdm.clone(), exact_linux.clone(), generic_native.clone()];
        let winner = DriverBroker::arbitrate_candidates(&cands, 0x8086, 0x100e, 0x02, 0x00).unwrap();
        assert_eq!(winner.driver, "hk_net_generic");
        assert_eq!(winner.track, DriverTrack::NativeRust);

        // LinuxKpi beats WdmKmdf when NativeRust is absent.
        let cands2 = [exact_wdm.clone(), exact_linux.clone()];
        let winner2 = DriverBroker::arbitrate_candidates(&cands2, 0x8086, 0x100e, 0x02, 0x00).unwrap();
        assert_eq!(winner2.driver, "linux_e1000e");
        assert_eq!(winner2.track, DriverTrack::LinuxKpi);

        // Same track: higher specificity wins; equal specificity: lexicographical driver name wins.
        let linux_b = DriverCandidate {
            driver: String::from("linux_b"),
            track: DriverTrack::LinuxKpi,
            rule: DriverMatchRule { vendor_id: Some(0x8086), device_id: None, class: None, subclass: None },
        };
        let linux_a = DriverCandidate {
            driver: String::from("linux_a"),
            track: DriverTrack::LinuxKpi,
            rule: DriverMatchRule { vendor_id: Some(0x8086), device_id: None, class: None, subclass: None },
        };
        let cands3 = [linux_b, linux_a];
        let winner3 = DriverBroker::arbitrate_candidates(&cands3, 0x8086, 0x100e, 0x02, 0x00).unwrap();
        assert_eq!(winner3.driver, "linux_a");
    }

    #[test]
    fn auto_driver_resolver_boot_policies() {
        let mut installed = DriverBroker::new();
        let addr_installed = PciAddress { bus: 0, device: 1, function: 0 };
        let addr_new_linux = PciAddress { bus: 0, device: 2, function: 0 };
        let addr_fallback_nvme = PciAddress { bus: 0, device: 3, function: 0 };
        let addr_fallback_xhci = PciAddress { bus: 0, device: 4, function: 0 };
        let addr_unknown = PciAddress { bus: 0, device: 5, function: 0 };

        let bar = [PciBarRange { bar_index: 0, base: 0xf100_0000, size: 0x4000 }];
        installed
            .bind_device(
                addr_installed,
                "hk_e1000",
                DriverFamily::Native,
                &bar,
                Some(33),
                IommuPolicy::HardwareIsolated { domain_id: 1 },
            )
            .unwrap();

        let catalog = [
            LinuxDriverEntry {
                driver: String::from("closed_gpu_blob"),
                package: String::from("linux-drv-closed"),
                open_source: false,
                rule: DriverMatchRule {
                    vendor_id: Some(0x10de),
                    device_id: Some(0x2684),
                    class: Some(0x03),
                    subclass: Some(0x00),
                },
            },
            LinuxDriverEntry {
                driver: String::from("nouveau"),
                package: String::from("linux-drv-nouveau"),
                open_source: true,
                rule: DriverMatchRule {
                    vendor_id: Some(0x10de),
                    device_id: Some(0x2684),
                    class: Some(0x03),
                    subclass: Some(0x00),
                },
            },
            LinuxDriverEntry {
                driver: String::from("e1000e"),
                package: String::from("linux-drv-e1000e"),
                open_source: true,
                rule: DriverMatchRule {
                    vendor_id: Some(0x8086),
                    device_id: Some(0x100e),
                    class: Some(0x02),
                    subclass: Some(0x00),
                },
            },
        ];

        let detected = [
            DetectedDevice {
                addr: addr_installed,
                vendor_id: 0x8086,
                device_id: 0x100e,
                class: 0x02,
                subclass: 0x00,
                prog_if: 0x00,
                is_new_hardware: false,
            },
            DetectedDevice {
                addr: addr_new_linux,
                vendor_id: 0x10de,
                device_id: 0x2684,
                class: 0x03,
                subclass: 0x00,
                prog_if: 0x00,
                is_new_hardware: true,
            },
            DetectedDevice {
                addr: addr_fallback_nvme,
                vendor_id: 0x144d,
                device_id: 0xa80a,
                class: 0x01,
                subclass: 0x08,
                prog_if: 0x02,
                is_new_hardware: true,
            },
            DetectedDevice {
                addr: addr_fallback_xhci,
                vendor_id: 0x1b21,
                device_id: 0x2142,
                class: 0x0c,
                subclass: 0x03,
                prog_if: 0x30,
                is_new_hardware: true,
            },
            DetectedDevice {
                addr: addr_unknown,
                vendor_id: 0xdead,
                device_id: 0xbeef,
                class: 0xff,
                subclass: 0x00,
                prog_if: 0x00,
                is_new_hardware: true,
            },
        ];

        let plan = AutoDriverResolver::resolve_on_boot(&detected, &installed, &catalog);
        assert_eq!(plan.len(), 5);
        assert_eq!(
            plan[0],
            (
                addr_installed,
                AutoDriverAction::KeepInstalled {
                    driver: String::from("hk_e1000"),
                    family: DriverFamily::Native,
                }
            )
        );
        assert_eq!(
            plan[1],
            (
                addr_new_linux,
                AutoDriverAction::InstallLinuxOpenSource {
                    driver: String::from("nouveau"),
                    package: String::from("linux-drv-nouveau"),
                }
            )
        );
        assert_eq!(
            plan[2],
            (
                addr_fallback_nvme,
                AutoDriverAction::BindCompatibleFallback {
                    driver: String::from("nvme_generic"),
                    class_label: "NVMe",
                }
            )
        );
        assert_eq!(
            plan[3],
            (
                addr_fallback_xhci,
                AutoDriverAction::BindCompatibleFallback {
                    driver: String::from("xhci_generic"),
                    class_label: "xHCI",
                }
            )
        );
        assert_eq!(plan[4], (addr_unknown, AutoDriverAction::Unsupported));

        // Verify remaining class-compatible fallbacks.
        assert_eq!(AutoDriverResolver::compatible_fallback(0x01, 0x06, 0x01), Some(("ahci_generic", "AHCI")));
        assert_eq!(AutoDriverResolver::compatible_fallback(0x09, 0x00, 0x00), Some(("hid_generic", "HID")));
        assert_eq!(AutoDriverResolver::compatible_fallback(0x04, 0x03, 0x00), Some(("hda_generic", "HDA")));
        assert_eq!(AutoDriverResolver::compatible_fallback(0x03, 0x00, 0x00), Some(("drm_gop_generic", "DRM-GOP")));
        assert_eq!(AutoDriverResolver::compatible_fallback(0x02, 0x00, 0x00), Some(("nic_generic", "generic-NIC")));
        assert_eq!(AutoDriverResolver::compatible_fallback(0xfe, 0x00, 0x00), None);
    }

    #[test]
    fn default_laptop_catalog_resolves_nouveau_iwlwifi_and_r8169() {
        let catalog = default_laptop_linux_driver_catalog();
        let installed = DriverBroker::new();
        let gpu_addr = PciAddress { bus: 1, device: 0, function: 0 };
        let wifi_addr = PciAddress { bus: 2, device: 0, function: 0 };
        let eth_addr = PciAddress { bus: 3, device: 0, function: 0 };
        let detected = [
            DetectedDevice {
                addr: gpu_addr,
                vendor_id: 0x10DE,
                device_id: 0x1619,
                class: 0x03,
                subclass: 0x00,
                prog_if: 0x00,
                is_new_hardware: true,
            },
            DetectedDevice {
                addr: wifi_addr,
                vendor_id: 0x8086,
                device_id: 0x095A,
                class: 0x02,
                subclass: 0x80,
                prog_if: 0x00,
                is_new_hardware: true,
            },
            DetectedDevice {
                addr: eth_addr,
                vendor_id: 0x10EC,
                device_id: 0x8168,
                class: 0x02,
                subclass: 0x00,
                prog_if: 0x00,
                is_new_hardware: true,
            },
        ];

        let plan = AutoDriverResolver::resolve_on_boot(&detected, &installed, &catalog);
        assert_eq!(
            plan,
            alloc::vec![
                (
                    gpu_addr,
                    AutoDriverAction::InstallLinuxOpenSource {
                        driver: String::from("nouveau"),
                        package: String::from("linux-drv-nouveau"),
                    }
                ),
                (
                    wifi_addr,
                    AutoDriverAction::InstallLinuxOpenSource {
                        driver: String::from("iwlwifi"),
                        package: String::from("linux-drv-iwlwifi"),
                    }
                ),
                (
                    eth_addr,
                    AutoDriverAction::InstallLinuxOpenSource {
                        driver: String::from("r8169"),
                        package: String::from("linux-drv-r8169"),
                    }
                ),
            ]
        );
    }
}

/// Bus-specific physical/logical topology location for deterministic device instance IDs (`HK-18-01`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BusLocation {
    Pci { segment: u16, bus: u8, device: u8, function: u8 },
    Usb { host_bus: u8, port_route: Vec<u8>, interface: u8 },
    Storage { controller_id: String, channel: u16, lun: u16 },
    Acpi { hid: String, uid: String },
    Virtual { kind: String, index: u32 },
}

impl BusLocation {
    pub fn canonical_path(&self) -> String {
        match self {
            Self::Pci { segment, bus, device, function } => {
                alloc::format!("PCI\\SEG{:04X}\\{:02X}:{:02X}.{:X}", segment, bus, device, function)
            }
            Self::Usb { host_bus, port_route, interface } => {
                let mut route = String::new();
                for (i, p) in port_route.iter().enumerate() {
                    if i > 0 { route.push('.'); }
                    route.push_str(&alloc::format!("{}", p));
                }
                if route.is_empty() { route.push('0'); }
                alloc::format!("USB\\BUS{:02X}\\PORT{}\\IF{:02X}", host_bus, route, interface)
            }
            Self::Storage { controller_id, channel, lun } => {
                alloc::format!("STOR\\{}\\CH{}\\LUN{}", controller_id.to_ascii_uppercase(), channel, lun)
            }
            Self::Acpi { hid, uid } => {
                alloc::format!("ACPI\\{}\\{}", hid.to_ascii_uppercase(), uid)
            }
            Self::Virtual { kind, index } => {
                alloc::format!("VIRT\\{}\\{}", kind.to_ascii_uppercase(), index)
            }
        }
    }
}

/// Discovery input used to derive a stable, collision-free device instance ID (`HK-18-01`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceIdentityInput {
    pub location: BusLocation,
    pub parent_id: Option<String>,
    pub vendor_id: u16,
    pub device_id: u16,
    pub subsys_vendor_id: u16,
    pub subsys_device_id: u16,
    pub class: u8,
    pub subclass: u8,
    pub prog_if: u8,
    pub revision: u8,
    pub serial: Option<String>,
    pub capabilities: Vec<String>,
}

/// Discovered device node tracked across cold boot, removal, and replug (`HK-18-01`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInstance {
    pub instance_id: String,
    pub parent_id: Option<String>,
    pub location: BusLocation,
    pub vendor_id: u16,
    pub device_id: u16,
    pub subsys_vendor_id: u16,
    pub subsys_device_id: u16,
    pub class: u8,
    pub subclass: u8,
    pub prog_if: u8,
    pub revision: u8,
    pub serial: Option<String>,
    pub capabilities: Vec<String>,
    pub present: bool,
    pub removal_generation: u64,
    pub active_driver: Option<String>,
    pub previous_driver: Option<String>,
}

/// Deterministic device discovery registry with stable instance IDs, removal generations,
/// and driver bind/rollback tracking (`HK-18-01`).
#[derive(Default, Clone, Debug)]
pub struct DeviceDiscoveryRegistry {
    devices: BTreeMap<String, DeviceInstance>,
}

impl DeviceDiscoveryRegistry {
    pub fn new() -> Self {
        Self { devices: BTreeMap::new() }
    }

    /// Compute a stable instance ID distinguishing identical hardware by bus topology and serial.
    pub fn compute_instance_id(input: &DeviceIdentityInput) -> String {
        let base = alloc::format!(
            "{}#VID_{:04X}&PID_{:04X}&REV_{:02X}",
            input.location.canonical_path(),
            input.vendor_id,
            input.device_id,
            input.revision
        );
        if let Some(ref sn) = input.serial {
            let clean: String = sn
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .take(48)
                .collect();
            if !clean.is_empty() {
                return alloc::format!("{}&SN_{}", base, clean);
            }
        }
        base
    }

    /// Attach or replug a discovered device, returning `(instance_id, current_generation)`.
    pub fn attach(&mut self, input: DeviceIdentityInput) -> (String, u64) {
        let id = Self::compute_instance_id(&input);
        if let Some(existing) = self.devices.get_mut(&id) {
            if !existing.present {
                existing.present = true;
                existing.removal_generation = existing.removal_generation.saturating_add(1);
            }
            existing.parent_id = input.parent_id;
            existing.capabilities = input.capabilities;
            return (id, existing.removal_generation);
        }
        let rec = DeviceInstance {
            instance_id: id.clone(),
            parent_id: input.parent_id,
            location: input.location,
            vendor_id: input.vendor_id,
            device_id: input.device_id,
            subsys_vendor_id: input.subsys_vendor_id,
            subsys_device_id: input.subsys_device_id,
            class: input.class,
            subclass: input.subclass,
            prog_if: input.prog_if,
            revision: input.revision,
            serial: input.serial,
            capabilities: input.capabilities,
            present: true,
            removal_generation: 1,
            active_driver: None,
            previous_driver: None,
        };
        self.devices.insert(id.clone(), rec);
        (id, 1)
    }

    /// Mark a device removed and bump its removal generation so stale references fail.
    pub fn detach(&mut self, instance_id: &str) -> Option<u64> {
        let dev = self.devices.get_mut(instance_id)?;
        if dev.present {
            dev.present = false;
            dev.active_driver = None;
            dev.previous_driver = None;
            dev.removal_generation = dev.removal_generation.saturating_add(1);
        }
        Some(dev.removal_generation)
    }

    pub fn is_generation_current(&self, instance_id: &str, generation: u64) -> bool {
        self.devices
            .get(instance_id)
            .is_some_and(|d| d.present && d.removal_generation == generation)
    }

    pub fn get(&self, instance_id: &str) -> Option<&DeviceInstance> {
        self.devices.get(instance_id)
    }

    pub fn present_devices(&self) -> Vec<&DeviceInstance> {
        self.devices.values().filter(|d| d.present).collect()
    }

    /// Bind a driver only if `(instance_id, generation)` is current; records prior driver for rollback.
    pub fn bind_driver(&mut self, instance_id: &str, generation: u64, driver: &str) -> Result<(), BrokerError> {
        let dev = self.devices.get_mut(instance_id).ok_or(BrokerError::NotBound)?;
        if !dev.present || dev.removal_generation != generation {
            return Err(BrokerError::NotBound);
        }
        if dev.active_driver.as_deref() != Some(driver) {
            dev.previous_driver = dev.active_driver.take();
            dev.active_driver = Some(String::from(driver));
        }
        Ok(())
    }

    /// Roll back a bound device to its previously known-good driver.
    pub fn rollback_driver(&mut self, instance_id: &str, generation: u64) -> Result<String, BrokerError> {
        let dev = self.devices.get_mut(instance_id).ok_or(BrokerError::NotBound)?;
        if !dev.present || dev.removal_generation != generation {
            return Err(BrokerError::NotBound);
        }
        let prev = dev.previous_driver.take().ok_or(BrokerError::NoRollbackTarget)?;
        dev.active_driver = Some(prev.clone());
        Ok(prev)
    }
}

#[cfg(test)]
mod hk_18_01_tests {
    use super::*;

    fn mk_usb(port: Vec<u8>, serial: Option<&str>) -> DeviceIdentityInput {
        DeviceIdentityInput {
            location: BusLocation::Usb { host_bus: 1, port_route: port, interface: 0 },
            parent_id: Some(String::from("PCI\\SEG0000\\00:14.0")),
            vendor_id: 0x046D,
            device_id: 0xC52B,
            subsys_vendor_id: 0,
            subsys_device_id: 0,
            class: 0x03,
            subclass: 0x01,
            prog_if: 0x02,
            revision: 0x12,
            serial: serial.map(String::from),
            capabilities: alloc::vec![String::from("hid"), String::from("wakeup")],
        }
    }

    #[test]
    fn identical_devices_get_distinct_stable_instance_ids_and_replug_bumps_generation() {
        let mut reg = DeviceDiscoveryRegistry::new();
        let (id_a, gen_a1) = reg.attach(mk_usb(alloc::vec![1, 2], Some("SN-001")));
        let (id_b, gen_b1) = reg.attach(mk_usb(alloc::vec![1, 3], Some("SN-002")));
        let (id_c, gen_c1) = reg.attach(mk_usb(alloc::vec![1, 4], None));
        let (id_d, gen_d1) = reg.attach(mk_usb(alloc::vec![1, 5], None));

        assert_ne!(id_a, id_b);
        assert_ne!(id_c, id_d);
        assert_eq!((gen_a1, gen_b1, gen_c1, gen_d1), (1, 1, 1, 1));
        assert_eq!(reg.present_devices().len(), 4);

        // Bind & upgrade driver, then rollback cleanly.
        reg.bind_driver(&id_a, gen_a1, "usbhid_safe").unwrap();
        reg.bind_driver(&id_a, gen_a1, "logitech_native").unwrap();
        assert_eq!(reg.get(&id_a).unwrap().active_driver.as_deref(), Some("logitech_native"));
        assert_eq!(reg.rollback_driver(&id_a, gen_a1).unwrap(), "usbhid_safe");
        assert_eq!(reg.get(&id_a).unwrap().active_driver.as_deref(), Some("usbhid_safe"));

        // Unplug invalidates gen_a1; replug preserves id_a with incremented generation.
        let gen_removed = reg.detach(&id_a).unwrap();
        assert_eq!(gen_removed, 2);
        assert!(!reg.is_generation_current(&id_a, gen_a1));
        assert_eq!(reg.bind_driver(&id_a, gen_a1, "stale_drv"), Err(BrokerError::NotBound));

        let (id_a_replug, gen_a_replug) = reg.attach(mk_usb(alloc::vec![1, 2], Some("SN-001")));
        assert_eq!(id_a_replug, id_a);
        assert_eq!(gen_a_replug, 3);
        assert!(reg.get(&id_a).unwrap().active_driver.is_none());
        assert!(reg.get(&id_a).unwrap().previous_driver.is_none());
        assert!(reg.is_generation_current(&id_a, gen_a_replug));
        assert!(!reg.is_generation_current(&id_a, gen_a1));
    }
}

// ============================================================================
// HK-17-05: Native / Windows / Linux Cross-Family Driver Ownership Arbitration
// ============================================================================

/// Explicit shutdown-and-reset transfer lifecycle between native and foreign drivers (`HK-17-05`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferPhase {
    QuiescingOldOwner,
    OldOwnerShutDown,
    HardwareResetComplete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingTransfer {
    pub addr: PciAddress,
    pub from_driver: String,
    pub from_family: DriverFamily,
    pub to_driver: String,
    pub to_family: DriverFamily,
    pub new_bars: Vec<PciBarRange>,
    pub new_irq: Option<u8>,
    pub new_iommu: IommuPolicy,
    pub phase: TransferPhase,
    pub generation: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoverableDriverRecord {
    pub driver: String,
    pub family: DriverFamily,
    pub bars: Vec<PciBarRange>,
    pub irq_vector: Option<u8>,
    pub iommu: IommuPolicy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferError {
    NotBound,
    DoubleOwnershipDenied,
    TransferAlreadyActive,
    NoActiveTransfer,
    ShutdownRequired,
    ResetRequired,
    BarConflict,
    InvalidBar,
    NoRecoverableDriver,
}

/// Arbitrates exclusive single-owner device control across Native, Windows (WDM/KMDF),
/// and Linux KPI drivers, requiring explicit shutdown and hardware reset before resource
/// handoff and preserving last-known-good recovery across unplug/transfer faults (`HK-17-05`).
#[derive(Default)]
pub struct CrossFamilyArbiter {
    broker: DriverBroker,
    transfers: BTreeMap<PciAddress, PendingTransfer>,
    last_working: BTreeMap<PciAddress, RecoverableDriverRecord>,
    generations: BTreeMap<PciAddress, u64>,
}

impl CrossFamilyArbiter {
    pub const fn new() -> Self {
        Self {
            broker: DriverBroker::new(),
            transfers: BTreeMap::new(),
            last_working: BTreeMap::new(),
            generations: BTreeMap::new(),
        }
    }

    pub fn broker(&self) -> &DriverBroker {
        &self.broker
    }

    pub fn active_owner(&self, addr: PciAddress) -> Option<(&str, DriverFamily)> {
        self.broker.get(addr).map(|b| (b.driver.as_str(), b.family))
    }

    pub fn pending_transfer(&self, addr: PciAddress) -> Option<&PendingTransfer> {
        self.transfers.get(&addr)
    }

    pub fn last_working(&self, addr: PciAddress) -> Option<&RecoverableDriverRecord> {
        self.last_working.get(&addr)
    }

    pub fn generation(&self, addr: PciAddress) -> u64 {
        self.generations.get(&addr).copied().unwrap_or(0)
    }

    /// Bind an initial exclusive owner; refuses double ownership across Native/Windows/Linux.
    pub fn bind_exclusive(
        &mut self,
        addr: PciAddress,
        driver: &str,
        family: DriverFamily,
        bars: &[PciBarRange],
        irq_vector: Option<u8>,
        iommu: IommuPolicy,
    ) -> Result<u64, TransferError> {
        if self.broker.get(addr).is_some() || self.transfers.contains_key(&addr) {
            return Err(TransferError::DoubleOwnershipDenied);
        }
        self.broker
            .bind_device(addr, driver, family, bars, irq_vector, iommu)
            .map_err(|e| match e {
                BrokerError::AlreadyBound => TransferError::DoubleOwnershipDenied,
                BrokerError::BarConflict => TransferError::BarConflict,
                _ => TransferError::InvalidBar,
            })?;
        let gen = self.generations.entry(addr).or_insert(0);
        *gen = gen.saturating_add(1);
        let cur_gen = *gen;
        self.last_working.insert(
            addr,
            RecoverableDriverRecord {
                driver: String::from(driver),
                family,
                bars: bars.to_vec(),
                irq_vector,
                iommu,
            },
        );
        Ok(cur_gen)
    }

    /// Begin a resource handoff from the current owner to a target Native/Windows/Linux driver.
    /// Immediately quiesces (disables) the current owner so no concurrent access can occur.
    pub fn begin_transfer(
        &mut self,
        addr: PciAddress,
        to_driver: &str,
        to_family: DriverFamily,
        new_bars: &[PciBarRange],
        new_irq: Option<u8>,
        new_iommu: IommuPolicy,
    ) -> Result<u64, TransferError> {
        if self.transfers.contains_key(&addr) {
            return Err(TransferError::TransferAlreadyActive);
        }
        let (from_driver, from_family) = {
            let cur = self.broker.get(addr).ok_or(TransferError::NotBound)?;
            (cur.driver.clone(), cur.family)
        };
        // Validate target BARs against each other and against all OTHER bound devices.
        for (i, bar) in new_bars.iter().enumerate() {
            if !bar.is_valid() {
                return Err(TransferError::InvalidBar);
            }
            for other in &new_bars[i + 1..] {
                if bar.overlaps(other) {
                    return Err(TransferError::BarConflict);
                }
            }
            for existing in self.broker.list() {
                if existing.addr != addr && existing.bars.iter().any(|b| bar.overlaps(b)) {
                    return Err(TransferError::BarConflict);
                }
            }
        }
        let _ = self.broker.set_enabled(addr, false);
        let cur_gen = self.generation(addr);
        self.transfers.insert(
            addr,
            PendingTransfer {
                addr,
                from_driver,
                from_family,
                to_driver: String::from(to_driver),
                to_family,
                new_bars: new_bars.to_vec(),
                new_irq,
                new_iommu,
                phase: TransferPhase::QuiescingOldOwner,
                generation: cur_gen,
            },
        );
        Ok(cur_gen)
    }

    /// Record that the previous driver has cleanly shut down and drained I/O/DMA/IRQs.
    pub fn complete_shutdown(&mut self, addr: PciAddress) -> Result<(), TransferError> {
        let tx = self.transfers.get_mut(&addr).ok_or(TransferError::NoActiveTransfer)?;
        if tx.phase != TransferPhase::QuiescingOldOwner {
            return Err(TransferError::ShutdownRequired);
        }
        tx.phase = TransferPhase::OldOwnerShutDown;
        Ok(())
    }

    /// Record that hardware reset completed after old-owner shutdown.
    pub fn complete_reset(&mut self, addr: PciAddress) -> Result<(), TransferError> {
        let tx = self.transfers.get_mut(&addr).ok_or(TransferError::NoActiveTransfer)?;
        if tx.phase != TransferPhase::OldOwnerShutDown {
            return Err(TransferError::ShutdownRequired);
        }
        tx.phase = TransferPhase::HardwareResetComplete;
        Ok(())
    }

    /// Commit resource transfer to the new owner only after both shutdown and reset succeeded.
    /// Keeps the prior working driver in `last_working` until `confirm_working` is called.
    pub fn commit_transfer(&mut self, addr: PciAddress) -> Result<u64, TransferError> {
        let phase = self
            .transfers
            .get(&addr)
            .ok_or(TransferError::NoActiveTransfer)?
            .phase;
        match phase {
            TransferPhase::QuiescingOldOwner => return Err(TransferError::ShutdownRequired),
            TransferPhase::OldOwnerShutDown => return Err(TransferError::ResetRequired),
            TransferPhase::HardwareResetComplete => {}
        }
        let tx = self.transfers.remove(&addr).ok_or(TransferError::NoActiveTransfer)?;
        let _ = self.broker.unbind_device(addr);
        self.broker
            .bind_device(addr, &tx.to_driver, tx.to_family, &tx.new_bars, tx.new_irq, tx.new_iommu)
            .map_err(|e| match e {
                BrokerError::BarConflict => TransferError::BarConflict,
                BrokerError::AlreadyBound => TransferError::DoubleOwnershipDenied,
                _ => TransferError::InvalidBar,
            })?;
        let gen = self.generations.entry(addr).or_insert(0);
        *gen = gen.saturating_add(1);
        Ok(*gen)
    }

    /// Promote the currently bound owner to `last_working` after it passes post-transfer health checks.
    pub fn confirm_working(&mut self, addr: PciAddress) -> Result<(), TransferError> {
        let cur = self.broker.get(addr).ok_or(TransferError::NotBound)?;
        self.last_working.insert(
            addr,
            RecoverableDriverRecord {
                driver: cur.driver.clone(),
                family: cur.family,
                bars: cur.bars.clone(),
                irq_vector: cur.irq_vector,
                iommu: cur.iommu,
            },
        );
        Ok(())
    }

    /// Abort an in-flight transfer and restore the previous active owner cleanly.
    pub fn abort_transfer(&mut self, addr: PciAddress) -> Result<(), TransferError> {
        let _tx = self.transfers.remove(&addr).ok_or(TransferError::NoActiveTransfer)?;
        let _ = self.broker.set_enabled(addr, true);
        Ok(())
    }

    /// Handle surprise unplug (including mid-transfer): cancel transfer, release active ownership,
    /// bump generation, and retain `last_working` for safe recovery upon replug.
    pub fn handle_unplug(&mut self, addr: PciAddress) -> u64 {
        self.transfers.remove(&addr);
        let _ = self.broker.unbind_device(addr);
        let gen = self.generations.entry(addr).or_insert(0);
        *gen = gen.saturating_add(1);
        *gen
    }

    /// Recover the last known-good driver binding (e.g. after unplug-during-transfer or failed new bind).
    pub fn recover_last_working(&mut self, addr: PciAddress) -> Result<(String, DriverFamily), TransferError> {
        self.transfers.remove(&addr);
        let _ = self.broker.unbind_device(addr);
        let rec = self
            .last_working
            .get(&addr)
            .ok_or(TransferError::NoRecoverableDriver)?
            .clone();
        self.broker
            .bind_device(addr, &rec.driver, rec.family, &rec.bars, rec.irq_vector, rec.iommu)
            .map_err(|e| match e {
                BrokerError::BarConflict => TransferError::BarConflict,
                BrokerError::AlreadyBound => TransferError::DoubleOwnershipDenied,
                _ => TransferError::InvalidBar,
            })?;
        let gen = self.generations.entry(addr).or_insert(0);
        *gen = gen.saturating_add(1);
        Ok((rec.driver, rec.family))
    }
}

#[cfg(test)]
mod hk_17_05_tests {
    use super::*;

    #[test]
    fn prevents_double_ownership_requires_shutdown_reset_and_recovers_on_unplug() {
        let mut arb = CrossFamilyArbiter::new();
        let nic = PciAddress { bus: 0, device: 7, function: 0 };
        let bar = [PciBarRange { bar_index: 0, base: 0xfe40_0000, size: 0x1_0000 }];

        // Initial native owner binds exclusively.
        arb.bind_exclusive(
            nic,
            "hk_r8169",
            DriverFamily::Native,
            &bar,
            Some(42),
            IommuPolicy::HardwareIsolated { domain_id: 7 },
        )
        .unwrap();
        assert_eq!(arb.active_owner(nic), Some(("hk_r8169", DriverFamily::Native)));

        // Competing Windows and Linux binds are rejected (no double ownership).
        assert_eq!(
            arb.bind_exclusive(nic, "wdm_rt640x64", DriverFamily::WindowsCompat, &bar, Some(42), IommuPolicy::RestrictedFallback),
            Err(TransferError::DoubleOwnershipDenied)
        );
        assert_eq!(
            arb.bind_exclusive(nic, "linux_r8169", DriverFamily::LinuxCompat, &bar, Some(42), IommuPolicy::RestrictedFallback),
            Err(TransferError::DoubleOwnershipDenied)
        );

        // Begin transfer from Native -> LinuxCompat; commit fails before shutdown & reset.
        arb.begin_transfer(nic, "linux_r8169", DriverFamily::LinuxCompat, &bar, Some(42), IommuPolicy::RestrictedFallback)
            .unwrap();
        assert!(!arb.broker().get(nic).unwrap().enabled);
        assert_eq!(arb.commit_transfer(nic), Err(TransferError::ShutdownRequired));
        assert_eq!(arb.complete_reset(nic), Err(TransferError::ShutdownRequired));

        // Conflicting second transfer while one is active is rejected.
        assert_eq!(
            arb.begin_transfer(nic, "wdm_rt640x64", DriverFamily::WindowsCompat, &bar, Some(42), IommuPolicy::RestrictedFallback),
            Err(TransferError::TransferAlreadyActive)
        );

        // Complete shutdown, then verify commit still requires reset.
        arb.complete_shutdown(nic).unwrap();
        assert_eq!(arb.commit_transfer(nic), Err(TransferError::ResetRequired));

        // Complete hardware reset, then commit succeeds with single owner.
        arb.complete_reset(nic).unwrap();
        arb.commit_transfer(nic).unwrap();
        assert_eq!(arb.active_owner(nic), Some(("linux_r8169", DriverFamily::LinuxCompat)));
        // Before confirm_working, last_working is still the prior native driver.
        assert_eq!(arb.last_working(nic).unwrap().driver, "hk_r8169");
        arb.confirm_working(nic).unwrap();
        assert_eq!(arb.last_working(nic).unwrap().driver, "linux_r8169");

        // Now begin transfer LinuxCompat -> WindowsCompat and simulate surprise unplug mid-transfer!
        arb.begin_transfer(nic, "wdm_rt640x64", DriverFamily::WindowsCompat, &bar, Some(42), IommuPolicy::RestrictedFallback)
            .unwrap();
        arb.complete_shutdown(nic).unwrap();
        let gen_after_unplug = arb.handle_unplug(nic);
        assert!(gen_after_unplug > 0);
        assert_eq!(arb.active_owner(nic), None);
        assert!(arb.pending_transfer(nic).is_none());

        // Replug & recover restores the last working driver cleanly with one owner.
        let (rec_drv, rec_fam) = arb.recover_last_working(nic).unwrap();
        assert_eq!(rec_drv, "linux_r8169");
        assert_eq!(rec_fam, DriverFamily::LinuxCompat);
        assert_eq!(arb.active_owner(nic), Some(("linux_r8169", DriverFamily::LinuxCompat)));
    }
}

// ============================================================================
// External Linux (.ko) & Windows (.sys) Driver Binary Verification & Metadata
// ============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Elf64KoInfo {
    pub sections: u16,
    pub total_bytes: usize,
    pub modinfo: Vec<(String, String)>,
    pub has_init: bool,
    pub has_exit: bool,
    pub undefined_symbols: Vec<String>,
    pub reloc_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeSysInfo {
    pub image_base: u64,
    pub entry_rva: u32,
    pub size_of_image: u32,
    pub subsystem: u16,
    pub imports: Vec<(String, String)>,
    pub reloc_count: usize,
}

pub fn is_supported_linux_kpi_symbol(name: &str) -> bool {
    matches!(
        name,
        "printk"
            | "_printk"
            | "kmalloc"
            | "__kmalloc"
            | "kfree"
            | "kzalloc"
            | "pci_register_driver"
            | "__pci_register_driver"
            | "pci_unregister_driver"
            | "dma_alloc_coherent"
            | "dma_free_coherent"
            | "request_irq"
            | "free_irq"
            | "ioremap"
            | "iounmap"
            | "msleep"
            | "udelay"
            | "hkos_kpi_log"
            | "hkos_kpi_register_pci"
            | "hkos_kpi_probe_ok"
    )
}

pub fn is_supported_wdm_import(dll: &str, name: &str) -> bool {
    let dll_ok = matches!(dll, "ntoskrnl.exe" | "hal.dll" | "wdfldr.sys");
    dll_ok
        && matches!(
            name,
            "DbgPrint"
                | "IoCreateDevice"
                | "IoDeleteDevice"
                | "IofCompleteRequest"
                | "ExAllocatePool"
                | "ExAllocatePool2"
                | "ExAllocatePoolWithTag"
                | "ExFreePool"
                | "ExFreePoolWithTag"
                | "MmMapIoSpace"
                | "MmUnmapIoSpace"
                | "KeStallExecutionProcessor"
                | "RtlInitUnicodeString"
                | "WdfVersionBind"
                | "WdfVersionUnbind"
                | "KeInitializeSpinLock"
        )
}

pub fn driver_category_from_hw_key(hw_key: &str) -> &'static str {
    let mut parts = hw_key.split(':');
    let bus = parts.next().unwrap_or("");
    let _v = parts.next();
    let _d = parts.next();
    let cls = parts.next().unwrap_or("");
    if cls.len() < 4 {
        return "Other";
    }
    let class = &cls[..2];
    let sub = &cls[2..4];
    match (bus, class, sub) {
        ("pci", "01", _) | ("usb", "08", _) => "Storage",
        ("pci", "02", _) | ("usb", "02", _) | ("usb", "e0", _) => "Network",
        ("pci", "03", _) => "Display/GPU",
        ("pci", "04", "01") | ("pci", "04", "03") | ("usb", "01", _) => "Audio",
        ("pci", "0c", "03") | ("usb", "03", _) | ("usb", "09", _) | ("usb", "00", _) => "USB/HID",
        ("pci", "0c", "05") | ("pci", "05", _) | ("pci", "06", _) | ("pci", "08", _) | ("pci", "0b", _) => {
            "System/RNG/SMBus"
        }
        _ => "Other",
    }
}

pub fn parse_pci_instance_id(instance_id: &str) -> Option<PciAddress> {
    let rest = instance_id.strip_prefix("PCI\\SEG")?;
    let (_, bdf_part) = rest.split_once('\\')?;
    let bdf = bdf_part.split('#').next()?;
    let (bus_s, df) = bdf.split_once(':')?;
    let (dev_s, func_s) = df.split_once('.')?;
    Some(PciAddress {
        bus: u8::from_str_radix(bus_s, 16).ok()?,
        device: u8::from_str_radix(dev_s, 16).ok()?,
        function: u8::from_str_radix(func_s, 16).ok()?,
    })
}

fn read_u16_le(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(off..off.checked_add(2)?)?.try_into().ok()?))
}
fn read_u32_le(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(off..off.checked_add(4)?)?.try_into().ok()?))
}
fn read_u64_le(b: &[u8], off: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(off..off.checked_add(8)?)?.try_into().ok()?))
}
fn read_cstr_slice(b: &[u8], off: usize) -> Option<&str> {
    let tail = b.get(off..)?;
    let end = tail.iter().position(|&c| c == 0)?;
    core::str::from_utf8(&tail[..end]).ok()
}

/// Validate and inspect an ELF64 x86-64 Linux `.ko` relocatable module:
/// - `ET_REL`, `EM_X86_64`, bounded section headers
/// - `.modinfo` section with `license=`
/// - `.symtab` with `init_module` and only supported Linux KPI undefined symbols
/// - `.rela.*` relocation types in `{R_X86_64_64, R_X86_64_PC32, R_X86_64_PLT32, R_X86_64_32, R_X86_64_32S}`
pub fn parse_elf64_ko(bytes: &[u8]) -> Result<Elf64KoInfo, KmodError> {
    let summary = validate_elf64_module(bytes)?;
    let e_shoff = read_u64_le(bytes, 40).ok_or(KmodError::InvalidElf)? as usize;
    let e_shentsize = read_u16_le(bytes, 58).ok_or(KmodError::InvalidElf)? as usize;
    let e_shnum = read_u16_le(bytes, 60).ok_or(KmodError::InvalidElf)? as usize;
    let e_shstrndx = read_u16_le(bytes, 62).ok_or(KmodError::InvalidElf)? as usize;
    if e_shstrndx >= e_shnum {
        return Err(KmodError::InvalidElf);
    }

    let sec_hdr = |idx: usize| -> Option<&[u8]> {
        let off = e_shoff.checked_add(idx.checked_mul(e_shentsize)?)?;
        bytes.get(off..off.checked_add(64)?)
    };
    let sec_data = |sh: &[u8]| -> Option<&[u8]> {
        let stype = read_u32_le(sh, 4)?;
        if stype == 8 {
            return Some(&[]);
        }
        let off = read_u64_le(sh, 24)? as usize;
        let len = read_u64_le(sh, 32)? as usize;
        bytes.get(off..off.checked_add(len)?)
    };

    let shstrtab = sec_data(sec_hdr(e_shstrndx).ok_or(KmodError::InvalidElf)?).ok_or(KmodError::InvalidElf)?;
    let mut modinfo = Vec::new();
    let mut has_modinfo = false;
    let mut symtab_idx = None;
    let mut reloc_count = 0usize;

    for i in 0..e_shnum {
        let sh = sec_hdr(i).ok_or(KmodError::InvalidElf)?;
        let sh_name_off = read_u32_le(sh, 0).ok_or(KmodError::InvalidElf)? as usize;
        let sh_type = read_u32_le(sh, 4).ok_or(KmodError::InvalidElf)?;
        let name = read_cstr_slice(shstrtab, sh_name_off).unwrap_or("");
        if sh_type != 8 && sec_data(sh).is_none() {
            return Err(KmodError::InvalidElf);
        }
        if name == ".modinfo" && sh_type == 1 {
            has_modinfo = true;
            let data = sec_data(sh).ok_or(KmodError::BadModinfo)?;
            for raw in data.split(|&b| b == 0) {
                if raw.is_empty() {
                    continue;
                }
                let s = core::str::from_utf8(raw).map_err(|_| KmodError::BadModinfo)?;
                if let Some((k, v)) = s.split_once('=') {
                    modinfo.push((String::from(k), String::from(v)));
                }
            }
        } else if sh_type == 2 {
            symtab_idx = Some(i);
        } else if sh_type == 4 {
            let data = sec_data(sh).ok_or(KmodError::InvalidElf)?;
            if data.len() % 24 != 0 {
                return Err(KmodError::InvalidElf);
            }
            for rela in data.chunks_exact(24) {
                let r_info = read_u64_le(rela, 8).ok_or(KmodError::InvalidElf)?;
                let r_type = (r_info & 0xFFFF_FFFF) as u32;
                if !matches!(r_type, 1 | 2 | 4 | 9 | 10 | 11 | 41 | 42) {
                    return Err(KmodError::UnsupportedReloc);
                }
                reloc_count = reloc_count.saturating_add(1);
            }
        }
    }

    if !has_modinfo || !modinfo.iter().any(|(k, v)| k == "license" && !v.is_empty()) {
        return Err(KmodError::BadModinfo);
    }

    let mut has_init = false;
    let mut has_exit = false;
    let mut undefined_symbols = Vec::new();
    if let Some(st_idx) = symtab_idx {
        let sh = sec_hdr(st_idx).ok_or(KmodError::InvalidElf)?;
        let str_idx = read_u32_le(sh, 40).ok_or(KmodError::InvalidElf)? as usize;
        let strtab = sec_data(sec_hdr(str_idx).ok_or(KmodError::InvalidElf)?).ok_or(KmodError::InvalidElf)?;
        let syms = sec_data(sh).ok_or(KmodError::InvalidElf)?;
        if syms.len() % 24 != 0 {
            return Err(KmodError::InvalidElf);
        }
        for (idx, sym) in syms.chunks_exact(24).enumerate() {
            if idx == 0 {
                continue;
            }
            let st_name = read_u32_le(sym, 0).ok_or(KmodError::InvalidElf)? as usize;
            let st_info = sym[4];
            let st_shndx = read_u16_le(sym, 6).ok_or(KmodError::InvalidElf)?;
            let sym_type = st_info & 0x0F;
            let sym_name = read_cstr_slice(strtab, st_name).unwrap_or("");
            if sym_name.is_empty() || sym_type == 3 {
                continue;
            }
            if st_shndx == 0 {
                if !is_supported_linux_kpi_symbol(sym_name) {
                    return Err(KmodError::UnknownSymbol);
                }
                if !undefined_symbols.iter().any(|s| s == sym_name) {
                    undefined_symbols.push(String::from(sym_name));
                }
            } else if sym_name == "init_module" {
                has_init = true;
            } else if sym_name == "cleanup_module" {
                has_exit = true;
            }
        }
    }

    if !has_init {
        return Err(KmodError::InvalidElf);
    }

    Ok(Elf64KoInfo {
        sections: summary.sections,
        total_bytes: summary.total_bytes,
        modinfo,
        has_init,
        has_exit,
        undefined_symbols,
        reloc_count,
    })
}

/// Validate a PE32+ x86-64 native Windows `.sys` driver and check all imports against
/// the supported WDM/KMDF kernel symbol table.
pub fn parse_pe32plus_sys(bytes: &[u8]) -> Result<PeSysInfo, KmodError> {
    let img = crate::pe::parse(bytes).map_err(|_| KmodError::InvalidPe)?;
    if img.subsystem != 1 || img.entry_rva == 0 {
        return Err(KmodError::InvalidPe);
    }
    let mut imports = Vec::new();
    for imp in &img.imports {
        let crate::pe::Symbol::Name(ref sym) = imp.symbol else {
            return Err(KmodError::UnknownSymbol);
        };
        if !is_supported_wdm_import(&imp.dll, sym) {
            return Err(KmodError::UnknownSymbol);
        }
        imports.push((imp.dll.clone(), sym.clone()));
    }
    Ok(PeSysInfo {
        image_base: img.image_base,
        entry_rva: img.entry_rva,
        size_of_image: img.size_of_image,
        subsystem: img.subsystem,
        imports,
        reloc_count: img.relocs.len(),
    })
}

#[cfg(test)]
mod ext_driver_tests {
    use super::*;

    fn build_minimal_ko(ext_sym: &str, with_license: bool) -> Vec<u8> {
        let shstr = b"\0.text\0.modinfo\0.symtab\0.strtab\0.shstrtab\0";
        let modinfo: &[u8] = if with_license { b"license=GPL\0" } else { b"author=test\0" };
        let mut strtab = Vec::new();
        strtab.push(0);
        let init_off = strtab.len() as u32;
        strtab.extend_from_slice(b"init_module\0");
        let ext_off = strtab.len() as u32;
        strtab.extend_from_slice(ext_sym.as_bytes());
        strtab.push(0);

        let mut symtab = Vec::new();
        symtab.extend_from_slice(&[0u8; 24]); // STN_UNDEF
        // init_module in section 1 (.text), global func
        let mut s1 = [0u8; 24];
        s1[0..4].copy_from_slice(&init_off.to_le_bytes());
        s1[4] = (1 << 4) | 2; // STB_GLOBAL | STT_FUNC
        s1[6..8].copy_from_slice(&1u16.to_le_bytes());
        symtab.extend_from_slice(&s1);
        // external symbol (SHN_UNDEF = 0)
        let mut s2 = [0u8; 24];
        s2[0..4].copy_from_slice(&ext_off.to_le_bytes());
        s2[4] = 1 << 4;
        symtab.extend_from_slice(&s2);

        let text = [0x31u8, 0xc0, 0xc3]; // xor eax, eax; ret
        let text_off = 64usize;
        let mod_off = text_off + text.len();
        let sym_off = mod_off + modinfo.len();
        let str_off = sym_off + symtab.len();
        let shstr_off = str_off + strtab.len();
        let shoff = shstr_off + shstr.len();

        let mut out = alloc::vec![0u8; shoff + 6 * 64];
        out[0..4].copy_from_slice(b"\x7fELF");
        out[4] = 2; out[5] = 1; out[6] = 1;
        out[16..18].copy_from_slice(&1u16.to_le_bytes());
        out[18..20].copy_from_slice(&0x3Eu16.to_le_bytes());
        out[40..48].copy_from_slice(&(shoff as u64).to_le_bytes());
        out[58..60].copy_from_slice(&64u16.to_le_bytes());
        out[60..62].copy_from_slice(&6u16.to_le_bytes());
        out[62..64].copy_from_slice(&5u16.to_le_bytes());

        out[text_off..text_off + text.len()].copy_from_slice(&text);
        out[mod_off..mod_off + modinfo.len()].copy_from_slice(modinfo);
        out[sym_off..sym_off + symtab.len()].copy_from_slice(&symtab);
        out[str_off..str_off + strtab.len()].copy_from_slice(&strtab);
        out[shstr_off..shstr_off + shstr.len()].copy_from_slice(shstr);

        let mut write_sh = |idx: usize, name: u32, stype: u32, flags: u64, off: usize, size: usize, link: u32| {
            let b = &mut out[shoff + idx * 64..shoff + (idx + 1) * 64];
            b[0..4].copy_from_slice(&name.to_le_bytes());
            b[4..8].copy_from_slice(&stype.to_le_bytes());
            b[8..16].copy_from_slice(&flags.to_le_bytes());
            b[24..32].copy_from_slice(&(off as u64).to_le_bytes());
            b[32..40].copy_from_slice(&(size as u64).to_le_bytes());
            b[40..44].copy_from_slice(&link.to_le_bytes());
        };
        write_sh(1, 1, 1, 6, text_off, text.len(), 0);
        write_sh(2, 7, 1, 2, mod_off, modinfo.len(), 0);
        write_sh(3, 16, 2, 0, sym_off, symtab.len(), 4);
        write_sh(4, 24, 3, 0, str_off, strtab.len(), 0);
        write_sh(5, 32, 3, 0, shstr_off, shstr.len(), 0);
        out
    }

    #[test]
    fn parses_valid_ko_and_rejects_unknown_symbols_or_missing_license() {
        let ok_ko = build_minimal_ko("printk", true);
        let info = parse_elf64_ko(&ok_ko).unwrap();
        assert!(info.has_init);
        assert_eq!(info.undefined_symbols, alloc::vec!["printk"]);
        assert_eq!(info.modinfo, alloc::vec![(String::from("license"), String::from("GPL"))]);

        let bad_sym = build_minimal_ko("evil_unknown_kernel_fn", true);
        assert_eq!(parse_elf64_ko(&bad_sym), Err(KmodError::UnknownSymbol));

        let no_lic = build_minimal_ko("printk", false);
        assert_eq!(parse_elf64_ko(&no_lic), Err(KmodError::BadModinfo));
    }

    #[test]
    fn parses_native_pe_sys_and_categories() {
        assert_eq!(driver_category_from_hw_key("pci:10ec:8168:0200"), "Network");
        assert_eq!(driver_category_from_hw_key("pci:8086:2668:0403"), "Audio");
        assert_eq!(driver_category_from_hw_key("pci:8086:2922:0106"), "Storage");
        assert_eq!(driver_category_from_hw_key("usb:046d:c077:0301"), "USB/HID");
        assert_eq!(driver_category_from_hw_key("pci:10de:1234:0300"), "Display/GPU");
        assert_eq!(driver_category_from_hw_key("pci:8086:2930:0c05"), "System/RNG/SMBus");
        assert_eq!(
            parse_pci_instance_id("PCI\\SEG0000\\00:1F.3#VID_8086&PID_2930&REV_02"),
            Some(PciAddress { bus: 0, device: 0x1f, function: 3 })
        );
    }
}
