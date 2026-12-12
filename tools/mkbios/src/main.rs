// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Builds a legacy-BIOS bootable raw disk image:
//!   LBA 0      MBR (stage 1) + one partition (type 0xDA) covering the payload
//!   LBA 1..64  stage 2/3 loader with a patched header
//!   LBA 128..  kernel ELF, then the initramfs (each 4 KiB aligned)
//! usage: mkbios <hkos-bios elf> <kernel elf> <initramfs> <out.img>
use std::{env, fs, process::exit};

const BASE: u64 = 0x7c00;
const LOADER_BYTES: usize = 512 + 64 * 512;

fn flatten(elf: &[u8]) -> Result<Vec<u8>, String> {
    if elf.len() < 64 || &elf[..4] != b"\x7fELF" { return Err("loader is not an ELF file".into()); }
    let u16a = |o: usize| u16::from_le_bytes([elf[o], elf[o + 1]]) as usize;
    let u64a = |o: usize| u64::from_le_bytes(elf[o..o + 8].try_into().unwrap());
    let (phoff, count) = (u64a(32) as usize, u16a(56));
    let mut out = vec![0u8; LOADER_BYTES];
    for i in 0..count {
        let p = phoff + i * 56;
        if u32::from_le_bytes(elf[p..p + 4].try_into().unwrap()) != 1 { continue; }
        let (off, paddr, filesz) = (u64a(p + 8) as usize, u64a(p + 24), u64a(p + 32) as usize);
        if filesz == 0 || paddr < BASE { continue; } // bss, or the ELF header segment
        let at = (paddr - BASE) as usize;
        if at + filesz > LOADER_BYTES { return Err(format!("loader segment at {paddr:#x} ({filesz} bytes) exceeds 32 KiB stage 2")); }
        out[at..at + filesz].copy_from_slice(&elf[off..off + filesz]);
    }
    Ok(out)
}

fn main() {
    let a: Vec<String> = env::args().collect();
    // `--flat <elf> <out>`: just stage 1 + stage 2 (HKBIOS.BIN), for the live USB / in-OS installer.
    if a.len() == 4 && a[1] == "--flat" {
        let elf = fs::read(&a[2]).unwrap_or_else(|e| { eprintln!("mkbios: {e}"); exit(1) });
        let img = flatten(&elf).unwrap_or_else(|e| { eprintln!("mkbios: {e}"); exit(1) });
        if &img[0x200..0x208] != b"HKBIOS01" || img[440..512].iter().any(|&b| b != 0) { eprintln!("mkbios: bad loader layout"); exit(1); }
        fs::write(&a[3], &img).unwrap_or_else(|e| { eprintln!("mkbios: {e}"); exit(1) }); println!("mkbios: flat loader {} ({} bytes)", a[3], img.len()); return;
    }
    if a.len() != 5 { eprintln!("usage: mkbios <hkos-bios elf> <kernel elf> <initramfs> <out.img>"); exit(2); }
    let read = |p: &str| fs::read(p).unwrap_or_else(|e| { eprintln!("mkbios: cannot read {p}: {e}"); exit(1) });
    let (loader, kernel, initrd) = (read(&a[1]), read(&a[2]), read(&a[3]));
    let mut img = flatten(&loader).unwrap_or_else(|e| { eprintln!("mkbios: {e}"); exit(1) });
    if &img[0x200..0x208] != b"HKBIOS01" { eprintln!("mkbios: loader header not found at 0x7e00"); exit(1); }
    if img[440..512].iter().any(|&b| b != 0) { eprintln!("mkbios: stage 1 overlaps the partition table"); exit(1); }
    let secs = |n: usize| ((n + 511) / 512) as u32;
    let kernel_lba = 128u32; let ks = secs(kernel.len());
    let initrd_lba = (kernel_lba + ks + 7) & !7; let is = secs(initrd.len());
    let total = ((initrd_lba + is + 2047) & !2047).max(8192); // 1 MiB multiple, at least 4 MiB
    for (i, v) in [kernel_lba, ks, initrd_lba, is, kernel.len() as u32, initrd.len() as u32].iter().enumerate() {
        img[0x208 + i * 4..0x20c + i * 4].copy_from_slice(&v.to_le_bytes());
    }
    let pe = &mut img[446..462];
    pe.copy_from_slice(&[0x80, 0xfe, 0xff, 0xff, 0xda, 0xfe, 0xff, 0xff, 0, 0, 0, 0, 0, 0, 0, 0]);
    pe[8..12].copy_from_slice(&1u32.to_le_bytes()); pe[12..16].copy_from_slice(&(total - 1).to_le_bytes());
    img[510] = 0x55; img[511] = 0xaa;
    img.resize(kernel_lba as usize * 512, 0);
    img.extend_from_slice(&kernel); img.resize(initrd_lba as usize * 512, 0);
    img.extend_from_slice(&initrd); img.resize(total as usize * 512, 0);
    fs::write(&a[4], &img).unwrap_or_else(|e| { eprintln!("mkbios: cannot write {}: {e}", a[4]); exit(1) });
    println!("mkbios: wrote {} ({} MiB): kernel {} bytes at LBA {}, initramfs {} bytes at LBA {}", a[4], img.len() >> 20, kernel.len(), kernel_lba, initrd.len(), initrd_lba);
}
