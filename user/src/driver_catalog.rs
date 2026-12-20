//! Signed distribution catalog. One authorized, freely redistributable package per hardware key.
use crate::driver_pkg::{self as pkg, Result};
use alloc::vec::Vec;
use ed25519_dalek::{Signature, VerifyingKey};
pub const MAX_INDEX: usize = 512 * 1024;
#[derive(Clone, Debug)]
pub struct Entry<'a> {
    pub hardware: &'a str,
    pub name: &'a str,
    pub file: &'a str,
    pub hash: [u8; 32],
}
pub fn parse<'a>(data: &'a [u8], key: &[u8; 32]) -> Result<Vec<Entry<'a>>> {
    if !(64..=MAX_INDEX).contains(&data.len()) {
        return Err("invalid driver catalog size");
    }
    let (body, sig) = data.split_at(data.len() - 64);
    VerifyingKey::from_bytes(key)
        .map_err(|_| "invalid catalog key")?
        .verify_strict(body, &Signature::from_bytes(sig.try_into().unwrap()))
        .map_err(|_| "catalog signature rejected")?;
    let mut lines = core::str::from_utf8(body)
        .map_err(|_| "invalid catalog encoding")?
        .lines();
    if lines.next() != Some("HKCAT1 x86_64") {
        return Err("incompatible catalog");
    }
    let mut entries = Vec::new();
    for line in lines {
        let mut f = line.split(' ');
        let (Some(hardware), Some(name), Some(file), Some(hash), Some("free"), None) =
            (f.next(), f.next(), f.next(), f.next(), f.next(), f.next())
        else {
            return Err("invalid catalog policy");
        };
        let mut ids = hardware.split(':');
        if !matches!(ids.next(), Some("pci" | "usb"))
            || !(0..3).all(|_| {
                ids.next().is_some_and(|s| {
                    s.len() == 4
                        && s.bytes()
                            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
                })
            })
            || ids.next().is_some()
        {
            return Err("bad hardware ID");
        }
        let stem = file.strip_suffix(".hkd").ok_or("bad archive filename")?;
        if !pkg::valid(name)
            || stem.is_empty()
            || stem.len() > 60
            || !stem
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_'))
        {
            return Err("unsafe driver name");
        }
        entries.push(Entry {
            hardware,
            name,
            file,
            hash: pkg::key(hash)?,
        });
    }
    entries.sort_unstable_by_key(|e| e.hardware);
    if entries.windows(2).any(|p| p[0].hardware == p[1].hardware) {
        return Err("ambiguous device selection");
    }
    Ok(entries)
}
#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    fn check(rows: &str, tamper: bool) -> bool {
        let k = SigningKey::from_bytes(&[17; 32]);
        let mut b = alloc::format!("HKCAT1 x86_64\n{rows}").into_bytes();
        b.extend_from_slice(&k.sign(&b).to_bytes());
        if tamper {
            b[15] ^= 1
        }
        parse(&b, &k.verifying_key().to_bytes()).is_ok()
    }
    #[test]
    fn signed_and_unambiguous() {
        let row = alloc::format!(
            "pci:8086:2930:0c05 smb.ko smb.hkd {} free\n",
            "ac".repeat(32)
        );
        assert!(check(&row, false));
        assert!(!check(&row, true));
        assert!(check(&row.replace("smb.ko", "smb.sys"), false));
        assert!(!check(&row.repeat(2), false));
        assert!(!check(&row.replace("free", "paid"), false));
        assert!(!check(&row.replace("smb.hkd", "../smb.hkd"), false));
        assert!(!check(&row.replace("8086", "*"), false));
    }
}
