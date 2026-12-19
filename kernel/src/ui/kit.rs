// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kinetic UI kit: shared glass controls so every native screen draws buttons, sliders,
//! switches, cards and progress the same way, with explicit interaction states.
use super::fb::Canvas;
use super::text::{self, Face};
// Colors come from the versioned Kinetic Glass Midnight tokens (pure/theme.rs); no local palettes.
use hkos_kernel::theme::MIDNIGHT as T;
pub const CYAN: u32 = T.accent; pub const CYAN_DIM: u32 = 0x0E6F8A; pub const VIOLET: u32 = T.accent2;
pub const NAVY: u32 = T.background; pub const SURFACE: u32 = T.surface; pub const NAVY2: u32 = 0x1A1446; pub const TEXT: u32 = T.text; pub const MUTED: u32 = T.text2;
pub const RED: u32 = T.error; pub const GREEN: u32 = T.success; pub const AMBER: u32 = T.warning;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State { Normal, Hover, Pressed, Focused, Selected, Disabled, Loading, Error }
fn edge(s: State) -> (u32, u32) { match s { State::Hover => (CYAN, 150), State::Pressed => (CYAN, 255), State::Focused | State::Selected => (CYAN, 230), State::Disabled => (0x3B4A66, 120), State::Error => (RED, 230), State::Loading => (VIOLET, 220), State::Normal => (0x3B5C8A, 200) } }

/// Frosted glass card: real blur of what is behind, tint at the configured opacity, soft shadow, lit edge.
pub fn card(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, r: i32, alpha: u32, blur: usize, lit: bool) {
    c.soft_shadow(x, y, w, h, r, 10, 120);
    if blur > 0 { c.blur(x, y, w, h, blur); }
    c.fill_rounded(x, y, w, h, [r; 4], super::fb::lerp(NAVY, SURFACE, 110), alpha);
    c.fill_rounded(x + 1, y + 1, w - 2, (h / 3).min(60), [r - 1, r - 1, 0, 0], 0xFFFFFF, 10); // top sheen
    c.stroke_rounded(x, y, w, h, r, 1, if lit { CYAN } else { 0x2A4A72 }, if lit { 210 } else { 200 });
}
pub fn button(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, label: &str, s: State) {
    themed_button(c, T, x, y, w, h, label, s);
}
pub fn themed_button(c: &mut Canvas, p: hkos_kernel::theme::Colors, x: i32, y: i32, w: i32, h: i32, label: &str, s: State) {
    let (e, a) = if s == State::Selected { (p.text, 255) } else { edge(s) };
    let fill = match s { State::Pressed => 70, State::Hover | State::Focused => 50, State::Disabled => 10, _ => 28 };
    c.fill_rounded(x, y, w, h, [h / 2; 4], if s == State::Disabled { 0x334155 } else { p.accent }, fill);
    c.stroke_rounded(x, y, w, h, h / 2, if s == State::Selected { 2 } else { 1 }, e, a);
    let col = if s == State::Disabled { p.text2 } else { p.text };
    text::draw_center(c, x + w / 2, y + (h - text::line_h(Face::Semibold, 14)) / 2, w - 16, if s == State::Loading { "Working\u{2026}" } else { label }, Face::Semibold, 14, col);
}
/// Horizontal slider; `frac` 0..=1000.
pub fn slider(c: &mut Canvas, p: hkos_kernel::theme::Colors, x: i32, y: i32, w: i32, frac: i32, s: State) {
    let f = frac.clamp(0, 1000); let cx = x + 9 + (w - 18) * f / 1000;
    c.fill_rounded(x, y - 3, w, 6, [3; 4], p.text, 30);
    for i in 0..(cx - x) { c.fill(x + i, y - 2, 1, 4, super::fb::lerp(p.accent, p.accent2, (i * 255 / w.max(1)) as u32)); }
    c.aa_disc(cx, y, 9, if s == State::Disabled { p.text2 } else { p.text });
    if matches!(s, State::Focused | State::Hover | State::Pressed) { c.aa_ring(cx, y, 12, 2, p.accent); }
}
pub fn switch(c: &mut Canvas, x: i32, y: i32, on: bool, s: State) {
    themed_switch(c, T, x, y, on, s);
}
pub fn themed_switch(c: &mut Canvas, p: hkos_kernel::theme::Colors, x: i32, y: i32, on: bool, s: State) {
    c.fill_rounded(x, y, 44, 24, [12; 4], if on { p.accent } else { p.background }, if on { 200 } else { 255 });
    if matches!(s, State::Focused | State::Hover) { c.stroke_rounded(x - 2, y - 2, 48, 28, 14, 2, p.accent, 200); }
    c.aa_disc(if on { x + 32 } else { x + 12 }, y + 12, 9, if on { p.background } else { p.text });
}
pub fn progress(c: &mut Canvas, x: i32, y: i32, w: i32, frac256: i32) {
    c.fill_rounded(x, y, w, 6, [3; 4], 0xFFFFFF, 28);
    let f = (w * frac256.clamp(0, 256) / 256).max(0);
    for i in 0..f { c.fill(x + i, y + 1, 1, 4, super::fb::lerp(CYAN, VIOLET, (i * 255 / w.max(1)) as u32)); }
}
/// Small status dot for success / warning / error / offline.
pub fn status(c: &mut Canvas, x: i32, y: i32, ok: Option<bool>) { c.aa_disc(x, y, 4, match ok { Some(true) => GREEN, Some(false) => RED, None => AMBER }); }
/// Kinetic Ripple: brief ring of feedback around a pressed control (age in ms, 0..240).
pub fn ripple(c: &mut Canvas, cx: i32, cy: i32, age: u64) { if age < 240 { let r = 8 + age as i32 / 8; c.aa_ring(cx, cy, r, 2, super::fb::lerp(CYAN, NAVY, (age * 255 / 240) as u32)); } }
