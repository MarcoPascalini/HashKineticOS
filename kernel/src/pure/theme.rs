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

/// Returns true when `fg` on `bg` meets >= 4.5:1 accessible contrast.
pub fn is_accessible_contrast(fg: u32, bg: u32) -> bool {
    contrast_ratio_x10(fg, bg) >= 45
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
    pub fn by_name(name: &str) -> Theme {
        match name.trim().to_ascii_lowercase().as_str() {
            "daylight" | "light" => Theme::daylight(),
            "high_contrast" | "high-contrast" | "hc" => Theme::high_contrast(),
            _ => Theme::midnight(),
        }
    }
    pub fn with_accent(mut self, accent: u32) -> Self {
        self.colors.accent = accent & 0x00FF_FFFF;
        self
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
}
