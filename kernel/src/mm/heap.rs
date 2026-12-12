// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kernel heap: power-of-two slab classes carved from single frames, and
//! direct buddy blocks for larger allocations. All memory is reached through
//! the higher-half direct map.
use super::{frame, phys_to_virt, virt_to_phys_hhdm, PAGE};
use crate::sync::SpinLock;
use core::alloc::{GlobalAlloc, Layout};
use core::sync::atomic::{AtomicU64, Ordering};
use hkos_kernel::buddy::BuddyCore;

const CLASSES: [usize; 8] = [16, 32, 64, 128, 256, 512, 1024, 2048];
struct Class { free: u64 } // intrusive free list of virtual addresses
pub struct Heap { classes: [SpinLock<Class>; 8] }
pub static LIVE: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];

#[global_allocator]
pub static HEAP: Heap = Heap { classes: [const { SpinLock::new(Class { free: 0 }) }; 8] };

fn class_of(l: &Layout) -> Option<usize> {
    let need = l.size().max(l.align());
    CLASSES.iter().position(|&c| c >= need)
}

unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        match class_of(&l) {
            Some(c) => {
                let mut cl = self.classes[c].lock();
                if cl.free == 0 {
                    let Some(page) = frame::alloc() else { return core::ptr::null_mut(); };
                    let base = phys_to_virt(page); let size = CLASSES[c] as u64;
                    let mut off = 0; while off + size <= PAGE { let o = base + off; *(o as *mut u64) = cl.free; cl.free = o; off += size; }
                }
                let o = cl.free; cl.free = *(o as *const u64);
                LIVE[c].fetch_add(1, Ordering::Relaxed);
                o as *mut u8
            }
            None => {
                let pages = (l.size() as u64).div_ceil(PAGE);
                let Some(order) = BuddyCore::order_for_pages(pages) else { return core::ptr::null_mut(); };
                match frame::alloc_order(order) { Some(p) => { LIVE[8].fetch_add(1, Ordering::Relaxed); phys_to_virt(p) as *mut u8 } None => core::ptr::null_mut() }
            }
        }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        match class_of(&l) {
            Some(c) => {
                let mut cl = self.classes[c].lock();
                *(p as *mut u64) = cl.free; cl.free = p as u64;
                LIVE[c].fetch_sub(1, Ordering::Relaxed);
            }
            None => {
                let pages = (l.size() as u64).div_ceil(PAGE);
                if let (Some(order), Some(phys)) = (BuddyCore::order_for_pages(pages), virt_to_phys_hhdm(p as u64)) {
                    frame::free_order(phys, order); LIVE[8].fetch_sub(1, Ordering::Relaxed);
                }
            }
        }
    }
}

pub fn live_objects() -> u64 { LIVE.iter().map(|a| a.load(Ordering::Relaxed)).sum() }
