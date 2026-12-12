// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Per-CPU GDT and TSS. Selector layout is fixed by SYSCALL/SYSRET rules:
//! 0x08 kernel code, 0x10 kernel data, 0x18 user data, 0x20 user code, 0x28 TSS.
use super::percpu::PerCpu;

pub const KERNEL_CS: u16 = 0x08;
pub const KERNEL_DS: u16 = 0x10;
pub const USER_DS: u16 = 0x18 | 3;
pub const USER_CS: u16 = 0x20 | 3;
pub const TSS_SEL: u16 = 0x28;
/// Ring-3 compatibility-mode code descriptor; not yet used by a loader.
pub const USER_CS32: u16 = 0x38 | 3;

pub const IST_DOUBLE_FAULT: u8 = 1;
pub const IST_NMI: u8 = 2;
pub const IST_MACHINE_CHECK: u8 = 3;
pub const IST_STACK_SIZE: usize = 16384;

#[repr(C, align(16))]
pub struct Gdt(pub [u64; 9]);

#[repr(C, packed)]
pub struct Tss { reserved0: u32, pub rsp: [u64; 3], reserved1: u64, pub ist: [u64; 7], reserved2: u64, reserved3: u16, iomap: u16 }
impl Tss {
    pub const fn new() -> Self { Self { reserved0: 0, rsp: [0; 3], reserved1: 0, ist: [0; 7], reserved2: 0, reserved3: 0, iomap: core::mem::size_of::<Tss>() as u16 } }
    pub fn set_rsp0(&mut self, v: u64) { let p = core::ptr::addr_of_mut!(self.rsp) as *mut u64; unsafe { p.write_unaligned(v); } }
    pub fn set_ist(&mut self, n: u8, v: u64) { let p = core::ptr::addr_of_mut!(self.ist) as *mut u64; unsafe { p.add(n as usize - 1).write_unaligned(v); } }
    pub fn ist(&self, n: u8) -> u64 { let p = core::ptr::addr_of!(self.ist) as *const u64; unsafe { p.add(n as usize - 1).read_unaligned() } }
}

#[repr(C, packed)] struct Pointer { limit: u16, base: u64 }

/// Build and load this CPU's GDT/TSS. `ist` holds the tops of the IST stacks.
pub unsafe fn load(cpu: &mut PerCpu, ist: [u64; 3]) {
    cpu.tss = Tss::new();
    for (i, top) in ist.iter().enumerate() { cpu.tss.set_ist(i as u8 + 1, *top); }
    let base = core::ptr::addr_of!(cpu.tss) as u64;
    let limit = (core::mem::size_of::<Tss>() - 1) as u64;
    let low = (limit & 0xffff) | ((base & 0xff_ffff) << 16) | (0x89u64 << 40) | (((limit >> 16) & 0xf) << 48) | (((base >> 24) & 0xff) << 56);
    cpu.gdt = Gdt([0, 0x00af9a000000ffff, 0x00cf92000000ffff, 0x00cff2000000ffff, 0x00affa000000ffff, low, base >> 32, 0x00cffa000000ffff, 0]);
    let ptr = Pointer { limit: (core::mem::size_of::<Gdt>() - 1) as u16, base: core::ptr::addr_of!(cpu.gdt) as u64 };
    core::arch::asm!(
        "lgdt [{p}]",
        "push 0x08", "lea {t}, [rip + 2f]", "push {t}", "retfq", "2:",
        "mov {t:e}, 0x10", "mov ds, {t:x}", "mov es, {t:x}", "mov ss, {t:x}",
        "xor {t:e}, {t:e}", "mov fs, {t:x}",
        "mov {t:e}, 0x28", "ltr {t:x}",
        p = in(reg) &ptr, t = out(reg) _,
    );
    // Loading GS would clear GS_BASE on some CPUs; leave the selector untouched.
}

/// Install the compatibility TEB descriptor on the current CPU, with interrupts disabled.
pub unsafe fn switch_fs(base: u64, compat: bool) {
    let selector: u16 = if compat {
        let b = base as u32 as u64;
        super::percpu::current_mut().gdt.0[8] = 0x0040f30000000fff | ((b & 0xffffff) << 16) | ((b >> 24) << 56);
        0x43
    } else {
        super::percpu::current_mut().gdt.0[8] = 0;
        0
    };
    core::arch::asm!("mov fs, {0:x}", in(reg) selector, options(nostack, preserves_flags));
    super::cpu::wrmsr(super::cpu::MSR_FS_BASE, base);
}
