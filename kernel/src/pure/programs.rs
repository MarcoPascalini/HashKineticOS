// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Shared, bounded protocol for the native hk package window; no second package engine.
use alloc::{format, string::String, vec::Vec};
pub const PAGE: usize = 100;
pub fn hex_bytes(bytes: &[u8]) -> String { let mut o = String::new(); for b in bytes { o.push_str(&format!("{:02x}", b)); } o }
pub const SCRIPT_WARNING: &str = "HKOS does not run package setup or removal scripts. Software needing these scripts may remain unconfigured or leave settings behind.";
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row { pub name: String, pub version: String, pub description: String, pub installed: bool, pub depends: String }
#[derive(Default)]
pub struct Catalog { pub total: usize, pub rows: Vec<Row> }
pub fn name_ok(s: &str) -> bool { !s.is_empty() && s.len() <= 128 && s.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"+.-".contains(&c)) && s.as_bytes()[0].is_ascii_alphanumeric() }
pub fn hex(s: &str) -> String { let mut o = String::new(); for b in s.bytes() { o.push_str(&format!("{:02x}", b)); } if o.is_empty() { o.push('-'); } o }
pub fn unhex(s: &str) -> Option<String> {
    if s == "-" { return Some(String::new()); }
    if s.len() > 160 || s.len() % 2 != 0 { return None; }
    let b: Option<Vec<u8>> = s.as_bytes().chunks(2).map(|p| core::str::from_utf8(p).ok().and_then(|s| u8::from_str_radix(s, 16).ok())).collect();
    String::from_utf8(b?).ok().filter(|s| s.bytes().all(|c| (32..127).contains(&c)))
}
pub fn token_ok(s: &str) -> bool { s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) }
pub fn can_confirm(_admin: bool, busy: bool, acknowledged: bool, token: Option<&str>) -> bool { !busy && acknowledged && token.is_some_and(token_ok) }
pub fn review_matches(reviewed: Option<&str>, actual: &str) -> bool { reviewed.is_none_or(|r| r == actual) }
pub fn driver_name_ok(s: &str) -> bool {
    let Some(stem) = s.strip_suffix(".sys").or_else(|| s.strip_suffix(".ko")) else {
        return false;
    };
    !stem.is_empty()
        && stem.len() <= 48
        && stem
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_'))
}
pub fn command_ok(args: &str) -> bool {
    let a: Vec<&str> = args.split_whitespace().collect();
    match a.as_slice() {
        ["ui-browse", mode, q, page] => matches!(*mode, "installed" | "available") && unhex(q).is_some() && page.parse::<usize>().is_ok_and(|n| n <= 1_000_000),
        ["ui-plan", op, name] => matches!(*op, "install" | "remove") && name_ok(name),
        ["ui-apply", op, name, token] => matches!(*op, "install" | "remove") && name_ok(name) && token_ok(token),
        ["update"] => true,
        ["driver", "ui-status"] | ["driver", "ui-auto"] => true,
        ["driver", "ui-rollback" | "ui-pin" | "ui-unpin" | "ui-quarantine" | "ui-unquarantine", name] => driver_name_ok(name),
        _ => false,
    }
}
pub fn catalog(text: &str) -> Option<Catalog> {
    let st = super::debpkg::parse_stanzas(text)?;
    let total = st.first()?.get("Total")?.parse().ok()?;
    let mut rows = Vec::new();
    for s in st.iter().skip(1) {
        let name = s.get("Package")?; if !name_ok(name) || rows.len() >= PAGE { return None; }
        rows.push(Row { name: name.into(), version: s.get("Version")?.into(), description: s.get("Description").unwrap_or("").into(), installed: s.get("Installed") == Some("yes"), depends: s.get("Depends").unwrap_or("").into() });
    }
    Some(Catalog { total, rows })
}
pub fn review_token(text: &str) -> Option<String> { text.lines().find_map(|l| l.strip_prefix("Review: ").filter(|s| token_ok(s)).map(String::from)) }
/// Shared visible-row mapping: selection stays onscreen after moves, page changes and resize.
pub fn visible(selected: usize, len: usize, capacity: usize) -> (usize, usize) {
    let cap = capacity.max(1); let sel = selected.min(len.saturating_sub(1));
    let first = (sel / cap) * cap; (first, (first + cap).min(len))
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn only_fixed_hk_operations_are_allowed() {
        assert!(command_ok("ui-plan install hello")); assert!(command_ok("ui-apply remove hello 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"));
        assert!(command_ok("driver ui-status"));
        assert!(command_ok("driver ui-auto"));
        assert!(command_ok("driver ui-rollback sample.sys"));
        assert!(command_ok("driver ui-pin smbtest.ko"));
        assert!(command_ok("driver ui-unpin smbtest.ko"));
        assert!(command_ok("driver ui-quarantine sample.sys"));
        assert!(command_ok("driver ui-unquarantine sample.sys"));
        for bad in ["ui-plan install ../etc", "ui-apply install hello -y", "get hello -y", "ui-browse installed ff 0", "ui-plan remove hello extra", "driver ui-rollback ../bad.sys", "driver ui-pin X.ko", "driver ui-auto extra"] { assert!(!command_ok(bad), "{}", bad); }
    }
    #[test] fn query_roundtrips_without_shell_arguments() { assert_eq!(unhex(&hex("gnu hello")), Some(String::from("gnu hello"))); assert_eq!(unhex(&hex("")), Some(String::new())); }
    #[test] fn catalog_preserves_installed_and_dependencies() {
        let c = catalog("Total: 1\n\nPackage: hello\nVersion: 2.10\nInstalled: yes\nDepends: libc6 (>= 2.34)\nDescription: GNU hello\n\n").unwrap();
        assert_eq!(c.total, 1); assert!(c.rows[0].installed); assert_eq!(c.rows[0].depends, "libc6 (>= 2.34)");
    }
    #[test] fn visible_mapping_tracks_selection_and_resize() { assert_eq!(visible(24, 100, 10), (20, 30)); assert_eq!(visible(24, 100, 7), (21, 28)); assert_eq!(visible(24, 3, 7), (0, 3)); }
    #[test] fn confirmation_requires_warning_acknowledgement() {
        let token = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        assert!(!can_confirm(true,false,false,Some(token))); assert!(can_confirm(true,false,true,Some(token)));
    }
    #[test] fn non_admin_can_confirm_user_packages_with_acknowledgement() {
        let token = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        assert!(can_confirm(false,false,true,Some(token)));
        assert!(!can_confirm(false,false,false,Some(token)));
    }
    #[test] fn busy_or_missing_review_cannot_be_confirmed() { assert!(!can_confirm(true,true,true,Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"))); assert!(!can_confirm(true,false,true,None)); }
    #[test] fn changed_package_state_requires_new_review() { assert!(review_matches(Some("a"),"a")); assert!(!review_matches(Some("a"),"b")); }
}