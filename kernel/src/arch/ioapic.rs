// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! I/O APIC redirection programming.
use crate::mm::paging::map_mmio_checked;
use crate::sync::SpinLock;
use hkos_kernel::madt::Madt;

struct IoApic { base: u64, gsi_base: u32, count: u32 }
static IOAPICS: SpinLock<[Option<IoApic>; 8]> = SpinLock::new([const { None }; 8]);
static MADT: SpinLock<Option<Madt>> = SpinLock::new(None);

unsafe fn rd(base: u64, reg: u32) -> u32 { core::ptr::write_volatile(base as *mut u32, reg); core::ptr::read_volatile((base + 0x10) as *const u32) }
unsafe fn wr(base: u64, reg: u32, v: u32) { core::ptr::write_volatile(base as *mut u32, reg); core::ptr::write_volatile((base + 0x10) as *mut u32, v) }

pub fn init(madt: &Madt) -> Result<usize, &'static str> {
    let mut list: [Option<IoApic>; 8] = [const { None }; 8];
    let mut n = 0;
    for (i, io) in madt.ioapics().iter().enumerate().take(8) {
        let base = map_mmio_checked(io.address as u64, 4096).map_err(|_| "invalid IOAPIC MMIO")?;
        if crate::mm::paging::translate(crate::mm::paging::kernel_root(), base) != Some(io.address as u64) {
            return Err("IOAPIC mapping aliases another frame");
        }
        let count = hkos_kernel::madt::ioapic_pins(unsafe { rd(base, 1) }, io.gsi_base)
            .ok_or("invalid IOAPIC version or pin range")?;
        if list[..i].iter().flatten().any(|prev|
            hkos_kernel::madt::routes_overlap(io.gsi_base, count, prev.gsi_base, prev.count)) {
            return Err("overlapping IOAPIC routes");
        }
        list[i] = Some(IoApic { base, gsi_base: io.gsi_base, count });
        n += 1;
    }
    for io in list.iter().flatten() {
        for pin in 0..io.count {
            unsafe {
                wr(io.base, 0x10 + pin * 2, 1 << 16);
                wr(io.base, 0x11 + pin * 2, 0);
            }
        }
    }
    *IOAPICS.lock() = list;
    *MADT.lock() = Some(*madt);
    Ok(n)
}

/// Program a reserved GSI while masked. Only the driver registry may call this.
pub(crate) fn program_masked(gsi: u32, apic_id: u32, active_low: bool, level: bool) -> bool {
    if gsi >= 32 || apic_id > 255 { return false; }
    let list = IOAPICS.lock();
    let mut matches = list.iter().flatten().filter_map(|io| {
        gsi.checked_sub(io.gsi_base).filter(|pin| *pin < io.count).map(|pin| (io, pin))
    });
    let Some((io, pin)) = matches.next() else { return false; };
    if matches.next().is_some() { return false; }
    let reg = 0x10 + pin * 2;
    let low = (super::idt::VEC_IRQ_BASE + gsi as u8) as u32
        | ((active_low as u32) << 13) | ((level as u32) << 15) | (1 << 16);
    unsafe {
        wr(io.base, reg, rd(io.base, reg) | (1 << 16));
        wr(io.base, reg + 1, apic_id << 24);
        wr(io.base, reg, low);
    }
    true
}
/// Resolve ISA overrides without programming hardware.
pub(crate) fn resolve_isa(irq: u8) -> Option<(u32, bool, bool)> {
    MADT.lock().as_ref().map(|m| m.isa_irq(irq))
}

/// Check discovered coverage without touching hardware registers.
pub fn covers_gsi(gsi: u32) -> bool {
    IOAPICS.lock().iter().flatten().any(|io| gsi.checked_sub(io.gsi_base).is_some_and(|pin| pin < io.count))
}

/// Change only the mask bit of an existing redirection entry. Caller owns the route.
pub fn set_mask(gsi: u32, masked: bool) -> bool {
    let list = IOAPICS.lock();
    for io in list.iter().flatten() {
        if let Some(pin) = gsi.checked_sub(io.gsi_base).filter(|p| *p < io.count) {
            let reg = 0x10 + pin * 2;
            unsafe { let old = rd(io.base, reg); wr(io.base, reg, if masked { old | (1 << 16) } else { old & !(1 << 16) }); }
            return true;
        }
    }
    false
}
