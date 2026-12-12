// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! HKOS Windows personality (M1 apps track): runs x86-64 PE32+ console and GUI programs natively, without Wine.
//! The PE is parsed by pure/pe.rs, mapped with per-section W^X protections and relocated; every import
//! is bound to an HKOS thunk (`mov eax, 0x5700_0000|slot; mov r10, rcx; syscall; ret`) so a Win32 call
//! enters here with the Windows x64 arguments (rcx->r10, rdx, r8, r9, then the stack above the 32-byte
//! shadow space). APIs live in three groups: kernel32 (this file), user32/gdi32 (win_user.rs, windows on the
//! HKOS desktop) and the msvcrt/ucrt C runtime subset (win_crt.rs). Calls back into the program (window
//! procedures, _initterm, atexit) rewrite the trap frame to call the target with a return address on the
//! callback-return stub, keeping a continuation stack; nothing runs the program's code in kernel mode.
//! An import outside the implemented set stops the program with HKOS_WIN_UNIMPLEMENTED naming dll!function;
//! GetProcAddress returns NULL for those so programs can fall back. Not provided yet: threads, full TEB/PEB,
//! SEH unwinding, DLLs shipped with programs, COM, and memory DCs/bitmaps.
use crate::process::{self, Object, Process, RIGHT_READ, RIGHT_WRITE};
use crate::mm::vmm::{self, AddressSpace, PROT_R, PROT_W, PROT_X};
use crate::sched;
use crate::syscall::{copy_in, copy_out};
use crate::arch::idt::TrapFrame;
use alloc::{collections::{BTreeMap, VecDeque}, format, string::String, sync::Arc, vec, vec::Vec};
use hkos_kernel::pe::{self, Symbol};

const ENOEXEC: i64 = -8; const ENOMEM: i64 = -12;
pub const THUNK_MAGIC: u64 = 0x5700_0000;
const EXIT_SLOT: u64 = 0xFFFF; const CALLBACK_SLOT: u64 = 0xFFFE;
/// Spare thunk slots for GetProcAddress results.
const DYN_SLOTS: usize = 512;
const MAX_NEST: usize = 64;
pub(crate) const INVALID_HANDLE: u64 = u64::MAX;
// Win32 error codes
pub(crate) const ERROR_FILE_NOT_FOUND: u32 = 2; pub(crate) const ERROR_PATH_NOT_FOUND: u32 = 3; pub(crate) const ERROR_ACCESS_DENIED: u32 = 5;
pub(crate) const ERROR_INVALID_HANDLE: u32 = 6; pub(crate) const ERROR_NOT_ENOUGH_MEMORY: u32 = 8; pub(crate) const ERROR_NO_MORE_FILES: u32 = 18;
pub(crate) const ERROR_FILE_EXISTS: u32 = 80; pub(crate) const ERROR_INVALID_PARAMETER: u32 = 87; pub(crate) const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
pub(crate) const ERROR_MOD_NOT_FOUND: u32 = 126; pub(crate) const ERROR_PROC_NOT_FOUND: u32 = 127; pub(crate) const ERROR_ALREADY_EXISTS: u32 = 183;
pub(crate) const ERROR_ENVVAR_NOT_FOUND: u32 = 203; pub(crate) const ERROR_DIR_NOT_EMPTY: u32 = 145;

/// Program state finished after a sequence of callbacks into the program.
pub(crate) enum Finish { Last, Value(u64), Create(u64), Destroy(Vec<u64>), Exit(i64), Attach(u64) }
pub(crate) struct Cont { pub ret_rsp: u64, pub steps: VecDeque<(u64, [u64; 4])>, pub finish: Finish, pub last: u64, pub stop_nonzero: bool }
impl Cont { pub fn new(f: &TrapFrame, steps: VecDeque<(u64, [u64; 4])>, finish: Finish) -> Self { Cont { ret_rsp: f.rsp, steps, finish, last: 0, stop_nonzero: false } } }

struct Library { entry: u64, base: u64, size: u64, path: String, exports: BTreeMap<String,u64>, ordinals: BTreeMap<u16,u64> }
enum WaitObject { Thread { tid: u64, code: Option<u32> }, Event { manual: bool, signaled: bool }, Semaphore { count: u32, max: u32 }, Mutex { owner: Option<u64>, depth: u32, abandoned: bool } }

pub struct State {
    libraries: Vec<Library>,
    loader_busy: bool,
    critical_sections: BTreeMap<u64, (u64, u32)>,
    cv_waiters: BTreeMap<(u64, u64), bool>,
    srw: BTreeMap<u64, (Option<u64>, BTreeMap<u64, u32>)>,
    events: BTreeMap<u64, Arc<crate::sync::SpinLock<WaitObject>>>, next_event: u64,
    std_handles: [u64; 3], startup_handles: [u64; 3], worker_threads: BTreeMap<u64, Arc<crate::sync::SpinLock<WaitObject>>>, thread_creations: usize, pending_threads: usize,
    pub image_base: u64, image_size: u64, pub imports: Vec<(String, String)>, teb: u64,
    cmd_a: u64, cmd_w: u64, heap_next: u64, heap_end: u64,
    pub(crate) heap_live: BTreeMap<u64, u64>, heap_free: Vec<(u64, u64)>, virt: BTreeMap<u64, u64>, pub(crate) cwd: String,
    tbase: u64, cap: usize, conts: BTreeMap<u64, Vec<Cont>>,
    pub(crate) argv: Vec<String>, pub(crate) env: Vec<(String, String)>, module_path: String,
    tls: Vec<Option<BTreeMap<u64, u64>>>, fls: Vec<Option<BTreeMap<u64, u64>>>, finds: BTreeMap<u64, (Vec<(String, bool, usize)>, usize)>, next_find: u64,
    pub(crate) gui: hkos_kernel::win32_gui::Session, pub(crate) crt: crate::win_crt::Crt, pub gui_app: bool,
    unhandled_filter: u64, env_blocks: Vec<u64>,
    /// SetWindowLongPtr extra slots (hwnd, index) for indexes HKOS does not keep in the window record.
    pub(crate) wlong: BTreeMap<(u64, i64), u64>,
}

fn sym_name(s: &Symbol) -> String { match s { Symbol::Name(n) => n.clone(), Symbol::Ordinal(o) => format!("#{}", o) } }
fn prot_of(flags: u32) -> u8 { (if flags & pe::SCN_READ != 0 { PROT_R } else { 0 }) | (if flags & pe::SCN_WRITE != 0 { PROT_W } else { 0 }) | (if flags & pe::SCN_EXEC != 0 { PROT_X | PROT_R } else { 0 }) }

pub fn is_pe(image: &[u8]) -> bool { image.len() > 0x40 && &image[..2] == b"MZ" }

pub fn spawn(path: &str, image: &[u8], args: &[u8], ppid: sched::Pid) -> Result<sched::Pid, i64> {
    if pe::directory(image,14).is_some_and(|(r,n)| r!=0 || n!=0) { crate::kprintln!("HKOS_WIN_CLR_REQUIRED path={}",path); return Err(ENOEXEC); }
    // Do not silently execute images requiring loader features not yet implemented.
    if [9, 13].iter().any(|&i| pe::directory(image, i).is_some_and(|(r,n)| r != 0 || n != 0)) {
        crate::kprintln!("HKOS_WIN_TLS_OR_DELAY_IMPORT_REQUIRED path={}", path);
        return Err(ENOEXEC);
    }
    let img = match pe::parse(image) { Ok(i) => i, Err(e) => { crate::kprintln!("HKOS_WIN_EXEC_REFUSED path={} {:?}", path, e); return Err(ENOEXEC); } };
    let mut space = AddressSpace::new().ok_or(ENOMEM)?;
    match build(&mut space, path, image, &img, args) {
        Ok((mut frame, st)) => {
            let name = path.rsplit('/').next().unwrap_or(path);
            let p = process::register(ppid, name, space, process::default_handles());
            let n = st.imports.len(); let teb = st.teb;
            p.set_windows_personality(st);
            // Resolve external imports before any application thread can execute.
            if let Err(e) = bind_startup_libraries(&p, path, &img) {
                crate::kprintln!("HKOS_WIN_DEPENDENCY_REFUSED path={} errno={}", path, e);
                process::discard_unstarted(&p); return Err(e);
            }
            if let Err(e) = prepare_startup_attach(&p, &mut frame) {
                process::discard_unstarted(&p); return Err(e);
            }
            crate::audit::log(&format!("exec windows pid={} parent={} path={}", p.pid, ppid, path));
            crate::kprintln!("HKOS_WIN_EXEC pid={} path={} base={:#x} imports={} subsystem={}", p.pid, path, img.image_base, n, if img.subsystem == pe::SUBSYSTEM_GUI { "gui" } else { "console" });
            if let Err(e) = process::add_windows_thread(&p, frame, teb) { process::discard_unstarted(&p); return Err(e); }
            Ok(p.pid)
        }
        Err(e) => { space.destroy(); crate::kprintln!("HKOS_WIN_EXEC_REFUSED path={} errno={}", path, e); Err(e) }
    }
}

fn thunk(id: u32) -> [u8; 16] { let mut t = [0xCCu8; 16]; t[0] = 0xB8; t[1..5].copy_from_slice(&id.to_le_bytes()); t[5..8].copy_from_slice(&[0x49, 0x89, 0xCA]); t[8..10].copy_from_slice(&[0x0F, 0x05]); t[10] = 0xC3; t }
/// `mov rcx, rax; mov eax, id; mov r10, rcx; syscall` - hands the callee's rax to the kernel.
fn result_stub(id: u32) -> [u8; 16] { let mut t = [0xCCu8; 16]; t[0..3].copy_from_slice(&[0x48, 0x89, 0xC1]); t[3] = 0xB8; t[4..8].copy_from_slice(&id.to_le_bytes()); t[8..11].copy_from_slice(&[0x49, 0x89, 0xCA]); t[11..13].copy_from_slice(&[0x0F, 0x05]); t }

fn build(space: &mut AddressSpace, path: &str, image: &[u8], img: &pe::Image, args: &[u8]) -> Result<(TrapFrame, State), i64> {
    let size = hkos_kernel::linux_abi::align_up(img.size_of_image as u64);
    // Preferred base when it is a free user address, otherwise anywhere (needs relocations).
    let base = if crate::mm::is_user_range(img.image_base, size) && img.image_base + size < vmm::MMAP_BASE { img.image_base }
        else if !img.relocs.is_empty() { space.find_free(size).ok_or(ENOMEM)? } else { return Err(ENOEXEC) };
    let mut mem = pe::layout(image, img);
    pe::relocate(&mut mem, img, base);
    // Thunk page(s): one 16-byte stub per import, spare stubs for GetProcAddress, then the exit and callback-return stubs.
    let n = img.imports.len(); let cap = n + DYN_SLOTS;
    if cap >= CALLBACK_SLOT as usize { return Err(ENOEXEC); }
    let tsize = hkos_kernel::linux_abi::align_up(((cap + 2) * 16) as u64);
    let tbase = space.find_free(tsize).ok_or(ENOMEM)?;
    let mut thunks = vec![0xCCu8; tsize as usize];
    for i in 0..cap { thunks[i * 16..i * 16 + 16].copy_from_slice(&thunk((THUNK_MAGIC as u32) | i as u32)); }
    let mut imports = Vec::new();
    for (i, im) in img.imports.iter().enumerate() {
        mem[im.iat_rva as usize..im.iat_rva as usize + 8].copy_from_slice(&(tbase + i as u64 * 16).to_le_bytes());
        imports.push((im.dll.clone(), sym_name(&im.symbol)));
    }
    thunks[cap * 16..cap * 16 + 16].copy_from_slice(&result_stub((THUNK_MAGIC | EXIT_SLOT) as u32));
    thunks[(cap + 1) * 16..(cap + 2) * 16].copy_from_slice(&result_stub((THUNK_MAGIC | CALLBACK_SLOT) as u32));
    // Headers read-only, each section with its own protection; writable+executable sections are refused (W^X).
    let hdr = hkos_kernel::linux_abi::align_up(img.size_of_headers as u64);
    space.add_vma(base, hdr, PROT_R)?; space.map_with_data(base, hdr, &mem[..hdr as usize], PROT_R).map_err(|_| ENOMEM)?;
    for s in &img.sections {
        let prot = prot_of(s.flags); if prot & PROT_W != 0 && prot & PROT_X != 0 { return Err(ENOEXEC); }
        let len = hkos_kernel::linux_abi::align_up(s.vsize.max(s.raw_size) as u64); if len == 0 { continue; }
        let end = (s.rva as u64 + len).min(mem.len() as u64);
        space.add_vma(base + s.rva as u64, len, prot.max(PROT_R))?;
        space.map_with_data(base + s.rva as u64, len, &mem[s.rva as usize..end as usize], prot.max(PROT_R)).map_err(|_| ENOMEM)?;
    }
    space.add_vma(tbase, tsize, PROT_R | PROT_X)?; space.map_with_data(tbase, tsize, &thunks, PROT_R | PROT_X).map_err(|_| ENOMEM)?;
    // Command line (ANSI and UTF-16) in its own page.
    let module_path = to_win(path);
    let mut argv: Vec<String> = vec![module_path.clone()]; argv.extend(hkos_kernel::linux_abi::split_args(args));
    let av: Vec<&str> = argv.iter().map(|s| s.as_str()).collect();
    let cl = pe::command_line(&av);
    let mut blk = cl.as_bytes().to_vec(); blk.push(0); while blk.len() % 2 != 0 { blk.push(0); }
    let cmd_w_off = blk.len(); for u in cl.encode_utf16() { blk.extend_from_slice(&u.to_le_bytes()); } blk.extend_from_slice(&[0, 0]);
    let clen = hkos_kernel::linux_abi::align_up(blk.len() as u64);
    let cbase = space.find_free(clen).ok_or(ENOMEM)?; space.add_vma(cbase, clen, PROT_R)?; space.map_with_data(cbase, clen, &blk, PROT_R).map_err(|_| ENOMEM)?;
    // Stack: the entry point sees a call frame (return address to the exit stub, 32-byte shadow space).
    let r = crate::random::u64();
    let ssize = img.stack_reserve.clamp(256 << 10, 64 << 20) & !0xfff;
    let top = vmm::USER_STACK_TOP - (r & 0x3FFF) * crate::mm::PAGE;
    space.add_vma(top - ssize, ssize, PROT_R | PROT_W)?;
    let rsp = top - 0x48;
    if !space.copy_out(rsp, &(tbase + cap as u64 * 16).to_le_bytes()) { return Err(ENOMEM); }
    // Initial x64 NT_TIB and a minimal PEB: self, stack bounds, client IDs (filled before
    // publication), PEB pointer and image base. Remaining Windows process structures are absent.
    let teb = space.find_free(8192).ok_or(ENOMEM)?;
    space.add_vma(teb, 8192, PROT_R | PROT_W)?;
    let peb = teb + 4096;
    let mut tib = [0u8; 0x68];
    tib[0..8].copy_from_slice(&u64::MAX.to_le_bytes());
    tib[8..16].copy_from_slice(&top.to_le_bytes());
    tib[16..24].copy_from_slice(&(top - ssize).to_le_bytes());
    tib[0x30..0x38].copy_from_slice(&teb.to_le_bytes());
    tib[0x60..0x68].copy_from_slice(&peb.to_le_bytes());
    if !space.copy_out(teb, &tib) || !space.copy_out(peb + 0x10, &base.to_le_bytes()) { return Err(ENOMEM); }
    // GUI programs get WinMain-style registers too (hInstance in rcx); console entry points ignore them.
    let mut f = sched::user_frame(base + img.entry_rva as u64, rsp, 0, 0); f.rcx = base;
    // Relative paths start in the user's folder (HKOS's native shell has no per-process current directory).
    let cwd = String::from(if crate::fs::lookup("/home/user").is_ok() { "/home/user" } else { "/" });
    let env = vec![("PATH".into(), "C:\\bin;C:\\usr\\bin".into()), ("USERPROFILE".into(), "C:\\home\\user".into()), ("HOMEDRIVE".into(), "C:".into()), ("HOMEPATH".into(), "\\home\\user".into()),
        ("TEMP".into(), "C:\\tmp".into()), ("TMP".into(), "C:\\tmp".into()), ("COMPUTERNAME".into(), "HKOS".into()), ("USERNAME".into(), "user".into()), ("OS".into(), "Windows_NT".into()),
        ("HKOS".into(), "1".into()), ("NUMBER_OF_PROCESSORS".into(), format!("{}", (crate::arch::percpu::ONLINE.load(core::sync::atomic::Ordering::Relaxed) as usize).max(1)))];
    Ok((f, State { libraries: Vec::new(), loader_busy: false, critical_sections: BTreeMap::new(), srw: BTreeMap::new(), cv_waiters: BTreeMap::new(), events: BTreeMap::new(), next_event: 0x10000000, worker_threads: BTreeMap::new(), thread_creations: 0, pending_threads: 0, std_handles: [fd2h(0), fd2h(1), fd2h(2)], startup_handles: [fd2h(0), fd2h(1), fd2h(2)], image_base: base, image_size: size, imports, teb, cmd_a: cbase, cmd_w: cbase + cmd_w_off as u64, heap_next: 0, heap_end: 0,
        heap_live: BTreeMap::new(), heap_free: Vec::new(), virt: BTreeMap::new(), cwd, tbase, cap, conts: BTreeMap::new(), argv, env, module_path,
        tls: Vec::new(), fls: Vec::new(), finds: BTreeMap::new(), next_find: 0x7000, gui: hkos_kernel::win32_gui::Session::new(), crt: Default::default(),
        gui_app: img.subsystem == pe::SUBSYSTEM_GUI, unhandled_filter: 0, env_blocks: Vec::new(), wlong: BTreeMap::new() }))
}

/// Release compatibility TLS values when a kernel thread terminates.
pub(crate) fn thread_cleanup(p: &Process, tid: u64, code: i64) {
    if let Some(s) = p.windows.lock().as_mut() {
        s.conts.remove(&tid);
        s.cv_waiters.retain(|&(_, t), _| t != tid);
        s.critical_sections.retain(|_, (owner, _)| *owner != tid);
        s.srw.retain(|_, (writer, readers)| { if *writer == Some(tid) { *writer = None; } readers.remove(&tid); writer.is_some() || !readers.is_empty() });
        if let Some(object) = s.worker_threads.remove(&tid) { if let WaitObject::Thread { code: status, .. } = &mut *object.lock() { *status = Some(code as u32); } }
        for object in s.events.values() {
            if let WaitObject::Mutex { owner, depth, abandoned } = &mut *object.lock() {
                if *owner == Some(tid) { *owner = None; *depth = 0; *abandoned = true; }
            }
        }
        for values in s.tls.iter_mut().flatten() { values.remove(&tid); }
        for values in s.fls.iter_mut().flatten() { values.remove(&tid); }
    }
}
pub(crate) fn with<R>(p: &Process, f: impl FnOnce(&mut State) -> R) -> R { f(p.windows.lock().as_mut().expect("windows state")) }
pub(crate) fn fail(_p: &Process, err: u32, ret: u64) -> Result<u64, i64> { sched::set_win_last_error(err); Ok(ret) }
pub(crate) fn ok_clear(_p: &Process, ret: u64) -> Result<u64, i64> { sched::set_win_last_error(0); Ok(ret) }
pub(crate) fn h2fd(h: u64) -> Option<u64> { if h == 0 || h % 4 != 0 || h > 4 * 4096 { None } else { Some(h / 4 - 1) } }
pub(crate) fn fd2h(fd: u64) -> u64 { (fd + 1) * 4 }
pub(crate) fn put32(p: &Process, ptr: u64, v: u32) -> Result<(), i64> { if ptr != 0 { copy_out(p, ptr, &v.to_le_bytes())?; } Ok(()) }
pub(crate) fn put64(p: &Process, ptr: u64, v: u64) -> Result<(), i64> { if ptr != 0 { copy_out(p, ptr, &v.to_le_bytes())?; } Ok(()) }
pub(crate) fn get64(p: &Process, ptr: u64) -> Result<u64, i64> { Ok(u64::from_le_bytes(copy_in(p, ptr, 8)?[..8].try_into().unwrap())) }
pub(crate) fn get32(p: &Process, ptr: u64) -> Result<u32, i64> { Ok(u32::from_le_bytes(copy_in(p, ptr, 4)?[..4].try_into().unwrap())) }
/// NUL-terminated string from program memory, read page-chunk-wise; `wide` reads UTF-16 units. Bounded by `max` units.
pub(crate) fn read_units(p: &Process, ptr: u64, wide: bool, max: usize) -> Result<Vec<u16>, i64> {
    if ptr == 0 { return Err(-14); }
    let unit = if wide { 2 } else { 1 }; let mut out = Vec::new(); let mut a = ptr;
    while out.len() < max {
        let n = ((crate::mm::PAGE - (a % crate::mm::PAGE)) as usize).min(256).max(unit) / unit * unit;
        let b = copy_in(p, a, n as u64)?;
        for c in b.chunks_exact(unit) { let v = if wide { u16::from_le_bytes([c[0], c[1]]) } else { c[0] as u16 }; if v == 0 || out.len() >= max { return Ok(out); } out.push(v); }
        a += n as u64;
    }
    Ok(out)
}
pub(crate) fn cstr_bytes(p: &Process, ptr: u64, max: usize) -> Result<Vec<u8>, i64> { Ok(read_units(p, ptr, false, max)?.into_iter().map(|u| u as u8).collect()) }
pub(crate) fn cstr_a(p: &Process, ptr: u64) -> Result<String, i64> { Ok(String::from_utf8_lossy(&cstr_bytes(p, ptr, 32768)?).into()) }
pub(crate) fn cstr_w(p: &Process, ptr: u64) -> Result<String, i64> { Ok(String::from_utf16_lossy(&read_units(p, ptr, true, 32768)?)) }
pub(crate) fn cstr(p: &Process, ptr: u64, wide: bool) -> Result<String, i64> { if wide { cstr_w(p, ptr) } else { cstr_a(p, ptr) } }
/// Writes `s` NUL-terminated into a caller buffer of `cap` units (A: UTF-8 bytes, W: UTF-16). Returns units written
/// without the NUL, or Err(needed units incl. NUL) when it does not fit.
pub(crate) fn put_str(p: &Process, ptr: u64, cap: u64, s: &str, wide: bool) -> Result<Result<u64, u64>, i64> {
    if wide { let u: Vec<u16> = s.encode_utf16().collect(); if (u.len() as u64) >= cap { return Ok(Err(u.len() as u64 + 1)); }
        let mut b: Vec<u8> = u.iter().flat_map(|x| x.to_le_bytes()).collect(); b.extend_from_slice(&[0, 0]); copy_out(p, ptr, &b)?; Ok(Ok(u.len() as u64)) }
    else { let b = s.as_bytes(); if (b.len() as u64) >= cap { return Ok(Err(b.len() as u64 + 1)); } let mut v = b.to_vec(); v.push(0); copy_out(p, ptr, &v)?; Ok(Ok(b.len() as u64)) }
}
/// Argument `i` (0-based) of the current Win32 call: rcx/rdx/r8/r9, then the caller's stack above the shadow space.
pub(crate) fn arg(p: &Process, f: &TrapFrame, i: u64) -> Result<u64, i64> {
    match i { 0 => Ok(f.r10), 1 => Ok(f.rdx), 2 => Ok(f.r8), 3 => Ok(f.r9), _ => get64(p, f.rsp + 0x28 + (i - 4) * 8) }
}

/// Windows path -> HKOS path: C:\ is the HKOS root (drive letters), / and \ both separate, relative = current directory.
pub(crate) fn win_path(p: &Process, w: &str) -> String {
    let s = w.replace('\\', "/");
    let s = if s.len() >= 2 && s.as_bytes()[0].is_ascii_alphabetic() && s.as_bytes()[1] == b':' { if s.as_bytes()[0].eq_ignore_ascii_case(&b'c') { String::from(&s[2..]) } else { format!("/drives/{}{}", &s[..1].to_ascii_uppercase(), &s[2..]) } } else { s };
    let s = if s.is_empty() { String::from("/") } else { s };
    let full = if s.starts_with('/') { s } else { let c = with(p, |st| st.cwd.clone()); if c == "/" { format!("/{}", s) } else { format!("{}/{}", c, s) } };
    normalize(&full)
}
fn normalize(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for c in path.split('/') { match c { "" | "." => {}, ".." => { parts.pop(); } x => parts.push(x) } }
    let mut s = String::new(); for x in parts { s.push('/'); s.push_str(x); } if s.is_empty() { s.push('/'); } s
}
pub(crate) fn to_win(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("/drives/") {
        let b = rest.as_bytes();
        if b.first().is_some_and(|c| c.is_ascii_alphabetic()) && (b.len() == 1 || b[1] == b'/') {
            return format!("{}:\\{}", (b[0] as char).to_ascii_uppercase(), rest[1..].trim_start_matches('/').replace('/', "\\"));
        }
    }
    format!("C:{}", if path == "/" { String::from("\\") } else { path.replace('/', "\\") }) }

pub(crate) fn open_path(p: &Process, path: &str, write: bool, disposition: u64) -> Result<Result<u64, u32>, i64> {
    let exists = crate::fs::lookup(path).is_ok();
    let mut fl = if write { crate::fs::O_WRITE } else { 0 };
    match disposition {
        1 => { if exists { return Ok(Err(ERROR_FILE_EXISTS)); } fl |= crate::fs::O_CREATE | crate::fs::O_WRITE | crate::fs::O_EXCL; } // CREATE_NEW
        2 => fl |= crate::fs::O_CREATE | crate::fs::O_TRUNC | crate::fs::O_WRITE, // CREATE_ALWAYS
        3 => { if !exists { return Ok(Err(ERROR_FILE_NOT_FOUND)); } } // OPEN_EXISTING
        4 => fl |= crate::fs::O_CREATE | crate::fs::O_WRITE, // OPEN_ALWAYS
        5 => { if !exists { return Ok(Err(ERROR_FILE_NOT_FOUND)); } fl |= crate::fs::O_TRUNC | crate::fs::O_WRITE; } // TRUNCATE_EXISTING
        _ => return Ok(Err(ERROR_INVALID_PARAMETER)),
    }
    if exists && crate::fs::lookup(path).is_ok_and(|n| n.is_dir()) { return Ok(Err(ERROR_ACCESS_DENIED)); }
    let f = match crate::fs::open_as(path, fl, p.uid, p.gid) { Ok(f) => f, Err(crate::fs::FsError::NotFound) => return Ok(Err(ERROR_PATH_NOT_FOUND)), Err(crate::fs::FsError::Exists) => return Ok(Err(ERROR_FILE_EXISTS)), Err(_) => return Ok(Err(ERROR_ACCESS_DENIED)) };
    let rights = RIGHT_READ | if f.writable { RIGHT_WRITE } else { 0 } | process::RIGHT_DUP;
    Ok(Ok(p.handles.lock().insert(process::Handle { obj: Object::File(f), rights })?))
}
fn create_file(p: &Process, name: String, access: u64, disposition: u64) -> Result<u64, i64> {
    if name.is_empty() { return fail(p, ERROR_PATH_NOT_FOUND, INVALID_HANDLE); }
    let path = win_path(p, &name);
    let write = access & 0x4000_0000 != 0 || access & 0x1000_0000 != 0 || access & 0x2 != 0; // GENERIC_WRITE / GENERIC_ALL / FILE_WRITE_DATA
    let existed = crate::fs::lookup(&path).is_ok();
    match open_path(p, &path, write, disposition)? {
        Ok(fd) => { sched::set_win_last_error(if existed && (disposition == 2 || disposition == 4) { ERROR_ALREADY_EXISTS } else { 0 }); Ok(fd2h(fd)) }
        Err(e) => fail(p, e, INVALID_HANDLE),
    }
}
pub(crate) fn file_of(p: &Process, h: u64) -> Option<Arc<crate::fs::OpenFile>> {
    let fd = h2fd(h)?; match p.handles.lock().get(fd, 0) { Ok(process::Handle { obj: Object::File(f), .. }) => Some(f), _ => None }
}
pub(crate) fn heap_alloc(p: &Process, size: u64, zero: bool) -> Result<u64, i64> {
    if size > 1 << 30 { return Ok(0); }
    let need = (size.max(1) + 15) & !15;
    let got = with(p, |s| {
        if let Some(i) = s.heap_free.iter().position(|&(_, n)| n >= need) { let (a, n) = s.heap_free.swap_remove(i); if n > need { s.heap_free.push((a + need, n - need)); } s.heap_live.insert(a, need); return Some((a, true)); }
        if s.heap_next + need > s.heap_end { return None; }
        let a = s.heap_next; s.heap_next += need; s.heap_live.insert(a, need); Some((a, false))
    });
    let (a, reused) = match got { Some(x) => x, None => {
        let chunk = hkos_kernel::linux_abi::align_up(need.max(1 << 20));
        let mut sp = p.space.lock(); let Some(at) = sp.find_free(chunk) else { return Ok(0) }; sp.add_vma(at, chunk, PROT_R | PROT_W)?; drop(sp);
        with(p, |s| { if s.heap_next < s.heap_end { let (n, e) = (s.heap_next, s.heap_end); s.heap_free.push((n, e - n)); } s.heap_next = at + need; s.heap_end = at + chunk; s.heap_live.insert(at, need); });
        (at, false)
    } };
    if zero && reused { let mut off = 0; while off < need { let n = (need - off).min(1 << 20); copy_out(p, a + off, &vec![0u8; n as usize])?; off += n; } }
    Ok(a)
}
pub(crate) fn heap_free(p: &Process, a: u64) -> bool { with(p, |s| match s.heap_live.remove(&a) { Some(n) => { s.heap_free.push((a, n)); true } None => false }) }
pub(crate) fn heap_realloc(p: &Process, old: u64, size: u64, zero: bool) -> Result<u64, i64> {
    if old == 0 { return heap_alloc(p, size, zero); }
    let Some(on) = with(p, |s| s.heap_live.get(&old).copied()) else { return Ok(0) };
    if size <= on && size > 0 { return Ok(old); }
    let n = heap_alloc(p, size, zero)?; if n == 0 { return Ok(0); }
    let mut off = 0; let keep = on.min(size); while off < keep { let c = (keep - off).min(1 << 20); let b = copy_in(p, old + off, c)?; copy_out(p, n + off, &b)?; off += c; }
    heap_free(p, old); Ok(n)
}
/// Copies bytes into a fresh heap block (NUL-terminated); used for strings the program keeps.
pub(crate) fn heap_bytes(p: &Process, b: &[u8]) -> Result<u64, i64> { let a = heap_alloc(p, b.len() as u64 + 2, false)?; if a == 0 { return Ok(0); } let mut v = b.to_vec(); v.extend_from_slice(&[0, 0]); copy_out(p, a, &v)?; Ok(a) }

// ---- Callbacks into the program -------------------------------------------------------------------

fn callback_stub(p: &Process) -> u64 { with(p, |s| s.tbase + (s.cap as u64 + 1) * 16) }
/// Runs the continuation's next callback (or finishes it). Returns the value for rax.
pub(crate) fn run(p: &Arc<Process>, f: &mut TrapFrame, mut c: Cont) -> Result<u64, i64> {
    loop {
        if matches!(&c.finish, Finish::Attach(_)) && c.last == 0 { exit(p.clone(), 1114); }
        if c.stop_nonzero && c.last as u32 != 0 { let v = c.last as u32 as u64; return finish(p, f, Cont { finish: Finish::Value(v), ..c }); }
        let Some((proc, args)) = c.steps.pop_front() else { return finish(p, f, c) };
        if proc == 0 { continue; }
        let tid = sched::current_tid();
        if with(p, |s| s.conts.get(&tid).map_or(0, |v| v.len())) >= MAX_NEST { stop(p.clone(), "too many nested window or startup callbacks (recursion limit)") }
        let sp = (c.ret_rsp.checked_sub(0x80).ok_or(crate::syscall::EFAULT)? & !0xF).checked_sub(8).ok_or(crate::syscall::EFAULT)?;
        copy_out(p, sp, &callback_stub(p).to_le_bytes())?;
        f.rsp = sp; f.rip = proc; f.rcx = args[0]; f.rdx = args[1]; f.r8 = args[2]; f.r9 = args[3];
        with(p, |s| s.conts.entry(tid).or_default().push(c));
        return Ok(0);
    }
}
fn finish(p: &Arc<Process>, f: &mut TrapFrame, c: Cont) -> Result<u64, i64> {
    let v = match c.finish {
        Finish::Last => c.last, Finish::Value(v) => v,
        Finish::Create(h) => crate::win_user::create_done(p, h, c.last),
        Finish::Destroy(list) => { crate::win_user::destroy_done(p, &list); 1 }
        Finish::Exit(code) => exit(p.clone(), code),
        Finish::Attach(h) => { with(p, |s| s.loader_busy = false); sched::set_win_last_error(0); h },
    };
    let ra = get64(p, c.ret_rsp)?; f.rip = ra; f.rsp = c.ret_rsp + 8; Ok(v)
}
pub(crate) fn exit(p: Arc<Process>, code: i64) -> ! { crate::win_user::gone(p.pid); crate::syscall::kill_siblings_and_exit(p, code) }
pub(crate) fn stop(p: Arc<Process>, why: &str) -> ! {
    crate::kprintln!("HKOS_WIN_STOPPED pid={} {}", p.pid, why);
    let _ = crate::linux::write_fd(&p, 2, format!("This Windows program was stopped: {}.\n", why).as_bytes());
    exit(p, 0xC000_0409u32 as i64)
}

// ---- Groups and dynamic binding ------------------------------------------------------------------

include!("windows_exports.rs");
pub(crate) fn group(dll: &str) -> Option<&'static str> {
    let lower = dll.to_ascii_lowercase();
    let d = lower.trim_end_matches(".dll");
    Some(match d { "kernel32" | "kernelbase" | "ntdll" => "kernel32", "user32" => "user32", "gdi32" => "gdi32", "msvcrt" | "ucrtbase" | "vcruntime140" | "msvcr100" | "msvcr120" => "msvcrt",
        _ if d.starts_with("api-ms-win-core-") => "kernel32", _ if d.starts_with("api-ms-win-crt-") => "msvcrt", _ => return None })
}
pub(crate) fn implemented(group: &str, name: &str) -> bool { IMPLEMENTED.iter().any(|(g, n)| *g == group && *n == name) }
fn module_handle(dll: &str) -> Option<u64> { let g = group(dll)?; Some(match g { "kernel32" => 0x7FF1_0000_0000, "user32" => 0x7FF2_0000_0000, "gdi32" => 0x7FF3_0000_0000, _ => 0x7FF4_0000_0000 }) }
fn module_group(h: u64) -> Option<&'static str> { Some(match h { 0x7FF1_0000_0000 => "kernel32", 0x7FF2_0000_0000 => "user32", 0x7FF3_0000_0000 => "gdi32", 0x7FF4_0000_0000 => "msvcrt", _ => return None }) }
fn dll_name(n: &str) -> String { let l = n.rsplit(['\\', '/']).next().unwrap_or(n).to_ascii_lowercase(); if l.contains('.') { l } else { format!("{}.dll", l) } }
// Resolve already loaded modules without loading or searching the working directory.
fn loaded_module(p: &Process, name: &str) -> Option<u64> {
    let qualified = name.contains(['/', '\\', ':']);
    if !qualified { if let Some(h) = module_handle(&dll_name(name)) { return Some(h); } }
    let path = if qualified { win_path(p, name) } else { String::new() };
    with(p, |s| {
        if (qualified && to_win(&path).eq_ignore_ascii_case(&s.module_path)) ||
            (!qualified && dll_name(name) == dll_name(&s.module_path)) { return Some(s.image_base); }
        let mut matches = s.libraries.iter().filter(|l| if qualified { l.path.eq_ignore_ascii_case(&path) } else { dll_name(&l.path) == dll_name(name) });
        let first = matches.next()?.base;
        if matches.next().is_some() { None } else { Some(first) }
    })
}
fn bind_dynamic(p: &Process, g: &str, name: &str) -> u64 {
    with(p, |s| {
        let dll = format!("{}.dll", g);
        if let Some(i) = s.imports.iter().position(|(d, n)| group(d) == Some(g) && n == name) { return s.tbase + i as u64 * 16; }
        if s.imports.len() >= s.cap { return 0; }
        s.imports.push((dll, String::from(name))); s.tbase + (s.imports.len() as u64 - 1) * 16
    })
}

// Forwarders may target built-in APIs or an already mapped library only.
fn forward_address(p: &Process, dll: &str, symbol: &Symbol) -> Option<u64> {
    if let Some(g)=group(dll) {
        let Symbol::Name(name)=symbol else { return None; };
        if !implemented(g,name) { return None; }
        let addr=bind_dynamic(p,g,name); return (addr!=0).then_some(addr);
    }
    let h=loaded_module(p,dll)?;
    with(p,|s| s.libraries.iter().find(|l| l.base==h).and_then(|l| match symbol {
        Symbol::Name(n)=>l.exports.get(n).copied(), Symbol::Ordinal(o)=>l.ordinals.get(o).copied(),
    }))
}

// Resolve a forwarder through a sibling DLL if it is not already available.
fn forward_with_dependency(p: &Process, parent: &str, dll: &str, symbol: &Symbol, active: &mut Vec<String>, startup: bool) -> Option<u64> {
    if let Some(addr) = forward_address(p, dll, symbol) { return Some(addr); }
    if group(dll).is_some() || dll.is_empty() || dll == "." || dll == ".." || dll.contains(['/', '\\', ':', '\0']) { return None; }
    let name = if dll.to_ascii_lowercase().ends_with(".dll") { String::from(dll) } else { format!("{}.dll", dll) };
    let dir = parent.rsplit_once('/')?.0;
    let sibling = format!("{}/{}", dir, name);
    let h = load_library_inner(p, &sibling, active, startup).ok()?;
    with(p, |s| s.libraries.iter().find(|l| l.base == h).and_then(|l| match symbol {
        Symbol::Name(n) => l.exports.get(n).copied(), Symbol::Ordinal(o) => l.ordinals.get(o).copied(),
    }))
}

// Serialize runtime loads without holding a spinlock across filesystem or VM operations.
// A competing caller receives ERROR_BUSY and may retry. Startup has no user threads.
struct LoaderGuard<'a>(&'a Process);
impl Drop for LoaderGuard<'_> {
    fn drop(&mut self) { with(self.0, |s| s.loader_busy = false); }
}
fn load_library(p: &Arc<Process>, f: &mut TrapFrame, path: &str) -> Result<u64,i64> {
    // Until loader lifecycle synchronization is complete, only a single-threaded
    // process may initialize new modules. Existing handles remain queryable.
    if p.threads.lock().len() != 1 { return Err(-16); }
    if !with(p, |s| { if s.loader_busy { false } else { s.loader_busy = true; true } }) { return Err(-16); }
    let guard = LoaderGuard(p);
    let before = with(p, |s| s.libraries.len());
    let h = match load_library_inner(p, path, &mut Vec::new(), true) {
        Ok(h) => h,
        Err(e) => {
            // Never expose a partly initialized dependency graph to the caller.
            if with(p, |s| s.libraries.len()) != before { exit(p.clone(), 1114); }
            return Err(e);
        }
    };
    let steps: VecDeque<_> = with(p, |s| s.libraries[before..].iter()
        .filter(|l| l.entry != 0).map(|l| (l.entry, [l.base, 1, 0, 0])).collect());
    if steps.is_empty() { return Ok(h); }
    let mut c = Cont::new(f, steps, Finish::Attach(h));
    c.last = 1;
    // Keep the loader busy until the final callback returns.
    core::mem::forget(guard);
    match run(p, f, c) { Ok(v) => Ok(v), Err(_) => exit(p.clone(), 1114) }
}

// Prefer an exact name; otherwise accept one unambiguous ASCII case-insensitive
// sibling match. Never search PATH or the working directory.
fn library_path(p: &Process, path: &str) -> Result<String,i64> {
    if crate::fs::lookup(path).is_ok() { return Ok(String::from(path)); }
    let (parent, leaf) = path.rsplit_once('/').ok_or(ENOEXEC)?;
    let dir = if parent.is_empty() { "/" } else { parent };
    let entries = crate::fs::list_as(dir, p.uid, p.gid).map_err(|e| e.errno())?;
    let mut matches = entries.iter().filter(|(name, is_dir, _)| !*is_dir && name.eq_ignore_ascii_case(leaf));
    let (name, _, _) = matches.next().ok_or(-2i64)?;
    if matches.next().is_some() { return Err(ENOEXEC); }
    Ok(format!("{}/{}", parent, name))
}
fn load_library_inner(p: &Process, path: &str, active: &mut Vec<String>, startup: bool) -> Result<u64,i64> {
    let path = library_path(p, path)?;
    if active.len() >= 16 || active.iter().any(|v| v == &path) { return Err(ENOEXEC); }
    active.push(path.clone());
    let result = map_library(p, &path, active, startup);
    active.pop();
    result
}
fn map_library(p: &Process, path: &str, active: &mut Vec<String>, startup: bool) -> Result<u64,i64> {
    let path=String::from(path);
    if let Some(base)=with(p,|s| s.libraries.iter().find(|l| l.path==path).map(|l| l.base)) { return Ok(base); }
    if with(p,|s| s.libraries.len())>=16 { return Err(ENOMEM); }
    crate::fs::access(&path,p.uid,p.gid,4).map_err(|_| -13i64)?;
    let node=crate::fs::lookup(&path).map_err(|_| -2i64)?;
    if node.size()>16*1024*1024 { return Err(ENOMEM); }
    let bytes=crate::fs::read_all(&path).map_err(|_| -2i64)?;
    let img=pe::parse_library(&bytes).map_err(|_| ENOEXEC)?;
    if img.size_of_image>16*1024*1024 || (!startup && img.entry_rva!=0) || [9,13,14].iter().any(|&i| pe::directory(&bytes,i).is_some_and(|(r,n)| r!=0 || n!=0)) { return Err(ENOEXEC); }
    let mut mem=pe::layout(&bytes,&img);
    for im in &img.imports {
        let addr = if let Some(g) = group(&im.dll) {
            let Symbol::Name(name) = &im.symbol else { return Err(ENOEXEC); };
            if !implemented(g, name) { return Err(ENOEXEC); }
            bind_dynamic(p, g, name)
        } else {
            // Reject path-bearing import names and resolve siblings by explicit path.
            if im.dll.is_empty() || im.dll == "." || im.dll == ".." || im.dll.contains(['/', '\\', ':', '\0']) { return Err(ENOEXEC); }
            let parent = path.rsplit_once('/').map(|(d,_)| d).ok_or(ENOEXEC)?;
            let sibling = format!("{}/{}", parent, im.dll);
            let handle = match loaded_module(p, &sibling) {
                Some(h) => h,
                None => load_library_inner(p, &sibling, active, startup)?,
            };
            with(p, |s| s.libraries.iter().find(|l| l.base == handle).and_then(|l| match &im.symbol {
                Symbol::Name(n) => l.exports.get(n).copied(),
                Symbol::Ordinal(o) => l.ordinals.get(o).copied(),
            })).ok_or(ENOEXEC)?
        };
        if addr == 0 { return Err(ENOMEM); }
        let o=im.iat_rva as usize; mem.get_mut(o..o.checked_add(8).ok_or(ENOEXEC)?).ok_or(ENOEXEC)?.copy_from_slice(&addr.to_le_bytes());
    }
    let dir=pe::directory(&bytes,0).unwrap_or((0,0));
    let mut exports=BTreeMap::new();
    let mut ordinals=BTreeMap::new();
    let mut forwarded_names=BTreeMap::new();
    let mut forwarded_ordinals=BTreeMap::new();
    // Keep only direct exports, bounded to 4096 entries.
    if dir != (0,0) {
    let d=dir.0 as usize;
    let rd=|o:usize| -> Option<u32> { Some(u32::from_le_bytes(mem.get(o..o.checked_add(4)?)?.try_into().ok()?)) };
    let n=rd(d+24).ok_or(ENOEXEC)?; let nt=rd(d+32).ok_or(ENOEXEC)? as usize;
    if dir.0==0 || dir.1<40 || n>4096 { return Err(ENOEXEC); }
    let first=rd(d+16).ok_or(ENOEXEC)?;
    let count=rd(d+20).ok_or(ENOEXEC)?;
    if count>4096 { return Err(ENOEXEC); }
    for i in 0..count {
        if let Some(o)=first.checked_add(i).and_then(|v| u16::try_from(v).ok()) {
            match pe::export_target(&mem,dir,&Symbol::Ordinal(o)) {
                Some(pe::ExportTarget::Direct(r))=>{ ordinals.insert(o,r as u64); },
                Some(pe::ExportTarget::Forward(d,s))=>{ if let Some(a)=forward_with_dependency(p,&path,&d,&s,active,startup) { forwarded_ordinals.insert(o,a); } }, None=>{},
            }
        }
    }
    for i in 0..n as usize {
        let o=rd(nt+i*4).ok_or(ENOEXEC)? as usize;
        let tail=mem.get(o..).ok_or(ENOEXEC)?; let len=tail.iter().take(512).position(|&x|x==0).ok_or(ENOEXEC)?;
        let name=String::from(core::str::from_utf8(&tail[..len]).map_err(|_| ENOEXEC)?);
        match pe::export_target(&mem,dir,&Symbol::Name(name.clone())) {
            Some(pe::ExportTarget::Direct(r))=>{ exports.insert(name,r as u64); },
            Some(pe::ExportTarget::Forward(d,s))=>{ if let Some(a)=forward_with_dependency(p,&path,&d,&s,active,startup) { forwarded_names.insert(name,a); } }, None=>{},
        }
    }
    }
    if with(p,|s| s.libraries.len())>=16 { return Err(ENOMEM); }
    let size=img.size_of_image as u64;
    let mut sp=p.space.lock();
    let base=if img.relocs.is_empty() { img.image_base } else { sp.find_free(size).ok_or(ENOMEM)? };
    pe::relocate(&mut mem,&img,base);
    let mut mapped=Vec::new();
    let result=(|| -> Result<(),i64> {
        let hdr=hkos_kernel::linux_abi::align_up(img.size_of_headers as u64);
        if hdr as usize > mem.len() { return Err(ENOEXEC); }
        sp.add_vma(base,hdr,PROT_R)?; mapped.push((base,hdr));
        sp.map_with_data(base,hdr,&mem[..hdr as usize],PROT_R).map_err(|_| ENOMEM)?;
        for sec in &img.sections {
            let prot=prot_of(sec.flags)|PROT_R;
            if prot & PROT_W !=0 && prot & PROT_X !=0 { return Err(ENOEXEC); }
            let len=hkos_kernel::linux_abi::align_up(sec.vsize.max(sec.raw_size) as u64); if len==0 { continue; }
            let at=base.checked_add(sec.rva as u64).ok_or(ENOEXEC)?;
            sp.add_vma(at,len,prot)?; mapped.push((at,len));
            let start=sec.rva as usize; let end=(start+len as usize).min(mem.len());
            sp.map_with_data(at,len,&mem[start..end],prot).map_err(|_| ENOMEM)?;
        } Ok(())
    })();
    if let Err(e)=result { for (at,len) in mapped { let _=sp.unmap(at,len); } drop(sp); crate::arch::smp::shootdown(); return Err(e); }
    drop(sp);
    for value in exports.values_mut() { *value+=base; }
    for value in ordinals.values_mut() { *value+=base; }
    exports.extend(forwarded_names); ordinals.extend(forwarded_ordinals);
    with(p,|s| s.libraries.push(Library{entry: if img.entry_rva == 0 { 0 } else { base + img.entry_rva as u64 },base,size,path,exports,ordinals})); Ok(base)
}

// The initial user stack already contains the executable's return address.
// A private RX trampoline calls each dependency in mapping order, then tail
// jumps to the original entry with the original stack. No foreign ring-0 code.
fn prepare_startup_attach(p: &Process, f: &mut TrapFrame) -> Result<(), i64> {
    let (base, entries) = with(p, |s| (s.image_base, s.libraries.iter()
        .filter(|l| l.entry != 0).map(|l| (l.base, l.entry)).collect::<Vec<_>>()));
    if entries.is_empty() { return Ok(()); }
    let mut code = Vec::new();
    // Windows x64: entry RSP is 8 mod 16; reserve shadow space and align.
    code.extend_from_slice(&[0x48,0x83,0xec,0x28]);
    for (module, entry) in entries {
        code.extend_from_slice(&[0x48,0xb9]); code.extend_from_slice(&module.to_le_bytes());
        code.extend_from_slice(&[0xba,1,0,0,0,0x49,0xb8]); // attach, non-NULL for static load
        code.extend_from_slice(&base.to_le_bytes());
        code.extend_from_slice(&[0x48,0xb8]); code.extend_from_slice(&entry.to_le_bytes());
        code.extend_from_slice(&[0xff,0xd0,0x85,0xc0,0x75,19]); // call; skip failure if TRUE
        code.extend_from_slice(&[0xb9,0x5a,0x04,0,0,0x49,0x89,0xca,0xb8]);
        code.extend_from_slice(&((THUNK_MAGIC | EXIT_SLOT) as u32).to_le_bytes());
        code.extend_from_slice(&[0x0f,0x05,0x0f,0x0b,0x90,0x90]);
    }
    code.extend_from_slice(&[0x48,0x83,0xc4,0x28,0x48,0xb9]);
    code.extend_from_slice(&base.to_le_bytes());
    code.extend_from_slice(&[0x31,0xd2,0x45,0x31,0xc0,0x45,0x31,0xc9,0x48,0xb8]);
    code.extend_from_slice(&f.rip.to_le_bytes());
    code.extend_from_slice(&[0xff,0xe0]);
    let len = hkos_kernel::linux_abi::align_up(code.len() as u64);
    let mut sp = p.space.lock();
    let at = sp.find_free(len).ok_or(ENOMEM)?;
    sp.add_vma(at,len,PROT_R | PROT_X)?;
    sp.map_with_data(at,len,&code,PROT_R | PROT_X).map_err(|_| ENOMEM)?;
    f.rip = at;
    Ok(())
}

// Startup-only IAT patching: no user thread exists yet. Temporarily grant write
// access to non-executable IAT pages, then restore their original protection.
fn bind_startup_libraries(p: &Process, path: &str, img: &pe::Image) -> Result<(), i64> {
    let base = with(p, |s| s.image_base);
    for im in &img.imports {
        if group(&im.dll).is_some() { continue; }
        let parent = path.rsplit_once('/').map(|(d, _)| d).ok_or(ENOEXEC)?;
        if im.dll.is_empty() || im.dll == "." || im.dll == ".." || im.dll.contains(['/', '\\', ':', '\0']) { return Err(ENOEXEC); }
        let sibling = format!("{}/{}", parent, im.dll);
        let h = load_library_inner(p, &sibling, &mut Vec::new(), true)?;
        let addr = with(p, |s| s.libraries.iter().find(|l| l.base == h).and_then(|l| match &im.symbol {
            Symbol::Name(n) => l.exports.get(n).copied(),
            Symbol::Ordinal(o) => l.ordinals.get(o).copied(),
        })).ok_or(ENOEXEC)?;
        let rva = im.iat_rva as u64;
        let sec = img.sections.iter().find(|s| rva >= s.rva as u64 && rva + 8 <= s.rva as u64 + s.vsize.max(s.raw_size) as u64).ok_or(ENOEXEC)?;
        let prot = prot_of(sec.flags) | PROT_R;
        if prot & PROT_X != 0 { return Err(ENOEXEC); }
        let at = base.checked_add(rva).ok_or(ENOEXEC)?;
        let page = at & !4095;
        let len = if at & 4095 > 4088 { 8192 } else { 4096 };
        let mut sp = p.space.lock();
        if prot & PROT_W == 0 { sp.protect(page, len, prot | PROT_W)?; }
        let written = sp.copy_out(at, &addr.to_le_bytes());
        if prot & PROT_W == 0 { sp.protect(page, len, prot)?; }
        if !written { return Err(ENOEXEC); }
    }
    Ok(())
}

/// One Win32 call from a thunk; the result goes back in rax.
pub fn dispatch(f: &mut TrapFrame) -> Result<u64, i64> {
    let p = process::current().ok_or(-3i64)?;
    if f.rax & !0xFFFF != THUNK_MAGIC { return Err(-38); }
    let slot = f.rax & 0xFFFF;
    let a = [f.r10, f.rdx, f.r8, f.r9];
    if slot == EXIT_SLOT { if with(&p, |s| s.worker_threads.contains_key(&sched::current_tid())) { drop(p); sched::exit_current(a[0] as u32 as i64); } return crate::win_crt::exit_with_atexit(&p, f, (a[0] & 0xffff_ffff) as i64); }
    if slot == CALLBACK_SLOT {
        let tid = sched::current_tid();
        let Some(mut c) = with(&p, |s| s.conts.get_mut(&tid).and_then(|v| v.pop())) else { stop(p, "returned from a callback that HKOS did not start") };
        c.last = a[0]; return run(&p, f, c);
    }
    let Some((dll, name)) = with(&p, |s| s.imports.get(slot as usize).cloned()) else { return Err(-22) };
    if group(&dll) == Some("kernel32") && name == "ExitThread" { drop(p); sched::exit_current(a[0] as u32 as i64); }
    let r = match group(&dll) {
        Some("kernel32") => kernel32(&p, f, &name, a),
        Some("user32") => crate::win_user::user32(&p, f, &name, a),
        Some("gdi32") => crate::win_user::gdi32(&p, f, &name, a),
        Some("msvcrt") => crate::win_crt::msvcrt(&p, f, &name, a),
        _ => None,
    };
    match r { Some(r) => r, None => unimplemented(p, &dll, &name) }
}

fn find_data(p: &Process, ptr: u64, name: &str, dir: bool, size: usize, wide: bool) -> Result<(), i64> {
    // WIN32_FIND_DATA: attrs@0, 3 FILETIMEs@4, sizeHigh@28, sizeLow@32, reserved 2x u32, cFileName[260]@44, cAlternate[14].
    let mut b = vec![0u8; if wide { 44 + 520 + 28 } else { 44 + 260 + 14 + 2 }];
    b[0..4].copy_from_slice(&(if dir { 0x10u32 } else { 0x80u32 }).to_le_bytes());
    b[28..32].copy_from_slice(&((size as u64 >> 32) as u32).to_le_bytes()); b[32..36].copy_from_slice(&(size as u32).to_le_bytes());
    if wide { for (i, u) in name.encode_utf16().take(259).enumerate() { b[44 + i * 2..46 + i * 2].copy_from_slice(&u.to_le_bytes()); } }
    else { for (i, c) in name.bytes().take(259).enumerate() { b[44 + i] = c; } }
    copy_out(p, ptr, &b)
}
fn wildcard(pat: &[u8], s: &[u8]) -> bool {
    // Iterative wildcard matching: bounded stack usage for adversarial patterns.
    let (mut i, mut j) = (0usize, 0usize);
    let mut star = None;
    let mut retry = 0usize;
    while j < s.len() {
        if i < pat.len() && pat[i] == b'*' { star = Some(i); i += 1; retry = j; }
        else if i < pat.len() && (pat[i] == b'?' || pat[i].eq_ignore_ascii_case(&s[j])) { i += 1; j += 1; }
        else if let Some(k) = star { retry += 1; j = retry; i = k + 1; }
        else { return false; }
    }
    while i < pat.len() && pat[i] == b'*' { i += 1; }
    i == pat.len()
}
fn systemtime(p: &Process, ptr: u64, unix: u64, ms: u64) -> Result<(), i64> {
    let (y, mo, d, h, mi, s) = hkos_kernel::civil_time::civil(unix);
    let wd = ((unix / 86400 + 4) % 7) as u16; // 1970-01-01 was a Thursday
    let v: [u16; 8] = [y, mo as u16, wd, d as u16, h as u16, mi as u16, s as u16, ms as u16];
    copy_out(p, ptr, &v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>())
}
fn now_ms() -> u64 { crate::drivers::rtc::unix_now().unwrap_or(0) * 1000 + crate::time::uptime_ms() % 1000 }
fn env_get(p: &Process, k: &str) -> Option<String> { with(p, |s| s.env.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v.clone())) }
pub(crate) fn getenv(p: &Process, k: &str) -> Option<String> { env_get(p, k) }

/// Copy user memory in bounded chunks, preserving memmove semantics for overlapping ranges.
fn rtl_move(p: &Process, dst: u64, src: u64, len: u64) -> Result<(), i64> {
    let src_end = src.checked_add(len).ok_or(crate::syscall::EFAULT)?;
    dst.checked_add(len).ok_or(crate::syscall::EFAULT)?;
    let backwards = dst > src && dst < src_end;
    let mut done = 0u64;
    while done < len {
        let n = (len - done).min(65536);
        let off = if backwards { len - done - n } else { done };
        let data = copy_in(p, src + off, n)?;
        copy_out(p, dst + off, &data)?;
        done += n;
    }
    Ok(())
}
fn rtl_fill(p: &Process, dst: u64, len: u64, byte: u8) -> Result<(), i64> {
    dst.checked_add(len).ok_or(crate::syscall::EFAULT)?;
    let data = vec![byte; len.min(65536) as usize];
    let mut done = 0u64;
    while done < len { let n = (len - done).min(65536); copy_out(p, dst + done, &data[..n as usize])?; done += n; }
    Ok(())
}

// exports:kernel32
fn kernel32(p: &Arc<Process>, f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    let w = name.ends_with('W');
    Some((|| -> Result<u64, i64> { match name {
        "RtlMoveMemory" | "RtlCopyMemory" => { rtl_move(p, a[0], a[1], a[2])?; Ok(0) }
        "RtlFillMemory" => { rtl_fill(p, a[0], a[1], a[2] as u8)?; Ok(0) }
        "RtlZeroMemory" => { rtl_fill(p, a[0], a[1], 0)?; Ok(0) }
        "ExitProcess" | "FatalExit" => exit(p.clone(), (a[0] & 0xffff_ffff) as i64),
        "ExitThread" => unreachable!("handled by dispatch"),
        "TerminateProcess" => if a[0] == u64::MAX { exit(p.clone(), (a[1] & 0xffff_ffff) as i64) } else { fail(p, ERROR_ACCESS_DENIED, 0) },
        "GetStdHandle" | "SetStdHandle" => {
            let idx = match a[0] as u32 as i32 { -10 => 0, -11 => 1, -12 => 2,
                _ => return fail(p, 87, if name == "GetStdHandle" { INVALID_HANDLE } else { 0 }) };
            if name == "GetStdHandle" { Ok(with(p, |s| s.std_handles[idx])) }
            else { with(p, |s| s.std_handles[idx] = a[1]); Ok(1) }
        }
        "WriteFile" | "WriteConsoleA" => {
            if name == "WriteFile" && arg(p, f, 4)? != 0 { return fail(p, 120, 0); }
            let Some(fd) = h2fd(a[0]) else { return fail(p, ERROR_INVALID_HANDLE, 0) };
            let data = copy_in(p, a[1], (a[2] & 0xffff_ffff).min(1 << 20))?;
            match crate::linux::write_fd(p, fd, &data) { Ok(n) => { put32(p, a[3], n as u32)?; Ok(1) } Err(_) => fail(p, ERROR_INVALID_HANDLE, 0) }
        }
        "WriteConsoleW" => {
            let Some(fd) = h2fd(a[0]) else { return fail(p, ERROR_INVALID_HANDLE, 0) };
            let n = (a[2] & 0xffff_ffff).min(1 << 19); let raw = copy_in(p, a[1], n * 2)?;
            let u: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            match crate::linux::write_fd(p, fd, String::from_utf16_lossy(&u).as_bytes()) { Ok(_) => { put32(p, a[3], n as u32)?; Ok(1) } Err(_) => fail(p, ERROR_INVALID_HANDLE, 0) }
        }
        "ReadFile" | "ReadConsoleA" => {
            if name == "ReadFile" && arg(p, f, 4)? != 0 { return fail(p, 120, 0); }
            let Some(fd) = h2fd(a[0]) else { return fail(p, ERROR_INVALID_HANDLE, 0) };
            match crate::linux::read_fd(p, fd, (a[2] & 0xffff_ffff).min(1 << 20) as usize) { Ok(d) => { copy_out(p, a[1], &d)?; put32(p, a[3], d.len() as u32)?; Ok(1) } Err(_) => fail(p, ERROR_INVALID_HANDLE, 0) }
        }
        "ReadConsoleW" => {
            let Some(fd) = h2fd(a[0]) else { return fail(p, ERROR_INVALID_HANDLE, 0) };
            match crate::linux::read_fd(p, fd, (a[2] & 0xffff_ffff).min(1 << 18) as usize) { Ok(d) => {
                let u: Vec<u8> = String::from_utf8_lossy(&d).encode_utf16().take((a[2] & 0xffff_ffff) as usize).flat_map(|x| x.to_le_bytes()).collect();
                copy_out(p, a[1], &u)?; put32(p, a[3], (u.len() / 2) as u32)?; Ok(1) } Err(_) => fail(p, ERROR_INVALID_HANDLE, 0) }
        }
        "CloseHandle" => {
            if with(p, |s| s.events.remove(&a[0]).is_some() || s.finds.remove(&a[0]).is_some()) { return Ok(1); }
            let Some(fd) = h2fd(a[0]) else { return if a[0] >= u64::MAX - 1 { Ok(1) } else { fail(p, ERROR_INVALID_HANDLE, 0) } };
            if fd < 3 { return Ok(1); } match p.handles.lock().remove(fd) { Ok(_) => Ok(1), Err(_) => fail(p, ERROR_INVALID_HANDLE, 0) }
        }
        "DuplicateHandle" => { // same-process duplicates of this process's own handles
            if a[0] != u64::MAX || a[2] != u64::MAX { return fail(p, ERROR_ACCESS_DENIED, 0); }
            // Only same-access, non-inheritable duplication is currently supported.
            let options = arg(p, f, 6)? as u32;
            if a[3] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            if options != 2 || arg(p, f, 5)? as u32 != 0 { return fail(p, 120, 0); }
            if (0x10000000..0x20000000).contains(&a[1]) {
                let result = with(p, |s| {
                    let event = s.events.get(&a[1]).cloned().ok_or(ERROR_INVALID_HANDLE)?;
                    if s.events.len() + s.pending_threads >= 256 { return Err(ERROR_NOT_ENOUGH_MEMORY); }
                    let h = s.next_event;
                    s.next_event = h.checked_add(4).filter(|v| *v < 0x20000000).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
                    s.events.insert(h, event);
                    Ok(h)
                });
                let h = match result { Ok(h) => h, Err(e) => return fail(p, e, 0) };
                if let Err(e) = put64(p, a[3], h) { with(p, |s| { s.events.remove(&h); }); return Err(e); }
                return Ok(1);
            }
            let Some(fd) = h2fd(a[1]) else { return fail(p, ERROR_INVALID_HANDLE, 0) };
            let h = p.handles.lock().get(fd, 0); let Ok(h) = h else { return fail(p, ERROR_INVALID_HANDLE, 0) };
            let nfd = p.handles.lock().insert(h)?; if let Err(e) = put64(p, a[3], fd2h(nfd)) { let _ = p.handles.lock().remove(nfd); return Err(e); } Ok(1)
        }
        "CreateFileA" | "CreateFileW" => { let Ok(nm) = cstr(p, a[0], w) else { return fail(p, ERROR_INVALID_PARAMETER, INVALID_HANDLE); }; create_file(p, nm, a[1] as u32 as u64, arg(p, f, 4)? as u32 as u64) }
        "DeleteFileA" | "DeleteFileW" => {
            let path = win_path(p, &cstr(p, a[0], w)?);
            match crate::fs::remove_typed_as(&path, p.uid, p.gid, false) { Ok(()) => ok_clear(p, 1), Err(crate::fs::FsError::NotFound) => fail(p, ERROR_FILE_NOT_FOUND, 0), Err(_) => fail(p, ERROR_ACCESS_DENIED, 0) }
        }
        "CreateDirectoryA" | "CreateDirectoryW" => {
            let path = win_path(p, &cstr(p, a[0], w)?);
            if crate::fs::lookup(&path).is_ok() { return fail(p, ERROR_ALREADY_EXISTS, 0); }
            match crate::fs::mkdir_as(&path, p.uid, p.gid) { Ok(()) => ok_clear(p, 1), Err(crate::fs::FsError::NotFound) => fail(p, ERROR_PATH_NOT_FOUND, 0), Err(_) => fail(p, ERROR_ACCESS_DENIED, 0) }
        }
        "RemoveDirectoryA" | "RemoveDirectoryW" => {
            let Ok(raw) = cstr(p, a[0], w) else { return fail(p, ERROR_INVALID_PARAMETER, 0xffff_ffff); };
            if raw.is_empty() { return fail(p, ERROR_PATH_NOT_FOUND, 0xffff_ffff); }
            let path = win_path(p, &raw);
            match crate::fs::lookup(&path) { Ok(n) if n.is_dir() => {}, Ok(_) => return fail(p, 267, 0), Err(_) => return fail(p, ERROR_FILE_NOT_FOUND, 0) } // ERROR_DIRECTORY
            if crate::fs::list(&path).map(|l| !l.is_empty()).unwrap_or(false) { return fail(p, ERROR_DIR_NOT_EMPTY, 0); }
            match crate::fs::remove_typed_as(&path, p.uid, p.gid, true) { Ok(()) => ok_clear(p, 1), Err(crate::fs::FsError::Exists) => fail(p, ERROR_DIR_NOT_EMPTY, 0), Err(_) => fail(p, ERROR_ACCESS_DENIED, 0) }
        }
        "MoveFileA" | "MoveFileW" | "MoveFileExA" | "MoveFileExW" => {
            let (Ok(raw_src), Ok(raw_dst)) = (cstr(p, a[0], w), cstr(p, a[1], w)) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
            if raw_src.is_empty() || raw_dst.is_empty() { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let (src, dst) = (win_path(p, &raw_src), win_path(p, &raw_dst));
            if name.starts_with("MoveFileEx") && a[2] & !1 != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let replace = name.starts_with("MoveFileEx") && a[2] & 1 != 0; // MOVEFILE_REPLACE_EXISTING
            match crate::linux::rename(p, &src, &dst, !replace) { Ok(_) => ok_clear(p, 1), Err(-2) => fail(p, ERROR_FILE_NOT_FOUND, 0), Err(-17) => fail(p, ERROR_ALREADY_EXISTS, 0), Err(_) => fail(p, ERROR_ACCESS_DENIED, 0) }
        }
        "CopyFileA" | "CopyFileW" => {
            let (Ok(raw_src), Ok(raw_dst)) = (cstr(p, a[0], w), cstr(p, a[1], w)) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
            if raw_src.is_empty() || raw_dst.is_empty() { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let (src, dst) = (win_path(p, &raw_src), win_path(p, &raw_dst));
            match crate::fs::copy_atomic_as(&src, &dst, p.uid, p.gid, a[2] != 0) {
                Ok(()) => ok_clear(p, 1),
                Err(crate::fs::FsError::Exists) => fail(p, ERROR_FILE_EXISTS, 0),
                Err(crate::fs::FsError::NotFound) => fail(p, ERROR_FILE_NOT_FOUND, 0),
                Err(crate::fs::FsError::Quota) => fail(p, 112, 0),
                Err(_) => fail(p, ERROR_ACCESS_DENIED, 0),
            }
        }
        "GetFileAttributesA" | "GetFileAttributesW" => {
            let path = win_path(p, &cstr(p, a[0], w)?);
            match crate::fs::lookup(&path) { Ok(n) => ok_clear(p, if n.is_dir() { 0x10 } else { 0x80 }), Err(_) => fail(p, ERROR_FILE_NOT_FOUND, 0xFFFF_FFFF) }
        }
        "GetFileAttributesExA" | "GetFileAttributesExW" => {
            if a[1] as u32 != 0 || a[2] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let Ok(raw) = cstr(p, a[0], w) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
            if raw.is_empty() { return fail(p, ERROR_PATH_NOT_FOUND, 0); }
            let path = win_path(p, &raw);
            let Ok(n) = crate::fs::lookup(&path) else { return fail(p, ERROR_FILE_NOT_FOUND, 0) };
            let mut b = [0u8; 36]; b[0..4].copy_from_slice(&(if n.is_dir() { 0x10u32 } else { 0x80 }).to_le_bytes());
            let sz = n.size() as u64; b[28..32].copy_from_slice(&((sz >> 32) as u32).to_le_bytes()); b[32..36].copy_from_slice(&(sz as u32).to_le_bytes());
            if copy_out(p, a[2], &b).is_err() { return fail(p, 998, 0); } ok_clear(p, 1)
        }
        "SetFileAttributesA" | "SetFileAttributesW" => fail(p, 120, 0),
        "FindFirstFileA" | "FindFirstFileW" | "FindFirstFileExA" | "FindFirstFileExW" => {
            let Ok(pat) = cstr(p, a[0], w) else { return fail(p, ERROR_INVALID_PARAMETER, INVALID_HANDLE); }; let out = if name.contains("Ex") { a[2] } else { a[1] };
            if pat.is_empty() || out == 0 { return fail(p, ERROR_INVALID_PARAMETER, INVALID_HANDLE); }
            if name.contains("Ex") && (a[1] as u32 > 1 || a[3] as u32 != 0 || arg(p, f, 4)? != 0 || arg(p, f, 5)? as u32 & !2 != 0) { return fail(p, 120, INVALID_HANDLE); }
            let full = win_path(p, &pat); let (dir, mask) = match full.rfind('/') { Some(0) => (String::from("/"), String::from(&full[1..])), Some(i) => (String::from(&full[..i]), String::from(&full[i + 1..])), None => (String::from("/"), full.clone()) };
            let Ok(list) = crate::fs::list_as(&dir, p.uid, p.gid) else { return fail(p, ERROR_PATH_NOT_FOUND, INVALID_HANDLE) };
            let mut all = vec![(String::from("."), true, 0usize), (String::from(".."), true, 0usize)]; all.extend(list);
            let hits: Vec<(String, bool, usize)> = all.into_iter().filter(|e| wildcard(mask.as_bytes(), e.0.as_bytes())).collect();
            let Some(first) = hits.first().cloned() else { return fail(p, ERROR_FILE_NOT_FOUND, INVALID_HANDLE) };
            if find_data(p, out, &first.0, first.1, first.2, w).is_err() { return fail(p, 998, INVALID_HANDLE); }
            let h = with(p, |s| { let h = s.next_find; s.next_find += 4; s.finds.insert(h, (hits, 1)); h }); ok_clear(p, h)
        }
        "FindNextFileA" | "FindNextFileW" => {
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let e = with(p, |s| s.finds.get_mut(&a[0]).map(|(v, i)| { let e = v.get(*i).cloned(); if e.is_some() { *i += 1; } e }));
            match e { None => fail(p, ERROR_INVALID_HANDLE, 0), Some(None) => fail(p, ERROR_NO_MORE_FILES, 0), Some(Some(e)) => { if find_data(p, a[1], &e.0, e.1, e.2, w).is_err() { return fail(p, 998, 0); } Ok(1) } }
        }
        "FindClose" => { if with(p, |s| s.finds.remove(&a[0]).is_some()) { Ok(1) } else { fail(p, ERROR_INVALID_HANDLE, 0) } },
        "GetFileSize" => {
            let Some(file) = file_of(p, a[0]) else { return fail(p, ERROR_INVALID_HANDLE, 0xffff_ffff) };
            let sz = file.node.size() as u64; if put32(p, a[1], (sz >> 32) as u32).is_err() { return fail(p, 998, 0xffff_ffff); } ok_clear(p, sz & 0xffff_ffff)
        }
        "GetFileSizeEx" => { if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); } let Some(file) = file_of(p, a[0]) else { return fail(p, ERROR_INVALID_HANDLE, 0) }; if put64(p, a[1], file.node.size() as u64).is_err() { return fail(p, 998, 0); } Ok(1) }
        "GetFileType" => { let Some(fd) = h2fd(a[0]) else { return fail(p, ERROR_INVALID_HANDLE, 0) }; match p.handles.lock().get(fd, 0) { Ok(h) => Ok(match h.obj { Object::File(_) => 1, Object::Pipe(_) => 3, _ => 2 }), Err(_) => fail(p, ERROR_INVALID_HANDLE, 0) } }
        "SetFilePointer" | "SetFilePointerEx" => {
            let Some(file) = file_of(p, a[0]) else { return fail(p, ERROR_INVALID_HANDLE, if name.ends_with("Ex") { 0 } else { 0xffff_ffff }) };
            let ex = name.ends_with("Ex");
            let d = if ex { a[1] as i64 } else { let hi = if a[2] != 0 { get32(p, a[2])? as i32 as i64 } else { (a[1] as u32 as i32 as i64) >> 63 }; if a[2] != 0 { (hi << 32) | (a[1] as u32 as i64) } else { a[1] as u32 as i32 as i64 } };
            let how = a[3];
            let failure = if ex { 0 } else { 0xffff_ffff };
            let size = file.node.size() as i64;
            let mut cursor = file.pos.lock(); let cur = *cursor as i64;
            let base = match how { 0 => 0, 1 => cur, 2 => size, _ => return fail(p, ERROR_INVALID_PARAMETER, failure) };
            let Some(np) = base.checked_add(d) else { return fail(p, ERROR_INVALID_PARAMETER, failure) };
            if !ex && a[2] == 0 && np > u32::MAX as i64 { return fail(p, ERROR_INVALID_PARAMETER, failure); }
            if np < 0 { return fail(p, 131, failure); }
            *cursor = np as usize; drop(cursor);
            if ex { put64(p, a[2], np as u64)?; Ok(1) } else { if a[2] != 0 { put32(p, a[2], (np >> 32) as u32)?; } ok_clear(p, np as u64 & 0xffff_ffff) }
        }
        "SetEndOfFile" => {
            let Some(file) = file_of(p, a[0]) else { return fail(p, ERROR_INVALID_HANDLE, 0) };
            let pos = *file.pos.lock(); if pos > 1usize << 34 { return fail(p, ERROR_INVALID_PARAMETER, 0); } match file.set_len(pos) { Ok(()) => Ok(1), Err(_) => fail(p, ERROR_ACCESS_DENIED, 0) }
        }
        "GetCommandLineA" => Ok(with(p, |s| s.cmd_a)),
        "GetCommandLineW" => Ok(with(p, |s| s.cmd_w)),
        "GetLastError" => Ok(sched::win_last_error() as u64),
        "SetLastError" => { sched::set_win_last_error(a[0] as u32); Ok(0) }
        "GetModuleHandleA" | "GetModuleHandleW" => if a[0] == 0 { Ok(with(p, |s| s.image_base)) } else { let n = cstr(p, a[0], w)?; match loaded_module(p, &n) { Some(h) => Ok(h), None => fail(p, ERROR_MOD_NOT_FOUND, 0) } },
        "GetModuleHandleExA" | "GetModuleHandleExW" => {
            // Address lookup for loaded DLLs; reference-count changes remain unsupported.
            if a[2] == 0 || !matches!(a[0], 2 | 6) { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let h = if a[0] == 6 {
                match with(p, |s| if a[1] >= s.image_base && a[1] - s.image_base < s.image_size { Some(s.image_base) } else { s.libraries.iter().find(|l| a[1] >= l.base && a[1] - l.base < l.size).map(|l| l.base) }) {
                    Some(h) => h, None => return fail(p, ERROR_MOD_NOT_FOUND, 0),
                }
            } else if a[1] == 0 { with(p, |s| s.image_base) } else {
                match loaded_module(p, &cstr(p, a[1], w)?) { Some(h) => h, None => return fail(p, ERROR_MOD_NOT_FOUND, 0) }
            };
            put64(p, a[2], h)?; ok_clear(p, 1)
        }
        "LoadLibraryA" | "LoadLibraryW" | "LoadLibraryExA" | "LoadLibraryExW" => {
            if name.starts_with("LoadLibraryEx") && (a[1] != 0 || a[2] != 0) { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            if a[0] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let name_arg = cstr(p, a[0], w)?;
            if name_arg.is_empty() { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let qualified = name_arg.contains(['/', '\\', ':']);
            if !qualified {
                if let Some(h) = module_handle(&dll_name(&name_arg)) { return ok_clear(p, h); }
                if name_arg == "." || name_arg == ".." { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            }
            let path = if qualified { win_path(p, &name_arg) } else {
                let exe = with(p, |s| s.module_path.clone());
                let native = win_path(p, &exe);
                let parent = native.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
                let leaf = if name_arg.contains('.') { name_arg } else { format!("{}.dll", name_arg) };
                format!("{}/{}", parent, leaf)
            };
            match load_library(p, f, &path) {
                Err(-16) => fail(p, 170, 0),
                Ok(h) => ok_clear(p, h), Err(-2) => fail(p, ERROR_MOD_NOT_FOUND, 0),
                Err(ENOMEM) => fail(p, ERROR_NOT_ENOUGH_MEMORY, 0), Err(_) => fail(p, 193, 0),
            }
        }
        "FreeLibrary" => if module_group(a[0]).is_some() { Ok(1) } else if with(p, |s| s.libraries.iter().any(|l| l.base == a[0])) { fail(p,120,0) } else { fail(p, ERROR_INVALID_HANDLE, 0) },
        "GetProcAddress" => {
            if module_group(a[0]).is_none() && !with(p, |s| s.image_base == a[0] || s.libraries.iter().any(|l| l.base == a[0])) {
                return fail(p, ERROR_INVALID_HANDLE, 0);
            }
            if a[1] == 0 { return fail(p, ERROR_PROC_NOT_FOUND, 0); }
            if a[1] < 0x10000 {
                if let Some(addr)=with(p,|s| s.libraries.iter().find(|l| l.base==a[0]).and_then(|l| l.ordinals.get(&(a[1] as u16)).copied())) { return ok_clear(p,addr); }
                return fail(p, ERROR_PROC_NOT_FOUND, 0);
            }
            let fname = cstr_a(p, a[1])?;
            if fname.is_empty() { return fail(p, ERROR_PROC_NOT_FOUND, 0); }
            if let Some(addr)=with(p,|s| s.libraries.iter().find(|l| l.base==a[0]).and_then(|l| l.exports.get(&fname).copied())) { return ok_clear(p,addr); }
            let g = if a[0] == 0 || a[0] == with(p, |s| s.image_base) { None } else { module_group(a[0]) };
            match g { Some(g) if implemented(g, &fname) => { let t = bind_dynamic(p, g, &fname); if t == 0 { fail(p, ERROR_NOT_ENOUGH_MEMORY, 0) } else { ok_clear(p, t) } } _ => fail(p, ERROR_PROC_NOT_FOUND, 0) }
        }
        "GetModuleFileNameA" | "GetModuleFileNameW" => {
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let path = if a[0]==0 || a[0]==with(p,|s| s.image_base) { with(p,|s| s.module_path.clone()) }
                else if let Some(path)=with(p,|s| s.libraries.iter().find(|l| l.base==a[0]).map(|l| l.path.clone())) { to_win(&path) }
                else { return fail(p,ERROR_INVALID_HANDLE,0); };
            let cap = a[2] & 0xffff_ffff;
            if cap == 0 { return fail(p, ERROR_INSUFFICIENT_BUFFER, 0); }
            match put_str(p, a[1], cap, &path, w) {
                Err(_) => fail(p, 998, 0),
                Ok(Ok(n)) => ok_clear(p, n),
                Ok(Err(_)) => {
                    let mut bytes: Vec<u8> = if w {
                        path.encode_utf16().take((cap - 1) as usize).flat_map(|u| u.to_le_bytes()).collect()
                    } else { path.as_bytes().iter().copied().take((cap - 1) as usize).collect() };
                    bytes.push(0); if w { bytes.push(0); }
                    if copy_out(p, a[1], &bytes).is_err() { return fail(p, 998, 0); }
                    fail(p, ERROR_INSUFFICIENT_BUFFER, cap)
                }
            }
        }
        "GetLogicalDrives" => {
            let mut mask = 0u64;
            for d in crate::fs::foreign::drives() { if let Some(c) = d.letter { if c.is_ascii_uppercase() { mask |= 1u64 << (c as u32 - 'A' as u32); } } }
            Ok(mask)
        }
        "GetDiskFreeSpaceExA" | "GetDiskFreeSpaceExW" => {
            let path = if a[0] == 0 { with(p, |s| s.cwd.clone()) } else { let Ok(raw) = cstr(p,a[0],w) else { return fail(p,ERROR_INVALID_PARAMETER,0); }; if raw.is_empty() { return fail(p,ERROR_INVALID_PARAMETER,0); } win_path(p,&raw) };
            if path == "/drives" || path.starts_with("/drives/") || path == "/mnt" || path.starts_with("/mnt/") { return fail(p,50,0); }
            if crate::fs::stat_as(&path,p.uid,p.gid).is_err() { return fail(p,ERROR_PATH_NOT_FOUND,0); }
            let Some((used,total)) = crate::fs::persist::usage() else { return fail(p,50,0); };
            let free = total.saturating_sub(used).saturating_mul(4096);
            let available = free.min(crate::fs::quota_available(p.uid));
            if put64(p,a[1],available).is_err() || put64(p,a[2],total.saturating_mul(4096)).is_err() || put64(p,a[3],free).is_err() { return fail(p,998,0); }
            ok_clear(p,1)
        }
        "GetCurrentDirectoryA" | "GetCurrentDirectoryW" => {
            let c = to_win(&with(p, |s| s.cwd.clone()));
            match put_str(p, a[1], a[0] & 0xffff_ffff, &c, w) { Ok(Ok(n)) => Ok(n), Ok(Err(need)) => Ok(need), Err(_) => fail(p, 998, 0) }
        }
        "SetCurrentDirectoryA" | "SetCurrentDirectoryW" => {
            let Ok(raw) = cstr(p, a[0], w) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
            if raw.is_empty() { return fail(p, ERROR_PATH_NOT_FOUND, 0); }
            let path = win_path(p, &raw);
            match crate::fs::lookup(&path) { Ok(n) if n.is_dir() => { if crate::fs::access(&path, p.uid, p.gid, 1).is_err() { return fail(p, ERROR_ACCESS_DENIED, 0); } with(p, |s| s.cwd = path); ok_clear(p, 1) } _ => fail(p, ERROR_PATH_NOT_FOUND, 0) }
        }
        "GetFullPathNameA" | "GetFullPathNameW" => {
            let Ok(raw) = cstr(p, a[0], w) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
            if raw.is_empty() { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let full = to_win(&win_path(p, &raw));
            match put_str(p, a[2], a[1] & 0xffff_ffff, &full, w) {
                Ok(Ok(n)) => {
                    if a[3] != 0 {
                        let prefix = &full[..full.rfind('\\').map(|i| i + 1).unwrap_or(0)];
                        let off = if w { prefix.encode_utf16().count() * 2 } else { prefix.len() } as u64;
                        let part = if full.ends_with('\\') { 0 } else { match a[2].checked_add(off) { Some(v) => v, None => return fail(p, 998, 0) } };
                        if put64(p, a[3], part).is_err() { return fail(p, 998, 0); }
                    }
                    Ok(n)
                }
                Ok(Err(need)) => Ok(need), Err(_) => fail(p, 998, 0),
            }
        }
        "GetTempPathA" | "GetTempPathW" => {
            if crate::fs::lookup("/tmp").is_err() { let _ = crate::fs::mkdir_as("/tmp", p.uid, p.gid); }
            match put_str(p, a[1], a[0] & 0xffff_ffff, "C:\\tmp\\", w) { Ok(Ok(n)) => Ok(n), Ok(Err(need)) => Ok(need), Err(_) => fail(p, 998, 0) }
        }
        "GetEnvironmentVariableA" | "GetEnvironmentVariableW" => {
            let Ok(k) = cstr(p, a[0], w) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
            if k.is_empty() || k.contains('=') { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            match env_get(p, &k) { None => fail(p, ERROR_ENVVAR_NOT_FOUND, 0), Some(v) => match put_str(p, a[1], a[2] & 0xffff_ffff, &v, w) { Ok(Ok(n)) => ok_clear(p, n), Ok(Err(need)) => Ok(need), Err(_) => fail(p, 998, 0) } }
        }
        "SetEnvironmentVariableA" | "SetEnvironmentVariableW" => {
            let Ok(k) = cstr(p, a[0], w) else { return fail(p, ERROR_INVALID_PARAMETER, 0); }; if k.is_empty() || k.contains('=') { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let v = if a[1] == 0 { None } else { match cstr(p, a[1], w) { Ok(v) => Some(v), Err(_) => return fail(p, ERROR_INVALID_PARAMETER, 0) } };
            let changed = with(p, |s| {
                if let Some(i) = s.env.iter().position(|(n, _)| n.eq_ignore_ascii_case(&k)) {
                    if let Some(v) = v { s.env[i] = (k, v); } else { s.env.remove(i); }
                    true
                } else if let Some(v) = v {
                    if s.env.len() >= 4096 { false } else { s.env.push((k, v)); true }
                } else { false }
            });
            if changed { Ok(1) } else if a[1] == 0 { fail(p, ERROR_ENVVAR_NOT_FOUND, 0) } else { fail(p, ERROR_NOT_ENOUGH_MEMORY, 0) }
        }
        "GetEnvironmentStringsA" | "GetEnvironmentStrings" | "GetEnvironmentStringsW" => {
            let env = with(p, |s| s.env.clone()); let mut blk: Vec<u8> = Vec::new();
            for (k, v) in env { let e = format!("{}={}", k, v); if w { for u in e.encode_utf16() { blk.extend_from_slice(&u.to_le_bytes()); } blk.extend_from_slice(&[0, 0]); } else { blk.extend_from_slice(e.as_bytes()); blk.push(0); } }
            // Environment blocks end with two NUL characters, not two extra bytes.
            if blk.is_empty() { blk.push(0); if w { blk.push(0); } }
            blk.push(0); if w { blk.push(0); } let at = heap_bytes(p, &blk)?; with(p, |s| s.env_blocks.push(at)); Ok(at)
        }
        "FreeEnvironmentStringsA" | "FreeEnvironmentStringsW" => {
            let owned = with(p, |s| match s.env_blocks.iter().position(|&v| v == a[0]) { Some(i) => { s.env_blocks.swap_remove(i); true }, None => false });
            if owned && heap_free(p, a[0]) { Ok(1) } else { fail(p, ERROR_INVALID_PARAMETER, 0) }
        }
        "ExpandEnvironmentStringsA" | "ExpandEnvironmentStringsW" => {
            let src = cstr(p, a[0], w)?; let mut out = String::new(); let mut rest = src.as_str();
            while let Some(i) = rest.find('%') { out.push_str(&rest[..i]); let r = &rest[i + 1..]; match r.find('%') { Some(j) => { let k = &r[..j]; match env_get(p, k) { Some(v) => out.push_str(&v), None => { out.push('%'); out.push_str(k); out.push('%'); } } rest = &r[j + 1..]; } None => { out.push('%'); rest = r; break; } } }
            out.push_str(rest);
            match put_str(p, a[1], a[2] & 0xffff_ffff, &out, w)? { Ok(n) => Ok(n + 1), Err(need) => Ok(need) }
        }
        "GetCurrentProcessId" => Ok(p.pid),
        "GetCurrentThreadId" => Ok(sched::current_tid()),
        "GetProcessIdOfThread" => {
            if a[0] == u64::MAX - 1 { return Ok(p.pid); }
            let valid = with(p, |s| s.events.get(&a[0]).is_some_and(|o| matches!(&*o.lock(), WaitObject::Thread { .. })));
            if valid { Ok(p.pid) } else { fail(p, ERROR_INVALID_HANDLE, 0) }
        },
        "GetThreadId" => { if a[0] == u64::MAX - 1 { return Ok(sched::current_tid()); } let tid = with(p, |s| s.events.get(&a[0]).and_then(|o| match &*o.lock() { WaitObject::Thread { tid, .. } => Some(*tid), _ => None })); match tid { Some(t) => Ok(t), None => fail(p, ERROR_INVALID_HANDLE, 0) } },
        "SetThreadDescription" | "GetThreadDescription" => {
            // HRESULT APIs, not BOOL/LastError APIs. Only own live threads supported.
            let tid = if a[0] == u64::MAX - 1 { Some(sched::current_tid()) } else {
                with(p, |s| s.events.get(&a[0]).and_then(|o| match &*o.lock() {
                    WaitObject::Thread { tid, .. } => Some(*tid), _ => None,
                }))
            };
            let Some(tid) = tid else { return Ok(0x80070006); };
            if a[1] == 0 { return Ok(0x80070057); }
            if name == "SetThreadDescription" {
                let desc = match cstr_w(p, a[1]) { Ok(v) => v, Err(_) => return Ok(0x80070057) };
                if !sched::set_user_task_name(p.pid, tid, desc) { return Ok(0x80070006); }
            } else {
                let Some(desc) = sched::user_task_name(p.pid, tid) else { return Ok(0x80070006); };
                let mut bytes = Vec::new();
                for unit in desc.encode_utf16() { bytes.extend_from_slice(&unit.to_le_bytes()); }
                let ptr = match heap_bytes(p, &bytes) { Ok(v) if v != 0 => v, _ => return Ok(0x8007000e) };
                if put64(p, a[1], ptr).is_err() { heap_free(p, ptr); return Ok(0x80070057); }
            }
            Ok(0)
        }
        "GetPriorityClass" | "SetPriorityClass" => {
            if a[0] != u64::MAX { return fail(p, ERROR_INVALID_HANDLE, 0); }
            if name == "GetPriorityClass" { return Ok(0x20); }
            if a[1] as u32 == 0x20 { Ok(1) } else { fail(p, 50, 0) }
        }
        "GetThreadPriority" | "SetThreadPriority" => {
            let get = name == "GetThreadPriority";
            let error = if get { 0x7fff_ffff } else { 0 };
            let valid = a[0] == u64::MAX - 1 || with(p, |s| s.events.get(&a[0]).is_some_and(|o| match &*o.lock() {
                WaitObject::Thread { tid, .. } => sched::live_thread_owner(*tid) == Some(p.pid), _ => false,
            }));
            if !valid { return fail(p, ERROR_INVALID_HANDLE, error); }
            if get { return Ok(0); }
            if a[1] as u32 == 0 { Ok(1) } else { fail(p, 50, 0) }
        }
        "GetProcessAffinityMask" => {
            if a[0] != u64::MAX { return fail(p, ERROR_INVALID_HANDLE, 0); }
            if a[1] == 0 || a[2] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let mut mask = 0u64;
            for i in 0..crate::arch::percpu::MAX_CPUS.min(64) {
                if crate::arch::percpu::get(i).is_some_and(|c| c.online.load(core::sync::atomic::Ordering::Acquire)) { mask |= 1u64 << i; }
            }
            put64(p, a[1], mask)?; put64(p, a[2], mask)?; Ok(1)
        }
        "SetProcessAffinityMask" | "SetThreadAffinityMask" => {
            let thread = name == "SetThreadAffinityMask";
            let valid = if thread {
                a[0] == u64::MAX - 1 || with(p, |s| s.events.get(&a[0]).is_some_and(|o| match &*o.lock() {
                    WaitObject::Thread { tid, .. } => sched::live_thread_owner(*tid) == Some(p.pid), _ => false,
                }))
            } else { a[0] == u64::MAX };
            if !valid { return fail(p, ERROR_INVALID_HANDLE, 0); }
            let mut mask = 0u64;
            for i in 0..crate::arch::percpu::MAX_CPUS.min(64) {
                if crate::arch::percpu::get(i).is_some_and(|c| c.online.load(core::sync::atomic::Ordering::Acquire)) { mask |= 1u64 << i; }
            }
            if a[1] == 0 || a[1] & !mask != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            // No scheduler pinning yet: only a no-op full-mask request is supported.
            if a[1] != mask { return fail(p, 50, 0); }
            Ok(if thread { mask } else { 1 })
        }
        "GetCurrentProcessorNumber" => Ok(crate::arch::percpu::index() as u64),
        "GetCurrentProcessorNumberEx" => {
            // PROCESSOR_NUMBER: WORD Group, BYTE Number, BYTE Reserved.
            let cpu = crate::arch::percpu::index();
            if a[0] == 0 || cpu >= 64 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            copy_out(p, a[0], &[0, 0, cpu as u8, 0])?;
            Ok(0)
        }
        "GetMaximumProcessorGroupCount" => Ok(1),
        "GetMaximumProcessorCount" => {
            if a[0] as u16 != 0 && a[0] as u16 != 0xffff { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            Ok(crate::arch::percpu::MAX_CPUS.min(64) as u64)
        }

        "GetActiveProcessorGroupCount" => Ok(1),
        "GetActiveProcessorCount" => {
            // HKOS exposes a single processor group, limited to 64 logical CPUs.
            if a[0] as u16 != 0 && a[0] as u16 != 0xffff { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let mut count = 0u64;
            for i in 0..crate::arch::percpu::MAX_CPUS.min(64) {
                if crate::arch::percpu::get(i).is_some_and(|c| c.online.load(core::sync::atomic::Ordering::Acquire)) { count += 1; }
            }
            Ok(count)
        }
        "GetCurrentProcess" => Ok(u64::MAX), "GetCurrentThread" => Ok(u64::MAX - 1),
        "GetProcessId" => if a[0] == u64::MAX { Ok(p.pid) } else { fail(p, ERROR_INVALID_HANDLE, 0) },
        "IsDebuggerPresent" => Ok(0),
        "OutputDebugStringA" | "OutputDebugStringW" => { let s = cstr(p, a[0], w)?; crate::kprintln!("HKOS_WIN_DEBUG pid={} {}", p.pid, s.trim_end()); Ok(0) }
        "GetTickCount" => Ok(crate::time::uptime_ms() & 0xffff_ffff), "GetTickCount64" => Ok(crate::time::uptime_ms()),
        "Sleep" | "SleepEx" => {
            let ms = a[0] & 0xffff_ffff;
            if ms == 0 { sched::yield_now(); } else {
                let deadline = crate::time::uptime_ms().saturating_add(ms);
                loop {
                    let remaining = deadline.saturating_sub(crate::time::uptime_ms());
                    if remaining == 0 { break; }
                    sched::sleep_ms(remaining.min(3_600_000));
                }
            }
            Ok(0)
        }
        "SwitchToThread" => Ok(sched::schedule_switch() as u64),
        "QueryPerformanceFrequency" => { if a[0] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); } if put64(p, a[0], 1_000_000_000).is_err() { return fail(p, ERROR_INVALID_PARAMETER, 0); } Ok(1) }
        "QueryPerformanceCounter" => { if a[0] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); } if put64(p, a[0], crate::time::uptime_ns()).is_err() { return fail(p, ERROR_INVALID_PARAMETER, 0); } Ok(1) }
        "GetSystemTimeAsFileTime" | "GetSystemTimePreciseAsFileTime" => { put64(p, a[0], (now_ms() + 11_644_473_600_000) * 10_000)?; Ok(0) }
        "GetSystemTime" => { let ms = now_ms(); systemtime(p, a[0], ms / 1000, ms % 1000)?; Ok(0) }
        "GetLocalTime" => { let ms = now_ms(); let t = crate::drivers::rtc::local_now(); let local = hkos_kernel::civil_time::unix_seconds(t.year, t.month, t.day, t.hour, t.minute, t.second).unwrap_or(ms / 1000); systemtime(p, a[0], local, ms % 1000)?; Ok(0) }
        "FileTimeToSystemTime" => {
            if a[0] == 0 || a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let ft = get64(p, a[0])?;
            // Shift the calendar by a full Gregorian 400-year cycle for pre-Unix dates.
            let ms = ft / 10_000;
            if ms >= 265_046_774_400_000 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let shifted = ms + 12_622_780_800_000 - 11_644_473_600_000;
            let (y, mo, d, h, mi, sec) = hkos_kernel::civil_time::civil(shifted / 1000);
            let fields = [y - 400, mo as u16, ((ms / 86_400_000 + 1) % 7) as u16, d as u16, h as u16, mi as u16, sec as u16, (ms % 1000) as u16];
            copy_out(p, a[1], &fields.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>())?; Ok(1)
        }
        "SystemTimeToFileTime" => {
            if a[0] == 0 || a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let b = copy_in(p, a[0], 16)?;
            let field = |i: usize| u16::from_le_bytes([b[i * 2], b[i * 2 + 1]]);
            let (y, mo, d, h, mi, sec, ms) = (field(0), field(1), field(3), field(4), field(5), field(6), field(7));
            if !(1601..=9999).contains(&y) || mo > 12 || d > 31 || h > 23 || mi > 59 || sec > 59 || ms > 999 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let shift = if y < 1970 { 400 } else { 0 };
            let Some(t) = hkos_kernel::civil_time::unix_seconds(y + shift, mo as u8, d as u8, h as u8, mi as u8, sec as u8) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
            let ticks = (t + 11_644_473_600 - if shift != 0 { 12_622_780_800 } else { 0 }) * 10_000_000 + ms as u64 * 10_000;
            put64(p, a[1], ticks)?; Ok(1)
        }
        "CompareFileTime" => {
            let x = get64(p, a[0])?; let y = get64(p, a[1])?;
            Ok(if x < y { u32::MAX as u64 } else if x > y { 1 } else { 0 })
        }
        "FileTimeToLocalFileTime" => { let ft = get64(p, a[0])?; put64(p, a[1], ft)?; Ok(1) }
        "GetTimeZoneInformation" => { copy_out(p, a[0], &[0u8; 172])?; Ok(0) } // TIME_ZONE_ID_UNKNOWN, UTC
        "GetProcessHeap" | "HeapCreate" => Ok(1),
        "HeapDestroy" | "HeapValidate" | "HeapSetInformation" => Ok(1),
        "HeapAlloc" => { if a[0] != 1 { return fail(p, ERROR_INVALID_HANDLE, 0); } let r = heap_alloc(p, a[2], a[1] & 8 != 0)?; if r == 0 { return fail(p, ERROR_NOT_ENOUGH_MEMORY, 0); } Ok(r) }
        "HeapFree" => if a[0] != 1 { fail(p, ERROR_INVALID_HANDLE, 0) } else if heap_free(p, a[2]) { Ok(1) } else { fail(p, ERROR_INVALID_PARAMETER, 0) },
        "HeapReAlloc" => { if a[0] != 1 { return fail(p, ERROR_INVALID_HANDLE, 0); } if a[1] & 0x10 != 0 && with(p, |s| s.heap_live.get(&a[2]).is_some_and(|&n| a[3] > n)) { return fail(p, ERROR_NOT_ENOUGH_MEMORY, 0); } if with(p, |s| !s.heap_live.contains_key(&a[2])) { return fail(p, ERROR_INVALID_PARAMETER, 0); } let n = heap_realloc(p, a[2], a[3], a[1] & 8 != 0)?; if n == 0 { fail(p, ERROR_NOT_ENOUGH_MEMORY, 0) } else { Ok(n) } }
        "HeapSize" => if a[0] != 1 { fail(p, ERROR_INVALID_HANDLE, u64::MAX) } else { match with(p, |s| s.heap_live.get(&a[2]).copied()) { Some(n) => Ok(n), None => fail(p, ERROR_INVALID_PARAMETER, u64::MAX) } },
        "LocalAlloc" | "GlobalAlloc" => { let r = heap_alloc(p, a[1], a[0] & 0x40 != 0)?; if r == 0 { fail(p, ERROR_NOT_ENOUGH_MEMORY, 0) } else { Ok(r) } }
        "LocalFree" | "GlobalFree" => if a[0] == 0 || heap_free(p, a[0]) { Ok(0) } else { fail(p, ERROR_INVALID_HANDLE, a[0]) },
        "LocalReAlloc" | "GlobalReAlloc" => { let n = heap_realloc(p, a[0], a[1], a[2] & 0x40 != 0)?; if n == 0 { fail(p, ERROR_NOT_ENOUGH_MEMORY, 0) } else { Ok(n) } }
        "GlobalLock" | "LocalLock" => Ok(a[0]), "GlobalUnlock" | "LocalUnlock" => Ok(1),
        "VirtualAlloc" => {
            // MEM_COMMIT 0x1000 / MEM_RESERVE 0x2000; PAGE_NOACCESS 1, READONLY 2, READWRITE 4, EXECUTE_READ 0x20; RWX refused (W^X).
            let prot = match a[3] { 1 => 0, 2 => PROT_R, 4 => PROT_R | PROT_W, 0x10 | 0x20 => PROT_R | PROT_X, 0x40 | 0x80 => return fail(p, ERROR_ACCESS_DENIED, 0), _ => return fail(p, ERROR_INVALID_PARAMETER, 0) };
            let Some(rounded) = a[1].checked_add(4095) else { return fail(p, ERROR_INVALID_PARAMETER, 0); }; let len = rounded & !4095; if len == 0 || len > 1 << 34 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            if a[0] != 0 && with(p, |s| s.virt.range(..=a[0]).next_back().is_some_and(|(&b, &l)| a[0] >= b && a[0].checked_add(len).is_some_and(|end| end <= b + l))) { p.space.lock().protect(a[0] & !0xfff, len, prot)?; return Ok(a[0]); } // commit inside a reservation
            let mut sp = p.space.lock(); let Some(at) = sp.find_free(len) else { return fail(p, ERROR_NOT_ENOUGH_MEMORY, 0) };
            sp.add_vma(at, len, prot)?; drop(sp); with(p, |s| s.virt.insert(at, len)); Ok(at)
        }
        "VirtualFree" => {
            let Some(len) = with(p, |s| s.virt.get(&a[0]).copied()) else { return fail(p, ERROR_INVALID_PARAMETER, 0) };
            if a[2] != 0x8000 || a[1] != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            if p.space.lock().unmap(a[0], len)? { crate::arch::smp::shootdown(); } with(p, |s| s.virt.remove(&a[0])); Ok(1)
        }
        "VirtualProtect" => {
            let prot = match a[2] { 1 => 0, 2 => PROT_R, 4 => PROT_R | PROT_W, 0x10 | 0x20 => PROT_R | PROT_X, _ => return fail(p, ERROR_ACCESS_DENIED, 0) };
            if a[1] == 0 || a[3] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let Some(len) = a[1].checked_add(a[0] & 0xfff).and_then(|v| v.checked_add(4095)).map(|v| v & !4095) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
            let Some(v) = p.space.lock().find(a[0]) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
            let old = match v.prot { 0 => 1, PROT_R => 2, x if x == (PROT_R | PROT_W) => 4, x if x == (PROT_R | PROT_X) => 0x20, _ => return fail(p, ERROR_INVALID_PARAMETER, 0) };
            put32(p, a[3], old)?;
            p.space.lock().protect(a[0] & !0xfff, len, prot)?; Ok(1)
        }
        "VirtualQuery" => {
            // Report the actual VMA or free interval, not a fabricated writable page.
            let page = a[0] & !0xfff;
            if a[1] == 0 || a[2] < 48 || !crate::mm::is_user_range(page, 4096) { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let allocation = with(p, |s| s.virt.range(..=page).next_back().and_then(|(&base, &len)| if page - base < len { Some(base) } else { None }));
            let (base, end, alloc, prot, state, kind) = {
                let sp = p.space.lock();
                if let Some(v) = sp.find(page) {
                    let prot: u32 = match v.prot { 0 => 1, x if x & PROT_X != 0 => 0x20, x if x & PROT_W != 0 => 4, _ => 2 };
                    (v.start, v.end, allocation.unwrap_or(v.start), prot, 0x1000u32, if v.file.is_some() { 0x40000u32 } else { 0x20000u32 })
                } else {
                    let end = sp.vmas.range(page..).next().map(|(&start, _)| start).unwrap_or(crate::mm::USER_END);
                    (page, end, 0, 0, 0x10000u32, 0)
                }
            };
            let mut b = [0u8; 48];
            b[..8].copy_from_slice(&base.to_le_bytes()); b[8..16].copy_from_slice(&alloc.to_le_bytes());
            b[16..20].copy_from_slice(&prot.to_le_bytes()); b[24..32].copy_from_slice(&(end - base).to_le_bytes());
            b[32..36].copy_from_slice(&state.to_le_bytes()); b[36..40].copy_from_slice(&prot.to_le_bytes()); b[40..44].copy_from_slice(&kind.to_le_bytes());
            copy_out(p, a[1], &b)?; Ok(48)
        }
        "lstrlenA" => Ok(if a[0] == 0 { 0 } else { cstr_bytes(p, a[0], 1 << 20)?.len() as u64 }),
        "lstrlenW" => Ok(if a[0] == 0 { 0 } else { read_units(p, a[0], true, 1 << 20)?.len() as u64 }),
        "lstrcpyA" | "lstrcpyW" => { let s = read_units(p, a[1], w, 1 << 20)?; let mut b: Vec<u8> = if w { s.iter().flat_map(|u| u.to_le_bytes()).collect() } else { s.iter().map(|&u| u as u8).collect() }; b.extend_from_slice(if w { &[0, 0] } else { &[0] }); copy_out(p, a[0], &b)?; Ok(a[0]) }
        "lstrcmpA" | "lstrcmpW" | "lstrcmpiA" | "lstrcmpiW" => {
            let (x, y) = (cstr(p, a[0], w)?, cstr(p, a[1], w)?); let ci = name.contains('i');
            let o = if ci { x.to_lowercase().cmp(&y.to_lowercase()) } else { x.cmp(&y) }; Ok(match o { core::cmp::Ordering::Less => u64::MAX, core::cmp::Ordering::Equal => 0, _ => 1 })
        }
        "MultiByteToWideChar" => { // (cp, flags, src, srclen, dst, dstlen) - ACP and UTF-8 are both UTF-8 on HKOS
            let (src, n) = (a[2], a[3] as u32 as i32); let dst = arg(p, f, 4)?; let cap = arg(p, f, 5)? as u32 as i32;
            if !matches!(a[0], 0 | 65001) || a[1] & !8 != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            if src == 0 || n == 0 || n < -1 || n > 1 << 20 || cap < 0 || (cap > 0 && dst == 0) { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let bytes = if n == -1 { let mut b = cstr_bytes(p, src, 1 << 20)?; b.push(0); b } else { copy_in(p, src, n as u64)? };
            if a[1] & 8 != 0 && core::str::from_utf8(&bytes).is_err() { return fail(p, 1113, 0); }
            let u: Vec<u16> = String::from_utf8_lossy(&bytes).encode_utf16().collect();
            if cap == 0 { return Ok(u.len() as u64); } if (cap as usize) < u.len() { return fail(p, ERROR_INSUFFICIENT_BUFFER, 0); }
            copy_out(p, dst, &u.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>())?; Ok(u.len() as u64)
        }
        "WideCharToMultiByte" => { // (cp, flags, src, srclen, dst, dstlen, default, used)
            let (src, n) = (a[2], a[3] as u32 as i32); let dst = arg(p, f, 4)?; let cap = arg(p, f, 5)? as u32 as i32;
            if !matches!(a[0], 0 | 65001) || a[1] & !0x80 != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            if src == 0 || n == 0 || n < -1 || n > 1 << 19 || cap < 0 || (cap > 0 && dst == 0) { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            if a[0] == 65001 && (arg(p, f, 6)? != 0 || arg(p, f, 7)? != 0) { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let u = if n == -1 { let mut v = read_units(p, src, true, 1 << 19)?; v.push(0); v } else { let raw = copy_in(p, src, n as u64 * 2)?; raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect() };
            if a[1] & 0x80 != 0 && core::char::decode_utf16(u.iter().copied()).any(|c| c.is_err()) { return fail(p, 1113, 0); }
            let s = String::from_utf16_lossy(&u); let b = s.as_bytes();
            put32(p, arg(p, f, 7)?, 0)?;
            if cap == 0 { return Ok(b.len() as u64); } if (cap as usize) < b.len() { return fail(p, ERROR_INSUFFICIENT_BUFFER, 0); }
            copy_out(p, dst, b)?; Ok(b.len() as u64)
        }
        "GetCPInfo" => { let mut b = [0u8; 20]; b[0] = 4; b[4] = b'?'; copy_out(p, a[1], &b)?; Ok(1) } // MaxCharSize 4 (UTF-8)
        "IsValidCodePage" => Ok(matches!(a[0], 65001 | 437 | 1252 | 20127) as u64),
        "GetConsoleMode" => {
            let Some(fd) = h2fd(a[0]) else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            if !matches!(p.handles.lock().get(fd, 0), Ok(h) if matches!(h.obj, Object::Console)) { return fail(p, ERROR_INVALID_HANDLE, 0); }
            if a[1] == 0 { return fail(p, 87, 0); }
            if put32(p, a[1], 3).is_err() { return fail(p, 998, 0); }
            Ok(1)
        }
        "SetConsoleMode" => {
            let Some(fd) = h2fd(a[0]) else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            if !matches!(p.handles.lock().get(fd, 0), Ok(h) if matches!(h.obj, Object::Console)) { return fail(p, ERROR_INVALID_HANDLE, 0); }
            // Only the existing fixed console mode is implemented.
            if a[1] as u32 != 3 { return fail(p, 50, 0); }
            Ok(1)
        }
        "SetConsoleOutputCP" | "SetConsoleCP" => {
            if a[0] as u32 != 65001 { return fail(p, 50, 0); }
            Ok(1)
        }
        "FlushFileBuffers" => {
            let Some(fd) = h2fd(a[0]) else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            let handle = p.handles.lock().get(fd, RIGHT_WRITE);
            match handle { Ok(h) if matches!(h.obj, Object::File(_)) => fail(p, 50, 0), _ => fail(p, ERROR_INVALID_HANDLE, 0) }
        }
        "SetConsoleTitleA" | "SetConsoleTitleW" | "SetConsoleCtrlHandler" | "AllocConsole" | "FreeConsole" | "AttachConsole" | "FlushConsoleInputBuffer" | "SetConsoleTextAttribute" | "SetHandleInformation" => Ok(1),
        "GetConsoleOutputCP" | "GetConsoleCP" | "GetACP" | "GetOEMCP" => Ok(65001),
        "GetConsoleWindow" => Ok(0),
        "GetConsoleScreenBufferInfo" => {
            // size 80x25, cursor 0,0, attributes 7, window 0,0-79,24, max 80x25
            let v: [u16; 11] = [80, 25, 0, 0, 7, 0, 0, 79, 24, 80, 25]; copy_out(p, a[1], &v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>())?; Ok(1)
        }
        "GetNumberOfConsoleInputEvents" => { put32(p, a[1], if crate::console::has_input() { 1 } else { 0 })?; Ok(1) }
        "GetStartupInfoA" | "GetStartupInfoW" => {
            // STARTUPINFOA/W have identical x64 layout. Keep the launch snapshot separate
            // from mutable GetStdHandle/SetStdHandle state.
            let mut b = [0u8; 104];
            b[0..4].copy_from_slice(&104u32.to_le_bytes());
            b[60..64].copy_from_slice(&0x100u32.to_le_bytes()); // STARTF_USESTDHANDLES
            let handles = with(p, |s| s.startup_handles);
            for (i, h) in handles.iter().enumerate() {
                b[80 + i * 8..88 + i * 8].copy_from_slice(&h.to_le_bytes());
            }
            copy_out(p, a[0], &b)?; Ok(0)
        }
        "GetVersion" => Ok((19045u64 << 16) | 10), // 10.0 build 19045 API level
        "GetVersionExA" | "GetVersionExW" => {
            let size = get32(p, a[0])? as usize; let mut b = vec![0u8; size.clamp(20, 284)];
            b[0..4].copy_from_slice(&(size as u32).to_le_bytes()); b[4..8].copy_from_slice(&10u32.to_le_bytes()); b[12..16].copy_from_slice(&19045u32.to_le_bytes()); b[16..20].copy_from_slice(&2u32.to_le_bytes());
            copy_out(p, a[0], &b)?; Ok(1)
        }
        "GetSystemInfo" | "GetNativeSystemInfo" => {
            let mut b = [0u8; 48]; b[0..2].copy_from_slice(&9u16.to_le_bytes()); b[4..8].copy_from_slice(&4096u32.to_le_bytes());
            b[8..16].copy_from_slice(&0x10000u64.to_le_bytes()); b[16..24].copy_from_slice(&(vmm::USER_STACK_TOP - 1).to_le_bytes());
            let mut mask = 0u64;
            for i in 0..crate::arch::percpu::MAX_CPUS.min(64) {
                if crate::arch::percpu::get(i).is_some_and(|c| c.online.load(core::sync::atomic::Ordering::Acquire)) { mask |= 1u64 << i; }
            }
            let n = mask.count_ones(); b[24..32].copy_from_slice(&mask.to_le_bytes()); b[32..36].copy_from_slice(&n.to_le_bytes());
            b[36..40].copy_from_slice(&8664u32.to_le_bytes()); b[40..44].copy_from_slice(&0x10000u32.to_le_bytes()); b[44..46].copy_from_slice(&6u16.to_le_bytes());
            copy_out(p, a[0], &b)?; Ok(0)
        }
        "IsProcessorFeaturePresent" => Ok(matches!(a[0], 6 | 7 | 10 | 13) as u64), // SSE, 3DNow-free x64 baseline: XMMI, XMMI64, SSE3 reported
        "GetComputerNameA" | "GetComputerNameW" => { let cap = get32(p, a[1])? as u64; match put_str(p, a[0], cap, "HKOS", w)? { Ok(n) => { put32(p, a[1], n as u32)?; Ok(1) } Err(need) => { put32(p, a[1], need as u32)?; fail(p, 111, 0) } } }
        "GetUserNameA" | "GetUserNameW" => { let cap = get32(p, a[1])? as u64; let u = String::from(if p.uid == 0 { "root" } else { "user" }); match put_str(p, a[0], cap, &u, w)? { Ok(n) => { put32(p, a[1], n as u32 + 1)?; Ok(1) } Err(need) => { put32(p, a[1], need as u32)?; fail(p, ERROR_INSUFFICIENT_BUFFER, 0) } } }
        // Process-local recursive critical sections. Never sleep while holding the state lock.
        "InitializeCriticalSection" | "InitializeCriticalSectionAndSpinCount" | "InitializeCriticalSectionEx" => {
            if a[0] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            copy_out(p, a[0], &[0u8; 40])?;
            with(p, |s| { s.critical_sections.remove(&a[0]); });
            Ok(1)
        }
        "EnterCriticalSection" | "TryEnterCriticalSection" => {
            if a[0] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let tid = sched::current_tid();
            loop {
                let acquired = with(p, |s| {
                    let entry = s.critical_sections.entry(a[0]).or_insert((tid, 0));
                    if entry.0 != tid { return false; }
                    if entry.1 == u32::MAX { return false; }
                    entry.1 += 1;
                    true
                });
                if acquired { return Ok(1); }
                if name == "TryEnterCriticalSection" { return Ok(0); }
                sched::sleep_ms(1);
            }
        }
        "LeaveCriticalSection" => {
            let tid = sched::current_tid();
            let valid = with(p, |s| {
                match s.critical_sections.get_mut(&a[0]) {
                    Some((owner, depth)) if *owner == tid && *depth > 0 => {
                        *depth -= 1;
                        if *depth == 0 { s.critical_sections.remove(&a[0]); }
                        true
                    }
                    _ => false,
                }
            });
            if valid { Ok(0) } else { fail(p, ERROR_INVALID_PARAMETER, 0) }
        }
        "DeleteCriticalSection" => { with(p, |s| { s.critical_sections.remove(&a[0]); }); Ok(0) }
        "InitializeSRWLock" => {
            if a[0] == 0 || a[0] & 7 != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            copy_out(p, a[0], &[0u8; 8])?;
            with(p, |s| { s.srw.remove(&a[0]); }); Ok(0)
        }
        "AcquireSRWLockExclusive" | "AcquireSRWLockShared" | "TryAcquireSRWLockExclusive" | "TryAcquireSRWLockShared" => {
            if a[0] == 0 || a[0] & 7 != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            get64(p, a[0])?;
            let tid = sched::current_tid();
            let shared = matches!(name, "AcquireSRWLockShared" | "TryAcquireSRWLockShared");
            let nonblocking = matches!(name, "TryAcquireSRWLockExclusive" | "TryAcquireSRWLockShared");
            loop {
                let acquired = with(p, |s| {
                    let (writer, readers) = s.srw.entry(a[0]).or_insert_with(|| (None, BTreeMap::new()));
                    if writer.is_some() { return false; }
                    if shared {
                        let depth = readers.entry(tid).or_insert(0);
                        if *depth == u32::MAX { return false; }
                        *depth += 1;
                    } else {
                        if !readers.is_empty() { return false; }
                        *writer = Some(tid);
                    }
                    true
                });
                if acquired { return Ok(if nonblocking { 1 } else { 0 }); }
                if nonblocking { return Ok(0); }
                sched::sleep_ms(1);
            }
        }
        "ReleaseSRWLockExclusive" | "ReleaseSRWLockShared" => {
            let tid = sched::current_tid();
            let valid = with(p, |s| {
                let Some((writer, readers)) = s.srw.get_mut(&a[0]) else { return false; };
                if name == "ReleaseSRWLockExclusive" {
                    if *writer != Some(tid) { return false; }
                    *writer = None;
                } else {
                    let Some(depth) = readers.get_mut(&tid) else { return false; };
                    *depth -= 1;
                    if *depth == 0 { readers.remove(&tid); }
                }
                if writer.is_none() && readers.is_empty() { s.srw.remove(&a[0]); }
                true
            });
            if valid { Ok(0) } else { fail(p, ERROR_INVALID_PARAMETER, 0) }
        }
        "InitializeConditionVariable" => {
            if a[0] == 0 || a[0] & 7 != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            copy_out(p, a[0], &[0u8; 8])?; Ok(0)
        }
        "WakeAllConditionVariable" | "WakeConditionVariable" => {
            if a[0] == 0 || a[0] & 7 != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            get64(p, a[0])?;
            with(p, |s| { for (&(addr, _), ready) in s.cv_waiters.iter_mut() {
                if addr == a[0] && !*ready { *ready = true; if name == "WakeConditionVariable" { break; } }
            }}); Ok(0)
        }
        "SleepConditionVariableCS" | "SleepConditionVariableSRW" => {
            if a[0] == 0 || a[0] & 7 != 0 || a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            get64(p, a[0])?; get64(p, a[1])?;
            let tid = sched::current_tid(); let key = (a[0], tid);
            let srw = name == "SleepConditionVariableSRW";
            if srw && (a[1] & 7 != 0 || a[3] & !1 != 0) { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let shared = srw && a[3] == 1;
            let registered = with(p, |s| {
                if s.cv_waiters.contains_key(&key) { return false; }
                if srw {
                    let Some((writer, readers)) = s.srw.get_mut(&a[1]) else { return false; };
                    if shared {
                        if readers.get(&tid) != Some(&1) { return false; }
                        readers.remove(&tid);
                    } else {
                        if *writer != Some(tid) { return false; }
                        *writer = None;
                    }
                    if writer.is_none() && readers.is_empty() { s.srw.remove(&a[1]); }
                } else {
                    if s.critical_sections.get(&a[1]) != Some(&(tid, 1)) { return false; }
                    s.critical_sections.remove(&a[1]);
                }
                s.cv_waiters.insert(key, false); true
            });
            if !registered { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let ms = a[2] as u32;
            let deadline = crate::time::uptime_ms().saturating_add(ms as u64);
            let signaled = loop {
                let result = with(p, |s| {
                    let ready = s.cv_waiters.get(&key).copied().unwrap_or(false);
                    if ready || (ms != u32::MAX && crate::time::uptime_ms() >= deadline) {
                        s.cv_waiters.remove(&key); Some(ready)
                    } else { None }
                });
                if let Some(v) = result { break v; }
                sched::sleep_ms(1);
            };
            loop {
                let acquired = with(p, |s| {
                    if srw {
                        let (writer, readers) = s.srw.entry(a[1]).or_insert_with(|| (None, BTreeMap::new()));
                        if writer.is_some() { return false; }
                        if shared { readers.insert(tid, 1); }
                        else { if !readers.is_empty() { return false; } *writer = Some(tid); }
                    } else {
                        if s.critical_sections.contains_key(&a[1]) { return false; }
                        s.critical_sections.insert(a[1], (tid, 1));
                    }
                    true
                });
                if acquired { break; } sched::sleep_ms(1);
            }
            if signaled { Ok(1) } else { fail(p, 1460, 0) }
        }
        "InitOnceBeginInitialize" => { let done = get64(p, a[0])? != 0; put32(p, a[2], if done { 0 } else { 1 })?; Ok(1) }
        "InitOnceComplete" => { put64(p, a[0], 1)?; Ok(1) }
        "FlsAlloc" if a[0] != 0 => fail(p, 120, 0xffff_ffff),
        "TlsAlloc" | "FlsAlloc" => {
            let index = with(p, |s| { let slots = if name == "TlsAlloc" { &mut s.tls } else { &mut s.fls }; let limit = if name == "TlsAlloc" { 1088 } else { 128 }; if let Some(i) = slots.iter().position(|x| x.is_none()) { slots[i] = Some(BTreeMap::new()); Some(i as u64) } else if slots.len() < limit { slots.push(Some(BTreeMap::new())); Some(slots.len() as u64 - 1) } else { None } });
            match index { Some(i) => Ok(i), None => fail(p, ERROR_NOT_ENOUGH_MEMORY, 0xffff_ffff) }
        }
        "TlsFree" | "FlsFree" => { let valid = with(p, |s| { let slots = if name == "TlsFree" { &mut s.tls } else { &mut s.fls }; match slots.get_mut(a[0] as u32 as usize) { Some(x @ Some(_)) => { *x = None; true } _ => false } }); if valid { Ok(1) } else { fail(p, ERROR_INVALID_PARAMETER, 0) } }
        "TlsGetValue" | "FlsGetValue" => { let tid = sched::current_tid(); let v = with(p, |s| { let slots = if name == "TlsGetValue" { &s.tls } else { &s.fls }; slots.get(a[0] as u32 as usize).and_then(|slot| slot.as_ref()).map(|values| values.get(&tid).copied().unwrap_or(0)) }); match v { Some(v) => ok_clear(p, v), None => fail(p, ERROR_INVALID_PARAMETER, 0) } }
        "TlsSetValue" | "FlsSetValue" => { let tid = sched::current_tid(); let valid = with(p, |s| { let slots = if name == "TlsSetValue" { &mut s.tls } else { &mut s.fls }; match slots.get_mut(a[0] as u32 as usize) { Some(Some(values)) => { if a[1] == 0 { values.remove(&tid); } else { values.insert(tid, a[1]); } true } _ => false } }); if valid { Ok(1) } else { fail(p, ERROR_INVALID_PARAMETER, 0) } }
        "SetUnhandledExceptionFilter" => Ok(with(p, |s| core::mem::replace(&mut s.unhandled_filter, a[0]))),
        "UnhandledExceptionFilter" => Ok(0),
        "RaiseException" => stop(p.clone(), &format!("it raised Windows exception {:#x} (structured exceptions are not supported yet)", a[0] as u32)),
        "SetErrorMode" | "GetErrorMode" => Ok(0),
        "SetThreadErrorMode" => { put32(p, a[1], 0)?; Ok(1) }
        "Beep" => Ok(1),
        "CreateEventA" | "CreateEventW" => {
            // Named events and custom security descriptors require a shared object namespace.
            if a[0] != 0 || a[3] != 0 { return fail(p, 120, 0); }
            let handle = with(p, |s| {
                if s.events.len() + s.pending_threads >= 256 { return None; }
                let h = s.next_event;
                s.next_event = h.checked_add(4).filter(|v| *v < 0x20000000)?;
                s.events.insert(h, Arc::new(crate::sync::SpinLock::new(WaitObject::Event { manual: a[1] as u32 != 0, signaled: a[2] as u32 != 0 })));
                Some(h)
            });
            match handle { Some(h) => { sched::set_win_last_error(0); Ok(h) }, None => fail(p, ERROR_NOT_ENOUGH_MEMORY, 0) }
        }
        "SetEvent" | "ResetEvent" => {
            if with(p, |s| { if let Some(e) = s.events.get(&a[0]) { if let WaitObject::Event { signaled, .. } = &mut *e.lock() { *signaled = name == "SetEvent"; return true; } } false }) { Ok(1) }
            else { fail(p, ERROR_INVALID_HANDLE, 0) }
        }
        "CreateSemaphoreA" | "CreateSemaphoreW" => {
            if a[0] != 0 || a[3] != 0 { return fail(p, 120, 0); }
            let initial = a[1] as i32; let max = a[2] as i32;
            if initial < 0 || max <= 0 || initial > max { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let handle = with(p, |s| {
                if s.events.len() + s.pending_threads >= 256 { return None; }
                let h = s.next_event;
                s.next_event = h.checked_add(4).filter(|v| *v < 0x20000000)?;
                s.events.insert(h, Arc::new(crate::sync::SpinLock::new(WaitObject::Semaphore { count: initial as u32, max: max as u32 })));
                Some(h)
            });
            match handle { Some(h) => ok_clear(p, h), None => fail(p, ERROR_NOT_ENOUGH_MEMORY, 0) }
        }
        "ReleaseSemaphore" => {
            let release = a[1] as i32;
            if release <= 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let object = with(p, |s| s.events.get(&a[0]).cloned());
            let Some(object) = object else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            let mut object = object.lock();
            let WaitObject::Semaphore { count, max } = &mut *object else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            let Some(next) = count.checked_add(release as u32).filter(|n| *n <= *max) else { return fail(p, 298, 0); };
            put32(p, a[2], *count)?;
            *count = next;
            Ok(1)
        }
        "CreateMutexA" | "CreateMutexW" => {
            if a[0] != 0 || a[2] != 0 { return fail(p, 120, 0); }
            let initial = a[1] as u32 != 0;
            let tid = sched::current_tid();
            let handle = with(p, |s| {
                if s.events.len() + s.pending_threads >= 256 { return None; }
                let h = s.next_event;
                s.next_event = h.checked_add(4).filter(|v| *v < 0x20000000)?;
                s.events.insert(h, Arc::new(crate::sync::SpinLock::new(WaitObject::Mutex { owner: if initial { Some(tid) } else { None }, depth: if initial { 1 } else { 0 }, abandoned: false })));
                Some(h)
            });
            match handle { Some(h) => ok_clear(p, h), None => fail(p, ERROR_NOT_ENOUGH_MEMORY, 0) }
        }
        "ReleaseMutex" => {
            let tid = sched::current_tid();
            let object = with(p, |s| s.events.get(&a[0]).cloned());
            let Some(object) = object else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            let mut object = object.lock();
            let WaitObject::Mutex { owner, depth, .. } = &mut *object else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            if *owner != Some(tid) || *depth == 0 { return fail(p, 288, 0); }
            *depth -= 1;
            if *depth == 0 { *owner = None; }
            Ok(1)
        }
        "WaitForMultipleObjects" | "WaitForMultipleObjectsEx" => {
            let count = a[0] as u32 as usize;
            if count == 0 || count > 64 || a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0xffff_ffff); }
            if name == "WaitForMultipleObjectsEx" && arg(p, f, 4)? as u32 != 0 { return fail(p, 120, 0xffff_ffff); }
            let raw = match copy_in(p, a[1], (count * 8) as u64) { Ok(b) => b, Err(_) => return fail(p, 998, 0xffff_ffff) };
            let handles: Vec<u64> = raw.chunks_exact(8).map(|b| u64::from_le_bytes(b.try_into().unwrap())).collect();
            let all = a[2] as u32 != 0;
            let ms = a[3] as u32;
            let tid = sched::current_tid();
            let deadline = crate::time::uptime_ms().saturating_add(ms as u64);
            loop {
                // Serialize multi-object acquisition with single-object waits and cleanup.
                // Reject aliases as well as duplicate handles to avoid locking an object twice.
                let result = with(p, |s| -> Result<Option<u64>, u32> {
                    let mut objects = Vec::with_capacity(count);
                    for h in &handles {
                        let object = s.events.get(h).ok_or(ERROR_INVALID_HANDLE)?;
                        if objects.iter().any(|other| Arc::ptr_eq(other, object)) { return Err(ERROR_INVALID_PARAMETER); }
                        objects.push(object.clone());
                    }
                    let mut guards: Vec<_> = objects.iter().map(|o| o.lock()).collect();
                    let available = |o: &WaitObject| match o {
                        WaitObject::Thread { code, .. } => code.is_some(),
                        WaitObject::Event { signaled, .. } => *signaled,
                        WaitObject::Semaphore { count, .. } => *count != 0,
                        WaitObject::Mutex { owner, .. } => owner.is_none() || *owner == Some(tid),
                    };
                    let selected: Vec<usize> = if all {
                        if !guards.iter().all(|g| available(&**g)) { return Ok(None); }
                        (0..count).collect()
                    } else {
                        match guards.iter().position(|g| available(&**g)) { Some(i) => vec![i], None => return Ok(None) }
                    };
                    for &i in &selected {
                        if matches!(&*guards[i], WaitObject::Mutex { owner, depth, .. } if *owner == Some(tid) && *depth == u32::MAX) { return Err(ERROR_NOT_ENOUGH_MEMORY); }
                    }
                    let mut abandoned_index = None;
                    for &i in &selected {
                        match &mut *guards[i] {
                            WaitObject::Thread { .. } => {},
                            WaitObject::Event { manual, signaled } => { if !*manual { *signaled = false; } },
                            WaitObject::Semaphore { count, .. } => *count -= 1,
                            WaitObject::Mutex { owner, depth, abandoned } => {
                                if *owner == Some(tid) { *depth += 1; }
                                else { *owner = Some(tid); *depth = 1; if *abandoned { abandoned_index.get_or_insert(i); } *abandoned = false; }
                            }
                        }
                    }
                    Ok(Some(if let Some(i) = abandoned_index { 0x80 + i as u64 } else if all { 0 } else { selected[0] as u64 }))
                });
                match result { Err(e) => return fail(p, e, 0xffff_ffff), Ok(Some(v)) => return Ok(v), Ok(None) => {} }
                let remaining = deadline.saturating_sub(crate::time::uptime_ms());
                if ms != u32::MAX && remaining == 0 { return Ok(0x102); }
                sched::sleep_ms(if ms == u32::MAX { 10 } else { remaining.min(10) });
            }
        }
        "WaitForSingleObject" | "WaitForSingleObjectEx" => {
            if (0x10000000..0x20000000).contains(&a[0]) {
                if name == "WaitForSingleObjectEx" && a[2] as u32 != 0 { return fail(p, 120, 0xffff_ffff); }
                let ms = a[1] as u32;
                let deadline = crate::time::uptime_ms().saturating_add(ms as u64);
                let tid = sched::current_tid();
                loop {
                    let ready = with(p, |s| s.events.get(&a[0]).map(|e| {
                        let mut e = e.lock();
                        match &mut *e {
                            WaitObject::Thread { code, .. } => code.map(|_| 0),
                            WaitObject::Event { manual, signaled } => { if *signaled { if !*manual { *signaled = false; } Some(0) } else { None } },
                            WaitObject::Semaphore { count, .. } => { if *count == 0 { None } else { *count -= 1; Some(0) } },
                            WaitObject::Mutex { owner, depth, abandoned } => {
                                if *owner == Some(tid) { if let Some(next) = depth.checked_add(1) { *depth = next; Some(0) } else { Some(0xffff_ffff) } }
                                else if owner.is_none() { *owner = Some(tid); *depth = 1; let result = if *abandoned { 0x80 } else { 0 }; *abandoned = false; Some(result) }
                                else { None }
                            }
                        }
                    }));
                    match ready { None => return fail(p, ERROR_INVALID_HANDLE, 0xffff_ffff), Some(Some(0xffff_ffff)) => return fail(p, ERROR_NOT_ENOUGH_MEMORY, 0xffff_ffff), Some(Some(result)) => return Ok(result), Some(None) => {} }
                    let remaining = deadline.saturating_sub(crate::time::uptime_ms());
                    if ms != u32::MAX && remaining == 0 { return Ok(0x102); }
                    sched::sleep_ms(if ms == u32::MAX { 10 } else { remaining.min(10) });
                }
            }

            if a[0] != u64::MAX - 1 && a[0] != u64::MAX { return fail(p, ERROR_INVALID_HANDLE, 0xffff_ffff); }
            let ms = a[1] as u32;
            if name == "WaitForSingleObjectEx" && a[2] as u32 != 0 { return fail(p, 120, 0xffff_ffff); }
            if ms == 0 { return Ok(0x102); }
            // A live caller cannot observe its own termination. Finite non-alertable
            // waits on its own pseudo-handles therefore expire, without busy polling.
            if ms == u32::MAX || (name == "WaitForSingleObjectEx" && a[2] as u32 != 0) {
                return fail(p, 120, 0xffff_ffff);
            }
            let deadline = crate::time::uptime_ms().saturating_add(ms as u64);
            loop {
                let remaining = deadline.saturating_sub(crate::time::uptime_ms());
                if remaining == 0 { break; }
                sched::sleep_ms(remaining.min(1000));
            }
            Ok(0x102)
        }, // own process/thread: timeout; others: WAIT_FAILED
        "GetExitCodeThread" => {
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let code = if a[0] == u64::MAX - 1 { Some(259) } else { with(p, |s| s.events.get(&a[0]).and_then(|o| match &*o.lock() { WaitObject::Thread { code, .. } => Some(code.unwrap_or(259)), _ => None })) };
            let Some(code) = code else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            if put32(p, a[1], code).is_err() { return fail(p, ERROR_INVALID_PARAMETER, 0); } Ok(1)
        }
        "GetExitCodeProcess" => {
            if a[0] != u64::MAX { return fail(p, ERROR_INVALID_HANDLE, 0); }
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            if put32(p, a[1], 259).is_err() { return fail(p, ERROR_INVALID_PARAMETER, 0); } Ok(1)
        } // STILL_ACTIVE (only the own process is reachable)
        "FormatMessageA" | "FormatMessageW" => { // FORMAT_MESSAGE_FROM_SYSTEM with a caller buffer: short English text
            let code = a[2] as u32; let msg = match code { 0 => "The operation completed successfully.", 2 => "The system cannot find the file specified.", 3 => "The system cannot find the path specified.", 5 => "Access is denied.", 6 => "The handle is invalid.", 8 => "Not enough memory resources are available to process this command.", 87 => "The parameter is incorrect.", _ => "Unknown error." };
            let text = format!("{}\r\n", msg); let flags = a[0] as u32; let (buf, cap) = (arg(p, f, 4)?, arg(p, f, 5)? as u32 as u64);
            if flags & 0x100 != 0 { let b: Vec<u8> = if w { text.encode_utf16().flat_map(|u| u.to_le_bytes()).collect() } else { text.as_bytes().to_vec() }; let at = heap_bytes(p, &b)?; put64(p, buf, at)?; return Ok(text.len() as u64); }
            match put_str(p, buf, cap, &text, w)? { Ok(n) => Ok(n), Err(_) => fail(p, ERROR_INSUFFICIENT_BUFFER, 0) }
        }
        "GetUserDefaultLCID" | "GetThreadLocale" | "GetSystemDefaultLCID" | "GetUserDefaultLangID" | "GetSystemDefaultLangID" | "GetUserDefaultUILanguage" => Ok(0x409),
        "EncodePointer" | "DecodePointer" => Ok(a[0]),
        "InitializeSListHead" => { copy_out(p, a[0], &[0u8; 16])?; Ok(0) }
        "CreateThread" => {
            if with(p, |s| s.loader_busy) { return fail(p, 170, 0); }
            let flags = arg(p, f, 4)? as u32; let out = arg(p, f, 5)?;
            if a[0] != 0 || flags != 0 { return fail(p, 120, 0); }
            if a[1] > 16 * 1024 * 1024 || a[2] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let size = (a[1].max(1024 * 1024) + 4095) & !4095;
            // Reject invalid entry points before consuming a creation slot.
            let executable = { let space = p.space.lock(); space.vmas.range(..=a[2]).next_back().is_some_and(|(_,v)| a[2] < v.end && v.prot & PROT_X != 0) };
            if !executable { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let (peb, ret, handle) = match with(p, |s| {
                if s.thread_creations >= 128 || s.events.len() + s.pending_threads >= 256 { return None; }
                let h = s.next_event; s.next_event = h.checked_add(4).filter(|v| *v < 0x20000000)?;
                s.thread_creations += 1; s.pending_threads += 1;
                Some((s.teb + 4096, s.tbase + s.cap as u64 * 16, h))
            }) { Some(v) => v, None => return fail(p, ERROR_NOT_ENOUGH_MEMORY, 0) };
            // Reserve separate stack and TEB. Keep mappings until process teardown to avoid
            // reclaiming a stack still in use by the scheduler on another CPU.
            let allocation = (|| -> Result<(u64,u64), i64> {
                let mut space = p.space.lock();
                if !space.vmas.range(..=a[2]).next_back().is_some_and(|(_,v)| a[2] < v.end && v.prot & PROT_X != 0) { return Err(-22); }
                let base = space.find_free(size + 8192).ok_or(ENOMEM)?;
                let teb = base + size + 4096;
                space.add_vma(base, size, PROT_R | PROT_W)?;
                space.add_vma(teb, 4096, PROT_R | PROT_W)?;
                let top = base + size; let rsp = top - 0x48;
                let mut tib = [0u8; 0x68];
                tib[..8].copy_from_slice(&u64::MAX.to_le_bytes());
                tib[8..16].copy_from_slice(&top.to_le_bytes()); tib[16..24].copy_from_slice(&base.to_le_bytes());
                tib[0x30..0x38].copy_from_slice(&teb.to_le_bytes()); tib[0x60..0x68].copy_from_slice(&peb.to_le_bytes());
                if !space.copy_out(teb, &tib) || !space.copy_out(rsp, &ret.to_le_bytes()) { return Err(ENOMEM); }
                Ok((teb,rsp))
            })();
            let (teb,rsp) = match allocation { Ok(v) => v, Err(e) => { with(p, |s| s.pending_threads -= 1); return fail(p, if e == -22 { ERROR_INVALID_PARAMETER } else { ERROR_NOT_ENOUGH_MEMORY }, 0); } };
            let mut frame = sched::user_frame(a[2], rsp, 0, 0); frame.rcx = a[3];
            match process::add_windows_thread_with(p, frame, teb, |tid| {
                if out != 0 { put32(p, out, tid as u32)?; }
                with(p, |s| { let object = Arc::new(crate::sync::SpinLock::new(WaitObject::Thread { tid, code: None })); s.pending_threads -= 1; s.events.insert(handle, object.clone()); s.worker_threads.insert(tid, object); });
                Ok(())
            }) { Ok(_) => Ok(handle), Err(_) => { with(p, |s| s.pending_threads -= 1); fail(p, ERROR_NOT_ENOUGH_MEMORY, 0) } }
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

fn unimplemented(p: Arc<Process>, dll: &str, name: &str) -> Result<u64, i64> {
    crate::kprintln!("HKOS_WIN_UNIMPLEMENTED pid={} {}!{}", p.pid, dll, name);
    let msg = format!("This Windows program needs {}!{}, which HKOS does not provide yet.\n", dll, name);
    let _ = crate::linux::write_fd(&p, 2, msg.as_bytes());
    crate::win_user::gone(p.pid);
    crate::syscall::kill_siblings_and_exit(p, 0xC000_0139u32 as i64) // STATUS_ENTRYPOINT_NOT_FOUND
}
