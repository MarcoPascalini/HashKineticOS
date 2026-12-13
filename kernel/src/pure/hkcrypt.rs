// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! HKFS2 volume and file encryption primitives (ST-FS-03).
//! Uses RustCrypto software-mode primitives via `crate::crypto` (`no_std` + `alloc`, zero `unsafe`):
//! - HKDF-SHA256 key derivation and Argon2id passphrase key wrapping;
//! - 4 KiB sector AEAD (ChaCha20 + HMAC-SHA256 or AES-256-CTR + HMAC-SHA256, encrypt-then-MAC);
//! - Deterministic per-sector nonce derivation from volume salt + LBA.
use alloc::vec::Vec;
use aes::cipher::{BlockEncrypt, KeyInit};
use chacha20::cipher::{KeyIvInit, StreamCipher};

pub const SECTOR_SIZE: usize = 4096;
pub const KEY_SIZE: usize = 32;
pub const SALT_SIZE: usize = 16;
pub const NONCE_SIZE: usize = 12;
pub const TAG_SIZE: usize = 32;

pub const DEFAULT_ARGON2_M_KIB: u32 = 16 * 1024;
pub const DEFAULT_ARGON2_T: u32 = 2;
pub const DEFAULT_ARGON2_P: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CipherMode {
    ChaCha20Hmac = 1,
    Aes256CtrHmac = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CryptError {
    InvalidLength,
    KdfFailed,
    AuthFailed,
}

/// HKDF-SHA256 Extract (RFC 5869).
pub fn hkdf_extract(salt: &[u8], ikm: &[u8]) -> [u8; 32] {
    let zero = [0u8; 32];
    let key = if salt.is_empty() { &zero[..] } else { salt };
    crate::crypto::hmac_sha256(key, ikm)
}

/// HKDF-SHA256 Expand (RFC 5869), producing up to 255 * 32 bytes.
pub fn hkdf_expand(prk: &[u8; 32], info: &[u8], out: &mut [u8]) -> Result<(), CryptError> {
    if out.is_empty() || out.len() > 255 * 32 { return Err(CryptError::InvalidLength); }
    let mut prev = [0u8; 32];
    let mut has_prev = false;
    let mut pos = 0usize;
    let mut ctr = 1u8;
    while pos < out.len() {
        let mut msg = Vec::with_capacity((if has_prev { 32 } else { 0 }) + info.len() + 1);
        if has_prev { msg.extend_from_slice(&prev); }
        msg.extend_from_slice(info);
        msg.push(ctr);
        prev = crate::crypto::hmac_sha256(prk, &msg);
        has_prev = true;
        let take = (out.len() - pos).min(32);
        out[pos..pos + take].copy_from_slice(&prev[..take]);
        pos += take;
        ctr = ctr.wrapping_add(1);
    }
    Ok(())
}

fn xor_stream(mode: CipherMode, key: &[u8; KEY_SIZE], nonce: &[u8; NONCE_SIZE], data: &mut [u8]) {
    match mode {
        CipherMode::ChaCha20Hmac => {
            let mut cipher = chacha20::ChaCha20::new(key.into(), nonce.into());
            cipher.apply_keystream(data);
        }
        CipherMode::Aes256CtrHmac => {
            let cipher = aes::Aes256::new(key.into());
            let mut ctr = 0u32;
            for chunk in data.chunks_mut(16) {
                let mut block = [0u8; 16];
                block[..12].copy_from_slice(nonce);
                block[12..16].copy_from_slice(&ctr.to_be_bytes());
                let mut b = aes::Block::from(block);
                cipher.encrypt_block(&mut b);
                for (d, k) in chunk.iter_mut().zip(b.iter()) { *d ^= *k; }
                ctr = ctr.wrapping_add(1);
            }
        }
    }
}

/// Passphrase-protected master key slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeySlot {
    pub salt: [u8; SALT_SIZE],
    pub m_kib: u32,
    pub t_cost: u32,
    pub p_cost: u32,
    pub wrapped_key: [u8; KEY_SIZE],
    pub tag: [u8; TAG_SIZE],
}

fn slot_subkeys(passphrase: &[u8], salt: &[u8; SALT_SIZE], m_kib: u32, t_cost: u32, p_cost: u32) -> Result<([u8; 32], [u8; 32], [u8; 12]), CryptError> {
    let kek = crate::crypto::argon2id(passphrase, salt, m_kib, t_cost, p_cost, &[], b"hkcrypt-wrap-v1")
        .ok_or(CryptError::KdfFailed)?;
    let prk = hkdf_extract(salt, &kek);
    let mut okm = [0u8; 76];
    hkdf_expand(&prk, b"hkcrypt-keyslot-v1", &mut okm)?;
    let mut enc = [0u8; 32];
    let mut mac = [0u8; 32];
    let mut nonce = [0u8; 12];
    enc.copy_from_slice(&okm[0..32]);
    mac.copy_from_slice(&okm[32..64]);
    nonce.copy_from_slice(&okm[64..76]);
    Ok((enc, mac, nonce))
}

fn slot_tag(mac_key: &[u8; 32], salt: &[u8; SALT_SIZE], m_kib: u32, t_cost: u32, p_cost: u32, ct: &[u8; KEY_SIZE]) -> [u8; TAG_SIZE] {
    let mut msg = Vec::with_capacity(16 + SALT_SIZE + 12 + KEY_SIZE);
    msg.extend_from_slice(b"hkcrypt-slot-v1!");
    msg.extend_from_slice(salt);
    msg.extend_from_slice(&m_kib.to_le_bytes());
    msg.extend_from_slice(&t_cost.to_le_bytes());
    msg.extend_from_slice(&p_cost.to_le_bytes());
    msg.extend_from_slice(ct);
    crate::crypto::hmac_sha256(mac_key, &msg)
}

/// Wrap a 32-byte volume master key with an Argon2id-derived KEK.
pub fn wrap_master_key(
    passphrase: &[u8],
    salt: [u8; SALT_SIZE],
    master_key: &[u8; KEY_SIZE],
    m_kib: u32,
    t_cost: u32,
    p_cost: u32,
) -> Result<KeySlot, CryptError> {
    let (enc, mac, nonce) = slot_subkeys(passphrase, &salt, m_kib, t_cost, p_cost)?;
    let mut wrapped_key = *master_key;
    xor_stream(CipherMode::ChaCha20Hmac, &enc, &nonce, &mut wrapped_key);
    let tag = slot_tag(&mac, &salt, m_kib, t_cost, p_cost, &wrapped_key);
    Ok(KeySlot { salt, m_kib, t_cost, p_cost, wrapped_key, tag })
}

/// Unwrap a 32-byte volume master key, verifying the slot tag in constant time.
pub fn unwrap_master_key(passphrase: &[u8], slot: &KeySlot) -> Result<[u8; KEY_SIZE], CryptError> {
    let (enc, mac, nonce) = slot_subkeys(passphrase, &slot.salt, slot.m_kib, slot.t_cost, slot.p_cost)?;
    let expected = slot_tag(&mac, &slot.salt, slot.m_kib, slot.t_cost, slot.p_cost, &slot.wrapped_key);
    if !crate::crypto::ct_eq(&expected, &slot.tag) { return Err(CryptError::AuthFailed); }
    let mut master = slot.wrapped_key;
    xor_stream(CipherMode::ChaCha20Hmac, &enc, &nonce, &mut master);
    Ok(master)
}

/// Rotate a `KeySlot` by verifying `old_passphrase` and re-wrapping either
/// `new_master_key` (if provided) or the existing master key under `new_passphrase`.
pub fn rotate_master_key(
    old_passphrase: &[u8],
    current_slot: &KeySlot,
    new_passphrase: &[u8],
    new_salt: [u8; SALT_SIZE],
    new_master_key: Option<&[u8; KEY_SIZE]>,
    m_kib: u32,
    t_cost: u32,
    p_cost: u32,
) -> Result<KeySlot, CryptError> {
    let old_master = unwrap_master_key(old_passphrase, current_slot)?;
    let target = new_master_key.unwrap_or(&old_master);
    wrap_master_key(new_passphrase, new_salt, target, m_kib, t_cost, p_cost)
}

/// Recovery escrow record wrapping a volume master key under a 32-byte recovery key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryEscrow {
    pub salt: [u8; SALT_SIZE],
    pub wrapped_key: [u8; KEY_SIZE],
    pub tag: [u8; TAG_SIZE],
    pub key_fingerprint: [u8; 32],
}

fn escrow_subkeys(recovery_key: &[u8; KEY_SIZE], salt: &[u8; SALT_SIZE]) -> Result<([u8; 32], [u8; 32], [u8; 12]), CryptError> {
    let prk = hkdf_extract(salt, recovery_key);
    let mut okm = [0u8; 76];
    hkdf_expand(&prk, b"hkcrypt-escrow-v1", &mut okm)?;
    let mut enc = [0u8; 32];
    let mut mac = [0u8; 32];
    let mut nonce = [0u8; 12];
    enc.copy_from_slice(&okm[0..32]);
    mac.copy_from_slice(&okm[32..64]);
    nonce.copy_from_slice(&okm[64..76]);
    Ok((enc, mac, nonce))
}

fn escrow_tag(mac_key: &[u8; 32], salt: &[u8; SALT_SIZE], ct: &[u8; KEY_SIZE], fp: &[u8; 32]) -> [u8; TAG_SIZE] {
    let mut msg = Vec::with_capacity(16 + SALT_SIZE + KEY_SIZE + 32);
    msg.extend_from_slice(b"hkcrypt-escr-v1!");
    msg.extend_from_slice(salt);
    msg.extend_from_slice(ct);
    msg.extend_from_slice(fp);
    crate::crypto::hmac_sha256(mac_key, &msg)
}

/// Create an authenticated recovery escrow record for `master_key`.
pub fn create_recovery_escrow(
    recovery_key: &[u8; KEY_SIZE],
    salt: [u8; SALT_SIZE],
    master_key: &[u8; KEY_SIZE],
) -> Result<RecoveryEscrow, CryptError> {
    let (enc, mac, nonce) = escrow_subkeys(recovery_key, &salt)?;
    let mut wrapped_key = *master_key;
    xor_stream(CipherMode::ChaCha20Hmac, &enc, &nonce, &mut wrapped_key);
    let key_fingerprint = crate::crypto::sha256(master_key);
    let tag = escrow_tag(&mac, &salt, &wrapped_key, &key_fingerprint);
    Ok(RecoveryEscrow { salt, wrapped_key, tag, key_fingerprint })
}

/// Verify a recovery escrow record and unwrap the volume master key.
pub fn verify_recovery_escrow(
    recovery_key: &[u8; KEY_SIZE],
    escrow: &RecoveryEscrow,
) -> Result<[u8; KEY_SIZE], CryptError> {
    let (enc, mac, nonce) = escrow_subkeys(recovery_key, &escrow.salt)?;
    let expected = escrow_tag(&mac, &escrow.salt, &escrow.wrapped_key, &escrow.key_fingerprint);
    if !crate::crypto::ct_eq(&expected, &escrow.tag) {
        return Err(CryptError::AuthFailed);
    }
    let mut master = escrow.wrapped_key;
    xor_stream(CipherMode::ChaCha20Hmac, &enc, &nonce, &mut master);
    let fp = crate::crypto::sha256(&master);
    if !crate::crypto::ct_eq(&fp, &escrow.key_fingerprint) {
        return Err(CryptError::AuthFailed);
    }
    Ok(master)
}

/// Recognized foreign disk/file encryption header formats.
/// Detection only identifies the format; unlocking always requires legitimate credentials.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForeignCryptKind {
    BitLocker,
    Luks1,
    Luks2,
    FileVault,
    NtfsEfs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForeignCryptHeader {
    pub kind: ForeignCryptKind,
    pub requires_credentials: bool,
}

/// Detect a foreign encryption header from leading volume/stream bytes.
/// Always marks `requires_credentials: true` and never bypasses authentication.
pub fn detect_foreign_crypt_header(header: &[u8]) -> Option<ForeignCryptHeader> {
    let kind = if header.len() >= 11 && &header[3..11] == b"-FVE-FS-" {
        ForeignCryptKind::BitLocker
    } else if header.len() >= 8 && &header[0..6] == b"LUKS\xba\xbe" {
        match u16::from_be_bytes([header[6], header[7]]) {
            1 => ForeignCryptKind::Luks1,
            2 => ForeignCryptKind::Luks2,
            _ => return None,
        }
    } else if (header.len() >= 8 && &header[0..8] == b"encrcdsa")
        || (header.len() >= 90 && &header[88..90] == b"CS")
    {
        ForeignCryptKind::FileVault
    } else if header.len() >= 4 && &header[0..4] == b"$EFS" {
        ForeignCryptKind::NtfsEfs
    } else {
        return None;
    };
    Some(ForeignCryptHeader { kind, requires_credentials: true })
}

/// Gate foreign volume access on non-empty legitimate credentials.
pub fn require_foreign_credentials(header: &ForeignCryptHeader, credentials: &[u8]) -> Result<(), CryptError> {
    if !header.requires_credentials || credentials.is_empty() {
        return Err(CryptError::AuthFailed);
    }
    Ok(())
}

/// Per-volume authenticated sector/extent cipher.
#[derive(Clone, Debug)]
pub struct VolumeCipher {
    mode: CipherMode,
    volume_salt: [u8; SALT_SIZE],
    enc_key: [u8; KEY_SIZE],
    mac_key: [u8; KEY_SIZE],
}

impl VolumeCipher {
    pub fn new(master_key: &[u8; KEY_SIZE], volume_salt: [u8; SALT_SIZE], mode: CipherMode) -> Result<Self, CryptError> {
        let prk = hkdf_extract(&volume_salt, master_key);
        let mut okm = [0u8; 64];
        hkdf_expand(&prk, b"hkcrypt-vol-v1", &mut okm)?;
        let mut enc_key = [0u8; 32];
        let mut mac_key = [0u8; 32];
        enc_key.copy_from_slice(&okm[0..32]);
        mac_key.copy_from_slice(&okm[32..64]);
        Ok(Self { mode, volume_salt, enc_key, mac_key })
    }

    /// Derive a deterministic 12-byte nonce from volume salt and sector LBA.
    pub fn derive_sector_nonce(&self, lba: u64) -> [u8; NONCE_SIZE] {
        let mut msg = [0u8; 16 + SALT_SIZE + 8];
        msg[0..16].copy_from_slice(b"hkcrypt-nonce-v1");
        msg[16..32].copy_from_slice(&self.volume_salt);
        msg[32..40].copy_from_slice(&lba.to_le_bytes());
        let h = crate::crypto::sha256(&msg);
        let mut nonce = [0u8; NONCE_SIZE];
        nonce.copy_from_slice(&h[..NONCE_SIZE]);
        nonce
    }

    fn compute_tag(&self, lba: u64, nonce: &[u8; NONCE_SIZE], ciphertext: &[u8]) -> [u8; TAG_SIZE] {
        let mut msg = Vec::with_capacity(15 + 1 + SALT_SIZE + 8 + NONCE_SIZE + ciphertext.len());
        msg.extend_from_slice(b"hkcrypt-sec-v1!");
        msg.push(self.mode as u8);
        msg.extend_from_slice(&self.volume_salt);
        msg.extend_from_slice(&lba.to_le_bytes());
        msg.extend_from_slice(nonce);
        msg.extend_from_slice(ciphertext);
        crate::crypto::hmac_sha256(&self.mac_key, &msg)
    }

    /// Encrypt one 4 KiB sector in place and return its 32-byte authentication tag.
    pub fn encrypt_sector(&self, lba: u64, data: &mut [u8]) -> Result<[u8; TAG_SIZE], CryptError> {
        if data.len() != SECTOR_SIZE { return Err(CryptError::InvalidLength); }
        let nonce = self.derive_sector_nonce(lba);
        xor_stream(self.mode, &self.enc_key, &nonce, data);
        Ok(self.compute_tag(lba, &nonce, data))
    }

    /// Authenticate and decrypt one 4 KiB sector in place. Leaves `data` untouched on auth failure.
    pub fn decrypt_sector(&self, lba: u64, data: &mut [u8], tag: &[u8; TAG_SIZE]) -> Result<(), CryptError> {
        if data.len() != SECTOR_SIZE { return Err(CryptError::InvalidLength); }
        let nonce = self.derive_sector_nonce(lba);
        let expected = self.compute_tag(lba, &nonce, data);
        if !crate::crypto::ct_eq(&expected, tag) { return Err(CryptError::AuthFailed); }
        xor_stream(self.mode, &self.enc_key, &nonce, data);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hkdf_deterministic_and_distinct() {
        let prk = hkdf_extract(b"salt", b"ikm");
        let mut a = [0u8; 64];
        let mut b = [0u8; 64];
        let mut c = [0u8; 64];
        hkdf_expand(&prk, b"info-a", &mut a).unwrap();
        hkdf_expand(&prk, b"info-a", &mut b).unwrap();
        hkdf_expand(&prk, b"info-b", &mut c).unwrap();
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn key_wrap_unwrap_roundtrip_and_wrong_passphrase() {
        let master = [0x5Au8; KEY_SIZE];
        let salt = [0x11u8; SALT_SIZE];
        let slot = wrap_master_key(b"correct-horse", salt, &master, 256, 1, 1).unwrap();
        assert_ne!(slot.wrapped_key, master);
        assert_eq!(unwrap_master_key(b"correct-horse", &slot).unwrap(), master);
        assert_eq!(unwrap_master_key(b"wrong-horse", &slot), Err(CryptError::AuthFailed));

        let mut tampered = slot.clone();
        tampered.wrapped_key[0] ^= 0x01;
        assert_eq!(unwrap_master_key(b"correct-horse", &tampered), Err(CryptError::AuthFailed));
    }

    #[test]
    fn sector_roundtrip_chacha20_and_aes256() {
        let master = [0xA5u8; KEY_SIZE];
        let salt = [0x22u8; SALT_SIZE];
        for mode in [CipherMode::ChaCha20Hmac, CipherMode::Aes256CtrHmac] {
            let vc = VolumeCipher::new(&master, salt, mode).unwrap();
            let orig: Vec<u8> = (0..SECTOR_SIZE).map(|i| (i as u8).wrapping_mul(31)).collect();
            let mut buf = orig.clone();
            let tag = vc.encrypt_sector(42, &mut buf).unwrap();
            assert_ne!(buf, orig);
            vc.decrypt_sector(42, &mut buf, &tag).unwrap();
            assert_eq!(buf, orig);
        }
    }

    #[test]
    fn sector_rejects_tamper_wrong_lba_and_wrong_key() {
        let master = [0x33u8; KEY_SIZE];
        let other = [0x44u8; KEY_SIZE];
        let salt = [0x77u8; SALT_SIZE];
        let vc = VolumeCipher::new(&master, salt, CipherMode::ChaCha20Hmac).unwrap();
        let vc_other = VolumeCipher::new(&other, salt, CipherMode::ChaCha20Hmac).unwrap();

        let mut buf = [0xABu8; SECTOR_SIZE];
        let tag = vc.encrypt_sector(7, &mut buf).unwrap();
        let ct_snap = buf;

        // Wrong LBA
        assert_eq!(vc.decrypt_sector(8, &mut buf, &tag), Err(CryptError::AuthFailed));
        assert_eq!(buf, ct_snap);

        // Wrong key
        assert_eq!(vc_other.decrypt_sector(7, &mut buf, &tag), Err(CryptError::AuthFailed));
        assert_eq!(buf, ct_snap);

        // Corrupt tag
        let mut bad_tag = tag;
        bad_tag[31] ^= 0x80;
        assert_eq!(vc.decrypt_sector(7, &mut buf, &bad_tag), Err(CryptError::AuthFailed));

        // Tampered ciphertext
        buf[123] ^= 0x01;
        assert_eq!(vc.decrypt_sector(7, &mut buf, &tag), Err(CryptError::AuthFailed));
    }

    #[test]
    fn nonce_derivation_unique_per_lba_and_salt() {
        let master = [0x10u8; KEY_SIZE];
        let v1 = VolumeCipher::new(&master, [1u8; SALT_SIZE], CipherMode::ChaCha20Hmac).unwrap();
        let v2 = VolumeCipher::new(&master, [2u8; SALT_SIZE], CipherMode::ChaCha20Hmac).unwrap();
        assert_ne!(v1.derive_sector_nonce(0), v1.derive_sector_nonce(1));
        assert_ne!(v1.derive_sector_nonce(0), v2.derive_sector_nonce(0));
    }

    #[test]
    fn rotate_master_key_rewraps_and_rejects_wrong_old_passphrase() {
        let master = [0x6Cu8; KEY_SIZE];
        let new_master = [0x93u8; KEY_SIZE];
        let slot = wrap_master_key(b"old-pass", [0x11u8; SALT_SIZE], &master, 256, 1, 1).unwrap();

        assert_eq!(
            rotate_master_key(b"bad-pass", &slot, b"new-pass", [0x22u8; SALT_SIZE], None, 256, 1, 1),
            Err(CryptError::AuthFailed)
        );

        let rewrapped = rotate_master_key(b"old-pass", &slot, b"new-pass", [0x22u8; SALT_SIZE], None, 256, 1, 1).unwrap();
        assert_eq!(unwrap_master_key(b"new-pass", &rewrapped).unwrap(), master);
        assert_eq!(unwrap_master_key(b"old-pass", &rewrapped), Err(CryptError::AuthFailed));

        let rotated = rotate_master_key(b"new-pass", &rewrapped, b"third-pass", [0x33u8; SALT_SIZE], Some(&new_master), 256, 1, 1).unwrap();
        assert_eq!(unwrap_master_key(b"third-pass", &rotated).unwrap(), new_master);
    }

    #[test]
    fn recovery_escrow_verify_and_tamper_rejection() {
        let master = [0x42u8; KEY_SIZE];
        let rec_key = [0xE1u8; KEY_SIZE];
        let wrong_key = [0xE2u8; KEY_SIZE];
        let escrow = create_recovery_escrow(&rec_key, [0x55u8; SALT_SIZE], &master).unwrap();

        assert_eq!(verify_recovery_escrow(&rec_key, &escrow).unwrap(), master);
        assert_eq!(verify_recovery_escrow(&wrong_key, &escrow), Err(CryptError::AuthFailed));

        let mut bad_fp = escrow.clone();
        bad_fp.key_fingerprint[0] ^= 0xFF;
        assert_eq!(verify_recovery_escrow(&rec_key, &bad_fp), Err(CryptError::AuthFailed));
    }

    #[test]
    fn foreign_crypt_header_detection_and_credential_gate() {
        let mut bl = [0u8; 16];
        bl[3..11].copy_from_slice(b"-FVE-FS-");
        let h_bl = detect_foreign_crypt_header(&bl).unwrap();
        assert_eq!(h_bl.kind, ForeignCryptKind::BitLocker);
        assert!(h_bl.requires_credentials);
        assert_eq!(require_foreign_credentials(&h_bl, b""), Err(CryptError::AuthFailed));
        assert_eq!(require_foreign_credentials(&h_bl, b"recovery-pw"), Ok(()));

        let luks1 = b"LUKS\xba\xbe\x00\x01rest";
        assert_eq!(detect_foreign_crypt_header(luks1).unwrap().kind, ForeignCryptKind::Luks1);

        let luks2 = b"LUKS\xba\xbe\x00\x02rest";
        assert_eq!(detect_foreign_crypt_header(luks2).unwrap().kind, ForeignCryptKind::Luks2);

        let fv = b"encrcdsa\x00\x00";
        assert_eq!(detect_foreign_crypt_header(fv).unwrap().kind, ForeignCryptKind::FileVault);

        let efs = b"$EFS\x01\x00\x00\x00";
        assert_eq!(detect_foreign_crypt_header(efs).unwrap().kind, ForeignCryptKind::NtfsEfs);

        assert_eq!(detect_foreign_crypt_header(b"plain-volume-data"), None);
    }
}
