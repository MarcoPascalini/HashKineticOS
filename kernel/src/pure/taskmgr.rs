// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Task Manager model: CPU share from tick deltas, row ordering and who may end a task.
use alloc::{string::String, vec::Vec};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proc { pub pid: u64, pub uid: u32, pub name: String, pub ticks: u64, pub pages: u64, pub threads: usize }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row { pub pid: u64, pub uid: u32, pub name: String, pub cpu_permille: u32, pub mem_bytes: u64, pub threads: usize }

/// Share of all CPUs used, in permille, over `elapsed` timer ticks on `cpus` processors. Clamped to 1000.
pub fn share_permille(delta_ticks: u64, elapsed: u64, cpus: u64) -> u32 {
    let cap = elapsed.saturating_mul(cpus.max(1));
    if cap == 0 { return 0; }
    ((delta_ticks.min(cap) as u128 * 1000 / cap as u128) as u32).min(1000)
}
/// Busy share from per-CPU idle ticks.
pub fn busy_permille(idle_delta: u64, elapsed: u64, cpus: u64) -> u32 { 1000 - share_permille(idle_delta, elapsed, cpus) }

/// Rows for the new sample, sorted by CPU then memory (descending), then pid. A pid absent before counts from zero ticks
/// only if it is new; ticks never go backwards (a reused pid with fewer ticks counts from zero).
pub fn rows(prev: &[(u64, u64)], now: &[Proc], elapsed: u64, cpus: u64) -> Vec<Row> {
    let mut v: Vec<Row> = now.iter().map(|p| {
        let before = prev.iter().find(|(id, _)| *id == p.pid).map(|x| x.1).filter(|t| *t <= p.ticks).unwrap_or(0);
        Row { pid: p.pid, uid: p.uid, name: p.name.clone(), cpu_permille: share_permille(p.ticks - before, elapsed, cpus), mem_bytes: p.pages * 4096, threads: p.threads }
    }).collect();
    v.sort_by(|a, b| b.cpu_permille.cmp(&a.cpu_permille).then(b.mem_bytes.cmp(&a.mem_bytes)).then(a.pid.cmp(&b.pid)));
    v
}
/// End task is allowed for the owner or root, never for pid 0/1 (kernel and init).
pub fn may_end(caller_uid: u32, target_uid: u32, pid: u64) -> bool { pid > 1 && (caller_uid == 0 || caller_uid == target_uid) }
/// "12.5 %" style text from permille.
pub fn pct_text(p: u32) -> String { alloc::format!("{}.{} %", p / 10, p % 10) }

#[cfg(test)]
mod tests {
    use super::*;
    fn p(pid: u64, uid: u32, ticks: u64, pages: u64) -> Proc { Proc { pid, uid, name: alloc::format!("p{}", pid), ticks, pages, threads: 1 } }
    #[test] fn share_over_all_cpus() { assert_eq!(share_permille(100, 100, 2), 500); assert_eq!(share_permille(50, 100, 1), 500); assert_eq!(share_permille(999, 100, 1), 1000); assert_eq!(share_permille(5, 0, 4), 0); }
    #[test] fn busy_from_idle() { assert_eq!(busy_permille(150, 100, 2), 250); assert_eq!(busy_permille(0, 100, 2), 1000); }
    #[test] fn rows_use_deltas_and_sort() {
        let r = rows(&[(2, 10), (3, 90)], &[p(2, 1000, 60, 1), p(3, 1000, 100, 5), p(4, 1000, 20, 9)], 100, 1);
        assert_eq!(r.iter().map(|x| (x.pid, x.cpu_permille)).collect::<Vec<_>>(), [(2, 500), (4, 200), (3, 100)]);
        assert_eq!(r[1].mem_bytes, 9 * 4096);
    }
    #[test] fn reused_pid_counts_from_zero() { assert_eq!(rows(&[(7, 500)], &[p(7, 0, 30, 0)], 100, 1)[0].cpu_permille, 300); }
    #[test] fn end_task_rules() { assert!(may_end(1000, 1000, 5)); assert!(may_end(0, 1000, 5)); assert!(!may_end(1001, 1000, 5)); assert!(!may_end(0, 0, 1)); assert!(!may_end(0, 0, 0)); }
}
