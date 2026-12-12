// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! IPv6 essentials: addresses, header, ICMPv6 (echo, NDP: RS/RA/NS/NA) and SLAAC.
//! No extension headers, fragments or DHCPv6; such packets are ignored.
use super::net::Mac;
use alloc::{string::String, vec::Vec};

pub type Ip6 = [u8; 16];
pub const UNSPEC: Ip6 = [0; 16];
pub const ALL_NODES: Ip6 = [0xff, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
pub const ALL_ROUTERS: Ip6 = [0xff, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2];
pub const ECHO_REQ: u8 = 128; pub const ECHO_REP: u8 = 129;
pub const RS: u8 = 133; pub const RA: u8 = 134; pub const NS: u8 = 135; pub const NA: u8 = 136;

fn eui64(mac: Mac) -> [u8; 8] { [mac[0] ^ 2, mac[1], mac[2], 0xff, 0xfe, mac[3], mac[4], mac[5]] }
pub fn with_iid(prefix: &[u8; 8], mac: Mac) -> Ip6 { let mut a = [0u8; 16]; a[..8].copy_from_slice(prefix); a[8..].copy_from_slice(&eui64(mac)); a }
pub fn link_local(mac: Mac) -> Ip6 { with_iid(&[0xfe, 0x80, 0, 0, 0, 0, 0, 0], mac) }
pub fn solicited_node(ip: &Ip6) -> Ip6 { let mut a = [0xff, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0xff, 0, 0, 0]; a[13..].copy_from_slice(&ip[13..]); a }
pub fn multicast_mac(ip: &Ip6) -> Mac { [0x33, 0x33, ip[12], ip[13], ip[14], ip[15]] }
pub fn is_multicast(ip: &Ip6) -> bool { ip[0] == 0xff }
pub fn is_link_local(ip: &Ip6) -> bool { ip[0] == 0xfe && ip[1] & 0xc0 == 0x80 }
pub fn same_prefix64(a: &Ip6, b: &Ip6) -> bool { a[..8] == b[..8] }

pub fn ipv6(src: &Ip6, dst: &Ip6, next: u8, hop: u8, payload: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(40 + payload.len());
    b.extend_from_slice(&[0x60, 0, 0, 0]); b.extend_from_slice(&(payload.len() as u16).to_be_bytes()); b.push(next); b.push(hop);
    b.extend_from_slice(src); b.extend_from_slice(dst); b.extend_from_slice(payload); b
}
pub struct Ipv6<'a> { pub src: Ip6, pub dst: Ip6, pub next: u8, pub hop: u8, pub payload: &'a [u8] }
pub fn parse_ipv6(p: &[u8]) -> Option<Ipv6<'_>> {
    if p.len() < 40 || p[0] >> 4 != 6 { return None; }
    let len = u16::from_be_bytes([p[4], p[5]]) as usize;
    if 40 + len > p.len() { return None; }
    Some(Ipv6 { src: p[8..24].try_into().ok()?, dst: p[24..40].try_into().ok()?, next: p[6], hop: p[7], payload: &p[40..40 + len] })
}
/// Upper-layer checksum with the IPv6 pseudo-header (RFC 8200 8.1).
pub fn checksum6(src: &Ip6, dst: &Ip6, next: u8, data: &[u8]) -> u16 {
    let mut b = Vec::with_capacity(40 + data.len());
    b.extend_from_slice(src); b.extend_from_slice(dst); b.extend_from_slice(&(data.len() as u32).to_be_bytes()); b.extend_from_slice(&[0, 0, 0, next]); b.extend_from_slice(data);
    super::net::checksum(&b)
}
pub fn icmp6(src: &Ip6, dst: &Ip6, kind: u8, body: &[u8]) -> Vec<u8> {
    let mut m = Vec::with_capacity(4 + body.len()); m.extend_from_slice(&[kind, 0, 0, 0]); m.extend_from_slice(body);
    let c = checksum6(src, dst, 58, &m); m[2..4].copy_from_slice(&c.to_be_bytes()); m
}
/// Valid ICMPv6 message: checksum correct, and NDP messages carry hop limit 255 and code 0 (RFC 4861 checks).
pub fn icmp6_valid(ip: &Ipv6) -> bool {
    let m = ip.payload;
    if m.len() < 8 || checksum6(&ip.src, &ip.dst, 58, m) != 0 { return false; }
    if (RS..=NA).contains(&m[0]) && (ip.hop != 255 || m[1] != 0) { return false; }
    true
}
fn lla_opt(kind: u8, mac: Mac) -> [u8; 8] { [kind, 1, mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]] }
pub fn ns_body(target: &Ip6, mac: Option<Mac>) -> Vec<u8> { let mut b = Vec::from([0u8; 4]); b.extend_from_slice(target); if let Some(m) = mac { b.extend_from_slice(&lla_opt(1, m)); } b }
pub fn na_body(target: &Ip6, mac: Mac, solicited: bool) -> Vec<u8> { let mut b = Vec::from([if solicited { 0x60 } else { 0x20 }, 0, 0, 0]); b.extend_from_slice(target); b.extend_from_slice(&lla_opt(2, mac)); b }
pub fn rs_body(mac: Mac) -> Vec<u8> { let mut b = Vec::from([0u8; 4]); b.extend_from_slice(&lla_opt(1, mac)); b }
pub fn echo_body(id: u16, seq: u16, data: &[u8]) -> Vec<u8> { let mut b = Vec::new(); b.extend_from_slice(&id.to_be_bytes()); b.extend_from_slice(&seq.to_be_bytes()); b.extend_from_slice(data); b }

fn options(mut o: &[u8], mut f: impl FnMut(u8, &[u8])) -> bool {
    while !o.is_empty() {
        if o.len() < 2 || o[1] == 0 || o.len() < o[1] as usize * 8 { return false; }
        let n = o[1] as usize * 8; f(o[0], &o[..n]); o = &o[n..];
    }
    true
}
/// Target address and link-layer address option of an NS (option 1) or NA (option 2).
pub fn parse_nd(m: &[u8]) -> Option<(Ip6, Option<Mac>)> {
    if m.len() < 24 || !(m[0] == NS || m[0] == NA) { return None; }
    let target: Ip6 = m[8..24].try_into().ok()?; if is_multicast(&target) { return None; }
    let want = if m[0] == NS { 1 } else { 2 }; let mut mac = None;
    if !options(&m[24..], |k, o| if k == want && o.len() >= 8 { mac = Some([o[2], o[3], o[4], o[5], o[6], o[7]]); }) { return None; }
    Some((target, mac))
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RouterAdvert { pub lifetime: u16, pub prefix: Option<[u8; 8]>, pub router_mac: Option<Mac>, pub dns: Option<Ip6>, pub mtu: Option<u32> }
pub fn parse_ra(m: &[u8]) -> Option<RouterAdvert> {
    if m.len() < 16 || m[0] != RA { return None; }
    let mut r = RouterAdvert { lifetime: u16::from_be_bytes([m[6], m[7]]), ..Default::default() };
    let ok = options(&m[16..], |k, o| match k {
        1 if o.len() >= 8 => r.router_mac = Some([o[2], o[3], o[4], o[5], o[6], o[7]]),
        // Prefix information: only /64 with the autonomous flag and a non-zero valid lifetime is usable for SLAAC (RFC 4862 5.5.3).
        3 if o.len() >= 32 && o[2] == 64 && o[3] & 0x40 != 0 && u32::from_be_bytes([o[4], o[5], o[6], o[7]]) > 0 && !(o[16] == 0xfe && o[17] & 0xc0 == 0x80) && o[16] != 0xff => {
            if r.prefix.is_none() { r.prefix = o[16..24].try_into().ok(); }
        }
        5 if o.len() >= 8 => r.mtu = Some(u32::from_be_bytes([o[4], o[5], o[6], o[7]])),
        25 if o.len() >= 24 => if r.dns.is_none() { r.dns = o[8..24].try_into().ok(); },
        _ => {}
    });
    ok.then_some(r)
}

/// UDP over IPv6; the checksum is mandatory (RFC 8200 8.1), 0 is sent as 0xffff.
pub fn udp6(src: &Ip6, dst: &Ip6, sport: u16, dport: u16, data: &[u8]) -> Vec<u8> {
    let mut u = Vec::with_capacity(8 + data.len());
    u.extend_from_slice(&sport.to_be_bytes()); u.extend_from_slice(&dport.to_be_bytes()); u.extend_from_slice(&((8 + data.len()) as u16).to_be_bytes()); u.extend_from_slice(&[0, 0]); u.extend_from_slice(data);
    let c = checksum6(src, dst, 17, &u); u[6..8].copy_from_slice(&(if c == 0 { 0xffff } else { c }).to_be_bytes()); u
}
/// (source port, destination port, payload) of a UDP datagram whose IPv6 checksum verifies.
pub fn parse_udp6<'a>(ip: &Ipv6<'a>) -> Option<(u16, u16, &'a [u8])> {
    let p = ip.payload; if p.len() < 8 { return None; }
    let len = u16::from_be_bytes([p[4], p[5]]) as usize;
    if len < 8 || len > p.len() || p[6..8] == [0, 0] || checksum6(&ip.src, &ip.dst, 17, &p[..len]) != 0 { return None; }
    Some((u16::from_be_bytes([p[0], p[1]]), u16::from_be_bytes([p[2], p[3]]), &p[8..len]))
}
/// An IPv4 or IPv6 peer address.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Addr { V4(super::net::Ip), V6(Ip6) }
impl Addr {
    pub fn fmt(&self) -> String { match self { Addr::V4(a) => super::net::fmt_ip(*a), Addr::V6(a) => fmt_ip6(a) } }
    pub fn parse(s: &str) -> Option<Addr> { let s = s.trim_start_matches('[').trim_end_matches(']'); super::net::parse_ip(s).map(Addr::V4).or_else(|| parse_ip6(s).map(Addr::V6)) }
}
/// Traceroute: what an ICMP / ICMPv6 message says about our echo probe `(id, seq)`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Probe { Reached, TimeExceeded, Unreachable }
/// `m` is an ICMP (v6 = false) or ICMPv6 message; errors quote our original header + echo id/seq.
pub fn probe_reply(m: &[u8], v6: bool) -> Option<(Probe, u16, u16)> {
    let (echo, exceeded, unreach) = if v6 { (ECHO_REP, 3u8, 1u8) } else { (0, 11, 3) };
    let k = *m.first()?;
    let id_seq = |o: usize| Some((u16::from_be_bytes([*m.get(o)?, *m.get(o + 1)?]), u16::from_be_bytes([*m.get(o + 2)?, *m.get(o + 3)?])));
    if k == echo { let (i, s) = id_seq(4)?; return Some((Probe::Reached, i, s)); }
    if k != exceeded && k != unreach { return None; }
    let inner = if v6 { if *m.get(8)? >> 4 != 6 || *m.get(8 + 6)? != 58 { return None; } 8 + 40 } else { let h = *m.get(8)?; if h >> 4 != 4 || *m.get(8 + 9)? != 1 { return None; } 8 + (h & 15) as usize * 4 };
    let want = if v6 { ECHO_REQ } else { 8 }; if *m.get(inner)? != want { return None; }
    let (i, s) = id_seq(inner + 4)?;
    Some((if k == exceeded { Probe::TimeExceeded } else { Probe::Unreachable }, i, s))
}
pub fn fmt_ip6(a: &Ip6) -> String {
    let w: Vec<u16> = (0..8).map(|i| u16::from_be_bytes([a[2 * i], a[2 * i + 1]])).collect();
    let (mut best, mut len, mut i) = (8, 0, 0);
    while i < 8 { if w[i] == 0 { let s = i; while i < 8 && w[i] == 0 { i += 1; } if i - s > len && i - s > 1 { best = s; len = i - s; } } else { i += 1; } }
    let part = |r: &[u16]| r.iter().map(|x| alloc::format!("{:x}", x)).collect::<Vec<_>>().join(":");
    if best == 8 { part(&w) } else { alloc::format!("{}::{}", part(&w[..best]), part(&w[best + len..])) }
}
pub fn parse_ip6(s: &str) -> Option<Ip6> {
    if !s.contains(':') || s.matches("::").count() > 1 { return None; }
    let groups = |p: &str| -> Option<Vec<u16>> { if p.is_empty() { return Some(Vec::new()); } p.split(':').map(|g| if g.is_empty() || g.len() > 4 { None } else { u16::from_str_radix(g, 16).ok() }).collect() };
    let (head, tail) = match s.split_once("::") { Some((h, t)) => (groups(h)?, Some(groups(t)?)), None => (groups(s)?, None) };
    let mut w = [0u16; 8];
    match tail {
        None => { if head.len() != 8 { return None; } w.copy_from_slice(&head); }
        Some(t) => { if head.len() + t.len() > 7 { return None; } w[..head.len()].copy_from_slice(&head); w[8 - t.len()..].copy_from_slice(&t); }
    }
    let mut a = [0u8; 16]; for i in 0..8 { a[2 * i..2 * i + 2].copy_from_slice(&w[i].to_be_bytes()); } Some(a)
}

#[cfg(test)]
mod tests {
    use super::*;
    const MAC: Mac = [0x52, 0x54, 0x00, 0x12, 0x34, 0x56];
    #[test] fn slaac_and_link_local_follow_eui64() {
        assert_eq!(fmt_ip6(&link_local(MAC)), "fe80::5054:ff:fe12:3456");
        assert_eq!(fmt_ip6(&with_iid(&[0xfe, 0xc0, 0, 0, 0, 0, 0, 0], MAC)), "fec0::5054:ff:fe12:3456");
        assert_eq!(fmt_ip6(&solicited_node(&link_local(MAC))), "ff02::1:ff12:3456");
        assert_eq!(multicast_mac(&ALL_ROUTERS), [0x33, 0x33, 0, 0, 0, 2]);
    }
    #[test] fn text_round_trips_and_rejects_junk() {
        for s in ["::", "::1", "fe80::1", "2001:db8::8:800:200c:417a", "1:2:3:4:5:6:7:8"] { assert_eq!(fmt_ip6(&parse_ip6(s).unwrap()), s); }
        for s in ["1.2.3.4", ":::", "1::2::3", "12345::", "1:2:3:4:5:6:7:8:9", "1:2:3:4:5:6:7::8", "g::1"] { assert!(parse_ip6(s).is_none(), "{}", s); }
    }
    #[test] fn icmp6_checksum_verifies_and_ndp_needs_hop_255() {
        let (s, d) = (link_local(MAC), ALL_ROUTERS);
        let m = icmp6(&s, &d, RS, &rs_body(MAC)); let pkt = ipv6(&s, &d, 58, 255, &m);
        let ip = parse_ipv6(&pkt).unwrap(); assert!(icmp6_valid(&ip));
        let pkt = ipv6(&s, &d, 58, 64, &m); assert!(!icmp6_valid(&parse_ipv6(&pkt).unwrap()));
        let mut bad = m.clone(); bad[5] ^= 1; let pkt = ipv6(&s, &d, 58, 255, &bad); assert!(!icmp6_valid(&parse_ipv6(&pkt).unwrap()));
    }
    #[test] fn ns_na_round_trip() {
        let t = link_local(MAC);
        let ns = icmp6(&UNSPEC, &solicited_node(&t), NS, &ns_body(&t, Some(MAC))); assert_eq!(parse_nd(&ns), Some((t, Some(MAC))));
        let na = icmp6(&t, &ALL_NODES, NA, &na_body(&t, MAC, true)); assert_eq!(parse_nd(&na), Some((t, Some(MAC))));
        let mut zero = ns.clone(); zero.extend_from_slice(&[1, 0]); assert_eq!(parse_nd(&zero), None); // zero-length option
    }
    #[test] fn ra_accepts_only_autonomous_64_prefixes() {
        let mut ra = Vec::from([RA, 0, 0, 0, 64, 0, 0x07, 0x08, 0, 0, 0, 0, 0, 0, 0, 0]);
        ra.extend_from_slice(&[1, 1, 0x52, 0x55, 10, 0, 2, 2]);
        let mut pi = Vec::from([3, 4, 64, 0xC0, 0, 0, 0x0e, 0x10, 0, 0, 0x0e, 0x10, 0, 0, 0, 0]); pi.extend_from_slice(&[0xfe, 0xc0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        ra.extend_from_slice(&pi);
        let r = parse_ra(&ra).unwrap(); assert_eq!(r.lifetime, 0x0708); assert_eq!(r.prefix, Some([0xfe, 0xc0, 0, 0, 0, 0, 0, 0])); assert_eq!(r.router_mac, Some([0x52, 0x55, 10, 0, 2, 2]));
        let mut no_a = ra.clone(); no_a[16 + 8 + 3] = 0x80; assert_eq!(parse_ra(&no_a).unwrap().prefix, None);
        let mut p48 = ra.clone(); p48[16 + 8 + 2] = 48; assert_eq!(parse_ra(&p48).unwrap().prefix, None);
        let mut cut = ra.clone(); cut.truncate(ra.len() - 4); assert_eq!(parse_ra(&cut), None);
    }
    #[test] fn udp6_checksum_round_trip() {
        let (a, b) = (parse_ip6("2001:db8::1").unwrap(), parse_ip6("2001:db8::53").unwrap());
        let pkt = ipv6(&a, &b, 17, 64, &udp6(&a, &b, 40000, 53, b"query")); let ip = parse_ipv6(&pkt).unwrap();
        assert_eq!(parse_udp6(&ip), Some((40000, 53, &b"query"[..])));
        let mut bad = pkt.clone(); bad[50] ^= 1; assert_eq!(parse_udp6(&parse_ipv6(&bad).unwrap()), None);
        let mut zero = pkt.clone(); zero[46] = 0; zero[47] = 0; assert_eq!(parse_udp6(&parse_ipv6(&zero).unwrap()), None);
    }
    #[test] fn tcp_over_ipv6_checksums_with_the_v6_pseudo_header() {
        use super::super::net::tcp;
        let (a, b) = (parse_ip6("2001:db8::1").unwrap(), parse_ip6("2001:db8::2").unwrap());
        let s = tcp::build_on(&a, &b, &tcp::Seg { sport: 50000, dport: 443, seq: 7, ack: 0, flags: tcp::SYN, window: 1000, data: &[], mss: None });
        let p = tcp::parse_on(&a, &b, &s).unwrap(); assert_eq!((p.sport, p.dport, p.seq, p.mss), (50000, 443, 7, Some(1400)));
        assert!(tcp::parse_on(&a, &parse_ip6("2001:db8::3").unwrap(), &s).is_none());
    }
    #[test] fn traceroute_matches_only_our_probes() {
        let (a, b) = (parse_ip6("2001:db8::1").unwrap(), parse_ip6("2001:db8::9").unwrap());
        let orig = ipv6(&a, &b, 58, 1, &icmp6(&a, &b, ECHO_REQ, &echo_body(0x484b, 3, b"x")));
        let mut te = Vec::from([3u8, 0, 0, 0, 0, 0, 0, 0]); te.extend_from_slice(&orig);
        assert_eq!(probe_reply(&te, true), Some((Probe::TimeExceeded, 0x484b, 3)));
        let rep = icmp6(&b, &a, ECHO_REP, &echo_body(0x484b, 4, b"x")); assert_eq!(probe_reply(&rep, true), Some((Probe::Reached, 0x484b, 4)));
        let o4 = super::super::net::ipv4_ttl([10, 0, 2, 15], [8, 8, 8, 8], 1, 1, 1, &super::super::net::icmp_echo(8, 0x484b, 5, b"x"));
        let mut t4 = Vec::from([11u8, 0, 0, 0, 0, 0, 0, 0]); t4.extend_from_slice(&o4); assert_eq!(probe_reply(&t4, false), Some((Probe::TimeExceeded, 0x484b, 5)));
        t4[8 + 9] = 17; assert_eq!(probe_reply(&t4, false), None);
        for n in 0..200 { let _ = probe_reply(&te[..n.min(te.len())], true); let _ = probe_reply(&t4[..n.min(t4.len())], false); }
        assert_eq!(Addr::parse("[::1]"), Some(Addr::V6(parse_ip6("::1").unwrap()))); assert_eq!(Addr::parse("10.0.0.1"), Some(Addr::V4([10, 0, 0, 1])));
    }
    #[test] fn malformed_packets_never_panic() {
        let mut x: u32 = 0x1234_5678;
        for n in 0..20_000 { let mut b = Vec::new(); for _ in 0..(n % 120) { x ^= x << 13; x ^= x >> 17; x ^= x << 5; b.push(x as u8); } if !b.is_empty() { b[0] = 0x60; }
            if let Some(ip) = parse_ipv6(&b) { let _ = icmp6_valid(&ip); }
            if let Some(ip) = parse_ipv6(&b) { let _ = parse_udp6(&ip); } let _ = probe_reply(&b, true); let _ = probe_reply(&b, false);
            let _ = parse_nd(&b); let _ = parse_ra(&b); if b.len() > 1 { b[0] = RA; let _ = parse_ra(&b); b[0] = NS; let _ = parse_nd(&b); } }
    }
}
