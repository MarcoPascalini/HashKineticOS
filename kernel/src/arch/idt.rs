// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Interrupt descriptor table, common entry path and trap dispatch.
use super::gdt::{IST_DOUBLE_FAULT, IST_MACHINE_CHECK, IST_NMI, KERNEL_CS};
use core::fmt;

core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/isr.s")));
core::arch::global_asm!(
    ".section .text.hkos_isr_common, \"ax\"",
    ".global hkos_isr_common",
    "hkos_isr_common:",
    "    test qword ptr [rsp + 24], 3",
    "    jz 1f",
    "    swapgs",
    "1:",
    "    push rax", "push rbx", "push rcx", "push rdx", "push rsi", "push rdi", "push rbp",
    "    push r8", "push r9", "push r10", "push r11", "push r12", "push r13", "push r14", "push r15",
    "    cld",
    "    mov rdi, rsp",
    "    mov rbx, rsp",
    "    and rsp, -16",
    "    call hkos_trap_dispatch",
    "    mov rsp, rbx",
    ".global hkos_trap_return",
    "hkos_trap_return:",
    "    pop r15", "pop r14", "pop r13", "pop r12", "pop r11", "pop r10", "pop r9", "pop r8",
    "    pop rbp", "pop rdi", "pop rsi", "pop rdx", "pop rcx", "pop rbx", "pop rax",
    "    add rsp, 16",
    "    test qword ptr [rsp + 8], 3",
    "    jz 2f",
    "    cmp qword ptr [rsp + 8], 0x3b",
    "    jne 3f",
    "    push rax", "    mov ax, 0x1b", "    mov ds, ax", "    mov es, ax", "    pop rax",
    "3:",
    "    swapgs",
    "2:",
    "    iretq",
);

extern "C" { static hkos_isr_table: [u64; 256]; pub fn hkos_trap_return(); }

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct TrapFrame {
    pub r15: u64, pub r14: u64, pub r13: u64, pub r12: u64, pub r11: u64, pub r10: u64, pub r9: u64, pub r8: u64,
    pub rbp: u64, pub rdi: u64, pub rsi: u64, pub rdx: u64, pub rcx: u64, pub rbx: u64, pub rax: u64,
    pub vector: u64, pub error: u64, pub rip: u64, pub cs: u64, pub rflags: u64, pub rsp: u64, pub ss: u64,
}
impl TrapFrame { pub fn from_user(&self) -> bool { self.cs & 3 == 3 } }
impl fmt::Display for TrapFrame {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        writeln!(f, "vector={} error={:#x} rip={:#018x} cs={:#x} rflags={:#x} rsp={:#018x} ss={:#x}", self.vector, self.error, self.rip, self.cs, self.rflags, self.rsp, self.ss)?;
        writeln!(f, "rax={:#018x} rbx={:#018x} rcx={:#018x} rdx={:#018x}", self.rax, self.rbx, self.rcx, self.rdx)?;
        writeln!(f, "rsi={:#018x} rdi={:#018x} rbp={:#018x} r8 ={:#018x}", self.rsi, self.rdi, self.rbp, self.r8)?;
        writeln!(f, "r9 ={:#018x} r10={:#018x} r11={:#018x} r12={:#018x}", self.r9, self.r10, self.r11, self.r12)?;
        write!(f, "r13={:#018x} r14={:#018x} r15={:#018x} cr2={:#018x} cr3={:#x}", self.r13, self.r14, self.r15, super::cpu::cr2(), super::cpu::cr3())
    }
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct Entry { low: u16, selector: u16, ist: u8, flags: u8, middle: u16, high: u32, zero: u32 }
#[repr(C, align(16))] struct Idt([Entry; 256]);
static mut IDT: Idt = Idt([Entry { low: 0, selector: 0, ist: 0, flags: 0, middle: 0, high: 0, zero: 0 }; 256]);
#[repr(C, packed)] struct Pointer { limit: u16, base: u64 }

pub const VEC_TIMER: u8 = 0x30;
pub const VEC_IRQ_BASE: u8 = 0x40;
pub const VEC_MSI_BASE: u8 = 0x60;
pub const VEC_MSI_END: u8 = 0x80;
pub const VEC_SYSCALL: u8 = 0x80;
pub const VEC_MSI_HI_BASE: u8 = 0x81;
pub const VEC_MSI_HI_END: u8 = 0xE0;
pub const VEC_RESCHED: u8 = 0xF0;
pub const VEC_TLB: u8 = 0xF1;
pub const VEC_HALT: u8 = 0xF2;
pub const VEC_IRQ_DRAIN: u8 = 0xF3;
pub const VEC_APIC_ERROR: u8 = 0xFE;
pub const VEC_SPURIOUS: u8 = 0xFF;

static IRQ_COUNTS: [core::sync::atomic::AtomicU64; 256] =
    [const { core::sync::atomic::AtomicU64::new(0) }; 256];

pub fn vector_count(v: u8) -> u64 {
    IRQ_COUNTS[v as usize].load(core::sync::atomic::Ordering::Relaxed)
}

/// Fill the shared IDT (once, on the boot CPU).
pub fn init() {
    unsafe {
        let idt = &mut *core::ptr::addr_of_mut!(IDT);
        let table = &*core::ptr::addr_of!(hkos_isr_table);
        for v in 0..256 {
            let a = table[v];
            let (ist, dpl) = match v { 8 => (IST_DOUBLE_FAULT, 0), 2 => (IST_NMI, 0), 18 => (IST_MACHINE_CHECK, 0), 3 | 0x80 => (0, 3), _ => (0, 0) };
            idt.0[v] = Entry { low: a as u16, selector: KERNEL_CS, ist, flags: 0x8e | (dpl << 5), middle: (a >> 16) as u16, high: (a >> 32) as u32, zero: 0 };
        }
    }
    load();
}
/// Load the IDT on the calling CPU.
pub fn load() {
    let p = Pointer { limit: (core::mem::size_of::<Idt>() - 1) as u16, base: core::ptr::addr_of!(IDT) as u64 };
    unsafe { core::arch::asm!("lidt [{}]", in(reg) &p, options(readonly, nostack)); }
}

#[no_mangle]
extern "C" fn hkos_trap_dispatch(frame: &mut TrapFrame) {
    let v = frame.vector as u8;
    IRQ_COUNTS[v as usize].fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    match v {
        0..=31 => crate::exceptions::handle(frame),
        VEC_TIMER => { super::apic::eoi(); crate::time::on_timer(); crate::sched::on_tick(frame.from_user()); }
        0x20..=0x2f => {} // spurious legacy PIC vectors: the PIC is masked
        VEC_SYSCALL => { crate::syscall::dispatch_frame(frame); }
        VEC_RESCHED => { super::apic::eoi(); super::percpu::current().need_resched.store(true, core::sync::atomic::Ordering::Relaxed); }
        VEC_TLB => { super::cpu::flush_tlb(); super::smp::tlb_ack(); super::apic::eoi(); }
        VEC_IRQ_DRAIN => { super::apic::drain_ipi_ack(); super::apic::eoi(); }
        VEC_HALT => { super::cpu::halt_forever(); }
        VEC_APIC_ERROR => { super::apic::eoi(); }
        VEC_SPURIOUS => {}
        v if (VEC_IRQ_BASE..VEC_IRQ_BASE + 32).contains(&v) => { crate::drivers::irq((v - VEC_IRQ_BASE) as u32); super::apic::eoi(); }
        v if (VEC_MSI_BASE..VEC_MSI_END).contains(&v) || (VEC_MSI_HI_BASE..VEC_MSI_HI_END).contains(&v) => {
            crate::drivers::msi_irq(v);
            super::apic::eoi();
        }
        _ => { super::apic::eoi(); }
    }
    crate::sched::on_trap_exit(frame);
}
