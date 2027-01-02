// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
use crate::*;
use std::sync::atomic::Ordering;
static SERIAL:std::sync::Mutex<()>=std::sync::Mutex::new(());
fn reset(){for u in [1000,1001,1002]{fs::charge(u,usize::MAX,0).unwrap();}fs::init(&[]);mm::page_cache::init(1024);}
#[test] fn created_modes_are_in_place_before_publication_and_existing_files_keep_their_modes(){
    let _s=SERIAL.lock().unwrap();reset();
    let f=fs::open_as_mode("/home/user/restricted",fs::O_CREATE|fs::O_WRITE,1000,1000,0).unwrap();
    assert_eq!(*f.node.mode.lock(),0); assert_eq!(f.write(b"secret"),Ok(6));
    assert!(matches!(fs::open_as("/home/user/restricted",0,1000,1000),Err(fs::FsError::ReadOnly)));
    assert!(matches!(fs::open_as_mode("/home/user/restricted",fs::O_CREATE,1001,1001,0o777),Err(fs::FsError::ReadOnly)));
    assert_eq!(*f.node.mode.lock(),0);
    fs::mkdir_as_mode("/home/user/private-dir",1000,1000,0o700).unwrap();
    assert_eq!(*fs::lookup("/home/user/private-dir").unwrap().mode.lock(),0o700);
    assert!(matches!(fs::list_as("/home/user/private-dir",1001,1001),Err(fs::FsError::ReadOnly)));
}
#[test] fn zero_modes_and_link_metadata_survive_a_real_hkfs2_remount(){
    let _s=SERIAL.lock().unwrap();reset();
    drivers::block::DISKS.lock().clear();
    drivers::block::DISKS.lock().push(sync::SpinLock::new(drivers::block::Disk::new(vec![0;16*1024*1024],false,false)));
    fs::persist::init(); assert!(fs::persist::mounted());
    let f=fs::open_as_mode("/home/user/reboot-private",fs::O_CREATE|fs::O_WRITE,1000,1000,0).unwrap();
    f.write(b"secret").unwrap();
    fs::mkdir_as_mode("/home/user/reboot-dir",1000,1000,0).unwrap();
    fs::symlink_as("/home/user/reboot-link","/home/user/reboot-private",1000,1000).unwrap();
    fs::link_as("/home/user/reboot-private","/home/user/reboot-hard",1000,1000).unwrap();
    fs::persist::sync().unwrap();
    fs::init(&[]); fs::persist::init();
    let original=fs::lookup("/home/user/reboot-private").unwrap();
    assert_eq!(*original.mode.lock() & 0o777,0);
    assert!(matches!(fs::open_as("/home/user/reboot-private",0,1000,1000),Err(fs::FsError::ReadOnly)));
    assert_eq!(*fs::lookup("/home/user/reboot-dir").unwrap().mode.lock() & 0o777,0);
    assert_eq!(fs::lookup("/home/user/reboot-link").unwrap().link_target().as_deref(),Some("/home/user/reboot-private"));
    assert!(std::sync::Arc::ptr_eq(&original,&fs::lookup("/home/user/reboot-hard").unwrap()));
}
#[test] fn rename_preserves_files_on_failure_and_moves_nodes_without_copying(){
    let _s=SERIAL.lock().unwrap();reset();
    fs::add_system_file("/home/user/source",b"source".to_vec(),false).unwrap();
    fs::add_system_file("/home/user/target",b"target".to_vec(),false).unwrap();
    fs::add_system_file("/home/user/readonly",b"immutable".to_vec(),true).unwrap();
    assert_eq!(fs::rename_file_as("/home/user/readonly","/home/user/target",1000,1000,false),Err(fs::FsError::ReadOnly));
    assert_eq!(fs::read_all("/home/user/target").unwrap(),b"target");
    assert_eq!(fs::rename_file_as("/home/user/source","/home/user/target",1000,1000,true),Err(fs::FsError::Exists));
    assert_eq!(fs::read_all("/home/user/source").unwrap(),b"source");
    let held=fs::lookup("/home/user/source").unwrap();
    fs::rename_file_as("/home/user/source","/home/user/target",1000,1000,false).unwrap();
    assert!(fs::lookup("/home/user/source").is_err());
    assert!(std::sync::Arc::ptr_eq(&held,&fs::lookup("/home/user/target").unwrap()));
    assert_eq!(fs::read_all("/home/user/target").unwrap(),b"source");
    fs::link_as("/home/user/target","/tmp/other-name",1000,1000).unwrap();
    fs::rename_file_as("/home/user/target","/tmp/other-name",1000,1000,false).unwrap();
    assert!(fs::lookup("/home/user/target").is_ok());
    assert_eq!(fs::nlink(&held),2);
    fs::rename_file_as("/home/user/target","/tmp/moved",1000,1000,false).unwrap();
    assert!(std::sync::Arc::ptr_eq(&held,&fs::lookup("/tmp/moved").unwrap()));
    assert_eq!(fs::nlink(&held),2);
    fs::symlink_as("/home/user/link","../user/target",1000,1000).unwrap();
    let link=fs::lookup("/home/user/link").unwrap();
    fs::rename_file_as("/home/user/link","/tmp/link",1000,1000,false).unwrap();
    assert!(std::sync::Arc::ptr_eq(&link,&fs::lookup("/tmp/link").unwrap()));
    assert_eq!(link.link_target().as_deref(),Some("../user/target"));
    assert_eq!(fs::rename_file_as("/tmp/link","/tmp/link",1000,1000,true),Err(fs::FsError::Exists));
    assert_eq!(fs::rename_file_as("/home/user/missing","/home/user/missing",1000,1000,false),Err(fs::FsError::NotFound));
}
#[test] fn package_window_refuses_writable_tool_and_unapproved_commands(){
    let _s=SERIAL.lock().unwrap();reset();
    fs::add_system_file("/bin/hk",executable(),false).unwrap();
    assert_eq!(process::spawn_package_ui("ui-browse installed - 0",Default::default()).err(),Some(-1));
    assert_eq!(process::spawn_package_ui("get hello -y",Default::default()).err(),Some(-1));
}
#[test] fn package_window_inherits_nonadmin_and_elevates_only_admin(){
    let _s=SERIAL.lock().unwrap();reset();
    fs::add_system_file("/bin/hk",executable(),true).unwrap();
    let uid=process::SESSION_UID.swap(1000,Ordering::SeqCst);
    let was_admin=process::SESSION_ADMIN.swap(false,Ordering::SeqCst);
    let p=process::spawn_package_ui("ui-browse installed - 0",process::default_handles()).unwrap();
    assert_eq!(p.uid,1000);assert_eq!(p.handles.lock().count(),3);p.space.lock().destroy();
    process::SESSION_ADMIN.store(true,Ordering::SeqCst);
    let p=process::spawn_package_ui("ui-browse installed - 0",process::default_handles()).unwrap();
    assert_eq!(p.uid,0);assert_eq!(p.handles.lock().count(),3);p.space.lock().destroy();
    process::SESSION_UID.store(uid,Ordering::SeqCst);process::SESSION_ADMIN.store(was_admin,Ordering::SeqCst);
}
#[test] fn search_rechecks_modes_directories_and_does_not_load_denied_files(){
    let _s=SERIAL.lock().unwrap();reset();
    fs::add_system_file("/home/user/private",b"secretneedle".to_vec(),false).unwrap();
    fs::chmod_as("/home/user/private",0o600,0,0).unwrap();
    assert!(fs::index_search("secretneedle",1000,1000).contains("/home/user/private"));
    fs::chmod_as("/home/user/private",0,0,0).unwrap();
    assert!(fs::index_search("secretneedle",1000,1000).is_empty());
    fs::chmod_as("/home/user/private",0o644,0,0).unwrap();
    fs::chmod_as("/home/user",0o600,0,0).unwrap();
    assert!(fs::index_search("secretneedle",1000,1000).is_empty());
    assert!(fs::index_search("secretneedle",0,0).contains("/home/user/private"));
    fs::chmod_as("/home/user",0o755,0,0).unwrap();
    fs::chmod_as("/home/user/private",0,0,0).unwrap();
    fs::add_lazy_file("/trash/foreign-secret",999,4096,0o600,1001,1001).unwrap();
    assert!(fs::index_search("secretneedle",1000,1000).is_empty());
    assert!(!fs::lookup("/trash/foreign-secret").unwrap().loaded());
}
#[test] fn failed_channel_publication_releases_both_handles(){
    let mut table=process::HandleTable::default();
    let h=process::Handle{obj:process::Object::Console,rights:1};
    for _ in 0..512 {assert_eq!(table.publish_pair(h.clone(),h.clone(),|_,_|Err(-14)),Err(-14));assert_eq!(table.count(),0);}
    for _ in 0..255 {table.insert(h.clone()).unwrap();}
    assert_eq!(table.publish_pair(h.clone(),h.clone(),|_,_|Ok(())),Err(-24));assert_eq!(table.count(),255);
    table.remove(254).unwrap();
    assert_eq!(table.publish_pair(h.clone(),h,|a,b|{assert_ne!(a,b);Ok(())}),Ok(()));assert_eq!(table.count(),256);
}
#[test] fn msync_and_unmap_keep_changes_on_load_failure_then_retry(){
    let _s=SERIAL.lock().unwrap();reset();
    fs::add_lazy_file("/home/user/lazy",999,4096,0o600,1000,1000).unwrap();
    let node=fs::lookup("/home/user/lazy").unwrap();let id=mm::page_cache::register(&node);
    let mut space=mm::vmm::AddressSpace::new().unwrap();let va=mm::USER_BASE+4096;
    space.add_file_vma(va,4096,3,id,0).unwrap();
    let p=mm::frame::alloc().unwrap();unsafe{std::ptr::write_bytes(mm::phys_ptr::<u8>(p),0x5a,4096);}
    mm::paging::map(space.root,va,p,3).unwrap();space.resident=1;
    assert_eq!(space.sync(va,4096),Err(-5));assert_eq!(space.unmap(va,4096),Err(-5));
    assert!(space.find(va).is_some());assert_eq!(space.resident,1);assert_eq!(mm::frame::ref_count(p),1);
    assert!(mm::paging::entry(space.root,va).is_some());
    space.add_vma(va+4096,4096,3).unwrap();
    mm::frame::FAIL.store(true,Ordering::Relaxed);
    assert_eq!(space.handle_fault(va+4096,true,false),Err(mm::vmm::Fault::OutOfMemory));
    mm::frame::FAIL.store(false,Ordering::Relaxed);
    assert_eq!(space.resident,1);assert_eq!(mm::frame::ref_count(p),1);
    fs::put_user_file("/home/user/lazy",vec![0;4096]);
    assert_eq!(space.sync(va,4096),Ok(1));assert_eq!(fs::read_all("/home/user/lazy").unwrap(),vec![0x5a;4096]);
    assert_eq!(space.unmap(va,4096),Ok(true));assert_eq!(mm::frame::ref_count(p),0);space.destroy();
}
#[test] fn page_cache_quota_failure_is_reported_without_changing_file(){
    let _s=SERIAL.lock().unwrap();reset();
    // Restored metadata can already consume the caller's entire quota without allocating RAM.
    fs::add_lazy_file("/home/user/full",999,fs::user_quota() as usize,0o600,1000,1000).unwrap();
    fs::add_system_file("/home/user/small",vec![0;4096],false).unwrap();
    let node=fs::lookup("/home/user/small").unwrap();let id=mm::page_cache::register(&node);
    assert_eq!(mm::page_cache::write(id,1,&[0x44;4096]),Err(fs::FsError::Quota));assert_eq!(node.size(),4096);
    assert_eq!(mm::page_cache::write(id,u64::MAX,&[0;4096]),Err(fs::FsError::Invalid));
    fs::put_user_file("/home/user/small",vec![]);
    let mut space=mm::vmm::AddressSpace::new().unwrap();let va=mm::USER_BASE;
    space.add_file_vma(va,4096,3,id,0).unwrap();
    let p=mm::frame::alloc().unwrap();mm::paging::map(space.root,va,p,3).unwrap();space.resident=1;
    assert_eq!(space.sync(va,4096),Err(-28));assert_eq!(space.unmap(va,4096),Err(-28));
    assert_eq!(space.resident,1);assert!(space.find(va).is_some());
    space.destroy();assert_eq!(mm::frame::ref_count(p),0); // explicit exit teardown cannot leak retained frames
}
#[test] fn failed_sync_keeps_unsaved_record_and_retries_actual_disk(){
    let _s=SERIAL.lock().unwrap();reset();
    // Use a real formatted HKFS2 on mock disk through the actual persistence adapter.
    drivers::block::DISKS.lock().clear();
    drivers::block::DISKS.lock().push(sync::SpinLock::new(drivers::block::Disk::new(vec![0;16*1024*1024],false,false)));
    fs::persist::init();assert!(fs::persist::mounted());
    fs::open("/home/user/sync-test",3).unwrap().write(b"save me").unwrap();
    drivers::block::DISKS.lock()[0].lock().fail_flush=true;
    assert!(fs::persist::sync().is_err());
    assert_eq!(fs::lookup("/home/user/sync-test").unwrap().backing(),None);
    drivers::block::DISKS.lock()[0].lock().fail_flush=false;
    assert!(fs::persist::sync().unwrap()>0);
    let ino=fs::lookup("/home/user/sync-test").unwrap().backing().unwrap();
    assert_eq!(fs::persist::read_backing(ino).unwrap(),b"save me");
    assert_eq!(fs::persist::sync(),Ok(0));
    let id=fs::persist::snapshot_create(0).unwrap();
    fs::open("/home/user/sync-test",5).unwrap().write(b"changed").unwrap();
    assert_eq!(fs::persist::snapshot_restore(id,1000),Err("permission denied"));
    assert_eq!(fs::read_all("/home/user/sync-test").unwrap(),b"changed");
    assert_eq!(fs::persist::snapshot_create(1000),Err("permission denied"));
    assert_eq!(fs::persist::snapshot_list(1000),Err("permission denied"));
    assert!(fs::persist::snapshot_list(0).unwrap().contains(&id.to_string()));
    assert_eq!(fs::persist::snapshot_restore(id,0),Ok(id));
    assert_eq!(fs::read_all("/home/user/sync-test").unwrap(),b"save me");
}

fn executable()->Vec<u8>{
    let mut b=vec![0;121];b[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    b[16..18].copy_from_slice(&2u16.to_le_bytes());b[18..20].copy_from_slice(&62u16.to_le_bytes());
    b[24..32].copy_from_slice(&mm::USER_BASE.to_le_bytes());b[32..40].copy_from_slice(&64u64.to_le_bytes());
    b[54..56].copy_from_slice(&56u16.to_le_bytes());b[56..58].copy_from_slice(&1u16.to_le_bytes());
    b[64..68].copy_from_slice(&1u32.to_le_bytes());b[68..72].copy_from_slice(&5u32.to_le_bytes());
    b[72..80].copy_from_slice(&120u64.to_le_bytes());b[80..88].copy_from_slice(&mm::USER_BASE.to_le_bytes());
    b[96..104].copy_from_slice(&1u64.to_le_bytes());b[104..112].copy_from_slice(&4096u64.to_le_bytes());b
}
#[test] fn failed_forks_and_execs_leave_no_child_or_address_space(){
    let _s=SERIAL.lock().unwrap();reset();
    fs::add_system_file("/tmp/executable",executable(),false).unwrap();
    let pid=process::spawn("/tmp/executable",&[],0).unwrap();let parent=process::get(pid).unwrap();
    let count=process::count();let pages=mm::frame::PAGES.lock().len();
    sched::FAIL_THREAD.store(true,Ordering::Relaxed);
    for _ in 0..64 {
        assert_eq!(process::fork(&parent,&Default::default()),Err(-12));
        assert_eq!(process::count(),count);assert_eq!(mm::frame::PAGES.lock().len(),pages);
        assert_eq!(process::spawn("/tmp/executable",&[],0),Err(-12));
        assert_eq!(process::count(),count);assert_eq!(mm::frame::PAGES.lock().len(),pages);
    }
    sched::FAIL_THREAD.store(false,Ordering::Relaxed);
    let child=process::fork(&parent,&Default::default()).unwrap();
    assert!(process::get(child).is_some());assert_eq!(process::count(),count+1);
    let p=process::get(child).unwrap();p.space.lock().destroy();
    parent.space.lock().destroy();
}

#[test] fn process_authorization_denies_other_users_but_allows_owner_and_root(){
    let _s=SERIAL.lock().unwrap();reset();
    fs::add_system_file("/tmp/executable",executable(),false).unwrap();
    let pid=process::spawn("/tmp/executable",&[],0).unwrap();let target=process::get(pid).unwrap();
    for (uid,expected) in [(1001,Err(-1)),(1000,Ok(())),(0,Ok(()))] {
        // Use the real constructor, including private pipeline state and counters.
        let old_uid=process::SESSION_UID.swap(uid,Ordering::SeqCst);
        let p=process::register(0,"caller",mm::vmm::AddressSpace::new().unwrap(),Default::default());
        process::SESSION_UID.store(old_uid,Ordering::SeqCst);
        assert_eq!(p.uid,uid);
        assert_eq!(process::authorize_control(&p,pid),expected);
        assert_eq!(process::authorize_control(&p,u64::MAX),Err(-3));
        process::discard_unstarted(&p);
    }
    assert_eq!(*target.state.lock(),process::PState::Running);target.space.lock().destroy();
}
fn used(uid:u32)->u64{let s=fs::quota_info(uid);s.split("used=").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap()}
#[test] fn owner_pays_and_permanent_delete_releases_quota(){
    let _s=SERIAL.lock().unwrap();reset();
    fs::chmod_as("/home/user",0o777,0,0).unwrap();
    let f=fs::open_as("/home/user/q",fs::O_WRITE|fs::O_CREATE,1000,1000).unwrap();f.write(&[7;4000]).unwrap();drop(f);
    assert_eq!(used(1000),4000);
    // Another user writing into the owner's file charges the owner, not the writer.
    fs::chmod_as("/home/user/q",0o666,1000,1000).unwrap();
    let g=fs::open_as("/home/user/q",fs::O_WRITE|fs::O_APPEND,1001,1001).unwrap();g.write(&[1;1000]).unwrap();drop(g);
    assert_eq!((used(1000),used(1001)),(5000,0));
    // Moving to the Recycle Bin keeps the charge; permanent deletion releases it.
    fs::remove_as("/home/user/q",1000,1000).unwrap();assert_eq!(used(1000),5000);
    fs::chmod_as("/trash",0o777,0,0).unwrap();
    fs::remove_as("/trash/q",1000,1000).unwrap();assert_eq!(used(1000),0);
}
#[test] fn login_records_belong_to_root_and_are_hidden_from_the_session_user(){
    let _s=SERIAL.lock().unwrap();reset();
    fs::mkdir_p_system("/home/user",false);
    fs::mkdir_as("/home/.hkos",0,0).unwrap();
    fs::open_as("/home/.hkos/login",fs::O_WRITE|fs::O_CREATE|fs::O_TRUNC,0,0).unwrap().write(b"hash").unwrap();
    assert_eq!(fs::lookup("/home/.hkos/login").unwrap().uid,0);assert_eq!(fs::lookup("/home/.hkos").unwrap().uid,0);
    assert!(fs::open_as("/home/.hkos/login",fs::O_WRITE|fs::O_TRUNC,1000,1000).is_err());
    assert!(fs::open_as("/home/.hkos/login",0,1000,1000).is_err());
    assert!(fs::remove_as("/home/.hkos/login",1000,1000).is_err());
    assert!(fs::remove_as("/home/.hkos",1000,1000).is_err());
    assert!(fs::open_as("/home/.hkos/evil",fs::O_WRITE|fs::O_CREATE,1000,1000).is_err());
    assert!(fs::index_search("hash",1000,1000).is_empty());
    // A file the session user creates is theirs.
    fs::open_as("/home/user/mine",fs::O_WRITE|fs::O_CREATE,1000,1000).unwrap();assert_eq!(fs::lookup("/home/user/mine").unwrap().uid,1000);
}
// M1-B1: cross-process isolation and fault injection.
#[test] fn forked_address_spaces_do_not_see_each_others_writes(){
    let _s=SERIAL.lock().unwrap();reset();
    use mm::vmm::{AddressSpace,PROT_R,PROT_W};
    let mut a=AddressSpace::new().unwrap();let at=mm::USER_BASE+0x10_0000;
    a.add_vma(at,4096,PROT_R|PROT_W).unwrap();a.map_with_data(at,4096,b"parent",PROT_R|PROT_W).unwrap();
    let mut b=a.fork().unwrap();
    assert!(b.copy_out(at,b"childX"));assert!(a.copy_out(at+6,b"!"));
    let (mut x,mut y)=([0u8;7],[0u8;7]);assert!(a.copy_in(at,&mut x));assert!(b.copy_in(at,&mut y));
    assert_eq!(&x,b"parent!");assert_eq!(&y[..6],b"childX");assert_ne!(y[6],b'!');
    let mut z=[0u8;1];assert!(!a.copy_in(at+0x10_0000,&mut z),"unmapped memory must not be readable");
    b.destroy();a.destroy();
}
#[test] fn private_files_are_isolated_between_users(){
    let _s=SERIAL.lock().unwrap();reset();
    fs::chmod_as("/home/user",0o777,0,0).unwrap();
    fs::open_as("/home/user/secret",fs::O_WRITE|fs::O_CREATE,1002,1002).unwrap().write(b"pin 1234").unwrap();
    fs::chmod_as("/home/user/secret",0o600,1002,1002).unwrap();
    assert!(fs::open_as("/home/user/secret",0,1001,1001).is_err());
    assert!(fs::open_as("/home/user/secret",fs::O_WRITE|fs::O_TRUNC,1001,1001).is_err());
    assert!(fs::chmod_as("/home/user/secret",0o666,1001,1001).is_err());
    assert!(fs::index_search("1234",1001,1001).is_empty());
    assert!(fs::open_as("/home/user/secret",0,1002,1002).is_ok());
    assert!(fs::open_as("/home/user/secret",0,0,0).is_ok());
}
#[test] fn oom_during_address_space_fork_leaks_no_frames(){
    let _s=SERIAL.lock().unwrap();reset();
    use mm::vmm::{AddressSpace,PROT_R,PROT_W};
    let mut a=AddressSpace::new().unwrap();let at=mm::USER_BASE+0x20_0000;
    a.add_vma(at,8192,PROT_R|PROT_W).unwrap();
    a.map_with_data(at,4096,b"alpha",PROT_R|PROT_W).unwrap();
    a.map_with_data(at+4096,4096,b"beta!",PROT_R|PROT_W).unwrap();
    let pages_before=mm::frame::PAGES.lock().len();
    mm::frame::FAIL.store(true,Ordering::Relaxed);
    assert!(a.fork().is_none());
    mm::frame::FAIL.store(false,Ordering::Relaxed);
    assert_eq!(mm::frame::PAGES.lock().len(),pages_before);
    let mut buf=[0u8;5];
    assert!(a.copy_in(at,&mut buf));assert_eq!(&buf,b"alpha");
    a.destroy();
}
#[test] fn readonly_and_unmapped_faults_preserve_isolation(){
    let _s=SERIAL.lock().unwrap();reset();
    use mm::vmm::{AddressSpace,Fault,PROT_R};
    let mut a=AddressSpace::new().unwrap();let at=mm::USER_BASE+0x30_0000;
    a.add_vma(at,4096,PROT_R).unwrap();
    a.map_with_data(at,4096,b"const",PROT_R).unwrap();
    assert_eq!(a.handle_fault(at,true,false),Err(Fault::Protection));
    assert_eq!(a.handle_fault(at+0x10_0000,false,false),Err(Fault::NoVma));
    let mut buf=[0u8;5];
    assert!(a.copy_in(at,&mut buf));assert_eq!(&buf,b"const");
    a.destroy();
}

#[test] fn sync_kind_replacement_and_retained_commit_retry_publish_backings(){
    let _s=SERIAL.lock().unwrap();reset();
    drivers::block::DISKS.lock().clear();
    drivers::block::DISKS.lock().push(sync::SpinLock::new(drivers::block::Disk::new(vec![0;16*1024*1024],false,false)));
    fs::persist::init();assert!(fs::persist::mounted());
    fs::open("/home/user/morph",3).unwrap().write(b"file-v1").unwrap();
    assert!(fs::persist::sync().unwrap()>0);
    // Replace file with directory + child between syncs, inject flush failure, then retry.
    fs::remove("/home/user/morph").unwrap();
    fs::mkdir("/home/user/morph").unwrap();
    fs::open("/home/user/morph/child",3).unwrap().write(b"nested-v2").unwrap();
    drivers::block::DISKS.lock()[0].lock().fail_flush=true;
    assert!(fs::persist::sync().is_err());
    assert_eq!(fs::lookup("/home/user/morph/child").unwrap().backing(),None);
    drivers::block::DISKS.lock()[0].lock().fail_flush=false;
    assert!(fs::persist::sync().unwrap()>0);
    let ino=fs::lookup("/home/user/morph/child").unwrap().backing().unwrap();
    assert_eq!(fs::persist::read_backing(ino).unwrap(),b"nested-v2");
    assert_eq!(fs::persist::sync(),Ok(0));
}
#[test] fn streamed_copy_reserves_quota_before_hkfs2_commit(){
    let _s=SERIAL.lock().unwrap();reset();
    drivers::block::DISKS.lock().clear();
    drivers::block::DISKS.lock().push(sync::SpinLock::new(drivers::block::Disk::new(vec![0;16*1024*1024],false,false)));
    fs::persist::init();assert!(fs::persist::mounted());
    let size=256*1024;
    let source=fs::open_as_mode("/home/user/copy-source",fs::O_CREATE|fs::O_WRITE,1000,1000,0o600).unwrap();
    source.write(&vec![0x5a;size]).unwrap();
    fs::persist::sync().unwrap();
    drop(source);
    fs::init(&[]);
    fs::persist::init();
    assert!(!fs::lookup("/home/user/copy-source").unwrap().loaded());
    let available=fs::quota_available(1000);
    let competing_claim=available.saturating_sub(size as u64).saturating_add(1) as usize;
    let mut attempted=false;
    fs::copy_controlled_as("/home/user/copy-source","/home/user/copy-dest",1000,1000,true,|copied,_|{
        if copied!=0 && !attempted {
            attempted=true;
            assert_eq!(fs::charge(1000,0,competing_claim),Err(fs::FsError::Quota));
        }
        true
    }).unwrap();
    assert!(attempted);
    assert!(!fs::lookup("/home/user/copy-source").unwrap().loaded());
    assert_eq!(fs::read_all("/home/user/copy-dest").unwrap(),vec![0x5a;size]);
    fs::persist::sync().unwrap();
    let previous=fs::read_all("/home/user/copy-dest").unwrap();
    let source=fs::open_as_mode("/home/user/copy-source",fs::O_WRITE,1000,1000,0o600).unwrap();
    source.seek(0);
    source.write(&vec![0xa5;size]).unwrap();
    fs::persist::sync().unwrap();
    let quota_before_cancel=fs::quota_available(1000);
    assert_eq!(fs::copy_controlled_as("/home/user/copy-source","/home/user/copy-dest",1000,1000,false,|copied,_|copied==0),Err(fs::FsError::Invalid));
    assert_eq!(fs::quota_available(1000),quota_before_cancel);
    assert_eq!(fs::read_all("/home/user/copy-dest").unwrap(),previous);
    fs::init(&[]);fs::persist::init();
    assert_eq!(fs::read_all("/home/user/copy-dest").unwrap(),previous);
    assert_eq!(fs::copy_controlled_as("/home/user/copy-source","/home/user/copy-dest",1000,1000,true,|_,_|true),Err(fs::FsError::Exists));
    assert_eq!(fs::read_all("/home/user/copy-dest").unwrap(),previous);
    fs::copy_controlled_as("/home/user/copy-source","/home/user/copy-dest",1000,1000,false,|_,_|true).unwrap();
    assert_eq!(fs::read_all("/home/user/copy-dest").unwrap(),vec![0xa5;size]);
    fs::init(&[]);fs::persist::init();
    assert_eq!(fs::read_all("/home/user/copy-dest").unwrap(),vec![0xa5;size]);
    drivers::block::DISKS.lock()[0].lock().fail_flush=true;
    assert_eq!(fs::copy_controlled_as("/home/user/copy-source","/home/user/copy-failed",1000,1000,true,|_,_|true),Err(fs::FsError::Io));
    drivers::block::DISKS.lock()[0].lock().fail_flush=false;
    fs::persist::sync().unwrap();
    assert!(fs::lookup("/home/user/copy-failed").is_err());
    fs::init(&[]);fs::persist::init();
    assert!(fs::lookup("/home/user/copy-failed").is_err());
}
#[test] fn persistent_file_copy_recovers_across_every_durable_flush_boundary(){
    let _s=SERIAL.lock().unwrap();
    let data:Vec<u8>=(0..96*1024+19).map(|i|((i*17)%251)as u8).collect();

    reset();
    drivers::block::DISKS.lock().clear();
    drivers::block::DISKS.lock().push(sync::SpinLock::new(drivers::block::Disk::new(vec![0;16*1024*1024],false,false)));
    fs::persist::init();
    fs::open_as_mode("/home/user/power-source",fs::O_CREATE|fs::O_WRITE,1000,1000,0o600).unwrap().write(&data).unwrap();
    fs::persist::sync().unwrap();
    let baseline=drivers::block::DISKS.lock()[0].lock().bytes.clone();

    let (flushes_for_copy,quota_before_copy)={
        reset();
        drivers::block::DISKS.lock().clear();
        let mut disk=drivers::block::Disk::new(baseline.clone(),false,false);
        disk.enable_durability();
        drivers::block::DISKS.lock().push(sync::SpinLock::new(disk));
        fs::persist::init();
        let quota_before_copy=fs::quota_available(1000);
        let before=drivers::block::DISKS.lock()[0].lock().flush_count;
        fs::copy_controlled_as("/home/user/power-source","/home/user/power-copy",1000,1000,true,|_,_|true).unwrap();
        let after=drivers::block::DISKS.lock()[0].lock().flush_count;
        assert_eq!(fs::read_all("/home/user/power-copy").unwrap(),data);
        (after-before,quota_before_copy)
    };
    assert!(flushes_for_copy>0);

    for fail_at in 1..=flushes_for_copy {
        for fail_after_durable in [false,true] {
            reset();
            drivers::block::DISKS.lock().clear();
            let mut disk=drivers::block::Disk::new(baseline.clone(),false,false);
            disk.enable_durability();
            drivers::block::DISKS.lock().push(sync::SpinLock::new(disk));
            fs::persist::init();
            {
                let disks=drivers::block::DISKS.lock();
                let mut disk=disks[0].lock();
                disk.flush_count=0;
                disk.fail_flush_at=Some(fail_at);
                disk.fail_flush_after_durable=fail_after_durable;
            }

            let copy_result=fs::copy_controlled_as(
                "/home/user/power-source","/home/user/power-copy",1000,1000,true,|_,_|true
            );
            assert!(matches!(copy_result,Ok(())|Err(fs::FsError::Io)),"flush {fail_at}, durable={fail_after_durable}: {copy_result:?}");
            {
                let disks=drivers::block::DISKS.lock();
                let mut disk=disks[0].lock();
                assert!(disk.flush_count>=fail_at);
                assert!(disk.did_fail_flush_at);
                disk.power_cut();
            }

            reset();
            fs::persist::init();
            assert_eq!(fs::read_all("/home/user/power-source").unwrap(),data);
            assert_eq!(fs::lookup("/home/.hkos/.copy-staging").err(),Some(fs::FsError::NotFound));
            assert_eq!(fs::lookup("/home/user/power-source").unwrap().uid,1000);
            let destination=fs::read_all("/home/user/power-copy");
            let published=match destination {
                Ok(bytes)=>{assert_eq!(bytes,data);assert_eq!(fs::lookup("/home/user/power-copy").unwrap().uid,1000);true},
                Err(fs::FsError::NotFound)=>false,
                Err(error)=>panic!("unexpected destination recovery error: {error:?}"),
            };
            if copy_result.is_ok() { assert!(published); }
            let expected_quota=quota_before_copy.saturating_sub(if published {data.len() as u64} else {0});
            assert_eq!(fs::quota_available(1000),expected_quota);
            fs::persist::sync().unwrap();
            reset();
            fs::persist::init();
            assert_eq!(fs::read_all("/home/user/power-source").unwrap(),data);
            assert_eq!(fs::quota_available(1000),expected_quota);
            match fs::read_all("/home/user/power-copy") {
                Ok(bytes)=>{assert!(published);assert_eq!(bytes,data);},
                Err(fs::FsError::NotFound)=>assert!(!published),
                Err(error)=>panic!("unexpected destination after cleanup: {error:?}"),
            }
        }
    }
}
#[test] fn persistent_file_copy_aborts_after_source_read_failure(){
    let _s=SERIAL.lock().unwrap();
    let data:Vec<u8>=(0..192*1024+7).map(|i|((i*29)%251)as u8).collect();
    reset();
    drivers::block::DISKS.lock().clear();
    drivers::block::DISKS.lock().push(sync::SpinLock::new(drivers::block::Disk::new(vec![0;16*1024*1024],false,false)));
    fs::persist::init();
    fs::open_as_mode("/home/user/read-failure-source",fs::O_CREATE|fs::O_WRITE,1000,1000,0o600).unwrap().write(&data).unwrap();
    fs::persist::sync().unwrap();
    let baseline=drivers::block::DISKS.lock()[0].lock().bytes.clone();

    reset();
    drivers::block::DISKS.lock().clear();
    drivers::block::DISKS.lock().push(sync::SpinLock::new(drivers::block::Disk::new(baseline,false,false)));
    fs::persist::init();
    assert!(!fs::lookup("/home/user/read-failure-source").unwrap().loaded());
    let quota_before=fs::quota_available(1000);
    let mut failed_after_partial_stage=false;
    let result=fs::copy_controlled_as(
        "/home/user/read-failure-source","/home/user/read-failure-copy",1000,1000,true,
        |copied,_| {
            if copied != 0 && !failed_after_partial_stage {
                failed_after_partial_stage=true;
                drivers::block::DISKS.lock()[0].lock().fail_read=true;
            }
            true
        },
    );
    assert_eq!(result,Err(fs::FsError::Io));
    assert!(failed_after_partial_stage);
    drivers::block::DISKS.lock()[0].lock().fail_read=false;
    assert_eq!(fs::quota_available(1000),quota_before);

    reset();
    fs::persist::init();
    assert_eq!(fs::read_all("/home/user/read-failure-source").unwrap(),data);
    assert_eq!(fs::lookup("/home/user/read-failure-copy").err(),Some(fs::FsError::NotFound));
    assert_eq!(fs::lookup("/home/.hkos/.copy-staging").err(),Some(fs::FsError::NotFound));
    assert_eq!(fs::quota_available(1000),quota_before);
}
#[test] fn persistent_file_copy_recovers_after_partial_device_write_failure(){
    let _s=SERIAL.lock().unwrap();
    let data:Vec<u8>=(0..192*1024+7).map(|i|((i*29)%251)as u8).collect();
    reset();
    drivers::block::DISKS.lock().clear();
    drivers::block::DISKS.lock().push(sync::SpinLock::new(drivers::block::Disk::new(vec![0;16*1024*1024],false,false)));
    fs::persist::init();
    fs::open_as_mode("/home/user/write-failure-source",fs::O_CREATE|fs::O_WRITE,1000,1000,0o600).unwrap().write(&data).unwrap();
    fs::persist::sync().unwrap();
    let baseline=drivers::block::DISKS.lock()[0].lock().bytes.clone();

    reset();
    drivers::block::DISKS.lock().clear();
    let mut disk=drivers::block::Disk::new(baseline,false,false);
    disk.enable_durability();
    drivers::block::DISKS.lock().push(sync::SpinLock::new(disk));
    fs::persist::init();
    assert!(!fs::lookup("/home/user/write-failure-source").unwrap().loaded());
    let quota_before=fs::quota_available(1000);
    let mut injected=false;
    let result=fs::copy_controlled_as(
        "/home/user/write-failure-source","/home/user/write-failure-copy",1000,1000,true,
        |copied,_| {
            if copied != 0 && !injected {
                injected=true;
                let disks=drivers::block::DISKS.lock();
                let mut disk=disks[0].lock();
                disk.fail_write_at=Some(disk.write_count.saturating_add(2));
            }
            true
        },
    );
    assert_eq!(result,Err(fs::FsError::Io));
    assert!(injected);
    assert!(drivers::block::DISKS.lock()[0].lock().did_fail_write_at);
    assert_eq!(fs::quota_available(1000),quota_before);

    {
        let disks=drivers::block::DISKS.lock();
        let mut disk=disks[0].lock();
        disk.power_cut();
        disk.fail_write_at=None;
    }
    reset();
    fs::persist::init();
    assert_eq!(fs::read_all("/home/user/write-failure-source").unwrap(),data);
    assert_eq!(fs::lookup("/home/user/write-failure-copy").err(),Some(fs::FsError::NotFound));
    assert_eq!(fs::lookup("/home/.hkos/.copy-staging").err(),Some(fs::FsError::NotFound));
    assert_eq!(fs::quota_available(1000),quota_before);
    fs::persist::sync().unwrap();
    reset();
    fs::persist::init();
    assert_eq!(fs::read_all("/home/user/write-failure-source").unwrap(),data);
    assert_eq!(fs::lookup("/home/user/write-failure-copy").err(),Some(fs::FsError::NotFound));
    assert_eq!(fs::quota_available(1000),quota_before);
}
#[test] fn persistent_file_copy_rolls_back_when_hkfs2_is_full(){
    let _s=SERIAL.lock().unwrap();
    const COPY_SIZE:usize=512*1024;
    const FILL_SIZE:usize=128*1024;
    const COPY_BLOCKS:u64=(COPY_SIZE as u64+4095)/4096;
    reset();
    drivers::block::DISKS.lock().clear();
    drivers::block::DISKS.lock().push(sync::SpinLock::new(drivers::block::Disk::new(vec![0;8*1024*1024],false,false)));
    fs::persist::init();
    fs::open_as_mode("/home/user/full-source",fs::O_CREATE|fs::O_WRITE,1000,1000,0o600)
        .unwrap().write(&vec![0x5a;COPY_SIZE]).unwrap();
    fs::persist::sync().unwrap();
    reset();
    fs::persist::init();
    assert!(!fs::lookup("/home/user/full-source").unwrap().loaded());

    let fill=vec![0x37;FILL_SIZE];
    let mut filled=0usize;
    loop {
        let (used,total)=fs::persist::usage().unwrap();
        if total.saturating_sub(used)<=96 { break; }
        assert!(filled<128,"test volume did not approach capacity");
        let path=alloc::format!("/home/user/full-fill-{filled}");
        fs::open_as_mode(&path,fs::O_CREATE|fs::O_WRITE,1000,1000,0o600)
            .unwrap().write(&fill).unwrap();
        fs::persist::sync().unwrap();
        filled+=1;
    }
    assert!(filled>0);
    reset();
    fs::persist::init();
    assert!(!fs::lookup("/home/user/full-source").unwrap().loaded());
    let (used,total)=fs::persist::usage().unwrap();
    assert!(total.saturating_sub(used)<COPY_BLOCKS);
    let quota_before=fs::quota_available(1000);
    assert_eq!(
        fs::copy_controlled_as(
            "/home/user/full-source","/home/user/full-copy",1000,1000,true,|_,_|true
        ),
        Err(fs::FsError::Quota)
    );
    assert_eq!(fs::quota_available(1000),quota_before);
    assert_eq!(fs::lookup("/home/user/full-copy").err(),Some(fs::FsError::NotFound));
    assert_eq!(fs::lookup("/home/.hkos/.copy-staging").err(),Some(fs::FsError::NotFound));

    reset();
    fs::persist::init();
    assert_eq!(fs::read_all("/home/user/full-source").unwrap(),vec![0x5a;COPY_SIZE]);
    assert_eq!(fs::lookup("/home/user/full-copy").err(),Some(fs::FsError::NotFound));
    assert_eq!(fs::lookup("/home/.hkos/.copy-staging").err(),Some(fs::FsError::NotFound));
    assert_eq!(fs::quota_available(1000),quota_before);
}
#[test] fn persistent_directory_copy_streams_lazy_files_and_cleans_cancelled_stage(){
    let _s=SERIAL.lock().unwrap();reset();
    drivers::block::DISKS.lock().clear();
    drivers::block::DISKS.lock().push(sync::SpinLock::new(drivers::block::Disk::new(vec![0;32*1024*1024],false,false)));
    fs::persist::init();assert!(fs::persist::mounted());
    fs::mkdir_as("/home/user/tree-source",1000,1000).unwrap();
    fs::mkdir_as("/home/user/tree-source/nested",1000,1000).unwrap();
    let size=5*1024*1024+37;
    let data:Vec<u8>=(0..size).map(|i|((i*13)%251)as u8).collect();
    fs::open_as_mode("/home/user/tree-source/nested/data.bin",fs::O_CREATE|fs::O_WRITE,1000,1000,0o640).unwrap().write(&data).unwrap();
    fs::open_as_mode("/home/user/tree-source/empty",fs::O_CREATE|fs::O_WRITE,1000,1000,0o600).unwrap();
    fs::persist::sync().unwrap();
    fs::init(&[]);fs::persist::init();
    assert!(!fs::lookup("/home/user/tree-source/nested/data.bin").unwrap().loaded());

    let quota_before=fs::quota_available(1000);
    assert_eq!(fs::copy_tree_as("/home/user/tree-source","/home/user/tree-cancelled",1000,1000,|copied,_|copied==0),Err(fs::FsError::Invalid));
    assert_eq!(fs::quota_available(1000),quota_before);
    assert!(fs::lookup("/home/user/tree-cancelled").is_err());

    let mut injected=false;
    assert_eq!(fs::copy_tree_as("/home/user/tree-source","/home/user/tree-failed",1000,1000,|copied,_|{
        if copied!=0 && !injected {
            injected=true;
            drivers::block::DISKS.lock()[0].lock().fail_flush=true;
        }
        true
    }),Err(fs::FsError::Io));
    assert!(injected);
    drivers::block::DISKS.lock()[0].lock().fail_flush=false;
    fs::init(&[]);fs::persist::init();
    assert!(fs::lookup("/home/user/tree-failed").is_err());

    let mut completed_reports=0;
    assert_eq!(fs::copy_tree_as("/home/user/tree-source","/home/user/tree-publish-failed",1000,1000,|copied,_|{
        if copied==size {
            completed_reports+=1;
            if completed_reports==2 { drivers::block::DISKS.lock()[0].lock().fail_flush=true; }
        }
        true
    }),Err(fs::FsError::Io));
    assert_eq!(completed_reports,2);
    drivers::block::DISKS.lock()[0].lock().fail_flush=false;
    fs::init(&[]);fs::persist::init();
    assert!(fs::lookup("/home/user/tree-publish-failed").is_err());

    let quota_before_copy=fs::quota_available(1000);
    let mut observed=0;
    fs::copy_tree_as("/home/user/tree-source","/home/user/tree-copy",1000,1000,|copied,total|{
        assert_eq!(total,size);
        observed=observed.max(copied);
        true
    }).unwrap();
    assert_eq!(observed,size);
    assert_eq!(fs::quota_available(1000),quota_before_copy-size as u64);
    assert!(!fs::lookup("/home/user/tree-source/nested/data.bin").unwrap().loaded());
    assert!(!fs::lookup("/home/user/tree-copy/nested/data.bin").unwrap().loaded());
    assert_eq!(*fs::lookup("/home/user/tree-copy/nested/data.bin").unwrap().mode.lock()&0o777,0o640);
    assert_eq!(fs::read_all("/home/user/tree-copy/nested/data.bin").unwrap(),data);
    assert_eq!(fs::lookup("/home/user/tree-copy/empty").unwrap().size(),0);

    fs::init(&[]);fs::persist::init();
    assert_eq!(fs::read_all("/home/user/tree-copy/nested/data.bin").unwrap(),data);
    assert!(fs::lookup("/home/user/tree-cancelled").is_err());
}
#[test] fn foreign_fat32_default_readonly_quarantine_and_bounded_volume_usage(){
    let _s=SERIAL.lock().unwrap();reset();
    // Build a clean 36 MiB FAT32 volume (>65525 clusters at 1 sector/cluster) on mock disk 0.
    let total_sectors: usize = 70_000;
    let fat_sectors: usize = 550;
    let reserved: usize = 32;
    let mut img = vec![0u8; total_sectors * 512];
    let b = &mut img[..512];
    b[0..3].copy_from_slice(&[0xeb, 0x58, 0x90]);
    b[11..13].copy_from_slice(&512u16.to_le_bytes());
    b[13] = 1;
    b[14..16].copy_from_slice(&(reserved as u16).to_le_bytes());
    b[16] = 2;
    b[32..36].copy_from_slice(&(total_sectors as u32).to_le_bytes());
    b[36..40].copy_from_slice(&(fat_sectors as u32).to_le_bytes());
    b[44..48].copy_from_slice(&2u32.to_le_bytes());
    b[82..90].copy_from_slice(b"FAT32   ");
    b[510] = 0x55; b[511] = 0xaa;
    for f in 0..2 {
        let o = (reserved + f * fat_sectors) * 512;
        img[o..o + 12].copy_from_slice(&[
            0xf8, 0xff, 0xff, 0x0f,
            0xff, 0xff, 0xff, 0x0f, // clean + no hardware error bits set
            0xff, 0xff, 0xff, 0x0f, // root dir cluster 2 EOC
        ]);
    }
    drivers::block::DISKS.lock().clear();
    fs::foreign::VOLUMES.lock().clear();
    fs::foreign::FOREIGN_FAT32_WRITE_OPT_IN.store(false, Ordering::SeqCst);
    drivers::block::DISKS.lock().push(sync::SpinLock::new(drivers::block::Disk::new(img,false,false)));
    fs::foreign::refresh();
    let v = fs::foreign::VOLUMES.lock().iter().find(|v| v.disk == 0).cloned().unwrap();
    assert_eq!(v.fs, "FAT32");
    assert!(!v.writable, "foreign FAT32 must default to read-only (AUD-005)");
    let base = v.path.clone().unwrap();
    let (total, used, free) = fs::foreign::volume_usage(&base).unwrap();
    assert!(total > 30 * 1024 * 1024 && used <= total && used + free == total);
    assert!(fs::foreign::volume_usage("/mnt/nonexistent").is_none());
    // Enable opt-in write gate, remount, write a file, verify free space drops, then inject flush failure -> quarantine.
    fs::foreign::VOLUMES.lock().clear();
    fs::foreign::FOREIGN_FAT32_WRITE_OPT_IN.store(true, Ordering::SeqCst);
    fs::foreign::refresh();
    let v_rw = fs::foreign::VOLUMES.lock().iter().find(|v| v.disk == 0).cloned().unwrap();
    assert!(v_rw.writable);
    let file_path = format!("{}/HELLO.TXT", base);
    fs::foreign::fat32_create(&file_path, &[0x42; 1024]).unwrap().unwrap();
    assert_eq!(
        fs::rename_file_as(&file_path, &format!("{}/sub/HELLO.TXT", base), 0, 0, false),
        Err(fs::FsError::ReadOnly),
        "unsupported cross-parent foreign renames must not become RAM-only moves"
    );
    let folder_path = format!("{}/Explorer New Folder", base);
    fs::foreign::fat32_mkdir(&folder_path).unwrap().unwrap();
    assert!(fs::foreign::directory_entries(&base)
        .unwrap()
        .unwrap()
        .iter()
        .any(|(name, is_dir, _)| name == "Explorer New Folder" && *is_dir));
    let (_, used_after, free_after) = fs::foreign::volume_usage(&base).unwrap();
    assert!(used_after > used && free_after < free);
    drivers::block::DISKS.lock()[0].lock().fail_flush = true;
    let err = fs::foreign::fat32_write(&file_path, b"fail").unwrap();
    assert!(err.is_err());
    assert!(fs::foreign::is_quarantined(&base));
    let v_q = fs::foreign::VOLUMES.lock().iter().find(|v| v.disk == 0).cloned().unwrap();
    assert!(!v_q.writable);
    assert_eq!(fs::foreign::access_label(&v_q), "Quarantined (read-only; repair required)");
    // Subsequent mutation must stay refused even after disk flush recovers.
    drivers::block::DISKS.lock()[0].lock().fail_flush = false;
    assert_eq!(fs::foreign::fat32_write(&file_path, b"blocked"), Some(Err(fs::FsError::ReadOnly)));
    fs::foreign::FOREIGN_FAT32_WRITE_OPT_IN.store(false, Ordering::SeqCst);
}

#[test]
fn extended_hkfs2_inspection_generation_and_space_reach_explorer_drives() {
    let _s = SERIAL.lock().unwrap();
    reset();

    const SECTORS: u64 = 32_768;
    const PARTITION_START: u64 = 2048;
    const PARTITION_END: u64 = SECTORS - 34;
    const GENERATION: u64 = 42;
    let blocks = (PARTITION_END - PARTITION_START + 1) / 8;
    let pool = [0x31; 16];
    let member = [0x72; 16];
    let header = hkos_kernel::hkfs2::extended::Header {
        pool,
        member,
        blocks,
        generation: GENERATION,
        root: 2,
        ownership_root: 0,
        features: hkos_kernel::hkfs2::extended::Features::default(),
    };
    let root = hkos_kernel::hkfs2::extended::ExtentPage {
        pool: member,
        generation: GENERATION,
        ranges: vec![hkos_kernel::hkfs2::extended::Extent {
            pool: member,
            first: 3,
            count: blocks - 3,
        }],
    }
    .encode(blocks)
    .unwrap();
    let mut image = vec![0u8; SECTORS as usize * 512];
    for (lba, bytes) in hkos_kernel::storage::build_gpt(SECTORS, [0x19; 16]) {
        let start = lba as usize * 512;
        image[start..start + bytes.len()].copy_from_slice(&bytes);
    }
    for (block, bytes) in [(0, header.encode().unwrap()), (1, header.encode().unwrap()), (2, root)] {
        let start = PARTITION_START as usize * 512 + block * hkos_kernel::hkfs2::BS;
        image[start..start + hkos_kernel::hkfs2::BS].copy_from_slice(&bytes);
    }

    drivers::block::DISKS.lock().clear();
    fs::foreign::VOLUMES.lock().clear();
    drivers::block::DISKS.lock().push(sync::SpinLock::new(
        drivers::block::Disk::new(image.clone(), false, false),
    ));
    fs::foreign::refresh();

    let drive = fs::foreign::drives()
        .into_iter()
        .find(|drive| drive.vol.disk == 0)
        .unwrap();
    assert!(drive.vol.path.is_none(), "extended HKFS2 inspection must not mount");
    assert!(!drive.vol.writable, "extended HKFS2 stays read-only");
    assert!(drive.vol.fs.contains(&format!("g{GENERATION}")));
    assert!(drive.vol.fs.contains("verified"));
    let letter = drive.letter.unwrap();
    let (total, used, free) =
        fs::foreign::volume_usage(&format!("/drives/{letter}")).unwrap();
    assert_eq!(total, blocks * hkos_kernel::hkfs2::BS as u64);
    assert_eq!(used + free, total);
    assert_eq!(free, (blocks - 3) * hkos_kernel::hkfs2::BS as u64);
    assert_eq!(drivers::block::DISKS.lock()[0].lock().write_count, 0);

    let newer_header = PARTITION_START as usize * 512 + hkos_kernel::hkfs2::BS;
    image[newer_header + 100] ^= 1;
    fs::foreign::VOLUMES.lock().clear();
    drivers::block::DISKS.lock().clear();
    drivers::block::DISKS.lock().push(sync::SpinLock::new(
        drivers::block::Disk::new(image, false, false),
    ));
    fs::foreign::refresh();

    let degraded = fs::foreign::drives()
        .into_iter()
        .find(|drive| drive.vol.disk == 0)
        .unwrap();
    assert!(degraded.vol.path.is_none());
    assert!(!degraded.vol.writable);
    assert!(degraded.vol.fs.contains(&format!("g{GENERATION}")));
    assert!(degraded.vol.fs.contains("degraded"));
    let (total, used, free) =
        fs::foreign::volume_usage(&format!("/drives/{}", degraded.letter.unwrap())).unwrap();
    assert_eq!(used + free, total);
    assert_eq!(free, (blocks - 3) * hkos_kernel::hkfs2::BS as u64);
    assert_eq!(drivers::block::DISKS.lock()[0].lock().write_count, 0);
}

#[test]
fn persistent_hkfs2_copy_streams_foreign_long_name_and_rolls_back_read_failure() {
    let _s = SERIAL.lock().unwrap();
    reset();
    drivers::block::DISKS.lock().clear();
    drivers::block::DISKS.lock().push(sync::SpinLock::new(
        drivers::block::Disk::new(vec![0; 16 * 1024 * 1024], false, false),
    ));
    fs::persist::init();
    assert!(fs::persist::mounted());

    const FAT_SECTORS: usize = 70_000;
    const FAT_SECTORS_PER_COPY: usize = 550;
    const FAT_RESERVED: usize = 32;
    let mut fat_image = vec![0u8; FAT_SECTORS * 512];
    let boot = &mut fat_image[..512];
    boot[0..3].copy_from_slice(&[0xeb, 0x58, 0x90]);
    boot[11..13].copy_from_slice(&512u16.to_le_bytes());
    boot[13] = 1;
    boot[14..16].copy_from_slice(&(FAT_RESERVED as u16).to_le_bytes());
    boot[16] = 2;
    boot[32..36].copy_from_slice(&(FAT_SECTORS as u32).to_le_bytes());
    boot[36..40].copy_from_slice(&(FAT_SECTORS_PER_COPY as u32).to_le_bytes());
    boot[44..48].copy_from_slice(&2u32.to_le_bytes());
    boot[82..90].copy_from_slice(b"FAT32   ");
    boot[510] = 0x55;
    boot[511] = 0xaa;
    for copy in 0..2 {
        let start = (FAT_RESERVED + copy * FAT_SECTORS_PER_COPY) * 512;
        fat_image[start..start + 12].copy_from_slice(&[
            0xf8, 0xff, 0xff, 0x0f,
            0xff, 0xff, 0xff, 0x0f,
            0xff, 0xff, 0xff, 0x0f,
        ]);
    }
    drivers::block::DISKS.lock().push(sync::SpinLock::new(
        drivers::block::Disk::new(fat_image, false, false),
    ));
    fs::foreign::FOREIGN_FAT32_WRITE_OPT_IN.store(true, Ordering::SeqCst);
    fs::foreign::refresh();
    let fat = fs::foreign::VOLUMES
        .lock()
        .iter()
        .find(|volume| volume.disk == 1)
        .cloned()
        .unwrap();
    let fat_root = fat.path.unwrap();
    assert!(fat.writable);

    let file_name = "Transfer Source Long Name.bin";
    let source_path = format!("{fat_root}/{file_name}");
    let data: Vec<u8> = (0..192 * 1024 + 7).map(|i| ((i * 29) % 251) as u8).collect();
    assert_eq!(
        fs::foreign::fat32_create(&source_path, &data),
        Some(Ok(())),
    );

    fs::init(&[]);
    fs::persist::init();
    fs::foreign::VOLUMES.lock().clear();
    fs::foreign::FOREIGN_FAT32_WRITE_OPT_IN.store(false, Ordering::SeqCst);
    fs::foreign::refresh();
    let fat = fs::foreign::VOLUMES
        .lock()
        .iter()
        .find(|volume| volume.disk == 1)
        .cloned()
        .unwrap();
    assert!(!fat.writable, "secondary FAT source should be read-only");
    assert!(fs::lookup(&source_path).is_ok(), "long-name source must be imported");

    let quota_before = fs::quota_available(1000);
    let mut injected = false;
    let failed = fs::copy_controlled_as(
        &source_path,
        "/home/user/foreign-copy-failed",
        1000,
        1000,
        true,
        |copied, _| {
            if copied != 0 && !injected {
                injected = true;
                drivers::block::DISKS.lock()[1].lock().fail_read = true;
            }
            true
        },
    );
    assert_eq!(failed, Err(fs::FsError::Io));
    assert!(injected);
    drivers::block::DISKS.lock()[1].lock().fail_read = false;
    assert_eq!(fs::quota_available(1000), quota_before);
    assert_eq!(
        fs::lookup("/home/user/foreign-copy-failed").err(),
        Some(fs::FsError::NotFound),
    );

    let fat_writes_before_copy = drivers::block::DISKS.lock()[1].lock().write_count;
    fs::copy_controlled_as(
        &source_path,
        "/home/user/foreign-copy",
        1000,
        1000,
        true,
        |_, _| true,
    )
    .unwrap();
    assert_eq!(fs::read_all("/home/user/foreign-copy").unwrap(), data);
    assert_eq!(
        drivers::block::DISKS.lock()[1].lock().write_count,
        fat_writes_before_copy,
        "copying from FAT must not write to the source volume",
    );
    fs::persist::sync().unwrap();
    fs::init(&[]);
    fs::persist::init();
    assert_eq!(fs::read_all("/home/user/foreign-copy").unwrap(), data);
}
