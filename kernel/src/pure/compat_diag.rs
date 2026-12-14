// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Universal binary/package format detection, structured compatibility
//! diagnostics with deduplication, and dependency-graph topological resolution.
//! Pure `#![no_std]` + `alloc` module; zero `unsafe`, checked arithmetic, no FP.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
#[cfg(test)]
use alloc::vec;
use alloc::vec::Vec;

/// Detected executable, library, package, or script format from content bytes.
#[allow(non_camel_case_types)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DetectedFormat {
    PE32,
    PE32Plus,
    PE_CLR,
    ELF32,
    ELF64,
    ELFX32,
    MSI_OLE2,
    MSIX_ZIP,
    CAB,
    DEB_AR,
    RPM,
    AppImage,
    ShebangScript,
    BatchScript,
    Unknown,
}

impl DetectedFormat {
    /// Human-readable canonical label for the detected format.
    pub const fn label(self) -> &'static str {
        match self {
            Self::PE32 => "PE32",
            Self::PE32Plus => "PE32+",
            Self::PE_CLR => "PE/CLR (.NET)",
            Self::ELF32 => "ELF32",
            Self::ELF64 => "ELF64",
            Self::ELFX32 => "ELF-x32",
            Self::MSI_OLE2 => "MSI (OLE2)",
            Self::MSIX_ZIP => "MSIX/ZIP",
            Self::CAB => "CAB",
            Self::DEB_AR => "DEB (ar)",
            Self::RPM => "RPM",
            Self::AppImage => "AppImage",
            Self::ShebangScript => "Shebang Script",
            Self::BatchScript => "Batch Script",
            Self::Unknown => "Unknown",
        }
    }
}

/// Inspect raw content bytes and classify the binary, package, or script format.
pub fn detect_format(bytes: &[u8]) -> DetectedFormat {
    if bytes.is_empty() {
        return DetectedFormat::Unknown;
    }

    // 1. ELF (AppImage, ELF32, ELF64, ELFX32)
    if bytes.len() >= 4 && bytes[0..4] == [0x7F, b'E', b'L', b'F'] {
        return detect_elf(bytes);
    }

    // 2. PE / MZ (PE32, PE32Plus, PE_CLR)
    if bytes.len() >= 64 && &bytes[0..2] == b"MZ" {
        if let Some(pe_fmt) = detect_pe(bytes) {
            return pe_fmt;
        }
    }

    // 3. OLE2 Compound File (MSI)
    const OLE2_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    if bytes.len() >= 8 && bytes[0..8] == OLE2_MAGIC {
        return DetectedFormat::MSI_OLE2;
    }

    // 4. ZIP / MSIX / APPX
    if bytes.len() >= 4
        && (&bytes[0..4] == b"PK\x03\x04"
            || &bytes[0..4] == b"PK\x05\x06"
            || &bytes[0..4] == b"PK\x07\x08")
    {
        return DetectedFormat::MSIX_ZIP;
    }

    // 5. Microsoft Cabinet (CAB)
    if bytes.len() >= 8 && &bytes[0..4] == b"MSCF" {
        return DetectedFormat::CAB;
    }

    // 6. Debian ar archive (.deb)
    if bytes.len() >= 8 && &bytes[0..8] == b"!<arch>\n" {
        return DetectedFormat::DEB_AR;
    }

    // 7. RPM package lead
    if bytes.len() >= 4 && bytes[0..4] == [0xED, 0xAB, 0xEE, 0xDB] {
        return DetectedFormat::RPM;
    }

    // 8. Shebang script (#!)
    if bytes.len() >= 2 && &bytes[0..2] == b"#!" {
        return DetectedFormat::ShebangScript;
    }

    // 9. Windows Batch script (.bat / .cmd)
    if is_batch_script(bytes) {
        return DetectedFormat::BatchScript;
    }

    DetectedFormat::Unknown
}

fn read_u16_le(bytes: &[u8], off: usize) -> Option<u16> {
    let end = off.checked_add(2)?;
    let slice = bytes.get(off..end)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u16_be(bytes: &[u8], off: usize) -> Option<u16> {
    let end = off.checked_add(2)?;
    let slice = bytes.get(off..end)?;
    Some(u16::from_be_bytes([slice[0], slice[1]]))
}

fn read_u32_le(bytes: &[u8], off: usize) -> Option<u32> {
    let end = off.checked_add(4)?;
    let slice = bytes.get(off..end)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn detect_elf(bytes: &[u8]) -> DetectedFormat {
    if bytes.len() < 52 {
        return DetectedFormat::Unknown;
    }

    // AppImage Type 1 ("AI\x01") and Type 2 ("AI\x02") embed magic at EI_PAD (offset 8..11).
    if bytes[8] == b'A' && bytes[9] == b'I' && (bytes[10] == 1 || bytes[10] == 2) {
        return DetectedFormat::AppImage;
    }

    let ei_class = bytes[4];
    let ei_data = bytes[5];
    let e_machine = match ei_data {
        1 => read_u16_le(bytes, 18),
        2 => read_u16_be(bytes, 18),
        _ => None,
    };

    match ei_class {
        1 => {
            // ELFCLASS32 with EM_X86_64 (62) denotes x32 ABI.
            if e_machine == Some(62) {
                DetectedFormat::ELFX32
            } else {
                DetectedFormat::ELF32
            }
        }
        2 => {
            if bytes.len() >= 64 {
                DetectedFormat::ELF64
            } else {
                DetectedFormat::Unknown
            }
        }
        _ => DetectedFormat::Unknown,
    }
}

fn detect_pe(bytes: &[u8]) -> Option<DetectedFormat> {
    let e_lfanew = read_u32_le(bytes, 0x3C)? as usize;
    let sig_end = e_lfanew.checked_add(4)?;
    if bytes.get(e_lfanew..sig_end)? != b"PE\0\0" {
        return None;
    }

    let coff = sig_end;
    let _machine = read_u16_le(bytes, coff)?;
    let size_of_opt = read_u16_le(bytes, coff.checked_add(16)?)? as usize;
    let opt = coff.checked_add(20)?;
    if size_of_opt < 2 || bytes.len() < opt.checked_add(size_of_opt)? {
        return None;
    }

    let opt_magic = read_u16_le(bytes, opt)?;
    match opt_magic {
        0x010B => {
            // PE32: NumberOfRvaAndSizes at opt+92, DataDirectory[14] (CLR) at opt+208
            if has_clr_header(bytes, opt, size_of_opt, 92, 208) {
                Some(DetectedFormat::PE_CLR)
            } else {
                Some(DetectedFormat::PE32)
            }
        }
        0x020B => {
            // PE32+: NumberOfRvaAndSizes at opt+108, DataDirectory[14] (CLR) at opt+224
            if has_clr_header(bytes, opt, size_of_opt, 108, 224) {
                Some(DetectedFormat::PE_CLR)
            } else {
                Some(DetectedFormat::PE32Plus)
            }
        }
        _ => None,
    }
}

fn has_clr_header(
    bytes: &[u8],
    opt: usize,
    size_of_opt: usize,
    num_rva_rel: usize,
    clr_rel: usize,
) -> bool {
    let Some(clr_end_rel) = clr_rel.checked_add(8) else {
        return false;
    };
    if size_of_opt < clr_end_rel {
        return false;
    }
    let Some(num_rva_off) = opt.checked_add(num_rva_rel) else {
        return false;
    };
    let Some(clr_off) = opt.checked_add(clr_rel) else {
        return false;
    };
    let Some(num_rva) = read_u32_le(bytes, num_rva_off) else {
        return false;
    };
    if num_rva <= 14 {
        return false;
    }
    let Some(clr_rva) = read_u32_le(bytes, clr_off) else {
        return false;
    };
    let Some(clr_size) = clr_off.checked_add(4).and_then(|o| read_u32_le(bytes, o)) else {
        return false;
    };
    clr_rva != 0 && clr_size != 0
}

fn is_batch_script(bytes: &[u8]) -> bool {
    let mut s = bytes;
    // Strip UTF-8 BOM if present.
    if s.len() >= 3 && s[0..3] == [0xEF, 0xBB, 0xBF] {
        s = &s[3..];
    }
    // Trim leading ASCII whitespace.
    while let Some((&b, rest)) = s.split_first() {
        if b == b' ' || b == b'\t' || b == b'\r' || b == b'\n' {
            s = rest;
        } else {
            break;
        }
    }
    starts_with_ascii_ci(s, b"@echo")
        || starts_with_ascii_ci(s, b"echo off")
        || starts_with_ascii_ci(s, b"@rem ")
        || starts_with_ascii_ci(s, b"rem ")
        || starts_with_ascii_ci(s, b"setlocal")
        || s.starts_with(b":: ")
}

fn starts_with_ascii_ci(haystack: &[u8], needle: &[u8]) -> bool {
    if haystack.len() < needle.len() {
        return false;
    }
    haystack[..needle.len()]
        .iter()
        .zip(needle.iter())
        .all(|(a, b)| a.to_ascii_lowercase() == b.to_ascii_lowercase())
}

/// Severity level of a compatibility diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Info,
    Warning,
    Error,
    Fatal,
}

/// Classification of a compatibility failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FailureKind {
    MissingApi,
    MissingDll,
    MissingSharedLib,
    MissingSymbol,
    MissingRuntime,
    UnsupportedSyscall,
    UnsupportedIoctl,
    AbiMismatch,
    PermissionFailure,
    FilesystemIncompat,
    DependencyConflict,
    Crash,
}

impl FailureKind {
    /// Canonical string identifier used in deduplication keys.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MissingApi => "MissingApi",
            Self::MissingDll => "MissingDll",
            Self::MissingSharedLib => "MissingSharedLib",
            Self::MissingSymbol => "MissingSymbol",
            Self::MissingRuntime => "MissingRuntime",
            Self::UnsupportedSyscall => "UnsupportedSyscall",
            Self::UnsupportedIoctl => "UnsupportedIoctl",
            Self::AbiMismatch => "AbiMismatch",
            Self::PermissionFailure => "PermissionFailure",
            Self::FilesystemIncompat => "FilesystemIncompat",
            Self::DependencyConflict => "DependencyConflict",
            Self::Crash => "Crash",
        }
    }
}

/// Structured compatibility diagnostic event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompatDiagnostic {
    pub kind: FailureKind,
    pub severity: Severity,
    pub component: String,
    pub detail: String,
    pub remediation: Option<String>,
    pub count: u32,
}

impl CompatDiagnostic {
    /// Create a new diagnostic with an initial occurrence count of 1.
    pub fn new(
        kind: FailureKind,
        severity: Severity,
        component: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            severity,
            component: component.into(),
            detail: detail.into(),
            remediation: None,
            count: 1,
        }
    }

    /// Attach a suggested remediation hint.
    pub fn with_remediation(mut self, remediation: impl Into<String>) -> Self {
        self.remediation = Some(remediation.into());
        self
    }

    /// Deterministic deduplication key combining kind, component, and detail.
    pub fn dedup_key(&self) -> String {
        format!("{}:{}:{}", self.kind.as_str(), self.component, self.detail)
    }
}

/// Deduplicate diagnostics by `dedup_key()`, summing counts and keeping the highest severity.
pub fn deduplicate_diagnostics(items: Vec<CompatDiagnostic>) -> Vec<CompatDiagnostic> {
    let mut map: BTreeMap<String, CompatDiagnostic> = BTreeMap::new();
    for item in items {
        let key = item.dedup_key();
        if let Some(existing) = map.get_mut(&key) {
            existing.count = existing.count.saturating_add(item.count);
            if item.severity > existing.severity {
                existing.severity = item.severity;
            }
            if existing.remediation.is_none() && item.remediation.is_some() {
                existing.remediation = item.remediation;
            }
        } else {
            map.insert(key, item);
        }
    }
    map.into_values().collect()
}

/// Target execution architecture for dependency graph resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Arch {
    X86,
    X86_64,
    X32,
    Arm,
    Arm64,
    Any,
}

impl Arch {
    /// Returns true if `self` can depend on `dep` without an architecture mismatch.
    pub const fn is_compatible_with(self, dep: Arch) -> bool {
        matches!(
            (self, dep),
            (Arch::Any, _) | (_, Arch::Any) | (Arch::X86, Arch::X86)
                | (Arch::X86_64, Arch::X86_64)
                | (Arch::X32, Arch::X32)
                | (Arch::Arm, Arch::Arm)
                | (Arch::Arm64, Arch::Arm64)
        )
    }
}

/// Node in a dependency graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepNode {
    pub id: String,
    pub arch: Arch,
    pub deps: Vec<String>,
}

/// Errors produced by `DepGraph::resolve`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DepResolveError {
    Cycle(Vec<String>),
    ArchMismatch {
        node: String,
        node_arch: Arch,
        dep: String,
        dep_arch: Arch,
    },
    MissingDependency {
        node: String,
        dep: String,
    },
}

/// Dependency graph supporting topological resolution, cycle detection, and arch checks.
#[derive(Debug, Clone, Default)]
pub struct DepGraph {
    nodes: BTreeMap<String, DepNode>,
}

impl DepGraph {
    pub fn new() -> Self {
        Self {
            nodes: BTreeMap::new(),
        }
    }

    pub fn add_node(&mut self, id: impl Into<String>, arch: Arch, deps: Vec<String>) {
        let id = id.into();
        self.nodes.insert(id.clone(), DepNode { id, arch, deps });
    }

    /// Resolve dependencies in topological order (dependencies before dependents).
    pub fn resolve(&self) -> Result<Vec<String>, DepResolveError> {
        let mut in_degree: BTreeMap<String, usize> = BTreeMap::new();
        let mut dependents: BTreeMap<String, Vec<String>> = BTreeMap::new();

        for id in self.nodes.keys() {
            in_degree.insert(id.clone(), 0);
            dependents.insert(id.clone(), Vec::new());
        }

        // Validate edges (missing deps, arch mismatches) and build adjacency.
        for (id, node) in &self.nodes {
            let mut seen_deps = BTreeSet::new();
            for dep_id in &node.deps {
                let Some(dep_node) = self.nodes.get(dep_id) else {
                    return Err(DepResolveError::MissingDependency {
                        node: id.clone(),
                        dep: dep_id.clone(),
                    });
                };
                if !node.arch.is_compatible_with(dep_node.arch) {
                    return Err(DepResolveError::ArchMismatch {
                        node: id.clone(),
                        node_arch: node.arch,
                        dep: dep_id.clone(),
                        dep_arch: dep_node.arch,
                    });
                }
                if seen_deps.insert(dep_id.as_str()) {
                    if let Some(deg) = in_degree.get_mut(id) {
                        *deg = deg.saturating_add(1);
                    }
                    if let Some(list) = dependents.get_mut(dep_id) {
                        list.push(id.clone());
                    }
                }
            }
        }

        // Deterministic Kahn's algorithm using BTreeSet.
        let mut ready: BTreeSet<String> = in_degree
            .iter()
            .filter_map(|(id, &deg)| if deg == 0 { Some(id.clone()) } else { None })
            .collect();

        let mut order = Vec::with_capacity(self.nodes.len());
        while let Some(curr) = ready.pop_first() {
            order.push(curr.clone());
            if let Some(children) = dependents.get(&curr) {
                for child in children {
                    if let Some(deg) = in_degree.get_mut(child) {
                        *deg = deg.saturating_sub(1);
                        if *deg == 0 {
                            ready.insert(child.clone());
                        }
                    }
                }
            }
        }

        if order.len() < self.nodes.len() {
            let cycle = self.find_cycle(&in_degree);
            return Err(DepResolveError::Cycle(cycle));
        }

        Ok(order)
    }

    fn find_cycle(&self, remaining_deg: &BTreeMap<String, usize>) -> Vec<String> {
        let mut state: BTreeMap<String, u8> = BTreeMap::new(); // 0=unvisited, 1=visiting, 2=done
        let mut stack: Vec<String> = Vec::new();

        for id in self.nodes.keys() {
            if remaining_deg.get(id).copied().unwrap_or(0) == 0 {
                continue;
            }
            if state.get(id).copied().unwrap_or(0) != 0 {
                continue;
            }
            if let Some(cycle) = self.dfs_cycle(id, &mut state, &mut stack) {
                return cycle;
            }
        }
        Vec::new()
    }

    fn dfs_cycle(
        &self,
        curr: &str,
        state: &mut BTreeMap<String, u8>,
        stack: &mut Vec<String>,
    ) -> Option<Vec<String>> {
        state.insert(curr.to_string(), 1);
        stack.push(curr.to_string());

        if let Some(node) = self.nodes.get(curr) {
            for dep in &node.deps {
                let st = state.get(dep).copied().unwrap_or(0);
                if st == 1 {
                    if let Some(pos) = stack.iter().position(|x| x == dep) {
                        let mut cycle = stack[pos..].to_vec();
                        cycle.push(dep.clone());
                        return Some(cycle);
                    }
                } else if st == 0 {
                    if let Some(found) = self.dfs_cycle(dep, state, stack) {
                        return Some(found);
                    }
                }
            }
        }

        stack.pop();
        state.insert(curr.to_string(), 2);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_pe(magic_opt: u16, clr: bool) -> Vec<u8> {
        let mut buf = vec![0u8; 512];
        buf[0] = b'M';
        buf[1] = b'Z';
        let e_lfanew: u32 = 0x80;
        buf[0x3C..0x40].copy_from_slice(&e_lfanew.to_le_bytes());

        let pe = e_lfanew as usize;
        buf[pe..pe + 4].copy_from_slice(b"PE\0\0");
        let coff = pe + 4;
        let machine: u16 = if magic_opt == 0x010B { 0x014C } else { 0x8664 };
        buf[coff..coff + 2].copy_from_slice(&machine.to_le_bytes());
        let opt_size: u16 = 240;
        buf[coff + 16..coff + 18].copy_from_slice(&opt_size.to_le_bytes());

        let opt = coff + 20;
        buf[opt..opt + 2].copy_from_slice(&magic_opt.to_le_bytes());
        let (num_rva_rel, clr_rel) = if magic_opt == 0x010B { (92, 208) } else { (108, 224) };
        buf[opt + num_rva_rel..opt + num_rva_rel + 4].copy_from_slice(&16u32.to_le_bytes());
        if clr {
            buf[opt + clr_rel..opt + clr_rel + 4].copy_from_slice(&0x2000u32.to_le_bytes());
            buf[opt + clr_rel + 4..opt + clr_rel + 8].copy_from_slice(&0x48u32.to_le_bytes());
        }
        buf
    }

    fn make_elf(ei_class: u8, e_machine: u16, appimage_ver: Option<u8>) -> Vec<u8> {
        let mut buf = vec![0u8; 64];
        buf[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
        buf[4] = ei_class;
        buf[5] = 1; // ELFDATA2LSB
        if let Some(ver) = appimage_ver {
            buf[8] = b'A';
            buf[9] = b'I';
            buf[10] = ver;
        }
        buf[18..20].copy_from_slice(&e_machine.to_le_bytes());
        buf
    }

    #[test]
    fn detect_all_supported_formats() {
        assert_eq!(detect_format(&make_pe(0x010B, false)), DetectedFormat::PE32);
        assert_eq!(detect_format(&make_pe(0x020B, false)), DetectedFormat::PE32Plus);
        assert_eq!(detect_format(&make_pe(0x010B, true)), DetectedFormat::PE_CLR);
        assert_eq!(detect_format(&make_pe(0x020B, true)), DetectedFormat::PE_CLR);

        assert_eq!(detect_format(&make_elf(1, 3, None)), DetectedFormat::ELF32);
        assert_eq!(detect_format(&make_elf(2, 62, None)), DetectedFormat::ELF64);
        assert_eq!(detect_format(&make_elf(1, 62, None)), DetectedFormat::ELFX32);
        assert_eq!(detect_format(&make_elf(2, 62, Some(2))), DetectedFormat::AppImage);
        assert_eq!(detect_format(&make_elf(2, 62, Some(1))), DetectedFormat::AppImage);

        assert_eq!(
            detect_format(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0]),
            DetectedFormat::MSI_OLE2
        );
        assert_eq!(detect_format(b"PK\x03\x04rest"), DetectedFormat::MSIX_ZIP);
        assert_eq!(detect_format(b"MSCF\x00\x00\x00\x00"), DetectedFormat::CAB);
        assert_eq!(detect_format(b"!<arch>\ndebian-binary"), DetectedFormat::DEB_AR);
        assert_eq!(detect_format(&[0xED, 0xAB, 0xEE, 0xDB, 0x03, 0x00]), DetectedFormat::RPM);
        assert_eq!(detect_format(b"#!/bin/sh\necho hi\n"), DetectedFormat::ShebangScript);
        assert_eq!(detect_format(b"  @ECHO OFF\r\necho hi\r\n"), DetectedFormat::BatchScript);
        assert_eq!(detect_format(b"\xEF\xBB\xBFrem comment\r\n"), DetectedFormat::BatchScript);
        assert_eq!(detect_format(b""), DetectedFormat::Unknown);
        assert_eq!(detect_format(b"random bytes 1234"), DetectedFormat::Unknown);
    }

    #[test]
    fn detect_corrupt_pe_returns_unknown() {
        let mut buf = vec![0u8; 128];
        buf[0] = b'M';
        buf[1] = b'Z';
        buf[0x3C..0x40].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        assert_eq!(detect_format(&buf), DetectedFormat::Unknown);
    }

    #[test]
    fn diagnostics_dedup_key_and_aggregation() {
        let d1 = CompatDiagnostic::new(
            FailureKind::MissingDll,
            Severity::Warning,
            "user32.dll",
            "MessageBoxW",
        );
        let d2 = CompatDiagnostic::new(
            FailureKind::MissingDll,
            Severity::Error,
            "user32.dll",
            "MessageBoxW",
        )
        .with_remediation("Install Win32 user32 shim");
        let d3 = CompatDiagnostic::new(
            FailureKind::UnsupportedSyscall,
            Severity::Fatal,
            "linux_abi",
            "syscall 435",
        );

        assert_eq!(d1.dedup_key(), d2.dedup_key());
        assert_ne!(d1.dedup_key(), d3.dedup_key());

        let deduped = deduplicate_diagnostics(vec![d1, d2, d3]);
        assert_eq!(deduped.len(), 2);

        let dll_diag = deduped
            .iter()
            .find(|d| d.kind == FailureKind::MissingDll)
            .expect("missing dll diagnostic");
        assert_eq!(dll_diag.count, 2);
        assert_eq!(dll_diag.severity, Severity::Error);
        assert_eq!(
            dll_diag.remediation.as_deref(),
            Some("Install Win32 user32 shim")
        );
    }

    #[test]
    fn dep_graph_topological_sort() {
        let mut g = DepGraph::new();
        g.add_node("app", Arch::X86_64, vec!["libgui".into(), "script".into()]);
        g.add_node("libgui", Arch::X86_64, vec!["libc".into()]);
        g.add_node("libc", Arch::X86_64, vec![]);
        g.add_node("script", Arch::Any, vec![]);

        let order = g.resolve().expect("valid DAG should resolve");
        assert_eq!(order.len(), 4);

        let pos = |name: &str| order.iter().position(|x| x == name).unwrap();
        assert!(pos("libc") < pos("libgui"));
        assert!(pos("libgui") < pos("app"));
        assert!(pos("script") < pos("app"));
    }

    #[test]
    fn dep_graph_cycle_detection() {
        let mut g = DepGraph::new();
        g.add_node("a", Arch::X86_64, vec!["b".into()]);
        g.add_node("b", Arch::X86_64, vec!["c".into()]);
        g.add_node("c", Arch::X86_64, vec!["a".into()]);

        let err = g.resolve().unwrap_err();
        match err {
            DepResolveError::Cycle(nodes) => {
                assert!(nodes.len() >= 3);
                assert_eq!(nodes.first(), nodes.last());
            }
            other => panic!("expected Cycle, got {:?}", other),
        }
    }

    #[test]
    fn dep_graph_arch_mismatch_detection() {
        let mut g = DepGraph::new();
        g.add_node("app64", Arch::X86_64, vec!["plugin32".into()]);
        g.add_node("plugin32", Arch::X86, vec![]);

        let err = g.resolve().unwrap_err();
        assert_eq!(
            err,
            DepResolveError::ArchMismatch {
                node: "app64".into(),
                node_arch: Arch::X86_64,
                dep: "plugin32".into(),
                dep_arch: Arch::X86,
            }
        );
    }

    #[test]
    fn dep_graph_missing_dependency_detection() {
        let mut g = DepGraph::new();
        g.add_node("app", Arch::X86_64, vec!["nonexistent".into()]);

        let err = g.resolve().unwrap_err();
        assert_eq!(
            err,
            DepResolveError::MissingDependency {
                node: "app".into(),
                dep: "nonexistent".into(),
            }
        );
    }
}
