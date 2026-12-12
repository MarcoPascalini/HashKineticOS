// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
#![no_main]
//! Real-syscall regressions for permissions and failed handle publication.
use hkos_rt::*;
entry!(main);
fn main(_: &str) -> i32 {
    let mut ok = true;
    for _ in 0..512 { ok &= unsafe { syscall(nr::CHANNEL_CREATE, 0, 0, 0, 0, 0) } == -14; }
    if let Ok(addr) = mmap(4096, PROT_R | PROT_W) {
        ok &= unsafe { syscall(nr::CHANNEL_CREATE, addr + 4088, 0, 0, 0, 0) } == -14;
        ok &= munmap(addr, 4096).is_ok();
    } else { ok = false; }
    if let Ok((a, b)) = channel() {
        ok &= send(a, b"still usable").is_ok(); let mut buf = [0u8; 16];
        ok &= recv(b, &mut buf, 1000) == Ok(12) && &buf[..12] == b"still usable";
        let _ = close(a); let _ = close(b);
    } else { ok = false; }
    println!("HKOS_CHANNEL_ROLLBACK_OK {}", ok);
    let path = "/home/user/safety-search.txt";
    let mut permissions = write_file(path, b"safetyneedle", false).is_ok();
    permissions &= index_search("safetyneedle").map(|s| s.contains(path)).unwrap_or(false);
    permissions &= chmod(path, 0).is_ok();
    permissions &= index_search("safetyneedle").map(|s| !s.contains(path)).unwrap_or(false);
    permissions &= chmod(path, 0o600).is_ok();
    permissions &= index_search("safetyneedle").map(|s| s.contains(path)).unwrap_or(false);
    permissions &= power(0) == -1 && power(1) == -1 && power(7) == -22;
    permissions &= snapshot_create() == Err(-1) && snapshot_restore(1) == Err(-1);
    let mut output = [0u8; 16];
    permissions &= unsafe { syscall(65, 1, output.as_mut_ptr() as u64, output.len() as u64, 0, 0) } == -1;
    println!("HKOS_CALLER_PERMISSIONS_OK {}", permissions);
    let mapped = "/home/user/safety-map.bin";
    let mut mapping = write_file(mapped, &[0u8; 4096], false).is_ok();
    if let Ok(fd) = open(mapped, O_WRITE) {
        if let Ok(addr) = mmap_file(fd, 0, 4096, PROT_R | PROT_W) {
            unsafe { core::ptr::write_volatile(addr as *mut u8, 0x5a); }
            mapping &= msync(addr, 4096).is_ok();
            mapping &= read_file(mapped).map(|b| b.first() == Some(&0x5a)).unwrap_or(false);
            mapping &= munmap(addr, 4096).is_ok();
        } else { mapping = false; }
        let _ = close(fd);
    } else { mapping = false; }
    println!("HKOS_MAPPED_WRITEBACK_OK {}", mapping);
    if ok && permissions && mapping { 0 } else { 1 }
}