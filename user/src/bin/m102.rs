// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
#![no_main]
//! M1-02 acceptance: per-thread FPU/SSE state, thread-local storage (FS base), signals.
use hkos_rt::*;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
entry!(main);

static FPU_ERR: AtomicU64 = AtomicU64::new(0);
static TLS_ERR: AtomicU64 = AtomicU64::new(0);
static SIG_HITS: AtomicU32 = AtomicU32::new(0);

/// Load a per-thread pattern into xmm0-xmm7 and MXCSR, yield many times, then check it.
fn fpu_check(seed: u64, rounds: u64) -> u64 {
    let bad: u64;
    let mxcsr_in: u32 = 0x1F80 | (((seed & 3) as u32) << 13); // rounding mode differs per thread
    let mut mx_out: u32 = 0;
    unsafe {
        core::arch::asm!(
            "ldmxcsr [{mxi}]",
            "mov rax, {s}", "movq xmm0, rax", "inc rax", "movq xmm1, rax", "inc rax", "movq xmm2, rax", "inc rax", "movq xmm3, rax",
            "inc rax", "movq xmm4, rax", "inc rax", "movq xmm5, rax", "inc rax", "movq xmm6, rax", "inc rax", "movq xmm7, rax",
            "2:",
            "mov eax, 3", "syscall",
            "dec {n}", "jnz 2b",
            "xor {b}, {b}",
            "mov rdx, {s}",
            "movq rax, xmm0", "cmp rax, rdx", "setne cl", "movzx rcx, cl", "add {b}, rcx", "inc rdx",
            "movq rax, xmm1", "cmp rax, rdx", "setne cl", "movzx rcx, cl", "add {b}, rcx", "inc rdx",
            "movq rax, xmm2", "cmp rax, rdx", "setne cl", "movzx rcx, cl", "add {b}, rcx", "inc rdx",
            "movq rax, xmm3", "cmp rax, rdx", "setne cl", "movzx rcx, cl", "add {b}, rcx", "inc rdx",
            "movq rax, xmm4", "cmp rax, rdx", "setne cl", "movzx rcx, cl", "add {b}, rcx", "inc rdx",
            "movq rax, xmm5", "cmp rax, rdx", "setne cl", "movzx rcx, cl", "add {b}, rcx", "inc rdx",
            "movq rax, xmm6", "cmp rax, rdx", "setne cl", "movzx rcx, cl", "add {b}, rcx", "inc rdx",
            "movq rax, xmm7", "cmp rax, rdx", "setne cl", "movzx rcx, cl", "add {b}, rcx",
            "stmxcsr [{mxo}]",
            s = in(reg) seed, n = inout(reg) rounds => _, b = out(reg) bad,
            mxi = in(reg) &mxcsr_in, mxo = in(reg) &mut mx_out,
            out("rax") _, out("rcx") _, out("rdx") _, out("r11") _,
        );
    }
    bad + (mx_out != mxcsr_in) as u64
}

fn tls_check(id: u64, rounds: u64) -> u64 {
    let block: &'static mut [u64; 4] = Box::leak(Box::new([id, !id, 0, 0]));
    block[2] = block.as_ptr() as u64; // self pointer, as x86-64 TLS ABIs use
    if set_fs_base(block.as_ptr() as u64).is_err() { return 1; }
    let mut bad = 0;
    for _ in 0..rounds {
        yield_now();
        let (a, b): (u64, u64);
        unsafe { core::arch::asm!("mov {}, fs:[0]", "mov {}, fs:[8]", out(reg) a, out(reg) b, options(nostack, readonly)); }
        if a != id || b != !id { bad += 1; }
    }
    bad
}

/// AVX: when the OS enabled YMM state, per-thread ymm0-3 contents must survive switches.
fn avx_enabled() -> bool {
    let c: u32;
    unsafe { core::arch::asm!("push rbx", "mov eax, 1", "cpuid", "pop rbx", out("ecx") c, out("eax") _, out("edx") _); }
    if c & (1 << 27) == 0 || c & (1 << 28) == 0 { return false; }
    let x: u32; unsafe { core::arch::asm!("xgetbv", in("ecx") 0, out("eax") x, out("edx") _); }
    x & 6 == 6
}
#[repr(C, align(32))] struct Ymm([u64; 16]);
fn avx_check(seed: u64, rounds: u64) -> u64 {
    let mut inp = Ymm([0; 16]); for (k, v) in inp.0.iter_mut().enumerate() { *v = seed ^ (k as u64 * 0x0101_0101_0101_0101); }
    let mut out = Ymm([0; 16]);
    unsafe {
        core::arch::asm!(
            "vmovdqa ymm0, [{i}]", "vmovdqa ymm1, [{i} + 32]", "vmovdqa ymm2, [{i} + 64]", "vmovdqa ymm3, [{i} + 96]",
            "2:", "mov eax, 3", "syscall", "dec {n}", "jnz 2b",
            "vmovdqa [{o}], ymm0", "vmovdqa [{o} + 32], ymm1", "vmovdqa [{o} + 64], ymm2", "vmovdqa [{o} + 96], ymm3",
            "vzeroupper",
            i = in(reg) inp.0.as_ptr(), o = in(reg) out.0.as_mut_ptr(), n = inout(reg) rounds => _,
            out("rax") _, out("rcx") _, out("r11") _,
        );
    }
    inp.0.iter().zip(out.0.iter()).filter(|(a, b)| a != b).count() as u64
}
static AVX_ERR: AtomicU64 = AtomicU64::new(0);
static PI_WORD: AtomicU32 = AtomicU32::new(0);
static PI_WORD2: AtomicU32 = AtomicU32::new(0);
static DEAD_STAGE: AtomicU32 = AtomicU32::new(0);
static PI_STAGE: AtomicU32 = AtomicU32::new(0);
static LOW_TID: AtomicU64 = AtomicU64::new(0);
static LOW_AFTER: AtomicU32 = AtomicU32::new(99);
static HIGH_GOT: AtomicU32 = AtomicU32::new(0);

fn on_usr1(sig: u32) { if sig == SIGUSR1 { SIG_HITS.fetch_add(1, Ordering::SeqCst); } }

fn main(_args: &str) -> i32 {
    // 1. FPU/SSE + TLS across 8 threads that keep being switched.
    let mut hs = Vec::new();
    for t in 0..8u64 {
        let h = spawn_thread(move || {
            let e = fpu_check(0x1111_0000_0000_0000 * (t + 1), 300);
            FPU_ERR.fetch_add(e, Ordering::SeqCst);
            TLS_ERR.fetch_add(tls_check(0xABC0 + t, 200), Ordering::SeqCst);
            if avx_enabled() { AVX_ERR.fetch_add(avx_check(0xA5A5_0000_0000_0000 + t, 200), Ordering::SeqCst); }
        });
        match h { Ok(h) => hs.push(h), Err(e) => { println!("thread create failed: {}", errname(e)); return 1; } }
    }
    let main_fpu = fpu_check(0x7777_0000_0000_0000, 300);
    for h in hs { h.join(); }
    let fpu = FPU_ERR.load(Ordering::SeqCst) + main_fpu;
    let tls = TLS_ERR.load(Ordering::SeqCst);

    // 2. Caught signal: handler runs once, interrupted context resumes intact.
    let _ = sigaction(SIGUSR1, Some(on_usr1));
    let keep = core::hint::black_box(0x5EED_u64);
    let r = signal(getpid(), SIGUSR1);
    let mut spins = 0; while SIG_HITS.load(Ordering::SeqCst) == 0 && spins < 100 { yield_now(); spins += 1; }
    let caught = r.is_ok() && SIG_HITS.load(Ordering::SeqCst) == 1 && core::hint::black_box(keep) == 0x5EED;

    // 2b. Masked signals stay queued (repeats counted) and arrive once unblocked.
    SIG_HITS.store(0, Ordering::SeqCst);
    let _ = sigprocmask(0, 1 << SIGUSR1);
    for _ in 0..3 { let _ = signal(getpid(), SIGUSR1); }
    for _ in 0..10 { yield_now(); }
    let held = SIG_HITS.load(Ordering::SeqCst) == 0 && sigpending() & (1 << SIGUSR1) != 0;
    let _ = sigprocmask(1, 1 << SIGUSR1);
    let mut spins = 0; while SIG_HITS.load(Ordering::SeqCst) < 3 && spins < 200 { yield_now(); spins += 1; }
    let queued = held && SIG_HITS.load(Ordering::SeqCst) == 3;

    // 2c. Priority inheritance: a background thread holding a PI lock runs at the priority
    // of the interactive thread waiting for it, and drops back after unlocking.
    let low = spawn_thread(|| {
        let _ = set_priority(2); LOW_TID.store(gettid(), Ordering::SeqCst);
        let _ = pi_lock(&PI_WORD); PI_STAGE.store(1, Ordering::SeqCst);
        while PI_STAGE.load(Ordering::SeqCst) < 3 { sleep_ms(5); }
        let _ = pi_unlock(&PI_WORD);
        LOW_AFTER.store(get_priority(0).map(|p| p.0 as u32).unwrap_or(98), Ordering::SeqCst);
    });
    while PI_STAGE.load(Ordering::SeqCst) < 1 { sleep_ms(2); }
    let high = spawn_thread(|| {
        let _ = set_priority(0); PI_STAGE.store(2, Ordering::SeqCst);
        if pi_lock(&PI_WORD).is_ok() { HIGH_GOT.store(1, Ordering::SeqCst); let _ = pi_unlock(&PI_WORD); }
    });
    while PI_STAGE.load(Ordering::SeqCst) < 2 { sleep_ms(2); }
    sleep_ms(30);
    let boosted = get_priority(LOW_TID.load(Ordering::SeqCst));
    PI_STAGE.store(3, Ordering::SeqCst);
    if let Ok(h) = low { h.join(); }
    if let Ok(h) = high { h.join(); }
    let pi = boosted == Ok((0, 2)) && LOW_AFTER.load(Ordering::SeqCst) == 2 && HIGH_GOT.load(Ordering::SeqCst) == 1;
    if !pi { println!("pi: boosted={:?} after={} high_got={}", boosted, LOW_AFTER.load(Ordering::SeqCst), HIGH_GOT.load(Ordering::SeqCst)); }

    // 2d. A thread that exits while holding a PI lock hands it to the waiter (flagged owner-died).
    let holder = spawn_thread(|| {
        let _ = pi_lock(&PI_WORD2); DEAD_STAGE.store(1, Ordering::SeqCst);
        sleep_ms(40); // exits still holding the lock
    });
    while DEAD_STAGE.load(Ordering::SeqCst) < 1 { sleep_ms(2); }
    let got = pi_lock(&PI_WORD2);
    let owner_died = got == Ok(1) && pi_unlock(&PI_WORD2).is_ok();
    if let Ok(h) = holder { h.join(); }
    if !owner_died { println!("pi owner-died: got={:?}", got); }

    // 2e. Priority floor: once dropped, a process cannot claim UI priority (0) again; children inherit it.
    let floor = match fork() {
        Ok(0) => {
            let a = set_priority_floor(1).is_ok();
            let b = set_priority(0).is_err() && set_priority(2).is_ok() && set_priority(1).is_ok();
            let c = match fork() { Ok(0) => exit(if set_priority(0).is_err() { 0 } else { 1 }), Ok(g) => wait(g) == Ok(0), Err(_) => false };
            exit(if a && b && c { 0 } else { 1 })
        }
        Ok(child) => wait(child) == Ok(0),
        Err(_) => false,
    };

    // 3. Uncaught SIGTERM ends a child; its exit code reports the signal. SIGKILL to self is refused.
    let default_ok = match fork() {
        Ok(0) => { loop { sleep_ms(50); } }
        Ok(child) => { sleep_ms(20); signal(child, SIGTERM).is_ok() && wait(child) == Ok(-(SIGTERM as i64)) }
        Err(_) => false,
    };
    let kill_self_refused = signal(getpid(), SIGKILL).is_err();

    let avx = if avx_enabled() { if AVX_ERR.load(Ordering::SeqCst) == 0 { "ok" } else { "ERR" } } else { "unavailable" };
    let ok = fpu == 0 && tls == 0 && avx != "ERR" && caught && queued && pi && owner_died && floor && default_ok && kill_self_refused;
    println!("fpu errors={} avx={} tls errors={} signal caught={} masked+queued={} pi={} default-term={} sigkill-self-refused={} pi-owner-died={} prio-floor={}: {}",
        fpu, avx, tls, caught, queued, pi, default_ok, kill_self_refused, owner_died, floor, if ok { "OK" } else { "FAILED" });
    log(&format!("{} fpu={} avx={} tls={} caught={} queued={} pi={} term={} ownerdied={} floor={}", if ok { "HKOS_M102_OK" } else { "HKOS_M102_ERROR" }, fpu, avx, tls, caught, queued, pi, default_ok, owner_died, floor));
    if ok { 0 } else { 1 }
}
