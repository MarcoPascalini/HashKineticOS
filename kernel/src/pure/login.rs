// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Local sign-in record for the Kinetic Glass login screen: Argon2id (crypto::password_kdf)
//! with a random 16-byte salt, constant-time comparison and a growing wait after failures.
use alloc::{format, string::String};

pub const MIN_LEN: usize = 6;
pub const MAX_LEN: usize = 128;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record { pub salt: [u8; 16], pub hash: [u8; 32] }

fn hex(b: &[u8]) -> String { let mut s = String::new(); for x in b { s += &format!("{:02x}", x); } s }
fn unhex<const N: usize>(s: &str) -> Option<[u8; N]> {
    if s.len() != N * 2 { return None; }
    let mut o = [0u8; N];
    for (i, c) in s.as_bytes().chunks(2).enumerate() { o[i] = u8::from_str_radix(core::str::from_utf8(c).ok()?, 16).ok()?; }
    Some(o)
}
/// Why a new password is refused, if it is.
pub fn check_new(pw: &str, confirm: &str) -> Result<(), &'static str> {
    if pw.chars().count() < MIN_LEN { return Err("Use at least 6 characters."); }
    if pw.len() > MAX_LEN { return Err("Use at most 128 characters."); }
    if pw != confirm { return Err("The two passwords do not match."); }
    Ok(())
}
pub fn create(pw: &str, salt: [u8; 16]) -> Option<Record> { Some(Record { salt, hash: crate::crypto::password_kdf(pw.as_bytes(), &salt)? }) }
pub fn verify(r: &Record, pw: &str) -> bool {
    if pw.len() > MAX_LEN { return false; }
    crate::crypto::password_kdf(pw.as_bytes(), &r.salt).is_some_and(|h| crate::crypto::ct_eq(&h, &r.hash))
}
pub fn format(r: &Record) -> String { format!("hkos-login v1 argon2id {} {}\n", hex(&r.salt), hex(&r.hash)) }
pub fn parse(text: &str) -> Option<Record> {
    let mut it = text.trim_end().split(' ');
    if it.next()? != "hkos-login" || it.next()? != "v1" || it.next()? != "argon2id" { return None; }
    let r = Record { salt: unhex(it.next()?)?, hash: unhex(it.next()?)? };
    it.next().is_none().then_some(r)
}

/// A local account. The first account (uid 1000, home /home/user) is the administrator;
/// further accounts get the next free uid and /home/<name>.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account { pub name: String, pub uid: u32, pub admin: bool, pub rec: Record }
pub const FIRST_UID: u32 = 1000;
pub const MAX_ACCOUNTS: usize = 16;
pub fn home(a: &Account) -> String { if a.uid == FIRST_UID { "/home/user".into() } else { format!("/home/{}", a.name) } }
/// Lower-case letters, digits, '-' and '_', 1-24 characters, starting with a letter; reserved names refused.
pub fn check_name(name: &str, existing: &[Account]) -> Result<(), &'static str> {
    let b = name.as_bytes();
    if b.is_empty() || b.len() > 24 { return Err("Use 1 to 24 characters for the name."); }
    if !b[0].is_ascii_lowercase() || !b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-' || *c == b'_') { return Err("Use lower-case letters, digits, - or _, starting with a letter."); }
    if matches!(name, "root" | "user" | "trash" | "system" | "admin") || name.starts_with("hkos") { return Err("That name is reserved."); }
    if existing.iter().any(|a| a.name == name) { return Err("An account with that name already exists."); }
    if existing.len() >= MAX_ACCOUNTS { return Err("This computer already has the maximum number of accounts."); }
    Ok(())
}
pub fn next_uid(existing: &[Account]) -> u32 { existing.iter().map(|a| a.uid + 1).max().unwrap_or(FIRST_UID).max(FIRST_UID) }
pub fn format_accounts(list: &[Account]) -> String {
    let mut s = String::new();
    for a in list { s += &format!("hkos-account v1 {} {} {} argon2id {} {}\n", a.name, a.uid, a.admin as u8, hex(&a.rec.salt), hex(&a.rec.hash)); }
    s
}
/// Reads the account file; a legacy single-password record becomes the administrator "user".
/// Any malformed line rejects the whole file (fail closed).
pub fn parse_accounts(text: &str) -> Option<alloc::vec::Vec<Account>> {
    if let Some(r) = parse(text) { return Some(alloc::vec![Account { name: "user".into(), uid: FIRST_UID, admin: true, rec: r }]); }
    let mut out: alloc::vec::Vec<Account> = alloc::vec::Vec::new();
    for line in text.lines().filter(|l| !l.is_empty()) {
        let f: alloc::vec::Vec<&str> = line.split(' ').collect();
        if f.len() != 8 || f[0] != "hkos-account" || f[1] != "v1" || f[5] != "argon2id" { return None; }
        let uid: u32 = f[3].parse().ok()?; if uid < FIRST_UID { return None; }
        let admin = match f[4] { "1" => true, "0" => false, _ => return None };
        if out.iter().any(|a| a.uid == uid || a.name == f[2]) { return None; }
        if f[2] != "user" || uid != FIRST_UID { check_name(f[2], &out).ok()?; }
        out.push(Account { name: f[2].into(), uid, admin, rec: Record { salt: unhex(f[6])?, hash: unhex(f[7])? } });
    }
    (!out.is_empty() && out.iter().any(|a| a.admin)).then_some(out)
}
/// Seconds to wait before the next attempt after `failures` wrong passwords in a row.
pub fn wait_secs(failures: u32) -> u64 { if failures < 3 { 0 } else { (5u64 << (failures - 3).min(6)).min(300) } }

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn right_password_unlocks_wrong_one_does_not() {
        let r = create("kinetic1", [7; 16]).unwrap();
        assert!(verify(&r, "kinetic1")); assert!(!verify(&r, "kinetic2")); assert!(!verify(&r, ""));
        assert_ne!(r.hash, create("kinetic1", [8; 16]).unwrap().hash, "salt changes the hash");
    }
    #[test] fn record_round_trips_and_rejects_garbage() {
        let r = create("secret!", [1; 16]).unwrap();
        assert_eq!(parse(&format(&r)), Some(r.clone()));
        assert_eq!(parse("hkos-login v1 argon2id 00 11"), None);
        assert_eq!(parse(&format(&r).replace("v1", "v0")), None);
        assert_eq!(parse(&(String::from(format(&r).trim_end()) + " extra")), None);
    }
    #[test] fn new_password_rules() {
        assert!(check_new("12345", "12345").is_err()); assert!(check_new("123456", "123457").is_err()); assert!(check_new("123456", "123456").is_ok());
    }
    #[test] fn accounts_round_trip_and_legacy_record_becomes_admin_user() {
        let r = create("secret!", [1; 16]).unwrap();
        let legacy = parse_accounts(&format(&r)).unwrap();
        assert_eq!((legacy.len(), legacy[0].name.as_str(), legacy[0].uid, legacy[0].admin), (1, "user", 1000, true));
        let mut list = legacy.clone();
        assert_eq!(next_uid(&list), 1001);
        list.push(Account { name: "anna".into(), uid: 1001, admin: false, rec: r.clone() });
        assert_eq!(parse_accounts(&format_accounts(&list)), Some(list.clone()));
        assert_eq!(home(&list[0]), "/home/user"); assert_eq!(home(&list[1]), "/home/anna");
    }
    #[test] fn account_files_fail_closed() {
        let r = create("secret!", [1; 16]).unwrap();
        let a = |n: &str, u: u32, ad: bool| Account { name: n.into(), uid: u, admin: ad, rec: r.clone() };
        assert_eq!(parse_accounts(&format_accounts(&[a("anna", 1001, false)])), None, "no administrator");
        assert_eq!(parse_accounts(&format_accounts(&[a("user", 1000, true), a("bob", 1000, false)])), None, "duplicate uid");
        assert_eq!(parse_accounts(&format_accounts(&[a("user", 1000, true), a("root", 0, true)])), None, "root uid refused");
        assert_eq!(parse_accounts(&(format_accounts(&[a("user", 1000, true)]) + "junk\n")), None);
    }
    #[test] fn account_names() {
        let list = [Account { name: "user".into(), uid: 1000, admin: true, rec: create("secret!", [1; 16]).unwrap() }];
        assert!(check_name("anna", &list).is_ok()); assert!(check_name("Anna", &list).is_err()); assert!(check_name("1x", &list).is_err());
        assert!(check_name("root", &list).is_err()); assert!(check_name("user", &list).is_err()); assert!(check_name("a/b", &list).is_err());
        assert!(check_name("", &list).is_err()); assert!(check_name(&"a".repeat(25), &list).is_err());
    }
    #[test] fn failures_add_a_growing_wait() {
        assert_eq!((wait_secs(0), wait_secs(2), wait_secs(3), wait_secs(4), wait_secs(50)), (0, 0, 5, 10, 300));
    }
}
