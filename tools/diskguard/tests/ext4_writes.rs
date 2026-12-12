// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Real e2fsprogs differential checks. Run explicitly with installed tool paths;
//! these tests never mount a volume or touch a physical device.
use hkos_diskguard::{copy_image, foreign_write::{create_file, Ext4Tools, Format}, verify};
use std::{fs, io::{Seek,SeekFrom,Write}, path::{Path,PathBuf}, process::Command, sync::atomic::{AtomicU64,Ordering}};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Fixture { dir: PathBuf, source: PathBuf, payload: PathBuf, tools: Ext4Tools }
impl Fixture {
    fn new() -> Self {
        let dir=std::env::temp_dir().join(format!("hkos-ext4-write-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();
        let tools=Ext4Tools { debugfs: std::env::var_os("HKOS_DEBUGFS").expect("HKOS_DEBUGFS").into(),
            e2fsck: std::env::var_os("HKOS_E2FSCK").expect("HKOS_E2FSCK").into() };
        let source=dir.join("source.img"); let payload=dir.join("payload");
        fs::File::create(&source).unwrap().set_len(32*1024*1024).unwrap();
        assert!(Command::new(std::env::var_os("HKOS_MKE2FS").expect("HKOS_MKE2FS"))
            .args(["-q","-t","ext4","-F"]).arg(&source).status().unwrap().success());
        fs::write(&payload,vec![0x35;16384+123]).unwrap();
        Self {dir,source,payload,tools}
    }
    fn write(&self,source:&Path,output:&Path,name:&str)->std::io::Result<([u8;32],[u8;32])> {
        create_file(Format::Ext4,source,output,&self.payload,name,&self.tools)
    }
    fn checkpoint(&self)->[u8;32] { copy_image(&self.source,&self.dir.join("backup.img"),None).unwrap() }
}
impl Drop for Fixture { fn drop(&mut self) {let _=fs::remove_dir_all(&self.dir);} }
#[test]
#[ignore = "requires HKOS_DEBUGFS, HKOS_E2FSCK and HKOS_MKE2FS installed tools"]
fn ext4_creation_keeps_original_and_recovers_from_backup() {
    let f=Fixture::new(); let old=f.checkpoint(); let output=f.dir.join("edited.img");
    let (before,after)=f.write(&f.source,&output,"/hkos-test.txt").unwrap();
    assert_eq!(old,before); assert_ne!(before,after); verify(&f.source,old).unwrap(); verify(&output,after).unwrap();
    let readback=f.dir.join("readback");
    let command=format!("dump /hkos-test.txt {}",readback.display());
    assert!(Command::new(&f.tools.debugfs).args(["-R",&command]).arg(&output).status().unwrap().success());
    assert_eq!(fs::read(&readback).unwrap(),fs::read(&f.payload).unwrap());
    let stat=Command::new(&f.tools.debugfs).args(["-R","stat /hkos-test.txt"]).arg(&output).output().unwrap();
    let stat=String::from_utf8_lossy(&stat.stdout); assert!(stat.contains("Mode:  0600"));
    assert!(stat.contains("User:     0") && stat.contains("Group:     0"));
    fs::write(&output,b"damaged edited image").unwrap();
    copy_image(&f.dir.join("backup.img"),&f.dir.join("restored.img"),Some(old)).unwrap();
    verify(&f.dir.join("restored.img"),old).unwrap();
    assert_eq!(fs::read(&output).unwrap(),b"damaged edited image");
}
#[test]
#[ignore = "requires installed reference tools"]
fn ext4_existing_file_cannot_be_overwritten() {
    let f=Fixture::new();let first=f.dir.join("first.img");let (_,hash)=f.write(&f.source,&first,"/keep.txt").unwrap();
    let out=f.dir.join("second.img");assert!(f.write(&first,&out,"/keep.txt").is_err());
    assert!(!out.exists());verify(&first,hash).unwrap();
    let existing=f.dir.join("existing.img");fs::write(&existing,b"keep destination").unwrap();
    assert!(f.write(&first,&existing,"/other.txt").is_err());
    assert_eq!(fs::read(&existing).unwrap(),b"keep destination");verify(&first,hash).unwrap();
}
#[test]
#[ignore = "requires installed reference tools"]
fn ext4_dirty_volume_never_reaches_write_tools() {
    let f=Fixture::new();let mut disk=fs::OpenOptions::new().write(true).open(&f.source).unwrap();
    disk.seek(SeekFrom::Start(1024+58)).unwrap();disk.write_all(&2u16.to_le_bytes()).unwrap();drop(disk);
    let hash=f.checkpoint();let out=f.dir.join("refused.img");
    assert!(f.write(&f.source,&out,"/test.txt").is_err());assert!(!out.exists());verify(&f.source,hash).unwrap();
}
#[test]
#[ignore = "requires installed reference tools"]
fn ext4_corrupt_metadata_never_publishes_output() {
    let f=Fixture::new();let mut disk=fs::OpenOptions::new().write(true).open(&f.source).unwrap();
    disk.seek(SeekFrom::Start(1024+32)).unwrap();disk.write_all(&0u32.to_le_bytes()).unwrap();drop(disk);
    let hash=f.checkpoint();let out=f.dir.join("refused.img");
    assert!(f.write(&f.source,&out,"/test.txt").is_err());assert!(!out.exists());verify(&f.source,hash).unwrap();
}

#[test]
#[ignore = "requires installed reference tools"]
fn ext4_readonly_feature_cannot_be_bypassed_by_host_tools() {
    let f=Fixture::new();let mut disk=fs::OpenOptions::new().read(true).write(true).open(&f.source).unwrap();
    use std::io::Read;
    disk.seek(SeekFrom::Start(1024+100)).unwrap();let mut flags=[0;4];disk.read_exact(&mut flags).unwrap();
    disk.seek(SeekFrom::Start(1024+100)).unwrap();disk.write_all(&(u32::from_le_bytes(flags)|0x1000).to_le_bytes()).unwrap();drop(disk);
    let hash=f.checkpoint();let out=f.dir.join("refused.img");
    assert!(f.write(&f.source,&out,"/test.txt").is_err());assert!(!out.exists());verify(&f.source,hash).unwrap();
}

#[cfg(unix)]
#[test]
#[ignore = "requires installed reference tools and Unix process signals"]
fn ext4_process_killed_after_mutation_preserves_recovery_image() {
    use std::os::unix::fs::PermissionsExt;
    let f=Fixture::new();let hash=f.checkpoint();let wrapper=f.dir.join("interrupt-debugfs");
    let actual=f.tools.debugfs.to_str().unwrap();assert!(!actual.contains('\''));
    fs::write(&wrapper,format!("#!/bin/sh\nif [ \"$1\" = '-w' ]; then\n '{actual}' \"$@\"\n kill -KILL \"$PPID\"\n exit 0\nfi\nexec '{actual}' \"$@\"\n")).unwrap();
    fs::set_permissions(&wrapper,fs::Permissions::from_mode(0o700)).unwrap();
    let out=f.dir.join("interrupted.img");
    let status=Command::new(env!("CARGO_BIN_EXE_hkos-diskguard")).arg("ext4-create")
        .arg(&f.source).arg(&out).arg(&f.payload).arg("/test.txt").arg(&wrapper).arg(&f.tools.e2fsck)
        .arg("--offline").status().unwrap();
    assert!(!status.success());assert!(!out.exists());verify(&f.source,hash).unwrap();
    let stages=fs::read_dir(&f.dir).unwrap().filter_map(Result::ok)
        .filter(|e|e.file_name().to_string_lossy().starts_with(".hkos-write-")).collect::<Vec<_>>();
    assert_eq!(stages.len(),1);assert!(stages[0].path().join("stage.img").exists());
    copy_image(&f.dir.join("backup.img"),&f.dir.join("restored.img"),Some(hash)).unwrap();
    verify(&f.dir.join("restored.img"),hash).unwrap();
}