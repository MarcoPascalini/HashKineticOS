//! Host-only provisioner. Never opens an existing image for writing.
extern crate alloc;
#[path="../../kernel/src/pure/storage.rs"] mod storage;
#[path="../../kernel/src/pure/hkfs2.rs"] mod hkfs2;
use std::{fs::{File,OpenOptions},io::{Read,Write,Seek,SeekFrom}};
struct Window<'a>{file:&'a mut File,blocks:u64}
impl hkfs2::BlockDev for Window<'_>{
 fn blocks(&self)->u64{self.blocks}
 fn read(&mut self,b:u64,out:&mut hkfs2::Block)->bool{b<self.blocks && self.file.seek(SeekFrom::Start(1048576+b*4096)).is_ok() && self.file.read_exact(out).is_ok()}
 fn write(&mut self,b:u64,data:&hkfs2::Block)->bool{b<self.blocks && self.file.seek(SeekFrom::Start(1048576+b*4096)).is_ok() && self.file.write_all(data).is_ok()}
 fn flush(&mut self)->bool{self.file.sync_all().is_ok()}
}
fn main()->Result<(),Box<dyn std::error::Error>>{
 let mut a=std::env::args_os().skip(1); let path=a.next().ok_or("missing image path")?;
 let mib:u64=a.next().ok_or("missing size")?.to_str().ok_or("invalid size")?.parse()?;
 if !(256..=16384).contains(&mib)||a.next().is_some(){return Err("size must be 256..16384 MiB".into());}
 let mut f=OpenOptions::new().read(true).write(true).create_new(true).open(&path)?;
 let result=(||->Result<(),Box<dyn std::error::Error>>{
 let bytes=mib*1048576; let sectors=bytes/512; f.set_len(bytes)?;
 let blocks=(sectors-34-2048+1)/8;
 let fs=hkfs2::format(Window{file:&mut f,blocks}).map_err(|e|format!("HKFS2 format: {e:?}"))?; drop(fs);
 let (mut fs,_)=hkfs2::mount(Window{file:&mut f,blocks}).map_err(|e|format!("HKFS2 mount: {e:?}"))?;
 if !fs.fsck().ok(){return Err("new filesystem failed fsck".into());} drop(fs);
 let mut guid=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos().to_le_bytes(); guid[0]^=std::process::id() as u8;
 let gpt=storage::build_gpt(sectors,guid); for (lba,data) in gpt.iter().rev(){f.seek(SeekFrom::Start(lba*512))?;f.write_all(data)?;f.sync_all()?;} Ok(())})();
 drop(f); if let Err(e)=result { eprintln!("New image incomplete; left untouched for inspection: {:?}",path); return Err(e); } println!("HKOS_DATA_READY {} MiB",mib); Ok(())
}
