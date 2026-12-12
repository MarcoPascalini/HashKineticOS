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
struct St { chosen: BTreeMap<String, String>, order: Vec<(String, String)>, provides: Vec<(String, String, Option<String>)>, decls: Vec<(String, Vec<debpkg::Dep>)>, visiting: BTreeSet<String>, budget: u32 }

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
    if !st.visiting.insert(name.clone()) { return Ok(()); } // dependency cycle: dpkg tolerates it; order arbitrarily
    let (prov, decls) = facts(s)?;
    // Conflicts/Breaks in both directions, against everything that will be present.
    for d in &decls { if let Some(p) = matches(st, inst, d, &name) { return Err(ResolveError::Conflict(name, p)); } }
    let mut me = St { provides: prov.clone(), decls: Vec::new(), chosen: BTreeMap::new(), order: Vec::new(), visiting: BTreeSet::new(), budget: 0 };
    me.chosen.insert(name.clone(), ver.clone());
    let others = st.decls.iter().chain(inst.decls.iter().filter(|(p, _)| !st.chosen.contains_key(p)));
    for (owner, ds) in others { if *owner == name { continue; } for d in ds {
        if matches(&me, &Installed::default(), d, owner).is_some() { return Err(ResolveError::Conflict(owner.clone(), name)); }
    } }
    // Mark as being installed so dependency cycles see our own provides.
    st.provides.extend(prov); st.decls.push((name.clone(), decls));
    for field in ["Pre-Depends", "Depends"] {
        let Some(f) = s.get(field) else { continue };
        let groups = debpkg::parse_depends(f).ok_or_else(|| ResolveError::Malformed(name.clone()))?;
        'g: for g in groups {
            if g.iter().any(|d| matches(st, inst, d, "").is_some() || st.visiting.contains(&d.name)) { continue; }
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
    st.visiting.remove(&name);
    st.chosen.insert(name.clone(), ver.clone());
    st.order.push((name, ver));
    Ok(())
}

/// Resolve `wanted` plus Pre-Depends/Depends into an install order (dependencies first), trying later
/// alternatives and older versions when one fails, and refusing Conflicts/Breaks in either direction.
pub fn resolve_with(idx: &Index, wanted: &[&str], inst: &Installed) -> Result<Vec<(String, String)>, ResolveError> {
    let mut st = St { chosen: BTreeMap::new(), order: Vec::new(), provides: Vec::new(), decls: Vec::new(), visiting: BTreeSet::new(), budget: BUDGET };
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
}
