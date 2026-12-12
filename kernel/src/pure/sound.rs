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
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn every_sound_uses_the_motif_and_stays_short() {
        for e in ALL {
            let n = notes(e);
            assert!(n.iter().any(|&(f, _)| f == ROOT || f == FIFTH || f == OCTAVE), "{:?}", e);
            assert!(n.iter().map(|&(_, d)| d as u32).sum::<u32>() <= 1000, "{:?}", e);
        }
    }
}
