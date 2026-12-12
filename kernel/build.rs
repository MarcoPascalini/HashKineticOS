// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
use std::{env, fs, path::PathBuf, fmt::Write};
fn main() {
    let dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    println!("cargo:rustc-link-arg-bins=-T{}", dir.join("linker.ld").display());
    println!("cargo:rerun-if-changed=linker.ld");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=HKOS_BUILD_ID");
    let id = env::var("HKOS_BUILD_ID").unwrap_or_else(|_| "untracked".into());
    assert!(id == "untracked" || (id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())), "invalid HKOS_BUILD_ID");
    println!("cargo:rustc-env=HKOS_BUILD_ID={id}");
    println!("cargo:rerun-if-env-changed=HKOS_SOURCE_SHA256");
    let source = env::var("HKOS_SOURCE_SHA256").unwrap_or_else(|_| "untracked".into());
    assert!(source == "untracked" || (source.len() == 64 && source.bytes().all(|b| b.is_ascii_hexdigit())), "invalid source fingerprint");
    println!("cargo:rustc-env=HKOS_SOURCE_SHA256={source}");
    // Generate one interrupt entry stub per vector plus an address table.
    let has_error = |v: u32| matches!(v, 8 | 10 | 11 | 12 | 13 | 14 | 17 | 21 | 29 | 30);
    let mut s = String::new();
    s.push_str(".section .text.hkos_isr, \"ax\"\n");
    for v in 0..256u32 {
        writeln!(s, ".global hkos_isr_{v}\nhkos_isr_{v}:").unwrap();
        if !has_error(v) { s.push_str("    push 0\n"); }
        writeln!(s, "    push {v}\n    jmp hkos_isr_common").unwrap();
    }
    s.push_str(".section .rodata.hkos_isr_table, \"a\"\n.balign 8\n.global hkos_isr_table\nhkos_isr_table:\n");
    for v in 0..256u32 { writeln!(s, "    .quad hkos_isr_{v}").unwrap(); }
    fs::write(PathBuf::from(env::var("OUT_DIR").unwrap()).join("isr.s"), s).unwrap();
    // Trusted update keys: kernel/update-keys/*.pub (one hex Ed25519 public key per file).
    // The test key is added only with the `update-test-key` feature (QEMU update tests).
    let mut keys = String::new();
    let mut dirs = vec![dir.join("update-keys")];
    if env::var_os("CARGO_FEATURE_UPDATE_TEST_KEY").is_some() { dirs.push(dir.join("update-keys/test")); }
    for d in dirs {
        println!("cargo:rerun-if-changed={}", d.display());
        if let Ok(rd) = fs::read_dir(&d) { let mut v: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "pub")).collect(); v.sort();
            for p in v { println!("cargo:rerun-if-changed={}", p.display()); keys.push_str(fs::read_to_string(&p).unwrap().trim()); keys.push('\n'); } }
    }
    fs::write(PathBuf::from(env::var("OUT_DIR").unwrap()).join("update_keys.txt"), keys).unwrap();
}
