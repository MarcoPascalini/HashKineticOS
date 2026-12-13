// Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
//! Integrated Release Qualification (Lane 11) pure evaluation logic.
//!
//! Evaluates qualification check suites, soak stability reports, and pending
//! physical-hardware sign-off items to classify release readiness.

extern crate alloc;

use alloc::vec::Vec;

/// Minimum uptime ticks required for a soak run to be considered stable.
pub const MIN_SOAK_UPTIME_TICKS: u64 = 10_000;

/// Categories of qualification checks required before release sign-off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QualCheckKind {
    Boot,
    Storage,
    Security,
    Network,
    CompatWin,
    CompatLinux,
    Desktop,
    Perf,
}

impl QualCheckKind {
    /// Complete set of required qualification domains.
    pub const ALL: [QualCheckKind; 8] = [
        QualCheckKind::Boot,
        QualCheckKind::Storage,
        QualCheckKind::Security,
        QualCheckKind::Network,
        QualCheckKind::CompatWin,
        QualCheckKind::CompatLinux,
        QualCheckKind::Desktop,
        QualCheckKind::Perf,
    ];
}

/// Outcome of a single qualification check domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QualResult {
    pub kind: QualCheckKind,
    pub passed: bool,
    pub duration_ms: u64,
    pub failed_cases: u32,
}

impl QualResult {
    pub const fn pass(kind: QualCheckKind, duration_ms: u64) -> Self {
        Self { kind, passed: true, duration_ms, failed_cases: 0 }
    }

    pub const fn fail(kind: QualCheckKind, duration_ms: u64, failed_cases: u32) -> Self {
        Self { kind, passed: false, duration_ms, failed_cases }
    }

    pub const fn is_passing(&self) -> bool {
        self.passed && self.failed_cases == 0
    }
}

/// Summary of an extended soak stability run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SoakReport {
    pub uptime_ticks: u64,
    pub panics: u32,
    pub leaked_frames: u64,
    pub failed_flushes: u32,
}

impl SoakReport {
    /// Returns true when the soak run met minimum uptime with zero faults.
    pub const fn is_stable(&self) -> bool {
        self.uptime_ticks >= MIN_SOAK_UPTIME_TICKS
            && self.panics == 0
            && self.leaked_frames == 0
            && self.failed_flushes == 0
    }

    /// Total fault count across panics, leaked frames, and failed flushes.
    pub fn total_faults(&self) -> u64 {
        let p = u64::from(self.panics);
        let f = u64::from(self.failed_flushes);
        p.checked_add(self.leaked_frames)
            .and_then(|v| v.checked_add(f))
            .unwrap_or(u64::MAX)
    }
}

/// Overall release readiness classification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReleaseReadiness {
    /// All required checks passed, soak is stable, and no hardware items remain.
    VmQualified {
        passed_checks: u32,
        total_duration_ms: u64,
    },
    /// All VM checks and soak passed, but physical hardware verification is pending.
    PhysicalHwPending {
        passed_checks: u32,
        total_duration_ms: u64,
        hw_pending_count: u32,
    },
    /// Release is blocked by failing checks, missing domains, or soak instability.
    BlockedByRegression {
        failed_kinds: Vec<QualCheckKind>,
        missing_kinds: Vec<QualCheckKind>,
        soak_unstable: bool,
    },
}

/// Evaluate release readiness from qualification results, soak report, and pending HW count.
pub fn evaluate_release_readiness(
    checks: &[QualResult],
    soak: &SoakReport,
    hw_pending_count: u32,
) -> ReleaseReadiness {
    let mut passed_checks: u32 = 0;
    let mut total_duration_ms: u64 = 0;
    let mut failed_kinds: Vec<QualCheckKind> = Vec::new();
    let mut seen_kinds: Vec<QualCheckKind> = Vec::new();

    for check in checks {
        total_duration_ms = total_duration_ms
            .checked_add(check.duration_ms)
            .unwrap_or(u64::MAX);

        if !seen_kinds.contains(&check.kind) {
            seen_kinds.push(check.kind);
        }

        if check.is_passing() {
            passed_checks = passed_checks.checked_add(1).unwrap_or(u32::MAX);
        } else if !failed_kinds.contains(&check.kind) {
            failed_kinds.push(check.kind);
        }
    }

    let mut missing_kinds: Vec<QualCheckKind> = Vec::new();
    for required in QualCheckKind::ALL {
        if !seen_kinds.contains(&required) {
            missing_kinds.push(required);
        }
    }

    let soak_unstable = !soak.is_stable();
    if !failed_kinds.is_empty() || !missing_kinds.is_empty() || soak_unstable {
        return ReleaseReadiness::BlockedByRegression {
            failed_kinds,
            missing_kinds,
            soak_unstable,
        };
    }

    if hw_pending_count > 0 {
        ReleaseReadiness::PhysicalHwPending {
            passed_checks,
            total_duration_ms,
            hw_pending_count,
        }
    } else {
        ReleaseReadiness::VmQualified {
            passed_checks,
            total_duration_ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_green_checks() -> Vec<QualResult> {
        QualCheckKind::ALL
            .iter()
            .map(|&kind| QualResult::pass(kind, 150))
            .collect()
    }

    fn stable_soak() -> SoakReport {
        SoakReport { uptime_ticks: MIN_SOAK_UPTIME_TICKS, panics: 0, leaked_frames: 0, failed_flushes: 0 }
    }

    #[test]
    fn green_vm_qualified_when_all_pass_and_no_hw_pending() {
        let readiness = evaluate_release_readiness(&all_green_checks(), &stable_soak(), 0);
        assert_eq!(readiness, ReleaseReadiness::VmQualified { passed_checks: 8, total_duration_ms: 1_200 });
    }

    #[test]
    fn physical_hw_pending_when_all_pass_with_hw_items() {
        let readiness = evaluate_release_readiness(&all_green_checks(), &stable_soak(), 3);
        assert_eq!(
            readiness,
            ReleaseReadiness::PhysicalHwPending { passed_checks: 8, total_duration_ms: 1_200, hw_pending_count: 3 }
        );
    }

    #[test]
    fn blocked_by_regression_on_failed_check() {
        let mut checks = all_green_checks();
        checks[2] = QualResult::fail(QualCheckKind::Security, 90, 2);
        let readiness = evaluate_release_readiness(&checks, &stable_soak(), 0);
        assert_eq!(
            readiness,
            ReleaseReadiness::BlockedByRegression {
                failed_kinds: alloc::vec![QualCheckKind::Security],
                missing_kinds: Vec::new(),
                soak_unstable: false,
            }
        );
    }

    #[test]
    fn blocked_by_regression_on_missing_required_check() {
        let mut checks = all_green_checks();
        checks.pop();
        let readiness = evaluate_release_readiness(&checks, &stable_soak(), 0);
        assert_eq!(
            readiness,
            ReleaseReadiness::BlockedByRegression {
                failed_kinds: Vec::new(),
                missing_kinds: alloc::vec![QualCheckKind::Perf],
                soak_unstable: false,
            }
        );
    }

    #[test]
    fn blocked_by_soak_failure_detection() {
        let checks = all_green_checks();
        let bad_soaks = [
            SoakReport { uptime_ticks: MIN_SOAK_UPTIME_TICKS - 1, panics: 0, leaked_frames: 0, failed_flushes: 0 },
            SoakReport { uptime_ticks: MIN_SOAK_UPTIME_TICKS, panics: 1, leaked_frames: 0, failed_flushes: 0 },
            SoakReport { uptime_ticks: MIN_SOAK_UPTIME_TICKS, panics: 0, leaked_frames: 4, failed_flushes: 0 },
            SoakReport { uptime_ticks: MIN_SOAK_UPTIME_TICKS, panics: 0, leaked_frames: 0, failed_flushes: 1 },
        ];
        for soak in bad_soaks {
            assert!(!soak.is_stable());
            let readiness = evaluate_release_readiness(&checks, &soak, 0);
            assert_eq!(
                readiness,
                ReleaseReadiness::BlockedByRegression {
                    failed_kinds: Vec::new(),
                    missing_kinds: Vec::new(),
                    soak_unstable: true,
                }
            );
        }
        assert_eq!(bad_soaks[2].total_faults(), 4);
    }

    #[test]
    fn checked_arithmetic_saturates_on_duration_overflow() {
        let mut checks = all_green_checks();
        checks[0] = QualResult::pass(QualCheckKind::Boot, u64::MAX);
        let soak = stable_soak();
        let readiness = evaluate_release_readiness(&checks, &soak, 0);
        assert_eq!(
            readiness,
            ReleaseReadiness::VmQualified {
                passed_checks: 8,
                total_duration_ms: u64::MAX,
            }
        );
    }
}
