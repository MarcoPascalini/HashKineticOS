// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Framebuffer ownership, a software back buffer and drawing primitives.
use crate::sync::SpinLock;
use alloc::{vec, vec::Vec};
use font8x8::legacy::BASIC_LEGACY;

pub struct Fb { pub addr: u64, pub width: usize, pub height: usize, pub stride: usize, pub rgb: bool }
pub static FB: SpinLock<Option<Fb>> = SpinLock::new(None);

pub fn init(phys: u64, width: u32, height: u32, stride: u32, format: u32) {
    if phys == 0 { return; }
    *FB.lock() = Some(Fb { addr: crate::mm::phys_to_virt(phys), width: width as usize, height: height as usize, stride: stride as usize, rgb: format == 0 });
}
pub fn size() -> Option<(usize, usize)> { if let Some(size)=crate::drivers::virtio_gpu::size(){return Some(size);} FB.lock().as_ref().map(|f| (f.width, f.height)) }

pub const CHAR_W: usize = 8;
pub const CHAR_H: usize = 16;

/// Drawing target with clipping. Colours are 0xRRGGBB.
pub struct Canvas { pub buf: Vec<u32>, pub w: usize, pub h: usize, clip: (usize, usize, usize, usize), scratch: Vec<u32> }
impl Canvas {
    pub fn try_new(w:usize,h:usize)->Option<Self> { let mut buf=Vec::new();let n=w.checked_mul(h)?;buf.try_reserve_exact(n).ok()?;buf.resize(n,0);Some(Self{buf,w,h,clip:(0,0,w,h),scratch:Vec::new()}) }
    pub fn new(w: usize, h: usize) -> Self { Self { buf: vec![0; w * h], w, h, clip: (0, 0, w, h), scratch: Vec::new() } }
    pub fn set_clip(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let x0 = x.clamp(0, self.w as i32) as usize; let y0 = y.clamp(0, self.h as i32) as usize;
        let x1 = x.saturating_add(w).clamp(0, self.w as i32) as usize; let y1 = y.saturating_add(h).clamp(0, self.h as i32) as usize;
        self.clip = (x0, y0, x1, y1);
    }
    pub fn reset_clip(&mut self) { self.clip = (0, 0, self.w, self.h); }
    #[inline] pub fn put(&mut self, x: i32, y: i32, c: u32) {
        if x >= self.clip.0 as i32 && y >= self.clip.1 as i32 && (x as usize) < self.clip.2 && (y as usize) < self.clip.3 { self.buf[y as usize * self.w + x as usize] = c; }
    }
    pub fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        let x0 = x.max(self.clip.0 as i32); let y0 = y.max(self.clip.1 as i32);
        let x1 = x.saturating_add(w).min(self.clip.2 as i32); let y1 = y.saturating_add(h).min(self.clip.3 as i32);
        if x0 >= x1 || y0 >= y1 { return; }
        for row in y0..y1 { let o = row as usize * self.w; self.buf[o + x0 as usize..o + x1 as usize].fill(c); }
    }
    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        self.fill(x, y, w, 1, c); self.fill(x, y + h - 1, w, 1, c); self.fill(x, y, 1, h, c); self.fill(x + w - 1, y, 1, h, c);
    }
    /// Vertical gradient between two colours.
    pub fn vgradient(&mut self, x: i32, y: i32, w: i32, h: i32, top: u32, bottom: u32) {
        if w <= 0 || h <= 0 || x >= self.clip.2 as i32 || x.saturating_add(w) <= self.clip.0 as i32 { return; }
        if top == bottom { self.fill(x,y,w,h,top); return; }
        let start = (self.clip.1 as i32).saturating_sub(y).max(0);
        let end = h.max(1).min((self.clip.3 as i32).saturating_sub(y));
        for i in start..end { self.fill(x, y + i, w, 1, lerp(top, bottom, (i as u64 * 255 / h.max(1) as u64) as u32)); }
    }
    /// Alpha-blend a colour over the existing pixels (glass panels), alpha 0..=255.
    pub fn tint(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32, a: u32) {
        let x0 = x.max(self.clip.0 as i32); let y0 = y.max(self.clip.1 as i32);
        let x1 = x.saturating_add(w).min(self.clip.2 as i32); let y1 = y.saturating_add(h).min(self.clip.3 as i32);
        if x0 >= x1 || y0 >= y1 || a == 0 { return; }
        if a >= 255 { self.fill(x, y, w, h, c); return; }
        for row in y0..y1 { let o = row as usize * self.w; for px in &mut self.buf[o + x0.max(0) as usize..o + x1.max(x0) as usize] { *px = lerp(*px, c, a); } }
    }
    /// Real backdrop blur of whatever is already drawn in the region (frosted glass).
    pub fn blur(&mut self, x: i32, y: i32, w: i32, h: i32, radius: usize) {
        let mut s = core::mem::take(&mut self.scratch);
        hkos_kernel::glass::blur(&mut self.buf, self.w, self.h, x, y, w, h, radius, &mut s);
        self.scratch = s;
    }
    /// Antialiased coverage (0..=256) of pixel (px, py) for a rounded rect with per-corner radii
    /// [top-left, top-right, bottom-right, bottom-left].
    fn rr_cov(px: i32, py: i32, x: i32, y: i32, w: i32, h: i32, r: [i32; 4]) -> u32 {
        if px < x || py < y || px >= x + w || py >= y + h { return 0; }
        let (cx, cy, rad) = if px < x + r[0] && py < y + r[0] { (x + r[0], y + r[0], r[0]) }
            else if px >= x + w - r[1] && py < y + r[1] { (x + w - r[1], y + r[1], r[1]) }
            else if px >= x + w - r[2] && py >= y + h - r[2] { (x + w - r[2], y + h - r[2], r[2]) }
            else if px < x + r[3] && py >= y + h - r[3] { (x + r[3], y + h - r[3], r[3]) }
            else { return 256; };
        // Distance from the corner centre to the pixel centre in 1/32 px.
        let (dx, dy) = (2 * (px - cx) + 1, 2 * (py - cy) + 1);
        let d = isqrt((dx * dx + dy * dy) * 256);
        ((rad * 32 + 16 - d).clamp(0, 32) * 8) as u32
    }
    /// Antialiased filled rounded rectangle, colour c at alpha a, per-corner radii.
    pub fn fill_rounded(&mut self, x: i32, y: i32, w: i32, h: i32, r: [i32; 4], c: u32, a: u32) {
        let r = r.map(|v| v.clamp(0, w.min(h) / 2));
        let top = r[0].max(r[1]); let bot = r[2].max(r[3]);
        if h > top + bot { self.tint(x, y + top, w, h - top - bot, c, a); }
        for py in (y..y + top).chain((y + h - bot).max(y + top)..y + h) {
            let (lr, rr) = if py < y + top { (r[0], r[1]) } else { (r[2], r[3]) };
            let mid_x0 = x + lr;
            let mid_x1 = (x + w - rr).max(mid_x0);
            for px in x..mid_x0 { let cov = Self::rr_cov(px, py, x, y, w, h, r); if cov > 0 { self.blend(px, py, c, a * cov / 256); } }
            if mid_x1 > mid_x0 { self.tint(mid_x0, py, mid_x1 - mid_x0, 1, c, a); }
            for px in mid_x1..x + w { let cov = Self::rr_cov(px, py, x, y, w, h, r); if cov > 0 { self.blend(px, py, c, a * cov / 256); } }
        }
    }
    /// Antialiased rounded outline of thickness t (uniform radius).
    pub fn stroke_rounded(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, t: i32, c: u32, a: u32) {
        let r = r.clamp(0, w.min(h) / 2); let ri = (r - t).max(0);
        let rows = |py: i32| py < y + r.max(t) || py >= y + h - r.max(t);
        for py in y..y + h {
            if !rows(py) {
                for k in 0..t { self.blend(x + k, py, c, a); self.blend(x + w - 1 - k, py, c, a); }
                continue;
            }
            for px in x..x + w {
                let o = Self::rr_cov(px, py, x, y, w, h, [r; 4]);
                let i = Self::rr_cov(px, py, x + t, y + t, w - 2 * t, h - 2 * t, [ri; 4]);
                let cov = o.saturating_sub(i); if cov > 0 { self.blend(px, py, c, a * cov / 256); }
            }
        }
    }
    /// Soft layered shadow around a rounded rect (drawn outside it), offset downwards.
    pub fn soft_shadow(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, spread: i32, strength: u32) {
        for i in (1..=spread).rev() {
            let a = strength * (spread - i + 1) as u32 * 2 / (spread * (spread + 1)) as u32;
            self.stroke_rounded(x - i, y - i + spread / 3, w + 2 * i, h + 2 * i, r + i, 1, 0x000000, a.min(255));
        }
    }
    /// Antialiased filled circle.
    pub fn aa_disc(&mut self, cx: i32, cy: i32, r: i32, c: u32) { self.fill_rounded(cx - r, cy - r, 2 * r + 1, 2 * r + 1, [r; 4], c, 255); }
    /// Antialiased circle outline.
    pub fn aa_ring(&mut self, cx: i32, cy: i32, r: i32, t: i32, c: u32) { self.stroke_rounded(cx - r, cy - r, 2 * r + 1, 2 * r + 1, r, t, c, 255); }
    /// Antialiased line (Xiaolin Wu style, integer 8.8 fixed point).
    pub fn aa_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: u32, width: i32) {
        let (dx, dy) = (x1 - x0, y1 - y0); let n = dx.abs().max(dy.abs()).max(1);
        for k in 0..=n {
            let fx = x0 * 256 + dx * 256 * k / n; let fy = y0 * 256 + dy * 256 * k / n;
            for wv in 0..width.max(1) {
                let (ox, oy) = if dx.abs() > dy.abs() { (0, wv - width / 2) } else { (wv - width / 2, 0) };
                if dx.abs() > dy.abs() { let f = (fy & 255) as u32; self.blend(fx >> 8, (fy >> 8) + oy, c, 255 - f); self.blend(fx >> 8, (fy >> 8) + oy + 1, c, f); }
                else { let f = (fx & 255) as u32; self.blend((fx >> 8) + ox, fy >> 8, c, 255 - f); self.blend((fx >> 8) + ox + 1, fy >> 8, c, f); }
            }
        }
    }
    /// Filled circle.
    pub fn disc(&mut self, cx: i32, cy: i32, r: i32, c: u32) { for dy in -r..=r { let dx = isqrt(r * r - dy * dy); self.fill(cx - dx, cy + dy, dx * 2 + 1, 1, c); } }
    /// Circle outline of thickness t.
    pub fn ring(&mut self, cx: i32, cy: i32, r: i32, t: i32, c: u32) { for dy in -r..=r { for dx in -r..=r { let d = dx * dx + dy * dy; if d <= r * r && d > (r - t) * (r - t) { self.put(cx + dx, cy + dy, c); } } } }
    /// Rectangle outline with rounded corners of radius r.
    pub fn round_rect(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, c: u32) {
        self.fill(x + r, y, w - 2 * r, 1, c); self.fill(x + r, y + h - 1, w - 2 * r, 1, c); self.fill(x, y + r, 1, h - 2 * r, c); self.fill(x + w - 1, y + r, 1, h - 2 * r, c);
        for (ox, oy, sx, sy) in [(x + r, y + r, -1, -1), (x + w - 1 - r, y + r, 1, -1), (x + r, y + h - 1 - r, -1, 1), (x + w - 1 - r, y + h - 1 - r, 1, 1)] {
            for dy in 0..=r { for dx in 0..=r { let d = dx * dx + dy * dy; if d <= r * r && d > (r - 1) * (r - 1) { self.put(ox + sx * dx, oy + sy * dy, c); } } }
        }
    }
    pub fn glyph(&mut self, x: i32, y: i32, ch: u8, c: u32, scale: i32) {
        let g = BASIC_LEGACY[(ch & 0x7f) as usize];
        for (r, bits) in g.iter().enumerate() {
            for col in 0..8 {
                if bits & (1 << col) != 0 {
                    // 8x8 font stretched to 8x16 (times scale).
                    self.fill(x + col * scale, y + r as i32 * 2 * scale, scale, 2 * scale, c);
                }
            }
        }
    }
    /// Interface text (Inter 14 px logical, antialiased).
    pub fn text(&mut self, x: i32, y: i32, s: &str, c: u32) -> i32 { super::text::draw(self, x, y, s, super::text::Face::Regular, 14, c) }
    /// Larger interface text: scale 2 = 22 px semibold heading, 3+ = light display numerals.
    pub fn text_scaled(&mut self, x: i32, y: i32, s: &str, c: u32, scale: i32) -> i32 {
        use super::text::Face;
        match scale { 1 => self.text(x, y, s, c), 2 => super::text::draw(self, x, y, s, Face::Semibold, 22, c), n => super::text::draw(self, x, y, s, Face::Light, 14 * n, c) }
    }
    /// Per-pixel alpha blend respecting the clip (a = 0..=255).
    #[inline] pub fn blend(&mut self, x: i32, y: i32, c: u32, a: u32) {
        if x >= self.clip.0 as i32 && y >= self.clip.1 as i32 && (x as usize) < self.clip.2 && (y as usize) < self.clip.3 { let i = y as usize * self.w + x as usize; self.buf[i] = lerp(self.buf[i], c, a.min(255)); }
    }
    /// The original 8x16 bitmap font: panic screen and font-engine fallback only.
    pub fn bitmap_text(&mut self, x: i32, y: i32, s: &str, c: u32, scale: i32) -> i32 {
        let mut cx = x;
        for b in s.bytes() { self.glyph(cx, y, b, c, scale); cx += CHAR_W as i32 * scale; }
        cx
    }
    pub fn blit(&mut self, src: &[u32], sw: usize, sh: usize, x: i32, y: i32) {
        for row in 0..sh as i32 { let ty = y + row; if ty < 0 || ty as usize >= self.h { continue; }
            for col in 0..sw as i32 { let tx = x + col; let v = src[row as usize * sw + col as usize]; if v != TRANSPARENT { self.put(tx, ty, v); } } }
    }
}
pub const TRANSPARENT: u32 = 0xFF00FF;
#[inline(always)]
fn div255(v: u32) -> u32 { (v + 1 + (v >> 8)) >> 8 }
#[inline]
pub fn lerp(a: u32, b: u32, t: u32) -> u32 {
    let inv = 255 - t;
    let r = div255(((a >> 16) & 0xff) * inv + ((b >> 16) & 0xff) * t);
    let g = div255(((a >> 8) & 0xff) * inv + ((b >> 8) & 0xff) * t);
    let bl = div255((a & 0xff) * inv + (b & 0xff) * t);
    (r << 16) | (g << 8) | bl
}

/// Copy a canvas to the screen (converting channel order if needed).
pub fn present(c: &Canvas) {
    if crate::drivers::virtio_gpu::present(c, (0, 0, c.w as i32, c.h as i32)) { return; }
    let g = FB.lock();
    let Some(fb) = g.as_ref() else { return; };
    let w = c.w.min(fb.width); let h = c.h.min(fb.height);
    for y in 0..h {
        let src = &c.buf[y * c.w..y * c.w + w];
        let dst = unsafe { core::slice::from_raw_parts_mut((fb.addr as *mut u32).add(y * fb.stride), w) };
        if fb.rgb { for (d, s) in dst.iter_mut().zip(src) { *d = ((s & 0xff) << 16) | (s & 0xff00) | ((s >> 16) & 0xff); } }
        else { dst.copy_from_slice(src); }
    }
}

/// Copy only one clipped rectangle of the canvas to the screen (pointer-only and damage frames).
pub fn present_rect(c: &Canvas, r: (i32, i32, i32, i32)) {
    if crate::drivers::virtio_gpu::present(c, r) { return; }
    let g = FB.lock();
    let Some(fb) = g.as_ref() else { return; };
    let Some((x, y, w, h)) = hkos_kernel::damage::clip(r, c.w.min(fb.width) as i32, c.h.min(fb.height) as i32) else { return; };
    let (x, y, w, h) = (x as usize, y as usize, w as usize, h as usize);
    for row in y..y + h {
        let src = &c.buf[row * c.w + x..row * c.w + x + w];
        let dst = unsafe { core::slice::from_raw_parts_mut((fb.addr as *mut u32).add(row * fb.stride + x), w) };
        if fb.rgb { for (d, s) in dst.iter_mut().zip(src) { *d = ((s & 0xff) << 16) | (s & 0xff00) | ((s >> 16) & 0xff); } }
        else { dst.copy_from_slice(src); }
    }
}

/// Drain a coalesced `DamageList` and present only the clipped dirty rectangles.
pub fn present_damage(c: &Canvas, damage: &mut hkos_kernel::damage::DamageList) -> usize {
    let rects = damage.take_all();
    let n = rects.len();
    if n == 0 { return 0; }
    if crate::drivers::virtio_gpu::present_rects(c, &rects) { return n; }
    let g = FB.lock();
    let Some(fb) = g.as_ref() else { return n; };
    let (cw, ch) = (c.w.min(fb.width) as i32, c.h.min(fb.height) as i32);
    for r in rects {
        let Some((x, y, w, h)) = hkos_kernel::damage::clip(r, cw, ch) else { continue; };
        let (x, y, w, h) = (x as usize, y as usize, w as usize, h as usize);
        for row in y..y + h {
            let src = &c.buf[row * c.w + x..row * c.w + x + w];
            let dst = unsafe { core::slice::from_raw_parts_mut((fb.addr as *mut u32).add(row * fb.stride + x), w) };
            if fb.rgb { for (d, s) in dst.iter_mut().zip(src) { *d = ((s & 0xff) << 16) | (s & 0xff00) | ((s >> 16) & 0xff); } }
            else { dst.copy_from_slice(src); }
        }
    }
    n
}

/// Draw directly to the framebuffer (boot splash) without a back buffer.
pub fn panic_screen(what: &str) {
    unsafe { FB.force_unlock(); }
    let g = FB.lock();
    let Some(fb) = g.as_ref() else { return; };
    let (w, h) = (fb.width.min(800), 120usize.max(fb.height.min(120 + 16 * 12)));
    for y in 0..h { for x in 0..w { unsafe { core::ptr::write_volatile((fb.addr as *mut u32).add(y * fb.stride + x), 0x00AA0000); } } }
    drop(g);
    let mut c = Canvas::new(w, h);
    c.fill(0, 0, w as i32, h as i32, 0xAA0000);
    c.bitmap_text(16, 16, "HashKineticOS has stopped to protect your data.", 0xFFFFFF, 1);
    c.bitmap_text(16, 44, what, 0xFFFF80, 1);
    c.bitmap_text(16, 72, "Diagnostic details were written to the serial log. Last messages:", 0xFFFFFF, 1);
    let mut y = 100; crate::ui::boot::last_lines(11, |s| { if (y as usize) + 16 <= h { c.bitmap_text(16, y, s, 0xDDDDDD, 1); y += 16; } });
    let g = FB.lock();
    if let Some(fb) = g.as_ref() {
        for y in 0..h { for x in 0..w { let s = c.buf[y * w + x]; let v = if fb.rgb { ((s & 0xff) << 16) | (s & 0xff00) | ((s >> 16) & 0xff) } else { s };
            unsafe { core::ptr::write_volatile((fb.addr as *mut u32).add(y * fb.stride + x), v); } } }
    }
}

fn isqrt(v: i32) -> i32 { if v <= 0 { return 0; } let mut n = v as u32; let mut r = 0u32; let mut bit = 1u32 << 30; while bit > n { bit >>= 2; } while bit != 0 { if n >= r + bit { n -= r + bit; r = (r >> 1) + bit; } else { r >>= 1; } bit >>= 2; } r as i32 }
