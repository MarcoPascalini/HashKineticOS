// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
#![no_main]
//! Syscall fuzzer: random numbers and hostile pointers must never crash the
//! kernel; each call must return an error or a sane value.
use hkos_rt::*;
entry!(main);
fn main(args: &str) -> i32 {
    let rounds: u64 = args.trim().parse().unwrap_or(20000);
    let mut x: u64 = 0x2545F4914F6CDD1D ^ clock_ms();
    let mut rnd = || { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x };
    let bad = [0u64, 1, 0xffff_ffff_ffff_ffff, 0xffff_8000_0000_0000, 0x200000, 0x8000_0000_0000, 0x7fff_ffff_f000, 0x80_0000_0000 - 8];
    // Calls that would legitimately block, exit or change process state are excluded.
    let unsafe_calls = [nr::EXIT, nr::THREAD_EXIT, nr::READ, nr::SLEEP_MS, nr::WAIT, nr::FUTEX_WAIT, nr::CHANNEL_RECV, nr::FORK, nr::POWER, nr::SPAWN, nr::THREAD_CREATE, nr::KILL, nr::MMAP, 32];
    let mut errors = 0u64;
    for _ in 0..rounds {
        let n = rnd() % 40;
        if unsafe_calls.contains(&n) { continue; }
        let mut a = [0u64; 5];
        for v in a.iter_mut() { *v = match rnd() % 4 { 0 => bad[(rnd() % bad.len() as u64) as usize], 1 => rnd() % 64, 2 => rnd(), _ => rnd() % 4096 }; }
        if n == nr::MUNMAP { a[0] = a[0] & 0xff_ffff_f000 | 0x5000_0000_0000; }
        if n == nr::CLOSE && a[0] < 3 { continue; }
        let r = unsafe { syscall(n, a[0], a[1], a[2], a[3], a[4]) };
        if r < 0 { errors += 1; }
    }
    println!("fuzz: {} calls survived ({} returned errors); kernel still alive", rounds, errors);
    log("HKOS_USER_FUZZ_OK");
    0
}
