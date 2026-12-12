// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Wait-for graph cycle detection and lock-rank order checking for deadlock prevention.
use alloc::collections::BTreeMap;

/// Maximum wait-chain hops checked before conservatively flagging a cycle.
pub const MAX_WAIT_CHAIN: usize = 32;

/// Returns true if `waiter` waiting on `initial_owner` would create a cycle in the
/// `(blocked_tid -> lock_key)` / `(lock_key -> owner_tid)` wait-for graph.
pub fn would_form_cycle<K: Copy + Ord>(
    waiter: u64,
    initial_owner: u64,
    blocked_on: &BTreeMap<u64, K>,
    lock_owner: &impl Fn(&K) -> Option<u64>,
) -> bool {
    if waiter == initial_owner {
        return true;
    }
    let mut cur = initial_owner;
    for _ in 0..MAX_WAIT_CHAIN {
        let Some(next_lock) = blocked_on.get(&cur) else {
            return false;
        };
        let Some(next_owner) = lock_owner(next_lock) else {
            return false;
        };
        if next_owner == waiter {
            return true;
        }
        cur = next_owner;
    }
    true
}

/// Lock-rank ordering check using a 32-bit bitmask of currently held lock ranks on a CPU/task.
/// Ranks must be acquired in strictly increasing order (`new_rank > highest_held_rank`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockOrderViolation {
    RecursiveSameRank(u8),
    OutOfOrder { held_max: u8, requested: u8 },
}

pub fn check_lock_acquire(held_mask: u32, rank: u8) -> Result<u32, LockOrderViolation> {
    if rank >= 32 {
        return Ok(held_mask);
    }
    let bit = 1u32 << rank;
    if held_mask & bit != 0 {
        return Err(LockOrderViolation::RecursiveSameRank(rank));
    }
    if held_mask != 0 {
        let highest = 31 - held_mask.leading_zeros() as u8;
        if rank < highest {
            return Err(LockOrderViolation::OutOfOrder { held_max: highest, requested: rank });
        }
    }
    Ok(held_mask | bit)
}

pub fn release_lock_rank(held_mask: u32, rank: u8) -> u32 {
    if rank >= 32 { held_mask } else { held_mask & !(1u32 << rank) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_two_and_three_thread_cycles() {
        let mut blocked = BTreeMap::new();
        let mut owners = BTreeMap::new();
        // Lock 1 owned by T1; Lock 2 owned by T2. T1 waits on Lock 2.
        owners.insert(1u64, 10u64);
        owners.insert(2u64, 20u64);
        blocked.insert(10u64, 2u64);
        // Now T2 wants Lock 1 (owned by T1): T2 -> T1 -> T2 => cycle!
        assert!(would_form_cycle(20, 10, &blocked, &|k| owners.get(k).copied()));
        // T3 wants Lock 1 (owned by T1 -> T2 -> free): no cycle!
        assert!(!would_form_cycle(30, 10, &blocked, &|k| owners.get(k).copied()));
        // 3-thread cycle: T2 waits on Lock 3 (owned by T3), T3 wants Lock 1 (owned by T1).
        owners.insert(3u64, 30u64);
        blocked.insert(20u64, 3u64);
        assert!(would_form_cycle(30, 10, &blocked, &|k| owners.get(k).copied()));
    }

    #[test]
    fn lock_rank_ordering() {
        let m = check_lock_acquire(0, 2).unwrap();
        let m = check_lock_acquire(m, 5).unwrap();
        assert_eq!(check_lock_acquire(m, 5), Err(LockOrderViolation::RecursiveSameRank(5)));
        assert_eq!(check_lock_acquire(m, 3), Err(LockOrderViolation::OutOfOrder { held_max: 5, requested: 3 }));
        let m = release_lock_rank(m, 5);
        assert!(check_lock_acquire(m, 4).is_ok());
    }
}
