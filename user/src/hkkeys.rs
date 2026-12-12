// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Authenticated Debian/Ubuntu keyring updates for hk.
//! - New or replaced keys arrive only in an HKOS keyring bundle signed (Ed25519, exact bytes) by an
//!   HKOS release key, with a strictly increasing serial (no rollback) and only self-signed keys.
//! - Revocations and withdrawn fingerprints are sticky: no bundle can remove them.
//! - Revocations may also come from any source (e.g. a distro keyring package or key server copy)
//!   when the revocation is cryptographically made by a key HKOS already trusts; that can only
//!   remove trust, never add it.
use alloc::string::String;
use alloc::vec::Vec;
use crate::pgp::{self, Key, PgpError};

pub const MAGIC: &str = "HKOS-KEYRING-BUNDLE 1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustState {
    pub distro: String,
    pub serial: u64,
    /// OpenPGP keyring (armored or binary) from the newest accepted bundle.
    pub keyring: Vec<u8>,
    pub withdrawn: Vec<[u8; 20]>,
    pub revoked: Vec<[u8; 20]>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum KeyUpdateError { BadSignature, Malformed, WrongDistro, Rollback, Keyring(PgpError), UnsignedKey }

fn hex20(s: &str) -> Option<[u8; 20]> {
    if s.len() != 40 { return None; }
    let mut o = [0u8; 20];
    for i in 0..20 { o[i] = u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()?; }
    Some(o)
}
fn push_unique(v: &mut Vec<[u8; 20]>, f: [u8; 20]) { if !v.contains(&f) { v.push(f); } }

pub struct Bundle<'a> { pub distro: &'a str, pub serial: u64, pub withdrawn: Vec<[u8; 20]>, pub keyring: &'a [u8] }

/// Parse bundle text: MAGIC, then `distro:`, `serial:`, any `withdrawn: <40 hex>` lines, then a
/// `keyring:` line followed by the keyring until the end of the file.
pub fn parse_bundle(b: &[u8]) -> Result<Bundle<'_>, KeyUpdateError> {
    // Only the header must be text; the keyring after `keyring:` may be armored or binary.
    let hdr_end = b.windows(10).position(|w| w == b"\nkeyring:\n").map(|i| i + 10).ok_or(KeyUpdateError::Malformed)?;
    let t = core::str::from_utf8(&b[..hdr_end]).map_err(|_| KeyUpdateError::Malformed)?;
    let rest = t.strip_prefix(MAGIC).and_then(|r| r.strip_prefix('\n')).ok_or(KeyUpdateError::Malformed)?;
    let (mut distro, mut serial, mut withdrawn) = (None, None, Vec::new());
    let mut off = t.len() - rest.len();
    for line in rest.split_inclusive('\n') {
        off += line.len();
        let l = line.trim_end();
        if l == "keyring:" {
            let (d, s) = (distro.ok_or(KeyUpdateError::Malformed)?, serial.ok_or(KeyUpdateError::Malformed)?);
            if off != hdr_end || off >= b.len() { return Err(KeyUpdateError::Malformed); }
            return Ok(Bundle { distro: d, serial: s, withdrawn, keyring: &b[off..] });
        }
        let (k, v) = l.split_once(": ").ok_or(KeyUpdateError::Malformed)?;
        match k {
            "distro" if distro.is_none() && matches!(v, "debian" | "ubuntu") => distro = Some(v),
            "serial" if serial.is_none() => serial = Some(v.parse().map_err(|_| KeyUpdateError::Malformed)?),
            "withdrawn" => withdrawn.push(hex20(v).ok_or(KeyUpdateError::Malformed)?),
            _ => return Err(KeyUpdateError::Malformed),
        }
    }
    Err(KeyUpdateError::Malformed)
}

/// Accept a signed bundle and return the new state; the old state is unchanged on any error.
pub fn apply_bundle(state: &TrustState, bundle: &[u8], sig: &[u8; 64], hkos_keys: &[[u8; 32]]) -> Result<TrustState, KeyUpdateError> {
    let s = ed25519_dalek::Signature::from_bytes(sig);
    let ok = hkos_keys.iter().any(|k| ed25519_dalek::VerifyingKey::from_bytes(k).map_or(false, |vk| vk.verify_strict(bundle, &s).is_ok()));
    if !ok { return Err(KeyUpdateError::BadSignature); }
    let b = parse_bundle(bundle)?;
    if b.distro != state.distro { return Err(KeyUpdateError::WrongDistro); }
    if b.serial <= state.serial { return Err(KeyUpdateError::Rollback); }
    let keys = pgp::keyring(b.keyring).map_err(KeyUpdateError::Keyring)?;
    if keys.iter().any(|k| !k.self_signed && !k.revoked) { return Err(KeyUpdateError::UnsignedKey); }
    let mut next = TrustState { distro: state.distro.clone(), serial: b.serial, keyring: b.keyring.to_vec(), withdrawn: state.withdrawn.clone(), revoked: state.revoked.clone() };
    for w in b.withdrawn { push_unique(&mut next.withdrawn, w); }
    for k in keys.iter().filter(|k| k.revoked) { push_unique(&mut next.revoked, k.fingerprint); }
    Ok(next)
}

/// Apply revocations from untrusted input; only revocations verifiably made by a currently trusted
/// key are recorded. Returns how many new fingerprints were revoked.
pub fn apply_revocations(state: &mut TrustState, untrusted: &[u8]) -> usize {
    let Ok(current) = pgp::keyring(&state.keyring) else { return 0 };
    let Ok(incoming) = pgp::keyring(untrusted) else { return 0 };
    let mut n = 0;
    for k in incoming.iter().filter(|k| k.revoked && k.revocation_verified) {
        // same fingerprint means same key material (fingerprint hashes the public key packet)
        if current.iter().any(|c| c.fingerprint == k.fingerprint && c.material == k.material) && !state.revoked.contains(&k.fingerprint) {
            state.revoked.push(k.fingerprint); n += 1;
        }
    }
    n
}

/// Keys to use for verification, with sticky revocations applied.
pub fn effective_keys(state: &TrustState) -> Result<Vec<Key>, PgpError> {
    let mut keys = pgp::keyring(&state.keyring)?;
    for k in keys.iter_mut() { if state.revoked.contains(&k.fingerprint) || state.revoked.contains(&k.primary) { k.revoked = true; } }
    Ok(keys)
}
