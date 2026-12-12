// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! HKOS sound identity: every system event is a variation of one motif (E5-B5-E6 rising fifth+fourth),
//! so the sounds are recognizably HKOS. Pure data; the kernel plays it asynchronously.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event { Startup, Login, Shutdown, Notification, Error, Warning, DeviceAdded, DeviceRemoved, FileOp, Update, Screenshot, Security }
pub const ALL: [Event; 12] = [Event::Startup, Event::Login, Event::Shutdown, Event::Notification, Event::Error, Event::Warning, Event::DeviceAdded, Event::DeviceRemoved, Event::FileOp, Event::Update, Event::Screenshot, Event::Security];
/// Motif pitches in Hz: E5, B5, E6 (root, fifth, octave).
pub const ROOT: u16 = 659; pub const FIFTH: u16 = 988; pub const OCTAVE: u16 = 1319;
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
    }
}
pub fn name(e: Event) -> &'static str { match e { Event::Startup => "startup", Event::Login => "login", Event::Shutdown => "shutdown", Event::Notification => "notification", Event::Error => "error", Event::Warning => "warning", Event::DeviceAdded => "device-added", Event::DeviceRemoved => "device-removed", Event::FileOp => "file", Event::Update => "update", Event::Screenshot => "screenshot", Event::Security => "security" } }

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
            assert!(n.iter().map(|&(_, d)| d as u32).sum::<u32>() <= 1000, "{:?}", e);
        }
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
}
