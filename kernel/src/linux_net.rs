// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Linux sockets and descriptor readiness for the Linux personality (M1-D1):
//! - AF_UNIX stream sockets: socketpair, and bind/listen/accept/connect by path or abstract name
//!   (datagram/seqpacket Unix sockets are carried as byte streams; message boundaries are not kept);
//! - AF_INET / AF_INET6 TCP: client connections and servers (bind/listen/accept) on the HKOS TCP stack;
//! - AF_INET / AF_INET6 UDP (dual-stack port space; what glibc's DNS resolver uses);
//! - poll / ppoll / select / pselect6 over consoles, files, pipes and sockets.
//! Unix socket names live in a kernel registry (no socket inode is created in the filesystem).
use crate::linux::{self, PipeEnd};
use crate::process::{Handle, Object, Process, RIGHT_DUP, RIGHT_READ, RIGHT_TRANSFER, RIGHT_WRITE};
use crate::sched;
use crate::sync::SpinLock;
use crate::syscall::{copy_in, copy_out, EAGAIN, EBADF, EINVAL};
use alloc::{collections::{BTreeMap, VecDeque}, string::String, sync::Arc, vec, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering};
use hkos_kernel::linux_abi::{self as abi, SockAddr};
use hkos_kernel::net6::Addr;

const ENOTSOCK: i64 = -88; const EAFNOSUPPORT: i64 = -97; const EPROTONOSUPPORT: i64 = -93; const EOPNOTSUPP: i64 = -95;
const EADDRINUSE: i64 = -98; const ENOTCONN: i64 = -107; const EISCONN: i64 = -106; const ECONNREFUSED: i64 = -111;
const EDESTADDRREQ: i64 = -89; const ENETUNREACH: i64 = -101; const EMSGSIZE: i64 = -90;
const MSG_DONTWAIT: u64 = 0x40; const MSG_PEEK: u64 = 2;
const SOCK_NONBLOCK: u64 = 0x800; const SOCK_CLOEXEC: u64 = 0x80000;
const MAX_IO: usize = 1 << 20;

struct Listener { q: SpinLock<VecDeque<(Arc<PipeEnd>, Arc<PipeEnd>)>>, backlog: usize }
static NAMES: SpinLock<BTreeMap<String, Arc<Listener>>> = SpinLock::new(BTreeMap::new());

enum St {
    New { bound: Option<SockAddr> },
    Listen { name: String, l: Arc<Listener> },
    Unix { rx: Option<Arc<PipeEnd>>, tx: Option<Arc<PipeEnd>>, local: Option<String> },
    Tcp { owner: u64, id: u64 },
    TcpListen { owner: u64, lid: u64, port: u16 },
    Udp { port: u16, peer: Option<(Addr, u16)> },
}
pub struct Socket { pub domain: u16, pub stype: u16, pub nonblock: AtomicBool, st: SpinLock<St>, tcp_peek: SpinLock<VecDeque<u8>>, udp_peek: SpinLock<VecDeque<(Addr, u16, Vec<u8>)>> }
impl Drop for Socket {
    fn drop(&mut self) {
        match &*self.st.lock() {
            St::Listen { name, .. } => { NAMES.lock().remove(name); }
            St::Tcp { owner, id } => { let _ = crate::tcp::close(*owner, *id); }
            St::TcpListen { owner, lid, .. } => crate::tcp::unlisten(*owner, *lid),
            St::Udp { port, .. } if *port != 0 => crate::net::udp4_unbind(*port),
            _ => {}
        }
    }
}
fn new_sock(domain: u16, stype: u16, nb: bool, st: St) -> Arc<Socket> { Arc::new(Socket { domain, stype, nonblock: AtomicBool::new(nb), st: SpinLock::new(st), tcp_peek: SpinLock::new(VecDeque::new()), udp_peek: SpinLock::new(VecDeque::new()) }) }
pub(crate) fn dummy_socket() -> Arc<Socket> { new_sock(1, 1, false, St::New { bound: None }) }
fn install(p: &Process, s: Arc<Socket>, flags: u64) -> Result<u64, i64> {
    let fd = p.handles.lock().insert(Handle { obj: Object::Socket(s), rights: RIGHT_READ | RIGHT_WRITE | RIGHT_DUP | RIGHT_TRANSFER })?;
    linux::set_cloexec(p, fd, flags & SOCK_CLOEXEC != 0); Ok(fd)
}
fn sock(p: &Process, fd: u64) -> Result<Arc<Socket>, i64> {
    match p.handles.lock().get(fd, 0).map_err(|_| EBADF)?.obj { Object::Socket(s) => Ok(s), _ => Err(ENOTSOCK) }
}
fn unix_pair() -> ((Arc<PipeEnd>, Arc<PipeEnd>), (Arc<PipeEnd>, Arc<PipeEnd>)) {
    let (r1, w1) = linux::pipe_pair(false); let (r2, w2) = linux::pipe_pair(false);
    ((r1, w2), (r2, w1)) // (rx, tx) for each side
}
fn read_addr(p: &Process, ptr: u64, len: u64) -> Result<SockAddr, i64> {
    if len < 2 || len > 128 { return Err(EINVAL); }
    abi::parse_sockaddr(&copy_in(p, ptr, len)?).ok_or(EINVAL)
}
/// Write an address with the usual value-result length (`*lenp` in: buffer size, out: real size).
fn write_addr(p: &Process, ptr: u64, lenp: u64, a: &[u8]) -> Result<(), i64> {
    if ptr == 0 || lenp == 0 { return Ok(()); }
    let cap = u32::from_le_bytes(copy_in(p, lenp, 4)?[..4].try_into().unwrap()) as usize;
    copy_out(p, ptr, &a[..a.len().min(cap)])?; copy_out(p, lenp, &(a.len() as u32).to_le_bytes())?; Ok(())
}
fn to_addr(a: &SockAddr) -> Option<(Addr, u16)> { match a { SockAddr::V4(ip, port) => Some((Addr::V4(*ip), *port)), SockAddr::V6(ip, port) => Some((Addr::V6(*ip), *port)), _ => None } }
fn from_addr(a: Addr, port: u16) -> SockAddr { match a { Addr::V4(ip) => SockAddr::V4(ip, port), Addr::V6(ip) => SockAddr::V6(ip, port) } }
/// UDP destination; IPv4-mapped IPv6 addresses (::ffff:a.b.c.d) go out as IPv4.
fn udp_peer(a: &SockAddr) -> Result<(Addr, u16), i64> {
    match a {
        SockAddr::V4(ip, port) => Ok((Addr::V4(*ip), *port)),
        SockAddr::V6(ip, port) if ip[..10] == [0; 10] && ip[10..12] == [0xff, 0xff] => Ok((Addr::V4([ip[12], ip[13], ip[14], ip[15]]), *port)),
        SockAddr::V6(ip, port) => Ok((Addr::V6(*ip), *port)),
        _ => Err(EAFNOSUPPORT),
    }
}
fn unnamed() -> Vec<u8> { abi::AF_UNIX.to_le_bytes().to_vec() }

/// Socket system calls; None = not a socket call.
pub fn dispatch(p: &Arc<Process>, n: u64, a: [u64; 6]) -> Option<Result<u64, i64>> {
    Some(match n {
        41 => socket(p, a[0], a[1], a[2]),
        53 => socketpair(p, a[0], a[1], a[3]),
        42 => connect(p, a[0], a[1], a[2]),
        49 => bind(p, a[0], a[1], a[2]),
        50 => listen(p, a[0], a[1]),
        43 | 288 => accept(p, a[0], a[1], a[2], if n == 288 { a[3] } else { 0 }),
        44 => { // sendto
            let s = match sock(p, a[0]) { Ok(s) => s, Err(e) => return Some(Err(e)) };
            let dest = if a[4] != 0 { match read_addr(p, a[4], a[5]) { Ok(d) => Some(d), Err(e) => return Some(Err(e)) } } else { None };
            copy_in(p, a[1], a[2].min(MAX_IO as u64)).and_then(|d| send(p, &s, &d, dest, a[3]))
        }
        45 => { // recvfrom
            let s = match sock(p, a[0]) { Ok(s) => s, Err(e) => return Some(Err(e)) };
            recv_chunk(p, &s, a[2].min(MAX_IO as u64) as usize, a[3]).and_then(|chunk| {
                if let Err(e) = copy_out(p, a[1], &chunk.data) {
                    restore_unread(&s, chunk.restore, &chunk.data);
                    return Err(e);
                }
                if let Some(f) = chunk.from {
                    if let Err(e) = write_addr(p, a[4], a[5], &f) {
                        restore_unread(&s, chunk.restore, &chunk.data);
                        return Err(e);
                    }
                }
                Ok(chunk.data.len() as u64)
            })
        }
        46 => sendmsg(p, a[0], a[1], a[2]),
        47 => recvmsg(p, a[0], a[1], a[2]),
        307 => { // sendmmsg
            let mut sent = 0u64;
            for i in 0..a[2].min(1024) {
                match sendmsg(p, a[0], a[1] + i * 64, a[3]) {
                    Ok(len) => { if let Err(e) = copy_out(p, a[1] + i * 64 + 56, &(len as u32).to_le_bytes()) { return Some(if sent > 0 { Ok(sent) } else { Err(e) }); } sent += 1; }
                    Err(e) => return Some(if sent > 0 { Ok(sent) } else { Err(e) }),
                }
            }
            Ok(sent)
        }
        48 => shutdown(p, a[0], a[1]),
        51 | 52 => names(p, a[0], a[1], a[2], n == 52),
        54 => sock(p, a[0]).map(|_| 0), // setsockopt: options are accepted; HKOS keeps its own defaults
        55 => getsockopt(p, a[0], a[1], a[2], a[3], a[4]),
        7 => { let t = a[2] as i32 as i64; poll(p, a[0], a[1], if t < 0 { None } else { Some(t as u64) }, None) }
        271 => { // ppoll(fds, nfds, timeout, sigmask, size)
            let t = if a[2] != 0 { match linux::timespec_ms(p, a[2]) { Ok(v) => Some(v), Err(e) => return Some(Err(e)) } } else { None };
            let m = if a[3] != 0 { match copy_in(p, a[3], 8) { Ok(b) => Some(u64::from_le_bytes(b[..8].try_into().unwrap())), Err(e) => return Some(Err(e)) } } else { None };
            poll(p, a[0], a[1], t, m)
        }
        23 => { // select(nfds, r, w, e, timeval)
            let t = if a[4] != 0 { match copy_in(p, a[4], 16) { Ok(b) => { let s = u64::from_le_bytes(b[..8].try_into().unwrap()); let us = u64::from_le_bytes(b[8..].try_into().unwrap()); Some(s.saturating_mul(1000) + us / 1000) } Err(e) => return Some(Err(e)) } } else { None };
            select(p, a[0], [a[1], a[2], a[3]], t, None)
        }
        270 => { // pselect6(nfds, r, w, e, timespec, {sigmask*, size})
            let t = if a[4] != 0 { match linux::timespec_ms(p, a[4]) { Ok(v) => Some(v), Err(e) => return Some(Err(e)) } } else { None };
            let m = if a[5] != 0 { match copy_in(p, a[5], 16).and_then(|b| { let mp = u64::from_le_bytes(b[..8].try_into().unwrap()); if mp == 0 { Ok(None) } else { copy_in(p, mp, 8).map(|m| Some(u64::from_le_bytes(m[..8].try_into().unwrap()))) } }) { Ok(m) => m, Err(e) => return Some(Err(e)) } } else { None };
            select(p, a[0], [a[1], a[2], a[3]], t, m)
        }
        _ => return None,
    })
}

fn socket(p: &Process, domain: u64, ty: u64, proto: u64) -> Result<u64, i64> {
    let kind = (ty & 0xf) as u16; let nb = ty & SOCK_NONBLOCK != 0;
    if ty & !(0xf | SOCK_NONBLOCK | SOCK_CLOEXEC) != 0 { return Err(EINVAL); }
    let st = match (domain as u16, kind) {
        (abi::AF_UNIX, 1 | 2 | 5) => St::New { bound: None },
        (abi::AF_INET | abi::AF_INET6, 1) if proto == 0 || proto == 6 => St::New { bound: None },
        (abi::AF_INET | abi::AF_INET6, 2) if proto == 0 || proto == 17 => St::Udp { port: 0, peer: None },
        (abi::AF_UNIX | abi::AF_INET | abi::AF_INET6, _) => return Err(EPROTONOSUPPORT),
        _ => return Err(EAFNOSUPPORT), // netlink, packet...: not provided yet
    };
    install(p, new_sock(domain as u16, kind, nb, st), ty)
}
fn socketpair(p: &Process, domain: u64, ty: u64, sv: u64) -> Result<u64, i64> {
    if domain as u16 != abi::AF_UNIX { return Err(EOPNOTSUPP); }
    let kind = (ty & 0xf) as u16; if !matches!(kind, 1 | 2 | 5) { return Err(EPROTONOSUPPORT); }
    let nb = ty & SOCK_NONBLOCK != 0;
    let ((r1, t1), (r2, t2)) = unix_pair();
    let a = install(p, new_sock(abi::AF_UNIX as u16, kind, nb, St::Unix { rx: Some(r1), tx: Some(t1), local: None }), ty)?;
    let b = match install(p, new_sock(abi::AF_UNIX as u16, kind, nb, St::Unix { rx: Some(r2), tx: Some(t2), local: None }), ty) { Ok(b) => b, Err(e) => { let _ = p.handles.lock().remove(a); return Err(e); } };
    let mut v = [0u8; 8]; v[..4].copy_from_slice(&(a as u32).to_le_bytes()); v[4..].copy_from_slice(&(b as u32).to_le_bytes());
    if let Err(e) = copy_out(p, sv, &v) { let mut t = p.handles.lock(); let _ = t.remove(a); let _ = t.remove(b); return Err(e); }
    Ok(0)
}
fn unix_name(p: &Process, a: &SockAddr) -> Result<String, i64> {
    match a { SockAddr::Unix(n) if n.starts_with('@') => Ok(n.clone()), SockAddr::Unix(n) => linux::abs_path(p, n), _ => Err(EINVAL) }
}
fn connect(p: &Process, fd: u64, ptr: u64, len: u64) -> Result<u64, i64> {
    let s = sock(p, fd)?; let a = read_addr(p, ptr, len)?;
    match (s.domain, &a) {
        (abi::AF_UNIX, SockAddr::Unix(_)) => {
            if !matches!(&*s.st.lock(), St::New { .. }) { return Err(EISCONN); }
            let name = unix_name(p, &a)?;
            let l = NAMES.lock().get(&name).cloned().ok_or(if name.starts_with('@') || crate::fs::lookup(&name).is_ok() { ECONNREFUSED } else { crate::syscall::ENOENT })?;
            let (mine, theirs) = unix_pair();
            { let mut q = l.q.lock(); if q.len() >= l.backlog { return Err(EAGAIN); } q.push_back(theirs); }
            *s.st.lock() = St::Unix { rx: Some(mine.0), tx: Some(mine.1), local: None }; Ok(0)
        }
        (abi::AF_INET | abi::AF_INET6, SockAddr::V4(..) | SockAddr::V6(..)) if s.stype == 1 => {
            if !matches!(&*s.st.lock(), St::New { .. }) { return Err(EISCONN); }
            let (addr, port) = to_addr(&a).ok_or(EINVAL)?;
            if matches!(addr, Addr::V4([127, ..])) { return Err(ECONNREFUSED); } // no loopback interface yet
            let id = crate::tcp::connect(p.pid, addr, port, 15_000)?;
            *s.st.lock() = St::Tcp { owner: p.pid, id };
            crate::kprintln!("HKOS_LINUX_SOCKET pid={} tcp-connect port={}", p.pid, port); Ok(0)
        }
        (abi::AF_INET | abi::AF_INET6, SockAddr::V4(..) | SockAddr::V6(..)) => {
            let mut g = s.st.lock(); let St::Udp { port: lp, peer } = &mut *g else { return Err(EINVAL) };
            if *lp == 0 { *lp = crate::net::udp4_bind(0).ok_or(EADDRINUSE)?; }
            *peer = Some(udp_peer(&a)?); Ok(0)
        }
        _ => Err(EAFNOSUPPORT),
    }
}
fn bind(p: &Process, fd: u64, ptr: u64, len: u64) -> Result<u64, i64> {
    let s = sock(p, fd)?; let a = read_addr(p, ptr, len)?;
    let mut g = s.st.lock();
    match (&mut *g, &a) {
        (St::New { bound }, SockAddr::Unix(_)) if s.domain == abi::AF_UNIX => {
            if bound.is_some() { return Err(EINVAL); }
            let name = unix_name(p, &a)?;
            if NAMES.lock().contains_key(&name) || (!name.starts_with('@') && crate::fs::lookup(&name).is_ok()) { return Err(EADDRINUSE); }
            *bound = Some(SockAddr::Unix(name)); Ok(0)
        }
        (St::New { bound }, SockAddr::V4(..) | SockAddr::V6(..)) => { *bound = Some(a.clone()); Ok(0) }
        (St::Udp { port, .. }, SockAddr::V4(_, want) | SockAddr::V6(_, want)) => { if *port != 0 { return Err(EINVAL); } *port = crate::net::udp4_bind(*want).ok_or(EADDRINUSE)?; Ok(0) }
        _ => Err(EINVAL),
    }
}
fn listen(p: &Process, fd: u64, backlog: u64) -> Result<u64, i64> {
    let s = sock(p, fd)?; let mut g = s.st.lock();
    match &*g {
        St::New { bound: Some(SockAddr::Unix(name)) } => {
            let name = name.clone(); let l = Arc::new(Listener { q: SpinLock::new(VecDeque::new()), backlog: (backlog as usize).clamp(1, 128) });
            let mut names = NAMES.lock(); if names.contains_key(&name) { return Err(EADDRINUSE); }
            names.insert(name.clone(), l.clone()); drop(names);
            *g = St::Listen { name, l }; Ok(0)
        }
        St::Listen { .. } => Ok(0),
        St::TcpListen { .. } => Ok(0),
        St::New { bound } if s.domain != abi::AF_UNIX && s.stype == 1 => {
            let want = match bound { Some(SockAddr::V4(_, port) | SockAddr::V6(_, port)) => *port, _ => 0 };
            let port = if want != 0 { want } else { (0..16384u16).map(|i| 32768 + (p.pid as u16).wrapping_mul(97).wrapping_add(i) % 16384).find(|&x| !crate::tcp::port_in_use(x)).ok_or(EADDRINUSE)? };
            let lid = crate::tcp::listen(p.pid, port, s.domain == abi::AF_INET6, backlog as usize)?;
            *g = St::TcpListen { owner: p.pid, lid, port };
            crate::kprintln!("HKOS_LINUX_SOCKET pid={} tcp-listen port={}", p.pid, port); Ok(0)
        }
        _ => Err(EINVAL),
    }
}
fn accept(p: &Process, fd: u64, addr: u64, lenp: u64, flags: u64) -> Result<u64, i64> {
    let s = sock(p, fd)?;
    let tl = match &*s.st.lock() { St::TcpListen { owner, lid, .. } => Some((*owner, *lid)), _ => None };
    if let Some((owner, lid)) = tl {
        loop {
            if let Some(id) = crate::tcp::accept(owner, lid, p.pid) {
                let peer = crate::tcp::endpoints(p.pid, id).map(|(_, (a, port))| abi::encode_sockaddr(&from_addr(a, port)));
                let fd = install(p, new_sock(s.domain, 1, flags & SOCK_NONBLOCK != 0, St::Tcp { owner: p.pid, id }), flags)?;
                if let Some(a) = peer { write_addr(p, addr, lenp, &a)?; }
                crate::kprintln!("HKOS_LINUX_SOCKET pid={} tcp-accept", p.pid); return Ok(fd);
            }
            if s.nonblock.load(Ordering::Relaxed) { return Err(EAGAIN); }
            if linux::interrupted() { return Err(linux::EINTR); }
            sched::sleep_ms(5);
        }
    }
    let l = match &*s.st.lock() { St::Listen { l, .. } => l.clone(), _ => return Err(EINVAL) };
    loop {
        if let Some((rx, tx)) = l.q.lock().pop_front() {
            let fd = install(p, new_sock(abi::AF_UNIX, s.stype, flags & SOCK_NONBLOCK != 0, St::Unix { rx: Some(rx), tx: Some(tx), local: None }), flags)?;
            write_addr(p, addr, lenp, &unnamed())?; return Ok(fd);
        }
        if s.nonblock.load(Ordering::Relaxed) { return Err(EAGAIN); }
        if linux::interrupted() { return Err(linux::EINTR); }
        sched::sleep_ms(5);
    }
}
fn send(p: &Process, s: &Socket, data: &[u8], dest: Option<SockAddr>, flags: u64) -> Result<u64, i64> {
    let nb = s.nonblock.load(Ordering::Relaxed) || flags & MSG_DONTWAIT != 0;
    enum T { Unix(Arc<PipeEnd>), Tcp(u64, u64), Udp(u16, Addr, u16) }
    let t = {
        let mut g = s.st.lock();
        match &mut *g {
            St::Unix { tx: Some(tx), .. } => T::Unix(tx.clone()),
            St::Unix { tx: None, .. } => return Err(-32),
            St::Tcp { owner, id } => T::Tcp(*owner, *id),
            St::Udp { port, peer } => {
                let (ip, dp) = match dest { Some(d) => udp_peer(&d)?, None => peer.ok_or(EDESTADDRREQ)? };
                if *port == 0 { *port = crate::net::udp4_bind(0).ok_or(EADDRINUSE)?; }
                T::Udp(*port, ip, dp)
            }
            _ => return Err(ENOTCONN),
        }
    };
    match t {
        T::Unix(tx) => {
            if nb && !linux::pipe_poll(&tx).1 { return Err(EAGAIN); }
            linux::pipe_write(p, &tx, data)
        }
        T::Tcp(owner, id) => {
            let mut done = 0;
            while done < data.len() {
                let n = crate::tcp::send(owner, id, &data[done..])?; done += n;
                if n == 0 { if nb { break; } if linux::interrupted() { break; } }
            }
            if done == 0 && !data.is_empty() { return Err(if nb { EAGAIN } else { linux::EINTR }); }
            Ok(done as u64)
        }
        T::Udp(sp, ip, dp) => {
            let sent = match ip {
                Addr::V4(v4) => { if data.len() > 1472 { return Err(EMSGSIZE); } crate::net::udp4_send(sp, v4, dp, data) }
                Addr::V6(v6) => { if data.len() > 1452 { return Err(EMSGSIZE); } crate::net::udp6_send(sp, &v6, dp, data) }
            };
            if !sent { return Err(ENETUNREACH); }
            Ok(data.len() as u64)
        }
    }
}
enum RecvRestore {
    Tcp,
    Udp(Addr, u16, Vec<u8>),
}

struct RecvChunk {
    data: Vec<u8>,
    from: Option<Vec<u8>>,
    restore: Option<RecvRestore>,
}

/// Push unread TCP bytes back to the front of `tcp_peek` in original order.
fn push_tcp_front(pq: &mut VecDeque<u8>, bytes: &[u8]) {
    for &b in bytes.iter().rev() {
        pq.push_front(b);
    }
}

/// Restore consumed data to `tcp_peek` / `udp_peek` when `copy_out` fails.
fn restore_unread(s: &Socket, restore: Option<RecvRestore>, unread_tcp: &[u8]) {
    match restore {
        Some(RecvRestore::Tcp) if !unread_tcp.is_empty() => {
            let mut pq = s.tcp_peek.lock();
            push_tcp_front(&mut pq, unread_tcp);
        }
        Some(RecvRestore::Udp(ip, sp, d)) => {
            s.udp_peek.lock().push_front((ip, sp, d));
        }
        _ => {}
    }
}

fn recv_chunk(p: &Process, s: &Socket, max: usize, flags: u64) -> Result<RecvChunk, i64> {
    let _ = p;
    let nb = s.nonblock.load(Ordering::Relaxed) || flags & MSG_DONTWAIT != 0;
    let peek = flags & MSG_PEEK != 0;
    enum T { Unix(Arc<PipeEnd>), Tcp(u64, u64), Udp(u16), Eof }
    let t = match &*s.st.lock() {
        St::Unix { rx: Some(rx), .. } => T::Unix(rx.clone()), St::Unix { rx: None, .. } => T::Eof,
        St::Tcp { owner, id } => T::Tcp(*owner, *id), St::Udp { port, .. } => T::Udp(*port), _ => return Err(ENOTCONN),
    };
    match t {
        T::Eof => Ok(RecvChunk { data: Vec::new(), from: None, restore: None }),
        T::Unix(rx) => {
            if nb && !linux::pipe_poll(&rx).0 { return Err(EAGAIN); }
            let d = if peek { linux::pipe_peek(&rx, max)? } else { linux::pipe_read(&rx, max)? };
            Ok(RecvChunk { data: d, from: Some(unnamed()), restore: None })
        }
        T::Tcp(owner, id) => {
            let from = crate::tcp::endpoints(owner, id).map(|(_, (a, port))| abi::encode_sockaddr(&from_addr(a, port)));
            if max == 0 { return Ok(RecvChunk { data: Vec::new(), from, restore: None }); }
            if peek {
                let mut pq = s.tcp_peek.lock();
                if pq.len() < max {
                    let want = (max - pq.len()).min(64 * 1024);
                    drop(pq);
                    let mut buf = vec![0u8; want];
                    if !s.tcp_peek.lock().is_empty() {
                        if let Ok(n) = crate::tcp::recv(owner, id, &mut buf, 0) {
                            if n > 0 { s.tcp_peek.lock().extend(&buf[..n]); }
                        }
                    } else {
                        loop {
                            match crate::tcp::recv(owner, id, &mut buf, if nb { 0 } else { 100 }) {
                                Ok(n) => {
                                    if n > 0 { s.tcp_peek.lock().extend(&buf[..n]); }
                                    break;
                                }
                                Err(-11) | Err(-110) => { if nb { return Err(EAGAIN); } if linux::interrupted() { return Err(linux::EINTR); } }
                                Err(e) => return Err(e),
                            }
                        }
                    }
                    pq = s.tcp_peek.lock();
                }
                let n = max.min(pq.len());
                let out: Vec<u8> = pq.iter().take(n).copied().collect();
                return Ok(RecvChunk { data: out, from, restore: None });
            }
            let mut out = {
                let mut pq = s.tcp_peek.lock();
                let n = max.min(pq.len());
                pq.drain(..n).collect::<Vec<u8>>()
            };
            if out.len() < max {
                let want = (max - out.len()).min(64 * 1024);
                let mut buf = vec![0u8; want];
                if !out.is_empty() {
                    if let Ok(n) = crate::tcp::recv(owner, id, &mut buf, 0) {
                        out.extend_from_slice(&buf[..n]);
                    }
                    return Ok(RecvChunk { data: out, from, restore: Some(RecvRestore::Tcp) });
                }
                loop {
                    match crate::tcp::recv(owner, id, &mut buf, if nb { 0 } else { 100 }) {
                        Ok(n) => {
                            out.extend_from_slice(&buf[..n]);
                            return Ok(RecvChunk { data: out, from, restore: Some(RecvRestore::Tcp) });
                        }
                        Err(-11) | Err(-110) => { if nb { return Err(EAGAIN); } if linux::interrupted() { return Err(linux::EINTR); } }
                        Err(e) => return Err(e),
                    }
                }
            }
            Ok(RecvChunk { data: out, from, restore: Some(RecvRestore::Tcp) })
        }
        T::Udp(port) => {
            let fmt_from = |ip: Addr, sp: u16| {
                let from = match (ip, s.domain) {
                    (Addr::V4(v4), abi::AF_INET6) => {
                        let mut m = [0u8; 16]; m[10] = 0xff; m[11] = 0xff; m[12..].copy_from_slice(&v4);
                        SockAddr::V6(m, sp)
                    }
                    _ => from_addr(ip, sp),
                };
                abi::encode_sockaddr(&from)
            };
            loop {
                {
                    let mut pq = s.udp_peek.lock();
                    if peek {
                        if let Some((ip, sp, d)) = pq.front() {
                            let n = max.min(d.len());
                            return Ok(RecvChunk { data: d[..n].to_vec(), from: Some(fmt_from(*ip, *sp)), restore: None });
                        }
                    } else if let Some((ip, sp, full_d)) = pq.pop_front() {
                        let n = max.min(full_d.len());
                        let data = full_d[..n].to_vec();
                        return Ok(RecvChunk { data, from: Some(fmt_from(ip, sp)), restore: Some(RecvRestore::Udp(ip, sp, full_d)) });
                    }
                }
                if port != 0 {
                    if let Some((ip, sp, full_d)) = crate::net::udp_take(port) {
                        let n = max.min(full_d.len());
                        let data = full_d[..n].to_vec();
                        let restore = if peek {
                            s.udp_peek.lock().push_back((ip, sp, full_d));
                            None
                        } else {
                            Some(RecvRestore::Udp(ip, sp, full_d))
                        };
                        return Ok(RecvChunk { data, from: Some(fmt_from(ip, sp)), restore });
                    }
                }
                if nb { return Err(EAGAIN); }
                if linux::interrupted() { return Err(linux::EINTR); }
                sched::sleep_ms(5);
            }
        }
    }
}
/// struct msghdr: name(8) namelen(4)+pad(4) iov(8) iovlen(8) control(8) controllen(8) flags(4).
fn iovecs(p: &Process, iov: u64, n: u64) -> Result<Vec<(u64, u64)>, i64> {
    if n > 1024 { return Err(EINVAL); }
    let b = copy_in(p, iov, n * 16)?;
    Ok((0..n as usize).map(|i| (u64::from_le_bytes(b[i * 16..i * 16 + 8].try_into().unwrap()), u64::from_le_bytes(b[i * 16 + 8..i * 16 + 16].try_into().unwrap()))).collect())
}
fn sendmsg(p: &Process, fd: u64, msg: u64, flags: u64) -> Result<u64, i64> {
    let s = sock(p, fd)?; let m = copy_in(p, msg, 56)?; let g = |o: usize| u64::from_le_bytes(m[o..o + 8].try_into().unwrap());
    let dest = if g(0) != 0 && (g(8) & 0xffff_ffff) != 0 { Some(read_addr(p, g(0), g(8) & 0xffff_ffff)?) } else { None };
    let mut data = Vec::new();
    for (b, l) in iovecs(p, g(16), g(24))? { if data.len() + l as usize > MAX_IO { return Err(EMSGSIZE); } data.extend(copy_in(p, b, l)?); }
    send(p, &s, &data, dest, flags)
}
fn recvmsg(p: &Process, fd: u64, msg: u64, flags: u64) -> Result<u64, i64> {
    let s = sock(p, fd)?; let m = copy_in(p, msg, 56)?; let g = |o: usize| u64::from_le_bytes(m[o..o + 8].try_into().unwrap());
    let iov = iovecs(p, g(16), g(24))?; let total: u64 = iov.iter().map(|v| v.1).sum();
    let chunk = recv_chunk(p, &s, (total as usize).min(MAX_IO), flags)?;
    let mut off = 0usize;
    for (b, l) in iov {
        if off >= chunk.data.len() { break; }
        let n = (l as usize).min(chunk.data.len() - off);
        if let Err(e) = copy_out(p, b, &chunk.data[off..off + n]) {
            restore_unread(&s, chunk.restore, &chunk.data[off..]);
            return Err(e);
        }
        off += n;
    }
    if g(0) != 0 {
        let cap = (g(8) & 0xffff_ffff) as usize;
        let f = chunk.from.unwrap_or_else(unnamed);
        if let Err(e) = copy_out(p, g(0), &f[..f.len().min(cap)]) {
            restore_unread(&s, chunk.restore, &chunk.data[off..]);
            return Err(e);
        }
        if let Err(e) = copy_out(p, msg + 8, &(f.len() as u32).to_le_bytes()) {
            restore_unread(&s, chunk.restore, &chunk.data[off..]);
            return Err(e);
        }
    }
    if let Err(e) = copy_out(p, msg + 40, &0u64.to_le_bytes()) {
        restore_unread(&s, chunk.restore, &chunk.data[off..]);
        return Err(e);
    }
    if let Err(e) = copy_out(p, msg + 48, &0u32.to_le_bytes()) {
        restore_unread(&s, chunk.restore, &chunk.data[off..]);
        return Err(e);
    } // no ancillary data
    Ok(chunk.data.len() as u64)
}
fn shutdown(p: &Process, fd: u64, how: u64) -> Result<u64, i64> {
    let s = sock(p, fd)?; if how > 2 { return Err(EINVAL); }
    let mut g = s.st.lock();
    match &mut *g {
        St::Unix { rx, tx, .. } => { if how != 1 { *rx = None; } if how != 0 { *tx = None; } Ok(0) }
        St::Tcp { owner, id } => { if how != 0 { let _ = crate::tcp::close(*owner, *id); } Ok(0) }
        St::Udp { .. } => Ok(0),
        _ => Err(ENOTCONN),
    }
}
fn names(p: &Process, fd: u64, addr: u64, lenp: u64, peer: bool) -> Result<u64, i64> {
    let s = sock(p, fd)?;
    let a = match &*s.st.lock() {
        St::Tcp { owner, id } => { let (l, r) = crate::tcp::endpoints(*owner, *id).ok_or(ENOTCONN)?; let (a, port) = if peer { r } else { l }; abi::encode_sockaddr(&from_addr(a, port)) }
        St::Udp { port, peer: pr } => if peer { let (ip, pp) = pr.ok_or(ENOTCONN)?; abi::encode_sockaddr(&from_addr(ip, pp)) } else if s.domain == abi::AF_INET6 { abi::encode_sockaddr(&SockAddr::V6([0; 16], *port)) } else { abi::encode_sockaddr(&SockAddr::V4(crate::net::local_ip().unwrap_or([0; 4]), *port)) },
        St::TcpListen { port, .. } if !peer => abi::encode_sockaddr(&if s.domain == abi::AF_INET6 { SockAddr::V6([0; 16], *port) } else { SockAddr::V4([0; 4], *port) }),
        St::Listen { name, .. } if !peer => abi::encode_sockaddr(&SockAddr::Unix(name.clone())),
        St::New { bound: Some(b) } if !peer => abi::encode_sockaddr(b),
        St::Unix { local, .. } => match (peer, local) { (false, Some(n)) => abi::encode_sockaddr(&SockAddr::Unix(n.clone())), _ => unnamed() },
        _ if peer => return Err(ENOTCONN),
        _ => if s.domain == abi::AF_UNIX { unnamed() } else { abi::encode_sockaddr(&SockAddr::V4([0; 4], 0)) },
    };
    write_addr(p, addr, lenp, &a)?; Ok(0)
}
fn getsockopt(p: &Process, fd: u64, level: u64, opt: u64, val: u64, lenp: u64) -> Result<u64, i64> {
    let s = sock(p, fd)?;
    let v: u32 = match (level, opt) { (1, 3) => s.stype as u32, (1, 4) => 0, (1, 7) | (1, 8) => 65536, (1, 39) => s.domain as u32, _ => 0 };
    write_addr(p, val, lenp, &v.to_le_bytes())?; Ok(0)
}

/// (readable, writable, hung up) of one Linux descriptor; None = not open.
pub fn ready(p: &Process, fd: u64) -> Option<(bool, bool, bool)> {
    let h = p.handles.lock().get(fd, 0).ok()?;
    Some(match &h.obj {
        Object::Console => (crate::console::has_input(), true, false),
        Object::File(_) => (true, true, false),
        Object::Pipe(e) => linux::pipe_poll(e),
        Object::Channel(_) => (false, false, false),
        // Native SHM has no stream I/O; event readiness observes without consuming.
        Object::Shm(_) => (false, false, false),
        Object::Event(e) => (h.rights & RIGHT_READ != 0 && e.is_signaled(), false, false),
        Object::Dev(_) => (true, true, false),
        Object::Special(s) => s.ready(p),
        Object::Socket(s) => match &*s.st.lock() {
            St::New { .. } => (false, false, false),
            St::Listen { l, .. } => (!l.q.lock().is_empty(), false, false),
            St::Unix { rx, tx, .. } => { let r = rx.as_ref().map(|e| linux::pipe_poll(e)).unwrap_or((true, false, true)); let w = tx.as_ref().map(|e| linux::pipe_poll(e)).unwrap_or((false, false, true)); (r.0, w.1, r.2 || w.2) }
            St::Tcp { owner, id } => { let (r, w, h) = crate::tcp::poll(*owner, *id); (r || !s.tcp_peek.lock().is_empty(), w, h) }
            St::Udp { port, .. } => (!s.udp_peek.lock().is_empty() || (*port != 0 && crate::net::udp4_ready(*port)), true, false),
            St::TcpListen { owner, lid, .. } => (crate::tcp::accept_ready(*owner, *lid), false, false),
        },
    })
}
pub fn read(p: &Process, s: &Socket, max: usize) -> Result<Vec<u8>, i64> { recv_chunk(p, s, max, 0).map(|v| v.data) }
pub fn write(p: &Process, s: &Socket, data: &[u8]) -> Result<u64, i64> { send(p, s, data, None, 0) }

/// Wait until `scan` finds something, the timeout passes or a signal arrives; `mask` (Linux layout)
/// replaces the signal mask meanwhile (ppoll/pselect).
fn wait_ready(timeout: Option<u64>, mask: Option<u64>, mut scan: impl FnMut() -> Result<u64, i64>) -> Result<u64, i64> {
    let old = sched::current_sig_mask();
    if let Some(m) = mask { sched::set_mask(abi::mask_to_native(m)); }
    let end = timeout.map(|t| crate::time::uptime_ms().saturating_add(t));
    let r = loop {
        match scan() { Ok(0) => {}, other => break other }
        if end.is_some_and(|e| crate::time::uptime_ms() >= e) { break Ok(0); }
        if linux::interrupted() { break Err(linux::EINTR); }
        sched::sleep_ms(5);
    };
    if mask.is_some() && r != Err(linux::EINTR) { sched::set_mask(old); }
    r
}
fn poll(p: &Process, fds: u64, nfds: u64, timeout: Option<u64>, mask: Option<u64>) -> Result<u64, i64> {
    if nfds > 4096 { return Err(EINVAL); }
    let mut b = copy_in(p, fds, nfds * 8)?;
    let n = wait_ready(timeout, mask, || {
        let mut count = 0;
        for i in 0..nfds as usize {
            let fd = i32::from_le_bytes(b[i * 8..i * 8 + 4].try_into().unwrap()); let ev = u16::from_le_bytes([b[i * 8 + 4], b[i * 8 + 5]]);
            let rev: u16 = if fd < 0 { 0 } else { match ready(p, fd as u64) {
                None => 0x20,
                Some((r, w, hup)) => (if r { ev & 0x41 } else { 0 }) | (if w { ev & 0x104 } else { 0 }) | (if hup { 0x10 } else { 0 }),
            } };
            b[i * 8 + 6..i * 8 + 8].copy_from_slice(&rev.to_le_bytes()); if rev != 0 { count += 1; }
        }
        Ok(count)
    })?;
    copy_out(p, fds, &b)?; Ok(n)
}
fn select(p: &Process, nfds: u64, sets: [u64; 3], timeout: Option<u64>, mask: Option<u64>) -> Result<u64, i64> {
    if nfds > 1024 { return Err(EINVAL); }
    let words = nfds.div_ceil(64);
    let mut inp = [vec![0u64; words as usize], vec![0u64; words as usize], vec![0u64; words as usize]];
    for k in 0..3 { if sets[k] != 0 && words > 0 { let b = copy_in(p, sets[k], words * 8)?; for w in 0..words as usize { inp[k][w] = u64::from_le_bytes(b[w * 8..w * 8 + 8].try_into().unwrap()); } } }
    for fd in 0..nfds { let bit = |k: usize| inp[k][(fd / 64) as usize] & (1 << (fd % 64)) != 0; if (bit(0) || bit(1) || bit(2)) && ready(p, fd).is_none() { return Err(EBADF); } }
    let mut out = inp.clone();
    let n = wait_ready(timeout, mask, || {
        let mut count = 0;
        for k in 0..3 { for w in out[k].iter_mut() { *w = 0; } }
        for fd in 0..nfds {
            let (wi, bi) = ((fd / 64) as usize, 1u64 << (fd % 64));
            if (inp[0][wi] | inp[1][wi] | inp[2][wi]) & bi == 0 { continue; }
            let (r, w, hup) = ready(p, fd).unwrap_or((false, false, false));
            if inp[0][wi] & bi != 0 && (r || hup) { out[0][wi] |= bi; count += 1; }
            if inp[1][wi] & bi != 0 && w { out[1][wi] |= bi; count += 1; }
        }
        Ok(count)
    })?;
    for k in 0..3 { if sets[k] != 0 && words > 0 { let b: Vec<u8> = out[k].iter().flat_map(|w| w.to_le_bytes()).collect(); copy_out(p, sets[k], &b)?; } }
    Ok(n)
}
