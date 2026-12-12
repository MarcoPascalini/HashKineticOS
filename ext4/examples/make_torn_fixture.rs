//! Test-only producer of a NEW torn image; never changes its source or a drive.
use hkos_ext4::{block_io::BlockDevice,redo_device::RedoDevice,session::{Session,ROOT},Error,Result};
use std::{fs::{self,OpenOptions},io::Write,path::Path,sync::{Arc,Mutex,atomic::{AtomicU32,Ordering}}};
struct State{bytes:Vec<u8>,events:usize,cut:Option<usize>,dead:bool}
struct Memory(Mutex<State>);
impl Memory{
    fn event(s:&mut State)->Result<()>{if s.dead||s.cut==Some(s.events){s.dead=true;return Err(Error::Corrupt("injected power loss"));}s.events+=1;Ok(())}
}
impl BlockDevice for Memory{
    fn size_bytes(&self)->u64{self.0.lock().unwrap().bytes.len()as u64}
    fn is_writable(&self)->bool{!self.0.lock().unwrap().dead}
    fn read_at(&self,off:u64,b:&mut[u8])->Result<()>{
        let s=self.0.lock().unwrap();if s.dead{return Err(Error::ReadOnly);}
        let off=usize::try_from(off).map_err(|_|Error::OutOfBounds)?;let end=off.checked_add(b.len()).ok_or(Error::OutOfBounds)?;
        b.copy_from_slice(s.bytes.get(off..end).ok_or(Error::OutOfBounds)?);Ok(())
    }
    fn write_at(&self,off:u64,b:&[u8])->Result<()>{
        let mut s=self.0.lock().unwrap();let off=usize::try_from(off).map_err(|_|Error::OutOfBounds)?;
        if off%512!=0||b.len()%512!=0||off.checked_add(b.len()).is_none_or(|n|n>s.bytes.len()){return Err(Error::OutOfBounds);}
        for (i,chunk)in b.chunks_exact(512).enumerate(){Self::event(&mut s)?;let at=off+i*512;s.bytes[at..at+512].copy_from_slice(chunk);}Ok(())
    }
    fn flush(&self)->Result<()>{Self::event(&mut self.0.lock().unwrap())}
}
struct Clock(AtomicU32);
impl hkos_ext4::runtime::Runtime for Clock{
    fn now_unix_seconds(&self)->i64{1796514000}
    fn next_inode_generation(&self)->u32{self.0.fetch_add(1,Ordering::Relaxed)}
}
fn main()->std::result::Result<(),Box<dyn std::error::Error>>{
    let args:Vec<_>=std::env::args_os().collect();if args.len()!=3{return Err("usage: make_torn_fixture MARKED_SOURCE.img NEW_TORN.img".into());}
    let source=Path::new(&args[1]);let target=Path::new(&args[2]);let meta=fs::symlink_metadata(source)?;
    if !meta.file_type().is_file()||meta.len()!=32*1024*1024{return Err("source must be a regular 32 MiB disposable image".into());}
    let original=fs::read(source)?;
    if &original[1128..1144]!=b"HKOS-EXT4-WRITE!"{return Err("source is not the marked disposable fixture".into());}
    let raw=Arc::new(Memory(Mutex::new(State{bytes:original.clone(),events:0,cut:None,dead:false})));
    let protected=Arc::new(RedoDevice::provision(raw.clone())?);
    {let mut s=raw.0.lock().unwrap();s.events=0;s.cut=Some(7);}
    let session=Session::open(protected,Arc::new(Clock(AtomicU32::new(0x12340000))))?;
    if session.mkdir("/interrupted",0o700,&ROOT).is_ok(){return Err("power-loss injection did not fire".into());}
    drop(session);
    let torn=raw.0.lock().unwrap().bytes.clone();let sb=&torn[1024..2048];
    let expected=u32::from_le_bytes(sb[1020..].try_into()?);
    if hkos_ext4::checksum::linux_crc32c(!0,&sb[..1020])==expected{return Err("expected a torn primary superblock checksum".into());}
    if fs::read(source)?!=original{return Err("source preservation failed".into());}
    let mut output=OpenOptions::new().write(true).create_new(true).open(target)?;output.write_all(&torn)?;output.sync_all()?;
    if fs::read(target)?!=torn{return Err("torn fixture readback failed".into());}
    println!("HKOS_TORN_FIXTURE_CREATED primary_checksum=invalid redo_commit=durable source=unchanged backup_restore=none");Ok(())
}