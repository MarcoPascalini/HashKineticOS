// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Web browser sandbox & origin/TLS/clipboard/audio/download policy (ST-DESK-03).
//! Pure `no_std` + `alloc` model with checked arithmetic and zero `unsafe`.

#[cfg(test)]
extern crate alloc;

use alloc::{collections::BTreeMap, string::String, vec::Vec};

/// Maximum length of a sanitized download filename in bytes.
pub const MAX_DOWNLOAD_FILENAME_LEN: usize = 128;

/// Official HashKineticOS website URL.
pub const OFFICIAL_OS_WEBSITE: &str = "https://hashkinetic.com";

/// Prebaked default web browser homepage URL.
pub const DEFAULT_BROWSER_HOMEPAGE: &str = "https://www.youtube.com/@quantum-alchemy";

/// Returns the validated HTTPS security `Origin` for [`OFFICIAL_OS_WEBSITE`].
pub fn default_homepage_origin() -> Origin {
    let origin = Origin::parse(OFFICIAL_OS_WEBSITE)
        .expect("OFFICIAL_OS_WEBSITE must be a valid HTTPS origin");
    debug_assert!(origin.is_secure());
    origin
}

/// Returns the validated HTTPS security `Origin` for [`DEFAULT_BROWSER_HOMEPAGE`].
pub fn default_browser_homepage_origin() -> Origin {
    let origin = Origin::parse(DEFAULT_BROWSER_HOMEPAGE)
        .expect("DEFAULT_BROWSER_HOMEPAGE must be a valid HTTPS origin");
    debug_assert!(origin.is_secure());
    origin
}

/// Errors returned by origin parsing, tab sandboxing, and broker policy gates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SandboxError {
    InvalidOrigin,
    InvalidSandboxCaps,
    InsecureOriginRefused,
    MixedContentRefused,
    CrossOriginIsolated,
    MemoryQuotaExceeded,
    PermissionDenied,
    UserGestureRequired,
    InvalidDownloadFilename,
}

/// Supported web origin schemes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Scheme {
    Http,
    Https,
}

impl Scheme {
    pub const fn default_port(self) -> u16 {
        match self {
            Scheme::Http => 80,
            Scheme::Https => 443,
        }
    }

    pub const fn is_secure(self) -> bool {
        matches!(self, Scheme::Https)
    }
}

/// Strict web security origin: `(scheme, normalized_host, port)`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Origin {
    pub scheme: Scheme,
    pub host: String,
    pub port: u16,
}

impl Origin {
    /// Strictly parse an `http://` or `https://` URL into its security `Origin`.
    pub fn parse(url: &str) -> Result<Self, SandboxError> {
        let (scheme, rest) = if url.len() >= 8 && url[..8].eq_ignore_ascii_case("https://") {
            (Scheme::Https, &url[8..])
        } else if url.len() >= 7 && url[..7].eq_ignore_ascii_case("http://") {
            (Scheme::Http, &url[7..])
        } else {
            return Err(SandboxError::InvalidOrigin);
        };

        let authority_end = rest
            .bytes()
            .position(|b| b == b'/' || b == b'?' || b == b'#')
            .unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        if authority.is_empty()
            || authority.bytes().any(|b| b == b'@' || b <= 0x20 || b >= 0x7f)
        {
            return Err(SandboxError::InvalidOrigin);
        }

        let (raw_host, port) = if let Some(colon) = authority.rfind(':') {
            let host_part = &authority[..colon];
            let port_part = &authority[colon + 1..];
            if port_part.is_empty() || !port_part.bytes().all(|b| b.is_ascii_digit()) {
                return Err(SandboxError::InvalidOrigin);
            }
            let parsed_port = parse_u16_checked(port_part)?;
            if parsed_port == 0 {
                return Err(SandboxError::InvalidOrigin);
            }
            (host_part, parsed_port)
        } else {
            (authority, scheme.default_port())
        };

        let host = normalize_host(raw_host)?;
        Ok(Self { scheme, host, port })
    }

    pub fn same_origin(&self, other: &Self) -> bool {
        self.scheme == other.scheme && self.host == other.host && self.port == other.port
    }

    pub const fn is_secure(&self) -> bool {
        self.scheme.is_secure()
    }
}

fn parse_u16_checked(s: &str) -> Result<u16, SandboxError> {
    let mut acc: u16 = 0;
    for b in s.bytes() {
        let digit = u16::from(b.checked_sub(b'0').ok_or(SandboxError::InvalidOrigin)?);
        acc = acc
            .checked_mul(10)
            .and_then(|v| v.checked_add(digit))
            .ok_or(SandboxError::InvalidOrigin)?;
    }
    Ok(acc)
}

fn normalize_host(raw: &str) -> Result<String, SandboxError> {
    if raw.is_empty() || raw.len() > 253 || raw.starts_with('.') || raw.ends_with('.') {
        return Err(SandboxError::InvalidOrigin);
    }
    let mut out = String::with_capacity(raw.len());
    let mut prev_dot = false;
    for label in raw.split('.') {
        if label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
        {
            return Err(SandboxError::InvalidOrigin);
        }
        if prev_dot {
            out.push('.');
        }
        for b in label.bytes() {
            if !(b.is_ascii_alphanumeric() || b == b'-') {
                return Err(SandboxError::InvalidOrigin);
            }
            out.push(char::from(b.to_ascii_lowercase()));
        }
        prev_dot = true;
    }
    Ok(out)
}

/// Capability limits enforced on every isolated browser tab process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabSandboxCaps {
    pub raw_fs: bool,
    pub raw_sockets: bool,
    pub memory_quota_bytes: u64,
    pub https_only: bool,
    pub allow_mixed_content: bool,
}

impl TabSandboxCaps {
    /// Standard isolated tab capabilities: no raw FS, no raw sockets, no mixed content.
    pub const fn isolated(memory_quota_bytes: u64, https_only: bool) -> Self {
        Self {
            raw_fs: false,
            raw_sockets: false,
            memory_quota_bytes,
            https_only,
            allow_mixed_content: false,
        }
    }

    pub const fn validate(&self) -> Result<(), SandboxError> {
        if self.raw_fs || self.raw_sockets || self.memory_quota_bytes == 0 {
            return Err(SandboxError::InvalidSandboxCaps);
        }
        Ok(())
    }
}

/// Site-isolated browser tab process state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabProcess {
    pub tab_id: u64,
    pub locked_origin: Origin,
    pub caps: TabSandboxCaps,
    pub memory_used_bytes: u64,
}

impl TabProcess {
    pub fn spawn(tab_id: u64, origin: Origin, caps: TabSandboxCaps) -> Result<Self, SandboxError> {
        caps.validate()?;
        if caps.https_only && !origin.is_secure() {
            return Err(SandboxError::InsecureOriginRefused);
        }
        Ok(Self {
            tab_id,
            locked_origin: origin,
            caps,
            memory_used_bytes: 0,
        })
    }

    pub fn allocate(&mut self, bytes: u64) -> Result<u64, SandboxError> {
        let next = self
            .memory_used_bytes
            .checked_add(bytes)
            .ok_or(SandboxError::MemoryQuotaExceeded)?;
        if next > self.caps.memory_quota_bytes {
            return Err(SandboxError::MemoryQuotaExceeded);
        }
        self.memory_used_bytes = next;
        Ok(next)
    }

    pub fn deallocate(&mut self, bytes: u64) {
        self.memory_used_bytes = self.memory_used_bytes.saturating_sub(bytes);
    }

    /// Enforce site isolation and HTTPS-only policy on top-level navigation.
    pub fn check_navigation(&self, target: &Origin) -> Result<(), SandboxError> {
        if self.caps.https_only && !target.is_secure() {
            return Err(SandboxError::InsecureOriginRefused);
        }
        if !self.locked_origin.same_origin(target) {
            return Err(SandboxError::CrossOriginIsolated);
        }
        Ok(())
    }

    /// Enforce HTTPS-only and mixed-content refusal for subresource fetches.
    pub fn check_subresource(&self, target: &Origin) -> Result<(), SandboxError> {
        if self.locked_origin.is_secure() && !target.is_secure() && !self.caps.allow_mixed_content {
            return Err(SandboxError::MixedContentRefused);
        }
        if self.caps.https_only && !target.is_secure() {
            return Err(SandboxError::InsecureOriginRefused);
        }
        Ok(())
    }
}

/// Origin-scoped broker permissions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PermissionKind {
    ClipboardRead,
    ClipboardWrite,
    AudioOutput,
    Notifications,
    Downloads,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionDecision {
    Allow,
    Deny,
}

/// Privileged browser broker mediating origin-scoped permissions and downloads.
#[derive(Debug, Default)]
pub struct BrowserBroker {
    permissions: BTreeMap<(Origin, PermissionKind), PermissionDecision>,
}

impl BrowserBroker {
    pub const fn new() -> Self {
        Self {
            permissions: BTreeMap::new(),
        }
    }

    pub fn set_permission(
        &mut self,
        origin: Origin,
        kind: PermissionKind,
        decision: PermissionDecision,
    ) {
        self.permissions.insert((origin, kind), decision);
    }

    pub fn permission_for(&self, origin: &Origin, kind: PermissionKind) -> PermissionDecision {
        self.permissions
            .get(&(origin.clone(), kind))
            .copied()
            .unwrap_or(PermissionDecision::Deny)
    }

    /// Gate clipboard access: requires user gesture, secure origin, and origin permission.
    pub fn request_clipboard(
        &self,
        tab: &TabProcess,
        write: bool,
        user_gesture: bool,
    ) -> Result<(), SandboxError> {
        if !user_gesture {
            return Err(SandboxError::UserGestureRequired);
        }
        if !tab.locked_origin.is_secure() {
            return Err(SandboxError::InsecureOriginRefused);
        }
        let kind = if write {
            PermissionKind::ClipboardWrite
        } else {
            PermissionKind::ClipboardRead
        };
        self.require_allow(&tab.locked_origin, kind)
    }

    /// Gate audio output by origin permission.
    pub fn request_audio(&self, tab: &TabProcess) -> Result<(), SandboxError> {
        self.require_allow(&tab.locked_origin, PermissionKind::AudioOutput)
    }

    /// Gate notifications: requires secure origin and origin permission.
    pub fn request_notification(&self, tab: &TabProcess) -> Result<(), SandboxError> {
        if !tab.locked_origin.is_secure() {
            return Err(SandboxError::InsecureOriginRefused);
        }
        self.require_allow(&tab.locked_origin, PermissionKind::Notifications)
    }

    /// Gate downloads: requires user gesture, origin permission, and safe filename.
    pub fn request_download(
        &self,
        tab: &TabProcess,
        raw_filename: &str,
        user_gesture: bool,
    ) -> Result<String, SandboxError> {
        if !user_gesture {
            return Err(SandboxError::UserGestureRequired);
        }
        self.require_allow(&tab.locked_origin, PermissionKind::Downloads)?;
        sanitize_download_filename(raw_filename)
    }

    fn require_allow(&self, origin: &Origin, kind: PermissionKind) -> Result<(), SandboxError> {
        match self.permission_for(origin, kind) {
            PermissionDecision::Allow => Ok(()),
            PermissionDecision::Deny => Err(SandboxError::PermissionDenied),
        }
    }
}

/// Sanitize a download filename against `..`, path separators, and control characters.
pub fn sanitize_download_filename(raw: &str) -> Result<String, SandboxError> {
    if raw.is_empty()
        || raw.contains("..")
        || raw.bytes().any(|b| b == b'/' || b == b'\\' || b == 0 || b < 0x20 || b == 0x7f)
    {
        return Err(SandboxError::InvalidDownloadFilename);
    }
    let trimmed = raw.trim_matches(|c: char| c == ' ' || c == '.');
    if trimmed.is_empty() || trimmed.len() > MAX_DOWNLOAD_FILENAME_LEN {
        return Err(SandboxError::InvalidDownloadFilename);
    }
    let mut out = Vec::with_capacity(trimmed.len());
    for b in trimmed.bytes() {
        let safe = if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b' ') {
            b
        } else {
            b'_'
        };
        out.push(safe);
    }
    String::from_utf8(out).map_err(|_| SandboxError::InvalidDownloadFilename)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_parsing_and_same_origin_isolation() {
        let a = Origin::parse("HTTPS://Example.COM/path?q=1#frag").unwrap();
        let b = Origin::parse("https://example.com:443/other").unwrap();
        let c = Origin::parse("https://example.com:8443/").unwrap();
        let d = Origin::parse("http://example.com/").unwrap();

        assert!(a.same_origin(&b));
        assert!(!a.same_origin(&c));
        assert!(!a.same_origin(&d));
        assert_eq!(d.port, 80);

        assert_eq!(Origin::parse("file:///etc/passwd"), Err(SandboxError::InvalidOrigin));
        assert_eq!(Origin::parse("javascript:alert(1)"), Err(SandboxError::InvalidOrigin));
        assert_eq!(Origin::parse("https://user@example.com/"), Err(SandboxError::InvalidOrigin));
        assert_eq!(Origin::parse("https://example.com:0/"), Err(SandboxError::InvalidOrigin));
        assert_eq!(Origin::parse("https://example.com:99999/"), Err(SandboxError::InvalidOrigin));
        assert_eq!(Origin::parse("https://a..b.com/"), Err(SandboxError::InvalidOrigin));
    }

    #[test]
    fn tab_sandbox_caps_quota_and_tls_mixed_content() {
        let https_origin = Origin::parse("https://app.example/").unwrap();
        let http_origin = Origin::parse("http://app.example/").unwrap();
        let other_https = Origin::parse("https://evil.example/").unwrap();

        let bad_caps = TabSandboxCaps {
            raw_fs: true,
            ..TabSandboxCaps::isolated(1024, true)
        };
        assert_eq!(
            TabProcess::spawn(1, https_origin.clone(), bad_caps),
            Err(SandboxError::InvalidSandboxCaps)
        );
        assert_eq!(
            TabProcess::spawn(2, http_origin.clone(), TabSandboxCaps::isolated(1024, true)),
            Err(SandboxError::InsecureOriginRefused)
        );

        let mut tab =
            TabProcess::spawn(3, https_origin.clone(), TabSandboxCaps::isolated(1024, true))
                .unwrap();
        assert_eq!(tab.allocate(512), Ok(512));
        assert_eq!(tab.allocate(513), Err(SandboxError::MemoryQuotaExceeded));
        assert_eq!(tab.allocate(u64::MAX), Err(SandboxError::MemoryQuotaExceeded));
        tab.deallocate(256);
        assert_eq!(tab.memory_used_bytes, 256);

        assert_eq!(tab.check_navigation(&https_origin), Ok(()));
        assert_eq!(tab.check_navigation(&other_https), Err(SandboxError::CrossOriginIsolated));
        assert_eq!(tab.check_subresource(&http_origin), Err(SandboxError::MixedContentRefused));
        assert_eq!(tab.check_subresource(&other_https), Ok(()));
    }

    #[test]
    fn broker_origin_permissions_and_gestures() {
        let o1 = Origin::parse("https://docs.example/").unwrap();
        let o2 = Origin::parse("https://other.example/").unwrap();
        let t1 = TabProcess::spawn(1, o1.clone(), TabSandboxCaps::isolated(4096, true)).unwrap();
        let t2 = TabProcess::spawn(2, o2, TabSandboxCaps::isolated(4096, true)).unwrap();

        let mut broker = BrowserBroker::new();
        assert_eq!(broker.request_clipboard(&t1, true, false), Err(SandboxError::UserGestureRequired));
        assert_eq!(broker.request_clipboard(&t1, true, true), Err(SandboxError::PermissionDenied));
        assert_eq!(broker.request_audio(&t1), Err(SandboxError::PermissionDenied));

        broker.set_permission(o1.clone(), PermissionKind::ClipboardWrite, PermissionDecision::Allow);
        broker.set_permission(o1.clone(), PermissionKind::AudioOutput, PermissionDecision::Allow);
        broker.set_permission(o1, PermissionKind::Notifications, PermissionDecision::Allow);

        assert_eq!(broker.request_clipboard(&t1, true, true), Ok(()));
        assert_eq!(broker.request_clipboard(&t1, false, true), Err(SandboxError::PermissionDenied));
        assert_eq!(broker.request_clipboard(&t2, true, true), Err(SandboxError::PermissionDenied));
        assert_eq!(broker.request_audio(&t1), Ok(()));
        assert_eq!(broker.request_audio(&t2), Err(SandboxError::PermissionDenied));
        assert_eq!(broker.request_notification(&t1), Ok(()));
    }

    #[test]
    fn download_gate_and_filename_sanitization() {
        let origin = Origin::parse("https://files.example/").unwrap();
        let tab = TabProcess::spawn(1, origin.clone(), TabSandboxCaps::isolated(4096, true)).unwrap();
        let mut broker = BrowserBroker::new();
        broker.set_permission(origin, PermissionKind::Downloads, PermissionDecision::Allow);

        assert_eq!(
            broker.request_download(&tab, "report.pdf", false),
            Err(SandboxError::UserGestureRequired)
        );
        assert_eq!(
            broker.request_download(&tab, "report (final).pdf", true),
            Ok(String::from("report _final_.pdf"))
        );
        assert_eq!(
            broker.request_download(&tab, "../etc/passwd", true),
            Err(SandboxError::InvalidDownloadFilename)
        );
        assert_eq!(
            broker.request_download(&tab, "dir\\evil.exe", true),
            Err(SandboxError::InvalidDownloadFilename)
        );
        assert_eq!(
            broker.request_download(&tab, "a..b.txt", true),
            Err(SandboxError::InvalidDownloadFilename)
        );
        assert_eq!(
            broker.request_download(&tab, "...", true),
            Err(SandboxError::InvalidDownloadFilename)
        );
    }

    #[test]
    fn official_os_website_homepage_origin_is_validated_https() {
        assert_eq!(OFFICIAL_OS_WEBSITE, "https://hashkinetic.com");
        let home = default_homepage_origin();
        assert_eq!(home.scheme, Scheme::Https);
        assert_eq!(home.host, "hashkinetic.com");
        assert_eq!(home.port, 443);
        assert!(home.is_secure());
        let tab = TabProcess::spawn(99, home.clone(), TabSandboxCaps::isolated(4096, true)).unwrap();
        assert_eq!(tab.check_navigation(&home), Ok(()));
    }

    #[test]
    fn prebaked_browser_homepage_origin_is_validated_https() {
        assert_eq!(DEFAULT_BROWSER_HOMEPAGE, "https://www.youtube.com/@quantum-alchemy");
        let home = default_browser_homepage_origin();
        assert_eq!(home.scheme, Scheme::Https);
        assert_eq!(home.host, "www.youtube.com");
        assert_eq!(home.port, 443);
        assert!(home.is_secure());
        let tab = TabProcess::spawn(100, home.clone(), TabSandboxCaps::isolated(4096, true)).unwrap();
        assert_eq!(tab.check_navigation(&home), Ok(()));
    }
}
