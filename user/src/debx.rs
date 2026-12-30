// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Safe reading of Debian/Ubuntu `.deb` packages for hk: ar layout (hkpkg::deb_members),
//! `.gz` (miniz_oxide inflate + own gzip framing/CRC checks) / `.xz` (lzma-rust2) / `.zst` (ruzstd) / plain tar members, and a strict tar reader.
//! Nothing is written here; callers install only the returned, already-checked entries.
//! Refused: absolute or `..` paths, paths through an earlier symlink, symlinks leaving the root,
//! setuid/setgid files, device/FIFO entries, hard links to anything but an earlier regular file,
//! duplicate non-directory paths, bad header checksums, truncated data, and output beyond limits.
use alloc::string::String;
use alloc::vec::Vec;
use crate::debpkg::{self, Stanza};
use crate::hkdb::{self, Kind};

#[derive(Debug, Clone, Copy)]
pub struct Limits { pub max_unpacked: usize, pub max_entries: usize, pub xz_mem_kib: u32, pub zstd_window: u64 }
pub const DEFAULT_LIMITS: Limits = Limits { max_unpacked: 512 << 20, max_entries: 200_000, xz_mem_kib: 256 * 1024, zstd_window: 128 << 20 };

#[derive(Debug, PartialEq, Eq)]
pub enum DebError { NotDeb, Compression, TooLarge, TooManyEntries, Header, Truncated, UnsafeEntry(String), Duplicate(String), BadHardlink(String), Unsupported(String), NoControl }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry { pub path: String, pub kind: Kind, pub mode: u32, pub data: Vec<u8>, pub link: Option<String> }

#[derive(Debug)]
pub struct Deb { pub control: Stanza, pub scripts: Vec<(String, Vec<u8>)>, pub files: Vec<Entry> }

fn drain<E>(mut read: impl FnMut(&mut [u8]) -> Result<usize, E>, limit: usize) -> Result<Vec<u8>, DebError> {
    let mut out = Vec::new(); let mut buf = alloc::vec![0u8; 64 * 1024];
    loop {
        let n = read(&mut buf).map_err(|_| DebError::Compression)?;
        if n == 0 { return Ok(out); }
        if out.len() + n > limit { return Err(DebError::TooLarge); }
        out.extend_from_slice(&buf[..n]);
    }
}

/// Decompress an ar member by its name suffix, bounded by `limits.max_unpacked`.
pub fn decompress(name: &str, data: &[u8], l: &Limits) -> Result<Vec<u8>, DebError> {
    if name.ends_with(".gz") {
        gunzip(data, l.max_unpacked)
    } else if name.ends_with(".xz") {
        use lzma_rust2::Read;
        let mut r = lzma_rust2::XzReader::new_mem_limit(data, false, l.xz_mem_kib);
        drain(|b| r.read(b), l.max_unpacked)
    } else if name.ends_with(".zst") {
        use ruzstd::io::Read;
        let mut r = ruzstd::decoding::StreamingDecoder::new_with_max_window_size(data, l.zstd_window).map_err(|_| DebError::Compression)?;
        drain(|b| r.read(b), l.max_unpacked)
    } else if name.ends_with(".tar") {
        if data.len() > l.max_unpacked { return Err(DebError::TooLarge); }
        Ok(data.to_vec())
    } else { Err(DebError::Unsupported(String::from(name))) }
}

fn crc32(mut c: u32, d: &[u8]) -> u32 {
    c = !c;
    for &b in d { c ^= b as u32; for _ in 0..8 { c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 }; } }
    !c
}

/// RFC 1952 gzip, possibly several concatenated members. Refuses bad magic/method/reserved flags,
/// header CRC mismatch, corrupt or truncated deflate data, CRC32/ISIZE mismatch, trailing garbage,
/// and output beyond `limit` (checked while inflating, so a small bomb never allocates past it).
pub fn gunzip(data: &[u8], limit: usize) -> Result<Vec<u8>, DebError> {
    use miniz_oxide::inflate::stream::{inflate, InflateState};
    use miniz_oxide::{DataFormat, MZFlush, MZStatus};
    let mut out: Vec<u8> = Vec::new();
    let mut pos = 0usize;
    let mut buf = alloc::vec![0u8; 64 * 1024];
    let t = DebError::Truncated;
    loop {
        let h = data.get(pos..pos + 10).ok_or(DebError::Truncated)?;
        if h[0] != 0x1f || h[1] != 0x8b || h[2] != 8 || h[3] & 0xe0 != 0 { return Err(DebError::Compression); }
        let flg = h[3];
        let mut p = pos + 10;
        if flg & 4 != 0 {
            let x = data.get(p..p + 2).ok_or(DebError::Truncated)?;
            p = p.checked_add(2 + u16::from_le_bytes([x[0], x[1]]) as usize).ok_or(DebError::Truncated)?;
        }
        for bit in [8u8, 16] { if flg & bit != 0 {
            let z = data.get(p..).ok_or(DebError::Truncated)?.iter().position(|&b| b == 0).ok_or(DebError::Truncated)?;
            p += z + 1;
        } }
        if flg & 2 != 0 {
            let x = data.get(p..p + 2).ok_or(DebError::Truncated)?;
            let hdr = data.get(pos..p).ok_or(DebError::Truncated)?;
            if crc32(0, hdr) as u16 != u16::from_le_bytes([x[0], x[1]]) { return Err(DebError::Compression); }
            p += 2;
        }
        if p > data.len() { return Err(t); }
        let start = out.len();
        let mut st = InflateState::new_boxed(DataFormat::Raw);
        let mut crc = 0u32;
        loop {
            let r = inflate(&mut st, &data[p..], &mut buf, MZFlush::None);
            p += r.bytes_consumed;
            let w = r.bytes_written;
            if out.len() + w > limit { return Err(DebError::TooLarge); }
            crc = crc32(crc, &buf[..w]);
            out.extend_from_slice(&buf[..w]);
            match r.status {
                Ok(MZStatus::StreamEnd) => break,
                Ok(_) if r.bytes_consumed > 0 || w > 0 => continue,
                Ok(_) => return Err(DebError::Truncated),
                Err(miniz_oxide::MZError::Buf) => return Err(DebError::Truncated),
                Err(_) => return Err(DebError::Compression),
            }
        }
        let tr = data.get(p..p + 8).ok_or(DebError::Truncated)?;
        let want_crc = u32::from_le_bytes([tr[0], tr[1], tr[2], tr[3]]);
        let want_len = u32::from_le_bytes([tr[4], tr[5], tr[6], tr[7]]);
        if crc != want_crc || (out.len() - start) as u32 != want_len { return Err(DebError::Compression); }
        pos = p + 8;
        if pos == data.len() { return Ok(out); }
    }
}

fn octal(f: &[u8]) -> Option<u64> {
    if f.first().map_or(false, |b| b & 0x80 != 0) { // GNU base-256
        if f[0] & 0x40 != 0 { return None; }
        let mut v: u64 = (f[0] & 0x3F) as u64;
        for &b in &f[1..] { v = v.checked_mul(256)?.checked_add(b as u64)?; }
        return Some(v);
    }
    let s = core::str::from_utf8(f).ok()?.trim_matches(|c: char| c == '\0' || c == ' ');
    if s.is_empty() { return Some(0); }
    u64::from_str_radix(s, 8).ok()
}
fn cstr(f: &[u8]) -> Result<&str, DebError> {
    let end = f.iter().position(|&b| b == 0).unwrap_or(f.len());
    core::str::from_utf8(&f[..end]).map_err(|_| DebError::Header)
}

/// Raw tar entries (path as written, before safety checks).
struct Raw { name: String, typ: u8, mode: u32, link: String, data: Vec<u8> }

fn tar_raw(t: &[u8], max_entries: usize) -> Result<Vec<Raw>, DebError> {
    let (mut p, mut out) = (0usize, Vec::new());
    let (mut long_name, mut long_link): (Option<String>, Option<String>) = (None, None);
    let (mut pax_path, mut pax_link, mut pax_size): (Option<String>, Option<String>, Option<u64>) = (None, None, None);
    loop {
        let h = t.get(p..p + 512).ok_or(DebError::Truncated)?;
        if h.iter().all(|&b| b == 0) { return Ok(out); }
        let sum = octal(&h[148..156]).ok_or(DebError::Header)?;
        let calc: u64 = h.iter().enumerate().map(|(i, &b)| if (148..156).contains(&i) { 32 } else { b as u64 }).sum();
        if sum != calc { return Err(DebError::Header); }
        let typ = h[156];
        let mut size = octal(&h[124..136]).ok_or(DebError::Header)?;
        if let Some(s) = pax_size.take() { if typ != b'x' && typ != b'g' { size = s; } }
        let size = usize::try_from(size).map_err(|_| DebError::TooLarge)?;
        let start = p + 512;
        let data = t.get(start..start.checked_add(size).ok_or(DebError::Truncated)?).ok_or(DebError::Truncated)?;
        p = start + size.div_ceil(512) * 512;
        match typ {
            b'L' => { long_name = Some(String::from(cstr(data)?)); continue; }
            b'K' => { long_link = Some(String::from(cstr(data)?)); continue; }
            b'x' => {
                let mut rest = data;
                while !rest.is_empty() {
                    let sp = rest.iter().position(|&b| b == b' ').ok_or(DebError::Header)?;
                    let n: usize = core::str::from_utf8(&rest[..sp]).ok().and_then(|s| s.parse().ok()).ok_or(DebError::Header)?;
                    if n <= sp + 1 || n > rest.len() || rest[n - 1] != b'\n' { return Err(DebError::Header); }
                    let rec = core::str::from_utf8(&rest[sp + 1..n - 1]).map_err(|_| DebError::Header)?;
                    let (k, v) = rec.split_once('=').ok_or(DebError::Header)?;
                    match k { "path" => pax_path = Some(String::from(v)), "linkpath" => pax_link = Some(String::from(v)),
                              "size" => pax_size = Some(v.parse().map_err(|_| DebError::Header)?), _ => {} }
                    rest = &rest[n..];
                }
                continue;
            }
            b'g' => continue,
            _ => {}
        }
        let ustar = &h[257..263] == b"ustar\0";
        let mut name = String::from(cstr(&h[0..100])?);
        if ustar { let pre = cstr(&h[345..500])?; if !pre.is_empty() { name = alloc::format!("{}/{}", pre, name); } }
        let name = pax_path.take().or(long_name.take()).unwrap_or(name);
        let link = pax_link.take().or(long_link.take()).unwrap_or(String::from(cstr(&h[157..257])?));
        let mode = (octal(&h[100..108]).ok_or(DebError::Header)? & 0o7777) as u32;
        if out.len() >= max_entries { return Err(DebError::TooManyEntries); }
        out.push(Raw { name, typ, mode, link, data: data.to_vec() });
    }
}

/// Parse a data tarball into checked entries.
pub fn tar_entries(t: &[u8], l: &Limits) -> Result<Vec<Entry>, DebError> {
    let mut out: Vec<Entry> = Vec::new();
    let mut seen: alloc::collections::BTreeMap<String, Kind> = alloc::collections::BTreeMap::new();
    for r in tar_raw(t, l.max_entries)? {
        let kind = match r.typ { b'0' | 0 | b'7' => Kind::File, b'5' => Kind::Dir, b'2' => Kind::Symlink, b'1' => Kind::File,
                                 c => return Err(DebError::Unsupported(alloc::format!("{} (tar type {})", r.name, c as char))) };
        let clean_name = if r.name.contains("\\x") { r.name.replace('\\', "_") } else { r.name.clone() };
        let unsafe_e = || DebError::UnsafeEntry(r.name.clone());
        let link = if kind == Kind::Symlink { Some(r.link.as_str()) } else { None };
        let mode = r.mode & !0o6000;
        let Some(path) = hkdb::check_entry(&clean_name, kind, link, mode).map_err(|_| unsafe_e())? else { continue };
        // no component of the path may be an earlier symlink or file
        let mut pre = String::new();
        for c in path.split('/').take(path.split('/').count() - 1) {
            if !pre.is_empty() { pre.push('/'); } pre.push_str(c);
            if matches!(seen.get(&pre), Some(Kind::Symlink) | Some(Kind::File)) { return Err(unsafe_e()); }
        }
        let mut data = r.data;
        if r.typ == b'1' {
            let target = hkdb::entry_path(&r.link).filter(|t| !t.is_empty()).ok_or_else(|| DebError::BadHardlink(r.name.clone()))?;
            let src = out.iter().find(|e| e.path == target && e.kind == Kind::File && e.link.is_none()).ok_or_else(|| DebError::BadHardlink(r.name.clone()))?;
            data = src.data.clone();
        }
        match (seen.get(&path), kind) {
            (Some(Kind::Dir), Kind::Dir) => continue,
            (Some(_), _) => return Err(DebError::Duplicate(path)),
            (None, _) => {}
        }
        seen.insert(path.clone(), kind);
        out.push(Entry { path, kind, mode, data: if kind == Kind::File { data } else { Vec::new() }, link: if kind == Kind::Symlink { Some(r.link) } else { None } });
    }
    Ok(out)
}

const SCRIPTS: &[&str] = &["preinst", "postinst", "prerm", "postrm", "config", "triggers"];

/// Read a whole .deb: control stanza, maintainer scripts (not run here) and checked data entries.
pub fn read_control(deb: &[u8], l: &Limits) -> Result<(Stanza, Vec<(String, Vec<u8>)>), DebError> {
    let m = crate::hkpkg::deb_members(deb).ok_or(DebError::NotDeb)?;
    let ctl = decompress(&m[1].name, &deb[m[1].offset..m[1].offset + m[1].size], l)?;

    let (mut control, mut scripts) = (None, Vec::new());
    for e in tar_entries(&ctl, l)? {
        if e.kind == Kind::Dir { continue; }
        if e.kind != Kind::File || e.path.contains('/') { return Err(DebError::UnsafeEntry(e.path)); }
        if e.path == "control" {
            let t = core::str::from_utf8(&e.data).map_err(|_| DebError::NoControl)?;
            control = debpkg::parse_stanzas(t).and_then(|mut v| if v.len() == 1 { v.pop() } else { None });
        } else if SCRIPTS.contains(&e.path.as_str()) { scripts.push((e.path, e.data)); }
    }
    let control = control.ok_or(DebError::NoControl)?;
    if control.get("Package").is_none() || control.get("Version").and_then(debpkg::split).is_none() { return Err(DebError::NoControl); }
    Ok((control,scripts))
}
pub fn read_deb(deb: &[u8], l: &Limits) -> Result<Deb, DebError> {
    let (control,scripts)=read_control(deb,l)?;
    let m = crate::hkpkg::deb_members(deb).ok_or(DebError::NotDeb)?;
    let data = decompress(&m[2].name, &deb[m[2].offset..m[2].offset + m[2].size], l)?;
    Ok(Deb { control, scripts, files: tar_entries(&data, l)? })
}
