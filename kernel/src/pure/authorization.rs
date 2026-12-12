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
}