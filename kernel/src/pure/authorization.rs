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
/// Enforce `/home/.hkos` root-only protection, reject `..` traversal, and isolate cross-user home paths (CORE-05).
pub fn home_path_access(caller_uid: u32, path: &str, owner_uid: Option<u32>) -> bool {
    if path.split('/').any(|seg| seg == "..") { return false; }
    let trimmed = path.trim_end_matches('/');
    if trimmed == "/home/.hkos" || trimmed.starts_with("/home/.hkos/") {
        return caller_uid == 0;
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
}