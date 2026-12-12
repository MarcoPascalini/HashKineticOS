//! Native Rust mutations checked independently by e2fsprogs; no mounted disks.
use hkos_ext4::{block_io::BlockDevice,Filesystem,Error,Result};
use std::{fs::{self,File,OpenOptions},io::{Read,Write,Seek,SeekFrom},path::PathBuf,process::Command,sync::{Arc,Mutex,atomic::{AtomicU32,Ordering}}};
use hkos_ext4::session::{Session,ROOT,Credentials};
use hkos_ext4::redo_device::RedoDevice;
static NEXT:AtomicU32=AtomicU32::new(0);
struct Fixture{dir:PathBuf,image:PathBuf}
impl Fixture{
    fn new()->Self{
        let dir=std::env::temp_dir().join(format!("hkos-native-ext4-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();let image=dir.join("disk.img");File::create(&image).unwrap().set_len(16*1024*1024).unwrap();
        assert!(Command::new(std::env::var_os("HKOS_MKE2FS").expect("set HKOS_MKE2FS"))
            .args(["-q","-t","ext4","-F","-b","4096","-O","^orphan_file"]).arg(&image).arg("4080").status().unwrap().success());
        Self{dir,image}
    }
    fn checker(&self){assert!(Command::new(std::env::var_os("HKOS_E2FSCK").expect("set HKOS_E2FSCK")).args(["-f","-n"]).arg(&self.image).status().unwrap().success());}
}
impl Drop for Fixture{fn drop(&mut self){let _=fs::remove_dir_all(&self.dir);}}
struct Device{file:Mutex<File>,len:u64}
impl Device{fn new(f:&Fixture)->Self{let file=OpenOptions::new().read(true).write(true).open(&f.image).unwrap();let len=file.metadata().unwrap().len();Self{file:Mutex::new(file),len}}}
impl BlockDevice for Device{
    fn size_bytes(&self)->u64{self.len}
    fn is_writable(&self)->bool{true}
    fn read_at(&self,off:u64,b:&mut[u8])->Result<()>{
        if off.checked_add(b.len()as u64).is_none_or(|n|n>self.len){return Err(Error::OutOfBounds);}
        let mut f=self.file.lock().unwrap();f.seek(SeekFrom::Start(off)).and_then(|_|f.read_exact(b)).map_err(|_|Error::Corrupt("host image read error"))
    }
    fn write_at(&self,off:u64,b:&[u8])->Result<()>{
        if off.checked_add(b.len()as u64).is_none_or(|n|n>self.len){return Err(Error::OutOfBounds);}
        let mut f=self.file.lock().unwrap();f.seek(SeekFrom::Start(off)).and_then(|_|f.write_all(b)).map_err(|_|Error::Corrupt("host image write error"))
    }
    fn flush(&self)->Result<()>{self.file.lock().unwrap().sync_all().map_err(|_|Error::Corrupt("host image flush error"))}
}
struct Clock(AtomicU32);
impl hkos_ext4::runtime::Runtime for Clock{
    fn now_unix_seconds(&self)->i64{1796514000}
    fn next_inode_generation(&self)->u32{self.0.fetch_add(1,Ordering::Relaxed)}
}
fn protected(f:&Fixture)->Arc<RedoDevice>{Arc::new(RedoDevice::provision(Arc::new(Device::new(f))).unwrap())}
fn mount(f:&Fixture)->Filesystem{Filesystem::mount_with_runtime(protected(f),Arc::new(Clock(AtomicU32::new(0x12340000)))).unwrap()}
fn read(fs:&Filesystem,path:&str)->Vec<u8>{let ino=fs.lookup_path_bytes(path.as_bytes()).unwrap();let len=fs.stat_ino(ino).unwrap().size as usize;let mut b=vec![0;len];assert_eq!(fs.read_ino(ino,0,&mut b).unwrap(),len);b}
#[test]
fn native_create_pwrite_rename_truncate_and_remove_pass_reference_check(){
    let f=Fixture::new();let fs=mount(&f);assert!(fs.journal.is_some());
    fs.apply_mkdir("/hkos",0o700).unwrap();let ino=fs.apply_create("/hkos/new.txt",0o600).unwrap();
    let payload=vec![0x35;16384+123];fs.apply_pwrite("/hkos/new.txt",0,&payload).unwrap();assert_eq!(read(&fs,"/hkos/new.txt"),payload);
    fs.apply_pwrite("/hkos/new.txt",100,b"native Rust").unwrap();let mut expected=payload;expected[100..111].copy_from_slice(b"native Rust");assert_eq!(read(&fs,"/hkos/new.txt"),expected);
    fs.apply_rename("/hkos/new.txt","/hkos/renamed.txt",false).unwrap();fs.apply_truncate_ino(ino,4097).unwrap();assert_eq!(read(&fs,"/hkos/renamed.txt"),expected[..4097]);
    fs.finish().unwrap();f.checker();let fs=mount(&f);assert_eq!(read(&fs,"/hkos/renamed.txt"),expected[..4097]);
    fs.apply_unlink("/hkos/renamed.txt").unwrap();fs.apply_rmdir("/hkos").unwrap();fs.finish().unwrap();f.checker();
}

#[test]
fn checked_native_session_persists_and_refuses_unauthorized_writes(){
    let f=Fixture::new();let s=Session::open(protected(&f),Arc::new(Clock(AtomicU32::new(1000)))).unwrap();
    s.mkdir("/private",0o700,&ROOT).unwrap();s.create("/private/data",0o600,&ROOT).unwrap();
    s.pwrite("/private/data",0,b"native session",&ROOT).unwrap();
    let other=Credentials{uid:1000,gid:1000,supplementary:&[]};
    assert!(s.pwrite("/private/data",0,b"attack",&other).is_err());
    assert!(s.read("/private/data",&other).is_err());
    assert!(s.create("/private/foreign",0o600,&other).is_err());
    assert!(s.rename("/private/data","/private/stolen",&other).is_err());
    assert!(s.unlink("/private/data",&other).is_err());
    for bad in ["/private/../data","/private//data","/private/./data"]{assert!(s.pwrite(bad,0,b"attack",&ROOT).is_err());}
    assert_eq!(s.read("/private/data",&ROOT).unwrap(),b"native session");
    s.finish().unwrap();f.checker();
    let s=Session::open(protected(&f),Arc::new(Clock(AtomicU32::new(2000)))).unwrap();
    assert_eq!(s.read("/private/data",&ROOT).unwrap(),b"native session");s.finish().unwrap();
}

#[test]
fn unsafe_native_volume_is_refused_without_changing_any_bytes(){
    for (offset,value) in [(58,2u32),(96,0x22c6),(100,0x146b),(32,0)]{
        let f=Fixture::new();let _=protected(&f);let mut b=fs::read(&f.image).unwrap();
        if offset==58{b[1024+offset..1024+offset+2].copy_from_slice(&(value as u16).to_le_bytes());}
        else{b[1024+offset..1024+offset+4].copy_from_slice(&value.to_le_bytes());}
        fs::write(&f.image,&b).unwrap();
        let opened=RedoDevice::open(Arc::new(Device::new(&f))).and_then(|d|Session::open(Arc::new(d),Arc::new(Clock(AtomicU32::new(1000)))));
        assert!(opened.is_err());
        assert!(fs::read(&f.image).unwrap()==b,"refused volume was modified");
    }
}

#[test]
fn immutable_and_append_only_inodes_cannot_be_mutated_even_by_root(){
    for flags in [0x10,0x20]{
        let f=Fixture::new();let fs=mount(&f);fs.apply_create("/keep",0o600).unwrap();fs.apply_pwrite("/keep",0,b"protected",).unwrap();
        let ino=fs.lookup_path_bytes(b"/keep").unwrap();let existing=fs.stat_ino(ino).unwrap().flags;
        fs.apply_set_flags("/keep",existing|flags).unwrap();fs.finish().unwrap();
        let s=Session::open(protected(&f),Arc::new(Clock(AtomicU32::new(1000)))).unwrap();
        assert!(s.pwrite("/keep",0,b"attack",&ROOT).is_err());assert!(s.truncate("/keep",1,&ROOT).is_err());
        assert!(s.rename("/keep","/stolen",&ROOT).is_err());assert!(s.unlink("/keep",&ROOT).is_err());
        assert_eq!(s.read("/keep",&ROOT).unwrap(),b"protected");s.finish().unwrap();f.checker();
    }
}

#[test]
fn incomplete_native_audit_cannot_authorize_writes(){
    let f=Fixture::new();let fs=mount(&f);fs.apply_mkdir("/child",0o700).unwrap();
    assert!(hkos_ext4::fsck::audit(&fs,0,65536).is_err());fs.finish().unwrap();f.checker();
    let fs=mount(&f);assert!(hkos_ext4::fsck::audit(&fs,4096,0).is_err());fs.finish().unwrap();
}

#[test]
fn security_xattr_bearing_inodes_are_refused_not_silently_ignored(){
    let f=Fixture::new();let fs=mount(&f);fs.apply_create("/keep",0o600).unwrap();fs.apply_pwrite("/keep",0,b"protected").unwrap();
    fs.apply_setxattr("/keep","user.test",b"security metadata").unwrap();fs.finish().unwrap();
    let s=Session::open(protected(&f),Arc::new(Clock(AtomicU32::new(1000)))).unwrap();
    assert!(s.pwrite("/keep",0,b"attack",&ROOT).is_err());assert!(s.unlink("/keep",&ROOT).is_err());
    assert_eq!(s.read("/keep",&ROOT).unwrap(),b"protected");s.finish().unwrap();f.checker();
}
#[test]
fn security_symlink_paths_cannot_redirect_native_writes(){
    let f=Fixture::new();let fs=mount(&f);fs.apply_create("/keep",0o600).unwrap();fs.apply_pwrite("/keep",0,b"protected").unwrap();
    fs.apply_symlink("/keep","/alias").unwrap();fs.finish().unwrap();
    let s=Session::open(protected(&f),Arc::new(Clock(AtomicU32::new(1000)))).unwrap();
    assert!(s.pwrite("/alias",0,b"attack",&ROOT).is_err());assert!(s.truncate("/alias",0,&ROOT).is_err());
    assert_eq!(s.read("/keep",&ROOT).unwrap(),b"protected");s.finish().unwrap();f.checker();
}
#[test]
fn security_sticky_directory_refuses_another_users_unlink(){
    let f=Fixture::new();let fs=mount(&f);fs.apply_mkdir("/shared",0o1777).unwrap();fs.apply_create("/shared/keep",0o600).unwrap();
    fs.apply_pwrite("/shared/keep",0,b"owned data").unwrap();fs.apply_chown("/shared/keep",1000,1000).unwrap();fs.finish().unwrap();
    let s=Session::open(protected(&f),Arc::new(Clock(AtomicU32::new(1000)))).unwrap();
    let other=Credentials{uid:2000,gid:2000,supplementary:&[]};let owner=Credentials{uid:1000,gid:1000,supplementary:&[]};
    assert!(s.unlink("/shared/keep",&other).is_err());assert!(s.rename("/shared/keep","/shared/stolen",&other).is_err());
    assert_eq!(s.read("/shared/keep",&owner).unwrap(),b"owned data");s.unlink("/shared/keep",&owner).unwrap();s.finish().unwrap();f.checker();
}

/// Crash model: sector writes become durable in issued order, or are buffered
/// until flush. Failure at every sector/flush event permanently kills the
/// device, so filesystem Drop cannot hide the interruption by clearing flags.
struct CrashState{stable:Vec<u8>,pending:std::collections::BTreeMap<usize,[u8;512]>,events:usize,cut:Option<usize>,dead:bool,buffered:bool,tear:Option<usize>}
struct CrashDevice(Mutex<CrashState>);
impl CrashDevice{
    fn new(bytes:Vec<u8>,cut:Option<usize>,buffered:bool)->Self{Self(Mutex::new(CrashState{stable:bytes,pending:Default::default(),events:0,cut,dead:false,buffered,tear:None}))}
    fn event(s:&mut CrashState)->Result<()>{
        if s.dead{return Err(Error::Corrupt("simulated dead device"));}
        if s.cut==Some(s.events){s.dead=true;return Err(Error::Corrupt("simulated sector/flush interruption"));}
        s.events+=1;Ok(())
    }
}
impl BlockDevice for CrashDevice{
    fn size_bytes(&self)->u64{self.0.lock().unwrap().stable.len()as u64}
    fn is_writable(&self)->bool{true}
    fn read_at(&self,off:u64,out:&mut[u8])->Result<()>{
        let s=self.0.lock().unwrap();if s.dead{return Err(Error::Corrupt("dead device read"));}
        let off=usize::try_from(off).map_err(|_|Error::OutOfBounds)?;let end=off.checked_add(out.len()).ok_or(Error::OutOfBounds)?;
        if end>s.stable.len(){return Err(Error::OutOfBounds);}
        out.copy_from_slice(&s.stable[off..end]);
        for (i,b) in out.iter_mut().enumerate(){let pos=off+i;if let Some(sec)=s.pending.get(&(pos/512)){*b=sec[pos%512];}}
        Ok(())
    }
    fn write_at(&self,off:u64,b:&[u8])->Result<()>{
        let mut s=self.0.lock().unwrap();let off=usize::try_from(off).map_err(|_|Error::OutOfBounds)?;
        if off%512!=0||b.len()%512!=0||off.checked_add(b.len()).is_none_or(|n|n>s.stable.len()){return Err(Error::OutOfBounds);}
        for (i,chunk) in b.chunks_exact(512).enumerate(){
            let pos=off+i*512;
            if let Err(e)=Self::event(&mut s){
                if let Some(n)=s.tear{s.stable[pos..pos+n].copy_from_slice(&chunk[..n]);}
                return Err(e);
            }
            if s.buffered{s.pending.insert(pos/512,chunk.try_into().unwrap());}
            else{s.stable[pos..pos+512].copy_from_slice(chunk);}
        }Ok(())
    }
    fn flush(&self)->Result<()>{
        let mut s=self.0.lock().unwrap();Self::event(&mut s)?;
        for (sector,bytes) in std::mem::take(&mut s.pending){s.stable[sector*512..sector*512+512].copy_from_slice(&bytes);}
        Ok(())
    }
}
#[derive(Clone,Copy,Debug)]enum Mutation{Create,Mkdir,Pwrite,Rename,Truncate,Unlink,Rmdir}
fn mutate(fs:&Filesystem,op:Mutation)->Result<()>{
    match op{
        Mutation::Create=>{fs.apply_create("/new",0o600)?;},
        Mutation::Mkdir=>{fs.apply_mkdir("/newdir",0o700)?;},
        Mutation::Pwrite=>{fs.apply_pwrite("/work/file",0,&vec![0x62;8192])?;},
        Mutation::Rename=>fs.apply_rename("/work/file","/work/moved",false)?,
        Mutation::Truncate=>fs.apply_truncate_ino(fs.lookup_path_bytes(b"/work/file")?,1024)?,
        Mutation::Unlink=>fs.apply_unlink("/work/file")?,
        Mutation::Rmdir=>fs.apply_rmdir("/empty")?,
    }Ok(())
}
fn assert_atomic(fs:&Filesystem,op:Mutation){
    let exists=|p:&[u8]|fs.lookup_path_bytes(p).is_ok();
    match op{
        Mutation::Create=>{if exists(b"/new"){assert!(read(fs,"/new").is_empty());}},
        Mutation::Mkdir=>{if exists(b"/newdir"){assert!(fs.stat_ino(fs.lookup_path_bytes(b"/newdir").unwrap()).unwrap().is_dir());}},
        Mutation::Pwrite=>{let b=read(fs,"/work/file");assert!(b==vec![0x61;8192]||b==vec![0x62;8192]);},
        Mutation::Rename=>{assert_ne!(exists(b"/work/file"),exists(b"/work/moved"));let p=if exists(b"/work/file"){"/work/file"}else{"/work/moved"};assert_eq!(read(fs,p),vec![0x61;8192]);},
        Mutation::Truncate=>{let b=read(fs,"/work/file");assert!(b==vec![0x61;8192]||b==vec![0x61;1024]);},
        Mutation::Unlink=>{if exists(b"/work/file"){assert_eq!(read(fs,"/work/file"),vec![0x61;8192]);}},
        Mutation::Rmdir=>{if exists(b"/empty"){assert!(fs.stat_ino(fs.lookup_path_bytes(b"/empty").unwrap()).unwrap().is_dir());}},
    }
}
#[test]
fn native_sector_cuts_recover_on_the_same_volume_without_any_backup_restore(){
    let f=Fixture::new();let fs=mount(&f);fs.apply_mkdir("/work",0o700).unwrap();fs.apply_mkdir("/empty",0o700).unwrap();
    fs.apply_create("/work/file",0o600).unwrap();fs.apply_pwrite("/work/file",0,&vec![0x61;8192]).unwrap();fs.finish().unwrap();
    let baseline=fs::read(&f.image).unwrap();let mut runs=0;
    for buffered in [false,true]{for op in [Mutation::Create,Mutation::Mkdir,Mutation::Pwrite,Mutation::Rename,Mutation::Truncate,Mutation::Unlink,Mutation::Rmdir]{
        let dev=Arc::new(CrashDevice::new(baseline.clone(),None,buffered));
        let protected=Arc::new(RedoDevice::open(dev.clone()).unwrap());
        let fs=Filesystem::mount_with_runtime(protected,Arc::new(Clock(AtomicU32::new(1000)))).unwrap();
        mutate(&fs,op).unwrap();fs.finish().unwrap();let events=dev.0.lock().unwrap().events;
        for cut in 0..=events{
            let dev=Arc::new(CrashDevice::new(baseline.clone(),Some(cut),buffered));
            if let Ok(d)=RedoDevice::open(dev.clone()){
                if let Ok(fs)=Filesystem::mount_with_runtime(Arc::new(d),Arc::new(Clock(AtomicU32::new(1000)))){let _=mutate(&fs,op);let _=fs.finish();}
            }
            let stable=dev.0.lock().unwrap().stable.clone();fs::write(&f.image,&stable).unwrap();
            let protected=RedoDevice::open(Arc::new(Device::new(&f))).unwrap_or_else(|e|panic!("redo {op:?} buffered={buffered} cut={cut}/{events}: {e:?}"));
            let recovered=Filesystem::mount_recovering(Arc::new(protected)).unwrap_or_else(|e|panic!("JBD2 {op:?} buffered={buffered} cut={cut}/{events}: {e:?}"));
            assert_atomic(&recovered,op);recovered.finish_native_recovery().unwrap();
            let out=Command::new(std::env::var_os("HKOS_E2FSCK").unwrap()).args(["-f","-n"]).arg(&f.image).output().unwrap();
            assert!(out.status.success(),"fsck {op:?} buffered={buffered} cut={cut}/{events}: {} {}",String::from_utf8_lossy(&out.stdout),String::from_utf8_lossy(&out.stderr));
            runs+=1;
        }
        println!("native sector-cut sweep {op:?} buffered={buffered}: {} boundaries",events+1);
    }}
    assert!(runs>1728);
    println!("native sector/flush cases: {runs}; same-volume recovery; backup restores: 0");
}

#[test]
fn raw_devices_and_unowned_or_full_partition_trailers_are_refused_unchanged(){
    let f=Fixture::new();let baseline=fs::read(&f.image).unwrap();
    assert!(Session::open(Arc::new(Device::new(&f)),Arc::new(Clock(AtomicU32::new(1000)))).is_err());
    assert_eq!(fs::read(&f.image).unwrap(),baseline);
    let mut foreign=baseline;let tail=foreign.len()-65536;foreign[tail+8192..tail+8704].fill(0x5a);fs::write(&f.image,&foreign).unwrap();
    assert!(RedoDevice::provision(Arc::new(Device::new(&f))).is_err());assert_eq!(fs::read(&f.image).unwrap(),foreign);
    assert!(Command::new(std::env::var_os("HKOS_MKE2FS").unwrap()).args(["-q","-t","ext4","-F","-b","4096","-O","^orphan_file"]).arg(&f.image).arg("4096").status().unwrap().success());
    let full=fs::read(&f.image).unwrap();assert!(RedoDevice::provision(Arc::new(Device::new(&f))).is_err());assert_eq!(fs::read(&f.image).unwrap(),full);
}
fn changed_superblock(baseline:&[u8])->Vec<u8>{
    let mut sb=baseline[1024..2048].to_vec();sb[44..48].copy_from_slice(&1770000000u32.to_le_bytes());
    let c=hkos_ext4::checksum::linux_crc32c(!0,&sb[..1020]);sb[1020..].copy_from_slice(&c.to_le_bytes());sb
}
#[test]
fn intra_sector_tears_recover_old_or_new_superblock_without_a_backup(){
    let f=Fixture::new();let _=protected(&f);let baseline=fs::read(&f.image).unwrap();let next=changed_superblock(&baseline);
    let mut runs=0;
    for buffered in [false,true]{
        let raw=Arc::new(CrashDevice::new(baseline.clone(),None,buffered));let d=RedoDevice::open(raw.clone()).unwrap();d.write_at(1024,&next).unwrap();let events=raw.0.lock().unwrap().events;
        for prefix in [1,63,255,511]{for cut in 0..=events{
            let raw=Arc::new(CrashDevice::new(baseline.clone(),Some(cut),buffered));raw.0.lock().unwrap().tear=Some(prefix);
            let d=RedoDevice::open(raw.clone()).unwrap();let _=d.write_at(1024,&next);
            let stable=raw.0.lock().unwrap().stable.clone();let reboot=Arc::new(CrashDevice::new(stable,None,false));let recovered=RedoDevice::open(reboot.clone()).unwrap();
            let mut sb=vec![0;1024];recovered.read_at(1024,&mut sb).unwrap();assert!(sb==baseline[1024..2048]||sb==next,"intra-sector tear prefix={prefix} cut={cut} buffered={buffered}");runs+=1;
        }}
    }
    assert_eq!(runs,96);println!("intra-sector tears: {runs}; automatic same-volume old/new recovery");
}
#[test]
fn replay_itself_can_lose_power_again_and_still_recover_without_backup(){
    let f=Fixture::new();let _=protected(&f);let baseline=fs::read(&f.image).unwrap();let next=changed_superblock(&baseline);
    let raw=Arc::new(CrashDevice::new(baseline,Some(7),false));let d=RedoDevice::open(raw.clone()).unwrap();assert!(d.write_at(1024,&next).is_err());
    let torn=raw.0.lock().unwrap().stable.clone();assert_ne!(&torn[1024..2048],&next);
    let full=Arc::new(CrashDevice::new(torn.clone(),None,false));let _=RedoDevice::open(full.clone()).unwrap();let events=full.0.lock().unwrap().events;
    for buffered in [false,true]{for cut in 0..=events{
        let failing=Arc::new(CrashDevice::new(torn.clone(),Some(cut),buffered));let _=RedoDevice::open(failing.clone());
        let stable=failing.0.lock().unwrap().stable.clone();let reboot=Arc::new(CrashDevice::new(stable,None,false));let d=RedoDevice::open(reboot.clone()).unwrap();
        let mut sb=vec![0;1024];d.read_at(1024,&mut sb).unwrap();assert_eq!(sb,next,"replay cut={cut} buffered={buffered}");
    }}
    fs::write(&f.image,&full.0.lock().unwrap().stable).unwrap();f.checker();
}
#[test]
fn damaged_committed_payload_and_forged_out_of_bounds_redo_fail_closed(){
    let f=Fixture::new();let _=protected(&f);let baseline=fs::read(&f.image).unwrap();let next=changed_superblock(&baseline);
    let raw=Arc::new(CrashDevice::new(baseline,Some(7),false));let d=RedoDevice::open(raw.clone()).unwrap();assert!(d.write_at(1024,&next).is_err());let torn=raw.0.lock().unwrap().stable.clone();let tail=torn.len()-65536;
    let mut damaged=torn.clone();damaged[tail+2048+44]^=1;
    let corrupt=Arc::new(CrashDevice::new(damaged.clone(),None,false));assert!(RedoDevice::open(corrupt.clone()).is_err());assert_eq!(corrupt.0.lock().unwrap().stable,damaged);
    let mut forged=torn;forged[tail+1024+16..tail+1024+24].copy_from_slice(&(tail as u64-512).to_le_bytes());
    let hcrc=hkos_ext4::checksum::linux_crc32c(!0,&forged[tail+1024..tail+1024+508]);forged[tail+1024+508..tail+1536].copy_from_slice(&hcrc.to_le_bytes());
    forged[tail+1536+16..tail+1536+20].copy_from_slice(&hcrc.to_le_bytes());let ccrc=hkos_ext4::checksum::linux_crc32c(!0,&forged[tail+1536..tail+1536+508]);forged[tail+1536+508..tail+2048].copy_from_slice(&ccrc.to_le_bytes());
    let corrupt=Arc::new(CrashDevice::new(forged.clone(),None,false));assert!(RedoDevice::open(corrupt.clone()).is_err());assert_eq!(corrupt.0.lock().unwrap().stable,forged);
}