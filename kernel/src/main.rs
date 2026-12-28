// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
#![no_main]
//! HashKineticOS kernel.
#![allow(dead_code)]
extern crate alloc;

#[macro_use] mod serial;
mod sync;
mod arch;
mod mm;
mod acpi;
mod aml;
mod time;
mod sched;
mod process;
mod syscall;
mod linux;
mod linux_net;
mod wayland_srv;
mod x11_srv;
mod linux_proc;
mod linux_tty;
mod windows;
mod windows32;
mod win_user;
mod win_crt;
#[path = "pure/win_memory_status.rs"] mod win_memory_status;
#[path = "pure/win32_modules.rs"] mod win32_modules;
#[path = "pure/win_once.rs"] mod win_once;
#[path = "pure/win_critical.rs"] mod win_critical;
#[path = "pure/signal.rs"] mod signal;
mod ipc;
mod fs;
mod net;
mod random;
mod audit;
mod tcp;
mod console;
mod exceptions;
mod panic;
mod drivers;
mod ui;
mod selftest;
mod updater;
mod hal;
mod timer;
mod events;
mod workqueue;
mod watchdog;
mod modules;
mod power_state;

use arch::{apic, cpu, gdt, idt, ioapic, percpu, pit, smp};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use hkos_boot_abi::BootInfo;

pub static FEATURES: sync::Once<cpu::Features> = sync::Once::new();
static BOOT: sync::Once<BootInfo> = sync::Once::new();
static TRAMPOLINE: AtomicU64 = AtomicU64::new(0);
static BSP_APIC: AtomicU64 = AtomicU64::new(0);

core::arch::global_asm!(
    ".section .bss.hkos_boot_stack, \"aw\", @nobits",
    ".balign 16",
    "hkos_boot_stack_bottom:",
    ".skip 131072",
    "hkos_boot_stack_top:",
    ".balign 4096",
    "hkos_boot_pml4: .skip 4096",
    "hkos_boot_pdpt: .skip 4096",
    "hkos_boot_pd: .skip 4096",
    ".section .text._start, \"ax\"",
    ".global _start",
    "_start:",
    // Entered at the physical load address under the loader's identity map. Build a boot
    // PML4 = loader PML4 + slot 511 mapping 0xFFFFFFFF80000000.. -> phys 0..1 GiB, then jump high.
    "    cli",
    "    mov r12, rdi",
    "    lea rsi, [rip + hkos_boot_pml4]",
    "    mov rdx, cr3",
    "    movabs r8, 0x000FFFFFFFFFF000",
    "    and rdx, r8",
    "    xor ecx, ecx",
    "2:  mov r8, [rdx + rcx*8]",
    "    mov [rsi + rcx*8], r8",
    "    inc rcx",
    "    cmp rcx, 511",
    "    jb 2b",
    "    lea r9, [rip + hkos_boot_pdpt]",
    "    lea rdx, [rip + hkos_boot_pd]",
    "    lea rax, [r9 + 3]",
    "    mov [rsi + 511*8], rax",
    "    lea rax, [rdx + 3]",
    "    mov [r9 + 510*8], rax",
    "    xor ecx, ecx",
    "3:  mov rax, rcx",
    "    shl rax, 21",
    "    or rax, 0x83",
    "    mov [rdx + rcx*8], rax",
    "    inc rcx",
    "    cmp rcx, 512",
    "    jb 3b",
    "    mov cr3, rsi",
    "    movabs rax, offset hkos_high_entry",
    "    jmp rax",
    "hkos_high_entry:",
    "    lea rsp, [rip + hkos_boot_stack_top]",
    "    xor ebp, ebp",
    "    mov rdi, r12",
    "    call kmain",
    "1:  hlt",
    "    jmp 1b",
);

#[repr(C, align(16))] struct IstStack([u8; gdt::IST_STACK_SIZE]);
static mut BSP_IST: [IstStack; 3] = [const { IstStack([0; gdt::IST_STACK_SIZE]) }; 3];
static mut BSP_CPU: percpu::PerCpu = percpu::PerCpu {
    self_ptr: 0, kernel_rsp: 0, user_rsp: 0, index: 0, apic_id: 0, online: AtomicBool::new(false), ticks: AtomicU64::new(0),
    idle_ticks: AtomicU64::new(0), need_resched: AtomicBool::new(false), gdt: gdt::Gdt([0; 9]), tss: gdt::Tss::new(),
};

fn stop(msg: &str) -> ! { rawprintln!("{}", msg); cpu::halt_forever() }

#[no_mangle]
extern "C" fn kmain(info_ptr: *const BootInfo) -> ! {
    serial::init();
    #[cfg(feature = "bad-boot-info-test")]
    let info_ptr: *const BootInfo = core::ptr::null();
    let Some(checked) = (unsafe { BootInfo::from_ptr_checked(info_ptr, u64::MAX) }) else {
        stop("HKOS_BOOT_INFO_INVALID");
    };
    let info = *BOOT.call_once(|| *checked);
    kprintln!("HKOS_KERNEL_ENTRY_OK version={}", env!("CARGO_PKG_VERSION"));
    kprintln!("HKOS_BUILD_ID {}", env!("HKOS_BUILD_ID"));
    kprintln!("HKOS_SOURCE_SHA256 {}", env!("HKOS_SOURCE_SHA256"));

    let f = *FEATURES.call_once(cpu::detect);
    if !f.nx || !f.apic || !f.tsc { kprintln!("HKOS_KERNEL_CPU_FEATURES_WARNING nx={} apic={} tsc={}", f.nx, f.apic, f.tsc); }
    else { kprintln!("HKOS_KERNEL_CPU_FEATURES_OK {} smep={} smap={} x2apic={} 1g={}", cpu::brand_str(&f), f.smep, f.smap, f.x2apic, f.pdpe1gb); }
    cpu::enable_protections(&f);
    match cpu::XSAVE_SIZE.load(core::sync::atomic::Ordering::Relaxed) {
        0 => kprintln!("HKOS_FPU mode=fxsave size=512"),
        n => kprintln!("HKOS_FPU mode=xsave xcr0={:#x} size={}", cpu::XCR0.load(core::sync::atomic::Ordering::Relaxed), n),
    }

    // Per-CPU GDT/TSS with IST stacks, then the IDT.
    unsafe {
        let ist = core::ptr::addr_of!(BSP_IST) as u64;
        let tops = [ist + gdt::IST_STACK_SIZE as u64, ist + 2 * gdt::IST_STACK_SIZE as u64, ist + 3 * gdt::IST_STACK_SIZE as u64];
        let bsp = &mut *core::ptr::addr_of_mut!(BSP_CPU);
        gdt::load(bsp, tops);
        percpu::install(&mut *core::ptr::addr_of_mut!(BSP_CPU));
    }
    idt::init();
    unsafe { core::arch::asm!("int3"); }
    kprintln!("HKOS_KERNEL_IDT_OK");
    #[cfg(feature = "fault-test")]
    unsafe { core::arch::asm!("ud2", options(noreturn)); }

    // Physical memory and kernel-owned page tables.
    if let Err(e) = unsafe { mm::frame::import(&info) } { stop(e); }
    let tramp = mm::frame::find_low_page();
    TRAMPOLINE.store(tramp.unwrap_or(0), Ordering::Relaxed);
    if let Err(e) = mm::paging::init(&info, f.nx, tramp) { kprintln!("HKOS_PAGING_ERROR {:?}", e); cpu::halt_forever(); }
    kprintln!("HKOS_PAGING_OK root={:#x} (kernel W^X, HHDM at {:#x})", mm::paging::kernel_root(), mm::HHDM_BASE);
    match mm::frame::init_buddy() {
        Ok((free, total)) => {
            kprintln!("HKOS_BUDDY_OK free_pages={} total_pages={} ({} MiB)", free, total, total * 4 / 1024);
            mm::swap::init(total); mm::page_cache::init(total); mm::pressure::update();
        }
        Err(e) => stop(e),
    }
    #[cfg(feature = "page-fault-test")]
    unsafe { core::arch::asm!("mov rax, 0x0000400000000000", "mov rax, [rax]", out("rax") _, options(nostack)); }
    #[cfg(feature = "double-fault-test")]
    unsafe {
        // Genuine double fault: the page-fault handler cannot push its frame
        // onto an unmapped stack, so the CPU escalates to #DF on IST1.
        kprintln!("HKOS_DOUBLE_FAULT_TEST_TRIGGER");
        core::arch::asm!("mov rsp, 0xdead0000", "push rax", options(noreturn));
    }
    #[cfg(not(feature = "double-fault-test"))]
    selftest::memory();
    #[cfg(feature = "panic-test")]
    panic!("intentional kernel panic test");

    // ACPI, interrupt controllers, timers.
    match acpi::init(info.acpi_rsdp_address) {
        Ok(s) => kprintln!("HKOS_ACPI_OK rev={} tables={} cpus={} ioapics={}", s.revision, s.tables, s.cpus, s.ioapics),
        Err(e) => stop(e),
    }
    let madt = acpi::madt().unwrap();
    pit::disable_pic();
    apic::select_mode(madt.local_apic_address).unwrap_or_else(|e| stop(e));
    apic::init_local(madt.nmi_lint);
    let bsp_apic = apic::id();
    BSP_APIC.store(bsp_apic as u64, Ordering::Relaxed);
    unsafe { (*core::ptr::addr_of_mut!(BSP_CPU)).apic_id = bsp_apic; }
    percpu::record_topology();
    match arch::hpet::init(acpi::hpet_address()) {
        Some(hz) => kprintln!("HKOS_HPET_OK freq_hz={} (calibration reference)", hz),
        None => kprintln!("HKOS_HPET none (calibrating with the PIT)"),
    }
    let (apic_ticks, tsc_hz) = apic::calibrate();
    time::set_tsc_hz(tsc_hz);
    kprintln!("HKOS_LAPIC_OK id={} x2apic={} timer_ticks_per_10ms={} tsc_mhz={}", bsp_apic, apic::is_x2apic(), apic_ticks, tsc_hz / 1_000_000);
    let n = ioapic::init(madt).unwrap_or_else(|e| stop(e));
    kprintln!("HKOS_IOAPIC_OK count={}", n);
    arch::syscall::init_cpu();

    ui::fb::init(info.framebuffer_address, info.framebuffer_width, info.framebuffer_height, info.framebuffer_stride, info.framebuffer_format);
    ui::boot::early_frame(); // branded, no fabricated progress
    let initramfs = unsafe { core::slice::from_raw_parts(mm::phys_ptr::<u8>(info.initramfs_address), info.initramfs_bytes as usize) };
    fs::persist::set_live_esp_ram(info.live_esp_address, info.live_esp_bytes);
    let files = fs::init(initramfs);
    kprintln!("HKOS_VFS_OK initramfs_files={}", files);

    // Scheduler on the boot CPU; this context becomes its idle task.
    sched::init_cpu_idle();
    percpu::current().online.store(true, Ordering::SeqCst);
    percpu::ONLINE.store(1, Ordering::SeqCst);
    percpu::CPU_COUNT.store(1, Ordering::SeqCst);
    apic::start_timer(time::HZ);
    sched::STARTED.store(true, Ordering::SeqCst);
    cpu::enable_interrupts();
    let t0 = time::ticks(); let mut guard = 0u64;
    while time::ticks() < t0 + 3 && guard < 2_000_000_000 { guard += 1; core::hint::spin_loop(); }
    if time::ticks() >= t0 + 3 { kprintln!("HKOS_KERNEL_TIMER_OK hz={}", time::HZ); } else { kprintln!("HKOS_KERNEL_TIMER_ERROR"); }
    sched::spawn_kernel("kinit", kinit, 0, sched::PRIO_NORMAL);
    sched::idle_loop()
}

extern "C" fn kinit(_: u64) {
    ui::boot::begin(0);
    ui::boot::start();
    let n = drivers::pci::enumerate();
    drivers::pci::probe_trusted_bars();
    drivers::pnp::discover();
    #[cfg(feature = "ecam-probe")]
    drivers::pci::check_ecam();
    #[cfg(feature = "ecam-segment-scan")]
    drivers::pci::scan_segments();
    {
        let devices = drivers::pci::DEVICES.lock();
        let count = |class: u8| devices.iter().filter(|d| d.class == class).count();
        let usb = devices.iter().filter(|d| d.class == 12 && d.subclass == 3).count();
        ui::boot::detail(0, &alloc::format!("PCI {}: GPU {} disk {} net {} audio {} USB {}", n, count(3), count(1), count(2), count(4), usb));
    }
    ui::boot::finish(0, ui::boot::State::Ready);
    ui::boot::begin(1);
    let tramp = TRAMPOLINE.load(Ordering::Relaxed);
    let started = if tramp != 0 { smp::start_aps(tramp, BSP_APIC.load(Ordering::Relaxed) as u32) } else { kprintln!("HKOS_SMP_NO_TRAMPOLINE_PAGE"); 0 };
    time::busy_wait_us(20_000);
    kprintln!("HKOS_SMP_OK started={} online={}", started, percpu::ONLINE.load(Ordering::SeqCst));
    match acpi::srat() {
        Some(sr) => {
            let mut cn = alloc::string::String::new();
            for i in 0..percpu::MAX_CPUS { if let Some(c) = percpu::get(i) { if !cn.is_empty() { cn.push(','); } cn.push_str(&alloc::format!("{}", acpi::node_of_apic(c.apic_id))); } }
            let mut mem = alloc::string::String::new();
            for m in &sr.memory { mem.push_str(&alloc::format!(" {}:{:#x}+{}M", m.node, m.base, m.length >> 20)); }
            kprintln!("HKOS_NUMA nodes={} cpu_nodes={} mem=[{} ]", sr.nodes(), cn, mem);
            mm::frame::set_numa(sr);
            if mm::frame::numa_enabled() {
                // Each node must hand out frames that the SRAT says live on that node.
                let mut nodes_ok = 0; let mut bad = 0;
                for nd in 0..sr.nodes() as u32 {
                    if let Some(f) = mm::frame::alloc_on_node(0, nd) {
                        if sr.node_of_addr(f) == Some(nd) { nodes_ok += 1; } else { bad += 1; }
                        mm::frame::free(f);
                    }
                }
                let f = mm::frame::alloc(); let here = f.and_then(|f| sr.node_of_addr(f));
                if let Some(f) = f { mm::frame::free(f); }
                kprintln!("{} nodes={} bsp_frame_node={:?}", if bad == 0 && nodes_ok == sr.nodes() { "HKOS_NUMA_ALLOC_OK" } else { "HKOS_NUMA_ALLOC_ERROR" }, nodes_ok, here);
            }
        }
        None => kprintln!("HKOS_NUMA nodes=1 (no SRAT)"),
    }
    ui::boot::detail(1, &alloc::format!("{} CPUs online", percpu::ONLINE.load(Ordering::SeqCst)));
    ui::boot::finish(1, ui::boot::State::Ready);
    drivers::init(BSP_APIC.load(Ordering::Relaxed) as u32);
    kprintln!("HKOS_PCI_OK devices={}", n);
    for d in drivers::pci::DEVICES.lock().iter() { kprintln!("  pci {:02x}:{:02x}.{} {:04x}:{:04x} {}", d.bus, d.dev, d.func, d.vendor, d.device, drivers::pci::class_name(d.class, d.subclass)); }
    drivers::virtio_gpu::init();
    aml::init();
    {
        let topo = percpu::topology_summary();
        kprintln!("HKOS_CPU_TOPOLOGY logical={} cores={} packages={} numa={} smt={}",
            topo.logical_cpus, topo.physical_cores, topo.packages, topo.numa_nodes, topo.smt_active);
    }
    workqueue::init();
    watchdog::init();
    power_state::init();
    acpi::init_sci(BSP_APIC.load(Ordering::Relaxed) as u32);
    modules::init();
    ui::boot::begin(2);
    random::init();
    // Retry degraded entropy after device discovery, without masking crypto failures.
    if random::STATE.load(Ordering::Acquire) == 1 {
        let _ = random::try_recover();
    }
    ui::boot::detail(2, &alloc::format!("random: {}", random::status()));
    ui::boot::finish(2, match random::STATE.load(Ordering::SeqCst) {
        2 => ui::boot::State::Ready, 3 => ui::boot::State::Failed, _ => ui::boot::State::Warning,
    });
    ui::boot::begin(3);
    let disks = drivers::block::init();
    kprintln!("HKOS_BLOCK_OK disks={}", disks);
    fs::persist::init();
    fs::foreign::init();
    fs::foreign::log_drives();
    ui::boot::detail(3, &alloc::format!("{} disks, HKFS2 {}", disks, if fs::persist::mounted() { "mounted" } else { "not mounted" }));
    ui::boot::finish(3, if disks == 0 { ui::boot::State::Unavailable }
        else if fs::persist::mounted() { ui::boot::State::Ready } else { ui::boot::State::Warning });
    fs::persist::start();
    ui::boot::begin(4);
    net::init();
    if cfg!(feature = "boot-fail-test") {
        // Acceptance only: a labelled, injected failure plus a high-volume burst from two producers at once.
        extern "C" fn burst(_: u64) { for i in 0..300 { kprintln!("HKOS_BOOT_BURST task line {}", i); } }
        sched::spawn_kernel("burst", burst, 0, sched::PRIO_NORMAL);
        for i in 0..300 { kprintln!("HKOS_BOOT_BURST main line {}", i); }
        ui::boot::detail(4, "TEST: injected failure (boot-fail-test build)");
        ui::boot::finish(4, ui::boot::State::Failed);
    } else {
    ui::boot::detail(4, &drivers::nic::driver().map(|d| alloc::format!("{} adapter found", d)).unwrap_or_else(|| "no supported adapter".into()));
    ui::boot::finish(4, if drivers::nic::driver().is_some() { ui::boot::State::Ready } else { ui::boot::State::Unavailable });
    }
    #[cfg(feature = "boot-panic-test")]
    { sched::sleep_ms(1500); panic!("intentional panic during the boot screen (boot-panic-test)"); }
    ui::boot::begin(5);
    drivers::xhci::init();
    let ps2 = drivers::ps2::HAS_KEYBOARD.load(Ordering::SeqCst);
    let usb = drivers::xhci::has_keyboard();
    ui::boot::detail(5, match (ps2,usb) {
        (true,true) => "PS/2 and USB keyboards present",
        (false,true) => "USB keyboard present",
        (true,false) => "PS/2 keyboard present",
        _ => "no keyboard detected",
    });
    ui::boot::finish(5, if ps2 || usb { ui::boot::State::Ready } else { ui::boot::State::Warning });
    selftest::scheduler();
    selftest::core_architecture();
    ui::boot::begin(6);
    console::enable();
    kprintln!("HashKineticOS {} - type 'help' in the terminal.", env!("CARGO_PKG_VERSION"));
    // With a screen, the login screen comes first: input is locked and the user shell starts only after sign-in.
    if ui::fb::size().is_some() { console::set_locked(true); ui::desktop::start(); }
    else { ui::boot::finish(6, ui::boot::State::Unavailable); ui::boot::stop(); console::start_session(1000, true); }
    kprintln!("HKOS_BOOT_COMPLETE uptime_ms={}", time::uptime_ms());
}
