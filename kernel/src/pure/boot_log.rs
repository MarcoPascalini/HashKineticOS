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
}
