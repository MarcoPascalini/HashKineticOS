// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Persistence of the user part of the VFS (/home, /trash) to an HKOS data
//! partition using the crash-safe two-slot HKFS format. Foreign disks are
//! never written; a completely blank disk is initialised with GPT.
use crate::drivers::block::DISKS;
use crate::sync::SpinLock;
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use hkos_kernel::storage as st;
use hkos_kernel::hkdb::{self, RESOURCE_IMAGE};
use hkos_kernel::disk_safety::{self, Scan};
use hkos_kernel::hkfs2::{self, BlockDev, Block, Fs, BS};
use alloc::collections::BTreeMap;

struct Volume { disk: usize, first: u64, half: u64, active: Option<usize>, generation: u64, just_formatted_blank: bool }
/// Cap automatic boot-time blank-disk formatting to 256 MiB (524,288 sectors)
/// so large blank VirtualBox/bare-metal disks skip the slow boot-time zero-scan
/// and boot straight to the desktop/installer while preserving small-disk tests.
const BOOT_AUTOFORMAT_MAX_SECTORS: u64 = 524_288;
static SAVED: AtomicU64 = AtomicU64::new(0);
pub static STATUS: SpinLock<String> = SpinLock::new(String::new());
const ROOTS: [&str; 2] = ["/home", "/trash"];
const COPY_STAGING_ROOT: &str = "/home/.hkos/.copy-staging";
static NEXT_COPY_STAGE: AtomicU64 = AtomicU64::new(1);
// Persist the index and self-contained signed driver archives. Package status must
// not outlive its payload, and transient locks must never survive reboot.
const PACKAGE_INDEX: &str = "/var/lib/hk/Packages";
fn driver_record(path:&str)->bool {
    let Some(name)=path.strip_prefix("/var/lib/hk/driver-").and_then(|n|n.strip_suffix(".hds")) else{return false};
    let Some(stem)=name.strip_suffix(".sys").or_else(||name.strip_suffix(".ko")) else{return false};
    !stem.is_empty() && stem.len()<=48 && stem.bytes().all(|c|c.is_ascii_lowercase()||c.is_ascii_digit()||matches!(c,b'-'|b'_'))
}
// Rebuild only new, root-owned resource files. No system file replacement,
// executable mode, absolute symlink or path supplied outside the allowlist.
fn restore_resources() -> Option<usize> {
    let data = super::read_all(RESOURCE_IMAGE).ok()?;
    if data == [0;4] { return Some(0); }
    let (status, files) = hkdb::decode_resources(&data)?;
    let count = files.len();
    let mut pending = Vec::new();
    for (name,link,bytes) in files {
        let path = format!("/{}",name);
        if super::lookup(&path).is_ok() { return None; }
        let mut dir = String::new();
        for part in name.rsplit_once('/')?.0.split('/') {
            dir.push('/'); dir.push_str(part);
            if super::lookup(&dir).is_err() { super::mkdir_as(&dir,0,0).ok()?; }
            let n = super::lookup(&dir).ok()?;
            // These fixed VFS roots are created by fs::init before userspace starts.
            let builtin = matches!(dir.as_str(), "/usr" | "/usr/share" | "/etc" | "/lib");
            if !n.is_dir() || (!builtin && (n.uid != 0 || *n.mode.lock() & 0o022 != 0)) { return None; }
        }
        let node = super::owned(alloc::sync::Arc::into_inner(super::new_file(bytes.to_vec(),false))?,0,0);
        if link { *node.mode.lock() = super::MODE_SYMLINK | 0o777; }
        pending.push((path,node));
    }
    pending.push((String::from("/var/lib/hk/status"),super::owned(alloc::sync::Arc::into_inner(super::new_file(status.to_vec(),false))?,0,0)));
    let mut added = Vec::<String>::new();
    for (path,node) in pending {
        if super::insert(&path,node,false).is_err() {
            for old in added { let _ = super::remove_permanent_as(&old,0,0); }
            return None;
        }
        added.push(path);
    }
    Some(count)
}
fn package_parents() -> bool {
    for path in ["/var", "/var/lib", "/var/lib/hk"] {
        if crate::fs::lookup(path).is_err() && crate::fs::mkdir_as(path, 0, 0).is_err() { return false; }
        let Ok(n) = crate::fs::lookup(path) else { return false; };
        if !n.is_dir() || n.uid != 0 || *n.mode.lock() & 0o022 != 0 { return false; }
    }
    true
}

fn read(disk: usize, lba: u64, sectors: usize) -> Option<Vec<u8>> {
    let disks = DISKS.lock(); let mut d = disks.get(disk)?.lock();
    let bytes = sectors.checked_mul(512)?;
    if lba.checked_add(sectors as u64)? > d.sectors() { return None; }
    let mut b = Vec::new(); b.try_reserve_exact(bytes).ok()?; b.resize(bytes, 0); if d.read(lba, &mut b) { Some(b) } else { None }
}
fn write(disk: usize, lba: u64, data: &[u8]) -> bool {
    let disks = DISKS.lock(); let Some(d) = disks.get(disk) else { return false; };
    let mut p = data.to_vec(); p.resize(p.len().div_ceil(512).max(1) * 512, 0);
    let mut g = d.lock(); let ok = g.write(lba, &p) && g.flush(); ok
}

/// Whole-device filesystems can have an all-zero partition-table area (notably Btrfs).
/// Recognise their superblocks before the blank-disk formatting path is considered.
fn foreign_whole_device(disk: usize, head: &[u8]) -> bool {
    if head.len() >= 512 && (head.get(3..11) == Some(b"NTFS    ") || head.get(3..11) == Some(b"EXFAT   ") || head.get(0..4) == Some(b"XFSB")) { return true; }
    if head.len() >= 512 && head[510..512] == [0x55, 0xaa] && head.get(54..62) == Some(b"FAT16   ") { return true; }
    let ext = read(disk, 2, 1).is_some_and(|b| b.len() >= 58 && b[56..58] == [0x53, 0xef]);
    let btrfs = read(disk, 128, 1).is_some_and(|b| b.len() >= 72 && b.get(64..72) == Some(b"_BHRfS_M"));
    ext || btrfs
}

fn find_volume() -> Option<Volume> {
    let n = DISKS.lock().len();
    // Prefer existing HKOS partitions before considering blank devices.
    for allow_format in [false, true] {
    for disk in 0..n {
        let sectors = DISKS.lock()[disk].lock().sectors();
        crate::kprintln!("HKOS_STORAGE_PROBE disk={} sectors={} MiB={}",disk,sectors,sectors/2048);
        if sectors < 34 { continue; }
        let Some(head) = read(disk, 0, 2) else { crate::kprintln!("HKOS_STORAGE_PROBE_READ_FAILED disk={}",disk); continue; };
        let parts = st::parse_gpt_bounded(&head[512..1024], 1, sectors, &mut |lba, bytes| read(disk, lba, bytes.div_ceil(512)).map(|mut v| { v.truncate(bytes); v }));
        let mut just_formatted_blank = false;
        let part = match parts {
            Some(ps) => {
                crate::kprintln!("HKOS_GPT_OK disk={} partitions={}", disk, ps.len());
                for p in &ps { crate::kprintln!("  partition '{}' lba {}..{}", p.name, p.first, p.last); }
                ps.into_iter().find(|p| p.type_guid == st::HKOS_TYPE_GUID)
            }
            None if allow_format && head.iter().all(|&b| b == 0) && sectors > 8192 && !foreign_whole_device(disk, &head)
                && autoformat_blank(disk, sectors) => {
                let mut guid = [0u8; 16]; for (i, b) in guid.iter_mut().enumerate() { *b = (crate::arch::cpu::rdtsc() >> (i % 8 * 8)) as u8 ^ i as u8; }
                let writes = st::build_gpt(sectors, guid);
                // Publish backup first, then primary entries, MBR and primary header last.
                for i in [3usize, 4, 2, 0, 1] { let (lba, data) = &writes[i]; if !write(disk, *lba, data) { crate::kprintln!("HKOS_STORAGE_GPT_WRITE_FAILED disk={} lba={}", disk, lba); return None; } }
                crate::kprintln!("HKOS_STORAGE_FORMATTED disk={} (blank disk initialised with GPT + HKOSDATA)", disk);
                just_formatted_blank = true;
                Some(st::Partition { type_guid: st::HKOS_TYPE_GUID, first: 2048, last: sectors - 34, name: "HKOSDATA".into(), unique: [0; 16] })
            }
            None => {
                if head.iter().all(|&b| b == 0) && (sectors > BOOT_AUTOFORMAT_MAX_SECTORS || sectors > disk_safety::MAX_AUTOFORMAT_BYTES / 512) {
                    crate::kprintln!("HKOS_STORAGE_EXPLICIT_FORMAT_REQUIRED disk={} sectors={} (automatic initialization limit exceeded; disk untouched)", disk, sectors);
                }
                if let Some(m) = st::parse_mbr(&head[..512]) { crate::kprintln!("HKOS_STORAGE_FOREIGN_DISK disk={} mbr_partitions={} (left untouched)", disk, m.len()); }
                else { crate::kprintln!("HKOS_STORAGE_FOREIGN_DISK disk={} (unrecognised; left untouched)", disk); }
                None
            }
        };
        if let Some(p) = part {
            let Some(len) = disk_safety::partition_sectors(p.first, p.last, sectors) else {
                crate::audit::log("storage: out-of-bounds HKOS partition refused"); continue;
            };
            if len < 64 { continue; }
            return Some(Volume { disk, first: p.first, half: (len - 16) / 2, active: None, generation: 0, just_formatted_blank });
        }
    }
    }
    None
}

// Keep the full-device scan fail-closed, and expose its exact outcome in serial logs.
fn autoformat_blank(disk: usize, sectors: u64) -> bool {
    if sectors > BOOT_AUTOFORMAT_MAX_SECTORS || sectors > disk_safety::MAX_AUTOFORMAT_BYTES / 512 { return false; }
    let result = region_blank(disk, 0, sectors);
    crate::kprintln!("HKOS_STORAGE_BLANK_SCAN disk={} sectors={} result={:?}", disk, sectors, result);
    result == Scan::Blank
}

fn region_blank(disk: usize, first: u64, sectors: u64) -> Scan {
    let device_sectors = { let disks = DISKS.lock(); let Some(d) = disks.get(disk) else { return Scan::Io; }; let n = d.lock().sectors(); n };
    let Some(start) = first.checked_mul(512) else { return Scan::Invalid; };
    let Some(len) = sectors.checked_mul(512) else { return Scan::Invalid; };
    let Some(total) = device_sectors.checked_mul(512) else { return Scan::Invalid; };
    disk_safety::blank_region(start, len, total, &mut |offset, out| {
        let ok = {
            let disks = DISKS.lock(); let Some(d) = disks.get(disk) else { return false; };
            let result = d.lock().read(offset / 512, out); result
        };
        // Release IRQ-masking device locks between chunks so boot animation and
        // other runnable tasks can progress during a full blankness scan.
        crate::sched::yield_now();
        ok
    })
}

pub struct PartDev { disk: usize, first: u64, blocks: u64 }
impl BlockDev for PartDev {
    fn blocks(&self) -> u64 { self.blocks }
    fn read(&mut self, blk: u64, buf: &mut Block) -> bool {
        let disks = DISKS.lock(); let Some(d) = disks.get(self.disk) else { return false; };
        let mut d = d.lock();
        let Some(lba) = hkfs2::partition_block_lba(self.first, self.blocks, blk, d.sectors()) else { return false; };
        d.read(lba, buf)
    }
    fn write(&mut self, blk: u64, buf: &Block) -> bool {
        let disks = DISKS.lock(); let Some(d) = disks.get(self.disk) else { return false; };
        let mut d = d.lock();
        let Some(lba) = hkfs2::partition_block_lba(self.first, self.blocks, blk, d.sectors()) else { return false; };
        d.write(lba, buf)
    }
    fn flush(&mut self) -> bool {
        let disks = DISKS.lock(); let Some(d) = disks.get(self.disk) else { return false; };
        let mut d = d.lock();
        if hkfs2::partition_block_lba(self.first, self.blocks, 0, d.sectors()).is_none() { return false; }
        d.flush()
    }
}

static SYSTEM_PARTITION: SpinLock<Option<(usize, u64)>> = SpinLock::new(None);
/// Exact partition owned by the system persistence engine.
pub fn owns_partition(disk: usize, first: u64) -> bool { *SYSTEM_PARTITION.lock() == Some((disk, first)) }

static FS: SpinLock<Option<Fs<PartDev>>> = SpinLock::new(None);
/// What was last written to disk: path -> (is_dir, crc, len).
static SYNCED: SpinLock<BTreeMap<String, (bool, u32, usize)>> = SpinLock::new(BTreeMap::new());
/// Pending sync state & backing inodes retained when `fs.commit()` fails so retry publishes atomically.
type RetainedBatch = (BTreeMap<String, (bool, u32, usize)>, Vec<(alloc::sync::Arc<crate::fs::Node>, u32)>);
static RETAINED_COMMIT: SpinLock<Option<RetainedBatch>> = SpinLock::new(None);

/// Read a legacy HKFS0001 two-slot snapshot (format used before HKFS2).
fn legacy_snapshot(v: &Volume) -> Option<Vec<st::Record>> {
    let mut best: Option<(st::SlotHeader, Vec<u8>)> = None;
    for i in 0..2u64 {
        let Some(h) = read(v.disk, v.first + i, 1).and_then(|b| st::decode_header(&b)) else { continue; };
        if h.data_len > v.half * 512 { continue; }
        let Some(mut d) = read(v.disk, v.first + 16 + i * v.half, (h.data_len as usize).div_ceil(512).max(1)) else { continue; };
        d.truncate(h.data_len as usize);
        if st::crc32(&d) == h.data_crc && best.as_ref().map_or(true, |b| h.generation > b.0.generation) { best = Some((h, d)); }
    }
    best.and_then(|(_, d)| st::deserialize(&d))
}

fn now() -> u64 { crate::time::uptime_ms() }
fn digest_chain(acc: &mut [u8; 32], chunk: &[u8]) {
    let hash = hkos_kernel::crypto::sha256(chunk);
    let mut input = [0u8; 64];
    input[..32].copy_from_slice(acc);
    input[32..].copy_from_slice(&hash);
    *acc = hkos_kernel::crypto::sha256(&input);
}

/// Mount (or create) the HKFS2 volume and load /home and /trash into the VFS.
pub fn init() {
    let Some(v) = find_volume() else { let count = DISKS.lock().iter().filter(|d| d.lock().sectors() > 0).count(); *STATUS.lock() = if count == 0 { "No block devices detected; files stay in RAM".into() } else { format!("{} disk(s) detected, no usable HKOS data partition; files stay in RAM. Use Installer to configure a disk explicitly (back up first).", count) }; crate::kprintln!("HKOS_PERSIST_NONE"); return; };
    let blocks = (v.half * 2 + 16) / 8;
    let mut dev = PartDev { disk: v.disk, first: v.first, blocks };
    let mut b0 = [0u8; BS];
    if !dev.read(0, &mut b0) { *STATUS.lock() = "HKFS2 volume header read failed (I/O); disk untouched".into(); crate::kprintln!("HKOS_FS_MOUNT_ERROR Io"); return; }
    if hkos_kernel::hkfs2::extended::recognized(&b0) {
        let inspection = hkos_kernel::hkfs2::extended::inspect_readonly(
            &mut hkos_kernel::hkfs2::extended::ReadOnlyDevice::new(dev),
            blocks,
            hkos_kernel::hkfs2::extended::INSPECTION_PAGE_BUDGET,
        );
        match inspection {
            Ok(report) => {
                let header = report.recovery.header;
                *STATUS.lock() = format!(
                    "Extended HKFS2 revision 2; generation {}{}; read-only and not mounted; free {} of {} MiB",
                    header.generation,
                    if report.recovery.degraded { " (degraded fallback)" } else { "" },
                    report.free_blocks.saturating_mul(BS as u64) / (1024 * 1024),
                    header.blocks.saturating_mul(BS as u64) / (1024 * 1024),
                );
                crate::kprintln!(
                    "HKOS_FS_HKFS2_EXTENDED_INSPECT generation={} slot={} degraded={} free_blocks={} read_only=true mounted=false",
                    header.generation, report.recovery.slot, report.recovery.degraded, report.free_blocks
                );
            }
            Err(error) => {
                *STATUS.lock() = format!(
                    "Extended HKFS2 revision 2 could not be safely inspected ({:?}); preserved without mounting or writing",
                    error
                );
                crate::kprintln!("HKOS_FS_HKFS2_EXTENDED_INSPECT_FAILED {:?}", error);
            }
        }
        return;
    }
    let blank = if v.just_formatted_blank {
        b0.iter().all(|&b| b == 0)
    } else {
        b0.iter().all(|&b| b == 0) && region_blank(v.disk, v.first, blocks * 8) == Scan::Blank
    };
    let legacy = st::decode_header(&b0[..512]).is_some() || st::decode_header(&b0[512..1024]).is_some();
    if legacy {
        let Some(recs) = legacy_snapshot(&v) else {
            crate::kprintln!("HKOS_FS_MOUNT_REFUSED legacy snapshot damaged (volume left untouched)");
            crate::audit::log("storage: invalid legacy snapshot refused; no reformat");
            return;
        };
        let count = recs.len();
        if recs.iter().any(|r| !disk_safety::persistent_path(&r.path)) {
            crate::kprintln!("HKOS_FS_MOUNT_REFUSED legacy snapshot path outside user roots"); return;
        }
        for r in recs { if r.dir { crate::fs::mkdir_p_system(&r.path, false); } else { crate::fs::put_user_file(&r.path, r.data); } }
        *SYSTEM_PARTITION.lock() = Some((v.disk, v.first));
        *STATUS.lock() = "legacy HKFS0001 imported to RAM; disk preserved; backup required before migration".into();
        crate::kprintln!("HKOS_FS_LEGACY_READONLY restored={} (in-place migration disabled to preserve rollback)", count);
        return;
    }
    let fs = if hkfs2::is_hkfs2(&mut dev) || !blank {
        match hkfs2::mount(dev) {
            Ok((fs, replayed)) => { if replayed { crate::kprintln!("HKOS_FS_JOURNAL_REPLAYED"); } fs }
            Err(e) => { crate::kprintln!("HKOS_FS_MOUNT_REFUSED {:?} (volume left untouched; files stay in RAM)", e); crate::audit::log("storage: damaged HKFS2 volume refused"); *STATUS.lock() = format!("HKFS2 volume damaged ({:?}); not mounted", e); return; }
        }
    } else {
        match hkfs2::format(dev) { Ok(fs) => { crate::kprintln!("HKOS_FS_FORMATTED blocks={}", blocks); fs } Err(e) => { *STATUS.lock() = format!("HKFS2 initialization failed ({:?})", e); crate::kprintln!("HKOS_FS_FORMAT_ERROR {:?}", e); return; } }
    };
    *FS.lock() = Some(fs);
    *SYSTEM_PARTITION.lock() = Some((v.disk, v.first));
    let mut restored = 0;
    {
        let mut items = Vec::new();
        let r = FS.lock().as_mut().map(|fs| fs.walk_meta(hkfs2::ROOT, "", &mut items));
        if let Some(Err(e)) = r { crate::kprintln!("HKOS_FS_WALK_ERROR {:?}", e); }
        let stale_copy_stages: Vec<_> = items.iter().filter(|(path, _, _, _)| copy_stage_path(path))
            .cloned().collect();
        if let Some(Err(error)) = FS.lock().as_mut().map(|fs| clean_copy_stages_on_mount(fs, &items)) {
            crate::kprintln!("HKOS_COPY_STAGE_RECOVERY_FAILED {:?}", error);
        }
        items.retain(|(path, _, _, _)| path != COPY_STAGING_ROOT && !copy_stage_path(path)
            && (disk_safety::persistent_path(path) || path == PACKAGE_INDEX || path == RESOURCE_IMAGE
                || driver_record(path) || hkdb::package_record_limit(path).is_some()));
        let mut synced = SYNCED.lock();
        // A newly mounted volume needs its own snapshot; stale paths from a prior
        // mount must not suppress or redirect writes on this one.
        synced.clear();
        *RETAINED_COMMIT.lock() = None;
        let mut links = Vec::new();
        for (path, kind, ino, size) in items {
            let dir = kind == hkfs2::KIND_DIR;
            if path == PACKAGE_INDEX || path == RESOURCE_IMAGE || driver_record(&path) || hkdb::package_record_limit(&path).is_some() {
                if hkdb::package_record_limit(&path).is_some_and(|max| size > max as u64) { continue; }
                if path == RESOURCE_IMAGE && size > hkdb::RESOURCE_LIMIT as u64 { continue; }
                if driver_record(&path) && size > (32 << 20) + 9 { continue; }
                let meta = FS.lock().as_mut().and_then(|fs| fs.inode(ino).ok());
                if kind != hkfs2::KIND_FILE || !meta.is_some_and(|m| m.uid == 0 && m.mode & (crate::fs::MODE_HARDLINK | crate::fs::MODE_SYMLINK | 0o022) == 0) || !package_parents() {
                    crate::kprintln!("HKOS_PACKAGE_INDEX_RESTORE_REFUSED"); continue;
                }
                if crate::fs::add_lazy_file(&path, ino, size as usize, 0o644, 0, 0).is_ok() {
                    synced.insert(path, (false, 0, size as usize)); restored += 1;
                }
                continue;
            }
            synced.insert(path.clone(), (dir, 0, size as usize));
            let meta = FS.lock().as_mut().and_then(|fs| fs.inode(ino).ok());
            if !dir && meta.is_some_and(|m| m.mode & crate::fs::MODE_HARDLINK != 0) { links.push((path, ino)); restored += 1; continue; }
            if dir {
                crate::fs::mkdir_p_system(&path, false);
                if let (Some(i), Ok(n)) = (meta, crate::fs::lookup(&path)) { if i.mode != 0 { *n.mode.lock() = i.mode & 0o777; } }
            } else if let Err(e) = crate::fs::add_lazy_file(&path, ino, size as usize, meta.map(|i| i.mode).unwrap_or(0), meta.map(|i| i.uid).unwrap_or(1000), meta.map(|i| i.gid).unwrap_or(1000)) { crate::kprintln!("HKOS_FS_LAZY_ERROR path={} {:?}", path, e); }
            restored += 1;
        }
        for (path, kind, _, size) in stale_copy_stages {
            synced.insert(path, (kind == hkfs2::KIND_DIR, 0, size as usize));
        }
        // Second and later names of hard-linked files share the first name's node.
        for (path, ino) in links {
            let target = FS.lock().as_mut().and_then(|fs| fs.read_file(ino).ok()).and_then(|d| String::from_utf8(d).ok());
            let r = target.ok_or(crate::fs::FsError::Io).and_then(|t| crate::fs::lookup(&t)).and_then(|n| crate::fs::link_node(&path, n));
            if let Err(e) = r { crate::kprintln!("HKOS_FS_LINK_ERROR path={} {:?}", path, e); }
        }
    }
    if crate::fs::lookup(RESOURCE_IMAGE).is_ok() {
        match restore_resources() {
            Some(n) => crate::kprintln!("HKOS_PACKAGE_RESOURCES restored={}",n),
            None => crate::kprintln!("HKOS_PACKAGE_RESOURCES restore refused"),
        }
    }
    let free = FS.lock().as_ref().map(|f| f.free_blocks()).unwrap_or(0);
    crate::kprintln!("HKOS_PERSIST_MOUNTED disk={} fs=HKFS2 restored={} free_blocks={}", v.disk, restored, free);
    *STATUS.lock() = format!("disk {} HKOSDATA (HKFS2, journaled), {} entries, {} MiB free", v.disk, restored, free * BS as u64 / (1024 * 1024));
    let requested = (crate::mm::frame::stats().total / 2).clamp(64, 16384);
    let slots = swap_init(requested);
    crate::mm::swap::init_disk(slots);
    if slots != 0 { crate::mm::swap::self_test(); }
    SAVED.store(crate::fs::DIRTY.load(Ordering::SeqCst), Ordering::SeqCst);
}

/// HKFS2 data-block usage (used, total); None when not mounted or busy (never blocks the UI).
pub fn usage() -> Option<(u64, u64)> { let g = FS.try_lock()?; g.as_ref().map(|f| f.usage()) }
pub fn mounted() -> bool { FS.lock().is_some() }

// Serialise a streamed commit AND its publication in the VFS with the
// complete sync walk. Otherwise an older walk can remove the new inode
// between insertion into SYNCED and insertion into the parent directory.
pub(super) static SYNC_LOCK: SpinLock<()> = SpinLock::new(());
/// Write changes since the last sync; each batch is one journaled transaction.
pub fn sync() -> Result<u64, &'static str> {
    let _serial = SYNC_LOCK.lock();
    if FS.lock().is_none() { *STATUS.lock() = String::from("No persistent HKFS2 volume mounted"); return Err("no volume"); }
    let mark = crate::fs::DIRTY.load(Ordering::SeqCst);
    let mut items = Vec::new();
    for r in ROOTS {
        if let Ok(node) = crate::fs::lookup(r) { items.push(crate::fs::UserEntry { is_dir: true, path: String::from(r), node }); }
        crate::fs::walk_user_entries(r, &mut items);
    }
    for record in [PACKAGE_INDEX, RESOURCE_IMAGE] {
    if let Ok(node) = crate::fs::lookup(record) {
        if node.is_dir() || *node.mode.lock() & crate::fs::MODE_SYMLINK != 0 || crate::fs::nlink(&node) > 1 { return Err("unsafe package index"); }
        items.push(crate::fs::UserEntry { is_dir: false, path: String::from(record), node });
    }
    }
    // Keep published archives and signed repository evidence as inert files. Neither lock files nor staging
    // names may reappear after reboot. hk verifies both signatures on read.
    if crate::fs::lookup("/var/lib/hk").is_ok() {
        let entries = crate::fs::list("/var/lib/hk").map_err(|_| "invalid package directory")?;
        for (name,_,_) in entries {
            let path=format!("/var/lib/hk/{}",name);
            let limit = match hkdb::package_record_limit(&path) {
                Some(limit) => limit,
                None if driver_record(&path) => (32<<20)+9,
                None => continue,
            };
            let node=crate::fs::lookup(&path).map_err(|_| "package record changed during sync")?;
            if !package_parents() || node.is_dir() || node.uid != 0 || node.size() > limit ||
                *node.mode.lock() & (crate::fs::MODE_SYMLINK | crate::fs::MODE_HARDLINK | 0o022) != 0 ||
                crate::fs::nlink(&node)!=1 {return Err("unsafe package record");}
            items.push(crate::fs::UserEntry{is_dir:false,path,node});
        }
    }
    let mut synced = SYNCED.lock();
    let mut backings = Vec::new();
    let mut current = BTreeMap::new();
    // Hard links: the first path of a shared node is stored normally, later ones as markers.
    let mut first: BTreeMap<usize, String> = BTreeMap::new(); let mut alias: BTreeMap<String, String> = BTreeMap::new();
    for e in &items {
        if e.is_dir || crate::fs::nlink(&e.node) < 2 { continue; }
        let k = alloc::sync::Arc::as_ptr(&e.node) as usize;
        match first.get(&k) { Some(t) => { alias.insert(e.path.clone(), t.clone()); } None => { first.insert(k, e.path.clone()); } }
    }
    for e in &items {
        if let Some(t) = alias.get(&e.path) { current.insert(e.path.clone(), (false, st::crc32(t.as_bytes()) ^ 0x4c494e4b, t.len())); continue; }
        if !e.is_dir && !e.node.loaded() && e.node.backing().is_some() {
            if let Some(meta) = synced.get(&e.path) { current.insert(e.path.clone(), *meta); continue; }
            // A lazy file with no sync record is unusual, but read it before taking the FS lock.
            e.node.ensure_loaded().map_err(|_| "read failed")?;
        }
        let size = e.node.size();
        let crc = if e.is_dir { 0 } else { st::crc32(&crate::fs::read_all(&e.path).map_err(|_| "read failed")?) };
        current.insert(e.path.clone(), (e.is_dir, crc, size));
    }
    let mut g = FS.lock(); let fs = g.as_mut().ok_or("no volume")?;
    // Finish retained intent from a previous failed commit and publish its sync/backing state before staging changes.
    let mut ops = retry_retained_commit(fs, &mut synced)?;
    let mut pending = synced.clone();
    let mut removed: Vec<String> = synced.keys().filter(|k| !current.contains_key(*k)).cloned().collect();
    removed.sort_by_key(|p| core::cmp::Reverse(p.len()));
    if current.keys().any(|k| (k == PACKAGE_INDEX || k == RESOURCE_IMAGE || driver_record(k) || hkdb::package_record_limit(k).is_some()) && !synced.contains_key(k)) {
        for path in ["/var", "/var/lib", "/var/lib/hk"] {
            fs.edit(|fs| {
                match fs.lookup(path) {
                    Ok(ino) => { if fs.inode(ino)?.kind != hkfs2::KIND_DIR { return Err(hkfs2::Error::NotDir); } Ok(()) }
                    Err(hkfs2::Error::NotFound) => { let ino = fs.mkdir(path, now())?; fs.set_metadata(ino, 0o755, 0, 0) }
                    Err(e) => Err(e),
                }
            }).map_err(|e| { crate::kprintln!("HKOS_PACKAGE_PARENT {} {:?}", path, e); persist_error(e) })?;
        }
        fs.commit().map_err(persist_error)?;
    }
    let mut batch = 0;
    for p in &removed {
        let mut r = fs.edit(|fs| fs.remove(p, now()));
        if matches!(r, Err(hkfs2::Error::TooLarge)) && batch > 0 {
            commit_batch(fs, &mut synced, &pending, &mut backings)?; batch = 0;
            r = fs.edit(|fs| fs.remove(p, now()));
        }
        match r {
            Ok(()) | Err(hkfs2::Error::NotFound) => {}
            Err(e) => {
                if batch > 0 { let _ = commit_batch(fs, &mut synced, &pending, &mut backings); }
                crate::kprintln!("HKOS_FS_REMOVE {} {:?}", p, e); return Err(persist_error(e));
            }
        }
        pending.remove(p); ops += 1; batch += 1;
        if batch >= 32 { commit_batch(fs, &mut synced, &pending, &mut backings)?; batch = 0; }
    }
    for e in &items {
        let dir = e.is_dir; let path = &e.path;
        let meta = current[path];
        if synced.get(path) == Some(&meta) { continue; }
        if let Some(t) = alias.get(path) {
            let r = fs.edit(|fs| {
                let ino = match fs.write_file(path, t.as_bytes(), now()) { Ok(i) => i, Err(hkfs2::Error::Exists) => { fs.remove(path, now())?; fs.write_file(path, t.as_bytes(), now())? } Err(e) => return Err(e) };
                fs.set_metadata(ino, crate::fs::MODE_HARDLINK | 0o644, e.node.uid, e.node.gid)
            });
            match r { Ok(_) => {} Err(hkfs2::Error::NoSpace) => return Err("disk full"), Err(e) => { crate::kprintln!("HKOS_FS_WRITE {} {:?}", path, e); return Err(persist_error(e)); } }
            pending.insert(path.clone(), meta); ops += 1; batch += 1;
            if batch >= 32 { commit_batch(fs, &mut synced, &pending, &mut backings)?; batch = 0; }
            continue;
        }
        if !dir && !e.node.loaded() && e.node.backing().is_some() && synced.contains_key(path) { continue; }
        let data = if dir { Vec::new() } else { crate::fs::read_all(path).map_err(|_| "read failed")? };
        let stage_item = |fs: &mut Fs<PartDev>| {
            fs.edit(|fs| {
                let write_entry = |fs: &mut Fs<PartDev>| {
                    if dir { fs.mkdir(path, now()) } else {
                        let mut offset = 0usize;
                        fs.write_file_stream(path, data.len(), now(), |out| {
                            let end = offset.checked_add(out.len()).ok_or(hkfs2::Error::TooLarge)?;
                            out.copy_from_slice(data.get(offset..end).ok_or(hkfs2::Error::Io)?);
                            offset = end;
                            Ok(())
                        })
                    }
                };
                let ino = match write_entry(fs) {
                    Ok(ino) => ino,
                    Err(hkfs2::Error::Exists) => {
                        fs.remove(path, now())?;
                        write_entry(fs)?
                    }
                    Err(e) => return Err(e),
                };
                fs.set_metadata(ino, *e.node.mode.lock(), e.node.uid, e.node.gid)?;
                Ok(ino)
            })
        };
        let mut r = stage_item(fs);
        if matches!(r, Err(hkfs2::Error::TooLarge)) && batch > 0 {
            commit_batch(fs, &mut synced, &pending, &mut backings)?; batch = 0;
            r = stage_item(fs);
        }
        match r {
            Ok(ino) => { if !dir { backings.push((e.node.clone(), ino)); } }
            Err(e) => {
                if batch > 0 { let _ = commit_batch(fs, &mut synced, &pending, &mut backings); }
                if matches!(e, hkfs2::Error::NoSpace) { return Err("disk full"); }
                crate::kprintln!("HKOS_FS_WRITE {} {:?}", path, e); return Err(persist_error(e));
            }
        }
        pending.insert(path.clone(), meta); ops += 1; batch += 1;
        if batch >= 32 { commit_batch(fs, &mut synced, &pending, &mut backings)?; batch = 0; }
    }
    commit_batch(fs, &mut synced, &pending, &mut backings)?;
    let free = fs.free_blocks();
    drop(g);
    SAVED.store(mark, Ordering::SeqCst);
    *STATUS.lock() = format!("HKFS2 (journaled), {} entries, {} MiB free", synced.len(), free * BS as u64 / (1024 * 1024));
    Ok(ops)
}

fn persist_error(e: hkfs2::Error) -> &'static str {
    match e { hkfs2::Error::NoSpace => "disk full", hkfs2::Error::TooLarge => "transaction too large", hkfs2::Error::Corrupt => "filesystem corrupt", hkfs2::Error::Exists => "path conflict", hkfs2::Error::NotDir => "not a directory", hkfs2::Error::IsDir => "is a directory", hkfs2::Error::NotFound => "path missing", hkfs2::Error::Invalid => "invalid storage operation", hkfs2::Error::Io => "storage I/O failure" }
}
fn retry_retained_commit(fs: &mut Fs<PartDev>, synced: &mut BTreeMap<String, (bool, u32, usize)>) -> Result<u64, &'static str> {
    fs.commit().map_err(|e| { crate::kprintln!("HKOS_FS_COMMIT_RETRY {:?}", e); persist_error(e) })?;
    if let Some((retained_synced, mut retained_backings)) = RETAINED_COMMIT.lock().take() {
        let count = retained_backings.len().max(1) as u64;
        *synced = retained_synced;
        for (node, ino) in retained_backings.drain(..) { node.set_backing(ino); }
        return Ok(count);
    }
    Ok(0)
}
fn commit_batch_raw(fs: &mut Fs<PartDev>, synced: &mut BTreeMap<String, (bool, u32, usize)>, pending: &BTreeMap<String, (bool, u32, usize)>, backings: &mut Vec<(alloc::sync::Arc<crate::fs::Node>, u32)>) -> Result<(), hkfs2::Error> {
    *RETAINED_COMMIT.lock() = Some((pending.clone(), backings.clone()));
    if let Err(e) = fs.commit() {
        crate::kprintln!("HKOS_FS_COMMIT {:?}", e);
        return Err(e);
    }
    *RETAINED_COMMIT.lock() = None;
    *synced = pending.clone();
    for (node, ino) in backings.drain(..) { node.set_backing(ino); }
    Ok(())
}
fn commit_batch(fs: &mut Fs<PartDev>, synced: &mut BTreeMap<String, (bool, u32, usize)>, pending: &BTreeMap<String, (bool, u32, usize)>, backings: &mut Vec<(alloc::sync::Arc<crate::fs::Node>, u32)>) -> Result<(), &'static str> {
    commit_batch_raw(fs, synced, pending, backings).map_err(persist_error)
}
fn copy_stage_path(path: &str) -> bool {
    path.starts_with(COPY_STAGING_ROOT) && path.as_bytes().get(COPY_STAGING_ROOT.len()) == Some(&b'/')
}
pub fn new_copy_stage_path() -> String {
    format!("{}/{}-{}", COPY_STAGING_ROOT, now(), NEXT_COPY_STAGE.fetch_add(1, Ordering::Relaxed))
}
pub fn create_copy_stage_dir(path: &str, mode: u16, uid: u32, gid: u32, mtime: u64) -> Result<(), crate::fs::FsError> {
    if !copy_stage_path(path) || !disk_safety::persistent_path(path) {
        return Err(crate::fs::FsError::Invalid);
    }
    let mut synced = SYNCED.lock();
    let mut guard = FS.lock();
    let fs = guard.as_mut().ok_or(crate::fs::FsError::NotFound)?;
    retry_retained_commit(fs, &mut synced).map_err(|_| crate::fs::FsError::Io)?;
    let mut directories = Vec::new();
    let mut current = String::new();
    for part in path.split('/').filter(|part| !part.is_empty()) {
        current.push('/');
        current.push_str(part);
        directories.push(current.clone());
    }
    let edit = fs.edit(|fs| {
        for (index, directory) in directories.iter().enumerate() {
            let (ino, created) = match fs.lookup(directory) {
                Ok(_) if index + 1 == directories.len() => return Err(hkfs2::Error::Exists),
                Ok(ino) if fs.inode(ino)?.kind == hkfs2::KIND_DIR => (ino, false),
                Ok(_) => return Err(hkfs2::Error::NotDir),
                Err(hkfs2::Error::NotFound) => (fs.mkdir(directory, now())?, true),
                Err(error) => return Err(error),
            };
            if created {
                if directory == "/home/.hkos" || directory == COPY_STAGING_ROOT {
                    fs.set_metadata_with_mtime(ino, 0o700, 0, 0, now())?;
                } else if index + 1 == directories.len() {
                    fs.set_metadata_with_mtime(ino, mode, uid, gid, mtime)?;
                }
            }
        }
        Ok(())
    });
    edit.map_err(|error| match error {
        hkfs2::Error::Exists => crate::fs::FsError::Exists,
        hkfs2::Error::NotDir => crate::fs::FsError::NotDir,
        hkfs2::Error::NoSpace => crate::fs::FsError::Quota,
        _ => crate::fs::FsError::Io,
    })?;
    let mut pending = synced.clone();
    for directory in directories {
        pending.insert(directory, (true, 0, 0));
    }
    let mut backings = Vec::new();
    commit_batch_raw(fs, &mut synced, &pending, &mut backings).map_err(|error| match error {
        hkfs2::Error::NoSpace => crate::fs::FsError::Quota,
        _ => crate::fs::FsError::Io,
    })
}
pub fn publish_copy_stage(stage: &str, destination: &str, replace_existing: bool) -> Result<(), crate::fs::FsError> {
    if !copy_stage_path(stage) || !disk_safety::persistent_path(destination) {
        return Err(crate::fs::FsError::Invalid);
    }
    let mut synced = SYNCED.lock();
    let mut guard = FS.lock();
    let fs = guard.as_mut().ok_or(crate::fs::FsError::NotFound)?;
    retry_retained_commit(fs, &mut synced).map_err(|_| crate::fs::FsError::Io)?;
    let moved: Vec<_> = synced.iter()
        .filter(|(path, _)| path.as_str() == stage || path.strip_prefix(stage)
            .is_some_and(|suffix| suffix.starts_with('/')))
        .map(|(path, metadata)| (path.clone(), *metadata))
        .collect();
    if moved.is_empty() { return Err(crate::fs::FsError::NotFound); }
    let parent = destination.rsplit_once('/').map(|(parent, _)| if parent.is_empty() { "/" } else { parent })
        .ok_or(crate::fs::FsError::Invalid)?;
    let edit = fs.edit(|fs| {
        let mut current = String::new();
        for part in parent.split('/').filter(|part| !part.is_empty()) {
            current.push('/');
            current.push_str(part);
            match fs.lookup(&current) {
                Ok(ino) if fs.inode(ino)?.kind == hkfs2::KIND_DIR => {},
                Ok(_) => return Err(hkfs2::Error::NotDir),
                Err(hkfs2::Error::NotFound) => { fs.mkdir(&current, now())?; },
                Err(error) => return Err(error),
            }
        }
        if replace_existing {
            fs.replace_file_path(stage, destination, now())
        } else {
            fs.rename_path(stage, destination, now())
        }
    });
    edit.map_err(|error| match error {
        hkfs2::Error::Exists => crate::fs::FsError::Exists,
        hkfs2::Error::NotFound => crate::fs::FsError::NotFound,
        hkfs2::Error::NotDir => crate::fs::FsError::NotDir,
        hkfs2::Error::IsDir => crate::fs::FsError::IsDir,
        hkfs2::Error::NoSpace => crate::fs::FsError::Quota,
        _ => crate::fs::FsError::Io,
    })?;
    let mut pending = synced.clone();
    for (old, metadata) in moved {
        pending.remove(&old);
        let suffix = &old[stage.len()..];
        pending.insert(format!("{}{}", destination, suffix), metadata);
    }
    let mut backings = Vec::new();
    commit_batch_raw(fs, &mut synced, &pending, &mut backings).map_err(|error| match error {
        hkfs2::Error::NoSpace => crate::fs::FsError::Quota,
        _ => crate::fs::FsError::Io,
    })
}
pub fn remove_copy_stage(stage: &str) -> Result<(), crate::fs::FsError> {
    if !copy_stage_path(stage) { return Err(crate::fs::FsError::Invalid); }
    let mut synced = SYNCED.lock();
    let mut guard = FS.lock();
    let fs = guard.as_mut().ok_or(crate::fs::FsError::NotFound)?;
    retry_retained_commit(fs, &mut synced).map_err(|_| crate::fs::FsError::Io)?;
    let mut paths: Vec<String> = synced.keys()
        .filter(|path| path.as_str() == stage || path.strip_prefix(stage)
            .is_some_and(|suffix| suffix.starts_with('/')))
        .cloned().collect();
    paths.sort_by_key(|path| core::cmp::Reverse(path.matches('/').count()));
    for path in paths {
        match fs.edit(|fs| fs.remove(&path, now())) {
            Ok(()) | Err(hkfs2::Error::NotFound) => {},
            Err(hkfs2::Error::NotDir) => return Err(crate::fs::FsError::NotDir),
            Err(hkfs2::Error::NoSpace) => return Err(crate::fs::FsError::Quota),
            Err(_) => return Err(crate::fs::FsError::Io),
        }
        let mut pending = synced.clone();
        pending.remove(&path);
        let mut backings = Vec::new();
        commit_batch_raw(fs, &mut synced, &pending, &mut backings).map_err(|error| match error {
            hkfs2::Error::NoSpace => crate::fs::FsError::Quota,
            _ => crate::fs::FsError::Io,
        })?;
    }
    Ok(())
}
fn clean_copy_stages_on_mount(fs: &mut Fs<PartDev>, entries: &[(String, u16, u32, u64)]) -> Result<(), hkfs2::Error> {
    let mut paths: Vec<_> = entries.iter().filter(|(path, _, _, _)| copy_stage_path(path))
        .map(|(path, _, _, _)| path.clone()).collect();
    paths.sort_by_key(|path| core::cmp::Reverse(path.matches('/').count()));
    for path in paths {
        match fs.edit(|fs| fs.remove(&path, now())) {
            Ok(()) | Err(hkfs2::Error::NotFound) => {},
            Err(error) => return Err(error),
        }
        fs.commit()?;
    }
    Ok(())
}

fn swap_init(requested: u64) -> u64 {
    let mut g = FS.lock(); let Some(fs) = g.as_mut() else { return 0; };
    match fs.swap_init(requested) {
        Ok(n) => { crate::kprintln!("HKOS_SWAP_DISK_OK slots={} MiB={}", n, n * 4 / 1024); n }
        Err(e) => { crate::kprintln!("HKOS_SWAP_DISK_UNAVAILABLE {:?} (RAM fallback)", e); 0 }
    }
}
/// Create an on-disk, crash-consistent copy of /home and /trash.
pub fn snapshot_create(uid: u32) -> Result<u64, &'static str> {
    if !hkos_kernel::authorization::system_snapshot(uid) { return Err("permission denied"); }
    sync()?;
    let mut g = FS.lock(); let fs = g.as_mut().ok_or("no volume")?;
    let _ = fs.mkdir("/.snapshots", now());
    let mut next = 1u64;
    if let Ok(list) = fs.list_path("/.snapshots") {
        for (name, _, _) in list { if let Ok(id) = name.parse::<u64>() { next = next.max(id + 1); } }
    }
    let base = format!("/.snapshots/{}", next); fs.mkdir(&base, now()).map_err(|_| "snapshot mkdir failed")?;
    let mut items = Vec::new();
    for root in ROOTS {
        let ino = fs.lookup(root).map_err(|_| "missing user root")?;
        let mut part = Vec::new(); fs.walk_meta(ino, root, &mut part).map_err(|_| "snapshot walk failed")?;
        items.push((String::from(root), hkfs2::KIND_DIR, 0, 0)); items.extend(part);
    }
    let mut batch = 0;
    for (path, kind, ino, _) in items {
        let dest = format!("{}{}", base, path);
        if kind == hkfs2::KIND_DIR { fs.mkdir(&dest, now()).map_err(|_| "snapshot directory failed")?; }
        else { let data = fs.read_file(ino).map_err(|_| "snapshot read failed")?; fs.write_file(&dest, &data, now()).map_err(|_| "snapshot write failed")?; }
        batch += 1; if batch >= 32 { fs.commit().map_err(|_| "snapshot commit failed")?; batch = 0; }
    }
    fs.commit().map_err(|_| "snapshot commit failed")?;
    crate::kprintln!("HKOS_SNAPSHOT_CREATED id={}", next); Ok(next)
}
pub fn snapshot_list(uid: u32) -> Result<String, &'static str> {
    if !hkos_kernel::authorization::system_snapshot(uid) { return Err("permission denied"); }
    let mut g = FS.lock(); let Some(fs) = g.as_mut() else { return Ok(String::new()); };
    let mut out = String::new();
    if let Ok(list) = fs.list_path("/.snapshots") { for (name, _, _) in list { out.push_str(&name); out.push('\n'); } }
    Ok(out)
}
pub fn snapshot_restore(id: u64, uid: u32) -> Result<u64, &'static str> {
    if !hkos_kernel::authorization::system_snapshot(uid) { return Err("permission denied"); }
    let base = format!("/.snapshots/{}", id);
    let mut saved = Vec::new();
    {
        let mut g = FS.lock(); let fs = g.as_mut().ok_or("no volume")?;
        let ino = fs.lookup(&base).map_err(|_| "not found")?;
        let mut items = Vec::new(); fs.walk_meta(ino, &base, &mut items).map_err(|_| "not found")?;
        for (path, kind, ino, _) in items {
            let path = String::from(path.strip_prefix(&base).ok_or("invalid snapshot")?);
            if !disk_safety::persistent_path(&path) { return Err("invalid snapshot path"); }
            if kind == hkfs2::KIND_DIR { saved.push((path, true, Vec::new())); }
            else { saved.push((path, false, fs.read_file(ino).map_err(|_| "snapshot read failed")?)); }
        }
    }
    for (path, dir, data) in saved {
        if dir { crate::fs::mkdir_p_system(&path, false); } else { crate::fs::put_user_file(&path, data); }
    }
    sync()?; crate::kprintln!("HKOS_SNAPSHOT_RESTORED id={}", id); Ok(id)
}

/// Stream a file directly into the mounted HKFS2 volume in bounded chunks,
/// verify staged bytes against the source digest, then commit before returning
/// the inode. Staging errors roll back; a commit error retains HKFS2 intent for
/// retry and has the usual uncertain-durability semantics.
pub fn stream_copy_to_disk(
    dst: &str,
    size: usize,
    mode: u16,
    uid: u32,
    gid: u32,
    mtime: u64,
    mut read_chunk: impl FnMut(&mut [u8]) -> Result<(), crate::fs::FsError>,
) -> Result<u32, crate::fs::FsError> {
    if !disk_safety::persistent_path(dst) { return Err(crate::fs::FsError::Invalid); }
    let mut synced = SYNCED.lock();
    let mut g = FS.lock();
    let fs = g.as_mut().ok_or(crate::fs::FsError::NotFound)?;
    retry_retained_commit(fs, &mut synced).map_err(|_| crate::fs::FsError::Io)?;
    let mut src_digest = [0u8; 32];
    let mut reader_err: Option<crate::fs::FsError> = None;
    let edit_res = fs.edit(|fs| {
        // Ensure parent directories exist on HKFS2 before writing the target file.
        if let Some(slash) = dst.rfind('/') {
            let mut cur = String::new();
            for part in dst[..slash].split('/').filter(|p| !p.is_empty()) {
                cur.push('/');
                cur.push_str(part);
                if fs.lookup(&cur).is_err() {
                    fs.mkdir(&cur, now())?;
                }
            }
        }
        let ino = fs.write_file_stream(dst, size, now(), |out| {
            if let Err(e) = read_chunk(out) {
                reader_err = Some(e);
                return Err(hkfs2::Error::Io);
            }
            digest_chain(&mut src_digest, out);
            Ok(())
        })?;
        fs.set_metadata_with_mtime(ino, mode & 0o777, uid, gid, mtime)?;
        let mut destination_digest = [0u8; 32];
        let pages = size.div_ceil(BS);
        let mut remaining = size;
        for page in 0..pages {
            let data = fs.read_file_page(ino, page as u64)?;
            let take = remaining.min(data.len());
            digest_chain(&mut destination_digest, &data[..take]);
            remaining -= take;
        }
        if remaining != 0 || destination_digest != src_digest { return Err(hkfs2::Error::Io); }
        Ok(ino)
    });
    let ino = match edit_res {
        Ok(ino) => ino,
        Err(e) => {
            if let Some(err) = reader_err { return Err(err); }
            return Err(match e {
                hkfs2::Error::NoSpace => crate::fs::FsError::Quota,
                hkfs2::Error::Exists => crate::fs::FsError::Exists,
                hkfs2::Error::NotDir => crate::fs::FsError::NotDir,
                hkfs2::Error::IsDir => crate::fs::FsError::IsDir,
                hkfs2::Error::NotFound => crate::fs::FsError::NotFound,
                hkfs2::Error::Invalid | hkfs2::Error::TooLarge => crate::fs::FsError::Invalid,
                hkfs2::Error::Io | hkfs2::Error::Corrupt => crate::fs::FsError::Io,
            });
        }
    };
    let mut pending = synced.clone();
    pending.insert(String::from(dst), (false, 0, size));
    let mut backings = Vec::new();
    commit_batch_raw(fs, &mut synced, &pending, &mut backings).map_err(|e| match e {
        hkfs2::Error::NoSpace => crate::fs::FsError::Quota,
        _ => crate::fs::FsError::Io,
    })?;
    Ok(ino)
}

/// Copy a clean lazy HKFS2 backing file without loading it into the VFS heap.
/// SYNC_LOCK serializes the source generation; the filesystem lock protects
/// the inode tree while data blocks are copied in bounded pages.
pub fn stream_copy_from_backing_to_disk(
    src: &str,
    src_ino: u32,
    dst: &str,
    size: usize,
    mode: u16,
    uid: u32,
    gid: u32,
    mtime: u64,
    mut progress: impl FnMut(usize, usize) -> bool,
) -> Result<u32, crate::fs::FsError> {
    if !disk_safety::persistent_path(src) || !disk_safety::persistent_path(dst) || src == dst {
        return Err(crate::fs::FsError::Invalid);
    }
    let mut synced = SYNCED.lock();
    let mut guard = FS.lock();
    let fs = guard.as_mut().ok_or(crate::fs::FsError::NotFound)?;
    retry_retained_commit(fs, &mut synced).map_err(|_| crate::fs::FsError::Io)?;
    let &(is_dir, _, saved_size) = synced.get(src).ok_or(crate::fs::FsError::Io)?;
    if is_dir || saved_size != size { return Err(crate::fs::FsError::Io); }
    if fs.lookup(src).map_err(|_| crate::fs::FsError::Io)? != src_ino ||
        fs.inode(src_ino).map_err(|_| crate::fs::FsError::Io)?.size != size as u64 {
        return Err(crate::fs::FsError::Io);
    }

    let mut cancelled = false;
    let edit = fs.edit(|fs| {
        let ino = fs.copy_file_stream(src_ino, dst, mtime, |copied, total| {
            if progress(copied, total) { true } else { cancelled = true; false }
        })?;
        fs.set_metadata_with_mtime(ino, mode & 0o777, uid, gid, mtime)?;
        Ok(ino)
    });
    let ino = match edit {
        Ok(ino) => ino,
        Err(_) if cancelled => return Err(crate::fs::FsError::Invalid),
        Err(e) => return Err(match e {
            hkfs2::Error::NoSpace => crate::fs::FsError::Quota,
            hkfs2::Error::Exists => crate::fs::FsError::Exists,
            hkfs2::Error::NotDir => crate::fs::FsError::NotDir,
            hkfs2::Error::IsDir => crate::fs::FsError::IsDir,
            hkfs2::Error::NotFound => crate::fs::FsError::NotFound,
            hkfs2::Error::Invalid | hkfs2::Error::TooLarge => crate::fs::FsError::Invalid,
            hkfs2::Error::Io | hkfs2::Error::Corrupt => crate::fs::FsError::Io,
        }),
    };
    let mut pending = synced.clone();
    pending.insert(String::from(dst), (false, 0, size));
    let mut backings = Vec::new();
    commit_batch_raw(fs, &mut synced, &pending, &mut backings).map_err(|e| match e {
        hkfs2::Error::NoSpace => crate::fs::FsError::Quota,
        _ => crate::fs::FsError::Io,
    })?;
    Ok(ino)
}

pub fn read_backing(ino: u32) -> Option<Vec<u8>> {
    FS.lock().as_mut()?.read_file(ino).ok()
}
/// Read a bounded range of a lazy primary file. Serialize with persistence sync
/// and verify the persisted path still names the expected inode before reading.
pub fn read_backing_range(path: &str, ino: u32, size: usize, offset: usize, max: usize) -> Option<Vec<u8>> {
    let synced = SYNCED.lock();
    let &(dir, _, saved_size) = synced.get(path)?;
    if dir || saved_size != size { return None; }
    let mut guard = FS.lock();
    let fs = guard.as_mut()?;
    if fs.lookup(path).ok()? != ino || fs.inode(ino).ok()?.size != size as u64 { return None; }
    let count = size.saturating_sub(offset).min(max).min(65536);
    let mut out = Vec::new();
    out.try_reserve_exact(count).ok()?;
    while out.len() < count {
        let pos = offset.checked_add(out.len())?;
        let page = fs.read_file_page(ino, (pos / BS) as u64).ok()?;
        let start = pos % BS;
        let take = page.len().checked_sub(start)?.min(count - out.len());
        if take == 0 { return None; }
        out.extend_from_slice(&page[start..start + take]);
    }
    Some(out)
}
pub fn read_backing_page(ino: u32, page: u64) -> Option<Vec<u8>> {
    FS.lock().as_mut()?.read_file_page(ino, page).ok()
}
/// Run the non-destructive HKFS2 consistency checker.
pub fn fsck() -> String {
    let mut g = FS.lock();
    let Some(fs) = g.as_mut() else { return "fsck: no mounted HKFS2 volume\n".into(); };
    let r = fs.fsck(); let mut out = format!("HKFS2 fsck: {} inodes, {} blocks, {} unreachable-inode warnings, {} errors\n", r.inodes, r.blocks, r.warnings, r.errors.len());
    for e in &r.errors { out.push_str(&format!("  ERROR {}\n", e)); }
    out.push_str(if r.ok() { "HKOS_FSCK_OK\n" } else { "HKOS_FSCK_FAILED (volume left unchanged)\n" }); out
}
pub fn swap_read(slot: u64, data: &mut [u8]) -> bool {
    FS.lock().as_mut().is_some_and(|fs| fs.swap_read(slot, data).is_ok())
}
pub fn swap_write(slot: u64, data: &[u8]) -> bool {
    FS.lock().as_mut().is_some_and(|fs| fs.swap_write(slot, data).is_ok())
}

extern "C" fn syncd(_: u64) {
    loop {
        crate::sched::sleep_ms(2000);
        if crate::fs::DIRTY.load(Ordering::SeqCst) != SAVED.load(Ordering::SeqCst) {
            match sync() { Ok(n) => crate::kprintln!("HKOS_PERSIST_SYNC changes={}", n), Err(e) => crate::kprintln!("HKOS_PERSIST_SYNC_FAILED {}", e) }
        }
    }
}
pub fn start() { if FS.lock().is_some() { crate::sched::spawn_kernel("syncd", syncd, 0, crate::sched::PRIO_IDLE_WORK); } }

/// Disks for the installer wizard: identity, existing layout (blank only after a
/// complete zero scan) and whether it carries the running HKOS live/boot ESP.
/// Full zero scans above 256 MiB use the cancellable, yielding background scan helper.
const INSTALLER_SCAN_MAX: u64 = 256 << 11; // 256 MiB in sectors (instant scan; larger disks use background scan or W: wipe & format)
const CHUNK: u64 = disk_safety::MAX_AUTOFORMAT_BYTES / 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum BlankScanState {
    Idle = 0,
    Running = 1,
    Blank = 2,
    Occupied = 3,
    Cancelled = 4,
    IoError = 5,
    Invalid = 6,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlankScanProgress {
    pub state: BlankScanState,
    pub disk: usize,
    pub done_sectors: u64,
    pub total_sectors: u64,
    pub generation: u64,
}

static BLANK_SCAN_STATE: AtomicU8 = AtomicU8::new(BlankScanState::Idle as u8);
static BLANK_SCAN_DISK: AtomicUsize = AtomicUsize::new(usize::MAX);
static BLANK_SCAN_DONE_SECTORS: AtomicU64 = AtomicU64::new(0);
static BLANK_SCAN_TOTAL_SECTORS: AtomicU64 = AtomicU64::new(0);
static BLANK_SCAN_GENERATION: AtomicU64 = AtomicU64::new(0);
static BLANK_SCAN_CANCEL: AtomicBool = AtomicBool::new(false);

fn decode_scan_state(v: u8) -> BlankScanState {
    match v {
        1 => BlankScanState::Running,
        2 => BlankScanState::Blank,
        3 => BlankScanState::Occupied,
        4 => BlankScanState::Cancelled,
        5 => BlankScanState::IoError,
        6 => BlankScanState::Invalid,
        _ => BlankScanState::Idle,
    }
}

/// Full-disk zero scan with cooperative yielding and atomic cancel/progress tracking.
/// Never equates cancellation, I/O errors, or partial samples with `BlankScanState::Blank`.
pub fn scan_disk_blank_cancellable(disk: usize, cancel: &AtomicBool, progress_sectors: &AtomicU64) -> BlankScanState {
    progress_sectors.store(0, Ordering::Release);
    if cancel.load(Ordering::Acquire) { return BlankScanState::Cancelled; }
    let sectors = {
        let disks = DISKS.lock();
        let Some(d) = disks.get(disk) else { return BlankScanState::IoError; };
        let n = d.lock().sectors(); n
    };
    if sectors == 0 { return BlankScanState::Invalid; }
    let chunk_sectors = (disk_safety::SCAN_BYTES / 512).max(1) as u64;
    let mut buf = alloc::vec![0u8; chunk_sectors as usize * 512];
    let mut done = 0u64;
    while done < sectors {
        if cancel.load(Ordering::Acquire) { return BlankScanState::Cancelled; }
        let n = (sectors - done).min(chunk_sectors) as usize;
        let bytes = n * 512;
        buf[..bytes].fill(0xff);
        let ok = {
            let disks = DISKS.lock();
            let Some(d) = disks.get(disk) else { return BlankScanState::IoError; };
            let r = d.lock().read(done, &mut buf[..bytes]); r
        };
        if !ok { return BlankScanState::IoError; }
        if buf[..bytes].iter().any(|&b| b != 0) { return BlankScanState::Occupied; }
        done += n as u64;
        progress_sectors.store(done, Ordering::Release);
        crate::sched::yield_now();
    }
    if done == sectors && !cancel.load(Ordering::Acquire) {
        BlankScanState::Blank
    } else {
        BlankScanState::Cancelled
    }
}

extern "C" fn background_blank_scan_task(disk: u64) {
    let result = scan_disk_blank_cancellable(disk as usize, &BLANK_SCAN_CANCEL, &BLANK_SCAN_DONE_SECTORS);
    BLANK_SCAN_STATE.store(result as u8, Ordering::Release);
}

/// Request cancellation of any active background blank scan.
pub fn cancel_blank_scan() {
    BLANK_SCAN_CANCEL.store(true, Ordering::Release);
}

/// Snapshot the current background blank-scan state and sector progress.
pub fn blank_scan_progress() -> BlankScanProgress {
    BlankScanProgress {
        state: decode_scan_state(BLANK_SCAN_STATE.load(Ordering::Acquire)),
        disk: BLANK_SCAN_DISK.load(Ordering::Acquire),
        done_sectors: BLANK_SCAN_DONE_SECTORS.load(Ordering::Acquire),
        total_sectors: BLANK_SCAN_TOTAL_SECTORS.load(Ordering::Acquire),
        generation: BLANK_SCAN_GENERATION.load(Ordering::Acquire),
    }
}

/// Start a background yielding blank scan for `disk` (intended for disks > 256 MiB).
/// Returns false if a scan is already running or the disk is unavailable/empty.
pub fn start_background_blank_scan(disk: usize) -> bool {
    let sectors = {
        let disks = DISKS.lock();
        let Some(d) = disks.get(disk) else { return false; };
        let n = d.lock().sectors(); n
    };
    if sectors == 0 { return false; }
    let cur = BLANK_SCAN_STATE.load(Ordering::Acquire);
    if cur == BlankScanState::Running as u8 { return false; }
    if BLANK_SCAN_STATE.compare_exchange(
        cur,
        BlankScanState::Running as u8,
        Ordering::AcqRel,
        Ordering::Acquire,
    ).is_err() { return false; }
    BLANK_SCAN_CANCEL.store(false, Ordering::Release);
    BLANK_SCAN_DISK.store(disk, Ordering::Release);
    BLANK_SCAN_DONE_SECTORS.store(0, Ordering::Release);
    BLANK_SCAN_TOTAL_SECTORS.store(sectors, Ordering::Release);
    BLANK_SCAN_GENERATION.fetch_add(1, Ordering::AcqRel);
    crate::sched::spawn_kernel("blank-scan", background_blank_scan_task, disk as u64, crate::sched::PRIO_IDLE_WORK);
    true
}

pub fn installer_disks() -> Vec<hkos_kernel::installer_ui::DiskChoice> {
    use hkos_kernel::installer::{self as ins, DiskIdentity, Existing};
    let n = DISKS.lock().len();
    let mut out = Vec::new();
    for disk in 0..n {
        let (sectors, model, hw_serial) = { let disks = DISKS.lock(); let d = disks[disk].lock(); (d.sectors(), d.model(), d.serial()) };
        let table = ins::effective_table(&mut |lba, bytes| read(disk, lba, bytes.div_ceil(512)).map(|mut v| { v.truncate(bytes); v }), sectors);
        let live = table.as_ref().is_some_and(|t| t.iter().any(|p| p.name == LIVE_ESP_NAME || p.name == "HKOS LIVE"));
        let bg_blank = {
            let p = blank_scan_progress();
            p.state == BlankScanState::Blank
                && p.disk == disk
                && p.total_sectors == sectors
                && p.done_sectors == sectors
        };
        let existing = match table {
            Some(t) => Existing::Gpt(t),
            None if sectors <= INSTALLER_SCAN_MAX && (0..sectors).step_by(CHUNK as usize).all(|f| region_blank(disk, f, CHUNK.min(sectors - f)) == Scan::Blank) => Existing::Blank,
            None if sectors > INSTALLER_SCAN_MAX && bg_blank => Existing::Blank,
            None => Existing::Unrecognised,
        };
        let model = if model.trim().is_empty() { alloc::format!("disk{}", disk) } else { model.trim().into() };
        let boot_code_free = read(disk, 0, 1).is_some_and(|m| m[..440].iter().all(|&b| b == 0));
        out.push(hkos_kernel::installer_ui::DiskChoice { id: DiskIdentity { model, serial: if hw_serial.is_empty() { String::from(NO_SERIAL) } else { hw_serial }, sectors }, existing, live_medium: live, boot_code_free });
    }
    out
}

/// Shown when the device reports no hardware serial; such disks are told apart only by model and size.
pub const NO_SERIAL: &str = "(no serial reported)";
/// Hardware identity of disk `i` now: (model, serial or NO_SERIAL, sectors).
pub fn disk_identity(i: usize) -> Option<(String, String, u64)> { let disks = DISKS.lock(); let d = disks.get(i)?.lock(); let s = d.serial(); Some((d.model().trim().into(), if s.is_empty() { NO_SERIAL.into() } else { s }, d.sectors())) }
/// Partition name mkliveusb gives the live USB's ESP (installed disks use "EFI System Partition").
const LIVE_ESP_NAME: &str = "HKOS EFI System";
/// (disk, first LBA, sectors) of the live USB ESP the installer clones.
pub fn live_esp() -> Option<(usize, u64, u64)> {
    use hkos_kernel::installer as ins;
    let n = DISKS.lock().len();
    for disk in 0..n {
        let sectors = { let disks = DISKS.lock(); let s = disks[disk].lock().sectors(); s };
        let Some(t) = ins::effective_table(&mut |lba, bytes| read(disk, lba, bytes.div_ceil(512)).map(|mut v| { v.truncate(bytes); v }), sectors) else { continue };
        if let Some(p) = t.iter().find(|p| p.name == LIVE_ESP_NAME && p.type_guid == ins::ESP_TYPE_GUID) { return Some((disk, p.first, p.last - p.first + 1)); }
    }
    None
}
struct WholeDisk(usize);
impl hkos_kernel::installer::SectorDev for WholeDisk {
    fn sectors(&self) -> u64 { let disks = DISKS.lock(); disks.get(self.0).map(|d| d.lock().sectors()).unwrap_or(0) }
    fn read(&mut self, lba: u64, buf: &mut [u8]) -> bool { let disks = DISKS.lock(); let Some(d) = disks.get(self.0) else { return false }; let ok = d.lock().read(lba, buf); drop(disks); crate::sched::yield_now(); ok }
    fn write(&mut self, lba: u64, buf: &[u8]) -> bool { let disks = DISKS.lock(); let Some(d) = disks.get(self.0) else { return false }; let ok = d.lock().write(lba, buf); drop(disks); crate::sched::yield_now(); ok }
    fn flush(&mut self) -> bool { let disks = DISKS.lock(); let Some(d) = disks.get(self.0) else { return false }; let ok = d.lock().flush(); ok }
}
struct LivePart { disk: usize, first: u64, n: u64 }
impl hkos_kernel::fat32w::Part for LivePart {
    fn sectors(&self) -> u64 { self.n }
    fn read(&mut self, l: u64, b: &mut [u8]) -> bool { if l + (b.len() as u64).div_ceil(512) > self.n { return false; } let disks = DISKS.lock(); let Some(d) = disks.get(self.disk) else { return false }; let ok = d.lock().read(self.first + l, b); ok }
    fn write(&mut self, _: u64, _: &[u8]) -> bool { false } // the live medium is never written
    fn flush(&mut self) -> bool { true }
}
/// Writable ESP of the installed system (never the live medium): (disk, first LBA, sectors, path prefix).
pub fn installed_esp() -> Option<(usize, u64, u64, &'static str)> {
    use hkos_kernel::installer as ins;
    let n = DISKS.lock().len();
    for disk in 0..n {
        let sectors = { let disks = DISKS.lock(); let s = disks[disk].lock().sectors(); s };
        let Some(t) = ins::effective_table(&mut |lba, bytes| read(disk, lba, bytes.div_ceil(512)).map(|mut v| { v.truncate(bytes); v }), sectors) else { continue };
        for p in t.iter().filter(|p| p.type_guid == ins::ESP_TYPE_GUID && p.name != LIVE_ESP_NAME) {
            let mut part = EspDisk { disk, first: p.first, n: p.last - p.first + 1 };
            let Ok(v) = hkos_kernel::fat32w::Vol::open(&mut part) else { continue };
            if v.lookup(&mut part, "EFI/HKOS/KERNEL.ELF").is_ok() { return Some((disk, p.first, part.n, "EFI/HKOS")); }
            if v.lookup(&mut part, "HKOSKERNEL").is_ok() { return Some((disk, p.first, part.n, "HKOS")); }
        }
    }
    None
}
/// Read/write access to one ESP partition (bounds-checked).
pub struct EspDisk { pub disk: usize, pub first: u64, pub n: u64 }
impl hkos_kernel::fat32w::Part for EspDisk {
    fn sectors(&self) -> u64 { self.n }
    fn read(&mut self, l: u64, b: &mut [u8]) -> bool { if l + (b.len() as u64).div_ceil(512) > self.n { return false; } let disks = DISKS.lock(); let Some(d) = disks.get(self.disk) else { return false }; let ok = d.lock().read(self.first + l, b); ok }
    fn write(&mut self, l: u64, b: &[u8]) -> bool { if l + (b.len() as u64).div_ceil(512) > self.n { return false; } let disks = DISKS.lock(); let Some(d) = disks.get(self.disk) else { return false }; let ok = d.lock().write(self.first + l, b); ok }
    fn flush(&mut self) -> bool { let disks = DISKS.lock(); let Some(d) = disks.get(self.disk) else { return false }; let ok = d.lock().flush(); ok }
}
static LIVE_ESP_RAM: SpinLock<Option<(u64, u64)>> = SpinLock::new(None);
/// Register the UEFI-captured boot ESP image in RAM (used when booting from Live ISO/CD-ROM).
pub fn set_live_esp_ram(phys: u64, bytes: u64) {
    if phys != 0 && bytes >= 512 { *LIVE_ESP_RAM.lock() = Some((phys, bytes)); }
}
/// Sector count of the live boot ESP (disk partition first, then UEFI RAM fallback).
pub fn live_esp_sectors() -> Option<u64> {
    live_esp().map(|(_, _, n)| n).or_else(|| LIVE_ESP_RAM.lock().map(|(_, b)| b / 512))
}
struct RamPart { base: *const u8, n: u64 }
impl hkos_kernel::fat32w::Part for RamPart {
    fn sectors(&self) -> u64 { self.n }
    fn read(&mut self, l: u64, b: &mut [u8]) -> bool {
        let secs = (b.len() as u64).div_ceil(512);
        if l.saturating_add(secs) > self.n { return false; }
        unsafe { core::ptr::copy_nonoverlapping(self.base.add((l * 512) as usize), b.as_mut_ptr(), b.len()); }
        true
    }
    fn write(&mut self, _: u64, _: &[u8]) -> bool { false }
    fn flush(&mut self) -> bool { true }
}
/// Read a file from the live USB ESP or UEFI-captured Live ISO ESP (read-only).
pub fn live_file(path: &str, max: usize) -> Option<Vec<u8>> {
    if let Some((disk, first, n)) = live_esp() {
        let mut p = LivePart { disk, first, n };
        if let Ok(v) = hkos_kernel::fat32w::Vol::open(&mut p) {
            if let Ok(data) = v.read_file(&mut p, path, max) { return Some(data); }
        }
    }
    let (phys, bytes) = (*LIVE_ESP_RAM.lock())?;
    let mut p = RamPart { base: crate::mm::phys_ptr::<u8>(phys), n: bytes / 512 };
    let v = hkos_kernel::fat32w::Vol::open(&mut p).ok()?; v.read_file(&mut p, path, max).ok()
}
/// Write a confirmed installer plan to `disk`, cloning the live ESP (or adding \EFI\HKOS to a shared one). Refuses the live medium itself.
pub fn install_to(disk: usize, id: &hkos_kernel::installer::DiskIdentity, ex: &hkos_kernel::installer::Existing, plan: &hkos_kernel::installer::Plan, progress: &mut dyn FnMut(hkos_kernel::installer::Stage)) -> Result<(), hkos_kernel::installer::InstallError> {
    use hkos_kernel::installer::{InstallError, Role};
    // Serialize installer writes against foreign mount publication. Never rewrite
    // a disk containing a live system or secondary filesystem namespace.
    let _mount_guard = super::foreign::REFRESH.lock();
    if SYSTEM_PARTITION.lock().as_ref().is_some_and(|(d, _)| *d == disk)
        || super::foreign::has_mounted_disk(disk) {
        return Err(InstallError::Io("Target disk has mounted volumes; use an offline installation target"));
    }

    let disk_src = live_esp();
    let ram_src = if disk_src.is_none() { *LIVE_ESP_RAM.lock() } else { None };
    let n = if let Some((src, _, n)) = disk_src {
        if src == disk { return Err(InstallError::DeviceChanged); }
        n
    } else if let Some((_, bytes)) = ram_src {
        bytes / 512
    } else {
        return Err(InstallError::EspSource);
    };
    // The disk at this index must still be the reviewed device (hardware serial + model + size), not a swapped one.
    match disk_identity(disk) { Some((m, s, n)) if s == id.serial && n == id.sectors && (m == id.model || (m.is_empty() && id.model == alloc::format!("disk{}", disk))) => {} _ => return Err(InstallError::DeviceChanged) }
    if let Some(e) = plan.parts.iter().find(|p| p.role == Role::Esp) { if e.sectors() < n { return Err(InstallError::EspSize); } }
    let shared = !plan.parts.iter().any(|p| p.role == Role::Esp);
    let need_bios = plan.parts.iter().any(|p| p.role == Role::BiosBoot);
    let (efi, kernel, initrd) = if shared || need_bios {
        (live_file("EFI/BOOT/BOOTX64.EFI", 8 << 20).ok_or(InstallError::EspSource)?, live_file("HKOSKERNEL", 64 << 20).ok_or(InstallError::EspSource)?, live_file("INITRAMFS", 64 << 20).ok_or(InstallError::EspSource)?)
    } else { (Vec::new(), Vec::new(), Vec::new()) };
    let loader = if need_bios { Some(live_file("HKBIOS.BIN", 64 << 10).ok_or(InstallError::BiosPayload)?) } else { None };
    let slots = hkos_kernel::update::Slots::new(hkos_kernel::update::Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or(hkos_kernel::update::Version(0, 0, 0))).format().map(|b| b.to_vec()).unwrap_or_default();
    let files: [(&str, &[u8]); 4] = [("BOOTX64.EFI", &efi), ("KERNEL.ELF", &kernel), ("INITRD.TAR", &initrd), ("SLOTS", &slots)];
    let mut esp = |off: u64, buf: &mut [u8]| -> bool {
        let secs = (buf.len() as u64).div_ceil(512);
        if off >= n { buf.fill(0); return true; }
        if off.saturating_add(secs) > n {
            let source_bytes = ((n - off) * 512) as usize;
            let (source, padding) = buf.split_at_mut(source_bytes);
            padding.fill(0);
            if let Some((src, first, _)) = disk_src {
                let disks = DISKS.lock(); let Some(d) = disks.get(src) else { return false }; let ok = d.lock().read(first + off, source); return ok;
            } else if let Some((phys, _)) = ram_src {
                unsafe { core::ptr::copy_nonoverlapping(crate::mm::phys_ptr::<u8>(phys).add((off * 512) as usize), source.as_mut_ptr(), source.len()); }
                return true;
            }
            return false;
        }
        if let Some((src, first, _)) = disk_src {
            let disks = DISKS.lock(); let Some(d) = disks.get(src) else { return false }; let ok = d.lock().read(first + off, buf); ok
        } else if let Some((phys, _)) = ram_src {
            unsafe { core::ptr::copy_nonoverlapping(crate::mm::phys_ptr::<u8>(phys).add((off * 512) as usize), buf.as_mut_ptr(), buf.len()); }
            true
        } else { false }
    };
    hkos_kernel::installer::execute(&mut WholeDisk(disk), id, ex, plan, hkos_kernel::installer::Payload { esp_src: &mut esp, efi_files: if shared { &files } else { &[] }, bios: loader.as_deref().map(|l| (l, &kernel[..], &initrd[..])) }, progress)
}
