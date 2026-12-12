//! Read-only PE/CLI inspection. Does not execute managed code.
use hkos_rt::*;
pub const COMMANDS: &[&str]=&["managedhelp","managedinfo","managedruntime"];
fn u16at(b:&[u8],p:usize)->Option<u16>{Some(u16::from_le_bytes(b.get(p..p.checked_add(2)?)?.try_into().ok()?))}
fn u32at(b:&[u8],p:usize)->Option<u32>{Some(u32::from_le_bytes(b.get(p..p.checked_add(4)?)?.try_into().ok()?))}
fn map(b:&[u8],sections:usize,n:usize,rva:u32,len:u32)->Option<usize>{
 for i in 0..n {let p=sections.checked_add(i.checked_mul(40)?)?;let va=u32at(b,p+12)?;let size=u32at(b,p+16)?;let raw=u32at(b,p+20)?;if let Some(d)=rva.checked_sub(va){if d.checked_add(len)?<=size {let off=raw.checked_add(d)? as usize; b.get(off..off.checked_add(len as usize)?)?;return Some(off);}}}None
}
fn inspect(b:&[u8])->Option<()> {
 if b.get(..2)?!=b"MZ" {return None;} let p=u32at(b,60)? as usize; if b.get(p..p.checked_add(24)?)?.get(..4)?!=b"PE\0\0"{return None;}
 let n=u16at(b,p+6)? as usize;let os=u16at(b,p+20)? as usize;let o=p+24;let end=o.checked_add(os)?;b.get(o..end)?;if n==0||n>96{return None;}b.get(end..end.checked_add(n*40)?)?;
 let (count,dirs)=match u16at(b,o)?{0x10b=>(92,96),0x20b=>(108,112),_=>return None};if os<dirs+15*8||u32at(b,o+count)?<15{return None;}
 let r=u32at(b,o+dirs+14*8)?;let sz=u32at(b,o+dirs+14*8+4)?;if r==0||sz<72{return None;}let c=map(b,end,n,r,72)?;if u32at(b,c)?<72{return None;}
 let mr=u32at(b,c+8)?;let ms=u32at(b,c+12)?;if ms<20{return None;}let m=map(b,end,n,mr,ms)?;if b.get(m..m+4)?!=b"BSJB"{return None;}let vl=u32at(b,m+12)? as usize;if vl>256||vl.checked_add(16)?>ms as usize{return None;}let version=core::str::from_utf8(b.get(m+16..m+16+vl)?).ok()?.trim_end_matches('\0');if version.chars().any(|c|c.is_control()){return None;}
 println!("PE machine: {:#x}\nCLI version: {}.{}\nMetadata version: {}\nCLI flags: {:#x}\nEntry token/RVA: {:#x}\nMetadata bytes: {}",u16at(b,p+4)?,u16at(b,c+4)?,u16at(b,c+6)?,version,u32at(b,c+16)?,u32at(b,c+20)?,ms);println!("Inspection only; managed execution not certified.");Some(())
}
fn load(path:&str)->Result<Vec<u8>, &'static str>{let h=open(path,0).map_err(|_|"open failed")?;let result=(||{let mut v=Vec::new();let mut buf=[0u8;4096];loop{let n=read(h,&mut buf).map_err(|_|"read failed")?;if n==0{break;}if n>buf.len()||v.len()+n>8*1024*1024{return Err("8 MiB inspection limit");}v.extend_from_slice(&buf[..n]);}Ok(v)})();close(h).map_err(|_|"close failed")?;result}
pub fn dispatch(cmd:&str,rest:&str,cwd:&str)->Option<i32>{if !COMMANDS.contains(&cmd){return None;}let args=match super::operands(rest){Some(v)=>v,None=>return Some(2)};Some(match cmd{
 "managedhelp" if args.is_empty()=>{println!("managedinfo FILE: inspect PE/CLI headers; managedruntime: probe known host paths. No CLR execution.");0},
 "managedruntime" if args.is_empty()=>{for p in ["/opt/dotnet/dotnet.exe","/opt/dotnet/dotnet","/usr/bin/dotnet","/usr/bin/pwsh","/opt/microsoft/powershell/7/pwsh"]{println!("{}: {}",p,if stat(p).is_ok_and(|s|s.contains("kind=file")){"file present (not tested)"}else{"not found"});}0},
 "managedinfo" if args.len()==1=>match load(&super::resolve(cwd,&args[0])){Ok(b)=>if inspect(&b).is_some(){0}else{println!("Not a supported PE/CLI image or malformed metadata");1},Err(e)=>{println!("{}",e);1}},
 _=>{println!("See managedhelp");2}})}
