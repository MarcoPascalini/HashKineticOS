// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Explicit NTFS disposable fixture only, selected by an external opt-in disk.
//! Runs synchronously during foreign mount initialization before readonly import.
use crate::drivers::block::DISKS;
use hkos_kernel::{ntfs_api::{Operation,OptIn,Reservation,Session},ntfs_journal::{self,Io},ntfs_resident::{ResidentTestEngine,AFTER}};
use sha2::{Digest,Sha256};
struct Device{disk:usize,start:u64,bytes:u64,failed:bool}
impl Device{
    fn read_sector(&self,lba:u64,b:&mut[u8])->bool{let ds=DISKS.lock();let Some(d)=ds.get(self.disk)else{return false;};let ok=d.lock().read(lba,b);ok}
}
impl Io for Device{
    fn size(&self)->u64{self.bytes}fn can_sync(&self)->bool{!self.failed}
    fn read(&mut self,o:u64,b:&mut[u8])->ntfs_journal::Result<()>{
        if self.failed||o.checked_add(b.len()as u64).is_none_or(|n|n>self.bytes){return Err(ntfs_journal::Error::Bounds);}
        let mut n=0;while n<b.len(){let p=o+n as u64;let within=(p%512)as usize;let mut s=[0;512];if !self.read_sector(self.start+p/512,&mut s){return Err(ntfs_journal::Error::Io);}
            let len=(512-within).min(b.len()-n);b[n..n+len].copy_from_slice(&s[within..within+len]);n+=len;}Ok(())
    }
    fn write(&mut self,o:u64,b:&[u8])->ntfs_journal::Result<()>{
        if self.failed||o%512!=0||b.len()%512!=0||o.checked_add(b.len()as u64).is_none_or(|n|n>self.bytes){return Err(ntfs_journal::Error::Bounds);}
        let ok={let ds=DISKS.lock();let Some(d)=ds.get(self.disk)else{return Err(ntfs_journal::Error::Io);};let ok=d.lock().write(self.start+o/512,b);ok};
        if !ok{self.failed=true;return Err(ntfs_journal::Error::Io);}Ok(())
    }
    fn flush(&mut self)->ntfs_journal::Result<()>{
        if self.failed{return Err(ntfs_journal::Error::Io);}
        let ok={let ds=DISKS.lock();let Some(d)=ds.get(self.disk)else{return Err(ntfs_journal::Error::Io);};let ok=d.lock().flush();ok};
        if !ok{self.failed=true;return Err(ntfs_journal::Error::Io);}Ok(())
    }
}
pub fn exercise(disk:usize,start:u64,sectors:u64){
    let Some(bytes)=sectors.checked_mul(512)else{return;};
    let mut v=Device{disk,start,bytes,failed:false};let mut boot=[0;512];if v.read(0,&mut boot).is_err()||&boot[3..11]!=b"NTFS    "{return;}
    let hash:[u8;32]=Sha256::digest(boot).into();
    let count=DISKS.lock().len();
    for jd in 0..count{
        let size={let ds=DISKS.lock();let Some(d)=ds.get(jd)else{continue;};let n=d.lock().sectors()*512;n};
        if jd==disk||size!=ntfs_journal::JOURNAL_BYTES as u64+512{continue;}
        let ctl=Device{disk:jd,start:0,bytes:size,failed:false};let mut header=[0;512];
        if !ctl.read_sector(0,&mut header)||&header[..8]!=b"HKNTOPT1"||header[8..40]!=hash||header[40..48]!=bytes.to_le_bytes(){continue;}
        let reference=u64::from_le_bytes(header[48..56].try_into().unwrap());
        let mut j=Device{disk:jd,start:1,bytes:ntfs_journal::JOURNAL_BYTES as u64,failed:false};
        let vr=Reservation{device:disk as u64,start:start*512,bytes};let jr=Reservation{device:jd as u64,start:512,bytes:j.size()};
        let result=(||{
            let mut session=Session::open(OptIn::Experimental,&mut v,&mut j,vr,jr,ResidentTestEngine::new(reference))?;
            session.execute(Operation::ReplayWindowsLog)?;
            session.execute(Operation::Write{path:"/HKOS-NATIVE.txt",bytes:AFTER})
        })();
        match result{Ok(())=>crate::kprintln!("HKOS_NATIVE_NTFS_WRITE_OK disk={} resident=same-size journal=external ordinary-mount=read-only",disk),Err(e)=>crate::kprintln!("HKOS_NATIVE_NTFS_WRITE_REFUSED disk={} {:?}",disk,e)}
        return;
    }
}