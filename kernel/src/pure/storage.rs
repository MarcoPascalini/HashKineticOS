// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Storage formats: CRC32, GPT/MBR parsing and the HKFS crash-safe snapshot
//! store (two alternating slots; the newest slot with valid checksums wins).
use alloc::{string::String, vec::Vec};

pub fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data { c ^= b as u32; for _ in 0..8 { c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 }; } }
    !c
}
fn u32le(b: &[u8], o: usize) -> u32 { u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) }
fn u64le(b: &[u8], o: usize) -> u64 { u64::from_le_bytes(b[o..o + 8].try_into().unwrap()) }

/// HKOS data partition type GUID (mixed-endian on disk) 4B534F48-4154-4144-8000-48414B4F5301.
pub const HKOS_TYPE_GUID: [u8; 16] = [0x48, 0x4F, 0x53, 0x4B, 0x54, 0x41, 0x44, 0x41, 0x80, 0x00, 0x48, 0x41, 0x4B, 0x4F, 0x53, 0x01];

#[derive(Clone, Debug)]
pub struct Partition { pub type_guid: [u8; 16], pub first: u64, pub last: u64, pub name: String, /// GPT unique partition GUID (stable identity).
    pub unique: [u8; 16] }
/// Layout equality (type, range, name); the unique GUID is identity, not layout, and is
/// compared separately where it matters (drive letters).
impl PartialEq for Partition { fn eq(&self, o: &Self) -> bool { self.type_guid == o.type_guid && self.first == o.first && self.last == o.last && self.name == o.name } }
impl Eq for Partition {}

/// Full metadata for a single GPT partition entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GptEntryMeta {
    pub type_guid: [u8; 16],
    pub unique_guid: [u8; 16],
    pub first: u64,
    pub last: u64,
    pub attributes: u64,
    pub name: String,
}

/// Full GPT header and partition entry metadata for pre-write revalidation and preservation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GptMetadata {
    pub disk_guid: [u8; 16],
    pub header_crc: u32,
    pub entries_crc: u32,
    pub first_usable: u64,
    pub last_usable: u64,
    pub entries: Vec<GptEntryMeta>,
}

/// Parse a GPT header + entry array into full metadata (disk GUID, CRCs, attributes, unique GUIDs, extents, names, types).
pub fn parse_gpt_metadata(header: &[u8], read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>) -> Option<GptMetadata> {
    if header.len() < 92 || &header[..8] != b"EFI PART" { return None; }
    let hsize = u32le(header, 12) as usize;
    if !(92..=header.len()).contains(&hsize) { return None; }
    let header_crc = u32le(header, 16);
    let mut h = header[..hsize].to_vec(); h[16..20].fill(0);
    if crc32(&h) != header_crc { return None; }
    let first_usable = u64le(header, 40);
    let last_usable = u64le(header, 48);
    let mut disk_guid = [0u8; 16];
    disk_guid.copy_from_slice(&header[56..72]);
    let entries_lba = u64le(header, 72); let count = u32le(header, 80) as usize; let esize = u32le(header, 84) as usize;
    let entries_crc = u32le(header, 88);
    if !(128..=4096).contains(&esize) || esize % 8 != 0 || count == 0 || count > 1024 { return None; }
    let length = count.checked_mul(esize)?;
    let bytes = read(entries_lba, length)?;
    if bytes.len() != length { return None; }
    if crc32(&bytes) != entries_crc { return None; }
    let mut entries = Vec::new();
    for e in bytes.chunks_exact(esize) {
        if e[..16].iter().all(|&b| b == 0) { continue; }
        let name: String = e[56..128].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).map(|c| char::from_u32(c as u32).unwrap_or('?')).collect();
        let mut t = [0u8; 16]; t.copy_from_slice(&e[..16]);
        let mut unique_guid = [0u8; 16]; unique_guid.copy_from_slice(&e[16..32]);
        let first = u64le(e, 32); let last = u64le(e, 40);
        let attributes = u64le(e, 48);
        if first > last || first < first_usable || last > last_usable
            || entries.iter().any(|p: &GptEntryMeta| first <= p.last && p.first <= last) { return None; }
        entries.push(GptEntryMeta { type_guid: t, unique_guid, first, last, attributes, name });
    }
    Some(GptMetadata { disk_guid, header_crc, entries_crc, first_usable, last_usable, entries })
}

/// Parse a GPT given LBA1 (header) and a reader for the entry array bytes.
pub fn parse_gpt(header: &[u8], read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>) -> Option<Vec<Partition>> {
    let meta = parse_gpt_metadata(header, read)?;
    Some(meta.entries.into_iter().map(|e| Partition { type_guid: e.type_guid, first: e.first, last: e.last, name: e.name, unique: e.unique_guid }).collect())
}
/// Validate GPT geometry against the actual 512-byte-sector device before reading entries.
pub fn parse_gpt_bounded(header: &[u8], current: u64, sectors: u64,
    read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>) -> Option<Vec<Partition>> {
    if header.len() < 92 || sectors < 34 || current >= sectors { return None; }
    let alternate = u64le(header, 32);
    let first = u64le(header, 40); let last = u64le(header, 48);
    if u64le(header, 24) != current || alternate >= sectors || alternate == current
        || first < 2 || first > last || last >= sectors
        || (first..=last).contains(&current) || (first..=last).contains(&alternate) { return None; }
    parse_gpt(header, &mut |lba, bytes| {
        let end = lba.checked_add(bytes.div_ceil(512) as u64)?;
        if lba < 2 || end > sectors || (lba <= last && end > first)
            || (lba..end).contains(&current) || (lba..end).contains(&alternate) { return None; }
        read(lba, bytes)
    })
}
/// Parse MBR primary partitions (type, first LBA, sector count).
pub fn parse_mbr(s0: &[u8]) -> Option<Vec<(u8, u64, u64)>> {
    if s0.len() < 512 || s0[510] != 0x55 || s0[511] != 0xAA { return None; }
    Some((0..4).map(|i| { let e = &s0[446 + i * 16..462 + i * 16]; (e[4], u32le(e, 8) as u64, u32le(e, 12) as u64) }).filter(|p| p.0 != 0).collect())
}

/// Build a fresh protective-MBR + GPT with one HKOS data partition.
/// Returns (lba, bytes) writes for the primary structures.
pub fn build_gpt(total_sectors: u64, disk_guid: [u8; 16]) -> Vec<(u64, Vec<u8>)> {
    if total_sectors < 4096 { return Vec::new(); }
    let mut mbr = alloc::vec![0u8; 512];
    mbr[446 + 4] = 0xEE; mbr[446 + 8..446 + 12].copy_from_slice(&1u32.to_le_bytes());
    mbr[446 + 12..446 + 16].copy_from_slice(&(total_sectors.saturating_sub(1).min(u32::MAX as u64) as u32).to_le_bytes());
    mbr[510] = 0x55; mbr[511] = 0xAA;
    let mut entries = alloc::vec![0u8; 128 * 128];
    entries[..16].copy_from_slice(&HKOS_TYPE_GUID);
    let mut uniq = disk_guid; uniq[15] ^= 0x5A; entries[16..32].copy_from_slice(&uniq);
    let first = 2048u64; let last = total_sectors - 34;
    entries[32..40].copy_from_slice(&first.to_le_bytes()); entries[40..48].copy_from_slice(&last.to_le_bytes());
    for (i, c) in "HKOSDATA".encode_utf16().enumerate() { entries[56 + i * 2..58 + i * 2].copy_from_slice(&c.to_le_bytes()); }
    let mut h = alloc::vec![0u8; 512];
    h[..8].copy_from_slice(b"EFI PART"); h[8..12].copy_from_slice(&0x0001_0000u32.to_le_bytes()); h[12..16].copy_from_slice(&92u32.to_le_bytes());
    h[24..32].copy_from_slice(&1u64.to_le_bytes()); h[32..40].copy_from_slice(&(total_sectors - 1).to_le_bytes());
    h[40..48].copy_from_slice(&34u64.to_le_bytes()); h[48..56].copy_from_slice(&(total_sectors - 34).to_le_bytes());
    h[56..72].copy_from_slice(&disk_guid); h[72..80].copy_from_slice(&2u64.to_le_bytes());
    h[80..84].copy_from_slice(&128u32.to_le_bytes()); h[84..88].copy_from_slice(&128u32.to_le_bytes());
    h[88..92].copy_from_slice(&crc32(&entries).to_le_bytes());
    let c = crc32(&h[..92]); h[16..20].copy_from_slice(&c.to_le_bytes());
    let mut backup = h.clone();
    backup[24..32].copy_from_slice(&(total_sectors - 1).to_le_bytes());
    backup[32..40].copy_from_slice(&1u64.to_le_bytes());
    backup[72..80].copy_from_slice(&(total_sectors - 33).to_le_bytes());
    backup[16..20].fill(0);
    let c = crc32(&backup[..92]); backup[16..20].copy_from_slice(&c.to_le_bytes());
    alloc::vec![(0, mbr), (1, h), (2, entries.clone()), (total_sectors - 33, entries), (total_sectors - 1, backup)]
}

pub const HKFS_MAGIC: &[u8; 8] = b"HKFS0001";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotHeader { pub generation: u64, pub data_len: u64, pub data_crc: u32 }
pub fn encode_header(h: &SlotHeader) -> [u8; 512] {
    let mut b = [0u8; 512];
    b[..8].copy_from_slice(HKFS_MAGIC); b[8..16].copy_from_slice(&h.generation.to_le_bytes());
    b[16..24].copy_from_slice(&h.data_len.to_le_bytes()); b[24..28].copy_from_slice(&h.data_crc.to_le_bytes());
    let c = crc32(&b[..28]); b[28..32].copy_from_slice(&c.to_le_bytes()); b
}
pub fn decode_header(b: &[u8]) -> Option<SlotHeader> {
    if b.len() < 32 || &b[..8] != HKFS_MAGIC || crc32(&b[..28]) != u32le(b, 28) { return None; }
    Some(SlotHeader { generation: u64le(b, 8), data_len: u64le(b, 16), data_crc: u32le(b, 24) })
}
/// Choose which slot to mount: highest generation whose data checksum verifies.
pub fn choose(slots: [(Option<SlotHeader>, bool); 2]) -> Option<usize> {
    let mut best: Option<(usize, u64)> = None;
    for (i, (h, data_ok)) in slots.iter().enumerate() {
        if let (Some(h), true) = (h, data_ok) { if best.map_or(true, |b| h.generation > b.1) { best = Some((i, h.generation)); } }
    }
    best.map(|b| b.0)
}

/// Snapshot records: kind 0 = dir, 1 = file.
pub struct Record { pub dir: bool, pub path: String, pub data: Vec<u8> }
pub fn serialize(recs: &[Record]) -> Vec<u8> {
    let mut o = Vec::new();
    for r in recs {
        o.push(r.dir as u8 ^ 1); o.extend_from_slice(&(r.path.len() as u16).to_le_bytes()); o.extend_from_slice(r.path.as_bytes());
        o.extend_from_slice(&(r.data.len() as u32).to_le_bytes()); o.extend_from_slice(&r.data);
    }
    o
}
pub fn deserialize(mut b: &[u8]) -> Option<Vec<Record>> {
    let mut out = Vec::new();
    while !b.is_empty() {
        if b.len() < 3 { return None; }
        let kind = b[0]; let pl = u16::from_le_bytes([b[1], b[2]]) as usize; b = &b[3..];
        if kind > 1 || b.len() < pl + 4 { return None; }
        let path = String::from_utf8(b[..pl].to_vec()).ok()?; b = &b[pl..];
        let dl = u32::from_le_bytes(b[..4].try_into().ok()?) as usize; b = &b[4..];
        if b.len() < dl { return None; }
        out.push(Record { dir: kind == 0, path, data: b[..dl].to_vec() }); b = &b[dl..];
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std; use std::vec;
    #[test] fn crc_known_answer() { assert_eq!(crc32(b"123456789"), 0xCBF43926); }
    #[test] fn gpt_roundtrip() {
        let w = build_gpt(100_000, [7; 16]);
        let ents = w[2].1.clone();
        let parts = parse_gpt(&w[1].1, &mut |lba, n| { assert_eq!(lba, 2); Some(ents[..n].to_vec()) }).unwrap();
        assert_eq!(parts.len(), 1); assert_eq!(parts[0].name, "HKOSDATA"); assert_eq!(parts[0].first, 2048); assert_eq!(parts[0].type_guid, HKOS_TYPE_GUID);
        let mut bad = w[1].1.clone(); bad[40] ^= 1; assert!(parse_gpt(&bad, &mut |_, n| Some(ents[..n].to_vec())).is_none());
        assert_eq!(parse_mbr(&w[0].1).unwrap()[0].0, 0xEE);
    }
    #[test] fn gpt_large_device_geometry() {
        for tb in [4u64, 8, 12, 16] {
            let sectors = tb * 1_000_000_000_000 / 512;
            let w = build_gpt(sectors, [7;16]);
            let p = parse_gpt_bounded(&w[1].1, 1, sectors, &mut |lba, n| {
                assert_eq!(lba, 2); Some(w[2].1[..n].to_vec())
            }).unwrap();
            assert_eq!(p[0].last, sectors - 34);
            assert!(p[0].last > u32::MAX as u64);
            let b = parse_gpt_bounded(&w[4].1, sectors-1, sectors, &mut |lba,n| {
                assert_eq!(lba, sectors-33); Some(w[3].1[..n].to_vec())
            }).unwrap();
            assert_eq!(p,b);
            assert!(parse_gpt_bounded(&w[1].1, 1, sectors-1, &mut |_,_| panic!("out of bounds GPT")).is_none());
        }
    }
    #[test] fn header_and_slot_choice() {
        let h = SlotHeader { generation: 5, data_len: 10, data_crc: 1 };
        let e = encode_header(&h); assert_eq!(decode_header(&e), Some(h));
        let mut c = e; c[9] ^= 1; assert_eq!(decode_header(&c), None);
        let older = SlotHeader { generation: 4, ..h };
        assert_eq!(choose([(Some(older), true), (Some(h), true)]), Some(1));
        assert_eq!(choose([(Some(older), true), (Some(h), false)]), Some(0), "torn newer slot falls back");
        assert_eq!(choose([(None, false), (None, false)]), None);
    }
    #[test] fn safety_gpt_backup_has_valid_checksum_and_same_partitions() {
        let w = build_gpt(100_000, [7;16]);
        let primary = parse_gpt(&w[1].1, &mut |_, n| Some(w[2].1[..n].to_vec())).unwrap();
        let backup = parse_gpt(&w[4].1, &mut |lba, n| {
            assert_eq!(lba, 99_967); Some(w[3].1[..n].to_vec())
        }).unwrap();
        assert_eq!(primary, backup); assert_eq!(w[4].0, 99_999);
        assert!(build_gpt(32, [0;16]).is_empty());
    }
    #[test] fn security_gpt_absurd_entry_size_is_rejected_before_read() {
        let w = build_gpt(100_000, [7;16]); let mut h = w[1].1.clone();
        h[84..88].copy_from_slice(&u32::MAX.to_le_bytes()); h[16..20].fill(0);
        let c = crc32(&h[..92]); h[16..20].copy_from_slice(&c.to_le_bytes());
        assert!(parse_gpt(&h, &mut |_, _| panic!("unbounded allocation/read")).is_none());
    }
    #[test] fn snapshot_roundtrip_and_truncation() {
        let r = vec![Record { dir: true, path: "/home/a".into(), data: vec![] }, Record { dir: false, path: "/home/a/f".into(), data: b"hi".to_vec() }];
        let s = serialize(&r); let d = deserialize(&s).unwrap();
        assert_eq!(d.len(), 2); assert!(d[0].dir); assert_eq!(d[1].data, b"hi");
        assert!(deserialize(&s[..s.len() - 1]).is_none());
    }
    #[test] fn gpt_metadata_captures_disk_guid_attributes_and_crcs() {
        let dg = [0x42u8; 16];
        let mut w = build_gpt(100_000, dg);
        let attrs = 0x8000_0000_0000_0005u64;
        w[2].1[48..56].copy_from_slice(&attrs.to_le_bytes());
        let ecrc = crc32(&w[2].1);
        w[1].1[88..92].copy_from_slice(&ecrc.to_le_bytes());
        w[1].1[16..20].fill(0);
        let hcrc = crc32(&w[1].1[..92]);
        w[1].1[16..20].copy_from_slice(&hcrc.to_le_bytes());
        let meta = parse_gpt_metadata(&w[1].1, &mut |lba, n| { assert_eq!(lba, 2); Some(w[2].1[..n].to_vec()) }).unwrap();
        assert_eq!(meta.disk_guid, dg);
        assert_eq!(meta.header_crc, hcrc);
        assert_eq!(meta.entries_crc, ecrc);
        assert_eq!(meta.first_usable, 34);
        assert_eq!(meta.last_usable, 100_000 - 34);
        assert_eq!(meta.entries.len(), 1);
        assert_eq!(meta.entries[0].attributes, attrs);
        let mut want_uniq = dg; want_uniq[15] ^= 0x5A;
        assert_eq!(meta.entries[0].unique_guid, want_uniq);
    }
}
