// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! `hk` package manager core (host-tested): Debian version ordering (deb-version(7)),
//! Packages/control stanza parsing and Depends field parsing, shared by hk and the D1 runtime.
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;

fn order(c: Option<u8>) -> i32 {
    match c {
        None => 0,
        Some(b'~') => -1,
        Some(c) if c.is_ascii_digit() => 0,
        Some(c) if c.is_ascii_alphabetic() => c as i32,
        Some(c) => c as i32 + 256,
    }
}

fn cmp_part(a: &[u8], b: &[u8]) -> Ordering {
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        // non-digit prefix
        while (i < a.len() && !a[i].is_ascii_digit()) || (j < b.len() && !b[j].is_ascii_digit()) {
            let ca = if i < a.len() && !a[i].is_ascii_digit() { Some(a[i]) } else { None };
            let cb = if j < b.len() && !b[j].is_ascii_digit() { Some(b[j]) } else { None };
            let (oa, ob) = (order(ca), order(cb));
            if oa != ob { return oa.cmp(&ob); }
            if ca.is_some() { i += 1; }
            if cb.is_some() { j += 1; }
        }
        while i < a.len() && a[i] == b'0' { i += 1; }
        while j < b.len() && b[j] == b'0' { j += 1; }
        let (si, sj) = (i, j);
        while i < a.len() && a[i].is_ascii_digit() { i += 1; }
        while j < b.len() && b[j].is_ascii_digit() { j += 1; }
        let (na, nb) = (&a[si..i], &b[sj..j]);
        let c = na.len().cmp(&nb.len()).then_with(|| na.cmp(nb));
        if c != Ordering::Equal { return c; }
    }
    Ordering::Equal
}

/// Split "epoch:upstream-revision". Returns None for malformed versions.
pub fn split(v: &str) -> Option<(u64, &str, &str)> {
    let v = v.trim();
    let (epoch, rest) = match v.find(':') {
        Some(p) => (v[..p].parse().ok()?, &v[p + 1..]),
        None => (0, v),
    };
    let (up, rev) = match rest.rfind('-') { Some(p) => (&rest[..p], &rest[p + 1..]), None => (rest, "") };
    if up.is_empty() || !up.as_bytes()[0].is_ascii_digit() { return None; }
    let ok = |s: &str, extra: &[u8]| s.bytes().all(|c| c.is_ascii_alphanumeric() || b".+~".contains(&c) || extra.contains(&c));
    if !ok(up, b"-:") || !ok(rev, b"") { return None; }
    Some((epoch, up, rev))
}

pub fn compare(a: &str, b: &str) -> Option<Ordering> {
    let (ea, ua, ra) = split(a)?;
    let (eb, ub, rb) = split(b)?;
    Some(ea.cmp(&eb).then_with(|| cmp_part(ua.as_bytes(), ub.as_bytes())).then_with(|| cmp_part(ra.as_bytes(), rb.as_bytes())))
}

/// One stanza of a Packages index or control file, fields in order (continuation lines joined with '\n').
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Stanza { pub fields: Vec<(String, String)> }
impl Stanza {
    pub fn get(&self, k: &str) -> Option<&str> {
        self.fields.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str())
    }
}

/// Parse stanzas; returns None on malformed input (a continuation line before any field, or a line without ':').
pub fn parse_stanzas(text: &str) -> Option<Vec<Stanza>> {
    let mut out = Vec::new();
    let mut cur = Stanza::default();
    for line in text.lines() {
        if line.trim().is_empty() {
            if !cur.fields.is_empty() { out.push(core::mem::take(&mut cur)); }
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            let last = cur.fields.last_mut()?;
            last.1.push('\n');
            last.1.push_str(line.trim());
            continue;
        }
        let p = line.find(':')?;
        let name = line[..p].trim();
        if name.is_empty() { return None; }
        cur.fields.push((String::from(name), String::from(line[p + 1..].trim())));
    }
    if !cur.fields.is_empty() { out.push(cur); }
    Some(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rel { Lt, Le, Eq, Ge, Gt }
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dep { pub name: String, pub constraint: Option<(Rel, String)> }

/// Parse a Depends-style field: comma-separated groups of '|' alternatives. Arch qualifiers are kept off the name.
pub fn parse_depends(field: &str) -> Option<Vec<Vec<Dep>>> {
    let mut groups = Vec::new();
    for group in field.split(',') {
        let group = group.trim();
        if group.is_empty() { continue; }
        let mut alts = Vec::new();
        for alt in group.split('|') {
            let alt = alt.trim();
            let (head, cons) = match alt.find('(') {
                Some(p) => {
                    let end = alt.find(')')?;
                    if end < p { return None; }
                    let inner = alt[p + 1..end].trim();
                    let (rel, rest) = [("<<", Rel::Lt), ("<=", Rel::Le), (">=", Rel::Ge), (">>", Rel::Gt), ("=", Rel::Eq)]
                        .iter().find(|(s, _)| inner.starts_with(s)).map(|(s, r)| (*r, inner[s.len()..].trim()))?;
                    split(rest)?;
                    (alt[..p].trim(), Some((rel, String::from(rest))))
                }
                None => (alt, None),
            };
            let name = head.split_whitespace().next()?.split(':').next()?;
            if name.is_empty() || !name.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"+-.".contains(&c)) { return None; }
            alts.push(Dep { name: String::from(name), constraint: cons });
        }
        groups.push(alts);
    }
    Some(groups)
}

pub fn satisfies(version: &str, c: &(Rel, String)) -> bool {
    match compare(version, &c.1) {
        Some(o) => match c.0 { Rel::Lt => o.is_lt(), Rel::Le => o.is_le(), Rel::Eq => o.is_eq(), Rel::Ge => o.is_ge(), Rel::Gt => o.is_gt() },
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Ordering::*;
    fn c(a: &str, b: &str) -> Ordering { compare(a, b).unwrap() }
    #[test] fn tilde_sorts_before_release() {
        assert_eq!(c("1.0~rc1", "1.0"), Less);
        assert_eq!(c("1.0~~", "1.0~"), Less);
        assert_eq!(c("1.0", "1.0+b1"), Less);
    }
    #[test] fn epoch_wins_over_upstream() { assert_eq!(c("1:0.1", "9.9"), Greater); }
    #[test] fn numbers_compare_numerically() {
        assert_eq!(c("1.10", "1.9"), Greater);
        assert_eq!(c("1.01", "1.1"), Equal);
    }
    #[test] fn revision_compared_last() {
        assert_eq!(c("2.36-9", "2.36-10"), Less);
        assert_eq!(c("2.36-9ubuntu1", "2.36-9"), Greater);
        assert_eq!(c("1.2-3-4", "1.2-3-5"), Less);
    }
    #[test] fn letters_before_symbols() { assert_eq!(c("1.0a", "1.0+"), Less); }
    #[test] fn malformed_versions_are_rejected() {
        assert_eq!(compare("abc", "1.0"), None);
        assert_eq!(compare("x:1.0", "1.0"), None);
        assert_eq!(compare("1.0_beta", "1.0"), None);
    }
    #[test] fn packages_index_parses() {
        let t = "Package: curl\nVersion: 7.88.1-10\nDepends: libc6 (>= 2.34), libcurl4 (= 7.88.1-10)\nDescription: tool\n more text\n\nPackage: zlib1g\nVersion: 1:1.2.13.dfsg-1\n";
        let s = parse_stanzas(t).unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].get("package"), Some("curl"));
        assert_eq!(s[0].get("Description"), Some("tool\nmore text"));
        assert_eq!(s[1].get("Version"), Some("1:1.2.13.dfsg-1"));
    }
    #[test] fn malformed_stanzas_are_rejected() {
        assert_eq!(parse_stanzas(" orphan continuation\n"), None);
        assert_eq!(parse_stanzas("NoColonHere\n"), None);
    }
    #[test] fn depends_with_alternatives_and_constraints() {
        let d = parse_depends("libc6 (>= 2.34), default-mta | mail-transport-agent, python3:any").unwrap();
        assert_eq!(d.len(), 3);
        assert_eq!(d[0][0].constraint, Some((Rel::Ge, String::from("2.34"))));
        assert_eq!(d[1].len(), 2);
        assert_eq!(d[2][0].name, "python3");
        assert!(satisfies("2.36-9", d[0][0].constraint.as_ref().unwrap()));
        assert!(!satisfies("2.31-0ubuntu9", d[0][0].constraint.as_ref().unwrap()));
    }
    #[test] fn bad_depends_are_rejected() {
        assert_eq!(parse_depends("Bad_Name"), None);
        assert_eq!(parse_depends("libc6 (~> 1)"), None);
        assert_eq!(parse_depends("libc6 (>= 2.34"), None);
    }
}
