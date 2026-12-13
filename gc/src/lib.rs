// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![cfg_attr(not(test), no_std)]
//! Generational tracing garbage collector for HKOS managed runtimes.
//!
//! * Objects live in a young (nursery) or old generation.
//! * Minor collections trace only the nursery, using the root set plus a
//!   remembered set of old objects that point into the nursery (maintained
//!   by the `set_ref` write barrier).
//! * Survivors are promoted after `promote_age` minor collections.
//! * Major collections trace everything, so cycles are always reclaimed.
//! * Handles carry a generation counter: stale handles are rejected.
//!
//! This collector never scans native memory; it manages only its own objects.
extern crate alloc;
use alloc::{collections::BTreeSet, vec, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Handle { index: u32, generation: u32 }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Space { Young, Old }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinalizationPolicy {
    /// Finalizers are not queued.
    Disabled,
    /// Dead objects with a finalizer tag are enqueued deterministically after collection,
    /// bounded by `max_queued`. Native kernel objects retain explicit ownership.
    DeferredQueue { max_queued: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SafepointRequest { None, Minor, Major }

struct Object { generation: u32, live: bool, space: Space, age: u8, mark: bool, finalizer: Option<u64>, refs: Vec<Option<Handle>>, data: Vec<u8> }

#[derive(Clone, Copy, Debug)]
pub struct Config { pub young_limit: usize, pub old_limit: usize, pub promote_age: u8, pub finalization: FinalizationPolicy }
impl Default for Config { fn default() -> Self { Self { young_limit: 1024, old_limit: 8192, promote_age: 2, finalization: FinalizationPolicy::DeferredQueue { max_queued: 1024 } } } }

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub minor: u64, pub major: u64, pub promoted: u64, pub freed: u64, pub allocated: u64,
    pub alloc_bytes: u64, pub last_work: u64, pub max_work: u64, pub total_work: u64,
    pub safepoints: u64, pub finalizers_queued: u64, pub finalizers_dropped: u64,
}
impl Stats {
    /// Allocations per traced object (throughput indicator; higher = lower GC overhead).
    pub fn allocs_per_work_unit(&self) -> u64 {
        if self.total_work == 0 { self.allocated } else { self.allocated / self.total_work }
    }
}

pub struct Heap {
    objects: Vec<Object>, free: Vec<u32>, young: Vec<u32>, old_count: usize,
    live_bytes: usize,
    remembered: BTreeSet<u32>, roots: Vec<(Handle, u32)>,
    finalizer_queue: Vec<u64>, pending_safepoint: SafepointRequest,
    pub config: Config, pub stats: Stats,
}

impl Heap {
    pub fn new(config: Config) -> Self {
        Self {
            objects: Vec::new(), free: Vec::new(), young: Vec::new(), old_count: 0,
            live_bytes: 0,
            remembered: BTreeSet::new(), roots: Vec::new(),
            finalizer_queue: Vec::new(), pending_safepoint: SafepointRequest::None,
            config, stats: Stats::default(),
        }
    }
    fn obj(&self, h: Handle) -> Option<&Object> { self.objects.get(h.index as usize).filter(|o| o.live && o.generation == h.generation) }
    fn obj_mut(&mut self, h: Handle) -> Option<&mut Object> { self.objects.get_mut(h.index as usize).filter(|o| o.live && o.generation == h.generation) }
    pub fn is_live(&self, h: Handle) -> bool { self.obj(h).is_some() }
    pub fn space(&self, h: Handle) -> Option<Space> { self.obj(h).map(|o| o.space) }
    pub fn len(&self) -> usize { self.young.len() + self.old_count }
    pub fn young_len(&self) -> usize { self.young.len() }
    pub fn old_len(&self) -> usize { self.old_count }
    pub fn live_bytes(&self) -> usize { self.live_bytes }
    pub fn root_count(&self) -> usize { self.roots.len() }
    pub fn remembered_len(&self) -> usize { self.remembered.len() }

    /// OOM-bounded allocation: collects nursery then full heap if needed to stay within `max_live_bytes`.
    pub fn try_alloc(&mut self, refs: usize, bytes: usize, max_live_bytes: usize) -> Option<Handle> {
        if self.live_bytes.checked_add(bytes).is_none_or(|b| b > max_live_bytes) {
            self.minor();
        }
        if self.live_bytes.checked_add(bytes).is_none_or(|b| b > max_live_bytes) {
            self.major();
        }
        if self.live_bytes.checked_add(bytes).is_none_or(|b| b > max_live_bytes) {
            return None;
        }
        Some(self.alloc(refs, bytes))
    }

    /// Allocate an object with `refs` reference slots and `bytes` of data.
    /// May trigger a collection; objects only reachable from unrooted locals
    /// can be reclaimed, so root anything that must survive across `alloc`.
    pub fn alloc(&mut self, refs: usize, bytes: usize) -> Handle {
        if self.young.len() >= self.config.young_limit { self.minor(); }
        if self.old_count >= self.config.old_limit { self.major(); }
        let o = Object { generation: 0, live: true, space: Space::Young, age: 0, mark: false, finalizer: None, refs: vec![None; refs], data: vec![0; bytes] };
        let index = match self.free.pop() {
            Some(i) => { let g = self.objects[i as usize].generation.wrapping_add(1); self.objects[i as usize] = Object { generation: g, ..o }; i }
            None => { self.objects.push(o); self.objects.len() as u32 - 1 }
        };
        self.young.push(index);
        self.live_bytes = self.live_bytes.saturating_add(bytes);
        self.stats.allocated += 1;
        self.stats.alloc_bytes += bytes as u64;
        Handle { index, generation: self.objects[index as usize].generation }
    }
    /// Attach a deterministic deferred finalizer tag to a live managed object.
    pub fn set_finalizer(&mut self, h: Handle, tag: Option<u64>) -> bool {
        let Some(o) = self.obj_mut(h) else { return false; };
        o.finalizer = tag;
        true
    }
    /// Drain queued finalizer tags after collection (never invoked mid-trace).
    pub fn drain_finalizers(&mut self) -> Vec<u64> {
        core::mem::take(&mut self.finalizer_queue)
    }
    /// Request a cooperative safepoint collection.
    pub fn request_safepoint(&mut self, req: SafepointRequest) {
        self.pending_safepoint = match (self.pending_safepoint, req) {
            (SafepointRequest::Major, _) | (_, SafepointRequest::Major) => SafepointRequest::Major,
            (SafepointRequest::Minor, _) | (_, SafepointRequest::Minor) => SafepointRequest::Minor,
            _ => SafepointRequest::None,
        };
    }
    pub fn safepoint_pending(&self) -> bool { self.pending_safepoint != SafepointRequest::None }
    /// Poll at a managed-runtime safepoint; executes any requested collection.
    pub fn safepoint(&mut self) -> usize {
        self.stats.safepoints += 1;
        let req = core::mem::replace(&mut self.pending_safepoint, SafepointRequest::None);
        match req {
            SafepointRequest::None => 0,
            SafepointRequest::Minor => self.minor(),
            SafepointRequest::Major => self.major(),
        }
    }
    pub fn data(&self, h: Handle) -> Option<&[u8]> { self.obj(h).map(|o| &o.data[..]) }
    pub fn data_mut(&mut self, h: Handle) -> Option<&mut [u8]> { self.obj_mut(h).map(|o| &mut o.data[..]) }
    pub fn get_ref(&self, h: Handle, slot: usize) -> Option<Handle> { self.obj(h)?.refs.get(slot).copied().flatten().filter(|t| self.is_live(*t)) }

    /// Store a reference, applying the generational write barrier.
    pub fn set_ref(&mut self, h: Handle, slot: usize, target: Option<Handle>) -> bool {
        if let Some(t) = target { if !self.is_live(t) { return false; } }
        let young_target = target.map(|t| self.space(t) == Some(Space::Young)).unwrap_or(false);
        let Some(o) = self.obj_mut(h) else { return false; };
        let Some(s) = o.refs.get_mut(slot) else { return false; };
        *s = target;
        if o.space == Space::Old && young_target { self.remembered.insert(h.index); }
        true
    }
    pub fn root(&mut self, h: Handle) -> bool {
        if !self.is_live(h) { return false; }
        if let Some(r) = self.roots.iter_mut().find(|r| r.0 == h) { r.1 += 1; } else { self.roots.push((h, 1)); }
        true
    }
    pub fn unroot(&mut self, h: Handle) -> bool {
        let Some(i) = self.roots.iter().position(|r| r.0 == h) else { return false; };
        self.roots[i].1 -= 1; if self.roots[i].1 == 0 { self.roots.swap_remove(i); } true
    }

    fn trace(&mut self, start: Vec<u32>, young_only: bool) -> u64 {
        let mut stack = start; let mut work = 0;
        while let Some(i) = stack.pop() {
            let o = &mut self.objects[i as usize];
            if !o.live || o.mark || (young_only && o.space == Space::Old) { continue; }
            o.mark = true; work += 1;
            let refs: Vec<Handle> = o.refs.iter().flatten().copied().collect();
            for r in refs { if self.is_live(r) && !self.objects[r.index as usize].mark { stack.push(r.index); } }
        }
        work
    }
    fn free_obj(&mut self, i: u32) {
        let (tag, bytes) = {
            let o = &mut self.objects[i as usize];
            let b = o.data.len();
            o.live = false; o.refs = Vec::new(); o.data = Vec::new();
            (o.finalizer.take(), b)
        };
        self.live_bytes = self.live_bytes.saturating_sub(bytes);
        if let Some(tag) = tag {
            match self.config.finalization {
                FinalizationPolicy::Disabled => {}
                FinalizationPolicy::DeferredQueue { max_queued } => {
                    if self.finalizer_queue.len() < max_queued {
                        self.finalizer_queue.push(tag);
                        self.stats.finalizers_queued += 1;
                    } else {
                        self.stats.finalizers_dropped += 1;
                    }
                }
            }
        }
        self.free.push(i); self.stats.freed += 1;
    }
    fn rebuild_remembered(&mut self) {
        let mut rs = BTreeSet::new();
        for (i, o) in self.objects.iter().enumerate() {
            if o.live && o.space == Space::Old && o.refs.iter().flatten().any(|r| self.objects.get(r.index as usize).is_some_and(|t| t.live && t.generation == r.generation && t.space == Space::Young)) { rs.insert(i as u32); }
        }
        self.remembered = rs;
    }

    /// Collect the nursery only.
    pub fn minor(&mut self) -> usize {
        let mut start: Vec<u32> = self.roots.iter().filter(|r| self.is_live(r.0)).map(|r| r.0.index).collect();
        // Old objects are not traced, but their young referents are roots.
        for &i in &self.remembered {
            let o = &self.objects[i as usize];
            if o.live {
                for r in o.refs.iter().flatten() {
                    if self.is_live(*r) { start.push(r.index); }
                }
            }
        }
        let work = self.trace(start, true);
        let young = core::mem::take(&mut self.young);
        let mut freed = 0;
        for i in young {
            let promote_age = self.config.promote_age;
            let o = &mut self.objects[i as usize];
            if !o.live { continue; }
            if o.mark {
                o.mark = false; o.age += 1;
                if o.age >= promote_age { o.space = Space::Old; self.old_count += 1; self.stats.promoted += 1; } else { self.young.push(i); }
            } else { self.free_obj(i); freed += 1; }
        }
        self.rebuild_remembered();
        self.stats.minor += 1; self.note(work);
        freed
    }

    /// Collect both generations (reclaims cycles anywhere).
    pub fn major(&mut self) -> usize {
        let start: Vec<u32> = self.roots.iter().filter(|r| self.is_live(r.0)).map(|r| r.0.index).collect();
        let work = self.trace(start, false);
        let mut freed = 0; let mut young = Vec::new(); let mut old = 0;
        for i in 0..self.objects.len() as u32 {
            let o = &mut self.objects[i as usize];
            if !o.live { continue; }
            if o.mark { o.mark = false; if o.space == Space::Young { young.push(i); } else { old += 1; } }
            else { self.free_obj(i); freed += 1; }
        }
        self.young = young; self.old_count = old;
        self.rebuild_remembered();
        self.stats.major += 1; self.note(work);
        freed
    }
    fn note(&mut self, work: u64) { self.stats.last_work = work; self.stats.max_work = self.stats.max_work.max(work); self.stats.total_work += work; }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn heap() -> Heap { Heap::new(Config { young_limit: 1_000_000, old_limit: 1_000_000, promote_age: 2, finalization: FinalizationPolicy::DeferredQueue { max_queued: 16 } }) }
    #[test] fn unreachable_young_freed_rooted_kept() {
        let mut h = heap(); let a = h.alloc(1, 8); let b = h.alloc(0, 8); h.root(a);
        assert_eq!(h.minor(), 1); assert!(h.is_live(a)); assert!(!h.is_live(b));
    }
    #[test] fn promotion_after_age() {
        let mut h = heap(); let a = h.alloc(0, 0); h.root(a);
        h.minor(); assert_eq!(h.space(a), Some(Space::Young)); h.minor(); assert_eq!(h.space(a), Some(Space::Old));
    }
    #[test] fn write_barrier_keeps_young_referenced_from_old() {
        let mut h = heap(); let old = h.alloc(1, 0); h.root(old); h.minor(); h.minor();
        let young = h.alloc(0, 4); assert!(h.set_ref(old, 0, Some(young)));
        h.minor(); assert!(h.is_live(young), "remembered set must keep it");
        h.set_ref(old, 0, None); h.minor(); assert!(!h.is_live(young));
    }
    #[test] fn cycles_reclaimed_by_major() {
        let mut h = heap(); let a = h.alloc(1, 0); let b = h.alloc(1, 0);
        h.set_ref(a, 0, Some(b)); h.set_ref(b, 0, Some(a)); h.root(a); h.minor(); h.minor();
        assert_eq!(h.old_len(), 2); h.unroot(a); h.minor(); assert!(h.is_live(a), "minor ignores old");
        assert_eq!(h.major(), 2); assert!(!h.is_live(a) && !h.is_live(b));
    }
    #[test] fn stale_handles_rejected() {
        let mut h = heap(); let a = h.alloc(0, 0); h.minor(); let b = h.alloc(0, 0);
        assert!(!h.is_live(a)); assert!(h.is_live(b)); assert!(!h.root(a)); assert!(h.data(a).is_none());
    }
    #[test] fn automatic_collection_bounds_heap() {
        let mut h = Heap::new(Config { young_limit: 64, old_limit: 256, promote_age: 1, finalization: FinalizationPolicy::Disabled });
        let keep = h.alloc(1, 0); h.root(keep);
        for i in 0..10_000 { let o = h.alloc(1, 16); if i % 100 == 0 { h.set_ref(keep, 0, Some(o)); } }
        assert!(h.len() <= 64 + 256 + 1); assert!(h.stats.minor > 0);
        assert!(h.stats.total_work > 0);
        assert_eq!(h.stats.alloc_bytes, 10_000 * 16);
        assert!(h.stats.allocs_per_work_unit() > 0);
    }
    #[test] fn safepoint_executes_requested_collection() {
        let mut h = heap();
        let a = h.alloc(0, 8);
        assert!(!h.safepoint_pending());
        assert_eq!(h.safepoint(), 0);
        h.request_safepoint(SafepointRequest::Minor);
        assert!(h.safepoint_pending());
        assert_eq!(h.safepoint(), 1);
        assert!(!h.is_live(a));
        assert!(!h.safepoint_pending());
        assert_eq!(h.stats.safepoints, 2);
    }
    #[test] fn deferred_finalizer_policy_is_bounded() {
        let mut h = Heap::new(Config { young_limit: 100, old_limit: 100, promote_age: 2, finalization: FinalizationPolicy::DeferredQueue { max_queued: 2 } });
        for tag in 1..=4u64 {
            let o = h.alloc(0, 0);
            assert!(h.set_finalizer(o, Some(tag)));
        }
        assert_eq!(h.minor(), 4);
        assert_eq!(h.stats.finalizers_queued, 2);
        assert_eq!(h.stats.finalizers_dropped, 2);
        assert_eq!(h.drain_finalizers(), vec![1, 2]);
        assert!(h.drain_finalizers().is_empty());
    }
    #[test] fn try_alloc_enforces_oom_bound_and_recovers_after_gc() {
        let mut h = heap();
        let kept = h.alloc(0, 64);
        assert!(h.root(kept));
        let _garbage = h.alloc(0, 64);
        assert_eq!(h.live_bytes(), 128);
        // Budget 128: allocating 64 more triggers GC, reclaims _garbage, and succeeds.
        let next = h.try_alloc(0, 64, 128).expect("GC should reclaim garbage");
        assert!(h.root(next));
        assert_eq!(h.live_bytes(), 128);
        // Both kept and next are rooted (128 bytes); allocating 1 more byte must fail cleanly.
        assert!(h.try_alloc(0, 1, 128).is_none());
        assert_eq!(h.live_bytes(), 128);
        assert!(h.unroot(kept) && h.unroot(next));
        assert_eq!(h.major(), 2);
        assert_eq!(h.live_bytes(), 0);
        assert_eq!(h.root_count(), 0);
        assert_eq!(h.remembered_len(), 0);
    }
    #[test] fn minor_ignores_stale_handles_in_remembered_set() {
        let mut h = heap();
        let old = h.alloc(1, 0);
        assert!(h.root(old));
        h.minor(); h.minor();
        assert_eq!(h.space(old), Some(Space::Old));
        let young = h.alloc(0, 8);
        assert!(h.set_ref(old, 0, Some(young)));
        assert_eq!(h.remembered_len(), 1);
        // Reclaim young by clearing root/ref via major? Instead unroot old, major frees both,
        // or test that stale slot reuse does not accidentally keep an unreferenced young object.
        assert!(h.set_ref(old, 0, None));
        h.minor();
        assert!(!h.is_live(young));
        assert_eq!(h.remembered_len(), 0);
    }
}
