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

// ---------------------------------------------------------------------------
// HKUX-02-05: Interruptible Easing/Spring Animation Tracks & Frame Clock
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EasingCurve {
    Linear,
    EaseOutCubic,
    EaseInOutQuad,
    EaseOutQuint,
}

/// Evaluate an integer easing curve over `t_permille` in `0..=1000`, returning `0..=1000`.
pub fn ease_permille(curve: EasingCurve, t_permille: u32) -> u32 {
    let t = t_permille.min(1000) as u64;
    if t == 0 {
        return 0;
    }
    if t >= 1000 {
        return 1000;
    }
    match curve {
        EasingCurve::Linear => t as u32,
        EasingCurve::EaseOutCubic => {
            let inv = 1000 - t;
            let inv3 = (inv * inv * inv) / 1_000_000;
            (1000 - inv3) as u32
        }
        EasingCurve::EaseInOutQuad => {
            if t < 500 {
                ((2 * t * t) / 1000) as u32
            } else {
                let inv = 1000 - t;
                (1000 - (2 * inv * inv) / 1000) as u32
            }
        }
        EasingCurve::EaseOutQuint => {
            let inv = 1000 - t;
            let inv2 = (inv * inv) / 1000;
            let inv4 = (inv2 * inv2) / 1000;
            let inv5 = (inv4 * inv) / 1000;
            (1000 - inv5) as u32
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimMode {
    Timed { curve: EasingCurve, duration_ms: u32 },
    Spring { stiffness: i32, damping: i32 },
}

/// Interruptible retained animation track supporting mid-flight retargeting/reversal
/// and exact settlement with `REDUCED_MOTION` instant-snap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnimTrack {
    pub id: u32,
    pub mode: AnimMode,
    pub start_val: i32,
    pub current_val: i32,
    pub target_val: i32,
    pub vel_permille: i32,
    pub start_ms: u64,
    pub last_ms: u64,
    pub settled: bool,
}

impl AnimTrack {
    pub const fn new_timed(id: u32, initial: i32, curve: EasingCurve, duration_ms: u32, now_ms: u64) -> Self {
        Self {
            id,
            mode: AnimMode::Timed { curve, duration_ms },
            start_val: initial,
            current_val: initial,
            target_val: initial,
            vel_permille: 0,
            start_ms: now_ms,
            last_ms: now_ms,
            settled: true,
        }
    }

    pub const fn new_spring(id: u32, initial: i32, stiffness: i32, damping: i32, now_ms: u64) -> Self {
        Self {
            id,
            mode: AnimMode::Spring { stiffness, damping },
            start_val: initial,
            current_val: initial,
            target_val: initial,
            vel_permille: 0,
            start_ms: now_ms,
            last_ms: now_ms,
            settled: true,
        }
    }

    /// Retarget or reverse this track mid-flight without discontinuity or input dead period.
    pub fn retarget(&mut self, new_target: i32, now_ms: u64, reduced_motion: bool) {
        self.last_ms = now_ms;
        if reduced_motion || new_target == self.current_val {
            self.start_val = new_target;
            self.current_val = new_target;
            self.target_val = new_target;
            self.vel_permille = 0;
            self.start_ms = now_ms;
            self.settled = true;
            return;
        }
        self.start_val = self.current_val;
        self.target_val = new_target;
        self.start_ms = now_ms;
        self.settled = false;
    }

    /// Advance the track to `now_ms`, returning the updated integer value.
    pub fn advance(&mut self, now_ms: u64, reduced_motion: bool) -> i32 {
        if self.settled {
            self.last_ms = now_ms;
            return self.current_val;
        }
        if reduced_motion {
            self.current_val = self.target_val;
            self.vel_permille = 0;
            self.last_ms = now_ms;
            self.settled = true;
            return self.current_val;
        }
        match self.mode {
            AnimMode::Timed { curve, duration_ms } => {
                let eff = effective_duration_ms(duration_ms, false);
                let elapsed = now_ms.saturating_sub(self.start_ms);
                self.last_ms = now_ms;
                if eff == 0 || elapsed >= eff as u64 {
                    self.current_val = self.target_val;
                    self.vel_permille = 0;
                    self.settled = true;
                } else {
                    let t = ((elapsed * 1000) / eff as u64).min(1000) as u32;
                    let e = ease_permille(curve, t) as i64;
                    let delta = (self.target_val as i64).saturating_sub(self.start_val as i64);
                    self.current_val = (self.start_val as i64 + (delta * e) / 1000) as i32;
                }
            }
            AnimMode::Spring { stiffness, damping } => {
                let mut rem_dt = now_ms.saturating_sub(self.last_ms).min(2000) as u32;
                self.last_ms = now_ms;
                let mut state = SpringState { pos_permille: self.current_val, vel_permille: self.vel_permille };
                while rem_dt > 0 {
                    let step = rem_dt.min(16);
                    state = spring_step_permille(state, self.target_val, stiffness, damping, step, false);
                    rem_dt -= step;
                    if state.pos_permille == self.target_val && state.vel_permille == 0 {
                        break;
                    }
                }
                self.current_val = state.pos_permille;
                self.vel_permille = state.vel_permille;
                if self.current_val == self.target_val && self.vel_permille == 0 {
                    self.settled = true;
                }
            }
        }
        self.current_val
    }
}

/// Synchronized frame clock owning a bounded set of interruptible [`AnimTrack`] instances.
#[derive(Clone, Debug)]
pub struct AnimationClock {
    now_ms: u64,
    reduced_motion: bool,
    max_tracks: usize,
    tracks: alloc::vec::Vec<AnimTrack>,
}

impl AnimationClock {
    pub fn new(max_tracks: usize, reduced_motion: bool) -> Self {
        Self {
            now_ms: 0,
            reduced_motion,
            max_tracks: max_tracks.max(1),
            tracks: alloc::vec::Vec::new(),
        }
    }

    pub fn now_ms(&self) -> u64 { self.now_ms }
    pub fn reduced_motion(&self) -> bool { self.reduced_motion }

    pub fn set_reduced_motion(&mut self, enabled: bool) {
        self.reduced_motion = enabled;
        if enabled {
            for tr in &mut self.tracks {
                tr.advance(self.now_ms, true);
            }
        }
    }

    pub fn upsert(&mut self, track: AnimTrack) -> bool {
        if let Some(existing) = self.tracks.iter_mut().find(|t| t.id == track.id) {
            *existing = track;
            return true;
        }
        if self.tracks.len() >= self.max_tracks {
            if let Some(pos) = self.tracks.iter().position(|t| t.settled) {
                self.tracks.swap_remove(pos);
            } else {
                return false;
            }
        }
        self.tracks.push(track);
        true
    }

    pub fn retarget(&mut self, id: u32, new_target: i32) -> bool {
        let Some(tr) = self.tracks.iter_mut().find(|t| t.id == id) else { return false; };
        tr.retarget(new_target, self.now_ms, self.reduced_motion);
        true
    }

    /// Advance all active tracks to `now_ms` (monotonic) and return count of still-animating tracks.
    pub fn tick(&mut self, now_ms: u64) -> usize {
        if now_ms > self.now_ms {
            self.now_ms = now_ms;
        }
        let rm = self.reduced_motion;
        let t = self.now_ms;
        let mut active = 0usize;
        for tr in &mut self.tracks {
            tr.advance(t, rm);
            if !tr.settled {
                active += 1;
            }
        }
        active
    }

    pub fn value(&self, id: u32) -> Option<i32> {
        self.tracks.iter().find(|t| t.id == id).map(|t| t.current_val)
    }

    pub fn is_animating(&self) -> bool {
        self.tracks.iter().any(|t| !t.settled)
    }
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

    #[test] fn interruptible_timed_and_spring_tracks_retarget_and_settle_exact() {
        // Easing endpoints & monotonicity.
        for curve in [EasingCurve::Linear, EasingCurve::EaseOutCubic, EasingCurve::EaseInOutQuad, EasingCurve::EaseOutQuint] {
            assert_eq!(ease_permille(curve, 0), 0);
            assert_eq!(ease_permille(curve, 1000), 1000);
            let mut prev = 0;
            for step in (0..=1000).step_by(50) {
                let v = ease_permille(curve, step);
                assert!(v >= prev && v <= 1000);
                prev = v;
            }
        }

        let mut clock = AnimationClock::new(8, false);
        assert!(clock.upsert(AnimTrack::new_timed(1, 0, EasingCurve::EaseOutCubic, 200, 0)));
        assert!(clock.upsert(AnimTrack::new_spring(2, 0, 180, 26, 0)));
        assert!(clock.retarget(1, 1000));
        assert!(clock.retarget(2, 1000));

        // Mid-flight at 100ms, reverse both tracks back to 250.
        assert_eq!(clock.tick(100), 2);
        let mid_timed = clock.value(1).unwrap();
        assert!(mid_timed > 500 && mid_timed < 1000);
        assert!(clock.retarget(1, 250));
        assert!(clock.retarget(2, 250));
        // No discontinuity on retarget.
        assert_eq!(clock.value(1), Some(mid_timed));

        // Timed track settles to exact 250 after 200ms (t=300).
        clock.tick(300);
        assert_eq!(clock.value(1), Some(250));

        // Spring track settles to exact 250 within bounded frames.
        for f in 1..=200 {
            clock.tick(300 + f * 16);
        }
        assert_eq!(clock.value(2), Some(250));
        assert!(!clock.is_animating());

        // REDUCED_MOTION snaps active tracks immediately to exact target.
        assert!(clock.retarget(1, 900));
        assert!(clock.is_animating());
        clock.set_reduced_motion(true);
        assert_eq!(clock.value(1), Some(900));
        assert!(!clock.is_animating());
    }
}
