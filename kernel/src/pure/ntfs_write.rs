// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! First native NTFS mutation primitive: a bounded, compare-before-write,
//! same-length resident $DATA after-image. This module has NO disk write API.
//! A future coordinator MUST authorize against $Secure, implement $LogFile,
//! timestamps/parent-index/USN updates and dirty-state recovery before publishing.
use alloc::vec::Vec;
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum WriteError{Bounds,TornRecord,StaleReference,Unsupported,DataChanged,InvalidLsn}
type Result<T>=core::result::Result<T,WriteError>;
/// Validated non-sparse physical runs, usable by a future native allocator.
/// Validation is NOT allocation ownership, ACL authorization or a write permit.
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub struct DataRun { pub vcn:u64, pub lcn:u64, pub clusters:u64 }
pub fn validate_nonresident_runs(mapping:&[u8],cluster:u64,volume_clusters:u64,
    allocated:u64,data:u64,initialized:u64)->Result<Vec<DataRun>>{
    if !cluster.is_power_of_two()||cluster<512||cluster>65536||volume_clusters==0
        ||allocated==0||allocated%cluster!=0||initialized>data||data>allocated {
        return Err(WriteError::Bounds);
    }
    let mut at=0usize;let mut vcn=0u64;let mut previous=0i128;let mut runs:Vec<DataRun>=Vec::new();
    loop {
        let header=*mapping.get(at).ok_or(WriteError::Bounds)?;at+=1;
        if header==0 { break; }
        let n=(header&15)as usize;let d=(header>>4)as usize;
        if n==0||n>8||d==0||d>8{return Err(WriteError::Unsupported);}
        if runs.len()>=1024{return Err(WriteError::Bounds);}
        let end=at.checked_add(n+d).ok_or(WriteError::Bounds)?;
        let bytes=mapping.get(at..end).ok_or(WriteError::Bounds)?;
        let mut count=0u64;for(i,b)in bytes[..n].iter().enumerate(){count|=(*b as u64)<<(i*8);}
        if count==0{return Err(WriteError::Bounds);}
        let mut delta=0i128;for(i,b)in bytes[n..].iter().enumerate(){delta|=(*b as i128)<<(i*8);}
        if bytes[n+d-1]&128!=0{delta-=1i128<<(d*8);}
        let signed=previous.checked_add(delta).ok_or(WriteError::Bounds)?;
        let lcn=u64::try_from(signed).map_err(|_|WriteError::Bounds)?;
        let limit=lcn.checked_add(count).ok_or(WriteError::Bounds)?;
        // Cluster zero contains the boot sector and is never ordinary file data.
        if lcn==0||limit>volume_clusters{return Err(WriteError::Bounds);}
        for old in &runs{if lcn<old.lcn+old.clusters&&old.lcn<limit{return Err(WriteError::Bounds);}}
        runs.push(DataRun{vcn,lcn,clusters:count});vcn=vcn.checked_add(count).ok_or(WriteError::Bounds)?;
        previous=signed;at=end;
    }
    if vcn.checked_mul(cluster)!=Some(allocated){return Err(WriteError::Bounds);}
    Ok(runs)
}
fn u16at(b:&[u8],o:usize)->Result<u16>{Ok(u16::from_le_bytes(b.get(o..o+2).ok_or(WriteError::Bounds)?.try_into().map_err(|_|WriteError::Bounds)?))}
fn u32at(b:&[u8],o:usize)->Result<u32>{Ok(u32::from_le_bytes(b.get(o..o+4).ok_or(WriteError::Bounds)?.try_into().map_err(|_|WriteError::Bounds)?))}
fn u64at(b:&[u8],o:usize)->Result<u64>{Ok(u64::from_le_bytes(b.get(o..o+8).ok_or(WriteError::Bounds)?.try_into().map_err(|_|WriteError::Bounds)?))}
pub(crate) fn decode(raw:&[u8],sector:usize)->Result<(Vec<u8>,usize,u16)>{
    if !matches!(sector,512|4096)||!matches!(raw.len(),512|1024|2048|4096)||raw.len()<sector||raw.len()%sector!=0||raw.get(..4)!=Some(b"FILE"){return Err(WriteError::Unsupported);}
    let usa=u16at(raw,4)?as usize;let count=u16at(raw,6)?as usize;let first=u16at(raw,20)?as usize;
    let end=usa.checked_add(count.checked_mul(2).ok_or(WriteError::Bounds)?).ok_or(WriteError::Bounds)?;
    if count!=raw.len()/sector+1||usa<48||usa%2!=0||end>first||end>sector-2||first%8!=0||first<56||first>=raw.len(){return Err(WriteError::Bounds);}
    let seq=u16at(raw,usa)?;if seq==0||seq==0xffff{return Err(WriteError::TornRecord);}
    let mut b=raw.to_vec();
    for i in 1..count{
        let at=i*sector-2;if u16at(raw,at)?!=seq{return Err(WriteError::TornRecord);}
        b[at..at+2].copy_from_slice(&u16at(raw,usa+i*2)?.to_le_bytes());
    }Ok((b,usa,seq))
}
fn encode(mut b:Vec<u8>,usa:usize,sector:usize,seq:u16)->Vec<u8>{
    b[usa..usa+2].copy_from_slice(&seq.to_le_bytes());
    for i in 1..=b.len()/sector{
        let at=i*sector-2;let saved=[b[at],b[at+1]];b[usa+i*2..usa+i*2+2].copy_from_slice(&saved);b[at..at+2].copy_from_slice(&seq.to_le_bytes());
    }b
}
/// An in-memory plan, NOT authorization to mutate a volume. The before-image
/// must still match disk under exclusive ownership when the coordinator commits.
pub struct ResidentOverwrite{
    before:Vec<u8>,after:Vec<u8>,usa:usize,sector:usize,usn:u16,old_lsn:u64,
    pub file_reference:u64,pub security_id:u32,pub parent_references:Vec<u64>,
}
impl ResidentOverwrite{
    pub fn before_record(&self)->&[u8]{&self.before}
    /// Disposable native test only: an external HKOS journal protects this
    /// same-size overwrite. Preserve the old Windows LSN; never invent an LFS
    /// transaction that was not actually written to $LogFile. Not production API.
    #[cfg(feature = "ntfs-write-test")]
    pub(crate) fn encode_external_journal_test(&self)->Vec<u8>{
        let next=self.usn.wrapping_add(1);let next=if next==0||next==0xffff{1}else{next};
        encode(self.after.clone(),self.usa,self.sector,next)
    }
    /// Only the future $LogFile coordinator may supply a durable transaction LSN.
    /// LSN wrap/reuse is deliberately unsupported rather than guessed.
    pub fn encode_with_lsn(&self,lsn:u64)->Result<Vec<u8>>{
        if lsn==0||lsn<=self.old_lsn{return Err(WriteError::InvalidLsn);}
        let mut b=self.after.clone();b[8..16].copy_from_slice(&lsn.to_le_bytes());
        let next=self.usn.wrapping_add(1);let next=if next==0||next==0xffff{1}else{next};
        Ok(encode(b,self.usa,self.sector,next))
    }
}
pub fn plan_resident_overwrite(raw:&[u8],sector:usize,file_reference:u64,expected:&[u8],replacement:&[u8])->Result<ResidentOverwrite>{
    plan_resident_inner(raw,sector,file_reference,expected,replacement,true)
}
/// NTFS filename sizes are cached and may legally lag the $DATA size. The
/// disposable same-size profile preserves those caches, never allocates space,
/// and still compares the authoritative resident $DATA and every before-byte.
#[cfg(feature = "ntfs-write-test")]
pub(crate) fn plan_external_journal_test(raw:&[u8],sector:usize,file_reference:u64,expected:&[u8],replacement:&[u8])->Result<ResidentOverwrite>{
    plan_resident_inner(raw,sector,file_reference,expected,replacement,false)
}
fn plan_resident_inner(raw:&[u8],sector:usize,file_reference:u64,expected:&[u8],replacement:&[u8],check_cached_size:bool)->Result<ResidentOverwrite>{
    let record=file_reference&0x0000_ffff_ffff_ffff;let sequence=(file_reference>>48)as u16;
    if record<24||record>u32::MAX as u64||expected.len()!=replacement.len(){return Err(WriteError::Unsupported);}
    let (mut b,usa,usn)=decode(raw,sector)?;
    if u16at(&b,16)?!=sequence||sequence==0||u32at(&b,44)?as u64!=record{return Err(WriteError::StaleReference);}
    if u16at(&b,22)?!=1||u16at(&b,18)?!=1||u64at(&b,32)?!=0{return Err(WriteError::Unsupported);}
    let used=u32at(&b,24)?as usize;let allocated=u32at(&b,28)?as usize;
    let mut at=u16at(&b,20)?as usize;if allocated!=b.len()||used>b.len()||used<at+4{return Err(WriteError::Bounds);}
    let mut data=None;let mut security=None;let mut parents=Vec::new();let mut terminated=false;
    while at+4<=used{
        let kind=u32at(&b,at)?;if kind==0xffff_ffff{terminated=true;break;}
        let len=u32at(&b,at+4)?as usize;let end=at.checked_add(len).ok_or(WriteError::Bounds)?;
        if len<24||len%8!=0||end>used{return Err(WriteError::Bounds);}
        if b[at+8]!=0||b[at+9]!=0||u16at(&b,at+12)?!=0{return Err(WriteError::Unsupported);}
        let voff=u16at(&b,at+20)?as usize;let vlen=u32at(&b,at+16)?as usize;
        let start=at.checked_add(voff).ok_or(WriteError::Bounds)?;let vend=start.checked_add(vlen).ok_or(WriteError::Bounds)?;
        if voff<24||vend>end{return Err(WriteError::Bounds);}
        let value=&b[start..vend];
        match kind{
            0x10=>{
                if security.is_some()||vlen!=72{return Err(WriteError::Unsupported);}
                // Read-only, reparse, sparse, compressed and encrypted files
                // require dedicated semantics and must never be silently edited.
                if u32at(value,32)?&(1|0x400|0x200|0x800|0x4000)!=0{return Err(WriteError::Unsupported);}
                security=Some(u32at(value,52)?);
            },
            0x30=>{
                if vlen<66||value[64]==0||66+(value[64]as usize)*2!=vlen||value[65]>3{return Err(WriteError::Bounds);}
                if u32at(value,56)?&(1|0x400|0x200|0x800|0x4000)!=0{return Err(WriteError::Unsupported);}
                if check_cached_size&&u64at(value,48)?!=expected.len()as u64{return Err(WriteError::DataChanged);}
                parents.push(u64at(value,0)?);
            },
            0x80=>{
                if data.is_some(){return Err(WriteError::Unsupported);}
                if value!=expected{return Err(WriteError::DataChanged);}
                data=Some((start,vend));
            },
            _=>return Err(WriteError::Unsupported), // ADS, attribute lists, old ACLs, indexes, etc.
        }
        at=end;
    }
    if !terminated||parents.is_empty(){return Err(WriteError::Bounds);}
    let security_id=security.ok_or(WriteError::Unsupported)?;let (start,end)=data.ok_or(WriteError::Unsupported)?;
    let old_lsn=u64at(&b,8)?;b[start..end].copy_from_slice(replacement);
    Ok(ResidentOverwrite{before:raw.to_vec(),after:b,usa,sector,usn,old_lsn,file_reference,security_id,parent_references:parents})
}

#[cfg(test)]
mod tests{
    use super::*;use alloc::vec;
    #[test]fn nonresident_foreign_runlists_accept_fragmentation_and_signed_backward_offsets(){
        let runs=validate_nonresident_runs(&[0x11,2,10,0x11,3,251,0],4096,100,20480,18000,17000).unwrap();
        assert_eq!(runs,vec![DataRun{vcn:0,lcn:10,clusters:2},DataRun{vcn:2,lcn:5,clusters:3}]);
    }
    #[test]fn nonresident_runs_refuse_sparse_overlap_boot_sector_and_out_of_volume(){
        for mapping in [&[0x01,2,0][..],&[0x11,2,0,0],&[0x11,2,99,0],&[0x11,2,10,0x11,2,255,0]]{
            assert!(validate_nonresident_runs(mapping,4096,100,16384,8192,8192).is_err());
        }
    }
    #[test]fn nonresident_runs_refuse_truncation_size_mismatch_and_uninitialized_exposure(){
        assert!(validate_nonresident_runs(&[0x11,2,10],4096,100,8192,8192,8192).is_err());
        assert!(validate_nonresident_runs(&[0x11,2,10,0],4096,100,4096,4096,4096).is_err());
        assert!(validate_nonresident_runs(&[0x11,2,10,0],4096,100,8192,4096,4097).is_err());
    }
    const REF:u64=(7u64<<48)|24;
    fn attr(b:&mut[u8],at:usize,kind:u32,value:&[u8])->usize{
        let len=(24+value.len()+7)&!7;b[at..at+4].copy_from_slice(&kind.to_le_bytes());b[at+4..at+8].copy_from_slice(&(len as u32).to_le_bytes());
        b[at+16..at+20].copy_from_slice(&(value.len()as u32).to_le_bytes());b[at+20..at+22].copy_from_slice(&24u16.to_le_bytes());b[at+24..at+24+value.len()].copy_from_slice(value);at+len
    }
    fn logical()->Vec<u8>{
        let mut b=vec![0;1024];b[..4].copy_from_slice(b"FILE");b[4..6].copy_from_slice(&48u16.to_le_bytes());b[6..8].copy_from_slice(&3u16.to_le_bytes());
        b[8..16].copy_from_slice(&0x100u64.to_le_bytes());b[16..18].copy_from_slice(&7u16.to_le_bytes());b[18..20].copy_from_slice(&1u16.to_le_bytes());
        b[20..22].copy_from_slice(&64u16.to_le_bytes());b[22..24].copy_from_slice(&1u16.to_le_bytes());b[28..32].copy_from_slice(&1024u32.to_le_bytes());b[44..48].copy_from_slice(&24u32.to_le_bytes());
        let mut standard=[0;72];standard[52..56].copy_from_slice(&42u32.to_le_bytes());let at=attr(&mut b,64,0x10,&standard);
        let mut name=[0;82];name[..8].copy_from_slice(&((5u64<<48)|5).to_le_bytes());name[48..56].copy_from_slice(&512u64.to_le_bytes());name[64]=8;name[65]=1;
        for (i,ch)in "file.txt".encode_utf16().enumerate(){name[66+i*2..68+i*2].copy_from_slice(&ch.to_le_bytes());}
        let at=attr(&mut b,at,0x30,&name);let at=attr(&mut b,at,0x80,&vec![b'a';512]);b[at..at+4].copy_from_slice(&0xffff_ffffu32.to_le_bytes());b[24..28].copy_from_slice(&((at+8)as u32).to_le_bytes());b
    }
    fn disk(b:Vec<u8>)->Vec<u8>{encode(b,48,512,3)}
    #[test]fn resident_replacement_updates_sector_fixups_and_preserves_security_and_name(){
        let original=logical();let raw=disk(original.clone());let plan=plan_resident_overwrite(&raw,512,REF,&vec![b'a';512],&vec![b'z';512]).unwrap();
        assert_eq!(plan.before_record(),raw);assert_eq!(plan.security_id,42);assert_eq!(plan.parent_references,vec![(5u64<<48)|5]);
        let encoded=plan.encode_with_lsn(0x101).unwrap();assert_eq!(u16at(&encoded,510),Ok(4));assert_eq!(u16at(&encoded,1022),Ok(4));
        let (decoded,_,_)=decode(&encoded,512).unwrap();assert_eq!(&decoded[64..272],&original[64..272]);assert_eq!(&decoded[296..808],&vec![b'z';512]);assert_eq!(u64at(&decoded,8),Ok(0x101));
        assert!(plan.encode_with_lsn(0).is_err());assert!(plan.encode_with_lsn(0x100).is_err());
    }
    #[test]fn stale_data_stale_references_and_resizing_are_refused(){
        let raw=disk(logical());for reference in [REF+1,REF^(1u64<<48)]{assert!(plan_resident_overwrite(&raw,512,reference,&vec![b'a';512],&vec![b'z';512]).is_err());}
        assert!(plan_resident_overwrite(&raw,512,REF,&vec![b'x';512],&vec![b'z';512]).is_err());assert!(plan_resident_overwrite(&raw,512,REF,&vec![b'a';512],b"resize").is_err());
    }
    #[cfg(feature = "ntfs-write-test")]
    #[test]fn experimental_same_size_overwrite_preserves_stale_filename_cache_and_windows_lsn(){
        let mut b=logical();b[232..240].copy_from_slice(&0u64.to_le_bytes());let raw=disk(b.clone());
        assert!(plan_resident_overwrite(&raw,512,REF,&vec![b'a';512],&vec![b'z';512]).is_err());
        let p=plan_external_journal_test(&raw,512,REF,&vec![b'a';512],&vec![b'z';512]).unwrap();
        let after=p.encode_external_journal_test();let (decoded,_,_)=decode(&after,512).unwrap();
        assert_eq!(u64at(&decoded,8),Ok(0x100));assert_eq!(&decoded[64..272],&b[64..272]);
        assert_eq!(&decoded[296..808],&vec![b'z';512]);
        assert!(plan_external_journal_test(&raw,512,REF,&vec![b'x';512],&vec![b'z';512]).is_err());
        assert!(plan_external_journal_test(&raw,512,REF,&vec![b'a';512],b"resize").is_err());
    }
    #[test]fn all_reserved_metadata_records_are_refused(){
        for n in 0..24u32{let mut b=logical();b[44..48].copy_from_slice(&n.to_le_bytes());assert!(plan_resident_overwrite(&disk(b),512,(7u64<<48)|n as u64,&vec![b'a';512],&vec![b'z';512]).is_err());}
    }
    #[test]fn torn_update_sequences_and_hostile_record_lengths_are_refused(){
        let mut raw=disk(logical());raw[511]^=1;assert!(matches!(plan_resident_overwrite(&raw,512,REF,&vec![b'a';512],&vec![b'z';512]),Err(WriteError::TornRecord)));
        for (o,bytes)in [(6,vec![255,255]),(24,vec![255;4]),(68,vec![0;4]),(32,vec![1;8])]{let mut b=logical();b[o..o+bytes.len()].copy_from_slice(&bytes);assert!(plan_resident_overwrite(&disk(b),512,REF,&vec![b'a';512],&vec![b'z';512]).is_err());}
    }
    #[test]fn readonly_reparse_sparse_compressed_encrypted_and_nonresident_files_are_refused(){
        for flags in [1u32,0x400,0x200,0x800,0x4000]{let mut b=logical();b[120..124].copy_from_slice(&flags.to_le_bytes());assert!(plan_resident_overwrite(&disk(b),512,REF,&vec![b'a';512],&vec![b'z';512]).is_err());}
        let mut b=logical();b[272+8]=1;assert!(plan_resident_overwrite(&disk(b),512,REF,&vec![b'a';512],&vec![b'z';512]).is_err());
    }
    #[test]fn directories_and_metadata_view_indexes_never_become_mutable(){
        for flags in [3u16,9,13]{let mut b=logical();b[22..24].copy_from_slice(&flags.to_le_bytes());
            assert!(matches!(plan_resident_overwrite(&disk(b),512,REF,&vec![b'a';512],&vec![b'z';512]),Err(WriteError::Unsupported)));}
    }
}