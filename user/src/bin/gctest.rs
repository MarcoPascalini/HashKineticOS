// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
#![no_main]
//! Exercise the generational collector: allocation churn, linked lists,
//! cycles, and pause-time percentiles measured with the system clock.
use hkos_rt::*;
use hkos_gc::{Config, Heap};
entry!(main);
fn main(_: &str) -> i32 {
    let mut h = Heap::new(Config { young_limit: 2000, old_limit: 20000, promote_age: 2, ..Config::default() });
    let list = h.alloc(1, 8); h.root(list);
    let mut pauses: Vec<u64> = Vec::new();
    let t0 = clock_ms();
    for i in 0..60_000u32 {
        let o = h.alloc(2, 32);
        if i % 50 == 0 { let head = h.get_ref(list, 0); h.set_ref(o, 0, head); h.set_ref(list, 0, Some(o)); }
        if i % 7 == 0 { let c = h.alloc(1, 0); h.set_ref(o, 1, Some(c)); h.set_ref(c, 0, Some(o)); } // cycles
        if i % 10_000 == 9_999 { let s = clock_ms(); h.major(); pauses.push(clock_ms() - s); }
    }
    let s = clock_ms(); h.minor(); pauses.push(clock_ms() - s);
    let mut n = 0; let mut cur = h.get_ref(list, 0); while let Some(c) = cur { n += 1; cur = h.get_ref(c, 0); }
    pauses.sort();
    let p = |q: usize| pauses[(pauses.len() - 1) * q / 100];
    let ok = n == 1200;
    println!("gc: {} allocs in {} ms; live={} (young {}, old {}); minor={} major={} promoted={} freed={}",
        h.stats.allocated, clock_ms() - t0, h.len(), h.young_len(), h.old_len(), h.stats.minor, h.stats.major, h.stats.promoted, h.stats.freed);
    println!("gc: list length {} (expected 1200); major pause ms p50={} p90={} max={}: {}", n, p(50), p(90), p(100), if ok { "OK" } else { "FAILED" });
    log(if ok { "HKOS_USER_GC_OK" } else { "HKOS_USER_GC_ERROR" });
    if ok { 0 } else { 1 }
}
