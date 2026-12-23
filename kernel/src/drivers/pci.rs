// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! PCI configuration-space enumeration (legacy port mechanism #1).
use crate::arch::cpu::{inb, inw, inl, outb, outw, outl};
use crate::sync::SpinLock;
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug)]
pub struct Device { pub bus: u8, pub dev: u8, pub func: u8, pub vendor: u16, pub device: u16, pub class: u8, pub subclass: u8, pub prog_if: u8, pub irq_line: u8 }
pub static DEVICES: SpinLock<Vec<Device>> = SpinLock::new(Vec::new());

static CONFIG: SpinLock<()> = SpinLock::new(());

pub fn read32(bus: u8, dev: u8, func: u8, off: u8) -> u32 {
    let _guard = CONFIG.lock();
    let addr = 0x8000_0000u32 | (bus as u32) << 16 | (dev as u32) << 11 | (func as u32) << 8 | (off as u32 & 0xfc);
    unsafe { outl(0xCF8, addr); inl(0xCFC) }
}
pub fn write32(bus: u8, dev: u8, func: u8, off: u8, v: u32) {
    let _guard = CONFIG.lock();
    let addr = 0x8000_0000u32 | (bus as u32) << 16 | (dev as u32) << 11 | (func as u32) << 8 | (off as u32 & 0xfc);
    unsafe { outl(0xCF8, addr); outl(0xCFC, v); }
}

/// Explicit ECAM read path. Existing drivers keep legacy access until qualified.
/// Only validated uncached firmware apertures are accepted. Missing pages
/// may be mapped during the explicit pre-SMP boot probe only.
fn ecam_address(segment: u16, bus: u8, dev: u8, func: u8, off: u16, width:u16, write:bool) -> Option<u64> {
    let pa = crate::acpi::mcfg_allocations().iter()
        .find_map(|a| a.address_width(segment, bus, dev, func, off,width))?;
    if pa < 0x10_0000 || pa >= (1u64 << 46) { return None; }
    let page = pa & !4095;
    {
        let map = crate::mm::frame::MAP.lock();
        if map.ranges[..map.count].iter().any(|r| crate::mm::frame::is_ram(r.kind)
            && r.start < page + 4096 && page < r.end) { return None; }
    }
    let va = crate::mm::phys_to_virt(pa);
    let root = crate::mm::paging::kernel_root();
    use crate::mm::paging::{self, PCD, PWT, U};
    let entry = paging::entry(root, va)?;
    if entry & (PCD | PWT | U) != (PCD | PWT) || paging::translate(root, va)? != pa { return None; }
    if write && entry & paging::W == 0 { return None; }
    Some(va)
}

/// Native-width accesses avoid touching adjacent write-one-to-clear registers.
pub fn read_ecam32(s:u16,b:u8,d:u8,f:u8,o:u16)->Option<u32> { read_ecam(s,b,d,f,o,4) }
pub fn read_ecam(s:u16,b:u8,d:u8,f:u8,o:u16,w:u16)->Option<u32> {
    let _guard=CONFIG.lock();
    let va=ecam_address(s,b,d,f,o,w,false)?;
    Some(unsafe { match w {1=>core::ptr::read_volatile(va as *const u8) as u32,2=>core::ptr::read_volatile(va as *const u16) as u32,4=>core::ptr::read_volatile(va as *const u32),_=>return None} })
}
/// Experimental infrastructure only: no caller is authorized yet.
/// Caller must own the function and know the register's hardware semantics.
#[cfg(feature="ecam-write-test")]
pub(crate) unsafe fn write_ecam(s:u16,b:u8,d:u8,f:u8,o:u16,w:u16,v:u32)->Option<()> {
    let _guard=CONFIG.lock();
    let va=ecam_address(s,b,d,f,o,w,true)?;
    match w {1 if v<=255=>unsafe{core::ptr::write_volatile(va as *mut u8,v as u8)},2 if v<=65535=>unsafe{core::ptr::write_volatile(va as *mut u16,v as u16)},4=>unsafe{core::ptr::write_volatile(va as *mut u32,v)},_=>return None};
    Some(())
}
pub fn legacy_access(b:u8,d:u8,f:u8,o:u16,w:u16,value:Option<u32>)->Option<u32> {
    if d>=32 || f>=8 || !hkos_kernel::mcfg::valid_access(o,w,256) {return None;}
    if let Some(v)=value {if (w==1 && v>255)||(w==2 && v>65535){return None;}}
    let _guard=CONFIG.lock();
    let addr=0x80000000u32 | (b as u32)<<16 | (d as u32)<<11 | (f as u32)<<8 | (o as u32 & 0xfc);
    let port=0xcfc+(o&3);
    unsafe {outl(0xcf8,addr); match (w,value) {(1,None)=>Some(inb(port) as u32),(2,None)=>Some(inw(port) as u32),(4,None)=>Some(inl(port)),(1,Some(v))=>{outb(port,v as u8);Some(0)},(2,Some(v))=>{outw(port,v as u16);Some(0)},(4,Some(v))=>{outl(port,v);Some(0)},_=>None}}
}

/// Boot-only preparation, before AP startup and user address spaces.
/// Never replace existing mappings, including conflicting cache attributes.
fn prepare_ecam_page(segment:u16, bus:u8, dev:u8, func:u8) -> Option<bool> {
    let pa = crate::acpi::mcfg_allocations().iter()
        .find_map(|a| a.address(segment, bus, dev, func, 0))?;
    if pa < 0x10_0000 || pa >= (1u64 << 46) { return None; }
    let page = pa & !4095;
    {
        let map = crate::mm::frame::MAP.lock();
        if map.ranges[..map.count].iter().any(|r| crate::mm::frame::is_ram(r.kind)
            && r.start < page + 4096 && page < r.end) { return None; }
    }
    let _guard = CONFIG.lock();
    let va = crate::mm::phys_to_virt(page);
    let root = crate::mm::paging::kernel_root();
    use crate::mm::paging::{self, PCD, PWT, U};
    let created = paging::entry(root, va).is_none();
    if created { paging::map_mmio(page, 4096).ok()?; }
    let entry = paging::entry(root, va)?;
    if entry & (PCD | PWT | U) != (PCD | PWT) || paging::translate(root, va)? != page { return None; }
    Some(created)
}
static ECAM_MAPPED: SpinLock<usize> = SpinLock::new(0);
pub fn ecam_mapped() -> usize { *ECAM_MAPPED.lock() }

/// Compare only known segment-zero functions; never probe arbitrary MMIO
/// from the desktop or silently switch existing drivers to ECAM.
static ECAM_CHECK: SpinLock<(usize, usize, usize)> = SpinLock::new((0, 0, 0));
pub fn ecam_check() -> (usize, usize, usize) { *ECAM_CHECK.lock() }
/// Called only from the pre-SMP boot path.
pub(crate) fn check_ecam() {
    let devices = DEVICES.lock().clone();
    let (mut matched, mut mismatch, mut unavailable) = (0, 0, 0);
    let mut mapped = 0;
    for d in devices {
        match prepare_ecam_page(0, d.bus, d.dev, d.func) {
            Some(true) => mapped += 1,
            Some(false) => {},
            None => { unavailable += 1; continue; }
        }
        let expected = (d.device as u32) << 16 | d.vendor as u32;
        match read_ecam32(0, d.bus, d.dev, d.func, 0) {
            Some(v) if v == expected => matched += 1,
            Some(_) => mismatch += 1,
            None => unavailable += 1,
        }
    }
    *ECAM_MAPPED.lock() = mapped;
    crate::kprintln!("HKOS_ECAM_MAPPED pages={}", mapped);
    *ECAM_CHECK.lock() = (matched, mismatch, unavailable);
    crate::kprintln!("HKOS_ECAM_CHECK matched={} mismatch={} unavailable={}", matched, mismatch, unavailable);
}

/// Segment-qualified diagnostic inventory, isolated from legacy driver binding.
#[derive(Clone, Copy, Debug)]
pub struct SegmentDevice { pub segment:u16, pub bus:u8, pub dev:u8, pub func:u8, pub vendor:u16, pub device:u16 }
static SEGMENT_DEVICES: SpinLock<Vec<SegmentDevice>> = SpinLock::new(Vec::new());
static SEGMENT_SCAN: SpinLock<(usize,usize,bool)> = SpinLock::new((0,0,false));
pub fn segment_devices() -> Vec<SegmentDevice> { SEGMENT_DEVICES.lock().clone() }
pub fn segment_scan() -> (usize,usize,bool) { *SEGMENT_SCAN.lock() }
/// Explicit boot-only diagnostic scan. Bound mapping attempts to avoid exhausting
/// page tables on large firmware apertures. Never bind or write discovered devices.
#[cfg(feature="ecam-segment-scan")]
pub(crate) fn scan_segments() {
    let mut list=Vec::new(); let mut attempts=0; let mut unavailable=0; let mut truncated=false;
    'scan: for a in crate::acpi::mcfg_allocations() {
        if a.segment==0 { continue; }
        for bus in a.start..=a.end { for dev in 0..32u8 {
            let mut functions=1;
            for func in 0..8u8 {
                if func>=functions {break;}
                if attempts>=1024 {truncated=true;break 'scan;}
                attempts+=1;
                if prepare_ecam_page(a.segment,bus,dev,func).is_none() {unavailable+=1;continue;}
                let Some(id)=read_ecam32(a.segment,bus,dev,func,0) else {unavailable+=1;continue;};
                if id as u16==0xffff || id as u16==0 {continue;}
                list.push(SegmentDevice{segment:a.segment,bus,dev,func,vendor:id as u16,device:(id>>16) as u16});
                if func==0 {match read_ecam(a.segment,bus,dev,func,0x0e,1) {Some(h)=>if h&0x80!=0 {functions=8;},None=>unavailable+=1}}
            }
        }}
    }
    crate::kprintln!("HKOS_ECAM_SEGMENTS devices={} attempts={} unavailable={} truncated={}",list.len(),attempts,unavailable,truncated);
    *SEGMENT_DEVICES.lock()=list; *SEGMENT_SCAN.lock()=(attempts,unavailable,truncated);
}

pub fn enumerate() -> usize {
    let mut list = Vec::new();
    for bus in 0..=255u8 {
        for dev in 0..32u8 {
            let id = read32(bus, dev, 0, 0);
            if id & 0xffff == 0xffff { continue; }
            let multi = (read32(bus, dev, 0, 0x0c) >> 16) & 0x80 != 0;
            for func in 0..if multi { 8 } else { 1 } {
                let id = read32(bus, dev, func, 0);
                if id & 0xffff == 0xffff { continue; }
                let class = read32(bus, dev, func, 8);
                let irq = read32(bus, dev, func, 0x3c) as u8;
                list.push(Device { bus, dev, func, vendor: id as u16, device: (id >> 16) as u16, class: (class >> 24) as u8, subclass: (class >> 16) as u8, prog_if: (class >> 8) as u8, irq_line: irq });
            }
        }
    }
    let n = list.len(); *DEVICES.lock() = list; n
}

pub fn rescan_new() -> Vec<Device> {
    let mut added = Vec::new();
    let mut devices = DEVICES.lock();
    for bus in 0..=255u8 {
        for dev in 0..32u8 {
            let id = read32(bus, dev, 0, 0);
            if id & 0xffff == 0xffff { continue; }
            let multi = (read32(bus, dev, 0, 0x0c) >> 16) & 0x80 != 0;
            for func in 0..if multi { 8 } else { 1 } {
                let id = read32(bus, dev, func, 0);
                if id & 0xffff == 0xffff { continue; }
                if devices.iter().any(|d| d.bus == bus && d.dev == dev && d.func == func) {
                    continue;
                }
                let class = read32(bus, dev, func, 8);
                let irq = read32(bus, dev, func, 0x3c) as u8;
                let d = Device {
                    bus, dev, func,
                    vendor: id as u16,
                    device: (id >> 16) as u16,
                    class: (class >> 24) as u8,
                    subclass: (class >> 16) as u8,
                    prog_if: (class >> 8) as u8,
                    irq_line: irq,
                };
                devices.push(d);
                added.push(d);
            }
        }
    }
    added
}

pub fn interrupt_caps(d: &Device) -> hkos_kernel::msi::PciInterruptCaps {
    hkos_kernel::msi::parse_caps(|off| read32(d.bus, d.dev, d.func, off))
}

/// Read-only diagnostic for an enumerated segment-zero function. Serialize
/// the entire configuration snapshot against other legacy config accesses.
pub fn interrupt_controls(d: &Device) -> Option<hkos_kernel::msi::InterruptControls> {
    if d.dev >= 32 || d.func >= 8 { return None; }
    let _guard = CONFIG.lock();
    let base = 0x8000_0000u32 | (d.bus as u32) << 16 | (d.dev as u32) << 11 | (d.func as u32) << 8;
    hkos_kernel::msi::interrupt_controls((d.device as u32) << 16 | d.vendor as u32, |off| unsafe {
        outl(0xCF8, base | (off as u32 & 0xfc)); inl(0xCFC)
    })
}

/// Activation is intentionally unavailable until vector ownership, device quiescence,
/// and rollback are implemented. Never write configuration or enable bus mastering here.
pub fn enable_msi(_d: &Device, _vector: u8, _dest_apic_id: u32) -> bool { false }

/// MSI-X additionally requires independently verified BAR extents and MMIO ownership.
pub fn enable_msix(_d: &Device, _entry: u16, _vector: u8, _dest_apic_id: u32) -> bool { false }

pub fn class_name(c: u8, s: u8) -> &'static str {
    match (c, s) {
        (0x01, 0x01) => "IDE controller", (0x01, 0x06) => "SATA controller", (0x01, 0x08) => "NVMe controller", (0x01, _) => "storage controller",
        (0x02, _) => "network controller", (0x03, _) => "display controller", (0x04, _) => "multimedia controller",
        (0x06, 0x00) => "host bridge", (0x06, 0x01) => "ISA bridge", (0x06, 0x04) => "PCI bridge", (0x06, _) => "bridge",
        (0x0c, 0x03) => "USB controller", (0x0c, 0x05) => "SMBus", (0x0c, _) => "serial bus controller", _ => "device",
    }
}

/// Match only drivers actually present in the native source tree. Not a probe result.
pub fn candidate(d: &Device) -> &'static str {
    match (d.class,d.subclass,d.prog_if,d.vendor,d.device) {
        (1,6,1,_,_) => "AHCI",
        (1,8,2,_,_) => "NVMe",
        (12,3,0x30,_,_) => "xHCI",
        (_,_,_,0x1af4,0x1000|0x1041) => "virtio-net",
        (_,_,_,0x1af4,0x1044) => "virtio-rng modern",
        (_,_,_,0x1af4,0x1050) => "virtio-gpu",
        (_,_,_,0x1af4,0x1005) => "virtio-rng transitional",
        (_,_,_,0x1022,0x2000) => "PCnet",
        (_,_,_,0x10ec,0x8139) => "RTL8139",
        (_,_,_,0x8086,id) if E1000_IDS.contains(&id) => "e1000",
        _ => "no native match",
    }
}
const E1000_IDS: &[u16] = &[0x1000, 0x1001, 0x1004, 0x1008, 0x1009, 0x100C, 0x100D, 0x100E, 0x100F, 0x1010, 0x1011, 0x1012, 0x1013, 0x1015, 0x1016, 0x1017, 0x1018, 0x1019, 0x101A, 0x101D, 0x101E, 0x1026, 0x1027, 0x1028, 0x1075, 0x1076, 0x1077, 0x1078, 0x1079, 0x107A, 0x107B, 0x107C, 0x105E, 0x105F, 0x1060, 0x107D, 0x107E, 0x107F, 0x10B9, 0x10D3, 0x10EA, 0x153A];

/// Serialized, repeated read-only BAR descriptor snapshot. Never size BARs
/// by writing all ones, and never infer ownership or extent from these values.
pub fn bar_descriptors(d: &Device) -> Option<[hkos_kernel::msi::BarDescriptor; 6]> {
    if d.dev >= 32 || d.func >= 8 { return None; }
    let _guard = CONFIG.lock();
    let base = 0x8000_0000u32 | (d.bus as u32) << 16 | (d.dev as u32) << 11 | (d.func as u32) << 8;
    let read = |off: u8| unsafe { outl(0xCF8, base | u32::from(off)); inl(0xCFC) };
    let id = (u32::from(d.device) << 16) | u32::from(d.vendor);
    if d.vendor == 0 || d.vendor == 0xffff || read(0) != id { return None; }
    let header = (read(0x0c) >> 16) as u8;
    let count = match header & 0x7f { 0 => 6, 1 => 2, _ => return None };
    let mut raw = [0u32; 6];
    for i in 0..count { raw[i] = read(0x10 + 4*i as u8); }
    for i in 0..count { if raw[i] != read(0x10 + 4*i as u8) { return None; } }
    if read(0) != id || (read(0x0c) >> 16) as u8 != header { return None; }
    Some(hkos_kernel::msi::decode_bars(header, raw))
}

static RESOURCES: SpinLock<hkos_kernel::pci_res::ResourceRegistry> =
    SpinLock::new(hkos_kernel::pci_res::ResourceRegistry::new());
#[derive(Clone, Copy, Debug)]
pub struct BridgeWindowEntry {
    pub bus: u8,
    pub dev: u8,
    pub func: u8,
    pub secondary: u8,
    pub subordinate: u8,
    pub windows: hkos_kernel::pci_res::BridgeWindows,
}
static BRIDGE_WINDOWS: SpinLock<Vec<BridgeWindowEntry>> = SpinLock::new(Vec::new());

pub fn owner_id(d: &Device) -> Option<hkos_kernel::msi::MsiOwner> {
    hkos_kernel::msi::MsiOwner::new(0, d.bus, d.dev, d.func)
}

/// Probe trusted PCI BAR extents once during boot before drivers attach.
/// Skips display controllers (class 3) so active firmware framebuffers are never disturbed.
pub(crate) fn probe_trusted_bars() {
    let ram_ranges: Vec<(u64, u64)> = {
        let map = crate::mm::frame::MAP.lock();
        map.ranges[..map.count]
            .iter()
            .filter(|r| crate::mm::frame::is_ram(r.kind))
            .map(|r| (r.start, r.end))
            .collect()
    };
    let devices = DEVICES.lock().clone();
    let mut probed = 0usize;
    let mut bridges = Vec::new();
    for d in &devices {
        if d.dev >= 32 || d.func >= 8 { continue; }
        let Some(owner) = owner_id(d) else { continue; };
        if d.class == 3 {
            // Preserve active boot display without destructive BAR sizing.
            let _ = RESOURCES.lock().register_extents(owner, &[], &ram_ranges);
            continue;
        }
        let mut exts = Vec::new();
        let mut bridge_entry = None;
        {
            let _guard = CONFIG.lock();
            let base = 0x8000_0000u32 | (d.bus as u32) << 16 | (d.dev as u32) << 11 | (d.func as u32) << 8;
            let rd = |off: u8| unsafe { outl(0xCF8, base | u32::from(off)); inl(0xCFC) };
            let wr = |off: u8, v: u32| unsafe { outl(0xCF8, base | u32::from(off)); outl(0xCFC, v); };
            let id = (u32::from(d.device) << 16) | u32::from(d.vendor);
            if d.vendor == 0 || d.vendor == 0xFFFF || rd(0) != id { continue; }
            let header = (rd(0x0C) >> 16) as u8;
            let count = match header & 0x7F { 0 => 6usize, 1 => 2usize, _ => continue };
            if (header & 0x7F) == 1 {
                let bus_reg = rd(0x18);
                let windows = hkos_kernel::pci_res::BridgeWindows::decode(
                    rd(0x1C), rd(0x20), rd(0x24), rd(0x28), rd(0x2C),
                );
                bridge_entry = Some(BridgeWindowEntry {
                    bus: d.bus, dev: d.dev, func: d.func,
                    secondary: (bus_reg >> 8) as u8,
                    subordinate: (bus_reg >> 16) as u8,
                    windows,
                });
            }
            let orig_cmd = rd(0x04);
            let mut orig_bars = [0u32; 6];
            for i in 0..count { orig_bars[i] = rd(0x10 + 4 * i as u8); }
            wr(0x04, orig_cmd & !0x3);
            let mut i = 0;
            while i < count {
                let off = 0x10 + 4 * i as u8;
                let lo = orig_bars[i];
                let is_mem64 = (lo & 1) == 0 && ((lo >> 1) & 3) == 2 && i + 1 < count;
                if is_mem64 {
                    let hi = orig_bars[i + 1];
                    wr(off, u32::MAX);
                    wr(off + 4, u32::MAX);
                    let m_lo = rd(off);
                    let m_hi = rd(off + 4);
                    wr(off, lo);
                    wr(off + 4, hi);
                    if let Some(ext) = hkos_kernel::pci_res::decode_bar_size(i as u8, lo, Some(hi), m_lo, Some(m_hi)) {
                        exts.push(ext);
                    }
                    i += 2;
                } else {
                    wr(off, u32::MAX);
                    let m_lo = rd(off);
                    wr(off, lo);
                    if let Some(ext) = hkos_kernel::pci_res::decode_bar_size(i as u8, lo, None, m_lo, None) {
                        exts.push(ext);
                    }
                    i += 1;
                }
            }
            wr(0x04, orig_cmd);
        }
        if let Some(be) = bridge_entry { bridges.push(be); }
        let _ = RESOURCES.lock().register_extents(owner, &exts, &ram_ranges);
        probed += 1;
    }
    // Check downstream devices against upstream PCI bridge forwarding windows.
    for d in &devices {
        if d.bus == 0 || d.class == 3 { continue; }
        let Some(owner) = owner_id(d) else { continue; };
        let Some(exts) = RESOURCES.lock().extents_of(owner) else { continue; };
        for br in bridges.iter().filter(|b| d.bus >= b.secondary && d.bus <= b.subordinate) {
            for ext in exts.iter().flatten() {
                if !br.windows.contains(ext) {
                    RESOURCES.lock().mark_bridge_violation(owner, ext.bar_index);
                }
            }
        }
    }
    let bcount = bridges.len();
    *BRIDGE_WINDOWS.lock() = bridges;
    let (total, _, conflicts) = RESOURCES.lock().counts();
    crate::kprintln!("HKOS_PCI_RES_OK functions={} probed={} conflicts={} bridges={}", total, probed, conflicts, bcount);
}

pub fn claim_device(d: &Device, driver: &'static str) -> bool {
    owner_id(d).is_some_and(|o| RESOURCES.lock().claim_owner(o, driver))
}
pub fn release_device(d: &Device, driver: &'static str) -> bool {
    owner_id(d).is_some_and(|o| RESOURCES.lock().release_owner(o, driver))
}
pub fn device_owner(d: &Device) -> Option<&'static str> {
    owner_id(d).and_then(|o| RESOURCES.lock().owner_of(o))
}
pub fn is_owned_and_clean(owner: hkos_kernel::msi::MsiOwner, driver: &'static str) -> bool {
    RESOURCES.lock().is_owned_and_clean(owner, driver)
}
pub fn trusted_extents(d: &Device) -> Option<[Option<hkos_kernel::pci_res::ResourceExtent>; 6]> {
    owner_id(d).and_then(|o| RESOURCES.lock().extents_of(o))
}
pub fn resource_counts() -> (usize, usize, usize) { RESOURCES.lock().counts() }
pub fn resource_conflicts() -> Vec<hkos_kernel::pci_res::ConflictRecord> {
    RESOURCES.lock().conflicts().iter().flatten().copied().collect()
}
pub fn bridge_windows() -> Vec<BridgeWindowEntry> { BRIDGE_WINDOWS.lock().clone() }

/// Map a conflict-free memory BAR ONLY for its exclusive registered owner.
pub fn map_authorized_bar(d: &Device, driver: &'static str, bar_index: u8) -> Option<(u64, u64)> {
    let owner = owner_id(d)?;
    let (pa, len) = RESOURCES.lock().authorize_mmio(owner, driver, bar_index)?;
    let va = crate::mm::paging::map_mmio_checked(pa, len).ok()?;
    Some((va, len))
}

/// Read an MSI-X PBA word ONLY when caller exclusively owns the device, BAR extents
/// pass conflict + preflight checks, and safe MMIO mapping succeeds.
pub fn read_msix_pba_authorized(d: &Device, driver: &'static str, word: u16) -> Option<u64> {
    let owner = owner_id(d)?;
    let cap = interrupt_caps(d).msix?;
    let (_, (pba_pa, pba_len)) = RESOURCES.lock().authorize_msix_mmio(owner, driver, &cap)?;
    let offset = u64::from(word).checked_mul(8)?;
    if offset.checked_add(8)? > pba_len { return None; }
    let va = crate::mm::paging::map_mmio_checked(pba_pa, pba_len).ok()?;
    let raw = unsafe { core::ptr::read_volatile((va + offset) as *const u64) };
    hkos_kernel::msi::msix_pending_word(cap.table_size, word, raw)
}

/// Read an MSI-X table entry (`[addr_lo, addr_hi, data, vec_ctrl]`) only after ownership
/// and BAR extent authorization.
pub fn read_msix_table_entry_authorized(d: &Device, driver: &'static str, entry: u16) -> Option<[u32; 4]> {
    let owner = owner_id(d)?;
    let cap = interrupt_caps(d).msix?;
    if entry >= cap.table_size { return None; }
    let ((tbl_pa, tbl_len), _) = RESOURCES.lock().authorize_msix_mmio(owner, driver, &cap)?;
    let off = u64::from(entry) * 16;
    if off + 16 > tbl_len { return None; }
    let va = crate::mm::paging::map_mmio_checked(tbl_pa, tbl_len).ok()?;
    let mut out = [0u32; 4];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = unsafe { core::ptr::read_volatile((va + off + (i as u64) * 4) as *const u32) };
    }
    Some(out)
}

/// Mask or unmask PCI MSI/MSI-X only for the verified device owner.
pub fn set_msix_function_mask_owned(d: &Device, driver: &'static str, masked: bool) -> bool {
    let Some(owner) = owner_id(d) else { return false; };
    if !is_owned_and_clean(owner, driver) { return false; }
    let Some(cap) = interrupt_caps(d).msix else { return false; };
    let _guard = CONFIG.lock();
    let base = 0x8000_0000u32 | (d.bus as u32) << 16 | (d.dev as u32) << 11 | (d.func as u32) << 8;
    let off = u32::from(cap.offset);
    let hdr = unsafe { outl(0xCF8, base | off); inl(0xCFC) };
    if hdr as u8 != hkos_kernel::msi::CAP_MSIX { return false; }
    let next = if masked { hdr | (1 << 30) } else { hdr & !(1 << 30) };
    unsafe { outl(0xCF8, base | off); outl(0xCFC, next); }
    true
}
