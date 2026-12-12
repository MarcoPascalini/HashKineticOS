// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
#![no_main]
//! M1-03 integration: file cache mappings, writeback, quotas and statistics.
use hkos_rt::*;
entry!(main);
fn main(_: &str) -> i32 {
    let path = "/home/user/m103.bin";
    let h = match open(path, O_WRITE | O_CREATE | O_TRUNC) { Ok(h) => h, Err(e) => { println!("m103 open: {}", errname(e)); return 1; } };
    let original: Vec<u8> = (0..16384).map(|i| (i % 251) as u8).collect();
    if write(h, &original) != Ok(original.len() as u64) { return 1; }
    let a = match mmap_file(h, 0, original.len(), PROT_R | PROT_W) { Ok(a) => a, Err(e) => { println!("m103 mmap_file: {}", errname(e)); return 1; } };
    let p = a as *mut u8; let mut ok = true;
    for i in (0..original.len()).step_by(97) { ok &= unsafe { p.add(i).read() } == original[i]; }
    unsafe { p.write(42); p.add(4096).write(43); }
    ok &= msync(a, original.len()).is_ok();
    ok &= munmap(a, original.len()).is_ok(); let _ = close(h);
    let h = open(path, 0).unwrap(); let mut check = vec![0u8; original.len()]; ok &= read(h, &mut check) == Ok(check.len()); let _ = close(h);
    ok &= check[0] == 42 && check[4096] == 43 && check[8192] == original[8192];
    // Quotas are one-way and survive subsequent mapping attempts in this process.
    ok &= set_memory_quota(1024).is_ok();
    ok &= mmap(1025 * 4096, PROT_R | PROT_W).is_err();
    let small = mmap(4096, PROT_R | PROT_W); ok &= small.is_ok();
    if let Ok(a) = small { unsafe { (a as *mut u8).write(7); } ok &= munmap(a, 4096).is_ok(); }
    // A fully resident, aligned anonymous region is transparently promoted.
    let huge_addr = 0x0000_2000_0000_0000u64; let huge_len = 2 * 1024 * 1024;
    let huge = mmap_at(huge_addr, huge_len, PROT_R | PROT_W);
    ok &= huge == Ok(huge_addr);
    if huge == Ok(huge_addr) {
        for off in (0..huge_len).step_by(4096) { unsafe { ((huge_addr + off as u64) as *mut u8).write((off / 4096) as u8); } }
        let promoted = memory_info(); ok &= !promoted.contains("huge_promoted=0");
        // Partial removal must demote safely without changing adjacent data.
        ok &= munmap(huge_addr, 4096).is_ok();
        for off in (4096..huge_len).step_by(4096) { ok &= unsafe { ((huge_addr + off as u64) as *mut u8).read() } == (off / 4096) as u8; }
        let demoted = memory_info(); ok &= !demoted.contains("huge_demoted=0");
        ok &= munmap(huge_addr + 4096, huge_len - 4096).is_ok();
    }
    let info = memory_info(); println!("m103:\n{}", info);
    ok &= info.contains("working_set_pages=") && info.contains("swap_pages=") && info.contains("cache_pages=") && info.contains("fragmentation_largest_order=") && info.contains("huge_promoted=") && info.contains("disk_swap_capacity=");
    println!("m103: file cache/writeback/quota {}", if ok { "OK" } else { "FAILED" });
    log(if ok { "HKOS_M103_OK" } else { "HKOS_M103_ERROR" });
    if ok { 0 } else { 1 }
}
