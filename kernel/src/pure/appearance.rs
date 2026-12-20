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
/// Current on-disk settings profile schema version.
pub const SETTINGS_SCHEMA_VERSION: u32 = 2;
/// Default confirmation window for timed appearance previews (10 seconds).
pub const PREVIEW_TIMEOUT_MS: u64 = 10_000;
const MAX_SETTINGS_BYTES: usize = 4096;

impl Appearance {
    pub fn clamp(mut self) -> Self {
        self.opacity = self.opacity.clamp(OPACITY.0, OPACITY.1); self.blur = self.blur.clamp(BLUR.0, BLUR.1);
        if !SCALES.contains(&self.text_scale) { self.text_scale = 100; } self
    }
    pub fn format(&self) -> String { { let o = |b: bool| if b { "on" } else { "off" }; format!("schema_version={}\nopacity={}\nblur={}\ntext_scale={}\nanimations={}\ntaskbar={}\ndeveloper={}\nwidgets={}\nfocus={}\nsounds={}\n", SETTINGS_SCHEMA_VERSION, self.opacity, self.blur, self.text_scale, o(self.animations), if self.dock { "dock" } else { "full" }, o(self.developer), o(self.widgets), o(self.focus), o(self.sounds)) } }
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

/// Versioned per-user desktop theme, accent, locale, and appearance profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserSettings {
    pub schema_version: u32,
    pub uid: u32,
    pub theme: String,
    pub accent_override: Option<u32>,
    pub locale: String,
    pub appearance: Appearance,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadStatus { Loaded, MigratedLegacy, RecoveredCorrupt, Defaulted }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadOutcome { pub settings: UserSettings, pub status: LoadStatus, pub source_version: u32 }

fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    for &b in bytes { h ^= b as u32; h = h.wrapping_mul(0x0100_0193); }
    h
}
fn valid_locale(s: &str) -> bool {
    (2..=16).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn valid_path(path: &str) -> bool {
    !path.is_empty() && path.len() <= 240 && path.starts_with('/') && !path.contains("..") && !path.bytes().any(|b| b == 0)
}
pub fn profile_path(uid: u32) -> String { format!("/home/.hkos/profile-{}.conf", uid) }
pub fn legacy_path() -> &'static str { "/home/.hkos/appearance.conf" }
pub fn temp_path(target: &str) -> Option<String> { valid_path(target).then(|| format!("{}.tmp", target)) }

impl UserSettings {
    pub fn default_for(uid: u32) -> Self {
        UserSettings {
            schema_version: SETTINGS_SCHEMA_VERSION, uid,
            theme: String::from(crate::theme::canonical_name(0)),
            accent_override: None, locale: String::from("en-US"),
            appearance: Appearance::default(),
        }
    }
    pub fn sanitize(mut self) -> Self {
        self.schema_version = SETTINGS_SCHEMA_VERSION;
        self.theme = String::from(crate::theme::canonical_name(crate::theme::index_by_name(&self.theme)));
        self.accent_override = self.accent_override.map(|c| c & 0x00FF_FFFF);
        if !valid_locale(&self.locale) { self.locale = String::from("en-US"); }
        self.appearance = self.appearance.clamp();
        self
    }
    pub fn active_colors(&self) -> crate::theme::Colors {
        let mut t = crate::theme::Theme::by_name(&self.theme);
        if let Some(a) = self.accent_override { t = t.with_accent(a); }
        t.colors
    }
    pub fn format(&self) -> String {
        let s = self.clone().sanitize();
        let o = |b: bool| if b { "on" } else { "off" };
        let accent = match s.accent_override { Some(c) => format!("#{:06X}", c & 0x00FF_FFFF), None => String::from("none") };
        let body = format!(
            "schema_version={}\nuid={}\ntheme={}\naccent={}\nlocale={}\nopacity={}\nblur={}\ntext_scale={}\nanimations={}\ntaskbar={}\ndeveloper={}\nwidgets={}\nfocus={}\nsounds={}\n",
            SETTINGS_SCHEMA_VERSION, s.uid, s.theme, accent, s.locale,
            s.appearance.opacity, s.appearance.blur, s.appearance.text_scale,
            o(s.appearance.animations), if s.appearance.dock { "dock" } else { "full" },
            o(s.appearance.developer), o(s.appearance.widgets), o(s.appearance.focus), o(s.appearance.sounds),
        );
        format!("{}checksum={:08X}\n", body, fnv1a_32(body.as_bytes()))
    }
}

/// Parse a versioned or legacy profile, migrating legacy v0/v1 files and safely recovering corrupt/truncated files.
pub fn parse_profile(text: &str, uid: u32) -> LoadOutcome {
    let fallback = || LoadOutcome { settings: UserSettings::default_for(uid), status: LoadStatus::RecoveredCorrupt, source_version: 0 };
    if text.is_empty() || text.len() > MAX_SETTINGS_BYTES
        || text.bytes().any(|b| b == 0 || (b < 0x20 && !matches!(b, b'\n' | b'\r' | b'\t'))) {
        return fallback();
    }
    let mut s = UserSettings::default_for(uid);
    let mut schema: Option<u32> = None;
    let mut saw_checksum: Option<u32> = None;
    let mut body_before_checksum = String::new();
    let mut known_keys = 0usize;
    for raw in text.lines().take(64) {
        let line = raw.trim_end_matches('\r');
        if line.trim().is_empty() { continue; }
        let Some((k, v)) = line.split_once('=') else { return fallback(); };
        let (k, v) = (k.trim(), v.trim());
        if k == "checksum" {
            let Ok(h) = u32::from_str_radix(v, 16) else { return fallback(); };
            if v.len() != 8 { return fallback(); }
            saw_checksum = Some(h);
            continue;
        }
        if saw_checksum.is_none() { body_before_checksum.push_str(line); body_before_checksum.push('\n'); }
        match k {
            "schema_version" => { let Ok(n) = v.parse::<u32>() else { return fallback(); }; schema = Some(n); }
            "uid" => { if v.parse::<u32>().is_err() { return fallback(); } known_keys += 1; }
            "theme" => { s.theme = String::from(v); known_keys += 1; }
            "accent" => {
                if v.eq_ignore_ascii_case("none") { s.accent_override = None; }
                else if let Some(h) = v.strip_prefix('#').filter(|h| h.len() == 6) {
                    let Ok(c) = u32::from_str_radix(h, 16) else { return fallback(); };
                    s.accent_override = Some(c);
                } else { return fallback(); }
                known_keys += 1;
            }
            "locale" => { s.locale = String::from(v); known_keys += 1; }
            "opacity" => { if let Ok(n) = v.parse() { s.appearance.opacity = n; known_keys += 1; } else { return fallback(); } }
            "blur" => { if let Ok(n) = v.parse() { s.appearance.blur = n; known_keys += 1; } else { return fallback(); } }
            "text_scale" => { if let Ok(n) = v.parse() { s.appearance.text_scale = n; known_keys += 1; } else { return fallback(); } }
            "animations" => { s.appearance.animations = v != "off"; known_keys += 1; }
            "taskbar" => { s.appearance.dock = v == "dock"; known_keys += 1; }
            "developer" => { s.appearance.developer = v == "on"; known_keys += 1; }
            "widgets" => { s.appearance.widgets = v != "off"; known_keys += 1; }
            "focus" => { s.appearance.focus = v != "off"; known_keys += 1; }
            "sounds" => { s.appearance.sounds = v != "off"; known_keys += 1; }
            _ => {}
        }
    }
    if known_keys == 0 { return fallback(); }
    match schema {
        None | Some(1) => LoadOutcome { settings: s.sanitize(), status: LoadStatus::MigratedLegacy, source_version: schema.unwrap_or(0) },
        Some(v) if v == SETTINGS_SCHEMA_VERSION => {
            if let Some(expected) = saw_checksum {
                if fnv1a_32(body_before_checksum.as_bytes()) != expected { return fallback(); }
                LoadOutcome { settings: s.sanitize(), status: LoadStatus::Loaded, source_version: v }
            } else {
                // Version 2 without checksum trailer indicates truncation unless it's a minimal Appearance::format file.
                if body_before_checksum.contains("uid=") || body_before_checksum.contains("theme=") { fallback() }
                else { LoadOutcome { settings: s.sanitize(), status: LoadStatus::MigratedLegacy, source_version: v } }
            }
        }
        _ => fallback(),
    }
}
/// Atomic temp-file + sync + rename + sync error categories.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtomicWriteError {
    InvalidPath, MkdirFailed, WriteTempFailed, SyncTempFailed, RenameFailed, SyncFinalFailed,
}
/// Storage backend contract for atomic settings persistence.
pub trait SettingsStore {
    fn ensure_dir(&mut self, dir: &str) -> bool;
    fn write_file(&mut self, path: &str, data: &[u8]) -> bool;
    fn rename_replace(&mut self, src: &str, dst: &str) -> bool;
    fn remove_file(&mut self, path: &str) -> bool;
    fn sync(&mut self) -> bool;
}
/// Write a versioned profile atomically via temp file + flush + replace-rename + flush.
pub fn save_profile_atomic<S: SettingsStore>(
    store: &mut S, target: &str, settings: &UserSettings,
) -> Result<usize, AtomicWriteError> {
    let Some(tmp) = temp_path(target) else { return Err(AtomicWriteError::InvalidPath); };
    let parent = match target.rfind('/') {
        Some(0) | None => "/",
        Some(i) => &target[..i],
    };
    if !store.ensure_dir(parent) { return Err(AtomicWriteError::MkdirFailed); }
    let payload = settings.format();
    if !store.write_file(&tmp, payload.as_bytes()) {
        let _ = store.remove_file(&tmp);
        return Err(AtomicWriteError::WriteTempFailed);
    }
    if !store.sync() {
        let _ = store.remove_file(&tmp);
        return Err(AtomicWriteError::SyncTempFailed);
    }
    if !store.rename_replace(&tmp, target) {
        let _ = store.remove_file(&tmp);
        return Err(AtomicWriteError::RenameFailed);
    }
    if !store.sync() { return Err(AtomicWriteError::SyncFinalFailed); }
    Ok(payload.len())
}

/// Apply-and-revert preview state machine (supports both manual Apply/Revert and timed auto-revert).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppearancePreview {
    committed: UserSettings,
    active: UserSettings,
    pending: bool,
    deadline_ms: Option<u64>,
}
impl AppearancePreview {
    pub fn new(initial: UserSettings) -> Self {
        let s = initial.sanitize();
        AppearancePreview { committed: s.clone(), active: s, pending: false, deadline_ms: None }
    }
    pub fn active(&self) -> &UserSettings { &self.active }
    pub fn committed(&self) -> &UserSettings { &self.committed }
    pub fn is_pending(&self) -> bool { self.pending }
    pub fn has_unsaved_changes(&self) -> bool { self.active != self.committed }
    pub fn remaining_ms(&self, now_ms: u64) -> Option<u64> {
        if !self.pending { return None; }
        self.deadline_ms.map(|dl| dl.saturating_sub(now_ms))
    }
    /// Stage a candidate profile live; chained previews always preserve the last committed baseline.
    /// Pass `timeout_ms > 0` for timed auto-revert, or `0` for manual Apply/Revert preview.
    pub fn begin_preview(&mut self, candidate: UserSettings, now_ms: u64, timeout_ms: u64) -> UserSettings {
        self.active = candidate.sanitize();
        self.pending = true;
        self.deadline_ms = (timeout_ms > 0).then(|| now_ms.saturating_add(timeout_ms));
        self.active.clone()
    }
    /// Commit the active profile as the new saved baseline.
    pub fn commit(&mut self) -> UserSettings {
        self.committed = self.active.clone();
        self.pending = false;
        self.deadline_ms = None;
        self.committed.clone()
    }
    /// Immediately revert to the last committed baseline if previewing or modified.
    pub fn revert(&mut self) -> Option<UserSettings> {
        if !self.pending && self.active == self.committed { return None; }
        self.active = self.committed.clone();
        self.pending = false;
        self.deadline_ms = None;
        Some(self.active.clone())
    }
    /// Poll the timed preview deadline; reverts automatically once `now_ms >= deadline`.
    pub fn poll_timeout(&mut self, now_ms: u64) -> Option<UserSettings> {
        if self.pending && self.deadline_ms.is_some_and(|dl| now_ms >= dl) { self.revert() } else { None }
    }
    /// Preview safe defaults (revertible until committed).
    pub fn reset_defaults(&mut self, now_ms: u64, timeout_ms: u64) -> UserSettings {
        let uid = self.committed.uid;
        self.begin_preview(UserSettings::default_for(uid), now_ms, timeout_ms)
    }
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
    #[test] fn versioned_profile_round_trips_and_migrates_legacy() {
        let mut p = UserSettings::default_for(1000);
        p.theme = "Daylight".into();
        p.accent_override = Some(0x123456);
        p.locale = "ro-RO".into();
        p.appearance.text_scale = 150;
        p.appearance.dock = true;
        let saved = p.format();
        assert!(saved.starts_with("schema_version=2\n"));
        assert!(saved.contains("checksum="));
        let loaded = parse_profile(&saved, 1000);
        assert_eq!(loaded.status, LoadStatus::Loaded);
        assert_eq!(loaded.source_version, SETTINGS_SCHEMA_VERSION);
        assert_eq!(loaded.settings, p);
        assert_eq!(loaded.settings.active_colors().accent, 0x123456);
        assert!(loaded.settings.active_colors().is_light());

        // Legacy unversioned appearance.conf migrates cleanly to v2 without losing preferences.
        let legacy = "opacity=65\nblur=4\ntext_scale=125\nanimations=off\ntaskbar=dock\ndeveloper=on\nwidgets=off\nfocus=on\nsounds=off\n";
        let mig = parse_profile(legacy, 1000);
        assert_eq!(mig.status, LoadStatus::MigratedLegacy);
        assert_eq!(mig.source_version, 0);
        assert_eq!(mig.settings.schema_version, SETTINGS_SCHEMA_VERSION);
        assert_eq!((mig.settings.appearance.opacity, mig.settings.appearance.blur, mig.settings.appearance.text_scale), (65, 4, 125));
        assert!(!mig.settings.appearance.animations && mig.settings.appearance.dock && mig.settings.appearance.developer);
    }
    #[test] fn corrupt_and_truncated_settings_recover_to_safe_defaults() {
        let p = UserSettings::default_for(1000);
        let good = p.format();
        let truncated = &good[..good.len() / 2];
        let bad_crc = good.replace("checksum=", "checksum=DEADBEEF\n#");
        for bad in ["", "\0binary", "not-a-kv-line", "schema_version=99\nopacity=80\n", "schema_version=2\nopacity=abc\n", truncated, &bad_crc] {
            let out = parse_profile(bad, 1000);
            assert_eq!(out.status, LoadStatus::RecoveredCorrupt, "input: {bad:?}");
            assert_eq!(out.settings, UserSettings::default_for(1000));
        }
    }
    #[test] fn atomic_save_uses_temp_rename_sync_and_preserves_prior_on_fault() {
        use alloc::collections::BTreeMap;
        struct MockStore { files: BTreeMap<String, alloc::vec::Vec<u8>>, syncs: usize, fail_write: bool, fail_sync_at: usize, fail_rename: bool }
        impl SettingsStore for MockStore {
            fn ensure_dir(&mut self, _: &str) -> bool { true }
            fn write_file(&mut self, path: &str, data: &[u8]) -> bool {
                if self.fail_write { return false; }
                self.files.insert(path.into(), data.to_vec()); true
            }
            fn rename_replace(&mut self, src: &str, dst: &str) -> bool {
                if self.fail_rename { return false; }
                if let Some(v) = self.files.remove(src) { self.files.insert(dst.into(), v); true } else { false }
            }
            fn remove_file(&mut self, path: &str) -> bool { self.files.remove(path).is_some() }
            fn sync(&mut self) -> bool { self.syncs += 1; self.syncs != self.fail_sync_at }
        }
        let target = profile_path(1000);
        let tmp = temp_path(&target).unwrap();
        let orig = UserSettings::default_for(1000);
        let mut store = MockStore { files: BTreeMap::new(), syncs: 0, fail_write: false, fail_sync_at: 0, fail_rename: false };
        assert!(save_profile_atomic(&mut store, &target, &orig).is_ok());
        assert_eq!(store.syncs, 2);
        assert!(store.files.contains_key(&target) && !store.files.contains_key(&tmp));
        // Fault during rename preserves previous valid file and removes temp file.
        let mut updated = orig.clone(); updated.theme = "High Contrast".into();
        store.fail_rename = true;
        assert_eq!(save_profile_atomic(&mut store, &target, &updated), Err(AtomicWriteError::RenameFailed));
        assert!(!store.files.contains_key(&tmp));
        let intact = core::str::from_utf8(&store.files[&target]).unwrap();
        assert_eq!(parse_profile(intact, 1000).settings, orig);
        // Invalid traversal path rejected.
        assert_eq!(save_profile_atomic(&mut store, "/home/../etc/x", &updated), Err(AtomicWriteError::InvalidPath));
    }
    #[test] fn preview_apply_and_revert_state_machine() {
        let base = UserSettings::default_for(1000);
        let mut pv = AppearancePreview::new(base.clone());
        assert!(!pv.is_pending() && !pv.has_unsaved_changes());
        let mut light = base.clone(); light.theme = "Daylight".into(); light.appearance.text_scale = 150;
        let mut hc = base.clone(); hc.theme = "High Contrast".into();
        pv.begin_preview(light.clone(), 1_000, PREVIEW_TIMEOUT_MS);
        assert!(pv.is_pending() && pv.has_unsaved_changes());
        assert_eq!(pv.remaining_ms(4_000), Some(7_000));
        assert_eq!(pv.poll_timeout(10_999), None);
        // Chained preview still reverts to original committed baseline on timeout.
        pv.begin_preview(hc.clone(), 5_000, PREVIEW_TIMEOUT_MS);
        assert_eq!(pv.poll_timeout(15_000), Some(base.clone()));
        assert!(!pv.is_pending() && pv.active() == &base);
        // Manual revert & commit.
        pv.begin_preview(light.clone(), 20_000, 0);
        assert_eq!(pv.revert(), Some(base.clone()));
        assert_eq!(pv.revert(), None);
        pv.begin_preview(hc.clone(), 21_000, PREVIEW_TIMEOUT_MS);
        assert_eq!(pv.commit(), hc);
        assert!(!pv.is_pending() && pv.committed() == &hc);
    }
}
