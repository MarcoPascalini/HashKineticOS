// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Replay upstream Windows-authored fixtures in memory and compare Windows file hashes.
use fs_ntfs::{block_io::BlockIo, fsck, read, attr_io::AttrType};
use sha2::{Digest, Sha256};
struct Memory(Vec<u8>);
impl BlockIo for Memory {
    fn read_exact_at(&mut self,o:u64,b:&mut[u8])->Result<(),String>{let s=usize::try_from(o).map_err(|_|"offset")?;let e=s.checked_add(b.len()).ok_or("overflow")?;let bytes=self.0.get(s..e).ok_or("bounds")?;b.copy_from_slice(bytes);Ok(())}
    fn write_all_at(&mut self,o:u64,b:&[u8])->Result<(),String>{let s=usize::try_from(o).map_err(|_|"offset")?;let e=s.checked_add(b.len()).ok_or("overflow")?;let bytes=self.0.get_mut(s..e).ok_or("bounds")?;bytes.copy_from_slice(b);Ok(())}
    fn size(&self)->u64{self.0.len()as u64}
    fn sync(&mut self)->Result<(),String>{Ok(())}
}
fn main()->Result<(),Box<dyn std::error::Error>>{
    let a:Vec<_>=std::env::args_os().collect();if a.len()!=3{return Err("usage: replay OFFLINE_FIXTURE WINDOWS_MANIFEST".into());}
    for p in &a[1..]{let m=std::fs::symlink_metadata(p)?;if !m.file_type().is_file()||m.len()>256*1024*1024{return Err("bounded regular file required".into());}}
    let mut io=Memory(std::fs::read(&a[1])?);
    let before=fsck::logfile_state_io(&mut io);
    let original=io.0.clone();
    let replay=match fsck::replay_logfile_io(&mut io){
        Ok(report)=>report,
        Err(error)=>{
            assert_eq!(io.0,original,"refused replay modified the fixture");
            println!("{{\"fixture\":{:?},\"result\":\"refused\",\"reason\":{:?},\"unchanged\":true,\"windows_hashes_checked\":0}}",std::path::Path::new(&a[1]).file_name().ok_or("filename")?.to_string_lossy(),error.to_string());
            return Ok(());
        }
    };
    let manifest=std::fs::read_to_string(&a[2])?;let mut count=0;
    let mut expected=std::collections::BTreeSet::new();
    for line in manifest.lines().filter(|l|!l.is_empty()){
        let parts:Vec<_>=line.split('\t').collect();if parts.len()!=3{return Err("invalid manifest".into());}
        let name=format!("/{}",parts[0]);expected.insert(name.clone());
        let rec=read::resolve_path(&mut io,&name)?;let bytes=read::read_attribute_value(&mut io,rec,AttrType::Data,None)?;
        assert_eq!(bytes.len(),parts[1].parse::<usize>()?);
        assert_eq!(format!("{:x}",Sha256::digest(&bytes)),parts[2]);count+=1;
    }
    // Compare the complete workload directory inventory, not just listed hashes.
    let mut found=std::collections::BTreeSet::new();
    for root in read::read_dir_entries(&mut io,5)? {
        if !root.name.starts_with('d') || root.name.len()!=4 {continue;}
        let dir=read::resolve_path(&mut io,&format!("/{}",root.name))?;
        for f in read::read_dir_entries(&mut io,dir)? {if f.name.starts_with('f'){found.insert(format!("/{}/{}",root.name,f.name));}}
    }
    assert_eq!(found,expected,"recovered workload inventory differs from Windows");
    let recovered=io.0.clone();
    // A successful replay retires the log into a clean LFS 1.1 template.
    // Reopening must inspect that state and skip replay when there is no work;
    // asking the raw replay primitive to replay an empty template is not a mount.
    let after=fsck::logfile_state_io(&mut io)?;
    let second=if after.needs_replay(){Some(fsck::replay_logfile_io(&mut io)?)}else{None};
    assert_eq!(io.0,recovered,"second replay is not idempotent");
    println!("{{\"fixture\":{:?},\"result\":\"replayed\",\"before\":{:?},\"replay\":{:?},\"windows_hashes_checked\":{count},\"inventory_matches\":true,\"idempotent\":true,\"second\":{:?}}}",std::path::Path::new(&a[1]).file_name().ok_or("filename")?.to_string_lossy(),format!("{before:?}"),format!("{replay:?}"),format!("{second:?}"));
    Ok(())
}