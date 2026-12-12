// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Prepare a foreign-formatted, disposable native NTFS test. Never overwrites input.
extern crate alloc;
#[path = "../../kernel/src/pure/foreignfs.rs"] mod foreignfs;
#[path = "../../kernel/src/pure/ntfs_write.rs"] mod ntfs_write;
#[path = "../../kernel/src/pure/ntfs_validate.rs"] mod ntfs_validate;
#[path = "../../kernel/src/pure/ntfs_journal.rs"] mod ntfs_journal;
use fs_ntfs::{block_io::BlockIo, fsck,read,write};
use sha2::{Digest,Sha256};
use std::{fs,io::Write,path::Path};
struct Memory(Vec<u8>);
impl BlockIo for Memory {
    fn size(&self)->u64{self.0.len()as u64}fn can_sync(&self)->bool{true}
    fn read_exact_at(&mut self,o:u64,b:&mut[u8])->Result<(),String>{let at=usize::try_from(o).map_err(|_|"offset")?;let end=at.checked_add(b.len()).ok_or("bounds")?;b.copy_from_slice(self.0.get(at..end).ok_or("bounds")?);Ok(())}
    fn write_all_at(&mut self,o:u64,b:&[u8])->Result<(),String>{let at=usize::try_from(o).map_err(|_|"offset")?;let end=at.checked_add(b.len()).ok_or("bounds")?;self.0.get_mut(at..end).ok_or("bounds")?.copy_from_slice(b);Ok(())}
    fn sync(&mut self)->Result<(),String>{Ok(())}
}
impl foreignfs::Source for Memory{fn len(&self)->u64{self.0.len()as u64}fn read_at(&mut self,o:u64,b:&mut[u8])->bool{self.read_exact_at(o,b).is_ok()}}
impl ntfs_journal::Io for Memory {
    fn size(&self)->u64{self.0.len()as u64}fn can_sync(&self)->bool{true}
    fn read(&mut self,o:u64,b:&mut[u8])->ntfs_journal::Result<()>{self.read_exact_at(o,b).map_err(|_|ntfs_journal::Error::Io)}
    fn write(&mut self,o:u64,b:&[u8])->ntfs_journal::Result<()>{self.write_all_at(o,b).map_err(|_|ntfs_journal::Error::Io)}
    fn flush(&mut self)->ntfs_journal::Result<()>{Ok(())}
}
fn publish(p:&Path,b:&[u8])->Result<(),Box<dyn std::error::Error>>{let mut f=fs::OpenOptions::new().write(true).create_new(true).open(p)?;f.write_all(b)?;f.sync_all()?;Ok(())}
fn main()->Result<(),Box<dyn std::error::Error>>{
    let args:Vec<_>=std::env::args_os().collect();if args.len()!=4{return Err("usage: native_fixture FOREIGN_FORMATTED_INPUT NEW_VOLUME NEW_JOURNAL".into());}
    let source=Path::new(&args[1]);let m=fs::symlink_metadata(source)?;if !m.file_type().is_file()||m.len()>32*1024*1024{return Err("bounded offline regular image required".into());}
    if Path::new(&args[2]).exists()||Path::new(&args[3]).exists(){return Err("output already exists".into());}
    let original=fs::read(source)?;let mut v=Memory(original.clone());
    fsck::prepare_rw_mount_replaying_io(&mut v)?;
    write::create_file_io(&mut v,"/","HKOS-NATIVE.txt")?;
    write::write_file_contents_io(&mut v,"/HKOS-NATIVE.txt",b"native NTFS before write\n")?;
    write::create_file_io(&mut v,"/","untouched.txt")?;
    write::write_file_contents_io(&mut v,"/untouched.txt",b"Do not modify this file.\n")?;
    let record=read::resolve_path(&mut v,"/HKOS-NATIVE.txt")?;
    let raw=ntfs_validate::mapped_mft_record(&mut v,record).map_err(|e|format!("mapping: {e:?}"))?;
    let sequence=u16::from_le_bytes([raw[16],raw[17]])as u64;
    let reference=(sequence<<48)|record;
    let report=ntfs_validate::inspect(&mut v,Default::default()).map_err(|e|format!("strict native preflight: {e:?}"))?;
    let mut j=Memory(vec![0;ntfs_journal::JOURNAL_BYTES]);ntfs_journal::provision(&mut v,&mut j).map_err(|e|format!("journal: {e:?}"))?;
    let mut control=vec![0;512];control[..8].copy_from_slice(b"HKNTOPT1");control[8..40].copy_from_slice(&Sha256::digest(&v.0[..512]));
    control[40..48].copy_from_slice(&(v.0.len()as u64).to_le_bytes());control[48..56].copy_from_slice(&reference.to_le_bytes());control.extend_from_slice(&j.0);
    publish(Path::new(&args[2]),&v.0)?;publish(Path::new(&args[3]),&control)?;
    assert_eq!(fs::read(source)?,original);
    println!("{{\"reference\":{reference},\"native_preflight_records\":{},\"source_preserved\":true,\"mutation_pending_kernel\":true}}",report.records_checked);Ok(())
}