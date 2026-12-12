// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Memory management: physical frames, kernel page tables, kernel heap and
//! per-process virtual address spaces.
pub mod frame;
pub mod paging;
pub mod heap;
pub mod vmm;
pub mod kstack;
pub mod swap;
pub mod pressure;
pub mod page_cache;
pub mod dma;

use core::sync::atomic::{AtomicBool, Ordering};

pub const PAGE: u64 = 4096;
/// Higher-half direct map of physical memory.
pub const HHDM_BASE: u64 = 0xFFFF_8000_0000_0000;
/// Kernel virtual allocations (stacks with guard pages).
pub const VMALLOC_BASE: u64 = 0xFFFF_C000_0000_0000;
pub const VMALLOC_END: u64 = 0xFFFF_C080_0000_0000;
/// The kernel image is linked in the top 2 GiB (KERNEL_VIRT_OFFSET + physical); user space owns
/// PML4 slots 0..=255 from 64 KiB up, so fixed-address programs at 0x400000 can load.
pub const KERNEL_VIRT_OFFSET: u64 = 0xFFFF_FFFF_8000_0000;
pub const USER_BASE: u64 = 0x0000_0000_0001_0000;
pub const USER_END: u64 = 0x0000_7FFF_FFFF_0000;

static HHDM_ACTIVE: AtomicBool = AtomicBool::new(false);
pub fn hhdm_active() -> bool { HHDM_ACTIVE.load(Ordering::Relaxed) }
pub(crate) fn set_hhdm_active() { HHDM_ACTIVE.store(true, Ordering::SeqCst); }

/// Pointer through which physical memory can be accessed right now.
#[inline] pub fn phys_ptr<T>(phys: u64) -> *mut T {
    (if hhdm_active() { phys + HHDM_BASE } else { phys }) as *mut T
}
#[inline] pub fn phys_to_virt(phys: u64) -> u64 { phys + HHDM_BASE }
#[inline] pub fn virt_to_phys_hhdm(v: u64) -> Option<u64> { if v >= HHDM_BASE && v < VMALLOC_BASE { Some(v - HHDM_BASE) } else { None } }
#[inline] pub fn is_user_range(addr: u64, len: u64) -> bool {
    addr >= USER_BASE && len <= USER_END - USER_BASE && addr.checked_add(len).is_some_and(|e| e <= USER_END)
}
pub fn align_up(v: u64, a: u64) -> u64 { v.checked_add(a - 1).map(|x| x & !(a - 1)).unwrap_or(u64::MAX & !(a - 1)) }
pub fn align_down(v: u64, a: u64) -> u64 { v & !(a - 1) }

extern "C" {
    static __kernel_start: u8; static __text_start: u8; static __text_end: u8;
    static __rodata_start: u8; static __rodata_end: u8; static __data_start: u8; static __data_end: u8; static __kernel_end: u8;
}
pub struct KernelImage { pub start: u64, pub text: (u64, u64), pub rodata: (u64, u64), pub data: (u64, u64), pub end: u64 }
pub fn kernel_image() -> KernelImage {
    unsafe {
        let a = |s: &u8| s as *const u8 as u64;
        KernelImage { start: a(&__kernel_start), text: (a(&__text_start), a(&__text_end)), rodata: (a(&__rodata_start), a(&__rodata_end)),
            data: (a(&__data_start), a(&__data_end)), end: a(&__kernel_end) }
    }
}
