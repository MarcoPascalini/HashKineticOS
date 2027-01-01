// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Physical buddy allocator core. Metadata lives in caller-supplied slices so
//! the same logic is host-testable and usable by the kernel over real frames.
//! Frames are identified by page frame number (PFN).

// The FAT reader currently materializes individual DVD archives. Allow
// blocks up to 512 MiB when available, without reserving them at boot.
pub const MAX_ORDER: u8 = 17;
const NONE: u32 = u32::MAX;
const UNTRACKED: u8 = 0xff;
const ALLOCATED: u8 = 0x80;

pub struct BuddyCore<'a> {
    /// Per-PFN state: order if a free block head, ALLOCATED|order for an
    /// allocated block head, UNTRACKED otherwise.
    state: &'a mut [u8],
    next: &'a mut [u32],
    prev: &'a mut [u32],
    heads: [u32; MAX_ORDER as usize + 1],
    free_pages: u64,
    total_pages: u64,
}

impl<'a> BuddyCore<'a> {
    /// All three slices must have the same length (number of PFNs tracked).
    pub fn new(state: &'a mut [u8], next: &'a mut [u32], prev: &'a mut [u32]) -> Option<Self> {
        if state.len() != next.len() || state.len() != prev.len() || state.len() >= NONE as usize { return None; }
        state.fill(UNTRACKED); next.fill(NONE); prev.fill(NONE);
        Some(Self { state, next, prev, heads: [NONE; MAX_ORDER as usize + 1], free_pages: 0, total_pages: 0 })
    }
    pub fn capacity(&self) -> usize { self.state.len() }
    pub fn free_pages(&self) -> u64 { self.free_pages }
    pub fn total_pages(&self) -> u64 { self.total_pages }

    fn push(&mut self, pfn: u32, order: u8) {
        let head = self.heads[order as usize];
        self.next[pfn as usize] = head; self.prev[pfn as usize] = NONE;
        if head != NONE { self.prev[head as usize] = pfn; }
        self.heads[order as usize] = pfn; self.state[pfn as usize] = order;
    }
    fn remove(&mut self, pfn: u32, order: u8) {
        let (n, p) = (self.next[pfn as usize], self.prev[pfn as usize]);
        if p != NONE { self.next[p as usize] = n; } else { self.heads[order as usize] = n; }
        if n != NONE { self.prev[n as usize] = p; }
        self.next[pfn as usize] = NONE; self.prev[pfn as usize] = NONE; self.state[pfn as usize] = UNTRACKED;
    }

    /// Donate a range of free frames. Rejects ranges overlapping tracked frames.
    pub fn add_range(&mut self, start: u64, count: u64) -> bool {
        let Some(end) = start.checked_add(count) else { return false; };
        if end > self.state.len() as u64 { return false; }
        for pfn in start..end { if self.is_tracked(pfn) { return false; } }
        let mut pfn = start;
        while pfn < end {
            let mut order = 0u8;
            while order < MAX_ORDER && pfn % (1u64 << (order + 1)) == 0 && pfn + (1u64 << (order + 1)) <= end { order += 1; }
            self.total_pages += 1u64 << order;
            // Mark as allocated, then free, so coalescing with neighbours happens.
            self.state[pfn as usize] = ALLOCATED | order;
            self.free_pages += 0;
            self.free(pfn, order);
            pfn += 1u64 << order;
        }
        true
    }
    fn is_tracked(&self, pfn: u64) -> bool {
        // A frame is tracked if it belongs to any free or allocated block.
        for order in 0..=MAX_ORDER {
            let head = pfn & !((1u64 << order) - 1);
            if head as usize >= self.state.len() { continue; }
            let s = self.state[head as usize];
            if s != UNTRACKED && (s & 0x7f) >= order { return true; }
        }
        false
    }

    pub fn alloc(&mut self, order: u8) -> Option<u64> {
        if order > MAX_ORDER { return None; }
        let mut o = order;
        while o <= MAX_ORDER && self.heads[o as usize] == NONE { o += 1; }
        if o > MAX_ORDER { return None; }
        let pfn = self.heads[o as usize];
        self.remove(pfn, o);
        while o > order {
            o -= 1;
            self.push(pfn + (1u32 << o), o);
        }
        self.state[pfn as usize] = ALLOCATED | order;
        self.free_pages -= 1u64 << order;
        Some(pfn as u64)
    }

    /// Like `alloc`, but only from free blocks lying wholly inside PFNs `[lo, hi)` (e.g. one
    /// NUMA node). Walks at most `budget` list entries per order so a miss stays cheap.
    pub fn alloc_in(&mut self, order: u8, lo: u64, hi: u64, budget: usize) -> Option<u64> {
        if order > MAX_ORDER { return None; }
        for o in order..=MAX_ORDER {
            let (mut p, mut n) = (self.heads[o as usize], 0);
            while p != NONE && n < budget {
                let (a, b) = (p as u64, p as u64 + (1u64 << o));
                // A free block may be larger than the range (e.g. a small NUMA node):
                // split it towards the first aligned sub-block lying wholly inside [lo, hi).
                let sz = 1u64 << order;
                let target = (a.max(lo) + sz - 1) & !(sz - 1);
                if target + sz <= b.min(hi) {
                    self.remove(p, o);
                    let (mut base, mut k) = (a, o);
                    while k > order {
                        k -= 1; let half = 1u64 << k;
                        if target >= base + half { self.push(base as u32, k); base += half; } else { self.push((base + half) as u32, k); }
                    }
                    self.state[base as usize] = ALLOCATED | order;
                    self.free_pages -= sz;
                    return Some(base);
                }
                p = self.next[p as usize]; n += 1;
            }
        }
        None
    }

    /// Free a block previously returned by `alloc` with the same order.
    /// Returns false (and changes nothing) for invalid or double frees.
    pub fn free(&mut self, pfn: u64, order: u8) -> bool {
        if order > MAX_ORDER || pfn as usize >= self.state.len() || pfn % (1u64 << order) != 0 { return false; }
        if self.state[pfn as usize] != ALLOCATED | order { return false; }
        self.state[pfn as usize] = UNTRACKED;
        self.free_pages += 1u64 << order;
        let mut pfn = pfn as u32; let mut order = order;
        while order < MAX_ORDER {
            let buddy = pfn ^ (1u32 << order);
            if buddy as usize >= self.state.len() || self.state[buddy as usize] != order { break; }
            self.remove(buddy, order);
            pfn = pfn.min(buddy); order += 1;
        }
        self.push(pfn, order);
        true
    }
    /// Split an allocated block into independently allocated single pages.
    /// Used when a private huge page is demoted; free-page accounting is unchanged.
    pub fn split_allocated_to_pages(&mut self, pfn: u64, order: u8) -> bool {
        if order > MAX_ORDER || pfn as usize >= self.state.len() || pfn % (1u64 << order) != 0 { return false; }
        if self.state[pfn as usize] != ALLOCATED | order { return false; }
        let count = 1u64 << order;
        if pfn + count > self.state.len() as u64 { return false; }
        for p in pfn..pfn + count { self.state[p as usize] = ALLOCATED; }
        true
    }
    /// Count of free blocks at each order (fragmentation metric).
    pub fn free_blocks(&self) -> [u32; MAX_ORDER as usize + 1] {
        let mut out = [0u32; MAX_ORDER as usize + 1];
        for (o, slot) in out.iter_mut().enumerate() {
            let mut p = self.heads[o]; while p != NONE { *slot += 1; p = self.next[p as usize]; }
        }
        out
    }
    pub fn order_for_pages(pages: u64) -> Option<u8> {
        let mut o = 0u8; while (1u64 << o) < pages { o += 1; if o > MAX_ORDER { return None; } } Some(o)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std; use std::vec;
    #[test] fn alloc_in_range() {
        let (mut s, mut n, mut p) = (vec![0u8; 4096], vec![0u32; 4096], vec![0u32; 4096]);
        let mut b = BuddyCore::new(&mut s, &mut n, &mut p).unwrap();
        assert!(b.add_range(0, 4096));
        for _ in 0..100 { let f = b.alloc_in(0, 2048, 4096, 64).unwrap(); assert!((2048..4096).contains(&f)); }
        let f = b.alloc_in(3, 1024, 2048, 64).unwrap(); assert!(f >= 1024 && f + 8 <= 2048);
        assert_eq!(b.alloc_in(0, 5000, 6000, 64), None);
        assert_eq!(b.free_pages(), 4096 - 108);
        assert!(b.free(f, 3));
    }
    #[test] fn alloc_split_and_coalesce() {
        let (mut s, mut n, mut p) = (vec![0u8; 64], vec![0u32; 64], vec![0u32; 64]);
        let mut b = BuddyCore::new(&mut s, &mut n, &mut p).unwrap();
        assert!(b.add_range(0, 64)); assert_eq!(b.free_pages(), 64);
        let a = b.alloc(0).unwrap(); let c = b.alloc(0).unwrap(); assert_ne!(a, c);
        assert_eq!(b.free_pages(), 62);
        assert!(b.free(a, 0)); assert!(!b.free(a, 0), "double free rejected");
        assert!(b.free(c, 0)); assert_eq!(b.free_pages(), 64);
        assert_eq!(b.free_blocks()[6], 1, "fully coalesced into one 64-page block");
    }
    #[test] fn unaligned_ranges_and_exhaustion() {
        let (mut s, mut n, mut p) = (vec![0u8; 100], vec![0u32; 100], vec![0u32; 100]);
        let mut b = BuddyCore::new(&mut s, &mut n, &mut p).unwrap();
        assert!(b.add_range(3, 50)); assert!(!b.add_range(10, 5), "overlap rejected");
        let mut got = std::vec::Vec::new();
        while let Some(f) = b.alloc(0) { assert!((3..53).contains(&f)); got.push(f); }
        assert_eq!(got.len(), 50); got.sort(); got.dedup(); assert_eq!(got.len(), 50);
        for f in got { assert!(b.free(f, 0)); }
        assert_eq!(b.free_pages(), 50);
        assert!(b.alloc(4).is_some());
    }
    #[test] fn wrong_order_free_rejected() {
        let (mut s, mut n, mut p) = (vec![0u8; 16], vec![0u32; 16], vec![0u32; 16]);
        let mut b = BuddyCore::new(&mut s, &mut n, &mut p).unwrap();
        b.add_range(0, 16); let a = b.alloc(2).unwrap();
        assert!(!b.free(a, 1)); assert!(!b.free(a + 1, 2)); assert!(b.free(a, 2));
    }
    #[test] fn split_allocated_block_releases_each_page_once() {
        let (mut s, mut n, mut p) = (vec![0u8; 16], vec![0u32; 16], vec![0u32; 16]);
        let mut b = BuddyCore::new(&mut s, &mut n, &mut p).unwrap(); b.add_range(0, 16);
        let a = b.alloc(2).unwrap(); let free = b.free_pages();
        assert!(b.split_allocated_to_pages(a, 2)); assert!(!b.split_allocated_to_pages(a, 2));
        assert_eq!(b.free_pages(), free);
        for i in 0..4 { assert!(b.free(a + i, 0)); assert!(!b.free(a + i, 0)); }
        assert_eq!(b.free_pages(), 16);
    }
    #[test]
    fn dvd_archive_blocks_split_and_rejoin() {
        let pages = 1usize << MAX_ORDER;
        let (mut s, mut n, mut p) = (vec![0u8; pages], vec![0u32; pages], vec![0u32; pages]);
        let mut b = BuddyCore::new(&mut s, &mut n, &mut p).unwrap();
        assert!(b.add_range(0, pages as u64));
        for bytes in [122820509u64, 215602637, 389465455] {
            let order = BuddyCore::order_for_pages(bytes.div_ceil(4096)).unwrap();
            let start = b.alloc(order).unwrap();
            assert_eq!(b.free_pages(), pages as u64 - (1u64 << order));
            assert!(b.free(start, order));
            assert_eq!(b.free_blocks()[MAX_ORDER as usize], 1);
        }
    }
    #[test] fn order_helper() { assert_eq!(BuddyCore::order_for_pages(1), Some(0)); assert_eq!(BuddyCore::order_for_pages(5), Some(3)); assert_eq!(BuddyCore::order_for_pages(5000), Some(13)); assert_eq!(BuddyCore::order_for_pages((1 << MAX_ORDER) + 1), None); }
}
