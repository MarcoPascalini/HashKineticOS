// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Drive letters for every partition, whatever its format (Windows-style C:, D:, ...).
//! C: is always the HKOS system ("/"); A: and B: stay reserved like on Windows;
//! other partitions get D:..Z: in disk then partition order. Unreadable formats still get a letter.
//! Letters are remembered per partition identity (GPT unique GUID, or MBR disk signature + start),
//! so adding, moving or reordering disks keeps every known partition on its letter; absent
//! partitions keep their reservation until letters run out.
use alloc::{format, string::String, vec::Vec};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MediumKind {
    #[default]
    Fixed,
    Removable,
    Optical,
    Network,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume { /// Stable identity ("gpt:<guid>", "mbr:<sig>:<lba>"); empty when none exists.
    pub id: String, pub disk: usize, pub part: usize, pub fs: String, pub sectors: u64, pub path: Option<String>, pub writable: bool, pub medium: MediumKind }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive { pub letter: Option<char>, pub vol: Volume }
/// Structural file-size ceiling, not a promise of available memory or space.
impl Volume {
    pub fn new(id: String, disk: usize, part: usize, fs: String, sectors: u64, path: Option<String>, writable: bool) -> Self {
        Self { id, disk, part, fs, sectors, path, writable, medium: MediumKind::Fixed }
    }
    pub fn with_medium(mut self, medium: MediumKind) -> Self {
        self.medium = medium;
        self
    }
    pub fn max_file_bytes(&self) -> Option<u64> {
        match self.fs.as_str() {
            "FAT12" | "FAT16" | "FAT32" => Some(u32::MAX as u64),
            "HKFS2" => Some((12 + 1024 + 1024 * 1024) * 4096u64),
            _ => None,
        }
    }
    pub fn accepts_copy(&self) -> bool { self.path.is_some() && self.writable }
}
/// Component-aware longest mount match; callers supply normalized absolute paths.
pub fn volume_for_path<'a>(volumes: &'a [Volume], path: &str) -> Option<&'a Volume> {
    volumes.iter().filter(|v| v.path.as_deref().is_some_and(|p| {
        p == "/" || path == p || path.strip_prefix(p).is_some_and(|tail| tail.starts_with('/'))
    })).max_by_key(|v| v.path.as_ref().map_or(0, |p| p.len()))
}
#[cfg(test)]
mod capability_tests {
    use super::*;
    #[test] fn mount_boundaries_and_limits() {
        let root = Volume::new("".into(), usize::MAX, 0, "HKFS2".into(), 0, Some("/".into()), true);
        let fat = Volume::new("fat".into(), 0, 1, "FAT32".into(), 0, Some("/mnt/fat".into()), false);
        let vols = [root, fat];
        assert!(!volume_for_path(&vols, "/mnt/fat/a").unwrap().accepts_copy());
        assert!(volume_for_path(&vols, "/mnt/fat2/a").unwrap().accepts_copy());
        assert_eq!(vols[1].max_file_bytes(), Some(4294967295));
        assert_eq!(vols[0].max_file_bytes(), Some(4299210752));
    }
}
/// True when partition `part` of `disk` is already listed (repeat scans must not add it twice).
pub fn registered(vols: &[Volume], disk: usize, part: usize) -> bool { vols.iter().any(|v| v.disk == disk && v.part == part) }
/// Remove and return the volumes on removed disks.
pub fn drop_disks(vols: &mut Vec<Volume>, removed: &[usize]) -> Vec<Volume> {
    let (gone, keep): (Vec<Volume>, Vec<Volume>) = core::mem::take(vols).into_iter().partition(|v| removed.contains(&v.disk));
    *vols = keep; gone
}
#[cfg(test)]
mod reconcile_tests {
    use super::*;
    fn v(id: &str, disk: usize, part: usize) -> Volume { Volume::new(id.into(), disk, part, "FAT".into(), 1, None, false) }
    #[test] fn repeat_scan_is_detected() { let vs = alloc::vec![v("a", 1, 1)]; assert!(registered(&vs, 1, 1)); assert!(!registered(&vs, 1, 2)); assert!(!registered(&vs, 2, 1)); }
    #[test] fn unplug_drops_only_that_disk() { let mut vs = alloc::vec![v("a", 1, 1), v("b", 2, 1), v("c", 2, 2)]; let g = drop_disks(&mut vs, &[2]); assert_eq!(g.len(), 2); assert_eq!(vs, alloc::vec![v("a", 1, 1)]); }
    #[test] fn replug_keeps_letter() {
        let (_, t) = assign_saved(v("", usize::MAX, 0), alloc::vec![v("a", 1, 1), v("b", 2, 1)], &[]);
        let (_, t2) = assign_saved(v("", usize::MAX, 0), alloc::vec![v("a", 1, 1)], &t); // b unplugged
        let (d, _) = assign_saved(v("", usize::MAX, 0), alloc::vec![v("a", 1, 1), v("b", 3, 1)], &t2); // b back on a new disk index
        assert_eq!(d.iter().find(|x| x.vol.id == "b").unwrap().letter, Some('E'));
    }
}

/// Assign letters with no remembered table (every partition is new).
pub fn assign(system: Volume, others: Vec<Volume>) -> Vec<Drive> { assign_saved(system, others, &[]).0 }

/// Assign letters honouring the remembered `saved` (identity, letter) table, returning the drives
/// and the table to remember next time. Present partitions keep their saved letter; new ones get
/// the lowest letter nobody (present or absent) holds; when none is left, the letter of an absent
/// partition is reused and its reservation dropped. Volumes without identity, or a second volume
/// claiming an identity already seen (cloned disks), get a letter but are never remembered.
pub fn assign_saved(system: Volume, mut others: Vec<Volume>, saved: &[(String, char)]) -> (Vec<Drive>, Vec<(String, char)>) {
    others.sort_by_key(|v| (v.disk, v.part));
    let valid = |l: char| ('D'..='Z').contains(&l);
    let mut table: Vec<(String, char)> = Vec::new();
    for (id, l) in saved { if valid(*l) && !id.is_empty() && !table.iter().any(|(i, x)| i == id || x == l) { table.push((id.clone(), *l)); } }
    let mut letters: Vec<Option<char>> = alloc::vec![None; others.len()];
    let mut seen: Vec<&str> = Vec::new();
    let mut taken: Vec<char> = alloc::vec!['C'];
    let mut remember = alloc::vec![false; others.len()];
    for (i, v) in others.iter().enumerate() {
        if v.id.is_empty() || seen.contains(&v.id.as_str()) { continue; }
        seen.push(&v.id); remember[i] = true;
        if let Some((_, l)) = table.iter().find(|(id, _)| *id == v.id) { letters[i] = Some(*l); taken.push(*l); }
    }
    let present: Vec<String> = others.iter().zip(&remember).filter(|(_, r)| **r).map(|(v, _)| v.id.clone()).collect();
    for i in 0..others.len() {
        if letters[i].is_some() { continue; }
        let free = ('D'..='Z').find(|l| !taken.contains(l) && !table.iter().any(|(_, x)| x == l));
        let l = free.or_else(|| {
            // Reuse the lowest letter held only by an absent partition.
            let mut absent: Vec<char> = table.iter().filter(|(id, x)| !present.contains(id) && !taken.contains(x)).map(|(_, x)| *x).collect();
            absent.sort(); absent.first().copied()
        });
        if let Some(l) = l {
            table.retain(|(_, x)| *x != l);
            taken.push(l); letters[i] = Some(l);
            if remember[i] { table.push((others[i].id.clone(), l)); }
        }
    }
    let mut out = Vec::with_capacity(others.len() + 1);
    out.push(Drive { letter: Some('C'), vol: system });
    for (v, l) in others.into_iter().zip(letters) { out.push(Drive { letter: l, vol: v }); }
    let sys_first = out.remove(0);
    out.sort_by_key(|d| d.letter.map(|c| c as u32).unwrap_or(u32::MAX));
    out.insert(0, sys_first);
    table.sort_by_key(|(_, l)| *l);
    (out, table)
}
/// Remembered table as text: one "X identity" line per letter.
pub fn format_table(t: &[(String, char)]) -> String { let mut s = String::from("# HKOS drive letters v1\n"); for (id, l) in t { s += &format!("{} {}\n", l, id); } s }
/// Parse a remembered table; malformed lines are skipped, at most 64 entries.
pub fn parse_table(text: &str) -> Vec<(String, char)> {
    let mut out = Vec::new();
    for line in text.lines().take(256) {
        let mut it = line.split(' ');
        let (Some(l), Some(id), None) = (it.next(), it.next(), it.next()) else { continue; };
        let mut lc = l.chars();
        let (Some(c), None) = (lc.next(), lc.next()) else { continue; };
        if !('D'..='Z').contains(&c) || id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b':' || b == b'-') { continue; }
        if out.len() < 64 { out.push((String::from(id), c)); }
    }
    out
}
/// Identity of a GPT partition from its unique GUID (None for an all-zero GUID).
pub fn gpt_id(unique: &[u8; 16]) -> String { if unique.iter().all(|&b| b == 0) { String::new() } else { let mut s = String::from("gpt:"); for b in unique { s += &format!("{:02x}", b); } s } }
/// Identity of an MBR partition from the disk signature and its start sector (None without a signature).
pub fn mbr_id(signature: u32, first: u64) -> String { if signature == 0 { String::new() } else { format!("mbr:{:08x}:{}", signature, first) } }
/// "D:\\Users\\a.txt", "d:/Users/a.txt" or "D:" -> HKOS path, using the assigned drives.
/// Returns None for non-drive paths, unknown letters or unreadable volumes.
/// Distinguish an assigned but unmounted drive from a missing drive or path.
pub fn unavailable(path: &str, drives: &[Drive]) -> bool {
    let b = path.as_bytes();
    b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic()
        && drives.iter().any(|d| d.letter == Some((b[0] as char).to_ascii_uppercase()) && d.vol.path.is_none())
}
pub fn translate(path: &str, drives: &[Drive]) -> Option<String> {
    let b = path.as_bytes();
    if b.len() < 2 || b[1] != b':' || !b[0].is_ascii_alphabetic() { return None; }
    let l = (b[0] as char).to_ascii_uppercase();
    let d = drives.iter().find(|d| d.letter == Some(l))?;
    let base = d.vol.path.as_deref()?;
    let rest: String = path[2..].chars().map(|c| if c == '\\' { '/' } else { c }).collect();
    let rest = rest.trim_start_matches('/');
    Some(if rest.is_empty() { String::from(base) } else if base == "/" { format!("/{}", rest) } else { format!("{}/{}", base, rest) })
}
/// Human-readable byte size without rounding small files to sectors.
pub fn bytes_text(b: u64) -> String {
    for (unit, label) in [(1u64<<40,"TiB"),(1<<30,"GiB"),(1<<20,"MiB"),(1<<10,"KiB")] { if b >= unit { return format!("{}.{} {}",b/unit,(b%unit)*10/unit,label); } }
    format!("{} B",b)
}
/// Human-readable size from 512-byte sectors.
pub fn size_text(sectors: u64) -> String {
    bytes_text(sectors.saturating_mul(512))
}
/// Used share in tenths of a percent (0..=1000), for the drive bars.
pub fn used_permille(used: u64, total: u64) -> u32 { if total == 0 { 0 } else { (used.min(total) as u128 * 1000 / total as u128) as u32 } }
/// "X free of Y" caption under a drive bar (byte counts).
pub fn space_text(used: u64, total: u64) -> String { format!("{} free of {}", bytes_text(total.saturating_sub(used)), bytes_text(total)) }
pub fn list_text(drives: &[Drive]) -> String {
    let mut s = String::new();
    for d in drives {
        let l = d.letter.map(|c| format!("{}:", c)).unwrap_or_else(|| String::from("--"));
        let src = if d.vol.disk == usize::MAX { String::from("system") } else { format!("disk {} part {}", d.vol.disk, d.vol.part) };
        let access = match (&d.vol.path, d.vol.writable) { (None, _) => "not mounted", (Some(_), true) => "read/write", (Some(_), false) => "read-only" };
        s += &format!("{:<3} {:<8} {:>10}  {:<17} {:<16} {}\n", l, d.vol.fs, if d.vol.sectors == 0 { String::from("-") } else { size_text(d.vol.sectors) }, src, access, d.vol.path.as_deref().unwrap_or(""));
    }
    if drives.iter().any(|d| d.letter.is_none()) { s += "More than 23 partitions: the rest have no letter but stay reachable by path.\n"; }
    s
}

#[cfg(test)] mod tests {
    #[test] fn unavailable_drive_is_distinct_from_missing_letter() {
        let d = assign(sys(), alloc::vec![v(0, 0, "Unknown", None)]);
        assert!(unavailable("d:/", &d));
        assert!(!unavailable("C:/missing", &d));
        assert!(!unavailable("Z:/", &d));
        assert!(!unavailable("/home", &d));
    }
    #[test] fn exact_small_sizes() { assert_eq!(super::bytes_text(0), "0 B"); assert_eq!(super::bytes_text(17), "17 B"); assert_eq!(super::bytes_text(1536), "1.5 KiB"); }
    #[test] fn usage_bar_share() {
        assert_eq!(super::used_permille(1, 4), 250); assert_eq!(super::used_permille(5, 4), 1000); assert_eq!(super::used_permille(0, 0), 0);
        assert_eq!(super::space_text(1 << 30, 4 << 30), "3.0 GiB free of 4.0 GiB");
    }
    use super::*;
    fn v(disk: usize, part: usize, fs: &str, path: Option<&str>) -> Volume { Volume::new(format!("gpt:{}{}", disk, part), disk, part, fs.into(), 2048, path.map(String::from), false) }
    fn sys() -> Volume { Volume::new(String::new(), usize::MAX, 0, "HKFS2".into(), 0, Some("/".into()), true) }
    #[test] fn system_is_c_and_others_follow_disk_order_for_every_format() {
        let d = assign(sys(), alloc::vec![v(1, 2, "ext4", Some("/mnt/disk1p2")), v(0, 1, "NTFS", Some("/mnt/disk0p1")), v(1, 1, "Unknown", None), v(0, 3, "XFS", Some("/mnt/disk0p3"))]);
        let l: Vec<(Option<char>, &str)> = d.iter().map(|d| (d.letter, d.vol.fs.as_str())).collect();
        assert_eq!(l, [(Some('C'), "HKFS2"), (Some('D'), "NTFS"), (Some('E'), "XFS"), (Some('F'), "Unknown"), (Some('G'), "ext4")]);
    }
    #[test] fn letters_run_out_after_z() {
        let many = (0..30).map(|i| v(0, i, "FAT", None)).collect();
        let d = assign(sys(), many);
        assert_eq!(d.iter().filter(|d| d.letter.is_some()).count(), 24); // C..Z
        assert_eq!(d.last().unwrap().letter, None);
    }
    #[test] fn windows_style_paths_translate() {
        let d = assign(sys(), alloc::vec![v(0, 1, "NTFS", Some("/mnt/disk0p1")), v(0, 2, "Unknown", None)]);
        assert_eq!(translate("D:\\Users\\a.txt", &d).as_deref(), Some("/mnt/disk0p1/Users/a.txt"));
        assert_eq!(translate("d:", &d).as_deref(), Some("/mnt/disk0p1"));
        assert_eq!(translate("C:/home/user", &d).as_deref(), Some("/home/user"));
        assert_eq!(translate("E:\\x", &d), None, "unreadable volume");
        assert_eq!(translate("Z:\\x", &d), None); assert_eq!(translate("/home", &d), None);
    }
    fn idv(id: &str, disk: usize) -> Volume { let mut x = v(disk, 1, "NTFS", Some("/mnt/x")); x.id = id.into(); x }
    fn letter(d: &[Drive], id: &str) -> Option<char> { d.iter().find(|d| d.vol.id == id).and_then(|d| d.letter) }
    #[test] fn letters_survive_a_new_disk_added_before_them() {
        let (_, t) = assign_saved(sys(), alloc::vec![idv("gpt:aa", 0), idv("gpt:bb", 1)], &[]);
        assert_eq!(t, [("gpt:aa".into(), 'D'), ("gpt:bb".into(), 'E')]);
        // New disk appears first in order; old partitions keep D: and E:, new one gets F:.
        let (d, t2) = assign_saved(sys(), alloc::vec![idv("gpt:new", 0), idv("gpt:aa", 1), idv("gpt:bb", 2)], &t);
        assert_eq!((letter(&d, "gpt:aa"), letter(&d, "gpt:bb"), letter(&d, "gpt:new")), (Some('D'), Some('E'), Some('F')));
        assert_eq!(t2.len(), 3);
    }
    #[test] fn moved_disk_keeps_letter_and_absent_disk_keeps_reservation() {
        let saved = alloc::vec![("gpt:aa".into(), 'D'), ("gpt:bb".into(), 'E')];
        let (d, t) = assign_saved(sys(), alloc::vec![idv("gpt:bb", 0), idv("gpt:cc", 1)], &saved);
        assert_eq!(letter(&d, "gpt:bb"), Some('E'));
        assert_eq!(letter(&d, "gpt:cc"), Some('F'), "D: stays reserved for the unplugged disk");
        assert!(t.contains(&("gpt:aa".into(), 'D')));
    }
    #[test] fn reboot_with_same_disks_is_stable_and_table_round_trips() {
        let vols = alloc::vec![idv("gpt:aa", 0), idv("mbr:1234abcd:2048", 1)];
        let (_, t) = assign_saved(sys(), vols.clone(), &[]);
        let back = parse_table(&format_table(&t));
        assert_eq!(back, t);
        let (_, t2) = assign_saved(sys(), vols, &back); assert_eq!(t2, t);
    }
    #[test] fn absent_letters_are_reused_only_when_none_left() {
        let saved: Vec<(String, char)> = ('D'..='Z').map(|c| (format!("gpt:{}", c), c)).collect();
        let (d, t) = assign_saved(sys(), alloc::vec![idv("gpt:fresh", 0)], &saved);
        assert_eq!(letter(&d, "gpt:fresh"), Some('D'));
        assert!(!t.iter().any(|(id, _)| id == "gpt:D")); assert_eq!(t.len(), 23);
    }
    #[test] fn clones_and_unidentified_volumes_are_not_remembered() {
        let mut anon = v(2, 1, "FAT", None); anon.id = String::new();
        let (d, t) = assign_saved(sys(), alloc::vec![idv("gpt:aa", 0), idv("gpt:aa", 1), anon], &[]);
        assert_eq!(d.iter().filter(|d| d.letter.is_some()).count(), 4);
        assert_eq!(t, [("gpt:aa".into(), 'D')]);
    }
    #[test] fn malformed_tables_are_ignored() {
        assert_eq!(parse_table("C gpt:x\nD \nE gpt:ok\nF bad id\nGG gpt:y\nH gpt:../\n"), [("gpt:ok".into(), 'E')]);
        let (_, t) = assign_saved(sys(), alloc::vec![idv("gpt:aa", 0)], &[("gpt:aa".into(), 'C'), ("gpt:zz".into(), 'E'), ("gpt:yy".into(), 'E')]);
        assert_eq!(t, [("gpt:aa".into(), 'D'), ("gpt:zz".into(), 'E')]);
        assert_eq!(gpt_id(&[0; 16]), ""); assert_eq!(mbr_id(0, 63), "");
    }
}
