// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Per-CPU data reached through the GS base register.
use super::cpu;
use super::gdt::{Gdt, Tss};
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, Ordering};

pub const MAX_CPUS: usize = hkos_kernel::madt::MAX_CPUS;

#[repr(C)]
pub struct PerCpu {
    pub self_ptr: u64,        // gs:0
    pub kernel_rsp: u64,      // gs:8   top of current task's kernel stack (syscall entry)
    pub user_rsp: u64,        // gs:16  scratch for syscall entry
    pub index: u64,           // gs:24
    pub apic_id: u32,
    pub online: AtomicBool,
    pub ticks: AtomicU64,
    pub idle_ticks: AtomicU64,
    pub need_resched: AtomicBool,
    pub gdt: Gdt,
    pub tss: Tss,
}

pub static CPUS: [AtomicPtr<PerCpu>; MAX_CPUS] = [const { AtomicPtr::new(core::ptr::null_mut()) }; MAX_CPUS];
pub static CPU_COUNT: AtomicU32 = AtomicU32::new(0);
pub static ONLINE: AtomicU32 = AtomicU32::new(0);

/// Install `p` as this CPU's per-CPU block.
pub unsafe fn install(p: &'static mut PerCpu) {
    p.self_ptr = p as *mut PerCpu as u64;
    CPUS[p.index as usize].store(p as *mut PerCpu, Ordering::SeqCst);
    cpu::wrmsr(cpu::MSR_GS_BASE, p.self_ptr);
    cpu::wrmsr(cpu::MSR_KERNEL_GS_BASE, 0);
}

#[inline] pub fn current() -> &'static PerCpu {
    let p: u64; unsafe { core::arch::asm!("mov {}, gs:[0]", out(reg) p, options(nostack, readonly, preserves_flags)); }
    unsafe { &*(p as *const PerCpu) }
}
#[inline] pub fn current_mut() -> &'static mut PerCpu {
    let p: u64; unsafe { core::arch::asm!("mov {}, gs:[0]", out(reg) p, options(nostack, readonly, preserves_flags)); }
    unsafe { &mut *(p as *mut PerCpu) }
}
pub fn index() -> usize { current().index as usize }
pub fn get(i: usize) -> Option<&'static PerCpu> { let p = CPUS.get(i)?.load(Ordering::Acquire); if p.is_null() { None } else { Some(unsafe { &*p }) } }
pub fn ready() -> bool { unsafe { cpu::rdmsr(cpu::MSR_GS_BASE) != 0 } }

pub fn set_kernel_stack(top: u64) {
    let c = current_mut();
    c.kernel_rsp = top;
    c.tss.set_rsp0(top);
}

static TOPOLOGY: crate::sync::SpinLock<[Option<hkos_kernel::topology::CpuTopologyEntry>; MAX_CPUS]> =
    crate::sync::SpinLock::new([None; MAX_CPUS]);

/// Record CPUID-decoded topology for the calling CPU (BSP and every AP).
pub fn record_topology() {
    if !ready() { return; }
    let idx = index();
    if idx >= MAX_CPUS { return; }
    let apic_id = current().apic_id;
    let node = crate::acpi::node_of_apic(apic_id);
    let input = cpu::read_topology_input();
    let entry = hkos_kernel::topology::decode_cpu(idx, apic_id, node, &input);
    TOPOLOGY.lock()[idx] = Some(entry);
}

pub fn topology_entries() -> alloc::vec::Vec<hkos_kernel::topology::CpuTopologyEntry> {
    TOPOLOGY.lock().iter().flatten().copied().collect()
}

pub fn topology_summary() -> hkos_kernel::topology::SystemTopologySummary {
    let entries = topology_entries();
    hkos_kernel::topology::summarize(&entries)
}

pub fn cpu_node(idx: usize) -> u32 {
    get(idx).map(|c| crate::acpi::node_of_apic(c.apic_id)).unwrap_or(0)
}
