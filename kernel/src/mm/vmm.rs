// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Per-process user address spaces: VMAs, demand paging, file mappings,
//! compressed swap, copy-on-write, quotas, safe user copies and teardown.
use super::{frame, paging::{self, MapError}, phys_ptr, is_user_range, PAGE, USER_BASE, USER_END};
use alloc::{collections::BTreeMap, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering};

pub static HUGE_PROMOTED: AtomicU64 = AtomicU64::new(0);
pub static HUGE_DEMOTED: AtomicU64 = AtomicU64::new(0);
pub fn huge_stats() -> (u64, u64) { (HUGE_PROMOTED.load(Ordering::Relaxed), HUGE_DEMOTED.load(Ordering::Relaxed)) }
fn single_thread() -> bool {
    crate::process::current().is_none_or(|p| p.threads.lock().len() == 1)
}

pub const PROT_R: u8 = 1; pub const PROT_W: u8 = 2; pub const PROT_X: u8 = 4;
pub const USER_STACK_TOP: u64 = 0x0000_7FFF_FFF0_0000;
pub const USER_STACK_SIZE: u64 = 1 << 20;
pub const MMAP_BASE: u64 = 0x0000_1000_0000_0000;
pub const DEFAULT_QUOTA_PAGES: u64 = 524288; // 2 GiB of committed virtual memory per process

#[derive(Clone, Copy, Debug)]
pub struct FileMap { pub id: u64, pub offset: u64 }
#[derive(Clone, Copy, Debug)]
/// `shared`: MAP_SHARED. Its pages live in the global shared-page table keyed by (object, page), so
/// every mapping of the same object (a file, or an anonymous object inherited over fork) uses the
/// same physical frames and sees every write at once. Shared pages are never copy-on-write or swapped.
pub struct Vma { pub start: u64, pub end: u64, pub prot: u8, pub file: Option<FileMap>, pub shared: u8 }
/// `Vma::shared`: 0 private, 1 shared file (id = page-cache id), 2 shared anonymous (id = object number).
pub const SHARED_FILE: u8 = 1; pub const SHARED_ANON: u8 = 2;
static NEXT_ANON: AtomicU64 = AtomicU64::new(1);
type SharedKey = (u8, u64, u64);
static SHARED: crate::sync::SpinLock<BTreeMap<SharedKey, u64>> = crate::sync::SpinLock::new(BTreeMap::new());
fn shared_key(v: &Vma, va: u64) -> Option<SharedKey> { if v.shared == 0 { return None; } let f = v.file?; Some((v.shared, f.id, (va - v.start + f.offset) / PAGE)) }
/// Drop one mapping's reference to a shared frame; the table forgets the frame with its last user.
fn shared_release(key: SharedKey, phys: u64) {
    let mut t = SHARED.lock();
    if frame::ref_count(phys) <= 1 && t.get(&key) == Some(&phys) { t.remove(&key); }
    frame::release(phys);
}
pub fn shared_pages() -> usize { SHARED.lock().len() }

/// Register preallocated physical frames under a `SHARED_ANON` object ID for native SHM.
pub fn register_shared_shm(frames: &[u64]) -> u64 {
    let id = NEXT_ANON.fetch_add(1, Ordering::Relaxed);
    let mut t = SHARED.lock();
    for (p, &phys) in frames.iter().enumerate() {
        frame::ref_inc(phys);
        t.insert((SHARED_ANON, id, p as u64), phys);
    }
    id
}

/// Remove a native SHM object's backing entries from `SHARED` when its last handle drops.
pub fn unregister_shared_shm(id: u64, pages: usize) {
    let mut t = SHARED.lock();
    for p in 0..pages {
        if let Some(phys) = t.remove(&(SHARED_ANON, id, p as u64)) {
            frame::release(phys);
        }
    }
}

pub struct AddressSpace {
    pub root: u64, pub vmas: BTreeMap<u64, Vma>, pub resident: u64, pub mmap_next: u64,
    pub reserved: u64, pub quota_pages: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Fault { NoVma, Protection, OutOfMemory, Io }

fn pte_flags(prot: u8) -> u64 {
    paging::U | if prot & PROT_W != 0 { paging::W } else { 0 } | if prot & PROT_X == 0 { paging::nx_flag() } else { 0 }
}

impl AddressSpace {
    pub fn new() -> Option<Self> {
        Some(Self { root: paging::new_user_root()?, vmas: BTreeMap::new(), resident: 0, mmap_next: MMAP_BASE,
            reserved: 0, quota_pages: DEFAULT_QUOTA_PAGES })
    }
    pub fn find(&self, addr: u64) -> Option<Vma> {
        self.vmas.range(..=addr).next_back().map(|(_, v)| *v).filter(|v| addr < v.end)
    }
    fn overlaps(&self, start: u64, end: u64) -> bool {
        if let Some((_, v)) = self.vmas.range(..end).next_back() { if v.end > start { return true; } }
        false
    }
    fn add(&mut self, start: u64, len: u64, prot: u8, file: Option<FileMap>) -> Result<(), i64> {
        if start % PAGE != 0 || len == 0 || !is_user_range(start, len) { return Err(crate::syscall::EINVAL); }
        let end = super::align_up(start.checked_add(len).ok_or(crate::syscall::EINVAL)?, PAGE);
        if self.overlaps(start, end) { return Err(crate::syscall::EEXIST); }
        let pages = (end - start) / PAGE;
        if prot != 0 {
            if self.reserved.saturating_add(pages) > self.quota_pages { return Err(crate::syscall::ENOMEM); }
            self.reserved += pages;
        }
        self.vmas.insert(start, Vma { start, end, prot, file, shared: 0 });
        crate::mm::pressure::update(); Ok(())
    }
    pub fn add_vma(&mut self, start: u64, len: u64, prot: u8) -> Result<(), i64> { self.add(start, len, prot, None) }
    pub fn add_file_vma(&mut self, start: u64, len: u64, prot: u8, id: u64, offset: u64) -> Result<(), i64> {
        if offset % PAGE != 0 { return Err(crate::syscall::EINVAL); }
        self.add(start, len, prot, Some(FileMap { id, offset }))
    }
    /// MAP_SHARED region: of file `file` = (page-cache id, offset), or a new anonymous object.
    pub fn add_shared_vma(&mut self, start: u64, len: u64, prot: u8, file: Option<(u64, u64)>) -> Result<(), i64> {
        let (fm, kind) = match file { Some((id, off)) => { if off % PAGE != 0 { return Err(crate::syscall::EINVAL); } (FileMap { id, offset: off }, SHARED_FILE) }
            None => (FileMap { id: NEXT_ANON.fetch_add(1, Ordering::Relaxed), offset: 0 }, SHARED_ANON) };
        self.add(start, len, prot, Some(fm))?;
        if let Some(v) = self.vmas.get_mut(&start) { v.shared = kind; }
        Ok(())
    }
    /// Map an existing native SHM object (`id` from `register_shared_shm`) into this address space.
    pub fn add_shared_shm_vma(&mut self, start: u64, len: u64, prot: u8, id: u64, offset: u64) -> Result<(), i64> {
        if offset % PAGE != 0 { return Err(crate::syscall::EINVAL); }
        self.add(start, len, prot, Some(FileMap { id, offset }))?;
        if let Some(v) = self.vmas.get_mut(&start) { v.shared = SHARED_ANON; }
        Ok(())
    }
    pub fn set_quota(&mut self, pages: u64) -> Result<(), i64> {
        if pages < self.reserved || pages > self.quota_pages { return Err(crate::syscall::EPERM); }
        self.quota_pages = pages; Ok(())
    }
    /// Choose a free region for an anonymous mapping.
    pub fn find_free(&mut self, len: u64) -> Option<u64> {
        let len = super::align_up(len, PAGE);
        let limit = USER_STACK_TOP - USER_STACK_SIZE - PAGE;
        let mut cand = self.mmap_next;
        let mut wrapped = false;
        loop {
            if cand.checked_add(len).is_none_or(|e| e > limit) {
                if wrapped { return None; }
                cand = MMAP_BASE;
                wrapped = true;
                if cand.checked_add(len).is_none_or(|e| e > limit) { return None; }
            }
            match self.vmas.range(..cand + len).next_back() {
                Some((_, v)) if v.end > cand => cand = super::align_up(v.end + PAGE, PAGE),
                _ => { self.mmap_next = cand + len + PAGE; return Some(cand); }
            }
        }
    }
    fn demote_for_page(&mut self, va: u64) -> bool {
        if !paging::entry(self.root, va).is_some_and(|e| e & paging::PS != 0) { return true; }
        let Some(phys) = paging::demote_2m(self.root, va) else { return false; };
        if !frame::split_huge_refs(phys) { return false; }
        if single_thread() { crate::arch::smp::shootdown(); } else { crate::arch::cpu::flush_tlb(); }
        HUGE_DEMOTED.fetch_add(1, Ordering::Relaxed); true
    }
    /// Promote a fully resident, private anonymous 2 MiB region. Failure simply
    /// leaves the correct 4 KiB mappings in place.
    fn try_promote(&mut self, va: u64) {
        let base = super::align_down(va, paging::HUGE_2M);
        let Some(v) = self.find(base) else { return; };
        if v.file.is_some() || v.start > base || v.end < base + paging::HUGE_2M || !paging::huge_2m_ready(self.root, base) { return; }
        // A single-threaded process cannot create another thread while this fault
        // is in the kernel, so other CPUs can always service the TLB IPI.
        if !single_thread() { return; }
        let mut old = Vec::with_capacity(paging::HUGE_PAGES);
        for i in 0..paging::HUGE_PAGES {
            let Some(e) = paging::entry(self.root, base + i as u64 * PAGE) else { return; };
            let phys = e & paging::ADDR;
            if frame::ref_count(phys) != 1 { return; }
            old.push(phys);
        }
        let Some(huge) = frame::alloc_order(9) else { return; };
        for (i, phys) in old.iter().enumerate() {
            unsafe { core::ptr::copy_nonoverlapping(super::phys_ptr::<u8>(*phys), super::phys_ptr::<u8>(huge + i as u64 * PAGE), PAGE as usize); }
        }
        let Some((pt, _)) = paging::promote_2m(self.root, base, huge, pte_flags(v.prot)) else { frame::free_order(huge, 9); return; };
        crate::arch::smp::shootdown();
        for phys in old { frame::release(phys); }
        frame::free(pt);
        if HUGE_PROMOTED.fetch_add(1, Ordering::Relaxed) == 0 { crate::kprintln!("HKOS_HUGE_2M_PROMOTED"); }
    }
    /// Reclaim one clean file page or swap one writable anonymous page. The faulting page is
    /// never selected, guaranteeing forward progress when only one process remains.
    fn reclaim_one(&mut self, exclude: u64) -> bool {
        for v in self.vmas.values().copied().filter(|v| v.shared == 0).collect::<Vec<_>>() {
            let mut va = v.start;
            while va < v.end {
                if va != exclude {
                    if paging::entry(self.root, va).is_some_and(|e| e & paging::PS != 0) && !single_thread() { return false; }
                    if !self.demote_for_page(va) { return false; }
                    if let Some(e) = paging::entry(self.root, va) {
                        let phys = e & paging::ADDR;
                        if v.file.is_some() {
                            if self.writeback_page(&v, va, e).is_err() { va += PAGE; continue; }
                            paging::unmap(self.root, va); frame::release(phys); self.resident -= 1;
                            crate::mm::pressure::RECLAIMED.fetch_add(1, core::sync::atomic::Ordering::Relaxed); return true;
                        }
                        if v.prot & PROT_W != 0 {
                            let data = unsafe { core::slice::from_raw_parts(super::phys_ptr::<u8>(phys), PAGE as usize) };
                            if crate::mm::swap::out(self.root, va, data) {
                                paging::unmap(self.root, va); frame::release(phys); self.resident -= 1;
                                crate::mm::pressure::RECLAIMED.fetch_add(1, core::sync::atomic::Ordering::Relaxed); return true;
                            }
                        }
                    }
                }
                va += PAGE;
            }
        }
        false
    }
    fn alloc_for_fault(&mut self, va: u64) -> Option<u64> {
        frame::alloc().or_else(|| { if self.reclaim_one(va) { frame::alloc() } else { None } })
    }
    /// Resolve a user page fault. `write`/`exec` describe the access.
    pub fn handle_fault(&mut self, addr: u64, write: bool, exec: bool) -> Result<(), Fault> {
        let va = super::align_down(addr, PAGE);
        let vma = self.find(addr).ok_or(Fault::NoVma)?;
        if (write && vma.prot & PROT_W == 0) || (exec && vma.prot & PROT_X == 0) || (!write && !exec && vma.prot & PROT_R == 0 && vma.prot & PROT_X == 0) {
            return Err(Fault::Protection);
        }
        match paging::entry(self.root, va) {
            None if vma.shared != 0 => {
                let key = shared_key(&vma, va).ok_or(Fault::Io)?;
                let mut t = SHARED.lock();
                let (f, fresh) = match t.get(&key) { Some(&f) => { frame::ref_inc(f); (f, false) } None => {
                    let f = frame::alloc().ok_or(Fault::OutOfMemory)?;
                    if key.0 == SHARED_FILE {
                        let Some(data) = crate::mm::page_cache::read(key.1, key.2) else { frame::release(f); return Err(Fault::Io); };
                        unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), phys_ptr::<u8>(f), PAGE as usize); }
                    }
                    t.insert(key, f); (f, true) } };
                if paging::map(self.root, va, f, pte_flags(vma.prot)).is_err() {
                    if fresh { t.remove(&key); }
                    drop(t); frame::release(f); return Err(Fault::OutOfMemory);
                }
                drop(t); self.resident += 1; crate::mm::pressure::update(); Ok(())
            }
            None => {
                let f = self.alloc_for_fault(va).ok_or(Fault::OutOfMemory)?;
                let loaded = if let Some(data) = crate::mm::swap::swap_in(self.root, va) {
                    if data.len() != PAGE as usize { frame::release(f); return Err(Fault::Io); }
                    unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), phys_ptr::<u8>(f), PAGE as usize); } true
                } else if let Some(file) = vma.file {
                    let page = (va - vma.start + file.offset) / PAGE;
                    let Some(data) = crate::mm::page_cache::read(file.id, page) else { frame::release(f); return Err(Fault::Io); };
                    unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), phys_ptr::<u8>(f), PAGE as usize); } true
                } else { false };
                let _ = loaded;
                if paging::map(self.root, va, f, pte_flags(vma.prot)).is_err() {
                    if loaded && vma.file.is_none() { let data = unsafe { core::slice::from_raw_parts(phys_ptr::<u8>(f), PAGE as usize) }; let _ = crate::mm::swap::out(self.root, va, data); }
                    frame::release(f); return Err(Fault::OutOfMemory);
                }
                self.resident += 1; self.try_promote(va); crate::mm::pressure::update(); Ok(())
            }
            Some(e) if write && e & paging::COW != 0 => {
                let old = e & paging::ADDR;
                if frame::ref_count(old) == 1 {
                    paging::set_entry(self.root, va, (e & !paging::COW) | paging::W).map_err(|_| Fault::OutOfMemory)?;
                } else {
                    let f = self.alloc_for_fault(va).ok_or(Fault::OutOfMemory)?;
                    unsafe { core::ptr::copy_nonoverlapping(phys_ptr::<u8>(old), phys_ptr::<u8>(f), PAGE as usize); }
                    if paging::set_entry(self.root, va, f | (e & !(paging::ADDR | paging::COW)) | paging::W).is_err() { frame::release(f); return Err(Fault::OutOfMemory); }
                    frame::release(old);
                }
                unsafe { crate::arch::cpu::invlpg(va); } Ok(())
            }
            Some(e) if write && e & paging::W == 0 => Err(Fault::Protection),
            Some(_) => Ok(()),
        }
    }
    fn user_phys(&mut self, addr: u64, write: bool) -> Option<u64> {
        let va = super::align_down(addr, PAGE); let vma = self.find(addr)?;
        if write && vma.prot & PROT_W == 0 { return None; }
        let need = match paging::entry(self.root, va) { None => true, Some(e) => write && e & paging::W == 0 };
        if need { self.handle_fault(addr, write, false).ok()?; }
        paging::translate(self.root, addr)
    }
    pub fn copy_in(&mut self, addr: u64, out: &mut [u8]) -> bool {
        if !is_user_range(addr, out.len() as u64) { return false; }
        let mut done = 0usize;
        while done < out.len() {
            let a = addr + done as u64; let n = ((PAGE - (a % PAGE)) as usize).min(out.len() - done);
            let Some(p) = self.user_phys(a, false) else { return false; };
            unsafe { core::ptr::copy_nonoverlapping(phys_ptr::<u8>(p), out[done..].as_mut_ptr(), n); } done += n;
        } true
    }
    pub fn copy_out(&mut self, addr: u64, data: &[u8]) -> bool {
        if !is_user_range(addr, data.len() as u64) { return false; }
        let mut done = 0usize;
        while done < data.len() {
            let a = addr + done as u64; let n = ((PAGE - (a % PAGE)) as usize).min(data.len() - done);
            let Some(p) = self.user_phys(a, true) else { return false; };
            unsafe { core::ptr::copy_nonoverlapping(data[done..].as_ptr(), phys_ptr::<u8>(p), n); } done += n;
        } true
    }
    /// Atomic owner-death transition against concurrent user-space futex operations.
    pub fn robust_owner_died(&mut self, addr: u64, tid: u32, pending: bool) -> Option<bool> {
        if addr % 4 != 0 || !is_user_range(addr, 4) || tid > 0x3fff_ffff { return None; }
        let phys = self.user_phys(addr, true)?;
        let word = unsafe { &*phys_ptr::<core::sync::atomic::AtomicU32>(phys) };
        let mut old = word.load(Ordering::Acquire);
        for _ in 0..64 {
            // A pending non-PI unlock may have cleared ownership before waking.
            if pending && old & 0x3fff_ffff == 0 { return Some(true); }
            if old & 0x3fff_ffff != tid { return None; }
            let new = (old & 0x8000_0000) | 0x4000_0000;
            match word.compare_exchange(old, new, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => return Some(old & 0x8000_0000 != 0),
                Err(actual) => old = actual,
            }
        }
        None
    }
    pub fn read_u32(&mut self, addr: u64) -> Option<u32> { let mut b = [0u8; 4]; if addr % 4 == 0 && self.copy_in(addr, &mut b) { Some(u32::from_le_bytes(b)) } else { None } }
    fn writeback_page(&self, v: &Vma, va: u64, e: u64) -> Result<(), i64> {
        let Some(file) = v.file else { return Ok(()); }; if v.prot & PROT_W == 0 || v.shared == SHARED_ANON { return Ok(()); }
        let page = (va - v.start).checked_add(file.offset).ok_or(crate::syscall::EINVAL)? / PAGE;
        let data = unsafe { core::slice::from_raw_parts(phys_ptr::<u8>(e & paging::ADDR), PAGE as usize) };
        crate::mm::page_cache::write(file.id, page, data).map_err(|e| e.errno())
    }
/// Reclaim empty user-half L1/L2/L3 page-table frames covered by `[start, end)`.
/// Returns the physical addresses of emptied table pages after unlinking them;
/// the caller must flush TLBs before calling `frame::free`.
fn prune_empty_user_tables(root: u64, start: u64, end: u64) -> Vec<u64> {
    #[inline]
    fn table(phys: u64) -> &'static mut [u64; 512] {
        unsafe { &mut *phys_ptr::<[u64; 512]>(phys) }
    }
    #[inline]
    fn is_empty(phys: u64) -> bool {
        table(phys).iter().all(|e| *e & paging::P == 0)
    }

    let mut freed = Vec::new();
    let end = end.min(USER_END);
    if start >= end { return freed; }

    const GIB: u64 = 1 << 30;
    const SLOT_512G: u64 = 1 << 39;

    // 1. Prune empty L1 PT pages (2 MiB aligned).
    let mut va = super::align_down(start, paging::HUGE_2M);
    let end2 = super::align_up(end, paging::HUGE_2M).min(USER_END);
    while va < end2 {
        let i4 = ((va >> 39) & 511) as usize;
        let pml4_e = table(root)[i4];
        if pml4_e & paging::P != 0 && pml4_e & paging::PS == 0 {
            let pdpt = pml4_e & paging::ADDR;
            let pdpt_e = table(pdpt)[((va >> 30) & 511) as usize];
            if pdpt_e & paging::P != 0 && pdpt_e & paging::PS == 0 {
                let pd = pdpt_e & paging::ADDR;
                let i2 = ((va >> 21) & 511) as usize;
                let pd_e = table(pd)[i2];
                if pd_e & paging::P != 0 && pd_e & paging::PS == 0 {
                    let pt = pd_e & paging::ADDR;
                    if is_empty(pt) {
                        table(pd)[i2] = 0;
                        freed.push(pt);
                    }
                }
            }
        }
        va = va.saturating_add(paging::HUGE_2M);
    }

    // 2. Prune empty L2 PD pages (1 GiB aligned).
    let mut va = super::align_down(start, GIB);
    let end3 = super::align_up(end, GIB).min(USER_END);
    while va < end3 {
        let i4 = ((va >> 39) & 511) as usize;
        let pml4_e = table(root)[i4];
        if pml4_e & paging::P != 0 && pml4_e & paging::PS == 0 {
            let pdpt = pml4_e & paging::ADDR;
            let i3 = ((va >> 30) & 511) as usize;
            let pdpt_e = table(pdpt)[i3];
            if pdpt_e & paging::P != 0 && pdpt_e & paging::PS == 0 {
                let pd = pdpt_e & paging::ADDR;
                if is_empty(pd) {
                    table(pdpt)[i3] = 0;
                    freed.push(pd);
                }
            }
        }
        va = va.saturating_add(GIB);
    }

    // 3. Prune empty L3 PDPT pages (512 GiB aligned, user half only).
    let mut va = super::align_down(start, SLOT_512G);
    let end4 = super::align_up(end, SLOT_512G).min(USER_END);
    while va < end4 {
        let i4 = ((va >> 39) & 511) as usize;
        if i4 < 256 {
            let pml4_e = table(root)[i4];
            if pml4_e & paging::P != 0 && pml4_e & paging::PS == 0 {
                let pdpt = pml4_e & paging::ADDR;
                if is_empty(pdpt) {
                    table(root)[i4] = 0;
                    freed.push(pdpt);
                }
            }
        }
        va = va.saturating_add(SLOT_512G);
    }

    freed
}

    /// Remove mappings in [start, start+len), writing back writable file pages.
    pub fn unmap(&mut self, start: u64, len: u64) -> Result<bool, i64> {
        if start % PAGE != 0 || len == 0 || !is_user_range(start, len) { return Err(crate::syscall::EINVAL); }
        let end = super::align_up(start + len, PAGE);
        let keys: Vec<u64> = self.vmas.range(..end).filter(|(_, v)| v.end > start).map(|(k, _)| *k).collect();
        // Complete fallible preparation before removing any VMA or releasing pages.
        for k in &keys {
            let v = self.vmas[k]; let mut va = v.start.max(start);
            while va < v.end.min(end) {
                if !self.demote_for_page(va) { return Err(crate::syscall::ENOMEM); }
                if let Some(e) = paging::entry(self.root, va) { self.writeback_page(&v, va, e)?; }
                va += PAGE;
            }
        }
        crate::mm::page_cache::sync().map_err(|e| e.errno())?;
        let mut any = false;
        for k in keys {
            let v = self.vmas.remove(&k).unwrap();
            if v.start < start { self.vmas.insert(v.start, Vma { start: v.start, end: start, ..v }); }
            if v.end > end { self.vmas.insert(end, Vma { start: end, end: v.end, file: v.file.map(|f| FileMap { id: f.id, offset: f.offset + end - v.start }), ..v }); }
            let (a, b) = (v.start.max(start), v.end.min(end));
            if v.prot != 0 { self.reserved = self.reserved.saturating_sub((b - a) / PAGE); }
            let mut va = a;
            while va < b {
                crate::mm::swap::discard(self.root, va);
                if let Some(e) = paging::unmap(self.root, va) {
                    match shared_key(&v, va) { Some(k) => shared_release(k, e & paging::ADDR), None => frame::release(e & paging::ADDR) }
                    self.resident -= 1; any = true;
                }
                va += PAGE;
            }
        }
        let pruned = Self::prune_empty_user_tables(self.root, start, end);
        if any || !pruned.is_empty() {
            crate::arch::smp::shootdown();
            for pt in pruned { frame::free(pt); }
        }
        crate::mm::pressure::update(); Ok(any)
    }
    /// Change protection of [start, start+len) (mprotect). Every page must be inside a VMA.
    /// W^X stays enforced by the caller. Present pages are updated in place; COW pages stay COW.
    pub fn protect(&mut self, start: u64, len: u64, prot: u8) -> Result<(), i64> {
        if start % PAGE != 0 || len == 0 || !is_user_range(start, len) { return Err(crate::syscall::EINVAL); }
        let end = super::align_up(start + len, PAGE);
        // Must be fully covered (Linux returns ENOMEM for holes).
        let mut cur = start;
        for (_, v) in self.vmas.range(..end) { if v.end <= cur { continue; } if v.start > cur { break; } cur = v.end; if cur >= end { break; } }
        if cur < end { return Err(crate::syscall::ENOMEM); }
        let mut va = start;
        while va < end { if !self.demote_for_page(va) { return Err(crate::syscall::ENOMEM); } va += PAGE; }
        let keys: Vec<u64> = self.vmas.range(..end).filter(|(_, v)| v.end > start).map(|(k, _)| *k).collect();
        for k in keys {
            let v = self.vmas.remove(&k).unwrap();
            let fm = |at: u64| v.file.map(|f| FileMap { id: f.id, offset: f.offset + at - v.start });
            if v.start < start { self.vmas.insert(v.start, Vma { end: start, ..v }); }
            if v.end > end { self.vmas.insert(end, Vma { start: end, file: fm(end), ..v }); }
            let (a, b) = (v.start.max(start), v.end.min(end));
            self.vmas.insert(a, Vma { start: a, end: b, prot, file: fm(a), shared: v.shared });
        }
        let mut va = start;
        while va < end {
            if let Some(e) = paging::entry(self.root, va) {
                let mut n = e & !(paging::W | paging::NX);
                if prot & PROT_W != 0 && e & paging::COW == 0 { n |= paging::W; }
                if prot & PROT_X == 0 { n |= paging::nx_flag(); }
                let _ = paging::set_entry(self.root, va, n);
            }
            va += PAGE;
        }
        crate::arch::smp::shootdown(); Ok(())
    }
    pub fn sync(&mut self, start: u64, len: u64) -> Result<usize, i64> {
        if start % PAGE != 0 || len == 0 || !is_user_range(start, len) { return Err(crate::syscall::EINVAL); }
        let end = super::align_up(start + len, PAGE); let mut n = 0;
        for v in self.vmas.values().filter(|v| v.file.is_some() && v.end > start && v.start < end).copied().collect::<Vec<_>>() {
            let mut va = v.start.max(start);
            while va < v.end.min(end) {
                if let Some(e) = paging::entry(self.root, va) { self.writeback_page(&v, va, e)?; n += 1; } va += PAGE;
            }
        }
        crate::mm::page_cache::sync().map_err(|e| e.errno())?; Ok(n)
    }
    /// Duplicate for fork: private writable pages become shared copy-on-write; swap slots are copied.
    pub fn fork(&mut self) -> Option<AddressSpace> {
        let regions: Vec<Vma> = self.vmas.values().copied().collect();
        for v in regions {
            let mut va = v.start;
            while va < v.end {
                if !self.demote_for_page(va) { return None; }
                va += PAGE;
            }
        }
        let mut child = AddressSpace::new()?;
        child.vmas = self.vmas.clone(); child.mmap_next = self.mmap_next; child.reserved = self.reserved; child.quota_pages = self.quota_pages;
        if !crate::mm::swap::clone_owner(self.root, child.root) { child.destroy(); return None; }
        for v in self.vmas.values() {
            let mut va = v.start;
            while va < v.end {
                if let Some(mut e) = paging::entry(self.root, va) {
                    let phys = e & paging::ADDR;
                    // Shared pages stay shared and writable in both; private ones become copy-on-write.
                    if v.shared == 0 && (e & paging::W != 0 || e & paging::COW != 0) { e = (e & !paging::W) | paging::COW; let _ = paging::set_entry(self.root, va, e); }
                    frame::ref_inc(phys);
                    if paging::set_entry(child.root, va, e).is_err() { frame::release(phys); child.destroy(); return None; }
                    child.resident += 1;
                }
                va += PAGE;
            }
        }
        crate::arch::cpu::flush_tlb(); Some(child)
    }
    /// Map an anonymous region eagerly and fill it with `data` (ELF segments).
    pub fn map_with_data(&mut self, start: u64, mem_size: u64, data: &[u8], prot: u8) -> Result<(), MapError> {
        let first = super::align_down(start, PAGE); let last = super::align_up(start + mem_size, PAGE); let mut va = first;
        while va < last {
            let f = frame::alloc().ok_or(MapError::OutOfMemory)?;
            let (s, e) = (va.max(start), (va + PAGE).min(start + data.len() as u64));
            if s < e { unsafe { core::ptr::copy_nonoverlapping(data[(s - start) as usize..].as_ptr(), phys_ptr::<u8>(f + (s - va)), (e - s) as usize); } }
            paging::map(self.root, va, f, pte_flags(prot))?; self.resident += 1; va += PAGE;
        } Ok(())
    }
    pub fn map_with_reader<F>(&mut self, start: u64, mem_size: u64, file_size: u64, prot: u8, mut read_at: F) -> Result<(), MapError>
    where
        F: FnMut(u64, &mut [u8]) -> Result<(), MapError>,
    {
        let first = super::align_down(start, PAGE); let last = super::align_up(start + mem_size, PAGE); let mut va = first;
        while va < last {
            let f = frame::alloc().ok_or(MapError::OutOfMemory)?;
            let (s, e) = (va.max(start), (va + PAGE).min(start + file_size));
            if s < e {
                let dst = unsafe { core::slice::from_raw_parts_mut(phys_ptr::<u8>(f + (s - va)), (e - s) as usize) };
                read_at(s - start, dst)?;
            }
            paging::map(self.root, va, f, pte_flags(prot))?; self.resident += 1; va += PAGE;
        }
        Ok(())
    }
    pub fn destroy(&mut self) {
        let keys: Vec<Vma> = self.vmas.values().copied().collect();
        for v in keys {
            if let Err(e) = self.unmap(v.start, v.end - v.start) {
                // Process exit cannot retain a dead address space indefinitely.
                // Report unsaved data, then explicitly discard its frames; ordinary
                // MUNMAP/MSYNC/reclaim never take this forced-teardown path.
                crate::kprintln!("HKOS_WRITEBACK_FAILED_ON_EXIT root={:#x} errno={}", self.root, e);
                let mut va = v.start;
                while va < v.end {
                    if let Some(entry) = paging::entry(self.root, va) {
                        if entry & paging::PS != 0 {
                            frame::free_order(entry & paging::ADDR, 9);
                            va = super::align_down(va, paging::HUGE_2M) + paging::HUGE_2M;
                            continue;
                        }
                        paging::unmap(self.root, va);
                        match shared_key(&v, va) { Some(k) => shared_release(k, entry & paging::ADDR), None => frame::release(entry & paging::ADDR) }
                    }
                    va += PAGE;
                }
            }
        }
        self.vmas.clear(); self.resident = 0; self.reserved = 0;
        crate::mm::swap::remove_owner(self.root);
        if self.root != 0 { paging::free_user_tables(self.root); self.root = 0; }
    }
}
pub fn in_user(addr: u64) -> bool { (USER_BASE..USER_END).contains(&addr) }
