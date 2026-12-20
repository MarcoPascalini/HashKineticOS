// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kinetic UI kit: shared theme-driven controls so every native screen draws buttons, sliders,
//! switches, cards, focus rings, and progress consistently across Midnight, Daylight, and High Contrast.
use super::fb::Canvas;
use super::text::{self, Face};
use crate::sync::SpinLock;
use hkos_kernel::theme::{Colors, DesignTokens, MIDNIGHT};

/// Fallback constants retained for early-boot callers before desktop theme load;
/// runtime controls always query `active_colors()` or accept an explicit `Colors` palette.
pub const CYAN: u32 = MIDNIGHT.accent; pub const CYAN_DIM: u32 = 0x0E6F8A; pub const VIOLET: u32 = MIDNIGHT.accent2;
pub const NAVY: u32 = MIDNIGHT.background; pub const SURFACE: u32 = MIDNIGHT.surface; pub const NAVY2: u32 = 0x1A1446;
pub const TEXT: u32 = MIDNIGHT.text; pub const MUTED: u32 = MIDNIGHT.text2;
pub const RED: u32 = MIDNIGHT.error; pub const GREEN: u32 = MIDNIGHT.success; pub const AMBER: u32 = MIDNIGHT.warning;

static ACTIVE_COLORS: SpinLock<Colors> = SpinLock::new(MIDNIGHT);

/// Update the active desktop palette used by all registered native UI controls.
pub fn set_active_colors(colors: Colors) { *ACTIVE_COLORS.lock() = colors; }
/// Return the currently active desktop color palette.
pub fn active_colors() -> Colors { *ACTIVE_COLORS.lock() }
/// Return the structured design tokens for the active palette.
pub fn active_tokens() -> DesignTokens { active_colors().design_tokens() }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State { Normal, Hover, Pressed, Focused, Selected, Disabled, Loading, Error }

fn edge(p: Colors, s: State) -> (u32, u32) {
    match s {
        State::Hover => (p.accent, 190),
        State::Pressed => (p.accent, 255),
        State::Focused => (p.focus_ring(), 255),
        State::Selected => (p.text, 255),
        State::Disabled => (p.border(false), 140),
        State::Error => (p.error, 240),
        State::Loading => (p.accent2, 230),
        State::Normal => (p.border(false), 210),
    }
}

/// Draw a WCAG-compliant dual-tone focus ring around `(x, y, w, h)`.
pub fn focus_ring(c: &mut Canvas, p: Colors, x: i32, y: i32, w: i32, h: i32, r: i32) {
    let f = p.focus_tokens();
    let rw = f.ring_width_px as i32;
    c.stroke_rounded(x - rw, y - rw, w + rw * 2, h + rw * 2, r + rw, 1, f.ring_outer, 220);
    c.stroke_rounded(x - 1, y - 1, w + 2, h + 2, r + 1, rw, f.ring, 255);
}

/// Theme-aware glass/solid card: uses active theme palette & elevation tokens.
pub fn card(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, r: i32, alpha: u32, blur: usize, lit: bool) {
    themed_card(c, active_colors(), x, y, w, h, r, alpha, blur, lit);
}
pub fn themed_card(c: &mut Canvas, p: Colors, x: i32, y: i32, w: i32, h: i32, r: i32, alpha: u32, blur: usize, lit: bool) {
    let tok = p.design_tokens();
    let elev = tok.elevation.window;
    let vis = super::desktop::visual_settings();
    if elev.shadow_alpha > 0 && vis.shadows_enabled {
        c.soft_shadow(x, y, w, h, r, elev.shadow_radius as i32, elev.shadow_alpha as u32);
    }
    if p.is_high_contrast() {
        c.fill_rounded(x, y, w, h, [r; 4], p.surface, 255);
        c.stroke_rounded(x, y, w, h, r, elev.border_width as i32, p.border(lit), 255);
        return;
    }
    if p.is_light() {
        let a = alpha.max(tok.opacity.surface_tint as u32);
        c.fill_rounded(x, y, w, h, [r; 4], p.surface, a);
        c.stroke_rounded(x, y, w, h, r, if lit { 2 } else { 1 }, p.border(lit), elev.border_alpha as u32);
        return;
    }
    let eff_blur = super::desktop::effective_blur(blur);
    if eff_blur > 0 { c.blur(x, y, w, h, eff_blur); }
    c.fill_rounded(x, y, w, h, [r; 4], p.card_fill(), alpha);
    c.fill_rounded(x + 1, y + 1, w - 2, (h / 3).min(60), [(r - 1).max(0), (r - 1).max(0), 0, 0], 0xFFFFFF, 10);
    c.stroke_rounded(x, y, w, h, r, 1, p.border(lit), if lit { 220 } else { elev.border_alpha as u32 });
}

pub fn button(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, label: &str, s: State) {
    themed_button(c, active_colors(), x, y, w, h, label, s);
}
pub fn themed_button(c: &mut Canvas, p: Colors, x: i32, y: i32, w: i32, h: i32, label: &str, s: State) {
    let (e, a) = edge(p, s);
    let fill_a = match s { State::Pressed => 70, State::Hover | State::Focused => 50, State::Disabled => 14, _ => 28 };
    let fill_c = if s == State::Disabled { p.control_bg() } else { p.accent };
    let stroke_w = if s == State::Focused { p.focus_tokens().ring_width_px as i32 } else if s == State::Selected || p.is_high_contrast() { 2 } else { 1 };
    c.fill_rounded(x, y, w, h, [h / 2; 4], fill_c, fill_a);
    c.stroke_rounded(x, y, w, h, h / 2, stroke_w, e, a);
    let col = if s == State::Disabled { p.text2 } else { p.text };
    text::draw_center(c, x + w / 2, y + (h - text::line_h(Face::Semibold, 14)) / 2, w - 16, if s == State::Loading { "Working\u{2026}" } else { label }, Face::Semibold, 14, col);
}

/// Horizontal slider; `frac` 0..=1000.
pub fn slider(c: &mut Canvas, p: Colors, x: i32, y: i32, w: i32, frac: i32, s: State) {
    let f = frac.clamp(0, 1000); let cx = x + 9 + (w - 18) * f / 1000;
    c.fill_rounded(x, y - 3, w, 6, [3; 4], p.text, 34);
    for i in 0..(cx - x) { c.fill(x + i, y - 2, 1, 4, super::fb::lerp(p.accent, p.accent2, (i * 255 / w.max(1)) as u32)); }
    c.aa_disc(cx, y, 9, if s == State::Disabled { p.text2 } else { p.text });
    if matches!(s, State::Focused | State::Hover | State::Pressed) { c.aa_ring(cx, y, 12, 2, p.focus_ring()); }
}

pub fn switch(c: &mut Canvas, x: i32, y: i32, on: bool, s: State) {
    themed_switch(c, active_colors(), x, y, on, s);
}
pub fn themed_switch(c: &mut Canvas, p: Colors, x: i32, y: i32, on: bool, s: State) {
    c.fill_rounded(x, y, 44, 24, [12; 4], if on { p.accent } else { p.control_bg() }, if on { 235 } else { 255 });
    c.stroke_rounded(x, y, 44, 24, 12, 1, p.border(on), 220);
    if matches!(s, State::Focused | State::Hover) { c.stroke_rounded(x - 2, y - 2, 48, 28, 14, 2, p.focus_ring(), 230); }
    c.aa_disc(if on { x + 32 } else { x + 12 }, y + 12, 9, if on { p.on_accent() } else { p.text });
}

pub fn progress(c: &mut Canvas, x: i32, y: i32, w: i32, frac256: i32) {
    themed_progress(c, active_colors(), x, y, w, frac256);
}
pub fn themed_progress(c: &mut Canvas, p: Colors, x: i32, y: i32, w: i32, frac256: i32) {
    c.fill_rounded(x, y, w, 6, [3; 4], p.control_bg(), 210);
    let f = (w * frac256.clamp(0, 256) / 256).max(0);
    for i in 0..f { c.fill(x + i, y + 1, 1, 4, super::fb::lerp(p.accent, p.accent2, (i * 255 / w.max(1)) as u32)); }
}

/// Small status dot for success / warning / error / offline.
pub fn status(c: &mut Canvas, x: i32, y: i32, ok: Option<bool>) { themed_status(c, active_colors(), x, y, ok); }
pub fn themed_status(c: &mut Canvas, p: Colors, x: i32, y: i32, ok: Option<bool>) {
    c.aa_disc(x, y, 4, match ok { Some(true) => p.success, Some(false) => p.error, None => p.warning });
}

/// Kinetic Ripple: brief ring of feedback around a pressed control (age in ms, 0..240).
pub fn ripple(c: &mut Canvas, cx: i32, cy: i32, age: u64) { themed_ripple(c, active_colors(), cx, cy, age); }
pub fn themed_ripple(c: &mut Canvas, p: Colors, cx: i32, cy: i32, age: u64) {
    let dur = p.design_tokens().motion.ripple_ms as u64;
    if dur > 0 && age < dur {
        let r = 8 + age as i32 / 8;
        c.aa_ring(cx, cy, r, 2, super::fb::lerp(p.accent, p.background, (age * 255 / dur) as u32));
    }
}
