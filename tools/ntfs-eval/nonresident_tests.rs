// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Offline upstream-adapter tests, NOT native kernel mutation evidence.
use super::*;
use ntfs_api::Operation;
fn fixture()->(Image,Image){
    let path=std::env::var_os("HKOS_NONRESIDENT_FIXTURE").expect("set HKOS_NONRESIDENT_FIXTURE to an offline NTFS volume");
    let mut v=Image::new(std::fs::read(path).unwrap());
    let mut j=Image::new(vec![0;ntfs_journal::JOURNAL_BYTES]);
    ntfs_journal::provision(&mut v,&mut j).unwrap();(v,j)
}
fn create(v:&mut Image,j:&mut Image)->Result<(),fs_ntfs::error::Error>{
    api::run(v,j,Operation::CreateWithData{parent:"/",name:"HKOS-NONRESIDENT.bin",bytes:&vec![0x51;8192]},&mut None)
}
fn publish(v:&Image,phase:&str,expected:&[u8]){
    let Some(dir)=std::env::var_os("HKOS_NONRESIDENT_OUTPUT")else{return;};
    let root=Path::new(&dir);if phase=="created"{std::fs::create_dir(root).unwrap();}
    let mut f=std::fs::OpenOptions::new().write(true).create_new(true).open(root.join(format!("{phase}.volume.raw"))).unwrap();
    use std::io::Write;f.write_all(&v.bytes).unwrap();f.sync_all().unwrap();
    let sentinel=format!("{:x}",Sha256::digest(b"preserve sentinel\n"));
    let creator=std::env::var("HKOS_FIXTURE_CREATOR").expect("set HKOS_FIXTURE_CREATOR to actual volume creator");
    assert!(["Windows","Linux","HKOS","other"].contains(&creator.as_str()));
    let files=if phase=="deleted"{format!("\"/HKOS-SENTINEL.txt\":\"{sentinel}\"")}else{format!("\"/HKOS-SENTINEL.txt\":\"{sentinel}\",\"/HKOS-NONRESIDENT.bin\":\"{:x}\"",Sha256::digest(expected))};
    let absent=if phase=="deleted"{"[\"/HKOS-NONRESIDENT.bin\"]"}else{"[]"};
    let manifest=format!("{{\"creator\":\"{creator}\",\"writer\":\"HKOS-host-experimental\",\"files\":{{{files}}},\"absent\":{absent}}}\n");
    std::fs::write(root.join(format!("{phase}.manifest.json")),manifest).unwrap();
}
#[test]#[ignore = "requires explicit disposable offline volume"]
fn nonresident_create_extend_delete_and_stale_refusal(){
    let(mut v,mut j)=fixture();
    api::run(&mut v,&mut j,Operation::CreateWithData{parent:"/",name:"HKOS-SENTINEL.txt",bytes:b"preserve sentinel\n"},&mut None).unwrap();
    create(&mut v,&mut j).unwrap();publish(&v,"created",&vec![0x51;8192]);
    assert_eq!(data(&mut v,"/HKOS-NONRESIDENT.bin").unwrap(),vec![0x51;8192]);
    let before=v.bytes.clone();
    assert!(api::run(&mut v,&mut j,Operation::Extend{path:"/HKOS-NONRESIDENT.bin",expected:b"stale",suffix:b"bad"},&mut None).is_err());
    assert_eq!(v.bytes,before);
    let prefix=vec![0x51;8192];let suffix=vec![0xa7;12288];
    api::run(&mut v,&mut j,Operation::Extend{path:"/HKOS-NONRESIDENT.bin",expected:&prefix,suffix:&suffix},&mut None).unwrap();
    let mut expected=prefix;expected.extend_from_slice(&suffix);assert_eq!(data(&mut v,"/HKOS-NONRESIDENT.bin").unwrap(),expected);publish(&v,"extended",&expected);
    api::run(&mut v,&mut j,Operation::Unlink{path:"/HKOS-NONRESIDENT.bin"},&mut None).unwrap();
    assert!(read::resolve_path(&mut v,"/HKOS-NONRESIDENT.bin").is_err());
    assert_eq!(data(&mut v,"/HKOS-SENTINEL.txt").unwrap(),b"preserve sentinel\n");publish(&v,"deleted",b"");
}
#[test]#[ignore = "requires explicit disposable offline volume; HKOS_FULL_NONRESIDENT_SWEEP=1 tests every cut"]
fn nonresident_operation_interruption_sweep(){
    let(base,log)=fixture();let mut created=base.clone();let mut created_log=log.clone();create(&mut created,&mut created_log).unwrap();
    let prefix=vec![0x51;8192];let suffix=vec![0xa7;4096];let mut cases=0;
    for op in 0..3 {
        let (initial,initial_log)=if op==0{(&base,&log)}else{(&created,&created_log)};
        let perform=|v:&mut Image,j:&mut Image,oracle:&mut Option<[u8;32]>|{
            let operation=match op{
                0=>Operation::CreateWithData{parent:"/",name:"HKOS-NONRESIDENT.bin",bytes:&prefix},
                1=>Operation::Extend{path:"/HKOS-NONRESIDENT.bin",expected:&prefix,suffix:&suffix},
                _=>Operation::Unlink{path:"/HKOS-NONRESIDENT.bin"},
            };api::run(v,j,operation,oracle)
        };
        let mut full=initial.clone();let mut full_log=initial_log.clone();full.events=0;full_log.events=0;
        perform(&mut full,&mut full_log,&mut None).unwrap();
        for journal in [false,true]{let events=if journal{full_log.events}else{full.events};
            let cuts:Vec<usize>=if std::env::var_os("HKOS_FULL_NONRESIDENT_SWEEP").is_some(){(0..events).collect()}else{let mut cuts=vec![0,events/2,events.saturating_sub(1)];cuts.sort();cuts.dedup();cuts};
            for tear in [false,true]{for cut in &cuts{
                let mut v=initial.clone();let mut j=initial_log.clone();v.events=0;j.events=0;let mut oracle=None;
                if journal{j.cut=Some(*cut);j.tear=tear;}else{v.cut=Some(*cut);v.tear=tear;}
                assert!(catch_unwind(AssertUnwindSafe(||perform(&mut v,&mut j,&mut oracle))).is_err());
                v.cut=None;j.cut=None;
                ntfs_journal::recover(&mut v,&mut j).unwrap();
                let actual:[u8;32]=Sha256::digest(&v.bytes).into();
                assert!(v.bytes==initial.bytes||oracle==Some(actual),"operation {op}, journal {journal}, tear {tear}, cut {cut}");
                let recovered=v.bytes.clone();ntfs_journal::recover(&mut v,&mut j).unwrap();assert_eq!(v.bytes,recovered);cases+=1;
            }}
        }
    }assert!(cases>=30);println!("NONRESIDENT_OFFLINE_INTERRUPTION_CASES={cases} failures=0");
}