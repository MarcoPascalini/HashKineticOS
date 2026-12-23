// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
//! hk OpenPGP checks against real Debian 9/12 and Ubuntu 24.04 Release/InRelease files and official keys
//! (downloaded 6 Dec 2026), plus a generated test key that was revoked after signing.
extern crate alloc;
extern crate std;
#[path = "../../../user/src/pgp.rs"] pub mod pgp;
#[path = "../../../user/src/hkkeys.rs"] pub mod hkkeys;
#[path = "../../../user/src/debx.rs"] pub mod debx;
#[path = "../../../kernel/src/pure/debpkg.rs"] pub mod debpkg;
#[path = "../../../kernel/src/pure/hkpkg.rs"] pub mod hkpkg;
#[path = "../../../kernel/src/pure/hkdb.rs"] pub mod hkdb;
#[path = "../../../kernel/src/pure/linux_abi.rs"] pub mod linux_abi;
#[cfg(test)] mod t {
    use super::pgp::*;
    use std::vec::Vec;
    const NOW: u64 = 1796583121; // 6 Dec 2026
    const AUG_2021: u64 = 1629000000;
    fn deb() -> Vec<Key> { let mut k = keyring(include_bytes!("fixtures/archive-key-12.asc")).unwrap(); k.extend(keyring(include_bytes!("fixtures/release-12.asc")).unwrap()); k }
    fn ub() -> Vec<Key> { keyring(include_bytes!("fixtures/ubuntu-2018.asc")).unwrap() }
    fn hex20(s: &str) -> [u8; 20] { let mut o = [0; 20]; for i in 0..20 { o[i] = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap(); } o }

    #[test] fn official_keys_are_self_signed_with_expected_fingerprints_and_expiry() {
        let d = keyring(include_bytes!("fixtures/release-12.asc")).unwrap();
        assert_eq!(d[0].fingerprint, hex20("4D64FEC119C2029067D6E791F8D2585B8783D481"));
        assert!(d[0].self_signed && !d[0].revoked);
        assert_eq!(d[0].expires.map(|e| e > NOW), Some(true));
        assert_eq!(ub()[0].fingerprint, hex20("F6ECB3762474EDA9D21B7022871920D1991BC93C"));
        assert_eq!(ub()[0].expires, None);
    }
    #[test] fn debian_release_gpg_verifies() {
        assert_eq!(verify_detached(include_bytes!("fixtures/bookworm-Release"), include_bytes!("fixtures/bookworm-Release.gpg"), &deb(), NOW, &[]), Ok(()));
    }
    #[test] fn ubuntu_release_gpg_verifies() {
        assert_eq!(verify_detached(include_bytes!("fixtures/ubuntu-noble-Release"), include_bytes!("fixtures/ubuntu-noble-Release.gpg"), &ub(), NOW, &[]), Ok(()));
    }
    #[test] fn debian_inrelease_verifies_and_returns_exact_release_text() {
        let t = verify_inrelease(include_bytes!("fixtures/bookworm-InRelease"), &deb(), NOW, &[]).unwrap();
        assert_eq!(t.as_bytes(), &include_bytes!("fixtures/bookworm-Release")[..]);
        let ed = keyring(include_bytes!("fixtures/release-12.asc")).unwrap();
        assert!(verify_inrelease(include_bytes!("fixtures/bookworm-InRelease"), &ed, NOW, &[]).is_ok());
    }
    #[test] fn ubuntu_inrelease_verifies() {
        let t = verify_inrelease(include_bytes!("fixtures/ubuntu-noble-InRelease"), &ub(), NOW, &[]).unwrap();
        assert!(t.starts_with("Origin: Ubuntu\n"));
    }
    #[test] fn tampered_inrelease_or_wrong_key_is_refused() {
        let s = std::str::from_utf8(include_bytes!("fixtures/bookworm-InRelease")).unwrap();
        let bad = s.replacen("Suite: oldstable", "Suite: stablee", 1).replacen("Suite: stable", "Suite: stablf", 1);
        assert_ne!(bad, s);
        assert_eq!(verify_inrelease(bad.as_bytes(), &deb(), NOW, &[]), Err(PgpError::NoValidSignature));
        assert_eq!(verify_inrelease(include_bytes!("fixtures/bookworm-InRelease"), &ub(), NOW, &[]), Err(PgpError::NoValidSignature));
        let extra = std::format!("{}\n-----BEGIN PGP SIGNED MESSAGE-----\n", s);
        assert_eq!(verify_inrelease(extra.as_bytes(), &deb(), NOW, &[]), Err(PgpError::NotCleartext));
        assert_eq!(verify_inrelease(include_bytes!("fixtures/bookworm-Release"), &deb(), NOW, &[]), Err(PgpError::NotCleartext));
    }
    #[test] fn tampered_release_or_wrong_key_is_refused() {
        let mut r = include_bytes!("fixtures/bookworm-Release").to_vec(); r[100] ^= 1;
        assert_eq!(verify_detached(&r, include_bytes!("fixtures/bookworm-Release.gpg"), &deb(), NOW, &[]), Err(PgpError::NoValidSignature));
        assert_eq!(verify_detached(include_bytes!("fixtures/bookworm-Release"), include_bytes!("fixtures/bookworm-Release.gpg"), &ub(), NOW, &[]), Err(PgpError::NoValidSignature));
        let mut s = dearmor(include_bytes!("fixtures/bookworm-Release.gpg")).unwrap(); let n = s.len(); s[n - 5] ^= 1;
        let ed = keyring(include_bytes!("fixtures/release-12.asc")).unwrap();
        assert_eq!(verify_detached(include_bytes!("fixtures/bookworm-Release"), &s, &ed, NOW, &[]), Err(PgpError::NoValidSignature));
    }
    #[test] fn expired_debian_9_key_is_refused_now_but_valid_when_it_signed() {
        let k9 = keyring(include_bytes!("fixtures/archive-key-9.asc")).unwrap();
        let (r, s) = (include_bytes!("fixtures/stretch-Release"), include_bytes!("fixtures/stretch-Release.gpg"));
        assert_eq!(verify_detached(r, s, &k9, AUG_2021, &[]), Ok(()));
        assert_eq!(verify_detached(r, s, &k9, NOW, &[]), Err(PgpError::KeyExpired));
    }
    #[test] fn withdrawn_fingerprint_is_refused() {
        let w = [hex20("4D64FEC119C2029067D6E791F8D2585B8783D481")];
        let ed = keyring(include_bytes!("fixtures/release-12.asc")).unwrap();
        assert_eq!(verify_inrelease(include_bytes!("fixtures/bookworm-InRelease"), &ed, NOW, &w), Err(PgpError::KeyWithdrawn));
        // the other official Debian keys still verify the same file
        assert!(verify_inrelease(include_bytes!("fixtures/bookworm-InRelease"), &deb(), NOW, &w).is_ok());
    }
    #[test] fn revoked_key_is_refused() {
        let (r, s) = (include_bytes!("fixtures/revoked-Release"), include_bytes!("fixtures/revoked-Release.gpg"));
        let before = keyring(include_bytes!("fixtures/revoked-key-before.asc")).unwrap();
        assert_eq!(verify_detached(r, s, &before, NOW, &[]), Ok(()));
        let after = keyring(include_bytes!("fixtures/revoked-key-after.asc")).unwrap();
        assert!(after[0].revoked);
        assert_eq!(verify_detached(r, s, &after, NOW, &[]), Err(PgpError::KeyRevoked));
    }
    #[test] fn signature_from_the_future_or_before_key_is_refused() {
        let (r, s) = (include_bytes!("fixtures/revoked-Release"), include_bytes!("fixtures/revoked-Release.gpg"));
        let before = keyring(include_bytes!("fixtures/revoked-key-before.asc")).unwrap();
        assert_eq!(verify_detached(r, s, &before, NOW - 3 * 24 * 3600, &[]), Err(PgpError::NoValidSignature));
        assert_eq!(verify_detached(r, s, &before, NOW + 3 * 365 * 24 * 3600, &[]), Err(PgpError::KeyExpired));
    }
    #[test] fn garbage_is_refused_without_panic() {
        for d in [&b""[..], b"\x80", b"\xff\xff\xff", b"-----BEGIN PGP SIGNATURE-----\n\n!!!\n"] {
            assert!(verify_detached(b"x", d, &deb(), NOW, &[]).is_err());
            assert!(verify_inrelease(d, &deb(), NOW, &[]).is_err());
        }
        assert!(keyring(b"\x99\x00\x02\x04").is_err());
    }
}
#[cfg(test)] mod keys {
    use super::hkkeys::*;
    use super::pgp::{self, PgpError};
    use std::vec::Vec;
    const NOW: u64 = 1796583121;
    fn hk() -> ed25519_dalek::SigningKey { ed25519_dalek::SigningKey::from_bytes(&[7u8; 32]) }
    fn pubk() -> [u8; 32] { hk().verifying_key().to_bytes() }
    fn sign(b: &[u8]) -> [u8; 64] { use ed25519_dalek::Signer; hk().sign(b).to_bytes() }
    fn bundle(distro: &str, serial: u64, withdrawn: &[&str], keyring: &[u8]) -> Vec<u8> {
        let mut s = std::format!("{}\ndistro: {}\nserial: {}\n", MAGIC, distro, serial);
        for w in withdrawn { s += &std::format!("withdrawn: {}\n", w); }
        s += "keyring:\n"; let mut v = s.into_bytes(); v.extend_from_slice(keyring); v
    }
    fn empty() -> TrustState { TrustState { distro: "debian".into(), serial: 0, keyring: Vec::new(), withdrawn: Vec::new(), revoked: Vec::new() } }
    const K12: &[u8] = include_bytes!("fixtures/archive-key-12.asc");
    const ED12: &[u8] = include_bytes!("fixtures/release-12.asc");
    const ED12_FPR: &str = "4D64FEC119C2029067D6E791F8D2585B8783D481";

    #[test] fn signed_bundle_installs_official_keys_and_they_verify() {
        let b = bundle("debian", 1, &[], ED12);
        let st = apply_bundle(&empty(), &b, &sign(&b), &[pubk()]).unwrap();
        let k = effective_keys(&st).unwrap();
        assert!(pgp::verify_inrelease(include_bytes!("fixtures/bookworm-InRelease"), &k, NOW, &st.withdrawn).is_ok());
    }
    #[test] fn unsigned_tampered_or_foreign_signed_bundle_is_refused() {
        let b = bundle("debian", 1, &[], ED12);
        let mut bad = b.clone(); let n = bad.len(); bad[n - 40] ^= 1;
        assert_eq!(apply_bundle(&empty(), &bad, &sign(&b), &[pubk()]), Err(KeyUpdateError::BadSignature));
        let other = ed25519_dalek::SigningKey::from_bytes(&[9u8; 32]);
        use ed25519_dalek::Signer;
        assert_eq!(apply_bundle(&empty(), &b, &other.sign(&b).to_bytes(), &[pubk()]), Err(KeyUpdateError::BadSignature));
        assert_eq!(apply_bundle(&empty(), &b, &[0u8; 64], &[pubk()]), Err(KeyUpdateError::BadSignature));
    }
    #[test] fn rollback_and_wrong_distro_are_refused() {
        let b2 = bundle("debian", 2, &[], ED12);
        let st = apply_bundle(&empty(), &b2, &sign(&b2), &[pubk()]).unwrap();
        let old = bundle("debian", 2, &[], K12);
        assert_eq!(apply_bundle(&st, &old, &sign(&old), &[pubk()]), Err(KeyUpdateError::Rollback));
        let older = bundle("debian", 1, &[], K12);
        assert_eq!(apply_bundle(&st, &older, &sign(&older), &[pubk()]), Err(KeyUpdateError::Rollback));
        let ub = bundle("ubuntu", 3, &[], include_bytes!("fixtures/ubuntu-2018.asc"));
        assert_eq!(apply_bundle(&st, &ub, &sign(&ub), &[pubk()]), Err(KeyUpdateError::WrongDistro));
    }
    #[test] fn withdrawn_and_revoked_stay_after_later_bundles() {
        let b1 = bundle("debian", 1, &[ED12_FPR], ED12);
        let s1 = apply_bundle(&empty(), &b1, &sign(&b1), &[pubk()]).unwrap();
        let b2 = bundle("debian", 2, &[], ED12); // tries to drop the withdrawal
        let s2 = apply_bundle(&s1, &b2, &sign(&b2), &[pubk()]).unwrap();
        assert_eq!(s2.withdrawn.len(), 1);
        let k = effective_keys(&s2).unwrap();
        assert_eq!(pgp::verify_inrelease(include_bytes!("fixtures/bookworm-InRelease"), &k, NOW, &s2.withdrawn), Err(PgpError::KeyWithdrawn));
        // revoked key: once recorded, a later bundle with the pre-revocation copy cannot restore it
        let rb = bundle("debian", 3, &[], include_bytes!("fixtures/revoked-key-after.asc"));
        let s3 = apply_bundle(&s2, &rb, &sign(&rb), &[pubk()]).unwrap();
        let fb = bundle("debian", 4, &[], include_bytes!("fixtures/revoked-key-before.asc"));
        let s4 = apply_bundle(&s3, &fb, &sign(&fb), &[pubk()]).unwrap();
        let k = effective_keys(&s4).unwrap();
        assert_eq!(pgp::verify_detached(include_bytes!("fixtures/revoked-Release"), include_bytes!("fixtures/revoked-Release.gpg"), &k, NOW, &[]), Err(PgpError::KeyRevoked));
    }
    #[test] fn verified_revocation_from_untrusted_source_is_applied() {
        let b = bundle("debian", 1, &[], include_bytes!("fixtures/revoked-key-before.asc"));
        let mut st = apply_bundle(&empty(), &b, &sign(&b), &[pubk()]).unwrap();
        assert!(pgp::verify_detached(include_bytes!("fixtures/revoked-Release"), include_bytes!("fixtures/revoked-Release.gpg"), &effective_keys(&st).unwrap(), NOW, &[]).is_ok());
        assert_eq!(apply_revocations(&mut st, include_bytes!("fixtures/revoked-key-after.asc")), 1);
        assert_eq!(apply_revocations(&mut st, include_bytes!("fixtures/revoked-key-after.asc")), 0);
        assert_eq!(pgp::verify_detached(include_bytes!("fixtures/revoked-Release"), include_bytes!("fixtures/revoked-Release.gpg"), &effective_keys(&st).unwrap(), NOW, &[]), Err(PgpError::KeyRevoked));
    }
    #[test] fn forged_revocation_or_unknown_key_changes_nothing() {
        let b = bundle("debian", 1, &[], include_bytes!("fixtures/revoked-key-before.asc"));
        let mut st = apply_bundle(&empty(), &b, &sign(&b), &[pubk()]).unwrap();
        // corrupt the revocation signature bytes (last packet of the dearmored keyring)
        let mut raw = pgp::dearmor(include_bytes!("fixtures/revoked-key-after.asc")).unwrap();
        let pk = pgp::packets(&raw).unwrap();
        let rev_end = { let (_, body) = pk.iter().find(|(t, b)| *t == 2 && b[1] == 0x20).unwrap(); body.as_ptr() as usize - raw.as_ptr() as usize + body.len() };
        raw[rev_end - 3] ^= 1;
        assert!(pgp::keyring(&raw).unwrap()[0].revoked);
        assert_eq!(apply_revocations(&mut st, &raw), 0);
        // a revocation for a key HKOS does not trust is ignored
        let mut empty_state = empty();
        assert_eq!(apply_revocations(&mut empty_state, include_bytes!("fixtures/revoked-key-after.asc")), 0);
        assert!(st.revoked.is_empty());
    }
    #[test] fn malformed_bundles_are_refused() {
        for b in [&b"HKOS-KEYRING-BUNDLE 1\ndistro: debian\nkeyring:\nx"[..], b"HKOS-KEYRING-BUNDLE 1\ndistro: fedora\nserial: 1\nkeyring:\nx",
                  b"HKOS-KEYRING-BUNDLE 2\ndistro: debian\nserial: 1\nkeyring:\nx", b"HKOS-KEYRING-BUNDLE 1\ndistro: debian\nserial: 1\nwithdrawn: abc\nkeyring:\nx",
                  b"HKOS-KEYRING-BUNDLE 1\ndistro: debian\nserial: 1\nkeyring:\n"] {
            assert_eq!(apply_bundle(&empty(), b, &sign(b), &[pubk()]), Err(KeyUpdateError::Malformed));
        }
        let junk = bundle("debian", 1, &[], b"not a key");
        assert!(matches!(apply_bundle(&empty(), &junk, &sign(&junk), &[pubk()]), Err(KeyUpdateError::Keyring(_))));
    }
    #[test] fn bundle_with_unsigned_key_is_refused() {
        // break the self-signature of the Ed25519 key: flip a byte inside its signature packet
        let mut raw = pgp::dearmor(ED12).unwrap();
        let pk = pgp::packets(&raw).unwrap();
        let (_, body) = pk.iter().find(|(t, _)| *t == 2).unwrap();
        let end = body.as_ptr() as usize - raw.as_ptr() as usize + body.len();
        raw[end - 3] ^= 1;
        let b = bundle("debian", 1, &[], &raw);
        assert_eq!(apply_bundle(&empty(), &b, &sign(&b), &[pubk()]), Err(KeyUpdateError::UnsignedKey));
    }
}
#[cfg(test)] mod deb {
    use super::debx::*;
    use super::hkdb::Kind;
    use std::vec::Vec;
    const DEB: &[u8] = include_bytes!("fixtures/hello-debian.deb");   // Debian hello 2.10-3, xz members
    const UBU: &[u8] = include_bytes!("fixtures/hello-ubuntu.deb");   // Ubuntu hello 2.10-3build1, zstd members
    fn hdr(name: &str, typ: u8, size: usize, mode: u32, link: &str) -> Vec<u8> {
        let mut h = std::vec![0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[100..108].copy_from_slice(std::format!("{:07o}\0", mode).as_bytes());
        h[124..136].copy_from_slice(std::format!("{:011o}\0", size).as_bytes());
        h[156] = typ; h[157..157 + link.len()].copy_from_slice(link.as_bytes());
        h[257..263].copy_from_slice(b"ustar\0"); h[263..265].copy_from_slice(b"00");
        for b in &mut h[148..156] { *b = b' '; }
        let s: u32 = h.iter().map(|&b| b as u32).sum();
        h[148..156].copy_from_slice(std::format!("{:06o}\0 ", s).as_bytes()); h
    }
    fn tar(es: &[(&str, u8, &[u8], u32, &str)]) -> Vec<u8> {
        let mut v = Vec::new();
        for (n, t, d, m, l) in es { v.extend(hdr(n, *t, d.len(), *m, l)); v.extend_from_slice(d); v.resize(v.len().div_ceil(512) * 512, 0); }
        v.extend(std::vec![0u8; 1024]); v
    }
    #[test] fn real_debian_xz_package_reads() {
        let d = read_deb(DEB, &DEFAULT_LIMITS).unwrap();
        assert_eq!(d.control.get("Package"), Some("hello"));
        assert_eq!(d.control.get("Version"), Some("2.10-3"));
        let bin = d.files.iter().find(|e| e.path == "usr/bin/hello").unwrap();
        assert_eq!(bin.kind, Kind::File);
        assert!(bin.data.starts_with(b"\x7fELF"));
    }
    #[test] fn real_ubuntu_zstd_package_reads() {
        let d = read_deb(UBU, &DEFAULT_LIMITS).unwrap();
        assert_eq!(d.control.get("Package"), Some("hello"));
        assert!(d.files.iter().any(|e| e.path == "usr/bin/hello" && e.data.starts_with(b"\x7fELF")));
    }
    #[test] fn corrupted_or_truncated_compressed_data_is_refused() {
        let m = super::hkpkg::deb_members(DEB).unwrap();
        let x = &DEB[m[2].offset..m[2].offset + m[2].size];
        let mut bad = x.to_vec(); bad[x.len() / 2] ^= 0x55;
        assert!(decompress("data.tar.xz", &bad, &DEFAULT_LIMITS).is_err());
        assert!(decompress("data.tar.xz", &x[..x.len() - 10], &DEFAULT_LIMITS).is_err());
        let mu = super::hkpkg::deb_members(UBU).unwrap();
        let z = &UBU[mu[2].offset..mu[2].offset + mu[2].size];
        assert!(decompress("data.tar.zst", &z[..z.len() / 2], &DEFAULT_LIMITS).is_err());
        assert_eq!(decompress("data.tar.lzma", z, &DEFAULT_LIMITS), Err(DebError::Unsupported("data.tar.lzma".into())));
    }
    #[test] fn decompression_bombs_stop_at_the_limit() {
        let small = Limits { max_unpacked: 4096, ..DEFAULT_LIMITS };
        assert_eq!(read_deb(DEB, &small).err(), Some(DebError::TooLarge));
        assert_eq!(read_deb(UBU, &small).err(), Some(DebError::TooLarge));
    }
    #[test] fn normal_tar_is_accepted() {
        let t = tar(&[("./", b'5', b"", 0o755, ""), ("./usr/", b'5', b"", 0o755, ""), ("./usr/bin/a", b'0', b"hi", 0o755, ""),
                      ("./usr/bin/b", b'2', b"", 0o777, "a"), ("./usr/bin/c", b'1', b"", 0o755, "./usr/bin/a")]);
        let e = tar_entries(&t, &DEFAULT_LIMITS).unwrap();
        assert_eq!(e.len(), 4);
        assert_eq!(e[3].data, b"hi");
    }
    #[test] fn path_traversal_is_refused() {
        for (n, t, l) in [("../etc/passwd", b'0', ""), ("/etc/passwd", b'0', ""), ("./usr/../../x", b'0', ""), ("./usr/x", b'2', "../../../etc"),
                          ("./home/.hkos/login", b'0', ""), ("./var/lib/hk/status", b'0', "")] {
            assert!(matches!(tar_entries(&tar(&[(n, t, b"x", 0o644, l)]), &DEFAULT_LIMITS), Err(DebError::UnsafeEntry(_))), "{}", n);
        }
    }
    #[test] fn writing_through_an_earlier_symlink_is_refused() {
        let t = tar(&[("./usr/lib", b'2', b"", 0o777, "/etc"), ("./usr/lib/evil", b'0', b"x", 0o644, "")]);
        assert!(matches!(tar_entries(&t, &DEFAULT_LIMITS), Err(DebError::UnsafeEntry(_))));
    }
    #[test] fn setuid_devices_bad_hardlinks_and_duplicates_are_refused() {
        let entries = tar_entries(&tar(&[("./usr/bin/su", b'0', b"x", 0o4755, "")]), &DEFAULT_LIMITS).unwrap();
        assert_eq!(entries[0].mode, 0o755);
        assert!(matches!(tar_entries(&tar(&[("./dev/sda", b'4', b"", 0o644, "")]), &DEFAULT_LIMITS), Err(DebError::Unsupported(_))));
        assert!(matches!(tar_entries(&tar(&[("./x", b'1', b"", 0o644, "/etc/shadow")]), &DEFAULT_LIMITS), Err(DebError::BadHardlink(_))));
        assert!(matches!(tar_entries(&tar(&[("./x", b'0', b"a", 0o644, ""), ("./x", b'0', b"b", 0o644, "")]), &DEFAULT_LIMITS), Err(DebError::Duplicate(_))));
    }
    #[test] fn malformed_tar_is_refused() {
        let mut t = tar(&[("./a", b'0', b"hello", 0o644, "")]);
        t[0] ^= 1; // checksum mismatch
        assert_eq!(tar_entries(&t, &DEFAULT_LIMITS), Err(DebError::Header));
        let t = tar(&[("./a", b'0', &[7u8; 2000], 0o644, "")]);
        assert_eq!(tar_entries(&t[..1024], &DEFAULT_LIMITS), Err(DebError::Truncated));
        assert_eq!(tar_entries(&t[..600], &DEFAULT_LIMITS), Err(DebError::Truncated));
        let many: Vec<(std::string::String, Vec<u8>)> = (0..5).map(|i| (std::format!("./f{}", i), Vec::new())).collect();
        let es: Vec<(&str, u8, &[u8], u32, &str)> = many.iter().map(|(n, d)| (n.as_str(), b'0', &d[..], 0o644, "")).collect();
        assert_eq!(tar_entries(&tar(&es), &Limits { max_entries: 3, ..DEFAULT_LIMITS }), Err(DebError::TooManyEntries));
    }
}

#[cfg(test)] mod gz {
    use super::debx::*;
    use std::vec::Vec;
    fn crc(d: &[u8]) -> u32 { let mut c = !0u32; for &b in d { c ^= b as u32; for _ in 0..8 { c = if c & 1 != 0 { (c >> 1) ^ 0xEDB88320 } else { c >> 1 }; } } !c }
    fn gz(d: &[u8], flg: u8, extra: &[u8]) -> Vec<u8> {
        let mut v = std::vec![0x1f, 0x8b, 8, flg, 0, 0, 0, 0, 0, 3];
        v.extend_from_slice(extra);
        if flg & 2 != 0 { let h = crc(&v) as u16; v.extend_from_slice(&h.to_le_bytes()); }
        v.extend(miniz_oxide::deflate::compress_to_vec(d, 6));
        v.extend_from_slice(&crc(d).to_le_bytes()); v.extend_from_slice(&(d.len() as u32).to_le_bytes()); v
    }
    #[test] fn real_old_debian_gzip_package_reads() {
        // hello 2.6-1 (Debian archive): control.tar.gz + data.tar.gz
        let d = read_deb(include_bytes!("fixtures/hello-gz.deb"), &DEFAULT_LIMITS).unwrap();
        assert_eq!(d.control.get("Package"), Some("hello"));
        assert_eq!(d.control.get("Version"), Some("2.6-1"));
        assert!(d.files.iter().any(|e| e.path == "usr/bin/hello" && e.data.len() > 1000));
    }
    #[test] fn gzip_round_trips_with_header_fields_and_multiple_members() {
        let msg = b"hello hk ".repeat(5000);
        assert_eq!(gunzip(&gz(&msg, 0, b""), 1 << 20).unwrap(), msg);
        let fl = gz(b"abc", 4 | 8 | 16 | 2, b"\x02\x00XYname\0comment\0");
        assert_eq!(gunzip(&fl, 100).unwrap(), b"abc");
        let mut two = gz(b"one", 0, b""); two.extend(gz(b"two", 0, b""));
        assert_eq!(gunzip(&two, 100).unwrap(), b"onetwo");
        assert_eq!(gunzip(&gz(b"", 0, b""), 100).unwrap(), b"");
    }
    #[test] fn gzip_size_limit_stops_bombs() {
        let bomb = gz(&std::vec![0u8; 8 << 20], 0, b"");
        assert!(bomb.len() < 20_000);
        assert_eq!(gunzip(&bomb, 1 << 20), Err(DebError::TooLarge));
        assert_eq!(gunzip(&gz(b"12345", 0, b""), 4), Err(DebError::TooLarge));
        assert_eq!(gunzip(&gz(b"12345", 0, b""), 5).unwrap(), b"12345");
    }
    #[test] fn malformed_gzip_is_refused_without_panic() {
        let good = gz(&b"payload ".repeat(400), 2, b"");
        let mut bad_magic = good.clone(); bad_magic[1] = 0; assert_eq!(gunzip(&bad_magic, 1 << 20), Err(DebError::Compression));
        let mut bad_method = good.clone(); bad_method[2] = 7; assert_eq!(gunzip(&bad_method, 1 << 20), Err(DebError::Compression));
        let mut reserved = good.clone(); reserved[3] |= 0x20; assert_eq!(gunzip(&reserved, 1 << 20), Err(DebError::Compression));
        let mut hcrc = good.clone(); hcrc[10] ^= 1; assert_eq!(gunzip(&hcrc, 1 << 20), Err(DebError::Compression));
        let n = good.len();
        let mut crc_bad = good.clone(); crc_bad[n - 8] ^= 1; assert_eq!(gunzip(&crc_bad, 1 << 20), Err(DebError::Compression));
        let mut len_bad = good.clone(); len_bad[n - 1] ^= 1; assert_eq!(gunzip(&len_bad, 1 << 20), Err(DebError::Compression));
        let mut garbage = good.clone(); garbage.extend_from_slice(b"junk-after"); assert!(gunzip(&garbage, 1 << 20).is_err());
        for cut in [0, 5, 11, 13, n / 2, n - 4, n - 1] { assert!(gunzip(&good[..cut], 1 << 20).is_err(), "cut {}", cut); }
        let mut flip = good.clone(); flip[14] ^= 0xff; assert!(gunzip(&flip, 1 << 20).is_err());
        assert_eq!(gunzip(b"\x1f\x8b\x08\x04\0\0\0\0\0\x03\xff\xff", 1 << 20), Err(DebError::Truncated));
        assert_eq!(gunzip(b"\x1f\x8b\x08\x08\0\0\0\0\0\x03noterminator", 1 << 20), Err(DebError::Truncated));
        let mut x: u32 = 12345;
        for len in 0..300 { let mut v = good[..12.min(n)].to_vec(); for _ in 0..len { x = x.wrapping_mul(1103515245).wrapping_add(12345); v.push((x >> 16) as u8); } let _ = gunzip(&v, 1 << 16); }
    }
}

#[cfg(test)] mod resolve {
    use super::{debpkg, hkpkg::*};
    use std::collections::BTreeMap;
    use std::string::String;
    use std::vec::Vec;
    fn idx_from(t: &str) -> Index { Index::for_arch(debpkg::parse_stanzas(t).unwrap(), "amd64") }
    fn real() -> Index { idx_from(include_str!("fixtures/bookworm-Packages-subset")) }
    /// Every Depends/Pre-Depends group of every planned package must be met by packages planned earlier
    /// (or by what they provide), except members of a dependency cycle.
    fn check_closure(idx_text: &str, order: &[(String, String)]) {
        let st = debpkg::parse_stanzas(idx_text).unwrap();
        let find = |n: &str, v: &str| st.iter().find(|s| s.get("Package") == Some(n) && s.get("Version") == Some(v)).unwrap();
        let mut have: Vec<(String, Option<String>)> = Vec::new();
        for (n, v) in order {
            let s = find(n, v);
            for f in ["Pre-Depends", "Depends"] { if let Some(x) = s.get(f) {
                for g in debpkg::parse_depends(x).unwrap() {
                    let ok = g.iter().any(|d| have.iter().any(|(hn, hv)| *hn == d.name && match (&d.constraint, hv) { (None, _) => true, (Some(c), Some(v)) => debpkg::satisfies(v, c), _ => false })
                        || order.iter().any(|(on, _)| *on == d.name));
                    assert!(ok, "{} {} not met: {:?}", n, f, g);
                }
            } }
            have.push((n.clone(), Some(v.clone())));
            if let Some(p) = s.get("Provides") { for d in debpkg::parse_depends(p).unwrap().into_iter().flatten() { have.push((d.name, d.constraint.map(|c| c.1))); } }
        }
    }
    #[test] fn real_bookworm_curl_resolves_with_dependencies_first() {
        let r = resolve(&real(), &["curl"], &BTreeMap::new()).unwrap();
        let pos = |n: &str| r.iter().position(|(x, _)| x == n).unwrap_or_else(|| panic!("{} missing", n));
        for n in ["libc6", "libcurl4", "libssl3", "zlib1g", "libnghttp2-14"] { assert!(pos(n) < pos("curl")); }
        assert_eq!(r.last().unwrap().0, "curl");
        assert!(pos("libc6") < pos("libcurl4"));
        check_closure(include_str!("fixtures/bookworm-Packages-subset"), &r);
        let mut names: Vec<&str> = r.iter().map(|(n, _)| n.as_str()).collect(); names.sort(); names.dedup();
        assert_eq!(names.len(), r.len(), "no package planned twice");
    }
    #[test] fn real_bookworm_git_python_ssh_and_mail_resolve_together() {
        let r = resolve(&real(), &["git", "python3", "openssh-client", "mailutils"], &BTreeMap::new()).unwrap();
        check_closure(include_str!("fixtures/bookworm-Packages-subset"), &r);
        for n in ["git", "python3", "openssh-client", "mailutils", "perl", "libpython3.11-stdlib"] { assert!(r.iter().any(|(x, _)| x == n), "{}", n); }
    }
    #[test] fn real_bookworm_plan_has_safe_archive_paths_sizes_and_hashes() {
        let p = plan(&real(), &["curl"], &Installed::default()).unwrap();
        let c = p.iter().find(|i| i.package == "curl").unwrap();
        assert!(c.filename.starts_with("pool/main/c/curl/curl_") && c.filename.ends_with("_amd64.deb"));
        assert!(c.size > 0 && c.sha256 != [0; 32]);
        assert!(p.iter().all(|i| safe_path(&i.filename)));
    }
    #[test] fn installed_dependencies_are_skipped_and_too_old_ones_upgraded() {
        let full = resolve(&real(), &["curl"], &BTreeMap::new()).unwrap();
        let libc = full.iter().find(|(n, _)| n == "libc6").unwrap().1.clone();
        let mut i = BTreeMap::new(); i.insert(String::from("libc6"), libc.clone());
        let r = resolve(&real(), &["curl"], &i).unwrap();
        assert!(!r.iter().any(|(n, _)| n == "libc6") && r.len() < full.len() && r.last().unwrap().0 == "curl");
        i.insert(String::from("libc6"), String::from("2.19-18"));
        assert!(resolve(&real(), &["curl"], &i).unwrap().iter().any(|(n, v)| n == "libc6" && *v == libc));
    }
    const SYN: &str = "Package: app\nVersion: 1\nArchitecture: amd64\nDepends: libfoo (>= 2) | libfoo-legacy, mta\nFilename: pool/a/app_1_amd64.deb\nSize: 10\nSHA256: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n\n\
Package: libfoo\nVersion: 3\nArchitecture: amd64\nDepends: libbar (>= 9)\n\n\
Package: libfoo\nVersion: 2\nArchitecture: amd64\n\n\
Package: libfoo\nVersion: 5\nArchitecture: arm64\n\n\
Package: libfoo-legacy\nVersion: 1\nArchitecture: amd64\n\n\
Package: postfix\nVersion: 3\nArchitecture: amd64\nProvides: mta\nConflicts: exim4\n\n\
Package: exim4\nVersion: 4\nArchitecture: amd64\nProvides: mta\n\n\
Package: needs-api\nVersion: 1\nArchitecture: all\nDepends: api (>= 2)\n\n\
Package: api-old\nVersion: 1\nArchitecture: amd64\nProvides: api (= 1)\n\n\
Package: api-new\nVersion: 1\nArchitecture: amd64\nProvides: api (= 2.5)\n\n\
Package: unversioned-api\nVersion: 1\nArchitecture: amd64\nProvides: api\n\n\
Package: breaker\nVersion: 1\nArchitecture: amd64\nBreaks: libfoo (<< 3)\n\n\
Package: pick-breaker\nVersion: 1\nArchitecture: amd64\nDepends: libfoo (<< 3), breaker\n\n\
Package: cyc-a\nVersion: 1\nArchitecture: amd64\nDepends: cyc-b\n\n\
Package: cyc-b\nVersion: 1\nArchitecture: amd64\nPre-Depends: cyc-a\n\n\
Package: nohash\nVersion: 1\nArchitecture: amd64\nFilename: ../../etc/x.deb\nSize: 1\nSHA256: 00\n";
    fn names(v: &[(String, String)]) -> Vec<&str> { v.iter().map(|(n, _)| n.as_str()).collect() }
    #[test] fn failed_newest_version_falls_back_to_older_one_and_other_arch_is_ignored() {
        let r = resolve(&idx_from(SYN), &["app"], &BTreeMap::new()).unwrap();
        assert_eq!(r[0], (String::from("libfoo"), String::from("2")));
        assert_eq!(names(&r), ["libfoo", "postfix", "app"]);
    }
    #[test] fn versioned_dependency_uses_matching_versioned_provider_only() {
        assert_eq!(names(&resolve(&idx_from(SYN), &["needs-api"], &BTreeMap::new()).unwrap()), ["api-new", "needs-api"]);
    }
    #[test] fn conflicts_and_breaks_are_refused_in_both_directions_or_avoided() {
        let mut i = BTreeMap::new(); i.insert(String::from("exim4"), String::from("4"));
        // exim4 already provides mta, so no MTA is added and postfix's conflict is never triggered
        assert_eq!(names(&resolve(&idx_from(SYN), &["app"], &i).unwrap()), ["libfoo"; 1].iter().copied().chain(["app"]).collect::<Vec<_>>().as_slice());
        let ins = Installed::from_stanzas(&debpkg::parse_stanzas("Package: exim4\nVersion: 4\nProvides: mta\n").unwrap()).unwrap();
        assert!(matches!(resolve_with(&idx_from(SYN), &["postfix"], &ins), Err(ResolveError::Conflict(_, _))));
        let ins = Installed::from_stanzas(&debpkg::parse_stanzas("Package: guard\nVersion: 1\nConflicts: postfix\n").unwrap()).unwrap();
        assert_eq!(resolve_with(&idx_from(SYN), &["postfix"], &ins), Err(ResolveError::Conflict(String::from("guard"), String::from("postfix"))));
        assert!(matches!(resolve(&idx_from(SYN), &["pick-breaker"], &BTreeMap::new()), Err(ResolveError::Conflict(_, _))));
    }
    #[test] fn dependency_cycles_terminate() {
        let r = resolve(&idx_from(SYN), &["cyc-a"], &BTreeMap::new()).unwrap();
        let mut n = names(&r); n.sort(); assert_eq!(n, ["cyc-a", "cyc-b"]);
    }
    #[test] fn missing_unsatisfiable_and_unsafe_plans_are_refused() {
        assert_eq!(resolve(&idx_from(SYN), &["nope"], &BTreeMap::new()), Err(ResolveError::NotFound(String::from("nope"))));
        assert!(matches!(resolve(&idx_from("Package: x\nVersion: 1\nArchitecture: amd64\nDepends: y (>= 2)\n"), &["x"], &BTreeMap::new()), Err(ResolveError::Unsatisfiable(_))));
        assert_eq!(plan(&idx_from(SYN), &["nohash"], &Installed::default()), Err(ResolveError::Malformed(String::from("nohash"))));
        assert!(matches!(plan(&idx_from(SYN), &["app"], &Installed::default()), Err(ResolveError::Malformed(_))));
    }
    #[test] fn pathological_alternatives_hit_the_work_budget_instead_of_hanging() {
        let mut t = String::new();
        for i in 0..40 { t += &std::format!("Package: p{i}\nVersion: 1\nArchitecture: amd64\nDepends: p{} | q{}\n\nPackage: q{i}\nVersion: 1\nArchitecture: amd64\nDepends: p{} | q{}\n\n", i + 1, i + 1, i + 1, i + 1); }
        t += "Package: p40\nVersion: 1\nArchitecture: amd64\nDepends: missing\n\nPackage: q40\nVersion: 1\nArchitecture: amd64\nDepends: missing\n";
        let r = resolve(&idx_from(&t), &["p0"], &BTreeMap::new());
        assert!(matches!(r, Err(ResolveError::TooComplex)), "{:?}", r);
    }
    #[test] #[ignore] fn full_bookworm_index_resolves_curl_git_python() {
        let t = std::fs::read_to_string("/tmp/Packages-bookworm").unwrap();
        let r = resolve(&idx_from(&t), &["curl", "git", "python3", "openssh-client", "mailutils"], &BTreeMap::new()).unwrap();
        check_closure(&t, &r);
        std::println!("{} packages", r.len());
    }
}

#[cfg(test)] mod linux_elf {
    use super::{debx::*, linux_abi::*};
    fn file(deb: &[u8], path: &str) -> std::vec::Vec<u8> { read_deb(deb, &DEFAULT_LIMITS).unwrap().files.into_iter().find(|e| e.path == path).unwrap().data }
    #[test] fn real_debian_and_ubuntu_hello_are_linux_pie_with_glibc_interpreter() {
        for deb in [&include_bytes!("fixtures/hello-debian.deb")[..], &include_bytes!("fixtures/hello-ubuntu.deb")[..]] {
            let img = parse(&file(deb, "usr/bin/hello")).unwrap();
            assert!(is_linux(&img)); assert_eq!(img.etype, ET_DYN);
            assert_eq!(img.interp.as_deref(), Some("/lib64/ld-linux-x86-64.so.2"));
            assert!(img.phdr_vaddr.is_some() && img.segs.len() >= 4);
            assert!(img.segs.iter().all(|s| s.flags & 3 != 3), "no writable+executable segment");
            let b = bias(&img, 0x5000_0000_0000, 0x80_0000_0000).unwrap();
            assert_eq!((b + img.lo) % 4096, 0);
        }
    }
    #[test] fn old_gzip_hello_is_linux_too() {
        let img = parse(&file(include_bytes!("fixtures/hello-gz.deb"), "usr/bin/hello")).unwrap();
        assert!(is_linux(&img));
    }
}

#[cfg(test)] mod release_policy {
    use super::hkpkg::*;
    #[test] fn real_debian_and_ubuntu_release_metadata_checks() {
        let deb = parse_release_meta(core::str::from_utf8(include_bytes!("fixtures/bookworm-Release")).unwrap()).unwrap();
        assert_eq!(deb.codename.as_deref(), Some("bookworm"));
        let d = deb.date.expect("bookworm Date");
        assert_eq!(check_release_meta(&deb, d + 60, Some(d), Some("bookworm"), Some("amd64")), Ok(()));
        assert_eq!(check_release_meta(&deb, d + 60, Some(d + 1), Some("bookworm"), Some("amd64")), Err(ReleasePolicyError::Rollback));
        assert_eq!(check_release_meta(&deb, d + 60, Some(d), Some("noble"), Some("amd64")), Err(ReleasePolicyError::WrongSuite));
        if let Some(vu) = deb.valid_until {
            assert_eq!(check_release_meta(&deb, vu + 1, Some(d), Some("bookworm"), Some("amd64")), Err(ReleasePolicyError::Expired));
        }

        let ubu = parse_release_meta(core::str::from_utf8(include_bytes!("fixtures/ubuntu-noble-Release")).unwrap()).unwrap();
        assert_eq!(ubu.codename.as_deref(), Some("noble"));
        let ud = ubu.date.expect("noble Date");
        assert_eq!(check_release_meta(&ubu, ud + 60, Some(ud), Some("noble"), Some("amd64")), Ok(()));
        assert_eq!(check_release_meta(&ubu, ud + 60, Some(ud), Some("noble"), Some("mips64el")), Err(ReleasePolicyError::UnsupportedArch));
    }
}

#[path = "../../../user/src/driver_pkg.rs"] pub mod driver_pkg;

// The shared package resolver's integrity tests use the kernel SHA-256 interface.
#[cfg(test)]
mod crypto {
    pub fn sha256(bytes: &[u8]) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        Sha256::digest(bytes).into()
    }
}
#[path = "../../../user/src/driver_catalog.rs"] pub mod driver_catalog;
#[path = "../../../user/src/driver_state.rs"] pub mod driver_state;
