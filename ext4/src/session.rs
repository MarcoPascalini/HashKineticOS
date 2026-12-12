//! HKOS's fail-closed boundary around the experimental ext4 mutation engine.
//! Not a physical-drive certification; production VFS mounts remain read-only.
use crate::{prelude::*,block_io::BlockDevice,Filesystem,Error,Result,inode::Inode,runtime::Runtime,sync::Arc};
pub struct Credentials<'a>{pub uid:u32,pub gid:u32,pub supplementary:&'a[u32]}
pub const ROOT:Credentials<'static>=Credentials{uid:0,gid:0,supplementary:&[]};
struct ReadOnly(Arc<dyn BlockDevice>);
impl BlockDevice for ReadOnly{
    fn read_at(&self,o:u64,b:&mut[u8])->Result<()>{self.0.read_at(o,b)}
    fn size_bytes(&self)->u64{self.0.size_bytes()}
}
pub struct Session{fs:Filesystem,not_sync:core::marker::PhantomData<core::cell::Cell<()>>}
impl Session{
    /// Does not repair or clear dirty/error flags. A complete bounded native
    /// audit must pass on a read-only view BEFORE opening the write engine.
    pub fn open(dev:Arc<dyn BlockDevice>,clock:Arc<dyn Runtime>)->Result<Self>{
        if !dev.is_writable(){return Err(Error::ReadOnly);}
        if !dev.recoverable_writes(){return Err(Error::Unsupported("native writes require a provisioned whole-write redo device"));}
        let mut raw=[0u8;1024];dev.read_at(1024,&mut raw)?;
        let u16at=|o|u16::from_le_bytes([raw[o],raw[o+1]]);
        let u32at=|o|u32::from_le_bytes([raw[o],raw[o+1],raw[o+2],raw[o+3]]);
        if u16at(56)!=0xef53{return Err(Error::Corrupt("not ext4"));}
        if u16at(58)!=1 || u32at(96)&4!=0{return Err(Error::NeedsCheck("dirty/error ext4 requires explicit recovery"));}
        if u32at(92)&4==0 || u32at(92)&!0x003c!=0 || u32at(96)&!0x22c2!=0 || u32at(100)&!0x046b!=0 {
            return Err(Error::Unsupported("ext4 features outside validated native write corpus"));
        }
        let ro=Filesystem::mount_with_runtime(Arc::new(ReadOnly(dev.clone())),clock.clone())?;
        if !crate::jbd2::read_superblock(&ro)?.is_some_and(|j|j.is_clean()){
            return Err(Error::NeedsCheck("journal is not clean; explicit recovery required"));
        }
        if !crate::fsck::audit(&ro,4096,65536)?.is_clean(){return Err(Error::NeedsCheck("native ext4 audit found damage"));}
        drop(ro);
        let fs=Filesystem::mount_with_runtime(dev,clock)?;
        if fs.journal.is_none(){return Err(Error::ReadOnly);}
        Ok(Self{fs,not_sync:core::marker::PhantomData})
    }
    fn components<'a>(&self,path:&'a str)->Result<Vec<&'a str>>{
        if !path.starts_with('/')||path.len()>4096{return Err(Error::InvalidArgument("invalid absolute path"));}
        let parts=path[1..].split('/').collect::<Vec<_>>();
        if parts.iter().any(|s|s.is_empty()||*s=="."||*s==".."||s.len()>255||s.as_bytes().contains(&0)){
            return Err(Error::InvalidArgument("invalid path component"));
        }Ok(parts)
    }
    fn access(&self,ino:u32,c:&Credentials<'_>,bits:u16,mutable:bool)->Result<Inode>{
        let n=self.fs.stat_ino(ino)?;
        if n.mode&0o170000==0o120000{return Err(Error::Unsupported("symlink traversal is not authorized"));}
        if mutable||c.uid!=0{
            if mutable&&n.flags&0x30!=0{return Err(Error::ReadOnly);} // IMMUTABLE / APPEND
            let raw=self.fs.read_inode_raw(ino)?;
            let extra=if raw.len()>=130{u16::from_le_bytes([raw[128],raw[129]])as usize}else{0};
            let xat=128usize.checked_add(extra).ok_or(Error::OutOfBounds)?;
            if n.file_acl!=0||raw.get(xat..xat+4)==Some(&0xea020000u32.to_le_bytes()){
                return Err(Error::Unsupported("ACL/xattr-bearing inode writes need security integration"));
            }
        }
        let allowed=if c.uid==0{7}else if c.uid==n.uid{(n.mode>>6)&7}
            else if c.gid==n.gid||c.supplementary.contains(&n.gid){(n.mode>>3)&7}else{n.mode&7};
        if allowed&bits!=bits{return Err(Error::ReadOnly);}
        Ok(n)
    }
    fn parent(&self,path:&str,c:&Credentials<'_>,write:bool)->Result<(u32,String)>{
        let mut parts=self.components(path)?;let Some(name)=parts.pop()else{return Err(Error::InvalidArgument("missing name"));};
        let mut ino=2;
        for part in parts{
            let n=self.access(ino,c,1,false)?;if !n.is_dir(){return Err(Error::NotADirectory);}
            ino=self.fs.lookup_at(ino,part.as_bytes())?;
        }
        let n=self.access(ino,c,if write{3}else{1},write)?;
        if !n.is_dir(){return Err(Error::NotADirectory);}
        Ok((ino,name.into()))
    }
    fn target(&self,path:&str,c:&Credentials<'_>,bits:u16,mutable:bool)->Result<(u32,Inode)>{
        let (parent,name)=self.parent(path,c,false)?;let ino=self.fs.lookup_at(parent,name.as_bytes())?;
        Ok((ino,self.access(ino,c,bits,mutable)?))
    }
    pub fn create(&self,path:&str,mode:u16,c:&Credentials<'_>)->Result<u32>{
        // Non-root creation needs uid/gid stamping in the same transaction.
        // Until the port exposes that atomic operation, fail closed rather
        // than create a root-owned file then chown it in a second commit.
        if c.uid!=0{return Err(Error::Unsupported("non-root creation requires atomic ownership integration"));}
        let (parent,name)=self.parent(path,c,true)?;self.fs.apply_create_at(parent,name.as_bytes(),mode&0o777)
    }
    pub fn mkdir(&self,path:&str,mode:u16,c:&Credentials<'_>)->Result<u32>{
        if c.uid!=0{return Err(Error::Unsupported("non-root creation requires atomic ownership integration"));}
        let (parent,name)=self.parent(path,c,true)?;self.fs.apply_mkdir_at(parent,name.as_bytes(),mode&0o777)
    }
    pub fn pwrite(&self,path:&str,offset:u64,data:&[u8],c:&Credentials<'_>)->Result<u64>{
        let (ino,n)=self.target(path,c,2,true)?;if !n.is_file(){return Err(Error::IsADirectory);}
        self.fs.apply_pwrite_ino(ino,offset,data)
    }
    pub fn read(&self,path:&str,c:&Credentials<'_>)->Result<Vec<u8>>{
        let (ino,n)=self.target(path,c,4,false)?;if !n.is_file(){return Err(Error::IsADirectory);}
        let len=usize::try_from(n.size).map_err(|_|Error::FileTooLarge)?;if len>8*1024*1024{return Err(Error::FileTooLarge);}
        let mut data=vec![0;len];let got=self.fs.read_ino(ino,0,&mut data)?;
        if got!=len{return Err(Error::Corrupt("short ext4 read"));}Ok(data)
    }
    pub fn truncate(&self,path:&str,size:u64,c:&Credentials<'_>)->Result<()>{
        let (ino,_)=self.target(path,c,2,true)?;self.fs.apply_truncate_ino(ino,size)
    }
    fn removable(&self,path:&str,c:&Credentials<'_>)->Result<(u32,String)>{
        let (parent,name)=self.parent(path,c,true)?;let dir=self.fs.stat_ino(parent)?;
        let ino=self.fs.lookup_at(parent,name.as_bytes())?;let n=self.access(ino,c,0,true)?;
        if dir.mode&0o1000!=0&&c.uid!=0&&c.uid!=dir.uid&&c.uid!=n.uid{return Err(Error::ReadOnly);}
        Ok((parent,name))
    }
    pub fn unlink(&self,path:&str,c:&Credentials<'_>)->Result<()>{let(p,n)=self.removable(path,c)?;self.fs.apply_unlink_at(p,n.as_bytes())}
    pub fn rmdir(&self,path:&str,c:&Credentials<'_>)->Result<()>{let(p,n)=self.removable(path,c)?;self.fs.apply_rmdir_at(p,n.as_bytes())}
    pub fn rename(&self,src:&str,dst:&str,c:&Credentials<'_>)->Result<()>{
        let(sp,sn)=self.removable(src,c)?;let(dp,dn)=self.parent(dst,c,true)?;
        self.fs.apply_rename_at(sp,sn.as_bytes(),dp,dn.as_bytes(),false)
    }
    pub fn finish(self)->Result<()>{self.fs.finish()}
}