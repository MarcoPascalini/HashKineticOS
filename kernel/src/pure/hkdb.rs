// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! `hk` installed-package database and safe unpack rules (host-tested).
//! Status is stored in dpkg's stanza format; every file belongs to exactly one package.
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use super::debpkg;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed { pub name: String, pub version: String, pub files: Vec<String>, /// Depends line from the package control data (empty when none).
    pub depends: String }

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Db { pub pkgs: BTreeMap<String, Installed> }

#[derive(Debug, PartialEq, Eq)]
pub enum DbError { Malformed, UnsafePath(String), FileOwned { path: String, owner: String }, NotInstalled, HasDependents(Vec<String>) }

/// Tar entry types hk unpacks; devices, FIFOs and hard links outside the package are refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind { File, Dir, Symlink }

/// Normalise "./usr/bin/x" -> "usr/bin/x"; refuse absolute, '..', empty and the hk state folder.
pub fn entry_path(raw: &str) -> Option<String> {
    let p = raw.strip_prefix("./").unwrap_or(raw).trim_end_matches('/');
    if p.is_empty() { return Some(String::new()); }
    if !super::hkpkg::safe_path(p) || p.starts_with("var/lib/hk") || p.starts_with("home/.hkos") { return None; }
    Some(String::from(p))
}

/// Symlink targets must stay inside the install root after resolution relative to the link.
pub fn symlink_ok(link: &str, target: &str) -> bool {
    if target.is_empty() || target.contains('\0') { return false; }
    let mut stack: Vec<&str> = if target.starts_with('/') { Vec::new() } else {
        let mut v: Vec<&str> = link.split('/').collect(); v.pop(); v
    };
    for c in target.split('/') {
        match c { "" | "." => {}, ".." => { if stack.pop().is_none() { return false; } }, c => stack.push(c) }
    }
    true
}

pub fn check_entry(raw: &str, kind: Kind, link: Option<&str>, mode: u32) -> Result<Option<String>, DbError> {
    let p = entry_path(raw).ok_or_else(|| DbError::UnsafePath(String::from(raw)))?;
    if p.is_empty() { return Ok(None); }
    if mode & 0o6000 != 0 && kind == Kind::File { return Err(DbError::UnsafePath(p)); } // no setuid/setgid from packages
    if kind == Kind::Symlink && !symlink_ok(&p, link.unwrap_or("")) { return Err(DbError::UnsafePath(p)); }
    Ok(Some(p))
}

impl Db {
    pub fn parse(text: &str) -> Result<Db, DbError> {
        let mut db = Db::default();
        for s in debpkg::parse_stanzas(text).ok_or(DbError::Malformed)? {
            let name = s.get("Package").ok_or(DbError::Malformed)?;
            let version = s.get("Version").ok_or(DbError::Malformed)?;
            debpkg::split(version).ok_or(DbError::Malformed)?;
            let files = s.get("Files").map(|f| f.lines().map(|l| String::from(l.trim())).filter(|l| !l.is_empty()).collect()).unwrap_or_default();
            let depends = String::from(s.get("Depends").unwrap_or(""));
            db.pkgs.insert(String::from(name), Installed { name: String::from(name), version: String::from(version), files, depends });
        }
        Ok(db)
    }
    pub fn serialize(&self) -> String {
        let mut o = String::new();
        for p in self.pkgs.values() {
            o.push_str("Package: "); o.push_str(&p.name); o.push_str("\nVersion: "); o.push_str(&p.version);
            o.push_str("\nStatus: install ok installed");
            if !p.depends.is_empty() { o.push_str("\nDepends: "); o.push_str(&p.depends); }
            o.push_str("\nFiles:");
            for f in &p.files { o.push_str("\n "); o.push_str(f); }
            o.push_str("\n\n");
        }
        o
    }
    pub fn owner(&self, path: &str) -> Option<&str> {
        self.pkgs.values().find(|p| p.files.iter().any(|f| f == path)).map(|p| p.name.as_str())
    }
    /// Check before unpacking: no file may belong to another package (upgrades of the same package are fine).
    pub fn plan_install(&self, name: &str, files: &[String]) -> Result<(), DbError> {
        for f in files {
            if let Some(o) = self.owner(f) { if o != name { return Err(DbError::FileOwned { path: f.clone(), owner: String::from(o) }); } }
        }
        Ok(())
    }
    /// Record after a successful unpack; returns files the old version had that the new one dropped (to delete).
    pub fn commit_install(&mut self, name: &str, version: &str, files: Vec<String>) -> Result<Vec<String>, DbError> {
        if name.is_empty() || debpkg::split(version).is_none() { return Err(DbError::Malformed); }
        let mut seen = BTreeSet::new();
        for f in &files {
            if !super::hkpkg::safe_path(f) || f.starts_with("var/lib/hk") || f.starts_with("home/.hkos") {
                return Err(DbError::UnsafePath(f.clone()));
            }
            if !seen.insert(f.as_str()) { return Err(DbError::Malformed); }
        }
        self.plan_install(name, &files)?;
        let stale = self.pkgs.get(name).map(|o| o.files.iter().filter(|f| !files.contains(f)).cloned().collect()).unwrap_or_default();
        let depends = self.pkgs.get(name).map(|o| o.depends.clone()).unwrap_or_default();
        self.pkgs.insert(String::from(name), Installed { name: String::from(name), version: String::from(version), files, depends });
        Ok(stale)
    }
    /// Verify database integrity: valid versions, safe paths, and unique file ownership across all packages.
    pub fn verify(&self) -> Result<(), DbError> {
        let mut owners: BTreeMap<&str, &str> = BTreeMap::new();
        for (key, p) in &self.pkgs {
            if key.is_empty() || key != &p.name || debpkg::split(&p.version).is_none() { return Err(DbError::Malformed); }
            for f in &p.files {
                if !super::hkpkg::safe_path(f) || f.starts_with("var/lib/hk") || f.starts_with("home/.hkos") {
                    return Err(DbError::UnsafePath(f.clone()));
                }
                if let Some(prev) = owners.insert(f.as_str(), p.name.as_str()) {
                    return Err(DbError::FileOwned { path: f.clone(), owner: String::from(prev) });
                }
            }
        }
        Ok(())
    }
    /// Validate removing `names` as a batch: all must be installed and no remaining package may depend on them.
    pub fn plan_remove(&self, names: &[&str]) -> Result<Vec<String>, DbError> {
        for &n in names { if !self.pkgs.contains_key(n) { return Err(DbError::NotInstalled); } }
        let deps = self.dependents(names);
        if !deps.is_empty() { return Err(DbError::HasDependents(deps)); }
        let mut files = Vec::new();
        for &n in names {
            if let Some(p) = self.pkgs.get(n) { files.extend(p.files.iter().cloned()); }
        }
        Ok(files)
    }
    /// Start an atomic multi-package transaction; original `Db` is untouched until `commit`.
    pub fn begin(&self) -> Transaction { Transaction { staged: self.clone() } }
    pub fn remove(&mut self, name: &str) -> Result<Vec<String>, DbError> {
        self.pkgs.remove(name).map(|p| p.files).ok_or(DbError::NotInstalled)
    }
    pub fn set_depends(&mut self, name: &str, depends: &str) { if let Some(p) = self.pkgs.get_mut(name) { p.depends = String::from(depends); } }
    /// Installed packages that would lose a required dependency if `names` were all removed:
    /// a dependency group breaks when every alternative it names is in `names` or not installed.
    pub fn dependents(&self, names: &[&str]) -> Vec<String> {
        let mut out = Vec::new();
        for p in self.pkgs.values() {
            if names.contains(&p.name.as_str()) || p.depends.is_empty() { continue; }
            let Some(groups) = debpkg::parse_depends(&p.depends) else { continue; };
            let breaks = groups.iter().any(|g| g.iter().any(|d| names.contains(&d.name.as_str()))
                && g.iter().all(|d| names.contains(&d.name.as_str()) || !self.pkgs.contains_key(&d.name)));
            if breaks { out.push(p.name.clone()); }
        }
        out
    }
    pub fn versions(&self) -> BTreeMap<String, String> {
        self.pkgs.values().map(|p| (p.name.clone(), p.version.clone())).collect()
    }
}

/// Atomic multi-package database transaction with explicit commit or rollback.
#[derive(Debug, Clone)]
pub struct Transaction { staged: Db }
impl Transaction {
    pub fn stage_install(&mut self, name: &str, version: &str, files: Vec<String>, depends: &str) -> Result<Vec<String>, DbError> {
        let stale = self.staged.commit_install(name, version, files)?;
        self.staged.set_depends(name, depends);
        Ok(stale)
    }
    pub fn stage_remove(&mut self, names: &[&str]) -> Result<Vec<String>, DbError> {
        let files = self.staged.plan_remove(names)?;
        for &n in names { let _ = self.staged.remove(n)?; }
        Ok(files)
    }
    pub fn commit(self, db: &mut Db) { *db = self.staged; }
    pub fn rollback(self) { drop(self); }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(v: &[&str]) -> Vec<String> { v.iter().map(|x| String::from(*x)).collect() }
    #[test] fn round_trip_status_file() {
        let mut db = Db::default();
        db.commit_install("curl", "7.88.1-10", s(&["usr/bin/curl", "usr/share/doc/curl/copyright"])).unwrap();
        let back = Db::parse(&db.serialize()).unwrap();
        assert_eq!(back, db);
        assert_eq!(back.owner("usr/bin/curl"), Some("curl"));
    }
    #[test] fn file_owned_by_other_package_is_refused() {
        let mut db = Db::default();
        db.commit_install("a", "1", s(&["usr/bin/x"])).unwrap();
        assert_eq!(db.commit_install("b", "1", s(&["usr/bin/x"])), Err(DbError::FileOwned { path: String::from("usr/bin/x"), owner: String::from("a") }));
        assert_eq!(db.pkgs.len(), 1);
    }
    #[test] fn upgrade_returns_dropped_files_and_remove_lists_all() {
        let mut db = Db::default();
        db.commit_install("a", "1", s(&["usr/bin/x", "usr/lib/old.so"])).unwrap();
        assert_eq!(db.commit_install("a", "2", s(&["usr/bin/x"])).unwrap(), s(&["usr/lib/old.so"]));
        assert_eq!(db.remove("a").unwrap(), s(&["usr/bin/x"]));
        assert_eq!(db.remove("a"), Err(DbError::NotInstalled));
    }
    #[test] fn unsafe_entries_are_refused() {
        assert_eq!(check_entry("./usr/bin/x", Kind::File, None, 0o755), Ok(Some(String::from("usr/bin/x"))));
        assert_eq!(check_entry("./", Kind::Dir, None, 0o755), Ok(None));
        assert!(check_entry("../etc/shadow", Kind::File, None, 0o644).is_err());
        assert!(check_entry("/etc/shadow", Kind::File, None, 0o644).is_err());
        assert!(check_entry("./home/.hkos/login", Kind::File, None, 0o644).is_err());
        assert!(check_entry("./var/lib/hk/status", Kind::File, None, 0o644).is_err());
        assert!(check_entry("./usr/bin/su", Kind::File, None, 0o4755).is_err());
    }
    #[test] fn symlinks_must_stay_inside_root() {
        assert!(check_entry("./usr/bin/vi", Kind::Symlink, Some("../share/vim/vim"), 0o777).is_ok());
        assert!(check_entry("./usr/lib/x", Kind::Symlink, Some("/usr/lib/y"), 0o777).is_ok());
        assert!(check_entry("./usr/x", Kind::Symlink, Some("../../../etc"), 0o777).is_err());
        assert!(check_entry("./usr/x", Kind::Symlink, None, 0o777).is_err());
    }
    #[test] fn removing_a_needed_package_is_detected() {
        let mut db = Db::default();
        db.commit_install("libz", "1", s(&["usr/lib/libz.so"])).unwrap();
        db.commit_install("alt", "1", s(&["usr/lib/alt.so"])).unwrap();
        db.commit_install("app", "1", s(&["usr/bin/app"])).unwrap();
        db.set_depends("app", "libz (>= 1), alt | libz");
        assert_eq!(db.dependents(&["libz"]), s(&["app"]));
        assert_eq!(db.dependents(&["app"]), Vec::<String>::new());
        assert_eq!(db.dependents(&["libz", "app"]), Vec::<String>::new());
        db.set_depends("app", "alt | libz");
        assert!(db.dependents(&["libz"]).is_empty()); // another alternative is still installed
        let back = Db::parse(&db.serialize()).unwrap(); assert_eq!(back.pkgs["app"].depends, "alt | libz");
    }
    #[test] fn malformed_status_is_refused() {
        assert_eq!(Db::parse("Package: a\n"), Err(DbError::Malformed));
        assert_eq!(Db::parse("Package: a\nVersion: bad\n"), Err(DbError::Malformed));
    }
    #[test] fn commit_install_rejects_bad_version_unsafe_path_and_duplicates() {
        let mut db = Db::default();
        assert_eq!(db.commit_install("a", "not-a-ver", s(&["usr/bin/a"])), Err(DbError::Malformed));
        assert_eq!(db.commit_install("a", "1.0", s(&["../etc/passwd"])), Err(DbError::UnsafePath(String::from("../etc/passwd"))));
        assert_eq!(db.commit_install("a", "1.0", s(&["var/lib/hk/status"])), Err(DbError::UnsafePath(String::from("var/lib/hk/status"))));
        assert_eq!(db.commit_install("a", "1.0", s(&["usr/bin/a", "usr/bin/a"])), Err(DbError::Malformed));
        assert!(db.pkgs.is_empty());
    }
    #[test] fn verify_detects_corrupted_db_state() {
        let mut db = Db::default();
        db.commit_install("a", "1.0", s(&["usr/bin/a"])).unwrap();
        assert_eq!(db.verify(), Ok(()));
        db.pkgs.insert(String::from("b"), Installed { name: String::from("b"), version: String::from("1.0"), files: s(&["usr/bin/a"]), depends: String::new() });
        assert_eq!(db.verify(), Err(DbError::FileOwned { path: String::from("usr/bin/a"), owner: String::from("a") }));
    }
    #[test] fn transaction_commits_atomically_and_rolls_back_on_error() {
        let mut db = Db::default();
        db.commit_install("libz", "1.0", s(&["usr/lib/libz.so"])).unwrap();
        let mut tx = db.begin();
        tx.stage_install("app", "1.0", s(&["usr/bin/app"]), "libz (>= 1.0)").unwrap();
        // Removing libz alone fails because app depends on it; rolling back leaves db untouched.
        assert_eq!(tx.stage_remove(&["libz"]), Err(DbError::HasDependents(s(&["app"]))));
        tx.rollback();
        assert!(!db.pkgs.contains_key("app"));
        assert!(db.pkgs.contains_key("libz"));
        // Committing a valid multi-package transaction updates db atomically.
        let mut tx2 = db.begin();
        tx2.stage_install("app", "1.0", s(&["usr/bin/app"]), "libz (>= 1.0)").unwrap();
        tx2.commit(&mut db);
        assert_eq!(db.pkgs.len(), 2);
        assert_eq!(db.verify(), Ok(()));
    }
}
