// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! CPU affinity masks, real-time scheduling classes and RT bandwidth admission control.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CpuMask(pub u64);

impl CpuMask {
    pub const ALL: Self = Self(u64::MAX);
    pub fn only(cpu: usize) -> Self {
        if cpu < 64 { Self(1u64 << cpu) } else { Self(0) }
    }
    pub fn contains(self, cpu: usize) -> bool {
        cpu < 64 && (self.0 & (1u64 << cpu)) != 0
    }
    pub fn effective(self, online_mask: u64) -> u64 {
        self.0 & online_mask
    }
    pub fn is_valid_for(self, online_mask: u64) -> bool {
        self.effective(online_mask) != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchedPolicy {
    /// Time-sharing priority classes (0=UI, 1=Normal, 2=IdleWork).
    Normal { prio: u8 },
    /// Fixed-priority real-time FIFO (level 1..=99, higher runs first).
    RtFifo { level: u8 },
    /// Fixed-priority real-time round-robin (level 1..=99).
    RtRr { level: u8 },
    /// Earliest-Deadline-First with reserved periodic runtime budget.
    RtDeadline { runtime_ns: u64, deadline_ns: u64, period_ns: u64 },
}

impl SchedPolicy {
    pub fn is_realtime(self) -> bool {
        !matches!(self, Self::Normal { .. })
    }
    pub fn rt_level(self) -> u8 {
        match self {
            Self::RtFifo { level } | Self::RtRr { level } => level.clamp(1, 99),
            Self::RtDeadline { .. } => 100,
            Self::Normal { .. } => 0,
        }
    }
    pub fn validate(self) -> bool {
        match self {
            Self::Normal { prio } => prio <= 2,
            Self::RtFifo { level } | Self::RtRr { level } => (1..=99).contains(&level),
            Self::RtDeadline { runtime_ns, deadline_ns, period_ns } => {
                runtime_ns > 0 && runtime_ns <= deadline_ns && deadline_ns <= period_ns && period_ns >= 100_000
            }
        }
    }
}

/// Bandwidth admission guard (scaled to parts per 10,000; cap = 95.00% = 9500).
/// Keeps at least 5% CPU headroom for kernel housekeeping, watchdog, and normal tasks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RtBandwidthGuard {
    used_ppm10k: u64,
}

impl RtBandwidthGuard {
    pub const CAP_PPM10K: u64 = 9500;
    pub const DEFAULT_RR_SHARE_PPM10K: u64 = 500; // 5% soft accounting share per FIFO/RR task

    pub const fn new() -> Self { Self { used_ppm10k: 0 } }
    pub fn utilization_ppm10k(self) -> u64 { self.used_ppm10k }

    pub fn policy_share(policy: SchedPolicy) -> Option<u64> {
        if !policy.validate() {
            return None;
        }
        match policy {
            SchedPolicy::Normal { .. } => Some(0),
            SchedPolicy::RtFifo { .. } | SchedPolicy::RtRr { .. } => Some(Self::DEFAULT_RR_SHARE_PPM10K),
            SchedPolicy::RtDeadline { runtime_ns, period_ns, .. } => {
                let share = ((runtime_ns as u128 * 10_000).div_ceil(period_ns as u128)) as u64;
                Some(share.max(1))
            }
        }
    }

    pub fn admit(&mut self, old: SchedPolicy, new: SchedPolicy) -> bool {
        let Some(old_s) = Self::policy_share(old) else { return false; };
        let Some(new_s) = Self::policy_share(new) else { return false; };
        let base = self.used_ppm10k.saturating_sub(old_s);
        let Some(next) = base.checked_add(new_s) else { return false; };
        if next > Self::CAP_PPM10K {
            return false;
        }
        self.used_ppm10k = next;
        true
    }

    pub fn release(&mut self, policy: SchedPolicy) {
        if let Some(s) = Self::policy_share(policy) {
            self.used_ppm10k = self.used_ppm10k.saturating_sub(s);
        }
    }
}

/// Choose the least-loaded online CPU permitted by `affinity`, preferring `last_cpu`
/// and CPUs on `preferred_node`.
pub fn pick_cpu(
    affinity: CpuMask,
    online_mask: u64,
    loads: &[usize],
    cpu_nodes: &[u32],
    preferred_node: Option<u32>,
    last_cpu: usize,
) -> Option<usize> {
    let eff = affinity.effective(online_mask);
    if eff == 0 {
        return None;
    }
    let mut best: Option<(usize, usize)> = None;
    let limit = loads.len().min(64);
    for cpu in 0..limit {
        if (eff & (1u64 << cpu)) == 0 {
            continue;
        }
        let node_penalty = match preferred_node {
            Some(n) if cpu_nodes.get(cpu).copied() != Some(n) => 2,
            _ => 0,
        };
        let migration_penalty = if cpu == last_cpu { 0 } else { 1 };
        let score = loads[cpu].saturating_mul(4).saturating_add(node_penalty).saturating_add(migration_penalty);
        if best.map_or(true, |(_, bs)| score < bs) {
            best = Some((cpu, score));
        }
    }
    best.map(|(c, _)| c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn affinity_mask_rejects_offline_only() {
        assert!(!CpuMask::only(3).is_valid_for(0b0011));
        assert!(CpuMask::only(1).is_valid_for(0b0011));
        assert!(!CpuMask(0).is_valid_for(u64::MAX));
    }

    #[test]
    fn rt_bandwidth_caps_at_95_percent() {
        let mut g = RtBandwidthGuard::new();
        let big = SchedPolicy::RtDeadline { runtime_ns: 9_000_000, deadline_ns: 10_000_000, period_ns: 10_000_000 };
        assert!(g.admit(SchedPolicy::Normal { prio: 1 }, big));
        assert_eq!(g.utilization_ppm10k(), 9000);
        let second = SchedPolicy::RtDeadline { runtime_ns: 1_000_000, deadline_ns: 10_000_000, period_ns: 10_000_000 };
        assert!(!g.admit(SchedPolicy::Normal { prio: 1 }, second));
        g.release(big);
        assert_eq!(g.utilization_ppm10k(), 0);
        assert!(g.admit(SchedPolicy::Normal { prio: 1 }, second));
    }

    #[test]
    fn pick_cpu_respects_affinity_and_numa() {
        let loads = [0, 0, 0, 0];
        let nodes = [0, 0, 1, 1];
        // Disallow CPUs 0 and 1 via affinity -> must pick CPU 2 or 3 despite node 0 preference.
        let picked = pick_cpu(CpuMask(0b1100), 0b1111, &loads, &nodes, Some(0), 0);
        assert!(matches!(picked, Some(2) | Some(3)));
        // Allow all, prefer node 1 -> picks node 1 CPU.
        let picked_n1 = pick_cpu(CpuMask::ALL, 0b1111, &loads, &nodes, Some(1), 2);
        assert_eq!(picked_n1, Some(2));
    }
}
