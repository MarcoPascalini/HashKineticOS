// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Desktop branding assets: the HKOS "H" mark and the Aurora Ring wallpaper (tools/brand/desktop.py).
use super::fb::{self, Canvas};
use crate::sync::SpinLock;
use alloc::vec::Vec;
pub use hkos_kernel::icons::{IconCacheStats, IconId, IconPalette};

static ICON_CACHE: SpinLock<hkos_kernel::icons::IconCache> =
    SpinLock::new(hkos_kernel::icons::IconCache::with_defaults());
static LOGO: &[u8] = include_bytes!("../../assets/logo.bin");
static WALL: &[u8] = include_bytes!("../../assets/wallpaper.qoi");
/// Logo scaled to `size` px as ARGB (straight alpha), bilinear.
pub fn logo(size: usize) -> Vec<u32> {
    let (w, h) = (u16::from_le_bytes([LOGO[4], LOGO[5]]) as usize, u16::from_le_bytes([LOGO[6], LOGO[7]]) as usize);
    let px = |x: usize, y: usize| { let i = 8 + (y.min(h - 1) * w + x.min(w - 1)) * 4; [LOGO[i] as u32, LOGO[i + 1] as u32, LOGO[i + 2] as u32, LOGO[i + 3] as u32] };
    let mut out = Vec::with_capacity(size * size);
    for y in 0..size { for x in 0..size {
        // Box filter over the source area (good for big downscales).
        let (x0, x1) = (x * w / size, ((x + 1) * w / size).max(x * w / size + 1)); let (y0, y1) = (y * h / size, ((y + 1) * h / size).max(y * h / size + 1));
        let mut acc = [0u32; 4]; let mut n = 0;
        for sy in y0..y1 { for sx in x0..x1 { let p = px(sx, sy); for k in 0..3 { acc[k] += p[k] * p[3]; } acc[3] += p[3]; n += 1; } }
        let a = acc[3] / n.max(1); let c = |k: usize| if acc[3] == 0 { 0 } else { acc[k] / acc[3] };
        out.push(a << 24 | c(2) << 16 | c(1) << 8 | c(0));
    } }
    out
}
pub fn blit_alpha(c: &mut Canvas, img: &[u32], size: usize, x: i32, y: i32) {
    for yy in 0..size { for xx in 0..size { let p = img[yy * size + xx]; let a = p >> 24; if a > 0 { c.blend(x + xx as i32, y + yy as i32, p & 0xFFFFFF, a); } } }
}
/// Wallpaper scaled to cover w x h (centre crop, bilinear). None if the asset is damaged.
pub fn wallpaper(w: usize, h: usize) -> Option<Vec<u32>> {
    let (sw, sh, src) = hkos_kernel::qoi::decode(WALL)?;
    // cover: scale = max(w/sw, h/sh) in 16.16
    let sc = ((w << 16) / sw).max((h << 16) / sh).max(1);
    let (cw, ch) = ((w << 16) / sc, (h << 16) / sc); let (ox, oy) = ((sw - cw.min(sw)) / 2, (sh - ch.min(sh)) / 2);
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        let fy = (oy << 8) + (y << 8) * ch / h; let (y0, ty) = ((fy >> 8).min(sh - 1), (fy & 255) as u32); let y1 = (y0 + 1).min(sh - 1);
        for x in 0..w {
            let fx = (ox << 8) + (x << 8) * cw / w; let (x0, tx) = ((fx >> 8).min(sw - 1), (fx & 255) as u32); let x1 = (x0 + 1).min(sw - 1);
            let top = fb::lerp(src[y0 * sw + x0], src[y0 * sw + x1], tx); let bot = fb::lerp(src[y1 * sw + x0], src[y1 * sw + x1], tx);
            out.push(fb::lerp(top, bot, ty));
        }
    }
    Some(out)
}

/// Draw a cached scalable vector icon onto a `Canvas` at `(x, y)`.
pub fn draw_icon(c: &mut Canvas, id: IconId, size: u16, x: i32, y: i32, palette: &IconPalette) {
    let mut cache = ICON_CACHE.lock();
    let icon = cache.get_or_rasterize(id, size, palette);
    blit_alpha(c, &icon.pixels, icon.size as usize, x, y);
}

/// Draw a cached vector icon resolved by string name (falls back to `IconId::Fallback` if missing).
pub fn draw_icon_named(c: &mut Canvas, name: &str, size: u16, x: i32, y: i32, palette: &IconPalette) {
    draw_icon(c, IconId::from_name(name), size, x, y, palette);
}

/// Draw a cached vector icon scaled by the active UI text/DPI scale factor.
pub fn draw_icon_scaled(c: &mut Canvas, id: IconId, logical_size: u16, x: i32, y: i32, palette: &IconPalette) {
    let dev = super::text::px(logical_size as i32).clamp(
        hkos_kernel::icons::MIN_ICON_SIZE as i32,
        hkos_kernel::icons::MAX_ICON_SIZE as i32,
    ) as u16;
    draw_icon(c, id, dev, x, y, palette);
}

/// Draw a cached vector icon directly onto a raw RGB (`0x00RRGGBB`) framebuffer slice.
pub fn draw_icon_to_slice(
    dst: &mut [u32],
    dst_w: usize,
    dst_h: usize,
    id: IconId,
    size: u16,
    x: i32,
    y: i32,
    palette: &IconPalette,
) {
    let mut cache = ICON_CACHE.lock();
    let icon = cache.get_or_rasterize(id, size, palette);
    hkos_kernel::icons::blit_to_slice(dst, dst_w, dst_h, icon, x, y);
}

pub fn icon_cache_stats() -> IconCacheStats {
    ICON_CACHE.lock().stats()
}

pub fn clear_icon_cache() {
    ICON_CACHE.lock().clear();
}
