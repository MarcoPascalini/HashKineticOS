// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! HKFS2: an on-disk filesystem with inodes, a block bitmap, directories and a
//! metadata journal. Data uses ordered copy-on-write: file contents always go
//! to freshly allocated blocks, metadata changes are journaled, and blocks a
//! transaction frees are only reused after it commits. After a crash the volume
//! shows either the old or the new state of every committed transaction.
use alloc::{collections::{BTreeMap, BTreeSet}, string::String, sync::Arc, vec, vec::Vec};

#[path = "hkfs2_extended.rs"]
pub mod extended;
#[path = "hkfs2_snap.rs"]
pub mod snap;

pub const BS: usize = 4096;
pub type Block = [u8; BS];
pub trait BlockDev {
    fn blocks(&self) -> u64;
    fn read(&mut self, blk: u64, buf: &mut Block) -> bool;
    fn write(&mut self, blk: u64, buf: &Block) -> bool;
    fn flush(&mut self) -> bool { true }
}

/// Translate a 4 KiB filesystem block into a bounded 512-byte sector range.
/// Reject truncated partitions and arithmetic overflow before any device I/O.
pub fn partition_block_lba(first: u64, blocks: u64, block: u64, device_sectors: u64) -> Option<u64> {
    if block >= blocks || first.checked_add(blocks.checked_mul(8)?)? > device_sectors { return None; }
    first.checked_add(block.checked_mul(8)?)
}

#[cfg(test)]
#[test]
fn partition_block_bounds() {
    assert_eq!(partition_block_lba(2048, 2, 1, 2064), Some(2056));
    assert_eq!(partition_block_lba(2048, 2, 2, 2064), None);
    assert_eq!(partition_block_lba(2048, 2, 0, 2063), None);
    assert_eq!(partition_block_lba(u64::MAX, 1, 0, u64::MAX), None);
    assert_eq!(partition_block_lba(0, u64::MAX, 0, u64::MAX), None);
}

const MAGIC: &[u8; 8] = b"HKFS2\0\0\x01";
const JMAGIC: &[u8; 4] = b"HKJ1";
const INODE_SIZE: usize = 128;
const IPB: usize = BS / INODE_SIZE;
const DIRECT: usize = 12;
const PTRS: usize = BS / 4;
pub const ROOT: u32 = 1;
pub const KIND_FILE: u16 = 1; pub const KIND_DIR: u16 = 2;
pub const SWAP_PATH: &str = "/.hkos-swap";

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Error { Io, NoSpace, NotFound, Exists, NotDir, IsDir, Corrupt, TooLarge, Invalid }
pub type R<T> = Result<T, Error>;

fn g32(b: &[u8], o: usize) -> u32 { u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) }
fn g64(b: &[u8], o: usize) -> u64 { u64::from_le_bytes(b[o..o + 8].try_into().unwrap()) }
fn p32(b: &mut [u8], o: usize, v: u32) { b[o..o + 4].copy_from_slice(&v.to_le_bytes()) }
fn p64(b: &mut [u8], o: usize, v: u64) { b[o..o + 8].copy_from_slice(&v.to_le_bytes()) }

#[derive(Clone, Copy, Debug)]
struct Super { total: u64, jstart: u64, jlen: u64, bmstart: u64, bmblocks: u64, istart: u64, iblocks: u64, dstart: u64, icount: u32 }
impl Super {
    fn encode(&self) -> Block {
        let mut b = [0u8; BS]; b[..8].copy_from_slice(MAGIC);
        for (i, v) in [self.total, self.jstart, self.jlen, self.bmstart, self.bmblocks, self.istart, self.iblocks, self.dstart, self.icount as u64].iter().enumerate() { p64(&mut b, 8 + i * 8, *v); }
        let c = super::storage::crc32(&b[..80]); p32(&mut b, 80, c); b
    }
    fn decode(b: &Block) -> Option<Super> {
        if &b[..8] != MAGIC || super::storage::crc32(&b[..80]) != g32(b, 80) { return None; }
        let v = |i: usize| g64(b, 8 + i * 8);
        if v(8) > u32::MAX as u64 { return None; }
        Some(Super { total: v(0), jstart: v(1), jlen: v(2), bmstart: v(3), bmblocks: v(4), istart: v(5), iblocks: v(6), dstart: v(7), icount: v(8) as u32 })
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Inode { pub kind: u16, pub size: u64, pub mtime: u64, pub mode: u16, pub uid: u32, pub gid: u32, direct: [u32; DIRECT], ind: u32, dind: u32 }
impl Inode {
    fn decode(b: &[u8]) -> Inode {
        let mut d = [0u32; DIRECT]; for (i, x) in d.iter_mut().enumerate() { *x = g32(b, 24 + i * 4); }
        Inode { kind: u16::from_le_bytes([b[0], b[1]]), size: g64(b, 8), mtime: g64(b, 16), mode: u16::from_le_bytes([b[80], b[81]]), uid: g32(b, 84), gid: g32(b, 88), direct: d, ind: g32(b, 72), dind: g32(b, 76) }
    }
    fn encode(&self, b: &mut [u8]) {
        b.fill(0); b[0..2].copy_from_slice(&self.kind.to_le_bytes()); p64(b, 8, self.size); p64(b, 16, self.mtime);
        for (i, x) in self.direct.iter().enumerate() { p32(b, 24 + i * 4, *x); } p32(b, 72, self.ind); p32(b, 76, self.dind);
        b[80..82].copy_from_slice(&self.mode.to_le_bytes()); p32(b, 84, self.uid); p32(b, 88, self.gid);
    }
}

#[derive(Default, Debug)]
pub struct FsckReport {
    pub inodes: u64,
    pub blocks: u64,
    /// Allocated inodes not reachable from the root; no destructive repair is attempted.
    pub warnings: u64,
    pub errors: Vec<String>,
}
impl FsckReport {
    pub fn ok(&self) -> bool { self.errors.is_empty() }
}

const CLEAN_BITMAP_CACHE: usize = 32;
const PAGE_BITS: u64 = BS as u64 * 8;
fn page_free(sb: &Super, index: u64, page: &Block) -> u64 {
    let base = index * PAGE_BITS;
    let lo = sb.dstart.saturating_sub(base).min(PAGE_BITS);
    let hi = sb.total.saturating_sub(base).min(PAGE_BITS);
    if lo >= hi { return 0; }
    let mut free = 0;
    for (i, &byte) in page.iter().enumerate() {
        let start = i as u64 * 8;
        if start >= hi { break; }
        if start + 8 <= lo { continue; }
        if start >= lo && start + 8 <= hi { free += byte.count_zeros() as u64; }
        else { for bit in lo.max(start)..hi.min(start + 8) { if byte & (1 << (bit - start)) == 0 { free += 1; } } }
    }
    free
}
fn scan_free<D: BlockDev>(dev: &mut D, sb: &Super) -> R<u64> {
    let mut free = 0;
    let mut page = [0; BS];
    for i in 0..sb.bmblocks {
        if !dev.read(sb.bmstart + i, &mut page) { return Err(Error::Io); }
        free += page_free(sb, i, &page);
    }
    Ok(free)
}

pub struct Fs<D: BlockDev> {
    pub dev: D, sb: Super, bitmap: BTreeMap<u64, Arc<Block>>,
    overlay: BTreeMap<u64, Block>, pending_free: BTreeSet<u64>, alloc_hint: u64,
    swap_blocks: Vec<u64>,
    retry_commit: bool,
    dirty_bitmap: BTreeSet<u64>,
    free_count: u64,
}

/// Structural v1 ceiling: inode pointers are 32-bit block numbers.
pub const V1_ADDRESSABLE_BLOCKS: u64 = u32::MAX as u64;

/// Calculate the existing v1 layout without touching media. This is also used
/// to validate capacity before formatting.
fn plan_layout(total: u64) -> R<Super> {
    if total < 64 { return Err(Error::NoSpace); }
    if total > V1_ADDRESSABLE_BLOCKS { return Err(Error::TooLarge); }
    let jlen = (total / 64).clamp(16, 1024);
    let bmblocks = total.div_ceil(PAGE_BITS);
    let icount = ((total / 4).max(64).min(1 << 20)) as u32;
    let iblocks = (icount as u64).div_ceil(IPB as u64);
    let sb = Super { total, jstart: 1, jlen, bmstart: 1 + jlen, bmblocks, istart: 1 + jlen + bmblocks, iblocks, dstart: 1 + jlen + bmblocks + iblocks, icount };
    if sb.dstart + 8 > total { return Err(Error::NoSpace); }
    Ok(sb)
}

/// Reject unsupported capacity before issuing any destructive format writes.
pub fn check_format_capacity(blocks: u64) -> R<()> {
    if blocks < 64 { return Err(Error::NoSpace); }
    plan_layout(blocks)?;
    Ok(())
}

/// Capacity-only planning for a future pooled extent allocator. No media I/O.
/// Each member is a distinct physical failure domain, not a partition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolMember { pub device_id: u128, pub usable_blocks: u64 }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolCapacity { pub raw_blocks: u128, pub mirrored_blocks: u128 }
pub fn plan_pool(members: &[PoolMember]) -> R<PoolCapacity> {
    let mut ids = BTreeSet::new();
    let mut total = 0u128;
    let mut largest = 0u128;
    for member in members {
        if member.device_id == 0 || member.usable_blocks == 0 || !ids.insert(member.device_id) { return Err(Error::Invalid); }
        let n = u128::from(member.usable_blocks);
        total = total.checked_add(n).ok_or(Error::TooLarge)?;
        largest = largest.max(n);
    }
    if members.is_empty() { return Err(Error::Invalid); }
    Ok(PoolCapacity { raw_blocks: total, mirrored_blocks: (total / 2).min(total - largest) })
}

#[cfg(test)]
#[test]
fn pool_capacity_mixed_sizes() {
    let m = |device_id, usable_blocks| PoolMember { device_id, usable_blocks };
    assert_eq!(plan_pool(&[m(1, 100), m(2, 20), m(3, 30)]).unwrap(), PoolCapacity { raw_blocks: 150, mirrored_blocks: 50 });
    assert_eq!(plan_pool(&[m(1, 100)]).unwrap().mirrored_blocks, 0);
    assert_eq!(plan_pool(&[m(1, 100), m(1, 100)]), Err(Error::Invalid));
    assert_eq!(check_format_capacity(V1_ADDRESSABLE_BLOCKS + 1), Err(Error::TooLarge));
}

/// Generate one allocation page without iterating over individual disk blocks.
fn initial_bitmap_page(page: u64, data_start: u64, total: u64) -> Block {
    let mut out = [0u8; BS];
    let base = page * BS as u64 * 8;
    for (i, byte) in out.iter_mut().enumerate() {
        let first = base + i as u64 * 8;
        let reserved = data_start.saturating_sub(first).min(8) as u32;
        let valid = total.saturating_sub(first).min(8) as u32;
        *byte = (((1u16 << reserved) - 1) | (0xffu16 & !((1u16 << valid) - 1))) as u8;
    }
    out
}

#[cfg(test)]
#[test]
fn initial_bitmap_page_boundaries() {
    let span = BS as u64 * 8;
    let first = initial_bitmap_page(0, 13, span + 3);
    assert_eq!(&first[..3], &[255, 31, 0]);
    let last = initial_bitmap_page(1, 13, span + 3);
    assert_eq!(last[0], 248);
    assert!(last[1..].iter().all(|&b| b == 255));
    assert!(initial_bitmap_page(0, span, span * 2).iter().all(|&b| b == 255));
}

pub fn format<D: BlockDev>(dev: D) -> R<Fs<D>> {
    let total = dev.blocks();
    check_format_capacity(total)?;
    format_layout(dev, plan_layout(total)?)
}

fn format_layout<D: BlockDev>(mut dev: D, sb: Super) -> R<Fs<D>> {
    let total = sb.total;
    let bmblocks = sb.bmblocks;
    let zero = [0u8; BS];
    let root_blk = sb.istart + ROOT as u64 / IPB as u64;
    let root_off = (ROOT as usize % IPB) * INODE_SIZE;
    let root = Inode { kind: KIND_DIR, ..Default::default() };
    // Initialize journal and inode areas once (writing ROOT inode before publishing superblock block 0
    // so the formatted volume becomes valid atomically when block 0 is flushed).
    for b in (1..sb.bmstart).chain(sb.istart..sb.dstart) {
        if b == root_blk {
            let mut iblk = [0u8; BS];
            root.encode(&mut iblk[root_off..root_off + INODE_SIZE]);
            if !dev.write(b, &iblk) { return Err(Error::Io); }
        } else if !dev.write(b, &zero) {
            return Err(Error::Io);
        }
    }
    let bitmap = BTreeMap::new();
    for i in 0..bmblocks as usize {
        let page = initial_bitmap_page(i as u64, sb.dstart, total);
        if !dev.write(sb.bmstart + i as u64, &page) { return Err(Error::Io); }
    }
    if !dev.flush() || !dev.write(0, &sb.encode()) || !dev.flush() { return Err(Error::Io); }
    let free_count = sb.total - sb.dstart;
    Ok(Fs { dev, sb, bitmap, free_count, overlay: BTreeMap::new(), pending_free: BTreeSet::new(), alloc_hint: sb.dstart, swap_blocks: Vec::new(), retry_commit: false, dirty_bitmap: BTreeSet::new() })
}

pub fn is_hkfs2<D: BlockDev>(dev: &mut D) -> bool { let mut b = [0u8; BS]; dev.read(0, &mut b) && Super::decode(&b).is_some() }

fn validate_layout(sb: &Super, blocks: u64) -> R<()> {
    validate_structural_layout(sb, blocks)
}

fn validate_structural_layout(sb: &Super, blocks: u64) -> R<()> {
    if sb.total < 64 || sb.total > blocks || sb.total > V1_ADDRESSABLE_BLOCKS
        || sb.jstart != 1 || !(16..=1024).contains(&sb.jlen)
        || sb.bmstart != 1 + sb.jlen || sb.bmblocks != sb.total.div_ceil((BS * 8) as u64)
        || sb.istart != sb.bmstart + sb.bmblocks || !(64..=1 << 20).contains(&sb.icount)
        || sb.iblocks != (sb.icount as u64).div_ceil(IPB as u64)
        || sb.dstart != sb.istart + sb.iblocks || sb.dstart >= sb.total
        { return Err(Error::Corrupt); }
    Ok(())
}

/// Open only a clean, structurally bounded volume. Never replay a journal.
pub fn mount_clean_readonly<D: BlockDev>(mut dev: D) -> R<Fs<D>> {
    let mut b = [0; BS];
    if !dev.read(0, &mut b) { return Err(Error::Io); }
    let sb = Super::decode(&b).ok_or(Error::Corrupt)?;
    validate_layout(&sb, dev.blocks())?;
    if !dev.read(sb.jstart, &mut b) { return Err(Error::Io); }
    if b.iter().any(|&v| v != 0) { return Err(Error::Corrupt); }
    let bitmap = BTreeMap::new();
    let free_count = scan_free(&mut dev, &sb)?;
    let mut fs = Fs { dev, sb, bitmap, free_count, overlay: BTreeMap::new(), pending_free: BTreeSet::new(), alloc_hint: sb.dstart, swap_blocks: Vec::new(), retry_commit: false, dirty_bitmap: BTreeSet::new() };
    if fs.inode(ROOT)?.kind != KIND_DIR { return Err(Error::Corrupt); }
    Ok(fs)
}

pub fn mount<D: BlockDev>(dev: D) -> R<(Fs<D>, bool)> {
    mount_with_validation(dev, validate_layout)
}

fn mount_with_validation<D: BlockDev>(mut dev: D, validate: fn(&Super, u64) -> R<()>) -> R<(Fs<D>, bool)> {
    let mut b = [0u8; BS];
    if !dev.read(0, &mut b) { return Err(Error::Io); }
    let sb = Super::decode(&b).ok_or(Error::Corrupt)?;
    validate(&sb, dev.blocks())?;
    // Journal replay.
    let mut replayed = false;
    let mut h = [0u8; BS];
    if !dev.read(sb.jstart, &mut h) { return Err(Error::Io); }
    if h.iter().any(|&v| v != 0) {
        if &h[..4] != JMAGIC { return Err(Error::Corrupt); }
        let n = g32(&h, 4) as usize;
        if n == 0 || n >= sb.jlen as usize || n > (BS - 16) / 8 { return Err(Error::Corrupt); }
        let mut targets = BTreeSet::new();
        let mut blocks = Vec::with_capacity(n);
        let mut crc_in = Vec::with_capacity(n * BS + 16 + n * 8);
        crc_in.extend_from_slice(&h[..8]);
        crc_in.extend_from_slice(&h[16..16 + n * 8]);
        // Validate every target before issuing any home write.
        for i in 0..n {
            let home = g64(&h, 16 + i * 8);
            if home < sb.bmstart || home >= sb.dstart || !targets.insert(home) { return Err(Error::Corrupt); }
            let mut d = [0u8; BS];
            if !dev.read(sb.jstart + 1 + i as u64, &mut d) { return Err(Error::Io); }
            crc_in.extend_from_slice(&d); blocks.push((home, d));
        }
        if super::storage::crc32(&crc_in) != g32(&h, 8) { return Err(Error::Corrupt); }
        for (home, d) in &blocks { if !dev.write(*home, d) { return Err(Error::Io); } }
        if !dev.flush() || !dev.write(sb.jstart, &[0u8; BS]) || !dev.flush() { return Err(Error::Io); }
        replayed = true;
    }
    let bitmap = BTreeMap::new();
    let free_count = scan_free(&mut dev, &sb)?;
    let mut fs = Fs { dev, sb, bitmap, free_count, overlay: BTreeMap::new(), pending_free: BTreeSet::new(), alloc_hint: sb.dstart, swap_blocks: Vec::new(), retry_commit: false, dirty_bitmap: BTreeSet::new() };
    if fs.inode(ROOT)?.kind != KIND_DIR { return Err(Error::Corrupt); }
    Ok((fs, replayed))
}

impl<D: BlockDev> Fs<D> {
    /// Revalidate the clean journal and unchanged superblock before a retained
    /// read-only mount is used. External concurrent writers are unsupported.
    pub fn check_clean_readonly(&mut self) -> R<()> {
        let mut block = [0u8; BS];
        if !self.dev.read(0, &mut block) { return Err(Error::Io); }
        let current = Super::decode(&block).ok_or(Error::Corrupt)?;
        if current.encode() != self.sb.encode() { return Err(Error::Corrupt); }
        if !self.dev.read(self.sb.jstart, &mut block) { return Err(Error::Io); }
        if block.iter().any(|&v| v != 0) { return Err(Error::Corrupt); }
        Ok(())
    }
    /// Roll back a failed staged operation; COW data never overwrites live data.
    /// A failed commit must be retried unchanged before any new mutation.
    pub fn edit<T>(&mut self, operation: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        if self.retry_commit { return Err(Error::Io); }
        let saved = (self.bitmap.clone(), self.overlay.clone(), self.pending_free.clone(), self.alloc_hint, self.dirty_bitmap.clone(), self.free_count);
        let result = operation(self).and_then(|value| { self.check_journal_budget()?; Ok(value) });
        if result.is_err() { (self.bitmap, self.overlay, self.pending_free, self.alloc_hint, self.dirty_bitmap, self.free_count) = saved; }
        result
    }
    /// Conservative union of metadata homes, including deferred frees.
    /// Reject before journal or pointer-block writes; staged edits roll back.
    fn check_journal_budget(&self) -> R<()> { self.check_journal_home(None) }
    fn check_journal_home(&self, extra: Option<u64>) -> R<()> { self.check_journal_homes(extra.into_iter()) }
    fn check_journal_homes(&self, extra: impl Iterator<Item = u64>) -> R<()> {
        let limit = (self.sb.jlen.saturating_sub(1) as usize).min((BS - 16) / 8);
        let mut homes = BTreeSet::new();
        for home in self.overlay.keys().copied().filter(|&b| b < self.sb.dstart)
            .chain(self.dirty_bitmap.iter().map(|&p| self.sb.bmstart + p))
            .chain(self.pending_free.iter().map(|&b| self.sb.bmstart + b / PAGE_BITS))
            .chain(extra) {
            homes.insert(home);
            if homes.len() > limit { return Err(Error::TooLarge); }
        }
        Ok(())
    }
    fn read_meta(&mut self, blk: u64) -> R<Block> {
        if let Some(b) = self.overlay.get(&blk) { return Ok(*b); }
        let mut b = [0u8; BS]; if self.dev.read(blk, &mut b) { Ok(b) } else { Err(Error::Io) }
    }
    pub fn inode(&mut self, ino: u32) -> R<Inode> {
        if ino == 0 || ino >= self.sb.icount { return Err(Error::Invalid); }
        let blk = self.sb.istart + ino as u64 / IPB as u64; let off = (ino as usize % IPB) * INODE_SIZE;
        let b = self.read_meta(blk)?; Ok(Inode::decode(&b[off..off + INODE_SIZE]))
    }
    fn put_inode(&mut self, ino: u32, i: &Inode) -> R<()> {
        if self.retry_commit { return Err(Error::Io); }
        let blk = self.sb.istart + ino as u64 / IPB as u64; let off = (ino as usize % IPB) * INODE_SIZE;
        self.check_journal_home(Some(blk))?;
        let mut b = self.read_meta(blk)?; i.encode(&mut b[off..off + INODE_SIZE]); self.overlay.insert(blk, b); Ok(())
    }
    fn alloc_inode(&mut self) -> R<u32> {
        for ino in 2..self.sb.icount { if self.inode(ino)?.kind == 0 { return Ok(ino); } }
        Err(Error::NoSpace)
    }
    fn trim_bitmap(&mut self, limit: usize) {
        while self.bitmap.len().saturating_sub(self.dirty_bitmap.len()) > limit {
            let victim = self.bitmap.keys().find(|k| !self.dirty_bitmap.contains(*k)).copied();
            match victim { Some(k) => { self.bitmap.remove(&k); }, None => break }
        }
    }
    fn bitmap_page(&mut self, index: u64) -> R<&Block> {
        if index >= self.sb.bmblocks { return Err(Error::Corrupt); }
        if !self.bitmap.contains_key(&index) {
            if self.dirty_bitmap.contains(&index) { return Err(Error::Corrupt); }
            let mut page = [0; BS];
            if !self.dev.read(self.sb.bmstart + index, &mut page) { return Err(Error::Io); }
            self.trim_bitmap(CLEAN_BITMAP_CACHE - 1);
            self.bitmap.insert(index, Arc::new(page));
        }
        Ok(self.bitmap.get(&index).ok_or(Error::Corrupt)?.as_ref())
    }
    fn bitmap_byte(&mut self, b: u64) -> R<u8> {
        if b >= self.sb.total { return Err(Error::Corrupt); }
        Ok(self.bitmap_page(b / PAGE_BITS)?[((b / 8) % BS as u64) as usize])
    }
    fn used(&mut self, b: u64) -> R<bool> { Ok(self.bitmap_byte(b)? & (1 << (b % 8)) != 0) }
    fn set(&mut self, b: u64, v: bool) -> R<()> {
        if self.used(b)? == v { return Ok(()); }
        let index = b / PAGE_BITS;
        if !self.dirty_bitmap.contains(&index) { self.check_journal_home(Some(self.sb.bmstart + index))?; }
        self.dirty_bitmap.insert(index);
        if b >= self.sb.dstart && b < self.sb.total {
            if v { self.free_count -= 1; } else { self.free_count += 1; }
        }
        let m = 1u8 << (b % 8);
        let byte = ((b / 8) % BS as u64) as usize;
        let page = Arc::make_mut(self.bitmap.get_mut(&index).ok_or(Error::Corrupt)?);
        if v { page[byte] |= m; } else { page[byte] &= !m; }
        Ok(())
    }
    fn alloc_block(&mut self) -> R<u64> {
        if self.retry_commit { return Err(Error::Io); }
        let (s, e) = (self.sb.dstart, self.sb.total);
        let mut b = self.alloc_hint.max(s);
        // Scan at most one revolution; skip fully allocated bytes without
        // visiting each bit. Never skip beyond the wrap or scan budget.
        let mut remaining = e - s;
        while remaining != 0 {
            if b >= e { b = s; }
            if self.bitmap_byte(b)? == 0xff {
                let skip = (8 - b % 8).min(e - b).min(remaining);
                b += skip;
                remaining -= skip;
                continue;
            }
            if !self.used(b)? && !self.pending_free.contains(&b) { self.set(b, true)?; self.alloc_hint = b + 1; return Ok(b); }
            b += 1;
            remaining -= 1;
        }
        Err(Error::NoSpace)
    }
    /// (used, total) data blocks.
    pub fn usage(&self) -> (u64, u64) { let t = self.sb.total.saturating_sub(self.sb.dstart); (t.saturating_sub(self.free_blocks()), t) }
    pub fn free_blocks(&self) -> u64 { self.free_count }

    fn block_list(&mut self, i: &Inode) -> R<Vec<u64>> {
        let n = (i.size as usize).div_ceil(BS);
        if n > DIRECT + PTRS + PTRS * PTRS { return Err(Error::Corrupt); }
        let mut v: Vec<u64> = i.direct.iter().take(n.min(DIRECT)).map(|&x| x as u64).collect();
        let read_ptrs = |fs: &mut Self, blk: u32| -> R<Vec<u32>> { let b = fs.read_meta(blk as u64)?; Ok((0..PTRS).map(|k| g32(&b, k * 4)).collect()) };
        if n > DIRECT { for p in read_ptrs(self, i.ind)?.into_iter().take(n - DIRECT) { v.push(p as u64); } }
        if n > DIRECT + PTRS {
            let mut left = n - DIRECT - PTRS;
            for l1 in read_ptrs(self, i.dind)? { if left == 0 { break; } for p in read_ptrs(self, l1)?.into_iter().take(left) { v.push(p as u64); left -= 1; } }
        }
        if v.iter().any(|&b| b < self.sb.dstart || b >= self.sb.total) { return Err(Error::Corrupt); }
        Ok(v)
    }
    /// Resolve a single data block without materializing the entire extent list.
    fn file_block_at(&mut self, i: &Inode, page: u64) -> R<u64> {
        let count = i.size.div_ceil(BS as u64);
        if count > (DIRECT + PTRS + PTRS * PTRS) as u64 || page >= count { return Err(Error::Corrupt); }
        let page = page as usize;
        let valid = |b: u64, start: u64, end: u64| -> R<u64> {
            if b < start || b >= end { Err(Error::Corrupt) } else { Ok(b) }
        };
        let (start, end) = (self.sb.dstart, self.sb.total);
        let block = if page < DIRECT { i.direct[page] as u64 }
        else if page < DIRECT + PTRS {
            let ptr = self.read_meta(valid(i.ind as u64, start, end)?)?;
            g32(&ptr, (page - DIRECT) * 4) as u64
        } else {
            let index = page - DIRECT - PTRS;
            let top = self.read_meta(valid(i.dind as u64, start, end)?)?;
            let leaf = self.read_meta(valid(g32(&top, (index / PTRS) * 4) as u64, start, end)?)?;
            g32(&leaf, (index % PTRS) * 4) as u64
        };
        valid(block, start, end)
    }
    fn release(&mut self, i: &Inode) -> R<()> {
        if self.retry_commit { return Err(Error::Io); }
        let n = (i.size as usize).div_ceil(BS);
        let mut all = self.block_list(i)?;
        if n > DIRECT { all.push(i.ind as u64); }
        if n > DIRECT + PTRS { let b = self.read_meta(i.dind as u64)?; let l1n = (n - DIRECT - PTRS).div_ceil(PTRS); for k in 0..l1n { all.push(g32(&b, k * 4) as u64); } all.push(i.dind as u64); }
        // Validate the entire release before publishing any deferred frees.
        let mut pages = BTreeSet::new();
        for &b in &all {
            if b < self.sb.dstart || b >= self.sb.total { return Err(Error::Corrupt); }
            pages.insert(self.sb.bmstart + b / PAGE_BITS);
        }
        self.check_journal_homes(pages.into_iter())?;
        for b in all { self.pending_free.insert(b); }
        Ok(())
    }
    pub fn read_file(&mut self, ino: u32) -> R<Vec<u8>> {
        let i = self.inode(ino)?; if i.kind == 0 { return Err(Error::NotFound); }
        let blocks = self.block_list(&i)?;
        let mut out = Vec::with_capacity(i.size as usize);
        for b in blocks { let mut d = [0u8; BS]; if !self.dev.read(b, &mut d) { return Err(Error::Io); } out.extend_from_slice(&d); }
        out.truncate(i.size as usize); Ok(out)
    }
    /// Replace an inode's contents (copy-on-write: old blocks freed at commit).
    fn set_contents(&mut self, ino: u32, kind: u16, data: &[u8], mtime: u64) -> R<()> {
        let mut offset = 0;
        self.set_contents_stream(ino, kind, data.len(), mtime, |out| {
            out.copy_from_slice(&data[offset..offset + out.len()]);
            offset += out.len(); Ok(())
        })
    }
    /// Fill one block at a time; caller must use edit for rollback on failure.
    fn set_contents_stream(&mut self, ino: u32, kind: u16, size: usize, mtime: u64,
        mut fill: impl FnMut(&mut [u8]) -> R<()>) -> R<()> {
        let n = size.div_ceil(BS);
        if n > DIRECT + PTRS + PTRS * PTRS { return Err(Error::TooLarge); }
        let old = self.inode(ino)?; if old.kind != 0 { self.release(&old)?; }
        let mut blocks = Vec::with_capacity(n);
        for k in 0..n {
            let b = self.alloc_block()?; let mut d = [0u8; BS];
            let count = (size - k * BS).min(BS);
            fill(&mut d[..count])?;
            if !self.dev.write(b, &d) { return Err(Error::Io); } blocks.push(b as u32);
        }
        let mut i = Inode { kind, size: size as u64, mtime,
            mode: if old.mode == 0 { if kind == KIND_DIR { 0o755 } else { 0o644 } } else { old.mode },
            uid: if old.kind == 0 { 1000 } else { old.uid }, gid: if old.kind == 0 { 1000 } else { old.gid }, ..Default::default() };
        for (k, b) in blocks.iter().take(DIRECT).enumerate() { i.direct[k] = *b; }
        let ptr_block = |fs: &mut Self, ptrs: &[u32]| -> R<u32> { let b = fs.alloc_block()?; let mut d = [0u8; BS]; for (k, p) in ptrs.iter().enumerate() { p32(&mut d, k * 4, *p); } fs.overlay.insert(b, d); Ok(b as u32) };
        if n > DIRECT { let end = n.min(DIRECT + PTRS); i.ind = ptr_block(self, &blocks[DIRECT..end])?; }
        if n > DIRECT + PTRS {
            let mut l1 = Vec::new();
            for ch in blocks[DIRECT + PTRS..].chunks(PTRS) { l1.push(ptr_block(self, ch)?); }
            i.dind = ptr_block(self, &l1)?;
        }
        self.put_inode(ino, &i)
    }

    /// Allocate swap data blocks without a temporary buffer or zeroing stale
    /// contents. The volatile slot map prevents any stale block from being read.
    fn preallocate_swap(&mut self, ino: u32, slots: u64) -> R<()> {
        let n = slots.checked_mul(2).ok_or(Error::TooLarge)? as usize;
        if n > DIRECT + PTRS + PTRS * PTRS { return Err(Error::TooLarge); }
        let old = self.inode(ino)?; if old.kind != 0 { self.release(&old)?; }
        let mut blocks = Vec::with_capacity(n);
        for _ in 0..n { blocks.push(self.alloc_block()? as u32); }
        let mut i = Inode { kind: KIND_FILE, size: (n * BS) as u64, mtime: 0, ..Default::default() };
        for (k, b) in blocks.iter().take(DIRECT).enumerate() { i.direct[k] = *b; }
        let ptr_block = |fs: &mut Self, ptrs: &[u32]| -> R<u32> {
            let b = fs.alloc_block()?; let mut d = [0u8; BS];
            for (k, p) in ptrs.iter().enumerate() { p32(&mut d, k * 4, *p); }
            fs.overlay.insert(b, d); Ok(b as u32)
        };
        if n > DIRECT { let end = n.min(DIRECT + PTRS); i.ind = ptr_block(self, &blocks[DIRECT..end])?; }
        if n > DIRECT + PTRS {
            let mut l1 = Vec::new();
            for ch in blocks[DIRECT + PTRS..].chunks(PTRS) { l1.push(ptr_block(self, ch)?); }
            i.dind = ptr_block(self, &l1)?;
        }
        self.put_inode(ino, &i)
    }

    pub fn list(&mut self, dir: u32) -> R<Vec<(String, u32, u16)>> {
        let i = self.inode(dir)?; if i.kind != KIND_DIR { return Err(Error::NotDir); }
        let d = self.read_file(dir)?; let mut out = Vec::new(); let mut p = 0;
        while p + 7 <= d.len() {
            let ino = g32(&d, p); let kind = u16::from_le_bytes([d[p + 4], d[p + 5]]); let l = d[p + 6] as usize;
            let name = String::from_utf8(d.get(p + 7..p + 7 + l).ok_or(Error::Corrupt)?.to_vec()).map_err(|_| Error::Corrupt)?;
            out.push((name, ino, kind)); p += 7 + l;
        }
        if p != d.len() { return Err(Error::Corrupt); }
        Ok(out)
    }
    fn write_dir(&mut self, dir: u32, ents: &[(String, u32, u16)], mtime: u64) -> R<()> {
        let mut d = Vec::new();
        for (n, ino, k) in ents { d.extend_from_slice(&ino.to_le_bytes()); d.extend_from_slice(&k.to_le_bytes()); d.push(n.len() as u8); d.extend_from_slice(n.as_bytes()); }
        self.set_contents(dir, KIND_DIR, &d, mtime)
    }
    pub fn lookup(&mut self, path: &str) -> R<u32> {
        let mut cur = ROOT;
        for part in path.split('/').filter(|s| !s.is_empty()) {
            cur = self.list(cur)?.into_iter().find(|e| e.0 == part).map(|e| e.1).ok_or(Error::NotFound)?;
        }
        Ok(cur)
    }
    fn split(path: &str) -> R<(&str, &str)> {
        let p = path.trim_end_matches('/'); let (a, b) = p.rsplit_once('/').ok_or(Error::Invalid)?;
        if b.is_empty() || b.len() > 255 { return Err(Error::Invalid); } Ok((if a.is_empty() { "/" } else { a }, b))
    }
    fn create(&mut self, path: &str, kind: u16, mtime: u64) -> R<u32> {
        let (parent, name) = Self::split(path)?;
        let pi = self.lookup(parent)?; let mut ents = self.list(pi)?;
        if let Some(e) = ents.iter().find(|e| e.0 == name) { return if e.2 == kind { Ok(e.1) } else { Err(Error::Exists) }; }
        let ino = self.alloc_inode()?;
        self.set_contents(ino, kind, &[], mtime)?;
        ents.push((name.into(), ino, kind)); self.write_dir(pi, &ents, mtime)?; Ok(ino)
    }
    pub fn set_metadata(&mut self, ino: u32, mode: u16, uid: u32, gid: u32) -> R<()> {
        // Zero previously meant legacy metadata, so explicitly mark new metadata as present.
        // Retain the VFS hard-link/symlink flags as well as permission bits.
        let mut i = self.inode(ino)?; i.mode = (mode & 0o140777) | 0o020000; i.uid = uid; i.gid = gid; self.put_inode(ino, &i)
    }
    pub fn set_metadata_with_mtime(&mut self, ino: u32, mode: u16, uid: u32, gid: u32, mtime: u64) -> R<()> {
        let mut i = self.inode(ino)?;
        i.mode = (mode & 0o140777) | 0o020000;
        i.uid = uid;
        i.gid = gid;
        i.mtime = mtime;
        self.put_inode(ino, &i)
    }
    pub fn read_path(&mut self, path: &str) -> R<Vec<u8>> { let i = self.lookup(path)?; self.read_file(i) }
    pub fn list_path(&mut self, path: &str) -> R<Vec<(String, u32, u16)>> { let i = self.lookup(path)?; self.list(i) }
    pub fn mkdir(&mut self, path: &str, mtime: u64) -> R<u32> { self.create(path, KIND_DIR, mtime) }
    pub fn write_file(&mut self, path: &str, data: &[u8], mtime: u64) -> R<u32> {
        let ino = self.create(path, KIND_FILE, mtime)?; self.set_contents(ino, KIND_FILE, data, mtime)?; Ok(ino)
    }
    /// Stage a streamed replacement with rollback on source or allocation failure.
    /// The caller must commit explicitly. The source must not reenter this filesystem.
    pub fn write_file_stream(&mut self, path: &str, size: usize, mtime: u64,
        fill: impl FnMut(&mut [u8]) -> R<()>) -> R<u32> {
        self.edit(|fs| {
            let ino = fs.create(path, KIND_FILE, mtime)?;
            fs.set_contents_stream(ino, KIND_FILE, size, mtime, fill)?;
            Ok(ino)
        })
    }
    /// Copy a persisted file to another path with one block of data memory.
    /// The callback can cancel before metadata publication; callers must keep
    /// the source generation stable for the duration of this operation.
    pub fn copy_file_stream(&mut self, source: u32, path: &str, mtime: u64,
        mut progress: impl FnMut(usize, usize) -> bool) -> R<u32> {
        self.edit(|fs| {
            let source_inode = fs.inode(source)?;
            if source_inode.kind != KIND_FILE { return Err(Error::Invalid); }
            let size = usize::try_from(source_inode.size).map_err(|_| Error::TooLarge)?;
            let count = size.div_ceil(BS);
            if count > DIRECT + PTRS + PTRS * PTRS { return Err(Error::TooLarge); }
            if count > DIRECT {
                let indirect = source_inode.ind as u64;
                if indirect < fs.sb.dstart || indirect >= fs.sb.total || !fs.used(indirect)? {
                    return Err(Error::Corrupt);
                }
            }
            if count > DIRECT + PTRS {
                let double = source_inode.dind as u64;
                if double < fs.sb.dstart || double >= fs.sb.total || !fs.used(double)? {
                    return Err(Error::Corrupt);
                }
                let top = fs.read_meta(double)?;
                let levels = (count - DIRECT - PTRS).div_ceil(PTRS);
                for index in 0..levels {
                    let block = g32(&top, index * 4) as u64;
                    if block < fs.sb.dstart || block >= fs.sb.total || !fs.used(block)? {
                        return Err(Error::Corrupt);
                    }
                }
            }
            for page in 0..count {
                let block = fs.file_block_at(&source_inode, page as u64)?;
                if !fs.used(block)? { return Err(Error::Corrupt); }
            }

            let (parent, _) = Self::split(path)?;
            let mut current = String::new();
            for part in parent.split('/').filter(|part| !part.is_empty()) {
                current.push('/');
                current.push_str(part);
                match fs.lookup(&current) {
                    Ok(ino) if fs.inode(ino)?.kind == KIND_DIR => {}
                    Ok(_) => return Err(Error::NotDir),
                    Err(Error::NotFound) => { fs.mkdir(&current, mtime)?; }
                    Err(error) => return Err(error),
                }
            }
            let ino = fs.create(path, KIND_FILE, mtime)?;
            if ino == source { return Err(Error::Invalid); }
            let old = fs.inode(ino)?;
            if old.kind != 0 { fs.release(&old)?; }

            let mut blocks = Vec::with_capacity(count);
            for index in 0..count {
                let source_block = fs.file_block_at(&source_inode, index as u64)?;
                let mut data = [0u8; BS];
                if !fs.dev.read(source_block, &mut data) { return Err(Error::Io); }
                let block = fs.alloc_block()?;
                if !fs.dev.write(block, &data) { return Err(Error::Io); }
                let mut verified = [0u8; BS];
                if !fs.dev.read(block, &mut verified) || verified != data { return Err(Error::Io); }
                blocks.push(block as u32);
                let copied = (index + 1).saturating_mul(BS).min(size);
                if !progress(copied, size) { return Err(Error::Io); }
            }

            let mut inode = Inode {
                kind: KIND_FILE,
                size: size as u64,
                mtime,
                mode: if old.mode == 0 { 0o644 } else { old.mode },
                uid: if old.kind == 0 { 1000 } else { old.uid },
                gid: if old.kind == 0 { 1000 } else { old.gid },
                ..Default::default()
            };
            for (index, block) in blocks.iter().take(DIRECT).enumerate() {
                inode.direct[index] = *block;
            }
            let pointer_block = |fs: &mut Self, pointers: &[u32]| -> R<u32> {
                let block = fs.alloc_block()?;
                let mut data = [0u8; BS];
                for (index, pointer) in pointers.iter().enumerate() {
                    p32(&mut data, index * 4, *pointer);
                }
                fs.overlay.insert(block, data);
                Ok(block as u32)
            };
            if count > DIRECT {
                let end = count.min(DIRECT + PTRS);
                inode.ind = pointer_block(fs, &blocks[DIRECT..end])?;
            }
            if count > DIRECT + PTRS {
                let mut level = Vec::new();
                for chunk in blocks[DIRECT + PTRS..].chunks(PTRS) {
                    level.push(pointer_block(fs, chunk)?);
                }
                inode.dind = pointer_block(fs, &level)?;
            }
            fs.put_inode(ino, &inode)?;
            Ok(ino)
        })
    }
    pub fn remove(&mut self, path: &str, mtime: u64) -> R<()> {
        let (parent, name) = Self::split(path)?;
        let pi = self.lookup(parent)?; let mut ents = self.list(pi)?;
        let pos = ents.iter().position(|e| e.0 == name).ok_or(Error::NotFound)?;
        let (_, ino, kind) = ents.remove(pos);
        if kind == KIND_DIR { for (n, _, _) in self.list(ino)? { let child = alloc::format!("{}/{}", path.trim_end_matches('/'), n); self.remove(&child, mtime)?; } }
        let i = self.inode(ino)?; self.release(&i)?; self.put_inode(ino, &Inode::default())?;
        self.write_dir(pi, &ents, mtime)
    }
    /// Atomically move an entry to an unused path within this filesystem.
    pub fn rename_path(&mut self, source: &str, destination: &str, mtime: u64) -> R<()> {
        self.move_path(source, destination, mtime, false)
    }
    /// Atomically replace an existing regular file with another file.
    pub fn replace_file_path(&mut self, source: &str, destination: &str, mtime: u64) -> R<()> {
        self.move_path(source, destination, mtime, true)
    }
    fn move_path(&mut self, source: &str, destination: &str, mtime: u64, replace_file: bool) -> R<()> {
        self.edit(|fs| {
            if source.trim_end_matches('/') == destination.trim_end_matches('/') { return Ok(()); }
            let (source_parent, source_name) = Self::split(source)?;
            let (destination_parent, destination_name) = Self::split(destination)?;
            let source_parent_ino = fs.lookup(source_parent)?;
            let destination_parent_ino = fs.lookup(destination_parent)?;
            let mut source_entries = fs.list(source_parent_ino)?;
            let source_index = source_entries.iter().position(|entry| entry.0 == source_name)
                .ok_or(Error::NotFound)?;
            let entry = source_entries[source_index].clone();
            let source_inode = fs.inode(entry.1)?;
            if source_inode.kind != entry.2 { return Err(Error::Corrupt); }
            if replace_file && source_inode.kind != KIND_FILE { return Err(Error::Invalid); }
            let source_path = source.trim_end_matches('/');
            let destination_parent_path = destination_parent.trim_end_matches('/');
            if entry.2 == KIND_DIR
                && (destination_parent_path == source_path
                    || destination_parent_path.strip_prefix(source_path)
                        .is_some_and(|suffix| suffix.starts_with('/'))) {
                return Err(Error::Invalid);
            }
            let destination_entry = match fs.lookup(destination) {
                Ok(ino) if replace_file => {
                    let inode = fs.inode(ino)?;
                    if inode.kind != KIND_FILE { return Err(Error::IsDir); }
                    Some((ino, inode))
                }
                Ok(_) => return Err(Error::Exists),
                Err(Error::NotFound) => None,
                Err(error) => return Err(error),
            };
            if source_parent_ino == destination_parent_ino {
                source_entries.remove(source_index);
                if let Some((destination_ino, destination_inode)) = destination_entry {
                    let destination_index = source_entries.iter().position(|entry| entry.0 == destination_name)
                        .ok_or(Error::Corrupt)?;
                    source_entries.remove(destination_index);
                    fs.release(&destination_inode)?;
                    fs.put_inode(destination_ino, &Inode::default())?;
                }
                source_entries.push((String::from(destination_name), entry.1, entry.2));
                fs.write_dir(source_parent_ino, &source_entries, mtime)?;
            } else {
                source_entries.remove(source_index);
                let mut destination_entries = fs.list(destination_parent_ino)?;
                if let Some((destination_ino, destination_inode)) = destination_entry {
                    let destination_index = destination_entries.iter().position(|entry| entry.0 == destination_name)
                        .ok_or(Error::Corrupt)?;
                    destination_entries.remove(destination_index);
                    fs.release(&destination_inode)?;
                    fs.put_inode(destination_ino, &Inode::default())?;
                }
                destination_entries.push((String::from(destination_name), entry.1, entry.2));
                fs.write_dir(source_parent_ino, &source_entries, mtime)?;
                fs.write_dir(destination_parent_ino, &destination_entries, mtime)?;
            }
            Ok(())
        })
    }

    /// Create or reopen the preallocated, non-journaled swap file. Swap data is
    /// deliberately outside the metadata WAL: its ownership map is rebuilt empty
    /// at boot, and overwriting a stale slot cannot damage files or directories.
    pub fn swap_init(&mut self, requested_slots: u64) -> R<u64> {
        let ino = match self.lookup(SWAP_PATH) {
            Ok(ino) => ino,
            Err(Error::NotFound) => {
                let slots = requested_slots.min(self.free_blocks() / 6);
                if slots < 64 { return Err(Error::NoSpace); }
                let ino = self.create(SWAP_PATH, KIND_FILE, 0)?;
                self.preallocate_swap(ino, slots)?;
                self.commit()?;
                ino
            }
            Err(e) => return Err(e),
        };
        let inode = self.inode(ino)?;
        if inode.kind != KIND_FILE || inode.size % (BS as u64 * 2) != 0 { return Err(Error::Corrupt); }
        self.swap_blocks = self.block_list(&inode)?;
        if self.swap_blocks.len() < 128 { return Err(Error::Corrupt); }
        Ok((self.swap_blocks.len() / 2) as u64)
    }
    pub fn swap_slots(&self) -> u64 { (self.swap_blocks.len() / 2) as u64 }
    pub fn swap_read(&mut self, slot: u64, data: &mut [u8]) -> R<()> {
        if data.len() != BS * 2 || slot >= self.swap_slots() { return Err(Error::Invalid); }
        for half in 0..2 {
            let blk = self.swap_blocks[slot as usize * 2 + half];
            let mut b = [0u8; BS];
            if !self.dev.read(blk, &mut b) { return Err(Error::Io); }
            data[half * BS..(half + 1) * BS].copy_from_slice(&b);
        }
        Ok(())
    }
    pub fn swap_write(&mut self, slot: u64, data: &[u8]) -> R<()> {
        if data.len() != BS * 2 || slot >= self.swap_slots() { return Err(Error::Invalid); }
        for half in 0..2 {
            let blk = self.swap_blocks[slot as usize * 2 + half];
            let mut b = [0u8; BS]; b.copy_from_slice(&data[half * BS..(half + 1) * BS]);
            if !self.dev.write(blk, &b) { return Err(Error::Io); }
        }
        if self.dev.flush() { Ok(()) } else { Err(Error::Io) }
    }

    /// Atomically publish everything changed since the last commit.
    pub fn commit(&mut self) -> R<()> {
        let result = self.commit_pending();
        self.retry_commit = result.is_err();
        result
    }
    fn commit_pending(&mut self) -> R<()> {
        self.check_journal_budget()?;
        // Apply frees, then add dirty bitmap blocks to the transaction.
        let freed: Vec<u64> = self.pending_free.iter().copied().collect();
        for b in freed { self.set(b, false)?; }
        for &page in &self.dirty_bitmap {
            let blk = self.sb.bmstart + page; let d = **self.bitmap.get(&page).ok_or(Error::Corrupt)?;
            let mut cur = [0u8; BS];
            if self.overlay.contains_key(&blk) || !self.dev.read(blk, &mut cur) || cur != d { self.overlay.insert(blk, d); }
        }
        // Pointer blocks live in the data area: write them in place (they are new, so ordered like data).
        let data_blocks: Vec<u64> = self.overlay.keys().copied().filter(|&b| b >= self.sb.dstart).collect();
        for b in data_blocks { let d = self.overlay[&b]; if !self.dev.write(b, &d) { return Err(Error::Io); } }
        if self.overlay.is_empty() { self.pending_free.clear(); self.dirty_bitmap.clear(); self.trim_bitmap(CLEAN_BITMAP_CACHE); return Ok(()); }
        let meta: Vec<(u64, Block)> = self.overlay.iter().filter(|(b, _)| **b < self.sb.dstart).map(|(b, d)| (*b, *d)).collect();
        if meta.is_empty() { if !self.dev.flush() { return Err(Error::Io); } self.overlay.clear(); self.pending_free.clear(); self.dirty_bitmap.clear(); self.trim_bitmap(CLEAN_BITMAP_CACHE); return Ok(()); }
        if meta.len() + 1 > self.sb.jlen as usize || 16 + meta.len() * 8 > BS { return Err(Error::TooLarge); }
        if !self.dev.flush() { return Err(Error::Io); }
        let mut h = [0u8; BS]; h[..4].copy_from_slice(JMAGIC); p32(&mut h, 4, meta.len() as u32);
        let mut crc_in = Vec::with_capacity(meta.len() * (BS + 8) + 8);
        for (k, (home, d)) in meta.iter().enumerate() { p64(&mut h, 16 + k * 8, *home); if !self.dev.write(self.sb.jstart + 1 + k as u64, d) { return Err(Error::Io); } }
        crc_in.extend_from_slice(&h[..8]); crc_in.extend_from_slice(&h[16..16 + meta.len() * 8]); for (_, d) in &meta { crc_in.extend_from_slice(d); }
        let c = super::storage::crc32(&crc_in); p32(&mut h, 8, c);
        if !self.dev.flush() || !self.dev.write(self.sb.jstart, &h) || !self.dev.flush() { return Err(Error::Io); } // commit point
        for (home, d) in &meta { if !self.dev.write(*home, d) { return Err(Error::Io); } }
        if !self.dev.flush() || !self.dev.write(self.sb.jstart, &[0u8; BS]) || !self.dev.flush() { return Err(Error::Io); }
        self.overlay.clear(); self.pending_free.clear(); self.dirty_bitmap.clear(); self.trim_bitmap(CLEAN_BITMAP_CACHE); Ok(())
    }
    /// Walk directory metadata without reading any file contents.
    pub fn walk_meta(&mut self, dir: u32, prefix: &str, out: &mut Vec<(String, u16, u32, u64)>) -> R<()> {
        for (n, ino, k) in self.list(dir)? {
            let p = alloc::format!("{}/{}", prefix, n);
            if p == SWAP_PATH { continue; }
            let size = self.inode(ino)?.size;
            out.push((p.clone(), k, ino, size));
            if k == KIND_DIR { self.walk_meta(ino, &p, out)?; }
        }
        Ok(())
    }
    /// Read one file block without allocating or reading the rest of the file.
    pub fn read_file_page(&mut self, ino: u32, page: u64) -> R<Vec<u8>> {
        let i = self.inode(ino)?;
        if i.kind != KIND_FILE { return Err(Error::Invalid); }
        let start = page.checked_mul(BS as u64).ok_or(Error::Invalid)?;
        if start >= i.size { return Ok(Vec::new()); }
        let b = self.file_block_at(&i, page)?;
        let mut d = [0u8; BS]; if !self.dev.read(b, &mut d) { return Err(Error::Io); }
        let n = ((i.size - start) as usize).min(BS);
        Ok(d[..n].to_vec())
    }
    /// Read-only consistency check. `fsck` never repairs or writes the volume.
    pub fn fsck(&mut self) -> FsckReport {
        let mut r = FsckReport::default();
        if self.sb.total > self.dev.blocks() || self.sb.dstart >= self.sb.total {
            r.errors.push("invalid volume geometry".into()); return r;
        }
        let mut reachable = BTreeSet::new(); reachable.insert(ROOT);
        let mut referenced = BTreeSet::new();
        let mut dirs = vec![ROOT];
        while let Some(ino) = dirs.pop() {
            let entries = match self.list(ino) { Ok(v) => v, Err(e) => { r.errors.push(alloc::format!("inode {}: unreadable directory: {:?}", ino, e)); continue; } };
            for (name, child, kind) in entries {
                r.inodes += 1;
                if child == 0 || child >= self.sb.icount { r.errors.push(alloc::format!("{}: child inode {} out of range", name, child)); continue; }
                if !reachable.insert(child) { r.errors.push(alloc::format!("inode {}: linked more than once", child)); }
                let inode = match self.inode(child) { Ok(i) => i, Err(e) => { r.errors.push(alloc::format!("inode {}: {:?}", child, e)); continue; } };
                if inode.kind != kind { r.errors.push(alloc::format!("inode {}: directory kind mismatch", child)); }
                if kind == KIND_DIR { dirs.push(child); }
                let blocks = match self.block_list(&inode) { Ok(b) => b, Err(e) => { r.errors.push(alloc::format!("inode {}: bad block map: {:?}", child, e)); continue; } };
                let mut all = blocks.clone();
                let n = (inode.size as usize).div_ceil(BS);
                if n > DIRECT { all.push(inode.ind as u64); }
                if n > DIRECT + PTRS {
                    all.push(inode.dind as u64);
                    if let Ok(ptrs) = self.read_meta(inode.dind as u64) {
                        for k in 0..(n - DIRECT - PTRS).div_ceil(PTRS) { all.push(g32(&ptrs, k * 4) as u64); }
                    }
                }
                for b in all {
                    r.blocks += 1;
                    if b < self.sb.dstart || b >= self.sb.total { r.errors.push(alloc::format!("inode {}: block {} out of range", child, b)); continue; }
                    if !referenced.insert(b) { r.errors.push(alloc::format!("block {}: referenced more than once", b)); }
                    match self.used(b) { Ok(false) => r.errors.push(alloc::format!("block {}: allocated to inode {} but marked free", b, child)), Err(e) => r.errors.push(alloc::format!("block {}: bitmap read failed: {:?}", b, e)), _ => {} }
                }
            }
        }
        for ino in 2..self.sb.icount {
            if self.inode(ino).map(|i| i.kind != 0).unwrap_or(false) && !reachable.contains(&ino) {
                r.warnings += 1;
            }
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    #[derive(Clone)]
    struct Mem { b: Vec<Block>, budget: Option<usize> }
    impl BlockDev for Mem {
        fn blocks(&self) -> u64 { self.b.len() as u64 }
        fn read(&mut self, blk: u64, buf: &mut Block) -> bool { buf.copy_from_slice(&self.b[blk as usize]); true }
        fn write(&mut self, blk: u64, buf: &Block) -> bool {
            if let Some(n) = &mut self.budget { if *n == 0 { return true; } *n -= 1; } // writes after the "power cut" are lost
            self.b[blk as usize] = *buf; true
        }
    }
    fn dev(n: usize) -> Mem { Mem { b: vec![[0u8; BS]; n], budget: None } }

    #[test] fn page_lookup_direct_and_indirect_boundaries() {
        let mut fs = format(dev(2048)).unwrap();
        let size = (DIRECT + PTRS + 2) * BS - 7;
        let mut offset = 0usize;
        let ino = fs.write_file_stream("/pages", size, 1, |out| {
            for b in out { *b = ((offset / BS) % 251) as u8; offset += 1; }
            Ok(())
        }).unwrap();
        fs.commit().unwrap();
        let (mut fs, _) = mount(fs.dev).unwrap();
        for page in [0, DIRECT-1, DIRECT, DIRECT+PTRS-1, DIRECT+PTRS, DIRECT+PTRS+1] {
            let data = fs.read_file_page(ino, page as u64).unwrap();
            assert_eq!(data.len(), (size - page * BS).min(BS));
            assert!(data.iter().all(|&b| b == (page % 251) as u8));
        }
        assert!(fs.read_file_page(ino, (DIRECT+PTRS+2) as u64).unwrap().is_empty());
    }

    #[test] fn clean_readonly_mount_never_replays() {
        let mut fs = format(dev(256)).unwrap();
        fs.write_file("/public", b"hello", 1).unwrap(); fs.commit().unwrap();
        let mut image = fs.dev.clone();
        let mut ro = mount_clean_readonly(image.clone()).unwrap();
        assert_eq!(ro.read_path("/public").unwrap(), b"hello");
        assert_eq!(ro.dev.b, image.b);
        image.b[1][0] = 1;
        assert!(mount_clean_readonly(image).is_err());
    }

    #[test] fn retained_readonly_mount_rejects_dirty_journal_and_changed_superblock() {
        let fs = format(dev(256)).unwrap();
        let mut ro = mount_clean_readonly(fs.dev).unwrap();
        assert_eq!(ro.check_clean_readonly(), Ok(()));
        ro.dev.b[1][0] = 1;
        assert_eq!(ro.check_clean_readonly(), Err(Error::Corrupt));
        ro.dev.b[1][0] = 0;
        let mut changed = ro.sb;
        changed.total -= 1;
        ro.dev.b[0] = changed.encode();
        assert_eq!(ro.check_clean_readonly(), Err(Error::Corrupt));
    }

    #[test] fn writable_mount_refuses_malformed_journal() {
        let mut fs = format(dev(256)).unwrap();
        fs.dev.b[1][0] = 1;
        assert!(matches!(mount(fs.dev), Err(Error::Corrupt)));
    }
    #[test] fn writable_mount_refuses_journal_self_target() {
        let mut fs = format(dev(256)).unwrap();
        let mut h = [0; BS]; h[..4].copy_from_slice(JMAGIC);
        p32(&mut h, 4, 1); p64(&mut h, 16, 1);
        let mut crc = Vec::new(); crc.extend_from_slice(&h[..8]);
        crc.extend_from_slice(&h[16..24]); crc.extend_from_slice(&fs.dev.b[2]);
        p32(&mut h, 8, super::super::storage::crc32(&crc));
        fs.dev.b[1] = h;
        assert!(matches!(mount(fs.dev), Err(Error::Corrupt)));
    }
    #[test] fn writable_mount_refuses_invalid_layout() {
        let mut fs = format(dev(256)).unwrap();
        fs.sb.bmstart = 1; fs.dev.b[0] = fs.sb.encode();
        assert!(matches!(mount(fs.dev), Err(Error::Corrupt)));
    }

    struct Failing { inner: Mem, fail_at: Option<usize>, events: usize }
    impl Failing {
        fn event(&mut self) -> bool { let n = self.events; self.events += 1; self.fail_at != Some(n) }
    }
    impl BlockDev for Failing {
        fn blocks(&self) -> u64 { self.inner.blocks() }
        fn read(&mut self, b: u64, out: &mut Block) -> bool { self.inner.read(b, out) }
        fn write(&mut self, b: u64, data: &Block) -> bool { self.event() && self.inner.write(b, data) }
        fn flush(&mut self) -> bool { self.event() }
    }
    #[test] fn every_reported_commit_failure_retains_intent_for_retry() {
        let mut base = format(dev(2048)).unwrap();
        base.write_file("/f", b"old", 1).unwrap(); base.commit().unwrap();
        let snapshot = base.dev.clone();
        let mut covered = 0;
        for cut in 0..1000 {
            let device = Failing { inner: snapshot.clone(), fail_at: None, events: 0 };
            let (mut fs, _) = mount(device).unwrap();
            let data = vec![0x73; BS * 20]; // include ordered indirect-pointer blocks
            fs.edit(|fs| fs.write_file("/f", &data, 2)).unwrap();
            fs.dev.events = 0; fs.dev.fail_at = Some(cut);
            if fs.commit().is_ok() { break; }
            covered += 1;
            assert!(!fs.overlay.is_empty());
            let retained = fs.overlay.clone(); let bitmap = fs.bitmap.clone();
            assert_eq!(fs.write_file("/forbidden", b"x", 3), Err(Error::Io));
            assert_eq!(fs.overlay, retained); assert_eq!(fs.bitmap, bitmap);
            fs.dev.fail_at = None;
            fs.commit().unwrap();
            assert!(fs.overlay.is_empty()); assert!(fs.pending_free.is_empty());
            let (mut after, _) = mount(fs.dev.inner).unwrap();
            assert_eq!(after.read_path("/f").unwrap(), data);
            assert_eq!(after.lookup("/forbidden"), Err(Error::NotFound));
            assert!(after.fsck().ok());
        }
        assert!(covered >= 10, "must cover pointer, journal, home and flush failures");
    }
    #[test] fn streamed_write_and_source_failure() {
        let mut fs = format(dev(256)).unwrap();
        let size = BS * 3 + 17;
        let mut offset = 0usize;
        fs.write_file_stream("/stream", size, 1, |out| {
            for b in out { *b = (offset % 251) as u8; offset += 1; } Ok(())
        }).unwrap();
        fs.commit().unwrap();
        let expected: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
        assert_eq!(fs.read_path("/stream").unwrap(), expected);
        let free = fs.free_blocks(); let mut calls = 0;
        assert_eq!(fs.write_file_stream("/stream", size, 2, |out| {
            calls += 1; if calls == 2 { return Err(Error::Io); } out.fill(42); Ok(())
        }), Err(Error::Io));
        assert_eq!(fs.free_blocks(), free);
        fs.commit().unwrap();
        let (mut after, _) = mount(fs.dev).unwrap();
        assert_eq!(after.read_path("/stream").unwrap(), expected);
        assert!(after.fsck().ok());
    }
    #[test] fn persisted_file_copy_uses_bounded_pages_and_cancels_atomically() {
        let mut fs = format(dev(4096)).unwrap();
        let expected: Vec<u8> = (0..(BS * (DIRECT + PTRS + 3) + 17)).map(|i| (i % 251) as u8).collect();
        let source = fs.write_file("/source", &expected, 1).unwrap();
        fs.write_file("/destination", b"old target", 1).unwrap();
        fs.commit().unwrap();
        let mut reported = 0;
        fs.copy_file_stream(source, "/destination", 2, |copied, total| {
            assert_eq!(total, expected.len());
            reported = copied;
            true
        }).unwrap();
        assert_eq!(reported, expected.len());
        fs.commit().unwrap();
        assert_eq!(fs.read_path("/source").unwrap(), expected);
        assert_eq!(fs.read_path("/destination").unwrap(), expected);
        let free = fs.free_blocks();
        assert_eq!(fs.copy_file_stream(source, "/destination", 3, |_, _| false), Err(Error::Io));
        assert_eq!(fs.free_blocks(), free);
        assert_eq!(fs.read_path("/destination").unwrap(), expected);
        fs.commit().unwrap();
        let (mut after, _) = mount(fs.dev).unwrap();
        assert_eq!(after.read_path("/source").unwrap(), expected);
        assert_eq!(after.read_path("/destination").unwrap(), expected);
        assert!(after.fsck().ok());
    }
    #[test] fn directory_rename_is_transactional_and_refuses_cycles_or_replacement() {
        let mut fs = format(dev(256)).unwrap();
        fs.mkdir("/a", 1).unwrap();
        fs.mkdir("/b", 1).unwrap();
        fs.mkdir("/a/stage", 1).unwrap();
        fs.mkdir("/a/stage/nested", 1).unwrap();
        fs.write_file("/a/stage/nested/data", b"payload", 1).unwrap();
        fs.write_file("/b/occupied", b"keep", 1).unwrap();
        fs.commit().unwrap();

        fs.rename_path("/a/stage", "/b/published", 2).unwrap();
        assert_eq!(fs.lookup("/a/stage"), Err(Error::NotFound));
        assert_eq!(fs.read_path("/b/published/nested/data").unwrap(), b"payload");
        assert_eq!(fs.rename_path("/b/published", "/b/published/nested/loop", 3), Err(Error::Invalid));
        assert_eq!(fs.rename_path("/b/published/nested", "/b/occupied", 3), Err(Error::Exists));
        assert_eq!(fs.read_path("/b/published/nested/data").unwrap(), b"payload");
        assert_eq!(fs.read_path("/b/occupied").unwrap(), b"keep");
        fs.write_file("/a/no-replace", b"stay", 3).unwrap();
        assert_eq!(fs.rename_path("/a/no-replace", "/b/occupied", 3), Err(Error::Exists));
        assert_eq!(fs.read_path("/a/no-replace").unwrap(), b"stay");
        fs.write_file("/a/replacement", b"new", 3).unwrap();
        fs.replace_file_path("/a/replacement", "/b/occupied", 4).unwrap();
        assert_eq!(fs.lookup("/a/replacement"), Err(Error::NotFound));
        assert_eq!(fs.read_path("/b/occupied").unwrap(), b"new");
        fs.write_file("/a/same-parent-old", b"old", 4).unwrap();
        fs.write_file("/a/same-parent-new", b"replacement", 4).unwrap();
        fs.replace_file_path("/a/same-parent-new", "/a/same-parent-old", 5).unwrap();
        assert_eq!(fs.lookup("/a/same-parent-new"), Err(Error::NotFound));
        assert_eq!(fs.read_path("/a/same-parent-old").unwrap(), b"replacement");
        fs.commit().unwrap();

        let (mut after, _) = mount(fs.dev).unwrap();
        assert_eq!(after.lookup("/a/stage"), Err(Error::NotFound));
        assert_eq!(after.read_path("/b/published/nested/data").unwrap(), b"payload");
        assert_eq!(after.read_path("/b/occupied").unwrap(), b"new");
        assert_eq!(after.read_path("/a/same-parent-old").unwrap(), b"replacement");
        assert!(after.fsck().ok());
    }
    #[test] fn failed_staged_edit_restores_overlay_bitmap_and_contents() {
        let mut fs = format(dev(128)).unwrap();
        fs.write_file("/f", b"preserved", 1).unwrap(); fs.commit().unwrap();
        let free = fs.free_blocks();
        assert_eq!(fs.edit(|fs| fs.write_file("/f", &vec![7; BS * 200], 2)), Err(Error::NoSpace));
        assert_eq!(fs.free_blocks(), free); assert!(fs.overlay.is_empty());
        fs.commit().unwrap(); let (mut after, _) = mount(fs.dev).unwrap();
        assert_eq!(after.read_path("/f").unwrap(), b"preserved"); assert!(after.fsck().ok());
    }
    #[test] fn allocation_scan_wraps_and_skips_full_bytes() {
        let mut fs = format(dev(128)).unwrap();
        let start = fs.sb.dstart;
        let end = fs.sb.total;
        for b in start..end { fs.set(b, true).unwrap(); }
        fs.set(start, false).unwrap();
        fs.alloc_hint = end - 3;
        assert_eq!(fs.alloc_block(), Ok(start));
        assert_eq!(fs.alloc_block(), Err(Error::NoSpace));
        fs.set(end - 1, false).unwrap();
        assert_eq!(fs.alloc_block(), Ok(end - 1));
    }
    #[test] fn cached_free_count_matches_bitmap_after_commit_and_remount() {
        let mut fs = format(dev(4096)).unwrap();
        fs.write_file("/count", b"data", 1).unwrap();
        assert_eq!(fs.free_blocks(), (fs.sb.dstart..fs.sb.total).filter(|&b| !fs.used(b).unwrap()).count() as u64);
        fs.commit().unwrap();
        assert_eq!(fs.free_blocks(), (fs.sb.dstart..fs.sb.total).filter(|&b| !fs.used(b).unwrap()).count() as u64);
        let (mut fs, _) = mount(fs.dev).unwrap();
        assert_eq!(fs.free_blocks(), (fs.sb.dstart..fs.sb.total).filter(|&b| !fs.used(b).unwrap()).count() as u64);
    }
    #[test] fn sparse_bitmap_cache_retains_dirty_pages() {
        struct Sparse { blocks: u64, data: BTreeMap<u64, Block>, fail: bool }
        impl BlockDev for Sparse {
            fn blocks(&self) -> u64 { self.blocks }
            fn read(&mut self, b: u64, out: &mut Block) -> bool {
                if self.fail || b >= self.blocks { return false; }
                *out = self.data.get(&b).copied().unwrap_or([0; BS]); true
            }
            fn write(&mut self, b: u64, data: &Block) -> bool {
                if b >= self.blocks { return false; }
                self.data.insert(b, *data); true
            }
        }
        let mut fs = format(Sparse { blocks: PAGE_BITS * 40, data: BTreeMap::new(), fail: false }).unwrap();
        let b = fs.sb.dstart;
        fs.set(b, true).unwrap();
        for i in 1..40 { fs.bitmap_page(i).unwrap(); }
        assert!(fs.bitmap.len() <= CLEAN_BITMAP_CACHE + 1);
        assert!(fs.dirty_bitmap.contains(&0));
        assert!(fs.used(b).unwrap());
        fs.dev.fail = true;
        let missing = (1..40).find(|i| !fs.bitmap.contains_key(i)).unwrap();
        assert_eq!(fs.bitmap_page(missing), Err(Error::Io));
        fs.dev.fail = false;
        fs.commit().unwrap();
        assert!(fs.bitmap.len() <= CLEAN_BITMAP_CACHE);
        let (mut fs, _) = mount(fs.dev).unwrap();
        assert!(fs.used(b).unwrap());
    }
    #[test] fn bitmap_snapshot_shares_unchanged_pages() {
        let mut fs = format(dev(4096)).unwrap();
        fs.bitmap_page(0).unwrap();
        let snapshot = fs.bitmap.clone();
        assert!(Arc::ptr_eq(&snapshot[&0], &fs.bitmap[&0]));
        let result: R<()> = fs.edit(|f| {
            f.alloc_block()?;
            assert!(!Arc::ptr_eq(&snapshot[&0], &f.bitmap[&0]));
            Err(Error::Invalid)
        });
        assert_eq!(result, Err(Error::Invalid));
        assert!(Arc::ptr_eq(&snapshot[&0], &fs.bitmap[&0]));
    }
    #[test] fn dirty_bitmap_tracks_changes_and_rollback() {
        let mut fs = format(dev(4096)).unwrap();
        let before = fs.free_blocks();
        let slow = (fs.sb.dstart..fs.sb.total).filter(|&b| !fs.used(b).unwrap()).count() as u64;
        assert_eq!(before, slow);
        assert!(fs.dirty_bitmap.is_empty());
        let result: R<()> = fs.edit(|f| { f.alloc_block()?; Err(Error::Invalid) });
        assert_eq!(result, Err(Error::Invalid));
        assert!(fs.dirty_bitmap.is_empty());
        assert_eq!(fs.free_blocks(), before);
        fs.write_file("/dirty", b"data", 1).unwrap();
        assert!(!fs.dirty_bitmap.is_empty());
        fs.commit().unwrap();
        assert!(fs.dirty_bitmap.is_empty());
        let (mut fs, _) = mount(fs.dev).unwrap();
        assert_eq!(fs.read_path("/dirty").unwrap(), b"data");
    }
    #[test] fn allocation_budget_rejects_before_mutation() {
        let mut fs = format(dev(4096)).unwrap();
        fs.sb.jlen = 2;
        fs.overlay.insert(fs.sb.istart, [0; BS]);
        let before = fs.free_count;
        let hint = fs.alloc_hint;
        assert_eq!(fs.alloc_block(), Err(Error::TooLarge));
        assert_eq!(fs.free_count, before);
        assert_eq!(fs.alloc_hint, hint);
        assert!(fs.dirty_bitmap.is_empty());
    }
    #[test] fn staged_journal_budget_rejects_and_restores() {
        let mut fs = format(dev(4096)).unwrap();
        fs.sb.jlen = 2;
        let start = fs.sb.istart;
        let result = fs.edit(|f| {
            f.overlay.insert(start, [0; BS]);
            f.overlay.insert(start + 1, [0; BS]);
            Ok(())
        });
        assert_eq!(result, Err(Error::TooLarge));
        assert!(fs.overlay.is_empty());
        assert!(!fs.retry_commit);
    }
    #[test] fn oversized_commit_keeps_pending_metadata() {
        let mut fs = format(dev(4096)).unwrap();
        fs.sb.jlen = 2; // exercise the preflight failure with a deliberately tight journal
        for b in fs.sb.istart..fs.sb.istart + fs.sb.jlen { fs.overlay.insert(b, [0; BS]); }
        let count = fs.overlay.len();
        assert_eq!(fs.commit(), Err(Error::TooLarge)); assert!(fs.overlay.len() >= count);
    }

    #[test] fn lazy_pages_and_read_only_fsck() {
        let mut fs = format(dev(2048)).unwrap();
        fs.mkdir("/home", 1).unwrap();
        let big: Vec<u8> = (0..(BS * 40 + 17)).map(|i| (i % 251) as u8).collect();
        let ino = fs.write_file("/home/big.bin", &big, 2).unwrap();
        fs.commit().unwrap();
        let mut meta = Vec::new(); fs.walk_meta(ROOT, "", &mut meta).unwrap();
        assert!(meta.iter().any(|e| e.0 == "/home/big.bin" && e.2 == ino && e.3 == big.len() as u64));
        assert_eq!(fs.read_file_page(ino, 13).unwrap(), &big[13 * BS..14 * BS]);
        assert_eq!(fs.read_file_page(ino, 40).unwrap(), &big[40 * BS..]);
        assert!(fs.fsck().ok());
        let inode = fs.inode(ino).unwrap();
        let data_block = fs.block_list(&inode).unwrap()[0];
        fs.set(data_block, false).unwrap();
        assert!(fs.fsck().errors.iter().any(|e| e.contains("marked free")));
    }

    #[test] fn create_read_list_remove_and_remount() {
        let mut fs = format(dev(2048)).unwrap();
        fs.mkdir("/home", 1).unwrap(); fs.mkdir("/home/user", 1).unwrap();
        fs.write_file("/home/user/a.txt", b"hello", 2).unwrap();
        let big: Vec<u8> = (0..(BS * 40 + 17)).map(|i| (i % 251) as u8).collect(); // uses the indirect block
        fs.write_file("/home/user/big.bin", &big, 3).unwrap();
        fs.commit().unwrap();
        let (mut fs, replayed) = mount(fs.dev).unwrap(); assert!(!replayed);
        assert_eq!(fs.read_path("/home/user/a.txt").unwrap(), b"hello");
        assert_eq!(fs.read_path("/home/user/big.bin").unwrap(), big);
        let before = fs.free_blocks();
        fs.remove("/home/user/big.bin", 4).unwrap(); fs.commit().unwrap();
        assert!(fs.free_blocks() >= before + 41, "blocks are returned after commit");
        assert_eq!(fs.lookup("/home/user/big.bin"), Err(Error::NotFound));
        assert_eq!(fs.list_path("/home/user").unwrap().len(), 1);
        fs.remove("/home", 5).unwrap(); fs.commit().unwrap();
        assert_eq!(fs.list(ROOT).unwrap().len(), 0);
    }
    #[test] fn double_indirect_file() {
        let mut fs = format(dev(4096)).unwrap();
        let big: Vec<u8> = (0..(BS * (DIRECT + PTRS + 3))).map(|i| (i * 7 % 256) as u8).collect();
        fs.write_file("/x", &big, 1).unwrap(); fs.commit().unwrap();
        let (mut fs, _) = mount(fs.dev).unwrap();
        assert_eq!(fs.read_path("/x").unwrap(), big);
    }
    #[test] fn swap_file_is_preallocated_and_reopened_without_heap_buffer() {
        let mut fs = format(dev(4096)).unwrap();
        let slots = fs.swap_init(64).unwrap(); assert_eq!(slots, 64);
        let data = vec![0x5au8; BS * 2]; let mut read = vec![0u8; BS * 2];
        fs.swap_write(3, &data).unwrap(); fs.swap_read(3, &mut read).unwrap(); assert_eq!(read, data);
        assert_eq!(fs.swap_write(64, &data), Err(Error::Invalid));
        let (mut fs, _) = mount(fs.dev).unwrap(); assert_eq!(fs.swap_init(64).unwrap(), 64);
        read.fill(0); fs.swap_read(3, &mut read).unwrap(); assert_eq!(read, data);
    }
    #[test] fn crash_at_every_write_gives_old_or_new_state() {
        let mut base = format(dev(512)).unwrap();
        base.write_file("/f", b"old contents", 1).unwrap(); base.commit().unwrap();
        let snapshot = base.dev.clone();
        let mut cut = 0;
        loop {
            let mut d = snapshot.clone(); d.budget = Some(cut);
            let (mut fs, _) = mount(d).unwrap();
            let r = fs.write_file("/f", b"new contents!", 2).and_then(|_| fs.write_file("/g", b"second file", 2)).and_then(|_| fs.commit());
            let finished = fs.dev.budget != Some(0);
            let mut after = fs.dev.clone(); after.budget = None;
            let (mut fs2, _) = mount(after).expect("volume must mount after any crash point");
            let f = fs2.read_path("/f").unwrap();
            let g = fs2.read_path("/g").ok();
            match (&f[..], g.as_deref()) {
                (b"old contents", None) | (b"new contents!", Some(b"second file")) => {}
                other => panic!("inconsistent state after cut {}: {:?}", cut, other),
            }
            if finished { assert!(r.is_ok()); assert_eq!(f, b"new contents!"); break; }
            cut += 1; assert!(cut < 10_000);
        }
    }
    #[test] fn corrupt_superblock_is_rejected() {
        let mut fs = format(dev(256)).unwrap(); fs.dev.b[0][20] ^= 1;
        assert!(matches!(mount(fs.dev), Err(Error::Corrupt)));
    }
    #[test] fn names_and_types() {
        let mut fs = format(dev(512)).unwrap();
        fs.write_file("/a", b"1", 1).unwrap();
        assert_eq!(fs.mkdir("/a", 1), Err(Error::Exists));
        assert_eq!(fs.write_file("/missing/b", b"", 1), Err(Error::NotFound));
        assert_eq!(fs.list_path("/a"), Err(Error::NotDir));
    }
}

#[cfg(test)]
#[test]
fn large_v1_layout_planning_without_media() {
    for tb in [4u64, 8, 12, 16] {
        let blocks = tb * 1_000_000_000_000 / BS as u64;
        let sb = plan_layout(blocks).unwrap();
        assert_eq!(sb.bmblocks, blocks.div_ceil(PAGE_BITS));
        assert!(sb.dstart < blocks);
        let decoded = Super::decode(&sb.encode()).unwrap();
        assert_eq!(decoded.total, blocks);
        assert_eq!(decoded.dstart, sb.dstart);
        assert_eq!(check_format_capacity(blocks), Ok(()));
        assert_eq!(validate_layout(&sb, blocks), Ok(()));
    }
    assert!(plan_layout(V1_ADDRESSABLE_BLOCKS).is_ok());
    assert!(matches!(plan_layout(V1_ADDRESSABLE_BLOCKS + 1), Err(Error::TooLarge)));
}


#[cfg(test)]
#[test]
fn sparse_multiterabyte_high_address_roundtrip() {
    // Unwritten blocks are zero; only nonzero blocks occupy host memory.
    struct Sparse { total: u64, data: BTreeMap<u64, Block> }
    impl BlockDev for Sparse {
        fn blocks(&self) -> u64 { self.total }
        fn read(&mut self, b: u64, out: &mut Block) -> bool {
            if b >= self.total { return false; }
            *out = self.data.get(&b).copied().unwrap_or([0; BS]); true
        }
        fn write(&mut self, b: u64, data: &Block) -> bool {
            if b >= self.total { return false; }
            if data.iter().all(|&x| x == 0) { self.data.remove(&b); }
            else { self.data.insert(b, *data); }
            true
        }
    }
    for tb in [4u64, 8, 12, 16] {
        let total = tb * 1_000_000_000_000 / BS as u64;
        let mut fs = format(Sparse { total, data: BTreeMap::new() }).unwrap();
        fs.write_file("/high", b"", 1).unwrap();
        fs.commit().unwrap();
        let before = fs.free_blocks();
        fs.alloc_hint = total - 1;
        let ino = fs.write_file("/high", b"high address", 1).unwrap();
        assert_eq!(fs.inode(ino).unwrap().direct[0] as u64, total - 1);
        fs.commit().unwrap();
        let after = fs.free_blocks();
        assert!(after < before);
        assert!(fs.dev.data.len() < 256);
        let (mut fs, replayed) = mount(fs.dev).unwrap();
        assert!(!replayed);
        assert_eq!(fs.free_blocks(), after);
        assert_eq!(fs.read_path("/high").unwrap(), b"high address");
        assert!(fs.used(total - 1).unwrap());
        assert_eq!(fs.used(total), Err(Error::Corrupt));
        assert!(fs.bitmap.len() <= CLEAN_BITMAP_CACHE);
        assert_eq!(partition_block_lba(2048, total, total - 1, 2048 + total * 8), Some(2048 + (total - 1) * 8));
        assert!(mount(fs.dev).is_ok());
    }
}

#[cfg(test)]
#[test]
fn sparse_large_volume_power_loss_at_commit_boundaries() {
    // Model volatile write cache: only successful flushes reach stable media.
    // A cut permanently rejects subsequent writes/flushes until reboot.
    #[derive(Clone)]
    struct CachedDisk {
        total: u64, stable: BTreeMap<u64, Block>, pending: BTreeMap<u64, Block>,
        budget: Option<usize>,
    }
    impl CachedDisk {
        fn event(&mut self) -> bool {
            match &mut self.budget { Some(n) if *n == 0 => false,
                Some(n) => { *n -= 1; true }, None => true }
        }
        fn reboot(mut self) -> Self { self.pending.clear(); self.budget = None; self }
    }
    impl BlockDev for CachedDisk {
        fn blocks(&self) -> u64 { self.total }
        fn read(&mut self, b: u64, out: &mut Block) -> bool {
            if b >= self.total { return false; }
            *out = self.pending.get(&b).or_else(|| self.stable.get(&b)).copied().unwrap_or([0; BS]); true
        }
        fn write(&mut self, b: u64, data: &Block) -> bool {
            if b >= self.total || !self.event() { return false; }
            if data.iter().all(|&x| x == 0) && !self.stable.contains_key(&b) { self.pending.remove(&b); }
            else { self.pending.insert(b, *data); }
            true
        }
        fn flush(&mut self) -> bool {
            if !self.event() { return false; }
            for (b, data) in core::mem::take(&mut self.pending) {
                if data.iter().all(|&x| x == 0) { self.stable.remove(&b); }
                else { self.stable.insert(b, data); }
            }
            true
        }
    }
    let total = 4_000_000_000_000u64 / BS as u64;
    let mut base = format(CachedDisk { total, stable: BTreeMap::new(), pending: BTreeMap::new(), budget: None }).unwrap();
    base.write_file("/high", b"old", 1).unwrap(); base.commit().unwrap();
    let old_free = base.free_blocks();
    let snapshot = base.dev.reboot();
    let mut completed = false;
    let mut observed_replay = false;
    for cut in 0..128 {
        let (mut fs, _) = mount(snapshot.clone()).unwrap();
        fs.alloc_hint = total - 1;
        let ino = fs.write_file("/high", b"new", 2).unwrap();
        assert_eq!(fs.inode(ino).unwrap().direct[0] as u64, total - 1);
        fs.dev.budget = Some(cut);
        let result = fs.commit();
        let (mut recovered, replayed) = mount(fs.dev.reboot()).unwrap();
        observed_replay |= replayed;
        let data = recovered.read_path("/high").unwrap();
        assert!(data == b"old" || data == b"new", "cut {}", cut);
        assert_eq!(recovered.used(total - 1).unwrap(), data == b"new");
        assert_eq!(recovered.free_blocks(), old_free);
        let (mut again, replayed_again) = mount(recovered.dev.reboot()).unwrap();
        assert!(!replayed_again);
        assert_eq!(again.read_path("/high").unwrap(), data);
        if result.is_ok() { assert_eq!(data, b"new"); completed = true; break; }
    }
    assert!(completed && observed_replay);
}

#[cfg(test)]
#[test]
fn power_loss_replay_across_overwrite_and_truncate_is_fsck_clean() {
    #[derive(Clone)]
    struct CutDisk {
        b: Vec<Block>,
        budget: Option<usize>,
    }
    impl BlockDev for CutDisk {
        fn blocks(&self) -> u64 { self.b.len() as u64 }
        fn read(&mut self, blk: u64, out: &mut Block) -> bool {
            let Some(src) = self.b.get(blk as usize) else { return false; };
            *out = *src;
            true
        }
        fn write(&mut self, blk: u64, data: &Block) -> bool {
            match &mut self.budget {
                Some(0) => return false,
                Some(n) => *n -= 1,
                None => {}
            }
            let Some(dst) = self.b.get_mut(blk as usize) else { return false; };
            *dst = *data;
            true
        }
    }

    let mut base = format(CutDisk { b: vec![[0u8; BS]; 512], budget: None }).unwrap();
    let initial = vec![0xA5u8; BS * 3];
    base.write_file("/doc", &initial, 1).unwrap();
    base.commit().unwrap();
    let snap = base.dev.clone();

    let mut cut = 0usize;
    loop {
        let mut d = snap.clone();
        d.budget = Some(cut);
        let (mut fs, _) = mount(d).unwrap();
        // Overwrite with a shorter payload (truncate semantics) and commit.
        let r = fs.write_file("/doc", b"short", 2).and_then(|_| fs.commit());
        let finished = fs.dev.budget != Some(0);
        let mut after = fs.dev.clone();
        after.budget = None;
        let (mut rec, _) = mount(after).expect("volume must mount cleanly after power loss");
        let report = rec.fsck();
        assert!(report.ok(), "fsck errors at cut {}: {:?}", cut, report.errors);
        let data = rec.read_path("/doc").unwrap();
        assert!(data == initial || data == b"short", "inconsistent data at cut {}", cut);
        if finished {
            assert!(r.is_ok());
            assert_eq!(data, b"short");
            break;
        }
        cut += 1;
        assert!(cut < 4096);
    }
}

#[cfg(test)]
#[test]
fn owner_charged_quota_invariants_across_overwrite_and_truncate() {
    #[derive(Clone)]
    struct MemDev(Vec<Block>);
    impl BlockDev for MemDev {
        fn blocks(&self) -> u64 { self.0.len() as u64 }
        fn read(&mut self, blk: u64, out: &mut Block) -> bool {
            let Some(src) = self.0.get(blk as usize) else { return false; };
            *out = *src;
            true
        }
        fn write(&mut self, blk: u64, data: &Block) -> bool {
            let Some(dst) = self.0.get_mut(blk as usize) else { return false; };
            *dst = *data;
            true
        }
    }

    // Track per-owner byte usage; quota is always charged to inode.uid, never to a different writer.
    let mut quota_bytes: BTreeMap<u32, u64> = BTreeMap::new();
    let charge = |q: &mut BTreeMap<u32, u64>, owner: u32, old_size: u64, new_size: u64| {
        let entry = q.entry(owner).or_insert(0);
        if new_size >= old_size {
            *entry = entry.checked_add(new_size - old_size).unwrap();
        } else {
            *entry = entry.checked_sub(old_size - new_size).unwrap();
        }
    };

    let mut fs = format(MemDev(vec![[0u8; BS]; 512])).unwrap();
    let owner_uid = 1001u32;
    let other_writer_uid = 1002u32;

    // 1. Create file owned by owner_uid
    let ino = fs.write_file("/shared", &[0x11u8; 2048], 1).unwrap();
    fs.set_metadata(ino, 0o664, owner_uid, owner_uid).unwrap();
    fs.commit().unwrap();
    let meta = fs.inode(ino).unwrap();
    assert_eq!(meta.uid, owner_uid);
    charge(&mut quota_bytes, meta.uid, 0, meta.size);
    assert_eq!(quota_bytes.get(&owner_uid).copied(), Some(2048));
    assert_eq!(quota_bytes.get(&other_writer_uid).copied(), None);

    // 2. Overwrite (grow) by another writer: ownership stays owner_uid, delta charged to owner_uid
    let prev_size = fs.inode(ino).unwrap().size;
    let ino2 = fs.write_file("/shared", &[0x22u8; 6000], 2).unwrap();
    assert_eq!(ino2, ino);
    fs.commit().unwrap();
    let meta2 = fs.inode(ino2).unwrap();
    assert_eq!(meta2.uid, owner_uid);
    charge(&mut quota_bytes, meta2.uid, prev_size, meta2.size);
    assert_eq!(quota_bytes.get(&owner_uid).copied(), Some(6000));
    assert_eq!(quota_bytes.get(&other_writer_uid).copied(), None);

    // 3. Truncate (shrink) to 512 bytes: delta credited back to owner_uid
    let prev_size = meta2.size;
    fs.write_file("/shared", &[0x33u8; 512], 3).unwrap();
    fs.commit().unwrap();
    let meta3 = fs.inode(ino).unwrap();
    assert_eq!(meta3.uid, owner_uid);
    charge(&mut quota_bytes, meta3.uid, prev_size, meta3.size);
    assert_eq!(quota_bytes.get(&owner_uid).copied(), Some(512));
    assert_eq!(quota_bytes.get(&other_writer_uid).copied(), None);

    // 4. Remount confirms persisted owner and final logical size
    let (mut remounted, _) = mount(fs.dev).unwrap();
    let persisted = remounted.inode(ino).unwrap();
    assert_eq!(persisted.uid, owner_uid);
    assert_eq!(persisted.size, 512);
}

#[cfg(test)]
#[test]
fn torn_journal_boundaries_idempotent_replay_and_metadata_mtime() {
    #[derive(Clone)]
    struct ReplayDev {
        b: Vec<Block>,
        fail_after: Option<usize>,
    }
    impl BlockDev for ReplayDev {
        fn blocks(&self) -> u64 { self.b.len() as u64 }
        fn read(&mut self, blk: u64, out: &mut Block) -> bool {
            let Some(src) = self.b.get(blk as usize) else { return false; };
            *out = *src;
            true
        }
        fn write(&mut self, blk: u64, data: &Block) -> bool {
            if let Some(rem) = &mut self.fail_after {
                if *rem == 0 { return false; }
                *rem -= 1;
            }
            let Some(dst) = self.b.get_mut(blk as usize) else { return false; };
            *dst = *data;
            true
        }
        fn flush(&mut self) -> bool {
            if let Some(rem) = &mut self.fail_after {
                if *rem == 0 { return false; }
                *rem -= 1;
            }
            true
        }
    }

    // 1. Interrupted format before final superblock write leaves block 0 zeroed (is_hkfs2 == false).
    let mut fmt_cut = 0usize;
    loop {
        let mut d = ReplayDev { b: vec![[0u8; BS]; 128], fail_after: Some(fmt_cut) };
        match format(d.clone()) {
            Err(_) => {
                // If superblock wasn't written yet, is_hkfs2 is false; if it was written before final flush,
                // mounting immediately finds a valid fsck-clean empty root!
                d.fail_after = None;
                if is_hkfs2(&mut d) {
                    let (mut fs, _) = mount(d).unwrap();
                    assert!(fs.fsck().ok());
                }
                fmt_cut += 1;
            }
            Ok(mut fs) => {
                assert!(fs.fsck().ok());
                break;
            }
        }
        assert!(fmt_cut < 1024);
    }

    // 2. Duplicate home block in journal header & torn payload CRC must be rejected with Corrupt.
    let mut fs = format(ReplayDev { b: vec![[0u8; BS]; 256], fail_after: None }).unwrap();
    let ino = fs.write_file("/meta.txt", b"payload", 100).unwrap();
    fs.set_metadata_with_mtime(ino, 0o640, 1000, 1001, 1_700_000_555).unwrap();
    fs.commit().unwrap();
    let clean_dev = fs.dev.clone();

    let mut dup_j = clean_dev.clone();
    let mut h = [0u8; BS];
    h[..4].copy_from_slice(JMAGIC);
    p32(&mut h, 4, 2);
    p64(&mut h, 16, fs.sb.bmstart);
    p64(&mut h, 24, fs.sb.bmstart); // duplicate target home block
    let mut crc_in = Vec::new();
    crc_in.extend_from_slice(&h[..8]);
    crc_in.extend_from_slice(&h[16..32]);
    crc_in.extend_from_slice(&dup_j.b[2]);
    crc_in.extend_from_slice(&dup_j.b[3]);
    p32(&mut h, 8, super::storage::crc32(&crc_in));
    dup_j.b[fs.sb.jstart as usize] = h;
    assert!(matches!(mount(dup_j), Err(Error::Corrupt)));

    // 3. Torn journal payload (1 byte flipped after valid header) refuses mount without writing home blocks.
    let mut torn_j = clean_dev.clone();
    let mut h2 = [0u8; BS];
    h2[..4].copy_from_slice(JMAGIC);
    p32(&mut h2, 4, 1);
    p64(&mut h2, 16, fs.sb.istart);
    let mut crc2 = Vec::new();
    crc2.extend_from_slice(&h2[..8]);
    crc2.extend_from_slice(&h2[16..24]);
    crc2.extend_from_slice(&torn_j.b[fs.sb.istart as usize]);
    p32(&mut h2, 8, super::storage::crc32(&crc2));
    torn_j.b[fs.sb.jstart as usize] = h2;
    torn_j.b[(fs.sb.jstart + 1) as usize] = torn_j.b[fs.sb.istart as usize];
    torn_j.b[(fs.sb.jstart + 1) as usize][512] ^= 0xFF; // torn second sector of 4 KiB journal payload
    let home_before = torn_j.b[fs.sb.istart as usize];
    assert!(matches!(mount(torn_j.clone()), Err(Error::Corrupt)));
    assert_eq!(torn_j.b[fs.sb.istart as usize], home_before);

    // 4. Repeated interrupted journal replay is 100% idempotent, and mtime/mode/uid/gid persist.
    let (mut fs2, _) = mount(clean_dev).unwrap();
    let got = fs2.inode(ino).unwrap();
    assert_eq!((got.mode & 0o777, got.uid, got.gid, got.mtime), (0o640, 1000, 1001, 1_700_000_555));
    fs2.set_metadata_with_mtime(ino, 0o600, 1002, 1003, 1_700_000_999).unwrap();
    // Cut right after journal header commit, before journal retirement completes:
    let mut replay_state = None;
    for cut in 1..32 {
        let mut attempt = fs2.dev.clone();
        let (mut m, _) = mount(attempt).unwrap();
        m.set_metadata_with_mtime(ino, 0o600, 1002, 1003, 1_700_000_999).unwrap();
        m.dev.fail_after = Some(cut);
        let _ = m.commit();
        if m.dev.b[m.sb.jstart as usize][..4] == *JMAGIC {
            replay_state = Some(m.dev);
            break;
        }
    }
    let mut mid_replay = replay_state.expect("must capture committed journal before retirement");
    // Interrupt replay itself after 1 write (before jstart zeroing), then replay again to completion.
    mid_replay.fail_after = Some(1);
    assert!(mount(mid_replay.clone()).is_err());
    mid_replay.fail_after = None;
    let (mut rec, replayed) = mount(mid_replay).unwrap();
    assert!(replayed);
    assert!(rec.fsck().ok());
    let final_meta = rec.inode(ino).unwrap();
    assert_eq!((final_meta.mode & 0o777, final_meta.uid, final_meta.gid, final_meta.mtime), (0o600, 1002, 1003, 1_700_000_999));
    assert_eq!(rec.read_file(ino).unwrap(), b"payload");
}
