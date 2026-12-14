// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
//! Small fixed-capacity tracing heap prototype. Handles contain a generation so
//! stale references cannot silently point to a later occupant of the same slot.
#[cfg(test)] extern crate std;
pub mod slots;
pub mod acpi {
    pub fn enabled_processors(madt: &[u8]) -> Option<u32> {
        if madt.len() < 44 || &madt[..4] != b"APIC" { return None; }
        let len = u32::from_le_bytes(madt[4..8].try_into().ok()?) as usize;
        if len != madt.len() || madt.iter().fold(0u8, |s, b| s.wrapping_add(*b)) != 0 { return None; }
        let mut count = 0u32; let mut offset = 44;
        while offset < len {
            if len - offset < 2 { return None; }
            let kind = madt[offset]; let n = madt[offset + 1] as usize;
            if n < 2 || n > len - offset { return None; }
            let flags = match kind {
                0 if n >= 8 => Some(u32::from_le_bytes(madt[offset + 4..offset + 8].try_into().ok()?)),
                9 if n >= 16 => Some(u32::from_le_bytes(madt[offset + 8..offset + 12].try_into().ok()?)),
                0 | 9 => return None,
                _ => None,
            };
            if flags.is_some_and(|f| f & 1 != 0) { count = count.checked_add(1)?; }
            offset += n;
        }
        Some(count)
    }
}
pub mod elf {
    #[derive(Debug, PartialEq, Eq)]
    pub struct Header { pub entry: u64, pub program_offset: u64, pub program_count: u16 }
    pub fn parse(bytes: &[u8]) -> Option<Header> {
        if bytes.len() < 64 || &bytes[..4] != b"\x7fELF" || bytes[4] != 2 || bytes[5] != 1 || bytes[6] != 1 { return None; }
        if u16::from_le_bytes(bytes[16..18].try_into().ok()?) != 2 || u16::from_le_bytes(bytes[18..20].try_into().ok()?) != 62 { return None; }
        let entry = u64::from_le_bytes(bytes[24..32].try_into().ok()?);
        let offset = u64::from_le_bytes(bytes[32..40].try_into().ok()?);
        let size = u16::from_le_bytes(bytes[54..56].try_into().ok()?);
        let count = u16::from_le_bytes(bytes[56..58].try_into().ok()?);
        if size != 56 || count == 0 { return None; }
        let end = offset.checked_add((size as u64).checked_mul(count as u64)?)?;
        if end > bytes.len() as u64 { return None; }
        Some(Header { entry, program_offset: offset, program_count: count })
    }
    #[derive(Debug, PartialEq, Eq)]
    pub struct Segment { pub offset: u64, pub address: u64, pub file_size: u64, pub memory_size: u64, pub flags: u32 }
    pub fn segment(bytes: &[u8], header: &Header, index: usize) -> Option<Segment> {
        if index >= header.program_count as usize { return None; }
        let start = usize::try_from(header.program_offset).ok()?.checked_add(index.checked_mul(56)?)?;
        let p = bytes.get(start..start.checked_add(56)?)?;
        if u32::from_le_bytes(p[0..4].try_into().ok()?) != 1 { return None; }
        let flags = u32::from_le_bytes(p[4..8].try_into().ok()?);
        let offset = u64::from_le_bytes(p[8..16].try_into().ok()?);
        // Load at the physical address (p_paddr); a higher-half kernel links elsewhere.
        let vaddr = u64::from_le_bytes(p[16..24].try_into().ok()?);
        let paddr = u64::from_le_bytes(p[24..32].try_into().ok()?);
        let address = if paddr != 0 { paddr } else { vaddr };
        let file_size = u64::from_le_bytes(p[32..40].try_into().ok()?);
        let memory_size = u64::from_le_bytes(p[40..48].try_into().ok()?);
        let align = u64::from_le_bytes(p[48..56].try_into().ok()?);
        if file_size > memory_size || offset.checked_add(file_size)? > bytes.len() as u64 || address.checked_add(memory_size).is_none() || flags & 3 == 3 { return None; }
        if align > 1 && (!align.is_power_of_two() || address % align != offset % align) { return None; }
        Some(Segment { offset, address, file_size, memory_size, flags })
    }
    pub fn validate_image(bytes: &[u8]) -> Option<Header> {
        let header = parse(bytes)?; let mut entry_valid = false; let mut load_count = 0usize;
        for i in 0..header.program_count as usize {
            let pos = usize::try_from(header.program_offset).ok()?.checked_add(i.checked_mul(56)?)?;
            let kind = u32::from_le_bytes(bytes.get(pos..pos + 4)?.try_into().ok()?);
            if kind != 1 { continue; }
            let a = segment(bytes, &header, i)?; if a.memory_size == 0 { return None; }
            let end = a.address.checked_add(a.memory_size)?;
            if a.flags & 1 != 0 && header.entry >= a.address && header.entry < end { entry_valid = true; }
            for j in 0..i {
                let prev_pos = usize::try_from(header.program_offset).ok()?.checked_add(j.checked_mul(56)?)?;
                let prev_kind = u32::from_le_bytes(bytes.get(prev_pos..prev_pos + 4)?.try_into().ok()?);
                if prev_kind == 1 {
                    let b = segment(bytes, &header, j)?;
                    let b_end = b.address.checked_add(b.memory_size)?;
                    if a.address < b_end && b.address < end { return None; }
                    // A shared page cannot simultaneously enforce incompatible W/X permissions.
                    let a_page_start = a.address & !4095; let a_page_end = end.checked_add(4095)? & !4095;
                    let b_page_start = b.address & !4095; let b_page_end = b_end.checked_add(4095)? & !4095;
                    if a_page_start < b_page_end && b_page_start < a_page_end && ((a.flags | b.flags) & 3) == 3 { return None; }
                }
            }
            load_count += 1;
        }
        if load_count == 0 || !entry_valid { return None; } Some(header)
    }
    /// Return page-aligned address range required by loadable segments.
    pub fn load_range(bytes: &[u8]) -> Option<(u64, u64)> {
        let header = validate_image(bytes)?; let mut first = u64::MAX; let mut last = 0u64;
        for i in 0..header.program_count as usize {
            let pos = usize::try_from(header.program_offset).ok()?.checked_add(i.checked_mul(56)?)?;
            if u32::from_le_bytes(bytes.get(pos..pos + 4)?.try_into().ok()?) != 1 { continue; }
            let s = segment(bytes, &header, i)?;
            first = first.min(s.address & !4095);
            last = last.max(s.address.checked_add(s.memory_size)?.checked_add(4095)? & !4095);
        }
        if first >= last { None } else { Some((first, last)) }
    }
    /// Load a validated image into an explicitly supplied contiguous range.
    /// The caller owns mapping and permissions; no code is executed here.
    pub fn load_into(bytes: &[u8], base: u64, memory: &mut [u8]) -> Option<u64> {
        let header = validate_image(bytes)?;
        // Check every segment before changing the destination.
        for i in 0..header.program_count as usize {
            let pos = usize::try_from(header.program_offset).ok()?.checked_add(i.checked_mul(56)?)?;
            if u32::from_le_bytes(bytes.get(pos..pos + 4)?.try_into().ok()?) != 1 { continue; }
            let s = segment(bytes, &header, i)?;
            let start = usize::try_from(s.address.checked_sub(base)?).ok()?;
            let end = start.checked_add(usize::try_from(s.memory_size).ok()?)?;
            if end > memory.len() { return None; }
        }
        for i in 0..header.program_count as usize {
            let pos = usize::try_from(header.program_offset).ok()?.checked_add(i.checked_mul(56)?)?;
            if u32::from_le_bytes(bytes.get(pos..pos + 4)?.try_into().ok()?) != 1 { continue; }
            let s = segment(bytes, &header, i)?;
            let start = usize::try_from(s.address.checked_sub(base)?).ok()?;
            let count = usize::try_from(s.file_size).ok()?; let size = usize::try_from(s.memory_size).ok()?;
            let source = usize::try_from(s.offset).ok()?;
            memory[start..start + size].fill(0);
            memory[start..start + count].copy_from_slice(&bytes[source..source + count]);
        }
        Some(header.entry)
    }
}
/// Minimal read-only ustar archive reader for boot assets.
pub mod initramfs {
    fn octal(bytes: &[u8]) -> Option<usize> {
        let mut value = 0usize; let mut seen = false;
        for &b in bytes { if b == 0 || b == b' ' { if seen { break; } continue; } if !(b'0'..=b'7').contains(&b) { return None; } seen = true; value = value.checked_mul(8)?.checked_add((b - b'0') as usize)?; }
        if seen { Some(value) } else { Some(0) }
    }
    pub fn find<'a>(archive: &'a [u8], name: &[u8]) -> Option<&'a [u8]> {
        let mut pos = 0usize;
        loop {
            let header = archive.get(pos..pos.checked_add(512)?)?;
            if header.iter().all(|&b| b == 0) { return None; }
            if &header[257..262] != b"ustar" { return None; }
            let expected = octal(&header[148..156])?;
            let sum: usize = header.iter().enumerate().map(|(i, &b)| if (148..156).contains(&i) { 32 } else { b as usize }).sum();
            if sum != expected { return None; }
            let size = octal(&header[124..136])?; let start = pos.checked_add(512)?; let end = start.checked_add(size)?;
            let data = archive.get(start..end)?;
            let name_end = header[..100].iter().position(|&b| b == 0).unwrap_or(100);
            if &header[..name_end] == name && (header[156] == 0 || header[156] == b'0') { return Some(data); }
            pos = start.checked_add(size.checked_add(511)? & !511)?;
        }
    }
}
pub mod pages {
    #[derive(Clone, Copy)]
    pub struct Region { pub start: u64, pub pages: u64 }
    /// Validate before constructing an allocator: overlapping ranges would
    /// otherwise allow the same physical page to be handed out twice.
    pub fn validate_regions(regions: &[Region]) -> bool {
        for (i, a) in regions.iter().enumerate() {
            if a.start == 0 || a.start % 4096 != 0 || a.pages == 0 { return false; }
            let Some(a_end) = a.pages.checked_mul(4096).and_then(|n| a.start.checked_add(n)) else { return false; };
            for b in &regions[..i] {
                let Some(b_end) = b.pages.checked_mul(4096).and_then(|n| b.start.checked_add(n)) else { return false; };
                if a.start < b_end && b.start < a_end { return false; }
            }
        }
        true
    }
    /// Persistent, bounded multi-region frame allocator. Storage is owned by
    /// the caller; no dynamic allocation or hidden global state is used.
    pub struct FramePool<const N: usize> { frames: [u64; N], state: [u8; N], len: usize }
    impl<const N: usize> FramePool<N> {
        pub fn from_regions(regions: &[Region]) -> Option<Self> {
            if !validate_regions(regions) { return None; }
            let mut pool = Self { frames: [0; N], state: [0; N], len: 0 };
            for region in regions {
                for page in 0..region.pages {
                    if pool.len == N { return None; }
                    pool.frames[pool.len] = region.start + page * 4096; pool.len += 1;
                }
            }
            Some(pool)
        }
        pub fn allocate(&mut self) -> Option<u64> {
            let i = (0..self.len).find(|&i| self.state[i] == 0)?;
            self.state[i] = 1; Some(self.frames[i])
        }
        pub fn free(&mut self, address: u64) -> bool {
            let Some(i) = (0..self.len).find(|&i| self.frames[i] == address) else { return false; };
            if self.state[i] != 1 { return false; } self.state[i] = 0; true
        }
        pub fn reserve(&mut self, address: u64) -> bool {
            let Some(i) = (0..self.len).find(|&i| self.frames[i] == address) else { return false; };
            if self.state[i] != 0 { return false; } self.state[i] = 2; true
        }
    }
    pub struct Allocator<'a> { regions: &'a [Region], index: usize, next: u64, remaining: u64 }
    impl<'a> Allocator<'a> {
        pub fn new(regions: &'a [Region]) -> Self { Self { regions, index: 0, next: 0, remaining: 0 } }
        pub fn allocate(&mut self) -> Option<u64> {
            loop {
                if self.remaining > 0 { let page = self.next; self.next += 4096; self.remaining -= 1; return Some(page); }
                let region = *self.regions.get(self.index)?; self.index += 1;
                if region.start == 0 || region.start % 4096 != 0 || region.pages == 0 || region.pages.checked_mul(4096).and_then(|n| region.start.checked_add(n)).is_none() { continue; }
                self.next = region.start; self.remaining = region.pages;
            }
        }
    }
    /// Bounded bitmap allocator for a single validated physical range.
    /// Metadata is caller-owned; one bit per page, initially all free.
    pub struct BitmapAllocator<'a> { start: u64, pages: usize, bits: &'a mut [u8], reserved: &'a mut [u8] }
    impl<'a> BitmapAllocator<'a> {
        pub fn new(start: u64, pages: usize, bits: &'a mut [u8], reserved: &'a mut [u8]) -> Option<Self> {
            if start == 0 || start % 4096 != 0 || pages == 0 || pages > bits.len().checked_mul(8)? || pages > reserved.len().checked_mul(8)? || start.checked_add((pages as u64).checked_mul(4096)?).is_none() { return None; }
            bits.fill(0); reserved.fill(0); Some(Self { start, pages, bits, reserved })
        }
        pub fn allocate(&mut self) -> Option<u64> {
            for i in 0..self.pages { let mask = 1 << (i % 8); if self.bits[i / 8] & mask == 0 { self.bits[i / 8] |= mask; return Some(self.start + i as u64 * 4096); } }
            None
        }
        pub fn free(&mut self, address: u64) -> bool {
            let Some(offset) = address.checked_sub(self.start) else { return false; };
            if offset % 4096 != 0 || offset / 4096 >= self.pages as u64 { return false; }
            let i = (offset / 4096) as usize; let mask = 1 << (i % 8);
            if self.bits[i / 8] & mask == 0 || self.reserved[i / 8] & mask != 0 { return false; }
            self.bits[i / 8] &= !mask; true
        }
        /// Reserve an entire aligned range atomically; rejects overlap with allocations.
        pub fn reserve(&mut self, address: u64, count: usize) -> bool {
            let Some(offset) = address.checked_sub(self.start) else { return false; };
            if offset % 4096 != 0 || count == 0 { return false; }
            let Ok(first) = usize::try_from(offset / 4096) else { return false; };
            let Some(end) = first.checked_add(count) else { return false; };
            if end > self.pages { return false; }
            for i in first..end { if self.bits[i / 8] & (1 << (i % 8)) != 0 { return false; } }
            for i in first..end { self.bits[i / 8] |= 1 << (i % 8); self.reserved[i / 8] |= 1 << (i % 8); }
            true
        }
    }
}

/// Fixed-storage bump arena for early, explicitly owned kernel allocations.
/// Reset invalidates all previously returned offsets; it does not run destructors.
pub mod arena {
    pub struct Arena<'a> { storage: &'a mut [u8], used: usize }
    impl<'a> Arena<'a> {
        pub fn new(storage: &'a mut [u8]) -> Self { Self { storage, used: 0 } }
        pub fn allocate(&mut self, size: usize, align: usize) -> Option<usize> {
            if size == 0 || !align.is_power_of_two() { return None; }
            let base = self.storage.as_ptr() as usize;
            let current = base.checked_add(self.used)?;
            let aligned = current.checked_add(align - 1)? & !(align - 1);
            let offset = aligned.checked_sub(base)?;
            let end = offset.checked_add(size)?;
            if end > self.storage.len() { return None; }
            self.used = end; Some(offset)
        }
        pub fn write(&mut self, offset: usize, data: &[u8]) -> bool {
            let Some(end) = offset.checked_add(data.len()) else { return false; };
            if end > self.used { return false; } self.storage[offset..end].copy_from_slice(data); true
        }
        pub fn read(&self, offset: usize, size: usize) -> Option<&[u8]> {
            let end = offset.checked_add(size)?; if end > self.used { return None; } Some(&self.storage[offset..end])
        }
        pub fn reset(&mut self) { self.used = 0; }
    }
}

/// Small explicit-ownership heap; metadata is separate from backing storage.
/// Handles use generations to reject stale releases after slot reuse.
pub mod heap {
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub struct Handle { slot: usize, generation: u64 }
    #[derive(Clone, Copy)]
    struct Allocation { offset: usize, size: usize, generation: u64, live: bool }
    const EMPTY: Allocation = Allocation { offset: 0, size: 0, generation: 0, live: false };
    pub struct Heap<'a, const N: usize> { storage: &'a mut [u8], allocations: [Allocation; N] }
    impl<'a, const N: usize> Heap<'a, N> {
        pub fn new(storage: &'a mut [u8]) -> Self { Self { storage, allocations: [EMPTY; N] } }
        pub fn allocate(&mut self, size: usize, align: usize) -> Option<Handle> {
            if size == 0 || !align.is_power_of_two() { return None; }
            let slot = self.allocations.iter().position(|a| !a.live && a.generation != u64::MAX)?;
            let base = self.storage.as_ptr() as usize; let mut offset = 0usize;
            loop {
                let absolute = base.checked_add(offset)?.checked_add(align - 1)? & !(align - 1);
                offset = absolute.checked_sub(base)?; let end = offset.checked_add(size)?;
                if end > self.storage.len() { return None; }
                let mut next = None;
                for a in &self.allocations {
                    if a.live && offset < a.offset + a.size && a.offset < end {
                        next = Some(next.unwrap_or(0usize).max(a.offset + a.size));
                    }
                }
                if let Some(after) = next { offset = after; continue; }
                let generation = self.allocations[slot].generation + 1;
                self.allocations[slot] = Allocation { offset, size, generation, live: true };
                return Some(Handle { slot, generation });
            }
        }
        fn entry(&self, h: Handle) -> Option<Allocation> {
            let a = *self.allocations.get(h.slot)?; if a.live && a.generation == h.generation { Some(a) } else { None }
        }
        pub fn free(&mut self, h: Handle) -> bool {
            if self.entry(h).is_none() { return false; } self.allocations[h.slot].live = false; true
        }
        pub fn write(&mut self, h: Handle, data: &[u8]) -> bool {
            let Some(a) = self.entry(h) else { return false; }; if data.len() > a.size { return false; }
            self.storage[a.offset..a.offset + data.len()].copy_from_slice(data); true
        }
        pub fn read(&self, h: Handle) -> Option<&[u8]> { let a = self.entry(h)?; Some(&self.storage[a.offset..a.offset + a.size]) }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handle { index: usize, generation: u64 }

#[derive(Clone, Copy)]
struct Slot { generation: u64, occupied: bool, marked: bool, edges: [Option<Handle>; 2] }
const EMPTY: Slot = Slot { generation: 0, occupied: false, marked: false, edges: [None; 2] };

pub struct Heap<const N: usize> { slots: [Slot; N] }
impl<const N: usize> Default for Heap<N> { fn default() -> Self { Self::new() } }
impl<const N: usize> Heap<N> {
    pub const fn new() -> Self { Self { slots: [EMPTY; N] } }
    fn valid(&self, h: Handle) -> bool {
        self.slots.get(h.index).is_some_and(|s| s.occupied && s.generation == h.generation)
    }
    pub fn allocate(&mut self) -> Option<Handle> {
        let (index, slot) = self.slots.iter_mut().enumerate().find(|(_, s)| !s.occupied && s.generation != u64::MAX)?;
        slot.generation += 1; slot.occupied = true; slot.marked = false; slot.edges = [None; 2];
        Some(Handle { index, generation: slot.generation })
    }
    pub fn set_edge(&mut self, from: Handle, edge: usize, to: Option<Handle>) -> bool {
        if !self.valid(from) || edge >= 2 || to.is_some_and(|h| !self.valid(h)) { return false; }
        self.slots[from.index].edges[edge] = to; true
    }
    pub fn contains(&self, h: Handle) -> bool { self.valid(h) }
    /// Stop-the-world tracing; roots are supplied explicitly. No finalizers.
    pub fn collect(&mut self, roots: &[Handle]) -> usize {
        for slot in &mut self.slots { slot.marked = false; }
        for &root in roots { if self.valid(root) { self.slots[root.index].marked = true; } }
        // Fixed-point traversal avoids recursion or an auxiliary allocation.
        loop {
            let mut changed = false;
            for i in 0..N {
                if !self.slots[i].occupied || !self.slots[i].marked { continue; }
                for h in self.slots[i].edges.into_iter().flatten() {
                    if self.valid(h) && !self.slots[h.index].marked { self.slots[h.index].marked = true; changed = true; }
                }
            }
            if !changed { break; }
        }
        let mut reclaimed = 0;
        for slot in &mut self.slots { if slot.occupied && !slot.marked { slot.occupied = false; slot.edges = [None; 2]; reclaimed += 1; } }
        reclaimed
    }
}

/// Fixed-slot managed heap whose object bytes live in caller-provided storage.
/// Collection is explicit and stop-the-world; roots must be complete.
pub mod managed {
    use super::{Handle, Heap};
    pub struct ManagedHeap<'a, const N: usize, const SIZE: usize> {
        graph: Heap<N>, storage: &'a mut [u8], owners: [Option<Handle>; N],
    }
    impl<'a, const N: usize, const SIZE: usize> ManagedHeap<'a, N, SIZE> {
        pub fn new(storage: &'a mut [u8]) -> Option<Self> {
            if SIZE == 0 || N.checked_mul(SIZE)? > storage.len() { return None; }
            Some(Self { graph: Heap::new(), storage, owners: [None; N] })
        }
        pub fn allocate(&mut self) -> Option<Handle> {
            let index = self.owners.iter().position(Option::is_none)?;
            let h = self.graph.allocate()?; self.owners[index] = Some(h);
            self.storage[index * SIZE..(index + 1) * SIZE].fill(0); Some(h)
        }
        fn index(&self, h: Handle) -> Option<usize> { self.owners.iter().position(|owner| *owner == Some(h)) }
        pub fn write(&mut self, h: Handle, data: &[u8]) -> bool {
            let Some(i) = self.index(h) else { return false; }; if data.len() > SIZE { return false; }
            self.storage[i * SIZE..i * SIZE + data.len()].copy_from_slice(data); true
        }
        pub fn read(&self, h: Handle) -> Option<&[u8]> { let i = self.index(h)?; Some(&self.storage[i * SIZE..(i + 1) * SIZE]) }
        pub fn set_edge(&mut self, from: Handle, edge: usize, to: Option<Handle>) -> bool { self.graph.set_edge(from, edge, to) }
        pub fn collect(&mut self, roots: &[Handle]) -> usize {
            let reclaimed = self.graph.collect(roots);
            for i in 0..N {
                if self.owners[i].is_some_and(|h| !self.graph.contains(h)) {
                    self.storage[i * SIZE..(i + 1) * SIZE].fill(0); self.owners[i] = None;
                }
            }
            reclaimed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn cycles_and_roots() {
        let mut heap = Heap::<4>::new();
        let a = heap.allocate().unwrap(); let b = heap.allocate().unwrap(); let c = heap.allocate().unwrap();
        assert!(heap.set_edge(a, 0, Some(b))); assert!(heap.set_edge(b, 0, Some(a)));
        assert_eq!(heap.collect(&[a]), 1); assert!(heap.contains(b)); assert!(!heap.contains(c));
        assert_eq!(heap.collect(&[]), 2); assert!(!heap.contains(a));
    }
    #[test] fn capacity_and_stale_handles() {
        let mut heap = Heap::<1>::new(); let old = heap.allocate().unwrap();
        assert!(heap.allocate().is_none()); assert_eq!(heap.collect(&[]), 1);
        let new = heap.allocate().unwrap(); assert_ne!(old, new); assert!(!heap.contains(old));
        assert!(!heap.set_edge(new, 0, Some(old))); assert!(heap.contains(new));
    }
    #[test] fn transitive_reachability_and_edge_removal() {
        let mut heap = Heap::<4>::new();
        let a = heap.allocate().unwrap(); let b = heap.allocate().unwrap(); let c = heap.allocate().unwrap();
        assert!(heap.set_edge(a, 0, Some(b))); assert!(heap.set_edge(b, 1, Some(c)));
        assert_eq!(heap.collect(&[a]), 0); assert!(heap.contains(c));
        assert!(heap.set_edge(a, 0, None)); assert_eq!(heap.collect(&[a]), 2);
        assert!(heap.contains(a)); assert!(!heap.contains(b)); assert!(!heap.contains(c));
    }
    #[test] fn invalid_roots_and_edges_do_not_keep_objects_alive() {
        let mut heap = Heap::<2>::new(); let stale = heap.allocate().unwrap();
        assert_eq!(heap.collect(&[]), 1); let live = heap.allocate().unwrap();
        assert!(!heap.set_edge(live, 2, None)); assert!(!heap.set_edge(stale, 0, Some(live)));
        assert_eq!(heap.collect(&[stale]), 1); assert!(!heap.contains(live));
    }
    #[test] fn page_regions_and_exhaustion() {
        use crate::pages::{Allocator, Region};
        let regions = [Region { start: 0, pages: 1 }, Region { start: 3, pages: 2 }, Region { start: u64::MAX - 4095, pages: 2 }, Region { start: 4096, pages: 2 }];
        let mut pages = Allocator::new(&regions);
        assert_eq!(pages.allocate(), Some(4096)); assert_eq!(pages.allocate(), Some(8192));
        assert_eq!(pages.allocate(), None); assert_eq!(pages.allocate(), None);
    }
    #[test] fn bitmap_allocation_release_and_validation() {
        use crate::pages::BitmapAllocator;
        let mut bits = [0xff; 2]; let mut reserved = [0; 2];
        let mut pages = BitmapAllocator::new(0x1000, 9, &mut bits, &mut reserved).unwrap();
        let first = pages.allocate().unwrap();
        for _ in 1..9 { assert!(pages.allocate().is_some()); }
        assert_eq!(pages.allocate(), None);
        assert!(!pages.free(first + 1)); assert!(!pages.free(0));
        assert!(pages.free(first)); assert!(!pages.free(first)); assert_eq!(pages.allocate(), Some(first));
        let mut short = [0; 1]; let mut other = [0; 1]; assert!(BitmapAllocator::new(4096, 9, &mut short, &mut other).is_none());
        assert!(BitmapAllocator::new(0, 1, &mut short, &mut other).is_none());
    }
    #[test] fn region_overlap_validation() {
        use crate::pages::{Region, validate_regions};
        let a = Region { start: 4096, pages: 2 };
        assert!(validate_regions(&[a, Region { start: 12288, pages: 1 }]));
        assert!(!validate_regions(&[a, Region { start: 8192, pages: 2 }]));
        assert!(!validate_regions(&[a, a]));
        assert!(!validate_regions(&[Region { start: 4097, pages: 1 }]));
        assert!(!validate_regions(&[Region { start: u64::MAX - 4095, pages: 1 }]));
    }
    #[test] fn reservation_is_atomic() {
        use crate::pages::BitmapAllocator;
        let mut bits = [0; 1]; let mut reserved = [0; 1]; let mut pages = BitmapAllocator::new(4096, 4, &mut bits, &mut reserved).unwrap();
        assert!(pages.reserve(8192, 2)); assert!(!pages.reserve(4096, 2));
        assert_eq!(pages.allocate(), Some(4096)); assert_eq!(pages.allocate(), Some(16384));
        assert_eq!(pages.allocate(), None); assert!(!pages.reserve(8193, 1)); assert!(!pages.free(8192));
    }
    #[test] fn frame_pool_multi_region_and_reservation() {
        use crate::pages::{FramePool, Region};
        let regions = [Region { start: 4096, pages: 2 }, Region { start: 16384, pages: 2 }];
        assert!(FramePool::<3>::from_regions(&regions).is_none());
        let mut pool = FramePool::<4>::from_regions(&regions).unwrap();
        assert!(pool.reserve(8192)); assert!(!pool.free(8192));
        assert_eq!(pool.allocate(), Some(4096)); assert_eq!(pool.allocate(), Some(16384));
        assert_eq!(pool.allocate(), Some(20480)); assert_eq!(pool.allocate(), None);
        assert!(pool.free(16384)); assert!(!pool.free(16384)); assert_eq!(pool.allocate(), Some(16384));
        assert!(!pool.reserve(4096)); assert!(!pool.free(123));
    }
    #[test] fn arena_alignment_bounds_and_reset() {
        let mut bytes = [0u8; 128]; let base = bytes.as_ptr() as usize;
        let mut arena = crate::arena::Arena::new(&mut bytes);
        assert!(arena.allocate(0, 1).is_none()); assert!(arena.allocate(1, 3).is_none());
        let first = arena.allocate(8, 16).unwrap(); assert_eq!((base + first) % 16, 0);
        assert!(arena.write(first, b"HKOS")); assert_eq!(arena.read(first, 4), Some(&b"HKOS"[..]));
        assert!(!arena.write(usize::MAX, b"x")); assert!(arena.allocate(usize::MAX, 8).is_none());
        arena.reset(); assert!(arena.read(first, 1).is_none()); assert_eq!(arena.allocate(8, 16), Some(first));
    }
    #[test] fn reusable_heap_fragmentation_and_stale_handles() {
        let mut bytes = [0u8; 64]; let mut heap = crate::heap::Heap::<4>::new(&mut bytes);
        let a = heap.allocate(16, 1).unwrap(); let b = heap.allocate(16, 1).unwrap(); let c = heap.allocate(16, 1).unwrap();
        assert!(heap.write(b, b"HKOS")); assert_eq!(&heap.read(b).unwrap()[..4], b"HKOS");
        assert!(heap.free(a)); assert!(heap.free(b)); assert!(!heap.free(b));
        let combined = heap.allocate(32, 1).unwrap(); assert!(!heap.write(b, b"bad"));
        assert!(heap.free(combined)); assert!(heap.free(c)); assert!(heap.allocate(64, 1).is_some());
        assert!(heap.allocate(0, 1).is_none());
    }
    #[test] fn managed_storage_collection_and_zeroed_reuse() {
        let mut bytes = [0u8; 32]; let mut heap = crate::managed::ManagedHeap::<2, 16>::new(&mut bytes).unwrap();
        let a = heap.allocate().unwrap(); let b = heap.allocate().unwrap();
        assert!(heap.write(b, b"secret")); assert!(heap.set_edge(a, 0, Some(b)));
        assert_eq!(heap.collect(&[a]), 0); assert_eq!(&heap.read(b).unwrap()[..6], b"secret");
        assert_eq!(heap.collect(&[]), 2); assert!(heap.read(b).is_none());
        let new = heap.allocate().unwrap(); assert_ne!(new, a); assert!(heap.read(new).unwrap().iter().all(|&b| b == 0));
        assert!(!heap.write(a, b"stale"));
    }
    #[test] fn madt_rejects_malformed_entries_and_counts_enabled() {
        let mut table = [0u8; 60]; table[..4].copy_from_slice(b"APIC"); table[4..8].copy_from_slice(&60u32.to_le_bytes());
        table[44] = 0; table[45] = 8; table[48] = 1; table[52] = 0; table[53] = 8;
        table[9] = 0u8.wrapping_sub(table.iter().fold(0u8, |s, b| s.wrapping_add(*b)));
        assert_eq!(crate::acpi::enabled_processors(&table), Some(1));
        table[45] = 0; table[9] = 0; table[9] = 0u8.wrapping_sub(table.iter().fold(0u8, |s, b| s.wrapping_add(*b)));
        assert_eq!(crate::acpi::enabled_processors(&table), None);
    }
    #[test] fn initramfs_rejects_corruption_and_finds_file() {
        let mut archive = [0u8; 1536]; archive[..4].copy_from_slice(b"test");
        archive[124..136].copy_from_slice(b"00000000003\0"); archive[156] = b'0'; archive[257..263].copy_from_slice(b"ustar\0");
        archive[148..156].fill(b' '); archive[512..515].copy_from_slice(b"abc");
        let sum: usize = archive[..512].iter().map(|&b| b as usize).sum();
        let mut n = sum; for i in (148..154).rev() { archive[i] = b'0' + (n % 8) as u8; n /= 8; } archive[154] = 0; archive[155] = b' ';
        assert_eq!(crate::initramfs::find(&archive, b"test"), Some(&b"abc"[..]));
        archive[0] ^= 1; assert!(crate::initramfs::find(&archive, b"test").is_none());
    }
    #[test] fn elf_rejects_invalid_and_truncated_headers() {
        let mut bytes = [0u8; 120]; bytes[..4].copy_from_slice(b"\x7fELF"); bytes[4] = 2; bytes[5] = 1; bytes[6] = 1;
        bytes[16..18].copy_from_slice(&2u16.to_le_bytes()); bytes[18..20].copy_from_slice(&62u16.to_le_bytes());
        bytes[32..40].copy_from_slice(&64u64.to_le_bytes()); bytes[54..56].copy_from_slice(&56u16.to_le_bytes()); bytes[56..58].copy_from_slice(&1u16.to_le_bytes());
        assert!(crate::elf::parse(&bytes).is_some()); assert!(crate::elf::parse(&bytes[..100]).is_none()); bytes[18] = 0; assert!(crate::elf::parse(&bytes).is_none());
    }
    #[test] fn elf_segment_bounds_and_wx() {
        let mut bytes = [0u8; 128]; bytes[..4].copy_from_slice(b"\x7fELF"); bytes[4] = 2; bytes[5] = 1; bytes[6] = 1;
        bytes[16..18].copy_from_slice(&2u16.to_le_bytes()); bytes[18..20].copy_from_slice(&62u16.to_le_bytes());
        bytes[32..40].copy_from_slice(&64u64.to_le_bytes()); bytes[54..56].copy_from_slice(&56u16.to_le_bytes()); bytes[56..58].copy_from_slice(&1u16.to_le_bytes());
        bytes[64..68].copy_from_slice(&1u32.to_le_bytes()); bytes[68..72].copy_from_slice(&5u32.to_le_bytes());
        bytes[96..104].copy_from_slice(&8u64.to_le_bytes()); bytes[104..112].copy_from_slice(&16u64.to_le_bytes());
        let header = crate::elf::parse(&bytes).unwrap(); assert!(crate::elf::segment(&bytes, &header, 0).is_some());
        bytes[68] = 7; assert!(crate::elf::segment(&bytes, &header, 0).is_none()); bytes[68] = 5;
        bytes[96..104].copy_from_slice(&17u64.to_le_bytes()); assert!(crate::elf::segment(&bytes, &header, 0).is_none());
    }
    #[test] fn elf_requires_executable_entry() {
        let mut bytes = [0u8; 128]; bytes[..4].copy_from_slice(b"\x7fELF"); bytes[4] = 2; bytes[5] = 1; bytes[6] = 1;
        bytes[16..18].copy_from_slice(&2u16.to_le_bytes()); bytes[18..20].copy_from_slice(&62u16.to_le_bytes());
        bytes[24..32].copy_from_slice(&0x1000u64.to_le_bytes()); bytes[32..40].copy_from_slice(&64u64.to_le_bytes());
        bytes[54..56].copy_from_slice(&56u16.to_le_bytes()); bytes[56..58].copy_from_slice(&1u16.to_le_bytes());
        bytes[64..68].copy_from_slice(&1u32.to_le_bytes()); bytes[68..72].copy_from_slice(&5u32.to_le_bytes());
        bytes[80..88].copy_from_slice(&0x1000u64.to_le_bytes()); bytes[104..112].copy_from_slice(&16u64.to_le_bytes());
        assert!(crate::elf::validate_image(&bytes).is_some()); bytes[68] = 4; assert!(crate::elf::validate_image(&bytes).is_none());
    }
    #[test] fn elf_rejects_writable_and_executable_segments_sharing_page() {
        let mut bytes = [0u8; 176]; bytes[..4].copy_from_slice(b"\x7fELF"); bytes[4] = 2; bytes[5] = 1; bytes[6] = 1;
        bytes[16..18].copy_from_slice(&2u16.to_le_bytes()); bytes[18..20].copy_from_slice(&62u16.to_le_bytes());
        bytes[24..32].copy_from_slice(&0x1000u64.to_le_bytes()); bytes[32..40].copy_from_slice(&64u64.to_le_bytes());
        bytes[54..56].copy_from_slice(&56u16.to_le_bytes()); bytes[56..58].copy_from_slice(&2u16.to_le_bytes());
        bytes[64..68].copy_from_slice(&1u32.to_le_bytes()); bytes[68..72].copy_from_slice(&5u32.to_le_bytes());
        bytes[80..88].copy_from_slice(&0x1000u64.to_le_bytes()); bytes[104..112].copy_from_slice(&16u64.to_le_bytes());
        bytes[120..124].copy_from_slice(&1u32.to_le_bytes()); bytes[124..128].copy_from_slice(&6u32.to_le_bytes());
        bytes[136..144].copy_from_slice(&0x1100u64.to_le_bytes()); bytes[160..168].copy_from_slice(&16u64.to_le_bytes());
        assert!(crate::elf::validate_image(&bytes).is_none());
        bytes[136..144].copy_from_slice(&0x2000u64.to_le_bytes()); assert!(crate::elf::validate_image(&bytes).is_some());
    }
    #[test] fn elf_rejects_overflow_and_bad_alignment() {
        let mut bytes = [0u8; 128]; bytes[..4].copy_from_slice(b"\x7fELF"); bytes[4] = 2; bytes[5] = 1; bytes[6] = 1;
        bytes[16..18].copy_from_slice(&2u16.to_le_bytes()); bytes[18..20].copy_from_slice(&62u16.to_le_bytes());
        bytes[32..40].copy_from_slice(&64u64.to_le_bytes()); bytes[54..56].copy_from_slice(&56u16.to_le_bytes()); bytes[56..58].copy_from_slice(&1u16.to_le_bytes());
        bytes[64..68].copy_from_slice(&1u32.to_le_bytes()); bytes[68..72].copy_from_slice(&5u32.to_le_bytes());
        bytes[80..88].copy_from_slice(&(u64::MAX - 7).to_le_bytes()); bytes[104..112].copy_from_slice(&16u64.to_le_bytes());
        let header = crate::elf::parse(&bytes).unwrap(); assert!(crate::elf::segment(&bytes, &header, 0).is_none());
        bytes[80..88].copy_from_slice(&4096u64.to_le_bytes()); bytes[112..120].copy_from_slice(&3u64.to_le_bytes());
        assert!(crate::elf::segment(&bytes, &header, 0).is_none());
    }
    #[test] fn built_kernel_matches_loader_validation() {
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/kernel/target/x86_64-unknown-none/debug/hkos-kernel")).expect("build kernel first");
        let header = crate::elf::validate_image(&bytes).expect("valid kernel image");
        let (page_start, page_end) = crate::elf::load_range(&bytes).expect("page range");
        assert_eq!(page_start % 4096, 0); assert_eq!(page_end % 4096, 0); assert!(page_end > page_start);
        let mut base = u64::MAX; let mut end = 0u64;
        for i in 0..header.program_count as usize {
            if let Some(s) = crate::elf::segment(&bytes, &header, i) { base = base.min(s.address); end = end.max(s.address + s.memory_size); }
        }
        let size = usize::try_from(end - base).unwrap(); assert!(size < 16 * 1024 * 1024);
        let mut memory = std::vec![0xa5; size];
        assert_eq!(crate::elf::load_into(&bytes, base, &mut memory), Some(header.entry));
        for i in 0..header.program_count as usize {
            if let Some(s) = crate::elf::segment(&bytes, &header, i) {
                let start = (s.address - base) as usize; let file = s.file_size as usize; let total = s.memory_size as usize;
                assert_eq!(&memory[start..start + file], &bytes[s.offset as usize..s.offset as usize + file]);
                assert!(memory[start + file..start + total].iter().all(|&b| b == 0));
            }
        }
    }
    #[test] fn elf_load_copies_and_zeroes_without_partial_write() {
        let mut bytes = [0u8; 128]; bytes[..4].copy_from_slice(b"\x7fELF"); bytes[4] = 2; bytes[5] = 1; bytes[6] = 1;
        bytes[16..18].copy_from_slice(&2u16.to_le_bytes()); bytes[18..20].copy_from_slice(&62u16.to_le_bytes());
        bytes[24..32].copy_from_slice(&0x1000u64.to_le_bytes()); bytes[32..40].copy_from_slice(&64u64.to_le_bytes());
        bytes[54..56].copy_from_slice(&56u16.to_le_bytes()); bytes[56..58].copy_from_slice(&1u16.to_le_bytes());
        bytes[64..68].copy_from_slice(&1u32.to_le_bytes()); bytes[68..72].copy_from_slice(&5u32.to_le_bytes());
        bytes[72..80].copy_from_slice(&120u64.to_le_bytes()); bytes[80..88].copy_from_slice(&0x1000u64.to_le_bytes());
        bytes[96..104].copy_from_slice(&4u64.to_le_bytes()); bytes[104..112].copy_from_slice(&8u64.to_le_bytes()); bytes[120..124].copy_from_slice(b"HKOS");
        let mut memory = [0xffu8; 8]; assert_eq!(crate::elf::load_into(&bytes, 0x1000, &mut memory), Some(0x1000));
        assert_eq!(&memory, b"HKOS\0\0\0\0");
        let mut short = [0xffu8; 4]; assert!(crate::elf::load_into(&bytes, 0x1000, &mut short).is_none()); assert_eq!(short, [0xff; 4]);
    }
    #[test] fn uefi_boot_info_rejects_malformed_and_overflowing_maps() {
        let mut map = [hkos_boot_abi::MemoryDescriptor { kind: 7, pad: 0, physical: 0x100000, virtual_address: 0, pages: 16, attributes: 0 }; 2];
        let mut b = hkos_boot_abi::BootInfo {
            version: hkos_boot_abi::BOOT_INFO_VERSION,
            size: core::mem::size_of::<hkos_boot_abi::BootInfo>() as u32,
            memory_map_address: map.as_ptr() as u64,
            memory_map_bytes: core::mem::size_of_val(&map) as u64,
            memory_descriptor_size: core::mem::size_of::<hkos_boot_abi::MemoryDescriptor>() as u64,
            framebuffer_address: 0, framebuffer_bytes: 0, framebuffer_width: 0, framebuffer_height: 0, framebuffer_stride: 0, framebuffer_format: 0,
            initramfs_address: 0, initramfs_bytes: 0, acpi_rsdp_address: 0, live_esp_address: 0, live_esp_bytes: 0,
        };
        let end = b.memory_map_address + b.memory_map_bytes;
        assert!(b.valid_for_mapped_range(end));
        unsafe {
            assert!(b.descriptors_valid(0, end));
            map[1].pages = u64::MAX / 4096 + 1;
            assert!(!b.descriptors_valid(0, end));
            map[1].pages = 1;
            map[1].physical = 0x200001;
            let _ = core::hint::black_box(&map);
            assert!(!b.descriptors_valid(0, end));
        }
        b.memory_map_bytes += 4;
        assert!(!b.valid());
    }
}
