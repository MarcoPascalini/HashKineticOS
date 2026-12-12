// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Development-host read-only inspection of offline regular images, never drives.
use std::{fs::{self,File},io::{Read,Seek,SeekFrom},path::Path};
use hkos_kernel::{foreignfs::Source,ntfs_validate::{self,Limits}};
struct Image{file:File,len:u64}
impl Source for Image{
    fn len(&self)->u64{self.len}
    fn read_at(&mut self,off:u64,b:&mut[u8])->bool{
        off.checked_add(b.len()as u64).is_some_and(|n|n<=self.len)&&self.file.seek(SeekFrom::Start(off)).and_then(|_|self.file.read_exact(b)).is_ok()
    }
}
fn main()->Result<(),Box<dyn std::error::Error>>{
    let args:Vec<_>=std::env::args_os().collect();if args.len()!=2{return Err("usage: ntfs_preflight OFFLINE_REGULAR_IMAGE".into());}
    let path=Path::new(&args[1]);let meta=fs::symlink_metadata(path)?;if !meta.file_type().is_file(){return Err("regular offline image required; no symlinks or devices".into());}
    let mut image=Image{file:File::open(path)?,len:meta.len()};
    match ntfs_validate::inspect(&mut image,Limits::default()){
        Ok(report)=>println!("HKOS_NTFS_PREFLIGHT status=checked records={} security={} log={:?} bytes={} writes=disabled",report.records_checked,report.security_descriptors,report.log,report.bytes_read),
        Err(failure)=>{eprintln!("HKOS_NTFS_PREFLIGHT status=blocked stage={:?} reason={:?} writes=disabled",failure.stage,failure.reason);std::process::exit(2);}
    }Ok(())
}