// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Versioned crypto provider (v1) over vetted RustCrypto implementations:
//! SHA-256, HMAC-SHA-256, ChaCha20 DRBG with fast key erasure, AES-XTS
//! sector encryption (IEEE 1619) and Argon2id password hashing (RFC 9106).
use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit, generic_array::GenericArray};
use chacha20::cipher::{KeyIvInit, StreamCipher};
use hmac::Mac;
use sha2::Digest;

pub const PROVIDER_VERSION: u32 = 1;

/// Securely clear sensitive key or secret bytes in place using volatile writes + compiler fence.
pub fn zeroize_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        // SAFETY: `b` is a valid, aligned, uniquely borrowed byte in `buf`.
        unsafe { core::ptr::write_volatile(b, 0); }
    }
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
}

#[derive(Clone)]
pub struct Sha256Stream(sha2::Sha256);
impl Sha256Stream {
    pub fn new() -> Self { Self(sha2::Sha256::new()) }
    pub fn update(&mut self, data: &[u8]) { self.0.update(data); }
    pub fn finish(self) -> [u8;32] { self.0.finalize().into() }
}
pub fn sha256(d: &[u8]) -> [u8; 32] { sha2::Sha256::digest(d).into() }
pub fn hmac_sha256(key: &[u8], d: &[u8]) -> [u8; 32] {
    let mut m = <hmac::Hmac<sha2::Sha256> as Mac>::new_from_slice(key).expect("any key length"); m.update(d); m.finalize().into_bytes().into()
}
/// Constant-time comparison.
/// Ed25519 (RFC 8032) strict verification for signed updates.
pub fn ed25519_verify(public: &[u8; 32], msg: &[u8], sig: &[u8; 64]) -> bool {
    let Ok(k) = ed25519_dalek::VerifyingKey::from_bytes(public) else { return false; };
    k.verify_strict(msg, &ed25519_dalek::Signature::from_bytes(sig)).is_ok()
}
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool { a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0 }

/// ChaCha20 DRBG: every output request rekeys from the keystream and zeroizes key material on drop.
pub struct Drbg { key: [u8; 32], counter: u64 }
impl Drop for Drbg {
    fn drop(&mut self) {
        zeroize_bytes(&mut self.key);
        self.counter = 0;
    }
}
impl Drbg {
    pub fn new(seed: &[u8]) -> Drbg { Drbg { key: sha256(seed), counter: 0 } }
    pub fn reseed(&mut self, entropy: &[u8]) {
        let mut b = [0u8; 64];
        b[..32].copy_from_slice(&self.key);
        let mut h = sha256(entropy);
        b[32..].copy_from_slice(&h);
        self.key = sha256(&b);
        zeroize_bytes(&mut b);
        zeroize_bytes(&mut h);
    }
    pub fn fill(&mut self, out: &mut [u8]) {
        self.counter += 1;
        let mut nonce = [0u8; 12]; nonce[..8].copy_from_slice(&self.counter.to_le_bytes());
        let mut c = chacha20::ChaCha20::new(&self.key.into(), &nonce.into());
        let mut nk = [0u8; 32]; c.apply_keystream(&mut nk);
        out.fill(0); c.apply_keystream(out);
        self.key = nk;
        zeroize_bytes(&mut nk);
    }
}

/// Fail-closed entropy quality classification (G07-D).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntropyQuality { Uninitialized, DegradedTimingOnly, SeededHardware }

/// Minimum hardware entropy sample length (256 bits) required to seed or reseed.
pub const MIN_HW_ENTROPY_BYTES: usize = 32;

/// Reject obviously stuck or insufficient hardware entropy samples.
pub fn entropy_sample_healthy(sample: &[u8]) -> bool {
    if sample.len() < MIN_HW_ENTROPY_BYTES { return false; }
    let first = sample[0];
    sample.iter().any(|&b| b != first)
}

/// Fail-closed DRBG wrapper that refuses to emit cryptographic secrets when
/// uninitialized, in timing-only degraded mode, or past its reseed threshold.
pub struct FailClosedDrbg {
    drbg: Option<Drbg>,
    quality: EntropyQuality,
    bytes_since_reseed: usize,
    reseed_limit: usize,
}
impl FailClosedDrbg {
    pub fn new(reseed_limit: usize) -> Self {
        Self { drbg: None, quality: EntropyQuality::Uninitialized, bytes_since_reseed: 0, reseed_limit: reseed_limit.max(32) }
    }
    pub fn quality(&self) -> EntropyQuality { self.quality }
    pub fn seed_degraded(&mut self, timing: &[u8]) {
        if self.quality == EntropyQuality::SeededHardware { return; }
        self.drbg = Some(Drbg::new(timing));
        self.quality = EntropyQuality::DegradedTimingOnly;
    }
    pub fn seed_hardware(&mut self, hw_entropy: &[u8]) -> Result<(), &'static str> {
        if !entropy_sample_healthy(hw_entropy) { return Err("hardware entropy failed health check"); }
        match &mut self.drbg {
            Some(d) => d.reseed(hw_entropy),
            None => self.drbg = Some(Drbg::new(hw_entropy)),
        }
        self.quality = EntropyQuality::SeededHardware;
        self.bytes_since_reseed = 0;
        Ok(())
    }
    pub fn reseed_hardware(&mut self, hw_entropy: &[u8]) -> Result<(), &'static str> {
        self.seed_hardware(hw_entropy)
    }
    pub fn fill_secret(&mut self, out: &mut [u8]) -> Result<(), &'static str> {
        zeroize_bytes(out);
        if self.quality != EntropyQuality::SeededHardware {
            return Err(match self.quality {
                EntropyQuality::Uninitialized => "entropy uninitialized",
                EntropyQuality::DegradedTimingOnly => "entropy degraded",
                EntropyQuality::SeededHardware => unreachable!(),
            });
        }
        let next = self.bytes_since_reseed.checked_add(out.len()).ok_or("reseed required")?;
        if next > self.reseed_limit { return Err("reseed required"); }
        let d = self.drbg.as_mut().ok_or("entropy uninitialized")?;
        d.fill(out);
        self.bytes_since_reseed = next;
        Ok(())
    }
}

fn xts_mul_x(t: &mut [u8; 16]) {
    let mut carry = 0u8;
    for b in t.iter_mut() { let nc = *b >> 7; *b = (*b << 1) | carry; carry = nc; }
    if carry != 0 { t[0] ^= 0x87; }
}
/// AES-XTS over one data unit (sector). Keys: 32 bytes (AES-128) or 64 bytes (AES-256).
pub fn xts(key: &[u8], sector: u128, data: &mut [u8], encrypt: bool) -> bool {
    if data.len() % 16 != 0 || data.is_empty() { return false; }
    macro_rules! run { ($c:ty, $n:expr) => {{
        let (k1, k2) = (<$c>::new_from_slice(&key[..$n]).unwrap(), <$c>::new_from_slice(&key[$n..]).unwrap());
        let mut t = GenericArray::clone_from_slice(&sector.to_le_bytes()); k2.encrypt_block(&mut t);
        let mut tw: [u8; 16] = t.into();
        for blk in data.chunks_exact_mut(16) {
            for i in 0..16 { blk[i] ^= tw[i]; }
            let ga = GenericArray::from_mut_slice(blk);
            if encrypt { k1.encrypt_block(ga) } else { k1.decrypt_block(ga) }
            for i in 0..16 { blk[i] ^= tw[i]; }
            xts_mul_x(&mut tw);
        }
        true
    }}}
    match key.len() { 32 => run!(aes::Aes128, 16), 64 => run!(aes::Aes256, 32), _ => false }
}

/// Argon2id with explicit parameters (m in KiB). Returns 32 bytes.
pub fn argon2id(password: &[u8], salt: &[u8], m_kib: u32, t: u32, p: u32, secret: &[u8], ad: &[u8]) -> Option<[u8; 32]> {
    let mut b = argon2::ParamsBuilder::new(); b.m_cost(m_kib).t_cost(t).p_cost(p).output_len(32);
    if !ad.is_empty() { b.data(argon2::AssociatedData::new(ad).ok()?); }
    let params = b.build().ok()?;
    let a = if secret.is_empty() { argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params) }
        else { argon2::Argon2::new_with_secret(secret, argon2::Algorithm::Argon2id, argon2::Version::V0x13, params).ok()? };
    let mut out = [0u8; 32]; a.hash_password_into(password, salt, &mut out).ok()?; Some(out)
}
/// Default password KDF parameters used by the OS (v1): 16 MiB, 2 passes, 1 lane.
pub fn password_kdf(password: &[u8], salt: &[u8; 16]) -> Option<[u8; 32]> { argon2id(password, salt, 16 * 1024, 2, 1, &[], &[]) }

fn hx(s: &str) -> alloc::vec::Vec<u8> { (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect() }

/// Known-answer self tests. Returns the name of the first failing test.
pub fn self_test() -> Result<(), &'static str> {
    let mut stream = Sha256Stream::new();
    stream.update(b"a");
    stream.update(b"bc");
    if stream.finish() != sha256(b"abc") { return Err("SHA-256 stream"); }
    // RFC 8032 section 7.1 TEST 1 (empty message).
    { let pk = hex32("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
      let mut sig = [0u8; 64]; sig[..32].copy_from_slice(&hex32("e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155")); sig[32..].copy_from_slice(&hex32("5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"));
      if !ed25519_verify(&pk, b"", &sig) { return Err("ed25519 KAT"); }
      sig[0] ^= 1; if ed25519_verify(&pk, b"", &sig) { return Err("ed25519 forgery accepted"); } }
    if sha256(b"abc")[..] != hx("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")[..] { return Err("SHA-256"); }
    if hmac_sha256(b"Jefe", b"what do ya want for nothing?")[..] != hx("5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843")[..] { return Err("HMAC-SHA-256"); }
    let mut ks = [0u8; 64]; chacha20::ChaCha20::new(&[0u8; 32].into(), &[0u8; 12].into()).apply_keystream(&mut ks);
    if ks[..32] != hx("76b8e0ada0f13d90405d6ae55386bd28bdd219b8a08ded1aa836efcc8b770dc7")[..] { return Err("ChaCha20"); }
    // IEEE 1619-2007 XTS-AES-128 vector 1 (all-zero keys, sector 0, 32 zero bytes).
    let mut d = [0u8; 32];
    if !xts(&[0u8; 32], 0, &mut d, true) || d[..] != hx("917cf69ebd68b2ec9b9fe9a3eadda692cd43d2f59598ed858c02c2652fbf922e")[..] { return Err("AES-XTS encrypt"); }
    if !xts(&[0u8; 32], 0, &mut d, false) || d != [0u8; 32] { return Err("AES-XTS decrypt"); }
    // RFC 9106 section 5.3 Argon2id test vector.
    let tag = argon2id(&[1u8; 32], &[2u8; 16], 32, 3, 4, &[3u8; 8], &[4u8; 12]).ok_or("Argon2id params")?;
    if tag[..] != hx("0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659")[..] { return Err("Argon2id"); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn known_answers() { assert_eq!(self_test(), Ok(())); }
    #[test] fn drbg_never_repeats_and_reseed_changes_stream() {
        let mut a = Drbg::new(b"seed"); let mut b = Drbg::new(b"seed");
        let (mut x, mut y) = ([0u8; 32], [0u8; 32]); a.fill(&mut x); b.fill(&mut y); assert_eq!(x, y);
        a.fill(&mut x); assert_ne!(x, y); b.reseed(b"more"); b.fill(&mut y); assert_ne!(x, y);
    }
    #[test] fn xts_rejects_bad_lengths() { let mut d = [0u8; 15]; assert!(!xts(&[0; 64], 1, &mut d, true)); assert!(!xts(&[0; 10], 1, &mut [0u8; 16], true)); }
    #[test] fn xts_256_roundtrip_and_sector_binding() {
        let k: alloc::vec::Vec<u8> = (0..64).collect(); let mut a = [7u8; 512]; let mut b = [7u8; 512];
        xts(&k, 5, &mut a, true); xts(&k, 6, &mut b, true); assert_ne!(a, b);
        xts(&k, 5, &mut a, false); assert_eq!(a, [7u8; 512]);
    }
    #[test] fn ct_eq_works() { assert!(ct_eq(b"abc", b"abc")); assert!(!ct_eq(b"abc", b"abd")); assert!(!ct_eq(b"ab", b"abc")); }
    #[test] fn zeroize_bytes_clears_secret_material() {
        let mut secret = [0xA5u8; 32];
        zeroize_bytes(&mut secret);
        assert_eq!(secret, [0u8; 32]);
    }
    #[test] fn fail_closed_drbg_enforces_hardware_seed_and_reseed_limits() {
        let mut rng = FailClosedDrbg::new(64);
        let mut out = [0xFFu8; 32];
        // Uninitialized must fail closed and clear output buffer.
        assert_eq!(rng.fill_secret(&mut out), Err("entropy uninitialized"));
        assert_eq!(out, [0u8; 32]);
        // Degraded timing-only mode must still fail closed for secrets.
        rng.seed_degraded(b"tsc-jitter-only");
        assert_eq!(rng.quality(), EntropyQuality::DegradedTimingOnly);
        out.fill(0xCC);
        assert_eq!(rng.fill_secret(&mut out), Err("entropy degraded"));
        assert_eq!(out, [0u8; 32]);
        // Stuck or short hardware entropy samples are rejected.
        assert!(rng.seed_hardware(&[0u8; 32]).is_err());
        assert!(rng.seed_hardware(&[0xFFu8; 32]).is_err());
        assert!(rng.seed_hardware(b"too-short").is_err());
        assert_eq!(rng.quality(), EntropyQuality::DegradedTimingOnly);
        // Healthy hardware entropy enables secret generation up to reseed_limit.
        let mut hw = [0u8; 32];
        for (i, b) in hw.iter_mut().enumerate() { *b = i as u8; }
        assert_eq!(rng.seed_hardware(&hw), Ok(()));
        assert_eq!(rng.quality(), EntropyQuality::SeededHardware);
        let mut a = [0u8; 32]; let mut b = [0u8; 32];
        assert_eq!(rng.fill_secret(&mut a), Ok(()));
        assert_eq!(rng.fill_secret(&mut b), Ok(()));
        assert_ne!(a, b);
        // Exceeding reseed_limit fails closed until a healthy reseed succeeds.
        let mut c = [0xAAu8; 32];
        assert_eq!(rng.fill_secret(&mut c), Err("reseed required"));
        assert_eq!(c, [0u8; 32]);
        assert!(rng.reseed_hardware(&[0u8; 32]).is_err());
        assert_eq!(rng.fill_secret(&mut c), Err("reseed required"));
        hw[0] ^= 0x55;
        assert_eq!(rng.reseed_hardware(&hw), Ok(()));
        assert_eq!(rng.fill_secret(&mut c), Ok(()));
    }
    #[test] fn ed25519_rejects_bad_key_and_tampered_message() {
        let pk = hex32("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
        let mut sig = [0u8; 64];
        sig[..32].copy_from_slice(&hex32("e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155"));
        sig[32..].copy_from_slice(&hex32("5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"));
        assert!(!ed25519_verify(&pk, b"tampered", &sig));
        let mut bad_pk = pk; bad_pk[0] ^= 1;
        assert!(!ed25519_verify(&bad_pk, b"", &sig));
    }
}

fn hex32(s: &str) -> [u8; 32] { let mut o = [0u8; 32]; for i in 0..32 { o[i] = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap_or(0); } o }
