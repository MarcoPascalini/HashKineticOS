// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Experimental host-only foreign image writes. Never changes the original.
//! Only ext4 root-directory file creation is implemented; other formats fail closed.
use crate::{copy_image, digest, invalid, open_image, Partial};
use std::{fs::{self, File, OpenOptions}, io::{self, Read, Seek, SeekFrom, Write}, path::{Path, PathBuf}, process::{Child, Command, Stdio}, time::{Duration, Instant}};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format { Ntfs, Ext4, Btrfs, Xfs }

/// Root-only creation deliberately excludes traversal, links, overwrites and
/// debugfs command syntax. Extend operations only with separate conformance tests.
pub fn validate_new_path(path: &str) -> io::Result<()> {
    let name = path.strip_prefix('/').ok_or_else(|| invalid("absolute root path required"))?;
    if name.is_empty() || name.len() > 200 || name == "." || name == ".."
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.') {
        return Err(invalid("only a single safe root-directory filename is supported"));
    }
    Ok(())
}

struct Work(PathBuf);
impl Drop for Work { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
struct ToolChild(Child);
impl Drop for ToolChild { fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); } }
fn work_dir(parent: &Path) -> io::Result<Work> {
    for i in 0..1000 {
        let p = parent.join(format!(".hkos-write-{}-{i}", std::process::id()));
        let builder = fs::DirBuilder::new();
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = builder;
            builder.mode(0o700);
            builder
        };
        match builder.create(&p) {
            Ok(()) => return Ok(Work(p)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(invalid("no exclusive staging directory available"))
}

/// Administrator-installed tools are trusted host dependencies, not image data.
/// Explicit absolute paths avoid PATH lookup from the untrusted staging directory.
pub struct Ext4Tools { pub debugfs: PathBuf, pub e2fsck: PathBuf }
impl Ext4Tools {
    fn run(&self, tool: &Path, args: &[&str], work: &Path) -> io::Result<String> {
        if !tool.is_absolute() || !tool.is_file() { return Err(invalid("absolute installed tool path required")); }
        let stdout = work.join("tool-out"); let stderr = work.join("tool-err");
        let mut child = ToolChild(Command::new(tool).args(args).current_dir(work).env("LC_ALL", "C")
            .stdin(Stdio::null()).stdout(File::create(&stdout)?).stderr(File::create(&stderr)?).spawn()?);
        let started = Instant::now();
        let status = loop {
            if let Some(s) = child.0.try_wait()? { break s; }
            if fs::metadata(&stdout)?.len() > 1024 * 1024 || fs::metadata(&stderr)?.len() > 1024 * 1024 {
                return Err(invalid("reference tool output limit exceeded"));
            }
            if started.elapsed() > Duration::from_secs(60) {
                return Err(invalid("reference tool timed out; image not published"));
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let mut text = String::new();
        for p in [&stdout, &stderr] {
            let mut b = Vec::new(); File::open(p)?.take(1024 * 1024 + 1).read_to_end(&mut b)?;
            if b.len() > 1024 * 1024 { return Err(invalid("reference tool output limit exceeded")); }
            text.push_str(&String::from_utf8_lossy(&b));
        }
        if !status.success() { return Err(invalid("reference check/tool failed; staged image discarded")); }
        Ok(text)
    }
    fn check(&self, image: &str, work: &Path) -> io::Result<()> {
        self.run(&self.e2fsck, &["-f", "-n", image], work)?; Ok(())
    }
}

fn ext4_clean(file: &mut File) -> io::Result<()> {
    let mut sb = [0u8; 1024]; file.seek(SeekFrom::Start(1024))?; file.read_exact(&mut sb)?;
    let u16at = |o| u16::from_le_bytes([sb[o],sb[o+1]]);
    let u32at = |o| u32::from_le_bytes([sb[o],sb[o+1],sb[o+2],sb[o+3]]);
    if u16at(56) != 0xef53 { return Err(invalid("not an ext4 whole-filesystem image")); }
    if u16at(58) != 1 || u32at(96) & 4 != 0 { return Err(invalid("dirty/error/recovery-required ext4 refused")); }
    // Permit only feature combinations present in the tested default ext4
    // corpus. Unknown, read-only, recovery-required and security-sensitive
    // layouts must never be silently made writable by a newer reference tool.
    if u32at(92) & !0x103c != 0 || u32at(96) & !0x22c2 != 0
        || u32at(100) & !0x046b != 0 {
        return Err(invalid("unsupported ext4 write features"));
    }
    Ok(())
}

/// Create one file (uid/gid 0, mode 0600) in a NEW checked ext4 image.
/// The original image is the rollback copy. Never overwrite existing files.
pub fn create_file(format: Format, source: &Path, output: &Path, payload: &Path,
    new_path: &str, tools: &Ext4Tools) -> io::Result<([u8;32],[u8;32])> {
    if format != Format::Ext4 { return Err(invalid("this filesystem's write backend is not validated; writes refused")); }
    validate_new_path(new_path)?;
    match fs::symlink_metadata(output) {
        Ok(_) => return Err(invalid("destination already exists; overwrites are forbidden")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    let mut original = open_image(source)?; ext4_clean(&mut original)?;
    let original_hash = digest(&mut original)?;
    let mut data = open_image(payload)?;
    if data.metadata()?.len() > 8*1024*1024 { return Err(invalid("payload exceeds experimental 8 MiB limit")); }
    let payload_hash = digest(&mut data)?;
    let parent = output.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let work = work_dir(&fs::canonicalize(parent)?)?;
    let stage = work.0.join("stage.img");
    // copy_image uses a separately locked handle; release and reopen only after
    // its verified copy, then retain the original lock during all mutations.
    drop(original);
    copy_image(source, &stage, Some(original_hash))?;
    let mut original = open_image(source)?;
    if digest(&mut original)? != original_hash { return Err(invalid("source changed before write transaction")); }
    let stage_text = stage.to_str().ok_or_else(|| invalid("non-UTF8 staging path"))?;
    tools.check(stage_text, &work.0)?;
    let stat = tools.run(&tools.debugfs, &["-R", &format!("stat {new_path}"), stage_text], &work.0)?;
    if !stat.contains("File not found by ext2_lookup") { return Err(invalid("destination exists or lookup is ambiguous")); }
    let root_stat = tools.run(&tools.debugfs, &["-R", "stat /", stage_text], &work.0)?;
    if !root_stat.contains("Type: directory") || !root_stat.contains("Flags: 0x80000") {
        return Err(invalid("root inode layout/flags are outside the validated write corpus"));
    }
    let payload_copy = work.0.join("payload");
    let mut opts = OpenOptions::new(); opts.write(true).create_new(true);
    #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; opts.mode(0o600); }
    let mut saved = opts.open(&payload_copy)?; data.seek(SeekFrom::Start(0))?;
    io::copy(&mut data, &mut saved)?; saved.flush()?; saved.sync_all()?; drop(saved);
    if digest(&mut data)? != payload_hash { return Err(invalid("payload changed during staging")); }
    tools.run(&tools.debugfs, &["-w", "-R", &format!("write payload {new_path}"), stage_text], &work.0)?;
    tools.run(&tools.debugfs, &["-w", "-R", &format!("set_inode_field {new_path} mode 0100600"), stage_text], &work.0)?;
    tools.check(stage_text, &work.0)?;
    let stat = tools.run(&tools.debugfs, &["-R", &format!("stat {new_path}"), stage_text], &work.0)?;
    if !stat.contains("Type: regular") || !stat.contains("Mode:  0600") {
        return Err(invalid("created file metadata failed readback"));
    }
    tools.run(&tools.debugfs, &["-R", &format!("dump {new_path} readback"), stage_text], &work.0)?;
    let mut readback = open_image(&work.0.join("readback"))?;
    if digest(&mut readback)? != payload_hash { return Err(invalid("filesystem payload readback mismatch")); }
    let mut staged = OpenOptions::new().read(true).write(true).open(&stage)?;
    staged.sync_all()?; ext4_clean(&mut staged)?; let edited_hash = digest(&mut staged)?;
    if digest(&mut original)? != original_hash { return Err(invalid("original changed; output not published")); }
    // Never replace an existing/racing output. The staging directory owns all
    // intermediate writes; interruption leaves the original recoverable.
    fs::hard_link(&stage, output)?;
    let published = Partial(output.to_path_buf());
    let mut check = open_image(output)?;
    if digest(&mut check)? != edited_hash { return Err(invalid("published image readback failed")); }
    #[cfg(unix)] { File::open(parent)?.sync_all()?; }
    std::mem::forget(published);
    Ok((original_hash, edited_hash))
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn paths_cannot_inject_commands_or_traverse_links() {
        assert!(validate_new_path("/hkos-test.txt").is_ok());
        for p in ["/dir/a", "/../a", "/a;rm", "/a\nrm", "/a b", "/a\"", "/", "relative"] {
            assert!(validate_new_path(p).is_err(), "{p:?}");
        }
    }
    #[test] fn unvalidated_filesystems_cannot_write() {
        let tools = Ext4Tools { debugfs: "/missing".into(), e2fsck: "/missing".into() };
        for format in [Format::Ntfs, Format::Btrfs, Format::Xfs] {
            assert!(create_file(format,Path::new("missing"),Path::new("out"),Path::new("payload"),"/x",&tools).is_err());
        }
        assert!(!Path::new("out").exists());
    }
}