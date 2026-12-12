// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! SYSCALL/SYSRET MSR setup and the assembly entry point. The entry builds a
//! TrapFrame identical to the interrupt path and returns through it (IRETQ),
//! so preemption and context switching work the same way for both.
use super::cpu;

core::arch::global_asm!(
    ".section .text.hkos_syscall, \"ax\"",
    ".global hkos_syscall_entry",
    "hkos_syscall_entry:",
    "    swapgs",
    "    mov qword ptr gs:[16], rsp",
    "    mov rsp, qword ptr gs:[8]",
    "    push 0x1b",
    "    push qword ptr gs:[16]",
    "    push r11",
    "    push 0x23",
    "    push rcx",
    "    push 0",
    "    push 0x80",
    "    push rax", "push rbx", "push rcx", "push rdx", "push rsi", "push rdi", "push rbp",
    "    push r8", "push r9", "push r10", "push r11", "push r12", "push r13", "push r14", "push r15",
    "    cld",
    "    mov rdi, rsp",
    "    mov rbx, rsp",
    "    and rsp, -16",
    "    call hkos_syscall_dispatch",
    "    mov rsp, rbx",
    "    jmp hkos_trap_return",
);
extern "C" { fn hkos_syscall_entry(); }

#[no_mangle]
extern "C" fn hkos_syscall_dispatch(frame: &mut super::idt::TrapFrame) {
    crate::syscall::dispatch_frame(frame);
    crate::sched::on_trap_exit(frame);
}

pub fn init_cpu() {
    let f = crate::FEATURES.get().copied().unwrap_or_default();
    if !f.syscall { return; }
    unsafe {
        cpu::wrmsr(cpu::MSR_STAR, (0x10u64 << 48) | (0x08u64 << 32));
        cpu::wrmsr(cpu::MSR_LSTAR, hkos_syscall_entry as *const () as u64);
        cpu::wrmsr(cpu::MSR_SFMASK, 0x4_7700);
        cpu::wrmsr(cpu::MSR_EFER, cpu::rdmsr(cpu::MSR_EFER) | 1);
    }
}
