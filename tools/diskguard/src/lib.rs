// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Offline regular-image backup and recovery. Never opens physical disks for
//! writing and never overwrites an existing destination. Digests establish
//! integrity against a separately trusted hash, not authenticity or encryption.
use sha2::{Digest, Sha256};
pub mod foreign_write;
use std::{fs::{self, File, OpenOptions}, io::{self, Read, Seek, SeekFrom, Write}, path::{Path, PathBuf}};

fn invalid(message: &str) -> io::Error { io::Error::new(io::ErrorKind::InvalidInput, message) }
fn open_image(path: &Path) -> io::Result<File> {
    let m = fs::symlink_metadata(path)?;
    if !m.file_type().is_file() { return Err(invalid("only offline regular image files are allowed")); }
    let mut options = OpenOptions::new(); options.read(true);
    #[cfg(unix)] {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)] {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000).share_mode(1); // OPEN_REPARSE_POINT, read sharing only
    }
    let file = options.open(path)?;
    let opened = file.metadata()?;
    if !opened.file_type().is_file() || opened.len() == 0 {
        return Err(invalid("empty images, special files and reparse points are refused"));
    }
    file.try_lock().map_err(|e| io::Error::other(format!("image is busy: {e}")))?;
    Ok(file)
}
fn digest(file: &mut File) -> io::Result<[u8; 32]> {
    file.seek(SeekFrom::Start(0))?;
    let mut hash = Sha256::new(); let mut buffer = vec![0u8; 1024 * 1024];
    loop { let n = file.read(&mut buffer)?; if n == 0 { break; } hash.update(&buffer[..n]); }
    Ok(hash.finalize().into())
}
pub fn hex(hash: &[u8; 32]) -> String { hash.iter().map(|b| format!("{b:02x}")).collect() }
pub fn parse_hash(text: &str) -> io::Result<[u8; 32]> {
    if text.len() != 64 || !text.is_ascii() { return Err(invalid("expected a 64-digit SHA-256 digest")); }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&text[i*2..i*2+2], 16).map_err(|_| invalid("invalid SHA-256 digest"))?;
    }
    Ok(out)
}
pub fn verify(path: &Path, expected: [u8; 32]) -> io::Result<()> {
    let mut file = open_image(path)?;
    if digest(&mut file)? != expected { return Err(invalid("image checksum mismatch")); }
    Ok(())
}
struct Partial(PathBuf);
impl Drop for Partial { fn drop(&mut self) { let _ = fs::remove_file(&self.0); } }
/// Produces a new image. For recovery, `expected` must come from a trusted
/// pre-damage backup record. The source remains untouched even on failure.
pub fn copy_image(source: &Path, destination: &Path, expected: Option<[u8; 32]>) -> io::Result<[u8; 32]> {
    let mut input = open_image(source)?;
    let before = input.metadata()?;
    let original = digest(&mut input)?;
    if expected.is_some_and(|h| h != original) { return Err(invalid("backup checksum mismatch; recovery refused")); }
    if fs::symlink_metadata(destination).is_ok() { return Err(invalid("destination already exists; overwrites are forbidden")); }
    let name = destination.file_name().ok_or_else(|| invalid("invalid destination"))?;
    let mut partial_name = name.to_os_string(); partial_name.push(".hkos-partial");
    let temp = destination.with_file_name(partial_name);
    let mut options = OpenOptions::new(); options.read(true).write(true).create_new(true);
    #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
    let mut output = options.open(&temp)?;
    let cleanup = Partial(temp.clone());
    output.try_lock().map_err(|e| io::Error::other(format!("output lock failed: {e}")))?;
    input.seek(SeekFrom::Start(0))?;
    let copied = io::copy(&mut input, &mut output)?;
    output.flush()?; output.sync_all()?;
    if copied != before.len() || digest(&mut output)? != original || digest(&mut input)? != original
        || input.metadata()?.modified()? != before.modified()? {
        return Err(invalid("image changed or copy failed verification; output not published"));
    }
    // Hard-link publication cannot replace a racing destination, unlike rename.
    fs::hard_link(&temp, destination)?;
    drop(output); drop(cleanup);
    #[cfg(unix)] {
        let parent = destination.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        File::open(parent)?.sync_all()?;
    }
    Ok(original)
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    struct Dir(PathBuf);
    impl Dir {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!("hkos-diskguard-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            fs::create_dir(&p).unwrap(); Self(p)
        }
        fn path(&self, name: &str) -> PathBuf { self.0.join(name) }
    }
    impl Drop for Dir { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
    #[test] fn recovery_preserves_damaged_original() {
        let d = Dir::new(); let original = d.path("disk.img"); let backup = d.path("backup.img"); let recovered = d.path("recovered.img");
        let bytes = vec![0x35; 2 * 1024 * 1024 + 123]; fs::write(&original, &bytes).unwrap();
        let hash = copy_image(&original, &backup, None).unwrap();
        fs::write(&original, b"damaged disk").unwrap();
        copy_image(&backup, &recovered, Some(hash)).unwrap();
        assert_eq!(fs::read(&recovered).unwrap(), bytes);
        assert_eq!(fs::read(&original).unwrap(), b"damaged disk"); verify(&recovered, hash).unwrap();
    }
    #[test] fn security_corrupt_backup_is_never_published() {
        let d = Dir::new(); let p = d.path("backup.img"); fs::write(&p, b"corrupt").unwrap();
        assert!(copy_image(&p, &d.path("restored.img"), Some([0; 32])).is_err());
        assert!(!d.path("restored.img").exists());
    }
    #[test] fn safety_existing_destination_is_never_overwritten() {
        let d = Dir::new(); fs::write(d.path("source.img"), b"source").unwrap(); fs::write(d.path("keep.img"), b"keep").unwrap();
        assert!(copy_image(&d.path("source.img"), &d.path("keep.img"), None).is_err());
        assert_eq!(fs::read(d.path("keep.img")).unwrap(), b"keep");
    }
    #[test] fn safety_interrupted_partial_is_not_overwritten() {
        let d = Dir::new(); fs::write(d.path("source.img"), b"source").unwrap(); fs::write(d.path("new.img.hkos-partial"), b"interrupted").unwrap();
        assert!(copy_image(&d.path("source.img"), &d.path("new.img"), None).is_err());
        assert!(!d.path("new.img").exists()); assert_eq!(fs::read(d.path("new.img.hkos-partial")).unwrap(), b"interrupted");
    }
    #[test] fn security_busy_image_is_refused() {
        let d = Dir::new(); fs::write(d.path("source.img"), b"source").unwrap(); let _locked = open_image(&d.path("source.img")).unwrap();
        assert!(copy_image(&d.path("source.img"), &d.path("new.img"), None).is_err());
    }
    #[cfg(unix)]
    #[test] fn security_symlink_and_device_are_refused() {
        use std::os::unix::fs::symlink;
        let d = Dir::new(); fs::write(d.path("source.img"), b"source").unwrap(); symlink(d.path("source.img"), d.path("link.img")).unwrap();
        assert!(open_image(&d.path("link.img")).is_err()); assert!(open_image(Path::new("/dev/null")).is_err());
    }
}