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

/// WCAG 2.1 contrast thresholds scaled by 10.
pub const WCAG_AA_UI_X10: u32 = 30;
pub const WCAG_AA_NORMAL_X10: u32 = 45;
pub const WCAG_AAA_NORMAL_X10: u32 = 70;

/// Integer relative luminance approximation (0..=1000) for soft-float kernel use.
pub fn luminance_permille(rgb: u32) -> u32 {
    let r = (rgb >> 16) & 0xFF;
    let g = (rgb >> 8) & 0xFF;
    let b = rgb & 0xFF;
    // Rec. 709 luma weights (2126, 7152, 722) scaled to 0..=1000.
    (r * 2126 + g * 7152 + b * 722) / 2550
}

/// Integer contrast ratio * 10 (e.g. 45 == 4.5:1) between two 0xRRGGBB colors.
pub fn contrast_ratio_x10(fg: u32, bg: u32) -> u32 {
    let l1 = luminance_permille(fg);
    let l2 = luminance_permille(bg);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    ((hi + 50) * 10) / (lo + 50)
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
            "high_contrast" | "high-contrast" | "hc" => Theme::high_contrast(),
            "aurora" => Theme::aurora(),
            "sunset_kinetic" | "sunset-kinetic" | "sunset" => Theme::sunset_kinetic(),
            "obsidian_gold" | "obsidian-gold" | "obsidian" => Theme::obsidian_gold(),
            "cyber_glass" | "cyber-glass" | "cyber" => Theme::cyber_glass(),
            _ => Theme::midnight(),
        }
    }
    pub fn with_accent(mut self, accent: u32) -> Self {
        self.colors.accent = accent & 0x00FF_FFFF;
        self
    }
    /// Accessibility focus-ring and keyboard-only navigation tokens for this theme.
    pub fn focus_tokens(&self) -> FocusTokens {
        if self.colors == DAYLIGHT {
            DAYLIGHT_FOCUS
        } else if self.colors == HIGH_CONTRAST {
            HIGH_CONTRAST_FOCUS
        } else {
            MIDNIGHT_FOCUS
        }
    }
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
}
