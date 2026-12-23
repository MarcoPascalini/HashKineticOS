// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Builds the initramfs (ustar) from the user programs and system files.
//! Build order: user/ (cargo build) -> kernel/ -> this crate.
use std::{env, fs, path::PathBuf};

fn header(name: &str, size: usize, dir: bool) -> [u8; 512] { header_kind(name, size, dir, None) }
/// `link`: write a symbolic link entry (type '2') with this target.
fn header_kind(name: &str, size: usize, dir: bool, link: Option<&str>) -> [u8; 512] {
    let mut h = [0u8; 512];
    assert!(name.len() < 100, "initramfs name too long: {name}");
    h[..name.len()].copy_from_slice(name.as_bytes());
    h[100..108].copy_from_slice(if dir { b"0000755\0" } else { b"0000644\0" });
    h[108..116].copy_from_slice(b"0000000\0"); h[116..124].copy_from_slice(b"0000000\0");
    h[124..136].copy_from_slice(format!("{:011o}\0", size).as_bytes());
    h[136..148].copy_from_slice(b"00000000000\0"); h[148..156].fill(b' ');
    h[156] = if dir { b'5' } else if link.is_some() { b'2' } else { b'0' };
    if let Some(t) = link { assert!(t.len() < 100, "symlink target too long: {t}"); h[157..157 + t.len()].copy_from_slice(t.as_bytes()); }
    h[257..263].copy_from_slice(b"ustar\0"); h[263..265].copy_from_slice(b"00");
    let sum: usize = h.iter().map(|&b| b as usize).sum();
    h[148..156].copy_from_slice(format!("{:06o}\0 ", sum).as_bytes());
    h
}

fn main() {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let profile = env::var("HKOS_USER_PROFILE").unwrap_or_else(|_| "release".into());
    let user_dir = root.join("user/target/x86_64-unknown-none").join(&profile);
    let mut files: Vec<(String, Vec<u8>)> = vec![
        ("README.txt".into(), b"HashKineticOS boot filesystem\n".to_vec()),
        ("etc/motd".into(), b"Welcome to HashKineticOS. Type 'help' for commands.\n".to_vec()),
        ("etc/version".into(), format!("{}\n", include_str!("VERSION").trim()).into_bytes()),
    ];
    let programs = ["init", "sh", "hello", "threads", "ipc", "forktest", "gctest", "memtest", "m103", "m104", "safety", "fuzz", "crash", "aslr", "m102", "hk", "sudo", "su", "pipeproduce", "pipeverify", "groupchild", "posixstage", "krntest"];
    let mut missing = Vec::new();
    for p in programs {
        let path = user_dir.join(p);
        println!("cargo:rerun-if-changed={}", path.display());
        match fs::read(&path) { Ok(d) => files.push((format!("bin/{p}"), d)), Err(_) => missing.push(p) }
    }
    if !missing.is_empty() {
        panic!("user programs missing from {} ({:?}); build user/ first (cargo build --release --locked in user/)", user_dir.display(), missing);
    }
    // Build an independent static Linux ABI program, not an HKOS syscall binary.
    for source in ["offline/src/main.rs","offline/HELP.txt","offline/LICENSES.txt","offline/Cargo.lock","offline/Cargo.toml","VERSION"]{
        println!("cargo:rerun-if-changed={source}");
    }
    let out=root.join("offline/target");
    let status=std::process::Command::new(env::var_os("CARGO").unwrap())
        .current_dir(root.join("offline"))
        .env_remove("CARGO_ENCODED_RUSTFLAGS").env_remove("RUSTFLAGS")
        .args(["rustc","--locked","--release","--target","x86_64-unknown-none","--target-dir"]).arg(&out)
        .args(["--","-C","relocation-model=static","-C","link-arg=-no-pie","-C","link-arg=--image-base=0x400000"])
        .status().expect("offline tools build");
    assert!(status.success(),"offline tools compilation failed");
    let mut elf=fs::read(out.join("x86_64-unknown-none/release/hkos-offline")).unwrap();
    assert!(elf.starts_with(b"\x7fELF\x02\x01"));
    elf[7]=3; // ELFOSABI_LINUX
    files.push(("bin/offline".into(),elf));
    files.push(("etc/offline-licenses.txt".into(),fs::read(root.join("offline/LICENSES.txt")).unwrap()));
    files.push(("etc/offline.txt".into(),fs::read(root.join("offline/HELP.txt")).unwrap()));
    // Test-only: HKOS_LINUX_TEST_ROOT=<dir> adds an unpacked Linux tree (e.g. Debian libc6 + hello)
    // so QEMU can run real Linux programs. Never set for release builds (third-party licences).
    let mut dirs: Vec<String> = vec!["bin/".into(), "etc/".into()];
    let mut links: Vec<(String, String)> = Vec::new();
    println!("cargo:rerun-if-env-changed=HKOS_LINUX_TEST_ROOT");
    if let Ok(r) = env::var("HKOS_LINUX_TEST_ROOT") {
        fn walk(base: &std::path::Path, d: &std::path::Path, dirs: &mut Vec<String>, files: &mut Vec<(String, Vec<u8>)>, links: &mut Vec<(String, String)>) {
            let mut es: Vec<_> = fs::read_dir(d).unwrap().map(|e| e.unwrap().path()).collect(); es.sort();
            for e in es {
                let rel = e.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
                let m = fs::symlink_metadata(&e).unwrap();
                if m.file_type().is_symlink() { links.push((rel, fs::read_link(&e).unwrap().to_string_lossy().into_owned())); }
                else if m.is_dir() { dirs.push(format!("{rel}/")); walk(base, &e, dirs, files, links); } else { files.push((rel, fs::read(&e).unwrap())); }
            }
        }
        println!("cargo:rerun-if-changed={r}");
        let base = PathBuf::from(&r); walk(&base, &base, &mut dirs, &mut files, &mut links);
        println!("cargo:warning=initramfs includes Linux test root {r}");
    }
    let mut archive = Vec::new();
    for d in &dirs { archive.extend_from_slice(&header(d, 0, true)); }
    for (name, data) in &files {
        archive.extend_from_slice(&header(name, data.len(), false));
        archive.extend_from_slice(data);
        archive.resize(archive.len().div_ceil(512) * 512, 0);
    }
    for (name, target) in &links { archive.extend_from_slice(&header_kind(name, 0, false, Some(target))); }
    archive.resize(archive.len() + 1024, 0);
    // The UEFI loader allocates 32 MiB. Additional DVD data stays outside boot memory.
    let limit = 32;
    assert!(archive.len() < limit * 1024 * 1024, "initramfs exceeds the loader's {limit} MiB buffer");
    fs::write(PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("initramfs.tar"), &archive).unwrap();
    let staging = root.join("build");
    fs::create_dir_all(&staging).unwrap();
    fs::write(staging.join("initramfs.tar"), archive).unwrap();
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=HKOS_USER_PROFILE");
}
