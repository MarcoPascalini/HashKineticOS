// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! My Network settings: automatic (DHCP / SLAAC) or fixed IPv4 and IPv6 addresses,
//! gateways and DNS servers. Text format stored in `/home/.hkos/network.conf`:
//! `ipv4 dhcp` | `ipv4 static <ip>/<prefix> gw <ip>`, `dns4 <ip>`...,
//! `ipv6 auto` | `ipv6 static <ip6>/<prefix> [gw <ip6>]`, `dns6 <ip6>`...
use super::net::{fmt_ip, parse_ip, Ip};
use super::net6::{fmt_ip6, is_link_local, is_multicast, parse_ip6, Ip6, UNSPEC};
use alloc::{format, string::String, vec::Vec};

pub const MAX_DNS: usize = 3;
#[derive(Clone, Debug, PartialEq, Default)]
pub struct NetSettings {
    pub v4_static: bool, pub ip: Ip, pub prefix: u8, pub gw: Ip, pub dns4: Vec<Ip>,
    pub v6_static: bool, pub ip6: Ip6, pub prefix6: u8, pub gw6: Option<Ip6>, pub dns6: Vec<Ip6>,
}
pub fn mask(prefix: u8) -> Ip { let m: u32 = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix.min(32) as u32) }; m.to_be_bytes() }
pub fn prefix_of(mask: Ip) -> u8 { u32::from_be_bytes(mask).leading_ones() as u8 }
pub fn on_link4(a: Ip, b: Ip, prefix: u8) -> bool { let m = mask(prefix); (0..4).all(|i| a[i] & m[i] == b[i] & m[i]) }
pub fn on_link6(a: &Ip6, b: &Ip6, prefix: u8) -> bool {
    let p = prefix.min(128) as usize; let (full, rest) = (p / 8, p % 8);
    a[..full] == b[..full] && (rest == 0 || (a[full] ^ b[full]) >> (8 - rest) == 0)
}
fn bad_unicast4(ip: Ip) -> bool { ip[0] == 0 || ip[0] == 127 || ip[0] >= 224 }
fn bad_unicast6(ip: &Ip6) -> bool { *ip == UNSPEC || is_multicast(ip) || *ip == parse_ip6("::1").unwrap() }

impl NetSettings {
    /// Reject settings that cannot work, with a message the owner can act on.
    pub fn validate(&self) -> Result<(), String> {
        if self.v4_static {
            if !(1..=30).contains(&self.prefix) { return Err("IPv4 prefix must be between /1 and /30 (for example /24)".into()); }
            if bad_unicast4(self.ip) { return Err(format!("{} cannot be used as an IPv4 address", fmt_ip(self.ip))); }
            let host = u32::from_be_bytes(self.ip) & !u32::from_be_bytes(mask(self.prefix));
            if host == 0 || host == !u32::from_be_bytes(mask(self.prefix)) { return Err("IPv4 address is the network or broadcast address of its subnet".into()); }
            let ghost = u32::from_be_bytes(self.gw) & !u32::from_be_bytes(mask(self.prefix));
            if bad_unicast4(self.gw) || ghost == 0 || ghost == !u32::from_be_bytes(mask(self.prefix)) { return Err("IPv4 gateway is missing or invalid".into()); }
            if self.gw == self.ip { return Err("IPv4 gateway must differ from the address".into()); }
            if !on_link4(self.ip, self.gw, self.prefix) { return Err(format!("IPv4 gateway {} is not in the subnet {}/{}", fmt_ip(self.gw), fmt_ip(self.ip), self.prefix)); }
        }
        if self.v6_static {
            if !(1..=128).contains(&self.prefix6) { return Err("IPv6 prefix must be between /1 and /128 (usually /64)".into()); }
            if bad_unicast6(&self.ip6) || is_link_local(&self.ip6) { return Err(format!("{} cannot be used as a fixed IPv6 address (link-local is automatic)", fmt_ip6(&self.ip6))); }
            if let Some(g) = self.gw6 {
                if bad_unicast6(&g) || g == self.ip6 { return Err("IPv6 gateway is invalid".into()); }
                if !is_link_local(&g) && !on_link6(&self.ip6, &g, self.prefix6) { return Err("IPv6 gateway must be link-local (fe80::...) or inside the address prefix".into()); }
            }
        }
        if self.dns4.len() > MAX_DNS || self.dns6.len() > MAX_DNS { return Err(format!("at most {} DNS servers per protocol", MAX_DNS)); }
        if self.dns4.iter().any(|d| bad_unicast4(*d)) { return Err("an IPv4 DNS server address is invalid".into()); }
        if self.dns6.iter().any(bad_unicast6) { return Err("an IPv6 DNS server address is invalid".into()); }
        Ok(())
    }
    pub fn format(&self) -> String {
        let mut s = String::new();
        if self.v4_static { s += &format!("ipv4 static {}/{} gw {}\n", fmt_ip(self.ip), self.prefix, fmt_ip(self.gw)); } else { s += "ipv4 dhcp\n"; }
        for d in &self.dns4 { s += &format!("dns4 {}\n", fmt_ip(*d)); }
        if self.v6_static { s += &format!("ipv6 static {}/{}", fmt_ip6(&self.ip6), self.prefix6); if let Some(g) = self.gw6 { s += &format!(" gw {}", fmt_ip6(&g)); } s += "\n"; } else { s += "ipv6 auto\n"; }
        for d in &self.dns6 { s += &format!("dns6 {}\n", fmt_ip6(d)); }
        s
    }
    /// Parse a saved file; anything malformed or invalid yields automatic settings (never a half-applied config).
    pub fn parse(t: &str) -> NetSettings { Self::parse_strict(t).unwrap_or_default() }
    /// Parse and validate, explaining what is wrong.
    pub fn parse_strict(t: &str) -> Result<NetSettings, String> {
        let bad = |l: &str| Err(format!("cannot understand line: {}", l));
        let mut s = NetSettings::default();
        for l in t.lines() {
            let w: Vec<&str> = l.split_whitespace().collect();
            match w.as_slice() {
                ["ipv4", "static", a, "gw", g] => match (cidr4(a), parse_ip(g)) { (Some((ip, p)), Some(g)) => { s.v4_static = true; s.ip = ip; s.prefix = p; s.gw = g; } _ => return bad(l) },
                ["ipv6", "static", a, rest @ ..] => {
                    let Some((ip, p)) = cidr6(a) else { return bad(l); };
                    s.v6_static = true; s.ip6 = ip; s.prefix6 = p;
                    match rest { [] => {}, ["gw", g] => match parse_ip6(g) { Some(g) => s.gw6 = Some(g), None => return bad(l) }, _ => return bad(l) }
                }
                ["dns4", d] => match parse_ip(d) { Some(d) => s.dns4.push(d), None => return bad(l) },
                ["dns6", d] => match parse_ip6(d) { Some(d) => s.dns6.push(d), None => return bad(l) },
                ["ipv4", "dhcp"] | ["ipv6", "auto"] | [] => {}
                _ => return bad(l),
            }
        }
        s.validate()?; Ok(s)
    }
}
pub fn cidr4(a: &str) -> Option<(Ip, u8)> { let (ip, p) = a.split_once('/')?; Some((parse_ip(ip.trim())?, p.trim().parse().ok()?)) }
pub fn cidr6(a: &str) -> Option<(Ip6, u8)> { let (ip, p) = a.split_once('/')?; Some((parse_ip6(ip.trim())?, p.trim().parse().ok()?)) }

/// Editable My Network form: text fields plus two mode switches.
pub const F_MODE4: usize = 0; pub const F_ADDR4: usize = 1; pub const F_GW4: usize = 2; pub const F_DNS4: usize = 3;
pub const F_MODE6: usize = 4; pub const F_ADDR6: usize = 5; pub const F_GW6: usize = 6; pub const F_DNS6: usize = 7;
pub const F_SAVE: usize = 8; pub const FIELDS: usize = 9;
pub const LABELS: [&str; FIELDS] = ["IPv4 address assignment", "IPv4 address / prefix", "IPv4 gateway", "IPv4 DNS servers", "IPv6 address assignment", "IPv6 address / prefix", "IPv6 gateway", "IPv6 DNS servers", "Save and apply"];
#[derive(Clone, Debug, PartialEq)]
pub struct Form { pub v4_static: bool, pub v6_static: bool, pub text: [String; FIELDS], pub sel: usize, pub message: String, pub error: bool }
pub fn is_text(f: usize) -> bool { !matches!(f, F_MODE4 | F_MODE6 | F_SAVE) }
fn list<T>(t: &str, p: impl Fn(&str) -> Option<T>) -> Option<Vec<T>> { t.split([',', ' ', ';']).filter(|x| !x.is_empty()).map(p).collect() }
impl Form {
    pub fn new(s: &NetSettings) -> Form {
        let mut text: [String; FIELDS] = Default::default();
        if s.v4_static { text[F_ADDR4] = format!("{}/{}", fmt_ip(s.ip), s.prefix); text[F_GW4] = fmt_ip(s.gw); }
        text[F_DNS4] = s.dns4.iter().map(|d| fmt_ip(*d)).collect::<Vec<_>>().join(", ");
        if s.v6_static { text[F_ADDR6] = format!("{}/{}", fmt_ip6(&s.ip6), s.prefix6); text[F_GW6] = s.gw6.map(|g| fmt_ip6(&g)).unwrap_or_default(); }
        text[F_DNS6] = s.dns6.iter().map(fmt_ip6).collect::<Vec<_>>().join(", ");
        Form { v4_static: s.v4_static, v6_static: s.v6_static, text, sel: 0, message: String::new(), error: false }
    }
    /// Fields that can be edited now (address fields are hidden while assignment is automatic).
    pub fn enabled(&self, f: usize) -> bool { match f { F_ADDR4 | F_GW4 => self.v4_static, F_ADDR6 | F_GW6 => self.v6_static, _ => true } }
    pub fn move_sel(&mut self, down: bool) {
        let mut i = self.sel;
        loop { i = if down { (i + 1).min(FIELDS - 1) } else { i.saturating_sub(1) }; if self.enabled(i) || i == 0 || i == FIELDS - 1 { break; } }
        if self.enabled(i) { self.sel = i; }
    }
    pub fn toggle(&mut self) { match self.sel { F_MODE4 => self.v4_static = !self.v4_static, F_MODE6 => self.v6_static = !self.v6_static, _ => {} } }
    pub fn type_char(&mut self, c: u8) {
        if !is_text(self.sel) || !self.enabled(self.sel) { return; }
        if (c.is_ascii_hexdigit() || b".:/, ".contains(&c)) && self.text[self.sel].len() < 120 { self.text[self.sel].push(c.to_ascii_lowercase() as char); }
    }
    pub fn backspace(&mut self) { if is_text(self.sel) { self.text[self.sel].pop(); } }
    pub fn to_settings(&self) -> Result<NetSettings, String> {
        let mut s = NetSettings { v4_static: self.v4_static, v6_static: self.v6_static, ..Default::default() };
        if s.v4_static {
            let (ip, p) = cidr4(&self.text[F_ADDR4]).ok_or("IPv4 address must look like 192.168.1.20/24")?; s.ip = ip; s.prefix = p;
            s.gw = parse_ip(self.text[F_GW4].trim()).ok_or("IPv4 gateway must look like 192.168.1.1")?;
        }
        s.dns4 = list(&self.text[F_DNS4], parse_ip).ok_or("IPv4 DNS servers must be addresses separated by commas")?;
        if s.v6_static {
            let (ip, p) = cidr6(&self.text[F_ADDR6]).ok_or("IPv6 address must look like 2001:db8::20/64")?; s.ip6 = ip; s.prefix6 = p;
            let g = self.text[F_GW6].trim(); s.gw6 = if g.is_empty() { None } else { Some(parse_ip6(g).ok_or("IPv6 gateway must look like fe80::1")?) };
        }
        s.dns6 = list(&self.text[F_DNS6], parse_ip6).ok_or("IPv6 DNS servers must be addresses separated by commas")?;
        s.validate()?; Ok(s)
    }
}
impl From<&str> for Form { fn from(t: &str) -> Form { Form::new(&NetSettings::parse(t)) } }


#[cfg(test)]
mod tests {
    use super::*;
    fn fixed() -> NetSettings { NetSettings { v4_static: true, ip: [192, 168, 1, 20], prefix: 24, gw: [192, 168, 1, 1], dns4: alloc::vec![[1, 1, 1, 1], [9, 9, 9, 9]],
        v6_static: true, ip6: parse_ip6("2001:db8::20").unwrap(), prefix6: 64, gw6: Some(parse_ip6("fe80::1").unwrap()), dns6: alloc::vec![parse_ip6("2606:4700:4700::1111").unwrap()] } }
    #[test] fn fixed_settings_round_trip_through_the_file() { let s = fixed(); assert_eq!(s.validate(), Ok(())); assert_eq!(NetSettings::parse(&s.format()), s); }
    #[test] fn automatic_is_the_default_and_bad_files_fall_back_to_automatic() {
        assert_eq!(NetSettings::parse(""), NetSettings::default());
        assert_eq!(NetSettings::parse("ipv4 static 192.168.1.20/24 gw 10.0.0.1\n"), NetSettings::default()); // gateway off-subnet
        assert_eq!(NetSettings::parse("ipv4 static 192.168.1.20/24 gw 192.168.1.1\nbogus\n"), NetSettings::default());
        assert!(NetSettings::parse("dns4 8.8.8.8\nipv6 auto\n").dns4 == alloc::vec![[8, 8, 8, 8]]);
    }
    #[test] fn ipv4_rules() {
        let mut s = fixed(); s.gw = [192, 168, 2, 1]; assert!(s.validate().is_err());
        let mut s = fixed(); s.ip = [192, 168, 1, 0]; assert!(s.validate().is_err());
        let mut s = fixed(); s.ip = [192, 168, 1, 255]; assert!(s.validate().is_err());
        let mut s = fixed(); s.prefix = 31; assert!(s.validate().is_err());
        let mut s = fixed(); s.ip = [127, 0, 0, 5]; s.gw = [127, 0, 0, 1]; assert!(s.validate().is_err());
        let mut s = fixed(); s.dns4 = alloc::vec![[1, 1, 1, 1]; 4]; assert!(s.validate().is_err());
        assert_eq!(mask(24), [255, 255, 255, 0]); assert_eq!(prefix_of([255, 255, 240, 0]), 20);
    }
    #[test] fn ipv6_rules() {
        let mut s = fixed(); s.ip6 = parse_ip6("fe80::20").unwrap(); assert!(s.validate().is_err());
        let mut s = fixed(); s.gw6 = Some(parse_ip6("2001:db9::1").unwrap()); assert!(s.validate().is_err());
        let mut s = fixed(); s.gw6 = Some(parse_ip6("2001:db8::1").unwrap()); assert_eq!(s.validate(), Ok(()));
        let mut s = fixed(); s.gw6 = None; assert_eq!(s.validate(), Ok(()));
        let mut s = fixed(); s.dns6 = alloc::vec![parse_ip6("ff02::1").unwrap()]; assert!(s.validate().is_err());
        assert!(on_link6(&parse_ip6("2001:db8::1").unwrap(), &parse_ip6("2001:db8::ffff").unwrap(), 64));
        assert!(!on_link6(&parse_ip6("2001:db8::1").unwrap(), &parse_ip6("2001:db8:0:1::1").unwrap(), 64));
        assert!(on_link6(&parse_ip6("2001:db8::1").unwrap(), &parse_ip6("2001:db8::7").unwrap(), 125));
        assert!(!on_link6(&parse_ip6("2001:db8::1").unwrap(), &parse_ip6("2001:db8::9").unwrap(), 125));
    }
    #[test] fn form_edits_produce_settings_or_a_clear_error() {
        let mut f = Form::new(&NetSettings::default());
        assert!(!f.enabled(F_ADDR4)); f.toggle(); assert!(f.v4_static && f.enabled(F_ADDR4));
        f.sel = F_ADDR4; for c in b"192.168.1.20/24" { f.type_char(*c); } f.type_char(b'z');
        f.sel = F_GW4; for c in b"192.168.1.1" { f.type_char(*c); }
        f.sel = F_DNS4; for c in b"1.1.1.1, 8.8.8.8" { f.type_char(*c); }
        let s = f.to_settings().unwrap(); assert_eq!((s.ip, s.prefix, s.gw, s.dns4.len()), ([192, 168, 1, 20], 24, [192, 168, 1, 1], 2));
        f.sel = F_GW4; f.backspace(); f.type_char(b'0'); f.type_char(b'0'); f.type_char(b'0'); assert!(f.to_settings().is_err()); // 192.168.1.1000
        assert_eq!(Form::new(&fixed()).to_settings(), Ok(fixed()));
        let mut g = Form::new(&NetSettings::default()); g.sel = 0; g.move_sel(true); assert_eq!(g.sel, F_DNS4); // skips disabled fixed-address fields
    }
}
