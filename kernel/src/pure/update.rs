// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! M1-B4 native updates (host-tested): Ed25519-signed manifests, anti-downgrade and A/B slots
//! with a bounded trial boot (hkos_boot::slots) that rolls back unless the new system confirms itself.
use alloc::string::String;
#[cfg(test)] use alloc::format;

pub use hkos_boot::slots::{Version, Slots, TRIAL_BOOTS, dir_name};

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
}
