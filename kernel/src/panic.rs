// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kernel panic and oops reporting: structured crash record, serial + backtrace, stop all CPUs.
use crate::arch::{apic, cpu, idt, percpu};
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicU64, Ordering};

pub static OOPS_COUNT: AtomicU64 = AtomicU64::new(0);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CrashRecord {
    pub magic: u64,
    pub cpu: u64,
    pub uptime_ms: u64,
    pub pid: u64,
    pub tid: u64,
    pub backtrace: [u64; 16],
    pub msg_len: usize,
    pub msg: [u8; 128],
}

pub const CRASH_MAGIC: u64 = 0x484B_4F53_4352_5348; // "HKOSCRSH"

static mut LAST_CRASH: CrashRecord = CrashRecord {
    magic: 0, cpu: 0, uptime_ms: 0, pid: 0, tid: 0, backtrace: [0; 16], msg_len: 0, msg: [0; 128],
};

pub fn record_oops(reason: &str) {
    let n = OOPS_COUNT.fetch_add(1, Ordering::Relaxed) + 1;
    let c = if percpu::ready() { percpu::index() } else { 0 };
    crate::kprintln!("HKOS_KERNEL_OOPS count={} cpu={} reason={}", n, c, reason);
}

pub fn last_crash() -> Option<CrashRecord> {
    let rec = unsafe { core::ptr::read_volatile(core::ptr::addr_of!(LAST_CRASH)) };
    if rec.magic == CRASH_MAGIC { Some(rec) } else { None }
}

pub fn halt_others() {
    if percpu::ONLINE.load(Ordering::Relaxed) > 1 { apic::broadcast_others(idt::VEC_HALT, 0); apic::broadcast_others(0, 0x400); }
}
pub fn show_on_screen(what: &str) { crate::ui::fb::panic_screen(what); }

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    cpu::disable_interrupts();
    crate::exceptions::PANICKING.store(true, Ordering::SeqCst);
    unsafe { crate::serial::SERIAL.force_unlock(); }
    let c = if percpu::ready() { percpu::index() } else { 0 };
    crate::rawprintln!("\nHKOS_PANIC cpu={} {}", c, info);
    let mut rbp: u64; unsafe { core::arch::asm!("mov {}, rbp", out(reg) rbp); }
    let mut bt = [0u64; 16];
    crate::serial::_print_raw(format_args!("backtrace:"));
    for slot in &mut bt {
        if rbp == 0 || rbp % 8 != 0 || crate::mm::paging::translate(cpu::cr3(), rbp).is_none() { break; }
        let ret = unsafe { *((rbp + 8) as *const u64) };
        *slot = ret;
        crate::serial::_print_raw(format_args!(" {:#x}", ret));
        rbp = unsafe { *(rbp as *const u64) };
    }
    crate::rawprintln!("");
    struct B { b: [u8; 128], n: usize }
    impl core::fmt::Write for B { fn write_str(&mut self, t: &str) -> core::fmt::Result { for &c in t.as_bytes() { if self.n < self.b.len() { self.b[self.n] = if (0x20..0x7f).contains(&c) { c } else { b'?' }; self.n += 1; } } Ok(()) } }
    let mut b = B { b: [0; 128], n: 0 }; let _ = core::fmt::write(&mut b, format_args!("panic: {}", info.message()));
    unsafe {
        let rec = &mut *core::ptr::addr_of_mut!(LAST_CRASH);
        rec.magic = CRASH_MAGIC;
        rec.cpu = c as u64;
        rec.uptime_ms = crate::time::uptime_ms();
        rec.backtrace = bt;
        rec.msg_len = b.n;
        rec.msg = b.b;
    }
    halt_others();
    let shown = core::str::from_utf8(&b.b[..b.n.min(90)]).unwrap_or("kernel panic (details on serial port)");
    show_on_screen(shown);
    cpu::halt_forever()
}
