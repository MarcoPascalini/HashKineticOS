// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! msvcrt / ucrt C-runtime subset for the HKOS Windows personality (no Wine): heap, strings, character
//! classes, number parsing, printf family (pure/win_fmt.rs), stdio FILE streams over HKOS handles,
//! environment, program arguments, startup (__getmainargs, _initterm) and exit with atexit handlers run in
//! user mode through windows::run. Unknown CRT functions stop the program with an explicit message.
use crate::arch::idt::TrapFrame;
use crate::process::Process;
use crate::syscall::{copy_in, copy_out};
use crate::windows::{self as w, arg, cstr, cstr_bytes, get32, get64, heap_alloc, heap_bytes, heap_free, put32, put64, read_units, with, Cont, Finish};
use alloc::{collections::{BTreeMap, BTreeSet, VecDeque}, string::String, sync::Arc, vec, vec::Vec};
use hkos_kernel::win_fmt;

#[derive(Default)]
pub struct Crt {
    exception_slots: BTreeMap<u64, u64>,
    iob: u64, files: BTreeMap<u64, u64>, bufs: BTreeMap<u64, u64>, eof: BTreeSet<u64>, errors: BTreeSet<u64>, atexit: Vec<u64>,
    args: Option<(u64, u64, u64, u64)>, errno: BTreeMap<u64, u64>, rand: u64, env_cache: BTreeMap<String, u64>, locale: u64, ints: u64,
    locks: crate::win_critical::CrtLocks,
}
const FILE_SIZE: u64 = 48;

impl Crt {
    pub(crate) fn thread_cleanup(&mut self, tid: u64) {
        self.locks.abandon_thread(tid);
    }
}

/// printf arguments taken from the call itself (registers, then stack) starting at argument `start`.
pub struct CallArgs<'a> { p: &'a Process, regs: [u64; 4], rsp: u64, i: u64, flip: bool }
impl<'a> CallArgs<'a> { pub fn new(p: &'a Process, f: &TrapFrame, start: u64) -> Self { CallArgs { p, regs: [f.r10, f.rdx, f.r8, f.r9], rsp: f.rsp, i: start, flip: false } } }
impl win_fmt::Args for CallArgs<'_> {
    fn next(&mut self) -> u64 { let i = self.i; self.i += 1; if i < 4 { self.regs[i as usize] } else { get64(self.p, self.rsp + 0x28 + (i - 4) * 8).unwrap_or(0) } }
    fn string(&mut self, ptr: u64, wide: bool) -> Option<Vec<u8>> { read_str(self.p, ptr, wide ^ self.flip) }
}
/// printf arguments from a Windows x64 va_list (a pointer to consecutive 8-byte slots).
pub struct VaArgs<'a> { p: &'a Process, ptr: u64, flip: bool }
impl win_fmt::Args for VaArgs<'_> {
    fn next(&mut self) -> u64 { let v = get64(self.p, self.ptr).unwrap_or(0); self.ptr += 8; v }
    fn string(&mut self, ptr: u64, wide: bool) -> Option<Vec<u8>> { read_str(self.p, ptr, wide ^ self.flip) }
}
/// Checked argument reader for the secure formatting entry point.
struct CheckedWideArgs<'a> { p: &'a Process, ptr: u64, failed: bool }
impl win_fmt::Args for CheckedWideArgs<'_> {
    fn next(&mut self) -> u64 {
        let value = match get64(self.p, self.ptr) { Ok(v) => v, Err(_) => { self.failed = true; 0 } };
        match self.ptr.checked_add(8) { Some(next) => self.ptr = next, None => self.failed = true }
        value
    }
    fn string(&mut self, ptr: u64, wide: bool) -> Option<Vec<u8>> {
        let s = read_str(self.p, ptr, !wide); if s.is_none() { self.failed = true; } s
    }
}
fn read_str(p: &Process, ptr: u64, wide: bool) -> Option<Vec<u8>> {
    let u = read_units(p, ptr, wide, win_fmt::MAX_STR).ok()?;
    Some(if wide { String::from_utf16_lossy(&u).into_bytes() } else { u.into_iter().map(|c| c as u8).collect() })
}
fn fmt_of(p: &Process, ptr: u64, wide: bool) -> Result<Vec<u8>, i64> { Ok(if wide { w::cstr_w(p, ptr)?.into_bytes() } else { cstr_bytes(p, ptr, 1 << 16)? }) }

fn iob(p: &Process) -> Result<u64, i64> {
    let cur = with(p, |s| s.crt.iob); if cur != 0 { return Ok(cur); }
    // Imported _iob and the accessor APIs refer to the same three streams.
    let a = with(p, |s| s.crt_data + 0x100);
    with(p, |s| { s.crt.iob = a; for i in 0..3 { s.crt.files.insert(a + i * FILE_SIZE, i); } }); Ok(a)
}
fn fd_of(p: &Process, file: u64) -> Option<u64> { let _ = iob(p); with(p, |s| s.crt.files.get(&file).copied()) }
fn lock_crt(p: &Process, file: u64, numbered:bool) -> Result<u64, i64> {
    let tid = crate::sched::current_tid();
    loop {
        let result = with(p, |s| {
            if numbered {
                s.crt.locks.try_numbered(file as i32,tid)
            } else if !s.crt.files.contains_key(&file) {
                crate::win_critical::MutexAcquireResult::Invalid
            } else {
                s.crt.locks.try_file_lock(file, tid)
            }
        });
        match result {
            crate::win_critical::MutexAcquireResult::Acquired
            | crate::win_critical::MutexAcquireResult::Abandoned => return Ok(0),
            crate::win_critical::MutexAcquireResult::Busy => {
                if crate::sched::current_killed() { return Err(crate::syscall::EINTR); }
                crate::sched::sleep_ms(1);
            }
            crate::win_critical::MutexAcquireResult::Invalid => return Err(crate::syscall::EINVAL),
        }
    }
}
fn unlock_file(p: &Process, file: u64) -> Result<u64, i64> {
    let tid = crate::sched::current_tid();
    let released = with(p, |s| {
        s.crt.files.contains_key(&file) && s.crt.locks.unlock_file(file, tid)
    });
    if released { Ok(0) } else { Err(crate::syscall::EINVAL) }
}
fn lock_locales(p: &Process) -> Result<u64, i64> {
    let tid = crate::sched::current_tid();
    loop {
        let result = with(p, |s| s.crt.locks.try_lock_locales(tid));
        match result {
            crate::win_critical::MutexAcquireResult::Acquired
            | crate::win_critical::MutexAcquireResult::Abandoned => return Ok(0),
            crate::win_critical::MutexAcquireResult::Busy => {
                if crate::sched::current_killed() { return Err(crate::syscall::EINTR); }
                crate::sched::sleep_ms(1);
            }
            crate::win_critical::MutexAcquireResult::Invalid => return Err(crate::syscall::EINVAL),
        }
    }
}
fn unlock_locales(p: &Process) -> Result<u64, i64> {
    if with(p, |s| s.crt.locks.unlock_locales(crate::sched::current_tid())) {
        Ok(0)
    } else {
        Err(crate::syscall::EINVAL)
    }
}
fn write_stream(p: &Process, file: u64, data: &[u8]) -> Result<u64, i64> {
    let Some(fd) = fd_of(p, file) else {
        with(p, |s| s.crt.errors.insert(file));
        return Ok(u64::MAX);
    };
    match crate::linux::write_fd(p, fd, data) {
        Ok(n) => {
            if n != data.len() as u64 { with(p, |s| s.crt.errors.insert(file)); }
            Ok(n as u64)
        }
        Err(_) => {
            with(p, |s| s.crt.errors.insert(file));
            Ok(u64::MAX)
        }
    }
}
fn read_byte(p: &Process, file: u64) -> Option<u8> {
    let Some(fd) = fd_of(p, file) else {
        with(p, |s| s.crt.errors.insert(file));
        return None;
    };
    let Some(buf) = with(p, |s| s.crt.bufs.get(&file).copied()) else {
        let d = match crate::linux::read_fd(p, fd, 1) {
            Ok(data) => data,
            Err(_) => { with(p, |s| s.crt.errors.insert(file)); return None; }
        };
        if d.is_empty() { with(p, |s| s.crt.eof.insert(file)); return None; }
        return Some(d[0]);
    };
    let cnt = match get32(p, file + 16) { Ok(n) => n as i32, Err(_) => { with(p, |s| s.crt.errors.insert(file)); return None; } };
    let ptr = match get64(p, file) { Ok(v) => v, Err(_) => { with(p, |s| s.crt.errors.insert(file)); return None; } };
    if cnt > 0 {
        let b = match copy_in(p, ptr, 1) { Ok(v) => v[0], Err(_) => { with(p, |s| s.crt.errors.insert(file)); return None; } };
        if put64(p, file, ptr + 1).is_err() || put32(p, file + 16, (cnt - 1) as u32).is_err() {
            with(p, |s| s.crt.errors.insert(file));
            return None;
        }
        return Some(b);
    }
    let d = match crate::linux::read_fd(p, fd, 4096) {
        Ok(data) => data,
        Err(_) => { with(p, |s| s.crt.errors.insert(file)); return None; }
    };
    if d.is_empty() {
        with(p, |s| s.crt.eof.insert(file));
        if put64(p, file, buf).is_err() || put32(p, file + 16, 0).is_err() {
            with(p, |s| s.crt.errors.insert(file));
        }
        return None;
    }
    if copy_out(p, buf, &d).is_err()
        || put64(p, file, buf + 1).is_err()
        || put32(p, file + 16, (d.len() - 1) as u32).is_err()
    {
        with(p, |s| s.crt.errors.insert(file));
        return None;
    }
    Some(d[0])
}
fn set_errno(p: &Process, e: u32) { let a = errno_ptr(p).unwrap_or(0); let _ = put32(p, a, e); }
fn errno_ptr(p: &Process) -> Result<u64, i64> {
    let tid = crate::sched::current_tid();
    let e = with(p, |s| s.crt.errno.get(&tid).copied().unwrap_or(0));
    if e != 0 { return Ok(e); }
    let a = heap_alloc(p, 16, true)?;
    with(p, |s| s.crt.errno.insert(tid, a));
    Ok(a)
}
fn ints(p: &Process) -> Result<u64, i64> { let e = with(p, |s| s.crt.ints); if e != 0 { return Ok(e); } let a = heap_alloc(p, 64, true)?; with(p, |s| s.crt.ints = a); Ok(a) }
fn mainargs(p: &Process) -> Result<(u64, u64, u64, u64), i64> {
    if let Some(a) = with(p, |s| s.crt.args) { return Ok(a); }
    let (argv, env) = with(p, |s| (s.argv.clone(), s.env.iter().map(|(k, v)| alloc::format!("{}={}", k, v)).collect::<Vec<_>>()));
    let table = |list: &[String], wide: bool| -> Result<u64, i64> {
        let arr = heap_alloc(p, (list.len() as u64 + 1) * 8, true)?;
        for (i, s) in list.iter().enumerate() { let b: Vec<u8> = if wide { s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect() } else { s.as_bytes().to_vec() }; let at = heap_bytes(p, &b)?; put64(p, arr + i as u64 * 8, at)?; }
        Ok(arr)
    };
    let r = (table(&argv, false)?, table(&argv, true)?, table(&env, false)?, table(&env, true)?);
    let ip = ints(p)?; put32(p, ip, argv.len() as u32)?; put64(p, ip + 8, r.0)?; put64(p, ip + 16, r.1)?;
    with(p, |s| s.crt.args = Some(r)); Ok(r)
}
/// exit(): run atexit handlers (last registered first) in the program, then end it.
pub(crate) fn exit_with_atexit(p: &Arc<Process>, f: &mut TrapFrame, code: i64) -> Result<u64, i64> {
    let hs: VecDeque<(u64, [u64; 4])> = with(p, |s| core::mem::take(&mut s.crt.atexit)).into_iter().rev().map(|h| (h, [0; 4])).collect();
    if hs.is_empty() { w::exit(p.clone(), code) }
    w::run(p, f, Cont::new(f, hs, Finish::Exit(code)))
}
fn strtoi(s: &[u8], base: u32) -> (i128, usize, bool) {
    let mut i = 0; while i < s.len() && s[i].is_ascii_whitespace() { i += 1; }
    let mut neg = false; if i < s.len() && (s[i] == b'+' || s[i] == b'-') { neg = s[i] == b'-'; i += 1; }
    let mut base = base;
    if (base == 0 || base == 16) && i + 1 < s.len() && s[i] == b'0' && (s[i + 1] | 0x20) == b'x' && s.get(i + 2).is_some_and(|c| c.is_ascii_hexdigit()) { base = 16; i += 2; }
    else if base == 0 { base = if i < s.len() && s[i] == b'0' { 8 } else { 10 }; }
    let start = i; let mut v: i128 = 0; let mut over = false;
    while i < s.len() { let Some(d) = (s[i] as char).to_digit(36).filter(|&d| d < base) else { break }; v = v * base as i128 + d as i128; if v > u64::MAX as i128 { over = true; v = u64::MAX as i128; } i += 1; }
    if i == start { return (0, 0, false); }
    (if neg { -v } else { v }, i, over)
}
fn cmp_ret(o: core::cmp::Ordering) -> u64 { match o { core::cmp::Ordering::Less => (-1i64) as u64, core::cmp::Ordering::Equal => 0, _ => 1 } }
fn open_mode(mode: &str) -> (bool, u64, bool) { // (write, disposition, append)
    let plus = mode.contains('+');
    match mode.chars().next() { Some('w') => (true, 2, false), Some('a') => (true, 4, true), _ => (plus, 3, false) }
}
fn strerror_message(error: u32) -> &'static str {
    match error {
        0 => "No error",
        2 => "No such file or directory",
        12 => "Not enough space",
        13 => "Permission denied",
        22 => "Invalid argument",
        34 => "Result too large",
        _ => "Unknown error",
    }
}

// Shell sort keeps comparator arguments in the original guest array. One
// continuation per comparison allows nested guest calls without kernel recursion.
pub(crate) struct Sort {
    base: u64, count: u64, width: u64, callback: u64,
    gap: u64, index: u64, cursor: u64,
}
impl Sort {
    fn pair(&self) -> (u64, u64) {
        (self.base + (self.cursor - self.gap) * self.width,
         self.base + self.cursor * self.width)
    }

    pub(crate) fn compare(self, p: &Arc<Process>, f: &mut TrapFrame, rsp: u64) -> Result<u64, i64> {
        let (left, right) = self.pair();
        let steps = VecDeque::from([(self.callback, [left, right, 0, 0])]);
        let mut cont = Cont::new(f, steps, Finish::Sort(self));
        cont.ret_rsp = rsp;
        w::run(p, f, cont)
    }

    pub(crate) fn advance(&mut self, p: &Process, result: i32) -> Result<bool, i64> {
        if result > 0 {
            let (left, right) = self.pair();
            let mut off = 0;
            while off < self.width {
                let n = (self.width - off).min(4096);
                let a = copy_in(p, left + off, n)?;
                let b = copy_in(p, right + off, n)?;
                copy_out(p, left + off, &b)?;
                copy_out(p, right + off, &a)?;
                off += n;
            }
            self.cursor -= self.gap;
            if self.cursor >= self.gap { return Ok(true); }
        }
        self.index += 1;
        if self.index == self.count {
            self.gap /= 2;
            self.index = self.gap;
        }
        self.cursor = self.index;
        Ok(self.gap != 0)
    }
}

// The comparator is guest code. Resume the half-open search after each return.
pub(crate) struct Search {
    key: u64, base: u64, width: u64, callback: u64, lo: u64, hi: u64,
}
impl Search {
    fn mid(&self) -> u64 { self.lo + (self.hi - self.lo) / 2 }

    pub(crate) fn advance(&mut self, result: i32) -> Option<u64> {
        let mid = self.mid();
        match result {
            0 => return Some(self.base + mid * self.width),
            n if n < 0 => self.hi = mid,
            _ => self.lo = mid + 1,
        }
        (self.lo == self.hi).then_some(0)
    }

    pub(crate) fn compare(self, p: &Arc<Process>, f: &mut TrapFrame, rsp: u64) -> Result<u64, i64> {
        let element = self.base + self.mid() * self.width;
        let steps = VecDeque::from([(self.callback, [self.key, element, 0, 0])]);
        let mut cont = Cont::new(f, steps, Finish::Search(self));
        cont.ret_rsp = rsp;
        w::run(p, f, cont)
    }
}

pub(crate) fn unsupported_export(name: &str) -> bool {
    matches!(name,
        "strtok_s" | "wcstok_s" | "_gmtime64_s" | "wcsftime"
        | "setvbuf" | "__stdio_common_vsscanf"
        | "_copysign" | "_copysignf" | "_finite" | "_isnan" | "_isnanf"
        | "acos" | "acosf" | "acosh" | "acoshf" | "asin" | "asinf" | "asinh" | "asinhf"
        | "atan" | "atan2" | "atan2f" | "atanf" | "atanh" | "atanhf" | "cbrt" | "cbrtf"
        | "ceil" | "cos" | "cosf" | "cosh" | "coshf" | "exp" | "expf" | "floor" | "floorf"
        | "fma" | "fmaf" | "fmod" | "fmodf" | "frexp" | "ilogb" | "ilogbf"
        | "log" | "log10" | "log10f" | "log2" | "log2f" | "logf" | "modf" | "modff"
        | "pow" | "powf" | "sin" | "sinf" | "sinh" | "sinhf" | "sqrt" | "sqrtf"
        | "tan" | "tanf" | "tanh" | "tanhf" | "trunc" | "truncf"
        | "__initenv" | "__mb_cur_max" | "_access" | "_acmdln" | "_filbuf"
        | "_flsbuf" | "_fmode" | "_getcwd"
        | "_gmtime64" | "_localtime64" | "_lseeki64" | "_mktime64"
        | "_open_osfhandle" | "_pipe" | "_sys_errlist"
        | "_sys_nerr"
        | "_wmkdir" | "atof"
        | "div" | "iswctype" | "raise" | "strcoll" | "strftime" | "strpbrk"
        | "strspn" | "strxfrm" | "wcscoll" | "wcstombs" | "wcsxfrm"
        | "_flushall"
        | "_register_thread_local_exe_atexit_callback" | "_XcptFilter"
        | "__CxxFrameHandler" | "__CxxFrameHandler3" | "__CxxFrameHandler4"
    )
}

// exports:msvcrt
pub(crate) fn msvcrt(p: &Arc<Process>, f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    let wide = name.starts_with("wcs") || name.starts_with('w') && name.contains("printf") || name.starts_with("_w") || name.starts_with("fw") || name.starts_with("vfw") || name.starts_with("vsw") || name.starts_with("vw");
    Some((|| -> Result<u64, i64> { match name {
        "malloc" => heap_alloc(p, a[0], false),
        "calloc" => { let n = a[0].checked_mul(a[1]).filter(|&n| n < 1 << 32); match n { Some(n) => heap_alloc(p, n, true), None => Ok(0) } }
        "realloc" => { if a[1] == 0 { heap_free(p, a[0]); return Ok(0); } w::heap_realloc(p, a[0], a[1], false) }
        "free" => { if a[0] != 0 { heap_free(p, a[0]); } Ok(0) }
        "_msize" => Ok(with(p, |s| s.heap_live.get(&a[0]).copied()).unwrap_or(u64::MAX)),
        "memcpy" | "memmove" => { let mut off = 0; let n = a[2].min(1 << 30); let tmp: Vec<Vec<u8>> = { let mut v = Vec::new(); while off < n { let c = (n - off).min(1 << 20); v.push(copy_in(p, a[1] + off, c)?); off += c; } v };
            let mut off = 0; for b in tmp { copy_out(p, a[0] + off, &b)?; off += b.len() as u64; } Ok(a[0]) }
        "memset" => { let mut off = 0; let n = a[2].min(1 << 30); let blk = vec![a[1] as u8; n.min(1 << 20) as usize]; while off < n { let c = (n - off).min(1 << 20); copy_out(p, a[0] + off, &blk[..c as usize])?; off += c; } Ok(a[0]) }
        "memcmp" => { let n = a[2].min(1 << 24); let (x, y) = (copy_in(p, a[0], n)?, copy_in(p, a[1], n)?); Ok(cmp_ret(x.cmp(&y))) }
        "memchr" => { let n = a[2].min(1 << 24); let b = copy_in(p, a[0], n)?; Ok(b.iter().position(|&c| c == a[1] as u8).map(|i| a[0] + i as u64).unwrap_or(0)) }
        "strlen" => Ok(cstr_bytes(p, a[0], 1 << 24)?.len() as u64),
        "strnlen" => Ok(cstr_bytes(p, a[0], a[1].min(1 << 24) as usize)?.len() as u64),
        // The default CRT locale is C. Its locale-name slots are null.
        "___lc_locale_name_func" => Ok(with(p,|s|s.crt_data+0x800)),
        "___lc_codepage_func" => Ok(0),
        "___mb_cur_max_func" => Ok(1),
        "__pctype_func" => Ok(with(p,|s|s.crt_data+0x400)),
        "ceilf" => Ok(win_fmt::ceilf_bits(a[1] as u32) as u64),
        "_wsplitpath" | "_splitpath" => {
            let wd=name=="_wsplitpath";
            if a[0]==0 {set_errno(p,22);return Ok(0);}
            let path=cstr(p,a[0],wd)?;
            let split=if path.as_bytes().get(1)==Some(&b':') && path.as_bytes()[0].is_ascii_alphabetic(){2}else{0};
            let (drive,tail)=path.split_at(split);
            let (dir,file)=tail.split_at(tail.rfind(['\\','/']).map_or(0,|i|i+1));
            let (stem,ext)=file.split_at(file.rfind('.').unwrap_or(file.len()));
            for (dest,value,cap) in [(a[1],drive,3),(a[2],dir,256),(a[3],stem,256),(arg(p,f,4)?,ext,256)] {
                if dest!=0 && w::put_str(p,dest,cap,value,wd)?.is_err(){set_errno(p,34);return Ok(0);}
            }
            Ok(0)
        }
        "_wmakepath" | "_makepath" => {
            let wd=name=="_wmakepath";
            if a[0]==0 {set_errno(p,22);return Ok(0);}
            let part=|ptr|if ptr==0 {Ok(String::new())}else{cstr(p,ptr,wd)};
            let mut out=String::new();
            if let Some(letter)=part(a[1])?.chars().next(){out.push(letter);out.push(':');}
            let dir=part(a[2])?;
            out.push_str(&dir);
            if !dir.is_empty() && !dir.ends_with(['\\','/']) {out.push('\\');}
            out.push_str(&part(a[3])?);
            let ext=part(arg(p,f,4)?)?;
            if !ext.is_empty() && !ext.starts_with('.') {out.push('.');}
            out.push_str(&ext);
            if w::put_str(p,a[0],260,&out,wd)?.is_err(){set_errno(p,34);}
            Ok(0)
        }
        "wcsnlen" => {
            if a[1]==0 {return Ok(0);}
            Ok(read_units(p,a[0],true,a[1].min(1<<23) as usize)?.len() as u64)
        }
        "wcslen" => Ok(read_units(p, a[0], true, 1 << 23)?.len() as u64),
        "strcpy" | "strcat" | "wcscpy" | "wcscat" => {
            let wd = name.starts_with("wcs"); let src = read_units(p, a[1], wd, 1 << 22)?; let dst = if name.ends_with("cat") { a[0] + read_units(p, a[0], wd, 1 << 22)?.len() as u64 * if wd { 2 } else { 1 } } else { a[0] };
            let mut b: Vec<u8> = if wd { src.iter().flat_map(|u| u.to_le_bytes()).collect() } else { src.iter().map(|&u| u as u8).collect() }; b.extend_from_slice(if wd { &[0, 0] } else { &[0] }); copy_out(p, dst, &b)?; Ok(a[0]) }
        "wcsncpy" => {
            if a[2] == 0 { return Ok(a[0]); }
            if a[2] > 1 << 23 { return Err(-22); }
            let n = a[2] as usize;
            let src = read_units(p, a[1], true, n)?;
            let mut out = vec![0u8; n*2];
            for (dest,unit) in out.chunks_exact_mut(2).zip(src) {
                dest.copy_from_slice(&unit.to_le_bytes());
            }
            copy_out(p,a[0],&out)?;
            Ok(a[0])
        }
        "strcpy_s" | "strcat_s" | "strncpy_s" | "strncat_s" | "wcscpy_s" | "wcscat_s" | "wcsncpy_s" | "wcsncat_s" => {
            let wide = name.starts_with("wcs");
            let width = if wide { 2 } else { 1 };
            let append = name.ends_with("cat_s");
            let counted = name.contains("ncpy") || name.contains("ncat");
            let truncate = counted && a[3] == u64::MAX;
            if a[0] == 0 || a[1] == 0 || a[1] > 1<<24 { set_errno(p,22); return Ok(22); }
            let clear = |code| -> Result<u64,i64> {
                copy_out(p,a[0],&[0,0][..width])?;
                set_errno(p,code);
                Ok(code as u64)
            };
            let cap = a[1] as usize;
            let prefix = if append { read_units(p,a[0],wide,cap)?.len() } else { 0 };
            if prefix == cap { return clear(22); }
            let room = cap - prefix;
            let limit = if counted { room.min(a[3] as usize) } else { room };
            if a[2] == 0 && limit != 0 { return clear(22); }
            let mut units = if limit == 0 { Vec::new() } else { read_units(p,a[2],wide,limit)? };
            let overflow = units.len() == room;
            if overflow && !truncate { return clear(34); }
            if overflow { units.pop(); }
            units.push(0);
            let mut out = Vec::with_capacity(units.len()*width);
            for unit in units { out.extend_from_slice(&unit.to_le_bytes()[..width]); }
            copy_out(p,a[0]+(prefix*width) as u64,&out)?;
            Ok(if overflow { 80 } else { 0 })
        }
        "strncpy" => { let n = a[2].min(1 << 24) as usize; let mut s = cstr_bytes(p, a[1], n)?; s.resize(n, 0); copy_out(p, a[0], &s)?; Ok(a[0]) }
        "strncat" => { let d = cstr_bytes(p, a[0], 1 << 22)?.len() as u64; let mut s = cstr_bytes(p, a[1], a[2].min(1 << 22) as usize)?; s.push(0); copy_out(p, a[0] + d, &s)?; Ok(a[0]) }
        "strcmp" | "strncmp" | "_stricmp" | "_strnicmp" | "stricmp" | "_strcmpi" | "wcscmp" | "wcsncmp" | "_wcsicmp" | "_wcsnicmp" => {
            let wd = name.starts_with("wcs") || name.starts_with("_wcs"); let lim = if name.contains("ncmp") || name.contains("nicmp") { a[2].min(1 << 22) as usize } else { 1 << 22 };
            let (mut x, mut y) = (read_units(p, a[0], wd, lim)?, read_units(p, a[1], wd, lim)?);
            if name.contains('i') && name != "strcmp" { for v in [&mut x, &mut y] { for c in v.iter_mut() { if (b'A' as u16..=b'Z' as u16).contains(c) { *c += 32; } } } }
            Ok(cmp_ret(x.cmp(&y))) }
        "wcschr" | "wcsrchr" => {
            // Search UTF-16 code units, including the terminating NUL. Keep the
            // temporary buffer bounded even for long paths and unaligned input.
            let mut addr = a[0];
            let mut found = 0;
            loop {
                let bytes = ((4096 - (addr & 4095)) & !1).max(2);
                let block = copy_in(p, addr, bytes)?;
                for pair in block.chunks_exact(2) {
                    let unit = u16::from_le_bytes([pair[0], pair[1]]);
                    if unit == a[1] as u16 {
                        found = addr;
                        if name == "wcschr" { return Ok(found); }
                    }
                    if unit == 0 { return Ok(found); }
                    addr = addr.checked_add(2).ok_or(-14i64)?;
                }
            }
        }
        "strchr" | "strrchr" => { let s = cstr_bytes(p, a[0], 1 << 22)?; let c = a[1] as u8; if c == 0 { return Ok(a[0] + s.len() as u64); }
            let pos = if name == "strchr" { s.iter().position(|&x| x == c) } else { s.iter().rposition(|&x| x == c) }; Ok(pos.map(|i| a[0] + i as u64).unwrap_or(0)) }
        "strstr" => { let (h, n) = (cstr_bytes(p, a[0], 1 << 22)?, cstr_bytes(p, a[1], 1 << 16)?); if n.is_empty() { return Ok(a[0]); } Ok(h.windows(n.len()).position(|x| x == &n[..]).map(|i| a[0] + i as u64).unwrap_or(0)) }
        "_strdup" | "strdup" => { let s = cstr_bytes(p, a[0], 1 << 22)?; heap_bytes(p, &s) }
        "toupper" => Ok((a[0] as u8 as char).to_ascii_uppercase() as u64 | if a[0] > 255 { a[0] & !0xFF } else { 0 }),
        "tolower" => Ok((a[0] as u8 as char).to_ascii_lowercase() as u64 | if a[0] > 255 { a[0] & !0xFF } else { 0 }),
        "isdigit" | "isalpha" | "isalnum" | "isspace" | "isupper" | "islower" | "isxdigit" | "isprint" | "ispunct" | "iscntrl" => {
            if a[0] > 255 { return Ok(0); } let c = a[0] as u8;
            Ok(match name { "isdigit" => c.is_ascii_digit(), "isalpha" => c.is_ascii_alphabetic(), "isalnum" => c.is_ascii_alphanumeric(), "isspace" => c.is_ascii_whitespace() || c == 0x0B, "isupper" => c.is_ascii_uppercase(), "islower" => c.is_ascii_lowercase(), "isxdigit" => c.is_ascii_hexdigit(), "isprint" => (0x20..0x7F).contains(&c), "ispunct" => c.is_ascii_punctuation(), _ => c.is_ascii_control() } as u64) }
        "atoi" | "atol" => Ok(strtoi(&cstr_bytes(p, a[0], 256)?, 10).0.clamp(i32::MIN as i128, i32::MAX as i128) as i32 as i64 as u64),
        "atoll" | "_atoi64" => Ok(strtoi(&cstr_bytes(p, a[0], 256)?, 10).0.clamp(i64::MIN as i128, i64::MAX as i128) as i64 as u64),
        "_wtoi" | "_wtol" => {
            let s: Vec<u8> = read_units(p, a[0], true, 256)?.into_iter().map(|u| if u < 128 { u as u8 } else { 0xFF }).collect();
            Ok(strtoi(&s, 10).0.clamp(i32::MIN as i128, i32::MAX as i128) as i32 as i64 as u64)
        }
        "_wtoll" | "_wtoi64" => {
            let s: Vec<u8> = read_units(p, a[0], true, 256)?.into_iter().map(|u| if u < 128 { u as u8 } else { 0xFF }).collect();
            Ok(strtoi(&s, 10).0.clamp(i64::MIN as i128, i64::MAX as i128) as i64 as u64)
        }
        "strtol" | "strtoul" | "strtoll" | "strtoull" | "_strtoi64" | "_strtoui64" | "wcstol" | "wcstoul" | "wcstoll" | "wcstoull" | "_wcstoi64" | "_wcstoui64" => {
            let wd = name.contains("wcs");
            let s: Vec<u8> = if wd {
                read_units(p, a[0], true, 4096)?.into_iter().map(|u| if u < 128 { u as u8 } else { 0xFF }).collect()
            } else {
                cstr_bytes(p, a[0], 4096)?
            };
            let (v, used, over) = strtoi(&s, a[2] as u32);
            if a[1] != 0 { put64(p, a[1], a[0] + (used as u64) * if wd { 2 } else { 1 })?; }
            let is_32_signed = matches!(name, "strtol" | "wcstol");
            let is_32_unsigned = matches!(name, "strtoul" | "wcstoul");
            let is_64_signed = matches!(name, "strtoll" | "_strtoi64" | "wcstoll" | "_wcstoi64");
            let (lo, hi): (i128, i128) = if is_32_signed { (i32::MIN as i128, i32::MAX as i128) }
                else if is_32_unsigned { (-(u32::MAX as i128), u32::MAX as i128) }
                else if is_64_signed { (i64::MIN as i128, i64::MAX as i128) }
                else { (-(u64::MAX as i128), u64::MAX as i128) };
            if over || v < lo || v > hi { set_errno(p, 34); return Ok(if v < 0 { lo as i64 as u64 } else { hi as u64 }); } // ERANGE
            Ok(if name.contains('u') { (v as i64 as u64) & if is_32_unsigned { 0xFFFF_FFFF } else { u64::MAX } } else { v as i64 as u64 }) }
        "abs" | "labs" => Ok((a[0] as u32 as i32).unsigned_abs() as u64), "llabs" | "_abs64" => Ok((a[0] as i64).unsigned_abs()),
        "printf" | "wprintf" => { let fm = fmt_of(p, a[0], wide)?; let mut ca = CallArgs::new(p, f, 1); ca.flip = wide; let out = win_fmt::format(&fm, &mut ca); let fl = iob(p)? + FILE_SIZE; if write_stream(p, fl, &out)? != out.len() as u64 { return Ok(u64::MAX); } Ok(out.len() as u64) }
        "fprintf" | "fwprintf" => { let fm = fmt_of(p, a[1], wide)?; let mut ca = CallArgs::new(p, f, 2); ca.flip = wide; let out = win_fmt::format(&fm, &mut ca); if write_stream(p, a[0], &out)? != out.len() as u64 { return Ok(u64::MAX); } Ok(out.len() as u64) }
        "vprintf" | "vwprintf" => { let fm = fmt_of(p, a[0], wide)?; let out = win_fmt::format(&fm, &mut VaArgs { p, ptr: a[1], flip: wide }); let fl = iob(p)? + FILE_SIZE; if write_stream(p, fl, &out)? != out.len() as u64 { return Ok(u64::MAX); } Ok(out.len() as u64) }
        "vfprintf" | "vfwprintf" => { let fm = fmt_of(p, a[1], wide)?; let out = win_fmt::format(&fm, &mut VaArgs { p, ptr: a[2], flip: wide }); if write_stream(p, a[0], &out)? != out.len() as u64 { return Ok(u64::MAX); } Ok(out.len() as u64) }
        "sprintf" | "snprintf" | "_snprintf" | "vsprintf" | "vsnprintf" | "_vsnprintf" => {
            let counted = name.contains("nprintf"); let fi = if counted { 2 } else { 1 }; let cap = if counted { a[1] } else { u64::MAX };
            let fm = fmt_of(p, a[fi], false)?;
            let out = if name.starts_with('v') || name.starts_with("_v") { win_fmt::format(&fm, &mut VaArgs { p, ptr: a[fi + 1], flip: false }) } else { win_fmt::format(&fm, &mut CallArgs::new(p, f, fi as u64 + 1)) };
            if cap == 0 { return Ok(out.len() as u64); }
            let n = (out.len() as u64).min(cap.saturating_sub(if name.starts_with('_') { 0 } else { 1 }));
            let mut b = out[..n as usize].to_vec(); if n < cap { b.push(0); } copy_out(p, a[0], &b)?;
            Ok(if name.starts_with('_') && (out.len() as u64) > cap { u64::MAX } else { out.len() as u64 }) }
        "__stdio_common_vfprintf" | "__stdio_common_vfwprintf" => { let wd = name.contains("vfw"); let fm = fmt_of(p, a[2], wd)?; let out = win_fmt::format(&fm, &mut VaArgs { p, ptr: arg(p, f, 4)?, flip: wd }); if write_stream(p, a[1], &out)? != out.len() as u64 { return Ok(u64::MAX); } Ok(out.len() as u64) }
        "__stdio_common_vsprintf_s" | "__stdio_common_vsnprintf_s" => {
            let (buf, cap) = (a[1], a[2]);
            let bounded = name == "__stdio_common_vsnprintf_s";
            let limit = if bounded { a[3] } else { cap };
            let fmt = if bounded { arg(p, f, 4)? } else { a[3] };
            if buf == 0 || cap == 0 || fmt == 0 {
                if buf != 0 && cap != 0 { copy_out(p, buf, &[0])?; }
                set_errno(p, 22);
                return Ok(u64::MAX);
            }
            let fm = fmt_of(p, fmt, false)?;
            let mut out = win_fmt::format(&fm, &mut VaArgs {
                p, ptr: arg(p, f, if bounded { 6 } else { 5 })?, flip: false
            });
            let len = out.len() as u64;
            if len >= cap && limit >= cap && limit != u64::MAX {
                copy_out(p, buf, &[0])?;
                set_errno(p, 34);
                return Ok(u64::MAX);
            }
            let written = len.min(cap - 1).min(limit);
            out.truncate(written as usize);
            out.push(0);
            copy_out(p, buf, &out)?;
            Ok(if written == len { len } else { u64::MAX })
        }
        "__stdio_common_vsprintf" => { let (opts, buf, cap) = (a[0], a[1], a[2]); let fm = fmt_of(p, a[3], false)?; let out = win_fmt::format(&fm, &mut VaArgs { p, ptr: arg(p, f, 5)?, flip: false });
            if buf == 0 || cap == 0 { return Ok(out.len() as u64); }
            let n = (out.len() as u64).min(cap - 1); let mut b = out[..n as usize].to_vec(); b.push(0); copy_out(p, buf, &b)?;
            Ok(if (out.len() as u64) < cap { out.len() as u64 } else if opts & 2 != 0 { out.len() as u64 } else { u64::MAX }) }
        "_snwprintf" | "_vsnwprintf" => {
            if a[2]==0 || (a[0]==0 && a[1]!=0) {set_errno(p,22);return Ok(u32::MAX as u64);}
            let fmt=fmt_of(p,a[2],true)?;
            let (units,result)=if name=="_vsnwprintf" {
                win_fmt::legacy_wide(&fmt,&mut VaArgs{p,ptr:a[3],flip:false},a[1])
            } else {
                win_fmt::legacy_wide(&fmt,&mut CallArgs::new(p,f,3),a[1])
            };
            if !units.is_empty() {
                let bytes:Vec<u8>=units.into_iter().flat_map(u16::to_le_bytes).collect();
                copy_out(p,a[0],&bytes)?;
            }
            Ok(result as u32 as u64)
        }
        "__stdio_common_vswprintf" => { let (opts, buf, cap) = (a[0], a[1], a[2]); let fm = fmt_of(p, a[3], true)?; let out = win_fmt::format(&fm, &mut VaArgs { p, ptr: arg(p, f, 5)?, flip: true });
            let units: Vec<u16> = String::from_utf8_lossy(&out).encode_utf16().collect();
            if buf == 0 || cap == 0 { return Ok(units.len() as u64); }
            let n = (units.len() as u64).min(cap - 1); let mut bytes: Vec<u8> = units[..n as usize].iter().flat_map(|u| u.to_le_bytes()).collect(); bytes.extend_from_slice(&[0, 0]); copy_out(p, buf, &bytes)?;
            Ok(if (units.len() as u64) < cap { units.len() as u64 } else if opts & 2 != 0 { units.len() as u64 } else { u64::MAX }) }
        "__stdio_common_vsnwprintf_s" => {
            // x64: options, buffer, capacity, count, format, locale, va_list.
            let (opts, buf, cap, count) = (a[0], a[1], a[2], a[3]);
            if buf == 0 && cap == 0 && count == 0 { return Ok(0); }
            let fmt = arg(p, f, 4)?; let locale = arg(p, f, 5)?; let args = arg(p, f, 6)?;
            if buf == 0 || cap == 0 { set_errno(p, 22); return Ok(u64::MAX); }
            if fmt == 0 || opts & !0x24 != 0 || locale != 0 { copy_out(p, buf, &[0, 0])?; set_errno(p, 22); return Ok(u64::MAX); }
            let fm = fmt_of(p, fmt, true)?;
            if !win_fmt::supported_secure_wide_format(&fm) { copy_out(p, buf, &[0, 0])?; set_errno(p, 22); return Ok(u64::MAX); }
            let mut reader = CheckedWideArgs { p, ptr: args, failed: false };
            let out = win_fmt::format(&fm, &mut reader);
            if reader.failed { copy_out(p, buf, &[0, 0])?; set_errno(p, 22); return Ok(u64::MAX); }
            let (units, result, error) = win_fmt::secure_wide_ascii(&out, cap, count);
            if let Some(e) = error { set_errno(p, e); }
            let bytes: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
            copy_out(p, buf, &bytes)?;
            Ok(result as u64)
        }
        "__acrt_iob_func" => Ok(iob(p)? + (a[0] & 3) * FILE_SIZE),
        "__iob_func" => iob(p),
        "puts" => { let mut s = cstr_bytes(p, a[0], 1 << 20)?; s.push(b'\n'); let fl = iob(p)? + FILE_SIZE; if write_stream(p, fl, &s)? != s.len() as u64 { return Ok(u64::MAX); } Ok(0) }
        "putchar" | "_putch" => { let fl = iob(p)? + FILE_SIZE; if write_stream(p, fl, &[a[0] as u8])? != 1 { return Ok(u64::MAX); } Ok(a[0] & 0xFF) }
        "fputs" => { let s = cstr_bytes(p, a[0], 1 << 20)?; Ok(if write_stream(p, a[1], &s)? == s.len() as u64 { 0 } else { u64::MAX }) }
        "fputwc" => {
            let unit = a[0] as u16;
            let Some(ch) = char::from_u32(unit as u32) else {
                with(p, |s| s.crt.errors.insert(a[1]));
                set_errno(p, 42);
                return Ok(0xffff);
            };
            let mut bytes = [0; 4];
            let data = ch.encode_utf8(&mut bytes).as_bytes();
            Ok(if write_stream(p, a[1], data)? == data.len() as u64 { unit as u64 } else { 0xffff })
        }
        "fputws" => {
            let text = w::cstr_w(p, a[0])?;
            Ok(if write_stream(p, a[1], text.as_bytes())? == text.len() as u64 { 0 } else { u64::MAX })
        }
        "fputc" | "putc" => Ok(if write_stream(p, a[1], &[a[0] as u8])? == 1 { a[0] & 0xFF } else { u64::MAX }),
        "fwrite" => { let n = a[1].saturating_mul(a[2]).min(1 << 26); if n == 0 { return Ok(0); } let mut off = 0; while off < n { let c = (n - off).min(1 << 20); let b = copy_in(p, a[0] + off, c)?; let written = write_stream(p, a[3], &b)?; if written == u64::MAX { break; } off += written.min(c); if written < c { break; } } Ok(off / a[1].max(1)) }
        "fflush" => {
            if a[0] == 0 { return Ok(0); }
            let stream = with(p, |s| {
                s.crt.files.contains_key(&a[0]).then(|| s.crt.bufs.get(&a[0]).copied())
            });
            match stream {
                None => { set_errno(p, 9); Ok(u64::MAX) }
                Some(Some(buf)) => {
                    if put64(p, a[0], buf).is_err() || put32(p, a[0] + 16, 0).is_err() {
                        with(p, |s| s.crt.errors.insert(a[0]));
                        Ok(u64::MAX)
                    } else { Ok(0) }
                }
                Some(None) => Ok(0),
            }
        }
        "_stat64" | "_wstat64" | "_fstat64" => {
            if a[1] == 0 { set_errno(p, 22); return Ok(u64::MAX); }
            let mut executable = false;
            let node = if name == "_fstat64" {
                let Some(file) = w::file_of(p, w::fd2h(a[0] as u32 as u64)) else {
                    set_errno(p, 9); return Ok(u64::MAX);
                };
                file.node.clone()
            } else {
                if a[0] == 0 { set_errno(p, 22); return Ok(u64::MAX); }
                let raw = cstr(p, a[0], name == "_wstat64")?;
                if raw.is_empty() { set_errno(p, 2); return Ok(u64::MAX); }
                let path = w::win_path(p, &raw);
                executable = path.rsplit_once('.').is_some_and(|(_, ext)|
                    ["exe", "com", "bat", "cmd"].iter().any(|e| ext.eq_ignore_ascii_case(e)));
                let Ok(node) = crate::fs::lookup(&path) else {
                    set_errno(p, 2); return Ok(u64::MAX);
                };
                node
            };
            // Microsoft _stat64 uses 32-bit device IDs, 16-bit mode and
            // eight-byte aligned size and Unix timestamps, including on LLP64.
            let mut data = [0u8; 56];
            let mut mode: u16 = if node.is_dir() { 0o040555 } else { 0o100444 };
            if executable { mode |= 0o111; }
            if !node.readonly && *node.mode.lock() & 0o222 != 0 { mode |= 0o222; }
            data[6..8].copy_from_slice(&mode.to_le_bytes());
            data[8..10].copy_from_slice(&1u16.to_le_bytes());
            if !node.is_dir() { data[24..32].copy_from_slice(&(node.size() as u64).to_le_bytes()); }
            let stamp = node.mtime().to_le_bytes();
            for field in data[32..].chunks_exact_mut(8) { field.copy_from_slice(&stamp); }
            if copy_out(p, a[1], &data).is_err() { set_errno(p, 14); return Ok(u64::MAX); }
            Ok(0)
        }
        "_wfindfirst64" | "_wfindnext64" | "_findclose" => {
            match w::crt_find(p, name, a[0], a[1]) {
                Ok(result) => Ok(result),
                Err(errno) => { set_errno(p, errno); Ok(u64::MAX) }
            }
        }
        "_wfullpath" | "_wgetcwd" => {
            let cwd = name == "_wgetcwd";
            let raw = if cwd || a[1] == 0 { String::new() } else { w::cstr_w(p, a[1])? };
            let full = w::to_win(&w::win_path(p, if raw.is_empty() { "." } else { &raw }));
            let required = full.encode_utf16().count() as u64 + 1;
            let cap = if cwd {
                if (a[1] as i32) < 0 { set_errno(p, 22); return Ok(0); }
                a[1] as u32 as u64
            } else { a[2] };
            let dst = if a[0] == 0 {
                // _wfullpath ignores maxLength when allocating its own result.
                let units = if cwd { required.max(cap) } else { required };
                let ptr = heap_alloc(p, units * 2, false)?;
                if ptr == 0 { set_errno(p, 12); return Ok(0); }
                ptr
            } else {
                if cap < required { set_errno(p, if cap == 0 { 22 } else { 34 }); return Ok(0); }
                a[0]
            };
            w::put_str(p, dst, required, &full, true)?.map_err(|_| -14i64)?;
            Ok(dst)
        }
        "_open" | "_wopen" => {
            let flags = a[1] as u32;
            let access = flags & 3;
            let create = flags & 0x100 != 0;
            let truncate = flags & 0x200 != 0;
            let exclusive = flags & 0x400 != 0;
            let append = flags & 8 != 0;
            if a[0] == 0 || flags & !0x87bb != 0 || access == 3 ||
                (access == 0 && (truncate || append || create)) || (exclusive && !create) {
                set_errno(p, 22); return Ok(u64::MAX);
            }
            let disposition = match (create, exclusive, truncate) {
                (true, true, _) => 1,
                (true, false, true) => 2,
                (true, false, false) => 4,
                (false, _, true) => 5,
                _ => 3,
            };
            let path = cstr(p, a[0], name == "_wopen")?;
            if path.is_empty() {
                set_errno(p, 2);
                return Ok(u64::MAX);
            }
            let opened = w::open_descriptor(p, &w::win_path(p, &path), access, disposition, append, a[2] as u32)?;
            match opened {
                Ok(fd) => Ok(fd),
                Err(code) => {
                    set_errno(p, match code { 2 | 3 => 2, 5 => 13, 80 | 183 => 17, _ => 22 });
                    Ok(u64::MAX)
                }
            }
        }
        "_getpid" => Ok(p.pid),
        "_commit" => match w::flush_file_handle(p, w::fd2h(a[0] as u32 as u64)) {
            Ok(()) => Ok(0),
            Err(code) => { set_errno(p, if code == 6 { 9 } else { 5 }); Ok(u64::MAX) }
        },
        "freopen" => {
            let stream = a[2];
            if a[0] == 0 || a[1] == 0 || stream == 0 {
                set_errno(p, 22); return Ok(0);
            }
            let raw = cstr(p, a[0], false)?;
            let mode = cstr(p, a[1], false)?;
            if raw.is_empty() || !matches!(mode.as_bytes().first(), Some(b'r' | b'w' | b'a')) {
                set_errno(p, 22); return Ok(0);
            }
            let base = iob(p)?;
            if lock_crt(p, stream, false).is_err() { set_errno(p, 9); return Ok(0); }
            let (write, disposition, append) = open_mode(&mode);
            #[cfg(debug_assertions)]
            crate::kprintln!("HKOS_WIN_FREOPEN pid={} path={:?} mode={:?} stream={:#x}", p.pid, w::win_path(p, &raw), mode, stream);
            let opened = if raw.eq_ignore_ascii_case("CONOUT$") && write {
                Ok(Ok(if stream == base + 2 * FILE_SIZE { 2 } else { 1 }))
            } else if raw.eq_ignore_ascii_case("CONIN$") && !write {
                Ok(Ok(0))
            } else {
                w::open_path(p, &w::win_path(p, &raw), write, disposition)
            };
            let fd = match opened {
                Ok(Ok(fd)) => fd,
                error => {
                    let _ = unlock_file(p, stream);
                    set_errno(p, match error { Ok(Err(2 | 3)) => 2, Ok(Err(5)) => 13, _ => 22 });
                    return Ok(0);
                }
            };
            if append {
                if let Some(file) = w::file_of(p, w::fd2h(fd)) { file.seek(file.node.size()); }
            }
            let old = with(p, |s| {
                s.crt.eof.remove(&stream);
                s.crt.errors.remove(&stream);
                s.crt.files.insert(stream, fd)
            });
            if let Some(old) = old.filter(|&old| old > 2 && old != fd) {
                let _ = w::close_fd(p, old);
            }
            unlock_file(p, stream)?;
            Ok(stream)
        }
        "_fdopen" | "fopen" | "_wfopen" | "_wfsopen" | "fopen_s" | "_wfopen_s" => {
            let s_ = name.ends_with("_s"); let (pn, pm) = if s_ { (a[1], a[2]) } else { (a[0], a[1]) };
            let fd = if name == "_fdopen" {
                let mode = cstr(p, pm, false)?;
                let fd = pn as u32 as u64;
                let Some(file) = w::file_of(p, w::fd2h(fd)) else { set_errno(p, 9); return Ok(0); };
                if !matches!(mode.as_bytes().first(), Some(b'r' | b'w' | b'a')) ||
                    (open_mode(&mode).0 && !file.writable) { set_errno(p, 22); return Ok(0); }
                if mode.starts_with('a') { file.seek(file.node.size()); }
                fd
            } else {
            let (path, mode) = (w::win_path(p, &cstr(p, pn, wide)?), cstr(p, pm, wide)?); let (wr, disp, app) = open_mode(&mode);
            let r = w::open_path(p, &path, wr, disp)?;
            let fd = match r { Ok(fd) => fd, Err(_) => { set_errno(p, 2); if s_ { put64(p, a[0], 0)?; return Ok(2); } return Ok(0) } };
            if app { if let Some(of) = w::file_of(p, w::fd2h(fd)) { of.seek(of.node.size()); } }
            fd
            };
            let fl = heap_alloc(p, FILE_SIZE, true)?;
            let buf = heap_alloc(p, 4096, false)?;
            put64(p, fl, buf)?;
            put64(p, fl + 8, buf)?;
            put32(p, fl + 16, 0)?;
            with(p, |s| { s.crt.files.insert(fl, fd); s.crt.bufs.insert(fl, buf); s.crt.eof.remove(&fl); s.crt.errors.remove(&fl); });
            if s_ { put64(p, a[0], fl)?; return Ok(0); } Ok(fl) }
        "fclose" => {
            if let Err(e) = lock_crt(p, a[0],false) {
                set_errno(p, if e == crate::syscall::EINTR { 4 } else { 9 });
                return Ok(u64::MAX);
            }
            let tid = crate::sched::current_tid();
            let closed = with(p, |s| {
                if !s.crt.files.contains_key(&a[0]) { return Err(9); }
                if !s.crt.locks.close_file(a[0], tid) { return Err(16); }
                s.crt.eof.remove(&a[0]);
                s.crt.errors.remove(&a[0]);
                Ok((s.crt.files.remove(&a[0]), s.crt.bufs.remove(&a[0])))
            });
            let (fd, buf) = match closed {
                Ok((Some(fd), buf)) => (fd, buf),
                Ok((None, _)) | Err(9) => { set_errno(p, 9); return Ok(u64::MAX); }
                Err(e) => { set_errno(p, e); return Ok(u64::MAX); }
            };
            if let Some(b) = buf { heap_free(p, b); }
            if fd > 2 { let _ = w::close_fd(p,fd); }
            // freopen can redirect a static standard stream to an ordinary descriptor.
            let base = iob(p)?;
            if !(base..base + 3 * FILE_SIZE).contains(&a[0]) { heap_free(p, a[0]); }
            Ok(0)
        }
        "fread" => { let n = a[1].saturating_mul(a[2]).min(1 << 26); let mut got = Vec::new(); while (got.len() as u64) < n { match read_byte(p, a[3]) { Some(b) => got.push(b), None => break } if got.len() % 65536 == 0 { copy_out(p, a[0] + got.len() as u64 - 65536, &got[got.len() - 65536..])?; } }
            let done = got.len() / 65536 * 65536; copy_out(p, a[0] + done as u64, &got[done..])?; Ok(got.len() as u64 / a[1].max(1)) }
        "fgets" => { let cap = (a[1] as u32 as i32).max(0) as usize; if cap == 0 { return Ok(0); } let mut v = Vec::new();
            while v.len() + 1 < cap { match read_byte(p, a[2]) { Some(b) => { v.push(b); if b == b'\n' { break; } } None => break } }
            if v.is_empty() { return Ok(0); } v.push(0); copy_out(p, a[0], &v)?; Ok(a[0]) }
        "fgetc" | "getc" | "_fgetc_nolock" => Ok(read_byte(p, a[0]).map(|b| b as u64).unwrap_or(u64::MAX & 0xFFFF_FFFF)),
        "getchar" => { let fl = iob(p)?; Ok(read_byte(p, fl).map(|b| b as u64).unwrap_or(0xFFFF_FFFF)) }
        "ungetc" | "_ungetc_nolock" => {
            if a[0] as u32 == u32::MAX { return Ok(0xFFFF_FFFF); }
            let ch = a[0] as u8;
            let fl = a[1];
            with(p, |s| s.crt.eof.remove(&fl));
            if let Some(buf) = with(p, |s| s.crt.bufs.get(&fl).copied()) {
                let ptr = get64(p, fl)?;
                let cnt = get32(p, fl + 16)? as i32;
                if ptr > buf {
                    let nptr = ptr - 1;
                    copy_out(p, nptr, &[ch])?;
                    put64(p, fl, nptr)?;
                    put32(p, fl + 16, (cnt.max(0) + 1) as u32)?;
                } else {
                    copy_out(p, buf, &[ch])?;
                    put64(p, fl, buf)?;
                    put32(p, fl + 16, (cnt.max(0) + 1).min(4096) as u32)?;
                }
            }
            Ok(ch as u64)
        }
        "feof" => Ok(with(p, |s| s.crt.eof.contains(&a[0])) as u64),
        "ferror" => Ok(with(p, |s| s.crt.errors.contains(&a[0])) as u64),
        "clearerr" => { with(p, |s| { s.crt.eof.remove(&a[0]); s.crt.errors.remove(&a[0]); }); Ok(0) }
        "fseek" | "_fseeki64" | "rewind" | "fsetpos" | "fgetpos" | "ftell" | "_ftelli64" => {
            let invalid = |e| { set_errno(p,e); Ok(u64::MAX) };
            let Some(fd) = fd_of(p,a[0]) else { return invalid(9); };
            let Some(file) = w::file_of(p,w::fd2h(fd)) else { return invalid(9); };
            if matches!(name,"fsetpos"|"fgetpos") && a[1] == 0 { return invalid(22); }
            let buf = with(p,|s|s.crt.bufs.get(&a[0]).copied());
            let unread = if buf.is_some() { (get32(p,a[0]+16)? as i32).max(0) as i64 } else { 0 };
            let current = *file.pos.lock() as i64 - unread;
            if matches!(name,"ftell"|"_ftelli64"|"fgetpos") {
                if current < 0 || (name == "ftell" && current > i32::MAX as i64) { return invalid(22); }
                if name == "fgetpos" { put64(p,a[1],current as u64)?; return Ok(0); }
                return Ok(current as u64);
            }
            let (offset,origin) = match name {
                "rewind" => (0,0),
                "fsetpos" => (get64(p,a[1])? as i64,0),
                "fseek" => (a[1] as i32 as i64,a[2] as u32),
                _ => (a[1] as i64,a[2] as u32),
            };
            let base = match origin {
                0 => 0, 1 => current, 2 => file.node.size() as i64, _ => return invalid(22),
            };
            let Some(pos) = base.checked_add(offset).filter(|v|*v>=0) else { return invalid(22); };
            if let Some(ptr) = buf {
                put64(p,a[0],ptr)?;
                put32(p,a[0]+16,0)?;
            }
            file.seek(pos as usize);
            with(p,|s|s.crt.eof.remove(&a[0]));
            Ok(0)
        }
        "remove" | "_unlink" | "_wremove" | "_wunlink" => { let path = w::win_path(p, &cstr(p, a[0], wide)?); match crate::fs::remove_as(&path, p.uid, p.gid) { Ok(()) => Ok(0), Err(_) => { set_errno(p, 2); Ok(u64::MAX) } } }
        "rename" | "_wrename" => { let (s_, d) = (w::win_path(p, &cstr(p, a[0], wide)?), w::win_path(p, &cstr(p, a[1], wide)?)); match crate::linux::rename(p, &s_, &d, true) { Ok(_) => Ok(0), Err(_) => { set_errno(p, 13); Ok(u64::MAX) } } }
        "_write" => { let b = copy_in(p, a[1], (a[2] as u32 as u64).min(1 << 20))?; Ok(crate::linux::write_fd(p, a[0] as u32 as u64, &b).map(|n| n as u64).unwrap_or(u64::MAX)) }
        "_read" => match crate::linux::read_fd(p, a[0] as u32 as u64, (a[2] as u32 as usize).min(1 << 20)) { Ok(d) => { copy_out(p, a[1], &d)?; Ok(d.len() as u64) } Err(_) => Ok(u64::MAX) },
        "_close" => {
            if w::close_fd(p,a[0] as u32 as u64) { Ok(0) }
            else { set_errno(p,9); Ok(u64::MAX) }
        }
        "_isatty" => Ok(matches!(p.handles.lock().get(a[0] as u32 as u64, 0).map(|h| h.obj), Ok(crate::process::Object::Console)) as u64),
        "_fileno" => Ok(fd_of(p, a[0]).unwrap_or(u64::MAX)),
        "_setmode" => Ok(0x4000), // _O_TEXT
        "_putenv" => {
            let invalid=|| {set_errno(p,22);Ok(u32::MAX as u64)};
            if a[0]==0 {return invalid();}
            let Ok(pair)=cstr_a(p,a[0]) else{return invalid();};
            let Some((key,value))=pair.split_once('=') else{return invalid();};
            if key.is_empty() {return invalid();}
            let remove=value.is_empty();
            if w::set_process_env(p,String::from(key),(!remove).then(||String::from(value))) || remove {
                Ok(0)
            } else {
                set_errno(p,12);
                Ok(u32::MAX as u64)
            }
        }
        "getenv" => { let k = cstr_a(p, a[0])?; let Some(v) = w::getenv(p, &k) else { return Ok(0) };
            if let Some(&at) = with(p, |s| s.crt.env_cache.get(&k).copied()).as_ref() { if cstr_a(p, at).ok().as_deref() == Some(v.as_str()) { return Ok(at); } }
            let at = heap_bytes(p, v.as_bytes())?; with(p, |s| s.crt.env_cache.insert(k, at)); Ok(at) }
        "exit" => exit_with_atexit(p, f, a[0] as u32 as i32 as i64),
        "_exit" | "_Exit" | "quick_exit" => w::exit(p.clone(), a[0] as u32 as i32 as i64),
        "abort" => { let _ = crate::linux::write_fd(p, 2, b"\nThis application has requested the Runtime to terminate it in an unusual way.\n"); w::exit(p.clone(), 3) }
        "_amsg_exit" => w::exit(p.clone(), 255),
        "atexit" | "_onexit" | "_crt_atexit" => { with(p, |s| if s.crt.atexit.len() < 256 { s.crt.atexit.push(a[0]); }); Ok(if name == "_onexit" { a[0] } else { 0 }) }
        "_cexit" | "_c_exit" => { let hs: VecDeque<(u64, [u64; 4])> = with(p, |s| core::mem::take(&mut s.crt.atexit)).into_iter().rev().map(|h| (h, [0; 4])).collect(); w::run(p, f, Cont::new(f, hs, Finish::Value(0))) }
        "_initterm" | "_initterm_e" => { let n = (a[1].saturating_sub(a[0]) / 8).min(4096); let raw = copy_in(p, a[0], n * 8)?;
            let steps: VecDeque<(u64, [u64; 4])> = raw.chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).filter(|&x| x != 0).map(|x| (x, [0; 4])).collect();
            let mut c = Cont::new(f, steps, Finish::Value(0)); c.stop_nonzero = name == "_initterm_e"; w::run(p, f, c) }
        "__getmainargs" | "__wgetmainargs" => { let (av, wav, ev, wev) = mainargs(p)?; let n = with(p, |s| s.argv.len()) as u32;
            put32(p, a[0], n)?; let wd = name.starts_with("__w"); put64(p, a[1], if wd { wav } else { av })?; put64(p, a[2], if wd { wev } else { ev })?; Ok(0) }
        "__p___argc" => { mainargs(p)?; ints(p) }
        "__p___argv" => { mainargs(p)?; Ok(ints(p)? + 8) }
        "__p___wargv" => { mainargs(p)?; Ok(ints(p)? + 16) }
        "_initialize_narrow_environment" | "_initialize_wide_environment" | "_configure_narrow_argv" | "_configure_wide_argv" | "_set_app_type" | "__set_app_type" | "__setusermatherr" | "_set_fmode" | "_set_new_mode" | "_configthreadlocale" | "_seh_filter_exe" | "_set_invalid_parameter_handler" | "__lconv_init" => { if name.starts_with("_configure") { mainargs(p)?; } Ok(0) }
        "_get_initial_narrow_environment" => Ok(mainargs(p)?.2), "_get_initial_wide_environment" => Ok(mainargs(p)?.3),
        "__p__commode" => Ok(ints(p)? + 24), "__p__fmode" => Ok(ints(p)? + 28),
        "_controlfp" | "_controlfp_s" | "__control87_2" => { if name == "_controlfp_s" { put32(p, a[0], 0x9001F)?; return Ok(0); } Ok(0x9001F) }
        "_errno" => errno_ptr(p),
        "signal" => Ok(0),
        "time" | "_time64" => { let t = crate::drivers::rtc::unix_now().unwrap_or(0); put64(p, a[0], t)?; Ok(t) }
        "clock" => Ok(crate::time::uptime_ms() & 0x7FFF_FFFF),
        "srand" => { with(p, |s| s.crt.rand = a[0] as u32 as u64); Ok(0) }
        "rand" => Ok(with(p, |s| { s.crt.rand = (s.crt.rand.wrapping_mul(214013).wrapping_add(2531011)) & 0xFFFF_FFFF; (s.crt.rand >> 16) & 0x7FFF })),
        "setlocale" => { let l = with(p, |s| s.crt.locale); if l != 0 { return Ok(l); } let at = heap_bytes(p, b"C")?; with(p, |s| s.crt.locale = at); Ok(at) }
        "strerror" => heap_bytes(p, strerror_message(a[0] as u32).as_bytes()),
        "_get_osfhandle" => {
            let fd = a[0] as u32 as i32;
            if fd < 0 { set_errno(p, 9); Ok(u64::MAX) } else { Ok(0x100 + fd as u64 * 4) }
        }
        "_beginthreadex" => {
            let stack_sz = a[1];
            let start = a[2];
            let param = a[3];
            let tid_out = arg(p, f, 5)?;
            match w::create_win_thread(p, stack_sz, start, param, tid_out, 0)? {
                Ok(h) => Ok(h),
                Err(_) => { set_errno(p, 12); Ok(0) }
            }
        }
        "_endthreadex" => {
            crate::sched::exit_current((a[0] & 0xffff_ffff) as i64);
        }
        "wcsstr" => {
            let hay = read_units(p, a[0], true, 1 << 16)?;
            let ndl = read_units(p, a[1], true, 1 << 16)?;
            if ndl.is_empty() { return Ok(a[0]); }
            if ndl.len() > hay.len() { return Ok(0); }
            for i in 0..=hay.len() - ndl.len() {
                if hay[i..i + ndl.len()] == ndl[..] {
                    return Ok(a[0] + (i as u64) * 2);
                }
            }
            Ok(0)
        }
        "_wcsdup" => {
            let units = read_units(p, a[0], true, 1 << 16)?;
            let mut raw = Vec::with_capacity((units.len() + 1) * 2);
            for u in units { raw.extend_from_slice(&u.to_le_bytes()); }
            raw.extend_from_slice(&[0, 0]);
            let dst = heap_alloc(p, raw.len() as u64, false)?;
            if dst != 0 { copy_out(p, dst, &raw)?; }
            Ok(dst)
        }
        "__dllonexit" | "_register_onexit_function" => {
            // The DLL owns its begin/end pointers and drains this array at detach.
            // Process atexit must never call into an already unmapped module.
            let table = name == "_register_onexit_function";
            let failure = if table { u64::MAX } else { 0 };
            let (cb,first,last) = if table { (a[1],a[0],a[0].saturating_add(8)) }
                else { (a[0],a[1],a[2]) };
            if cb == 0 || first == 0 || last == 0 { return Ok(failure); }
            let start = get64(p,first)?;
            let end = get64(p,last)?;
            let Some(len) = end.checked_sub(start) else { return Ok(failure) };
            if len % 8 != 0 || len >= 32768 || (start == 0 && len != 0) { return Ok(failure); }
            if start != 0 && !with(p, |s| s.heap_live.get(&start).is_some_and(|&n| n >= len)) { return Ok(failure); }
            let base = w::heap_realloc(p,start,len+8,false)?;
            if base == 0 { return Ok(failure); }
            put64(p,base+len,cb)?;
            put64(p,first,base)?;
            put64(p,last,base+len+8)?;
            if table { put64(p,first+16,base+len+8)?; }
            Ok(if table { 0 } else { cb })
        }
        "_initialize_onexit_table" => {
            if a[0] == 0 { return Ok(u64::MAX); }
            copy_out(p,a[0],&[0;24])?;
            Ok(0)
        }
        "_execute_onexit_table" => {
            let start = get64(p,a[0])?;
            let end = get64(p,a[0]+8)?;
            let Some(len) = end.checked_sub(start) else { return Ok(u64::MAX) };
            if len%8 != 0 || len > 32768 || (start != 0 && !with(p,|s|s.heap_live.get(&start).is_some_and(|&n|n>=len))) {
                return Ok(u64::MAX);
            }
            let mut steps = VecDeque::new();
            for i in (0..len/8).rev() {
                let cb = get64(p,start+i*8)?;
                if cb != 0 { steps.push_back((cb,[0;4])); }
            }
            copy_out(p,a[0],&[0;24])?;
            if start != 0 { heap_free(p,start); }
            w::run(p,f,Cont::new(f,steps,Finish::Value(0)))
        }
        "_get_wide_winmain_command_line" => Ok(with(p, |s| s.cmd_w)),
        "_get_narrow_winmain_command_line" => Ok(with(p, |s| s.cmd_a)),
        "_callnewh" => Ok(0),
        "__C_specific_handler" => w::c_specific_handler(p,f,a),
        "__std_exception_copy" => {
            if a[0] == a[1] { return Ok(0); }
            let mut data = copy_in(p, a[0], 16)?;
            let message = u64::from_le_bytes(data[..8].try_into().unwrap());
            let owned = message != 0 && data[8] != 0;
            let ptr = if owned {
                let bytes = cstr_bytes(p, message, win_fmt::MAX_STR)?;
                if bytes.len() == win_fmt::MAX_STR { return Err(crate::syscall::EINVAL); }
                heap_bytes(p, &bytes)?
            } else { message };
            data[..8].copy_from_slice(&ptr.to_le_bytes());
            data[8] = (owned && ptr != 0) as u8;
            if let Err(e) = copy_out(p, a[1], &data) {
                if owned && ptr != 0 { heap_free(p, ptr); }
                return Err(e);
            }
            Ok(0)
        }
        "__std_exception_destroy" => {
            let data = copy_in(p, a[0], 16)?;
            let ptr = u64::from_le_bytes(data[..8].try_into().unwrap());
            copy_out(p, a[0], &[0;16])?;
            if data[8] != 0 && ptr != 0 { heap_free(p, ptr); }
            Ok(0)
        }
        "__current_exception" | "__current_exception_context" => {
            let tid = crate::sched::current_tid();
            let mut slots = with(p, |s| s.crt.exception_slots.get(&tid).copied().unwrap_or(0));
            if slots == 0 {
                slots = heap_alloc(p, 16, true)?;
                if slots == 0 { return Ok(0); }
                with(p, |s| s.crt.exception_slots.insert(tid, slots));
            }
            Ok(slots + if name == "__current_exception" { 0 } else { 8 })
        }
        "_CxxThrowException" | "_purecall" | "terminate" => w::exit(p.clone(), 3),
        "?terminate@@YAXXZ" | "?_Xlength_error@std@@YAXPEBD@Z" => w::exit(p.clone(), 3),
        "??1type_info@@UEAA@XZ" => Ok(0),
        // .NET 8.0.5 CRT imports
        "_invalid_parameter_noinfo" | "_invalid_parameter_noinfo_noreturn" => w::exit(p.clone(), 3),
        "_lock" => lock_crt(p,a[0],true),
        "_unlock" => {
            let tid=crate::sched::current_tid();
            if with(p,|s|s.crt.locks.release_numbered(a[0] as i32,tid)) {Ok(0)}
            else {Err(crate::syscall::EINVAL)}
        }
        "_lock_file" => lock_crt(p,a[0],false),
        "_unlock_file" => unlock_file(p, a[0]),
        "_lock_locales" => lock_locales(p),
        "_unlock_locales" => unlock_locales(p),
        "localeconv" => Ok(with(p, |s| s.crt_data + 0x900)),
        "_wcserror_s" => {
            if a[0] == 0 || a[1] == 0 {
                set_errno(p, 22);
                return Ok(22);
            }
            match w::put_str(p, a[0], a[1], strerror_message(a[2] as u32), true)? {
                Ok(_) => Ok(0),
                Err(_) => {
                    copy_out(p, a[0], &[0, 0])?;
                    set_errno(p, 34);
                    Ok(34)
                }
            }
        }
        "_itow_s" | "_ltow_s" => {
            let radix = a[3] as u32;
            if a[1] == 0 || a[2] == 0 { set_errno(p,22); return Ok(22); }
            if !(2..=36).contains(&radix) {
                copy_out(p,a[1],&[0,0])?;
                set_errno(p,22); return Ok(22);
            }
            let signed = a[0] as i32;
            let mut value = if radix == 10 { signed.unsigned_abs() } else { signed as u32 };
            let mut digits = [0u8;68];
            let mut pos = digits.len()-2;
            loop {
                pos -= 2;
                digits[pos] = b"0123456789abcdefghijklmnopqrstuvwxyz"[(value % radix) as usize];
                value /= radix;
                if value == 0 { break; }
            }
            if radix == 10 && signed < 0 { pos -= 2; digits[pos] = b'-'; }
            if (digits.len()-pos) as u64 / 2 > a[2] {
                copy_out(p,a[1],&[0,0])?;
                set_errno(p,34); return Ok(34);
            }
            copy_out(p,a[1],&digits[pos..])?;
            Ok(0)
        }
        "__strncnt" => Ok(cstr_bytes(p, a[0], a[1].min(1 << 24) as usize)?.len() as u64),
        "strcspn" => {
            let s = cstr_bytes(p, a[0], 1 << 20)?;
            let rej = cstr_bytes(p, a[1], 1 << 16)?;
            Ok(s.iter().position(|b| rej.contains(b)).unwrap_or(s.len()) as u64)
        }
        "_dup" => {
            let result = w::duplicate_fd(p,a[0] as u32 as u64);
            match result {
                Ok(fd) => Ok(fd),
                Err(err) => {
                    set_errno(p,if err == crate::syscall::EMFILE { 24 } else { 9 });
                    Ok(u64::MAX)
                }
            }
        }
        "_get_stream_buffer_pointers" => {
            let fl = a[0];
            if fl == 0 { return Ok(22); }
            if a[1] != 0 { put64(p, a[1], fl + 8)?; }
            if a[2] != 0 { put64(p, a[2], fl)?; }
            if a[3] != 0 { put64(p, a[3], fl + 16)?; }
            Ok(0)
        }
        "bsearch" => {
            let [key, base, count, width] = a;
            if count == 0 { return Ok(0); }
            let callback = arg(p, f, 4)?;
            if key == 0 || base == 0 || width == 0 || callback == 0 ||
                !count.checked_mul(width).is_some_and(|len| crate::mm::is_user_range(base, len)) {
                set_errno(p, 22);
                return Ok(0);
            }
            Search { key, base, width, callback, lo: 0, hi: count }.compare(p, f, f.rsp)
        }
        "qsort" => {
            let [base, count, width, callback] = a;
            if count == 0 { return Ok(0); }
            if base == 0 || width == 0 || callback == 0 ||
                !count.checked_mul(width).is_some_and(|len| crate::mm::is_user_range(base, len)) {
                set_errno(p, 22);
                return Ok(0);
            }
            if count == 1 { return Ok(0); }
            let gap = count / 2;
            Sort { base, count, width, callback, gap, index: gap, cursor: gap }.compare(p, f, f.rsp)
        }
        name if unsupported_export(name) => Err(i64::MIN),
        _ => Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports
fn cstr_a(p: &Process, ptr: u64) -> Result<String, i64> { w::cstr_a(p, ptr) }
