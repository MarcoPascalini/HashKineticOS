// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! A/B system slots for native updates (M1-B4), shared by the UEFI loader and the kernel; no allocation.
//! Slot 0 is the system installed by the installer (root files of the ESP); updates go into
//! \HKOS\SLOTnnnn\ (KERNEL.ELF + INITRD.TAR). A staged slot gets TRIAL_BOOTS attempts; the loader
//! consumes one per boot and falls back to the confirmed slot when they run out (automatic rollback).
//! The state is one fixed 512-byte text file (\HKOS\SLOTS), rewritten in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u16, pub u16, pub u16);
impl Version {
    pub fn parse(s: &str) -> Option<Version> {
        let mut it = s.split('.'); let v = Version(it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?);
        it.next().is_none().then_some(v)
    }
}
impl core::fmt::Display for Version { fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result { write!(f, "{}.{}.{}", self.0, self.1, self.2) } }
pub const TRIAL_BOOTS: u8 = 3;
pub const SIZE: usize = 512;
pub const MAX_SLOT: u16 = 9999;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slots { pub active: u16, pub active_version: Version, pub trial: Option<(u16, Version, u8)>, pub highest_confirmed: Version, pub last_rollback: Option<Version>, pub booted: u16, pub used: u16 }
/// "SLOTnnnn" directory name for slot `n` (n >= 1).
pub fn dir_name(n: u16) -> [u8; 8] { let mut o = *b"SLOT0000"; let mut v = n.min(MAX_SLOT); for i in (4..8).rev() { o[i] = b'0' + (v % 10) as u8; v /= 10; } o }
struct W { b: [u8; SIZE], n: usize, ok: bool }
impl core::fmt::Write for W { fn write_str(&mut self, s: &str) -> core::fmt::Result { if self.n + s.len() > SIZE { self.ok = false; return Err(core::fmt::Error); } self.b[self.n..self.n + s.len()].copy_from_slice(s.as_bytes()); self.n += s.len(); Ok(()) } }
impl Slots {
    pub fn new(v: Version) -> Slots { Slots { active: 0, active_version: v, trial: None, highest_confirmed: v, last_rollback: None, booted: 0, used: 0 } }
    /// Slot number a new update is written to: never the running or confirmed one.
    /// Slot directories are never reused (a failed one may still exist on the ESP).
    pub fn next_slot(&self) -> Option<u16> { let m = self.used.max(self.active).max(self.trial.map_or(0, |t| t.0)); (m < MAX_SLOT).then_some(m + 1) }
    pub fn stage(&mut self, slot: u16, v: Version) -> bool { if slot == 0 || slot == self.active || slot > MAX_SLOT { return false; } self.used = self.used.max(slot); self.trial = Some((slot, v, TRIAL_BOOTS)); self.last_rollback = None; true }
    /// Loader, before every boot: choose the slot, consuming one trial attempt.
    pub fn boot(&mut self) -> u16 {
        self.booted = match self.trial {
            Some((s, v, n)) if n > 0 => { self.trial = Some((s, v, n - 1)); s }
            Some((_, v, _)) => { self.trial = None; self.last_rollback = Some(v); self.active }
            None => self.active,
        };
        self.booted
    }
    /// Loader: the trial slot's files are missing or unloadable, so boot the confirmed slot instead.
    pub fn abandon_trial(&mut self) { if let Some((_, v, _)) = self.trial.take() { self.last_rollback = Some(v); } self.booted = self.active; }
    /// Kernel, once the booted trial system reached a healthy desktop: make it the confirmed slot.
    pub fn confirm(&mut self) -> bool {
        match self.trial {
            Some((s, v, _)) if s == self.booted => { self.active = s; self.active_version = v; self.highest_confirmed = self.highest_confirmed.max(v); self.trial = None; true }
            _ => false,
        }
    }
    pub fn cancel(&mut self) -> bool { self.trial.take().is_some() }
    pub fn format(&self) -> Option<[u8; SIZE]> {
        use core::fmt::Write;
        let mut w = W { b: [b'\n'; SIZE], n: 0, ok: true };
        let _ = write!(w, "hkos-slots v1\nactive {} {}\nhighest {}\nbooted {}\nused {}\n", self.active, self.active_version, self.highest_confirmed, self.booted, self.used);
        if let Some((s, v, n)) = self.trial { let _ = write!(w, "trial {} {} {}\n", s, v, n); }
        if let Some(v) = self.last_rollback { let _ = write!(w, "rolled-back {}\n", v); }
        w.ok.then_some(w.b)
    }
    pub fn parse(b: &[u8]) -> Option<Slots> {
        let t = core::str::from_utf8(b).ok()?;
        let mut l = t.lines().filter(|x| !x.is_empty());
        if l.next()? != "hkos-slots v1" { return None; }
        let (mut act, mut hi, mut booted, mut trial, mut rb, mut used) = (None, None, None, None, None, None);
        for line in l {
            let mut f = line.split(' '); let k = f.next()?;
            let a = f.next(); let b2 = f.next(); let c = f.next(); if f.next().is_some() { return None; }
            let dup = match (k, a, b2, c) {
                ("active", Some(s), Some(v), None) => act.replace((s.parse::<u16>().ok()?, Version::parse(v)?)).is_some(),
                ("highest", Some(v), None, None) => hi.replace(Version::parse(v)?).is_some(),
                ("booted", Some(s), None, None) => booted.replace(s.parse::<u16>().ok()?).is_some(),
                ("trial", Some(s), Some(v), Some(n)) => trial.replace((s.parse::<u16>().ok()?, Version::parse(v)?, n.parse::<u8>().ok().filter(|n| *n <= TRIAL_BOOTS)?)).is_some(),
                ("used", Some(s), None, None) => used.replace(s.parse::<u16>().ok()?).is_some(),
                ("rolled-back", Some(v), None, None) => rb.replace(Version::parse(v)?).is_some(),
                _ => return None,
            };
            if dup { return None; }
        }
        let (active, active_version) = act?; let highest_confirmed = hi?;
        if highest_confirmed < active_version || active > MAX_SLOT { return None; }
        if let Some((s, _, _)) = trial { if s == 0 || s == active || s > MAX_SLOT { return None; } }
        let used = used.unwrap_or(0).max(active).max(trial.map_or(0, |t| t.0));
        Some(Slots { active, active_version, trial, highest_confirmed, last_rollback: rb, booted: booted.unwrap_or(active), used })
    }
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn trial_boot_confirms_or_rolls_back_after_three_failed_boots() {
        let mut s = Slots::new(Version(0, 1, 0)); assert_eq!(s.next_slot(), Some(1));
        assert!(!s.stage(0, Version(0, 2, 0)));
        assert!(s.stage(1, Version(0, 2, 0)));
        for _ in 0..3 { assert_eq!(s.boot(), 1); }
        assert_eq!(s.boot(), 0, "fourth boot falls back to the confirmed system");
        assert_eq!((s.active, s.trial, s.last_rollback), (0, None, Some(Version(0, 2, 0))));
        assert!(!s.confirm(), "nothing to confirm after rollback");
        assert!(s.stage(s.next_slot().unwrap(), Version(0, 2, 1))); assert_eq!(s.boot(), 2); assert!(s.confirm());
        assert_eq!((s.active, s.active_version, s.highest_confirmed), (2, Version(0, 2, 1), Version(0, 2, 1)));
        assert_eq!(s.next_slot(), Some(3)); assert_eq!(s.boot(), 2);
        s.stage(3, Version(0, 3, 0)); assert!(s.cancel()); assert_eq!(s.boot(), 2);
        s.stage(3, Version(0, 3, 0)); s.boot(); s.abandon_trial(); assert_eq!((s.booted, s.trial, s.last_rollback), (2, None, Some(Version(0, 3, 0))));
    }
    #[test] fn confirm_only_applies_to_the_trial_that_actually_booted() {
        let mut s = Slots::new(Version(0, 1, 0)); s.stage(1, Version(0, 2, 0)); assert!(!s.confirm(), "not booted yet");
    }
    #[test] fn state_round_trips_in_512_bytes_and_rejects_inconsistent_files() {
        let mut s = Slots::new(Version(0, 1, 0)); s.stage(1, Version(0, 2, 0)); s.boot();
        let b = s.format().unwrap(); assert_eq!(b.len(), SIZE); assert_eq!(Slots::parse(&b), Some(s));
        let bad = |t: &str| Slots::parse(t.as_bytes());
        assert_eq!(bad("hkos-slots v1\nactive 0 0.1.0\nhighest 0.1.0\ntrial 0 0.2.0 3\n"), None);
        assert_eq!(bad("hkos-slots v1\nactive 1 0.1.0\nhighest 0.1.0\ntrial 1 0.2.0 3\n"), None);
        assert_eq!(bad("hkos-slots v1\nactive 0 0.3.0\nhighest 0.1.0\n"), None);
        assert_eq!(bad("hkos-slots v1\nactive 0 0.1.0\nhighest 0.1.0\ntrial 1 0.2.0 9\n"), None);
        assert_eq!(bad("hkos-slots v1\nactive 0 0.1.0\nactive 0 0.1.0\nhighest 0.1.0\n"), None);
        assert_eq!(bad("hkos-slots v1\nactive 0 0.1.0\n"), None);
        assert_eq!(&dir_name(1), b"SLOT0001"); assert_eq!(&dir_name(1234), b"SLOT1234");
    }
}
