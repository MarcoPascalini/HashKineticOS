// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Narrow native disposable-image engine: existing same-size resident file only.
//! Not a native port of rust-fs-ntfs; pending Windows logs and all other writes
//! remain unsupported. The external journal supplies tested crash consistency.
use crate::{foreignfs::Source, ntfs_api::{Engine,Operation,StagedIo}, ntfs_validate, ntfs_write};
use alloc::vec::Vec;
pub const NAME: &str = "HKOS-NATIVE.txt";
pub const BEFORE: &[u8] = b"native NTFS before write\n";
pub const AFTER: &[u8] = b"native NTFS after  write\n";
#[derive(Debug)] pub enum Error { Preflight(ntfs_validate::Failure), Mapping(ntfs_validate::Refusal), Plan(ntfs_write::WriteError), Io(crate::ntfs_journal::Error), Unsupported }
struct SourceView<'a>(&'a mut dyn StagedIo);
impl Source for SourceView<'_>{fn len(&self)->u64{self.0.size()}fn read_at(&mut self,o:u64,b:&mut[u8])->bool{self.0.read(o,b).is_ok()}}
pub struct ResidentTestEngine { reference: u64, after: bool }
impl ResidentTestEngine {
    pub fn new(reference:u64)->Self{Self{reference,after:false}}
    fn target(&self,io:&mut dyn StagedIo)->Result<(Vec<u8>,Vec<(u64,usize)>,usize),Error>{
        ntfs_validate::resident_fixture(&mut SourceView(io),self.reference,NAME).map_err(Error::Mapping)
    }
}
impl Engine for ResidentTestEngine {
    type Error=Error;
    fn inspect(&mut self,io:&mut dyn StagedIo,op:&Operation<'_>)->Result<(),Error>{
        // Strict native flags/hibernation/security/geometry/log scan is unchanged.
        ntfs_validate::inspect(&mut SourceView(io),Default::default()).map_err(Error::Preflight)?;
        match op {
            Operation::ReplayWindowsLog=>{
                // Only preflight-qualified EMPTY/CLEAN logs; no pending-log port.
                let (raw,_,sector)=self.target(io)?;
                if ntfs_write::plan_external_journal_test(&raw,sector,self.reference,BEFORE,BEFORE).is_err(){
                    ntfs_write::plan_external_journal_test(&raw,sector,self.reference,AFTER,AFTER).map_err(Error::Plan)?;
                    self.after=true;
                }Ok(())
            },
            Operation::Write{path,bytes} if *path=="/HKOS-NATIVE.txt"&&*bytes==AFTER=>Ok(()),
            _=>Err(Error::Unsupported),
        }
    }
    fn apply(&mut self,io:&mut dyn StagedIo,op:&Operation<'_>)->Result<(),Error>{
        if matches!(op,Operation::ReplayWindowsLog){return Ok(());}
        if self.after{return Ok(());} // Reboot: verified completed fixture, no repeat write.
        let (raw,locations,sector)=self.target(io)?;
        let plan=ntfs_write::plan_external_journal_test(&raw,sector,self.reference,BEFORE,AFTER).map_err(Error::Plan)?;
        let encoded=plan.encode_external_journal_test();let mut n=0;
        for (offset,len) in locations {io.write(offset,&encoded[n..n+len]).map_err(Error::Io)?;n+=len;}
        self.after=true;Ok(())
    }
    fn verify(&mut self,io:&mut dyn StagedIo)->Result<(),Error>{
        ntfs_validate::inspect(&mut SourceView(io),Default::default()).map_err(Error::Preflight)?;
        let (raw,_,sector)=self.target(io)?;let expected=if self.after{AFTER}else{BEFORE};
        ntfs_write::plan_external_journal_test(&raw,sector,self.reference,expected,expected).map_err(Error::Plan)?;Ok(())
    }
}