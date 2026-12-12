// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Bounded compressed anonymous swap. Pages are keyed by address-space root and VA,
//! so one process can never name another process's swap slot. A preallocated HKFS2
//! swap file is preferred; the bounded RAM backend remains as a fallback.
use crate::sync::SpinLock;
use hkos_kernel::memory::{DiskSwapCore, SwapBlockDevice, SwapCore, SWAP_SLOT_BYTES};
use core::sync::atomic::{AtomicU64, Ordering};

static SWAP: SpinLock<Option<SwapCore>> = SpinLock::new(None);
pub static OUT: AtomicU64 = AtomicU64::new(0);
pub static IN: AtomicU64 = AtomicU64::new(0);
pub static REJECTED: AtomicU64 = AtomicU64::new(0);

struct PersistDisk { slots: u64 }
impl SwapBlockDevice for PersistDisk {
    fn slots(&self) -> u64 { self.slots }
    fn read_slot(&mut self, slot: u64, data: &mut [u8]) -> bool { crate::fs::persist::swap_read(slot, data) }
    fn write_slot(&mut self, slot: u64, data: &[u8]) -> bool { crate::fs::persist::swap_write(slot, data) }
}
static DISK: SpinLock<Option<DiskSwapCore<PersistDisk>>> = SpinLock::new(None);

pub fn init(total_pages: u64) {
    // At most 25% of RAM and 64k pages. Encoded bytes are bounded by ~129/128 per slot.
    let limit = (total_pages / 4).clamp(64, 65536) as usize;
    *SWAP.lock() = Some(SwapCore::new(limit));
}
pub fn init_disk(slots: u64) {
    if slots == 0 { return; }
    *DISK.lock() = Some(DiskSwapCore::new(PersistDisk { slots }));
}
pub fn out(owner: u64, va: u64, data: &[u8]) -> bool {
    let disk = DISK.lock().as_mut().is_some_and(|s| s.swap_out(owner, va, data));
    let ok = if disk {
        if let Some(s) = SWAP.lock().as_mut() { s.discard(owner, va); }
        true
    } else {
        let ram = SWAP.lock().as_mut().is_some_and(|s| s.swap_out(owner, va, data));
        if ram { if let Some(s) = DISK.lock().as_mut() { s.discard(owner, va); } }
        ram
    };
    if ok { OUT.fetch_add(1, Ordering::Relaxed); } else { REJECTED.fetch_add(1, Ordering::Relaxed); }
    ok
}
pub fn swap_in(owner: u64, va: u64) -> Option<alloc::vec::Vec<u8>> {
    let data = SWAP.lock().as_mut().and_then(|s| s.swap_in(owner, va))
        .or_else(|| DISK.lock().as_mut().and_then(|s| s.swap_in(owner, va)));
    if data.is_some() { IN.fetch_add(1, Ordering::Relaxed); }
    data
}
pub fn discard(owner: u64, va: u64) -> bool {
    let ram = SWAP.lock().as_mut().is_some_and(|s| s.discard(owner, va));
    let disk = DISK.lock().as_mut().is_some_and(|s| s.discard(owner, va));
    ram || disk
}
pub fn remove_owner(owner: u64) {
    if let Some(s) = SWAP.lock().as_mut() { s.remove_owner(owner); }
    if let Some(s) = DISK.lock().as_mut() { s.remove_owner(owner); }
}
pub fn clone_owner(old: u64, new: u64) -> bool {
    if let Some(s) = DISK.lock().as_mut() {
        if !s.clone_owner(old, new) { return false; }
    }
    let ram = SWAP.lock().as_mut().is_none_or(|s| s.clone_owner(old, new));
    if !ram { if let Some(s) = DISK.lock().as_mut() { s.remove_owner(new); } }
    ram
}
pub fn used() -> (usize, u64, u64, u64, u64) {
    let ram = { let s = SWAP.lock(); s.as_ref().map(|s| (s.len(), s.bytes)).unwrap_or((0, 0)) };
    let disk = DISK.lock().as_ref().map(|s| s.len()).unwrap_or(0);
    (ram.0 + disk, ram.1 + disk as u64 * SWAP_SLOT_BYTES as u64,
     OUT.load(Ordering::Relaxed), IN.load(Ordering::Relaxed), REJECTED.load(Ordering::Relaxed))
}
pub fn disk_info() -> (usize, u64) {
    DISK.lock().as_ref().map(|s| (s.len(), s.capacity())).unwrap_or((0, 0))
}

/// Exercise the real disk backend during the storage integration test.
pub fn self_test() -> bool {
    if DISK.lock().as_ref().is_none() { return false; }
    let owner = u64::MAX - 1;
    let va = 0x5a_5000;
    let data: alloc::vec::Vec<u8> = (0..4096).map(|i| (i * 31 % 251) as u8).collect();
    let ok = out(owner, va, &data) && swap_in(owner, va).is_some_and(|p| p == data);
    discard(owner, va); remove_owner(owner);
    crate::kprintln!("HKOS_SWAP_DISK_ROUNDTRIP {}", if ok { "ok" } else { "failed" });
    ok
}
