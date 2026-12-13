// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! HKOS sound identity: every system event is a variation of one motif (E5-B5-E6 rising fifth+fourth),
//! so the sounds are recognizably HKOS. Pure data; the kernel plays it asynchronously.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Startup,
    Login,
    Shutdown,
    Notification,
    Error,
    Warning,
    DeviceAdded,
    DeviceRemoved,
    FileOp,
    Update,
    Screenshot,
    Security,
    WindowSnap,
    WindowOpen,
    WindowClose,
    MenuHover,
    AppLaunch,
    GameModeOn,
    UpdateReady,
}
pub const ALL: [Event; 19] = [
    Event::Startup,
    Event::Login,
    Event::Shutdown,
    Event::Notification,
    Event::Error,
    Event::Warning,
    Event::DeviceAdded,
    Event::DeviceRemoved,
    Event::FileOp,
    Event::Update,
    Event::Screenshot,
    Event::Security,
    Event::WindowSnap,
    Event::WindowOpen,
    Event::WindowClose,
    Event::MenuHover,
    Event::AppLaunch,
    Event::GameModeOn,
    Event::UpdateReady,
];
/// Maximum allowed duration for any system sound motif in milliseconds.
pub const MAX_MOTIF_DURATION_MS: u32 = 1000;
/// Standard PCM sample rate used for bounded motif sample-count calculations.
pub const DEFAULT_SAMPLE_RATE_HZ: u32 = 44_100;
/// Maximum allowed PCM sample count per motif at `DEFAULT_SAMPLE_RATE_HZ`.
pub const MAX_MOTIF_SAMPLES: u32 = DEFAULT_SAMPLE_RATE_HZ;
/// Motif pitches in Hz: E5, G#5, B5, E6, F#6 (root, major third, fifth, octave, ninth).
pub const ROOT: u16 = 659;
pub const MAJOR_THIRD: u16 = 831;
pub const FIFTH: u16 = 988;
pub const OCTAVE: u16 = 1319;
pub const NINTH: u16 = 1480;
/// (frequency Hz, duration ms); frequency 0 = rest.
pub type Note = (u16, u16);
pub fn notes(e: Event) -> &'static [Note] {
    match e {
        Event::Startup => &[(ROOT, 120), (FIFTH, 120), (OCTAVE, 260)],
        Event::Login => &[(FIFTH, 90), (OCTAVE, 160)],
        Event::Shutdown => &[(OCTAVE, 120), (FIFTH, 120), (ROOT, 260)],
        Event::Notification => &[(OCTAVE, 70), (0, 40), (OCTAVE, 70)],
        Event::Error => &[(ROOT, 160), (622, 260)],
        Event::Warning => &[(FIFTH, 120), (ROOT, 160)],
        Event::DeviceAdded => &[(ROOT, 60), (OCTAVE, 90)],
        Event::DeviceRemoved => &[(OCTAVE, 60), (ROOT, 90)],
        Event::FileOp => &[(FIFTH, 40)],
        Event::Update => &[(ROOT, 80), (FIFTH, 80), (ROOT, 80), (OCTAVE, 160)],
        Event::Screenshot => &[(OCTAVE, 30), (0, 30), (FIFTH, 30)],
        Event::Security => &[(OCTAVE, 100), (ROOT, 100), (OCTAVE, 100), (ROOT, 160)],
        Event::WindowSnap => &[(FIFTH, 25), (OCTAVE, 35)],
        Event::WindowOpen => &[(ROOT, 35), (FIFTH, 45), (OCTAVE, 70)],
        Event::WindowClose => &[(OCTAVE, 35), (FIFTH, 45), (ROOT, 65)],
        Event::MenuHover => &[(FIFTH, 18), (OCTAVE, 22)],
        Event::AppLaunch => &[(ROOT, 60), (MAJOR_THIRD, 60), (FIFTH, 70), (OCTAVE, 150)],
        Event::GameModeOn => &[(ROOT, 55), (FIFTH, 55), (OCTAVE, 70), (NINTH, 90), (OCTAVE, 130)],
        Event::UpdateReady => &[(ROOT, 65), (FIFTH, 65), (OCTAVE, 80), (0, 35), (OCTAVE, 120)],
    }
}
pub fn name(e: Event) -> &'static str {
    match e {
        Event::Startup => "startup",
        Event::Login => "login",
        Event::Shutdown => "shutdown",
        Event::Notification => "notification",
        Event::Error => "error",
        Event::Warning => "warning",
        Event::DeviceAdded => "device-added",
        Event::DeviceRemoved => "device-removed",
        Event::FileOp => "file",
        Event::Update => "update",
        Event::Screenshot => "screenshot",
        Event::Security => "security",
        Event::WindowSnap => "window-snap",
        Event::WindowOpen => "window-open",
        Event::WindowClose => "window-close",
        Event::MenuHover => "menu-hover",
        Event::AppLaunch => "app-launch",
        Event::GameModeOn => "game-mode-on",
        Event::UpdateReady => "update-ready",
    }
}

/// Resolve a system event by canonical name or catalog alias (e.g. `notify`, `usb_attach`, `window_snap`).
pub fn by_name(s: &str) -> Option<Event> {
    match s.trim().to_ascii_lowercase().as_str() {
        "startup" => Some(Event::Startup),
        "login" => Some(Event::Login),
        "shutdown" => Some(Event::Shutdown),
        "notification" | "notify" => Some(Event::Notification),
        "error" => Some(Event::Error),
        "warning" => Some(Event::Warning),
        "device-added" | "usb_attach" | "usb-attach" => Some(Event::DeviceAdded),
        "device-removed" | "usb_detach" | "usb-detach" => Some(Event::DeviceRemoved),
        "file" | "file-op" => Some(Event::FileOp),
        "update" => Some(Event::Update),
        "screenshot" => Some(Event::Screenshot),
        "security" => Some(Event::Security),
        "window-snap" | "window_snap" => Some(Event::WindowSnap),
        "window-open" | "window_open" => Some(Event::WindowOpen),
        "window-close" | "window_close" => Some(Event::WindowClose),
        "menu-hover" | "menu_hover" => Some(Event::MenuHover),
        "app-launch" | "app_launch" => Some(Event::AppLaunch),
        "game-mode-on" | "game_mode_on" => Some(Event::GameModeOn),
        "update-ready" | "update_ready" => Some(Event::UpdateReady),
        _ => None,
    }
}

/// Total duration of an event motif in milliseconds.
pub fn duration_ms(e: Event) -> u32 {
    notes(e)
        .iter()
        .fold(0u32, |acc, &(_, d)| acc.saturating_add(d as u32))
}

/// Bounded PCM sample count for an event motif at `sample_rate_hz`.
pub fn sample_count(e: Event, sample_rate_hz: u32) -> u32 {
    let dur = duration_ms(e).min(MAX_MOTIF_DURATION_MS) as u64;
    let samples = dur.saturating_mul(sample_rate_hz as u64) / 1000;
    let cap = (MAX_MOTIF_DURATION_MS as u64).saturating_mul(sample_rate_hz as u64) / 1000;
    samples.min(cap).min(u32::MAX as u64) as u32
}

/// Smooth integer attack/release envelope gain in permille (`0..=1000`) to prevent PCM clicks.
pub fn envelope_gain_permille(
    pos_samples: u32,
    total_samples: u32,
    attack_samples: u32,
    release_samples: u32,
) -> u16 {
    if total_samples == 0 || pos_samples >= total_samples {
        return 0;
    }
    let atk_gain = if attack_samples == 0 || pos_samples >= attack_samples {
        1000u64
    } else {
        (pos_samples as u64).saturating_mul(1000) / attack_samples as u64
    };
    let remaining = total_samples.saturating_sub(pos_samples).saturating_sub(1);
    let rel_gain = if release_samples == 0 || remaining >= release_samples {
        1000u64
    } else {
        (remaining as u64).saturating_mul(1000) / release_samples as u64
    };
    atk_gain.min(rel_gain).min(1000) as u16
}

/// Apply the integer attack/release envelope to a single PCM sample.
pub fn apply_envelope(
    sample: i16,
    pos_samples: u32,
    total_samples: u32,
    attack_samples: u32,
    release_samples: u32,
) -> i16 {
    let gain = envelope_gain_permille(pos_samples, total_samples, attack_samples, release_samples) as i32;
    ((sample as i32).saturating_mul(gain) / 1000).clamp(i16::MIN as i32, i16::MAX as i32) as i16
}

/// Per-application audio channel volume/mute state (DRV-04 / VB-03).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioChannel {
    pub id: u32,
    pub volume_pct: u8,
    pub muted: bool,
}

/// Pure software PCM mixer state with master + per-app volume/mute and saturating i16 mixing.
#[derive(Clone, Debug)]
pub struct AudioMixer {
    pub master_volume_pct: u8,
    pub master_muted: bool,
    channels: alloc::vec::Vec<AudioChannel>,
}

impl Default for AudioMixer {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioMixer {
    pub fn new() -> Self {
        Self { master_volume_pct: 100, master_muted: false, channels: alloc::vec::Vec::new() }
    }

    pub fn set_channel(&mut self, id: u32, volume_pct: u8, muted: bool) {
        let vol = volume_pct.min(100);
        if let Some(ch) = self.channels.iter_mut().find(|c| c.id == id) {
            ch.volume_pct = vol;
            ch.muted = muted;
        } else {
            self.channels.push(AudioChannel { id, volume_pct: vol, muted });
        }
    }

    pub fn effective_volume_pct(&self, id: u32) -> u8 {
        if self.master_muted {
            return 0;
        }
        let Some(ch) = self.channels.iter().find(|c| c.id == id) else {
            return 0;
        };
        if ch.muted {
            return 0;
        }
        ((self.master_volume_pct.min(100) as u32 * ch.volume_pct as u32) / 100) as u8
    }

    /// Mix `(channel_id, sample)` pairs into a single clamped `i16` PCM sample.
    pub fn mix_frame(&self, inputs: &[(u32, i16)]) -> i16 {
        let mut acc: i32 = 0;
        for &(id, sample) in inputs {
            let gain = self.effective_volume_pct(id) as i32;
            acc = acc.saturating_add((sample as i32 * gain) / 100);
        }
        acc.clamp(i16::MIN as i32, i16::MAX as i32) as i16
    }
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn every_sound_uses_the_motif_and_stays_short() {
        for e in ALL {
            let n = notes(e);
            assert!(n.iter().any(|&(f, _)| f == ROOT || f == FIFTH || f == OCTAVE), "{:?}", e);
            assert!(duration_ms(e) > 0 && duration_ms(e) <= MAX_MOTIF_DURATION_MS, "{:?}", e);
            let samples = sample_count(e, DEFAULT_SAMPLE_RATE_HZ);
            assert!(samples > 0 && samples <= MAX_MOTIF_SAMPLES, "{:?}", e);
        }
    }
    #[test] fn catalog_covers_all_required_system_events() {
        let required = [
            ("startup", Event::Startup),
            ("login", Event::Login),
            ("notify", Event::Notification),
            ("error", Event::Error),
            ("usb_attach", Event::DeviceAdded),
            ("usb_detach", Event::DeviceRemoved),
            ("screenshot", Event::Screenshot),
            ("window_snap", Event::WindowSnap),
        ];
        for (alias, expected) in required {
            let ev = by_name(alias).expect(alias);
            assert_eq!(ev, expected);
            assert_eq!(by_name(name(ev)), Some(ev));
            assert!(!notes(ev).is_empty());
            assert!(duration_ms(ev) <= MAX_MOTIF_DURATION_MS);
            assert!(sample_count(ev, DEFAULT_SAMPLE_RATE_HZ) <= MAX_MOTIF_SAMPLES);
        }
        assert_eq!(by_name("unknown_event"), None);
    }
    #[test] fn mixer_applies_per_app_and_master_volume_with_clamping() {
        let mut m = AudioMixer::new();
        m.set_channel(1, 50, false);
        m.set_channel(2, 100, false);
        assert_eq!(m.effective_volume_pct(1), 50);
        assert_eq!(m.mix_frame(&[(1, 20_000), (2, 25_000)]), i16::MAX);
        m.master_muted = true;
        assert_eq!(m.mix_frame(&[(1, 20_000), (2, 25_000)]), 0);
    }
    #[test] fn new_signature_motifs_and_envelope_are_bounded_and_smooth() {
        let added = [
            ("window_open", Event::WindowOpen),
            ("window_close", Event::WindowClose),
            ("menu_hover", Event::MenuHover),
            ("app_launch", Event::AppLaunch),
            ("game_mode_on", Event::GameModeOn),
            ("update_ready", Event::UpdateReady),
        ];
        for (alias, ev) in added {
            assert_eq!(by_name(alias), Some(ev));
            assert_eq!(by_name(name(ev)), Some(ev));
            assert!(duration_ms(ev) > 0 && duration_ms(ev) <= MAX_MOTIF_DURATION_MS);
            assert!(sample_count(ev, DEFAULT_SAMPLE_RATE_HZ) <= MAX_MOTIF_SAMPLES);
        }
        assert_eq!(envelope_gain_permille(0, 100, 10, 10), 0);
        assert_eq!(envelope_gain_permille(5, 100, 10, 10), 500);
        assert_eq!(envelope_gain_permille(50, 100, 10, 10), 1000);
        assert_eq!(envelope_gain_permille(99, 100, 10, 10), 0);
        assert_eq!(envelope_gain_permille(100, 100, 10, 10), 0);
        assert_eq!(apply_envelope(10_000, 5, 100, 10, 10), 5_000);
        assert_eq!(apply_envelope(10_000, 50, 100, 10, 10), 10_000);
    }
}
