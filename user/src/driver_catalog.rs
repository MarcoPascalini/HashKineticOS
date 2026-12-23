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
#[derive(Clone, Debug)]
pub struct Catalog<'a> {
    pub format: u8,
    pub serial: u64,
    pub expires_unix: u64,
    pub entries: Vec<Entry<'a>>,
    pub revocations: Vec<[u8; 32]>,
}
fn valid_hw_key(hardware: &str) -> bool {
    let mut ids = hardware.split(':');
    let Some(bus) = ids.next() else { return false };
    if !matches!(bus, "pci" | "usb") {
        return false;
    }
    let hex4 = |s: &str| {
        s.len() == 4
            && s.bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    };
    if !(0..3).all(|_| ids.next().is_some_and(hex4)) {
        return false;
    }
    match (ids.next(), ids.next(), ids.next()) {
        (None, None, None) => true,
        (Some(sv), Some(sd), None) if bus == "pci" => hex4(sv) && hex4(sd),
        _ => false,
    }
}
pub fn parse_catalog<'a>(data: &'a [u8], key: &[u8; 32]) -> Result<Catalog<'a>> {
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
    let hdr = lines.next().ok_or("incompatible catalog")?;
    let (format, serial, expires_unix) = if hdr == "HKCAT1 x86_64" {
        (1u8, 0u64, 0u64)
    } else if let Some(rest) = hdr.strip_prefix("HKCAT2 x86_64 ") {
        let mut parts = rest.split(' ');
        let (Some(s), Some(e), None) = (parts.next(), parts.next(), parts.next()) else {
            return Err("incompatible catalog");
        };
        let serial = s.parse::<u64>().map_err(|_| "invalid catalog serial")?;
        let expires = e.parse::<u64>().map_err(|_| "invalid catalog expiry")?;
        if serial == 0 {
            return Err("invalid catalog serial");
        }
        (2u8, serial, expires)
    } else {
        return Err("incompatible catalog");
    };
    let mut entries = Vec::new();
    let mut revocations = Vec::new();
    for line in lines {
        if format >= 2 {
            if let Some(hash_hex) = line.strip_prefix("revoke ") {
                if hash_hex.bytes().any(|b| b.is_ascii_uppercase()) {
                    return Err("invalid revocation hash");
                }
                let hash = pkg::key(hash_hex)?;
                if revocations.len() >= 2048 {
                    return Err("too many revocations");
                }
                if !revocations.contains(&hash) {
                    revocations.push(hash);
                }
                continue;
            }
        }
        let mut f = line.split(' ');
        let (Some(hardware), Some(name), Some(file), Some(hash), Some("free"), None) =
            (f.next(), f.next(), f.next(), f.next(), f.next(), f.next())
        else {
            return Err("invalid catalog policy");
        };
        if !valid_hw_key(hardware) {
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
    entries.sort_unstable_by(|a, b| {
        a.hardware
            .cmp(b.hardware)
            .then_with(|| b.name.ends_with(".ko").cmp(&a.name.ends_with(".ko")))
    });
    if entries.windows(2).any(|p| {
        p[0].hardware == p[1].hardware
            && p[0].name.ends_with(".ko") == p[1].name.ends_with(".ko")
    }) {
        return Err("ambiguous device selection");
    }
    Ok(Catalog {
        format,
        serial,
        expires_unix,
        entries,
        revocations,
    })
}
pub fn parse<'a>(data: &'a [u8], key: &[u8; 32]) -> Result<Vec<Entry<'a>>> {
    Ok(parse_catalog(data, key)?.entries)
}
pub fn validate_freshness(
    cat: &Catalog<'_>,
    now_unix: Option<u64>,
    min_serial: u64,
    offline: bool,
) -> Result<()> {
    if cat.format >= 2 && cat.serial < min_serial {
        return Err("driver catalog rollback rejected");
    }
    if !offline && cat.expires_unix > 0 {
        let now = now_unix.ok_or("clock unavailable for catalog expiry check")?;
        if now >= cat.expires_unix {
            return Err("driver catalog expired");
        }
    }
    Ok(())
}
pub fn hardware_category(hardware: &str) -> &'static str {
    let mut ids = hardware.split(':');
    let Some(bus) = ids.next() else { return "Other" };
    let (_ven, _dev, cls) = (ids.next(), ids.next(), ids.next().unwrap_or(""));
    if cls.len() < 4 {
        return "Other";
    }
    let class = &cls[..2];
    let sub = &cls[2..4];
    match (bus, class, sub) {
        ("pci", "01", _) | ("usb", "08", _) => "Storage",
        ("pci", "02", _) | ("usb", "02", _) | ("usb", "e0", _) => "Network",
        ("pci", "03", _) => "Display/GPU",
        ("pci", "04", "01") | ("pci", "04", "03") | ("usb", "01", _) => "Audio",
        ("pci", "0c", "03") | ("usb", "03", _) | ("usb", "09", _) | ("usb", "00", _) => "USB/HID",
        ("pci", "0c", "05") | ("pci", "05", _) | ("pci", "06", _) | ("pci", "08", _) | ("pci", "0b", _) => "Chipset/SMBus",
        _ => "Other",
    }
}

fn lookup_exact<'a>(entries: &'a [Entry<'a>], key: &str, linux_only: bool) -> Option<&'a Entry<'a>> {
    let start = entries.partition_point(|e| e.hardware < key);
    let mut fallback = None;
    for e in &entries[start..] {
        if e.hardware != key {
            break;
        }
        if e.name.ends_with(".ko") {
            return Some(e);
        }
        if !linux_only && fallback.is_none() {
            fallback = Some(e);
        }
    }
    fallback
}

pub fn lookup<'a>(
    entries: &'a [Entry<'a>],
    base_key: &str,
    subsys_key: Option<&str>,
) -> Option<&'a Entry<'a>> {
    if let Some(sub) = subsys_key {
        if let Some(e) = lookup_exact(entries, sub, true) {
            return Some(e);
        }
    }
    if let Some(e) = lookup_exact(entries, base_key, true) {
        return Some(e);
    }
    if let Some(sub) = subsys_key {
        if let Some(e) = lookup_exact(entries, sub, false) {
            return Some(e);
        }
    }
    lookup_exact(entries, base_key, false)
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

    #[test]
    fn hkcat2_freshness_revocations_and_subsys_lookup() {
        let k = SigningKey::from_bytes(&[19; 32]);
        let pk = k.verifying_key().to_bytes();
        let h_base = "aa".repeat(32);
        let h_sub = "bb".repeat(32);
        let h_rev = "cc".repeat(32);
        let body = alloc::format!(
            "HKCAT2 x86_64 4 2000\n\
             revoke {h_rev}\n\
             pci:10ec:8168:0200 r8169.ko r8169.hkd {h_base} free\n\
             pci:10ec:8168:0200:1043:200f asusnic.ko asusnic.hkd {h_sub} free\n"
        );
        let mut blob = body.into_bytes();
        blob.extend_from_slice(&k.sign(&blob).to_bytes());
        let cat = parse_catalog(&blob, &pk).unwrap();
        assert_eq!(cat.format, 2);
        assert_eq!(cat.serial, 4);
        assert_eq!(cat.expires_unix, 2000);
        assert_eq!(cat.revocations.len(), 1);
        assert!(validate_freshness(&cat, Some(1500), 4, false).is_ok());
        assert!(validate_freshness(&cat, Some(1500), 5, false).is_err());
        assert!(validate_freshness(&cat, Some(2000), 4, false).is_err());
        assert!(validate_freshness(&cat, Some(2000), 4, true).is_ok());
        assert_eq!(
            lookup(&cat.entries, "pci:10ec:8168:0200", Some("pci:10ec:8168:0200:1043:200f"))
                .unwrap()
                .name,
            "asusnic.ko"
        );
        assert_eq!(
            lookup(&cat.entries, "pci:10ec:8168:0200", Some("pci:10ec:8168:0200:9999:9999"))
                .unwrap()
                .name,
            "r8169.ko"
        );
    }

    #[test]
    fn linux_first_and_multi_category() {
        let k = SigningKey::from_bytes(&[23; 32]);
        let pk = k.verifying_key().to_bytes();
        let h1 = "11".repeat(32);
        let h2 = "22".repeat(32);
        let h3 = "33".repeat(32);
        let body = alloc::format!(
            "HKCAT2 x86_64 1 0\n\
             pci:8086:2930:0c05 smbwin.sys smbwin.hkd {h1} free\n\
             pci:8086:2930:0c05 smblin.ko smblin.hkd {h2} free\n\
             pci:10de:1234:0300 nvwin.sys nvwin.hkd {h3} free\n"
        );
        let mut blob = body.into_bytes();
        blob.extend_from_slice(&k.sign(&blob).to_bytes());
        let cat = parse_catalog(&blob, &pk).unwrap();
        assert_eq!(lookup(&cat.entries, "pci:8086:2930:0c05", None).unwrap().name, "smblin.ko");
        assert_eq!(lookup(&cat.entries, "pci:10de:1234:0300", None).unwrap().name, "nvwin.sys");
        assert_eq!(hardware_category("pci:8086:2922:0106"), "Storage");
        assert_eq!(hardware_category("pci:10ec:8168:0200"), "Network");
        assert_eq!(hardware_category("pci:10de:1234:0300"), "Display/GPU");
        assert_eq!(hardware_category("pci:8086:2668:0403"), "Audio");
        assert_eq!(hardware_category("usb:046d:c077:0301"), "USB/HID");
        assert_eq!(hardware_category("pci:8086:2930:0c05"), "Chipset/SMBus");
    }
}
