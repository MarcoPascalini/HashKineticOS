// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
//! hkos_rt: the native HKOS user runtime (syscalls, I/O, heap, threads, sync).
extern crate alloc;
pub mod tls;
pub mod appdeps;
pub mod nettools;
pub mod pgp;
pub mod hkkeys;
pub mod debx;
#[path = "../../kernel/src/pure/debpkg.rs"] pub mod debpkg;
#[path = "../../kernel/src/pure/hkpkg.rs"] pub mod hkpkg;
#[path = "../../kernel/src/pure/hkdb.rs"] pub mod hkdb;
#[path = "../../kernel/src/pure/programs.rs"] pub mod programs;
// Protocol helpers shared with the kernel (pure, host-tested there).
#[path = "../../kernel/src/pure/net.rs"] pub mod net;
#[path = "../../kernel/src/pure/net6.rs"] pub mod net6;
#[path = "../../kernel/src/pure/netcfg.rs"] pub mod netcfg;
pub use net6::Addr as IpAddr;
pub use alloc::{boxed::Box, format, string::String, string::ToString, vec, vec::Vec};
use core::arch::asm;
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicU32, Ordering};

pub mod nr {
    pub const EXIT: u64 = 0; pub const WRITE: u64 = 1; pub const READ: u64 = 2; pub const YIELD: u64 = 3; pub const GETPID: u64 = 4;
    pub const SLEEP_MS: u64 = 5; pub const MMAP: u64 = 6; pub const MUNMAP: u64 = 7; pub const OPEN: u64 = 8; pub const CLOSE: u64 = 9;
    pub const SPAWN: u64 = 10; pub const WAIT: u64 = 11; pub const FUTEX_WAIT: u64 = 12; pub const FUTEX_WAKE: u64 = 13;
    pub const CHANNEL_CREATE: u64 = 14; pub const CHANNEL_SEND: u64 = 15; pub const CHANNEL_RECV: u64 = 16; pub const CLOCK_MS: u64 = 17;
    pub const THREAD_CREATE: u64 = 18; pub const THREAD_EXIT: u64 = 19; pub const FORK: u64 = 20; pub const READDIR: u64 = 21;
    pub const SYSINFO: u64 = 22; pub const PS: u64 = 23; pub const KILL: u64 = 24; pub const MKDIR: u64 = 25; pub const UNLINK: u64 = 26;
    pub const DUP: u64 = 27; pub const GETTID: u64 = 28; pub const POWER: u64 = 29; pub const LOG: u64 = 30; pub const SEEK: u64 = 31;
}

#[inline(always)]
pub unsafe fn syscall(n: u64, a0: u64, a1: u64, a2: u64, a3: u64, a4: u64) -> i64 {
    let r: i64;
    asm!("syscall", inlateout("rax") n as i64 => r, in("rdi") a0, in("rsi") a1, in("rdx") a2, in("r10") a3, in("r8") a4,
        lateout("rcx") _, lateout("r11") _, options(nostack));
    r
}
fn sc(n: u64, a: &[u64]) -> i64 { let g = |i: usize| a.get(i).copied().unwrap_or(0); unsafe { syscall(n, g(0), g(1), g(2), g(3), g(4)) } }
fn res(r: i64) -> Result<u64, i64> { if r < 0 { Err(r) } else { Ok(r as u64) } }

pub fn exit(code: i32) -> ! { sc(nr::EXIT, &[code as i64 as u64]); loop {} }
pub fn write(h: u64, b: &[u8]) -> Result<u64, i64> { res(sc(nr::WRITE, &[h, b.as_ptr() as u64, b.len() as u64])) }
pub fn seek_absolute(h: u64, offset: u64) -> Result<(), i64> {
    res(sc(nr::SEEK, &[h, offset])).map(|_| ())
}
pub fn read(h: u64, b: &mut [u8]) -> Result<usize, i64> { res(sc(nr::READ, &[h, b.as_mut_ptr() as u64, b.len() as u64])).map(|n| n as usize) }
pub fn yield_now() { sc(nr::YIELD, &[]); }
pub fn getpid() -> u64 { sc(nr::GETPID, &[]) as u64 }
pub fn gettid() -> u64 { sc(nr::GETTID, &[]) as u64 }
pub fn sleep_ms(ms: u64) { sc(nr::SLEEP_MS, &[ms]); }
/// Wall-clock UTC seconds since 1970 from the CMOS clock (fails if the clock reads an impossible date).
pub fn time_unix() -> Result<u64, i64> { res(sc(67, &[])) }
pub fn clock_ms() -> u64 { sc(nr::CLOCK_MS, &[]) as u64 }
pub const PROT_R: u64 = 1; pub const PROT_W: u64 = 2; pub const PROT_X: u64 = 4;
pub fn mmap(len: usize, prot: u64) -> Result<u64, i64> { res(sc(nr::MMAP, &[0, len as u64, prot])) }
pub fn mmap_at(addr: u64, len: usize, prot: u64) -> Result<u64, i64> { res(sc(nr::MMAP, &[addr, len as u64, prot])) }
pub fn munmap(addr: u64, len: usize) -> Result<u64, i64> { res(sc(nr::MUNMAP, &[addr, len as u64])) }
/// Shared file mapping; offset must be page-aligned and the full range must be inside the file.
pub fn mmap_file(handle: u64, offset: u64, len: usize, prot: u64) -> Result<u64, i64> { res(sc(55, &[0, len as u64, prot, handle, offset])) }
pub fn msync(addr: u64, len: usize) -> Result<u64, i64> { res(sc(56, &[addr, len as u64])) }
pub fn memory_info() -> String { text_call(57) }
pub fn memory_wait(previous_level: u8, timeout_ms: u64) -> u8 { sc(58, &[previous_level as u64, timeout_ms]) as u8 }
/// Permanently lower this process's committed-memory quota (in pages).
pub fn set_memory_quota(pages: u64) -> Result<u64, i64> { res(sc(59, &[pages])) }
pub const O_WRITE: u64 = 1; pub const O_CREATE: u64 = 2; pub const O_TRUNC: u64 = 4; pub const O_APPEND: u64 = 8; pub const O_EXCL: u64 = 16;
pub fn open(path: &str, flags: u64) -> Result<u64, i64> { res(sc(nr::OPEN, &[path.as_ptr() as u64, path.len() as u64, flags])) }
pub fn close(h: u64) -> Result<u64, i64> { res(sc(nr::CLOSE, &[h])) }
pub fn mkdir(path: &str) -> Result<u64, i64> { res(sc(nr::MKDIR, &[path.as_ptr() as u64, path.len() as u64])) }
pub fn unlink(path: &str) -> Result<u64, i64> { res(sc(nr::UNLINK, &[path.as_ptr() as u64, path.len() as u64])) }
/// Remove only the requested node type, checked in the kernel.
pub fn unlink_typed(path: &str, directory: bool) -> Result<u64, i64> { res(sc(nr::UNLINK, &[path.as_ptr() as u64, path.len() as u64, if directory { 3 } else { 2 }])) }
/// Delete without the Recycle Bin (root only; used by hk remove).
pub fn unlink_permanent(path: &str) -> Result<u64, i64> { res(sc(nr::UNLINK, &[path.as_ptr() as u64, path.len() as u64, 1])) }
pub fn getuid() -> u64 { sc(77, &[]) as u64 }
pub fn rename_file_new(src: &str, dst: &str) -> Result<u64, i64> { res(sc(76, &[src.as_ptr() as u64, src.len() as u64, dst.as_ptr() as u64, dst.len() as u64, 1])) }
pub fn rename_file(src: &str, dst: &str) -> Result<u64, i64> { res(sc(76, &[src.as_ptr() as u64, src.len() as u64, dst.as_ptr() as u64, dst.len() as u64])) }
pub fn symlink(path: &str, target: &str) -> Result<u64, i64> { res(sc(75, &[path.as_ptr() as u64, path.len() as u64, target.as_ptr() as u64, target.len() as u64])) }
pub fn spawn(path: &str, args: &str) -> Result<u64, i64> { res(sc(nr::SPAWN, &[path.as_ptr() as u64, path.len() as u64, args.as_ptr() as u64, args.len() as u64])) }
pub fn wait(pid: u64) -> Result<i64, i64> { let mut code = 0i64; res(sc(nr::WAIT, &[pid, &mut code as *mut i64 as u64]))?; Ok(code) }
/// Poll a specific child without blocking; Some means reaped.
pub fn console_interrupt_generation() -> Result<u64, i64> { res(sc(83, &[])) }
pub fn wait_poll(pid: u64) -> Result<Option<i64>, i64> {
    let mut code = 0i64;
    let ready = res(sc(82, &[pid, &mut code as *mut i64 as u64]))?;
    Ok(if ready == 0 { None } else { Some(code) })
}
pub fn fork() -> Result<u64, i64> { res(sc(nr::FORK, &[])) }
pub fn kill(pid: u64) -> Result<u64, i64> { res(sc(nr::KILL, &[pid])) }
/// Signals: `handler(sig)` runs on the thread's stack; the runtime trampoline restores the
/// interrupted context afterwards. SIGKILL (9) cannot be caught.
pub const SIGINT: u32 = 2; pub const SIGKILL: u32 = 9; pub const SIGUSR1: u32 = 10; pub const SIGTERM: u32 = 15;
static SIG_FNS: [core::sync::atomic::AtomicUsize; 32] = [const { core::sync::atomic::AtomicUsize::new(0) }; 32];
extern "C" fn sig_trampoline(sig: u64, saved: u64) -> ! {
    let f = SIG_FNS[(sig & 31) as usize].load(Ordering::Acquire);
    if f != 0 { let f: fn(u32) = unsafe { core::mem::transmute(f) }; f(sig as u32); }
    sc(46, &[saved]);
    exit(127) // sigreturn failed: corrupted frame
}
pub fn sigaction(sig: u32, handler: Option<fn(u32)>) -> Result<u64, i64> {
    if sig >= 32 { return Err(-22); }
    SIG_FNS[sig as usize].store(handler.map(|f| f as usize).unwrap_or(0), Ordering::Release);
    res(sc(45, &[sig as u64, if handler.is_some() { sig_trampoline as *const () as usize as u64 } else { 0 }]))
}
pub fn signal(pid: u64, sig: u32) -> Result<u64, i64> { res(sc(47, &[pid, sig as u64])) }
/// Set this thread's FS base (thread-local storage block).
/// Block (0), unblock (1) or set (2) this thread's signal mask (bit n = signal n). Returns the old mask.
pub fn sigprocmask(how: u64, set: u32) -> Result<u32, i64> { res(sc(49, &[how, set as u64])).map(|m| m as u32) }
pub fn sigpending() -> u32 { sc(50, &[]) as u32 }
/// Priority-inheritance mutex keyed by the address of `word` (kernel-owned state).
pub fn pi_lock(word: &AtomicU32) -> Result<u64, i64> { res(sc(51, &[word as *const AtomicU32 as u64])) }
pub fn pi_unlock(word: &AtomicU32) -> Result<u64, i64> { res(sc(52, &[word as *const AtomicU32 as u64])) }
/// Scheduling priority: 0 = interactive, 1 = normal, 2 = background.
pub fn set_priority(p: u8) -> Result<u64, i64> { res(sc(53, &[p as u64])) }
/// Set priority and permanently give up the right to ask for any better (lower) one.
pub fn set_priority_floor(p: u8) -> Result<u64, i64> { res(sc(53, &[p as u64, 1])) }
/// (effective, base) priority of a thread in this process (0 = caller).
pub fn get_priority(tid: u64) -> Result<(u8, u8), i64> { res(sc(54, &[tid])).map(|v| (v as u8, (v >> 8) as u8)) }
pub fn set_fs_base(p: u64) -> Result<u64, i64> { res(sc(48, &[p])) }
pub fn log(s: &str) { sc(nr::LOG, &[s.as_ptr() as u64, s.len() as u64]); }
pub fn net_info() -> String { let mut b = vec![0u8; 1024]; let n = sc(34, &[b.as_mut_ptr() as u64, b.len() as u64]).max(0) as usize; String::from_utf8_lossy(&b[..n]).into_owned() }
/// Send one ICMP echo; returns round-trip time in microseconds.
pub fn ping(ip: [u8; 4], timeout_ms: u64) -> Result<u64, i64> { res(sc(35, &[u32::from_be_bytes(ip) as u64, timeout_ms])) }
/// Send one ICMPv6 echo to a 16-byte address; returns round-trip time in microseconds.
pub fn ping6(ip: [u8; 16], timeout_ms: u64) -> Result<u64, i64> { res(sc(68, &[ip.as_ptr() as u64, timeout_ms])) }
pub fn dns_resolve(name: &str) -> Result<[u8; 4], i64> { res(sc(36, &[name.as_ptr() as u64, name.len() as u64])).map(|v| (v as u32).to_be_bytes()) }
/// Minimal TCP client socket (closed on drop).
pub struct TcpStream(u64);
impl TcpStream {
    pub fn connect(ip: [u8; 4], port: u16, timeout_ms: u64) -> Result<TcpStream, i64> { res(sc(37, &[u32::from_be_bytes(ip) as u64, port as u64, timeout_ms])).map(TcpStream) }
    pub fn write_all(&self, mut d: &[u8]) -> Result<(), i64> { while !d.is_empty() { let n = res(sc(38, &[self.0, d.as_ptr() as u64, d.len() as u64]))? as usize; if n == 0 || n > d.len() { return Err(-5); } d = &d[n..]; } Ok(()) }
    /// Returns Ok(0) at end of stream.
    pub fn read(&self, buf: &mut [u8], timeout_ms: u64) -> Result<usize, i64> { res(sc(39, &[self.0, buf.as_mut_ptr() as u64, buf.len() as u64, timeout_ms])).map(|n| n as usize) }
}
impl TcpStream {
    pub fn connect6(ip: [u8; 16], port: u16, timeout_ms: u64) -> Result<TcpStream, i64> { res(sc(70, &[ip.as_ptr() as u64, port as u64, timeout_ms])).map(TcpStream) }
    pub fn connect_addr(a: &IpAddr, port: u16, timeout_ms: u64) -> Result<TcpStream, i64> { match a { IpAddr::V4(x) => Self::connect(*x, port, timeout_ms), IpAddr::V6(x) => Self::connect6(*x, port, timeout_ms) } }
}
/// Which IP versions a lookup or connection may use.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Family { Any, V4, V6 }
pub fn dns_resolve6(name: &str) -> Result<[u8; 16], i64> { let mut o = [0u8; 16]; res(sc(69, &[name.as_ptr() as u64, name.len() as u64, o.as_mut_ptr() as u64]))?; Ok(o) }
/// Every A (`aaaa = false`) or AAAA record for `name`; empty = the name has none.
pub fn dns_lookup(name: &str, aaaa: bool) -> Result<Vec<IpAddr>, i64> {
    let mut b = vec![0u8; 256]; let n = res(sc(72, &[name.as_ptr() as u64, name.len() as u64, if aaaa { 28 } else { 1 }, b.as_mut_ptr() as u64, b.len() as u64]))? as usize;
    Ok(if aaaa { b[..n].chunks_exact(16).map(|c| IpAddr::V6(c.try_into().unwrap())).collect() } else { b[..n].chunks_exact(4).map(|c| IpAddr::V4(c.try_into().unwrap())).collect() })
}
/// Addresses for a host name or literal (IPv4 first for `Any`, like most systems without a v6 preference).
pub fn resolve_host(host: &str, fam: Family) -> Result<Vec<IpAddr>, i64> {
    if let Some(a) = IpAddr::parse(host) { return match (a, fam) { (IpAddr::V4(_), Family::V6) | (IpAddr::V6(_), Family::V4) => Err(-22), _ => Ok(vec![a]) }; }
    let mut out = Vec::new(); let mut err = -2;
    if fam != Family::V6 { match dns_lookup(host, false) { Ok(v) => out.extend(v), Err(e) => err = e } }
    if fam != Family::V4 { match dns_lookup(host, true) { Ok(v) => out.extend(v), Err(e) => err = e } }
    if out.is_empty() { Err(err) } else { Ok(out) }
}
/// Connect to the first address of `host` that answers, trying IPv4 then IPv6 for `Family::Any`.
pub fn connect_host(host: &str, port: u16, timeout_ms: u64, fam: Family) -> Result<(TcpStream, IpAddr), String> {
    // Try IPv4 immediately instead of blocking it on an unanswered AAAA
    // request. A long A record set must not starve IPv6 of all attempts.
    let both = [Family::V4, Family::V6];
    let families = if fam == Family::Any && IpAddr::parse(host).is_none() {
        &both[..]
    } else {
        core::slice::from_ref(&fam)
    };
    let mut dns_error = -2;
    let mut connection_error = None;
    for &family in families {
        let addrs = match resolve_host(host, family) {
            Ok(addrs) => addrs,
            Err(e) => {
                if e != -2 { dns_error = e; }
                continue;
            }
        };
        for a in addrs.iter().take(4) {
            match TcpStream::connect_addr(a, port, timeout_ms) {
                Ok(s) => return Ok((s, *a)),
                Err(e) => connection_error = Some(format!("TCP connect to {}:{port} failed ({})", a.fmt(), errname(e))),
            }
        }
    }
    Err(connection_error.unwrap_or_else(|| format!("DNS lookup failed for {host} ({})", errname(dns_error))))
}
/// Network text: 0 connections, 1 neighbours, 2 routes, 3 saved settings.
pub fn net_query(kind: u64) -> String { let mut b = vec![0u8; 8192]; let n = sc(71, &[kind, b.as_mut_ptr() as u64, b.len() as u64]).max(0) as usize; String::from_utf8_lossy(&b[..n]).into_owned() }
/// Save and apply My Network settings (administrator only).
pub fn net_settings_set(text: &str) -> Result<u64, i64> { res(sc(73, &[text.as_ptr() as u64, text.len() as u64])) }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hop { Reached, Router, Unreachable }
/// One traceroute probe with hop limit `ttl`: (what answered, who, round trip in microseconds).
pub fn net_trace(dst: &IpAddr, ttl: u8, timeout_ms: u64) -> Result<(Hop, IpAddr, u64), i64> {
    let mut a = [0u8; 16]; let fam = match dst { IpAddr::V4(x) => { a[..4].copy_from_slice(x); 4 } IpAddr::V6(x) => { a = *x; 6 } };
    let mut o = [0u8; 16];
    let r = res(sc(74, &[a.as_ptr() as u64, fam, ttl as u64, timeout_ms, o.as_mut_ptr() as u64]))?;
    let who = if fam == 4 { IpAddr::V4([o[0], o[1], o[2], o[3]]) } else { IpAddr::V6(o) };
    Ok((match r >> 56 { 0 => Hop::Reached, 1 => Hop::Router, _ => Hop::Unreachable }, who, r & ((1 << 56) - 1)))
}
impl Drop for TcpStream { fn drop(&mut self) { sc(40, &[self.0]); } }
pub fn getrandom(buf: &mut [u8]) -> Result<(), i64> { res(sc(41, &[buf.as_mut_ptr() as u64, buf.len() as u64])).map(|_| ()) }
fn text_call(n: u64) -> String { let mut b = vec![0u8; 16384]; let k = sc(n, &[b.as_mut_ptr() as u64, b.len() as u64]).max(0) as usize; String::from_utf8_lossy(&b[..k]).into_owned() }
pub fn audit_log() -> String { text_call(42) }
pub fn security_info() -> String { text_call(43) }
pub fn device_info() -> String { text_call(44) }
pub fn shm_create(bytes: usize) -> Result<u64, i64> { res(sc(95, &[bytes as u64])) }
pub fn shm_map(handle: u64, prot: u64) -> Result<u64, i64> { res(sc(96, &[handle, 0, prot])) }
pub fn event_create(manual_reset: bool, initial_signaled: bool) -> Result<u64, i64> { res(sc(97, &[manual_reset as u64, initial_signaled as u64])) }
pub fn event_signal(handle: u64) -> Result<u64, i64> { res(sc(98, &[handle, 0, 0])) }
pub fn event_reset(handle: u64) -> Result<u64, i64> { res(sc(98, &[handle, 1, 0])) }
pub fn event_wait(handle: u64, timeout_ms: Option<u64>) -> Result<u64, i64> { res(sc(98, &[handle, 2, timeout_ms.unwrap_or(u64::MAX)])) }
pub fn set_affinity(tid: u64, mask: u64) -> Result<u64, i64> { res(sc(99, &[tid, mask])) }
pub fn get_affinity(tid: u64) -> Result<u64, i64> { res(sc(100, &[tid])) }
pub fn set_sched_policy(tid: u64, kind: u64, param: u64) -> Result<u64, i64> { res(sc(101, &[tid, kind, param])) }
pub fn get_sched_policy(tid: u64) -> Result<u64, i64> { res(sc(102, &[tid])) }
pub fn kernel_events(after_seq: u64) -> String {
    let mut b = vec![0u8; 16384];
    let k = sc(103, &[after_seq, b.as_mut_ptr() as u64, b.len() as u64]).max(0) as usize;
    String::from_utf8_lossy(&b[..k]).into_owned()
}
pub fn kernel_modules() -> String { text_call(104) }
pub fn kernel_topology() -> String { text_call(105) }
pub fn sleep_ns(ns: u64) { sc(106, &[ns]); }
pub fn sync() -> Result<u64, i64> { res(sc(33, &[])) }
pub fn fsck() -> String { text_call(60) }
pub fn snapshot_create() -> Result<u64, i64> { res(sc(65, &[0])) }
pub fn snapshot_list() -> Result<String, i64> { let mut b = vec![0u8; 16384]; let n = res(sc(65, &[1, b.as_mut_ptr() as u64, b.len() as u64]))? as usize; b.truncate(n); Ok(String::from_utf8_lossy(&b).into_owned()) }
pub fn snapshot_restore(id: u64) -> Result<u64, i64> { res(sc(65, &[2, id])) }
pub fn quota() -> String { text_call(63) }
pub fn chmod(path: &str, mode: u16) -> Result<u64, i64> { res(sc(61, &[path.as_ptr() as u64, path.len() as u64, mode as u64])) }
pub fn stat(path: &str) -> Result<String, i64> {
    let mut b = vec![0u8; 2048]; let n = res(sc(62, &[path.as_ptr() as u64, path.len() as u64, b.as_mut_ptr() as u64, b.len() as u64]))? as usize;
    b.truncate(n); Ok(String::from_utf8_lossy(&b).into_owned())
}
pub fn drives() -> Result<String, i64> {
    let mut b = vec![0u8; 8192]; let n = res(sc(66, &[b.as_mut_ptr() as u64, b.len() as u64]))? as usize;
    b.truncate(n); Ok(String::from_utf8_lossy(&b).into_owned())
}
pub fn index_search(query: &str) -> Result<String, i64> {
    let mut b = vec![0u8; 16384]; let n = res(sc(64, &[query.as_ptr() as u64, query.len() as u64, b.as_mut_ptr() as u64, b.len() as u64]))? as usize;
    b.truncate(n); Ok(String::from_utf8_lossy(&b).into_owned())
}
/// Returns only on failure: EPERM for non-root callers, EIO when data could not be saved first.
pub fn power(op: u64) -> i64 { sc(nr::POWER, &[op]) }
pub fn readdir(path: &str) -> Result<String, i64> {
    let mut cap = 16384;
    loop {
        let mut buf = vec![0u8; cap];
        match res(sc(nr::READDIR, &[path.as_ptr() as u64, path.len() as u64, buf.as_mut_ptr() as u64, buf.len() as u64])) {
            Ok(n) => { buf.truncate(n as usize); return Ok(String::from_utf8_lossy(&buf).into_owned()); }
            Err(-34) if cap < 1048576 => cap *= 2,
            Err(e) => return Err(e),
        }
    }
}
pub fn ps() -> String { let mut b = vec![0u8; 8192]; let n = sc(nr::PS, &[b.as_mut_ptr() as u64, b.len() as u64]).max(0) as usize; b.truncate(n); String::from_utf8_lossy(&b).into_owned() }
#[derive(Default, Debug, Clone, Copy)]
pub struct SysInfo { pub total_pages: u64, pub free_pages: u64, pub cpus: u64, pub uptime_ms: u64, pub processes: u64, pub kernel_objects: u64, pub switches: u64, pub ticks: u64 }
pub fn sysinfo() -> SysInfo {
    let mut b = [0u64; 8]; sc(nr::SYSINFO, &[b.as_mut_ptr() as u64, 64]);
    SysInfo { total_pages: b[0], free_pages: b[1], cpus: b[2], uptime_ms: b[3], processes: b[4], kernel_objects: b[5], switches: b[6], ticks: b[7] }
}
pub fn channel() -> Result<(u64, u64), i64> { let mut h = [0u64; 2]; res(sc(nr::CHANNEL_CREATE, &[h.as_mut_ptr() as u64]))?; Ok((h[0], h[1])) }
pub fn send(h: u64, msg: &[u8]) -> Result<u64, i64> { res(sc(nr::CHANNEL_SEND, &[h, msg.as_ptr() as u64, msg.len() as u64])) }
pub fn recv(h: u64, buf: &mut [u8], timeout_ms: u64) -> Result<usize, i64> { res(sc(nr::CHANNEL_RECV, &[h, buf.as_mut_ptr() as u64, buf.len() as u64, timeout_ms])).map(|n| n as usize) }
pub fn futex_wait(addr: &AtomicU32, expected: u32, timeout_ms: u64) -> i64 { sc(nr::FUTEX_WAIT, &[addr as *const _ as u64, expected as u64, timeout_ms]) }
pub fn futex_wake(addr: &AtomicU32, n: u32) -> i64 { sc(nr::FUTEX_WAKE, &[addr as *const _ as u64, n as u64]) }
pub fn errname(e: i64) -> &'static str {
    match e { -1 => "permission denied", -2 => "no such file or directory", -3 => "no such process", -8 => "not an executable", -9 => "bad handle",
        -5 => "I/O error", -117 => "filesystem corrupt", -7 => "operation limit exceeded", -34 => "buffer too small", -75 => "numeric overflow", -10 => "no child", -11 => "try again", -12 => "out of memory", -14 => "bad address", -17 => "already exists", -20 => "not a directory",
        -21 => "is a directory", -22 => "invalid argument", -19 => "no device", -27 => "file or transaction too large", -28 => "storage quota exceeded", -38 => "not implemented", -110 => "timed out", -111 => "connection refused", -107 => "not connected", -32 => "broken pipe", -101 => "network unreachable", _ => "error" }
}

pub struct Stdout;
impl Write for Stdout { fn write_str(&mut self, s: &str) -> fmt::Result { let _ = write(1, s.as_bytes()); Ok(()) } }
pub fn _print(a: fmt::Arguments) { let mut s = String::new(); let _ = s.write_fmt(a); let _ = write(1, s.as_bytes()); }
#[macro_export] macro_rules! print { ($($t:tt)*) => { $crate::_print(format_args!($($t)*)) }; }
#[macro_export] macro_rules! println { () => { $crate::print!("\n") }; ($($t:tt)*) => { $crate::_print(format_args!("{}\n", format_args!($($t)*))) }; }

pub fn read_line() -> String {
    let mut out = Vec::new(); let mut b = [0u8; 256];
    loop {
        let n = match read(0, &mut b) { Ok(n) => n, Err(_) => break };
        if n == 0 { break; }
        out.extend_from_slice(&b[..n]);
        if out.last() == Some(&b'\n') { out.pop(); break; }
    }
    String::from_utf8_lossy(&out).into_owned()
}
/// Complete a write, including short writes, without exceeding the kernel I/O limit.
pub fn write_all_handle(h: u64, mut data: &[u8]) -> Result<(), i64> {
    while !data.is_empty() {
        let chunk = &data[..data.len().min(64 * 1024)];
        let mut retries = 0;
        let n = loop { match write(h, chunk) {
            Err(-4) | Err(-11) if retries < 3 => { retries += 1; sleep_ms(10 * retries); }
            other => break other? as usize,
        }};
        if n == 0 || n > chunk.len() { return Err(-5); }
        data = &data[n..];
    }
    Ok(())
}
/// Stream a regular file into a new destination; never overwrite existing data.
pub fn copy_file_new(src: &str, dst: &str) -> Result<(), i64> {
    res(sc(78, &[src.as_ptr() as u64, src.len() as u64, dst.as_ptr() as u64, dst.len() as u64])).map(|_| ())
}
pub fn read_file(path: &str) -> Result<Vec<u8>, i64> {
    let h = open(path, 0)?;
    let result = (|| { let mut out = Vec::new(); let mut b = vec![0u8; 4096];
        loop { let n = read(h, &mut b)?; if n == 0 { break; } out.extend_from_slice(&b[..n]); }
        Ok(out)
    })();
    let closed = close(h); result.and_then(|out| closed.map(|_| out))
}
pub fn write_file(path: &str, data: &[u8], append: bool) -> Result<(), i64> {
    let h = open(path, O_WRITE | O_CREATE | if append { O_APPEND } else { O_TRUNC })?;
    let result = write_all_handle(h, data); let closed = close(h);
    result.and_then(|_| closed.map(|_| ()))
}

/// Futex-based mutex.
pub struct Mutex<T> { state: AtomicU32, value: core::cell::UnsafeCell<T> }
unsafe impl<T: Send> Sync for Mutex<T> {}
pub struct MutexGuard<'a, T> { m: &'a Mutex<T> }
impl<T> Mutex<T> {
    pub const fn new(v: T) -> Self { Self { state: AtomicU32::new(0), value: core::cell::UnsafeCell::new(v) } }
    pub fn lock(&self) -> MutexGuard<'_, T> {
        if self.state.compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed).is_err() {
            while self.state.swap(2, Ordering::Acquire) != 0 { futex_wait(&self.state, 2, 0); }
        }
        MutexGuard { m: self }
    }
}
impl<T> core::ops::Deref for MutexGuard<'_, T> { type Target = T; fn deref(&self) -> &T { unsafe { &*self.m.value.get() } } }
impl<T> core::ops::DerefMut for MutexGuard<'_, T> { fn deref_mut(&mut self) -> &mut T { unsafe { &mut *self.m.value.get() } } }
impl<T> Drop for MutexGuard<'_, T> { fn drop(&mut self) { if self.m.state.swap(0, Ordering::Release) == 2 { futex_wake(&self.m.state, 1); } } }

/// Threads: each gets an mmap'd 64 KiB stack.
pub struct JoinHandle { done: &'static AtomicU32, pub tid: u64 }
struct Start { f: Box<dyn FnOnce() + Send>, done: &'static AtomicU32 }
extern "C" fn thread_entry(arg: u64) -> ! {
    let s = unsafe { Box::from_raw(arg as *mut Start) };
    let done = s.done; (s.f)();
    done.store(1, Ordering::Release); futex_wake(done, u32::MAX);
    unsafe { syscall(nr::THREAD_EXIT, 0, 0, 0, 0, 0); }
    loop {}
}
pub fn spawn_thread(f: impl FnOnce() + Send + 'static) -> Result<JoinHandle, i64> {
    const STACK: usize = 64 * 1024;
    let stack = mmap(STACK, PROT_R | PROT_W)?;
    let done: &'static AtomicU32 = Box::leak(Box::new(AtomicU32::new(0)));
    let arg = Box::into_raw(Box::new(Start { f: Box::new(f), done })) as u64;
    let tid = res(sc(nr::THREAD_CREATE, &[thread_entry as *const () as u64, stack + STACK as u64, arg]))?;
    Ok(JoinHandle { done, tid })
}
impl JoinHandle { pub fn join(self) { while self.done.load(Ordering::Acquire) == 0 { futex_wait(self.done, 0, 100); } } }

/// Heap: size classes over 64 KiB mmap chunks; large blocks mapped directly.
mod heap {
    use super::*;
    use core::alloc::{GlobalAlloc, Layout};
    const CLASSES: [usize; 9] = [16, 32, 64, 128, 256, 512, 1024, 2048, 4096];
    pub struct Alloc { lists: Mutex<[usize; 9]> }
    #[global_allocator] static A: Alloc = Alloc { lists: Mutex::new([0; 9]) };
    fn class(l: &Layout) -> Option<usize> { let n = l.size().max(l.align()); CLASSES.iter().position(|&c| c >= n) }
    unsafe impl GlobalAlloc for Alloc {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            match class(&l) {
                Some(c) => {
                    let mut lists = self.lists.lock();
                    if lists[c] == 0 {
                        let Ok(chunk) = mmap(65536, PROT_R | PROT_W) else { return core::ptr::null_mut(); };
                        let sz = CLASSES[c]; let mut off = 0;
                        while off + sz <= 65536 { let p = chunk as usize + off; *(p as *mut usize) = lists[c]; lists[c] = p; off += sz; }
                    }
                    let p = lists[c]; lists[c] = *(p as *const usize); p as *mut u8
                }
                None => mmap(l.size(), PROT_R | PROT_W).map(|a| a as *mut u8).unwrap_or(core::ptr::null_mut()),
            }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            match class(&l) {
                Some(c) => { let mut lists = self.lists.lock(); *(p as *mut usize) = lists[c]; lists[c] = p as usize; }
                None => { let _ = munmap(p as u64, (l.size() + 4095) & !4095); }
            }
        }
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! { let _ = writeln!(Stdout, "panic: {}", info); exit(101) }

/// Declare the program entry: `entry!(main)` with `fn main(args: &str) -> i32`.
#[macro_export]
macro_rules! entry {
    ($main:path) => {
        #[no_mangle]
        #[link_section = ".text._start"]
        pub extern "C" fn _start(args: *const u8, len: usize) -> ! {
            let a = unsafe { core::slice::from_raw_parts(args, len) };
            let s = core::str::from_utf8(a).unwrap_or("");
            let f: fn(&str) -> i32 = $main;
            $crate::exit(f(s))
        }
    };
}
pub fn raw_input(on: bool) -> Result<u64, i64> { res(sc(32, &[on as u64])) }

/// Create a blocking kernel byte-stream pipe (read handle, write handle).
pub fn pipe_create() -> Result<(u64,u64),i64> {
    let mut pair = [0u64;2];
    res(sc(79, &[pair.as_mut_ptr() as u64]))?;
    Ok((pair[0],pair[1]))
}

/// Duplicate a capability into a specific descriptor slot.
pub fn dup2(old: u64, new: u64) -> Result<u64,i64> { res(sc(80, &[old,new])) }
/// Start a native HKOS executable with explicit stdin, stdout and stderr handles.
pub fn spawn_redirected(path: &str, args: &str, stdio: [u64;3]) -> Result<u64,i64> {
    res(sc(81, &[path.as_ptr() as u64,path.len() as u64,args.as_ptr() as u64,args.len() as u64,stdio.as_ptr() as u64]))
}

pub fn spawn_pipeline_member(path: &str, args: &str, stdio: [u64;3], group: u64) -> Result<u64,i64> {
    let data = [stdio[0], stdio[1], stdio[2], group];
    res(sc(84, &[path.as_ptr() as u64,path.len() as u64,args.as_ptr() as u64,args.len() as u64,data.as_ptr() as u64]))
}
pub fn signal_pipeline_group(group: u64, sig: u32) -> Result<u64,i64> { res(sc(85, &[group, sig as u64])) }

/// Release a pipeline group registry reference owned by this process.
pub fn release_pipeline_group(group: u64) -> Result<u64,i64> { res(sc(86, &[group])) }

/// Count group members with registered threads (diagnostic snapshot).
pub fn pipeline_group_active(group: u64) -> Result<u64,i64> { res(sc(87, &[group])) }
pub fn claim_native_foreground() -> Result<u64,i64> { res(sc(88, &[])) }
pub fn release_native_foreground() -> Result<u64,i64> { res(sc(89, &[])) }
pub fn bind_native_group(group: u64) -> Result<u64,i64> { res(sc(92, &[group])) }
pub fn take_native_suspend() -> Result<u64,i64> { res(sc(91, &[])) }
pub fn native_interrupt_generation() -> Result<u64,i64> { res(sc(90, &[])) }

pub fn pipeline_stop_snapshot(group: u64) -> Result<u64,i64> { res(sc(93, &[group])) }

/// Snapshot of acknowledged tasks currently blocked and off CPU.
pub fn pipeline_park_snapshot(group: u64) -> Result<u64,i64> { res(sc(94, &[group])) }

pub mod driver_pkg;
pub mod driver_catalog;
pub mod driver_state;
pub fn driver_inventory()->Result<String,String>{
    let mut b=vec![0u8;65536];
    let n=res(sc(44,&[b.as_mut_ptr() as u64,b.len() as u64,1])).map_err(|_|String::from("inventory unavailable"))? as usize;
    if n>=b.len(){return Err(String::from("inventory exceeds capacity"))}
    b.truncate(n); String::from_utf8(b).map_err(|_|String::from("invalid inventory"))
}
pub fn driver_full_inventory()->Result<String,String>{
    let mut b=vec![0u8;65536];
    let n=res(sc(44,&[b.as_mut_ptr() as u64,b.len() as u64,2])).map_err(|_|String::from("inventory unavailable"))? as usize;
    if n>=b.len(){return Err(String::from("inventory exceeds capacity"))}
    b.truncate(n); String::from_utf8(b).map_err(|_|String::from("invalid inventory"))
}
pub fn driver_activate(name: &str, hw_key: &str, instance_id: &str, version: u64, image: &[u8]) -> Result<(), i64> {
    let args: [u64; 7] = [
        name.as_ptr() as u64, name.len() as u64,
        hw_key.as_ptr() as u64, hw_key.len() as u64,
        instance_id.as_ptr() as u64, instance_id.len() as u64,
        version,
    ];
    res(sc(107, &[0, args.as_ptr() as u64, image.as_ptr() as u64, image.len() as u64])).map(|_| ())
}
pub fn driver_deactivate(name: &str) -> Result<(), i64> {
    res(sc(107, &[1, name.as_ptr() as u64, name.len() as u64])).map(|_| ())
}
pub fn driver_active_report() -> Result<String, String> {
    let mut b = vec![0u8; 32768];
    let n = res(sc(107, &[2, b.as_mut_ptr() as u64, b.len() as u64]))
        .map_err(|_| String::from("external driver report unavailable"))? as usize;
    b.truncate(n);
    String::from_utf8(b).map_err(|_| String::from("invalid external driver report"))
}

pub fn root_prefix() -> String {
    let uid = getuid();
    if uid == 0 { String::new() }
    else if uid == 1000 { String::from("/home/user/.local") }
    else { format!("/home/u{}/.local", uid) }
}
pub fn operands(s: &str) -> Option<Vec<String>> {
    let mut out = Vec::new(); let mut word = String::new(); let mut quote = None; let mut started = false;
    for c in s.chars() {
        if let Some(q) = quote { if c == q { quote = None; } else { word.push(c); } }
        else if c == '"' || c == '\'' { quote = Some(c); started = true; }
        else if c.is_whitespace() { if started { out.push(core::mem::take(&mut word)); started = false; } }
        else { word.push(c); started = true; }
    }
    if quote.is_some() { return None; }
    if started { out.push(word); } Some(out)
}


pub fn portable_root() -> String {
    if getuid() == 0 { "/Applications".into() }
    else { format!("{}/apps", root_prefix()) }
}
