use anyhow::{bail, Context, Result};
use std::{fs::{self, File}, io::{self, Write, Seek, SeekFrom}, path::{Path, PathBuf}};
use crate::eltorito::{BootEntry, create_boot_catalog, create_boot_record};
const S: usize = 2048;
const DATE: [u8; 7] = [126, 1, 1, 0, 0, 0, 0];
fn both16(b: &mut [u8], n: u16) { b[..2].copy_from_slice(&n.to_le_bytes()); b[2..4].copy_from_slice(&n.to_be_bytes()); }
fn both32(b: &mut [u8], n: u32) { b[..4].copy_from_slice(&n.to_le_bytes()); b[4..8].copy_from_slice(&n.to_be_bytes()); }
fn record(name: &[u8], lba: u32, size: u32, dir: bool) -> Vec<u8> {
    let len = 33 + name.len() + usize::from(name.len() % 2 == 0);
    let mut b = vec![0; len]; b[0] = len as u8;
    both32(&mut b[2..10], lba); both32(&mut b[10..18], size);
    b[18..25].copy_from_slice(&DATE); b[25] = if dir {2} else {0};
    both16(&mut b[28..32], 1); b[32] = name.len() as u8; b[33..33+name.len()].copy_from_slice(name); b
}
fn directory(records: Vec<Vec<u8>>) -> Result<Vec<u8>> {
    let mut b = Vec::new(); for r in records { b.extend(r); }
    if b.len() > S { bail!("Directory exceeds one sector"); } b.resize(S, 0); Ok(b)
}
fn path_table(big: bool) -> Vec<u8> {
    let mut b = Vec::new();
    for (name, lba, parent) in [(&[0u8][..], 21u32, 1u16), (b"EFI",22,1), (b"BOOT",23,2)] {
        b.push(name.len() as u8); b.push(0);
        b.extend(if big {lba.to_be_bytes()} else {lba.to_le_bytes()});
        b.extend(if big {parent.to_be_bytes()} else {parent.to_le_bytes()});
        b.extend(name); if name.len()%2 != 0 {b.push(0);}
    } b
}
struct Extent { path: PathBuf, lba: u32, size: u32 }
fn allocate(path: &Path, next: &mut u32) -> Result<Extent> {
    let size = u32::try_from(fs::metadata(path)?.len()).context("File exceeds ISO single-extent limit")?;
    if size == 0 { bail!("Empty boot file: {}", path.display()); }
    let lba = *next; *next = next.checked_add(size.div_ceil(S as u32)).context("ISO sector overflow")?;
    Ok(Extent {path:path.into(), lba, size})
}
fn write_at(f: &mut File, lba: u32, data: &[u8]) -> Result<()> { f.seek(SeekFrom::Start(lba as u64*S as u64))?; f.write_all(data)?; Ok(()) }
fn write_extent(f: &mut File, e: &Extent) -> Result<()> { f.seek(SeekFrom::Start(e.lba as u64*S as u64))?; let n=io::copy(&mut File::open(&e.path)?, f)?; if n != e.size as u64 {bail!("Input changed during build");} Ok(()) }
fn file_record(name: &[u8], e: &Extent) -> Vec<u8> {record(name,e.lba,e.size,false)}
pub fn create_iso(esp: &Path, output: &Path, label: &str, efi_image: Option<&Path>, bios_image: Option<&Path>) -> Result<()> {
    if label.is_empty() || label.len()>32 || !label.bytes().all(|c|c.is_ascii_uppercase()||c.is_ascii_digit()||c==b'_') {bail!("Invalid volume label");}
    let mut next=25u32;
    let loader=allocate(&esp.join("EFI/BOOT/BOOTX64.EFI"),&mut next)?;
    let kernel=allocate(&esp.join("HKOSKERNEL"),&mut next)?;
    let init=allocate(&esp.join("INITRAMFS"),&mut next)?;
    let bios=bios_image.map(|p|allocate(p,&mut next)).transpose()?;
    // Keep EFI image last, including for firmware interpreting count zero.
    let efi=efi_image.map(|p|allocate(p,&mut next)).transpose()?;
    let be=bios.as_ref().map(|e| {if e.size<2048 {bail!("BIOS optical loader must contain at least 2048 bytes");} BootEntry::bios(e.lba,4)}).transpose()?;
    let ue=efi.as_ref().map(|e|BootEntry::uefi(e.lba,e.size as u64)).transpose()?;
    let catalog=create_boot_catalog(be,ue)?;
    let pt=path_table(false); let ptm=path_table(true);
    let mut pvd=[0u8;S]; pvd[0]=1; pvd[1..6].copy_from_slice(b"CD001"); pvd[6]=1;
    pvd[8..72].fill(b' '); pvd[40..40+label.len()].copy_from_slice(label.as_bytes());
    both32(&mut pvd[80..88],next); both16(&mut pvd[120..124],1); both16(&mut pvd[124..128],1); both16(&mut pvd[128..132],2048);
    both32(&mut pvd[132..140],pt.len() as u32); pvd[140..144].copy_from_slice(&19u32.to_le_bytes()); pvd[148..152].copy_from_slice(&20u32.to_be_bytes());
    pvd[156..190].copy_from_slice(&record(&[0],21,2048,true)); pvd[190..813].fill(b' ');
    for offset in [813,830,847,864] {pvd[offset..offset+16].copy_from_slice(b"0000000000000000");} pvd[881]=1;
    let mut end=[0u8;S]; end[0]=255; end[1..6].copy_from_slice(b"CD001"); end[6]=1;
    let mut root=vec![record(&[0],21,2048,true),record(&[1],21,2048,true)];
    if let Some(e)=&bios {root.push(file_record(b"BIOSBOOT.IMG;1",e));}
    root.push(record(b"EFI",22,2048,true));
    if let Some(e)=&efi {root.push(file_record(b"EFIBOOT.IMG;1",e));}
    root.push(file_record(b"HKOSKERNEL.;1",&kernel)); root.push(file_record(b"INITRAMFS.;1",&init));
    let ed=directory(vec![record(&[0],22,2048,true),record(&[1],21,2048,true),record(b"BOOT",23,2048,true)])?;
    let bd=directory(vec![record(&[0],23,2048,true),record(&[1],22,2048,true),file_record(b"BOOTX64.EFI;1",&loader)])?;
    let mut f=File::create(output)?; f.set_len(next as u64*S as u64)?;
    for (lba,data) in [(16,&pvd[..]),(17,&create_boot_record(24)[..]),(18,&end[..]),(19,&pt[..]),(20,&ptm[..]),(21,&directory(root)?[..]),(22,&ed[..]),(23,&bd[..]),(24,&catalog[..])] {write_at(&mut f,lba,data)?;}
    for e in [&loader,&kernel,&init].into_iter().chain(bios.iter()).chain(efi.iter()) {write_extent(&mut f,e)?;}
    f.sync_all()?; Ok(())
}
