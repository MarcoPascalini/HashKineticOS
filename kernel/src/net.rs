// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Minimal network stack over one wired NIC (e1000 / virtio-net / RTL8139):
//! IPv4 (ARP, ICMP echo, UDP, DHCP or fixed address, DNS A/AAAA) and IPv6 (SLAAC or fixed
//! address, NDP, ICMPv6 echo, UDP, DNS, TCP via crate::tcp). Settings: hkos_kernel::netcfg.
use crate::drivers::nic::NIC;
use crate::sync::SpinLock;
use alloc::{collections::VecDeque, format, string::String, vec::Vec};
use core::sync::atomic::{AtomicU16, AtomicU32, Ordering};
use hkos_kernel::net::{self as p, Ip, Lease, Mac};
use hkos_kernel::net6::{self as v6, Addr, Ip6, Probe};
use hkos_kernel::netcfg::{self, NetSettings};
use core::sync::atomic::AtomicBool;

pub const NET_FILE: &str = "/home/.hkos/network.conf";
static SETTINGS: SpinLock<Option<NetSettings>> = SpinLock::new(None);
static LEASE_TIMES: SpinLock<Option<(u64, u64)>> = SpinLock::new(None);
static REDHCP: AtomicBool = AtomicBool::new(false);
static RESOLICIT6: AtomicBool = AtomicBool::new(false);
static UDP_IN6: SpinLock<VecDeque<(u16, Ip6, Vec<u8>)>> = SpinLock::new(VecDeque::new());
static TRACE: SpinLock<Vec<(Probe, u16, Addr)>> = SpinLock::new(Vec::new());
const TRACE_ID: u16 = 0x5452;

#[derive(Clone, Copy, Default)]
pub struct Config { pub ip: Ip, pub mask: Ip, pub router: Ip, pub dns: Ip, pub mac: Mac }
pub static CONFIG: SpinLock<Option<Config>> = SpinLock::new(None);
static ARP: SpinLock<Vec<(Ip, Mac)>> = SpinLock::new(Vec::new());
static UDP_IN: SpinLock<VecDeque<(u16, Ip, Vec<u8>)>> = SpinLock::new(VecDeque::new());
/// UDP ports bound by Linux program sockets and their received datagrams (dport, src, sport, data).
static LINUX_UDP: SpinLock<alloc::collections::BTreeSet<u16>> = SpinLock::new(alloc::collections::BTreeSet::new());
static UDP_SOCK: SpinLock<VecDeque<(u16, Addr, u16, Vec<u8>)>> = SpinLock::new(VecDeque::new());
static DNS_CACHE: SpinLock<Vec<(String, u16, u64, Vec<Vec<u8>>)>> = SpinLock::new(Vec::new());
static DNS_EPOCH: AtomicU32 = AtomicU32::new(0);
static DNS_HITS: AtomicU32 = AtomicU32::new(0);
static DNS_OK: AtomicU32 = AtomicU32::new(0);
static DNS_FAIL: AtomicU32 = AtomicU32::new(0);
static NEXT_UDP: AtomicU16 = AtomicU16::new(0);
/// Bind a UDP port for a socket (0 = pick an ephemeral one). None if taken.
pub fn udp4_bind(port: u16) -> Option<u16> {
    let mut b = LINUX_UDP.lock();
    if port == 68 { return None; } // DHCP client owns this port
    if port != 0 { return if b.insert(port) { Some(port) } else { None }; }
    for _ in 0..16384 { let p = 32768 + NEXT_UDP.fetch_add(1, Ordering::Relaxed) % 16384; if b.insert(p) { return Some(p); } }
    None
}
pub fn udp4_unbind(port: u16) { LINUX_UDP.lock().remove(&port); UDP_SOCK.lock().retain(|e| e.0 != port); }
pub fn udp4_send(sport: u16, dst: Ip, dport: u16, data: &[u8]) -> bool { if data.len() > 1472 { return false; } send_ip(dst, 17, &p::udp(sport, dport, data)) }
/// IPv6 UDP from a bound Linux socket port (same port space as IPv4: sockets are dual-stack).
pub fn udp6_send(sport: u16, dst: &Ip6, dport: u16, data: &[u8]) -> bool {
    if data.len() > 1452 { return false; }
    match src6_for(dst) { Some(src) => send_ip6(dst, 17, &v6::udp6(&src, dst, sport, dport, data), 64), None => false }
}
pub fn udp_take(port: u16) -> Option<(Addr, u16, Vec<u8>)> { let mut q = UDP_SOCK.lock(); let i = q.iter().position(|e| e.0 == port)?; q.remove(i).map(|e| (e.1, e.2, e.3)) }
pub fn udp4_ready(port: u16) -> bool { UDP_SOCK.lock().iter().any(|e| e.0 == port) }
static ECHO: SpinLock<Vec<(u16, u16)>> = SpinLock::new(Vec::new());
static IP_ID: AtomicU16 = AtomicU16::new(1);
pub static RX_PACKETS: AtomicU32 = AtomicU32::new(0);
pub static TX_PACKETS: AtomicU32 = AtomicU32::new(0);

fn mac() -> Option<Mac> { NIC.lock().as_ref().map(|n| n.mac()) }
fn send_frame(f: &[u8]) -> bool { let ok = NIC.lock().as_mut().is_some_and(|n| n.send(f)); if ok { TX_PACKETS.fetch_add(1, Ordering::Relaxed); } ok }

fn handle(frame: &[u8]) {
    if frame.len() < 14 { return; }
    let Some(me) = mac() else { return; };
    if frame[..6] != me && frame[0] & 1 == 0 { return; }
    let et = u16::from_be_bytes([frame[12], frame[13]]); let body = &frame[14..];
    let cfg = *CONFIG.lock();
    match et {
        0x0806 => if let Some(a) = p::parse_arp(body) {
            if !matches!(a.op, 1 | 2) || a.smac != frame[6..12] || a.smac[0] & 1 != 0 || a.smac == [0; 6] { return; }
            { let mut c = ARP.lock(); c.retain(|e| e.0 != a.sip); c.push((a.sip, a.smac)); if c.len() > 64 { c.remove(0); } }
            if let Some(cfg) = cfg { if a.op == 1 && a.tip == cfg.ip { send_frame(&p::ethernet(a.smac, me, 0x0806, &p::arp(2, me, cfg.ip, a.smac, a.sip))); } }
        },
        0x0800 => if let Some(ip) = p::parse_ipv4(body) {
            let local = cfg.is_some_and(|c| ip.dst == c.ip);
            let dhcp = ip.proto == 17 && p::parse_udp(ip.payload).is_some_and(|(s,d,_)| s == 67 && d == 68);
            if !local && !dhcp { return; }
            match ip.proto {
                1 if ip.payload.len() >= 8 && p::checksum(ip.payload) == 0 => {
                    let m = ip.payload;
                    if matches!(m[0], 0 | 3 | 11) { if let Some((k, TRACE_ID, seq)) = v6::probe_reply(m, false) { let mut t = TRACE.lock(); if t.len() < 32 { t.push((k, seq, Addr::V4(ip.src))); } } }
                    if m[0] == 0 && m[1] == 0 { let mut e = ECHO.lock(); if e.len() >= 64 { e.remove(0); } e.push((u16::from_be_bytes([m[4], m[5]]), u16::from_be_bytes([m[6], m[7]]))); }
                    else if m[0] == 8 && p::checksum(m) == 0 {
                        if let Some(cfg) = cfg { if ip.dst == cfg.ip {
                            let reply = p::icmp_echo(0, u16::from_be_bytes([m[4], m[5]]), u16::from_be_bytes([m[6], m[7]]), &m[8..]);
                            let src = [frame[6], frame[7], frame[8], frame[9], frame[10], frame[11]];
                            send_frame(&p::ethernet(src, me, 0x0800, &p::ipv4(cfg.ip, ip.src, 1, IP_ID.fetch_add(1, Ordering::Relaxed), &reply)));
                        } }
                    }
                }
                6 => crate::tcp::input(Addr::V4(ip.src), Addr::V4(ip.dst), ip.payload),
                17 => if let Some((sport, dport, data)) = p::parse_udp(ip.payload) {
                    if !p::udp4_valid(ip.src, ip.dst, ip.payload) || (dport == 68 && sport != 67) { return; }
                    if LINUX_UDP.lock().contains(&dport) { let mut q = UDP_SOCK.lock(); if q.len() >= 256 { q.pop_front(); } q.push_back((dport, Addr::V4(ip.src), sport, data.to_vec())); return; }
                    let mut q = UDP_IN.lock(); if q.len() >= 64 { q.pop_front(); } q.push_back((dport, ip.src, data.to_vec()));
                },
                _ => {}
            }
        },
        0x86DD => handle6(frame, body, me),
        _ => {}
    }
}

#[derive(Clone, Copy, Default)]
pub struct Config6 { pub link_local: Ip6, pub global: Option<Ip6>, pub router: Option<(Ip6, Mac)>, pub dns: Option<Ip6>, pub mtu: Option<u32>,
    /// On-link prefix length of `global` (64 for SLAAC); fixed addresses keep RAs from replacing them.
    pub prefix: u8, pub static_addr: bool, pub static_gw: Option<Ip6> }
pub static CONFIG6: SpinLock<Option<Config6>> = SpinLock::new(None);
static NDP: SpinLock<Vec<(Ip6, Mac)>> = SpinLock::new(Vec::new());
static ECHO6: SpinLock<Vec<(u16, u16)>> = SpinLock::new(Vec::new());
fn ours6(c: &Config6, a: &Ip6) -> bool { *a == c.link_local || c.global == Some(*a) }
fn learn6(ip: Ip6, m: Mac) { if ip == v6::UNSPEC || v6::is_multicast(&ip) { return; } let mut c = NDP.lock(); c.retain(|e| e.0 != ip); c.push((ip, m)); if c.len() > 64 { c.remove(0); } }
fn handle6(frame: &[u8], body: &[u8], me: Mac) {
    let Some(ip) = v6::parse_ipv6(body) else { return; };
    let Some(cfg) = *CONFIG6.lock() else { return; };
    let for_us = ours6(&cfg, &ip.dst) || ip.dst == v6::ALL_NODES || ip.dst == v6::solicited_node(&cfg.link_local) || cfg.global.is_some_and(|g| ip.dst == v6::solicited_node(&g));
    if !for_us { return; }
    match ip.next {
        6 if ours6(&cfg, &ip.dst) => { crate::tcp::input(Addr::V6(ip.src), Addr::V6(ip.dst), ip.payload); return; }
        17 if ours6(&cfg, &ip.dst) => { if let Some((sport, dport, data)) = v6::parse_udp6(&ip) { if LINUX_UDP.lock().contains(&dport) { let mut q = UDP_SOCK.lock(); if q.len() >= 256 { q.pop_front(); } q.push_back((dport, Addr::V6(ip.src), sport, data.to_vec())); return; } let mut q = UDP_IN6.lock(); if q.len() >= 64 { q.pop_front(); } q.push_back((dport, ip.src, data.to_vec())); } return; }
        58 if v6::icmp6_valid(&ip) => {}
        _ => return,
    }
    let m = ip.payload; let src_mac = [frame[6], frame[7], frame[8], frame[9], frame[10], frame[11]];
    let reply_src = if ours6(&cfg, &ip.dst) { ip.dst } else { cfg.link_local };
    match m[0] {
        v6::ECHO_REQ if !v6::is_multicast(&ip.dst) => {
            learn6(ip.src, src_mac);
            let r = v6::icmp6(&reply_src, &ip.src, v6::ECHO_REP, &m[4..]);
            send_frame(&p::ethernet(src_mac, me, 0x86DD, &v6::ipv6(&reply_src, &ip.src, 58, 64, &r)));
        }
        1 | 3 => if let Some((k, TRACE_ID, seq)) = v6::probe_reply(m, true) { let mut t = TRACE.lock(); if t.len() < 32 { t.push((k, seq, Addr::V6(ip.src))); } },
        v6::ECHO_REP if u16::from_be_bytes([m[4], m[5]]) == TRACE_ID => { let mut t = TRACE.lock(); if t.len() < 32 { t.push((Probe::Reached, u16::from_be_bytes([m[6], m[7]]), Addr::V6(ip.src))); } }
        v6::ECHO_REP => { let mut e = ECHO6.lock(); if e.len() >= 64 { e.remove(0); } e.push((u16::from_be_bytes([m[4], m[5]]), u16::from_be_bytes([m[6], m[7]]))); },
        v6::NS => if let Some((target, lla)) = v6::parse_nd(m) {
            if !ours6(&cfg, &target) { return; }
            let dad = ip.src == v6::UNSPEC; // someone else probing our address: answer to all-nodes
            if let (false, Some(l)) = (dad, lla) { learn6(ip.src, l); }
            let (dst, dmac) = if dad { (v6::ALL_NODES, v6::multicast_mac(&v6::ALL_NODES)) } else { (ip.src, lla.unwrap_or(src_mac)) };
            let na = v6::icmp6(&target, &dst, v6::NA, &v6::na_body(&target, me, !dad));
            send_frame(&p::ethernet(dmac, me, 0x86DD, &v6::ipv6(&target, &dst, 58, 255, &na)));
        },
        v6::NA => if let Some((target, Some(l))) = v6::parse_nd(m) { learn6(target, l); },
        v6::RA if v6::is_link_local(&ip.src) => if let Some(ra) = v6::parse_ra(m) {
            let mut c = CONFIG6.lock(); let Some(c) = c.as_mut() else { return; };
            let rmac = ra.router_mac.unwrap_or(src_mac); learn6(ip.src, rmac);
            c.router = if ra.lifetime > 0 { Some((ip.src, rmac)) } else { None };
            if let Some(pfx) = ra.prefix.filter(|_| !c.static_addr) { let g = v6::with_iid(&pfx, me); if c.global != Some(g) { c.global = Some(g); crate::kprintln!("HKOS_IPV6_SLAAC addr={} router={}", v6::fmt_ip6(&g), v6::fmt_ip6(&ip.src)); } }
            if ra.dns.is_some() { c.dns = ra.dns; }
            if let Some(mtu) = ra.mtu { if (1280..=1500).contains(&mtu) { c.mtu = Some(mtu); } }
        },
        _ => {}
    }
}
fn neighbor6(dst: &Ip6) -> Option<(Ip6, Mac)> {
    let cfg = (*CONFIG6.lock())?;
    let src = if v6::is_link_local(dst) { cfg.link_local } else { cfg.global? };
    if v6::is_multicast(dst) { return Some((src, v6::multicast_mac(dst))); }
    let on_link = v6::is_link_local(dst) || cfg.global.is_some_and(|g| netcfg::on_link6(&g, dst, cfg.prefix));
    let hop = if on_link { *dst } else { cfg.static_gw.or(cfg.router.map(|r| r.0))? };
    let find = || NDP.lock().iter().find(|e| e.0 == hop).map(|e| e.1);
    if let Some(m) = find() { return Some((src, m)); }
    let me = mac()?; let sn = v6::solicited_node(&hop);
    for _ in 0..3 {
        let ns = v6::icmp6(&src, &sn, v6::NS, &v6::ns_body(&hop, Some(me)));
        send_frame(&p::ethernet(v6::multicast_mac(&sn), me, 0x86DD, &v6::ipv6(&src, &sn, 58, 255, &ns)));
        if let Some(m) = wait(500, find) { return Some((src, m)); }
    }
    None
}
/// ICMPv6 echo; returns round-trip time in microseconds.
pub fn ping6(dst: Ip6, timeout_ms: u64) -> Result<u64, &'static str> {
    if NIC.lock().is_none() { return Err("no network adapter"); }
    if CONFIG6.lock().is_none() { return Err("IPv6 not configured"); }
    static SEQ: AtomicU16 = AtomicU16::new(1);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed); let id = 0x484B;
    let t0 = crate::time::uptime_ns();
    let (src, m) = neighbor6(&dst).ok_or("no route or neighbor (NDP)")?;
    let me = mac().ok_or("no network adapter")?;
    let e = v6::icmp6(&src, &dst, v6::ECHO_REQ, &v6::echo_body(id, seq, b"HashKineticOS ping6 payload"));
    if !send_frame(&p::ethernet(m, me, 0x86DD, &v6::ipv6(&src, &dst, 58, 64, &e))) { return Err("send failed"); }
    wait(timeout_ms, || { let mut e = ECHO6.lock(); let i = e.iter().position(|&x| x == (id, seq))?; e.remove(i); Some(()) }).ok_or("timed out")?;
    Ok((crate::time::uptime_ns() - t0) / 1000)
}
/// Send one IPv6 packet (TCP, UDP or ICMPv6) to `dst` via NDP.
pub(crate) fn send_ip6(dst: &Ip6, next: u8, payload: &[u8], hop: u8) -> bool {
    if payload.len() > 1460 || (next == 58 && payload.len() < 4) { return false; }
    if CONFIG6.lock().is_some_and(|c| payload.len() + 40 > c.mtu.unwrap_or(1500) as usize) { return false; }
    let Some((src, m)) = neighbor6(dst) else { return false; };
    let Some(me) = mac() else { return false; };
    let body = match next { 58 => v6::icmp6(&src, dst, payload[0], &payload[4..]), _ => payload.to_vec() };
    send_frame(&p::ethernet(m, me, 0x86DD, &v6::ipv6(&src, dst, next, hop, &body)))
}
/// Our source address for packets to `dst` (link-local for link-local peers), if IPv6 can reach it.
pub fn src6_for(dst: &Ip6) -> Option<Ip6> {
    let c = (*CONFIG6.lock())?;
    if v6::is_link_local(dst) { return Some(c.link_local); }
    let g = c.global?;
    (netcfg::on_link6(&g, dst, c.prefix) || c.static_gw.is_some() || c.router.is_some()).then_some(g)
}
fn solicit_router() -> bool {
    let (Some(me), Some(ll)) = (mac(), CONFIG6.lock().map(|c| c.link_local)) else { return false; };
    for _ in 0..3 {
        let rs = v6::icmp6(&ll, &v6::ALL_ROUTERS, v6::RS, &v6::rs_body(me));
        send_frame(&p::ethernet(v6::multicast_mac(&v6::ALL_ROUTERS), me, 0x86DD, &v6::ipv6(&ll, &v6::ALL_ROUTERS, 58, 255, &rs)));
        if wait(1500, || CONFIG6.lock().and_then(|c| if c.static_addr { c.router.map(|_| ()) } else { c.global.map(|_| ()) })).is_some() { return true; }
    }
    false
}
/// Bring up IPv6: link-local address (EUI-64), then a fixed address from My Network or SLAAC from the first RA.
fn start6() {
    let Some(me) = mac() else { return; };
    let ll = v6::link_local(me);
    *CONFIG6.lock() = Some(Config6 { link_local: ll, prefix: 64, ..Default::default() });
    crate::kprintln!("HKOS_IPV6_LINKLOCAL addr={}", v6::fmt_ip6(&ll));
    apply6(&settings());
    if CONFIG6.lock().is_some_and(|c| c.static_addr && c.static_gw.is_some()) { return; }
    if !solicit_router() { crate::kprintln!("HKOS_IPV6_NO_ROUTER{}", if CONFIG6.lock().is_some_and(|c| c.static_addr) { " (fixed address, on-link only)" } else { " (link-local only)" }); }
}
fn apply6(s: &NetSettings) {
    let mut g = CONFIG6.lock(); let Some(c) = g.as_mut() else { return; };
    if s.v6_static {
        c.global = Some(s.ip6); c.prefix = s.prefix6; c.static_addr = true; c.static_gw = s.gw6;
        crate::kprintln!("HKOS_IPV6_STATIC addr={}/{} gw={}", v6::fmt_ip6(&s.ip6), s.prefix6, s.gw6.map(|g| v6::fmt_ip6(&g)).unwrap_or_else(|| "router-advertised".into()));
    } else if c.static_addr { c.global = None; c.prefix = 64; c.static_addr = false; c.static_gw = None; RESOLICIT6.store(true, Ordering::SeqCst); }
}

/// Current My Network settings (automatic until the owner saves fixed ones).
pub fn settings() -> NetSettings { SETTINGS.lock().clone().unwrap_or_default() }
/// Apply settings now (no reboot): fixed IPv4 replaces the DHCP lease, automatic re-runs DHCP.
pub fn apply_settings(s: NetSettings) {
    { let mut cache = DNS_CACHE.lock(); DNS_EPOCH.fetch_add(1, Ordering::Relaxed); cache.clear(); }
    let was_static4 = SETTINGS.lock().as_ref().is_some_and(|o| o.v4_static);
    *SETTINGS.lock() = Some(s.clone());
    if s.v4_static {
        *LEASE_TIMES.lock() = None;
        let me = mac().unwrap_or_default();
        *CONFIG.lock() = Some(Config { ip: s.ip, mask: netcfg::mask(s.prefix), router: s.gw, dns: [0; 4], mac: me });
        ARP.lock().clear();
        crate::kprintln!("HKOS_IPV4_STATIC ip={}/{} gateway={}", p::fmt_ip(s.ip), s.prefix, p::fmt_ip(s.gw));
    } else if was_static4 || CONFIG.lock().is_none() { *CONFIG.lock() = None; ARP.lock().clear(); REDHCP.store(true, Ordering::SeqCst); }
    NDP.lock().clear();
    apply6(&s);
    crate::kprintln!("HKOS_NETCFG_APPLIED ipv4={} ipv6={} dns4={} dns6={}", if s.v4_static { "fixed" } else { "dhcp" }, if s.v6_static { "fixed" } else { "auto" }, s.dns4.len(), s.dns6.len());
}
/// Load the saved settings file (called by netd and again after sign-in, when /home is restored).
pub fn load_settings() {
    let s = crate::fs::read_all(NET_FILE).ok().map(|b| NetSettings::parse(&String::from_utf8_lossy(&b))).unwrap_or_default();
    if SETTINGS.lock().as_ref() != Some(&s) { apply_settings(s); }
}
/// Validate, save to disk (root-owned, synced) and apply. Returns a message for the owner on failure.
pub fn save_settings(s: NetSettings) -> Result<(), String> {
    s.validate()?;
    if crate::fs::lookup("/home/.hkos").is_err() { let _ = crate::fs::mkdir_as("/home/.hkos", 0, 0); }
    crate::fs::open_as(NET_FILE, crate::fs::O_WRITE | crate::fs::O_CREATE | crate::fs::O_TRUNC, 0, 0).and_then(|f| f.write(s.format().as_bytes())).map_err(|_| String::from("the settings file could not be written"))?;
    let synced = crate::fs::persist::sync().is_ok();
    apply_settings(s);
    if !synced { return Err("applied now, but no HKOS data disk saved them for the next start".into()); }
    Ok(())
}
pub fn dns4_servers() -> Vec<Ip> { let s = settings(); if !s.dns4.is_empty() { return s.dns4; } CONFIG.lock().map(|c| c.dns).filter(|d| *d != [0; 4]).into_iter().collect() }
pub fn dns6_servers() -> Vec<Ip6> { let s = settings(); if !s.dns6.is_empty() { return s.dns6; } CONFIG6.lock().and_then(|c| c.dns).into_iter().collect() }

/// Drain the receive ring; called from the net thread and by waiting callers.
pub fn poll() {
    let mut buf = Vec::new();
    // Bound each polling pass so sustained RX cannot starve timers or the desktop.
    for _ in 0..64 {
        let got = NIC.lock().as_mut().is_some_and(|n| n.recv(&mut buf));
        if !got { break; }
        if buf.len() < 14 { continue; }
        RX_PACKETS.fetch_add(1, Ordering::Relaxed);
        handle(&buf);
    }
}
pub(crate) fn wait<T>(ms: u64, mut f: impl FnMut() -> Option<T>) -> Option<T> {
    let end = crate::time::uptime_ms().saturating_add(ms);
    loop { poll(); if let Some(v) = f() { return Some(v); } if crate::time::uptime_ms() >= end { return None; } crate::sched::sleep_ms(2); }
}

fn resolve_mac(ip: Ip) -> Option<Mac> {
    let cfg = (*CONFIG.lock())?;
    let on_link = (0..4).all(|i| ip[i] & cfg.mask[i] == cfg.ip[i] & cfg.mask[i]);
    let hop = if on_link { ip } else { cfg.router };
    if ip == [255; 4] { return Some(p::BROADCAST); }
    if hop == [0; 4] { return None; }
    let find = || ARP.lock().iter().find(|e| e.0 == hop).map(|e| e.1);
    if let Some(m) = find() { return Some(m); }
    for _ in 0..3 {
        send_frame(&p::ethernet(p::BROADCAST, cfg.mac, 0x0806, &p::arp(1, cfg.mac, cfg.ip, [0; 6], hop)));
        if let Some(m) = wait(400, find) { return Some(m); }
    }
    None
}
pub(crate) fn send_ip(dst: Ip, proto: u8, payload: &[u8]) -> bool {
    if payload.len() > 1480 { return false; }
    let Some(cfg) = *CONFIG.lock() else { return false; };
    let Some(m) = resolve_mac(dst) else { return false; };
    send_frame(&p::ethernet(m, cfg.mac, 0x0800, &p::ipv4(cfg.ip, dst, proto, IP_ID.fetch_add(1, Ordering::Relaxed), payload)))
}
fn take_udp6(port: u16) -> Option<(Ip6, Vec<u8>)> {
    let mut q = UDP_IN6.lock(); let i = q.iter().position(|e| e.0 == port)?; q.remove(i).map(|e| (e.1, e.2))
}
fn take_udp(port: u16) -> Option<(Ip, Vec<u8>)> {
    let mut q = UDP_IN.lock(); let i = q.iter().position(|e| e.0 == port)?; q.remove(i).map(|e| (e.1, e.2))
}

fn dhcp() -> Option<Lease> {
    let me = mac()?; let xid = (crate::arch::cpu::rdtsc() as u32) ^ 0x484B_4F53;
    let bcast = |kind, req| send_frame(&p::ethernet(p::BROADCAST, me, 0x0800, &p::ipv4([0; 4], [255; 4], 17, 0, &p::udp(68, 67, &p::dhcp_message(kind, xid, me, req)))));
    for _ in 0..4 {
        bcast(p::DHCP_DISCOVER, None);
        let Some(offer) = wait(800, || { let (_, d) = take_udp(68)?; if d.get(28..34) != Some(me.as_slice()) { return None; } p::parse_dhcp(&d, xid).filter(|l| l.kind == p::DHCP_OFFER && l.ip != [0; 4] && l.server != [0; 4]) }) else { continue; };
        bcast(p::DHCP_REQUEST, Some((offer.ip, offer.server)));
        if let Some(ack) = wait(1500, || { let (_, d) = take_udp(68)?; if d.get(28..34) != Some(me.as_slice()) { return None; } p::parse_dhcp(&d, xid).filter(|l| l.kind == p::DHCP_ACK || l.kind == p::DHCP_NAK) }) {
            if ack.kind == p::DHCP_ACK && ack.ip == offer.ip && ack.server == offer.server && ack.ip != [0; 4] { return Some(ack); }
        }
    }
    None
}

/// Wait (up to 10 s) for DHCP to finish when a request arrives during boot.
fn wait_configured() -> Result<Config, &'static str> {
    if NIC.lock().is_none() { return Err("no network adapter"); }
    wait(10_000, || *CONFIG.lock()).ok_or("network not configured")
}
pub fn ping(dst: Ip, timeout_ms: u64) -> Result<u64, &'static str> {
    wait_configured()?;
    static SEQ: AtomicU16 = AtomicU16::new(1);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed); let id = 0x484B;
    let t0 = crate::time::uptime_ns();
    if !send_ip(dst, 1, &p::icmp_echo(8, id, seq, b"HashKineticOS ping payload")) { return Err("host unreachable (no ARP reply)"); }
    wait(timeout_ms, || { let mut e = ECHO.lock(); let i = e.iter().position(|&x| x == (id, seq))?; e.remove(i); Some(()) }).ok_or("timed out")?;
    Ok((crate::time::uptime_ns() - t0) / 1000)
}
pub fn resolve(name: &str) -> Result<Ip, &'static str> {
    if let Some(ip) = p::parse_ip(name) { return Ok(ip); }
    lookup(name, p::DNS_A)?.into_iter().next().and_then(|r| r.try_into().ok()).ok_or("no IPv4 address (A record) for this name")
}
pub fn resolve6(name: &str) -> Result<Ip6, &'static str> {
    if let Some(ip) = v6::parse_ip6(name.trim_start_matches('[').trim_end_matches(']')) { return Ok(ip); }
    lookup(name, p::DNS_AAAA)?.into_iter().next().and_then(|r| r.try_into().ok()).ok_or("no IPv6 address (AAAA record) for this name")
}
/// DNS query (A or AAAA) over every configured server: IPv4 servers first, then IPv6 servers.
pub fn lookup(name: &str, qtype: u16) -> Result<Vec<Vec<u8>>, &'static str> {
    if NIC.lock().is_none() { return Err("no network adapter"); }
    if CONFIG.lock().is_none() && !CONFIG6.lock().is_some_and(|c| c.global.is_some()) {
        let _ = wait(10_000, || (CONFIG.lock().is_some() || CONFIG6.lock().is_some_and(|c| c.global.is_some())).then_some(()));
    }
    static ID: AtomicU16 = AtomicU16::new(0x2000);
    let epoch = DNS_EPOCH.load(Ordering::Relaxed);
    let (s4, s6) = (dns4_servers(), dns6_servers());
    if s4.is_empty() && s6.is_empty() { return Err("no DNS server configured"); }
    let key = name.trim_end_matches('.').to_ascii_lowercase();
    if p::dns_query_type(0, &key, qtype).is_none() { return Err("invalid name"); }
    { let now = crate::time::uptime_ms(); let mut cache = DNS_CACHE.lock(); cache.retain(|e| e.2 > now);
      if DNS_EPOCH.load(Ordering::Relaxed) != epoch { return Err("network configuration changed during DNS lookup"); }
      if let Some(e) = cache.iter().find(|e| e.0 == key && e.1 == qtype) { DNS_HITS.fetch_add(1, Ordering::Relaxed); return Ok(e.3.clone()); } }
    let mut sent = false;
    for _ in 0..2 {
        for srv in s4.iter().map(|a| Addr::V4(*a)).chain(s6.iter().map(|a| Addr::V6(*a))) {
            if DNS_EPOCH.load(Ordering::Relaxed) != epoch { return Err("network configuration changed during DNS lookup"); }
            let id = ID.fetch_add(1, Ordering::Relaxed); let Some(port) = udp4_bind(0) else { return Err("no DNS socket available"); };
            let Some(q) = p::dns_query_type(id, &key, qtype) else { udp4_unbind(port); return Err("invalid name"); };
            let ok = match srv { Addr::V4(d) => CONFIG.lock().is_some() && send_ip(d, 17, &p::udp(port, 53, &q)), Addr::V6(d) => match src6_for(&d) { Some(src) => send_ip6(&d, 17, &v6::udp6(&src, &d, port, 53, &q), 64), None => false } };
            if !ok { udp4_unbind(port); continue; } sent = true;
            let r = wait(1500, || { let (src, sport, d) = udp_take(port)?; if src != srv || sport != 53 { return None; } if d.len() < q.len() || d[2] & 0x80 == 0 || d[2] & 0x7a != 0 || d[4..6] != [0, 1] || !d[12..q.len()].eq_ignore_ascii_case(&q[12..]) { return None; } p::dns_answers_ttl(&d, id, qtype) });
            udp4_unbind(port);
            if let Some((r, ttl)) = r {
                // A validated NXDOMAIN or NODATA is a reply, not packet loss.
                if r.is_empty() {
                    if DNS_EPOCH.load(Ordering::Relaxed) != epoch { return Err("network configuration changed during DNS lookup"); }
                    DNS_OK.fetch_add(1, Ordering::Relaxed);
                    return Ok(r);
                }
                if ttl > 0 { let mut cache = DNS_CACHE.lock(); if DNS_EPOCH.load(Ordering::Relaxed) == epoch { cache.retain(|e| e.0 != key || e.1 != qtype); if cache.len() >= 64 { cache.remove(0); } cache.push((key.clone(), qtype, crate::time::uptime_ms().saturating_add(u64::from(ttl.min(300))*1000), r.clone())); } }
                if DNS_EPOCH.load(Ordering::Relaxed) != epoch { return Err("network configuration changed during DNS lookup"); }
                DNS_OK.fetch_add(1, Ordering::Relaxed); return Ok(r); }
        }
    }
    DNS_FAIL.fetch_add(1, Ordering::Relaxed);
    Err(if sent { "no answer from DNS servers" } else { "DNS servers unreachable" })
}
/// One traceroute probe: ICMP / ICMPv6 echo with hop limit `ttl`. Returns who answered and the round trip in microseconds.
pub fn trace(dst: Addr, ttl: u8, timeout_ms: u64) -> Result<(Probe, Addr, u64), &'static str> {
    static SEQ: AtomicU16 = AtomicU16::new(1);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let t0 = crate::time::uptime_ns();
    match dst {
        Addr::V4(d) => {
            let cfg = wait_configured()?; let m = resolve_mac(d).ok_or("gateway unreachable (no ARP reply)")?;
            let e = p::icmp_echo(8, TRACE_ID, seq, b"HashKineticOS traceroute");
            if !send_frame(&p::ethernet(m, cfg.mac, 0x0800, &p::ipv4_ttl(cfg.ip, d, 1, IP_ID.fetch_add(1, Ordering::Relaxed), ttl, &e))) { return Err("send failed"); }
        }
        Addr::V6(d) => { if !send_ip6(&d, 58, &v6::icmp6(&[0; 16], &d, v6::ECHO_REQ, &v6::echo_body(TRACE_ID, seq, b"HashKineticOS traceroute")), ttl) { return Err("no IPv6 route or neighbor"); } }
    }
    let (k, from) = wait(timeout_ms, || { let mut t = TRACE.lock(); let i = t.iter().position(|x| x.1 == seq)?; let e = t.remove(i); Some((e.0, e.2)) }).ok_or("timed out")?;
    Ok((k, from, (crate::time::uptime_ns() - t0) / 1000))
}
/// Neighbor caches (ARP + NDP), routes and settings as text for terminal tools.
pub fn neighbors() -> String {
    let mut s = String::new();
    for (ip, m) in ARP.lock().iter() { s += &format!("{} {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} ipv4\n", p::fmt_ip(*ip), m[0], m[1], m[2], m[3], m[4], m[5]); }
    for (ip, m) in NDP.lock().iter() { s += &format!("{} {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} ipv6\n", v6::fmt_ip6(ip), m[0], m[1], m[2], m[3], m[4], m[5]); }
    s
}
pub fn routes() -> String {
    let mut s = String::new();
    if let Some(c) = *CONFIG.lock() {
        let pl = netcfg::prefix_of(c.mask); let net = netcfg::mask(pl); let n: Ip = core::array::from_fn(|i| c.ip[i] & net[i]);
        s += &format!("ipv4 {}/{} on-link {}\nipv4 0.0.0.0/0 via {} {}\n", p::fmt_ip(n), pl, p::fmt_ip(c.ip), p::fmt_ip(c.router), p::fmt_ip(c.ip));
    }
    if let Some(c) = *CONFIG6.lock() {
        s += &format!("ipv6 fe80::/64 on-link {}\n", v6::fmt_ip6(&c.link_local));
        if let Some(g) = c.global {
            let mut n = g; for (i, b) in n.iter_mut().enumerate() { let bits = (c.prefix as i32 - i as i32 * 8).clamp(0, 8); *b &= if bits == 0 { 0 } else { 0xffu8 << (8 - bits) }; }
            s += &format!("ipv6 {}/{} on-link {}\n", v6::fmt_ip6(&n), c.prefix, v6::fmt_ip6(&g));
            if let Some(r) = c.static_gw.or(c.router.map(|r| r.0)) { s += &format!("ipv6 ::/0 via {} {}\n", v6::fmt_ip6(&r), v6::fmt_ip6(&g)); }
        }
    }
    s
}
pub fn local_ip() -> Option<Ip> { CONFIG.lock().map(|c| c.ip) }
pub fn configured() -> Result<Config, &'static str> { wait_configured() }
pub fn lease_status() -> String {
    if settings().v4_static { return "IPv4: static configuration".into(); }
    match *LEASE_TIMES.lock() {
        Some((_, end)) => format!("DHCP lease remaining: {} s", end.saturating_sub(crate::time::uptime_ms()) / 1000),
        None => "DHCP: awaiting lease".into(),
    }
}
pub fn dns_status() -> String { format!("DNS replies: {} | failed: {} | cache hits: {}", DNS_OK.load(Ordering::Relaxed), DNS_FAIL.load(Ordering::Relaxed), DNS_HITS.load(Ordering::Relaxed)) }
pub fn connection_state() -> &'static str {
    let link = NIC.lock().as_ref().map(|n| n.link_up());
    match link { None => "No driver", Some(false) => "Offline", Some(true) => {
        if CONFIG.lock().is_some() || CONFIG6.lock().as_ref().is_some_and(|c| c.global.is_some()) { "Connected" } else { "Configuring" }
    } }
}
pub fn info() -> String {
    let Some(m) = mac() else { return "No supported network adapter found (HKOS drives Intel e1000-family, virtio-net, AMD PCnet and Realtek RTL8139).\n".into(); };
    let (link, drv) = NIC.lock().as_ref().map(|n| (n.link_up(), n.driver())).unwrap_or((false, "?"));
    let mut s = format!("eth0  {}  mac {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}  link {}\n", drv, m[0], m[1], m[2], m[3], m[4], m[5], if link { "up" } else { "down" });
    let c4 = *CONFIG.lock();
    match c4 {
        Some(c) => s += &format!("      inet {}  mask {}  gateway {}  ({})\n", p::fmt_ip(c.ip), p::fmt_ip(c.mask), p::fmt_ip(c.router), if settings().v4_static { "fixed" } else { "DHCP" }),
        None => s += "      not configured (DHCP failed or pending)\n",
    }
    let d4: Vec<String> = dns4_servers().iter().map(|d| p::fmt_ip(*d)).collect();
    s += &format!("      dns {}\n", if d4.is_empty() { "none".into() } else { d4.join(", ") });
    let c6 = *CONFIG6.lock();
    match c6 {
        Some(c) => {
            s += &format!("      inet6 {}  (link-local)\n", v6::fmt_ip6(&c.link_local));
            match c.global { Some(g) => s += &format!("      inet6 {}/{}  ({})\n", v6::fmt_ip6(&g), c.prefix, if c.static_addr { "fixed" } else { "SLAAC" }), None => s += "      inet6 no global address (no router advertisement)\n" }
            if let Some(r) = c.static_gw.or(c.router.map(|r| r.0)) { s += &format!("      gateway6 {}\n", v6::fmt_ip6(&r)); }
            let d6: Vec<String> = dns6_servers().iter().map(v6::fmt_ip6).collect();
            if !d6.is_empty() { s += &format!("      dns6 {}\n", d6.join(", ")); }
        }
        None => s += "      inet6 not started\n",
    }
    s += &format!("      {}\n      {}\n", dns_status(), lease_status());
    s += &format!("      rx {} packets  tx {} packets\n", RX_PACKETS.load(Ordering::Relaxed), TX_PACKETS.load(Ordering::Relaxed)); s
}

fn run_dhcp() {
    match dhcp() {
        Some(l) if !settings().v4_static => {
            let me = mac().unwrap_or_default();
            *CONFIG.lock() = Some(Config { ip: l.ip, mask: if l.mask == [0; 4] { [255, 255, 255, 0] } else { l.mask }, router: l.router, dns: if l.dns == [0; 4] { l.router } else { l.dns }, mac: me });
            let now = crate::time::uptime_ms();
            let duration = u64::from(if l.lease_secs == 0 { 60 } else { l.lease_secs }) * 1000;
            *LEASE_TIMES.lock() = Some((now.saturating_add(duration / 2), now.saturating_add(duration)));
            ARP.lock().clear();
            { let mut cache = DNS_CACHE.lock(); DNS_EPOCH.fetch_add(1, Ordering::Relaxed); cache.clear(); }
            crate::kprintln!("HKOS_DHCP_OK ip={} gateway={} dns={} lease={}s", p::fmt_ip(l.ip), p::fmt_ip(l.router), p::fmt_ip(l.dns), l.lease_secs);
        }
        Some(_) => {}
        None => crate::kprintln!("HKOS_DHCP_FAILED"),
    }
}
extern "C" fn netd(_: u64) {
    load_settings();
    REDHCP.store(false, Ordering::SeqCst);
    if !settings().v4_static { run_dhcp(); }
    start6();
    let mut last_link = NIC.lock().as_ref().is_some_and(|n| n.link_up());
    let mut retry_at = crate::time::uptime_ms().saturating_add(15_000);
    loop {
        poll(); crate::tcp::tick();
        let link = NIC.lock().as_ref().is_some_and(|n| n.link_up());
        let now = crate::time::uptime_ms();
        if link != last_link {
            crate::kprintln!("HKOS_NET_LINK up={}", link);
            ARP.lock().clear(); NDP.lock().clear(); { let mut cache = DNS_CACHE.lock(); DNS_EPOCH.fetch_add(1, Ordering::Relaxed); cache.clear(); }
            if !settings().v4_static { *CONFIG.lock() = None; *LEASE_TIMES.lock() = None; REDHCP.store(true, Ordering::SeqCst); }
            if link { RESOLICIT6.store(true, Ordering::SeqCst); }
            last_link = link;
        }
        let lease = *LEASE_TIMES.lock();
        if !settings().v4_static && lease.is_some_and(|(_, end)| now >= end) {
            *CONFIG.lock() = None; *LEASE_TIMES.lock() = None; ARP.lock().clear();
            { let mut cache = DNS_CACHE.lock(); DNS_EPOCH.fetch_add(1, Ordering::Relaxed); cache.clear(); }
        }
        let refresh_due = lease.is_some_and(|(refresh, _)| now >= refresh);
        if link && !settings().v4_static && (REDHCP.swap(false, Ordering::SeqCst) || (now >= retry_at && (CONFIG.lock().is_none() || refresh_due))) {
            run_dhcp(); retry_at = crate::time::uptime_ms().saturating_add(15_000);
        }
        if RESOLICIT6.swap(false, Ordering::SeqCst) { solicit_router(); }
        crate::sched::sleep_ms(10);
    }
}
pub fn init() { if crate::drivers::nic::init() { crate::sched::spawn_kernel("netd", netd, 0, crate::sched::PRIO_IDLE_WORK); } else { crate::kprintln!("HKOS_NIC none"); } }
