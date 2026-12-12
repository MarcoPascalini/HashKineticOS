// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Reference-tool corpus on NEW regular images only. Never writes a real drive.
use crate::{foreignfs::Source,ntfs_validate::{self,Limits,Refusal,LogState}};
use alloc::{vec,vec::Vec,string::String,format};
use std::{println,fs::{self,File},path::PathBuf,process::Command,sync::atomic::{AtomicU32,Ordering}};
static NEXT:AtomicU32=AtomicU32::new(0);
struct Fixture{dir:PathBuf,image:PathBuf}
impl Fixture{
    fn new()->Self{
        let dir=std::env::temp_dir().join(format!("hkos-ntfs-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));fs::create_dir(&dir).unwrap();
        let image=dir.join("new.img");File::create(&image).unwrap().set_len(32*1024*1024).unwrap();
        let tool=PathBuf::from(std::env::var_os("HKOS_MKNTFS").expect("set absolute HKOS_MKNTFS"));assert!(tool.is_absolute()&&tool.is_file());
        let out=Command::new(tool).args(["-F","-Q","-s","512","-c","4096"]).arg(&image).output().unwrap();assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));Self{dir,image}
    }
    fn copy_file(&self,name:&str,data:&[u8]){
        let payload=self.dir.join("payload");fs::write(&payload,data).unwrap();let tool=PathBuf::from(std::env::var_os("HKOS_NTFSCP").expect("set absolute HKOS_NTFSCP"));assert!(tool.is_absolute()&&tool.is_file());
        let out=Command::new(tool).arg(&self.image).arg(&payload).arg(name).output().unwrap();assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
    }
    fn reference_check(&self){
        let before=fs::read(&self.image).unwrap();let tool=PathBuf::from(std::env::var_os("HKOS_NTFSFIX").expect("set absolute HKOS_NTFSFIX"));assert!(tool.is_absolute()&&tool.is_file());
        let out=Command::new(tool).arg("--no-action").arg(&self.image).output().unwrap();assert!(out.status.success(),"{} {}",String::from_utf8_lossy(&out.stdout),String::from_utf8_lossy(&out.stderr));assert_eq!(fs::read(&self.image).unwrap(),before);
    }
}
impl Drop for Fixture{fn drop(&mut self){let _=fs::remove_dir_all(&self.dir);}}
struct Memory{bytes:Vec<u8>,reads:usize,cut:Option<usize>}
impl Source for Memory{
    fn len(&self)->u64{self.bytes.len()as u64}
    fn read_at(&mut self,off:u64,out:&mut[u8])->bool{
        let event=self.reads;self.reads+=1;if self.cut.is_some_and(|n|event>=n){return false;}
        let Some(src)=self.bytes.get(off as usize..off as usize+out.len())else{return false;};out.copy_from_slice(src);true
    }
}
fn inspect(bytes:Vec<u8>)->Result<ntfs_validate::Preflight,Refusal>{let before=bytes.clone();let mut src=Memory{bytes,reads:0,cut:None};let result=ntfs_validate::validate(&mut src,Limits::default());assert_eq!(src.bytes,before,"read-only validation changed bytes");result}
fn u16at(b:&[u8],o:usize)->u16{u16::from_le_bytes(b[o..o+2].try_into().unwrap())}
fn u32at(b:&[u8],o:usize)->u32{u32::from_le_bytes(b[o..o+4].try_into().unwrap())}
fn u64at(b:&[u8],o:usize)->u64{u64::from_le_bytes(b[o..o+8].try_into().unwrap())}
fn mft(b:&[u8])->usize{u64at(b,48)as usize*u16at(b,11)as usize*b[13]as usize}
fn mirror(b:&[u8])->usize{u64at(b,56)as usize*u16at(b,11)as usize*b[13]as usize}
fn attr_offset(b:&[u8],record:usize,kind:u32)->usize{
    let mut at=record+u16at(b,record+20)as usize;while u32at(b,at)!=0xffff_ffff{if u32at(b,at)==kind{return at;}at+=u32at(b,at+4)as usize;}panic!("fixture attribute missing")
}
fn value_at(b:&[u8],record:usize,kind:u32)->usize{let p=attr_offset(b,record,kind);p+u16at(b,p+20)as usize}
fn volume_flags(b:&mut[u8],flags:u16){let first=mft(b);let copy=mirror(b);for base in [first,copy]{let p=value_at(b,base+3*1024,0x70);b[p+10..p+12].copy_from_slice(&flags.to_le_bytes());}}
fn stream_lcn(b:&[u8],record:usize,kind:u32)->usize{
    let p=attr_offset(b,record,kind);let at=p+u16at(b,p+32)as usize;let a=(b[at]&15)as usize;let z=(b[at]>>4)as usize;let mut v=0u64;for i in 0..z{v|=(b[at+1+a+i]as u64)<<(i*8);}v as usize
}

#[test]
#[ignore="requires trusted NTFS reference tools; creates disposable images only"]
fn real_ntfs_metadata_hibernation_dirty_damage_and_every_io_failure_are_safe(){
    let f=Fixture::new();f.copy_file("/hkos-check.txt",b"native NTFS validation\n");f.reference_check();let clean=fs::read(&f.image).unwrap();
    let p=inspect(clean.clone()).unwrap();assert_eq!(p.geometry.sector,512);assert_eq!(p.geometry.record,1024);assert_eq!(p.log,LogState::FreshEmpty);assert!(p.records_checked>=20);assert_eq!(p.security_descriptors,2);
    let mut mounted=Memory{bytes:clean.clone(),reads:0,cut:None};let tree=crate::foreignfs::ntfs(&mut mounted).unwrap();assert_eq!(tree.iter().find(|x|x.name=="hkos-check.txt").unwrap().data,b"native NTFS validation\n");assert_eq!(mounted.bytes,clean);
    for flags in [1u16,2,4,0x0080,0x8000]{let mut b=clean.clone();volume_flags(&mut b,flags);let result=inspect(b).unwrap_err();assert_eq!(result,if flags==1{Refusal::DirtyVolume}else{Refusal::VolumeFlags});}
    let mut b=clean.clone();let backup=u64at(&b,40)as usize*512;b[backup+72]^=1;assert_eq!(inspect(b).unwrap_err(),Refusal::BackupBootMismatch);
    let mut b=clean.clone();let copy=mirror(&b);b[copy+100]^=1;assert_eq!(inspect(b).unwrap_err(),Refusal::MirrorMismatch);
    let mut b=clean.clone();let root=mft(&b)+5*1024;b[root+511]^=1;assert_eq!(inspect(b).unwrap_err(),Refusal::TornMetadata);
    let mut b=clean.clone();let first=mft(&b);let bit=stream_lcn(&b,first+6*1024,0x80)*4096;b[bit]&=!(1<<4);assert_eq!(inspect(b).unwrap_err(),Refusal::AllocationMismatch);
    let mut b=clean.clone();let secure=stream_lcn(&b,first+9*1024,0x80)*4096;b[secure+20]^=1;assert_eq!(inspect(b).unwrap_err(),Refusal::SecurityDamage);
    let mut b=clean.clone();let log=stream_lcn(&b,first+2*1024,0x80)*4096;b[log+8192]=0;assert_eq!(inspect(b).unwrap_err(),Refusal::LogNeedsRecovery);
    let mut b=clean.clone();b.truncate(b.len()-512);assert_eq!(inspect(b).unwrap_err(),Refusal::Bounds);
    let mut src=Memory{bytes:clean.clone(),reads:0,cut:None};ntfs_validate::validate(&mut src,Limits::default()).unwrap();let reads=src.reads;
    for cut in 0..reads{let mut src=Memory{bytes:clean.clone(),reads:0,cut:Some(cut)};assert!(matches!(ntfs_validate::validate(&mut src,Limits::default()),Err(Refusal::Io)),"read interruption {cut}/{reads}");assert_eq!(src.bytes,clean);}
    let mut src=Memory{bytes:clean.clone(),reads:0,cut:None};assert!(matches!(ntfs_validate::validate(&mut src,Limits{max_records:16,max_bytes:16*1024*1024}),Err(Refusal::Budget)));
    assert_eq!(fs::read(&f.image).unwrap(),clean);f.reference_check();
    for (prefix,result)in [(b"hibr".as_slice(),Refusal::Hibernated),(b"HIBR".as_slice(),Refusal::Hibernated),(b"wake".as_slice(),Refusal::Hibernated),(b"junk".as_slice(),Refusal::HibernationUncertain)]{
        let h=Fixture::new();let mut data=vec![0;4096];data[..4].copy_from_slice(prefix);h.copy_file("/HiBeRfIl.SyS",&data);let before=fs::read(&h.image).unwrap();assert_eq!(inspect(before.clone()).unwrap_err(),result);assert_eq!(fs::read(&h.image).unwrap(),before);
    }
    let h=Fixture::new();h.copy_file("/hiberfil.sys",&vec![0;4096]);let before=fs::read(&h.image).unwrap();assert!(inspect(before.clone()).unwrap().inactive_hiberfile);assert_eq!(fs::read(&h.image).unwrap(),before);
    println!("NTFS corpus: clean/dirty/flags/backup/mirror/torn/bitmap/security/log/truncation/hibernation/budget; {reads} read-failure boundaries; all images unchanged");
}