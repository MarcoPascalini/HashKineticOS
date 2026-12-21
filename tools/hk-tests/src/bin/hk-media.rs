// Build a flat, signed Bookworm package directory with the guest resolver.
// No package is executed. Network access is opt-in and HTTPS-only.
use hk_tests::{debpkg, debx, hkpkg, pgp};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const MIRROR: &str = "https://deb.debian.org/debian";
const INDEX: &str = "main/binary-amd64/Packages.gz";
const MAX: u64 = 256 << 20;

fn read(path: &Path, max: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let file = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    file.take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > max {
        return Err(format!("{} exceeds size limit", path.display()));
    }
    Ok(bytes)
}
fn get(remote: &str, max: u64) -> Result<Vec<u8>, String> {
    let output = Command::new("curl")
        .args([
            "--disable",
            "--fail",
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--connect-timeout",
            "15",
            "--max-time",
            "240",
            "--retry",
            "2",
            "--max-filesize",
            &max.to_string(),
            &format!("{MIRROR}/{remote}"),
        ])
        .output()
        .map_err(|e| format!("start curl: {e}"))?;
    if !output.status.success() || output.stdout.len() as u64 > max {
        return Err(format!(
            "download {remote}: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(output.stdout)
}
// Never overwrite user files or expose incomplete archives under the final name.
fn publish(path: &Path, data: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension(format!("part-{}", std::process::id()));
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    let result = (|| {
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        if path.try_exists()? {
            return Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists));
        }
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result.map_err(|e| format!("publish {}: {e}", path.display()))
}
fn acquire(
    dir: &Path,
    file: &str,
    remote: &str,
    max: u64,
    download: bool,
    caches: &[std::path::PathBuf],
    mut validate: impl FnMut(&[u8]) -> Result<(), String>,
) -> Result<Vec<u8>, String> {
    let path = dir.join(file);
    if path.try_exists().map_err(|e| e.to_string())? {
        let bytes = read(&path, max)?;
        validate(&bytes)?;
        return Ok(bytes);
    }
    for cache in caches {
        let source = cache.join(file);
        if !source
            .try_exists()
            .map_err(|e| format!("{}: {e}", source.display()))?
        {
            continue;
        }
        match read(&source, max).and_then(|b| {
            validate(&b)?;
            Ok(b)
        }) {
            Ok(bytes) => {
                publish(&path, &bytes)?;
                println!("Imported {}", source.display());
                return Ok(bytes);
            }
            Err(e) => eprintln!("Skipping {}: {e}", source.display()),
        }
    }
    if !download {
        return Err(format!("missing {file} ({MIRROR}/{remote})"));
    }
    let bytes = get(remote, max)?;
    validate(&bytes)?;
    publish(&path, &bytes)?;
    Ok(bytes)
}
fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1).peekable();
    let usage = "usage: hk-media [--download] [--cache DIRECTORY]... DIRECTORY PACKAGE...";
    let mut download = false;
    let mut caches = Vec::new();
    while let Some(flag) = args.peek().filter(|v| v.starts_with("--")) {
        match flag.as_str() {
            "--download" => {
                args.next();
                download = true;
            }
            "--cache" => {
                args.next();
                let cache = std::path::PathBuf::from(args.next().ok_or(usage)?);
                if !cache.is_dir() {
                    return Err(format!("invalid cache directory {}", cache.display()));
                }
                caches.push(cache);
            }
            _ => return Err(usage.into()),
        }
    }
    let folder = args.next().ok_or(usage)?;
    let names: Vec<_> = args.collect();
    if names.is_empty()
        || names.iter().any(|n| {
            n.is_empty()
                || !n.as_bytes()[0].is_ascii_alphanumeric()
                || !n
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"+.-".contains(&c))
        })
    {
        return Err(usage.into());
    }
    let dir = Path::new(&folder);
    if download || !caches.is_empty() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    let mut keys = pgp::keyring(include_bytes!("../../../../user/keys/archive-key-12.asc"))
        .map_err(|e| format!("{e:?}"))?;
    keys.extend(
        pgp::keyring(include_bytes!("../../../../user/keys/release-12.asc"))
            .map_err(|e| format!("{e:?}"))?,
    );
    let mut signed = None;
    acquire(
        dir,
        "InRelease",
        "dists/bookworm/InRelease",
        2 << 20,
        download,
        &caches,
        |bytes| {
            let text = pgp::verify_inrelease(bytes, &keys, now, &[])
                .map_err(|e| format!("release signature: {e:?}"))?;
            if !text.lines().any(|s| s.trim_end() == "Codename: bookworm") {
                return Err("wrong release".into());
            }
            signed = hkpkg::release_sha256(&text).and_then(|v| {
                v.into_iter()
                    .find(|e| e.path == INDEX && e.size > 0 && e.size < MAX)
            });
            signed
                .as_ref()
                .map(|_| ())
                .ok_or_else(|| "missing signed index".into())
        },
    )?;
    let entry = signed.ok_or("no index")?;
    let bytes = acquire(
        dir,
        "Packages.gz",
        &format!("dists/bookworm/{INDEX}"),
        entry.size,
        download,
        &caches,
        |b| {
            if !hkpkg::check_download(&entry, b.len() as u64, &Sha256::digest(b).into()) {
                return Err("signed index mismatch".into());
            }
            Ok(())
        },
    )?;
    let plain = debx::gunzip(&bytes, MAX as usize).map_err(|e| format!("index: {e:?}"))?;
    let text = hkpkg::trim_index(std::str::from_utf8(&plain).map_err(|e| e.to_string())?);
    drop(plain);
    let idx = hkpkg::Index::for_arch(
        debpkg::parse_stanzas(&text).ok_or("invalid index")?,
        "amd64",
    );
    let requested: Vec<_> = names.iter().map(String::as_str).collect();
    let plan = hkpkg::plan(&idx, &requested, &hkpkg::Installed::default())
        .map_err(|e| format!("dependencies: {e:?}"))?;
    let mut failed = 0;
    let mut seen = BTreeSet::new();
    for p in &plan {
        let file = p
            .filename
            .rsplit('/')
            .next()
            .ok_or("invalid archive path")?;
        if !seen.insert(file.to_ascii_lowercase())
            || !p.filename.starts_with("pool/")
            || !p
                .filename
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"/.+_~-".contains(&c))
            || p.size >= 128 << 20
        {
            return Err(format!("unsupported media entry {}", p.filename));
        }
        let result = acquire(dir, file, &p.filename, p.size, download, &caches, |b| {
            if b.len() as u64 != p.size || Sha256::digest(b).as_slice() != p.sha256 {
                return Err(format!("signed archive mismatch: {file}"));
            }
            let archive =
                debx::read_deb(b, &debx::DEFAULT_LIMITS).map_err(|e| format!("{file}: {e:?}"))?;
            if archive.control.get("Package") != Some(p.package.as_str())
                || archive.control.get("Version") != Some(p.version.as_str())
                || !matches!(archive.control.get("Architecture"), Some("amd64" | "all"))
            {
                return Err(format!("wrong archive identity: {file}"));
            }
            Ok(())
        });
        match result {
            Ok(_) => println!("Verified {file}"),
            Err(e) => {
                eprintln!("{e}");
                failed += 1;
            }
        }
    }
    if failed != 0 {
        return Err(format!(
            "{failed} of {} packages missing or unusable",
            plan.len()
        ));
    }
    println!(
        "Verified {} archives. In HKOS run hk offline /mnt/disk0p1 {} (adjust mount path).",
        plan.len(),
        names.join(" ")
    );
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("hk-media: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cache_fallback_and_destination_integrity() {
        let root = std::env::temp_dir().join(format!(
            "hk-media-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let caches = [root.join("bad"), root.join("good")];
        for cache in &caches {
            fs::create_dir(cache).unwrap();
        }
        fs::write(caches[0].join("sample"), b"bad").unwrap();
        fs::write(caches[1].join("sample"), b"good").unwrap();
        let load = |sources: &[std::path::PathBuf]| {
            acquire(&root, "sample", "unused", 4, false, sources, |b| {
                if b == b"good" {
                    Ok(())
                } else {
                    Err("invalid".into())
                }
            })
        };
        assert!(load(&caches[..1]).is_err());
        assert!(!root.join("sample").exists());
        assert_eq!(load(&caches).unwrap(), b"good");
        assert_eq!(load(&[]).unwrap(), b"good");
        fs::write(root.join("sample"), b"bad").unwrap();
        assert!(load(&caches).is_err());
        assert_eq!(fs::read(root.join("sample")).unwrap(), b"bad");
        fs::remove_dir_all(root).unwrap();
    }
}
