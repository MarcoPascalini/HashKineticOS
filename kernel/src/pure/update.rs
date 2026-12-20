// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! M1-B4 native updates (host-tested): Ed25519-signed manifests, anti-downgrade and A/B slots
//! with a bounded trial boot (hkos_boot::slots) that rolls back unless the new system confirms itself.
use alloc::string::String;
#[cfg(test)] use alloc::format;

pub use hkos_boot::slots::{Version, Slots, TRIAL_BOOTS, dir_name};

/// Official HashKineticOS website URL.
pub const OFFICIAL_WEBSITE: &str = "https://hashkinetic.com";

/// Default HTTPS base URL for signed automatic OS updates.
pub const DEFAULT_UPDATE_BASE_URL: &str = "https://hashkinetic.com/updates/";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest { pub version: Version, pub channel: String, pub image_sha256: [u8; 32], pub image_size: u64, pub needs_restart: bool }
#[derive(Debug, PartialEq, Eq)]
pub enum UpdateError { BadSignature, Malformed, Downgrade, SameVersion, WrongChannel, SizeMismatch, HashMismatch }
impl UpdateError {
    pub fn explain(&self) -> &'static str {
        match self {
            Self::BadSignature => "The update is not signed by a trusted HKOS key; nothing was installed.",
            Self::Malformed => "The update description is damaged or in an unknown format.",
            Self::Downgrade => "The update is older than the installed or previously installed system, so it was refused.",
            Self::SameVersion => "This version is already installed.",
            Self::WrongChannel => "The update is for a different update channel.",
            Self::SizeMismatch | Self::HashMismatch => "The downloaded system image does not match its signed description; nothing was installed.",
        }
    }
}
fn unhex32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 { return None; } let mut o = [0u8; 32];
    for i in 0..32 { o[i] = u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()?; } Some(o)
}
/// Verifies `sig` over the exact manifest bytes with any trusted key, then parses strictly.
pub fn verify_manifest(text: &[u8], sig: &[u8; 64], trusted: &[[u8; 32]]) -> Result<Manifest, UpdateError> {
    if text.len() > 4096 || !trusted.iter().any(|k| crate::crypto::ed25519_verify(k, text, sig)) { return Err(UpdateError::BadSignature); }
    let t = core::str::from_utf8(text).map_err(|_| UpdateError::Malformed)?;
    let mut lines = t.lines();
    if lines.next() != Some("hkos-update v1") { return Err(UpdateError::Malformed); }
    let (mut ver, mut ch, mut h, mut sz, mut rs) = (None, None, None, None, None);
    for l in lines {
        let (k, v) = l.split_once(' ').ok_or(UpdateError::Malformed)?;
        let slot_taken = match k {
            "version" => ver.replace(Version::parse(v).ok_or(UpdateError::Malformed)?).is_some(),
            "channel" => ch.replace(String::from(v)).is_some(),
            "image-sha256" => h.replace(unhex32(v).ok_or(UpdateError::Malformed)?).is_some(),
            "image-size" => sz.replace(v.parse::<u64>().map_err(|_| UpdateError::Malformed)?).is_some(),
            "restart" => rs.replace(match v { "yes" => true, "no" => false, _ => return Err(UpdateError::Malformed) }).is_some(),
            _ => return Err(UpdateError::Malformed),
        };
        if slot_taken { return Err(UpdateError::Malformed); }
    }
    match (ver, ch, h, sz) {
        (Some(version), Some(channel), Some(image_sha256), Some(image_size)) if image_size > 0 => Ok(Manifest { version, channel, image_sha256, image_size, needs_restart: rs.unwrap_or(true) }),
        _ => Err(UpdateError::Malformed),
    }
}
/// Policy before staging: channel, anti-downgrade (against the highest version ever confirmed) and image integrity.
pub fn check_image(m: &Manifest, channel: &str, installed: Version, highest_confirmed: Version, image: &[u8]) -> Result<(), UpdateError> {
    if m.channel != channel { return Err(UpdateError::WrongChannel); }
    if m.version == installed { return Err(UpdateError::SameVersion); }
    if m.version < installed || m.version < highest_confirmed { return Err(UpdateError::Downgrade); }
    if image.len() as u64 != m.image_size { return Err(UpdateError::SizeMismatch); }
    if !crate::crypto::ct_eq(&crate::crypto::sha256(image), &m.image_sha256) { return Err(UpdateError::HashMismatch); }
    Ok(())
}

/// A/B boot-failure auto-rollback policy for staged updates.
/// Falls back to the previous healthy slot once `max_boot_attempts` failed boots occur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BootRollbackPolicy {
    pub max_boot_attempts: u8,
}

/// Outcome of recording a boot attempt under `BootRollbackPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootAttemptOutcome {
    HealthyActive(u8),
    TrialBoot { slot: u8, attempt: u8, max_attempts: u8 },
    RolledBack { fallback_slot: u8, failed_version: Version },
}

/// Stateful A/B boot tracker enforcing `BootRollbackPolicy::max_boot_attempts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AbBootTracker {
    policy: BootRollbackPolicy,
    active_slot: u8,
    active_version: Version,
    trial: Option<(u8, Version, u8)>,
    last_rollback: Option<Version>,
}

impl AbBootTracker {
    pub fn new(active_slot: u8, active_version: Version, max_boot_attempts: u8) -> Self {
        Self {
            policy: BootRollbackPolicy {
                max_boot_attempts: max_boot_attempts.max(1),
            },
            active_slot,
            active_version,
            trial: None,
            last_rollback: None,
        }
    }

    pub fn max_boot_attempts(&self) -> u8 {
        self.policy.max_boot_attempts
    }

    pub fn active_slot(&self) -> u8 {
        self.active_slot
    }

    pub fn active_version(&self) -> Version {
        self.active_version
    }

    pub fn last_rollback(&self) -> Option<Version> {
        self.last_rollback
    }

    pub fn stage_trial(&mut self, slot: u8, version: Version) -> Result<(), UpdateError> {
        if slot == self.active_slot {
            return Err(UpdateError::Malformed);
        }
        if version == self.active_version {
            return Err(UpdateError::SameVersion);
        }
        if version < self.active_version {
            return Err(UpdateError::Downgrade);
        }
        self.trial = Some((slot, version, 0));
        Ok(())
    }

    pub fn record_boot_attempt(&mut self) -> BootAttemptOutcome {
        let Some((slot, ver, attempts)) = self.trial else {
            return BootAttemptOutcome::HealthyActive(self.active_slot);
        };
        if attempts >= self.policy.max_boot_attempts {
            self.trial = None;
            self.last_rollback = Some(ver);
            return BootAttemptOutcome::RolledBack {
                fallback_slot: self.active_slot,
                failed_version: ver,
            };
        }
        let next = attempts.saturating_add(1);
        self.trial = Some((slot, ver, next));
        BootAttemptOutcome::TrialBoot {
            slot,
            attempt: next,
            max_attempts: self.policy.max_boot_attempts,
        }
    }

    pub fn confirm_healthy(&mut self) -> bool {
        let Some((slot, ver, _)) = self.trial.take() else {
            return false;
        };
        self.active_slot = slot;
        self.active_version = ver;
        true
    }
}

/// Signed remote update manifest fetched from [`DEFAULT_UPDATE_BASE_URL`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteUpdateManifest {
    pub url: String,
    pub version: Version,
    pub channel: String,
    pub sha256: [u8; 32],
    pub size_bytes: u64,
    pub ed25519_sig: [u8; 64],
}

/// Errors returned by [`AutoUpdateChecker::evaluate`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoUpdateError {
    UntrustedUrl,
    WrongChannel,
    Downgrade,
    MissingSignature,
    MissingSha256,
    InvalidSize,
}

/// A/B staging verdict returned by [`AutoUpdateChecker::evaluate`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutoUpdateVerdict {
    UpToDate,
    StageToSlot {
        target_slot: u8,
        version: Version,
        url: String,
    },
}

/// Automatic update policy checker enforcing HTTPS-only official origin,
/// anti-downgrade, non-empty Ed25519 + SHA-256 metadata, and A/B slot staging.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoUpdateChecker {
    base_url: String,
    channel: String,
    installed: Version,
    highest_confirmed: Version,
    active_slot: u8,
}

impl AutoUpdateChecker {
    pub fn new(channel: &str, installed: Version, highest_confirmed: Version, active_slot: u8) -> Self {
        Self {
            base_url: String::from(DEFAULT_UPDATE_BASE_URL),
            channel: String::from(channel),
            installed,
            highest_confirmed,
            active_slot: active_slot & 1,
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn evaluate(&self, manifest: &RemoteUpdateManifest) -> Result<AutoUpdateVerdict, AutoUpdateError> {
        if !manifest.url.starts_with(DEFAULT_UPDATE_BASE_URL)
            || manifest.url.len() <= DEFAULT_UPDATE_BASE_URL.len()
            || manifest.url.contains("..")
            || manifest.url.bytes().any(|b| b <= 0x20 || b >= 0x7f)
        {
            return Err(AutoUpdateError::UntrustedUrl);
        }
        if manifest.channel != self.channel {
            return Err(AutoUpdateError::WrongChannel);
        }
        if manifest.version < self.installed || manifest.version < self.highest_confirmed {
            return Err(AutoUpdateError::Downgrade);
        }
        if manifest.version == self.installed {
            return Ok(AutoUpdateVerdict::UpToDate);
        }
        if manifest.ed25519_sig.iter().all(|&b| b == 0) {
            return Err(AutoUpdateError::MissingSignature);
        }
        if manifest.sha256.iter().all(|&b| b == 0) {
            return Err(AutoUpdateError::MissingSha256);
        }
        if manifest.size_bytes == 0 {
            return Err(AutoUpdateError::InvalidSize);
        }
        let target_slot = if self.active_slot == 0 { 1 } else { 0 };
        Ok(AutoUpdateVerdict::StageToSlot {
            target_slot,
            version: manifest.version,
            url: manifest.url.clone(),
        })
    }
}

// ============================================================================
// HK-24-02: Rollback Journal, Rescue Boot, Revoked Packages & Export Consent
// ============================================================================

pub const MAX_ROLLBACK_JOURNAL_ENTRIES: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageFault {
    Interrupted,
    CorruptImage,
    DiskFull,
    RevokedPackage,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JournalEntry {
    StagingStarted { target_slot: u8, version: Version, expected_bytes: u64 },
    StagingVerified { target_slot: u8, version: Version },
    Committed { active_slot: u8, version: Version },
    RolledBack { active_slot: u8, failed_version: Version, fault: StageFault },
}

/// Denylist of revoked package versions or image SHA-256 hashes (`HK-24-02`).
#[derive(Clone, Debug, Default)]
pub struct RevokedPackageList {
    versions: alloc::vec::Vec<Version>,
    hashes: alloc::vec::Vec<[u8; 32]>,
}

impl RevokedPackageList {
    pub fn new() -> Self { Self::default() }
    pub fn revoke_version(&mut self, v: Version) { if !self.versions.contains(&v) { self.versions.push(v); } }
    pub fn revoke_hash(&mut self, h: [u8; 32]) { if !self.hashes.contains(&h) { self.hashes.push(h); } }
    pub fn is_revoked(&self, v: Version, sha256: &[u8; 32]) -> bool {
        self.versions.contains(&v) || self.hashes.iter().any(|h| crate::crypto::ct_eq(h, sha256))
    }
}

/// Bounded update rollback journal handling disk-full, corrupt image, revoked package, and interruption recovery (`HK-24-02`).
#[derive(Clone, Debug)]
pub struct RollbackJournal {
    active_slot: u8,
    active_version: Version,
    pending: Option<(u8, Version)>,
    entries: alloc::vec::Vec<JournalEntry>,
}

impl RollbackJournal {
    pub fn new(active_slot: u8, active_version: Version) -> Self {
        Self { active_slot: active_slot & 1, active_version, pending: None, entries: alloc::vec::Vec::new() }
    }

    fn push(&mut self, e: JournalEntry) {
        if self.entries.len() >= MAX_ROLLBACK_JOURNAL_ENTRIES {
            self.entries.remove(0);
        }
        self.entries.push(e);
    }

    pub fn active_slot(&self) -> u8 { self.active_slot }
    pub fn active_version(&self) -> Version { self.active_version }
    pub fn entries(&self) -> &[JournalEntry] { &self.entries }

    /// Begin staging an update; leaves `pending = Some(...)` so an interruption can be cleanly rolled back.
    pub fn begin_stage(&mut self, target_slot: u8, version: Version, expected_bytes: u64) {
        self.pending = Some((target_slot & 1, version));
        self.push(JournalEntry::StagingStarted { target_slot: target_slot & 1, version, expected_bytes });
    }

    /// Verify and stage image with revocation, disk-space, and SHA-256 checks; rolls back cleanly on any fault.
    pub fn complete_stage(
        &mut self,
        target_slot: u8,
        version: Version,
        expected_sha256: &[u8; 32],
        image: &[u8],
        free_bytes: u64,
        revoked: &RevokedPackageList,
    ) -> Result<(), StageFault> {
        let slot = target_slot & 1;
        if self.pending.is_none() {
            self.begin_stage(slot, version, image.len() as u64);
        }
        if revoked.is_revoked(version, expected_sha256) {
            self.pending = None;
            self.push(JournalEntry::RolledBack { active_slot: self.active_slot, failed_version: version, fault: StageFault::RevokedPackage });
            return Err(StageFault::RevokedPackage);
        }
        if (image.len() as u64) > free_bytes {
            self.pending = None;
            self.push(JournalEntry::RolledBack { active_slot: self.active_slot, failed_version: version, fault: StageFault::DiskFull });
            return Err(StageFault::DiskFull);
        }
        let actual = crate::crypto::sha256(image);
        if !crate::crypto::ct_eq(&actual, expected_sha256) {
            self.pending = None;
            self.push(JournalEntry::RolledBack { active_slot: self.active_slot, failed_version: version, fault: StageFault::CorruptImage });
            return Err(StageFault::CorruptImage);
        }
        self.push(JournalEntry::StagingVerified { target_slot: slot, version });
        self.active_slot = slot;
        self.active_version = version;
        self.pending = None;
        self.push(JournalEntry::Committed { active_slot: slot, version });
        Ok(())
    }

    /// Recover from a power loss / interrupted staging transaction by rolling back to `active_slot`.
    pub fn recover_interrupted(&mut self) -> Option<Version> {
        let (_, failed_version) = self.pending.take()?;
        self.push(JournalEntry::RolledBack {
            active_slot: self.active_slot,
            failed_version,
            fault: StageFault::Interrupted,
        });
        Some(failed_version)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootMode { Normal, Rescue }

/// Triggers rescue boot after repeated consecutive boot failures without losing rollback state (`HK-24-02`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RescueBootGuard {
    pub rescue_threshold: u8,
    pub consecutive_failures: u8,
}

impl RescueBootGuard {
    pub const fn new(rescue_threshold: u8) -> Self {
        Self { rescue_threshold: if rescue_threshold == 0 { 1 } else { rescue_threshold }, consecutive_failures: 0 }
    }

    pub fn record_boot_failure(&mut self) -> BootMode {
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        if self.consecutive_failures >= self.rescue_threshold { BootMode::Rescue } else { BootMode::Normal }
    }

    pub fn confirm_boot_ok(&mut self) { self.consecutive_failures = 0; }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportConsentError { ConsentRequired }

/// Gate diagnostic report export on explicit user consent and always strip PII (`HK-24-02`).
pub fn export_diagnostics_with_consent(user_consented: bool, raw_lines: &[&str]) -> Result<String, ExportConsentError> {
    if !user_consented {
        return Err(ExportConsentError::ConsentRequired);
    }
    let mut out = String::from("HKOS Sanitized Diagnostic Export (user_consented=true)\n");
    for l in raw_lines.iter().take(128) {
        out.push_str(&crate::boot_log::redact_pii(l));
        out.push('\n');
    }
    Ok(out)
}

#[cfg(test)] mod tests {
    use super::*;
    use ed25519_dalek::{SigningKey, Signer};
    fn key() -> SigningKey { SigningKey::from_bytes(&[9; 32]) }
    fn manifest(v: &str, img: &[u8]) -> String { format!("hkos-update v1\nversion {}\nchannel stable\nimage-sha256 {}\nimage-size {}\nrestart yes\n", v, crate::crypto::sha256(img).iter().map(|b| format!("{:02x}", b)).collect::<String>(), img.len()) }
    fn signed(t: &str) -> [u8; 64] { key().sign(t.as_bytes()).to_bytes() }
    fn pk() -> [u8; 32] { key().verifying_key().to_bytes() }
    #[test] fn only_trusted_signatures_over_exact_bytes_are_accepted() {
        let img = b"new system image"; let t = manifest("0.2.0", img); let sig = signed(&t);
        let m = verify_manifest(t.as_bytes(), &sig, &[pk()]).unwrap(); assert_eq!(m.version, Version(0, 2, 0));
        assert_eq!(verify_manifest(t.replace("0.2.0", "9.9.9").as_bytes(), &sig, &[pk()]), Err(UpdateError::BadSignature));
        assert_eq!(verify_manifest(t.as_bytes(), &sig, &[SigningKey::from_bytes(&[1; 32]).verifying_key().to_bytes()]), Err(UpdateError::BadSignature));
        let mut bad = sig; bad[5] ^= 1; assert_eq!(verify_manifest(t.as_bytes(), &bad, &[pk()]), Err(UpdateError::BadSignature));
        let dup = t.clone() + "version 0.3.0\n"; assert_eq!(verify_manifest(dup.as_bytes(), &signed(&dup), &[pk()]), Err(UpdateError::Malformed));
    }
    #[test] fn downgrades_wrong_channel_and_tampered_images_are_refused() {
        let img = b"image"; let t = manifest("0.2.0", img); let m = verify_manifest(t.as_bytes(), &signed(&t), &[pk()]).unwrap();
        assert_eq!(check_image(&m, "stable", Version(0, 1, 0), Version(0, 1, 0), img), Ok(()));
        assert_eq!(check_image(&m, "stable", Version(0, 3, 0), Version(0, 3, 0), img), Err(UpdateError::Downgrade));
        assert_eq!(check_image(&m, "stable", Version(0, 1, 0), Version(0, 2, 5), img), Err(UpdateError::Downgrade), "rolled back to old slot still refuses older than ever confirmed");
        assert_eq!(check_image(&m, "stable", Version(0, 2, 0), Version(0, 2, 0), img), Err(UpdateError::SameVersion));
        assert_eq!(check_image(&m, "beta", Version(0, 1, 0), Version(0, 1, 0), img), Err(UpdateError::WrongChannel));
        assert_eq!(check_image(&m, "stable", Version(0, 1, 0), Version(0, 1, 0), b"imagE"), Err(UpdateError::HashMismatch));
        assert_eq!(check_image(&m, "stable", Version(0, 1, 0), Version(0, 1, 0), b"image!"), Err(UpdateError::SizeMismatch));
    }
    #[test] fn signed_key_rotation_and_empty_keyring_refusal() {
        let old_k = SigningKey::from_bytes(&[9; 32]);
        let new_k = SigningKey::from_bytes(&[7; 32]);
        let old_pk = old_k.verifying_key().to_bytes();
        let new_pk = new_k.verifying_key().to_bytes();
        let img = b"rotated image";
        let t = manifest("0.3.0", img);
        let old_sig = old_k.sign(t.as_bytes()).to_bytes();
        let new_sig = new_k.sign(t.as_bytes()).to_bytes();
        // Empty trusted keyring refuses every update.
        assert_eq!(verify_manifest(t.as_bytes(), &old_sig, &[]), Err(UpdateError::BadSignature));
        // During rotation, both old and new trusted keys verify.
        assert!(verify_manifest(t.as_bytes(), &old_sig, &[old_pk, new_pk]).is_ok());
        assert!(verify_manifest(t.as_bytes(), &new_sig, &[old_pk, new_pk]).is_ok());
        // After retiring old key, only new key verifies.
        assert_eq!(verify_manifest(t.as_bytes(), &old_sig, &[new_pk]), Err(UpdateError::BadSignature));
        assert!(verify_manifest(t.as_bytes(), &new_sig, &[new_pk]).is_ok());
    }
    #[test] fn slots_trial_rollback_and_confirm_lifecycle() {
        let mut s = Slots::new(Version(0, 1, 0));
        let slot = s.next_slot().unwrap();
        s.stage(slot, Version(0, 2, 0));
        assert_eq!(s.trial, Some((slot, Version(0, 2, 0), TRIAL_BOOTS)));
        // Exhaust trial boots without confirming -> automatic rollback to active slot.
        for _ in 0..TRIAL_BOOTS {
            assert_eq!(s.boot(), slot);
        }
        assert_eq!(s.boot(), s.active);
        assert_eq!(s.trial, None);
        assert_eq!(s.last_rollback, Some(Version(0, 2, 0)));
        // Stage a newer version and confirm it -> updates highest_confirmed.
        let slot2 = s.next_slot().unwrap();
        s.stage(slot2, Version(0, 3, 0));
        assert_eq!(s.boot(), slot2);
        assert!(s.confirm());
        assert_eq!(s.active, slot2);
        assert_eq!(s.active_version, Version(0, 3, 0));
        assert_eq!(s.highest_confirmed, Version(0, 3, 0));
    }
    #[test] fn ab_boot_tracker_rolls_back_after_max_boot_attempts_and_confirms_healthy() {
        let mut tracker = AbBootTracker::new(0, Version(0, 1, 0), 3);
        assert_eq!(tracker.max_boot_attempts(), 3);
        assert_eq!(tracker.record_boot_attempt(), BootAttemptOutcome::HealthyActive(0));

        // Refuses staging on active slot or downgrade/same version.
        assert_eq!(tracker.stage_trial(0, Version(0, 2, 0)), Err(UpdateError::Malformed));
        assert_eq!(tracker.stage_trial(1, Version(0, 1, 0)), Err(UpdateError::SameVersion));
        assert_eq!(tracker.stage_trial(1, Version(0, 0, 9)), Err(UpdateError::Downgrade));

        // Stage v0.2.0 on slot 1 and fail 3 boots without confirming -> auto-rollback to slot 0.
        tracker.stage_trial(1, Version(0, 2, 0)).unwrap();
        assert_eq!(tracker.record_boot_attempt(), BootAttemptOutcome::TrialBoot { slot: 1, attempt: 1, max_attempts: 3 });
        assert_eq!(tracker.record_boot_attempt(), BootAttemptOutcome::TrialBoot { slot: 1, attempt: 2, max_attempts: 3 });
        assert_eq!(tracker.record_boot_attempt(), BootAttemptOutcome::TrialBoot { slot: 1, attempt: 3, max_attempts: 3 });
        assert_eq!(tracker.record_boot_attempt(), BootAttemptOutcome::RolledBack { fallback_slot: 0, failed_version: Version(0, 2, 0) });
        assert_eq!(tracker.active_slot(), 0);
        assert_eq!(tracker.active_version(), Version(0, 1, 0));
        assert_eq!(tracker.last_rollback(), Some(Version(0, 2, 0)));
        assert_eq!(tracker.record_boot_attempt(), BootAttemptOutcome::HealthyActive(0));

        // Stage v0.3.0 on slot 1 and confirm on attempt 1 -> slot 1 becomes active.
        tracker.stage_trial(1, Version(0, 3, 0)).unwrap();
        assert_eq!(tracker.record_boot_attempt(), BootAttemptOutcome::TrialBoot { slot: 1, attempt: 1, max_attempts: 3 });
        assert!(tracker.confirm_healthy());
        assert_eq!(tracker.active_slot(), 1);
        assert_eq!(tracker.active_version(), Version(0, 3, 0));
        assert_eq!(tracker.record_boot_attempt(), BootAttemptOutcome::HealthyActive(1));
    }

    #[test]
    fn auto_update_checker_enforces_official_https_signature_and_ab_staging() {
        assert_eq!(OFFICIAL_WEBSITE, "https://hashkinetic.com");
        assert_eq!(DEFAULT_UPDATE_BASE_URL, "https://hashkinetic.com/updates/");

        let checker = AutoUpdateChecker::new("stable", Version(0, 2, 0), Version(0, 2, 0), 0);
        assert_eq!(checker.base_url(), DEFAULT_UPDATE_BASE_URL);

        let valid = RemoteUpdateManifest {
            url: String::from("https://hashkinetic.com/updates/hkos-0.3.0.img"),
            version: Version(0, 3, 0),
            channel: String::from("stable"),
            sha256: [0xAB; 32],
            size_bytes: 64 * 1024 * 1024,
            ed25519_sig: [0xCD; 64],
        };
        assert_eq!(
            checker.evaluate(&valid),
            Ok(AutoUpdateVerdict::StageToSlot {
                target_slot: 1,
                version: Version(0, 3, 0),
                url: valid.url.clone(),
            })
        );

        let checker_slot1 = AutoUpdateChecker::new("stable", Version(0, 2, 0), Version(0, 2, 0), 1);
        assert_eq!(
            checker_slot1.evaluate(&valid),
            Ok(AutoUpdateVerdict::StageToSlot {
                target_slot: 0,
                version: Version(0, 3, 0),
                url: valid.url.clone(),
            })
        );

        // Non-HTTPS, foreign host, and traversal URLs are refused.
        for bad_url in [
            "http://hashkinetic.com/updates/hkos-0.3.0.img",
            "https://evil.example/updates/hkos-0.3.0.img",
            "https://hashkinetic.com/updates/",
            "https://hashkinetic.com/updates/../secret.img",
        ] {
            let mut m = valid.clone();
            m.url = String::from(bad_url);
            assert_eq!(checker.evaluate(&m), Err(AutoUpdateError::UntrustedUrl));
        }

        // Same version -> UpToDate; downgrade or below highest_confirmed -> Downgrade.
        let mut same = valid.clone();
        same.version = Version(0, 2, 0);
        assert_eq!(checker.evaluate(&same), Ok(AutoUpdateVerdict::UpToDate));

        let mut older = valid.clone();
        older.version = Version(0, 1, 9);
        assert_eq!(checker.evaluate(&older), Err(AutoUpdateError::Downgrade));

        let rolled_back = AutoUpdateChecker::new("stable", Version(0, 2, 0), Version(0, 4, 0), 0);
        assert_eq!(rolled_back.evaluate(&valid), Err(AutoUpdateError::Downgrade));

        // Channel, signature, SHA-256, and size checks.
        let mut bad_ch = valid.clone();
        bad_ch.channel = String::from("beta");
        assert_eq!(checker.evaluate(&bad_ch), Err(AutoUpdateError::WrongChannel));

        let mut no_sig = valid.clone();
        no_sig.ed25519_sig = [0; 64];
        assert_eq!(checker.evaluate(&no_sig), Err(AutoUpdateError::MissingSignature));

        let mut no_sha = valid.clone();
        no_sha.sha256 = [0; 32];
        assert_eq!(checker.evaluate(&no_sha), Err(AutoUpdateError::MissingSha256));

        let mut zero_sz = valid;
        zero_sz.size_bytes = 0;
        assert_eq!(checker.evaluate(&zero_sz), Err(AutoUpdateError::InvalidSize));
    }

    #[test] fn hk_24_02_rollback_journal_faults_revocation_rescue_and_consent() {
        let mut j = RollbackJournal::new(0, Version(1, 0, 0));
        let mut revoked = RevokedPackageList::new();
        revoked.revoke_version(Version(1, 0, 1));
        let img = b"signed-kernel-payload";
        let sha = crate::crypto::sha256(img);

        // 1. Revoked package refused and rolled back.
        assert_eq!(j.complete_stage(1, Version(1, 0, 1), &sha, img, 1024, &revoked), Err(StageFault::RevokedPackage));
        assert_eq!((j.active_slot(), j.active_version()), (0, Version(1, 0, 0)));

        // 2. Disk-full fault rolls back cleanly without switching slot.
        assert_eq!(j.complete_stage(1, Version(1, 1, 0), &sha, img, 4, &revoked), Err(StageFault::DiskFull));
        assert_eq!(j.active_slot(), 0);

        // 3. Corrupt staged image rolls back cleanly.
        assert_eq!(j.complete_stage(1, Version(1, 1, 0), &sha, b"corrupt-payload-bytes", 1024, &revoked), Err(StageFault::CorruptImage));
        assert_eq!(j.active_slot(), 0);

        // 4. Interrupted signed update recovers cleanly to prior slot.
        j.begin_stage(1, Version(1, 1, 0), img.len() as u64);
        assert_eq!(j.recover_interrupted(), Some(Version(1, 1, 0)));
        assert_eq!(j.active_slot(), 0);

        // 5. Clean signed update commits to slot 1.
        assert_eq!(j.complete_stage(1, Version(1, 1, 0), &sha, img, 1024, &revoked), Ok(()));
        assert_eq!((j.active_slot(), j.active_version()), (1, Version(1, 1, 0)));

        // 6. Rescue-boot guard triggers after repeated boot failures and resets on healthy boot.
        let mut rescue = RescueBootGuard::new(3);
        assert_eq!(rescue.record_boot_failure(), BootMode::Normal);
        assert_eq!(rescue.record_boot_failure(), BootMode::Normal);
        assert_eq!(rescue.record_boot_failure(), BootMode::Rescue);
        rescue.confirm_boot_ok();
        assert_eq!(rescue.consecutive_failures, 0);

        // 7. Diagnostic export requires explicit user consent and strips PII.
        assert_eq!(export_diagnostics_with_consent(false, &["user=alice"]), Err(ExportConsentError::ConsentRequired));
        let exported = export_diagnostics_with_consent(true, &["/home/alice/log.txt 10.0.0.5 token=abc"]).unwrap();
        assert!(!exported.contains("alice") && !exported.contains("10.0.0.5") && !exported.contains("abc"));
        assert!(exported.contains("/home/<redacted>/log.txt") && exported.contains("<ip-redacted>"));
    }
}
