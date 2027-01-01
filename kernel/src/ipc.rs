// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Message channels (bidirectional, bounded) and futexes.
use crate::sched::{self, Pid, Tid, WaitQueue};
use crate::sync::SpinLock;
use alloc::{collections::{BTreeMap, VecDeque}, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering};

pub const MAX_MESSAGE: usize = 4096;
pub const MAX_QUEUED: usize = 64;

struct Side { queue: SpinLock<VecDeque<Vec<u8>>>, readers: WaitQueue }
pub struct Channel { sides: [Side; 2], closed: [AtomicBool; 2] }
pub struct Endpoint { chan: Arc<Channel>, side: usize }

pub fn channel_pair() -> (Arc<Endpoint>, Arc<Endpoint>) {
    let c = Arc::new(Channel {
        sides: [Side { queue: SpinLock::new(VecDeque::new()), readers: WaitQueue::new() }, Side { queue: SpinLock::new(VecDeque::new()), readers: WaitQueue::new() }],
        closed: [AtomicBool::new(false), AtomicBool::new(false)],
    });
    (Arc::new(Endpoint { chan: c.clone(), side: 0 }), Arc::new(Endpoint { chan: c, side: 1 }))
}

impl Endpoint {
    pub fn send(&self, msg: Vec<u8>) -> Result<(), i64> {
        if msg.len() > MAX_MESSAGE { return Err(crate::syscall::EINVAL); }
        let peer = 1 - self.side;
        if self.chan.closed[peer].load(Ordering::Acquire) { return Err(crate::syscall::EPIPE); }
        let s = &self.chan.sides[peer];
        { let mut q = s.queue.lock(); if q.len() >= MAX_QUEUED { return Err(crate::syscall::EAGAIN); } q.push_back(msg); }
        s.readers.wake_all();
        Ok(())
    }
    /// Blocking receive. `timeout` in ticks (None = forever).
    pub fn recv(&self, timeout: Option<u64>) -> Result<Vec<u8>, i64> {
        let s = &self.chan.sides[self.side];
        let deadline = timeout.map(|t| crate::time::ticks() + t);
        loop {
            {
                let mut q = s.queue.lock();
                if let Some(m) = q.pop_front() { return Ok(m); }
                if self.chan.closed[1 - self.side].load(Ordering::Acquire) { return Err(crate::syscall::EPIPE); }
                if let Some(d) = deadline { if crate::time::ticks() >= d { return Err(crate::syscall::ETIMEDOUT); } }
                s.readers.prepare(deadline.map(|d| d.saturating_sub(crate::time::ticks()).max(1)));
            }
            sched::schedule();
            if sched::current_killed() { s.readers.remove(sched::current_tid()); return Err(crate::syscall::EINTR); }
        }
    }
}
impl Drop for Endpoint {
    fn drop(&mut self) { self.chan.closed[self.side].store(true, Ordering::Release); self.chan.sides[1 - self.side].readers.wake_all(); }
}

type FutexMap = BTreeMap<(Pid, u64), VecDeque<(Tid, u32)>>;
static FUTEX: SpinLock<FutexMap> = SpinLock::new(BTreeMap::new());

fn futex_has_waiter(map: &FutexMap, pid: Pid, tid: Tid) -> bool {
    map.iter().any(|(&(owner, _), q)| owner == pid && q.iter().any(|&(waiter, _)| waiter == tid))
}

fn futex_remove_waiter(map: &mut FutexMap, pid: Pid, tid: Tid) {
    map.retain(|&(owner, _), q| {
        if owner == pid {
            q.retain(|&(waiter, _)| waiter != tid);
        }
        !q.is_empty()
    });
}

/// Block if *addr == expected. Returns 0 on wake, -EAGAIN on mismatch, -ETIMEDOUT.
pub fn futex_wait(pid: Pid, addr: u64, expected: u32, timeout: Option<u64>, read: impl FnOnce() -> Option<u32>) -> i64 {
    futex_wait_mask(pid, addr, expected, timeout, u32::MAX, read)
}
pub fn futex_wait_mask(pid: Pid, addr: u64, expected: u32, timeout: Option<u64>, mask: u32, read: impl FnOnce() -> Option<u32>) -> i64 {
    if mask == 0 { return crate::syscall::EINVAL; }
    let tid = sched::current_tid();
    let deadline = {
        let mut map = FUTEX.lock();
        match read() { None => return crate::syscall::EFAULT, Some(v) if v != expected => return crate::syscall::EAGAIN, _ => {} }
        if timeout == Some(0) { return crate::syscall::ETIMEDOUT; }
        map.entry((pid, addr)).or_default().push_back((tid, mask));
        let deadline = timeout.map(|ticks| crate::time::ticks().saturating_add(ticks.max(1)));
        if !sched::prepare_block_if_uninterrupted(timeout) {
            futex_remove_waiter(&mut map, pid, tid);
            return crate::syscall::EINTR;
        }
        deadline
    };
    loop {
        sched::schedule();
        let mut map = FUTEX.lock();
        if !futex_has_waiter(&map, pid, tid) { return 0; }
        let remaining = deadline.map(|at| at.saturating_sub(crate::time::ticks()));
        if remaining == Some(0) {
            futex_remove_waiter(&mut map, pid, tid);
            return crate::syscall::ETIMEDOUT;
        }
        if !sched::prepare_block_if_uninterrupted(remaining) {
            futex_remove_waiter(&mut map, pid, tid);
            return crate::syscall::EINTR;
        }
        drop(map);
    }
}
pub fn futex_wake(pid: Pid, addr: u64, count: usize) -> usize {
    futex_wake_mask(pid, addr, count, u32::MAX)
}
fn take_waiters(map: &mut FutexMap, pid: Pid, addr: u64, count: usize, mask: u32, woken: &mut Vec<u64>) {
    if let Some(q) = map.get_mut(&(pid, addr)) {
        let start = woken.len();
        q.retain(|&(tid, bits)| {
            if woken.len()-start < count && bits & mask != 0 { woken.push(tid); false } else { true }
        });
        if q.is_empty() { map.remove(&(pid, addr)); }
    }
}

pub fn futex_wake_mask(pid: Pid, addr: u64, count: usize, mask: u32) -> usize {
    let mut woken = Vec::new();
    take_waiters(&mut FUTEX.lock(), pid, addr, count, mask, &mut woken);
    for &t in &woken { sched::wake(t); }
    woken.len()
}

/// Serialize the update and both queue selections against FUTEX_WAIT.
pub fn futex_wake_op(pid: Pid, first: u64, second: u64, n: usize, m: usize,
    modify: impl FnOnce() -> Option<bool>) -> Result<u64,i64> {
    let mut woken = Vec::new();
    {
        let mut map = FUTEX.lock();
        let wake_second = modify().ok_or(crate::syscall::EFAULT)?;
        take_waiters(&mut map, pid, first, n, u32::MAX, &mut woken);
        if wake_second { take_waiters(&mut map, pid, second, m, u32::MAX, &mut woken); }
    }
    for &t in &woken { sched::wake(t); }
    Ok(woken.len() as u64)
}
/// Process-scoped FUTEX_REQUEUE / FUTEX_CMP_REQUEUE.
pub fn futex_requeue(pid: Pid, src: u64, dst: u64, wake: usize, move_count: usize, compare: Option<u32>, read: impl FnOnce() -> Option<u32>) -> Result<usize, i64> {
    if src == dst { return Err(crate::syscall::EINVAL); }
    let mut map = FUTEX.lock();
    if let Some(expected) = compare {
        match read() { None => return Err(crate::syscall::EFAULT), Some(v) if v != expected => return Err(crate::syscall::EAGAIN), _ => {} }
    }
    let mut moved = VecDeque::new();
    let mut woken = Vec::new();
    if let Some(q) = map.get_mut(&(pid, src)) {
        for _ in 0..wake.min(q.len()) { if let Some((tid, _)) = q.pop_front() { woken.push(tid); } }
        for _ in 0..move_count.min(q.len()) { if let Some(entry) = q.pop_front() { moved.push_back(entry); } }
        if q.is_empty() { map.remove(&(pid, src)); }
    }
    let total = woken.len() + moved.len();
    if !moved.is_empty() { map.entry((pid, dst)).or_default().append(&mut moved); }
    for tid in woken { sched::wake(tid); }
    Ok(total)
}
pub fn futex_cleanup(pid: Pid) { FUTEX.lock().retain(|k, _| k.0 != pid); }

// ---- Priority-inheritance locks -------------------------------------------------
// Kernel-owned mutexes keyed by (pid, user address). While a higher-priority thread waits,
// the owner (and transitively the owner it waits on) runs at the waiter's priority.
struct PiLock { owner: Tid, waiters: VecDeque<Tid>, owner_died: bool }
static PI: SpinLock<BTreeMap<(Pid, u64), PiLock>> = SpinLock::new(BTreeMap::new());
static PI_BLOCKED_ON: SpinLock<BTreeMap<Tid, (Pid, u64)>> = SpinLock::new(BTreeMap::new());

fn eff(tid: Tid) -> u8 { sched::priority_of(tid).map(|p| p.0).unwrap_or(sched::PRIO_IDLE_WORK) }

/// Priority a thread deserves: its base, raised by the best waiter on any PI lock it owns.
fn deserved(map: &BTreeMap<(Pid, u64), PiLock>, tid: Tid) -> u8 {
    let base = sched::priority_of(tid).map(|p| p.1).unwrap_or(sched::PRIO_IDLE_WORK);
    map.values().filter(|l| l.owner == tid).flat_map(|l| l.waiters.iter()).map(|&w| eff(w)).fold(base, u8::min)
}

/// Re-apply inheritance from `start` along the chain of owners (bounded depth).
fn propagate(map: &BTreeMap<(Pid, u64), PiLock>, blocked: &BTreeMap<Tid, (Pid, u64)>, mut key: (Pid, u64)) {
    for _ in 0..8 {
        let Some(l) = map.get(&key) else { return; };
        let want = deserved(map, l.owner);
        if eff(l.owner) == want { return; }
        sched::set_effective_priority(l.owner, want);
        match blocked.get(&l.owner) { Some(k) => key = *k, None => return }
    }
}

pub fn pi_lock(pid: Pid, addr: u64) -> i64 {
    let me = sched::current_tid();
    let mut cycle_alert = None;
    {
        let mut map = PI.lock();
        let mut b = PI_BLOCKED_ON.lock();
        match map.get(&(pid, addr)) {
            None => {
                map.insert((pid, addr), PiLock { owner: me, waiters: VecDeque::new(), owner_died: false });
                return 0;
            }
            Some(l) if l.owner == me => return crate::syscall::EDEADLK,
            Some(l) => {
                if hkos_kernel::deadlock::would_form_cycle(me, l.owner, &b, &|k| map.get(k).map(|lk| lk.owner)) {
                    cycle_alert = Some((me, l.owner));
                } else if let Some(lk) = map.get_mut(&(pid, addr)) {
                    lk.waiters.push_back(me);
                    b.insert(me, (pid, addr));
                    propagate(&map, &b, (pid, addr));
                    sched::prepare_block(None);
                }
            }
        }
    }
    if let Some((w, o)) = cycle_alert {
        crate::sync::DEADLOCK_WARNINGS.fetch_add(1, Ordering::Relaxed);
        crate::kprintln!("HKOS_DEADLOCK_DETECTED pid={} waiter={} owner={}", pid, w, o);
        let _ = crate::events::publish(
            hkos_kernel::events::EventTopic::DeadlockAlert,
            pid,
            alloc::format!("pi_lock cycle waiter={} owner={}", w, o),
        );
        return crate::syscall::EDEADLK;
    }
    loop {
        sched::schedule();
        let mut map = PI.lock();
        let l = map.get_mut(&(pid, addr));
        if let Some(l) = l.as_ref().filter(|l| l.owner == me) {
            let died = l.owner_died;
            if let Some(l) = map.get_mut(&(pid, addr)) { l.owner_died = false; }
            PI_BLOCKED_ON.lock().remove(&me);
            // 1 = acquired, but the previous owner exited while holding it (data may be inconsistent).
            return if died { PI_OWNER_DIED } else { 0 };
        }
        if sched::current_killed() {
            if let Some(l) = l { l.waiters.retain(|&t| t != me); }
            PI_BLOCKED_ON.lock().remove(&me);
            if let Some(l) = map.get(&(pid, addr)) { let o = l.owner; let d = deserved(&map, o); sched::set_effective_priority(o, d); }
            return crate::syscall::EINTR;
        }
        sched::prepare_block(None);
    }
}

pub fn pi_unlock(pid: Pid, addr: u64) -> i64 {
    let me = sched::current_tid();
    let next;
    {
        let mut map = PI.lock();
        let Some(l) = map.get_mut(&(pid, addr)) else { return crate::syscall::EPERM; };
        if l.owner != me { return crate::syscall::EPERM; }
        // Hand off to the highest-priority waiter (FIFO among equals).
        let best = l.waiters.iter().enumerate().min_by_key(|(i, &t)| (eff(t), *i)).map(|(i, _)| i);
        next = best.and_then(|i| l.waiters.remove(i));
        match next { Some(t) => l.owner = t, None => { map.remove(&(pid, addr)); } }
        let d = deserved(&map, me);
        sched::set_effective_priority(me, d);
        if let Some(t) = next { let d = deserved(&map, t); sched::set_effective_priority(t, d); }
    }
    if let Some(t) = next { sched::wake(t); }
    0
}
pub const PI_OWNER_DIED: i64 = 1;

/// A thread is exiting: hand every PI lock it owns to that lock's best waiter (flagged
/// owner-died) and forget any wait it was in, so no lock stays owned by a dead thread.
pub fn pi_thread_exit(pid: Pid, tid: Tid) {
    let mut woken: alloc::vec::Vec<Tid> = alloc::vec::Vec::new();
    {
        let mut map = PI.lock();
        for l in map.values_mut() { l.waiters.retain(|&t| t != tid); }
        let owned: alloc::vec::Vec<(Pid, u64)> = map.iter().filter(|(k, l)| k.0 == pid && l.owner == tid).map(|(k, _)| *k).collect();
        for k in owned {
            let l = map.get_mut(&k).unwrap();
            let best = l.waiters.iter().enumerate().min_by_key(|(i, &t)| (eff(t), *i)).map(|(i, _)| i);
            match best.and_then(|i| l.waiters.remove(i)) {
                Some(t) => { l.owner = t; l.owner_died = true; woken.push(t); }
                None => { map.remove(&k); }
            }
        }
        PI_BLOCKED_ON.lock().remove(&tid);
        for &t in &woken { let d = deserved(&map, t); sched::set_effective_priority(t, d); }
    }
    for t in woken { sched::wake(t); }
}
pub fn pi_cleanup(pid: Pid) { PI.lock().retain(|k, _| k.0 != pid); }
/// Change the caller's base priority, keeping any boost it inherits from PI-lock waiters.
pub fn set_my_priority(prio: u8) {
    let me = sched::current_tid();
    let map = PI.lock();
    sched::set_base_priority(prio, sched::PRIO_IDLE_WORK);
    let d = deserved(&map, me);
    sched::set_effective_priority(me, d);
}

/// Native capability-handle shared memory object backed by physical frames in `vmm::SHARED`.
pub struct ShmObject {
    id: u64,
    bytes: usize,
    frames: Vec<u64>,
}

impl ShmObject {
    pub fn create(bytes: usize) -> Result<Arc<Self>, i64> {
        let aligned = crate::mm::align_up(bytes as u64, crate::mm::PAGE) as usize;
        if aligned == 0 || aligned > (64 << 20) {
            return Err(crate::syscall::EINVAL);
        }
        let pages = aligned / crate::mm::PAGE as usize;
        let mut frames = Vec::with_capacity(pages);
        for _ in 0..pages {
            let Some(f) = crate::mm::frame::alloc() else {
                for pf in frames { crate::mm::frame::release(pf); }
                return Err(crate::syscall::ENOMEM);
            };
            frames.push(f);
        }
        let id = crate::mm::vmm::register_shared_shm(&frames);
        Ok(Arc::new(Self { id, bytes: aligned, frames }))
    }
    pub fn id(&self) -> u64 { self.id }
    pub fn size(&self) -> usize { self.bytes }
    pub fn pages(&self) -> usize { self.frames.len() }
}

impl Drop for ShmObject {
    fn drop(&mut self) {
        crate::mm::vmm::unregister_shared_shm(self.id, self.frames.len());
        for &f in &self.frames {
            crate::mm::frame::release(f);
        }
    }
}
