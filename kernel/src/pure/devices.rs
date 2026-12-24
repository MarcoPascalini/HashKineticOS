//! Pure, host-tested model for the Device Center window (`HK-18-07`).
use alloc::{string::String, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    NeedsDriver,
    Staged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StagedDriver {
    pub name: String,
    pub version: u64,
    pub bytes: usize,
    pub rollback: bool,
    pub pinned: bool,
    pub has_fallback: bool,
    pub active: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiStatus {
    pub key_provisioned: bool,
    pub repo: String,
    pub catalog_serial: u64,
    pub revoked_count: usize,
    pub quarantined_count: usize,
    pub staged: Vec<StagedDriver>,
}

pub fn parse_ui_status(text: &str) -> UiStatus {
    let mut out = UiStatus::default();
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("Key: ") {
            out.key_provisioned = v.trim() == "yes";
        } else if let Some(v) = line.strip_prefix("Repo: ") {
            out.repo = String::from(v.trim());
        } else if let Some(v) = line.strip_prefix("Serial: ") {
            out.catalog_serial = v.trim().parse::<u64>().unwrap_or(0);
        } else if let Some(v) = line.strip_prefix("Revoked: ") {
            out.revoked_count = v.trim().parse::<usize>().unwrap_or(0);
        } else if let Some(v) = line.strip_prefix("Quarantined: ") {
            out.quarantined_count = v.trim().parse::<usize>().unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("Staged: ") {
            let mut f = rest.split_whitespace();
            let (Some(name), Some(ver), Some(bytes), Some(rolled), Some(pinned), Some(fb)) =
                (f.next(), f.next(), f.next(), f.next(), f.next(), f.next())
            else {
                continue;
            };
            let active = f.next() == Some("true");
            if f.next().is_some() {
                continue;
            }
            let Ok(version) = ver.parse::<u64>() else { continue };
            let Ok(bytes) = bytes.parse::<usize>() else { continue };
            out.staged.push(StagedDriver {
                name: String::from(name),
                version,
                bytes,
                rollback: rolled == "true",
                pinned: pinned == "true",
                has_fallback: fb == "true",
                active,
            });
        }
    }
    out
}

pub fn action_explanation(
    admin: bool,
    busy: bool,
    key_provisioned: bool,
    has_rollback: bool,
    pinned: bool,
) -> &'static str {
    if busy {
        "Driver operation in progress..."
    } else if !admin {
        "Administrator sign-in required for driver changes"
    } else if !key_provisioned {
        "No driver signing key provisioned in this build"
    } else if pinned {
        "Selected driver is pinned; unpin before upgrading"
    } else if !has_rollback {
        "No prior version available for rollback"
    } else {
        "Ready"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ui_status_and_explains_disabled_actions() {
        let raw = "\
Key: yes
Repo: /mnt/disk1p1
Serial: 3
Revoked: 1
Quarantined: 2
Staged: sample.sys 2 2048 false true true
Staged: smbtest.ko 1 1008 false false false
";
        let st = parse_ui_status(raw);
        assert!(st.key_provisioned);
        assert_eq!(st.repo, "/mnt/disk1p1");
        assert_eq!(st.catalog_serial, 3);
        assert_eq!(st.revoked_count, 1);
        assert_eq!(st.quarantined_count, 2);
        assert_eq!(st.staged.len(), 2);
        assert!(st.staged[0].pinned);
        assert!(st.staged[0].has_fallback);
        assert!(!st.staged[1].has_fallback);

        assert_eq!(action_explanation(false, false, true, true, false), "Administrator sign-in required for driver changes");
        assert_eq!(action_explanation(true, true, true, true, false), "Driver operation in progress...");
        assert_eq!(action_explanation(true, false, false, true, false), "No driver signing key provisioned in this build");
        assert_eq!(action_explanation(true, false, true, false, true), "Selected driver is pinned; unpin before upgrading");
        assert_eq!(action_explanation(true, false, true, false, false), "No prior version available for rollback");
        assert_eq!(action_explanation(true, false, true, true, false), "Ready");
    }
}
