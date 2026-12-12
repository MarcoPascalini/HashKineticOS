// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Damage-rectangle helpers for partial screen presentation (GFX-03). Rects are (x, y, w, h).
pub type Rect = (i32, i32, i32, i32);

/// Clip a rectangle to a w x h screen; None when nothing is visible.
pub fn clip(r: Rect, w: i32, h: i32) -> Option<Rect> {
    let x0 = r.0.max(0); let y0 = r.1.max(0);
    let x1 = r.0.saturating_add(r.2).min(w); let y1 = r.1.saturating_add(r.3).min(h);
    if x0 >= x1 || y0 >= y1 { None } else { Some((x0, y0, x1 - x0, y1 - y0)) }
}

/// Bounding box of two rectangles when they overlap or touch, so one copy covers both.
pub fn union_if_overlap(a: Rect, b: Rect) -> Option<Rect> {
    if a.0 > b.0 + b.2 || b.0 > a.0 + a.2 || a.1 > b.1 + b.3 || b.1 > a.1 + a.3 { return None; }
    let x0 = a.0.min(b.0); let y0 = a.1.min(b.1);
    Some((x0, y0, (a.0 + a.2).max(b.0 + b.2) - x0, (a.1 + a.3).max(b.1 + b.3) - y0))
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
}
