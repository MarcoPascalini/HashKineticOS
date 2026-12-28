// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! ACPI table discovery (RSDP -> XSDT/RSDT), MADT, FADT power control.
use crate::mm::phys_ptr;
use crate::sync::Once;
use hkos_kernel::madt::{self, Madt};
use core::sync::atomic::{AtomicU64, Ordering};

static MADT: Once<Madt> = Once::new();
static SRAT: Once<hkos_kernel::srat::Srat> = Once::new();
pub fn srat() -> Option<&'static hkos_kernel::srat::Srat> { SRAT.get() }
/// NUMA node of a CPU (0 when the firmware gives no SRAT).
pub fn node_of_apic(apic_id: u32) -> u32 { SRAT.get().and_then(|s| s.node_of_apic(apic_id)).unwrap_or(0) }
static FADT: AtomicU64 = AtomicU64::new(0);
static HPET: AtomicU64 = AtomicU64::new(0);
static MCFG_ALLOC: Once<alloc::vec::Vec<hkos_kernel::mcfg::Allocation>> = Once::new();
pub fn mcfg_allocations() -> &'static [hkos_kernel::mcfg::Allocation] { MCFG_ALLOC.get().map(|v| v.as_slice()).unwrap_or(&[]) }
static MCFG: AtomicU64 = AtomicU64::new(0);
static S3: AtomicU64 = AtomicU64::new(u64::MAX);
static S4: AtomicU64 = AtomicU64::new(u64::MAX);
static S5: AtomicU64 = AtomicU64::new(u64::MAX);
static SSDTS: crate::sync::SpinLock<alloc::vec::Vec<u64>> = crate::sync::SpinLock::new(alloc::vec::Vec::new());

pub fn madt() -> Option<&'static Madt> { MADT.get() }
pub fn nmi_lint() -> Option<u8> { MADT.get().and_then(|m| m.nmi_lint) }
pub fn hpet_address() -> u64 { HPET.load(Ordering::Relaxed) }
pub fn mcfg_address() -> u64 { MCFG.load(Ordering::Relaxed) }

// Firmware addresses are physical. Reject holes and aliases before constructing a slice.
unsafe fn bytes(phys: u64, len: usize) -> Option<&'static [u8]> {
    use crate::mm::{paging, HHDM_BASE, VMALLOC_BASE};
    let end = phys.checked_add(len as u64)?;
    if phys == 0 || end > VMALLOC_BASE - HHDM_BASE || len > 1 << 20 { return None; }
    let rsdp = crate::BOOT.get()?.acpi_rsdp_address;
    let bios = hkos_kernel::firmware_map::legacy_window(rsdp, rsdp.checked_add(20)?);
    {
        let map = crate::mm::frame::MAP.lock();
        if !hkos_kernel::firmware_map::firmware_span(phys,end,bios,
            map.ranges[..map.count].iter().map(|r| (r.start,r.end,r.kind))) { return None; }
    }
    let root = paging::kernel_root();
    if root == 0 { return None; }
    for page in ((phys & !4095)..end).step_by(4096) {
        if paging::translate(root, phys_ptr::<u8>(page) as u64) != Some(page) { return None; }
    }
    Some(core::slice::from_raw_parts(phys_ptr::<u8>(phys), len))
}
unsafe fn table(phys: u64) -> Option<&'static [u8]> {
    let h = bytes(phys, 36)?;
    let len = u32::from_le_bytes(h[4..8].try_into().ok()?) as usize;
    if !(36..=1 << 20).contains(&len) { return None; }
    let t = bytes(phys, len)?;
    if madt::checksum_ok(t) { Some(t) } else { None }
}

pub struct Summary { pub tables: usize, pub cpus: usize, pub ioapics: usize, pub revision: u8 }

// Mutate only a private copy. Repair the checksum so malformed records
// exercise the actual topology parser rather than the checksum guard.
#[cfg(debug_assertions)]
fn check_madt_rejection(table: &[u8]) {
    let mut copy = table.to_vec();
    for extra in [&[1u8, 1][..], &[2,10,0,0,2,0,0,0,2,0], &[1,12,0,0,1,0,192,254,0,0,0,0]] {
        copy.truncate(table.len());
        copy.extend_from_slice(extra);
        let len = copy.len() as u32;
        copy[4..8].copy_from_slice(&len.to_le_bytes());
        copy[9] = 0;
        copy[9] = copy.iter().fold(0u8, |sum, b| sum.wrapping_sub(*b));
        assert!(madt::checksum_ok(&copy) && madt::parse(&copy).is_none());
    }
    crate::kprintln!("HKOS_MADT_REJECTION_OK cases=3");
}

pub fn init(rsdp: u64) -> Result<Summary, &'static str> {
    if rsdp == 0 { return Err("no RSDP"); }
    let (revision, root, entry) = madt::discover_root(|n| unsafe { bytes(rsdp, n) })
        .ok_or("invalid or unmapped RSDP")?;
    let root_t = unsafe { table(root) }.ok_or("bad XSDT/RSDT")?;
    let sig: &[u8] = if entry == 8 { b"XSDT" } else { b"RSDT" };
    if (root_t.len() - 36) % entry != 0 { return Err("partial ACPI root entry"); }
    if &root_t[..4] != sig { return Err("root signature"); }
    let mut count = 0;
    for e in root_t[36..].chunks_exact(entry) {
        let addr = if entry == 8 { u64::from_le_bytes(e.try_into().unwrap()) } else { u32::from_le_bytes(e.try_into().unwrap()) as u64 };
        if addr == 0 { continue; }
        let Some(t) = (unsafe { table(addr) }) else { crate::kprintln!("HKOS_ACPI_TABLE_CHECKSUM_ERROR at {:#x}", addr); continue; };
        count += 1;
        match &t[..4] {
            b"APIC" => {
                let m = madt::parse(t).ok_or("invalid MADT")?;
                #[cfg(debug_assertions)]
                check_madt_rejection(t);
                MADT.call_once(|| m);
            }
            b"FACP" => { FADT.store(addr, Ordering::Relaxed); }
            b"HPET" => { if t.len() >= 52 { HPET.store(u64::from_le_bytes(t[44..52].try_into().unwrap()), Ordering::Relaxed); } }
            b"MCFG" => { if let Some(a) = hkos_kernel::mcfg::parse(t) { crate::kprintln!("HKOS_MCFG_VALID allocations={}", a.len()); MCFG_ALLOC.call_once(|| a); MCFG.store(addr, Ordering::Relaxed); } else { crate::kprintln!("HKOS_MCFG_INVALID"); } }
            b"SSDT" => { SSDTS.lock().push(addr); }
            b"SRAT" => { if let Some(x) = hkos_kernel::srat::parse(t) { SRAT.call_once(|| x); } }
            _ => {}
        }
    }
    parse_s5();
    let m = MADT.get().ok_or("MADT missing")?;
    Ok(Summary { tables: count, cpus: m.cpus().iter().filter(|c| c.enabled).count(), ioapics: m.ioapics().len(), revision })
}

fn fadt() -> Option<&'static [u8]> { let a = FADT.load(Ordering::Relaxed); if a == 0 { None } else { unsafe { table(a) } } }

/// Locate \_S5 in the DSDT to obtain SLP_TYPa (a well-known minimal AML scan).
/// DSDT physical address from the FADT (X_DSDT preferred).
pub fn dsdt_address() -> Option<u64> {
    let f = fadt()?; if f.len() < 44 { return None; }
    let mut d = u32::from_le_bytes(f[40..44].try_into().unwrap()) as u64;
    if f.len() >= 148 { let x = u64::from_le_bytes(f[140..148].try_into().unwrap()); if x != 0 { d = x; } }
    Some(d)
}
/// Checksummed AML definition blocks: DSDT first, then every SSDT.
pub fn definition_blocks() -> alloc::vec::Vec<&'static [u8]> {
    let mut v = alloc::vec::Vec::new();
    if let Some(t) = dsdt_address().and_then(|a| unsafe { table(a) }) { v.push(t); }
    for &a in SSDTS.lock().iter() { if let Some(t) = unsafe { table(a) } { v.push(t); } }
    v
}
/// Sleep-type values found by evaluating \_S3, \_S4, \_S5 in the AML interpreter.
pub fn set_s3(v: u8) { S3.store(v as u64, Ordering::Relaxed); }
pub fn set_s4(v: u8) { S4.store(v as u64, Ordering::Relaxed); }
pub fn set_s5(v: u8) { S5.store(v as u64, Ordering::Relaxed); }

pub fn sleep_caps() -> hkos_kernel::power_thermal::SleepCapabilities {
    let opt = |a: &AtomicU64| { let v = a.load(Ordering::Relaxed); if v == u64::MAX { None } else { Some(v as u8) } };
    hkos_kernel::power_thermal::SleepCapabilities {
        s3_slp_typ: opt(&S3),
        s4_slp_typ: opt(&S4),
        s5_slp_typ: opt(&S5),
        wakeup_vector_ready: false,
        swap_storage_ready: false,
    }
}

fn parse_s5() {
    let Some(f) = fadt() else { return; };
    if f.len() < 44 { return; }
    let mut dsdt = u32::from_le_bytes(f[40..44].try_into().unwrap()) as u64;
    if f.len() >= 148 { let x = u64::from_le_bytes(f[140..148].try_into().unwrap()); if x != 0 { dsdt = x; } }
    let Some(d) = (unsafe { table(dsdt) }) else { return; };
    for i in 36..d.len().saturating_sub(8) {
        if &d[i..i + 4] == b"_S5_" && (d[i - 1] == 0x08 || (i >= 2 && d[i - 2] == 0x08 && d[i - 1] == b'\\')) && d[i + 4] == 0x12 {
            let mut p = i + 5;
            p += ((d[p] >> 6) as usize) + 2; // PkgLength + NumElements
            let v = if d[p] == 0x0A { d[p + 1] } else { d[p] };
            S5.store(v as u64, Ordering::Relaxed);
            return;
        }
    }
}

/// Flush page cache, commit HKFS2, and flush all disks.
pub fn flush_all() -> (bool, bool, bool) {
    let pc = crate::mm::page_cache::sync().is_ok();
    let vol = !crate::fs::persist::mounted() || crate::fs::persist::sync().is_ok();
    let mut disks = true;
    for (index,d) in crate::drivers::block::DISKS.lock().iter().enumerate() {
        let mut disk = d.lock();
        if matches!(&*disk, crate::drivers::block::Disk::Removed(_)) { continue; }
        if !disk.flush() {
            crate::kprintln!("HKOS_POWER_FLUSH_FAILED disk={}",index);
            disks = false;
        }
    }
    (pc, vol, disks)
}

/// Write back cached file data, commit the HKFS2 volume and flush every disk,
/// then power off. Returns the failed step instead of powering off.
pub fn clean(op: hkos_kernel::power::Op) -> hkos_kernel::power::Step {
    use hkos_kernel::power::{decide, Decision, Op};
    let (pc, vol, disks) = flush_all();
    crate::kprintln!("HKOS_CLEAN_POWER op={:?} page_cache={} volume={} disks={}", op, pc, vol, disks);
    match decide(op, pc, vol, disks) {
        Decision::PowerOff(Op::Shutdown) => shutdown(),
        Decision::PowerOff(Op::Restart) => reboot(),
        Decision::Refuse(s) => { crate::kprintln!("HKOS_CLEAN_POWER_REFUSED {:?}", s); s }
    }
}

pub fn enter_sleep(slp_typ: u8) -> bool {
    let Some(f) = fadt() else { return false; };
    if f.len() < 68 { return false; }
    let pm1a = u32::from_le_bytes(f[64..68].try_into().unwrap()) as u16;
    if pm1a == 0 { return false; }
    unsafe { crate::arch::cpu::outw(pm1a, ((slp_typ as u16) << 10) | (1 << 13)); }
    true
}

pub fn shutdown() -> ! {
    crate::kprintln!("HKOS_SHUTDOWN");
    unsafe {
        if let Some(f) = fadt() {
            let s5 = S5.load(Ordering::Relaxed);
            if s5 != u64::MAX && f.len() >= 68 {
                let pm1a = u32::from_le_bytes(f[64..68].try_into().unwrap()) as u16;
                if pm1a != 0 { crate::arch::cpu::outw(pm1a, ((s5 as u16) << 10) | (1 << 13)); }
            }
        }
        crate::arch::cpu::outw(0x604, 0x2000); // QEMU fallback
    }
    crate::arch::cpu::halt_forever()
}

pub fn reboot() -> ! {
    crate::kprintln!("HKOS_REBOOT");
    unsafe {
        if let Some(f) = fadt() {
            if f.len() >= 129 && f[116 + 0] == 1 {
                let port = u64::from_le_bytes(f[120..128].try_into().unwrap()) as u16;
                crate::arch::cpu::outb(port, f[128]);
            }
        }
        crate::arch::cpu::outb(0xCF9, 0x06);
        for _ in 0..1000 { if crate::arch::cpu::inb(0x64) & 2 == 0 { break; } }
        crate::arch::cpu::outb(0x64, 0xFE);
    }
    crate::arch::cpu::halt_forever()
}
/// ISA IRQ -> GSI using the MADT interrupt source overrides (identity when none).
pub fn isa_irq_to_gsi(irq: u8) -> u32 { MADT.get().map(|m| m.isa_irq(irq).0).unwrap_or(irq as u32) }

/// Firmware-advertised legacy event capabilities.
pub fn fixed_event_layout() -> Option<hkos_kernel::power_thermal::FixedEventLayout> {
    hkos_kernel::power_thermal::fixed_event_layout(fadt()?)
}

pub fn gpe_layout() -> Option<hkos_kernel::power_thermal::GpeBlockLayout> {
    hkos_kernel::power_thermal::decode_gpe_layout(fadt()?)
}

static SCI_LAYOUT: crate::sync::SpinLock<Option<hkos_kernel::power_thermal::FixedEventLayout>> =
    crate::sync::SpinLock::new(None);
static SCI_ACTIVE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
static SCI_GSI: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static SCI_IRQS: AtomicU64 = AtomicU64::new(0);
static POWER_BUTTON_EVENTS: AtomicU64 = AtomicU64::new(0);
static SLEEP_BUTTON_EVENTS: AtomicU64 = AtomicU64::new(0);

fn sci_irq() {
    SCI_IRQS.fetch_add(1, Ordering::Relaxed);
    let Some(layout) = SCI_LAYOUT.try_lock().and_then(|g| *g) else { return; };
    let read_bank = |base: Option<u16>| -> (u16, u16) {
        let Some(p) = base else { return (0, 0); };
        unsafe { (crate::arch::cpu::inw(p), crate::arch::cpu::inw(p + 2)) }
    };
    let a = read_bank(layout.pm1a);
    let b = read_bank(layout.pm1b);
    let decoded = hkos_kernel::power_thermal::decode_button_banks(&layout, a, b);
    if decoded[0].acknowledge != 0 {
        if let Some(p) = layout.pm1a { unsafe { crate::arch::cpu::outw(p, decoded[0].acknowledge); } }
    }
    if decoded[1].acknowledge != 0 {
        if let Some(p) = layout.pm1b { unsafe { crate::arch::cpu::outw(p, decoded[1].acknowledge); } }
    }
    if decoded[0].power || decoded[1].power {
        POWER_BUTTON_EVENTS.fetch_add(1, Ordering::Relaxed);
        let _ = crate::workqueue::submit(crate::power_state::on_button_work, 1);
    }
    if decoded[0].sleep || decoded[1].sleep {
        SLEEP_BUTTON_EVENTS.fetch_add(1, Ordering::Relaxed);
        let _ = crate::workqueue::submit(crate::power_state::on_button_work, 2);
    }
}

/// Enable ACPI fixed-button SCI delivery on legacy ACPI hardware with IOAPIC coverage.
/// Hardware-reduced systems or absent PM1 ports stay in safe fallback without failing boot.
pub fn init_sci(bsp_apic: u32) {
    let Some(layout) = fixed_event_layout() else {
        crate::kprintln!("HKOS_SCI_UNAVAILABLE no FADT");
        return;
    };
    if layout.hardware_reduced || layout.sci == 0 || (layout.pm1a.is_none() && layout.pm1b.is_none()) {
        crate::kprintln!("HKOS_SCI_FALLBACK reduced={} sci={}", layout.hardware_reduced, layout.sci);
        return;
    }
    let gsi = if layout.sci < 16 { isa_irq_to_gsi(layout.sci as u8) } else { u32::from(layout.sci) };
    if !crate::arch::ioapic::covers_gsi(gsi) || gsi >= 32 {
        crate::kprintln!("HKOS_SCI_UNAVAILABLE gsi={} uncovered", gsi);
        return;
    }
    let mut en_mask = 0u16;
    if layout.power_button_fixed { en_mask |= 1 << 8; }
    if layout.sleep_button_fixed { en_mask |= 1 << 9; }
    *SCI_LAYOUT.lock() = Some(layout);
    for bank in [layout.pm1a, layout.pm1b].into_iter().flatten() {
        unsafe {
            // Clear stale pending fixed-button bits before enabling SCI.
            crate::arch::cpu::outw(bank, (1 << 8) | (1 << 9));
            let cur_en = crate::arch::cpu::inw(bank + 2);
            crate::arch::cpu::outw(bank + 2, cur_en | en_mask);
        }
    }
    if crate::drivers::activate_shared(gsi, bsp_apic, true, sci_irq) {
        SCI_GSI.store(gsi, Ordering::Release);
        SCI_ACTIVE.store(true, Ordering::Release);
        crate::kprintln!("HKOS_SCI_OK gsi={} power_btn={} sleep_btn={}", gsi, layout.power_button_fixed, layout.sleep_button_fixed);
    } else {
        crate::kprintln!("HKOS_SCI_UNAVAILABLE gsi={} register_failed", gsi);
    }
}

pub fn sci_stats() -> (bool, u32, u64, u64, u64) {
    (
        SCI_ACTIVE.load(Ordering::Acquire),
        SCI_GSI.load(Ordering::Acquire),
        SCI_IRQS.load(Ordering::Relaxed),
        POWER_BUTTON_EVENTS.load(Ordering::Relaxed),
        SLEEP_BUTTON_EVENTS.load(Ordering::Relaxed),
    )
}

/// SCI routing status for System Information diagnostics.
pub fn sci_route_diagnostic() -> &'static str {
    if SCI_ACTIVE.load(Ordering::Acquire) { return "active shared SCI (fixed buttons enabled)"; }
    let Some(l) = fixed_event_layout() else { return "FADT unavailable"; };
    if l.hardware_reduced { return "hardware-reduced ACPI (polled fallback)"; }
    if l.sci == 0 { return "invalid SCI"; }
    let gsi = if l.sci < 16 { isa_irq_to_gsi(l.sci as u8) } else { u32::from(l.sci) };
    if !crate::arch::ioapic::covers_gsi(gsi) { return "no discovered IOAPIC coverage"; }
    match crate::drivers::irq_handler_present(gsi) {
        None => "outside current IRQ dispatcher range",
        Some(true) => "existing IRQ handler; shared dispatch required",
        Some(false) => "candidate only; SCI registration inactive",
    }
}
