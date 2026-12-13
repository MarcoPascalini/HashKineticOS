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

/// Integer spring state in permille (`0..=1000` typical range, may overshoot slightly when underdamped).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpringState {
    pub pos_permille: i32,
    pub vel_permille: i32,
}

/// Advance an integer damped spring one step toward `target_permille`.
/// Obeys `REDUCED_MOTION` by snapping immediately to `target_permille` with zero velocity.
pub fn spring_step_permille(
    state: SpringState,
    target_permille: i32,
    stiffness: i32,
    damping: i32,
    dt_ms: u32,
    reduced_motion: bool,
) -> SpringState {
    if reduced_motion {
        return SpringState { pos_permille: target_permille, vel_permille: 0 };
    }
    if dt_ms == 0 {
        return state;
    }
    let dt = dt_ms.min(50) as i64;
    let k = stiffness.clamp(1, 500) as i64;
    let c = damping.clamp(1, 200) as i64;
    let disp = (target_permille as i64).saturating_sub(state.pos_permille as i64);
    let vel = state.vel_permille as i64;
    let accel = disp.saturating_mul(k).saturating_sub(vel.saturating_mul(c));
    let next_vel = vel.saturating_add(accel.saturating_mul(dt) / 1000);
    let delta_pos = if next_vel == 0 {
        0
    } else {
        let raw = next_vel.saturating_mul(dt) / 1000;
        if raw == 0 { next_vel.signum() } else { raw }
    };
    let next_pos = (state.pos_permille as i64).saturating_add(delta_pos);
    let rem = (target_permille as i64).saturating_sub(next_pos).abs();
    if rem <= 1 && next_vel.abs() <= 2 {
        SpringState { pos_permille: target_permille, vel_permille: 0 }
    } else {
        SpringState {
            pos_permille: next_pos.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
            vel_permille: next_vel.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
        }
    }
}

/// Hover/focus elevation in pixels; disables hover lift under `REDUCED_MOTION`.
pub fn elevation_px(hovered: bool, focused: bool, reduced_motion: bool) -> u8 {
    if reduced_motion {
        return if focused { 2 } else { 0 };
    }
    match (focused, hovered) {
        (true, true) => 12,
        (true, false) => 8,
        (false, true) => 4,
        (false, false) => 0,
    }
}

/// Minimum window scale in permille during open/close transitions (`92%`).
pub const WINDOW_SCALE_MIN_PERMILLE: i32 = 920;
/// Full window scale in permille (`100%`).
pub const WINDOW_SCALE_FULL_PERMILLE: i32 = 1000;

/// Window open scale transition in permille (`920..=1000`); snaps to `1000` under `REDUCED_MOTION`.
pub fn window_open_scale_permille(elapsed_ms: u32, duration_ms: u32, reduced_motion: bool) -> i32 {
    transition_lerp(WINDOW_SCALE_MIN_PERMILLE, WINDOW_SCALE_FULL_PERMILLE, elapsed_ms, duration_ms, reduced_motion)
}

/// Window close scale transition in permille (`1000..=920`); snaps to `920` under `REDUCED_MOTION`.
pub fn window_close_scale_permille(elapsed_ms: u32, duration_ms: u32, reduced_motion: bool) -> i32 {
    transition_lerp(WINDOW_SCALE_FULL_PERMILLE, WINDOW_SCALE_MIN_PERMILLE, elapsed_ms, duration_ms, reduced_motion)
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
    #[test] fn spring_elevation_and_window_scales_obey_reduced_motion() {
        let snapped = spring_step_permille(SpringState { pos_permille: 0, vel_permille: 50 }, 1000, 180, 24, 16, true);
        assert_eq!(snapped, SpringState { pos_permille: 1000, vel_permille: 0 });

        let mut s = SpringState { pos_permille: 0, vel_permille: 0 };
        for _ in 0..120 {
            s = spring_step_permille(s, 1000, 180, 26, 16, false);
        }
        assert!((s.pos_permille - 1000).abs() <= 5);

        assert_eq!(elevation_px(true, true, false), 12);
        assert_eq!(elevation_px(true, false, false), 4);
        assert_eq!(elevation_px(true, false, true), 0);
        assert_eq!(elevation_px(true, true, true), 2);

        assert_eq!(window_open_scale_permille(0, 200, true), WINDOW_SCALE_FULL_PERMILLE);
        assert_eq!(window_open_scale_permille(100, 200, false), 960);
        assert_eq!(window_close_scale_permille(0, 200, true), WINDOW_SCALE_MIN_PERMILLE);
        assert_eq!(window_close_scale_permille(100, 200, false), 960);
    }
}
