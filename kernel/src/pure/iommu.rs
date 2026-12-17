// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! ACPI DMAR table parser, Intel VT-d / AMD-Vi IOMMU DMA remapping domain &
//! IOVA page-table enforcement, and isolated `.sys`/`.ko` foreign driver sandbox
//! host contract.

#[cfg(test)]
extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

pub const PAGE_SIZE: u64 = 4096;
pub const PAGE_MASK: u64 = !(PAGE_SIZE - 1);

// ---------------------------------------------------------------------------
// 1. ACPI DMAR Table Parser
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DmarError {
    TooShort,
    BadSignature,
    LengthMismatch,
    BadChecksum,
    InvalidHostAddressWidth,
    MalformedStructure,
    InvalidDeviceScope,
    UnalignedRegisterBase,
    InvalidRmrrRange,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceScopeType {
    PciEndpoint,
    PciSubHierarchy,
    IoApic,
    MsiCapableHpet,
    AcpiNamespaceDevice,
    Unknown(u8),
}

impl DeviceScopeType {
    const fn from_raw(v: u8) -> Self {
        match v {
            1 => Self::PciEndpoint,
            2 => Self::PciSubHierarchy,
            3 => Self::IoApic,
            4 => Self::MsiCapableHpet,
            5 => Self::AcpiNamespaceDevice,
            other => Self::Unknown(other),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PciPathHop {
    pub device: u8,
    pub function: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceScope {
    pub scope_type: DeviceScopeType,
    pub enumeration_id: u8,
    pub start_bus_number: u8,
    pub path: Vec<PciPathHop>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrhdUnit {
    pub flags: u8,
    pub include_pci_all: bool,
    pub segment_number: u16,
    pub register_base_address: u64,
    pub device_scopes: Vec<DeviceScope>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RmrrRegion {
    pub segment_number: u16,
    pub base_address: u64,
    pub limit_address: u64,
    pub device_scopes: Vec<DeviceScope>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DmarTable {
    pub revision: u8,
    pub oem_id: [u8; 6],
    pub host_address_width: u8,
    pub flags: u8,
    pub intr_remap: bool,
    pub x2apic_opt_out: bool,
    pub drhds: Vec<DrhdUnit>,
    pub rmrrs: Vec<RmrrRegion>,
}

fn u16le(b: &[u8], o: usize) -> Option<u16> {
    let s = b.get(o..o + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn u32le(b: &[u8], o: usize) -> Option<u32> {
    let s = b.get(o..o + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn u64le(b: &[u8], o: usize) -> Option<u64> {
    let s = b.get(o..o + 8)?;
    Some(u64::from_le_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

pub fn acpi_checksum_ok(table: &[u8]) -> bool {
    table.iter().fold(0u8, |acc, b| acc.wrapping_add(*b)) == 0
}

fn parse_device_scopes(buf: &[u8]) -> Result<Vec<DeviceScope>, DmarError> {
    let mut scopes = Vec::new();
    let mut off = 0usize;
    while off < buf.len() {
        if buf.len() - off < 6 {
            return Err(DmarError::InvalidDeviceScope);
        }
        let raw_type = buf[off];
        let scope_len = buf[off + 1] as usize;
        if scope_len < 6 || scope_len > buf.len() - off {
            return Err(DmarError::InvalidDeviceScope);
        }
        let path_bytes = scope_len - 6;
        if path_bytes % 2 != 0 {
            return Err(DmarError::InvalidDeviceScope);
        }
        let enumeration_id = buf[off + 4];
        let start_bus_number = buf[off + 5];
        let mut path = Vec::with_capacity(path_bytes / 2);
        let mut p = off + 6;
        while p < off + scope_len {
            let dev = buf[p];
            let func = buf[p + 1];
            if dev > 31 || func > 7 {
                return Err(DmarError::InvalidDeviceScope);
            }
            path.push(PciPathHop {
                device: dev,
                function: func,
            });
            p += 2;
        }
        scopes.push(DeviceScope {
            scope_type: DeviceScopeType::from_raw(raw_type),
            enumeration_id,
            start_bus_number,
            path,
        });
        off += scope_len;
    }
    Ok(scopes)
}

/// Parse an ACPI DMAR table with full bounds checking and zero-panic guarantees.
pub fn parse_dmar(table: &[u8]) -> Result<DmarTable, DmarError> {
    if table.len() < 48 {
        return Err(DmarError::TooShort);
    }
    if &table[..4] != b"DMAR" {
        return Err(DmarError::BadSignature);
    }
    let declared_len = u32le(table, 4).ok_or(DmarError::TooShort)? as usize;
    if declared_len != table.len() {
        return Err(DmarError::LengthMismatch);
    }
    if !acpi_checksum_ok(table) {
        return Err(DmarError::BadChecksum);
    }

    let revision = table[8];
    let mut oem_id = [0u8; 6];
    oem_id.copy_from_slice(&table[10..16]);

    // DMAR specific header fields at offset 36..48:
    // 36: Host Address Width (HAW = value + 1 bits, typically 31..63 -> 32..64 bits)
    // 37: Flags (bit 0 = INTR_REMAP, bit 1 = X2APIC_OPT_OUT)
    // 38..48: Reserved
    let haw_raw = table[36];
    let host_address_width = haw_raw
        .checked_add(1)
        .ok_or(DmarError::InvalidHostAddressWidth)?;
    if host_address_width < 32 || host_address_width > 64 {
        return Err(DmarError::InvalidHostAddressWidth);
    }
    let flags = table[37];

    let mut drhds = Vec::new();
    let mut rmrrs = Vec::new();

    let mut off = 48usize;
    while off < table.len() {
        if table.len() - off < 4 {
            return Err(DmarError::MalformedStructure);
        }
        let kind = u16le(table, off).ok_or(DmarError::MalformedStructure)?;
        let len = u16le(table, off + 2).ok_or(DmarError::MalformedStructure)? as usize;
        if len < 4 || len > table.len() - off {
            return Err(DmarError::MalformedStructure);
        }
        let entry = &table[off..off + len];
        match kind {
            // DRHD (DMA Remapping Hardware Unit Definition)
            0 => {
                if len < 16 {
                    return Err(DmarError::MalformedStructure);
                }
                let drhd_flags = entry[4];
                let segment_number = u16le(entry, 6).ok_or(DmarError::MalformedStructure)?;
                let register_base_address = u64le(entry, 8).ok_or(DmarError::MalformedStructure)?;
                if register_base_address == 0 || (register_base_address & (PAGE_SIZE - 1)) != 0 {
                    return Err(DmarError::UnalignedRegisterBase);
                }
                let device_scopes = parse_device_scopes(&entry[16..])?;
                drhds.push(DrhdUnit {
                    flags: drhd_flags,
                    include_pci_all: (drhd_flags & 1) != 0,
                    segment_number,
                    register_base_address,
                    device_scopes,
                });
            }
            // RMRR (Reserved Memory Region Reporting)
            1 => {
                if len < 24 {
                    return Err(DmarError::MalformedStructure);
                }
                let segment_number = u16le(entry, 6).ok_or(DmarError::MalformedStructure)?;
                let base_address = u64le(entry, 8).ok_or(DmarError::MalformedStructure)?;
                let limit_address = u64le(entry, 16).ok_or(DmarError::MalformedStructure)?;
                if base_address > limit_address {
                    return Err(DmarError::InvalidRmrrRange);
                }
                let device_scopes = parse_device_scopes(&entry[24..])?;
                rmrrs.push(RmrrRegion {
                    segment_number,
                    base_address,
                    limit_address,
                    device_scopes,
                });
            }
            // Other ACPI DMAR remapping structures (ATSR=2, RHSA=3, ANDD=4, SATC=5, etc.)
            _ => {}
        }
        off += len;
    }

    Ok(DmarTable {
        revision,
        oem_id,
        host_address_width,
        flags,
        intr_remap: (flags & 1) != 0,
        x2apic_opt_out: (flags & 2) != 0,
        drhds,
        rmrrs,
    })
}

// ---------------------------------------------------------------------------
// 2. Intel VT-d / AMD-Vi IOMMU Domain & IOVA Page-Table Enforcement
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IommuVendor {
    IntelVtd,
    AmdVi,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PciBdf {
    pub segment: u16,
    pub bus: u8,
    pub device: u8,
    pub function: u8,
}

impl PciBdf {
    pub const fn new(segment: u16, bus: u8, device: u8, function: u8) -> Option<Self> {
        if device > 31 || function > 7 {
            return None;
        }
        Some(Self {
            segment,
            bus,
            device,
            function,
        })
    }

    /// 16-bit PCI Requester ID / Source ID (bus[15:8] | dev[7:3] | func[2:0]).
    pub const fn source_id(&self) -> u16 {
        ((self.bus as u16) << 8) | ((self.device as u16) << 3) | (self.function as u16)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DmaPermissions {
    pub read: bool,
    pub write: bool,
}

impl DmaPermissions {
    pub const NONE: Self = Self {
        read: false,
        write: false,
    };
    pub const READ_ONLY: Self = Self {
        read: true,
        write: false,
    };
    pub const WRITE_ONLY: Self = Self {
        read: false,
        write: true,
    };
    pub const READ_WRITE: Self = Self {
        read: true,
        write: true,
    };

    pub const fn allows(&self, access: DmaAccess) -> bool {
        match access {
            DmaAccess::Read => self.read,
            DmaAccess::Write => self.write,
            DmaAccess::ReadWrite => self.read && self.write,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DmaAccess {
    Read,
    Write,
    ReadWrite,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IommuError {
    InvalidDomainId,
    InvalidAddressWidth,
    InvalidSize,
    UnalignedAddress,
    AddressOverflow,
    AddressExceedsWidth,
    ProtectedKernelMemory,
    AlreadyMapped,
    NotMapped,
    PermissionDenied,
    DeviceNotAttached,
    DeviceAlreadyBound,
    DomainNotFound,
}

/// Hardware-format Second-Level / IO Page Table Entry encoding for Intel VT-d & AMD-Vi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HardwarePte {
    pub raw: u64,
    pub vendor: IommuVendor,
}

impl HardwarePte {
    const PHYS_MASK: u64 = 0x000F_FFFF_FFFF_F000;
    // Intel VT-d SL-PTE: bit 0 = R, bit 1 = W, bit 11 = SNP (snoop)
    const VTD_READ: u64 = 1 << 0;
    const VTD_WRITE: u64 = 1 << 1;
    const VTD_SNOOP: u64 = 1 << 11;

    // AMD-Vi IO-PTE (v1): bit 0 = PR (present), bit 9..11 = Next Level (0 for 4K leaf),
    // bit 61 = IR (IO Read), bit 62 = IW (IO Write), bit 59 = FC (force coherent)
    const AMD_PRESENT: u64 = 1 << 0;
    const AMD_COHERENT: u64 = 1 << 59;
    const AMD_IR: u64 = 1 << 61;
    const AMD_IW: u64 = 1 << 62;

    pub fn encode(vendor: IommuVendor, phys: u64, perms: DmaPermissions) -> Self {
        let frame = phys & Self::PHYS_MASK;
        let raw = match vendor {
            IommuVendor::IntelVtd => {
                let mut v = frame | Self::VTD_SNOOP;
                if perms.read {
                    v |= Self::VTD_READ;
                }
                if perms.write {
                    v |= Self::VTD_WRITE;
                }
                v
            }
            IommuVendor::AmdVi => {
                let mut v = frame | Self::AMD_COHERENT;
                if perms.read || perms.write {
                    v |= Self::AMD_PRESENT;
                }
                if perms.read {
                    v |= Self::AMD_IR;
                }
                if perms.write {
                    v |= Self::AMD_IW;
                }
                v
            }
        };
        Self { raw, vendor }
    }

    pub const fn phys_addr(&self) -> u64 {
        self.raw & Self::PHYS_MASK
    }

    pub const fn permissions(&self) -> DmaPermissions {
        match self.vendor {
            IommuVendor::IntelVtd => DmaPermissions {
                read: (self.raw & Self::VTD_READ) != 0,
                write: (self.raw & Self::VTD_WRITE) != 0,
            },
            IommuVendor::AmdVi => {
                let present = (self.raw & Self::AMD_PRESENT) != 0;
                DmaPermissions {
                    read: present && (self.raw & Self::AMD_IR) != 0,
                    write: present && (self.raw & Self::AMD_IW) != 0,
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhysRange {
    pub start: u64,
    pub end_exclusive: u64,
}

impl PhysRange {
    pub const fn new(start: u64, size: u64) -> Option<Self> {
        if size == 0 {
            return None;
        }
        match start.checked_add(size) {
            Some(end) => Some(Self {
                start,
                end_exclusive: end,
            }),
            None => None,
        }
    }

    pub const fn overlaps(&self, other_start: u64, other_end_exclusive: u64) -> bool {
        self.start < other_end_exclusive && other_start < self.end_exclusive
    }
}

#[derive(Clone, Debug)]
pub struct IommuDomain {
    pub domain_id: u16,
    pub vendor: IommuVendor,
    pub address_width: u8,
    pub attached_devices: Vec<PciBdf>,
    /// Page-granular IOVA -> HardwarePte map (keyed by page-aligned IOVA).
    page_table: BTreeMap<u64, HardwarePte>,
    /// Physical ranges forbidden from DMA mapping (e.g., kernel text/data/page-tables).
    protected_phys_ranges: Vec<PhysRange>,
    /// Monotonically incremented on unmap or permission downgrade to track IOTLB flushes.
    pub iotlb_generation: u64,
}

impl IommuDomain {
    pub fn new(domain_id: u16, vendor: IommuVendor, address_width: u8) -> Result<Self, IommuError> {
        if domain_id == 0 {
            return Err(IommuError::InvalidDomainId);
        }
        if address_width < 32 || address_width > 57 {
            return Err(IommuError::InvalidAddressWidth);
        }
        Ok(Self {
            domain_id,
            vendor,
            address_width,
            attached_devices: Vec::new(),
            page_table: BTreeMap::new(),
            protected_phys_ranges: Vec::new(),
            iotlb_generation: 0,
        })
    }

    pub fn add_protected_phys_range(&mut self, range: PhysRange) {
        self.protected_phys_ranges.push(range);
    }

    fn max_address_exclusive(&self) -> u64 {
        if self.address_width >= 64 {
            u64::MAX
        } else {
            1u64 << self.address_width
        }
    }

    fn validate_addr_within_width(&self, addr: u64, size: u64) -> Result<u64, IommuError> {
        let end = addr.checked_add(size).ok_or(IommuError::AddressOverflow)?;
        if self.address_width < 64 && end > self.max_address_exclusive() {
            return Err(IommuError::AddressExceedsWidth);
        }
        Ok(end)
    }

    pub fn attach_device(&mut self, bdf: PciBdf) {
        if !self.attached_devices.contains(&bdf) {
            self.attached_devices.push(bdf);
        }
    }

    pub fn detach_device(&mut self, bdf: PciBdf) -> bool {
        if let Some(idx) = self.attached_devices.iter().position(|d| *d == bdf) {
            self.attached_devices.swap_remove(idx);
            self.iotlb_generation = self.iotlb_generation.saturating_add(1);
            true
        } else {
            false
        }
    }

    /// Map `[iova, iova + size)` -> `[phys, phys + size)` with explicit permissions.
    /// Rejects unaligned addresses, zero size, empty permissions, overlaps, and protected kernel memory.
    pub fn map_range(
        &mut self,
        iova: u64,
        phys: u64,
        size: u64,
        perms: DmaPermissions,
    ) -> Result<(), IommuError> {
        if size == 0 {
            return Err(IommuError::InvalidSize);
        }
        if !perms.read && !perms.write {
            return Err(IommuError::PermissionDenied);
        }
        if (iova & (PAGE_SIZE - 1)) != 0
            || (phys & (PAGE_SIZE - 1)) != 0
            || (size & (PAGE_SIZE - 1)) != 0
        {
            return Err(IommuError::UnalignedAddress);
        }

        let _iova_end = self.validate_addr_within_width(iova, size)?;
        let phys_end = phys.checked_add(size).ok_or(IommuError::AddressOverflow)?;

        for guard in &self.protected_phys_ranges {
            if guard.overlaps(phys, phys_end) {
                return Err(IommuError::ProtectedKernelMemory);
            }
        }

        let pages = size / PAGE_SIZE;
        // Pre-check all pages for conflicts so partial mappings never occur.
        for p in 0..pages {
            let page_iova = iova + p * PAGE_SIZE;
            if self.page_table.contains_key(&page_iova) {
                return Err(IommuError::AlreadyMapped);
            }
        }

        for p in 0..pages {
            let page_iova = iova + p * PAGE_SIZE;
            let page_phys = phys + p * PAGE_SIZE;
            let pte = HardwarePte::encode(self.vendor, page_phys, perms);
            self.page_table.insert(page_iova, pte);
        }
        Ok(())
    }

    pub fn unmap_range(&mut self, iova: u64, size: u64) -> Result<(), IommuError> {
        if size == 0 {
            return Err(IommuError::InvalidSize);
        }
        if (iova & (PAGE_SIZE - 1)) != 0 || (size & (PAGE_SIZE - 1)) != 0 {
            return Err(IommuError::UnalignedAddress);
        }
        let _end = iova.checked_add(size).ok_or(IommuError::AddressOverflow)?;
        let pages = size / PAGE_SIZE;
        for p in 0..pages {
            let page_iova = iova + p * PAGE_SIZE;
            if !self.page_table.contains_key(&page_iova) {
                return Err(IommuError::NotMapped);
            }
        }
        for p in 0..pages {
            let page_iova = iova + p * PAGE_SIZE;
            self.page_table.remove(&page_iova);
        }
        self.iotlb_generation = self.iotlb_generation.saturating_add(1);
        Ok(())
    }

    /// Enforce IOMMU DMA translation for `bdf` over `[iova, iova + len)`.
    /// Returns the starting physical address of `iova` if every page in the span
    /// is mapped and permits `access`.
    pub fn translate_dma(
        &self,
        bdf: PciBdf,
        iova: u64,
        len: u64,
        access: DmaAccess,
    ) -> Result<u64, IommuError> {
        if !self.attached_devices.contains(&bdf) {
            return Err(IommuError::DeviceNotAttached);
        }
        if len == 0 {
            return Err(IommuError::InvalidSize);
        }
        let end = iova.checked_add(len).ok_or(IommuError::AddressOverflow)?;
        let first_page = iova & PAGE_MASK;
        let last_page = (end - 1) & PAGE_MASK;

        let mut first_phys = None;
        let mut cur = first_page;
        loop {
            let pte = self.page_table.get(&cur).ok_or(IommuError::NotMapped)?;
            if !pte.permissions().allows(access) {
                return Err(IommuError::PermissionDenied);
            }
            if first_phys.is_none() {
                first_phys = Some(pte.phys_addr() + (iova & (PAGE_SIZE - 1)));
            }
            if cur == last_page {
                break;
            }
            cur += PAGE_SIZE;
        }
        first_phys.ok_or(IommuError::NotMapped)
    }

    pub fn mapped_page_count(&self) -> usize {
        self.page_table.len()
    }
}

/// System-wide IOMMU manager coordinating domains, 1:1 device ownership, and protected kernel ranges.
#[derive(Clone, Debug)]
pub struct IommuManager {
    pub vendor: IommuVendor,
    pub host_address_width: u8,
    domains: BTreeMap<u16, IommuDomain>,
    device_to_domain: BTreeMap<PciBdf, u16>,
    protected_phys_ranges: Vec<PhysRange>,
}

impl IommuManager {
    pub fn new(vendor: IommuVendor, host_address_width: u8) -> Result<Self, IommuError> {
        if host_address_width < 32 || host_address_width > 57 {
            return Err(IommuError::InvalidAddressWidth);
        }
        Ok(Self {
            vendor,
            host_address_width,
            domains: BTreeMap::new(),
            device_to_domain: BTreeMap::new(),
            protected_phys_ranges: Vec::new(),
        })
    }

    pub fn protect_kernel_phys_range(&mut self, start: u64, size: u64) -> Result<(), IommuError> {
        let range = PhysRange::new(start, size).ok_or(IommuError::InvalidSize)?;
        self.protected_phys_ranges.push(range);
        for dom in self.domains.values_mut() {
            dom.add_protected_phys_range(range);
        }
        Ok(())
    }

    pub fn create_domain(&mut self, domain_id: u16) -> Result<(), IommuError> {
        if self.domains.contains_key(&domain_id) {
            return Err(IommuError::InvalidDomainId);
        }
        let mut dom = IommuDomain::new(domain_id, self.vendor, self.host_address_width)?;
        for r in &self.protected_phys_ranges {
            dom.add_protected_phys_range(*r);
        }
        self.domains.insert(domain_id, dom);
        Ok(())
    }

    pub fn attach_device(&mut self, domain_id: u16, bdf: PciBdf) -> Result<(), IommuError> {
        if self.device_to_domain.contains_key(&bdf) {
            return Err(IommuError::DeviceAlreadyBound);
        }
        let dom = self
            .domains
            .get_mut(&domain_id)
            .ok_or(IommuError::DomainNotFound)?;
        dom.attach_device(bdf);
        self.device_to_domain.insert(bdf, domain_id);
        Ok(())
    }

    pub fn detach_device(&mut self, bdf: PciBdf) -> Result<(), IommuError> {
        let dom_id = self
            .device_to_domain
            .remove(&bdf)
            .ok_or(IommuError::DeviceNotAttached)?;
        if let Some(dom) = self.domains.get_mut(&dom_id) {
            dom.detach_device(bdf);
        }
        Ok(())
    }

    pub fn domain(&self, domain_id: u16) -> Option<&IommuDomain> {
        self.domains.get(&domain_id)
    }

    pub fn domain_mut(&mut self, domain_id: u16) -> Option<&mut IommuDomain> {
        self.domains.get_mut(&domain_id)
    }

    pub fn translate_dma(
        &self,
        bdf: PciBdf,
        iova: u64,
        len: u64,
        access: DmaAccess,
    ) -> Result<u64, IommuError> {
        let dom_id = self
            .device_to_domain
            .get(&bdf)
            .ok_or(IommuError::DeviceNotAttached)?;
        let dom = self
            .domains
            .get(dom_id)
            .ok_or(IommuError::DomainNotFound)?;
        dom.translate_dma(bdf, iova, len, access)
    }
}

// ---------------------------------------------------------------------------
// 3. Isolated `.sys` / `.ko` Foreign Driver Sandbox Host Contract
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForeignDriverKind {
    WindowsSys,
    LinuxKo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MmioBar {
    pub bar_index: u8,
    pub phys_base: u64,
    pub size: u64,
    pub allow_write: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SandboxError {
    DriverAlreadyRegistered,
    DriverNotFound,
    DriverRevoked,
    InvalidBarDefinition,
    MmioBarNotAllowed,
    MmioOutOfBounds,
    MmioUnaligned,
    MmioWriteDenied,
    IrqVectorNotAllowed,
    DmaDomainMismatch,
    Iommu(IommuError),
}

impl From<IommuError> for SandboxError {
    fn from(e: IommuError) -> Self {
        Self::Iommu(e)
    }
}

#[derive(Clone, Debug)]
pub struct ForeignDriverSandbox {
    pub driver_id: u64,
    pub name: String,
    pub kind: ForeignDriverKind,
    pub device: PciBdf,
    pub domain_id: u16,
    pub mmio_bars: Vec<MmioBar>,
    pub allowed_irqs: Vec<u16>,
    pub revoked: bool,
}

impl ForeignDriverSandbox {
    pub fn check_mmio_access(
        &self,
        bar_index: u8,
        offset: u64,
        width: u8,
        is_write: bool,
    ) -> Result<u64, SandboxError> {
        if self.revoked {
            return Err(SandboxError::DriverRevoked);
        }
        if !matches!(width, 1 | 2 | 4 | 8) {
            return Err(SandboxError::MmioUnaligned);
        }
        if (offset & ((width as u64) - 1)) != 0 {
            return Err(SandboxError::MmioUnaligned);
        }
        let bar = self
            .mmio_bars
            .iter()
            .find(|b| b.bar_index == bar_index)
            .ok_or(SandboxError::MmioBarNotAllowed)?;
        if is_write && !bar.allow_write {
            return Err(SandboxError::MmioWriteDenied);
        }
        let end = offset
            .checked_add(width as u64)
            .ok_or(SandboxError::MmioOutOfBounds)?;
        if end > bar.size {
            return Err(SandboxError::MmioOutOfBounds);
        }
        bar.phys_base
            .checked_add(offset)
            .ok_or(SandboxError::MmioOutOfBounds)
    }

    pub fn check_irq_vector(&self, vector: u16) -> Result<(), SandboxError> {
        if self.revoked {
            return Err(SandboxError::DriverRevoked);
        }
        if self.allowed_irqs.contains(&vector) {
            Ok(())
        } else {
            Err(SandboxError::IrqVectorNotAllowed)
        }
    }
}

/// Host contract enforcing strict capability boundaries for `.sys` / `.ko` foreign drivers.
#[derive(Clone, Debug)]
pub struct ForeignDriverHost {
    pub iommu: IommuManager,
    sandboxes: BTreeMap<u64, ForeignDriverSandbox>,
    next_domain_id: u16,
}

impl ForeignDriverHost {
    pub fn new(iommu: IommuManager) -> Self {
        Self {
            iommu,
            sandboxes: BTreeMap::new(),
            next_domain_id: 1,
        }
    }

    /// Register a foreign driver with an isolated IOMMU domain, explicit MMIO BARs, and IRQ allowlist.
    pub fn register_driver(
        &mut self,
        driver_id: u64,
        name: String,
        kind: ForeignDriverKind,
        device: PciBdf,
        mmio_bars: Vec<MmioBar>,
        allowed_irqs: Vec<u16>,
    ) -> Result<u16, SandboxError> {
        if self.sandboxes.contains_key(&driver_id) {
            return Err(SandboxError::DriverAlreadyRegistered);
        }
        for bar in &mmio_bars {
            if bar.size == 0 || bar.phys_base.checked_add(bar.size).is_none() {
                return Err(SandboxError::InvalidBarDefinition);
            }
        }

        let domain_id = self.next_domain_id;
        self.next_domain_id = self
            .next_domain_id
            .checked_add(1)
            .ok_or(SandboxError::Iommu(IommuError::InvalidDomainId))?;

        self.iommu.create_domain(domain_id)?;
        if let Err(e) = self.iommu.attach_device(domain_id, device) {
            return Err(SandboxError::Iommu(e));
        }

        let sandbox = ForeignDriverSandbox {
            driver_id,
            name,
            kind,
            device,
            domain_id,
            mmio_bars,
            allowed_irqs,
            revoked: false,
        };
        self.sandboxes.insert(driver_id, sandbox);
        Ok(domain_id)
    }

    pub fn sandbox(&self, driver_id: u64) -> Option<&ForeignDriverSandbox> {
        self.sandboxes.get(&driver_id)
    }

    pub fn mmio_translate(
        &self,
        driver_id: u64,
        bar_index: u8,
        offset: u64,
        width: u8,
        is_write: bool,
    ) -> Result<u64, SandboxError> {
        let sb = self
            .sandboxes
            .get(&driver_id)
            .ok_or(SandboxError::DriverNotFound)?;
        sb.check_mmio_access(bar_index, offset, width, is_write)
    }

    pub fn authorize_irq(&self, driver_id: u64, vector: u16) -> Result<(), SandboxError> {
        let sb = self
            .sandboxes
            .get(&driver_id)
            .ok_or(SandboxError::DriverNotFound)?;
        sb.check_irq_vector(vector)
    }

    pub fn map_driver_dma(
        &mut self,
        driver_id: u64,
        domain_id: u16,
        iova: u64,
        phys: u64,
        size: u64,
        perms: DmaPermissions,
    ) -> Result<(), SandboxError> {
        let sb = self
            .sandboxes
            .get(&driver_id)
            .ok_or(SandboxError::DriverNotFound)?;
        if sb.revoked {
            return Err(SandboxError::DriverRevoked);
        }
        if sb.domain_id != domain_id {
            return Err(SandboxError::DmaDomainMismatch);
        }
        let dom = self
            .iommu
            .domain_mut(domain_id)
            .ok_or(SandboxError::Iommu(IommuError::DomainNotFound))?;
        dom.map_range(iova, phys, size, perms)?;
        Ok(())
    }

    pub fn translate_driver_dma(
        &self,
        driver_id: u64,
        target_device: PciBdf,
        iova: u64,
        len: u64,
        access: DmaAccess,
    ) -> Result<u64, SandboxError> {
        let sb = self
            .sandboxes
            .get(&driver_id)
            .ok_or(SandboxError::DriverNotFound)?;
        if sb.revoked {
            return Err(SandboxError::DriverRevoked);
        }
        if sb.device != target_device {
            return Err(SandboxError::DmaDomainMismatch);
        }
        Ok(self.iommu.translate_dma(target_device, iova, len, access)?)
    }

    /// Revoke and teardown a foreign driver sandbox: detaches device, clears MMIO/IRQs,
    /// and prevents all future DMA/MMIO/IRQ operations.
    pub fn revoke_driver(&mut self, driver_id: u64) -> Result<(), SandboxError> {
        let sb = self
            .sandboxes
            .get_mut(&driver_id)
            .ok_or(SandboxError::DriverNotFound)?;
        if sb.revoked {
            return Err(SandboxError::DriverRevoked);
        }
        sb.revoked = true;
        sb.mmio_bars.clear();
        sb.allowed_irqs.clear();
        let dev = sb.device;
        let _ = self.iommu.detach_device(dev);
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// 4. Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn finalize_acpi_checksum(buf: &mut [u8]) {
        let len = buf.len() as u32;
        buf[4..8].copy_from_slice(&len.to_le_bytes());
        buf[9] = 0;
        let sum = buf.iter().fold(0u8, |acc, b| acc.wrapping_add(*b));
        buf[9] = 0u8.wrapping_sub(sum);
    }

    fn build_valid_dmar() -> Vec<u8> {
        let mut t = vec![0u8; 48];
        t[0..4].copy_from_slice(b"DMAR");
        t[8] = 1; // revision
        t[10..16].copy_from_slice(b"HKOS  ");
        t[36] = 38; // HAW = 39 bits (38 + 1)
        t[37] = 0x03; // INTR_REMAP | X2APIC_OPT_OUT

        // DRHD (type 0, len 24 = 16 + 8-byte device scope)
        let mut drhd = vec![0u8; 24];
        drhd[0..2].copy_from_slice(&0u16.to_le_bytes());
        drhd[2..4].copy_from_slice(&24u16.to_le_bytes());
        drhd[4] = 1; // INCLUDE_PCI_ALL
        drhd[6..8].copy_from_slice(&0u16.to_le_bytes()); // segment 0
        drhd[8..16].copy_from_slice(&0xFED9_0000u64.to_le_bytes());
        // Device scope: PCI Endpoint, len 8, enum_id 0, bus 0, path (0x1f, 0x02)
        drhd[16] = 1;
        drhd[17] = 8;
        drhd[20] = 0;
        drhd[21] = 0;
        drhd[22] = 0x1F;
        drhd[23] = 0x02;
        t.extend_from_slice(&drhd);

        // RMRR (type 1, len 32 = 24 + 8-byte device scope)
        let mut rmrr = vec![0u8; 32];
        rmrr[0..2].copy_from_slice(&1u16.to_le_bytes());
        rmrr[2..4].copy_from_slice(&32u16.to_le_bytes());
        rmrr[6..8].copy_from_slice(&0u16.to_le_bytes());
        rmrr[8..16].copy_from_slice(&0x7F00_0000u64.to_le_bytes());
        rmrr[16..24].copy_from_slice(&0x7F00_FFFFu64.to_le_bytes());
        rmrr[24] = 1;
        rmrr[25] = 8;
        rmrr[28] = 0;
        rmrr[29] = 0;
        rmrr[30] = 0x14;
        rmrr[31] = 0x00;
        t.extend_from_slice(&rmrr);

        finalize_acpi_checksum(&mut t);
        t
    }

    #[test]
    fn dmar_parse_valid_drhd_and_rmrr() {
        let raw = build_valid_dmar();
        let dmar = parse_dmar(&raw).expect("valid DMAR must parse");
        assert_eq!(dmar.host_address_width, 39);
        assert!(dmar.intr_remap);
        assert!(dmar.x2apic_opt_out);
        assert_eq!(dmar.drhds.len(), 1);
        assert_eq!(dmar.drhds[0].register_base_address, 0xFED9_0000);
        assert!(dmar.drhds[0].include_pci_all);
        assert_eq!(dmar.drhds[0].device_scopes.len(), 1);
        assert_eq!(
            dmar.drhds[0].device_scopes[0].path,
            vec![PciPathHop {
                device: 0x1F,
                function: 2
            }]
        );
        assert_eq!(dmar.rmrrs.len(), 1);
        assert_eq!(dmar.rmrrs[0].base_address, 0x7F00_0000);
        assert_eq!(dmar.rmrrs[0].limit_address, 0x7F00_FFFF);
    }

    #[test]
    fn dmar_rejects_malformed_tables_without_panicking() {
        // Too short
        assert_eq!(parse_dmar(&[0u8; 12]), Err(DmarError::TooShort));

        // Bad signature
        let mut bad_sig = build_valid_dmar();
        bad_sig[0] = b'X';
        finalize_acpi_checksum(&mut bad_sig);
        assert_eq!(parse_dmar(&bad_sig), Err(DmarError::BadSignature));

        // Bad checksum
        let mut bad_sum = build_valid_dmar();
        bad_sum[9] ^= 0xFF;
        assert_eq!(parse_dmar(&bad_sum), Err(DmarError::BadChecksum));

        // Truncated structure length
        let mut bad_len = build_valid_dmar();
        bad_len[50..52].copy_from_slice(&999u16.to_le_bytes());
        finalize_acpi_checksum(&mut bad_len);
        assert_eq!(parse_dmar(&bad_len), Err(DmarError::MalformedStructure));

        // Unaligned DRHD register base
        let mut bad_reg = build_valid_dmar();
        bad_reg[56..64].copy_from_slice(&0xFED9_0004u64.to_le_bytes());
        finalize_acpi_checksum(&mut bad_reg);
        assert_eq!(parse_dmar(&bad_reg), Err(DmarError::UnalignedRegisterBase));

        // Invalid RMRR range (base > limit)
        let mut bad_rmrr = build_valid_dmar();
        // RMRR starts at offset 48 + 24 = 72; base at +8 = 80, limit at +16 = 88
        bad_rmrr[80..88].copy_from_slice(&0x8000_0000u64.to_le_bytes());
        bad_rmrr[88..96].copy_from_slice(&0x7000_0000u64.to_le_bytes());
        finalize_acpi_checksum(&mut bad_rmrr);
        assert_eq!(parse_dmar(&bad_rmrr), Err(DmarError::InvalidRmrrRange));
    }

    #[test]
    fn iommu_domain_enforces_mapping_permissions_and_kernel_protection() {
        for vendor in [IommuVendor::IntelVtd, IommuVendor::AmdVi] {
            let mut mgr = IommuManager::new(vendor, 39).unwrap();
            // Protect kernel physical memory [0x10_0000, 0x20_0000)
            mgr.protect_kernel_phys_range(0x10_0000, 0x10_0000).unwrap();
            mgr.create_domain(1).unwrap();
            let bdf = PciBdf::new(0, 1, 0, 0).unwrap();
            mgr.attach_device(1, bdf).unwrap();

            // Attempt to map protected kernel memory -> must be rejected
            let dom = mgr.domain_mut(1).unwrap();
            assert_eq!(
                dom.map_range(0x1000, 0x10_0000, 4096, DmaPermissions::READ_WRITE),
                Err(IommuError::ProtectedKernelMemory)
            );

            // Map 2 pages read-only at IOVA 0x2000 -> phys 0x40_0000
            dom.map_range(0x2000, 0x40_0000, 8192, DmaPermissions::READ_ONLY)
                .unwrap();

            // Read within mapped range succeeds
            assert_eq!(
                mgr.translate_dma(bdf, 0x2100, 512, DmaAccess::Read),
                Ok(0x40_0100)
            );
            // Write to read-only mapping is denied
            assert_eq!(
                mgr.translate_dma(bdf, 0x2100, 512, DmaAccess::Write),
                Err(IommuError::PermissionDenied)
            );
            // DMA crossing past mapped range into unmapped page is rejected
            assert_eq!(
                mgr.translate_dma(bdf, 0x3F00, 512, DmaAccess::Read),
                Err(IommuError::NotMapped)
            );
            // Unmapped IOVA is rejected
            assert_eq!(
                mgr.translate_dma(bdf, 0x8000, 64, DmaAccess::Read),
                Err(IommuError::NotMapped)
            );

            // Unmap and verify IOTLB generation incremented and DMA now fails
            let dom = mgr.domain_mut(1).unwrap();
            let gen_before = dom.iotlb_generation;
            dom.unmap_range(0x2000, 8192).unwrap();
            assert_eq!(dom.iotlb_generation, gen_before + 1);
            assert_eq!(
                mgr.translate_dma(bdf, 0x2000, 64, DmaAccess::Read),
                Err(IommuError::NotMapped)
            );
        }
    }

    #[test]
    fn foreign_driver_sandbox_enforces_bar_irq_and_dma_isolation() {
        let mut mgr = IommuManager::new(IommuVendor::IntelVtd, 39).unwrap();
        mgr.protect_kernel_phys_range(0x0, 0x20_0000).unwrap();
        let mut host = ForeignDriverHost::new(mgr);

        let nic_bdf = PciBdf::new(0, 2, 0, 0).unwrap();
        let gpu_bdf = PciBdf::new(0, 3, 0, 0).unwrap();

        let nic_dom = host
            .register_driver(
                100,
                String::from("e1000e.ko"),
                ForeignDriverKind::LinuxKo,
                nic_bdf,
                vec![MmioBar {
                    bar_index: 0,
                    phys_base: 0xFE00_0000,
                    size: 0x2_0000,
                    allow_write: true,
                }],
                vec![48, 49],
            )
            .unwrap();

        let gpu_dom = host
            .register_driver(
                200,
                String::from("nv_display.sys"),
                ForeignDriverKind::WindowsSys,
                gpu_bdf,
                vec![MmioBar {
                    bar_index: 1,
                    phys_base: 0xFD00_0000,
                    size: 0x1000,
                    allow_write: false,
                }],
                vec![50],
            )
            .unwrap();

        assert_ne!(nic_dom, gpu_dom);

        // MMIO bounds & write-protection checks
        assert_eq!(
            host.mmio_translate(100, 0, 0x100, 4, true),
            Ok(0xFE00_0100)
        );
        assert_eq!(
            host.mmio_translate(100, 0, 0x1_FFFE, 4, false),
            Err(SandboxError::MmioUnaligned)
        );
        assert_eq!(
            host.mmio_translate(100, 0, 0x2_0000, 4, false),
            Err(SandboxError::MmioOutOfBounds)
        );
        assert_eq!(
            host.mmio_translate(100, 2, 0, 4, false),
            Err(SandboxError::MmioBarNotAllowed)
        );
        // Read-only BAR on .sys driver blocks writes
        assert_eq!(
            host.mmio_translate(200, 1, 0x10, 4, true),
            Err(SandboxError::MmioWriteDenied)
        );

        // IRQ allowlist enforcement
        assert_eq!(host.authorize_irq(100, 48), Ok(()));
        assert_eq!(
            host.authorize_irq(100, 50),
            Err(SandboxError::IrqVectorNotAllowed)
        );

        // Cross-domain DMA isolation: driver 100 cannot map into driver 200's domain
        assert_eq!(
            host.map_driver_dma(
                100,
                gpu_dom,
                0x1000,
                0x50_0000,
                4096,
                DmaPermissions::READ_WRITE
            ),
            Err(SandboxError::DmaDomainMismatch)
        );

        // Driver 100 maps its own DMA buffer and translates for its own device
        host.map_driver_dma(
            100,
            nic_dom,
            0x1_0000,
            0x50_0000,
            4096,
            DmaPermissions::READ_WRITE,
        )
        .unwrap();
        assert_eq!(
            host.translate_driver_dma(100, nic_bdf, 0x1_0040, 64, DmaAccess::Write),
            Ok(0x50_0040)
        );
        // Driver 100 cannot translate DMA for GPU device
        assert_eq!(
            host.translate_driver_dma(100, gpu_bdf, 0x1_0040, 64, DmaAccess::Read),
            Err(SandboxError::DmaDomainMismatch)
        );

        // Revoking driver 100 tears down all capabilities
        host.revoke_driver(100).unwrap();
        assert_eq!(
            host.mmio_translate(100, 0, 0x100, 4, false),
            Err(SandboxError::DriverRevoked)
        );
        assert_eq!(
            host.authorize_irq(100, 48),
            Err(SandboxError::DriverRevoked)
        );
        assert_eq!(
            host.translate_driver_dma(100, nic_bdf, 0x1_0040, 64, DmaAccess::Read),
            Err(SandboxError::DriverRevoked)
        );
    }
}
