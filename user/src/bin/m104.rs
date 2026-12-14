// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
#![no_main]
//! M1-04 integration: mode enforcement, quotas, content index and read-only fsck.
use hkos_rt::*;
entry!(main);

fn used_quota() -> Option<u64> {
    quota().split_whitespace().find_map(|field| field.strip_prefix("used=")?.parse().ok())
}
fn quota_regression() -> bool {
    let path = "/home/user/quota-regression.bin";
    let Ok(fd) = open(path, O_WRITE | O_CREATE | O_TRUNC) else { return false; };
    let Some(base) = used_quota() else { let _ = close(fd); return false; };
    let bytes = [0x51u8; 4096];
    let mut ok = write(fd, &bytes) == Ok(4096) && used_quota() == Some(base + 4096);
    let _ = close(fd);
    // An overwrite endpoint is not a new logical file size.
    if let Ok(fd) = open(path, O_WRITE) {
        ok &= write(fd, b"x") == Ok(1) && used_quota() == Some(base + 4096);
        let _ = close(fd);
    } else { ok = false; }
    if let Ok(fd) = open(path, O_WRITE | O_TRUNC) {
        ok &= used_quota() == Some(base);
        ok &= write(fd, &bytes) == Ok(4096) && used_quota() == Some(base + 4096);
        let _ = close(fd);
    } else { ok = false; }
    if let Ok(fd) = open(path, O_WRITE | O_TRUNC) { let _ = close(fd); } else { ok = false; }
    ok &= used_quota() == Some(base);
    println!("HKOS_QUOTA_SHRINK_REGRESSION_OK {}", ok);
    ok
}

fn main(_: &str) -> i32 {
    let path = "/home/user/m104.txt";
    let mut ok = quota_regression();
    ok &= write_file(path, b"HKOS M1-04 m104needle\n", false).is_ok();
    ok &= chmod(path, 0o000).is_ok();
    ok &= matches!(open(path, 0), Err(-1));
    ok &= matches!(open(path, O_WRITE), Err(-1));
    ok &= index_search("m104needle").map(|s| !s.contains(path)).unwrap_or(false);
    ok &= chmod(path, 0o600).is_ok();
    ok &= read_file(path).map(|d| d == b"HKOS M1-04 m104needle\n").unwrap_or(false);
    let st = stat(path).unwrap_or_default();
    ok &= st.contains("mode=600") && st.contains("uid=1000");
    ok &= index_search("m104needle").map(|s| s.contains(path)).unwrap_or(false);
    if stat("/mnt/disk0p1/README.TXT").is_ok() { ok &= matches!(open("/mnt/disk0p1/README.TXT", O_WRITE), Err(-1)); }
    let q = quota();
    let expected = (sysinfo().total_pages.saturating_mul(4096).saturating_mul(3) / 4).clamp(64 * 1024 * 1024, 16 * 1024 * 1024 * 1024);
    let quota_ok = q.split_whitespace().any(|f| f == "uid=1000") && q.split_whitespace().find_map(|f| f.strip_prefix("quota=")?.parse::<u64>().ok()) == Some(expected);
    println!("HKOS_M104_QUOTA_POLICY ok={} expected={} actual={}", quota_ok, expected, q.trim());
    ok &= quota_ok;
    let check = fsck();
    print!("{}", check);
    ok &= check.contains("no mounted") || check.contains("HKOS_FSCK_OK");
    if check.contains("HKOS_FSCK_OK") {
        // The development session is uid 1000, not a system administrator.
        ok &= snapshot_create() == Err(-1) && snapshot_restore(1) == Err(-1);
    }
    println!("HKOS_M104_OK permissions={} quota={} index={} fsck={}", ok, q.contains("used="), st.contains("mode=600"), check.contains("HKOS_FSCK_OK") || check.contains("no mounted"));
    if ok { 0 } else { 1 }
}
