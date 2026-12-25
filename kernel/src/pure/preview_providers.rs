// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Secure Preview & Archive Provider Registry (`HKUX-05-09`, `HKUX-05-17`).
//!
//! Provides a bounded, per-user-isolated LRU `PreviewProviderRegistry` with:
//! - Magic-byte MIME sniffing (never trusting file extensions alone)
//! - Strict no-execute policy for ELF/PE/Mach-O binaries and scripts
//! - Read-only safe previews for UTF-8 text/code, PNG (`pure::png`), QOI (`pure::qoi`)
//! - Bounded read-only archive listing for ZIP (central directory), TAR (ustar), DEB (`ar`),
//!   and CAB (`MSCF`), rejecting `..` / absolute / drive-letter path traversal
//! - Honest unsupported reporting for 7z and graceful fallback icons on malformed/oversized files
//!
//! Pure `#![no_std]` + `alloc`: zero `unsafe`, zero panics, explicit entry & byte quotas.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub const DEFAULT_MAX_INPUT_BYTES: usize = 4 * 1024 * 1024;
pub const DEFAULT_MAX_TEXT_PREVIEW_BYTES: usize = 16 * 1024;
pub const DEFAULT_MAX_ARCHIVE_ENTRIES: usize = 256;
pub const DEFAULT_MAX_CACHE_ENTRIES: usize = 128;
pub const DEFAULT_MAX_CACHE_BYTES: usize = 2 * 1024 * 1024;

/// Cache key isolating previews per user (`uid`) and file revision (`file_id`, `version`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PreviewCacheKey {
    pub file_id: u64,
    pub version: u64,
    pub uid: u32,
}

/// Configurable bounds and enable switch for `PreviewProviderRegistry`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreviewPolicy {
    pub enabled: bool,
    pub max_input_bytes: usize,
    pub max_text_preview_bytes: usize,
    pub max_archive_entries: usize,
    pub max_cache_entries: usize,
    pub max_cache_bytes: usize,
}

impl Default for PreviewPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            max_input_bytes: DEFAULT_MAX_INPUT_BYTES,
            max_text_preview_bytes: DEFAULT_MAX_TEXT_PREVIEW_BYTES,
            max_archive_entries: DEFAULT_MAX_ARCHIVE_ENTRIES,
            max_cache_entries: DEFAULT_MAX_CACHE_ENTRIES,
            max_cache_bytes: DEFAULT_MAX_CACHE_BYTES,
        }
    }
}

/// Content classification determined strictly from magic bytes (never extension).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SniffedKind {
    Png,
    Jpeg,
    Qoi,
    Zip,
    Tar,
    Deb,
    Cab,
    SevenZipUnsupported,
    ExecutableBinary,
    ScriptText,
    PlainText,
    UnknownBinary,
}

/// Fallback icon classification when a rich preview is unavailable or blocked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FallbackIcon {
    Disabled,
    Oversized,
    ExecutableBlocked,
    UnsupportedArchive,
    UnsafeArchive,
    Corrupt,
    GenericBinary,
}

/// Single validated entry inside a read-only archive listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveEntry {
    pub name: String,
    pub size: u64,
    pub is_dir: bool,
}

/// Safe preview payload produced by a provider.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewPayload {
    Text {
        snippet: String,
        truncated: bool,
        total_bytes: usize,
        is_script: bool,
    },
    ImageMeta {
        format: &'static str,
        width: usize,
        height: usize,
        channels: u8,
    },
    ImageThumbnail {
        format: &'static str,
        orig_width: usize,
        orig_height: usize,
        thumb_width: usize,
        thumb_height: usize,
        pixels: Vec<u32>,
    },
    ArchiveListing {
        format: &'static str,
        entries: Vec<ArchiveEntry>,
        truncated: bool,
    },
    Fallback {
        icon: FallbackIcon,
        reason: String,
    },
}

impl PreviewPayload {
    pub fn approx_bytes(&self) -> usize {
        match self {
            Self::Text { snippet, .. } => 64 + snippet.len(),
            Self::ImageMeta { .. } => 64,
            Self::ImageThumbnail { pixels, .. } => 64 + pixels.len().saturating_mul(4),
            Self::ArchiveListing { entries, .. } => {
                64 + entries.iter().map(|e| 32 + e.name.len()).sum::<usize>()
            }
            Self::Fallback { reason, .. } => 48 + reason.len(),
        }
    }
}

/// Decode a PNG or JPEG byte slice and scale it with preserved aspect ratio (`<= max_dim`).
/// Returns `(format_name, orig_width, orig_height, thumb_width, thumb_height, argb_pixels)`.
pub fn decode_scaled_thumbnail(
    bytes: &[u8],
    max_dim: usize,
) -> Option<(&'static str, usize, usize, usize, usize, Vec<u32>)> {
    if max_dim == 0 || bytes.len() > DEFAULT_MAX_INPUT_BYTES {
        return None;
    }
    match sniff_mime(bytes) {
        SniffedKind::Png => {
            let (w, h, px) = crate::png::decode(bytes)?;
            let (tw, th, scaled) = crate::png::scale_aspect(w, h, &px, max_dim)?;
            Some(("PNG", w, h, tw, th, scaled))
        }
        SniffedKind::Jpeg => {
            let (w, h, px) = crate::jpeg::decode(bytes)?;
            let (tw, th, scaled) = crate::png::scale_aspect(w, h, &px, max_dim)?;
            Some(("JPEG", w, h, tw, th, scaled))
        }
        _ => None,
    }
}

/// Generate a valid 48x32 Kinetic Glass RGB PNG sample (`kinetic-card.png`).
pub fn sample_png_bytes() -> Vec<u8> {
    let (w, h) = (48usize, 32usize);
    let mut rgb = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let border = x < 2 || x + 2 >= w || y < 2 || y + 2 >= h;
            let emblem = (x >= 18 && x < 30) && (y >= 10 && y < 22);
            let (r, g, b) = if border {
                (0xE8u8, 0xB5u8, 0x4Au8)
            } else if emblem {
                (0xF8u8, 0xFAu8, 0xFCu8)
            } else {
                let r = (37 + (x * 110 / w)) as u8;
                let g = (208usize.saturating_sub(y * 110 / h)) as u8;
                let b = 255u8;
                (r, g, b)
            };
            rgb.extend_from_slice(&[r, g, b]);
        }
    }
    crate::png::encode_rgb(w, h, &rgb).unwrap_or_default()
}

/// Generate a valid 32x24 3-component baseline YCbCr JPEG sample (`horizon-photo.jpg`).
pub fn sample_jpeg_bytes() -> Vec<u8> {
    let mut d = Vec::with_capacity(256);
    d.extend_from_slice(&[0xFF, 0xD8]); // SOI
    // DQT id=0, all 8s so DC delta maps directly to +-pixel luminance/chrominance
    d.extend_from_slice(&[0xFF, 0xDB, 0x00, 67, 0x00]);
    d.extend_from_slice(&[8u8; 64]);
    // DHT DC id=0: 1 code of length 1 -> symbol 0x06 (6-bit signed amplitude)
    d.extend_from_slice(&[0xFF, 0xC4, 0x00, 20, 0x00]);
    d.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x06]);
    // DHT AC id=0: 1 code of length 1 -> symbol 0x00 (EOB)
    d.extend_from_slice(&[0xFF, 0xC4, 0x00, 20, 0x10]);
    d.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x00]);
    // SOF0: 32x24, 3 components (4:4:4, each 0x11, qt=0)
    d.extend_from_slice(&[
        0xFF, 0xC0, 0x00, 17, 8, 0, 24, 0, 32, 3,
        1, 0x11, 0,
        2, 0x11, 0,
        3, 0x11, 0,
    ]);
    // SOS: 3 components (dc=0, ac=0)
    d.extend_from_slice(&[0xFF, 0xDA, 0x00, 12, 3, 1, 0x00, 2, 0x00, 3, 0x00, 0, 63, 0]);
    let mut prev = [0i32; 3];
    let encode_dc = |target: i32, prev_dc: &mut i32| -> u8 {
        let mut delta = (target - *prev_dc).clamp(-60, 60);
        if (-31..=31).contains(&delta) {
            delta = if delta >= 0 { 32 } else { -32 };
        }
        *prev_dc += delta;
        let amp = if delta >= 0 { delta as u8 } else { (delta + 63) as u8 };
        (amp & 0x3F) << 1
    };
    // 3 rows x 4 cols of 8x8 MCUs (sky blue -> sunset gold -> ocean teal)
    for my in 0..3 {
        for mx in 0..4 {
            let (ty, tcb, tcr) = match my {
                0 => (-10 + mx * 6, 36, -24),
                1 => (28 + mx * 4, -34, 34),
                _ => (-18 + mx * 5, 28, -34),
            };
            d.push(encode_dc(ty, &mut prev[0]));
            d.push(encode_dc(tcb, &mut prev[1]));
            d.push(encode_dc(tcr, &mut prev[2]));
        }
    }
    d.extend_from_slice(&[0xFF, 0xD9]); // EOI
    d
}

/// Result returned by `PreviewProviderRegistry::preview`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewResult {
    pub kind: SniffedKind,
    pub payload: PreviewPayload,
    pub from_cache: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveParseError {
    Corrupt,
    UnsafePathTraversal,
}

/// Validate an archive member path, blocking absolute paths, drive letters, UNC prefixes,
/// control characters, NUL bytes, and any `..` traversal component.
pub fn validate_archive_entry_path(raw: &str) -> Result<String, ArchiveParseError> {
    if raw.is_empty() || raw.len() > 1024 {
        return Err(ArchiveParseError::UnsafePathTraversal);
    }
    if raw.bytes().any(|b| b == 0 || b < 0x20 || b == 0x7F) {
        return Err(ArchiveParseError::UnsafePathTraversal);
    }
    let normalized = raw.replace('\\', "/");
    if normalized.starts_with('/') || normalized.starts_with("//") {
        return Err(ArchiveParseError::UnsafePathTraversal);
    }
    let b = normalized.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        return Err(ArchiveParseError::UnsafePathTraversal);
    }
    let mut segs: Vec<&str> = Vec::new();
    for seg in normalized.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." || seg.contains(':') {
            return Err(ArchiveParseError::UnsafePathTraversal);
        }
        segs.push(seg);
    }
    if segs.is_empty() {
        return Err(ArchiveParseError::UnsafePathTraversal);
    }
    Ok(segs.join("/"))
}

/// Sniff file content type strictly from magic bytes (ignoring filename/extension).
pub fn sniff_mime(bytes: &[u8]) -> SniffedKind {
    if bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
        return SniffedKind::Png;
    }
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return SniffedKind::Jpeg;
    }
    if bytes.len() >= 4 && &bytes[..4] == b"qoif" {
        return SniffedKind::Qoi;
    }
    if bytes.len() >= 4
        && (&bytes[..4] == b"\x7FELF"
            || &bytes[..4] == b"\xFE\xED\xFA\xCE"
            || &bytes[..4] == b"\xFE\xED\xFA\xCF"
            || &bytes[..4] == b"\xCE\xFA\xED\xFE"
            || &bytes[..4] == b"\xCF\xFA\xED\xFE")
    {
        return SniffedKind::ExecutableBinary;
    }
    if bytes.len() >= 2 && &bytes[..2] == b"MZ" {
        return SniffedKind::ExecutableBinary;
    }
    if bytes.len() >= 6 && &bytes[..6] == b"7z\xBC\xAF\x27\x1C" {
        return SniffedKind::SevenZipUnsupported;
    }
    if bytes.len() >= 4 && (&bytes[..4] == b"PK\x03\x04" || &bytes[..4] == b"PK\x05\x06") {
        return SniffedKind::Zip;
    }
    if bytes.len() >= 4 && &bytes[..4] == b"MSCF" {
        return SniffedKind::Cab;
    }
    if bytes.len() >= 8 && &bytes[..8] == b"!<arch>\n" {
        return SniffedKind::Deb;
    }
    if bytes.len() >= 512 && &bytes[257..262] == b"ustar" {
        return SniffedKind::Tar;
    }
    if is_safe_utf8_text(bytes) {
        if bytes.starts_with(b"#!") {
            return SniffedKind::ScriptText;
        }
        return SniffedKind::PlainText;
    }
    SniffedKind::UnknownBinary
}

fn is_safe_utf8_text(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(4096)];
    if sample.iter().any(|&b| b == 0 || (b < 0x20 && !matches!(b, b'\n' | b'\r' | b'\t'))) {
        return false;
    }
    core::str::from_utf8(sample).is_ok()
}

/// Read-only bounded ZIP central-directory listing (no decompression, strict traversal rejection).
pub fn list_zip_entries(
    bytes: &[u8],
    max_entries: usize,
) -> Result<(Vec<ArchiveEntry>, bool), ArchiveParseError> {
    if bytes.len() < 22 {
        return Err(ArchiveParseError::Corrupt);
    }
    // Locate EOCD signature `PK\x05\x06` within the last min(len, 65557) bytes.
    let search_start = bytes.len().saturating_sub(65_557);
    let mut eocd_pos = None;
    let mut pos = bytes.len() - 22;
    loop {
        if &bytes[pos..pos + 4] == b"PK\x05\x06" {
            let comment_len = u16::from_le_bytes([bytes[pos + 20], bytes[pos + 21]]) as usize;
            if pos + 22 + comment_len == bytes.len() {
                eocd_pos = Some(pos);
                break;
            }
        }
        if pos == search_start {
            break;
        }
        pos -= 1;
    }
    let eocd = eocd_pos.ok_or(ArchiveParseError::Corrupt)?;
    let total_entries = u16::from_le_bytes([bytes[eocd + 10], bytes[eocd + 11]]) as usize;
    let cd_size = u32::from_le_bytes(bytes[eocd + 12..eocd + 16].try_into().unwrap()) as usize;
    let cd_offset = u32::from_le_bytes(bytes[eocd + 16..eocd + 20].try_into().unwrap()) as usize;
    let cd_end = cd_offset.checked_add(cd_size).ok_or(ArchiveParseError::Corrupt)?;
    if cd_end > eocd {
        return Err(ArchiveParseError::Corrupt);
    }

    let mut entries = Vec::new();
    let mut off = cd_offset;
    let mut parsed = 0usize;
    let mut truncated = false;
    while parsed < total_entries {
        if off + 46 > cd_end || &bytes[off..off + 4] != b"PK\x01\x02" {
            return Err(ArchiveParseError::Corrupt);
        }
        let uncomp_size = u32::from_le_bytes(bytes[off + 24..off + 28].try_into().unwrap()) as u64;
        let name_len = u16::from_le_bytes([bytes[off + 28], bytes[off + 29]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[off + 30], bytes[off + 31]]) as usize;
        let comment_len = u16::from_le_bytes([bytes[off + 32], bytes[off + 33]]) as usize;
        let name_start = off + 46;
        let name_end = name_start.checked_add(name_len).ok_or(ArchiveParseError::Corrupt)?;
        let next_off = name_end
            .checked_add(extra_len)
            .and_then(|v| v.checked_add(comment_len))
            .ok_or(ArchiveParseError::Corrupt)?;
        if next_off > cd_end {
            return Err(ArchiveParseError::Corrupt);
        }
        let raw_name = core::str::from_utf8(&bytes[name_start..name_end])
            .map_err(|_| ArchiveParseError::Corrupt)?;
        let is_dir = raw_name.ends_with('/') || raw_name.ends_with('\\');
        let clean = validate_archive_entry_path(raw_name)?;
        if entries.len() < max_entries {
            entries.push(ArchiveEntry { name: clean, size: uncomp_size, is_dir });
        } else {
            truncated = true;
        }
        off = next_off;
        parsed += 1;
    }
    Ok((entries, truncated))
}

fn parse_octal(field: &[u8]) -> Option<u64> {
    let s = core::str::from_utf8(field).ok()?.trim_matches(|c| c == '\0' || c == ' ');
    if s.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(s, 8).ok()
}

/// Read-only bounded POSIX ustar TAR listing with path-traversal rejection.
pub fn list_tar_entries(
    bytes: &[u8],
    max_entries: usize,
) -> Result<(Vec<ArchiveEntry>, bool), ArchiveParseError> {
    if bytes.len() < 512 {
        return Err(ArchiveParseError::Corrupt);
    }
    let mut entries = Vec::new();
    let mut off = 0usize;
    let mut truncated = false;
    while off + 512 <= bytes.len() {
        let hdr = &bytes[off..off + 512];
        if hdr.iter().all(|&b| b == 0) {
            break;
        }
        if &hdr[257..262] != b"ustar" {
            return Err(ArchiveParseError::Corrupt);
        }
        let name_end = hdr[..100].iter().position(|&b| b == 0).unwrap_or(100);
        let raw_name = core::str::from_utf8(&hdr[..name_end])
            .map_err(|_| ArchiveParseError::Corrupt)?;
        let size = parse_octal(&hdr[124..136]).ok_or(ArchiveParseError::Corrupt)?;
        let typeflag = hdr[156];
        let is_dir = typeflag == b'5' || raw_name.ends_with('/');
        let clean = validate_archive_entry_path(raw_name)?;
        let blocks = (size as usize).checked_add(511).ok_or(ArchiveParseError::Corrupt)? / 512;
        let data_bytes = blocks.checked_mul(512).ok_or(ArchiveParseError::Corrupt)?;
        let next = off
            .checked_add(512)
            .and_then(|v| v.checked_add(data_bytes))
            .ok_or(ArchiveParseError::Corrupt)?;
        if next > bytes.len() {
            return Err(ArchiveParseError::Corrupt);
        }
        if entries.len() < max_entries {
            entries.push(ArchiveEntry { name: clean, size, is_dir });
        } else {
            truncated = true;
        }
        off = next;
    }
    Ok((entries, truncated))
}

/// Read-only bounded Debian `.deb` (`ar` archive) member listing.
pub fn list_deb_entries(
    bytes: &[u8],
    max_entries: usize,
) -> Result<(Vec<ArchiveEntry>, bool), ArchiveParseError> {
    if bytes.len() < 8 || &bytes[..8] != b"!<arch>\n" {
        return Err(ArchiveParseError::Corrupt);
    }
    let mut entries = Vec::new();
    let mut off = 8usize;
    let mut truncated = false;
    while off < bytes.len() {
        if off + 60 > bytes.len() {
            return Err(ArchiveParseError::Corrupt);
        }
        let hdr = &bytes[off..off + 60];
        if hdr[58] != 0x60 || hdr[59] != 0x0A {
            return Err(ArchiveParseError::Corrupt);
        }
        let raw_name = core::str::from_utf8(&hdr[0..16])
            .map_err(|_| ArchiveParseError::Corrupt)?
            .trim_end_matches(|c| c == ' ' || c == '/');
        let size_str = core::str::from_utf8(&hdr[48..58])
            .map_err(|_| ArchiveParseError::Corrupt)?
            .trim();
        let size: u64 = size_str.parse().map_err(|_| ArchiveParseError::Corrupt)?;
        let clean = validate_archive_entry_path(raw_name)?;
        let data_start = off + 60;
        let data_end = data_start
            .checked_add(size as usize)
            .ok_or(ArchiveParseError::Corrupt)?;
        if data_end > bytes.len() {
            return Err(ArchiveParseError::Corrupt);
        }
        if entries.len() < max_entries {
            entries.push(ArchiveEntry { name: clean, size, is_dir: false });
        } else {
            truncated = true;
        }
        off = data_end + (data_end & 1);
    }
    Ok((entries, truncated))
}

/// Read-only bounded Microsoft Cabinet (`MSCF`) file-table listing with traversal rejection.
pub fn list_cab_entries(
    bytes: &[u8],
    max_entries: usize,
) -> Result<(Vec<ArchiveEntry>, bool), ArchiveParseError> {
    if bytes.len() < 36 || &bytes[..4] != b"MSCF" {
        return Err(ArchiveParseError::Corrupt);
    }
    let coff_files = u32::from_le_bytes(bytes[16..20].try_into().unwrap()) as usize;
    let c_files = u16::from_le_bytes([bytes[28], bytes[29]]) as usize;
    if coff_files > bytes.len() {
        return Err(ArchiveParseError::Corrupt);
    }
    let mut entries = Vec::new();
    let mut off = coff_files;
    let mut truncated = false;
    for _ in 0..c_files {
        if off + 16 > bytes.len() {
            return Err(ArchiveParseError::Corrupt);
        }
        let cb_file = u32::from_le_bytes(bytes[off..off + 4].try_into().unwrap()) as u64;
        let name_start = off + 16;
        let nul_rel = bytes[name_start..]
            .iter()
            .take(260)
            .position(|&b| b == 0)
            .ok_or(ArchiveParseError::Corrupt)?;
        let raw_name = core::str::from_utf8(&bytes[name_start..name_start + nul_rel])
            .map_err(|_| ArchiveParseError::Corrupt)?;
        let clean = validate_archive_entry_path(raw_name)?;
        if entries.len() < max_entries {
            entries.push(ArchiveEntry { name: clean, size: cb_file, is_dir: false });
        } else {
            truncated = true;
        }
        off = name_start + nul_rel + 1;
    }
    Ok((entries, truncated))
}

#[derive(Clone, Debug)]
struct CacheSlot {
    kind: SniffedKind,
    payload: PreviewPayload,
    bytes: usize,
    last_access_ms: u64,
}

/// Bounded per-user-isolated LRU preview provider registry (`HKUX-05-09` + `HKUX-05-17`).
#[derive(Clone, Debug)]
pub struct PreviewProviderRegistry {
    policy: PreviewPolicy,
    cache: BTreeMap<PreviewCacheKey, CacheSlot>,
    used_bytes: usize,
}

impl Default for PreviewProviderRegistry {
    fn default() -> Self {
        Self::new(PreviewPolicy::default())
    }
}

impl PreviewProviderRegistry {
    pub fn new(policy: PreviewPolicy) -> Self {
        Self {
            policy,
            cache: BTreeMap::new(),
            used_bytes: 0,
        }
    }

    pub fn policy(&self) -> PreviewPolicy {
        self.policy
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.policy.enabled = enabled;
        if !enabled {
            self.clear_cache();
        }
    }

    pub fn clear_cache(&mut self) {
        self.cache.clear();
        self.used_bytes = 0;
    }

    pub fn clear_user_cache(&mut self, uid: u32) {
        let mut freed = 0usize;
        self.cache.retain(|k, slot| {
            if k.uid == uid {
                freed = freed.saturating_add(slot.bytes);
                false
            } else {
                true
            }
        });
        self.used_bytes = self.used_bytes.saturating_sub(freed);
    }

    pub fn cache_stats(&self) -> (usize, usize) {
        (self.cache.len(), self.used_bytes)
    }

    fn evict_lru_if_needed(&mut self, incoming_bytes: usize) {
        while !self.cache.is_empty()
            && (self.cache.len() >= self.policy.max_cache_entries
                || self.used_bytes.saturating_add(incoming_bytes) > self.policy.max_cache_bytes)
        {
            let oldest = self
                .cache
                .iter()
                .min_by_key(|(_, s)| s.last_access_ms)
                .map(|(k, _)| *k);
            if let Some(k) = oldest {
                if let Some(removed) = self.cache.remove(&k) {
                    self.used_bytes = self.used_bytes.saturating_sub(removed.bytes);
                }
            } else {
                break;
            }
        }
    }

    /// Generate or fetch a per-user cached read-only preview for `bytes`.
    pub fn preview(&mut self, key: PreviewCacheKey, bytes: &[u8], now_ms: u64) -> PreviewResult {
        if !self.policy.enabled {
            return PreviewResult {
                kind: SniffedKind::UnknownBinary,
                payload: PreviewPayload::Fallback {
                    icon: FallbackIcon::Disabled,
                    reason: String::from("Previews are disabled."),
                },
                from_cache: false,
            };
        }

        if let Some(slot) = self.cache.get_mut(&key) {
            slot.last_access_ms = now_ms;
            return PreviewResult {
                kind: slot.kind,
                payload: slot.payload.clone(),
                from_cache: true,
            };
        }

        if bytes.len() > self.policy.max_input_bytes {
            return PreviewResult {
                kind: SniffedKind::UnknownBinary,
                payload: PreviewPayload::Fallback {
                    icon: FallbackIcon::Oversized,
                    reason: format!(
                        "File exceeds {} byte preview limit.",
                        self.policy.max_input_bytes
                    ),
                },
                from_cache: false,
            };
        }

        let kind = sniff_mime(bytes);
        let payload = self.build_payload(kind, bytes);
        let cost = payload.approx_bytes();
        if cost <= self.policy.max_cache_bytes && self.policy.max_cache_entries > 0 {
            self.evict_lru_if_needed(cost);
            if let Some(prev) = self.cache.insert(
                key,
                CacheSlot {
                    kind,
                    payload: payload.clone(),
                    bytes: cost,
                    last_access_ms: now_ms,
                },
            ) {
                self.used_bytes = self.used_bytes.saturating_sub(prev.bytes);
            }
            self.used_bytes = self.used_bytes.saturating_add(cost);
        }

        PreviewResult { kind, payload, from_cache: false }
    }

    fn build_payload(&self, kind: SniffedKind, bytes: &[u8]) -> PreviewPayload {
        match kind {
            SniffedKind::ExecutableBinary => PreviewPayload::Fallback {
                icon: FallbackIcon::ExecutableBlocked,
                reason: String::from("Executable binary: preview disabled (strict no-execute policy)."),
            },
            SniffedKind::SevenZipUnsupported => PreviewPayload::Fallback {
                icon: FallbackIcon::UnsupportedArchive,
                reason: String::from("7z archives are not supported for inline preview."),
            },
            SniffedKind::Png => match crate::png::inspect_png(bytes) {
                Some((width, height, ct)) => {
                    let channels = match ct { 0 | 3 => 1, 4 => 2, 2 => 3, _ => 4 };
                    PreviewPayload::ImageMeta { format: "PNG", width, height, channels }
                }
                None => PreviewPayload::Fallback {
                    icon: FallbackIcon::Corrupt,
                    reason: String::from("Malformed or corrupt PNG image."),
                },
            },
            SniffedKind::Jpeg => match crate::jpeg::inspect_jpeg(bytes) {
                Some((width, height, channels)) => {
                    PreviewPayload::ImageMeta { format: "JPEG", width, height, channels }
                }
                None => PreviewPayload::Fallback {
                    icon: FallbackIcon::Corrupt,
                    reason: String::from("Malformed or unsupported JPEG image."),
                },
            },
            SniffedKind::Qoi => {
                if bytes.len() >= 22 && &bytes[..4] == b"qoif" {
                    let width = u32::from_be_bytes(bytes[4..8].try_into().unwrap()) as usize;
                    let height = u32::from_be_bytes(bytes[8..12].try_into().unwrap()) as usize;
                    let channels = bytes[12];
                    if width > 0 && height > 0 && width <= 8192 && height <= 8192 && matches!(channels, 3 | 4) {
                        return PreviewPayload::ImageMeta { format: "QOI", width, height, channels };
                    }
                }
                PreviewPayload::Fallback {
                    icon: FallbackIcon::Corrupt,
                    reason: String::from("Malformed or truncated QOI image."),
                }
            }
            SniffedKind::Zip => Self::archive_or_fallback("ZIP", list_zip_entries(bytes, self.policy.max_archive_entries)),
            SniffedKind::Tar => Self::archive_or_fallback("TAR", list_tar_entries(bytes, self.policy.max_archive_entries)),
            SniffedKind::Deb => Self::archive_or_fallback("DEB", list_deb_entries(bytes, self.policy.max_archive_entries)),
            SniffedKind::Cab => Self::archive_or_fallback("CAB", list_cab_entries(bytes, self.policy.max_archive_entries)),
            SniffedKind::PlainText | SniffedKind::ScriptText => {
                let limit = self.policy.max_text_preview_bytes.min(bytes.len());
                let mut end = limit;
                while end > 0 && core::str::from_utf8(&bytes[..end]).is_err() {
                    end -= 1;
                }
                let snippet = String::from(core::str::from_utf8(&bytes[..end]).unwrap_or(""));
                PreviewPayload::Text {
                    snippet,
                    truncated: bytes.len() > end,
                    total_bytes: bytes.len(),
                    is_script: kind == SniffedKind::ScriptText,
                }
            }
            SniffedKind::UnknownBinary => PreviewPayload::Fallback {
                icon: FallbackIcon::GenericBinary,
                reason: String::from("Binary file — no inline preview available."),
            },
        }
    }

    fn archive_or_fallback(
        format: &'static str,
        res: Result<(Vec<ArchiveEntry>, bool), ArchiveParseError>,
    ) -> PreviewPayload {
        match res {
            Ok((entries, truncated)) => PreviewPayload::ArchiveListing { format, entries, truncated },
            Err(ArchiveParseError::UnsafePathTraversal) => PreviewPayload::Fallback {
                icon: FallbackIcon::UnsafeArchive,
                reason: format!("Blocked unsafe {} archive containing path traversal.", format),
            },
            Err(ArchiveParseError::Corrupt) => PreviewPayload::Fallback {
                icon: FallbackIcon::Corrupt,
                reason: format!("Corrupt or truncated {} archive.", format),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn make_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for &(name, data) in files {
            let local_off = out.len() as u32;
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend_from_slice(&0u32.to_le_bytes()); // crc
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);

            cd.extend_from_slice(b"PK\x01\x02");
            cd.extend_from_slice(&[20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&local_off.to_le_bytes());
            cd.extend_from_slice(name.as_bytes());
        }
        let cd_off = out.len() as u32;
        let cd_len = cd.len() as u32;
        out.extend_from_slice(&cd);
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_len.to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn make_tar_entry(name: &str, data: &[u8]) -> Vec<u8> {
        let mut hdr = vec![0u8; 512];
        hdr[..name.len()].copy_from_slice(name.as_bytes());
        let size_oct = format!("{:011o}\0", data.len());
        hdr[124..136].copy_from_slice(size_oct.as_bytes());
        hdr[156] = b'0';
        hdr[257..262].copy_from_slice(b"ustar");
        let mut out = hdr;
        out.extend_from_slice(data);
        let pad = (512 - (data.len() % 512)) % 512;
        out.extend(core::iter::repeat(0u8).take(pad));
        out
    }

    #[test]
    fn hkux_05_09_and_17_magic_sniff_no_exec_images_and_safe_archives() {
        let mut reg = PreviewProviderRegistry::default();

        // ELF and PE binaries are strictly blocked (no-exec policy)
        let r_elf = reg.preview(PreviewCacheKey { file_id: 1, version: 1, uid: 1000 }, b"\x7FELF\x02\x01\x01\x00", 10);
        assert_eq!(r_elf.kind, SniffedKind::ExecutableBinary);
        assert!(matches!(r_elf.payload, PreviewPayload::Fallback { icon: FallbackIcon::ExecutableBlocked, .. }));
        let r_pe = reg.preview(PreviewCacheKey { file_id: 2, version: 1, uid: 1000 }, b"MZ\x90\x00\x03\x00", 11);
        assert!(matches!(r_pe.payload, PreviewPayload::Fallback { icon: FallbackIcon::ExecutableBlocked, .. }));

        // Shebang script previewed strictly as read-only text (is_script = true)
        let r_sh = reg.preview(PreviewCacheKey { file_id: 3, version: 1, uid: 1000 }, b"#!/bin/sh\necho hi\n", 12);
        assert_eq!(r_sh.kind, SniffedKind::ScriptText);
        assert!(matches!(r_sh.payload, PreviewPayload::Text { is_script: true, .. }));

        // PNG image metadata via pure::png::inspect_png
        let png = crate::png::encode_rgb(4, 3, &[0x42u8; 4 * 3 * 3]).unwrap();
        let r_png = reg.preview(PreviewCacheKey { file_id: 4, version: 1, uid: 1000 }, &png, 13);
        assert_eq!(r_png.payload, PreviewPayload::ImageMeta { format: "PNG", width: 4, height: 3, channels: 3 });

        // Safe ZIP listing + honest 7z unsupported
        let zip = make_zip(&[("docs/readme.txt", b"hello"), ("src/main.rs", b"fn main(){}")]);
        let r_zip = reg.preview(PreviewCacheKey { file_id: 5, version: 1, uid: 1000 }, &zip, 14);
        match r_zip.payload {
            PreviewPayload::ArchiveListing { format, entries, truncated } => {
                assert_eq!(format, "ZIP");
                assert!(!truncated);
                assert_eq!(entries.len(), 2);
                assert_eq!(entries[0].name, "docs/readme.txt");
            }
            other => panic!("expected ZIP listing, got {:?}", other),
        }

        // Safe TAR listing
        let mut tar = make_tar_entry("pkg/info.txt", b"abc");
        tar.extend_from_slice(&[0u8; 512]);
        let r_tar = reg.preview(PreviewCacheKey { file_id: 6, version: 1, uid: 1000 }, &tar, 15);
        assert!(matches!(r_tar.payload, PreviewPayload::ArchiveListing { format: "TAR", .. }));

        // Safe DEB listing
        let mut deb = b"!<arch>\n".to_vec();
        let mut ar_hdr = [b' '; 60];
        ar_hdr[0..13].copy_from_slice(b"debian-binary");
        ar_hdr[48..49].copy_from_slice(b"4");
        ar_hdr[58] = 0x60; ar_hdr[59] = 0x0A;
        deb.extend_from_slice(&ar_hdr);
        deb.extend_from_slice(b"2.0\n");
        let r_deb = reg.preview(PreviewCacheKey { file_id: 7, version: 1, uid: 1000 }, &deb, 16);
        assert!(matches!(r_deb.payload, PreviewPayload::ArchiveListing { format: "DEB", .. }));

        // 7z honestly reported unsupported
        let r_7z = reg.preview(PreviewCacheKey { file_id: 8, version: 1, uid: 1000 }, b"7z\xBC\xAF\x27\x1C\x00\x04", 17);
        assert!(matches!(r_7z.payload, PreviewPayload::Fallback { icon: FallbackIcon::UnsupportedArchive, .. }));
    }

    #[test]
    fn hkux_05_09_and_17_blocks_traversal_corrupt_oversized_and_isolates_user_cache() {
        let mut reg = PreviewProviderRegistry::new(PreviewPolicy {
            max_input_bytes: 2048,
            max_cache_entries: 4,
            ..PreviewPolicy::default()
        });

        // ZIP path traversal (`../`) blocked with UnsafeArchive fallback
        let evil_zip = make_zip(&[("../etc/passwd", b"x")]);
        let r_evil = reg.preview(PreviewCacheKey { file_id: 10, version: 1, uid: 1000 }, &evil_zip, 1);
        assert!(matches!(r_evil.payload, PreviewPayload::Fallback { icon: FallbackIcon::UnsafeArchive, .. }));

        // TAR absolute path blocked
        let evil_tar = make_tar_entry("/home/.hkos/login", b"secret");
        let r_evil_tar = reg.preview(PreviewCacheKey { file_id: 11, version: 1, uid: 1000 }, &evil_tar, 2);
        assert!(matches!(r_evil_tar.payload, PreviewPayload::Fallback { icon: FallbackIcon::UnsafeArchive, .. }));

        // Corrupt ZIP & oversized input fall back gracefully without panicking
        let r_corrupt = reg.preview(PreviewCacheKey { file_id: 12, version: 1, uid: 1000 }, b"PK\x03\x04broken", 3);
        assert!(matches!(r_corrupt.payload, PreviewPayload::Fallback { icon: FallbackIcon::Corrupt, .. }));
        let huge = vec![b'A'; 4096];
        let r_huge = reg.preview(PreviewCacheKey { file_id: 13, version: 1, uid: 1000 }, &huge, 4);
        assert!(matches!(r_huge.payload, PreviewPayload::Fallback { icon: FallbackIcon::Oversized, .. }));

        // Per-user cache isolation: uid 1000 cache entry MUST NOT be served to uid 1001
        let k1 = PreviewCacheKey { file_id: 50, version: 1, uid: 1000 };
        let k2 = PreviewCacheKey { file_id: 50, version: 1, uid: 1001 };
        let first = reg.preview(k1, b"user1000-secret", 10);
        assert!(!first.from_cache);
        let hit = reg.preview(k1, b"ignored-on-cache-hit", 11);
        assert!(hit.from_cache);
        let other = reg.preview(k2, b"user1001-data", 12);
        assert!(!other.from_cache);
        assert!(matches!(other.payload, PreviewPayload::Text { ref snippet, .. } if snippet == "user1001-data"));

        // Clear single user cache leaves other user's cache intact; disable clears all
        reg.clear_user_cache(1000);
        assert!(!reg.preview(k1, b"fresh", 13).from_cache);
        assert!(reg.preview(k2, b"ignored", 14).from_cache);

        reg.set_enabled(false);
        assert_eq!(reg.cache_stats(), (0, 0));
        let dis = reg.preview(k2, b"hello", 15);
        assert!(matches!(dis.payload, PreviewPayload::Fallback { icon: FallbackIcon::Disabled, .. }));

        // Verify sample PNG and JPEG decode and aspect-preserving thumbnail scaling
        let png = sample_png_bytes();
        let (fmt_p, ow_p, oh_p, tw_p, th_p, px_p) = decode_scaled_thumbnail(&png, 24).expect("sample png thumb");
        assert_eq!((fmt_p, ow_p, oh_p, tw_p, th_p, px_p.len()), ("PNG", 48, 32, 24, 16, 24 * 16));
        let jpg = sample_jpeg_bytes();
        let (fmt_j, ow_j, oh_j, tw_j, th_j, px_j) = decode_scaled_thumbnail(&jpg, 16).expect("sample jpg thumb");
        assert_eq!((fmt_j, ow_j, oh_j, tw_j, th_j, px_j.len()), ("JPEG", 32, 24, 16, 12, 16 * 12));
    }
}
