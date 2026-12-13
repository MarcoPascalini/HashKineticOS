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

/// Distinguishes unavailable hardware/OS counters from an actual zero measurement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metric { Available(u64), Unavailable }

/// Format a metric with unit, rendering "N/A" when unavailable.
pub fn format_metric(m: Metric, unit: &str) -> String {
    match m {
        Metric::Available(v) if unit.is_empty() => alloc::format!("{}", v),
        Metric::Available(v) => alloc::format!("{} {}", v, unit),
        Metric::Unavailable => String::from("N/A"),
    }
}

/// Sortable columns in Process Manager.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey { Cpu, Memory, Pid, Name }

/// Sort rows in place by the selected column, breaking ties by pid ascending.
pub fn sort_rows(rows: &mut [Row], key: SortKey, desc: bool) {
    rows.sort_by(|a, b| {
        let ord = match key {
            SortKey::Cpu => a.cpu_permille.cmp(&b.cpu_permille),
            SortKey::Memory => a.mem_bytes.cmp(&b.mem_bytes),
            SortKey::Pid => a.pid.cmp(&b.pid),
            SortKey::Name => a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()),
        };
        let ord = if desc { ord.reverse() } else { ord };
        ord.then(a.pid.cmp(&b.pid))
    });
}

/// Case-insensitive filter by process name or PID substring.
pub fn filter_rows(rows: &[Row], query: &str) -> Vec<Row> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() { return rows.to_vec(); }
    rows.iter().filter(|r| {
        r.name.to_ascii_lowercase().contains(&q) || alloc::format!("{}", r.pid).contains(&q)
    }).cloned().collect()
}

/// Per-process unified telemetry snapshot (CPU, RAM, GPU, disk and network rates).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcTelemetry {
    pub pid: u64,
    pub uid: u32,
    pub name: String,
    pub cpu_permille: u32,
    pub ram_bytes: u64,
    pub gpu_permille: Metric,
    pub disk_bps: Metric,
    pub net_bps: Metric,
}

/// Compute bytes-per-second from a byte delta over `elapsed_ms` milliseconds using checked arithmetic.
pub fn rate_bps(delta_bytes: u64, elapsed_ms: u64) -> u64 {
    if elapsed_ms == 0 { return 0; }
    let scaled = (delta_bytes as u128).saturating_mul(1000);
    (scaled / elapsed_ms as u128).min(u64::MAX as u128) as u64
}

impl ProcTelemetry {
    pub fn from_sample(
        proc_info: &Proc,
        prev_ticks: u64,
        elapsed_ticks: u64,
        cpus: u64,
        gpu_permille: Option<u32>,
        disk_delta_bytes: Option<u64>,
        net_delta_bytes: Option<u64>,
        elapsed_ms: u64,
    ) -> Self {
        let delta_ticks = proc_info.ticks.checked_sub(prev_ticks).unwrap_or(proc_info.ticks);
        Self {
            pid: proc_info.pid,
            uid: proc_info.uid,
            name: proc_info.name.clone(),
            cpu_permille: share_permille(delta_ticks, elapsed_ticks, cpus),
            ram_bytes: proc_info.pages.saturating_mul(4096),
            gpu_permille: gpu_permille.map_or(Metric::Unavailable, |g| Metric::Available(g.min(1000) as u64)),
            disk_bps: disk_delta_bytes.map_or(Metric::Unavailable, |b| Metric::Available(rate_bps(b, elapsed_ms))),
            net_bps: net_delta_bytes.map_or(Metric::Unavailable, |b| Metric::Available(rate_bps(b, elapsed_ms))),
        }
    }
}

/// Reason a process termination request was denied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TermDeny {
    ProtectedPid,
    NotOwner,
    CriticalService,
}

/// Safe termination authorization: pid 0/1 are never killable; non-root may only terminate own processes;
/// critical services require root with explicit `force_root`.
pub fn authorize_terminate(
    caller_uid: u32,
    target_uid: u32,
    pid: u64,
    is_critical: bool,
    force_root: bool,
) -> Result<(), TermDeny> {
    if pid <= 1 { return Err(TermDeny::ProtectedPid); }
    if caller_uid != 0 && caller_uid != target_uid { return Err(TermDeny::NotOwner); }
    if is_critical && !(caller_uid == 0 && force_root) { return Err(TermDeny::CriticalService); }
    Ok(())
}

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
    #[test] fn metrics_distinguish_unavailable_from_zero() {
        assert_eq!(format_metric(Metric::Unavailable, "B/s"), "N/A");
        assert_eq!(format_metric(Metric::Available(0), "B/s"), "0 B/s");
        assert_eq!(format_metric(Metric::Available(42), ""), "42");
    }
    #[test] fn sort_and_filter_rows() {
        let mut r = rows(&[], &[p(10, 1000, 10, 8), p(2, 1000, 50, 2), p(5, 1000, 20, 4)], 100, 1);
        sort_rows(&mut r, SortKey::Memory, true);
        assert_eq!(r.iter().map(|x| x.pid).collect::<Vec<_>>(), [10, 5, 2]);
        sort_rows(&mut r, SortKey::Pid, false);
        assert_eq!(r.iter().map(|x| x.pid).collect::<Vec<_>>(), [2, 5, 10]);
        let f = filter_rows(&r, "P10");
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].pid, 10);
        assert_eq!(filter_rows(&r, "5").len(), 1);
        assert_eq!(filter_rows(&r, "").len(), 3);
    }
    #[test] fn unified_telemetry_and_rate_bps() {
        assert_eq!(rate_bps(2048, 500), 4096);
        assert_eq!(rate_bps(100, 0), 0);
        let proc_info = p(42, 1000, 80, 16);
        let t = ProcTelemetry::from_sample(&proc_info, 30, 100, 2, Some(350), Some(1024), None, 500);
        assert_eq!(t.cpu_permille, 250);
        assert_eq!(t.ram_bytes, 16 * 4096);
        assert_eq!(t.gpu_permille, Metric::Available(350));
        assert_eq!(t.disk_bps, Metric::Available(2048));
        assert_eq!(t.net_bps, Metric::Unavailable);
        // Clamping GPU > 1000 and reused PID tick wrap
        let t2 = ProcTelemetry::from_sample(&proc_info, 500, 100, 1, Some(1500), None, Some(500), 1000);
        assert_eq!(t2.cpu_permille, 800);
        assert_eq!(t2.gpu_permille, Metric::Available(1000));
        assert_eq!(t2.net_bps, Metric::Available(500));
    }
    #[test] fn safe_termination_authorization() {
        assert_eq!(authorize_terminate(0, 0, 0, false, true), Err(TermDeny::ProtectedPid));
        assert_eq!(authorize_terminate(0, 0, 1, false, true), Err(TermDeny::ProtectedPid));
        assert_eq!(authorize_terminate(1001, 1000, 12, false, false), Err(TermDeny::NotOwner));
        assert_eq!(authorize_terminate(1000, 1000, 12, true, false), Err(TermDeny::CriticalService));
        assert_eq!(authorize_terminate(0, 0, 12, true, false), Err(TermDeny::CriticalService));
        assert_eq!(authorize_terminate(0, 0, 12, true, true), Ok(()));
        assert_eq!(authorize_terminate(1000, 1000, 12, false, false), Ok(()));
    }
}
