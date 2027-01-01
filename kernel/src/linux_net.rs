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
use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use hkos_kernel::linux_abi::{self as abi, SockAddr};
use hkos_kernel::net6::Addr;

const ENOTSOCK: i64 = -88; const EAFNOSUPPORT: i64 = -97; const EPROTONOSUPPORT: i64 = -93; const EOPNOTSUPP: i64 = -95;
const ENOPROTOOPT: i64 = -92;
const EADDRINUSE: i64 = -98; const ENOTCONN: i64 = -107; const EISCONN: i64 = -106; const ECONNREFUSED: i64 = -111;
const EDESTADDRREQ: i64 = -89; const ENETUNREACH: i64 = -101; const EMSGSIZE: i64 = -90;
const MSG_PEEK: u64 = 2; const MSG_CTRUNC: u32 = 0x8; const MSG_TRUNC: u32 = 0x20;
const MSG_DONTWAIT: u64 = 0x40; const MSG_CMSG_CLOEXEC: u64 = 0x4000_0000;
const SOCK_NONBLOCK: u64 = 0x800; const SOCK_CLOEXEC: u64 = 0x80000;
const MAX_IO: usize = 1 << 20;
const MAX_CMSG: usize = 4096;
const MAX_SCM_RIGHTS: usize = 16;
const CMSG_QUEUE_CAP: usize = 64;
const UNIX_MSG_MAX_PACKETS: usize = 64;
const UNIX_MSG_MAX_BYTES: usize = 256 * 1024;

type CmsgQueue = Arc<SpinLock<VecDeque<Vec<Handle>>>>;
fn cmsg_pair() -> (CmsgQueue, CmsgQueue) {
    (Arc::new(SpinLock::new(VecDeque::new())), Arc::new(SpinLock::new(VecDeque::new())))
}

struct UnixMsgQueue {
    q: VecDeque<Vec<u8>>,
    bytes: usize,
    closed: bool,
}
struct UnixMsgEnd {
    q: Arc<SpinLock<UnixMsgQueue>>,
    write: bool,
}
impl Drop for UnixMsgEnd {
    fn drop(&mut self) {
        if self.write {
            self.q.lock().closed = true;
        }
    }
}
fn unix_msg_pair() -> ((Arc<UnixMsgEnd>, Arc<UnixMsgEnd>), (Arc<UnixMsgEnd>, Arc<UnixMsgEnd>)) {
    let q1 = Arc::new(SpinLock::new(UnixMsgQueue { q: VecDeque::new(), bytes: 0, closed: false }));
    let q2 = Arc::new(SpinLock::new(UnixMsgQueue { q: VecDeque::new(), bytes: 0, closed: false }));
    (
        (Arc::new(UnixMsgEnd { q: q1.clone(), write: false }), Arc::new(UnixMsgEnd { q: q2.clone(), write: true })),
        (Arc::new(UnixMsgEnd { q: q2, write: false }), Arc::new(UnixMsgEnd { q: q1, write: true })),
    )
}

struct LoopTcpConn {
    rx: Arc<PipeEnd>,
    tx: Arc<PipeEnd>,
    local: ([u8; 4], u16),
    peer: ([u8; 4], u16),
}
struct LoopTcpListener {
    bind_ip: Option<[u8; 4]>,
    port: u16,
    q: SpinLock<VecDeque<LoopTcpConn>>,
    backlog: usize,
}
static LOOP_TCP_LISTENERS: SpinLock<BTreeMap<u64, Arc<LoopTcpListener>>> = SpinLock::new(BTreeMap::new());
static NEXT_LOOP_LID: AtomicU64 = AtomicU64::new(1);
static NEXT_LOOP_PORT: AtomicU16 = AtomicU16::new(0);
static LOOP_UDP_QUEUES: SpinLock<BTreeMap<u16, (Option<[u8; 4]>, VecDeque<(Addr, u16, Vec<u8>)>)>> = SpinLock::new(BTreeMap::new());

fn alloc_loop_port() -> u16 {
    49152 + (NEXT_LOOP_PORT.fetch_add(1, Ordering::Relaxed) % 16384)
}
fn loop_tcp_port_conflict(bind_ip: Option<[u8; 4]>, port: u16) -> bool {
    LOOP_TCP_LISTENERS.lock().values().any(|l| {
        l.port == port && (l.bind_ip.is_none() || bind_ip.is_none() || l.bind_ip == bind_ip)
    })
}
fn loop_udp_ready(port: u16) -> bool {
    LOOP_UDP_QUEUES.lock().get(&port).is_some_and(|(_, q)| !q.is_empty())
}
fn loop_udp_take(port: u16) -> Option<(Addr, u16, Vec<u8>)> {
    LOOP_UDP_QUEUES.lock().get_mut(&port).and_then(|(_, q)| q.pop_front())
}

#[derive(Clone, Copy)]
struct PeerCred {
    pid: i32,
    uid: u32,
    gid: u32,
}
impl PeerCred {
    fn from_proc(p: &Process) -> Self {
        Self { pid: p.pid as i32, uid: p.uid, gid: p.gid }
    }
    fn none() -> Self {
        Self { pid: 0, uid: u32::MAX, gid: u32::MAX }
    }
    fn to_le_bytes(self) -> [u8; 12] {
        let mut b = [0u8; 12];
        b[0..4].copy_from_slice(&self.pid.to_le_bytes());
        b[4..8].copy_from_slice(&self.uid.to_le_bytes());
        b[8..12].copy_from_slice(&self.gid.to_le_bytes());
        b
    }
}

struct Listener { q: SpinLock<VecDeque<(Arc<PipeEnd>, Arc<PipeEnd>, CmsgQueue, CmsgQueue, PeerCred)>>, cred: PeerCred, backlog: usize }
static NAMES: SpinLock<BTreeMap<String, Arc<Listener>>> = SpinLock::new(BTreeMap::new());

enum St {
    New { bound: Option<SockAddr> },
    Listen { name: String, l: Arc<Listener> },
    Unix { rx: Option<Arc<PipeEnd>>, tx: Option<Arc<PipeEnd>>, rx_cmsg: CmsgQueue, tx_cmsg: CmsgQueue, local: Option<String>, peer_cred: PeerCred, wayland: Option<Arc<crate::wayland_srv::WaylandConn>>, x11: Option<Arc<crate::x11_srv::X11Conn>> },
    UnixMsg { rx: Option<Arc<UnixMsgEnd>>, tx: Option<Arc<UnixMsgEnd>>, rx_cmsg: CmsgQueue, tx_cmsg: CmsgQueue, local: Option<String>, peer_cred: PeerCred },
    Tcp { owner: u64, id: u64 },
    LoopTcp { rx: Option<Arc<PipeEnd>>, tx: Option<Arc<PipeEnd>>, local: ([u8; 4], u16), peer: ([u8; 4], u16) },
    TcpListen { owner: u64, lid: u64, loop_lid: u64, port: u16, bind_ip: Option<[u8; 4]> },
    Udp { port: u16, bind_ip: Option<[u8; 4]>, peer: Option<(Addr, u16)> },
}
pub struct Socket { pub domain: u16, pub stype: u16, pub nonblock: AtomicBool, st: SpinLock<St>, tcp_peek: SpinLock<VecDeque<u8>>, udp_peek: SpinLock<VecDeque<(Addr, u16, Vec<u8>)>> }
impl Drop for Socket {
    fn drop(&mut self) {
        match &*self.st.lock() {
            St::Listen { name, .. } => { NAMES.lock().remove(name); }
            St::Tcp { owner, id } => { let _ = crate::tcp::close(*owner, *id); }
            St::TcpListen { owner, lid, loop_lid, .. } => {
                if *lid != 0 { crate::tcp::unlisten(*owner, *lid); }
                if *loop_lid != 0 { LOOP_TCP_LISTENERS.lock().remove(loop_lid); }
            }
            St::Udp { port, .. } if *port != 0 => {
                LOOP_UDP_QUEUES.lock().remove(port);
                crate::net::udp4_unbind(*port);
            }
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
                    restore_unread(&s, chunk.restore, &chunk.data, chunk.cmsg);
                    return Err(e);
                }
                if let Some(f) = chunk.from {
                    if let Err(e) = write_addr(p, a[4], a[5], &f) {
                        restore_unread(&s, chunk.restore, &chunk.data, chunk.cmsg);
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
        (abi::AF_INET | abi::AF_INET6, 2) if proto == 0 || proto == 17 => St::Udp { port: 0, bind_ip: None, peer: None },
        (abi::AF_UNIX | abi::AF_INET | abi::AF_INET6, _) => return Err(EPROTONOSUPPORT),
        _ => return Err(EAFNOSUPPORT), // netlink, packet...: not provided yet
    };
    install(p, new_sock(domain as u16, kind, nb, st), ty)
}
fn socketpair(p: &Process, domain: u64, ty: u64, sv: u64) -> Result<u64, i64> {
    if domain as u16 != abi::AF_UNIX { return Err(EOPNOTSUPP); }
    let kind = (ty & 0xf) as u16; if !matches!(kind, 1 | 2 | 5) { return Err(EPROTONOSUPPORT); }
    let nb = ty & SOCK_NONBLOCK != 0;
    let (cmsg1, cmsg2) = cmsg_pair();
    let cred = PeerCred::from_proc(p);
    let (sa, sb) = if kind == 1 {
        let ((r1, t1), (r2, t2)) = unix_pair();
        (
            St::Unix { rx: Some(r1), tx: Some(t1), rx_cmsg: cmsg1.clone(), tx_cmsg: cmsg2.clone(), local: None, peer_cred: cred, wayland: None, x11: None },
            St::Unix { rx: Some(r2), tx: Some(t2), rx_cmsg: cmsg2, tx_cmsg: cmsg1, local: None, peer_cred: cred, wayland: None, x11: None },
        )
    } else {
        let ((r1, t1), (r2, t2)) = unix_msg_pair();
        (
            St::UnixMsg { rx: Some(r1), tx: Some(t1), rx_cmsg: cmsg1.clone(), tx_cmsg: cmsg2.clone(), local: None, peer_cred: cred },
            St::UnixMsg { rx: Some(r2), tx: Some(t2), rx_cmsg: cmsg2, tx_cmsg: cmsg1, local: None, peer_cred: cred },
        )
    };
    let a = install(p, new_sock(abi::AF_UNIX as u16, kind, nb, sa), ty)?;
    let b = match install(p, new_sock(abi::AF_UNIX as u16, kind, nb, sb), ty) { Ok(b) => b, Err(e) => { let _ = p.handles.lock().remove(a); return Err(e); } };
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
            if let Some(l) = NAMES.lock().get(&name).cloned() {
                let (mine, theirs) = unix_pair();
                let (cmsg1, cmsg2) = cmsg_pair();
                { let mut q = l.q.lock(); if q.len() >= l.backlog { return Err(EAGAIN); } q.push_back((theirs.0, theirs.1, cmsg2.clone(), cmsg1.clone(), PeerCred::from_proc(p))); }
                *s.st.lock() = St::Unix { rx: Some(mine.0), tx: Some(mine.1), rx_cmsg: cmsg1, tx_cmsg: cmsg2, local: None, peer_cred: l.cred, wayland: None, x11: None };
                Ok(0)
            } else if name == crate::wayland_srv::WAYLAND_SOCKET_PATH {
                let (mine, theirs) = unix_pair();
                let (cmsg1, cmsg2) = cmsg_pair();
                let conn = crate::wayland_srv::WaylandConn::new(theirs.0, theirs.1, cmsg2.clone());
                let cred = PeerCred { pid: 0, uid: 1000, gid: 1000 };
                *s.st.lock() = St::Unix { rx: Some(mine.0), tx: Some(mine.1), rx_cmsg: cmsg1, tx_cmsg: cmsg2, local: None, peer_cred: cred, wayland: Some(conn), x11: None };
                Ok(0)
            } else if crate::x11_srv::is_x11_socket_path(&name) {
                let (mine, theirs) = unix_pair();
                let (cmsg1, cmsg2) = cmsg_pair();
                let conn = crate::x11_srv::X11Conn::new(theirs.0, theirs.1);
                let cred = PeerCred { pid: 0, uid: 1000, gid: 1000 };
                *s.st.lock() = St::Unix { rx: Some(mine.0), tx: Some(mine.1), rx_cmsg: cmsg1, tx_cmsg: cmsg2, local: None, peer_cred: cred, wayland: None, x11: Some(conn) };
                Ok(0)
            } else {
                Err(if name.starts_with('@') || crate::fs::lookup(&name).is_ok() { ECONNREFUSED } else { crate::syscall::ENOENT })
            }
        }
        (abi::AF_INET | abi::AF_INET6, SockAddr::V4(..) | SockAddr::V6(..)) if s.stype == 1 => {
            if !matches!(&*s.st.lock(), St::New { .. }) { return Err(EISCONN); }
            let (addr, port) = to_addr(&a).ok_or(EINVAL)?;
            let loop_v4 = match addr {
                Addr::V4(ip) if ip[0] == 127 => Some(ip),
                Addr::V6(ip) if ip[..10] == [0; 10] && ip[10..12] == [0xff, 0xff] && ip[12] == 127 => Some([ip[12], ip[13], ip[14], ip[15]]),
                _ => None,
            };
            if let Some(ip) = loop_v4 {
                let listener = {
                    let g = LOOP_TCP_LISTENERS.lock();
                    g.values().find(|l| l.port == port && l.bind_ip == Some(ip)).cloned()
                        .or_else(|| g.values().find(|l| l.port == port && l.bind_ip.is_none()).cloned())
                }.ok_or(ECONNREFUSED)?;
                let ((r1, t1), (r2, t2)) = unix_pair();
                let cport = alloc_loop_port();
                let client_ip = [127, 0, 0, 1];
                {
                    let mut q = listener.q.lock();
                    if q.len() >= listener.backlog { return Err(ECONNREFUSED); }
                    q.push_back(LoopTcpConn { rx: r2, tx: t2, local: (ip, port), peer: (client_ip, cport) });
                }
                *s.st.lock() = St::LoopTcp { rx: Some(r1), tx: Some(t1), local: (client_ip, cport), peer: (ip, port) };
                return Ok(0);
            }
            let id = crate::tcp::connect(p.pid, addr, port, 15_000)?;
            *s.st.lock() = St::Tcp { owner: p.pid, id };
            crate::kprintln!("HKOS_LINUX_SOCKET pid={} tcp-connect port={}", p.pid, port); Ok(0)
        }
        (abi::AF_INET | abi::AF_INET6, SockAddr::V4(..) | SockAddr::V6(..)) => {
            let mut g = s.st.lock(); let St::Udp { port: lp, bind_ip, peer } = &mut *g else { return Err(EINVAL) };
            if *lp == 0 {
                let np = crate::net::udp4_bind(0).ok_or(EADDRINUSE)?;
                *lp = np;
                LOOP_UDP_QUEUES.lock().insert(np, (*bind_ip, VecDeque::new()));
            }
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
        (St::Udp { port, bind_ip, .. }, SockAddr::V4(ip, want)) => {
            if *port != 0 { return Err(EINVAL); }
            let np = crate::net::udp4_bind(*want).ok_or(EADDRINUSE)?;
            let bip = if *ip == [0, 0, 0, 0] { None } else { Some(*ip) };
            *port = np;
            *bind_ip = bip;
            LOOP_UDP_QUEUES.lock().insert(np, (bip, VecDeque::new()));
            Ok(0)
        }
        (St::Udp { port, bind_ip, .. }, SockAddr::V6(ip, want)) => {
            if *port != 0 { return Err(EINVAL); }
            let np = crate::net::udp4_bind(*want).ok_or(EADDRINUSE)?;
            let bip = if ip[..10] == [0; 10] && ip[10..12] == [0xff, 0xff] {
                let v4 = [ip[12], ip[13], ip[14], ip[15]];
                if v4 == [0, 0, 0, 0] { None } else { Some(v4) }
            } else { None };
            *port = np;
            *bind_ip = bip;
            LOOP_UDP_QUEUES.lock().insert(np, (bip, VecDeque::new()));
            Ok(0)
        }
        _ => Err(EINVAL),
    }
}
fn listen(p: &Process, fd: u64, backlog: u64) -> Result<u64, i64> {
    let s = sock(p, fd)?; let mut g = s.st.lock();
    match &*g {
        St::New { bound: Some(SockAddr::Unix(name)) } => {
            let name = name.clone(); let l = Arc::new(Listener { q: SpinLock::new(VecDeque::new()), cred: PeerCred::from_proc(p), backlog: (backlog as usize).clamp(1, 128) });
            let mut names = NAMES.lock(); if names.contains_key(&name) { return Err(EADDRINUSE); }
            names.insert(name.clone(), l.clone()); drop(names);
            *g = St::Listen { name, l }; Ok(0)
        }
        St::Listen { .. } => Ok(0),
        St::TcpListen { .. } => Ok(0),
        St::New { bound } if s.domain != abi::AF_UNIX && s.stype == 1 => {
            let (bind_ip, want) = match bound {
                Some(SockAddr::V4(ip, port)) => (if *ip == [0, 0, 0, 0] { None } else { Some(*ip) }, *port),
                Some(SockAddr::V6(ip, port)) => {
                    if *ip == [0; 16] { (None, *port) }
                    else if ip[..10] == [0; 10] && ip[10..12] == [0xff, 0xff] {
                        let v4 = [ip[12], ip[13], ip[14], ip[15]];
                        (if v4 == [0, 0, 0, 0] { None } else { Some(v4) }, *port)
                    } else { (None, *port) }
                }
                _ => (None, 0),
            };
            let is_loop_only = matches!(bind_ip, Some([127, ..]));
            let is_wildcard = bind_ip.is_none();
            let port = if want != 0 {
                if (!is_loop_only && crate::tcp::port_in_use(want)) || ((is_loop_only || is_wildcard) && loop_tcp_port_conflict(bind_ip, want)) {
                    return Err(EADDRINUSE);
                }
                want
            } else {
                (0..16384u16)
                    .map(|i| 32768 + (p.pid as u16).wrapping_mul(97).wrapping_add(i) % 16384)
                    .find(|&x| !crate::tcp::port_in_use(x) && !loop_tcp_port_conflict(bind_ip, x))
                    .ok_or(EADDRINUSE)?
            };
            let lid = if is_loop_only { 0 } else { crate::tcp::listen(p.pid, port, s.domain == abi::AF_INET6, backlog as usize)? };
            let loop_lid = if is_loop_only || is_wildcard {
                let id = NEXT_LOOP_LID.fetch_add(1, Ordering::Relaxed);
                let l = Arc::new(LoopTcpListener {
                    bind_ip,
                    port,
                    q: SpinLock::new(VecDeque::new()),
                    backlog: (backlog as usize).clamp(1, 128),
                });
                LOOP_TCP_LISTENERS.lock().insert(id, l);
                id
            } else { 0 };
            *g = St::TcpListen { owner: p.pid, lid, loop_lid, port, bind_ip };
            crate::kprintln!("HKOS_LINUX_SOCKET pid={} tcp-listen port={}", p.pid, port); Ok(0)
        }
        _ => Err(EINVAL),
    }
}
fn accept(p: &Process, fd: u64, addr: u64, lenp: u64, flags: u64) -> Result<u64, i64> {
    let s = sock(p, fd)?;
    let tl = match &*s.st.lock() { St::TcpListen { owner, lid, loop_lid, .. } => Some((*owner, *lid, *loop_lid)), _ => None };
    if let Some((owner, lid, loop_lid)) = tl {
        loop {
            if lid != 0 {
                if let Some(id) = crate::tcp::accept(owner, lid, p.pid) {
                    let peer = crate::tcp::endpoints(p.pid, id).map(|(_, (a, port))| abi::encode_sockaddr(&from_addr(a, port)));
                    let fd = install(p, new_sock(s.domain, 1, flags & SOCK_NONBLOCK != 0, St::Tcp { owner: p.pid, id }), flags)?;
                    if let Some(a) = peer { write_addr(p, addr, lenp, &a)?; }
                    crate::kprintln!("HKOS_LINUX_SOCKET pid={} tcp-accept", p.pid); return Ok(fd);
                }
            }
            if loop_lid != 0 {
                let conn = LOOP_TCP_LISTENERS.lock().get(&loop_lid).and_then(|l| l.q.lock().pop_front());
                if let Some(c) = conn {
                    let peer = abi::encode_sockaddr(&SockAddr::V4(c.peer.0, c.peer.1));
                    let fd = install(p, new_sock(s.domain, 1, flags & SOCK_NONBLOCK != 0, St::LoopTcp {
                        rx: Some(c.rx), tx: Some(c.tx), local: c.local, peer: c.peer,
                    }), flags)?;
                    write_addr(p, addr, lenp, &peer)?;
                    return Ok(fd);
                }
            }
            if s.nonblock.load(Ordering::Relaxed) { return Err(EAGAIN); }
            if linux::interrupted() { return Err(linux::EINTR); }
            sched::sleep_ms(5);
        }
    }
    let l = match &*s.st.lock() { St::Listen { l, .. } => l.clone(), _ => return Err(EINVAL) };
    loop {
        if let Some((rx, tx, rx_cmsg, tx_cmsg, peer_cred)) = l.q.lock().pop_front() {
            let fd = install(p, new_sock(abi::AF_UNIX, s.stype, flags & SOCK_NONBLOCK != 0, St::Unix { rx: Some(rx), tx: Some(tx), rx_cmsg, tx_cmsg, local: None, peer_cred, wayland: None, x11: None }), flags)?;
            write_addr(p, addr, lenp, &unnamed())?; return Ok(fd);
        }
        if s.nonblock.load(Ordering::Relaxed) { return Err(EAGAIN); }
        if linux::interrupted() { return Err(linux::EINTR); }
        sched::sleep_ms(5);
    }
}
fn send(p: &Process, s: &Socket, data: &[u8], dest: Option<SockAddr>, flags: u64) -> Result<u64, i64> {
    send_inner(p, s, data, dest, flags, true)
}
fn send_inner(p: &Process, s: &Socket, data: &[u8], dest: Option<SockAddr>, flags: u64, pump_wl: bool) -> Result<u64, i64> {
    let nb = s.nonblock.load(Ordering::Relaxed) || flags & MSG_DONTWAIT != 0;
    enum T {
        Unix(Arc<PipeEnd>, Option<Arc<crate::wayland_srv::WaylandConn>>, Option<Arc<crate::x11_srv::X11Conn>>),
        UnixMsg(Arc<UnixMsgEnd>),
        Tcp(u64, u64),
        Udp(u16, Option<[u8; 4]>, Addr, u16),
    }
    let t = {
        let mut g = s.st.lock();
        match &mut *g {
            St::Unix { tx: Some(tx), wayland, x11, .. } => T::Unix(tx.clone(), wayland.clone(), x11.clone()),
            St::LoopTcp { tx: Some(tx), .. } => T::Unix(tx.clone(), None, None),
            St::Unix { tx: None, .. } | St::LoopTcp { tx: None, .. } => return Err(-32),
            St::UnixMsg { tx: Some(tx), .. } => T::UnixMsg(tx.clone()),
            St::UnixMsg { tx: None, .. } => return Err(-32),
            St::Tcp { owner, id } => T::Tcp(*owner, *id),
            St::Udp { port, bind_ip, peer } => {
                let (ip, dp) = match dest { Some(d) => udp_peer(&d)?, None => peer.ok_or(EDESTADDRREQ)? };
                if *port == 0 {
                    let np = crate::net::udp4_bind(0).ok_or(EADDRINUSE)?;
                    *port = np;
                    LOOP_UDP_QUEUES.lock().insert(np, (*bind_ip, VecDeque::new()));
                }
                T::Udp(*port, *bind_ip, ip, dp)
            }
            _ => return Err(ENOTCONN),
        }
    };
    match t {
        T::Unix(tx, wl, x11) => {
            // The X11 server runs synchronously on this sender. A blocking
            // pipe_write of a large image would wait for its own future pump.
            // Drain between chunks and keep partial protocol frames in rx_buf.
            if let Some(conn) = x11 {
                let mut sent = 0;
                while sent < data.len() {
                    let n = linux::pipe_try_write(&tx, &data[sent..]);
                    conn.pump(p);
                    if n == 0 {
                        if sent != 0 { break; }
                        if linux::pipe_poll(&tx).2 { return Err(-32); }
                        if nb { return Err(EAGAIN); }
                        continue;
                    }
                    sent += n;
                }
                return Ok(sent as u64);
            }
            if nb && !linux::pipe_poll(&tx).1 { return Err(EAGAIN); }
            let n = linux::pipe_write(p, &tx, data)?;
            if pump_wl {
                if let Some(conn) = wl { conn.pump(p); }
            }
            Ok(n)
        }
        T::UnixMsg(tx) => {
            if data.len() > UNIX_MSG_MAX_BYTES { return Err(EMSGSIZE); }
            loop {
                {
                    let mut q = tx.q.lock();
                    if q.closed {
                        let _ = sched::signal_process(p.pid, 13);
                        return Err(-32);
                    }
                    if q.q.len() < UNIX_MSG_MAX_PACKETS && q.bytes + data.len() <= UNIX_MSG_MAX_BYTES {
                        q.q.push_back(data.to_vec());
                        q.bytes += data.len();
                        return Ok(data.len() as u64);
                    }
                }
                if nb { return Err(EAGAIN); }
                if linux::interrupted() { return Err(linux::EINTR); }
                sched::sleep_ms(5);
            }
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
        T::Udp(sp, bind_ip, ip, dp) => {
            if let Addr::V4(v4) = ip {
                if v4[0] == 127 {
                    if data.len() > 65507 { return Err(EMSGSIZE); }
                    let src_ip = bind_ip.filter(|x| x[0] == 127).unwrap_or([127, 0, 0, 1]);
                    if let Some((dst_bind, q)) = LOOP_UDP_QUEUES.lock().get_mut(&dp) {
                        if (dst_bind.is_none() || *dst_bind == Some(v4)) && q.len() < 128 {
                            q.push_back((Addr::V4(src_ip), sp, data.to_vec()));
                        }
                    }
                    return Ok(data.len() as u64);
                }
            }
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
    UnixMsg(Arc<UnixMsgEnd>, Vec<u8>),
}

struct RecvChunk {
    data: Vec<u8>,
    from: Option<Vec<u8>>,
    restore: Option<RecvRestore>,
    truncated: bool,
    cmsg: Vec<Handle>,
}

/// Push unread TCP bytes back to the front of `tcp_peek` in original order.
fn push_tcp_front(pq: &mut VecDeque<u8>, bytes: &[u8]) {
    for &b in bytes.iter().rev() {
        pq.push_front(b);
    }
}

/// Restore consumed data to `tcp_peek` / `udp_peek` / `UnixMsgEnd` when `copy_out` fails.
fn restore_unread(s: &Socket, restore: Option<RecvRestore>, unread_tcp: &[u8], cmsg: Vec<Handle>) {
    match restore {
        Some(RecvRestore::Tcp) if !unread_tcp.is_empty() => {
            let mut pq = s.tcp_peek.lock();
            push_tcp_front(&mut pq, unread_tcp);
        }
        Some(RecvRestore::Udp(ip, sp, d)) => {
            s.udp_peek.lock().push_front((ip, sp, d));
        }
        Some(RecvRestore::UnixMsg(rx, pkt)) => {
            let mut q = rx.q.lock();
            q.bytes += pkt.len();
            q.q.push_front(pkt);
        }
        _ => {}
    }
    if !cmsg.is_empty() {
        let rx_cmsg = match &*s.st.lock() {
            St::Unix { rx_cmsg, .. } | St::UnixMsg { rx_cmsg, .. } => Some(rx_cmsg.clone()),
            _ => None,
        };
        if let Some(q) = rx_cmsg {
            q.lock().push_front(cmsg);
        }
    }
}

fn take_unix_cmsg(s: &Socket, peek: bool) -> Vec<Handle> {
    let rx_cmsg = match &*s.st.lock() {
        St::Unix { rx_cmsg, .. } | St::UnixMsg { rx_cmsg, .. } => Some(rx_cmsg.clone()),
        _ => None,
    };
    let Some(q) = rx_cmsg else { return Vec::new() };
    let mut g = q.lock();
    if peek { g.front().cloned().unwrap_or_default() } else { g.pop_front().unwrap_or_default() }
}

fn recv_chunk(p: &Process, s: &Socket, max: usize, flags: u64) -> Result<RecvChunk, i64> {
    let _ = p;
    let nb = s.nonblock.load(Ordering::Relaxed) || flags & MSG_DONTWAIT != 0;
    let peek = flags & MSG_PEEK != 0;
    enum T {
        Unix(Arc<PipeEnd>),
        UnixMsg(Arc<UnixMsgEnd>),
        LoopTcp(Arc<PipeEnd>, ([u8; 4], u16)),
        Tcp(u64, u64),
        Udp(u16),
        Eof,
    }
    let t = match &*s.st.lock() {
        St::Unix { rx: Some(rx), .. } => T::Unix(rx.clone()),
        St::UnixMsg { rx: Some(rx), .. } => T::UnixMsg(rx.clone()),
        St::LoopTcp { rx: Some(rx), peer, .. } => T::LoopTcp(rx.clone(), *peer),
        St::Unix { rx: None, .. } | St::UnixMsg { rx: None, .. } | St::LoopTcp { rx: None, .. } => T::Eof,
        St::Tcp { owner, id } => T::Tcp(*owner, *id),
        St::Udp { port, .. } => T::Udp(*port),
        _ => return Err(ENOTCONN),
    };
    match t {
        T::Eof => Ok(RecvChunk { data: Vec::new(), from: None, restore: None, truncated: false, cmsg: Vec::new() }),
        T::Unix(rx) => {
            if nb && !linux::pipe_poll(&rx).0 { return Err(EAGAIN); }
            let d = if peek { linux::pipe_peek(&rx, max)? } else { linux::pipe_read(&rx, max)? };
            let cmsg = if !d.is_empty() || !take_unix_cmsg_empty(s) { take_unix_cmsg(s, peek) } else { Vec::new() };
            Ok(RecvChunk { data: d, from: Some(unnamed()), restore: None, truncated: false, cmsg })
        }
        T::UnixMsg(rx) => {
            loop {
                {
                    let mut q = rx.q.lock();
                    if peek {
                        if let Some(pkt) = q.q.front() {
                            let n = max.min(pkt.len());
                            let data = pkt[..n].to_vec();
                            let truncated = pkt.len() > max;
                            drop(q);
                            let cmsg = take_unix_cmsg(s, true);
                            return Ok(RecvChunk { data, from: Some(unnamed()), restore: None, truncated, cmsg });
                        }
                    } else if let Some(pkt) = q.q.pop_front() {
                        q.bytes -= pkt.len();
                        let n = max.min(pkt.len());
                        let data = pkt[..n].to_vec();
                        let truncated = pkt.len() > max;
                        drop(q);
                        let cmsg = take_unix_cmsg(s, false);
                        return Ok(RecvChunk { data, from: Some(unnamed()), restore: Some(RecvRestore::UnixMsg(rx, pkt)), truncated, cmsg });
                    }
                    if q.closed {
                        return Ok(RecvChunk { data: Vec::new(), from: None, restore: None, truncated: false, cmsg: Vec::new() });
                    }
                    if nb { return Err(EAGAIN); }
                }
                if linux::interrupted() { return Err(linux::EINTR); }
                sched::sleep_ms(5);
            }
        }
        T::LoopTcp(rx, peer) => {
            if nb && !linux::pipe_poll(&rx).0 { return Err(EAGAIN); }
            let d = if peek { linux::pipe_peek(&rx, max)? } else { linux::pipe_read(&rx, max)? };
            let from = abi::encode_sockaddr(&SockAddr::V4(peer.0, peer.1));
            Ok(RecvChunk { data: d, from: Some(from), restore: None, truncated: false, cmsg: Vec::new() })
        }
        T::Tcp(owner, id) => {
            let from = crate::tcp::endpoints(owner, id).map(|(_, (a, port))| abi::encode_sockaddr(&from_addr(a, port)));
            if max == 0 { return Ok(RecvChunk { data: Vec::new(), from, restore: None, truncated: false, cmsg: Vec::new() }); }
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
                return Ok(RecvChunk { data: out, from, restore: None, truncated: false, cmsg: Vec::new() });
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
                    return Ok(RecvChunk { data: out, from, restore: Some(RecvRestore::Tcp), truncated: false, cmsg: Vec::new() });
                }
                loop {
                    match crate::tcp::recv(owner, id, &mut buf, if nb { 0 } else { 100 }) {
                        Ok(n) => {
                            out.extend_from_slice(&buf[..n]);
                            return Ok(RecvChunk { data: out, from, restore: Some(RecvRestore::Tcp), truncated: false, cmsg: Vec::new() });
                        }
                        Err(-11) | Err(-110) => { if nb { return Err(EAGAIN); } if linux::interrupted() { return Err(linux::EINTR); } }
                        Err(e) => return Err(e),
                    }
                }
            }
            Ok(RecvChunk { data: out, from, restore: Some(RecvRestore::Tcp), truncated: false, cmsg: Vec::new() })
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
                            return Ok(RecvChunk { data: d[..n].to_vec(), from: Some(fmt_from(*ip, *sp)), restore: None, truncated: d.len() > max, cmsg: Vec::new() });
                        }
                    } else if let Some((ip, sp, full_d)) = pq.pop_front() {
                        let n = max.min(full_d.len());
                        let data = full_d[..n].to_vec();
                        let truncated = full_d.len() > max;
                        return Ok(RecvChunk { data, from: Some(fmt_from(ip, sp)), restore: Some(RecvRestore::Udp(ip, sp, full_d)), truncated, cmsg: Vec::new() });
                    }
                }
                if port != 0 {
                    if let Some((ip, sp, full_d)) = loop_udp_take(port).or_else(|| crate::net::udp_take(port)) {
                        let n = max.min(full_d.len());
                        let data = full_d[..n].to_vec();
                        let truncated = full_d.len() > max;
                        let restore = if peek {
                            s.udp_peek.lock().push_back((ip, sp, full_d));
                            None
                        } else {
                            Some(RecvRestore::Udp(ip, sp, full_d))
                        };
                        return Ok(RecvChunk { data, from: Some(fmt_from(ip, sp)), restore, truncated, cmsg: Vec::new() });
                    }
                }
                if nb { return Err(EAGAIN); }
                if linux::interrupted() { return Err(linux::EINTR); }
                sched::sleep_ms(5);
            }
        }
    }
}
fn take_unix_cmsg_empty(s: &Socket) -> bool {
    match &*s.st.lock() {
        St::Unix { rx_cmsg, .. } | St::UnixMsg { rx_cmsg, .. } => rx_cmsg.lock().is_empty(),
        _ => true,
    }
}
fn is_compat32(p: &Process) -> bool {
    p.linux.lock().as_ref().is_some_and(|s| s.compat32)
}
struct MsgHdr {
    name: u64,
    namelen: u64,
    iov: u64,
    iovlen: u64,
    control: u64,
    controllen: u64,
}
fn read_msghdr(p: &Process, msg: u64, compat32: bool) -> Result<MsgHdr, i64> {
    if compat32 {
        let m = copy_in(p, msg, 28)?;
        let g = |o: usize| u32::from_le_bytes(m[o..o + 4].try_into().unwrap()) as u64;
        Ok(MsgHdr { name: g(0), namelen: g(4), iov: g(8), iovlen: g(12), control: g(16), controllen: g(20) })
    } else {
        let m = copy_in(p, msg, 56)?;
        let g = |o: usize| u64::from_le_bytes(m[o..o + 8].try_into().unwrap());
        Ok(MsgHdr { name: g(0), namelen: g(8) & 0xffff_ffff, iov: g(16), iovlen: g(24), control: g(32), controllen: g(40) })
    }
}
/// struct msghdr: name(8) namelen(4)+pad(4) iov(8) iovlen(8) control(8) controllen(8) flags(4).
fn iovecs(p: &Process, iov: u64, n: u64, compat32: bool) -> Result<Vec<(u64, u64)>, i64> {
    if n > 1024 { return Err(EINVAL); }
    if compat32 {
        let b = copy_in(p, iov, n * 8)?;
        Ok((0..n as usize).map(|i| (u32::from_le_bytes(b[i * 8..i * 8 + 4].try_into().unwrap()) as u64, u32::from_le_bytes(b[i * 8 + 4..i * 8 + 8].try_into().unwrap()) as u64)).collect())
    } else {
        let b = copy_in(p, iov, n * 16)?;
        Ok((0..n as usize).map(|i| (u64::from_le_bytes(b[i * 16..i * 16 + 8].try_into().unwrap()), u64::from_le_bytes(b[i * 16 + 8..i * 16 + 16].try_into().unwrap()))).collect())
    }
}
fn parse_send_cmsg(p: &Process, s: &Socket, cptr: u64, clen: u64, compat32: bool) -> Result<Vec<Handle>, i64> {
    if clen == 0 { return Ok(Vec::new()); }
    if s.domain != abi::AF_UNIX { return Err(EOPNOTSUPP); }
    if clen > MAX_CMSG as u64 { return Err(EINVAL); }
    if cptr == 0 { return Err(crate::syscall::EFAULT); }
    let cbuf = copy_in(p, cptr, clen)?;
    let (hdr_len, align) = if compat32 { (12usize, 3usize) } else { (16usize, 7usize) };
    let mut handles = Vec::new();
    let mut off = 0usize;
    while off < cbuf.len() {
        if cbuf.len() - off < hdr_len { return Err(EINVAL); }
        let (cmsg_len, cmsg_level, cmsg_type) = if compat32 {
            (
                u32::from_le_bytes(cbuf[off..off + 4].try_into().unwrap()) as usize,
                i32::from_le_bytes(cbuf[off + 4..off + 8].try_into().unwrap()),
                i32::from_le_bytes(cbuf[off + 8..off + 12].try_into().unwrap()),
            )
        } else {
            (
                u64::from_le_bytes(cbuf[off..off + 8].try_into().unwrap()) as usize,
                i32::from_le_bytes(cbuf[off + 8..off + 12].try_into().unwrap()),
                i32::from_le_bytes(cbuf[off + 12..off + 16].try_into().unwrap()),
            )
        };
        if cmsg_len < hdr_len || cmsg_len > cbuf.len() - off { return Err(EINVAL); }
        if cmsg_level != 1 || cmsg_type != 1 { return Err(EOPNOTSUPP); }
        let plen = cmsg_len - hdr_len;
        if plen % 4 != 0 { return Err(EINVAL); }
        let nfds = plen / 4;
        if handles.len() + nfds > MAX_SCM_RIGHTS { return Err(EINVAL); }
        for i in 0..nfds {
            let fo = off + hdr_len + i * 4;
            let rfd = i32::from_le_bytes(cbuf[fo..fo + 4].try_into().unwrap());
            if rfd < 0 { return Err(EBADF); }
            let h = p.handles.lock().get(rfd as u64, RIGHT_TRANSFER)?;
            handles.push(h);
        }
        let step = (cmsg_len + align) & !align;
        off = off.saturating_add(step);
    }
    Ok(handles)
}

fn sendmsg(p: &Process, fd: u64, msg: u64, flags: u64) -> Result<u64, i64> {
    let compat32 = is_compat32(p);
    let s = sock(p, fd)?; let m = read_msghdr(p, msg, compat32)?;
    let dest = if m.name != 0 && m.namelen != 0 { Some(read_addr(p, m.name, m.namelen)?) } else { None };
    let handles = parse_send_cmsg(p, &s, m.control, m.controllen, compat32)?;
    let mut data = Vec::new();
    for (b, l) in iovecs(p, m.iov, m.iovlen, compat32)? { if data.len() + l as usize > MAX_IO { return Err(EMSGSIZE); } data.extend(copy_in(p, b, l)?); }
    let tx_cmsg = if !handles.is_empty() {
        let q = match &*s.st.lock() {
            St::Unix { tx: Some(_), tx_cmsg, .. } | St::UnixMsg { tx: Some(_), tx_cmsg, .. } => tx_cmsg.clone(),
            St::Unix { tx: None, .. } | St::UnixMsg { tx: None, .. } => return Err(-32),
            _ => return Err(ENOTCONN),
        };
        if q.lock().len() >= CMSG_QUEUE_CAP { return Err(EAGAIN); }
        Some(q)
    } else { None };
    let sent = send_inner(p, &s, &data, dest, flags, false)?;
    if let Some(q) = tx_cmsg {
        q.lock().push_back(handles);
    }
    let (wl, x11) = match &*s.st.lock() {
        St::Unix { wayland, x11, .. } => (wayland.clone(), x11.clone()),
        _ => (None, None),
    };
    if let Some(conn) = wl {
        conn.pump(p);
    }
    if let Some(conn) = x11 {
        conn.pump(p);
    }
    Ok(sent)
}

fn recvmsg(p: &Process, fd: u64, msg: u64, flags: u64) -> Result<u64, i64> {
    let compat32 = is_compat32(p);
    let s = sock(p, fd)?; let m = read_msghdr(p, msg, compat32)?;
    let iov = iovecs(p, m.iov, m.iovlen, compat32)?; let total: u64 = iov.iter().map(|v| v.1).sum();
    let mut chunk = recv_chunk(p, &s, (total as usize).min(MAX_IO), flags)?;
    let mut off = 0usize;
    for (b, l) in iov {
        if off >= chunk.data.len() { break; }
        let n = (l as usize).min(chunk.data.len() - off);
        if let Err(e) = copy_out(p, b, &chunk.data[off..off + n]) {
            let cmsg = if flags & MSG_PEEK == 0 { core::mem::take(&mut chunk.cmsg) } else { Vec::new() };
            restore_unread(&s, chunk.restore, &chunk.data[off..], cmsg);
            return Err(e);
        }
        off += n;
    }
    if m.name != 0 {
        let cap = m.namelen as usize;
        let f = chunk.from.unwrap_or_else(unnamed);
        if let Err(e) = copy_out(p, m.name, &f[..f.len().min(cap)]) {
            let cmsg = if flags & MSG_PEEK == 0 { core::mem::take(&mut chunk.cmsg) } else { Vec::new() };
            restore_unread(&s, chunk.restore, &chunk.data[off..], cmsg);
            return Err(e);
        }
        let namelen_off = if compat32 { 4 } else { 8 };
        if let Err(e) = copy_out(p, msg + namelen_off, &(f.len() as u32).to_le_bytes()) {
            let cmsg = if flags & MSG_PEEK == 0 { core::mem::take(&mut chunk.cmsg) } else { Vec::new() };
            restore_unread(&s, chunk.restore, &chunk.data[off..], cmsg);
            return Err(e);
        }
    }
    let mut msg_flags = if chunk.truncated { MSG_TRUNC } else { 0 };
    let cptr = m.control;
    let ccap = m.controllen as usize;
    let (hdr_len, align) = if compat32 { (12usize, 3usize) } else { (16usize, 7usize) };
    let mut written_clen = 0u64;
    let mut installed_fds: Vec<u64> = Vec::new();
    if !chunk.cmsg.is_empty() {
        if cptr == 0 || ccap < hdr_len {
            msg_flags |= MSG_CTRUNC;
        } else {
            let max_fds = (ccap - hdr_len) / 4;
            let deliver = chunk.cmsg.len().min(max_fds);
            if deliver < chunk.cmsg.len() { msg_flags |= MSG_CTRUNC; }
            if deliver > 0 {
                {
                    let mut ht = p.handles.lock();
                    for h in chunk.cmsg.iter().take(deliver) {
                        match ht.insert(h.clone()) {
                            Ok(nfd) => installed_fds.push(nfd),
                            Err(e) => {
                                for &prev in &installed_fds { let _ = ht.remove(prev); }
                                drop(ht);
                                let cmsg = if flags & MSG_PEEK == 0 { core::mem::take(&mut chunk.cmsg) } else { Vec::new() };
                                restore_unread(&s, chunk.restore, &chunk.data[off..], cmsg);
                                return Err(e);
                            }
                        }
                    }
                }
                if flags & MSG_CMSG_CLOEXEC != 0 {
                    for &nfd in &installed_fds { linux::set_cloexec(p, nfd, true); }
                }
                let raw_len = hdr_len + deliver * 4;
                let aligned_len = (raw_len + align) & !align;
                let out_len = if ccap >= aligned_len { aligned_len } else { raw_len };
                let mut cbuf = vec![0u8; out_len];
                if compat32 {
                    cbuf[0..4].copy_from_slice(&(raw_len as u32).to_le_bytes());
                    cbuf[4..8].copy_from_slice(&1i32.to_le_bytes());
                    cbuf[8..12].copy_from_slice(&1i32.to_le_bytes());
                } else {
                    cbuf[0..8].copy_from_slice(&(raw_len as u64).to_le_bytes());
                    cbuf[8..12].copy_from_slice(&1i32.to_le_bytes());
                    cbuf[12..16].copy_from_slice(&1i32.to_le_bytes());
                }
                for (i, &nfd) in installed_fds.iter().enumerate() {
                    cbuf[hdr_len + i * 4..hdr_len + (i + 1) * 4].copy_from_slice(&(nfd as i32).to_le_bytes());
                }
                if let Err(e) = copy_out(p, cptr, &cbuf) {
                    let mut ht = p.handles.lock();
                    for &nfd in &installed_fds { let _ = ht.remove(nfd); }
                    drop(ht);
                    let cmsg = if flags & MSG_PEEK == 0 { core::mem::take(&mut chunk.cmsg) } else { Vec::new() };
                    restore_unread(&s, chunk.restore, &chunk.data[off..], cmsg);
                    return Err(e);
                }
                written_clen = out_len as u64;
            }
        }
    }
    let clen_res = if compat32 {
        copy_out(p, msg + 20, &(written_clen as u32).to_le_bytes())
    } else {
        copy_out(p, msg + 40, &written_clen.to_le_bytes())
    };
    if let Err(e) = clen_res {
        if !installed_fds.is_empty() {
            let mut ht = p.handles.lock();
            for &nfd in &installed_fds { let _ = ht.remove(nfd); }
        }
        let cmsg = if flags & MSG_PEEK == 0 { core::mem::take(&mut chunk.cmsg) } else { Vec::new() };
        restore_unread(&s, chunk.restore, &chunk.data[off..], cmsg);
        return Err(e);
    }
    let flags_off = if compat32 { 24 } else { 48 };
    if let Err(e) = copy_out(p, msg + flags_off, &msg_flags.to_le_bytes()) {
        if !installed_fds.is_empty() {
            let mut ht = p.handles.lock();
            for &nfd in &installed_fds { let _ = ht.remove(nfd); }
        }
        let cmsg = if flags & MSG_PEEK == 0 { core::mem::take(&mut chunk.cmsg) } else { Vec::new() };
        restore_unread(&s, chunk.restore, &chunk.data[off..], cmsg);
        return Err(e);
    }
    Ok(chunk.data.len() as u64)
}
fn shutdown(p: &Process, fd: u64, how: u64) -> Result<u64, i64> {
    let s = sock(p, fd)?; if how > 2 { return Err(EINVAL); }
    let mut g = s.st.lock();
    match &mut *g {
        St::Unix { rx, tx, .. } | St::LoopTcp { rx, tx, .. } => { if how != 1 { *rx = None; } if how != 0 { *tx = None; } Ok(0) }
        St::UnixMsg { rx, tx, .. } => { if how != 1 { *rx = None; } if how != 0 { *tx = None; } Ok(0) }
        St::Tcp { owner, id } => { if how != 0 { let _ = crate::tcp::close(*owner, *id); } Ok(0) }
        St::Udp { .. } => Ok(0),
        _ => Err(ENOTCONN),
    }
}
fn names(p: &Process, fd: u64, addr: u64, lenp: u64, peer: bool) -> Result<u64, i64> {
    let s = sock(p, fd)?;
    let a = match &*s.st.lock() {
        St::Tcp { owner, id } => { let (l, r) = crate::tcp::endpoints(*owner, *id).ok_or(ENOTCONN)?; let (a, port) = if peer { r } else { l }; abi::encode_sockaddr(&from_addr(a, port)) }
        St::LoopTcp { local, peer: pr, .. } => {
            let (ip, port) = if peer { *pr } else { *local };
            abi::encode_sockaddr(&SockAddr::V4(ip, port))
        }
        St::Udp { port, bind_ip, peer: pr } => if peer { let (ip, pp) = pr.ok_or(ENOTCONN)?; abi::encode_sockaddr(&from_addr(ip, pp)) } else if s.domain == abi::AF_INET6 { abi::encode_sockaddr(&SockAddr::V6([0; 16], *port)) } else { abi::encode_sockaddr(&SockAddr::V4(bind_ip.unwrap_or_else(|| crate::net::local_ip().unwrap_or([0; 4])), *port)) },
        St::TcpListen { port, bind_ip, .. } if !peer => abi::encode_sockaddr(&if s.domain == abi::AF_INET6 { SockAddr::V6([0; 16], *port) } else { SockAddr::V4(bind_ip.unwrap_or([0; 4]), *port) }),
        St::Listen { name, .. } if !peer => abi::encode_sockaddr(&SockAddr::Unix(name.clone())),
        St::New { bound: Some(b) } if !peer => abi::encode_sockaddr(b),
        St::Unix { local, .. } | St::UnixMsg { local, .. } => match (peer, local) { (false, Some(n)) => abi::encode_sockaddr(&SockAddr::Unix(n.clone())), _ => unnamed() },
        _ if peer => return Err(ENOTCONN),
        _ => if s.domain == abi::AF_UNIX { unnamed() } else { abi::encode_sockaddr(&SockAddr::V4([0; 4], 0)) },
    };
    write_addr(p, addr, lenp, &a)?; Ok(0)
}
fn getsockopt(p: &Process, fd: u64, level: u64, opt: u64, val: u64, lenp: u64) -> Result<u64, i64> {
    let s = sock(p, fd)?;
    if level == 1 && opt == 17 {
        if s.domain != abi::AF_UNIX { return Err(ENOPROTOOPT); }
        let cred = match &*s.st.lock() {
            St::Unix { peer_cred, .. } | St::UnixMsg { peer_cred, .. } => *peer_cred,
            _ => PeerCred::none(),
        };
        write_addr(p, val, lenp, &cred.to_le_bytes())?;
        return Ok(0);
    }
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
            St::Unix { rx, tx, .. } | St::LoopTcp { rx, tx, .. } => { let r = rx.as_ref().map(|e| linux::pipe_poll(e)).unwrap_or((true, false, true)); let w = tx.as_ref().map(|e| linux::pipe_poll(e)).unwrap_or((false, false, true)); (r.0, w.1, r.2 || w.2) }
            St::UnixMsg { rx, tx, .. } => {
                let (r, rh) = rx.as_ref().map(|e| { let g = e.q.lock(); (!g.q.is_empty() || g.closed, g.closed) }).unwrap_or((true, true));
                let (w, wh) = tx.as_ref().map(|e| { let g = e.q.lock(); (!g.closed && g.q.len() < UNIX_MSG_MAX_PACKETS && g.bytes < UNIX_MSG_MAX_BYTES, g.closed) }).unwrap_or((false, true));
                (r, w, rh || wh)
            }
            St::Tcp { owner, id } => { let (r, w, h) = crate::tcp::poll(*owner, *id); (r || !s.tcp_peek.lock().is_empty(), w, h) }
            St::Udp { port, .. } => (!s.udp_peek.lock().is_empty() || (*port != 0 && (loop_udp_ready(*port) || crate::net::udp4_ready(*port))), true, false),
            St::TcpListen { owner, lid, loop_lid, .. } => (
                (*lid != 0 && crate::tcp::accept_ready(*owner, *lid))
                    || (*loop_lid != 0 && LOOP_TCP_LISTENERS.lock().get(loop_lid).is_some_and(|l| !l.q.lock().is_empty())),
                false,
                false,
            ),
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
