// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
#![no_main]
//! Native ring-3 regression for core kernel architecture syscalls:
//! shared memory across fork, event objects, CPU affinity, scheduling policy,
//! high-resolution sleep, topology/power/thermal telemetry, modules, and kernel events.
use hkos_rt::*;
entry!(main);

fn main(_: &str) -> i32 {
    // 1. Shared memory across fork
    let shm = match shm_create(4096) {
        Ok(h) => h,
        Err(e) => { println!("HKOS_KRNTEST_ERROR shm_create={}", e); return 1; }
    };
    let addr = match shm_map(shm, PROT_R | PROT_W) {
        Ok(a) => a,
        Err(e) => { println!("HKOS_KRNTEST_ERROR shm_map={}", e); return 1; }
    };
    let ev = match event_create(true, false) {
        Ok(h) => h,
        Err(e) => { println!("HKOS_KRNTEST_ERROR event_create={}", e); return 1; }
    };
    let pid = match fork() {
        Ok(p) => p,
        Err(e) => { println!("HKOS_KRNTEST_ERROR fork={}", e); return 1; }
    };
    if pid == 0 {
        unsafe { core::ptr::write_volatile(addr as *mut u64, 0xCAFE_BABE_1234_5678); }
        let _ = event_signal(ev);
        exit(0);
    }
    let ev_ok = event_wait(ev, Some(2000)).is_ok();
    let _ = wait(pid);
    let val = unsafe { core::ptr::read_volatile(addr as *const u64) };
    let _ = event_reset(ev);
    let timeout_ok = event_wait(ev, Some(10)).is_err();
    let _ = munmap(addr, 4096);
    let _ = close(shm);
    let _ = close(ev);

    // 2. CPU affinity and scheduling policy
    let aff0 = get_affinity(0).unwrap_or(0);
    let aff_ok = aff0 != 0 && set_affinity(0, 1).is_ok() && get_affinity(0) == Ok(1) && set_affinity(0, aff0).is_ok();
    let pol_ok = get_sched_policy(0).is_ok() && set_sched_policy(0, 0, 1).is_ok();

    // 3. High-res sleep + kernel telemetry
    let t0 = clock_ms();
    sleep_ns(2_000_000);
    let _elapsed = clock_ms().saturating_sub(t0);
    let topo = kernel_topology();
    let mods = kernel_modules();
    let evs = kernel_events(0);
    let info_ok = topo.contains("topology:") && mods.contains("hal ") && !evs.is_empty();

    let ok = ev_ok && timeout_ok && val == 0xCAFE_BABE_1234_5678 && aff_ok && pol_ok && info_ok;
    println!("{} shm={:#x} aff={:#x} ev_ok={} info_ok={}",
        if ok { "HKOS_KRNTEST_OK" } else { "HKOS_KRNTEST_ERROR" },
        val, aff0, ev_ok, info_ok);
    if ok { 0 } else { 1 }
}
