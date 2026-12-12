// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Opt-in destructive test on a UUID-marked disposable ext4 image only.
//! No production foreign mount is writable, and no formatting is performed.
use alloc::{sync::Arc,vec};
use core::sync::atomic::{AtomicBool,AtomicU32,Ordering};
use hkos_ext4::{block_io::BlockDevice,session::{Session,ROOT},Error,Result};
use crate::drivers::block::DISKS;
const TEST_UUID:&[u8;16]=b"HKOS-EXT4-WRITE!";
const ORIGINAL:&[u8]=b"Do not modify this file.\n";
const EXPECTED:&[u8]=b"native ext4 persistence\n";
struct Device{disk:usize,start:u64,sectors:u64,failed:AtomicBool}
impl Device{
    fn valid(&self,off:u64,len:usize)->bool{
        !self.failed.load(Ordering::Acquire)&&off.checked_add(len as u64).is_some_and(|n|n<=self.size_bytes())&&len<=1024*1024
    }
    fn io(&self,lba:u64,b:&mut[u8])->bool{
        let disks=DISKS.lock();let Some(d)=disks.get(self.disk)else{return false;};let ok=d.lock().read(lba,b);ok
    }
    fn put(&self,lba:u64,b:&[u8])->bool{
        let disks=DISKS.lock();let Some(d)=disks.get(self.disk)else{return false;};let ok=d.lock().write(lba,b);ok
    }
}
impl BlockDevice for Device{
    fn size_bytes(&self)->u64{self.sectors.saturating_mul(512)}
    fn is_writable(&self)->bool{!self.failed.load(Ordering::Acquire)}
    fn read_at(&self,off:u64,out:&mut[u8])->Result<()>{
        hkos_ext4::runtime::set_monotonic_ms(crate::time::uptime_ms());
        if !self.valid(off,out.len()){return Err(Error::OutOfBounds);}
        if off%512==0&&out.len()%512==0{
            return if self.io(self.start+off/512,out){Ok(())}else{Err(Error::Corrupt("native block read failed"))};
        }
        let mut done=0;while done<out.len(){
            let pos=off+done as u64;let within=(pos%512)as usize;let mut sector=[0u8;512];
            if !self.io(self.start+pos/512,&mut sector){return Err(Error::Corrupt("native sector read failed"));}
            let n=(512-within).min(out.len()-done);out[done..done+n].copy_from_slice(&sector[within..within+n]);done+=n;
        }Ok(())
    }
    fn write_at(&self,off:u64,data:&[u8])->Result<()>{
        if !self.valid(off,data.len())||off%512!=0||data.len()%512!=0{return Err(Error::OutOfBounds);}
        if !self.put(self.start+off/512,data){self.failed.store(true,Ordering::Release);return Err(Error::Corrupt("native block write failed; device session retired"));}
        Ok(())
    }
    fn flush(&self)->Result<()>{
        if self.failed.load(Ordering::Acquire){return Err(Error::ReadOnly);}
        let ok={let disks=DISKS.lock();let Some(d)=disks.get(self.disk)else{return Err(Error::OutOfBounds);};let ok=d.lock().flush();ok};
        if !ok{self.failed.store(true,Ordering::Release);return Err(Error::Corrupt("native flush failed; device session retired"));}Ok(())
    }
}
struct Clock{generation:AtomicU32}
impl hkos_ext4::runtime::Runtime for Clock{
    fn now_unix_seconds(&self)->i64{
        let d=crate::drivers::rtc::utc_now();let leap=|y:u16|y%4==0&&(y%100!=0||y%400==0);
        if d.year<1970||!(1..=12).contains(&d.month)||d.day==0||d.day>31{return 0;}
        let mut days=0i64;for year in 1970..d.year{days+=if leap(year){366}else{365};}
        for month in 1..d.month{days+=match month{2=>if leap(d.year){29}else{28},4|6|9|11=>30,_=>31};}
        ((days+d.day as i64-1)*86400)+(d.hour as i64*3600)+(d.minute as i64*60)+d.second as i64
    }
    fn next_inode_generation(&self)->u32{self.generation.fetch_add(1,Ordering::Relaxed)}
}
pub fn exercise(disk:usize,start:u64,sectors:u64){
    let Some(bytes)=sectors.checked_mul(512)else{return;};if bytes!=32*1024*1024{return;}
    let dev=Arc::new(Device{disk,start,sectors,failed:AtomicBool::new(false)});let mut sb=[0u8;1024];
    if dev.read_at(1024,&mut sb).is_err()||sb.get(104..120)!=Some(TEST_UUID.as_slice()){return;}
    if let Err(e)=run(dev){crate::kprintln!("HKOS_NATIVE_EXT4_WRITE_ERROR disk={} {:?}",disk,e);}
}
fn run(dev:Arc<Device>)->Result<()>{
    let protected=Arc::new(hkos_ext4::redo_device::RedoDevice::provision(dev.clone())?);
    // Whole-write replay runs BEFORE ext4 checks its primary checksum. JBD2
    // then replays/cleans an interrupted filesystem transaction normally.
    let mut raw=[0;1024];protected.read_at(1024,&mut raw)?;
    if u16::from_le_bytes([raw[58],raw[59]])!=1||u32::from_le_bytes(raw[96..100].try_into().unwrap())&4!=0{
        let fs=hkos_ext4::Filesystem::mount_recovering(protected.clone())?;fs.finish_native_recovery()?;
        crate::kprintln!("HKOS_NATIVE_EXT4_RECOVERY_OK disk={} source=same-volume-redo+jbd2",dev.disk);
    }
    let s=Session::open(protected,Arc::new(Clock{generation:AtomicU32::new(crate::random::u64()as u32|1)}))?;
    if s.read("/untouched",&ROOT)?!=ORIGINAL{return Err(Error::Corrupt("protected fixture file changed"));}
    if let Ok(data)=s.read("/hkos-native/persist.txt",&ROOT){
        if data!=EXPECTED{return Err(Error::Corrupt("native persistence readback failed"));}
        s.finish()?;crate::kprintln!("HKOS_NATIVE_EXT4_REBOOT_OK disk={} original=preserved",dev.disk);return Ok(());
    }
    s.mkdir("/hkos-native",0o700,&ROOT)?;s.create("/hkos-native/new.txt",0o600,&ROOT)?;
    s.pwrite("/hkos-native/new.txt",0,&vec![0x35;8192],&ROOT)?;
    s.truncate("/hkos-native/new.txt",0,&ROOT)?;s.pwrite("/hkos-native/new.txt",0,EXPECTED,&ROOT)?;
    s.rename("/hkos-native/new.txt","/hkos-native/persist.txt",&ROOT)?;
    s.create("/hkos-native/delete.txt",0o600,&ROOT)?;s.unlink("/hkos-native/delete.txt",&ROOT)?;
    s.mkdir("/hkos-native/empty",0o700,&ROOT)?;s.rmdir("/hkos-native/empty",&ROOT)?;
    if s.read("/hkos-native/persist.txt",&ROOT)?!=EXPECTED||s.read("/untouched",&ROOT)?!=ORIGINAL{return Err(Error::Corrupt("native ext4 final readback failed"));}
    s.finish()?;crate::kprintln!("HKOS_NATIVE_EXT4_WRITE_OK disk={} create=pwrite=truncate=rename=unlink=rmdir=ok original=preserved",dev.disk);Ok(())
}