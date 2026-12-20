//! Signed HKOS driver archives. Staging never grants executable privileges.
use alloc::vec::Vec;
use ed25519_dalek::{Signature, VerifyingKey};
pub const LIMIT: usize = 16 << 20;
pub type Result<T> = core::result::Result<T, &'static str>;
pub fn valid(name: &str) -> bool {
    let Some(stem) = name
        .strip_suffix(".sys")
        .or_else(|| name.strip_suffix(".ko"))
    else {
        return false;
    };
    !stem.is_empty()
        && stem.len() <= 48
        && stem
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_'))
}
pub fn key(text: &str) -> Result<[u8; 32]> {
    if text.len() != 64 || !text.is_ascii() {
        return Err("invalid driver trust anchor");
    }
    let mut k = [0; 32];
    for (i, b) in k.iter_mut().enumerate() {
        *b = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).map_err(|_| "invalid key")?;
    }
    Ok(k)
}
pub struct Package<'a> {
    pub name: &'a str,
    pub version: u64,
    pub image: &'a [u8],
}
fn word(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn dword(b: &[u8], i: usize) -> usize {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize
}
fn image_ok(name: &str, b: &[u8]) -> bool {
    if b.len() < 64 {
        return false;
    }
    if name.ends_with(".sys") {
        if !b.starts_with(b"MZ") {
            return false;
        }
        let Some(p) = b.get(dword(b, 60)..) else {
            return false;
        };
        if p.len() < 136
            || !p.starts_with(b"PE\0\0")
            || word(p, 4) != 0x8664
            || word(p, 24) != 0x20b
            || word(p, 92) != 1
            || dword(p, 40) == 0
        {
            return false;
        }
        let off = 24 + word(p, 20) as usize;
        let n = word(p, 6) as usize;
        if off < 136 || n == 0 || off + n * 40 > p.len() {
            return false;
        }
        return p[off..off + n * 40]
            .chunks_exact(40)
            .all(|s| dword(s, 20) + dword(s, 16) <= b.len());
    }
    if !b.starts_with(b"\x7fELF\x02\x01\x01")
        || word(b, 16) != 1
        || word(b, 18) != 62
        || word(b, 58) != 64
    {
        return false;
    }
    let off = u64::from_le_bytes(b[40..48].try_into().unwrap()) as usize;
    let n = word(b, 60) as usize;
    if off < 64 || off > b.len() || n < 2 || n * 64 > b.len() - off {
        return false;
    }
    let sections = &b[off..off + n * 64];
    let idx = word(b, 62) as usize;
    if idx >= n {
        return false;
    }
    let section = |s: &[u8]| {
        let pos = u64::from_le_bytes(s[24..32].try_into().unwrap()) as usize;
        let len = u64::from_le_bytes(s[32..40].try_into().unwrap()) as usize;
        b.get(pos..)?.get(..len)
    };
    let Some(names) = section(&sections[idx * 64..]) else {
        return false;
    };
    let mut meta = false;
    for s in sections.chunks_exact(64) {
        if dword(s, 4) != 8 && section(s).is_none() {
            return false;
        }
        if names
            .get(dword(s, 0)..)
            .is_some_and(|v| v.starts_with(b".modinfo\0"))
            && dword(s, 4) == 1
        {
            meta = true
        }
    }
    meta
}
pub fn verify<'a>(b: &'a [u8], trusted: &[u8; 32]) -> Result<Package<'a>> {
    if !(64..=LIMIT).contains(&b.len()) {
        return Err("bad driver archive size");
    }
    let (data, sig) = b.split_at(b.len() - 64);
    VerifyingKey::from_bytes(trusted)
        .map_err(|_| "invalid public key")?
        .verify_strict(data, &Signature::from_bytes(sig.try_into().unwrap()))
        .map_err(|_| "driver signature rejected")?;
    let i = data
        .iter()
        .take(96)
        .position(|c| *c == 10)
        .ok_or("missing driver header")?;
    let hdr = core::str::from_utf8(&data[..i]).map_err(|_| "invalid header")?;
    let (name, v) = hdr
        .strip_prefix("HKDRV1 ")
        .and_then(|h| h.split_once(' '))
        .ok_or("bad driver header")?;
    let version = v.parse::<u64>().map_err(|_| "bad version")?;
    let image = &data[i + 1..];
    if version == 0 || !valid(name) || !image_ok(name, image) {
        return Err("unsupported driver image or metadata");
    }
    Ok(Package {
        name,
        version,
        image,
    })
}
// One atomic record includes the signed high-water version and one signed fallback.
// Rolling back changes selection, never the replay floor.
pub struct Store<'a> {
    pub newest: &'a [u8],
    pub previous: &'a [u8],
    pub rolled: bool,
}
impl<'a> Store<'a> {
    pub fn parse(b: &'a [u8], name: &str, k: &[u8; 32]) -> Result<Self> {
        if b.len() < 9 || &b[..4] != b"HDS1" || b[4] > 1 {
            return Err("bad store");
        }
        let n = dword(b, 5);
        if n > b.len() - 9 {
            return Err("truncated store");
        }
        let (newest, previous) = b[9..].split_at(n);
        let current = verify(newest, k)?;
        if current.name != name {
            return Err("wrong driver");
        }
        if !previous.is_empty() {
            let prev = verify(previous, k)?;
            if prev.name != name || prev.version >= current.version {
                return Err("wrong fallback");
            }
        } else if b[4] == 1 {
            return Err("missing fallback");
        }
        Ok(Self {
            newest,
            previous,
            rolled: b[4] == 1,
        })
    }
    pub fn selected(&self) -> &'a [u8] {
        if self.rolled {
            self.previous
        } else {
            self.newest
        }
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(9 + self.newest.len() + self.previous.len());
        b.extend_from_slice(b"HDS1");
        b.push(self.rolled as u8);
        b.extend_from_slice(&(self.newest.len() as u32).to_le_bytes());
        b.extend_from_slice(self.newest);
        b.extend_from_slice(self.previous);
        b
    }
    pub fn update(old: Option<&Self>, next: &'a [u8], k: &[u8; 32]) -> Result<Self> {
        let pkg = verify(next, k)?;
        if let Some(last) = old {
            let prior = verify(last.newest, k)?;
            if prior.name != pkg.name || prior.version >= pkg.version {
                return Err("driver downgrade or replay");
            }
        }
        Ok(Self {
            newest: next,
            previous: old.map_or(&[][..], |s| s.selected()),
            rolled: false,
        })
    }
    pub fn rollback(&mut self) -> Result<()> {
        if self.rolled || self.previous.is_empty() {
            return Err("no earlier driver available");
        }
        self.rolled = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    fn pair() -> (SigningKey, [u8; 32]) {
        let key = SigningKey::from_bytes(&[11; 32]);
        let pk = key.verifying_key().to_bytes();
        (key, pk)
    }
    fn package(v: u64) -> Vec<u8> {
        let mut b = alloc::format!("HKDRV1 sample.sys {v}\n").into_bytes();
        let mut img = [0u8; 320];
        img[..2].copy_from_slice(b"MZ");
        img[60] = 64;
        let p = &mut img[64..];
        p[..4].copy_from_slice(b"PE\0\0");
        p[4..6].copy_from_slice(&0x8664u16.to_le_bytes());
        p[6] = 1;
        p[20] = 112;
        p[24..26].copy_from_slice(&0x20bu16.to_le_bytes());
        p[40] = 1;
        p[92] = 1;
        b.extend_from_slice(&img);
        b.extend_from_slice(&pair().0.sign(&b).to_bytes());
        b
    }
    #[test]
    fn archive_integrity() {
        let (_, k) = pair();
        let mut b = package(1);
        assert!(verify(&b, &k).is_ok());
        assert!(verify(&b, &[0; 32]).is_err());
        b[20] ^= 1;
        assert!(verify(&b, &k).is_err());
        for bad in [
            "../bad.sys",
            "bad.sys/",
            "x.ko.sys",
            "c:\\bad.sys",
            "X.ko",
            "x.exe",
            "a b.ko",
        ] {
            assert!(!valid(bad));
        }
    }
    #[test]
    fn durable_selection() {
        let (_, k) = pair();
        let a = package(1);
        let b = package(2);
        let c = package(3);
        let first = Store::update(None, &a, &k).unwrap();
        let mut second = Store::update(Some(&first), &b, &k).unwrap();
        second.rollback().unwrap();
        let bytes = second.encode();
        let old = Store::parse(&bytes, "sample.sys", &k).unwrap();
        assert_eq!(old.selected(), &a);
        assert!(Store::update(Some(&old), &b, &k).is_err());
        assert_eq!(Store::update(Some(&old), &c, &k).unwrap().previous, &a);
        assert!(Store::parse(&bytes, "another.sys", &k).is_err());
        assert!(Store::parse(&bytes[..bytes.len() - 1], "sample.sys", &k).is_err());
    }
    #[test]
    fn malformed_images() {
        for n in 0..256 {
            let mut b = alloc::vec![0xff;n];
            if n > 2 {
                b[..2].copy_from_slice(b"MZ");
            }
            assert!(!image_ok("x.sys", &b));
            assert!(!image_ok("x.ko", &b));
        }
    }
}
