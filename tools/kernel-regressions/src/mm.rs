// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
use std::collections::BTreeMap;
use crate::sync::SpinLock;
pub const PAGE: u64 = 4096;
pub const USER_BASE: u64 = 0x8000000000;
pub const USER_END: u64 = 0x800000000000;
pub fn align_down(v:u64,a:u64)->u64 { v & !(a-1) }
pub fn align_up(v:u64,a:u64)->u64 { (v+a-1)&!(a-1) }
pub fn is_user_range(a:u64,n:u64)->bool { a>=USER_BASE && n<=USER_END-USER_BASE && a.checked_add(n).is_some_and(|e|e<=USER_END) }
pub fn phys_ptr<T>(p:u64)->*mut T { p as *mut T }
#[path="../../../kernel/src/mm/vmm.rs"] pub mod vmm;
#[path="../../../kernel/src/mm/page_cache.rs"] pub mod page_cache;
pub mod frame {
    use super::*;
    pub static PAGES: SpinLock<BTreeMap<u64,u16>> = SpinLock::new(BTreeMap::new());
    pub static FAIL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    pub fn alloc()->Option<u64> { alloc_order(0) }
    pub fn alloc_order(o:u8)->Option<u64> {
        if FAIL.load(std::sync::atomic::Ordering::Relaxed) { return None; }
        let l=std::alloc::Layout::from_size_align((PAGE<<o) as usize,PAGE as usize).ok()?;
        let p=unsafe{std::alloc::alloc_zeroed(l)} as u64;
        if p==0 {return None;} PAGES.lock().insert(p,1); Some(p)
    }
    pub fn free(p:u64) { free_order(p,0) }
    pub fn free_order(p:u64,o:u8) {
        if PAGES.lock().remove(&p).is_some() {unsafe{std::alloc::dealloc(p as *mut u8,std::alloc::Layout::from_size_align((PAGE<<o) as usize,PAGE as usize).unwrap());}}
    }
    pub fn release(p:u64) { let free={let mut g=PAGES.lock();if let Some(n)=g.get_mut(&p){*n-=1;*n==0}else{false}};if free {free_order(p,0);} }
    pub fn ref_inc(p:u64) { if let Some(n)=PAGES.lock().get_mut(&p){*n+=1;} }
    pub fn ref_count(p:u64)->u16 {PAGES.lock().get(&p).copied().unwrap_or(0)}
    pub fn split_huge_refs(_:u64)->bool {true}
    // Model 256 MiB of RAM, above the real VFS 128 MiB reserve.
    pub struct Stats {pub total:u64,pub free:u64}
    pub fn stats()->Stats {let total=65536u64; Stats{total,free:total.saturating_sub(PAGES.lock().len() as u64)}}
}
pub mod paging {
    use super::*;
    pub const U:u64=4; pub const W:u64=2; pub const P:u64=1; pub const PS:u64=128; pub const COW:u64=512; pub const NX:u64=1<<63;
    pub const ADDR:u64=0x000f_ffff_ffff_f000; pub const HUGE_2M:u64=2*1024*1024; pub const HUGE_PAGES:usize=512;
    pub static ENTRIES:SpinLock<BTreeMap<(u64,u64),u64>>=SpinLock::new(BTreeMap::new());
    #[derive(Debug)] pub enum MapError {OutOfMemory}
    pub fn nx_flag()->u64 {0}
    pub fn new_user_root()->Option<u64> {frame::alloc()}
    pub fn entry(r:u64,v:u64)->Option<u64>{ENTRIES.lock().get(&(r,align_down(v,PAGE))).copied()}
    pub fn translate(r:u64,v:u64)->Option<u64>{entry(r,v).map(|e|(e&ADDR)+(v%PAGE))}
    pub fn map(r:u64,v:u64,p:u64,f:u64)->Result<(),MapError>{set_entry(r,v,p|f|P)}
    pub fn set_entry(r:u64,v:u64,e:u64)->Result<(),MapError>{ENTRIES.lock().insert((r,v),e);Ok(())}
    pub fn unmap(r:u64,v:u64)->Option<u64>{ENTRIES.lock().remove(&(r,v))}
    pub fn free_user_tables(r:u64){ENTRIES.lock().retain(|(root,_),_|*root!=r);frame::free(r)}
    pub fn demote_2m(_:u64,_:u64)->Option<u64>{None}
    pub fn huge_2m_ready(_:u64,_:u64)->bool{false}
    pub fn promote_2m(_:u64,_:u64,_:u64,_:u64)->Option<(u64,u64)>{None}
}
pub mod pressure {pub static RECLAIMED:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);pub fn update(){}}
pub mod swap {
    pub fn out(_:u64,_:u64,_:&[u8])->bool{false}
    pub fn swap_in(_:u64,_:u64)->Option<Vec<u8>>{None}
    pub fn discard(_:u64,_:u64){} pub fn remove_owner(_:u64){}
    pub fn clone_owner(_:u64,_:u64)->bool{true}
    pub fn init_disk(_:u64){} pub fn self_test(){}
}
