extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

/// Software CRC32C (Castagnoli, polynomial 0x82F63B78) for JBD2 checksums.
pub fn crc32c(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0x82F6_3B78 & mask);
        }
    }
    !crc
}

// ============================================================================
// ST-FS-04: ext4 JBD2 Transaction Commit & Idempotent Crash Replay
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Jbd2Error {
    TransactionActive,
    NoActiveTransaction,
    Overflow,
    CorruptChecksum { tx_id: u64, expected: u32, actual: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Jbd2Transaction {
    pub tx_id: u64,
    pub blocks: BTreeMap<u64, Vec<u8>>,
    pub revokes: BTreeSet<u64>,
    pub committed: bool,
    pub checksum: u32,
}

impl Jbd2Transaction {
    fn compute_checksum(&self) -> u32 {
        let mut buf = Vec::new();
        buf.extend_from_slice(&self.tx_id.to_le_bytes());
        buf.extend_from_slice(&(self.blocks.len() as u64).to_le_bytes());
        for (&blk, data) in &self.blocks {
            buf.extend_from_slice(&blk.to_le_bytes());
            buf.extend_from_slice(&(data.len() as u64).to_le_bytes());
            buf.extend_from_slice(data);
        }
        buf.extend_from_slice(&(self.revokes.len() as u64).to_le_bytes());
        for &rev in &self.revokes {
            buf.extend_from_slice(&rev.to_le_bytes());
        }
        crc32c(&buf)
    }
}

#[derive(Debug, Default)]
pub struct Jbd2Journal {
    next_tx_id: u64,
    active: Option<Jbd2Transaction>,
    log: Vec<Jbd2Transaction>,
}

impl Jbd2Journal {
    pub fn new() -> Self {
        Self { next_tx_id: 1, active: None, log: Vec::new() }
    }

    pub fn begin(&mut self) -> Result<u64, Jbd2Error> {
        if self.active.is_some() {
            return Err(Jbd2Error::TransactionActive);
        }
        let tx_id = self.next_tx_id;
        self.next_tx_id = self.next_tx_id.checked_add(1).ok_or(Jbd2Error::Overflow)?;
        self.active = Some(Jbd2Transaction {
            tx_id,
            blocks: BTreeMap::new(),
            revokes: BTreeSet::new(),
            committed: false,
            checksum: 0,
        });
        Ok(tx_id)
    }

    pub fn add_block(&mut self, block_no: u64, data: Vec<u8>) -> Result<(), Jbd2Error> {
        let tx = self.active.as_mut().ok_or(Jbd2Error::NoActiveTransaction)?;
        tx.blocks.insert(block_no, data);
        Ok(())
    }

    pub fn revoke_block(&mut self, block_no: u64) -> Result<(), Jbd2Error> {
        let tx = self.active.as_mut().ok_or(Jbd2Error::NoActiveTransaction)?;
        tx.revokes.insert(block_no);
        Ok(())
    }

    pub fn commit(&mut self) -> Result<u64, Jbd2Error> {
        let mut tx = self.active.take().ok_or(Jbd2Error::NoActiveTransaction)?;
        tx.checksum = tx.compute_checksum();
        tx.committed = true;
        let id = tx.tx_id;
        self.log.push(tx);
        Ok(id)
    }

    /// Record an uncommitted transaction into the log (e.g. crash before commit).
    pub fn flush_uncommitted(&mut self) -> Result<u64, Jbd2Error> {
        let tx = self.active.take().ok_or(Jbd2Error::NoActiveTransaction)?;
        let id = tx.tx_id;
        self.log.push(tx);
        Ok(id)
    }

    /// Idempotent crash replay: validates all committed checksums, skips
    /// uncommitted transactions and blocks revoked by any committed tx >= write tx.
    pub fn replay(&self, disk: &mut BTreeMap<u64, Vec<u8>>) -> Result<usize, Jbd2Error> {
        let mut latest_revoke: BTreeMap<u64, u64> = BTreeMap::new();
        for tx in &self.log {
            if !tx.committed {
                continue;
            }
            let actual = tx.compute_checksum();
            if actual != tx.checksum {
                return Err(Jbd2Error::CorruptChecksum {
                    tx_id: tx.tx_id,
                    expected: tx.checksum,
                    actual,
                });
            }
            for &blk in &tx.revokes {
                let entry = latest_revoke.entry(blk).or_insert(0);
                if tx.tx_id > *entry {
                    *entry = tx.tx_id;
                }
            }
        }

        let mut replayed: usize = 0;
        for tx in &self.log {
            if !tx.committed {
                continue;
            }
            for (&blk, data) in &tx.blocks {
                if let Some(&rev_tx) = latest_revoke.get(&blk) {
                    if tx.tx_id <= rev_tx {
                        continue;
                    }
                }
                disk.insert(blk, data.clone());
                replayed = replayed.checked_add(1).ok_or(Jbd2Error::Overflow)?;
            }
        }
        Ok(replayed)
    }
}

// ============================================================================
// ST-FS-05: NTFS $LogFile Redo/Undo & $Secure SID/DACL Authorization
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NtfsError {
    VolumeDirty,
    VolumeHibernated,
    Overflow,
    AccessDenied,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NtfsVolumeFlags {
    pub clean: bool,
    pub hibernated: bool,
    pub mounted_dirty: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NtfsLogRecord {
    pub lsn: u64,
    pub tx_id: u64,
    pub target_lcn: u64,
    pub redo_data: Vec<u8>,
    pub undo_data: Vec<u8>,
    pub committed: bool,
}

#[derive(Debug)]
pub struct NtfsLogFile {
    flags: NtfsVolumeFlags,
    next_lsn: u64,
    records: Vec<NtfsLogRecord>,
}

impl NtfsLogFile {
    pub fn new(flags: NtfsVolumeFlags) -> Self {
        Self { flags, next_lsn: 1, records: Vec::new() }
    }

    pub fn check_writable(&self) -> Result<(), NtfsError> {
        if self.flags.hibernated {
            return Err(NtfsError::VolumeHibernated);
        }
        if !self.flags.clean || self.flags.mounted_dirty {
            return Err(NtfsError::VolumeDirty);
        }
        Ok(())
    }

    pub fn append(
        &mut self,
        tx_id: u64,
        target_lcn: u64,
        redo_data: Vec<u8>,
        undo_data: Vec<u8>,
    ) -> Result<u64, NtfsError> {
        self.check_writable()?;
        let lsn = self.next_lsn;
        self.next_lsn = self.next_lsn.checked_add(1).ok_or(NtfsError::Overflow)?;
        self.records.push(NtfsLogRecord {
            lsn,
            tx_id,
            target_lcn,
            redo_data,
            undo_data,
            committed: false,
        });
        Ok(lsn)
    }

    pub fn commit_tx(&mut self, tx_id: u64) -> Result<(), NtfsError> {
        self.check_writable()?;
        for rec in &mut self.records {
            if rec.tx_id == tx_id {
                rec.committed = true;
            }
        }
        Ok(())
    }

    /// LSN-ordered recovery: forward redo for committed transactions, reverse
    /// undo for uncommitted transactions. Returns `(redone, undone)`.
    pub fn recover(&self, volume: &mut BTreeMap<u64, Vec<u8>>) -> Result<(usize, usize), NtfsError> {
        let mut sorted = self.records.clone();
        sorted.sort_by_key(|r| r.lsn);

        let mut redone: usize = 0;
        for rec in &sorted {
            if rec.committed {
                volume.insert(rec.target_lcn, rec.redo_data.clone());
                redone = redone.checked_add(1).ok_or(NtfsError::Overflow)?;
            }
        }

        let mut undone: usize = 0;
        for rec in sorted.iter().rev() {
            if !rec.committed {
                volume.insert(rec.target_lcn, rec.undo_data.clone());
                undone = undone.checked_add(1).ok_or(NtfsError::Overflow)?;
            }
        }
        Ok((redone, undone))
    }
}

pub const NTFS_ACCESS_READ: u32 = 0x0001;
pub const NTFS_ACCESS_WRITE: u32 = 0x0002;
pub const NTFS_ACCESS_DELETE: u32 = 0x0004;
pub const NTFS_ACCESS_EXECUTE: u32 = 0x0008;
pub const NTFS_SID_EVERYONE: u64 = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AceKind {
    Allow,
    Deny,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NtfsAce {
    pub sid: u64,
    pub kind: AceKind,
    pub mask: u32,
}

#[derive(Debug, Clone)]
pub struct NtfsSecureAcl {
    pub mft_record_valid: bool,
    pub owner_sid: u64,
    pub dacl: Vec<NtfsAce>,
}

impl NtfsSecureAcl {
    /// Enforces explicit deny-before-allow over `$Secure` DACL entries.
    /// Never infers permission from `mft_record_valid` alone.
    pub fn check_access(&self, caller_sid: u64, requested: u32) -> Result<(), NtfsError> {
        if requested == 0 {
            return Ok(());
        }
        let mut allowed: u32 = 0;
        for ace in &self.dacl {
            if ace.sid != caller_sid && ace.sid != NTFS_SID_EVERYONE {
                continue;
            }
            if ace.kind == AceKind::Deny && (ace.mask & requested) != 0 {
                return Err(NtfsError::AccessDenied);
            }
        }
        for ace in &self.dacl {
            if ace.sid != caller_sid && ace.sid != NTFS_SID_EVERYONE {
                continue;
            }
            if ace.kind == AceKind::Allow {
                allowed |= ace.mask;
            }
        }
        if (allowed & requested) == requested {
            Ok(())
        } else {
            Err(NtfsError::AccessDenied)
        }
    }
}

// ============================================================================
// Cross-FS Bounded Streaming Transfer Plan (SHA-256 Readback + Source Safety)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferMode {
    Copy,
    Move,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferError {
    InvalidChunkSize,
    SizeExceeded,
    Overflow,
    ReadFailed,
    WriteFailed,
    ReadbackMismatch,
    SourceDeleteFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransferReport {
    pub bytes_transferred: u64,
    pub chunks: u64,
    pub sha256: [u8; 32],
    pub source_deleted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CrossFsTransferPlan {
    pub mode: TransferMode,
    pub total_bytes: u64,
    pub chunk_size: usize,
    pub max_bytes: u64,
}

impl CrossFsTransferPlan {
    pub fn new(
        mode: TransferMode,
        total_bytes: u64,
        chunk_size: usize,
        max_bytes: u64,
    ) -> Result<Self, TransferError> {
        if chunk_size == 0 {
            return Err(TransferError::InvalidChunkSize);
        }
        if total_bytes > max_bytes {
            return Err(TransferError::SizeExceeded);
        }
        Ok(Self { mode, total_bytes, chunk_size, max_bytes })
    }

    /// Execute a bounded streaming transfer with per-chunk SHA-256 readback verification.
    /// Source is strictly preserved on any read, write, or readback verification failure.
    pub fn execute<RS, WD, RD, DS>(
        &self,
        mut read_src: RS,
        mut write_dst: WD,
        mut read_dst: RD,
        mut delete_src: DS,
    ) -> Result<TransferReport, TransferError>
    where
        RS: FnMut(u64, usize) -> Option<Vec<u8>>,
        WD: FnMut(u64, &[u8]) -> bool,
        RD: FnMut(u64, usize) -> Option<Vec<u8>>,
        DS: FnMut() -> bool,
    {
        let mut offset: u64 = 0;
        let mut chunks: u64 = 0;
        let mut running = crate::crypto::sha256(b"hkos-xfs-transfer-v1");

        while offset < self.total_bytes {
            let rem = self.total_bytes - offset;
            let len = (rem.min(self.chunk_size as u64)) as usize;
            let src_buf = read_src(offset, len).ok_or(TransferError::ReadFailed)?;
            if src_buf.len() != len {
                return Err(TransferError::ReadFailed);
            }
            let src_hash = crate::crypto::sha256(&src_buf);

            if !write_dst(offset, &src_buf) {
                return Err(TransferError::WriteFailed);
            }

            let dst_buf = read_dst(offset, len).ok_or(TransferError::ReadbackMismatch)?;
            if dst_buf.len() != len {
                return Err(TransferError::ReadbackMismatch);
            }
            let dst_hash = crate::crypto::sha256(&dst_buf);
            if !crate::crypto::ct_eq(&src_hash, &dst_hash) {
                return Err(TransferError::ReadbackMismatch);
            }

            let mut chain = [0u8; 64];
            chain[..32].copy_from_slice(&running);
            chain[32..].copy_from_slice(&src_hash);
            running = crate::crypto::sha256(&chain);

            offset = offset.checked_add(len as u64).ok_or(TransferError::Overflow)?;
            chunks = chunks.checked_add(1).ok_or(TransferError::Overflow)?;
        }

        let source_deleted = match self.mode {
            TransferMode::Copy => false,
            TransferMode::Move => {
                if !delete_src() {
                    return Err(TransferError::SourceDeleteFailed);
                }
                true
            }
        };

        Ok(TransferReport {
            bytes_transferred: offset,
            chunks,
            sha256: running,
            source_deleted,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn jbd2_commit_revoke_and_idempotent_replay() {
        let mut j = Jbd2Journal::new();
        j.begin().unwrap();
        j.add_block(10, vec![1, 2, 3]).unwrap();
        j.add_block(20, vec![4, 5, 6]).unwrap();
        j.commit().unwrap();

        j.begin().unwrap();
        j.revoke_block(10).unwrap();
        j.add_block(30, vec![7, 8, 9]).unwrap();
        j.commit().unwrap();

        // Uncommitted tx must be skipped during replay.
        j.begin().unwrap();
        j.add_block(40, vec![9, 9, 9]).unwrap();
        j.flush_uncommitted().unwrap();

        let mut disk = BTreeMap::new();
        let n1 = j.replay(&mut disk).unwrap();
        assert_eq!(n1, 2);
        assert!(!disk.contains_key(&10));
        assert_eq!(disk.get(&20), Some(&vec![4, 5, 6]));
        assert_eq!(disk.get(&30), Some(&vec![7, 8, 9]));
        assert!(!disk.contains_key(&40));

        // Idempotency: replaying again yields identical disk state.
        let snapshot = disk.clone();
        let n2 = j.replay(&mut disk).unwrap();
        assert_eq!(n2, 2);
        assert_eq!(disk, snapshot);
    }

    #[test]
    fn jbd2_rejects_corrupt_checksum() {
        let mut j = Jbd2Journal::new();
        j.begin().unwrap();
        j.add_block(5, vec![0xAA, 0xBB]).unwrap();
        j.commit().unwrap();
        j.log[0].blocks.get_mut(&5).unwrap()[0] ^= 0xFF;

        let mut disk = BTreeMap::new();
        let err = j.replay(&mut disk).unwrap_err();
        assert!(matches!(err, Jbd2Error::CorruptChecksum { tx_id: 1, .. }));
        assert!(disk.is_empty());
    }

    #[test]
    fn ntfs_logfile_redo_undo_and_dirty_refusal() {
        let dirty = NtfsVolumeFlags { clean: false, hibernated: false, mounted_dirty: false };
        let mut dirty_log = NtfsLogFile::new(dirty);
        assert_eq!(dirty_log.append(1, 100, vec![1], vec![0]), Err(NtfsError::VolumeDirty));

        let hiber = NtfsVolumeFlags { clean: true, hibernated: true, mounted_dirty: false };
        let mut hiber_log = NtfsLogFile::new(hiber);
        assert_eq!(hiber_log.append(1, 100, vec![1], vec![0]), Err(NtfsError::VolumeHibernated));

        let clean = NtfsVolumeFlags { clean: true, hibernated: false, mounted_dirty: false };
        let mut log = NtfsLogFile::new(clean);
        let l1 = log.append(1, 100, vec![10], vec![0]).unwrap();
        let l2 = log.append(1, 100, vec![20], vec![10]).unwrap();
        assert!(l2 > l1);
        log.commit_tx(1).unwrap();

        // Uncommitted tx 2 modifies LCN 200 twice; reverse undo restores original [0xEE].
        log.append(2, 200, vec![0x11], vec![0xEE]).unwrap();
        log.append(2, 200, vec![0x22], vec![0x11]).unwrap();

        let mut vol = BTreeMap::new();
        vol.insert(200, vec![0x22]);
        let (redone, undone) = log.recover(&mut vol).unwrap();
        assert_eq!((redone, undone), (2, 2));
        assert_eq!(vol.get(&100), Some(&vec![20]));
        assert_eq!(vol.get(&200), Some(&vec![0xEE]));
    }

    #[test]
    fn ntfs_secure_acl_deny_before_allow_and_no_mft_inference() {
        let empty_acl = NtfsSecureAcl { mft_record_valid: true, owner_sid: 1000, dacl: vec![] };
        assert_eq!(empty_acl.check_access(1000, NTFS_ACCESS_READ), Err(NtfsError::AccessDenied));

        let acl = NtfsSecureAcl {
            mft_record_valid: true,
            owner_sid: 1000,
            dacl: vec![
                NtfsAce { sid: NTFS_SID_EVERYONE, kind: AceKind::Allow, mask: NTFS_ACCESS_READ | NTFS_ACCESS_WRITE },
                NtfsAce { sid: 42, kind: AceKind::Deny, mask: NTFS_ACCESS_WRITE },
            ],
        };
        assert_eq!(acl.check_access(42, NTFS_ACCESS_READ), Ok(()));
        assert_eq!(acl.check_access(42, NTFS_ACCESS_WRITE), Err(NtfsError::AccessDenied));
        assert_eq!(acl.check_access(99, NTFS_ACCESS_READ | NTFS_ACCESS_WRITE), Ok(()));
        assert_eq!(acl.check_access(99, NTFS_ACCESS_DELETE), Err(NtfsError::AccessDenied));
    }

    #[test]
    fn cross_fs_transfer_copy_and_move_with_sha256_readback() {
        use core::cell::RefCell;
        let src: Vec<u8> = (0..100u8).map(|i| i.wrapping_mul(7)).collect();
        let dst = RefCell::new(vec![0u8; src.len()]);
        let mut deleted = false;

        let copy_plan = CrossFsTransferPlan::new(TransferMode::Copy, src.len() as u64, 32, 1024).unwrap();
        let rep = copy_plan.execute(
            |off, len| Some(src[off as usize..off as usize + len].to_vec()),
            |off, data| { dst.borrow_mut()[off as usize..off as usize + data.len()].copy_from_slice(data); true },
            |off, len| Some(dst.borrow()[off as usize..off as usize + len].to_vec()),
            || { deleted = true; true },
        ).unwrap();
        assert_eq!(rep.bytes_transferred, 100);
        assert_eq!(rep.chunks, 4);
        assert!(!rep.source_deleted);
        assert!(!deleted);
        assert_eq!(*dst.borrow(), src);

        let dst2 = RefCell::new(vec![0u8; src.len()]);
        let move_plan = CrossFsTransferPlan::new(TransferMode::Move, src.len() as u64, 32, 1024).unwrap();
        let rep2 = move_plan.execute(
            |off, len| Some(src[off as usize..off as usize + len].to_vec()),
            |off, data| { dst2.borrow_mut()[off as usize..off as usize + data.len()].copy_from_slice(data); true },
            |off, len| Some(dst2.borrow()[off as usize..off as usize + len].to_vec()),
            || { deleted = true; true },
        ).unwrap();
        assert_eq!(rep2.sha256, rep.sha256);
        assert!(rep2.source_deleted);
        assert!(deleted);
        assert_eq!(*dst2.borrow(), src);
    }

    #[test]
    fn cross_fs_transfer_preserves_source_on_readback_or_write_failure() {
        use core::cell::RefCell;
        let src = vec![0x5Au8; 64];
        let dst = RefCell::new(vec![0u8; 64]);
        let mut deleted = false;

        let plan = CrossFsTransferPlan::new(TransferMode::Move, 64, 32, 128).unwrap();
        let err = plan.execute(
            |off, len| Some(src[off as usize..off as usize + len].to_vec()),
            |off, data| { dst.borrow_mut()[off as usize..off as usize + data.len()].copy_from_slice(data); true },
            |off, len| {
                let mut b = dst.borrow()[off as usize..off as usize + len].to_vec();
                if off == 32 { b[0] ^= 0xFF; }
                Some(b)
            },
            || { deleted = true; true },
        ).unwrap_err();
        assert_eq!(err, TransferError::ReadbackMismatch);
        assert!(!deleted);

        let err_w = plan.execute(
            |off, len| Some(src[off as usize..off as usize + len].to_vec()),
            |off, _| off == 0,
            |off, len| Some(src[off as usize..off as usize + len].to_vec()),
            || { deleted = true; true },
        ).unwrap_err();
        assert_eq!(err_w, TransferError::WriteFailed);
        assert!(!deleted);

        assert_eq!(CrossFsTransferPlan::new(TransferMode::Copy, 10, 0, 100), Err(TransferError::InvalidChunkSize));
        assert_eq!(CrossFsTransferPlan::new(TransferMode::Copy, 200, 32, 100), Err(TransferError::SizeExceeded));
    }

    #[test]
    fn jbd2_multi_tx_revoke_ordering_and_transfer_source_delete_failure() {
        // Block written in tx 1, revoked in tx 2, re-allocated and written in tx 3 -> tx 3 wins!
        let mut j = Jbd2Journal::new();
        j.begin().unwrap();
        j.add_block(7, vec![0x01]).unwrap();
        j.commit().unwrap();

        j.begin().unwrap();
        j.revoke_block(7).unwrap();
        j.commit().unwrap();

        j.begin().unwrap();
        j.add_block(7, vec![0x03]).unwrap();
        j.commit().unwrap();

        let mut disk = BTreeMap::new();
        assert_eq!(j.replay(&mut disk).unwrap(), 1);
        assert_eq!(disk.get(&7), Some(&vec![0x03]));

        // Zero-byte transfer and Move where delete_src fails returns SourceDeleteFailed.
        let zero = CrossFsTransferPlan::new(TransferMode::Copy, 0, 4096, 4096).unwrap();
        let zrep = zero.execute(|_, _| None, |_, _| false, |_, _| None, || false).unwrap();
        assert_eq!((zrep.bytes_transferred, zrep.chunks, zrep.source_deleted), (0, 0, false));

        let mv = CrossFsTransferPlan::new(TransferMode::Move, 4, 4, 16).unwrap();
        let err = mv.execute(
            |_, _| Some(vec![1, 2, 3, 4]),
            |_, _| true,
            |_, _| Some(vec![1, 2, 3, 4]),
            || false,
        ).unwrap_err();
        assert_eq!(err, TransferError::SourceDeleteFailed);
    }
}
