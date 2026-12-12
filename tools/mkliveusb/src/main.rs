// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! mkliveusb <BOOTX64.EFI> <HKOSKERNEL> <INITRAMFS> <out.img> [size_mib] [HKBIOS.BIN]
//! With HKBIOS.BIN the image is hybrid: also a GPT BIOS boot partition + MBR boot code
//! (legacy BIOS PCs), and HKBIOS.BIN is kept on the ESP for the in-OS installer.
//! Raw image: protective MBR, primary+backup GPT, one EFI System Partition (FAT32)
//! holding \EFI\BOOT\BOOTX64.EFI, \HKOSKERNEL, \INITRAMFS. Standard layout so
//! fdisk/gdisk/Windows Disk Management and every UEFI firmware recognise it.
use std::io::{Cursor, Read, Write};

const SECTOR: u64 = 512;
const ESP_GUID: [u8; 16] = guid(0xC12A7328, 0xF81F, 0x11D2, [0xBA, 0x4B, 0x00, 0xA0, 0xC9, 0x3E, 0xC9, 0x3B]);

const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> [u8; 16] {
    let a = a.to_le_bytes(); let b = b.to_le_bytes(); let c = c.to_le_bytes();
    [a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]
}
/// Deterministic GUIDs (derived from content hash) keep builds reproducible.
fn derived_guid(seed: u32, salt: u32) -> [u8; 16] {
    let mut g = [0u8; 16];
    for i in 0..4 { let mut h = crc32fast::Hasher::new(); h.update(&seed.to_le_bytes()); h.update(&salt.to_le_bytes()); h.update(&[i as u8]); g[i * 4..i * 4 + 4].copy_from_slice(&h.finalize().to_le_bytes()); }
    g[7] = (g[7] & 0x0F) | 0x40; g[8] = (g[8] & 0x3F) | 0x80; g
}

pub fn build(efi: &[u8], kernel: &[u8], initrd: &[u8], size_mib: u64) -> Result<Vec<u8>, String> { build_hybrid(efi, kernel, initrd, size_mib, None) }
pub fn build_hybrid(efi: &[u8], kernel: &[u8], initrd: &[u8], size_mib: u64, bios: Option<&[u8]>) -> Result<Vec<u8>, String> {
    use hkos_kernel::installer as ins;
    let total = size_mib * 1024 * 1024 / SECTOR;
    let bios_first = if bios.is_some() { (total - 34 - ins::BIOS_BOOT_SECTORS + 1) & !2047 } else { 0 };
    let first = 2048u64; let last = if bios.is_some() { bios_first - 2048 - 1 } else { total - 34 };
    let payload = (efi.len() + kernel.len() + initrd.len()) as u64;
    let part_bytes = (last - first + 1) * SECTOR;
    if payload + 4 * 1024 * 1024 > part_bytes { return Err(format!("image too small: payload {} bytes, partition {} bytes", payload, part_bytes)); }
    let mut img = vec![0u8; (total * SECTOR) as usize];
    // FAT32 inside the partition.
    let mut part = Cursor::new(vec![0u8; part_bytes as usize]);
    fatfs::format_volume(&mut part, fatfs::FormatVolumeOptions::new().fat_type(fatfs::FatType::Fat32).volume_label(*b"HKOS LIVE  ").volume_id(0x484B4F53))
        .map_err(|e| format!("format: {e}"))?;
    {
        let fs = fatfs::FileSystem::new(&mut part, fatfs::FsOptions::new()).map_err(|e| format!("mount: {e}"))?;
        {
        let root = fs.root_dir();
        let boot = root.create_dir("EFI").and_then(|d| d.create_dir("BOOT")).map_err(|e| format!("mkdir: {e}"))?;
        boot.create_file("BOOTX64.EFI").and_then(|mut f| f.write_all(efi)).map_err(|e| format!("write efi: {e}"))?;
        root.create_file("HKOSKERNEL").and_then(|mut f| f.write_all(kernel)).map_err(|e| format!("write kernel: {e}"))?;
        root.create_file("INITRAMFS").and_then(|mut f| f.write_all(initrd)).map_err(|e| format!("write initramfs: {e}"))?;
        if let Some(b) = bios { root.create_file("HKBIOS.BIN").and_then(|mut f| f.write_all(b)).map_err(|e| format!("write bios: {e}"))?; }
        // Read back and compare before publishing.
        for (path, want) in [("EFI/BOOT/BOOTX64.EFI", efi), ("HKOSKERNEL", kernel), ("INITRAMFS", initrd)] {
            let mut got = Vec::new(); root.open_file(path).and_then(|mut f| f.read_to_end(&mut got)).map_err(|e| format!("readback {path}: {e}"))?;
            if got != want { return Err(format!("readback mismatch: {path}")); }
        }
        }
        fs.unmount().map_err(|e| format!("unmount: {e}"))?;
    }
    let mut part = part.into_inner();
    fix_dot_entries(&mut part)?;
    img[(first * SECTOR) as usize..((last + 1) * SECTOR) as usize].copy_from_slice(&part);
    // Protective MBR.
    let m = &mut img[446..462];
    m[4] = 0xEE; m[1] = 0; m[2] = 2; m[3] = 0; m[5] = 0xFF; m[6] = 0xFF; m[7] = 0xFF;
    m[8..12].copy_from_slice(&1u32.to_le_bytes()); m[12..16].copy_from_slice(&((total - 1).min(u32::MAX as u64) as u32).to_le_bytes());
    img[510] = 0x55; img[511] = 0xAA;
    // Partition entry array (128 x 128 bytes).
    let seed = crc32fast::hash(kernel) ^ crc32fast::hash(initrd);
    let mut entries = vec![0u8; 128 * 128];
    entries[0..16].copy_from_slice(&ESP_GUID); entries[16..32].copy_from_slice(&derived_guid(seed, 2));
    entries[32..40].copy_from_slice(&first.to_le_bytes()); entries[40..48].copy_from_slice(&last.to_le_bytes());
    for (i, c) in "HKOS EFI System".encode_utf16().enumerate() { entries[56 + i * 2..58 + i * 2].copy_from_slice(&c.to_le_bytes()); }
    if let Some(b) = bios {
        let bios_last = bios_first + ins::BIOS_BOOT_SECTORS - 1;
        let (code, part) = ins::bios_image(b, kernel, initrd, bios_first, ins::BIOS_BOOT_SECTORS).ok_or("BIOS payload does not fit the BIOS boot partition")?;
        img[..440].copy_from_slice(&code);
        img[(bios_first * SECTOR) as usize..(bios_first * SECTOR) as usize + part.len()].copy_from_slice(&part);
        let e = &mut entries[128..256];
        e[0..16].copy_from_slice(&ins::BIOS_TYPE_GUID); e[16..32].copy_from_slice(&derived_guid(seed, 3));
        e[32..40].copy_from_slice(&bios_first.to_le_bytes()); e[40..48].copy_from_slice(&bios_last.to_le_bytes());
        for (i, c) in "BIOS boot partition".encode_utf16().enumerate() { e[56 + i * 2..58 + i * 2].copy_from_slice(&c.to_le_bytes()); }
    }
    let ecrc = crc32fast::hash(&entries);
    let disk_guid = derived_guid(seed, 1);
    let header = |my: u64, alt: u64, ent: u64| {
        let mut h = vec![0u8; 92];
        h[0..8].copy_from_slice(b"EFI PART"); h[8..12].copy_from_slice(&0x0001_0000u32.to_le_bytes()); h[12..16].copy_from_slice(&92u32.to_le_bytes());
        h[24..32].copy_from_slice(&my.to_le_bytes()); h[32..40].copy_from_slice(&alt.to_le_bytes());
        h[40..48].copy_from_slice(&34u64.to_le_bytes()); h[48..56].copy_from_slice(&(total - 34).to_le_bytes());
        h[56..72].copy_from_slice(&disk_guid); h[72..80].copy_from_slice(&ent.to_le_bytes());
        h[80..84].copy_from_slice(&128u32.to_le_bytes()); h[84..88].copy_from_slice(&128u32.to_le_bytes()); h[88..92].copy_from_slice(&ecrc.to_le_bytes());
        let c = crc32fast::hash(&h); h[16..20].copy_from_slice(&c.to_le_bytes()); h
    };
    let put = |img: &mut Vec<u8>, lba: u64, d: &[u8]| img[(lba * SECTOR) as usize..(lba * SECTOR) as usize + d.len()].copy_from_slice(d);
    put(&mut img, 1, &header(1, total - 1, 2)); put(&mut img, 2, &entries);
    put(&mut img, total - 33, &entries); put(&mut img, total - 1, &header(total - 1, 1, total - 33));
    Ok(img)
}

/// fatfs 0.3.6 emits long-name entries before "." and ".." and points ".." of
/// first-level directories at the root cluster; fsck.fat and strict firmware
/// reject that. Rewrite each directory's first slots to the FAT spec layout.
fn fix_dot_entries(v: &mut [u8]) -> Result<(), String> {
    let u16le = |v: &[u8], o: usize| u16::from_le_bytes([v[o], v[o + 1]]) as usize;
    let bps = u16le(v, 11); let spc = v[13] as usize; let res = u16le(v, 14); let nf = v[16] as usize;
    let fatsz = u32::from_le_bytes(v[36..40].try_into().unwrap()) as usize; let rootc = u32::from_le_bytes(v[44..48].try_into().unwrap()) as usize;
    let data = (res + nf * fatsz) * bps; let cs = spc * bps;
    let off = |c: usize| data + (c - 2) * cs;
    let mut stack = vec![(rootc, true)];
    while let Some((c, is_root)) = stack.pop() {
        let base = off(c);
        if !is_root {
            let d = &mut v[base..base + cs];
            let mut ents: Vec<[u8; 32]> = (0..cs / 32).map(|i| d[i * 32..i * 32 + 32].try_into().unwrap()).collect();
            let take = |ents: &mut Vec<[u8; 32]>, name: &[u8; 11]| -> Option<[u8; 32]> {
                let i = ents.iter().position(|e| &e[0..11] == name && e[11] & 0x10 != 0)?;
                if i > 0 && ents[i - 1][11] == 0x0F { ents.remove(i - 1); return Some(ents.remove(i - 1)); }
                Some(ents.remove(i))
            };
            let dot = take(&mut ents, b".          ").ok_or("missing . entry")?;
            let mut dotdot = take(&mut ents, b"..         ").ok_or("missing .. entry")?;
            let parent = (u16le(&dotdot, 20) << 16) | u16le(&dotdot, 26);
            if parent == rootc { dotdot[20..22].fill(0); dotdot[26..28].fill(0); }
            ents.insert(0, dotdot); ents.insert(0, dot);
            while ents.len() < cs / 32 { ents.push([0u8; 32]); }
            for (i, e) in ents.iter().enumerate() { d[i * 32..i * 32 + 32].copy_from_slice(e); }
        }
        for i in 0..cs / 32 {
            let e = &v[base + i * 32..base + i * 32 + 32];
            if e[0] == 0 { break; }
            if e[0] == 0xE5 || e[11] == 0x0F || e[11] & 0x10 == 0 || e[0] == b'.' { continue; }
            stack.push(((u16le(e, 20) << 16) | u16le(e, 26), false));
        }
    }
    Ok(())
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 5 { eprintln!("usage: mkliveusb <BOOTX64.EFI> <HKOSKERNEL> <INITRAMFS> <out.img> [size_mib=128]"); std::process::exit(2); }
    let rd = |p: &str| std::fs::read(p).unwrap_or_else(|e| { eprintln!("read {p}: {e}"); std::process::exit(1) });
    let bios = a.get(6).map(|p| rd(p));
    let size = a.get(5).and_then(|s| s.parse().ok()).unwrap_or(if bios.is_some() { 192 } else { 128 });
    let img = build_hybrid(&rd(&a[1]), &rd(&a[2]), &rd(&a[3]), size, bios.as_deref()).unwrap_or_else(|e| { eprintln!("mkliveusb: {e}"); std::process::exit(1) });
    // Write beside the destination, then rename: never leave a half-written image under the final name.
    let tmp = format!("{}.partial", a[4]);
    let mut f = std::fs::File::create(&tmp).expect("create"); f.write_all(&img).expect("write"); f.sync_all().expect("sync"); drop(f);
    std::fs::rename(&tmp, &a[4]).expect("rename");
    println!("live USB image: {} ({} MiB)", a[4], size);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn gpt_and_files_valid() {
        let img = build(b"efi", &[7u8; 5000], &[9u8; 3000], 64).unwrap();
        assert_eq!(&img[510..512], &[0x55, 0xAA]); assert_eq!(img[450], 0xEE);
        let h = &img[512..604]; assert_eq!(&h[0..8], b"EFI PART");
        let mut z = h.to_vec(); z[16..20].fill(0); assert_eq!(crc32fast::hash(&z).to_le_bytes(), h[16..20]);
        let total = img.len() / 512; assert_eq!(&img[(total - 1) * 512..(total - 1) * 512 + 8], b"EFI PART");
        let part = &img[2048 * 512..(total - 33) * 512];
        let mut c = Cursor::new(part.to_vec()); let fs = fatfs::FileSystem::new(&mut c, fatfs::FsOptions::new()).unwrap();
        assert_eq!(fs.fat_type(), fatfs::FatType::Fat32);
        let mut k = Vec::new(); fs.root_dir().open_file("HKOSKERNEL").unwrap().read_to_end(&mut k).unwrap(); assert_eq!(k, vec![7u8; 5000]);
    }
    #[test] fn refuses_too_small() { assert!(build(b"e", &vec![0u8; 70 << 20], b"i", 64).is_err()); }
    #[test] fn reproducible() { assert!(build(b"e", b"k", b"i", 64).unwrap() == build(b"e", b"k", b"i", 64).unwrap(), "builds differ"); }
}
