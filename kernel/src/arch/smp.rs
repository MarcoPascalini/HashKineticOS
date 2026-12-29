// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Application-processor startup (INIT-SIPI-SIPI through a real-mode
//! trampoline that switches directly to long mode) and TLB shootdown.
use super::{apic, cpu, gdt, percpu};
use super::percpu::PerCpu;
use crate::mm::{phys_ptr, PAGE};
use alloc::boxed::Box;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

core::arch::global_asm!(
    ".section .text.hkos_trampoline, \"ax\"",
    ".code16",
    ".global hkos_trampoline_start",
    "hkos_trampoline_start:",
    "    cli",
    "    cld",
    "    mov ax, cs",
    "    mov ds, ax",
    "    lgdt [0x118]",
    "    mov eax, cr4",
    "    or eax, 0x20",            // PAE
    "    mov cr4, eax",
    "    mov eax, [0x120]",
    "    mov cr3, eax",
    "    mov ecx, 0xC0000080",
    "    rdmsr",
    "    or eax, [0x128]",
    "    wrmsr",
    "    mov eax, cr0",
    "    or eax, 0x80000001",      // PG | PE
    "    mov cr0, eax",
    "    .byte 0x66, 0xEA",        // ljmpl 0x08:target (patched)
    ".global tramp_jmp_target",
    "tramp_jmp_target:",
    "    .long 0",
    "    .word 0x08",
    ".code64",
    ".global tramp_long",
    "tramp_long:",
    "    mov ax, 0x10",
    "    mov ds, ax", "mov es, ax", "mov ss, ax",
    "    xor eax, eax",
    "    mov fs, ax", "mov gs, ax",
    "    mov rsp, qword ptr [rip + tramp_stack]",
    "    mov rdi, qword ptr [rip + tramp_arg]",
    "    mov rax, qword ptr [rip + tramp_entry]",
    "    xor ebp, ebp",
    "    call rax",
    "3:  hlt",
    "    jmp 3b",
    ".org 0x100",
    "tramp_gdt:",
    "    .quad 0",
    "    .quad 0x00af9a000000ffff",
    "    .quad 0x00cf92000000ffff",
    ".global tramp_gdtr",
    "tramp_gdtr:",
    "    .word 23",
    ".global tramp_gdtr_base",
    "tramp_gdtr_base:",
    "    .long 0",
    "    .word 0",
    ".global tramp_cr3", "tramp_cr3: .quad 0",
    ".global tramp_efer", "tramp_efer: .quad 0",
    ".global tramp_stack", "tramp_stack: .quad 0",
    ".global tramp_entry", "tramp_entry: .quad 0",
    ".global tramp_arg", "tramp_arg: .quad 0",
    ".global hkos_trampoline_end",
    "hkos_trampoline_end:",
    ".text",
);
extern "C" {
    static hkos_trampoline_start: u8; static hkos_trampoline_end: u8; static tramp_jmp_target: u8; static tramp_long: u8;
    static tramp_gdt: u8; static tramp_gdtr_base: u8; static tramp_cr3: u8; static tramp_efer: u8;
    static tramp_stack: u8; static tramp_entry: u8; static tramp_arg: u8;
}

static AP_READY: AtomicBool = AtomicBool::new(false);
pub static AP_STARTED: AtomicU32 = AtomicU32::new(0);

fn off(sym: &u8) -> u64 { unsafe { sym as *const u8 as u64 - &hkos_trampoline_start as *const u8 as u64 } }

/// Allocate and initialise a per-CPU block with IST stacks (APs).
pub fn new_percpu(index: usize, apic_id: u32) -> (&'static mut PerCpu, [u64; 3]) {
    let p = Box::leak(Box::new(PerCpu {
        self_ptr: 0, kernel_rsp: 0, user_rsp: 0, index: index as u64, apic_id,
        online: AtomicBool::new(false), ticks: AtomicU64::new(0), idle_ticks: AtomicU64::new(0), need_resched: AtomicBool::new(false),
        gdt: gdt::Gdt([0; 9]), tss: gdt::Tss::new(),
    }));
    let mut ist = [0u64; 3];
    for s in ist.iter_mut() {
        #[repr(C, align(16))]
        struct IstStack([u8; gdt::IST_STACK_SIZE]);
        let stack = Box::leak(Box::new(IstStack([0; gdt::IST_STACK_SIZE])));
        *s = stack.0.as_ptr() as u64 + gdt::IST_STACK_SIZE as u64;
    }
    (p, ist)
}

struct ApBoot { cpu: *mut PerCpu, ist: [u64; 3] }
static mut AP_BOOT: ApBoot = ApBoot { cpu: core::ptr::null_mut(), ist: [0; 3] };

extern "C" fn ap_entry(_index: u64) -> ! {
    unsafe {
        let boot = &*core::ptr::addr_of!(AP_BOOT);
        let cpu_ptr = boot.cpu; let ist = boot.ist;
        let f = crate::FEATURES.get().copied().unwrap_or_default();
        cpu::enable_protections(&f);
        let c = &mut *cpu_ptr;
        gdt::load(c, ist);
        super::idt::load();
        percpu::install(&mut *cpu_ptr);
    }
    let madt_nmi = crate::acpi::nmi_lint();
    apic::init_local(madt_nmi);
    super::syscall::init_cpu();
    AP_READY.store(true, Ordering::SeqCst);
    crate::sched::ap_enter()
}

/// Start every enabled processor listed in the MADT other than the BSP.
pub fn start_aps(trampoline: u64, bsp_apic: u32) -> u32 {
    let Some(madt) = crate::acpi::madt() else { return 0; };
    let size = off(unsafe { &hkos_trampoline_end }) as usize;
    if size > PAGE as usize { crate::kprintln!("HKOS_SMP_TRAMPOLINE_TOO_LARGE"); return 0; }
    if off(unsafe { &tramp_cr3 }) != 0x120 || off(unsafe { &tramp_efer }) != 0x128 || off(unsafe { &tramp_gdt }) != 0x100 { crate::kprintln!("HKOS_SMP_TRAMPOLINE_LAYOUT_ERROR"); return 0; }
    let dst = phys_ptr::<u8>(trampoline);
    unsafe { core::ptr::copy_nonoverlapping(&hkos_trampoline_start as *const u8, dst, size); }
    let put32 = |sym: &u8, v: u32| unsafe { (dst.add(off(sym) as usize) as *mut u32).write_unaligned(v) };
    let put64 = |sym: &u8, v: u64| unsafe { (dst.add(off(sym) as usize) as *mut u64).write_unaligned(v) };
    unsafe {
        put32(&tramp_jmp_target, (trampoline + off(&tramp_long)) as u32);
        put32(&tramp_gdtr_base, (trampoline + off(&tramp_gdt)) as u32);
        let cr3 = crate::mm::paging::kernel_root();
        if cr3 >= 1 << 32 { crate::kprintln!("HKOS_SMP_CR3_ABOVE_4G"); return 0; }
        put64(&tramp_cr3, cr3);
        let f = crate::FEATURES.get().copied().unwrap_or_default();
        put64(&tramp_efer, (1 << 8) | if f.nx { 1 << 11 } else { 0 });
        put64(&tramp_entry, ap_entry as *const () as u64);
    }
    let mut started = 0;
    let mut index = 1usize;
    for c in madt.cpus() {
        if !c.enabled || c.apic_id == bsp_apic { continue; }
        if index >= percpu::MAX_CPUS { break; }
        if c.apic_id > 255 && !apic::is_x2apic() { continue; }
        let (p, ist) = new_percpu(index, c.apic_id);
        let Some(stack) = crate::mm::kstack::alloc() else { break; };
        let top = stack.top(); core::mem::forget(stack);
        unsafe {
            let b = &mut *core::ptr::addr_of_mut!(AP_BOOT); b.cpu = p as *mut PerCpu; b.ist = ist;
            put64(&tramp_stack, top); put64(&tramp_arg, index as u64);
        }
        AP_READY.store(false, Ordering::SeqCst);
        apic::send_init(c.apic_id);
        crate::time::busy_wait_us(10_000);
        for _ in 0..2 {
            apic::send_ipi(c.apic_id, (trampoline >> 12) as u8, 0x600);
            crate::time::busy_wait_us(200);
            if AP_READY.load(Ordering::SeqCst) { break; }
        }
        let mut waited = 0;
        while !AP_READY.load(Ordering::SeqCst) && waited < 1000 { crate::time::busy_wait_us(1000); waited += 1; }
        if AP_READY.load(Ordering::SeqCst) {
            crate::kprintln!("HKOS_SMP_AP_ONLINE index={} apic={}", index, c.apic_id);
            started += 1; index += 1;
        } else {
            crate::kprintln!("HKOS_SMP_AP_TIMEOUT apic={}", c.apic_id);
        }
    }
    percpu::CPU_COUNT.store(index as u32, Ordering::SeqCst);
    AP_STARTED.store(started, Ordering::SeqCst);
    started
}

static TLB_LOCK: crate::sync::SpinLock<()> = crate::sync::SpinLock::new(());
static TLB_PENDING: [AtomicBool; percpu::MAX_CPUS] =
    [const { AtomicBool::new(false) }; percpu::MAX_CPUS];

/// Called with interrupts masked, both from the IPI and while waiting on
/// locks. A delayed IPI must never acknowledge a flush on another CPU.
#[inline]
pub fn service_tlb() {
    if percpu::ONLINE.load(Ordering::Acquire) < 2 || !percpu::ready() { return; }
    let pending = &TLB_PENDING[percpu::index()];
    if pending.load(Ordering::Acquire) {
        cpu::flush_tlb();
        pending.store(false, Ordering::Release);
    }
}

pub fn shootdown() {
    cpu::flush_tlb();
    if percpu::ONLINE.load(Ordering::Acquire) < 2 { return; }
    // SpinLock pins the initiator and services competing requests while
    // acquiring the lock. Only one generation can be outstanding.
    let _guard = TLB_LOCK.lock();
    let me = percpu::index();
    for (i, slot) in percpu::CPUS.iter().enumerate() {
        let ptr = slot.load(Ordering::Acquire);
        // Installed CPU blocks have static lifetime.
        if i != me && !ptr.is_null() && unsafe { (*ptr).online.load(Ordering::Acquire) } {
            TLB_PENDING[i].store(true, Ordering::Release);
        }
    }
    apic::broadcast_others(super::idt::VEC_TLB, 0);
    for pending in &TLB_PENDING {
        while pending.load(Ordering::Acquire) { core::hint::spin_loop(); }
    }
}
