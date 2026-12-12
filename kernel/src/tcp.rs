// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! TCP client connections (active open) over IPv4 and IPv6: three-way
//! handshake, in-order receive with a bounded out-of-order queue, go-back-N retransmission with exponential
//! back-off, peer window respect, FIN/RST handling, and passive open (listen/accept) with a bounded
//! backlog of completed handshakes per listening port.
use crate::sync::SpinLock;
use alloc::{collections::VecDeque, vec::Vec};
use core::sync::atomic::{AtomicU16, AtomicU64, Ordering};
use hkos_kernel::net::tcp as t;
use hkos_kernel::net6::Addr;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State { SynSent, SynRcvd, Established, Closed, Reset }
struct Tcb {
    id: u64, owner: u64, lport: u16, rip: Addr, lip: Addr, rport: u16, state: State,
    snd_una: u32, snd_nxt: u32, rcv_nxt: u32, unacked: Vec<u8>, peer_wnd: u16, mss: u16,
    rx: VecDeque<u8>, reasm: t::Reasm, peer_fin: bool, fin_sent: bool, fin_acked: bool, rto: u64, deadline: u64, retries: u32,
    /// Listening port until accept() hands the connection to its owner.
    from_listener: u16,
}
struct Listen { id: u64, owner: u64, port: u16, v6: bool, backlog: usize, ready: VecDeque<u64> }
static LISTENERS: SpinLock<Vec<Listen>> = SpinLock::new(Vec::new());
static TCBS: SpinLock<Vec<Tcb>> = SpinLock::new(Vec::new());
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_PORT: AtomicU16 = AtomicU16::new(49152);
const RX_CAP: usize = 64 * 1024; const TX_CAP: usize = 64 * 1024; const MAX_RETRIES: u32 = 8;

fn now() -> u64 { crate::time::uptime_ms() }
fn window(c: &Tcb) -> u16 { (RX_CAP - c.rx.len()).min(u16::MAX as usize) as u16 }
fn bytes(a: &Addr) -> &[u8] { match a { Addr::V4(x) => x, Addr::V6(x) => x } }
fn seg(c: &Tcb, seq: u32, flags: u8, data: &[u8]) -> (Addr, Vec<u8>) {
    (c.rip, t::build_on(bytes(&c.lip), bytes(&c.rip), &t::Seg { sport: c.lport, dport: c.rport, seq, ack: c.rcv_nxt, flags, window: window(c), data, mss: None }))
}
/// Queue every segment the window allows starting at snd_nxt.
fn output(c: &mut Tcb, out: &mut Vec<(Addr, Vec<u8>)>) {
    if c.state != State::Established { return; }
    loop {
        let off = c.snd_nxt.wrapping_sub(c.snd_una) as usize;
        let allow = t::send_allowance(c.peer_wnd, off);
        if off >= c.unacked.len() { break; }
        if allow == 0 { if c.deadline == 0 { c.deadline = now() + c.rto; } break; } // zero window: persist timer
        let n = (c.unacked.len() - off).min(c.mss as usize).min(allow);
        if n == 0 { break; }
        out.push(seg(c, c.snd_nxt, t::ACK | t::PSH, &c.unacked[off..off + n]));
        c.snd_nxt = c.snd_nxt.wrapping_add(n as u32);
        if c.deadline == 0 { c.deadline = now() + c.rto; }
    }
    if c.fin_sent && !c.fin_acked && c.unacked.is_empty() && c.snd_nxt == c.snd_una {
        out.push(seg(c, c.snd_una, t::ACK | t::FIN, &[])); c.snd_nxt = c.snd_una.wrapping_add(1);
        if c.deadline == 0 { c.deadline = now() + c.rto; }
    }
}
/// Append in-order bytes (and FIN) to the receive buffer; false if the buffer cut them short.
fn deliver(c: &mut Tcb, d: &[u8], fin: bool) -> bool {
    let n = d.len().min(RX_CAP - c.rx.len());
    c.rx.extend(&d[..n]); c.rcv_nxt = c.rcv_nxt.wrapping_add(n as u32);
    if n < d.len() { return false; }
    if fin { c.rcv_nxt = c.rcv_nxt.wrapping_add(1); c.peer_fin = true; }
    true
}
fn flush(out: Vec<(Addr, Vec<u8>)>) { for (ip, s) in out { match ip { Addr::V4(a) => { crate::net::send_ip(a, 6, &s); } Addr::V6(a) => { crate::net::send_ip6(&a, 6, &s, 64); } } } }

pub fn input(src: Addr, dst: Addr, data: &[u8]) {
    let Some(s) = t::parse_on(bytes(&src), bytes(&dst), data) else { return; };
    let mut out = Vec::new();
    {
        let mut tcbs = TCBS.lock();
        if !tcbs.iter().any(|c| c.lport == s.dport && c.rport == s.sport && c.rip == src && c.lip == dst) && s.flags & (t::SYN | t::ACK | t::RST) == t::SYN {
            // Passive open: a SYN for a listening port gets a SYN-ACK while the backlog has room.
            let v6 = matches!(src, Addr::V6(_));
            let room = LISTENERS.lock().iter().find(|l| l.port == s.dport && l.v6 == v6 || l.port == s.dport && l.v6 && !v6).map(|l| (l.owner, l.backlog > l.ready.len() + tcbs.iter().filter(|c| c.from_listener == s.dport && c.state == State::SynRcvd).count()));
            if let Some((owner, true)) = room {
                let mut r = [0u8; 4];
                if crate::random::fill(&mut r).is_ok() {
                    let iss = u32::from_le_bytes(r);
                    let mut mss = s.mss.unwrap_or(536).clamp(64, 1400);
                    if v6 { let mtu = crate::net::CONFIG6.lock().and_then(|c| c.mtu).unwrap_or(1500); mss = mss.min((mtu - 60) as u16); }
                    let c = Tcb { id: NEXT_ID.fetch_add(1, Ordering::Relaxed), owner, lport: s.dport, rip: src, lip: dst, rport: s.sport, state: State::SynRcvd,
                        snd_una: iss, snd_nxt: iss.wrapping_add(1), rcv_nxt: s.seq.wrapping_add(1), unacked: Vec::new(), peer_wnd: s.window, mss,
                        rx: VecDeque::new(), reasm: Default::default(), peer_fin: false, fin_sent: false, fin_acked: false, rto: 500, deadline: now() + 500, retries: 0, from_listener: s.dport };
                    out.push(seg(&c, iss, t::SYN | t::ACK, &[]));
                    tcbs.push(c);
                }
                drop(tcbs); flush(out); return;
            }
        }
        let Some(c) = tcbs.iter_mut().find(|c| c.lport == s.dport && c.rport == s.sport && c.rip == src && c.lip == dst) else {
            if s.flags & t::RST == 0 { // refuse unknown connections
                let me = dst; let ack = s.seq.wrapping_add(s.data.len() as u32 + (s.flags & (t::SYN | t::FIN) != 0) as u32);
                out.push((src, t::build_on(bytes(&me), bytes(&src), &t::Seg { sport: s.dport, dport: s.sport, seq: s.ack, ack, flags: t::RST | t::ACK, window: 0, data: &[], mss: None })));
            }
            drop(tcbs); flush(out); return;
        };
        if s.flags & t::RST != 0 {
            match t::classify_rst(c.state == State::SynSent, s.flags & t::ACK != 0, s.ack, s.seq, c.snd_nxt, c.rcv_nxt, window(c) as u32) {
                t::RstAction::Accept => c.state = State::Reset,
                t::RstAction::ChallengeAck => { out.push(seg(c, c.snd_nxt, t::ACK, &[])); drop(tcbs); flush(out); }
                t::RstAction::Drop => {}
            }
            return;
        }
        if c.state == State::SynRcvd {
            if s.flags & t::SYN != 0 && s.flags & t::ACK == 0 { out.push(seg(c, c.snd_una, t::SYN | t::ACK, &[])); drop(tcbs); flush(out); return; } // retransmitted SYN
            if s.flags & t::ACK == 0 || s.ack != c.snd_una.wrapping_add(1) || s.seq != c.rcv_nxt { return; }
            c.snd_una = s.ack; c.snd_nxt = s.ack; c.state = State::Established; c.deadline = 0; c.retries = 0;
            let (id, port, v6) = (c.id, c.lport, matches!(c.rip, Addr::V6(_)));
            if let Some(l) = LISTENERS.lock().iter_mut().find(|l| l.port == port && (l.v6 == v6 || l.v6)) { l.ready.push_back(id); }
        }
        match c.state {
            State::SynSent => {
                if s.flags & (t::SYN | t::ACK) == t::SYN | t::ACK && s.ack == c.snd_una.wrapping_add(1) {
                    c.snd_una = s.ack; c.snd_nxt = s.ack; c.rcv_nxt = s.seq.wrapping_add(1);
                    c.peer_wnd = s.window; c.mss = s.mss.unwrap_or(536).clamp(64, 1400); if let Addr::V6(_) = c.rip { let mtu = crate::net::CONFIG6.lock().and_then(|c| c.mtu).unwrap_or(1500); c.mss = c.mss.min((mtu - 60) as u16); } c.state = State::Established; c.deadline = 0; c.retries = 0;
                    out.push(seg(c, c.snd_nxt, t::ACK, &[])); output(c, &mut out);
                }
            }
            State::Established => {
                if s.flags & t::ACK != 0 {
                    c.peer_wnd = s.window;
                    if t::seq_lt(c.snd_una, s.ack) && !t::seq_lt(c.snd_nxt, s.ack) {
                        let mut n = s.ack.wrapping_sub(c.snd_una) as usize;
                        if n > c.unacked.len() { if c.fin_sent { c.fin_acked = true; } n = c.unacked.len(); }
                        c.unacked.drain(..n); c.snd_una = s.ack; c.retries = 0; c.rto = 400;
                        c.deadline = if c.snd_una == c.snd_nxt { 0 } else { now() + c.rto };
                    }
                }
                let mut need_ack = false;
                if !s.data.is_empty() || s.flags & t::FIN != 0 {
                    need_ack = true;
                    let fin = s.flags & t::FIN != 0;
                    if !c.peer_fin && !t::seq_lt(c.rcv_nxt, s.seq) {
                        // Starts at or before rcv_nxt: skip the part already received, then drain queued segments.
                        let off = c.rcv_nxt.wrapping_sub(s.seq) as usize;
                        if off <= s.data.len() && deliver(c, &s.data[off..], fin) {
                            while !c.peer_fin { let Some((d, f)) = c.reasm.take(c.rcv_nxt) else { break; }; if !deliver(c, &d, f) { break; } }
                        }
                    } else if !c.peer_fin {
                        let wnd = window(c) as u32; let nxt = c.rcv_nxt; c.reasm.insert(nxt, wnd, s.seq, s.data, fin); // duplicate ACK below asks for the gap
                    }
                }
                if need_ack { out.push(seg(c, c.snd_nxt, t::ACK, &[])); }
                output(c, &mut out);
            }
            _ => {}
        }
    }
    flush(out);
}

/// Retransmission timer, driven by netd every ~10 ms.
pub fn tick() {
    let mut out = Vec::new();
    {
        let mut tcbs = TCBS.lock(); let n = now();
        for c in tcbs.iter_mut() {
            if c.deadline == 0 || n < c.deadline || matches!(c.state, State::Closed | State::Reset) { continue; }
            // Zero-window persist probing never aborts the connection by itself.
            let persist = c.state == State::Established && c.peer_wnd == 0 && !c.unacked.is_empty();
            if !persist { c.retries += 1; }
            if c.retries > MAX_RETRIES { c.state = State::Reset; continue; }
            c.rto = (c.rto * 2).min(8000); c.deadline = n + c.rto;
            match c.state {
                State::SynSent => out.push(seg(c, c.snd_una, t::SYN, &[])),
                State::SynRcvd => out.push(seg(c, c.snd_una, t::SYN | t::ACK, &[])),
                _ if persist => { let b = [c.unacked[0]]; out.push(seg(c, c.snd_una, t::ACK, &b)); c.snd_nxt = c.snd_una.wrapping_add(1); }
                _ => { c.snd_nxt = c.snd_una; output(c, &mut out); }
            }
        }
        for c in tcbs.iter_mut() { if c.fin_sent && c.fin_acked && c.peer_fin { c.state = State::Closed; } }
        tcbs.retain(|c| !(c.state == State::Closed || (c.state == State::Reset && (c.fin_sent || c.from_listener != 0)) || (c.fin_sent && c.fin_acked && n > c.deadline + 5000)));
    }
    flush(out);
}

pub const ECONNREFUSED: i64 = -111; pub const ETIMEDOUT: i64 = -110; pub const ENOTCONN: i64 = -107; pub const EPIPE: i64 = -32;
fn with<R>(id: u64, owner: u64, f: impl FnOnce(&mut Tcb) -> R) -> Result<R, i64> {
    let mut g = TCBS.lock(); let c = g.iter_mut().find(|c| c.id == id && c.owner == owner).ok_or(-9i64)?; Ok(f(c))
}

pub fn connect(owner: u64, rip: Addr, rport: u16, timeout_ms: u64) -> Result<u64, i64> {
    let lip = match rip {
        Addr::V4(_) => Addr::V4(crate::net::configured().map_err(|_| -101i64)?.ip),
        Addr::V6(d) => Addr::V6(crate::net::src6_for(&d).ok_or(-101i64)?),
    };
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let mut r = [0u8; 4]; crate::random::fill(&mut r).map_err(|_| -11i64)?; // unpredictable ISN (RFC 6528)
    let iss = u32::from_le_bytes(r);
    let start = NEXT_PORT.fetch_add(1, Ordering::Relaxed);
    let syn = {
        let mut tcbs = TCBS.lock();
        let listeners = LISTENERS.lock();
        let lport = t::pick_ephemeral_port(start, |p| {
            listeners.iter().any(|l| l.port == p)
                || tcbs.iter().any(|c| c.lport == p && c.rport == rport && c.rip == rip && c.lip == lip)
        }).ok_or(EADDRINUSE)?;
        drop(listeners);
        let c = Tcb { id, owner, lport, rip, lip, rport, state: State::SynSent, snd_una: iss, snd_nxt: iss.wrapping_add(1), rcv_nxt: 0, unacked: Vec::new(),
            peer_wnd: 0, mss: 536, rx: VecDeque::new(), reasm: Default::default(), peer_fin: false, fin_sent: false, fin_acked: false, rto: 500, deadline: now() + 500, retries: 0, from_listener: 0 };
        let syn = seg(&c, iss, t::SYN, &[]);
        tcbs.push(c);
        syn
    };
    flush(alloc::vec![syn]);
    let r = crate::net::wait(timeout_ms, || match with(id, owner, |c| c.state).ok()? { State::SynSent => None, s => Some(s) });
    match r {
        Some(State::Established) => Ok(id),
        Some(_) => { TCBS.lock().retain(|c| c.id != id); Err(ECONNREFUSED) }
        None => { TCBS.lock().retain(|c| c.id != id); Err(ETIMEDOUT) }
    }
}
pub fn send(owner: u64, id: u64, data: &[u8]) -> Result<usize, i64> {
    let mut out = Vec::new();
    let n = with(id, owner, |c| {
        if c.state != State::Established || c.fin_sent { return Err(EPIPE); }
        let n = data.len().min(TX_CAP - c.unacked.len());
        c.unacked.extend_from_slice(&data[..n]); output(c, &mut out); Ok(n)
    })??;
    flush(out);
    if n == 0 { crate::net::wait(50, || None::<()>); }
    Ok(n)
}
pub const EADDRINUSE: i64 = -98;
/// Start listening on `port` (v6 listeners also take IPv4 connections, like Linux dual-stack sockets).
pub fn listen(owner: u64, port: u16, v6: bool, backlog: usize) -> Result<u64, i64> {
    let mut l = LISTENERS.lock();
    if l.iter().any(|x| x.port == port) { return Err(EADDRINUSE); }
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    l.push(Listen { id, owner, port, v6, backlog: backlog.clamp(1, 128), ready: VecDeque::new() }); Ok(id)
}
/// Ports in use by listeners or connections (bind() checks before listen()).
pub fn port_in_use(port: u16) -> bool { LISTENERS.lock().iter().any(|l| l.port == port) }
/// A completed connection from the backlog, now owned by `new_owner`.
pub fn accept(owner: u64, lid: u64, new_owner: u64) -> Option<u64> {
    let id = LISTENERS.lock().iter_mut().find(|l| l.id == lid && l.owner == owner)?.ready.pop_front()?;
    let mut g = TCBS.lock(); let c = g.iter_mut().find(|c| c.id == id)?; c.owner = new_owner; c.from_listener = 0; Some(id)
}
pub fn accept_ready(owner: u64, lid: u64) -> bool { LISTENERS.lock().iter().any(|l| l.id == lid && l.owner == owner && !l.ready.is_empty()) }
/// Stop listening; queued, never-accepted connections are reset.
pub fn unlisten(owner: u64, lid: u64) {
    let ready = { let mut l = LISTENERS.lock(); let Some(i) = l.iter().position(|x| x.id == lid && x.owner == owner) else { return; }; let x = l.remove(i); x.ready };
    for id in ready { let _ = close(owner, id); }
}
/// (readable, writable, hung up) for poll(): data or end of stream to read, room to send.
pub fn poll(owner: u64, id: u64) -> (bool, bool, bool) {
    with(id, owner, |c| { let hup = c.state == State::Reset || c.peer_fin; (!c.rx.is_empty() || hup, c.state == State::Established && !c.fin_sent && c.unacked.len() < TX_CAP, hup) }).unwrap_or((true, false, true))
}
/// Local and remote (address, port) of a connection.
pub fn endpoints(owner: u64, id: u64) -> Option<((Addr, u16), (Addr, u16))> { with(id, owner, |c| ((c.lip, c.lport), (c.rip, c.rport))).ok() }
/// Returns 0 at end of stream.
pub fn recv(owner: u64, id: u64, buf: &mut [u8], timeout_ms: u64) -> Result<usize, i64> {
    let r = crate::net::wait(timeout_ms, || with(id, owner, |c| {
        if !c.rx.is_empty() { let n = buf.len().min(c.rx.len()); for (i, b) in c.rx.drain(..n).enumerate() { buf[i] = b; } return Some(Ok(n)); }
        match c.state { State::Reset => Some(Err(ENOTCONN)), _ if c.peer_fin => Some(Ok(0)), _ => None }
    }).unwrap_or(Some(Err(-9))));
    // A read may open the window: tell the peer.
    let mut out = Vec::new(); let _ = with(id, owner, |c| if c.state == State::Established { out.push(seg(c, c.snd_nxt, t::ACK, &[])); }); flush(out);
    r.unwrap_or(Err(-11))
}
pub fn close(owner: u64, id: u64) -> Result<(), i64> {
    let mut out = Vec::new();
    with(id, owner, |c| { if c.state == State::Established { c.fin_sent = true; output(c, &mut out); } else { c.fin_acked = true; } c.state_after_close(); })?;
    flush(out); Ok(())
}
impl Tcb { fn state_after_close(&mut self) { if self.state != State::Established { self.state = State::Closed; } } }
/// Drop every connection a process still owns (called on process exit).
pub fn release_owner(owner: u64) {
    let ids: Vec<u64> = TCBS.lock().iter().filter(|c| c.owner == owner).map(|c| c.id).collect();
    for id in ids { let _ = close(owner, id); }
}
pub fn list() -> alloc::string::String {
    use alloc::format; use core::fmt::Write; let mut s = alloc::string::String::new();
    for c in TCBS.lock().iter() { let (l, r) = match (c.lip, c.rip) { (Addr::V6(_), _) => (format!("[{}]:{}", c.lip.fmt(), c.lport), format!("[{}]:{}", c.rip.fmt(), c.rport)), _ => (format!("{}:{}", c.lip.fmt(), c.lport), format!("{}:{}", c.rip.fmt(), c.rport)) };
        let _ = writeln!(s, "{} {} {} {:?} pid={} rx={} unacked={}", if matches!(c.rip, Addr::V6(_)) { "tcp6" } else { "tcp" }, l, r, c.state, c.owner, c.rx.len(), c.unacked.len()); }
    s
}
