// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! hkinstall plan    <disk.img> [--model M --serial S]
//! hkinstall install <disk.img> <BOOTX64.EFI> <HKOSKERNEL> <INITRAMFS> --confirm "<phrase>" [--esp-mib N] [--root-mib N]
//! hkinstall verify  <disk.img>
//! Disposable regular image files only. Uses the kernel's installer core for
//! planning/validation/confirmation and publishes the GPT backup-first,
//! primary-last with a flush after each step. Rerun install to resume.
#[allow(dead_code)] #[path = "../../mkliveusb/src/main.rs"] mod live;
use hkos_kernel::{hkfs2, installer::{self as ins, DiskIdentity, Existing, Role}, storage};
use std::{fs::{File, OpenOptions}, io::{Read, Seek, SeekFrom, Write}};
#[cfg(unix)] use std::os::unix::fs::FileExt;
#[cfg(windows)] use std::os::windows::fs::FileExt;

fn file_read_exact_at(f: &File, mut buf: &mut [u8], mut offset: u64) -> std::io::Result<()> {
    #[cfg(unix)] { return f.read_exact_at(buf, offset); }
    #[cfg(windows)] {
        while !buf.is_empty() {
            let n = f.seek_read(buf, offset)?;
            if n == 0 { return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "eof")); }
            buf = &mut buf[n..]; offset += n as u64;
        }
        Ok(())
    }
}
fn file_write_all_at(f: &File, mut buf: &[u8], mut offset: u64) -> std::io::Result<()> {
    #[cfg(unix)] { return f.write_all_at(buf, offset); }
    #[cfg(windows)] {
        while !buf.is_empty() {
            let n = f.seek_write(buf, offset)?;
            if n == 0 { return Err(std::io::Error::new(std::io::ErrorKind::WriteZero, "write zero")); }
            buf = &buf[n..]; offset += n as u64;
        }
        Ok(())
    }
}

fn die(m: impl std::fmt::Display) -> ! { eprintln!("hkinstall: {m}"); std::process::exit(1) }
fn opt(a: &[String], k: &str) -> Option<String> { a.iter().position(|x| x == k).and_then(|i| a.get(i + 1).cloned()) }

fn open(path: &str, write: bool) -> File {
    let m = std::fs::metadata(path).unwrap_or_else(|e| die(format!("{path}: {e}")));
    if !m.file_type().is_file() { die("only regular disposable image files are accepted (no block devices yet)"); }
    OpenOptions::new().read(true).write(write).open(path).unwrap_or_else(|e| die(e))
}
fn read_at(f: &File, lba: u64, n: usize) -> Option<Vec<u8>> { let mut v = vec![0u8; n]; file_read_exact_at(f, &mut v, lba * ins::SECTOR).ok().map(|_| v) }

fn identity(f: &File, a: &[String]) -> DiskIdentity {
    let sectors = f.metadata().unwrap().len() / ins::SECTOR;
    DiskIdentity { model: opt(a, "--model").unwrap_or("Disk image".into()), serial: opt(a, "--serial").unwrap_or_else(|| format!("IMG{:08X}", sectors as u32 ^ 0x484B)), sectors }
}
/// Blank only after a complete zero scan (AGENTS data-loss rule).
fn existing(f: &File, d: &DiskIdentity) -> Existing {
    if let Some(t) = ins::effective_table(&mut |l, n| read_at(f, l, n), d.sectors) { return Existing::Gpt(t); }
    let mut r = f.try_clone().unwrap(); r.seek(SeekFrom::Start(0)).unwrap();
    let mut buf = vec![0u8; 1 << 20];
    loop { let n = r.read(&mut buf).unwrap(); if n == 0 { return Existing::Blank; } if buf[..n].iter().any(|&b| b != 0) { return Existing::Unrecognised; } }
}

struct Window<'a> { f: &'a File, first: u64, blocks: u64 }
impl hkfs2::BlockDev for Window<'_> {
    fn blocks(&self) -> u64 { self.blocks }
    fn read(&mut self, b: u64, buf: &mut hkfs2::Block) -> bool { b < self.blocks && file_read_exact_at(self.f, buf, self.first * ins::SECTOR + b * hkfs2::BS as u64).is_ok() }
    fn write(&mut self, b: u64, buf: &hkfs2::Block) -> bool { b < self.blocks && file_write_all_at(self.f, buf, self.first * ins::SECTOR + b * hkfs2::BS as u64).is_ok() }
    fn flush(&mut self) -> bool { self.f.sync_data().is_ok() }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (cmd, path) = (a.get(1).map(String::as_str).unwrap_or(""), a.get(2).cloned().unwrap_or_else(|| die("usage: see source header")));
    let f = open(&path, cmd == "install");
    let d = identity(&f, &a);
    let ex = existing(&f, &d);
    match cmd {
        "plan" | "install" => {}
        "verify" => { match ex { Existing::Gpt(t) => { for p in &t { println!("{:>10} {:>10} {}", p.first, p.last, p.name); } if !t.iter().any(|p| p.type_guid == storage::HKOS_TYPE_GUID) { die("no HKOS partition"); } let p = t.iter().find(|p| p.type_guid == storage::HKOS_TYPE_GUID).unwrap(); let mut w = Window { f: &f, first: p.first, blocks: (p.last - p.first + 1) * ins::SECTOR / hkfs2::BS as u64 }; if !hkfs2::is_hkfs2(&mut w) { die("HKOS partition not HKFS2"); } let (mut fs, _) = hkfs2::mount(w).unwrap_or_else(|e| die(format!("{e:?}"))); let r = fs.fsck(); if !r.ok() { die(format!("fsck: {:?}", r.errors)); } println!("HKINSTALL_VERIFY_OK partitions={}", t.len()); } _ => die("no valid GPT") } return }
        _ => die("usage: hkinstall plan|install|verify <disk.img> ..."),
    }
    let esp_mib: u64 = opt(&a, "--esp-mib").map(|s| s.parse().unwrap_or_else(|_| die("--esp-mib"))).unwrap_or(512);
    // ESP is built by mkliveusb (fatfs + spec fixes) at exactly its partition length.
    let esp_sectors = (esp_mib * 2048).saturating_sub(2048 + 33);
    let mut plan = ins::suggest_with(&d, &ex, esp_sectors).unwrap_or_else(|e| die(format!("no suggested layout: {e:?}")));
    ins::keep_identities(&mut plan, &ins::entry_ids(&mut |l, n| read_at(&f, l, n), d.sectors));
    if plan.parts.iter().any(|p| p.role == Role::Keep && p.type_guid == ins::ESP_TYPE_GUID) { die("this disk already has an EFI System Partition; sharing it is done by the in-OS installer (adds \\EFI\\HKOS), not by this image tool"); }
    let esp_i = plan.parts.iter().position(|p| p.role == Role::Esp).unwrap();
    let root_i = plan.parts.iter().position(|p| p.role == Role::Root).unwrap();
    let root_first = plan.parts[root_i].first;
    if let Some(r) = opt(&a, "--root-mib") { let s: u64 = r.parse().unwrap_or_else(|_| die("--root-mib")); plan.parts[root_i].last = root_first + s * 2048 - 1; }
    ins::validate(&d, &ex, &plan).unwrap_or_else(|e| die(format!("layout rejected: {e:?}")));
    for l in ins::summary(&d, &ex, &plan) { println!("{l}"); }
    println!("To proceed type exactly: {}", ins::confirmation_phrase(&d));
    if cmd == "plan" { return; }
    if a.len() < 6 { die("install needs BOOTX64.EFI HKOSKERNEL INITRAMFS"); }
    ins::confirm(&d, &opt(&a, "--confirm").unwrap_or_default()).unwrap_or_else(|_| die("confirmation phrase does not match this device; nothing was written"));
    let rd = |p: &str| std::fs::read(p).unwrap_or_else(|e| die(format!("{p}: {e}")));
    let built = live::build(&rd(&a[3]), &rd(&a[4]), &rd(&a[5]), esp_mib).unwrap_or_else(|e| die(e));
    let esp = &built[(2048 * ins::SECTOR) as usize..((2048 + esp_sectors) * ins::SECTOR) as usize];
    let e = &plan.parts[esp_i]; assert_eq!(e.sectors(), esp_sectors);
    file_write_all_at(&f, esp, e.first * ins::SECTOR).unwrap_or_else(|e| die(e)); f.sync_data().unwrap();
    println!("HKINSTALL_STEP esp-written");
    let r = &plan.parts[root_i];
    hkfs2::format(Window { f: &f, first: r.first, blocks: r.sectors() * ins::SECTOR / hkfs2::BS as u64 }).unwrap_or_else(|e| die(format!("format root: {e:?}")));
    println!("HKINSTALL_STEP root-formatted");
    for (i, (lba, b)) in ins::gpt_writes(&d, &plan, crc32fast::hash(esp)).iter().enumerate() {
        file_write_all_at(&f, b, lba * ins::SECTOR).unwrap_or_else(|e| die(e)); f.sync_data().unwrap_or_else(|e| die(e));
        println!("HKINSTALL_STEP gpt-{i}");
    }
    let _ = std::io::stdout().flush();
    println!("HKINSTALL_OK {}", d.describe());
}
