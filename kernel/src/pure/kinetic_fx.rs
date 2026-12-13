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

/// Effective animation duration in milliseconds, honoring `REDUCED_MOTION` with deterministic zero duration.
pub fn effective_duration_ms(duration_ms: u32, reduced_motion: bool) -> u32 {
    if reduced_motion { 0 } else { duration_ms }
}

/// Deterministic integer transition progress in permille (`0..=1000`).
/// When `reduced_motion` is true or `duration_ms == 0`, snaps immediately to `1000`.
pub fn transition_progress_permille(elapsed_ms: u32, duration_ms: u32, reduced_motion: bool) -> u32 {
    let eff = effective_duration_ms(duration_ms, reduced_motion);
    if eff == 0 || elapsed_ms >= eff {
        1000
    } else {
        ((elapsed_ms as u64 * 1000) / eff as u64) as u32
    }
}

/// Deterministic integer linear interpolation with instant-snap under `REDUCED_MOTION`.
pub fn transition_lerp(from: i32, to: i32, elapsed_ms: u32, duration_ms: u32, reduced_motion: bool) -> i32 {
    let eff = effective_duration_ms(duration_ms, reduced_motion);
    if eff == 0 || elapsed_ms >= eff {
        return to;
    }
    let delta = to as i64 - from as i64;
    (from as i64 + (delta * elapsed_ms as i64) / eff as i64) as i32
}

/// Transition a window origin toward a magnetically snapped target; snaps instantaneously under `REDUCED_MOTION`.
pub fn transition_snap_pos(from: i32, to: i32, size: i32, edges: &[i32], elapsed_ms: u32, duration_ms: u32, reduced_motion: bool) -> i32 {
    let target = snap(to, size, edges);
    transition_lerp(from, target, elapsed_ms, duration_ms, reduced_motion)
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn snaps_to_near_edges_only() {
        assert_eq!(snap(10, 300, &[0, 1280]), 0);
        assert_eq!(snap(970, 300, &[0, 1280]), 980);
        assert_eq!(snap(500, 300, &[0, 1280]), 500);
        assert_eq!(snap(17, 300, &[0]), 17);
    }
    #[test] fn only_background_windows_dim() { assert_eq!(focus_veil(true, true), 0); assert!(focus_veil(false, true) > 0); assert_eq!(focus_veil(false, false), 0); }
    #[test] fn reduced_motion_forces_zero_duration_and_instant_snap() {
        assert_eq!(effective_duration_ms(250, true), 0);
        assert_eq!(effective_duration_ms(250, false), 250);
        assert_eq!(transition_progress_permille(0, 250, true), 1000);
        assert_eq!(transition_progress_permille(125, 250, false), 500);
        assert_eq!(transition_progress_permille(300, 250, false), 1000);
        assert_eq!(transition_lerp(10, 210, 0, 250, true), 210);
        assert_eq!(transition_lerp(10, 210, 125, 250, false), 110);
        assert_eq!(transition_lerp(210, 10, 125, 250, false), 110);
        assert_eq!(transition_snap_pos(100, 10, 300, &[0, 1280], 0, 200, true), 0);
        assert_eq!(transition_snap_pos(100, 10, 300, &[0, 1280], 100, 200, false), 50);
    }
    #[test] fn zero_duration_snaps_instantly_without_reduced_motion() {
        assert_eq!(transition_progress_permille(0, 0, false), 1000);
        assert_eq!(transition_lerp(40, 120, 0, 0, false), 120);
        assert_eq!(transition_snap_pos(40, 970, 300, &[0, 1280], 0, 0, false), 980);
    }
}
