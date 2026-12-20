// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kinetic Glass design tokens: one centralized, versioned theme definition.
//! Every native screen takes its colors from here (via ui::kit), never from local constants.
use alloc::{format, string::String};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colors {
    pub background: u32, pub surface: u32, pub accent: u32, pub accent2: u32,
    pub text: u32, pub text2: u32, pub success: u32, pub warning: u32, pub error: u32,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme { pub name: String, pub version: u32, pub colors: Colors }

/// Menu ordering is shared with the Appearance page. Rendering never parses names.
pub const BUILTINS: [(&str, Colors); 7] = [
    ("Midnight", MIDNIGHT), ("Daylight", DAYLIGHT), ("High Contrast", HIGH_CONTRAST),
    ("Aurora", AURORA), ("Sunset Kinetic", SUNSET_KINETIC),
    ("Obsidian Gold", OBSIDIAN_GOLD), ("Cyber Glass", CYBER_GLASS),
];

#[test]
fn appearance_names_round_trip() {
    for (name, palette) in BUILTINS {
        assert_eq!(Theme::by_name(name).colors, palette);
        assert!(is_accessible_contrast(palette.text, palette.surface), "{name}");
        assert!(is_accessible_contrast(palette.text2, palette.surface), "{name}");
    }
}

/// Kinetic Glass — Midnight (approved dark palette).
pub const MIDNIGHT: Colors = Colors {
    background: 0x0B1220, surface: 0x142D48, accent: 0x06B6D4, accent2: 0x6354B8,
    text: 0xF1F5F9, text2: 0xB8CBDD, success: 0x10B981, warning: 0xF59E0B, error: 0xEF4444,
};
/// Kinetic Glass — Daylight (accessible light palette).
pub const DAYLIGHT: Colors = Colors {
    background: 0xF1F5F9, surface: 0xFFFFFF, accent: 0x0284C7, accent2: 0x4F46E5,
    text: 0x0F172A, text2: 0x334155, success: 0x047857, warning: 0xB45309, error: 0xB91C1C,
};
/// Kinetic Glass — High Contrast (WCAG AAA-oriented dark palette).
pub const HIGH_CONTRAST: Colors = Colors {
    background: 0x000000, surface: 0x111827, accent: 0x38BDF8, accent2: 0xC084FC,
    text: 0xFFFFFF, text2: 0xE2E8F0, success: 0x4ADE80, warning: 0xFACC15, error: 0xF87171,
};
/// Signature theme — Aurora (deep polar indigo with northern-lights teal & violet).
pub const AURORA: Colors = Colors {
    background: 0x07131E, surface: 0x102536, accent: 0x2DD4BF, accent2: 0x818CF8,
    text: 0xF0FDFA, text2: 0xA7F3D0, success: 0x34D399, warning: 0xFBBF24, error: 0xFB7185,
};
/// Signature theme — Sunset Kinetic (deep dusk plum with warm amber & coral).
pub const SUNSET_KINETIC: Colors = Colors {
    background: 0x1A0F1F, surface: 0x2D1A33, accent: 0xFB923C, accent2: 0xF472B6,
    text: 0xFFF7ED, text2: 0xFDBA74, success: 0x34D399, warning: 0xFACC15, error: 0xF87171,
};
/// Signature theme — Obsidian Gold (matte obsidian with brushed champagne gold).
pub const OBSIDIAN_GOLD: Colors = Colors {
    background: 0x0E0E11, surface: 0x1C1B22, accent: 0xEAB308, accent2: 0xD97706,
    text: 0xFAFAF9, text2: 0xD6D3D1, success: 0x22C55E, warning: 0xF59E0B, error: 0xEF4444,
};
/// Signature theme — Cyber Glass (deep cyber navy with electric cyan & magenta).
pub const CYBER_GLASS: Colors = Colors {
    background: 0x090B1A, surface: 0x151A36, accent: 0x22D3EE, accent2: 0xE879F9,
    text: 0xF8FAFC, text2: 0xC7D2FE, success: 0x4ADE80, warning: 0xFACC15, error: 0xFB7185,
};

/// Built-in procedural desktop wallpaper presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallpaperPreset {
    KineticWave,
    AuroraMesh,
    SunsetHorizon,
    ObsidianGrid,
    CyberPrism,
}

/// Active desktop wallpaper source: either a built-in preset or a validated custom image path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WallpaperSource {
    Preset(WallpaperPreset),
    CustomImage(String),
}

/// Validate a custom wallpaper image path (`.png`/`.bmp`/`.jpg`/`.jpeg`, no `..` or NUL traversal).
pub fn set_custom_wallpaper(path: &str) -> Result<WallpaperSource, &'static str> {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed.len() > 256 {
        return Err("invalid wallpaper path length");
    }
    if trimmed.bytes().any(|b| b == 0) || trimmed.contains("..") {
        return Err("path traversal or NUL byte rejected");
    }
    let lower = trimmed.to_ascii_lowercase();
    let valid_ext = [".png", ".bmp", ".jpg", ".jpeg"].iter().any(|ext| {
        lower.ends_with(ext) && lower.len() > ext.len()
            && !matches!(lower.as_bytes()[lower.len() - ext.len() - 1], b'/' | b'\\')
    });
    if !valid_ext {
        return Err("unsupported wallpaper image extension");
    }
    Ok(WallpaperSource::CustomImage(String::from(trimmed)))
}

/// Accessibility focus-ring and keyboard-only navigation contrast tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusTokens {
    /// Primary focus ring color (high contrast against `surface` and `background`).
    pub ring: u32,
    /// Outer halo / offset ring for dual-tone visibility on arbitrary surfaces.
    pub ring_outer: u32,
    /// Keyboard-focused item highlight background.
    pub kbd_focus_bg: u32,
    /// Foreground text color inside a keyboard-focused item.
    pub kbd_focus_fg: u32,
    /// Focus ring stroke width in pixels for keyboard-only navigation.
    pub ring_width_px: u8,
}

pub const MIDNIGHT_FOCUS: FocusTokens = FocusTokens {
    ring: 0xBAE6FD,
    ring_outer: 0x0B1220,
    kbd_focus_bg: 0x06B6D4,
    kbd_focus_fg: 0x0B1220,
    ring_width_px: 2,
};

pub const DAYLIGHT_FOCUS: FocusTokens = FocusTokens {
    ring: 0x082F49,
    ring_outer: 0xFFFFFF,
    kbd_focus_bg: 0x082F49,
    kbd_focus_fg: 0xFFFFFF,
    ring_width_px: 2,
};

pub const HIGH_CONTRAST_FOCUS: FocusTokens = FocusTokens {
    ring: 0xFACC15,
    ring_outer: 0x000000,
    kbd_focus_bg: 0xFFFFFF,
    kbd_focus_fg: 0x000000,
    ring_width_px: 3,
};

/// Spacing scale in logical pixels (4px base grid).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpacingTokens {
    pub xxs: u8, pub xs: u8, pub sm: u8, pub md: u8, pub lg: u8, pub xl: u8, pub xxl: u8,
}
/// Corner radius scale in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RadiusTokens {
    pub none: u8, pub sm: u8, pub md: u8, pub lg: u8, pub xl: u8, pub pill: u8,
}
/// Elevation layer styling: shadow radius/alpha and border width/alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ElevationLevel {
    pub shadow_radius: u8, pub shadow_alpha: u8, pub border_alpha: u8, pub border_width: u8,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ElevationTokens {
    pub flat: ElevationLevel, pub card: ElevationLevel, pub window: ElevationLevel,
    pub popup: ElevationLevel, pub modal: ElevationLevel,
}
/// Standard icon grid logical pixel sizes (16, 24, 32, 48, 96).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IconGridTokens { pub xs: u8, pub sm: u8, pub md: u8, pub lg: u8, pub xl: u8 }
impl IconGridTokens { pub const SIZES: [u8; 5] = [16, 24, 32, 48, 96]; }
/// Surface and state overlay alpha levels (0..=255).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpacityTokens {
    pub surface_tint: u8, pub hover_overlay: u8, pub pressed_overlay: u8,
    pub disabled_content: u8, pub veil: u8,
}
/// Motion durations in milliseconds (all zeroed when reduced motion is enabled).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MotionTokens {
    pub instant_ms: u16, pub fast_ms: u16, pub normal_ms: u16, pub slow_ms: u16, pub ripple_ms: u16,
}
impl MotionTokens {
    pub const fn effective(self, reduced_motion: bool) -> Self {
        if reduced_motion {
            MotionTokens { instant_ms: 0, fast_ms: 0, normal_ms: 0, slow_ms: 0, ripple_ms: 0 }
        } else { self }
    }
}
/// Typography size ramp in logical pixels and line-height percentage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TypographyTokens {
    pub caption: u8, pub body: u8, pub subtitle: u8, pub title: u8, pub display: u8, pub line_height_pct: u16,
}
/// Complete original HKOS visual identity design token bundle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DesignTokens {
    pub spacing: SpacingTokens, pub radius: RadiusTokens, pub elevation: ElevationTokens,
    pub icon_grid: IconGridTokens, pub opacity: OpacityTokens, pub focus: FocusTokens,
    pub motion: MotionTokens, pub typography: TypographyTokens,
}

pub const SPACING_DEFAULT: SpacingTokens = SpacingTokens { xxs: 2, xs: 4, sm: 8, md: 12, lg: 16, xl: 24, xxl: 32 };
pub const RADIUS_DEFAULT: RadiusTokens = RadiusTokens { none: 0, sm: 6, md: 10, lg: 14, xl: 20, pill: 255 };
pub const ICON_GRID_DEFAULT: IconGridTokens = IconGridTokens { xs: 16, sm: 24, md: 32, lg: 48, xl: 96 };
pub const MOTION_DEFAULT: MotionTokens = MotionTokens { instant_ms: 0, fast_ms: 120, normal_ms: 220, slow_ms: 320, ripple_ms: 240 };
pub const TYPOGRAPHY_DEFAULT: TypographyTokens = TypographyTokens { caption: 12, body: 14, subtitle: 16, title: 20, display: 36, line_height_pct: 135 };

pub const MIDNIGHT_TOKENS: DesignTokens = DesignTokens {
    spacing: SPACING_DEFAULT, radius: RADIUS_DEFAULT, icon_grid: ICON_GRID_DEFAULT,
    elevation: ElevationTokens {
        flat: ElevationLevel { shadow_radius: 0, shadow_alpha: 0, border_alpha: 160, border_width: 1 },
        card: ElevationLevel { shadow_radius: 8, shadow_alpha: 96, border_alpha: 200, border_width: 1 },
        window: ElevationLevel { shadow_radius: 10, shadow_alpha: 120, border_alpha: 210, border_width: 1 },
        popup: ElevationLevel { shadow_radius: 12, shadow_alpha: 140, border_alpha: 230, border_width: 1 },
        modal: ElevationLevel { shadow_radius: 16, shadow_alpha: 170, border_alpha: 255, border_width: 2 },
    },
    opacity: OpacityTokens { surface_tint: 191, hover_overlay: 28, pressed_overlay: 68, disabled_content: 110, veil: 90 },
    focus: MIDNIGHT_FOCUS, motion: MOTION_DEFAULT, typography: TYPOGRAPHY_DEFAULT,
};
pub const DAYLIGHT_TOKENS: DesignTokens = DesignTokens {
    spacing: SPACING_DEFAULT, radius: RADIUS_DEFAULT, icon_grid: ICON_GRID_DEFAULT,
    elevation: ElevationTokens {
        flat: ElevationLevel { shadow_radius: 0, shadow_alpha: 0, border_alpha: 200, border_width: 1 },
        card: ElevationLevel { shadow_radius: 6, shadow_alpha: 40, border_alpha: 220, border_width: 1 },
        window: ElevationLevel { shadow_radius: 8, shadow_alpha: 55, border_alpha: 235, border_width: 1 },
        popup: ElevationLevel { shadow_radius: 10, shadow_alpha: 70, border_alpha: 245, border_width: 1 },
        modal: ElevationLevel { shadow_radius: 14, shadow_alpha: 90, border_alpha: 255, border_width: 2 },
    },
    opacity: OpacityTokens { surface_tint: 250, hover_overlay: 22, pressed_overlay: 48, disabled_content: 120, veil: 64 },
    focus: DAYLIGHT_FOCUS, motion: MOTION_DEFAULT, typography: TYPOGRAPHY_DEFAULT,
};
pub const HIGH_CONTRAST_TOKENS: DesignTokens = DesignTokens {
    spacing: SPACING_DEFAULT, radius: RADIUS_DEFAULT, icon_grid: ICON_GRID_DEFAULT,
    elevation: ElevationTokens {
        flat: ElevationLevel { shadow_radius: 0, shadow_alpha: 0, border_alpha: 255, border_width: 2 },
        card: ElevationLevel { shadow_radius: 0, shadow_alpha: 0, border_alpha: 255, border_width: 2 },
        window: ElevationLevel { shadow_radius: 0, shadow_alpha: 0, border_alpha: 255, border_width: 2 },
        popup: ElevationLevel { shadow_radius: 0, shadow_alpha: 0, border_alpha: 255, border_width: 2 },
        modal: ElevationLevel { shadow_radius: 0, shadow_alpha: 0, border_alpha: 255, border_width: 3 },
    },
    opacity: OpacityTokens { surface_tint: 255, hover_overlay: 44, pressed_overlay: 80, disabled_content: 140, veil: 120 },
    focus: HIGH_CONTRAST_FOCUS, motion: MOTION_DEFAULT, typography: TYPOGRAPHY_DEFAULT,
};
pub const DEFAULT_TOKENS: DesignTokens = MIDNIGHT_TOKENS;

/// Structured WCAG 2.1 contrast self-check report for a theme palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContrastReport {
    pub text_on_bg_x10: u32, pub text_on_surface_x10: u32,
    pub text2_on_bg_x10: u32, pub text2_on_surface_x10: u32,
    pub ring_on_bg_x10: u32, pub ring_on_surface_x10: u32,
    pub kbd_focus_x10: u32, pub on_accent_x10: u32,
}
impl ContrastReport {
    pub fn all_aa_pass(&self) -> bool {
        self.text_on_bg_x10 >= WCAG_AA_NORMAL_X10
            && self.text_on_surface_x10 >= WCAG_AA_NORMAL_X10
            && self.text2_on_bg_x10 >= WCAG_AA_NORMAL_X10
            && self.text2_on_surface_x10 >= WCAG_AA_NORMAL_X10
            && self.ring_on_bg_x10 >= WCAG_AA_UI_X10
            && self.ring_on_surface_x10 >= WCAG_AA_UI_X10
            && self.kbd_focus_x10 >= WCAG_AA_NORMAL_X10
            && self.on_accent_x10 >= WCAG_AA_NORMAL_X10
    }
    pub fn all_aaa_text_pass(&self) -> bool {
        self.text_on_bg_x10 >= WCAG_AAA_NORMAL_X10
            && self.text_on_surface_x10 >= WCAG_AAA_NORMAL_X10
            && self.kbd_focus_x10 >= WCAG_AAA_NORMAL_X10
    }
}

/// Integer RGB blend: `t = 0` yields `a`, `t = 255` yields `b`.
pub const fn mix_rgb(a: u32, b: u32, t: u32) -> u32 {
    let t = if t > 255 { 255 } else { t };
    let inv = 255 - t;
    let r = (((a >> 16) & 0xFF) * inv + ((b >> 16) & 0xFF) * t) / 255;
    let g = (((a >> 8) & 0xFF) * inv + ((b >> 8) & 0xFF) * t) / 255;
    let bl = ((a & 0xFF) * inv + (b & 0xFF) * t) / 255;
    (r << 16) | (g << 8) | bl
}

/// Lookup canonical index in `BUILTINS` for a theme name (defaults to `0` = Midnight).
pub fn index_by_name(name: &str) -> usize {
    match name.trim().to_ascii_lowercase().as_str() {
        "daylight" | "light" | "kinetic glass daylight" => 1,
        "high contrast" | "high_contrast" | "high-contrast" | "hc" | "kinetic glass high contrast" => 2,
        "aurora" | "kinetic glass aurora" => 3,
        "sunset kinetic" | "sunset_kinetic" | "sunset-kinetic" | "sunset" | "kinetic glass sunset kinetic" => 4,
        "obsidian gold" | "obsidian_gold" | "obsidian-gold" | "obsidian" | "kinetic glass obsidian gold" => 5,
        "cyber glass" | "cyber_glass" | "cyber-glass" | "cyber" | "kinetic glass cyber glass" => 6,
        _ => 0,
    }
}
pub fn canonical_name(index: usize) -> &'static str { BUILTINS[index % BUILTINS.len()].0 }

/// WCAG 2.1 contrast thresholds scaled by 10.
pub const WCAG_AA_UI_X10: u32 = 30;
pub const WCAG_AA_NORMAL_X10: u32 = 45;
pub const WCAG_AAA_NORMAL_X10: u32 = 70;

// Linear sRGB, rounded to 16 bits. For x = channel / 255, use x / 12.92
// through 0.04045 and ((x + 0.055) / 1.055)^2.4 above. No floating point at runtime.
const LINEAR: [u16; 256] = [
    0, 20, 40, 60, 80, 99, 119, 139, 159, 179, 199, 219,
    241, 264, 288, 313, 340, 367, 396, 427, 458, 491, 526, 562,
    599, 637, 677, 718, 761, 805, 851, 898, 947, 997, 1048, 1101,
    1156, 1212, 1270, 1330, 1391, 1453, 1517, 1583, 1651, 1720, 1790, 1863,
    1937, 2013, 2090, 2170, 2250, 2333, 2418, 2504, 2592, 2681, 2773, 2866,
    2961, 3058, 3157, 3258, 3360, 3464, 3570, 3678, 3788, 3900, 4014, 4129,
    4247, 4366, 4488, 4611, 4736, 4864, 4993, 5124, 5257, 5392, 5530, 5669,
    5810, 5953, 6099, 6246, 6395, 6547, 6700, 6856, 7014, 7174, 7335, 7500,
    7666, 7834, 8004, 8177, 8352, 8528, 8708, 8889, 9072, 9258, 9445, 9635,
    9828, 10022, 10219, 10417, 10619, 10822, 11028, 11235, 11446, 11658, 11873, 12090,
    12309, 12530, 12754, 12980, 13209, 13440, 13673, 13909, 14146, 14387, 14629, 14874,
    15122, 15371, 15623, 15878, 16135, 16394, 16656, 16920, 17187, 17456, 17727, 18001,
    18277, 18556, 18837, 19121, 19407, 19696, 19987, 20281, 20577, 20876, 21177, 21481,
    21787, 22096, 22407, 22721, 23038, 23357, 23678, 24002, 24329, 24658, 24990, 25325,
    25662, 26001, 26344, 26688, 27036, 27386, 27739, 28094, 28452, 28813, 29176, 29542,
    29911, 30282, 30656, 31033, 31412, 31794, 32179, 32567, 32957, 33350, 33745, 34143,
    34544, 34948, 35355, 35764, 36176, 36591, 37008, 37429, 37852, 38278, 38706, 39138,
    39572, 40009, 40449, 40891, 41337, 41785, 42236, 42690, 43147, 43606, 44069, 44534,
    45002, 45473, 45947, 46423, 46903, 47385, 47871, 48359, 48850, 49344, 49841, 50341,
    50844, 51349, 51858, 52369, 52884, 53401, 53921, 54445, 54971, 55500, 56032, 56567,
    57105, 57646, 58190, 58737, 59287, 59840, 60396, 60955, 61517, 62082, 62650, 63221,
    63795, 64372, 64952, 65535,
];

fn luminance(rgb: u32) -> u32 {
    let channel = |shift: u32| LINEAR[((rgb >> shift) & 255) as usize] as u32;
    (channel(16) * 2126 + channel(8) * 7152 + channel(0) * 722 + 5000) / 10000
}

pub fn luminance_permille(rgb: u32) -> u32 {
    (luminance(rgb) * 1000 + 32767) / 65535
}

/// WCAG ratio in tenths, rounded down only after division.
pub fn contrast_ratio_x10(fg: u32, bg: u32) -> u32 {
    let a = luminance(fg) * 20 + 65535;
    let b = luminance(bg) * 20 + 65535;
    a.max(b) * 10 / a.min(b)
}

#[test]
fn srgb_contrast_thresholds() {
    assert_eq!(contrast_ratio_x10(0, 0xffffff), 210);
    assert_eq!(luminance_permille(0x808080), 216);
    assert!(is_accessible_contrast(0x767676, 0xffffff));
    assert!(!is_accessible_contrast(0x777777, 0xffffff));
}

/// Returns true when `fg` on `bg` meets >= 4.5:1 accessible contrast (WCAG AA normal text).
pub fn is_accessible_contrast(fg: u32, bg: u32) -> bool {
    contrast_ratio_x10(fg, bg) >= WCAG_AA_NORMAL_X10
}

/// Returns true when `fg` on `bg` meets >= 3.0:1 WCAG AA non-text UI / focus-indicator contrast.
pub fn meets_wcag_aa_ui(fg: u32, bg: u32) -> bool {
    contrast_ratio_x10(fg, bg) >= WCAG_AA_UI_X10
}

/// Returns true when `fg` on `bg` meets >= 7.0:1 WCAG AAA normal-text contrast.
pub fn meets_wcag_aaa(fg: u32, bg: u32) -> bool {
    contrast_ratio_x10(fg, bg) >= WCAG_AAA_NORMAL_X10
}
const KEYS: [&str; 9] = ["background", "surface", "accent", "accent2", "text", "text2", "success", "warning", "error"];
impl Colors {
    fn get(&self, i: usize) -> u32 { [self.background, self.surface, self.accent, self.accent2, self.text, self.text2, self.success, self.warning, self.error][i] }
    fn set(&mut self, i: usize, v: u32) { let f = [&mut self.background, &mut self.surface, &mut self.accent, &mut self.accent2, &mut self.text, &mut self.text2, &mut self.success, &mut self.warning, &mut self.error]; *f.into_iter().nth(i).unwrap() = v; }
    pub fn is_light(&self) -> bool { luminance_permille(self.surface) >= 500 }
    pub fn is_high_contrast(&self) -> bool { *self == HIGH_CONTRAST }
    pub fn focus_tokens(&self) -> FocusTokens {
        if self.is_light() { DAYLIGHT_FOCUS } else if self.is_high_contrast() { HIGH_CONTRAST_FOCUS } else { MIDNIGHT_FOCUS }
    }
    pub fn design_tokens(&self) -> DesignTokens {
        if self.is_light() { DAYLIGHT_TOKENS } else if self.is_high_contrast() { HIGH_CONTRAST_TOKENS } else { MIDNIGHT_TOKENS }
    }
    pub fn focus_ring(&self) -> u32 { self.focus_tokens().ring }
    pub fn border(&self, focused: bool) -> u32 {
        if focused { if self.is_high_contrast() { self.focus_ring() } else { self.accent } }
        else if self.is_high_contrast() { self.text }
        else if self.is_light() { 0xCBD5E1 }
        else { mix_rgb(self.surface, self.text2, 68) }
    }
    pub fn divider(&self) -> u32 {
        if self.is_high_contrast() { self.text2 } else if self.is_light() { 0xE2E8F0 } else { mix_rgb(self.background, self.surface, 175) }
    }
    pub fn card_fill(&self) -> u32 {
        if self.is_light() || self.is_high_contrast() { self.surface } else { mix_rgb(self.background, self.surface, 110) }
    }
    pub fn control_bg(&self) -> u32 {
        if self.is_light() { 0xE2E8F0 } else if self.is_high_contrast() { 0x1F2937 } else { mix_rgb(self.surface, self.background, 96) }
    }
    pub fn hover_tint(&self) -> u32 { if self.is_light() { 0x0F172A } else { 0xFFFFFF } }
    pub fn on_color(bg: u32) -> u32 {
        if contrast_ratio_x10(0xFFFFFF, bg) >= contrast_ratio_x10(0x000000, bg) { 0xFFFFFF } else { 0x000000 }
    }
    pub fn on_accent(&self) -> u32 { Self::on_color(self.accent) }
    pub fn validate_contrast(&self) -> ContrastReport {
        let f = self.focus_tokens();
        ContrastReport {
            text_on_bg_x10: contrast_ratio_x10(self.text, self.background),
            text_on_surface_x10: contrast_ratio_x10(self.text, self.surface),
            text2_on_bg_x10: contrast_ratio_x10(self.text2, self.background),
            text2_on_surface_x10: contrast_ratio_x10(self.text2, self.surface),
            ring_on_bg_x10: contrast_ratio_x10(f.ring, self.background),
            ring_on_surface_x10: contrast_ratio_x10(f.ring, self.surface),
            kbd_focus_x10: contrast_ratio_x10(f.kbd_focus_fg, f.kbd_focus_bg),
            on_accent_x10: contrast_ratio_x10(self.on_accent(), self.accent),
        }
    }
}
impl Theme {
    pub fn midnight() -> Theme { Theme { name: "Kinetic Glass Midnight".into(), version: 1, colors: MIDNIGHT } }
    pub fn daylight() -> Theme { Theme { name: "Kinetic Glass Daylight".into(), version: 1, colors: DAYLIGHT } }
    pub fn high_contrast() -> Theme { Theme { name: "Kinetic Glass High Contrast".into(), version: 1, colors: HIGH_CONTRAST } }
    pub fn aurora() -> Theme { Theme { name: "Kinetic Glass Aurora".into(), version: 1, colors: AURORA } }
    pub fn sunset_kinetic() -> Theme { Theme { name: "Kinetic Glass Sunset Kinetic".into(), version: 1, colors: SUNSET_KINETIC } }
    pub fn obsidian_gold() -> Theme { Theme { name: "Kinetic Glass Obsidian Gold".into(), version: 1, colors: OBSIDIAN_GOLD } }
    pub fn cyber_glass() -> Theme { Theme { name: "Kinetic Glass Cyber Glass".into(), version: 1, colors: CYBER_GLASS } }
    pub fn by_name(name: &str) -> Theme {
        match name.trim().to_ascii_lowercase().as_str() {
            "daylight" | "light" => Theme::daylight(),
            "high contrast" | "high_contrast" | "high-contrast" | "hc" => Theme::high_contrast(),
            "aurora" => Theme::aurora(),
            "sunset kinetic" | "sunset_kinetic" | "sunset-kinetic" | "sunset" => Theme::sunset_kinetic(),
            "obsidian gold" | "obsidian_gold" | "obsidian-gold" | "obsidian" => Theme::obsidian_gold(),
            "cyber glass" | "cyber_glass" | "cyber-glass" | "cyber" => Theme::cyber_glass(),
            _ => Theme::midnight(),
        }
    }
    pub fn with_accent(mut self, accent: u32) -> Self {
        self.colors.accent = accent & 0x00FF_FFFF;
        self
    }
    /// Accessibility focus-ring and keyboard-only navigation tokens for this theme.
    pub fn focus_tokens(&self) -> FocusTokens { self.colors.focus_tokens() }
    /// Structured HKOS design tokens (spacing, radii, elevation, icon grid, opacity, focus, motion).
    pub fn design_tokens(&self) -> DesignTokens { self.colors.design_tokens() }
    pub fn is_light(&self) -> bool { self.colors.is_light() }
    pub fn is_high_contrast(&self) -> bool { self.colors.is_high_contrast() }
    /// JSON form used for theme files (`{"name":..,"version":..,"colors":{..}}`).
    pub fn to_json(&self) -> String {
        let mut s = format!("{{\n  \"name\": \"{}\",\n  \"version\": {},\n  \"colors\": {{\n", self.name, self.version);
        for (i, k) in KEYS.iter().enumerate() { s += &format!("    \"{}\": \"#{:06X}\"{}\n", k, self.colors.get(i), if i + 1 < KEYS.len() { "," } else { "" }); }
        s + "  }\n}\n"
    }
    /// Lenient reader for that form: unknown keys are ignored, bad or missing colors keep Midnight values.
    pub fn from_json(text: &str) -> Theme {
        let mut t = Theme::midnight();
        for raw in text.split([',', '\n', '{', '}']).take(256) {
            let Some((k, v)) = raw.split_once(':') else { continue; };
            let k = k.trim().trim_matches('"'); let v = v.trim().trim_matches('"');
            match k {
                "name" if !v.is_empty() && v.len() <= 64 => t.name = v.into(),
                "version" => if let Ok(n) = v.parse() { t.version = n; },
                _ => if let Some(i) = KEYS.iter().position(|x| *x == k) {
                    if let Some(h) = v.strip_prefix('#').filter(|h| h.len() == 6) { if let Ok(n) = u32::from_str_radix(h, 16) { t.colors.set(i, n); } }
                },
            }
        }
        t
    }
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn midnight_uses_the_approved_hex_values() {
        let c = MIDNIGHT;
        assert_eq!([c.background, c.surface, c.accent, c.accent2, c.text, c.text2, c.success, c.warning, c.error],
            [0x0B1220, 0x142D48, 0x06B6D4, 0x6354B8, 0xF1F5F9, 0xB8CBDD, 0x10B981, 0xF59E0B, 0xEF4444]);
    }
    #[test] fn json_round_trips_and_rejects_bad_colors() {
        let mut t = Theme::midnight(); t.colors.accent = 0x123456; t.version = 2;
        assert_eq!(Theme::from_json(&t.to_json()), t);
        let b = Theme::from_json("{\"accent\": \"#XYZ\", \"error\": \"#00FF00\", \"bogus\": 1}");
        assert_eq!((b.colors.accent, b.colors.error), (0x06B6D4, 0x00FF00));
    }
    #[test] fn palettes_meet_accessible_contrast_and_select_by_name() {
        for t in [Theme::midnight(), Theme::daylight(), Theme::high_contrast()] {
            assert!(is_accessible_contrast(t.colors.text, t.colors.background), "bg contrast for {}", t.name);
            assert!(is_accessible_contrast(t.colors.text, t.colors.surface), "surface contrast for {}", t.name);
        }
        assert_eq!(Theme::by_name("light"), Theme::daylight());
        assert_eq!(Theme::by_name("high-contrast"), Theme::high_contrast());
        assert_eq!(Theme::by_name("unknown"), Theme::midnight());
        assert_eq!(Theme::midnight().with_accent(0xFF112233).colors.accent, 0x112233);
    }
    #[test] fn wcag_aa_and_aaa_contrast_and_focus_tokens_hold() {
        for t in [Theme::midnight(), Theme::daylight(), Theme::high_contrast()] {
            let f = t.focus_tokens();
            assert!(f.ring_width_px >= 2, "ring width for {}", t.name);
            assert!(meets_wcag_aa_ui(f.ring, t.colors.background), "ring/bg for {}", t.name);
            assert!(meets_wcag_aa_ui(f.ring, t.colors.surface), "ring/surface for {}", t.name);
            assert!(is_accessible_contrast(f.kbd_focus_fg, f.kbd_focus_bg), "kbd focus text for {}", t.name);
            assert!(is_accessible_contrast(t.colors.text, t.colors.background), "AA text/bg for {}", t.name);
            assert!(is_accessible_contrast(t.colors.text, t.colors.surface), "AA text/surface for {}", t.name);
        }
        let hc = Theme::high_contrast();
        let hcf = hc.focus_tokens();
        assert!(hcf.ring_width_px >= 3);
        assert!(meets_wcag_aaa(hc.colors.text, hc.colors.background));
        assert!(meets_wcag_aaa(hc.colors.text, hc.colors.surface));
        assert!(meets_wcag_aaa(hcf.kbd_focus_fg, hcf.kbd_focus_bg));
        assert!(meets_wcag_aaa(hcf.ring, hc.colors.background));
    }
    #[test] fn signature_themes_pass_wcag_aa_and_resolve_by_name() {
        let cases = [
            ("aurora", Theme::aurora()),
            ("sunset_kinetic", Theme::sunset_kinetic()),
            ("obsidian-gold", Theme::obsidian_gold()),
            ("cyber_glass", Theme::cyber_glass()),
        ];
        for (key, t) in cases {
            assert_eq!(Theme::by_name(key), t);
            assert!(is_accessible_contrast(t.colors.text, t.colors.background), "AA text/bg for {}", t.name);
            assert!(is_accessible_contrast(t.colors.text, t.colors.surface), "AA text/surface for {}", t.name);
            assert!(is_accessible_contrast(t.colors.text2, t.colors.background), "AA text2/bg for {}", t.name);
            let f = t.focus_tokens();
            assert!(meets_wcag_aa_ui(f.ring, t.colors.background), "ring/bg for {}", t.name);
            assert!(meets_wcag_aa_ui(f.ring, t.colors.surface), "ring/surface for {}", t.name);
        }
    }
    #[test] fn custom_wallpaper_validates_extension_and_rejects_traversal() {
        let _preset = WallpaperSource::Preset(WallpaperPreset::AuroraMesh);
        assert_eq!(
            set_custom_wallpaper("/home/wallpapers/hero.PNG"),
            Ok(WallpaperSource::CustomImage("/home/wallpapers/hero.PNG".into()))
        );
        assert!(set_custom_wallpaper("/home/bg.bmp").is_ok());
        assert!(set_custom_wallpaper("/home/bg.jpg").is_ok());
        assert!(set_custom_wallpaper("/home/bg.jpeg").is_ok());
        assert!(set_custom_wallpaper("../secret.png").is_err());
        assert!(set_custom_wallpaper("/home/../etc/bg.jpg").is_err());
        assert!(set_custom_wallpaper("/home/bg.png\0.txt").is_err());
        assert!(set_custom_wallpaper("/home/bg.svg").is_err());
        assert!(set_custom_wallpaper("/home/.png").is_err());
        assert!(set_custom_wallpaper("").is_err());
    }
    #[test] fn design_tokens_and_all_palettes_pass_wcag_self_check() {
        for (idx, (name, palette)) in BUILTINS.iter().enumerate() {
            assert_eq!(index_by_name(name), idx, "index_by_name({name})");
            assert_eq!(canonical_name(idx), *name);
            let report = palette.validate_contrast();
            assert!(report.all_aa_pass(), "WCAG AA self-check failed for {name}: {:?}", report);
            let tok = palette.design_tokens();
            assert!(tok.spacing.xs < tok.spacing.sm && tok.spacing.sm < tok.spacing.lg);
            assert_eq!(IconGridTokens::SIZES, [16, 24, 32, 48, 96]);
            assert!(tok.radius.sm < tok.radius.md && tok.radius.md < tok.radius.xl);
            assert!(tok.focus.ring_width_px >= 2);
            let rm = tok.motion.effective(true);
            assert_eq!((rm.fast_ms, rm.normal_ms, rm.slow_ms, rm.ripple_ms), (0, 0, 0, 0));
            assert!(tok.motion.effective(false).normal_ms > 0);
        }
        assert!(DAYLIGHT.is_light() && !MIDNIGHT.is_light() && !HIGH_CONTRAST.is_light());
        assert!(HIGH_CONTRAST.is_high_contrast());
        assert!(HIGH_CONTRAST.validate_contrast().all_aaa_text_pass());
        assert_eq!(HIGH_CONTRAST.design_tokens().elevation.window.border_width, 2);
        assert_eq!(DAYLIGHT.card_fill(), DAYLIGHT.surface);
        assert_eq!(HIGH_CONTRAST.card_fill(), HIGH_CONTRAST.surface);
        // Custom accent override keeps WCAG-readable on_accent foreground.
        for accent in [0x000000, 0xFFFFFF, 0x06B6D4, 0x0284C7, 0xFACC15, 0x7C3AED, 0xEF4444] {
            let t = Theme::daylight().with_accent(accent);
            assert!(is_accessible_contrast(t.colors.on_accent(), t.colors.accent));
        }
    }
}
