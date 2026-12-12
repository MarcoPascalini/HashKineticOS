// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Clean shutdown/restart policy (M1-A5). Power-off happens only after every
//! flush step succeeded; otherwise the request is refused so data is not lost.
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Op { Shutdown, Restart }
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Step { PageCache, Volume, Disks }
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Decision { PowerOff(Op), Refuse(Step) }
/// Suspend/hibernate are not offered until tested on stated machines.
pub const SUSPEND_AVAILABLE: bool = false;
pub fn decide(op: Op, page_cache_ok: bool, volume_ok: bool, disks_ok: bool) -> Decision {
    if !page_cache_ok { Decision::Refuse(Step::PageCache) }
    else if !volume_ok { Decision::Refuse(Step::Volume) }
    else if !disks_ok { Decision::Refuse(Step::Disks) }
    else { Decision::PowerOff(op) }
}
pub fn op_from_syscall(a0: u64) -> Option<Op> { match a0 { 0 => Some(Op::Shutdown), 1 => Some(Op::Restart), _ => None } }
pub fn refusal_text(s: Step) -> &'static str { match s {
    Step::PageCache => "Open files could not be written back. Nothing was turned off; save your work elsewhere and try again.",
    Step::Volume => "The HKOS disk could not record the latest changes. Nothing was turned off; try again.",
    Step::Disks => "A disk did not confirm that its data was stored. Nothing was turned off; try again.",
} }
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn powers_off_only_when_every_flush_succeeds() {
        assert_eq!(decide(Op::Shutdown, true, true, true), Decision::PowerOff(Op::Shutdown));
        assert_eq!(decide(Op::Restart, true, true, true), Decision::PowerOff(Op::Restart));
    }
    #[test] fn refuses_on_first_failed_step() {
        assert_eq!(decide(Op::Shutdown, false, true, true), Decision::Refuse(Step::PageCache));
        assert_eq!(decide(Op::Restart, true, false, true), Decision::Refuse(Step::Volume));
        assert_eq!(decide(Op::Shutdown, true, true, false), Decision::Refuse(Step::Disks));
    }
    #[test] fn unknown_power_requests_are_rejected() { assert_eq!(op_from_syscall(0), Some(Op::Shutdown)); assert_eq!(op_from_syscall(1), Some(Op::Restart)); assert_eq!(op_from_syscall(2), None); }
    #[test] fn suspend_is_not_offered_yet() { assert!(!SUSPEND_AVAILABLE); }
    #[test] fn refusal_messages_confirm_nothing_turned_off() {
        for s in [Step::PageCache, Step::Volume, Step::Disks] {
            assert!(refusal_text(s).contains("Nothing was turned off"));
        }
    }
}
