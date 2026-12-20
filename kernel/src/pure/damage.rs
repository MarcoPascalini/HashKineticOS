// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Damage-rectangle helpers for partial screen presentation (GFX-03 / DRV-02 / M1-C4). Rects are (x, y, w, h).
use alloc::vec::Vec;

pub type Rect = (i32, i32, i32, i32);

/// Clip a rectangle to a w x h screen; None when nothing is visible.
pub fn clip(r: Rect, w: i32, h: i32) -> Option<Rect> {
    let x0 = r.0.max(0); let y0 = r.1.max(0);
    let x1 = r.0.saturating_add(r.2).min(w); let y1 = r.1.saturating_add(r.3).min(h);
    if x0 >= x1 || y0 >= y1 { None } else { Some((x0, y0, x1 - x0, y1 - y0)) }
}

/// Bounding box of two rectangles when they overlap or touch, so one copy covers both.
pub fn union_if_overlap(a: Rect, b: Rect) -> Option<Rect> {
    let ax1 = a.0.saturating_add(a.2);
    let ay1 = a.1.saturating_add(a.3);
    let bx1 = b.0.saturating_add(b.2);
    let by1 = b.1.saturating_add(b.3);
    if a.0 > bx1 || b.0 > ax1 || a.1 > by1 || b.1 > ay1 { return None; }
    let x0 = a.0.min(b.0); let y0 = a.1.min(b.1);
    Some((x0, y0, ax1.max(bx1).saturating_sub(x0), ay1.max(by1).saturating_sub(y0)))
}

/// Bounded damage list that clips and coalesces overlapping rects for partial presentation.
#[derive(Default, Debug, Clone)]
pub struct DamageList {
    rects: Vec<Rect>,
    max_rects: usize,
}

impl DamageList {
    pub fn new(max_rects: usize) -> Self {
        Self { rects: Vec::new(), max_rects: max_rects.max(1) }
    }

    pub fn add(&mut self, r: Rect, screen_w: i32, screen_h: i32) {
        let Some(mut cur) = clip(r, screen_w, screen_h) else { return; };
        let mut i = 0;
        while i < self.rects.len() {
            if let Some(merged) = union_if_overlap(self.rects[i], cur) {
                self.rects.swap_remove(i);
                cur = merged;
                i = 0;
            } else {
                i += 1;
            }
        }
        if self.rects.len() >= self.max_rects {
            // Coalesce into full-screen bounding box when budget is exceeded.
            let mut x0 = cur.0;
            let mut y0 = cur.1;
            let mut x1 = cur.0.saturating_add(cur.2);
            let mut y1 = cur.1.saturating_add(cur.3);
            for &(rx, ry, rw, rh) in &self.rects {
                x0 = x0.min(rx);
                y0 = y0.min(ry);
                x1 = x1.max(rx.saturating_add(rw));
                y1 = y1.max(ry.saturating_add(rh));
            }
            self.rects.clear();
            self.rects.push((x0, y0, x1 - x0, y1 - y0));
        } else {
            self.rects.push(cur);
        }
    }

    pub fn take_all(&mut self) -> Vec<Rect> {
        core::mem::take(&mut self.rects)
    }

    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    pub fn len(&self) -> usize {
        self.rects.len()
    }

    pub fn rects(&self) -> &[Rect] {
        &self.rects
    }

    pub fn clear(&mut self) {
        self.rects.clear();
    }

    pub fn total_area(&self) -> u64 {
        self.rects
            .iter()
            .fold(0u64, |acc, &(_, _, w, h)| acc.saturating_add((w.max(0) as u64).saturating_mul(h.max(0) as u64)))
    }

    /// Add a dirty rect and coalesce with any existing rect within `merge_gap` pixels.
    pub fn add_coalesced(&mut self, r: Rect, screen_w: i32, screen_h: i32, merge_gap: i32) {
        let gap = merge_gap.max(0);
        let Some(mut cur) = clip(r, screen_w, screen_h) else { return; };
        let mut i = 0;
        while i < self.rects.len() {
            let expanded = (
                cur.0.saturating_sub(gap),
                cur.1.saturating_sub(gap),
                cur.2.saturating_add(gap.saturating_mul(2)),
                cur.3.saturating_add(gap.saturating_mul(2)),
            );
            if union_if_overlap(self.rects[i], expanded).is_some() {
                let a = self.rects.swap_remove(i);
                let x0 = a.0.min(cur.0);
                let y0 = a.1.min(cur.1);
                let x1 = a.0.saturating_add(a.2).max(cur.0.saturating_add(cur.2));
                let y1 = a.1.saturating_add(a.3).max(cur.1.saturating_add(cur.3));
                cur = (x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0));
                i = 0;
            } else {
                i += 1;
            }
        }
        self.add(cur, screen_w, screen_h);
    }

    /// Subtract opaque front occluders from pending damage rects so hidden regions are not repainted.
    pub fn occlude_opaque(&mut self, occluders: &[Rect]) {
        for &occ in occluders {
            if occ.2 <= 0 || occ.3 <= 0 {
                continue;
            }
            let mut next = Vec::with_capacity(self.rects.len());
            for &r in &self.rects {
                next.extend(subtract_rect(r, occ));
            }
            self.rects = next;
            if self.rects.is_empty() {
                break;
            }
        }
        if self.rects.len() > self.max_rects {
            let all = core::mem::take(&mut self.rects);
            let mut x0 = i32::MAX;
            let mut y0 = i32::MAX;
            let mut x1 = i32::MIN;
            let mut y1 = i32::MIN;
            for (rx, ry, rw, rh) in all {
                x0 = x0.min(rx);
                y0 = y0.min(ry);
                x1 = x1.max(rx.saturating_add(rw));
                y1 = y1.max(ry.saturating_add(rh));
            }
            if x1 > x0 && y1 > y0 {
                self.rects.push((x0, y0, x1 - x0, y1 - y0));
            }
        }
    }
}

/// Exact non-overlapping difference `target \ occluder` decomposed into up to 4 strips.
pub fn subtract_rect(target: Rect, occluder: Rect) -> Vec<Rect> {
    if target.2 <= 0 || target.3 <= 0 {
        return Vec::new();
    }
    let tx0 = target.0;
    let ty0 = target.1;
    let tx1 = tx0.saturating_add(target.2);
    let ty1 = ty0.saturating_add(target.3);
    let ox0 = occluder.0.max(tx0);
    let oy0 = occluder.1.max(ty0);
    let ox1 = occluder.0.saturating_add(occluder.2).min(tx1);
    let oy1 = occluder.1.saturating_add(occluder.3).min(ty1);
    if ox0 >= ox1 || oy0 >= oy1 {
        return alloc::vec![target];
    }
    let mut out = Vec::with_capacity(4);
    if oy0 > ty0 {
        out.push((tx0, ty0, tx1 - tx0, oy0 - ty0));
    }
    if oy1 < ty1 {
        out.push((tx0, oy1, tx1 - tx0, ty1 - oy1));
    }
    if ox0 > tx0 {
        out.push((tx0, oy0, ox0 - tx0, oy1 - oy0));
    }
    if ox1 < tx1 {
        out.push((ox1, oy0, tx1 - ox1, oy1 - oy0));
    }
    out
}

/// Cached per-window retained surface metadata for opaque occlusion and clean-surface reuse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfaceCacheEntry {
    pub surface_id: u32,
    pub generation: u64,
    pub bounds: Rect,
    pub opaque: bool,
    pub dirty: bool,
    pub byte_size: u64,
    pub last_used_frame: u64,
}

/// Bounded LRU surface cache registry (metadata-only, hardware-independent).
#[derive(Clone, Debug)]
pub struct SurfaceCache {
    entries: Vec<SurfaceCacheEntry>,
    max_surfaces: usize,
    max_bytes: u64,
    used_bytes: u64,
    hits: u64,
    misses: u64,
}

impl SurfaceCache {
    pub fn new(max_surfaces: usize, max_bytes: u64) -> Self {
        Self {
            entries: Vec::new(),
            max_surfaces: max_surfaces.max(1),
            max_bytes,
            used_bytes: 0,
            hits: 0,
            misses: 0,
        }
    }

    pub fn used_bytes(&self) -> u64 {
        self.used_bytes
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Insert or update surface metadata, evicting least-recently-used entries if over budget.
    /// Rejects single surfaces exceeding `max_bytes`.
    pub fn upsert(&mut self, entry: SurfaceCacheEntry) -> bool {
        if entry.byte_size > self.max_bytes {
            return false;
        }
        if let Some(pos) = self.entries.iter().position(|e| e.surface_id == entry.surface_id) {
            let old = self.entries.remove(pos);
            self.used_bytes = self.used_bytes.saturating_sub(old.byte_size);
        }
        while self.entries.len() >= self.max_surfaces || self.used_bytes.saturating_add(entry.byte_size) > self.max_bytes {
            let Some((lru_idx, _)) = self
                .entries
                .iter()
                .enumerate()
                .min_by_key(|&(_, e)| e.last_used_frame)
            else {
                break;
            };
            let evicted = self.entries.remove(lru_idx);
            self.used_bytes = self.used_bytes.saturating_sub(evicted.byte_size);
        }
        self.used_bytes = self.used_bytes.saturating_add(entry.byte_size);
        self.entries.push(entry);
        true
    }

    pub fn lookup(&mut self, surface_id: u32, expected_gen: u64, frame: u64) -> Option<SurfaceCacheEntry> {
        if let Some(e) = self.entries.iter_mut().find(|e| e.surface_id == surface_id) {
            if !e.dirty && e.generation == expected_gen {
                e.last_used_frame = frame;
                self.hits = self.hits.saturating_add(1);
                return Some(*e);
            }
        }
        self.misses = self.misses.saturating_add(1);
        None
    }

    pub fn mark_dirty(&mut self, surface_id: u32) -> bool {
        if let Some(e) = self.entries.iter_mut().find(|e| e.surface_id == surface_id) {
            e.dirty = true;
            true
        } else {
            false
        }
    }

    pub fn remove(&mut self, surface_id: u32) -> bool {
        if let Some(pos) = self.entries.iter().position(|e| e.surface_id == surface_id) {
            let old = self.entries.remove(pos);
            self.used_bytes = self.used_bytes.saturating_sub(old.byte_size);
            true
        } else {
            false
        }
    }

    pub fn hits(&self) -> u64 { self.hits }
    pub fn misses(&self) -> u64 { self.misses }
}

/// Classification of compositor present work for pacing and pointer-fast-path telemetry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameKind {
    Idle,
    CursorOnly,
    PartialDamage,
    FullRepaint,
}

/// Bounded frame queue pacer tracking full, partial, cursor-only, and dropped frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FramePacer {
    pub max_queued_frames: usize,
    pub queued_frames: usize,
    pub target_frame_ms: u32,
    pub last_present_ms: u64,
    pub full_frames: u64,
    pub partial_frames: u64,
    pub cursor_only_frames: u64,
    pub dropped_frames: u64,
    pub occluded_skips: u64,
}

impl FramePacer {
    pub const fn new(max_queued_frames: usize, target_frame_ms: u32) -> Self {
        Self {
            max_queued_frames: if max_queued_frames == 0 { 1 } else { max_queued_frames },
            queued_frames: 0,
            target_frame_ms: if target_frame_ms == 0 { 16 } else { target_frame_ms },
            last_present_ms: 0,
            full_frames: 0,
            partial_frames: 0,
            cursor_only_frames: 0,
            dropped_frames: 0,
            occluded_skips: 0,
        }
    }

    pub const fn classify_frame(full_dirty: bool, damage_empty: bool, cursor_moved: bool) -> FrameKind {
        if full_dirty {
            FrameKind::FullRepaint
        } else if !damage_empty {
            FrameKind::PartialDamage
        } else if cursor_moved {
            FrameKind::CursorOnly
        } else {
            FrameKind::Idle
        }
    }

    pub fn try_enqueue(&mut self) -> bool {
        if self.queued_frames >= self.max_queued_frames {
            self.dropped_frames = self.dropped_frames.saturating_add(1);
            false
        } else {
            self.queued_frames += 1;
            true
        }
    }

    pub const fn should_present(&self, now_ms: u64) -> bool {
        self.queued_frames > 0
            && (self.last_present_ms == 0 || now_ms.saturating_sub(self.last_present_ms) >= self.target_frame_ms as u64)
    }

    pub fn record_present(&mut self, now_ms: u64, kind: FrameKind) {
        self.queued_frames = self.queued_frames.saturating_sub(1);
        self.last_present_ms = now_ms;
        match kind {
            FrameKind::Idle => self.occluded_skips = self.occluded_skips.saturating_add(1),
            FrameKind::CursorOnly => self.cursor_only_frames = self.cursor_only_frames.saturating_add(1),
            FrameKind::PartialDamage => self.partial_frames = self.partial_frames.saturating_add(1),
            FrameKind::FullRepaint => self.full_frames = self.full_frames.saturating_add(1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn clips_all_edges() {
        assert_eq!(clip((-5, -5, 18, 18), 100, 100), Some((0, 0, 13, 13)));
        assert_eq!(clip((95, 90, 18, 18), 100, 100), Some((95, 90, 5, 10)));
        assert_eq!(clip((100, 0, 18, 18), 100, 100), None);
        assert_eq!(clip((-18, 0, 18, 18), 100, 100), None);
    }
    #[test] fn overlapping_pointer_rects_merge() {
        assert_eq!(union_if_overlap((10, 10, 18, 18), (14, 12, 18, 18)), Some((10, 10, 22, 20)));
        assert_eq!(union_if_overlap((10, 10, 18, 18), (100, 100, 18, 18)), None);
    }
    #[test] fn damage_list_coalesces_and_respects_budget() {
        let mut dl = DamageList::new(2);
        dl.add((10, 10, 20, 20), 100, 100);
        dl.add((25, 10, 20, 20), 100, 100);
        assert_eq!(dl.take_all(), alloc::vec![(10, 10, 35, 20)]);
        dl.add((0, 0, 10, 10), 100, 100);
        dl.add((50, 50, 10, 10), 100, 100);
        dl.add((80, 80, 10, 10), 100, 100);
        assert_eq!(dl.take_all(), alloc::vec![(0, 0, 90, 90)]);
    }
    #[test] fn opaque_occlusion_culls_covered_damage_and_keeps_exposed_strips() {
        let mut dl = DamageList::new(8);
        dl.add((0, 0, 100, 100), 200, 200);
        // Partial occluder in the center carves out 40x40 = 1600 px.
        dl.occlude_opaque(&[(30, 30, 40, 40)]);
        assert_eq!(dl.total_area(), 100 * 100 - 40 * 40);
        // Full occluder removes all remaining damage.
        dl.occlude_opaque(&[(0, 0, 100, 100)]);
        assert!(dl.is_empty());

        // Proximity coalescing merges rects within merge_gap.
        dl.add_coalesced((10, 10, 20, 20), 200, 200, 4);
        dl.add_coalesced((33, 10, 20, 20), 200, 200, 4);
        assert_eq!(dl.take_all(), alloc::vec![(10, 10, 43, 20)]);
    }
    #[test] fn surface_cache_lru_and_frame_pacer_cursor_fast_path() {
        let mut cache = SurfaceCache::new(2, 1024);
        assert!(!cache.upsert(SurfaceCacheEntry {
            surface_id: 99, generation: 1, bounds: (0, 0, 100, 100),
            opaque: true, dirty: false, byte_size: 2048, last_used_frame: 1,
        }));
        assert!(cache.upsert(SurfaceCacheEntry {
            surface_id: 1, generation: 1, bounds: (0, 0, 10, 10),
            opaque: true, dirty: false, byte_size: 400, last_used_frame: 1,
        }));
        assert!(cache.upsert(SurfaceCacheEntry {
            surface_id: 2, generation: 1, bounds: (10, 0, 10, 10),
            opaque: true, dirty: false, byte_size: 400, last_used_frame: 2,
        }));
        assert!(cache.lookup(1, 1, 5).is_some()); // surface 1 is now MRU
        assert!(cache.upsert(SurfaceCacheEntry {
            surface_id: 3, generation: 1, bounds: (20, 0, 10, 10),
            opaque: false, dirty: false, byte_size: 400, last_used_frame: 6,
        }));
        // Surface 2 was LRU and evicted; surface 1 survives.
        assert!(cache.lookup(2, 1, 7).is_none());
        assert!(cache.lookup(1, 1, 7).is_some());
        assert_eq!(cache.used_bytes(), 800);

        let mut pacer = FramePacer::new(2, 16);
        assert_eq!(FramePacer::classify_frame(false, true, true), FrameKind::CursorOnly);
        assert_eq!(FramePacer::classify_frame(false, false, true), FrameKind::PartialDamage);
        assert_eq!(FramePacer::classify_frame(true, true, false), FrameKind::FullRepaint);
        assert!(pacer.try_enqueue());
        assert!(pacer.try_enqueue());
        assert!(!pacer.try_enqueue());
        assert_eq!(pacer.dropped_frames, 1);
        assert!(pacer.should_present(16));
        pacer.record_present(16, FrameKind::CursorOnly);
        assert_eq!(pacer.cursor_only_frames, 1);
        assert!(!pacer.should_present(20));
        assert!(pacer.should_present(32));
    }
}
