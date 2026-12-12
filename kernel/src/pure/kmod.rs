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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrokerError {
    AlreadyBound,
    BarConflict,
    InvalidBar,
    NotBound,
    NoRollbackTarget,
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
            },
        );
        Ok(())
    }

    pub fn unbind_device(&mut self, addr: PciAddress) -> Result<DeviceBinding, BrokerError> {
        self.bindings.remove(&addr).ok_or(BrokerError::NotBound)
    }

    pub fn set_enabled(&mut self, addr: PciAddress, enabled: bool) -> Result<(), BrokerError> {
        let b = self.bindings.get_mut(&addr).ok_or(BrokerError::NotBound)?;
        b.enabled = enabled;
        Ok(())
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
}
