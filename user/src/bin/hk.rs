// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! hk: the HKOS package manager. Installs and removes Debian 12 (bookworm, main, amd64) packages.
//! Trust chain: InRelease signed by the shipped Debian archive keys -> SHA256 of Packages.xz -> SHA256 + size of every .deb.
//! Maintainer scripts (preinst/postinst/...) are not run; hk says so for packages that have them.
#![no_std]
#![no_main]
use hkos_rt::*;
use hkos_rt::{debpkg, debx, hkdb, hkpkg, pgp, programs, tls};
use sha2::{Digest, Sha256};
entry!(main);

const MIRROR: &str = "https://deb.debian.org/debian";
const SUITE: &str = "bookworm";
const ARCH: &str = "amd64";
const INDEX_PATH: &str = "main/binary-amd64/Packages.xz";
const STATE: &str = "/var/lib/hk";
const LIST: &str = "/var/lib/hk/Packages";
const TIMEOUT: u64 = 120_000;
const MAX_INDEX: usize = 256 << 20;
const MAX_DEB: usize = 128 << 20;

fn usage() -> i32 {
    println!("hk - HKOS package manager (Debian 12 packages)\n  hk portable <executable> [companion files...]  install for this account or globally as root\n  hk driver missing | inventory | list | auto [directory|https://...] | install <path|https://...> | status <name> | rollback <name> | pin <name> | unpin <name> | config ...\n  hk restore           verify and restore saved packages\n  hk offline /directory <pkg...> [-y]  install from signed Bookworm media\n  hk update            download the signed package list\n  hk search <words>    find packages\n  hk show <package>    package details\n  hk get <pkg...> [-y] download and install with dependencies\n  hk remove <pkg...> [-y]  remove installed packages\n  hk download <pkg...> download verified packages only\n  hk plan <pkg...>     preview dependencies\n  hk list              installed packages\n  hk upgradable        list available upgrades\n  hk upgrade [-y]      upgrade installed packages\n  hk check             check installed file presence\n  hk verify-cache      verify cached archives against current index");
    2
}

fn portable(files: &[String]) -> Result<(), String> {
    let mut sources = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for file in files {
        let path = file.replace('\\', "/");
        let name = path.rsplit('/').next().unwrap_or("");
        if name.is_empty() || name.starts_with('.') || name.contains(':') || name.chars().any(char::is_control)
            || names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            return Err(format!("invalid or duplicate filename {}", name));
        }
        names.push(name.into());
        sources.push(path);
    }
    if !sources.is_empty() { appdeps::discover(&mut sources, &mut names)?; }
    let entry = names.first().ok_or("missing executable")?;
    let root = portable_root();
    mkdir_p(&root)?;
    let dir = format!("{}/{}", root, entry);
    let stage = format!("{}/.install-{}", root, getpid());
    mkdir(&stage).map_err(|e| format!("{} {}", stage, errname(e)))?;
    let mut copied = Vec::new();
    let mut created_dirs=Vec::<String>::new();
    let result = (|| {
        for (src, name) in sources.iter().zip(&names) {
            let mut parent=stage.clone();
            for component in name.split('/').take(name.matches('/').count()) {
                parent.push('/');
                parent.push_str(component);
                if !created_dirs.contains(&parent) {
                    mkdir(&parent).map_err(|e|format!("{} {}",parent,errname(e)))?;
                    created_dirs.push(parent.clone());
                }
            }
            let dst = format!("{}/{}", stage, name);
            copy_file_new(src, &dst).map_err(|e| format!("{} {}", src, errname(e)))?;
            copied.push(dst);
        }
        for (i, dst) in copied.iter().enumerate() {
            let executable = i == 0 || matches!(names[i].as_str(), "ld-linux-x86-64.so.2" | "ld-linux.so.2");
            chmod(dst, if executable { 0o755 } else { 0o644 })
                .map_err(|e| format!("chmod {}", errname(e)))?;
        }
        rename_file_new(&stage, &dir).map_err(|e| format!("{} {}", dir, errname(e)))?;
        println!("Installed {}/{}", dir, entry);
        Ok(())
    })();
    if result.is_err() {
        for file in copied { let _ = unlink_permanent(&file); }
        for dir in created_dirs.iter().rev() {let _=unlink_permanent(dir);}
        let _ = unlink_permanent(&stage);
    }
    result
}

fn main(args: &str) -> i32 {
    if let Some((verb, tail)) = args.split_once(char::is_whitespace) {
        if verb == "portable" || (verb == "install" && tail.contains(['/', '\\'])
            && !tail.trim_end_matches('"').ends_with(".deb")) {
            let Some(files) = operands(tail) else { return usage() };
            return match portable(&files) {
                Ok(()) => 0,
                Err(e) => { println!("hk portable failed: {}", e); 1 }
            };
        }
    }
    let a: Vec<&str> = args.split_whitespace().collect();
    let yes = a.iter().any(|x| *x == "-y" || *x == "--yes");
    let rest: Vec<&str> = a.iter().skip(1).copied().filter(|x| !x.starts_with('-')).collect();
    // The validated package-window protocol uses '-' for an empty search.
    let empty_search = matches!(a.as_slice(), ["ui-browse", _, "-", _]) && programs::command_ok(args);
    if !empty_search && a.iter().skip(1).any(|x| x.starts_with('-') && *x != "-y" && *x != "--yes") { return usage(); }
    let r = match a.first().copied() {
        Some("driver") if rest.as_slice()==["missing"] => driver_inventory().map(|s|print!("{}",s)),
        Some("driver") if rest.as_slice()==["inventory"] => driver_full_inventory().map(|s|print!("{}",s)),
        Some("driver") if rest.as_slice()==["list"] => driver_list(),
        Some("driver") if rest.as_slice()==["verify"] => driver_verify(),
        Some("driver") if rest.as_slice()==["boot-check"] => need_root().and_then(|_| locked(driver_boot_check)),
        Some("driver") if rest.first()==Some(&"confirm") && rest.len()<=2 => need_root().and_then(|_| locked(|| driver_confirm(rest.get(1).copied()))),
        Some("driver") if rest.as_slice()==["watch"] => driver_watch(),
        Some("driver") if rest.as_slice()==["ui-status"] && programs::command_ok(args) => driver_ui_status(),
        Some("driver") if rest.as_slice()==["ui-auto"] && programs::command_ok(args) => driver_ui_auto(),
        Some("driver") if rest.len()==2 && matches!(rest[0], "ui-rollback"|"ui-pin"|"ui-unpin"|"ui-quarantine"|"ui-unquarantine") && programs::command_ok(args) => driver_ui_action(rest[0], rest[1]),
        Some("driver") if rest.first()==Some(&"auto") && rest.len()<=2 => {
            let cfg = load_driver_config().unwrap_or_default();
            resolve_driver_repo(rest.get(1).copied(), &cfg).and_then(|opt| match opt {
                Some(base) => driver_inventory().and_then(|s| auto_scan(&base, &s, false)),
                None => Err("configure HKOS_DRIVER_REPOSITORY, run 'hk driver config repo <dir|https://...>', or supply a source".into()),
            })
        },
        Some("driver") if rest.first()==Some(&"config") => driver_config_cmd(&rest[1..]),
        Some("driver") => driver(&rest),
        Some("restore") if rest.is_empty() => locked(restore_packages),
        Some("offline") if rest.len() >= 2 && rest[0].starts_with('/') => locked(|| {
            let dir = rest[0].trim_end_matches('/');
            if dir == STATE || dir == state_dir() { return Err("select a media directory outside hk state".into()); }
            let (st, proof) = offline_index(dir, false)?;
            install_from(st, &rest[1..], yes, None, Some(dir), Some(proof))
        }),
        Some("offline-zip") if !rest.is_empty() && rest[0].starts_with('/') => locked(|| {
            let zip_path = rest[0];
            let out_dir = "/tmp/dvd-media";
            let entries = zip_entries(zip_path)?;
            if let Some(selected) = dvd_selection(&entries, &rest[1..])? {
                println!("DVD selected {} pinned packages", selected.len());
                let extracted = extract_dvd_set(zip_path, entries, out_dir, &selected)?;
                return install_raw_debs(&extracted, &rest[1..], &selected);
            }
            let extracted = extract_zip_to_dir(zip_path, entries, out_dir, &[])?;
            if rest.len() >= 2 && extracted.iter().any(|path| path == &format!("{}/InRelease",out_dir)) {
                let (st, proof) = offline_index(out_dir, false)?;
                install_from(st, &rest[1..], yes, None, Some(out_dir), Some(proof))
            } else {
                install_raw_debs(&extracted, &rest[1..], &[])
            }
        }),
        Some("update") if rest.is_empty() => locked(update),
        Some("ui-browse") | Some("ui-plan") | Some("ui-apply") if programs::command_ok(args) => ui_command(&a),
        Some("search") if !rest.is_empty() => search(&rest),
        Some("show") if rest.len() == 1 => show(rest[0]),
        Some("get") | Some("install") if !rest.is_empty() => locked(|| get(&rest, yes, None)),
        Some("remove") | Some("uninstall") if !rest.is_empty() => locked(|| remove(&rest, yes, None)),
        Some("download") if !rest.is_empty() => locked(|| download(&rest)),
        Some("plan") if !rest.is_empty() => preview(&rest),
        Some("list") if rest.is_empty() => list(),
        Some("upgradable") if rest.is_empty() => upgrades().map(|_| ()),
        Some("upgrade") if rest.is_empty() => locked(|| { ensure_index()?; let names=upgrades()?; let refs: Vec<&str>=names.iter().map(|n| n.as_str()).collect(); if refs.is_empty() { Ok(()) } else { get(&refs,yes,None) } }),
        Some("check") if rest.is_empty() => check_installed(),
        Some("verify-cache") if rest.is_empty() => locked(verify_cache),
        _ => return usage(),
    };
    match r { Ok(()) => 0, Err(e) => { println!("hk: {}", e); 1 } }
}

fn keys() -> Result<Vec<pgp::Key>, String> {
    let mut k = pgp::keyring(include_bytes!("../../keys/archive-key-12.asc")).map_err(|e| format!("built-in keys: {:?}", e))?;
    k.extend(pgp::keyring(include_bytes!("../../keys/release-12.asc")).map_err(|e| format!("built-in keys: {:?}", e))?);
    Ok(k)
}
fn sha256(b: &[u8]) -> [u8; 32] { let d = Sha256::digest(b); let mut o = [0; 32]; o.copy_from_slice(&d); o }
fn fetch(url: &str, max: usize) -> Result<Vec<u8>, String> {
    let filename = url.rsplit('/').next().unwrap_or(url);
    println!("Downloading {}", filename);
    let mut attempt = 0;
    let r = loop {
        attempt += 1;
        let start = sysinfo().uptime_ms;
        let mut last = start;
        let mut previous = 0usize;
        let mut shown = false;
        let mut previous_width = 0usize;
        let mut smoothed = 0u64;
        let result = tls::get_progress(url, max, TIMEOUT, Family::Any, |bytes, total| {
            let now = sysinfo().uptime_ms;
            let dt = now.saturating_sub(last);
            if dt < 250 { return; }
            let speed = (bytes.saturating_sub(previous) as u64).saturating_mul(1000) / dt.max(1);
            smoothed = if smoothed == 0 { speed } else { smoothed.saturating_mul(3).saturating_add(speed) / 4 };
            let line = if let Some(total) = total.filter(|n| *n > 0) {
                let pct = (bytes.saturating_mul(100) / total).min(100);
                let fill = pct / 5;
                let eta = if smoothed > 0 { format!("{}s", (total.saturating_sub(bytes) as u64).div_ceil(smoothed)) } else { "--".into() };
                format!("[{}{}] {:3}% {} KiB  {} KiB/s ETA {}", "#".repeat(fill), "-".repeat(20-fill), pct, bytes/1024, speed/1024, eta)
            } else { format!("Received {} KiB  {} KiB/s (total unknown)", bytes/1024, speed/1024) };
            let width = line.len();
            print!("\r{}{}", line, " ".repeat(previous_width.saturating_sub(width)));
            previous_width = width;
            shown = true; last = now; previous = bytes;
        });
        if let Ok(ref response) = result {
            if response.status == 200 {
                let elapsed = sysinfo().uptime_ms.saturating_sub(start);
                let speed = (response.body.len() as u64).saturating_mul(1000) / elapsed.max(1);
                let line = format!("[####################] 100% {} KiB  {} KiB/s ETA 0s", response.body.len()/1024, speed/1024);
                println!("\r{}{}", line, " ".repeat(previous_width.saturating_sub(line.len())));
                println!("Received {} ({} bytes) in {} ms", filename, response.body.len(), elapsed);
            } else if shown { println!(""); }
        } else if shown { println!(""); }
        match result {
            Ok(r) if attempt < 3 && matches!(r.status, 408 | 502 | 503 | 504) => {
                println!("HTTP {} for {}. Retrying ({}/3)...", r.status, filename, attempt + 1);
                drop(r);
                sleep_ms(500 << (attempt - 1));
            }
            Ok(r) => break r,
            Err(e) if attempt < 3 && (e.contains("timed out") || e.starts_with("TCP connect to ") || e.contains("receive failed") || e.contains("send failed") || e.contains("download incomplete")) => {
                println!("Download attempt {}/3 failed: {}. Retrying...", attempt, e);
                sleep_ms(500 << (attempt-1));
            }
            Err(e) if e.starts_with("DNS lookup failed") => return Err(format!("{} after {} attempt(s). Check My Network, run ipconfig and nslookup on the repository host, then retry. Verified cached packages are retained.",e,attempt)),
            Err(e) => return Err(format!("download failed ({}, attempt {}): {}", url, attempt, e)),
        }
    };
    if r.status != 200 { return Err(format!("download failed ({}): HTTP {}", url, r.status)); }
    Ok(r.body)
}
fn mkdir_p(path: &str) -> Result<(), String> {
    let mut cur = String::new();
    for c in path.split('/').filter(|c| !c.is_empty()) {
        cur.push('/'); cur.push_str(c);
        // An existing ancestor may be searchable but its parent read-only.
        if stat(&cur).is_ok_and(|info| info.contains("kind=directory")) { continue; }
        match mkdir(&cur) {
            Ok(_) | Err(-17) => {},
            Err(e) => return Err(format!("create directory {}: {} (errno {})", cur, errname(e), e)),
        }
        match stat(&cur) {
            Ok(info) if info.contains("kind=directory") => {},
            Ok(_) => return Err(format!("not a directory: {}", cur)),
            Err(e) => return Err(format!("inspect directory {}: {} (errno {})", cur, errname(e), e)),
        }
    }
    Ok(())
}
fn write_all(path: &str, data: &[u8]) -> Result<(), i64> {
    let h = open(path, O_WRITE | O_CREATE | O_TRUNC)?;
    let mut off = 0;
    while off < data.len() { let n = write(h, &data[off..(off + (512 << 10)).min(data.len())]); match n { Ok(0) | Err(_) => { let _ = close(h); return Err(n.err().unwrap_or(-5)); } Ok(n) if n as usize <= (data.len() - off).min(512 << 10) => off += n as usize, Ok(_) => { let _ = close(h); return Err(-5); } } }
    close(h)?; Ok(())
}
fn read_big(path: &str) -> Result<Vec<u8>, i64> { read_bounded(path,MAX_INDEX) }
fn read_bounded(path: &str,limit:usize) -> Result<Vec<u8>, i64> {
    let h = open(path, 0)?;
    let result = (|| { let mut out = Vec::new(); let mut b = vec![0u8; 1 << 20];
        loop { let n = read(h, &mut b)?; if n == 0 { break; }
            if n > b.len() || out.len().saturating_add(n) > limit { return Err(-27); }
            out.extend_from_slice(&b[..n]); }
        Ok(out) })();
    let _ = close(h); result
}
fn is_root() -> bool { getuid() == 0 }
fn state_dir() -> String {
    let p = root_prefix();
    if p.is_empty() { String::from(STATE) } else { format!("{}{}", p, STATE) }
}
fn list_path() -> String { format!("{}/Packages", state_dir()) }
fn status_path() -> String { format!("{}/status", state_dir()) }
fn cache_dir() -> String { format!("{}/cache", state_dir()) }
fn lock_dir() -> String { format!("{}/lock", state_dir()) }
fn online_proof_path() -> String { format!("{}/online-proof", state_dir()) }
fn resource_image_path() -> String { format!("{}/resources.img", state_dir()) }
fn restore_list_path() -> String { format!("{}/receipts", state_dir()) }
fn pkg_full_path(rel: &str) -> String {
    let p = root_prefix();
    if p.is_empty() { format!("/{}", rel) } else { format!("{}/{}", p, rel) }
}
fn ensure_state_dir() -> Result<(), String> {
    let dir = state_dir();
    let mut cur = String::new();
    for component in dir.split('/').filter(|c| !c.is_empty()) {
        cur.push('/'); cur.push_str(component);
        if let Err(e) = mkdir(&cur) {
            if e != -17 { return Err(format!("create package directory {}: {} (errno {})", cur, errname(e), e)); }
        }
    }
    Ok(())
}
fn need_root() -> Result<(), String> {
    if !is_root() { return Err(String::from("administrator account required")); }
    ensure_state_dir()
}
struct Lock(String);
impl Drop for Lock { fn drop(&mut self) { let _ = unlink_permanent(&format!("{}/install-payload", self.0)); let _ = unlink_permanent(&self.0); } }
fn locked(f: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    ensure_state_dir()?;
    let lk = lock_dir();
    // Background device discovery may be publishing a signed package.
    // Wait only on contention. Never remove another process's lock.
    let mut retries = 50;
    loop {
        match mkdir(&lk) {
            Ok(_) => break,
            Err(-17) if retries > 0 => {
                retries -= 1;
                sleep_ms(100);
            }
            Err(e) => return Err(format!("cannot acquire package lock ({}); another hk operation may be running", errname(e))),
        }
    }
    let _guard = Lock(lk);
    match sync() { Ok(_) => {}, Err(-19) => println!("Live RAM mode: changes will be lost on reboot."), Err(e) => return Err(format!("storage preflight: {} (errno {})", errname(e), e)), }
    f()
}
// ENODEV means there is no mounted persistent volume. RAM writes remain valid.
// Do not suppress real disk errors or claim durability in a live session.
fn package_sync() -> Result<u64, i64> {
    match sync() { Err(-19) => Ok(0), other => other }
}
fn atomic_write(path: &str, data: &[u8]) -> Result<(), String> {
    let tmp = format!("{}.new", path);
    if let Err(e) = write_all(&tmp, data) { let _ = unlink_permanent(&tmp); return Err(format!("write {}: {} (errno {})", tmp, errname(e), e)); }
    if let Err(e) = package_sync() { let _ = unlink_permanent(&tmp); return Err(format!("sync {}: {} (errno {}); previous index retained; check persistent storage and free space", tmp, errname(e), e)); }
    if let Err(e) = rename_file(&tmp, path) { let _ = unlink_permanent(&tmp); return Err(format!("publish {}: {} (errno {})", path, errname(e), e)); }
    package_sync().map_err(|e| format!("post-publication sync {}: {} (errno {}); durability not confirmed", path, errname(e), e))?; Ok(())
}
fn load_db() -> Result<hkdb::Db, String> {
    let st_path = status_path();
    match read_big(&st_path) { Ok(b) => hkdb::Db::parse(core::str::from_utf8(&b).map_err(|_| String::from("invalid status encoding"))?).map_err(|_| format!("package database is damaged ({})", st_path)), Err(-2) => Ok(hkdb::Db::default()), Err(e) => Err(format!("cannot read package database: {}", errname(e))) }
}
fn save_db(db: &hkdb::Db) -> Result<(), String> {
    if match sync() { Ok(_) => true, Err(-19) => false, Err(e) => return Err(format!("resource sync: {}",errname(e))) } {
        // Publish the manifest and its bytes together. Do not retain directory
        // ownership across boots, since another package can share a parent.
        let mut resources = db.clone();
        resources.pkgs.retain(|_, p| {
            p.files.retain(|f| !f.ends_with('/'));
            let eligible = !p.files.is_empty() && p.files.iter().all(|f| hkdb::resource_path(f))
                && p.depends.is_empty();

            eligible
        });
        let manifest = resources.serialize();
        let mut image = (manifest.len() as u32).to_le_bytes().to_vec();
        image.extend_from_slice(manifest.as_bytes());
        for p in resources.pkgs.values() {
            for f in &p.files {
                let path = pkg_full_path(f);
                let info = stat(&path).map_err(|e| format!("{}: {}", path, errname(e)))?;
                let mode = info.split_whitespace().find_map(|x| x.strip_prefix("mode="))
                    .and_then(|v| u16::from_str_radix(v,8).ok()).ok_or("missing resource permissions")?;
                let link = mode & 0o100000 != 0;
                let data = read_bounded(&path, hkdb::RESOURCE_LIMIT.saturating_sub(image.len()+5))
                    .map_err(|e| format!("snapshot {}: {}", path, errname(e)))?;
                image.push(link as u8);
                image.extend_from_slice(&(data.len() as u32).to_le_bytes());
                image.extend_from_slice(&data);
            }
        }
        if !manifest.is_empty() && hkdb::decode_resources(&image).is_none() {
            return Err("unsupported resource image, previous snapshot retained".into());
        }
        atomic_write(&resource_image_path(), &image)?;
    }
    atomic_write(&status_path(), db.serialize().as_bytes())
}
fn load_index() -> Result<Vec<debpkg::Stanza>, String> {
    let lp = list_path();
    let b = match read_big(&lp) {
        Ok(b) => b,
        Err(-2) if !is_root() => read_big(LIST).map_err(|e| if e == -2 { String::from("no package list yet: run 'hk update' first") } else { format!("read package index: {} (errno {})", errname(e), e) })?,
        Err(-2) => return Err(String::from("no package list yet: run 'hk update' first")),
        Err(e) => return Err(format!("read package index: {} (errno {})", errname(e), e)),
    };
    debpkg::parse_stanzas(&String::from_utf8_lossy(&b)).ok_or_else(|| String::from("saved package list is damaged: run 'hk update'"))
}

fn update() -> Result<(), String> {
    ensure_state_dir()?;
    println!("Checking persistent storage before downloading...");
    match sync() {
        Ok(_) => {},
        Err(-19) => {
            let free_mib = sysinfo().free_pages / 256;
            println!("Live RAM session: package changes are temporary ({} MiB free RAM).", free_mib);
            if free_mib < 768 { return Err(String::from("insufficient free RAM for package index; increase VM memory or attach writable storage")); }
        },
        Err(e) => return Err(format!("storage preflight: {} (errno {})", errname(e), e)),
    }
    let now = time_unix().map_err(|_| String::from("clock unavailable"))?;
    println!("Getting {} {} signed release file...", MIRROR, SUITE);
    let raw = fetch(&format!("{}/dists/{}/InRelease", MIRROR, SUITE), 2 << 20)?;
    let text = pgp::verify_inrelease(&raw, &keys()?, now, &[]).map_err(|e| format!("release signature check failed: {:?} - nothing changed", e))?;
    let entry = hkpkg::release_sha256(&text).and_then(|v| v.into_iter().find(|e| e.path == INDEX_PATH)).ok_or_else(|| String::from("signed release lists no package index for amd64"))?;
    println!("Signature OK. Downloading package list ({} KiB)...", entry.size / 1024);
    let xz = fetch(&format!("{}/dists/{}/{}", MIRROR, SUITE, INDEX_PATH), bounded_size(entry.size, MAX_INDEX)?)?;
    if !hkpkg::check_download(&entry, xz.len() as u64, &sha256(&xz)) { return Err(String::from("package list does not match the signed checksum - nothing changed")); }
    let plain = debx::decompress(INDEX_PATH, &xz, &debx::DEFAULT_LIMITS).map_err(|e| format!("package list unpack failed: {:?}", e))?;
    let proof = pack_proof(&raw, &xz, 1);
    drop(xz);
    let text = core::str::from_utf8(&plain).map_err(|_| String::from("repository index is not valid UTF-8"))?;
    let trimmed = hkpkg::trim_index(text);
    drop(plain);
    let n = trimmed.matches("\nPackage: ").count() + trimmed.starts_with("Package: ") as usize;
    if n == 0 || debpkg::parse_stanzas(&trimmed).is_none() { return Err(String::from("invalid repository index")); }
    atomic_write(&online_proof_path(), &proof)?;
    atomic_write(&list_path(), trimmed.as_bytes())?;
    println!("{} packages available.", n);
    Ok(())
}

fn first_line(s: &debpkg::Stanza) -> &str { s.get("Description").unwrap_or("").lines().next().unwrap_or("") }
fn search(words: &[&str]) -> Result<(), String> {
    let st = load_index()?; let db = load_db()?;
    let mut shown = 0;
    let w: Vec<String> = words.iter().map(|x| x.to_ascii_lowercase()).collect();
    for s in &st {
        let name = s.get("Package").unwrap_or(""); let d = first_line(s);
        let hay = format!("{} {}", name, d).to_ascii_lowercase();
        if w.iter().all(|x| hay.contains(x.as_str())) {
            if shown < 50 { println!("{}{} {} - {}", name, if db.pkgs.contains_key(name) { " [installed]" } else { "" }, s.get("Version").unwrap_or(""), d); }
            shown += 1;
        }
    }
    if shown > 50 { println!("... {} more; add words to narrow the search", shown - 50); }
    if shown == 0 { println!("No packages match."); }
    Ok(())
}
fn show(name: &str) -> Result<(), String> {
    let st = load_index()?;
    let s = st.iter().filter(|s| s.get("Package") == Some(name)).max_by(|a, b| debpkg::compare(a.get("Version").unwrap_or("0"), b.get("Version").unwrap_or("0")).unwrap_or(core::cmp::Ordering::Equal)).ok_or_else(|| format!("no package named '{}'", name))?;
    for (k, v) in &s.fields { if k != "SHA256" { println!("{}: {}", k, v); } }
    Ok(())
}
fn list() -> Result<(), String> {
    let db = load_db()?;
    if db.pkgs.is_empty() { println!("No packages installed with hk."); }
    for p in db.pkgs.values() { println!("{} {} ({} files)", p.name, p.version, p.files.iter().filter(|f| !f.ends_with('/')).count()); }
    Ok(())
}
fn upgrades() -> Result<Vec<String>, String> {
    let st=load_index()?; let db=load_db()?; let mut names=Vec::new();
    for p in db.pkgs.values() {
        let best=st.iter().filter(|s| s.get("Package")==Some(p.name.as_str()) && matches!(s.get("Architecture"),Some("amd64" | "all")))
            .filter_map(|s| s.get("Version"))
            .max_by(|a,b| debpkg::compare(a,b).unwrap_or(core::cmp::Ordering::Equal));
        if let Some(v)=best { if debpkg::compare(v,&p.version)==Some(core::cmp::Ordering::Greater) {
            println!("{} {} -> {}",p.name,p.version,v); names.push(p.name.clone());
        } }
    }
    println!("{} package(s) upgradable",names.len()); Ok(names)
}
fn check_installed() -> Result<(), String> {
    let db=load_db()?; let mut errors=0usize;
    for p in db.pkgs.values() { for f in &p.files {
        let path=pkg_full_path(f.trim_end_matches('/'));
        if let Err(e)=stat(&path) { println!("{}: {} ({})",p.name,path,errname(e)); errors+=1; }
    } }
    if errors!=0 { return Err(format!("{} installed paths unavailable",errors)); }
    println!("All recorded paths accessible (presence check only)."); Ok(())
}
fn confirm(yes: bool) -> bool {
    if yes { return true; }
    print!("Continue? [Y/n] ");
    let l = read_line(); let l = l.trim(); l.is_empty() || l.eq_ignore_ascii_case("y") || l.eq_ignore_ascii_case("yes")
}

fn bounded_size(size: u64, max: usize) -> Result<usize, String> {
    if size == 0 || size >= max as u64 { return Err(format!("download size {} exceeds supported limit {}", size, max)); }
    Ok(size as usize + 1)
}
fn ensure_index() -> Result<(), String> {
    let lp = list_path();
    match stat(&lp) { Ok(_) => Ok(()), Err(-2) if !is_root() && stat(LIST).is_ok() => Ok(()), Err(-2) => update(), Err(e) => Err(format!("package index: {}", errname(e))) }
}
// The manifest selects packages. Trust comes only from Debian's signed index.
// Content-addressed files stay inert until both the archive and its metadata pass.
struct Receipt { name: String, hash: String, proof: String }
fn pack_proof(release: &[u8], index: &[u8], codec: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(5+release.len()+index.len());
    out.push(codec);
    out.extend_from_slice(&(release.len() as u32).to_le_bytes());
    out.extend_from_slice(release);
    out.extend_from_slice(index);
    out
}
fn read_receipts() -> Result<Vec<Receipt>, String> {
    let bytes = match read_bounded(&restore_list_path(), 1<<20) {
        Ok(b) => b, Err(-2) => return Ok(Vec::new()), Err(e) => return Err(format!("read restore list: {}",errname(e)))
    };
    let mut out = Vec::<Receipt>::new();
    for line in core::str::from_utf8(&bytes).map_err(|_| "invalid restore list")?.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        let [name, hash, proof] = fields.as_slice() else { return Err("invalid restore entry".into()) };
        if !programs::name_ok(name) || !hkdb::digest_id(hash) || !hkdb::digest_id(proof) ||
            out.iter().any(|r| r.name == *name) { return Err("invalid restore entry".into()); }
        out.push(Receipt { name:String::from(*name),hash:String::from(*hash),proof:String::from(*proof) });
    }
    Ok(out)
}
fn store_blob(kind: &str, hash: &str, bytes: &[u8]) -> Result<(),String> {
    let path = format!("{}/{}-{}",state_dir(),kind,hash);
    if read_bounded(&path,bytes.len()).is_ok_and(|b| b==bytes) { return Ok(()); }
    atomic_write(&path,bytes)
}
fn publish_receipts(entries: &[Receipt]) -> Result<(),String> {
    let old = read_receipts()?;
    if old.is_empty() && entries.is_empty() { return Ok(()); }
    let mut out=String::new();
    for r in entries { out.push_str(&format!("{} {} {}\n",r.name,r.hash,r.proof)); }
    if out.len()>1<<20 {return Err("restore list too large".into());}
    atomic_write(&restore_list_path(),out.as_bytes())?;
    for r in old {
        if !entries.iter().any(|e|e.hash==r.hash) {let _=unlink_permanent(&format!("{}/deb-{}",state_dir(),r.hash));}
        if !entries.iter().any(|e|e.proof==r.proof) {let _=unlink_permanent(&format!("{}/proof-{}",state_dir(),r.proof));}
    }
    Ok(())
}
fn restore_packages() -> Result<(),String> {
    let entries=read_receipts()?;
    if entries.is_empty() { return Ok(()); }
    let mut proofs:Vec<_>=entries.iter().map(|r|r.proof.as_str()).collect();
    proofs.sort_unstable(); proofs.dedup();
    let mut st=Vec::new();
    for id in proofs {
        let bytes=read_bounded(&format!("{}/proof-{}",state_dir(),id),258<<20).map_err(|_|"missing saved signed index")?;
        if bytes.len()<5 || programs::hex_bytes(&sha256(&bytes))!=id {return Err("damaged repository evidence".into());}
        let path=match bytes[0] {0=>"main/binary-amd64/Packages.gz",1=>INDEX_PATH,_=>return Err("unknown index encoding".into())};
        let len=u32::from_le_bytes(bytes[1..5].try_into().unwrap()) as usize;
        if len>2<<20 || len+5>bytes.len() {return Err("invalid release length".into());}
        let signed=pgp::verify_inrelease(&bytes[5..5+len],&keys()?,time_unix().map_err(|_|"clock unavailable")?,&[])
            .map_err(|e|format!("saved release signature: {:?}",e))?;
        if !signed.lines().any(|l|l.trim_end()=="Codename: bookworm"){return Err("wrong saved release".into());}
        let index=&bytes[5+len..];
        let entry=hkpkg::release_sha256(&signed).and_then(|v|v.into_iter().find(|e|e.path==path)).ok_or("missing signed index")?;
        if !hkpkg::check_download(&entry,index.len() as u64,&sha256(index)){return Err("saved index checksum mismatch".into());}
        let plain=debx::decompress(path,index,&debx::Limits{max_unpacked:MAX_INDEX,..debx::DEFAULT_LIMITS})
            .map_err(|e|format!("saved package index: {:?}",e))?;
        drop(bytes);
        let mut wanted:Vec<_>=entries.iter().filter(|r|r.proof==id).collect();
        wanted.sort_unstable_by_key(|r|r.name.as_str());
        for stanza in core::str::from_utf8(&plain).map_err(|_|"invalid index")?.split("\n\n") {
            let Some(name)=stanza.lines().next().and_then(|s|s.strip_prefix("Package: ")) else {continue};
            let Ok(i)=wanted.binary_search_by(|r|r.name.as_str().cmp(name)) else {continue};
            if stanza.lines().any(|l| l.strip_prefix("SHA256: ")==Some(wanted[i].hash.as_str())) {
                st.extend(debpkg::parse_stanzas(&hkpkg::trim_index(stanza)).ok_or("invalid package stanza")?);
            }
        }
    }
    if st.len()!=entries.len(){return Err("saved package missing from signed index".into());}
    let names:Vec<_>=entries.iter().map(|r|r.name.as_str()).collect();
    let sd = state_dir();
    install_from(st,&names,true,None,Some(&sd),None)
}

// A flat removable-media directory. Only signed stanzas feed the resolver.
// Never publish a partial media catalog as the online package list.
fn read_exact_fd(fd: u64, dst: &mut [u8]) -> Result<bool, String> {
    let mut off = 0usize;
    while off < dst.len() {
        let n = read(fd, &mut dst[off..]).map_err(|e| errname(e).to_string())?;
        if n == 0 { return Ok(off == dst.len()); }
        off += n;
    }
    Ok(true)
}

type DvdPin = (&'static str, &'static str);

// Signed repositories and unrelated local packages use their own metadata.
fn dvd_selection(entries: &[ZipEntry], wanted: &[&str]) -> Result<Option<Vec<DvdPin>>, String> {
    if wanted.is_empty() { return Ok(None); }
    let mut pins = Vec::new();
    let mut known = vec![false; wanted.len()];
    for line in include_str!("../../dvd-packages.txt").lines() {
        let mut fields = line.split_ascii_whitespace();
        let (Some(file), Some(hash)) = (fields.next(), fields.next()) else { continue };
        let mut needed = false;
        for root in fields {
            for (i, request) in wanted.iter().enumerate() {
                if root == *request { known[i] = true; needed = true; }
            }
        }
        if needed { pins.push((file,hash)); }
    }
    if known.contains(&false) { return Ok(None); }
    if entries.iter().any(|e| e.name == "InRelease") ||
        !pins.iter().any(|&(file,_)| entries.iter().any(|e| e.name == file)) {
        return Ok(None);
    }
    Ok(Some(pins))
}

// Plan the whole selection before writing anything. Each payload has exactly
// one source and is checked against the embedded digest by install_raw_debs.
fn extract_dvd_set(path: &str, entries: Vec<ZipEntry>, out: &str, pins: &[DvdPin])
    -> Result<Vec<String>, String>
{
    let dir = path.rsplit_once('/').map(|x| x.0).unwrap_or("");
    let mut remaining = pins.to_vec();
    let mut sources = Vec::new();
    let mut first = Some(entries);
    for leaf in ["", "GAMES.ZIP", "MEDIAAPP.ZIP", "CHROMIUM.ZIP", "OPENOFF.ZIP", "WIN_APPS.ZIP"] {
        if remaining.is_empty() { break; }
        let (source, items) = if let Some(items) = first.take() {
            (path.to_string(), items)
        } else {
            let other = format!("{}/{}", dir, leaf);
            if other.eq_ignore_ascii_case(path) { continue; }
            let Ok(items) = zip_entries(&other) else { continue };
            if items.iter().any(|e| e.name == "InRelease") { continue; }
            (other, items)
        };
        let mut selected = Vec::new();
        remaining.retain(|pin| {
            if items.iter().any(|e| e.name == pin.0) {
                selected.push(*pin);
                false
            } else { true }
        });
        if !selected.is_empty() { sources.push((source,items,selected)); }
    }
    if let Some((file,_)) = remaining.first() {
        return Err(format!("missing pinned DVD dependency {} ({} missing)", file, remaining.len()));
    }
    let mut files = Vec::new();
    for (source,items,selected) in sources {
        println!("DVD reading {} packages from {}", selected.len(), source);
        files.extend(extract_zip_to_dir(&source, items, out, &selected)?);
    }
    Ok(files)
}

struct ZipEntry { name: String, offset: u64, packed: usize, size: usize, method: u16 }
struct ZipHandle(u64);
impl Drop for ZipHandle { fn drop(&mut self) { let _ = close(self.0); } }

fn zip_entries(path: &str) -> Result<Vec<ZipEntry>, String> {
    let fd = ZipHandle(open(path,0).map_err(|e| format!("{}: {}",path,errname(e)))?);
    let mut entries = Vec::<ZipEntry>::new();
    let mut pos = 0u64;
    loop {
        seek_absolute(fd.0,pos).map_err(|e| errname(e).to_string())?;
        let mut hdr = [0u8;30];
        if !read_exact_fd(fd.0,&mut hdr)? { return Err("truncated DVD ZIP".into()); }
        if &hdr[..4] == b"PK\x01\x02" { break; }
        if &hdr[..4] != b"PK\x03\x04" || hdr[6] & 9 != 0 {
            return Err("invalid or unsupported DVD ZIP header".into());
        }
        let word = |i| u16::from_le_bytes([hdr[i],hdr[i+1]]);
        let packed = u32::from_le_bytes(hdr[18..22].try_into().unwrap()) as usize;
        let size = u32::from_le_bytes(hdr[22..26].try_into().unwrap()) as usize;
        let mut name = vec![0;word(26) as usize];
        if !read_exact_fd(fd.0,&mut name)? { return Err("truncated ZIP filename".into()); }
        let offset = pos.checked_add(30 + name.len() as u64 + word(28) as u64).ok_or("ZIP offset overflow")?;
        pos = offset.checked_add(packed as u64).ok_or("ZIP length overflow")?;
        let name = core::str::from_utf8(&name).map_err(|_| "invalid ZIP filename")?;
        if name.ends_with('/') { continue; }
        let base = name.rsplit('/').next().unwrap_or("");
        if base.is_empty() || base == "." || base == ".." || base.contains('\\') || base.contains('\0') ||
            entries.iter().any(|e| e.name == base) {
            return Err(format!("unsafe or duplicate package filename: {}",base));
        }
        entries.push(ZipEntry{name:base.into(),offset,packed,size,method:word(8)});
    }
    Ok(entries)
}

fn extract_zip_to_dir(path: &str, entries: Vec<ZipEntry>, out_dir: &str, pins: &[DvdPin]) -> Result<Vec<String>, String> {
    let fd = ZipHandle(open(path,0).map_err(|e| format!("{}: {}",path,errname(e)))?);
    mkdir_p(out_dir)?;
    let mut files = Vec::new();
    for entry in entries {
        let base = entry.name;
        if !pins.is_empty() && !pins.iter().any(|&(name,_)| name == base) { continue; }
        if entry.packed > MAX_DEB || entry.size > MAX_DEB { return Err(format!("{}: exceeds package limit",base)); }
        seek_absolute(fd.0,entry.offset).map_err(|e| errname(e).to_string())?;
        let mut data = vec![0;entry.packed];
        if !read_exact_fd(fd.0,&mut data)? { return Err(format!("{}: truncated payload",base)); }
        let unpacked = match entry.method {
            0 => data,
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(&data,entry.size)
                .map_err(|_| format!("{}: invalid compressed data",base))?,
            m => return Err(format!("{}: unsupported zip method {}",base,m)),
        };
        if unpacked.len() != entry.size { return Err(format!("{}: size mismatch",base)); }
        let dst = format!("{}/{}", out_dir, base);
        write_file(&dst, &unpacked, false).map_err(|e| format!("{}: {}", dst, errname(e)))?;
        files.push(dst);
    }
    if files.is_empty() || (!pins.is_empty() && files.len()!=pins.len()) {
        return Err("missing DVD package payload".into());
    }
    Ok(files)
}

fn install_raw_debs(debs: &[String], filter: &[&str], pins: &[DvdPin]) -> Result<(), String> {
    // Raw media is not a signed repository. Resolve only packages from this
    // archive or installed database, before writing any package payload.
    let versions=load_db()?.versions();
    let mut media=Vec::new();
    let mut wanted=Vec::<String>::new();
    for path in debs.iter().filter(|p|p.ends_with(".deb")) {
        let bytes=read_bounded(path,MAX_DEB).map_err(|e|format!("{}: {}",path,e))?;
        let (control,_)=debx::read_control(&bytes,&debx::DEFAULT_LIMITS)
            .map_err(|e|format!("{}: {:?}",path,e))?;
        if !matches!(control.get("Architecture"),Some("amd64"|"all")) {continue;}
        let name=control.get("Package").ok_or("missing package")?.to_string();
        let version=control.get("Version").ok_or("missing version")?.to_string();
        let base=path.rsplit('/').next().unwrap_or(path);
        if filter.is_empty() || filter.iter().any(|f|*f==name || *f==base) {
            if !wanted.contains(&name) {wanted.push(name.clone());}
        }
        let digest = sha256(&bytes);
        if !pins.is_empty() && !pins.iter().any(|&(file, hash)| file == base &&
            programs::hex_bytes(&digest).eq_ignore_ascii_case(hash)) {
            return Err(format!("{}: DVD package hash mismatch",base));
        }
        media.push((name,version,path,digest,control));
    }
    if wanted.is_empty() {return Err("no matching .deb packages found".into());}
    // Keep virtual, versioned and alternative requirements intact for the
    // Debian solver. Filtering by concrete names drops Provides dependencies.
    let stanzas=media.iter().map(|m|m.4.clone()).collect();
    let names=wanted.iter().map(String::as_str).collect::<Vec<_>>();
    let plan=hkpkg::resolve(&hkpkg::Index::for_arch(stanzas,ARCH),&names,&versions)
        .map_err(|e|format!("offline package plan: {:?}",e))?;
    let mut installed = 0usize;
    for (name,version) in plan {
        let (_,_,path,digest,_)=media.iter().find(|m|m.0==name && m.1==version).ok_or("missing planned archive")?;
        let base=path.rsplit('/').next().unwrap_or(path);
        let bytes=read_bounded(path,MAX_DEB).map_err(|e|format!("{}: {}",path,e))?;
        if sha256(&bytes)!=*digest {return Err(format!("{} changed during installation",base));}
        let d = debx::read_deb(&bytes, &debx::DEFAULT_LIMITS).map_err(|e| format!("{}: {:?}", base, e))?;
        for e in &d.files {
            let Some(p) = hkdb::check_entry(&e.path, e.kind, e.link.as_deref(), e.mode).map_err(|x| format!("{}: {:?}", base, x))? else { continue; };
            // The boot image owns /bin. Install Debian commands in the
            // package search path without making the boot directory writable.
            let mapped = if p == "bin" || p.starts_with("bin/") {
                format!("usr/{}",p)
            } else { p.clone() };
            let full = pkg_full_path(&mapped);
            if e.kind != hkdb::Kind::Dir {
                if let Some((parent,_))=full.rsplit_once('/') { mkdir_p(parent)?; }
            }
            match e.kind {
                hkdb::Kind::Dir => mkdir_p(&full)?,
                hkdb::Kind::Symlink => {
                    let target=e.link.as_deref().ok_or_else(||format!("{}: missing link target {}",base,full))?;
                    let destination = if let Some(rel) = target.strip_prefix('/') {
                        let rel = rel.trim_start_matches('/');
                        if rel.starts_with("bin/") { pkg_full_path(&format!("usr/{}",rel)) }
                        else { pkg_full_path(rel) }
                    } else if mapped != p {
                        // Relative links from /bin gain one parent level.
                        if target.starts_with("../") { format!("../{}",target) }
                        else { target.to_string() }
                    } else { target.to_string() };
                    symlink(&full,&destination).map_err(|x|format!("{}: link {} -> {}: {}",base,full,target,errname(x)))?;
                }
                hkdb::Kind::File => {
                    write_file(&full,&e.data,false).map_err(|x|format!("{}: write {}: {}",base,full,errname(x)))?;
                    chmod(&full,(e.mode & 0o777) as u16).map_err(|x|format!("{}: chmod {}: {}",base,full,errname(x)))?;
                }
            }
        }
        // Debian x11-apps has no desktop files. Publish only installed
        // interactive tools from the pinned package, never arbitrary helpers.
        if name == "x11-apps" && !pins.is_empty() {
            let dir = pkg_full_path("usr/share/applications");
            mkdir_p(&dir)?;
            for (cmd,title,category) in [
                ("xedit","Xedit Text Editor","Utility;TextEditor"),
                ("xcalc","Xcalc Calculator","Utility;Calculator"),
                ("xclock","Xclock","Utility;Clock"),
                ("xcutsel","Xcutsel Clipboard","Utility"),
                ("xeyes","Xeyes","Game"),
                ("xlogo","Xlogo","Graphics"),
            ] {
                let exe = pkg_full_path(&format!("usr/bin/{}",cmd));
                if stat(&exe).is_err() { continue; }
                let dest = format!("{}/hkos-{}.desktop",dir,cmd);
                if stat(&dest).is_ok() { continue; }
                let entry = format!("[Desktop Entry]\nType=Application\nName={}\nExec={}\nTerminal=false\nCategories={};\n",title,exe,category);
                atomic_write(&dest,entry.as_bytes())?;
            }
        }
        installed += 1;
        println!("Unpacked {} from {}", base, path);
    }
    if installed == 0 { return Err("no matching .deb packages found".into()); }
    Ok(())
}

fn offline_index(dir: &str, quiet: bool) -> Result<(Vec<debpkg::Stanza>, Vec<u8>), String> {
    let read = |file: &str, limit| read_bounded(&format!("{}/{}", dir, file), limit)
        .map_err(|e| format!("read {}/{}: {}", dir, file, errname(e)));
    let listing = readdir(if dir.is_empty() { "/" } else { dir }).map_err(|e| format!("media: {}", errname(e)))?;
    let mut files: Vec<_> = listing.lines().filter_map(|l| l.split_once('\t').map(|x| x.0))
        .filter(|f| f.ends_with(".deb")).collect();
    if files.is_empty() { return Err("no .deb archives on media".into()); }
    files.sort_unstable();
    if !quiet { println!("Verifying offline Debian release..."); }
    let release = read("InRelease", 2 << 20)?;
    let now = time_unix().map_err(|_| String::from("clock unavailable"))?;
    let signed = pgp::verify_inrelease(&release, &keys()?, now, &[])
        .map_err(|e| format!("offline signature check failed: {:?}", e))?;
    if !signed.lines().any(|l| l.trim_end() == "Codename: bookworm") { return Err("expected Debian bookworm".into()); }
    let entry = hkpkg::release_sha256(&signed).and_then(|v| v.into_iter()
        .find(|e| e.path == "main/binary-amd64/Packages.gz")).ok_or("missing signed Packages.gz checksum")?;
    let compressed = read("Packages.gz", bounded_size(entry.size, MAX_INDEX)?)?;
    if !hkpkg::check_download(&entry, compressed.len() as u64, &sha256(&compressed)) {
        return Err("offline index checksum mismatch".into());
    }
    if !quiet { println!("Signed index verified. Matching local archives..."); }
    let plain = debx::gunzip(&compressed, MAX_INDEX).map_err(|e| format!("offline index: {:?}", e))?;
    let proof = pack_proof(&release, &compressed, 0);
    drop(compressed);
    let text = core::str::from_utf8(&plain).map_err(|_| "invalid offline index encoding")?;
    let mut selected = String::new();
    for stanza in text.split("\n\n") {
        let Some(file) = stanza.lines().find_map(|l| l.strip_prefix("Filename: "))
            .and_then(|f| f.rsplit('/').next()) else { continue };
        if files.binary_search(&file).is_ok() {
            selected.push_str(stanza);
            selected.push_str("\n\n");
        }
    }
    drop(plain);
    if selected.is_empty() { return Err("no archive filenames match this signed release".into()); }
    Ok((debpkg::parse_stanzas(&hkpkg::trim_index(&selected)).ok_or("invalid offline catalog")?, proof))
}
fn package_bytes(p: &hkpkg::PlanItem, media: Option<&str>) -> Result<Vec<u8>, String> {
    let Some(dir) = media else { return verified_deb(p) };
    if dir == state_dir() {
        let b = read_bounded(&format!("{}/deb-{}", state_dir(), programs::hex_bytes(&p.sha256)), bounded_size(p.size, MAX_DEB)?)
            .map_err(|e| format!("missing saved archive for {}: {}", p.package, errname(e)))?;
        if b.len() as u64 != p.size || sha256(&b) != p.sha256 { return Err(format!("{}: saved archive checksum mismatch", p.package)); }
        return Ok(b);
    }
    let file = p.filename.rsplit('/').next().ok_or("missing archive name")?;
    let b = read_bounded(&format!("{}/{}", dir, file), bounded_size(p.size, MAX_DEB)?)
        .map_err(|e| format!("{}: {}", file, errname(e)))?;
    if b.len() as u64 != p.size || sha256(&b) != p.sha256 {
        return Err(format!("{}: signed archive checksum mismatch", file));
    }
    Ok(b)
}
fn verified_deb(p: &hkpkg::PlanItem) -> Result<Vec<u8>, String> {
    let limit = bounded_size(p.size, MAX_DEB)?;
    let entry = hkpkg::IndexEntry { sha256: p.sha256, size: p.size, path: p.filename.clone() };
    let cd = cache_dir();
    let path = format!("{}/{}.deb", cd, programs::hex_bytes(&p.sha256));
    if let Ok(b) = read_big(&path) { if hkpkg::check_download(&entry, b.len() as u64, &sha256(&b)) { println!("Verified cache: {} ({} bytes, 100%)", p.filename.rsplit('/').next().unwrap_or(&p.filename), b.len()); return Ok(b); } }
    let b = fetch(&format!("{}/{}", MIRROR, p.filename), limit)?;
    if !hkpkg::check_download(&entry, b.len() as u64, &sha256(&b)) { return Err(format!("{}: signed checksum mismatch", p.package)); }
    mkdir_p(&cd)?; atomic_write(&path, &b)?; Ok(b)
}
// Verify cached archives referenced by the authenticated local package index.
fn verify_cache() -> Result<(), String> {
    let mut checked = 0usize;
    let mut bad = 0usize;
    for stanza in load_index()? {
        let (Some(hash), Some(size)) = (stanza.get("SHA256"), stanza.get("Size")) else { continue; };
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) { continue; }
        let Ok(size) = size.parse::<u64>() else { continue; };
        let path = format!("{}/{}.deb", cache_dir(), hash.to_ascii_lowercase());
        match stat(&path) { Err(-2) => continue, Err(e) => return Err(format!("{}: {}", path, errname(e))), Ok(_) => {} }
        checked += 1;
        match read_big(&path) {
            Ok(b) if b.len() as u64 == size && programs::hex_bytes(&sha256(&b)).eq_ignore_ascii_case(hash) => {},
            _ => { bad += 1; println!("Invalid cached archive: {}", path); }
        }
    }
    println!("{} indexed cache entries checked; {} invalid", checked, bad);
    if bad != 0 { Err(String::from("cache verification failed; hk download can refresh invalid archives")) } else { Ok(()) }
}
fn preview(names: &[&str]) -> Result<(), String> {
    let plan = resolve(load_index()?, &load_db()?, names)?;
    for p in &plan { println!("{} {} ({} bytes)", p.package, p.version, p.size); }
    println!("{} package(s) planned", plan.len()); Ok(())
}
fn download(names: &[&str]) -> Result<(), String> {
    ensure_index()?;
    let plan = resolve(load_index()?, &load_db()?, names)?;
    for p in &plan { verified_deb(p)?; println!("Verified {} {}", p.package, p.version); }
    println!("{} package(s) cached in {}", plan.len(), cache_dir()); Ok(())
}
fn resolve(st: Vec<debpkg::Stanza>, db: &hkdb::Db, names: &[&str]) -> Result<Vec<hkpkg::PlanItem>, String> {
    if names.iter().any(|n| !programs::name_ok(n)) { return Err(String::from("invalid package name")); }
    let idx = hkpkg::Index::for_arch(st, ARCH);
    let inst = hkpkg::Installed::from_versions(&db.versions());
    hkpkg::plan(&idx, names, &inst).map_err(|e| match e {
        hkpkg::ResolveError::NotFound(n) => format!("no package named '{}' (try 'hk search')", n),
        hkpkg::ResolveError::Unsatisfiable(n) => format!("cannot satisfy dependencies of '{}'", n),
        hkpkg::ResolveError::Conflict(a, b) => format!("'{}' conflicts with '{}'", a, b),
        hkpkg::ResolveError::Malformed(n) => format!("package list entry for '{}' is incomplete", n),
        hkpkg::ResolveError::TooComplex => String::from("dependencies too complex to resolve"),
    })

}

fn get(names: &[&str], yes: bool, reviewed: Option<&str>) -> Result<(), String> {
    ensure_state_dir()?;
    if reviewed.is_none() { ensure_index()?; }
    install_from(load_index()?, names, yes, reviewed, None, None)
}
fn install_from(st: Vec<debpkg::Stanza>, names: &[&str], yes: bool, reviewed: Option<&str>, media: Option<&str>, proof: Option<Vec<u8>>) -> Result<(), String> {
    let mut db = load_db()?;
    let plan = resolve(st, &db, names).map_err(|why| {
        if media.is_some() && proof.is_some() {
            format!("{}. Check the complete signed media set on the host with hk-media DIRECTORY {}.", why, names.join(" "))
        } else { why }
    })?;
    check_review(reviewed, &install_review(&db, names, &plan))?;
    if plan.is_empty() { println!("Already installed and up to date."); return Ok(()); }
    let total: u64 = plan.iter().map(|p| p.size).sum();
    println!("Will install {} package(s), {} KiB of archives:", plan.len(), total / 1024);
    for p in &plan { println!("  {} {}", p.package, p.version); }
    println!("Warning: {}", programs::SCRIPT_WARNING);
    println!("Packages with setuid or setgid files are refused.");
    if !confirm(yes) { println!("Cancelled."); return Ok(()); }
    let sd = state_dir();
    let replay = media == Some(sd.as_str()) && proof.is_none();
    let persistent = !replay && match sync() { Ok(_) => true, Err(-19) => false, Err(e) => return Err(format!("storage: {}",errname(e))) };
    let mut receipts = read_receipts()?;
    let mut durable = Vec::new();
    // Preflight every archive before modifying installed files. Keep only path metadata
    // between packages, not decompressed payloads.
    let mut claims: Vec<(String, String)> = Vec::new();
    for (i, p) in plan.iter().enumerate() {
        println!("[{}/{}] Checking {}", i + 1, plan.len(), p.package);
        let deb = package_bytes(p, media)?;
        let d = debx::read_deb(&deb, &debx::DEFAULT_LIMITS).map_err(|e| format!("{}: preflight: {:?}", p.package, e))?;
        if d.control.get("Package") != Some(p.package.as_str()) || d.control.get("Version") != Some(p.version.as_str()) || !matches!(d.control.get("Architecture"), Some("amd64" | "all")) { return Err(format!("{}: archive identity mismatch", p.package)); }
        let mut files = Vec::new();
        for e in &d.files {
            let Some(path) = hkdb::check_entry(&e.path, e.kind, e.link.as_deref(), e.mode).map_err(|x| format!("{}: unsafe entry: {:?}", p.package, x))? else { continue; };
            let full = pkg_full_path(&path);
            match stat(&full) {
                Ok(info) if e.kind == hkdb::Kind::Dir && info.contains("kind=directory") => {},
                Ok(info) if e.kind != hkdb::Kind::Dir && !info.contains("kind=directory") && db.owner(&path) == Some(p.package.as_str()) => {},
                Ok(_) => return Err(format!("{}: preflight refuses overwrite of {}", p.package, full)),
                Err(-2) => {},
                Err(x) => return Err(format!("{}: {}", full, errname(x))),
            }
            if e.kind != hkdb::Kind::Dir {
                if files.contains(&path) { return Err(format!("duplicate archive path {}", path)); }
                files.push(path.clone());
                claims.push((path, p.package.clone()));
            }
        }
        db.plan_install(&p.package, &files).map_err(|x| format!("{}: {:?}", p.package, x))?;
        if persistent && (!files.iter().all(|f| hkdb::resource_path(f)) ||
            ["Depends","Pre-Depends"].iter().any(|k| d.control.get(k).is_some_and(|v| !v.is_empty()))) {
            durable.push(p.package.clone());
        }
    }
    claims.sort_unstable_by(|a,b| a.0.cmp(&b.0));
    for pair in claims.windows(2) {
        if pair[0].0 == pair[1].0 { return Err(format!("package path conflict: {} ({} and {})", pair[0].0, pair[0].1, pair[1].1)); }
    }
    drop(claims);
    let proof_id = if durable.is_empty() { String::new() } else {
        let bytes = match proof {
            Some(data) => data,
            None => read_bounded(&online_proof_path(), 258<<20).map_err(|_| "run hk update to save signed repository evidence")?,
        };
        let id = programs::hex_bytes(&sha256(&bytes));
        store_blob("proof",&id,&bytes)?;
        id
    };
    for (i, p) in plan.iter().enumerate() {
        println!("[{}/{}] {} {}: reading {} KiB", i + 1, plan.len(), p.package, p.version, p.size / 1024);
        let deb = package_bytes(p, media)?;
        if durable.contains(&p.package) {
            let hash = programs::hex_bytes(&p.sha256);
            store_blob("deb",&hash,&deb)?;
            receipts.retain(|r| r.name != p.package);
            receipts.push(Receipt { name:p.package.clone(), hash, proof:proof_id.clone() });
        }
        let d = debx::read_deb(&deb, &debx::DEFAULT_LIMITS).map_err(|e| format!("{}: package unreadable: {:?}", p.package, e))?;
        drop(deb);
        if d.control.get("Package") != Some(p.package.as_str()) || d.control.get("Version") != Some(p.version.as_str()) || !matches!(d.control.get("Architecture"), Some("amd64" | "all")) { return Err(format!("{}: archive identity mismatch", p.package)); }
        // Check every entry and file ownership before writing anything.
        let mut files = Vec::new(); let mut ok_entries = Vec::new();
        for e in &d.files {
            let kind = match e.kind { hkdb::Kind::Dir => hkdb::Kind::Dir, k => k };
            let Some(path) = hkdb::check_entry(&e.path, kind, e.link.as_deref(), e.mode).map_err(|x| format!("{}: unsafe entry refused: {:?}", p.package, x))? else { continue; };
            let full = pkg_full_path(&path);
            match stat(&full) {
                Ok(info) if e.kind == hkdb::Kind::Dir && info.contains("kind=directory") => {},
                Ok(info) if e.kind != hkdb::Kind::Dir && !info.contains("kind=directory") && db.owner(&path) == Some(p.package.as_str()) => {},
                Ok(_) => return Err(format!("{}: refusing to overwrite unowned or incompatible path {}", p.package, full)),
                Err(-2) => {},
                Err(x) => return Err(format!("{}: cannot inspect {} ({})", p.package, full, errname(x))),
            }
            if e.kind != hkdb::Kind::Dir { if files.contains(&path) { return Err(format!("duplicate archive path {}", path)); } files.push(path.clone()); }
            ok_entries.push((path, e));
        }
        db.plan_install(&p.package, &files).map_err(|x| format!("{}: {:?}", p.package, x))?;
        let mut recorded = Vec::new();
        for (path, e) in ok_entries {
            let full = pkg_full_path(&path);
            match e.kind {
                hkdb::Kind::Dir => { if stat(&full).is_err() { mkdir_p(&full)?; recorded.push(format!("{}/", path)); } }
                hkdb::Kind::File => {
                    if let Some((parent, _)) = full.rsplit_once('/') { mkdir_p(parent)?; }
                    // Stage in the administrator-owned package state directory; publish only
                    // after data and permissions are ready. Never truncate the old file.
                    let tmp = format!("{}/install-payload", lock_dir());
                    write_all(&tmp, &e.data).map_err(|x| format!("stage {} ({})", full, errname(x)))?;
                    chmod(&tmp, (e.mode & 0o777) as u16).map_err(|x| format!("chmod {} ({})", tmp, errname(x)))?;
                    rename_file(&tmp, &full).or_else(|x| if x == -1 { let _ = unlink_permanent(&tmp); Ok(0) } else { Err(format!("publish {} ({})", full, errname(x))) })?;
                    if stat(&full).is_ok() { recorded.push(path); }
                }
                hkdb::Kind::Symlink => {
                    if let Some((parent, _)) = full.rsplit_once('/') { mkdir_p(parent)?; }
                    let tmp = format!("{}/install-payload", lock_dir());
                    symlink(&tmp, e.link.as_deref().unwrap_or("")).map_err(|x| format!("{}: could not stage link {} ({})", p.package, full, errname(x)))?;
                    rename_file(&tmp, &full).or_else(|x| if x == -1 { let _ = unlink_permanent(&tmp); Ok(0) } else { Err(format!("publish link {} ({})", full, errname(x))) })?;
                    if stat(&full).is_ok() { recorded.push(path); }
                }
            }
        }
        package_sync().map_err(|x| format!("sync: {}", errname(x)))?;
        let stale = db.commit_install(&p.package, &p.version, recorded).map_err(|x| format!("{}: {:?}", p.package, x))?;
        db.set_depends(&p.package, &[d.control.get("Pre-Depends").unwrap_or(""), d.control.get("Depends").unwrap_or("")].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(", "));
        for f in stale { if !f.ends_with('/') { let _ = unlink_permanent(&pkg_full_path(&f)); } }
        let has_preinst = d.scripts.iter().any(|(n, _)| n == "preinst");
        let has_postinst = d.scripts.iter().any(|(n, _)| n == "postinst");
        if has_preinst || has_postinst {
            let sandbox = hkpkg::SandboxPolicy::default_for_app(&p.package)
                .map_err(|e| format!("{}: sandbox policy: {:?}", p.package, e))?;
            let runner = hkpkg::PackageScriptRunner::default();
            if has_preinst {
                runner.execute(hkpkg::ScriptHook::PreInst, &[], &sandbox, true)
                    .map_err(|(e, report)| format!("{}: preinst failed ({:?}, rolled back {} ops)", p.package, e, report.rolled_back.len()))?;
            }
            if has_postinst {
                runner.execute(hkpkg::ScriptHook::PostInst, &[], &sandbox, true)
                    .map_err(|(e, report)| format!("{}: postinst failed ({:?}, rolled back {} ops)", p.package, e, report.rolled_back.len()))?;
            }
        }
        if replay { atomic_write(&status_path(), db.serialize().as_bytes())?; }
        else {
            if persistent {
                if !durable.contains(&p.package) { receipts.retain(|r| r.name != p.package); }
                publish_receipts(&receipts)?;
            }
            save_db(&db)?;
        }
        let cache_path = format!("{}/{}.deb", cache_dir(), programs::hex_bytes(&p.sha256));
        if media.is_none() { let _ = unlink_permanent(&cache_path); }
    }
    println!("Done. {} package(s) installed.", plan.len());
    Ok(())
}

fn remove(names: &[&str], yes: bool, reviewed: Option<&str>) -> Result<(), String> {
    ensure_state_dir()?;
    let mut db = load_db()?;
    for n in names { if !db.pkgs.contains_key(*n) { return Err(format!("'{}' is not installed with hk", n)); } }
    let deps = db.dependents(names);
    if !deps.is_empty() { return Err(format!("still needed by: {} (remove those too, or first)", deps.join(", "))); }
    check_review(reviewed, &remove_review(&db, names))?;
    println!("Will remove: {}", names.join(" "));
    println!("Warning: {}", programs::SCRIPT_WARNING);
    println!("Packages with setuid or setgid files are refused.");
    if !confirm(yes) { println!("Cancelled."); return Ok(()); }
    for n in names {
        let sandbox = hkpkg::SandboxPolicy::default_for_app(n)
            .map_err(|e| format!("{}: sandbox policy: {:?}", n, e))?;
        let runner = hkpkg::PackageScriptRunner::default();
        runner.execute(hkpkg::ScriptHook::PreRm, &[], &sandbox, true)
            .map_err(|(e, report)| format!("{}: prerm failed ({:?}, rolled back {} ops)", n, e, report.rolled_back.len()))?;
        let files = db.remove(n).map_err(|_| format!("'{}' is not installed", n))?;
        let (mut dirs, plain): (Vec<String>, Vec<String>) = files.into_iter().partition(|f| f.ends_with('/'));
        let mut removed = 0;
        for f in &plain { match unlink_permanent(&pkg_full_path(f)) {
            Ok(_) => removed += 1, Err(-2) => {}, Err(e) => return Err(format!("cannot remove {}: {}; database retained, retry removal",f,errname(e))),
        } }
        // Directories the package created, deepest first; non-empty ones (shared with other software) stay.
        dirs.sort_by_key(|d| core::cmp::Reverse(d.matches('/').count()));
        for d in &dirs { let _ = unlink_permanent(&pkg_full_path(d.trim_end_matches('/'))); }
        let mut receipts = read_receipts()?;
        receipts.retain(|r| r.name != **n);
        publish_receipts(&receipts)?;
        save_db(&db)?;
        runner.execute(hkpkg::ScriptHook::PostRm, &[], &sandbox, true)
            .map_err(|(e, report)| format!("{}: postrm failed ({:?}, rolled back {} ops)", n, e, report.rolled_back.len()))?;
        println!("Removed {} ({} files).", n, removed);
    }
    Ok(())
}

// Reviews bind the exact dependency plan AND installed state; a changed plan requires a fresh confirmation.
fn install_review(db: &hkdb::Db, names: &[&str], plan: &[hkpkg::PlanItem]) -> String {
    let mut s = format!("install {}\n{}", names.join(" "), db.serialize());
    for p in plan { s.push_str(&format!("{} {} {} {} {:?}\n", p.package, p.version, p.filename, p.size, p.sha256)); }
    programs::hex_bytes(&sha256(s.as_bytes()))
}
fn remove_review(db: &hkdb::Db, names: &[&str]) -> String { programs::hex_bytes(&sha256(format!("remove {}\n{}", names.join(" "), db.serialize()).as_bytes())) }
fn check_review(reviewed: Option<&str>, actual: &str) -> Result<(), String> {
    if !programs::review_matches(reviewed, actual) { return Err(String::from("package state or dependency plan changed; review again before continuing")); } Ok(())
}
fn clean(s: &str) -> String { s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect() }
// No online index yet. Select only an unambiguous mounted media root.
// Re-verify on browse, review and apply. The plan token includes archive hashes.
fn ui_media() -> Result<Option<String>, String> {
    match stat(&list_path()) {
        Ok(_) => return Ok(None),
        Err(-2) if !is_root() && stat(LIST).is_ok() => return Ok(None),
        Err(-2) => {},
        Err(e) => return Err(format!("package index: {}",errname(e))),
    }
    let Ok(mounts) = readdir("/mnt") else { return Ok(None) };
    let mut found = None;
    // READDIR appends a slash to directories before the tab-separated size.
    for name in mounts.lines().filter_map(|line|line.split_once('\t')?.0.strip_suffix('/')) {
        if !name.starts_with("disk") || !name.bytes().all(|c|c.is_ascii_alphanumeric()) { continue; }
        let dir = format!("/mnt/{}",name);
        if stat(&format!("{}/InRelease",dir)).is_err() || stat(&format!("{}/Packages.gz",dir)).is_err() { continue; }
        if found.is_some() { return Err("Multiple Debian media detected. Keep one mounted or use hk offline with a directory.".into()); }
        found = Some(dir);
    }
    Ok(found)
}

fn ui_catalog() -> Result<(Vec<debpkg::Stanza>, Option<String>), String> {
    let dir = ui_media()?;
    let st = match &dir {
        Some(path) => offline_index(path, true)?.0,
        None => load_index()?,
    };
    Ok((st,dir))
}

fn ui_command(a: &[&str]) -> Result<(), String> {
    if a[0] == "ui-browse" {
        let query = programs::unhex(a[2]).ok_or_else(|| String::from("invalid search"))?.to_ascii_lowercase();
        let offset = a[3].parse::<usize>().map_err(|_| String::from("invalid page"))?;
        let db = load_db()?;
        let mut rows = Vec::new();
        if a[1] == "installed" {
            for p in db.pkgs.values() { if query.split_whitespace().all(|w| p.name.contains(w)) { rows.push(programs::Row { name: p.name.clone(), version: p.version.clone(), description: format!("{} tracked files", p.files.len()), installed: true, depends: p.depends.clone() }); } }
        } else {
            let (st, media) = ui_catalog()?;
            for p in st { let name = p.get("Package").unwrap_or(""); let desc = first_line(&p);
                if programs::name_ok(name) && query.split_whitespace().all(|w| format!("{} {}", name, desc).to_ascii_lowercase().contains(w)) {
                    rows.push(programs::Row { name: name.into(), version: p.get("Version").unwrap_or("").into(), description: if let Some(dir) = &media { format!("Offline {} | {}",dir,clean(desc)) } else { clean(desc) }, installed: db.pkgs.contains_key(name), depends: clean(p.get("Depends").unwrap_or("")) });
                }
            }
            rows.sort_by(|a,b| a.name.cmp(&b.name));
        }
        println!("Total: {}\n", rows.len());
        for p in rows.iter().skip(offset).take(programs::PAGE) { println!("Package: {}\nVersion: {}\nInstalled: {}\nDescription: {}\nDepends: {}\n", p.name, p.version, if p.installed { "yes" } else { "no" }, p.description, p.depends); }
        return Ok(());
    }
    let names = [a[2]];
    if a[0] == "ui-apply" { return locked(|| {
        if a[1] != "install" { return remove(&names, true, Some(a[3])); }
        need_root()?;
        if let Some(dir) = ui_media()? {
            let (st,proof) = offline_index(&dir,false)?;
            install_from(st,&names,true,Some(a[3]),Some(&dir),Some(proof))
        } else { get(&names,true,Some(a[3])) }
    }); }
    let db = load_db()?;
    if a[1] == "install" {
        let (st,media) = ui_catalog()?;
        let plan = resolve(st, &db, &names)?;
        if plan.is_empty() { println!("Already installed and up to date."); return Ok(()); }
        println!("Review: {}", install_review(&db, &names, &plan));
        if let Some(dir) = media { println!("Signed offline media: {}", dir); }
        println!("Install {} with dependencies: {} packages, {} KiB of archives.", a[2], plan.len(), plan.iter().map(|p| p.size).sum::<u64>() / 1024);
        for p in &plan { println!("{} {}{}", p.package, p.version, if p.package == a[2] { " (requested)" } else { " (dependency)" }); }
        println!("Dependency conflicts and unavailable versions stop installation. Signed checksums are verified before unpacking.");
    } else {
        let p = db.pkgs.get(a[2]).ok_or_else(|| String::from("not installed with hk"))?;
        let deps = db.dependents(&names);
        if !deps.is_empty() { return Err(format!("Removal blocked: still needed by {}. Remove dependent applications first.", deps.join(", "))); }
        println!("Review: {}", remove_review(&db, &names));
        println!("Remove {} {}: {} tracked files. Files are permanently deleted. Dependencies stay installed; other software and untracked settings stay.", p.name, p.version, p.files.len());
    }
    println!("Warning: {}", programs::SCRIPT_WARNING);
    println!("Packages with setuid or setgid files are refused.");
    Ok(())
}

fn load_driver_config() -> Result<hkos_rt::driver_state::DriverConfig, String> {
    match read_bounded(hkdb::DRIVER_CONFIG, 64 << 10) {
        Ok(b) => hkos_rt::driver_state::DriverConfig::parse(&b).map_err(String::from),
        Err(-2) => Ok(hkos_rt::driver_state::DriverConfig::default()),
        Err(e) => Err(format!("read driver config: {}", errname(e))),
    }
}
fn save_driver_config(cfg: &hkos_rt::driver_state::DriverConfig) -> Result<(), String> {
    need_root()?;
    atomic_write(hkdb::DRIVER_CONFIG, &cfg.serialize())
}
fn load_driver_state() -> Result<hkos_rt::driver_state::DriverState, String> {
    match read_bounded(hkdb::DRIVER_STATE, 256 << 10) {
        Ok(b) => hkos_rt::driver_state::DriverState::parse(&b).map_err(String::from),
        Err(-2) => Ok(hkos_rt::driver_state::DriverState::default()),
        Err(e) => Err(format!("read driver state: {}", errname(e))),
    }
}
fn save_driver_state(st: &hkos_rt::driver_state::DriverState) -> Result<(), String> {
    need_root()?;
    atomic_write(hkdb::DRIVER_STATE, &st.serialize())
}
fn driver_media() -> Result<Option<String>, String> {
    let Ok(mounts) = readdir("/mnt") else { return Ok(None) };
    let mut found = None;
    for name in mounts.lines().filter_map(|line| line.split_once('\t')?.0.strip_suffix('/')) {
        if !name.starts_with("disk") || !name.bytes().all(|c| c.is_ascii_alphanumeric()) { continue; }
        let dir = format!("/mnt/{}", name);
        if stat(&format!("{}/index.hki", dir)).is_err() { continue; }
        if found.is_some() { return Err("Multiple driver media detected. Keep one mounted or pass a directory.".into()); }
        found = Some(dir);
    }
    Ok(found)
}
fn resolve_driver_repo(explicit: Option<&str>, cfg: &hkos_rt::driver_state::DriverConfig) -> Result<Option<String>, String> {
    if let Some(b) = explicit { return Ok(Some(String::from(b))); }
    if let Some(b) = option_env!("HKOS_DRIVER_REPOSITORY") { return Ok(Some(String::from(b))); }
    if let Some(ref b) = cfg.repository { return Ok(Some(b.clone())); }
    driver_media()
}
fn driver_active_set() -> Vec<String> {
    driver_active_report()
        .map(|s| {
            s.lines()
                .filter_map(|l| {
                    let mut cols = l.split('\t');
                    let name = cols.next()?;
                    let _fam = cols.next()?;
                    let _hw = cols.next()?;
                    let _iid = cols.next()?;
                    let _cat = cols.next()?;
                    let _ver = cols.next()?;
                    let active = cols.next()?;
                    if active == "true" { Some(String::from(name)) } else { None }
                })
                .collect()
        })
        .unwrap_or_default()
}
fn driver_list() -> Result<(), String> {
    use hkos_rt::driver_pkg as pkg;
    let key = pkg::key(option_env!("HKOS_DRIVER_PUBLIC_KEY").ok_or("No driver signing key provisioned in this build")?)?;
    let cfg = load_driver_config().unwrap_or_default();
    let active_set = driver_active_set();
    let Ok(listing) = readdir(STATE) else { println!("No staged drivers."); return Ok(()); };
    let mut names: Vec<String> = listing.lines().filter_map(|l| l.split_once('\t').map(|x| x.0))
        .filter_map(|f| f.strip_prefix("driver-").and_then(|s| s.strip_suffix(".hds")).map(String::from))
        .collect();
    names.sort();
    if names.is_empty() { println!("No staged drivers."); return Ok(()); }
    for name in names {
        let path = format!("{}/driver-{}.hds", STATE, name);
        if let Ok(b) = read_bounded(&path, 2 * pkg::LIMIT + 9) {
            if let Ok(st) = pkg::Store::parse(&b, &name, &key) {
                if let Ok(sel) = pkg::verify(st.selected(), &key) {
                    let pinned = cfg.pinned_version(&name).is_some();
                    let is_active = if active_set.iter().any(|a| a == &name) { "yes" } else { "no" };
                    println!("HKOS_DRIVER_STAGED {} version={} bytes={} rollback={} pinned={} fallback={} active={}",
                        name, sel.version, sel.image.len(), st.rolled, pinned, !st.previous.is_empty(), is_active);
                }
            }
        }
    }
    Ok(())
}
fn driver_config_cmd(args: &[&str]) -> Result<(), String> {
    let mut cfg = load_driver_config()?;
    match args {
        [] | ["show"] => {
            println!("repository: {}", cfg.repository.as_deref().or(option_env!("HKOS_DRIVER_REPOSITORY")).unwrap_or("(none)"));
            println!("auto_online: {}", cfg.auto_online);
            println!("allow_metered: {}", cfg.allow_metered);
            println!("metered_network: {}", cfg.metered_network);
            println!("pins: {}", cfg.pins.len());
            for (n, v) in &cfg.pins { println!("  pin {} v{}", n, v); }
            Ok(())
        }
        ["repo", "clear"] => { cfg.set_repository(None)?; locked(|| save_driver_config(&cfg)) }
        ["repo", r] => { cfg.set_repository(Some(r))?; locked(|| save_driver_config(&cfg)) }
        ["online", v @ ("on" | "off")] => { cfg.auto_online = *v == "on"; locked(|| save_driver_config(&cfg)) }
        ["metered", v @ ("allow" | "block")] => { cfg.allow_metered = *v == "allow"; locked(|| save_driver_config(&cfg)) }
        ["network", v @ ("metered" | "unmetered")] => { cfg.metered_network = *v == "metered"; locked(|| save_driver_config(&cfg)) }
        _ => Err("usage: hk driver config [show | repo <url|path|clear> | online <on|off> | metered <allow|block> | network <metered|unmetered>]".into()),
    }
}
fn driver_ui_status() -> Result<(), String> {
    use hkos_rt::driver_pkg as pkg;
    let cfg = load_driver_config().unwrap_or_default();
    let st = load_driver_state().unwrap_or_default();
    let key_str = option_env!("HKOS_DRIVER_PUBLIC_KEY");
    println!("Key: {}", if key_str.is_some() { "yes" } else { "no" });
    println!("Repo: {}", cfg.repository.as_deref().or(option_env!("HKOS_DRIVER_REPOSITORY")).unwrap_or("-"));
    println!("Serial: {}", st.catalog_serial);
    println!("Revoked: {}", st.revoked.len());
    println!("Quarantined: {}", st.quarantined.len());
    let Some(key) = key_str.and_then(|s| pkg::key(s).ok()) else { return Ok(()); };
    let Ok(listing) = readdir(STATE) else { return Ok(()); };
    let mut names: Vec<String> = listing.lines().filter_map(|l| l.split_once('\t').map(|x| x.0))
        .filter_map(|f| f.strip_prefix("driver-").and_then(|s| s.strip_suffix(".hds")).map(String::from))
        .collect();
    names.sort();
    let active_set = driver_active_set();
    for name in names {
        let path = format!("{}/driver-{}.hds", STATE, name);
        if let Ok(b) = read_bounded(&path, 2 * pkg::LIMIT + 9) {
            if let Ok(store) = pkg::Store::parse(&b, &name, &key) {
                if let Ok(sel) = pkg::verify(store.selected(), &key) {
                    let pinned = cfg.pinned_version(&name).is_some();
                    let is_active = active_set.iter().any(|a| a == &name);
                    println!("Staged: {} {} {} {} {} {} {}", name, sel.version, sel.image.len(), store.rolled, pinned, !store.previous.is_empty(), is_active);
                }
            }
        }
    }
    Ok(())
}
fn driver_ui_auto() -> Result<(), String> {
    let cfg = load_driver_config().unwrap_or_default();
    let Some(base) = resolve_driver_repo(None, &cfg)? else {
        return Err("No driver repository or signed media configured.".into());
    };
    let inv = driver_inventory()?;
    auto_scan(&base, &inv, false)
}
fn driver_ui_action(action: &str, name: &str) -> Result<(), String> {
    match action {
        "ui-rollback" => driver(&["rollback", name]),
        "ui-pin" => driver(&["pin", name]),
        "ui-unpin" => driver(&["unpin", name]),
        "ui-quarantine" => driver(&["quarantine", name]),
        "ui-unquarantine" => driver(&["unquarantine", name]),
        _ => Err("unsupported driver action".into()),
    }
}
fn driver_verify() -> Result<(), String> {
    use hkos_rt::driver_pkg as pkg;
    let key = pkg::key(option_env!("HKOS_DRIVER_PUBLIC_KEY").ok_or("No driver signing key provisioned in this build")?)?;
    let st = load_driver_state().unwrap_or_default();
    let Ok(listing) = readdir(STATE) else { println!("HKOS_DRIVER_VERIFY checked=0 failed=0"); return Ok(()); };
    let mut checked = 0usize;
    let mut failed = 0usize;
    for name in listing.lines().filter_map(|l| l.split_once('\t').map(|x| x.0))
        .filter_map(|f| f.strip_prefix("driver-").and_then(|s| s.strip_suffix(".hds")))
    {
        checked += 1;
        let path = format!("{}/driver-{}.hds", STATE, name);
        let ok = read_bounded(&path, 2 * pkg::LIMIT + 9).ok()
            .and_then(|b| {
                let store = pkg::Store::parse(&b, name, &key).ok()?;
                let sel = pkg::verify(store.selected(), &key).ok()?;
                (!st.is_revoked(&sha256(store.selected())) && !st.is_quarantined(name, sel.version)).then_some(())
            }).is_some();
        if !ok { failed += 1; println!("driver {}: verification failed", name); }
    }
    println!("HKOS_DRIVER_VERIFY checked={} failed={}", checked, failed);
    if failed > 0 { Err(format!("{} driver store record(s) failed verification", failed)) } else { Ok(()) }
}
fn driver_boot_check() -> Result<(), String> {
    use hkos_rt::driver_pkg as pkg;
    let Some(kstr) = option_env!("HKOS_DRIVER_PUBLIC_KEY") else { return Ok(()); };
    let key = pkg::key(kstr)?;
    let mut st = load_driver_state()?;
    let expired = st.tick_trials();
    if !expired.is_empty() {
        for (name, ver) in expired {
            st.quarantine(&name, ver);
            let path = format!("{}/driver-{}.hds", STATE, name);
            if let Ok(b) = read_bounded(&path, 2 * pkg::LIMIT + 9) {
                if let Ok(mut store) = pkg::Store::parse(&b, &name, &key) {
                    if store.rollback().is_ok() {
                        let _ = atomic_write(&path, &store.encode());
                    }
                }
            }
            log(&format!("HKOS_DRIVER_QUARANTINED {} version={} reason=boot-loop", name, ver));
        }
        save_driver_state(&st)?;
    }
    let inv = driver_inventory().unwrap_or_default();
    let active_set = driver_active_set();
    for (name, hw_key) in &st.bindings {
        if active_set.iter().any(|a| a == name) {
            continue;
        }
        let Some(row) = inv.lines().find(|r| r.split_once(' ').is_some_and(|(h, _)| h == hw_key)) else {
            continue;
        };
        let inst_id = row.split_once(' ').and_then(|(_, rest)| rest.rsplit_once(' ').map(|x| x.0)).unwrap_or("");
        let path = format!("{}/driver-{}.hds", STATE, name);
        if let Ok(b) = read_bounded(&path, 2 * pkg::LIMIT + 9) {
            if let Ok(store) = pkg::Store::parse(&b, name, &key) {
                if let Ok(sel) = pkg::verify(store.selected(), &key) {
                    if !st.is_quarantined(name, sel.version) {
                        let _ = driver_activate(name, hw_key, inst_id, sel.version, sel.image);
                    }
                }
            }
        }
    }
    Ok(())
}
fn driver_confirm(name: Option<&str>) -> Result<(), String> {
    let mut st = load_driver_state()?;
    match name {
        Some(n) => { st.confirm(n); }
        None => { st.confirm_all(); }
    }
    save_driver_state(&st)?;
    println!("HKOS_DRIVER_CONFIRMED");
    Ok(())
}
fn driver(args:&[&str])->Result<(),String>{
 use hkos_rt::driver_pkg as pkg;
 let key=pkg::key(option_env!("HKOS_DRIVER_PUBLIC_KEY").ok_or("No driver signing key provisioned in this build")?)?;
 let [action,arg]=args else{return Err("hk driver missing | inventory | list | auto [directory|https://...] | install <path|https://...> | status <name> | rollback <name> | pin <name> | unpin <name> | config ...".into())};
 match *action{
  "install"=>{
   let fname = arg.rsplit('/').next().unwrap_or(arg);
   write_driver_progress("downloading","manual",fname,fname,0);
   let incoming=if arg.starts_with("https://"){fetch(arg,pkg::LIMIT)}else if arg.starts_with('/') {read_bounded(arg,pkg::LIMIT).map_err(|e|format!("read driver: {}",errname(e)))}else{Err("use an absolute local path or HTTPS URL".into())};
   let incoming=match incoming{Ok(b)=>b,Err(e)=>{write_driver_progress("error","manual",fname,fname,0);return Err(e);}};
   write_driver_progress("downloading","manual",fname,fname,35);
   let pkg_info=match pkg::verify(&incoming,&key){Ok(p)=>p,Err(e)=>{write_driver_progress("error","manual",fname,fname,0);return Err(e.into());}};
   write_driver_progress("verifying","manual",pkg_info.name,fname,65);
   let state=load_driver_state()?;
   if state.is_revoked(&sha256(&incoming)){write_driver_progress("error","manual",pkg_info.name,fname,0);return Err("driver package is revoked".into());}
   if state.is_quarantined(pkg_info.name,pkg_info.version){write_driver_progress("error","manual",pkg_info.name,fname,0);return Err("driver version is quarantined; run 'hk driver unquarantine <name>' to clear".into());}
   let cfg=load_driver_config()?;
   if let Some(pv)=cfg.pinned_version(pkg_info.name){
    if pv!=pkg_info.version{write_driver_progress("error","manual",pkg_info.name,fname,0);return Err("driver is pinned by administrator; run 'hk driver unpin <name>' first".into());}
   }
   write_driver_progress("installing","manual",pkg_info.name,fname,85);
   let res=locked(|| publish_driver("install",pkg_info.name,&incoming,&key,false));
   match &res{
    Ok(())=>write_driver_progress("done","manual",pkg_info.name,fname,100),
    Err(_)=>write_driver_progress("error","manual",pkg_info.name,fname,0),
   }
   res
  }
  "activate" if pkg::valid(arg)=>{
   let path=format!("{}/driver-{}.hds",STATE,arg);
   let b=read_bounded(&path,2*pkg::LIMIT+9).map_err(|_|"driver not installed")?;
   let st=pkg::Store::parse(&b,arg,&key)?;
   let sel=pkg::verify(st.selected(),&key)?;
   let drv_state=load_driver_state()?;
   if drv_state.is_quarantined(arg,sel.version){return Err("driver version is quarantined".into());}
   let inv=driver_inventory().unwrap_or_default();
   let (hw_key,inst_id)=inv.lines().next().and_then(|r|r.split_once(' '))
    .map(|(h,rest)|(h,rest.rsplit_once(' ').map(|x|x.0).unwrap_or("")))
    .unwrap_or(("pci:0000:0000:0000",""));
   match driver_activate(arg,hw_key,inst_id,sel.version,sel.image) {
    Ok(())=>{println!("HKOS_DRIVER_ACTIVATED {} version={} active=yes",arg,sel.version);Ok(())}
    Err(e)=>{
     let mut drv_st=load_driver_state()?;
     drv_st.quarantine(arg,sel.version);
     let mut store=st;
     let rb=store.rollback().is_ok();
     let _=locked(||{if rb{atomic_write(&path,&store.encode())?;} save_driver_state(&drv_st)});
     println!("HKOS_DRIVER_QUARANTINED {} version={} rolled_back={}",arg,sel.version,rb);
     Err(format!("driver activation failed (errno {})",e))
    }
   }
  }
  "rollback"|"status" if pkg::valid(arg)=>locked(|| publish_driver(action,arg,&[],&key,false)),
  "pin" if pkg::valid(arg)=>{
   let path=format!("{}/driver-{}.hds",STATE,arg);
   let b=read_bounded(&path,2*pkg::LIMIT+9).map_err(|_|"driver not installed")?;
   let st=pkg::Store::parse(&b,arg,&key)?;
   let sel=pkg::verify(st.selected(),&key)?;
   let mut cfg=load_driver_config()?;
   cfg.pin(arg,sel.version)?;
   locked(|| save_driver_config(&cfg))?;
   println!("Pinned {} at version {}",arg,sel.version);
   Ok(())
  }
  "unpin" if pkg::valid(arg)=>{
   let mut cfg=load_driver_config()?;
   if !cfg.unpin(arg){return Err("driver is not pinned".into());}
   locked(|| save_driver_config(&cfg))?;
   println!("Unpinned {}",arg);
   Ok(())
  }
  "quarantine" if pkg::valid(arg)=>{
   let path=format!("{}/driver-{}.hds",STATE,arg);
   let b=read_bounded(&path,2*pkg::LIMIT+9).map_err(|_|"driver not installed")?;
   let mut store=pkg::Store::parse(&b,arg,&key)?;
   let sel=pkg::verify(store.selected(),&key)?;
   let ver=sel.version;
   let mut st=load_driver_state()?;
   st.quarantine(arg,ver);
   let rolled_back=store.rollback().is_ok();
   locked(||{
    if rolled_back{atomic_write(&path,&store.encode())?;}
    save_driver_state(&st)
   })?;
   println!("HKOS_DRIVER_QUARANTINED {} version={} rolled_back={}",arg,ver,rolled_back);
   Ok(())
  }
  "unquarantine" if pkg::valid(arg)=>{
   let mut st=load_driver_state()?;
   if !st.unquarantine(arg){return Err("driver is not quarantined".into());}
   locked(|| save_driver_state(&st))?;
   println!("Unquarantined {}",arg);
   Ok(())
  }
  _=>Err("invalid driver action or name".into())
 }
}
fn publish_driver(action:&str,name:&str,incoming:&[u8],key:&[u8;32],quiet:bool)->Result<(),String>{
 use hkos_rt::driver_pkg::{self as pkg,Store};
 let path=format!("{}/driver-{}.hds",STATE,name);
 let raw=match read_bounded(&path,2*pkg::LIMIT+9){
  Ok(b)=>Some(b),Err(-2)=>None,Err(e)=>return Err(format!("driver store: {}",errname(e)))
 };
 let old=raw.as_deref().map(|b|Store::parse(b,name,key)).transpose()?;
 let mut store=if action=="install"{Store::update(old.as_ref(),incoming,key)?}else{old.ok_or("driver not installed")?};
 if action=="rollback"{store.rollback()?;}
 if action!="status"{
  let data=store.encode();
  atomic_write(&path,&data)?;
  let check=read_bounded(&path,data.len()).map_err(|_|"driver readback failed")?;
  if check!=data{return Err("driver publication mismatch".into())}
 }
 let selected=pkg::verify(store.selected(),key)?;
 if action=="install" && !store.previous.is_empty() {
  if let Ok(mut drv_st)=load_driver_state() {
   drv_st.begin_trial(name,selected.version,2);
   let _=save_driver_state(&drv_st);
  }
 }
 let active_set = driver_active_set();
 let is_active = if active_set.iter().any(|a| a == name) { "yes" } else { "no" };
 if !quiet {println!("HKOS_DRIVER_STAGED {} version={} bytes={} rollback={} active={}",name,selected.version,selected.image.len(),store.rolled,is_active);}
 Ok(())
}
const DRIVER_PROGRESS: &str = "/var/lib/hk/driver-progress";

fn write_driver_progress(state: &str, device: &str, driver: &str, file: &str, pct: u8) {
 let body = format!("{}\n{}\n{}\n{}\n{}\n", state, device, driver, file, pct.min(100));
 let _ = write_all(DRIVER_PROGRESS, body.as_bytes());
}

// Network transfers never hold the package lock. The signature, digest,
// current device generation and existing selection are checked before publication.
fn repo_get(base:&str,file:&str,max:usize)->Result<Vec<u8>,String>{
 repo_get_with_progress(base, file, max, |_, _| {})
}
fn repo_get_with_progress(base:&str,file:&str,max:usize,mut on_progress:impl FnMut(u64,Option<u64>))->Result<Vec<u8>,String>{
 let path=format!("{}/{}",base.trim_end_matches('/'),file);
 if base.starts_with("https://") {
   let mut last=String::new();
   let mut partial=Vec::new();
   for attempt in 0..3{
    let off=(!partial.is_empty()).then_some(partial.len() as u64);
    let base_done = partial.len() as u64;
    match tls::get_range(&path,off,max,30_000,Family::Any,|done,total|{
     on_progress(base_done.saturating_add(done as u64), total.map(|t| base_done.saturating_add(t as u64)));
    }){
     Ok(r) if r.status==200=>return Ok(r.body),
     Ok(r) if r.status==206 && off.is_some()=>{
      if partial.len().saturating_add(r.body.len())>max{return Err("driver download exceeds limit".into())}
      partial.extend_from_slice(&r.body);
      if r.exact_length{return Ok(partial)}
      last=String::from("partial transfer incomplete");
     }
     Ok(r) if r.status<500=>return Err(format!("catalog HTTP {}",r.status)),
     Ok(r)=>last=format!("HTTP {}",r.status),
     Err(e)=>last=e,
    }
    if attempt<2{sleep_ms(500<<attempt)}
   }
   Err(last)
 }else if base.starts_with('/') {read_bounded(&path,max).map_err(|e|format!("{}: {}",file,errname(e)))}
 else {Err("driver repository requires HTTPS or absolute directory".into())}
}
fn auto_scan(base:&str,inventory:&str,quiet:bool)->Result<(),String>{
 use hkos_rt::{driver_catalog as cat,driver_pkg as pkg};
 need_root()?;
 let key=pkg::key(option_env!("HKOS_DRIVER_PUBLIC_KEY").ok_or("missing driver signing key")?)?;
 if inventory.is_empty(){return Ok(())}
 let cfg=load_driver_config()?;
 let is_online=base.starts_with("https://");
 if is_online {
  if !cfg.auto_online && option_env!("HKOS_DRIVER_REPOSITORY").is_none() {
   return Err("online driver updates require opt-in ('hk driver config online on')".into());
  }
  if cfg.metered_network && !cfg.allow_metered {
   return Err("online driver updates blocked on metered network".into());
  }
 }
 let catalog=repo_get(base,"index.hki",cat::MAX_INDEX)?;
 let parsed=cat::parse_catalog(&catalog,&key)?;
 let mut drv_state=load_driver_state()?;
 cat::validate_freshness(&parsed,time_unix().ok(),drv_state.catalog_serial,!is_online)?;
 if drv_state.merge_catalog(parsed.serial,&parsed.revocations) {
  let _=locked(|| save_driver_state(&drv_state));
 }
 let entries=&parsed.entries;
 let full_inv=driver_full_inventory().unwrap_or_default();
 let mut failed=false;
 for row in inventory.lines(){
   let Some((id,rest))=row.split_once(' ') else{continue};
   let inst_id=rest.rsplit_once(' ').map(|x|x.0).unwrap_or("");
   let subsys=full_inv.lines().find_map(|line|{
    let mut cols=line.split('\t');
    let (_hw,sub,iid)=(cols.next()?,cols.next()?,cols.next()?);
    if iid==inst_id && sub!="-" {Some(sub)} else {None}
   });
   let Some(entry)=cat::lookup(entries,id,subsys) else{continue};
   if drv_state.is_revoked(&entry.hash){
    if !quiet{println!("driver {}: catalog entry {} is revoked",id,entry.name);}
    failed=true; continue;
   }
   if cfg.pinned_version(entry.name).is_some(){
    if !quiet{println!("{} pinned by administrator, skipping auto-update",entry.name);}
    continue;
   }
   let path=format!("{}/driver-{}.hds",STATE,entry.name);
   let outcome=(||->Result<(),String>{
     match stat(&path){
      Ok(_)=>{let b=read_bounded(&path,2*pkg::LIMIT+9).map_err(|_|"driver store unreadable")?;
       let store = pkg::Store::parse(&b,entry.name,&key)?;
       let sel = pkg::verify(store.selected(),&key)?;
       if !drv_state.is_quarantined(entry.name, sel.version) && !driver_active_set().iter().any(|a| a == entry.name) {
        let act = driver_activate(entry.name, id, inst_id, sel.version, sel.image).is_ok();
        if act {
         let msg = format!("HKOS_DRIVER_AUTO {} {} staged active=yes", id, entry.name);
         if quiet{log(&msg)}else{println!("{}",msg)}
        }
       }
       if !quiet{println!("{} already staged, preserving selection",entry.name);}
       return Ok(())},
      Err(-2)=>{},Err(e)=>return Err(format!("store lookup {}",errname(e)))
     }
     write_driver_progress("downloading", id, entry.name, entry.file, 0);
     let mut last_pct = 0u8;
     let data=repo_get_with_progress(base,entry.file,pkg::LIMIT,|done,total|{
      if let Some(tot) = total.filter(|&t| t > 0) {
       let p = ((done.min(tot) * 55) / tot) as u8;
       if p > last_pct {
        last_pct = p;
        write_driver_progress("downloading", id, entry.name, entry.file, p);
       }
      }
     })?;
     write_driver_progress("verifying", id, entry.name, entry.file, 65);
     let pkg_info=pkg::verify(&data,&key)?;
     if sha256(&data)!=entry.hash || pkg_info.name!=entry.name{return Err("driver catalog mismatch".into())}
     if drv_state.is_revoked(&sha256(&data)){return Err("driver package is revoked".into())}
     if drv_state.is_quarantined(pkg_info.name,pkg_info.version){return Err("driver version is quarantined".into())}
     write_driver_progress("installing", id, entry.name, entry.file, 85);
     locked(||{
       if !matches!(stat(&path),Err(-2)){return Err("driver selection changed".into())}
       if !driver_inventory()?.lines().any(|v|v==row){return Err("device changed".into())}
       publish_driver("install",entry.name,&data,&key,quiet)
     })?;
     let activated = driver_activate(entry.name, id, inst_id, pkg_info.version, pkg_info.image).is_ok();
     if activated && drv_state.set_binding(entry.name, id) {
      let _ = locked(|| save_driver_state(&drv_state));
     }
     write_driver_progress("done", id, entry.name, entry.file, 100);
     let message=format!("HKOS_DRIVER_AUTO {} {} staged active={}",id,entry.name,if activated{"yes"}else{"no"});
     if quiet{log(&message)}else{println!("{}",message)}
     Ok(())
   })();
   if let Err(e)=outcome{
     write_driver_progress("error", id, entry.name, entry.file, 0);
     failed=true;
     let message=format!("driver {}: {}",id,e);
     if quiet{log(&message)}else{println!("{}",message)}
   }
 }
 if failed{Err("one or more driver packages unavailable".into())}else{Ok(())}
}
fn driver_watch()->Result<(),String>{
 if getuid()!=0{return Err("administrator required".into())}
 sleep_ms(500);
 let mut previous=String::new();
 let mut last_err: Option<String>=None;
 let mut retry=0u32;
 loop{
  let cfg=load_driver_config().unwrap_or_default();
  if let Ok(Some(base))=resolve_driver_repo(None,&cfg){
   let current=driver_inventory()?;
   if previous!=current || retry==0{
    if previous!=current{last_err=None;}
    retry=match auto_scan(&base,&current,true){
     Ok(())=>{last_err=None;1800},
     Err(e)=>{
      if last_err.as_deref()!=Some(e.as_str()){
       log(&format!("HKOS_DRIVER_SCAN {}",e));
       last_err=Some(e.clone());
      }
      if e.contains("cannot acquire package lock"){2}else{30}
     }
    };
    previous=current;
   }
  }
  sleep_ms(2000); retry=retry.saturating_sub(1);
 }
}
