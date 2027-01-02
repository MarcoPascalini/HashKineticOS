// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Automatic read-only mounting of foreign Windows filesystems.
use crate::drivers::block::DISKS;
use alloc::vec;
use hkos_kernel::{foreignfs::{self, Entry, Source}, linuxfs, storage as st};
#[cfg(feature = "ext4-write-test")]
#[path = "native_ext4.rs"]
mod native_ext4;
#[cfg(feature = "ntfs-write-test")]
#[path = "native_ntfs.rs"]
mod native_ntfs;

/// Every partition seen at boot, readable or not (C: is the HKOS system and is not listed here).
pub static VOLUMES: crate::sync::SpinLock<alloc::vec::Vec<hkos_kernel::drive_letters::Volume>> = crate::sync::SpinLock::new(alloc::vec::Vec::new());
/// Remembered (partition identity, letter) table, loaded from and saved to LETTERS_FILE at boot.
static SAVED: crate::sync::SpinLock<alloc::vec::Vec<(alloc::string::String, char)>> = crate::sync::SpinLock::new(alloc::vec::Vec::new());
pub const LETTERS_FILE: &str = "/home/.hkos/drive-letters.conf";
fn register(id: alloc::string::String, disk: usize, part: usize, fs: &str, sectors: u64, path: Option<alloc::string::String>) {
    register_mode(id, disk, part, fs, sectors, path, false);
}
fn disk_medium(disk: usize) -> hkos_kernel::drive_letters::MediumKind {
    crate::drivers::block::disk_medium(disk)
}
fn register_mode(id: alloc::string::String, disk: usize, part: usize, fs: &str, sectors: u64, path: Option<alloc::string::String>, writable: bool) {
    let medium = disk_medium(disk);
    VOLUMES.lock().push(hkos_kernel::drive_letters::Volume::new(id, disk, part, fs.into(), sectors, path, writable).with_medium(medium));
}
/// Load the remembered letters, assign, and save the table back when it changed (root-owned 0644).
fn remember_letters() {
    let old = crate::fs::read_all(LETTERS_FILE).ok().map(|b| hkos_kernel::drive_letters::parse_table(&alloc::string::String::from_utf8_lossy(&b))).unwrap_or_default();
    let (_, table) = hkos_kernel::drive_letters::assign_saved(system_volume(), VOLUMES.lock().clone(), &old);
    if table != old {
        if crate::fs::lookup("/home/.hkos").is_err() { let _ = crate::fs::mkdir_as("/home/.hkos", 0, 0); }
        let text = hkos_kernel::drive_letters::format_table(&table);
        let r = crate::fs::open_as(LETTERS_FILE, crate::fs::O_WRITE | crate::fs::O_CREATE | crate::fs::O_TRUNC, 0, 0).and_then(|f| f.write(text.as_bytes()));
        crate::kprintln!("HKOS_DRIVE_LETTERS_SAVED ok={} entries={} persistent={}", r.is_ok(), table.len(), crate::fs::persist::mounted());
    } else { crate::kprintln!("HKOS_DRIVE_LETTERS_LOADED entries={}", table.len()); }
    *SAVED.lock() = table;
}
fn system_volume() -> hkos_kernel::drive_letters::Volume {
    hkos_kernel::drive_letters::Volume::new(alloc::string::String::new(), usize::MAX, 0, if crate::fs::persist::mounted() { "HKFS2".into() } else { "RAM".into() }, crate::fs::persist::usage().map_or(0, |(_, total)| total.saturating_mul(8)), Some("/".into()), true)
}
/// Actual access mode, shared by desktop drive list and properties.
pub fn access_label(v: &hkos_kernel::drive_letters::Volume) -> &'static str {
    if v.path.is_none() { "Unavailable" }
    else if v.disk == usize::MAX && v.fs == "RAM" { "Read/write (volatile)" }
    else if v.path.as_ref().is_some_and(|p| is_quarantined_path(p)) { "Quarantined (read-only; repair required)" }
    else if v.writable { "Read/write" }
    else if matches!(v.fs.as_str(), "FAT12" | "FAT16" | "FAT32") && v.path.as_ref().is_some_and(|p| LIVE_FAT.lock().iter().any(|(base, _, _, _)| base == p)) { "Read-only (live file reads)" }
    else if v.fs == "HKFS2" { "Read-only (mounted HKFS2)" }
    else if v.fs.starts_with("ISO9660") { "Read-only (ISO9660 optical disc)" }
    else { "Read-only (limited snapshot)" }
}
/// Honest filesystem kind for a drive/volume label, used by Explorer properties and
/// transfer metadata warnings instead of assuming every `/mnt/` path is FAT32.
pub fn fs_kind_for_volume(v: &hkos_kernel::drive_letters::Volume) -> hkos_kernel::namespace::FsKind {
    use hkos_kernel::namespace::FsKind;
    let fs = v.fs.as_str();
    if fs.starts_with("ISO9660") { FsKind::Iso9660 }
    else if fs.starts_with("FAT12") { FsKind::Fat12 }
    else if fs.starts_with("FAT16") { FsKind::Fat16 }
    else if fs.starts_with("FAT32") { FsKind::Fat32 }
    else if fs.starts_with("exFAT") { FsKind::ExFat }
    else if fs.starts_with("NTFS") { FsKind::Ntfs }
    else if fs.starts_with("ext4") { FsKind::Ext4 }
    else if fs.starts_with("Btrfs") { FsKind::Btrfs }
    else if fs.starts_with("XFS") { FsKind::Xfs }
    else if fs.starts_with("HKFS2") { FsKind::Hkfs2 }
    else if fs == "RAM" { FsKind::Virtual }
    else { FsKind::Virtual }
}
/// Filesystem kind for a VFS path using the same drive-volume table the UI displays.
pub fn fs_kind_for_path(path: &str) -> hkos_kernel::namespace::FsKind {
    let vols = VOLUMES.lock();
    match hkos_kernel::drive_letters::volume_for_path(&vols, path) {
        Some(v) => fs_kind_for_volume(v),
        None => hkos_kernel::namespace::FsKind::Hkfs2,
    }
}
/// Current drive-letter table: C: = HKOS system root, then every other partition.
pub(super) fn mounted_disk_path(path: &str) -> bool {
    if path.strip_prefix("/mnt/disk").and_then(|tail| tail.split('/').next())
        .and_then(|name| name.split_once('p'))
        .is_some_and(|(disk, part)| disk.parse::<usize>().is_ok() && part.parse::<usize>().is_ok()) { return true; }
    let vols = VOLUMES.lock();
    hkos_kernel::drive_letters::volume_for_path(&vols, path)
        .is_some_and(|v| v.disk != usize::MAX && v.path.as_deref() != Some("/"))
}

pub(super) fn check_attached(path: &str) -> Result<(), crate::fs::FsError> {
    let disk = {
        let vols = VOLUMES.lock();
        let v = hkos_kernel::drive_letters::volume_for_path(&vols, path).ok_or(crate::fs::FsError::Io)?;
        if v.disk == usize::MAX || v.path.is_none() { return Err(crate::fs::FsError::Io); }
        v.disk
    };
    if crate::drivers::block::is_removed(disk) { return Err(crate::fs::FsError::Io); }
    Ok(())
}

pub fn drives() -> alloc::vec::Vec<hkos_kernel::drive_letters::Drive> {
    let saved = SAVED.lock().clone();
    hkos_kernel::drive_letters::assign_saved(system_volume(), VOLUMES.lock().clone(), &saved).0
}
struct DiskSource { disk: usize, start: u64, sectors: u64 }
impl Source for DiskSource {
    fn len(&self) -> u64 { self.sectors.saturating_mul(512) }
    fn read_at(&mut self, offset: u64, out: &mut [u8]) -> bool {
        if offset.checked_add(out.len() as u64).is_none_or(|end| end > self.len()) { return false; }
        let mut done = 0;
        while done < out.len() {
            let pos = offset + done as u64; let Some(lba) = self.start.checked_add(pos / 512) else { return false; }; let within = (pos % 512) as usize;
            // Batch aligned sectors, bounded to the existing SATA/NVMe bounce size.
            let aligned = ((out.len() - done) / 512).min(8) * 512;
            if within == 0 && aligned != 0 {
                let ok = { let disks = DISKS.lock(); let Some(d) = disks.get(self.disk) else { return false; }; let ok = d.lock().read(lba, &mut out[done..done + aligned]); ok };
                if !ok { return false; }
                done += aligned; continue;
            }
            let mut sector = [0u8; 512];
            let ok = { let disks = DISKS.lock(); let Some(d) = disks.get(self.disk) else { return false; }; let ok = d.lock().read(lba, &mut sector); ok };
            if !ok { return false; }
            let n = (512 - within).min(out.len() - done); out[done..done + n].copy_from_slice(&sector[within..within + n]); done += n;
        }
        true
    }
}
fn sector(disk: usize, lba: u64) -> Option<[u8; 512]> {
    let mut b = [0; 512]; let disks = DISKS.lock(); let ok = disks.get(disk)?.lock().read(lba, &mut b); ok.then_some(b)
}
fn safe_name(s: &str) -> bool { !s.is_empty() && s != "." && s != ".." && !s.contains('/') && !s.contains('\0') }
// Transfer snapshot buffers to the VFS without duplicating entire application images.
fn import(path: &str, entries: alloc::vec::Vec<Entry>, count: &mut usize, readonly: bool) {
    for e in entries {
        if *count >= 4096 || !safe_name(&e.name) { continue; }
        *count += 1; let p = alloc::format!("{}/{}", path, e.name);
        if e.dir { crate::fs::mkdir_p_system(&p, readonly); import(&p, e.children, count, readonly); }
        else { let _ = crate::fs::add_system_file(&p, e.data, readonly); }
    }
}
static USAGE: crate::sync::SpinLock<alloc::vec::Vec<(usize,usize,u64,u64)>> = crate::sync::SpinLock::new(alloc::vec::Vec::new());
fn set_usage(disk: usize, part: usize, used: u64, total: u64) {
    let clamped_used = used.min(total);
    let mut table = USAGE.lock();
    if let Some(entry) = table.iter_mut().find(|x| x.0 == disk && x.1 == part) {
        entry.2 = clamped_used;
        entry.3 = total;
    } else {
        table.push((disk, part, clamped_used, total));
    }
}
/// Allocation snapshot captured at mount (and updated on FAT32 mutations), never performs disk I/O during desktop rendering.
pub fn usage(disk: usize, part: usize) -> Option<(u64,u64)> {
    if crate::drivers::block::is_removed(disk) { return None; }
    USAGE.lock().iter().find(|x| x.0==disk && x.1==part).map(|x|(x.2.min(x.3),x.3))
}
/// Return bounded `(total_bytes, used_bytes, free_bytes)` for a mounted or inspected foreign volume.
/// Also serves cached usage for inspected, unmounted volumes; never falls back to primary HKFS2.
fn cached_unmounted_usage(
    volume: &hkos_kernel::drive_letters::Volume,
    snapshot: Option<(u64, u64)>,
) -> Option<(u64, u64, u64)> {
    if volume.disk == usize::MAX || volume.path.is_some() { return None; }
    let (used, total) = snapshot?;
    let used = used.min(total);
    Some((total, used, total - used))
}

#[cfg(test)]
mod cached_usage_tests {
    use super::*;

    #[test]
    fn unmounted_inspection_usage_is_bounded() {
        let volume = hkos_kernel::drive_letters::Volume::new(
            "gpt:test".into(), 0, 1, "HKFS2 extended (verified, read-only)".into(),
            100, None, false,
        );
        assert_eq!(cached_unmounted_usage(&volume, Some((30, 100))), Some((100, 30, 70)));
        assert_eq!(cached_unmounted_usage(&volume, Some((120, 100))), Some((100, 100, 0)));
        assert_eq!(cached_unmounted_usage(&volume, None), None);
    }

    #[test]
    fn cached_unmounted_usage_rejects_mounted_and_system_volumes() {
        let mounted = hkos_kernel::drive_letters::Volume::new(
            "gpt:mounted".into(), 0, 1, "FAT32".into(), 100, Some("/mnt/fat".into()), false,
        );
        let system = hkos_kernel::drive_letters::Volume::new(
            "".into(), usize::MAX, 0, "HKFS2".into(), 100, None, false,
        );
        assert_eq!(cached_unmounted_usage(&mounted, Some((30, 100))), None);
        assert_eq!(cached_unmounted_usage(&system, Some((30, 100))), None);
    }
}

pub fn volume_usage(path: &str) -> Option<(u64, u64, u64)> {
    let (disk, part, base) = if let Some(rest) = path.strip_prefix("/drives/") {
        let b = rest.as_bytes();
        let letter = b.first().filter(|c| c.is_ascii_alphabetic() && (b.len() == 1 || b[1] == b'/'))
            .map(|c| (*c as char).to_ascii_uppercase())?;
        let d = drives().into_iter().find(|d| d.letter == Some(letter))?;
        if d.vol.disk == usize::MAX { return None; }
        let Some(base) = d.vol.path.clone() else {
            return cached_unmounted_usage(&d.vol, usage(d.vol.disk, d.vol.part));
        };
        (d.vol.disk, d.vol.part, base)
    } else if path == "/mnt" || path.starts_with("/mnt/") {
        let vols = VOLUMES.lock();
        let v = hkos_kernel::drive_letters::volume_for_path(&vols, path)?;
        if v.disk == usize::MAX { return None; }
        let base = v.path.clone()?;
        (v.disk, v.part, base)
    } else {
        return None;
    };
    if crate::drivers::block::is_removed(disk) { return None; }
    if let Some((_, d, start, sectors)) = WRITABLE_FAT.lock().iter().find(|(b, d, _, _)| b == &base && *d == disk).cloned() {
        let mut src = DiskSource { disk: d, start, sectors };
        if let Some((_, Some((used, total)))) = foreignfs::fat_usage(&mut src) {
            set_usage(disk, part, used, total);
        }
    }
    let (used, total) = usage(disk, part)?;
    let clamped_used = used.min(total);
    Some((total, clamped_used, total.saturating_sub(clamped_used)))
}
// Partition bounds for live FAT32 preview; never grants write access.
static LIVE_FAT: crate::sync::SpinLock<alloc::vec::Vec<(alloc::string::String,usize,u64,u64)>> = crate::sync::SpinLock::new(alloc::vec::Vec::new());
// Partition bounds for validated clean FAT32 volumes eligible for VFS writes via pure/fat32w.rs.
static WRITABLE_FAT: crate::sync::SpinLock<alloc::vec::Vec<(alloc::string::String,usize,u64,u64)>> = crate::sync::SpinLock::new(alloc::vec::Vec::new());
// Volumes latched read-only after any potentially mutating I/O or corruption failure until unmount/recovery.
static QUARANTINED_FAT: crate::sync::SpinLock<alloc::vec::Vec<(alloc::string::String,usize,u64,u64)>> = crate::sync::SpinLock::new(alloc::vec::Vec::new());
/// Explicit opt-in gate for general foreign FAT32 VFS writes. Production mounts foreign FAT32 read-only by default.
pub static FOREIGN_FAT32_WRITE_OPT_IN: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
impl hkos_kernel::fat32w::Part for DiskSource {
    fn sectors(&self) -> u64 { self.sectors }
    fn read(&mut self, lba:u64, b:&mut [u8])->bool { lba.checked_mul(512).is_some_and(|off| self.read_at(off,b)) }
    fn write(&mut self, _:u64, _:&[u8])->bool { false }
    fn flush(&mut self)->bool { false }
}
/// Dedicated partition-bounded read/write adapter used ONLY for validated clean FAT32 volumes.
struct WritableFatPart { disk: usize, start: u64, sectors: u64, write_failed: bool }
impl hkos_kernel::fat32w::Part for WritableFatPart {
    fn sectors(&self) -> u64 { self.sectors }
    fn read(&mut self, lba: u64, b: &mut [u8]) -> bool {
        if crate::drivers::block::is_removed(self.disk) || b.len() % 512 != 0 { return false; }
        let n = (b.len() / 512) as u64;
        if lba.checked_add(n).is_none_or(|end| end > self.sectors) { return false; }
        let Some(phys) = self.start.checked_add(lba) else { return false; };
        let disks = DISKS.lock(); let Some(d) = disks.get(self.disk) else { return false; };
        let ok = d.lock().read(phys, b); ok
    }
    fn write(&mut self, lba: u64, b: &[u8]) -> bool {
        if crate::drivers::block::is_removed(self.disk) || b.len() % 512 != 0 { self.write_failed = true; return false; }
        let n = (b.len() / 512) as u64;
        if lba.checked_add(n).is_none_or(|end| end > self.sectors) { self.write_failed = true; return false; }
        let Some(phys) = self.start.checked_add(lba) else { self.write_failed = true; return false; };
        let disks = DISKS.lock(); let Some(d) = disks.get(self.disk) else { self.write_failed = true; return false; };
        let ok = d.lock().write(phys, b);
        if !ok { self.write_failed = true; }
        ok
    }
    fn flush(&mut self) -> bool {
        if crate::drivers::block::is_removed(self.disk) { self.write_failed = true; return false; }
        let disks = DISKS.lock(); let Some(d) = disks.get(self.disk) else { self.write_failed = true; return false; };
        let ok = d.lock().flush();
        if !ok { self.write_failed = true; }
        ok
    }
}
fn quarantine_fat_volume(base: &str, disk: usize, start: u64, sectors: u64) {
    WRITABLE_FAT.lock().retain(|(b, d, s, len)| !(b == base && *d == disk && *s == start && *len == sectors));
    let mut q = QUARANTINED_FAT.lock();
    if !q.iter().any(|(b, d, s, len)| b == base && *d == disk && *s == start && *len == sectors) {
        q.push((alloc::string::String::from(base), disk, start, sectors));
    }
    drop(q);
    for v in VOLUMES.lock().iter_mut() {
        if v.disk == disk && v.path.as_deref() == Some(base) {
            v.writable = false;
        }
    }
    crate::kprintln!("HKOS_FAT32_QUARANTINED disk={} start={} path={}", disk, start, base);
}
fn is_quarantined_path(path: &str) -> bool {
    QUARANTINED_FAT.lock().iter().any(|(base, _, _, _)| {
        path == base.as_str() || path.strip_prefix(base.as_str()).is_some_and(|p| p.starts_with('/'))
    })
}
/// Returns true if `path` resides on a foreign FAT32 volume that has been quarantined after an error.
pub fn is_quarantined(path: &str) -> bool {
    is_quarantined_path(path)
}
fn fat_err(e: hkos_kernel::fat32w::FatError) -> crate::fs::FsError {
    use crate::fs::FsError;
    use hkos_kernel::fat32w::FatError;
    match e {
        FatError::NotFound => FsError::NotFound,
        FatError::Exists => FsError::Exists,
        FatError::NoSpace | FatError::NoDirSlot | FatError::TooLarge => FsError::Quota,
        FatError::BadName => FsError::Invalid,
        FatError::Dirty | FatError::NotFat32 => FsError::ReadOnly,
        FatError::Io | FatError::Corrupt => FsError::Io,
    }
}
fn fat32_target(path: &str) -> Option<(alloc::string::String, usize, u64, u64, alloc::string::String, alloc::string::String)> {
    let (base, disk, start, sectors) = WRITABLE_FAT.lock().iter()
        .find(|(base, _, _, _)| path.strip_prefix(base.as_str()).is_some_and(|p| p.starts_with('/'))).cloned()?;
    let rel = path.strip_prefix(base.as_str())?.trim_start_matches('/');
    let (parent, name) = match rel.rsplit_once('/') {
        Some((p, n)) => (alloc::string::String::from(p), alloc::string::String::from(n)),
        None => (alloc::string::String::new(), alloc::string::String::from(rel)),
    };
    Some((base, disk, start, sectors, parent, name))
}
fn run_fat32_mut(path: &str, op: impl FnOnce(&mut WritableFatPart, &hkos_kernel::fat32w::Vol, &str, &str) -> Result<(), hkos_kernel::fat32w::FatError>) -> Option<Result<(), crate::fs::FsError>> {
    if is_quarantined_path(path) {
        return Some(Err(crate::fs::FsError::ReadOnly));
    }
    let (base, disk, start, sectors, parent, name) = fat32_target(path)?;
    if !FOREIGN_FAT32_WRITE_OPT_IN.load(core::sync::atomic::Ordering::Acquire) {
        return Some(Err(crate::fs::FsError::ReadOnly));
    }
    if crate::drivers::block::is_removed(disk) {
        quarantine_fat_volume(&base, disk, start, sectors);
        return Some(Err(crate::fs::FsError::Io));
    }
    let mut part = WritableFatPart { disk, start, sectors, write_failed: false };
    let res = (|| {
        let vol = hkos_kernel::fat32w::Vol::open_read(&mut part).map_err(fat_err)?;
        if !vol.clean(&mut part).map_err(fat_err)? { return Err(crate::fs::FsError::ReadOnly); }
        let vol = if vol.is_fat32() {
            hkos_kernel::fat32w::Vol::open(&mut part).map_err(fat_err)?
        } else {
            hkos_kernel::fat32w::Vol::open_legacy_write(&mut part).map_err(fat_err)?
        };
        op(&mut part, &vol, &parent, &name).map_err(fat_err)
    })();
    if part.write_failed || matches!(res, Err(crate::fs::FsError::Io | crate::fs::FsError::ReadOnly)) {
        quarantine_fat_volume(&base, disk, start, sectors);
    } else if res.is_ok() {
        let mut src = DiskSource { disk, start, sectors };
        if let Some((_, Some((used, total)))) = foreignfs::fat_usage(&mut src) {
            let part_idx = VOLUMES.lock().iter().find(|v| v.disk == disk && v.path.as_deref() == Some(base.as_str())).map(|v| v.part);
            if let Some(pidx) = part_idx { set_usage(disk, pidx, used, total); }
        }
    }
    Some(res)
}
/// Create a file on a validated clean foreign FAT volume. Returns None for non-FAT paths.
pub fn fat32_create(path: &str, data: &[u8]) -> Option<Result<(), crate::fs::FsError>> {
    let _guard = REFRESH.lock();
    run_fat32_mut(path, |part, vol, parent, name| hkos_kernel::fat32w::create_file(part, vol, parent, name, data))
}
/// Replace an existing file on a validated clean foreign FAT volume. Returns None for non-FAT paths.
pub fn fat32_write(path: &str, data: &[u8]) -> Option<Result<(), crate::fs::FsError>> {
    let _guard = REFRESH.lock();
    let result = run_fat32_mut(path, |part, vol, parent, name| hkos_kernel::fat32w::replace_file(part, vol, parent, name, data));
    // A vanished mount must never turn a failed write into a RAM-only success.
    if result.is_none() && mounted_disk_path(path) { return Some(Err(crate::fs::FsError::Io)); }
    result
}
/// Delete an existing short-name file on a validated clean FAT32 volume. Returns None for non-FAT32 paths.
pub fn fat32_delete(path: &str) -> Option<Result<(), crate::fs::FsError>> {
    let _guard = REFRESH.lock();
    run_fat32_mut(path, |part, vol, parent, name| {
        let rel = if parent.is_empty() { name.into() } else { alloc::format!("{}/{}", parent, name) };
        let (is_dir, _, _) = vol.lookup(part, &rel)?;
        if is_dir {
            if vol.is_fat32() {
                hkos_kernel::fat32w::delete_dir(part, vol, parent, name)
            } else {
                hkos_kernel::fat32w::remove_legacy_dir(part, vol, parent, name)
            }
        } else {
            hkos_kernel::fat32w::delete_file(part, vol, parent, name)
        }
    })
}
/// Create a directory on a validated clean FAT12/16/32 volume.
pub fn fat32_mkdir(path: &str) -> Option<Result<(), crate::fs::FsError>> {
    let _guard = REFRESH.lock();
    run_fat32_mut(path, |part, vol, parent, name| {
        if vol.is_fat32() {
            hkos_kernel::fat32w::add_dir(part, vol, parent, name, &[])
        } else {
            hkos_kernel::fat32w::create_legacy_dir(part, vol, parent, name)
        }
    })
}
/// Rename an existing regular file or legacy directory; FAT32 directories use
/// their existing same-parent mutation path.
pub fn fat32_rename(path: &str, new_name: &str) -> Option<Result<(), crate::fs::FsError>> {
    let _guard = REFRESH.lock();
    let (base, disk, start, sectors, parent, name) = fat32_target(path)?;
    if is_quarantined_path(path) { return Some(Err(crate::fs::FsError::ReadOnly)); }
    if !FOREIGN_FAT32_WRITE_OPT_IN.load(core::sync::atomic::Ordering::Acquire) { return Some(Err(crate::fs::FsError::ReadOnly)); }
    if crate::drivers::block::is_removed(disk) { quarantine_fat_volume(&base, disk, start, sectors); return Some(Err(crate::fs::FsError::Io)); }
    let mut part = WritableFatPart { disk, start, sectors, write_failed: false };
    let res = (|| {
        let vol = hkos_kernel::fat32w::Vol::open_read(&mut part).map_err(fat_err)?;
        if !vol.clean(&mut part).map_err(fat_err)? { return Err(crate::fs::FsError::ReadOnly); }
        let rel = if parent.is_empty() { name.clone() } else { alloc::format!("{}/{}", parent, name) };
        let (is_dir, _, _) = vol.lookup(&mut part, &rel).map_err(fat_err)?;
        let vol = if vol.is_fat32() { hkos_kernel::fat32w::Vol::open(&mut part).map_err(fat_err)? } else { hkos_kernel::fat32w::Vol::open_legacy_write(&mut part).map_err(fat_err)? };
        if is_dir {
            if vol.is_fat32() {
                hkos_kernel::fat32w::rename_dir(&mut part, &vol, &parent, &name, new_name).map_err(fat_err)
            } else {
                hkos_kernel::fat32w::rename_legacy_dir(&mut part, &vol, &parent, &name, new_name).map_err(fat_err)
            }
        } else {
            hkos_kernel::fat32w::rename_file(&mut part, &vol, &parent, &name, new_name).map_err(fat_err)
        }
    })();
    if part.write_failed || matches!(res, Err(crate::fs::FsError::Io | crate::fs::FsError::ReadOnly)) { quarantine_fat_volume(&base, disk, start, sectors); }
    Some(res)
}
/// None means this path has no live FAT32 backend. Errors never fall back to stale data.
pub fn preview(path:&str, max:usize)->Option<Result<alloc::vec::Vec<u8>, hkos_kernel::fat32w::FatError>> {
    let _guard=REFRESH.lock();
    let (base,disk,start,sectors)=LIVE_FAT.lock().iter().find(|(base,_,_,_)| path.strip_prefix(base.as_str()).is_some_and(|p| p.starts_with('/'))).cloned()?;
    let relative=path.strip_prefix(base.as_str())?.trim_start_matches('/');
    use hkos_kernel::fat32w::{Vol,FatError};
    if relative.split('/').any(|p| p.is_empty() || p=="." || p==".." || p.contains('\\')) { return Some(Err(FatError::BadName)); }
    if crate::drivers::block::is_removed(disk) { return Some(Err(FatError::Io)); }
    let mut source=DiskSource{disk,start,sectors};
    Some(Vol::open_read(&mut source).and_then(|v| v.read_prefix(&mut source,relative,max.min(16384))))
}
/// Live directory metadata, restricted by the VFS caller to authorized snapshot nodes.
pub fn directory_entries(path: &str) -> Option<Result<alloc::vec::Vec<(alloc::string::String, bool, usize)>, crate::fs::FsError>> {
    let _guard = REFRESH.lock();
    if let Some(result) = secondary_directory_entries(path) { return Some(result); }
    let (base,disk,start,sectors) = LIVE_FAT.lock().iter().find(|(base,_,_,_)| path == base.as_str() || path.strip_prefix(base.as_str()).is_some_and(|p| p.starts_with('/'))).cloned()?;
    let relative = path.strip_prefix(base.as_str())?.trim_start_matches('/');
    use crate::fs::FsError;
    if !relative.is_empty() && relative.split('/').any(|p| p.is_empty() || p == "." || p == ".." || p.contains('\\')) { return Some(Err(FsError::Invalid)); }
    if crate::drivers::block::is_removed(disk) { return Some(Err(FsError::Io)); }
    let mut source = DiskSource { disk,start,sectors };
    Some(hkos_kernel::fat32w::Vol::open_read(&mut source).and_then(|v| v.directory_entries(&mut source, relative)).map_err(|_| FsError::Io))
}
/// Sequential live copy source. Never holds a refresh lock across UI callbacks.
pub struct CopySource { base: alloc::string::String, source: DiskSource, vol: hkos_kernel::fat32w::Vol, stream: hkos_kernel::fat32w::FileStream }
impl CopySource {
    pub fn size(&self) -> usize { self.stream.size() }
    pub fn position(&mut self, pos: usize) -> Result<(), crate::fs::FsError> {
        let _guard = REFRESH.lock();
        self.check_attached()?;
        self.vol.stream_position(&mut self.source, &mut self.stream, pos).map_err(|_| crate::fs::FsError::Io)
    }
    fn check_attached(&self) -> Result<(), crate::fs::FsError> {
        if crate::drivers::block::is_removed(self.source.disk) || !LIVE_FAT.lock().iter().any(|(base,disk,start,sectors)| base == &self.base && *disk == self.source.disk && *start == self.source.start && *sectors == self.source.sectors) { return Err(crate::fs::FsError::Io); }
        Ok(())
    }
    pub fn read(&mut self, max: usize) -> Result<alloc::vec::Vec<u8>, crate::fs::FsError> {
        let _guard = REFRESH.lock();
        self.check_attached()?;
        self.vol.stream_next(&mut self.source,&mut self.stream,max).map_err(|_| crate::fs::FsError::Io)
    }
}
pub fn copy_source(path: &str) -> Option<Result<CopySource, crate::fs::FsError>> {
    let _guard = REFRESH.lock();
    let (base,disk,start,sectors) = LIVE_FAT.lock().iter().find(|(base,_,_,_)| path.strip_prefix(base.as_str()).is_some_and(|p| p.starts_with('/'))).cloned()?;
    let relative = path.strip_prefix(base.as_str())?.trim_start_matches('/');
    use crate::fs::FsError;
    if relative.split('/').any(|p| p.is_empty() || p=="." || p==".." || p.contains('\\')) { return Some(Err(FsError::Invalid)); }
    if crate::drivers::block::is_removed(disk) { return Some(Err(FsError::Io)); }
    let mut source = DiskSource { disk,start,sectors };
    Some((|| {
        let vol = hkos_kernel::fat32w::Vol::open_read(&mut source).map_err(|_| FsError::Io)?;
        let stream = vol.stream(&mut source,relative).map_err(|_| FsError::Io)?;
        Ok(CopySource { base, source, vol, stream })
    })())
}
// Secondary HKFS2 imports use a physically read-only, partition-bounded adapter.
struct SecondaryDev(DiskSource);
#[derive(Clone, Copy)]
pub struct SecondaryFile { pub generation: u64, pub disk: usize, pub first: u64, pub sectors: u64, pub ino: u32, pub size: usize }
static SECONDARY_GENERATION: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);
struct SecondaryMount {
    base: alloc::string::String,
    disk: usize, first: u64, sectors: u64, generation: u64,
    fs: hkos_kernel::hkfs2::Fs<SecondaryDev>,
}
static SECONDARY_ACTIVE: crate::sync::SpinLock<alloc::vec::Vec<SecondaryMount>> = crate::sync::SpinLock::new(alloc::vec::Vec::new());
pub struct SecondaryEntry { pub name: alloc::string::String, pub file: Option<SecondaryFile>, pub children: alloc::vec::Vec<SecondaryEntry> }
impl SecondaryFile {
    pub fn read(&self, offset: usize, max: usize) -> Result<alloc::vec::Vec<u8>, crate::fs::FsError> {
        use crate::fs::FsError;
        use hkos_kernel::hkfs2;
        let _guard = REFRESH.lock();
        if crate::drivers::block::is_removed(self.disk) { return Err(FsError::Io); }
        let mut mounts = SECONDARY_ACTIVE.lock();
        let mount = mounts.iter_mut().find(|m| m.disk == self.disk && m.first == self.first && m.sectors == self.sectors && m.generation == self.generation).ok_or(FsError::Io)?;
        let fs = &mut mount.fs;
        fs.check_clean_readonly().map_err(|_| FsError::Io)?;
        let meta = fs.inode(self.ino).map_err(|_| FsError::Io)?;
        if meta.kind != hkfs2::KIND_FILE || meta.size != self.size as u64 || meta.mode & 0o020004 != 0o020004 || meta.mode & (crate::fs::MODE_HARDLINK | crate::fs::MODE_SYMLINK) != 0 { return Err(FsError::Io); }
        let end = offset.saturating_add(max.min(65536)).min(self.size);
        let mut out = alloc::vec::Vec::new();
        let mut pos = offset;
        while pos < end {
            let page = fs.read_file_page(self.ino, (pos / 4096) as u64).map_err(|_| FsError::Io)?;
            let start = pos % 4096;
            let n = (end-pos).min(page.len().saturating_sub(start));
            if n == 0 { return Err(FsError::Io); }
            out.extend_from_slice(&page[start..start+n]); pos += n;
        }
        Ok(out)
    }
}
impl hkos_kernel::hkfs2::BlockDev for SecondaryDev {
    fn blocks(&self) -> u64 { self.0.sectors / 8 }
    fn read(&mut self, block: u64, out: &mut hkos_kernel::hkfs2::Block) -> bool {
        let disks = DISKS.lock();
        let Some(d) = disks.get(self.0.disk) else { return false; };
        let mut d = d.lock();
        let Some(lba) = hkos_kernel::hkfs2::partition_block_lba(self.0.start, self.0.sectors / 8, block, d.sectors()) else { return false; };
        d.read(lba, out)
    }
    fn write(&mut self, _: u64, _: &hkos_kernel::hkfs2::Block) -> bool { false }
    fn flush(&mut self) -> bool { false }
}
// Import only explicitly world-readable ordinary entries. Private metadata, links,
// swap and system credentials must never be published through the foreign tree.
fn secondary_tree(fs: &mut hkos_kernel::hkfs2::Fs<SecondaryDev>, ino: u32, depth: usize,
    seen: &mut alloc::collections::BTreeSet<u32>, count: &mut usize, disk: usize, first: u64, sectors: u64, generation: u64)
    -> hkos_kernel::hkfs2::R<alloc::vec::Vec<SecondaryEntry>> {
    use hkos_kernel::hkfs2::{Error, KIND_DIR, KIND_FILE};
    if depth > 16 || !seen.insert(ino) || fs.inode(ino)?.size > 256 * 1024 { return Err(Error::Corrupt); }
    let mut out = alloc::vec::Vec::new();
    let mut names = alloc::collections::BTreeSet::new();
    for (name, child, kind) in fs.list(ino)? {
        if !safe_name(&name) || name.contains('\\') || !names.insert(name.clone()) { return Err(Error::Corrupt); }
        if name.starts_with('.') { continue; }
        *count += 1; if *count > 4096 { return Err(Error::TooLarge); }
        let meta = fs.inode(child)?;
        if meta.kind != kind { return Err(Error::Corrupt); }
        if meta.mode & (crate::fs::MODE_HARDLINK | crate::fs::MODE_SYMLINK) != 0 || meta.mode & 0o020000 == 0 { continue; }
        if kind == KIND_DIR && meta.mode & 0o005 == 0o005 {
            let children = secondary_tree(fs, child, depth + 1, seen, count, disk, first, sectors, generation)?;
            out.push(SecondaryEntry { name, file: None, children });
        } else if kind == KIND_FILE && meta.mode & 0o004 != 0 {
            if meta.size > 4 * 1024 * 1024 { continue; }
            out.push(SecondaryEntry { name, file: Some(SecondaryFile { generation, disk, first, sectors, ino: child, size: meta.size as usize }), children: alloc::vec::Vec::new() });
        }
    }
    Ok(out)
}
fn secondary_snapshot(base: &str, disk: usize, first: u64, sectors: u64, generation: u64) -> hkos_kernel::hkfs2::R<(alloc::vec::Vec<SecondaryEntry>, (u64,u64), SecondaryMount)> {
    use hkos_kernel::hkfs2::{self, Error};
    let mut fs = hkfs2::mount_clean_readonly(SecondaryDev(DiskSource { disk, start: first, sectors }))?;
    let root = fs.inode(hkfs2::ROOT)?;
    if root.mode != 0 && root.mode & 0o005 != 0o005 { return Err(Error::Invalid); }
    let mut seen = alloc::collections::BTreeSet::new();
    let mut count = 0;
    let tree = secondary_tree(&mut fs, hkfs2::ROOT, 0, &mut seen, &mut count, disk, first, sectors, generation)?;
    let (used,total) = fs.usage();
    Ok((tree,(used * 4096,total * 4096), SecondaryMount { base: base.into(), disk, first, sectors, generation, fs }))
}
// Caller holds REFRESH. Only existing authorized VFS nodes are exposed by list_as.
fn secondary_directory_entries(path: &str) -> Option<Result<alloc::vec::Vec<(alloc::string::String, bool, usize)>, crate::fs::FsError>> {
    use crate::fs::FsError;
    use hkos_kernel::hkfs2::{ROOT, KIND_DIR, KIND_FILE};
    let mut mounts = SECONDARY_ACTIVE.lock();
    let mount = mounts.iter_mut().find(|m| path == m.base.as_str() || path.strip_prefix(m.base.as_str()).is_some_and(|p| p.starts_with('/')))?;
    let relative = path.strip_prefix(mount.base.as_str())?.trim_start_matches('/');
    Some((|| {
        if crate::drivers::block::is_removed(mount.disk) { return Err(FsError::Io); }
        let fs = &mut mount.fs;
        fs.check_clean_readonly().map_err(|_| FsError::Io)?;
        let mut ino = ROOT;
        let root = fs.inode(ino).map_err(|_| FsError::Io)?;
        if root.kind != KIND_DIR || (root.mode != 0 && root.mode & 5 != 5) { return Err(FsError::Io); }
        if !relative.is_empty() {
            for name in relative.split('/') {
                if !safe_name(name) || name.starts_with('.') || name.contains('\\') { return Err(FsError::Invalid); }
                if fs.inode(ino).map_err(|_| FsError::Io)?.size > 256 * 1024 { return Err(FsError::Io); }
                let (_, child, kind) = fs.list(ino).map_err(|_| FsError::Io)?.into_iter().find(|(n,_,_)| n == name).ok_or(FsError::Io)?;
                let meta = fs.inode(child).map_err(|_| FsError::Io)?;
                if kind != KIND_DIR || meta.kind != KIND_DIR || meta.mode & 0o020005 != 0o020005 || meta.mode & (crate::fs::MODE_HARDLINK | crate::fs::MODE_SYMLINK) != 0 { return Err(FsError::Io); }
                ino = child;
            }
        }
        if fs.inode(ino).map_err(|_| FsError::Io)?.size > 256 * 1024 { return Err(FsError::Io); }
        let mut entries = alloc::vec::Vec::new();
        let mut names = alloc::collections::BTreeSet::new();
        for (name, child, kind) in fs.list(ino).map_err(|_| FsError::Io)? {
            if !safe_name(&name) || name.contains('\\') || !names.insert(name.clone()) { return Err(FsError::Io); }
            if names.len() > 4096 { return Err(FsError::Io); }
            if name.starts_with('.') { continue; }
            let meta = fs.inode(child).map_err(|_| FsError::Io)?;
            if meta.kind != kind { return Err(FsError::Io); }
            if meta.mode & 0o020000 == 0 || meta.mode & (crate::fs::MODE_HARDLINK | crate::fs::MODE_SYMLINK) != 0 { continue; }
            if kind == KIND_DIR && meta.mode & 5 == 5 { entries.push((name, true, 0)); }
            else if kind == KIND_FILE && meta.mode & 4 != 0 && meta.size <= 4 * 1024 * 1024 { entries.push((name, false, meta.size as usize)); }
        }
        Ok(entries)
    })())
}
pub(super) static REFRESH: crate::sync::SpinLock<()> = crate::sync::SpinLock::new(());
/// Caller holds REFRESH to prevent publication during destructive operations.
pub(super) fn has_mounted_disk(disk: usize) -> bool {
    VOLUMES.lock().iter().any(|v| v.disk == disk && v.path.is_some())
}

/// Explicit logical detach of a read-only HKFS2 mount. Keep the volume record
/// so periodic discovery cannot immediately remount it. No media writes.
pub fn unmount_secondary(expected: &hkos_kernel::drive_letters::Volume) -> Result<(), crate::fs::FsError> {
    use crate::fs::FsError;
    if !crate::process::SESSION_ADMIN.load(core::sync::atomic::Ordering::SeqCst) { return Err(FsError::ReadOnly); }
    let _guard = REFRESH.lock();
    let mut volumes = VOLUMES.lock();
    let v = volumes.iter_mut().find(|v| v.disk == expected.disk && v.part == expected.part && v.id == expected.id && v.path == expected.path).ok_or(FsError::NotFound)?;
    if v.disk == usize::MAX || v.writable || v.fs != "HKFS2" { return Err(FsError::Invalid); }
    let base = v.path.clone().ok_or(FsError::NotFound)?;
    crate::fs::remove_system_tree(&base)?;
    SECONDARY_ACTIVE.lock().retain(|m| m.base != base);
    USAGE.lock().retain(|x| x.0 != v.disk || x.1 != v.part);
    v.path = None;
    v.fs = "HKFS2 (detached)".into();
    Ok(())
}

fn iso_label(v: &hkos_kernel::iso9660::IsoVolume) -> &'static str {
    if v.rock_ridge { "ISO9660 (Rock Ridge)" }
    else if v.joliet { "ISO9660 (Joliet)" }
    else { "ISO9660" }
}
fn pick_iso_mount_path() -> alloc::string::String {
    let taken: alloc::vec::Vec<alloc::string::String> =
        VOLUMES.lock().iter().filter_map(|v| v.path.clone()).collect();
    for i in 1..=256u32 {
        let p = if i == 1 { alloc::string::String::from("/mnt/dvd") } else { alloc::format!("/mnt/dvd{}", i) };
        if !taken.iter().any(|t| t == &p) && crate::fs::lookup(&p).is_err() { return p; }
    }
    alloc::format!("/mnt/dvd{}", 257)
}
/// Publish a validated ISO 9660/Joliet/Rock Ridge tree as a read-only VFS mount.
/// Malformed media stays visibly unmounted; no partial tree or fake success is published.
fn mount_iso_volume(
    disk: usize,
    part: usize,
    fallback_id: alloc::string::String,
    src: &mut DiskSource,
    source_sectors: u64,
    base_override: Option<alloc::string::String>,
) {
    let volume = match hkos_kernel::iso9660::read_volume(src) {
        Ok(volume) => volume,
        Err(err) => {
            register(fallback_id, disk, part, "ISO9660 (invalid)", source_sectors, None);
            crate::kprintln!(
                "HKOS_ISO9660_INVALID disk={} partition={} error={:?} status=unmounted",
                disk, part, err
            );
            return;
        }
    };
    let label = iso_label(&volume);
    let cap = volume.capacity_bytes;
    let sectors = cap.div_ceil(512);
    let path = base_override.unwrap_or_else(pick_iso_mount_path);
    let base_offset = src.start.checked_mul(512).unwrap_or(0);
    match crate::fs::publish_iso_tree(&path, disk, base_offset, &volume) {
        Ok(()) => {
            set_usage(disk, part, volume.used_bytes, cap);
            register(volume.identity.clone(), disk, part, label, sectors, Some(path.clone()));
            crate::kprintln!(
                "HKOS_ISO9660_MOUNTED disk={} partition={} path={} label={} files={} dirs={} joliet={} rock_ridge={} joliet_present={} capacity={} used={}",
                disk, part, path, label, volume.file_count, volume.dir_count,
                volume.joliet, volume.rock_ridge, volume.joliet_present, cap, volume.used_bytes
            );
        }
        Err(err) => {
            register(fallback_id, disk, part, "ISO9660 (unmounted)", source_sectors, None);
            crate::kprintln!(
                "HKOS_ISO9660_UNMOUNTED disk={} partition={} path={} error={:?}",
                disk, part, path, err
            );
        }
    }
}

fn try_mount(id: alloc::string::String, disk: usize, part: usize, first: u64, last: u64) {
    if hkos_kernel::drive_letters::registered(&VOLUMES.lock(), disk, part) { return; }
    let disk_sectors = { let disks = DISKS.lock(); let Some(d) = disks.get(disk) else { return; }; let n = d.lock().sectors(); n };
    let Some(sectors) = hkos_kernel::disk_safety::partition_sectors(first, last, disk_sectors) else { return; };
    #[cfg(feature = "ext4-write-test")]
    native_ext4::exercise(disk, first, sectors);
    #[cfg(feature = "ntfs-write-test")]
    native_ntfs::exercise(disk, first, sectors);
    let mut src = DiskSource { disk, start: first, sectors };
    if hkos_kernel::iso9660::probe(&mut src) {
        let base = alloc::format!("/mnt/disk{}p{}", disk, part);
        mount_iso_volume(disk, part, id, &mut src, sectors, Some(base));
        return;
    }
    let mut boot=[0u8;512];
    if src.read_at(0,&mut boot)&&&boot[3..11]==b"NTFS    "{
        match hkos_kernel::ntfs_validate::inspect(&mut src,Default::default()){
            Ok(report)=>crate::kprintln!("HKOS_NTFS_PREFLIGHT disk={} status=checked records={} security={} log={:?} bytes={} writes=disabled",disk,report.records_checked,report.security_descriptors,report.log,report.bytes_read),
            Err(failure)=>crate::kprintln!("HKOS_NTFS_PREFLIGHT disk={} status=blocked stage={:?} reason={:?} writes=disabled",disk,failure.stage,failure.reason),
        }
    }
    let (kind, tree) = if let Some(t) = foreignfs::exfat(&mut src) { ("exFAT", Some(t)) }
        else if let Some(t) = foreignfs::ntfs(&mut src) { ("NTFS", Some(t)) }
        else if let Some(t) = foreignfs::fat(&mut src) { ("FAT", Some(t)) }
        else if let Some(t) = linuxfs::ext4(&mut src) { ("ext4", Some(t)) }
        else if let Some(t) = linuxfs::btrfs(&mut src) { ("Btrfs", Some(t)) }
        else if let Some(t) = linuxfs::xfs(&mut src) { ("XFS", Some(t)) }
        else { register(id, disk, part, "Unknown", sectors, None); crate::kprintln!("HKOS_DRIVE_UNREADABLE disk={} partition={}", disk, part); return; };
    let Some(tree) = tree else { return; };
    let base = alloc::format!("/mnt/disk{}p{}", disk, part);
    let kind = if kind == "FAT" {
        match foreignfs::fat_usage(&mut src) {
            Some((bits, usage)) => {
                if let Some((used,total)) = usage { set_usage(disk,part,used,total); }
                match bits { 12=>"FAT12",16=>"FAT16",_=>"FAT32" }
            }, None=>kind,
        }
    } else {
        if kind == "exFAT" { if let Some((used,total)) = foreignfs::exfat_usage(&mut src) { set_usage(disk,part,used,total); } }
        if kind == "NTFS" { if let Ok((used,total)) = hkos_kernel::ntfs_validate::allocation_usage(&mut src) { set_usage(disk,part,used,total); } }
        if kind == "XFS" { if let Some((used,total)) = linuxfs::xfs_usage(&mut src) { set_usage(disk,part,used,total); } }
        if kind == "Btrfs" { if let Some((used,total)) = linuxfs::btrfs_usage(&mut src) { set_usage(disk,part,used,total); } }
        if kind == "ext4" { if let Some((used,total)) = linuxfs::ext4_usage(&mut src) { set_usage(disk,part,used,total); } }
        kind
    };
    let quarantined = QUARANTINED_FAT.lock().iter().any(|(b, d, s, len)| b == &base && *d == disk && *s == first && *len == sectors);
    let writable_fat = FOREIGN_FAT32_WRITE_OPT_IN.load(core::sync::atomic::Ordering::Acquire)
        && !quarantined
        && matches!(kind, "FAT12" | "FAT16" | "FAT32")
        && hkos_kernel::fat32w::Vol::open_read(&mut src).and_then(|v| v.clean(&mut src)).unwrap_or(false);
    crate::fs::mkdir_p_system(&base, !writable_fat);
    let mut count = 0; import(&base, tree, &mut count, !writable_fat);
    if matches!(kind, "FAT12" | "FAT16" | "FAT32") && hkos_kernel::fat32w::Vol::open_read(&mut src).is_ok() { LIVE_FAT.lock().push((base.clone(),disk,first,sectors)); }
    if writable_fat { WRITABLE_FAT.lock().push((base.clone(),disk,first,sectors)); }
    register_mode(id, disk, part, kind, sectors, Some(base.clone()), writable_fat);
    crate::kprintln!("HKOS_FOREIGN_MOUNTED disk={} partition={} fs={} path={} entries={} mode={}", disk, part, kind, base, count, if writable_fat { "read-write" } else { "read-only" });
}
pub fn log_drives() { for d in drives() { crate::kprintln!("HKOS_DRIVE letter={} fs={} path={} id={}", d.letter.unwrap_or('-'), d.vol.fs, d.vol.path.as_deref().unwrap_or("none"), if d.vol.id.is_empty() { "none" } else { &d.vol.id }); } }

/// Read raw bytes from a disk at `byte_offset` into `dst`, returning the number of bytes read.
pub fn read_disk_at(disk: usize, byte_offset: u64, dst: &mut [u8]) -> usize {
    if dst.is_empty() { return 0; }
    let sectors = {
        let d = DISKS.lock();
        let Some(d) = d.get(disk) else { return 0; };
        let n = d.lock().sectors(); n
    };
    let max_bytes = sectors.saturating_mul(512);
    if byte_offset >= max_bytes { return 0; }
    let avail = (max_bytes - byte_offset).min(dst.len() as u64) as usize;
    let mut source = DiskSource { disk, start: 0, sectors };
    if source.read_at(byte_offset, &mut dst[..avail]) { avail } else { 0 }
}

/// Scan GPT and MBR partitions. This module has no disk write call at all.
pub fn init() { refresh(); }
/// Reconcile partitions with the current disk list; safe to run any number of times. Removed disks lose their
/// volumes (letters stay remembered for their next return); only partitions not yet registered are mounted.
pub fn refresh() {
    let _g = REFRESH.lock();
    crate::fs::mkdir_p_system("/mnt", true);
    let disks = DISKS.lock().len();
    let removed: alloc::vec::Vec<usize> = (0..disks).filter(|&d| crate::drivers::block::is_removed(d)).collect();
    LIVE_FAT.lock().retain(|x| !removed.contains(&x.1));
    WRITABLE_FAT.lock().retain(|x| !removed.contains(&x.1));
    QUARANTINED_FAT.lock().retain(|x| !removed.contains(&x.1));
    SECONDARY_ACTIVE.lock().retain(|x| !removed.contains(&x.disk));
    USAGE.lock().retain(|x| !removed.contains(&x.0));
    for v in hkos_kernel::drive_letters::drop_disks(&mut VOLUMES.lock(), &removed) {
        if let Some(p) = v.path { let _ = crate::fs::remove_system_tree(&p); }
        crate::kprintln!("HKOS_DRIVE_GONE disk={} partition={} fs={}", v.disk, v.part, v.fs);
    }
    for disk in 0..disks {
        if removed.contains(&disk) { continue; }
        let Some(head) = sector(disk, 0) else { continue; };
        let sectors = { let d = DISKS.lock(); let Some(d) = d.get(disk) else { continue; }; let n = d.lock().sectors(); n };
        let mut source = DiskSource { disk, start: 0, sectors };
        if sectors == 0 { continue; }
        if hkos_kernel::iso9660::probe(&mut source) {
            if !hkos_kernel::drive_letters::registered(&VOLUMES.lock(), disk, 0) {
                mount_iso_volume(disk, 0, alloc::string::String::new(), &mut source, sectors, None);
            }
            continue;
        }
        if foreignfs::whole_ntfs_volume(&head){try_mount(alloc::string::String::new(),disk,0,0,sectors-1);continue;}
        let parts = st::parse_gpt_bounded(&sector(disk, 1).unwrap_or([0; 512]), 1, sectors, &mut |lba, bytes| {
            let mut b = vec![0u8; bytes.div_ceil(512) * 512]; if lba.checked_mul(512).is_some_and(|offset| source.read_at(offset, &mut b)) { b.truncate(bytes); Some(b) } else { None }
        });
        if let Some(parts) = parts {
            // Refuse ambiguous partition maps before publishing any secondary mount.
            if parts.iter().enumerate().any(|(i, p)| {
                hkos_kernel::disk_safety::partition_sectors(p.first, p.last, sectors).is_none()
                    || parts.iter().skip(i + 1).any(|q| p.first <= q.last && q.first <= p.last)
            }) {
                crate::kprintln!("HKOS_DRIVE_PARTITION_MAP_REFUSED disk={}", disk);
                continue;
            }
            for (i, p) in parts.iter().enumerate() {
                if p.type_guid == st::HKOS_TYPE_GUID {
                    if crate::fs::persist::owns_partition(disk, p.first) { continue; }
                    if hkos_kernel::drive_letters::registered(&VOLUMES.lock(), disk, i + 1) { continue; }
                    let Some(len) = hkos_kernel::disk_safety::partition_sectors(p.first, p.last, sectors) else { continue; };
                    let id = hkos_kernel::drive_letters::gpt_id(&p.unique);
                    let base = alloc::format!("/mnt/disk{}p{}", disk, i + 1);
                    let mut probe = SecondaryDev(DiskSource { disk, start: p.first, sectors: len });
                    let mut header = [0u8; hkos_kernel::hkfs2::BS];
                    if hkos_kernel::hkfs2::BlockDev::read(&mut probe, 0, &mut header) && hkos_kernel::hkfs2::extended::recognized(&header) {
                        let inspection = hkos_kernel::hkfs2::extended::inspect_readonly(
                            &mut hkos_kernel::hkfs2::extended::ReadOnlyDevice::new(probe),
                            len / 8,
                            hkos_kernel::hkfs2::extended::INSPECTION_PAGE_BUDGET,
                        );
                        let label = match inspection {
                            Ok(report) => {
                                let header = report.recovery.header;
                                let free = report.free_blocks.saturating_mul(hkos_kernel::hkfs2::BS as u64);
                                let total = header.blocks.saturating_mul(hkos_kernel::hkfs2::BS as u64);
                                set_usage(disk, i + 1, total.saturating_sub(free), total);
                                crate::kprintln!(
                                    "HKOS_FOREIGN_HKFS2_EXTENDED_INSPECT disk={} generation={} slot={} degraded={} free_blocks={} read_only=true mounted=false",
                                    disk, header.generation, report.recovery.slot, report.recovery.degraded, report.free_blocks
                                );
                                let health = if report.recovery.degraded { "degraded" } else { "verified" };
                                alloc::format!("HKFS2 extended g{} ({}, read-only)", header.generation, health)
                            }
                            Err(hkos_kernel::hkfs2::extended::Error::Io | hkos_kernel::hkfs2::extended::Error::Diverged) => {
                                alloc::string::String::from("HKFS2 extended (I/O error)")
                            }
                            Err(hkos_kernel::hkfs2::extended::Error::Unsupported) => {
                                alloc::string::String::from("HKFS2 extended (unsupported)")
                            }
                            Err(_) => alloc::string::String::from("HKFS2 extended (invalid)"),
                        };
                        register(id, disk, i + 1, &label, len, None); continue;
                    }
                    let generation = SECONDARY_GENERATION.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
                    match secondary_snapshot(&base, disk, p.first, len, generation) {
                        Ok((tree, usage, mount)) => {
                            if crate::fs::publish_readonly_tree(&base, tree).is_ok() {
                                SECONDARY_ACTIVE.lock().push(mount);
                                set_usage(disk, i + 1, usage.0, usage.1);
                                register(id, disk, i + 1, "HKFS2", len, Some(base));
                            } else { register(id, disk, i + 1, "HKFS2 (unmounted)", len, None); }
                        }
                        _ => register(id, disk, i + 1, "HKFS2 (unmounted)", len, None),
                    }

                } else { try_mount(hkos_kernel::drive_letters::gpt_id(&p.unique), disk, i + 1, p.first, p.last); }
            }
        } else if let Some(parts) = st::parse_mbr(&head) {
            if parts.is_empty(){try_mount(alloc::string::String::new(),disk,0,0,sectors-1);continue;}
            let sig = u32::from_le_bytes([head[440], head[441], head[442], head[443]]);
            for (i, p) in parts.iter().enumerate() { if p.2 != 0 && p.0 != 0xee { if let Some(last) = p.1.checked_add(p.2 - 1) { try_mount(hkos_kernel::drive_letters::mbr_id(sig, p.1), disk, i + 1, p.1, last); } } }
        } else {
            let sectors = { let d = DISKS.lock(); let Some(d) = d.get(disk) else { continue; }; let n = d.lock().sectors(); n };
            try_mount(alloc::string::String::new(), disk, 0, 0, sectors - 1);
        }
    }
    remember_letters();
    log_drives();
}
