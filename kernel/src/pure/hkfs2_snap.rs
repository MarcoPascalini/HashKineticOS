// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Transactional copy-on-write snapshots and deterministic backup/restore
//! manifests for HKFS2 (`ST-FS-06`). Pure `no_std` + `alloc`, checked 64-bit
//! arithmetic, zero `unsafe`.

use alloc::{collections::BTreeMap, string::String, vec::Vec};

const MANIFEST_MAGIC: &[u8; 8] = b"HKBK0001";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SnapshotId(pub u64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnapshotError {
    NotFound,
    Overflow,
    InvalidBlockSize,
    CorruptManifest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotMeta {
    pub id: SnapshotId,
    pub parent: Option<SnapshotId>,
    pub created_at: u64,
    pub label: String,
    pub block_count: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CowBlockMap {
    entries: BTreeMap<u64, u64>,
}

impl CowBlockMap {
    pub fn new() -> Self {
        Self { entries: BTreeMap::new() }
    }

    pub fn get(&self, logical: u64) -> Option<u64> {
        self.entries.get(&logical).copied()
    }

    pub fn set(&mut self, logical: u64, physical: u64) -> Option<u64> {
        self.entries.insert(logical, physical)
    }

    pub fn remove(&mut self, logical: u64) -> Option<u64> {
        self.entries.remove(&logical)
    }

    pub fn len(&self) -> u64 {
        self.entries.len() as u64
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (u64, u64)> + '_ {
        self.entries.iter().map(|(&l, &p)| (l, p))
    }

    pub fn diff_against(&self, other: &Self) -> Vec<u64> {
        let mut out = Vec::new();
        for (&l, &p) in &self.entries {
            if other.entries.get(&l).copied() != Some(p) {
                out.push(l);
            }
        }
        for &l in other.entries.keys() {
            if !self.entries.contains_key(&l) {
                out.push(l);
            }
        }
        out.sort_unstable();
        out
    }
}

#[derive(Debug, Clone)]
struct SnapshotEntry {
    meta: SnapshotMeta,
    map: CowBlockMap,
}

/// In-memory transactional CoW snapshot store with refcounted physical blocks.
#[derive(Debug, Clone)]
pub struct SnapshotStore {
    block_size: usize,
    next_snap_id: u64,
    next_phys_blk: u64,
    last_snap: Option<SnapshotId>,
    live: CowBlockMap,
    blocks: BTreeMap<u64, Vec<u8>>,
    refcounts: BTreeMap<u64, u64>,
    snapshots: BTreeMap<SnapshotId, SnapshotEntry>,
}

impl SnapshotStore {
    pub fn new(block_size: usize) -> Self {
        Self {
            block_size,
            next_snap_id: 1,
            next_phys_blk: 1,
            last_snap: None,
            live: CowBlockMap::new(),
            blocks: BTreeMap::new(),
            refcounts: BTreeMap::new(),
            snapshots: BTreeMap::new(),
        }
    }

    pub fn physical_block_count(&self) -> u64 {
        self.blocks.len() as u64
    }

    pub fn snapshot_meta(&self, id: SnapshotId) -> Option<&SnapshotMeta> {
        self.snapshots.get(&id).map(|e| &e.meta)
    }

    fn inc_ref(&mut self, phys: u64) -> Result<(), SnapshotError> {
        let rc = self.refcounts.entry(phys).or_insert(0);
        *rc = rc.checked_add(1).ok_or(SnapshotError::Overflow)?;
        Ok(())
    }

    fn dec_ref(&mut self, phys: u64) -> bool {
        if let Some(rc) = self.refcounts.get_mut(&phys) {
            *rc = rc.saturating_sub(1);
            if *rc == 0 {
                self.refcounts.remove(&phys);
                self.blocks.remove(&phys);
                return true;
            }
        }
        false
    }

    /// Copy-on-write: always allocates a fresh physical block for `logical_blk`
    /// so existing snapshots referencing the old physical block remain isolated.
    pub fn write_cow(&mut self, logical_blk: u64, data: Vec<u8>) -> Result<u64, SnapshotError> {
        if data.len() != self.block_size {
            return Err(SnapshotError::InvalidBlockSize);
        }
        let phys = self.next_phys_blk;
        self.next_phys_blk = phys.checked_add(1).ok_or(SnapshotError::Overflow)?;
        self.blocks.insert(phys, data);
        self.refcounts.insert(phys, 1);
        if let Some(old_phys) = self.live.set(logical_blk, phys) {
            self.dec_ref(old_phys);
        }
        Ok(phys)
    }

    /// Read a logical block from either the live view (`None`) or a snapshot.
    pub fn read_at(
        &self,
        snap: Option<SnapshotId>,
        logical_blk: u64,
    ) -> Result<Option<&[u8]>, SnapshotError> {
        let map = match snap {
            None => &self.live,
            Some(id) => &self.snapshots.get(&id).ok_or(SnapshotError::NotFound)?.map,
        };
        Ok(map
            .get(logical_blk)
            .and_then(|phys| self.blocks.get(&phys).map(|v| v.as_slice())))
    }

    /// Capture an immutable O(N) metadata snapshot of the current live map.
    pub fn create_snapshot(
        &mut self,
        label: &str,
        created_at: u64,
    ) -> Result<SnapshotId, SnapshotError> {
        let id = SnapshotId(self.next_snap_id);
        self.next_snap_id = self.next_snap_id.checked_add(1).ok_or(SnapshotError::Overflow)?;
        let phys_list: Vec<u64> = self.live.iter().map(|(_, p)| p).collect();
        for &p in &phys_list {
            self.inc_ref(p)?;
        }
        let meta = SnapshotMeta {
            id,
            parent: self.last_snap,
            created_at,
            label: String::from(label),
            block_count: self.live.len(),
        };
        let entry = SnapshotEntry { meta, map: self.live.clone() };
        self.snapshots.insert(id, entry);
        self.last_snap = Some(id);
        Ok(id)
    }

    /// Roll the live view back to `id`, releasing blocks only referenced by live.
    pub fn rollback_to(&mut self, id: SnapshotId) -> Result<(), SnapshotError> {
        let target_map = self.snapshots.get(&id).ok_or(SnapshotError::NotFound)?.map.clone();
        for (_, p) in target_map.iter() {
            self.inc_ref(p)?;
        }
        let old_live = core::mem::replace(&mut self.live, target_map);
        for (_, p) in old_live.iter() {
            self.dec_ref(p);
        }
        Ok(())
    }

    /// Remove a snapshot and reclaim any physical blocks no longer referenced.
    pub fn prune_snapshot(&mut self, id: SnapshotId) -> Result<u64, SnapshotError> {
        let entry = self.snapshots.remove(&id).ok_or(SnapshotError::NotFound)?;
        let mut freed: u64 = 0;
        for (_, p) in entry.map.iter() {
            if self.dec_ref(p) {
                freed = freed.checked_add(1).ok_or(SnapshotError::Overflow)?;
            }
        }
        if self.last_snap == Some(id) {
            self.last_snap = entry.meta.parent;
        }
        Ok(freed)
    }

    /// Return sorted logical block indices that differ between `from` and `to` (`None` = live).
    pub fn diff_blocks(
        &self,
        from: SnapshotId,
        to: Option<SnapshotId>,
    ) -> Result<Vec<u64>, SnapshotError> {
        let from_map = &self.snapshots.get(&from).ok_or(SnapshotError::NotFound)?.map;
        let to_map = match to {
            None => &self.live,
            Some(id) => &self.snapshots.get(&id).ok_or(SnapshotError::NotFound)?.map,
        };
        Ok(from_map.diff_against(to_map))
    }

    /// Build a deterministic backup manifest for snapshot `id`.
    pub fn export_manifest(&self, id: SnapshotId) -> Result<BackupManifest, SnapshotError> {
        let entry = self.snapshots.get(&id).ok_or(SnapshotError::NotFound)?;
        let mut blocks = Vec::new();
        for (logical, phys) in entry.map.iter() {
            let data = self.blocks.get(&phys).ok_or(SnapshotError::CorruptManifest)?;
            let crc = super::super::storage::crc32(data);
            blocks.push((logical, phys, crc));
        }
        Ok(BackupManifest {
            snap_id: entry.meta.id,
            created_at: entry.meta.created_at,
            block_size: self.block_size as u32,
            label: entry.meta.label.clone(),
            blocks,
        })
    }
}

/// Deterministic, checksummed backup manifest for a snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupManifest {
    pub snap_id: SnapshotId,
    pub created_at: u64,
    pub block_size: u32,
    pub label: String,
    /// Sorted `(logical_block, physical_block, block_crc32)` tuples.
    pub blocks: Vec<(u64, u64, u32)>,
}

impl BackupManifest {
    pub fn serialize(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(MANIFEST_MAGIC);
        out.extend_from_slice(&self.snap_id.0.to_le_bytes());
        out.extend_from_slice(&self.created_at.to_le_bytes());
        out.extend_from_slice(&self.block_size.to_le_bytes());
        let label_bytes = self.label.as_bytes();
        out.extend_from_slice(&(label_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(label_bytes);
        out.extend_from_slice(&(self.blocks.len() as u64).to_le_bytes());
        for &(logical, phys, crc) in &self.blocks {
            out.extend_from_slice(&logical.to_le_bytes());
            out.extend_from_slice(&phys.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
        }
        let checksum = super::super::storage::crc32(&out);
        out.extend_from_slice(&checksum.to_le_bytes());
        out
    }

    pub fn deserialize(bytes: &[u8]) -> Result<Self, SnapshotError> {
        // Minimum: 8 (magic) + 8 (id) + 8 (ts) + 4 (bs) + 4 (label_len) + 8 (count) + 4 (crc) = 44
        if bytes.len() < 44 || &bytes[..8] != MANIFEST_MAGIC {
            return Err(SnapshotError::CorruptManifest);
        }
        let payload_len = bytes.len() - 4;
        let expected_crc = u32::from_le_bytes(
            bytes[payload_len..].try_into().map_err(|_| SnapshotError::CorruptManifest)?,
        );
        if super::super::storage::crc32(&bytes[..payload_len]) != expected_crc {
            return Err(SnapshotError::CorruptManifest);
        }
        let p = &bytes[..payload_len];
        let snap_id = SnapshotId(u64::from_le_bytes(p[8..16].try_into().unwrap()));
        let created_at = u64::from_le_bytes(p[16..24].try_into().unwrap());
        let block_size = u32::from_le_bytes(p[24..28].try_into().unwrap());
        let label_len = u32::from_le_bytes(p[28..32].try_into().unwrap()) as usize;
        let label_end = 32usize.checked_add(label_len).ok_or(SnapshotError::CorruptManifest)?;
        let count_end = label_end.checked_add(8).ok_or(SnapshotError::CorruptManifest)?;
        if count_end > p.len() {
            return Err(SnapshotError::CorruptManifest);
        }
        let label = core::str::from_utf8(&p[32..label_end])
            .map_err(|_| SnapshotError::CorruptManifest)?;
        let count = u64::from_le_bytes(p[label_end..count_end].try_into().unwrap());
        let needed = (count as usize)
            .checked_mul(20)
            .and_then(|n| count_end.checked_add(n))
            .ok_or(SnapshotError::CorruptManifest)?;
        if needed != p.len() {
            return Err(SnapshotError::CorruptManifest);
        }
        let mut blocks = Vec::with_capacity(count as usize);
        let mut off = count_end;
        let mut prev_logical: Option<u64> = None;
        for _ in 0..count {
            let logical = u64::from_le_bytes(p[off..off + 8].try_into().unwrap());
            if prev_logical.is_some_and(|prev| logical <= prev) {
                return Err(SnapshotError::CorruptManifest);
            }
            prev_logical = Some(logical);
            let phys = u64::from_le_bytes(p[off + 8..off + 16].try_into().unwrap());
            let crc = u32::from_le_bytes(p[off + 16..off + 20].try_into().unwrap());
            blocks.push((logical, phys, crc));
            off += 20;
        }
        Ok(Self { snap_id, created_at, block_size, label: String::from(label), blocks })
    }

    /// Verify every block entry in the manifest against a physical-block reader
    /// before allowing a backup restore to proceed.
    pub fn verify_blocks<F>(&self, mut read_phys: F) -> Result<(), SnapshotError>
    where
        F: FnMut(u64) -> Option<Vec<u8>>,
    {
        if self.block_size == 0 {
            return Err(SnapshotError::InvalidBlockSize);
        }
        let mut prev_logical: Option<u64> = None;
        for &(logical, phys, expected_crc) in &self.blocks {
            if prev_logical.is_some_and(|prev| logical <= prev) {
                return Err(SnapshotError::CorruptManifest);
            }
            prev_logical = Some(logical);
            let data = read_phys(phys).ok_or(SnapshotError::CorruptManifest)?;
            if data.len() != self.block_size as usize {
                return Err(SnapshotError::InvalidBlockSize);
            }
            if super::super::storage::crc32(&data) != expected_crc {
                return Err(SnapshotError::CorruptManifest);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn cow_isolation_and_diff_blocks() {
        let mut store = SnapshotStore::new(4);
        let p0 = store.write_cow(0, vec![1, 2, 3, 4]).unwrap();
        let p1 = store.write_cow(1, vec![5, 6, 7, 8]).unwrap();
        let s1 = store.create_snapshot("base", 100).unwrap();

        let p0_new = store.write_cow(0, vec![9, 9, 9, 9]).unwrap();
        assert_ne!(p0, p0_new);
        assert_eq!(store.read_at(Some(s1), 0).unwrap(), Some(&[1, 2, 3, 4][..]));
        assert_eq!(store.read_at(None, 0).unwrap(), Some(&[9, 9, 9, 9][..]));
        assert_eq!(store.read_at(Some(s1), 1).unwrap(), Some(&[5, 6, 7, 8][..]));
        assert_eq!(store.live.get(1), Some(p1));
        assert_eq!(store.diff_blocks(s1, None).unwrap(), vec![0]);
    }

    #[test]
    fn rollback_restores_snapshot_and_reclaims_live_only_blocks() {
        let mut store = SnapshotStore::new(4);
        store.write_cow(0, vec![1, 1, 1, 1]).unwrap();
        let s1 = store.create_snapshot("s1", 10).unwrap();
        store.write_cow(0, vec![2, 2, 2, 2]).unwrap();
        store.write_cow(2, vec![3, 3, 3, 3]).unwrap();
        assert_eq!(store.physical_block_count(), 3);

        store.rollback_to(s1).unwrap();
        assert_eq!(store.read_at(None, 0).unwrap(), Some(&[1, 1, 1, 1][..]));
        assert_eq!(store.read_at(None, 2).unwrap(), None);
        assert_eq!(store.physical_block_count(), 1);
    }

    #[test]
    fn prune_frees_only_unshared_blocks() {
        let mut store = SnapshotStore::new(4);
        store.write_cow(0, vec![1, 0, 0, 0]).unwrap();
        store.write_cow(1, vec![2, 0, 0, 0]).unwrap();
        let s1 = store.create_snapshot("s1", 1).unwrap();
        store.write_cow(0, vec![9, 0, 0, 0]).unwrap();
        assert_eq!(store.physical_block_count(), 3);

        let freed = store.prune_snapshot(s1).unwrap();
        assert_eq!(freed, 1); // old block 0 freed; block 1 still referenced by live
        assert_eq!(store.physical_block_count(), 2);
        assert_eq!(store.read_at(None, 0).unwrap(), Some(&[9, 0, 0, 0][..]));
        assert_eq!(store.read_at(None, 1).unwrap(), Some(&[2, 0, 0, 0][..]));
        assert_eq!(store.read_at(Some(s1), 0), Err(SnapshotError::NotFound));
    }

    #[test]
    fn manifest_roundtrip_and_corrupt_rejection() {
        let mut store = SnapshotStore::new(4);
        store.write_cow(0, vec![10, 20, 30, 40]).unwrap();
        store.write_cow(5, vec![50, 60, 70, 80]).unwrap();
        let s1 = store.create_snapshot("daily-1", 42).unwrap();

        let manifest = store.export_manifest(s1).unwrap();
        let bytes = manifest.serialize();
        assert_eq!(BackupManifest::deserialize(&bytes).unwrap(), manifest);

        // Flip a payload byte -> checksum mismatch
        let mut flipped = bytes.clone();
        flipped[10] ^= 0x01;
        assert_eq!(BackupManifest::deserialize(&flipped), Err(SnapshotError::CorruptManifest));

        // Corrupt magic
        let mut bad_magic = bytes.clone();
        bad_magic[0] = b'X';
        assert_eq!(BackupManifest::deserialize(&bad_magic), Err(SnapshotError::CorruptManifest));

        // Truncated manifest
        assert_eq!(
            BackupManifest::deserialize(&bytes[..20]),
            Err(SnapshotError::CorruptManifest)
        );

        // Verify physical block payload CRCs and reject tampered data or unsorted logical blocks
        assert_eq!(manifest.verify_blocks(|p| store.blocks.get(&p).cloned()), Ok(()));
        assert_eq!(
            manifest.verify_blocks(|p| store.blocks.get(&p).map(|b| vec![b[0] ^ 1, b[1], b[2], b[3]])),
            Err(SnapshotError::CorruptManifest)
        );
        let mut dup = manifest.clone();
        dup.blocks = vec![(5, 1, 0), (5, 2, 0)];
        let dup_bytes = dup.serialize();
        assert_eq!(BackupManifest::deserialize(&dup_bytes), Err(SnapshotError::CorruptManifest));
    }
}
