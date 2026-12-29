// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kernel synchronization primitives: IRQ-safe spinlocks, rank-checked spinlocks,
//! blocking mutexes, counting semaphores, reader-writer locks, condition variables, and Once.
use core::cell::UnsafeCell;
use core::mem::MaybeUninit;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use crate::arch::{cpu, percpu};
use crate::sched::{self, Tid, WaitQueue};

pub static DEADLOCK_WARNINGS: AtomicU64 = AtomicU64::new(0);
static CPU_LOCK_RANKS: [AtomicU32; percpu::MAX_CPUS] = [const { AtomicU32::new(0) }; percpu::MAX_CPUS];

/// Spinlock that disables local interrupts while held, so the same lock may
/// be taken from interrupt handlers without self-deadlock.
pub struct SpinLock<T: ?Sized> { locked: AtomicBool, value: UnsafeCell<T> }
unsafe impl<T: ?Sized + Send> Sync for SpinLock<T> {}
unsafe impl<T: ?Sized + Send> Send for SpinLock<T> {}

pub struct Guard<'a, T: ?Sized> { lock: &'a SpinLock<T>, irq: bool }

impl<T> SpinLock<T> {
    pub const fn new(value: T) -> Self { Self { locked: AtomicBool::new(false), value: UnsafeCell::new(value) } }
}
impl<T: ?Sized> SpinLock<T> {
    pub fn lock(&self) -> Guard<'_, T> {
        let irq = cpu::interrupts_enabled();
        cpu::disable_interrupts();
        while self.locked.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
            while self.locked.load(Ordering::Relaxed) {
                // The lock owner may be waiting for our TLB acknowledgement.
                crate::arch::smp::service_tlb();
                core::hint::spin_loop();
            }
        }
        Guard { lock: self, irq }
    }
    pub fn try_lock(&self) -> Option<Guard<'_, T>> {
        let irq = cpu::interrupts_enabled();
        cpu::disable_interrupts();
        if self.locked.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_ok() { Some(Guard { lock: self, irq }) }
        else { if irq { cpu::enable_interrupts(); } None }
    }
    /// Break a lock held by a CPU that will never release it (panic path only).
    pub unsafe fn force_unlock(&self) { self.locked.store(false, Ordering::Release); }
    pub fn is_locked(&self) -> bool { self.locked.load(Ordering::Relaxed) }
}
impl<T: ?Sized> Deref for Guard<'_, T> { type Target = T; fn deref(&self) -> &T { unsafe { &*self.lock.value.get() } } }
impl<T: ?Sized> DerefMut for Guard<'_, T> { fn deref_mut(&mut self) -> &mut T { unsafe { &mut *self.lock.value.get() } } }
impl<T: ?Sized> Drop for Guard<'_, T> {
    fn drop(&mut self) {
        self.lock.locked.store(false, Ordering::Release);
        if self.irq { cpu::enable_interrupts(); }
    }
}

/// Lock-rank-checked spinlock for deadlock-order verification (ranks 0..31).
pub struct RankedSpinLock<T> {
    rank: u8,
    inner: SpinLock<T>,
}
pub struct RankedGuard<'a, T> {
    rank: u8,
    tracked: bool,
    cpu: usize,
    guard: Guard<'a, T>,
}
impl<T> RankedSpinLock<T> {
    pub const fn new(rank: u8, value: T) -> Self { Self { rank, inner: SpinLock::new(value) } }
    pub fn lock(&self) -> RankedGuard<'_, T> {
        let cpu_idx = if percpu::ready() { percpu::index() } else { 0 };
        let mut tracked = false;
        if cpu_idx < percpu::MAX_CPUS {
            let cur = CPU_LOCK_RANKS[cpu_idx].load(Ordering::Relaxed);
            match hkos_kernel::deadlock::check_lock_acquire(cur, self.rank) {
                Ok(next) => {
                    CPU_LOCK_RANKS[cpu_idx].store(next, Ordering::Relaxed);
                    tracked = true;
                }
                Err(v) => {
                    DEADLOCK_WARNINGS.fetch_add(1, Ordering::Relaxed);
                    crate::rawprintln!("HKOS_DEADLOCK_LOCK_ORDER cpu={} {:?}", cpu_idx, v);
                }
            }
        }
        let guard = self.inner.lock();
        RankedGuard { rank: self.rank, tracked, cpu: cpu_idx, guard }
    }
}
impl<T> Deref for RankedGuard<'_, T> { type Target = T; fn deref(&self) -> &T { &self.guard } }
impl<T> DerefMut for RankedGuard<'_, T> { fn deref_mut(&mut self) -> &mut T { &mut self.guard } }
impl<T> Drop for RankedGuard<'_, T> {
    fn drop(&mut self) {
        if self.tracked && self.cpu < percpu::MAX_CPUS {
            let cur = CPU_LOCK_RANKS[self.cpu].load(Ordering::Relaxed);
            CPU_LOCK_RANKS[self.cpu].store(hkos_kernel::deadlock::release_lock_rank(cur, self.rank), Ordering::Relaxed);
        }
    }
}

/// Write-once cell.
pub struct Once<T> { state: AtomicU8, value: UnsafeCell<MaybeUninit<T>> }
unsafe impl<T: Send + Sync> Sync for Once<T> {}
impl<T> Once<T> {
    pub const fn new() -> Self { Self { state: AtomicU8::new(0), value: UnsafeCell::new(MaybeUninit::uninit()) } }
    pub fn call_once(&self, f: impl FnOnce() -> T) -> &T {
        if self.state.compare_exchange(0, 1, Ordering::Acquire, Ordering::Acquire).is_ok() {
            unsafe { (*self.value.get()).write(f()); }
            self.state.store(2, Ordering::Release);
        }
        while self.state.load(Ordering::Acquire) != 2 { core::hint::spin_loop(); }
        unsafe { (*self.value.get()).assume_init_ref() }
    }
    pub fn get(&self) -> Option<&T> {
        if self.state.load(Ordering::Acquire) == 2 { Some(unsafe { (*self.value.get()).assume_init_ref() }) } else { None }
    }
}
use core::sync::atomic::AtomicU8;

/// Sleeping kernel mutex (task context only). Tracks owning TID and wakes waiters via `WaitQueue`.
pub struct Mutex<T: ?Sized> {
    state: SpinLock<Option<Tid>>,
    waiters: WaitQueue,
    value: UnsafeCell<T>,
}
unsafe impl<T: ?Sized + Send> Sync for Mutex<T> {}
unsafe impl<T: ?Sized + Send> Send for Mutex<T> {}

pub struct MutexGuard<'a, T: ?Sized> {
    mutex: &'a Mutex<T>,
}

impl<T> Mutex<T> {
    pub const fn new(value: T) -> Self {
        Self { state: SpinLock::new(None), waiters: WaitQueue::new(), value: UnsafeCell::new(value) }
    }
}
impl<T: ?Sized> Mutex<T> {
    pub fn try_lock(&self) -> Option<MutexGuard<'_, T>> {
        let me = sched::current_tid();
        let mut owner = self.state.lock();
        if owner.is_none() {
            *owner = Some(me);
            Some(MutexGuard { mutex: self })
        } else {
            None
        }
    }
    pub fn lock(&self) -> MutexGuard<'_, T> {
        let me = sched::current_tid();
        loop {
            {
                let mut owner = self.state.lock();
                if owner.is_none() {
                    *owner = Some(me);
                    return MutexGuard { mutex: self };
                }
                if *owner == Some(me) && me != 0 {
                    DEADLOCK_WARNINGS.fetch_add(1, Ordering::Relaxed);
                    panic!("recursive Mutex::lock on tid={}", me);
                }
                self.waiters.prepare(None);
            }
            sched::schedule();
        }
    }
}
impl<T: ?Sized> Deref for MutexGuard<'_, T> { type Target = T; fn deref(&self) -> &T { unsafe { &*self.mutex.value.get() } } }
impl<T: ?Sized> DerefMut for MutexGuard<'_, T> { fn deref_mut(&mut self) -> &mut T { unsafe { &mut *self.mutex.value.get() } } }
impl<T: ?Sized> Drop for MutexGuard<'_, T> {
    fn drop(&mut self) {
        *self.mutex.state.lock() = None;
        self.mutex.waiters.wake_one();
    }
}

/// Counting kernel semaphore (task context).
pub struct Semaphore {
    count: SpinLock<usize>,
    waiters: WaitQueue,
}
impl Semaphore {
    pub const fn new(initial: usize) -> Self {
        Self { count: SpinLock::new(initial), waiters: WaitQueue::new() }
    }
    pub fn available(&self) -> usize { *self.count.lock() }
    pub fn try_acquire(&self) -> bool {
        let mut c = self.count.lock();
        if *c > 0 { *c -= 1; true } else { false }
    }
    pub fn acquire(&self) {
        loop {
            {
                let mut c = self.count.lock();
                if *c > 0 { *c -= 1; return; }
                self.waiters.prepare(None);
            }
            sched::schedule();
        }
    }
    pub fn acquire_timeout(&self, timeout_ms: u64) -> bool {
        let deadline = crate::time::ticks().saturating_add(crate::time::ms_to_ticks(timeout_ms).max(1));
        loop {
            {
                let mut c = self.count.lock();
                if *c > 0 { *c -= 1; return true; }
                let now = crate::time::ticks();
                if now >= deadline { return false; }
                self.waiters.prepare(Some(deadline - now));
            }
            sched::schedule();
        }
    }
    pub fn release(&self, n: usize) {
        {
            let mut c = self.count.lock();
            *c = c.saturating_add(n);
        }
        if n == 1 { self.waiters.wake_one(); } else if n > 1 { self.waiters.wake_all(); }
    }
}

/// Sleeping reader-writer lock with writer preference to prevent writer starvation.
pub struct RwLock<T: ?Sized> {
    state: SpinLock<(usize, bool, usize)>, // (readers, writer_active, waiting_writers)
    readers_q: WaitQueue,
    writers_q: WaitQueue,
    value: UnsafeCell<T>,
}
unsafe impl<T: ?Sized + Send + Sync> Sync for RwLock<T> {}
unsafe impl<T: ?Sized + Send> Send for RwLock<T> {}
pub struct RwReadGuard<'a, T: ?Sized>(&'a RwLock<T>);
pub struct RwWriteGuard<'a, T: ?Sized>(&'a RwLock<T>);

impl<T> RwLock<T> {
    pub const fn new(value: T) -> Self {
        Self { state: SpinLock::new((0, false, 0)), readers_q: WaitQueue::new(), writers_q: WaitQueue::new(), value: UnsafeCell::new(value) }
    }
}
impl<T: ?Sized> RwLock<T> {
    pub fn read(&self) -> RwReadGuard<'_, T> {
        loop {
            {
                let mut s = self.state.lock();
                if !s.1 && s.2 == 0 {
                    s.0 += 1;
                    return RwReadGuard(self);
                }
                self.readers_q.prepare(None);
            }
            sched::schedule();
        }
    }
    pub fn write(&self) -> RwWriteGuard<'_, T> {
        { self.state.lock().2 += 1; }
        loop {
            {
                let mut s = self.state.lock();
                if !s.1 && s.0 == 0 {
                    s.2 -= 1;
                    s.1 = true;
                    return RwWriteGuard(self);
                }
                self.writers_q.prepare(None);
            }
            sched::schedule();
        }
    }
}
impl<T: ?Sized> Deref for RwReadGuard<'_, T> { type Target = T; fn deref(&self) -> &T { unsafe { &*self.0.value.get() } } }
impl<T: ?Sized> Drop for RwReadGuard<'_, T> {
    fn drop(&mut self) {
        let wake_writer = {
            let mut s = self.0.state.lock();
            s.0 -= 1;
            s.0 == 0 && s.2 > 0
        };
        if wake_writer { self.0.writers_q.wake_one(); }
    }
}
impl<T: ?Sized> Deref for RwWriteGuard<'_, T> { type Target = T; fn deref(&self) -> &T { unsafe { &*self.0.value.get() } } }
impl<T: ?Sized> DerefMut for RwWriteGuard<'_, T> { fn deref_mut(&mut self) -> &mut T { unsafe { &mut *self.0.value.get() } } }
impl<T: ?Sized> Drop for RwWriteGuard<'_, T> {
    fn drop(&mut self) {
        let waiting_writers = {
            let mut s = self.0.state.lock();
            s.1 = false;
            s.2
        };
        if waiting_writers > 0 { self.0.writers_q.wake_one(); } else { self.0.readers_q.wake_all(); }
    }
}

/// Condition variable paired with `Mutex<T>`.
pub struct Condvar {
    waiters: WaitQueue,
}
impl Condvar {
    pub const fn new() -> Self { Self { waiters: WaitQueue::new() } }
    pub fn wait<'a, T>(&self, guard: MutexGuard<'a, T>) -> MutexGuard<'a, T> {
        let mutex = guard.mutex;
        {
            let _ = mutex.state.lock();
            self.waiters.prepare(None);
        }
        drop(guard);
        sched::schedule();
        mutex.lock()
    }
    pub fn notify_one(&self) { self.waiters.wake_one(); }
    pub fn notify_all(&self) { self.waiters.wake_all(); }
}
