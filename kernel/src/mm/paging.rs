// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! 4-level x86-64 page tables owned by the kernel.
use super::{frame, phys_ptr, HHDM_BASE, PAGE};
use crate::arch::cpu;
use hkos_boot_abi::BootInfo;
use core::sync::atomic::{AtomicU64, Ordering};

pub const P: u64 = 1; pub const W: u64 = 2; pub const U: u64 = 4; pub const PWT: u64 = 8; pub const PCD: u64 = 0x10;
pub const A: u64 = 0x20; pub const D: u64 = 0x40; pub const PS: u64 = 0x80; pub const G: u64 = 0x100;
/// Software bit: page is copy-on-write (mapped read-only, shared frame).
pub const COW: u64 = 0x200;
pub const NX: u64 = 1 << 63;
pub const ADDR: u64 = 0x000F_FFFF_FFFF_F000;
pub const HUGE_2M: u64 = 2 * 1024 * 1024;
pub const HUGE_PAGES: usize = 512;

static KERNEL_ROOT: AtomicU64 = AtomicU64::new(0);
static NX_OK: AtomicU64 = AtomicU64::new(0);
pub fn kernel_root() -> u64 { KERNEL_ROOT.load(Ordering::Relaxed) }
fn nx() -> u64 { if NX_OK.load(Ordering::Relaxed) != 0 { NX } else { 0 } }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapError { OutOfMemory, AlreadyMapped, HugePageConflict }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MmioMapError { InvalidRange, Overflow, OverlapsRam, Map(MapError), BadAttributes }

#[inline] fn table(phys: u64) -> &'static mut [u64; 512] { unsafe { &mut *phys_ptr::<[u64; 512]>(phys) } }
#[inline] fn idx(va: u64, level: u32) -> usize { ((va >> (12 + 9 * (level - 1))) & 511) as usize }

/// Build the missing suffix off-tree. No existing entry changes until every
/// frame is available. The caller serializes mutations to this address space.
fn walk_to(
    root: u64, va: u64, leaf: u32, create: bool, mut allocate: impl FnMut() -> Option<u64>,
) -> Result<Option<&'static mut u64>, MapError> {
    debug_assert!(matches!(leaf, 1 | 2));
    let flags = P | W | if va < 0x0000_8000_0000_0000 { U } else { 0 };
    let mut t = root;
    for level in ((leaf + 1)..=4).rev() {
        let slot = idx(va, level);
        let e = table(t)[slot];
        if e & P != 0 {
            if e & PS != 0 { return Err(MapError::HugePageConflict); }
            t = e & ADDR;
            continue;
        }
        if !create { return Ok(None); }
        let count = (level - leaf) as usize;
        let mut frames = [0u64; 3];
        for i in 0..count {
            let Some(f) = allocate() else {
                for &unused in frames[..i].iter().rev() { frame::free(unused); }
                return Err(MapError::OutOfMemory);
            };
            frames[i] = f;
        }
        for i in 1..count {
            table(frames[i-1])[idx(va, level - i as u32)] = frames[i] | flags;
        }
        core::sync::atomic::fence(Ordering::Release);
        table(t)[slot] = frames[0] | flags;
        t = frames[count-1];
        break;
    }
    Ok(Some(&mut table(t)[idx(va, leaf)]))
}

fn walk(root: u64, va: u64, create: bool) -> Result<Option<&'static mut u64>, MapError> {
    walk_to(root, va, 1, create, frame::alloc)
}

pub fn map(root: u64, va: u64, pa: u64, flags: u64) -> Result<(), MapError> {
    let e = walk(root, va, true)?.ok_or(MapError::OutOfMemory)?;
    if *e & P != 0 { return Err(MapError::AlreadyMapped); }
    *e = (pa & ADDR) | flags | P;
    Ok(())
}
/// Replace an existing entry (used for COW resolution and protection changes).
pub fn set_entry(root: u64, va: u64, entry: u64) -> Result<(), MapError> {
    let e = walk(root, va, true)?.ok_or(MapError::OutOfMemory)?; *e = entry; Ok(())
}
pub fn entry(root: u64, va: u64) -> Option<u64> {
    let mut t = root;
    for level in (1..=4).rev() {
        let e = table(t)[idx(va, level)];
        if e & P == 0 { return None; }
        if level == 1 || e & PS != 0 { return Some(e); }
        t = e & ADDR;
    }
    None
}
pub fn translate(root: u64, va: u64) -> Option<u64> {
    let mut t = root;
    for level in (1..=4).rev() {
        let e = table(t)[idx(va, level)];
        if e & P == 0 { return None; }
        if level == 1 { return Some((e & ADDR) + (va & 0xfff)); }
        if e & PS != 0 { let size = 1u64 << (12 + 9 * (level - 1)); return Some((e & ADDR & !(size - 1)) + (va & (size - 1))); }
        t = e & ADDR;
    }
    None
}
/// Remove a 4 KiB mapping and return its old entry. Caller flushes TLBs.
pub fn unmap(root: u64, va: u64) -> Option<u64> {
    let e = walk(root, va, false).ok()??;
    if *e & P == 0 { return None; }
    let old = *e; *e = 0; Some(old)
}

fn pd_entry(root: u64, va: u64) -> Option<&'static mut u64> {
    let mut t = root;
    for level in [4u32, 3] {
        let e = &mut table(t)[idx(va, level)];
        if *e & P == 0 || *e & PS != 0 { return None; }
        t = *e & ADDR;
    }
    Some(&mut table(t)[idx(va, 2)])
}
/// True when a 2 MiB region consists entirely of ordinary, non-COW 4 KiB pages.
pub fn huge_2m_ready(root: u64, va: u64) -> bool {
    if va % HUGE_2M != 0 { return false; }
    let Some(pd) = pd_entry(root, va) else { return false; };
    if *pd & P == 0 || *pd & PS != 0 { return false; }
    table(*pd & ADDR).iter().all(|e| *e & P != 0 && *e & COW == 0)
}
/// Replace 512 PTEs with one huge mapping and return the old table and frames.
/// The caller copies data, performs a TLB shootdown, then releases the frames.
pub fn promote_2m(root: u64, va: u64, pa: u64, flags: u64) -> Option<(u64, [u64; HUGE_PAGES])> {
    if va % HUGE_2M != 0 || pa % HUGE_2M != 0 || !huge_2m_ready(root, va) { return None; }
    let pd = pd_entry(root, va)?; let pt = *pd & ADDR;
    let old = *table(pt); *pd = pa | flags | P | PS;
    Some((pt, old))
}
/// Split a private 2 MiB mapping into 4 KiB PTEs over the same physical range.
pub fn demote_2m(root: u64, va: u64) -> Option<u64> {
    let base = va & !(HUGE_2M - 1);
    let pd = pd_entry(root, base)?; let old = *pd;
    if old & P == 0 || old & PS == 0 { return None; }
    let pt = frame::alloc()?; let phys = old & ADDR;
    for (i, e) in table(pt).iter_mut().enumerate() {
        *e = (phys + i as u64 * PAGE) | (old & !(ADDR | PS));
    }
    *pd = pt | P | (old & (W | U | NX));
    Some(phys)
}

fn map_huge_2m(root: u64, va: u64, pa: u64, flags: u64) -> Result<(), MapError> {
    let e = walk_to(root, va, 2, true, frame::alloc)?.ok_or(MapError::OutOfMemory)?;
    if *e & P != 0 { return Err(MapError::AlreadyMapped); }
    *e = (pa & ADDR) | flags | P | PS; Ok(())
}

/// Free page-table frames of the user half (PML4 slots 0..256), not the leaves.
pub fn free_user_tables(root: u64) {
    fn free_level(t: u64, level: u32) {
        if level > 1 {
            for e in table(t).iter() { if *e & P != 0 && *e & PS == 0 { free_level(*e & ADDR, level - 1); } }
        }
        frame::free(t);
    }
    for i in 0..256 { let e = table(root)[i]; if e & P != 0 { free_level(e & ADDR, 3); table(root)[i] = 0; } }
    frame::free(root);
}

/// Allocate a new address-space root sharing the kernel's mappings.
pub fn new_user_root() -> Option<u64> {
    let r = frame::alloc()?;
    let k = table(kernel_root()); let t = table(r);
    t[256..].copy_from_slice(&k[256..]);
    Some(r)
}

/// Build kernel-owned tables: higher-half direct map of RAM and low MMIO,
/// W^X higher-half mapping of the kernel image, and the AP trampoline page.
pub fn init(info: &BootInfo, nx_supported: bool, trampoline: Option<u64>) -> Result<(), MapError> {
    NX_OK.store(nx_supported as u64, Ordering::Relaxed);
    let root = frame::alloc().ok_or(MapError::OutOfMemory)?;
    // Pre-create every kernel-half PDPT so all address spaces share them forever.
    for i in 256..512 { let f = frame::alloc().ok_or(MapError::OutOfMemory)?; table(root)[i] = f | P | W; }
    let (mut limit, fb) = (4u64 << 30, (info.framebuffer_address, info.framebuffer_address + info.framebuffer_bytes));
    {
        let map = frame::MAP.lock();
        for r in &map.ranges[..map.count] { if frame::is_ram(r.kind) { limit = limit.max(r.end); } }
    }
    limit = super::align_up(limit, 2 << 20);
    // Copy the map: allocating table frames below takes the map lock.
    let (ranges_copy, count) = { let m = frame::MAP.lock(); (m.ranges, m.count) };
    let ranges = &ranges_copy[..count];
    let mut pa = 0u64;
    while pa < limit {
        let end = pa + (2 << 20);
        let ram = ranges.iter().any(|r| frame::is_ram(r.kind) && r.start < end && pa < r.end);
        let fbr = fb.0 != 0 && fb.0 < end && pa < fb.1;
        let cache = if fbr { PWT } else if ram { 0 } else { PCD | PWT };
        map_huge_2m(root, HHDM_BASE + pa, pa, W | G | nx() | cache)?;
        pa = end;
    }
    // Framebuffer above the direct-map limit.
    if fb.0 != 0 && fb.1 > limit {
        let mut p = super::align_down(fb.0.max(limit), 2 << 20);
        while p < fb.1 { map_huge_2m(root, HHDM_BASE + p, p, W | G | nx() | PWT)?; p += 2 << 20; }
    }
    let img = super::kernel_image();
    let mut va = img.text.0; while va < img.text.1 { map(root, va, va - super::KERNEL_VIRT_OFFSET, G)?; va += PAGE; }
    let mut va = img.rodata.0; while va < img.rodata.1 { map(root, va, va - super::KERNEL_VIRT_OFFSET, G | nx())?; va += PAGE; }
    let mut va = img.data.0; while va < img.data.1 { map(root, va, va - super::KERNEL_VIRT_OFFSET, W | G | nx())?; va += PAGE; }
    if let Some(t) = trampoline { map(root, t, t, W)?; }
    KERNEL_ROOT.store(root, Ordering::SeqCst);
    unsafe { cpu::set_cr3(root); }
    super::set_hhdm_active();
    Ok(())
}

/// Map kernel virtual memory (vmalloc region) to fresh frames.
pub fn map_kernel_page(va: u64, pa: u64) -> Result<(), MapError> { map(kernel_root(), va, pa, W | G | nx()) }
pub fn nx_flag() -> u64 { nx() }

/// Keep the existing driver entry point, with the same checks as APIC mappings.
pub fn map_mmio(pa: u64, len: u64) -> Result<u64, MmioMapError> {
    map_mmio_checked(pa, len)
}

/// Safely map a validated MMIO region and verify every page in `[pa, pa + len)`
/// maps identically with supervisor-only uncached attributes (`W | PCD | PWT`).
pub fn map_mmio_checked(pa: u64, len: u64) -> Result<u64, MmioMapError> {
    map_mmio_status(pa,len).map(|(va,_)| va)
}

/// Return the number of newly installed leaves from inside the transaction.
pub(crate) fn map_mmio_status(pa:u64, len:u64) -> Result<(u64,usize), MmioMapError> {
    if len == 0 || pa < 0x10_0000 { return Err(MmioMapError::InvalidRange); }
    let end_raw = pa.checked_add(len).ok_or(MmioMapError::Overflow)?;
    if end_raw > (1u64 << 46) { return Err(MmioMapError::InvalidRange); }
    let start = super::align_down(pa, PAGE);
    let end = super::align_up(end_raw, PAGE);
    if end < start { return Err(MmioMapError::Overflow); }
    {
        let map = super::frame::MAP.lock();
        if map.ranges[..map.count].iter().any(|r| super::frame::is_ram(r.kind) && r.start < end && start < r.end) {
            return Err(MmioMapError::OverlapsRam);
        }
    }
    let installed = map_device_pages(kernel_root(), HHDM_BASE, start, end)?;
    Ok((HHDM_BASE + pa, installed))
}

// Keep the entire check/install/rollback sequence indivisible to other MMIO
// clients. No caller receives a pointer to a leaf until the batch commits.
static DEVICE_TABLES: crate::sync::SpinLock<()> = crate::sync::SpinLock::new(());

fn map_device_pages(root: u64, offset: u64, start: u64, end: u64) -> Result<usize, MmioMapError> {
    let _guard = DEVICE_TABLES.lock();
    let mut created = alloc::vec::Vec::new();
    for p in (start..end).step_by(PAGE as usize) {
        let va = offset + p;
        // The direct map usually already has a large leaf. Do not allocate a
        // journal or walk it for insertion if it is already present.
        let error = if entry(root, va).is_none() {
            if created.try_reserve(1).is_err() {
                Some(MmioMapError::Map(MapError::OutOfMemory))
            } else {
                match map(root, va, p, W | G | nx() | PCD | PWT) {
                    Ok(()) => { created.push(va); None }
                    Err(e) => Some(MmioMapError::Map(e)),
                }
            }
        } else { None };
        if error.is_some() || !entry(root, va).is_some_and(|e|
            e & (P | W | PCD | PWT | U) == (P | W | PCD | PWT)) || translate(root, va) != Some(p) {
            for cva in created {
                if unmap(root, cva).is_some() && root == kernel_root() {
                    unsafe { cpu::invlpg(cva); }
                }
            }
            return Err(error.unwrap_or(MmioMapError::BadAttributes));
        }
    }
    Ok(created.len())
}

// The scratch hierarchy is never installed in CR3. Use the same mapping
// implementation as real devices, without reading or writing device registers.
#[cfg(debug_assertions)]
pub(crate) mod device_test {
    use super::*;
    const START: u64 = 0x200000;
    const LAST: u64 = START + 2 * PAGE;
    // Before AP startup the frame count is stable. Exhaust a per-walk
    // budget, using real frames without draining the machine's free memory.
    pub fn allocation_failures() {
        let before = frame::stats().free;
        let root = frame::alloc().expect("page-table test root");
        let mut cases = 0;
        for (addr, leaf, depth) in [(START,1,3), (START,2,2)] {
            for budget in 0..depth {
                fail_walk(root,addr,leaf,budget);
                assert_eq!(table(root)[idx(addr,4)], 0);
                cases += 1;
            }
        }
        map(root, START, START, W | U).unwrap();
        let other = START + (1 << 30);
        for budget in 0..2 {
            fail_walk(root,other,1,budget);
            assert_eq!(translate(root,START), Some(START));
            assert_eq!(entry(root,other), None);
            cases += 1;
        }
        let huge = 2 * HUGE_2M;
        map_huge_2m(root,huge,huge,W).unwrap();
        assert_eq!(map(root,huge + PAGE,START,W), Err(MapError::HugePageConflict));
        assert_eq!(translate(root,huge + PAGE), Some(huge + PAGE));
        free_user_tables(root);
        assert_eq!(frame::stats().free,before);
        crate::kprintln!("HKOS_TABLE_OOM_OK cases={} leaked=0 huge_conflict=preserved",cases);
    }

    fn fail_walk(root:u64, va:u64, leaf:u32, mut budget:usize) {
        let before = frame::stats().free;
        let result = walk_to(root,va,leaf,true,|| {
            if budget == 0 { return None; }
            budget -= 1;
            frame::alloc()
        });
        assert!(matches!(result,Err(MapError::OutOfMemory)));
        assert_eq!(budget,0);
        assert_eq!(frame::stats().free,before);
    }

    pub fn setup() -> u64 {
        let root = frame::alloc().expect("MMIO test root");
        map(root, LAST, LAST, W | nx()).expect("MMIO conflicting leaf");
        root
    }
    pub fn run(root: u64) {
        for _ in 0..32 {
            // The first page may already be committed by another worker.
            assert_eq!(map_device_pages(root, 0, START, LAST + PAGE), Err(MmioMapError::BadAttributes));
            map_device_pages(root, 0, START, START + PAGE).expect("MMIO shared leaf");
        }
    }
    pub fn finish(root: u64) {
        assert_eq!(translate(root, START), Some(START));
        assert!(entry(root, START + PAGE).is_none());
        assert_eq!(translate(root, LAST), Some(LAST));
        assert_eq!(entry(root,LAST).unwrap() & (PCD | PWT), 0);
        free_user_tables(root);
    }
}
