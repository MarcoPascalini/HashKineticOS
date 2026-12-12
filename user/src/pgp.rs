// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Minimal OpenPGP v4 verifier for hk: Debian/Ubuntu `Release.gpg` (detached, binary sig type 0x00)
//! and `InRelease` (cleartext, canonical-text sig type 0x01). RSA PKCS#1 v1.5 and Ed25519 (algo 22/27),
//! SHA-256/SHA-512. Key validity is checked at the caller's time `now`:
//! - expiry only from cryptographically verified self-signatures (UID/direct 0x10-0x13/0x1F, subkey binding 0x18);
//!   a key without a verified self-signature is unusable;
//! - any revocation packet (0x20 key, 0x28 subkey) makes the key unusable (fail closed, also designated revokers);
//! - fingerprints on the HKOS withdrawn list are unusable; subkeys inherit their primary's state;
//! - data signatures must be created after the key, not in the future, and not past their own expiry.
use alloc::string::String;
use alloc::vec::Vec;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Material { Rsa { n: Vec<u8>, e: Vec<u8> }, Ed25519([u8; 32]) }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub material: Material,
    pub fingerprint: [u8; 20],
    pub primary: [u8; 20],
    pub created: u32,
    /// Absolute expiry (unix seconds); None = never.
    pub expires: Option<u64>,
    pub revoked: bool,
    /// The revocation was cryptographically made by this key's primary (usable from untrusted sources).
    pub revocation_verified: bool,
    pub self_signed: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PgpError { Armor, Packet, Unsupported, NoValidSignature, KeyExpired, KeyRevoked, KeyWithdrawn, SignatureExpired, NotCleartext }

const ED25519_OID: &[u8] = &[0x2B, 0x06, 0x01, 0x04, 0x01, 0xDA, 0x47, 0x0F, 0x01];
/// Signatures dated more than this far in the future are refused (clock skew allowance).
pub const FUTURE_SLACK: u64 = 24 * 3600;

fn b64(c: u8) -> Option<u32> {
    Some(match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' => 62, b'/' => 63, _ => return None } as u32)
}

fn decode_b64_lines<'a>(lines: impl Iterator<Item = &'a str>) -> Result<Vec<u8>, PgpError> {
    let (mut acc, mut bits, mut out) = (0u32, 0u32, Vec::new());
    for l in lines {
        let l = l.trim();
        if l.starts_with("-----END") || l.starts_with('=') { break; }
        for &c in l.as_bytes() {
            if c == b'=' { break; }
            let v = b64(c).ok_or(PgpError::Armor)?;
            acc = (acc << 6) | v; bits += 6;
            if bits >= 8 { bits -= 8; out.push((acc >> bits) as u8); acc &= (1 << bits) - 1; }
        }
    }
    if out.is_empty() { Err(PgpError::Armor) } else { Ok(out) }
}

/// Decode ASCII armor (one block); binary input is returned unchanged.
pub fn dearmor(input: &[u8]) -> Result<Vec<u8>, PgpError> {
    let Ok(t) = core::str::from_utf8(input) else { return Ok(input.to_vec()) };
    let Some(start) = t.find("-----BEGIN PGP ") else { return Ok(input.to_vec()) };
    let mut lines = t[start..].lines().skip(1);
    for l in lines.by_ref() { if l.trim().is_empty() { break; } }
    decode_b64_lines(lines)
}

/// Split into (tag, body) packets; supports old and new length formats (no partial lengths).
pub fn packets(d: &[u8]) -> Result<Vec<(u8, &[u8])>, PgpError> {
    let (mut p, mut out) = (0, Vec::new());
    while p < d.len() {
        let h = d[p]; p += 1;
        if h & 0x80 == 0 { return Err(PgpError::Packet); }
        let (tag, len) = if h & 0x40 != 0 {
            let o = *d.get(p).ok_or(PgpError::Packet)? as usize; p += 1;
            let len = if o < 192 { o } else if o < 224 {
                let o2 = *d.get(p).ok_or(PgpError::Packet)? as usize; p += 1; ((o - 192) << 8) + o2 + 192
            } else if o == 255 {
                let b = d.get(p..p + 4).ok_or(PgpError::Packet)?; p += 4; u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize
            } else { return Err(PgpError::Unsupported) };
            (h & 0x3F, len)
        } else {
            let n = match h & 3 { 0 => 1, 1 => 2, 2 => 4, _ => return Err(PgpError::Unsupported) };
            let b = d.get(p..p + n).ok_or(PgpError::Packet)?; p += n;
            ((h >> 2) & 0x0F, b.iter().fold(0usize, |a, &x| (a << 8) | x as usize))
        };
        let end = p.checked_add(len).ok_or(PgpError::Packet)?;
        out.push((tag, d.get(p..end).ok_or(PgpError::Packet)?)); p = end;
    }
    Ok(out)
}

fn mpi<'a>(d: &'a [u8], p: &mut usize) -> Result<&'a [u8], PgpError> {
    let b = d.get(*p..*p + 2).ok_or(PgpError::Packet)?;
    let bits = u16::from_be_bytes([b[0], b[1]]) as usize; *p += 2;
    let v = d.get(*p..*p + (bits + 7) / 8).ok_or(PgpError::Packet)?; *p += (bits + 7) / 8;
    Ok(v)
}

fn be32(b: &[u8]) -> u32 { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) }

fn key_material(b: &[u8]) -> Option<Material> {
    if b.len() < 6 || b[0] != 4 { return None; }
    let mut p = 6;
    match b[5] {
        1 | 3 => { let n = mpi(b, &mut p).ok()?.to_vec(); let e = mpi(b, &mut p).ok()?.to_vec(); if n.len() >= 256 { Some(Material::Rsa { n, e }) } else { None } }
        22 => {
            let ol = *b.get(p)? as usize;
            if b.get(p + 1..p + 1 + ol) != Some(ED25519_OID) { return None; }
            p += 1 + ol;
            let q = mpi(b, &mut p).ok()?;
            if q.len() == 33 && q[0] == 0x40 { Some(Material::Ed25519(q[1..].try_into().ok()?)) } else { None }
        }
        27 => Some(Material::Ed25519(b.get(6..38)?.try_into().ok()?)),
        _ => None,
    }
}

fn key_hash_prefix(body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(body.len() + 3);
    v.push(0x99); v.extend_from_slice(&(body.len() as u16).to_be_bytes()); v.extend_from_slice(body); v
}

fn fingerprint(body: &[u8]) -> [u8; 20] { Sha1::digest(&key_hash_prefix(body)).into() }

/// Parsed v4 signature packet.
struct Sig<'a> { sigtype: u8, algo: u8, hash_algo: u8, hashed_end: usize, body: &'a [u8], left16: &'a [u8], mpis: &'a [u8], created: Option<u32>, sig_expires: Option<u32>, key_expires: Option<u32> }

fn subpackets(area: &[u8], mut f: impl FnMut(u8, &[u8])) -> Option<()> {
    let mut p = 0;
    while p < area.len() {
        let o = area[p] as usize; p += 1;
        let len = if o < 192 { o } else if o < 255 { let o2 = *area.get(p)? as usize; p += 1; ((o - 192) << 8) + o2 + 192 }
            else { let b = area.get(p..p + 4)?; p += 4; be32(b) as usize };
        if len == 0 { return None; }
        let sp = area.get(p..p.checked_add(len)?)?; p += len;
        f(sp[0] & 0x7F, &sp[1..]);
    }
    Some(())
}

fn parse_sig(b: &[u8]) -> Option<Sig<'_>> {
    if b.len() < 6 || b[0] != 4 { return None; }
    let hl = u16::from_be_bytes([b[4], b[5]]) as usize;
    let hashed_end = 6usize.checked_add(hl)?;
    let ub = b.get(hashed_end..hashed_end + 2)?;
    let rest = hashed_end + 2 + u16::from_be_bytes([ub[0], ub[1]]) as usize;
    let (left16, mpis) = (b.get(rest..rest + 2)?, b.get(rest + 2..)?);
    let (mut created, mut sig_expires, mut key_expires) = (None, None, None);
    subpackets(&b[6..hashed_end], |t, d| if d.len() == 4 { match t { 2 => created = Some(be32(d)), 3 => sig_expires = Some(be32(d)), 9 => key_expires = Some(be32(d)), _ => {} } })?;
    Some(Sig { sigtype: b[1], algo: b[2], hash_algo: b[3], hashed_end, body: b, left16, mpis, created, sig_expires, key_expires })
}

fn digest_of(sig: &Sig, parts: &[&[u8]]) -> Option<Vec<u8>> {
    let mut trailer = sig.body[..sig.hashed_end].to_vec();
    trailer.extend_from_slice(&[4, 0xFF]);
    trailer.extend_from_slice(&(sig.hashed_end as u32).to_be_bytes());
    let d: Vec<u8> = match sig.hash_algo {
        8 => { let mut h = Sha256::new(); for p in parts { h.update(p); } h.update(&trailer); h.finalize().to_vec() }
        10 => { let mut h = Sha512::new(); for p in parts { h.update(p); } h.update(&trailer); h.finalize().to_vec() }
        _ => return None,
    };
    if d[..2] == *sig.left16 { Some(d) } else { None }
}

fn left_pad(v: &[u8], n: usize) -> Option<Vec<u8>> {
    if v.len() > n { return None; }
    let mut o = alloc::vec![0u8; n - v.len()]; o.extend_from_slice(v); Some(o)
}

fn verify_raw(m: &Material, sig: &Sig, digest: &[u8]) -> bool {
    let mut p = 0;
    match (m, sig.algo) {
        (Material::Rsa { n, e }, 1 | 3) => {
            let Ok(s) = mpi(sig.mpis, &mut p) else { return false };
            let Some(s) = left_pad(s, n.len()) else { return false };
            let bits = (n.len() * 8) as u32;
            let (Ok(nn), Ok(ee)) = (rsa::BoxedUint::from_be_slice(n, bits), rsa::BoxedUint::from_be_slice(e, bits)) else { return false };
            let Ok(pk) = rsa::PublicKey::new(nn, ee) else { return false };
            let scheme = match sig.hash_algo { 8 => rsa::Pkcs1v15Sign::new::<Sha256>(), 10 => rsa::Pkcs1v15Sign::new::<Sha512>(), _ => return false };
            pk.verify(scheme, digest, &s).is_ok()
        }
        (Material::Ed25519(k), 22 | 27) => {
            let mut raw = [0u8; 64];
            if sig.algo == 27 { let Some(b) = sig.mpis.get(..64) else { return false }; raw.copy_from_slice(b); } else {
                let (Ok(r), Ok(s)) = (mpi(sig.mpis, &mut p), mpi(sig.mpis, &mut p)) else { return false };
                let (Some(r), Some(s)) = (left_pad(r, 32), left_pad(s, 32)) else { return false };
                raw[..32].copy_from_slice(&r); raw[32..].copy_from_slice(&s);
            }
            let Ok(vk) = ed25519_dalek::VerifyingKey::from_bytes(k) else { return false };
            vk.verify_strict(digest, &ed25519_dalek::Signature::from_bytes(&raw)).is_ok()
        }
        _ => false,
    }
}

/// Parse a keyring (armored or binary, several keys allowed). Unsupported key algorithms are skipped.
/// Self-signatures are verified; expiry and revocation are recorded per key.
pub fn keyring(input: &[u8]) -> Result<Vec<Key>, PgpError> {
    let raw = dearmor(input)?;
    let pk = packets(&raw)?;
    let mut keys: Vec<Key> = Vec::new();
    // per primary: body, material index, newest verified self-sig time
    let (mut prim_body, mut prim_mat): (Option<&[u8]>, Option<Material>) = (None, None);
    let mut prim_fpr = [0u8; 20];
    let mut uid: Option<&[u8]> = None;
    let mut sub: Option<(&[u8], usize)> = None; // (body, index in keys)
    let mut prim_idx: Option<usize> = None;
    let mut newest: alloc::collections::BTreeMap<usize, u32> = alloc::collections::BTreeMap::new();
    for (tag, b) in pk {
        match tag {
            6 => {
                prim_body = Some(b); uid = None; sub = None; prim_fpr = fingerprint(b);
                prim_mat = key_material(b);
                prim_idx = prim_mat.clone().map(|m| {
                    keys.push(Key { material: m, fingerprint: prim_fpr, primary: prim_fpr, created: be32(&b[1..5]), expires: None, revoked: false, revocation_verified: false, self_signed: false });
                    keys.len() - 1
                });
            }
            13 => { uid = Some(b); sub = None; }
            14 => {
                uid = None;
                let fpr = fingerprint(b);
                sub = key_material(b).map(|m| {
                    keys.push(Key { material: m, fingerprint: fpr, primary: prim_fpr, created: be32(&b[1..5]), expires: None, revoked: false, revocation_verified: false, self_signed: false });
                    (b, keys.len() - 1)
                });
                if sub.is_none() { sub = Some((b, usize::MAX)); }
            }
            2 => {
                let (Some(pb), Some(s)) = (prim_body, parse_sig(b)) else { continue };
                let target = match s.sigtype { 0x28 | 0x18 => sub.map(|x| x.1), _ => if sub.is_none() { prim_idx } else { None } };
                let pre = key_hash_prefix(pb);
                if s.sigtype == 0x20 || s.sigtype == 0x28 {
                    let i = if s.sigtype == 0x20 { prim_idx } else { target.filter(|&i| i != usize::MAX) };
                    let Some(i) = i else { continue };
                    keys[i].revoked = true; // fail closed even when unverifiable (designated revokers)
                    let d = if s.sigtype == 0x20 { digest_of(&s, &[&pre]) } else { sub.and_then(|(sb, _)| digest_of(&s, &[&pre, &key_hash_prefix(sb)])) };
                    if let (Some(d), Some(m)) = (d, prim_mat.as_ref()) { if verify_raw(m, &s, &d) { keys[i].revocation_verified = true; } }
                    continue;
                }
                let Some(i) = target else { continue };
                if i == usize::MAX { continue; }
                let digest = match s.sigtype {
                    0x10..=0x13 => {
                        let Some(u) = uid else { continue };
                        let mut h = Vec::with_capacity(5); h.push(0xB4); h.extend_from_slice(&(u.len() as u32).to_be_bytes());
                        digest_of(&s, &[&pre, &h, u])
                    }
                    0x1F => digest_of(&s, &[&pre]),
                    0x18 => { let Some((sb, _)) = sub else { continue }; digest_of(&s, &[&pre, &key_hash_prefix(sb)]) }
                    _ => continue,
                };
                let Some(d) = digest else { continue };
                let Some(m) = prim_mat.as_ref() else { continue };
                if !verify_raw(m, &s, &d) { continue; }
                let t = s.created.unwrap_or(0);
                if newest.get(&i).map_or(true, |&old| t >= old) {
                    newest.insert(i, t);
                    keys[i].self_signed = true;
                    keys[i].expires = s.key_expires.filter(|&x| x != 0).map(|x| keys[i].created as u64 + x as u64);
                }
            }
            _ => {}
        }
    }
    // subkeys inherit primary revocation/expiry
    let prims: Vec<([u8; 20], bool, Option<u64>, bool, bool)> = keys.iter().filter(|k| k.fingerprint == k.primary).map(|k| (k.fingerprint, k.revoked, k.expires, k.self_signed, k.revocation_verified)).collect();
    for k in keys.iter_mut().filter(|k| k.fingerprint != k.primary) {
        match prims.iter().find(|p| p.0 == k.primary) {
            Some(p) => { k.revoked |= p.1; k.revocation_verified |= p.4; if !p.3 { k.self_signed = false; } if let Some(pe) = p.2 { k.expires = Some(k.expires.map_or(pe, |e| e.min(pe))); } }
            None => k.self_signed = false,
        }
    }
    if keys.is_empty() { Err(PgpError::Unsupported) } else { Ok(keys) }
}

/// Usability of a key at `now`.
pub fn key_state(k: &Key, now: u64, withdrawn: &[[u8; 20]]) -> Result<(), PgpError> {
    if withdrawn.iter().any(|w| *w == k.fingerprint || *w == k.primary) { return Err(PgpError::KeyWithdrawn); }
    if k.revoked { return Err(PgpError::KeyRevoked); }
    if !k.self_signed { return Err(PgpError::NoValidSignature); }
    if k.expires.map_or(false, |e| now >= e) { return Err(PgpError::KeyExpired); }
    Ok(())
}

fn check(sig_bytes: &[u8], parts: &[&[u8]], want_type: u8, keys: &[Key], now: u64, withdrawn: &[[u8; 20]]) -> Result<(), PgpError> {
    let raw = dearmor(sig_bytes)?;
    // Report the most specific reason when a cryptographically valid signature is blocked by key state.
    let mut blocked: Option<PgpError> = None;
    for (tag, b) in packets(&raw)? {
        if tag != 2 { continue; }
        let Some(s) = parse_sig(b) else { continue };
        if s.sigtype != want_type { continue; }
        let Some(d) = digest_of(&s, parts) else { continue };
        for k in keys {
            if !verify_raw(&k.material, &s, &d) { continue; }
            let created = s.created.map(|c| c as u64);
            let sig_ok = match created {
                None => Err(PgpError::NoValidSignature),
                Some(c) if c < k.created as u64 || c > now + FUTURE_SLACK => Err(PgpError::NoValidSignature),
                Some(c) if s.sig_expires.map_or(false, |x| x != 0 && now >= c + x as u64) => Err(PgpError::SignatureExpired),
                Some(_) => Ok(()),
            };
            match sig_ok.and_then(|_| key_state(k, now, withdrawn)) {
                Ok(()) => return Ok(()),
                Err(e) => if blocked.is_none() { blocked = Some(e); },
            }
        }
    }
    Err(blocked.unwrap_or(PgpError::NoValidSignature))
}

/// Verify a detached binary signature (`Release.gpg`) over `data`.
pub fn verify_detached(data: &[u8], signature: &[u8], keys: &[Key], now: u64, withdrawn: &[[u8; 20]]) -> Result<(), PgpError> {
    check(signature, &[data], 0x00, keys, now, withdrawn)
}

/// Verify an `InRelease` cleartext-signed file. Returns only the signed text (dash-unescaped,
/// '\n' line endings); anything outside the signed block is discarded.
pub fn verify_inrelease(input: &[u8], keys: &[Key], now: u64, withdrawn: &[[u8; 20]]) -> Result<String, PgpError> {
    let t = core::str::from_utf8(input).map_err(|_| PgpError::NotCleartext)?;
    const BEGIN: &str = "-----BEGIN PGP SIGNED MESSAGE-----";
    if t.matches(BEGIN).count() != 1 { return Err(PgpError::NotCleartext); }
    let mut lines = t[t.find(BEGIN).unwrap()..].split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l));
    lines.next();
    let mut saw_hash = false;
    loop {
        let l = lines.next().ok_or(PgpError::NotCleartext)?;
        if l.is_empty() { break; }
        if let Some(h) = l.strip_prefix("Hash: ") {
            if !h.split(',').all(|a| matches!(a.trim(), "SHA256" | "SHA512")) { return Err(PgpError::Unsupported); }
            saw_hash = true;
        } else { return Err(PgpError::NotCleartext); }
    }
    let _ = saw_hash;
    let mut msg: Vec<&str> = Vec::new();
    let mut found_sig = false;
    for l in lines.by_ref() {
        if l == "-----BEGIN PGP SIGNATURE-----" { found_sig = true; break; }
        if l.starts_with('-') && !l.starts_with("- ") { return Err(PgpError::NotCleartext); }
        msg.push(l.strip_prefix("- ").unwrap_or(l));
    }
    if !found_sig { return Err(PgpError::NotCleartext); }
    let mut hdr_done = false;
    let mut b64 = Vec::new();
    for l in lines {
        if !hdr_done { if l.trim().is_empty() { hdr_done = true; } else if !l.contains(": ") { hdr_done = true; b64.push(l); } continue; }
        if l.starts_with("-----END PGP SIGNATURE-----") { break; }
        b64.push(l);
    }
    let sig = decode_b64_lines(b64.into_iter())?;
    let mut canon = Vec::new();
    for (i, l) in msg.iter().enumerate() {
        if i > 0 { canon.extend_from_slice(b"\r\n"); }
        canon.extend_from_slice(l.trim_end_matches([' ', '\t']).as_bytes());
    }
    check(&sig, &[&canon], 0x01, keys, now, withdrawn)?;
    let mut out = String::new();
    for l in &msg { out.push_str(l); out.push('\n'); }
    Ok(out)
}
