// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Network protocol encoding/decoding: Internet checksum, Ethernet/ARP/IPv4/
//! ICMP/UDP framing, DHCP client messages and DNS A queries.
use alloc::{string::String, vec::Vec};

pub type Mac = [u8; 6];
pub type Ip = [u8; 4];
pub const BROADCAST: Mac = [0xff; 6];

pub fn checksum(data: &[u8]) -> u16 {
    let mut s = 0u32;
    for c in data.chunks(2) { s += u16::from_be_bytes([c[0], *c.get(1).unwrap_or(&0)]) as u32; s = (s & 0xffff) + (s >> 16); }
    while s > 0xffff { s = (s & 0xffff) + (s >> 16); }
    !(s as u16)
}
pub fn ethernet(dst: Mac, src: Mac, ethertype: u16, payload: &[u8]) -> Vec<u8> {
    let mut f = Vec::with_capacity(14 + payload.len());
    f.extend_from_slice(&dst); f.extend_from_slice(&src); f.extend_from_slice(&ethertype.to_be_bytes()); f.extend_from_slice(payload);
    while f.len() < 60 { f.push(0); }
    f
}
pub fn arp(op: u16, smac: Mac, sip: Ip, tmac: Mac, tip: Ip) -> Vec<u8> {
    let mut p = Vec::with_capacity(28);
    p.extend_from_slice(&[0, 1, 8, 0, 6, 4]); p.extend_from_slice(&op.to_be_bytes());
    p.extend_from_slice(&smac); p.extend_from_slice(&sip); p.extend_from_slice(&tmac); p.extend_from_slice(&tip); p
}
pub struct Arp { pub op: u16, pub smac: Mac, pub sip: Ip, pub tip: Ip }
pub fn parse_arp(p: &[u8]) -> Option<Arp> {
    if p.len() < 28 || p[..6] != [0, 1, 8, 0, 6, 4] { return None; }
    Some(Arp { op: u16::from_be_bytes([p[6], p[7]]), smac: p[8..14].try_into().ok()?, sip: p[14..18].try_into().ok()?, tip: p[24..28].try_into().ok()? })
}
pub fn ipv4(src: Ip, dst: Ip, proto: u8, id: u16, payload: &[u8]) -> Vec<u8> { ipv4_ttl(src, dst, proto, id, 64, payload) }
pub fn ipv4_ttl(src: Ip, dst: Ip, proto: u8, id: u16, ttl: u8, payload: &[u8]) -> Vec<u8> {
    let len = 20 + payload.len();
    let mut h = Vec::with_capacity(len);
    h.extend_from_slice(&[0x45, 0]); h.extend_from_slice(&(len as u16).to_be_bytes()); h.extend_from_slice(&id.to_be_bytes());
    h.extend_from_slice(&[0x40, 0, ttl, proto, 0, 0]); h.extend_from_slice(&src); h.extend_from_slice(&dst);
    let c = checksum(&h); h[10..12].copy_from_slice(&c.to_be_bytes());
    h.extend_from_slice(payload); h
}
pub struct Ipv4<'a> { pub src: Ip, pub dst: Ip, pub proto: u8, pub payload: &'a [u8] }
pub fn parse_ipv4(p: &[u8]) -> Option<Ipv4<'_>> {
    if p.len() < 20 || p[0] >> 4 != 4 { return None; }
    let ihl = (p[0] & 15) as usize * 4; let total = u16::from_be_bytes([p[2], p[3]]) as usize;
    if ihl < 20 || total < ihl || total > p.len() || checksum(&p[..ihl]) != 0 { return None; }
    if u16::from_be_bytes([p[6], p[7]]) & 0x3fff != 0 { return None; } // fragments unsupported
    Some(Ipv4 { src: p[12..16].try_into().ok()?, dst: p[16..20].try_into().ok()?, proto: p[9], payload: &p[ihl..total] })
}
pub fn icmp_echo(kind: u8, id: u16, seq: u16, data: &[u8]) -> Vec<u8> {
    let mut m = alloc::vec![kind, 0, 0, 0]; m.extend_from_slice(&id.to_be_bytes()); m.extend_from_slice(&seq.to_be_bytes()); m.extend_from_slice(data);
    let c = checksum(&m); m[2..4].copy_from_slice(&c.to_be_bytes()); m
}
pub fn udp(sport: u16, dport: u16, payload: &[u8]) -> Vec<u8> {
    let mut u = Vec::with_capacity(8 + payload.len());
    u.extend_from_slice(&sport.to_be_bytes()); u.extend_from_slice(&dport.to_be_bytes());
    u.extend_from_slice(&((8 + payload.len()) as u16).to_be_bytes()); u.extend_from_slice(&[0, 0]); // checksum optional in IPv4
    u.extend_from_slice(payload); u
}
pub fn parse_udp(p: &[u8]) -> Option<(u16, u16, &[u8])> {
    if p.len() < 8 { return None; }
    let len = u16::from_be_bytes([p[4], p[5]]) as usize;
    if len < 8 || len > p.len() { return None; }
    Some((u16::from_be_bytes([p[0], p[1]]), u16::from_be_bytes([p[2], p[3]]), &p[8..len]))
}

/// Validate an IPv4 UDP checksum when supplied (zero is legal for IPv4).
pub fn udp4_valid(src: Ip, dst: Ip, packet: &[u8]) -> bool {
    if parse_udp(packet).is_none() { return false; }
    let len = u16::from_be_bytes([packet[4], packet[5]]) as usize;
    if packet[6..8] == [0, 0] { return true; }
    let mut pseudo = Vec::with_capacity(12 + len);
    pseudo.extend_from_slice(&src); pseudo.extend_from_slice(&dst);
    pseudo.extend_from_slice(&[0, 17]); pseudo.extend_from_slice(&(len as u16).to_be_bytes());
    pseudo.extend_from_slice(&packet[..len]); checksum(&pseudo) == 0
}

#[cfg(test)]
#[test]
fn udp4_checksum_validation() {
    let src = [10,0,2,2]; let dst = [10,0,2,15];
    let mut packet = udp(53, 40000, b"abc");
    assert!(udp4_valid(src, dst, &packet));
    let mut pseudo = Vec::new(); pseudo.extend_from_slice(&src); pseudo.extend_from_slice(&dst);
    pseudo.extend_from_slice(&[0,17,0,11]); pseudo.extend_from_slice(&packet);
    let c = checksum(&pseudo); packet[6..8].copy_from_slice(&c.to_be_bytes());
    assert!(udp4_valid(src, dst, &packet)); packet[8] ^= 1;
    assert!(!udp4_valid(src, dst, &packet));
}

pub const DHCP_DISCOVER: u8 = 1; pub const DHCP_OFFER: u8 = 2; pub const DHCP_REQUEST: u8 = 3; pub const DHCP_ACK: u8 = 5; pub const DHCP_NAK: u8 = 6;
pub fn dhcp_message(kind: u8, xid: u32, mac: Mac, requested: Option<(Ip, Ip)>) -> Vec<u8> {
    let mut m = alloc::vec![0u8; 240];
    m[0] = 1; m[1] = 1; m[2] = 6; m[4..8].copy_from_slice(&xid.to_be_bytes()); m[10] = 0x80; // broadcast flag
    m[28..34].copy_from_slice(&mac); m[236..240].copy_from_slice(&[99, 130, 83, 99]);
    m.extend_from_slice(&[53, 1, kind]);
    if let Some((ip, server)) = requested { m.extend_from_slice(&[50, 4]); m.extend_from_slice(&ip); m.extend_from_slice(&[54, 4]); m.extend_from_slice(&server); }
    m.extend_from_slice(&[55, 3, 1, 3, 6, 255]); m
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lease { pub kind: u8, pub ip: Ip, pub server: Ip, pub mask: Ip, pub router: Ip, pub dns: Ip, pub lease_secs: u32 }
pub fn parse_dhcp(p: &[u8], xid: u32) -> Option<Lease> {
    if p.len() < 240 || p[0] != 2 || u32::from_be_bytes(p[4..8].try_into().ok()?) != xid || p[236..240] != [99, 130, 83, 99] { return None; }
    let mut l = Lease { ip: p[16..20].try_into().ok()?, ..Default::default() };
    let mut i = 240;
    while i < p.len() {
        let code = p[i]; if code == 255 { break; } if code == 0 { i += 1; continue; }
        let n = *p.get(i + 1)? as usize; let v = p.get(i + 2..i + 2 + n)?;
        match (code, n) { (53, 1) => l.kind = v[0], (54, 4) => l.server = v.try_into().ok()?, (1, 4) => l.mask = v.try_into().ok()?,
            (3, n) if n >= 4 => l.router = v[..4].try_into().ok()?, (6, n) if n >= 4 => l.dns = v[..4].try_into().ok()?, (51, 4) => l.lease_secs = u32::from_be_bytes(v.try_into().ok()?), _ => {} }
        i += 2 + n;
    }
    if l.kind == 0 { None } else { Some(l) }
}

pub const DNS_A: u16 = 1; pub const DNS_AAAA: u16 = 28;
pub fn dns_query(id: u16, name: &str) -> Option<Vec<u8>> { dns_query_type(id, name, DNS_A) }
pub fn dns_query_type(id: u16, name: &str, qtype: u16) -> Option<Vec<u8>> {
    if name.trim_end_matches('.').len() > 253 || !name.is_ascii() { return None; }
    let mut q = Vec::new();
    q.extend_from_slice(&id.to_be_bytes()); q.extend_from_slice(&[1, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    for label in name.trim_end_matches('.').split('.') { if label.is_empty() || label.len() > 63 { return None; } q.push(label.len() as u8); q.extend_from_slice(label.as_bytes()); }
    q.push(0); q.extend_from_slice(&qtype.to_be_bytes()); q.extend_from_slice(&[0, 1]); Some(q)
}
fn skip_name(p: &[u8], mut i: usize) -> Option<usize> {
    loop { let l = *p.get(i)? as usize; if l == 0 { return Some(i + 1); } if l & 0xC0 == 0xC0 { let low = *p.get(i + 1)? as usize; let target = ((l & 0x3f) << 8) | low; return (target < i && target >= 12).then_some(i + 2); } if l > 63 { return None; } i = i.checked_add(1 + l)?; }
}
/// Return the first A record in a response with matching id.
pub fn dns_answer(p: &[u8], id: u16) -> Option<Ip> { dns_answers(p, id, DNS_A)?.into_iter().next()?.try_into().ok() }
/// All records of `qtype` in a response with matching id. `Some(empty)` means the server answered
/// that there is no such record (or name); `None` means this is not a usable reply.
pub fn dns_answers(p: &[u8], id: u16, qtype: u16) -> Option<Vec<Vec<u8>>> {
    dns_answers_ttl(p, id, qtype).map(|(records, _)| records)
}
pub fn dns_answers_ttl(p: &[u8], id: u16, qtype: u16) -> Option<(Vec<Vec<u8>>, u32)> {
    if p.len() < 12 || u16::from_be_bytes([p[0], p[1]]) != id || p[2] & 0x80 == 0 { return None; }
    if p[2] & 0x7a != 0 || p[4..6] != [0, 1] { return None; }
    let rcode = p[3] & 0x0f; if rcode != 0 && rcode != 3 { return None; }
    let qd = u16::from_be_bytes([p[4], p[5]]); let an = u16::from_be_bytes([p[6], p[7]]);
    let want = match qtype { DNS_AAAA => 16, DNS_A => 4, _ => return None };
    if qd != 1 || an > 64 || p[2] & 0x7a != 0 { return None; }
    let mut i = 12; let mut out = Vec::new(); let mut ttl = u32::MAX;
    for _ in 0..qd { i = skip_name(p, i)?; let question = p.get(i..i.checked_add(4)?)?; if question[..2] != qtype.to_be_bytes() || question[2..] != [0,1] { return None; } i += 4; }
    if rcode == 3 { return Some((Vec::new(), 0)); }
    for _ in 0..an {
        i = skip_name(p, i)?;
        let t = u16::from_be_bytes([*p.get(i)?, *p.get(i + 1)?]); let len = u16::from_be_bytes([*p.get(i + 8)?, *p.get(i + 9)?]) as usize;
        let class = u16::from_be_bytes([*p.get(i + 2)?, *p.get(i + 3)?]);
        let record_ttl = u32::from_be_bytes(p.get(i+4..i+8)?.try_into().ok()?);
        ttl = ttl.min(record_ttl);
        i += 10;
        let data = p.get(i..i.checked_add(len)?)?;
        if t == qtype && class == 1 && len == want { out.push(data.to_vec()); }
        i += len;
    }
    Some((out, if ttl == u32::MAX { 0 } else { ttl }))
}
pub fn parse_ip(s: &str) -> Option<Ip> {
    let mut o = [0u8; 4]; let mut it = s.split('.');
    for b in o.iter_mut() { *b = it.next()?.parse().ok()?; }
    if it.next().is_some() { None } else { Some(o) }
}
pub fn fmt_ip(ip: Ip) -> String { alloc::format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3]) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn rejects_invalid_dns_name_encodings() {
        let mut p = [0u8; 16];
        p[12] = 0x40; assert_eq!(skip_name(&p, 12), None);
        p[12] = 0xc0; p[13] = 12; assert_eq!(skip_name(&p, 12), None);
        p[14] = 0xc0; p[15] = 12; assert_eq!(skip_name(&p, 14), Some(16));
        assert_eq!(skip_name(&p[..15], 14), None);
    }
    /// Malformed or hostile packets must be rejected, never panic the parser (M1-B3).
    #[test] fn random_packets_never_panic() {
        let mut x = 0x9e37_79b9u32; let mut buf = Vec::new();
        for i in 0..50000 {
            buf.clear(); let len = (x % 600) as usize;
            for _ in 0..len { x ^= x << 13; x ^= x >> 17; x ^= x << 5; buf.push(x as u8); }
            if i % 3 == 0 && buf.len() >= 12 { buf[2] = 0x81; buf[3] = 0x80; buf[4] = 0; buf[5] = 1; buf[6] = 0; buf[7] = 1; }
            let _ = dns_answer(&buf, u16::from_be_bytes([buf.first().copied().unwrap_or(0), buf.get(1).copied().unwrap_or(0)]));
            let _ = parse_dhcp(&buf, 0); let _ = parse_ipv4(&buf); let _ = parse_udp(&buf); let _ = parse_arp(&buf);
            let _ = tcp::parse([10, 0, 2, 15], [10, 0, 2, 2], &buf);
        }
    }
    #[test] fn checksum_rfc1071() { assert_eq!(checksum(&[0x00, 0x01, 0xf2, 0x03, 0xf4, 0xf5, 0xf6, 0xf7]), !0xddf2u16); }
    #[test] fn ipv4_roundtrip_and_reject_corrupt() {
        let p = ipv4([10, 0, 2, 15], [10, 0, 2, 2], 1, 7, b"abc");
        let ip = parse_ipv4(&p).unwrap(); assert_eq!(ip.dst, [10, 0, 2, 2]); assert_eq!(ip.payload, b"abc");
        let mut b = p.clone(); b[8] ^= 1; assert!(parse_ipv4(&b).is_none());
    }
    #[test] fn icmp_checksum_valid() { assert_eq!(checksum(&icmp_echo(8, 1, 2, b"hkos")), 0); }
    #[test] fn dhcp_offer_parse() {
        let mut m = dhcp_message(DHCP_DISCOVER, 0x1234, [1; 6], None); m[0] = 2; m[16..20].copy_from_slice(&[10, 0, 2, 15]);
        m.truncate(240); m.extend_from_slice(&[53, 1, 2, 54, 4, 10, 0, 2, 2, 3, 4, 10, 0, 2, 2, 6, 4, 10, 0, 2, 3, 255]);
        let l = parse_dhcp(&m, 0x1234).unwrap();
        assert_eq!((l.kind, l.ip, l.router, l.dns), (DHCP_OFFER, [10, 0, 2, 15], [10, 0, 2, 2], [10, 0, 2, 3]));
        assert!(parse_dhcp(&m, 0x9999).is_none());
    }
    #[test] fn dns_roundtrip() {
        let mut q = dns_query(77, "example.com").unwrap();
        q[2] = 0x81; q[3] = 0x80; q[7] = 1;
        q.extend_from_slice(&[0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 93, 184, 216, 34]);
        assert_eq!(dns_answer(&q, 77), Some([93, 184, 216, 34])); assert_eq!(dns_answer(&q, 78), None);
        assert!(dns_query(1, "a..b").is_none());
        let mut q = dns_query_type(9, "example.com", DNS_AAAA).unwrap(); assert_eq!(&q[q.len() - 4..], &[0, 28, 0, 1]);
        q[2] = 0x81; q[3] = 0x80; q[7] = 2;
        q.extend_from_slice(&[0xc0, 12, 0, 5, 0, 1, 0, 0, 0, 60, 0, 2, 0xc0, 12]); // CNAME is skipped
        q.extend_from_slice(&[0xc0, 12, 0, 28, 0, 1, 0, 0, 0, 60, 0, 16, 0x26, 0x06, 0x28, 0, 2, 0x20, 0, 1, 0x2, 0x48, 0x18, 0x93, 0x25, 0xc8, 0x19, 0x46]);
        let a = dns_answers(&q, 9, DNS_AAAA).unwrap(); assert_eq!(a.len(), 1); assert_eq!(a[0][..2], [0x26, 0x06]);
        // A response to an AAAA question cannot satisfy an A query.
        assert_eq!(dns_answers(&q, 9, DNS_A), None);
        // A matching A question with no answers is a valid NODATA reply.
        let mut empty = dns_query(9, "example.com").unwrap();
        empty[2] = 0x81; empty[3] = 0x80;
        assert_eq!(dns_answers(&empty, 9, DNS_A), Some(Vec::new()));
        let mut nx = q.clone(); nx[3] = 0x83; assert_eq!(dns_answers(&nx, 9, DNS_AAAA), Some(Vec::new()));
        let mut sf = q.clone(); sf[3] = 0x82; assert_eq!(dns_answers(&sf, 9, DNS_AAAA), None);
    }
    #[test] fn ip_parse() { assert_eq!(parse_ip("10.0.2.2"), Some([10, 0, 2, 2])); assert!(parse_ip("1.2.3").is_none()); assert!(parse_ip("1.2.3.256").is_none()); }
}

pub mod tcp {
    use super::{checksum, Ip};
    use alloc::vec::Vec;
    pub const FIN: u8 = 1; pub const SYN: u8 = 2; pub const RST: u8 = 4; pub const PSH: u8 = 8; pub const ACK: u8 = 16;
    /// TCP checksum over the IPv4 (4-byte addresses) or IPv6 (16-byte, RFC 8200 8.1) pseudo-header.
    fn pseudo_sum(src: &[u8], dst: &[u8], seg: &[u8]) -> u16 {
        let mut b = Vec::with_capacity(40 + seg.len());
        b.extend_from_slice(src); b.extend_from_slice(dst);
        if src.len() == 16 { b.extend_from_slice(&(seg.len() as u32).to_be_bytes()); b.extend_from_slice(&[0, 0, 0, 6]); } else { b.extend_from_slice(&[0, 6]); b.extend_from_slice(&(seg.len() as u16).to_be_bytes()); }
        b.extend_from_slice(seg); checksum(&b)
    }
    pub fn build(src: Ip, dst: Ip, s: &Seg) -> Vec<u8> { build_on(&src, &dst, s) }
    pub fn parse<'a>(src: Ip, dst: Ip, b: &'a [u8]) -> Option<Seg<'a>> { parse_on(&src, &dst, b) }
    pub struct Seg<'a> { pub sport: u16, pub dport: u16, pub seq: u32, pub ack: u32, pub flags: u8, pub window: u16, pub data: &'a [u8], pub mss: Option<u16> }
    pub fn build_on(src: &[u8], dst: &[u8], s: &Seg) -> Vec<u8> {
        let opt: &[u8] = if s.flags & SYN != 0 { &[2, 4, 0x05, 0x78] } else { &[] }; // MSS 1400
        let hl = 20 + opt.len();
        let mut b = Vec::with_capacity(hl + s.data.len());
        b.extend_from_slice(&s.sport.to_be_bytes()); b.extend_from_slice(&s.dport.to_be_bytes());
        b.extend_from_slice(&s.seq.to_be_bytes()); b.extend_from_slice(&s.ack.to_be_bytes());
        b.push(((hl / 4) as u8) << 4); b.push(s.flags); b.extend_from_slice(&s.window.to_be_bytes()); b.extend_from_slice(&[0, 0, 0, 0]);
        b.extend_from_slice(opt); b.extend_from_slice(s.data);
        let c = pseudo_sum(src, dst, &b); b[16..18].copy_from_slice(&c.to_be_bytes()); b
    }
    pub fn parse_on<'a>(src: &[u8], dst: &[u8], b: &'a [u8]) -> Option<Seg<'a>> {
        if b.len() < 20 { return None; }
        let hl = (b[12] >> 4) as usize * 4;
        if hl < 20 || hl > b.len() || pseudo_sum(src, dst, b) != 0 { return None; }
        let mut mss = None; let mut i = 20;
        // Every option must fit inside the header; MSS must be exactly 4 bytes and non-zero.
        while i < hl { match b[i] { 0 => break, 1 => i += 1, k => {
            let l = *b.get(i + 1)? as usize; if l < 2 || i + l > hl { return None; }
            if k == 2 { if l != 4 { return None; } let v = u16::from_be_bytes([b[i + 2], b[i + 3]]); if v == 0 { return None; } mss = Some(v); }
            i += l; } } }
        let g = |o: usize| u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        Some(Seg { sport: u16::from_be_bytes([b[0], b[1]]), dport: u16::from_be_bytes([b[2], b[3]]), seq: g(4), ack: g(8), flags: b[13], window: u16::from_be_bytes([b[14], b[15]]), data: &b[hl..], mss })
    }
    /// Sequence comparison modulo 2^32.
    pub fn seq_lt(a: u32, b: u32) -> bool { (a.wrapping_sub(b) as i32) < 0 }
    /// What to do with an incoming RST (RFC 793 + RFC 5961 blind-reset defence).
    #[derive(Debug, PartialEq, Eq, Clone, Copy)]
    pub enum RstAction { Accept, ChallengeAck, Drop }
    pub fn classify_rst(syn_sent: bool, has_ack: bool, ack: u32, seq: u32, snd_nxt: u32, rcv_nxt: u32, rcv_wnd: u32) -> RstAction {
        if syn_sent { return if has_ack && ack == snd_nxt { RstAction::Accept } else { RstAction::Drop }; }
        if seq == rcv_nxt { return RstAction::Accept; }
        if seq.wrapping_sub(rcv_nxt) < rcv_wnd.max(1) { RstAction::ChallengeAck } else { RstAction::Drop }
    }
    /// Bytes the peer's advertised window still allows; zero window means send nothing (persist probes are separate).
    pub fn send_allowance(peer_wnd: u16, inflight: usize) -> usize { (peer_wnd as usize).saturating_sub(inflight) }
    pub const EPHEMERAL_START: u16 = 49152;
    pub const EPHEMERAL_COUNT: u16 = 16000;
    /// Pick a collision-safe ephemeral port starting at `start` (wrapping over `EPHEMERAL_START..+EPHEMERAL_COUNT`).
    pub fn pick_ephemeral_port(start: u16, is_used: impl Fn(u16) -> bool) -> Option<u16> {
        let base = start % EPHEMERAL_COUNT;
        for step in 0..EPHEMERAL_COUNT {
            let port = EPHEMERAL_START + ((base as u32 + step as u32) % EPHEMERAL_COUNT as u32) as u16;
            if !is_used(port) { return Some(port); }
        }
        None
    }
    /// Out-of-order receive queue: holds segments ahead of rcv_nxt (trimmed to the
    /// receive window, at most REASM_SEGS of them) until the gap before them fills.
    pub const REASM_SEGS: usize = 32;
    #[derive(Default)]
    pub struct Reasm { segs: Vec<(u32, Vec<u8>, bool)> }
    impl Reasm {
        pub fn len(&self) -> usize { self.segs.len() }
        pub fn is_empty(&self) -> bool { self.segs.is_empty() }
        pub fn bytes(&self) -> usize { self.segs.iter().map(|s| s.1.len()).sum() }
        /// Queue a segment that starts after rcv_nxt. Data beyond rcv_nxt+wnd is cut (and its FIN dropped).
        pub fn insert(&mut self, rcv_nxt: u32, wnd: u32, seq: u32, data: &[u8], fin: bool) -> bool {
            let off = seq.wrapping_sub(rcv_nxt);
            if !seq_lt(rcv_nxt, seq) || off >= wnd || self.segs.len() >= REASM_SEGS { return false; }
            let room = (wnd - off) as usize; let keep = data.len().min(room);
            if keep == 0 && !fin { return false; }
            if self.segs.iter().any(|s| s.0 == seq && s.1.len() >= keep) { return false; }
            self.segs.retain(|s| s.0 != seq);
            self.segs.push((seq, data[..keep].to_vec(), fin && keep == data.len())); true
        }
        /// Next run of bytes that starts at or before rcv_nxt, with any already-received prefix removed.
        pub fn take(&mut self, rcv_nxt: u32) -> Option<(Vec<u8>, bool)> {
            // Drop segments wholly below rcv_nxt.
            self.segs.retain(|s| { let end = s.0.wrapping_add(s.1.len() as u32); seq_lt(rcv_nxt, end) || (s.2 && end == rcv_nxt) || seq_lt(rcv_nxt, s.0) });
            let i = self.segs.iter().position(|s| !seq_lt(rcv_nxt, s.0))?;
            let (seq, d, fin) = self.segs.swap_remove(i);
            Some((d[rcv_nxt.wrapping_sub(seq) as usize..].to_vec(), fin))
        }
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        #[test] fn reassembly_fills_gaps_in_order() {
            let mut r = Reasm::default(); let base = u32::MAX - 3; // wraps
            assert!(r.insert(base, 100, base.wrapping_add(10), b"KLMNO", true));
            assert!(r.insert(base, 100, base.wrapping_add(5), b"FGHIJK", false)); // overlaps the next one
            assert!(!r.insert(base, 100, base, b"ABCDE", false), "in-order data is not queued");
            assert!(r.take(base).is_none(), "gap before queued data");
            let mut n = base.wrapping_add(5); let mut out = Vec::from(&b"ABCDE"[..]); let mut fin = false;
            while let Some((d, f)) = r.take(n) { n = n.wrapping_add(d.len() as u32); out.extend_from_slice(&d); fin |= f; }
            assert_eq!(out, b"ABCDEFGHIJKLMNO"); assert!(fin); assert!(r.is_empty());
        }
        #[test] fn reassembly_is_bounded_by_window_and_count() {
            let mut r = Reasm::default();
            assert!(!r.insert(0, 10, 10, b"x", false), "outside window");
            assert!(r.insert(0, 10, 8, b"abcdef", true)); assert_eq!(r.bytes(), 2);
            assert_eq!(r.take(8), Some((b"ab".to_vec(), false)), "cut segment loses FIN");
            let mut r = Reasm::default();
            for i in 0..40u32 { r.insert(0, 1 << 20, 1 + i * 10, b"z", false); }
            assert_eq!(r.len(), REASM_SEGS);
            assert!(!r.insert(0, 1 << 20, 5, b"dup", false) || r.len() <= REASM_SEGS);
        }
        #[test] fn roundtrip_with_mss_and_checksum() {
            let s = Seg { sport: 40000, dport: 80, seq: 7, ack: 0, flags: SYN, window: 8192, data: &[], mss: None };
            let b = build([10, 0, 2, 15], [1, 2, 3, 4], &s);
            let p = parse([10, 0, 2, 15], [1, 2, 3, 4], &b).unwrap();
            assert_eq!((p.sport, p.dport, p.seq, p.flags, p.mss), (40000, 80, 7, SYN, Some(1400)));
            assert!(parse([10, 0, 2, 16], [1, 2, 3, 4], &b).is_none(), "pseudo-header covers addresses");
            let d = build([1; 4], [2; 4], &Seg { sport: 1, dport: 2, seq: 9, ack: 3, flags: ACK | PSH, window: 1, data: b"hello", mss: None });
            assert_eq!(parse([1; 4], [2; 4], &d).unwrap().data, b"hello");
        }
        fn with_opts(opts: &[u8]) -> Vec<u8> {
            let mut b = build([1; 4], [2; 4], &Seg { sport: 1, dport: 2, seq: 1, ack: 0, flags: SYN, window: 100, data: &[], mss: None });
            b.truncate(20); b.extend_from_slice(opts); b[12] = (((20 + opts.len()) / 4) as u8) << 4; b[16] = 0; b[17] = 0;
            let c = pseudo_sum(&[1; 4], &[2; 4], &b); b[16..18].copy_from_slice(&c.to_be_bytes()); b
        }
        #[test] fn rejects_truncated_mss_option() { assert!(parse([1; 4], [2; 4], &with_opts(&[1, 1, 2, 4])).is_none()); }
        #[test] fn rejects_option_overrunning_header() { assert!(parse([1; 4], [2; 4], &with_opts(&[1, 1, 8, 10])).is_none()); }
        #[test] fn rejects_zero_and_wrong_length_mss() {
            assert!(parse([1; 4], [2; 4], &with_opts(&[2, 4, 0, 0])).is_none());
            assert!(parse([1; 4], [2; 4], &with_opts(&[2, 3, 5, 0])).is_none());
            assert_eq!(parse([1; 4], [2; 4], &with_opts(&[2, 4, 0, 100])).unwrap().mss, Some(100));
        }
        #[test] fn rst_validation() {
            assert_eq!(classify_rst(true, true, 101, 0, 101, 0, 0), RstAction::Accept);
            assert_eq!(classify_rst(true, true, 100, 0, 101, 0, 0), RstAction::Drop);
            assert_eq!(classify_rst(true, false, 101, 0, 101, 0, 0), RstAction::Drop);
            assert_eq!(classify_rst(false, false, 0, 500, 0, 500, 1000), RstAction::Accept);
            assert_eq!(classify_rst(false, false, 0, 900, 0, 500, 1000), RstAction::ChallengeAck);
            assert_eq!(classify_rst(false, false, 0, 1500, 0, 500, 1000), RstAction::Drop);
            assert_eq!(classify_rst(false, false, 0, 499, 0, 500, 1000), RstAction::Drop);
            assert_eq!(classify_rst(false, false, 0, 3, 0, u32::MAX - 2, 100), RstAction::ChallengeAck);
        }
        #[test] fn zero_window_sends_nothing() {
            assert_eq!(send_allowance(0, 0), 0);
            assert_eq!(send_allowance(100, 40), 60);
            assert_eq!(send_allowance(10, 40), 0);
            // Window reopening after zero-window persist restores send allowance.
            assert_eq!(send_allowance(0, 1), 0);
            assert_eq!(send_allowance(512, 1), 511);
        }
        #[test] fn wrapping_sequence() { assert!(seq_lt(u32::MAX - 1, 2)); assert!(!seq_lt(2, u32::MAX - 1)); assert!(seq_lt(5, 6)); }
        #[test] fn ephemeral_port_skips_collisions_and_exhausts_cleanly() {
            assert_eq!(pick_ephemeral_port(0, |_| false), Some(EPHEMERAL_START));
            assert_eq!(pick_ephemeral_port(0, |p| p == EPHEMERAL_START || p == EPHEMERAL_START + 1), Some(EPHEMERAL_START + 2));
            // Wraps around the top of the ephemeral range.
            assert_eq!(pick_ephemeral_port(EPHEMERAL_COUNT - 1, |p| p == EPHEMERAL_START + EPHEMERAL_COUNT - 1), Some(EPHEMERAL_START));
            assert_eq!(pick_ephemeral_port(7, |_| true), None);
        }
    }
}

/// Bounded default-deny inbound packet filter and malformed-packet rejector (CORE-04 / G07-A).
pub mod firewall {
    use super::{parse_udp, tcp, Ip, Ipv4};
    use alloc::vec::Vec;

    pub const MAX_RULES: usize = 64;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Action { Allow, Drop }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Proto { Any, Icmp, Tcp, Udp }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Rule {
        pub proto: Proto,
        pub src_prefix: Ip,
        pub src_prefix_len: u8,
        pub dst_port: Option<u16>,
        pub action: Action,
    }

    pub struct Firewall {
        rules: Vec<Rule>,
        default_inbound: Action,
    }

    fn prefix_match(ip: Ip, prefix: Ip, prefix_len: u8) -> bool {
        if prefix_len == 0 { return true; }
        let mask = u32::MAX << (32 - prefix_len.min(32) as u32);
        (u32::from_be_bytes(ip) & mask) == (u32::from_be_bytes(prefix) & mask)
    }

    fn is_bogon_source(ip: Ip) -> bool {
        ip[0] == 0 || ip[0] >= 224 || ip == [255, 255, 255, 255]
    }

    fn tcp_flags_malformed(flags: u8) -> bool {
        let low = flags & 0x3f;
        if low == 0 { return true; } // Null scan
        if (flags & (tcp::SYN | tcp::FIN)) == (tcp::SYN | tcp::FIN) { return true; }
        if (flags & (tcp::SYN | tcp::RST)) == (tcp::SYN | tcp::RST) { return true; }
        false
    }

    impl Firewall {
        pub fn default_deny() -> Self { Self { rules: Vec::new(), default_inbound: Action::Drop } }
        pub fn len(&self) -> usize { self.rules.len() }
        pub fn is_empty(&self) -> bool { self.rules.is_empty() }
        pub fn add_rule(&mut self, rule: Rule) -> bool {
            if rule.src_prefix_len > 32 || self.rules.len() >= MAX_RULES { return false; }
            self.rules.push(rule);
            true
        }
        pub fn evaluate_ipv4(&self, pkt: &Ipv4<'_>) -> Action {
            if is_bogon_source(pkt.src) { return Action::Drop; }
            let (proto, dst_port) = match pkt.proto {
                1 => {
                    if pkt.payload.len() < 8 { return Action::Drop; }
                    (Proto::Icmp, None)
                }
                6 => {
                    if pkt.payload.len() < 20 { return Action::Drop; }
                    let hl = (pkt.payload[12] >> 4) as usize * 4;
                    if hl < 20 || hl > pkt.payload.len() || tcp_flags_malformed(pkt.payload[13]) { return Action::Drop; }
                    (Proto::Tcp, Some(u16::from_be_bytes([pkt.payload[2], pkt.payload[3]])))
                }
                17 => {
                    let Some((_, dport, _)) = parse_udp(pkt.payload) else { return Action::Drop; };
                    (Proto::Udp, Some(dport))
                }
                _ => return Action::Drop,
            };
            for r in &self.rules {
                let proto_ok = r.proto == Proto::Any || r.proto == proto;
                let src_ok = prefix_match(pkt.src, r.src_prefix, r.src_prefix_len);
                let port_ok = r.dst_port.map_or(true, |p| dst_port == Some(p));
                if proto_ok && src_ok && port_ok { return r.action; }
            }
            self.default_inbound
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use super::super::{icmp_echo, ipv4, parse_ipv4, udp};

        #[test] fn default_deny_and_rule_matching() {
            let mut fw = Firewall::default_deny();
            let raw = ipv4([10, 0, 2, 2], [10, 0, 2, 15], 17, 1, &udp(53, 53000, b"hi"));
            let pkt = parse_ipv4(&raw).unwrap();
            assert_eq!(fw.evaluate_ipv4(&pkt), Action::Drop);
            assert!(fw.add_rule(Rule { proto: Proto::Udp, src_prefix: [10, 0, 2, 0], src_prefix_len: 24, dst_port: Some(53000), action: Action::Allow }));
            assert_eq!(fw.evaluate_ipv4(&pkt), Action::Allow);
        }
        #[test] fn rejects_bogon_sources_and_malformed_tcp_flags() {
            let mut fw = Firewall::default_deny();
            assert!(fw.add_rule(Rule { proto: Proto::Any, src_prefix: [0, 0, 0, 0], src_prefix_len: 0, dst_port: None, action: Action::Allow }));
            // Multicast source is dropped even with an allow-all rule.
            let bogon = ipv4([224, 0, 0, 1], [10, 0, 2, 15], 1, 1, &icmp_echo(8, 1, 1, b"x"));
            assert_eq!(fw.evaluate_ipv4(&parse_ipv4(&bogon).unwrap()), Action::Drop);
            // SYN+FIN malformed TCP flags are dropped.
            let syn_fin = tcp::build([10, 0, 2, 2], [10, 0, 2, 15], &tcp::Seg { sport: 1234, dport: 443, seq: 1, ack: 0, flags: tcp::SYN | tcp::FIN, window: 1024, data: &[], mss: None });
            let raw = ipv4([10, 0, 2, 2], [10, 0, 2, 15], 6, 2, &syn_fin);
            assert_eq!(fw.evaluate_ipv4(&parse_ipv4(&raw).unwrap()), Action::Drop);
            // Valid SYN is allowed by the rule.
            let syn = tcp::build([10, 0, 2, 2], [10, 0, 2, 15], &tcp::Seg { sport: 1234, dport: 443, seq: 1, ack: 0, flags: tcp::SYN, window: 1024, data: &[], mss: None });
            let raw_ok = ipv4([10, 0, 2, 2], [10, 0, 2, 15], 6, 3, &syn);
            assert_eq!(fw.evaluate_ipv4(&parse_ipv4(&raw_ok).unwrap()), Action::Allow);
        }
        #[test] fn enforces_rule_bounds_and_prefix_validation() {
            let mut fw = Firewall::default_deny();
            assert!(!fw.add_rule(Rule { proto: Proto::Any, src_prefix: [10, 0, 0, 0], src_prefix_len: 33, dst_port: None, action: Action::Allow }));
            for _ in 0..MAX_RULES {
                assert!(fw.add_rule(Rule { proto: Proto::Tcp, src_prefix: [10, 0, 0, 0], src_prefix_len: 8, dst_port: Some(443), action: Action::Allow }));
            }
            assert!(!fw.add_rule(Rule { proto: Proto::Tcp, src_prefix: [10, 0, 0, 0], src_prefix_len: 8, dst_port: Some(80), action: Action::Allow }));
            assert_eq!(fw.len(), MAX_RULES);
        }
    }
}
