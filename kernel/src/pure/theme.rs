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

/// Kinetic Glass — Midnight (approved palette).
pub const MIDNIGHT: Colors = Colors {
    background: 0x0B1220, surface: 0x142D48, accent: 0x06B6D4, accent2: 0x6354B8,
    text: 0xF1F5F9, text2: 0xB8CBDD, success: 0x10B981, warning: 0xF59E0B, error: 0xEF4444,
};
const KEYS: [&str; 9] = ["background", "surface", "accent", "accent2", "text", "text2", "success", "warning", "error"];
impl Colors {
    fn get(&self, i: usize) -> u32 { [self.background, self.surface, self.accent, self.accent2, self.text, self.text2, self.success, self.warning, self.error][i] }
    fn set(&mut self, i: usize, v: u32) { let f = [&mut self.background, &mut self.surface, &mut self.accent, &mut self.accent2, &mut self.text, &mut self.text2, &mut self.success, &mut self.warning, &mut self.error]; *f.into_iter().nth(i).unwrap() = v; }
}
impl Theme {
    pub fn midnight() -> Theme { Theme { name: "Kinetic Glass Midnight".into(), version: 1, colors: MIDNIGHT } }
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
}
