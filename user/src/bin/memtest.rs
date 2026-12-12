// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
#![no_main]
//! Demand paging, munmap and leak check through sysinfo.
use hkos_rt::*;
entry!(main);
fn main(_: &str) -> i32 {
    let before = sysinfo().free_pages;
    let len = 8 << 20;
    let a = match mmap(len, PROT_R | PROT_W) { Ok(a) => a, Err(e) => { println!("mmap: {}", errname(e)); return 1; } };
    let mid = sysinfo().free_pages;
    let p = a as *mut u8;
    for i in (0..len).step_by(4096) { unsafe { p.add(i).write((i / 4096) as u8); } }
    let touched = sysinfo().free_pages;
    let mut ok = (0..len).step_by(4096).all(|i| unsafe { p.add(i).read() } == (i / 4096) as u8);
    ok &= mmap(4096, PROT_R | PROT_W | PROT_X).is_err(); // W^X refused
    let _ = munmap(a, len);
    let after = sysinfo().free_pages;
    println!("memtest: mmap 8 MiB reserved {} pages up front (demand paging), touching used {}, after munmap {} of {} recovered",
        before.saturating_sub(mid), mid.saturating_sub(touched), after.saturating_sub(touched), mid.saturating_sub(touched));
    ok &= before.saturating_sub(mid) < 4 && mid.saturating_sub(touched) >= 2048 && after + 8 >= before;
    println!("memtest: {}", if ok { "OK" } else { "FAILED" });
    log(if ok { "HKOS_USER_MEMORY_OK" } else { "HKOS_USER_MEMORY_ERROR" });
    if ok { 0 } else { 1 }
}
