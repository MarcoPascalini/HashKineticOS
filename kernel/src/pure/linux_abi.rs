// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Linux x86-64 personality, pure parts (host-tested): which ELF files are Linux programs, how a
//! position-independent program and its interpreter are laid out, the System V initial stack
//! (argc/argv/envp/auxv), and the Linux `struct stat` / `linux_dirent64` / `utsname` byte layouts.
//! The kernel side (linux.rs) only maps memory and moves bytes according to these plans.
use alloc::string::String;
use alloc::vec::Vec;

pub const PT_LOAD: u32 = 1; pub const PT_INTERP: u32 = 3; pub const PT_PHDR: u32 = 6; pub const PT_GNU_STACK: u32 = 0x6474_e551;
pub const ET_EXEC: u16 = 2; pub const ET_DYN: u16 = 3;
pub const PAGE: u64 = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seg { pub vaddr: u64, pub memsz: u64, pub filesz: u64, pub offset: u64, pub flags: u32 }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RobustListHead { pub first: u64, pub futex_offset: i64, pub pending: u64 }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image { pub etype: u16, pub entry: u64, pub phoff: u64, pub phnum: u16, pub phentsize: u16, pub segs: Vec<Seg>,
    pub interp: Option<String>, pub phdr_vaddr: Option<u64>, pub linux_markers: bool, pub lo: u64, pub hi: u64 }

#[derive(Debug, PartialEq, Eq)]
pub enum ElfError { NotElf, NotX86_64, BadHeader, BadSegment, NoLoad, FixedAddressBelowUserBase, BadInterp }

fn u16le(b: &[u8], o: usize) -> Option<u16> { Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?)) }
fn u32le(b: &[u8], o: usize) -> Option<u32> { Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?)) }
fn u64le(b: &[u8], o: usize) -> Option<u64> { Some(u64::from_le_bytes(b.get(o..o + 8)?.try_into().ok()?)) }

pub fn parse_robust_list_head(bytes: &[u8], compat32: bool) -> Option<RobustListHead> {
    if compat32 {
        Some(RobustListHead {
            first: u32le(bytes, 0)? as u64,
            futex_offset: u32le(bytes, 4)? as i32 as i64,
            pending: u32le(bytes, 8)? as u64,
        })
    } else {
        Some(RobustListHead {
            first: u64le(bytes, 0)?,
            futex_offset: u64le(bytes, 8)? as i64,
            pending: u64le(bytes, 16)?,
        })
    }
}

pub fn parse_robust_list_next(bytes: &[u8], compat32: bool) -> Option<u64> {
    if compat32 { Some(u32le(bytes, 0)? as u64) } else { u64le(bytes, 0) }
}

/// Parse and bound-check a 64-bit little-endian x86-64 ELF executable or shared object.
pub fn parse(b: &[u8]) -> Result<Image, ElfError> {
    parse_from_header(b, b.len() as u64)
}
pub fn parse_from_header(b: &[u8], file_len: u64) -> Result<Image, ElfError> {
    if b.len() < 64 || &b[..4] != b"\x7fELF" { return Err(ElfError::NotElf); }
    if b[4] != 2 || b[5] != 1 || b[6] != 1 { return Err(ElfError::BadHeader); }
    let h = ElfError::BadHeader;
    let etype = u16le(b, 16).ok_or(ElfError::BadHeader)?;
    if u16le(b, 18) != Some(62) { return Err(ElfError::NotX86_64); }
    if etype != ET_EXEC && etype != ET_DYN { return Err(h); }
    let entry = u64le(b, 24).ok_or(ElfError::BadHeader)?;
    let phoff = u64le(b, 32).ok_or(ElfError::BadHeader)?;
    let phentsize = u16le(b, 54).ok_or(ElfError::BadHeader)?;
    let phnum = u16le(b, 56).ok_or(ElfError::BadHeader)?;
    if phentsize != 56 || phnum == 0 || phnum > 128 { return Err(ElfError::BadHeader); }
    let end = phoff.checked_add(56 * phnum as u64).ok_or(ElfError::BadHeader)?;
    if end > b.len() as u64 { return Err(ElfError::BadHeader); }
    let mut segs = Vec::new(); let mut interp = None; let mut phdr = None; let mut markers = b[7] == 3;
    for i in 0..phnum as usize {
        let o = phoff as usize + i * 56;
        let typ = u32le(b, o).unwrap(); let flags = u32le(b, o + 4).unwrap();
        let (off, va, fsz, msz, align) = (u64le(b, o + 8).unwrap(), u64le(b, o + 16).unwrap(), u64le(b, o + 32).unwrap(), u64le(b, o + 40).unwrap(), u64le(b, o + 48).unwrap());
        match typ {
            PT_LOAD => {
                if fsz > msz || off.checked_add(fsz).is_none_or(|e| e > file_len) || va.checked_add(msz).is_none_or(|e| e > 1 << 46) { return Err(ElfError::BadSegment); }
                if align > 1 && (va % PAGE) != (off % PAGE) { return Err(ElfError::BadSegment); }
                if msz > 0 { segs.push(Seg { vaddr: va, memsz: msz, filesz: fsz, offset: off, flags }); }
            }
            PT_INTERP => {
                markers = true;
                let s = b.get(off as usize..off.checked_add(fsz).ok_or(ElfError::BadInterp)? as usize).ok_or(ElfError::BadInterp)?;
                let s = s.strip_suffix(&[0]).ok_or(ElfError::BadInterp)?;
                let s = core::str::from_utf8(s).map_err(|_| ElfError::BadInterp)?;
                if !s.starts_with('/') || s.len() > 255 || s.contains('\0') { return Err(ElfError::BadInterp); }
                interp = Some(String::from(s));
            }
            PT_PHDR => phdr = Some(va),
            PT_GNU_STACK => markers = true,
            _ => {}
        }
    }
    if segs.is_empty() { return Err(ElfError::NoLoad); }
    segs.sort_by_key(|s| s.vaddr);
    for w in segs.windows(2) { if align_up(w[0].vaddr + w[0].memsz) > w[1].vaddr & !(PAGE - 1) { return Err(ElfError::BadSegment); } }
    let lo = segs[0].vaddr & !(PAGE - 1);
    let hi = segs.iter().map(|s| align_up(s.vaddr + s.memsz)).max().unwrap();
    // Without PT_PHDR the headers are visible only if a segment maps file offset `phoff`.
    let phdr_vaddr = phdr.or_else(|| segs.iter().find(|s| s.offset <= phoff && end <= s.offset + s.filesz).map(|s| s.vaddr + (phoff - s.offset)));
    Ok(Image { etype, entry, phoff, phnum, phentsize, segs, interp, phdr_vaddr, linux_markers: markers, lo, hi })
}

pub fn align_up(v: u64) -> u64 { (v + PAGE - 1) & !(PAGE - 1) }

/// HKOS native programs are fixed-address ET_EXEC files with no Linux markers; anything with a
/// GNU/Linux OS ABI, an interpreter or a PT_GNU_STACK note runs under the Linux personality.
pub fn is_linux(img: &Image) -> bool { img.linux_markers }

/// Choose the load bias: PIE/shared objects go at `base` (page aligned); fixed executables must
/// already lie inside the user range (the first 64 KiB stay unmapped to catch NULL dereferences).
pub fn bias(img: &Image, base: u64, user_base: u64) -> Result<u64, ElfError> {
    if img.etype == ET_DYN { return Ok((base & !(PAGE - 1)).wrapping_sub(img.lo)); }
    if img.lo < user_base { return Err(ElfError::FixedAddressBelowUserBase); }
    Ok(0)
}

pub mod at {
    pub const NULL: u64 = 0; pub const PHDR: u64 = 3; pub const PHENT: u64 = 4; pub const PHNUM: u64 = 5; pub const PAGESZ: u64 = 6;
    pub const BASE: u64 = 7; pub const FLAGS: u64 = 8; pub const ENTRY: u64 = 9; pub const UID: u64 = 11; pub const EUID: u64 = 12;
    pub const GID: u64 = 13; pub const EGID: u64 = 14; pub const PLATFORM: u64 = 15; pub const HWCAP: u64 = 16; pub const CLKTCK: u64 = 17;
    pub const SECURE: u64 = 23; pub const RANDOM: u64 = 25; pub const HWCAP2: u64 = 26; pub const EXECFN: u64 = 31;
}

/// Build the initial process stack that ends at `top` (16-byte aligned). Returns the bytes to copy
/// to `top - bytes.len()` and the starting `rsp` (pointing at argc, 16-byte aligned).
pub fn initial_stack(top: u64, argv: &[&str], envp: &[&str], auxv: &[(u64, u64)], random: &[u8; 16], execfn: &str) -> Option<(Vec<u8>, u64)> {
    if top % 16 != 0 || argv.len() > 4096 || envp.len() > 4096 { return None; }
    // Strings area (top-down): random bytes, platform, execfn, env, args.
    let mut strings: Vec<u8> = Vec::new();
    let mut offs: Vec<usize> = Vec::new(); // offsets inside `strings`
    let push = |s: &[u8], strings: &mut Vec<u8>| { let o = strings.len(); strings.extend_from_slice(s); strings.push(0); o };
    for a in argv { offs.push(push(a.as_bytes(), &mut strings)); }
    for e in envp { offs.push(push(e.as_bytes(), &mut strings)); }
    let fn_off = push(execfn.as_bytes(), &mut strings);
    let plat_off = push(b"x86_64", &mut strings);
    let rnd_off = strings.len(); strings.extend_from_slice(random);
    if strings.len() > 128 * 1024 { return None; }
    let str_base = (top - strings.len() as u64) & !15;
    let mut aux: Vec<(u64, u64)> = auxv.iter().copied().filter(|(k, _)| *k != at::NULL && *k != at::RANDOM && *k != at::EXECFN && *k != at::PLATFORM).collect();
    aux.push((at::RANDOM, str_base + rnd_off as u64)); aux.push((at::EXECFN, str_base + fn_off as u64));
    aux.push((at::PLATFORM, str_base + plat_off as u64)); aux.push((at::NULL, 0));
    let words = 1 + argv.len() + 1 + envp.len() + 1 + aux.len() * 2;
    let rsp = (str_base - words as u64 * 8) & !15;
    let mut v: Vec<u64> = Vec::with_capacity(words);
    v.push(argv.len() as u64);
    for o in &offs[..argv.len()] { v.push(str_base + *o as u64); } v.push(0);
    for o in &offs[argv.len()..] { v.push(str_base + *o as u64); } v.push(0);
    for (k, x) in aux { v.push(k); v.push(x); }
    let mut out = alloc::vec![0u8; (top - rsp) as usize];
    for (i, w) in v.iter().enumerate() { out[i * 8..i * 8 + 8].copy_from_slice(&w.to_le_bytes()); }
    let so = (str_base - rsp) as usize; out[so..so + strings.len()].copy_from_slice(&strings);
    Some((out, rsp))
}

/// Split an HKOS argument blob (as typed in the shell) into argv words. Single quotes are literal,
/// double quotes group words and honour \\ and \" escapes, like a POSIX shell's basic quoting.
pub fn split_args(args: &[u8]) -> Vec<String> {
    let s = core::str::from_utf8(args).unwrap_or("");
    let mut out = Vec::new(); let mut cur = String::new(); let mut word = false;
    let mut it = s.chars().peekable(); let mut q: Option<char> = None;
    while let Some(c) = it.next() {
        match (q, c) {
            (None, '\0') | (None, ' ') | (None, '\t') | (None, '\n') | (None, '\r') => { if word { out.push(core::mem::take(&mut cur)); word = false; if out.len() >= 1024 { return out; } } }
            (None, '\'') | (None, '"') => { q = Some(c); word = true; }
            (Some(x), c) if c == x => q = None,
            (Some('"'), '\\') if matches!(it.peek(), Some('"') | Some('\\') | Some('$') | Some('`')) => { cur.push(it.next().unwrap()); }
            (None, '\\') => { if let Some(n) = it.next() { cur.push(n); } word = true; }
            (_, c) => { cur.push(c); word = true; }
        }
    }
    if word { out.push(cur); }
    out
}

pub const S_IFREG: u32 = 0o100000; pub const S_IFDIR: u32 = 0o040000; pub const S_IFCHR: u32 = 0o020000;

/// Decode Linux FUTEX_WAKE_OP. Both immediates are signed 12-bit values.
pub struct WakeOp { op: u32, operand: u32, cmp: u32, against: i32 }
impl WakeOp {
    pub fn decode(code: u32) -> Option<Self> {
        let op = (code >> 28) & 7;
        let cmp = (code >> 24) & 15;
        if op > 4 || cmp > 5 { return None; }
        let operand = ((code << 8) as i32 >> 20) as u32;
        let against = (code << 20) as i32 >> 20;
        let operand = if code >> 31 != 0 { 1u32.checked_shl(operand)? } else { operand };
        Some(Self { op, operand, cmp, against })
    }
    pub fn apply(&self, word: &core::sync::atomic::AtomicU32) -> bool {
        use core::sync::atomic::Ordering::SeqCst;
        let old = match self.op {
            0 => word.swap(self.operand, SeqCst),
            1 => word.fetch_add(self.operand, SeqCst),
            2 => word.fetch_or(self.operand, SeqCst),
            3 => word.fetch_and(!self.operand, SeqCst),
            _ => word.fetch_xor(self.operand, SeqCst),
        } as i32;
        match self.cmp {
            0 => old == self.against, 1 => old != self.against,
            2 => old < self.against, 3 => old <= self.against,
            4 => old > self.against, _ => old >= self.against,
        }
    }
}

#[test]
fn wake_op_compares_before_atomic_update() {
    use core::sync::atomic::AtomicU32;
    for (op,arg,expected) in [(0,1,1),(1,4095,5),(2,1,7),(3,2,4),(4,7,1),(10,3,14)] {
        let mut word = AtomicU32::new(6);
        assert!(WakeOp::decode((op<<28)|(arg<<12)|6).unwrap().apply(&word));
        assert_eq!(*word.get_mut(),expected);
    }
    assert!(WakeOp::decode(0x02000fff).unwrap().apply(&AtomicU32::new((-2i32) as u32)));
    assert!(WakeOp::decode(0x80020000).is_none());
    assert!(WakeOp::decode(0x50000000).is_none());
    assert!(WakeOp::decode(0x06000000).is_none());
}

/// Linux sched_attr v0 and v1 use the same offsets on i386 and x86-64.
/// HKOS currently supports nice 0 and no per-thread utilization clamps.
pub fn sched_attr(size: u32, kind: u32, priority: u32, times: [u64; 3]) -> Option<([u8; 56], usize)> {
    if !(48..=4096).contains(&size) { return None; }
    let count = size.min(56);
    let mut bytes = [0u8; 56];
    bytes[..4].copy_from_slice(&count.to_le_bytes());
    bytes[4..8].copy_from_slice(&kind.to_le_bytes());
    bytes[20..24].copy_from_slice(&priority.to_le_bytes());
    for (field, value) in bytes[24..48].chunks_exact_mut(8).zip(times) {
        field.copy_from_slice(&value.to_le_bytes());
    }
    bytes[52..56].copy_from_slice(&1024u32.to_le_bytes());
    Some((bytes,count as usize))
}

#[test]
fn sched_attr_layout_and_sizes() {
    for size in [0,47,4097] { assert!(sched_attr(size,0,0,[0;3]).is_none()); }
    let (rt,len) = sched_attr(48,2,17,[0;3]).unwrap();
    assert_eq!(len,48);
    assert_eq!(&rt[..8], &[48,0,0,0,2,0,0,0]);
    assert_eq!(&rt[20..24], &[17,0,0,0]);
    let (dl,len) = sched_attr(128,6,0,[100,200,300]).unwrap();
    assert_eq!(len,56);
    assert_eq!(dl[0],56);
    assert_eq!(&dl[24..32],&100u64.to_le_bytes());
    assert_eq!(&dl[32..40],&200u64.to_le_bytes());
    assert_eq!(&dl[40..48],&300u64.to_le_bytes());
    assert_eq!(&dl[52..56],&1024u32.to_le_bytes());
}

/// Linux x86-64 `struct stat` (144 bytes).
pub fn stat_bytes(ino: u64, mode: u32, uid: u32, gid: u32, size: u64, rdev: u64, mtime: u64) -> [u8; 144] {
    let mut s = [0u8; 144];
    s[8..16].copy_from_slice(&ino.to_le_bytes());
    s[16..24].copy_from_slice(&1u64.to_le_bytes()); // nlink
    s[24..28].copy_from_slice(&mode.to_le_bytes()); s[28..32].copy_from_slice(&uid.to_le_bytes()); s[32..36].copy_from_slice(&gid.to_le_bytes());
    s[40..48].copy_from_slice(&rdev.to_le_bytes());
    s[48..56].copy_from_slice(&size.to_le_bytes()); s[56..64].copy_from_slice(&4096u64.to_le_bytes());
    s[64..72].copy_from_slice(&size.div_ceil(512).to_le_bytes());
    for t in [72, 88, 104] { s[t..t + 8].copy_from_slice(&mtime.to_le_bytes()); }
    s
}

/// Append one `linux_dirent64` record; returns false (and appends nothing) if it does not fit in `cap`.
pub fn dirent64(out: &mut Vec<u8>, cap: usize, ino: u64, next_off: u64, dtype: u8, name: &str) -> bool {
    let reclen = (19 + name.len() + 1 + 7) & !7;
    if out.len() + reclen > cap || name.len() > 255 || name.contains('\0') { return false; }
    let st = out.len(); out.resize(st + reclen, 0);
    out[st..st + 8].copy_from_slice(&ino.to_le_bytes()); out[st + 8..st + 16].copy_from_slice(&next_off.to_le_bytes());
    out[st + 16..st + 18].copy_from_slice(&(reclen as u16).to_le_bytes()); out[st + 18] = dtype;
    out[st + 19..st + 19 + name.len()].copy_from_slice(name.as_bytes());
    true
}

/// `struct utsname`: six 65-byte fields.
pub fn utsname(node: &str, release: &str, version: &str) -> [u8; 390] {
    let mut u = [0u8; 390];
    for (i, s) in ["Linux", node, release, version, "x86_64", "(none)"].iter().enumerate() { let b = s.as_bytes(); let n = b.len().min(64); u[i * 65..i * 65 + n].copy_from_slice(&b[..n]); }
    u
}

/// Resolve a Linux path against the working directory, collapsing "." and ".." (never above "/").
pub fn join_path(cwd: &str, p: &str) -> Option<String> {
    if p.is_empty() || p.len() > 4096 || p.contains('\0') { return None; }
    let mut parts: Vec<&str> = Vec::new();
    let full = if p.starts_with('/') { alloc::format!("{}", p) } else { alloc::format!("{}/{}", cwd, p) };
    for c in full.split('/') { match c { "" | "." => {}, ".." => { parts.pop(); }, x => parts.push(x) } }
    let mut s = String::from("/"); s.push_str(&parts.join("/")); Some(s)
}


pub const S_IFIFO: u32 = 0o010000;
pub const S_IFSOCK: u32 = 0o140000;

/// Metadata descriptor shared by Linux `fstat` and `statx` across every kernel handle `Object` variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectStatKind {
    Console,
    File { ino: u64, mode: u32, uid: u32, gid: u32, size: u64, nlink: u64, mtime: u64 },
    Channel,
    Pipe,
    Socket,
    Dev(u8),
    Shm { id: u64, size: u64 },
    Event,
    Special { ino: u64, mode: u32, uid: u32, rdev: u64 },
}

pub fn dev_rdev(d: u8) -> u64 {
    [(1 << 8) | 3, (1 << 8) | 5, (1 << 8) | 9, (1 << 8) | 7][(d as usize).min(3)]
}

fn object_stat_fields(kind: ObjectStatKind) -> (u64, u32, u32, u32, u64, u64, u64, u64) {
    match kind {
        ObjectStatKind::Console => (1, S_IFCHR | 0o620, 0, 5, 0, 1, 136 << 8, 0),
        ObjectStatKind::File { ino, mode, uid, gid, size, nlink, mtime } => (ino, mode, uid, gid, size, nlink, 0, mtime),
        ObjectStatKind::Channel => (2, S_IFIFO | 0o600, 0, 0, 0, 1, 0, 0),
        ObjectStatKind::Pipe => (3, S_IFIFO | 0o600, 0, 0, 0, 1, 0, 0),
        ObjectStatKind::Socket => (4, S_IFSOCK | 0o777, 0, 0, 0, 1, 0, 0),
        ObjectStatKind::Dev(d) => (10 + d as u64, S_IFCHR | 0o666, 0, 0, 0, 1, dev_rdev(d), 0),
        ObjectStatKind::Shm { id, size } => (id, S_IFREG | 0o600, 0, 0, size, 1, 0, 0),
        ObjectStatKind::Event => (22, 0o600, 0, 0, 0, 1, 0, 0),
        ObjectStatKind::Special { ino, mode, uid, rdev } => (ino, mode, uid, 5, 0, 1, rdev, 0),
    }
}

pub fn object_stat(kind: ObjectStatKind) -> [u8; 144] {
    let (ino, mode, uid, gid, size, nlink, rdev, mtime) = object_stat_fields(kind);
    let mut s = stat_bytes(ino, mode, uid, gid, size, rdev, mtime);
    s[16..24].copy_from_slice(&nlink.to_le_bytes());
    s
}

pub fn object_statx(kind: ObjectStatKind) -> [u8; 256] {
    let (ino, mode, uid, gid, size, _nlink, rdev, mtime) = object_stat_fields(kind);
    statx_bytes(ino, mode, uid, gid, size, rdev, mtime)
}

/// Linux wait status for an HKOS exit code: negative codes mean "killed by signal -code".
pub fn wait_status(code: i64) -> u32 { if code < 0 { ((-code) as u32) & 0x7f } else { ((code as u32) & 0xff) << 8 } }

/// Linux signal mask (bit n-1 = signal n) <-> HKOS per-thread mask (bit n = signal n, signals 1..64).
pub fn mask_to_native(m: u64) -> u128 { (m as u128) << 1 }
pub fn mask_from_native(m: u128) -> u64 { (m >> 1) as u64 }

/// Signals whose default action is to do nothing here (no job control: stop signals are ignored too).
pub fn default_ignored(sig: u32) -> bool { matches!(sig, 17 | 18 | 19 | 20 | 21 | 22 | 23 | 28) }

/// `#!interp [arg]` first line of a script: (interpreter, optional single argument).
pub fn shebang(data: &[u8]) -> Option<(String, Option<String>)> {
    if !data.starts_with(b"#!") { return None; }
    let end = data.iter().take(256).position(|&c| c == b'\n').unwrap_or(data.len().min(256));
    let line = core::str::from_utf8(&data[2..end]).ok()?.trim();
    let mut it = line.splitn(2, |c: char| c == ' ' || c == '\t');
    let interp = it.next().filter(|s| s.starts_with('/'))?;
    let arg = it.next().map(|a| a.trim()).filter(|a| !a.is_empty()).map(String::from);
    Some((String::from(interp), arg))
}

/// Registers saved in / restored from the Linux `struct sigcontext` (x86-64 order).
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Regs { pub r8: u64, pub r9: u64, pub r10: u64, pub r11: u64, pub r12: u64, pub r13: u64, pub r14: u64, pub r15: u64,
    pub rdi: u64, pub rsi: u64, pub rbp: u64, pub rbx: u64, pub rdx: u64, pub rax: u64, pub rcx: u64, pub rsp: u64, pub rip: u64, pub rflags: u64 }
/// ucontext: uc_flags(8) uc_link(8) uc_stack(24) sigcontext(256) uc_sigmask(8).
pub const UCONTEXT_SIZE: usize = 304; pub const SIGINFO_SIZE: usize = 128;
const SC: usize = 40;
/// sigcontext offset of the `fpstate` pointer (after the 18 registers, cs/gs/fs/ss, err, trapno, oldmask, cr2).
const SC_FPSTATE: usize = SC + 184;
pub const UC_FP_XSTATE: u64 = 1;
pub fn encode_ucontext(r: &Regs, mask: u64) -> [u8; UCONTEXT_SIZE] { encode_ucontext_fp(r, mask, 0, 0) }
/// `fpstate`: user address of the saved x87/SSE/XSAVE image (0 = none); `flags` = uc_flags.
pub fn encode_ucontext_fp(r: &Regs, mask: u64, fpstate: u64, flags: u64) -> [u8; UCONTEXT_SIZE] {
    let mut b = [0u8; UCONTEXT_SIZE];
    let v = [r.r8, r.r9, r.r10, r.r11, r.r12, r.r13, r.r14, r.r15, r.rdi, r.rsi, r.rbp, r.rbx, r.rdx, r.rax, r.rcx, r.rsp, r.rip, r.rflags];
    for (i, x) in v.iter().enumerate() { b[SC + i * 8..SC + i * 8 + 8].copy_from_slice(&x.to_le_bytes()); }
    b[..8].copy_from_slice(&flags.to_le_bytes());
    b[SC_FPSTATE..SC_FPSTATE + 8].copy_from_slice(&fpstate.to_le_bytes());
    b[SC + 256..].copy_from_slice(&mask.to_le_bytes());
    b
}
/// The `fpstate` pointer stored in a ucontext.
pub fn ucontext_fpstate(b: &[u8]) -> Option<u64> { b.get(SC_FPSTATE..SC_FPSTATE + 8).map(|v| u64::from_le_bytes(v.try_into().unwrap())) }
pub fn decode_ucontext(b: &[u8]) -> Option<(Regs, u64)> {
    if b.len() < UCONTEXT_SIZE { return None; }
    let g = |i: usize| u64::from_le_bytes(b[SC + i * 8..SC + i * 8 + 8].try_into().unwrap());
    let r = Regs { r8: g(0), r9: g(1), r10: g(2), r11: g(3), r12: g(4), r13: g(5), r14: g(6), r15: g(7), rdi: g(8), rsi: g(9), rbp: g(10), rbx: g(11),
        rdx: g(12), rax: g(13), rcx: g(14), rsp: g(15), rip: g(16), rflags: g(17) };
    Some((r, u64::from_le_bytes(b[SC + 256..SC + 264].try_into().unwrap())))
}
pub fn siginfo(sig: u32, code: i32, pid: u32, uid: u32) -> [u8; SIGINFO_SIZE] {
    let mut b = [0u8; SIGINFO_SIZE];
    b[0..4].copy_from_slice(&sig.to_le_bytes()); b[8..12].copy_from_slice(&code.to_le_bytes());
    b[16..20].copy_from_slice(&pid.to_le_bytes()); b[20..24].copy_from_slice(&uid.to_le_bytes());
    b
}
/// Stack layout for a delivered signal: returns (new rsp holding the restorer, ucontext addr, siginfo addr).
/// Frame with room for an `fp_size`-byte FPU image, 64-byte aligned for XSAVE:
/// returns (sp, ucontext, siginfo, fpstate).
pub fn sigframe_layout_fp(rsp: u64, fp_size: u64) -> (u64, u64, u64, u64) {
    let fp = rsp.wrapping_sub(128 + fp_size + 4) & !63; // +4: FP_XSTATE_MAGIC2 after the image
    let (sp, uc, info) = sigframe_layout(fp + 128);
    (sp, uc, info, fp)
}
pub const FP_XSTATE_MAGIC1: u32 = 0x4650_5853; pub const FP_XSTATE_MAGIC2: u32 = 0x4650_5845;
/// Fill the FXSAVE software-reserved words (bytes 464..512) the way Linux does, so user code that
/// inspects `fpstate` finds the extended state; append MAGIC2 after the image.
pub fn mark_xstate(img: &mut Vec<u8>, xcr0: u64) {
    let size = img.len() as u32;
    img[464..468].copy_from_slice(&FP_XSTATE_MAGIC1.to_le_bytes());
    img[468..472].copy_from_slice(&(size + 4).to_le_bytes());
    img[472..480].copy_from_slice(&xcr0.to_le_bytes());
    img[480..484].copy_from_slice(&size.to_le_bytes());
    img.extend_from_slice(&FP_XSTATE_MAGIC2.to_le_bytes());
}
/// An FPU image from user memory may be loaded only if FXRSTOR/XRSTOR cannot fault on it:
/// MXCSR reserved bits clear and, for XSAVE, a standard-format header naming only enabled components.
pub fn fpstate_loadable(img: &[u8], xsave: bool, xcr0: u64) -> bool {
    if img.len() < 512 { return false; }
    let mxcsr = u32::from_le_bytes(img[24..28].try_into().unwrap());
    let mask = match u32::from_le_bytes(img[28..32].try_into().unwrap()) { 0 => 0xFFBF, m => m };
    if mxcsr & !mask != 0 { return false; }
    if !xsave { return true; }
    if img.len() < 576 { return false; }
    let bv = u64::from_le_bytes(img[512..520].try_into().unwrap()); let comp = u64::from_le_bytes(img[520..528].try_into().unwrap());
    bv & !xcr0 == 0 && comp == 0 && img[528..576].iter().all(|&b| b == 0)
}
/// siginfo for a queued signal carrying `value` (sigqueue / real-time signals).
pub fn siginfo_value(sig: u32, code: i32, pid: u32, uid: u32, value: u64) -> [u8; SIGINFO_SIZE] {
    let mut b = siginfo(sig, code, pid, uid); b[24..32].copy_from_slice(&value.to_le_bytes()); b
}
/// A Linux socket address.
#[derive(Clone, Debug, PartialEq)]
pub enum SockAddr { Unix(String), V4([u8; 4], u16), V6([u8; 16], u16) }
pub const AF_UNIX: u16 = 1; pub const AF_INET: u16 = 2; pub const AF_INET6: u16 = 10;
/// Parse `struct sockaddr_un / sockaddr_in / sockaddr_in6`. Abstract Unix names (leading NUL) become "@name".
pub fn parse_sockaddr(b: &[u8]) -> Option<SockAddr> {
    if b.len() < 2 { return None; }
    match u16::from_le_bytes([b[0], b[1]]) {
        AF_UNIX => {
            let p = &b[2..b.len().min(110)]; if p.is_empty() { return None; }
            let (abs, body) = if p[0] == 0 { (true, &p[1..]) } else { (false, p) };
            let end = if abs { body.len() } else { body.iter().position(|&c| c == 0).unwrap_or(body.len()) };
            let name = core::str::from_utf8(&body[..end]).ok()?; if name.is_empty() { return None; }
            Some(SockAddr::Unix(if abs { alloc::format!("@{}", name) } else { String::from(name) }))
        }
        AF_INET if b.len() >= 8 => Some(SockAddr::V4([b[4], b[5], b[6], b[7]], u16::from_be_bytes([b[2], b[3]]))),
        AF_INET6 if b.len() >= 24 => { let mut a = [0u8; 16]; a.copy_from_slice(&b[8..24]); Some(SockAddr::V6(a, u16::from_be_bytes([b[2], b[3]]))) }
        _ => None,
    }
}
pub fn encode_sockaddr(a: &SockAddr) -> Vec<u8> {
    match a {
        SockAddr::Unix(p) => { let mut v = AF_UNIX.to_le_bytes().to_vec(); if let Some(n) = p.strip_prefix('@') { v.push(0); v.extend_from_slice(n.as_bytes()); } else { v.extend_from_slice(p.as_bytes()); v.push(0); } v }
        SockAddr::V4(ip, port) => { let mut v = alloc::vec![0u8; 16]; v[..2].copy_from_slice(&AF_INET.to_le_bytes()); v[2..4].copy_from_slice(&port.to_be_bytes()); v[4..8].copy_from_slice(ip); v }
        SockAddr::V6(ip, port) => { let mut v = alloc::vec![0u8; 28]; v[..2].copy_from_slice(&AF_INET6.to_le_bytes()); v[2..4].copy_from_slice(&port.to_be_bytes()); v[8..24].copy_from_slice(ip); v }
    }
}
pub fn sigframe_layout(rsp: u64) -> (u64, u64, u64) {
    let below = rsp.wrapping_sub(128); // System V red zone
    let info = (below - SIGINFO_SIZE as u64) & !15;
    let uc = (info - UCONTEXT_SIZE as u64) & !15;
    (uc - 8, uc, info)
}

/// Linux `struct statx` (256 bytes) with the basic fields.
pub fn statx_bytes(ino: u64, mode: u32, uid: u32, gid: u32, size: u64, rdev: u64, mtime: u64) -> [u8; 256] {
    let mut b = [0u8; 256];
    b[0..4].copy_from_slice(&0x7ffu32.to_le_bytes()); b[4..8].copy_from_slice(&4096u32.to_le_bytes());
    b[16..20].copy_from_slice(&1u32.to_le_bytes()); b[20..24].copy_from_slice(&uid.to_le_bytes()); b[24..28].copy_from_slice(&gid.to_le_bytes());
    b[28..30].copy_from_slice(&(mode as u16).to_le_bytes()); b[32..40].copy_from_slice(&ino.to_le_bytes());
    b[40..48].copy_from_slice(&size.to_le_bytes()); b[48..56].copy_from_slice(&size.div_ceil(512).to_le_bytes());
    for t in [64, 80, 96, 112] { b[t..t + 8].copy_from_slice(&mtime.to_le_bytes()); }
    b[128..132].copy_from_slice(&((rdev >> 8) as u32).to_le_bytes()); b[132..136].copy_from_slice(&((rdev & 0xff) as u32).to_le_bytes());
    b
}

/// Translate a Linux i386 (`int 0x80`) syscall number to its x86-64 equivalent.
/// Callers must still convert 32-bit register/struct layouts before invoking x86-64 handlers.
pub fn i386_to_x64_syscall(nr: u32) -> Option<u64> {
    Some(match nr {
        1 => 60,    // exit
        3 => 0,     // read
        4 => 1,     // write
        5 => 2,     // open
        6 => 3,     // close
        20 => 39,   // getpid
        24 => 102,  // getuid
        45 => 12,   // brk
        47 => 104,  // getgid
        49 => 107,  // geteuid
        50 => 108,  // getegid
        54 => 16,   // ioctl
        64 => 110,  // getppid
        91 => 11,   // munmap
        125 => 10,  // mprotect
        158 => 24,  // sched_yield
        192 => 9,   // mmap2 -> mmap
        199 => 102, // getuid32
        200 => 104, // getgid32
        201 => 107, // geteuid32
        202 => 108, // getegid32
        224 => 186, // gettid
        240 => 202, // futex
        252 => 231, // exit_group
        265 => 228, // clock_gettime
        295 => 257, // openat
        383 => 332, // statx
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn robust_list_heads_decode_both_linux_pointer_widths() {
        let mut compat = vec![0u8; 12];
        compat[0..4].copy_from_slice(&0x1234_5000u32.to_le_bytes());
        compat[4..8].copy_from_slice(&(-4i32).to_le_bytes());
        compat[8..12].copy_from_slice(&0x2345_6000u32.to_le_bytes());
        assert_eq!(
            parse_robust_list_head(&compat, true),
            Some(RobustListHead {
                first: 0x1234_5000,
                futex_offset: -4,
                pending: 0x2345_6000,
            })
        );
        assert_eq!(
            parse_robust_list_next(&0x3456_7000u32.to_le_bytes(), true),
            Some(0x3456_7000)
        );
        assert_eq!(parse_robust_list_head(&compat[..11], true), None);

        let mut native = vec![0u8; 24];
        native[0..8].copy_from_slice(&0x1234_5678_9abc_d000u64.to_le_bytes());
        native[8..16].copy_from_slice(&(-8i64).to_le_bytes());
        native[16..24].copy_from_slice(&0x2345_6789_abcd_e000u64.to_le_bytes());
        assert_eq!(
            parse_robust_list_head(&native, false),
            Some(RobustListHead {
                first: 0x1234_5678_9abc_d000,
                futex_offset: -8,
                pending: 0x2345_6789_abcd_e000,
            })
        );
        assert_eq!(
            parse_robust_list_next(&0x3456_789a_bcde_f000u64.to_le_bytes(), false),
            Some(0x3456_789a_bcde_f000)
        );
        assert_eq!(parse_robust_list_head(&native[..23], false), None);
    }

    fn elf(etype: u16, osabi: u8, phdrs: &[(u32, u64, u64, u64, u64)], extra: &[u8]) -> Vec<u8> {
        let mut b = vec![0u8; 64];
        b[..4].copy_from_slice(b"\x7fELF"); b[4] = 2; b[5] = 1; b[6] = 1; b[7] = osabi;
        b[16..18].copy_from_slice(&etype.to_le_bytes()); b[18..20].copy_from_slice(&62u16.to_le_bytes());
        b[24..32].copy_from_slice(&0x1000u64.to_le_bytes()); b[32..40].copy_from_slice(&64u64.to_le_bytes());
        b[54..56].copy_from_slice(&56u16.to_le_bytes()); b[56..58].copy_from_slice(&(phdrs.len() as u16).to_le_bytes());
        for (t, off, va, fsz, msz) in phdrs {
            let mut p = vec![0u8; 56];
            p[..4].copy_from_slice(&t.to_le_bytes()); p[4..8].copy_from_slice(&5u32.to_le_bytes());
            p[8..16].copy_from_slice(&off.to_le_bytes()); p[16..24].copy_from_slice(&va.to_le_bytes());
            p[32..40].copy_from_slice(&fsz.to_le_bytes()); p[40..48].copy_from_slice(&msz.to_le_bytes()); p[48..56].copy_from_slice(&4096u64.to_le_bytes());
            b.extend(p);
        }
        b.extend_from_slice(extra); b.resize(b.len().max(0x2000), 0); b
    }
    #[test] fn hkos_native_programs_are_not_linux_but_marked_ones_are() {
        let native = parse(&elf(ET_EXEC, 0, &[(PT_LOAD, 0, 0x80_0000_0000, 0x100, 0x100)], b"")).unwrap();
        assert!(!is_linux(&native));
        assert!(is_linux(&parse(&elf(ET_EXEC, 3, &[(PT_LOAD, 0, 0x80_0000_0000, 0x100, 0x100)], b"")).unwrap()));
        assert!(is_linux(&parse(&elf(ET_DYN, 0, &[(PT_LOAD, 0, 0, 0x100, 0x100), (PT_GNU_STACK, 0, 0, 0, 0)], b"")).unwrap()));
    }
    #[test] fn malformed_headers_and_segments_are_refused() {
        assert_eq!(parse(b"nope"), Err(ElfError::NotElf));
        let mut e = elf(ET_DYN, 0, &[(PT_LOAD, 0, 0, 0x100, 0x100)], b""); e[18] = 40; assert_eq!(parse(&e), Err(ElfError::NotX86_64));
        assert_eq!(parse(&elf(ET_DYN, 0, &[(PT_LOAD, 0, 0, 0x200, 0x100)], b"")), Err(ElfError::BadSegment));
        assert_eq!(parse(&elf(ET_DYN, 0, &[(PT_LOAD, 0x1_0000_0000, 0, 0x10, 0x10)], b"")), Err(ElfError::BadSegment));
        assert_eq!(parse(&elf(ET_DYN, 0, &[(PT_LOAD, 0x10, 0x20, 0x10, 0x10)], b"")), Err(ElfError::BadSegment));
        assert_eq!(parse(&elf(ET_DYN, 0, &[(PT_LOAD, 0, 0, 0x2000, 0x2000), (PT_LOAD, 0x1000, 0x1000, 0x10, 0x10)], b"")), Err(ElfError::BadSegment));
        assert_eq!(parse(&elf(ET_DYN, 0, &[(PT_GNU_STACK, 0, 0, 0, 0)], b"")), Err(ElfError::NoLoad));
        let mut cut = elf(ET_DYN, 0, &[(PT_LOAD, 0, 0, 0x10, 0x10)], b""); cut.truncate(100); assert_eq!(parse(&cut), Err(ElfError::BadHeader));
        // interpreter must be an absolute NUL-terminated path inside the file
        assert_eq!(parse(&elf(ET_DYN, 0, &[(PT_LOAD, 0, 0, 0x10, 0x10), (PT_INTERP, 0x1000, 0, 3, 3)], b"")), Err(ElfError::BadInterp));
    }
    #[test] fn fixed_low_address_linux_programs_load_in_place_and_pie_is_rebased() {
        let low = parse(&elf(ET_EXEC, 3, &[(PT_LOAD, 0, 0x400000, 0x10, 0x10)], b"")).unwrap();
        assert_eq!(bias(&low, 0x1000_0000_0000, 0x1_0000), Ok(0));
        let null_page = parse(&elf(ET_EXEC, 3, &[(PT_LOAD, 0, 0x1000, 0x10, 0x10)], b"")).unwrap();
        assert_eq!(bias(&null_page, 0x1000_0000_0000, 0x1_0000), Err(ElfError::FixedAddressBelowUserBase));
        let pie = parse(&elf(ET_DYN, 0, &[(PT_LOAD, 0, 0, 0x10, 0x10), (PT_GNU_STACK, 0, 0, 0, 0)], b"")).unwrap();
        assert_eq!(bias(&pie, 0x1000_0000_0123, 0x80_0000_0000), Ok(0x1000_0000_0000));
    }
    #[test] fn initial_stack_matches_the_system_v_layout() {
        let top = 0x7fff_0000_0000u64;
        let (b, rsp) = initial_stack(top, &["hello", "-g", "hi"], &["PATH=/usr/bin"], &[(at::PAGESZ, 4096), (at::ENTRY, 0x1234)], &[7; 16], "/usr/bin/hello").unwrap();
        assert_eq!(rsp % 16, 0); assert_eq!(top - rsp, b.len() as u64);
        let w = |i: usize| u64::from_le_bytes(b[i * 8..i * 8 + 8].try_into().unwrap());
        let s = |a: u64| { let o = (a - rsp) as usize; let e = b[o..].iter().position(|&c| c == 0).unwrap(); core::str::from_utf8(&b[o..o + e]).unwrap() };
        assert_eq!(w(0), 3); assert_eq!(s(w(1)), "hello"); assert_eq!(s(w(3)), "hi"); assert_eq!(w(4), 0);
        assert_eq!(s(w(5)), "PATH=/usr/bin"); assert_eq!(w(6), 0);
        let mut i = 7; let mut aux = alloc::collections::BTreeMap::new();
        loop { let (k, v) = (w(i), w(i + 1)); i += 2; if k == 0 { break; } aux.insert(k, v); }
        assert_eq!(aux[&at::PAGESZ], 4096); assert_eq!(aux[&at::ENTRY], 0x1234);
        assert_eq!(s(aux[&at::EXECFN]), "/usr/bin/hello"); assert_eq!(s(aux[&at::PLATFORM]), "x86_64");
        let r = (aux[&at::RANDOM] - rsp) as usize; assert_eq!(&b[r..r + 16], &[7; 16]);
    }
    #[test] fn records_have_linux_layouts() {
        let s = stat_bytes(5, S_IFREG | 0o755, 1000, 1000, 1000, 0, 9);
        assert_eq!(u32::from_le_bytes(s[24..28].try_into().unwrap()), 0o100755);
        assert_eq!(u64::from_le_bytes(s[48..56].try_into().unwrap()), 1000);
        assert_eq!(u64::from_le_bytes(s[64..72].try_into().unwrap()), 2);
        let mut d = Vec::new();
        assert!(dirent64(&mut d, 64, 1, 1, 8, "hello")); assert_eq!(d.len(), 32); assert_eq!(&d[19..24], b"hello");
        assert!(!dirent64(&mut d, 40, 2, 2, 8, "x")); assert_eq!(d.len(), 32);
        let u = utsname("hkos", "6.1.0-hkos", "#1"); assert_eq!(&u[..5], b"Linux"); assert_eq!(&u[65 * 4..65 * 4 + 6], b"x86_64");
    }
    #[test] fn paths_and_args() {
        assert_eq!(join_path("/usr/bin", "../lib/./x").as_deref(), Some("/usr/lib/x"));
        assert_eq!(join_path("/", "../../etc").as_deref(), Some("/etc"));
        assert_eq!(join_path("/", "").as_deref(), None);
        assert_eq!(split_args(b"  hello  -g\tbye "), vec![String::from("hello"), String::from("-g"), String::from("bye")]);
    }

    #[test] fn wait_status_matches_linux_macros() {
        assert_eq!(wait_status(0), 0); assert_eq!(wait_status(3), 0x300); assert_eq!(wait_status(256 + 7), 0x700);
        assert_eq!(wait_status(-9), 9); assert_eq!(wait_status(-13), 13);
    }
    #[test] fn signal_masks_round_trip() {
        let linux = (1u64 << (2 - 1)) | (1 << (15 - 1)) | (1 << 40);
        let n = mask_to_native(linux); assert_eq!(n, (1 << 2) | (1 << 15) | (1 << 41)); assert_eq!(mask_from_native(n), linux);
        let rt = 1u64 << 63; assert_eq!(mask_to_native(rt), 1u128 << 64); // signal 64 (SIGRTMAX)
    }
    #[test] fn sigchld_ignored_sigterm_not() { assert!(default_ignored(17)); assert!(!default_ignored(15)); assert!(!default_ignored(13)); }
    #[test] fn shebang_parses_interpreter_and_arg() {
        assert_eq!(shebang(b"#!/bin/sh\necho"), Some(("/bin/sh".into(), None)));
        assert_eq!(shebang(b"#! /usr/bin/env  python3 \n"), Some(("/usr/bin/env".into(), Some("python3".into()))));
        assert_eq!(shebang(b"#!sh\n"), None); assert_eq!(shebang(b"\x7fELF"), None);
    }
    #[test] fn ucontext_round_trips_and_frame_is_aligned() {
        let r = Regs { rax: 1, rip: 0x5000_0000_1234, rsp: 0x7fff_0000_0008, rflags: 0x246, r15: 9, ..Default::default() };
        let b = encode_ucontext(&r, 0xdead); assert_eq!(decode_ucontext(&b), Some((r, 0xdead)));
        let (sp, uc, info) = sigframe_layout(0x7fff_0000_1003);
        assert_eq!((sp + 8) % 16, 0); assert_eq!(uc, sp + 8); assert!(info >= uc + UCONTEXT_SIZE as u64); assert!(info + SIGINFO_SIZE as u64 <= 0x7fff_0000_1003 - 128);
    }
    #[test] fn fpu_frames_are_aligned_and_validated() {
        let (sp, uc, info, fp) = sigframe_layout_fp(0x7fff_0000_1003, 2696);
        assert_eq!(fp % 64, 0); assert!(fp + 2696 + 4 <= 0x7fff_0000_1003 - 128); assert!(info + SIGINFO_SIZE as u64 <= fp);
        assert_eq!((sp + 8) % 16, 0); assert_eq!(uc, sp + 8);
        let r = Regs { rip: 0x5000_0000_0000, ..Default::default() };
        let b = encode_ucontext_fp(&r, 3, fp, UC_FP_XSTATE); assert_eq!(ucontext_fpstate(&b), Some(fp)); assert_eq!(decode_ucontext(&b), Some((r, 3)));
        let mut img = vec![0u8; 576]; img[24..28].copy_from_slice(&0x1F80u32.to_le_bytes());
        assert!(fpstate_loadable(&img, true, 7)); assert!(fpstate_loadable(&img, false, 0));
        img[512] = 0x8; assert!(!fpstate_loadable(&img, true, 7)); img[512] = 7; assert!(fpstate_loadable(&img, true, 7));
        img[520] = 1; assert!(!fpstate_loadable(&img, true, 7)); img[520] = 0;
        img[560] = 1; assert!(!fpstate_loadable(&img, true, 7)); img[560] = 0;
        img[26] = 1; assert!(!fpstate_loadable(&img, true, 7)); // MXCSR reserved bit 16
        let mut x = vec![0u8; 576]; mark_xstate(&mut x, 7); assert_eq!(x.len(), 580); assert_eq!(&x[576..], &FP_XSTATE_MAGIC2.to_le_bytes());
        assert_eq!(u32::from_le_bytes(x[480..484].try_into().unwrap()), 576);
        let si = siginfo_value(40, -1, 7, 1000, 0x1234); assert_eq!(u64::from_le_bytes(si[24..32].try_into().unwrap()), 0x1234);
    }
    #[test] fn socket_addresses_round_trip() {
        for a in [SockAddr::Unix("/tmp/s".into()), SockAddr::Unix("@abs".into()), SockAddr::V4([10, 0, 2, 2], 53), SockAddr::V6([0xfe, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1], 443)] {
            assert_eq!(parse_sockaddr(&encode_sockaddr(&a)), Some(a.clone()));
        }
        let v = encode_sockaddr(&SockAddr::V4([1, 2, 3, 4], 0x1234)); assert_eq!(&v[2..4], &[0x12, 0x34]);
        assert_eq!(parse_sockaddr(&[1, 0, 0]), None); assert_eq!(parse_sockaddr(&[2, 0, 0, 53]), None);
    }
    #[test] fn split_args_honours_quotes() {
        assert_eq!(split_args(b"-g HKOS-runs-Debian"), ["-g", "HKOS-runs-Debian"]);
        assert_eq!(split_args(br#"-c "ls | sort; echo \"x\"" 'a b' """#), ["-c", "ls | sort; echo \"x\"", "a b", ""]);
        assert_eq!(split_args(br#"-c "dash -c 'exit 5'""#), ["-c", "dash -c 'exit 5'"]);
    }
    #[test] fn object_fstat_and_statx_cover_all_variants() {
        let cases = [
            (ObjectStatKind::Console, 1u64, S_IFCHR | 0o620, 0u32, 5u32, 0u64, 1u64, 136u64 << 8, 0u64),
            (ObjectStatKind::File { ino: 42, mode: S_IFREG | 0o644, uid: 1000, gid: 1000, size: 1025, nlink: 2, mtime: 77 }, 42, S_IFREG | 0o644, 1000, 1000, 1025, 2, 0, 77),
            (ObjectStatKind::Channel, 2, S_IFIFO | 0o600, 0, 0, 0, 1, 0, 0),
            (ObjectStatKind::Pipe, 3, S_IFIFO | 0o600, 0, 0, 0, 1, 0, 0),
            (ObjectStatKind::Socket, 4, S_IFSOCK | 0o777, 0, 0, 0, 1, 0, 0),
            (ObjectStatKind::Dev(2), 12, S_IFCHR | 0o666, 0, 0, 0, 1, (1 << 8) | 9, 0),
            (ObjectStatKind::Shm { id: 99, size: 8192 }, 99, S_IFREG | 0o600, 0, 0, 8192, 1, 0, 0),
            (ObjectStatKind::Event, 22, 0o600, 0, 0, 0, 1, 0, 0),
            (ObjectStatKind::Special { ino: 300, mode: S_IFCHR | 0o620, uid: 1001, rdev: (136 << 8) | 3 }, 300, S_IFCHR | 0o620, 1001, 5, 0, 1, (136 << 8) | 3, 0),
        ];
        for (kind, ino, mode, uid, gid, size, nlink, rdev, mtime) in cases {
            let st = object_stat(kind);
            assert_eq!(u64::from_le_bytes(st[8..16].try_into().unwrap()), ino);
            assert_eq!(u64::from_le_bytes(st[16..24].try_into().unwrap()), nlink);
            assert_eq!(u32::from_le_bytes(st[24..28].try_into().unwrap()), mode);
            assert_eq!(u32::from_le_bytes(st[28..32].try_into().unwrap()), uid);
            assert_eq!(u32::from_le_bytes(st[32..36].try_into().unwrap()), gid);
            assert_eq!(u64::from_le_bytes(st[40..48].try_into().unwrap()), rdev);
            assert_eq!(u64::from_le_bytes(st[48..56].try_into().unwrap()), size);
            assert_eq!(u64::from_le_bytes(st[72..80].try_into().unwrap()), mtime);

            let sx = object_statx(kind);
            assert_eq!(u32::from_le_bytes(sx[20..24].try_into().unwrap()), uid);
            assert_eq!(u32::from_le_bytes(sx[24..28].try_into().unwrap()), gid);
            assert_eq!(u16::from_le_bytes(sx[28..30].try_into().unwrap()), mode as u16);
            assert_eq!(u64::from_le_bytes(sx[32..40].try_into().unwrap()), ino);
            assert_eq!(u64::from_le_bytes(sx[40..48].try_into().unwrap()), size);
            assert_eq!(u64::from_le_bytes(sx[64..72].try_into().unwrap()), mtime);
            assert_eq!(u32::from_le_bytes(sx[128..132].try_into().unwrap()), (rdev >> 8) as u32);
            assert_eq!(u32::from_le_bytes(sx[132..136].try_into().unwrap()), (rdev & 0xff) as u32);
        }
    }
    #[test] fn elf_and_stack_boundary_rejections() {
        assert_eq!(parse(b"not-an-elf"), Err(ElfError::NotElf));
        let mut hdr = vec![0u8; 64 + 56];
        hdr[..4].copy_from_slice(b"\x7fELF");
        hdr[4] = 1; hdr[5] = 1; hdr[6] = 1; // 32-bit ELF rejected
        assert_eq!(parse(&hdr), Err(ElfError::BadHeader));
        hdr[4] = 2;
        hdr[16..18].copy_from_slice(&ET_EXEC.to_le_bytes());
        hdr[18..20].copy_from_slice(&3u16.to_le_bytes()); // EM_386 -> NotX86_64
        assert_eq!(parse(&hdr), Err(ElfError::NotX86_64));
        hdr[18..20].copy_from_slice(&62u16.to_le_bytes());
        hdr[32..40].copy_from_slice(&64u64.to_le_bytes());
        hdr[54..56].copy_from_slice(&56u16.to_le_bytes());
        hdr[56..58].copy_from_slice(&1u16.to_le_bytes());
        // PT_LOAD with filesz > memsz
        hdr[64..68].copy_from_slice(&PT_LOAD.to_le_bytes());
        hdr[64 + 32..64 + 40].copy_from_slice(&16u64.to_le_bytes());
        hdr[64 + 40..64 + 48].copy_from_slice(&8u64.to_le_bytes());
        assert_eq!(parse(&hdr), Err(ElfError::BadSegment));
        // PT_INTERP without leading '/'
        hdr[64..68].copy_from_slice(&PT_INTERP.to_le_bytes());
        hdr[64 + 8..64 + 16].copy_from_slice(&0u64.to_le_bytes());
        hdr[64 + 32..64 + 40].copy_from_slice(&4u64.to_le_bytes());
        assert_eq!(parse(&hdr), Err(ElfError::BadInterp));
        // initial_stack rejects unaligned top
        let rnd = [0xAA; 16];
        assert!(initial_stack(0x7fff_0008, &["a"], &[], &[], &rnd, "/a").is_none());
        let (bytes, rsp) = initial_stack(0x7fff_0000, &["prog", "arg1"], &["K=V"], &[(at::PAGESZ, 4096)], &rnd, "/bin/prog").unwrap();
        assert_eq!(rsp % 16, 0);
        assert!(!bytes.is_empty());
    }
    #[test] fn i386_syscall_translation_covers_core_table() {
        let cases = [
            (1, 60), (3, 0), (4, 1), (5, 2), (6, 3), (20, 39), (45, 12),
            (54, 16), (91, 11), (125, 10), (192, 9), (240, 202), (252, 231),
            (265, 228), (295, 257), (383, 332),
        ];
        for (i386, x64) in cases {
            assert_eq!(i386_to_x64_syscall(i386), Some(x64));
        }
        assert_eq!(i386_to_x64_syscall(0), None);
        assert_eq!(i386_to_x64_syscall(999), None);
    }
}
