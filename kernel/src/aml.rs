// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! ACPI Machine Language: runs the firmware's DSDT/SSDT code with the open-source `aml`
//! crate (rust-osdev, MIT/Apache-2.0). Used for PCI interrupt routing (_PRT), _PIC mode
//! selection and the S5 (soft-off) sleep type.
use crate::arch::cpu::{inb, inl, inw, outb, outl, outw};
use crate::drivers::pci;
use crate::sync::SpinLock;
use alloc::{boxed::Box, vec::Vec};
use aml::{pci_routing::{Pin, PciRoutingTable}, AmlContext, AmlName, AmlValue, value::Args, DebugVerbosity};

struct Kernel;
// AML SystemMemory can describe either device registers or firmware RAM.
// Never fall back to an arbitrary direct-map pointer on a failed mapping.
fn mem(addr: usize, len: usize, write: bool) -> Option<usize> {
    use crate::mm::{frame, paging, phys_to_virt};
    use hkos_boot_abi::memory_type as mt;
    let pa = addr as u64;
    let end = pa.checked_add(len as u64)?;
    if pa == 0 || end > (1u64 << 46) || addr % len != 0 { return None; }
    let firmware = {
        let map = frame::MAP.lock();
        map.ranges[..map.count].iter().any(|r| r.start <= pa && end <= r.end &&
            (r.kind == mt::ACPI_NVS || (!write && r.kind == mt::ACPI_RECLAIM)))
    };
    if firmware {
        // Naturally aligned accesses up to 8 bytes cannot straddle a page.
        let va = phys_to_virt(pa);
        return (paging::translate(paging::kernel_root(), va) == Some(pa)).then_some(va as usize);
    }
    paging::map_mmio_checked(pa, len as u64).ok().map(|v| v as usize)
}

fn denied(addr: usize, write: bool) {
    static REPORTED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if !REPORTED.swap(true, core::sync::atomic::Ordering::Relaxed) {
        crate::kprintln!("HKOS_AML_MEMORY_DENIED address={:#x} write={}",addr,write);
    }
}

macro_rules! memory_access {
    ($read:ident, $write:ident, $ty:ty) => {
        fn $read(&self, a: usize) -> $ty {
            match mem(a, core::mem::size_of::<$ty>(), false) {
                Some(p) => unsafe { core::ptr::read_volatile(p as *const $ty) },
                // The AML handler trait has no error channel. Return an open bus.
                None => { denied(a,false); <$ty>::MAX }
            }
        }
        fn $write(&mut self, a: usize, value: $ty) {
            if let Some(p) = mem(a, core::mem::size_of::<$ty>(), true) {
                unsafe { core::ptr::write_volatile(p as *mut $ty, value); }
            } else { denied(a,true); }
        }
    };
}

impl aml::Handler for Kernel {
    memory_access!(read_u8,write_u8,u8);
    memory_access!(read_u16,write_u16,u16);
    memory_access!(read_u32,write_u32,u32);
    memory_access!(read_u64,write_u64,u64);
    fn read_io_u8(&self, p: u16) -> u8 { unsafe { inb(p) } }
    fn read_io_u16(&self, p: u16) -> u16 { unsafe { inw(p) } }
    fn read_io_u32(&self, p: u16) -> u32 { unsafe { inl(p) } }
    fn write_io_u8(&self, p: u16, v: u8) { unsafe { outb(p, v) } }
    fn write_io_u16(&self, p: u16, v: u16) { unsafe { outw(p, v) } }
    fn write_io_u32(&self, p: u16, v: u32) { unsafe { outl(p, v) } }
    fn read_pci_u8(&self, s:u16,b:u8,d:u8,f:u8,o:u16)->u8 { if s!=0 {return u8::MAX;} pci::legacy_access(b,d,f,o,1,None).map(|v|v as u8).unwrap_or(u8::MAX) }
    fn read_pci_u16(&self, s:u16,b:u8,d:u8,f:u8,o:u16)->u16 { if s!=0 {return u16::MAX;} pci::legacy_access(b,d,f,o,2,None).map(|v|v as u16).unwrap_or(u16::MAX) }
    fn read_pci_u32(&self, s:u16,b:u8,d:u8,f:u8,o:u16)->u32 { if s!=0 {return u32::MAX;} pci::legacy_access(b,d,f,o,4,None).map(|v|v as u32).unwrap_or(u32::MAX) }
    fn write_pci_u8(&self,s:u16,b:u8,d:u8,f:u8,o:u16,v:u8) { if s==0 {let _=pci::legacy_access(b,d,f,o,1,Some(v as u32));} }
    fn write_pci_u16(&self,s:u16,b:u8,d:u8,f:u8,o:u16,v:u16) { if s==0 {let _=pci::legacy_access(b,d,f,o,2,Some(v as u32));} }
    fn write_pci_u32(&self,s:u16,b:u8,d:u8,f:u8,o:u16,v:u32) { if s==0 {let _=pci::legacy_access(b,d,f,o,4,Some(v as u32));} }
    fn handle_fatal_error(&self, t: u8, c: u32, a: u64) { crate::kprintln!("HKOS_AML_FATAL type={} code={:#x} arg={:#x}", t, c, a); }
}

/// One PCI function's legacy interrupt, resolved through _PRT.
#[derive(Clone, Copy, Debug)]
pub struct IrqRoute { pub bus: u8, pub dev: u8, pub func: u8, pub pin: u8, pub gsi: u32, pub swizzled: bool, pub bridge_local: bool, pub level: bool, pub active_low: bool }
pub static ROUTES: SpinLock<Vec<IrqRoute>> = SpinLock::new(Vec::new());
static CTX: SpinLock<Option<AmlContext>> = SpinLock::new(None);

pub fn route_for(bus: u8, dev: u8, func: u8) -> Option<IrqRoute> { ROUTES.lock().iter().find(|r| r.bus == bus && r.dev == dev && r.func == func && !r.swizzled).copied() }
pub fn route_for_any(bus: u8, dev: u8, func: u8) -> Option<IrqRoute> { ROUTES.lock().iter().find(|r| r.bus == bus && r.dev == dev && r.func == func).copied() }

static THERMAL_ZONES: SpinLock<Vec<alloc::string::String>> = SpinLock::new(Vec::new());
static BATTERIES: SpinLock<Vec<alloc::string::String>> = SpinLock::new(Vec::new());

pub fn thermal_zone_paths() -> Vec<alloc::string::String> { THERMAL_ZONES.lock().clone() }
pub fn battery_paths() -> Vec<alloc::string::String> { BATTERIES.lock().clone() }

/// Evaluate AML ThermalZone `_TMP` objects in task context. Never call from an IRQ handler.
pub fn eval_thermal_zones() -> Vec<(alloc::string::String, i32)> {
    let paths = THERMAL_ZONES.lock().clone();
    if paths.is_empty() { return Vec::new(); }
    let mut guard = CTX.lock();
    let Some(ctx) = guard.as_mut() else { return Vec::new(); };
    let mut out = Vec::new();
    for path in paths {
        let Ok(name) = AmlName::from_str(&alloc::format!("{}._TMP", path)) else { continue; };
        let Ok(val) = ctx.invoke_method(&name, Args::EMPTY) else { continue; };
        if let Ok(raw) = val.as_integer(ctx) {
            if let Some(mc) = hkos_kernel::power_thermal::decode_acpi_temp_dk(raw) {
                out.push((path, mc));
            }
        }
    }
    out
}

/// Evaluate AML `PNP0C0A` battery `_STA` and `_BST` objects in task context. Never call from an IRQ.
pub fn eval_batteries() -> Vec<(alloc::string::String, hkos_kernel::power_thermal::AcpiBatteryStatus)> {
    let paths = BATTERIES.lock().clone();
    if paths.is_empty() { return Vec::new(); }
    let mut guard = CTX.lock();
    let Some(ctx) = guard.as_mut() else { return Vec::new(); };
    let mut out = Vec::new();
    for path in paths {
        if let Ok(sta_name) = AmlName::from_str(&alloc::format!("{}._STA", path)) {
            if let Ok(sta_val) = ctx.invoke_method(&sta_name, Args::EMPTY) {
                if let Ok(sta) = sta_val.as_integer(ctx) {
                    // ACPI _STA bit 4 (0x10): battery present; bit 0 (0x01): device present.
                    if (sta & 0x11) != 0x11 { continue; }
                }
            }
        }
        let Ok(bst_name) = AmlName::from_str(&alloc::format!("{}._BST", path)) else { continue; };
        let Ok(AmlValue::Package(pkg)) = ctx.invoke_method(&bst_name, Args::EMPTY) else { continue; };
        if pkg.len() < 4 { continue; }
        let mut fields = [0u64; 4];
        let mut ok = true;
        for (i, slot) in fields.iter_mut().enumerate() {
            match pkg[i].as_integer(ctx) {
                Ok(v) => *slot = v,
                Err(_) => { ok = false; break; }
            }
        }
        if ok {
            if let Some(st) = hkos_kernel::power_thermal::decode_bst(&fields) {
                out.push((path, st));
            }
        }
    }
    out
}

/// Parse DSDT + SSDTs, run _INI/_STA, select APIC mode and resolve PCI interrupt routing.
/// Must run after PCI enumeration and before drivers need interrupts.
pub fn init() {
    let blocks = crate::acpi::definition_blocks();
    if blocks.is_empty() { crate::kprintln!("HKOS_AML none (no DSDT)"); return; }
    let mut ctx = AmlContext::new(Box::new(Kernel), DebugVerbosity::None);
    let mut parsed = 0;
    for (i, t) in blocks.iter().enumerate() {
        match ctx.parse_table(&t[36..]) { Ok(()) => parsed += 1, Err(e) => crate::kprintln!("HKOS_AML_PARSE_WARN table={} {:?}", i, e) }
    }
    if parsed == 0 { crate::kprintln!("HKOS_AML none (no table parsed)"); return; }
    if let Err(e) = ctx.initialize_objects() { crate::kprintln!("HKOS_AML_INIT_WARN {:?}", e); }
    // Tell firmware we use the I/O APIC (1); _PRT then returns GSIs instead of PIC links.
    if let Ok(n) = AmlName::from_str("\\_PIC") { let _ = ctx.invoke_method(&n, Args::from_list(alloc::vec![AmlValue::Integer(1)]).unwrap_or(Args::EMPTY)); }
    // Sleep types S3, S4, S5.
    for (name, setter) in [("\\_S3", crate::acpi::set_s3 as fn(u8)), ("\\_S4", crate::acpi::set_s4 as fn(u8)), ("\\_S5", crate::acpi::set_s5 as fn(u8))] {
        if let Ok(n) = AmlName::from_str(name) {
            if let Ok(AmlValue::Package(p)) = ctx.namespace.get_by_path(&n).cloned() {
                if let Some(v) = p.first().and_then(|v| v.as_integer(&ctx).ok()) {
                    setter(v as u8);
                    crate::kprintln!("HKOS_AML_{} slp_typ={}", &name[2..], v);
                }
            }
        }
    }
    // Enumerate firmware device scopes before evaluating methods.
    // Never use a guessed bridge name without matching its firmware _ADR.
    let mut routes = Vec::new();
    let mut names = Vec::new();
    let mut truncated = false;
    let mut thermal_paths = Vec::new();
    let mut battery_paths = Vec::new();
    let mut all_names = Vec::new();
    let traversal = ctx.namespace.traverse(|name, level| {
        if all_names.len() >= 4096 { truncated = true; return Ok(false); }
        let s = name.as_string();
        if level.typ == aml::LevelType::Device { names.push(name.clone()); }
        all_names.push((name.clone(), level.typ, s));
        Ok(true)
    });
    if traversal.is_err() || truncated { crate::kprintln!("HKOS_AML_NAMESPACE_INCOMPLETE"); *CTX.lock() = Some(ctx); return; }
    crate::kprintln!("HKOS_AML_NAMESPACE devices={}", names.len());
    for (name, typ, path) in &all_names {
        if matches!(typ, aml::LevelType::ThermalZone) && thermal_paths.len() < 8 {
            if let Ok(tmp) = AmlName::from_str(&alloc::format!("{}._TMP", path)) {
                if ctx.namespace.get_by_path(&tmp).is_ok() { thermal_paths.push(path.clone()); }
            }
        }
        if matches!(typ, aml::LevelType::Device) && battery_paths.len() < 4 {
            if let Ok(hid) = AmlName::from_str(&alloc::format!("{}._HID", path)) {
                if let Ok(AmlValue::String(s)) = ctx.invoke_method(&hid, Args::EMPTY) {
                    if s == "PNP0C0A" { battery_paths.push(path.clone()); }
                }
            }
        }
        let _ = name;
    }
    let devices = pci::DEVICES.lock().clone();
    use hkos_kernel::pci_route::{Bridge, Hop, root_hop, parent_hop};
    let bridges: Vec<Bridge> = devices.iter().filter(|d| d.class == 6 && d.subclass == 4).filter_map(|d| {
        let v = pci::read32(d.bus, d.dev, d.func, 0x18);
        if v as u8 != d.bus { return None; }
        Some(Bridge { bus: d.bus, dev: d.dev, func: d.func, secondary: (v >> 8) as u8, subordinate: (v >> 16) as u8 })
    }).collect();
    for root_name in &names {
        let root = root_name.as_string();
        let Ok(hid) = AmlName::from_str(&alloc::format!("{}._HID", root)) else { continue; };
        let Ok(value) = ctx.invoke_method(&hid, Args::EMPTY) else { continue; };
        let is_root = match value { AmlValue::String(s) => s == "PNP0A03" || s == "PNP0A08", AmlValue::Integer(v) => v == 0x030ad041 || v == 0x080ad041, _ => false };
        if !is_root { continue; }
        let mut bbn = 0u8;
        if let Ok(n) = AmlName::from_str(&alloc::format!("{}._SEG", root)) {
            match ctx.invoke_method(&n, Args::EMPTY) {
                Ok(v) if v.as_integer(&ctx).ok() == Some(0) => (),
                Err(aml::AmlError::ValueDoesNotExist(_)) => (),
                _ => { crate::kprintln!("HKOS_AML_ROOT_UNSUPPORTED {}", root); continue; }
            }
        }
        if let Ok(n) = AmlName::from_str(&alloc::format!("{}._BBN", root)) {
            match ctx.invoke_method(&n, Args::EMPTY) {
                Ok(v) => match v.as_integer(&ctx).ok().and_then(|x| u8::try_from(x).ok()) {
                    Some(b) => bbn = b,
                    None => { crate::kprintln!("HKOS_AML_ROOT_UNSUPPORTED {}", root); continue; }
                },
                Err(aml::AmlError::ValueDoesNotExist(_)) => (),
                _ => { crate::kprintln!("HKOS_AML_ROOT_UNSUPPORTED {}", root); continue; }
            }
        }
        let Ok(n) = AmlName::from_str(&alloc::format!("{}._PRT", root)) else { continue; };
        let Ok(table) = PciRoutingTable::from_prt_path(&n, &mut ctx) else { continue; };
        // Map uniquely identified bridge scopes, parent first, with a bounded depth.
        let mut scopes = alloc::vec![(bbn, root.clone())];
        for _ in 0..8 {
            let mut next = Vec::new();
            for bridge in &bridges {
                if scopes.iter().any(|(bus, _)| *bus == bridge.secondary) { continue; }
                if parent_hop(Hop { bus: bridge.secondary, dev: 0, func: 0, pin: 1 }, &bridges).is_none() { continue; }
                let Some((_, parent)) = scopes.iter().find(|(bus, _)| *bus == bridge.bus) else { continue; };
                let mut found = None;
                let mut ambiguous = false;
                for name in &names {
                    if name.parent().ok().map(|p| p.as_string()).as_deref() != Some(parent.as_str()) { continue; }
                    let path = name.as_string();
                    let Ok(adr) = AmlName::from_str(&alloc::format!("{}._ADR", path)) else { continue; };
                    let Ok(value) = ctx.invoke_method(&adr, Args::EMPTY) else { continue; };
                    if value.as_integer(&ctx).ok() != Some(((bridge.dev as u64) << 16) | bridge.func as u64) { continue; }
                    if found.is_some() { ambiguous = true; break; }
                    found = Some(path);
                }
                if !ambiguous { if let Some(path) = found { next.push((bridge.secondary, path)); } }
            }
            if next.is_empty() { break; }
            scopes.extend(next);
        }
        for d in &devices {
            let pin = (pci::read32(d.bus, d.dev, d.func, 0x3c) >> 8) as u8;
            if !(1..=4).contains(&pin) { continue; }
            let mut hop = Hop { bus: d.bus, dev: d.dev, func: d.func, pin };
            if root_hop(hop, &bridges).is_none() { continue; }
            let mut resolved = None;
            while hop.bus != bbn {
                if let Some((_, scope)) = scopes.iter().find(|(bus, _)| *bus == hop.bus) {
                    if let Ok(n) = AmlName::from_str(&alloc::format!("{}._PRT", scope)) {
                        if ctx.namespace.get_by_path(&n).is_ok() {
                            let Ok(t) = PciRoutingTable::from_prt_path(&n, &mut ctx) else { crate::kprintln!("HKOS_AML_PRT_INVALID {}", scope); break; };
                            let p = [Pin::IntA, Pin::IntB, Pin::IntC, Pin::IntD][hop.pin as usize - 1];
                            resolved = t.route(hop.dev as u16, hop.func as u16, p, &mut ctx).ok().map(|irq| (irq, true));
                            // A present local table is authoritative: do not fall back on lookup failure.
                            break;
                        }
                    }
                }
                let Some(parent) = parent_hop(hop, &bridges) else { break; };
                hop = parent;
            }
            if hop.bus == bbn {
                let p = [Pin::IntA, Pin::IntB, Pin::IntC, Pin::IntD][hop.pin as usize - 1];
                resolved = table.route(hop.dev as u16, hop.func as u16, p, &mut ctx).ok().map(|irq| (irq, false));
            }
            if let Some((irq, bridge_local)) = resolved {
                let line = pci::read32(d.bus, d.dev, d.func, 0x3c) as u8;
                if d.bus != bbn && irq.irq == 0 { continue; }
                let gsi = if irq.irq == 0 && (1..16).contains(&line) { crate::acpi::isa_irq_to_gsi(line) } else { irq.irq };
                if !crate::arch::ioapic::covers_gsi(gsi) { continue; }
                if routes.iter().any(|r: &IrqRoute| r.bus == d.bus && r.dev == d.dev && r.func == d.func) { continue; }
                let r = IrqRoute { swizzled: d.bus != bbn, bridge_local, bus: d.bus, dev: d.dev, func: d.func, pin, gsi,
                    level: matches!(irq.trigger, aml::resource::InterruptTrigger::Level), active_low: matches!(irq.polarity, aml::resource::InterruptPolarity::ActiveLow) };
                crate::kprintln!("HKOS_PCI_IRQ {:02x}:{:02x}.{} pin={} gsi={} bridge_local={}", r.bus, r.dev, r.func, pin, gsi, bridge_local);
                routes.push(r);
            }
        }
        crate::kprintln!("HKOS_AML_OK tables={} prt={} routed={} bridge_scopes={}", parsed, root, routes.len(), scopes.len()-1);
    }
    *THERMAL_ZONES.lock() = thermal_paths;
    *BATTERIES.lock() = battery_paths;
    *ROUTES.lock() = routes;
    *CTX.lock() = Some(ctx);
}
