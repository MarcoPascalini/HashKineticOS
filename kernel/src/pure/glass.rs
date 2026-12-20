// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kinetic Glass rendering math: real backdrop blur (three box passes ≈ Gaussian, integer only
//! because the kernel is soft-float) and animation easing.

/// Blur the `rw`×`rh` region at (x, y) of a 0xRRGGBB buffer `w` pixels wide in place.
/// The region is clamped to the buffer; `scratch` is reused between calls.
pub fn blur(buf: &mut [u32], w: usize, h: usize, x: i32, y: i32, rw: i32, rh: i32, radius: usize, scratch: &mut alloc::vec::Vec<u32>) {
    let x0 = x.clamp(0, w as i32) as usize; let y0 = y.clamp(0, h as i32) as usize;
    let x1 = (x + rw).clamp(0, w as i32) as usize; let y1 = (y + rh).clamp(0, h as i32) as usize;
    if radius == 0 || x1 <= x0 || y1 <= y0 { return; }
    let (bw, bh) = (x1 - x0, y1 - y0);
    scratch.clear(); scratch.resize(bw.max(bh), 0);
    for _ in 0..3 {
        for row in y0..y1 { let o = row * w + x0; box_line(&mut buf[o..o + bw], 1, bw, radius, scratch); }
        for col in x0..x1 { let o = y0 * w + col; box_line(&mut buf[o..], w, bh, radius, scratch); }
    }
}
fn box_line(line: &mut [u32], step: usize, n: usize, r: usize, tmp: &mut [u32]) {
    for i in 0..n { tmp[i] = line[i * step]; }
    let at = |i: isize| tmp[i.clamp(0, n as isize - 1) as usize];
    let (mut sr, mut sg, mut sb) = (0u32, 0u32, 0u32);
    let r = r as isize; let d = (2 * r + 1) as u32;
    for i in -r..=r { let p = at(i); sr += p >> 16 & 0xff; sg += p >> 8 & 0xff; sb += p & 0xff; }
    for i in 0..n as isize {
        line[i as usize * step] = (sr / d) << 16 | (sg / d) << 8 | sb / d;
        let (a, b) = (at(i + r + 1), at(i - r));
        sr = sr + (a >> 16 & 0xff) - (b >> 16 & 0xff); sg = sg + (a >> 8 & 0xff) - (b >> 8 & 0xff); sb = sb + (a & 0xff) - (b & 0xff);
    }
}
/// Ease-out cubic progress 0..=256 for `elapsed` of `dur` milliseconds.
pub fn ease_out(elapsed: u64, dur: u64) -> u32 {
    if dur == 0 || elapsed >= dur { return 256; }
    let t = 256 - (elapsed * 256 / dur) as u32; 256 - t * t / 256 * t / 256
}

/// Adaptive Kinetic Glass quality tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassQuality {
    Low,
    Balanced,
    Ultra,
}

/// Blur radius, pass count, and translucency alpha (`0..=255`, higher = more opaque) for a quality tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlassProfile {
    pub quality: GlassQuality,
    pub blur_radius: usize,
    pub blur_passes: u8,
    pub translucency_alpha: u8,
}

/// Select a `GlassQuality` tier from runtime load, free RAM, battery, and `REDUCED_MOTION`.
pub fn select_glass_quality(
    cpu_load_pct: u8,
    free_ram_mb: u32,
    on_battery: bool,
    reduced_motion: bool,
) -> GlassQuality {
    if reduced_motion || cpu_load_pct >= 80 || free_ram_mb < 256 {
        GlassQuality::Low
    } else if on_battery || cpu_load_pct >= 50 || free_ram_mb < 1024 {
        GlassQuality::Balanced
    } else {
        GlassQuality::Ultra
    }
}

/// Return the deterministic blur-radius and translucency profile for a `GlassQuality` tier.
pub fn glass_profile(quality: GlassQuality) -> GlassProfile {
    match quality {
        GlassQuality::Low => GlassProfile {
            quality,
            blur_radius: 0,
            blur_passes: 0,
            translucency_alpha: 242,
        },
        GlassQuality::Balanced => GlassProfile {
            quality,
            blur_radius: 4,
            blur_passes: 2,
            translucency_alpha: 212,
        },
        GlassQuality::Ultra => GlassProfile {
            quality,
            blur_radius: 8,
            blur_passes: 3,
            translucency_alpha: 184,
        },
    }
}

/// Convenience helper combining `select_glass_quality` and `glass_profile`.
pub fn adaptive_glass_profile(
    cpu_load_pct: u8,
    free_ram_mb: u32,
    on_battery: bool,
    reduced_motion: bool,
) -> GlassProfile {
    glass_profile(select_glass_quality(cpu_load_pct, free_ram_mb, on_battery, reduced_motion))
}

/// Hardware-adaptive UI performance tier selected from machine capabilities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiPerformanceTier {
    LegacyLowSpec,
    Balanced,
    ModernUltra,
}

impl UiPerformanceTier {
    /// Whether backdrop blur is enabled for this hardware tier.
    pub fn blur_enabled(self) -> bool {
        !matches!(self, UiPerformanceTier::LegacyLowSpec)
    }

    /// Whether reduced motion is enabled by default for this hardware tier.
    pub fn reduced_motion(self) -> bool {
        matches!(self, UiPerformanceTier::LegacyLowSpec)
    }

    /// Default `GlassQuality` corresponding to this hardware tier.
    pub fn glass_quality(self) -> GlassQuality {
        match self {
            UiPerformanceTier::LegacyLowSpec => GlassQuality::Low,
            UiPerformanceTier::Balanced => GlassQuality::Balanced,
            UiPerformanceTier::ModernUltra => GlassQuality::Ultra,
        }
    }
}

/// Detect the appropriate `UiPerformanceTier` from total RAM, CPU core count, and HW GPU presence.
/// Auto-selects `LegacyLowSpec` (blur off & reduced motion) on old PCs with `ram_mb <= 2048` or
/// `cpu_cores <= 2` and no HW GPU.
pub fn detect_ui_tier(ram_mb: u64, cpu_cores: u8, has_hw_gpu: bool) -> UiPerformanceTier {
    if !has_hw_gpu && (ram_mb <= 2048 || cpu_cores <= 2) {
        UiPerformanceTier::LegacyLowSpec
    } else if has_hw_gpu && ram_mb >= 8192 && cpu_cores >= 4 {
        UiPerformanceTier::ModernUltra
    } else {
        UiPerformanceTier::Balanced
    }
}

// ---------------------------------------------------------------------------
// HKUX-02-04: Cached Blur Tiles, Surface Effect Budgets & Tunable Effect Params
// ---------------------------------------------------------------------------

/// Adjustable shadow, rounded-clip, blur, and translucency parameters for a visual profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectParams {
    pub blur_radius: usize,
    pub blur_passes: u8,
    pub translucency_alpha: u8,
    pub shadow_radius: u8,
    pub shadow_alpha: u8,
    pub shadow_offset_y: i8,
    pub corner_radius: u8,
    pub border_sheen_alpha: u8,
}

impl EffectParams {
    /// Return baseline effect parameters for a [`GlassQuality`] tier, respecting `reduced_motion`.
    pub const fn for_quality(quality: GlassQuality, reduced_motion: bool) -> Self {
        match quality {
            GlassQuality::Low => Self {
                blur_radius: 0,
                blur_passes: 0,
                translucency_alpha: 242,
                shadow_radius: 0,
                shadow_alpha: 0,
                shadow_offset_y: 0,
                corner_radius: 6,
                border_sheen_alpha: 0,
            },
            GlassQuality::Balanced => Self {
                blur_radius: if reduced_motion { 0 } else { 4 },
                blur_passes: if reduced_motion { 0 } else { 2 },
                translucency_alpha: 212,
                shadow_radius: 8,
                shadow_alpha: 90,
                shadow_offset_y: 4,
                corner_radius: 10,
                border_sheen_alpha: 12,
            },
            GlassQuality::Ultra => Self {
                blur_radius: if reduced_motion { 2 } else { 8 },
                blur_passes: if reduced_motion { 1 } else { 3 },
                translucency_alpha: 184,
                shadow_radius: 14,
                shadow_alpha: 130,
                shadow_offset_y: 6,
                corner_radius: 12,
                border_sheen_alpha: 20,
            },
        }
    }

    /// Return user-adjusted parameters with safe integer clamping (`0..=200%` scale, `-60..=60` alpha delta).
    pub fn adjusted(self, blur_scale_pct: u16, shadow_scale_pct: u16, translucency_delta: i16) -> Self {
        let bs = blur_scale_pct.min(200) as usize;
        let ss = shadow_scale_pct.min(200) as u32;
        let blur_radius = ((self.blur_radius * bs) / 100).min(16);
        let blur_passes = if blur_radius == 0 { 0 } else { self.blur_passes.max(1) };
        let shadow_radius = (((self.shadow_radius as u32) * ss) / 100).min(24) as u8;
        let shadow_alpha = if shadow_radius == 0 { 0 } else { (((self.shadow_alpha as u32) * ss) / 100).min(220) as u8 };
        let translucency_alpha = (self.translucency_alpha as i16 + translucency_delta.clamp(-60, 60)).clamp(120, 255) as u8;
        Self {
            blur_radius,
            blur_passes,
            translucency_alpha,
            shadow_radius,
            shadow_alpha,
            shadow_offset_y: if shadow_radius == 0 { 0 } else { self.shadow_offset_y },
            corner_radius: self.corner_radius,
            border_sheen_alpha: self.border_sheen_alpha,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectBudgetError {
    InvalidTile,
    PixelBudgetExceeded,
    ByteBudgetExceeded,
    TileLimitExceeded,
    Overflow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlurTileKey {
    pub surface_id: u32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub radius: u16,
    pub backdrop_gen: u64,
}

impl BlurTileKey {
    pub fn pixel_count(&self) -> Result<u64, EffectBudgetError> {
        if self.width == 0 || self.height == 0 {
            return Err(EffectBudgetError::InvalidTile);
        }
        u64::from(self.width)
            .checked_mul(u64::from(self.height))
            .ok_or(EffectBudgetError::Overflow)
    }

    pub fn byte_size(&self) -> Result<u64, EffectBudgetError> {
        self.pixel_count()?.checked_mul(4).ok_or(EffectBudgetError::Overflow)
    }

    fn intersects(&self, rx: i32, ry: i32, rw: i32, rh: i32) -> bool {
        if rw <= 0 || rh <= 0 {
            return false;
        }
        let ax1 = (self.x as i64).saturating_add(self.width as i64);
        let ay1 = (self.y as i64).saturating_add(self.height as i64);
        let bx1 = (rx as i64).saturating_add(rw as i64);
        let by1 = (ry as i64).saturating_add(rh as i64);
        (self.x as i64) < bx1 && (rx as i64) < ax1 && (self.y as i64) < by1 && (ry as i64) < ay1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CachedTile {
    key: BlurTileKey,
    bytes: u64,
    last_frame: u64,
}

/// Per-frame and total memory budget guarding cached blurred-backdrop tiles against runaway allocations.
#[derive(Clone, Debug)]
pub struct EffectBudget {
    max_bytes: u64,
    max_pixels_per_frame: u64,
    max_tiles: usize,
    used_bytes: u64,
    frame_pixels: u64,
    frame_seq: u64,
    tiles: alloc::vec::Vec<CachedTile>,
    hits: u64,
    misses: u64,
    rejected: u64,
}

impl EffectBudget {
    pub fn new(max_bytes: u64, max_pixels_per_frame: u64, max_tiles: usize) -> Self {
        Self {
            max_bytes,
            max_pixels_per_frame,
            max_tiles: max_tiles.max(1),
            used_bytes: 0,
            frame_pixels: 0,
            frame_seq: 0,
            tiles: alloc::vec::Vec::new(),
            hits: 0,
            misses: 0,
            rejected: 0,
        }
    }

    pub fn begin_frame(&mut self) {
        self.frame_seq = self.frame_seq.saturating_add(1);
        self.frame_pixels = 0;
    }

    /// Reserve or reuse a cached blur tile. Returns `Ok(true)` on cache hit (zero blur work),
    /// `Ok(false)` on cache miss successfully reserved within budget, or `Err` on runaway allocation.
    pub fn acquire_tile(&mut self, key: BlurTileKey) -> Result<bool, EffectBudgetError> {
        let pixels = key.pixel_count()?;
        let bytes = key.byte_size()?;
        if bytes > self.max_bytes {
            self.rejected = self.rejected.saturating_add(1);
            return Err(EffectBudgetError::ByteBudgetExceeded);
        }
        if let Some(t) = self.tiles.iter_mut().find(|t| t.key == key) {
            t.last_frame = self.frame_seq;
            self.hits = self.hits.saturating_add(1);
            return Ok(true);
        }
        let next_frame_px = self.frame_pixels.checked_add(pixels).ok_or(EffectBudgetError::Overflow)?;
        if next_frame_px > self.max_pixels_per_frame {
            self.rejected = self.rejected.saturating_add(1);
            return Err(EffectBudgetError::PixelBudgetExceeded);
        }
        // Replace stale tile for same surface_id if present.
        if let Some(pos) = self.tiles.iter().position(|t| t.key.surface_id == key.surface_id && t.key.x == key.x && t.key.y == key.y) {
            let old = self.tiles.remove(pos);
            self.used_bytes = self.used_bytes.saturating_sub(old.bytes);
        }
        while self.tiles.len() >= self.max_tiles || self.used_bytes.saturating_add(bytes) > self.max_bytes {
            let Some((lru, _)) = self
                .tiles
                .iter()
                .enumerate()
                .filter(|&(_, t)| t.last_frame < self.frame_seq)
                .min_by_key(|&(_, t)| t.last_frame)
            else {
                self.rejected = self.rejected.saturating_add(1);
                return Err(if self.tiles.len() >= self.max_tiles {
                    EffectBudgetError::TileLimitExceeded
                } else {
                    EffectBudgetError::ByteBudgetExceeded
                });
            };
            let ev = self.tiles.remove(lru);
            self.used_bytes = self.used_bytes.saturating_sub(ev.bytes);
        }
        self.used_bytes = self.used_bytes.saturating_add(bytes);
        self.frame_pixels = next_frame_px;
        self.misses = self.misses.saturating_add(1);
        self.tiles.push(CachedTile { key, bytes, last_frame: self.frame_seq });
        Ok(false)
    }

    pub fn invalidate_surface(&mut self, surface_id: u32) {
        let mut i = 0;
        while i < self.tiles.len() {
            if self.tiles[i].key.surface_id == surface_id {
                let rem = self.tiles.swap_remove(i);
                self.used_bytes = self.used_bytes.saturating_sub(rem.bytes);
            } else {
                i += 1;
            }
        }
    }

    /// Invalidate only cached blur tiles whose bounds intersect an underlying damaged region.
    pub fn invalidate_region(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let mut i = 0;
        while i < self.tiles.len() {
            if self.tiles[i].key.intersects(x, y, w, h) {
                let rem = self.tiles.swap_remove(i);
                self.used_bytes = self.used_bytes.saturating_sub(rem.bytes);
            } else {
                i += 1;
            }
        }
    }

    pub fn used_bytes(&self) -> u64 { self.used_bytes }
    pub fn tile_count(&self) -> usize { self.tiles.len() }
    pub fn hits(&self) -> u64 { self.hits }
    pub fn misses(&self) -> u64 { self.misses }
    pub fn rejected(&self) -> u64 { self.rejected }
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn blur_spreads_a_bright_pixel_and_keeps_flat_areas() {
        let (w, h) = (21, 21); let mut b = alloc::vec![0u32; w * h]; b[10 * w + 10] = 0xFFFFFF;
        let mut s = alloc::vec::Vec::new(); blur(&mut b, w, h, 0, 0, 21, 21, 2, &mut s);
        assert!(b[10 * w + 10] & 0xff < 0xff && b[10 * w + 10] & 0xff > 0); assert!(b[10 * w + 12] & 0xff > 0);
        let mut f = alloc::vec![0x204060u32; 64]; blur(&mut f, 8, 8, -5, -5, 50, 50, 3, &mut s); assert!(f.iter().all(|&p| p == 0x204060));
    }
    #[test] fn blur_stays_inside_its_region() {
        let mut b = alloc::vec![0u32; 100]; b[0] = 0xFFFFFF; let mut s = alloc::vec::Vec::new();
        blur(&mut b, 10, 10, 5, 5, 5, 5, 2, &mut s); assert_eq!(b[0], 0xFFFFFF);
    }
    #[test] fn easing_is_monotonic_and_bounded() {
        assert_eq!(ease_out(0, 200), 0); assert_eq!(ease_out(200, 200), 256); assert_eq!(ease_out(5, 0), 256);
        let mut last = 0; for t in 0..=200 { let e = ease_out(t, 200); assert!(e >= last && e <= 256); last = e; }
    }
    #[test] fn adaptive_glass_quality_scales_blur_and_translucency() {
        assert_eq!(select_glass_quality(15, 4096, false, false), GlassQuality::Ultra);
        assert_eq!(select_glass_quality(15, 4096, true, false), GlassQuality::Balanced);
        assert_eq!(select_glass_quality(60, 4096, false, false), GlassQuality::Balanced);
        assert_eq!(select_glass_quality(85, 4096, false, false), GlassQuality::Low);
        assert_eq!(select_glass_quality(10, 4096, false, true), GlassQuality::Low);

        let low = adaptive_glass_profile(90, 128, true, false);
        let bal = adaptive_glass_profile(55, 2048, false, false);
        let ult = adaptive_glass_profile(10, 4096, false, false);
        assert_eq!(low.blur_radius, 0);
        assert!(low.blur_radius < bal.blur_radius && bal.blur_radius < ult.blur_radius);
        assert!(low.translucency_alpha > bal.translucency_alpha && bal.translucency_alpha > ult.translucency_alpha);
    }
    #[test] fn detect_ui_tier_selects_legacy_balanced_and_ultra() {
        let legacy_ram = detect_ui_tier(2048, 4, false);
        assert_eq!(legacy_ram, UiPerformanceTier::LegacyLowSpec);
        assert!(!legacy_ram.blur_enabled());
        assert!(legacy_ram.reduced_motion());
        assert_eq!(glass_profile(legacy_ram.glass_quality()).blur_radius, 0);

        let legacy_cpu = detect_ui_tier(4096, 2, false);
        assert_eq!(legacy_cpu, UiPerformanceTier::LegacyLowSpec);

        let balanced = detect_ui_tier(4096, 4, false);
        assert_eq!(balanced, UiPerformanceTier::Balanced);
        assert!(balanced.blur_enabled());
        assert!(!balanced.reduced_motion());

        let ultra = detect_ui_tier(16384, 8, true);
        assert_eq!(ultra, UiPerformanceTier::ModernUltra);
        assert!(ultra.blur_enabled());
        assert!(!ultra.reduced_motion());
        assert_eq!(ultra.glass_quality(), GlassQuality::Ultra);
    }

    #[test] fn effect_budget_caches_invalidates_and_rejects_runaway_allocations() {
        let p = EffectParams::for_quality(GlassQuality::Ultra, false).adjusted(50, 0, 20);
        assert_eq!(p.blur_radius, 4);
        assert_eq!(p.shadow_radius, 0);
        assert_eq!(p.shadow_alpha, 0);
        assert_eq!(p.translucency_alpha, 204);

        let mut budget = EffectBudget::new(4096, 1500, 2);
        budget.begin_frame();
        // Runaway tile (>4096 bytes) rejected immediately.
        let huge = BlurTileKey { surface_id: 9, x: 0, y: 0, width: 64, height: 64, radius: 4, backdrop_gen: 1 };
        assert_eq!(budget.acquire_tile(huge), Err(EffectBudgetError::ByteBudgetExceeded));
        assert_eq!(budget.rejected(), 1);

        let t1 = BlurTileKey { surface_id: 1, x: 0, y: 0, width: 20, height: 20, radius: 4, backdrop_gen: 1 }; // 400px, 1600B
        assert_eq!(budget.acquire_tile(t1), Ok(false));
        assert_eq!(budget.acquire_tile(t1), Ok(true)); // cache hit, 0 extra frame pixels
        assert_eq!(budget.hits(), 1);

        // Second tile fits within 1500 px/frame; third overflows frame pixel budget.
        let t2 = BlurTileKey { surface_id: 2, x: 100, y: 0, width: 30, height: 30, radius: 4, backdrop_gen: 1 }; // 900px, 3600B (>4096 total on same frame)
        assert_eq!(budget.acquire_tile(t2), Err(EffectBudgetError::ByteBudgetExceeded));

        let t2_small = BlurTileKey { surface_id: 2, x: 100, y: 0, width: 20, height: 20, radius: 4, backdrop_gen: 1 }; // 400px, 1600B
        assert_eq!(budget.acquire_tile(t2_small), Ok(false));
        assert_eq!(budget.tile_count(), 2);

        // Region invalidation drops only t1, keeping t2_small cached.
        budget.invalidate_region(5, 5, 10, 10);
        assert_eq!(budget.tile_count(), 1);
        assert_eq!(budget.acquire_tile(t2_small), Ok(true));
    }
}
