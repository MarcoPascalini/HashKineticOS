// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Read-only, bounded NTFS write preflight. Successful inspection is NOT write
//! authorization: native LFS transactions/recovery, ACL enforcement, device
//! ownership and Windows/physical-drive validation are still required.
use alloc::{vec,vec::Vec,collections::BTreeSet};
use crate::foreignfs::Source;
#[cfg(test)]
#[path = "ntfs_image_tests.rs"]
mod image_tests;
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum Refusal{Io,Bounds,Budget,Malformed,TornMetadata,Unsupported,BackupBootMismatch,MirrorMismatch,DirtyVolume,VolumeFlags,LogNeedsRecovery,LogConflict,Hibernated,HibernationUncertain,AllocationMismatch,SecurityDamage,BadClusters}
type Result<T>=core::result::Result<T,Refusal>;
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum Stage{Boot,BackupBoot,Mft,Mirror,Volume,UpCase,Security,Allocation,BadClusters,Records,Log}
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub struct Failure{pub stage:Stage,pub reason:Refusal}
#[derive(Debug,Clone,Copy)]
pub struct Limits{pub max_records:u64,pub max_bytes:u64}
impl Default for Limits{fn default()->Self{Self{max_records:4096,max_bytes:16*1024*1024}}}
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum LogState{FreshEmpty,CleanRestart}
#[derive(Debug,Clone,Copy)]
pub struct Geometry{pub sector:u64,pub cluster:u64,pub clusters:u64,pub record:usize,pub index:usize,pub mft:u64,pub mirror:u64,pub serial:u64,pub backup:u64}
#[derive(Debug)]
pub struct Preflight{pub geometry:Geometry,pub records_checked:u64,pub bytes_read:u64,pub security_descriptors:usize,pub log:LogState,pub inactive_hiberfile:bool}
fn u16at(b:&[u8],o:usize)->Result<u16>{Ok(u16::from_le_bytes(b.get(o..o+2).ok_or(Refusal::Bounds)?.try_into().map_err(|_|Refusal::Bounds)?))}
fn u32at(b:&[u8],o:usize)->Result<u32>{Ok(u32::from_le_bytes(b.get(o..o+4).ok_or(Refusal::Bounds)?.try_into().map_err(|_|Refusal::Bounds)?))}
fn u64at(b:&[u8],o:usize)->Result<u64>{Ok(u64::from_le_bytes(b.get(o..o+8).ok_or(Refusal::Bounds)?.try_into().map_err(|_|Refusal::Bounds)?))}
fn record_size(raw:u8,cluster:u64)->Result<usize>{
    let n=raw as i8;let size=if n<0{1u64.checked_shl(-(n as i16)as u32)}else{(n as u64).checked_mul(cluster)}.ok_or(Refusal::Bounds)?;
    if !(512..=4096).contains(&size)||!size.is_power_of_two(){return Err(Refusal::Unsupported);}Ok(size as usize)
}
fn geometry(b:&[u8],len:u64)->Result<Geometry>{
    if b.len()!=512{return Err(Refusal::Bounds);}
    if b.get(3..11)!=Some(b"NTFS    ")||b.get(510..512)!=Some(&[0x55,0xaa]){return Err(Refusal::Malformed);}
    let sector=u16at(b,11)?as u64;let spc=b[13]as u64;
    if !matches!(sector,512|4096)||spc==0||!spc.is_power_of_two(){return Err(Refusal::Unsupported);}
    if b[14..21].iter().any(|v|*v!=0)||b[22..24].iter().any(|v|*v!=0)||b[32..36].iter().any(|v|*v!=0){return Err(Refusal::Malformed);}
    if u32at(b,80)?!=0{return Err(Refusal::Unsupported);} // nonzero legacy boot checksum needs separate qualification
    let cluster=sector.checked_mul(spc).ok_or(Refusal::Bounds)?;if cluster>65536{return Err(Refusal::Unsupported);}
    // NTFS's field locates its final backup sector; it excludes that sector
    // from the cluster count. Do not silently substitute the containing drive end.
    let sectors=u64at(b,40)?;let backup=sectors.checked_mul(sector).ok_or(Refusal::Bounds)?;
    if sectors==0||sectors>i64::MAX as u64||backup.checked_add(sector).is_none_or(|v|v>len){return Err(Refusal::Bounds);}
    let clusters=sectors/spc;let mft=u64at(b,48)?;let mirror=u64at(b,56)?;
    if mft>=clusters||mirror>=clusters||mft==mirror||mft==0||mirror==0{return Err(Refusal::Bounds);}
    let record=record_size(b[64],cluster)?;let index=record_size(b[68],cluster)?;
    if record<sector as usize||record%sector as usize!=0{return Err(Refusal::Unsupported);}
    Ok(Geometry{sector,cluster,clusters,record,index,mft,mirror,serial:u64at(b,72)?,backup})
}
struct Reader<'a,S:Source>{src:&'a mut S,limit:u64,used:u64}
impl<S:Source> Reader<'_,S>{
    fn read(&mut self,off:u64,len:usize)->Result<Vec<u8>>{
        if len>4096||off.checked_add(len as u64).is_none_or(|v|v>self.src.len()){return Err(Refusal::Bounds);}
        self.used=self.used.checked_add(len as u64).ok_or(Refusal::Budget)?;if self.used>self.limit{return Err(Refusal::Budget);}
        let mut b=vec![0;len];if !self.src.read_at(off,&mut b){return Err(Refusal::Io);}Ok(b)
    }
}
#[derive(Clone,Debug)]
struct Run{vcn:u64,lcn:u64,count:u64}
#[derive(Clone)]
enum Stream{Resident(Vec<u8>),Runs{runs:Vec<Run>,size:u64,initialized:u64}}
impl Stream{
    fn size(&self)->u64{match self{Self::Resident(b)=>b.len()as u64,Self::Runs{size,..}=>*size}}
    fn initialized(&self)->u64{match self{Self::Resident(b)=>b.len()as u64,Self::Runs{initialized,..}=>*initialized}}
    fn runs(&self)->&[Run]{match self{Self::Runs{runs,..}=>runs,_=>&[]}}
    fn read<S:Source>(&self,r:&mut Reader<S>,g:&Geometry,off:u64,len:usize)->Result<Vec<u8>>{
        if off.checked_add(len as u64).is_none_or(|end|end>self.initialized()){return Err(Refusal::Bounds);}
        if let Self::Resident(b)=self{return Ok(b[off as usize..off as usize+len].to_vec());}
        let mut out=Vec::with_capacity(len);let mut pos=off;
        while out.len()<len{
            let vcn=pos/g.cluster;let run=self.runs().iter().find(|x|vcn>=x.vcn&&vcn-x.vcn<x.count).ok_or(Refusal::Bounds)?;
            let within=pos%g.cluster;let lcn=run.lcn.checked_add(vcn-run.vcn).ok_or(Refusal::Bounds)?;
            let count=(len-out.len()).min(4096).min((g.cluster-within)as usize);
            out.extend(r.read(lcn.checked_mul(g.cluster).and_then(|v|v.checked_add(within)).ok_or(Refusal::Bounds)?,count)?);pos+=count as u64;
        }Ok(out)
    }
    fn all<S:Source>(&self,r:&mut Reader<S>,g:&Geometry)->Result<Vec<u8>>{
        if self.size()!=self.initialized()||self.size()>r.limit||self.size()>usize::MAX as u64{return Err(Refusal::Budget);}
        self.read(r,g,0,self.size()as usize)
    }
}
fn runs(b:&[u8],g:&Geometry)->Result<Vec<Run>>{
    let mut at=u16at(b,32)?as usize;if at<64||at>=b.len()||u64at(b,16)?!=0{return Err(Refusal::Unsupported);}
    let mut out:Vec<Run>=Vec::new();let mut lcn=0i64;let mut vcn=0u64;let mut ended=false;
    while at<b.len(){
        let h=b[at];at+=1;if h==0{ended=true;break;}
        let a=(h&15)as usize;let z=(h>>4)as usize;if a==0||a>8||z==0||z>8||at+a+z>b.len(){return Err(Refusal::Malformed);}
        let mut count=0u64;for i in 0..a{count|=(b[at+i]as u64)<<(i*8);}at+=a;
        let mut raw=0u64;for i in 0..z{raw|=(b[at+i]as u64)<<(i*8);}at+=z;
        let delta=if z==8{raw as i64}else{((raw<<(64-z*8))as i64)>>(64-z*8)};
        lcn=lcn.checked_add(delta).ok_or(Refusal::Bounds)?;
        if count==0||lcn<0||(lcn as u64).checked_add(count).is_none_or(|end|end>g.clusters){return Err(Refusal::Bounds);}
        let x=Run{vcn,lcn:lcn as u64,count};
        if out.iter().any(|r|x.lcn<r.lcn+r.count&&r.lcn<x.lcn+x.count){return Err(Refusal::AllocationMismatch);}
        out.push(x);if out.len()>256{return Err(Refusal::Budget);}vcn=vcn.checked_add(count).ok_or(Refusal::Bounds)?;
    }
    if !ended||out.is_empty()||u64at(b,24)?.checked_add(1)!=Some(vcn)||u64at(b,40)?!=vcn.checked_mul(g.cluster).ok_or(Refusal::Bounds)?{return Err(Refusal::Malformed);}Ok(out)
}
struct Attr<'a>{kind:u32,name:&'a[u8],bytes:&'a[u8]}
fn attrs(b:&[u8])->Result<Vec<Attr<'_>>>{
    let used=u32at(b,24)?as usize;let mut at=u16at(b,20)?as usize;
    if used>b.len()||u32at(b,28)?as usize!=b.len()||used<at+4{return Err(Refusal::Malformed);}
    let mut out=Vec::new();let mut ids=BTreeSet::new();
    while at+4<=used{
        let kind=u32at(b,at)?;if kind==0xffff_ffff{return Ok(out);}
        let n=u32at(b,at+4)?as usize;let end=at.checked_add(n).ok_or(Refusal::Bounds)?;
        if n<24||n%8!=0||end>used||!ids.insert(u16at(b,at+14)?){return Err(Refusal::Malformed);}
        let a=&b[at..end];let nl=a[9]as usize*2;let no=u16at(a,10)?as usize;
        let min=if a[8]==0{24}else if a[8]==1{64}else{return Err(Refusal::Malformed);};
        if n<min||(nl>0&&(no<min||no+nl>n)){return Err(Refusal::Bounds);}
        let name=if nl==0{&[][..]}else{&a[no..no+nl]};out.push(Attr{kind,name,bytes:a});at=end;
    }Err(Refusal::Malformed)
}
impl Attr<'_>{
    fn resident(&self)->Result<&[u8]>{
        let a=self.bytes;if a[8]!=0{return Err(Refusal::Unsupported);}
        let off=u16at(a,20)?as usize;let n=u32at(a,16)?as usize;
        if off<24||off.checked_add(n).is_none_or(|end|end>a.len())||(self.name.len()>0&&off<u16at(a,10)?as usize+self.name.len()){return Err(Refusal::Bounds);}Ok(&a[off..off+n])
    }
    fn stream(&self,g:&Geometry)->Result<Stream>{
        if u16at(self.bytes,12)?!=0{return Err(Refusal::Unsupported);}
        if self.bytes[8]==0{return Ok(Stream::Resident(self.resident()?.to_vec()));}
        if u16at(self.bytes,34)?!=0{return Err(Refusal::Unsupported);}
        let size=u64at(self.bytes,48)?;let initialized=u64at(self.bytes,56)?;
        if initialized>size||size>u64at(self.bytes,40)?{return Err(Refusal::Bounds);}
        Ok(Stream::Runs{runs:runs(self.bytes,g)?,size,initialized})
    }
}
fn named(name:&[u8],expected:&str)->bool{name.len()==expected.len()*2&&name.chunks_exact(2).zip(expected.bytes()).all(|(a,b)|u16::from_le_bytes([a[0],a[1]])==b as u16)}
fn stream(b:&[u8],kind:u32,name:&str,g:&Geometry)->Result<Stream>{
    let a=attrs(b)?;let mut found=a.iter().filter(|x|x.kind==kind&&named(x.name,name));let first=found.next().ok_or(Refusal::Malformed)?;
    if found.next().is_some(){return Err(Refusal::Unsupported);}first.stream(g)
}
fn decoded(raw:&[u8],g:&Geometry,number:u64)->Result<Vec<u8>>{
    let (b,_,_)=crate::ntfs_write::decode(raw,g.sector as usize).map_err(|e|if e==crate::ntfs_write::WriteError::TornRecord{Refusal::TornMetadata}else{Refusal::Malformed})?;
    // The 0x04 marker is used with view indexes (e.g. $Quota/$ObjId).
    // Inspecting these is not permission to mutate them; the writer rejects them.
    if u32at(&b,44)?as u64!=number||u16at(&b,16)?==0||!matches!(u16at(&b,22)?,1|3|9|13)||u64at(&b,32)?!=0{return Err(Refusal::Malformed);}
    let a=attrs(&b)?;if a.iter().any(|x|x.kind==0x20){return Err(Refusal::Unsupported);}Ok(b)
}
fn record<S:Source>(mft:&Stream,r:&mut Reader<S>,g:&Geometry,n:u64)->Result<Vec<u8>>{decoded(&mft.read(r,g,n.checked_mul(g.record as u64).ok_or(Refusal::Bounds)?,g.record)?,g,n)}
fn canonical(b:&mut[u8])->Result<()>{let usa=u16at(b,4)?as usize;let count=u16at(b,6)?as usize;b[usa..usa+count*2].fill(0);Ok(())}
fn fix_log(page:&[u8],sector:usize)->Result<Vec<u8>>{
    if page.get(..4)!=Some(b"RSTR"){return Err(Refusal::Malformed);}
    let usa=u16at(page,4)?as usize;let count=u16at(page,6)?as usize;let area=u16at(page,24)?as usize;
    if count!=page.len()/sector+1||usa<32||usa+count*2>area||area%8!=0||area+48>page.len(){return Err(Refusal::Malformed);}
    let seq=u16at(page,usa)?;if seq==0||seq==0xffff{return Err(Refusal::TornMetadata);}
    let mut b=page.to_vec();for i in 1..count{let pos=i*sector-2;if u16at(page,pos)?!=seq{return Err(Refusal::TornMetadata);}b[pos..pos+2].copy_from_slice(&u16at(page,usa+i*2)?.to_le_bytes());}Ok(b)
}
fn log<S:Source>(s:&Stream,r:&mut Reader<S>,g:&Geometry)->Result<LogState>{
    if s.initialized()!=s.size()||s.size()<50*4096{return Err(Refusal::Malformed);}
    let first=s.read(r,g,0,4096)?;
    if first.iter().all(|b|*b==0xff){
        let mut pos=4096;while pos<s.size(){let n=(s.size()-pos).min(4096)as usize;if s.read(r,g,pos,n)?.iter().any(|b|*b!=0xff){return Err(Refusal::LogNeedsRecovery);}pos+=n as u64;}return Ok(LogState::FreshEmpty);
    }
    let size=u32at(&first,16)?as usize;if !matches!(size,512|1024|2048|4096)||size<g.sector as usize{return Err(Refusal::Unsupported);}
    let mut states=Vec::new();
    for off in [0,size as u64]{
        let raw=s.read(r,g,off,size)?;let b=fix_log(&raw,g.sector as usize)?;
        if u32at(&b,16)?as usize!=size||u16at(&b,26)?!=1||u16at(&b,28)?!=1{return Err(Refusal::Unsupported);}
        let lp=u32at(&b,20)?as u64;if !(512..=4096).contains(&lp)||!lp.is_power_of_two(){return Err(Refusal::Malformed);}
        let p=u16at(&b,24)?as usize;let clients=u16at(&b,p+8)?as usize;let free=u16at(&b,p+10)?as usize;let live=u16at(&b,p+12)?as usize;
        let flags=u16at(&b,p+14)?;let len=u16at(&b,p+20)?as usize;let ca=u16at(&b,p+22)?as usize;let file=u64at(&b,p+24)?;
        if flags&!2!=0||ca<48||ca%8!=0||p+len>size||ca+clients*160>len||p+ca>510||file>s.size()||file/lp<50||u32at(&b,p+16)?!=67-(64-file.leading_zeros())||u16at(&b,p+36)?%8!=0||u16at(&b,p+38)?%8!=0{return Err(Refusal::Malformed);}
        if (free!=65535&&free>=clients)||(live!=65535&&live>=clients){return Err(Refusal::Malformed);}
        let mut seen=BTreeSet::new();
        for (head,in_use) in [(free,false),(live,true)]{
            let mut next=head;let mut previous=65535;
            while next!=65535{
                if next>=clients||!seen.insert(next){return Err(Refusal::Malformed);}
                let client=p+ca+next*160;
                if u16at(&b,client+16)?as usize!=previous{return Err(Refusal::Malformed);}
                let name_len=u32at(&b,client+28)?as usize;if name_len>128||name_len%2!=0{return Err(Refusal::Malformed);}
                if in_use&&!named(&b[client+32..client+32+name_len],"NTFS"){return Err(Refusal::Unsupported);}
                previous=next;next=u16at(&b,client+18)?as usize;
            }
        }
        if seen.len()!=clients{return Err(Refusal::Malformed);}
        if live!=65535&&flags&2==0{return Err(Refusal::LogNeedsRecovery);}
        states.push((u64at(&b,p)?,live,flags,file));
    }
    // Conservative until full LFS sequence/client reconciliation is implemented:
    // neither copy may be silently discarded in favour of a convenient clean one.
    if states[0]!=states[1]{return Err(Refusal::LogConflict);}Ok(LogState::CleanRestart)
}
fn descriptor(b:&[u8])->Result<()>{
    if b.len()<20||b[0]!=1||u16at(b,2)?&0x8000==0{return Err(Refusal::SecurityDamage);}
    for off in [4,8]{let p=u32at(b,off)?as usize;if p!=0&&(p<20||p+8>b.len()||b[p]!=1||p+8+b[p+1]as usize*4>b.len()){return Err(Refusal::SecurityDamage);}}
    for off in [12,16]{let p=u32at(b,off)?as usize;if p==0{continue;}if p<20||p+8>b.len()||!matches!(b[p],2|4){return Err(Refusal::SecurityDamage);}
        let end=p+u16at(b,p+2)?as usize;if end>b.len()||end<p+8{return Err(Refusal::SecurityDamage);}let mut q=p+8;
        for _ in 0..u16at(b,p+4)?{let n=u16at(b,q+2)?as usize;if n<4||q+n>end{return Err(Refusal::SecurityDamage);}q+=n;}
    }Ok(())
}
fn secure<S:Source>(b:&[u8],r:&mut Reader<S>,g:&Geometry)->Result<BTreeSet<u32>>{
    let s=stream(b,0x80,"$SDS",g)?;let data=s.all(r,g)?;
    for name in ["$SII","$SDH"]{let a=attrs(b)?;let root=a.iter().find(|x|x.kind==0x90&&named(x.name,name)).ok_or(Refusal::SecurityDamage)?.resident()?;
        if root.len()<32||u32at(root,8)?as usize!=g.index||u32at(root,16)?<16||u32at(root,20)?<u32at(root,16)?||16+u32at(root,20)?as usize>root.len(){return Err(Refusal::SecurityDamage);}
    }
    let mut ids=BTreeSet::new();let mut p=0;let first=data.len().min(0x40000);
    while p+20<=first{
        if data[p..first].iter().all(|x|*x==0){break;}
        let n=u32at(&data,p+16)?as usize;let id=u32at(&data,p+4)?;
        if n<40||p+n>first||u64at(&data,p+8)?!=p as u64||!ids.insert(id)||p+0x40000+n>data.len()||data[p..p+n]!=data[p+0x40000..p+0x40000+n]{return Err(Refusal::SecurityDamage);}
        let sd=&data[p+20..p+n];descriptor(sd)?;let mut hash=0u32;
        if sd.len()%4!=0{return Err(Refusal::SecurityDamage);}for word in sd.chunks_exact(4){hash=hash.rotate_left(3).wrapping_add(u32::from_le_bytes(word.try_into().map_err(|_|Refusal::SecurityDamage)?));}
        if hash!=u32at(&data,p)?{return Err(Refusal::SecurityDamage);}p=(p+n+15)&!15;
    }
    // Further $SDS pairs and full $SII/$SDH B-tree verification remain gated.
    if data.len()>0x80000||ids.is_empty(){return Err(Refusal::Unsupported);}Ok(ids)
}
fn allocated(bitmap:&[u8],streams:&[&Stream],limit:u64)->Result<()>{
    let mut extents:Vec<&Run>=Vec::new();let mut checked=0u64;
    for s in streams{for x in s.runs(){
        checked=checked.checked_add(x.count).ok_or(Refusal::Budget)?;if checked>limit.saturating_mul(8){return Err(Refusal::Budget);}
        if extents.iter().any(|r|x.lcn<r.lcn+r.count&&r.lcn<x.lcn+x.count){return Err(Refusal::AllocationMismatch);}extents.push(x);
        for c in x.lcn..x.lcn+x.count{if bitmap.get((c/8)as usize).is_none_or(|b|b&(1<<(c%8))==0){return Err(Refusal::AllocationMismatch);}}
    }}Ok(())
}
fn bad_clusters(b:&[u8],g:&Geometry)->Result<()>{
    let a=attrs(b)?;let x=a.iter().find(|x|x.kind==0x80&&named(x.name,"$Bad")).ok_or(Refusal::Malformed)?;let b=x.bytes;
    if b[8]!=1||u64at(b,48)?!=g.clusters.checked_mul(g.cluster).ok_or(Refusal::Bounds)?{return Err(Refusal::Malformed);}
    let mut at=u16at(b,32)?as usize;if at<64||at>=b.len(){return Err(Refusal::Malformed);}let mut clusters=0u64;let mut ended=false;
    while at<b.len(){let h=b[at];at+=1;if h==0{ended=true;break;}let n=(h&15)as usize;
        if h>>4!=0{return Err(Refusal::BadClusters);}if n==0||n>8||at+n>b.len(){return Err(Refusal::Malformed);}let mut count=0u64;for i in 0..n{count|=(b[at+i]as u64)<<(i*8);}at+=n;
        if count==0{return Err(Refusal::Malformed);}clusters=clusters.checked_add(count).ok_or(Refusal::Bounds)?;
    }
    if !ended||clusters!=g.clusters{return Err(Refusal::Malformed);}Ok(())
}
/// All checks are read-only. The returned report deliberately has no write
/// permission token, mutation method, dirty-flag clearing or repair operation.
pub fn validate<S:Source>(source:&mut S,limits:Limits)->Result<Preflight>{inspect(source,limits).map_err(|f|f.reason)}
/// Mount-time allocation accounting using the validated $MFT mapping and $Bitmap.
/// Unsupported layouts or exhausted I/O budgets return an error, never a guess.
pub fn allocation_usage<S:Source>(source:&mut S)->Result<(u64,u64)>{
    let mut r=Reader{src:source,limit:16*1024*1024,used:0};
    let boot=r.read(0,512)?;let g=geometry(&boot,r.src.len())?;
    let raw=r.read(g.mft*g.cluster,g.record)?;let m=decoded(&raw,&g,0)?;
    let mft=stream(&m,0x80,"",&g)?;
    let b=record(&mft,&mut r,&g,6)?;let bitmap=stream(&b,0x80,"",&g)?;
    let bytes=g.clusters.div_ceil(8);
    if bitmap.size()<bytes||bitmap.initialized()<bytes||bytes>r.limit{return Err(Refusal::Budget);}
    let mut used=0u64;let mut offset=0u64;
    while offset<bytes{
        let n=(bytes-offset).min(4096) as usize;
        let data=bitmap.read(&mut r,&g,offset,n)?;
        used=used.checked_add(count_bitmap(&data,offset,g.clusters)).ok_or(Refusal::Bounds)?;
        offset+=n as u64;
    }
    Ok((used.checked_mul(g.cluster).ok_or(Refusal::Bounds)?,g.clusters.checked_mul(g.cluster).ok_or(Refusal::Bounds)?))
}
fn count_bitmap(data:&[u8],offset:u64,clusters:u64)->u64{
    data.iter().enumerate().map(|(i,b)|{
        let remaining=clusters.saturating_sub((offset+i as u64)*8).min(8);
        let mask=((1u16<<remaining)-1) as u8;
        (*b & mask).count_ones() as u64
    }).sum()
}
#[cfg(test)]
#[test]
fn allocation_bitmap_ignores_padding(){
    assert_eq!(count_bitmap(&[0xff,0xff],0,10),10);
    assert_eq!(count_bitmap(&[0xff],1,10),2);
    assert_eq!(count_bitmap(&[0x55],0,8),4);
    assert_eq!(count_bitmap(&[0xff],2,10),0);
}
/// Shared read-only MFT mapping for ordinary file imports. Returns the encoded
/// record so the caller can apply its existing USA decoder. No volume flags change.
pub(crate) fn mapped_mft_record<S:Source>(source:&mut S,number:u64)->Result<Vec<u8>>{
    let mut r=Reader{src:source,limit:16*1024*1024,used:0};let boot=r.read(0,512)?;let g=geometry(&boot,r.src.len())?;
    let raw=r.read(g.mft*g.cluster,g.record)?;let m=decoded(&raw,&g,0)?;let s=stream(&m,0x80,"",&g)?;
    s.read(&mut r,&g,number.checked_mul(g.record as u64).ok_or(Refusal::Bounds)?,g.record)
}
/// Restricted native fixture mapping; no allocation or guessed contiguous MFT.
#[cfg(feature = "ntfs-write-test")]
pub(crate) fn resident_fixture<S:Source>(source:&mut S,reference:u64,name:&str)->Result<(Vec<u8>,Vec<(u64,usize)>,usize)>{
    let number=reference&0x0000_ffff_ffff_ffff;
    if number<24{return Err(Refusal::Unsupported);}
    let mut r=Reader{src:source,limit:16*1024*1024,used:0};let boot=r.read(0,512)?;let g=geometry(&boot,r.src.len())?;
    let raw=r.read(g.mft*g.cluster,g.record)?;let m=decoded(&raw,&g,0)?;let s=stream(&m,0x80,"",&g)?;
    let offset=number.checked_mul(g.record as u64).ok_or(Refusal::Bounds)?;
    let raw=s.read(&mut r,&g,offset,g.record)?;let b=decoded(&raw,&g,number)?;
    if (u16at(&b,16)?as u64)!=(reference>>48){return Err(Refusal::Malformed);}
    let mut found=false;
    for a in attrs(&b)?.into_iter().filter(|a|a.kind==0x30){
        let v=a.resident()?;
        if v.len()<66||u64at(v,0)?&0x0000_ffff_ffff_ffff!=5||!named(&v[66..],name){return Err(Refusal::Unsupported);}
        found=true;
    }
    if !found{return Err(Refusal::Unsupported);}
    let mut locations=Vec::new();let mut pos=offset;let mut left=g.record;
    while left>0{
        let vcn=pos/g.cluster;let run=s.runs().iter().find(|x|vcn>=x.vcn&&vcn-x.vcn<x.count).ok_or(Refusal::Bounds)?;
        let lcn=run.lcn.checked_add(vcn-run.vcn).ok_or(Refusal::Bounds)?;let within=pos%g.cluster;
        let len=left.min((g.cluster-within)as usize);
        locations.push((lcn.checked_mul(g.cluster).and_then(|n|n.checked_add(within)).ok_or(Refusal::Bounds)?,len));
        pos+=len as u64;left-=len;
    }
    Ok((raw,locations,g.sector as usize))
}
pub fn inspect<S:Source>(source:&mut S,limits:Limits)->core::result::Result<Preflight,Failure>{
    let mut stage=Stage::Boot;validate_inner(source,limits,&mut stage).map_err(|reason|Failure{stage,reason})
}
fn validate_inner<S:Source>(source:&mut S,limits:Limits,stage:&mut Stage)->Result<Preflight>{
    let mut r=Reader{src:source,limit:limits.max_bytes,used:0};let boot=r.read(0,512)?;let g=geometry(&boot,r.src.len())?;
    *stage=Stage::BackupBoot;
    let backup=r.read(g.backup,512)?;if backup[3..84]!=boot[3..84]||backup[510..512]!=boot[510..512]{return Err(Refusal::BackupBootMismatch);}
    *stage=Stage::Mft;
    let raw=r.read(g.mft*g.cluster,g.record)?;let m=decoded(&raw,&g,0)?;let mft=stream(&m,0x80,"",&g)?;
    if mft.runs().first().is_none_or(|x|x.lcn!=g.mft)||mft.initialized()%g.record as u64!=0{return Err(Refusal::Malformed);}
    let count=mft.initialized()/g.record as u64;if count<16||count>limits.max_records{return Err(Refusal::Budget);}
    let mb=stream(&m,0xb0,"",&g)?.all(&mut r,&g)?;if (mb.len()as u64)*8<count{return Err(Refusal::Malformed);}
    *stage=Stage::Mirror;
    let mirror_record=record(&mft,&mut r,&g,1)?;let mirror=stream(&mirror_record,0x80,"",&g)?;
    if mirror.runs().first().is_none_or(|x|x.lcn!=g.mirror){return Err(Refusal::MirrorMismatch);}
    let copies=(g.cluster/g.record as u64).max(4);if mirror.initialized()<copies*g.record as u64{return Err(Refusal::MirrorMismatch);}
    for n in 0..copies{let mut a=record(&mft,&mut r,&g,n)?;let mut b=decoded(&mirror.read(&mut r,&g,n*g.record as u64,g.record)?,&g,n)?;
        let used=u32at(&a,24)?as usize;if u32at(&b,24)?as usize!=used{return Err(Refusal::MirrorMismatch);}canonical(&mut a)?;canonical(&mut b)?;if a[..used]!=b[..used]{return Err(Refusal::MirrorMismatch);}}
    *stage=Stage::Volume;
    let volume=record(&mft,&mut r,&g,3)?;let a=attrs(&volume)?;let v=a.iter().find(|x|x.kind==0x70).ok_or(Refusal::Malformed)?.resident()?;
    if v.len()!=12||v[8]!=3||v[9]!=1{return Err(Refusal::Unsupported);}let flags=u16at(v,10)?;if flags&1!=0{return Err(Refusal::DirtyVolume);}if flags!=0{return Err(Refusal::VolumeFlags);}
    let root=record(&mft,&mut r,&g,5)?;if u16at(&root,22)?!=3{return Err(Refusal::Malformed);}let root_ref=(u16at(&root,16)?as u64)<<48|5;
    *stage=Stage::UpCase;
    let up_stream=stream(&record(&mft,&mut r,&g,10)?,0x80,"",&g)?;let upcase=up_stream.all(&mut r,&g)?;
    if upcase.len()!=131072{return Err(Refusal::Malformed);}for x in b'a'..=b'z'{if u16at(&upcase,x as usize*2)?!=(x-32)as u16{return Err(Refusal::Malformed);}}
    *stage=Stage::Security;
    let security=record(&mft,&mut r,&g,9)?;let security_ids=secure(&security,&mut r,&g)?;
    *stage=Stage::Allocation;
    let log_stream=stream(&record(&mft,&mut r,&g,2)?,0x80,"",&g)?;
    let bitmap_stream=stream(&record(&mft,&mut r,&g,6)?,0x80,"",&g)?;let bitmap=bitmap_stream.all(&mut r,&g)?;
    if bitmap.len()as u64!=(g.clusters+7)/8{return Err(Refusal::AllocationMismatch);}
    let sds=stream(&security,0x80,"$SDS",&g)?;
    let boot_stream=stream(&record(&mft,&mut r,&g,7)?,0x80,"",&g)?;
    if boot_stream.runs().first().is_none_or(|x|x.lcn!=0)||boot_stream.read(&mut r,&g,0,512)?!=boot{return Err(Refusal::Malformed);}
    allocated(&bitmap,&[&mft,&mirror,&log_stream,&bitmap_stream,&sds,&up_stream,&boot_stream],limits.max_bytes)?;
    *stage=Stage::BadClusters;bad_clusters(&record(&mft,&mut r,&g,8)?,&g)?;
    *stage=Stage::Records;
    let mut checked=0;let mut inactive_hiberfile=false;
    for n in 0..count{
        let raw=mft.read(&mut r,&g,n*g.record as u64,g.record)?;let live=mb[n as usize/8]&(1<<(n%8))!=0;
        if u16at(&raw,22)?&1!=u16::from(live){return Err(Refusal::AllocationMismatch);}if !live{continue;}
        let b=decoded(&raw,&g,n)?;let a=attrs(&b)?;checked+=1;
        for x in &a{
            if x.bytes[8]==1&&!(n==8&&x.kind==0x80&&named(x.name,"$Bad")){
                let s=x.stream(&g)?;allocated(&bitmap,&[&s],limits.max_bytes)?;
            }
            if x.kind==0x10{let value=x.resident()?;if value.len()<48{return Err(Refusal::Malformed);}if value.len()>=72{let id=u32at(value,52)?;if id!=0&&!security_ids.contains(&id){return Err(Refusal::SecurityDamage);}}}
            if x.kind!=0x30{continue;}let name=x.resident()?;if name.len()<66||66+name[64]as usize*2>name.len(){return Err(Refusal::Malformed);}
            if u64at(name,0)?&0x0000_ffff_ffff_ffff!=5{continue;}if u64at(name,0)?!=root_ref{return Err(Refusal::Malformed);}
            let target=b"HIBERFIL.SYS";let bytes=&name[66..66+name[64]as usize*2];
            let hiber=bytes.len()==target.len()*2&&bytes.chunks_exact(2).zip(target).all(|(x,t)|u16at(&upcase,u16::from_le_bytes([x[0],x[1]])as usize*2)==Ok(*t as u16));
            if hiber{let data=stream(&b,0x80,"",&g)?;if data.initialized()<4096{return Err(Refusal::HibernationUncertain);}let prefix=data.read(&mut r,&g,0,4096)?;
                if matches!(prefix.get(..4),Some(b"hibr")|Some(b"HIBR")|Some(b"wake")){return Err(Refusal::Hibernated);}if prefix.iter().any(|x|*x!=0){return Err(Refusal::HibernationUncertain);}inactive_hiberfile=true;}
        }
    }
    *stage=Stage::Log;let log=log(&log_stream,&mut r,&g)?;
    Ok(Preflight{geometry:g,records_checked:checked,bytes_read:r.used,security_descriptors:security_ids.len(),log,inactive_hiberfile})
}

#[cfg(test)]
mod tests{
    use super::*;
    struct Memory{bytes:Vec<u8>,reads:usize,fail:bool}
    impl Source for Memory{fn len(&self)->u64{self.bytes.len()as u64}fn read_at(&mut self,off:u64,b:&mut[u8])->bool{self.reads+=1;if self.fail{return false;}let Some(src)=self.bytes.get(off as usize..off as usize+b.len())else{return false;};b.copy_from_slice(src);true}}
    fn boot()->Vec<u8>{let mut b=vec![0;512];b[3..11].copy_from_slice(b"NTFS    ");b[11..13].copy_from_slice(&512u16.to_le_bytes());b[13]=8;b[40..48].copy_from_slice(&65535u64.to_le_bytes());b[48..56].copy_from_slice(&4u64.to_le_bytes());b[56..64].copy_from_slice(&4095u64.to_le_bytes());b[64]=246;b[68]=1;b[510..512].copy_from_slice(&[0x55,0xaa]);b}
    fn g()->Geometry{geometry(&boot(),32*1024*1024).unwrap()}
    fn reader(m:&mut Memory)->Reader<'_,Memory>{Reader{src:m,limit:16*1024*1024,used:0}}
    fn mapping(pair:&[u8],count:u64)->Vec<u8>{let mut b=vec![0;64+pair.len()];b[24..32].copy_from_slice(&(count-1).to_le_bytes());b[32..34].copy_from_slice(&64u16.to_le_bytes());b[40..48].copy_from_slice(&(count*4096).to_le_bytes());b[64..].copy_from_slice(pair);b}
    #[test]fn backup_is_the_declared_ntfs_sector_not_the_device_end(){
        let a=geometry(&boot(),32*1024*1024).unwrap();let b=geometry(&boot(),64*1024*1024).unwrap();assert_eq!(a.backup,65535*512);assert_eq!(a.backup,b.backup);
        let mut bad=boot();bad[40..48].copy_from_slice(&65536u64.to_le_bytes());assert_eq!(geometry(&bad,32*1024*1024).unwrap_err(),Refusal::Bounds);
    }
    #[test]fn malformed_boot_geometry_and_overflow_are_refused(){
        for (at,value)in [(13,3),(14,1),(64,0),(68,128),(510,0)]{let mut b=boot();b[at]=value;assert!(geometry(&b,32*1024*1024).is_err());}
        let mut b=boot();b[40..48].fill(255);assert_eq!(geometry(&b,u64::MAX).unwrap_err(),Refusal::Bounds);
        let mut b=boot();b[80]=1;assert_eq!(geometry(&b,32*1024*1024).unwrap_err(),Refusal::Unsupported);
    }
    #[test]fn signed_eight_byte_run_offsets_are_checked_without_shift_overflow(){
        let mut pair=vec![0x11,1,8,0x81,1];pair.extend((-4i64).to_le_bytes());pair.push(0);let r=runs(&mapping(&pair,2),&g()).unwrap();assert_eq!((r[0].lcn,r[1].lcn),(8,4));
        for pair in [vec![0x19,1,0],vec![0x01,1,0],vec![0x11,0,1,0],vec![0x11,1,255,0]]{assert!(runs(&mapping(&pair,1),&g()).is_err());}
    }
    #[test]fn fragmented_stream_reads_follow_the_run_map(){
        let s=Stream::Runs{runs:vec![Run{vcn:0,lcn:8,count:1},Run{vcn:1,lcn:4,count:1}],size:8192,initialized:8192};let mut m=Memory{bytes:vec![0;10*4096],reads:0,fail:false};m.bytes[8*4096..9*4096].fill(b'A');m.bytes[4*4096..5*4096].fill(b'B');
        let out=s.read(&mut reader(&mut m),&g(),3584,1024).unwrap();assert_eq!(&out[..512],&vec![b'A';512]);assert_eq!(&out[512..],&vec![b'B';512]);
    }
    #[test]fn io_failure_and_incomplete_budget_never_establish_cleanliness(){
        let mut m=Memory{bytes:vec![0;512],reads:0,fail:true};assert!(matches!(validate(&mut m,Limits::default()),Err(Refusal::Io)));
        m.fail=false;assert!(matches!(validate(&mut m,Limits{max_records:4096,max_bytes:511}),Err(Refusal::Budget)));assert_eq!(m.reads,1);
    }
    fn log_image()->(Stream,Memory){let n=50*4096;let mut m=Memory{bytes:vec![0xff;n+2*4096],reads:0,fail:false};m.bytes[..2*4096].fill(0);(Stream::Runs{runs:vec![Run{vcn:0,lcn:2,count:50}],size:n as u64,initialized:n as u64},m)}
    #[test]fn an_empty_log_requires_a_complete_successful_ff_scan(){
        let (s,mut m)=log_image();assert_eq!(log(&s,&mut reader(&mut m),&g()).unwrap(),LogState::FreshEmpty);
        m.bytes[2*4096+4096+13]=0;assert_eq!(log(&s,&mut reader(&mut m),&g()).unwrap_err(),Refusal::LogNeedsRecovery);
        let (s,mut m)=log_image();let mut r=Reader{src:&mut m,used:0,limit:4096};assert_eq!(log(&s,&mut r,&g()).unwrap_err(),Refusal::Budget);
    }
    fn restart(lsn:u64,flags:u16)->Vec<u8>{
        let mut b=vec![0;4096];b[..4].copy_from_slice(b"RSTR");b[4..6].copy_from_slice(&32u16.to_le_bytes());b[6..8].copy_from_slice(&9u16.to_le_bytes());b[16..20].copy_from_slice(&4096u32.to_le_bytes());b[20..24].copy_from_slice(&4096u32.to_le_bytes());b[24..26].copy_from_slice(&56u16.to_le_bytes());b[26..28].copy_from_slice(&1u16.to_le_bytes());b[28..30].copy_from_slice(&1u16.to_le_bytes());
        let p=56;b[p..p+8].copy_from_slice(&lsn.to_le_bytes());b[p+8..p+10].copy_from_slice(&1u16.to_le_bytes());b[p+10..p+12].copy_from_slice(&65535u16.to_le_bytes());b[p+14..p+16].copy_from_slice(&flags.to_le_bytes());b[p+16..p+20].copy_from_slice(&49u32.to_le_bytes());b[p+20..p+22].copy_from_slice(&224u16.to_le_bytes());b[p+22..p+24].copy_from_slice(&64u16.to_le_bytes());b[p+24..p+32].copy_from_slice(&(50u64*4096).to_le_bytes());b[p+36..p+38].copy_from_slice(&48u16.to_le_bytes());b[p+38..p+40].copy_from_slice(&64u16.to_le_bytes());let c=p+64;b[c+16..c+20].fill(255);b[c+28..c+32].copy_from_slice(&8u32.to_le_bytes());for (i,x)in b"NTFS".iter().enumerate(){b[c+32+i*2]=*x;}
        b[32..34].copy_from_slice(&3u16.to_le_bytes());for i in 1..=8{let pos=i*512-2;let old=[b[pos],b[pos+1]];b[32+i*2..34+i*2].copy_from_slice(&old);b[pos..pos+2].copy_from_slice(&3u16.to_le_bytes());}b
    }
    fn restart_image(a:Vec<u8>,b:Vec<u8>)->(Stream,Memory){let (s,mut m)=log_image();m.bytes[8192..12288].copy_from_slice(&a);m.bytes[12288..16384].copy_from_slice(&b);(s,m)}
    #[test]fn clean_restart_pages_are_validated_but_dirty_and_conflicting_copies_are_refused(){
        let (s,mut m)=restart_image(restart(64,2),restart(64,2));assert_eq!(log(&s,&mut reader(&mut m),&g()).unwrap(),LogState::CleanRestart);
        let (s,mut m)=restart_image(restart(64,0),restart(64,0));assert_eq!(log(&s,&mut reader(&mut m),&g()).unwrap_err(),Refusal::LogNeedsRecovery);
        let (s,mut m)=restart_image(restart(64,2),restart(65,2));assert_eq!(log(&s,&mut reader(&mut m),&g()).unwrap_err(),Refusal::LogConflict);
    }
    #[test]fn torn_restart_pages_and_cyclic_client_lists_are_refused(){
        let mut a=restart(64,2);a[511]^=1;let (s,mut m)=restart_image(a,restart(64,2));assert_eq!(log(&s,&mut reader(&mut m),&g()).unwrap_err(),Refusal::TornMetadata);
        let mut a=restart(64,2);a[56+64+18..56+64+20].fill(0);let (s,mut m)=restart_image(a.clone(),a);assert_eq!(log(&s,&mut reader(&mut m),&g()).unwrap_err(),Refusal::Malformed);
    }
    #[test]fn critical_metadata_cannot_overlap_or_claim_free_clusters(){
        let s=Stream::Runs{runs:vec![Run{vcn:0,lcn:4,count:1}],size:4096,initialized:4096};assert_eq!(allocated(&[255;1024],&[&s,&s],1024).unwrap_err(),Refusal::AllocationMismatch);
        assert_eq!(allocated(&[0;1024],&[&s],1024).unwrap_err(),Refusal::AllocationMismatch);
    }
    #[test]fn self_relative_security_descriptor_bounds_are_checked(){
        let mut b=vec![0;28];b[0]=1;b[2..4].copy_from_slice(&0x8004u16.to_le_bytes());b[16..20].copy_from_slice(&20u32.to_le_bytes());b[20]=2;b[22..24].copy_from_slice(&8u16.to_le_bytes());assert!(descriptor(&b).is_ok());b[24..26].copy_from_slice(&1u16.to_le_bytes());assert!(descriptor(&b).is_err());
        b[24..26].fill(0);b[4..8].copy_from_slice(&20u32.to_le_bytes());b[20]=1;b[21]=1;assert!(descriptor(&b).is_err());
    }
}