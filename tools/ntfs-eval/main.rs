// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Host-only qualification harness. No physical-device or kernel write interface.
extern crate alloc;
#[path = "../../kernel/src/pure/foreignfs.rs"] mod foreignfs;
#[path = "../../kernel/src/pure/ntfs_write.rs"] mod ntfs_write;
#[path = "../../kernel/src/pure/ntfs_validate.rs"] mod ntfs_validate;
#[path = "../../kernel/src/pure/ntfs_journal.rs"] mod ntfs_journal;
#[path = "../../kernel/src/pure/ntfs_api.rs"] mod ntfs_api;
mod api;
#[cfg(feature = "ntfs-write-test")]
#[path = "../../kernel/src/pure/ntfs_resident.rs"] mod ntfs_resident;
#[cfg(all(test, feature = "ntfs-write-test"))] mod native_tests;
#[cfg(test)] mod journal_tests;
#[cfg(test)] mod nonresident_tests;
use fs_ntfs::{attr_io::AttrType, block_io::BlockIo, fsck, read, write};
use sha2::{Digest, Sha256};
use std::{ops::Range, path::Path, panic::{catch_unwind, AssertUnwindSafe}};

#[derive(Clone)]
struct Image { bytes: Vec<u8>, events: usize, cut: Option<usize>, tear: bool, writable: bool }
impl Image {
    fn new(bytes: Vec<u8>) -> Self { Self { bytes, events: 0, cut: None, tear: false, writable: true } }
    fn range(&self, off: u64, len: usize) -> Result<Range<usize>, String> {
        let start = usize::try_from(off).map_err(|_| "offset overflow")?;
        let end = start.checked_add(len).filter(|end| *end <= self.bytes.len()).ok_or("image bounds")?;
        Ok(start..end)
    }
    fn event(&mut self) { if self.cut == Some(self.events) { std::panic::panic_any("simulated power loss"); } self.events += 1; }
}
impl BlockIo for Image {
    fn read_exact_at(&mut self, off: u64, out: &mut [u8]) -> Result<(), String> {
        let r = self.range(off, out.len())?; out.copy_from_slice(&self.bytes[r]); Ok(())
    }
    fn write_all_at(&mut self, off: u64, data: &[u8]) -> Result<(), String> {
        if !self.writable { return Err("read-only test transport".into()); }
        let r = self.range(off, data.len())?;
        let mut n = 0;
        while n < data.len() {
            let count = (512 - (r.start + n) % 512).min(data.len() - n);
            if self.tear && self.cut == Some(self.events) {
                let half = count / 2; self.bytes[r.start+n..r.start+n+half].copy_from_slice(&data[n..n+half]);
            }
            self.event(); self.bytes[r.start+n..r.start+n+count].copy_from_slice(&data[n..n+count]); n += count;
        }
        Ok(())
    }
    fn size(&self) -> u64 { self.bytes.len() as u64 }
    fn sync(&mut self) -> Result<(), String> { self.event(); Ok(()) }
    fn can_sync(&self) -> bool { self.writable }
}
impl foreignfs::Source for Image {
    fn len(&self) -> u64 { BlockIo::size(self) }
    fn read_at(&mut self, off: u64, out: &mut [u8]) -> bool { self.read_exact_at(off, out).is_ok() }
}
fn data(io: &mut impl BlockIo, name: &str) -> Result<Vec<u8>, fs_ntfs::error::Error> {
    let rec = read::resolve_path(io, name)?;
    read::read_attribute_value(io, rec, AttrType::Data, None)
}
fn mutate(io: &mut impl BlockIo, op: &str) -> Result<(), fs_ntfs::error::Error> {
    match op {
        "create" => { write::create_file_io(io, "/", "HKOS-CREATE.txt")?; }
        "grow" => { write::write_file_contents_io(io, "/HKOS-EVAL.txt", &vec![0x5a; 8192])?; }
        "rename" => { write::rename_io(io, "/HKOS-EVAL.txt", "HKOS-RENAMED.txt")?; }
        "unlink" => { write::unlink_io(io, "/HKOS-EVAL.txt")?; }
        _ => return Err(fs_ntfs::error::Error::invalid("unknown test operation")),
    } Ok(())
}
impl ntfs_journal::Io for Image {
    fn size(&self) -> u64 { BlockIo::size(self) }
    fn can_sync(&self) -> bool { BlockIo::can_sync(self) }
    fn read(&mut self, off:u64, b:&mut[u8])->ntfs_journal::Result<()> { self.read_exact_at(off,b).map_err(|_|ntfs_journal::Error::Io) }
    fn write(&mut self, off:u64, b:&[u8])->ntfs_journal::Result<()> { self.write_all_at(off,b).map_err(|_|ntfs_journal::Error::Io) }
    fn flush(&mut self)->ntfs_journal::Result<()> { self.sync().map_err(|_|ntfs_journal::Error::Io) }
}
struct Staged<'a> { tx: ntfs_journal::Transaction<'a, Image>, oracle: Image }
impl BlockIo for Staged<'_> {
    fn size(&self)->u64 { self.tx.size() }
    fn can_sync(&self)->bool { true }
    fn read_exact_at(&mut self, off:u64,b:&mut[u8])->Result<(),String> { self.tx.read(off,b).map_err(|e|format!("HKOS journal: {e:?}")) }
    fn write_all_at(&mut self, off:u64,b:&[u8])->Result<(),String> { self.tx.write(off,b).map_err(|e|format!("HKOS journal: {e:?}"))?; self.oracle.write_all_at(off,b) }
    fn sync(&mut self)->Result<(),String> { self.tx.flush().map_err(|e|format!("HKOS journal: {e:?}")) }
}
fn journal_error(e:ntfs_journal::Error)->fs_ntfs::error::Error { fs_ntfs::error::Error::invalid(format!("HKOS journal: {e:?}")) }
fn transaction<F>(io:&mut Image,journal:&mut Image,f:F)->Result<(),fs_ntfs::error::Error>
where F:FnOnce(&mut Staged<'_>)->Result<(),fs_ntfs::error::Error> {
    transaction_with_oracle(io,journal,f,&mut None)
}
fn transaction_with_oracle<F>(io:&mut Image,journal:&mut Image,f:F,expected:&mut Option<[u8;32]>)->Result<(),fs_ntfs::error::Error>
where F:FnOnce(&mut Staged<'_>)->Result<(),fs_ntfs::error::Error> {
    ntfs_journal::recover(io,journal).map_err(journal_error)?;
    // Independent write-through oracle receives exactly the same unmodified
    // upstream bytes, NOT the journal's sector map or recovery digest.
    // Runtime timestamps vary per invocation, so each cut has its own oracle.
    let oracle=Image::new(io.bytes.clone());
    let mut staged=Staged {tx:ntfs_journal::Transaction::new(io,journal).map_err(journal_error)?,oracle};
    f(&mut staged)?;staged.sync()?;
    *expected=Some(Sha256::digest(&staged.oracle.bytes).into());
    let Staged {tx,oracle}=staged;drop(oracle);tx.commit(journal).map_err(journal_error)
}
fn operation(io:&mut Image,journal:&mut Image,op:&str,journaled:bool,expected:&mut Option<[u8;32]>)->Result<(),fs_ntfs::error::Error> {
    if journaled {
        let bytes = vec![0x5a;8192];
        let operation = match op {
            "create" => ntfs_api::Operation::Create { parent: "/", name: "HKOS-CREATE.txt" },
            "grow" => ntfs_api::Operation::Write { path: "/HKOS-EVAL.txt", bytes: &bytes },
            "rename" => ntfs_api::Operation::Rename { path: "/HKOS-EVAL.txt", name: "HKOS-RENAMED.txt" },
            "unlink" => ntfs_api::Operation::Unlink { path: "/HKOS-EVAL.txt" },
            _ => return Err(fs_ntfs::error::Error::invalid("unknown API operation")),
        };
        api::run(io,journal,operation,expected)
    } else {mutate(io,op)?;io.sync().map_err(fs_ntfs::error::Error::invalid)}
}
fn check_case(image:&mut Image,journal:&mut Image,seed:&Image,expected:Option<[u8;32]>,baseline:&[fs_ntfs::fsck::CheckFinding],journaled:bool)->bool {
    image.cut=None;journal.cut=None;image.events=0;journal.events=0;
    let core_recovery=if journaled {ntfs_journal::recover(image,journal).map(|_|())} else {Ok(())};
    let actual:[u8;32]=Sha256::digest(&image.bytes).into();
    let atomic=!journaled||image.bytes==seed.bytes||Some(actual)==expected;
    let recovery=if core_recovery.is_err() {Err(journal_error(ntfs_journal::Error::Integrity))} else if journaled {
        // Recover HKOS intent BEFORE keeping upstream Windows crash-log replay.
        api::run(image,journal,ntfs_api::Operation::ReplayWindowsLog,&mut None)
    } else {fsck::prepare_rw_mount_replaying_io(image).map(|_|())};
    let after=fsck::check_io(image);
    recovery.is_ok() && atomic && after.is_ok_and(|c|c.findings.iter().all(|f|baseline.contains(f)))
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().collect();
    let journaled=args.get(3).is_some_and(|s|s=="--journal");
    if !(args.len()==3||args.len()==4&&journaled) {return Err("usage: ntfs-eval OFFLINE_NTFS_PARTITION NEW_OUTPUT_DIRECTORY [--journal]".into());}
    let source=Path::new(&args[1]);let meta=std::fs::symlink_metadata(source)?;
    if !meta.file_type().is_file()||meta.len()>256*1024*1024{return Err("bounded regular file required; no devices/symlinks".into());}
    let output=Path::new(&args[2]);std::fs::create_dir(output)?;
    let mut original=Image::new(std::fs::read(source)?);original.writable=false;
    let gate=ntfs_validate::inspect(&mut original,ntfs_validate::Limits::default());
    println!("{{\"phase\":\"hkos_preflight\",\"result\":{:?},\"writes_enabled\":false}}",format!("{gate:?}"));
    let before=original.bytes.clone();let baseline_import=foreignfs::ntfs(&mut original).is_some();
    println!("{{\"phase\":\"hkos_original_import\",\"accepted\":{baseline_import}}}");
    let check=fsck::check_io(&mut original)?;
    println!("{{\"phase\":\"upstream_readonly\",\"records\":{},\"findings\":{},\"log\":{:?}}}",check.records_scanned,check.findings.len(),format!("{:?}",check.logfile));
    assert_eq!(original.bytes,before);
    let mut seed=Image::new(before.clone());let mut empty_journal=Image::new(vec![0;ntfs_journal::JOURNAL_BYTES]);
    ntfs_journal::provision(&mut seed,&mut empty_journal).map_err(journal_error)?;
    if journaled {transaction(&mut seed,&mut empty_journal,|staged| {
        fsck::prepare_rw_mount_replaying_io(staged)?;fsck::retire_usn_journal_io(staged)?;
        write::create_file_io(staged,"/","HKOS-EVAL.txt")?;
        write::write_file_contents_io(staged,"/HKOS-EVAL.txt",b"HKOS-RUST-NTFS")?;Ok(())
    })?;} else {
        fsck::prepare_rw_mount_io(&mut seed)?;fsck::retire_usn_journal_io(&mut seed)?;
        write::create_file_io(&mut seed,"/","HKOS-EVAL.txt")?;
        write::write_file_contents_io(&mut seed,"/HKOS-EVAL.txt",b"HKOS-RUST-NTFS")?;seed.sync()?;
    }
    assert_eq!(data(&mut seed,"/HKOS-EVAL.txt")?,b"HKOS-RUST-NTFS");
    let baseline=fsck::check_io(&mut seed)?.findings;
    println!("{{\"phase\":\"resident_roundtrip\",\"findings\":{},\"hkos_journal\":{journaled}}}",baseline.len());
    // Fresh explicit sidecar reservation for the now-seeded volume. No old
    // payloads are needed, and no source filesystem space is taken.
    empty_journal=Image::new(vec![0;ntfs_journal::JOURNAL_BYTES]);ntfs_journal::provision(&mut seed,&mut empty_journal).map_err(journal_error)?;
    empty_journal.events=0;seed.events=0;
    let hook=std::panic::take_hook();std::panic::set_hook(Box::new(|_|{}));
    let mut cases=0;let mut failures=0;let mut extra_cases=0;let mut extra_failures=0;let mut snapshots=0;
    for op in ["create","grow","rename","unlink"] {
        let mut legacy=seed.clone();legacy.events=0;mutate(&mut legacy,op)?;legacy.sync()?;let events=legacy.events;
        let mut full=seed.clone();let mut full_log=empty_journal.clone();
        let mut full_expected=None;operation(&mut full,&mut full_log,op,journaled,&mut full_expected)?;
        if journaled {assert_eq!(Some(Sha256::digest(&full.bytes).into()),full_expected,"completed state differs from upstream oracle");}
        drop(legacy);
        let home_events=full.events;let log_events=full_log.events;
        assert_eq!(fsck::check_io(&mut full)?.findings,baseline);
        println!("{{\"phase\":\"completed_operation\",\"operation\":{op:?},\"original_events\":{events},\"home_events\":{home_events},\"journal_events\":{log_events}}}");
        if op=="grow"{assert_eq!(data(&mut full,"/HKOS-EVAL.txt")?,vec![0x5a;8192]);}
        std::fs::write(output.join(format!("completed-{op}.raw")),&full.bytes)?;
        for tear in [false,true] {for cut in 0..events {
            let mut image=seed.clone();let mut journal=empty_journal.clone();image.cut=Some(cut);image.tear=tear;let mut expected=None;
            assert!(catch_unwind(AssertUnwindSafe(||operation(&mut image,&mut journal,op,journaled,&mut expected))).is_err(),"cut not reached");
            let passed=check_case(&mut image,&mut journal,&seed,expected,&baseline,journaled);
            let readback=match op {
                "grow"=>data(&mut image,"/HKOS-EVAL.txt").is_ok_and(|b|b==b"HKOS-RUST-NTFS"||b==vec![0x5a;8192]),
                "rename"=>data(&mut image,"/HKOS-EVAL.txt").or_else(|_|data(&mut image,"/HKOS-RENAMED.txt")).is_ok_and(|b|b==b"HKOS-RUST-NTFS"),
                "create"=>data(&mut image,"/HKOS-EVAL.txt").is_ok_and(|b|b==b"HKOS-RUST-NTFS"),
                "unlink"=>match data(&mut image,"/HKOS-EVAL.txt"){Ok(b)=>b==b"HKOS-RUST-NTFS",Err(e)=>e.kind()==fs_ntfs::error::Kind::NotFound},_=>false,
            };
            let failed=!passed||!readback;cases+=1;failures+=usize::from(failed);
            println!("{{\"phase\":\"original_fault_case\",\"operation\":{op:?},\"cut\":{cut},\"tear\":{tear},\"passed\":{},\"whole_image_old_or_new_required\":{journaled}}}",!failed);
            if failed&&snapshots<4{std::fs::write(output.join(format!("failed-{op}-{cut}-{tear}.raw")),&image.bytes)?;snapshots+=1;}
        }}
        if journaled {
            // Sweep NEW payload/header/commit/retirement boundaries, not just
            // the original engine's home writes. Include its extra home flush.
            for tear in [false,true] {for side in ["journal","home_extra"] {
                let cuts=if side=="journal"{0..log_events}else{events..home_events};
                for cut in cuts {
                    let mut image=seed.clone();let mut journal=empty_journal.clone();
                    if side=="journal"{journal.cut=Some(cut);journal.tear=tear;}else{image.cut=Some(cut);image.tear=tear;}
                    let mut expected=None;
                    assert!(catch_unwind(AssertUnwindSafe(||operation(&mut image,&mut journal,op,true,&mut expected))).is_err());
                    let passed=check_case(&mut image,&mut journal,&seed,expected,&baseline,true);extra_cases+=1;extra_failures+=usize::from(!passed);
                    println!("{{\"phase\":\"journal_fault_case\",\"operation\":{op:?},\"side\":{side:?},\"cut\":{cut},\"tear\":{tear},\"passed\":{passed}}}");
                }
            }}
            // A durable intent with a crash at the first home write, then cuts
            // at EVERY recovery write/flush and journal retirement boundary.
            let mut pending=seed.clone();let mut pending_log=empty_journal.clone();pending.cut=Some(0);
            let mut pending_expected=None;
            assert!(catch_unwind(AssertUnwindSafe(||operation(&mut pending,&mut pending_log,op,true,&mut pending_expected))).is_err());pending.cut=None;pending.events=0;pending_log.events=0;
            let mut recovered=pending.clone();let mut recovered_log=pending_log.clone();ntfs_journal::recover(&mut recovered,&mut recovered_log).map_err(journal_error)?;
            let recover_home=recovered.events;let recover_log=recovered_log.events;
            for tear in [false,true] {for side in ["recovery_home","recovery_journal"] {
                let count=if side=="recovery_home"{recover_home}else{recover_log};
                for cut in 0..count {
                    let mut image=pending.clone();let mut journal=pending_log.clone();
                    if side=="recovery_home"{image.cut=Some(cut);image.tear=tear;}else{journal.cut=Some(cut);journal.tear=tear;}
                    assert!(catch_unwind(AssertUnwindSafe(||ntfs_journal::recover(&mut image,&mut journal))).is_err());
                    let passed=check_case(&mut image,&mut journal,&seed,pending_expected,&baseline,true);extra_cases+=1;extra_failures+=usize::from(!passed);
                    println!("{{\"phase\":\"recovery_fault_case\",\"operation\":{op:?},\"side\":{side:?},\"cut\":{cut},\"tear\":{tear},\"passed\":{passed}}}");
                }
            }}
        }
    }
    std::panic::set_hook(hook);assert_eq!(cases,204,"original fault matrix changed");
    let hkos_readback=foreignfs::ntfs(&mut seed).is_some_and(|entries|entries.iter().any(|e|e.name=="HKOS-EVAL.txt"&&e.data==b"HKOS-RUST-NTFS"));
    assert_eq!(std::fs::read(source)?,before,"source changed");
    println!("{{\"phase\":\"summary\",\"hkos_journal\":{journaled},\"fault_cases\":{cases},\"failed_recovery_or_atomicity\":{failures},\"additional_journal_recovery_cases\":{extra_cases},\"additional_failures\":{extra_failures},\"hkos_import_readback\":{hkos_readback},\"source_unchanged\":true,\"real_drive_writes_enabled\":false}}");
    if journaled&&(failures!=0||extra_failures!=0){return Err("HKOS journal qualification failed".into());}Ok(())
}
#[cfg(test)] mod adapter_tests {
    use super::*;
    #[test] fn out_of_bounds_and_overflow_never_write() { let mut i=Image::new(vec![7;512]); assert!(i.write_all_at(u64::MAX,&[1]).is_err());assert!(i.write_all_at(511,&[1,2]).is_err());assert_eq!(i.bytes,vec![7;512]); }
    #[test] fn readonly_never_writes() { let mut i=Image::new(vec![7;512]);i.writable=false;assert!(i.write_all_at(0,&[1]).is_err());assert!(!BlockIo::can_sync(&i));assert_eq!(i.bytes,vec![7;512]); }
    #[test] fn crash_stops_before_second_sector() { let mut i=Image::new(vec![0;1024]);i.cut=Some(1);let r=catch_unwind(AssertUnwindSafe(||i.write_all_at(0,&vec![7;1024])));assert!(r.is_err());assert_eq!(&i.bytes[..512],&[7;512]);assert_eq!(&i.bytes[512..],&[0;512]); }
    #[test] fn torn_write_changes_only_half_of_cut_sector() { let mut i=Image::new(vec![0;512]);i.cut=Some(0);i.tear=true;let r=catch_unwind(AssertUnwindSafe(||i.write_all_at(0,&[7;512])));assert!(r.is_err());assert_eq!(&i.bytes[..256],&[7;256]);assert_eq!(&i.bytes[256..],&[0;256]); }
}