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
}
