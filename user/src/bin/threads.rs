// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
#![no_main]
//! Thread + futex mutex stress: N threads increment a shared counter.
use hkos_rt::*;
use core::sync::atomic::{AtomicU64, Ordering};
entry!(main);
static COUNTER: Mutex<u64> = Mutex::new(0);
static ATOMIC: AtomicU64 = AtomicU64::new(0);
fn main(args: &str) -> i32 {
    let n: u64 = args.trim().parse().unwrap_or(8);
    let per = 5000u64;
    let t0 = clock_ms();
    let mut hs = Vec::new();
    for _ in 0..n { match spawn_thread(move || { for _ in 0..per { *COUNTER.lock() += 1; ATOMIC.fetch_add(1, Ordering::Relaxed); } }) { Ok(h) => hs.push(h), Err(e) => { println!("thread create failed: {}", errname(e)); return 1; } } }
    for h in hs { h.join(); }
    let got = *COUNTER.lock();
    let ok = got == n * per && ATOMIC.load(Ordering::Relaxed) == n * per;
    println!("{} threads x {} increments -> mutex={} atomic={} in {} ms: {}", n, per, got, ATOMIC.load(Ordering::Relaxed), clock_ms() - t0, if ok { "OK" } else { "FAILED" });
    log(if ok { "HKOS_USER_THREADS_OK" } else { "HKOS_USER_THREADS_ERROR" });
    if ok { 0 } else { 1 }
}
