// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Concrete safety rules, using the same alloc/core journal as the harness.
use super::*;
use ntfs_journal::{Io, Transaction, Error as JError, Recovery, JOURNAL_BYTES};
fn pair() -> (Image, Image) {
    let mut v = Image::new(vec![0; 8192]);
    v.bytes[3..11].copy_from_slice(b"NTFS    "); v.bytes[510..512].copy_from_slice(&[0x55, 0xaa]);
    let mut j = Image::new(vec![0; JOURNAL_BYTES]); ntfs_journal::provision(&mut v, &mut j).unwrap();
    v.events = 0; j.events = 0; (v,j)
}
#[test] fn a_foreign_byte_at_the_last_sector_prevents_provisioning() {
    let (mut v, _) = pair(); let mut j = Image::new(vec![0; JOURNAL_BYTES]); j.bytes[JOURNAL_BYTES-1] = 9;
    let before = j.bytes.clone(); assert_eq!(ntfs_journal::provision(&mut v,&mut j),Err(JError::ForeignJournal)); assert_eq!(j.bytes,before);
}
#[test] fn an_unreadable_reservation_never_gets_an_anchor() {
    struct FailRead(Image);
    impl Io for FailRead {
        fn size(&self)->u64 { BlockIo::size(&self.0) } fn can_sync(&self)->bool { true }
        fn read(&mut self,off:u64,b:&mut[u8])->ntfs_journal::Result<()> { if off==2048 { return Err(JError::Io); } Io::read(&mut self.0,off,b) }
        fn write(&mut self,off:u64,b:&[u8])->ntfs_journal::Result<()> { Io::write(&mut self.0,off,b) }
        fn flush(&mut self)->ntfs_journal::Result<()> { Io::flush(&mut self.0) }
    }
    let (mut v,_) = pair(); let mut j=FailRead(Image::new(vec![0;JOURNAL_BYTES]));
    assert_eq!(ntfs_journal::provision(&mut v,&mut j),Err(JError::Io)); assert!(j.0.bytes.iter().all(|b|*b==0));
}
#[test] fn staged_writes_are_invisible_on_drop_and_reads_see_them() {
    let (mut v,mut j)=pair(); let before=v.bytes.clone();
    { let mut tx=Transaction::new(&mut v,&mut j).unwrap();tx.write(600,b"new").unwrap();let mut b=[0;3];tx.read(600,&mut b).unwrap();assert_eq!(&b,b"new"); }
    assert_eq!(v.bytes,before);assert_eq!(ntfs_journal::recover(&mut v,&mut j),Ok(Recovery::Idle));
}
#[test] fn immutable_boot_sector_and_overflow_are_refused() {
    let (mut v,mut j)=pair();let before=v.bytes.clone();let mut tx=Transaction::new(&mut v,&mut j).unwrap();
    assert_eq!(tx.write(0,b"bad"),Err(JError::Bounds));assert_eq!(tx.write(u64::MAX,b"bad"),Err(JError::Bounds));drop(tx);assert_eq!(v.bytes,before);
}
#[test] fn no_flush_and_wrong_volume_identity_refuse_without_changes() {
    let (mut v,mut j)=pair();v.writable=false;assert_eq!(ntfs_journal::recover(&mut v,&mut j),Err(JError::NoFlush));
    v.writable=true;v.bytes[72]=1;let before=v.bytes.clone();assert_eq!(ntfs_journal::recover(&mut v,&mut j),Err(JError::ForeignJournal));assert_eq!(v.bytes,before);
}
fn pending() -> (Image,Image) {
    let (mut v,mut j)=pair();v.cut=Some(0);
    let r=catch_unwind(AssertUnwindSafe(|| { let mut tx=Transaction::new(&mut v,&mut j).unwrap();tx.write(600,b"new").unwrap();tx.commit(&mut j).unwrap(); }));
    assert!(r.is_err());v.cut=None;(v,j)
}
#[test] fn committed_payload_damage_refuses_and_preserves_every_byte() {
    let (mut v,mut j)=pending();j.bytes[2048+520]^=1;let before=v.bytes.clone();let log=j.bytes.clone();
    assert_eq!(ntfs_journal::recover(&mut v,&mut j),Err(JError::Integrity));assert_eq!(v.bytes,before);assert_eq!(j.bytes,log);
}
#[test] fn unrelated_home_damage_refuses_without_overwriting_it() {
    let (mut v,mut j)=pending();v.bytes[4096]=23;let before=v.bytes.clone();let log=j.bytes.clone();
    assert_eq!(ntfs_journal::recover(&mut v,&mut j),Err(JError::Integrity));assert_eq!(v.bytes,before);assert_eq!(j.bytes,log);
}
#[test] fn committed_intent_recovers_then_reopen_is_idempotent() {
    let (mut v,mut j)=pending();assert_eq!(ntfs_journal::recover(&mut v,&mut j),Ok(Recovery::Replayed));assert_eq!(&v.bytes[600..603],b"new");
    let before=v.bytes.clone();assert_eq!(ntfs_journal::recover(&mut v,&mut j),Ok(Recovery::Idle));assert_eq!(v.bytes,before);
}
#[test] fn every_commit_and_recovery_boundary_handles_sector_tears() {
    let (v,j)=pair();let before=v.bytes.clone();let mut finished=v.clone();let mut log=j.clone();
    {let mut tx=Transaction::new(&mut finished,&mut log).unwrap();tx.write(600,&[9;1600]).unwrap();tx.flush().unwrap();tx.commit(&mut log).unwrap();}
    for side in [false,true] {let events=if side{log.events}else{finished.events};for tear in [false,true] {for cut in 0..events {
        let mut home=v.clone();let mut journal=j.clone();if side {journal.cut=Some(cut);journal.tear=tear;} else {home.cut=Some(cut);home.tear=tear;}
        assert!(catch_unwind(AssertUnwindSafe(||{let mut tx=Transaction::new(&mut home,&mut journal).unwrap();tx.write(600,&[9;1600]).unwrap();tx.flush().unwrap();tx.commit(&mut journal).unwrap();})).is_err());
        home.cut=None;journal.cut=None;ntfs_journal::recover(&mut home,&mut journal).unwrap();assert!(home.bytes==before||home.bytes==finished.bytes);
        let snapshot=home.bytes.clone();ntfs_journal::recover(&mut home,&mut journal).unwrap();assert_eq!(home.bytes,snapshot);
    }}}
}
#[test] fn sector_budget_is_enforced_without_home_writes() {
    let (mut v,mut j)=pair(); v.bytes.resize((ntfs_journal::MAX_SECTORS+2)*512,0); j.bytes.fill(0);ntfs_journal::provision(&mut v,&mut j).unwrap();let before=v.bytes.clone();
    let mut tx=Transaction::new(&mut v,&mut j).unwrap();assert_eq!(tx.write(512,&vec![1;(ntfs_journal::MAX_SECTORS+1)*512]),Err(JError::Budget));drop(tx);assert_eq!(v.bytes,before);
}
