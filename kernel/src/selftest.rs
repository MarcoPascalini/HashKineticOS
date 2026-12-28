// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Boot-time self-tests that print machine-checkable markers.
use crate::mm::{frame, paging, PAGE};
use alloc::{boxed::Box, collections::BTreeMap, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering};

pub fn memory() {
    // Frame allocation stress, leak check and zero-on-reuse.
    let mut v: Vec<u64> = Vec::with_capacity(4096);
    let before = frame::stats().free;
    for _ in 0..2048 { match frame::alloc() { Some(p) => v.push(p), None => break } }
    let mut ok = v.len() == 2048;
    let Some(&probe) = v.first() else {
        crate::kprintln!("HKOS_FRAME_STRESS_ERROR no free frame");
        return;
    };
    #[cfg(debug_assertions)]
    {
        paging::device_test::allocation_failures();
        use paging::MmioMapError;
        let va = crate::mm::phys_to_virt(probe);
        let old = paging::entry(paging::kernel_root(),va);
        assert_eq!(paging::map_mmio(probe,PAGE),Err(MmioMapError::OverlapsRam));
        assert_eq!(paging::map_mmio(u64::MAX-1,4),Err(MmioMapError::Overflow));
        assert_eq!(paging::map_mmio(probe,0),Err(MmioMapError::InvalidRange));
        assert_eq!(paging::entry(paging::kernel_root(),va),old);
        assert_eq!(paging::translate(paging::kernel_root(),va),Some(probe));
        crate::kprintln!("HKOS_MMIO_GUARD_OK cases=3");
    }
    unsafe { core::ptr::write_bytes(crate::mm::phys_ptr::<u8>(probe), 0xAB, PAGE as usize); }
    for p in v.drain(..) { frame::free(p); }
    let mut zero_ok = true;
    for _ in 0..4096 { if let Some(p) = frame::alloc() { if p == probe { zero_ok = unsafe { core::slice::from_raw_parts(crate::mm::phys_ptr::<u8>(p), PAGE as usize) }.iter().all(|&b| b == 0); v.push(p); break; } v.push(p); } }
    for p in v.drain(..) { frame::free(p); }
    ok &= frame::stats().free == before;
    for order in [1u8, 4, 9] { if let Some(p) = frame::alloc_order(order) { ok &= p % (PAGE << order) == 0; frame::free_order(p, order); } else { ok = false; } }
    ok &= frame::stats().free == before;
    crate::kprintln!("{} free_pages={} blocks={:?}", if ok { "HKOS_FRAME_STRESS_OK" } else { "HKOS_FRAME_STRESS_ERROR" }, frame::stats().free, frame::stats().blocks);
    crate::kprintln!("{}", if zero_ok { "HKOS_ZERO_ON_REUSE_OK" } else { "HKOS_ZERO_ON_REUSE_ERROR" });
    // Heap.
    let mut m = BTreeMap::new();
    for i in 0..1000u64 { m.insert(i, Box::new([i; 8])); }
    let big = alloc::vec![7u8; 3 << 20];
    let heap_ok = m.len() == 1000 && m[&999][3] == 999 && big[(3 << 20) - 1] == 7;
    drop(m); drop(big);
    crate::kprintln!("{} live_objects={}", if heap_ok { "HKOS_HEAP_OK" } else { "HKOS_HEAP_ERROR" }, crate::mm::heap::live_objects());
    // W^X of the kernel image.
    let img = crate::mm::kernel_image(); let root = paging::kernel_root();
    let t = paging::entry(root, img.text.0).unwrap_or(0); let r = paging::entry(root, img.rodata.0).unwrap_or(0); let d = paging::entry(root, img.data.0).unwrap_or(0);
    let nx = paging::nx_flag();
    let wx = t & paging::W == 0 && t & paging::NX == 0 && r & paging::W == 0 && (nx == 0 || r & nx != 0) && d & paging::W != 0 && (nx == 0 || d & nx != 0) && paging::entry(root, 0).is_none();
    crate::kprintln!("{}", if wx { "HKOS_KERNEL_WX_OK" } else { "HKOS_KERNEL_WX_ERROR" });
}

static COUNTER: AtomicU64 = AtomicU64::new(0);
static DONE: AtomicU64 = AtomicU64::new(0);
#[cfg(debug_assertions)]
static TEST_ROOT: AtomicU64 = AtomicU64::new(0);
#[cfg(debug_assertions)]
static WORKER_CPUS: AtomicU64 = AtomicU64::new(0);
extern "C" fn worker(n: u64) {
    #[cfg(debug_assertions)]
    {
        WORKER_CPUS.fetch_or(1u64 << crate::arch::percpu::index(), Ordering::Relaxed);
        paging::device_test::run(TEST_ROOT.load(Ordering::Acquire));
    }
    for i in 0..n { COUNTER.fetch_add(1, Ordering::Relaxed); if i % 100 == 0 { crate::sched::yield_now(); } }
    DONE.fetch_add(1, Ordering::SeqCst);
}
pub fn scheduler() {
    #[cfg(debug_assertions)]
    TEST_ROOT.store(paging::device_test::setup(), Ordering::Release);
    let threads = 16; let per = 2000;
    let start = crate::sched::SWITCHES.load(Ordering::Relaxed);
    for _ in 0..threads { crate::sched::spawn_kernel("stress", worker, per, crate::sched::PRIO_NORMAL); }
    let t0 = crate::time::uptime_ms();
    while DONE.load(Ordering::SeqCst) < threads && crate::time::uptime_ms() - t0 < 20_000 { crate::sched::sleep_ms(10); }
    let ok = DONE.load(Ordering::SeqCst) == threads && COUNTER.load(Ordering::SeqCst) == threads * per;
    #[cfg(debug_assertions)]
    if ok {
        paging::device_test::finish(TEST_ROOT.swap(0, Ordering::AcqRel));
        crate::kprintln!("HKOS_MMIO_ROLLBACK_OK workers={} failures={} cpus={}", threads,
            threads * 32, WORKER_CPUS.load(Ordering::Relaxed).count_ones());
    }
    crate::kprintln!("{} threads={} increments={} switches={} cpus={}", if ok { "HKOS_SCHED_STRESS_OK" } else { "HKOS_SCHED_STRESS_ERROR" },
        threads, COUNTER.load(Ordering::SeqCst), crate::sched::SWITCHES.load(Ordering::Relaxed) - start, crate::arch::percpu::ONLINE.load(Ordering::Relaxed));
    crate::sched::sleep_ms(20); crate::sched::reap();
}

pub fn core_architecture() {
    use core::sync::atomic::AtomicU64;
    // 1. Mutex, Semaphore, RwLock, RankedSpinLock
    let mtx = crate::sync::Mutex::new(10u64);
    { let mut g = mtx.lock(); *g += 5; }
    let mut ok = *mtx.lock() == 15;
    let sem = crate::sync::Semaphore::new(2);
    ok &= sem.try_acquire() && sem.try_acquire() && !sem.try_acquire();
    sem.release(2);
    ok &= sem.available() == 2;
    let rwl = crate::sync::RwLock::new(42u64);
    { let r1 = rwl.read(); let r2 = rwl.read(); ok &= *r1 == 42 && *r2 == 42; }
    { *rwl.write() = 99; }
    ok &= *rwl.read() == 99;
    let rl1 = crate::sync::RankedSpinLock::new(1, 1u32);
    let rl2 = crate::sync::RankedSpinLock::new(2, 2u32);
    { let g1 = rl1.lock(); let g2 = rl2.lock(); ok &= *g1 + *g2 == 3; }

    // 2. High-res timer + workqueue + EventObject + ShmObject
    static WQ_HIT: AtomicU64 = AtomicU64::new(0);
    fn wq_cb(v: u64) { WQ_HIT.fetch_add(v, Ordering::SeqCst); }
    ok &= crate::workqueue::submit(wq_cb, 7);
    let _ = crate::timer::schedule_after_ns(500_000, wq_cb, 3);
    let t0 = crate::time::uptime_ms();
    while WQ_HIT.load(Ordering::SeqCst) < 10 && crate::time::uptime_ms() - t0 < 2000 {
        crate::sched::sleep_ms(5);
    }
    ok &= WQ_HIT.load(Ordering::SeqCst) == 10;

    let ev = crate::events::EventObject::new(true, false);
    ev.signal();
    ok &= ev.wait(Some(50)).is_ok();
    ev.reset();
    ok &= ev.wait(Some(10)).is_err();

    let shm_ok = crate::ipc::ShmObject::create(8192).is_ok_and(|s| s.pages() == 2);
    ok &= shm_ok;
    ok &= crate::linux::fstat_selftest();

    // 3. Affinity + RT policy roundtrip on current kernel thread
    let tid = crate::sched::current_tid();
    let orig_aff = crate::sched::get_affinity(tid).unwrap_or(1);
    ok &= crate::sched::set_affinity(tid, 1).is_ok() && crate::sched::get_affinity(tid) == Some(1);
    ok &= crate::sched::set_affinity(tid, orig_aff).is_ok();
    let rt = hkos_kernel::sched_policy::SchedPolicy::RtRr { level: 10 };
    ok &= crate::sched::set_sched_policy(tid, rt).is_ok();
    ok &= crate::sched::get_sched_policy(tid) == Some(rt);
    ok &= crate::sched::set_sched_policy(tid, hkos_kernel::sched_policy::SchedPolicy::Normal { prio: crate::sched::PRIO_NORMAL }).is_ok();

    ok &= !crate::modules::report().is_empty();
    ok &= !crate::power_state::telemetry_report().is_empty();
    // 4. PCI resource extent registry, unqualified MSI refusal, and cross-CPU drain barrier
    let (res_total, _, res_conflicts) = crate::drivers::pci::resource_counts();
    ok &= res_total > 0 && res_conflicts == 0;
    if let Some(test_owner) = hkos_kernel::msi::MsiOwner::new(0, 0, 31, 7) {
        fn dummy_msi() {}
        if let Some(vec) = crate::hal::irq::allocate_msi(test_owner) {
            ok &= crate::hal::irq::register_msi(test_owner, vec, dummy_msi);
            ok &= crate::hal::irq::prepare_msi(test_owner, vec, 0).is_some();
            // Unqualified hardware activation MUST be refused.
            ok &= !crate::hal::irq::activate_msi_qualified(test_owner, "selftest", vec, false);
            // Cross-CPU drain barrier completes cleanly with interrupts enabled.
            ok &= crate::arch::apic::drain_vector_barrier(vec).is_ok();
            ok &= crate::hal::irq::retire_unpublished_msi(test_owner, vec);
        } else {
            ok = false;
        }
    }
    crate::kprintln!("{}", if ok { "HKOS_CORE_ARCH_OK" } else { "HKOS_CORE_ARCH_ERROR" });
}
