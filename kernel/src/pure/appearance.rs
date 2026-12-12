// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kinetic Glass appearance settings (Settings → Appearance), saved as small key=value text.
use alloc::{format, string::String};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Appearance { pub opacity: u8, pub blur: u8, pub text_scale: u16, pub animations: bool,
    /// Floating dock (true) or full-width taskbar; terminal opened at sign-in (developer mode);
    /// right-side widgets shown; Kinetic Focus dims background windows; system sounds.
    pub dock: bool, pub developer: bool, pub widgets: bool, pub focus: bool, pub sounds: bool }
impl Default for Appearance { fn default() -> Self { Appearance { opacity: 75, blur: 8, text_scale: 100, animations: true, dock: false, developer: false, widgets: true, focus: true, sounds: true } } }
pub const OPACITY: (u8, u8) = (40, 95);
pub const BLUR: (u8, u8) = (0, 16);
pub const SCALES: [u16; 4] = [100, 125, 150, 200];
impl Appearance {
    pub fn clamp(mut self) -> Self {
        self.opacity = self.opacity.clamp(OPACITY.0, OPACITY.1); self.blur = self.blur.clamp(BLUR.0, BLUR.1);
        if !SCALES.contains(&self.text_scale) { self.text_scale = 100; } self
    }
    pub fn format(&self) -> String { { let o = |b: bool| if b { "on" } else { "off" }; format!("opacity={}\nblur={}\ntext_scale={}\nanimations={}\ntaskbar={}\ndeveloper={}\nwidgets={}\nfocus={}\nsounds={}\n", self.opacity, self.blur, self.text_scale, o(self.animations), if self.dock { "dock" } else { "full" }, o(self.developer), o(self.widgets), o(self.focus), o(self.sounds)) } }
    pub fn parse(text: &str) -> Appearance {
        let mut a = Appearance::default();
        for line in text.lines().take(64) {
            let Some((k, v)) = line.split_once('=') else { continue; };
            match (k.trim(), v.trim()) {
                ("opacity", v) => if let Ok(n) = v.parse() { a.opacity = n; },
                ("blur", v) => if let Ok(n) = v.parse() { a.blur = n; },
                ("text_scale", v) => if let Ok(n) = v.parse() { a.text_scale = n; },
                ("animations", v) => a.animations = v != "off",
                ("taskbar", v) => a.dock = v == "dock",
                ("developer", v) => a.developer = v == "on",
                ("widgets", v) => a.widgets = v != "off",
                ("focus", v) => a.focus = v != "off",
                ("sounds", v) => a.sounds = v != "off",
                _ => {}
            }
        }
        a.clamp()
    }
    /// Low-end / reduced-motion preset: disables blur, animations and focus dimming.
    pub fn low_end() -> Self {
        Appearance { opacity: 95, blur: 0, text_scale: 100, animations: false, dock: false, developer: false, widgets: false, focus: false, sounds: true }
    }
    /// Apply reduced-motion preference while preserving user layout choices.
    pub fn reduced_motion(mut self) -> Self {
        self.animations = false;
        self.blur = 0;
        self
    }
    /// Select default appearance for hardware profile (automatically reduces effects on low-end systems).
    pub fn for_hardware(ram_mb: u64, cpus: usize) -> Self {
        if ram_mb < 512 || cpus <= 1 { Self::low_end() } else { Self::default() }
    }
    /// Glass tint alpha 0..=255 from the opacity percentage.
    pub fn alpha(&self) -> u32 { self.opacity as u32 * 255 / 100 }
    /// Next text scale step (wraps around).
    pub fn next_scale(&self, up: bool) -> u16 { let i = SCALES.iter().position(|s| *s == self.text_scale).unwrap_or(0); if up { SCALES[(i + 1).min(SCALES.len() - 1)] } else { SCALES[i.saturating_sub(1)] } }
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn round_trips_and_clamps_bad_values() {
        let a = Appearance { opacity: 60, blur: 12, text_scale: 150, animations: false, dock: false, developer: true, widgets: false, focus: false, sounds: false };
        assert_eq!(Appearance::parse(&a.format()), a);
        let b = Appearance::parse("opacity=5\nblur=99\ntext_scale=137\ngarbage\n");
        assert_eq!((b.opacity, b.blur, b.text_scale, b.animations), (40, 16, 100, true));
        // Older files without the new keys keep the defaults: full Kinetic taskbar, no terminal at sign-in.
        assert!(!b.dock && !b.developer && b.widgets && b.focus && b.sounds);
        assert_eq!(Appearance::default().alpha(), 191);
        assert_eq!(a.next_scale(true), 200); assert_eq!(Appearance::default().next_scale(false), 100);
    }
    #[test] fn low_end_and_reduced_motion_presets() {
        let low = Appearance::for_hardware(256, 4);
        assert_eq!(low, Appearance::low_end());
        assert_eq!(low.blur, 0);
        assert!(!low.animations && !low.focus);
        assert_eq!(Appearance::for_hardware(2048, 1), Appearance::low_end());
        assert_eq!(Appearance::for_hardware(2048, 4), Appearance::default());
        let rm = Appearance::default().reduced_motion();
        assert_eq!(rm.blur, 0);
        assert!(!rm.animations);
        assert_eq!(rm.widgets, Appearance::default().widgets);
    }
}
