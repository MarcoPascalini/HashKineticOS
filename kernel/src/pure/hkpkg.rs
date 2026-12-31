// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! `hk` package manager plan logic (host-tested): Release index hashes, .deb (ar) member layout
//! and a dependency resolver. Signature/hash computation is done by the caller (crypto.rs).
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use super::debpkg::{self, Stanza};

/// One "SHA256:" entry of a Release/InRelease file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexEntry { pub sha256: [u8; 32], pub size: u64, pub path: String }

fn hex32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 { return None; }
    let mut o = [0u8; 32];
    for i in 0..32 { o[i] = u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()?; }
    Some(o)
}

/// Parse the SHA256 list of a (signature-verified) Release file. Refuses absolute or '..' paths.
pub fn release_sha256(release: &str) -> Option<Vec<IndexEntry>> {
    let st = debpkg::parse_stanzas(release)?;
    let f = st.first()?.get("SHA256")?;
    let mut out = Vec::new();
    for l in f.lines() {
        let l = l.trim();
        if l.is_empty() { continue; }
        let mut it = l.split_whitespace();
        let (h, sz, p) = (it.next()?, it.next()?, it.next()?);
        if it.next().is_some() || !safe_path(p) { return None; }
        out.push(IndexEntry { sha256: hex32(h)?, size: sz.parse().ok()?, path: String::from(p) });
    }
    if out.is_empty() { None } else { Some(out) }
}

pub fn safe_path(p: &str) -> bool {
    !p.is_empty() && !p.starts_with('/') && !p.contains('\\') && !p.contains('\0') && p.split('/').all(|c| !c.is_empty() && c != "." && c != "..")
}

/// Accept downloaded bytes only when size and SHA-256 match the signed index.
pub fn check_download(e: &IndexEntry, len: u64, sha256: &[u8; 32]) -> bool { e.size == len && &e.sha256 == sha256 }

/// Parsed metadata from a signed Debian/Ubuntu Release file for freshness, rollback and arch checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseMeta {
    pub origin: Option<String>,
    pub suite: Option<String>,
    pub codename: Option<String>,
    pub date: Option<u64>,
    pub valid_until: Option<u64>,
    pub architectures: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleasePolicyError { MissingDate, Expired, Rollback, WrongSuite, UnsupportedArch }

/// Parse an RFC 2822 UTC date as used in Debian/Ubuntu Release files ("Sat, 06 Dec 2026 10:15:30 UTC") into Unix seconds.
pub fn parse_rfc2822_utc(s: &str) -> Option<u64> {
    let s = s.trim();
    let rest = match s.find(',') { Some(p) => s[p + 1..].trim(), None => s };
    let mut it = rest.split_whitespace();
    let day: u64 = it.next()?.parse().ok()?;
    let mon: u64 = match it.next()? {
        "Jan" => 1, "Feb" => 2, "Mar" => 3, "Apr" => 4, "May" => 5, "Jun" => 6,
        "Jul" => 7, "Aug" => 8, "Sep" => 9, "Oct" => 10, "Nov" => 11, "Dec" => 12,
        _ => return None,
    };
    let year: u64 = it.next()?.parse().ok()?;
    let hms = it.next()?;
    let tz = it.next()?;
    if !matches!(tz, "UTC" | "GMT" | "+0000") || it.next().is_some() { return None; }
    let mut ti = hms.split(':');
    let (hh, mm, ss): (u64, u64, u64) = (ti.next()?.parse().ok()?, ti.next()?.parse().ok()?, ti.next()?.parse().ok()?);
    if ti.next().is_some() || year < 1970 || day == 0 || day > 31 || hh > 23 || mm > 59 || ss > 60 { return None; }
    // Howard Hinnant's civil_from_days inverse (days since 1970-01-01).
    let y = if mon <= 2 { year - 1 } else { year };
    let era = y / 400;
    let yoe = y - era * 400;
    let m = if mon > 2 { mon - 3 } else { mon + 9 };
    let doy = (153 * m + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe;
    let unix_days = days.checked_sub(719_468)?;
    Some(unix_days * 86_400 + hh * 3600 + mm * 60 + ss.min(59))
}

pub fn parse_release_meta(release: &str) -> Option<ReleaseMeta> {
    let st = debpkg::parse_stanzas(release)?;
    let first = st.first()?;
    let date = first.get("Date").and_then(parse_rfc2822_utc);
    let valid_until = first.get("Valid-Until").and_then(parse_rfc2822_utc);
    let architectures = first.get("Architectures")
        .map(|a| a.split_whitespace().map(String::from).collect())
        .unwrap_or_default();
    Some(ReleaseMeta {
        origin: first.get("Origin").map(String::from),
        suite: first.get("Suite").map(String::from),
        codename: first.get("Codename").map(String::from),
        date,
        valid_until,
        architectures,
    })
}

/// Enforce signed-release freshness (Valid-Until), rollback resistance (monotonic Date), suite/codename pinning and arch support.
pub fn check_release_meta(
    meta: &ReleaseMeta,
    now_unix: u64,
    min_date_unix: Option<u64>,
    expected_suite: Option<&str>,
    expected_arch: Option<&str>,
) -> Result<(), ReleasePolicyError> {
    let date = meta.date.ok_or(ReleasePolicyError::MissingDate)?;
    if let Some(min_d) = min_date_unix {
        if date < min_d { return Err(ReleasePolicyError::Rollback); }
    }
    if let Some(vu) = meta.valid_until {
        if now_unix > vu { return Err(ReleasePolicyError::Expired); }
    }
    if let Some(exp) = expected_suite {
        let ok = meta.suite.as_deref() == Some(exp) || meta.codename.as_deref() == Some(exp);
        if !ok { return Err(ReleasePolicyError::WrongSuite); }
    }
    if let Some(arch) = expected_arch {
        if !meta.architectures.iter().any(|a| a == arch) { return Err(ReleasePolicyError::UnsupportedArch); }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member { pub name: String, pub offset: usize, pub size: usize }

/// Members of a .deb (ar) archive; requires debian-binary "2.x" first, then control.tar.*, data.tar.*.
pub fn deb_members(b: &[u8]) -> Option<Vec<Member>> {
    if !b.starts_with(b"!<arch>\n") { return None; }
    let mut p = 8;
    let mut out = Vec::new();
    while p < b.len() {
        let h = b.get(p..p + 60)?;
        if &h[58..60] != b"`\n" { return None; }
        let name = core::str::from_utf8(&h[0..16]).ok()?.trim_end().trim_end_matches('/');
        let size: usize = core::str::from_utf8(&h[48..58]).ok()?.trim().parse().ok()?;
        let off = p + 60;
        let end = off.checked_add(size)?;
        if end > b.len() || !safe_path(name) || name.contains('/') { return None; }
        out.push(Member { name: String::from(name), offset: off, size });
        p = end + (size & 1);
    }
    let ok = out.len() >= 3
        && out[0].name == "debian-binary" && b[out[0].offset..out[0].offset + out[0].size].starts_with(b"2.")
        && out[1].name.starts_with("control.tar") && out[2].name.starts_with("data.tar");
    if ok { Some(out) } else { None }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ResolveError { NotFound(String), Unsatisfiable(String), Conflict(String, String), Malformed(String), TooComplex }

/// Candidate index: package name -> stanzas (newest first) and virtual name -> providers.
/// Versioned Provides ("foo (= 1.2)") can satisfy versioned dependencies; unversioned ones only unversioned deps.
pub struct Index { pkgs: BTreeMap<String, Vec<Stanza>>, provides: BTreeMap<String, Vec<(String, Option<String>)>> }
impl Index {
    /// All stanzas, any architecture.
    pub fn new(stanzas: Vec<Stanza>) -> Index { Self::build(stanzas, None) }
    /// Whether `name` is present in the package index.
    pub fn has(&self, name: &str) -> bool { self.pkgs.contains_key(name) }
    /// Only stanzas for `arch` or `Architecture: all` (stanzas without Architecture are dropped).
    pub fn for_arch(stanzas: Vec<Stanza>, arch: &str) -> Index { Self::build(stanzas, Some(arch)) }
    fn build(stanzas: Vec<Stanza>, arch: Option<&str>) -> Index {
        let mut pkgs: BTreeMap<String, Vec<Stanza>> = BTreeMap::new();
        let mut provides: BTreeMap<String, Vec<(String, Option<String>)>> = BTreeMap::new();
        for s in stanzas {
            let (Some(n), Some(v)) = (s.get("Package"), s.get("Version")) else { continue };
            if debpkg::split(v).is_none() { continue; }
            if let Some(a) = arch { match s.get("Architecture") { Some(x) if x == a || x == "all" => {}, _ => continue } }
            let n = String::from(n);
            if let Some(pv) = s.get("Provides").and_then(debpkg::parse_depends) {
                for g in pv { for d in g {
                    let ver = match d.constraint { Some((debpkg::Rel::Eq, v)) => Some(v), Some(_) => continue, None => None };
                    let e = provides.entry(d.name).or_default();
                    if !e.contains(&(n.clone(), ver.clone())) { e.push((n.clone(), ver)); }
                } }
            }
            pkgs.entry(n).or_default().push(s);
        }
        for v in pkgs.values_mut() {
            v.sort_by(|a, b| debpkg::compare(b.get("Version").unwrap(), a.get("Version").unwrap()).unwrap_or(core::cmp::Ordering::Equal));
        }
        Index { pkgs, provides }
    }
    /// Candidate stanzas able to satisfy `d`, best first: the real package's matching versions, then providers.
    fn candidates(&self, d: &debpkg::Dep) -> Vec<&Stanza> {
        let mut out: Vec<&Stanza> = Vec::new();
        if let Some(v) = self.pkgs.get(&d.name) {
            out.extend(v.iter().filter(|s| d.constraint.as_ref().map_or(true, |c| debpkg::satisfies(s.get("Version").unwrap(), c))));
        }
        for (p, pv) in self.provides.get(&d.name).map(|v| v.as_slice()).unwrap_or(&[]) {
            let ok = match (&d.constraint, pv) { (None, _) => true, (Some(c), Some(v)) => debpkg::satisfies(v, c), (Some(_), None) => false };
            if !ok { continue; }
            if let Some(s) = self.pkgs.get(p).and_then(|v| v.iter().find(|s| provides_ver(s, &d.name) == Some(pv.clone()))) {
                if !out.iter().any(|o| core::ptr::eq(*o, s)) { out.push(s); }
            }
        }
        out
    }
    fn find(&self, name: &str, ver: &str) -> Option<&Stanza> { self.pkgs.get(name)?.iter().find(|s| s.get("Version") == Some(ver)) }
}

fn provides_ver(s: &Stanza, virt: &str) -> Option<Option<String>> {
    let g = debpkg::parse_depends(s.get("Provides")?)?;
    g.into_iter().flatten().find(|d| d.name == virt).map(|d| d.constraint.map(|c| c.1))
}

/// What is already on the system: name -> version, plus what those packages provide and conflict with/break.
#[derive(Default, Clone)]
pub struct Installed { pub versions: BTreeMap<String, String>, provides: Vec<(String, String, Option<String>)>, decls: Vec<(String, Vec<debpkg::Dep>)> }
impl Installed {
    pub fn from_versions(v: &BTreeMap<String, String>) -> Installed { Installed { versions: v.clone(), ..Default::default() } }
    /// From installed-database stanzas (Package, Version, Provides, Conflicts, Breaks).
    pub fn from_stanzas(st: &[Stanza]) -> Result<Installed, ResolveError> {
        let mut i = Installed::default();
        for s in st {
            let (Some(n), Some(v)) = (s.get("Package"), s.get("Version")) else { return Err(ResolveError::Malformed(String::from("installed"))) };
            i.versions.insert(String::from(n), String::from(v));
            let (p, d) = facts(s)?; i.provides.extend(p); i.decls.push((String::from(n), d));
        }
        Ok(i)
    }
}

/// (provider, virtual, version) and flattened Conflicts+Breaks of one stanza.
fn facts(s: &Stanza) -> Result<(Vec<(String, String, Option<String>)>, Vec<debpkg::Dep>), ResolveError> {
    let n = String::from(s.get("Package").unwrap_or(""));
    let bad = || ResolveError::Malformed(n.clone());
    let mut p = Vec::new();
    if let Some(f) = s.get("Provides") {
        for d in debpkg::parse_depends(f).ok_or_else(bad)?.into_iter().flatten() {
            p.push((n.clone(), d.name, d.constraint.map(|c| c.1)));
        }
    }
    let mut c = Vec::new();
    for f in ["Conflicts", "Breaks"] { if let Some(x) = s.get(f) { c.extend(debpkg::parse_depends(x).ok_or_else(bad)?.into_iter().flatten()); } }
    Ok((p, c))
}

#[derive(Clone)]
struct St { chosen: BTreeMap<String, String>, order: Vec<(String, String)>, provides: Vec<(String, String, Option<String>)>, decls: Vec<(String, Vec<debpkg::Dep>)>, budget: u32 }

const BUDGET: u32 = 100_000;

/// Version of `name` that will be present: newly chosen wins over installed.
fn present<'a>(st: &'a St, inst: &'a Installed, name: &str) -> Option<&'a str> {
    st.chosen.get(name).or_else(|| inst.versions.get(name)).map(|s| s.as_str())
}
fn live_provides<'a>(st: &'a St, inst: &'a Installed) -> impl Iterator<Item = &'a (String, String, Option<String>)> {
    st.provides.iter().chain(inst.provides.iter().filter(|(p, _, _)| !st.chosen.contains_key(p)))
}
/// Does `d` match an existing package (by real name, or by what it provides), other than `skip`?
fn matches(st: &St, inst: &Installed, d: &debpkg::Dep, skip: &str) -> Option<String> {
    if d.name != skip { if let Some(v) = present(st, inst, &d.name) {
        if d.constraint.as_ref().map_or(true, |c| debpkg::satisfies(v, c)) { return Some(d.name.clone()); }
    } }
    live_provides(st, inst).find(|(p, virt, pv)| p != skip && *virt == d.name && match (&d.constraint, pv) {
        (None, _) => true, (Some(c), Some(v)) => debpkg::satisfies(v, c), _ => false }).map(|(p, _, _)| p.clone())
}

fn visit(idx: &Index, s: &Stanza, inst: &Installed, st: &mut St) -> Result<(), ResolveError> {
    st.budget = st.budget.checked_sub(1).ok_or(ResolveError::TooComplex)?;
    let name = String::from(s.get("Package").unwrap());
    let ver = String::from(s.get("Version").unwrap());
    if let Some(v) = st.chosen.get(&name) { return if *v == ver { Ok(()) } else { Err(ResolveError::Conflict(name, ver)) }; }
    if inst.versions.get(&name) == Some(&ver) { return Ok(()); }
    let (prov, decls) = facts(s)?;
    // Conflicts/Breaks in both directions, against everything that will be present.
    for d in &decls { if let Some(p) = matches(st, inst, d, &name) { return Err(ResolveError::Conflict(name, p)); } }
    let mut me = St { provides: prov.clone(), decls: Vec::new(), chosen: BTreeMap::new(), order: Vec::new(), budget: 0 };
    me.chosen.insert(name.clone(), ver.clone());
    let others = st.decls.iter().chain(inst.decls.iter().filter(|(p, _)| !st.chosen.contains_key(p)));
    for (owner, ds) in others { if *owner == name { continue; } for d in ds {
        if matches(&me, &Installed::default(), d, owner).is_some() { return Err(ResolveError::Conflict(owner.clone(), name)); }
    } }
    // Reserve the exact version before descending. Cycles must satisfy the
    // same version and conflict checks as completed packages. Candidate
    // snapshots roll back this reservation when a dependency fails.
    st.chosen.insert(name.clone(), ver.clone());
    st.provides.extend(prov); st.decls.push((name.clone(), decls));
    for field in ["Pre-Depends", "Depends"] {
        let Some(f) = s.get(field) else { continue };
        let groups = debpkg::parse_depends(f).ok_or_else(|| ResolveError::Malformed(name.clone()))?;
        'g: for g in groups {
            if g.iter().any(|d| matches(st, inst, d, "").is_some()) { continue; }
            let mut err = ResolveError::Unsatisfiable(alloc::format!("{} needs {}", name, g[0].name));
            for d in &g { for c in idx.candidates(d) {
                let snap = st.clone();
                match visit(idx, c, inst, st) {
                    Ok(()) => continue 'g,
                    Err(ResolveError::TooComplex) => return Err(ResolveError::TooComplex),
                    Err(e) => { let b = st.budget; *st = snap; st.budget = b; if !matches!(err, ResolveError::Conflict(..)) { err = e; } }
                }
            } }
            return Err(err);
        }
    }
    st.order.push((name, ver));
    Ok(())
}

/// Resolve `wanted` plus Pre-Depends/Depends into an install order (dependencies first), trying later
/// alternatives and older versions when one fails, and refusing Conflicts/Breaks in either direction.
pub fn resolve_with(idx: &Index, wanted: &[&str], inst: &Installed) -> Result<Vec<(String, String)>, ResolveError> {
    let mut st = St { chosen: BTreeMap::new(), order: Vec::new(), provides: Vec::new(), decls: Vec::new(), budget: BUDGET };
    for w in wanted {
        let d = debpkg::Dep { name: String::from(*w), constraint: None };
        let cs = idx.candidates(&d);
        if cs.is_empty() { return Err(ResolveError::NotFound(String::from(*w))); }
        let mut last = None;
        for c in cs {
            let snap = st.clone();
            match visit(idx, c, inst, &mut st) {
                Ok(()) => { last = None; break; }
                Err(ResolveError::TooComplex) => return Err(ResolveError::TooComplex),
                Err(e) => { let b = st.budget; st = snap; st.budget = b; last.get_or_insert(e); }
            }
        }
        if let Some(e) = last { return Err(e); }
    }
    Ok(st.order)
}

/// Compatibility wrapper: installed packages known only by name -> version.
pub fn resolve(idx: &Index, wanted: &[&str], installed: &BTreeMap<String, String>) -> Result<Vec<(String, String)>, ResolveError> {
    resolve_with(idx, wanted, &Installed::from_versions(installed))
}

/// Fields hk needs from a Packages index; everything else (long descriptions, tags, checksums it does not use)
/// is dropped so the saved index stays small. Package order and field values are kept unchanged.
pub const KEPT_FIELDS: &[&str] = &["Package", "Version", "Architecture", "Depends", "Pre-Depends", "Provides", "Conflicts", "Breaks", "Filename", "Size", "SHA256", "Description", "Section", "Installed-Size", "Multi-Arch", "Essential"];
pub fn trim_index(text: &str) -> String {
    let mut out = String::with_capacity(text.len() / 3);
    let mut keep = false;
    for line in text.split('\n') {
        if line.is_empty() { if !out.ends_with("\n\n") && !out.is_empty() { out.push('\n'); } keep = false; continue; }
        if line.starts_with(' ') || line.starts_with('\t') { continue; } // multi-line values: hk keeps only first lines
        let field = line.split(':').next().unwrap_or("");
        keep = KEPT_FIELDS.iter().any(|f| f.eq_ignore_ascii_case(field));
        if keep { out.push_str(line); out.push('\n'); }
    }
    let _ = keep;
    while out.ends_with("\n\n") { out.pop(); }
    out
}
/// One package to download and install, with the archive path and hash from the signed Packages index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanItem { pub package: String, pub version: String, pub filename: String, pub size: u64, pub sha256: [u8; 32] }

/// Resolve and turn the result into a download/install plan; every item needs a safe Filename, Size and SHA256.
pub fn plan(idx: &Index, wanted: &[&str], inst: &Installed) -> Result<Vec<PlanItem>, ResolveError> {
    let mut out = Vec::new();
    for (n, v) in resolve_with(idx, wanted, inst)? {
        let s = idx.find(&n, &v).ok_or_else(|| ResolveError::Malformed(n.clone()))?;
        let bad = || ResolveError::Malformed(n.clone());
        let filename = s.get("Filename").filter(|f| safe_path(f) && f.ends_with(".deb")).ok_or_else(bad)?;
        let size = s.get("Size").and_then(|x| x.parse::<u64>().ok()).filter(|&x| x > 0).ok_or_else(bad)?;
        let sha256 = s.get("SHA256").and_then(hex32).ok_or_else(bad)?;
        out.push(PlanItem { package: n.clone(), version: v, filename: String::from(filename), size, sha256 });
    }
    Ok(out)
}

/// Supported package target architectures for Wave 8 multi-arch resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Arch {
    Amd64,
    I386,
    All,
}

impl Arch {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "amd64" => Some(Self::Amd64),
            "i386" => Some(Self::I386),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Amd64 => "amd64",
            Self::I386 => "i386",
            Self::All => "all",
        }
    }

    /// True if a package of architecture `self` can be installed on `host`.
    /// `Arch::All` is always compatible; `I386` on `Amd64` requires `allow_foreign_i386`.
    pub fn is_compatible(self, host: Arch, allow_foreign_i386: bool) -> bool {
        match (self, host) {
            (Self::All, _) => true,
            (a, b) if a == b => true,
            (Self::I386, Self::Amd64) => allow_foreign_i386,
            _ => false,
        }
    }
}

/// Debian/Ubuntu `Multi-Arch` control field semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MultiArch {
    No,
    Same,
    Foreign,
    Allowed,
}

impl MultiArch {
    pub fn parse(field: Option<&str>) -> Option<Self> {
        match field.map(str::trim) {
            None | Some("no") => Some(Self::No),
            Some("same") => Some(Self::Same),
            Some("foreign") => Some(Self::Foreign),
            Some("allowed") => Some(Self::Allowed),
            _ => None,
        }
    }

    /// Whether a package with `(self, pkg_arch)` satisfies a dependency from `dep_arch`.
    /// `any_qualifier` is true when the dependency uses the `:any` arch qualifier.
    pub fn satisfies_dep(self, pkg_arch: Arch, dep_arch: Arch, any_qualifier: bool) -> bool {
        match self {
            Self::Foreign => true,
            Self::Allowed => {
                any_qualifier || pkg_arch == dep_arch || pkg_arch == Arch::All || dep_arch == Arch::All
            }
            Self::No | Self::Same => {
                !any_qualifier && (pkg_arch == dep_arch || pkg_arch == Arch::All || dep_arch == Arch::All)
            }
        }
    }

    /// Whether two concrete architectures of the same package may be co-installed.
    pub fn coinstallable(self, a: Arch, b: Arch) -> bool {
        matches!(self, Self::Same) && a != b && a != Arch::All && b != Arch::All
    }
}

fn is_clean_abs_path(p: &str) -> bool {
    if !p.starts_with('/') || p.contains('\\') || p.contains('\0') {
        return false;
    }
    if p == "/" {
        return true;
    }
    let rest = &p[1..];
    !rest.ends_with('/') && rest.split('/').all(|c| !c.is_empty() && c != "." && c != "..")
}

fn path_within(path: &str, root: &str) -> bool {
    if path == root {
        return true;
    }
    if root == "/" {
        return path.starts_with('/');
    }
    path.strip_prefix(root).is_some_and(|rest| rest.starts_with('/'))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SandboxError {
    InvalidAppId,
    PathOutsideSandbox,
    ReadOnlySystemPath,
    ScriptsDisabled,
    ScriptWarningUnacknowledged,
}

/// Per-app sandboxed rootfs and maintainer-script policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxPolicy {
    pub app_id: String,
    pub prefix_root: String,
    pub read_only_system_dirs: Vec<String>,
    pub require_script_warning_ack: bool,
    pub allow_maintainer_scripts: bool,
}

impl SandboxPolicy {
    pub fn default_for_app(app_id: &str) -> Result<Self, SandboxError> {
        if !safe_path(app_id) || app_id.contains('/') {
            return Err(SandboxError::InvalidAppId);
        }
        Ok(Self {
            app_id: String::from(app_id),
            prefix_root: alloc::format!("/var/lib/hk/sandboxes/{}", app_id),
            read_only_system_dirs: alloc::vec![
                String::from("/bin"),
                String::from("/etc"),
                String::from("/lib"),
                String::from("/lib64"),
                String::from("/sbin"),
                String::from("/usr"),
            ],
            require_script_warning_ack: true,
            allow_maintainer_scripts: false,
        })
    }

    /// True if `path` is a clean absolute path inside `prefix_root` and outside all read-only system dirs.
    pub fn can_write(&self, path: &str) -> bool {
        if !is_clean_abs_path(path) || !is_clean_abs_path(&self.prefix_root) {
            return false;
        }
        if self.read_only_system_dirs.iter().any(|d| path_within(path, d)) {
            return false;
        }
        path_within(path, &self.prefix_root)
    }

    /// True if `path` is readable: inside `prefix_root` or one of `read_only_system_dirs`.
    pub fn can_read(&self, path: &str) -> bool {
        if !is_clean_abs_path(path) {
            return false;
        }
        path_within(path, &self.prefix_root)
            || self.read_only_system_dirs.iter().any(|d| path_within(path, d))
    }

    /// Validate whether a write to `path` is permitted, returning a specific sandbox error.
    pub fn check_write(&self, path: &str) -> Result<(), SandboxError> {
        if !is_clean_abs_path(path) {
            return Err(SandboxError::PathOutsideSandbox);
        }
        if self.read_only_system_dirs.iter().any(|d| path_within(path, d)) {
            return Err(SandboxError::ReadOnlySystemPath);
        }
        if !path_within(path, &self.prefix_root) {
            return Err(SandboxError::PathOutsideSandbox);
        }
        Ok(())
    }

    /// Enforce maintainer-script policy and script-warning acknowledgement.
    pub fn check_script_execution(
        &self,
        has_scripts: bool,
        user_acknowledged_warning: bool,
    ) -> Result<(), SandboxError> {
        if !has_scripts {
            return Ok(());
        }
        if !self.allow_maintainer_scripts {
            return Err(SandboxError::ScriptsDisabled);
        }
        if self.require_script_warning_ack && !user_acknowledged_warning {
            return Err(SandboxError::ScriptWarningUnacknowledged);
        }
        Ok(())
    }
}

/// Universal package formats supported by the Add/Remove Programs review flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageFormat {
    Hk,
    Deb,
    Msi,
    Exe,
}

impl PackageFormat {
    pub fn from_filename(name: &str) -> Option<Self> {
        if !safe_path(name) {
            return None;
        }
        let dot = name.rfind('.')?;
        let ext = &name[dot + 1..];
        if ext.eq_ignore_ascii_case("hk") {
            Some(Self::Hk)
        } else if ext.eq_ignore_ascii_case("deb") {
            Some(Self::Deb)
        } else if ext.eq_ignore_ascii_case("msi") {
            Some(Self::Msi)
        } else if ext.eq_ignore_ascii_case("exe") {
            Some(Self::Exe)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewError {
    HashMismatch,
    PayloadHashMismatch,
    UnsupportedArch,
    ScriptWarningRequired,
}

/// Hash-bound universal install review passed from the desktop UI to `hk`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallReview {
    pub package: String,
    pub version: String,
    pub format: PackageFormat,
    pub arch: Arch,
    pub payload_sha256: [u8; 32],
    pub review_hash: [u8; 32],
    pub has_scripts: bool,
    pub script_warning_acked: bool,
    pub sandbox: SandboxPolicy,
}

impl InstallReview {
    pub fn verify_approval(
        &self,
        expected_review_hash: &[u8; 32],
        actual_payload_sha256: &[u8; 32],
        host_arch: Arch,
        allow_foreign_i386: bool,
    ) -> Result<(), ReviewError> {
        if &self.review_hash != expected_review_hash {
            return Err(ReviewError::HashMismatch);
        }
        if &self.payload_sha256 != actual_payload_sha256 {
            return Err(ReviewError::PayloadHashMismatch);
        }
        if !self.arch.is_compatible(host_arch, allow_foreign_i386) {
            return Err(ReviewError::UnsupportedArch);
        }
        if self.has_scripts && self.sandbox.require_script_warning_ack && !self.script_warning_acked {
            return Err(ReviewError::ScriptWarningRequired);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RollbackState {
    Staged,
    Committed,
    RolledBack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RollbackError {
    InvalidStateTransition,
}

/// Atomic rollback record tracking staged files and prior package identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RollbackRecord {
    pub tx_id: u64,
    pub package: String,
    pub format: PackageFormat,
    pub previous_version: Option<String>,
    pub previous_sha256: Option<[u8; 32]>,
    pub staged_paths: Vec<String>,
    pub state: RollbackState,
}

impl RollbackRecord {
    pub fn begin(
        tx_id: u64,
        package: String,
        format: PackageFormat,
        previous_version: Option<String>,
        previous_sha256: Option<[u8; 32]>,
    ) -> Self {
        Self {
            tx_id,
            package,
            format,
            previous_version,
            previous_sha256,
            staged_paths: Vec::new(),
            state: RollbackState::Staged,
        }
    }

    /// Record a staged path after verifying it stays within `sandbox`.
    pub fn stage_path(&mut self, path: &str, sandbox: &SandboxPolicy) -> Result<(), SandboxError> {
        sandbox.check_write(path)?;
        self.staged_paths.push(String::from(path));
        Ok(())
    }

    pub fn commit(&mut self) -> Result<(), RollbackError> {
        if self.state != RollbackState::Staged {
            return Err(RollbackError::InvalidStateTransition);
        }
        self.state = RollbackState::Committed;
        Ok(())
    }

    /// Roll back staged or committed changes, returning paths to remove in reverse order.
    pub fn rollback(&mut self) -> Result<Vec<String>, RollbackError> {
        if self.state == RollbackState::RolledBack {
            return Err(RollbackError::InvalidStateTransition);
        }
        self.state = RollbackState::RolledBack;
        let mut rev = self.staged_paths.clone();
        rev.reverse();
        Ok(rev)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppKind {
    Application,
    Driver,
    GameLauncher,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppLifecycle {
    Install,
    Launch,
    CheckUpdate,
    ApplyUpdate,
    Rollback,
    Uninstall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleError {
    InvalidPackageId,
    AlreadyInstalled,
    NotInstalled,
    HashMismatch,
    UpdateNotNewer,
    NoRollbackAvailable,
    Rollback(RollbackError),
    Sandbox(SandboxError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateCandidate {
    pub version: String,
    pub expected_sha256: [u8; 32],
    pub entrypoint: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledApp {
    pub id: String,
    pub version: String,
    pub format: PackageFormat,
    pub kind: AppKind,
    pub sha256: [u8; 32],
    pub entrypoint: String,
    pub previous: Option<(String, [u8; 32], String)>,
    pub launches: u64,
}

/// Shortcut automatically created in the Start Menu and on the Desktop when an app is installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutEntry {
    pub app_id: String,
    pub display_name: String,
    pub exec_path: String,
    pub start_menu_path: String,
    pub desktop_path: String,
}

/// Universal install-run-update-rollback lifecycle manager for apps, drivers and game launchers.
#[derive(Debug, Default)]
pub struct AppLifecycleManager {
    apps: BTreeMap<String, InstalledApp>,
    shortcuts: BTreeMap<String, ShortcutEntry>,
    history: Vec<(String, AppLifecycle)>,
    next_tx_id: u64,
}

impl AppLifecycleManager {
    pub fn new() -> Self {
        Self { apps: BTreeMap::new(), shortcuts: BTreeMap::new(), history: Vec::new(), next_tx_id: 1 }
    }

    pub fn get(&self, id: &str) -> Option<&InstalledApp> { self.apps.get(id) }
    pub fn shortcuts_for(&self, id: &str) -> Option<&ShortcutEntry> { self.shortcuts.get(id) }
    pub fn all_shortcuts(&self) -> Vec<&ShortcutEntry> { self.shortcuts.values().collect() }
    pub fn history(&self) -> &[(String, AppLifecycle)] { &self.history }

    #[allow(clippy::too_many_arguments)]
    pub fn install(
        &mut self,
        id: &str,
        version: &str,
        format: PackageFormat,
        kind: AppKind,
        expected_sha256: &[u8; 32],
        actual_sha256: &[u8; 32],
        entrypoint: &str,
    ) -> Result<RollbackRecord, LifecycleError> {
        let sb = SandboxPolicy::default_for_app(id).map_err(|_| LifecycleError::InvalidPackageId)?;
        if self.apps.contains_key(id) {
            return Err(LifecycleError::AlreadyInstalled);
        }
        if expected_sha256 != actual_sha256 {
            return Err(LifecycleError::HashMismatch);
        }
        let tx = self.next_tx_id;
        self.next_tx_id = tx.saturating_add(1);
        let mut rb = RollbackRecord::begin(tx, String::from(id), format, None, None);
        if kind != AppKind::Driver {
            rb.stage_path(entrypoint, &sb).map_err(LifecycleError::Sandbox)?;
        }
        rb.commit().map_err(LifecycleError::Rollback)?;
        self.apps.insert(String::from(id), InstalledApp {
            id: String::from(id),
            version: String::from(version),
            format,
            kind,
            sha256: *actual_sha256,
            entrypoint: String::from(entrypoint),
            previous: None,
            launches: 0,
        });
        if kind != AppKind::Driver {
            let mut sm = String::from("/home/user/.hkos/start-menu/");
            sm.push_str(id);
            sm.push_str(".lnk");
            let mut dt = String::from("/home/user/Desktop/");
            dt.push_str(id);
            dt.push_str(".lnk");
            self.shortcuts.insert(String::from(id), ShortcutEntry {
                app_id: String::from(id),
                display_name: String::from(id),
                exec_path: String::from(entrypoint),
                start_menu_path: sm,
                desktop_path: dt,
            });
        }
        self.history.push((String::from(id), AppLifecycle::Install));
        Ok(rb)
    }

    pub fn launch(&mut self, id: &str) -> Result<String, LifecycleError> {
        let app = self.apps.get_mut(id).ok_or(LifecycleError::NotInstalled)?;
        app.launches = app.launches.saturating_add(1);
        let ep = app.entrypoint.clone();
        self.history.push((String::from(id), AppLifecycle::Launch));
        Ok(ep)
    }

    pub fn check_update(&mut self, id: &str, cand: &UpdateCandidate) -> Result<bool, LifecycleError> {
        let app = self.apps.get(id).ok_or(LifecycleError::NotInstalled)?;
        let newer = debpkg::compare(&cand.version, &app.version) == Some(core::cmp::Ordering::Greater);
        self.history.push((String::from(id), AppLifecycle::CheckUpdate));
        Ok(newer)
    }

    pub fn apply_update(
        &mut self,
        id: &str,
        cand: &UpdateCandidate,
        actual_sha256: &[u8; 32],
    ) -> Result<RollbackRecord, LifecycleError> {
        let app = self.apps.get_mut(id).ok_or(LifecycleError::NotInstalled)?;
        if actual_sha256 != &cand.expected_sha256 {
            return Err(LifecycleError::HashMismatch);
        }
        if debpkg::compare(&cand.version, &app.version) != Some(core::cmp::Ordering::Greater) {
            return Err(LifecycleError::UpdateNotNewer);
        }
        let tx = self.next_tx_id;
        self.next_tx_id = tx.saturating_add(1);
        let mut rb = RollbackRecord::begin(
            tx,
            app.id.clone(),
            app.format,
            Some(app.version.clone()),
            Some(app.sha256),
        );
        if app.kind != AppKind::Driver {
            let sb = SandboxPolicy::default_for_app(id).map_err(|_| LifecycleError::InvalidPackageId)?;
            rb.stage_path(&cand.entrypoint, &sb).map_err(LifecycleError::Sandbox)?;
        }
        rb.commit().map_err(LifecycleError::Rollback)?;
        app.previous = Some((app.version.clone(), app.sha256, app.entrypoint.clone()));
        app.version = cand.version.clone();
        app.sha256 = *actual_sha256;
        app.entrypoint = cand.entrypoint.clone();
        self.history.push((String::from(id), AppLifecycle::ApplyUpdate));
        Ok(rb)
    }

    pub fn rollback(&mut self, id: &str) -> Result<String, LifecycleError> {
        let app = self.apps.get_mut(id).ok_or(LifecycleError::NotInstalled)?;
        let (prev_ver, prev_hash, prev_ep) = app.previous.take().ok_or(LifecycleError::NoRollbackAvailable)?;
        app.version = prev_ver.clone();
        app.sha256 = prev_hash;
        app.entrypoint = prev_ep;
        self.history.push((String::from(id), AppLifecycle::Rollback));
        Ok(prev_ver)
    }

    pub fn uninstall(&mut self, id: &str) -> Result<InstalledApp, LifecycleError> {
        let removed = self.apps.remove(id).ok_or(LifecycleError::NotInstalled)?;
        self.shortcuts.remove(id);
        self.history.push((String::from(id), AppLifecycle::Uninstall));
        Ok(removed)
    }
}

/// Normalize and validate Windows (`C:\...`) or Linux (`/usr/...`, `/opt/...`) paths requested by
/// an application so missing directories can be provisioned safely inside its prefix or VFS root.
pub fn provision_app_paths(
    app_id: &str,
    user: &str,
    required_paths: &[&str],
) -> Result<Vec<String>, SandboxError> {
    let _ = SandboxPolicy::default_for_app(app_id)?;
    if user.is_empty() || user.contains('/') || user.contains("..") || user.contains('\0') {
        return Err(SandboxError::InvalidAppId);
    }
    let mut dirs: BTreeSet<String> = BTreeSet::new();
    for &raw in required_paths {
        let t = raw.trim();
        if t.is_empty() || t.contains('\0') {
            return Err(SandboxError::PathOutsideSandbox);
        }
        let norm = t.replace('\\', "/");
        if norm.split('/').any(|seg| seg == "..") {
            return Err(SandboxError::PathOutsideSandbox);
        }
        let bytes = norm.as_bytes();
        let translated = if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            let drv = (bytes[0] as char).to_ascii_lowercase();
            let rest = norm[2..].trim_start_matches('/');
            let mut out = String::from("/home/");
            out.push_str(user);
            out.push_str("/.hkos/prefixes/");
            out.push_str(app_id);
            out.push_str("/drive_");
            out.push(drv);
            if !rest.is_empty() {
                out.push('/');
                out.push_str(rest);
            }
            out
        } else if norm.starts_with("/usr/")
            || norm.starts_with("/opt/")
            || norm.starts_with("/var/lib/")
            || norm.starts_with("/home/")
            || norm.starts_with("/etc/")
        {
            norm
        } else {
            return Err(SandboxError::PathOutsideSandbox);
        };
        dirs.insert(translated);
    }
    Ok(dirs.into_iter().collect())
}

/// Queue and install a curated initial bundle of `(id, version, sha256_hex, format)` items
/// into `AppLifecycleManager`, rejecting duplicate IDs and invalid/zero SHA-256 hashes before mutating.
pub fn plan_initial_bundle_install(
    mgr: &mut AppLifecycleManager,
    items: &[(&str, &str, &str, PackageFormat)],
) -> Result<Vec<RollbackRecord>, LifecycleError> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut validated: Vec<(&str, &str, [u8; 32], PackageFormat)> = Vec::with_capacity(items.len());
    for &(id, version, sha256_hex, format) in items {
        SandboxPolicy::default_for_app(id).map_err(|_| LifecycleError::InvalidPackageId)?;
        if version.is_empty() {
            return Err(LifecycleError::InvalidPackageId);
        }
        if !seen.insert(id) || mgr.get(id).is_some() {
            return Err(LifecycleError::AlreadyInstalled);
        }
        let hash = hex32(sha256_hex).ok_or(LifecycleError::HashMismatch)?;
        if hash == [0u8; 32] {
            return Err(LifecycleError::HashMismatch);
        }
        validated.push((id, version, hash, format));
    }

    let mut records = Vec::with_capacity(validated.len());
    for (id, version, hash, format) in validated {
        let ep = alloc::format!("/var/lib/hk/sandboxes/{}/bin/{}", id, id);
        let rb = mgr.install(id, version, format, AppKind::Application, &hash, &hash, &ep)?;
        records.push(rb);
    }
    Ok(records)
}

/// Maintainer script lifecycle hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptHook {
    PreInst,
    PostInst,
    PreRm,
    PostRm,
}

/// Bounded declarative operation allowed inside a sandboxed package script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptOp {
    CreateDir(String),
    WriteConfig { path: String, content: String },
    RegisterService { name: String, exec_path: String },
    CreateShortcut { name: String, target: String },
    RemovePath(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptRunError {
    Sandbox(SandboxError),
    StepLimitExceeded,
    InvalidIdentifier,
}

/// Outcome of a sandboxed package script execution (or its rollback).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptRunReport {
    pub hook: ScriptHook,
    pub applied: Vec<ScriptOp>,
    pub rolled_back: Vec<ScriptOp>,
}

/// Sandboxed, bounded-step package script runner with reverse-order rollback on failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackageScriptRunner {
    pub max_steps: usize,
}

impl Default for PackageScriptRunner {
    fn default() -> Self {
        Self { max_steps: Self::DEFAULT_MAX_STEPS }
    }
}

impl PackageScriptRunner {
    pub const DEFAULT_MAX_STEPS: usize = 64;

    pub const fn new(max_steps: usize) -> Self {
        Self { max_steps }
    }

    fn validate_op(op: &ScriptOp, sandbox: &SandboxPolicy) -> Result<(), ScriptRunError> {
        match op {
            ScriptOp::CreateDir(p) | ScriptOp::RemovePath(p) => {
                sandbox.check_write(p).map_err(ScriptRunError::Sandbox)
            }
            ScriptOp::WriteConfig { path, .. } => {
                sandbox.check_write(path).map_err(ScriptRunError::Sandbox)
            }
            ScriptOp::RegisterService { name, exec_path } => {
                if !safe_path(name) || name.contains('/') {
                    return Err(ScriptRunError::InvalidIdentifier);
                }
                sandbox.check_write(exec_path).map_err(ScriptRunError::Sandbox)
            }
            ScriptOp::CreateShortcut { name, target } => {
                if !safe_path(name) || name.contains('/') {
                    return Err(ScriptRunError::InvalidIdentifier);
                }
                sandbox.check_write(target).map_err(ScriptRunError::Sandbox)
            }
        }
    }

    /// Execute `ops` for `hook` under `sandbox`. Enforces script policy, warning ack,
    /// step bound, sandbox containment, and reverse-order rollback if any step fails.
    pub fn execute(
        &self,
        hook: ScriptHook,
        ops: &[ScriptOp],
        sandbox: &SandboxPolicy,
        user_acknowledged: bool,
    ) -> Result<ScriptRunReport, (ScriptRunError, ScriptRunReport)> {
        if let Err(e) = sandbox.check_script_execution(!ops.is_empty(), user_acknowledged) {
            return Err((
                ScriptRunError::Sandbox(e),
                ScriptRunReport { hook, applied: Vec::new(), rolled_back: Vec::new() },
            ));
        }
        if ops.len() > self.max_steps {
            return Err((
                ScriptRunError::StepLimitExceeded,
                ScriptRunReport { hook, applied: Vec::new(), rolled_back: Vec::new() },
            ));
        }

        let mut applied = Vec::new();
        let mut steps: usize = 0;
        for op in ops {
            let next = match steps.checked_add(1) {
                Some(n) if n <= self.max_steps => n,
                _ => {
                    let mut rolled_back = applied;
                    rolled_back.reverse();
                    return Err((
                        ScriptRunError::StepLimitExceeded,
                        ScriptRunReport { hook, applied: Vec::new(), rolled_back },
                    ));
                }
            };
            if let Err(e) = Self::validate_op(op, sandbox) {
                let mut rolled_back = applied;
                rolled_back.reverse();
                return Err((
                    e,
                    ScriptRunReport { hook, applied: Vec::new(), rolled_back },
                ));
            }
            steps = next;
            applied.push(op.clone());
        }

        Ok(ScriptRunReport { hook, applied, rolled_back: Vec::new() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    const PKGS: &str = "Package: curl\nVersion: 7.88.1-10\nDepends: libc6 (>= 2.34), libcurl4 (= 7.88.1-10)\n\n\
Package: libcurl4\nVersion: 7.88.1-10\nDepends: libc6 (>= 2.34), zlib1g\n\n\
Package: libc6\nVersion: 2.36-9\n\nPackage: libc6\nVersion: 2.31-13\n\n\
Package: zlib-ng-compat\nVersion: 2.1-1\nProvides: zlib1g\n\n\
Package: mailer\nVersion: 1.0\nDepends: default-mta | mail-transport-agent\n\n\
Package: postfix\nVersion: 3.7\nProvides: mail-transport-agent\nConflicts: exim4\n\n\
Package: old\nVersion: 1\nDepends: libc6 (>= 9.0)\n";
    #[test] fn trimmed_index_keeps_what_resolving_needs() {
        let raw = "Package: a\nVersion: 1\nMaintainer: x\nDepends: b\nDescription: short\n long text\n more\nSHA256: ff\n\nPackage: b\nVersion: 2\nTag: t\n";
        let t = trim_index(raw);
        assert_eq!(t, "Package: a\nVersion: 1\nDepends: b\nDescription: short\nSHA256: ff\n\nPackage: b\nVersion: 2\n");
        let st = debpkg::parse_stanzas(&t).unwrap(); assert_eq!(st.len(), 2); assert_eq!(st[0].get("Depends"), Some("b"));
    }
    fn idx() -> Index { Index::new(debpkg::parse_stanzas(PKGS).unwrap()) }
    fn names(v: &[(String, String)]) -> Vec<&str> { v.iter().map(|(n, _)| n.as_str()).collect() }
    #[test]
    fn cycles_check_reserved_versions_and_retry_alternatives() {
        for (requirement, expected) in [
            ("alpha (>= 1)", Some(vec!["beta", "alpha"])),
            ("alpha (>= 2)", None),
            ("alpha (>= 2) | gamma", Some(vec!["gamma", "beta", "alpha"])),
        ] {
            let text = alloc::format!("Package: alpha\nVersion: 1\nDepends: beta\n\nPackage: beta\nVersion: 1\nDepends: {}\n\nPackage: gamma\nVersion: 1\n", requirement);
            let index = Index::new(debpkg::parse_stanzas(&text).unwrap());
            let result = resolve(&index, &["alpha"], &BTreeMap::new());
            match expected {
                Some(order) => assert_eq!(names(&result.unwrap()), order),
                None => assert!(matches!(result, Err(ResolveError::Unsatisfiable(_)))),
            }
        }
    }
    #[test] fn dependencies_install_first_and_newest_version_wins() {
        let r = resolve(&idx(), &["curl"], &BTreeMap::new()).unwrap();
        assert_eq!(names(&r), vec!["libc6", "zlib-ng-compat", "libcurl4", "curl"]);
        assert_eq!(r[0].1, "2.36-9");
    }
    #[test] fn already_installed_dependency_is_not_reinstalled() {
        let mut i = BTreeMap::new(); i.insert(String::from("libc6"), String::from("2.37-1"));
        assert_eq!(names(&resolve(&idx(), &["curl"], &i).unwrap()), vec!["zlib-ng-compat", "libcurl4", "curl"]);
    }
    #[test] fn too_old_installed_dependency_gets_upgraded() {
        let mut i = BTreeMap::new(); i.insert(String::from("libc6"), String::from("2.31-13"));
        assert_eq!(resolve(&idx(), &["curl"], &i).unwrap()[0], (String::from("libc6"), String::from("2.36-9")));
    }
    #[test] fn alternatives_fall_back_to_provider() {
        assert_eq!(names(&resolve(&idx(), &["mailer"], &BTreeMap::new()).unwrap()), vec!["postfix", "mailer"]);
    }
    #[test] fn unsatisfiable_missing_and_conflicting_are_refused() {
        assert!(matches!(resolve(&idx(), &["old"], &BTreeMap::new()), Err(ResolveError::Unsatisfiable(_))));
        assert_eq!(resolve(&idx(), &["nope"], &BTreeMap::new()), Err(ResolveError::NotFound(String::from("nope"))));
        let mut i = BTreeMap::new(); i.insert(String::from("exim4"), String::from("4.96"));
        assert!(matches!(resolve(&idx(), &["mailer"], &i), Err(ResolveError::Conflict(_, _))));
    }
    #[test] fn release_index_parses_and_rejects_bad_paths() {
        let h = "ab".repeat(32);
        let r = alloc::format!("Origin: Debian\nSHA256:\n {} 1234 main/binary-amd64/Packages.xz\n", h);
        let e = release_sha256(&r).unwrap();
        assert_eq!(e[0].size, 1234);
        assert!(check_download(&e[0], 1234, &[0xab; 32]));
        assert!(!check_download(&e[0], 1234, &[0xac; 32]));
        assert!(!check_download(&e[0], 1235, &[0xab; 32]));
        assert_eq!(release_sha256(&alloc::format!("SHA256:\n {} 1 ../etc/passwd\n", h)), None);
        assert_eq!(release_sha256("SHA256:\n zz 1 a\n"), None);
    }
    fn ar(members: &[(&str, &[u8])]) -> Vec<u8> {
        let mut v = b"!<arch>\n".to_vec();
        for (n, d) in members {
            v.extend_from_slice(alloc::format!("{:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n", n, 0, 0, 0, 100644, d.len()).as_bytes());
            v.extend_from_slice(d); if d.len() % 2 == 1 { v.push(b'\n'); }
        }
        v
    }
    #[test] fn deb_layout_accepted_and_bad_ones_refused() {
        let ok = ar(&[("debian-binary", b"2.0\n"), ("control.tar.xz", b"abc"), ("data.tar.zst", b"de")]);
        let m = deb_members(&ok).unwrap();
        assert_eq!(m[2].name, "data.tar.zst");
        assert_eq!(&ok[m[1].offset..m[1].offset + 3], b"abc");
        assert_eq!(deb_members(&ar(&[("control.tar.xz", b"a"), ("debian-binary", b"2.0\n"), ("data.tar", b"")])), None);
        assert_eq!(deb_members(&ar(&[("debian-binary", b"3.0\n"), ("control.tar.xz", b"a"), ("data.tar", b"")])), None);
        let mut trunc = ok.clone(); trunc.truncate(ok.len() - 4);
        assert_eq!(deb_members(&trunc), None);
    }
    #[test] fn release_metadata_enforces_expiry_rollback_suite_and_arch() {
        assert_eq!(parse_rfc2822_utc("Thu, 01 Jan 1970 00:00:00 UTC"), Some(0));
        assert_eq!(parse_rfc2822_utc("Sun, 06 Dec 2026 12:00:00 UTC"), Some(1_796_558_400));
        assert_eq!(parse_rfc2822_utc("bad date"), None);
        let rel = "Origin: Debian\nSuite: stable\nCodename: bookworm\nDate: Sun, 06 Dec 2026 12:00:00 UTC\nValid-Until: Sun, 13 Dec 2026 12:00:00 UTC\nArchitectures: amd64 arm64\n";
        let m = parse_release_meta(rel).unwrap();
        let d = m.date.unwrap();
        let vu = m.valid_until.unwrap();
        assert_eq!(check_release_meta(&m, d + 60, Some(d), Some("bookworm"), Some("amd64")), Ok(()));
        assert_eq!(check_release_meta(&m, vu + 1, Some(d), Some("bookworm"), Some("amd64")), Err(ReleasePolicyError::Expired));
        assert_eq!(check_release_meta(&m, d + 60, Some(d + 1), Some("bookworm"), Some("amd64")), Err(ReleasePolicyError::Rollback));
        assert_eq!(check_release_meta(&m, d + 60, Some(d), Some("sid"), Some("amd64")), Err(ReleasePolicyError::WrongSuite));
        assert_eq!(check_release_meta(&m, d + 60, Some(d), Some("bookworm"), Some("riscv64")), Err(ReleasePolicyError::UnsupportedArch));
    }

    #[test]
    fn multi_arch_matching_and_resolution_helpers() {
        assert_eq!(Arch::parse("amd64"), Some(Arch::Amd64));
        assert_eq!(Arch::parse("i386"), Some(Arch::I386));
        assert_eq!(Arch::parse("all"), Some(Arch::All));
        assert_eq!(Arch::parse("arm64"), None);

        assert!(Arch::All.is_compatible(Arch::Amd64, false));
        assert!(Arch::Amd64.is_compatible(Arch::Amd64, false));
        assert!(!Arch::I386.is_compatible(Arch::Amd64, false));
        assert!(Arch::I386.is_compatible(Arch::Amd64, true));
        assert!(!Arch::Amd64.is_compatible(Arch::I386, true));

        assert_eq!(MultiArch::parse(None), Some(MultiArch::No));
        assert_eq!(MultiArch::parse(Some("same")), Some(MultiArch::Same));
        assert_eq!(MultiArch::parse(Some("foreign")), Some(MultiArch::Foreign));
        assert_eq!(MultiArch::parse(Some("allowed")), Some(MultiArch::Allowed));
        assert_eq!(MultiArch::parse(Some("bogus")), None);

        assert!(MultiArch::Foreign.satisfies_dep(Arch::Amd64, Arch::I386, false));
        assert!(!MultiArch::Same.satisfies_dep(Arch::Amd64, Arch::I386, false));
        assert!(MultiArch::Same.satisfies_dep(Arch::I386, Arch::I386, false));
        assert!(!MultiArch::No.satisfies_dep(Arch::Amd64, Arch::I386, true));
        assert!(MultiArch::Allowed.satisfies_dep(Arch::Amd64, Arch::I386, true));
        assert!(!MultiArch::Allowed.satisfies_dep(Arch::Amd64, Arch::I386, false));

        assert!(MultiArch::Same.coinstallable(Arch::Amd64, Arch::I386));
        assert!(!MultiArch::Same.coinstallable(Arch::Amd64, Arch::Amd64));
        assert!(!MultiArch::Same.coinstallable(Arch::Amd64, Arch::All));
        assert!(!MultiArch::Foreign.coinstallable(Arch::Amd64, Arch::I386));
    }

    #[test]
    fn sandbox_path_containment_and_script_policy() {
        assert_eq!(SandboxPolicy::default_for_app("../escape"), Err(SandboxError::InvalidAppId));
        assert_eq!(SandboxPolicy::default_for_app("a/b"), Err(SandboxError::InvalidAppId));

        let mut sb = SandboxPolicy::default_for_app("firefox").unwrap();
        assert!(sb.can_write("/var/lib/hk/sandboxes/firefox/bin/ff"));
        assert!(!sb.can_write("/var/lib/hk/sandboxes/firefox/../other/x"));
        assert!(!sb.can_write("/var/lib/hk/sandboxes/firefox2/bin/ff"));
        assert!(!sb.can_write("/usr/bin/ff"));
        assert_eq!(sb.check_write("/usr/bin/ff"), Err(SandboxError::ReadOnlySystemPath));
        assert_eq!(sb.check_write("/tmp/ff"), Err(SandboxError::PathOutsideSandbox));
        assert!(sb.can_read("/usr/lib/libc.so.6"));
        assert!(sb.can_read("/var/lib/hk/sandboxes/firefox/config"));
        assert!(!sb.can_read("/home/user/.ssh/id_rsa"));

        assert_eq!(sb.check_script_execution(false, false), Ok(()));
        assert_eq!(sb.check_script_execution(true, true), Err(SandboxError::ScriptsDisabled));
        sb.allow_maintainer_scripts = true;
        assert_eq!(sb.check_script_execution(true, false), Err(SandboxError::ScriptWarningUnacknowledged));
        assert_eq!(sb.check_script_execution(true, true), Ok(()));
    }

    #[test]
    fn universal_review_and_atomic_rollback_verification() {
        assert_eq!(PackageFormat::from_filename("app.hk"), Some(PackageFormat::Hk));
        assert_eq!(PackageFormat::from_filename("pkg.deb"), Some(PackageFormat::Deb));
        assert_eq!(PackageFormat::from_filename("setup.MSI"), Some(PackageFormat::Msi));
        assert_eq!(PackageFormat::from_filename("installer.exe"), Some(PackageFormat::Exe));
        assert_eq!(PackageFormat::from_filename("../bad.deb"), None);
        assert_eq!(PackageFormat::from_filename("archive.tar.gz"), None);

        let sb = SandboxPolicy::default_for_app("demo").unwrap();
        let review_hash = [0x11; 32];
        let payload_hash = [0x22; 32];
        let mut rev = InstallReview {
            package: String::from("demo"),
            version: String::from("1.2.0"),
            format: PackageFormat::Deb,
            arch: Arch::I386,
            payload_sha256: payload_hash,
            review_hash,
            has_scripts: true,
            script_warning_acked: false,
            sandbox: sb.clone(),
        };

        assert_eq!(
            rev.verify_approval(&[0x99; 32], &payload_hash, Arch::Amd64, true),
            Err(ReviewError::HashMismatch)
        );
        assert_eq!(
            rev.verify_approval(&review_hash, &[0x99; 32], Arch::Amd64, true),
            Err(ReviewError::PayloadHashMismatch)
        );
        assert_eq!(
            rev.verify_approval(&review_hash, &payload_hash, Arch::Amd64, false),
            Err(ReviewError::UnsupportedArch)
        );
        assert_eq!(
            rev.verify_approval(&review_hash, &payload_hash, Arch::Amd64, true),
            Err(ReviewError::ScriptWarningRequired)
        );
        rev.script_warning_acked = true;
        assert_eq!(rev.verify_approval(&review_hash, &payload_hash, Arch::Amd64, true), Ok(()));

        let mut rb = RollbackRecord::begin(
            42,
            String::from("demo"),
            PackageFormat::Msi,
            Some(String::from("1.1.0")),
            Some([0x33; 32]),
        );
        assert_eq!(rb.stage_path("/usr/bin/demo", &sb), Err(SandboxError::ReadOnlySystemPath));
        assert_eq!(rb.stage_path("/var/lib/hk/sandboxes/demo/a", &sb), Ok(()));
        assert_eq!(rb.stage_path("/var/lib/hk/sandboxes/demo/b", &sb), Ok(()));
        let cleaned = rb.rollback().unwrap();
        assert_eq!(cleaned, vec!["/var/lib/hk/sandboxes/demo/b", "/var/lib/hk/sandboxes/demo/a"]);
        assert_eq!(rb.state, RollbackState::RolledBack);
        assert_eq!(rb.commit(), Err(RollbackError::InvalidStateTransition));
        assert_eq!(rb.rollback(), Err(RollbackError::InvalidStateTransition));

        let mut rb2 = RollbackRecord::begin(43, String::from("demo"), PackageFormat::Hk, None, None);
        assert_eq!(rb2.commit(), Ok(()));
        assert_eq!(rb2.state, RollbackState::Committed);
    }

    #[test]
    fn universal_app_driver_game_lifecycle_update_and_rollback() {
        let mut mgr = AppLifecycleManager::new();
        let h1 = [0x11; 32];
        let h2 = [0x22; 32];

        // Hash mismatch refused on install
        assert_eq!(
            mgr.install("steam", "1.0", PackageFormat::Deb, AppKind::GameLauncher, &h1, &h2, "/var/lib/hk/sandboxes/steam/bin/steam"),
            Err(LifecycleError::HashMismatch)
        );
        // Install game launcher (.deb), driver (.hk), and Windows app (.msi / .exe)
        mgr.install("steam", "1.0", PackageFormat::Deb, AppKind::GameLauncher, &h1, &h1, "/var/lib/hk/sandboxes/steam/bin/steam").unwrap();
        mgr.install("nvdrv", "550.1", PackageFormat::Hk, AppKind::Driver, &h1, &h1, "/lib/drivers/nvdrv.sys").unwrap();
        mgr.install("office", "2.0", PackageFormat::Msi, AppKind::Application, &h1, &h1, "/var/lib/hk/sandboxes/office/app.exe").unwrap();
        mgr.install("tool", "1.0", PackageFormat::Exe, AppKind::Application, &h1, &h1, "/var/lib/hk/sandboxes/tool/tool.exe").unwrap();

        assert_eq!(mgr.launch("steam").unwrap(), "/var/lib/hk/sandboxes/steam/bin/steam");
        assert_eq!(mgr.get("steam").unwrap().launches, 1);

        let upd = UpdateCandidate {
            version: String::from("1.1"),
            expected_sha256: h2,
            entrypoint: String::from("/var/lib/hk/sandboxes/steam/bin/steam-1.1"),
        };
        assert_eq!(mgr.check_update("steam", &upd), Ok(true));
        assert_eq!(mgr.apply_update("steam", &upd, &h1), Err(LifecycleError::HashMismatch));
        let rb = mgr.apply_update("steam", &upd, &h2).unwrap();
        assert_eq!(rb.state, RollbackState::Committed);
        assert_eq!(mgr.get("steam").unwrap().version, "1.1");

        // Atomic rollback restores prior version and hash
        assert_eq!(mgr.rollback("steam"), Ok(String::from("1.0")));
        assert_eq!(mgr.get("steam").unwrap().sha256, h1);
        assert_eq!(mgr.rollback("steam"), Err(LifecycleError::NoRollbackAvailable));

        // Uninstall removes app
        let removed = mgr.uninstall("office").unwrap();
        assert_eq!(removed.format, PackageFormat::Msi);
        assert_eq!(mgr.launch("office"), Err(LifecycleError::NotInstalled));
    }

    #[test]
    fn initial_foss_bundle_install_queues_valid_and_rejects_dups_or_bad_hashes() {
        let mut mgr = AppLifecycleManager::new();
        let h_vlc = "11".repeat(32);
        let h_ff = "22".repeat(32);
        let h_zero = "00".repeat(32);

        // Invalid hex hash rejected without mutating manager
        assert_eq!(
            plan_initial_bundle_install(
                &mut mgr,
                &[
                    ("vlc", "3.0.21", &h_vlc, PackageFormat::Deb),
                    ("firefox", "128.0", "not-a-valid-sha256", PackageFormat::Deb),
                ],
            ),
            Err(LifecycleError::HashMismatch)
        );
        assert!(mgr.get("vlc").is_none());

        // All-zero hash rejected
        assert_eq!(
            plan_initial_bundle_install(
                &mut mgr,
                &[("vlc", "3.0.21", &h_zero, PackageFormat::Deb)],
            ),
            Err(LifecycleError::HashMismatch)
        );

        // Duplicate id within the bundle rejected without partial install
        assert_eq!(
            plan_initial_bundle_install(
                &mut mgr,
                &[
                    ("vlc", "3.0.21", &h_vlc, PackageFormat::Deb),
                    ("vlc", "3.0.21", &h_ff, PackageFormat::Deb),
                ],
            ),
            Err(LifecycleError::AlreadyInstalled)
        );
        assert!(mgr.get("vlc").is_none());

        // Valid bundle installs cleanly with committed rollback records
        let recs = plan_initial_bundle_install(
            &mut mgr,
            &[
                ("vlc", "3.0.21", &h_vlc, PackageFormat::Deb),
                ("firefox", "128.0", &h_ff, PackageFormat::Deb),
            ],
        )
        .unwrap();
        assert_eq!(recs.len(), 2);
        assert_eq!(recs[0].state, RollbackState::Committed);
        assert_eq!(mgr.get("vlc").unwrap().version, "3.0.21");
        assert_eq!(mgr.get("firefox").unwrap().sha256, [0x22; 32]);

        // Re-installing an already-installed bundle item is rejected
        assert_eq!(
            plan_initial_bundle_install(
                &mut mgr,
                &[("vlc", "3.0.21", &h_vlc, PackageFormat::Deb)],
            ),
            Err(LifecycleError::AlreadyInstalled)
        );
    }

    #[test]
    fn package_script_runner_enforces_sandbox_bounds_and_rollback() {
        let mut sb = SandboxPolicy::default_for_app("demo").unwrap();
        let runner = PackageScriptRunner::new(4);
        let ops = vec![
            ScriptOp::CreateDir(String::from("/var/lib/hk/sandboxes/demo/etc")),
            ScriptOp::WriteConfig {
                path: String::from("/var/lib/hk/sandboxes/demo/etc/app.conf"),
                content: String::from("mode=safe\n"),
            },
            ScriptOp::RegisterService {
                name: String::from("demo-svc"),
                exec_path: String::from("/var/lib/hk/sandboxes/demo/bin/demo"),
            },
            ScriptOp::CreateShortcut {
                name: String::from("Demo"),
                target: String::from("/var/lib/hk/sandboxes/demo/bin/demo"),
            },
        ];

        // Blocked when maintainer scripts disabled or warning unacknowledged
        assert_eq!(
            runner.execute(ScriptHook::PostInst, &ops, &sb, true).unwrap_err().0,
            ScriptRunError::Sandbox(SandboxError::ScriptsDisabled)
        );
        sb.allow_maintainer_scripts = true;
        assert_eq!(
            runner.execute(ScriptHook::PostInst, &ops, &sb, false).unwrap_err().0,
            ScriptRunError::Sandbox(SandboxError::ScriptWarningUnacknowledged)
        );

        // Succeeds when enabled and acknowledged
        let ok = runner.execute(ScriptHook::PostInst, &ops, &sb, true).unwrap();
        assert_eq!(ok.hook, ScriptHook::PostInst);
        assert_eq!(ok.applied.len(), 4);
        assert!(ok.rolled_back.is_empty());

        // Bounded step count enforced
        let small = PackageScriptRunner::new(2);
        assert_eq!(
            small.execute(ScriptHook::PreInst, &ops, &sb, true).unwrap_err().0,
            ScriptRunError::StepLimitExceeded
        );

        // Escape attempt on step 3 rolls back steps 1 and 2 in reverse order
        let bad_ops = vec![
            ScriptOp::CreateDir(String::from("/var/lib/hk/sandboxes/demo/tmp")),
            ScriptOp::RemovePath(String::from("/var/lib/hk/sandboxes/demo/old")),
            ScriptOp::WriteConfig {
                path: String::from("/etc/passwd"),
                content: String::from("bad"),
            },
        ];
        let (err, report) = runner.execute(ScriptHook::PreRm, &bad_ops, &sb, true).unwrap_err();
        assert_eq!(err, ScriptRunError::Sandbox(SandboxError::ReadOnlySystemPath));
        assert!(report.applied.is_empty());
        assert_eq!(report.rolled_back, vec![bad_ops[1].clone(), bad_ops[0].clone()]);
    }

    #[test]
    fn shortcuts_and_win_linux_path_provisioning_work() {
        let mut mgr = AppLifecycleManager::new();
        let h = [0x44; 32];
        mgr.install("vlc", "3.0.21", PackageFormat::Deb, AppKind::Application, &h, &h, "/var/lib/hk/sandboxes/vlc/bin/vlc").unwrap();
        let sc = mgr.shortcuts_for("vlc").unwrap();
        assert_eq!(sc.start_menu_path, "/home/user/.hkos/start-menu/vlc.lnk");
        assert_eq!(sc.desktop_path, "/home/user/Desktop/vlc.lnk");
        assert_eq!(mgr.all_shortcuts().len(), 1);
        mgr.uninstall("vlc").unwrap();
        assert!(mgr.shortcuts_for("vlc").is_none());

        let dirs = provision_app_paths(
            "openoffice",
            "user",
            &[r"C:\Program Files\OpenOffice\program", "/usr/share/openoffice/data"],
        ).unwrap();
        assert_eq!(dirs, vec![
            String::from("/home/user/.hkos/prefixes/openoffice/drive_c/Program Files/OpenOffice/program"),
            String::from("/usr/share/openoffice/data"),
        ]);
        assert_eq!(
            provision_app_paths("openoffice", "user", &[r"C:\..\Windows\System32"]),
            Err(SandboxError::PathOutsideSandbox)
        );
    }

    #[test]
    fn hk_20_01_transactional_stage_atomic_commit_and_complete_rollback() {
        let mut tx = TransactionalPkgStage::new();
        let p1 = b"pkg-core-v1";
        let p2 = b"pkg-ui-v1";
        let h1 = crate::crypto::sha256(p1);
        let h2 = crate::crypto::sha256(p2);

        // Baseline install succeeds atomically.
        let ok_batch = vec![
            StagedPackageItem { name: String::from("core"), version: String::from("1.0"), expected_sha256: h1, signature_valid: true, payload: Some(p1.to_vec()) },
            StagedPackageItem { name: String::from("ui"), version: String::from("1.0"), expected_sha256: h2, signature_valid: true, payload: Some(p2.to_vec()) },
        ];
        assert_eq!(tx.execute_transaction(true, &ok_batch), Ok(2));
        assert_eq!(tx.installed_count(), 2);

        let snap = tx.snapshot();

        // 1. Offline / missing DNS aborts without modifying installed state.
        assert_eq!(tx.execute_transaction(false, &ok_batch), Err((StageTxError::OfflineNoDns, Vec::new())));
        assert_eq!(tx.snapshot(), snap);

        // 2. Bad signature on 2nd package rolls back 1st staged package cleanly.
        let p1_new = b"pkg-core-v2";
        let h1_new = crate::crypto::sha256(p1_new);
        let bad_sig_batch = vec![
            StagedPackageItem { name: String::from("core"), version: String::from("2.0"), expected_sha256: h1_new, signature_valid: true, payload: Some(p1_new.to_vec()) },
            StagedPackageItem { name: String::from("extra"), version: String::from("1.0"), expected_sha256: h2, signature_valid: false, payload: Some(p2.to_vec()) },
        ];
        let (err, rb) = tx.execute_transaction(true, &bad_sig_batch).unwrap_err();
        assert_eq!(err, StageTxError::BadSignature);
        assert_eq!(rb, vec![String::from("core")]);
        assert_eq!(tx.snapshot(), snap);

        // 3. Interrupted download on 2nd package rolls back 1st staged package cleanly.
        let interrupted_batch = vec![
            StagedPackageItem { name: String::from("core"), version: String::from("2.0"), expected_sha256: h1_new, signature_valid: true, payload: Some(p1_new.to_vec()) },
            StagedPackageItem { name: String::from("extra"), version: String::from("1.0"), expected_sha256: h2, signature_valid: true, payload: None },
        ];
        let (err2, rb2) = tx.execute_transaction(true, &interrupted_batch).unwrap_err();
        assert_eq!(err2, StageTxError::DownloadInterrupted);
        assert_eq!(rb2, vec![String::from("core")]);
        assert_eq!(tx.snapshot(), snap);

        // 4. Hash mismatch rolls back cleanly.
        let bad_hash_batch = vec![
            StagedPackageItem { name: String::from("core"), version: String::from("2.0"), expected_sha256: h1_new, signature_valid: true, payload: Some(p1_new.to_vec()) },
            StagedPackageItem { name: String::from("extra"), version: String::from("1.0"), expected_sha256: h2, signature_valid: true, payload: Some(b"tampered".to_vec()) },
        ];
        let (err3, rb3) = tx.execute_transaction(true, &bad_hash_batch).unwrap_err();
        assert_eq!(err3, StageTxError::HashMismatch);
        assert_eq!(rb3, vec![String::from("core")]);
        assert_eq!(tx.snapshot(), snap);
    }
}

// ============================================================================
// HK-20-01: Transactional Multi-Package Staging & Atomic Rollback
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageTxError {
    EmptyTransaction,
    OfflineNoDns,
    DuplicatePackage,
    BadSignature,
    DownloadInterrupted,
    HashMismatch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedPackageItem {
    pub name: String,
    pub version: String,
    pub expected_sha256: [u8; 32],
    pub signature_valid: bool,
    /// `None` represents an interrupted download / truncated stream.
    pub payload: Option<Vec<u8>>,
}

/// Atomic multi-package staging engine with complete rollback on signature, hash, DNS, or download fault (`HK-20-01`).
#[derive(Debug, Default, Clone)]
pub struct TransactionalPkgStage {
    installed: BTreeMap<String, (String, [u8; 32])>,
}

impl TransactionalPkgStage {
    pub fn new() -> Self { Self::default() }

    pub fn installed_count(&self) -> usize { self.installed.len() }

    pub fn snapshot(&self) -> BTreeMap<String, (String, [u8; 32])> { self.installed.clone() }

    /// Atomically stage and verify every package in `batch`; on any failure, roll back all staged items
    /// in reverse order and leave `installed` completely unchanged.
    pub fn execute_transaction(
        &mut self,
        online_dns_ready: bool,
        batch: &[StagedPackageItem],
    ) -> Result<usize, (StageTxError, Vec<String>)> {
        if batch.is_empty() {
            return Err((StageTxError::EmptyTransaction, Vec::new()));
        }
        if !online_dns_ready {
            return Err((StageTxError::OfflineNoDns, Vec::new()));
        }
        let mut staged: BTreeMap<String, (String, [u8; 32])> = BTreeMap::new();
        let mut staged_order: Vec<String> = Vec::new();
        for item in batch {
            if staged.contains_key(&item.name) {
                staged_order.reverse();
                return Err((StageTxError::DuplicatePackage, staged_order));
            }
            if !item.signature_valid {
                staged_order.reverse();
                return Err((StageTxError::BadSignature, staged_order));
            }
            let Some(ref bytes) = item.payload else {
                staged_order.reverse();
                return Err((StageTxError::DownloadInterrupted, staged_order));
            };
            let actual: [u8; 32] = <sha2::Sha256 as sha2::Digest>::digest(bytes).into();
            let mut diff = 0u8;
            for i in 0..32 { diff |= actual[i] ^ item.expected_sha256[i]; }
            if diff != 0 {
                staged_order.reverse();
                return Err((StageTxError::HashMismatch, staged_order));
            }
            staged.insert(item.name.clone(), (item.version.clone(), actual));
            staged_order.push(item.name.clone());
        }
        let count = staged.len();
        for (name, val) in staged {
            self.installed.insert(name, val);
        }
        Ok(count)
    }
}
