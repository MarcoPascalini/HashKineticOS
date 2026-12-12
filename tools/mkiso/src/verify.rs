use anyhow::{bail, Context, Result};
use std::{fs::File, io::{Read, Seek, SeekFrom}, path::Path};
use crate::eltorito::{validate_boot_record, validate_boot_catalog};
const S:u64=2048;
fn le32(b:&[u8])->u32 {u32::from_le_bytes(b[..4].try_into().unwrap())}
fn read_at(f:&mut File, offset:u64, b:&mut [u8])->Result<()> {f.seek(SeekFrom::Start(offset))?; f.read_exact(b)?; Ok(())}
fn sector(f:&mut File,lba:u32)->Result<[u8;2048]> {let mut b=[0;2048];read_at(f,lba as u64*S,&mut b)?;Ok(b)}
fn extent(lba:u32,size:u32,total:u64)->Result<()> {if lba<25 || size==0 || lba as u64*S+size as u64>total {bail!("Invalid file extent");} Ok(())}
fn find(dir:&[u8],name:&[u8])->Result<(u32,u32,bool)> {
    let mut pos=0; while pos<dir.len() && dir[pos]!=0 {let n=dir[pos] as usize; if n<34 || pos+n>dir.len(){bail!("Invalid directory record");} let r=&dir[pos..pos+n]; let k=r[32] as usize; if 33+k>n {bail!("Invalid filename length");} let lba=le32(&r[2..]);let size=le32(&r[10..]);if lba!=u32::from_be_bytes(r[6..10].try_into()?) || size!=u32::from_be_bytes(r[14..18].try_into()?){bail!("Directory endian mismatch");} if &r[33..33+k]==name{return Ok((lba,size,r[25]&2!=0));}pos+=n; } bail!("Missing ISO entry: {}",String::from_utf8_lossy(name))
}
fn check_fat(f:&mut File,lba:u32,size:u32, originals:&[(u32,u32,bool);3])->Result<()> {
    // Extract the bounded FAT image into a temporary file and mount it.
    let mut tmp=tempfile::tempfile()?; f.seek(SeekFrom::Start(lba as u64*S))?;
    if std::io::copy(&mut (&mut *f).take(size as u64),&mut tmp)?!=size as u64 {bail!("Truncated EFI image");}
    tmp.seek(SeekFrom::Start(0))?;
    let fs=fatfs::FileSystem::new(tmp,fatfs::FsOptions::new())?;
    {let root=fs.root_dir();for (name, &(l,n,_)) in ["EFI/BOOT/BOOTX64.EFI","HKOSKERNEL","INITRAMFS"].iter().zip(originals) {
        let mut file=root.open_file(name).with_context(||format!("Missing FAT file {name}"))?;
        f.seek(SeekFrom::Start(l as u64*S))?;
        let mut remaining=n as usize; let mut a=[0u8;8192]; let mut b=[0u8;8192];
        while remaining>0 { let k=remaining.min(a.len()); file.read_exact(&mut a[..k])?; f.read_exact(&mut b[..k])?; if a[..k]!=b[..k] {bail!("FAT payload differs from ISO: {name}");} remaining-=k; }
        if file.read(&mut a[..1])?!=0 {bail!("FAT payload longer than ISO: {name}");}
    }}
    fs.unmount()?; Ok(())
}
pub fn verify_iso(iso:&Path,expect_uefi:bool,expect_bios:bool)->Result<()> {
    let mut f=File::open(iso)?;let total=f.metadata()?.len();if total%S!=0 || total<25*S {bail!("Invalid ISO length");}
    let p=sector(&mut f,16)?;if &p[..7]!=b"\x01CD001\x01" || le32(&p[80..]) as u64*S!=total || u32::from_be_bytes(p[84..88].try_into()?) as u64*S!=total || p[128..132]!=[0,8,8,0] {bail!("Invalid primary volume descriptor");}
    let record=sector(&mut f,17)?;let cat_lba=validate_boot_record(&record)?;if cat_lba!=24 {bail!("Unexpected catalog location");} let cat=sector(&mut f,cat_lba)?;validate_boot_catalog(&cat)?;
    if &sector(&mut f,18)?[..7]!=b"\xffCD001\x01" {bail!("Missing descriptor terminator");}
    let mut expected_le=Vec::new(); let mut expected_be=Vec::new();
    for (name,lba,parent) in [(&[0u8][..],21u32,1u16),(b"EFI",22,1),(b"BOOT",23,2)] {
        for (out,big) in [(&mut expected_le,false),(&mut expected_be,true)] {out.push(name.len() as u8);out.push(0);out.extend(if big {lba.to_be_bytes()} else {lba.to_le_bytes()});out.extend(if big {parent.to_be_bytes()} else {parent.to_le_bytes()});out.extend(name);if name.len()%2!=0 {out.push(0);}}
    }
    let plen=expected_le.len(); if le32(&p[132..]) as usize!=plen || u32::from_be_bytes(p[136..140].try_into()?) as usize!=plen || le32(&p[140..])!=19 || u32::from_be_bytes(p[148..152].try_into()?)!=20 || sector(&mut f,19)?[..plen]!=expected_le[..] || sector(&mut f,20)?[..plen]!=expected_be[..] {bail!("Invalid path tables");}
    let root_lba=le32(&p[158..]);if root_lba!=21 || le32(&p[166..])!=2048 {bail!("Unexpected root directory layout");}
    let root=sector(&mut f,root_lba)?;let (el,es,ed)=find(&root,b"EFI")?;if !ed || el!=22 || es!=2048 {bail!("Invalid EFI directory");}
    let (bl,bs,bd)=find(&sector(&mut f,el)?,b"BOOT")?;if !bd || bl!=23 || bs!=2048 {bail!("Invalid BOOT directory");}
    let mut extents=Vec::new();
    let originals=[find(&sector(&mut f,bl)?,b"BOOTX64.EFI;1")?,find(&root,b"HKOSKERNEL.;1")?,find(&root,b"INITRAMFS.;1")?];
    for (l,n,d) in originals {if d {bail!("Expected file, found directory");}extent(l,n,total)?;extents.push((l,n));}
    let mut entries=vec![(cat[1],32usize)];let mut pos=64;while pos+32<=cat.len() && cat[pos]!=0 {let platform=cat[pos+1];let count=u16::from_le_bytes([cat[pos+2],cat[pos+3]]) as usize;let last=cat[pos]==0x91;pos+=32;for _ in 0..count {if pos+32>cat.len(){bail!("Truncated catalog");}entries.push((platform,pos));pos+=32;}if last{break;}}
    let mut uefi=false;let mut bios=false;
    for (platform,pos) in entries {let e=&cat[pos..pos+32];if e[0]!=0x88 || e[1]!=0 {bail!("Expected bootable no-emulation entry");}let lba=le32(&e[8..]);let count=u16::from_le_bytes([e[6],e[7]]) as u32;
        let name=match platform {0xef=>{if uefi{bail!("Duplicate EFI entry");}uefi=true;&b"EFIBOOT.IMG;1"[..]},0=>{if bios{bail!("Duplicate BIOS entry");}bios=true;&b"BIOSBOOT.IMG;1"[..]},_=>bail!("Unsupported boot platform")};
        let (l,n,d)=find(&root,name)?;if d || l!=lba {bail!("Boot catalog extent mismatch");}extent(l,n,total)?;extents.push((l,n));
        if platform==0xef {if (count==0 && (n as u64 <= 65535*512 || l as u64*S+n as u64!=total)) || (count!=0 && count*512!=n) {bail!("Unexpected EFI sector count");}check_fat(&mut f,l,n,&originals)?;}else if count==0 || count*512>n {bail!("Invalid BIOS load size");}
    }
    if uefi!=expect_uefi || bios!=expect_bios {bail!("Boot platform mismatch");}
    extents.sort_unstable();for pair in extents.windows(2){if pair[0].0 as u64*S+pair[0].1 as u64>pair[1].0 as u64*S {bail!("Overlapping file extents");}}
    println!("ISO structure and boot image checks passed");Ok(())
}
