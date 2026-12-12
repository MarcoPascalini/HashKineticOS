// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kernel stacks in the vmalloc region with an unmapped guard page below
//! each, so overflow raises a page fault (and a double fault on IST) instead
//! of silently corrupting memory. Freed stacks are pooled for reuse.
use super::{frame, paging, PAGE, VMALLOC_BASE, VMALLOC_END};
use crate::sync::SpinLock;
use alloc::vec::Vec;

pub const STACK_PAGES: u64 = 32; // 128 KiB: release builds inline HKFS2 block buffers (4 KiB each) and overflowed 64 KiB during mount walk
struct Pool { next_va: u64, free: Vec<u64> }
static POOL: SpinLock<Pool> = SpinLock::new(Pool { next_va: VMALLOC_BASE, free: Vec::new() });

pub struct KernelStack { pub bottom: u64 }
impl KernelStack {
    pub fn top(&self) -> u64 { self.bottom + STACK_PAGES * PAGE }
}

pub fn alloc() -> Option<KernelStack> {
    let mut pool = POOL.lock();
    if let Some(b) = pool.free.pop() { return Some(KernelStack { bottom: b }); }
    let slot = STACK_PAGES * PAGE + PAGE;
    if pool.next_va + slot > VMALLOC_END { return None; }
    let bottom = pool.next_va + PAGE; // first page of the slot is the guard
    pool.next_va += slot;
    drop(pool);
    for i in 0..STACK_PAGES {
        let f = frame::alloc()?;
        paging::map_kernel_page(bottom + i * PAGE, f).ok()?;
    }
    Some(KernelStack { bottom })
}
pub fn free(s: KernelStack) { POOL.lock().free.push(s.bottom); }
pub fn is_guard(addr: u64) -> bool {
    if !(VMALLOC_BASE..VMALLOC_END).contains(&addr) { return false; }
    (addr - VMALLOC_BASE) % (STACK_PAGES * PAGE + PAGE) < PAGE
}
