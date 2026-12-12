// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Linux personality descriptors that are neither files, pipes nor sockets (M1-D1):
//! - eventfd (counter / semaphore mode), epoll (level- and edge-triggered, EPOLLONESHOT);
//! - pseudo-terminals: /dev/ptmx masters and /dev/pts/N slaves with a small line discipline
//!   (canonical editing, echo, ^C/^Z/^\ signals to the foreground group, CR/NL mapping, window size);
//! - terminal job control: background reads raise SIGTTIN, background writes with TOSTOP and
//!   background terminal-setting changes raise SIGTTOU (ignored/blocked: EIO or allowed, like Linux).
use crate::linux::{self, pgid_of, sid_of};
use crate::process::Process;
use crate::sched;
use crate::sync::SpinLock;
use alloc::{collections::{BTreeMap, VecDeque}, format, string::String, sync::{Arc, Weak}, vec::Vec};
use core::any::Any;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

pub const EAGAIN: i64 = -11; pub const EIO: i64 = -5; pub const ENOTTY: i64 = -25; pub const EINVAL: i64 = -22;

pub trait Special: Send + Sync {
    fn read(&self, p: &Process, max: usize) -> Result<Vec<u8>, i64>;
    fn write(&self, p: &Process, data: &[u8]) -> Result<u64, i64>;
    /// (readable, writable, hung up)
    fn ready(&self, p: &Process) -> (bool, bool, bool);
    fn nonblock(&self) -> &AtomicBool;
    /// (st_mode, st_rdev, inode)
    fn stat(&self) -> (u32, u64, u64);
    fn name(&self) -> String;
    fn ioctl(&self, _p: &Process, _req: u64, _arg: u64) -> Result<u64, i64> { Err(ENOTTY) }
    fn as_any(&self) -> &dyn Any;
}

fn wait<T>(nb: bool, mut f: impl FnMut() -> Option<Result<T, i64>>) -> Result<T, i64> {
    loop {
        if let Some(r) = f() { return r; }
        if nb { return Err(EAGAIN); }
        if linux::interrupted() { return Err(linux::EINTR); }
        sched::sleep_ms(2);
    }
}

// ---- eventfd ------------------------------------------------------------------------------------
pub struct EventFd { count: SpinLock<u64>, semaphore: bool, nb: AtomicBool }
impl EventFd { pub fn new(init: u64, semaphore: bool, nb: bool) -> Arc<Self> { Arc::new(Self { count: SpinLock::new(init), semaphore, nb: AtomicBool::new(nb) }) } }
impl Special for EventFd {
    fn read(&self, _p: &Process, max: usize) -> Result<Vec<u8>, i64> {
        if max < 8 { return Err(EINVAL); }
        let v = wait(self.nb.load(Ordering::Relaxed), || { let mut c = self.count.lock(); if *c == 0 { return None; } let v = if self.semaphore { 1 } else { *c }; *c -= v; Some(Ok(v)) })?;
        Ok(v.to_le_bytes().to_vec())
    }
    fn write(&self, _p: &Process, data: &[u8]) -> Result<u64, i64> {
        if data.len() < 8 { return Err(EINVAL); }
        let add = u64::from_le_bytes(data[..8].try_into().unwrap()); if add == u64::MAX { return Err(EINVAL); }
        wait(self.nb.load(Ordering::Relaxed), || { let mut c = self.count.lock(); if u64::MAX - 1 - *c < add { return None; } *c += add; Some(Ok(8)) })
    }
    fn ready(&self, _p: &Process) -> (bool, bool, bool) { let c = *self.count.lock(); (c > 0, c < u64::MAX - 1, false) }
    fn nonblock(&self) -> &AtomicBool { &self.nb }
    fn stat(&self) -> (u32, u64, u64) { (0o600, 0, 20) }
    fn name(&self) -> String { String::from("anon_inode:[eventfd]") }
    fn as_any(&self) -> &dyn Any { self }
}

// ---- timerfd ------------------------------------------------------------------------------------
fn timer_now_ns(clockid: i32) -> u64 {
    match clockid {
        0 => crate::drivers::rtc::unix_now().unwrap_or(0).saturating_mul(1_000_000_000)
            .saturating_add((crate::time::uptime_ms() % 1000).saturating_mul(1_000_000)),
        _ => crate::time::uptime_ns(),
    }
}
struct TimerState { next_ns: u64, interval_ns: u64, ticks: u64 }
pub struct TimerFd { clockid: i32, state: SpinLock<TimerState>, nb: AtomicBool }
impl TimerFd {
    pub fn new(clockid: i32, nb: bool) -> Arc<Self> {
        Arc::new(Self { clockid, state: SpinLock::new(TimerState { next_ns: 0, interval_ns: 0, ticks: 0 }), nb: AtomicBool::new(nb) })
    }
    fn advance(st: &mut TimerState, now: u64) {
        if st.next_ns == 0 || now < st.next_ns { return; }
        if st.interval_ns == 0 {
            st.ticks = st.ticks.saturating_add(1);
            st.next_ns = 0;
        } else {
            let count = 1 + (now - st.next_ns) / st.interval_ns;
            st.ticks = st.ticks.saturating_add(count);
            st.next_ns = st.next_ns.saturating_add(count.saturating_mul(st.interval_ns));
        }
    }
    pub fn settime(&self, abstime: bool, value_ns: u64, interval_ns: u64) -> (u64, u64) {
        let now = timer_now_ns(self.clockid);
        let mut st = self.state.lock();
        let old = (if st.next_ns == 0 { 0 } else { st.next_ns.saturating_sub(now) }, st.interval_ns);
        st.ticks = 0;
        st.interval_ns = interval_ns;
        st.next_ns = if value_ns == 0 { 0 } else if abstime { value_ns } else { now.saturating_add(value_ns) };
        old
    }
    pub fn gettime(&self) -> (u64, u64) {
        let now = timer_now_ns(self.clockid);
        let mut st = self.state.lock();
        Self::advance(&mut st, now);
        (if st.next_ns == 0 { 0 } else { st.next_ns.saturating_sub(now) }, st.interval_ns)
    }
}
impl Special for TimerFd {
    fn read(&self, _p: &Process, max: usize) -> Result<Vec<u8>, i64> {
        if max < 8 { return Err(EINVAL); }
        let v = wait(self.nb.load(Ordering::Relaxed), || {
            let mut st = self.state.lock();
            Self::advance(&mut st, timer_now_ns(self.clockid));
            if st.ticks == 0 { return None; }
            let n = st.ticks; st.ticks = 0; Some(Ok(n))
        })?;
        Ok(v.to_le_bytes().to_vec())
    }
    fn write(&self, _p: &Process, _data: &[u8]) -> Result<u64, i64> { Err(EINVAL) }
    fn ready(&self, _p: &Process) -> (bool, bool, bool) {
        let mut st = self.state.lock();
        Self::advance(&mut st, timer_now_ns(self.clockid));
        (st.ticks > 0, false, false)
    }
    fn nonblock(&self) -> &AtomicBool { &self.nb }
    fn stat(&self) -> (u32, u64, u64) { (0o600, 0, 22) }
    fn name(&self) -> String { String::from("anon_inode:[timerfd]") }
    fn as_any(&self) -> &dyn Any { self }
}

// ---- signalfd -----------------------------------------------------------------------------------
pub const SIGNALFD_SIGINFO_SIZE: usize = 128;
pub struct SignalFd { mask: SpinLock<u128>, nb: AtomicBool }
impl SignalFd {
    fn sanitize(native_mask: u128) -> u128 { native_mask & !(1u128 << 9) & !(1u128 << 19) & !1 }
    pub fn new(native_mask: u128, nb: bool) -> Arc<Self> {
        Arc::new(Self { mask: SpinLock::new(Self::sanitize(native_mask)), nb: AtomicBool::new(nb) })
    }
    pub fn set_mask(&self, native_mask: u128) { *self.mask.lock() = Self::sanitize(native_mask); }
    fn encode_siginfo(sig: u32, code: i32, pid: u32, uid: u32, val: u64) -> [u8; SIGNALFD_SIGINFO_SIZE] {
        let mut b = [0u8; SIGNALFD_SIGINFO_SIZE];
        b[0..4].copy_from_slice(&sig.to_le_bytes());
        b[8..12].copy_from_slice(&code.to_le_bytes());
        b[12..16].copy_from_slice(&pid.to_le_bytes());
        b[16..20].copy_from_slice(&uid.to_le_bytes());
        b[44..48].copy_from_slice(&(val as i32).to_le_bytes());
        b[48..56].copy_from_slice(&val.to_le_bytes());
        b
    }
}
impl Special for SignalFd {
    fn read(&self, p: &Process, max: usize) -> Result<Vec<u8>, i64> {
        if max < SIGNALFD_SIGINFO_SIZE { return Err(EINVAL); }
        let cap = max / SIGNALFD_SIGINFO_SIZE;
        let first = wait(self.nb.load(Ordering::Relaxed), || {
            let m = *self.mask.lock();
            sched::take_signal_in(m).map(Ok)
        })?;
        let mut out = Vec::with_capacity(SIGNALFD_SIGINFO_SIZE);
        let (code, pid, uid, val) = linux::take_siginfo_fields(p, first);
        out.extend_from_slice(&Self::encode_siginfo(first, code, pid, uid, val));
        for _ in 1..cap {
            let m = *self.mask.lock();
            let Some(sig) = sched::take_signal_in(m) else { break; };
            let (code, pid, uid, val) = linux::take_siginfo_fields(p, sig);
            out.extend_from_slice(&Self::encode_siginfo(sig, code, pid, uid, val));
        }
        Ok(out)
    }
    fn write(&self, _p: &Process, _data: &[u8]) -> Result<u64, i64> { Err(EINVAL) }
    fn ready(&self, _p: &Process) -> (bool, bool, bool) {
        let m = *self.mask.lock();
        (sched::pending_signals() & m != 0, false, false)
    }
    fn nonblock(&self) -> &AtomicBool { &self.nb }
    fn stat(&self) -> (u32, u64, u64) { (0o600, 0, 23) }
    fn name(&self) -> String { String::from("anon_inode:[signalfd]") }
    fn as_any(&self) -> &dyn Any { self }
}

// ---- epoll --------------------------------------------------------------------------------------
pub const EPOLLIN: u32 = 1; pub const EPOLLOUT: u32 = 4; pub const EPOLLERR: u32 = 8; pub const EPOLLHUP: u32 = 0x10;
pub const EPOLLRDHUP: u32 = 0x2000; pub const EPOLLONESHOT: u32 = 1 << 30; pub const EPOLLET: u32 = 1 << 31;
struct Interest { events: u32, data: u64, armed: bool, last: u32 }
pub struct Epoll { items: SpinLock<BTreeMap<u64, Interest>>, nb: AtomicBool }
impl Epoll {
    pub fn new() -> Arc<Self> { Arc::new(Self { items: SpinLock::new(BTreeMap::new()), nb: AtomicBool::new(false) }) }
    /// EPOLL_CTL_ADD 1, DEL 2, MOD 3.
    pub fn ctl(&self, op: u64, fd: u64, events: u32, data: u64) -> Result<u64, i64> {
        let mut g = self.items.lock();
        match op {
            1 => { if g.contains_key(&fd) { return Err(-17); } g.insert(fd, Interest { events, data, armed: true, last: 0 }); Ok(0) }
            2 => g.remove(&fd).map(|_| 0).ok_or(-2),
            3 => { let i = g.get_mut(&fd).ok_or(-2)?; *i = Interest { events, data, armed: true, last: 0 }; Ok(0) }
            _ => Err(EINVAL),
        }
    }
    /// Ready events (events, data), at most `max`; closed descriptors drop out of the set.
    pub fn collect(&self, p: &Process, max: usize, consume: bool) -> Vec<(u32, u64)> {
        let fds: Vec<u64> = self.items.lock().keys().copied().collect();
        let mut out = Vec::new();
        for fd in fds {
            let r = crate::linux_net::ready(p, fd);
            let mut g = self.items.lock();
            let Some(r) = r else { g.remove(&fd); continue; };
            let Some(i) = g.get_mut(&fd) else { continue; };
            let now = (if r.0 { EPOLLIN } else { 0 }) | (if r.1 { EPOLLOUT } else { 0 }) | (if r.2 { EPOLLHUP | (i.events & EPOLLRDHUP) } else { 0 });
            let want = now & (i.events | EPOLLHUP | EPOLLERR);
            let fire = if i.events & EPOLLET != 0 { want & !i.last } else { want };
            if consume { i.last = want; }
            if fire == 0 || !i.armed || out.len() >= max { continue; }
            if consume && i.events & EPOLLONESHOT != 0 { i.armed = false; }
            out.push((fire, i.data));
        }
        out
    }
}
impl Special for Epoll {
    fn read(&self, _p: &Process, _max: usize) -> Result<Vec<u8>, i64> { Err(EINVAL) }
    fn write(&self, _p: &Process, _d: &[u8]) -> Result<u64, i64> { Err(EINVAL) }
    fn ready(&self, p: &Process) -> (bool, bool, bool) { (!self.collect(p, 1, false).is_empty(), false, false) }
    fn nonblock(&self) -> &AtomicBool { &self.nb }
    fn stat(&self) -> (u32, u64, u64) { (0o600, 0, 21) }
    fn name(&self) -> String { String::from("anon_inode:[eventpoll]") }
    fn as_any(&self) -> &dyn Any { self }
}

// ---- terminal job control -----------------------------------------------------------------------
/// Linux rule for a terminal whose foreground group is `fg` in session `sid`: may this process
/// read (`write` = false) or write/configure it? Background members get SIGTTIN/SIGTTOU.
pub fn job_check(p: &Process, sid: u64, fg: u64, write: bool) -> Result<(), i64> {
    if fg == 0 || sid == 0 || sid_of(p) != sid || pgid_of(p) == fg { return Ok(()); }
    let sig = if write { 22 } else { 21 }; // SIGTTOU / SIGTTIN
    let ignored = p.linux.lock().as_ref().is_some_and(|s| s.acts[sig as usize].handler == 1);
    let blocked = sched::current_sig_mask() & (1u128 << sig) != 0;
    if ignored || blocked { return if write { Ok(()) } else { Err(EIO) }; }
    let _ = linux::signal_group(pgid_of(p), sig);
    crate::kprintln!("HKOS_LINUX_JOBCTL pid={} {}", p.pid, if write { "SIGTTOU" } else { "SIGTTIN" });
    Err(linux::EINTR)
}

// ---- pseudo-terminals ---------------------------------------------------------------------------
const PTY_CAP: usize = 64 * 1024;
const ICRNL: u32 = 0x100; const OPOST: u32 = 1; const ONLCR: u32 = 4;
const ISIG: u32 = 1; const ICANON: u32 = 2; const ECHO: u32 = 8; const TOSTOP: u32 = 0x100;
pub struct Pty {
    pub index: u32,
    to_slave: SpinLock<VecDeque<u8>>, to_master: SpinLock<VecDeque<u8>>, line: SpinLock<Vec<u8>>,
    /// struct termios as TCGETS returns it (iflag, oflag, cflag, lflag, line, cc[19]).
    termios: SpinLock<[u8; 36]>, winsize: SpinLock<[u8; 8]>,
    pub fg: AtomicU64, pub sid: AtomicU64, locked: AtomicBool, masters: AtomicU32, slaves: AtomicU32, eof: AtomicU32,
}
static PTYS: SpinLock<BTreeMap<u32, Weak<Pty>>> = SpinLock::new(BTreeMap::new());
fn default_termios() -> [u8; 36] {
    let mut t = [0u8; 36];
    for (i, v) in [ICRNL | 0x400, OPOST | ONLCR, 0xbf, 0x8a3b].iter().enumerate() { t[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes()); }
    let cc = [3u8, 0x1c, 0x7f, 0x15, 4, 0, 1, 0, 0x11, 0x13, 0x1a, 0, 0x12, 0x0f, 0x17, 0x16, 0, 0, 0];
    t[17..36].copy_from_slice(&cc); t
}
impl Pty {
    fn flag(&self, i: usize) -> u32 { let t = self.termios.lock(); u32::from_le_bytes(t[i * 4..i * 4 + 4].try_into().unwrap()) }
    fn cc(&self, i: usize) -> u8 { self.termios.lock()[17 + i] }
    fn output(&self, data: &[u8]) {
        let post = self.flag(1) & (OPOST | ONLCR) == OPOST | ONLCR;
        let mut q = self.to_master.lock();
        for &b in data { if q.len() >= PTY_CAP { q.pop_front(); } if post && b == b'\n' { q.push_back(b'\r'); } q.push_back(b); }
    }
    /// Bytes typed on the master side go through the line discipline.
    fn input(&self, data: &[u8]) {
        let (iflag, lflag) = (self.flag(0), self.flag(3));
        for &b0 in data {
            let b = if b0 == b'\r' && iflag & ICRNL != 0 { b'\n' } else { b0 };
            if lflag & ISIG != 0 {
                let sig = if b == self.cc(0) { 2 } else if b == self.cc(1) { 3 } else if b == self.cc(10) { 20 } else { 0 };
                if sig != 0 {
                    self.line.lock().clear();
                    if lflag & ECHO != 0 { self.output(&[b'^', (b + 0x40) & 0x7f, b'\n']); }
                    let fg = self.fg.load(Ordering::Relaxed); if fg != 0 { let _ = linux::signal_group(fg, sig); }
                    continue;
                }
            }
            if lflag & ICANON == 0 {
                let mut q = self.to_slave.lock(); if q.len() < PTY_CAP { q.push_back(b); }
                drop(q); if lflag & ECHO != 0 { self.output(&[b]); } continue;
            }
            if b == self.cc(2) || b == 8 { if self.line.lock().pop().is_some() && lflag & ECHO != 0 { self.output(b"\x08 \x08"); } continue; }
            if b == self.cc(3) { self.line.lock().clear(); continue; }
            if b == self.cc(4) { // VEOF: hand over the line (an empty one reads as end of file)
                let l = core::mem::take(&mut *self.line.lock());
                if l.is_empty() { self.eof.fetch_add(1, Ordering::Relaxed); } else { self.to_slave.lock().extend(l); }
                continue;
            }
            if lflag & ECHO != 0 { self.output(&[b]); }
            let mut l = self.line.lock(); l.push(b);
            if b == b'\n' || l.len() >= 4095 { let l = core::mem::take(&mut *l); self.to_slave.lock().extend(l); }
        }
    }
    fn tty_ioctl(&self, p: &Process, req: u64, arg: u64, slave: bool) -> Result<u64, i64> {
        use crate::syscall::{copy_in, copy_out};
        let sid = self.sid.load(Ordering::Relaxed); let fg = self.fg.load(Ordering::Relaxed);
        match req {
            0x5401 => { let t = *self.termios.lock(); copy_out(p, arg, &t)?; Ok(0) } // TCGETS
            0x5402..=0x5404 => { // TCSETS / TCSETSW / TCSETSF
                if slave { job_check(p, sid, fg, true)?; }
                let b = copy_in(p, arg, 36)?; self.termios.lock().copy_from_slice(&b[..36]);
                if req == 0x5404 { self.to_slave.lock().clear(); self.line.lock().clear(); self.eof.fetch_and(0x8000_0000, Ordering::Relaxed); }
                if self.flag(3) & ICANON == 0 { let l = core::mem::take(&mut *self.line.lock()); self.to_slave.lock().extend(l); }
                Ok(0)
            }
            0x5413 => { let w = *self.winsize.lock(); copy_out(p, arg, &w)?; Ok(0) } // TIOCGWINSZ
            0x5414 => { let b = copy_in(p, arg, 8)?; let changed = { let mut w = self.winsize.lock(); let changed = w[..] != b[..8]; w.copy_from_slice(&b[..8]); changed }; if changed && fg != 0 { let _ = linux::signal_group(fg, 28); } Ok(0) } // TIOCSWINSZ -> SIGWINCH
            0x540f => { copy_out(p, arg, &(if fg == 0 { pgid_of(p) } else { fg } as u32).to_le_bytes())?; Ok(0) } // TIOCGPGRP
            0x5410 => { // TIOCSPGRP
                if slave && sid != 0 && sid_of(p) != sid { return Err(ENOTTY); }
                if slave { job_check(p, sid, fg, true)?; }
                let g = u32::from_le_bytes(copy_in(p, arg, 4)?[..4].try_into().unwrap()) as u64;
                self.fg.store(g, Ordering::Relaxed); Ok(0)
            }
            0x5429 => { if sid == 0 { return Err(ENOTTY); } copy_out(p, arg, &(sid as u32).to_le_bytes())?; Ok(0) } // TIOCGSID
            0x540E => { if !slave { return Err(ENOTTY); } if sid_of(p) != p.pid || (sid != 0 && sid != sid_of(p)) { return Err(-1); } self.sid.store(sid_of(p), Ordering::Release); self.fg.store(pgid_of(p), Ordering::Relaxed); Ok(0) } // TIOCSCTTY
            0x5422 => { if sid == sid_of(p) { self.sid.store(0, Ordering::Relaxed); self.fg.store(0, Ordering::Relaxed); } Ok(0) } // TIOCNOTTY
            0x541B => { let n = if slave { self.to_slave.lock().len() } else { self.to_master.lock().len() }; copy_out(p, arg, &(n as u32).to_le_bytes())?; Ok(0) } // FIONREAD
            0x80045430 if !slave => { copy_out(p, arg, &self.index.to_le_bytes())?; Ok(0) } // TIOCGPTN
            0x40045431 if !slave => { let v = u32::from_le_bytes(copy_in(p, arg, 4)?[..4].try_into().unwrap()); self.locked.store(v != 0, Ordering::Relaxed); Ok(0) } // TIOCSPTLCK
            0x80045439 if !slave => { copy_out(p, arg, &(self.locked.load(Ordering::Relaxed) as u32).to_le_bytes())?; Ok(0) } // TIOCGPTLCK
            0x540B => { if arg > 2 { return Err(EINVAL); } if slave { job_check(p, sid, fg, true)?; } if arg == 0 || arg == 2 { self.to_slave.lock().clear(); self.line.lock().clear(); self.eof.fetch_and(0x8000_0000, Ordering::Relaxed); } if arg == 1 || arg == 2 { self.to_master.lock().clear(); } Ok(0) } // TCFLSH
            0x5409 | 0x540A => Ok(0), // TCSBRK / TCXONC
            _ => Err(ENOTTY),
        }
    }
}
pub struct PtyMaster { pub pty: Arc<Pty>, nb: AtomicBool }
pub struct PtySlave { pub pty: Arc<Pty>, nb: AtomicBool }
impl Drop for PtyMaster { fn drop(&mut self) { self.pty.masters.fetch_sub(1, Ordering::AcqRel); let fg = self.pty.fg.load(Ordering::Relaxed); if fg != 0 { let _ = linux::signal_group(fg, 1); } } } // SIGHUP
impl Drop for PtySlave { fn drop(&mut self) { self.pty.slaves.fetch_sub(1, Ordering::AcqRel); } }
/// Open /dev/ptmx: a new terminal pair, starting locked like Linux (unlockpt clears it).
pub fn open_master(nb: bool) -> Result<Arc<PtyMaster>, i64> {
    let mut g = PTYS.lock(); g.retain(|_, w| w.strong_count() > 0);
    let index = (0..256u32).find(|i| !g.contains_key(i)).ok_or(-28i64)?;
    let mut ws = [0u8; 8]; ws[..2].copy_from_slice(&24u16.to_le_bytes()); ws[2..4].copy_from_slice(&80u16.to_le_bytes());
    let pty = Arc::new(Pty { index, to_slave: SpinLock::new(VecDeque::new()), to_master: SpinLock::new(VecDeque::new()), line: SpinLock::new(Vec::new()),
        termios: SpinLock::new(default_termios()), winsize: SpinLock::new(ws), fg: AtomicU64::new(0), sid: AtomicU64::new(0),
        locked: AtomicBool::new(true), masters: AtomicU32::new(1), slaves: AtomicU32::new(0), eof: AtomicU32::new(0) });
    g.insert(index, Arc::downgrade(&pty));
    Ok(Arc::new(PtyMaster { pty, nb: AtomicBool::new(nb) }))
}
pub fn pty_index(path: &str) -> Option<u32> { path.strip_prefix("/dev/pts/")?.parse().ok() }
pub fn exists(index: u32) -> bool { PTYS.lock().get(&index).is_some_and(|w| w.strong_count() > 0) }
pub fn list() -> Vec<u32> { PTYS.lock().iter().filter(|(_, w)| w.strong_count() > 0).map(|(i, _)| *i).collect() }
/// Open /dev/pts/N; the first open by a session leader without a terminal makes it the controlling one.
pub fn controlling_slave(p: &Process, nb: bool) -> Option<Arc<PtySlave>> {
    let sid = sid_of(p);
    if sid == 0 { return None; }
    let pty = PTYS.lock().values().filter_map(|w| w.upgrade()).find(|t| t.sid.load(Ordering::Acquire) == sid && t.masters.load(Ordering::Acquire) != 0)?;
    pty.slaves.fetch_add(1, Ordering::AcqRel);
    mark_opened(&pty);
    Some(Arc::new(PtySlave { pty, nb: AtomicBool::new(nb) }))
}
pub fn open_slave(p: &Process, index: u32, noctty: bool, nb: bool) -> Result<Arc<PtySlave>, i64> {
    let pty = PTYS.lock().get(&index).and_then(|w| w.upgrade()).ok_or(-2i64)?;
    if pty.locked.load(Ordering::Relaxed) || pty.masters.load(Ordering::Acquire) == 0 { return Err(EIO); }
    pty.slaves.fetch_add(1, Ordering::AcqRel);
    if !noctty && pty.sid.load(Ordering::Relaxed) == 0 && sid_of(p) == p.pid { pty.sid.store(p.pid, Ordering::Relaxed); pty.fg.store(pgid_of(p), Ordering::Relaxed); }
    mark_opened(&pty);
    Ok(Arc::new(PtySlave { pty, nb: AtomicBool::new(nb) }))
}
impl PtyMaster { pub fn peer(&self, p: &Process, nb: bool) -> Result<Arc<PtySlave>, i64> { let _ = p; if self.pty.locked.load(Ordering::Acquire) { return Err(EIO); } mark_opened(&self.pty); self.pty.slaves.fetch_add(1, Ordering::AcqRel); Ok(Arc::new(PtySlave { pty: self.pty.clone(), nb: AtomicBool::new(nb) })) } }
impl Special for PtyMaster {
    fn read(&self, _p: &Process, max: usize) -> Result<Vec<u8>, i64> {
        if max == 0 { return Ok(Vec::new()); }
        wait(self.nb.load(Ordering::Relaxed), || {
            let mut q = self.pty.to_master.lock();
            if !q.is_empty() { let n = q.len().min(max); return Some(Ok(q.drain(..n).collect())); }
            if self.pty.slaves.load(Ordering::Acquire) == 0 && self.pty.eof.load(Ordering::Relaxed) != u32::MAX && !self.pty.locked.load(Ordering::Relaxed) && opened_once(&self.pty) { return Some(Err(EIO)); }
            None
        })
    }
    fn write(&self, _p: &Process, data: &[u8]) -> Result<u64, i64> { self.pty.input(data); Ok(data.len() as u64) }
    fn ready(&self, _p: &Process) -> (bool, bool, bool) { let hup = self.pty.slaves.load(Ordering::Acquire) == 0 && opened_once(&self.pty); (!self.pty.to_master.lock().is_empty() || hup, true, hup) }
    fn nonblock(&self) -> &AtomicBool { &self.nb }
    fn stat(&self) -> (u32, u64, u64) { (0o20666, (5 << 8) | 2, 30) }
    fn name(&self) -> String { String::from("/dev/ptmx") }
    fn ioctl(&self, p: &Process, req: u64, arg: u64) -> Result<u64, i64> { self.pty.tty_ioctl(p, req, arg, false) }
    fn as_any(&self) -> &dyn Any { self }
}
/// A master whose slave was opened and closed again reports EIO/hang-up (before the first open it just waits).
fn opened_once(p: &Pty) -> bool { p.eof.load(Ordering::Relaxed) & 0x8000_0000 != 0 }
fn mark_opened(p: &Pty) { p.eof.fetch_or(0x8000_0000, Ordering::Relaxed); }
impl Special for PtySlave {
    fn read(&self, p: &Process, max: usize) -> Result<Vec<u8>, i64> {
        if max == 0 { return Ok(Vec::new()); }
        mark_opened(&self.pty);
        job_check(p, self.pty.sid.load(Ordering::Relaxed), self.pty.fg.load(Ordering::Relaxed), false)?;
        let canon = self.pty.flag(3) & ICANON != 0;
        let min = (self.pty.cc(6) as usize).min(max);
        let interval = self.pty.cc(5) as u64 * 100;
        let nb = self.nb.load(Ordering::Relaxed);
        let mut deadline = if !canon && min == 0 && interval != 0 { Some(crate::time::uptime_ms().saturating_add(interval)) } else { None };
        let mut seen = 0;
        loop {
            {
                let mut q = self.pty.to_slave.lock();
                let n = q.len();
                let now = crate::time::uptime_ms();
                let hup = self.pty.masters.load(Ordering::Acquire) == 0;
                if !canon && min != 0 && interval != 0 && n > seen { deadline = Some(now.saturating_add(interval)); }
                seen = n;
                let expired = deadline.is_some_and(|d| now >= d);
                if n != 0 && (canon || nb || hup || min == 0 || n >= min || expired || linux::interrupted()) {
                    let count = if canon { q.iter().position(|&b| b == b'\n').map(|i| i + 1).unwrap_or(n).min(max) } else { n.min(max) };
                    return Ok(q.drain(..count).collect());
                }
                if n == 0 && self.pty.eof.load(Ordering::Relaxed) & 0x7fff_ffff != 0 {
                    self.pty.eof.fetch_sub(1, Ordering::Relaxed); return Ok(Vec::new());
                }
                if hup || (!canon && !nb && (expired || (min == 0 && interval == 0))) { return Ok(Vec::new()); }
            }
            if nb { return Err(EAGAIN); }
            if linux::interrupted() { return Err(linux::EINTR); }
            sched::sleep_ms(2);
        }
    }

    fn write(&self, p: &Process, data: &[u8]) -> Result<u64, i64> {
        mark_opened(&self.pty);
        if self.pty.masters.load(Ordering::Acquire) == 0 { return Err(EIO); }
        if self.pty.flag(3) & TOSTOP != 0 { job_check(p, self.pty.sid.load(Ordering::Relaxed), self.pty.fg.load(Ordering::Relaxed), true)?; }
        self.pty.output(data); Ok(data.len() as u64)
    }
    fn ready(&self, _p: &Process) -> (bool, bool, bool) {
        let hup = self.pty.masters.load(Ordering::Acquire) == 0;
        let canon = self.pty.flag(3) & ICANON != 0;
        let min = self.pty.cc(6) as usize;
        let timed = self.pty.cc(5) != 0;
        let n = self.pty.to_slave.lock().len();
        let readable = if canon || timed { n > 0 } else { n >= min.max(1) };
        (readable || self.pty.eof.load(Ordering::Relaxed) & 0x7fff_ffff != 0 || hup, !hup, hup)
    }
    fn nonblock(&self) -> &AtomicBool { &self.nb }
    fn stat(&self) -> (u32, u64, u64) { (0o20620, (136 << 8) | self.pty.index as u64, 100 + self.pty.index as u64) }
    fn name(&self) -> String { format!("/dev/pts/{}", self.pty.index) }
    fn ioctl(&self, p: &Process, req: u64, arg: u64) -> Result<u64, i64> { mark_opened(&self.pty); self.pty.tty_ioctl(p, req, arg, true) }
    fn as_any(&self) -> &dyn Any { self }
}
