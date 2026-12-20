// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Shared caller-credential policy; group membership does not grant process control.
pub fn file_access(owner: u32, group: u32, mode: u16, uid: u32, gid: u32, need: u16) -> bool {
    if uid == 0 { return true; }
    let bits = if uid == owner { mode >> 6 } else if gid == group { mode >> 3 } else { mode };
    bits & need == need
}
pub fn system_snapshot(uid: u32) -> bool { uid == 0 }
/// Shutting down or restarting affects every user, so only root may do it from a program.
pub fn system_power(uid: u32) -> bool { uid == 0 }
pub fn process_control(uid: u32, target_uid: u32) -> bool { uid == 0 || uid == target_uid }
/// Enforce `/home/.hkos` root-only protection, reject `..` traversal, and isolate cross-user home paths (CORE-05 / SEC-01).
pub fn home_path_access(caller_uid: u32, path: &str, owner_uid: Option<u32>) -> bool {
    if path.bytes().any(|b| b == 0) { return false; }
    let bytes = path.as_bytes();
    // Strip optional Windows drive prefix `C:` before splitting on both `/` and `\`.
    let body = if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        &path[2..]
    } else {
        path
    };
    let mut seg0: Option<&str> = None;
    let mut seg1: Option<&str> = None;
    for seg in body.split(|c| c == '/' || c == '\\') {
        if seg == ".." { return false; }
        if seg.is_empty() || seg == "." { continue; }
        if seg0.is_none() { seg0 = Some(seg); }
        else if seg1.is_none() { seg1 = Some(seg); }
    }
    if let (Some(a), Some(b)) = (seg0, seg1) {
        if a.eq_ignore_ascii_case("home") && b.eq_ignore_ascii_case(".hkos") {
            return caller_uid == 0;
        }
    }
    if caller_uid == 0 { return true; }
    match owner_uid {
        Some(owner) => caller_uid == owner,
        None => true,
    }
}
/// Cross-user IPC endpoint access control (CORE-04 / CORE-05).
pub fn ipc_endpoint_access(caller_uid: u32, endpoint_owner_uid: u32, world_accessible: bool) -> bool {
    caller_uid == 0 || caller_uid == endpoint_owner_uid || world_accessible
}
/// Audit log inspection and management are restricted to root (CORE-04).
pub fn audit_log_access(caller_uid: u32) -> bool { caller_uid == 0 }
/// Priority floor is raise-only for non-root processes; root may set any priority.
pub fn can_set_priority(caller_uid: u32, prio_floor: u8, target_prio: u8) -> bool {
    caller_uid == 0 || target_prio >= prio_floor
}

/// Capability scopes separated per user and interactive session (`HK-24-01`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapabilityScope {
    Driver,
    App,
    Clipboard,
    Device,
}

pub const CAP_DRIVER: u32 = 1 << 0;
pub const CAP_APP: u32 = 1 << 1;
pub const CAP_CLIPBOARD: u32 = 1 << 2;
pub const CAP_DEVICE: u32 = 1 << 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionPrincipal {
    pub uid: u32,
    pub session_id: u32,
    pub caps: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapDecision {
    Allow,
    DenyCrossSession,
    DenyCrossUser,
    DenyMissingCap,
}

/// Enforce strict per-user/per-session separation across driver, app, clipboard, and device scopes (`HK-24-01`).
pub fn check_session_capability(
    caller: SessionPrincipal,
    target_uid: u32,
    target_session_id: u32,
    scope: CapabilityScope,
) -> CapDecision {
    let required_bit = match scope {
        CapabilityScope::Driver => CAP_DRIVER,
        CapabilityScope::App => CAP_APP,
        CapabilityScope::Clipboard => CAP_CLIPBOARD,
        CapabilityScope::Device => CAP_DEVICE,
    };
    if caller.caps & required_bit == 0 {
        return CapDecision::DenyMissingCap;
    }
    match scope {
        CapabilityScope::Clipboard => {
            if caller.session_id != target_session_id {
                return CapDecision::DenyCrossSession;
            }
            if caller.uid != target_uid {
                return CapDecision::DenyCrossUser;
            }
            CapDecision::Allow
        }
        CapabilityScope::Driver => {
            if caller.uid != 0 {
                return CapDecision::DenyCrossUser;
            }
            if target_session_id != 0 && caller.session_id != target_session_id {
                return CapDecision::DenyCrossSession;
            }
            CapDecision::Allow
        }
        CapabilityScope::App | CapabilityScope::Device => {
            if caller.session_id != target_session_id {
                return CapDecision::DenyCrossSession;
            }
            if caller.uid != 0 && caller.uid != target_uid {
                return CapDecision::DenyCrossUser;
            }
            CapDecision::Allow
        }
    }
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn search_requires_read_and_directory_search_permissions() {
        assert!(!file_access(1001, 1001, 0o600, 1000, 1000, 4));
        assert!(file_access(1001, 1000, 0o640, 1000, 1000, 4));
        assert!(!file_access(1001, 1000, 0o640, 1000, 1000, 5));
        assert!(file_access(1001, 1000, 0o750, 1000, 1000, 5));
    }
    #[test] fn global_snapshots_require_root() {
        assert!(!system_snapshot(1000)); assert!(system_snapshot(0));
    }
    #[test] fn power_requests_from_programs_require_root() { assert!(!system_power(1000)); assert!(system_power(0)); }
    #[test] fn kill_and_signals_cannot_cross_user_ownership() {
        assert!(!process_control(1000, 1001));
        assert!(!process_control(1000, 0));
        assert!(process_control(1000, 1000));
        assert!(process_control(0, 1001));
    }
    #[test] fn home_hkos_is_root_only_and_cross_user_home_is_isolated() {
        assert!(!home_path_access(1000, "/home/.hkos", Some(1000)));
        assert!(!home_path_access(1000, "/home/.hkos/login", Some(1000)));
        assert!(home_path_access(0, "/home/.hkos/login", Some(0)));
        assert!(!home_path_access(1000, "/home/alice/../.hkos/login", Some(1000)));
        // SEC-01 non-canonical & Windows backslash bypass forms must all be rejected for non-root.
        assert!(!home_path_access(1000, "//home/.hkos/login", None));
        assert!(!home_path_access(1000, "/home//.hkos/login", None));
        assert!(!home_path_access(1000, "/home/./.hkos/login", None));
        assert!(!home_path_access(1000, "\\home\\.hkos\\login", None));
        assert!(!home_path_access(1000, "C:\\home\\alice\\..\\.hkos\\login", None));
        assert!(!home_path_access(1000, "C:\\home\\.hkos\\login", None));
        assert!(home_path_access(0, "//home/.hkos/login", None));
        assert!(!home_path_access(1000, "/home/bob/notes.txt", Some(1001)));
        assert!(home_path_access(1000, "/home/alice/notes.txt", Some(1000)));
        assert!(home_path_access(0, "/home/bob/notes.txt", Some(1001)));
    }
    #[test] fn ipc_audit_and_priority_floor_enforced() {
        assert!(!ipc_endpoint_access(1000, 1001, false));
        assert!(ipc_endpoint_access(1000, 1001, true));
        assert!(ipc_endpoint_access(1000, 1000, false));
        assert!(ipc_endpoint_access(0, 1001, false));
        assert!(!audit_log_access(1000));
        assert!(audit_log_access(0));
        assert!(!can_set_priority(1000, 1, 0));
        assert!(can_set_priority(1000, 1, 1));
        assert!(can_set_priority(0, 1, 0));
    }
    #[test] fn hk_24_01_per_session_capability_isolation() {
        let alice_s1 = SessionPrincipal { uid: 1000, session_id: 1, caps: CAP_APP | CAP_CLIPBOARD | CAP_DEVICE };
        let alice_s2 = SessionPrincipal { uid: 1000, session_id: 2, caps: CAP_APP | CAP_CLIPBOARD | CAP_DEVICE };
        let bob_s1 = SessionPrincipal { uid: 1001, session_id: 1, caps: CAP_APP | CAP_CLIPBOARD | CAP_DEVICE };
        let root_s1 = SessionPrincipal { uid: 0, session_id: 1, caps: CAP_DRIVER | CAP_APP | CAP_CLIPBOARD | CAP_DEVICE };

        // Same user + same session allowed for app/clipboard/device, denied for driver.
        assert_eq!(check_session_capability(alice_s1, 1000, 1, CapabilityScope::App), CapDecision::Allow);
        assert_eq!(check_session_capability(alice_s1, 1000, 1, CapabilityScope::Clipboard), CapDecision::Allow);
        assert_eq!(check_session_capability(alice_s1, 1000, 1, CapabilityScope::Device), CapDecision::Allow);
        assert_eq!(check_session_capability(alice_s1, 1000, 1, CapabilityScope::Driver), CapDecision::DenyMissingCap);

        // Cross-session denied even for the same user.
        assert_eq!(check_session_capability(alice_s2, 1000, 1, CapabilityScope::Clipboard), CapDecision::DenyCrossSession);
        assert_eq!(check_session_capability(alice_s2, 1000, 1, CapabilityScope::App), CapDecision::DenyCrossSession);
        assert_eq!(check_session_capability(alice_s2, 1000, 1, CapabilityScope::Device), CapDecision::DenyCrossSession);

        // Cross-user denied for clipboard (even for root) and for non-root app/device.
        assert_eq!(check_session_capability(bob_s1, 1000, 1, CapabilityScope::Clipboard), CapDecision::DenyCrossUser);
        assert_eq!(check_session_capability(root_s1, 1000, 1, CapabilityScope::Clipboard), CapDecision::DenyCrossUser);
        assert_eq!(check_session_capability(bob_s1, 1000, 1, CapabilityScope::Device), CapDecision::DenyCrossUser);

        // Root with CAP_DRIVER can manage session-0 or own-session drivers.
        assert_eq!(check_session_capability(root_s1, 0, 0, CapabilityScope::Driver), CapDecision::Allow);
        assert_eq!(check_session_capability(root_s1, 0, 2, CapabilityScope::Driver), CapDecision::DenyCrossSession);
    }
}