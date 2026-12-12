// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! USB Mass Storage Bulk-Only Transport (BOT) + SCSI block commands, pure and
//! host-tested. The xHCI driver moves the bytes; this builds/validates them.
//! Spec: USB MSC BOT 1.0 (CBW 31 bytes "USBC", CSW 13 bytes "USBS"), SBC-3.

pub const CLASS: u8 = 8; pub const SUBCLASS_SCSI: u8 = 6; pub const PROTO_BOT: u8 = 0x50;
pub const PROTO_UAS: u8 = 0x62;
pub const UAS_READ_READY: u8 = 6; pub const UAS_WRITE_READY: u8 = 7; const UAS_SENSE: u8 = 3;
/// UAS Command IU (32 bytes, 16-byte CDB, LUN 0, simple task attribute).
pub fn uas_command_iu(tag: u16, cdb: &[u8]) -> [u8; 32] { let mut b = [0u8; 32]; b[0] = 1; b[2..4].copy_from_slice(&tag.to_be_bytes()); let n = cdb.len().min(16); b[16..16 + n].copy_from_slice(&cdb[..n]); b }
/// Sense IU for `tag` with SCSI status GOOD.
pub fn uas_sense_ok(b: &[u8], tag: u16) -> bool { b.len() >= 16 && b[0] == UAS_SENSE && b[2..4] == tag.to_be_bytes() && b[6] == 0 }
pub const MAX_SECTORS_PER_CMD: u32 = 128; // 64 KiB with 512-byte sectors

/// Command Block Wrapper.
pub fn cbw(tag: u32, len: u32, dir_in: bool, lun: u8, cdb: &[u8]) -> [u8; 31] {
    let mut b = [0u8; 31];
    b[..4].copy_from_slice(b"USBC"); b[4..8].copy_from_slice(&tag.to_le_bytes()); b[8..12].copy_from_slice(&len.to_le_bytes());
    b[12] = if dir_in { 0x80 } else { 0 }; b[13] = lun & 0xF; b[14] = cdb.len().min(16) as u8;
    b[15..15 + cdb.len().min(16)].copy_from_slice(&cdb[..cdb.len().min(16)]); b
}
#[derive(Debug, PartialEq, Eq)]
pub enum CswError { Malformed, WrongTag, Failed, PhaseError, Residue(u32) }
/// Validate a Command Status Wrapper; any residue on a data command is a failure (no partial sectors accepted).
pub fn check_csw(b: &[u8], tag: u32) -> Result<(), CswError> {
    if b.len() != 13 || &b[..4] != b"USBS" { return Err(CswError::Malformed); }
    if u32::from_le_bytes(b[4..8].try_into().unwrap()) != tag { return Err(CswError::WrongTag); }
    let residue = u32::from_le_bytes(b[8..12].try_into().unwrap());
    match b[12] { 0 if residue == 0 => Ok(()), 0 => Err(CswError::Residue(residue)), 1 => Err(CswError::Failed), _ => Err(CswError::PhaseError) }
}
pub fn inquiry() -> [u8; 6] { [0x12, 0, 0, 0, 36, 0] }
pub fn test_unit_ready() -> [u8; 6] { [0; 6] }
pub fn request_sense() -> [u8; 6] { [0x03, 0, 0, 0, 18, 0] }
pub fn read_capacity10() -> [u8; 10] { [0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0] }
pub fn read_capacity16() -> [u8; 16] { let mut c = [0u8; 16]; c[0] = 0x9E; c[1] = 0x10; c[13] = 32; c }
pub fn sync_cache10() -> [u8; 10] { [0x35, 0, 0, 0, 0, 0, 0, 0, 0, 0] }
/// READ(10)/WRITE(10) for LBAs below 2^32, READ(16)/WRITE(16) above.
pub fn rw(write: bool, lba: u64, count: u16) -> ([u8; 16], usize) {
    let mut c = [0u8; 16];
    if lba <= u32::MAX as u64 && (lba + count as u64) <= u32::MAX as u64 + 1 {
        c[0] = if write { 0x2A } else { 0x28 }; c[2..6].copy_from_slice(&(lba as u32).to_be_bytes()); c[7..9].copy_from_slice(&count.to_be_bytes()); (c, 10)
    } else {
        c[0] = if write { 0x8A } else { 0x88 }; c[2..10].copy_from_slice(&lba.to_be_bytes()); c[10..14].copy_from_slice(&(count as u32).to_be_bytes()); (c, 16)
    }
}
/// READ CAPACITY(10) -> (sectors, block size); None = needs (16) or invalid.
pub fn parse_capacity10(b: &[u8]) -> Option<(u64, u32)> {
    if b.len() < 8 { return None; }
    let last = u32::from_be_bytes(b[0..4].try_into().unwrap()); let bs = u32::from_be_bytes(b[4..8].try_into().unwrap());
    if last == u32::MAX || bs == 0 { return None; } Some((last as u64 + 1, bs))
}
pub fn parse_capacity16(b: &[u8]) -> Option<(u64, u32)> {
    if b.len() < 12 { return None; }
    let last = u64::from_be_bytes(b[0..8].try_into().unwrap()); let bs = u32::from_be_bytes(b[8..12].try_into().unwrap());
    if bs == 0 || last == u64::MAX { return None; } Some((last + 1, bs))
}
/// "VENDOR PRODUCT" from INQUIRY data, trimmed ASCII.
pub fn inquiry_name(b: &[u8]) -> alloc::string::String {
    if b.len() < 32 { return "USB disk".into(); }
    let clean = |s: &[u8]| s.iter().map(|&c| if (0x20..0x7f).contains(&c) { c as char } else { ' ' }).collect::<alloc::string::String>();
    let n = alloc::format!("{} {}", clean(&b[8..16]).trim(), clean(&b[16..32]).trim()); let n = n.trim(); if n.is_empty() { "USB disk".into() } else { n.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn cbw_layout() {
        let (c, n) = rw(false, 0x1234, 8); let b = cbw(7, 4096, true, 0, &c[..n]);
        assert_eq!(&b[..4], b"USBC"); assert_eq!(b[4], 7); assert_eq!(u32::from_le_bytes(b[8..12].try_into().unwrap()), 4096);
        assert_eq!(b[12], 0x80); assert_eq!(b[14], 10); assert_eq!(&b[15..25], &[0x28, 0, 0, 0, 0x12, 0x34, 0, 0, 8, 0]);
    }
    #[test] fn large_lbas_use_16_byte_commands() {
        let (c, n) = rw(true, 0x1_0000_0000, 1); assert_eq!(n, 16); assert_eq!(c[0], 0x8A); assert_eq!(&c[2..10], &0x1_0000_0000u64.to_be_bytes());
        let (_, n) = rw(false, u32::MAX as u64 - 1, 4); assert_eq!(n, 16, "range crossing 2^32 must not truncate");
    }
    #[test] fn csw_is_strict() {
        let mut s = [0u8; 13]; s[..4].copy_from_slice(b"USBS"); s[4] = 9;
        assert_eq!(check_csw(&s, 9), Ok(())); assert_eq!(check_csw(&s, 8), Err(CswError::WrongTag));
        s[8] = 1; assert_eq!(check_csw(&s, 9), Err(CswError::Residue(1))); s[8] = 0;
        s[12] = 1; assert_eq!(check_csw(&s, 9), Err(CswError::Failed)); s[12] = 2; assert_eq!(check_csw(&s, 9), Err(CswError::PhaseError));
        assert_eq!(check_csw(&s[..12], 9), Err(CswError::Malformed));
    }
    #[test] fn capacity_parsing() {
        assert_eq!(parse_capacity10(&[0, 3, 0xFF, 0xFF, 0, 0, 2, 0]), Some((0x40000, 512)));
        assert_eq!(parse_capacity10(&[0xFF; 8]), None);
        let mut b = [0u8; 32]; b[..8].copy_from_slice(&0x1_FFFF_FFFFu64.to_be_bytes()); b[8..12].copy_from_slice(&512u32.to_be_bytes());
        assert_eq!(parse_capacity16(&b), Some((0x2_0000_0000, 512)));
    }
    #[test] fn uas_ius() {
        let (c, n) = rw(false, 5, 1); let iu = uas_command_iu(1, &c[..n]); assert_eq!(iu[0], 1); assert_eq!(&iu[2..4], &[0, 1]); assert_eq!(iu[16], 0x28);
        let mut s = [0u8; 16]; s[0] = 3; s[3] = 1; assert!(uas_sense_ok(&s, 1)); s[6] = 2; assert!(!uas_sense_ok(&s, 1)); s[6] = 0; assert!(!uas_sense_ok(&s, 2)); s[0] = 4; assert!(!uas_sense_ok(&s, 1));
    }
    #[test] fn inquiry_names() { let mut b = [b' '; 36]; b[8..12].copy_from_slice(b"QEMU"); b[16..25].copy_from_slice(b"QEMU HARD"); assert_eq!(inquiry_name(&b), "QEMU QEMU HARD"); }
}
