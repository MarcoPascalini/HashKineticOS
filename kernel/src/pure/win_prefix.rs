// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Isolated Windows prefixes, declarative MSI/EXE installer planner, and app compatibility catalog.
//! Pure `no_std` + `alloc` module: zero `unsafe`, checked arithmetic, no floating point.

#[cfg(test)]
extern crate alloc;

use alloc::{
    collections::BTreeMap,
    format,
    string::{String, ToString},
    vec::Vec,
};

const MAX_SEGMENT_LEN: usize = 64;
const MAX_PREFIXES_DEFAULT: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NtAbiVersion {
    Win7,
    Win10,
    Win11,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DllOverride {
    Native,
    Builtin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DpiAwareness {
    Unaware,
    System,
    PerMonitorV2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElevationPolicy {
    Deny,
    Prompt,
    Virtualize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrefixError {
    InvalidUser,
    InvalidId,
    PathEscape,
    DuplicatePrefix,
    NotFound,
    CapacityExceeded,
    HashMismatch,
    InvalidAction,
    InvalidCatalog,
    QuotaExceeded,
    StepFailed(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompatProfile {
    pub abi: NtAbiVersion,
    pub dll_overrides: BTreeMap<String, DllOverride>,
    pub dpi: DpiAwareness,
    pub elevation: ElevationPolicy,
}

impl CompatProfile {
    pub fn new(abi: NtAbiVersion) -> Self {
        Self {
            abi,
            dll_overrides: BTreeMap::new(),
            dpi: DpiAwareness::PerMonitorV2,
            elevation: ElevationPolicy::Virtualize,
        }
    }

    fn normalize_dll(name: &str) -> String {
        let lower = name.trim().to_ascii_lowercase();
        lower.strip_suffix(".dll").unwrap_or(&lower).to_string()
    }

    pub fn set_dll_override(&mut self, dll_name: &str, mode: DllOverride) {
        let key = Self::normalize_dll(dll_name);
        if !key.is_empty() {
            self.dll_overrides.insert(key, mode);
        }
    }

    pub fn resolve_dll(&self, dll_name: &str) -> DllOverride {
        let key = Self::normalize_dll(dll_name);
        self.dll_overrides.get(&key).copied().unwrap_or(DllOverride::Builtin)
    }
}

fn valid_segment(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_SEGMENT_LEN
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WinPrefix {
    pub id: String,
    pub user: String,
    pub root: String,
    pub profile: CompatProfile,
    pub installed_apps: Vec<String>,
    pub quota_bytes: u64,
    pub used_bytes: u64,
}

impl WinPrefix {
    pub fn new(
        user: &str,
        id: &str,
        profile: CompatProfile,
        quota_bytes: u64,
    ) -> Result<Self, PrefixError> {
        if !valid_segment(user) {
            return Err(PrefixError::InvalidUser);
        }
        if !valid_segment(id) {
            return Err(PrefixError::InvalidId);
        }
        let root = format!("/home/{}/.hkos/prefixes/{}", user, id);
        Ok(Self {
            id: id.to_string(),
            user: user.to_string(),
            root,
            profile,
            installed_apps: Vec::new(),
            quota_bytes,
            used_bytes: 0,
        })
    }

    /// Resolves a relative or absolute path strictly inside this prefix root.
    /// Rejects NUL bytes, `..` traversal, and any escape outside `self.root`.
    pub fn resolve_path(&self, raw: &str) -> Result<String, PrefixError> {
        if raw.is_empty() || raw.bytes().any(|b| b == 0) {
            return Err(PrefixError::PathEscape);
        }
        let normalized = raw.replace('\\', "/");
        let tail = if normalized.starts_with('/') {
            if normalized == self.root {
                ""
            } else {
                let prefix_slash = format!("{}/", self.root);
                normalized.strip_prefix(&prefix_slash).ok_or(PrefixError::PathEscape)?
            }
        } else {
            normalized.as_str()
        };

        let mut parts: Vec<&str> = Vec::new();
        for seg in tail.split('/') {
            if seg.is_empty() || seg == "." {
                continue;
            }
            if seg == ".." {
                return Err(PrefixError::PathEscape);
            }
            parts.push(seg);
        }

        if parts.is_empty() {
            Ok(self.root.clone())
        } else {
            Ok(format!("{}/{}", self.root, parts.join("/")))
        }
    }

    pub fn charge_bytes(&mut self, bytes: u64) -> Result<(), PrefixError> {
        let next = self.used_bytes.checked_add(bytes).ok_or(PrefixError::QuotaExceeded)?;
        if next > self.quota_bytes {
            return Err(PrefixError::QuotaExceeded);
        }
        self.used_bytes = next;
        Ok(())
    }

    pub fn release_bytes(&mut self, bytes: u64) {
        self.used_bytes = self.used_bytes.saturating_sub(bytes);
    }

    /// Translates a Windows drive-letter path (e.g. `C:\Program Files\App\app.exe`)
    /// into a contained VFS path under `<self.root>/drive_<letter>/...`.
    /// Rejects missing/invalid drive letters, NUL bytes, and `..` traversal.
    pub fn dos_to_vfs_path(&self, dos_path: &str) -> Result<String, PrefixError> {
        let bytes = dos_path.as_bytes();
        if bytes.len() < 2 || bytes[1] != b':' || !bytes[0].is_ascii_alphabetic() {
            return Err(PrefixError::PathEscape);
        }
        if bytes.iter().any(|&b| b == 0) {
            return Err(PrefixError::PathEscape);
        }
        let drive = (bytes[0] as char).to_ascii_lowercase();
        let rest = &dos_path[2..];
        let trimmed = rest.trim_start_matches(|c| c == '\\' || c == '/');
        if trimmed.is_empty() {
            self.resolve_path(&format!("drive_{}", drive))
        } else {
            self.resolve_path(&format!("drive_{}/{}", drive, trimmed))
        }
    }

    /// Translates a VFS path inside `<self.root>/drive_<letter>/...` back into a
    /// Windows drive-letter path (e.g. `C:\Program Files\App\app.exe`).
    /// Rejects traversal and paths outside a `drive_<letter>` subtree.
    pub fn vfs_to_dos_path(&self, vfs_path: &str) -> Result<String, PrefixError> {
        let resolved = self.resolve_path(vfs_path)?;
        let prefix_slash = format!("{}/", self.root);
        let rel = resolved.strip_prefix(&prefix_slash).ok_or(PrefixError::PathEscape)?;
        let (first, rest) = match rel.split_once('/') {
            Some((f, r)) => (f, r),
            None => (rel, ""),
        };
        let letter = first
            .strip_prefix("drive_")
            .filter(|s| s.len() == 1 && s.as_bytes()[0].is_ascii_alphabetic())
            .ok_or(PrefixError::PathEscape)?;
        let upper = (letter.as_bytes()[0] as char).to_ascii_uppercase();
        if rest.is_empty() {
            Ok(format!("{}:\\", upper))
        } else {
            Ok(format!("{}:\\{}", upper, rest.replace('/', "\\")))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrefixManager {
    prefixes: BTreeMap<String, WinPrefix>,
    max_prefixes: usize,
}

impl PrefixManager {
    pub fn new(max_prefixes: usize) -> Self {
        Self { prefixes: BTreeMap::new(), max_prefixes: max_prefixes.max(1) }
    }

    pub fn with_default_limit() -> Self {
        Self::new(MAX_PREFIXES_DEFAULT)
    }

    pub fn create_prefix(
        &mut self,
        user: &str,
        id: &str,
        profile: CompatProfile,
        quota_bytes: u64,
    ) -> Result<&WinPrefix, PrefixError> {
        if self.prefixes.len() >= self.max_prefixes {
            return Err(PrefixError::CapacityExceeded);
        }
        if self.prefixes.contains_key(id) {
            return Err(PrefixError::DuplicatePrefix);
        }
        let prefix = WinPrefix::new(user, id, profile, quota_bytes)?;
        self.prefixes.insert(prefix.id.clone(), prefix);
        Ok(self.prefixes.get(id).expect("inserted"))
    }

    pub fn get(&self, id: &str) -> Option<&WinPrefix> {
        self.prefixes.get(id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut WinPrefix> {
        self.prefixes.get_mut(id)
    }

    pub fn remove(&mut self, id: &str) -> Option<WinPrefix> {
        self.prefixes.remove(id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MsiAction {
    CopyFile { src_hash: [u8; 32], dst_rel: String, size_bytes: u64 },
    SetRegistry { key: String, value_name: String, data: String },
    CreateShortcut { name: String, target_rel: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RollbackOp {
    RemoveFile { path: String, size_bytes: u64 },
    DeleteRegistry { key: String, value_name: String },
    RemoveShortcut { name: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MsiPlan {
    pub package_id: String,
    pub package_sha256: [u8; 32],
    pub actions: Vec<MsiAction>,
    pub rollback_log: Vec<RollbackOp>,
    pub committed: bool,
}

impl MsiPlan {
    pub fn new(package_id: &str, package_sha256: [u8; 32], actions: Vec<MsiAction>) -> Self {
        Self {
            package_id: package_id.to_string(),
            package_sha256,
            actions,
            rollback_log: Vec::new(),
            committed: false,
        }
    }

    pub fn total_bytes(&self) -> Option<u64> {
        let mut total = 0u64;
        for action in &self.actions {
            if let MsiAction::CopyFile { size_bytes, .. } = action {
                total = total.checked_add(*size_bytes)?;
            }
        }
        Some(total)
    }

    pub fn verify_hash(&self, actual_sha256: &[u8; 32]) -> Result<(), PrefixError> {
        if self.package_sha256 == [0u8; 32] || &self.package_sha256 != actual_sha256 {
            return Err(PrefixError::HashMismatch);
        }
        Ok(())
    }

    pub fn validate_for_prefix(&self, prefix: &WinPrefix) -> Result<(), PrefixError> {
        if !valid_segment(&self.package_id) || self.actions.is_empty() {
            return Err(PrefixError::InvalidAction);
        }
        let total = self.total_bytes().ok_or(PrefixError::QuotaExceeded)?;
        let projected = prefix.used_bytes.checked_add(total).ok_or(PrefixError::QuotaExceeded)?;
        if projected > prefix.quota_bytes {
            return Err(PrefixError::QuotaExceeded);
        }
        for action in &self.actions {
            match action {
                MsiAction::CopyFile { src_hash, dst_rel, .. } => {
                    if *src_hash == [0u8; 32] {
                        return Err(PrefixError::HashMismatch);
                    }
                    prefix.resolve_path(dst_rel)?;
                }
                MsiAction::SetRegistry { key, value_name, .. } => {
                    let valid_hive = key.starts_with("HKCU\\") || key.starts_with("HKLM\\");
                    if !valid_hive || value_name.is_empty() {
                        return Err(PrefixError::InvalidAction);
                    }
                }
                MsiAction::CreateShortcut { name, target_rel } => {
                    if !valid_segment(name) {
                        return Err(PrefixError::InvalidAction);
                    }
                    prefix.resolve_path(target_rel)?;
                }
            }
        }
        Ok(())
    }

    /// Executes the plan atomically against `prefix`. On any failure, rolls back prior steps.
    pub fn commit(
        &mut self,
        prefix: &mut WinPrefix,
        actual_sha256: &[u8; 32],
        fail_at_step: Option<usize>,
    ) -> Result<(), PrefixError> {
        self.verify_hash(actual_sha256)?;
        self.validate_for_prefix(prefix)?;
        self.rollback_log.clear();

        for (idx, action) in self.actions.clone().iter().enumerate() {
            if fail_at_step == Some(idx) {
                self.rollback(prefix);
                return Err(PrefixError::StepFailed(idx));
            }
            match action {
                MsiAction::CopyFile { dst_rel, size_bytes, .. } => {
                    let resolved = match prefix.resolve_path(dst_rel) {
                        Ok(p) => p,
                        Err(e) => {
                            self.rollback(prefix);
                            return Err(e);
                        }
                    };
                    if let Err(e) = prefix.charge_bytes(*size_bytes) {
                        self.rollback(prefix);
                        return Err(e);
                    }
                    self.rollback_log.push(RollbackOp::RemoveFile {
                        path: resolved,
                        size_bytes: *size_bytes,
                    });
                }
                MsiAction::SetRegistry { key, value_name, .. } => {
                    self.rollback_log.push(RollbackOp::DeleteRegistry {
                        key: key.clone(),
                        value_name: value_name.clone(),
                    });
                }
                MsiAction::CreateShortcut { name, .. } => {
                    self.rollback_log.push(RollbackOp::RemoveShortcut { name: name.clone() });
                }
            }
        }

        self.committed = true;
        if !prefix.installed_apps.iter().any(|a| a == &self.package_id) {
            prefix.installed_apps.push(self.package_id.clone());
        }
        Ok(())
    }

    /// Reverts all recorded actions in LIFO order and releases charged prefix quota.
    pub fn rollback(&mut self, prefix: &mut WinPrefix) -> Vec<RollbackOp> {
        let mut undone = Vec::with_capacity(self.rollback_log.len());
        while let Some(op) = self.rollback_log.pop() {
            if let RollbackOp::RemoveFile { size_bytes, .. } = &op {
                prefix.release_bytes(*size_bytes);
            }
            undone.push(op);
        }
        self.committed = false;
        prefix.installed_apps.retain(|a| a != &self.package_id);
        undone
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppCatalogEntry {
    pub name: String,
    pub version: String,
    pub sha256: [u8; 32],
    pub required_abi: NtAbiVersion,
    pub default_profile: CompatProfile,
    pub min_quota_bytes: u64,
}

impl AppCatalogEntry {
    pub fn validate(&self) -> Result<(), PrefixError> {
        if self.name.trim().is_empty()
            || self.version.trim().is_empty()
            || self.sha256 == [0u8; 32]
            || self.min_quota_bytes == 0
            || self.default_profile.abi < self.required_abi
        {
            return Err(PrefixError::InvalidCatalog);
        }
        Ok(())
    }

    pub fn compatible_with(&self, prefix: &WinPrefix) -> bool {
        prefix.profile.abi >= self.required_abi && prefix.quota_bytes >= self.min_quota_bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn prefix_path_containment() {
        let mut mgr = PrefixManager::with_default_limit();
        let p = mgr
            .create_prefix("alice", "notepadpp", CompatProfile::new(NtAbiVersion::Win10), 1024 * 1024)
            .unwrap();
        assert_eq!(p.root, "/home/alice/.hkos/prefixes/notepadpp");
        assert_eq!(
            p.resolve_path("drive_c\\Program Files\\App\\app.exe").unwrap(),
            "/home/alice/.hkos/prefixes/notepadpp/drive_c/Program Files/App/app.exe"
        );
        assert_eq!(p.resolve_path("../other/secret"), Err(PrefixError::PathEscape));
        assert_eq!(p.resolve_path("drive_c/../../etc/passwd"), Err(PrefixError::PathEscape));
        assert_eq!(p.resolve_path("/etc/passwd"), Err(PrefixError::PathEscape));
        assert_eq!(p.resolve_path("drive_c/a\0b"), Err(PrefixError::PathEscape));
    }

    #[test]
    fn dll_override_resolution() {
        let mut profile = CompatProfile::new(NtAbiVersion::Win11);
        assert_eq!(profile.resolve_dll("vcruntime140.dll"), DllOverride::Builtin);
        profile.set_dll_override("VCRUNTIME140.DLL", DllOverride::Native);
        assert_eq!(profile.resolve_dll("vcruntime140"), DllOverride::Native);
        assert_eq!(profile.resolve_dll("kernel32.dll"), DllOverride::Builtin);
    }

    #[test]
    fn msi_plan_commit_and_atomic_rollback() {
        let mut prefix =
            WinPrefix::new("alice", "app1", CompatProfile::new(NtAbiVersion::Win10), 4096).unwrap();
        let pkg_hash = [0xABu8; 32];
        let actions = vec![
            MsiAction::CopyFile {
                src_hash: [0x11u8; 32],
                dst_rel: "drive_c/app/bin.exe".into(),
                size_bytes: 1024,
            },
            MsiAction::SetRegistry {
                key: "HKCU\\Software\\App".into(),
                value_name: "InstallDir".into(),
                data: "C:\\app".into(),
            },
            MsiAction::CreateShortcut {
                name: "AppLaunch".into(),
                target_rel: "drive_c/app/bin.exe".into(),
            },
        ];

        let mut plan = MsiPlan::new("app1-pkg", pkg_hash, actions);
        assert_eq!(plan.commit(&mut prefix, &[0x00u8; 32], None), Err(PrefixError::HashMismatch));

        // Fail mid-plan at step 2: step 0 & 1 must roll back atomically.
        assert_eq!(plan.commit(&mut prefix, &pkg_hash, Some(2)), Err(PrefixError::StepFailed(2)));
        assert_eq!(prefix.used_bytes, 0);
        assert!(prefix.installed_apps.is_empty());
        assert!(!plan.committed);

        // Full commit succeeds and charges quota.
        plan.commit(&mut prefix, &pkg_hash, None).unwrap();
        assert!(plan.committed);
        assert_eq!(prefix.used_bytes, 1024);
        assert_eq!(prefix.installed_apps, vec!["app1-pkg".to_string()]);

        // Explicit rollback unwinds LIFO and releases quota.
        let undone = plan.rollback(&mut prefix);
        assert_eq!(undone.len(), 3);
        assert!(matches!(undone[0], RollbackOp::RemoveShortcut { .. }));
        assert_eq!(prefix.used_bytes, 0);
        assert!(prefix.installed_apps.is_empty());
    }

    #[test]
    fn catalog_validation_and_compat() {
        let entry = AppCatalogEntry {
            name: "7-Zip".into(),
            version: "24.08".into(),
            sha256: [0x5Au8; 32],
            required_abi: NtAbiVersion::Win10,
            default_profile: CompatProfile::new(NtAbiVersion::Win10),
            min_quota_bytes: 2048,
        };
        assert!(entry.validate().is_ok());

        let win7_prefix =
            WinPrefix::new("alice", "old", CompatProfile::new(NtAbiVersion::Win7), 4096).unwrap();
        assert!(!entry.compatible_with(&win7_prefix));

        let mut bad = entry.clone();
        bad.default_profile.abi = NtAbiVersion::Win7;
        assert_eq!(bad.validate(), Err(PrefixError::InvalidCatalog));
    }

    #[test]
    fn dos_vfs_drive_letter_translation_and_traversal_rejection() {
        let p = WinPrefix::new("alice", "game", CompatProfile::new(NtAbiVersion::Win10), 4096)
            .unwrap();
        let vfs = p.dos_to_vfs_path("C:\\Program Files\\App\\app.exe").unwrap();
        assert_eq!(vfs, "/home/alice/.hkos/prefixes/game/drive_c/Program Files/App/app.exe");
        assert_eq!(p.vfs_to_dos_path(&vfs).unwrap(), "C:\\Program Files\\App\\app.exe");

        assert_eq!(p.dos_to_vfs_path("d:").unwrap(), "/home/alice/.hkos/prefixes/game/drive_d");
        assert_eq!(
            p.vfs_to_dos_path("/home/alice/.hkos/prefixes/game/drive_d").unwrap(),
            "D:\\"
        );

        assert_eq!(p.dos_to_vfs_path("C:\\..\\..\\etc\\passwd"), Err(PrefixError::PathEscape));
        assert_eq!(p.dos_to_vfs_path("1:\\bad"), Err(PrefixError::PathEscape));
        assert_eq!(p.dos_to_vfs_path("no_drive\\file"), Err(PrefixError::PathEscape));
        assert_eq!(p.dos_to_vfs_path("C:\\a\0b"), Err(PrefixError::PathEscape));
        assert_eq!(p.vfs_to_dos_path("/etc/passwd"), Err(PrefixError::PathEscape));
        assert_eq!(
            p.vfs_to_dos_path("/home/alice/.hkos/prefixes/game/other/file"),
            Err(PrefixError::PathEscape)
        );
    }
}
