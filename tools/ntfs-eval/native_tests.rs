// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Real foreign-created offline fixture tests for the restricted native engine.
use super::*;
use ntfs_api::{Operation,OptIn,Reservation,Session};
fn fixture()->(Image,Image,u64){
    let dir=std::env::var_os("HKOS_NATIVE_FIXTURE_DIR").expect("set HKOS_NATIVE_FIXTURE_DIR to a disposable native fixture directory");
    let p=Path::new(&dir);let bytes=std::fs::read(p.join("volume.raw")).unwrap();let control=std::fs::read(p.join("journal-v2.raw")).unwrap();
    let reference=u64::from_le_bytes(control[48..56].try_into().unwrap());
    (Image::new(bytes),Image::new(control[512..].to_vec()),reference)
}
fn run(v:&mut Image,j:&mut Image,r:u64,write:bool)->Result<(),ntfs_api::Error<ntfs_resident::Error>>{
    let vr=Reservation{device:1,start:0,bytes:BlockIo::size(v)};let jr=Reservation{device:2,start:512,bytes:BlockIo::size(j)};
    let mut s=Session::open(OptIn::Experimental,v,j,vr,jr,ntfs_resident::ResidentTestEngine::new(r))?;
    s.execute(Operation::ReplayWindowsLog)?;
    if write{s.execute(Operation::Write{path:"/HKOS-NATIVE.txt",bytes:ntfs_resident::AFTER})?;}Ok(())
}
#[test]fn native_resident_interruption_sweep_is_old_or_new_and_recovery_is_idempotent(){
    let (base,log,r)=fixture();let mut full=base.clone();let mut full_log=log.clone();run(&mut full,&mut full_log,r,true).unwrap();
    let mut cases=0;
    for journal in [false,true]{let events=if journal{full_log.events}else{full.events};for tear in [false,true]{for cut in 0..events{
        let mut v=base.clone();let mut j=log.clone();if journal{j.cut=Some(cut);j.tear=tear;}else{v.cut=Some(cut);v.tear=tear;}
        assert!(catch_unwind(AssertUnwindSafe(||run(&mut v,&mut j,r,true))).is_err());v.cut=None;j.cut=None;
        run(&mut v,&mut j,r,false).unwrap();assert!(v.bytes==base.bytes||v.bytes==full.bytes,"native cut {cut}, journal {journal}, tear {tear}");
        let recovered=v.bytes.clone();run(&mut v,&mut j,r,false).unwrap();assert_eq!(v.bytes,recovered);cases+=1;
    }}}
    assert!(cases>0);println!("NATIVE_NTFS_FAULT_CASES={cases} failures=0");
}
#[test]fn native_engine_refuses_create_and_other_paths_without_writes(){
    let (mut v,mut j,r)=fixture();let before=v.bytes.clone();
    let vr=Reservation{device:1,start:0,bytes:BlockIo::size(&v)};let jr=Reservation{device:2,start:512,bytes:BlockIo::size(&j)};
    let mut s=Session::open(OptIn::Experimental,&mut v,&mut j,vr,jr,ntfs_resident::ResidentTestEngine::new(r)).unwrap();
    s.execute(Operation::ReplayWindowsLog).unwrap();
    assert!(matches!(s.execute(Operation::Create{parent:"/",name:"unauthorized.txt"}),Err(ntfs_api::Error::Engine(ntfs_resident::Error::Unsupported))));
    drop(s);assert_eq!(v.bytes,before);assert_eq!(v.events,0);
}