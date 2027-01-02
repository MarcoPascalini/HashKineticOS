// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Virtual filesystem: an in-memory namespace backed by initramfs or HKFS2.
//! HKFS2 file contents are lazy: metadata is mounted at boot and data is read on first access.
pub mod tar;
pub mod persist;
pub mod foreign;
pub static DIRTY: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
fn touch() { DIRTY.fetch_add(1, core::sync::atomic::Ordering::Relaxed); }
use crate::sync::SpinLock;
/// Shared bounded directory-watch broker (`HKUX-05-15-E01` / `HKUX-05-15`).
pub static WATCH_BROKER: SpinLock<hkos_kernel::fs_watch::WatchBroker> =
    SpinLock::new(hkos_kernel::fs_watch::WatchBroker::new());
static NEXT_WATCH_SUB: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);
pub fn alloc_watch_subscriber() -> u64 {
    NEXT_WATCH_SUB.fetch_add(1, core::sync::atomic::Ordering::Relaxed)
}
pub fn notify_watch(kind: hkos_kernel::fs_watch::WatchEventKind, path: &str, is_dir: bool) {
    WATCH_BROKER.lock().emit(kind, path, is_dir, 0);
    if !system_protected(path) {
        crate::win_user::SHELL_REFRESH.store(true, core::sync::atomic::Ordering::Relaxed);
    }
}
pub fn notify_rename(src: &str, dst: &str, is_dir: bool) {
    WATCH_BROKER.lock().emit_rename(src, dst, is_dir);
    if !system_protected(src) || !system_protected(dst) {
        crate::win_user::SHELL_REFRESH.store(true, core::sync::atomic::Ordering::Relaxed);
    }
}
static USAGE: SpinLock<BTreeMap<u32, u64>> = SpinLock::new(BTreeMap::new());
pub const USER_QUOTA: u64 = 64 * 1024 * 1024;
/// All sessions use a RAM-scaled logical per-user quota, not a preallocation.
pub fn user_quota() -> u64 {
    let total = crate::mm::frame::stats().total.saturating_mul(4096);
    (total.saturating_mul(3) / 4).max(USER_QUOTA)
}
fn reserve_growth(bytes: usize) -> Result<(), FsError> {
    let free = crate::mm::frame::stats().free.saturating_mul(4096);
    // Leave room for the kernel, UI and applications; this is a best-effort guard.
    if (bytes as u64).saturating_add(64 * 1024 * 1024) > free { return Err(FsError::Quota); }
    Ok(())
}
/// Account a change in logical file size, including shrinkage. Overwrites must
/// pass the unchanged size, not the write endpoint. Root remains quota-exempt.
pub fn charge(uid: u32, old: usize, new: usize) -> Result<(), FsError> {
    if uid == 0 || new == old { return Ok(()); }
    let mut u = USAGE.lock(); let used = u.get(&uid).copied().unwrap_or(0);
    let next = hkos_kernel::quota::adjusted(used, old, new, user_quota()).ok_or(FsError::Quota)?;
    u.insert(uid, next); Ok(())
}
fn account_restore(uid: u32, size: usize) { let mut u = USAGE.lock(); let used = u.get(&uid).copied().unwrap_or(0); u.insert(uid, used.saturating_add(size as u64)); }
/// Quota policy: the file owner pays for its logical size, whoever writes it
/// (matching mapped writeback). Trash keeps the charge; permanent deletion
/// releases it immediately, even if a process still holds the file open.
fn release_owner(node: &Node) { if !node.is_dir() { let _ = charge(node.uid, node.size(), 0); } }
pub fn quota_available(uid: u32) -> u64 { if uid == 0 { u64::MAX } else { user_quota().saturating_sub(USAGE.lock().get(&uid).copied().unwrap_or(0)) } }
pub fn quota_info(uid: u32) -> String {
    let used = USAGE.lock().get(&uid).copied().unwrap_or(0);
    alloc::format!("uid={} used={} quota={} available={}\n", uid, used, user_quota(), user_quota().saturating_sub(used))
}

use alloc::{collections::BTreeMap, string::{String, ToString}, sync::Arc, vec::Vec};
use core::ops::{Deref, DerefMut};

const CHUNK_SIZE: usize = 1024 * 1024;

#[derive(Clone, Default)]
pub struct ChunkedBytes {
    chunks: Vec<Vec<u8>>,
    len: usize,
}

impl ChunkedBytes {
    pub fn new() -> Self { Self { chunks: Vec::new(), len: 0 } }
    pub fn from_vec(v: Vec<u8>) -> Self {
        let len = v.len();
        if len <= CHUNK_SIZE {
            return Self { chunks: if len == 0 { Vec::new() } else { alloc::vec![v] }, len };
        }
        let mut chunks = Vec::with_capacity(len.div_ceil(CHUNK_SIZE));
        for c in v.chunks(CHUNK_SIZE) { chunks.push(c.to_vec()); }
        Self { chunks, len }
    }
    pub fn to_vec(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.len);
        for c in &self.chunks { out.extend_from_slice(c); }
        out
    }
    pub fn try_to_vec(&self) -> Result<Vec<u8>, FsError> {
        let mut out = Vec::new();
        out.try_reserve_exact(self.len).map_err(|_| FsError::Quota)?;
        for c in &self.chunks { out.extend_from_slice(c); }
        Ok(out)
    }
    pub fn read_into(&self, offset: usize, dst: &mut [u8]) -> usize {
        if offset >= self.len || dst.is_empty() { return 0; }
        let mut pos = offset;
        let mut done = 0usize;
        let end = offset.saturating_add(dst.len()).min(self.len);
        while pos < end {
            let ci = pos / CHUNK_SIZE;
            let co = pos % CHUNK_SIZE;
            let Some(chunk) = self.chunks.get(ci) else { break };
            let n = (chunk.len().saturating_sub(co)).min(end - pos);
            if n == 0 { break; }
            dst[done..done + n].copy_from_slice(&chunk[co..co + n]);
            pos += n;
            done += n;
        }
        done
    }
    pub fn len(&self) -> usize { self.len }
    pub fn is_empty(&self) -> bool { self.len == 0 }
    pub fn clear(&mut self) { self.chunks.clear(); self.len = 0; }
    pub fn try_reserve_for(&mut self, new_len: usize) -> Result<(), FsError> {
        if new_len <= self.len { return Ok(()); }
        let need_chunks = new_len.div_ceil(CHUNK_SIZE);
        if need_chunks > self.chunks.len() {
            self.chunks.try_reserve(need_chunks - self.chunks.len()).map_err(|_| FsError::Quota)?;
        }
        let cur_chunks = self.chunks.len();
        for i in 0..need_chunks {
            let target = if i + 1 == need_chunks {
                let rem = new_len % CHUNK_SIZE;
                if rem == 0 { CHUNK_SIZE } else { rem }
            } else {
                CHUNK_SIZE
            };
            if i < cur_chunks {
                let clen = self.chunks[i].len();
                if target > clen {
                    self.chunks[i].try_reserve(target - clen).map_err(|_| FsError::Quota)?;
                }
            } else {
                let mut c = Vec::new();
                c.try_reserve_exact(target).map_err(|_| FsError::Quota)?;
                self.chunks.push(c);
            }
        }
        Ok(())
    }
    pub fn resize(&mut self, new_len: usize, val: u8) {
        if new_len == self.len { return; }
        if new_len < self.len {
            let keep_chunks = new_len.div_ceil(CHUNK_SIZE);
            self.chunks.truncate(keep_chunks);
            if let Some(last) = self.chunks.last_mut() {
                let rem = new_len % CHUNK_SIZE;
                if rem != 0 { last.truncate(rem); }
            }
            self.len = new_len;
            return;
        }
        let need_chunks = new_len.div_ceil(CHUNK_SIZE);
        while self.chunks.len() < need_chunks { self.chunks.push(Vec::new()); }
        for i in 0..need_chunks {
            let target = if i + 1 == need_chunks {
                let rem = new_len % CHUNK_SIZE;
                if rem == 0 { CHUNK_SIZE } else { rem }
            } else {
                CHUNK_SIZE
            };
            if self.chunks[i].len() < target {
                self.chunks[i].resize(target, val);
            }
        }
        self.len = new_len;
    }
    pub fn read_range(&self, start: usize, end: usize) -> Vec<u8> {
        let end = end.min(self.len);
        if start >= end { return Vec::new(); }
        let mut out = Vec::with_capacity(end - start);
        let mut pos = start;
        while pos < end {
            let ci = pos / CHUNK_SIZE;
            let off = pos % CHUNK_SIZE;
            let take = (CHUNK_SIZE - off).min(end - pos);
            out.extend_from_slice(&self.chunks[ci][off..off + take]);
            pos += take;
        }
        out
    }
    pub fn write_at(&mut self, offset: usize, src: &[u8]) {
        let end = offset + src.len();
        if end > self.len { self.resize(end, 0); }
        let mut pos = offset;
        let mut src_off = 0;
        while src_off < src.len() {
            let ci = pos / CHUNK_SIZE;
            let off = pos % CHUNK_SIZE;
            let take = (CHUNK_SIZE - off).min(src.len() - src_off);
            self.chunks[ci][off..off + take].copy_from_slice(&src[src_off..src_off + take]);
            pos += take;
            src_off += take;
        }
    }
}

#[derive(Clone)]
pub struct IsoExtent {
    pub offset: u64,
    pub len: usize,
}
/// Read-only streaming map for an ISO 9660 file. Data stays on the disk and is
/// read lazily in bounded chunks; multi-extent files are stitched by logical offset.
#[derive(Clone)]
pub struct IsoMapping {
    pub disk: usize,
    pub extents: Arc<Vec<IsoExtent>>,
    pub size: usize,
}
pub struct FileData {
    pub bytes: ChunkedBytes,
    pub backing: Option<u32>,
    pub secondary: Option<foreign::SecondaryFile>,
    pub iso_extent: Option<IsoMapping>,
    pub loaded: bool,
    pub size_hint: usize,
}

pub const F_SEAL_SEAL: u32 = 1;
pub const F_SEAL_SHRINK: u32 = 2;
pub const F_SEAL_GROW: u32 = 4;
pub const F_SEAL_WRITE: u32 = 8;

pub const LOCK_SH: u32 = 1;
pub const LOCK_EX: u32 = 2;
pub const LOCK_NB: u32 = 4;
pub const LOCK_UN: u32 = 8;

fn now_ts() -> u64 {
    #[cfg(target_os = "none")]
    { crate::drivers::rtc::unix_now().unwrap_or(0) }
    #[cfg(not(target_os = "none"))]
    { crate::time::uptime_ms() }
}

pub enum Kind { Dir(SpinLock<BTreeMap<String, Arc<Node>>>), File(SpinLock<FileData>) }
pub struct Node {
    pub kind: Kind,
    pub readonly: bool,
    pub uid: u32,
    pub gid: u32,
    pub mode: SpinLock<u16>,
    pub mtime: SpinLock<u64>,
    // Volatile DOS metadata. The high bit distinguishes explicit NORMAL from
    // the default dot-file convention. Permissions remain in the native mode.
    pub dos_attrs: core::sync::atomic::AtomicU32,
    pub seals: SpinLock<Option<u32>>,
}
/// Symbolic links are file nodes whose contents are the target path and whose mode carries
/// MODE_SYMLINK (kept in HKFS2's mode field, so links persist). The VFS itself never follows them;
/// the Linux personality resolves them (native HKOS programs see a small file).
pub const MODE_SYMLINK: u16 = 0o100000;
/// Hard links share one Node under several names. HKFS2 stores one record per path, so every name
/// after the first is persisted as a marker file (mode MODE_HARDLINK, contents = first path) that
/// mount turns back into the shared node. LINKS counts the extra names per node (nlink - 1).
pub const MODE_HARDLINK: u16 = 0o040000;
static LINKS: SpinLock<BTreeMap<usize, u32>> = SpinLock::new(BTreeMap::new());
fn node_key(n: &Arc<Node>) -> usize { Arc::as_ptr(n) as usize }
pub static FLOCKS: SpinLock<BTreeMap<usize, Vec<(u64, bool)>>> = SpinLock::new(BTreeMap::new());
/// Apply or release an advisory `flock` lock on `node` for `owner_id`.
pub fn flock_op(node: &Arc<Node>, owner_id: u64, op: u32) -> Result<(), i64> {
    let cmd = op & !LOCK_NB;
    let key = node_key(node);
    let mut flocks = FLOCKS.lock();
    match cmd {
        LOCK_UN => {
            if let Some(entries) = flocks.get_mut(&key) {
                entries.retain(|(id, _)| *id != owner_id);
                if entries.is_empty() { flocks.remove(&key); }
            }
            Ok(())
        }
        LOCK_SH => {
            let entries = flocks.entry(key).or_default();
            if entries.iter().any(|(id, ex)| *id != owner_id && *ex) {
                return Err(crate::syscall::EAGAIN);
            }
            if let Some(entry) = entries.iter_mut().find(|(id, _)| *id == owner_id) {
                entry.1 = false;
            } else {
                entries.push((owner_id, false));
            }
            Ok(())
        }
        LOCK_EX => {
            let entries = flocks.entry(key).or_default();
            if entries.iter().any(|(id, _)| *id != owner_id) {
                return Err(crate::syscall::EAGAIN);
            }
            if let Some(entry) = entries.iter_mut().find(|(id, _)| *id == owner_id) {
                entry.1 = true;
            } else {
                entries.push((owner_id, true));
            }
            Ok(())
        }
        _ => Err(crate::syscall::EINVAL),
    }
}
/// Release all `flock` locks held by `owner_id`.
pub fn flock_release_owner(owner_id: u64) {
    let mut flocks = FLOCKS.lock();
    flocks.retain(|_, entries| {
        entries.retain(|(id, _)| *id != owner_id);
        !entries.is_empty()
    });
}
/// Number of names a node has (Linux st_nlink).
pub fn nlink(n: &Arc<Node>) -> u32 { if n.is_dir() { 2 } else { 1 + LINKS.lock().get(&node_key(n)).copied().unwrap_or(0) } }
/// Give an existing file a second name (link(2)): same data, owner and mode under both names.
pub fn link_as(old: &str, new: &str, uid: u32, gid: u32) -> Result<(), FsError> {
    traverse(old, uid, gid)?; let n = lookup(old)?;
    if n.is_dir() { return Err(FsError::IsDir); }
    if n.readonly { return Err(FsError::ReadOnly); }
    writable_parent(new, uid, gid)?;
    link_node(new, n)
}
/// Kernel-only (mount): attach `node` under `path`.
pub fn link_node(path: &str, node: Arc<Node>) -> Result<(), FsError> {
    let k = node_key(&node);
    insert(path, node, false)?;
    *LINKS.lock().entry(k).or_insert(0) += 1; Ok(())
}
impl Node {
    pub fn is_dir(&self) -> bool { matches!(self.kind, Kind::Dir(_)) }
    pub fn is_symlink(&self) -> bool { !self.is_dir() && *self.mode.lock() & MODE_SYMLINK != 0 }
    /// Target of a symbolic link node.
    pub fn link_target(&self) -> Option<String> {
        if !self.is_symlink() || self.ensure_loaded().is_err() { return None; }
        match &self.kind { Kind::File(d) => String::from_utf8(d.lock().bytes.to_vec()).ok(), _ => None }
    }
    /// Names and directory flags of a directory node's children.
    pub fn children(&self) -> Vec<(String, bool)> { match &self.kind { Kind::Dir(c) => c.lock().iter().map(|(k, v)| (k.clone(), v.is_dir())).collect(), _ => Vec::new() } }
    pub fn size(&self) -> usize {
        match &self.kind {
            Kind::File(d) => { let d = d.lock(); if let Some(iso) = &d.iso_extent { iso.size } else if d.loaded { d.bytes.len() } else { d.size_hint } },
            Kind::Dir(c) => c.lock().len(),
        }
    }
    pub fn backing(&self) -> Option<u32> { match &self.kind { Kind::File(d) => d.lock().backing, _ => None } }
    pub fn loaded(&self) -> bool { match &self.kind { Kind::File(d) => d.lock().loaded, _ => true } }
    pub fn ensure_loaded(&self) -> Result<(), FsError> {
        let Kind::File(file) = &self.kind else { return Ok(()); };
        if file.lock().iso_extent.is_some() { return Ok(()); }
        let secondary = file.lock().secondary;
        if let Some(handle) = secondary {
            let mut data = Vec::new();
            while data.len() < handle.size { let chunk = handle.read(data.len(), 65536)?; if chunk.is_empty() { return Err(FsError::Io); } data.extend_from_slice(&chunk); }
            let mut f = file.lock(); f.bytes = ChunkedBytes::from_vec(data); f.loaded = true; return Ok(());
        }
        let backing = { let f = file.lock(); if f.loaded { return Ok(()); } f.backing };
        let Some(ino) = backing else {
            let mut f = file.lock(); f.loaded = true; f.size_hint = f.bytes.len(); return Ok(());
        };
        let data = crate::fs::persist::read_backing(ino).ok_or(FsError::Io)?;
        let mut f = file.lock();
        // A concurrent writer may have loaded and changed the file while I/O was in flight.
        if !f.loaded { f.bytes = ChunkedBytes::from_vec(data); f.loaded = true; f.size_hint = f.bytes.len(); }
        Ok(())
    }
    pub fn set_backing(&self, ino: u32) {
        if let Kind::File(f) = &self.kind { let mut f = f.lock(); f.backing = Some(ino); f.size_hint = f.bytes.len(); }
    }
    pub fn mtime(&self) -> u64 { *self.mtime.lock() }
    pub fn set_mtime(&self, ts: u64) { *self.mtime.lock() = ts; }
    pub fn enable_sealing(&self) {
        let mut s = self.seals.lock();
        if s.is_none() { *s = Some(0); }
    }
    pub fn get_seals(&self) -> Option<u32> { *self.seals.lock() }
    pub fn add_seals(&self, add: u32) -> Result<u32, FsError> {
        let valid = F_SEAL_SEAL | F_SEAL_SHRINK | F_SEAL_GROW | F_SEAL_WRITE;
        if add & !valid != 0 { return Err(FsError::Invalid); }
        let mut s = self.seals.lock();
        let cur = (*s).ok_or(FsError::Invalid)?;
        if cur & F_SEAL_SEAL != 0 { return Err(FsError::ReadOnly); }
        let next = cur | add;
        *s = Some(next);
        Ok(next)
    }
}

static ROOT: SpinLock<Option<Arc<Node>>> = SpinLock::new(None);
fn root() -> Arc<Node> { ROOT.lock().as_ref().unwrap().clone() }
fn new_dir(readonly: bool) -> Arc<Node> {
    Arc::new(Node { kind: Kind::Dir(SpinLock::new(BTreeMap::new())), readonly, uid: if readonly { 0 } else { 1000 }, gid: if readonly { 0 } else { 1000 }, mode: SpinLock::new(if readonly { 0o555 } else { 0o755 }), mtime: SpinLock::new(now_ts()), dos_attrs: core::sync::atomic::AtomicU32::new(0), seals: SpinLock::new(None) })
}
fn new_file(data: Vec<u8>, readonly: bool) -> Arc<Node> {
    let size = data.len();
    Arc::new(Node { kind: Kind::File(SpinLock::new(FileData { bytes: ChunkedBytes::from_vec(data), backing: None, secondary: None, iso_extent: None, loaded: true, size_hint: size })), readonly, uid: if readonly { 0 } else { 1000 }, gid: if readonly { 0 } else { 1000 }, mode: SpinLock::new(if readonly { 0o555 } else { 0o644 }), mtime: SpinLock::new(now_ts()), dos_attrs: core::sync::atomic::AtomicU32::new(0), seals: SpinLock::new(None) })
}
pub fn add_iso_file(path: &str, disk: usize, byte_offset: u64, size: usize) -> Result<(), FsError> {
    let mapping = IsoMapping { disk, extents: Arc::new(if size == 0 { Vec::new() } else { alloc::vec![IsoExtent { offset: byte_offset, len: size }] }), size };
    let node = Arc::new(Node {
        kind: Kind::File(SpinLock::new(FileData { bytes: ChunkedBytes::new(), backing: None, secondary: None, iso_extent: Some(mapping), loaded: true, size_hint: size })),
        readonly: true, uid: 0, gid: 0, mode: SpinLock::new(0o444), mtime: SpinLock::new(now_ts()), dos_attrs: core::sync::atomic::AtomicU32::new(0), seals: SpinLock::new(None),
    });
    insert(path, node, true).map(|_| ())
}
/// Read `dst.len()` bytes from the logical offset of an ISO streaming mapping.
/// Short disk reads or missing extents fail instead of exposing stale bytes.
pub fn read_iso_mapping(mapping: &IsoMapping, offset: usize, dst: &mut [u8]) -> Result<usize, FsError> {
    if offset >= mapping.size || dst.is_empty() { return Ok(0); }
    let want = dst.len().min(mapping.size - offset);
    let mut done = 0usize;
    let mut logical = 0usize;
    for ext in mapping.extents.iter() {
        if done == want { break; }
        let ext_end = logical.checked_add(ext.len).ok_or(FsError::Invalid)?;
        let req_start = offset.saturating_add(done);
        if req_start >= ext_end { logical = ext_end; continue; }
        if req_start < logical { return Err(FsError::Io); }
        let within = req_start - logical;
        let take = (ext.len - within).min(want - done);
        let disk_off = ext.offset.checked_add(within as u64).ok_or(FsError::Io)?;
        let got = foreign::read_disk_at(mapping.disk, disk_off, &mut dst[done..done + take]);
        if got != take { return Err(FsError::Io); }
        done += take;
        logical = ext_end;
    }
    if done != want { return Err(FsError::Io); }
    Ok(done)
}
/// Insert a complete read-only ISO 9660 tree with lazy extent-backed files and
/// Rock Ridge metadata (ownership, permissions, timestamps, symlinks).
pub fn publish_iso_tree(path: &str, disk: usize, base_offset: u64, volume: &hkos_kernel::iso9660::IsoVolume) -> Result<(), FsError> {
    fn build(disk: usize, lbs: u64, base_offset: u64, n: &hkos_kernel::iso9660::IsoNode) -> Arc<Node> {
        if n.is_dir {
            let mode = (n.mode & 0o7777) as u16;
            let node = Arc::new(Node {
                kind: Kind::Dir(SpinLock::new(BTreeMap::new())), readonly: true,
                uid: n.uid, gid: n.gid, mode: SpinLock::new(if mode == 0 { 0o555 } else { mode }),
                mtime: SpinLock::new(n.mtime), dos_attrs: core::sync::atomic::AtomicU32::new(0), seals: SpinLock::new(None),
            });
            if let Kind::Dir(children) = &node.kind {
                let mut children = children.lock();
                for child in &n.children { children.insert(child.name.clone(), build(disk, lbs, base_offset, child)); }
            }
            node
        } else if let Some(target) = &n.symlink {
            let bytes = target.as_bytes().to_vec();
            let mode = MODE_SYMLINK | ((n.mode & 0o777) as u16);
            Arc::new(Node {
                kind: Kind::File(SpinLock::new(FileData { bytes: ChunkedBytes::from_vec(bytes), backing: None, secondary: None, iso_extent: None, loaded: true, size_hint: target.len() })),
                readonly: true, uid: n.uid, gid: n.gid, mode: SpinLock::new(mode), mtime: SpinLock::new(n.mtime),
                dos_attrs: core::sync::atomic::AtomicU32::new(0), seals: SpinLock::new(None),
            })
        } else {
            let extents: Vec<IsoExtent> = n.extents.iter().filter_map(|e| Some(IsoExtent { offset: (e.lba as u64).checked_mul(lbs)?.checked_add(base_offset)?, len: e.bytes as usize })).collect();
            let mapping = IsoMapping { disk, extents: Arc::new(extents), size: n.size as usize };
            let mode = (n.mode & 0o7777) as u16;
            Arc::new(Node {
                kind: Kind::File(SpinLock::new(FileData { bytes: ChunkedBytes::new(), backing: None, secondary: None, iso_extent: Some(mapping), loaded: true, size_hint: n.size as usize })),
                readonly: true, uid: n.uid, gid: n.gid, mode: SpinLock::new(if mode == 0 { 0o444 } else { mode }),
                mtime: SpinLock::new(n.mtime), dos_attrs: core::sync::atomic::AtomicU32::new(0), seals: SpinLock::new(None),
            })
        }
    }
    if !path.starts_with("/mnt/") { return Err(FsError::Invalid); }
    insert(path, build(disk, volume.logical_block_size as u64, base_offset, &volume.root), true).map(|_| ())
}

pub fn lazy_file(ino: u32, size: usize) -> Arc<Node> {
    Arc::new(Node { kind: Kind::File(SpinLock::new(FileData { bytes: ChunkedBytes::new(), backing: Some(ino), secondary: None, iso_extent: None, loaded: false, size_hint: size })), readonly: false, uid: 1000, gid: 1000, mode: SpinLock::new(0o644), mtime: SpinLock::new(now_ts()), dos_attrs: core::sync::atomic::AtomicU32::new(0), seals: SpinLock::new(None) })
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum FsError { NotFound, NotDir, IsDir, Exists, ReadOnly, Invalid, Io, Quota }
impl FsError {
    pub fn errno(self) -> i64 {
        use crate::syscall::*;
        match self { FsError::NotFound => ENOENT, FsError::NotDir => ENOTDIR, FsError::IsDir => EISDIR, FsError::Exists => EEXIST, FsError::ReadOnly => EPERM, FsError::Invalid => EINVAL, FsError::Io => EIO, FsError::Quota => ENOSPC }
    }
}

pub fn components(path: &str) -> Result<Vec<&str>, FsError> {
    if !path.starts_with('/') { return Err(FsError::Invalid); }
    let mut out = Vec::new();
    for c in path.split('/') {
        match c { "" | "." => {}, ".." => { out.pop(); }, c if c.len() > 255 => return Err(FsError::Invalid), c => out.push(c) }
    }
    Ok(out)
}

pub fn lookup(path: &str) -> Result<Arc<Node>, FsError> {
    let mut n = root();
    for c in components(path)? {
        let next = match &n.kind { Kind::Dir(ch) => ch.lock().get(c).cloned().ok_or(FsError::NotFound)?, Kind::File(_) => return Err(FsError::NotDir) };
        n = next;
    }
    Ok(n)
}
fn parent_of(path: &str) -> Result<(Arc<Node>, String), FsError> {
    let mut c = components(path)?;
    let name = c.pop().ok_or(FsError::Invalid)?.to_string();
    let mut n = root();
    for part in c {
        let next = match &n.kind { Kind::Dir(ch) => ch.lock().get(part).cloned().ok_or(FsError::NotFound)?, Kind::File(_) => return Err(FsError::NotDir) };
        n = next;
    }
    Ok((n, name))
}
fn insert(path: &str, node: Arc<Node>, system: bool) -> Result<Arc<Node>, FsError> {
    let (p, name) = parent_of(path)?;
    if p.readonly && !system { return Err(FsError::ReadOnly); }
    match &p.kind {
        Kind::Dir(ch) => { let mut ch = ch.lock(); if ch.contains_key(&name) { return Err(FsError::Exists); } ch.insert(name, node.clone()); touch(); Ok(node) }
        Kind::File(_) => Err(FsError::NotDir),
    }
}
pub fn mkdir(path: &str) -> Result<(), FsError> {
    insert(path, new_dir(false), false)?;
    notify_watch(hkos_kernel::fs_watch::WatchEventKind::Mkdir, path, true);
    Ok(())
}
fn owned(mut n: Node, uid: u32, gid: u32) -> Arc<Node> { n.uid = uid; n.gid = gid; Arc::new(n) }
fn new_dir_as(uid: u32, gid: u32) -> Arc<Node> { owned(Node { kind: Kind::Dir(SpinLock::new(BTreeMap::new())), readonly: false, uid: 0, gid: 0, mode: SpinLock::new(0o755), mtime: SpinLock::new(now_ts()), dos_attrs: core::sync::atomic::AtomicU32::new(0), seals: SpinLock::new(None) }, uid, gid) }
fn new_file_as(uid: u32, gid: u32) -> Arc<Node> { owned(Node { kind: Kind::File(SpinLock::new(FileData { bytes: ChunkedBytes::new(), backing: None, secondary: None, iso_extent: None, loaded: true, size_hint: 0 })), readonly: false, uid: 0, gid: 0, mode: SpinLock::new(0o644), mtime: SpinLock::new(now_ts()), dos_attrs: core::sync::atomic::AtomicU32::new(0), seals: SpinLock::new(None) }, uid, gid) }
/// Create a symbolic link owned by the caller (checked like file creation).
pub fn symlink_as(path: &str, target: &str, uid: u32, gid: u32) -> Result<(), FsError> {
    if target.is_empty() || target.len() > 4095 || target.contains('\0') { return Err(FsError::Invalid); }
    writable_parent(path, uid, gid)?;
    let n = new_file_as(uid, gid);
    if let Kind::File(d) = &n.kind { let mut d = d.lock(); d.bytes = ChunkedBytes::from_vec(target.as_bytes().to_vec()); d.size_hint = target.len(); }
    *n.mode.lock() = MODE_SYMLINK | 0o777;
    account_restore(uid, 0);
    insert(path, n, false).map(|_| ())
}
/// Read-only symbolic link from the initramfs.
pub fn add_system_symlink(path: &str, target: &str) -> Result<(), FsError> {
    if let Some(i) = path.rfind('/') { if i > 0 { mkdir_p_system(&path[..i], true); } }
    let n = new_file(target.as_bytes().to_vec(), true); *n.mode.lock() = MODE_SYMLINK | 0o777;
    insert(path, n, true).map(|_| ())
}
/// Detached read-only nodes for synthetic trees such as the Linux /proc view (never inserted in the VFS).
pub fn memory_file(data: Vec<u8>, mode: u16) -> Arc<Node> { let n = new_file(data, true); *n.mode.lock() = mode; n }
pub fn memory_dir(children: Vec<(String, Arc<Node>)>) -> Arc<Node> { let d = new_dir(true); if let Kind::Dir(c) = &d.kind { c.lock().extend(children); } d }
/// Detached writable file for memfd_create (lives in RAM, never in the namespace; quota-exempt owner).
pub fn anon_file() -> Arc<Node> { let n = new_file_as(0, 0); *n.mode.lock() = 0o666; n }
pub fn create(path: &str) -> Result<Arc<Node>, FsError> { insert(path, new_file(Vec::new(), false), false) }
pub fn mkdir_p_system(path: &str, readonly: bool) {
    let mut cur = String::new();
    if let Ok(c) = components(path) { for part in c { cur.push('/'); cur.push_str(part); if lookup(&cur).is_err() { let _ = insert(&cur, new_dir(readonly), true); } } }
}
/// Publish a fully staged read-only import in one namespace insertion.
pub fn publish_readonly_tree(path: &str, entries: Vec<foreign::SecondaryEntry>) -> Result<(), FsError> {
    fn build(entries: Vec<foreign::SecondaryEntry>) -> Arc<Node> {
        let dir = new_dir(true);
        if let Kind::Dir(children) = &dir.kind {
            let mut children = children.lock();
            for e in entries {
                children.insert(e.name, if let Some(handle) = e.file {
                    let n = new_file(Vec::new(), true);
                    if let Kind::File(f) = &n.kind { let mut f = f.lock(); f.secondary = Some(handle); f.loaded = false; f.size_hint = handle.size; }
                    n
                } else { build(e.children) });
            }
        }
        dir
    }
    if !path.starts_with("/mnt/") { return Err(FsError::Invalid); }
    insert(path, build(entries), true).map(|_| ())
}
pub fn add_system_file(path: &str, data: Vec<u8>, readonly: bool) -> Result<(), FsError> {
    if let Some(i) = path.rfind('/') { if i > 0 { mkdir_p_system(&path[..i], readonly); } }
    insert(path, new_file(data, readonly), true).map(|_| ())
}
pub fn add_lazy_file(path: &str, ino: u32, size: usize, mode: u16, uid: u32, gid: u32) -> Result<(), FsError> {
    if let Some(i) = path.rfind('/') { if i > 0 { mkdir_p_system(&path[..i], false); } }
    account_restore(uid, size);
    if let Ok(existing) = lookup(path) {
        if existing.readonly { return Err(FsError::Exists); }
        if let Kind::File(f) = &existing.kind {
            *f.lock() = FileData { bytes: ChunkedBytes::new(), backing: Some(ino), secondary: None, iso_extent: None, loaded: false, size_hint: size };
            if mode != 0 { *existing.mode.lock() = mode & (0o777 | MODE_SYMLINK); }
            return Ok(());
        }
        return Err(FsError::Exists);
    }
    let node = Arc::new(Node { kind: Kind::File(SpinLock::new(FileData { bytes: ChunkedBytes::new(), backing: Some(ino), secondary: None, iso_extent: None, loaded: false, size_hint: size })), readonly: false,
        uid: if mode == 0 { 1000 } else { uid }, gid: if mode == 0 { 1000 } else { gid }, mode: SpinLock::new(if mode == 0 { 0o644 } else { mode & (0o777 | MODE_SYMLINK) }), mtime: SpinLock::new(now_ts()), dos_attrs: core::sync::atomic::AtomicU32::new(0), seals: SpinLock::new(None) });
    insert(path, node, true).map(|_| ())
}
pub fn read_all(path: &str) -> Result<Vec<u8>, FsError> {
    let n = lookup(path)?;
    if let Kind::File(d) = &n.kind {
        let iso = d.lock().iso_extent.clone();
        if let Some(mapping) = iso {
            let mut out = Vec::new();
            out.try_reserve_exact(mapping.size).map_err(|_| FsError::Quota)?;
            out.resize(mapping.size, 0);
            let got = read_iso_mapping(&mapping, 0, &mut out)?;
            out.truncate(got);
            return Ok(out);
        }
    }
    n.ensure_loaded()?;
    match &n.kind { Kind::File(d) => d.lock().bytes.try_to_vec(), Kind::Dir(_) => Err(FsError::IsDir) }
}
pub fn read_range(path: &str, offset: usize, len: usize) -> Result<Vec<u8>, FsError> {
    let n = lookup(path)?;
    if let Kind::File(d) = &n.kind {
        let iso = d.lock().iso_extent.clone();
        if let Some(mapping) = iso {
            let avail = mapping.size.saturating_sub(offset).min(len);
            let mut out = Vec::new();
            out.try_reserve_exact(avail).map_err(|_| FsError::Quota)?;
            out.resize(avail, 0);
            let got = read_iso_mapping(&mapping, offset, &mut out)?;
            out.truncate(got);
            return Ok(out);
        }
    }
    n.ensure_loaded()?;
    match &n.kind {
        Kind::File(d) => {
            let guard = d.lock();
            let avail = guard.bytes.len().saturating_sub(offset).min(len);
            let mut out = Vec::new();
            out.try_reserve_exact(avail).map_err(|_| FsError::Quota)?;
            out.resize(avail, 0);
            let got = guard.bytes.read_into(offset, &mut out);
            out.truncate(got);
            Ok(out)
        }
        Kind::Dir(_) => Err(FsError::IsDir),
    }
}
pub fn read_at_node(node: &Arc<Node>, offset: usize, dst: &mut [u8]) -> Result<usize, FsError> {
    if let Kind::File(d) = &node.kind {
        let iso = d.lock().iso_extent.clone();
        if let Some(mapping) = iso { return read_iso_mapping(&mapping, offset, dst); }
    }
    node.ensure_loaded()?;
    match &node.kind {
        Kind::File(d) => Ok(d.lock().bytes.read_into(offset, dst)),
        Kind::Dir(_) => Err(FsError::IsDir),
    }
}
pub fn list(path: &str) -> Result<Vec<(String, bool, usize)>, FsError> {
    let n = lookup(path)?;
    match &n.kind { Kind::Dir(ch) => Ok(ch.lock().iter().map(|(k, v)| (k.clone(), v.is_dir(), v.size())).collect()), Kind::File(_) => Err(FsError::NotDir) }
}
pub fn list_as(path: &str, uid: u32, gid: u32) -> Result<Vec<(String, bool, usize)>, FsError> {
    traverse(path, uid, gid)?; let n = lookup(path)?;
    if !n.is_dir() { return Err(FsError::NotDir); }
    if !allowed(&n, uid, gid, 4) { return Err(FsError::ReadOnly); }
    let mut entries = list(path)?;
    if let Some(live) = foreign::directory_entries(&alloc::format!("/{}", components(path)?.join("/"))) {
        let live = live?;
        // Keep only authorized imported nodes until live node creation is implemented.
        entries.retain_mut(|(name, dir, size)| {
            if let Some((_, _, current_size)) = live.iter().find(|(current, is_dir, _)| current == name && is_dir == dir) {
                *size = *current_size; true
            } else { false }
        });
    }
    Ok(entries)
}
/// Kernel-only: create a directory owned by `uid` without checking the caller (account homes).
pub fn mkdir_owned_system(path: &str, uid: u32, gid: u32) -> Result<(), FsError> { insert(path, new_dir_as(uid, gid), false).map(|_| ()) }
pub fn mkdir_as(path: &str, uid: u32, gid: u32) -> Result<(), FsError> {
    mkdir_as_mode(path, uid, gid, 0o755)
}
pub fn mkdir_as_mode(path: &str, uid: u32, gid: u32, mode: u16) -> Result<(), FsError> {
    writable_parent(path, uid, gid)?;
    let node = new_dir_as(uid, gid); *node.mode.lock() = mode & 0o777;
    let canonical = alloc::format!("/{}", components(path)?.join("/"));
    if canonical.starts_with("/mnt/") {
        if let Some(res) = foreign::fat32_mkdir(&canonical) { res?; }
    }
    insert(path, node, false)?;
    notify_watch(hkos_kernel::fs_watch::WatchEventKind::Mkdir, path, true);
    Ok(())
}
pub fn remove_as(path: &str, uid: u32, gid: u32) -> Result<(), FsError> {
    writable_parent(path, uid, gid)?; remove(path)
}
/// Atomically rename a file or same-parent directory within the in-memory namespace.
/// Locks both parent directories in address order; failed validation changes neither name.
pub fn rename_file_as(src: &str, dst: &str, uid: u32, gid: u32, noreplace: bool) -> Result<(), FsError> {
    writable_parent(src, uid, gid)?;
    writable_parent(dst, uid, gid)?;
    let canonical_src = alloc::format!("/{}", components(src)?.join("/"));
    let canonical_dst = alloc::format!("/{}", components(dst)?.join("/"));
    let src_is_foreign = foreign::mounted_disk_path(&canonical_src);
    let dst_is_foreign = foreign::mounted_disk_path(&canonical_dst);
    if src_is_foreign || dst_is_foreign {
        let src_parent = canonical_src.rsplit_once('/').map(|(p,_)| p).unwrap_or("");
        let dst_parent = canonical_dst.rsplit_once('/').map(|(p,_)| p).unwrap_or("");
        if !src_is_foreign || !dst_is_foreign || src_parent != dst_parent {
            return Err(FsError::Invalid);
        }
        let new_name = canonical_dst.rsplit('/').next().unwrap_or("");
        foreign::fat32_rename(&canonical_src, new_name)
            .ok_or(FsError::ReadOnly)??;
    }
    let (sp, sn) = parent_of(src)?;
    let (dp, dn) = parent_of(dst)?;
    let (Kind::Dir(sc), Kind::Dir(dc)) = (&sp.kind, &dp.kind) else { return Err(FsError::NotDir); };
    fn validate(source: &Arc<Node>, dest: Option<&Arc<Node>>, noreplace: bool) -> Result<bool, FsError> {
        if source.readonly { return Err(FsError::ReadOnly); }
        if let Some(d) = dest {
            if noreplace { return Err(FsError::Exists); }
            if d.is_dir() || source.is_dir() { return Err(FsError::IsDir); }
            if d.readonly { return Err(FsError::ReadOnly); }
            if Arc::ptr_eq(source, d) { return Ok(false); }
        }
        Ok(true)
    }
    let (removed, was_dir) = if Arc::ptr_eq(&sp, &dp) {
        let mut children = sc.lock();
        let source = children.get(&sn).cloned().ok_or(FsError::NotFound)?;
        let is_dir = source.is_dir();
        if sn == dn { return if noreplace { Err(FsError::Exists) } else { Ok(()) }; }
        if !validate(&source, children.get(&dn), noreplace)? { return Ok(()); }
        children.remove(&sn);
        (children.insert(dn, source), is_dir)
    } else {
        // All cross-directory renames acquire locks in the same order.
        let (first, second, source_first) = if node_key(&sp) < node_key(&dp) { (sc, dc, true) } else { (dc, sc, false) };
        let mut a = first.lock(); let mut b = second.lock();
        let (source_children, dest_children) = if source_first { (&mut *a, &mut *b) } else { (&mut *b, &mut *a) };
        let source = source_children.get(&sn).cloned().ok_or(FsError::NotFound)?;
        // Cross-parent directory moves need namespace-wide ancestry serialization.
        if source.is_dir() { return Err(FsError::Invalid); }
        if !validate(&source, dest_children.get(&dn), noreplace)? { return Ok(()); }
        source_children.remove(&sn);
        (dest_children.insert(dn, source), false)
    };
    touch();
    if let Some(node) = removed {
        // Replacement is an unlink, not a move to the Recycle Bin.
        let mut links = LINKS.lock(); let key = node_key(&node);
        if let Some(count) = links.get_mut(&key) { *count -= 1; if *count == 0 { links.remove(&key); } }
        else { drop(links); release_owner(&node); }
    }
    notify_rename(src, dst, was_dir);
    Ok(())
}
/// Resolve the actual destination mount before staging any data. Unknown limits
/// remain unknown; a recognized format never implies a writable driver.
fn copy_destination(path: &str) -> Result<hkos_kernel::drive_letters::Volume, FsError> {
    let parts = components(path)?;
    if parts.is_empty() || parts.iter().any(|p| p.contains('\0')) { return Err(FsError::Invalid); }
    let normalized = alloc::format!("/{}", parts.join("/"));
    let volumes: Vec<_> = foreign::drives().into_iter().map(|d| d.vol).collect();
    let volume = hkos_kernel::drive_letters::volume_for_path(&volumes, &normalized).ok_or(FsError::NotFound)?;
    if !volume.accepts_copy() { return Err(FsError::ReadOnly); }
    Ok(volume.clone())
}
fn copy_size_preflight(volume: &hkos_kernel::drive_letters::Volume, size: usize, uid: u32) -> Result<(), FsError> {
    if volume.max_file_bytes().is_some_and(|max| size as u64 > max) { return Err(FsError::Invalid); }
    if size as u64 > quota_available(uid) { return Err(FsError::Quota); }
    // The non-persistent fallback stages file contents in RAM.
    if size != 0 { reserve_growth(size)?; }
    Ok(())
}
/// Stage a regular file outside the namespace and publish only after complete I/O.
/// Atomic namespace publication, not a durable on-disk transaction.
pub fn copy_atomic_as(src: &str, dst: &str, uid: u32, gid: u32, noreplace: bool) -> Result<(), FsError> {
    copy_controlled_as(src, dst, uid, gid, noreplace, |_, _| true)
}
/// Callback returns false to abort before namespace publication.
pub fn copy_controlled_as(src: &str, dst: &str, uid: u32, gid: u32, noreplace: bool, mut progress: impl FnMut(usize, usize) -> bool) -> Result<(), FsError> {
    let volume = copy_destination(dst)?;
    let input = open_as(src, 0, uid, gid)?;
    if input.node.is_dir() || input.node.is_symlink() { return Err(FsError::Invalid); }
    writable_parent(dst, uid, gid)?;
    let (parent, name) = parent_of(dst)?;
    let Kind::Dir(children) = &parent.kind else { return Err(FsError::NotDir); };
    let check = |old: Option<&Arc<Node>>| -> Result<(), FsError> {
        if let Some(n) = old {
            if noreplace { return Err(FsError::Exists); }
            if n.is_dir() || n.is_symlink() || n.readonly || !allowed(n, uid, gid, 2) || Arc::ptr_eq(n, &input.node) { return Err(FsError::Invalid); }
        }
        Ok(())
    };
    let expected = children.lock().get(&name).cloned();
    check(expected.as_ref())?;
    let mut live = foreign::copy_source(src).transpose()?;
    let size = live.as_ref().map_or_else(|| input.node.size(), |b| b.size());
    let mode = *input.node.mode.lock() & 0o777;
    let primary_backing = if live.is_none() && nlink(&input.node) == 1 {
        match &input.node.kind {
            Kind::File(file) => {
                let file = file.lock();
                if !file.loaded && file.secondary.is_none() {
                    file.backing.map(|ino| (ino, file.size_hint))
                } else { None }
            }
            Kind::Dir(_) => None,
        }
    } else { None };
    let primary_path = if primary_backing.is_some() {
        Some(alloc::format!("/{}", components(src)?.join("/")))
    } else { None };
    let stream_to_disk = hkos_kernel::disk_safety::persistent_path(dst) && persist::mounted();
    // Keep this guard until the destination is visible, including touch().
    let _publication = stream_to_disk.then(|| persist::SYNC_LOCK.lock());
    if stream_to_disk {
        if volume.max_file_bytes().is_some_and(|max| size as u64 > max) { return Err(FsError::Invalid); }
        if !progress(0, size) { return Err(FsError::Invalid); }
        if copy_destination(dst)? != volume { return Err(FsError::Io); }
        writable_parent(dst, uid, gid)?;
        let (current_parent, _) = parent_of(dst)?;
        if !Arc::ptr_eq(&parent, &current_parent) { return Err(FsError::Io); }
        let mut ch = children.lock();
        let current = ch.get(&name);
        check(current)?;
        match (expected.as_ref(), current) {
            (None, None) => {},
            (Some(a), Some(b)) if Arc::ptr_eq(a,b) => {},
            _ => return Err(FsError::Exists),
        }
        charge(uid, 0, size)?;
        let stage_dir = loop {
            let candidate = persist::new_copy_stage_path();
            match persist::create_copy_stage_dir(&candidate, 0o700, 0, 0, now_ts()) {
                Ok(()) => break candidate,
                Err(FsError::Exists) => continue,
                Err(error) => {
                    charge(uid, size, 0)?;
                    return Err(error);
                }
            }
        };
        let stage_file = alloc::format!("{}/payload", stage_dir);
        let copy = if let (Some((source_ino, source_size)), Some(source_path)) = (primary_backing, primary_path.as_deref()) {
            if source_size != size {
                Err(FsError::Io)
            } else {
                persist::stream_copy_from_backing_to_disk(source_path, source_ino, &stage_file, size, mode, uid, gid, now_ts(), |copied, total| {
                    let keep_going = progress(copied, total);
                    crate::sched::yield_now();
                    keep_going
                })
            }
        } else {
            let mut copied = 0usize;
            persist::stream_copy_to_disk(&stage_file, size, mode, uid, gid, now_ts(), |out| {
                let mut filled = 0usize;
                while filled < out.len() {
                    let want = (out.len() - filled).min(65536);
                    let b = match &mut live {
                        Some(data) => data.read(want)?,
                        None => input.read_for_copy(want)?,
                    };
                    if b.is_empty() || b.len() > want { return Err(FsError::Io); }
                    out[filled..filled + b.len()].copy_from_slice(&b);
                    filled += b.len();
                    copied = copied.checked_add(b.len()).ok_or(FsError::Invalid)?;
                    if !progress(copied, size) { return Err(FsError::Invalid); }
                    crate::sched::yield_now();
                };
                if live.is_none() && copied == size && input.node.size() != size { return Err(FsError::Io); }
                Ok(())
            })
        };
        let ino = match copy {
            Ok(ino) => ino,
            Err(e) => {
                if let Err(cleanup) = persist::remove_copy_stage(&stage_dir) {
                    crate::kprintln!("HKOS_COPY_STAGE_CLEANUP_FAILED stage={} error={:?}", stage_dir, cleanup);
                }
                charge(uid, size, 0)?;
                return Err(e);
            }
        };
        if let Err(error) = persist::publish_copy_stage(&stage_file, dst, !noreplace) {
            if let Err(cleanup) = persist::remove_copy_stage(&stage_dir) {
                crate::kprintln!("HKOS_COPY_STAGE_CLEANUP_FAILED stage={} error={:?}", stage_dir, cleanup);
            }
            charge(uid, size, 0)?;
            return Err(error);
        }
        if let Err(cleanup) = persist::remove_copy_stage(&stage_dir) {
            crate::kprintln!("HKOS_COPY_STAGE_CLEANUP_FAILED stage={} error={:?}", stage_dir, cleanup);
        }
        let node = owned(Node {
            kind: Kind::File(SpinLock::new(FileData { bytes: ChunkedBytes::new(), backing: Some(ino), secondary: None, iso_extent: None, loaded: false, size_hint: size })),
            readonly: false,
            uid: 0,
            gid: 0,
            mode: SpinLock::new(mode),
            mtime: SpinLock::new(now_ts()),
            dos_attrs: core::sync::atomic::AtomicU32::new(0), seals: SpinLock::new(None),
        }, uid, gid);
        let old = ch.insert(name, node);
        touch();
        if let Some(old) = old {
            let mut links = LINKS.lock(); let key = node_key(&old);
            if let Some(count) = links.get_mut(&key) { *count -= 1; if *count == 0 { links.remove(&key); } }
            else { drop(links); release_owner(&old); }
        }
        return Ok(());
    }
    let node = new_file_as(uid, gid);
    let output = open_new(dst, node.clone(), O_WRITE, uid)?;
    let stage = (|| {
        copy_size_preflight(&volume, size, uid)?;
        let mut remaining = size;
        if !progress(0, size) { return Err(FsError::Invalid); }
        while remaining != 0 {
            let b = match &mut live {
                Some(data) => data.read(remaining.min(65536))?,
                None => input.read_for_copy(remaining.min(65536))?,
            };
            if b.is_empty() || b.len() > remaining { return Err(FsError::Io); }
            if output.write(&b)? != b.len() { return Err(FsError::Io); }
            remaining -= b.len();
            if !progress(size - remaining, size) { return Err(FsError::Invalid); }
            crate::sched::yield_now();
        }
        if live.is_none() && input.node.size() != size { return Err(FsError::Io); }
        *node.mode.lock() = mode;
        Ok(())
    })();
    if let Err(e) = stage { release_owner(&node); return Err(e); }
    let result = (|| {
        if copy_destination(dst)? != volume { return Err(FsError::Io); }
        writable_parent(dst, uid, gid)?;
        let (current_parent, _) = parent_of(dst)?;
        if !Arc::ptr_eq(&parent, &current_parent) { return Err(FsError::Io); }
        let mut ch = children.lock();
        let current = ch.get(&name);
        check(current)?;
        match (expected.as_ref(), current) {
            (None, None) => {},
            (Some(a), Some(b)) if Arc::ptr_eq(a,b) => {},
            _ => return Err(FsError::Exists),
        }
        Ok(ch.insert(name, node.clone()))
    })();
    match result {
        Ok(old) => {
            touch();
            if let Some(old) = old {
                let mut links = LINKS.lock(); let key = node_key(&old);
                if let Some(count) = links.get_mut(&key) { *count -= 1; if *count == 0 { links.remove(&key); } }
                else { drop(links); release_owner(&old); }
            }
            Ok(())
        }
        Err(e) => { release_owner(&node); Err(e) }
    }
}
/// Copy a directory into detached VFS/storage staging; publish only after every
/// child succeeds. Traversal is bounded, and symlinks are refused.
pub fn copy_tree_as(src: &str, dst: &str, uid: u32, gid: u32, mut progress: impl FnMut(usize, usize) -> bool) -> Result<(), FsError> {
    traverse(src, uid, gid)?;
    let source = lookup(src)?;
    if !source.is_dir() { return copy_controlled_as(src, dst, uid, gid, true, progress); }
    let sc = components(src)?; let dc = components(dst)?;
    if dc.starts_with(&sc) { return Err(FsError::Invalid); }
    if persist::mounted() && hkos_kernel::disk_safety::persistent_path(dst) {
        return copy_tree_to_persistent(src, dst, source, uid, gid, &mut progress);
    }
    writable_parent(dst, uid, gid)?;
    let (parent, name) = parent_of(dst)?;
    let Kind::Dir(children) = &parent.kind else { return Err(FsError::NotDir); };
    if children.lock().contains_key(&name) { return Err(FsError::Exists); }
    let volume = copy_destination(dst)?;
    let staged = new_dir_as(uid, gid);
    let mut charged = Vec::new();
    let mut count = 0usize; let mut copied = 0usize;
    fn walk(src: &str, dest: &Arc<Node>, volume: &hkos_kernel::drive_letters::Volume, uid: u32, gid: u32, depth: usize, count: &mut usize, copied: &mut usize, charged: &mut Vec<Arc<Node>>, progress: &mut impl FnMut(usize, usize) -> bool) -> Result<(), FsError> {
        if depth > 32 { return Err(FsError::Invalid); }
        access(src, uid, gid, 5)?;
        let Kind::Dir(out) = &dest.kind else { return Err(FsError::NotDir); };
        for (name, _, _) in list_as(src, uid, gid)? {
            *count += 1;
            if *count > 4096 || !progress(*copied, 0) { return Err(FsError::Invalid); }
            let path = alloc::format!("{}/{}", src.trim_end_matches('/'), name);
            traverse(&path, uid, gid)?;
            let n = lookup(&path)?;
            if n.is_symlink() { return Err(FsError::Invalid); }
            let child = if n.is_dir() {
                let child = new_dir_as(uid, gid);
                walk(&path, &child, volume, uid, gid, depth+1, count, copied, charged, progress)?;
                child
            } else {
                let input = open_as(&path, 0, uid, gid)?;
                if !Arc::ptr_eq(&input.node, &n) { return Err(FsError::Io); }
                let child = new_file_as(uid, gid);
                charged.push(child.clone());
                let output = open_new(&path, child.clone(), O_WRITE, uid)?;
                let mut live = foreign::copy_source(&path).transpose()?;
                let size = live.as_ref().map_or_else(|| n.size(), |b| b.size());
                copy_size_preflight(volume, size, uid)?;
                let mut remaining = size;
                while remaining != 0 {
                    let b = match &mut live {
                        Some(data) => data.read(remaining.min(65536))?,
                        None => input.read_for_copy(remaining.min(65536))?,
                    };
                    if b.is_empty() || b.len() > remaining || output.write(&b)? != b.len() { return Err(FsError::Io); }
                    remaining -= b.len(); *copied = copied.checked_add(b.len()).ok_or(FsError::Invalid)?;
                    if !progress(*copied, 0) { return Err(FsError::Invalid); }
                    crate::sched::yield_now();
                }
                if live.is_none() && n.size() != size { return Err(FsError::Io); }
                *child.mode.lock() = *n.mode.lock() & 0o777;
                child
            };
            out.lock().insert(name, child);
            crate::sched::yield_now();
        }
        Ok(())
    }
    let result = (|| {
        walk(src, &staged, &volume, uid, gid, 0, &mut count, &mut copied, &mut charged, &mut progress)?;
        if !progress(copied, copied) { return Err(FsError::Invalid); }
        if copy_destination(dst)? != volume { return Err(FsError::Io); }
        writable_parent(dst, uid, gid)?;
        if !Arc::ptr_eq(&parent, &parent_of(dst)?.0) { return Err(FsError::Io); }
        let mut ch = children.lock();
        if ch.contains_key(&name) { return Err(FsError::Exists); }
        ch.insert(name, staged.clone());
        touch(); Ok(())
    })();
    if result.is_err() { for n in charged { release_owner(&n); } }
    result
}

struct TreeCopyEntry {
    source_path: String,
    relative_path: String,
    source: Arc<Node>,
    directory: bool,
    size: usize,
    mode: u16,
    mtime: u64,
    backing: Option<u32>,
    destination: Arc<Node>,
}

fn copy_tree_to_persistent(
    src: &str,
    dst: &str,
    source_root: Arc<Node>,
    uid: u32,
    gid: u32,
    progress: &mut impl FnMut(usize, usize) -> bool,
) -> Result<(), FsError> {
    let volume = copy_destination(dst)?;
    let _serial = persist::SYNC_LOCK.lock();
    let vfs_generation = DIRTY.load(core::sync::atomic::Ordering::SeqCst);
    let root_mode = *source_root.mode.lock() & 0o777;
    let root_mtime = source_root.mtime();
    writable_parent(dst, uid, gid)?;
    let (parent, name) = parent_of(dst)?;
    let Kind::Dir(children) = &parent.kind else { return Err(FsError::NotDir); };
    if children.lock().contains_key(&name) { return Err(FsError::Exists); }

    fn gather(
        path: &str,
        relative: &str,
        uid: u32,
        gid: u32,
        depth: usize,
        count: &mut usize,
        total: &mut usize,
        entries: &mut Vec<TreeCopyEntry>,
    ) -> Result<(), FsError> {
        if depth > 32 { return Err(FsError::Invalid); }
        access(path, uid, gid, 5)?;
        for (child_name, _, _) in list_as(path, uid, gid)? {
            *count = count.checked_add(1).ok_or(FsError::Invalid)?;
            if *count > 4096 { return Err(FsError::Invalid); }
            let child_path = alloc::format!("{}/{}", path.trim_end_matches('/'), child_name);
            traverse(&child_path, uid, gid)?;
            let node = lookup(&child_path)?;
            if node.is_symlink() { return Err(FsError::Invalid); }
            let child_relative = if relative.is_empty() {
                child_name
            } else {
                alloc::format!("{}/{}", relative, child_name)
            };
            if node.is_dir() {
                let mode = *node.mode.lock() & 0o777;
                let mtime = node.mtime();
                entries.push(TreeCopyEntry {
                    source_path: child_path.clone(),
                    relative_path: child_relative.clone(),
                    source: node,
                    directory: true,
                    size: 0,
                    mode,
                    mtime,
                    backing: None,
                    destination: new_dir_as(uid, gid),
                });
                let directory = entries.last().ok_or(FsError::Io)?.destination.clone();
                *directory.mode.lock() = mode;
                *directory.mtime.lock() = mtime;
                gather(&child_path, &child_relative, uid, gid, depth + 1, count, total, entries)?;
            } else {
                access(&child_path, uid, gid, 4)?;
                let size = node.size();
                *total = total.checked_add(size).ok_or(FsError::Invalid)?;
                let mode = *node.mode.lock() & 0o777;
                let mtime = node.mtime();
                let backing = match &node.kind {
                    Kind::File(file) => {
                        let file = file.lock();
                        if !file.loaded && file.secondary.is_none() && nlink(&node) == 1 {
                            file.backing
                        } else {
                            None
                        }
                    }
                    Kind::Dir(_) => None,
                };
                let destination = owned(Node {
                    kind: Kind::File(SpinLock::new(FileData {
                        bytes: ChunkedBytes::new(),
                        backing: None,
                        secondary: None,
                        iso_extent: None,
                        loaded: false,
                        size_hint: size,
                    })),
                    readonly: false,
                    uid: 0,
                    gid: 0,
                    mode: SpinLock::new(mode),
                    mtime: SpinLock::new(mtime),
                    dos_attrs: core::sync::atomic::AtomicU32::new(0),
                    seals: SpinLock::new(None),
                }, uid, gid);
                entries.push(TreeCopyEntry {
                    source_path: child_path,
                    relative_path: child_relative,
                    source: node,
                    directory: false,
                    size,
                    mode,
                    mtime,
                    backing,
                    destination,
                });
            }
        }
        Ok(())
    }

    let mut entries = Vec::new();
    let mut count = 0usize;
    let mut total = 0usize;
    gather(src, "", uid, gid, 0, &mut count, &mut total, &mut entries)?;
    let staged = new_dir_as(uid, gid);
    *staged.mode.lock() = root_mode;
    *staged.mtime.lock() = root_mtime;
    let mut directories = BTreeMap::new();
    directories.insert(String::new(), staged.clone());
    for entry in &entries {
        let (parent_path, leaf) = entry.relative_path.rsplit_once('/')
            .map_or(("", entry.relative_path.as_str()), |(parent, leaf)| (parent, leaf));
        let parent_node = directories.get(parent_path).ok_or(FsError::Io)?;
        let Kind::Dir(parent_children) = &parent_node.kind else { return Err(FsError::NotDir); };
        parent_children.lock().insert(String::from(leaf), entry.destination.clone());
        if entry.directory {
            directories.insert(entry.relative_path.clone(), entry.destination.clone());
        }
    }
    charge(uid, 0, total)?;
    let mut stage = String::new();
    let stage_result = (|| {
        if !progress(0, total) { return Err(FsError::Invalid); }
        loop {
            let candidate = persist::new_copy_stage_path();
            match persist::create_copy_stage_dir(&candidate, root_mode, uid, gid, root_mtime) {
                Ok(()) => { stage = candidate; break; }
                Err(FsError::Exists) => continue,
                Err(error) => return Err(error),
            }
        }
        let mut copied = 0usize;
        for entry in &entries {
            let target = alloc::format!("{}/{}", stage, entry.relative_path);
            if entry.directory {
                persist::create_copy_stage_dir(&target, entry.mode, uid, gid, entry.mtime)?;
                continue;
            }
            if volume.max_file_bytes().is_some_and(|max| entry.size as u64 > max) {
                return Err(FsError::Invalid);
            }
            if let Some(source_ino) = entry.backing {
                let source_path = alloc::format!("/{}", components(&entry.source_path)?.join("/"));
                let ino = persist::stream_copy_from_backing_to_disk(
                    &source_path, source_ino, &target, entry.size, entry.mode, uid, gid, entry.mtime,
                    |amount, _| {
                        let keep_going = progress(copied.saturating_add(amount), total);
                        crate::sched::yield_now();
                        keep_going
                    },
                )?;
                if !Arc::ptr_eq(&lookup(&entry.source_path)?, &entry.source)
                    || entry.source.size() != entry.size || entry.source.mtime() != entry.mtime {
                    return Err(FsError::Io);
                }
                if let Kind::File(file) = &entry.destination.kind {
                    let mut file = file.lock();
                    file.backing = Some(ino);
                    file.size_hint = entry.size;
                }
            } else {
                let input = open_as(&entry.source_path, 0, uid, gid)?;
                let mut live = foreign::copy_source(&entry.source_path).transpose()?;
                if live.is_none() && !entry.source.loaded() { entry.source.ensure_loaded()?; }
                let mut file_copied = 0usize;
                let ino = persist::stream_copy_to_disk(
                    &target, entry.size, entry.mode, uid, gid, entry.mtime,
                    |out| {
                        let mut filled = 0usize;
                        while filled < out.len() {
                            let want = (out.len() - filled).min(65536);
                            let bytes = match &mut live {
                                Some(source) => source.read(want)?,
                                None => input.read_for_copy(want)?,
                            };
                            if bytes.is_empty() || bytes.len() > want { return Err(FsError::Io); }
                            let end = filled.checked_add(bytes.len()).ok_or(FsError::Invalid)?;
                            out[filled..end].copy_from_slice(&bytes);
                            filled = end;
                            file_copied = file_copied.checked_add(bytes.len()).ok_or(FsError::Invalid)?;
                            if file_copied > entry.size
                                || !progress(copied.saturating_add(file_copied), total) {
                                return Err(FsError::Invalid);
                            }
                            crate::sched::yield_now();
                        }
                        Ok(())
                    },
                )?;
                if file_copied != entry.size || entry.source.size() != entry.size
                    || entry.source.mtime() != entry.mtime {
                    return Err(FsError::Io);
                }
                if let Kind::File(file) = &entry.destination.kind {
                    let mut file = file.lock();
                    file.backing = Some(ino);
                    file.size_hint = entry.size;
                }
            }
            copied = copied.checked_add(entry.size).ok_or(FsError::Invalid)?;
        }
        if !progress(total, total) { return Err(FsError::Invalid); }
        if DIRTY.load(core::sync::atomic::Ordering::SeqCst) != vfs_generation {
            return Err(FsError::Io);
        }
        if !Arc::ptr_eq(&lookup(src)?, &source_root)
            || *source_root.mode.lock() & 0o777 != root_mode
            || source_root.mtime() != root_mtime {
            return Err(FsError::Io);
        }
        for entry in &entries {
            if !Arc::ptr_eq(&lookup(&entry.source_path)?, &entry.source)
                || *entry.source.mode.lock() & 0o777 != entry.mode
                || entry.source.mtime() != entry.mtime
                || (!entry.directory && entry.source.size() != entry.size) {
                return Err(FsError::Io);
            }
        }
        if copy_destination(dst)? != volume { return Err(FsError::Io); }
        writable_parent(dst, uid, gid)?;
        if !Arc::ptr_eq(&parent, &parent_of(dst)?.0) { return Err(FsError::Io); }
        let mut ch = children.lock();
        if ch.contains_key(&name) { return Err(FsError::Exists); }
        persist::publish_copy_stage(&stage, dst, false)?;
        ch.insert(name, staged.clone());
        touch();
        Ok(())
    })();
    if let Err(error) = stage_result {
        if !stage.is_empty() {
            if let Err(cleanup) = persist::remove_copy_stage(&stage) {
                crate::kprintln!("HKOS_COPY_STAGE_CLEANUP_FAILED stage={} error={:?}", stage, cleanup);
            }
        }
        if let Err(rollback) = charge(uid, total, 0) {
            crate::kprintln!("HKOS_COPY_QUOTA_ROLLBACK_FAILED bytes={} error={:?}", total, rollback);
        }
        return Err(error);
    }
    Ok(())
}
pub fn chmod_as(path: &str, mode: u16, uid: u32, gid: u32) -> Result<(), FsError> {
    traverse(path, uid, gid)?; let n = lookup(path)?;
    if n.readonly || (uid != 0 && uid != n.uid) { return Err(FsError::ReadOnly); }
    if n.is_symlink() { return Ok(()); } // like Linux: a link's own mode is not changed
    *n.mode.lock() = mode & 0o777; touch(); Ok(())
}
pub fn stat_as(path: &str, uid: u32, gid: u32) -> Result<String, FsError> {
    traverse(path, uid, gid)?; let n = lookup(path)?;
    Ok(alloc::format!("path={} kind={} size={} uid={} gid={} mode={:03o} backing={} loaded={}\n", path, if n.is_dir() { "directory" } else { "file" }, n.size(), n.uid, n.gid, *n.mode.lock(), n.backing().is_some(), n.loaded()))
}
pub fn access(path: &str, uid: u32, gid: u32, need: u16) -> Result<(), FsError> {
    traverse(path, uid, gid)?; let n = lookup(path)?;
    if allowed(&n, uid, gid, need) { Ok(()) } else { Err(FsError::ReadOnly) }
}

fn tokens(data: &[u8]) -> Vec<String> {
    let mut out = Vec::new(); let mut word = Vec::new();
    for &b in data.iter().take(1024 * 1024) {
        if b.is_ascii_alphanumeric() || b == b'_' {
            if word.len() < 64 { word.push(b.to_ascii_lowercase()); }
        } else if !word.is_empty() {
            if let Ok(s) = String::from_utf8(core::mem::take(&mut word)) { if !out.contains(&s) { out.push(s); } }
        }
    }
    if !word.is_empty() { if let Ok(s) = String::from_utf8(word) { if !out.contains(&s) { out.push(s); } } }
    out
}
/// Search only readable files beneath searchable, readable directories. No global
/// content cache can disclose stale matches after a permission change or rename.
pub fn index_search(query: &str, uid: u32, gid: u32) -> String {
    let q = query.to_ascii_lowercase();
    let mut out = String::new();
    for root in ["/home", "/trash"] { search_directory(root, &q, uid, gid, &mut out); }
    out
}
fn search_directory(path: &str, query: &str, uid: u32, gid: u32, out: &mut String) {
    if access(path, uid, gid, 5).is_err() { return; }
    let Ok(dir) = lookup(path) else { return; };
    let Kind::Dir(children) = &dir.kind else { return; };
    let entries: Vec<_> = children.lock().iter().map(|(name, node)| (name.clone(), node.clone())).collect();
    for (name, node) in entries {
        let child = alloc::format!("{}/{}", path, name);
        if node.is_dir() { search_directory(&child, query, uid, gid, out); continue; }
        if access(&child, uid, gid, 4).is_err() || node.ensure_loaded().is_err() { continue; }
        let Kind::File(file) = &node.kind else { continue; };
        let matched = tokens(&file.lock().bytes.to_vec()).iter().any(|token| token == query);
        if matched && access(&child, uid, gid, 4).is_ok() { out.push_str(&child); out.push('\n'); }
    }
}
/// Delete moves user files to /trash (the Recycle Bin) unless already there.
/// Kernel-only: detach a whole system subtree (an unplugged drive's read-only import). Never used for user paths.
pub fn remove_system_tree(path: &str) -> Result<(), FsError> {
    if !path.starts_with("/mnt/") { return Err(FsError::Invalid); }
    let (p, name) = parent_of(path)?;
    match &p.kind { Kind::Dir(ch) => { ch.lock().remove(&name).ok_or(FsError::NotFound)?; touch(); Ok(()) } _ => Err(FsError::NotDir) }
}
pub fn remove(path: &str) -> Result<(), FsError> { remove_inner(path, true, None) }
/// Root-only permanent delete (package removal): skips the Recycle Bin.
pub fn remove_permanent_as(path: &str, uid: u32, gid: u32) -> Result<(), FsError> {
    if uid != 0 { return Err(FsError::ReadOnly); }
    writable_parent(path, uid, gid)?; remove_inner(path, false, None)
}
/// Type-checked removal: validate the target while holding its parent lock.
pub fn remove_typed_as(path: &str, uid: u32, gid: u32, directory: bool) -> Result<(), FsError> {
    writable_parent(path, uid, gid)?;
    remove_inner(path, true, Some(directory))
}
fn remove_inner(path: &str, trash: bool, directory: Option<bool>) -> Result<(), FsError> {
    let canonical = alloc::format!("/{}", components(path)?.join("/"));
    let (p, name) = parent_of(path)?;
    if p.readonly { return Err(FsError::ReadOnly); }
    {
        let Kind::Dir(ch) = &p.kind else { return Err(FsError::NotDir); };
        let ch = ch.lock();
        let n = ch.get(&name).cloned().ok_or(FsError::NotFound)?;
        if n.readonly { return Err(FsError::ReadOnly); }
        if let Some(want_dir) = directory {
            if want_dir != n.is_dir() { return Err(if want_dir { FsError::NotDir } else { FsError::IsDir }); }
        }
        if let Kind::Dir(c) = &n.kind {
            if !c.lock().is_empty() { return Err(FsError::Exists); }
        }
    }
    let mut is_fat32 = false;
    if canonical.starts_with("/mnt/") {
        if let Some(res) = foreign::fat32_delete(&canonical) {
            res?;
            is_fat32 = true;
        }
    }
    let node = match &p.kind {
        Kind::Dir(ch) => { let mut ch = ch.lock(); let n = ch.get(&name).cloned().ok_or(FsError::NotFound)?; if n.readonly { return Err(FsError::ReadOnly); } if let Some(want_dir) = directory { if want_dir != n.is_dir() { return Err(if want_dir { FsError::NotDir } else { FsError::IsDir }); } } if let Kind::Dir(c) = &n.kind { if !c.lock().is_empty() { return Err(FsError::Exists); } } ch.remove(&name); touch(); n },
        _ => return Err(FsError::NotDir),
    };
    let deleted_is_dir = node.is_dir();
    // Another name still refers to the data: drop only this name (no Recycle Bin copy, quota kept).
    { let mut l = LINKS.lock(); let k = node_key(&node); if let Some(c) = l.get_mut(&k) { *c -= 1; if *c == 0 { l.remove(&k); } drop(l); notify_watch(hkos_kernel::fs_watch::WatchEventKind::Delete, &canonical, deleted_is_dir); return Ok(()); } }
    if trash && !is_fat32 && !path.starts_with("/trash/") {
        let mut target = alloc::format!("/trash/{}", name); let mut k = 1;
        while lookup(&target).is_ok() { target = alloc::format!("/trash/{}.{}", name, k); k += 1; }
        if insert(&target, node.clone(), true).is_err() { release_owner(&node); }
    } else { release_owner(&node); }
    notify_watch(hkos_kernel::fs_watch::WatchEventKind::Delete, &canonical, deleted_is_dir);
    Ok(())
}

pub struct OpenFile { pub node: Arc<Node>, pub pos: SpinLock<usize>, pub writable: bool, pub path: String, pub caller_uid: u32 }
pub const O_WRITE: u64 = 1; pub const O_CREATE: u64 = 2; pub const O_TRUNC: u64 = 4; pub const O_APPEND: u64 = 8; pub const O_EXCL: u64 = 16;
fn allowed(node: &Node, uid: u32, gid: u32, need: u16) -> bool {
    hkos_kernel::authorization::file_access(node.uid, node.gid, *node.mode.lock(), uid, gid, need)
}
/// `/home/.hkos` holds system records (login hash, drive letters, desktop layout). Directory
/// ownership is not persisted, so the rule is by path: only root may see, create, change or remove anything there.
pub fn system_protected(path: &str) -> bool { components(path).is_ok_and(|c| c.len() >= 2 && c[0] == "home" && c[1] == ".hkos") }
fn traverse(path: &str, uid: u32, gid: u32) -> Result<(), FsError> {
    if uid != 0 && system_protected(path) { return Err(FsError::ReadOnly); }
    if !allowed(&root(), uid, gid, 1) { return Err(FsError::ReadOnly); }
    let c = components(path)?;
    for i in 0..c.len().saturating_sub(1) {
        let p = alloc::format!("/{}", c[..=i].join("/"));
        let n = lookup(&p)?;
        if !allowed(&n, uid, gid, 1) { return Err(FsError::ReadOnly); }
    }
    Ok(())
}
fn writable_parent(path: &str, uid: u32, gid: u32) -> Result<(), FsError> {
    traverse(path, uid, gid)?; let (p, _) = parent_of(path)?;
    if p.readonly || !allowed(&p, uid, gid, 3) { Err(FsError::ReadOnly) } else { Ok(()) }
}
pub fn open_as(path: &str, flags: u64, uid: u32, gid: u32) -> Result<Arc<OpenFile>, FsError> {
    open_impl(path, flags, uid, gid, true, 0o644)
}
/// A checked creation installs its final mode before making the node visible.
pub fn open_as_mode(path: &str, flags: u64, uid: u32, gid: u32, mode: u16) -> Result<Arc<OpenFile>, FsError> {
    open_impl(path, flags, uid, gid, true, mode)
}
pub fn open(path: &str, flags: u64) -> Result<Arc<OpenFile>, FsError> { open_impl(path, flags, 0, 0, false, 0o644) }
fn open_impl(path: &str, flags: u64, uid: u32, gid: u32, check: bool, mode: u16) -> Result<Arc<OpenFile>, FsError> {
    if check { traverse(path, uid, gid)?; }
    let node = match lookup(path) {
        Ok(_) if flags & (O_CREATE | O_EXCL) == (O_CREATE | O_EXCL) => return Err(FsError::Exists),
        Ok(n) => n,
        Err(FsError::NotFound) if flags & O_CREATE != 0 => {
            if check { writable_parent(path, uid, gid)?; }
            let (p, _) = parent_of(path)?;
            if p.readonly { return Err(FsError::ReadOnly); }
            if !p.is_dir() { return Err(FsError::NotDir); }
            let canonical = alloc::format!("/{}", components(path)?.join("/"));
            if canonical.starts_with("/mnt/") {
                if let Some(res) = foreign::fat32_create(&canonical, &[]) { res?; }
            }
            // A checked create belongs to the caller (root-created records stay root's).
            let n = if check { let n = new_file_as(uid, gid); *n.mode.lock() = mode & 0o777; insert(path, n, false)? } else { create(path)? };
            notify_watch(hkos_kernel::fs_watch::WatchEventKind::Create, &canonical, false);
            if check { return open_new(path, n, flags, uid); }
            n
        }
        Err(e) => return Err(e),
    };
    let writable = flags & O_WRITE != 0;
    if check && !allowed(&node, uid, gid, if writable { 2 } else { 4 }) { return Err(FsError::ReadOnly); }
    finish_open(path, node, flags, uid)
}
fn open_new(path: &str, node: Arc<Node>, flags: u64, uid: u32) -> Result<Arc<OpenFile>, FsError> {
    // Newly created nodes initially belong to the session user; finish_open applies truncation/append.
    finish_open(path, node, flags, uid)
}
fn finish_open(path: &str, node: Arc<Node>, flags: u64, uid: u32) -> Result<Arc<OpenFile>, FsError> {
    let writable = flags & O_WRITE != 0;
    if writable && node.readonly { return Err(FsError::ReadOnly); }
    if writable && node.is_dir() { return Err(FsError::IsDir); }
    if flags & O_TRUNC != 0 && writable {
        let canonical = alloc::format!("/{}", components(path)?.join("/"));
        node.ensure_loaded()?;
        if let Kind::File(d) = &node.kind {
            let mut data = d.lock();
            let old = data.bytes.len();
            charge(node.uid, old, 0)?;
            if canonical.starts_with("/mnt/") {
                if let Some(Err(e)) = foreign::fat32_write(&canonical, &[]) {
                    if charge(node.uid, 0, old).is_err() && old > 0 { account_restore(node.uid, old); }
                    return Err(e);
                }
            }
            data.bytes.clear(); data.size_hint = 0;
            drop(data); touch(); crate::mm::page_cache::invalidate(&node);
            notify_watch(hkos_kernel::fs_watch::WatchEventKind::Modify, &canonical, false);
        }
    }
    let pos = if flags & O_APPEND != 0 { node.size() } else { 0 };
    Ok(Arc::new(OpenFile { node, pos: SpinLock::new(pos), writable, path: path.into(), caller_uid: uid }))
}
impl OpenFile {
    // The block layer retires a disk before refresh removes its directory.
    // Reject even cached reads during this window, including through aliases.
    fn checked_path(&self) -> Result<String, FsError> {
        let path = alloc::format!("/{}", components(&self.path)?.join("/"));
        if foreign::mounted_disk_path(&path) {
            foreign::check_attached(&path)?;
            if !lookup(&path).is_ok_and(|n| Arc::ptr_eq(&n, &self.node)) {
                return Err(FsError::Io);
            }
        }
        Ok(path)
    }

    pub fn read(&self, max: usize) -> Result<Vec<u8>, FsError> {
        let canonical = self.checked_path()?;
        if let Kind::File(f) = &self.node.kind {
            let (secondary, iso) = { let g = f.lock(); (g.secondary, g.iso_extent.clone()) };
            if let Some(handle) = secondary {
                let mut pos = self.pos.lock();
                let bytes = handle.read(*pos, max)?; *pos += bytes.len(); return Ok(bytes);
            }
            if let Some(mapping) = iso {
                let mut pos = self.pos.lock();
                if *pos >= mapping.size || max == 0 { return Ok(Vec::new()); }
                let n = (mapping.size - *pos).min(max);
                let mut buf = alloc::vec![0u8; n];
                let got = read_iso_mapping(&mapping, *pos, &mut buf)?;
                buf.truncate(got);
                *pos += got;
                return Ok(buf);
            }
        }
        // Foreign handles must not silently return mount-time bytes.
        if !self.node.is_dir() {
            if let Some(result) = foreign::copy_source(&canonical) {
                let mut source = result?;
                let mut pos = self.pos.lock();
                if max == 0 || *pos >= source.size() { return Ok(Vec::new()); }
                if *pos != 0 { source.position(*pos)?; }
                let bytes = source.read(max.min(65536))?;
                *pos += bytes.len();
                return Ok(bytes);
            }
        }
        if foreign::mounted_disk_path(&canonical) { foreign::check_attached(&canonical)?; }
        self.node.ensure_loaded()?;
        match &self.node.kind {
            Kind::File(d) => { let d = d.lock(); let mut p = self.pos.lock(); if *p >= d.bytes.len() || max == 0 { return Ok(Vec::new()); } let s = *p; let e = (s.saturating_add(max)).min(d.bytes.len()); *p = e; Ok(d.bytes.read_range(s, e)) }
            Kind::Dir(_) => Err(FsError::IsDir),
        }
    }
    /// Transfer-only read: avoid materializing a clean primary HKFS2 file.
    /// Ordinary handle reads retain their existing semantics until inode lifetime
    /// and namespace-independent backing references are implemented.
    fn read_for_copy(&self, max: usize) -> Result<Vec<u8>, FsError> {
        if nlink(&self.node) > 1 { return self.read(max); }
        let Kind::File(file) = &self.node.kind else { return Err(FsError::IsDir); };
        let lazy = { let f = file.lock(); if !f.loaded && f.secondary.is_none() { f.backing.map(|ino| (ino, f.size_hint)) } else { None } };
        let Some((ino, size)) = lazy else { return self.read(max); };
        let path = alloc::format!("/{}", components(&self.path)?.join("/"));
        if !lookup(&path).is_ok_and(|n| Arc::ptr_eq(&n, &self.node)) { return Err(FsError::Io); }
        // Copy handles are private to the transfer; do not hold their position
        // lock across storage I/O or acquire it before the file-data lock.
        let offset = *self.pos.lock();
        let bytes = persist::read_backing_range(&path, ino, size, offset, max).ok_or(FsError::Io)?;
        let f = file.lock();
        if f.loaded || f.backing != Some(ino) || f.size_hint != size { return Err(FsError::Io); }
        let mut pos = self.pos.lock();
        if *pos != offset { return Err(FsError::Io); }
        *pos = offset.checked_add(bytes.len()).ok_or(FsError::Invalid)?;
        Ok(bytes)
    }
    pub fn write(&self, data: &[u8]) -> Result<usize, FsError> {
        if !self.writable { return Err(FsError::ReadOnly); }
        let seals = self.node.get_seals().unwrap_or(0);
        if seals & F_SEAL_WRITE != 0 { return Err(FsError::ReadOnly); }
        self.node.ensure_loaded()?;
        let canonical = self.checked_path()?;
        match &self.node.kind {
            Kind::File(d) => {
                if data.is_empty() { return Ok(0); }
                let mut d = d.lock(); let mut p = self.pos.lock();
                let old = d.bytes.len(); let end = p.checked_add(data.len()).ok_or(FsError::Invalid)?.max(*p);
                let new_size = old.max(end);
                if new_size > old && (seals & F_SEAL_GROW != 0) { return Err(FsError::ReadOnly); }
                if end > old { reserve_growth(end - old)?; d.bytes.try_reserve_for(end)?; }
                charge(self.node.uid, old, new_size)?;
                if canonical.starts_with("/mnt/") {
                    let mut staged = d.bytes.to_vec();
                    if *p > staged.len() { staged.resize(*p, 0); }
                    if end > staged.len() { staged.resize(end, 0); }
                    staged[*p..end].copy_from_slice(data);
                    if let Some(Err(e)) = foreign::fat32_write(&canonical, &staged) {
                        let _ = charge(self.node.uid, new_size, old);
                        return Err(e);
                    }
                }
                d.bytes.write_at(*p, data); *p = end; d.size_hint = d.bytes.len(); touch();
                drop(d); self.node.set_mtime(now_ts()); crate::mm::page_cache::invalidate(&self.node);
                notify_watch(hkos_kernel::fs_watch::WatchEventKind::Modify, &canonical, false);
                Ok(data.len())
            }
            Kind::Dir(_) => Err(FsError::IsDir),
        }
    }
    pub fn seek(&self, pos: usize) { *self.pos.lock() = pos; }
    pub fn truncate(&self, len: usize) -> Result<(), FsError> { self.set_len(len) }
    /// ftruncate: grow with zeros or shrink; the quota delta is charged to the owner under the file lock.
    pub fn set_len(&self, len: usize) -> Result<(), FsError> {
        if !self.writable { return Err(FsError::ReadOnly); }
        let seals = self.node.get_seals().unwrap_or(0);
        if seals & F_SEAL_WRITE != 0 { return Err(FsError::ReadOnly); }
        self.node.ensure_loaded()?;
        let canonical = self.checked_path()?;
        let Kind::File(d) = &self.node.kind else { return Err(FsError::IsDir) };
        let mut d = d.lock(); let old = d.bytes.len();
        if len > old && (seals & F_SEAL_GROW != 0) { return Err(FsError::ReadOnly); }
        if len < old && (seals & F_SEAL_SHRINK != 0) { return Err(FsError::ReadOnly); }
        if len > old { reserve_growth(len - old)?; d.bytes.try_reserve_for(len)?; }
        charge(self.node.uid, old, len)?;
        if canonical.starts_with("/mnt/") {
            let mut staged = d.bytes.to_vec();
            staged.resize(len, 0);
            if let Some(Err(e)) = foreign::fat32_write(&canonical, &staged) {
                if charge(self.node.uid, len, old).is_err() && old > len { account_restore(self.node.uid, old - len); }
                return Err(e);
            }
        }
        d.bytes.resize(len, 0); d.size_hint = len; touch(); drop(d);
        self.node.set_mtime(now_ts());
        crate::mm::page_cache::invalidate(&self.node); Ok(())
    }
}

/// Build the root tree and import the initramfs (files there are read-only).
pub fn init(initramfs: &[u8]) -> usize {
    // Namespace nodes are replaced here; stale pointer-keyed link counts must not follow them.
    LINKS.lock().clear();
    // Build the package ancestry as root before the general user-owned
    // directories. Changing mode alone would still leave uid 1000 in control.
    *ROOT.lock() = Some(new_dir_as(0, 0));
    for d in ["/var", "/var/lib", "/var/lib/hk"] {
        let _ = insert(d, new_dir_as(0, 0), true);
    }
    for d in [
        "/home", "/home/user", "/home/user/Documents", "/home/user/Desktop",
        "/home/user/Downloads", "/home/user/Applications", "/tmp", "/trash",
        "/etc", "/etc/alternatives", "/usr", "/usr/share", "/usr/lib",
        "/usr/bin", "/usr/local", "/var", "/var/lib", "/var/cache", "/var/log",
        "/opt", "/lib", "/lib64", "/mnt",
    ] { mkdir_p_system(d, false); }
    for d in [
        "/home/user", "/home/user/Documents", "/home/user/Desktop",
        "/home/user/Downloads", "/home/user/Applications", "/tmp", "/trash",
        "/etc", "/etc/alternatives", "/usr", "/usr/share", "/usr/lib",
        "/usr/bin", "/usr/local", "/var/cache", "/var/log",
        "/opt", "/lib", "/lib64", "/mnt",
    ] {
        if let Ok(n) = lookup(d) { *n.mode.lock() = 0o777; }
    }
    let mut n = 0;
    for e in tar::entries(initramfs) {
        let path = alloc::format!("/{}", e.name.trim_start_matches("./"));
        if e.is_dir { mkdir_p_system(path.trim_end_matches('/'), true); continue; }
        if let Some(t) = e.link { if add_system_symlink(&path, t).is_ok() { n += 1; } continue; }
        if add_system_file(&path, e.data.to_vec(), true).is_ok() { n += 1; }
    }
    // Built-in terminal capabilities are available even on a diskless boot.
    if lookup("/usr/share/terminfo/x/xterm").is_err() {
        let _ = add_system_file("/usr/share/terminfo/x/xterm", include_bytes!("xterm.terminfo").to_vec(), true);
    }
    let _ = add_system_file("/home/user/Documents/welcome.txt", b"Welcome to HashKineticOS.\nThis file lives in HKFS2 and is loaded on first access.\n".to_vec(), false);
    n
}

pub struct UserEntry { pub is_dir: bool, pub path: String, pub node: Arc<Node> }
/// Collect user nodes without forcing lazy file contents into RAM.
pub fn walk_user_entries(path: &str, out: &mut Vec<UserEntry>) {
    let Ok(n) = lookup(path) else { return; };
    if let Kind::Dir(ch) = &n.kind {
        let items: Vec<(String, Arc<Node>)> = ch.lock().iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        for (name, node) in items {
            if node.readonly { continue; }
            let p = if path == "/" { alloc::format!("/{}", name) } else { alloc::format!("{}/{}", path, name) };
            let is_dir = node.is_dir();
            out.push(UserEntry { is_dir, path: p.clone(), node: node.clone() });
            if is_dir { walk_user_entries(&p, out); }
        }
    }
}
/// Compatibility helper for tools that intentionally need all data.
pub fn walk_user(path: &str, out: &mut Vec<(bool, String, Vec<u8>)>) {
    let mut entries = Vec::new(); walk_user_entries(path, &mut entries);
    for e in entries {
        if e.is_dir { out.push((true, e.path, Vec::new())); }
        else if e.node.ensure_loaded().is_ok() { if let Kind::File(d) = &e.node.kind { out.push((false, e.path, d.lock().bytes.to_vec())); } }
    }
}
/// Replace or create a user file (used by legacy snapshot migration and tests).
pub fn put_user_file(path: &str, data: Vec<u8>) {
    if let Ok(n) = lookup(path) { if let Kind::File(d) = &n.kind { if !n.readonly { *d.lock() = FileData { size_hint: data.len(), bytes: ChunkedBytes::from_vec(data), backing: None, secondary: None, iso_extent: None, loaded: true }; } } return; }
    let _ = add_system_file(path, data, false);
}
