// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! CPU exception handling with full diagnostics. User faults terminate the
//! offending process; kernel faults panic with a register dump.
use crate::arch::{cpu, idt::TrapFrame, percpu, gdt};
use core::sync::atomic::{AtomicBool, Ordering};

const NAMES: [&str; 32] = ["#DE divide error", "#DB debug", "NMI", "#BP breakpoint", "#OF overflow", "#BR bound range", "#UD invalid opcode",
    "#NM device not available", "#DF double fault", "coprocessor overrun", "#TS invalid TSS", "#NP segment not present", "#SS stack fault",
    "#GP general protection", "#PF page fault", "reserved", "#MF x87 FP", "#AC alignment check", "#MC machine check", "#XM SIMD FP",
    "#VE virtualization", "#CP control protection", "reserved", "reserved", "reserved", "reserved", "reserved", "reserved",
    "#HV hypervisor injection", "#VC VMM communication", "#SX security", "reserved"];
pub fn name(v: u64) -> &'static str { NAMES.get(v as usize).copied().unwrap_or("?") }

pub static PANICKING: AtomicBool = AtomicBool::new(false);

pub fn handle(f: &mut TrapFrame) {
    match f.vector {
        3 => { crate::rawprintln!("HKOS_BREAKPOINT rip={:#x}", f.rip); return; }
        2 => {
            if PANICKING.load(Ordering::Relaxed) { cpu::halt_forever(); }
            crate::rawprintln!("HKOS_NMI cpu={}", if percpu::ready() { percpu::index() } else { 0 });
            return;
        }
        8 => {
            let rsp = f as *const TrapFrame as u64;
            let ok = percpu::ready() && { let top = percpu::current().tss.ist(gdt::IST_DOUBLE_FAULT); rsp < top && rsp >= top - gdt::IST_STACK_SIZE as u64 };
            crate::rawprintln!("{}", if ok { "HKOS_DOUBLE_FAULT_STACK_OK" } else { "HKOS_DOUBLE_FAULT_STACK_ERROR" });
            fatal(f, "double fault");
        }
        14 => {
            let addr = cpu::cr2();
            if f.from_user() {
                let write = f.error & 2 != 0; let exec = f.error & 16 != 0;
                if let Some(p) = crate::process::current() {
                    p.fault_count.fetch_add(1, Ordering::Relaxed);
                    let mut r = p.space.lock().handle_fault(addr, write, exec);
                    if r == Err(crate::mm::vmm::Fault::OutOfMemory) && crate::mm::pressure::triage(p.pid).is_some() {
                        r = p.space.lock().handle_fault(addr, write, exec);
                    }
                    if r.is_ok() { return; }
                    let mut ret_addr = 0u64;
                    if f.rip == 0 {
                        let mut buf = [0u8; 8];
                        if p.space.lock().copy_in(f.rsp, &mut buf) {
                            ret_addr = u64::from_le_bytes(buf);
                        }
                    }
                    crate::kprintln!("HKOS_USER_FAULT pid={} name={} {} addr={:#x} rip={:#x} err={:#x} ({:?}) ret={:#x} rsp={:#x}", p.pid, p.name, name(14), addr, f.rip, f.error, r.err().unwrap(), ret_addr, f.rsp);
                }
                if crate::windows32::dispatch_exception(f,0xc0000005,addr){return;}
                drop_and_exit(-11);
            }
            crate::rawprintln!("HKOS_PAGE_FAULT_ADDRESS={} ERROR={}", addr, f.error);
            if crate::mm::kstack::is_guard(addr) { fatal(f, "kernel stack overflow (guard page hit)"); }
            fatal(f, "kernel page fault");
        }
        v => {
            if f.from_user() {
                let code=match v {0=>0xc0000094,6=>0xc000001d,13=>0xc0000005,_=>0};
                if code!=0&&crate::windows32::dispatch_exception(f,code,0){return;}
                if let Some(p) = crate::process::current() {
                    let mut insn = [0u8; 8];
                    let _ = p.space.lock().copy_in(f.rip, &mut insn);
                    let mut rsi_buf = [0u8; 64];
                    let rsi_str = if f.rsi >= 0x1000 && p.space.lock().copy_in(f.rsi, &mut rsi_buf) {
                        let len = rsi_buf.iter().position(|&b| b == 0).unwrap_or(rsi_buf.len());
                        core::str::from_utf8(&rsi_buf[..len]).ok().filter(|s| s.bytes().all(|b| b.is_ascii_graphic() || b == b' ')).unwrap_or("")
                    } else { "" };
                    crate::kprintln!("HKOS_USER_FAULT pid={} name={} {} rip={:#x} err={:#x} insn={:02x?} rax={:#x} rdi={:#x} rsi={:#x} ({:?}) rdx={:#x} rsp={:#x}", p.pid, p.name, name(v), f.rip, f.error, insn, f.rax, f.rdi, f.rsi, rsi_str, f.rdx, f.rsp);
                    if v == 6 { crate::linux::dump_recent_syscalls(p.pid); }
                }
                drop_and_exit(-(v as i64) - 100);
            }
            if v == 6 { crate::rawprintln!("HKOS_KERNEL_INVALID_OPCODE"); }
            fatal(f, name(v));
        }
    }
}

fn drop_and_exit(code: i64) -> ! {
    crate::console::set_raw(false);
    if let Some(p) = crate::process::current() {
        { let mut st = p.state.lock(); if *st == crate::process::PState::Running { *st = crate::process::PState::Exited(code); } }
        let pid = p.pid; drop(p);
        crate::sched::kill_process_threads(pid);
    }
    crate::sched::exit_current(code)
}

pub fn fatal(f: &TrapFrame, what: &str) -> ! {
    PANICKING.store(true, Ordering::SeqCst);
    unsafe { crate::serial::SERIAL.force_unlock(); }
    let c = if percpu::ready() { percpu::index() } else { 0 };
    crate::rawprintln!("\nHKOS_KERNEL_FAULT cpu={} {}: {}\n{}", c, f.vector, what, f);
    crate::panic::halt_others();
    crate::panic::show_on_screen(what);
    cpu::halt_forever()
}
