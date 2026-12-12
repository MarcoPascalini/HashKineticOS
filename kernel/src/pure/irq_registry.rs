//! Bounded, allocation-free registration of static interrupt callbacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Route { pub apic_id: u32, pub active_low: bool, pub level: bool }
#[derive(Clone, Copy)]
pub struct Line { handlers: [Option<fn()>; 4], shared: bool, route: Option<Route> }
impl Line {
    pub const fn new() -> Self { Self { handlers: [None; 4], shared: false, route: None } }
    pub fn count(&self) -> usize { self.handlers.iter().flatten().count() }
    pub fn register(&mut self, f: fn(), shared: bool) -> bool {
        if self.handlers.iter().flatten().any(|old| core::ptr::fn_addr_eq(*old, f)) { return self.shared == shared; }
        if self.count() != 0 && !(self.shared && shared) { return false; }
        if let Some(slot) = self.handlers.iter_mut().find(|s| s.is_none()) { *slot = Some(f); self.shared = shared; true } else { false }
    }
    /// Prepare a new exclusive reservation without mutating the live registry.
    pub fn reserve_exclusive(&self, f: fn()) -> Option<Self> {
        if self.count() != 0 { return None; }
        let mut next = *self;
        if next.register(f, false) { Some(next) } else { None }
    }
    pub fn bind_route(&mut self, route: Route) { self.route = Some(route); }
    pub fn is_shared(&self) -> bool { self.shared && self.count() != 0 }
    /// Return a proposed registry and whether hardware needs initial programming.
    pub fn reserve_shared(&self, f: fn(), route: Route) -> Option<(Self, bool)> {
        if !route.level || route.apic_id > 255 { return None; }
        let first = self.count() == 0;
        if !first && (!self.shared || self.route != Some(route)) { return None; }
        let mut next = *self;
        if !next.register(f, true) { return None; }
        next.route = Some(route);
        Some((next, first))
    }
    pub fn snapshot(&self) -> [Option<fn()>; 4] { self.handlers }
}
#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::{AtomicUsize, Ordering};
    static A: AtomicUsize = AtomicUsize::new(0);
    fn a() { A.fetch_add(1, Ordering::Relaxed); }
    fn b() { A.fetch_add(2, Ordering::Relaxed); }
    fn c() { A.fetch_add(3, Ordering::Relaxed); }
    fn d() { A.fetch_add(4, Ordering::Relaxed); }
    fn e() { A.fetch_add(5, Ordering::Relaxed); }
    #[test] fn reservation_is_non_mutating_and_rejects_occupied_lines() {
        let empty = Line::new();
        let reserved = empty.reserve_exclusive(a).unwrap();
        assert_eq!(empty.count(), 0);
        assert_eq!(reserved.count(), 1);
        assert!(reserved.reserve_exclusive(a).is_none());
        assert!(reserved.reserve_exclusive(b).is_none());
        let mut shared = Line::new(); assert!(shared.register(b, true));
        assert!(shared.reserve_exclusive(a).is_none());
    }
    #[test] fn shared_routes_require_matching_hardware() {
        let route = Route { apic_id: 0, active_low: true, level: true };
        let empty = Line::new();
        let (one, first) = empty.reserve_shared(a, route).unwrap();
        assert!(first); assert_eq!(empty.count(), 0);
        let (two, first) = one.reserve_shared(b, route).unwrap();
        assert!(!first); assert_eq!(two.count(), 2);
        assert!(two.reserve_shared(c, Route { active_low: false, ..route }).is_none());
        assert!(two.reserve_shared(c, Route { apic_id: 1, ..route }).is_none());
        assert!(empty.reserve_shared(a, Route { level: false, ..route }).is_none());
        assert!(empty.reserve_shared(a, Route { apic_id: 256, ..route }).is_none());
        assert!(empty.reserve_exclusive(a).unwrap().reserve_shared(b, route).is_none());
        let (same, first) = two.reserve_shared(a, route).unwrap();
        assert!(!first); assert_eq!(same.count(), 2);
    }
    #[test] fn exclusive_is_not_replaced() { let mut l = Line::new(); assert!(l.register(a,false)); assert!(!l.register(b,false)); assert!(!l.register(b,true)); assert_eq!(l.count(),1); }
    #[test] fn shared_is_bounded_and_idempotent() { let mut l = Line::new(); for f in [a as fn(),b,c,d] { assert!(l.register(f,true)); } assert!(l.register(a,true)); assert!(!l.register(e,true)); assert!(!l.register(a,false)); assert_eq!(l.count(),4); for f in l.snapshot().into_iter().flatten() { f(); } assert_eq!(A.load(Ordering::Relaxed),10); }
}
