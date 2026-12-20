// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Permission-aware cross-ABI clipboard and drag-and-drop broker (`HKUX-04-09`, `HKUX-04-16`).
//!
//! Translates between canonical MIME (`text/plain;charset=utf-8`, `text/uri-list`, `image/png`),
//! Win32 clipboard formats (`CF_UNICODETEXT`, `CF_HDROP`, `CF_DIB`), and X11/Wayland offers,
//! enforcing session isolation, payload size caps, safe URI/path traversal validation,
//! delayed rendering with graceful owner-exit cleanup, sensitive/password exclusion, and
//! drag-and-drop action negotiation.
//!
//! Pure `#![no_std]` + `alloc` logic: zero floating-point, zero `unsafe`, zero panics.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::wm_registry::{SessionId, WindowAbi, WindowHandle};

/// Default maximum clipboard or DnD payload size (16 MiB) to reject DoS blobs.
pub const DEFAULT_MAX_PAYLOAD_BYTES: usize = 16 * 1024 * 1024;
/// Default maximum number of file URIs in a single drop or clipboard offer.
pub const DEFAULT_MAX_URI_ITEMS: usize = 256;
/// Maximum byte length of a single validated drop path.
pub const MAX_DROP_PATH_BYTES: usize = 1024;
/// Maximum retained non-sensitive clipboard history entries.
pub const MAX_HISTORY_ENTRIES: usize = 32;

/// Canonical MIME-backed clipboard formats supported across Native, Win32, and Linux ABIs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CanonicalFormat {
    /// `text/plain;charset=utf-8`
    Utf8Text,
    /// `text/uri-list`
    UriList,
    /// `image/png`
    PngImage,
}

/// Win32 standard clipboard format IDs (`CF_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u32)]
pub enum Win32Format {
    CfDib = 8,
    CfUnicodeText = 13,
    CfHdrop = 15,
}

/// Linux X11 / Wayland offer representation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LinuxOfferFormat {
    WaylandUtf8Text,
    X11Utf8String,
    UriList,
    PngImage,
}

/// Target wire format requested by a clipboard consumer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WireFormat {
    Mime(CanonicalFormat),
    Win32(Win32Format),
    Linux(LinuxOfferFormat),
}

impl CanonicalFormat {
    pub const fn mime_type(self) -> &'static str {
        match self {
            Self::Utf8Text => "text/plain;charset=utf-8",
            Self::UriList => "text/uri-list",
            Self::PngImage => "image/png",
        }
    }

    pub fn from_mime(mime: &str) -> Option<Self> {
        let m = mime.trim();
        if m.eq_ignore_ascii_case("text/plain;charset=utf-8")
            || m.eq_ignore_ascii_case("text/plain")
            || m.eq_ignore_ascii_case("UTF8_STRING")
        {
            Some(Self::Utf8Text)
        } else if m.eq_ignore_ascii_case("text/uri-list") {
            Some(Self::UriList)
        } else if m.eq_ignore_ascii_case("image/png") {
            Some(Self::PngImage)
        } else {
            None
        }
    }

    pub const fn to_win32(self) -> Win32Format {
        match self {
            Self::Utf8Text => Win32Format::CfUnicodeText,
            Self::UriList => Win32Format::CfHdrop,
            Self::PngImage => Win32Format::CfDib,
        }
    }

    pub const fn from_win32(fmt: Win32Format) -> Self {
        match fmt {
            Win32Format::CfUnicodeText => Self::Utf8Text,
            Win32Format::CfHdrop => Self::UriList,
            Win32Format::CfDib => Self::PngImage,
        }
    }

    pub const fn to_wayland_mime(self) -> &'static str {
        self.mime_type()
    }

    pub const fn to_x11_atom(self) -> &'static str {
        match self {
            Self::Utf8Text => "UTF8_STRING",
            Self::UriList => "text/uri-list",
            Self::PngImage => "image/png",
        }
    }

    pub fn from_linux(fmt: LinuxOfferFormat) -> Self {
        match fmt {
            LinuxOfferFormat::WaylandUtf8Text | LinuxOfferFormat::X11Utf8String => Self::Utf8Text,
            LinuxOfferFormat::UriList => Self::UriList,
            LinuxOfferFormat::PngImage => Self::PngImage,
        }
    }
}

impl WireFormat {
    pub fn canonical(self) -> CanonicalFormat {
        match self {
            Self::Mime(c) => c,
            Self::Win32(w) => CanonicalFormat::from_win32(w),
            Self::Linux(l) => CanonicalFormat::from_linux(l),
        }
    }
}

/// Errors returned by clipboard and drag-and-drop broker operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardError {
    Empty,
    FormatUnavailable,
    CrossSessionDenied,
    CrossAbiDenied,
    FocusRequired,
    SensitiveDataDenied,
    Expired,
    PayloadTooLarge,
    TooManyUris,
    UnsafeUriOrPath,
    InvalidEncoding,
    OwnerMismatch,
    OwnerExited,
    UnknownRenderRequest,
    NoActiveDrag,
    DragActionCancelled,
    DragTargetMismatch,
}

/// Security and resource policy enforced by `ClipboardBroker`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipboardPolicy {
    pub max_payload_bytes: usize,
    pub max_uri_items: usize,
    pub allow_cross_abi: bool,
    pub require_focus_for_read: bool,
}

impl Default for ClipboardPolicy {
    fn default() -> Self {
        Self {
            max_payload_bytes: DEFAULT_MAX_PAYLOAD_BYTES,
            max_uri_items: DEFAULT_MAX_URI_ITEMS,
            allow_cross_abi: true,
            require_focus_for_read: true,
        }
    }
}

/// Encode UTF-8 string into Win32 `CF_UNICODETEXT` (UTF-16LE with trailing NUL).
pub fn utf8_to_win32_utf16le(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len().saturating_mul(2).saturating_add(2));
    for unit in text.encode_utf16() {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// Decode Win32 `CF_UNICODETEXT` (UTF-16LE, optional trailing NUL) into UTF-8.
pub fn win32_utf16le_to_utf8(bytes: &[u8]) -> Result<String, ClipboardError> {
    if bytes.len() % 2 != 0 {
        return Err(ClipboardError::InvalidEncoding);
    }
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let u = u16::from_le_bytes([pair[0], pair[1]]);
        if u == 0 {
            break;
        }
        units.push(u);
    }
    String::from_utf16(&units).map_err(|_| ClipboardError::InvalidEncoding)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn percent_decode_strict(input: &str) -> Result<String, ClipboardError> {
    let raw = input.as_bytes();
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' {
            if i + 2 >= raw.len() {
                return Err(ClipboardError::UnsafeUriOrPath);
            }
            let hi = hex_nibble(raw[i + 1]).ok_or(ClipboardError::UnsafeUriOrPath)?;
            let lo = hex_nibble(raw[i + 2]).ok_or(ClipboardError::UnsafeUriOrPath)?;
            let byte = (hi << 4) | lo;
            if byte == 0 || byte < 0x20 || byte == 0x7F {
                return Err(ClipboardError::UnsafeUriOrPath);
            }
            out.push(byte);
            i += 3;
        } else {
            if raw[i] == 0 || raw[i] < 0x20 || raw[i] == 0x7F {
                return Err(ClipboardError::UnsafeUriOrPath);
            }
            out.push(raw[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| ClipboardError::InvalidEncoding)
}

fn is_windows_reserved_name(segment: &str) -> bool {
    let trimmed = segment.trim_end_matches(|c| c == ' ' || c == '.');
    let stem = trimmed.split('.').next().unwrap_or("").trim_end_matches(' ');
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL"
            | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
            | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    )
}

/// Validate and normalize an absolute local file path for clipboard/DnD transfers.
/// Rejects path traversal (`..`), UNC/device namespaces (`\\?\`, `\\.\`, `\\host\`),
/// Windows reserved device names, control chars, and oversized paths.
pub fn validate_drop_path(raw: &str) -> Result<String, ClipboardError> {
    if raw.is_empty() || raw.len() > MAX_DROP_PATH_BYTES {
        return Err(ClipboardError::UnsafeUriOrPath);
    }
    if raw.starts_with("\\\\") || raw.starts_with("//") {
        return Err(ClipboardError::UnsafeUriOrPath);
    }
    if raw.bytes().any(|b| b == 0 || b < 0x20 || b == 0x7F) {
        return Err(ClipboardError::UnsafeUriOrPath);
    }

    // Normalize optional Windows drive prefix `C:\...` or `/C:/...` -> `/C:/...`
    let normalized_slashes = raw.replace('\\', "/");
    let bytes = normalized_slashes.as_bytes();
    let canonical = if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && bytes[2] == b'/'
    {
        alloc::format!("/{}", normalized_slashes)
    } else if normalized_slashes.starts_with('/') {
        normalized_slashes
    } else {
        return Err(ClipboardError::UnsafeUriOrPath);
    };

    let mut clean_segments: Vec<&str> = Vec::new();
    for (idx, seg) in canonical.split('/').enumerate() {
        if idx == 0 && seg.is_empty() {
            continue;
        }
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(ClipboardError::UnsafeUriOrPath);
        }
        // Allow drive designator like `C:` only as the first segment.
        let is_drive = idx == 1
            && seg.len() == 2
            && seg.as_bytes()[0].is_ascii_alphabetic()
            && seg.as_bytes()[1] == b':';
        if !is_drive {
            if seg.contains(':') || is_windows_reserved_name(seg) {
                return Err(ClipboardError::UnsafeUriOrPath);
            }
        }
        clean_segments.push(seg);
    }

    if clean_segments.is_empty() {
        return Err(ClipboardError::UnsafeUriOrPath);
    }
    // SEC-02: deny protected `/home/.hkos` system-secret paths in clipboard/DnD drop offers.
    let segs_after_drive = if clean_segments[0].len() == 2 && clean_segments[0].ends_with(':') {
        &clean_segments[1..]
    } else {
        &clean_segments[..]
    };
    if segs_after_drive.len() >= 2
        && segs_after_drive[0].eq_ignore_ascii_case("home")
        && segs_after_drive[1].eq_ignore_ascii_case(".hkos")
    {
        return Err(ClipboardError::UnsafeUriOrPath);
    }
    let out = alloc::format!("/{}", clean_segments.join("/"));
    if out.len() > MAX_DROP_PATH_BYTES {
        return Err(ClipboardError::UnsafeUriOrPath);
    }
    Ok(out)
}

/// Validate a `text/uri-list` line (`file:///...` or `file://localhost/...`), rejecting
/// remote authorities, non-`file://` schemes, percent-encoded traversal, and NUL bytes.
pub fn validate_drop_uri(uri: &str) -> Result<String, ClipboardError> {
    let trimmed = uri.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_DROP_PATH_BYTES.saturating_add(32) {
        return Err(ClipboardError::UnsafeUriOrPath);
    }
    let rest = if let Some(r) = trimmed.strip_prefix("file:///") {
        alloc::format!("/{}", r)
    } else if let Some(r) = trimmed.strip_prefix("file://localhost/") {
        alloc::format!("/{}", r)
    } else {
        return Err(ClipboardError::UnsafeUriOrPath);
    };
    let decoded = percent_decode_strict(&rest)?;
    validate_drop_path(&decoded)
}

/// Parse and strictly validate a `text/uri-list` payload (`#` comment lines ignored).
pub fn parse_and_validate_uri_list(
    raw: &str,
    max_items: usize,
) -> Result<Vec<String>, ClipboardError> {
    let mut paths = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if paths.len() >= max_items {
            return Err(ClipboardError::TooManyUris);
        }
        paths.push(validate_drop_uri(t)?);
    }
    if paths.is_empty() {
        return Err(ClipboardError::UnsafeUriOrPath);
    }
    Ok(paths)
}

/// Encode validated paths as a canonical RFC 2483 `text/uri-list` payload (`\r\n` separated).
pub fn paths_to_uri_list(paths: &[String]) -> Vec<u8> {
    let mut out = String::new();
    for p in paths {
        out.push_str("file://");
        for ch in p.chars() {
            match ch {
                ' ' => out.push_str("%20"),
                '%' => out.push_str("%25"),
                '#' => out.push_str("%23"),
                '?' => out.push_str("%3F"),
                other => out.push(other),
            }
        }
        out.push_str("\r\n");
    }
    out.into_bytes()
}

/// Encode validated paths as Win32 `CF_HDROP` UTF-16LE NUL-separated list (double-NUL terminated).
pub fn paths_to_win32_hdrop(paths: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    for p in paths {
        for unit in p.encode_utf16() {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// Decode and strictly validate a Win32 `CF_HDROP` UTF-16LE file list.
pub fn win32_hdrop_to_validated_paths(
    bytes: &[u8],
    max_items: usize,
) -> Result<Vec<String>, ClipboardError> {
    if bytes.len() < 4 || bytes.len() % 2 != 0 {
        return Err(ClipboardError::InvalidEncoding);
    }
    let mut paths = Vec::new();
    let mut cur: Vec<u16> = Vec::new();
    for pair in bytes.chunks_exact(2) {
        let u = u16::from_le_bytes([pair[0], pair[1]]);
        if u == 0 {
            if cur.is_empty() {
                break;
            }
            if paths.len() >= max_items {
                return Err(ClipboardError::TooManyUris);
            }
            let s = String::from_utf16(&cur).map_err(|_| ClipboardError::InvalidEncoding)?;
            paths.push(validate_drop_path(&s)?);
            cur.clear();
        } else {
            cur.push(u);
        }
    }
    if paths.is_empty() {
        return Err(ClipboardError::UnsafeUriOrPath);
    }
    Ok(paths)
}

/// Payload storage mode supporting immediate and delayed clipboard rendering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OfferPayload {
    Immediate(Vec<u8>),
    Delayed {
        promised_bytes: usize,
        resolved: Option<Vec<u8>>,
    },
}

/// Metadata + formats for a published clipboard or drag-and-drop selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardOffer {
    pub serial: u64,
    pub owner_session: SessionId,
    pub owner_window: WindowHandle,
    pub owner_pid: u32,
    pub owner_abi: WindowAbi,
    /// Sensitive/password exclusion flag: excluded from history, blocked for unfocused peeks,
    /// and immediately purged on owner exit or expiry.
    pub sensitive: bool,
    pub created_at_ms: u64,
    pub expires_at_ms: Option<u64>,
    pub formats: BTreeMap<CanonicalFormat, OfferPayload>,
}

/// Tracked async render request when a consumer reads an unfulfilled delayed offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingRenderRequest {
    pub request_id: u64,
    pub serial: u64,
    pub format: CanonicalFormat,
    pub requester_window: WindowHandle,
    pub requested_at_ms: u64,
}

/// Result of reading the clipboard through `ClipboardBroker::read`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardReadResult {
    Ready(Vec<u8>),
    RenderRequired {
        request_id: u64,
        owner_window: WindowHandle,
        format: CanonicalFormat,
    },
}

/// Non-sensitive clipboard history summary entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardHistoryItem {
    pub serial: u64,
    pub owner_abi: WindowAbi,
    pub format: CanonicalFormat,
    pub payload: Vec<u8>,
    pub created_at_ms: u64,
}

/// Negotiated drag-and-drop transfer action.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DndAction {
    Copy,
    Move,
    Link,
    Cancel,
}

/// Supported drag-and-drop action bitmask for source/target negotiation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct DndActionMask {
    pub copy: bool,
    pub r#move: bool,
    pub link: bool,
}

impl DndActionMask {
    pub const fn all() -> Self {
        Self { copy: true, r#move: true, link: true }
    }

    pub const fn copy_only() -> Self {
        Self { copy: true, r#move: false, link: false }
    }

    pub const fn is_empty(self) -> bool {
        !self.copy && !self.r#move && !self.link
    }

    pub fn allows(self, action: DndAction) -> bool {
        match action {
            DndAction::Copy => self.copy,
            DndAction::Move => self.r#move,
            DndAction::Link => self.link,
            DndAction::Cancel => false,
        }
    }

    /// Negotiate effective action from source + target capabilities and user preference.
    pub fn negotiate(self, target: DndActionMask, preferred: DndAction) -> DndAction {
        let both = DndActionMask {
            copy: self.copy && target.copy,
            r#move: self.r#move && target.r#move,
            link: self.link && target.link,
        };
        if preferred != DndAction::Cancel && both.allows(preferred) {
            return preferred;
        }
        if both.copy {
            DndAction::Copy
        } else if both.r#move {
            DndAction::Move
        } else if both.link {
            DndAction::Link
        } else {
            DndAction::Cancel
        }
    }
}

/// Active drag-and-drop session managed by `ClipboardBroker`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DndSession {
    pub offer: ClipboardOffer,
    pub source_actions: DndActionMask,
    pub target_window: Option<WindowHandle>,
    pub target_pid: Option<u32>,
    pub negotiated_action: DndAction,
}

/// Report of resources cleanly torn down when a process exits or window closes.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct OwnerExitCleanup {
    pub cleared_clipboard: bool,
    pub aborted_render_requests: Vec<u64>,
    pub cancelled_dnd: bool,
}

/// Permission-aware cross-ABI clipboard and drag-and-drop broker.
#[derive(Clone, Debug)]
pub struct ClipboardBroker {
    policy: ClipboardPolicy,
    next_serial: u64,
    next_request_id: u64,
    current_by_session: BTreeMap<SessionId, ClipboardOffer>,
    history_by_session: BTreeMap<SessionId, Vec<ClipboardHistoryItem>>,
    pending_renders: Vec<PendingRenderRequest>,
    active_dnd: Option<DndSession>,
}

impl Default for ClipboardBroker {
    fn default() -> Self {
        Self::new(ClipboardPolicy::default())
    }
}

impl ClipboardBroker {
    pub fn new(policy: ClipboardPolicy) -> Self {
        Self {
            policy,
            next_serial: 1,
            next_request_id: 1,
            current_by_session: BTreeMap::new(),
            history_by_session: BTreeMap::new(),
            pending_renders: Vec::new(),
            active_dnd: None,
        }
    }

    pub fn policy(&self) -> ClipboardPolicy {
        self.policy
    }

    pub fn active_offer(&self, session: SessionId) -> Option<&ClipboardOffer> {
        self.current_by_session.get(&session)
    }

    pub fn history(&self, session: SessionId) -> &[ClipboardHistoryItem] {
        self.history_by_session
            .get(&session)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn pending_render_requests(&self) -> &[PendingRenderRequest] {
        &self.pending_renders
    }

    pub fn active_dnd(&self) -> Option<&DndSession> {
        self.active_dnd.as_ref()
    }

    /// Normalize and validate an incoming wire payload into canonical bytes.
    fn ingest_payload(
        &self,
        wire: WireFormat,
        bytes: &[u8],
    ) -> Result<(CanonicalFormat, Vec<u8>), ClipboardError> {
        if bytes.len() > self.policy.max_payload_bytes {
            return Err(ClipboardError::PayloadTooLarge);
        }
        let canonical = wire.canonical();
        let data = match (wire, canonical) {
            (WireFormat::Win32(Win32Format::CfUnicodeText), _) => {
                win32_utf16le_to_utf8(bytes)?.into_bytes()
            }
            (WireFormat::Win32(Win32Format::CfHdrop), _) => {
                let paths = win32_hdrop_to_validated_paths(bytes, self.policy.max_uri_items)?;
                paths_to_uri_list(&paths)
            }
            (_, CanonicalFormat::Utf8Text) => {
                core::str::from_utf8(bytes).map_err(|_| ClipboardError::InvalidEncoding)?;
                bytes.to_vec()
            }
            (_, CanonicalFormat::UriList) => {
                let s = core::str::from_utf8(bytes).map_err(|_| ClipboardError::InvalidEncoding)?;
                let paths = parse_and_validate_uri_list(s, self.policy.max_uri_items)?;
                paths_to_uri_list(&paths)
            }
            (_, CanonicalFormat::PngImage) => {
                if bytes.is_empty() {
                    return Err(ClipboardError::InvalidEncoding);
                }
                bytes.to_vec()
            }
        };
        if data.len() > self.policy.max_payload_bytes {
            return Err(ClipboardError::PayloadTooLarge);
        }
        Ok((canonical, data))
    }

    /// Convert canonical bytes into the consumer's requested wire format.
    fn export_payload(
        &self,
        canonical: CanonicalFormat,
        data: &[u8],
        target: WireFormat,
    ) -> Result<Vec<u8>, ClipboardError> {
        let out = match (canonical, target) {
            (CanonicalFormat::Utf8Text, WireFormat::Win32(Win32Format::CfUnicodeText)) => {
                let s = core::str::from_utf8(data).map_err(|_| ClipboardError::InvalidEncoding)?;
                utf8_to_win32_utf16le(s)
            }
            (CanonicalFormat::UriList, WireFormat::Win32(Win32Format::CfHdrop)) => {
                let s = core::str::from_utf8(data).map_err(|_| ClipboardError::InvalidEncoding)?;
                let paths = parse_and_validate_uri_list(s, self.policy.max_uri_items)?;
                paths_to_win32_hdrop(&paths)
            }
            _ => data.to_vec(),
        };
        if out.len() > self.policy.max_payload_bytes {
            return Err(ClipboardError::PayloadTooLarge);
        }
        Ok(out)
    }

    /// Publish an immediate clipboard offer from Native, Win32, or Linux owner.
    /// Sensitive offers are strictly excluded from clipboard history.
    pub fn set_immediate_offer(
        &mut self,
        session: SessionId,
        owner_window: WindowHandle,
        owner_pid: u32,
        owner_abi: WindowAbi,
        wire: WireFormat,
        payload: &[u8],
        sensitive: bool,
        now_ms: u64,
        expires_at_ms: Option<u64>,
    ) -> Result<u64, ClipboardError> {
        let (canonical, data) = self.ingest_payload(wire, payload)?;
        let serial = self.alloc_serial();
        self.pending_renders.retain(|r| {
            self.current_by_session
                .get(&session)
                .map_or(true, |o| o.serial != r.serial)
        });

        let mut formats = BTreeMap::new();
        formats.insert(canonical, OfferPayload::Immediate(data.clone()));
        let offer = ClipboardOffer {
            serial,
            owner_session: session,
            owner_window,
            owner_pid,
            owner_abi,
            sensitive,
            created_at_ms: now_ms,
            expires_at_ms,
            formats,
        };
        self.current_by_session.insert(session, offer);

        if !sensitive {
            let hist = self.history_by_session.entry(session).or_default();
            hist.push(ClipboardHistoryItem {
                serial,
                owner_abi,
                format: canonical,
                payload: data,
                created_at_ms: now_ms,
            });
            if hist.len() > MAX_HISTORY_ENTRIES {
                let excess = hist.len() - MAX_HISTORY_ENTRIES;
                hist.drain(0..excess);
            }
        }
        Ok(serial)
    }

    fn alloc_serial(&mut self) -> u64 {
        let s = self.next_serial;
        self.next_serial = self.next_serial.saturating_add(1);
        s
    }

    /// Publish a delayed-rendering clipboard offer advertising formats + promised byte caps.
    pub fn set_delayed_offer(
        &mut self,
        session: SessionId,
        owner_window: WindowHandle,
        owner_pid: u32,
        owner_abi: WindowAbi,
        promised: &[(CanonicalFormat, usize)],
        sensitive: bool,
        now_ms: u64,
        expires_at_ms: Option<u64>,
    ) -> Result<u64, ClipboardError> {
        if promised.is_empty() {
            return Err(ClipboardError::FormatUnavailable);
        }
        let mut formats = BTreeMap::new();
        for &(fmt, bytes) in promised {
            if bytes > self.policy.max_payload_bytes {
                return Err(ClipboardError::PayloadTooLarge);
            }
            formats.insert(
                fmt,
                OfferPayload::Delayed {
                    promised_bytes: bytes,
                    resolved: None,
                },
            );
        }
        let serial = self.alloc_serial();
        self.pending_renders.retain(|r| {
            self.current_by_session
                .get(&session)
                .map_or(true, |o| o.serial != r.serial)
        });
        let offer = ClipboardOffer {
            serial,
            owner_session: session,
            owner_window,
            owner_pid,
            owner_abi,
            sensitive,
            created_at_ms: now_ms,
            expires_at_ms,
            formats,
        };
        self.current_by_session.insert(session, offer);
        Ok(serial)
    }

    /// Permission-aware cross-ABI clipboard read.
    /// Enforces session isolation, focus requirement, sensitive-data guard, expiry, and ABI policy.
    pub fn read(
        &mut self,
        requester_session: SessionId,
        requester_window: WindowHandle,
        requester_abi: WindowAbi,
        requester_focused: bool,
        requested: WireFormat,
        now_ms: u64,
    ) -> Result<ClipboardReadResult, ClipboardError> {
        let Some(offer) = self.current_by_session.get(&requester_session) else {
            return Err(ClipboardError::Empty);
        };
        if offer.owner_session != requester_session {
            return Err(ClipboardError::CrossSessionDenied);
        }
        if let Some(exp) = offer.expires_at_ms {
            if now_ms >= exp {
                self.current_by_session.remove(&requester_session);
                return Err(ClipboardError::Expired);
            }
        }
        if !self.policy.allow_cross_abi && offer.owner_abi != requester_abi {
            return Err(ClipboardError::CrossAbiDenied);
        }
        if offer.sensitive && !requester_focused {
            return Err(ClipboardError::SensitiveDataDenied);
        }
        if self.policy.require_focus_for_read && !requester_focused {
            return Err(ClipboardError::FocusRequired);
        }

        let canonical = requested.canonical();
        let entry = offer
            .formats
            .get(&canonical)
            .ok_or(ClipboardError::FormatUnavailable)?;

        match entry {
            OfferPayload::Immediate(bytes) => {
                let converted = self.export_payload(canonical, bytes, requested)?;
                Ok(ClipboardReadResult::Ready(converted))
            }
            OfferPayload::Delayed { resolved: Some(bytes), .. } => {
                let converted = self.export_payload(canonical, bytes, requested)?;
                Ok(ClipboardReadResult::Ready(converted))
            }
            OfferPayload::Delayed { resolved: None, .. } => {
                let req_id = self.next_request_id;
                self.next_request_id = self.next_request_id.saturating_add(1);
                let owner_window = offer.owner_window;
                let serial = offer.serial;
                self.pending_renders.push(PendingRenderRequest {
                    request_id: req_id,
                    serial,
                    format: canonical,
                    requester_window,
                    requested_at_ms: now_ms,
                });
                Ok(ClipboardReadResult::RenderRequired {
                    request_id: req_id,
                    owner_window,
                    format: canonical,
                })
            }
        }
    }

    /// Owner fulfills a pending delayed-rendering request; re-validates size and URI safety.
    pub fn fulfill_delayed_render(
        &mut self,
        session: SessionId,
        owner_window: WindowHandle,
        request_id: u64,
        wire: WireFormat,
        payload: &[u8],
    ) -> Result<(), ClipboardError> {
        let idx = self
            .pending_renders
            .iter()
            .position(|r| r.request_id == request_id)
            .ok_or(ClipboardError::UnknownRenderRequest)?;
        let req = self.pending_renders[idx];

        let (canonical, data) = self.ingest_payload(wire, payload)?;
        if canonical != req.format {
            return Err(ClipboardError::FormatUnavailable);
        }

        let offer = self
            .current_by_session
            .get_mut(&session)
            .ok_or(ClipboardError::OwnerExited)?;
        if offer.serial != req.serial || offer.owner_window != owner_window {
            return Err(ClipboardError::OwnerMismatch);
        }
        let slot = offer
            .formats
            .get_mut(&canonical)
            .ok_or(ClipboardError::FormatUnavailable)?;
        match slot {
            OfferPayload::Delayed { promised_bytes, resolved } => {
                if *promised_bytes > 0 && data.len() > *promised_bytes {
                    return Err(ClipboardError::PayloadTooLarge);
                }
                *resolved = Some(data);
            }
            OfferPayload::Immediate(_) => {}
        }
        self.pending_renders.remove(idx);
        Ok(())
    }

    /// Start a cross-ABI drag-and-drop operation, validating payload size and URI safety.
    pub fn begin_drag(
        &mut self,
        session: SessionId,
        source_window: WindowHandle,
        source_pid: u32,
        source_abi: WindowAbi,
        source_actions: DndActionMask,
        wire: WireFormat,
        payload: &[u8],
        sensitive: bool,
        now_ms: u64,
    ) -> Result<u64, ClipboardError> {
        if source_actions.is_empty() {
            return Err(ClipboardError::DragActionCancelled);
        }
        let (canonical, data) = self.ingest_payload(wire, payload)?;
        let serial = self.alloc_serial();
        let mut formats = BTreeMap::new();
        formats.insert(canonical, OfferPayload::Immediate(data));
        let offer = ClipboardOffer {
            serial,
            owner_session: session,
            owner_window: source_window,
            owner_pid: source_pid,
            owner_abi: source_abi,
            sensitive,
            created_at_ms: now_ms,
            expires_at_ms: None,
            formats,
        };
        self.active_dnd = Some(DndSession {
            offer,
            source_actions,
            target_window: None,
            target_pid: None,
            negotiated_action: DndAction::Cancel,
        });
        Ok(serial)
    }

    /// Negotiate drag-and-drop action (`Copy`/`Move`/`Link`/`Cancel`) over a hovered target.
    pub fn update_drag_target(
        &mut self,
        target_session: SessionId,
        target_window: WindowHandle,
        target_pid: u32,
        target_abi: WindowAbi,
        target_actions: DndActionMask,
        preferred: DndAction,
    ) -> Result<DndAction, ClipboardError> {
        let dnd = self.active_dnd.as_mut().ok_or(ClipboardError::NoActiveDrag)?;
        if dnd.offer.owner_session != target_session {
            return Err(ClipboardError::CrossSessionDenied);
        }
        if !self.policy.allow_cross_abi && dnd.offer.owner_abi != target_abi {
            return Err(ClipboardError::CrossAbiDenied);
        }
        let chosen = dnd.source_actions.negotiate(target_actions, preferred);
        dnd.target_window = Some(target_window);
        dnd.target_pid = Some(target_pid);
        dnd.negotiated_action = chosen;
        Ok(chosen)
    }

    /// Commit an active drag-and-drop transfer, converting payload to the target's wire format.
    pub fn commit_drop(
        &mut self,
        target_session: SessionId,
        target_window: WindowHandle,
        requested: WireFormat,
    ) -> Result<(DndAction, Vec<u8>), ClipboardError> {
        let dnd = self.active_dnd.as_ref().ok_or(ClipboardError::NoActiveDrag)?;
        if dnd.offer.owner_session != target_session {
            return Err(ClipboardError::CrossSessionDenied);
        }
        if dnd.target_window != Some(target_window) {
            return Err(ClipboardError::DragTargetMismatch);
        }
        if dnd.negotiated_action == DndAction::Cancel {
            self.active_dnd = None;
            return Err(ClipboardError::DragActionCancelled);
        }
        let canonical = requested.canonical();
        let bytes = match dnd.offer.formats.get(&canonical) {
            Some(OfferPayload::Immediate(b)) => b.as_slice(),
            _ => return Err(ClipboardError::FormatUnavailable),
        };
        let converted = self.export_payload(canonical, bytes, requested)?;
        let action = dnd.negotiated_action;
        self.active_dnd = None;
        Ok((action, converted))
    }

    /// Cancel any active drag-and-drop session.
    pub fn cancel_drag(&mut self) -> bool {
        self.active_dnd.take().is_some()
    }

    /// Gracefully clean up clipboard ownership, pending delayed renders, and active DnD
    /// when a process exits or crashes (`HKUX-04-09`, `HKUX-04-16`).
    pub fn on_owner_exit(&mut self, session: SessionId, pid: u32) -> OwnerExitCleanup {
        let mut report = OwnerExitCleanup::default();
        if let Some(offer) = self.current_by_session.get(&session) {
            if offer.owner_pid == pid {
                let serial = offer.serial;
                self.current_by_session.remove(&session);
                report.cleared_clipboard = true;
                let mut remaining = Vec::new();
                for req in self.pending_renders.drain(..) {
                    if req.serial == serial {
                        report.aborted_render_requests.push(req.request_id);
                    } else {
                        remaining.push(req);
                    }
                }
                self.pending_renders = remaining;
            }
        }
        if let Some(dnd) = self.active_dnd.as_ref() {
            let source_match = dnd.offer.owner_session == session && dnd.offer.owner_pid == pid;
            let target_match = dnd.offer.owner_session == session && dnd.target_pid == Some(pid);
            if source_match || target_match {
                self.active_dnd = None;
                report.cancelled_dnd = true;
            }
        }
        report
    }

    /// Gracefully clean up clipboard/DnD resources tied to a specific closed window handle.
    pub fn on_window_closed(&mut self, session: SessionId, handle: WindowHandle) -> OwnerExitCleanup {
        let mut report = OwnerExitCleanup::default();
        if let Some(offer) = self.current_by_session.get(&session) {
            if offer.owner_window == handle {
                let serial = offer.serial;
                self.current_by_session.remove(&session);
                report.cleared_clipboard = true;
                let mut remaining = Vec::new();
                for req in self.pending_renders.drain(..) {
                    if req.serial == serial {
                        report.aborted_render_requests.push(req.request_id);
                    } else {
                        remaining.push(req);
                    }
                }
                self.pending_renders = remaining;
            }
        }
        if let Some(dnd) = self.active_dnd.as_ref() {
            if dnd.offer.owner_window == handle || dnd.target_window == Some(handle) {
                self.active_dnd = None;
                report.cancelled_dnd = true;
            }
        }
        report
    }

    /// Purge any expired offers across all sessions (e.g., auto-expiring passwords).
    pub fn purge_expired(&mut self, now_ms: u64) -> usize {
        let expired_sessions: Vec<SessionId> = self
            .current_by_session
            .iter()
            .filter_map(|(&sid, o)| o.expires_at_ms.filter(|&exp| now_ms >= exp).map(|_| sid))
            .collect();
        let count = expired_sessions.len();
        for sid in expired_sessions {
            if let Some(old) = self.current_by_session.remove(&sid) {
                self.pending_renders.retain(|r| r.serial != old.serial);
            }
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wm_registry::WindowId;
    use alloc::vec;

    fn wh(id: u64, gen: u64) -> WindowHandle {
        WindowHandle { id: WindowId(id), generation: gen }
    }

    #[test]
    fn cross_abi_mime_win32_x11_wayland_translation_and_unicode() {
        assert_eq!(CanonicalFormat::from_mime("text/plain;charset=utf-8"), Some(CanonicalFormat::Utf8Text));
        assert_eq!(CanonicalFormat::from_mime("UTF8_STRING"), Some(CanonicalFormat::Utf8Text));
        assert_eq!(CanonicalFormat::Utf8Text.to_win32(), Win32Format::CfUnicodeText);
        assert_eq!(CanonicalFormat::UriList.to_win32(), Win32Format::CfHdrop);
        assert_eq!(CanonicalFormat::PngImage.to_win32(), Win32Format::CfDib);
        assert_eq!(CanonicalFormat::Utf8Text.to_x11_atom(), "UTF8_STRING");
        assert_eq!(CanonicalFormat::PngImage.to_wayland_mime(), "image/png");

        let mut broker = ClipboardBroker::default();
        let text = "Bună ziua! ¡Hola! HashKineticOS";
        let w_win = wh(1, 1);
        let w_lin = wh(2, 2);
        // Win32 PE32+ writes CF_UNICODETEXT; Linux ELF64 reads Wayland UTF-8 MIME.
        let win_bytes = utf8_to_win32_utf16le(text);
        broker
            .set_immediate_offer(
                SessionId(1),
                w_win,
                100,
                WindowAbi::Pe32Plus,
                WireFormat::Win32(Win32Format::CfUnicodeText),
                &win_bytes,
                false,
                1000,
                None,
            )
            .unwrap();

        let res = broker
            .read(
                SessionId(1),
                w_lin,
                WindowAbi::Elf64,
                true,
                WireFormat::Linux(LinuxOfferFormat::WaylandUtf8Text),
                1010,
            )
            .unwrap();
        assert_eq!(res, ClipboardReadResult::Ready(text.as_bytes().to_vec()));
        assert_eq!(broker.history(SessionId(1)).len(), 1);
    }

    #[test]
    fn delayed_rendering_and_owner_exit_graceful_cleanup() {
        let mut broker = ClipboardBroker::default();
        let owner = wh(10, 1);
        let reader = wh(20, 2);

        broker
            .set_delayed_offer(
                SessionId(1),
                owner,
                500,
                WindowAbi::Elf64,
                &[(CanonicalFormat::Utf8Text, 1024), (CanonicalFormat::PngImage, 4096)],
                false,
                100,
                None,
            )
            .unwrap();

        // First read requests delayed render from owner.
        let first = broker
            .read(
                SessionId(1),
                reader,
                WindowAbi::Pe32Plus,
                true,
                WireFormat::Win32(Win32Format::CfUnicodeText),
                110,
            )
            .unwrap();
        let req_id = match first {
            ClipboardReadResult::RenderRequired { request_id, owner_window, format } => {
                assert_eq!(owner_window, owner);
                assert_eq!(format, CanonicalFormat::Utf8Text);
                request_id
            }
            other => panic!("expected RenderRequired, got {:?}", other),
        };

        // Owner fulfills render -> consumer gets Win32 UTF-16LE bytes.
        broker
            .fulfill_delayed_render(
                SessionId(1),
                owner,
                req_id,
                WireFormat::Mime(CanonicalFormat::Utf8Text),
                b"LazyText",
            )
            .unwrap();
        let ready = broker
            .read(
                SessionId(1),
                reader,
                WindowAbi::Pe32Plus,
                true,
                WireFormat::Win32(Win32Format::CfUnicodeText),
                120,
            )
            .unwrap();
        assert_eq!(ready, ClipboardReadResult::Ready(utf8_to_win32_utf16le("LazyText")));

        // Request PNG delayed render, then owner crashes BEFORE fulfilling -> graceful cleanup!
        let png_req = broker
            .read(
                SessionId(1),
                reader,
                WindowAbi::Native,
                true,
                WireFormat::Mime(CanonicalFormat::PngImage),
                130,
            )
            .unwrap();
        let png_req_id = match png_req {
            ClipboardReadResult::RenderRequired { request_id, .. } => request_id,
            other => panic!("expected RenderRequired, got {:?}", other),
        };
        let cleanup = broker.on_owner_exit(SessionId(1), 500);
        assert!(cleanup.cleared_clipboard);
        assert_eq!(cleanup.aborted_render_requests, vec![png_req_id]);
        assert!(broker.pending_render_requests().is_empty());
        assert_eq!(
            broker.read(
                SessionId(1),
                reader,
                WindowAbi::Native,
                true,
                WireFormat::Mime(CanonicalFormat::PngImage),
                140,
            ),
            Err(ClipboardError::Empty)
        );
    }

    #[test]
    fn payload_size_bounds_reject_dos_blobs() {
        let policy = ClipboardPolicy {
            max_payload_bytes: 64,
            max_uri_items: 4,
            allow_cross_abi: true,
            require_focus_for_read: true,
        };
        let mut broker = ClipboardBroker::new(policy);
        let big = vec![b'A'; 65];
        assert_eq!(
            broker.set_immediate_offer(
                SessionId(1),
                wh(1, 1),
                10,
                WindowAbi::Native,
                WireFormat::Mime(CanonicalFormat::Utf8Text),
                &big,
                false,
                10,
                None,
            ),
            Err(ClipboardError::PayloadTooLarge)
        );
        assert_eq!(
            broker.set_delayed_offer(
                SessionId(1),
                wh(1, 1),
                10,
                WindowAbi::Native,
                &[(CanonicalFormat::PngImage, 65)],
                false,
                10,
                None,
            ),
            Err(ClipboardError::PayloadTooLarge)
        );
    }

    #[test]
    fn safe_uri_and_path_traversal_validation() {
        // Safe local URIs and Windows/POSIX paths pass.
        assert_eq!(
            validate_drop_uri("file:///home/alice/my%20report.txt").unwrap(),
            "/home/alice/my report.txt"
        );
        assert_eq!(
            validate_drop_uri("file://localhost/C:/Users/Alice/photo.png").unwrap(),
            "/C:/Users/Alice/photo.png"
        );
        assert_eq!(
            validate_drop_path("C:\\Users\\Alice\\doc.pdf").unwrap(),
            "/C:/Users/Alice/doc.pdf"
        );

        // Malicious traversal, remote authority, non-file scheme, NUL, UNC/device, reserved names rejected!
        for bad_uri in [
            "file:///home/alice/../../etc/passwd",
            "file:///home/alice/%2e%2e/secret",
            "file:///home/alice/a%00b.txt",
            "file://evil.host/share/payload.exe",
            "http://evil.host/file.txt",
            "javascript:alert(1)",
            "file:///C:/Users/CON.txt",
            "file:///home/NUL",
            "file:///home/alice/..\\secret",
        ] {
            assert_eq!(
                validate_drop_uri(bad_uri),
                Err(ClipboardError::UnsafeUriOrPath),
                "expected rejection for {}",
                bad_uri
            );
        }
        for bad_path in [
            "relative/path.txt",
            "../escape.txt",
            "\\\\server\\share\\file.txt",
            "\\\\?\\C:\\Windows\\System32\\cmd.exe",
            "\\\\.\\PhysicalDrive0",
            "C:\\Users\\COM1",
        ] {
            assert_eq!(
                validate_drop_path(bad_path),
                Err(ClipboardError::UnsafeUriOrPath),
                "expected rejection for {}",
                bad_path
            );
        }
    }

    #[test]
    fn sensitive_password_exclusion_expiry_and_session_isolation() {
        let mut broker = ClipboardBroker::default();
        let owner = wh(5, 1);
        let reader = wh(6, 2);
        broker
            .set_immediate_offer(
                SessionId(1),
                owner,
                99,
                WindowAbi::Native,
                WireFormat::Mime(CanonicalFormat::Utf8Text),
                b"s3cr3t-pass",
                true,
                1000,
                Some(5000),
            )
            .unwrap();

        // Excluded from history!
        assert!(broker.history(SessionId(1)).is_empty());
        // Unfocused peek rejected!
        assert_eq!(
            broker.read(
                SessionId(1),
                reader,
                WindowAbi::Pe32Plus,
                false,
                WireFormat::Mime(CanonicalFormat::Utf8Text),
                1100,
            ),
            Err(ClipboardError::SensitiveDataDenied)
        );
        // Cross-session read gets Empty (strict session isolation).
        assert_eq!(
            broker.read(
                SessionId(2),
                wh(7, 3),
                WindowAbi::Native,
                true,
                WireFormat::Mime(CanonicalFormat::Utf8Text),
                1100,
            ),
            Err(ClipboardError::Empty)
        );
        // Focused same-session read succeeds before expiry.
        assert_eq!(
            broker.read(
                SessionId(1),
                reader,
                WindowAbi::Native,
                true,
                WireFormat::Mime(CanonicalFormat::Utf8Text),
                1200,
            ),
            Ok(ClipboardReadResult::Ready(b"s3cr3t-pass".to_vec()))
        );
        // Expired password is purged on read at t >= 5000.
        assert_eq!(
            broker.read(
                SessionId(1),
                reader,
                WindowAbi::Native,
                true,
                WireFormat::Mime(CanonicalFormat::Utf8Text),
                5000,
            ),
            Err(ClipboardError::Expired)
        );
        assert!(broker.active_offer(SessionId(1)).is_none());
    }

    #[test]
    fn dnd_action_negotiation_cross_abi_drop_and_owner_exit_cancel() {
        let mut broker = ClipboardBroker::default();
        let src = wh(10, 1);
        let dst = wh(20, 2);

        // Action negotiation matrix: Copy / Move / Link / Cancel.
        let src_mask = DndActionMask { copy: true, r#move: true, link: false };
        let dst_link_only = DndActionMask { copy: false, r#move: false, link: true };
        assert_eq!(src_mask.negotiate(dst_link_only, DndAction::Link), DndAction::Cancel);
        assert_eq!(src_mask.negotiate(DndActionMask::all(), DndAction::Move), DndAction::Move);
        assert_eq!(src_mask.negotiate(DndActionMask::copy_only(), DndAction::Move), DndAction::Copy);

        // Linux ELF64 Explorer drags text/uri-list -> Win32 WOW64 app drops as CF_HDROP!
        let uri_list = b"file:///home/user/doc.txt\r\nfile:///home/user/img%201.png\r\n";
        broker
            .begin_drag(
                SessionId(1),
                src,
                300,
                WindowAbi::Elf64,
                src_mask,
                WireFormat::Linux(LinuxOfferFormat::UriList),
                uri_list,
                false,
                2000,
            )
            .unwrap();

        // Cross-session hover denied.
        assert_eq!(
            broker.update_drag_target(
                SessionId(2),
                wh(99, 9),
                999,
                WindowAbi::Native,
                DndActionMask::all(),
                DndAction::Copy,
            ),
            Err(ClipboardError::CrossSessionDenied)
        );

        let action = broker
            .update_drag_target(
                SessionId(1),
                dst,
                400,
                WindowAbi::Wow64,
                DndActionMask::all(),
                DndAction::Move,
            )
            .unwrap();
        assert_eq!(action, DndAction::Move);

        let (committed_action, hdrop_bytes) = broker
            .commit_drop(
                SessionId(1),
                dst,
                WireFormat::Win32(Win32Format::CfHdrop),
            )
            .unwrap();
        assert_eq!(committed_action, DndAction::Move);
        let decoded = win32_hdrop_to_validated_paths(&hdrop_bytes, 16).unwrap();
        assert_eq!(decoded, vec!["/home/user/doc.txt", "/home/user/img 1.png"]);
        assert!(broker.active_dnd().is_none());

        // Start a second drag and simulate source crash -> active drag cleanly cancelled.
        broker
            .begin_drag(
                SessionId(1),
                src,
                300,
                WindowAbi::Native,
                DndActionMask::copy_only(),
                WireFormat::Mime(CanonicalFormat::Utf8Text),
                b"drag-text",
                false,
                3000,
            )
            .unwrap();
        let cleanup = broker.on_owner_exit(SessionId(1), 300);
        assert!(cleanup.cancelled_dnd);
        assert!(broker.active_dnd().is_none());
    }

    #[test]
    fn sec02_rejects_trailing_space_reserved_names_and_protected_hkos_drops() {
        assert_eq!(validate_drop_path("/tmp/CON "), Err(ClipboardError::UnsafeUriOrPath));
        assert_eq!(validate_drop_path("/tmp/NUL .txt"), Err(ClipboardError::UnsafeUriOrPath));
        assert_eq!(validate_drop_path("C:\\tmp\\AUX."), Err(ClipboardError::UnsafeUriOrPath));
        assert_eq!(validate_drop_path("/home/.hkos/login"), Err(ClipboardError::UnsafeUriOrPath));
        assert_eq!(validate_drop_path("C:\\home\\.hkos\\profile-1000.conf"), Err(ClipboardError::UnsafeUriOrPath));
        assert_eq!(validate_drop_path("/home/user/notes.txt"), Ok(String::from("/home/user/notes.txt")));
    }

    #[test]
    fn hkux_03_08_screenshot_png_clipboard_copy_and_readback() {
        let mut broker = ClipboardBroker::default();
        let owner = WindowHandle { id: crate::wm_registry::WindowId(1), generation: 1 };
        let consumer = WindowHandle { id: crate::wm_registry::WindowId(2), generation: 1 };
        let rgb = [
            0xAA, 0xBB, 0xCC, 0x11, 0x22, 0x33,
            0x44, 0x55, 0x66, 0x77, 0x88, 0x99,
        ];
        let png_bytes = crate::png::encode_rgb(2, 2, &rgb).expect("encode png");
        let serial = broker
            .set_immediate_offer(
                SessionId(1),
                owner,
                1,
                WindowAbi::Native,
                WireFormat::Mime(CanonicalFormat::PngImage),
                &png_bytes,
                false,
                5000,
                None,
            )
            .expect("publish screenshot png");
        assert_eq!(serial, 1);

        // Native, Win32 (CF_DIB), and Linux (PngImage) consumers read back identical valid PNG
        for (abi, wire) in [
            (WindowAbi::Native, WireFormat::Mime(CanonicalFormat::PngImage)),
            (WindowAbi::Pe32Plus, WireFormat::Win32(Win32Format::CfDib)),
            (WindowAbi::Elf64, WireFormat::Linux(LinuxOfferFormat::PngImage)),
        ] {
            let res = broker
                .read(SessionId(1), consumer, abi, true, wire, 5010)
                .expect("read png");
            match res {
                ClipboardReadResult::Ready(bytes) => {
                    assert_eq!(bytes, png_bytes);
                    assert_eq!(crate::png::inspect_png(&bytes), Some((2, 2, 2)));
                }
                _ => panic!("expected immediate png bytes"),
            }
        }
        // Cross-session read is denied
        assert_eq!(
            broker.read(
                SessionId(2),
                consumer,
                WindowAbi::Native,
                true,
                WireFormat::Mime(CanonicalFormat::PngImage),
                5020,
            ),
            Err(ClipboardError::Empty)
        );
    }
}
