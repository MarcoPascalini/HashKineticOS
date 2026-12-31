// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Preemptive multi-CPU scheduler: global priority run queues, per-CPU idle
//! tasks, kernel threads and user threads, sleeping and blocking.
use crate::arch::{apic, cpu, idt::{self, TrapFrame}, percpu, gdt};
use crate::mm::kstack::{self, KernelStack};
use crate::sync::SpinLock;
use alloc::{boxed::Box, collections::{BTreeMap, VecDeque}, string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub type Tid = u64;
pub type Pid = u64;
pub const PRIORITIES: usize = 3;
pub const PRIO_UI: u8 = 0;
pub const PRIO_NORMAL: u8 = 1;
pub const PRIO_IDLE_WORK: u8 = 2;
const QUANTUM_TICKS: u64 = 2;
pub fn normal_quantum_ns() -> u64 { QUANTUM_TICKS * 1_000_000_000 / crate::time::HZ }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State { Ready, Running, Blocked, Dead }

pub struct Task {
    pub tid: Tid, pub pid: Pid, pub name: String,
    rsp: u64, on_cpu: AtomicBool,
    stack: Option<KernelStack>,
    pub state: State, pub wake_at: u64, pub priority: u8,
    pub cpu_ticks: u64, pub cr3: u64, pub kill: bool, quantum: u64, idle: bool,
    /// User FPU/SSE registers and FS base (thread-local storage); only user tasks switch them.
    fx: Option<Box<cpu::FpuState>>, fs_base: u64, user_gs_base: u64, compat_fs: bool,
    /// Queued signal counts (repeats are kept, up to SIG_QUEUE_MAX each) and the blocked mask.
    sig_counts: [u8; 65], sig_mask: u128, win_last_error: u32,
    last_cpu: usize,
    /// CPU affinity bitmask (bit c = allowed on CPU c); default u64::MAX (all online CPUs).
    affinity: u64,
    /// Scheduling class (Normal or Real-Time FIFO/RR/Deadline).
    policy: hkos_kernel::sched_policy::SchedPolicy,
    /// Context switch counter for per-task resource accounting.
    pub switches: u64,
    /// Priority set by the owner; `priority` may be temporarily raised above it (inheritance).
    base_priority: u8,
    native_stop_ack: u64,
    win_start_count: u8,
    native_stop_wait: bool,
}

struct Sched {
    tasks: BTreeMap<Tid, Box<Task>>,
    /// Per-CPU real-time run queues (checked before normal priority queues).
    ready_rt: [VecDeque<Tid>; percpu::MAX_CPUS],
    /// Per-CPU run queues by priority; idle CPUs steal from others.
    ready: [[VecDeque<Tid>; PRIORITIES]; percpu::MAX_CPUS],
    rt_guard: hkos_kernel::sched_policy::RtBandwidthGuard,
    sleeping: Vec<Tid>,
    current: [Tid; percpu::MAX_CPUS],
    idle: [Tid; percpu::MAX_CPUS],
    dead: Vec<Tid>,
    next_tid: Tid,
}
static SCHED: SpinLock<Sched> = SpinLock::new(Sched {
    tasks: BTreeMap::new(),
    ready_rt: [const { VecDeque::new() }; percpu::MAX_CPUS],
    ready: [const { [const { VecDeque::new() }; PRIORITIES] }; percpu::MAX_CPUS],
    rt_guard: hkos_kernel::sched_policy::RtBandwidthGuard::new(),
    sleeping: Vec::new(),
    current: [0; percpu::MAX_CPUS], idle: [0; percpu::MAX_CPUS], dead: Vec::new(), next_tid: 1,
});
pub static STARTED: AtomicBool = AtomicBool::new(false);
pub static SWITCHES: AtomicU64 = AtomicU64::new(0);
pub static STEALS: AtomicU64 = AtomicU64::new(0);

fn online(i: usize) -> bool { i == 0 || percpu::get(i).is_some_and(|c| c.online.load(Ordering::Relaxed)) }
fn node(i: usize) -> u32 { percpu::get(i).map(|c| crate::acpi::node_of_apic(c.apic_id)).unwrap_or(0) }
/// CPUs in steal order for CPU `i`: itself, then CPUs on its NUMA node, then the rest.
fn steal_order(i: usize) -> impl Iterator<Item = usize> {
    let n = node(i);
    let near = (1..percpu::MAX_CPUS).map(move |k| (i + k) % percpu::MAX_CPUS).filter(move |&q| node(q) == n);
    let far = (1..percpu::MAX_CPUS).map(move |k| (i + k) % percpu::MAX_CPUS).filter(move |&q| node(q) != n);
    core::iter::once(i).chain(near).chain(far)
}
pub static REMOTE_STEALS: AtomicU64 = AtomicU64::new(0);
fn qlen(s: &Sched, i: usize) -> usize { s.ready_rt[i].len() + s.ready[i].iter().map(|q| q.len()).sum::<usize>() }
fn online_mask() -> u64 {
    let mut m = 0u64;
    for i in 0..percpu::MAX_CPUS.min(64) {
        if online(i) { m |= 1u64 << i; }
    }
    m.max(1)
}
/// Queue a ready task: honor its CPU affinity mask, preferring its last CPU and NUMA node.
/// Returns the chosen CPU.
fn enqueue(s: &mut Sched, tid: Tid) -> usize {
    let (prio, last, affinity, is_rt) = match s.tasks.get(&tid) {
        Some(t) => (t.priority as usize, t.last_cpu, t.affinity, t.policy.is_realtime()),
        None => return 0,
    };
    let mask = online_mask();
    let best = if STARTED.load(Ordering::Relaxed) {
        let mut loads = [0usize; percpu::MAX_CPUS];
        let mut nodes = [0u32; percpu::MAX_CPUS];
        for i in 0..percpu::MAX_CPUS {
            if online(i) {
                loads[i] = qlen(s, i) + if s.current[i] != s.idle[i] { 1 } else { 0 };
                nodes[i] = node(i);
            }
        }
        let pref_node = Some(node(last));
        hkos_kernel::sched_policy::pick_cpu(
            hkos_kernel::sched_policy::CpuMask(affinity),
            mask,
            &loads,
            &nodes,
            pref_node,
            last,
        ).unwrap_or(if online(last) { last } else { 0 })
    } else if online(last) && (affinity == u64::MAX || (last < 64 && (affinity & (1u64 << last)) != 0)) {
        last
    } else {
        (0..percpu::MAX_CPUS.min(64)).find(|&c| online(c) && (affinity & (1u64 << c)) != 0).unwrap_or(0)
    };
    if is_rt {
        s.ready_rt[best].push_back(tid);
    } else {
        s.ready[best][prio].push_back(tid);
    }
    best
}

core::arch::global_asm!(
    ".section .text.hkos_switch, \"ax\"",
    ".global hkos_switch",
    "hkos_switch:",
    "    push rbp", "push rbx", "push r12", "push r13", "push r14", "push r15",
    "    mov [rdi], rsp",
    "    mov rsp, rsi",
    "    mov byte ptr [rdx], 0",
    "    pop r15", "pop r14", "pop r13", "pop r12", "pop rbx", "pop rbp",
    "    ret",
    ".global hkos_kthread_start",
    "hkos_kthread_start:",
    "    call hkos_task_first_run",
    "    sti",
    "    mov rdi, r13",
    "    call r12",
    "    call hkos_kthread_exit",
    "    ud2",
    ".global hkos_user_start",
    "hkos_user_start:",
    "    call hkos_task_first_run",
    "    call hkos_user_first_checkpoint",
    "    jmp hkos_trap_return",
);
extern "C" {
    fn hkos_switch(old_rsp: *mut u64, new_rsp: u64, old_on_cpu: *const AtomicBool);
    fn hkos_kthread_start(); fn hkos_user_start();
}

#[no_mangle] extern "C" fn hkos_task_first_run() {}
#[no_mangle] extern "C" fn hkos_user_first_checkpoint() { native_user_checkpoint(); }
#[no_mangle] extern "C" fn hkos_kthread_exit() -> ! { exit_current(0) }

fn cpu_index() -> usize { if percpu::ready() { percpu::index() } else { 0 } }

/// Register the calling context as this CPU's idle task.
pub fn init_cpu_idle() {
    let i = cpu_index();
    let mut s = SCHED.lock();
    let tid = s.next_tid; s.next_tid += 1;
    let t = Box::new(Task { tid, pid: 0, name: alloc::format!("idle{}", i), rsp: 0, on_cpu: AtomicBool::new(true), stack: None,
        state: State::Running, wake_at: 0, priority: PRIO_IDLE_WORK, cpu_ticks: 0, cr3: cpu::cr3(), kill: false, quantum: 0, idle: true, fx: None, fs_base: 0, user_gs_base: 0, compat_fs: false, sig_counts: [0; 65], win_last_error: 0, sig_mask: 0, last_cpu: i, affinity: u64::MAX, policy: hkos_kernel::sched_policy::SchedPolicy::Normal { prio: PRIO_IDLE_WORK }, switches: 0, base_priority: PRIO_IDLE_WORK, native_stop_ack: 0, win_start_count: 0, native_stop_wait: false });
    s.tasks.insert(tid, t); s.current[i] = tid; s.idle[i] = tid;
}

fn insert_task(t: Box<Task>) -> Tid { insert_task_with(t, |_| Ok(())).unwrap_or(0) }
/// Reserve the tid, run `prep(tid)` (e.g. write it into user memory) before the task can run.
fn insert_task_with(mut t: Box<Task>, prep: impl FnOnce(Tid) -> Result<(), i64>) -> Result<Tid, i64> {
    let tid = { let mut s = SCHED.lock(); let tid = s.next_tid; s.next_tid += 1; tid };
    t.tid = tid;
    if let Err(e) = prep(tid) { if let Some(st) = t.stack.take() { drop(st); } return Err(e); }
    let mut s = SCHED.lock();
    if t.win_start_count!=0 {
        t.state=State::Blocked;
        s.tasks.insert(tid,t);
        return Ok(tid);
    }
    s.tasks.insert(tid, t); let c = enqueue(&mut s, tid);
    drop(s); kick_cpu(c);
    Ok(tid)
}

/// Create a kernel thread running `f(arg)`.
pub fn spawn_kernel(name: &str, f: extern "C" fn(u64), arg: u64, priority: u8) -> Option<Tid> {
    let stack = kstack::alloc()?;
    let top = stack.top();
    let rsp = top - 72;
    unsafe {
        let p = rsp as *mut u64;
        // r15, r14, r13(arg), r12(fn), rbx, rbp, ret
        p.add(0).write(0); p.add(1).write(0); p.add(2).write(arg); p.add(3).write(f as *const () as u64);
        p.add(4).write(0); p.add(5).write(0); p.add(6).write(hkos_kthread_start as *const () as u64);
    }
    Some(insert_task(Box::new(Task { tid: 0, pid: 0, name: name.into(), rsp, on_cpu: AtomicBool::new(false), stack: Some(stack),
        state: State::Ready, wake_at: 0, priority, cpu_ticks: 0, cr3: crate::mm::paging::kernel_root(), kill: false, quantum: 0, idle: false, fx: None, fs_base: 0, user_gs_base: 0, compat_fs: false, sig_counts: [0; 65], win_last_error: 0, sig_mask: 0, last_cpu: cpu_index(), affinity: u64::MAX, policy: hkos_kernel::sched_policy::SchedPolicy::Normal { prio: priority }, switches: 0, base_priority: priority, native_stop_ack: 0, win_start_count: 0, native_stop_wait: false })))
}

/// Create a user thread that starts by returning through `frame`. With `inherit`, the new
/// thread starts with the caller's live FPU/SSE registers and FS base (fork).
pub fn spawn_user(pid: Pid, name: &str, cr3: u64, frame: TrapFrame, inherit: bool) -> Option<Tid> {
    spawn_user_with(pid, name, cr3, frame, inherit, None, |_| Ok(())).ok()
}
/// As `spawn_user`, with an explicit FS base (TLS) and a hook that runs once the tid is known
/// but before the thread can be scheduled (Linux CLONE_*SETTID semantics).
pub fn spawn_user_with(pid: Pid, name: &str, cr3: u64, frame: TrapFrame, inherit: bool, tls: Option<u64>, prep: impl FnOnce(Tid) -> Result<(), i64>) -> Result<Tid, i64> {
    spawn_user_with_gs(pid, name, cr3, frame, inherit, tls, None, false, prep)
}
pub fn spawn_user_with_gs(pid: Pid, name: &str, cr3: u64, frame: TrapFrame, inherit: bool, tls: Option<u64>, gs: Option<u64>, suspended:bool, prep: impl FnOnce(Tid) -> Result<(), i64>) -> Result<Tid, i64> {
    let mut fx = cpu::FpuState::new(); let mut fs_base = 0;
    let mut user_gs_base = 0;
    if inherit { unsafe { fx.save(); fs_base = cpu::rdmsr(cpu::MSR_FS_BASE); user_gs_base = cpu::rdmsr(cpu::MSR_KERNEL_GS_BASE); } }
    if let Some(t) = tls { fs_base = t; }
    if let Some(t) = gs { user_gs_base = t; }
    let stack = kstack::alloc().ok_or(crate::syscall::ENOMEM)?;
    let top = stack.top();
    let fsz = core::mem::size_of::<TrapFrame>() as u64;
    let faddr = top - fsz;
    let rsp = faddr - 56;
    unsafe {
        (faddr as *mut TrapFrame).write(frame);
        let p = rsp as *mut u64;
        for i in 0..6 { p.add(i).write(0); }
        p.add(6).write(hkos_user_start as *const () as u64);
    }
    let sig_mask = if inherit { let s = SCHED.lock(); let i = cpu_index(); let c = s.current[i]; s.tasks.get(&c).map(|t| t.sig_mask).unwrap_or(0) } else { 0 };
    insert_task_with(Box::new(Task { tid: 0, pid, name: name.into(), rsp, on_cpu: AtomicBool::new(false), stack: Some(stack),
        state: State::Ready, wake_at: 0, priority: PRIO_NORMAL, cpu_ticks: 0, cr3, kill: false, quantum: 0, idle: false, fx: Some(fx), fs_base, user_gs_base, compat_fs: frame.cs == gdt::USER_CS32 as u64 && tls.is_some(), sig_counts: [0; 65], win_last_error: 0, sig_mask, last_cpu: cpu_index(), affinity: u64::MAX, policy: hkos_kernel::sched_policy::SchedPolicy::Normal { prio: PRIO_NORMAL }, switches: 0, base_priority: PRIO_NORMAL, native_stop_ack: 0, win_start_count: suspended as u8, native_stop_wait: false }), prep)
}

pub fn user_frame(rip: u64, rsp: u64, rdi: u64, rsi: u64) -> TrapFrame {
    TrapFrame { rip, rsp, rdi, rsi, cs: gdt::USER_CS as u64, ss: gdt::USER_DS as u64, rflags: 0x202, ..Default::default() }
}

/// Kernel-owned compatibility TLS address, never read from user memory.
pub fn current_compat_teb() -> Option<u64> {
    let s = SCHED.lock(); let i = cpu_index();
    s.tasks.get(&s.current[i]).filter(|t| t.compat_fs).map(|t| t.fs_base)
}
// Taking SCHED disables interrupts. Sample the CPU only after that point:
// otherwise a preempted task may resume on a different CPU and use the old
// CPU's current task for its callbacks, credentials or per-thread state.
pub fn current_tid() -> Tid {
    let s = SCHED.lock();
    s.current[cpu_index()]
}
pub fn win_last_error() -> u32 { let s = SCHED.lock(); let i = cpu_index(); s.tasks.get(&s.current[i]).map(|t| t.win_last_error).unwrap_or(0) }
pub fn set_win_last_error(value: u32) { let mut s = SCHED.lock(); let i = cpu_index(); let tid = s.current[i]; if let Some(t) = s.tasks.get_mut(&tid) { t.win_last_error = value; } }
pub fn current_pid() -> Pid { let s = SCHED.lock(); let i = cpu_index(); let t = s.current[i]; s.tasks.get(&t).map(|t| t.pid).unwrap_or(0) }

/// New work was queued on `target`: wake that CPU if idle, else wake any idle CPU to steal it.
fn kick_cpu(target: usize) {
    if !STARTED.load(Ordering::Relaxed) { return; }
    let me = cpu_index();
    let s = SCHED.lock();
    let mut pick = None;
    if target != me && s.current[target] == s.idle[target] { pick = Some(target); }
    if pick.is_none() && s.current[target] != s.idle[target] {
        for i in 0..percpu::MAX_CPUS { if i != me && online(i) && s.current[i] == s.idle[i] { pick = Some(i); break; } }
    }
    drop(s);
    if let Some(i) = pick { if let Some(c) = percpu::get(i) { apic::send_ipi(c.apic_id, idt::VEC_RESCHED, 0); } }
}

/// Pick the next task and switch to it.
pub fn schedule() { let _ = schedule_switch(); }

/// Return whether this scheduling pass selected another task.
pub fn schedule_switch() -> bool {
    let irq = cpu::interrupts_enabled();
    cpu::disable_interrupts();
    let i = cpu_index();
    let mut s = SCHED.lock();
    let cur = s.current[i];
    let idle = s.idle[i];
    if let Some((requeue_cur, is_rt, p, allowed)) = s.tasks.get_mut(&cur).map(|t| {
        if t.state == State::Running {
            t.state = State::Ready;
            let allowed = t.affinity == u64::MAX || (i < 64 && (t.affinity & (1u64 << i)) != 0);
            (!t.idle, t.policy.is_realtime(), t.priority as usize, allowed)
        } else {
            (false, false, 0, true)
        }
    }) {
        if requeue_cur {
            if !allowed {
                enqueue(&mut s, cur);
            } else if is_rt {
                s.ready_rt[i].push_back(cur);
            } else {
                s.ready[i][p].push_back(cur);
            }
        }
    }
    let mut next = idle;
    let mut busy_rt: Vec<(usize, Tid)> = Vec::new();
    // Real-time tasks run strictly ahead of time-sharing priorities, highest rt_level first.
    let mut best_rt: Option<(usize, Tid, u8)> = None;
    for q in steal_order(i) {
        let len = s.ready_rt[q].len();
        for _ in 0..len {
            let Some(tid) = s.ready_rt[q].pop_front() else { break; };
            let eligible = s.tasks.get(&tid).filter(|t| t.state == State::Ready);
            let Some(t) = eligible else { continue; };
            let aff_ok = t.affinity == u64::MAX || (i < 64 && (t.affinity & (1u64 << i)) != 0);
            if !aff_ok || (tid != cur && t.on_cpu.load(Ordering::Acquire)) {
                busy_rt.push((q, tid));
                continue;
            }
            let lvl = t.policy.rt_level();
            if best_rt.map_or(true, |(_, _, bl)| lvl > bl) {
                if let Some((pq, ptid, _)) = best_rt {
                    s.ready_rt[pq].push_back(ptid);
                }
                best_rt = Some((q, tid, lvl));
            } else {
                s.ready_rt[q].push_back(tid);
            }
        }
    }
    for (q, tid) in busy_rt { s.ready_rt[q].push_back(tid); }
    if let Some((q, tid, _)) = best_rt {
        next = tid;
        if q != i { STEALS.fetch_add(1, Ordering::Relaxed); if node(q) != node(i) { REMOTE_STEALS.fetch_add(1, Ordering::Relaxed); } }
    }
    let mut busy: Vec<(usize, usize, Tid)> = Vec::new();
    // Highest priority first; within a priority, own queue first, then steal.
    if next == idle {
        'pick: for p in 0..PRIORITIES {
            for q in steal_order(i) {
                let len = s.ready[q][p].len();
                for _ in 0..len {
                    let Some(tid) = s.ready[q][p].pop_front() else { break; };
                    // A task that was woken while still switching out on another CPU is not ready to
                    // run here yet. Never spin for it while holding the scheduler lock: that CPU needs
                    // the lock to finish switching out (this was a real deadlock on SMP).
                    let Some(t) = s.tasks.get(&tid).filter(|t| t.state == State::Ready) else { continue; };
                    let aff_ok = t.affinity == u64::MAX || (i < 64 && (t.affinity & (1u64 << i)) != 0);
                    if !aff_ok || (tid != cur && t.on_cpu.load(Ordering::Acquire)) {
                        busy.push((q, p, tid));
                        continue;
                    }
                    next = tid;
                    if q != i { STEALS.fetch_add(1, Ordering::Relaxed); if node(q) != node(i) { REMOTE_STEALS.fetch_add(1, Ordering::Relaxed); } }
                    break 'pick;
                }
            }
        }
    }
    let retry = !busy.is_empty();
    for (q, p, tid) in busy.into_iter().rev() { s.ready[q][p].push_front(tid); }
    if retry { percpu::current().need_resched.store(true, Ordering::Relaxed); }
    let nt = s.tasks.get_mut(&next).unwrap();
    nt.state = State::Running; nt.quantum = 0; nt.last_cpu = i; nt.switches += 1;
    if next == cur { drop(s); if irq { cpu::enable_interrupts(); } return false; }
    debug_assert!(!nt.on_cpu.load(Ordering::Acquire));
    nt.on_cpu.store(true, Ordering::Release);
    let new_rsp = nt.rsp; let new_cr3 = nt.cr3;
    let new_fx = nt.fx.as_deref().map(|f| f as *const cpu::FpuState); let new_fs = nt.fs_base; let compat_fs = nt.compat_fs; let new_gs = nt.user_gs_base;
    if let Some(st) = &nt.stack { percpu::set_kernel_stack(st.top()); }
    s.current[i] = next;
    let ct = s.tasks.get_mut(&cur).unwrap();
    let old_rsp = &mut ct.rsp as *mut u64; let old_on = &ct.on_cpu as *const AtomicBool;
    // Eager FPU/SSE + TLS switch (kernel code is soft-float and never touches these registers).
    unsafe {
        if let Some(f) = ct.fx.as_deref_mut() { if ct.state != State::Dead { f.save(); if !ct.compat_fs { ct.fs_base = cpu::rdmsr(cpu::MSR_FS_BASE); } ct.user_gs_base = cpu::rdmsr(cpu::MSR_KERNEL_GS_BASE); } }
        if let Some(f) = new_fx { (*f).restore(); }
        gdt::switch_fs(new_fs, compat_fs);
        // While in kernel mode SWAPGS has put the user GS value in KERNEL_GS_BASE.
        cpu::wrmsr(cpu::MSR_KERNEL_GS_BASE, new_gs);
    }
    if cpu::cr3() != new_cr3 { unsafe { cpu::set_cr3(new_cr3); } }
    SWITCHES.fetch_add(1, Ordering::Relaxed);
    drop(s);
    unsafe { hkos_switch(old_rsp, new_rsp, old_on); }
    if irq { cpu::enable_interrupts(); }
    true
}

pub fn yield_now() { schedule(); }

/// Mark the current task blocked (optionally with a timeout in ticks).
/// The caller must already be registered with whatever will wake it.
pub fn prepare_block(timeout_ticks: Option<u64>) {
    let i = cpu_index();
    let mut s = SCHED.lock();
    mark_current_blocked(&mut s, i, timeout_ticks);
}
/// Atomically check for termination or an unblocked signal before blocking.
/// Returns false without blocking when an interrupt is already pending.
pub fn prepare_block_if_uninterrupted(timeout_ticks: Option<u64>) -> bool {
    let i = cpu_index();
    let mut s = SCHED.lock();
    let cur = s.current[i];
    let t = s.tasks.get(&cur).unwrap();
    if t.kill || crate::signal::deliverable_mask(&t.sig_counts, t.sig_mask) != 0 { return false; }
    mark_current_blocked(&mut s, i, timeout_ticks);
    true
}
fn mark_current_blocked(s: &mut Sched, i: usize, timeout_ticks: Option<u64>) {
    let cur = s.current[i];
    let wake_at = timeout_ticks.map(|n| crate::time::ticks().saturating_add(n.max(1))).unwrap_or(0);
    {
        let t = s.tasks.get_mut(&cur).unwrap();
        if t.idle { return; }
        t.native_stop_wait = false;
        t.native_stop_ack = 0;
        t.state = State::Blocked;
        t.wake_at = wake_at;
    }
    if timeout_ticks.is_some() { s.sleeping.push(cur); }
}
pub fn block(timeout_ticks: Option<u64>) { prepare_block(timeout_ticks); schedule(); }
/// A Windows sleep must not re-block after process termination wakes it.
/// Serialize the last kill check with kill_process_threads to avoid a lost wake.
pub fn win_sleep_unless_killed(ms: Option<u64>) -> bool {
    let ticks = ms.map(crate::time::ms_to_ticks);
    let i = cpu_index();
    let mut s = SCHED.lock();
    let tid = s.current[i];
    if s.tasks.get(&tid).is_none_or(|t| t.kill) { return false; }
    mark_current_blocked(&mut s, i, ticks);
    drop(s);
    schedule();
    true
}

pub fn sleep_ms(ms: u64) { block(Some(crate::time::ms_to_ticks(ms))); }

// Only a newly created suspended thread can be nested here. Do not
// freeze a running thread in a kernel critical section.
pub fn win_start_control(pid:Pid,tid:Tid,resume:bool)->Option<u64>{
    let mut s=SCHED.lock();
    let t=s.tasks.get_mut(&tid)?;
    if t.pid!=pid || t.kill || t.state==State::Dead {return None}
    let old=t.win_start_count;
    if !resume {
        if old==0 || old>=127 {return None}
        t.win_start_count+=1;
    } else if old!=0 {
        t.win_start_count-=1;
        if old==1 {
            t.state=State::Ready;
            let c=enqueue(&mut s,tid);
            drop(s);
            kick_cpu(c);
        }
    }
    Some(old as u64)
}

pub fn wake(tid: Tid) { wake_impl(tid, false); }
/// Only policy transitions and termination may bypass a native stop wait.
fn wake_impl(tid: Tid, force: bool) {
    let mut s = SCHED.lock();
    if let Some(t) = s.tasks.get_mut(&tid) {
        if t.state == State::Blocked && (t.kill || (t.win_start_count==0 && (force || !t.native_stop_wait))) { t.state = State::Ready; let c = enqueue(&mut s, tid); drop(s); kick_cpu(c); }
    }
}

// Aggregate sampled CPU time across all processors, including exited tasks.
// Updates and snapshots are serialized by SCHED.
static SYSTEM_TICKS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
pub fn system_ticks() -> [u64; 3] {
    let _guard = SCHED.lock();
    core::array::from_fn(|i| SYSTEM_TICKS[i].load(Ordering::Relaxed))
}

/// Timer hook: accounting, sleeper wakeups, quantum expiry.
pub fn on_tick(from_user: bool) {
    if !STARTED.load(Ordering::Relaxed) || !percpu::ready() { return; }
    let i = percpu::index();
    crate::watchdog::pet(i);
    if i == 0 {
        let now_ticks = crate::time::ticks();
        crate::watchdog::on_tick(now_ticks);
        crate::power_state::on_tick(now_ticks);
    }
    let mut s = SCHED.lock();
    let cur = s.current[i];
    let mut expired = false; let mut pid = 0;
    if let Some(t) = s.tasks.get_mut(&cur) {
        if t.idle { percpu::current().idle_ticks.fetch_add(1, Ordering::Relaxed); }
        let counter = &SYSTEM_TICKS[if t.idle { 0 } else if from_user { 2 } else { 1 }];
        counter.store(counter.load(Ordering::Relaxed).wrapping_add(1), Ordering::Relaxed);
        t.cpu_ticks += 1; t.quantum += 1; pid = t.pid;
        if t.quantum >= QUANTUM_TICKS { expired = true; }
    }
    let mut woke_other = false;
    if i == 0 && !s.sleeping.is_empty() {
        let now = crate::time::ticks();
        let mut k = 0;
        while k < s.sleeping.len() {
            let tid = s.sleeping[k];
            let due = match s.tasks.get(&tid) { Some(t) => t.state != State::Blocked || t.wake_at <= now, None => true };
            if due {
                s.sleeping.swap_remove(k);
                let ready = if let Some(t) = s.tasks.get_mut(&tid) { if t.state == State::Blocked && t.wake_at != 0 { t.state = State::Ready; true } else { false } } else { false };
                if ready { let c = enqueue(&mut s, tid); if c != i { woke_other = true; } }
            } else { k += 1; }
        }
    }
    let mine = qlen(&s, i) > 0;
    let on_idle = cur == s.idle[i];
    let has_work = mine || (on_idle && (0..percpu::MAX_CPUS).any(|k| qlen(&s, k) > 0));
    let others_idle = woke_other;
    drop(s);
    if others_idle { for k in 1..percpu::MAX_CPUS { if online(k) { if let Some(c) = percpu::get(k) { apic::send_ipi(c.apic_id, idt::VEC_RESCHED, 0); } } } }
    if pid != 0 { crate::process::account_tick(pid); }
    if (expired && has_work) || (on_idle && has_work) { percpu::current().need_resched.store(true, Ordering::Relaxed); }
}

/// Check native stop policy before first entry and subsequent user returns.
pub(crate) fn native_user_checkpoint() {
    if current_killed() { exit_current(-9); }
    if let Some(p) = crate::process::current() {
        loop {
            let epoch = crate::process::native_stop_epoch(&p);
            set_native_stop_ack(epoch);
            if epoch == 0 { break; }
            if current_killed() { exit_current(-9); }
            // Publish the blocked state before rechecking the policy. A resume
            // before publication is observed by the recheck; a later resume
            // wakes the published task. Never hold the scheduler lock across
            // the process policy lookup.
            let tid = current_tid();
            prepare_native_stop_block(epoch);
            if crate::process::native_stop_epoch(&p) != epoch || current_killed() {
                wake_impl(tid, true);
            }
            schedule();
            set_native_stop_ack(0);
        }
    }
    if current_killed() { exit_current(-9); }
}

/// Called on every trap/syscall return: deliver kills and honour preemption.
pub fn on_trap_exit(frame: &mut TrapFrame) {
    if !STARTED.load(Ordering::Relaxed) || !percpu::ready() { return; }
    if frame.from_user() {
        let kill = { let i = percpu::index(); let s = SCHED.lock(); let c = s.current[i]; s.tasks.get(&c).map(|t| t.kill).unwrap_or(false) };
        if kill { exit_current(-9); }
        native_user_checkpoint();
        deliver_signal(frame);
    }
    let c = percpu::current();
    if frame.rflags & (1 << 9) != 0 && c.need_resched.swap(false, Ordering::Relaxed) { schedule(); }
    if frame.from_user() { native_user_checkpoint(); }
    if frame.from_user() && frame.cs == gdt::USER_CS32 as u64 {
        let irq = cpu::interrupts_enabled(); cpu::disable_interrupts();
        if let Some(base) = current_compat_teb() { unsafe { gdt::switch_fs(base, true); } }
        if irq { cpu::enable_interrupts(); }
    }
}

/// Terminate the current thread.
pub fn exit_current(code: i64) -> ! {
    // Pin the current CPU before reading its task ID. A preemption between
    // cpu_index() and lock acquisition could mark a different task dead.
    let (tid, pid) = { let s = SCHED.lock(); let i = cpu_index(); let c = s.current[i]; (c, s.tasks.get(&c).map(|t| t.pid).unwrap_or(0)) };
    if pid != 0 { crate::process::thread_exited(pid, tid, code); }
    cpu::disable_interrupts();
    {
        let mut s = SCHED.lock();
        if let Some(t) = s.tasks.get_mut(&tid) {
            t.state = State::Dead;
            let old_pol = t.policy;
            t.policy = hkos_kernel::sched_policy::SchedPolicy::Normal { prio: t.priority };
            s.rt_guard.release(old_pol);
        }
        s.dead.push(tid);
        // Leave the process address space so its tables can be freed.
        let k = crate::mm::paging::kernel_root();
        if let Some(t) = s.tasks.get_mut(&tid) { t.cr3 = k; }
        unsafe { cpu::set_cr3(k); }
    }
    schedule();
    unreachable!("dead task rescheduled");
}

/// Free dead tasks whose stacks are no longer in use.
pub fn reap() {
    let mut freed: Vec<(Box<Task>, Pid)> = Vec::new();
    {
        let Some(mut s) = SCHED.try_lock() else { return; };
        let mut k = 0;
        while k < s.dead.len() {
            let tid = s.dead[k];
            let off = s.tasks.get(&tid).map(|t| !t.on_cpu.load(Ordering::Acquire)).unwrap_or(true);
            if off { s.dead.swap_remove(k); if let Some(t) = s.tasks.remove(&tid) { let pid = t.pid; freed.push((t, pid)); } } else { k += 1; }
        }
    }
    for (mut t, pid) in freed {
        if let Some(st) = t.stack.take() { kstack::free(st); }
        if pid != 0 { crate::process::thread_reaped(pid, t.tid); }
    }
}

/// Request termination of every thread of `pid` (delivered at next trap exit).
pub fn kill_process_threads(pid: Pid) -> usize {
    let mut s = SCHED.lock(); let mut n = 0; let mut wake = Vec::new();
    for (tid, t) in s.tasks.iter_mut() { if t.pid == pid && t.state != State::Dead { t.kill = true; n += 1; if t.state == State::Blocked { wake.push(*tid); } } }
    drop(s);
    for t in wake { wake_killed(t); }
    n
}
/// Mark every other thread of `pid` for termination (Linux execve).
pub fn kill_other_threads(pid: Pid, keep: Tid) -> usize {
    let mut s = SCHED.lock(); let mut n = 0; let mut wake = Vec::new();
    for (tid, t) in s.tasks.iter_mut() { if t.pid == pid && *tid != keep && t.state != State::Dead { t.kill = true; n += 1; if t.state == State::Blocked { wake.push(*tid); } } }
    drop(s);
    for t in wake { wake_killed(t); }
    n
}
/// Number of live threads of `pid` other than `keep`.
pub fn other_threads_alive(pid: Pid, keep: Tid) -> usize { SCHED.lock().tasks.iter().filter(|(k, t)| t.pid == pid && **k != keep && t.state != State::Dead).count() }
fn wake_killed(tid: Tid) { wake(tid) }
/// Owner of a live, non-idle thread. Dead tasks may remain until reaped.
pub fn live_thread_owner(tid: Tid) -> Option<Pid> {
    SCHED.lock().tasks.get(&tid).filter(|t| t.state != State::Dead && !t.idle).map(|t| t.pid)
}

/// Update a live user task label without allowing cross-process changes.
pub fn set_user_task_name(pid: Pid, tid: Tid, name: String) -> bool {
    let mut s = SCHED.lock();
    match s.tasks.get_mut(&tid) {
        Some(t) if pid != 0 && t.pid == pid && t.state != State::Dead => { t.name = name; true }
        _ => false,
    }
}
pub fn user_task_name(pid: Pid, tid: Tid) -> Option<String> {
    SCHED.lock().tasks.get(&tid).filter(|t| pid != 0 && t.pid == pid && t.state != State::Dead).map(|t| t.name.clone())
}

pub fn current_killed() -> bool { let s = SCHED.lock(); let i = cpu_index(); let c = s.current[i]; s.tasks.get(&c).map(|t| t.kill).unwrap_or(false) }
pub fn set_current_cr3(cr3: u64) { let mut s = SCHED.lock(); let i = cpu_index(); let c = s.current[i]; if let Some(t) = s.tasks.get_mut(&c) { t.cr3 = cr3; } }

pub struct TaskInfo { pub tid: Tid, pub pid: Pid, pub name: String, pub state: State, pub ticks: u64, pub cpu: Option<usize> }
pub fn list() -> Vec<TaskInfo> {
    let s = SCHED.lock();
    s.tasks.values().map(|t| TaskInfo { tid: t.tid, pid: t.pid, name: t.name.clone(), state: t.state, ticks: t.cpu_ticks,
        cpu: s.current.iter().position(|&c| c == t.tid && t.state == State::Running) }).collect()
}
/// Live user tasks across all application personalities, excluding kernel and idle tasks.
pub fn user_task_count() -> usize {
    SCHED.lock().tasks.values().filter(|t| t.pid != 0 && t.state != State::Dead).count()
}
pub fn ready_count() -> usize { let s = SCHED.lock(); (0..percpu::MAX_CPUS).map(|i| qlen(&s, i)).sum() }

/// Idle loop for every CPU.
pub fn idle_loop() -> ! {
    loop {
        crate::watchdog::pet(cpu_index());
        reap();
        if percpu::current().need_resched.swap(false, Ordering::Relaxed) || ready_count() > 0 { schedule(); }
        cpu::enable_and_halt();
    }
}

/// AP entry into scheduling after platform init.
pub fn ap_enter() -> ! {
    init_cpu_idle();
    apic::start_timer(crate::time::HZ);
    percpu::current().online.store(true, Ordering::SeqCst);
    percpu::ONLINE.fetch_add(1, Ordering::SeqCst);
    percpu::record_topology();
    cpu::enable_interrupts();
    idle_loop()
}

/// Wait queue: tasks register under the protected resource's lock, then block.
pub struct WaitQueue { q: SpinLock<VecDeque<Tid>> }
impl WaitQueue {
    pub const fn new() -> Self { Self { q: SpinLock::new(VecDeque::new()) } }
    /// Register the current task and mark it blocked; call `schedule()` after
    /// releasing the resource lock.
    pub fn prepare(&self, timeout_ticks: Option<u64>) { let tid = current_tid(); self.q.lock().push_back(tid); prepare_block(timeout_ticks); }
    pub fn wake_one(&self) { if let Some(t) = self.q.lock().pop_front() { wake(t); } }
    pub fn wake_all(&self) { let v: Vec<Tid> = self.q.lock().drain(..).collect(); for t in v { wake(t); } }
    pub fn remove(&self, tid: Tid) { self.q.lock().retain(|&t| t != tid); }
}

// ---- Signals ----------------------------------------------------------------
/// Native HKOS signals are 1..31; Linux processes also use real-time signals 32..64.
pub const NSIG: u32 = 32;
pub const LINUX_NSIG: u32 = 65;
pub const SIGKILL: u32 = 9;

/// Maximum queued instances of one signal per thread.
pub const SIG_QUEUE_MAX: u8 = 64;

/// Queue `sig` for `pid`: the first live thread that does not block it, else the first thread.
/// Err(true) = queue full, Err(false) = no such process thread.
pub fn signal_process(pid: Pid, sig: u32) -> Result<(), bool> {
    let mut s = SCHED.lock();
    let mut cand = None;
    for (k, t) in s.tasks.iter() {
        if t.pid != pid || t.state == State::Dead || t.idle { continue; }
        if t.sig_mask & (1u128 << sig) == 0 { cand = Some(*k); break; }
        if cand.is_none() { cand = Some(*k); }
    }
    let Some(tid) = cand else { return Err(false); };
    let t = s.tasks.get_mut(&tid).unwrap();
    if t.sig_counts[sig as usize] >= SIG_QUEUE_MAX { return Err(true); }
    t.sig_counts[sig as usize] += 1;
    let wake_it = t.state == State::Blocked && t.sig_mask & (1u128 << sig) == 0;
    drop(s);
    if wake_it { wake(tid); }
    Ok(())
}

/// Dequeue the lowest unblocked pending signal; returns (sig, mask before delivery).
pub(crate) fn take_signal() -> Option<(u32, u128)> {
    let mut s = SCHED.lock(); let i = cpu_index(); let c = s.current[i];
    let t = s.tasks.get_mut(&c)?;
    let n = (1..LINUX_NSIG).find(|&n| t.sig_counts[n as usize] > 0 && t.sig_mask & (1u128 << n) == 0)?;
    t.sig_counts[n as usize] -= 1;
    let old = t.sig_mask; t.sig_mask |= 1u128 << n; // block it while its handler runs
    Some((n, old))
}

/// SIGPROCMASK: how 0 = block, 1 = unblock, 2 = set. Returns the previous mask. SIGKILL cannot be blocked.
pub fn sigprocmask(how: u64, set: u128) -> Result<u128, i64> {
    let mut s = SCHED.lock(); let i = cpu_index(); let c = s.current[i];
    let t = s.tasks.get_mut(&c).ok_or(crate::syscall::ESRCH)?;
    let old = t.sig_mask;
    t.sig_mask = match how { 0 => old | set, 1 => old & !set, 2 => set, _ => return Err(crate::syscall::EINVAL) } & !(1u128 << SIGKILL) & !(1u128 << 19) & !1;
    Ok(old)
}
pub fn set_mask(m: u128) { let mut s = SCHED.lock(); let i = cpu_index(); let c = s.current[i]; if let Some(t) = s.tasks.get_mut(&c) { t.sig_mask = m & !(1u128 << SIGKILL) & !(1u128 << 19) & !1; } }
/// Pending signals the current thread does not block (interrupts blocking Linux calls).
pub fn deliverable_signals() -> u128 {
    let s = SCHED.lock(); let i = cpu_index(); let c = s.current[i];
    s.tasks.get(&c).map(|t| crate::signal::deliverable_mask(&t.sig_counts, t.sig_mask)).unwrap_or(0)
}
pub fn current_sig_mask() -> u128 { let s = SCHED.lock(); let i = cpu_index(); let c = s.current[i]; s.tasks.get(&c).map(|t| t.sig_mask).unwrap_or(0) }
pub fn pending_signals() -> u128 {
    let s = SCHED.lock(); let i = cpu_index(); let c = s.current[i];
    s.tasks.get(&c).map(|t| (0..65).filter(|&n| t.sig_counts[n] > 0).fold(0u128, |m, n| m | 1u128 << n)).unwrap_or(0)
}
/// sigtimedwait: dequeue the lowest pending signal in `set` (blocked or not) without running a handler.
pub fn take_signal_in(set: u128) -> Option<u32> {
    let mut s = SCHED.lock(); let i = cpu_index(); let c = s.current[i];
    let t = s.tasks.get_mut(&c)?;
    let n = (1..LINUX_NSIG).find(|&n| t.sig_counts[n as usize] > 0 && set & (1u128 << n) != 0)?;
    t.sig_counts[n as usize] -= 1; Some(n)
}

/// On return to user mode: run the handler for one pending signal by pushing the
/// interrupted frame (and the pre-delivery mask) onto the user stack and entering
/// `handler(sig, saved_frame)`. Without a handler a signal terminates the process.
fn deliver_signal(frame: &mut TrapFrame) {
    let Some((sig, old_mask)) = take_signal() else { return; };
    let pid = current_pid();
    let Some(p) = crate::process::get(pid) else { return; };
    if p.linux.lock().is_some() { drop(p); crate::linux::deliver_signal(frame, sig, old_mask); return; }
    let handler = p.sig_handlers.lock()[sig as usize];
    if handler == 0 {
        crate::audit::log(&alloc::format!("pid {} terminated by signal {}", pid, sig));
        { let mut st = p.state.lock(); if *st == crate::process::PState::Running { *st = crate::process::PState::Exited(-(sig as i64)); } }
        drop(p);
        kill_process_threads(pid);
        exit_current(-(sig as i64));
    }
    let fsz = core::mem::size_of::<TrapFrame>() as u64;
    let saved = (frame.rsp.wrapping_sub(128 + fsz + 16)) & !15; // skip the System V red zone
    let bytes = unsafe { core::slice::from_raw_parts(frame as *const TrapFrame as *const u8, fsz as usize) };
    let ok = { let mut sp = p.space.lock();
        sp.copy_out(saved, bytes) && sp.copy_out(saved + fsz, &((old_mask & 0xFFFF_FFFF) as u64).to_le_bytes()) && sp.copy_out(saved - 8, &0u64.to_le_bytes()) };
    if !ok {
        // Unusable stack: the process cannot take the signal.
        drop(p); kill_process_threads(pid); exit_current(-(sig as i64));
    }
    frame.rip = handler; frame.rdi = sig as u64; frame.rsi = saved; frame.rsp = saved - 8;
}

/// SIGRETURN: restore the frame saved by `deliver_signal`, keeping it in user mode.
pub fn sigreturn(frame: &mut TrapFrame, saved: u64) -> Result<u64, i64> {
    let p = crate::process::get(current_pid()).ok_or(crate::syscall::ESRCH)?;
    let fsz = core::mem::size_of::<TrapFrame>();
    let mut b = alloc::vec![0u8; fsz + 8];
    if !p.space.lock().copy_in(saved, &mut b) { return Err(crate::syscall::EFAULT); }
    let mask = (u64::from_le_bytes(b[fsz..fsz + 8].try_into().unwrap()) & 0xFFFF_FFFF) as u128;
    let mut f: TrapFrame = unsafe { core::ptr::read_unaligned(b.as_ptr() as *const TrapFrame) };
    if !crate::mm::vmm::in_user(f.rip) { return Err(crate::syscall::EFAULT); }
    f.cs = gdt::USER_CS as u64; f.ss = gdt::USER_DS as u64;
    f.rflags = (f.rflags & 0xCD5) | 0x202; // arithmetic flags + DF only; IF forced on, IOPL 0
    *frame = f;
    set_mask(mask);
    Ok(frame.rax)
}

/// Set the calling thread's FS base (thread-local storage pointer).
pub fn set_fs_base(v: u64) -> Result<u64, i64> {
    if !crate::mm::vmm::in_user(v) && v != 0 { return Err(crate::syscall::EFAULT); }
    let mut s = SCHED.lock(); let i = cpu_index(); let c = s.current[i];
    if let Some(t) = s.tasks.get_mut(&c) { if t.compat_fs { return Err(-22); } t.fs_base = v; }
    unsafe { cpu::wrmsr(cpu::MSR_FS_BASE, v); }
    Ok(0)
}

/// Set the user GS base, not the active kernel per-CPU GS base.
/// Syscall entry has already executed SWAPGS.
pub fn set_user_gs_base(v: u64) -> Result<u64, i64> {
    if v != 0 && !crate::mm::vmm::in_user(v) { return Err(crate::syscall::EFAULT); }
    let mut s = SCHED.lock(); let i = cpu_index(); let c = s.current[i];
    if let Some(t) = s.tasks.get_mut(&c) { t.user_gs_base = v; }
    unsafe { cpu::wrmsr(cpu::MSR_KERNEL_GS_BASE, v); }
    Ok(0)
}

// ---- Priorities and inheritance ----------------------------------------------
/// (effective, base) priority of a task.
pub fn priority_of(tid: Tid) -> Option<(u8, u8, Pid)> { SCHED.lock().tasks.get(&tid).map(|t| (t.priority, t.base_priority, t.pid)) }

/// Change a task's effective priority, moving it between run queues if it is waiting to run.
pub fn set_effective_priority(tid: Tid, prio: u8) {
    let prio = prio.min(PRIO_IDLE_WORK);
    let mut s = SCHED.lock();
    let Some(t) = s.tasks.get_mut(&tid) else { return; };
    if t.idle || t.priority == prio { return; }
    let old = t.priority as usize; t.priority = prio;
    let ready = t.state == State::Ready;
    if ready {
        for q in 0..percpu::MAX_CPUS {
            if let Some(pos) = s.ready[q][old].iter().position(|&x| x == tid) { s.ready[q][old].remove(pos); s.ready[q][prio as usize].push_back(tid); break; }
        }
    }
}
/// Set the calling thread's base priority; inherited boosts above it are kept.
pub fn set_base_priority(prio: u8, boost_floor: u8) {
    let tid = current_tid();
    { let mut s = SCHED.lock(); if let Some(t) = s.tasks.get_mut(&tid) { t.base_priority = prio; } }
    set_effective_priority(tid, prio.min(boost_floor));
}

/// Set CPU affinity mask for `tid` (validates at least one online CPU is allowed).
pub fn set_affinity(tid: Tid, mask: u64) -> Result<(), i64> {
    let online_m = online_mask();
    if !hkos_kernel::sched_policy::CpuMask(mask).is_valid_for(online_m) {
        return Err(crate::syscall::EINVAL);
    }
    let need_kick = {
        let mut s = SCHED.lock();
        let Some(t) = s.tasks.get_mut(&tid) else { return Err(crate::syscall::ESRCH); };
        if t.idle || t.state == State::Dead { return Err(crate::syscall::EINVAL); }
        t.affinity = mask;
        let running_cpu = s.current.iter().position(|&c| c == tid);
        running_cpu.filter(|&c| c < 64 && (mask & (1u64 << c)) == 0)
    };
    if let Some(c) = need_kick {
        if c == cpu_index() {
            schedule();
        } else if let Some(pc) = percpu::get(c) {
            apic::send_ipi(pc.apic_id, idt::VEC_RESCHED, 0);
        }
    }
    Ok(())
}

pub fn get_affinity(tid: Tid) -> Option<u64> {
    let mask = online_mask();
    SCHED.lock().tasks.get(&tid).map(|t| t.affinity & mask)
}

pub fn set_sched_policy(tid: Tid, policy: hkos_kernel::sched_policy::SchedPolicy) -> Result<(), i64> {
    if !policy.validate() { return Err(crate::syscall::EINVAL); }
    let mut s = SCHED.lock();
    let old = match s.tasks.get(&tid) {
        Some(t) if !t.idle && t.state != State::Dead => t.policy,
        Some(_) => return Err(crate::syscall::EINVAL),
        None => return Err(crate::syscall::ESRCH),
    };
    if !s.rt_guard.admit(old, policy) {
        return Err(crate::syscall::EAGAIN);
    }
    let was_rt = old.is_realtime();
    let is_rt = policy.is_realtime();
    let old_prio = s.tasks.get(&tid).map(|t| t.priority as usize).unwrap_or(1);
    let new_prio = match policy {
        hkos_kernel::sched_policy::SchedPolicy::Normal { prio } => prio,
        _ => PRIO_UI,
    };
    let t = s.tasks.get_mut(&tid).unwrap();
    t.policy = policy;
    t.base_priority = new_prio;
    t.priority = new_prio;
    let ready = t.state == State::Ready;
    if ready && (was_rt != is_rt || (!is_rt && old_prio != new_prio as usize)) {
        if was_rt {
            for q in 0..percpu::MAX_CPUS {
                if let Some(pos) = s.ready_rt[q].iter().position(|&x| x == tid) { s.ready_rt[q].remove(pos); break; }
            }
        } else {
            for q in 0..percpu::MAX_CPUS {
                if let Some(pos) = s.ready[q][old_prio].iter().position(|&x| x == tid) { s.ready[q][old_prio].remove(pos); break; }
            }
        }
        let c = enqueue(&mut s, tid);
        drop(s);
        kick_cpu(c);
    }
    Ok(())
}

pub fn get_sched_policy(tid: Tid) -> Option<hkos_kernel::sched_policy::SchedPolicy> {
    SCHED.lock().tasks.get(&tid).map(|t| t.policy)
}

pub fn rt_utilization_ppm10k() -> u64 {
    SCHED.lock().rt_guard.utilization_ppm10k()
}

fn set_native_stop_ack(epoch: u64) {
    let mut s = SCHED.lock(); let i = cpu_index(); let tid = s.current[i];
    if let Some(t) = s.tasks.get_mut(&tid) { t.native_stop_ack = epoch; t.native_stop_wait = false; }
}
/// Publish the checkpoint wait reason and blocked state under one lock.
fn prepare_native_stop_block(epoch: u64) {
    let i = cpu_index();
    let mut s = SCHED.lock();
    let tid = s.current[i];
    if let Some(t) = s.tasks.get_mut(&tid) {
        if t.idle { return; }
        t.native_stop_ack = epoch;
        t.native_stop_wait = true;
        t.state = State::Blocked;
        t.wake_at = 0;
    }
}
/// Prompt CPUs currently executing a group member to reach a trap boundary.
/// Do not wake unrelated blocked syscalls or hold SCHED while sending IPIs.
pub fn nudge_native_stop(pid: Pid) {
    let me = cpu_index();
    let targets: Vec<usize> = {
        let s = SCHED.lock();
        (0..percpu::MAX_CPUS).filter(|&i| i != me && online(i)
            && s.tasks.get(&s.current[i]).map_or(false, |t| t.pid == pid && !t.idle && t.state != State::Dead)).collect()
    };
    for i in targets {
        if let Some(c) = percpu::get(i) { apic::send_ipi(c.apic_id, idt::VEC_RESCHED, 0); }
    }
}
/// Wake only tasks blocked at a native suspension checkpoint.
pub fn wake_native_suspended(pid: Pid) {
    let mut s = SCHED.lock();
    let tids: Vec<Tid> = s.tasks.iter().filter(|(_, t)| t.pid == pid && t.native_stop_wait && t.native_stop_ack != 0 && t.state == State::Blocked)
        .map(|(tid, _)| *tid).collect();
    let mut targets = Vec::new();
    for tid in tids {
        if let Some(t) = s.tasks.get_mut(&tid) { t.state = State::Ready; }
        targets.push(enqueue(&mut s, tid));
    }
    drop(s);
    for cpu in targets { kick_cpu(cpu); }
}
pub fn native_stop_counts(pids: &[Pid], epoch: u64, parked_only: bool) -> (u64,u64) {
    let s = SCHED.lock(); let mut live = 0; let mut ack = 0;
    for t in s.tasks.values() {
        if t.state == State::Dead || !pids.contains(&t.pid) { continue; }
        live += 1;
        if epoch != 0 && t.native_stop_ack == epoch
            && (!parked_only || (t.native_stop_wait && t.state == State::Blocked && !t.on_cpu.load(Ordering::Acquire))) { ack += 1; }
    }
    (live,ack)
}
