// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Physical frame management. An early bump allocator serves page-table
//! construction; afterwards a buddy allocator owns all usable RAM.
use crate::sync::SpinLock;
use hkos_boot_abi::{memory_type as mt, BootInfo};
use hkos_kernel::buddy::BuddyCore;
use core::sync::atomic::{AtomicU16, AtomicU64, Ordering};
use super::{paging, phys_ptr, PAGE};

pub const MAX_RANGES: usize = 512;
#[derive(Clone, Copy, Default, Debug)]
pub struct Range { pub start: u64, pub end: u64, pub kind: u32, pub next_free: u64 }

pub struct MemoryMap { pub ranges: [Range; MAX_RANGES], pub count: usize }
pub static MAP: SpinLock<MemoryMap> = SpinLock::new(MemoryMap { ranges: [Range { start: 0, end: 0, kind: 0, next_free: 0 }; MAX_RANGES], count: 0 });

static BUDDY: SpinLock<Option<BuddyCore<'static>>> = SpinLock::new(None);
static mut REFS: &[AtomicU16] = &[];
static ALLOCATED: AtomicU64 = AtomicU64::new(0);
pub const LOW_LIMIT: u64 = 0x10_0000; // first MiB stays reserved (AP trampoline, legacy)

pub fn is_ram(kind: u32) -> bool {
    matches!(kind, mt::LOADER_CODE | mt::LOADER_DATA | mt::BOOT_SERVICES_CODE | mt::BOOT_SERVICES_DATA
        | mt::RUNTIME_SERVICES_CODE | mt::RUNTIME_SERVICES_DATA | mt::CONVENTIONAL | mt::ACPI_RECLAIM | mt::ACPI_NVS | mt::PERSISTENT)
}

/// Copy the firmware memory map into kernel-owned storage.
/// # Safety: boot info memory map must be identity mapped.
pub unsafe fn import(info: &BootInfo) -> Result<(), &'static str> {
    let mut map = MAP.lock();
    let n = info.descriptor_count();
    if n > MAX_RANGES { return Err("memory map has too many descriptors"); }
    for i in 0..n {
        let d = info.descriptor(i, 0).ok_or("descriptor")?;
        let end = d.pages.checked_mul(PAGE).and_then(|b| d.physical.checked_add(b)).ok_or("descriptor overflow")?;
        if d.physical % PAGE != 0 { return Err("unaligned descriptor"); }
        let c = map.count; map.ranges[c] = Range { start: d.physical, end, kind: d.kind, next_free: d.physical.max(LOW_LIMIT) };
        map.count += 1;
    }
    // Sort by address (insertion sort; n is small) and reject overlaps among RAM.
    let c = map.count;
    for i in 1..c { let mut j = i; while j > 0 && map.ranges[j - 1].start > map.ranges[j].start { map.ranges.swap(j - 1, j); j -= 1; } }
    if !hkos_kernel::firmware_map::disjoint_ram(map.ranges[..c].iter().map(|r| (r.start,r.end,is_ram(r.kind)))) {
        return Err("invalid or overlapping physical memory descriptors");
    }
    Ok(())
}

/// Find a conventional page below 1 MiB (for the AP real-mode trampoline).
pub fn find_low_page() -> Option<u64> {
    let map = MAP.lock();
    for r in &map.ranges[..map.count] {
        if r.kind == mt::CONVENTIONAL {
            let s = r.start.max(0x1000);
            if s + PAGE <= r.end.min(LOW_LIMIT) { return Some(s); }
        }
    }
    None
}

/// Early contiguous allocation from conventional memory above 1 MiB. Pages are zeroed.
pub fn early_alloc(pages: u64) -> Option<u64> {
    let mut map = MAP.lock();
    let c = map.count;
    for r in &mut map.ranges[..c] {
        if r.kind != mt::CONVENTIONAL || r.next_free >= r.end { continue; }
        if r.end - r.next_free >= pages * PAGE {
            let p = r.next_free; r.next_free += pages * PAGE;
            unsafe { core::ptr::write_bytes(phys_ptr::<u8>(p), 0, (pages * PAGE) as usize); }
            return Some(p);
        }
    }
    None
}

/// Create the buddy allocator over every conventional and boot-services range.
/// Must run after the kernel's own page tables are active.
pub fn init_buddy() -> Result<(u64, u64), &'static str> {
    let max_pfn = {
        let map = MAP.lock();
        map.ranges[..map.count].iter().filter(|r| matches!(r.kind, mt::CONVENTIONAL | mt::BOOT_SERVICES_CODE | mt::BOOT_SERVICES_DATA))
            .map(|r| r.end / PAGE).max().ok_or("no usable memory")?
    };
    let n = max_pfn as usize;
    let bytes = n * (1 + 4 + 4 + 2);
    let pages = (bytes as u64).div_ceil(PAGE);
    let meta = early_alloc(pages).ok_or("no room for frame metadata")?;
    let base = phys_ptr::<u8>(meta);
    let (state, next, prev, refs) = unsafe {
        let next = core::slice::from_raw_parts_mut(base.cast::<u32>(), n);
        let prev = core::slice::from_raw_parts_mut(base.add(n * 4).cast::<u32>(), n);
        let refs = core::slice::from_raw_parts(base.add(n * 8).cast::<AtomicU16>(), n);
        let state = core::slice::from_raw_parts_mut(base.add(n * 10), n);
        (state, next, prev, refs)
    };
    unsafe { *core::ptr::addr_of_mut!(REFS) = refs; }
    let mut core = BuddyCore::new(state, next, prev).ok_or("buddy metadata")?;
    let map = MAP.lock();
    for r in &map.ranges[..map.count] {
        let start = match r.kind { mt::CONVENTIONAL => r.next_free, mt::BOOT_SERVICES_CODE | mt::BOOT_SERVICES_DATA => r.start.max(LOW_LIMIT), _ => continue };
        if start >= r.end { continue; }
        if !core.add_range(start / PAGE, (r.end - start) / PAGE) { return Err("buddy range rejected"); }
    }
    let result = (core.free_pages(), core.total_pages());
    *BUDDY.lock() = Some(core);
    Ok(result)
}

fn refs() -> &'static [AtomicU16] { unsafe { *core::ptr::addr_of!(REFS) } }

/// NUMA memory ranges as PFN `[lo, hi)` with their node; empty without an SRAT.
const MAX_NUMA_RANGES: usize = 64;
static NUMA: SpinLock<([(u64, u64, u32); MAX_NUMA_RANGES], usize)> = SpinLock::new(([(0, 0, 0); MAX_NUMA_RANGES], 0));
pub static NUMA_LOCAL: AtomicU64 = AtomicU64::new(0);
pub static NUMA_REMOTE: AtomicU64 = AtomicU64::new(0);

/// Record which physical ranges belong to which NUMA node (called once the SRAT is parsed).
pub fn set_numa(srat: &hkos_kernel::srat::Srat) {
    let mut n = NUMA.lock();
    let mut c = 0;
    for m in srat.memory.iter().filter(|m| !m.hotplug) {
        if c == MAX_NUMA_RANGES { break; }
        n.0[c] = (m.base.div_ceil(PAGE), (m.base.saturating_add(m.length)) / PAGE, m.node); c += 1;
    }
    n.1 = if srat.nodes() > 1 { c } else { 0 };
}
pub fn numa_enabled() -> bool { NUMA.lock().1 > 0 }

fn current_node() -> Option<u32> {
    if !crate::arch::percpu::ready() { return None; }
    crate::arch::percpu::get(crate::arch::percpu::index()).map(|c| crate::acpi::node_of_apic(c.apic_id))
}

/// Take a block from `node`'s memory only.
fn alloc_node_pfn(b: &mut BuddyCore<'static>, order: u8, node: u32) -> Option<u64> {
    let n = NUMA.lock();
    for &(lo, hi, nd) in &n.0[..n.1] {
        if nd == node { if let Some(p) = b.alloc_in(order, lo, hi, 256) { return Some(p); } }
    }
    None
}

/// Allocate zeroed frames from a specific NUMA node; `None` if that node has none free.
pub fn alloc_on_node(order: u8, node: u32) -> Option<u64> {
    let pfn = { let mut b = BUDDY.lock(); alloc_node_pfn(b.as_mut()?, order, node)? };
    Some(finish_alloc(pfn, order))
}

/// Allocate zeroed frames, preferring memory on the calling CPU's NUMA node.
pub fn alloc_order(order: u8) -> Option<u64> {
    let node = if numa_enabled() { current_node() } else { None };
    let pfn = {
        let mut b = BUDDY.lock();
        match b.as_mut() {
            Some(b) => match node.and_then(|nd| alloc_node_pfn(b, order, nd)) {
                Some(p) => { NUMA_LOCAL.fetch_add(1, Ordering::Relaxed); p }
                None => { let p = b.alloc(order)?; if node.is_some() { NUMA_REMOTE.fetch_add(1, Ordering::Relaxed); } p }
            },
            None => { drop(b); return early_alloc(1u64 << order); }
        }
    };
    Some(finish_alloc(pfn, order))
}
fn finish_alloc(pfn: u64, order: u8) -> u64 {
    let phys = pfn * PAGE;
    unsafe { core::ptr::write_bytes(phys_ptr::<u8>(phys), 0, (PAGE << order) as usize); }
    if let Some(r) = refs().get(pfn as usize) { r.store(1, Ordering::Relaxed); }
    ALLOCATED.fetch_add(1 << order, Ordering::Relaxed);
    phys
}
/// Allocate one zeroed frame.
pub fn alloc() -> Option<u64> { alloc_order(0) }

pub fn free_order(phys: u64, order: u8) {
    let mut b = BUDDY.lock();
    if let Some(b) = b.as_mut() {
        if b.free(phys / PAGE, order) { ALLOCATED.fetch_sub(1 << order, Ordering::Relaxed); }
        else { crate::rawprintln!("HKOS_FRAME_FREE_REJECTED phys={:#x} order={}", phys, order); }
    }
}
pub fn free(phys: u64) { free_order(phys, 0) }

/// Reference counting for shareable (copy-on-write) user frames.
pub fn ref_inc(phys: u64) { if let Some(r) = refs().get((phys / PAGE) as usize) { r.fetch_add(1, Ordering::AcqRel); } }
pub fn ref_count(phys: u64) -> u16 { refs().get((phys / PAGE) as usize).map(|r| r.load(Ordering::Acquire)).unwrap_or(0) }
/// Convert a privately owned contiguous 2 MiB block into 512 independently
/// reference-counted frames during huge-page demotion. The allocation itself
/// is unchanged; subsequent releases free the individual frames.
pub fn split_huge_refs(phys: u64) -> bool {
    if phys % paging::HUGE_2M != 0 || ref_count(phys) != 1 { return false; }
    let first = (phys / PAGE) as usize;
    let Some(r) = refs().get(first..first + paging::HUGE_PAGES) else { return false; };
    let mut b = BUDDY.lock();
    if !b.as_mut().is_some_and(|b| b.split_allocated_to_pages(phys / PAGE, 9)) { return false; }
    for p in r { p.store(1, Ordering::Release); }
    true
}
/// Drop a reference; frees the frame when the count reaches zero.
pub fn release(phys: u64) {
    if let Some(r) = refs().get((phys / PAGE) as usize) {
        if r.fetch_sub(1, Ordering::AcqRel) == 1 { free(phys); }
    }
}

pub struct Stats { pub free: u64, pub total: u64, pub blocks: [u32; hkos_kernel::buddy::MAX_ORDER as usize + 1] }
pub fn stats() -> Stats {
    let b = BUDDY.lock();
    match b.as_ref() { Some(b) => Stats { free: b.free_pages(), total: b.total_pages(), blocks: b.free_blocks() }, None => Stats { free: 0, total: 0, blocks: [0; hkos_kernel::buddy::MAX_ORDER as usize + 1] } }
}
