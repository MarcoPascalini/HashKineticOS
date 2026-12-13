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
}
