// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Network commands for the Kinetic Terminal, with Windows (cmd), Linux and PowerShell names.
//! These are HKOS implementations of the same jobs, not the original Windows or Linux programs;
//! options that HKOS cannot honour are reported instead of silently ignored.
use crate::{errname, net6::{fmt_ip6, parse_ip6}, netcfg::{self, NetSettings}, Family, Hop, IpAddr, TcpStream};
use crate::{print, println};
use alloc::{format, string::{String, ToString}, vec::Vec};

/// Every command name this module answers (for Tab completion and `which`).
pub const COMMANDS: &[&str] = &[
    "ipconfig", "ifconfig", "ip", "ping", "ping6", "tracert", "traceroute", "traceroute6", "tracepath", "pathping", "mtr", "nslookup", "dig", "host",
    "resolvectl", "netstat", "ss", "route", "arp", "getmac", "hostname", "netsh", "curl", "wget", "telnet", "nc", "ncat", "nmcli", "nbtstat",
    "get-netipaddress", "get-netipconfiguration", "gip", "get-netadapter", "get-netroute", "get-netneighbor", "get-dnsclientserveraddress",
    "get-nettcpconnection", "resolve-dnsname", "test-connection", "test-netconnection", "tnc", "invoke-webrequest", "iwr", "invoke-restmethod", "irm",
    "set-dnsclientserveraddress", "new-netipaddress", "set-netipinterface", "clear-dnsclientcache", "netdiag-help",
];
pub const HELP: &str = "Network commands (HKOS versions of the Windows, Linux and PowerShell tools):
  Windows:    ipconfig [/all|/renew|/flushdns]  ping [-n N] [-4|-6] host  tracert [-4|-6] [-h N] host  pathping host
              nslookup [-type=AAAA] host  netstat [-r|-e]  route print  arp -a  getmac  hostname  curl  telnet host port
              netsh interface ip|ipv6 show config|addresses|dnsservers   netsh interface ip set address|dns ...
  Linux:      ifconfig  ip addr|route|neigh|link [-4|-6]  ping [-c N] [-4|-6] host  ping6  traceroute[6] / tracepath / mtr host
              dig [A|AAAA] host [+short]  host name  resolvectl status|query name  ss / netstat -tan  route -n  arp
              curl [-4|-6] [-I] [-o file] url  wget [-4|-6] [-O file] url  nc -zv host port  nmcli device show
  PowerShell: Get-NetIPAddress  Get-NetIPConfiguration (gip)  Get-NetAdapter  Get-NetRoute  Get-NetNeighbor
              Get-DnsClientServerAddress  Get-NetTCPConnection  Resolve-DnsName name [-Type AAAA]  Test-Connection name [-Count N]
              Test-NetConnection name [-Port P] [-TraceRoute] (tnc)  Invoke-WebRequest url [-OutFile f] (iwr)  Invoke-RestMethod (irm)
              New-NetIPAddress -IPAddress a -PrefixLength n [-DefaultGateway g]  Set-DnsClientServerAddress -ServerAddresses a,b
              Set-NetIPInterface -Dhcp Enabled  Clear-DnsClientCache
  Web over IPv6: curl -6 https://site   ping -6 site   tracert -6 site   (URLs may use [2001:db8::1] literals)
  Changing addresses needs the administrator; the owner uses Start > My Network.";

#[derive(Default)]
struct View { driver: String, mac: String, link: bool, ip: String, mask: String, gw: String, mode4: String, dns4: Vec<String>, ll6: String, ip6: String, mode6: String, gw6: String, dns6: Vec<String>, rx: String, tx: String, adapter: bool }
fn view() -> View {
    let t = crate::net_info(); let mut v = View::default();
    for l in t.lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        match w.as_slice() {
            ["eth0", d, "mac", m, "link", s, ..] => { v.adapter = true; v.driver = d.to_string(); v.mac = m.to_string(); v.link = *s == "up"; }
            ["inet", a, "mask", m, "gateway", g, mode] => { v.ip = a.to_string(); v.mask = m.to_string(); v.gw = g.to_string(); v.mode4 = mode.trim_matches(|c| c == '(' || c == ')').to_string(); }
            ["dns", rest @ ..] if rest != ["none"] => v.dns4 = rest.iter().map(|s| s.trim_end_matches(',').to_string()).collect(),
            ["inet6", a, "(link-local)"] => v.ll6 = a.to_string(),
            ["inet6", a, mode] if a.contains('/') => { v.ip6 = a.to_string(); v.mode6 = mode.trim_matches(|c| c == '(' || c == ')').to_string(); }
            ["gateway6", g] => v.gw6 = g.to_string(),
            ["dns6", rest @ ..] => v.dns6 = rest.iter().map(|s| s.trim_end_matches(',').to_string()).collect(),
            ["rx", r, "packets", "tx", t, "packets"] => { v.rx = r.to_string(); v.tx = t.to_string(); }
            _ => {}
        }
    }
    v
}
fn prefix_of(mask: &str) -> u8 { crate::net::parse_ip(mask).map(netcfg::prefix_of).unwrap_or(0) }
fn no_adapter() -> bool { let v = view(); if !v.adapter { println!("No supported network adapter found."); } !v.adapter }

/// Lower-case argument list plus helpers for `-flag value` / `/flag` options.
struct Args<'a> { raw: Vec<&'a str> }
impl<'a> Args<'a> {
    fn new(s: &'a str) -> Self { Args { raw: s.split_whitespace().collect() } }
    fn has(&self, names: &[&str]) -> bool { self.raw.iter().any(|a| names.iter().any(|n| a.eq_ignore_ascii_case(n))) }
    fn val(&self, names: &[&str]) -> Option<&'a str> {
        for (i, a) in self.raw.iter().enumerate() {
            for n in names { if a.eq_ignore_ascii_case(n) { return self.raw.get(i + 1).copied(); } if let Some(v) = a.strip_prefix(n).and_then(|v| v.strip_prefix('=')) { if n.len() > 1 { return Some(v); } } }
        }
        None
    }
    /// Positional arguments: everything that is not an option or the value of `takes_value` options.
    fn pos(&self, takes_value: &[&str]) -> Vec<&'a str> {
        let mut out = Vec::new(); let mut skip = false;
        for a in &self.raw { if skip { skip = false; continue; } if takes_value.iter().any(|n| a.eq_ignore_ascii_case(n)) { skip = true; continue; } if (a.starts_with('-') && a.len() > 1) || (a.starts_with('/') && a.len() <= 9 && !a[1..].contains('/')) || a.starts_with('+') { continue; } out.push(*a); }
        out
    }
    fn family(&self) -> Family {
        let af = self.val(&["-addressfamily"]).map(|v| v.to_ascii_lowercase());
        if self.has(&["-6", "/6", "-ipv6"]) || af.as_deref() == Some("ipv6") { Family::V6 } else if self.has(&["-4", "/4", "-ipv4"]) || af.as_deref() == Some("ipv4") { Family::V4 } else { Family::Any }
    }
}

fn first_addr(host: &str, fam: Family, cmd: &str) -> Option<IpAddr> {
    match crate::resolve_host(host, fam) {
        Ok(v) => v.first().copied(),
        Err(-22) => { println!("{}: {} is not an {} address", cmd, host, if fam == Family::V6 { "IPv6" } else { "IPv4" }); None }
        Err(e) => { println!("{}: cannot find {}{}: {}", cmd, host, match fam { Family::V6 => " (IPv6)", Family::V4 => " (IPv4)", _ => "" }, errname(e)); None }
    }
}
fn ms(us: u64) -> String { format!("{}.{:03} ms", us / 1000, us % 1000) }
fn ping_one(a: &IpAddr) -> Result<u64, i64> { match a { IpAddr::V4(x) => crate::ping(*x, 2000), IpAddr::V6(x) => crate::ping6(*x, 2000) } }

fn ping(a: &Args, cmd: &str, windows_style: bool) {
    let fam = if cmd == "ping6" { Family::V6 } else { a.family() };
    let pos = a.pos(&["-n", "-c", "-count", "-w", "-i"]);
    let Some(host) = pos.first() else { println!("usage: {} [-n|-c count] [-4|-6] host", cmd); return; };
    let n: u32 = a.val(&["-n", "-c", "-count", "/n"]).or(pos.get(1).copied()).and_then(|v| v.parse().ok()).unwrap_or(4).clamp(1, 100); // `ping host 3` (older HKOS form) still works
    let Some(ip) = first_addr(host, fam, cmd) else { return; };
    if windows_style { println!("Pinging {} [{}] with 32 bytes of data:", host, ip.fmt()); } else { println!("PING {} ({}): 32 data bytes", host, ip.fmt()); }
    let (mut ok, mut min, mut max, mut sum) = (0u32, u64::MAX, 0u64, 0u64);
    for seq in 1..=n {
        match ping_one(&ip) {
            Ok(us) => { ok += 1; min = min.min(us); max = max.max(us); sum += us;
                if windows_style { println!("Reply from {}: time={}", ip.fmt(), ms(us)); } else { println!("reply from {}: icmp_seq={} time={}", ip.fmt(), seq, ms(us)); } }
            Err(e) => if windows_style { println!("Request timed out. ({})", errname(e)); } else { println!("icmp_seq={} {}", seq, errname(e)); },
        }
        if seq < n { crate::sleep_ms(200); }
    }
    let loss = (n - ok) * 100 / n;
    if windows_style { println!("\nPing statistics for {}:\n    Packets: Sent = {}, Received = {}, Lost = {} ({}% loss)", ip.fmt(), n, ok, n - ok, loss); }
    else { println!("--- {} ping statistics ---\n{} packets transmitted, {} received, {}% packet loss", host, n, ok, loss); }
    if ok > 0 { println!("round-trip min/avg/max = {}/{}/{}", ms(min), ms(sum / ok as u64), ms(max)); }
}

fn trace(a: &Args, cmd: &str) {
    let fam = if cmd.ends_with('6') { Family::V6 } else { a.family() };
    let pos = a.pos(&["-h", "-m", "-w", "-q"]);
    let Some(host) = pos.first() else { println!("usage: {} [-4|-6] [-h max_hops] host", cmd); return; };
    let max: u8 = a.val(&["-h", "-m"]).and_then(|v| v.parse().ok()).unwrap_or(30).clamp(1, 64);
    let Some(ip) = first_addr(host, fam, cmd) else { return; };
    println!("Tracing route to {} [{}] over a maximum of {} hops:", host, ip.fmt(), max);
    let mut misses = 0;
    for ttl in 1..=max {
        let mut line = format!("{:>3} ", ttl); let mut who: Option<IpAddr> = None; let mut done = false;
        for _ in 0..3 {
            match crate::net_trace(&ip, ttl, 1500) {
                Ok((k, from, us)) => { line += &format!(" {:>10}", ms(us)); who = Some(from); if k != Hop::Router { done = true; } if k == Hop::Unreachable { line += " !U"; } }
                Err(_) => line += "          *",
            }
        }
        match who { Some(w) => { misses = 0; println!("{}  {}", line, w.fmt()); } None => { misses += 1; println!("{}  Request timed out.", line); } }
        if done { println!("\nTrace complete."); return; }
        if misses >= 4 { println!("\nStopped after 4 silent hops (routers may not answer probes)."); return; }
    }
}

fn lookup(a: &Args, cmd: &str) {
    let pos = a.pos(&["-type", "-t", "-name", "-server"]);
    let qt = a.val(&["-type", "-t", "-q", "-querytype", "-type"]).map(|s| s.to_ascii_uppercase())
        .or_else(|| pos.iter().find(|p| p.eq_ignore_ascii_case("a") || p.eq_ignore_ascii_case("aaaa")).map(|s| s.to_ascii_uppercase()));
    let name = a.val(&["-name"]).or_else(|| pos.iter().find(|p| !p.eq_ignore_ascii_case("a") && !p.eq_ignore_ascii_case("aaaa") && !p.starts_with('@')).copied());
    let Some(name) = name else { println!("usage: {} name [A|AAAA]", cmd); return; };
    if pos.iter().any(|p| p.starts_with('@')) || a.val(&["-server"]).is_some() || (cmd == "nslookup" && pos.len() > 1 && !pos[1].eq_ignore_ascii_case("aaaa")) { println!("note: HKOS asks the DNS servers set in My Network; a different server cannot be chosen per query yet."); }
    let short = a.has(&["+short"]);
    let types: Vec<bool> = match qt.as_deref() { Some("AAAA") => alloc::vec![true], Some("A") => alloc::vec![false], Some(t) => { println!("{}: record type {} is not supported yet (A and AAAA are)", cmd, t); return; } None => alloc::vec![false, true] };
    let servers = { let v = view(); let mut s = v.dns4.clone(); s.extend(v.dns6.clone()); s };
    if !short && (cmd == "nslookup" || cmd == "resolve-dnsname") { println!("Server:  {}\n", if servers.is_empty() { "none configured".to_string() } else { servers.join(", ") }); }
    let mut any = false;
    for aaaa in types {
        match crate::dns_lookup(name, aaaa) {
            Ok(v) => for ip in v { any = true;
                match cmd { _ if short => println!("{}", ip.fmt()),
                    "dig" => println!("{}.\t\tIN\t{}\t{}", name.trim_end_matches('.'), if aaaa { "AAAA" } else { "A" }, ip.fmt()),
                    "host" => println!("{} has {}address {}", name, if aaaa { "IPv6 " } else { "" }, ip.fmt()),
                    "resolve-dnsname" => println!("{:<28} {:<5} {}", name, if aaaa { "AAAA" } else { "A" }, ip.fmt()),
                    _ => println!("Name:    {}\nAddress: {}", name, ip.fmt()) } },
            Err(e) => { println!("{}: {} lookup for {} failed: {}", cmd, if aaaa { "AAAA" } else { "A" }, name, errname(e)); return; }
        }
    }
    if !any { println!("{}: {} has no {} records (or does not exist)", cmd, name, qt.as_deref().unwrap_or("A/AAAA")); }
}

fn ipconfig(a: &Args) {
    if a.has(&["/flushdns"]) { println!("HKOS does not cache DNS answers, so there is nothing to flush."); return; }
    if a.has(&["/displaydns"]) { println!("HKOS does not cache DNS answers."); return; }
    if a.has(&["/renew", "/release", "/renew6", "/release6"]) {
        match crate::net_settings_set(&NetSettings::parse(&crate::net_query(3)).format()) { Ok(_) => println!("Network settings re-applied."), Err(-1) => println!("ipconfig: renewing needs the administrator; Start > My Network can switch addressing."), Err(e) => println!("ipconfig: {}", errname(e)) }
        return;
    }
    if no_adapter() { return; }
    let v = view(); let all = a.has(&["/all", "-all"]);
    println!("\nHKOS IP Configuration\n\nEthernet adapter eth0:\n");
    if !v.link { println!("   Media State . . . . . . . . . . . : Media disconnected"); }
    if all { println!("   Description . . . . . . . . . . . : {} wired adapter\n   Physical Address. . . . . . . . . : {}\n   DHCP Enabled. . . . . . . . . . . : {}", v.driver, v.mac.replace(':', "-").to_ascii_uppercase(), if v.mode4 == "DHCP" { "Yes" } else { "No" }); }
    if !v.ip6.is_empty() { println!("   IPv6 Address. . . . . . . . . . . : {} ({})", v.ip6, v.mode6); }
    if !v.ll6.is_empty() { println!("   Link-local IPv6 Address . . . . . : {}", v.ll6); }
    if !v.ip.is_empty() { println!("   IPv4 Address. . . . . . . . . . . : {}\n   Subnet Mask . . . . . . . . . . . : {}", v.ip, v.mask); } else { println!("   IPv4 Address. . . . . . . . . . . : none (DHCP pending or failed)"); }
    let mut g = Vec::new(); if !v.gw6.is_empty() { g.push(v.gw6.clone()); } if !v.gw.is_empty() { g.push(v.gw.clone()); }
    println!("   Default Gateway . . . . . . . . . : {}", g.join("\n                                       "));
    if all { let mut d = v.dns4.clone(); d.extend(v.dns6.clone()); println!("   DNS Servers . . . . . . . . . . . : {}", if d.is_empty() { "none".to_string() } else { d.join("\n                                       ") }); }
}
fn ifconfig() {
    if no_adapter() { return; }
    let v = view();
    println!("eth0: flags=<{}BROADCAST,MULTICAST>  driver {}", if v.link { "UP,RUNNING," } else { "" }, v.driver);
    if !v.ip.is_empty() { println!("        inet {}  netmask {}  gateway {}  ({})", v.ip, v.mask, v.gw, v.mode4); }
    if !v.ip6.is_empty() { let (a, p) = v.ip6.split_once('/').unwrap_or((&v.ip6, "64")); println!("        inet6 {}  prefixlen {}  scopeid global ({})", a, p, v.mode6); }
    if !v.ll6.is_empty() { println!("        inet6 {}  prefixlen 64  scopeid link", v.ll6); }
    println!("        ether {}\n        RX packets {}  TX packets {}", v.mac, v.rx, v.tx);
}
fn ip_cmd(a: &Args) {
    let pos = a.pos(&[]); let fam = a.family();
    let sub = pos.first().map(|s| s.to_ascii_lowercase()).unwrap_or_else(|| "help".into());
    match sub.as_str() {
        "a" | "addr" | "address" => {
            if pos.get(1).is_some_and(|s| matches!(*s, "add" | "del" | "flush")) { println!("ip addr: changing addresses needs the administrator; use Start > My Network (or New-NetIPAddress as administrator)."); return; }
            if no_adapter() { return; } let v = view();
            println!("2: eth0: <BROADCAST,MULTICAST{}> mtu 1500 state {}\n    link/ether {}", if v.link { ",UP,LOWER_UP" } else { "" }, if v.link { "UP" } else { "DOWN" }, v.mac);
            if fam != Family::V6 && !v.ip.is_empty() { println!("    inet {}/{} scope global {}eth0", v.ip, prefix_of(&v.mask), if v.mode4 == "DHCP" { "dynamic " } else { "" }); }
            if fam != Family::V4 { if !v.ip6.is_empty() { println!("    inet6 {} scope global {}", v.ip6, if v.mode6 == "SLAAC" { "dynamic mngtmpaddr" } else { "" }); } if !v.ll6.is_empty() { println!("    inet6 {}/64 scope link", v.ll6); } }
        }
        "r" | "route" | "ro" => {
            if pos.get(1).is_some_and(|s| matches!(*s, "add" | "del" | "replace")) { println!("ip route: HKOS uses one default gateway per protocol; set it in Start > My Network."); return; }
            for l in crate::net_query(2).lines() { let w: Vec<&str> = l.split_whitespace().collect();
                let v6 = w.first() == Some(&"ipv6"); if (v6 && fam == Family::V4) || (!v6 && fam == Family::V6) { continue; }
                match w.as_slice() { [_, dst, "on-link", src] => println!("{} dev eth0 proto kernel scope link src {}", dst, src), [_, "0.0.0.0/0" | "::/0", "via", g, _] => println!("default via {} dev eth0", g), _ => {} } }
        }
        "n" | "neigh" | "neighbor" | "neighbour" => neighbors(fam, false),
        "l" | "link" => { if no_adapter() { return; } let v = view(); println!("2: eth0: <BROADCAST,MULTICAST{}> mtu 1500 state {}\n    link/ether {} ({})", if v.link { ",UP,LOWER_UP" } else { "" }, if v.link { "UP" } else { "DOWN" }, v.mac, v.driver); }
        _ => println!("usage: ip [-4|-6] addr | route | neigh | link"),
    }
}
fn neighbors(fam: Family, windows: bool) {
    let t = crate::net_query(1);
    if windows { println!("\nInterface: eth0\n  Internet Address          Physical Address      Type"); }
    let mut any = false;
    for l in t.lines() { let w: Vec<&str> = l.split_whitespace().collect(); let [ip, mac, kind] = w.as_slice() else { continue; };
        if (*kind == "ipv6" && fam == Family::V4) || (*kind == "ipv4" && fam == Family::V6) { continue; } any = true;
        if windows { println!("  {:<25} {:<21} dynamic", ip, mac.replace(':', "-")); } else { println!("{} dev eth0 lladdr {} REACHABLE", ip, mac); } }
    if !any { println!("(no neighbours learned yet)"); }
}
fn routes(windows: bool) {
    let t = crate::net_query(2);
    if windows { println!("===========================================================================\nInterface List\n  2...eth0\n===========================================================================");
        println!("IPv4 Route Table\nNetwork Destination        Netmask          Gateway       Interface"); }
    else { println!("Kernel IP routing table\nDestination      Gateway          Genmask/Prefix   Iface"); }
    let mut v6_header = false;
    for l in t.lines() { let w: Vec<&str> = l.split_whitespace().collect();
        if w.first() == Some(&"ipv6") && windows && !v6_header { v6_header = true; println!("\nIPv6 Route Table\nDestination                         Gateway"); }
        match w.as_slice() {
            ["ipv4", dst, "on-link", src] => { let (n, p) = dst.split_once('/').unwrap_or((dst, "0")); let m = crate::net::fmt_ip(netcfg::mask(p.parse().unwrap_or(0))); if windows { println!("{:<26} {:<16} {:<13} {}", n, m, "On-link", src); } else { println!("{:<16} {:<16} {:<16} eth0", n, "0.0.0.0", m); } }
            ["ipv4", _, "via", g, src] => if windows { println!("{:<26} {:<16} {:<13} {}", "0.0.0.0", "0.0.0.0", g, src); } else { println!("{:<16} {:<16} {:<16} eth0", "0.0.0.0", g, "0.0.0.0"); },
            ["ipv6", dst, "on-link", _] => println!("{:<35} {}", dst, if windows { "On-link" } else { "::  eth0" }),
            ["ipv6", dst, "via", g, _] => println!("{:<35} {}", dst, g),
            _ => {}
        } }
}
fn connections(windows: bool) {
    let t = crate::net_query(0);
    if windows { println!("\nActive Connections\n\n  Proto  Local Address          Foreign Address        State"); } else { println!("State        Local Address:Port              Peer Address:Port"); }
    if t.trim().is_empty() { println!("  (no open TCP connections; HKOS does not listen for incoming connections yet)"); return; }
    for l in t.lines() { let w: Vec<&str> = l.split_whitespace().collect(); if w.len() < 4 { continue; }
        let st = match w[3] { "Established" => "ESTABLISHED", "SynSent" => "SYN_SENT", "Reset" => "CLOSED", s => s };
        if windows { println!("  {:<6} {:<22} {:<22} {}", if w[0] == "tcp6" { "TCPv6" } else { "TCP" }, w[1], w[2], st); } else { println!("{:<12} {:<31} {}", st, w[1], w[2]); } }
}
fn dns_servers() { let v = view(); println!("InterfaceAlias  AddressFamily  ServerAddresses"); println!("eth0            IPv4           {{{}}}", v.dns4.join(", ")); println!("eth0            IPv6           {{{}}}", v.dns6.join(", ")); }

/// Fetch a URL over HTTPS (verified) or plain HTTP, IPv4 or IPv6.
fn fetch(a: &Args, cmd: &str, out_flags: &[&str], body_to_screen: bool) -> Option<()> {
    let pos = a.pos(&["-o", "-O", "-outfile", "--output", "-uri", "-method", "-useragent", "-H", "--header", "-X"]);
    let url = a.val(&["-uri"]).or_else(|| pos.first().copied()); let Some(url) = url else { println!("usage: {} [-4|-6] [-o file] url", cmd); return None; };
    let fam = a.family(); let head_only = a.has(&["-i", "--head"]) && cmd == "curl";
    let out = a.val(out_flags).map(|s| s.to_string());
    let t0 = crate::clock_ms();
    let (status, head, body, note) = if url.starts_with("http://") {
        let u = &url[7..]; let (hp, path) = match u.find('/') { Some(i) => (&u[..i], &u[i..]), None => (u, "/") };
        let (host, port) = if let Some(r) = hp.strip_prefix('[') { let (h, rest) = r.split_once(']')?; (h, rest.strip_prefix(':').and_then(|p| p.parse().ok()).unwrap_or(80)) } else { match hp.rsplit_once(':') { Some((h, p)) => (h, p.parse().unwrap_or(80)), None => (hp, 80) } };
        let (s, peer) = match crate::connect_host(host, port, 8000, fam) { Ok(v) => v, Err(e) => { println!("{}: {}", cmd, e); return None; } };
        let hh = if host.contains(':') { format!("[{}]", host) } else { host.to_string() };
        if let Err(e) = s.write_all(format!("{} {} HTTP/1.0\r\nHost: {}\r\nUser-Agent: HashKineticOS\r\nConnection: close\r\n\r\n", if head_only { "HEAD" } else { "GET" }, path, hh).as_bytes()) { println!("{}: send: {}", cmd, errname(e)); return None; }
        let mut raw = Vec::new(); let mut buf = [0u8; 16384];
        // Saving to a file streams the body to disk (up to 1 GiB) so large downloads such as
        // signed system updates fit; a failed download removes the partial file.
        if let (Some(f), false) = (out.as_ref(), head_only) {
            let path = if f.starts_with('/') || f.as_bytes().get(1) == Some(&b':') { f.clone() } else { format!("/home/user/{}", f) };
            let mut h = None; let mut total = 0usize; let mut status = 0u16;
            let fail = |h: Option<u64>, msg: String| { if let Some(h) = h { let _ = crate::close(h); let _ = crate::unlink(&path); } println!("{}: {}", cmd, msg); };
            loop {
                let n = match s.read(&mut buf, 8000) { Ok(n) => n, Err(e) => { fail(h, format!("receive: {}", errname(e))); return None; } };
                if n == 0 { break; }
                let chunk: &[u8] = if h.is_none() {
                    raw.extend_from_slice(&buf[..n]);
                    if raw.len() > 64 * 1024 { fail(None, "response headers too large".into()); return None; }
                    let Some(sp) = raw.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4) else { continue };
                    status = String::from_utf8_lossy(&raw[..sp]).split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
                    match crate::open(&path, crate::O_WRITE | crate::O_CREATE | crate::O_TRUNC) { Ok(x) => h = Some(x), Err(e) => { println!("{}: {}: {}", cmd, path, errname(e)); return None; } }
                    let body = raw.split_off(sp); raw.clear(); raw = body; &raw[..]
                } else { &buf[..n] };
                total += chunk.len();
                if total > 1 << 30 { fail(h, "response larger than 1 GiB".into()); return None; }
                if !chunk.is_empty() && crate::write(h.unwrap(), chunk).is_err() { fail(h, format!("write failed: {}", path)); return None; }
                if !raw.is_empty() { raw.clear(); }
            }
            let Some(hh) = h else { println!("{}: no HTTP response", cmd); return None; };
            let _ = crate::close(hh);
            println!("saved {} ({} bytes)", path, total);
            if !a.has(&["-s", "--silent", "-q"]) { println!("[HTTP {} in {} ms, plain HTTP (not encrypted) via {}]", status, crate::clock_ms() - t0, peer.fmt()); }
            return Some(());
        }
        loop { match s.read(&mut buf, 8000) { Ok(0) => break, Ok(n) => { raw.extend_from_slice(&buf[..n]); if raw.len() > 4 << 20 { println!("{}: response larger than 4 MiB; use -o file to save it", cmd); return None; } } Err(e) => { println!("{}: receive: {}", cmd, errname(e)); return None; } } }
        let split = raw.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4).unwrap_or(raw.len());
        let head = String::from_utf8_lossy(&raw[..split]).into_owned(); let status = head.split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0u16);
        (status, head, raw[split..].to_vec(), format!("plain HTTP (not encrypted) via {}", peer.fmt()))
    } else {
        match crate::tls::get_with(url, 4 << 20, 10_000, fam) { Ok(r) => (r.status, r.head, r.body, format!("certificate verified, {} via {}", r.tls_version, r.peer.fmt())), Err(e) => { println!("{}: {}", cmd, e); return None; } }
    };
    let quiet = a.has(&["-s", "--silent", "-q"]);
    if head_only || cmd == "invoke-webrequest" || cmd == "iwr" { if cmd != "curl" { println!("StatusCode        : {}", status); } for l in head.lines().take(14) { if !l.is_empty() { println!("{}", l); } } }
    if let Some(f) = out {
        let path = if f.starts_with('/') || f.as_bytes().get(1) == Some(&b':') { f } else { format!("/home/user/{}", f) };
        match crate::open(&path, crate::O_WRITE | crate::O_CREATE | crate::O_TRUNC) { Ok(h) => { let ok = crate::write(h, &body).is_ok(); let _ = crate::close(h); println!("{} {} ({} bytes)", if ok { "saved" } else { "write failed:" }, path, body.len()); } Err(e) => println!("{}: {}: {}", cmd, path, errname(e)) }
    } else if body_to_screen && !head_only {
        let text = String::from_utf8_lossy(&body[..body.len().min(16 * 1024)]); print!("{}", text); if !text.ends_with('\n') { println!(); }
        if body.len() > 16 * 1024 { println!("[... {} more bytes; use -o file to save everything]", body.len() - 16 * 1024); }
    } else if !head_only { println!("[{} body bytes]", body.len()); }
    if !quiet { println!("[HTTP {} in {} ms, {}]", status, crate::clock_ms() - t0, note); }
    Some(())
}
fn port_test(host: &str, port: u16, fam: Family, cmd: &str) -> bool {
    match crate::connect_host(host, port, 5000, fam) { Ok((_, a)) => { println!("{}: connected to {} port {} - open", cmd, a.fmt(), port); true } Err(e) => { println!("{}: {}", cmd, e); false } }
}
fn test_netconnection(a: &Args) {
    let pos = a.pos(&["-port", "-computername", "-p", "-commontcpport"]);
    let host = a.val(&["-computername"]).or_else(|| pos.first().copied()).unwrap_or("internetbeacon.msedge.net");
    let fam = a.family();
    let Some(ip) = first_addr(host, fam, "Test-NetConnection") else { return; };
    println!("ComputerName           : {}\nRemoteAddress          : {}\nInterfaceAlias         : eth0", host, ip.fmt());
    let port = a.val(&["-port", "-p"]).and_then(|p| p.parse::<u16>().ok()).or_else(|| match a.val(&["-commontcpport"]).map(|s| s.to_ascii_lowercase()).as_deref() { Some("http") => Some(80), Some("rdp") => Some(3389), Some("smb") => Some(445), Some("winrm") => Some(5985), _ => None });
    if let Some(p) = port { let ok = TcpStream::connect_addr(&ip, p, 5000).is_ok(); println!("RemotePort             : {}\nTcpTestSucceeded       : {}", p, if ok { "True" } else { "False" }); }
    else { let r = ping_one(&ip); println!("PingSucceeded          : {}", if r.is_ok() { "True" } else { "False" }); if let Ok(us) = r { println!("PingReplyDetails (RTT) : {}", ms(us)); } }
    if a.has(&["-traceroute"]) { trace(&Args::new(&format!("{} {}", if fam == Family::V6 { "-6" } else { "" }, ip.fmt())), "tracert"); }
}

/// Change settings through the administrator-only kernel call, after checking them here.
fn change(f: impl FnOnce(&mut NetSettings) -> Result<(), String>, cmd: &str) {
    let mut s = NetSettings::parse(&crate::net_query(3));
    if let Err(e) = f(&mut s) { println!("{}: {}", cmd, e); return; }
    if let Err(e) = s.validate() { println!("{}: {}", cmd, e); return; }
    match crate::net_settings_set(&s.format()) {
        Ok(_) => println!("Saved and applied:\n{}", s.format()),
        Err(-1) => println!("{}: only the administrator can change network settings from a program. Use Start > My Network instead.", cmd),
        Err(-5) => println!("{}: applied now, but there is no HKOS data disk to keep them after restart", cmd),
        Err(e) => println!("{}: {}", cmd, errname(e)),
    }
}
fn dns_list(t: &str, v6: bool) -> Result<(Vec<[u8; 4]>, Vec<[u8; 16]>), String> {
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for x in t.split([',', ' ']).filter(|x| !x.is_empty()) { if let Some(i) = crate::net::parse_ip(x) { a.push(i); } else if let Some(i) = parse_ip6(x) { b.push(i); } else { return Err(format!("{} is not an IP address", x)); } }
    let _ = v6; Ok((a, b))
}
fn netsh(a: &Args) {
    let p: Vec<String> = a.raw.iter().map(|s| s.to_ascii_lowercase()).collect(); let p: Vec<&str> = p.iter().map(|s| s.as_str()).collect();
    let v6 = p.iter().any(|s| *s == "ipv6");
    match p.as_slice() {
        ["interface" | "int", _, "show", what, ..] => match *what { "config" | "addresses" | "address" => ipconfig(&Args::new("/all")), "dnsservers" | "dns" => dns_servers(), "route" | "routes" => routes(true), "neighbors" => neighbors(if v6 { Family::V6 } else { Family::V4 }, true), _ => println!("netsh: show config | addresses | dnsservers | route | neighbors") },
        ["interface" | "int", _, "set", "address", rest @ ..] => {
            let kv = |k: &str| rest.iter().find_map(|s| s.strip_prefix(k).and_then(|v| v.strip_prefix('=')));
            if rest.iter().any(|s| *s == "dhcp" || *s == "source=dhcp") { return change(|s| { if v6 { s.v6_static = false; } else { s.v4_static = false; } Ok(()) }, "netsh"); }
            let pos: Vec<&str> = rest.iter().filter(|s| !s.contains('=') && **s != "static" && **s != "name" && !s.starts_with("eth") && !s.starts_with('"')).copied().collect();
            let addr = kv("address").or(pos.first().copied()); let mask = kv("mask").or(pos.get(1).copied()); let gw = kv("gateway").or(pos.get(2).copied());
            change(|s| {
                let addr = addr.ok_or("give address=, mask= and gateway=")?;
                if v6 { let (ip, pl) = netcfg::cidr6(addr).or_else(|| parse_ip6(addr).map(|i| (i, 64))).ok_or("bad IPv6 address")?; s.v6_static = true; s.ip6 = ip; s.prefix6 = pl; s.gw6 = gw.and_then(parse_ip6); }
                else { let ip = crate::net::parse_ip(addr).ok_or("bad IPv4 address")?; let m = mask.and_then(crate::net::parse_ip).ok_or("bad or missing mask")?; s.v4_static = true; s.ip = ip; s.prefix = netcfg::prefix_of(m); s.gw = gw.and_then(crate::net::parse_ip).ok_or("bad or missing gateway")?; }
                Ok(()) }, "netsh");
        }
        ["interface" | "int", _, "set" | "add", "dns" | "dnsservers" | "dnsserver", rest @ ..] => {
            if rest.iter().any(|s| *s == "dhcp" || *s == "source=dhcp") { return change(|s| { if v6 { s.dns6.clear(); } else { s.dns4.clear(); } Ok(()) }, "netsh"); }
            let ips: Vec<&str> = rest.iter().map(|s| s.strip_prefix("address=").unwrap_or(s)).filter(|s| crate::net::parse_ip(s).is_some() || parse_ip6(s).is_some()).collect();
            let add = p.contains(&"add");
            change(|s| { let (a4, a6) = dns_list(&ips.join(","), v6)?; if a4.is_empty() && a6.is_empty() { return Err("give a DNS server address".into()); } if !add { if !a4.is_empty() { s.dns4.clear(); } if !a6.is_empty() { s.dns6.clear(); } } s.dns4.extend(a4); s.dns6.extend(a6); Ok(()) }, "netsh");
        }
        _ => println!("netsh: supported: interface ip|ipv6 show config|addresses|dnsservers|route|neighbors\n       interface ip set address eth0 static <ip> <mask> <gateway> | dhcp\n       interface ipv6 set address eth0 <ip6>/<prefix> [gateway]   interface ip|ipv6 set dns eth0 static <ip> | dhcp"),
    }
}

/// Run a network command; returns false when `cmd` is not one of ours.
pub fn run(cmd: &str, rest: &str) -> bool {
    let a = Args::new(rest);
    match cmd {
        "ipconfig" => ipconfig(&a),
        "ifconfig" => if a.raw.is_empty() || a.raw == ["eth0"] { ifconfig() } else { println!("ifconfig: changing settings needs the administrator; use Start > My Network.") },
        "ip" => ip_cmd(&a),
        "ping" => ping(&a, "ping", a.has(&["-n", "/n", "-t", "/t"])),
        "ping6" => ping(&a, "ping6", false),
        "test-connection" => ping(&a, "Test-Connection", true),
        "tracert" | "traceroute" | "traceroute6" | "tracepath" | "mtr" | "pathping" => trace(&a, cmd),
        "nslookup" | "dig" | "host" | "resolve-dnsname" => lookup(&a, cmd),
        "resolvectl" => match a.raw.first().map(|s| s.to_ascii_lowercase()).as_deref() { Some("query") => lookup(&Args::new(&a.raw[1..].join(" ")), "host"), Some("flush-caches") => println!("HKOS does not cache DNS answers."), _ => { let v = view(); println!("Link 2 (eth0)\n    Current Scopes: DNS\n       DNS Servers: {}", { let mut d = v.dns4.clone(); d.extend(v.dns6.clone()); if d.is_empty() { "none".to_string() } else { d.join(" ") } }); } },
        "netstat" => if a.has(&["-r", "/r"]) { routes(true) } else if a.has(&["-e", "/e", "-i"]) { let v = view(); println!("Interface Statistics\n                    Received        Sent\nPackets       {:>14} {:>11}", v.rx, v.tx); } else { connections(true) },
        "ss" | "get-nettcpconnection" => connections(false),
        "route" => if a.has(&["print"]) { routes(true) } else if a.has(&["add", "delete", "change"]) { println!("route: HKOS uses one default gateway per protocol; set it in Start > My Network.") } else { routes(false) },
        "get-netroute" => routes(false),
        "arp" => neighbors(Family::V4, a.has(&["-a", "/a", "-g"])),
        "get-netneighbor" => neighbors(a.family(), false),
        "getmac" => { if !no_adapter() { let v = view(); println!("Physical Address    Transport Name\n=================== ==========================================\n{}   eth0 ({})", v.mac.replace(':', "-").to_ascii_uppercase(), v.driver); } }
        "hostname" => { if a.has(&["-i", "-I"]) { let v = view(); println!("{} {}", v.ip, v.ip6.split('/').next().unwrap_or("")); } else { println!("hkos"); } }
        "get-netadapter" => { if !no_adapter() { let v = view(); println!("Name  InterfaceDescription     Status       MacAddress\n----  --------------------     ------       ----------\neth0  {:<24} {:<12} {}", v.driver, if v.link { "Up" } else { "Disconnected" }, v.mac.replace(':', "-").to_ascii_uppercase()); } }
        "get-netipaddress" => { if !no_adapter() { let v = view(); let f = a.family();
            if f != Family::V6 && !v.ip.is_empty() { println!("IPAddress         : {}\nInterfaceAlias    : eth0\nAddressFamily     : IPv4\nPrefixLength      : {}\nPrefixOrigin      : {}\n", v.ip, prefix_of(&v.mask), if v.mode4 == "DHCP" { "Dhcp" } else { "Manual" }); }
            if f != Family::V4 { if !v.ip6.is_empty() { let (ip, pl) = v.ip6.split_once('/').unwrap_or((&v.ip6, "64")); println!("IPAddress         : {}\nInterfaceAlias    : eth0\nAddressFamily     : IPv6\nPrefixLength      : {}\nPrefixOrigin      : {}\n", ip, pl, if v.mode6 == "SLAAC" { "RouterAdvertisement" } else { "Manual" }); }
                if !v.ll6.is_empty() { println!("IPAddress         : {}\nInterfaceAlias    : eth0\nAddressFamily     : IPv6\nPrefixLength      : 64\nPrefixOrigin      : WellKnown\n", v.ll6); } } } }
        "get-netipconfiguration" | "gip" | "nmcli" => { if !no_adapter() { let v = view();
            println!("InterfaceAlias       : eth0\nInterfaceDescription : {} ({})\nIPv4Address          : {}\nIPv6Address          : {}\nIPv4DefaultGateway   : {}\nIPv6DefaultGateway   : {}\nDNSServer            : {}",
                v.driver, if v.link { "connected" } else { "disconnected" }, v.ip, v.ip6, v.gw, v.gw6, { let mut d = v.dns4.clone(); d.extend(v.dns6.clone()); d.join(", ") }); } }
        "get-dnsclientserveraddress" => dns_servers(),
        "clear-dnsclientcache" => println!("HKOS does not cache DNS answers, so there is nothing to clear."),
        "curl" => { fetch(&a, "curl", &["-o", "--output"], true); }
        "wget" => { let pos = a.pos(&["-O", "-o"]); let name = pos.first().map(|u| u.rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or("index.html").to_string()).unwrap_or_default();
            let line = if a.val(&["-O"]).is_some() { rest.to_string() } else { format!("{} -O {}", rest, name) }; fetch(&Args::new(&line), "wget", &["-O"], false); }
        "invoke-webrequest" | "iwr" => { fetch(&a, cmd, &["-outfile"], false); }
        "invoke-restmethod" | "irm" => { fetch(&a, cmd, &["-outfile"], true); }
        "telnet" | "nc" | "ncat" | "test-tcp" => { let pos = a.pos(&["-w"]); match (pos.first(), pos.get(1).and_then(|p| p.parse::<u16>().ok())) {
            (Some(h), Some(p)) => { port_test(h, p, a.family(), cmd); if !a.has(&["-z", "-zv", "-vz"]) { println!("(interactive sessions are not supported yet; this checked the port only)"); } }
            _ => println!("usage: {} host port", cmd) } }
        "test-netconnection" | "tnc" => test_netconnection(&a),
        "netsh" => netsh(&a),
        "new-netipaddress" => { let ip = a.val(&["-ipaddress"]); let pl = a.val(&["-prefixlength"]).and_then(|p| p.parse::<u8>().ok()); let gw = a.val(&["-defaultgateway"]);
            change(|s| { let ip = ip.ok_or("give -IPAddress and -PrefixLength")?; let pl = pl.ok_or("give -PrefixLength")?;
                if let Some(i6) = parse_ip6(ip) { s.v6_static = true; s.ip6 = i6; s.prefix6 = pl; s.gw6 = gw.and_then(parse_ip6); }
                else { s.v4_static = true; s.ip = crate::net::parse_ip(ip).ok_or("bad -IPAddress")?; s.prefix = pl; s.gw = gw.and_then(crate::net::parse_ip).ok_or("IPv4 needs -DefaultGateway")?; } Ok(()) }, "New-NetIPAddress"); }
        "set-dnsclientserveraddress" => { let reset = a.has(&["-resetserveraddresses"]); let list: String = { let mut on = false; let mut v = Vec::new(); for r in &a.raw { if r.eq_ignore_ascii_case("-serveraddresses") { on = true; continue; } if r.starts_with('-') { on = false; } else if on { v.push(r.trim_matches(|c| c == '"' || c == '(' || c == ')')); } } v.join(",") };
            change(|s| { if reset { s.dns4.clear(); s.dns6.clear(); return Ok(()); } let (a4, a6) = dns_list(&list, false)?; if a4.is_empty() && a6.is_empty() { return Err("give -ServerAddresses a,b or -ResetServerAddresses".into()); } s.dns4 = a4; s.dns6 = a6; Ok(()) }, "Set-DnsClientServerAddress"); }
        "set-netipinterface" => { if a.val(&["-dhcp"]).is_some_and(|v| v.eq_ignore_ascii_case("enabled")) { let v6 = a.family() == Family::V6; change(|s| { if v6 { s.v6_static = false; } else { s.v4_static = false; } Ok(()) }, "Set-NetIPInterface"); } else { println!("Set-NetIPInterface: supported: -Dhcp Enabled [-AddressFamily IPv6]"); } }
        "nbtstat" => println!("nbtstat: NetBIOS is not supported by HKOS."),
        "netdiag-help" => println!("{}", HELP),
        _ => return false,
    }
    let _ = fmt_ip6;
    true
}
