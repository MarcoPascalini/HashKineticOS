//! Whole-write redo protection in explicitly reserved partition-tail space.
//! Does not resize a filesystem or take allocated blocks. JBD2 still supplies
//! operation-level transactions; this layer makes its 512..4096-byte writes
//! recoverable across sector tears, including primary and journal superblocks.
use crate::{prelude::*,block_io::BlockDevice,checksum::{linux_crc32c,Checksummer},Superblock,Error,Result,sync::{Arc,Mutex}};
use core::sync::atomic::{AtomicBool,AtomicU64,Ordering};
pub const RESERVED_BYTES:u64=65536;
const ANCHOR:&[u8;8]=b"HKREDO01";
const HEADER:&[u8;8]=b"HKRDATA1";
const COMMIT:&[u8;8]=b"HKRCMT01";
const HEADER_AT:u64=1024;
const COMMIT_AT:u64=1536;
const DATA_AT:u64=2048;
fn crc(b:&[u8])->u32{linux_crc32c(!0,b)}
fn seal(b:&mut[u8;512]){let c=crc(&b[..508]);b[508..].copy_from_slice(&c.to_le_bytes());}
fn valid(b:&[u8;512],magic:&[u8;8])->bool{&b[..8]==magic&&crc(&b[..508])==u32::from_le_bytes(b[508..].try_into().unwrap())}
fn u64at(b:&[u8],o:usize)->u64{u64::from_le_bytes(b[o..o+8].try_into().unwrap())}
fn u32at(b:&[u8],o:usize)->u32{u32::from_le_bytes(b[o..o+4].try_into().unwrap())}

pub struct RedoDevice{
    dev:Arc<dyn BlockDevice>,tail:u64,fs_bytes:u64,uuid:[u8;16],
    lock:Mutex<()>,sequence:AtomicU64,failed:AtomicBool,
}
impl RedoDevice{
    /// Explicit provisioning only: requires a clean, checksummed ext4 image,
    /// declared filesystem end BEFORE the last 64 KiB, and a successful complete
    /// zero scan of that region. Existing owned logs are opened/recovered instead.
    pub fn provision(dev:Arc<dyn BlockDevice>)->Result<Self>{
        let tail=dev.size_bytes().checked_sub(RESERVED_BYTES).ok_or(Error::OutOfBounds)?;
        if tail%4096!=0||!dev.is_writable(){return Err(Error::ReadOnly);}
        let mut region=vec![0;RESERVED_BYTES as usize];dev.read_at(tail,&mut region)?;
        if region.iter().any(|b|*b!=0){return Self::open(dev);}
        let mut raw=vec![0;1024];dev.read_at(1024,&mut raw)?;let sb=Superblock::parse(raw.clone())?;
        let sum=Checksummer::from_superblock(&sb);
        if !sum.enabled||!sum.verify_superblock(&raw){return Err(Error::BadChecksum{what:"provisioning superblock"});}
        if u32at(&raw,96)&4!=0||u16::from_le_bytes(raw[58..60].try_into().unwrap())!=1{
            return Err(Error::NeedsCheck("provision only clean ext4"));
        }
        let block=sb.block_size();let fs_bytes=sb.blocks_count.checked_mul(block as u64).ok_or(Error::OutOfBounds)?;
        if !matches!(block,1024|2048|4096)||fs_bytes>tail||fs_bytes<4096{return Err(Error::Unsupported("no unused partition trailer; filesystem resize is not performed"));}
        let uuid:[u8;16]=raw[104..120].try_into().unwrap();
        let mut anchor=[0;512];anchor[..8].copy_from_slice(ANCHOR);
        anchor[8..16].copy_from_slice(&fs_bytes.to_le_bytes());anchor[16..24].copy_from_slice(&dev.size_bytes().to_le_bytes());
        anchor[24..40].copy_from_slice(&uuid);anchor[40..44].copy_from_slice(&block.to_le_bytes());seal(&mut anchor);
        dev.write_at(tail,&anchor)?;dev.flush()?;
        dev.write_at(tail+512,&anchor)?;dev.flush()?;
        Self::open(dev)
    }
    /// Locate the volume-owned redo log independently of the primary checksum,
    /// recover a durable committed whole write, then permit JBD2 replay.
    pub fn open(dev:Arc<dyn BlockDevice>)->Result<Self>{
        if !dev.is_writable(){return Err(Error::ReadOnly);}
        let size=dev.size_bytes();let tail=size.checked_sub(RESERVED_BYTES).ok_or(Error::OutOfBounds)?;
        if tail%4096!=0{return Err(Error::OutOfBounds);}
        let mut a=[0;512];let mut b=[0;512];dev.read_at(tail,&mut a)?;dev.read_at(tail+512,&mut b)?;
        let av=valid(&a,ANCHOR);let bv=valid(&b,ANCHOR);
        if !av&&!bv{return Err(Error::Corrupt("no valid owned redo anchor; region preserved"));}
        if av&&bv&&a!=b{return Err(Error::Corrupt("conflicting redo anchors"));}
        let anchor=if av{a}else{b};let fs_bytes=u64at(&anchor,8);let block=u32at(&anchor,40);
        if u64at(&anchor,16)!=size||fs_bytes>tail||fs_bytes<4096||!matches!(block,1024|2048|4096)||fs_bytes%block as u64!=0{return Err(Error::Corrupt("redo reservation bounds mismatch"));}
        let uuid:[u8;16]=anchor[24..40].try_into().unwrap();
        // These fields are immutable in the supported native mutation API.
        // Never use a stray recovery marker to overwrite a different filesystem.
        let mut raw=[0;1024];dev.read_at(1024,&mut raw)?;
        let blocks=u32at(&raw,4)as u64|((u32at(&raw,336)as u64)<<32);
        let raw_block=1024u64.checked_shl(u32at(&raw,24)).ok_or(Error::OutOfBounds)?;
        if raw[56..58]!=0xef53u16.to_le_bytes()||raw[104..120]!=uuid||raw_block!=block as u64
            ||blocks.checked_mul(raw_block)!=Some(fs_bytes){return Err(Error::Corrupt("redo anchor does not belong to this filesystem"));}
        let device=Self{dev,tail,fs_bytes,uuid,lock:Mutex::new(()),sequence:AtomicU64::new(1),failed:AtomicBool::new(false)};
        device.recover()?;Ok(device)
    }
    fn recover(&self)->Result<()>{
        let mut commit=[0;512];self.dev.read_at(self.tail+COMMIT_AT,&mut commit)?;
        if commit.iter().all(|b|*b==0){return Ok(());}
        // A torn/non-durable commit never authorizes a home write. If this is
        // a torn clear instead, the preceding home flush already completed.
        if !valid(&commit,COMMIT){self.clear()?;return Ok(());}
        let mut header=[0;512];self.dev.read_at(self.tail+HEADER_AT,&mut header)?;
        if !valid(&header,HEADER)||u64at(&header,8)!=u64at(&commit,8)||u32at(&header,508)!=u32at(&commit,16)
            ||u32at(&header,28)!=u32at(&commit,20)||header[32..48]!=self.uuid||u64at(&header,48)!=self.fs_bytes{
            return Err(Error::Corrupt("committed redo header failed validation"));
        }
        let off=u64at(&header,16);let len=u32at(&header,24)as usize;self.range(off,len)?;
        let mut data=vec![0;len];self.dev.read_at(self.tail+DATA_AT,&mut data)?;
        if crc(&data)!=u32at(&header,28){return Err(Error::BadChecksum{what:"committed redo payload"});}
        self.dev.write_at(off,&data)?;self.dev.flush()?;
        let mut check=vec![0;len];self.dev.read_at(off,&mut check)?;
        if check!=data{return Err(Error::Corrupt("redo home readback failed"));}
        self.clear()?;Ok(())
    }
    fn clear(&self)->Result<()>{self.dev.write_at(self.tail+COMMIT_AT,&[0;512])?;self.dev.flush()}
    fn range(&self,off:u64,len:usize)->Result<()>{
        if len==0||len>4096||len%512!=0||off%512!=0||off.checked_add(len as u64).is_none_or(|n|n>self.fs_bytes){return Err(Error::OutOfBounds);}Ok(())
    }
    fn write_logged(&self,off:u64,data:&[u8])->Result<()>{
        self.range(off,data.len())?;
        let seq=self.sequence.fetch_add(1,Ordering::Relaxed);
        let data_crc=crc(data);let mut header=[0;512];header[..8].copy_from_slice(HEADER);
        header[8..16].copy_from_slice(&seq.to_le_bytes());header[16..24].copy_from_slice(&off.to_le_bytes());
        header[24..28].copy_from_slice(&(data.len()as u32).to_le_bytes());header[28..32].copy_from_slice(&data_crc.to_le_bytes());
        header[32..48].copy_from_slice(&self.uuid);header[48..56].copy_from_slice(&self.fs_bytes.to_le_bytes());seal(&mut header);
        self.dev.write_at(self.tail+HEADER_AT,&header)?;self.dev.write_at(self.tail+DATA_AT,data)?;self.dev.flush()?;
        // Verify the durable record BEFORE its commit authorizes home writes.
        let mut h=[0;512];let mut payload=vec![0;data.len()];self.dev.read_at(self.tail+HEADER_AT,&mut h)?;self.dev.read_at(self.tail+DATA_AT,&mut payload)?;
        if h!=header||payload!=data{return Err(Error::Corrupt("redo log readback failed"));}
        let mut commit=[0;512];commit[..8].copy_from_slice(COMMIT);commit[8..16].copy_from_slice(&seq.to_le_bytes());
        commit[16..20].copy_from_slice(&u32at(&header,508).to_le_bytes());commit[20..24].copy_from_slice(&data_crc.to_le_bytes());seal(&mut commit);
        self.dev.write_at(self.tail+COMMIT_AT,&commit)?;self.dev.flush()?;
        let mut c=[0;512];self.dev.read_at(self.tail+COMMIT_AT,&mut c)?;
        if c!=commit{return Err(Error::Corrupt("redo commit readback failed"));}
        self.dev.write_at(off,data)?;self.dev.flush()?;
        let mut home=vec![0;data.len()];self.dev.read_at(off,&mut home)?;
        if home!=data{return Err(Error::Corrupt("protected home write readback failed"));}
        self.clear()
    }
}
impl BlockDevice for RedoDevice{
    fn size_bytes(&self)->u64{self.fs_bytes}
    fn is_writable(&self)->bool{!self.failed.load(Ordering::Acquire)}
    fn recoverable_writes(&self)->bool{true}
    fn read_at(&self,off:u64,b:&mut[u8])->Result<()>{
        let _guard=self.lock.lock().map_err(|_|Error::ReadOnly)?;
        if self.failed.load(Ordering::Acquire)||off.checked_add(b.len()as u64).is_none_or(|n|n>self.fs_bytes){return Err(Error::OutOfBounds);}self.dev.read_at(off,b)
    }
    fn write_at(&self,off:u64,b:&[u8])->Result<()>{
        let _guard=self.lock.lock().map_err(|_|Error::ReadOnly)?;
        if self.failed.load(Ordering::Acquire){return Err(Error::ReadOnly);}
        let result=self.write_logged(off,b);if result.is_err(){self.failed.store(true,Ordering::Release);}result
    }
    fn flush(&self)->Result<()>{
        let _guard=self.lock.lock().map_err(|_|Error::ReadOnly)?;
        if self.failed.load(Ordering::Acquire){return Err(Error::ReadOnly);}
        let r=self.dev.flush();if r.is_err(){self.failed.store(true,Ordering::Release);}r
    }
}