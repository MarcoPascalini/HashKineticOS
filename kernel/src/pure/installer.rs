// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! M1-A4 installer core: device identity, suggested GPT layout, advanced-edit
//! validation, explicit destructive confirmation, crash-ordered table writes
//! and old-or-new table resolution used for interruption recovery.
//!
//! Safety model: partition *contents* are written only inside planned new
//! partitions; the new GPT is published backup-first, primary-last, so every
//! interruption leaves a disk whose effective table (valid primary, else valid
//! backup) is either the complete old table or the complete new table.
//! Re-running the same plan is idempotent (deterministic writes) = recovery path.
use alloc::{format, string::String, vec, vec::Vec};
use crate::storage::{crc32, parse_gpt, parse_gpt_metadata, GptMetadata, Partition, HKOS_TYPE_GUID};

pub const SECTOR: u64 = 512;
pub const ALIGN: u64 = 2048; // 1 MiB
pub const FIRST_USABLE: u64 = 34;
pub const ESP_TYPE_GUID: [u8; 16] = [0x28, 0x73, 0x2A, 0xC1, 0x1F, 0xF8, 0xD2, 0x11, 0xBA, 0x4B, 0x00, 0xA0, 0xC9, 0x3E, 0xC9, 0x3B];
/// GPT "BIOS boot partition" (21686148-6449-6E6F-744E-656564454649), as used by GRUB; holds HKOS stage 2 + kernel for legacy BIOS.
pub const BIOS_TYPE_GUID: [u8; 16] = [0x48, 0x61, 0x68, 0x21, 0x49, 0x64, 0x6F, 0x6E, 0x74, 0x4E, 0x65, 0x65, 0x64, 0x45, 0x46, 0x49];
/// Microsoft Basic Data partition GUID (EBD0A0A2-B9E5-4433-87C0-68B6B72699C7).
pub const WINDOWS_BASIC_DATA_GUID: [u8; 16] = [0xA2, 0xA0, 0xD0, 0xEB, 0xE5, 0xB9, 0x33, 0x44, 0x87, 0xC0, 0x68, 0xB6, 0xB7, 0x26, 0x99, 0xC7];
/// Microsoft Reserved partition GUID (E3C9E316-0B5C-4DB8-817D-F92DF00215AE).
pub const WINDOWS_MSR_GUID: [u8; 16] = [0x16, 0xE3, 0xC9, 0xE3, 0x5C, 0x0B, 0xB8, 0x4D, 0x81, 0x7D, 0xF9, 0x2D, 0xF0, 0x02, 0x15, 0xAE];
/// Windows Recovery Environment partition GUID (DE94BBA4-06D1-4D40-A16A-BFD50179D6AC).
pub const WINDOWS_RECOVERY_GUID: [u8; 16] = [0xA4, 0xBB, 0x94, 0xDE, 0xD1, 0x06, 0x40, 0x4D, 0xA1, 0x6A, 0xBF, 0xD5, 0x01, 0x79, 0xD6, 0xAC];
/// Linux Filesystem Data partition GUID (0FC63DAF-8483-4772-8E79-3D69D8477DE4).
pub const LINUX_FS_GUID: [u8; 16] = [0xAF, 0x3D, 0xC6, 0x0F, 0x83, 0x84, 0x72, 0x47, 0x8E, 0x79, 0x3D, 0x69, 0xD8, 0x47, 0x7D, 0xE4];
/// Linux Root (x86-64) partition GUID (4F68BCE3-E8CD-4DB1-96E7-FBCAF984B709).
pub const LINUX_ROOT_X86_64_GUID: [u8; 16] = [0xE3, 0xBC, 0x68, 0x4F, 0xCD, 0xE8, 0xB1, 0x4D, 0x96, 0xE7, 0xFB, 0xCA, 0xF9, 0x84, 0xB7, 0x09];

/// Detected operating system family on an existing GPT partition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExistingOsKind {
    Windows,
    Linux,
    Hkos,
}

/// Summary of an existing OS partition detected on a target disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectedOsPartition {
    pub kind: ExistingOsKind,
    pub first: u64,
    pub last: u64,
    pub name: String,
}

/// Classify a GPT partition into an existing OS family by its type GUID.
pub fn classify_os_partition(p: &Partition) -> Option<ExistingOsKind> {
    if p.type_guid == HKOS_TYPE_GUID {
        Some(ExistingOsKind::Hkos)
    } else if p.type_guid == WINDOWS_BASIC_DATA_GUID
        || p.type_guid == WINDOWS_MSR_GUID
        || p.type_guid == WINDOWS_RECOVERY_GUID
    {
        Some(ExistingOsKind::Windows)
    } else if p.type_guid == LINUX_FS_GUID || p.type_guid == LINUX_ROOT_X86_64_GUID {
        Some(ExistingOsKind::Linux)
    } else {
        None
    }
}

/// Return all detected OS partitions on `ex`.
pub fn detect_existing_os_partitions(ex: &Existing) -> Vec<DetectedOsPartition> {
    match ex {
        Existing::Gpt(ps) => ps
            .iter()
            .filter_map(|p| {
                Some(DetectedOsPartition {
                    kind: classify_os_partition(p)?,
                    first: p.first,
                    last: p.last,
                    name: p.name.clone(),
                })
            })
            .collect(),
        Existing::Blank | Existing::Unrecognised | Existing::WipeConfirmed(_) => Vec::new(),
    }
}

/// Dual-boot OS preservation guard: refuses any plan that would destructively
/// overwrite a detected Windows, Linux, or HKOS partition unless
/// `allow_destructive_os_overwrite` is explicitly confirmed by the caller.
pub fn guard_dual_boot_preservation(
    ex: &Existing,
    plan: &Plan,
    allow_destructive_os_overwrite: bool,
) -> Result<Vec<DetectedOsPartition>, PlanError> {
    let detected = detect_existing_os_partitions(ex);
    if detected.is_empty() || allow_destructive_os_overwrite {
        return Ok(detected);
    }
    if plan.erase_whole_disk {
        return Err(PlanError::ConfirmationMismatch);
    }
    for os in &detected {
        let preserved = plan.parts.iter().any(|p| {
            p.role == Role::Keep && !p.format && p.first == os.first && p.last == os.last
        });
        let overlapped = plan.parts.iter().any(|p| {
            (p.role != Role::Keep || p.format) && p.first <= os.last && os.first <= p.last
        });
        if !preserved || overlapped {
            return Err(PlanError::ConfirmationMismatch);
        }
    }
    Ok(detected)
}
pub const BIOS_BOOT_SECTORS: u64 = 32 * 1024 * 1024 / SECTOR;
pub const MIN_ESP: u64 = 100 * 1024 * 1024 / SECTOR;
pub const DEFAULT_ESP: u64 = 512 * 1024 * 1024 / SECTOR;
pub const MIN_ROOT: u64 = 64 * 1024 * 1024 / SECTOR;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskIdentity { pub model: String, pub serial: String, pub sectors: u64 }
impl DiskIdentity {
    pub fn last_usable(&self) -> u64 { self.sectors.saturating_sub(34) }
    pub fn gib_tenths(&self) -> u64 { self.sectors * SECTOR * 10 / (1 << 30) }
    pub fn describe(&self) -> String { format!("{} (serial {}) {}.{} GiB, {} sectors", self.model, self.serial, self.gib_tenths() / 10, self.gib_tenths() % 10, self.sectors) }
}

/// Returns true when a disk serial is missing or a placeholder like "(no serial reported)".
pub fn is_ambiguous_serial(serial: &str) -> bool {
    let s = serial.trim();
    s.is_empty() || s.starts_with('(')
}

/// FNV-1a digest over a GPT partition list (including unique GUIDs, type GUIDs, extents, and names).
pub fn gpt_layout_digest(ps: &[Partition]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for &b in bytes {
            h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
    };
    feed(&(ps.len() as u64).to_le_bytes());
    for p in ps {
        feed(&p.type_guid);
        feed(&p.unique);
        feed(&p.first.to_le_bytes());
        feed(&p.last.to_le_bytes());
        feed(&(p.name.len() as u64).to_le_bytes());
        feed(p.name.as_bytes());
    }
    h
}

/// Digest of the device's on-disk header sectors (LBA 0 MBR, LBA 1 primary GPT header, LBA sectors-1 backup header).
/// Returns `None` on I/O error.
pub fn disk_header_digest(dev: &mut dyn SectorDev, sectors: u64) -> Option<u64> {
    if sectors < 2 {
        return None;
    }
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut buf = [0u8; 512];
    for lba in [0u64, 1u64, sectors - 1] {
        if !dev.read(lba, &mut buf) {
            return None;
        }
        for &b in &buf {
            h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
    }
    Some(h)
}

fn disk_has_nonzero_header(dev: &mut dyn SectorDev, sectors: u64) -> Option<bool> {
    if sectors < 2 {
        return None;
    }
    let mut buf = [0u8; 512];
    for lba in [0u64, 1u64, sectors - 1] {
        if !dev.read(lba, &mut buf) {
            return None;
        }
        if buf.iter().any(|&b| b != 0) {
            return Some(true);
        }
    }
    Some(false)
}

/// Reviewed layout kind captured at confirmation time for `WipeBinding`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReviewedLayout {
    Blank,
    Unrecognised,
    Gpt(u64),
}

/// Cryptographic/digest binding for destructive whole-disk wipe confirmation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WipeBinding {
    pub device: DiskIdentity,
    pub layout: ReviewedLayout,
    pub header_digest: Option<u64>,
    pub strong_gpt_identity: bool,
}

impl WipeBinding {
    /// True when the binding uniquely identifies the target disk even without a hardware serial.
    pub fn is_strongly_bound(&self) -> bool {
        self.header_digest.is_some()
            || (matches!(self.layout, ReviewedLayout::Gpt(_)) && self.strong_gpt_identity)
    }
}

/// Construct a `WipeBinding` from a reviewed `DiskIdentity` and `Existing` layout.
pub fn wipe_binding(d: &DiskIdentity, ex: &Existing, header_digest: Option<u64>) -> WipeBinding {
    match ex {
        Existing::Blank => WipeBinding {
            device: d.clone(),
            layout: ReviewedLayout::Blank,
            header_digest,
            strong_gpt_identity: false,
        },
        Existing::Unrecognised => WipeBinding {
            device: d.clone(),
            layout: ReviewedLayout::Unrecognised,
            header_digest,
            strong_gpt_identity: false,
        },
        Existing::Gpt(ps) => WipeBinding {
            device: d.clone(),
            layout: ReviewedLayout::Gpt(gpt_layout_digest(ps)),
            header_digest,
            strong_gpt_identity: ps.iter().any(|p| p.unique.iter().any(|&b| b != 0)),
        },
        Existing::WipeConfirmed(b) => b.clone(),
    }
}

/// Construct `Existing::WipeConfirmed` bound to the reviewed device identity and layout.
pub fn wipe_confirmed(d: &DiskIdentity, ex: &Existing) -> Existing {
    Existing::WipeConfirmed(wipe_binding(d, ex, None))
}

/// Construct `Existing::WipeConfirmed` bound to both layout and on-disk header digest from `dev`.
pub fn wipe_confirmed_with_dev(d: &DiskIdentity, ex: &Existing, dev: &mut dyn SectorDev) -> Option<Existing> {
    let hd = if disk_has_nonzero_header(dev, d.sectors)? {
        disk_header_digest(dev, d.sectors)
    } else {
        None
    };
    Some(Existing::WipeConfirmed(wipe_binding(d, ex, hd)))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Existing { Blank, Gpt(Vec<Partition>), Unrecognised, WipeConfirmed(WipeBinding) }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role { Esp, Root, Keep, BiosBoot }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned { pub role: Role, pub first: u64, pub last: u64, pub name: String, pub type_guid: [u8; 16], pub format: bool, pub keep_id: Option<([u8; 16], u64)> }
impl Planned { pub fn sectors(&self) -> u64 { self.last - self.first + 1 } }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub parts: Vec<Planned>,
    pub erase_whole_disk: bool,
    pub disk_guid: Option<[u8; 16]>,
    pub wipe_binding: Option<WipeBinding>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanError { DiskTooSmall, NoFreeSpace, Unrecognised, Misaligned(usize), OutOfRange(usize), Overlap(usize, usize), EspTooSmall, RootTooSmall, NeedOneRoot, NeedOneEsp, KeptChanged, ConfirmationMismatch }

fn align_up(v: u64) -> u64 { v.div_ceil(ALIGN) * ALIGN }

/// Largest free gap (aligned start) on a GPT disk.
fn largest_gap(d: &DiskIdentity, ps: &[Partition]) -> Option<(u64, u64)> {
    let mut used: Vec<(u64, u64)> = ps.iter().map(|p| (p.first, p.last)).collect(); used.sort();
    let mut best: Option<(u64, u64)> = None; let mut cur = FIRST_USABLE;
    let consider = |s: u64, e: u64, best: &mut Option<(u64, u64)>| { let s = align_up(s); if s <= e && best.map_or(true, |b| e - s > b.1 - b.0) { *best = Some((s, e)); } };
    for (f, l) in used { if f > cur { consider(cur, f - 1, &mut best); } cur = cur.max(l + 1); }
    consider(cur, d.last_usable(), &mut best); best
}

/// Beginner default: blank disk -> 512 MiB ESP + rest HKOS; existing GPT ->
/// keep every partition, reuse an existing ESP, install into the largest gap.
pub fn suggest(d: &DiskIdentity, ex: &Existing) -> Result<Plan, PlanError> { suggest_with(d, ex, DEFAULT_ESP) }
/// As `suggest`, with a caller-chosen ESP size (sectors); root starts at the next 1 MiB boundary.
pub fn suggest_with(d: &DiskIdentity, ex: &Existing, esp: u64) -> Result<Plan, PlanError> { suggest_full(d, ex, esp, None) }
/// As `suggest_with`; `bios` = size of a legacy-BIOS boot partition added after a NEW ESP (never beside a shared one).
pub fn suggest_full(d: &DiskIdentity, ex: &Existing, esp: u64, bios: Option<u64>) -> Result<Plan, PlanError> {
    let mut parts = Vec::new();
    // The destination may be larger than the live FAT image.
    let esp = esp.max(MIN_ESP);
    let (start, end) = match ex {
        Existing::Unrecognised => return Err(PlanError::Unrecognised),
        Existing::Blank => (ALIGN, d.last_usable()),
        Existing::WipeConfirmed(b) => {
            if b.device != *d || (is_ambiguous_serial(&d.serial) && !b.is_strongly_bound()) {
                return Err(PlanError::ConfirmationMismatch);
            }
            (ALIGN, d.last_usable())
        }
        Existing::Gpt(ps) => {
            for p in ps { parts.push(Planned { role: Role::Keep, first: p.first, last: p.last, name: p.name.clone(), type_guid: p.type_guid, format: false, keep_id: None }); }
            largest_gap(d, ps).ok_or(PlanError::NoFreeSpace)?
        }
    };
    let have_esp = parts.iter().any(|p| p.type_guid == ESP_TYPE_GUID);
    let mut s = start;
    if !have_esp {
        if end < s + esp + MIN_ROOT { return Err(if matches!(ex, Existing::Blank | Existing::WipeConfirmed(_)) { PlanError::DiskTooSmall } else { PlanError::NoFreeSpace }); }
        parts.push(Planned { role: Role::Esp, first: s, last: s + esp - 1, name: "EFI System Partition".into(), type_guid: ESP_TYPE_GUID, format: true, keep_id: None });
        s = align_up(s + esp);
        if let Some(b) = bios { if end >= s + b + MIN_ROOT { parts.push(Planned { role: Role::BiosBoot, first: s, last: s + b - 1, name: "BIOS boot partition".into(), type_guid: BIOS_TYPE_GUID, format: true, keep_id: None }); s = align_up(s + b); } }
    }
    if end < s || end - s + 1 < MIN_ROOT { return Err(PlanError::NoFreeSpace); }
    parts.push(Planned { role: Role::Root, first: s, last: end, name: "HKOSDATA".into(), type_guid: HKOS_TYPE_GUID, format: true, keep_id: None });
    Ok(Plan {
        parts,
        erase_whole_disk: matches!(ex, Existing::Blank | Existing::WipeConfirmed(_)),
        disk_guid: None,
        wipe_binding: match ex { Existing::WipeConfirmed(b) => Some(b.clone()), _ => None },
    })
}

/// Advanced edit: resize a new partition (by index) to `sectors`, shifting later new ones.
pub fn resize(plan: &mut Plan, idx: usize, sectors: u64) { if let Some(p) = plan.parts.get_mut(idx) { if p.role != Role::Keep { p.last = p.first + sectors.max(1) - 1; } } }

pub fn validate(d: &DiskIdentity, ex: &Existing, plan: &Plan) -> Result<(), PlanError> {
    if d.sectors < 4096 { return Err(PlanError::DiskTooSmall); }
    let binding = match ex {
        Existing::WipeConfirmed(b) => Some(b),
        _ if plan.erase_whole_disk => plan.wipe_binding.as_ref(),
        _ => None,
    };
    if let Some(b) = binding {
        if b.device != *d { return Err(PlanError::ConfirmationMismatch); }
        if is_ambiguous_serial(&d.serial) && !b.is_strongly_bound() {
            return Err(PlanError::ConfirmationMismatch);
        }
    }
    if matches!(ex, Existing::Unrecognised) && binding.is_none() { return Err(PlanError::Unrecognised); }
    let kept: Vec<&Planned> = plan.parts.iter().filter(|p| p.role == Role::Keep).collect();
    if let Existing::Gpt(ps) = ex {
        if !plan.erase_whole_disk {
            if kept.len() != ps.len() || ps.iter().any(|o| !kept.iter().any(|k| k.first == o.first && k.last == o.last && k.type_guid == o.type_guid && !k.format)) { return Err(PlanError::KeptChanged); }
        } else if binding.is_none() {
            return Err(PlanError::ConfirmationMismatch);
        }
    }
    if plan.parts.iter().filter(|p| p.role == Role::Root).count() != 1 { return Err(PlanError::NeedOneRoot); }
    if plan.parts.iter().filter(|p| p.type_guid == ESP_TYPE_GUID).count() != 1 { return Err(PlanError::NeedOneEsp); }
    for (i, p) in plan.parts.iter().enumerate() {
        if p.first > p.last || p.first < FIRST_USABLE || p.last > d.last_usable() { return Err(PlanError::OutOfRange(i)); }
        if p.role != Role::Keep && p.first % ALIGN != 0 { return Err(PlanError::Misaligned(i)); }
        if p.role == Role::Esp && p.sectors() < MIN_ESP { return Err(PlanError::EspTooSmall); }
        if p.role == Role::Root && p.sectors() < MIN_ROOT { return Err(PlanError::RootTooSmall); }
        for (j, q) in plan.parts.iter().enumerate().skip(i + 1) { if p.first <= q.last && q.first <= p.last { return Err(PlanError::Overlap(i, j)); } }
    }
    if plan.parts.len() > 128 { return Err(PlanError::OutOfRange(128)); }
    Ok(())
}

/// Human-readable list of everything that will be destroyed or created.
pub fn summary(d: &DiskIdentity, ex: &Existing, plan: &Plan) -> Vec<String> {
    let mut v = vec![format!("Target: {}", d.describe())];
    if plan.erase_whole_disk { v.push(match ex { Existing::Blank => "Disk is blank: a new partition table will be created".into(), _ => "ALL DATA ON THIS DISK WILL BE ERASED".into() }); }
    for p in &plan.parts { v.push(format!("{} {:<20} {:>8} MiB at sector {}", match p.role { Role::Keep => "keep  ", _ => "CREATE" }, p.name, p.sectors() * SECTOR >> 20, p.first)); }
    if !plan.parts.iter().any(|p| p.role == Role::Esp) { v.push(format!("Shared EFI partition: HKOS only adds \\EFI\\{}; existing boot files are not changed", SHARED_DIR)); }
    if plan.parts.iter().any(|p| p.role == Role::BiosBoot) { v.push("Also bootable on legacy BIOS PCs (BIOS boot partition)".into()); }
    v
}

/// Exact phrase the user must type. It binds the action to this device.
/// Uses the hardware serial; a device that reports none ("(no serial reported)") is named by its model instead.
pub fn confirmation_phrase(d: &DiskIdentity) -> String { if d.serial.trim().is_empty() || d.serial.starts_with('(') { format!("INSTALL ON {} {}", d.model, d.sectors) } else { format!("INSTALL ON {} {}", d.serial, d.sectors) } }
pub fn confirm(d: &DiskIdentity, typed: &str) -> Result<(), PlanError> { if typed.trim() == confirmation_phrase(d) { Ok(()) } else { Err(PlanError::ConfirmationMismatch) } }

fn guid(seed: u32, salt: u8) -> [u8; 16] { let mut g = [0u8; 16]; for i in 0..4 { let mut b = seed.to_le_bytes().to_vec(); b.push(salt); b.push(i as u8); g[i * 4..i * 4 + 4].copy_from_slice(&crc32(&b).to_le_bytes()); } g[7] = (g[7] & 0x0F) | 0x40; g[8] = (g[8] & 0x3F) | 0x80; g }

/// (lba, bytes) GPT writes in publication order: backup entries, backup
/// header, primary entries, protective MBR, primary header (last).
pub fn gpt_writes(d: &DiskIdentity, plan: &Plan, seed: u32) -> Vec<(u64, Vec<u8>)> { gpt_writes_with(d, plan, seed, &[0u8; 446]) }
/// As `gpt_writes`, with MBR boot code + disk signature bytes 0..446 (kept from the disk, or HKOS stage 1).
pub fn gpt_writes_with(d: &DiskIdentity, plan: &Plan, seed: u32, code: &[u8; 446]) -> Vec<(u64, Vec<u8>)> {
    let total = d.sectors;
    let mut entries = vec![0u8; 128 * 128];
    for (i, p) in plan.parts.iter().enumerate() {
        let e = &mut entries[i * 128..(i + 1) * 128];
        e[..16].copy_from_slice(&p.type_guid); let (uid, attrs) = p.keep_id.unwrap_or((guid(seed, 10 + i as u8), 0)); e[16..32].copy_from_slice(&uid); e[48..56].copy_from_slice(&attrs.to_le_bytes());
        e[32..40].copy_from_slice(&p.first.to_le_bytes()); e[40..48].copy_from_slice(&p.last.to_le_bytes());
        for (k, c) in p.name.encode_utf16().take(36).enumerate() { e[56 + k * 2..58 + k * 2].copy_from_slice(&c.to_le_bytes()); }
    }
    let ecrc = crc32(&entries);
    let dg = if !plan.erase_whole_disk {
        plan.disk_guid.unwrap_or_else(|| guid(seed, 1))
    } else {
        guid(seed, 1)
    };
    let header = |my: u64, alt: u64, ent: u64| { let mut h = vec![0u8; 512];
        h[..8].copy_from_slice(b"EFI PART"); h[8..12].copy_from_slice(&0x0001_0000u32.to_le_bytes()); h[12..16].copy_from_slice(&92u32.to_le_bytes());
        h[24..32].copy_from_slice(&my.to_le_bytes()); h[32..40].copy_from_slice(&alt.to_le_bytes());
        h[40..48].copy_from_slice(&FIRST_USABLE.to_le_bytes()); h[48..56].copy_from_slice(&(total - 34).to_le_bytes());
        h[56..72].copy_from_slice(&dg); h[72..80].copy_from_slice(&ent.to_le_bytes());
        h[80..84].copy_from_slice(&128u32.to_le_bytes()); h[84..88].copy_from_slice(&128u32.to_le_bytes()); h[88..92].copy_from_slice(&ecrc.to_le_bytes());
        let c = crc32(&h[..92]); h[16..20].copy_from_slice(&c.to_le_bytes()); h };
    let mut mbr = vec![0u8; 512]; mbr[..446].copy_from_slice(code);
    mbr[446 + 2] = 2; mbr[446 + 4] = 0xEE; mbr[446 + 5..446 + 8].fill(0xFF);
    mbr[446 + 8..446 + 12].copy_from_slice(&1u32.to_le_bytes());
    mbr[446 + 12..446 + 16].copy_from_slice(&((total - 1).min(u32::MAX as u64) as u32).to_le_bytes());
    mbr[510] = 0x55; mbr[511] = 0xAA;
    vec![(total - 33, entries.clone()), (total - 1, header(total - 1, 1, total - 33)), (2, entries), (0, mbr), (1, header(1, total - 1, 2))]
}

/// Unique GUID + attribute flags of each entry in the effective table, keyed by
/// first LBA, so kept partitions keep their identity (PARTUUID, BitLocker, fstab).
pub fn entry_ids(read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>, sectors: u64) -> Vec<(u64, [u8; 16], u64)> {
    for lba in [1, sectors.saturating_sub(1)] {
        let Some(h) = read(lba, 512) else { continue };
        if parse_gpt(&h, read).is_none() { continue; }
        let at = u64::from_le_bytes(h[72..80].try_into().unwrap()); let n = u32::from_le_bytes(h[80..84].try_into().unwrap()) as usize; let es = u32::from_le_bytes(h[84..88].try_into().unwrap()) as usize;
        let Some(b) = read(at, n * es) else { continue };
        return b.chunks_exact(es).filter(|e| e[..16].iter().any(|&x| x != 0)).map(|e| { let mut g = [0u8; 16]; g.copy_from_slice(&e[16..32]); (u64::from_le_bytes(e[32..40].try_into().unwrap()), g, u64::from_le_bytes(e[48..56].try_into().unwrap())) }).collect();
    }
    Vec::new()
}
pub fn keep_identities(plan: &mut Plan, ids: &[(u64, [u8; 16], u64)]) { for p in plan.parts.iter_mut().filter(|p| p.role == Role::Keep) { p.keep_id = ids.iter().find(|i| i.0 == p.first).map(|i| (i.1, i.2)); } }
/// Preserve the original GPT disk GUID on a non-destructive install beside existing partitions.
pub fn keep_disk_guid(plan: &mut Plan, disk_guid: [u8; 16]) {
    if !plan.erase_whole_disk {
        plan.disk_guid = Some(disk_guid);
    }
}

/// Effective table the way firmware and repair tools resolve it: valid primary, else valid backup.
pub fn effective_table(read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>, sectors: u64) -> Option<Vec<Partition>> {
    for lba in [1, sectors.checked_sub(1)?] {
        if let Some(h) = read(lba, 512) { if let Some(t) = parse_gpt(&h, read) { return Some(t); } }
    }
    None
}

/// Effective table full metadata (disk GUID, CRCs, attributes, unique GUIDs, extents, names, types).
pub fn effective_table_metadata(read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>, sectors: u64) -> Option<GptMetadata> {
    for lba in [1, sectors.checked_sub(1)?] {
        if let Some(h) = read(lba, 512) {
            if let Some(m) = parse_gpt_metadata(&h, read) {
                return Some(m);
            }
        }
    }
    None
}


// ---- In-OS execution (M1-A4): write the confirmed plan to a real device ----

/// Whole-device sector access used by `execute` (512-byte sectors).
pub trait SectorDev {
    fn sectors(&self) -> u64;
    fn read(&mut self, lba: u64, buf: &mut [u8]) -> bool;
    fn write(&mut self, lba: u64, buf: &[u8]) -> bool;
    fn flush(&mut self) -> bool;
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallError { DeviceChanged, Plan(PlanError), EspSource, EspSize, Io(&'static str), Format, Verify(&'static str), SharedEsp(crate::fat32w::FatError), BiosPayload, BootCodeInUse }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage { Checking, Esp(u8), Root, Table(u8), Verifying, Done }
impl Stage { pub fn percent(&self) -> u8 { match *self { Stage::Checking => 1, Stage::Esp(p) => 2 + (p as u16 * 68 / 100) as u8, Stage::Root => 74, Stage::Table(i) => 78 + i * 3, Stage::Verifying => 95, Stage::Done => 100 } }
    pub fn label(&self) -> String { match self { Stage::Checking => "Re-checking the disk".into(), Stage::Esp(p) => format!("Copying boot files {}%", p), Stage::Root => "Formatting the HKOS partition".into(), Stage::Table(i) => format!("Publishing partition table {}/5", i), Stage::Verifying => "Verifying the installation".into(), Stage::Done => "Installed".into() } } }

struct Window<'a> { dev: &'a mut dyn SectorDev, first: u64, blocks: u64 }
impl crate::hkfs2::BlockDev for Window<'_> {
    fn blocks(&self) -> u64 { self.blocks }
    fn read(&mut self, b: u64, buf: &mut crate::hkfs2::Block) -> bool { b < self.blocks && self.dev.read(self.first + b * 8, buf) }
    fn write(&mut self, b: u64, buf: &crate::hkfs2::Block) -> bool { b < self.blocks && self.dev.write(self.first + b * 8, buf) }
    fn flush(&mut self) -> bool { self.dev.flush() }
}
fn rd(dev: &mut dyn SectorDev) -> impl FnMut(u64, usize) -> Option<Vec<u8>> + '_ { move |lba, n| { let mut v = vec![0u8; n.div_ceil(512) * 512]; if dev.read(lba, &mut v) { v.truncate(n); Some(v) } else { None } } }
/// Table the plan publishes, as `effective_table` will report it.
pub fn planned_table(plan: &Plan) -> Vec<Partition> { plan.parts.iter().map(|p| Partition { type_guid: p.type_guid, first: p.first, last: p.last, name: p.name.chars().take(36).collect(), unique: [0; 16] }).collect() }
const CHUNK: u64 = 512; // 256 KiB

/// What the live system supplies to an install.
pub struct Payload<'a> {
    /// Reads the live ESP image a NEW ESP is cloned from (offset in sectors).
    pub esp_src: &'a mut dyn FnMut(u64, &mut [u8]) -> bool,
    /// Files added as \EFI\HKOS\<name> when an existing ESP is shared (BOOTX64.EFI, KERNEL.ELF, INITRD.TAR).
    pub efi_files: &'a [(&'a str, &'a [u8])],
    /// Flat legacy-BIOS loader (stage 1 + stage 2) plus kernel/initramfs for a BIOS boot partition.
    pub bios: Option<(&'a [u8], &'a [u8], &'a [u8])>,
}
/// Directory HKOS owns inside a shared ESP; the firmware boot entry points at its BOOTX64.EFI.
pub const SHARED_DIR: &str = "HKOS";

struct EspPart<'a> { dev: &'a mut dyn SectorDev, first: u64, n: u64 }
impl crate::fat32w::Part for EspPart<'_> {
    fn sectors(&self) -> u64 { self.n }
    fn read(&mut self, l: u64, b: &mut [u8]) -> bool { l + (b.len() as u64).div_ceil(512) <= self.n && self.dev.read(self.first + l, b) }
    fn write(&mut self, l: u64, b: &[u8]) -> bool { l + (b.len() as u64).div_ceil(512) <= self.n && self.dev.write(self.first + l, b) }
    fn flush(&mut self) -> bool { self.dev.flush() }
}
fn shared_files_present(p: &mut dyn crate::fat32w::Part, files: &[(&str, &[u8])]) -> Result<bool, InstallError> {
    let v = crate::fat32w::Vol::open(p).map_err(InstallError::SharedEsp)?;
    if v.lookup(p, &format!("EFI/{}", SHARED_DIR)).is_err() { return Ok(false); }
    for (n, want) in files { if v.read_file(p, &format!("EFI/{}/{}", SHARED_DIR, n), 64 << 20).ok().as_deref() != Some(*want) { return Err(InstallError::SharedEsp(crate::fat32w::FatError::Exists)); } }
    Ok(true)
}

/// True only when every sector of the device reads back as zero (reads in 1 MiB chunks; a read error is not blank).
pub fn whole_disk_zero(dev: &mut dyn SectorDev, sectors: u64) -> bool {
    const CH: u64 = 2048; let mut buf = vec![0u8; (CH * 512) as usize]; let mut lba = 0;
    while lba < sectors { let n = CH.min(sectors - lba); let b = &mut buf[..(n * 512) as usize]; if !dev.read(lba, b) || b.iter().any(|&x| x != 0) { return false; } lba += n; }
    true
}

/// Last primary-GPT entry sector: unused by our small tables and rewritten (zeroed) when the table is published.
pub const INTENT_LBA: u64 = 33;
const INTENT_MAGIC: &[u8; 16] = b"HKOS-INSTALL-IN2";
const ROOT_OWN_MAGIC: &[u8; 16] = b"HKOS-ROOT-OWN001";
const INTENT_PHASE_PRE_FORMAT: u8 = 1;
const INTENT_PHASE_ROOT_FORMATTED: u8 = 2;

fn plan_tx_hash(d: &DiskIdentity, plan: &Plan) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in d.model.as_bytes().iter().chain(d.serial.as_bytes()).chain(&d.sectors.to_le_bytes()) {
        h = (h ^ *b as u64).wrapping_mul(0x100_0000_01b3);
    }
    for p in &plan.parts {
        for b in p.first.to_le_bytes().iter().chain(p.last.to_le_bytes().iter()).chain(p.type_guid.iter()) {
            h = (h ^ *b as u64).wrapping_mul(0x100_0000_01b3);
        }
    }
    h
}
fn intent_marker(d: &DiskIdentity, plan: &Plan, phase: u8) -> Vec<u8> {
    let h = plan_tx_hash(d, plan);
    let mut m = vec![0u8; 512];
    m[..16].copy_from_slice(INTENT_MAGIC);
    m[16..24].copy_from_slice(&h.to_le_bytes());
    m[24] = phase;
    m
}
fn intent_phase(dev: &mut dyn SectorDev, d: &DiskIdentity, plan: &Plan) -> Option<u8> {
    let mut m = vec![0u8; 512];
    if !dev.read(INTENT_LBA, &mut m) { return None; }
    for phase in [INTENT_PHASE_PRE_FORMAT, INTENT_PHASE_ROOT_FORMATTED] {
        if m == intent_marker(d, plan, phase) { return Some(phase); }
    }
    None
}
fn root_pre_format_marker(d: &DiskIdentity, plan: &Plan) -> Vec<u8> {
    let h = plan_tx_hash(d, plan);
    let mut m = vec![0u8; 512];
    m[..16].copy_from_slice(ROOT_OWN_MAGIC);
    m[16..24].copy_from_slice(&h.to_le_bytes());
    m
}
fn has_root_pre_format_marker(dev: &mut dyn SectorDev, last_lba: u64, d: &DiskIdentity, plan: &Plan) -> bool {
    let mut m = vec![0u8; 512];
    dev.read(last_lba, &mut m) && m == root_pre_format_marker(d, plan)
}
fn region_all_zero(dev: &mut dyn SectorDev, first: u64, sectors: u64) -> bool {
    let mut buf = vec![0u8; (CHUNK * SECTOR) as usize];
    let mut off = 0;
    while off < sectors {
        let n = CHUNK.min(sectors - off);
        let b = &mut buf[..(n * SECTOR) as usize];
        if !dev.read(first + off, b) || b.iter().any(|&x| x != 0) { return false; }
        off += n;
    }
    true
}
/// An interrupted install of this same plan: our intent marker is present and every sector outside the
/// GPT areas and the plan's new partitions is still zero. Data appearing anywhere else still refuses.
fn resumable_blank(dev: &mut dyn SectorDev, d: &DiskIdentity, plan: &Plan) -> bool {
    if intent_phase(dev, d, plan).is_none() { return false; }
    let sectors = d.sectors;
    let ours = |l: u64| l < 34 || l + 33 >= sectors || plan.parts.iter().any(|p| p.role != Role::Keep && l >= p.first && l <= p.last);
    let mut b = vec![0u8; 512]; let mut l = 0;
    while l < sectors {
        if ours(l) { let next = plan.parts.iter().filter(|p| p.role != Role::Keep && l >= p.first && l <= p.last).map(|p| p.last + 1).max().unwrap_or(l + 1); l = next.max(l + 1); continue; }
        if !dev.read(l, &mut b) || b.iter().any(|&x| x != 0) { return false; } l += 1;
    }
    true
}

fn verify_wipe_binding(
    b: &WipeBinding,
    d: &DiskIdentity,
    dev: &mut dyn SectorDev,
    plan: &Plan,
    resuming: bool,
) -> Result<(), InstallError> {
    if b.device != *d || dev.sectors() != d.sectors {
        return Err(InstallError::DeviceChanged);
    }
    if is_ambiguous_serial(&d.serial) && !b.is_strongly_bound() {
        return Err(InstallError::Plan(PlanError::ConfirmationMismatch));
    }
    if resuming {
        return Ok(());
    }
    if let Some(want_hd) = b.header_digest {
        if disk_header_digest(dev, d.sectors) != Some(want_hd) {
            return Err(InstallError::DeviceChanged);
        }
    }
    let cur = effective_table(&mut rd(dev), d.sectors);
    let ok = match b.layout {
        ReviewedLayout::Blank => {
            cur.is_none() && (whole_disk_zero(dev, d.sectors) || resumable_blank(dev, d, plan))
        }
        ReviewedLayout::Unrecognised => cur.is_none(),
        ReviewedLayout::Gpt(want_digest) => cur.as_ref().is_some_and(|t| {
            gpt_layout_digest(t) == want_digest
                && (!b.strong_gpt_identity || t.iter().any(|p| p.unique.iter().any(|&x| x != 0)))
        }),
    };
    if ok {
        Ok(())
    } else {
        Err(InstallError::DeviceChanged)
    }
}

/// Execute a confirmed plan. `ex` is what the user reviewed; the device must
/// still show it (or this plan's own table, when resuming an interrupted
/// install). Contents go only into new partitions, then the GPT is published
/// backup-first/primary-last; a shared ESP only gains \EFI\HKOS afterwards;
/// then everything is read back and fsck'd.
pub fn execute(dev: &mut dyn SectorDev, d: &DiskIdentity, ex: &Existing, plan: &Plan, pay: Payload, progress: &mut dyn FnMut(Stage)) -> Result<(), InstallError> {
    progress(Stage::Checking);
    if dev.sectors() != d.sectors { return Err(InstallError::DeviceChanged); }
    validate(d, ex, plan).map_err(InstallError::Plan)?;
    let wipe_binding = match ex {
        Existing::WipeConfirmed(b) => Some(b),
        _ if plan.erase_whole_disk => plan.wipe_binding.as_ref(),
        _ => None,
    };
    if wipe_binding.is_none() && matches!(ex, Existing::Gpt(_)) {
        guard_dual_boot_preservation(ex, plan, false).map_err(InstallError::Plan)?;
    }
    let new_table = planned_table(plan);
    let initial_gpt_meta = effective_table_metadata(&mut rd(dev), d.sectors);
    let cur = effective_table(&mut rd(dev), d.sectors);
    let resuming = cur.as_ref() == Some(&new_table);
    if let Some(b) = wipe_binding {
        verify_wipe_binding(b, d, dev, plan, resuming)?;
    } else {
        let unchanged = match ex {
            // The review's blank verdict came from a complete scan; repeat that complete scan now, not just the GPT area.
            Existing::Blank => cur.is_none() && (whole_disk_zero(dev, d.sectors) || resumable_blank(dev, d, plan)),
            Existing::Gpt(t) => cur.as_ref().is_some_and(|c| c == t && c.iter().zip(t.iter()).all(|(a, b)| a.unique == b.unique)),
            Existing::Unrecognised => false,
            Existing::WipeConfirmed(_) => unreachable!(),
        };
        if !unchanged && !resuming { return Err(InstallError::DeviceChanged); }
    }
    let mut plan = plan.clone();
    // Preserve original GPT disk GUID on non-destructive installs (and keep GUIDs stable on resume).
    if let Some(meta) = &initial_gpt_meta {
        if !plan.erase_whole_disk && plan.disk_guid.is_none() {
            plan.disk_guid = Some(meta.disk_guid);
        }
    }
    // Kept partitions keep their GUID/attributes (on resume they are read back from our own published table).
    keep_identities(&mut plan, &entry_ids(&mut rd(dev), d.sectors));
    let root = plan.parts.iter().find(|p| p.role == Role::Root).cloned().ok_or(InstallError::Plan(PlanError::NeedOneRoot))?;
    let new_esp = plan.parts.iter().find(|p| p.role == Role::Esp).cloned();
    let shared = if new_esp.is_none() { plan.parts.iter().find(|p| p.role == Role::Keep && p.type_guid == ESP_TYPE_GUID).cloned() } else { None };
    let bios_part = plan.parts.iter().find(|p| p.role == Role::BiosBoot).cloned();
    // Existing MBR boot code (e.g. GRUB on a BIOS PC) is preserved; we only add ours to an empty code area.
    let mut mbr = vec![0u8; 512]; if !dev.read(0, &mut mbr) { return Err(InstallError::Io("mbr")); }
    let mut code = [0u8; 446]; code.copy_from_slice(&mbr[..446]);
    let bios_img = match (&bios_part, pay.bios) {
        (Some(bp), Some((l, k, i))) => {
            let ours = bios_image(l, k, i, bp.first, bp.sectors()).ok_or(InstallError::BiosPayload)?;
            if code[..440].iter().any(|&b| b != 0) && code[..440] != ours.0[..] { return Err(InstallError::BootCodeInUse); }
            code[..440].copy_from_slice(&ours.0); Some(ours.1)
        }
        (Some(_), None) => return Err(InstallError::BiosPayload),
        _ => None,
    };
    // Shared ESP preflight before ANY write: clean FAT32, room, free slot, no foreign \EFI\HKOS.
    let mut shared_done = false;
    if let Some(e) = &shared {
        let mut p = EspPart { dev: &mut *dev, first: e.first, n: e.sectors() };
        shared_done = shared_files_present(&mut p, pay.efi_files)?;
        if !shared_done {
            let v = crate::fat32w::Vol::open(&mut p).map_err(InstallError::SharedEsp)?;
            crate::fat32w::plan_add(&mut p, &v, "EFI", SHARED_DIR, pay.efi_files).map_err(InstallError::SharedEsp)?;
        }
    }
    // Revalidate full GPT metadata and wipe binding immediately before first write.
    if dev.sectors() != d.sectors || effective_table_metadata(&mut rd(dev), d.sectors) != initial_gpt_meta {
        return Err(InstallError::DeviceChanged);
    }
    if let Some(b) = wipe_binding {
        if !resuming {
            if let Some(want_hd) = b.header_digest {
                if disk_header_digest(dev, d.sectors) != Some(want_hd) {
                    return Err(InstallError::DeviceChanged);
                }
            }
        }
    }
    // Record our pre-format intent before the first content write so an interrupted install can be resumed
    // without weakening the complete blank check or reformatting an already-formatted root (AUD-019).
    if matches!(ex, Existing::Blank) && !resuming && intent_phase(dev, d, &plan).is_none() {
        let m = intent_marker(d, &plan, INTENT_PHASE_PRE_FORMAT);
        if !dev.write(INTENT_LBA, &m) || !dev.flush() { return Err(InstallError::Io("intent")); }
    }
    // 1. New ESP: clone with per-chunk CRC readback.
    let mut crcs = Vec::new(); let mut buf = vec![0u8; (CHUNK * SECTOR) as usize];
    if let Some(esp) = &new_esp {
        let mut off = 0;
        while off < esp.sectors() {
            let n = CHUNK.min(esp.sectors() - off); let b = &mut buf[..(n * SECTOR) as usize];
            if !(pay.esp_src)(off, b) { return Err(InstallError::EspSource); }
            if !dev.write(esp.first + off, b) { return Err(InstallError::Io("esp")); }
            crcs.extend_from_slice(&crc32(b).to_le_bytes());
            off += n; progress(Stage::Esp((off * 100 / esp.sectors()) as u8));
        }
        if !dev.flush() { return Err(InstallError::Io("esp flush")); }
        off = 0; let mut k = 0;
        while off < esp.sectors() {
            let n = CHUNK.min(esp.sectors() - off); let b = &mut buf[..(n * SECTOR) as usize];
            if !dev.read(esp.first + off, b) || crc32(b).to_le_bytes() != crcs[k * 4..k * 4 + 4] { return Err(InstallError::Verify("esp readback")); }
            off += n; k += 1;
        }
    } else { for (_, f) in pay.efi_files { crcs.extend_from_slice(&crc32(f).to_le_bytes()); } }
    // 1b. BIOS boot partition contents (new partition only).
    if let (Some(bp), Some(img)) = (&bios_part, &bios_img) {
        let mut padded = img.clone(); padded.resize(img.len().div_ceil(512) * 512, 0);
        if !dev.write(bp.first, &padded) || !dev.flush() { return Err(InstallError::Io("bios partition")); }
        let mut back = vec![0u8; padded.len()]; if !dev.read(bp.first, &mut back) || back != padded { return Err(InstallError::Verify("bios readback")); }
        crcs.extend_from_slice(&crc32(&padded).to_le_bytes());
    }
    // 2. Root HKFS2 (AUD-019: never reformat an existing or damaged root on retry unless
    //    pre-format transaction ownership is proven; fail closed on any mount/fsck error).
    let blocks = root.sectors() * SECTOR / crate::hkfs2::BS as u64;
    let tx_phase = intent_phase(dev, d, &plan);
    let existing_root_matches = resuming
        || tx_phase == Some(INTENT_PHASE_ROOT_FORMATTED)
        || (!plan.erase_whole_disk
            && cur.as_ref().is_some_and(|t| {
                t.iter().any(|p| p.first == root.first && p.last == root.last && p.type_guid == root.type_guid)
            }));
    if existing_root_matches {
        let (mut fs, _) = crate::hkfs2::mount(Window { dev: &mut *dev, first: root.first, blocks })
            .map_err(|_| InstallError::Verify("root mount"))?;
        if !fs.fsck().ok() {
            return Err(InstallError::Verify("root fsck"));
        }
    } else {
        let pre_format_owned = tx_phase == Some(INTENT_PHASE_PRE_FORMAT)
            || has_root_pre_format_marker(dev, root.last, d, &plan);
        if !pre_format_owned && wipe_binding.is_none() && !region_all_zero(dev, root.first, root.sectors()) {
            return Err(InstallError::Verify("root not blank without transaction ownership"));
        }
        if !has_root_pre_format_marker(dev, root.last, d, &plan) {
            let own = root_pre_format_marker(d, &plan);
            if !dev.write(root.last, &own) || !dev.flush() { return Err(InstallError::Io("root intent")); }
        }
        progress(Stage::Root);
        drop(crate::hkfs2::format(Window { dev: &mut *dev, first: root.first, blocks }).map_err(|_| InstallError::Format)?);
        if !dev.flush() { return Err(InstallError::Io("root flush")); }
        let zero = [0u8; 512];
        if !dev.write(root.last, &zero) || !dev.flush() { return Err(InstallError::Io("root intent clear")); }
        if matches!(ex, Existing::Blank) {
            let done_m = intent_marker(d, &plan, INTENT_PHASE_ROOT_FORMATTED);
            if !dev.write(INTENT_LBA, &done_m) || !dev.flush() { return Err(InstallError::Io("intent phase")); }
        }
    }
    // 3. GPT publication, flushed write by write (protective MBR keeps existing or adds our boot code).
    for (i, (lba, b)) in gpt_writes_with(d, &plan, crc32(&crcs), &code).iter().enumerate() {
        progress(Stage::Table(i as u8 + 1));
        if !dev.write(*lba, b) || !dev.flush() { return Err(InstallError::Io("gpt")); }
    }
    // 4. Shared ESP: add \EFI\HKOS (the only change to the other system's partition).
    if let Some(e) = &shared {
        if !shared_done {
            progress(Stage::Esp(50));
            let mut p = EspPart { dev: &mut *dev, first: e.first, n: e.sectors() };
            let v = crate::fat32w::Vol::open(&mut p).map_err(InstallError::SharedEsp)?;
            crate::fat32w::add_dir(&mut p, &v, "EFI", SHARED_DIR, pay.efi_files).map_err(InstallError::SharedEsp)?;
        }
    }
    // 5. Independent verification.
    progress(Stage::Verifying);
    if effective_table(&mut rd(dev), d.sectors).as_ref() != Some(&new_table) { return Err(InstallError::Verify("partition table")); }
    if let Some(e) = &shared { let mut p = EspPart { dev: &mut *dev, first: e.first, n: e.sectors() }; if !shared_files_present(&mut p, pay.efi_files)? { return Err(InstallError::Verify("shared esp files")); } }
    let mut m2 = vec![0u8; 512]; if !dev.read(0, &mut m2) || m2[..446] != code[..] { return Err(InstallError::Verify("boot code")); }
    let (mut fs, _) = crate::hkfs2::mount(Window { dev: &mut *dev, first: root.first, blocks }).map_err(|_| InstallError::Verify("root mount"))?;
    if !fs.fsck().ok() { return Err(InstallError::Verify("root fsck")); }
    // Ensure any incomplete-install intent marker is cleared on completion.
    let mut cur_m = vec![0u8; 512];
    if dev.read(INTENT_LBA, &mut cur_m)
        && (cur_m.starts_with(b"HKOS-INSTALL-IN1") || cur_m.starts_with(INTENT_MAGIC))
    {
        let zero = [0u8; 512];
        if !dev.write(INTENT_LBA, &zero) || !dev.flush() { return Err(InstallError::Io("intent clear")); }
    }
    progress(Stage::Done);
    Ok(())
}

/// Legacy BIOS boot payload for a GPT "BIOS boot" partition at `first`:
/// returns the 440-byte MBR boot code (stage 1, DAP patched to `first`) and the
/// partition contents (stage 2 with patched header, kernel, initramfs).
pub fn bios_image(loader: &[u8], kernel: &[u8], initrd: &[u8], first: u64, sectors: u64) -> Option<([u8; 440], Vec<u8>)> {
    const DAP: [u8; 16] = [16, 0, 64, 0, 0x00, 0x7e, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0];
    if loader.len() != 512 + 64 * 512 || loader.get(0x200..0x208)? != b"HKBIOS01" || kernel.is_empty() || initrd.is_empty() { return None; }
    let hits: Vec<usize> = (0..440 - 16).filter(|&i| loader[i..i + 16] == DAP).collect();
    if hits.len() != 1 { return None; }
    let mut code = [0u8; 440]; code.copy_from_slice(&loader[..440]); code[hits[0] + 8..hits[0] + 16].copy_from_slice(&first.to_le_bytes());
    let secs = |n: usize| (n as u64).div_ceil(512);
    let k_lba = first + 64; let i_lba = (k_lba + secs(kernel.len()) + 7) & !7; let end = i_lba + secs(initrd.len());
    if end > first + sectors || end > u32::MAX as u64 || kernel.len() > u32::MAX as usize || initrd.len() > u32::MAX as usize { return None; }
    let mut part = vec![0u8; ((end - first) * 512) as usize];
    part[..64 * 512].copy_from_slice(&loader[512..]);
    for (i, v) in [k_lba as u32, secs(kernel.len()) as u32, i_lba as u32, secs(initrd.len()) as u32, kernel.len() as u32, initrd.len() as u32].iter().enumerate() { part[8 + i * 4..12 + i * 4].copy_from_slice(&v.to_le_bytes()); }
    let ko = ((k_lba - first) * 512) as usize; part[ko..ko + kernel.len()].copy_from_slice(kernel);
    let io = ((i_lba - first) * 512) as usize; part[io..io + initrd.len()].copy_from_slice(initrd);
    Some((code, part))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn disk(gib: u64) -> DiskIdentity { DiskIdentity { model: "QEMU HARDDISK".into(), serial: "QM0001".into(), sectors: gib << 21 } }
    type Img = alloc::collections::BTreeMap<u64, Vec<u8>>; // sparse 512-byte sectors
    fn img_read(img: &Img) -> impl FnMut(u64, usize) -> Option<Vec<u8>> + '_ { move |lba, n| { let mut v = Vec::new(); for i in 0..n.div_ceil(512) as u64 { v.extend(img.get(&(lba + i)).cloned().unwrap_or(vec![0; 512])); } v.truncate(n); Some(v) } }
    fn apply(img: &mut Img, w: &[(u64, Vec<u8>)]) { for (lba, b) in w { for (i, c) in b.chunks(512).enumerate() { let mut s = img.get(&(lba + i as u64)).cloned().unwrap_or(vec![0; 512]); s[..c.len()].copy_from_slice(c); img.insert(lba + i as u64, s); } } }
    fn as_parts(p: &Plan) -> Vec<(u64, u64, [u8; 16])> { p.parts.iter().map(|q| (q.first, q.last, q.type_guid)).collect() }

    #[test] fn blank_disk_gets_esp_and_root() {
        let d = disk(4); let p = suggest(&d, &Existing::Blank).unwrap();
        assert_eq!(p.parts[0].first, 2048); assert_eq!(p.parts[0].sectors(), DEFAULT_ESP);
        assert_eq!(p.parts[1].first, 2048 + DEFAULT_ESP); assert_eq!(p.parts[1].last, d.sectors - 34);
        validate(&d, &Existing::Blank, &p).unwrap();
    }
    #[test] fn small_live_esp_fits_minimum_on_15_gib_disk() {
        let d = disk(15);
        for ex in [Existing::Blank, wipe_confirmed(&d, &Existing::Unrecognised)] {
            let p = suggest_full(&d, &ex, 64 * 1024 * 1024 / SECTOR, None).unwrap();
            assert_eq!(p.parts.iter().find(|p| p.role == Role::Esp).unwrap().sectors(), MIN_ESP);
            validate(&d, &ex, &p).unwrap();
        }
    }
    #[test] fn existing_partitions_are_kept_and_esp_reused() {
        let d = disk(8);
        let ex = Existing::Gpt(vec![
            Partition { type_guid: ESP_TYPE_GUID, first: 2048, last: 206847, name: "EFI".into(), unique: [0; 16] },
            Partition { type_guid: [9; 16], first: 206848, last: (4 << 21) - 1, name: "Windows".into(), unique: [0; 16] }]);
        let p = suggest(&d, &ex).unwrap(); validate(&d, &ex, &p).unwrap();
        assert_eq!(p.parts.len(), 3); assert_eq!(p.parts[2].role, Role::Root); assert_eq!(p.parts[2].first, 4 << 21);
        let mut bad = p.clone(); bad.parts[1].last -= 1; assert_eq!(validate(&d, &ex, &bad), Err(PlanError::KeptChanged));
    }
    #[test] fn no_room_and_unknown_layouts_are_refused() {
        let d = disk(1);
        let full = Existing::Gpt(vec![Partition { type_guid: [9; 16], first: 2048, last: d.sectors - 34, name: "x".into(), unique: [0; 16] }]);
        assert_eq!(suggest(&d, &full), Err(PlanError::NoFreeSpace));
        assert_eq!(suggest(&d, &Existing::Unrecognised), Err(PlanError::Unrecognised));
        assert_eq!(suggest(&DiskIdentity { sectors: 300_000, ..d }, &Existing::Blank), Err(PlanError::DiskTooSmall));
    }
    #[test] fn advanced_edits_are_validated() {
        let d = disk(4); let mut p = suggest(&d, &Existing::Blank).unwrap();
        resize(&mut p, 0, MIN_ESP - 1); assert_eq!(validate(&d, &Existing::Blank, &p), Err(PlanError::EspTooSmall));
        resize(&mut p, 0, 2 * DEFAULT_ESP); assert_eq!(validate(&d, &Existing::Blank, &p), Err(PlanError::Overlap(0, 1)));
        let mut p = suggest(&d, &Existing::Blank).unwrap(); p.parts[1].first += 1; assert_eq!(validate(&d, &Existing::Blank, &p), Err(PlanError::Misaligned(1)));
        let mut p = suggest(&d, &Existing::Blank).unwrap(); p.parts[1].last = d.sectors; assert_eq!(validate(&d, &Existing::Blank, &p), Err(PlanError::OutOfRange(1)));
    }
    #[test] fn confirmation_binds_to_device() {
        let d = disk(4); assert!(confirm(&d, &confirmation_phrase(&d)).is_ok());
        assert_eq!(confirm(&d, "yes"), Err(PlanError::ConfirmationMismatch));
        assert_eq!(confirm(&DiskIdentity { serial: "OTHER".into(), ..d.clone() }, &confirmation_phrase(&d)), Err(PlanError::ConfirmationMismatch));
        let no_ser = DiskIdentity { serial: "  ".into(), ..d.clone() };
        assert_eq!(confirmation_phrase(&no_ser), format!("INSTALL ON {} {}", no_ser.model, no_ser.sectors));
    }
    #[test] fn interruption_at_every_sector_leaves_old_or_new_table() {
        let d = DiskIdentity { sectors: 1 << 21, ..disk(1) };
        let old = Existing::Gpt(vec![Partition { type_guid: ESP_TYPE_GUID, first: 2048, last: 206847, name: "EFI".into(), unique: [0; 16] }]);
        let old_plan = Plan { parts: vec![Planned { role: Role::Esp, first: 2048, last: 206847, name: "EFI".into(), type_guid: ESP_TYPE_GUID, format: false, keep_id: None }], erase_whole_disk: false, disk_guid: None, wipe_binding: None };
        let new_plan = suggest(&d, &old).unwrap(); validate(&d, &old, &new_plan).unwrap();
        let mut base = Img::new(); apply(&mut base, &gpt_writes(&d, &old_plan, 1));
        let sectors: Vec<(u64, Vec<u8>)> = gpt_writes(&d, &new_plan, 2).into_iter().flat_map(|(l, b)| b.chunks(512).enumerate().map(move |(i, c)| (l + i as u64, c.to_vec())).collect::<Vec<_>>()).collect();
        let (mut olds, mut news) = (0, 0);
        for cut in 0..=sectors.len() {
            for tear in [false, true] {
                let mut img = base.clone(); apply(&mut img, &sectors[..cut]);
                if tear && cut < sectors.len() { let (l, b) = &sectors[cut]; apply(&mut img, &[(*l, b[..256].to_vec())]); }
                let t = effective_table(&mut img_read(&img), d.sectors).expect("table must survive");
                let got: Vec<_> = t.iter().map(|p| (p.first, p.last, p.type_guid)).collect();
                if got == as_parts(&old_plan) { olds += 1 } else { assert_eq!(got, as_parts(&new_plan), "cut {cut} tear {tear}"); news += 1 }
            }
        }
        assert!(olds > 0 && news > 0);
        // Resume: re-applying the plan after any cut converges to the new table.
        let mut img = base.clone(); apply(&mut img, &sectors[..sectors.len() / 2]); apply(&mut img, &sectors);
        assert_eq!(effective_table(&mut img_read(&img), d.sectors).unwrap().len(), 2);
        // Kept partitions keep their unique GUID and attributes.
        let old_ids = entry_ids(&mut img_read(&base), d.sectors);
        let mut keep = new_plan.clone(); keep_identities(&mut keep, &old_ids);
        let mut img = base.clone(); apply(&mut img, &gpt_writes(&d, &keep, 3));
        assert_eq!(entry_ids(&mut img_read(&img), d.sectors)[0], old_ids[0]);
    }

    struct Mem { s: Vec<u8>, budget: Option<usize> }
    impl SectorDev for Mem {
        fn sectors(&self) -> u64 { (self.s.len() / 512) as u64 }
        fn read(&mut self, l: u64, b: &mut [u8]) -> bool { let o = (l * 512) as usize; if o + b.len() > self.s.len() { return false; } b.copy_from_slice(&self.s[o..o + b.len()]); true }
        fn write(&mut self, l: u64, b: &[u8]) -> bool { if let Some(n) = self.budget.as_mut() { if *n == 0 { return false; } *n -= 1; } let o = (l * 512) as usize; if o + b.len() > self.s.len() { return false; } self.s[o..o + b.len()].copy_from_slice(b); true }
        fn flush(&mut self) -> bool { true }
    }
    fn small() -> (DiskIdentity, Plan) { let d = DiskIdentity { model: "T".into(), serial: "S".into(), sectors: 180 * 2048 }; let p = suggest_with(&d, &Existing::Blank, MIN_ESP).unwrap(); (d, p) }
    fn esp_src() -> impl FnMut(u64, &mut [u8]) -> bool { |off, b: &mut [u8]| { for (i, x) in b.iter_mut().enumerate() { *x = ((off as usize * 512 + i) % 251) as u8; } true } }
    #[test] fn execute_installs_and_verifies() {
        let (d, p) = small(); let mut m = Mem { s: vec![0; (d.sectors * 512) as usize], budget: None };
        let mut seen = Vec::new();
        execute(&mut m, &d, &Existing::Blank, &p, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |s| seen.push(s)).unwrap();
        assert_eq!(*seen.last().unwrap(), Stage::Done);
        assert_eq!(effective_table(&mut rd(&mut m), d.sectors), Some(planned_table(&p)));
        // A second run on a now-installed disk is a resume, not a refusal.
        execute(&mut m, &d, &Existing::Blank, &p, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |_| {}).unwrap();
    }
    #[test] fn progress_percent_is_monotonic() { let mut last = 0; for s in (0..=100).map(Stage::Esp).chain([Stage::Root, Stage::Table(1), Stage::Table(5), Stage::Verifying, Stage::Done]) { assert!(s.percent() >= last); last = s.percent(); } assert_eq!(last, 100); }
    fn fake_loader() -> Vec<u8> { let mut l = vec![0x90u8; 512 + 64 * 512]; l[440..512].fill(0); l[100..116].copy_from_slice(&[16, 0, 64, 0, 0x00, 0x7e, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]); l[0x200..0x208].copy_from_slice(b"HKBIOS01"); l[0x208..0x220].fill(0); l }
    #[test] fn bios_image_patches_stage1_and_header() {
        let (code, part) = bios_image(&fake_loader(), &[1; 1000], &[2; 700], 264192, BIOS_BOOT_SECTORS).unwrap();
        assert_eq!(u64::from_le_bytes(code[108..116].try_into().unwrap()), 264192);
        let h = |i: usize| u32::from_le_bytes(part[8 + i * 4..12 + i * 4].try_into().unwrap());
        assert_eq!((h(0), h(1), h(2), h(3), h(4), h(5)), (264192 + 64, 2, 264192 + 72, 2, 1000, 700));
        assert_eq!(&part[0..8], b"HKBIOS01"); assert_eq!(part[64 * 512], 1); assert_eq!(part[72 * 512], 2);
        assert!(bios_image(&fake_loader(), &[1; 40 << 20], &[2; 1], 264192, BIOS_BOOT_SECTORS).is_none(), "must fit the partition");
    }
    #[test] fn blank_disk_with_bios_is_hybrid_and_boot_code_written() {
        let d = DiskIdentity { model: "T".into(), serial: "S".into(), sectors: 300 * 2048 };
        let p = suggest_full(&d, &Existing::Blank, MIN_ESP, Some(BIOS_BOOT_SECTORS)).unwrap();
        assert_eq!(p.parts.iter().map(|q| q.role).collect::<Vec<_>>(), [Role::Esp, Role::BiosBoot, Role::Root]);
        let mut m = Mem { s: vec![0; (d.sectors * 512) as usize], budget: None };
        let l = fake_loader();
        execute(&mut m, &d, &Existing::Blank, &p, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: Some((&l, &[5; 3000], &[6; 900])) }, &mut |_| {}).unwrap();
        assert_eq!(m.s[0], 0x90); assert_eq!(&m.s[510..512], &[0x55, 0xAA]); assert_eq!(m.s[446 + 4], 0xEE);
        let bp = &p.parts[1]; assert_eq!(&m.s[(bp.first * 512) as usize..(bp.first * 512) as usize + 8], b"HKBIOS01");
    }
    #[test] fn foreign_boot_code_is_preserved_and_never_overwritten() {
        let d = DiskIdentity { model: "T".into(), serial: "S".into(), sectors: 300 * 2048 };
        // Existing GPT (e.g. Linux on a BIOS PC) with GRUB code in the protective MBR and a gap.
        let old = Plan { parts: alloc::vec![Planned { role: Role::Keep, first: 2048, last: 2048 + MIN_ROOT, name: "linux".into(), type_guid: [7; 16], format: false, keep_id: None }], erase_whole_disk: false, disk_guid: None, wipe_binding: None };
        let mut m = Mem { s: vec![0; (d.sectors * 512) as usize], budget: None };
        for (lba, b) in gpt_writes(&d, &old, 9) { let o = (lba * 512) as usize; m.s[o..o + b.len()].copy_from_slice(&b); }
        m.s[..440].fill(0xEB);
        let ex = Existing::Gpt(effective_table(&mut rd(&mut m), d.sectors).unwrap());
        let p = suggest_full(&d, &ex, MIN_ESP, Some(BIOS_BOOT_SECTORS)).unwrap(); let l = fake_loader();
        assert_eq!(execute(&mut m, &d, &ex, &p, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: Some((&l, &[5; 3000], &[6; 900])) }, &mut |_| {}), Err(InstallError::BootCodeInUse));
        assert!(m.s[..440].iter().all(|&b| b == 0xEB));
        let p = suggest_full(&d, &ex, MIN_ESP, None).unwrap();
        execute(&mut m, &d, &ex, &p, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |_| {}).unwrap();
        assert!(m.s[..440].iter().all(|&b| b == 0xEB), "republishing the GPT keeps GRUB's boot code");
    }
    #[test] fn execute_refuses_changed_device() {
        let (d, p) = small(); let mut m = Mem { s: vec![0; (d.sectors * 512) as usize], budget: None };
        m.s[100] = 1; // data appeared since the blank scan
        assert_eq!(execute(&mut m, &d, &Existing::Blank, &p, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |_| {}), Err(InstallError::DeviceChanged));
        assert!(m.s[512..].iter().all(|&b| b == 0) && m.s[100] == 1);
    }
    #[test] fn execute_refuses_data_written_after_review_beyond_gpt_area() {
        let (d, p) = small(); let mut m = Mem { s: vec![0; (d.sectors * 512) as usize], budget: None };
        let at = (d.sectors as usize / 2) * 512 + 7; m.s[at] = 0x55; // far past the first 34 sectors
        assert_eq!(execute(&mut m, &d, &Existing::Blank, &p, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |_| {}), Err(InstallError::DeviceChanged));
        assert_eq!(m.s.iter().filter(|&&b| b != 0).count(), 1, "nothing was written");
        let last = m.s.len() - 1 - 40 * 512; m.s[at] = 0; m.s[last] = 1;
        assert_eq!(execute(&mut m, &d, &Existing::Blank, &p, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |_| {}), Err(InstallError::DeviceChanged));
        // Even with our intent marker (an interrupted install), data outside the new partitions refuses.
        m.s[last] = 0; m.s[(d.sectors as usize / 2) * 512] = 9; let mk = intent_marker(&d, &p, INTENT_PHASE_PRE_FORMAT); m.s[INTENT_LBA as usize * 512..INTENT_LBA as usize * 512 + 512].copy_from_slice(&mk);
        m.s[(d.sectors as usize / 2) * 512] = 0; assert!(p.parts.iter().all(|x| x.first > 100)); m.s[100 * 512] = 9;
        assert_eq!(execute(&mut m, &d, &Existing::Blank, &p, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |_| {}), Err(InstallError::DeviceChanged));
    }
    #[test] fn execute_interruptions_leave_old_or_new_and_resume() {
        let (d, p) = small(); let mut total = Mem { s: vec![0; (d.sectors * 512) as usize], budget: Some(usize::MAX) };
        execute(&mut total, &d, &Existing::Blank, &p, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |_| {}).unwrap();
        let writes = usize::MAX - total.budget.unwrap();
        for cut in (0..writes).step_by((writes / 16).max(1)).chain(writes - 6..writes) {
            let mut m = Mem { s: vec![0; (d.sectors * 512) as usize], budget: Some(cut) };
            assert!(execute(&mut m, &d, &Existing::Blank, &p, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |_| {}).is_err());
            let t = effective_table(&mut rd(&mut m), d.sectors);
            assert!(t.is_none() || t == Some(planned_table(&p)), "cut {cut}");
            m.budget = None;
            execute(&mut m, &d, &Existing::Blank, &p, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |_| {}).unwrap_or_else(|e| panic!("resume after cut {cut}: {e:?}"));
        }
    }
    #[test] fn dual_boot_guard_detects_os_partitions_and_refuses_unconfirmed_overwrite() {
        let d = DiskIdentity { model: "T".into(), serial: "S".into(), sectors: 2048 * 2048 };
        let ex = Existing::Gpt(vec![
            Partition { type_guid: ESP_TYPE_GUID, first: 2048, last: 2048 + MIN_ESP - 1, name: "ESP".into(), unique: [0; 16] },
            Partition { type_guid: WINDOWS_BASIC_DATA_GUID, first: 300_000, last: 500_000, name: "Windows".into(), unique: [0; 16] },
            Partition { type_guid: LINUX_FS_GUID, first: 502_000, last: 700_000, name: "Linux".into(), unique: [0; 16] },
            Partition { type_guid: HKOS_TYPE_GUID, first: 702_000, last: 900_000, name: "HKOS".into(), unique: [0; 16] },
        ]);
        let detected = detect_existing_os_partitions(&ex);
        assert_eq!(
            detected.iter().map(|p| p.kind).collect::<Vec<_>>(),
            vec![ExistingOsKind::Windows, ExistingOsKind::Linux, ExistingOsKind::Hkos]
        );
        // Safe side-by-side plan preserves all detected OS partitions.
        let safe_plan = suggest_with(&d, &ex, MIN_ESP).unwrap();
        assert_eq!(guard_dual_boot_preservation(&ex, &safe_plan, false).unwrap().len(), 3);
        // Destructive whole-disk erase is refused without explicit confirmation.
        let mut wipe_plan = safe_plan.clone();
        wipe_plan.erase_whole_disk = true;
        assert_eq!(guard_dual_boot_preservation(&ex, &wipe_plan, false), Err(PlanError::ConfirmationMismatch));
        assert!(guard_dual_boot_preservation(&ex, &wipe_plan, true).is_ok());
        // Formatting a kept OS partition is also refused without explicit confirmation.
        let mut fmt_plan = safe_plan;
        fmt_plan.parts.iter_mut().find(|p| p.first == 300_000).unwrap().format = true;
        assert_eq!(guard_dual_boot_preservation(&ex, &fmt_plan, false), Err(PlanError::ConfirmationMismatch));
        assert!(guard_dual_boot_preservation(&ex, &fmt_plan, true).is_ok());
    }

    #[test] fn first_boot_pipeline_completes_all_stages_online() {
        let mut pipe = FirstBootPipeline::new(true);
        assert_eq!(pipe.progress_percent(), 0);
        assert_eq!(pipe.current_stage(), Some(FirstBootStage::PartitionAndFormat));
        let mut ran = Vec::new();
        assert!(pipe.run_all(|s| { ran.push(s); Ok(()) }));
        assert_eq!(ran, FirstBootStage::ALL);
        assert!(pipe.is_finished());
        assert!(!pipe.is_aborted());
        assert!(pipe.desktop_ready());
        assert_eq!(pipe.progress_percent(), 100);
        assert!(pipe.errors().is_empty());
        assert!(pipe.run_next(|_| Ok(())).is_none());
    }

    #[test] fn first_boot_pipeline_continues_non_blocking_when_offline() {
        let mut pipe = FirstBootPipeline::new(false);
        let mut ran = Vec::new();
        assert!(pipe.run_all(|s| { ran.push(s); Ok(()) }));
        assert_eq!(
            ran,
            vec![
                FirstBootStage::PartitionAndFormat,
                FirstBootStage::InstallBaseOs,
                FirstBootStage::AutoInstallDrivers,
                FirstBootStage::LaunchFullDesktop,
            ]
        );
        assert_eq!(pipe.status(FirstBootStage::CheckHashKineticUpdates), &FirstBootStageStatus::SkippedOffline);
        assert_eq!(pipe.status(FirstBootStage::InstallInitialFossBundle), &FirstBootStageStatus::SkippedOffline);
        assert!(pipe.desktop_ready());
        assert!(pipe.is_finished());
        assert_eq!(pipe.progress_percent(), 100);
    }

    #[test] fn first_boot_pipeline_records_non_critical_error_and_still_launches_desktop() {
        let mut pipe = FirstBootPipeline::new(true);
        assert!(pipe.run_all(|s| match s {
            FirstBootStage::AutoInstallDrivers => Err(String::from("no optional gpu blob")),
            _ => Ok(()),
        }));
        assert!(pipe.desktop_ready());
        assert!(!pipe.is_aborted());
        assert_eq!(
            pipe.errors(),
            vec![(FirstBootStage::AutoInstallDrivers, String::from("no optional gpu blob"))]
        );
    }

    #[test] fn first_boot_pipeline_aborts_on_critical_stage_error() {
        let mut pipe = FirstBootPipeline::new(true);
        assert!(!pipe.run_all(|s| match s {
            FirstBootStage::InstallBaseOs => Err(String::from("write failure")),
            _ => Ok(()),
        }));
        assert!(pipe.is_aborted());
        assert!(!pipe.desktop_ready());
        assert!(!pipe.is_finished());
        assert_eq!(pipe.current_stage(), None);
        assert_eq!(pipe.status(FirstBootStage::LaunchFullDesktop), &FirstBootStageStatus::Pending);
        assert_eq!(
            pipe.errors(),
            vec![(FirstBootStage::InstallBaseOs, String::from("write failure"))]
        );
    }

    #[test] fn wipe_confirmed_binds_device_and_refuses_ambiguous_no_serial() {
        let d = DiskIdentity { model: "T".into(), serial: "S1".into(), sectors: 180 * 2048 };
        let mut m = Mem { s: vec![0; (d.sectors * 512) as usize], budget: None };
        // Seed a non-empty GPT on m.
        let old = Plan {
            parts: vec![Planned { role: Role::Keep, first: 2048, last: 2048 + MIN_ESP - 1, name: "OLD".into(), type_guid: ESP_TYPE_GUID, format: false, keep_id: Some(([0xAA; 16], 0)) }],
            erase_whole_disk: false,
            disk_guid: Some([0xBB; 16]),
            wipe_binding: None,
        };
        for (lba, b) in gpt_writes(&d, &old, 5) { let o = (lba * 512) as usize; m.s[o..o + b.len()].copy_from_slice(&b); }
        let ex_gpt = Existing::Gpt(effective_table(&mut rd(&mut m), d.sectors).unwrap());
        let bound = wipe_confirmed(&d, &ex_gpt);
        let p = suggest_with(&d, &bound, MIN_ESP).unwrap();
        // Swapped device serial must be refused.
        let wrong_d = DiskIdentity { serial: "OTHER".into(), ..d.clone() };
        assert!(execute(&mut m, &wrong_d, &bound, &p, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |_| {}).is_err());
        // Mutated on-disk GPT since review must be refused with DeviceChanged.
        let mut m_changed = Mem { s: m.s.clone(), budget: None };
        let alt_old = Plan {
            parts: vec![Planned { role: Role::Keep, first: 2048, last: 2048 + MIN_ESP, name: "CHANGED".into(), type_guid: ESP_TYPE_GUID, format: false, keep_id: Some(([0xCC; 16], 0)) }],
            erase_whole_disk: false,
            disk_guid: Some([0xBB; 16]),
            wipe_binding: None,
        };
        for (lba, b) in gpt_writes(&d, &alt_old, 6) { let o = (lba * 512) as usize; m_changed.s[o..o + b.len()].copy_from_slice(&b); }
        assert_eq!(execute(&mut m_changed, &d, &bound, &p, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |_| {}), Err(InstallError::DeviceChanged));

        // Ambiguous "(no serial reported)" without strong binding must be refused.
        let no_ser = DiskIdentity { model: "USB".into(), serial: "(no serial reported)".into(), sectors: 180 * 2048 };
        let weak = wipe_confirmed(&no_ser, &Existing::Unrecognised);
        assert_eq!(suggest_with(&no_ser, &weak, MIN_ESP), Err(PlanError::ConfirmationMismatch));
        let mut m_unrec = Mem { s: vec![0; (no_ser.sectors * 512) as usize], budget: None };
        m_unrec.s[440] = 0x12; m_unrec.s[510] = 0x55; m_unrec.s[511] = 0xAA;
        let strong = wipe_confirmed_with_dev(&no_ser, &Existing::Unrecognised, &mut m_unrec).unwrap();
        let p_strong = suggest_with(&no_ser, &strong, MIN_ESP).unwrap();
        // If header changes before execute, strong binding catches it.
        let mut m_tampered = Mem { s: m_unrec.s.clone(), budget: None };
        m_tampered.s[440] ^= 1;
        assert_eq!(execute(&mut m_tampered, &no_ser, &strong, &p_strong, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |_| {}), Err(InstallError::DeviceChanged));
        // Untampered strongly bound disk succeeds.
        execute(&mut m_unrec, &no_ser, &strong, &p_strong, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |_| {}).unwrap();
    }

    #[test] fn execute_wires_dual_boot_guard_and_revalidates_unique_guid() {
        let d = DiskIdentity { model: "T".into(), serial: "S".into(), sectors: 300 * 2048 };
        let old = Plan {
            parts: vec![
                Planned { role: Role::Keep, first: 2048, last: 2048 + MIN_ESP - 1, name: "ESP".into(), type_guid: ESP_TYPE_GUID, format: false, keep_id: Some(([0x10; 16], 0)) },
                Planned { role: Role::Keep, first: 300_000, last: 350_000, name: "Windows".into(), type_guid: WINDOWS_BASIC_DATA_GUID, format: false, keep_id: Some(([0x20; 16], 0)) },
            ],
            erase_whole_disk: false,
            disk_guid: Some([0x30; 16]),
            wipe_binding: None,
        };
        let mut m = Mem { s: vec![0; (d.sectors * 512) as usize], budget: None };
        for (lba, b) in gpt_writes(&d, &old, 9) { let o = (lba * 512) as usize; m.s[o..o + b.len()].copy_from_slice(&b); }
        let ex = Existing::Gpt(effective_table(&mut rd(&mut m), d.sectors).unwrap());
        let mut bad_wipe = suggest_with(&d, &ex, MIN_ESP).unwrap();
        bad_wipe.erase_whole_disk = true;
        assert_eq!(
            execute(&mut m, &d, &ex, &bad_wipe, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |_| {}),
            Err(InstallError::Plan(PlanError::ConfirmationMismatch))
        );
        // Mismatched unique GUID on Existing::Gpt is caught before any write.
        let mut stale_ex_parts = effective_table(&mut rd(&mut m), d.sectors).unwrap();
        stale_ex_parts[1].unique = [0x99; 16];
        let stale_ex = Existing::Gpt(stale_ex_parts);
        let safe = suggest_with(&d, &stale_ex, MIN_ESP).unwrap();
        assert_eq!(
            execute(&mut m, &d, &stale_ex, &safe, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |_| {}),
            Err(InstallError::DeviceChanged)
        );
    }

    #[test] fn retrying_completed_install_preserves_root_sentinel_file() {
        let (d, p) = small();
        let mut m = Mem { s: vec![0; (d.sectors * 512) as usize], budget: None };
        execute(&mut m, &d, &Existing::Blank, &p, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |_| {}).unwrap();
        // Intent marker must not remain after completion.
        let mut intent_sec = [0u8; 512];
        assert!(m.read(INTENT_LBA, &mut intent_sec));
        assert!(!intent_sec.starts_with(b"HKOS-INSTALL-IN1") && !intent_sec.starts_with(INTENT_MAGIC));
        // Write a sentinel file into the installed HKFS2 root partition.
        let root = p.parts.iter().find(|x| x.role == Role::Root).unwrap();
        let blocks = root.sectors() * SECTOR / crate::hkfs2::BS as u64;
        {
            let (mut fs, _) = crate::hkfs2::mount(Window { dev: &mut m, first: root.first, blocks }).unwrap();
            fs.write_file("/sentinel.txt", b"user-data-keep-me", 42).unwrap();
            fs.commit().unwrap();
        }
        // Retry execute on the already-completed disk.
        execute(&mut m, &d, &Existing::Blank, &p, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |_| {}).unwrap();
        // Sentinel file and its contents must still be intact.
        let (mut fs, _) = crate::hkfs2::mount(Window { dev: &mut m, first: root.first, blocks }).unwrap();
        assert_eq!(fs.read_path("/sentinel.txt").unwrap(), b"user-data-keep-me");
    }

    #[test] fn retrying_damaged_root_fails_closed_without_reformatting() {
        let (d, p) = small();
        let mut m = Mem { s: vec![0; (d.sectors * 512) as usize], budget: None };
        execute(&mut m, &d, &Existing::Blank, &p, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |_| {}).unwrap();
        let root = p.parts.iter().find(|x| x.role == Role::Root).unwrap();
        let blocks = root.sectors() * SECTOR / crate::hkfs2::BS as u64;
        {
            let (mut fs, _) = crate::hkfs2::mount(Window { dev: &mut m, first: root.first, blocks }).unwrap();
            fs.write_file("/sentinel.txt", b"do-not-wipe-me", 42).unwrap();
            fs.commit().unwrap();
        }
        // Corrupt the HKFS2 superblock header in the root partition.
        let root_start = (root.first * 512) as usize;
        let root_end = ((root.last + 1) * 512) as usize;
        m.s[root_start..root_start + 8].fill(0xAA);
        let root_before = m.s[root_start..root_end].to_vec();
        // Retrying execute must fail closed without overwriting any bytes in the root partition.
        let res = execute(&mut m, &d, &Existing::Blank, &p, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |_| {});
        assert_eq!(res, Err(InstallError::Verify("root mount")));
        assert_eq!(m.s[root_start..root_end], root_before);
    }

    #[test] fn damaged_root_after_format_phase_before_gpt_refuses_without_reformatting() {
        let (d, p) = small();
        let mut m = Mem { s: vec![0; (d.sectors * 512) as usize], budget: None };
        let root = p.parts.iter().find(|x| x.role == Role::Root).unwrap();
        let blocks = root.sectors() * SECTOR / crate::hkfs2::BS as u64;
        // Simulate a root that completed formatting (ROOT_FORMATTED intent) before GPT publication,
        // then suffered superblock damage before retry.
        let done_m = intent_marker(&d, &p, INTENT_PHASE_ROOT_FORMATTED);
        m.s[INTENT_LBA as usize * 512..INTENT_LBA as usize * 512 + 512].copy_from_slice(&done_m);
        {
            let mut fs = crate::hkfs2::format(Window { dev: &mut m, first: root.first, blocks }).unwrap();
            fs.write_file("/keep.txt", b"pre-gpt-data", 7).unwrap();
            fs.commit().unwrap();
        }
        let root_start = (root.first * 512) as usize;
        let root_end = ((root.last + 1) * 512) as usize;
        m.s[root_start..root_start + 8].fill(0xCC);
        let root_before = m.s[root_start..root_end].to_vec();
        assert!(effective_table(&mut rd(&mut m), d.sectors).is_none());
        let res = execute(&mut m, &d, &Existing::Blank, &p, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |_| {});
        assert_eq!(res, Err(InstallError::Verify("root mount")));
        assert_eq!(m.s[root_start..root_end], root_before);
    }

    #[test] fn side_by_side_gpt_refuses_nonblank_damaged_root_without_transaction_ownership() {
        let d = DiskIdentity { model: "T".into(), serial: "S".into(), sectors: 300 * 2048 };
        let old = Plan {
            parts: vec![Planned { role: Role::Keep, first: 2048, last: 50_000, name: "Linux".into(), type_guid: LINUX_FS_GUID, format: false, keep_id: Some(([0x11; 16], 0)) }],
            erase_whole_disk: false,
            disk_guid: Some([0x22; 16]),
            wipe_binding: None,
        };
        let mut m = Mem { s: vec![0; (d.sectors * 512) as usize], budget: None };
        for (lba, b) in gpt_writes(&d, &old, 9) { let o = (lba * 512) as usize; m.s[o..o + b.len()].copy_from_slice(&b); }
        let ex = Existing::Gpt(effective_table(&mut rd(&mut m), d.sectors).unwrap());
        let p = suggest_with(&d, &ex, MIN_ESP).unwrap();
        let root = p.parts.iter().find(|x| x.role == Role::Root).unwrap();
        let root_start = (root.first * 512) as usize;
        let root_end = ((root.last + 1) * 512) as usize;
        // Seed non-zero orphaned/damaged root bytes with no pre-format ownership marker.
        m.s[root_start..root_start + 16].copy_from_slice(b"DAMAGED-ROOT-DAT");
        let root_before = m.s[root_start..root_end].to_vec();
        let res = execute(&mut m, &d, &ex, &p, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |_| {});
        assert_eq!(res, Err(InstallError::Verify("root not blank without transaction ownership")));
        assert_eq!(m.s[root_start..root_end], root_before);
    }

    #[test] fn non_destructive_install_preserves_disk_guid_and_kept_attributes() {
        let d = DiskIdentity { model: "T".into(), serial: "S".into(), sectors: 300 * 2048 };
        let orig_disk_guid = [0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x47, 0x88, 0x99, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF, 0x01];
        let kept_unique = [0xAA, 0xBB, 0xCC, 0xDD, 0x11, 0x22, 0x43, 0x44, 0x85, 0x66, 0x77, 0x88, 0x99, 0x00, 0x11, 0x22];
        let kept_attrs = 0x8000_0000_0000_0005u64;
        let old = Plan {
            parts: vec![
                Planned { role: Role::Keep, first: 2048, last: 50_000, name: "Linux".into(), type_guid: LINUX_FS_GUID, format: false, keep_id: Some((kept_unique, kept_attrs)) },
            ],
            erase_whole_disk: false,
            disk_guid: Some(orig_disk_guid),
            wipe_binding: None,
        };
        let mut m = Mem { s: vec![0; (d.sectors * 512) as usize], budget: None };
        for (lba, b) in gpt_writes(&d, &old, 9) { let o = (lba * 512) as usize; m.s[o..o + b.len()].copy_from_slice(&b); }
        let ex = Existing::Gpt(effective_table(&mut rd(&mut m), d.sectors).unwrap());
        let p = suggest_with(&d, &ex, MIN_ESP).unwrap();
        execute(&mut m, &d, &ex, &p, Payload { esp_src: &mut esp_src(), efi_files: &[], bios: None }, &mut |_| {}).unwrap();
        let meta = effective_table_metadata(&mut rd(&mut m), d.sectors).unwrap();
        assert_eq!(meta.disk_guid, orig_disk_guid);
        let kept = meta.entries.iter().find(|e| e.first == 2048).unwrap();
        assert_eq!(kept.unique_guid, kept_unique);
        assert_eq!(kept.attributes, kept_attrs);
        // Blank/wiped plans still generate a fresh disk GUID (not orig_disk_guid).
        let mut blank_p = suggest_with(&d, &Existing::Blank, MIN_ESP).unwrap();
        blank_p.disk_guid = Some(orig_disk_guid);
        let blank_w = gpt_writes(&d, &blank_p, 77);
        let blank_meta = parse_gpt_metadata(&blank_w[4].1, &mut |lba, n| blank_w.iter().find(|x| x.0 == lba).map(|x| x.1[..n].to_vec())).unwrap();
        assert_ne!(blank_meta.disk_guid, orig_disk_guid);
    }
}

/// Ordered post-install first-boot setup stages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstBootStage {
    PartitionAndFormat,
    InstallBaseOs,
    AutoInstallDrivers,
    CheckHashKineticUpdates,
    InstallInitialFossBundle,
    LaunchFullDesktop,
}

impl FirstBootStage {
    pub const ALL: [FirstBootStage; 6] = [
        FirstBootStage::PartitionAndFormat,
        FirstBootStage::InstallBaseOs,
        FirstBootStage::AutoInstallDrivers,
        FirstBootStage::CheckHashKineticUpdates,
        FirstBootStage::InstallInitialFossBundle,
        FirstBootStage::LaunchFullDesktop,
    ];

    pub fn index(self) -> usize {
        match self {
            FirstBootStage::PartitionAndFormat => 0,
            FirstBootStage::InstallBaseOs => 1,
            FirstBootStage::AutoInstallDrivers => 2,
            FirstBootStage::CheckHashKineticUpdates => 3,
            FirstBootStage::InstallInitialFossBundle => 4,
            FirstBootStage::LaunchFullDesktop => 5,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FirstBootStage::PartitionAndFormat => "Partition and format target disk",
            FirstBootStage::InstallBaseOs => "Install base HashKineticOS",
            FirstBootStage::AutoInstallDrivers => "Auto-install hardware drivers",
            FirstBootStage::CheckHashKineticUpdates => "Check HashKineticOS updates",
            FirstBootStage::InstallInitialFossBundle => "Install initial FOSS bundle",
            FirstBootStage::LaunchFullDesktop => "Launch full desktop",
        }
    }

    pub fn requires_network(self) -> bool {
        matches!(
            self,
            FirstBootStage::CheckHashKineticUpdates | FirstBootStage::InstallInitialFossBundle
        )
    }

    pub fn is_critical(self) -> bool {
        matches!(
            self,
            FirstBootStage::PartitionAndFormat
                | FirstBootStage::InstallBaseOs
                | FirstBootStage::LaunchFullDesktop
        )
    }
}

/// Execution status of a single first-boot setup stage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FirstBootStageStatus {
    Pending,
    Running,
    Completed,
    SkippedOffline,
    Failed(String),
}

/// Recorded state for one stage in [`FirstBootPipeline`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FirstBootStepRecord {
    pub stage: FirstBootStage,
    pub status: FirstBootStageStatus,
}

/// Post-install first-boot setup pipeline tracking real stage completion,
/// errors, and non-blocking continuation when offline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FirstBootPipeline {
    online: bool,
    steps: Vec<FirstBootStepRecord>,
    cursor: usize,
    aborted: bool,
}

impl FirstBootPipeline {
    pub fn new(online: bool) -> Self {
        let steps = FirstBootStage::ALL
            .iter()
            .copied()
            .map(|stage| FirstBootStepRecord {
                stage,
                status: FirstBootStageStatus::Pending,
            })
            .collect();
        Self {
            online,
            steps,
            cursor: 0,
            aborted: false,
        }
    }

    pub fn set_online(&mut self, online: bool) {
        self.online = online;
    }

    pub fn is_online(&self) -> bool {
        self.online
    }

    pub fn current_stage(&self) -> Option<FirstBootStage> {
        if self.aborted {
            return None;
        }
        self.steps.get(self.cursor).map(|r| r.stage)
    }

    pub fn steps(&self) -> &[FirstBootStepRecord] {
        &self.steps
    }

    pub fn status(&self, stage: FirstBootStage) -> &FirstBootStageStatus {
        &self.steps[stage.index()].status
    }

    pub fn is_finished(&self) -> bool {
        !self.aborted && self.cursor >= self.steps.len()
    }

    pub fn is_aborted(&self) -> bool {
        self.aborted
    }

    pub fn desktop_ready(&self) -> bool {
        self.status(FirstBootStage::LaunchFullDesktop) == &FirstBootStageStatus::Completed
    }

    pub fn progress_percent(&self) -> u8 {
        if self.steps.is_empty() {
            return 100;
        }
        let done = self.cursor.min(self.steps.len());
        ((done * 100) / self.steps.len()) as u8
    }

    pub fn errors(&self) -> Vec<(FirstBootStage, String)> {
        self.steps
            .iter()
            .filter_map(|r| match &r.status {
                FirstBootStageStatus::Failed(msg) => Some((r.stage, msg.clone())),
                _ => None,
            })
            .collect()
    }

    /// Execute the next pending stage. Network-only stages are skipped
    /// non-blockingly when offline; non-critical errors are recorded without
    /// blocking later stages.
    pub fn run_next<F>(&mut self, mut exec: F) -> Option<FirstBootStepRecord>
    where
        F: FnMut(FirstBootStage) -> Result<(), String>,
    {
        if self.aborted || self.cursor >= self.steps.len() {
            return None;
        }
        let stage = self.steps[self.cursor].stage;
        if !self.online && stage.requires_network() {
            self.steps[self.cursor].status = FirstBootStageStatus::SkippedOffline;
            let rec = self.steps[self.cursor].clone();
            self.cursor += 1;
            return Some(rec);
        }
        self.steps[self.cursor].status = FirstBootStageStatus::Running;
        match exec(stage) {
            Ok(()) => {
                self.steps[self.cursor].status = FirstBootStageStatus::Completed;
                let rec = self.steps[self.cursor].clone();
                self.cursor += 1;
                Some(rec)
            }
            Err(msg) => {
                self.steps[self.cursor].status = FirstBootStageStatus::Failed(msg);
                let rec = self.steps[self.cursor].clone();
                if stage.is_critical() {
                    self.aborted = true;
                } else {
                    self.cursor += 1;
                }
                Some(rec)
            }
        }
    }

    /// Run all remaining stages until completion or a critical stage failure.
    /// Returns `true` if `LaunchFullDesktop` completed.
    pub fn run_all<F>(&mut self, mut exec: F) -> bool
    where
        F: FnMut(FirstBootStage) -> Result<(), String>,
    {
        while self.run_next(&mut exec).is_some() {}
        self.desktop_ready()
    }
}
