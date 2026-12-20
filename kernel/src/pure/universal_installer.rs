// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Transactional universal application installer engine.
//!
//! Pure `#![no_std]` + `alloc` implementation using `compat_diag::detect_format`
//! and `compat_diag::DepGraph` for format-aware installation planning,
//! topological dependency ordering, atomic rollback via `RollbackJournal`,
//! and clean uninstallation. Zero `unsafe`, deterministic, no FP.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::compat_diag::{detect_format, Arch, DepGraph, DepResolveError, DetectedFormat};

/// Input package/application payload submitted to `plan_install`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackagePayload {
    pub id: String,
    pub name: String,
    pub version: String,
    pub arch: Arch,
    pub bytes: Vec<u8>,
    pub deps: Vec<String>,
    pub extra_files: Vec<(String, Vec<u8>)>,
    pub create_shortcut: bool,
}

impl PackagePayload {
    /// Construct a minimal package payload with no dependencies or extra files.
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        version: impl Into<String>,
        arch: Arch,
        bytes: Vec<u8>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            version: version.into(),
            arch,
            bytes,
            deps: Vec::new(),
            extra_files: Vec::new(),
            create_shortcut: true,
        }
    }
}

/// Persistent metadata record for an installed application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledAppRecord {
    pub id: String,
    pub name: String,
    pub version: String,
    pub arch: Arch,
    pub format: DetectedFormat,
    pub deps: Vec<String>,
    pub created_dirs: Vec<String>,
    pub installed_files: Vec<String>,
    pub registry_keys: Vec<String>,
    pub shortcuts: Vec<String>,
}

/// Atomic step in an `InstallPlan`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallStep {
    CreateDir {
        path: String,
    },
    WriteFile {
        path: String,
        data: Vec<u8>,
    },
    SetRegistryKey {
        key: String,
        value: String,
    },
    CreateShortcut {
        id: String,
        name: String,
        target: String,
    },
    RegisterApp {
        record: InstalledAppRecord,
    },
}

/// Planned sequence of installation steps in dependency order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallPlan {
    pub order: Vec<String>,
    pub detected_formats: BTreeMap<String, DetectedFormat>,
    pub steps: Vec<InstallStep>,
}

/// Errors returned by planning, execution, rollback, or uninstallation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallError {
    EmptyRequest,
    InvalidPackage(String),
    DuplicatePackage(String),
    UnsupportedFormat {
        id: String,
        format: DetectedFormat,
    },
    DependencyError(DepResolveError),
    AlreadyInstalled(String),
    NotInstalled(String),
    HasDependents {
        id: String,
        dependents: Vec<String>,
    },
    StepFailed {
        step_index: usize,
        reason: String,
    },
    TargetError(String),
    RollbackFailed {
        cause: String,
        rollback_reason: String,
    },
}

/// Registry of currently installed applications.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstallRegistry {
    apps: BTreeMap<String, InstalledAppRecord>,
}

impl InstallRegistry {
    pub fn new() -> Self {
        Self {
            apps: BTreeMap::new(),
        }
    }

    pub fn register(&mut self, record: InstalledAppRecord) -> Result<(), InstallError> {
        if self.apps.contains_key(&record.id) {
            return Err(InstallError::AlreadyInstalled(record.id));
        }
        self.apps.insert(record.id.clone(), record);
        Ok(())
    }

    pub fn unregister(&mut self, id: &str) -> Option<InstalledAppRecord> {
        self.apps.remove(id)
    }

    pub fn get(&self, id: &str) -> Option<&InstalledAppRecord> {
        self.apps.get(id)
    }

    pub fn contains(&self, id: &str) -> bool {
        self.apps.contains_key(id)
    }

    pub fn list(&self) -> Vec<&InstalledAppRecord> {
        self.apps.values().collect()
    }

    pub fn len(&self) -> usize {
        self.apps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.apps.is_empty()
    }

    /// Return IDs of installed apps that declare `id` as a dependency.
    pub fn dependents_of(&self, id: &str) -> Vec<String> {
        self.apps
            .values()
            .filter(|rec| rec.deps.iter().any(|d| d == id))
            .map(|rec| rec.id.clone())
            .collect()
    }
}

/// Abstract target environment for file, directory, registry, and shortcut mutations.
pub trait InstallTarget {
    /// Create a directory. Returns `Ok(true)` if newly created, `Ok(false)` if already present.
    fn create_dir(&mut self, path: &str) -> Result<bool, InstallError>;
    /// Remove an empty directory.
    fn remove_dir(&mut self, path: &str) -> Result<(), InstallError>;
    /// Write a file, returning the previous contents if it already existed.
    fn write_file(&mut self, path: &str, data: &[u8]) -> Result<Option<Vec<u8>>, InstallError>;
    /// Delete a file.
    fn delete_file(&mut self, path: &str) -> Result<(), InstallError>;
    /// Set a registry key, returning the previous value if it already existed.
    fn set_registry_key(&mut self, key: &str, value: &str) -> Result<Option<String>, InstallError>;
    /// Delete a registry key.
    fn delete_registry_key(&mut self, key: &str) -> Result<(), InstallError>;
    /// Create or update a shortcut, returning the previous `(name, target)` if it existed.
    fn create_shortcut(
        &mut self,
        id: &str,
        name: &str,
        target: &str,
    ) -> Result<Option<(String, String)>, InstallError>;
    /// Delete a shortcut.
    fn delete_shortcut(&mut self, id: &str) -> Result<(), InstallError>;
}

/// In-memory transactional target environment for host tests and staged verification.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemoryInstallTarget {
    pub dirs: BTreeSet<String>,
    pub files: BTreeMap<String, Vec<u8>>,
    pub registry_keys: BTreeMap<String, String>,
    pub shortcuts: BTreeMap<String, (String, String)>,
}

impl MemoryInstallTarget {
    pub fn new() -> Self {
        Self::default()
    }
}

impl InstallTarget for MemoryInstallTarget {
    fn create_dir(&mut self, path: &str) -> Result<bool, InstallError> {
        Ok(self.dirs.insert(path.to_string()))
    }

    fn remove_dir(&mut self, path: &str) -> Result<(), InstallError> {
        let prefix = format!("{}/", path);
        let has_child_dir = self.dirs.iter().any(|d| d.starts_with(&prefix));
        let has_child_file = self.files.keys().any(|f| f.starts_with(&prefix));
        if has_child_dir || has_child_file {
            return Err(InstallError::TargetError(format!(
                "directory not empty: {}",
                path
            )));
        }
        self.dirs.remove(path);
        Ok(())
    }

    fn write_file(&mut self, path: &str, data: &[u8]) -> Result<Option<Vec<u8>>, InstallError> {
        Ok(self.files.insert(path.to_string(), data.to_vec()))
    }

    fn delete_file(&mut self, path: &str) -> Result<(), InstallError> {
        self.files.remove(path);
        Ok(())
    }

    fn set_registry_key(&mut self, key: &str, value: &str) -> Result<Option<String>, InstallError> {
        Ok(self
            .registry_keys
            .insert(key.to_string(), value.to_string()))
    }

    fn delete_registry_key(&mut self, key: &str) -> Result<(), InstallError> {
        self.registry_keys.remove(key);
        Ok(())
    }

    fn create_shortcut(
        &mut self,
        id: &str,
        name: &str,
        target: &str,
    ) -> Result<Option<(String, String)>, InstallError> {
        Ok(self
            .shortcuts
            .insert(id.to_string(), (name.to_string(), target.to_string())))
    }

    fn delete_shortcut(&mut self, id: &str) -> Result<(), InstallError> {
        self.shortcuts.remove(id);
        Ok(())
    }
}

/// Undo action recorded for each committed `InstallStep`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UndoEntry {
    RemoveDir {
        path: String,
    },
    RestoreFile {
        path: String,
        previous: Option<Vec<u8>>,
    },
    RestoreRegistryKey {
        key: String,
        previous: Option<String>,
    },
    RestoreShortcut {
        id: String,
        previous: Option<(String, String)>,
    },
    UnregisterApp {
        id: String,
    },
}

/// LIFO journal that reverts committed mutations on installation failure.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RollbackJournal {
    entries: Vec<UndoEntry>,
}

impl RollbackJournal {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    pub fn push(&mut self, entry: UndoEntry) {
        self.entries.push(entry);
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Roll back all recorded entries in reverse order.
    pub fn rollback<T: InstallTarget>(
        &mut self,
        target: &mut T,
        registry: &mut InstallRegistry,
    ) -> Result<(), InstallError> {
        while let Some(entry) = self.entries.pop() {
            match entry {
                UndoEntry::RemoveDir { path } => target.remove_dir(&path)?,
                UndoEntry::RestoreFile { path, previous } => match previous {
                    Some(bytes) => {
                        target.write_file(&path, &bytes)?;
                    }
                    None => target.delete_file(&path)?,
                },
                UndoEntry::RestoreRegistryKey { key, previous } => match previous {
                    Some(val) => {
                        target.set_registry_key(&key, &val)?;
                    }
                    None => target.delete_registry_key(&key)?,
                },
                UndoEntry::RestoreShortcut { id, previous } => match previous {
                    Some((name, tgt)) => {
                        target.create_shortcut(&id, &name, &tgt)?;
                    }
                    None => target.delete_shortcut(&id)?,
                },
                UndoEntry::UnregisterApp { id } => {
                    registry.unregister(&id);
                }
            }
        }
        Ok(())
    }
}

struct FormatLayout {
    category: &'static str,
    main_ext: &'static str,
    use_registry: bool,
    use_prefix_dir: bool,
    use_meta_dir: bool,
}

fn format_layout(fmt: DetectedFormat) -> Option<FormatLayout> {
    match fmt {
        DetectedFormat::PE32 | DetectedFormat::PE32Plus | DetectedFormat::PE_CLR => {
            Some(FormatLayout {
                category: "win",
                main_ext: ".exe",
                use_registry: true,
                use_prefix_dir: true,
                use_meta_dir: false,
            })
        }
        DetectedFormat::MSI_OLE2 => Some(FormatLayout {
            category: "win",
            main_ext: ".msi",
            use_registry: true,
            use_prefix_dir: true,
            use_meta_dir: false,
        }),
        DetectedFormat::MSIX_ZIP => Some(FormatLayout {
            category: "win",
            main_ext: ".msix",
            use_registry: true,
            use_prefix_dir: true,
            use_meta_dir: false,
        }),
        DetectedFormat::CAB => Some(FormatLayout {
            category: "win",
            main_ext: ".cab",
            use_registry: true,
            use_prefix_dir: true,
            use_meta_dir: false,
        }),
        DetectedFormat::BatchScript => Some(FormatLayout {
            category: "win",
            main_ext: ".bat",
            use_registry: true,
            use_prefix_dir: false,
            use_meta_dir: false,
        }),
        DetectedFormat::ELF32 | DetectedFormat::ELF64 | DetectedFormat::ELFX32 => {
            Some(FormatLayout {
                category: "linux",
                main_ext: "",
                use_registry: false,
                use_prefix_dir: false,
                use_meta_dir: false,
            })
        }
        DetectedFormat::AppImage => Some(FormatLayout {
            category: "linux",
            main_ext: ".AppImage",
            use_registry: false,
            use_prefix_dir: false,
            use_meta_dir: false,
        }),
        DetectedFormat::ShebangScript => Some(FormatLayout {
            category: "linux",
            main_ext: ".sh",
            use_registry: false,
            use_prefix_dir: false,
            use_meta_dir: false,
        }),
        DetectedFormat::DEB_AR => Some(FormatLayout {
            category: "pkg",
            main_ext: ".deb",
            use_registry: false,
            use_prefix_dir: false,
            use_meta_dir: true,
        }),
        DetectedFormat::RPM => Some(FormatLayout {
            category: "pkg",
            main_ext: ".rpm",
            use_registry: false,
            use_prefix_dir: false,
            use_meta_dir: true,
        }),
        DetectedFormat::Unknown => None,
    }
}

fn is_safe_segment(s: &str) -> bool {
    !s.is_empty()
        && !s.contains("..")
        && !s.contains('\\')
        && !s.starts_with('/')
        && !s.ends_with('/')
}

fn emit_app_steps(pkg: &PackagePayload, fmt: DetectedFormat, steps: &mut Vec<InstallStep>) {
    let layout = format_layout(fmt).expect("validated format has layout");
    let apps_root = String::from("/apps");
    let cat_root = format!("/apps/{}", layout.category);
    let app_root = format!("{}/{}", cat_root, pkg.id);
    let bin_dir = format!("{}/bin", app_root);

    let mut created_dirs = Vec::new();
    let mut push_dir = |dir: String, steps: &mut Vec<InstallStep>| {
        created_dirs.push(dir.clone());
        steps.push(InstallStep::CreateDir { path: dir });
    };

    push_dir(apps_root, steps);
    push_dir(cat_root, steps);
    push_dir(app_root.clone(), steps);
    push_dir(bin_dir.clone(), steps);

    if layout.use_prefix_dir {
        push_dir(format!("{}/prefix", app_root), steps);
    }
    if layout.use_meta_dir {
        push_dir(format!("{}/meta", app_root), steps);
    }

    let main_file = format!("{}/{}{}", bin_dir, pkg.id, layout.main_ext);
    let mut installed_files = Vec::new();
    installed_files.push(main_file.clone());
    steps.push(InstallStep::WriteFile {
        path: main_file.clone(),
        data: pkg.bytes.clone(),
    });

    if layout.use_meta_dir {
        let manifest_path = format!("{}/meta/manifest", app_root);
        let manifest = format!(
            "id={}\nname={}\nversion={}\nformat={}\n",
            pkg.id,
            pkg.name,
            pkg.version,
            fmt.label()
        );
        installed_files.push(manifest_path.clone());
        steps.push(InstallStep::WriteFile {
            path: manifest_path,
            data: manifest.into_bytes(),
        });
    }

    for (rel, data) in &pkg.extra_files {
        let extra_path = format!("{}/{}", app_root, rel.trim_start_matches('/'));
        installed_files.push(extra_path.clone());
        steps.push(InstallStep::WriteFile {
            path: extra_path,
            data: data.clone(),
        });
    }

    let mut registry_keys = Vec::new();
    if layout.use_registry {
        let base_key = format!("HKLM\\Software\\HKOS\\Apps\\{}", pkg.id);
        let pairs = [
            ("Name", pkg.name.as_str()),
            ("Version", pkg.version.as_str()),
            ("Format", fmt.label()),
            ("InstallDir", app_root.as_str()),
        ];
        for (k, v) in pairs {
            let full_key = format!("{}\\{}", base_key, k);
            registry_keys.push(full_key.clone());
            steps.push(InstallStep::SetRegistryKey {
                key: full_key,
                value: v.to_string(),
            });
        }
    }

    let mut shortcuts = Vec::new();
    if pkg.create_shortcut {
        shortcuts.push(pkg.id.clone());
        steps.push(InstallStep::CreateShortcut {
            id: pkg.id.clone(),
            name: pkg.name.clone(),
            target: main_file,
        });
    }

    steps.push(InstallStep::RegisterApp {
        record: InstalledAppRecord {
            id: pkg.id.clone(),
            name: pkg.name.clone(),
            version: pkg.version.clone(),
            arch: pkg.arch,
            format: fmt,
            deps: pkg.deps.clone(),
            created_dirs,
            installed_files,
            registry_keys,
            shortcuts,
        },
    });
}

/// Detect package formats, resolve dependency order via `DepGraph`, and build an `InstallPlan`.
pub fn plan_install(
    packages: &[PackagePayload],
    registry: &InstallRegistry,
) -> Result<InstallPlan, InstallError> {
    if packages.is_empty() {
        return Err(InstallError::EmptyRequest);
    }

    let mut pkg_map: BTreeMap<String, &PackagePayload> = BTreeMap::new();
    let mut detected_formats: BTreeMap<String, DetectedFormat> = BTreeMap::new();
    let mut graph = DepGraph::new();

    for pkg in packages {
        if !is_safe_segment(&pkg.id) || pkg.id.contains('/') {
            return Err(InstallError::InvalidPackage(format!(
                "invalid package id: {}",
                pkg.id
            )));
        }
        if pkg_map.contains_key(&pkg.id) {
            return Err(InstallError::DuplicatePackage(pkg.id.clone()));
        }
        if registry.contains(&pkg.id) {
            return Err(InstallError::AlreadyInstalled(pkg.id.clone()));
        }
        for (rel, _) in &pkg.extra_files {
            if rel.is_empty() || rel.contains("..") || rel.contains('\\') {
                return Err(InstallError::InvalidPackage(format!(
                    "unsafe extra file path '{}' in '{}'",
                    rel, pkg.id
                )));
            }
        }

        let fmt = detect_format(&pkg.bytes);
        if format_layout(fmt).is_none() {
            return Err(InstallError::UnsupportedFormat {
                id: pkg.id.clone(),
                format: fmt,
            });
        }

        pkg_map.insert(pkg.id.clone(), pkg);
        detected_formats.insert(pkg.id.clone(), fmt);
        graph.add_node(pkg.id.clone(), pkg.arch, pkg.deps.clone());
    }

    // Include already-installed dependencies in the graph so DepGraph validates
    // missing dependencies and architecture compatibility against them.
    for pkg in packages {
        for dep_id in &pkg.deps {
            if !pkg_map.contains_key(dep_id) {
                if let Some(installed) = registry.get(dep_id) {
                    graph.add_node(installed.id.clone(), installed.arch, Vec::new());
                }
            }
        }
    }

    let full_order = graph.resolve().map_err(InstallError::DependencyError)?;
    let mut order = Vec::new();
    let mut steps = Vec::new();

    for id in full_order {
        if let Some(&pkg) = pkg_map.get(&id) {
            let fmt = detected_formats[&id];
            order.push(id);
            emit_app_steps(pkg, fmt, &mut steps);
        }
    }

    Ok(InstallPlan {
        order,
        detected_formats,
        steps,
    })
}

/// Execute an `InstallPlan` transactionally, rolling back all committed steps on any error.
pub fn apply_plan<T: InstallTarget>(
    plan: &InstallPlan,
    target: &mut T,
    registry: &mut InstallRegistry,
) -> Result<(), InstallError> {
    let mut journal = RollbackJournal::new();

    for (idx, step) in plan.steps.iter().enumerate() {
        let step_res: Result<(), InstallError> = match step {
            InstallStep::CreateDir { path } => match target.create_dir(path) {
                Ok(created) => {
                    if created {
                        journal.push(UndoEntry::RemoveDir { path: path.clone() });
                    }
                    Ok(())
                }
                Err(e) => Err(e),
            },
            InstallStep::WriteFile { path, data } => match target.write_file(path, data) {
                Ok(previous) => {
                    journal.push(UndoEntry::RestoreFile {
                        path: path.clone(),
                        previous,
                    });
                    Ok(())
                }
                Err(e) => Err(e),
            },
            InstallStep::SetRegistryKey { key, value } => {
                match target.set_registry_key(key, value) {
                    Ok(previous) => {
                        journal.push(UndoEntry::RestoreRegistryKey {
                            key: key.clone(),
                            previous,
                        });
                        Ok(())
                    }
                    Err(e) => Err(e),
                }
            }
            InstallStep::CreateShortcut { id, name, target: tgt } => {
                match target.create_shortcut(id, name, tgt) {
                    Ok(previous) => {
                        journal.push(UndoEntry::RestoreShortcut {
                            id: id.clone(),
                            previous,
                        });
                        Ok(())
                    }
                    Err(e) => Err(e),
                }
            }
            InstallStep::RegisterApp { record } => match registry.register(record.clone()) {
                Ok(()) => {
                    journal.push(UndoEntry::UnregisterApp {
                        id: record.id.clone(),
                    });
                    Ok(())
                }
                Err(e) => Err(e),
            },
        };

        if let Err(err) = step_res {
            let cause = format!("{:?}", err);
            if let Err(rb_err) = journal.rollback(target, registry) {
                return Err(InstallError::RollbackFailed {
                    cause,
                    rollback_reason: format!("{:?}", rb_err),
                });
            }
            return Err(InstallError::StepFailed {
                step_index: idx,
                reason: cause,
            });
        }
    }

    Ok(())
}

/// Uninstall an application by ID, removing shortcuts, registry keys, files, and empty directories.
pub fn uninstall<T: InstallTarget>(
    app_id: &str,
    target: &mut T,
    registry: &mut InstallRegistry,
) -> Result<InstalledAppRecord, InstallError> {
    let record = registry
        .get(app_id)
        .cloned()
        .ok_or_else(|| InstallError::NotInstalled(app_id.to_string()))?;

    let dependents = registry.dependents_of(app_id);
    if !dependents.is_empty() {
        return Err(InstallError::HasDependents {
            id: app_id.to_string(),
            dependents,
        });
    }

    for sc in &record.shortcuts {
        target.delete_shortcut(sc)?;
    }
    for key in &record.registry_keys {
        target.delete_registry_key(key)?;
    }
    for file in &record.installed_files {
        target.delete_file(file)?;
    }
    for dir in record.created_dirs.iter().rev() {
        // Shared parent dirs like `/apps` or `/apps/win` may still contain other apps;
        // ignore non-empty errors when cleaning up shared parent directories.
        let _ = target.remove_dir(dir);
    }

    registry.unregister(app_id);
    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn make_pe(opt_magic: u16) -> Vec<u8> {
        let mut buf = vec![0u8; 0x80 + 4 + 20 + 240];
        buf[0] = b'M';
        buf[1] = b'Z';
        buf[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        buf[0x80..0x84].copy_from_slice(b"PE\0\0");
        let coff = 0x84;
        buf[coff + 16..coff + 18].copy_from_slice(&240u16.to_le_bytes());
        let opt = coff + 20;
        buf[opt..opt + 2].copy_from_slice(&opt_magic.to_le_bytes());
        buf
    }

    fn make_elf64() -> Vec<u8> {
        let mut buf = vec![0u8; 64];
        buf[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
        buf[4] = 2; // ELFCLASS64
        buf[5] = 1; // little-endian
        buf[18..20].copy_from_slice(&62u16.to_le_bytes()); // EM_X86_64
        buf
    }

    fn make_deb() -> Vec<u8> {
        b"!<arch>\ndebian-binary   0           0     0     644     4         `\n2.0\n"
            .to_vec()
    }

    struct FaultyTarget {
        inner: MemoryInstallTarget,
        fail_at_step: usize,
        ops: usize,
    }

    impl FaultyTarget {
        fn new(fail_at_step: usize) -> Self {
            Self {
                inner: MemoryInstallTarget::new(),
                fail_at_step,
                ops: 0,
            }
        }

        fn check_fault(&mut self) -> Result<(), InstallError> {
            let current = self.ops;
            self.ops = self.ops.saturating_add(1);
            if current == self.fail_at_step {
                Err(InstallError::TargetError(format!(
                    "injected I/O failure at op {}",
                    current
                )))
            } else {
                Ok(())
            }
        }
    }

    impl InstallTarget for FaultyTarget {
        fn create_dir(&mut self, path: &str) -> Result<bool, InstallError> {
            self.check_fault()?;
            self.inner.create_dir(path)
        }

        fn remove_dir(&mut self, path: &str) -> Result<(), InstallError> {
            self.inner.remove_dir(path)
        }

        fn write_file(&mut self, path: &str, data: &[u8]) -> Result<Option<Vec<u8>>, InstallError> {
            self.check_fault()?;
            self.inner.write_file(path, data)
        }

        fn delete_file(&mut self, path: &str) -> Result<(), InstallError> {
            self.inner.delete_file(path)
        }

        fn set_registry_key(
            &mut self,
            key: &str,
            value: &str,
        ) -> Result<Option<String>, InstallError> {
            self.check_fault()?;
            self.inner.set_registry_key(key, value)
        }

        fn delete_registry_key(&mut self, key: &str) -> Result<(), InstallError> {
            self.inner.delete_registry_key(key)
        }

        fn create_shortcut(
            &mut self,
            id: &str,
            name: &str,
            target: &str,
        ) -> Result<Option<(String, String)>, InstallError> {
            self.check_fault()?;
            self.inner.create_shortcut(id, name, target)
        }

        fn delete_shortcut(&mut self, id: &str) -> Result<(), InstallError> {
            self.inner.delete_shortcut(id)
        }
    }

    #[test]
    fn test_plan_pe64_pe32_elf64_deb() {
        let reg = InstallRegistry::new();

        let pe64 = PackagePayload::new("app64", "App64", "1.0.0", Arch::X86_64, make_pe(0x020B));
        let pe64_plan = plan_install(&[pe64], &reg).expect("PE64 plan");
        assert_eq!(pe64_plan.detected_formats["app64"], DetectedFormat::PE32Plus);
        assert!(pe64_plan.steps.iter().any(|s| matches!(
            s,
            InstallStep::WriteFile { path, .. } if path == "/apps/win/app64/bin/app64.exe"
        )));
        assert!(pe64_plan.steps.iter().any(|s| matches!(
            s,
            InstallStep::SetRegistryKey { key, .. } if key == "HKLM\\Software\\HKOS\\Apps\\app64\\Version"
        )));

        let pe32 = PackagePayload::new("app32", "App32", "1.0.0", Arch::X86, make_pe(0x010B));
        let pe32_plan = plan_install(&[pe32], &reg).expect("PE32 plan");
        assert_eq!(pe32_plan.detected_formats["app32"], DetectedFormat::PE32);
        assert!(pe32_plan.steps.iter().any(|s| matches!(
            s,
            InstallStep::WriteFile { path, .. } if path == "/apps/win/app32/bin/app32.exe"
        )));

        let elf64 = PackagePayload::new("hello", "Hello", "2.1.0", Arch::X86_64, make_elf64());
        let elf64_plan = plan_install(&[elf64], &reg).expect("ELF64 plan");
        assert_eq!(elf64_plan.detected_formats["hello"], DetectedFormat::ELF64);
        assert!(elf64_plan.steps.iter().any(|s| matches!(
            s,
            InstallStep::WriteFile { path, .. } if path == "/apps/linux/hello/bin/hello"
        )));
        assert!(!elf64_plan
            .steps
            .iter()
            .any(|s| matches!(s, InstallStep::SetRegistryKey { .. })));

        let deb = PackagePayload::new("curl", "cURL", "8.0.0", Arch::X86_64, make_deb());
        let deb_plan = plan_install(&[deb], &reg).expect("DEB plan");
        assert_eq!(deb_plan.detected_formats["curl"], DetectedFormat::DEB_AR);
        assert!(deb_plan.steps.iter().any(|s| matches!(
            s,
            InstallStep::WriteFile { path, .. } if path == "/apps/pkg/curl/bin/curl.deb"
        )));
        assert!(deb_plan.steps.iter().any(|s| matches!(
            s,
            InstallStep::WriteFile { path, .. } if path == "/apps/pkg/curl/meta/manifest"
        )));
    }

    #[test]
    fn test_dependency_ordering_and_validation() {
        let reg = InstallRegistry::new();

        let mut app = PackagePayload::new("editor", "Editor", "1.0", Arch::X86_64, make_elf64());
        app.deps = vec!["libcore".to_string()];

        let mut libcore =
            PackagePayload::new("libcore", "LibCore", "1.0", Arch::X86_64, make_elf64());
        libcore.deps = vec!["base-deb".to_string()];

        let base = PackagePayload::new("base-deb", "Base", "1.0", Arch::Any, make_deb());

        // Pass in reverse dependency order to verify DepGraph topological sort.
        let plan = plan_install(&[app, libcore, base], &reg).expect("plan should resolve");
        assert_eq!(plan.order, vec!["base-deb", "libcore", "editor"]);

        // Verify RegisterApp order matches dependency order.
        let reg_order: Vec<&str> = plan
            .steps
            .iter()
            .filter_map(|s| match s {
                InstallStep::RegisterApp { record } => Some(record.id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(reg_order, vec!["base-deb", "libcore", "editor"]);
    }

    #[test]
    fn test_mid_install_rollback_zero_leaks() {
        let mut reg = InstallRegistry::new();
        let mut app = PackagePayload::new("winapp", "WinApp", "3.2", Arch::X86_64, make_pe(0x020B));
        app.extra_files = vec![("readme.txt".to_string(), b"hello".to_vec())];

        let plan = plan_install(&[app], &reg).expect("plan");
        // Fail partway through (after dirs, main exe, extra file, and some registry keys).
        let mut target = FaultyTarget::new(8);
        let err = apply_plan(&plan, &mut target, &mut reg).expect_err("must fail at injected op");
        assert!(matches!(err, InstallError::StepFailed { .. }));

        // Assert zero leaked files, dirs, shortcuts, registry keys, or app records.
        assert!(target.inner.files.is_empty(), "leaked files: {:?}", target.inner.files);
        assert!(target.inner.dirs.is_empty(), "leaked dirs: {:?}", target.inner.dirs);
        assert!(
            target.inner.registry_keys.is_empty(),
            "leaked registry keys: {:?}",
            target.inner.registry_keys
        );
        assert!(
            target.inner.shortcuts.is_empty(),
            "leaked shortcuts: {:?}",
            target.inner.shortcuts
        );
        assert!(reg.is_empty(), "leaked registry records");
    }

    #[test]
    fn test_apply_and_uninstall_with_dependents() {
        let mut reg = InstallRegistry::new();
        let mut target = MemoryInstallTarget::new();

        let lib = PackagePayload::new("rt", "Runtime", "1.0", Arch::X86_64, make_pe(0x020B));
        let mut app = PackagePayload::new("game", "Game", "1.0", Arch::X86_64, make_pe(0x020B));
        app.deps = vec!["rt".to_string()];

        let plan = plan_install(&[app, lib], &reg).expect("plan");
        apply_plan(&plan, &mut target, &mut reg).expect("apply");
        assert_eq!(reg.len(), 2);
        assert!(target.files.contains_key("/apps/win/rt/bin/rt.exe"));
        assert!(target.files.contains_key("/apps/win/game/bin/game.exe"));
        assert!(target.shortcuts.contains_key("game"));

        // Uninstalling dependency while dependent is installed must fail.
        let dep_err = uninstall("rt", &mut target, &mut reg).expect_err("has dependent");
        assert!(matches!(dep_err, InstallError::HasDependents { .. }));

        // Uninstall dependent first, then dependency.
        uninstall("game", &mut target, &mut reg).expect("uninstall game");
        assert!(!target.files.contains_key("/apps/win/game/bin/game.exe"));
        assert!(!target.shortcuts.contains_key("game"));
        assert!(!target
            .registry_keys
            .contains_key("HKLM\\Software\\HKOS\\Apps\\game\\Version"));
        assert!(target.files.contains_key("/apps/win/rt/bin/rt.exe"));

        uninstall("rt", &mut target, &mut reg).expect("uninstall rt");
        assert!(target.files.is_empty());
        assert!(target.dirs.is_empty());
        assert!(target.registry_keys.is_empty());
        assert!(target.shortcuts.is_empty());
        assert!(reg.is_empty());
    }

    #[test]
    fn test_rejects_unknown_format() {
        let reg = InstallRegistry::new();
        let bad = PackagePayload::new("junk", "Junk", "0.1", Arch::Any, b"not a valid binary".to_vec());
        let err = plan_install(&[bad], &reg).expect_err("unknown format must fail");
        assert_eq!(
            err,
            InstallError::UnsupportedFormat {
                id: "junk".to_string(),
                format: DetectedFormat::Unknown,
            }
        );
    }

    #[test]
    fn hk_20_02_win_setup_msi_exe_consent_deps_upgrade_uninstall_and_rollback() {
        let mut tx = WinSetupTransaction::new();
        tx.add_runtime("vcrt140");
        tx.set_registry("HKLM\\Software\\Microsoft\\NET", "8.0");

        let m1 = WinSetupManifest {
            product_id: "acme-app".into(),
            version: "1.0.0".into(),
            format: WinSetupFormat::Msi,
            requires_elevation: true,
            requires_license_ack: true,
            required_runtimes: vec!["vcrt140".into()],
            required_reg_keys: vec!["HKLM\\Software\\Microsoft\\NET".into()],
            files: vec![
                ("C:\\Program Files\\Acme\\app.exe".into(), b"v1".to_vec()),
                ("C:\\Program Files\\Acme\\readme.txt".into(), b"doc".to_vec()),
            ],
            reg_writes: vec![("HKLM\\Software\\Acme\\Version".into(), "1.0.0".into())],
        };

        // Elevation & license gates enforced.
        assert_eq!(tx.execute(WinSetupOp::Install, &m1, WinSetupConsent { elevated: false, license_accepted: true }, None), Err(WinSetupError::ElevationRequired));
        assert_eq!(tx.execute(WinSetupOp::Install, &m1, WinSetupConsent { elevated: true, license_accepted: false }, None), Err(WinSetupError::LicenseConsentRequired));

        let ok_consent = WinSetupConsent { elevated: true, license_accepted: true };
        // Missing runtime refused.
        let mut missing_rt = m1.clone();
        missing_rt.required_runtimes.push("dx11-redist".into());
        assert_eq!(tx.execute(WinSetupOp::Install, &missing_rt, ok_consent, None), Err(WinSetupError::MissingRuntime("dx11-redist".into())));

        // Interrupted install rolls back completely.
        assert_eq!(tx.execute(WinSetupOp::Install, &m1, ok_consent, Some(1)), Err(WinSetupError::InterruptedRolledBack));
        assert!(!tx.is_installed("acme-app"));
        assert!(!tx.files.contains_key("C:\\Program Files\\Acme\\app.exe"));

        // Clean install succeeds.
        assert_eq!(tx.execute(WinSetupOp::Install, &m1, ok_consent, None), Ok(()));
        assert_eq!(tx.installed_version("acme-app"), Some("1.0.0"));

        // Interrupted upgrade rolls back to v1.0.0 cleanly.
        let mut m2 = m1.clone();
        m2.version = "2.0.0".into();
        m2.format = WinSetupFormat::Exe;
        m2.files[0].1 = b"v2".to_vec();
        m2.reg_writes[0].1 = "2.0.0".into();
        assert_eq!(tx.execute(WinSetupOp::Upgrade, &m2, ok_consent, Some(1)), Err(WinSetupError::InterruptedRolledBack));
        assert_eq!(tx.installed_version("acme-app"), Some("1.0.0"));
        assert_eq!(tx.files.get("C:\\Program Files\\Acme\\app.exe").map(Vec::as_slice), Some(b"v1".as_slice()));

        // Clean upgrade -> v2.0.0, then uninstall cleans files & registry.
        assert_eq!(tx.execute(WinSetupOp::Upgrade, &m2, ok_consent, None), Ok(()));
        assert_eq!(tx.installed_version("acme-app"), Some("2.0.0"));
        assert_eq!(tx.execute(WinSetupOp::Uninstall, &m2, ok_consent, None), Ok(()));
        assert!(!tx.is_installed("acme-app"));
        assert!(!tx.files.contains_key("C:\\Program Files\\Acme\\app.exe"));
        assert!(!tx.registry.contains_key("HKLM\\Software\\Acme\\Version"));
    }
}

// ============================================================================
// HK-20-02: Windows MSI/EXE Setup Transaction & Rollback
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WinSetupFormat { Msi, Exe }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WinSetupOp { Install, Upgrade, Uninstall }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WinSetupConsent {
    pub elevated: bool,
    pub license_accepted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WinSetupError {
    ElevationRequired,
    LicenseConsentRequired,
    MissingRuntime(String),
    MissingRegistryKey(String),
    AlreadyInstalled,
    NotInstalled,
    InterruptedRolledBack,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WinSetupManifest {
    pub product_id: String,
    pub version: String,
    pub format: WinSetupFormat,
    pub requires_elevation: bool,
    pub requires_license_ack: bool,
    pub required_runtimes: Vec<String>,
    pub required_reg_keys: Vec<String>,
    pub files: Vec<(String, Vec<u8>)>,
    pub reg_writes: Vec<(String, String)>,
}

/// Transactional Windows MSI/EXE setup & removal engine with consent gates and full rollback (`HK-20-02`).
#[derive(Debug, Default, Clone)]
pub struct WinSetupTransaction {
    products: BTreeMap<String, (String, Vec<String>, Vec<String>)>,
    runtimes: alloc::collections::BTreeSet<String>,
    pub files: BTreeMap<String, Vec<u8>>,
    pub registry: BTreeMap<String, String>,
}

impl WinSetupTransaction {
    pub fn new() -> Self { Self::default() }
    pub fn add_runtime(&mut self, name: &str) { self.runtimes.insert(String::from(name)); }
    pub fn set_registry(&mut self, k: &str, v: &str) { self.registry.insert(String::from(k), String::from(v)); }
    pub fn is_installed(&self, id: &str) -> bool { self.products.contains_key(id) }
    pub fn installed_version(&self, id: &str) -> Option<&str> { self.products.get(id).map(|p| p.0.as_str()) }

    pub fn execute(
        &mut self,
        op: WinSetupOp,
        m: &WinSetupManifest,
        consent: WinSetupConsent,
        fail_after_writes: Option<usize>,
    ) -> Result<(), WinSetupError> {
        if m.requires_elevation && !consent.elevated {
            return Err(WinSetupError::ElevationRequired);
        }
        if matches!(op, WinSetupOp::Install | WinSetupOp::Upgrade) && m.requires_license_ack && !consent.license_accepted {
            return Err(WinSetupError::LicenseConsentRequired);
        }
        match op {
            WinSetupOp::Install => {
                if self.products.contains_key(&m.product_id) {
                    return Err(WinSetupError::AlreadyInstalled);
                }
            }
            WinSetupOp::Upgrade | WinSetupOp::Uninstall => {
                if !self.products.contains_key(&m.product_id) {
                    return Err(WinSetupError::NotInstalled);
                }
            }
        }
        if matches!(op, WinSetupOp::Install | WinSetupOp::Upgrade) {
            for rt in &m.required_runtimes {
                if !self.runtimes.contains(rt) {
                    return Err(WinSetupError::MissingRuntime(rt.clone()));
                }
            }
            for rk in &m.required_reg_keys {
                if !self.registry.contains_key(rk) {
                    return Err(WinSetupError::MissingRegistryKey(rk.clone()));
                }
            }
        }
        let snap_products = self.products.clone();
        let snap_files = self.files.clone();
        let snap_reg = self.registry.clone();

        if op == WinSetupOp::Uninstall {
            if let Some((_, flist, rlist)) = self.products.remove(&m.product_id) {
                for f in flist { self.files.remove(&f); }
                for r in rlist { self.registry.remove(&r); }
            }
            return Ok(());
        }

        let mut writes = 0usize;
        let mut flist = Vec::new();
        for (p, data) in &m.files {
            if fail_after_writes == Some(writes) {
                self.products = snap_products;
                self.files = snap_files;
                self.registry = snap_reg;
                return Err(WinSetupError::InterruptedRolledBack);
            }
            self.files.insert(p.clone(), data.clone());
            flist.push(p.clone());
            writes += 1;
        }
        let mut rlist = Vec::new();
        for (k, v) in &m.reg_writes {
            if fail_after_writes == Some(writes) {
                self.products = snap_products;
                self.files = snap_files;
                self.registry = snap_reg;
                return Err(WinSetupError::InterruptedRolledBack);
            }
            self.registry.insert(k.clone(), v.clone());
            rlist.push(k.clone());
            writes += 1;
        }
        self.products.insert(m.product_id.clone(), (m.version.clone(), flist, rlist));
        Ok(())
    }
}
