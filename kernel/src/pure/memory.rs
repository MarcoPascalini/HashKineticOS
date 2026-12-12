// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Host-testable page cache, bounded compressed swap and OOM policy.
use alloc::{collections::BTreeMap, vec::Vec};

pub const PAGE_SIZE: usize = 4096;

#[derive(Clone)]
struct CachedPage { data: Vec<u8>, dirty: bool, used: u64 }
/// A bounded, LRU page cache. File identity is an opaque u64 supplied by the caller.
pub struct PageCache {
    pages: BTreeMap<(u64, u64), CachedPage>, limit: usize, clock: u64,
    pub hits: u64, pub misses: u64, pub readahead: u64, pub evictions: u64, pub writebacks: u64,
}
impl PageCache {
    pub fn new(limit: usize) -> Self { Self { pages: BTreeMap::new(), limit: limit.max(1), clock: 0, hits: 0, misses: 0, readahead: 0, evictions: 0, writebacks: 0 } }
    pub fn len(&self) -> usize { self.pages.len() }
    pub fn dirty(&self) -> usize { self.pages.values().filter(|p| p.dirty).count() }
    fn evict(&mut self) -> bool {
        // Clean pages are preferred; dirty pages must be written back before eviction.
        let victim = self.pages.iter().filter(|(_, p)| !p.dirty).min_by_key(|(_, p)| p.used).map(|(k, _)| *k);
        if let Some(k) = victim { self.pages.remove(&k); self.evictions += 1; true } else { false }
    }
    /// Fetch a page. On a miss, `read(page_index)` supplies zero-padded page data.
    /// Sequential misses prefetch up to eight following pages through the same callback.
    pub fn get(&mut self, file: u64, page: u64, read: &mut dyn FnMut(u64) -> Option<Vec<u8>>) -> Option<&[u8]> {
        self.clock += 1;
        if self.pages.contains_key(&(file, page)) {
            self.hits += 1; let clock = self.clock;
            let p = self.pages.get_mut(&(file, page)).unwrap(); p.used = clock;
            return Some(&p.data);
        }
        self.misses += 1;
        let data = read(page)?;
        if data.len() != PAGE_SIZE { return None; }
        while self.pages.len() >= self.limit { if !self.evict() { return None; } }
        self.pages.insert((file, page), CachedPage { data, dirty: false, used: self.clock });
        // Readahead is bounded by both the cache and the eight-page window.
        for next in page + 1..page + 9 {
            if self.pages.contains_key(&(file, next)) { continue; }
            let Some(data) = read(next) else { break; };
            if data.len() != PAGE_SIZE || data.iter().all(|&b| b == 0) { continue; }
            // Prefetch only spare capacity; never evict the demand-fetched page.
            if self.pages.len() >= self.limit { break; }
            self.pages.insert((file, next), CachedPage { data, dirty: false, used: self.clock });
            self.readahead += 1;
        }
        Some(&self.pages.get(&(file, page))?.data)
    }
    pub fn mark_dirty(&mut self, file: u64, page: u64, data: &[u8]) -> bool {
        if data.len() != PAGE_SIZE { return false; }
        self.clock += 1;
        if let Some(p) = self.pages.get_mut(&(file, page)) { p.data.copy_from_slice(data); p.dirty = true; p.used = self.clock; true } else { false }
    }
    /// Return dirty pages and mark them clean only after the caller's writeback succeeds.
    pub fn writeback(&mut self, mut write: impl FnMut(u64, u64, &[u8]) -> bool) -> usize {
        let keys: Vec<_> = self.pages.iter().filter(|(_, p)| p.dirty).map(|(k, _)| *k).collect();
        let mut n = 0;
        for (file, page) in keys {
            let ok = self.pages.get(&(file, page)).is_some_and(|p| write(file, page, &p.data));
            if ok { if let Some(p) = self.pages.get_mut(&(file, page)) { p.dirty = false; } n += 1; self.writebacks += 1; }
        }
        n
    }
    pub fn remove_file(&mut self, file: u64) { self.pages.retain(|(f, _), _| *f != file); }
}

/// PackBits-like byte encoding: high bit set = repeat next byte (count-127),
/// otherwise copy the next count+1 literal bytes. It never expands by more than 1/128.
pub fn compress(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::new(); let mut i = 0;
    while i < input.len() {
        let mut run = 1usize; while i + run < input.len() && input[i + run] == input[i] && run < 128 { run += 1; }
        if run >= 4 { out.push((127 + run) as u8); out.push(input[i]); i += run; continue; }
        let start = i; i += run;
        while i < input.len() && i - start < 128 {
            let mut r = 1usize; while i + r < input.len() && input[i + r] == input[i] && r < 4 { r += 1; }
            if r >= 4 { break; } i += r;
        }
        let n = (i - start).min(128); out.push((n - 1) as u8); out.extend_from_slice(&input[start..start + n]); i = start + n;
    }
    out
}
pub fn decompress(input: &[u8], expected: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(expected); let mut i = 0;
    while i < input.len() {
        let c = input[i] as usize; i += 1;
        if c >= 128 {
            let n = c - 127; let b = *input.get(i)?; i += 1;
            if out.len().checked_add(n)? > expected { return None; } out.resize(out.len() + n, b);
        } else {
            let n = c + 1; let src = input.get(i..i + n)?; i += n;
            if out.len().checked_add(n)? > expected { return None; } out.extend_from_slice(src);
        }
    }
    if out.len() == expected { Some(out) } else { None }
}
fn crc(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data { c ^= b as u32; for _ in 0..8 { c = (c >> 1) ^ (0xEDB8_8320 & (0u32.wrapping_sub(c & 1))); } }
    !c
}
#[derive(Clone)]
struct SwapPage { encoded: Vec<u8>, crc: u32 }
/// Swap is bounded in pages and validates both length and checksum on swap-in.
pub struct SwapCore { pages: BTreeMap<(u64, u64), SwapPage>, limit: usize, pub bytes: u64, pub out_count: u64, pub in_count: u64, pub rejected: u64 }
impl SwapCore {
    pub fn new(limit: usize) -> Self { Self { pages: BTreeMap::new(), limit, bytes: 0, out_count: 0, in_count: 0, rejected: 0 } }
    pub fn len(&self) -> usize { self.pages.len() }
    pub fn swap_out(&mut self, owner: u64, page: u64, data: &[u8]) -> bool {
        if data.len() != PAGE_SIZE || (!self.pages.contains_key(&(owner, page)) && self.pages.len() >= self.limit) { self.rejected += 1; return false; }
        let encoded = compress(data); let check = crc(data);
        if let Some(old) = self.pages.remove(&(owner, page)) { self.bytes -= old.encoded.len() as u64; }
        self.bytes += encoded.len() as u64;
        self.pages.insert((owner, page), SwapPage { encoded, crc: check }); self.out_count += 1; true
    }
    pub fn swap_in(&mut self, owner: u64, page: u64) -> Option<Vec<u8>> {
        let p = self.pages.remove(&(owner, page))?;
        let data = decompress(&p.encoded, PAGE_SIZE).filter(|d| crc(d) == p.crc);
        if let Some(d) = data { self.bytes -= p.encoded.len() as u64; self.in_count += 1; Some(d) }
        else { self.bytes -= p.encoded.len() as u64; self.rejected += 1; None }
    }
    pub fn discard(&mut self, owner: u64, page: u64) -> bool {
        if let Some(p) = self.pages.remove(&(owner, page)) { self.bytes -= p.encoded.len() as u64; true } else { false }
    }
    pub fn clone_owner(&mut self, old: u64, new: u64) -> bool {
        let copies: Vec<_> = self.pages.iter().filter(|((o, _), _)| *o == old).map(|((_, v), p)| (*v, p.clone())).collect();
        if self.pages.len() + copies.len() > self.limit { self.rejected += 1; return false; }
        for (page, p) in copies { self.bytes += p.encoded.len() as u64; self.pages.insert((new, page), p); }
        true
    }
    pub fn remove_owner(&mut self, owner: u64) {
        let keys: Vec<_> = self.pages.keys().filter(|(o, _)| *o == owner).collect::<Vec<_>>().into_iter().copied().collect();
        for k in keys { if let Some(p) = self.pages.remove(&k) { self.bytes -= p.encoded.len() as u64; } }
    }
    #[cfg(test)] fn corrupt(&mut self, owner: u64, page: u64) { if let Some(p) = self.pages.get_mut(&(owner, page)) { p.encoded[0] ^= 1; } }
}

/// Disk swap uses two 4 KiB blocks per slot, leaving room for the bounded
/// compression expansion and a length prefix. Slot ownership is never persisted:
/// rebooting starts with an empty swap map and stale bytes are overwritten.
pub const SWAP_SLOT_BYTES: usize = PAGE_SIZE * 2;
pub trait SwapBlockDevice {
    fn slots(&self) -> u64;
    fn read_slot(&mut self, slot: u64, data: &mut [u8]) -> bool;
    fn write_slot(&mut self, slot: u64, data: &[u8]) -> bool;
}

pub struct DiskSwapCore<D: SwapBlockDevice> {
    pub dev: D,
    pages: BTreeMap<(u64, u64), u64>,
    free: Vec<u64>,
    next: u64,
    pub out_count: u64,
    pub in_count: u64,
    pub rejected: u64,
}
impl<D: SwapBlockDevice> DiskSwapCore<D> {
    pub fn new(dev: D) -> Self { Self { dev, pages: BTreeMap::new(), free: Vec::new(), next: 0, out_count: 0, in_count: 0, rejected: 0 } }
    pub fn len(&self) -> usize { self.pages.len() }
    pub fn capacity(&self) -> u64 { self.dev.slots() }
    fn alloc_slot(&mut self) -> Option<u64> {
        if let Some(s) = self.free.pop() { return Some(s); }
        if self.next >= self.dev.slots() { return None; }
        let s = self.next; self.next += 1; Some(s)
    }
    fn release_slot(&mut self, slot: u64) { self.free.push(slot); }
    pub fn swap_out(&mut self, owner: u64, page: u64, data: &[u8]) -> bool {
        if data.len() != PAGE_SIZE { self.rejected += 1; return false; }
        let key = (owner, page);
        let existing = self.pages.get(&key).copied();
        let Some(slot) = existing.or_else(|| self.alloc_slot()) else { self.rejected += 1; return false; };
        let encoded = compress(data);
        if encoded.len() + 4 > SWAP_SLOT_BYTES {
            if existing.is_none() { self.release_slot(slot); }
            self.rejected += 1; return false;
        }
        let mut raw = alloc::vec![0u8; SWAP_SLOT_BYTES];
        raw[..4].copy_from_slice(&(encoded.len() as u32).to_le_bytes());
        raw[4..4 + encoded.len()].copy_from_slice(&encoded);
        if !self.dev.write_slot(slot, &raw) {
            if existing.is_none() { self.release_slot(slot); }
            self.rejected += 1; return false;
        }
        self.pages.insert(key, slot); self.out_count += 1; true
    }
    pub fn swap_in(&mut self, owner: u64, page: u64) -> Option<Vec<u8>> {
        let slot = self.pages.remove(&(owner, page))?;
        self.release_slot(slot);
        let mut raw = alloc::vec![0u8; SWAP_SLOT_BYTES];
        if !self.dev.read_slot(slot, &mut raw) { self.rejected += 1; return None; }
        let n = u32::from_le_bytes(raw[..4].try_into().ok()?) as usize;
        let data = if n <= SWAP_SLOT_BYTES - 4 { decompress(&raw[4..4 + n], PAGE_SIZE) } else { None };
        if data.is_none() { self.rejected += 1; return None; }
        self.in_count += 1; data
    }
    pub fn discard(&mut self, owner: u64, page: u64) -> bool {
        if let Some(slot) = self.pages.remove(&(owner, page)) { self.release_slot(slot); true } else { false }
    }
    pub fn remove_owner(&mut self, owner: u64) {
        let slots: Vec<u64> = self.pages.iter().filter(|((o, _), _)| *o == owner).map(|(_, s)| *s).collect();
        self.pages.retain(|(o, _), _| *o != owner);
        for s in slots { self.release_slot(s); }
    }
    pub fn clone_owner(&mut self, old: u64, new: u64) -> bool {
        let sources: Vec<(u64, u64)> = self.pages.iter().filter(|((o, _), _)| *o == old).map(|((_, p), s)| (*p, *s)).collect();
        if self.pages.len() + sources.len() > self.dev.slots() as usize { self.rejected += 1; return false; }
        let mut added = Vec::new();
        for (page, source) in sources {
            let Some(slot) = self.alloc_slot() else { break; };
            let mut raw = alloc::vec![0u8; SWAP_SLOT_BYTES];
            if self.dev.read_slot(source, &mut raw) && self.dev.write_slot(slot, &raw) {
                self.pages.insert((new, page), slot); added.push((page, slot));
            } else {
                self.release_slot(slot); break;
            }
        }
        // `added` contains every source only on success. Compare by page count.
        let expected = self.pages.iter().filter(|((o, _), _)| *o == old).count();
        if added.len() != expected {
            for (page, slot) in added { self.pages.remove(&(new, page)); self.release_slot(slot); }
            self.rejected += 1; return false;
        }
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressure { Normal = 0, Moderate = 1, High = 2, Critical = 3 }
pub fn pressure(free: u64, total: u64) -> Pressure {
    if total == 0 { return Pressure::Critical; }
    let pct = free.saturating_mul(100) / total;
    match pct { 0..=1 => Pressure::Critical, 2..=5 => Pressure::High, 6..=15 => Pressure::Moderate, _ => Pressure::Normal }
}
/// Largest resident process wins; init and the caller are protected, exited processes ignored.
pub fn oom_victim(candidates: &[(u64, u64, bool)], current: u64) -> Option<u64> {
    candidates.iter().filter(|(pid, _, exited)| *pid > 1 && *pid != current && !*exited)
        .max_by_key(|(_, pages, _)| *pages).map(|(pid, _, _)| *pid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    #[test] fn cache_readahead_lru_and_writeback() {
        let mut c = PageCache::new(4);
        let mut read = |p: u64| Some(vec![p as u8 + 1; PAGE_SIZE]);
        assert_eq!(c.get(7, 0, &mut read).unwrap()[0], 1);
        assert!(c.readahead <= 3 && c.len() <= 4);
        assert_eq!(c.get(7, 0, &mut read).unwrap()[0], 1); assert_eq!(c.hits, 1);
        let page = vec![9u8; PAGE_SIZE]; assert!(c.mark_dirty(7, 0, &page));
        let mut writes = 0; assert_eq!(c.writeback(|f, p, d| { writes += 1; f == 7 && p == 0 && d[0] == 9 }), 1);
        assert_eq!(writes        , 1); assert_eq!(c.dirty(), 0);
        for p in 10..20 { let _ = c.get(7, p, &mut read); }
        assert!(c.len() <= 4); assert!(c.evictions > 0);
    }
    #[test] fn swap_roundtrip_bounds_and_corruption() {
        let mut s = SwapCore::new(2); let a = vec![0u8; PAGE_SIZE];
        let b: Vec<u8> = (0..PAGE_SIZE).map(|i| (i * 37 % 251) as u8).collect();
        assert!(s.swap_out(1, 0x1000, &a)); assert!(s.swap_out(1, 0x2000, &b)); assert!(!s.swap_out(2, 0, &a));
        assert_eq!(s.swap_in(1, 0x2000).unwrap(), b); assert_eq!(s.swap_in(1, 0x2000), None);
        s.corrupt(1, 0x1000); assert_eq!(s.swap_in(1, 0x1000), None); assert_eq!(s.rejected, 2);
        assert!(s.swap_out(2, 0x3000, &a)); s.remove_owner(2); assert_eq!(s.len(), 0); assert_eq!(s.bytes, 0);
    }
    #[test] fn compression_rejects_truncation_and_expansion_attack() {
        let input: Vec<u8> = (0..PAGE_SIZE).map(|i| (i % 256) as u8).collect();
        let encoded = compress(&input); assert_eq!(decompress(&encoded, PAGE_SIZE).unwrap(), input);
        assert_eq!(decompress(&encoded[..encoded.len() - 1], PAGE_SIZE), None);
        assert_eq!(decompress(&[255, 0, 255, 0], 3), None);
    }
    #[test] fn disk_swap_roundtrip_capacity_corruption_and_fork() {
        struct Disk { slots: Vec<Vec<u8>>, writes: usize, fail: bool }
        impl SwapBlockDevice for Disk {
            fn slots(&self) -> u64 { self.slots.len() as u64 }
            fn read_slot(&mut self, slot: u64, data: &mut [u8]) -> bool {
                let Some(src) = self.slots.get(slot as usize) else { return false; };
                if src.len() != data.len() { return false; } data.copy_from_slice(src); true
            }
            fn write_slot(&mut self, slot: u64, data: &[u8]) -> bool {
                if self.fail { return false; }
                let Some(dst) = self.slots.get_mut(slot as usize) else { return false; };
                if dst.len() != data.len() { return false; } dst.copy_from_slice(data); self.writes += 1; true
            }
        }
        let disk = Disk { slots: vec![vec![0; SWAP_SLOT_BYTES]; 4], writes: 0, fail: false };
        let mut s = DiskSwapCore::new(disk);
        let a = vec![7u8; PAGE_SIZE]; let b: Vec<u8> = (0..PAGE_SIZE).map(|i| (i * 37 % 251) as u8).collect();
        assert!(s.swap_out(10, 0x1000, &a)); assert!(s.swap_out(10, 0x2000, &b));
        assert_eq!(s.dev.writes, 2); assert!(s.clone_owner(10, 11)); assert!(!s.swap_out(21, 0x4000, &a));
        assert_eq!(s.swap_in(11, 0x2000).unwrap(), b); assert_eq!(s.swap_in(10, 0x2000).unwrap(), b);
        assert!(s.swap_out(20, 0x3000, &a)); assert!(s.swap_out(22, 0x4000, &a)); assert!(!s.swap_out(21, 0x4000, &a));
        s.dev.fail = true; assert!(!s.swap_out(20, 0x3000, &b)); s.dev.fail = false;
        assert_eq!(s.swap_in(20, 0x3000).unwrap(), a);
        let slot = s.pages[&(10, 0x1000)]; s.dev.slots[slot as usize][8] ^= 1;
        assert_eq!(s.swap_in(10, 0x1000), None);
        assert!(s.swap_out(12, 0x5000, &a)); s.remove_owner(12); assert!(s.swap_out(13, 0x6000, &a));
    }
    #[test] fn pressure_and_oom_choice() {
        assert_eq!(pressure(50, 100), Pressure::Normal); assert_eq!(pressure(10, 100), Pressure::Moderate);
        assert_eq!(pressure(5, 100), Pressure::High); assert_eq!(pressure(1, 100), Pressure::Critical);
        assert_eq!(oom_victim(&[(1, 9000, false), (2, 30, false), (3, 80, false), (4, 999, true)], 2), Some(3));
        assert_eq!(oom_victim(&[(1, 9000, false), (2, 30, false)], 2), None);
    }
}
