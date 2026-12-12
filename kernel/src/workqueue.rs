// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kernel work queues: deferred execution on worker threads with optional timer delay.
use crate::sched::{self, WaitQueue};
use crate::sync::SpinLock;
use alloc::{collections::VecDeque, sync::Arc};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub type WorkFn = fn(u64);

struct WorkItem {
    func: WorkFn,
    arg: u64,
}

struct Inner {
    queue: SpinLock<VecDeque<WorkItem>>,
    waiters: WaitQueue,
    done_waiters: WaitQueue,
    submitted: AtomicU64,
    completed: AtomicU64,
    in_flight: AtomicU64,
    stop: AtomicBool,
}

pub struct WorkQueue {
    inner: Arc<Inner>,
}

impl WorkQueue {
    pub fn new(name: &str, workers: usize, priority: u8) -> Self {
        let inner = Arc::new(Inner {
            queue: SpinLock::new(VecDeque::new()),
            waiters: WaitQueue::new(),
            done_waiters: WaitQueue::new(),
            submitted: AtomicU64::new(0),
            completed: AtomicU64::new(0),
            in_flight: AtomicU64::new(0),
            stop: AtomicBool::new(false),
        });
        for i in 0..workers.max(1) {
            let ptr = Arc::into_raw(inner.clone()) as u64;
            let wname = alloc::format!("{}-{}", name, i);
            if sched::spawn_kernel(&wname, worker_entry, ptr, priority).is_none() {
                unsafe { drop(Arc::from_raw(ptr as *const Inner)); }
            }
        }
        Self { inner }
    }

    pub fn submit(&self, func: WorkFn, arg: u64) -> bool {
        if self.inner.stop.load(Ordering::Acquire) {
            return false;
        }
        {
            let mut q = self.inner.queue.lock();
            if q.len() >= 1024 {
                return false;
            }
            q.push_back(WorkItem { func, arg });
            self.inner.submitted.fetch_add(1, Ordering::Relaxed);
        }
        self.inner.waiters.wake_one();
        true
    }

    pub fn flush(&self) {
        while !self.inner.queue.lock().is_empty() || self.inner.in_flight.load(Ordering::Acquire) > 0 {
            self.inner.done_waiters.prepare(Some(crate::time::ms_to_ticks(10).max(1)));
            sched::schedule();
        }
    }

    pub fn stats(&self) -> (u64, u64, usize) {
        let pending = self.inner.queue.lock().len();
        (
            self.inner.submitted.load(Ordering::Relaxed),
            self.inner.completed.load(Ordering::Relaxed),
            pending,
        )
    }
}

extern "C" fn worker_entry(ptr: u64) {
    let inner = unsafe { Arc::from_raw(ptr as *const Inner) };
    loop {
        let item = {
            let mut q = inner.queue.lock();
            if let Some(w) = q.pop_front() {
                inner.in_flight.fetch_add(1, Ordering::AcqRel);
                Some(w)
            } else if inner.stop.load(Ordering::Acquire) {
                break;
            } else {
                inner.waiters.prepare(Some(crate::time::ms_to_ticks(250).max(1)));
                None
            }
        };
        if let Some(w) = item {
            (w.func)(w.arg);
            inner.in_flight.fetch_sub(1, Ordering::AcqRel);
            inner.completed.fetch_add(1, Ordering::Relaxed);
            inner.done_waiters.wake_all();
        } else {
            sched::schedule();
        }
    }
}

static SYSTEM_WQ: SpinLock<Option<WorkQueue>> = SpinLock::new(None);
static DELAYED_MAP: SpinLock<alloc::vec::Vec<(u64, WorkFn, u64)>> = SpinLock::new(alloc::vec::Vec::new());
static NEXT_DELAYED: AtomicU64 = AtomicU64::new(1);

pub fn init() {
    let mut g = SYSTEM_WQ.lock();
    if g.is_none() {
        *g = Some(WorkQueue::new("kwq", 2, sched::PRIO_NORMAL));
        crate::kprintln!("HKOS_WORKQUEUE_OK workers=2");
    }
}

pub fn submit(func: WorkFn, arg: u64) -> bool {
    SYSTEM_WQ.lock().as_ref().is_some_and(|wq| wq.submit(func, arg))
}

pub fn submit_delayed(delay_ns: u64, func: WorkFn, arg: u64) -> u64 {
    let id = NEXT_DELAYED.fetch_add(1, Ordering::Relaxed);
    {
        let mut list = DELAYED_MAP.lock();
        if list.len() < 256 {
            list.push((id, func, arg));
        }
    }
    crate::timer::schedule_after_ns(delay_ns, delayed_fire, id);
    id
}

fn delayed_fire(id: u64) {
    let entry = {
        let mut list = DELAYED_MAP.lock();
        list.iter().position(|x| x.0 == id).map(|i| list.swap_remove(i))
    };
    if let Some((_, func, arg)) = entry {
        let _ = submit(func, arg);
    }
}

pub fn stats() -> (u64, u64, usize) {
    SYSTEM_WQ.lock().as_ref().map(|wq| wq.stats()).unwrap_or((0, 0, 0))
}
