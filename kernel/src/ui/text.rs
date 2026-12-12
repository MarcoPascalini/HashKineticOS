// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Antialiased vector text: Inter (interface) and JetBrains Mono (terminal), both SIL OFL,
//! rasterized by fontdue (MIT/Apache, no_std) with kerning, a bounded glyph cache, fallback to
//! the mono face for missing characters, DPI/accessibility scaling and measured fitting.
use super::fb::Canvas;
use crate::sync::SpinLock;
use alloc::{collections::BTreeMap, string::String, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering};
use fontdue::{Font, FontSettings};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Face { Regular, Semibold, Light, Mono }
static DATA: [&[u8]; 4] = [
    include_bytes!("../../assets/fonts/Inter-Regular.ttf"), include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../../assets/fonts/Inter-Light.ttf"), include_bytes!("../../assets/fonts/JetBrainsMono-Regular.ttf"),
];
struct Glyph { xmin: i32, ymin: i32, w: usize, h: usize, adv: f32, bits: Vec<u8> }
struct Engine { fonts: Vec<Font>, cache: BTreeMap<(Face, u16, char), Glyph> }
static ENGINE: SpinLock<Option<Engine>> = SpinLock::new(None);
/// Text scale in percent: display DPI × the user's text-size preference.
static SCALE: AtomicU32 = AtomicU32::new(100);
pub fn set_scale(pct: u32) { let old = SCALE.swap(pct.clamp(75, 300), Ordering::Relaxed); if old != pct { if let Some(e) = ENGINE.lock().as_mut() { e.cache.clear(); } } }
pub fn scale() -> u32 { SCALE.load(Ordering::Relaxed) }
/// Logical pixels → device pixels.
pub fn px(logical: i32) -> i32 { logical * scale() as i32 / 100 }

fn with<R>(f: impl FnOnce(&mut Engine) -> R) -> Option<R> {
    let mut g = ENGINE.lock();
    if g.is_none() {
        let mut fonts = Vec::new();
        for d in DATA { match Font::from_bytes(d, FontSettings::default()) { Ok(f) => fonts.push(f), Err(e) => { crate::kprintln!("HKOS_FONT_FAILED {}", e); return None; } } }
        crate::kprintln!("HKOS_FONTS_READY faces={} engine=fontdue", fonts.len());
        *g = Some(Engine { fonts, cache: BTreeMap::new() });
    }
    g.as_mut().map(f)
}
impl Engine {
    fn font_for(&self, face: Face, ch: char) -> (Face, &Font) {
        let f = &self.fonts[face as usize];
        if f.lookup_glyph_index(ch) != 0 || ch == ' ' { return (face, f); }
        (Face::Mono, &self.fonts[Face::Mono as usize])
    }
    fn glyph(&mut self, face: Face, size: u16, ch: char) -> &Glyph {
        let (rf, _) = self.font_for(face, ch);
        let ch = if self.fonts[rf as usize].lookup_glyph_index(ch) == 0 && ch != ' ' { '?' } else { ch };
        if self.cache.len() > 6000 { self.cache.clear(); }
        let fonts = &self.fonts;
        self.cache.entry((rf, size, ch)).or_insert_with(|| {
            let (m, bits) = fonts[rf as usize].rasterize(ch, size as f32);
            Glyph { xmin: m.xmin, ymin: m.ymin, w: m.width, h: m.height, adv: m.advance_width, bits }
        })
    }
    fn ascent(&self, face: Face, size: u16) -> i32 { self.fonts[face as usize].horizontal_line_metrics(size as f32).map(|m| m.ascent as i32).unwrap_or(size as i32) }
    fn kern(&self, face: Face, a: char, b: char, size: u16) -> f32 { self.fonts[face as usize].horizontal_kern(a, b, size as f32).unwrap_or(0.0) }
}
fn dev(size: i32) -> u16 { px(size).clamp(6, 400) as u16 }

/// Width in device pixels of `s` at logical `size`.
pub fn measure(s: &str, face: Face, size: i32) -> i32 {
    let sz = dev(size);
    with(|e| { let mut w = 0.0f32; let mut prev = None; for ch in s.chars() { if let Some(p) = prev { w += e.kern(face, p, ch, sz); } w += e.glyph(face, sz, ch).adv; prev = Some(ch); } w as i32 })
        .unwrap_or(s.chars().count() as i32 * 8)
}
/// Line height in device pixels.
pub fn line_h(_face: Face, size: i32) -> i32 { px(size) * 13 / 10 + 1 }
/// Draw `s` with its line box starting at `y`; returns the pen x after the text.
pub fn draw(c: &mut Canvas, x: i32, y: i32, s: &str, face: Face, size: i32, col: u32) -> i32 {
    let sz = dev(size);
    let r = with(|e| {
        let base = y + (line_h(face, size) - px(size)) / 2 + e.ascent(face, sz) - px(size) / 8;
        let mut pen = x as f32; let mut prev = None;
        for ch in s.chars() {
            if let Some(p) = prev { pen += e.kern(face, p, ch, sz); }
            let g = e.glyph(face, sz, ch);
            let gx = pen as i32 + g.xmin; let gy = base - g.h as i32 - g.ymin;
            for row in 0..g.h { for colm in 0..g.w { let a = g.bits[row * g.w + colm]; if a != 0 { c.blend(gx + colm as i32, gy + row as i32, col, a as u32); } } }
            pen += g.adv; prev = Some(ch);
        }
        pen as i32
    });
    match r { Some(v) => v, None => c.bitmap_text(x, y, s, col, 1) }
}
/// Draw text shortened with "…" so it never exceeds `max` device pixels.
pub fn draw_fit(c: &mut Canvas, x: i32, y: i32, s: &str, face: Face, size: i32, col: u32, max: i32) -> i32 {
    let t = fit(s, face, size, max); draw(c, x, y, &t, face, size, col)
}
pub fn fit(s: &str, face: Face, size: i32, max: i32) -> String { hkos_kernel::typography::fit(s, max, &|t| measure(t, face, size)) }
pub fn wrap(s: &str, face: Face, size: i32, max: i32) -> Vec<String> { hkos_kernel::typography::wrap(s, max, &|t| measure(t, face, size)) }
/// Wrapped paragraph clipped to the box; returns the number of lines drawn.
pub fn draw_wrapped(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, s: &str, face: Face, size: i32, col: u32) -> usize {
    let lh = line_h(face, size); let mut n = 0;
    for (i, l) in wrap(s, face, size, w).iter().enumerate() { let ly = y + i as i32 * lh; if ly + lh > y + h { break; } draw(c, x, ly, l, face, size, col); n += 1; }
    n
}
/// Centered single line, fitted to `w`.
pub fn draw_center(c: &mut Canvas, cx: i32, y: i32, w: i32, s: &str, face: Face, size: i32, col: u32) {
    let t = fit(s, face, size, w); let tw = measure(&t, face, size); draw(c, cx - tw / 2, y, &t, face, size, col);
}
/// Mono advance (terminal cell width) in device pixels.
pub fn mono_w(size: i32) -> i32 { measure("M", Face::Mono, size).max(1) }
