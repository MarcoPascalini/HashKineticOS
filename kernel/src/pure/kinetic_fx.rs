// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Shared compositor effect rules (pure, host-tested): Kinetic Magnetism snapping and Kinetic Focus dimming.
/// Snap distance in pixels.
pub const MAGNET: i32 = 16;
/// Kinetic Magnetism: pull a window edge onto a screen edge or another window's edge within MAGNET px.
/// `edges` are candidate coordinates on the same axis; returns the adjusted origin.
pub fn snap(pos: i32, size: i32, edges: &[i32]) -> i32 {
    let mut best: Option<(i32, i32)> = None;
    for &e in edges {
        for cand in [e, e - size] { // our leading edge to e, or our trailing edge to e
            let d = (pos - cand).abs();
            if d <= MAGNET && best.map_or(true, |(bd, _)| d < bd) { best = Some((d, cand)); }
        }
    }
    best.map(|b| b.1).unwrap_or(pos)
}
/// Kinetic Focus: background windows lose this much glass opacity (0..=255 scale) and get a dark veil.
pub fn focus_veil(focused: bool, enabled: bool) -> u32 { if focused || !enabled { 0 } else { 60 } }
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn snaps_to_near_edges_only() {
        assert_eq!(snap(10, 300, &[0, 1280]), 0);
        assert_eq!(snap(970, 300, &[0, 1280]), 980);
        assert_eq!(snap(500, 300, &[0, 1280]), 500);
        assert_eq!(snap(17, 300, &[0]), 17);
    }
    #[test] fn only_background_windows_dim() { assert_eq!(focus_veil(true, true), 0); assert!(focus_veil(false, true) > 0); assert_eq!(focus_veil(false, false), 0); }
}
