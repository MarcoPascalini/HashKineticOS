// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Boot-log helpers (M1-A7): secret redaction, offline error summary and text export.
//! The summary is rule-based and offline; optional AI help waits for HTTPS + a user-chosen provider.
use alloc::{format, string::String, vec::Vec};

const SECRET_WORDS: [&str; 8] = ["password", "passwd", "secret", "token", "private key", "key=", "bearer ", "authorization:"];
/// Replace everything after a secret-looking word with "[redacted]".
pub fn redact(line: &str) -> String {
    match redact_cut(line) { Some(i) => format!("{}[redacted]", &line[..i]), None => String::from(line) }
}
/// Allocation-free: byte index after the first secret word, if any (safe in interrupt context).
pub fn redact_cut(line: &str) -> Option<usize> {
    let b = line.as_bytes();
    let mut best: Option<usize> = None;
    for w in SECRET_WORDS { let w = w.as_bytes(); if w.len() > b.len() { continue; }
        for i in 0..=b.len() - w.len() { if b[i..i + w.len()].eq_ignore_ascii_case(w) { let e = i + w.len(); if best.map_or(true, |x| e < x) { best = Some(e); } break; } } }
    best
}

/// Lines that the boot screen already shows in a readable form.
pub fn is_duplicate_marker(line: &str) -> bool { line.starts_with("HKOS_BOOT_DETAIL ") || line.starts_with("HKOS_BOOT_STAGE ") }

pub struct Finding { pub line: String, pub cause: &'static str, pub steps: &'static str }
struct Rule { needle: &'static str, cause: &'static str, steps: &'static str }
const RULES: [Rule; 11] = [
    Rule { needle: "panic", cause: "The kernel stopped because of an internal error.", steps: "Save this log, note what you were doing, restart. If it repeats, boot the previous version or report the log." },
    Rule { needle: "bar conflict", cause: "Two PCI devices or firmware memory regions claimed overlapping addresses.", steps: "Conflicting MMIO was refused for safety. Check BIOS/UEFI Above-4G Decoding or PCI resource settings and save this log." },
    Rule { needle: "acpi fallback", cause: "Firmware ACPI tables were missing or malformed, so HKOS used safe fallback defaults.", steps: "Boot continues in safe mode. Update motherboard firmware if devices or power controls are missing." },
    Rule { needle: "random: degraded", cause: "No hardware random source (RDRAND/RDSEED) was found; only timing jitter is used.", steps: "Usually harmless in virtual machines. On a real PC enable the CPU random source in firmware; programs needing strong randomness are refused until then." },
    Rule { needle: "hkfs2 not mounted", cause: "No HKOS data disk was found, so files are kept only in memory this session.", steps: "Install HKOS or add a blank disk; save important files elsewhere before shutting down." },
    Rule { needle: "persist_none", cause: "No HKOS data disk was found, so files are kept only in memory this session.", steps: "Install HKOS or add a blank disk; save important files elsewhere before shutting down." },
    Rule { needle: "no supported adapter", cause: "No network card HKOS has a driver for was detected.", steps: "Use a wired Intel e1000-family, virtio-net or Realtek RTL8139 adapter, or continue offline." },
    Rule { needle: "nic none", cause: "No network card HKOS has a driver for was detected.", steps: "Use a wired Intel e1000-family, virtio-net or Realtek RTL8139 adapter, or continue offline." },
    Rule { needle: "foreign_disk", cause: "A disk with another system's partitions was found and left untouched.", steps: "Nothing to do; HKOS never formats disks that are not blank." },
    Rule { needle: "fault", cause: "A processor or device fault was reported.", steps: "Save this log and restart. Check cables and firmware settings if it names a disk or device." },
    Rule { needle: "error", cause: "A component reported an error during startup.", steps: "Read the lines around it; restart once. If it repeats, save the log for diagnosis." },
];
/// Known problems in the log, one finding per distinct cause, in log order.
pub fn summarize<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<Finding> {
    let mut out: Vec<Finding> = Vec::new();
    for l in lines {
        let lower = l.to_ascii_lowercase();
        if let Some(r) = RULES.iter().find(|r| lower.contains(r.needle)) {
            if !out.iter().any(|f| f.cause == r.cause) { out.push(Finding { line: String::from(l), cause: r.cause, steps: r.steps }); }
        }
    }
    out
}
/// Plain-text report: stage table, findings, then every captured line.
pub fn export(stages: &[(&str, &str, String, String)], lines: &[String], dropped: u64) -> String {
    let mut s = String::from("HashKineticOS startup report\n\n== Stages ==\n");
    for (name, state, time, detail) in stages { s += &format!("{:<10} {:<11} {:>12}  {}\n", name, state, time, detail); }
    s += "\n== Problems found (offline help) ==\n";
    let f = summarize(lines.iter().map(|l| l.as_str()));
    if f.is_empty() { s += "No known problems found.\n"; }
    for x in &f { s += &format!("* {}\n  Cause: {}\n  Try: {}\n", x.line, x.cause, x.steps); }
    s += "\n== Messages ==\n";
    if dropped > 0 { s += &format!("({} older messages were not kept)\n", dropped); }
    for l in lines { s += l; s += "\n"; }
    s
}

// ============================================================================
// HK-24-01: PII-Stripped Crash Isolation Reports & Hung-Client Recovery
// ============================================================================

fn is_ipv4_token(tok: &str) -> bool {
    let mut parts = tok.split('.');
    let mut count = 0;
    for p in &mut parts {
        if p.is_empty() || p.len() > 3 || !p.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        if p.parse::<u16>().map_or(true, |v| v > 255) {
            return false;
        }
        count += 1;
    }
    count == 4
}

fn redact_path_segment(s: &str, marker: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    let m_low = marker.to_ascii_lowercase();
    while !rest.is_empty() {
        let low = rest.to_ascii_lowercase();
        let Some(pos) = low.find(&m_low) else {
            out.push_str(rest);
            break;
        };
        let after = pos + marker.len();
        out.push_str(&rest[..after]);
        let tail = &rest[after..];
        let seg_len = tail
            .find(|c: char| c == '/' || c == '\\' || c.is_ascii_whitespace() || c == '"' || c == '\'')
            .unwrap_or(tail.len());
        if seg_len > 0 {
            out.push_str("<redacted>");
        }
        rest = &tail[seg_len..];
    }
    out
}

/// Strip secrets, home usernames, user= fields, emails, and IPv4 addresses (`HK-24-01`).
pub fn redact_pii(line: &str) -> String {
    let mut s = redact(line);
    for marker in ["/home/", "\\home\\", "\\Users\\", "/Users/", "username=", "user="] {
        s = redact_path_segment(&s, marker);
    }
    let mut tokens: Vec<String> = Vec::new();
    for raw in s.split(' ') {
        let trimmed = raw.trim_matches(|c: char| matches!(c, ',' | ';' | '(' | ')' | '[' | ']' | '"' | '\''));
        if is_ipv4_token(trimmed) {
            tokens.push(raw.replace(trimmed, "<ip-redacted>"));
        } else if let Some(at) = trimmed.find('@') {
            if at > 0 && trimmed[at + 1..].contains('.') {
                tokens.push(raw.replace(trimmed, "<email-redacted>"));
            } else {
                tokens.push(String::from(raw));
            }
        } else {
            tokens.push(String::from(raw));
        }
    }
    tokens.join(" ")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrashIsolationReport {
    pub pid: u64,
    pub component: String,
    pub reason: String,
    pub sanitized_lines: Vec<String>,
    pub host_reboot_required: bool,
}

impl CrashIsolationReport {
    pub fn build(pid: u64, component: &str, reason: &str, raw_lines: &[&str]) -> Self {
        let sanitized_lines = raw_lines.iter().take(64).map(|l| redact_pii(l)).collect();
        Self {
            pid,
            component: String::from(component),
            reason: redact_pii(reason),
            sanitized_lines,
            host_reboot_required: false,
        }
    }

    pub fn format_text(&self) -> String {
        let mut out = format!(
            "HKOS Crash Isolation Report\npid={} component={} host_reboot_required={}\nreason={}\n",
            self.pid, self.component, self.host_reboot_required, self.reason
        );
        for l in &self.sanitized_lines {
            out.push_str(l);
            out.push('\n');
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientHealth {
    Responsive,
    Unresponsive { missed_pings: u32 },
    Reclaimed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackedClient {
    pub pid: u64,
    pub name: String,
    pub last_heartbeat_ms: u64,
    pub handles_held: u32,
    pub surfaces_held: u32,
    pub health: ClientHealth,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryOutcome {
    pub pid: u64,
    pub reclaimed_handles: u32,
    pub reclaimed_surfaces: u32,
    pub shell_preserved: bool,
    pub host_rebooted: bool,
}

/// Bounded hung-client detector and resource reclaimer that recovers without rebooting (`HK-24-01`).
#[derive(Default, Clone, Debug)]
pub struct HungClientTracker {
    clients: Vec<TrackedClient>,
}

impl HungClientTracker {
    pub fn new() -> Self { Self { clients: Vec::new() } }

    pub fn register(&mut self, pid: u64, name: &str, now_ms: u64, handles: u32, surfaces: u32) {
        if let Some(c) = self.clients.iter_mut().find(|c| c.pid == pid) {
            c.last_heartbeat_ms = now_ms;
            c.handles_held = handles;
            c.surfaces_held = surfaces;
            c.health = ClientHealth::Responsive;
            return;
        }
        if self.clients.len() < 256 {
            self.clients.push(TrackedClient {
                pid,
                name: String::from(name),
                last_heartbeat_ms: now_ms,
                handles_held: handles,
                surfaces_held: surfaces,
                health: ClientHealth::Responsive,
            });
        }
    }

    pub fn heartbeat(&mut self, pid: u64, now_ms: u64) -> bool {
        let Some(c) = self.clients.iter_mut().find(|c| c.pid == pid && c.health != ClientHealth::Reclaimed) else {
            return false;
        };
        c.last_heartbeat_ms = now_ms;
        c.health = ClientHealth::Responsive;
        true
    }

    /// Detect unresponsive clients whose heartbeat age exceeds `timeout_ms`.
    pub fn poll(&mut self, now_ms: u64, timeout_ms: u64) -> Vec<u64> {
        let mut hung = Vec::new();
        for c in &mut self.clients {
            if c.health == ClientHealth::Reclaimed { continue; }
            if now_ms.saturating_sub(c.last_heartbeat_ms) >= timeout_ms {
                let missed = match c.health {
                    ClientHealth::Unresponsive { missed_pings } => missed_pings.saturating_add(1),
                    _ => 1,
                };
                c.health = ClientHealth::Unresponsive { missed_pings: missed };
                hung.push(c.pid);
            }
        }
        hung
    }

    /// Reclaim all handles/surfaces of an unresponsive client while preserving the host shell.
    pub fn recover_hung_client(&mut self, pid: u64) -> Option<RecoveryOutcome> {
        let c = self.clients.iter_mut().find(|c| c.pid == pid)?;
        if !matches!(c.health, ClientHealth::Unresponsive { .. }) {
            return None;
        }
        let reclaimed_handles = core::mem::take(&mut c.handles_held);
        let reclaimed_surfaces = core::mem::take(&mut c.surfaces_held);
        c.health = ClientHealth::Reclaimed;
        Some(RecoveryOutcome {
            pid,
            reclaimed_handles,
            reclaimed_surfaces,
            shell_preserved: true,
            host_rebooted: false,
        })
    }

    pub fn get(&self, pid: u64) -> Option<&TrackedClient> {
        self.clients.iter().find(|c| c.pid == pid)
    }
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn secrets_are_redacted() {
        assert_eq!(redact("login password=hunter2"), "login password[redacted]");
        assert_eq!(redact("wifi KEY=abc"), "wifi KEY=[redacted]");
        assert_eq!(redact("http Authorization: Bearer xyz"), "http Authorization:[redacted]");
        assert_eq!(redact("Storage ready"), "Storage ready");
    }
    #[test] fn platform_recovery_rules_match() {
        let log = ["pci: BAR conflict on 00:02.0", "acpi: ACPI fallback to legacy PIC"];
        let f = summarize(log.iter().copied());
        assert_eq!(f.len(), 2);
        assert!(f[0].cause.contains("PCI"));
        assert!(f[1].cause.contains("ACPI"));
    }
    #[test] fn readable_stage_markers_are_not_duplicated() { assert!(is_duplicate_marker("HKOS_BOOT_STAGE step=Shell")); assert!(!is_duplicate_marker("HKOS_NIC none")); }
    #[test] fn summary_explains_known_problems_once() {
        let log = ["HKOS_NIC none", "Network: no supported adapter", "HKOS_PERSIST_NONE", "all fine"];
        let f = summarize(log.iter().copied());
        assert_eq!(f.len(), 2); assert!(f[0].steps.contains("e1000")); assert!(f[1].cause.contains("memory"));
        assert!(summarize(["ok"].iter().copied()).is_empty());
    }
    #[test] fn export_contains_stages_findings_and_messages() {
        let st = [("Network", "Unavailable", String::from("1 ms"), String::from("no supported adapter"))];
        let lines = [String::from("HKOS_NIC none")];
        let t = export(&st, &lines, 3);
        assert!(t.contains("Network") && t.contains("Unavailable") && t.contains("Try:") && t.contains("3 older messages") && t.ends_with("HKOS_NIC none\n"));
    }
    #[test] fn hk_24_01_pii_redaction_and_crash_isolation_report() {
        let rep = CrashIsolationReport::build(
            42,
            "win32-guest",
            "fault in /home/alice/app.exe from 192.168.1.44",
            &[
                "user=alice opened C:\\Users\\alice\\docs\\plan.txt",
                "contact alice@example.com token=ghp_123456",
            ],
        );
        assert!(!rep.host_reboot_required);
        let txt = rep.format_text();
        assert!(!txt.contains("alice"));
        assert!(!txt.contains("192.168.1.44"));
        assert!(!txt.contains("ghp_123456"));
        assert!(txt.contains("/home/<redacted>/app.exe"));
        assert!(txt.contains("<ip-redacted>"));
        assert!(txt.contains("<email-redacted>"));
        assert!(txt.contains("[redacted]"));
    }
    #[test] fn hk_24_01_hung_client_recovery_reclaims_resources_without_reboot() {
        let mut tr = HungClientTracker::new();
        tr.register(101, "hung_app.exe", 1000, 14, 3);
        tr.register(102, "healthy.elf", 1000, 5, 1);
        assert!(tr.heartbeat(102, 5500));
        let hung = tr.poll(6000, 4000);
        assert_eq!(hung, alloc::vec![101]);
        assert!(tr.recover_hung_client(102).is_none());

        let out = tr.recover_hung_client(101).unwrap();
        assert_eq!(out.reclaimed_handles, 14);
        assert_eq!(out.reclaimed_surfaces, 3);
        assert!(out.shell_preserved && !out.host_rebooted);
        let c = tr.get(101).unwrap();
        assert_eq!(c.health, ClientHealth::Reclaimed);
        assert_eq!((c.handles_held, c.surfaces_held), (0, 0));
        assert_eq!(tr.get(102).unwrap().health, ClientHealth::Responsive);
    }
}
