extern crate alloc;

use alloc::{string::String, vec::Vec};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsErr {
    Truncated,
    BadMagic,
    Overflow,
    ReadOnly,
    Encrypted,
    Immutable,
    Unsupported,
}

fn r16be(b: &[u8], o: usize) -> Result<u16, FsErr> {
    let s = b.get(o..o + 2).ok_or(FsErr::Truncated)?;
    Ok(u16::from_be_bytes([s[0], s[1]]))
}
fn r32be(b: &[u8], o: usize) -> Result<u32, FsErr> {
    let s = b.get(o..o + 4).ok_or(FsErr::Truncated)?;
    Ok(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}
fn r64be(b: &[u8], o: usize) -> Result<u64, FsErr> {
    let s = b.get(o..o + 8).ok_or(FsErr::Truncated)?;
    Ok(u64::from_be_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
}
fn r16le(b: &[u8], o: usize) -> Result<u16, FsErr> {
    let s = b.get(o..o + 2).ok_or(FsErr::Truncated)?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}
fn r32le(b: &[u8], o: usize) -> Result<u32, FsErr> {
    let s = b.get(o..o + 4).ok_or(FsErr::Truncated)?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}
fn r64le(b: &[u8], o: usize) -> Result<u64, FsErr> {
    let s = b.get(o..o + 8).ok_or(FsErr::Truncated)?;
    Ok(u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
}

// --- HFS+ Volume Header & Catalog B-tree ---

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HfsPlusVolume {
    pub signature: [u8; 2],
    pub version: u16,
    pub block_size: u32,
    pub total_blocks: u32,
    pub free_blocks: u32,
    pub file_count: u32,
    pub folder_count: u32,
    pub catalog_logical_size: u64,
    pub catalog_start_block: u32,
    pub catalog_block_count: u32,
}

pub fn parse_hfs_plus_header(buf: &[u8]) -> Result<HfsPlusVolume, FsErr> {
    if buf.len() < 512 { return Err(FsErr::Truncated); }
    let sig = [buf[0], buf[1]];
    let version = r16be(buf, 2)?;
    if !((sig == *b"H+" && version == 4) || (sig == *b"HX" && version == 5)) {
        return Err(FsErr::BadMagic);
    }
    let block_size = r32be(buf, 40)?;
    if block_size < 512 || !block_size.is_power_of_two() { return Err(FsErr::Unsupported); }
    let total_blocks = r32be(buf, 44)?;
    let _ = (total_blocks as u64).checked_mul(block_size as u64).ok_or(FsErr::Overflow)?;
    Ok(HfsPlusVolume {
        signature: sig,
        version,
        block_size,
        total_blocks,
        free_blocks: r32be(buf, 48)?,
        file_count: r32be(buf, 32)?,
        folder_count: r32be(buf, 36)?,
        catalog_logical_size: r64be(buf, 272)?,
        catalog_start_block: r32be(buf, 288)?,
        catalog_block_count: r32be(buf, 292)?,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HfsCatalogBTree {
    pub tree_depth: u16,
    pub root_node: u32,
    pub leaf_records: u32,
    pub node_size: u16,
    pub max_key_len: u16,
    pub total_nodes: u32,
    pub free_nodes: u32,
}

pub fn parse_hfs_catalog_btree(node0: &[u8]) -> Result<HfsCatalogBTree, FsErr> {
    if node0.len() < 120 { return Err(FsErr::Truncated); }
    if node0[8] != 1 { return Err(FsErr::BadMagic); } // kBTHeaderNode == 1
    let node_size = r16be(node0, 14 + 18)?;
    if node_size < 512 || !node_size.is_power_of_two() { return Err(FsErr::Unsupported); }
    Ok(HfsCatalogBTree {
        tree_depth: r16be(node0, 14)?,
        root_node: r32be(node0, 14 + 2)?,
        leaf_records: r32be(node0, 14 + 6)?,
        node_size,
        max_key_len: r16be(node0, 14 + 20)?,
        total_nodes: r32be(node0, 14 + 22)?,
        free_nodes: r32be(node0, 14 + 26)?,
    })
}

// --- APFS Container (NXSB) & Volume (APSB) ---

pub const APFS_FS_UNENCRYPTED: u64 = 0x0000_0001;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApfsContainer {
    pub xid: u64,
    pub block_size: u32,
    pub block_count: u64,
    pub max_fs: u32,
}

pub fn parse_apfs_container(buf: &[u8]) -> Result<ApfsContainer, FsErr> {
    if buf.len() < 192 { return Err(FsErr::Truncated); }
    if &buf[32..36] != b"NXSB" { return Err(FsErr::BadMagic); }
    let block_size = r32le(buf, 36)?;
    let block_count = r64le(buf, 40)?;
    if block_size < 4096 || !block_size.is_power_of_two() { return Err(FsErr::Unsupported); }
    let _ = block_count.checked_mul(block_size as u64).ok_or(FsErr::Overflow)?;
    Ok(ApfsContainer { xid: r64le(buf, 16)?, block_size, block_count, max_fs: r32le(buf, 180)? })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApfsVolume {
    pub xid: u64,
    pub fs_index: u32,
    pub features: u64,
    pub ro_compat_features: u64,
    pub incompat_features: u64,
    pub unencrypted: bool,
    pub name: String,
}

pub fn parse_apfs_volume(buf: &[u8]) -> Result<ApfsVolume, FsErr> {
    if buf.len() < 960 { return Err(FsErr::Truncated); }
    if &buf[32..36] != b"APSB" { return Err(FsErr::BadMagic); }
    let flags = r64le(buf, 72)?;
    let raw_name = &buf[704..960];
    let end = raw_name.iter().position(|&c| c == 0).unwrap_or(raw_name.len());
    let name = String::from_utf8_lossy(&raw_name[..end]).into_owned();
    Ok(ApfsVolume {
        xid: r64le(buf, 16)?,
        fs_index: r32le(buf, 36)?,
        features: r64le(buf, 40)?,
        ro_compat_features: r64le(buf, 48)?,
        incompat_features: r64le(buf, 56)?,
        unencrypted: (flags & APFS_FS_UNENCRYPTED) != 0,
        name,
    })
}

pub fn apfs_check_write_access(vol: &ApfsVolume) -> Result<(), FsErr> {
    if !vol.unencrypted { return Err(FsErr::Encrypted); }
    Err(FsErr::ReadOnly)
}

// --- ISO 9660 (CD001) + Joliet + Rock Ridge NM ---

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IsoVolume {
    pub vol_type: u8,
    pub volume_id: String,
    pub volume_space_blocks: u32,
    pub logical_block_size: u16,
    pub is_joliet: bool,
    pub root_extent_lba: u32,
    pub root_data_len: u32,
}

pub fn parse_iso9660_vd(sector: &[u8]) -> Result<IsoVolume, FsErr> {
    if sector.len() < 2048 { return Err(FsErr::Truncated); }
    if &sector[1..6] != b"CD001" { return Err(FsErr::BadMagic); }
    let vol_type = sector[0];
    if vol_type != 1 && vol_type != 2 { return Err(FsErr::Unsupported); }
    let esc = &sector[88..91];
    let is_joliet = vol_type == 2 && (esc == b"%/@" || esc == b"%/C" || esc == b"%/E");
    let volume_id = if is_joliet {
        let u16s: Vec<u16> = sector[40..72].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&u16s).trim_end_matches(|c| c == ' ' || c == '\0').into()
    } else {
        String::from_utf8_lossy(&sector[40..72]).trim_end_matches(|c| c == ' ' || c == '\0').into()
    };
    let lbs = r16le(sector, 128)?;
    if lbs == 0 { return Err(FsErr::Unsupported); }
    Ok(IsoVolume {
        vol_type,
        volume_id,
        volume_space_blocks: r32le(sector, 80)?,
        logical_block_size: lbs,
        is_joliet,
        root_extent_lba: r32le(sector, 156 + 2)?,
        root_data_len: r32le(sector, 156 + 10)?,
    })
}

pub fn parse_rock_ridge_nm(su_area: &[u8]) -> Option<String> {
    let mut off = 0usize;
    let mut name = Vec::new();
    while off + 4 <= su_area.len() {
        let sig = &su_area[off..off + 2];
        let len = su_area[off + 2] as usize;
        if len < 4 || off + len > su_area.len() { break; }
        if sig == b"NM" && len >= 5 {
            let flags = su_area[off + 4];
            name.extend_from_slice(&su_area[off + 5..off + len]);
            if (flags & 0x01) == 0 { break; }
        }
        off += len;
    }
    if name.is_empty() { None } else { Some(String::from_utf8_lossy(&name).into_owned()) }
}

// --- UDF AVDP (NSR02 / NSR03) ---

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UdfVolume {
    pub avdp_tag_id: u16,
    pub main_vds_len: u32,
    pub main_vds_loc: u32,
    pub reserve_vds_len: u32,
    pub reserve_vds_loc: u32,
    pub nsr_version: [u8; 5],
    pub access_type: u32,
}

pub fn parse_udf_avdp(sector: &[u8], nsr_id: &[u8; 5], access_type: u32) -> Result<UdfVolume, FsErr> {
    if sector.len() < 512 { return Err(FsErr::Truncated); }
    let tag_id = r16le(sector, 0)?;
    if tag_id != 2 { return Err(FsErr::BadMagic); } // Anchor Volume Descriptor Pointer == 2
    if nsr_id != b"NSR02" && nsr_id != b"NSR03" { return Err(FsErr::BadMagic); }
    Ok(UdfVolume {
        avdp_tag_id: tag_id,
        main_vds_len: r32le(sector, 16)?,
        main_vds_loc: r32le(sector, 20)?,
        reserve_vds_len: r32le(sector, 24)?,
        reserve_vds_loc: r32le(sector, 28)?,
        nsr_version: *nsr_id,
        access_type,
    })
}

pub fn udf_is_rewritable(vol: &UdfVolume) -> Result<bool, FsErr> {
    match vol.access_type {
        1 | 2 => Err(FsErr::Immutable), // Read-Only or Write-Once (CD-R/DVD-R/BD-R)
        3 | 4 => Ok(true),              // Rewritable or Overwritable (BD-RE/DVD-RAM/HDD)
        _ => Err(FsErr::Unsupported),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn hfs_plus_and_catalog_btree() {
        let mut hdr = vec![0u8; 512];
        hdr[0..2].copy_from_slice(b"H+");
        hdr[2..4].copy_from_slice(&4u16.to_be_bytes());
        hdr[40..44].copy_from_slice(&4096u32.to_be_bytes());
        hdr[44..48].copy_from_slice(&1024u32.to_be_bytes());
        hdr[272..280].copy_from_slice(&65536u64.to_be_bytes());
        let vol = parse_hfs_plus_header(&hdr).unwrap();
        assert_eq!(vol.block_size, 4096);
        assert_eq!(vol.catalog_logical_size, 65536);

        let mut node = vec![0u8; 128];
        node[8] = 1;
        node[14..16].copy_from_slice(&2u16.to_be_bytes());
        node[32..34].copy_from_slice(&4096u16.to_be_bytes());
        let bt = parse_hfs_catalog_btree(&node).unwrap();
        assert_eq!((bt.tree_depth, bt.node_size), (2, 4096));
    }

    #[test]
    fn apfs_container_volume_and_write_refusal() {
        let mut nx = vec![0u8; 256];
        nx[32..36].copy_from_slice(b"NXSB");
        nx[36..40].copy_from_slice(&4096u32.to_le_bytes());
        nx[40..48].copy_from_slice(&10000u64.to_le_bytes());
        assert_eq!(parse_apfs_container(&nx).unwrap().block_size, 4096);

        let mut ap = vec![0u8; 960];
        ap[32..36].copy_from_slice(b"APSB");
        ap[704..710].copy_from_slice(b"MacHD\0");
        let enc_vol = parse_apfs_volume(&ap).unwrap();
        assert_eq!(enc_vol.name, "MacHD");
        assert_eq!(apfs_check_write_access(&enc_vol), Err(FsErr::Encrypted));
        ap[72..80].copy_from_slice(&APFS_FS_UNENCRYPTED.to_le_bytes());
        assert_eq!(apfs_check_write_access(&parse_apfs_volume(&ap).unwrap()), Err(FsErr::ReadOnly));
    }

    #[test]
    fn iso9660_joliet_rock_ridge_and_udf() {
        let mut sec = vec![0u8; 2048];
        sec[0] = 2;
        sec[1..6].copy_from_slice(b"CD001");
        sec[88..91].copy_from_slice(b"%/E");
        for (i, ch) in "HKOS".encode_utf16().enumerate() {
            sec[40 + i * 2..42 + i * 2].copy_from_slice(&ch.to_be_bytes());
        }
        sec[128..130].copy_from_slice(&2048u16.to_le_bytes());
        let iso = parse_iso9660_vd(&sec).unwrap();
        assert!(iso.is_joliet && iso.volume_id == "HKOS");
        assert_eq!(parse_rock_ridge_nm(&[b'N', b'M', 11, 1, 0, b'k', b'e', b'r', b'n', b'e', b'l']).as_deref(), Some("kernel"));

        let mut avdp = vec![0u8; 512];
        avdp[0..2].copy_from_slice(&2u16.to_le_bytes());
        let ro = parse_udf_avdp(&avdp, b"NSR03", 1).unwrap();
        assert_eq!(udf_is_rewritable(&ro), Err(FsErr::Immutable));
        let rw = parse_udf_avdp(&avdp, b"NSR02", 3).unwrap();
        assert_eq!(udf_is_rewritable(&rw), Ok(true));
    }
}
