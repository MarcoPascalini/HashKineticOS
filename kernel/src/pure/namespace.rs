//! Cross-platform persona-aware namespace, path resolver, filesystem capabilities,
//! and metadata preservation planner (`no_std` + `alloc`, zero `unsafe`, zero floats).
//!
//! Covers HKUX-05-01, HKUX-05-12, and HKUX-05-13.

extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::authorization;

/// Maximum symlink indirection hops before failing with ELOOP / SymlinkLoop.
pub const MAX_SYMLINK_DEPTH: u8 = 16;
/// Standard Win32 MAX_PATH ceiling for non-extended Windows paths.
pub const WIN_MAX_PATH: usize = 260;
/// Win32 extended-length (`\\?\`) path ceiling.
pub const WIN_EXTENDED_MAX_PATH: usize = 32_767;

/// Windows file attribute bitflags.
pub const WIN_ATTR_READONLY: u32 = 0x0001;
pub const WIN_ATTR_HIDDEN: u32 = 0x0002;
pub const WIN_ATTR_SYSTEM: u32 = 0x0004;
pub const WIN_ATTR_ARCHIVE: u32 = 0x0020;

/// Calling ABI/persona controlling path parsing, display formatting, and error codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallerPersona {
    Native,
    Windows,
    Posix,
}

/// Supported local, foreign, optical, network, and virtual filesystem formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FsKind {
    Hkfs2,
    Fat12,
    Fat16,
    Fat32,
    ExFat,
    Ntfs,
    Ext4,
    Btrfs,
    Xfs,
    Iso9660,
    Smb,
    Nfs,
    Virtual,
}

impl FsKind {
    /// Whether the current HKOS kernel natively supports production writes on this format.
    pub fn supports_native_write(self) -> bool {
        matches!(self, FsKind::Hkfs2 | FsKind::Fat32 | FsKind::Virtual)
    }

    /// Timestamp granularity in nanoseconds for honest precision-loss detection.
    pub fn timestamp_granularity_ns(self) -> u64 {
        match self {
            FsKind::Fat12 | FsKind::Fat16 | FsKind::Fat32 => 2_000_000_000,
            FsKind::Iso9660 => 1_000_000_000,
            FsKind::ExFat => 10_000_000,
            FsKind::Ntfs | FsKind::Smb => 100,
            FsKind::Hkfs2 | FsKind::Ext4 | FsKind::Btrfs | FsKind::Xfs | FsKind::Nfs | FsKind::Virtual => 1,
        }
    }
}

/// Honest filesystem capability vector; never fabricates write support or file size ceilings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FsCapabilities {
    pub read: bool,
    pub write: bool,
    pub case_sensitive: bool,
    pub symlinks: bool,
    pub hardlinks: bool,
    pub posix_mode: bool,
    pub win_attrs: bool,
    pub acls: bool,
    pub alt_streams: bool,
    pub sparse: bool,
    pub max_file_size: Option<u64>,
}

impl FsCapabilities {
    /// Build honest capabilities for `kind`. Write is granted only when `mounted_writable`
    /// is true AND the backend natively supports production writes.
    pub fn honest_for(kind: FsKind, mounted_writable: bool) -> Self {
        let write = mounted_writable && kind.supports_native_write();
        match kind {
            FsKind::Hkfs2 => Self {
                read: true, write, case_sensitive: true, symlinks: true, hardlinks: true,
                posix_mode: true, win_attrs: false, acls: false, alt_streams: false,
                sparse: true, max_file_size: Some((12 + 1024 + 1024 * 1024) * 4096u64),
            },
            FsKind::Fat12 | FsKind::Fat16 | FsKind::Fat32 => Self {
                read: true, write, case_sensitive: false, symlinks: false, hardlinks: false,
                posix_mode: false, win_attrs: true, acls: false, alt_streams: false,
                sparse: false, max_file_size: Some(u32::MAX as u64),
            },
            FsKind::ExFat => Self {
                read: true, write, case_sensitive: false, symlinks: false, hardlinks: false,
                posix_mode: false, win_attrs: true, acls: false, alt_streams: false,
                sparse: false, max_file_size: Some(1u64 << 50),
            },
            FsKind::Ntfs => Self {
                read: true, write, case_sensitive: false, symlinks: true, hardlinks: true,
                posix_mode: false, win_attrs: true, acls: true, alt_streams: true,
                sparse: true, max_file_size: Some(16u64 << 40),
            },
            FsKind::Ext4 | FsKind::Btrfs | FsKind::Xfs => Self {
                read: true, write, case_sensitive: true, symlinks: true, hardlinks: true,
                posix_mode: true, win_attrs: false, acls: true, alt_streams: false,
                sparse: true, max_file_size: Some(16u64 << 40),
            },
            FsKind::Iso9660 => Self {
                read: true, write: false, case_sensitive: false, symlinks: false, hardlinks: false,
                posix_mode: false, win_attrs: false, acls: false, alt_streams: false,
                sparse: false, max_file_size: Some(u32::MAX as u64),
            },
            FsKind::Smb => Self {
                read: true, write, case_sensitive: false, symlinks: false, hardlinks: false,
                posix_mode: false, win_attrs: true, acls: true, alt_streams: true,
                sparse: true, max_file_size: None,
            },
            FsKind::Nfs => Self {
                read: true, write, case_sensitive: true, symlinks: true, hardlinks: true,
                posix_mode: true, win_attrs: false, acls: true, alt_streams: false,
                sparse: true, max_file_size: None,
            },
            FsKind::Virtual => Self {
                read: true, write, case_sensitive: true, symlinks: false, hardlinks: false,
                posix_mode: true, win_attrs: false, acls: false, alt_streams: false,
                sparse: false, max_file_size: None,
            },
        }
    }

    /// Explicitly override write capability only when a mounted provider verifies write support.
    /// Optical `Iso9660` remains permanently read-only.
    pub fn with_verified_write(mut self, kind: FsKind, writable: bool) -> Self {
        self.write = if kind == FsKind::Iso9660 { false } else { writable };
        self
    }
}

/// Stable canonical object identity strictly separated from human display paths.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CanonicalObjectId {
    pub mount_id: u64,
    pub object_id: u64,
}

/// Native HKOS namespace error category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeError {
    InvalidPath,
    ReservedDosName,
    PathTooLong,
    NotFound,
    NotADirectory,
    SymlinkLoop,
    PermissionDenied,
    ReadOnlyFilesystem,
    MountUnavailable,
    UncUnavailable,
    CrossDevice,
    AlreadyExists,
    UnsupportedOperation,
    NameCollision,
}

/// Win32 caller-specific error code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WinError(pub u32);

impl WinError {
    pub const ERROR_FILE_NOT_FOUND: Self = Self(2);
    pub const ERROR_PATH_NOT_FOUND: Self = Self(3);
    pub const ERROR_ACCESS_DENIED: Self = Self(5);
    pub const ERROR_NOT_SAME_DEVICE: Self = Self(17);
    pub const ERROR_WRITE_PROTECT: Self = Self(19);
    pub const ERROR_NOT_SUPPORTED: Self = Self(50);
    pub const ERROR_BAD_NETPATH: Self = Self(53);
    pub const ERROR_FILE_EXISTS: Self = Self(80);
    pub const ERROR_INVALID_NAME: Self = Self(123);
    pub const ERROR_ALREADY_EXISTS: Self = Self(183);
    pub const ERROR_FILENAME_EXCED_RANGE: Self = Self(206);
    pub const ERROR_DIRECTORY: Self = Self(267);
    pub const ERROR_CANT_RESOLVE_FILENAME: Self = Self(1921);
    pub const ERROR_DEVICE_NOT_AVAILABLE: Self = Self(4319);
}

/// POSIX caller-specific errno.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PosixErrno(pub i32);

impl PosixErrno {
    pub const ENOENT: Self = Self(2);
    pub const EACCES: Self = Self(13);
    pub const EEXIST: Self = Self(17);
    pub const EXDEV: Self = Self(18);
    pub const ENODEV: Self = Self(19);
    pub const ENOTDIR: Self = Self(20);
    pub const EINVAL: Self = Self(22);
    pub const EROFS: Self = Self(30);
    pub const ENAMETOOLONG: Self = Self(36);
    pub const ELOOP: Self = Self(40);
    pub const ENOTSUP: Self = Self(95);
    pub const ENETUNREACH: Self = Self(101);
}

/// Caller-specific error projection preserving native, Win32, or POSIX ABI error codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersonaErrorCode {
    Native(NativeError),
    Windows(WinError),
    Posix(PosixErrno),
}

/// Structured namespace error with both canonical cause and caller-persona code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamespaceError {
    pub native: NativeError,
    pub persona: CallerPersona,
    pub detail: String,
}

impl NamespaceError {
    pub fn new(native: NativeError, persona: CallerPersona, detail: impl Into<String>) -> Self {
        Self { native, persona, detail: detail.into() }
    }

    pub fn win_error(&self) -> WinError {
        match self.native {
            NativeError::InvalidPath | NativeError::ReservedDosName => WinError::ERROR_INVALID_NAME,
            NativeError::PathTooLong => WinError::ERROR_FILENAME_EXCED_RANGE,
            NativeError::NotFound => WinError::ERROR_FILE_NOT_FOUND,
            NativeError::NotADirectory => WinError::ERROR_DIRECTORY,
            NativeError::SymlinkLoop => WinError::ERROR_CANT_RESOLVE_FILENAME,
            NativeError::PermissionDenied => WinError::ERROR_ACCESS_DENIED,
            NativeError::ReadOnlyFilesystem => WinError::ERROR_WRITE_PROTECT,
            NativeError::MountUnavailable => WinError::ERROR_DEVICE_NOT_AVAILABLE,
            NativeError::UncUnavailable => WinError::ERROR_BAD_NETPATH,
            NativeError::CrossDevice => WinError::ERROR_NOT_SAME_DEVICE,
            NativeError::AlreadyExists | NativeError::NameCollision => WinError::ERROR_ALREADY_EXISTS,
            NativeError::UnsupportedOperation => WinError::ERROR_NOT_SUPPORTED,
        }
    }

    pub fn posix_errno(&self) -> PosixErrno {
        match self.native {
            NativeError::InvalidPath | NativeError::ReservedDosName => PosixErrno::EINVAL,
            NativeError::PathTooLong => PosixErrno::ENAMETOOLONG,
            NativeError::NotFound => PosixErrno::ENOENT,
            NativeError::NotADirectory => PosixErrno::ENOTDIR,
            NativeError::SymlinkLoop => PosixErrno::ELOOP,
            NativeError::PermissionDenied => PosixErrno::EACCES,
            NativeError::ReadOnlyFilesystem => PosixErrno::EROFS,
            NativeError::MountUnavailable => PosixErrno::ENODEV,
            NativeError::UncUnavailable => PosixErrno::ENETUNREACH,
            NativeError::CrossDevice => PosixErrno::EXDEV,
            NativeError::AlreadyExists | NativeError::NameCollision => PosixErrno::EEXIST,
            NativeError::UnsupportedOperation => PosixErrno::ENOTSUP,
        }
    }

    pub fn persona_code(&self) -> PersonaErrorCode {
        match self.persona {
            CallerPersona::Native => PersonaErrorCode::Native(self.native),
            CallerPersona::Windows => PersonaErrorCode::Windows(self.win_error()),
            CallerPersona::Posix => PersonaErrorCode::Posix(self.posix_errno()),
        }
    }
}

/// Returns `true` if `segment` matches a DOS/Win32 reserved device name
/// (`CON`, `PRN`, `AUX`, `NUL`, `COM1`..`COM9`, `LPT1`..`LPT9`), including
/// with an extension (e.g. `CON.txt`) or trailing dots/spaces.
pub fn is_dos_reserved_name(segment: &str) -> bool {
    let trimmed = segment.trim_end_matches([' ', '.']);
    if trimmed.is_empty() {
        return false;
    }
    let stem = match trimmed.find('.') {
        Some(dot) => &trimmed[..dot],
        None => trimmed,
    };
    let stem = stem.trim_end_matches(' ');
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL"
            | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
            | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    )
}

/// Returns `true` if a Windows filename component contains forbidden characters.
pub fn has_invalid_windows_chars(segment: &str) -> bool {
    segment.bytes().any(|b| {
        b < 0x20 || matches!(b, b'<' | b'>' | b':' | b'"' | b'|' | b'?' | b'*')
    })
}

/// Rich filesystem metadata used for preservation and lossy-transfer detection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileMetadata {
    pub size_bytes: u64,
    pub created_ns: Option<u64>,
    pub modified_ns: Option<u64>,
    pub accessed_ns: Option<u64>,
    pub posix_uid: Option<u32>,
    pub posix_gid: Option<u32>,
    pub posix_mode: Option<u16>,
    pub win_attrs: u32,
    pub has_acl: bool,
    pub acl_entries: Vec<String>,
    pub alt_streams: Vec<String>,
    pub is_symlink: bool,
    pub symlink_target: Option<String>,
    pub hardlink_count: u32,
    pub is_sparse: bool,
    pub xattrs: Vec<(String, Vec<u8>)>,
}

/// Category of metadata loss detected before committing a cross-filesystem transfer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetadataLossKind {
    ReadOnlyDestination,
    FileSizeExceedsLimit,
    PosixModeAndOwnership,
    WindowsAttributes,
    AccessControlList,
    AlternateDataStreams,
    SymbolicLink,
    HardLinkIdentity,
    SparseAllocation,
    ExtendedAttributes,
    TimestampPrecision,
}

/// Whether a metadata loss requires user acknowledgement (`Warning`) or blocks commit (`Blocking`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetadataLossSeverity {
    Warning,
    Blocking,
}

/// Actionable warning describing one lossy metadata conversion prior to commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetadataLossWarning {
    pub kind: MetadataLossKind,
    pub severity: MetadataLossSeverity,
    pub detail: String,
}

/// Planned destination metadata + all detected lossy conversions before committing a transfer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetadataTransferPlan {
    pub mapped: FileMetadata,
    pub warnings: Vec<MetadataLossWarning>,
    /// True when unrepresentable ACLs/modes were dropped so destination keeps its existing
    /// default security policy rather than fabricating or escalating permissions.
    pub destination_security_unchanged: bool,
}

impl MetadataTransferPlan {
    pub fn has_warnings(&self) -> bool {
        !self.warnings.is_empty()
    }

    pub fn is_blocked(&self) -> bool {
        self.warnings.iter().any(|w| w.severity == MetadataLossSeverity::Blocking)
    }

    pub fn can_commit_without_ack(&self) -> bool {
        self.warnings.is_empty()
    }
}

/// Plan metadata mapping between two capability vectors without silently altering destination security.
pub fn plan_metadata_transfer(
    src: &FileMetadata,
    _src_caps: &FsCapabilities,
    dst_caps: &FsCapabilities,
) -> MetadataTransferPlan {
    let mut mapped = src.clone();
    let mut warnings = Vec::new();
    let mut security_unchanged = true;

    if !dst_caps.write {
        warnings.push(MetadataLossWarning {
            kind: MetadataLossKind::ReadOnlyDestination,
            severity: MetadataLossSeverity::Blocking,
            detail: "destination filesystem is read-only".into(),
        });
    }
    if let Some(max_sz) = dst_caps.max_file_size {
        if src.size_bytes > max_sz {
            warnings.push(MetadataLossWarning {
                kind: MetadataLossKind::FileSizeExceedsLimit,
                severity: MetadataLossSeverity::Blocking,
                detail: format!("file size {} exceeds destination limit {}", src.size_bytes, max_sz),
            });
        }
    }
    if (src.posix_mode.is_some() || src.posix_uid.is_some() || src.posix_gid.is_some())
        && !dst_caps.posix_mode
    {
        mapped.posix_mode = None;
        mapped.posix_uid = None;
        mapped.posix_gid = None;
        security_unchanged = true;
        warnings.push(MetadataLossWarning {
            kind: MetadataLossKind::PosixModeAndOwnership,
            severity: MetadataLossSeverity::Warning,
            detail: "destination does not store POSIX mode/uid/gid; destination security unchanged".into(),
        });
    }
    if src.win_attrs != 0 && !dst_caps.win_attrs {
        mapped.win_attrs = 0;
        warnings.push(MetadataLossWarning {
            kind: MetadataLossKind::WindowsAttributes,
            severity: MetadataLossSeverity::Warning,
            detail: "destination does not store Windows file attributes".into(),
        });
    }
    if (src.has_acl || !src.acl_entries.is_empty()) && !dst_caps.acls {
        mapped.has_acl = false;
        mapped.acl_entries.clear();
        security_unchanged = true;
        warnings.push(MetadataLossWarning {
            kind: MetadataLossKind::AccessControlList,
            severity: MetadataLossSeverity::Warning,
            detail: "destination does not support ACLs; destination security policy left unchanged".into(),
        });
    }
    if !src.alt_streams.is_empty() && !dst_caps.alt_streams {
        mapped.alt_streams.clear();
        warnings.push(MetadataLossWarning {
            kind: MetadataLossKind::AlternateDataStreams,
            severity: MetadataLossSeverity::Warning,
            detail: format!("{} alternate data stream(s) cannot be represented on destination", src.alt_streams.len()),
        });
    }
    if src.is_symlink && !dst_caps.symlinks {
        mapped.is_symlink = false;
        mapped.symlink_target = None;
        warnings.push(MetadataLossWarning {
            kind: MetadataLossKind::SymbolicLink,
            severity: MetadataLossSeverity::Warning,
            detail: "destination does not support symlinks; target will not be silently copied".into(),
        });
    }
    if src.hardlink_count > 1 && !dst_caps.hardlinks {
        mapped.hardlink_count = 1;
        warnings.push(MetadataLossWarning {
            kind: MetadataLossKind::HardLinkIdentity,
            severity: MetadataLossSeverity::Warning,
            detail: "destination does not preserve hardlink identity".into(),
        });
    }
    if src.is_sparse && !dst_caps.sparse {
        mapped.is_sparse = false;
        warnings.push(MetadataLossWarning {
            kind: MetadataLossKind::SparseAllocation,
            severity: MetadataLossSeverity::Warning,
            detail: "destination does not support sparse allocation; blocks will materialize".into(),
        });
    }
    if !src.xattrs.is_empty() && !dst_caps.posix_mode {
        mapped.xattrs.clear();
        warnings.push(MetadataLossWarning {
            kind: MetadataLossKind::ExtendedAttributes,
            severity: MetadataLossSeverity::Warning,
            detail: "destination does not preserve extended attributes".into(),
        });
    }

    MetadataTransferPlan {
        mapped,
        warnings,
        destination_security_unchanged: security_unchanged,
    }
}

/// Plan metadata transfer including filesystem-specific timestamp granularity loss checks.
pub fn plan_metadata_transfer_for_fs(
    src: &FileMetadata,
    src_kind: FsKind,
    src_caps: &FsCapabilities,
    dst_kind: FsKind,
    dst_caps: &FsCapabilities,
) -> MetadataTransferPlan {
    let mut plan = plan_metadata_transfer(src, src_caps, dst_caps);
    let src_gran = src_kind.timestamp_granularity_ns();
    let dst_gran = dst_kind.timestamp_granularity_ns();
    if dst_gran > src_gran {
        let has_sub = [src.created_ns, src.modified_ns, src.accessed_ns]
            .iter()
            .flatten()
            .any(|&ts| ts % dst_gran != 0);
        if has_sub {
            plan.mapped.created_ns = src.created_ns.map(|ts| ts - (ts % dst_gran));
            plan.mapped.modified_ns = src.modified_ns.map(|ts| ts - (ts % dst_gran));
            plan.mapped.accessed_ns = src.accessed_ns.map(|ts| ts - (ts % dst_gran));
            plan.warnings.push(MetadataLossWarning {
                kind: MetadataLossKind::TimestampPrecision,
                severity: MetadataLossSeverity::Warning,
                detail: format!("timestamps truncated to {} ns granularity on destination", dst_gran),
            });
        }
    }
    plan
}

/// Registered mountpoint in the unified namespace.
/// `total_bytes` and `free_bytes` remain `None` when unknown — never fabricated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountEntry {
    pub mount_id: u64,
    pub mount_point: String,
    pub drive_letter: Option<char>,
    pub unc_root: Option<String>,
    pub fs_kind: FsKind,
    pub capabilities: FsCapabilities,
    pub available: bool,
    pub total_bytes: Option<u64>,
    pub free_bytes: Option<u64>,
}

/// Canonical filesystem node stored in a namespace resolver snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamespaceNode {
    pub id: CanonicalObjectId,
    pub parent_id: Option<CanonicalObjectId>,
    pub name: String,
    pub is_dir: bool,
    pub symlink_target: Option<String>,
    pub owner_uid: u32,
    pub group_gid: u32,
    pub mode: u16,
    pub metadata: FileMetadata,
}

/// Per-caller ABI persona, credentials, and working directories.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallerContext {
    pub persona: CallerPersona,
    pub uid: u32,
    pub gid: u32,
    pub cwd: String,
    pub drive_cwds: BTreeMap<char, String>,
}

impl CallerContext {
    pub fn new(persona: CallerPersona, uid: u32, gid: u32, cwd: &str) -> Self {
        Self {
            persona,
            uid,
            gid,
            cwd: cwd.to_string(),
            drive_cwds: BTreeMap::new(),
        }
    }

    pub fn with_drive_cwd(mut self, letter: char, canonical_dir: &str) -> Self {
        self.drive_cwds.insert(letter.to_ascii_uppercase(), canonical_dir.to_string());
        self
    }
}

/// Resolution result explicitly separating `display_path` from `object_id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedPath {
    pub display_path: String,
    pub canonical_path: String,
    pub object_id: CanonicalObjectId,
    pub mount_id: u64,
    pub fs_kind: FsKind,
    pub capabilities: FsCapabilities,
    pub is_dir: bool,
    pub trailing_sep: bool,
    pub was_extended_path: bool,
    pub resolved_symlinks: u8,
}

/// Persona-aware cross-platform namespace and path resolver.
#[derive(Clone, Debug, Default)]
pub struct NamespaceResolver {
    mounts: Vec<MountEntry>,
    nodes: Vec<NamespaceNode>,
}

impl NamespaceResolver {
    pub fn new() -> Self {
        Self { mounts: Vec::new(), nodes: Vec::new() }
    }

    pub fn add_mount(&mut self, mut mount: MountEntry) {
        if let Some(ref mut l) = mount.drive_letter {
            *l = l.to_ascii_uppercase();
        }
        if let Some(ref mut unc) = mount.unc_root {
            *unc = normalize_unc_root(unc);
        }
        mount.mount_point = normalize_mount_point(&mount.mount_point);
        self.mounts.retain(|m| m.mount_id != mount.mount_id);
        self.mounts.push(mount);
    }

    pub fn add_node(&mut self, node: NamespaceNode) {
        self.nodes.retain(|n| n.id != node.id);
        self.nodes.push(node);
    }

    pub fn mounts(&self) -> &[MountEntry] {
        &self.mounts
    }

    pub fn mount_by_id(&self, mount_id: u64) -> Option<&MountEntry> {
        self.mounts.iter().find(|m| m.mount_id == mount_id)
    }

    pub fn node_by_id(&self, id: CanonicalObjectId) -> Option<&NamespaceNode> {
        self.nodes.iter().find(|n| n.id == id)
    }

    fn mount_for_canonical(&self, canonical: &str) -> Option<&MountEntry> {
        self.mounts
            .iter()
            .filter(|m| {
                m.mount_point == "/"
                    || canonical == m.mount_point
                    || canonical
                        .strip_prefix(m.mount_point.as_str())
                        .is_some_and(|rest| rest.starts_with('/'))
            })
            .max_by_key(|m| m.mount_point.len())
    }

    fn mount_by_drive(&self, letter: char) -> Option<&MountEntry> {
        let up = letter.to_ascii_uppercase();
        self.mounts.iter().find(|m| m.drive_letter == Some(up))
    }

    fn mount_by_unc(&self, server: &str, share: &str) -> Option<&MountEntry> {
        let key = format!("\\\\{}\\{}", server.to_ascii_lowercase(), share.to_ascii_lowercase());
        self.mounts.iter().find(|m| m.unc_root.as_deref() == Some(key.as_str()))
    }

    fn root_node_of(&self, mount_id: u64) -> Option<&NamespaceNode> {
        self.nodes
            .iter()
            .find(|n| n.id.mount_id == mount_id && n.parent_id.is_none())
    }
}

struct ParsedInput {
    base_canonical: String,
    segments: Vec<String>,
    trailing_sep: bool,
    was_extended: bool,
    prefer_win_display: bool,
}

fn normalize_mount_point(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() { "/".to_string() } else { trimmed.to_string() }
}

fn normalize_unc_root(raw: &str) -> String {
    let clean = raw.trim().replace('/', "\\");
    let trimmed = clean.trim_end_matches('\\');
    trimmed.to_ascii_lowercase()
}

fn split_unc_parts(rest: &str) -> Option<(&str, &str, &str)> {
    let mut parts = rest.splitn(3, ['\\', '/']);
    let server = parts.next().unwrap_or("");
    let share = parts.next().unwrap_or("");
    let tail = parts.next().unwrap_or("");
    if server.is_empty() || share.is_empty() {
        return None;
    }
    Some((server, share, tail))
}

fn is_win_like_path(raw: &str) -> bool {
    let b = raw.as_bytes();
    raw.starts_with("\\\\?\\")
        || raw.starts_with("\\\\")
        || raw.starts_with('\\')
        || (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':')
}

impl NamespaceResolver {
    fn parse_input(&self, ctx: &CallerContext, raw: &str) -> Result<ParsedInput, NamespaceError> {
        let p = ctx.persona;
        if raw.is_empty() || raw.bytes().any(|b| b == 0) {
            return Err(NamespaceError::new(NativeError::InvalidPath, p, "empty or NUL byte in path"));
        }
        let use_win = match p {
            CallerPersona::Windows => true,
            CallerPersona::Posix => false,
            CallerPersona::Native => is_win_like_path(raw),
        };
        if use_win {
            self.parse_windows_input(ctx, raw)
        } else {
            self.parse_posix_input(ctx, raw)
        }
    }

    fn parse_posix_input(&self, ctx: &CallerContext, raw: &str) -> Result<ParsedInput, NamespaceError> {
        let p = ctx.persona;
        let trailing_sep = raw.len() > 1 && raw.ends_with('/');
        let (base_canonical, tail) = if let Some(rest) = raw.strip_prefix('/') {
            ("/".to_string(), rest)
        } else {
            (normalize_mount_point(&ctx.cwd), raw)
        };
        let mut segments = Vec::new();
        for seg in tail.split('/') {
            if seg.is_empty() {
                continue;
            }
            if seg.len() > 255 {
                return Err(NamespaceError::new(NativeError::PathTooLong, p, "POSIX filename exceeds 255 bytes"));
            }
            segments.push(seg.to_string());
        }
        Ok(ParsedInput {
            base_canonical,
            segments,
            trailing_sep,
            was_extended: false,
            prefer_win_display: false,
        })
    }

    fn parse_windows_input(&self, ctx: &CallerContext, raw: &str) -> Result<ParsedInput, NamespaceError> {
        let p = ctx.persona;
        let (was_extended, body) = if let Some(rest) = raw.strip_prefix("\\\\?\\") {
            if raw.len() > WIN_EXTENDED_MAX_PATH {
                return Err(NamespaceError::new(NativeError::PathTooLong, p, "extended path exceeds 32767 chars"));
            }
            (true, rest)
        } else {
            if p == CallerPersona::Windows && raw.len() > WIN_MAX_PATH {
                return Err(NamespaceError::new(NativeError::PathTooLong, p, "Windows path exceeds MAX_PATH (260)"));
            }
            (false, raw)
        };

        let (base_canonical, tail, trailing_sep) = if was_extended {
            if let Some(unc_rest) = body.strip_prefix("UNC\\") {
                let (srv, sh, t) = split_unc_parts(unc_rest)
                    .ok_or_else(|| NamespaceError::new(NativeError::InvalidPath, p, "malformed extended UNC path"))?;
                let m = self.mount_by_unc(srv, sh)
                    .ok_or_else(|| NamespaceError::new(NativeError::UncUnavailable, p, "UNC share is not mounted"))?;
                if !m.available {
                    return Err(NamespaceError::new(NativeError::UncUnavailable, p, "UNC share unavailable"));
                }
                (m.mount_point.clone(), t, !t.is_empty() && t.ends_with('\\'))
            } else {
                let b = body.as_bytes();
                if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
                    return Err(NamespaceError::new(NativeError::InvalidPath, p, "malformed extended drive path"));
                }
                let m = self.mount_by_drive(b[0] as char)
                    .ok_or_else(|| NamespaceError::new(NativeError::NotFound, p, "unknown drive letter"))?;
                if !m.available {
                    return Err(NamespaceError::new(NativeError::MountUnavailable, p, "drive is unavailable"));
                }
                let t = &body[3..];
                (m.mount_point.clone(), t, !t.is_empty() && t.ends_with('\\'))
            }
        } else if let Some(unc_rest) = body.strip_prefix("\\\\") {
            let (srv, sh, t) = split_unc_parts(unc_rest)
                .ok_or_else(|| NamespaceError::new(NativeError::InvalidPath, p, "malformed UNC path"))?;
            let m = self.mount_by_unc(srv, sh)
                .ok_or_else(|| NamespaceError::new(NativeError::UncUnavailable, p, "UNC share is not mounted"))?;
            if !m.available {
                return Err(NamespaceError::new(NativeError::UncUnavailable, p, "UNC share unavailable"));
            }
            (m.mount_point.clone(), t, !t.is_empty() && (t.ends_with('\\') || t.ends_with('/')))
        } else {
            let b = body.as_bytes();
            if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
                let letter = (b[0] as char).to_ascii_uppercase();
                let m = self.mount_by_drive(letter)
                    .ok_or_else(|| NamespaceError::new(NativeError::NotFound, p, "unknown drive letter"))?;
                if !m.available {
                    return Err(NamespaceError::new(NativeError::MountUnavailable, p, "drive is unavailable"));
                }
                if b.len() >= 3 && (b[2] == b'\\' || b[2] == b'/') {
                    let t = &body[3..];
                    (m.mount_point.clone(), t, !t.is_empty() && (t.ends_with('\\') || t.ends_with('/')))
                } else {
                    let t = &body[2..];
                    let base = ctx.drive_cwds.get(&letter).cloned().unwrap_or_else(|| m.mount_point.clone());
                    (normalize_mount_point(&base), t, !t.is_empty() && (t.ends_with('\\') || t.ends_with('/')))
                }
            } else if body.starts_with('\\') || body.starts_with('/') {
                let m = self.mount_for_canonical(&ctx.cwd)
                    .ok_or_else(|| NamespaceError::new(NativeError::MountUnavailable, p, "no active root mount"))?;
                let t = &body[1..];
                (m.mount_point.clone(), t, !t.is_empty() && (t.ends_with('\\') || t.ends_with('/')))
            } else {
                (normalize_mount_point(&ctx.cwd), body, body.ends_with('\\') || body.ends_with('/'))
            }
        };

        let mut segments = Vec::new();
        let iter: Vec<&str> = if was_extended { tail.split('\\').collect() } else { tail.split(['\\', '/']).collect() };
        for seg in iter {
            if seg.is_empty() {
                continue;
            }
            if was_extended && (seg == "." || seg == "..") {
                return Err(NamespaceError::new(NativeError::InvalidPath, p, "relative traversal rejected in extended path"));
            }
            if seg != "." && seg != ".." {
                if has_invalid_windows_chars(seg) {
                    return Err(NamespaceError::new(NativeError::InvalidPath, p, "invalid Windows filename character"));
                }
                if is_dos_reserved_name(seg) {
                    return Err(NamespaceError::new(NativeError::ReservedDosName, p, format!("DOS reserved device name: {}", seg)));
                }
            }
            segments.push(seg.to_string());
        }
        Ok(ParsedInput {
            base_canonical,
            segments,
            trailing_sep,
            was_extended,
            prefer_win_display: true,
        })
    }
}

fn join_canonical(stack: &[String]) -> String {
    if stack.is_empty() {
        return "/".to_string();
    }
    let mut out = String::new();
    for s in stack {
        out.push('/');
        out.push_str(s);
    }
    out
}

fn split_canonical_segments(canonical: &str) -> Vec<String> {
    canonical
        .split('/')
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

fn format_display_path(
    persona: CallerPersona,
    prefer_win: bool,
    mount: &MountEntry,
    canonical: &str,
) -> String {
    let want_win = matches!(persona, CallerPersona::Windows)
        || (matches!(persona, CallerPersona::Native) && prefer_win);
    if !want_win {
        return canonical.to_string();
    }
    let rel = if mount.mount_point == "/" {
        canonical.trim_start_matches('/')
    } else {
        canonical
            .strip_prefix(mount.mount_point.as_str())
            .unwrap_or("")
            .trim_start_matches('/')
    };
    let win_rel = rel.replace('/', "\\");
    if let Some(ref unc) = mount.unc_root {
        if win_rel.is_empty() {
            unc.clone()
        } else {
            format!("{}\\{}", unc, win_rel)
        }
    } else if let Some(letter) = mount.drive_letter {
        if win_rel.is_empty() {
            format!("{}:\\", letter)
        } else {
            format!("{}:\\{}", letter, win_rel)
        }
    } else {
        canonical.to_string()
    }
}

impl NamespaceResolver {
    fn find_child(
        &self,
        mount: &MountEntry,
        parent_id: CanonicalObjectId,
        name: &str,
        persona: CallerPersona,
    ) -> Result<&NamespaceNode, NamespaceError> {
        let mut matches: Vec<&NamespaceNode> = self
            .nodes
            .iter()
            .filter(|n| {
                n.id.mount_id == mount.mount_id
                    && n.parent_id == Some(parent_id)
                    && if mount.capabilities.case_sensitive {
                        n.name == name
                    } else {
                        n.name.eq_ignore_ascii_case(name)
                    }
            })
            .collect();
        if matches.is_empty() {
            return Err(NamespaceError::new(
                NativeError::NotFound,
                persona,
                format!("entry not found: {}", name),
            ));
        }
        if !mount.capabilities.case_sensitive && matches.len() > 1 {
            if let Some(exact) = matches.iter().find(|n| n.name == name) {
                return Ok(*exact);
            }
            return Err(NamespaceError::new(
                NativeError::NameCollision,
                persona,
                format!("ambiguous case-insensitive collision for {}", name),
            ));
        }
        Ok(matches.remove(0))
    }

    fn locate_canonical_node(
        &self,
        canonical: &str,
        persona: CallerPersona,
    ) -> Result<(&MountEntry, &NamespaceNode), NamespaceError> {
        let mount = self.mount_for_canonical(canonical).ok_or_else(|| {
            NamespaceError::new(NativeError::MountUnavailable, persona, "no mount for path")
        })?;
        if !mount.available {
            return Err(NamespaceError::new(
                NativeError::MountUnavailable,
                persona,
                "mount unavailable",
            ));
        }
        let mut node = self.root_node_of(mount.mount_id).ok_or_else(|| {
            NamespaceError::new(NativeError::MountUnavailable, persona, "mount root missing")
        })?;
        let rel = if mount.mount_point == "/" {
            canonical.trim_start_matches('/')
        } else {
            canonical
                .strip_prefix(mount.mount_point.as_str())
                .unwrap_or("")
                .trim_start_matches('/')
        };
        for seg in rel.split('/').filter(|s| !s.is_empty()) {
            node = self.find_child(mount, node.id, seg, persona)?;
        }
        Ok((mount, node))
    }

    /// Resolve `raw_path` under `ctx` checking directory traversal, symlink loops,
    /// case-sensitivity, mount availability, and POSIX/home authorization (`need_access` bits:
    /// 4=read, 2=write, 1=exec/traverse).
    pub fn resolve(
        &self,
        ctx: &CallerContext,
        raw_path: &str,
        need_access: u16,
    ) -> Result<ResolvedPath, NamespaceError> {
        let p = ctx.persona;
        let parsed = self.parse_input(ctx, raw_path)?;

        let mut cur_mount = self.mount_for_canonical(&parsed.base_canonical).ok_or_else(|| {
            NamespaceError::new(NativeError::MountUnavailable, p, "base mount not found")
        })?;
        if !cur_mount.available {
            let err_kind = if cur_mount.unc_root.is_some() {
                NativeError::UncUnavailable
            } else {
                NativeError::MountUnavailable
            };
            return Err(NamespaceError::new(err_kind, p, "target mount unavailable"));
        }
        let mut cur_node = self.root_node_of(cur_mount.mount_id).ok_or_else(|| {
            NamespaceError::new(NativeError::MountUnavailable, p, "mount has no root node")
        })?;
        let mut path_stack = split_canonical_segments(&cur_mount.mount_point);

        let base_rel = if cur_mount.mount_point == "/" {
            parsed.base_canonical.trim_start_matches('/')
        } else {
            parsed
                .base_canonical
                .strip_prefix(cur_mount.mount_point.as_str())
                .unwrap_or("")
                .trim_start_matches('/')
        };
        let mut worklist: Vec<String> = split_canonical_segments(base_rel);
        worklist.extend(parsed.segments);
        worklist.reverse();

        let mut resolved_symlinks: u8 = 0;

        while let Some(seg) = worklist.pop() {
            if seg.is_empty() || seg == "." {
                continue;
            }
            if seg == ".." {
                if !cur_node.is_dir {
                    return Err(NamespaceError::new(NativeError::NotADirectory, p, "cannot traverse '..' from file"));
                }
                if path_stack.pop().is_some() {
                    let parent_canon = join_canonical(&path_stack);
                    let (m, n) = self.locate_canonical_node(&parent_canon, p)?;
                    cur_mount = m;
                    cur_node = n;
                }
                continue;
            }
            if !cur_node.is_dir {
                return Err(NamespaceError::new(NativeError::NotADirectory, p, "path component is not a directory"));
            }
            if !authorization::file_access(
                cur_node.owner_uid,
                cur_node.group_gid,
                cur_node.mode,
                ctx.uid,
                ctx.gid,
                1,
            ) {
                return Err(NamespaceError::new(NativeError::PermissionDenied, p, "directory traverse denied"));
            }

            let mut next_stack = path_stack.clone();
            next_stack.push(seg.clone());
            let candidate = join_canonical(&next_stack);

            if let Some(child_mount) = self.mounts.iter().find(|m| m.mount_point == candidate) {
                if !child_mount.available {
                    let err_kind = if child_mount.unc_root.is_some() {
                        NativeError::UncUnavailable
                    } else {
                        NativeError::MountUnavailable
                    };
                    return Err(NamespaceError::new(err_kind, p, "child mount unavailable"));
                }
                cur_mount = child_mount;
                cur_node = self.root_node_of(cur_mount.mount_id).ok_or_else(|| {
                    NamespaceError::new(NativeError::MountUnavailable, p, "child mount missing root")
                })?;
                path_stack = next_stack;
                continue;
            }

            let child = self.find_child(cur_mount, cur_node.id, &seg, p)?;
            let home_owner = if candidate.starts_with("/home/") && child.owner_uid != 0 {
                Some(child.owner_uid)
            } else {
                None
            };
            if !authorization::home_path_access(ctx.uid, &candidate, home_owner) {
                return Err(NamespaceError::new(NativeError::PermissionDenied, p, "home/cross-user access denied"));
            }
            if let Some(ref target) = child.symlink_target {
                resolved_symlinks = resolved_symlinks.saturating_add(1);
                if resolved_symlinks > MAX_SYMLINK_DEPTH {
                    return Err(NamespaceError::new(NativeError::SymlinkLoop, p, "symlink depth exceeded"));
                }
                let target_segs = split_canonical_segments(target);
                if target.starts_with('/') {
                    let root_mount = self.mount_for_canonical("/").ok_or_else(|| {
                        NamespaceError::new(NativeError::MountUnavailable, p, "root mount missing")
                    })?;
                    cur_mount = root_mount;
                    cur_node = self.root_node_of(root_mount.mount_id).ok_or_else(|| {
                        NamespaceError::new(NativeError::MountUnavailable, p, "root node missing")
                    })?;
                    path_stack.clear();
                }
                for tseg in target_segs.into_iter().rev() {
                    worklist.push(tseg);
                }
                continue;
            }
            cur_node = child;
            path_stack.push(child.name.clone());
        }

        if parsed.trailing_sep && !cur_node.is_dir {
            return Err(NamespaceError::new(NativeError::NotADirectory, p, "trailing separator on non-directory"));
        }

        let canonical_path = join_canonical(&path_stack);
        let final_home_owner = if canonical_path.starts_with("/home/") && cur_node.owner_uid != 0 {
            Some(cur_node.owner_uid)
        } else {
            None
        };
        if !authorization::home_path_access(ctx.uid, &canonical_path, final_home_owner) {
            return Err(NamespaceError::new(NativeError::PermissionDenied, p, "protected path denied"));
        }
        if !authorization::file_access(
            cur_node.owner_uid,
            cur_node.group_gid,
            cur_node.mode,
            ctx.uid,
            ctx.gid,
            need_access,
        ) {
            return Err(NamespaceError::new(NativeError::PermissionDenied, p, "caller lacks requested permissions"));
        }
        if (need_access & 2) != 0 && !cur_mount.capabilities.write {
            return Err(NamespaceError::new(NativeError::ReadOnlyFilesystem, p, "filesystem is mounted read-only"));
        }

        let display_path = format_display_path(p, parsed.prefer_win_display, cur_mount, &canonical_path);
        Ok(ResolvedPath {
            display_path,
            canonical_path,
            object_id: cur_node.id,
            mount_id: cur_mount.mount_id,
            fs_kind: cur_mount.fs_kind,
            capabilities: cur_mount.capabilities,
            is_dir: cur_node.is_dir,
            trailing_sep: parsed.trailing_sep,
            was_extended_path: parsed.was_extended,
            resolved_symlinks,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn mk_node(
        mount_id: u64,
        object_id: u64,
        parent: Option<u64>,
        name: &str,
        is_dir: bool,
        uid: u32,
        mode: u16,
    ) -> NamespaceNode {
        NamespaceNode {
            id: CanonicalObjectId { mount_id, object_id },
            parent_id: parent.map(|p| CanonicalObjectId { mount_id, object_id: p }),
            name: name.to_string(),
            is_dir,
            symlink_target: None,
            owner_uid: uid,
            group_gid: uid,
            mode,
            metadata: FileMetadata::default(),
        }
    }

    fn sample_resolver() -> NamespaceResolver {
        let mut r = NamespaceResolver::new();
        r.add_mount(MountEntry {
            mount_id: 1,
            mount_point: "/".into(),
            drive_letter: Some('C'),
            unc_root: None,
            fs_kind: FsKind::Hkfs2,
            capabilities: FsCapabilities::honest_for(FsKind::Hkfs2, true),
            available: true,
            total_bytes: Some(16u64 << 30),
            free_bytes: Some(10u64 << 30),
        });
        r.add_mount(MountEntry {
            mount_id: 2,
            mount_point: "/mnt/usb".into(),
            drive_letter: Some('D'),
            unc_root: None,
            fs_kind: FsKind::Fat32,
            capabilities: FsCapabilities::honest_for(FsKind::Fat32, true),
            available: true,
            total_bytes: Some(8u64 << 30),
            free_bytes: Some(4u64 << 30),
        });
        r.add_mount(MountEntry {
            mount_id: 3,
            mount_point: "/mnt/cdrom".into(),
            drive_letter: Some('E'),
            unc_root: None,
            fs_kind: FsKind::Iso9660,
            capabilities: FsCapabilities::honest_for(FsKind::Iso9660, true),
            available: true,
            total_bytes: None,
            free_bytes: None,
        });
        r.add_mount(MountEntry {
            mount_id: 4,
            mount_point: "/mnt/net/offline".into(),
            drive_letter: None,
            unc_root: Some("\\\\filesrv\\offline".into()),
            fs_kind: FsKind::Smb,
            capabilities: FsCapabilities::honest_for(FsKind::Smb, false),
            available: false,
            total_bytes: None,
            free_bytes: None,
        });

        // Root HKFS2 tree
        r.add_node(mk_node(1, 1, None, "", true, 0, 0o755));
        r.add_node(mk_node(1, 2, Some(1), "home", true, 0, 0o755));
        r.add_node(mk_node(1, 3, Some(2), "alice", true, 1000, 0o700));
        r.add_node(mk_node(1, 4, Some(3), "My Notes \u{0103}.txt", false, 1000, 0o644));
        r.add_node(mk_node(1, 5, Some(3), "Readme.txt", false, 1000, 0o644));
        r.add_node(mk_node(1, 6, Some(3), "readme.txt", false, 1000, 0o644));
        r.add_node(mk_node(1, 7, Some(2), "bob", true, 1001, 0o700));
        r.add_node(mk_node(1, 8, Some(7), "secret.txt", false, 1001, 0o600));
        r.add_node(mk_node(1, 9, Some(2), ".hkos", true, 0, 0o700));
        r.add_node(mk_node(1, 10, Some(9), "login", false, 0, 0o600));
        r.add_node(mk_node(1, 11, Some(1), "mnt", true, 0, 0o755));

        let mut link_ok = mk_node(1, 12, Some(3), "latest", false, 1000, 0o777);
        link_ok.symlink_target = Some("Readme.txt".into());
        r.add_node(link_ok);

        let mut loop_a = mk_node(1, 13, Some(3), "loop_a", false, 1000, 0o777);
        loop_a.symlink_target = Some("loop_b".into());
        r.add_node(loop_a);

        let mut loop_b = mk_node(1, 14, Some(3), "loop_b", false, 1000, 0o777);
        loop_b.symlink_target = Some("loop_a".into());
        r.add_node(loop_b);

        // FAT32 mount (mount_id = 2)
        r.add_node(mk_node(2, 1, None, "", true, 0, 0o755));
        r.add_node(mk_node(2, 2, Some(1), "Docs", true, 1000, 0o755));
        r.add_node(mk_node(2, 3, Some(2), "report.txt", false, 1000, 0o644));

        // ISO9660 mount (mount_id = 3)
        r.add_node(mk_node(3, 1, None, "", true, 0, 0o555));
        r.add_node(mk_node(3, 2, Some(1), "boot.img", false, 0, 0o444));
        r
    }

    #[test]
    fn windows_and_posix_resolve_same_canonical_object_id() {
        let r = sample_resolver();
        let win_ctx = CallerContext::new(CallerPersona::Windows, 1000, 1000, "/home/alice")
            .with_drive_cwd('D', "/mnt/usb/Docs");
        let posix_ctx = CallerContext::new(CallerPersona::Posix, 1000, 1000, "/home/alice");

        let w = r.resolve(&win_ctx, "C:\\home\\alice\\My Notes \u{0103}.txt", 4).unwrap();
        let p = r.resolve(&posix_ctx, "/home/alice/My Notes \u{0103}.txt", 4).unwrap();
        assert_eq!(w.object_id, p.object_id);
        assert_eq!(w.object_id, CanonicalObjectId { mount_id: 1, object_id: 4 });
        assert_eq!(w.display_path, "C:\\home\\alice\\My Notes \u{0103}.txt");
        assert_eq!(p.display_path, "/home/alice/My Notes \u{0103}.txt");

        // Drive-relative resolution on case-insensitive FAT32
        let dr = r.resolve(&win_ctx, "D:REPORT.TXT", 4).unwrap();
        assert_eq!(dr.object_id, CanonicalObjectId { mount_id: 2, object_id: 3 });
        assert_eq!(dr.display_path, "D:\\Docs\\report.txt");

        // Extended-length path \\?\C:\...
        let ext = r.resolve(&win_ctx, "\\\\?\\C:\\home\\alice\\Readme.txt", 4).unwrap();
        assert!(ext.was_extended_path);
        assert_eq!(ext.object_id, CanonicalObjectId { mount_id: 1, object_id: 5 });

        // Trailing separator rejected on non-directory
        let err = r.resolve(&win_ctx, "C:\\home\\alice\\Readme.txt\\", 4).unwrap_err();
        assert_eq!(err.native, NativeError::NotADirectory);
        assert_eq!(err.persona_code(), PersonaErrorCode::Windows(WinError::ERROR_DIRECTORY));
    }

    #[test]
    fn dos_reserved_names_and_unc_unavailable_rejected_honestly() {
        let r = sample_resolver();
        let win_ctx = CallerContext::new(CallerPersona::Windows, 1000, 1000, "/home/alice");

        for bad in ["C:\\home\\alice\\CON", "C:\\home\\alice\\prn.txt", "C:\\home\\alice\\AUX ", "C:\\home\\alice\\NUL.", "C:\\home\\alice\\COM1", "C:\\home\\alice\\LPT9.log"] {
            let err = r.resolve(&win_ctx, bad, 4).unwrap_err();
            assert_eq!(err.native, NativeError::ReservedDosName, "failed on {}", bad);
            assert_eq!(err.win_error(), WinError::ERROR_INVALID_NAME);
        }

        // Unmounted UNC share reports honest UncUnavailable
        let unc_missing = r.resolve(&win_ctx, "\\\\unknown\\share\\a.txt", 4).unwrap_err();
        assert_eq!(unc_missing.native, NativeError::UncUnavailable);
        assert_eq!(unc_missing.win_error(), WinError::ERROR_BAD_NETPATH);

        // Mounted-but-offline UNC share also reports UncUnavailable
        let unc_offline = r.resolve(&win_ctx, "\\\\filesrv\\offline\\doc.txt", 4).unwrap_err();
        assert_eq!(unc_offline.native, NativeError::UncUnavailable);
        assert_eq!(unc_offline.posix_errno(), PosixErrno::ENETUNREACH);
    }

    #[test]
    fn posix_case_sensitivity_symlinks_and_eloop() {
        let r = sample_resolver();
        let posix_ctx = CallerContext::new(CallerPersona::Posix, 1000, 1000, "/home/alice");

        // HKFS2 distinguishes Readme.txt from readme.txt
        let upper = r.resolve(&posix_ctx, "Readme.txt", 4).unwrap();
        let lower = r.resolve(&posix_ctx, "readme.txt", 4).unwrap();
        assert_ne!(upper.object_id, lower.object_id);

        // Valid relative symlink resolves to target canonical object
        let linked = r.resolve(&posix_ctx, "/home/alice/latest", 4).unwrap();
        assert_eq!(linked.object_id, upper.object_id);
        assert_eq!(linked.resolved_symlinks, 1);

        // Symlink loop hits bounded depth and returns ELOOP
        let loop_err = r.resolve(&posix_ctx, "/home/alice/loop_a", 4).unwrap_err();
        assert_eq!(loop_err.native, NativeError::SymlinkLoop);
        assert_eq!(loop_err.persona_code(), PersonaErrorCode::Posix(PosixErrno::ELOOP));
        assert_eq!(loop_err.win_error(), WinError::ERROR_CANT_RESOLVE_FILENAME);
    }

    #[test]
    fn cross_user_denial_and_honest_readonly_capabilities() {
        let r = sample_resolver();
        let alice = CallerContext::new(CallerPersona::Posix, 1000, 1000, "/home/alice");
        let root = CallerContext::new(CallerPersona::Posix, 0, 0, "/");

        // Cross-user home & /home/.hkos denied for non-root
        let e1 = r.resolve(&alice, "/home/bob/secret.txt", 4).unwrap_err();
        assert_eq!(e1.native, NativeError::PermissionDenied);
        assert_eq!(e1.posix_errno(), PosixErrno::EACCES);

        let e2 = r.resolve(&alice, "/home/.hkos/login", 4).unwrap_err();
        assert_eq!(e2.native, NativeError::PermissionDenied);
        assert!(r.resolve(&root, "/home/.hkos/login", 4).is_ok());

        // ISO9660 never fabricates write capability or disk size
        let cd = r.mount_by_id(3).unwrap();
        assert!(!cd.capabilities.write);
        assert_eq!(cd.total_bytes, None);
        assert_eq!(cd.free_bytes, None);

        let ro_err = r.resolve(&root, "/mnt/cdrom/boot.img", 2).unwrap_err();
        assert_eq!(ro_err.native, NativeError::ReadOnlyFilesystem);
        assert_eq!(ro_err.posix_errno(), PosixErrno::EROFS);
        assert_eq!(ro_err.win_error(), WinError::ERROR_WRITE_PROTECT);

        // NTFS/Ext4/Btrfs/XFS honest_for does not fabricate native production write
        assert!(!FsCapabilities::honest_for(FsKind::Ntfs, true).write);
        assert!(!FsCapabilities::honest_for(FsKind::Ext4, true).write);
        assert!(!FsCapabilities::honest_for(FsKind::Btrfs, true).write);
        assert!(!FsCapabilities::honest_for(FsKind::Xfs, true).write);
    }

    #[test]
    fn lossy_metadata_warnings_detected_before_commit() {
        let src_caps = FsCapabilities::honest_for(FsKind::Ntfs, false);
        let dst_caps = FsCapabilities::honest_for(FsKind::Fat32, true);
        let meta = FileMetadata {
            size_bytes: 5_000_000_000, // > 4 GiB FAT32 ceiling
            created_ns: Some(1_000_000_001),
            modified_ns: Some(2_500_000_123),
            accessed_ns: None,
            posix_uid: Some(1000),
            posix_gid: Some(1000),
            posix_mode: Some(0o640),
            win_attrs: WIN_ATTR_READONLY | WIN_ATTR_ARCHIVE,
            has_acl: true,
            acl_entries: vec!["ALLOW:alice:RW".into()],
            alt_streams: vec![":Zone.Identifier".into()],
            is_symlink: true,
            symlink_target: Some("/etc/hosts".into()),
            hardlink_count: 3,
            is_sparse: true,
            xattrs: vec![("user.tag".into(), vec![1, 2, 3])],
        };

        let plan = plan_metadata_transfer_for_fs(&meta, FsKind::Ntfs, &src_caps, FsKind::Fat32, &dst_caps);
        assert!(plan.is_blocked());
        assert!(!plan.can_commit_without_ack());
        assert!(plan.destination_security_unchanged);
        assert!(plan.warnings.iter().any(|w| w.kind == MetadataLossKind::FileSizeExceedsLimit && w.severity == MetadataLossSeverity::Blocking));
        assert!(plan.warnings.iter().any(|w| w.kind == MetadataLossKind::PosixModeAndOwnership));
        assert!(plan.warnings.iter().any(|w| w.kind == MetadataLossKind::AccessControlList));
        assert!(plan.warnings.iter().any(|w| w.kind == MetadataLossKind::AlternateDataStreams));
        assert!(plan.warnings.iter().any(|w| w.kind == MetadataLossKind::SymbolicLink));
        assert!(plan.warnings.iter().any(|w| w.kind == MetadataLossKind::HardLinkIdentity));
        assert!(plan.warnings.iter().any(|w| w.kind == MetadataLossKind::SparseAllocation));
        assert!(plan.warnings.iter().any(|w| w.kind == MetadataLossKind::TimestampPrecision));
        // Destination security fields cleared rather than fabricated
        assert_eq!(plan.mapped.posix_mode, None);
        assert!(!plan.mapped.has_acl);
        assert!(plan.mapped.alt_streams.is_empty());
        assert!(!plan.mapped.is_symlink);
        // Windows attrs ARE preserved on FAT32
        assert_eq!(plan.mapped.win_attrs, WIN_ATTR_READONLY | WIN_ATTR_ARCHIVE);
    }

    #[test]
    fn hkux_05_18_provider_registry_attach_network_ro_and_safe_eject() {
        let mut reg = NamespaceProviderRegistry::new();
        reg.attach(NamespaceProvider {
            id: "usb-1".into(),
            label: "USB Flash".into(),
            mount_point: "/mnt/usb1".into(),
            kind: ProviderKind::RemovableUsb,
            status: ProviderStatus::Online,
            read_only: false,
            total_bytes: Some(16 * (1u64 << 30)),
            free_bytes: Some(8 * (1u64 << 30)),
            active_transfers: 0,
        });
        reg.attach(NamespaceProvider {
            id: "smb-ro".into(),
            label: "NAS Archive".into(),
            mount_point: "/mnt/nas".into(),
            kind: ProviderKind::NetworkSmb,
            status: ProviderStatus::Online,
            read_only: true,
            total_bytes: None,
            free_bytes: None,
            active_transfers: 0,
        });
        reg.attach(NamespaceProvider {
            id: "saved-docs".into(),
            label: "Recent Docs".into(),
            mount_point: "virtual://recent-docs".into(),
            kind: ProviderKind::VirtualSavedView,
            status: ProviderStatus::Online,
            read_only: true,
            total_bytes: None,
            free_bytes: None,
            active_transfers: 0,
        });

        // Unknown capacity is honestly reported as unknown (never fake free space).
        assert_eq!(reg.get("smb-ro").unwrap().capacity_label(), "Unknown capacity");
        assert_eq!(reg.can_write("smb-ro"), Err(ProviderError::ReadOnly));
        assert_eq!(reg.can_write("usb-1"), Ok(()));

        // Network disconnect -> Offline/Stale blocks access; reconnect restores Online.
        assert!(reg.set_status("smb-ro", ProviderStatus::Offline));
        assert_eq!(reg.get("smb-ro").unwrap().status, ProviderStatus::Offline);
        assert!(reg.set_status("smb-ro", ProviderStatus::Online));
        assert_eq!(reg.get("smb-ro").unwrap().status, ProviderStatus::Online);

        // Active transfer blocks safe eject until transfer completes.
        assert!(reg.begin_transfer("usb-1"));
        assert_eq!(reg.safe_eject("usb-1"), Err(ProviderError::ActiveTransfersBlockEject(1)));
        assert!(reg.end_transfer("usb-1"));
        assert_eq!(reg.safe_eject("usb-1"), Ok(()));
        assert!(reg.get("usb-1").is_none());

        // Virtual saved view cannot be ejected.
        assert_eq!(reg.safe_eject("saved-docs"), Err(ProviderError::NotEjectable));
    }
}

// ============================================================================
// HKUX-05-18: Capability-Aware Namespace Provider Registry
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderKind {
    Local,
    RemovableUsb,
    RemovableOptical,
    NetworkSmb,
    NetworkNfs,
    NetworkVBoxSf,
    VirtualSavedView,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderStatus {
    Online,
    Offline,
    Stale,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderError {
    NotFound,
    ReadOnly,
    OfflineOrStale,
    ActiveTransfersBlockEject(u32),
    NotEjectable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamespaceProvider {
    pub id: String,
    pub label: String,
    pub mount_point: String,
    pub kind: ProviderKind,
    pub status: ProviderStatus,
    pub read_only: bool,
    pub total_bytes: Option<u64>,
    pub free_bytes: Option<u64>,
    pub active_transfers: u32,
}

impl NamespaceProvider {
    pub fn capacity_label(&self) -> String {
        match (self.free_bytes, self.total_bytes) {
            (Some(free), Some(total)) => format!("{} / {} free", free, total),
            _ => String::from("Unknown capacity"),
        }
    }

    pub const fn is_ejectable(&self) -> bool {
        matches!(
            self.kind,
            ProviderKind::RemovableUsb
                | ProviderKind::RemovableOptical
                | ProviderKind::NetworkSmb
                | ProviderKind::NetworkNfs
                | ProviderKind::NetworkVBoxSf
        )
    }
}

/// Registry of Local, Removable, Network, and Virtual Explorer providers (`HKUX-05-18`).
#[derive(Clone, Debug, Default)]
pub struct NamespaceProviderRegistry {
    providers: Vec<NamespaceProvider>,
}

impl NamespaceProviderRegistry {
    pub fn new() -> Self { Self { providers: Vec::new() } }

    pub fn attach(&mut self, provider: NamespaceProvider) {
        self.providers.retain(|p| p.id != provider.id);
        self.providers.push(provider);
    }

    pub fn get(&self, id: &str) -> Option<&NamespaceProvider> {
        self.providers.iter().find(|p| p.id == id)
    }

    pub fn list(&self) -> &[NamespaceProvider] { &self.providers }

    pub fn set_status(&mut self, id: &str, status: ProviderStatus) -> bool {
        let Some(p) = self.providers.iter_mut().find(|p| p.id == id) else { return false };
        p.status = status;
        true
    }

    pub fn begin_transfer(&mut self, id: &str) -> bool {
        let Some(p) = self.providers.iter_mut().find(|p| p.id == id && p.status == ProviderStatus::Online) else { return false };
        p.active_transfers = p.active_transfers.saturating_add(1);
        true
    }

    pub fn end_transfer(&mut self, id: &str) -> bool {
        let Some(p) = self.providers.iter_mut().find(|p| p.id == id) else { return false };
        p.active_transfers = p.active_transfers.saturating_sub(1);
        true
    }

    pub fn can_write(&self, id: &str) -> Result<(), ProviderError> {
        let p = self.get(id).ok_or(ProviderError::NotFound)?;
        if p.status != ProviderStatus::Online {
            return Err(ProviderError::OfflineOrStale);
        }
        if p.read_only {
            return Err(ProviderError::ReadOnly);
        }
        Ok(())
    }

    /// Safely eject/detach a removable or network provider, blocking if transfers are in flight.
    pub fn safe_eject(&mut self, id: &str) -> Result<(), ProviderError> {
        let idx = self.providers.iter().position(|p| p.id == id).ok_or(ProviderError::NotFound)?;
        if !self.providers[idx].is_ejectable() {
            return Err(ProviderError::NotEjectable);
        }
        if self.providers[idx].active_transfers > 0 {
            return Err(ProviderError::ActiveTransfersBlockEject(self.providers[idx].active_transfers));
        }
        self.providers.remove(idx);
        Ok(())
    }
}
