// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Bounded, read-only ISO 9660 reader with Joliet and Rock Ridge support.
//!
//! The reader parses volume descriptors, recursive directory trees, multi-extent
//! files and the Rock Ridge SUSP/RRIP fields needed for POSIX names, modes,
//! ownership, timestamps, symbolic links and directory relocation. File data is
//! described by logical extents and is never loaded into memory by this module.
use crate::foreignfs::Source;
use alloc::{collections::BTreeSet, format, string::String, vec, vec::Vec};

/// Maximum recursive directory depth accepted by the reader.
pub const MAX_DEPTH: usize = 64;
/// Maximum directory data length in bytes.
pub const MAX_DIR_BYTES: usize = 4 * 1024 * 1024;
/// Maximum total number of entries (files, directories and symlinks).
pub const MAX_ENTRIES: usize = 16_384;
/// Maximum number of extents in one multi-extent file.
pub const MAX_FILE_EXTENTS: usize = 512;
/// Maximum number of volume descriptors scanned after sector 16.
const MAX_DESCRIPTORS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IsoError {
    NotIso,
    Invalid,
    Unsupported,
    TooLarge,
    Io,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent {
    pub lba: u32,
    pub bytes: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IsoNode {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub extents: Vec<Extent>,
    /// POSIX mode bits when Rock Ridge provides them, otherwise synthesized.
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    pub mtime: u64,
    pub symlink: Option<String>,
    pub children: Vec<IsoNode>,
}

#[derive(Clone, Debug)]
pub struct IsoVolume {
    pub volume_id: String,
    /// Stable identity derived from the volume descriptors (`iso:<hex>`).
    pub identity: String,
    /// True when the mounted tree uses a Joliet supplementary descriptor.
    pub joliet: bool,
    /// True when the mounted tree uses Rock Ridge SUSP/RRIP names/metadata.
    pub rock_ridge: bool,
    /// True when a valid Joliet supplementary descriptor is present.
    pub joliet_present: bool,
    pub logical_block_size: u32,
    pub volume_blocks: u32,
    /// Volume capacity in bytes (from volume space size, or source size for legacy images).
    pub capacity_bytes: u64,
    pub root: IsoNode,
    pub file_count: usize,
    pub dir_count: usize,
    pub used_bytes: u64,
}

struct Parser<'a, S: Source> {
    s: &'a mut S,
    lbs: u64,
    source_len: u64,
    capacity_bytes: u64,
    joliet: bool,
    rock_ridge: bool,
    su_skip: usize,
    entries: usize,
    total_extents: usize,
}

#[inline]
fn u16le(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}
#[inline]
fn u32le(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

fn decode_ascii_id(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .trim_end_matches(|c| c == ' ' || c == '\0')
        .chars()
        .filter(|c| !c.is_control())
        .collect()
}

fn decode_utf16be(bytes: &[u8]) -> String {
    let units = bytes.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]]));
    let mut s = String::new();
    for c in core::char::decode_utf16(units) {
        s.push(c.unwrap_or(core::char::REPLACEMENT_CHARACTER));
    }
    s.trim_end_matches(|c| c == ' ' || c == '\0').into()
}

fn strip_version(name: &str) -> String {
    let mut s = name.split(';').next().unwrap_or(name);
    if let Some(rest) = s.strip_suffix('.') {
        s = rest;
    }
    String::from(s)
}

fn decode_iso_name(raw: &[u8], joliet: bool) -> String {
    let decoded = if joliet { decode_utf16be(raw) } else { String::from_utf8_lossy(raw).into_owned() };
    strip_version(decoded.trim_end_matches('\0'))
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains('/') && !name.contains('\0')
}

fn jalali_days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn iso_time_unix(year: i64, month: i64, day: i64, hour: i64, min: i64, sec: i64, tz_quarters: i8) -> Option<u64> {
    if !(1900..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day)
        || !(0..=23).contains(&hour) || !(0..=59).contains(&min) || !(0..=60).contains(&sec) {
        return None;
    }
    let days = jalali_days_from_civil(year, month, day);
    let unix = days.checked_mul(86_400)?.checked_add(hour * 3_600 + min * 60 + sec)?
        .checked_sub(tz_quarters as i64 * 900)?;
    if unix < 0 { Some(0) } else { Some(unix as u64) }
}

fn parse_short_time(b: &[u8]) -> Option<u64> {
    if b.len() < 7 { return None; }
    if b[1] == 0 && b[2] == 0 && b[3] == 0 && b[4] == 0 && b[5] == 0 { return Some(0); }
    iso_time_unix(1900 + b[0] as i64, b[1] as i64, b[2] as i64, b[3] as i64, b[4] as i64, b[5] as i64, b[6] as i8)
}

fn parse_long_time(b: &[u8]) -> Option<u64> {
    if b.len() < 17 { return None; }
    let digits = |off: usize, n: usize| -> Option<i64> {
        let s = core::str::from_utf8(&b[off..off + n]).ok()?;
        if !s.bytes().all(|c| c.is_ascii_digit()) { return None; }
        s.parse::<i64>().ok()
    };
    let year = digits(0, 4)?;
    let month = digits(4, 2)?;
    let day = digits(6, 2)?;
    let hour = digits(8, 2)?;
    let min = digits(10, 2)?;
    let sec = digits(12, 2)?;
    iso_time_unix(year, month, day, hour, min, sec, b[16] as i8)
}

fn is_joliet_escape(esc: &[u8]) -> bool {
    esc == b"%/@" || esc == b"%/C" || esc == b"%/E"
}

fn parse_root_record(desc: &[u8]) -> Result<(u32, u32), IsoError> {
    if desc.len() < 190 { return Err(IsoError::Invalid); }
    let rec = &desc[156..190];
    if rec[0] != 34 || rec[32] != 1 || rec[33] != 0 { return Err(IsoError::Invalid); }
    let lba = u32le(rec, 2).ok_or(IsoError::Invalid)?;
    let len = u32le(rec, 10).ok_or(IsoError::Invalid)?;
    if lba == 0 || len == 0 { return Err(IsoError::Invalid); }
    Ok((lba, len))
}

fn read_volume_descriptors<S: Source>(s: &mut S) -> Result<(Vec<u8>, Option<Vec<u8>>), IsoError> {
    let mut pvd: Option<Vec<u8>> = None;
    let mut joliet: Option<Vec<u8>> = None;
    let mut any = false;
    for i in 0..MAX_DESCRIPTORS {
        let off = (16 + i as u64).checked_mul(2048).ok_or(IsoError::Invalid)?;
        let end = off.checked_add(2048).ok_or(IsoError::Invalid)?;
        if end > s.len() {
            if i == 0 { return Err(IsoError::NotIso); }
            break;
        }
        let mut sec = vec![0u8; 2048];
        if !s.read_at(off, &mut sec) {
            if i == 0 { return Err(IsoError::NotIso); }
            break;
        }
        if &sec[1..6] != b"CD001" {
            if i == 0 { return Err(IsoError::NotIso); }
            break;
        }
        any = true;
        if sec[6] != 1 {
            if i == 0 { return Err(IsoError::Invalid); }
            continue;
        }
        match sec[0] {
            1 => {
                if pvd.is_none() { pvd = Some(sec); }
            }
            2 => {
                if is_joliet_escape(&sec[88..91]) && joliet.is_none() && parse_root_record(&sec).is_ok() {
                    joliet = Some(sec);
                }
            }
            255 => break,
            _ => {}
        }
    }
    if !any { return Err(IsoError::NotIso); }
    let pvd = pvd.ok_or(IsoError::NotIso)?;
    Ok((pvd, joliet))
}

fn detect_rr<S: Source>(s: &mut S, lbs: u64, root_lba: u32, root_len: u32) -> Result<(bool, usize), IsoError> {
    let want = (root_len as usize).min(lbs as usize).min(MAX_DIR_BYTES);
    if want < 34 { return Ok((false, 0)); }
    let off = (root_lba as u64).checked_mul(lbs).ok_or(IsoError::Invalid)?;
    let end = off.checked_add(want as u64).ok_or(IsoError::Invalid)?;
    if end > s.len() { return Err(IsoError::Io); }
    let mut buf = vec![0u8; want];
    if !s.read_at(off, &mut buf) { return Err(IsoError::Io); }
    let rlen = buf[0] as usize;
    if rlen < 34 || rlen > buf.len() { return Ok((false, 0)); }
    let rec = &buf[..rlen];
    let dr = parse_dir_record(rec)?;
    let su = dr.su;
    let mut pos = 0usize;
    while pos + 4 <= su.len() {
        let sig = &su[pos..pos + 2];
        let len = su[pos + 2] as usize;
        if len < 4 || pos + len > su.len() {
            if su[pos..].iter().all(|&b| b == 0) { break; }
            return Ok((false, 0));
        }
        let e = &su[pos..pos + len];
        if sig == b"SP" && len >= 7 && e[4] == 0xBE && e[5] == 0xEF {
            return Ok((true, e[6] as usize));
        }
        if sig == b"PX" && (len == 36 || len == 44) && e[3] == 1 {
            return Ok((true, 0));
        }
        if sig == b"ST" { break; }
        pos += len;
    }
    Ok((false, 0))
}

struct DirRecord<'a> {
    extent_lba: u32,
    data_len: u32,
    flags: u8,
    recording_time: [u8; 7],
    name: &'a [u8],
    su: &'a [u8],
}

fn parse_dir_record(rec: &[u8]) -> Result<DirRecord<'_>, IsoError> {
    if rec.len() < 34 || rec[0] as usize > rec.len() { return Err(IsoError::Invalid); }
    let name_len = rec[32] as usize;
    if name_len == 0 || 33 + name_len > rec.len() { return Err(IsoError::Invalid); }
    let ext_attr_len = rec[1] as usize;
    if ext_attr_len != 0 { return Err(IsoError::Unsupported); }
    let extent_lba = u32le(rec, 2).ok_or(IsoError::Invalid)?;
    let data_len = u32le(rec, 10).ok_or(IsoError::Invalid)?;
    let flags = rec[25];
    let mut recording_time = [0u8; 7];
    recording_time.copy_from_slice(&rec[18..25]);
    let name = &rec[33..33 + name_len];
    let pad = if name_len % 2 == 0 { 1 } else { 0 };
    let su_start = 33 + name_len + pad;
    if su_start > rec.len() { return Err(IsoError::Invalid); }
    Ok(DirRecord { extent_lba, data_len, flags, recording_time, name, su: &rec[su_start..] })
}

#[derive(Default, Clone)]
struct RrMeta {
    name: Option<String>,
    mode: Option<u32>,
    uid: Option<u32>,
    gid: Option<u32>,
    mtime: Option<u64>,
    symlink: Option<String>,
    sl_cont: bool,
    cl: Option<u32>,
    re: bool,
    nm: Vec<u8>,
    nm_seen: bool,
    nm_override: Option<String>,
    sp_skip: Option<usize>,
}

impl RrMeta {
    fn finish_name(&mut self) {
        if let Some(n) = self.nm_override.take() {
            self.name = Some(n);
        } else if self.nm_seen {
            self.name = Some(String::from_utf8_lossy(&self.nm).into_owned());
        }
    }
    fn merge_missing(&mut self, other: &RrMeta) {
        if self.name.is_none() { self.name = other.name.clone(); }
        if self.mode.is_none() { self.mode = other.mode; }
        if self.uid.is_none() { self.uid = other.uid; }
        if self.gid.is_none() { self.gid = other.gid; }
        if self.mtime.is_none() { self.mtime = other.mtime; }
        if self.symlink.is_none() { self.symlink = other.symlink.clone(); }
        if self.cl.is_none() { self.cl = other.cl; }
        self.re |= other.re;
    }
}

fn parse_sl_entry(e: &[u8], meta: &mut RrMeta) -> Result<(), IsoError> {
    if e.len() < 5 { return Err(IsoError::Invalid); }
    let comps = &e[5..];
    let mut p = 0usize;
    while p + 2 <= comps.len() {
        let flags = comps[p];
        let len = comps[p + 1] as usize;
        p += 2;
        if p + len > comps.len() { return Err(IsoError::Invalid); }
        let data = &comps[p..p + len];
        p += len;
        if flags & 0x08 != 0 || flags & 0x10 != 0 {
            meta.symlink = Some(String::from("/"));
            meta.sl_cont = flags & 0x01 != 0;
            continue;
        }
        let text = if flags & 0x02 != 0 {
            String::from(".")
        } else if flags & 0x04 != 0 {
            String::from("..")
        } else {
            String::from_utf8_lossy(data).into_owned()
        };
        if text.is_empty() { continue; }
        match &mut meta.symlink {
            None => meta.symlink = Some(text),
            Some(cur) => {
                if meta.sl_cont {
                    cur.push_str(&text);
                } else {
                    if !cur.ends_with('/') { cur.push('/'); }
                    cur.push_str(&text);
                }
            }
        }
        meta.sl_cont = flags & 0x01 != 0;
    }
    Ok(())
}

fn parse_tf_entry(e: &[u8], meta: &mut RrMeta) -> Result<(), IsoError> {
    if e.len() < 5 { return Err(IsoError::Invalid); }
    let flags = e[4];
    let long = flags & 0x80 != 0;
    let width = if long { 17 } else { 7 };
    let mut pos = 5usize;
    let mut best: Option<(u8, u64)> = None;
    for bit in 0..7usize {
        if flags & (1 << bit) == 0 { continue; }
        if pos + width > e.len() { return Err(IsoError::Invalid); }
        let ts = if long { parse_long_time(&e[pos..pos + width]) } else { parse_short_time(&e[pos..pos + width]) };
        pos += width;
        if let Some(ts) = ts {
            // Prefer modify, then creation, effective, and access times.
            let rank = match bit { 1 => 0u8, 0 => 1, 6 => 2, 2 => 3, _ => 4 };
            if best.is_none_or(|(r, _)| rank < r) {
                best = Some((rank, ts));
            }
        }
    }
    if let Some((_, ts)) = best { meta.mtime = Some(ts); }
    Ok(())
}

fn parse_rr_entries<S: Source>(
    s: &mut S,
    lbs: u64,
    source_len: u64,
    capacity_bytes: u64,
    su: &[u8],
    meta: &mut RrMeta,
    depth: usize,
) -> Result<(), IsoError> {
    let mut pos = 0usize;
    while pos + 4 <= su.len() {
        let sig = &su[pos..pos + 2];
        let len = su[pos + 2] as usize;
        if len < 4 || pos + len > su.len() {
            if su[pos..].iter().all(|&b| b == 0) { break; }
            return Err(IsoError::Invalid);
        }
        let e = &su[pos..pos + len];
        pos += len;
        if sig == b"ST" { break; }
        match sig {
            b"SP" => {
                if len >= 7 && e[4] == 0xBE && e[5] == 0xEF { meta.sp_skip = Some(e[6] as usize); }
            }
            b"NM" => {
                if len < 5 { return Err(IsoError::Invalid); }
                let flags = e[4];
                meta.nm_seen = true;
                if flags & 0x02 != 0 {
                    meta.nm_override = Some(String::from("."));
                } else if flags & 0x04 != 0 {
                    meta.nm_override = Some(String::from(".."));
                } else {
                    meta.nm.extend_from_slice(&e[5..]);
                }
            }
            b"PX" => {
                if len < 36 { return Err(IsoError::Invalid); }
                meta.mode = Some(u32le(e, 4).ok_or(IsoError::Invalid)?);
                meta.uid = Some(u32le(e, 20).ok_or(IsoError::Invalid)?);
                meta.gid = Some(u32le(e, 28).ok_or(IsoError::Invalid)?);
            }
            b"SL" => parse_sl_entry(e, meta)?,
            b"TF" => parse_tf_entry(e, meta)?,
            b"CL" => {
                if len < 12 { return Err(IsoError::Invalid); }
                meta.cl = Some(u32le(e, 4).ok_or(IsoError::Invalid)?);
            }
            b"PL" => {
                if len < 12 { return Err(IsoError::Invalid); }
            }
            b"RE" => meta.re = true,
            b"CE" => {
                if len < 28 { return Err(IsoError::Invalid); }
                if depth >= 4 { return Err(IsoError::TooLarge); }
                let loc = u32le(e, 4).ok_or(IsoError::Invalid)? as u64;
                let coff = u32le(e, 12).ok_or(IsoError::Invalid)? as u64;
                let clen = u32le(e, 20).ok_or(IsoError::Invalid)? as usize;
                if clen == 0 { continue; }
                if clen > 65_536 { return Err(IsoError::TooLarge); }
                let off = loc.checked_mul(lbs).and_then(|v| v.checked_add(coff)).ok_or(IsoError::Invalid)?;
                let end = off.checked_add(clen as u64).ok_or(IsoError::Invalid)?;
                if end > source_len || (capacity_bytes > 0 && end > capacity_bytes) { return Err(IsoError::Invalid); }
                let mut buf = vec![0u8; clen];
                if !s.read_at(off, &mut buf) { return Err(IsoError::Io); }
                parse_rr_entries(s, lbs, source_len, capacity_bytes, &buf, meta, depth + 1)?;
            }
            _ => {}
        }
    }
    if pos < su.len() && !su[pos..].iter().all(|&b| b == 0) {
        return Err(IsoError::Invalid);
    }
    Ok(())
}

impl<'a, S: Source> Parser<'a, S> {
    fn ensure_range(&self, lba: u32, len: u32) -> Result<u64, IsoError> {
        if len == 0 { return Ok(0); }
        let off = (lba as u64).checked_mul(self.lbs).ok_or(IsoError::Invalid)?;
        let end = off.checked_add(len as u64).ok_or(IsoError::Invalid)?;
        if end > self.source_len || (self.capacity_bytes > 0 && end > self.capacity_bytes) {
            return Err(IsoError::Invalid);
        }
        Ok(off)
    }

    fn read_dir_data(&mut self, lba: u32, len: u32) -> Result<Vec<u8>, IsoError> {
        if len == 0 || len as usize > MAX_DIR_BYTES { return Err(IsoError::TooLarge); }
        let off = self.ensure_range(lba, len)?;
        let mut buf = vec![0u8; len as usize];
        if !self.s.read_at(off, &mut buf) { return Err(IsoError::Io); }
        Ok(buf)
    }

    fn dir_len_at(&mut self, lba: u32) -> Result<u32, IsoError> {
        let off = self.ensure_range(lba, 34)?;
        let mut buf = [0u8; 34];
        if !self.s.read_at(off, &mut buf) { return Err(IsoError::Io); }
        if buf[0] as usize > 34 || buf[0] < 34 { return Err(IsoError::Invalid); }
        let len = u32le(&buf, 10).ok_or(IsoError::Invalid)?;
        if len == 0 || len as usize > MAX_DIR_BYTES { return Err(IsoError::TooLarge); }
        Ok(len)
    }

    fn parse_rr(&mut self, su: &[u8], meta: &mut RrMeta) -> Result<(), IsoError> {
        let skip = self.su_skip.min(su.len());
        parse_rr_entries(self.s, self.lbs, self.source_len, self.capacity_bytes, &su[skip..], meta, 0)
    }

    fn decoded_name(&self, raw: &[u8], meta: &RrMeta) -> String {
        if let Some(name) = &meta.name {
            if !name.is_empty() { return name.clone(); }
        }
        decode_iso_name(raw, self.joliet)
    }

    fn make_file_node(&mut self, raw: &[u8], meta: &RrMeta, rec_time: [u8; 7], extents: Vec<Extent>, total: u64) -> Result<IsoNode, IsoError> {
        let name = self.decoded_name(raw, meta);
        if !valid_name(&name) { return Err(IsoError::Invalid); }
        let mtime = meta.mtime.or_else(|| parse_short_time(&rec_time)).unwrap_or(0);
        let uid = meta.uid.unwrap_or(0);
        let gid = meta.gid.unwrap_or(0);
        if let Some(target) = &meta.symlink {
            if target.is_empty() || target.len() > 4095 || target.contains('\0') { return Err(IsoError::Invalid); }
            return Ok(IsoNode {
                name, is_dir: false, size: target.len() as u64, extents: Vec::new(),
                mode: meta.mode.unwrap_or(0o120777), uid, gid, mtime,
                symlink: Some(target.clone()), children: Vec::new(),
            });
        }
        Ok(IsoNode {
            name, is_dir: false, size: total, extents,
            mode: meta.mode.unwrap_or(0o100444), uid, gid, mtime,
            symlink: None, children: Vec::new(),
        })
    }

    fn push_node(&mut self, out: &mut Vec<IsoNode>, names: &mut BTreeSet<String>, node: IsoNode) -> Result<(), IsoError> {
        self.entries = self.entries.checked_add(1).ok_or(IsoError::TooLarge)?;
        if self.entries > MAX_ENTRIES { return Err(IsoError::TooLarge); }
        if !names.insert(node.name.clone()) { return Err(IsoError::Invalid); }
        out.push(node);
        Ok(())
    }

    fn directory(&mut self, lba: u32, len: u32, depth: usize, active: &mut BTreeSet<u32>) -> Result<(Vec<IsoNode>, bool), IsoError> {
        if depth > MAX_DEPTH { return Err(IsoError::TooLarge); }
        if !active.insert(lba) { return Err(IsoError::Invalid); }
        let data = self.read_dir_data(lba, len)?;
        let lbs = self.lbs as usize;
        let mut out = Vec::new();
        let mut names = BTreeSet::new();
        let mut pending: Option<PendingFile> = None;
        let mut had_re = false;
        let mut off = 0usize;
        while off < data.len() {
            let rlen = data[off] as usize;
            if rlen == 0 {
                let next = ((off / lbs) + 1) * lbs;
                if next <= off || next >= data.len() { break; }
                off = next;
                continue;
            }
            if rlen < 34 || off + rlen > data.len() {
                active.remove(&lba);
                return Err(IsoError::Invalid);
            }
            let rec = &data[off..off + rlen];
            off += rlen;
            let dr = parse_dir_record(rec)?;
            let raw = dr.name;
            let is_dot = raw.len() == 1 && (raw[0] == 0 || raw[0] == 1);
            if is_dot {
                if pending.is_some() { active.remove(&lba); return Err(IsoError::Invalid); }
                continue;
            }
            let mut meta = RrMeta::default();
            if self.rock_ridge {
                self.parse_rr(dr.su, &mut meta)?;
                meta.finish_name();
                if meta.re {
                    if pending.is_some() { active.remove(&lba); return Err(IsoError::Invalid); }
                    had_re = true;
                    continue;
                }
            }
            let is_dir = dr.flags & 0x02 != 0;
            let multi = dr.flags & 0x80 != 0;
            if is_dir {
                if multi || pending.is_some() { active.remove(&lba); return Err(IsoError::Invalid); }
                let name = self.decoded_name(raw, &meta);
                if !valid_name(&name) { active.remove(&lba); return Err(IsoError::Invalid); }
                let child_lba = if self.rock_ridge { meta.cl.unwrap_or(dr.extent_lba) } else { dr.extent_lba };
                let child_len = if dr.data_len != 0 { dr.data_len } else if self.rock_ridge { self.dir_len_at(child_lba)? } else { return Err(IsoError::Invalid) };
                let (children, child_re) = self.directory(child_lba, child_len, depth + 1, active)?;
                if self.rock_ridge && child_re && children.is_empty() && name.eq_ignore_ascii_case("RR_MOVED") {
                    continue;
                }
                let mtime = meta.mtime.or_else(|| parse_short_time(&dr.recording_time)).unwrap_or(0);
                let node = IsoNode {
                    name, is_dir: true, size: 0, extents: Vec::new(),
                    mode: meta.mode.unwrap_or(0o040555), uid: meta.uid.unwrap_or(0), gid: meta.gid.unwrap_or(0),
                    mtime, symlink: None, children,
                };
                self.push_node(&mut out, &mut names, node)?;
            } else if multi {
                if let Some(p) = &mut pending {
                    if p.raw_name != raw { active.remove(&lba); return Err(IsoError::Invalid); }
                    p.append(self, dr.extent_lba, dr.data_len)?;
                    p.meta.merge_missing(&meta);
                    if meta.name.is_some() { p.meta.name = meta.name.clone(); }
                } else {
                    pending = Some(PendingFile::new(self, raw, &meta, dr.recording_time, dr.extent_lba, dr.data_len)?);
                }
            } else {
                let (raw_name, final_meta, rec_time, extents, total) = if let Some(mut p) = pending.take() {
                    if p.raw_name != raw { active.remove(&lba); return Err(IsoError::Invalid); }
                    p.append(self, dr.extent_lba, dr.data_len)?;
                    p.meta.merge_missing(&meta);
                    if meta.name.is_some() { p.meta.name = meta.name.clone(); }
                    let total = p.total;
                    (p.raw_name, p.meta, p.rec_time, p.extents, total)
                } else {
                    let mut extents = Vec::new();
                    let total = dr.data_len as u64;
                    if dr.data_len != 0 {
                        self.ensure_range(dr.extent_lba, dr.data_len)?;
                        extents.push(Extent { lba: dr.extent_lba, bytes: dr.data_len });
                    }
                    (raw.to_vec(), meta, dr.recording_time, extents, total)
                };
                if let Some(err) = self.check_file_size(total) { active.remove(&lba); return Err(err); }
                let node = self.make_file_node(&raw_name, &final_meta, rec_time, extents, total)?;
                self.push_node(&mut out, &mut names, node)?;
            }
            if self.entries > MAX_ENTRIES { active.remove(&lba); return Err(IsoError::TooLarge); }
        }
        if pending.is_some() {
            active.remove(&lba);
            return Err(IsoError::Invalid);
        }
        active.remove(&lba);
        Ok((out, had_re))
    }

    fn check_file_size(&self, total: u64) -> Option<IsoError> {
        let limit = if self.capacity_bytes > 0 { self.capacity_bytes } else { self.source_len };
        if total > limit || total > usize::MAX as u64 { Some(IsoError::TooLarge) } else { None }
    }
}

struct PendingFile {
    raw_name: Vec<u8>,
    meta: RrMeta,
    rec_time: [u8; 7],
    extents: Vec<Extent>,
    total: u64,
}

impl PendingFile {
    fn new<S: Source>(p: &mut Parser<'_, S>, raw: &[u8], meta: &RrMeta, rec_time: [u8; 7], lba: u32, bytes: u32) -> Result<Self, IsoError> {
        let mut file = PendingFile { raw_name: raw.to_vec(), meta: meta.clone(), rec_time, extents: Vec::new(), total: 0 };
        file.append(p, lba, bytes)?;
        Ok(file)
    }
    fn append<S: Source>(&mut self, p: &mut Parser<'_, S>, lba: u32, bytes: u32) -> Result<(), IsoError> {
        if bytes != 0 {
            if self.extents.len() >= MAX_FILE_EXTENTS || p.total_extents >= MAX_ENTRIES * 4 { return Err(IsoError::TooLarge); }
            p.ensure_range(lba, bytes)?;
            self.extents.push(Extent { lba, bytes });
            p.total_extents += 1;
            self.total = self.total.checked_add(bytes as u64).ok_or(IsoError::TooLarge)?;
        }
        if let Some(err) = p.check_file_size(self.total) { return Err(err); }
        Ok(())
    }
}

fn count_tree(node: &IsoNode, files: &mut usize, dirs: &mut usize, used: &mut u64) {
    if node.is_dir {
        *dirs += 1;
        for c in &node.children { count_tree(c, files, dirs, used); }
    } else {
        *files += 1;
        if node.symlink.is_none() { *used = used.saturating_add(node.size); }
    }
}

fn fnv1a(bytes: &[u8], hash: &mut u64) {
    for b in bytes {
        *hash ^= *b as u64;
        *hash = hash.wrapping_mul(0x100000001b3);
    }
}

/// Parse volume descriptors and the full recursive directory tree.
pub fn read_volume<S: Source>(s: &mut S) -> Result<IsoVolume, IsoError> {
    let source_len = s.len();
    if source_len < 16 * 2048 + 2048 { return Err(IsoError::NotIso); }
    let (pvd, joliet_svd) = read_volume_descriptors(s)?;
    if pvd.get(0) != Some(&1) || pvd.get(1..6) != Some(b"CD001") || pvd.get(6) != Some(&1) {
        return Err(IsoError::NotIso);
    }
    let lbs = u16le(&pvd, 128).ok_or(IsoError::Invalid)? as u64;
    if !matches!(lbs, 512 | 1024 | 2048 | 4096) { return Err(IsoError::Unsupported); }
    let volume_blocks = u32le(&pvd, 80).ok_or(IsoError::Invalid)?;
    let capacity_bytes = if volume_blocks != 0 {
        let total = (volume_blocks as u64).checked_mul(lbs).ok_or(IsoError::Invalid)?;
        if total > source_len { return Err(IsoError::Invalid); }
        total
    } else {
        source_len
    };
    let (root_lba, root_len) = parse_root_record(&pvd)?;
    let (rr_present, su_skip) = detect_rr(s, lbs, root_lba, root_len)?;
    let joliet_present = joliet_svd.is_some();
    let (use_joliet, use_rr, active_desc) = if rr_present {
        (false, true, None)
    } else if let Some(svd) = &joliet_svd {
        (true, false, Some(svd.clone()))
    } else {
        (false, false, None)
    };
    if let Some(svd) = &active_desc {
        let svd_lbs = u16le(svd, 128).ok_or(IsoError::Invalid)? as u64;
        if svd_lbs != 0 && svd_lbs != lbs { return Err(IsoError::Invalid); }
    }
    let (tree_root_lba, tree_root_len) = if let Some(svd) = &active_desc { parse_root_record(svd)? } else { (root_lba, root_len) };
    let volume_id = match &active_desc {
        Some(svd) if use_joliet => decode_utf16be(&svd[40..72]),
        _ => decode_ascii_id(&pvd[40..72]),
    };
    let mut parser = Parser {
        s, lbs, source_len, capacity_bytes,
        joliet: use_joliet, rock_ridge: use_rr, su_skip, entries: 0, total_extents: 0,
    };
    let mut active = BTreeSet::new();
    let (children, _) = parser.directory(tree_root_lba, tree_root_len, 0, &mut active)?;
    let root = IsoNode {
        name: String::from("/"), is_dir: true, size: 0, extents: Vec::new(),
        mode: 0o040555, uid: 0, gid: 0, mtime: 0, symlink: None, children,
    };
    let mut hash = 0xcbf29ce484222325u64;
    fnv1a(&pvd, &mut hash);
    if let Some(svd) = &joliet_svd { fnv1a(svd, &mut hash); }
    let identity = format!("iso:{:016x}", hash);
    let mut files = 0usize;
    let mut dirs = 0usize;
    let mut used = 0u64;
    count_tree(&root, &mut files, &mut dirs, &mut used);
    Ok(IsoVolume {
        volume_id, identity, joliet: use_joliet, rock_ridge: use_rr,
        joliet_present, logical_block_size: lbs as u32, volume_blocks,
        capacity_bytes, root, file_count: files, dir_count: dirs, used_bytes: used,
    })
}

/// Cheap whole-volume probe: accepts any source with a valid ISO 9660 PVD at sector 16.
pub fn probe<S: Source>(s: &mut S) -> bool {
    let off = 16u64 * 2048;
    if off.checked_add(2048).is_none_or(|end| end > s.len()) { return false; }
    let mut sec = [0u8; 2048];
    if !s.read_at(off, &mut sec) { return false; }
    sec[0] == 1 && &sec[1..6] == b"CD001" && sec[6] == 1 && parse_root_record(&sec).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Mem(Vec<u8>);
    impl Source for Mem {
        fn len(&self) -> u64 { self.0.len() as u64 }
        fn read_at(&mut self, off: u64, out: &mut [u8]) -> bool {
            let Some(end) = off.checked_add(out.len() as u64) else { return false; };
            if end > self.0.len() as u64 { return false; }
            out.copy_from_slice(&self.0[off as usize..end as usize]);
            true
        }
    }

    fn put_both16(dst: &mut [u8], off: usize, v: u16) {
        dst[off..off + 2].copy_from_slice(&v.to_le_bytes());
        dst[off + 2..off + 4].copy_from_slice(&v.to_be_bytes());
    }
    fn put_both32(dst: &mut [u8], off: usize, v: u32) {
        dst[off..off + 4].copy_from_slice(&v.to_le_bytes());
        dst[off + 4..off + 8].copy_from_slice(&v.to_be_bytes());
    }
    fn record(lba: u32, len: u32, flags: u8, name: &[u8], su: &[u8]) -> Vec<u8> {
        let pad = if name.len() % 2 == 0 { 1 } else { 0 };
        let rlen = 33 + name.len() + pad + su.len();
        assert!(rlen <= 255);
        let mut r = vec![0u8; rlen];
        r[0] = rlen as u8;
        put_both32(&mut r, 2, lba);
        put_both32(&mut r, 10, len);
        r[18..25].copy_from_slice(&[124, 1, 2, 3, 4, 5, 0]);
        r[25] = flags;
        put_both16(&mut r, 28, 1);
        r[32] = name.len() as u8;
        r[33..33 + name.len()].copy_from_slice(name);
        r[33 + name.len() + pad..].copy_from_slice(su);
        r
    }
    fn plain_record(lba: u32, len: u32, flags: u8, name: &[u8]) -> Vec<u8> {
        record(lba, len, flags, name, &[])
    }
    fn write_dir(img: &mut [u8], lba: usize, records: &[Vec<u8>]) {
        let mut off = lba * 2048;
        for rec in records {
            img[off..off + rec.len()].copy_from_slice(rec);
            off += rec.len();
        }
    }
    fn rrip_nm(name: &str) -> Vec<u8> {
        let mut v = vec![b'N', b'M', (5 + name.len()) as u8, 1, 0];
        v.extend_from_slice(name.as_bytes());
        v
    }
    fn rrip_px(mode: u32, uid: u32, gid: u32) -> Vec<u8> {
        let mut v = vec![0u8; 36];
        v[0] = b'P'; v[1] = b'X'; v[2] = 36; v[3] = 1;
        put_both32(&mut v, 4, mode);
        put_both32(&mut v, 12, 1);
        put_both32(&mut v, 20, uid);
        put_both32(&mut v, 28, gid);
        v
    }
    fn rrip_tf_short(ts: &[u8; 7]) -> Vec<u8> {
        let mut v = vec![b'T', b'F', 12, 1, 0x02];
        v.extend_from_slice(ts);
        v
    }
    fn rrip_sl(components: &[(u8, &str)]) -> Vec<u8> {
        let mut v = vec![b'S', b'L', 0, 1, 0];
        for (flags, c) in components {
            v.push(*flags);
            v.push(c.len() as u8);
            v.extend_from_slice(c.as_bytes());
        }
        v[2] = v.len() as u8;
        v
    }
    fn rrip_sp() -> Vec<u8> { vec![b'S', b'P', 7, 1, 0xBE, 0xEF, 0] }
    fn rrip_cl(lba: u32) -> Vec<u8> {
        let mut v = vec![0u8; 12]; v[0] = b'C'; v[1] = b'L'; v[2] = 12; v[3] = 1;
        put_both32(&mut v, 4, lba); v
    }
    fn rrip_re() -> Vec<u8> { vec![b'R', b'E', 4, 1] }
    fn rrip_ce(lba: u32, off: u32, len: u32) -> Vec<u8> {
        let mut v = vec![0u8; 28]; v[0] = b'C'; v[1] = b'E'; v[2] = 28; v[3] = 1;
        put_both32(&mut v, 4, lba);
        put_both32(&mut v, 12, off);
        put_both32(&mut v, 20, len);
        v
    }
    fn make_pvd(total_blocks: u32, root_lba: u32, root_len: u32, volume_id: &str) -> Vec<u8> {
        let mut pvd = vec![0u8; 2048];
        pvd[0] = 1; pvd[1..6].copy_from_slice(b"CD001"); pvd[6] = 1;
        pvd[40..40 + volume_id.len()].copy_from_slice(volume_id.as_bytes());
        put_both32(&mut pvd, 80, total_blocks);
        put_both16(&mut pvd, 128, 2048);
        pvd[156..190].copy_from_slice(&record(root_lba, root_len, 2, &[0], &[]));
        pvd
    }
    fn make_svd(total_blocks: u32, root_lba: u32, root_len: u32, esc: &[u8; 3], volume_id: &str) -> Vec<u8> {
        let mut svd = vec![0u8; 2048];
        svd[0] = 2; svd[1..6].copy_from_slice(b"CD001"); svd[6] = 1;
        for (i, ch) in volume_id.encode_utf16().take(16).enumerate() {
            svd[40 + i * 2..42 + i * 2].copy_from_slice(&ch.to_be_bytes());
        }
        put_both32(&mut svd, 80, total_blocks);
        svd[88..91].copy_from_slice(esc);
        put_both16(&mut svd, 128, 2048);
        svd[156..190].copy_from_slice(&record(root_lba, root_len, 2, &[0], &[]));
        svd
    }
    fn terminator(img: &mut [u8], sector: usize) {
        let off = sector * 2048;
        img[off] = 255;
        img[off + 1..off + 6].copy_from_slice(b"CD001");
        img[off + 6] = 1;
    }
    fn joliet_name(name: &str) -> Vec<u8> {
        let mut v = Vec::new();
        for ch in name.encode_utf16() { v.extend_from_slice(&ch.to_be_bytes()); }
        v
    }

    #[test]
    fn plain_iso_multiextent_and_nested_directories() {
        let mut img = vec![0u8; 24 * 2048];
        img[16 * 2048..17 * 2048].copy_from_slice(&make_pvd(24, 18, 2048, "PLAIN"));
        terminator(&mut img, 17);
        write_dir(&mut img, 18, &[
            record(18, 2048, 2, &[0], &[]),
            plain_record(19, 2048, 2, b"SUB"),
            plain_record(20, 3, 0, b"A.TXT;1"),
            plain_record(21, 4, 0x80, b"MULTI.BIN;1"),
            plain_record(22, 2, 0, b"MULTI.BIN;1"),
        ]);
        write_dir(&mut img, 19, &[
            record(19, 2048, 2, &[0], &[]),
            plain_record(23, 5, 0, b"INNER.TXT;1"),
        ]);
        img[20 * 2048..20 * 2048 + 3].copy_from_slice(b"abc");
        img[21 * 2048..21 * 2048 + 4].copy_from_slice(b"WXYZ");
        img[22 * 2048..22 * 2048 + 2].copy_from_slice(b"12");
        img[23 * 2048..23 * 2048 + 5].copy_from_slice(b"inner");
        let mut m = Mem(img);
        assert!(probe(&mut m));
        let vol = read_volume(&mut m).unwrap();
        assert!(!vol.rock_ridge && !vol.joliet && !vol.joliet_present);
        assert_eq!(vol.volume_id, "PLAIN");
        assert_eq!(vol.logical_block_size, 2048);
        assert_eq!(vol.capacity_bytes, 24 * 2048);
        assert_eq!(vol.root.children.len(), 3);
        let a = vol.root.children.iter().find(|n| n.name == "A.TXT").unwrap();
        assert_eq!(a.extents, vec![Extent { lba: 20, bytes: 3 }]);
        let multi = vol.root.children.iter().find(|n| n.name == "MULTI.BIN").unwrap();
        assert_eq!(multi.size, 6);
        assert_eq!(multi.extents, vec![Extent { lba: 21, bytes: 4 }, Extent { lba: 22, bytes: 2 }]);
        let sub = vol.root.children.iter().find(|n| n.name == "SUB").unwrap();
        assert!(sub.is_dir);
        assert_eq!(sub.children.len(), 1);
        assert_eq!(sub.children[0].name, "INNER.TXT");
        assert_eq!(sub.children[0].size, 5);
        assert_eq!(vol.file_count, 3);
        assert_eq!(vol.dir_count, 2);
        assert_eq!(vol.used_bytes, 14);
        assert!(vol.identity.starts_with("iso:"));
    }

    #[test]
    fn rock_ridge_names_metadata_symlinks_and_ce_continuation() {
        let mut img = vec![0u8; 32 * 2048];
        img[16 * 2048..17 * 2048].copy_from_slice(&make_pvd(32, 19, 2048, "RRDISC"));
        img[17 * 2048..18 * 2048].copy_from_slice(&make_svd(32, 29, 2048, b"%/@", "JOLIET"));
        terminator(&mut img, 18);
        let ts = [124, 1, 2, 3, 4, 5, 0]; // 2024-01-02 03:04:05 UTC
        let epoch = 1_704_164_645u64;
        let cont_tf = rrip_tf_short(&ts);
        let mut dir_su = Vec::new();
        dir_su.extend_from_slice(&rrip_nm("dir"));
        dir_su.extend_from_slice(&rrip_px(0o040750, 5, 6));
        dir_su.extend_from_slice(&rrip_ce(25, 0, cont_tf.len() as u32));
        let mut long_su = Vec::new();
        long_su.extend_from_slice(&rrip_nm("long-name.txt"));
        long_su.extend_from_slice(&rrip_px(0o100640, 1000, 2000));
        long_su.extend_from_slice(&rrip_tf_short(&ts));
        let mut sl_su = Vec::new();
        sl_su.extend_from_slice(&rrip_nm("link"));
        sl_su.extend_from_slice(&rrip_sl(&[(0x08, ""), (0, "usr"), (0, "bin")]));
        sl_su.extend_from_slice(&rrip_px(0o120777, 0, 0));
        let mut split_cont = Vec::new();
        split_cont.extend_from_slice(&rrip_nm("name.txt"));
        split_cont.extend_from_slice(&rrip_px(0o100600, 7, 8));
        let mut split_su = Vec::new();
        split_su.extend_from_slice(&rrip_nm("split-"));
        split_su.extend_from_slice(&rrip_ce(27, 8, split_cont.len() as u32));
        write_dir(&mut img, 19, &[
            record(19, 2048, 2, &[0], &rrip_sp()),
            record(20, 5, 0, b"LONG~1.TXT;1", &long_su),
            record(0, 0, 0, b"LINK.;1", &sl_su),
            record(23, 2048, 2, b"DIR", &dir_su),
            record(26, 2, 0, b"SPLIT.TXT;1", &split_su),
        ]);
        img[20 * 2048..20 * 2048 + 5].copy_from_slice(b"hello");
        write_dir(&mut img, 23, &[
            record(23, 2048, 2, &[0], &rrip_sp()),
            record(24, 3, 0, b"DEEP.TXT;1", &{
                let mut s = rrip_nm("deep.txt");
                s.extend_from_slice(&rrip_px(0o100444, 0, 0));
                s
            }),
        ]);
        img[24 * 2048..24 * 2048 + 3].copy_from_slice(b"xyz");
        img[25 * 2048..25 * 2048 + cont_tf.len()].copy_from_slice(&cont_tf);
        img[26 * 2048..26 * 2048 + 2].copy_from_slice(b"sp");
        img[27 * 2048 + 8..27 * 2048 + 8 + split_cont.len()].copy_from_slice(&split_cont);
        write_dir(&mut img, 29, &[
            record(29, 2048, 2, &[0], &[]),
            record(30, 4, 0, b"JOLI~1.TXT;1", &[]),
        ]);
        img[30 * 2048..30 * 2048 + 4].copy_from_slice(b"jolt");
        let mut m = Mem(img);
        let vol = read_volume(&mut m).unwrap();
        assert!(vol.rock_ridge && !vol.joliet && vol.joliet_present);
        assert_eq!(vol.volume_id, "RRDISC");
        assert!(vol.root.children.iter().all(|n| n.name != "JOLIE~1.TXT"));
        let long = vol.root.children.iter().find(|n| n.name == "long-name.txt").unwrap();
        assert_eq!(long.mode, 0o100640);
        assert_eq!(long.uid, 1000);
        assert_eq!(long.gid, 2000);
        assert_eq!(long.mtime, epoch);
        assert_eq!(long.size, 5);
        let link = vol.root.children.iter().find(|n| n.name == "link").unwrap();
        assert_eq!(link.symlink.as_deref(), Some("/usr/bin"));
        assert_eq!(link.mode, 0o120777);
        assert!(!link.is_dir);
        let dir = vol.root.children.iter().find(|n| n.name == "dir").unwrap();
        assert!(dir.is_dir);
        assert_eq!(dir.mode, 0o040750);
        assert_eq!(dir.uid, 5);
        assert_eq!(dir.gid, 6);
        assert_eq!(dir.mtime, epoch);
        assert_eq!(dir.children.len(), 1);
        let deep = &dir.children[0];
        assert_eq!(deep.name, "deep.txt");
        assert_eq!(deep.size, 3);
        assert_eq!(deep.extents, vec![Extent { lba: 24, bytes: 3 }]);
        let split = vol.root.children.iter().find(|n| n.name == "split-name.txt").unwrap();
        assert_eq!(split.mode, 0o100600);
        assert_eq!(split.uid, 7);
        assert_eq!(split.gid, 8);
        assert_eq!(split.size, 2);
        assert_eq!(vol.file_count, 4);
        assert_eq!(vol.dir_count, 2);
        assert_eq!(vol.used_bytes, 5 + 2 + 3);
    }

    #[test]
    fn joliet_supplementary_tree_is_used_when_no_rock_ridge() {
        let mut img = vec![0u8; 24 * 2048];
        img[16 * 2048..17 * 2048].copy_from_slice(&make_pvd(24, 19, 2048, "PVD"));
        img[17 * 2048..18 * 2048].copy_from_slice(&make_svd(24, 22, 2048, b"%/E", "JOLIET"));
        terminator(&mut img, 18);
        write_dir(&mut img, 19, &[
            record(19, 2048, 2, &[0], &[]),
            plain_record(20, 1, 0, b"PLAIN.TXT;1"),
        ]);
        img[20 * 2048] = b'p';
        write_dir(&mut img, 22, &[
            record(22, 2048, 2, &[0], &[]),
            plain_record(23, 4, 0, &joliet_name("caf\u{e9}.txt;1")),
        ]);
        img[23 * 2048..23 * 2048 + 4].copy_from_slice(b"java");
        let mut m = Mem(img.clone());
        let vol = read_volume(&mut m).unwrap();
        assert!(vol.joliet && !vol.rock_ridge && vol.joliet_present);
        assert_eq!(vol.volume_id, "JOLIET");
        assert_eq!(vol.root.children.len(), 1);
        assert_eq!(vol.root.children[0].name, "caf\u{e9}.txt");
        assert_eq!(vol.root.children[0].size, 4);
        // A supplementary descriptor without a Joliet escape falls back to the PVD tree.
        img[17 * 2048 + 88..17 * 2048 + 91].copy_from_slice(b"\0\0\0");
        let mut m = Mem(img);
        let vol = read_volume(&mut m).unwrap();
        assert!(!vol.joliet && !vol.joliet_present);
        assert_eq!(vol.root.children[0].name, "PLAIN.TXT");
    }

    #[test]
    fn rock_ridge_relocation_cl_re_and_rr_moved_are_handled() {
        let mut img = vec![0u8; 28 * 2048];
        img[16 * 2048..17 * 2048].copy_from_slice(&make_pvd(28, 18, 2048, "RELOC"));
        terminator(&mut img, 17);
        let mut real_su = rrip_nm("real");
        real_su.extend_from_slice(&rrip_px(0o040755, 0, 0));
        real_su.extend_from_slice(&rrip_cl(21));
        write_dir(&mut img, 18, &[
            record(18, 2048, 2, &[0], &rrip_sp()),
            record(21, 2048, 2, b"REAL", &real_su),
            plain_record(20, 2048, 2, b"RR_MOVED"),
        ]);
        let mut moved_su = rrip_nm("real");
        moved_su.extend_from_slice(&rrip_re());
        write_dir(&mut img, 20, &[
            record(21, 2048, 2, b"REAL", &moved_su),
        ]);
        let mut file_su = rrip_nm("file.txt");
        file_su.extend_from_slice(&rrip_px(0o100444, 0, 0));
        write_dir(&mut img, 21, &[
            record(21, 2048, 2, &[0], &rrip_sp()),
            record(21, 2048, 2, &[1], &[]),
            record(23, 2, 0, b"F.TXT;1", &file_su),
        ]);
        img[23 * 2048..23 * 2048 + 2].copy_from_slice(b"ok");
        let mut m = Mem(img);
        let vol = read_volume(&mut m).unwrap();
        assert_eq!(vol.root.children.len(), 1);
        assert_eq!(vol.root.children[0].name, "real");
        assert!(vol.root.children[0].is_dir);
        assert_eq!(vol.root.children[0].children.len(), 1);
        assert_eq!(vol.root.children[0].children[0].name, "file.txt");
    }

    #[test]
    fn timestamps_convert_utc_and_timezone_offsets() {
        let ts = [124, 1, 2, 3, 4, 5, 0];
        assert_eq!(parse_short_time(&ts), Some(1_704_164_645));
        assert_eq!(parse_short_time(&[124, 1, 2, 3, 4, 5, 4]), Some(1_704_164_645 - 3600));
        assert_eq!(parse_short_time(&[124, 1, 2, 3, 4, 5, (-4i8) as u8]), Some(1_704_164_645 + 3600));
        assert_eq!(parse_short_time(&[0, 0, 0, 0, 0, 0, 0]), Some(0));
        assert_eq!(parse_short_time(&[124, 13, 2, 3, 4, 5, 0]), None);
        assert_eq!(parse_long_time(b"2024010203040500\0"), Some(1_704_164_645));
        assert_eq!(parse_long_time(b"2024010203040500\x04"), Some(1_704_164_645 - 3600));
        assert_eq!(parse_long_time(b"2024130203040500\0"), None);
        assert_eq!(parse_long_time(b"short"), None);
    }

    #[test]
    fn invalid_and_truncated_images_are_rejected() {
        let mut m = Mem(vec![0u8; 24 * 2048]);
        assert_eq!(read_volume(&mut m).unwrap_err(), IsoError::NotIso);
        assert!(!probe(&mut m));

        let mut img = vec![0u8; 24 * 2048];
        img[16 * 2048..17 * 2048].copy_from_slice(&make_pvd(24, 18, 2048, "BAD"));
        terminator(&mut img, 17);
        let mut d = vec![record(18, 2048, 2, &[0], &[])];
        d.push(plain_record(20, 2, 0x80, b"BROKEN.BIN;1"));
        write_dir(&mut img, 18, &d);
        let mut m = Mem(img.clone());
        assert_eq!(read_volume(&mut m).unwrap_err(), IsoError::Invalid);

        // Bad PVD magic refused by both probe and read_volume.
        let mut bad = img.clone();
        bad[16 * 2048 + 1] = b'X';
        let mut m = Mem(bad);
        assert_eq!(read_volume(&mut m).unwrap_err(), IsoError::NotIso);
        assert!(!probe(&mut m));

        // Unsupported logical block size.
        let mut lbs = img.clone();
        put_both16(&mut lbs, 16 * 2048 + 128, 1234);
        assert_eq!(read_volume(&mut Mem(lbs)).unwrap_err(), IsoError::Unsupported);

        // File extent out of bounds.
        let mut oob = vec![0u8; 24 * 2048];
        oob[16 * 2048..17 * 2048].copy_from_slice(&make_pvd(24, 18, 2048, "OOB"));
        terminator(&mut oob, 17);
        write_dir(&mut oob, 18, &[
            record(18, 2048, 2, &[0], &[]),
            plain_record(23, 4000, 0, b"OOB.BIN;1"),
        ]);
        assert_eq!(read_volume(&mut Mem(oob)).unwrap_err(), IsoError::Invalid);

        // Directory cycle.
        let mut cyc = vec![0u8; 24 * 2048];
        cyc[16 * 2048..17 * 2048].copy_from_slice(&make_pvd(24, 18, 2048, "CYC"));
        terminator(&mut cyc, 17);
        write_dir(&mut cyc, 18, &[
            record(18, 2048, 2, &[0], &[]),
            plain_record(18, 2048, 2, b"LOOP"),
        ]);
        assert_eq!(read_volume(&mut Mem(cyc)).unwrap_err(), IsoError::Invalid);

        // Duplicate names.
        let mut dup = vec![0u8; 24 * 2048];
        dup[16 * 2048..17 * 2048].copy_from_slice(&make_pvd(24, 18, 2048, "DUP"));
        terminator(&mut dup, 17);
        write_dir(&mut dup, 18, &[
            record(18, 2048, 2, &[0], &[]),
            plain_record(20, 1, 0, b"A.TXT;1"),
            plain_record(21, 1, 0, b"A.TXT;2"),
        ]);
        assert_eq!(read_volume(&mut Mem(dup)).unwrap_err(), IsoError::Invalid);

        // Volume space beyond source size.
        let mut big = vec![0u8; 24 * 2048];
        big[16 * 2048..17 * 2048].copy_from_slice(&make_pvd(100, 18, 2048, "BIG"));
        terminator(&mut big, 17);
        write_dir(&mut big, 18, &[record(18, 2048, 2, &[0], &[])]);
        assert!(read_volume(&mut Mem(big)).is_err());
    }

    #[test]
    fn legacy_single_extent_embedded_volume_has_no_terminator() {
        let mut img = vec![0u8; 20 * 2048];
        let pvd = &mut img[16 * 2048..17 * 2048];
        pvd[0] = 1; pvd[1..6].copy_from_slice(b"CD001"); pvd[6] = 1;
        put_both16(pvd, 128, 2048);
        pvd[156..190].copy_from_slice(&record(17, 2048, 2, &[0], &[]));
        let dir = &mut img[17 * 2048..18 * 2048];
        let rec = plain_record(18, 5, 0, b"HELLO.TXT;1");
        dir[..rec.len()].copy_from_slice(&rec);
        img[18 * 2048..18 * 2048 + 5].copy_from_slice(b"iso96");
        let mut m = Mem(img);
        assert!(probe(&mut m));
        let vol = read_volume(&mut m).unwrap();
        assert!(!vol.joliet && !vol.rock_ridge);
        assert_eq!(vol.volume_blocks, 0);
        assert_eq!(vol.capacity_bytes, 20 * 2048);
        assert_eq!(vol.root.children[0].name, "HELLO.TXT");
        assert_eq!(vol.root.children[0].size, 5);
        assert_eq!(vol.root.children[0].extents, vec![Extent { lba: 18, bytes: 5 }]);
    }
}
