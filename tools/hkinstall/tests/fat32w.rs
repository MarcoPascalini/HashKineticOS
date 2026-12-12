// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Shared-ESP writer against real FAT32 tooling: mkfs.fat image with a Windows-like
//! tree, add \EFI\HKOS, then fatfs readback of every file + fsck.fat -n clean.
use hkos_kernel::fat32w::{self, FatError, Part, Vol};
use std::{fs, io::Read, process::Command};

struct Img(Vec<u8>, Option<usize>);
impl Part for Img {
    fn sectors(&self) -> u64 { (self.0.len() / 512) as u64 }
    fn read(&mut self, l: u64, b: &mut [u8]) -> bool { let o = l as usize * 512; if o + b.len() > self.0.len() { return false; } b.copy_from_slice(&self.0[o..o + b.len()]); true }
    fn write(&mut self, l: u64, b: &[u8]) -> bool { if let Some(n) = self.1.as_mut() { if *n == 0 { return false; } *n -= 1; } let o = l as usize * 512; self.0[o..o + b.len()].copy_from_slice(b); true }
    fn flush(&mut self) -> bool { true }
}
fn windows_esp(path: &str) -> Vec<u8> {
    let _ = fs::remove_file(path);
    fs::write(path, vec![0u8; 40 << 20]).unwrap();
    assert!(Command::new("mkfs.fat").args(["-F", "32", "-s", "1", "-n", "SYSTEM", path]).output().unwrap().status.success());
    // mtools (same family as Linux/Windows-compatible tooling) builds the fixture; fatfs 0.3.6 writes LFNs before "." entries.
    let m = |args: &[&str]| assert!(Command::new(args[0]).args(&args[1..]).env("MTOOLS_SKIP_CHECK", "1").output().unwrap().status.success(), "{args:?}");
    for d in ["::/EFI", "::/EFI/Microsoft", "::/EFI/Microsoft/Boot", "::/EFI/Boot"] { m(&["mmd", "-i", path, d]); }
    for (n, b, l) in [("EFI/Microsoft/Boot/bootmgfw.efi", 0x4Du8, 1_500_000usize), ("EFI/Microsoft/Boot/BCD", 0x42, 32768), ("EFI/Boot/bootx64.efi", 0x58, 1_500_000)] {
        let t = format!("{path}.src"); fs::write(&t, vec![b; l]).unwrap(); m(&["mcopy", "-i", path, &t, &format!("::/{n}")]); let _ = fs::remove_file(t); }
    fs::read(path).unwrap()
}
fn fsck(path: &str) -> bool { Command::new("fsck.fat").args(["-n", path]).output().map(|o| o.status.success()).unwrap_or(false) }
fn read_all(path: &str, name: &str) -> Vec<u8> { let f = fs::File::open(path).unwrap(); let fsys = fatfs::FileSystem::new(f, fatfs::FsOptions::new()).unwrap(); let mut v = Vec::new(); fsys.root_dir().open_file(name).unwrap().read_to_end(&mut v).unwrap(); v }

#[test] fn adds_hkos_beside_windows_and_stays_fsck_clean() {
    let path = "/tmp/hkos-fat32w-test.img"; let mut img = Img(windows_esp(path), None);
    let before = img.0.clone();
    let v = Vol::open(&mut img).unwrap();
    let k: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
    let files: [(&str, &[u8]); 4] = [("BOOTX64.EFI", &[7u8; 45000]), ("KERNEL.ELF", &k), ("INITRD.TAR", &[9u8; 700_000]), ("EMPTY.TXT", &[])];
    fat32w::add_dir(&mut img, &v, "EFI", "HKOS", &files).unwrap();
    fs::write(path, &img.0).unwrap();
    assert!(fsck(path), "fsck.fat must accept the shared ESP");
    assert_eq!(read_all(path, "EFI/HKOS/KERNEL.ELF"), k);
    assert_eq!(read_all(path, "EFI/HKOS/BOOTX64.EFI"), vec![7u8; 45000]);
    assert_eq!(read_all(path, "EFI/Microsoft/Boot/bootmgfw.efi"), vec![0x4D; 1_500_000]);
    assert_eq!(read_all(path, "EFI/Boot/bootx64.efi"), vec![0x58; 1_500_000]);
    assert_eq!(v.read_file(&mut img, "EFI/HKOS/KERNEL.ELF", 32 << 20).unwrap(), k);
    // Only free clusters, FAT entries for them, one dir slot and FSInfo changed: every byte of the old files is identical.
    for name in ["EFI/Microsoft/Boot/BCD"] { let mut i2 = Img(before.clone(), None); let v2 = Vol::open(&mut i2).unwrap(); assert_eq!(v2.read_file(&mut i2, name, 1 << 20).unwrap(), v.read_file(&mut img, name, 1 << 20).unwrap()); }
    // Second install is refused rather than overwriting.
    assert_eq!(fat32w::add_dir(&mut img, &v, "EFI", "HKOS", &files), Err(FatError::Exists));
}
#[test] fn refuses_dirty_and_never_damages_on_interruption() {
    let path = "/tmp/hkos-fat32w-cut.img"; let base = windows_esp(path);
    let k = vec![3u8; 600_000]; let files: [(&str, &[u8]); 2] = [("BOOTX64.EFI", &[1u8; 40000]), ("KERNEL.ELF", &k)];
    // Dirty volume (Windows crashed / fast-startup without clean flag): refuse.
    let mut d = Img(base.clone(), None); let v = Vol::open(&mut d).unwrap();
    let fat1 = 512 * u16::from_le_bytes([base[14], base[15]]) as usize + 4; d.0[fat1 + 3] &= !0x08;
    assert_eq!(fat32w::add_dir(&mut d, &v, "EFI", "HKOS", &files), Err(FatError::Dirty));
    let mut total = Img(base.clone(), Some(usize::MAX)); fat32w::add_dir(&mut total, &v, "EFI", "HKOS", &files).unwrap();
    let writes = usize::MAX - total.1.unwrap();
    for cut in (0..writes).step_by((writes / 60).max(1)).chain(writes.saturating_sub(6)..writes) {
        let mut m = Img(base.clone(), Some(cut)); let r = fat32w::add_dir(&mut m, &v, "EFI", "HKOS", &files); assert!(r.is_err() || cut == writes - 1, "cut {cut}: {r:?}");
        if cut < writes - 1 { let p3 = format!("/tmp/hkos-fat32w-fsck-{cut}.img"); fs::write(&p3, &m.0).unwrap(); let out = Command::new("fsck.fat").args(["-n", &p3]).output().unwrap(); let t = String::from_utf8_lossy(&out.stdout); assert!(!t.contains("bootmgfw") && !t.contains("Microsoft"), "cut {cut} touched Windows files: {t}"); let _ = fs::remove_file(p3); }
        let p2 = format!("/tmp/hkos-fat32w-cut-{cut}.img"); fs::write(&p2, &m.0).unwrap();
        assert_eq!(read_all(&p2, "EFI/Microsoft/Boot/bootmgfw.efi"), vec![0x4D; 1_500_000], "cut {cut}");
        let committed = m.0 != base && v.lookup(&mut m, "EFI/HKOS").is_ok();
        if committed { assert_eq!(read_all(&p2, "EFI/HKOS/KERNEL.ELF"), k); }
        let _ = fs::remove_file(&p2);
    }
}
