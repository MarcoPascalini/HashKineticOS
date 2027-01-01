// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Linux x86-64 personality (M1-D1, first slice): runs unmodified Linux PIE programs and their
//! dynamic loader (e.g. Debian's glibc ld-linux-x86-64.so.2) on the HKOS kernel without a Linux
//! guest. Layout rules live in pure/linux_abi.rs (host-tested). Unsupported system calls return
//! ENOSYS and are reported once per process as HKOS_LINUX_UNSUPPORTED so gaps stay visible.
use crate::arch::idt::TrapFrame;
use crate::fs::{self, Kind, OpenFile};
use crate::mm::vmm::{self, AddressSpace, PROT_R, PROT_W, PROT_X};
use crate::process::{self, Handle, Object, Process, RIGHT_DUP, RIGHT_READ, RIGHT_TRANSFER, RIGHT_WRITE};
use crate::sched;
use crate::syscall::{copy_in, copy_out, EBADF, EEXIST, EFAULT, EINVAL, ENOENT, ENOEXEC, ENOMEM, ENOSYS, ENOTDIR, EPERM, EAGAIN, ETIMEDOUT};
use alloc::{string::String, sync::Arc, vec, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering};
use hkos_kernel::linux_abi::{self as abi, at};

const E2BIG: i64 = -7; const EACCES: i64 = -13; const EXDEV: i64 = -18; const ENODEV: i64 = -19; const ENOTTY: i64 = -25; const ESPIPE: i64 = -29; const ERANGE: i64 = -34; const ENODATA: i64 = -61;
const RESOLVE_NO_SYMLINKS: u64 = 0x04; const RESOLVE_BENEATH: u64 = 0x08; const RESOLVE_IN_ROOT: u64 = 0x10;
const AT_FDCWD: i64 = -100; const AT_EMPTY_PATH: u64 = 0x1000; const AT_EACCESS: u64 = 0x200;
const ARCH_SET_GS: u64 = 0x1001; const ARCH_SET_FS: u64 = 0x1002; const ARCH_GET_FS: u64 = 0x1003; const ARCH_GET_GS: u64 = 0x1004; const ARCH_CET_STATUS: u64 = 0x3001;
const STACK_SIZE: u64 = 8 << 20;
const MAX_IO: u64 = 1 << 20;

#[derive(Clone, Copy, Default)]
pub struct SigAct { pub handler: u64, pub flags: u64, pub restorer: u64, pub mask: u64 }
#[derive(Clone, Copy, Default)]
pub struct AltStack { pub sp: u64, pub size: u64, pub flags: u32 }
const SS_ONSTACK: u32 = 1;
const SS_DISABLE: u32 = 2;
const SS_AUTODISARM: u32 = 0x8000_0000;
const MINSIGSTKSZ: u64 = 2048;
const SA_ONSTACK: u64 = 0x0800_0000;
fn on_sig_stack(rsp: u64, alt: AltStack) -> bool {
    alt.flags & SS_DISABLE == 0 && alt.size > 0 && rsp > alt.sp && rsp.saturating_sub(alt.sp) <= alt.size
}
#[derive(Clone)]
pub struct State { pub compat32: bool, pub tls_base: u64, pub brk_start: u64, pub brk: u64, pub cwd: String, pub exe: String, pub reported: Vec<u64>,
    pub umask: u16,
    pub thread_names: Vec<(u64, [u8; 16])>,
    /// (tid, address) for CLONE_CHILD_CLEARTID / set_tid_address: zeroed and futex-woken on thread exit.
    pub clear_tids: Vec<(u64, u64)>, pub robust_lists: Vec<(u64, u64)>, pub suspend_masks: Vec<(u64, u128)>, pub alt_stacks: Vec<(u64, AltStack)>, pub cloexec: [u64; 4], pub acts: [SigAct; 65],
    /// siginfo of queued signals (sig, si_code, sender pid, sender uid, si_value), oldest first.
    pub rtq: Vec<(u32, i32, u32, u32, u64)>,
    /// NUL-separated argv and environment, shown in /proc/<pid>/cmdline and environ.
    pub cmdline: Vec<u8>, pub environ: Vec<u8>,
    /// Process group and session (job control).
    pub pgid: u64, pub sid: u64,
    /// Job control: the stop signal while stopped (0 = running) and a pending wait report for the parent
    /// (stop signal, or 0xffff after SIGCONT).
    pub stopped: u32, pub report: Option<u32>,
    /// Process security, lifecycle, and timer slack controls (prctl / seccomp).
    pub no_new_privs: bool,
    pub cap_bset: u64,
    pub pdeathsig: u32,
    pub dumpable: u8,
    pub timer_slack_ns: u64,
    pub seccomp_mode: u8,
    pub cpu_affinity: u64,
    pub rlimits: [(u64, u64); 16],
    pub personality: u32,
    pub itimers: [(u64, u64); 3],
    pub membarrier_registered: u32,
}
const SPLICE_F_MOVE: u32 = 1;
const SPLICE_F_NONBLOCK: u32 = 2;
const SPLICE_F_MORE: u32 = 4;
const SPLICE_F_GIFT: u32 = 8;
const SPLICE_F_ALL: u32 = SPLICE_F_MOVE | SPLICE_F_NONBLOCK | SPLICE_F_MORE | SPLICE_F_GIFT;

const fn default_rlimits() -> [(u64, u64); 16] {
    let inf = u64::MAX;
    let mut r = [(inf, inf); 16];
    r[3] = (STACK_SIZE, inf);
    r[7] = (process::MAX_HANDLES as u64, process::MAX_HANDLES as u64);
    r
}

fn online_cpu_mask() -> u64 {
    let mut m = 0u64;
    for i in 0..crate::arch::percpu::MAX_CPUS.min(64) {
        if i == 0 || crate::arch::percpu::get(i).is_some_and(|c| c.online.load(Ordering::Relaxed)) {
            m |= 1u64 << i;
        }
    }
    m.max(1)
}

fn affinity_get_mask(state_mask: u64, online_mask: u64) -> u64 {
    let bounded = state_mask & online_mask;
    if bounded == 0 { online_mask.max(1) } else { bounded }
}

fn affinity_set_mask(state_mask: &mut u64, requested: u64, online_mask: u64) -> Result<u64, i64> {
    let bounded = requested & online_mask;
    if bounded == 0 { return Err(EINVAL); }
    *state_mask = bounded;
    Ok(bounded)
}

fn prlimit_update(
    limits: &mut [(u64, u64); 16],
    res: u32,
    new: Option<(u64, u64)>,
    is_root: bool,
) -> Result<(u64, u64), i64> {
    if res >= 16 { return Err(EINVAL); }
    let idx = res as usize;
    let old = limits[idx];
    if let Some((cur, max)) = new {
        if cur > max { return Err(EINVAL); }
        if !is_root && max > old.1 { return Err(EPERM); }
        limits[idx] = (cur, max);
    }
    Ok(old)
}

static HOSTNAME: crate::sync::SpinLock<([u8; 64], usize)> = crate::sync::SpinLock::new((*b"hkos\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0", 4));
static DOMAINNAME: crate::sync::SpinLock<([u8; 64], usize)> = crate::sync::SpinLock::new((*b"(none)\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0", 6));

fn current_utsname(machine_i686: bool) -> [u8; 390] {
    let mut u = abi::utsname("hkos", "6.1.0-hkos", "#1 HKOS Linux personality");
    let (h, hlen) = *HOSTNAME.lock();
    u[65..130].fill(0);
    let hn = hlen.min(64);
    u[65..65 + hn].copy_from_slice(&h[..hn]);
    let (d, dlen) = *DOMAINNAME.lock();
    u[325..390].fill(0);
    let dn = dlen.min(64);
    u[325..325 + dn].copy_from_slice(&d[..dn]);
    if machine_i686 {
        u[260..325].fill(0);
        u[260..264].copy_from_slice(b"i686");
    }
    u
}

fn personality_update(cur: &mut u32, requested: u64) -> u64 {
    let old = *cur as u64;
    if requested as u32 != u32::MAX {
        *cur = requested as u32;
    }
    old
}

const LINUX_CAPABILITY_VERSION_1: u32 = 0x1998_0330;
const LINUX_CAPABILITY_VERSION_2: u32 = 0x2007_1026;
const LINUX_CAPABILITY_VERSION_3: u32 = 0x2008_0522;

fn cap_version_words(version: u32) -> Option<usize> {
    match version {
        LINUX_CAPABILITY_VERSION_1 => Some(1),
        LINUX_CAPABILITY_VERSION_2 | LINUX_CAPABILITY_VERSION_3 => Some(2),
        _ => None,
    }
}

fn capget_encode(version: u32, target_uid: u32, cap_bset: u64) -> Result<(usize, [u8; 24]), i64> {
    let words = cap_version_words(version).ok_or(EINVAL)?;
    let mask = if target_uid == 0 { cap_bset } else { 0 };
    let mut out = [0u8; 24];
    for w in 0..words {
        let word_mask = (mask >> (w * 32)) as u32;
        let base = w * 12;
        out[base..base + 4].copy_from_slice(&word_mask.to_le_bytes());
        out[base + 4..base + 8].copy_from_slice(&word_mask.to_le_bytes());
    }
    Ok((words * 12, out))
}

fn capset_validate(version: u32, is_root: bool, cap_bset: u64, data: &[u8]) -> Result<(), i64> {
    let words = cap_version_words(version).ok_or(EINVAL)?;
    if data.len() < words * 12 { return Err(EINVAL); }
    let mut eff = 0u64;
    let mut perm = 0u64;
    let mut inh = 0u64;
    for w in 0..words {
        let base = w * 12;
        eff |= (u32::from_le_bytes(data[base..base + 4].try_into().unwrap()) as u64) << (w * 32);
        perm |= (u32::from_le_bytes(data[base + 4..base + 8].try_into().unwrap()) as u64) << (w * 32);
        inh |= (u32::from_le_bytes(data[base + 8..base + 12].try_into().unwrap()) as u64) << (w * 32);
    }
    if eff & !perm != 0 { return Err(EPERM); }
    if !is_root {
        if eff != 0 || perm != 0 || inh != 0 { return Err(EPERM); }
    } else if (perm & !cap_bset) != 0 || (inh & !cap_bset) != 0 {
        return Err(EPERM);
    }
    Ok(())
}

fn timeval_to_ms(sec: i64, usec: i64) -> Result<u64, i64> {
    if sec < 0 || !(0..1_000_000).contains(&usec) { return Err(EINVAL); }
    let ms = (sec as u64).saturating_mul(1000).saturating_add(((usec as u64) + 999) / 1000);
    Ok(ms)
}

fn parse_itimerval(b: &[u8]) -> Result<(u64, u64), i64> {
    if b.len() < 32 { return Err(EINVAL); }
    let int_sec = i64::from_le_bytes(b[0..8].try_into().unwrap());
    let int_usec = i64::from_le_bytes(b[8..16].try_into().unwrap());
    let val_sec = i64::from_le_bytes(b[16..24].try_into().unwrap());
    let val_usec = i64::from_le_bytes(b[24..32].try_into().unwrap());
    Ok((timeval_to_ms(int_sec, int_usec)?, timeval_to_ms(val_sec, val_usec)?))
}

fn encode_itimerval(int_ms: u64, rem_ms: u64) -> [u8; 32] {
    let mut b = [0u8; 32];
    b[0..8].copy_from_slice(&(int_ms / 1000).to_le_bytes());
    b[8..16].copy_from_slice(&((int_ms % 1000) * 1000).to_le_bytes());
    b[16..24].copy_from_slice(&(rem_ms / 1000).to_le_bytes());
    b[24..32].copy_from_slice(&((rem_ms % 1000) * 1000).to_le_bytes());
    b
}

fn itimer_get(timers: &[(u64, u64); 3], which: usize, now_ms: u64) -> (u64, u64) {
    let (deadline, interval) = timers[which];
    let rem = if deadline == 0 { 0 } else { deadline.saturating_sub(now_ms) };
    (interval, rem)
}

fn itimer_set(timers: &mut [(u64, u64); 3], which: usize, now_ms: u64, int_ms: u64, val_ms: u64) -> (u64, u64) {
    let old = itimer_get(timers, which, now_ms);
    timers[which] = if val_ms == 0 {
        (0, 0)
    } else {
        (now_ms.saturating_add(val_ms), int_ms)
    };
    old
}

fn itimer_tick(timers: &mut [(u64, u64); 3], now_ms: u64) -> [bool; 3] {
    let mut fired = [false; 3];
    for i in 0..3 {
        let (deadline, interval) = timers[i];
        if deadline != 0 && now_ms >= deadline {
            fired[i] = true;
            timers[i].0 = if interval > 0 { now_ms.saturating_add(interval) } else { 0 };
        }
    }
    fired
}

const MREMAP_MAYMOVE: u64 = 1;
const MREMAP_FIXED: u64 = 2;
const MREMAP_DONTUNMAP: u64 = 4;

fn add_vma_from(space: &mut AddressSpace, start: u64, len: u64, prot: u8, tmpl: &vmm::Vma, rel_off: u64) -> Result<(), i64> {
    if tmpl.shared == vmm::SHARED_FILE {
        space.add_shared_vma(start, len, prot, tmpl.file.map(|f| (f.id, f.offset + rel_off)))
    } else if tmpl.shared == vmm::SHARED_ANON {
        if let Some(f) = tmpl.file {
            space.add_shared_shm_vma(start, len, prot, f.id, f.offset + rel_off)
        } else {
            space.add_shared_vma(start, len, prot, None)
        }
    } else if let Some(f) = tmpl.file {
        space.add_file_vma(start, len, prot, f.id, f.offset + rel_off)
    } else {
        space.add_vma(start, len, prot)
    }
}

fn mremap_impl(p: &Process, old_addr: u64, old_size: u64, new_size: u64, flags: u64, new_addr: u64) -> Result<u64, i64> {
    if old_addr % 4096 != 0 || new_size == 0 || old_size == 0 { return Err(EINVAL); }
    if flags & !(MREMAP_MAYMOVE | MREMAP_FIXED | MREMAP_DONTUNMAP) != 0 { return Err(EINVAL); }
    if flags & MREMAP_FIXED != 0 && flags & MREMAP_MAYMOVE == 0 { return Err(EINVAL); }
    if flags & MREMAP_DONTUNMAP != 0 && (flags & MREMAP_MAYMOVE == 0 || old_size != new_size) { return Err(EINVAL); }
    let old_len = old_size.checked_add(4095).ok_or(EINVAL)? & !4095;
    let new_len = new_size.checked_add(4095).ok_or(ENOMEM)? & !4095;
    if !crate::mm::is_user_range(old_addr, old_len) { return Err(EFAULT); }
    let mut space = p.space.lock();
    let vma = space.find(old_addr).ok_or(EFAULT)?;
    let old_end = old_addr.checked_add(old_len).ok_or(EFAULT)?;
    if old_end > vma.end { return Err(EFAULT); }

    let fixed = flags & MREMAP_FIXED != 0;
    let dontunmap = flags & MREMAP_DONTUNMAP != 0;
    if fixed {
        if new_addr % 4096 != 0 || !crate::mm::is_user_range(new_addr, new_len) { return Err(EINVAL); }
        let new_end = new_addr.checked_add(new_len).ok_or(EINVAL)?;
        if new_addr < old_end && old_addr < new_end { return Err(EINVAL); }
    } else if !dontunmap {
        if new_len <= old_len {
            if new_len < old_len {
                space.unmap(old_addr + new_len, old_len - new_len)?;
            }
            return Ok(old_addr);
        }
        let grow = new_len - old_len;
        if crate::mm::is_user_range(old_end, grow)
            && !space.vmas.range(..old_end + grow).next_back().is_some_and(|(_, v)| v.end > old_end)
        {
            add_vma_from(&mut space, old_end, grow, vma.prot, &vma, old_end - vma.start)?;
            return Ok(old_addr);
        }
        if flags & MREMAP_MAYMOVE == 0 { return Err(ENOMEM); }
    }

    let dst = if fixed {
        let _ = space.unmap(new_addr, new_len);
        new_addr
    } else {
        space.find_free(new_len).ok_or(ENOMEM)?
    };
    let tmp_prot = if vma.shared == 0 && vma.prot & PROT_R != 0 { vma.prot | PROT_W } else { vma.prot };
    add_vma_from(&mut space, dst, new_len, tmp_prot, &vma, old_addr - vma.start)?;
    if vma.shared == 0 && vma.prot & PROT_R != 0 {
        let copy_len = old_len.min(new_len);
        let mut page_buf = [0u8; 4096];
        let mut off = 0u64;
        while off < copy_len {
            if crate::mm::paging::entry(space.root, old_addr + off).is_some()
                && space.copy_in(old_addr + off, &mut page_buf)
            {
                let _ = space.copy_out(dst + off, &page_buf);
            }
            off += 4096;
        }
        if tmp_prot != vma.prot {
            let _ = space.protect(dst, new_len, vma.prot);
        }
    }
    if !dontunmap {
        space.unmap(old_addr, old_len)?;
    }
    Ok(dst)
}

fn encode_rusage(compat32: bool, utime_us: u64, stime_us: u64, maxrss_kb: u64, minflt: u64) -> Vec<u8> {
    let (usec_s, usec_u) = (utime_us / 1_000_000, utime_us % 1_000_000);
    let (ssec_s, ssec_u) = (stime_us / 1_000_000, stime_us % 1_000_000);
    if compat32 {
        let mut b = vec![0u8; 72];
        b[0..4].copy_from_slice(&(usec_s as i32).to_le_bytes());
        b[4..8].copy_from_slice(&(usec_u as i32).to_le_bytes());
        b[8..12].copy_from_slice(&(ssec_s as i32).to_le_bytes());
        b[12..16].copy_from_slice(&(ssec_u as i32).to_le_bytes());
        b[16..20].copy_from_slice(&(maxrss_kb.min(i32::MAX as u64) as i32).to_le_bytes());
        b[32..36].copy_from_slice(&(minflt.min(i32::MAX as u64) as i32).to_le_bytes());
        b
    } else {
        let mut b = vec![0u8; 144];
        b[0..8].copy_from_slice(&(usec_s as i64).to_le_bytes());
        b[8..16].copy_from_slice(&(usec_u as i64).to_le_bytes());
        b[16..24].copy_from_slice(&(ssec_s as i64).to_le_bytes());
        b[24..32].copy_from_slice(&(ssec_u as i64).to_le_bytes());
        b[32..40].copy_from_slice(&(maxrss_kb.min(i64::MAX as u64) as i64).to_le_bytes());
        b[64..72].copy_from_slice(&(minflt.min(i64::MAX as u64) as i64).to_le_bytes());
        b
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SpliceEndpoint {
    PipeRead,
    PipeWrite,
    File { writable: bool, is_dir: bool },
    Other,
}

fn splice_validate(
    in_ep: SpliceEndpoint,
    off_in: Option<i64>,
    out_ep: SpliceEndpoint,
    off_out: Option<i64>,
    flags: u32,
) -> Result<(), i64> {
    if flags & !SPLICE_F_ALL != 0 { return Err(EINVAL); }
    let in_pipe = match in_ep {
        SpliceEndpoint::PipeRead => true,
        SpliceEndpoint::PipeWrite => return Err(EBADF),
        SpliceEndpoint::File { is_dir: true, .. } | SpliceEndpoint::Other => return Err(EINVAL),
        SpliceEndpoint::File { is_dir: false, .. } => false,
    };
    let out_pipe = match out_ep {
        SpliceEndpoint::PipeWrite => true,
        SpliceEndpoint::PipeRead => return Err(EBADF),
        SpliceEndpoint::File { writable: false, .. } => return Err(EBADF),
        SpliceEndpoint::File { is_dir: true, .. } | SpliceEndpoint::Other => return Err(EINVAL),
        SpliceEndpoint::File { writable: true, is_dir: false } => false,
    };
    if !in_pipe && !out_pipe { return Err(EINVAL); }
    if in_pipe && off_in.is_some() { return Err(ESPIPE); }
    if out_pipe && off_out.is_some() { return Err(ESPIPE); }
    if let Some(o) = off_in { if o < 0 { return Err(EINVAL); } }
    if let Some(o) = off_out { if o < 0 { return Err(EINVAL); } }
    Ok(())
}

const CAP_LAST_CAP: u64 = 40;
const DEFAULT_CAP_BSET: u64 = (1u64 << (CAP_LAST_CAP + 1)) - 1;
const DEFAULT_TIMER_SLACK_NS: u64 = 50_000;
const UIO_MAXIOV: u64 = 1024;
const MSG_DONTWAIT: u64 = 0x40;
const MSG_WAITFORONE: u64 = 0x1_0000;
const EOPNOTSUPP: i64 = -95;
const ENOTSOCK: i64 = -88;
const SECCOMP_SET_MODE_STRICT: u64 = 0;
const SECCOMP_SET_MODE_FILTER: u64 = 1;
const SECCOMP_GET_ACTION_AVAIL: u64 = 2;
const SECCOMP_GET_NOTIF_SIZES: u64 = 3;
const SECCOMP_RET_KILL_PROCESS: u32 = 0x8000_0000;
const SECCOMP_RET_KILL_THREAD: u32 = 0x0000_0000;
const SECCOMP_RET_ALLOW: u32 = 0x7fff_0000;
const XATTR_CREATE: u32 = 1;
const XATTR_REPLACE: u32 = 2;
const XATTR_NAME_MAX: usize = 255;
const XATTR_SIZE_MAX: usize = 65536;
const XATTR_LIST_MAX: usize = 65536;
const FALLOC_FL_KEEP_SIZE: u64 = 1;
const LOCK_SH: u32 = 1;
const LOCK_EX: u32 = 2;
const LOCK_NB: u32 = 4;
const LOCK_UN: u32 = 8;

struct XattrStore {
    inodes: alloc::collections::BTreeMap<u64, alloc::collections::BTreeMap<String, Vec<u8>>>,
}

impl XattrStore {
    const fn new() -> Self {
        Self { inodes: alloc::collections::BTreeMap::new() }
    }

    fn validate_name(name: &str) -> Result<(), i64> {
        if name.is_empty() { return Err(EINVAL); }
        if name.len() > XATTR_NAME_MAX { return Err(ERANGE); }
        Ok(())
    }

    fn set(&mut self, ino: u64, name: &str, value: Vec<u8>, flags: u32) -> Result<(), i64> {
        Self::validate_name(name)?;
        if flags & !(XATTR_CREATE | XATTR_REPLACE) != 0 || flags == (XATTR_CREATE | XATTR_REPLACE) {
            return Err(EINVAL);
        }
        if value.len() > XATTR_SIZE_MAX { return Err(E2BIG); }
        let map = self.inodes.entry(ino).or_default();
        let exists = map.contains_key(name);
        if flags & XATTR_CREATE != 0 && exists { return Err(EEXIST); }
        if flags & XATTR_REPLACE != 0 && !exists { return Err(ENODATA); }
        if !exists {
            let list_len: usize = map.keys().map(|k| k.len() + 1).sum();
            if list_len.saturating_add(name.len() + 1) > XATTR_LIST_MAX {
                if map.is_empty() { self.inodes.remove(&ino); }
                return Err(E2BIG);
            }
        }
        map.insert(String::from(name), value);
        Ok(())
    }

    fn get(&self, ino: u64, name: &str) -> Result<Vec<u8>, i64> {
        Self::validate_name(name)?;
        self.inodes.get(&ino).and_then(|m| m.get(name)).cloned().ok_or(ENODATA)
    }

    fn list(&self, ino: u64) -> Vec<u8> {
        let mut out = Vec::new();
        if let Some(m) = self.inodes.get(&ino) {
            for k in m.keys() {
                out.extend_from_slice(k.as_bytes());
                out.push(0);
            }
        }
        out
    }

    fn remove(&mut self, ino: u64, name: &str) -> Result<(), i64> {
        Self::validate_name(name)?;
        let Some(m) = self.inodes.get_mut(&ino) else { return Err(ENODATA); };
        if m.remove(name).is_none() { return Err(ENODATA); }
        if m.is_empty() { self.inodes.remove(&ino); }
        Ok(())
    }
}

static XATTRS: crate::sync::SpinLock<XattrStore> = crate::sync::SpinLock::new(XattrStore::new());
impl State { fn cloexec(&mut self, fd: u64, on: bool) { if fd < 256 { let (w, b) = ((fd / 64) as usize, 1u64 << (fd % 64)); if on { self.cloexec[w] |= b } else { self.cloexec[w] &= !b } } } }

// ---- Pipes -------------------------------------------------------------------------------------
const PIPE_CAP: usize = 64 * 1024;
pub struct Pipe { buf: crate::sync::SpinLock<alloc::collections::VecDeque<u8>>, readers: sched::WaitQueue, writers: sched::WaitQueue,
    rclosed: AtomicBool, wclosed: AtomicBool }
/// One end of a pipe. Each pipe has exactly one read and one write `PipeEnd`; handles share them by
/// `Arc`, so dropping the last handle (close, exit, exec close-on-exec) closes that side.
pub struct PipeEnd { pipe: Arc<Pipe>, write: bool, pub nonblock: AtomicBool }
impl Drop for PipeEnd {
    fn drop(&mut self) { if self.write { self.pipe.wclosed.store(true, Ordering::Release) } else { self.pipe.rclosed.store(true, Ordering::Release) } self.pipe.readers.wake_all(); self.pipe.writers.wake_all(); }
}
pub(crate) fn pipe_pair(nonblock: bool) -> (Arc<PipeEnd>, Arc<PipeEnd>) {
    let p = Arc::new(Pipe { buf: crate::sync::SpinLock::new(Default::default()), readers: sched::WaitQueue::new(), writers: sched::WaitQueue::new(), rclosed: AtomicBool::new(false), wclosed: AtomicBool::new(false) });
    (Arc::new(PipeEnd { pipe: p.clone(), write: false, nonblock: AtomicBool::new(nonblock) }), Arc::new(PipeEnd { pipe: p, write: true, nonblock: AtomicBool::new(nonblock) }))
}
pub(crate) const EINTR: i64 = -4; const EPIPE: i64 = -32;
/// poll(): (readable, writable, hung up) for one pipe end.
pub(crate) fn pipe_poll(e: &PipeEnd) -> (bool, bool, bool) {
    let n = e.pipe.buf.lock().len();
    if e.write { let hup = e.pipe.rclosed.load(Ordering::Acquire); (false, hup || n < PIPE_CAP, hup) }
    else { let hup = e.pipe.wclosed.load(Ordering::Acquire); (n > 0 || hup, false, hup) }
}
/// A blocking call ends with EINTR only for a kill or a signal that will run a handler or terminate;
/// ignored ones (e.g. default SIGCHLD) are left to be discarded on return to user mode.
pub(crate) fn interrupted() -> bool {
    if sched::current_killed() { return true; }
    let m = sched::deliverable_signals(); if m == 0 { return false; }
    let Some(p) = process::current() else { return true };
    let g = p.linux.lock();
    let Some(st) = g.as_ref() else { return true };
    (1..65u32).any(|n| m & (1u128 << n) != 0 && { let h = st.acts[n as usize].handler; !(h == 1 || (h == 0 && abi::default_ignored(n))) })
}
pub(crate) fn pipe_read(e: &PipeEnd, max: usize) -> Result<Vec<u8>, i64> {
    loop {
        {
            let mut b = e.pipe.buf.lock();
            if !b.is_empty() { let n = max.min(b.len()); let v: Vec<u8> = b.drain(..n).collect(); drop(b); e.pipe.writers.wake_all(); return Ok(v); }
            if e.pipe.wclosed.load(Ordering::Acquire) || max == 0 { return Ok(Vec::new()); }
            if e.nonblock.load(Ordering::Relaxed) { return Err(EAGAIN); }
            e.pipe.readers.prepare(Some(crate::time::ms_to_ticks(50)));
        }
        sched::schedule();
        if interrupted() { return Err(EINTR); }
    }
}
pub(crate) fn pipe_peek(e: &PipeEnd, max: usize) -> Result<Vec<u8>, i64> {
    loop {
        {
            let b = e.pipe.buf.lock();
            if !b.is_empty() { let n = max.min(b.len()); return Ok(b.iter().take(n).copied().collect()); }
            if e.pipe.wclosed.load(Ordering::Acquire) || max == 0 { return Ok(Vec::new()); }
            if e.nonblock.load(Ordering::Relaxed) { return Err(EAGAIN); }
            e.pipe.readers.prepare(Some(crate::time::ms_to_ticks(50)));
        }
        sched::schedule();
        if interrupted() { return Err(EINTR); }
    }
}
pub(crate) fn pipe_write(p: &Process, e: &PipeEnd, data: &[u8]) -> Result<u64, i64> {
    let mut done = 0;
    while done < data.len() {
        if e.pipe.rclosed.load(Ordering::Acquire) {
            if done > 0 { return Ok(done as u64); }
            // SIGPIPE unless ignored or handled; the write itself fails with EPIPE.
            let _ = sched::signal_process(p.pid, 13); return Err(EPIPE);
        }
        {
            let mut b = e.pipe.buf.lock();
            let room = PIPE_CAP - b.len();
            if room > 0 { let n = room.min(data.len() - done); b.extend(&data[done..done + n]); done += n; drop(b); e.pipe.readers.wake_all(); continue; }
            if e.nonblock.load(Ordering::Relaxed) { return if done > 0 { Ok(done as u64) } else { Err(EAGAIN) }; }
            e.pipe.writers.prepare(Some(crate::time::ms_to_ticks(50)));
        }
        sched::schedule();
        if interrupted() { return if done > 0 { Ok(done as u64) } else { Err(EINTR) }; }
    }
    Ok(done as u64)
}

/// Non-blocking kernel-side write into a pipe (used by compositor tasks without a user `Process`).
pub(crate) fn pipe_try_write(e: &PipeEnd, data: &[u8]) -> usize {
    if e.pipe.rclosed.load(Ordering::Acquire) { return 0; }
    let mut b = e.pipe.buf.lock();
    let room = PIPE_CAP.saturating_sub(b.len());
    let n = room.min(data.len());
    if n > 0 { b.extend(&data[..n]); drop(b); e.pipe.readers.wake_all(); }
    n
}

fn prot_of(flags: u32) -> u8 { (if flags & 4 != 0 { PROT_R } else { 0 }) | (if flags & 2 != 0 { PROT_W } else { 0 }) | (if flags & 1 != 0 { PROT_X } else { 0 }) }

/// Map every PT_LOAD of `img` at `bias` with exactly its own protection.
fn map_image(space: &mut AddressSpace, file: &[u8], img: &abi::Image, bias: u64) -> Result<(), i64> {
    for s in &img.segs {
        let prot = prot_of(s.flags);
        if prot & PROT_W != 0 && prot & PROT_X != 0 { return Err(ENOEXEC); } // W^X
        let va = bias.checked_add(s.vaddr).ok_or(ENOEXEC)?;
        let start = va & !(abi::PAGE - 1);
        let end = va.checked_add(s.memsz).and_then(|v| v.checked_add(abi::PAGE - 1)).ok_or(ENOEXEC)? & !(abi::PAGE - 1);
        if end <= start { return Err(ENOEXEC); }
        if !crate::mm::is_user_range(start, end - start) { return Err(ENOEXEC); }
        space.add_vma(start, end - start, prot)?;
        let file_end = s.offset.checked_add(s.filesz).ok_or(ENOEXEC)?;
        let data = file.get(s.offset as usize..file_end as usize).ok_or(ENOEXEC)?;
        space.map_with_data(va, s.memsz, data, prot).map_err(|_| ENOMEM)?;
    }
    Ok(())
}

fn map_image_node(space: &mut AddressSpace, node: &alloc::sync::Arc<crate::fs::Node>, img: &abi::Image, bias: u64) -> Result<(), i64> {
    for s in &img.segs {
        let prot = prot_of(s.flags);
        if prot & PROT_W != 0 && prot & PROT_X != 0 { return Err(ENOEXEC); }
        let va = bias.checked_add(s.vaddr).ok_or(ENOEXEC)?;
        let start = va & !(abi::PAGE - 1);
        let end = va.checked_add(s.memsz).and_then(|v| v.checked_add(abi::PAGE - 1)).ok_or(ENOEXEC)? & !(abi::PAGE - 1);
        if end <= start || !crate::mm::is_user_range(start, end - start) { return Err(ENOEXEC); }
        space.add_vma(start, end - start, prot)?;
        if s.offset.checked_add(s.filesz).is_none_or(|e| e > node.size() as u64) { return Err(ENOEXEC); }
        space.map_with_reader(va, s.memsz, s.filesz, prot, |off, dst| {
            let file_off = s.offset.checked_add(off).ok_or(crate::mm::paging::MapError::OutOfMemory)?;
            crate::fs::read_at_node(node, file_off as usize, dst).map_err(|_| crate::mm::paging::MapError::OutOfMemory)?;
            Ok(())
        }).map_err(|_| ENOMEM)?;
    }
    Ok(())
}

pub fn spawn(path: &str, image: &[u8], img: abi::Image, args: &[u8], ppid: sched::Pid) -> Result<sched::Pid, i64> {
    spawn_with(path, &img, args, ppid, |sp, bias| map_image(sp, image, &img, bias))
}

pub fn spawn_node(path: &str, node: &alloc::sync::Arc<crate::fs::Node>, img: abi::Image, args: &[u8], ppid: sched::Pid) -> Result<sched::Pid, i64> {
    spawn_with(path, &img, args, ppid, |sp, bias| map_image_node(sp, node, &img, bias))
}

fn spawn_with(path: &str, img: &abi::Image, args: &[u8], ppid: sched::Pid, map_fn: impl FnOnce(&mut AddressSpace, u64) -> Result<(), i64>) -> Result<sched::Pid, i64> {
    let (uid, gid) = process::get(ppid).map(|p| (p.uid, p.gid)).unwrap_or_else(|| { let u = process::SESSION_UID.load(core::sync::atomic::Ordering::Relaxed); (u, u) });
    let mut space = AddressSpace::new().ok_or(ENOMEM)?;
    space.mmap_next = 0x4000_0000;
    let mut argv: Vec<String> = vec![String::from(path)]; argv.extend(abi::split_args(args));
    let envp = launch_environment(path, uid);
    match build_with(&mut space, path, img, &argv, &envp, uid, gid, map_fn) {
        Ok((frame, st)) => {
            let name = path.rsplit('/').next().unwrap_or(path);
            let p = process::register(ppid, name, space, process::default_handles());
            p.set_linux_personality(st);
            crate::audit::log(&alloc::format!("exec linux pid={} parent={} path={}", p.pid, ppid, path));
            crate::kprintln!("HKOS_LINUX_EXEC pid={} path={} interp={}", p.pid, path, img.interp.as_deref().unwrap_or("none"));
            if let Err(e) = process::add_thread(&p, frame, false) { process::discard_unstarted(&p); return Err(e); }
            Ok(p.pid)
        }
        Err(e) => { space.destroy(); crate::kprintln!("HKOS_LINUX_EXEC_REFUSED path={} errno={}", path, e); Err(e) }
    }
}

struct Elf32 {
    etype: u16,
    entry: u64,
    phoff: u64,
    phnum: u16,
    segs: Vec<(u64, u64, u64, u64, u64, u64, u32)>,
    interp: Option<String>,
    phdr_va: Option<u64>,
    tls: Option<(usize, usize, usize, usize)>,
    lo: u64,
    hi: u64,
}

fn parse32(image: &[u8]) -> Result<Elf32, i64> {
    fn word(b: &[u8], o: usize) -> Result<u64, i64> {
        Ok(u32::from_le_bytes(b.get(o..o + 4).ok_or(ENOEXEC)?.try_into().map_err(|_| ENOEXEC)?) as u64)
    }
    fn half(b: &[u8], o: usize) -> Result<u16, i64> {
        Ok(u16::from_le_bytes(b.get(o..o + 2).ok_or(ENOEXEC)?.try_into().map_err(|_| ENOEXEC)?))
    }
    if image.len() < 52 || image.get(..7) != Some(&b"\x7fELF\x01\x01\x01"[..]) { return Err(ENOEXEC); }
    let etype = half(image, 16)?;
    if !matches!(etype, 2 | 3) || half(image, 18)? != 3 || word(image, 20)? != 1 || half(image, 40)? != 52 || half(image, 42)? != 32 {
        return Err(ENOEXEC);
    }
    let entry = word(image, 24)?;
    let phoff = word(image, 28)?;
    let phnum = half(image, 44)?;
    if phnum == 0 || phnum > 128 || (phoff as usize).checked_add(phnum as usize * 32).is_none_or(|e| e > image.len()) {
        return Err(ENOEXEC);
    }
    let mut segs = Vec::new();
    let mut total = 0u64;
    let mut executable = false;
    let mut interp = None;
    let mut phdr_va = None;
    let mut tls = None;
    for i in 0..phnum as usize {
        let o = phoff as usize + i * 32;
        let typ = word(image, o)?;
        match typ {
            1 => { // PT_LOAD
                let (file, va, fs, ms, flags) = (word(image, o + 4)?, word(image, o + 8)?, word(image, o + 16)?, word(image, o + 20)?, word(image, o + 24)?);
                if fs > ms || file + fs > image.len() as u64 || flags & 3 == 3 || file % 4096 != va % 4096 { return Err(ENOEXEC); }
                if etype == 2 && (va < crate::mm::USER_BASE || va + ms > 0xb000_0000) { return Err(ENOEXEC); }
                if ms == 0 { continue; }
                let start = va & !4095;
                let end = (va + ms + 4095) & !4095;
                total += end - start;
                if total > 256 * 1024 * 1024 { return Err(ENOEXEC); }
                if flags & 1 != 0 && entry >= va && entry < va + ms { executable = true; }
                segs.push((start, end, va, file, fs, ms, flags as u32));
            }
            3 => { // PT_INTERP
                let off = word(image, o + 4)? as usize;
                let fs = word(image, o + 16)? as usize;
                let raw = image.get(off..off.checked_add(fs).ok_or(ENOEXEC)?).ok_or(ENOEXEC)?;
                let s = raw.strip_suffix(&[0]).ok_or(ENOEXEC)?;
                let s = core::str::from_utf8(s).map_err(|_| ENOEXEC)?;
                if !s.starts_with('/') || s.len() > 255 || s.contains('\0') { return Err(ENOEXEC); }
                interp = Some(String::from(s));
            }
            6 => phdr_va = Some(word(image, o + 8)?), // PT_PHDR
            7 => { // PT_TLS
                let off = word(image, o + 4)? as usize;
                let fs = word(image, o + 16)? as usize;
                let ms = word(image, o + 20)? as usize;
                let align = word(image, o + 28)? as usize;
                if fs > ms || off.checked_add(fs).is_none_or(|e| e > image.len()) || ms > 32 * 1024 * 1024 {
                    return Err(ENOEXEC);
                }
                tls = Some((off, fs, ms, align));
            }
            _ => {}
        }
    }
    segs.sort_by_key(|s| s.0);
    if segs.is_empty() || !executable || segs.windows(2).any(|w| w[0].1 > w[1].0) { return Err(ENOEXEC); }
    let lo = segs[0].0;
    let hi = segs.iter().map(|s| s.1).max().unwrap();
    Ok(Elf32 { etype, entry, phoff, phnum, segs, interp, phdr_va, tls, lo, hi })
}

fn map_segs32(space: &mut AddressSpace, image: &[u8], segs: &[(u64, u64, u64, u64, u64, u64, u32)], bias: u64) -> Result<(), i64> {
    for &(start, end, va, file, fs, ms, flags) in segs {
        let prot = PROT_R | if flags & 2 != 0 { PROT_W } else { 0 } | if flags & 1 != 0 { PROT_X } else { 0 };
        let s = bias.wrapping_add(start);
        let v = bias.wrapping_add(va);
        if s < crate::mm::USER_BASE || bias.wrapping_add(end) > 0xb000_0000 { return Err(ENOEXEC); }
        space.add_vma(s, end - start, prot)?;
        space.map_with_data(v, ms, &image[file as usize..(file + fs) as usize], prot).map_err(|_| ENOMEM)?;
    }
    Ok(())
}

fn initial_stack32(space: &mut AddressSpace, top: u64, argv: &[String], envp: &[String], auxv: &[(u32, u32)], rnd: &[u8; 16], execfn: &str) -> Result<u64, i64> {
    let mut sp = top;
    let push_bytes = |space: &mut AddressSpace, sp: &mut u64, b: &[u8]| -> Result<u32, i64> {
        *sp -= b.len() as u64;
        if !space.copy_out(*sp, b) { return Err(ENOMEM); }
        Ok(*sp as u32)
    };
    let push_cstr = |space: &mut AddressSpace, sp: &mut u64, s: &[u8]| -> Result<u32, i64> {
        let addr = push_bytes(space, sp, &[0])?;
        let _ = addr;
        push_bytes(space, sp, s)
    };
    let rnd_va = push_bytes(space, &mut sp, rnd)?;
    let fn_va = push_cstr(space, &mut sp, execfn.as_bytes())?;
    let plat_va = push_cstr(space, &mut sp, b"i686")?;
    let mut env_ptrs = Vec::with_capacity(envp.len());
    for e in envp { env_ptrs.push(push_cstr(space, &mut sp, e.as_bytes())?); }
    let mut arg_ptrs = Vec::with_capacity(argv.len());
    for a in argv { arg_ptrs.push(push_cstr(space, &mut sp, a.as_bytes())?); }
    let mut words: Vec<u32> = Vec::with_capacity(1 + arg_ptrs.len() + 1 + env_ptrs.len() + 1 + (auxv.len() + 4) * 2);
    words.push(arg_ptrs.len() as u32);
    words.extend(arg_ptrs);
    words.push(0);
    words.extend(env_ptrs);
    words.push(0);
    for &(k, v) in auxv { words.push(k); words.push(v); }
    words.extend([at::PLATFORM as u32, plat_va, at::RANDOM as u32, rnd_va, at::EXECFN as u32, fn_va, at::NULL as u32, 0]);
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    sp = (sp - bytes.len() as u64) & !15;
    if !space.copy_out(sp, &bytes) { return Err(ENOMEM); }
    Ok(sp)
}

fn build32(space: &mut AddressSpace, path: &str, image: &[u8], argv: &[String], envp: &[String], uid: u32, gid: u32) -> Result<(TrapFrame, State, Option<u64>, Option<String>), i64> {
    let img = parse32(image)?;
    let bias = if img.etype == 3 {
        let base = 0x1000_0000u64;
        if base + (img.hi - img.lo) > 0x4000_0000 { return Err(ENOMEM); }
        base.wrapping_sub(img.lo)
    } else {
        0
    };
    map_segs32(space, image, &img.segs, bias)?;
    let main_entry = bias.wrapping_add(img.entry);
    let phdr_end = img.phoff + img.phnum as u64 * 32;
    let phdr = img.phdr_va
        .or_else(|| img.segs.iter().find(|s| s.3 <= img.phoff && phdr_end <= s.3 + s.4).map(|s| s.2 + (img.phoff - s.3)))
        .map(|v| bias.wrapping_add(v))
        .unwrap_or(0);
    let (mut at_base, mut start_entry) = (0u64, main_entry);
    if let Some(ref ip_raw) = img.interp {
        let ip = resolve(None, ip_raw, true)?;
        fs::access(&ip, uid, gid, 5).map_err(|e| e.errno())?;
        let idata = fs::read_all(&ip).map_err(|e| e.errno())?;
        let ii = parse32(&idata)?;
        if ii.etype != 3 || ii.interp.is_some() { return Err(ENOEXEC); }
        let ilen = ii.hi - ii.lo;
        let iat = space.find_free(ilen).ok_or(ENOMEM)?;
        if iat + ilen > 0xb000_0000 { return Err(ENOMEM); }
        let ibias = iat.wrapping_sub(ii.lo);
        map_segs32(space, &idata, &ii.segs, ibias)?;
        at_base = ibias;
        start_entry = ibias.wrapping_add(ii.entry);
    }
    let mut tls_base = None;
    if let Some((tls_off, tls_fs, tls_ms, tls_align)) = img.tls {
        if tls_ms > 0 {
            let align = (tls_align as u64).max(16).next_power_of_two().min(4096);
            let block_sz = ((tls_ms as u64) + align - 1) & !(align - 1);
            let total_sz = (block_sz + 64 + 4095) & !4095;
            let tls_va = space.find_free(total_sz).ok_or(ENOMEM)?;
            if tls_va + total_sz > 0xb000_0000 { return Err(ENOMEM); }
            space.add_vma(tls_va, total_sz, PROT_R | PROT_W)?;
            space.map_with_data(tls_va, total_sz, &[], PROT_R | PROT_W).map_err(|_| ENOMEM)?;
            if tls_fs > 0 && !space.copy_out(tls_va, &image[tls_off..tls_off + tls_fs]) { return Err(ENOMEM); }
            let tp = tls_va + block_sz;
            if !space.copy_out(tp, &(tp as u32).to_le_bytes()) { return Err(ENOMEM); }
            tls_base = Some(tp);
        }
    }
    let top = 0xbff0_0000u64;
    space.add_vma(top - STACK_SIZE, STACK_SIZE, PROT_R | PROT_W)?;
    let mut rnd = [0u8; 16];
    crate::random::fill(&mut rnd).map_err(|_| EAGAIN)?;
    let auxv = [
        (at::PHDR as u32, phdr as u32),
        (at::PHENT as u32, 32),
        (at::PHNUM as u32, img.phnum as u32),
        (at::PAGESZ as u32, 4096),
        (at::BASE as u32, at_base as u32),
        (at::FLAGS as u32, 0),
        (at::ENTRY as u32, main_entry as u32),
        (at::UID as u32, uid),
        (at::EUID as u32, uid),
        (at::GID as u32, gid),
        (at::EGID as u32, gid),
        (at::SECURE as u32, 0),
        (at::CLKTCK as u32, 100),
    ];
    let sp = initial_stack32(space, top, argv, envp, &auxv, &rnd, path)?;
    let mut f = sched::user_frame(start_entry, sp, 0, 0);
    f.cs = crate::arch::gdt::USER_CS32 as u64;
    let brk = abi::align_up(bias.wrapping_add(img.hi));
    let z = |v: &[String]| { let mut o = Vec::new(); for a in v { o.extend_from_slice(a.as_bytes()); o.push(0); } o };
    let st = State {
        compat32: true, tls_base: tls_base.unwrap_or(0), brk_start: brk, brk,
        cwd: String::from("/"), exe: String::from(path), reported: Vec::new(), umask: 0o022,
        thread_names: Vec::new(), clear_tids: Vec::new(), robust_lists: Vec::new(),
        suspend_masks: Vec::new(), alt_stacks: Vec::new(), cloexec: [0; 4],
        acts: [SigAct::default(); 65], rtq: Vec::new(),
        cmdline: z(argv), environ: z(envp), pgid: 0, sid: 0, stopped: 0, report: None,
        no_new_privs: false, cap_bset: DEFAULT_CAP_BSET, pdeathsig: 0, dumpable: 1,
        timer_slack_ns: DEFAULT_TIMER_SLACK_NS, seccomp_mode: 0,
        cpu_affinity: u64::MAX, rlimits: default_rlimits(),
        personality: 0, itimers: [(0, 0); 3], membarrier_registered: 0,
    };
    Ok((f, st, tls_base, img.interp))
}

/// i386 ELF execution (static and dynamic via PT_INTERP, with PT_TLS setup).
pub fn spawn32(path: &str, image: &[u8], args: &[u8], ppid: sched::Pid) -> Result<sched::Pid, i64> {
    let (uid, gid) = process::get(ppid).map(|p| (p.uid, p.gid)).unwrap_or_else(|| { let u = process::SESSION_UID.load(Ordering::Relaxed); (u, u) });
    let mut space = AddressSpace::new().ok_or(ENOMEM)?;
    space.mmap_next = 0x4000_0000;
    let mut argv = vec![String::from(path)];
    argv.extend(abi::split_args(&args[..args.len().min(4000)]));
    let envp = launch_environment(path, uid);
    let (frame, st, _tls_base, interp) = match build32(&mut space, path, image, &argv, &envp, uid, gid) {
        Ok(v) => v,
        Err(e) => { space.destroy(); return Err(e); }
    };
    let p = process::register(ppid, path.rsplit('/').next().unwrap_or(path), space, process::default_handles());
    p.set_linux_personality(st);
    crate::kprintln!("HKOS_LINUX_EXEC pid={} path={} interp={} compat32=1", p.pid, path, interp.as_deref().unwrap_or("none"));
    if let Err(e) = process::add_thread(&p, frame, false) { process::discard_unstarted(&p); return Err(e); }
    Ok(p.pid)
}

/// Translate an i386 syscall number to its layout-independent x86-64 equivalent.
fn translate_i386_syscall(nr: u32) -> Option<u64> {
    Some(match nr {
        1 => 60, 2 => 57, 3 => 0, 4 => 1, 5 => 2, 6 => 3, 8 => 85,
        9 => 86, 10 => 87, 11 => 59, 12 => 80, 15 => 90, 20 => 39,
        23 => 105, 24 => 102, 27 => 37, 29 => 34, 33 => 21, 36 => 162, 37 => 62,
        38 => 82, 39 => 83, 40 => 84, 41 => 32, 42 => 22, 45 => 12, 46 => 106,
        47 => 104, 49 => 107, 50 => 108, 54 => 16, 55 => 72, 57 => 109, 60 => 95,
        63 => 33, 64 => 110, 65 => 111, 66 => 112, 74 => 170, 83 => 88, 85 => 89,
        91 => 11, 92 => 76, 93 => 77, 94 => 91, 96 => 140, 97 => 141,
        118 => 74, 121 => 171, 125 => 10, 132 => 121, 133 => 81, 136 => 135,
        143 => 73, 144 => 26, 147 => 124, 148 => 75, 150 => 149, 151 => 150,
        152 => 151, 153 => 152, 156 => 144, 157 => 145, 158 => 24, 159 => 146,
        160 => 147, 163 => 25, 168 => 7, 172 => 157, 175 => 14, 176 => 127,
        179 => 130, 183 => 79, 184 => 125, 185 => 126, 190 => 58,
        199 => 102, 200 => 104, 201 => 107, 202 => 108, 203 => 113, 204 => 114,
        205 => 115, 206 => 116, 207 => 93, 208 => 117, 209 => 118, 210 => 119,
        211 => 120, 212 => 92, 215 => 122, 216 => 123, 218 => 27, 219 => 28,
        220 => 217, 221 => 72, 224 => 186, 226..=237 => (nr - 38) as u64,
        238 => 200, 241 => 203, 242 => 204, 252 => 231, 254 => 213, 258 => 218,
        270 => 234, 291 => 253, 292 => 254, 293 => 255, 295 => 257, 296 => 258,
        298 => 260, 301 => 263, 302 => 264, 303 => 265, 304 => 266, 305 => 267,
        306 => 268, 307 => 269, 313 => 275, 318 => 309, 321 => 282, 322 => 283, 323 => 284,
        327 => 289, 328 => 290, 329 => 291, 331 => 293, 332 => 294, 337 => 299,
        340 => 302, 344 => 306, 345 => 307, 352 => 315, 353 => 316, 354 => 317, 355 => 318,
        356 => 319, 359 => 41, 360 => 53, 361 => 49, 362 => 42, 363 => 50,
        364 => 288, 365 => 55, 366 => 54, 367 => 51, 368 => 52, 369 => 44,
        370 => 46, 371 => 45, 372 => 47, 373 => 48, 375 => 324, 377 => 326, 383 => 332,
        384 => 158, 386 => 334, 403 => 228, 407 => 230, 412 => 280, 413 => 270,
        414 => 271, 421 => 128, 422 => 202, 424 => 424, 434 => 434, 435 => 435,
        436 => 436, 437 => 437, 438 => 438, 439 => 439, 441 => 441,
        _ => return None,
    })
}
/// Only layout-independent i386 calls forward to x64; struct-bearing calls are translated here.
fn dispatch32(f: &mut TrapFrame) -> Result<u64, i64> {
    if f.cs != crate::arch::gdt::USER_CS32 as u64 { return Err(ENOSYS); }
    let (a0, a1, a2, a3, a4, a5) = (
        f.rbx as u32 as u64, f.rcx as u32 as u64, f.rdx as u32 as u64,
        f.rsi as u32 as u64, f.rdi as u32 as u64, f.rbp as u32 as u64,
    );
    match f.rax as u32 {
        77 => { // getrusage(who, usage) - 72B i386 struct rusage
            let p = process::current().ok_or(-3)?;
            return getrusage_impl(&p, a0 as i32, a1, true);
        }
        122 => { // uname
            let p = process::current().ok_or(-3)?;
            let u = current_utsname(true);
            copy_out(&p, a0, &u)?;
            return Ok(0);
        }
        140 => { // _llseek(fd, offset_high, offset_low, result, whence)
            let p = process::current().ok_or(-3)?;
            let h = p.handles.lock().get(a0, 0).map_err(|_| EBADF)?;
            let Object::File(file) = h.obj else { return Err(ESPIPE); };
            let size = file.node.size() as i64;
            let mut pos = file.pos.lock();
            let base = match a4 { 0 => 0i64, 1 => *pos as i64, 2 => size, _ => return Err(EINVAL) };
            let off = ((a1 << 32) | a2) as i64;
            let np = base.checked_add(off).filter(|v| *v >= 0).ok_or(EINVAL)?;
            copy_out(&p, a3, &(np as u64).to_le_bytes())?;
            *pos = np as usize;
            return Ok(0);
        }
        180 => { // pread64(fd, buf, count, pos_lo, pos_hi)
            let p = process::current().ok_or(-3)?;
            return pread64_impl(&p, a0, a1, a2, (a4 << 32) | a3);
        }
        181 => { // pwrite64(fd, buf, count, pos_lo, pos_hi)
            let p = process::current().ok_or(-3)?;
            return pwrite64_impl(&p, a0, a1, a2, (a4 << 32) | a3);
        }
        192 => { // mmap2(addr, len, prot, flags, fd, pgoff)
            let p = process::current().ok_or(-3)?;
            let off = a5.checked_mul(4096).ok_or(EINVAL)?;
            return mmap(&p, a0, a1, a2, a3, a4, off);
        }
        193 => { // truncate64(path, len_lo, len_hi)
            let p = process::current().ok_or(-3)?;
            let len = (a2 << 32) | a1;
            if len > i64::MAX as u64 { return Err(EINVAL); }
            if len > 1 << 34 { return Err(-27); }
            let path = path_at(&p, AT_FDCWD as u64, a0)?;
            let f = fs::open_as(&path, fs::O_WRITE, p.uid, p.gid).map_err(|e| e.errno())?;
            f.set_len(len as usize).map_err(|e| e.errno())?;
            return Ok(0);
        }
        194 => { // ftruncate64(fd, len_lo, len_hi)
            let p = process::current().ok_or(-3)?;
            let len = (a2 << 32) | a1;
            if len > i64::MAX as u64 { return Err(EINVAL); }
            if len > 1 << 34 { return Err(-27); }
            let h = p.handles.lock().get(a0, RIGHT_WRITE).map_err(|_| EBADF)?;
            let Object::File(f) = h.obj else { return Err(EINVAL); };
            f.set_len(len as usize).map_err(|e| e.errno())?;
            return Ok(0);
        }
        225 => { // readahead(fd, off_lo, off_hi, count)
            let p = process::current().ok_or(-3)?;
            let off = (a2 << 32) | a1;
            if (off as i64) < 0 { return Err(EINVAL); }
            let h = p.handles.lock().get(a0, RIGHT_READ).map_err(|_| EBADF)?;
            let Object::File(f) = h.obj else { return Err(EINVAL); };
            if f.node.is_dir() { return Err(EINVAL); }
            return Ok(0);
        }
        195 => { // stat64
            let p = process::current().ok_or(-3)?;
            let path = path_at(&p, AT_FDCWD as u64, a0)?;
            let st = stat64_from_stat(&stat_path_bytes(&p, &path)?);
            copy_out(&p, a1, &st)?;
            return Ok(0);
        }
        196 => { // lstat64
            let p = process::current().ok_or(-3)?;
            let path = path_at_nofollow(&p, AT_FDCWD as u64, a0)?;
            let st = stat64_from_stat(&stat_path_bytes(&p, &path)?);
            copy_out(&p, a1, &st)?;
            return Ok(0);
        }
        197 => { // fstat64
            let p = process::current().ok_or(-3)?;
            let st = stat64_from_stat(&fstat_bytes(&p, a0)?);
            copy_out(&p, a1, &st)?;
            return Ok(0);
        }
        240 => { // futex (32-bit timespec)
            let p = process::current().ok_or(-3)?;
            return futex_impl(&p, a0, a1, a2, a3, a4, a5, true);
        }
        250 => { // fadvise64(fd, offset_lo, offset_hi, len, advice)
            let p = process::current().ok_or(-3)?;
            return fadvise64_impl(&p, a0, (a2 << 32) | a1, a3, a4);
        }
        272 => { // fadvise64_64(fd, offset_lo, offset_hi, len_lo, len_hi, advice)
            let p = process::current().ok_or(-3)?;
            return fadvise64_impl(&p, a0, (a2 << 32) | a1, (a4 << 32) | a3, a5);
        }
        311 => { // set_robust_list(head, len) - 12B i386 struct robust_list_head
            let p = process::current().ok_or(-3)?;
            return set_robust_list_impl(&p, a0, a1, true);
        }
        312 => { // get_robust_list(pid, head_ptr, len_ptr) - 32-bit pointers/size
            let p = process::current().ok_or(-3)?;
            return get_robust_list_impl(&p, a0, a1, a2, true);
        }
        243 => { // set_thread_area(struct user_desc *u_info)
            let p = process::current().ok_or(-3)?;
            let b = copy_in(&p, a0, 16)?;
            let entry = i32::from_le_bytes(b[0..4].try_into().unwrap());
            let base = u32::from_le_bytes(b[4..8].try_into().unwrap()) as u64;
            if entry == -1 {
                // Assign USER_DS (GDT index 3, selector 0x1b) so user `mov gs, sel` never #GPs.
                copy_out(&p, a0, &3i32.to_le_bytes())?;
            } else if !matches!(entry, 3 | 6..=8 | 12..=14) {
                return Err(EINVAL);
            }
            sched::set_user_gs_base(base)?;
            sched::set_fs_base(base)?;
            with(&p, |s| s.tls_base = base);
            return Ok(0);
        }
        265 => { // clock_gettime (32-bit timespec)
            let p = process::current().ok_or(-3)?;
            let ns = clock_gettime_ns(&p, a0 as i32)?;
            let mut b = [0u8; 8];
            b[0..4].copy_from_slice(&((ns / 1_000_000_000) as u32).to_le_bytes());
            b[4..8].copy_from_slice(&((ns % 1_000_000_000) as u32).to_le_bytes());
            copy_out(&p, a1, &b)?;
            return Ok(0);
        }
        324 => { // fallocate(fd, mode, offset_lo, offset_hi, len_lo, len_hi)
            let p = process::current().ok_or(-3)?;
            return fallocate_impl(&p, a0, a1, (a3 << 32) | a2, (a5 << 32) | a4);
        }
        325 => { // timerfd_settime (32-bit itimerspec)
            if a1 & !(1 | 2) != 0 { return Err(EINVAL); }
            let p = process::current().ok_or(-3)?;
            let t = timerfd_of(&p, a0)?;
            let b = copy_in(&p, a2, 16)?;
            let int_ns = parse_timespec32_ns(&b[0..8])?;
            let val_ns = parse_timespec32_ns(&b[8..16])?;
            let (old_rem, old_int) = t.as_any().downcast_ref::<crate::linux_tty::TimerFd>().ok_or(EINVAL)?.settime(a1 & 1 != 0, val_ns, int_ns);
            if a3 != 0 { copy_out(&p, a3, &encode_itimerspec32(old_int, old_rem))?; }
            return Ok(0);
        }
        326 => { // timerfd_gettime (32-bit itimerspec)
            let p = process::current().ok_or(-3)?;
            let t = timerfd_of(&p, a0)?;
            let (rem, int) = t.as_any().downcast_ref::<crate::linux_tty::TimerFd>().ok_or(EINVAL)?.gettime();
            copy_out(&p, a1, &encode_itimerspec32(int, rem))?;
            return Ok(0);
        }
        _ => {}
    }
    let n = translate_i386_syscall(f.rax as u32).ok_or(ENOSYS)?;
    let mut translated = *f;
    translated.rax = n;
    translated.rdi = a0; translated.rsi = a1; translated.rdx = a2;
    translated.r10 = a3; translated.r8 = a4; translated.r9 = a5;
    dispatch64(&mut translated)
}

pub(crate) fn account_home(uid: u32) -> String {
    match uid {
        0 => "/root".into(),
        1000 => "/home/user".into(),
        _ => alloc::format!("/home/u{}", uid),
    }
}

fn app_directory(path: &str, uid: u32) -> Option<&str> {
    let (dir, file) = path.rsplit_once('/')?;
    let (root, name) = dir.rsplit_once('/')?;
    if file != name || name.is_empty() || name.starts_with('.') || name.contains(':') { return None; }
    (root == "/Applications" || (uid != 0 && root == alloc::format!("{}/.local/apps", account_home(uid)))).then_some(dir)
}

fn launch_environment(path: &str, uid: u32) -> Vec<String> {
    let home = account_home(uid);
    let mut bins = String::from("PATH=");
    let mut libs = String::from("LD_LIBRARY_PATH=");
    if let Some(dir) = app_directory(path, uid) {
        libs.push_str(dir);
        libs.push(':');
    }
    if uid != 0 {
        bins.push_str(&alloc::format!("{0}/.local/usr/bin:{0}/.local/bin:", home));
        for lib in ["usr/lib/x86_64-linux-gnu", "lib/x86_64-linux-gnu", "usr/lib", "lib"] {
            libs.push_str(&alloc::format!("{}/.local/{}:", home, lib));
        }
    }
    bins.push_str("/usr/local/bin:/usr/bin:/bin:/usr/local/sbin:/usr/sbin:/sbin");
    libs.push_str("/usr/lib/x86_64-linux-gnu:/lib/x86_64-linux-gnu:/usr/lib:/lib");
    let data_dirs = if uid == 0 {
        String::from("XDG_DATA_DIRS=/usr/local/share:/usr/share")
    } else {
        alloc::format!("XDG_DATA_DIRS={0}/.local/usr/share:{0}/.local/share:/usr/local/share:/usr/share", home)
    };
    vec![bins, data_dirs, "DISPLAY=:0".into(), alloc::format!("HOME={}", home), "TERM=xterm".into(),
         "TERMINFO=/usr/share/terminfo".into(), "LANG=C.UTF-8".into(),
         "SHELL=/bin/sh".into(), "HKOS=1".into(), libs]
}
fn build(space: &mut AddressSpace, path: &str, image: &[u8], img: &abi::Image, argv: &[String], envp: &[String], uid: u32, gid: u32) -> Result<(TrapFrame, State), i64> {
    build_with(space, path, img, argv, envp, uid, gid, |sp, bias| map_image(sp, image, img, bias))
}
fn build_with(space: &mut AddressSpace, path: &str, img: &abi::Image, argv: &[String], envp: &[String], uid: u32, gid: u32, map_fn: impl FnOnce(&mut AddressSpace, u64) -> Result<(), i64>) -> Result<(TrapFrame, State), i64> {
    let r = crate::random::u64();
    // Program at a randomised base well below the mmap area; the heap (brk) follows it.
    let main_base = 0x0000_5000_0000_0000 + ((r & 0xFFFF_FFFF) << 12);
    let bias = abi::bias(img, main_base, crate::mm::USER_BASE).map_err(|_| ENOEXEC)?;
    if !img.segs.iter().any(|s| s.flags & 1 != 0 && img.entry >= s.vaddr && img.entry - s.vaddr < s.memsz) { return Err(ENOEXEC); }
    map_fn(space, bias)?;
    space.mmap_next = vmm::MMAP_BASE + ((r >> 32) & 0xFFF_FFFF) * crate::mm::PAGE;
    let mut entry = bias.checked_add(img.entry).ok_or(ENOEXEC)?; let mut base = 0;
    if let Some(ip) = &img.interp {
        if !ip.starts_with('/') { return Err(ENOEXEC); }
        let bundled = app_directory(path, uid)
            .filter(|_| ip.as_str() == "/lib64/ld-linux-x86-64.so.2")
            .map(|dir| alloc::format!("{}/ld-linux-x86-64.so.2", dir))
            .filter(|file| fs::access(file, uid, gid, 5).is_ok());
        let ip = &resolve(None, bundled.as_deref().unwrap_or(ip), true)?;
        fs::access(ip, uid, gid, 5).map_err(|e| e.errno())?;
        let idata = fs::read_all(ip).map_err(|e| e.errno())?;
        let ii = abi::parse(&idata).map_err(|_| ENOEXEC)?;
        if ii.etype != abi::ET_DYN || ii.interp.is_some() { return Err(ENOEXEC); }
        if !ii.segs.iter().any(|s| s.flags & 1 != 0 && ii.entry >= s.vaddr && ii.entry - s.vaddr < s.memsz) { return Err(ENOEXEC); }
        let at_ = space.find_free(ii.hi.checked_sub(ii.lo).ok_or(ENOEXEC)?).ok_or(ENOMEM)?;
        let ib = abi::bias(&ii, at_, crate::mm::USER_BASE).map_err(|_| ENOEXEC)?;
        map_image(space, &idata, &ii, ib)?;
        base = ib; entry = ib.checked_add(ii.entry).ok_or(ENOEXEC)?;
    }
    let phdr_va = img.phdr_vaddr.ok_or(ENOEXEC)?;
    let phdr_len = u64::from(img.phnum) * 56;
    // AT_PHDR must point to the actual file-backed, readable program header table.
    if !img.segs.iter().any(|s| s.flags & 4 != 0 && phdr_va >= s.vaddr &&
        phdr_va.checked_sub(s.vaddr).is_some_and(|off| off.checked_add(phdr_len).is_some_and(|end| end <= s.filesz) && s.offset.checked_add(off) == Some(img.phoff))) { return Err(ENOEXEC); }
    let phdr = bias.checked_add(phdr_va).ok_or(ENOEXEC)?;
    let top = vmm::USER_STACK_TOP - (r & 0x3FFF) * crate::mm::PAGE;
    space.add_vma(top - STACK_SIZE, STACK_SIZE, PROT_R | PROT_W)?;
    let argv: Vec<&str> = argv.iter().map(|s| s.as_str()).collect();
    let envp: Vec<&str> = envp.iter().map(|s| s.as_str()).collect();
    let mut rnd = [0u8; 16]; crate::random::fill(&mut rnd).map_err(|_| EAGAIN)?;
    let aux = [(at::PHDR, phdr), (at::PHENT, 56), (at::PHNUM, img.phnum as u64), (at::PAGESZ, 4096), (at::BASE, base), (at::FLAGS, 0),
        (at::ENTRY, bias.checked_add(img.entry).ok_or(ENOEXEC)?), (at::UID, uid as u64), (at::EUID, uid as u64), (at::GID, gid as u64), (at::EGID, gid as u64),
        (at::SECURE, 0), (at::CLKTCK, 100), (at::HWCAP, 0), (at::HWCAP2, 0)];
    let (bytes, rsp) = abi::initial_stack(top, &argv, &envp, &aux, &rnd, path).ok_or(EINVAL)?;
    if !space.copy_out(rsp, &bytes) { return Err(ENOMEM); }
    let brk = abi::align_up(bias + img.hi) + ((r >> 60) << 12);
    let mut f = sched::user_frame(entry, rsp, 0, 0); f.rdx = 0;
    let z = |v: &[&str]| { let mut o = Vec::new(); for a in v { o.extend_from_slice(a.as_bytes()); o.push(0); } o };
    Ok((f, State { compat32: false, tls_base: 0, brk_start: brk, brk, cwd: String::from("/"), exe: String::from(path), reported: Vec::new(), umask: 0o022, thread_names: Vec::new(), clear_tids: Vec::new(), robust_lists: Vec::new(), suspend_masks: Vec::new(), alt_stacks: Vec::new(), cloexec: [0; 4], acts: [SigAct::default(); 65],
        rtq: Vec::new(), cmdline: z(&argv), environ: z(&envp), pgid: 0, sid: 0, stopped: 0, report: None,
        no_new_privs: false, cap_bset: DEFAULT_CAP_BSET, pdeathsig: 0, dumpable: 1,
        timer_slack_ns: DEFAULT_TIMER_SLACK_NS, seccomp_mode: 0,
        cpu_affinity: u64::MAX, rlimits: default_rlimits(),
        personality: 0, itimers: [(0, 0); 3], membarrier_registered: 0 }))
}

fn with<R>(p: &Process, f: impl FnOnce(&mut State) -> R) -> R { f(p.linux.lock().as_mut().expect("linux state")) }
pub(crate) fn set_cloexec(p: &Process, fd: u64, on: bool) { with(p, |s| s.cloexec(fd, on)) }
const AT_SYMLINK_NOFOLLOW: u64 = 0x100; const ELOOP: i64 = -40;
/// Path argument resolved against `dirfd`, following every symbolic link (including the last).
fn path_at(p: &Process, dirfd: u64, ptr: u64) -> Result<String, i64> { let raw = path_at_raw(p, dirfd, ptr)?; resolve(Some(p), &raw, true) }
/// Same, but a symbolic link in the last component is not followed (lstat, unlink, readlink...).
fn path_at_nofollow(p: &Process, dirfd: u64, ptr: u64) -> Result<String, i64> { let raw = path_at_raw(p, dirfd, ptr)?; resolve(Some(p), &raw, false) }
fn path_at_raw(p: &Process, dirfd: u64, ptr: u64) -> Result<String, i64> {
    let raw = user_cstr(p, ptr)?;
    if raw.is_empty() { return Err(ENOENT); }
    let joined = if raw.starts_with('/') { abi::join_path("/", &raw).ok_or(ENOENT)? } else {
        let base = if dirfd as i32 as i64 == AT_FDCWD { with(p, |s| s.cwd.clone()) } else {
            match p.handles.lock().get(dirfd as u32 as u64, 0)?.obj { Object::File(f) if f.node.is_dir() => f.path.clone(), Object::File(_) => return Err(ENOTDIR), _ => return Err(EBADF) }
        };
        abi::join_path(&base, &raw).ok_or(ENOENT)?
    };
    // POSIX shared memory (shm_open) lives in a private HKOS directory.
    if joined == "/dev/shm" || joined.starts_with("/dev/shm/") { fs::mkdir_p_system(SHM_DIR, false); return Ok(alloc::format!("{}{}", SHM_DIR, &joined[8..])); }
    Ok(joined)
}
const SHM_DIR: &str = "/tmp/.hkos-shm";
/// Follow symbolic links (HKFS2 links and /proc links) in an absolute path; the last component only
/// when `follow`. More than 40 links in one lookup is ELOOP, as on Linux.
pub(crate) fn resolve(p: Option<&Process>, path: &str, follow: bool) -> Result<String, i64> {
    resolve_with_flags("/", path, follow, 0, |full| {
        if crate::linux_proc::is_proc(full) {
            match p {
                Some(p) => Ok(crate::linux_proc::link(p, full)?.filter(|t| t.starts_with('/'))),
                None => Ok(None),
            }
        } else {
            Ok(fs::lookup(full).ok().and_then(|n| n.link_target()))
        }
    })
}

/// Resolve `raw` relative to `base` while enforcing `openat2` `RESOLVE_*` flags.
fn resolve_with_flags(
    base: &str,
    raw: &str,
    follow_last: bool,
    resolve_flags: u64,
    mut lookup_link: impl FnMut(&str) -> Result<Option<String>, i64>,
) -> Result<String, i64> {
    if raw.is_empty() { return Err(ENOENT); }
    let no_symlinks = resolve_flags & RESOLVE_NO_SYMLINKS != 0;
    let beneath = resolve_flags & RESOLVE_BENEATH != 0;
    let in_root = resolve_flags & RESOLVE_IN_ROOT != 0;
    let base_parts: Vec<String> = base.split('/').filter(|c| !c.is_empty()).map(String::from).collect();
    let min_depth = if in_root || beneath { base_parts.len() } else { 0 };
    let mut cur: Vec<String> = if raw.starts_with('/') {
        if beneath && !in_root { return Err(EXDEV); }
        if in_root { base_parts.clone() } else { Vec::new() }
    } else {
        base_parts.clone()
    };
    let mut todo: Vec<String> = raw.split('/').rev().filter(|c| !c.is_empty()).map(String::from).collect();
    let mut hops = 0;
    while let Some(c) = todo.pop() {
        match c.as_str() {
            "." => continue,
            ".." => {
                if cur.len() <= min_depth {
                    if beneath { return Err(EXDEV); }
                } else {
                    cur.pop();
                }
                continue;
            }
            _ => {}
        }
        cur.push(c);
        if todo.is_empty() && !follow_last && !no_symlinks { break; }
        let full = alloc::format!("/{}", cur.join("/"));
        if let Some(t) = lookup_link(&full)? {
            if no_symlinks { return Err(ELOOP); }
            hops += 1;
            if hops > 40 { return Err(ELOOP); }
            cur.pop();
            if t.starts_with('/') {
                if beneath && !in_root { return Err(EXDEV); }
                if in_root { cur = base_parts.clone(); } else { cur.clear(); }
            }
            todo.extend(t.split('/').rev().filter(|c| !c.is_empty()).map(String::from));
        }
    }
    let out = alloc::format!("/{}", cur.join("/"));
    if out.len() >= 4096 { return Err(-36); }
    Ok(out)
}
/// Files a Linux program expects that HKOS generates when the tree has none.
fn synthetic(path: &str) -> Option<Arc<fs::Node>> {
    if fs::lookup(path).is_ok() { return None; }
    match path {
        "/etc/resolv.conf" => { let mut s = String::new(); for d in crate::net::dns4_servers() { s.push_str(&alloc::format!("nameserver {}.{}.{}.{}\n", d[0], d[1], d[2], d[3])); } Some(fs::memory_file(s.into_bytes(), 0o444)) }
        "/etc/hosts" => Some(fs::memory_file(b"127.0.0.1\tlocalhost\n::1\tlocalhost\n127.0.1.1\thkos\n".to_vec(), 0o444)),
        "/etc/passwd" => Some(fs::memory_file(b"root:x:0:0:root:/root:/bin/sh\nuser:x:1000:1000:HKOS User:/home/user:/bin/sh\n".to_vec(), 0o444)),
        "/etc/group" => Some(fs::memory_file(b"root:x:0:\nuser:x:1000:\n".to_vec(), 0o444)),
        "/etc/nsswitch.conf" => Some(fs::memory_file(b"passwd: files\ngroup: files\nhosts: files dns\n".to_vec(), 0o444)),
        "/etc/shells" => Some(fs::memory_file(b"/bin/sh\n".to_vec(), 0o444)),
        "/etc/hostname" => Some(fs::memory_file(b"hkos\n".to_vec(), 0o444)),
        "/dev/dri" => Some(fs::memory_dir(vec![(String::from("card0"), fs::memory_file(Vec::new(), 0o666))])),
        "/dev/snd" => Some(fs::memory_dir(vec![(String::from("pcmC0D0p"), fs::memory_file(Vec::new(), 0o666))])),
        _ => None,
    }
}
/// The node for an already-resolved path: /proc, generated files, or the VFS (with traversal checks).
fn lookup_node(p: &Process, path: &str) -> Result<Arc<fs::Node>, i64> {
    if crate::linux_proc::is_proc(path) {
        if crate::linux_proc::link(p, path)?.is_some() { return Ok(fs::memory_file(Vec::new(), fs::MODE_SYMLINK | 0o777)); }
        return crate::linux_proc::node(p, path);
    }
    if crate::linux_proc::is_sys(path) { return crate::linux_proc::sys_node(path); }
    if let Some(n) = synthetic(path) { return Ok(n); }
    fs::stat_as(path, p.uid, p.gid).map_err(|e| e.errno())?;
    fs::lookup(path).map_err(|e| e.errno())
}
fn dev_of(path: &str) -> Option<u8> { match path { "/dev/null" => Some(0), "/dev/zero" => Some(1), "/dev/urandom" | "/dev/random" => Some(2), "/dev/full" => Some(3), _ => None } }
/// `/proc/self/fd/N`, `/dev/fd/N`, `/dev/stdin|stdout|stderr`: the descriptor number they name.
fn fd_alias(p: &Process, raw: &str) -> Option<u64> {
    match raw { "/dev/stdin" => return Some(0), "/dev/stdout" => return Some(1), "/dev/stderr" => return Some(2), _ => {} }
    let n = raw.strip_prefix("/dev/fd/").or_else(|| raw.strip_prefix("/proc/self/fd/")).or_else(|| raw.strip_prefix(&alloc::format!("/proc/{}/fd/", p.pid)))?;
    n.parse().ok()
}
/// Absolute form of a path a Linux program gave (relative to its working directory).
pub(crate) fn abs_path(p: &Process, raw: &str) -> Result<String, i64> { let cwd = with(p, |s| s.cwd.clone()); abi::join_path(&cwd, raw).ok_or(ENOENT) }
fn user_cstr(p: &Process, ptr: u64) -> Result<String, i64> {
    if ptr == 0 { return Err(EFAULT); }
    let mut out = Vec::new(); let mut a = ptr;
    loop {
        let mut b = [0u8; 64];
        let n = (4096 - (a % 4096)).min(64) as usize;
        if !p.space.lock().copy_in(a, &mut b[..n]) { return Err(EFAULT); }
        if let Some(z) = b[..n].iter().position(|&c| c == 0) { out.extend_from_slice(&b[..z]); if out.len() >= 4096 { return Err(-36); } break; }
        out.extend_from_slice(&b[..n]); a += n as u64;
        if out.len() >= 4096 { return Err(-36); }
    }
    String::from_utf8(out).map_err(|_| ENOENT)
}
fn node_ino(f: &Arc<fs::Node>) -> u64 { Arc::as_ptr(f) as u64 >> 4 }
fn node_mode(f: &Arc<fs::Node>) -> u32 {
    if f.is_symlink() { return 0o120777; }
    (if f.is_dir() { abi::S_IFDIR } else { abi::S_IFREG }) | (*f.mode.lock() as u32 & 0o7777)
}
fn object_kind(p: &Process, obj: &Object) -> abi::ObjectStatKind {
    match obj {
        Object::Console => abi::ObjectStatKind::Console,
        Object::File(f) => abi::ObjectStatKind::File {
            ino: node_ino(&f.node),
            mode: node_mode(&f.node),
            uid: f.node.uid,
            gid: f.node.gid,
            size: f.node.size() as u64,
            nlink: fs::nlink(&f.node) as u64,
            mtime: f.node.mtime(),
        },
        Object::Channel(_) => abi::ObjectStatKind::Channel,
        Object::Pipe(_) => abi::ObjectStatKind::Pipe,
        Object::Socket(_) => abi::ObjectStatKind::Socket,
        Object::Dev(d) => abi::ObjectStatKind::Dev(*d),
        // Native SHM is mapping-only; events are anonymous waitable objects.
        Object::Shm(s) => abi::ObjectStatKind::Shm { id: s.id(), size: s.size() as u64 },
        Object::Event(_) => abi::ObjectStatKind::Event,
        Object::Special(s) => {
            let (mode, rdev, ino) = s.stat();
            abi::ObjectStatKind::Special { ino, mode, uid: p.uid, rdev }
        }
    }
}
fn file_stat(f: &Arc<fs::Node>) -> [u8; 144] {
    abi::object_stat(abi::ObjectStatKind::File {
        ino: node_ino(f),
        mode: node_mode(f),
        uid: f.uid,
        gid: f.gid,
        size: f.size() as u64,
        nlink: fs::nlink(f) as u64,
        mtime: f.mtime(),
    })
}
fn dev_rdev(d: u8) -> u64 { abi::dev_rdev(d) }
fn dev_stat(d: u8) -> [u8; 144] { abi::object_stat(abi::ObjectStatKind::Dev(d)) }
fn console_stat() -> [u8; 144] { abi::object_stat(abi::ObjectStatKind::Console) }
fn pread(file: &OpenFile, off: u64, len: usize) -> Result<Vec<u8>, i64> {
    file.node.ensure_loaded().map_err(|e| e.errno())?;
    match &file.node.kind { Kind::File(d) => { let d = d.lock(); let s = (off as usize).min(d.bytes.len()); let e = s.saturating_add(len).min(d.bytes.len()); Ok(d.bytes.read_range(s, e)) }, Kind::Dir(_) => Err(-21) }
}
fn pread64_impl(p: &Process, fd: u64, buf: u64, count: u64, off: u64) -> Result<u64, i64> {
    if off > i64::MAX as u64 { return Err(EINVAL); }
    let h = p.handles.lock().get(fd, RIGHT_READ).map_err(|_| EBADF)?;
    let Object::File(file) = h.obj else { return Err(ESPIPE); };
    let d = pread(&file, off, count.min(MAX_IO) as usize)?;
    copy_out(p, buf, &d)?;
    Ok(d.len() as u64)
}
fn pwrite64_impl(p: &Process, fd: u64, buf: u64, count: u64, off: u64) -> Result<u64, i64> {
    if off > i64::MAX as u64 { return Err(EINVAL); }
    let h = p.handles.lock().get(fd, RIGHT_WRITE).map_err(|_| EBADF)?;
    let Object::File(file) = h.obj else { return Err(ESPIPE); };
    if !file.writable { return Err(EBADF); }
    let len = count.min(MAX_IO);
    if len == 0 { return Ok(0); }
    off.checked_add(len).filter(|v| *v <= (1u64 << 34)).ok_or(-27i64)?;
    let data = copy_in(p, buf, len)?;
    // A private open-file cursor shares the node, quota and page-cache machinery.
    let positional = OpenFile { node: file.node.clone(), pos: crate::sync::SpinLock::new(off as usize), writable: true, path: file.path.clone(), caller_uid: file.caller_uid };
    positional.write(&data).map(|n| n as u64).map_err(|e| e.errno())
}
fn mprotect_validate(addr: u64, len: u64, prot: u64) -> Result<Option<(u64, u8)>, i64> {
    if prot & !7 != 0 { return Err(EINVAL); }
    let pr = prot as u8;
    if pr & PROT_W != 0 && pr & PROT_X != 0 { return Err(EACCES); }
    if addr % 4096 != 0 { return Err(EINVAL); }
    if len == 0 { return Ok(None); }
    let aligned = len.checked_add(4095).ok_or(EINVAL)? & !4095;
    Ok(Some((aligned, pr)))
}
fn arch_prctl_validate(code: u64, arg: u64) -> Result<(), i64> {
    match code {
        ARCH_SET_GS | ARCH_SET_FS => Ok(()),
        ARCH_GET_FS | ARCH_GET_GS => if arg == 0 { Err(EFAULT) } else { Ok(()) },
        ARCH_CET_STATUS => Err(EINVAL),
        _ => Err(EINVAL),
    }
}
fn set_robust_list_state(state: &mut State, tid: u64, head: u64, len: u64, compat32: bool) -> Result<u64, i64> {
    let expected = if compat32 { 12 } else { 24 };
    if len != expected { return Err(EINVAL); }
    state.robust_lists.retain(|e| e.0 != tid);
    if head != 0 { state.robust_lists.push((tid, head)); }
    Ok(0)
}
fn get_robust_list_head(state: &State, tid: u64) -> u64 {
    state.robust_lists.iter().find(|e| e.0 == tid).map_or(0, |e| e.1)
}
fn set_robust_list_impl(p: &Process, head: u64, len: u64, compat32: bool) -> Result<u64, i64> {
    let tid = sched::current_tid();
    with(p, |s| set_robust_list_state(s, tid, head, len, compat32))
}
fn get_robust_list_impl(p: &Process, pid_arg: u64, head_ptr: u64, len_ptr: u64, compat32: bool) -> Result<u64, i64> {
    let requested = pid_arg as i32; // Linux pid_t is signed 32-bit.
    if requested < 0 { return Err(-3); }
    let tid = if requested == 0 { sched::current_tid() } else { requested as u64 };
    if sched::live_thread_owner(tid) != Some(p.pid) { return Err(-3); }
    let head = with(p, |s| get_robust_list_head(s, tid));
    if len_ptr == 0 || head_ptr == 0 { return Err(EFAULT); }
    if compat32 {
        copy_out(p, len_ptr, &12u32.to_le_bytes())?;
        copy_out(p, head_ptr, &(head as u32).to_le_bytes())?;
    } else {
        copy_out(p, len_ptr, &24u64.to_le_bytes())?;
        copy_out(p, head_ptr, &head.to_le_bytes())?;
    }
    Ok(0)
}
pub(crate) fn timespec_ms(p: &Process, ptr: u64) -> Result<u64, i64> {
    let b = copy_in(p, ptr, 16)?; let s = u64::from_le_bytes(b[..8].try_into().unwrap()); let ns = u64::from_le_bytes(b[8..].try_into().unwrap());
    if s > i64::MAX as u64 || ns >= 1_000_000_000 { return Err(EINVAL); }
    Ok(s.saturating_mul(1000).saturating_add(ns.div_ceil(1_000_000)))
}
fn timespec32_ms(p: &Process, ptr: u64) -> Result<u64, i64> {
    let b = copy_in(p, ptr, 8)?;
    let s = i32::from_le_bytes(b[..4].try_into().unwrap());
    let ns = i32::from_le_bytes(b[4..8].try_into().unwrap());
    if s < 0 || !(0..1_000_000_000).contains(&ns) { return Err(EINVAL); }
    Ok((s as u64).saturating_mul(1000).saturating_add((ns as u64).div_ceil(1_000_000)))
}
pub(crate) fn write_fd(p: &Process, fd: u64, data: &[u8]) -> Result<u64, i64> {
    let h = p.handles.lock().get(fd, RIGHT_WRITE).map_err(|_| EBADF)?;
    match h.obj { Object::Console => { crate::console::user_write(data); Ok(data.len() as u64) }
        Object::Dev(3) => Err(-28), Object::Dev(_) => Ok(data.len() as u64), // /dev/full: ENOSPC
        Object::File(f) => f.write(data).map(|n| n as u64).map_err(|e| e.errno()),
        Object::Pipe(e) if e.write => pipe_write(p, &e, data), Object::Socket(s) => crate::linux_net::write(p, &s, data),
        Object::Special(s) => s.write(p, data), _ => Err(EBADF) }
}
pub(crate) fn read_fd(p: &Process, fd: u64, max: usize) -> Result<Vec<u8>, i64> {
    let h = p.handles.lock().get(fd, RIGHT_READ).map_err(|_| EBADF)?;
    match h.obj { Object::Console => { console_job_check(p)?; { let t = *CONSOLE_TERMIOS.lock(); let flags = u32::from_le_bytes(t[12..16].try_into().unwrap()); let data = if flags & 2 == 0 { crate::console::read_timed(max, t[23], t[22]) } else { crate::console::read(max) }; if data.is_empty() && max != 0 && crate::sched::pending_signals() != 0 { Err(-4) } else { Ok(data) } } }, Object::Special(s) => s.read(p, max), Object::File(f) => f.read(max).map_err(|e| e.errno()),
        Object::Dev(0) => Ok(Vec::new()), Object::Dev(2) => { let mut b = vec![0u8; max.min(65536)]; crate::random::key_material(&mut b).map_err(|_| EAGAIN)?; Ok(b) }, Object::Dev(_) => Ok(vec![0u8; max.min(65536)]),
        Object::Pipe(e) if !e.write => pipe_read(&e, max), Object::Socket(s) => crate::linux_net::read(p, &s, max), _ => Err(EBADF) }
}

fn mmap(p: &Process, addr: u64, len: u64, prot: u64, flags: u64, fd: u64, off: u64) -> Result<u64, i64> {
    const SHARED: u64 = 1; const PRIVATE: u64 = 2; const FIXED: u64 = 0x10; const ANON: u64 = 0x20; const NOREPLACE: u64 = 0x100000;
    let len_al = len.checked_add(4095).ok_or(EINVAL)? & !4095;
    if len == 0 || len_al > 1 << 36 || off % 4096 != 0 || (flags & (SHARED | PRIVATE)) != SHARED && (flags & (SHARED | PRIVATE)) != PRIVATE { return Err(EINVAL); }
    if prot & !7 != 0 { return Err(EINVAL); } let prot = prot as u8;
    if prot & PROT_W != 0 && prot & PROT_X != 0 { return Err(EACCES); } // HKOS keeps W^X
    // MAP_SHARED: pages shared with every other mapping of the same file / inherited anonymous object.
    let shared = if flags & SHARED != 0 { Some(if flags & ANON == 0 {
        let h = p.handles.lock().get(fd, RIGHT_READ).map_err(|_| EBADF)?;
        match &h.obj {
            Object::File(file) => {
                if file.node.is_dir() { return Err(ENODEV); }
                if prot & PROT_W != 0 && (h.rights & RIGHT_WRITE == 0 || !file.writable) { return Err(EACCES); }
                Some((crate::mm::page_cache::register(&file.node), off))
            }
            Object::Special(s) => {
                let Some(drm) = s.as_any().downcast_ref::<DrmCard>() else { return Err(ENODEV); };
                if prot & PROT_W != 0 && h.rights & RIGHT_WRITE == 0 { return Err(EACCES); }
                let (node, rel_off) = drm.mmap_backing(off, len_al)?;
                Some((crate::mm::page_cache::register(&node), rel_off))
            }
            _ => return Err(ENODEV),
        }
    } else { None }) } else { None };
    let backing_node: Option<(alloc::sync::Arc<fs::Node>, u64)> = if flags & ANON == 0 && shared.is_none() {
        let h = p.handles.lock().get(fd, RIGHT_READ).map_err(|_| EBADF)?;
        match &h.obj {
            Object::File(file) => {
                if file.node.is_dir() { return Err(-21); }
                file.node.ensure_loaded().map_err(|e| e.errno())?;
                Some((file.node.clone(), off))
            }
            Object::Special(s) => {
                let Some(drm) = s.as_any().downcast_ref::<DrmCard>() else { return Err(ENODEV); };
                let (node, rel_off) = drm.mmap_backing(off, len_al)?;
                node.ensure_loaded().map_err(|e| e.errno())?;
                Some((node, rel_off))
            }
            _ => return Err(ENODEV),
        }
    } else { None };
    let compat32 = with(p, |s| s.compat32);
    let mut s = p.space.lock();
    let at_ = if flags & (FIXED | NOREPLACE) != 0 {
        if addr % 4096 != 0 || !crate::mm::is_user_range(addr, len_al) { return Err(EINVAL); }
        if compat32 && addr.checked_add(len_al).is_none_or(|e| e > 0x1_0000_0000) { return Err(ENOMEM); }
        if flags & NOREPLACE != 0 {
            if s.vmas.range(..addr + len_al).any(|(_, v)| v.end > addr) { return Err(EEXIST); }
        } else if s.unmap(addr, len_al)? { crate::arch::smp::shootdown(); }
        addr
    } else if addr != 0 && addr % 4096 == 0 && crate::mm::is_user_range(addr, len_al)
        && (!compat32 || addr.checked_add(len_al).is_some_and(|e| e <= 0x1_0000_0000))
        && s.add_vma(addr, len_al, prot).is_ok() {
        s.unmap(addr, len_al)?; addr
    } else {
        let a = s.find_free(len_al).ok_or(ENOMEM)?;
        if compat32 && a.checked_add(len_al).is_none_or(|e| e > 0x1_0000_0000) { return Err(ENOMEM); }
        a
    };
    if let Some(file) = shared { s.add_shared_vma(at_, len_al, prot, file)?; return Ok(at_); }
    s.add_vma(at_, len_al, prot)?;
    if let Some((node, file_off)) = backing_node {
        let avail = (node.size() as u64).saturating_sub(file_off).min(len_al);
        if s.map_with_reader(at_, len_al, avail, prot, |rel, dst| {
            fs::read_at_node(&node, (file_off + rel) as usize, dst).map(|_| ()).map_err(|_| crate::mm::paging::MapError::OutOfMemory)
        }).is_err() {
            let _ = s.unmap(at_, len_al);
            return Err(ENOMEM);
        }
    }
    Ok(at_)
}

fn unsupported(p: &Process, n: u64) -> Result<u64, i64> {
    let first = with(p, |s| if s.reported.contains(&n) || s.reported.len() > 64 { false } else { s.reported.push(n); true });
    if first { crate::kprintln!("HKOS_LINUX_UNSUPPORTED pid={} name={} syscall={}", p.pid, p.name, n); }
    Err(ENOSYS)
}

const X32_SYSCALL_BIT: u64 = 0x4000_0000;

/// Translate Linux x32 ABI syscall numbers (with `__X32_SYSCALL_BIT` stripped) to x86-64.
fn translate_x32_syscall(raw: u64) -> Option<u64> {
    if raw < 512 { return Some(raw); }
    Some(match raw {
        512 => 13,  // rt_sigaction
        513 => 15,  // rt_sigreturn
        514 => 16,  // ioctl
        515 => 19,  // readv
        516 => 20,  // writev
        517 => 45,  // recvfrom
        518 => 46,  // sendmsg
        519 => 47,  // recvmsg
        520 => 59,  // execve
        522 => 127, // rt_sigpending
        523 => 128, // rt_sigtimedwait
        524 => 129, // rt_sigqueueinfo
        525 => 131, // sigaltstack
        529 => 247, // waitid
        530 => 273, // set_robust_list
        531 => 274, // get_robust_list
        534 => 295, // preadv
        535 => 296, // pwritev
        536 => 297, // rt_tgsigqueueinfo
        537 => 299, // recvmmsg
        538 => 307, // sendmmsg
        541 => 54,  // setsockopt
        542 => 55,  // getsockopt
        545 => 322, // execveat
        547 => 247, // waitid
        _ => return None,
    })
}

static RECENT_SYSCALLS: crate::sync::Mutex<[(u64, u64, i64); 16]> = crate::sync::Mutex::new([(0, 0, 0); 16]);
static RECENT_IDX: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

pub fn dump_recent_syscalls(pid: u64) {
    let buf = RECENT_SYSCALLS.lock();
    let idx = RECENT_IDX.load(core::sync::atomic::Ordering::Relaxed);
    for i in 0..16 {
        let (p, nr, ret) = buf[(idx + i) % 16];
        if p == pid { crate::kprintln!("  recent_syscall nr={} ret={}", nr, ret); }
    }
}

pub fn dispatch(f: &mut TrapFrame) -> Result<u64, i64> {
    let nr = f.rax;
    let compat = process::current().is_some_and(|p| p.linux.lock().as_ref().is_some_and(|s| s.compat32));
    let res = if compat { dispatch32(f) } else { dispatch64(f) };
    if let Some(p) = process::current() {
        let ret = match &res { Ok(v) => *v as i64, Err(e) => *e };
        let idx = RECENT_IDX.fetch_add(1, core::sync::atomic::Ordering::Relaxed) % 16;
        RECENT_SYSCALLS.lock()[idx] = (p.pid, nr, ret);
    }
    res
}
fn dispatch64(f: &mut TrapFrame) -> Result<u64, i64> {
    let (raw_n, a0, a1, a2, a3, a4, a5) = (f.rax, f.rdi, f.rsi, f.rdx, f.r10, f.r8, f.r9);
    let p = process::current().ok_or(-3)?;
    let n = if raw_n & X32_SYSCALL_BIT != 0 {
        match translate_x32_syscall(raw_n & !X32_SYSCALL_BIT) {
            Some(mapped) => mapped,
            None => return unsupported(&p, raw_n),
        }
    } else {
        raw_n
    };
    if with(&p, |s| s.seccomp_mode == 1) && !matches!(n, 0 | 1 | 15 | 60 | 231) {
        crate::syscall::kill_siblings_and_exit(p, -9);
    }
    match n {
        299 => return recvmmsg_impl(&p, a0, a1, a2, a3, a4),
        307 => return sendmmsg_impl(&p, a0, a1, a2, a3),
        317 => return seccomp_impl(&p, a0, a1, a2),
        _ => {}
    }
    if let Some(r) = crate::linux_net::dispatch(&p, n, [a0, a1, a2, a3, a4, a5]) { return r; }
    match n {
        0 => { let d = read_fd(&p, a0 as u32 as u64, a2.min(MAX_IO) as usize)?; copy_out(&p, a1, &d)?; Ok(d.len() as u64) }
        1 => { let d = copy_in(&p, a1, a2.min(MAX_IO))?; write_fd(&p, a0 as u32 as u64, &d) }
        40 => { // sendfile: bounded regular-file to console transfer; other outputs fall back via EINVAL.
            // Validate both descriptors before consuming input. Console writes cannot short-write;
            // other outputs need a position-safe partial-write implementation before enabling them.
            let input = p.handles.lock().get(a1, RIGHT_READ).map_err(|_| EBADF)?;
            let output = p.handles.lock().get(a0, RIGHT_WRITE).map_err(|_| EBADF)?;
            let Object::File(file) = input.obj else { return Err(EINVAL); };
            if !matches!(output.obj, Object::Console) || file.node.is_dir() { return Err(EINVAL); }
            let data = if a2 == 0 { file.read(a3.min(65536) as usize).map_err(|e| e.errno())? }
            else {
                let raw = copy_in(&p, a2, 8)?;
                let offset = i64::from_le_bytes(raw[..8].try_into().unwrap());
                if offset < 0 { return Err(EINVAL); }
                let bytes = pread(&file, offset as u64, a3.min(65536) as usize)?;
                let next = offset.checked_add(bytes.len() as i64).ok_or(EINVAL)?;
                // Publish the explicit offset before the infallible console output; no input
                // file position or output is changed if the caller's pointer is not writable.
                copy_out(&p, a2, &next.to_le_bytes())?;
                bytes
            };
            crate::console::user_write(&data);
            Ok(data.len() as u64)
        }
        2 => open(&p, AT_FDCWD as u64, a0, a1, a2),
        85 => open(&p, AT_FDCWD as u64, a0, WRONLY | CREAT | TRUNC, a1), // creat
        257 => open(&p, a0, a1, a2, a3),
        3 => { let fd = a0 as u32 as u64; let h = p.handles.lock().remove(fd).map_err(|_| EBADF)?; with(&p, |s| s.cloexec(fd, false)); release_file_flock(h); Ok(0) }
        22 | 293 => { // pipe / pipe2(O_NONBLOCK, O_CLOEXEC)
            let fl = if n == 293 { a1 as u32 as u64 } else { 0 };
            if fl & !(0x800 | 0x80000) != 0 { return Err(EINVAL); }
            let (r, w) = pipe_pair(fl & 0x800 != 0);
            let mut ids = (0, 0);
            p.handles.lock().publish_pair(Handle { obj: Object::Pipe(r), rights: RIGHT_READ | RIGHT_DUP | RIGHT_TRANSFER }, Handle { obj: Object::Pipe(w), rights: RIGHT_WRITE | RIGHT_DUP | RIGHT_TRANSFER }, |a, b| {
                let mut v = [0u8; 8]; v[..4].copy_from_slice(&(a as u32).to_le_bytes()); v[4..].copy_from_slice(&(b as u32).to_le_bytes());
                ids = (a, b); copy_out(&p, a0, &v).map(|_| ())
            })?;
            with(&p, |s| { s.cloexec(ids.0, fl & 0x80000 != 0); s.cloexec(ids.1, fl & 0x80000 != 0); }); Ok(0)
        }
        57 | 58 => fork_clone(&p, f, 0x11, 0, 0, 0, 0), // fork / vfork (vfork runs as a full copy)
        56 => fork_clone(&p, f, a0, a1, a2, a3, a4),
        130 => { // rt_sigsuspend: wait with a temporary mask; the handler's saved mask is the original one
            if a1 != 8 { return Err(EINVAL); }
            let set = u64::from_le_bytes(copy_in(&p, a0, 8)?[..8].try_into().unwrap());
            let t = sched::current_tid(); let old = sched::current_sig_mask();
            with(&p, |s| { s.suspend_masks.retain(|e| e.0 != t); s.suspend_masks.push((t, old)); });
            sched::set_mask(abi::mask_to_native(set));
            loop { if interrupted() { break; } sched::sleep_ms(20); }
            if sched::deliverable_signals() == 0 { sched::set_mask(old); with(&p, |s| s.suspend_masks.retain(|e| e.0 != t)); }
            Err(EINTR)
        }
        34 => { loop { sched::sleep_ms(50); if interrupted() { return Err(EINTR); } } } // pause
        435 => { // clone3(struct clone_args *cl_args, size_t size)
            if a1 < 64 || a1 > 4096 { return Err(EINVAL); }
            let raw = copy_in(&p, a0, a1)?;
            // Reject non-zero trailing fields (set_tid, set_tid_size, cgroup) not yet supported.
            if raw[64..].iter().any(|&b| b != 0) { return Err(ENOSYS); }
            let word = |o: usize| u64::from_le_bytes(raw[o..o + 8].try_into().unwrap());
            let (flags, _pidfd, ctid, ptid, exit_sig, stack, stack_size, tls) = (word(0), word(8), word(16), word(24), word(32), word(40), word(48), word(56));
            if flags & (0x1000 | 0x2_0000_0000) != 0 { return Err(ENOSYS); } // CLONE_PIDFD / CLONE_INTO_CGROUP
            if exit_sig > 64 || (flags & CLONE_THREAD != 0 && exit_sig != 0) { return Err(EINVAL); }
            let newsp = match (stack, stack_size) {
                (0, 0) => 0,
                (0, _) | (_, 0) => return Err(EINVAL),
                (s, sz) => s.checked_add(sz).ok_or(EINVAL)?,
            };
            fork_clone(&p, f, flags | (exit_sig & 0xff), newsp, ptid, ctid, tls)
        }
        437 => { // openat2(dirfd, pathname, struct open_how *how, size_t size)
            if a3 < 24 || a3 > 4096 { return Err(EINVAL); }
            let raw = copy_in(&p, a2, a3)?;
            if raw[24..].iter().any(|&b| b != 0) { return Err(-7); } // E2BIG
            let flags = u64::from_le_bytes(raw[0..8].try_into().unwrap());
            let mode = u64::from_le_bytes(raw[8..16].try_into().unwrap());
            let resolve = u64::from_le_bytes(raw[16..24].try_into().unwrap());
            if resolve & !0x3f != 0 { return Err(EINVAL); }
            if resolve & !(RESOLVE_NO_SYMLINKS | RESOLVE_BENEATH | RESOLVE_IN_ROOT) != 0 { return Err(ENOSYS); }
            if mode & !0o7777 != 0 { return Err(EINVAL); }
            if mode != 0 && flags & (0x40 | 0x410000) == 0 { return Err(EINVAL); }
            open_with_resolve(&p, a0, a1, flags, mode, resolve)
        }
        436 => { // close_range: bounded descriptor table, optional CLOEXEC.
            let first = a0 as u32; let last = a1 as u32;
            if first > last || a2 & !6 != 0 { return Err(EINVAL); }
            if a2 & 2 != 0 { return Err(ENOSYS); } // UNSHARE requires per-thread descriptor tables.
            let end = last.min(process::MAX_HANDLES as u32 - 1);
            if first > end { return Ok(0); }
            for fd in first..=end {
                if a2 & 4 != 0 {
                    if p.handles.lock().get(fd as u64, 0).is_ok() { set_cloexec(&p, fd as u64, true); }
                } else {
                    if let Ok(h) = p.handles.lock().remove(fd as u64) { release_file_flock(h); }
                    set_cloexec(&p, fd as u64, false);
                }
            }
            Ok(0)
        }
        59 => { let path = path_at(&p, AT_FDCWD as u64, a0)?; execve(&p, f, path, a1, a2) }
        322 => { // execveat: reject unsupported flags rather than silently following a link.
            if a4 & !(AT_EMPTY_PATH | AT_SYMLINK_NOFOLLOW) != 0 { return Err(EINVAL); }
            if a4 & AT_EMPTY_PATH != 0 && user_cstr(&p, a1)?.is_empty() {
                if a0 as i32 as i64 == AT_FDCWD {
                    let cwd = with(&p, |s| s.cwd.clone());
                    return execve_with_fd(&p, f, cwd, None, a2, a3);
                }
                let h = p.handles.lock().get(a0 as u32 as u64, 0).map_err(|_| EBADF)?;
                let Object::File(file) = h.obj else { return Err(EACCES); };
                if file.node.is_dir() { return Err(EACCES); }
                let path = file.path.clone();
                return execve_with_fd(&p, f, path, Some(file), a2, a3);
            }
            let path = if a4 & AT_SYMLINK_NOFOLLOW != 0 {
                let path = path_at_nofollow(&p, a0, a1)?;
                if lookup_node(&p, &path)?.link_target().is_some() { return Err(ELOOP); }
                path
            } else { path_at(&p, a0, a1)? };
            execve_with_fd(&p, f, path, None, a2, a3)
        }
        61 => wait4(&p, a0 as i32 as i64, a1, a2 as u32 as u64, a3), // pid_t is 32-bit
        247 => { // waitid(idtype, id, infop, options): P_ALL 0, P_PID 1, P_PGID 2; WEXITED 4 required
            if a3 & 4 == 0 { return Err(EINVAL); }
            let sel = match a0 { 0 => -1, 1 => a1 as i64, 2 => -(a1 as i64), _ => return Err(EINVAL) };
            let mut st = [0u8; 4];
            let pid = wait4_status(&p, if sel == -0 { 0 } else { sel }, a3 & 1, &mut st)?;
            if a2 != 0 {
                let w = u32::from_le_bytes(st); let (code, status) = if w & 0x7f == 0 { (1, (w >> 8) & 0xff) } else { (2, w & 0x7f) }; // CLD_EXITED / CLD_KILLED
                let mut si = abi::siginfo(if pid == 0 { 0 } else { 17 }, code, pid as u32, 0); si[24..28].copy_from_slice(&status.to_le_bytes());
                copy_out(&p, a2, &si)?;
            }
            Ok(0)
        }
        15 => sigreturn(&p, f),
        332 => { // statx
            let flags = a2 as u32 as u64;
            if flags & !(AT_EMPTY_PATH | AT_SYMLINK_NOFOLLOW | 0x800 | 0x6000) != 0 || (flags & 0x6000) == 0x6000 { return Err(EINVAL); }
            if flags & AT_EMPTY_PATH != 0 && user_cstr(&p, a1)?.is_empty() {
                if a0 as i32 as i64 == AT_FDCWD {
                    let cwd = with(&p, |s| s.cwd.clone());
                    let b = statx_node(&lookup_node(&p, &cwd)?);
                    copy_out(&p, a4, &b)?;
                    return Ok(0);
                }
                return statx_fd(&p, a0 as u32 as u64, a4);
            }
            let path = if a2 & AT_SYMLINK_NOFOLLOW != 0 { path_at_nofollow(&p, a0, a1)? } else { path_at(&p, a0, a1)? };
            let b = if path == "/dev/tty" || path == "/dev/console" { abi::statx_bytes(1, abi::S_IFCHR | 0o620, 0, 5, 0, 136 << 8, 0) } else if let Some(d) = dev_of(&path) { abi::statx_bytes(10 + d as u64, abi::S_IFCHR | 0o666, 0, 0, 0, dev_rdev(d), 0) } else if path == "/dev/dri/card0" { abi::statx_bytes(226, abi::S_IFCHR | 0o666, 0, 0, 0, 226 << 8, 0) } else if let Some((m, r, i)) = audio_path_stat(&path) { abi::statx_bytes(i, m, 0, 0, 0, r, 0) } else if let Some((m, r, i)) = pty_path_stat(&path) { abi::statx_bytes(i, m, p.uid, 5, 0, r, 0) } else { statx_node(&lookup_node(&p, &path)?) };
            copy_out(&p, a4, &b)?; Ok(0)
        }
        95 => Ok(with(&p, |s| { let old = s.umask; s.umask = (a0 as u16) & 0o777; old as u64 })),
        109 => { // setpgid(pid, pgid): self or a child
            if (a0 as i32) < 0 || (a1 as i32) < 0 { return Err(EINVAL); }
            let target = if a0 as u32 == 0 { p.clone() } else { let t = process::get(a0 as u32 as u64).ok_or(-3)?; if t.pid != p.pid && t.ppid != p.pid { return Err(-3); } t };
            let pg = if a1 as u32 == 0 { target.pid } else { a1 as u32 as u64 };
            if target.linux.lock().is_none() || sid_of(&target) != sid_of(&p) || sid_of(&target) == target.pid { return Err(EPERM); }
            if pg != target.pid && !linux_procs().iter().any(|q| pgid_of(q) == pg && sid_of(q) == sid_of(&target)) { return Err(EPERM); }
            if target.linux.lock().is_none() { return Err(EPERM); }
            with(&target, |s| s.pgid = pg); Ok(0)
        }
        111 => Ok(pgid_of(&p)),
        121 | 124 => { let t = if a0 as u32 == 0 { p.clone() } else { process::get(a0 as u32 as u64).ok_or(-3)? }; if t.linux.lock().is_none() { return Err(-3); } Ok(if n == 121 { pgid_of(&t) } else { sid_of(&t) }) }
        112 => { if linux_procs().iter().any(|q| q.pid != p.pid && pgid_of(q) == p.pid) || pgid_of(&p) == p.pid { return Err(EPERM); } with(&p, |s| { s.pgid = p.pid; s.sid = p.pid; }); Ok(p.pid) } // setsid
        81 => { let h = p.handles.lock().get(a0, 0).map_err(|_| EBADF)?; let Object::File(f) = h.obj else { return Err(ENOTDIR) }; if !f.node.is_dir() { return Err(ENOTDIR); } let path = f.path.clone(); fs::access(&path, p.uid, p.gid, 1).map_err(|e| e.errno())?; with(&p, |s| s.cwd = path); Ok(0) }
        83 | 258 => { let path = if n == 83 { path_at_nofollow(&p, AT_FDCWD as u64, a0)? } else { path_at_nofollow(&p, a0, a1)? }; if fs::lookup(&path).is_ok() { return Err(EEXIST); } let mode = (if n == 83 { a1 } else { a2 }) as u16 & !with(&p, |s| s.umask) & 0o777; fs::mkdir_as_mode(&path, p.uid, p.gid, mode).map_err(|e| e.errno())?; Ok(0) }
        84 | 87 | 263 => { // rmdir / unlink / unlinkat
            if n == 263 && a2 & !0x200 != 0 { return Err(EINVAL); }
            let path = if n == 263 { path_at_nofollow(&p, a0, a1)? } else { path_at_nofollow(&p, AT_FDCWD as u64, a0)? };
            let node = fs::lookup(&path).map_err(|e| e.errno())?;
            let want_dir = n == 84 || (n == 263 && a2 & 0x200 != 0);
            if want_dir && !node.is_dir() { return Err(ENOTDIR); } if !want_dir && node.is_dir() { return Err(-21); }
            fs::remove_typed_as(&path, p.uid, p.gid, want_dir).map_err(|e| if want_dir && matches!(e, fs::FsError::Exists) { -39 } else { e.errno() })?; Ok(0)
        }
        90 | 268 => { let (path, mode) = if n == 90 { (path_at(&p, AT_FDCWD as u64, a0)?, a1) } else { (path_at(&p, a0, a1)?, a2) }; fs::chmod_as(&path, mode as u16, p.uid, p.gid).map_err(|e| e.errno())?; Ok(0) }
        91 => { // fchmod
            let h = p.handles.lock().get(a0 as u32 as u64, 0).map_err(|_| EBADF)?;
            let Object::File(file) = h.obj else { return Err(EINVAL); };
            if file.node.readonly || (p.uid != 0 && p.uid != file.node.uid) { return Err(EPERM); }
            if !file.node.is_symlink() {
                *file.node.mode.lock() = (a1 as u16) & 0o777;
                fs::DIRTY.fetch_add(1, Ordering::Relaxed);
            }
            Ok(0)
        }
        74 | 75 => { // fsync / fdatasync
            let h = p.handles.lock().get(a0 as u32 as u64, 0).map_err(|_| EBADF)?;
            let Object::File(ref file) = h.obj else { return Err(EINVAL); };
            if file.path.starts_with("/memfd:") { return Ok(0); }
            persist_sync()
        }
        280 => { // utimensat(dirfd, pathname, times[2], flags)
            if a3 & !AT_SYMLINK_NOFOLLOW != 0 { return Err(EINVAL); }
            const UTIME_NOW: u64 = 0x3fff_ffff; const UTIME_OMIT: u64 = 0x3fff_fffe;
            let mut new_mtime: Option<u64> = if a2 == 0 { Some(crate::drivers::rtc::unix_now().unwrap_or(0)) } else { None };
            if a2 != 0 {
                let b = copy_in(&p, a2, 32)?;
                for i in [0usize, 16] {
                    let ns = u64::from_le_bytes(b[i + 8..i + 16].try_into().unwrap());
                    if ns >= 1_000_000_000 && ns != UTIME_NOW && ns != UTIME_OMIT { return Err(EINVAL); }
                }
                let mtime_ns = u64::from_le_bytes(b[24..32].try_into().unwrap());
                if mtime_ns == UTIME_NOW {
                    new_mtime = Some(crate::drivers::rtc::unix_now().unwrap_or(0));
                } else if mtime_ns != UTIME_OMIT {
                    let sec = i64::from_le_bytes(b[16..24].try_into().unwrap());
                    new_mtime = Some(sec.max(0) as u64);
                }
            }
            let node = if a1 == 0 {
                let h = p.handles.lock().get(a0 as u32 as u64, 0).map_err(|_| EBADF)?;
                let Object::File(f) = h.obj else { return Err(EINVAL); };
                f.node.clone()
            } else {
                let path = if a3 & AT_SYMLINK_NOFOLLOW != 0 { path_at_nofollow(&p, a0, a1)? } else { path_at(&p, a0, a1)? };
                lookup_node(&p, &path)?
            };
            if node.readonly { return Err(EPERM); }
            if p.uid != 0 && p.uid != node.uid { return Err(EPERM); }
            if let Some(ts) = new_mtime {
                node.set_mtime(ts);
                fs::DIRTY.fetch_add(1, Ordering::Relaxed);
            }
            Ok(0)
        }
        326 => { // copy_file_range(fd_in, off_in, fd_out, off_out, len, flags)
            if a5 as u32 != 0 { return Err(EINVAL); }
            let in_h = p.handles.lock().get(a0 as u32 as u64, RIGHT_READ).map_err(|_| EBADF)?;
            let out_h = p.handles.lock().get(a2 as u32 as u64, RIGHT_WRITE).map_err(|_| EBADF)?;
            let (Object::File(in_f), Object::File(out_f)) = (in_h.obj, out_h.obj) else { return Err(EINVAL); };
            if in_f.node.is_dir() || out_f.node.is_dir() { return Err(-21); } // EISDIR
            if !out_f.writable { return Err(EBADF); }
            let in_off = if a1 != 0 {
                let v = i64::from_le_bytes(copy_in(&p, a1, 8)?[..8].try_into().unwrap());
                if v < 0 { return Err(EINVAL); }
                copy_out(&p, a1, &v.to_le_bytes())?;
                Some(v)
            } else { None };
            let out_off = if a3 != 0 {
                let v = i64::from_le_bytes(copy_in(&p, a3, 8)?[..8].try_into().unwrap());
                if v < 0 { return Err(EINVAL); }
                copy_out(&p, a3, &v.to_le_bytes())?;
                Some(v)
            } else { None };
            let want = a4.min(MAX_IO) as usize;
            if want == 0 { return Ok(0); }
            let in_pos = in_off.map(|v| v as u64).unwrap_or_else(|| *in_f.pos.lock() as u64);
            let out_pos = out_off.map(|v| v as u64).unwrap_or_else(|| *out_f.pos.lock() as u64);
            if copy_file_range_overlaps(Arc::ptr_eq(&in_f.node, &out_f.node), in_pos, out_pos, want) { return Err(EINVAL); }
            let data = pread(&in_f, in_pos, want)?;
            if data.is_empty() { return Ok(0); }
            let written = match out_off {
                Some(off) => {
                    (off as u64).checked_add(data.len() as u64).filter(|v| *v <= (1u64 << 34)).ok_or(-27i64)?;
                    let pos_f = OpenFile { node: out_f.node.clone(), pos: crate::sync::SpinLock::new(off as usize), writable: true, path: out_f.path.clone(), caller_uid: out_f.caller_uid };
                    let n = pos_f.write(&data).map_err(|e| e.errno())?;
                    let next = off.checked_add(n as i64).ok_or(EINVAL)?;
                    copy_out(&p, a3, &next.to_le_bytes())?;
                    n
                }
                None => out_f.write(&data).map_err(|e| e.errno())?,
            };
            if let Some(off) = in_off {
                let next = off.checked_add(written as i64).ok_or(EINVAL)?;
                copy_out(&p, a1, &next.to_le_bytes())?;
            } else {
                *in_f.pos.lock() = (in_pos as usize).saturating_add(written);
            }
            Ok(written as u64)
        }
        4 => { let path = path_at(&p, AT_FDCWD as u64, a0)?; stat_path(&p, &path, a1) }
        6 => { let path = path_at_nofollow(&p, AT_FDCWD as u64, a0)?; stat_path(&p, &path, a1) } // lstat
        5 => fstat(&p, a0 as u32 as u64, a1),
        262 => { if a3 & !(AT_EMPTY_PATH | AT_SYMLINK_NOFOLLOW | 0x800) != 0 { return Err(EINVAL); } if a3 & AT_EMPTY_PATH != 0 && user_cstr(&p, a1)?.is_empty() { if a0 as i32 as i64 == AT_FDCWD { let cwd = with(&p, |s| s.cwd.clone()); return stat_path(&p, &cwd, a2); } return fstat(&p, a0 as u32 as u64, a2); } let path = if a3 & AT_SYMLINK_NOFOLLOW != 0 { path_at_nofollow(&p, a0, a1)? } else { path_at(&p, a0, a1)? }; stat_path(&p, &path, a2) }
        8 => { // lseek
            let h = p.handles.lock().get(a0, 0).map_err(|_| EBADF)?;
            let Object::File(file) = h.obj else { return Err(ESPIPE) };
            let size = file.node.size() as i64;
            let mut pos = file.pos.lock();
            let base = match a2 { 0 => 0i64, 1 => *pos as i64, 2 => size, _ => return Err(EINVAL) };
            let np = base.checked_add(a1 as i64).filter(|v| *v >= 0).ok_or(EINVAL)?; *pos = np as usize; Ok(np as u64)
        }
        9 => mmap(&p, a0, a1, a2, a3, a4, a5),
        10 => {
            if let Some((len, pr)) = mprotect_validate(a0, a1, a2)? {
                p.space.lock().protect(a0, len, pr)?;
            }
            Ok(0)
        }
        11 => { if a0 % 4096 != 0 || a1 == 0 { return Err(EINVAL); } if p.space.lock().unmap(a0, a1.checked_add(4095).ok_or(EINVAL)? & !4095)? { crate::arch::smp::shootdown(); } Ok(0) }
        12 => { // brk
            let (start, cur) = with(&p, |s| (s.brk_start, s.brk));
            if a0 < start || a0 > start + (1 << 32) { return Ok(cur); }
            let (old_end, new_end) = (abi::align_up(cur), abi::align_up(a0));
            let mut s = p.space.lock();
            if new_end > old_end { if s.add_vma(old_end, new_end - old_end, PROT_R | PROT_W).is_err() { return Ok(cur); } }
            else if new_end < old_end { let _ = s.unmap(new_end, old_end - new_end); }
            drop(s); with(&p, |s| s.brk = a0); Ok(a0)
        }
        13 => { // rt_sigaction
            if a0 == 0 || a0 > 64 || a3 != 8 { return Err(EINVAL); }
            let old = with(&p, |s| s.acts[a0 as usize]);
            if a1 != 0 {
                if a0 == 9 || a0 == 19 { return Err(EINVAL); }
                let b = copy_in(&p, a1, 32)?; let g = |i: usize| u64::from_le_bytes(b[i * 8..i * 8 + 8].try_into().unwrap());
                let act = SigAct { handler: g(0), flags: g(1), restorer: g(2), mask: g(3) };
                if act.handler > 1 && !vmm::in_user(act.handler) { return Err(EFAULT); }
                with(&p, |s| s.acts[a0 as usize] = act);
            }
            if a2 != 0 { let mut b = [0u8; 32]; for (i, v) in [old.handler, old.flags, old.restorer, old.mask].iter().enumerate() { b[i * 8..i * 8 + 8].copy_from_slice(&v.to_le_bytes()); } copy_out(&p, a2, &b)?; }
            Ok(0)
        }
        14 => { // rt_sigprocmask: per-thread mask over signals 1..64
            if a3 != 8 { return Err(EINVAL); }
            let old = if a1 != 0 { let set = u64::from_le_bytes(copy_in(&p, a1, 8)?[..8].try_into().unwrap()); sched::sigprocmask(a0, abi::mask_to_native(set))? } else { sched::current_sig_mask() };
            if a2 != 0 { copy_out(&p, a2, &abi::mask_from_native(old).to_le_bytes())?; } Ok(0)
        }
        131 => { // sigaltstack(ss, old_ss): per-thread alternate signal stack enable/disable/query.
            let tid = sched::current_tid();
            let cur = with(&p, |s| s.alt_stacks.iter().find(|e| e.0 == tid).map(|e| e.1))
                .unwrap_or(AltStack { sp: 0, size: 0, flags: SS_DISABLE });
            let on_stack = on_sig_stack(f.rsp, cur);
            let mut next: Option<AltStack> = None;
            if a0 != 0 {
                let b = copy_in(&p, a0, 24)?;
                let sp = u64::from_le_bytes(b[0..8].try_into().unwrap());
                let flags = u32::from_le_bytes(b[8..12].try_into().unwrap());
                let size = u64::from_le_bytes(b[16..24].try_into().unwrap());
                if on_stack { return Err(EPERM); }
                if flags & !(SS_DISABLE | SS_AUTODISARM) != 0 { return Err(EINVAL); }
                if flags & SS_DISABLE != 0 {
                    if flags != SS_DISABLE { return Err(EINVAL); }
                    next = Some(AltStack { sp: 0, size: 0, flags: SS_DISABLE });
                } else {
                    if size < MINSIGSTKSZ { return Err(ENOMEM); }
                    if sp == 0 || !crate::mm::is_user_range(sp, size) { return Err(EFAULT); }
                    next = Some(AltStack { sp, size, flags });
                }
            }
            if a1 != 0 {
                let mut b = [0u8; 24];
                let out_flags = if cur.flags & SS_DISABLE != 0 {
                    SS_DISABLE
                } else if on_stack {
                    cur.flags | SS_ONSTACK
                } else {
                    cur.flags
                };
                b[0..8].copy_from_slice(&cur.sp.to_le_bytes());
                b[8..12].copy_from_slice(&out_flags.to_le_bytes());
                b[16..24].copy_from_slice(&cur.size.to_le_bytes());
                copy_out(&p, a1, &b)?;
            }
            if let Some(alt) = next {
                with(&p, |s| {
                    s.alt_stacks.retain(|e| e.0 != tid);
                    if alt.flags & SS_DISABLE == 0 { s.alt_stacks.push((tid, alt)); }
                });
            }
            Ok(0)
        }
        16 => ioctl(&p, a0 as u32 as u64, a1 as u32 as u64, a2),
        17 => pread64_impl(&p, a0 as u32 as u64, a1, a2, a3),
        18 => pwrite64_impl(&p, a0 as u32 as u64, a1, a2, a3),
        19 | 20 => { // readv / writev
            if a2 > 1024 { return Err(EINVAL); }
            let right = if n == 20 { RIGHT_WRITE } else { RIGHT_READ };
            p.handles.lock().get(a0, right).map_err(|_| EBADF)?;
            if a2 == 0 { return Ok(0); }
            let iov = copy_in(&p, a1, a2 * 16)?; let mut total = 0u64;
            for i in 0..a2 as usize {
                let base = u64::from_le_bytes(iov[i * 16..i * 16 + 8].try_into().unwrap()); let len = u64::from_le_bytes(iov[i * 16 + 8..i * 16 + 16].try_into().unwrap()).min(MAX_IO);
                if len == 0 { continue; }
                let result = if n == 20 {
                    copy_in(&p, base, len).and_then(|d| write_fd(&p, a0 as u32 as u64, &d))
                } else {
                    read_fd(&p, a0 as u32 as u64, len as usize).and_then(|d| { copy_out(&p, base, &d)?; Ok(d.len() as u64) })
                };
                match result {
                    Ok(done) => { total += done; if done < len { break; } }
                    Err(e) => { if total == 0 { return Err(e); } break; }
                }
            }
            Ok(total)
        }
        21 => { let path = path_at(&p, AT_FDCWD as u64, a0)?; access(&p, &path, a1) }
        269 | 439 => { // faccessat / faccessat2(AT_SYMLINK_NOFOLLOW | AT_EACCESS | AT_EMPTY_PATH)
            if n == 439 && a3 & !(AT_SYMLINK_NOFOLLOW | AT_EACCESS | AT_EMPTY_PATH) != 0 { return Err(EINVAL); }
            let path = if n == 439 && a3 & AT_EMPTY_PATH != 0 && user_cstr(&p, a1)?.is_empty() {
                if a0 as i32 as i64 == AT_FDCWD { with(&p, |s| s.cwd.clone()) }
                else {
                    match p.handles.lock().get(a0 as u32 as u64, 0)?.obj {
                        Object::File(f) => f.path.clone(),
                        _ => return Err(EBADF),
                    }
                }
            } else if n == 439 && a3 & AT_SYMLINK_NOFOLLOW != 0 {
                path_at_nofollow(&p, a0, a1)?
            } else {
                path_at(&p, a0, a1)?
            };
            access(&p, &path, a2)
        }
        24 => { sched::yield_now(); Ok(0) }
        27 => { // mincore: snapshot resident page-table mappings without faulting them in.
            if a0 % 4096 != 0 { return Err(EINVAL); }
            if a1 == 0 { return Ok(0); }
            let len = a1.checked_add(4095).ok_or(EINVAL)? & !4095;
            if !crate::mm::is_user_range(a0, len) { return Err(ENOMEM); }
            let pages = len / 4096;
            if pages > MAX_IO { return Err(ENOMEM); }
            let mut result = vec![0u8; pages as usize];
            {
                let sp = p.space.lock();
                let end = a0 + len; let mut at = a0;
                while at < end { let v = sp.find(at).ok_or(ENOMEM)?; at = v.end.min(end); }
                for (i, byte) in result.iter_mut().enumerate() {
                    *byte = crate::mm::paging::translate(sp.root, a0 + i as u64 * 4096).is_some() as u8;
                }
            }
            copy_out(&p, a2, &result)?; Ok(0)
        }
        28 => { // madvise: hints and private anonymous MADV_DONTNEED.
            if a0 % 4096 != 0 { return Err(EINVAL); }
            if !matches!(a2, 0..=4 | 8..=23 | 25 | 100 | 101) { return Err(EINVAL); }
            if a1 == 0 { return Ok(0); }
            let len = a1.checked_add(4095).ok_or(EINVAL)? & !4095;
            let end = a0.checked_add(len).ok_or(EINVAL)?;
            if !crate::mm::is_user_range(a0, len) { return Err(ENOMEM); }
            if a2 == 4 {
                p.space.lock().discard_anonymous(a0, len)?;
                return Ok(0);
            }
            let sp = p.space.lock(); let mut at = a0;
            while at < end { let v = sp.find(at).ok_or(ENOMEM)?; at = v.end.min(end); }
            if a2 <= 3 { Ok(0) } else { Err(ENOSYS) }
        }
        157 => match a0 {
            15 => { // PR_SET_NAME: read at most 15 bytes, stopping at NUL.
                let mut b = [0u8; 16];
                for i in 0..15 {
                    let addr = a1.checked_add(i as u64).ok_or(EFAULT)?;
                    let v = copy_in(&p, addr, 1)?[0];
                    if v == 0 { break; }
                    b[i] = v;
                }
                let tid = sched::current_tid();
                let end = b.iter().position(|&v| v == 0).unwrap_or(16);
                sched::set_user_task_name(p.pid, tid, String::from_utf8_lossy(&b[..end]).into_owned());
                with(&p, |s| { s.thread_names.retain(|e| e.0 != tid); s.thread_names.push((tid, b)); });
                Ok(0)
            }
            16 => { // PR_GET_NAME
                let tid = sched::current_tid();
                let b = with(&p, |s| s.thread_names.iter().find(|e| e.0 == tid).map(|e| e.1));
                let b = b.unwrap_or_else(|| { let n = p.name.as_bytes(); let mut b = [0u8; 16]; b[..n.len().min(15)].copy_from_slice(&n[..n.len().min(15)]); b });
                if a1 == 0 { return Err(EFAULT); }
                copy_out(&p, a1, &b)?; Ok(0)
            }
            2 => { // PR_GET_PDEATHSIG
                if a1 == 0 { return Err(EFAULT); }
                let sig = with(&p, |s| prctl_state_op(s, a0, a1, a2, a3, a4))?;
                copy_out(&p, a1, &(sig as i32).to_le_bytes())?;
                Ok(0)
            }
            1 | 3 | 4 | 23 | 29 | 30 | 38 | 39 => with(&p, |s| prctl_state_op(s, a0, a1, a2, a3, a4)),
            // Do not claim lifecycle controls were applied when they were not.
            36 | 37 => Err(ENOSYS),
            _ => Err(EINVAL)
        },
        105 | 106 => { // setuid/setgid: only the existing corresponding identity is supported.
            let id = if n == 105 { p.uid } else { p.gid };
            if a0 as u32 == id { Ok(0) } else { Err(EPERM) }
        }
        113 | 114 | 117 | 119 => { // setreuid/setregid/setresuid/setresgid: no identity changes.
            let id = if n == 113 || n == 117 { p.uid } else { p.gid };
            let valid = |v: u64| v as u32 == id || v as u32 == u32::MAX;
            if valid(a0) && valid(a1) && (n == 113 || n == 114 || valid(a2)) { Ok(0) } else { Err(EPERM) }
        }
        116 => { // setgroups: only root may retain the empty supplementary group set.
            if p.uid != 0 || a0 != 0 { Err(EPERM) } else { Ok(0) }
        }
        77 => { if a1 > i64::MAX as u64 { return Err(EINVAL); } if a1 > 1 << 34 { return Err(-27); } let h = p.handles.lock().get(a0, RIGHT_WRITE).map_err(|_| EBADF)?; let Object::File(f) = h.obj else { return Err(EINVAL) }; f.set_len(a1 as usize).map_err(|e| e.errno())?; Ok(0) } // ftruncate
        76 => { if a1 > i64::MAX as u64 { return Err(EINVAL); } if a1 > 1 << 34 { return Err(-27); } let path = path_at(&p, AT_FDCWD as u64, a0)?; let f = fs::open_as(&path, fs::O_WRITE, p.uid, p.gid).map_err(|e| e.errno())?; f.set_len(a1 as usize).map_err(|e| e.errno())?; Ok(0) } // truncate
        26 => { if a2 & !7 != 0 || a2 & 5 == 5 { return Err(EINVAL); } if a2 & 2 != 0 { return Err(ENOSYS); } if a0 % 4096 != 0 { return Err(EINVAL); } if a1 == 0 { return Ok(0); } p.space.lock().sync(a0, a1.checked_add(4095).ok_or(EINVAL)? & !4095)?; Ok(0) } // msync
        32 => { let fd = { let mut t = p.handles.lock(); let h = t.get(a0 as u32 as u64, 0).map_err(|_| EBADF)?; t.insert(h)? }; with(&p, |s| s.cloexec(fd, false)); Ok(fd) }
        33 | 292 => { let (a0, a1, a2) = (a0 as u32 as u64, a1 as u32 as u64, a2 as u32 as u64); if n == 292 && (a0 == a1 || a2 & !0x80000 != 0) { return Err(EINVAL); }
            if a1 >= process::MAX_HANDLES as u64 { return Err(EBADF); }
            let (fd, old) = { let mut t = p.handles.lock(); let h = t.get(a0, 0).map_err(|_| EBADF)?; if a0 == a1 { return Ok(a1); } let old = t.remove(a1).ok(); (t.insert_at(a1, h)?, old) };
            if let Some(old) = old { release_file_flock(old); }
            with(&p, |s| s.cloexec(fd, n == 292 && a2 & 0x80000 != 0)); Ok(fd) }
        35 | 230 => { // nanosleep / clock_nanosleep
            let (clock, flags, req, rem) = if n == 35 { (1, 0, a0, a1) } else { (a0 as u32 as u64, a1 as u32 as u64, a2, a3) };
            if !matches!(clock, 0 | 1 | 7) || flags & !1 != 0 { return Err(EINVAL); }
            let duration = timespec_ms(&p, req)?;
            let now = || if clock == 0 && flags == 1 { now_ms() } else { crate::time::uptime_ms() };
            let deadline = if flags == 1 { duration } else { now().saturating_add(duration) };
            loop {
                let remaining = deadline.saturating_sub(now());
                if remaining == 0 { return Ok(0); }
                if interrupted() {
                    if flags == 0 && rem != 0 {
                        let mut b = [0u8; 16];
                        b[..8].copy_from_slice(&(remaining / 1000).to_le_bytes());
                        b[8..].copy_from_slice(&((remaining % 1000) * 1_000_000).to_le_bytes());
                        copy_out(&p, rem, &b)?;
                    }
                    return Err(EINTR);
                }
                sched::sleep_ms(remaining.min(1000));
            }
        }
        39 => Ok(p.pid), 110 => Ok(p.ppid), 186 => Ok(sched::current_tid()),
        102 | 107 => Ok(p.uid as u64), 104 | 108 => Ok(p.gid as u64),
        118 | 120 => { // getresuid / getresgid: HKOS has a single immutable identity per process.
            let id = if n == 118 { p.uid } else { p.gid };
            let bytes = (id as u32).to_le_bytes();
            copy_out(&p, a0, &bytes)?;
            copy_out(&p, a1, &bytes)?;
            copy_out(&p, a2, &bytes)?;
            Ok(0)
        }
        115 => { // getgroups: no supplementary groups in the current HKOS identity model.
            if (a0 as i32) < 0 { return Err(EINVAL); }
            Ok(0)
        }
        60 => { if p.threads.lock().len() <= 1 { crate::console::set_raw(false); crate::syscall::kill_siblings_and_exit(p, (a0 & 0xff) as i64) } drop(p); sched::exit_current((a0 & 0xff) as i64) }
        231 => { crate::console::set_raw(false); crate::syscall::kill_siblings_and_exit(p, (a0 & 0xff) as i64) },
        63 => { copy_out(&p, a0, &current_utsname(false))?; Ok(0) }
        72 => fcntl(&p, a0 as u32 as u64, a1 as u32 as u64, a2),
        73 => { // flock(fd, operation)
            let h = p.handles.lock().get(a0 as u32 as u64, 0).map_err(|_| EBADF)?;
            let Object::File(file) = h.obj else { return Err(EINVAL); };
            let op = a1 as u32;
            let (_cmd, nonblock) = validate_flock_op(op)?;
            let owner_id = Arc::as_ptr(&file) as u64;
            loop {
                match fs::flock_op(&file.node, owner_id, op) {
                    Ok(()) => return Ok(0),
                    Err(e) if e == EAGAIN && !nonblock => {
                        if interrupted() { return Err(EINTR); }
                        sched::yield_now();
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        79 => { let c = with(&p, |s| s.cwd.clone()); if (c.len() + 1) as u64 > a1 { return Err(ERANGE); } let mut b = c.into_bytes(); b.push(0); copy_out(&p, a0, &b)?; Ok(b.len() as u64) }
        80 => { let path = path_at(&p, AT_FDCWD as u64, a0)?; let n = lookup_node(&p, &path)?; if !n.is_dir() { return Err(ENOTDIR); } fs::access(&path, p.uid, p.gid, 1).map_err(|e| e.errno())?; with(&p, |s| s.cwd = path); Ok(0) }
        89 | 267 => { // readlink(at)
            let path = if n == 89 {
                path_at_nofollow(&p, AT_FDCWD as u64, a0)?
            } else if user_cstr(&p, a1)?.is_empty() && a0 as i32 as i64 != AT_FDCWD {
                match p.handles.lock().get(a0 as u32 as u64, 0)?.obj {
                    Object::File(f) => f.path.clone(),
                    _ => return Err(EBADF),
                }
            } else {
                path_at_nofollow(&p, a0, a1)?
            };
            let (buf, sz) = if n == 89 { (a1, a2) } else { (a2, a3) };
            if sz == 0 || sz > i32::MAX as u64 { return Err(EINVAL); }
            let t = if crate::linux_proc::is_proc(&path) { crate::linux_proc::link(&p, &path)? } else { lookup_node(&p, &path)?.link_target() };
            let t = t.ok_or_else(|| if lookup_node(&p, &path).is_ok() { EINVAL } else { ENOENT })?;
            let b = &t.as_bytes()[..t.len().min(sz as usize)]; copy_out(&p, buf, b)?; Ok(b.len() as u64)
        }
        88 | 266 => { // symlink(target, linkpath) / symlinkat(target, dirfd, linkpath)
            let target = user_cstr(&p, a0)?; if target.is_empty() { return Err(ENOENT); }
            let path = if n == 88 { path_at_nofollow(&p, AT_FDCWD as u64, a1)? } else { path_at_nofollow(&p, a1, a2)? };
            if fs::lookup(&path).is_ok() || crate::linux_proc::is_proc(&path) || crate::linux_proc::is_sys(&path) { return Err(EEXIST); }
            fs::symlink_as(&path, &target, p.uid, p.gid).map_err(|e| e.errno())?; Ok(0)
        }
        86 | 265 => { // link(old, new) / linkat(olddir, old, newdir, new, flags): AT_SYMLINK_FOLLOW 0x400
            if n == 265 && a4 & !0x400 != 0 { return Err(EINVAL); }
            let (old, new) = if n == 86 { (path_at_nofollow(&p, AT_FDCWD as u64, a0)?, path_at_nofollow(&p, AT_FDCWD as u64, a1)?) }
                else if a4 & 0x400 != 0 { (path_at(&p, a0, a1)?, path_at_nofollow(&p, a2, a3)?) } else { (path_at_nofollow(&p, a0, a1)?, path_at_nofollow(&p, a2, a3)?) };
            if crate::linux_proc::is_proc(&old) || crate::linux_proc::is_proc(&new) || crate::linux_proc::is_sys(&old) || crate::linux_proc::is_sys(&new) { return Err(-18); } // EXDEV
            if fs::lookup(&new).is_ok() { return Err(EEXIST); }
            fs::link_as(&old, &new, p.uid, p.gid).map_err(|e| e.errno())?; Ok(0)
        }
        82 | 264 | 316 => { // rename / renameat / renameat2(RENAME_NOREPLACE)
            let (src, dst, fl) = match n { 82 => (path_at_nofollow(&p, AT_FDCWD as u64, a0)?, path_at_nofollow(&p, AT_FDCWD as u64, a1)?, 0), 264 => (path_at_nofollow(&p, a0, a1)?, path_at_nofollow(&p, a2, a3)?, 0), _ => (path_at_nofollow(&p, a0, a1)?, path_at_nofollow(&p, a2, a3)?, a4) };
            if fl & !1 != 0 { return Err(EINVAL); }
            rename(&p, &src, &dst, fl & 1 != 0)
        }
        96 => { let ms = now_ms(); let mut b = [0u8; 16]; b[..8].copy_from_slice(&(ms / 1000).to_le_bytes()); b[8..].copy_from_slice(&((ms % 1000) * 1000).to_le_bytes()); if a0 != 0 { copy_out(&p, a0, &b)?; } if a1 != 0 { copy_out(&p, a1, &[0u8; 8])?; } Ok(0) }
        201 => { let t = now_ms() / 1000; if a0 != 0 { copy_out(&p, a0, &t.to_le_bytes())?; } Ok(t) }
        228 => { // clock_gettime
            let ns = clock_gettime_ns(&p, a0 as i32)?;
            let mut b = [0u8; 16]; b[..8].copy_from_slice(&(ns / 1_000_000_000).to_le_bytes()); b[8..].copy_from_slice(&(ns % 1_000_000_000).to_le_bytes()); copy_out(&p, a1, &b)?; Ok(0)
        }
        229 => { // clock_getres: report the actual clock source granularity.
            let ns: u64 = match a0 as i32 {
                0 | 5 | 6 => 1_000_000,
                2 | 3 => 10_000_000,
                1 | 4 | 7 => { let hz = crate::time::tsc_hz(); if hz == 0 { 10_000_000 } else { 1_000_000_000u64.div_ceil(hz) } },
                _ => return Err(EINVAL),
            };
            if a1 != 0 { let mut b = [0u8; 16]; b[8..].copy_from_slice(&ns.to_le_bytes()); copy_out(&p, a1, &b)?; } Ok(0)
        }
        97 | 160 | 302 => { // getrlimit / setrlimit / prlimit64
            let (target, res, newp, oldp) = if n == 97 {
                (p.clone(), a0, 0, a1)
            } else if n == 160 {
                (p.clone(), a0, a1, 0)
            } else {
                let pid = a0 as i32;
                if pid < 0 { return Err(EINVAL); }
                let tp = if pid == 0 || pid as u64 == p.pid {
                    p.clone()
                } else {
                    let tp = process::get(pid as u32 as u64).ok_or(-3i64)?;
                    if p.uid != 0 && p.uid != tp.uid { return Err(EPERM); }
                    if tp.linux.lock().is_none() { return Err(EPERM); }
                    tp
                };
                (tp, a1, a2, a3)
            };
            if (n == 97 && oldp == 0) || (n == 160 && newp == 0) { return Err(EFAULT); }
            let new_lim = if newp != 0 {
                let b = copy_in(&p, newp, 16)?;
                Some((u64::from_le_bytes(b[..8].try_into().unwrap()), u64::from_le_bytes(b[8..].try_into().unwrap())))
            } else {
                None
            };
            let (cur, max) = with(&target, |s| prlimit_update(&mut s.rlimits, res as u32, new_lim, p.uid == 0))?;
            if oldp != 0 {
                let mut b = [0u8; 16];
                b[..8].copy_from_slice(&cur.to_le_bytes());
                b[8..].copy_from_slice(&max.to_le_bytes());
                copy_out(&p, oldp, &b)?;
            }
            Ok(0)
        }
        158 => {
            arch_prctl_validate(a0, a1)?;
            match a0 {
                ARCH_SET_GS => sched::set_user_gs_base(a1),
                ARCH_SET_FS => {
                    let r = sched::set_fs_base(a1)?;
                    with(&p, |s| s.tls_base = a1);
                    Ok(r)
                }
                ARCH_GET_FS | ARCH_GET_GS => {
                    let reg = if a0 == ARCH_GET_FS { crate::arch::cpu::MSR_FS_BASE } else { crate::arch::cpu::MSR_KERNEL_GS_BASE };
                    let v = unsafe { crate::arch::cpu::rdmsr(reg) };
                    copy_out(&p, a1, &v.to_le_bytes())?;
                    Ok(0)
                }
                _ => Err(EINVAL),
            }
        },
        202 => futex_impl(&p, a0, a1, a2, a3, a4, a5, false),
        140 | 141 => { // getpriority / setpriority: current thread, normal nice value only.
            if a0 != 0 { return Err(ENOSYS); }
            if (a1 as i32) < 0 { return Err(EINVAL); }
            let tid = if a1 as u32 == 0 { sched::current_tid() } else { a1 as u32 as u64 };
            match sched::live_thread_owner(tid) { None => return Err(-3), Some(pid) if pid != p.pid => return Err(EPERM), _ => {} }
            // Linux raw getpriority returns 20 minus nice; libc converts it.
            if n == 140 { Ok(20) } else if a2 as i32 == 0 { Ok(0) } else { Err(ENOSYS) }
        }
        146 | 147 => { // sched_get_priority_max/min for SCHED_OTHER(0), SCHED_FIFO(1), SCHED_RR(2)
            match a0 {
                0 => Ok(0),
                1 | 2 => Ok(if n == 146 { 99 } else { 1 }),
                _ => Err(EINVAL),
            }
        }
        142 | 144 => { // sched_setparam / sched_setscheduler
            if (a0 as i32) < 0 { return Err(EINVAL); }
            let tid = if a0 as u32 == 0 { sched::current_tid() } else { a0 as u32 as u64 };
            match sched::live_thread_owner(tid) { None => return Err(-3), Some(pid) if pid != p.pid => return Err(EPERM), _ => {} }
            let (kind, ptr) = if n == 144 { (a1, a2) } else { (0, a1) };
            if ptr == 0 { return Err(EFAULT); }
            let prio = p.space.lock().read_u32(ptr).ok_or(EFAULT)?;
            let pol = match kind {
                0 if prio == 0 => hkos_kernel::sched_policy::SchedPolicy::Normal { prio: sched::PRIO_NORMAL },
                1 if (1..=99).contains(&prio) => { if p.uid != 0 { return Err(EPERM); } hkos_kernel::sched_policy::SchedPolicy::RtFifo { level: prio as u8 } }
                2 if (1..=99).contains(&prio) => { if p.uid != 0 { return Err(EPERM); } hkos_kernel::sched_policy::SchedPolicy::RtRr { level: prio as u8 } }
                _ => return Err(EINVAL),
            };
            sched::set_sched_policy(tid, pol)?;
            Ok(0)
        }
        143 | 145 | 315 => { // sched_getparam / sched_getscheduler / sched_getattr
            if n == 315 && (a1 == 0 || a3 as u32 != 0 || !(48..=4096).contains(&(a2 as u32))) {
                return Err(EINVAL);
            }
            if (a0 as i32) < 0 { return Err(EINVAL); }
            let tid = if a0 as u32 == 0 { sched::current_tid() } else { a0 as u32 as u64 };
            match sched::live_thread_owner(tid) { None => return Err(-3), Some(pid) if pid != p.pid => return Err(EPERM), _ => {} }
            let pol = sched::get_sched_policy(tid).ok_or(-3i64)?;
            let (kind, param): (u64, i32) = match pol {
                hkos_kernel::sched_policy::SchedPolicy::Normal { .. } => (0, 0),
                hkos_kernel::sched_policy::SchedPolicy::RtFifo { level } => (1, level as i32),
                hkos_kernel::sched_policy::SchedPolicy::RtRr { level } => (2, level as i32),
                hkos_kernel::sched_policy::SchedPolicy::RtDeadline { .. } => (6, 0),
            };
            if n == 315 {
                let times = match pol {
                    hkos_kernel::sched_policy::SchedPolicy::RtDeadline { runtime_ns, deadline_ns, period_ns } =>
                        [runtime_ns, deadline_ns, period_ns],
                    _ => [0;3],
                };
                let (attr,len) = abi::sched_attr(a2 as u32,kind as u32,param as u32,times).ok_or(EINVAL)?;
                copy_out(&p,a1,&attr[..len])?;
                return Ok(0);
            }
            if n == 143 { if a1 == 0 { return Err(EFAULT); } copy_out(&p, a1, &param.to_le_bytes())?; Ok(0) } else { Ok(kind) }
        }
        204 => { // sched_getaffinity: per-process/thread CPU affinity mask bounded by online CPUs.
            if (a0 as i32) < 0 { return Err(EINVAL); }
            let tid = if a0 as u32 == 0 { sched::current_tid() } else { a0 as u32 as u64 };
            match sched::live_thread_owner(tid) { None => return Err(-3), Some(pid) if pid != p.pid => return Err(EPERM), _ => {} }
            let compat = with(&p, |s| s.compat32);
            let align = if compat { 4 } else { 8 };
            if a1 < align || a1 % align != 0 { return Err(EINVAL); }
            if a2 == 0 { return Err(EFAULT); }
            let online = online_cpu_mask();
            let proc_mask = with(&p, |s| affinity_get_mask(s.cpu_affinity, online));
            let mask = sched::get_affinity(tid).ok_or(-3i64)? & proc_mask;
            let mask = if mask == 0 { proc_mask } else { mask };
            let out_len = if compat && a1 == 4 { 4 } else { 8 };
            copy_out(&p, a2, &mask.to_le_bytes()[..out_len])?;
            Ok(out_len as u64)
        }
        203 => { // sched_setaffinity: per-process/thread CPU affinity mask bounded by online CPUs.
            if (a0 as i32) < 0 { return Err(EINVAL); }
            let tid = if a0 as u32 == 0 { sched::current_tid() } else { a0 as u32 as u64 };
            match sched::live_thread_owner(tid) { None => return Err(-3), Some(pid) if pid != p.pid => return Err(EPERM), _ => {} }
            if a1 == 0 { return Err(EINVAL); }
            if a2 == 0 { return Err(EFAULT); }
            let bytes = copy_in(&p, a2, a1.min(8))?;
            let mut raw = [0u8; 8];
            raw[..bytes.len()].copy_from_slice(&bytes);
            let requested = u64::from_le_bytes(raw);
            let online = online_cpu_mask();
            let bounded = with(&p, |s| affinity_set_mask(&mut s.cpu_affinity, requested, online))?;
            sched::set_affinity(tid, bounded)?;
            Ok(0)
        }
        148 => { // sched_rr_get_interval: report the normal scheduler quantum.
            if (a0 as i32) < 0 { return Err(EINVAL); }
            let tid = if a0 as u32 == 0 { sched::current_tid() } else { a0 as u32 as u64 };
            match sched::live_thread_owner(tid) { None => return Err(-3), Some(pid) if pid != p.pid => return Err(EPERM), _ => {} }
            if a1 == 0 { return Err(EFAULT); }
            let ns = sched::normal_quantum_ns();
            let mut ts = [0u8; 16];
            ts[..8].copy_from_slice(&(ns / 1_000_000_000).to_le_bytes());
            ts[8..].copy_from_slice(&(ns % 1_000_000_000).to_le_bytes());
            copy_out(&p, a1, &ts)?; Ok(0)
        }
        309 => { // getcpu: snapshot CPU and NUMA node from the same CPU index.
            let cpu = crate::arch::percpu::index();
            let node = crate::arch::percpu::get(cpu).map(|c| crate::acpi::node_of_apic(c.apic_id)).unwrap_or(0);
            if a0 != 0 { copy_out(&p, a0, &(cpu as u32).to_le_bytes())?; }
            if a1 != 0 { copy_out(&p, a1, &node.to_le_bytes())?; }
            Ok(0)
        }
        217 => getdents(&p, a0 as u32 as u64, a1, a2 as u32 as u64),
        218 => { let t = sched::current_tid(); with(&p, |s| { s.clear_tids.retain(|e| e.0 != t); if a0 != 0 { s.clear_tids.push((t, a0)); } }); Ok(t) }
        273 => set_robust_list_impl(&p, a0, a1, false),
        274 => get_robust_list_impl(&p, a0, a1, a2, false),
        318 => { // getrandom (same entropy policy as native GETRANDOM)
            let fl = a2 as u32;
            if fl & !7 != 0 || (fl & 6 == 6) { return Err(EINVAL); }
            if a1 == 0 { return Ok(0); }
            if !crate::random::try_recover() { return Err(EAGAIN); }
            let mut b = vec![0u8; a1.min(4096) as usize]; crate::random::fill(&mut b).map_err(|_| EAGAIN)?; copy_out(&p, a0, &b)?; Ok(b.len() as u64)
        }
        324 => { // membarrier(cmd, flags, cpu_id)
            with(&p, |s| membarrier_exec(&mut s.membarrier_registered, a0 as u32, a1 as u32))
        }
        334 => Err(ENOSYS), // rseq: glibc continues without it
        221 => fadvise64_impl(&p, a0, a1, a2, a3), // fadvise64(fd, offset, len, advice)
        92 | 94 => { // chown / lchown
            let path = if n == 92 { path_at(&p, AT_FDCWD as u64, a0)? } else { path_at_nofollow(&p, AT_FDCWD as u64, a0)? };
            let node = lookup_node(&p, &path)?;
            chown_node(&p, &node, a1 as u32, a2 as u32)
        }
        93 => { // fchown
            let h = p.handles.lock().get(a0 as u32 as u64, 0).map_err(|_| EBADF)?;
            let Object::File(ref file) = h.obj else { return Err(EINVAL); };
            chown_node(&p, &file.node, a1 as u32, a2 as u32)
        }
        260 => { // fchownat
            if a4 & !AT_SYMLINK_NOFOLLOW != 0 { return Err(EINVAL); }
            let path = if a4 & AT_SYMLINK_NOFOLLOW != 0 { path_at_nofollow(&p, a0, a1)? } else { path_at(&p, a0, a1)? };
            let node = lookup_node(&p, &path)?;
            chown_node(&p, &node, a2 as u32, a3 as u32)
        }
        98 => getrusage_impl(&p, a0 as i32, a1, false), // getrusage(who, usage) - 144B x86_64
        275 => splice_impl(&p, a0, a1, a2, a3, a4, a5 as u32), // splice(fd_in, off_in, fd_out, off_out, len, flags)
        100 => { // times(buf)
            if a0 != 0 { copy_out(&p, a0, &[0u8; 32])?; }
            Ok(crate::time::uptime_ms() / 10)
        }
        149 | 150 => { // mlock / munlock
            if a1 == 0 {
                if a0 != 0 && !vmm::in_user(a0) { return Err(ENOMEM); }
                return Ok(0);
            }
            let start = a0 & !4095;
            let end = a0.checked_add(a1).and_then(|v| v.checked_add(4095)).map(|v| v & !4095).ok_or(EINVAL)?;
            if !crate::mm::is_user_range(start, end - start) { return Err(ENOMEM); }
            p.space.lock().lock_range(start,end-start,n == 149,false)?;
            Ok(0)
        }
        151 => { // mlockall(flags): MCL_CURRENT 1, MCL_FUTURE 2, MCL_ONFAULT 4
            if a0 == 0 || a0 & !(1 | 2 | 4) != 0 || (a0 & 4 != 0 && a0 & (1 | 2) == 0) { return Err(EINVAL); }
            Err(-38) // Future mappings and on-fault locking are not implemented.
        }
        152 => { p.space.lock().unlock_all(); Ok(0) }
        162 => persist_sync(), // sync
        188 => { // setxattr(path, name, value, size, flags)
            let node = xattr_node_path(&p, a0, true)?;
            setxattr_impl(&p, &node, a1, a2, a3, a4 as u32)
        }
        189 => { // lsetxattr(path, name, value, size, flags)
            let node = xattr_node_path(&p, a0, false)?;
            setxattr_impl(&p, &node, a1, a2, a3, a4 as u32)
        }
        190 => { // fsetxattr(fd, name, value, size, flags)
            let node = xattr_node_fd(&p, a0)?;
            setxattr_impl(&p, &node, a1, a2, a3, a4 as u32)
        }
        191 => { // getxattr(path, name, value, size)
            let node = xattr_node_path(&p, a0, true)?;
            getxattr_impl(&p, &node, a1, a2, a3)
        }
        192 => { // lgetxattr(path, name, value, size)
            let node = xattr_node_path(&p, a0, false)?;
            getxattr_impl(&p, &node, a1, a2, a3)
        }
        193 => { // fgetxattr(fd, name, value, size)
            let node = xattr_node_fd(&p, a0)?;
            getxattr_impl(&p, &node, a1, a2, a3)
        }
        194 => { // listxattr(path, list, size)
            let node = xattr_node_path(&p, a0, true)?;
            listxattr_impl(&p, &node, a1, a2)
        }
        195 => { // llistxattr(path, list, size)
            let node = xattr_node_path(&p, a0, false)?;
            listxattr_impl(&p, &node, a1, a2)
        }
        196 => { // flistxattr(fd, list, size)
            let node = xattr_node_fd(&p, a0)?;
            listxattr_impl(&p, &node, a1, a2)
        }
        197 => { // removexattr(path, name)
            let node = xattr_node_path(&p, a0, true)?;
            removexattr_impl(&p, &node, a1)
        }
        198 => { // lremovexattr(path, name)
            let node = xattr_node_path(&p, a0, false)?;
            removexattr_impl(&p, &node, a1)
        }
        199 => { // fremovexattr(fd, name)
            let node = xattr_node_fd(&p, a0)?;
            removexattr_impl(&p, &node, a1)
        }
        235 => { // utimes(filename, times)
            let path = path_at(&p, AT_FDCWD as u64, a0)?;
            let node = lookup_node(&p, &path)?;
            let ts = if a1 != 0 {
                let b = copy_in(&p, a1, 32)?;
                let us0 = i64::from_le_bytes(b[8..16].try_into().unwrap());
                let us1 = i64::from_le_bytes(b[24..32].try_into().unwrap());
                if !(0..1_000_000).contains(&us0) || !(0..1_000_000).contains(&us1) { return Err(EINVAL); }
                i64::from_le_bytes(b[16..24].try_into().unwrap()).max(0) as u64
            } else {
                crate::drivers::rtc::unix_now().unwrap_or(0)
            };
            if node.readonly { return Err(EPERM); }
            if p.uid != 0 && p.uid != node.uid { return Err(EPERM); }
            node.set_mtime(ts);
            fs::DIRTY.fetch_add(1, Ordering::Relaxed);
            Ok(0)
        }
        285 => fallocate_impl(&p, a0, a1, a2, a3), // fallocate(fd, mode, offset, len)
        295 | 296 => { // preadv / pwritev
            if a2 > 1024 || a3 > i64::MAX as u64 { return Err(EINVAL); }
            let right = if n == 296 { RIGHT_WRITE } else { RIGHT_READ };
            let h = p.handles.lock().get(a0 as u32 as u64, right).map_err(|_| EBADF)?;
            let Object::File(file) = h.obj else { return Err(ESPIPE) };
            if n == 296 && !file.writable { return Err(EBADF); }
            if a2 == 0 { return Ok(0); }
            let iov = copy_in(&p, a1, a2 * 16)?;
            let mut total = 0u64;
            let mut off = a3;
            for i in 0..a2 as usize {
                let base = u64::from_le_bytes(iov[i * 16..i * 16 + 8].try_into().unwrap());
                let len = u64::from_le_bytes(iov[i * 16 + 8..i * 16 + 16].try_into().unwrap()).min(MAX_IO);
                if len == 0 { continue; }
                let result = if n == 296 {
                    if off.checked_add(len).is_none_or(|v| v > (1u64 << 34)) { Err(-27i64) } else {
                        copy_in(&p, base, len).and_then(|d| {
                            let positional = OpenFile { node: file.node.clone(), pos: crate::sync::SpinLock::new(off as usize), writable: true, path: file.path.clone(), caller_uid: file.caller_uid };
                            positional.write(&d).map(|w| w as u64).map_err(|e| e.errno())
                        })
                    }
                } else {
                    pread(&file, off, len as usize).and_then(|d| { copy_out(&p, base, &d)?; Ok(d.len() as u64) })
                };
                match result {
                    Ok(done) => { total += done; off = off.saturating_add(done); if done < len { break; } }
                    Err(e) => { if total == 0 { return Err(e); } break; }
                }
            }
            Ok(total)
        }
        99 => { // sysinfo
            let st = crate::mm::frame::stats(); let mut b = [0u8; 112];
            b[..8].copy_from_slice(&(crate::time::uptime_ms() / 1000).to_le_bytes());
            // x86-64 Linux struct sysinfo: procs at 80, totalhigh at 88,
            // freehigh at 96, mem_unit at 104. procs counts tasks, not processes.
            b[32..40].copy_from_slice(&(st.total as u64 * 4096).to_le_bytes()); b[40..48].copy_from_slice(&(st.free as u64 * 4096).to_le_bytes());
            b[80..82].copy_from_slice(&(sched::user_task_count().min(65535) as u16).to_le_bytes()); b[104..108].copy_from_slice(&1u32.to_le_bytes());
            copy_out(&p, a0, &b)?; Ok(0)
        }
        137 | 138 => { // statfs / fstatfs: report measured native or foreign allocation
            let path = if n == 137 { let path = path_at(&p, AT_FDCWD as u64, a0)?; fs::stat_as(&path, p.uid, p.gid).map_err(|e| e.errno())?; path } else { let h = p.handles.lock().get(a0 as u32 as u64, 0).map_err(|_| EBADF)?; let Object::File(f) = h.obj else { return Err(ENOSYS); }; f.path.clone() };
            let (total, free, avail, kind) = if path == "/drives" || path.starts_with("/drives/") || path == "/mnt" || path.starts_with("/mnt/") {
                let (total_bytes, _used_bytes, free_bytes) = crate::fs::foreign::volume_usage(&path).ok_or(ENOSYS)?;
                let total = total_bytes / 4096;
                let free = free_bytes / 4096;
                (total, free, free, 0x4d44u64)
            } else if let Some((used, total)) = crate::fs::persist::usage() {
                let free = total.saturating_sub(used);
                (total, free, free.min(fs::quota_available(p.uid) / 4096), 0x484b_4653u64)
            } else if !crate::fs::persist::mounted() {
                // Live namespace is RAM-backed. Report conservative writable capacity,
                // respecting the allocation guard rather than claiming all RAM is free.
                let st = crate::mm::frame::stats();
                let total = (st.total as u64).saturating_sub(32768) / 2;
                let free = ((st.free as u64).saturating_sub(32768) / 2).min(total);
                (total, free, free.min(fs::quota_available(p.uid) / 4096), 0x0102_1994u64)
            } else { return Err(EAGAIN); };
            let mut b = [0u8; 120]; b[..8].copy_from_slice(&kind.to_le_bytes()); b[8..16].copy_from_slice(&4096u64.to_le_bytes());
            b[16..24].copy_from_slice(&total.to_le_bytes()); b[24..32].copy_from_slice(&free.to_le_bytes()); b[32..40].copy_from_slice(&avail.to_le_bytes());
            b[64..72].copy_from_slice(&255u64.to_le_bytes()); b[72..80].copy_from_slice(&4096u64.to_le_bytes()); copy_out(&p, a1, &b)?; Ok(0)
        }
        62 | 200 | 234 => { // kill / tkill / tgkill (thread targets are delivered to their process)
            let (target, sig) = match n {
                62 => (a0 as i32 as i64, a1),
                200 | 234 => {
                    let tid = if n == 200 { a0 as i32 } else { a1 as i32 };
                    if tid <= 0 || (n == 234 && a0 as i32 <= 0) { return Err(EINVAL); }
                    let owner = sched::live_thread_owner(tid as u64).ok_or(-3i64)?;
                    if n == 234 && owner != a0 as i32 as u64 { return Err(-3); }
                    let sig = if n == 200 { a1 } else { a2 };
                    if sig > 64 { return Err(EINVAL); }
                    if owner != p.pid { process::authorize_control(&p, owner)?; }
                    if sig == 0 { return Ok(0); }
                    // Do not deliver a thread-directed signal to an arbitrary sibling.
                    if tid as u64 != sched::current_tid() || sched::other_threads_alive(owner, tid as u64) != 0 { return Err(ENOSYS); }
                    (owner as i64, sig)
                }
                _ => unreachable!(),
            };
            if sig > 64 { return Err(EINVAL); }
            let info = (if n == 62 { 0 } else { -6 }, p.pid as u32, p.uid, 0); // SI_USER / SI_TKILL
            if n == 62 && target <= 0 { // process group (0 = mine, -g) or every process I may signal (-1)
                let group = match target { 0 => Some(pgid_of(&p)), -1 => None, g => Some(g.unsigned_abs()) };
                let members: Vec<Arc<Process>> = linux_procs().into_iter().filter(|q| match group { Some(g) => pgid_of(q) == g, None => q.pid != p.pid && q.pid > 1 }).collect();
                if members.is_empty() { return Err(-3); }
                let mut any = false;
                for q in members { if process::authorize_control(&p, q.pid).is_ok() || q.pid == p.pid { any = true; if sig != 0 { let _ = send_signal(q.pid, sig as u32, info); } } }
                return if any { Ok(0) } else { Err(EPERM) };
            }
            let target = target.unsigned_abs();
            if target != p.pid { process::authorize_control(&p, target)?; }
            if sig == 0 { return Ok(0); }
            send_signal(target, sig as u32, info)
        }
        127 => { if a1 != 8 { return Err(EINVAL); } copy_out(&p, a0, &abi::mask_from_native(sched::pending_signals()).to_le_bytes())?; Ok(0) } // rt_sigpending
        129 | 297 => { // rt_sigqueueinfo(tgid, sig, info) / rt_tgsigqueueinfo(tgid, tid, sig, info)
            let (target, sig, info) = if n == 129 { (a0, a1, a2) } else { (a0, a2, a3) };
            if sig == 0 || sig > 64 { return Err(EINVAL); }
            if n == 297 {
                if a0 as i32 <= 0 || a1 as i32 <= 0 { return Err(EINVAL); }
                let owner = sched::live_thread_owner(a1 as i32 as u64).ok_or(-3i64)?;
                if owner != a0 { return Err(-3); }
                if owner != p.pid { process::authorize_control(&p, owner)?; }
                // Until siginfo is thread-local, never redirect a queued signal to a sibling.
                if a1 != sched::current_tid() || sched::other_threads_alive(owner, a1) != 0 { return Err(ENOSYS); }
            }
            let b = copy_in(&p, info, abi::SIGINFO_SIZE as u64)?;
            let code = i32::from_le_bytes(b[8..12].try_into().unwrap());
            // Like Linux: only the kernel may claim SI_USER/SI_KERNEL codes for another process.
            if target != p.pid && (code >= 0 || code == -6) { return Err(EPERM); }
            if target != p.pid { process::authorize_control(&p, target)?; }
            send_signal(target, sig as u32, (code, p.pid as u32, p.uid, u64::from_le_bytes(b[24..32].try_into().unwrap())))
        }
        128 => { // rt_sigtimedwait(set, info, timeout, sigsetsize)
            if a3 != 8 { return Err(EINVAL); }
            let set = abi::mask_to_native(u64::from_le_bytes(copy_in(&p, a0, 8)?[..8].try_into().unwrap())) & !(1u128 << 9) & !(1u128 << 19);
            let deadline = if a2 != 0 { Some(crate::time::uptime_ms().checked_add(timespec_ms(&p, a2)?).ok_or(EINVAL)?) } else { None };
            loop {
                if let Some(sig) = sched::take_signal_in(set) {
                    let si = take_siginfo(&p, sig);
                    if a1 != 0 { copy_out(&p, a1, &si)?; }
                    return Ok(sig as u64);
                }
                if deadline.is_some_and(|d| crate::time::uptime_ms() >= d) { return Err(EAGAIN); }
                if interrupted() { return Err(EINTR); }
                sched::sleep_ms(5);
            }
        }
        25 => mremap_impl(&p, a0, a1, a2, a3, a4), // mremap(old_address, old_size, new_size, flags, new_address)
        36 => { // getitimer(which, curr_value)
            let which = a0 as i32;
            if !(0..=2).contains(&which) { return Err(EINVAL); }
            if a1 == 0 { return Err(EFAULT); }
            let now = crate::time::uptime_ms();
            let (int_ms, rem_ms) = with(&p, |s| itimer_get(&s.itimers, which as usize, now));
            copy_out(&p, a1, &encode_itimerval(int_ms, rem_ms))?;
            Ok(0)
        }
        37 => { // alarm(seconds)
            let secs = a0 as u32 as u64;
            let now = crate::time::uptime_ms();
            let (_, old_rem_ms) = with(&p, |s| itimer_set(&mut s.itimers, 0, now, 0, secs.saturating_mul(1000)));
            if secs > 0 { start_jobctl(); }
            Ok((old_rem_ms + 999) / 1000)
        }
        38 => { // setitimer(which, new_value, old_value)
            let which = a0 as i32;
            if !(0..=2).contains(&which) { return Err(EINVAL); }
            let b = copy_in(&p, a1, 32)?;
            let (int_ms, val_ms) = parse_itimerval(&b)?;
            let now = crate::time::uptime_ms();
            let (old_int, old_rem) = with(&p, |s| itimer_set(&mut s.itimers, which as usize, now, int_ms, val_ms));
            if val_ms > 0 { start_jobctl(); }
            if a2 != 0 { copy_out(&p, a2, &encode_itimerval(old_int, old_rem))?; }
            Ok(0)
        }
        122 => Ok(p.uid as u64), // setfsuid: immutable identity, returns previous fsuid
        123 => Ok(p.gid as u64), // setfsgid: immutable identity, returns previous fsgid
        125 => { // capget(hdrp, datap)
            let hdr = copy_in(&p, a0, 8)?;
            let version = u32::from_le_bytes(hdr[0..4].try_into().unwrap());
            let pid = i32::from_le_bytes(hdr[4..8].try_into().unwrap());
            if cap_version_words(version).is_none() {
                copy_out(&p, a0, &LINUX_CAPABILITY_VERSION_3.to_le_bytes())?;
                return Err(EINVAL);
            }
            if a1 == 0 { return Ok(0); }
            if pid < 0 { return Err(EINVAL); }
            let target_uid = if pid == 0 || pid as u64 == p.pid {
                p.uid
            } else {
                linux_procs().into_iter().find(|q| q.pid == pid as u64).ok_or(-3i64)?.uid
            };
            let bset = with(&p, |s| s.cap_bset);
            let (len, out) = capget_encode(version, target_uid, bset)?;
            copy_out(&p, a1, &out[..len])?;
            Ok(0)
        }
        126 => { // capset(hdrp, datap)
            let hdr = copy_in(&p, a0, 8)?;
            let version = u32::from_le_bytes(hdr[0..4].try_into().unwrap());
            let pid = i32::from_le_bytes(hdr[4..8].try_into().unwrap());
            let Some(words) = cap_version_words(version) else {
                copy_out(&p, a0, &LINUX_CAPABILITY_VERSION_3.to_le_bytes())?;
                return Err(EINVAL);
            };
            if pid != 0 && pid as u64 != p.pid { return Err(EPERM); }
            let data = copy_in(&p, a1, (words * 12) as u64)?;
            let bset = with(&p, |s| s.cap_bset);
            capset_validate(version, p.uid == 0, bset, &data)?;
            Ok(0)
        }
        135 => Ok(with(&p, |s| personality_update(&mut s.personality, a0))), // personality(persona)
        170 | 171 => { // sethostname / setdomainname
            if p.uid != 0 { return Err(EPERM); }
            if (a1 as i64) < 0 || a1 > 64 { return Err(EINVAL); }
            let data = copy_in(&p, a0, a1)?;
            let mut buf = [0u8; 64];
            buf[..data.len()].copy_from_slice(&data);
            if n == 170 { *HOSTNAME.lock() = (buf, data.len()); } else { *DOMAINNAME.lock() = (buf, data.len()); }
            Ok(0)
        }
        187 => { // readahead(fd, offset, count)
            if (a1 as i64) < 0 { return Err(EINVAL); }
            let h = p.handles.lock().get(a0 as u32 as u64, RIGHT_READ).map_err(|_| EBADF)?;
            let Object::File(f) = h.obj else { return Err(EINVAL); };
            if f.node.is_dir() { return Err(EINVAL); }
            Ok(0)
        }
        306 => { // syncfs(fd)
            let _h = p.handles.lock().get(a0 as u32 as u64, 0).map_err(|_| EBADF)?;
            persist_sync()
        }
        253 | 294 => { // inotify_init() / inotify_init1(flags): IN_NONBLOCK 0x800, IN_CLOEXEC 0x80000
            let fl = if n == 294 { a0 } else { 0 };
            if fl & !(0x800 | 0x80000) != 0 { return Err(EINVAL); }
            let ino = Inotify::new(fl & 0x800 != 0);
            let fd = p.handles.lock().insert(process::Handle { obj: Object::Special(ino), rights: RIGHT_READ | process::RIGHT_DUP | process::RIGHT_TRANSFER })?;
            with(&p, |s| s.cloexec(fd, fl & 0x80000 != 0));
            Ok(fd)
        }
        254 => { // inotify_add_watch(fd, pathname, mask)
            let ino = inotify_of(&p, a0)?;
            let mask = a2 as u32;
            const IN_ALL_EVENTS: u32 = 0x0000_0fff;
            const IN_ONLYDIR: u32 = 0x0100_0000;
            const IN_DONT_FOLLOW: u32 = 0x0200_0000;
            const IN_MASK_CREATE: u32 = 0x1000_0000;
            const IN_MASK_ADD: u32 = 0x2000_0000;
            if mask & IN_ALL_EVENTS == 0 { return Err(EINVAL); }
            if mask & (IN_MASK_CREATE | IN_MASK_ADD) == (IN_MASK_CREATE | IN_MASK_ADD) { return Err(EINVAL); }
            let path = if mask & IN_DONT_FOLLOW != 0 { path_at_nofollow(&p, AT_FDCWD as u64, a1)? } else { path_at(&p, AT_FDCWD as u64, a1)? };
            let node = lookup_node(&p, &path)?;
            if mask & IN_ONLYDIR != 0 && !node.is_dir() { return Err(ENOTDIR); }
            ino.as_any().downcast_ref::<Inotify>().ok_or(EINVAL)?.add_watch(path, mask)
        }
        255 => { // inotify_rm_watch(fd, wd)
            let ino = inotify_of(&p, a0)?;
            ino.as_any().downcast_ref::<Inotify>().ok_or(EINVAL)?.rm_watch(a1 as i32)
        }
        282 | 289 => { // signalfd(fd, mask*, sizemask) / signalfd4(fd, mask*, sizemask, flags): SFD_NONBLOCK 0x800, SFD_CLOEXEC 0x80000
            if a2 != 8 { return Err(EINVAL); }
            let fl = if n == 289 { a3 } else { 0 };
            if fl & !(0x800 | 0x80000) != 0 { return Err(EINVAL); }
            let mask = abi::mask_to_native(u64::from_le_bytes(copy_in(&p, a1, 8)?[..8].try_into().unwrap()));
            if a0 as i32 == -1 {
                let sfd = crate::linux_tty::SignalFd::new(mask, fl & 0x800 != 0);
                let fd = p.handles.lock().insert(process::Handle { obj: Object::Special(sfd), rights: RIGHT_READ | process::RIGHT_DUP | process::RIGHT_TRANSFER })?;
                with(&p, |s| s.cloexec(fd, fl & 0x80000 != 0));
                Ok(fd)
            } else {
                let fd = a0 as u32 as u64;
                let s = signalfd_of(&p, fd)?;
                s.as_any().downcast_ref::<crate::linux_tty::SignalFd>().ok_or(EINVAL)?.set_mask(mask);
                Ok(fd)
            }
        }
        283 => { // timerfd_create(clockid, flags): TFD_NONBLOCK 0x800, TFD_CLOEXEC 0x80000
            let clk = a0 as i32;
            if !matches!(clk, 0 | 1 | 7) || a1 & !(0x800 | 0x80000) != 0 { return Err(EINVAL); }
            let tfd = crate::linux_tty::TimerFd::new(clk, a1 & 0x800 != 0);
            let fd = p.handles.lock().insert(process::Handle { obj: Object::Special(tfd), rights: RIGHT_READ | process::RIGHT_DUP | process::RIGHT_TRANSFER })?;
            with(&p, |s| s.cloexec(fd, a1 & 0x80000 != 0));
            Ok(fd)
        }
        286 => { // timerfd_settime(fd, flags, new_value*, old_value*)
            if a1 & !(1 | 2) != 0 { return Err(EINVAL); }
            let t = timerfd_of(&p, a0 as u32 as u64)?;
            let b = copy_in(&p, a2, 32)?;
            let int_ns = parse_timespec_ns(&b[0..16])?;
            let val_ns = parse_timespec_ns(&b[16..32])?;
            let (old_rem, old_int) = t.as_any().downcast_ref::<crate::linux_tty::TimerFd>().ok_or(EINVAL)?.settime(a1 & 1 != 0, val_ns, int_ns);
            if a3 != 0 { copy_out(&p, a3, &encode_itimerspec(old_int, old_rem))?; }
            Ok(0)
        }
        287 => { // timerfd_gettime(fd, curr_value*)
            let t = timerfd_of(&p, a0 as u32 as u64)?;
            let (rem, int) = t.as_any().downcast_ref::<crate::linux_tty::TimerFd>().ok_or(EINVAL)?.gettime();
            copy_out(&p, a1, &encode_itimerspec(int, rem))?;
            Ok(0)
        }
        284 | 290 => { // eventfd(initval) / eventfd2(initval, flags): EFD_SEMAPHORE 1, EFD_NONBLOCK 0x800, EFD_CLOEXEC 0x80000
            let fl = if n == 290 { a1 } else { 0 }; if fl & !(1 | 0x800 | 0x80000) != 0 { return Err(EINVAL); }
            let e = crate::linux_tty::EventFd::new(a0 & 0xffff_ffff, fl & 1 != 0, fl & 0x800 != 0);
            let fd = p.handles.lock().insert(process::Handle { obj: Object::Special(e), rights: RIGHT_READ | RIGHT_WRITE | process::RIGHT_DUP | process::RIGHT_TRANSFER })?;
            with(&p, |s| s.cloexec(fd, fl & 0x80000 != 0)); Ok(fd)
        }
        213 | 291 => { // epoll_create(size) / epoll_create1(flags)
            if (n == 213 && a0 as i32 <= 0) || (n == 291 && a0 & !0x80000 != 0) { return Err(EINVAL); }
            let fd = p.handles.lock().insert(process::Handle { obj: Object::Special(crate::linux_tty::Epoll::new()), rights: RIGHT_READ | RIGHT_WRITE | process::RIGHT_DUP | process::RIGHT_TRANSFER })?;
            with(&p, |s| s.cloexec(fd, n == 291 && a0 & 0x80000 != 0)); Ok(fd)
        }
        233 => { // epoll_ctl(epfd, op, fd, event*)
            let ep = epoll_of(&p, a0)?; if a2 == a0 { return Err(EINVAL); }
            let target = p.handles.lock().get(a2, 0).map_err(|_| EBADF)?;
            if matches!(target.obj, Object::File(_) | Object::Dev(_)) && a1 != 2 { return Err(-1); } // EPERM: regular files are always ready
            let (ev, data) = if a1 == 2 { (0, 0) } else { let b = copy_in(&p, a3, 12)?; (u32::from_le_bytes(b[..4].try_into().unwrap()), u64::from_le_bytes(b[4..12].try_into().unwrap())) };
            ep.as_any().downcast_ref::<crate::linux_tty::Epoll>().ok_or(EINVAL)?.ctl(a1, a2, ev, data)
        }
        232 | 281 | 441 => { // epoll_wait(epfd, events, max, ms) / epoll_pwait(+sigmask) / epoll_pwait2(timespec, sigmask)
            let ep = epoll_of(&p, a0 as u32 as u64)?; if a2 as i32 <= 0 || a2 > 4096 { return Err(EINVAL); }
            let timeout = if n == 441 { if a3 == 0 { None } else { Some(timespec_ms(&p, a3)?) } } else { let t = a3 as i32; if t < 0 { None } else { Some(t as u64) } };
            let mask = if n != 232 && a4 != 0 {
                if a5 != 8 { return Err(EINVAL); }
                Some(u64::from_le_bytes(copy_in(&p, a4, 8)?[..8].try_into().unwrap()))
            } else { None };
            let old = sched::current_sig_mask(); if let Some(m) = mask { sched::set_mask(abi::mask_to_native(m)); }
            let end = timeout.map(|t| crate::time::uptime_ms().saturating_add(t));
            let e = ep.as_any().downcast_ref::<crate::linux_tty::Epoll>().ok_or(EINVAL)?;
            let r = loop {
                let got = e.collect(&p, a2 as usize, true);
                if !got.is_empty() { break Ok(got); }
                if end.is_some_and(|x| crate::time::uptime_ms() >= x) { break Ok(Vec::new()); }
                if interrupted() { break Err(EINTR); }
                sched::sleep_ms(2);
            };
            if mask.is_some() && r.is_ok() { sched::set_mask(old); }
            let got = r?; let mut b = Vec::with_capacity(got.len() * 12);
            for (ev, d) in &got { b.extend_from_slice(&ev.to_le_bytes()); b.extend_from_slice(&d.to_le_bytes()); }
            copy_out(&p, a1, &b)?; Ok(got.len() as u64)
        }
        319 => { // memfd_create(name, flags): MFD_CLOEXEC 1, MFD_ALLOW_SEALING 2
            let flags = a1 as u32;
            if flags & !(1 | 2 | 4) != 0 { return Err(EINVAL); }
            let name = user_cstr(&p, a0)?; if name.len() > 249 { return Err(EINVAL); }
            let node = fs::anon_file();
            node.enable_sealing();
            if flags & 2 == 0 { let _ = node.add_seals(fs::F_SEAL_SEAL); }
            let file = Arc::new(fs::OpenFile { node, pos: crate::sync::SpinLock::new(0), writable: true, path: alloc::format!("/memfd:{} (deleted)", name), caller_uid: p.uid });
            let fd = p.handles.lock().insert(process::Handle { obj: Object::File(file), rights: RIGHT_READ | RIGHT_WRITE | process::RIGHT_DUP | process::RIGHT_TRANSFER })?;
            with(&p, |s| s.cloexec(fd, flags & 1 != 0)); Ok(fd)
        }
        424 => { // pidfd_send_signal(pidfd, sig, info, flags)
            if a3 != 0 || a1 > 64 { return Err(EINVAL); }
            let s = pidfd_of(&p, a0)?;
            let pfd = s.as_any().downcast_ref::<PidFd>().ok_or(EBADF)?;
            let Some(target) = pfd.target.upgrade() else { return Err(-3); };
            if target.pid != p.pid { process::authorize_control(&p, target.pid)?; }
            let info = if a2 != 0 {
                let b = copy_in(&p, a2, abi::SIGINFO_SIZE as u64)?;
                let code = i32::from_le_bytes(b[8..12].try_into().unwrap());
                if target.pid != p.pid && (code >= 0 || code == -6) { return Err(EPERM); }
                (code, p.pid as u32, p.uid, u64::from_le_bytes(b[24..32].try_into().unwrap()))
            } else {
                (0, p.pid as u32, p.uid, 0)
            };
            if a1 == 0 { return Ok(0); }
            send_signal(target.pid, a1 as u32, info)
        }
        434 => { // pidfd_open(pid, flags): PIDFD_NONBLOCK 0x800
            let pid = a0 as i32;
            if pid <= 0 || a1 & !0x800 != 0 { return Err(EINVAL); }
            let target = process::get(pid as u64).ok_or(-3i64)?;
            let pfd = PidFd::new(&target, a1 & 0x800 != 0);
            let fd = p.handles.lock().insert(process::Handle { obj: Object::Special(pfd), rights: RIGHT_READ | process::RIGHT_DUP | process::RIGHT_TRANSFER })?;
            with(&p, |s| s.cloexec(fd, true));
            Ok(fd)
        }
        438 => { // pidfd_getfd(pidfd, targetfd, flags)
            if a2 as u32 != 0 { return Err(EINVAL); }
            let s = pidfd_of(&p, a0 as u32 as u64)?;
            let pfd = s.as_any().downcast_ref::<PidFd>().ok_or(EBADF)?;
            let Some(target) = pfd.target.upgrade() else { return Err(-3); };
            if target.pid != p.pid { process::authorize_control(&p, target.pid)?; }
            let h = target.handles.lock().get(a1 as u32 as u64, RIGHT_TRANSFER)?;
            let fd = p.handles.lock().insert(h)?;
            with(&p, |s| s.cloexec(fd, true));
            Ok(fd)
        }
        _ => unsupported(&p, n),
    }
}
fn epoll_of(p: &Process, fd: u64) -> Result<Arc<dyn crate::linux_tty::Special>, i64> {
    match p.handles.lock().get(fd, 0).map_err(|_| EBADF)?.obj { Object::Special(s) if s.as_any().is::<crate::linux_tty::Epoll>() => Ok(s), _ => Err(EINVAL) }
}
fn timerfd_of(p: &Process, fd: u64) -> Result<Arc<dyn crate::linux_tty::Special>, i64> {
    match p.handles.lock().get(fd, 0).map_err(|_| EBADF)?.obj { Object::Special(s) if s.as_any().is::<crate::linux_tty::TimerFd>() => Ok(s), _ => Err(EINVAL) }
}
fn signalfd_of(p: &Process, fd: u64) -> Result<Arc<dyn crate::linux_tty::Special>, i64> {
    match p.handles.lock().get(fd, 0).map_err(|_| EBADF)?.obj { Object::Special(s) if s.as_any().is::<crate::linux_tty::SignalFd>() => Ok(s), _ => Err(EINVAL) }
}
fn inotify_of(p: &Process, fd: u64) -> Result<Arc<dyn crate::linux_tty::Special>, i64> {
    match p.handles.lock().get(fd, 0).map_err(|_| EBADF)?.obj { Object::Special(s) if s.as_any().is::<Inotify>() => Ok(s), _ => Err(EINVAL) }
}
fn pidfd_of(p: &Process, fd: u64) -> Result<Arc<dyn crate::linux_tty::Special>, i64> {
    match p.handles.lock().get(fd, 0).map_err(|_| EBADF)?.obj { Object::Special(s) if s.as_any().is::<PidFd>() => Ok(s), _ => Err(EBADF) }
}
const MEMBARRIER_CMD_QUERY: u32 = 0;
const MEMBARRIER_CMD_GLOBAL: u32 = 1 << 0;
const MEMBARRIER_CMD_GLOBAL_EXPEDITED: u32 = 1 << 1;
const MEMBARRIER_CMD_REGISTER_GLOBAL_EXPEDITED: u32 = 1 << 2;
const MEMBARRIER_CMD_PRIVATE_EXPEDITED: u32 = 1 << 3;
const MEMBARRIER_CMD_REGISTER_PRIVATE_EXPEDITED: u32 = 1 << 4;
const MEMBARRIER_CMD_PRIVATE_EXPEDITED_SYNC_CORE: u32 = 1 << 5;
const MEMBARRIER_CMD_REGISTER_PRIVATE_EXPEDITED_SYNC_CORE: u32 = 1 << 6;
const MEMBARRIER_SUPPORTED_MASK: u32 = MEMBARRIER_CMD_GLOBAL
    | MEMBARRIER_CMD_GLOBAL_EXPEDITED
    | MEMBARRIER_CMD_REGISTER_GLOBAL_EXPEDITED
    | MEMBARRIER_CMD_PRIVATE_EXPEDITED
    | MEMBARRIER_CMD_REGISTER_PRIVATE_EXPEDITED
    | MEMBARRIER_CMD_PRIVATE_EXPEDITED_SYNC_CORE
    | MEMBARRIER_CMD_REGISTER_PRIVATE_EXPEDITED_SYNC_CORE;

fn membarrier_exec(registered: &mut u32, cmd: u32, flags: u32) -> Result<u64, i64> {
    if flags != 0 { return Err(EINVAL); }
    match cmd {
        MEMBARRIER_CMD_QUERY => Ok(MEMBARRIER_SUPPORTED_MASK as u64),
        MEMBARRIER_CMD_GLOBAL | MEMBARRIER_CMD_GLOBAL_EXPEDITED | MEMBARRIER_CMD_REGISTER_GLOBAL_EXPEDITED => {
            core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
            Ok(0)
        }
        MEMBARRIER_CMD_REGISTER_PRIVATE_EXPEDITED => {
            *registered |= MEMBARRIER_CMD_PRIVATE_EXPEDITED;
            Ok(0)
        }
        MEMBARRIER_CMD_REGISTER_PRIVATE_EXPEDITED_SYNC_CORE => {
            *registered |= MEMBARRIER_CMD_PRIVATE_EXPEDITED_SYNC_CORE;
            Ok(0)
        }
        MEMBARRIER_CMD_PRIVATE_EXPEDITED | MEMBARRIER_CMD_PRIVATE_EXPEDITED_SYNC_CORE => {
            if *registered & cmd == 0 { return Err(EPERM); }
            core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
            Ok(0)
        }
        _ => Err(EINVAL),
    }
}
fn parse_timespec_ns(b: &[u8]) -> Result<u64, i64> {
    let sec = i64::from_le_bytes(b[0..8].try_into().unwrap());
    let nsec = i64::from_le_bytes(b[8..16].try_into().unwrap());
    if sec < 0 || !(0..1_000_000_000).contains(&nsec) { return Err(EINVAL); }
    Ok((sec as u64).saturating_mul(1_000_000_000).saturating_add(nsec as u64))
}
fn parse_timespec32_ns(b: &[u8]) -> Result<u64, i64> {
    let sec = i32::from_le_bytes(b[0..4].try_into().unwrap());
    let nsec = i32::from_le_bytes(b[4..8].try_into().unwrap());
    if sec < 0 || !(0..1_000_000_000).contains(&nsec) { return Err(EINVAL); }
    Ok((sec as u64).saturating_mul(1_000_000_000).saturating_add(nsec as u64))
}
fn encode_itimerspec(interval_ns: u64, value_ns: u64) -> [u8; 32] {
    let mut b = [0u8; 32];
    b[0..8].copy_from_slice(&(interval_ns / 1_000_000_000).to_le_bytes());
    b[8..16].copy_from_slice(&(interval_ns % 1_000_000_000).to_le_bytes());
    b[16..24].copy_from_slice(&(value_ns / 1_000_000_000).to_le_bytes());
    b[24..32].copy_from_slice(&(value_ns % 1_000_000_000).to_le_bytes());
    b
}
fn encode_itimerspec32(interval_ns: u64, value_ns: u64) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[0..4].copy_from_slice(&((interval_ns / 1_000_000_000) as u32).to_le_bytes());
    b[4..8].copy_from_slice(&((interval_ns % 1_000_000_000) as u32).to_le_bytes());
    b[8..12].copy_from_slice(&((value_ns / 1_000_000_000) as u32).to_le_bytes());
    b[12..16].copy_from_slice(&((value_ns % 1_000_000_000) as u32).to_le_bytes());
    b
}

struct InotifyWatch {
    wd: i32,
    watch_id: u64,
    path: String,
    mask: u32,
}

struct InotifyState {
    next_wd: i32,
    watches: Vec<InotifyWatch>,
    events: alloc::collections::VecDeque<Vec<u8>>,
}

/// Linux inotify instance (`anon_inode:inotify`) backed by `crate::fs::WATCH_BROKER` (`HKUX-05-15`).
pub struct Inotify {
    subscriber_id: u64,
    state: crate::sync::SpinLock<InotifyState>,
    nonblock: AtomicBool,
}

impl Drop for Inotify {
    fn drop(&mut self) {
        crate::fs::WATCH_BROKER.lock().remove_subscriber(self.subscriber_id);
    }
}

impl Inotify {
    pub fn new(nb: bool) -> Arc<Self> {
        Arc::new(Self {
            subscriber_id: crate::fs::alloc_watch_subscriber(),
            state: crate::sync::SpinLock::new(InotifyState {
                next_wd: 1,
                watches: Vec::new(),
                events: alloc::collections::VecDeque::new(),
            }),
            nonblock: AtomicBool::new(nb),
        })
    }

    pub fn add_watch(&self, path: String, mask: u32) -> Result<u64, i64> {
        const IN_MASK_CREATE: u32 = 0x1000_0000;
        const IN_MASK_ADD: u32 = 0x2000_0000;
        let clean_mask = mask & !(IN_MASK_CREATE | IN_MASK_ADD);
        let norm_path = hkos_kernel::fs_watch::normalize_path(&path);
        let existing = {
            let mut st = self.state.lock();
            if let Some(w) = st.watches.iter_mut().find(|w| w.path == norm_path) {
                if mask & IN_MASK_CREATE != 0 { return Err(EEXIST); }
                if mask & IN_MASK_ADD != 0 { w.mask |= clean_mask; } else { w.mask = clean_mask; }
                Some((w.wd, w.watch_id, w.mask))
            } else {
                None
            }
        };
        if let Some((wd, wid, updated_mask)) = existing {
            crate::fs::WATCH_BROKER.lock().update_watch_mask(wid, updated_mask);
            return Ok(wd as u64);
        }
        let wid = crate::fs::WATCH_BROKER
            .lock()
            .add_watch(hkos_kernel::fs_watch::WatchSpec {
                subscriber_id: self.subscriber_id,
                path: norm_path.clone(),
                recursive: false,
                inotify_mask: clean_mask,
                win32_filter: 0,
            })
            .map_err(|_| ENOMEM)?;
        let mut st = self.state.lock();
        let wd = st.next_wd;
        st.next_wd = st.next_wd.checked_add(1).ok_or(ENOMEM)?;
        st.watches.push(InotifyWatch { wd, watch_id: wid, path: norm_path, mask: clean_mask });
        Ok(wd as u64)
    }

    pub fn rm_watch(&self, wd: i32) -> Result<u64, i64> {
        const IN_IGNORED: u32 = 0x0000_8000;
        let removed_wid = {
            let mut st = self.state.lock();
            let Some(pos) = st.watches.iter().position(|w| w.wd == wd) else { return Err(EINVAL); };
            let wid = st.watches.swap_remove(pos).watch_id;
            let mut ev = vec![0u8; 16];
            ev[0..4].copy_from_slice(&wd.to_le_bytes());
            ev[4..8].copy_from_slice(&IN_IGNORED.to_le_bytes());
            if st.events.len() < hkos_kernel::fs_watch::MAX_EVENTS_PER_SUBSCRIBER {
                st.events.push_back(ev);
            }
            wid
        };
        crate::fs::WATCH_BROKER.lock().remove_watch(removed_wid);
        Ok(0)
    }

    fn drain_broker(&self) {
        let (evs, overflowed) = crate::fs::WATCH_BROKER
            .lock()
            .drain_subscriber(self.subscriber_id, hkos_kernel::fs_watch::MAX_EVENTS_PER_SUBSCRIBER);
        if evs.is_empty() && !overflowed { return; }
        let mut st = self.state.lock();
        for ev in evs {
            if st.events.len() >= hkos_kernel::fs_watch::MAX_EVENTS_PER_SUBSCRIBER { break; }
            if let Some(wd) = st.watches.iter().find(|w| w.watch_id == ev.watch_id).map(|w| w.wd) {
                let mask = ev.kind.to_inotify_mask(ev.is_dir);
                st.events.push_back(hkos_kernel::fs_watch::encode_inotify_event(
                    wd, mask, ev.cookie, &ev.name,
                ));
            }
        }
        if overflowed && st.events.len() < hkos_kernel::fs_watch::MAX_EVENTS_PER_SUBSCRIBER {
            st.events.push_back(hkos_kernel::fs_watch::encode_inotify_event(
                -1, hkos_kernel::fs_watch::IN_Q_OVERFLOW, 0, "",
            ));
        }
    }
}

impl crate::linux_tty::Special for Inotify {
    fn read(&self, _p: &Process, max: usize) -> Result<Vec<u8>, i64> {
        if max < 16 { return Err(EINVAL); }
        loop {
            self.drain_broker();
            {
                let mut st = self.state.lock();
                if let Some(front) = st.events.front() {
                    if front.len() > max { return Err(EINVAL); }
                    let mut out = Vec::new();
                    while let Some(ev) = st.events.front() {
                        if out.len() + ev.len() > max { break; }
                        out.extend_from_slice(&st.events.pop_front().unwrap());
                    }
                    return Ok(out);
                }
            }
            if self.nonblock.load(Ordering::Relaxed) { return Err(EAGAIN); }
            if interrupted() { return Err(EINTR); }
            sched::sleep_ms(5);
        }
    }
    fn write(&self, _p: &Process, _data: &[u8]) -> Result<u64, i64> { Err(EINVAL) }
    fn ready(&self, _p: &Process) -> (bool, bool, bool) {
        self.drain_broker();
        (!self.state.lock().events.is_empty(), false, false)
    }
    fn nonblock(&self) -> &AtomicBool { &self.nonblock }
    fn stat(&self) -> (u32, u64, u64) { (0o0600, 0, 0x494e_4f54) }
    fn name(&self) -> String { String::from("anon_inode:inotify") }
    fn ioctl(&self, p: &Process, req: u64, arg: u64) -> Result<u64, i64> {
        if req == 0x541B { // FIONREAD
            self.drain_broker();
            let bytes: usize = self.state.lock().events.iter().map(|e| e.len()).sum();
            copy_out(p, arg, &(bytes as i32).to_le_bytes())?;
            return Ok(0);
        }
        Err(ENOTTY)
    }
    fn as_any(&self) -> &dyn core::any::Any { self }
}

/// Linux process file descriptor (`anon_inode:[pidfd]`).
pub struct PidFd {
    target: alloc::sync::Weak<Process>,
    nonblock: AtomicBool,
}

impl PidFd {
    /// Create a new pidfd referencing `target`.
    pub fn new(target: &Arc<Process>, nb: bool) -> Arc<Self> {
        Arc::new(Self {
            target: Arc::downgrade(target),
            nonblock: AtomicBool::new(nb),
        })
    }

    fn has_exited(&self) -> bool {
        match self.target.upgrade() {
            Some(proc) => !matches!(*proc.state.lock(), process::PState::Running),
            None => true,
        }
    }
}

impl crate::linux_tty::Special for PidFd {
    fn read(&self, _p: &Process, _max: usize) -> Result<Vec<u8>, i64> { Err(EINVAL) }
    fn write(&self, _p: &Process, _data: &[u8]) -> Result<u64, i64> { Err(EINVAL) }
    fn ready(&self, _p: &Process) -> (bool, bool, bool) { (self.has_exited(), false, false) }
    fn nonblock(&self) -> &AtomicBool { &self.nonblock }
    fn stat(&self) -> (u32, u64, u64) { (0o0600, 0, 0x5049_4446) }
    fn name(&self) -> String { String::from("anon_inode:[pidfd]") }
    fn as_any(&self) -> &dyn core::any::Any { self }
}

/// Per-fd owned DRM dumb buffer backed by an anonymous `fs::Node`.
struct DrmDumbBuffer {
    handle: u32,
    offset: u64,
    map_size: usize,
    node: Arc<fs::Node>,
}
#[derive(Default)]
struct DrmState {
    next_handle: u32,
    buffers: Vec<DrmDumbBuffer>,
}
/// Virtual `/dev/dri/card0` DRM character device (major 226, minor 0).
struct DrmCard {
    nonblock: AtomicBool,
    state: crate::sync::SpinLock<DrmState>,
}
const DRM_IOCTL_GET_CAP: u64 = 0xc010_640c;
const DRM_IOCTL_MODE_CREATE_DUMB: u64 = 0xc020_64b2;
const DRM_IOCTL_MODE_MAP_DUMB: u64 = 0xc010_64b3;
const DRM_IOCTL_MODE_DESTROY_DUMB: u64 = 0xc004_64b4;
const DRM_CAP_DUMB_BUFFER: u64 = 1;
const DRM_DUMB_MAX_BYTES: u64 = 32 * 1024 * 1024;
const DRM_DUMB_MAX_BUFFERS: usize = 16;

impl DrmCard {
    fn new(nonblock: bool) -> Self {
        Self {
            nonblock: AtomicBool::new(nonblock),
            state: crate::sync::SpinLock::new(DrmState { next_handle: 1, buffers: Vec::new() }),
        }
    }

    fn mmap_backing(&self, off: u64, len_al: u64) -> Result<(Arc<fs::Node>, u64), i64> {
        let st = self.state.lock();
        for b in &st.buffers {
            if let Some(rel) = off.checked_sub(b.offset) {
                if rel.checked_add(len_al).is_some_and(|end| end <= b.map_size as u64) {
                    return Ok((b.node.clone(), rel));
                }
            }
        }
        Err(EINVAL)
    }

    fn create_dumb(&self, p: &Process, arg: u64) -> Result<u64, i64> {
        let mut buf = copy_in(p, arg, 32)?;
        let height = u32::from_le_bytes(buf[0..4].try_into().unwrap());
        let width = u32::from_le_bytes(buf[4..8].try_into().unwrap());
        let bpp = u32::from_le_bytes(buf[8..12].try_into().unwrap());
        if width == 0 || height == 0 || bpp == 0 || bpp % 8 != 0 { return Err(EINVAL); }
        let pitch = (width as u64).checked_mul((bpp / 8) as u64).ok_or(EINVAL)?;
        let pitch_u32 = u32::try_from(pitch).map_err(|_| EINVAL)?;
        let size = pitch.checked_mul(height as u64).ok_or(EINVAL)?;
        if size == 0 || size > DRM_DUMB_MAX_BYTES { return Err(ENOMEM); }
        let map_size = ((size as usize).checked_add(4095).ok_or(ENOMEM)?) & !4095;
        if (map_size as u64) > DRM_DUMB_MAX_BYTES { return Err(ENOMEM); }

        if self.state.lock().buffers.len() >= DRM_DUMB_MAX_BUFFERS { return Err(ENOMEM); }
        let node = fs::anon_file();
        if let fs::Kind::File(f) = &node.kind {
            let mut d = f.lock();
            d.bytes.resize(map_size, 0);
            d.size_hint = map_size;
        }

        let handle = {
            let mut st = self.state.lock();
            if st.buffers.len() >= DRM_DUMB_MAX_BUFFERS { return Err(ENOMEM); }
            let mut h = st.next_handle.max(1);
            while st.buffers.iter().any(|b| b.handle == h) {
                h = h.wrapping_add(1).max(1);
            }
            st.next_handle = h.wrapping_add(1).max(1);
            // 64 MiB stride per handle guarantees non-overlapping, page-aligned offsets.
            let offset = (h as u64) << 26;
            st.buffers.push(DrmDumbBuffer { handle: h, offset, map_size, node });
            h
        };

        buf[16..20].copy_from_slice(&handle.to_le_bytes());
        buf[20..24].copy_from_slice(&pitch_u32.to_le_bytes());
        buf[24..32].copy_from_slice(&(map_size as u64).to_le_bytes());
        if let Err(e) = copy_out(p, arg, &buf) {
            let removed = {
                let mut st = self.state.lock();
                st.buffers.iter().position(|b| b.handle == handle).map(|i| st.buffers.remove(i))
            };
            if let Some(b) = removed { crate::mm::page_cache::invalidate(&b.node); }
            return Err(e);
        }
        Ok(0)
    }

    fn map_dumb(&self, p: &Process, arg: u64) -> Result<u64, i64> {
        let mut buf = copy_in(p, arg, 16)?;
        let handle = u32::from_le_bytes(buf[0..4].try_into().unwrap());
        let offset = self.state.lock().buffers.iter()
            .find(|b| b.handle == handle)
            .map(|b| b.offset)
            .ok_or(ENOENT)?;
        buf[4..8].fill(0);
        buf[8..16].copy_from_slice(&offset.to_le_bytes());
        copy_out(p, arg, &buf)?;
        Ok(0)
    }

    fn destroy_dumb(&self, p: &Process, arg: u64) -> Result<u64, i64> {
        let buf = copy_in(p, arg, 4)?;
        let handle = u32::from_le_bytes(buf[0..4].try_into().unwrap());
        let removed = {
            let mut st = self.state.lock();
            let pos = st.buffers.iter().position(|b| b.handle == handle).ok_or(ENOENT)?;
            st.buffers.remove(pos)
        };
        crate::mm::page_cache::invalidate(&removed.node);
        Ok(0)
    }
}

impl Drop for DrmCard {
    fn drop(&mut self) {
        let buffers = core::mem::take(&mut self.state.lock().buffers);
        for b in buffers {
            crate::mm::page_cache::invalidate(&b.node);
        }
    }
}

impl crate::linux_tty::Special for DrmCard {
    fn read(&self, _p: &Process, _max: usize) -> Result<Vec<u8>, i64> { Err(EINVAL) }
    fn write(&self, _p: &Process, _data: &[u8]) -> Result<u64, i64> { Err(EINVAL) }
    fn ready(&self, _p: &Process) -> (bool, bool, bool) { (false, false, false) }
    fn nonblock(&self) -> &AtomicBool { &self.nonblock }
    fn stat(&self) -> (u32, u64, u64) { (abi::S_IFCHR | 0o666, 226 << 8, 226) }
    fn name(&self) -> String { String::from("/dev/dri/card0") }
    fn ioctl(&self, p: &Process, req: u64, arg: u64) -> Result<u64, i64> {
        match req {
            DRM_IOCTL_GET_CAP => {
                let mut buf = copy_in(p, arg, 16)?;
                let cap = u64::from_le_bytes(buf[..8].try_into().unwrap());
                let val: u64 = if cap == DRM_CAP_DUMB_BUFFER { 1 } else { 0 };
                buf[8..16].copy_from_slice(&val.to_le_bytes());
                copy_out(p, arg, &buf)?;
                Ok(0)
            }
            DRM_IOCTL_MODE_CREATE_DUMB => self.create_dumb(p, arg),
            DRM_IOCTL_MODE_MAP_DUMB => self.map_dumb(p, arg),
            DRM_IOCTL_MODE_DESTROY_DUMB => self.destroy_dumb(p, arg),
            _ => Err(ENOTTY),
        }
    }
    fn as_any(&self) -> &dyn core::any::Any { self }
}

const SNDCTL_DSP_SPEED: u32 = 0xC004_5002;
const SNDCTL_DSP_SETFMT: u32 = 0xC004_5005;
const SNDCTL_DSP_CHANNELS: u32 = 0xC004_5006;
const AFMT_S16_LE: u32 = 0x0000_0010;

struct AudioState {
    sample_rate: u32,
    channels: u32,
    format: u32,
}

/// Virtual Linux PCM audio device (`/dev/dsp` OSS and `/dev/snd/pcmC0D0p`).
struct AudioDev {
    nonblock: AtomicBool,
    is_alsa: bool,
    state: crate::sync::SpinLock<AudioState>,
}

impl AudioDev {
    fn new(is_alsa: bool, nonblock: bool) -> Self {
        Self {
            nonblock: AtomicBool::new(nonblock),
            is_alsa,
            state: crate::sync::SpinLock::new(AudioState {
                sample_rate: 48_000,
                channels: 2,
                format: AFMT_S16_LE,
            }),
        }
    }
}

impl crate::linux_tty::Special for AudioDev {
    fn read(&self, _p: &Process, _max: usize) -> Result<Vec<u8>, i64> { Err(EINVAL) }
    fn write(&self, _p: &Process, data: &[u8]) -> Result<u64, i64> {
        let (rate, channels) = {
            let st = self.state.lock();
            (st.sample_rate, st.channels)
        };
        let (samples, consumed) = if channels == 1 {
            let frames = data.len() / 2;
            if frames == 0 { return Ok(0); }
            let mut out = Vec::with_capacity(frames * 2);
            for chunk in data[..frames * 2].chunks_exact(2) {
                let s = i16::from_le_bytes([chunk[0], chunk[1]]);
                out.push(s);
                out.push(s);
            }
            (out, (frames * 2) as u64)
        } else {
            let frames = data.len() / 4;
            if frames == 0 { return Ok(0); }
            let mut out = Vec::with_capacity(frames * 2);
            for chunk in data[..frames * 4].chunks_exact(2) {
                out.push(i16::from_le_bytes([chunk[0], chunk[1]]));
            }
            (out, (frames * 4) as u64)
        };
        if crate::drivers::hda::pcm_ready() && !crate::drivers::hda::play_pcm(&samples, rate) {
            return Err(-5); // EIO
        }
        Ok(consumed)
    }
    fn ready(&self, _p: &Process) -> (bool, bool, bool) { (false, true, false) }
    fn nonblock(&self) -> &AtomicBool { &self.nonblock }
    fn stat(&self) -> (u32, u64, u64) {
        if self.is_alsa { (abi::S_IFCHR | 0o666, (116 << 8) | 16, 1160) }
        else { (abi::S_IFCHR | 0o666, (14 << 8) | 3, 143) }
    }
    fn name(&self) -> String {
        String::from(if self.is_alsa { "/dev/snd/pcmC0D0p" } else { "/dev/dsp" })
    }
    fn ioctl(&self, p: &Process, req: u64, arg: u64) -> Result<u64, i64> {
        let buf = copy_in(p, arg, 4)?;
        let val = u32::from_le_bytes(buf[..4].try_into().unwrap());
        let out = match req as u32 {
            SNDCTL_DSP_SETFMT => {
                let mut st = self.state.lock();
                if val != 0 { st.format = AFMT_S16_LE; }
                st.format
            }
            SNDCTL_DSP_SPEED => {
                let mut st = self.state.lock();
                if val > 0 { st.sample_rate = val.clamp(4_000, 192_000); }
                st.sample_rate
            }
            SNDCTL_DSP_CHANNELS => {
                let mut st = self.state.lock();
                if val > 0 { st.channels = if val == 1 { 1 } else { 2 }; }
                st.channels
            }
            _ => return Err(ENOTTY),
        };
        copy_out(p, arg, &out.to_le_bytes())?;
        Ok(0)
    }
    fn as_any(&self) -> &dyn core::any::Any { self }
}

/// `/dev/dsp` (OSS) and `/dev/snd/pcmC0D0p` (ALSA): (mode, rdev, inode).
fn audio_path_stat(path: &str) -> Option<(u32, u64, u64)> {
    match path {
        "/dev/dsp" => Some((abi::S_IFCHR | 0o666, (14 << 8) | 3, 143)),
        "/dev/snd/pcmC0D0p" => Some((abi::S_IFCHR | 0o666, (116 << 8) | 16, 1160)),
        _ => None,
    }
}

/// /dev/ptmx, /dev/pts/N: (mode, rdev, inode).
fn pty_path_stat(path: &str) -> Option<(u32, u64, u64)> {
    if path == "/dev/ptmx" || path == "/dev/pts/ptmx" { return Some((0o20666, (5 << 8) | 2, 30)); }
    let i = crate::linux_tty::pty_index(path)?; if !crate::linux_tty::exists(i) { return None; }
    Some((0o20620, (136 << 8) | i as u64, 100 + i as u64))
}
/// The HKOS console's job control: its session is the foreground group's session.
fn console_fg() -> (u64, u64) {
    let fg = crate::console::FG_PGRP.load(Ordering::Relaxed); if fg == 0 { return (0, 0); }
    let sid = linux_procs().into_iter().find(|q| pgid_of(q) == fg).map(|q| sid_of(&q)).unwrap_or(0); (sid, fg)
}
fn console_job_check(p: &Process) -> Result<(), i64> { let (s, g) = console_fg(); crate::linux_tty::job_check(p, s, g, false) }
fn console_job_check_write(p: &Process) -> Result<(), i64> { let (s, g) = console_fg(); crate::linux_tty::job_check(p, s, g, true) }
/// Send `sig` to every Linux process in group `pgid` (terminal-generated signals).
pub(crate) fn signal_group(pgid: u64, sig: u32) -> Result<(), i64> {
    for q in linux_procs().into_iter().filter(|q| pgid_of(q) == pgid) { let _ = send_signal(q.pid, sig, (0x80, 0, 0, 0)); }
    Ok(())
}

fn now_ms() -> u64 { crate::drivers::rtc::unix_now().unwrap_or(0) * 1000 + crate::time::uptime_ms() % 1000 }

fn dirfd_base(p: &Process, dirfd: u64) -> Result<String, i64> {
    if dirfd as i32 as i64 == AT_FDCWD {
        return Ok(with(p, |s| s.cwd.clone()));
    }
    match p.handles.lock().get(dirfd as u32 as u64, 0)?.obj {
        Object::File(f) if f.node.is_dir() => Ok(f.path.clone()),
        Object::File(_) => Err(ENOTDIR),
        _ => Err(EBADF),
    }
}

const WRONLY: u64 = 1; const RDWR: u64 = 2; const CREAT: u64 = 0x40; const EXCL: u64 = 0x80; const TRUNC: u64 = 0x200; const APPEND: u64 = 0x400; const DIRECTORY: u64 = 0x10000;
fn open(p: &Process, dirfd: u64, pathp: u64, flags: u64, mode: u64) -> Result<u64, i64> {
    open_with_resolve(p, dirfd, pathp, flags, mode, 0)
}

fn open_with_resolve(p: &Process, dirfd: u64, pathp: u64, flags: u64, mode: u64, resolve_flags: u64) -> Result<u64, i64> {

    const NOFOLLOW: u64 = 0x20000;
    let raw = user_cstr(p, pathp)?;
    if raw.is_empty() { return Err(ENOENT); }
    let base = if !raw.starts_with('/') || resolve_flags & (RESOLVE_BENEATH | RESOLVE_IN_ROOT) != 0 {
        dirfd_base(p, dirfd)?
    } else {
        String::from("/")
    };
    if resolve_flags == 0 {
        let joined = abi::join_path(&base, &raw).ok_or(ENOENT)?;
        if let Some(n) = fd_alias(p, &joined) { // reopen an open descriptor (bash process substitution, /dev/stdout)
            let fd = { let mut t = p.handles.lock(); let h = t.get(n, 0).map_err(|_| ENOENT)?; t.insert(h)? }; with(p, |s| s.cloexec(fd, flags & 0x80000 != 0)); return Ok(fd);
        }
    }
    let follow_last = flags & NOFOLLOW == 0 || flags & CREAT != 0 && flags & EXCL != 0;
    let mut path = resolve_with_flags(&base, &raw, follow_last, resolve_flags, |full| {
        if crate::linux_proc::is_proc(full) {
            Ok(crate::linux_proc::link(p, full)?.filter(|t| t.starts_with('/')))
        } else {
            Ok(fs::lookup(full).ok().and_then(|n| n.link_target()))
        }
    })?;
    if path == "/dev/shm" || path.starts_with("/dev/shm/") {
        fs::mkdir_p_system(SHM_DIR, false);
        path = alloc::format!("{}{}", SHM_DIR, &path[8..]);
    }
    let insert = |obj: Object, rights: u32| -> Result<u64, i64> { let fd = p.handles.lock().insert(Handle { obj, rights: rights | RIGHT_DUP | RIGHT_TRANSFER })?; with(p, |s| s.cloexec(fd, flags & 0x80000 != 0)); Ok(fd) };
    let tty_rights = match flags & 3 { 0 => RIGHT_READ, 1 => RIGHT_WRITE, 2 => RIGHT_READ | RIGHT_WRITE, _ => return Err(EINVAL) };
    if path == "/dev/tty" {
        if let Some(slave) = crate::linux_tty::controlling_slave(p, flags & 0x800 != 0) { return insert(Object::Special(slave), tty_rights); }
        return insert(Object::Console, tty_rights);
    }
    if path == "/dev/console" { return insert(Object::Console, tty_rights); }
    if let Some(d) = dev_of(&path) { return insert(Object::Dev(d), tty_rights); }
    if path == "/dev/dri/card0" { return insert(Object::Special(Arc::new(DrmCard::new(flags & 0x800 != 0))), tty_rights); }
    if audio_path_stat(&path).is_some() { return insert(Object::Special(Arc::new(AudioDev::new(path == "/dev/snd/pcmC0D0p", flags & 0x800 != 0))), tty_rights); }
    if path == "/dev/ptmx" || path == "/dev/pts/ptmx" { let m = crate::linux_tty::open_master(flags & 0x800 != 0)?; crate::kprintln!("HKOS_LINUX_PTY pid={} open pts={}", p.pid, m.pty.index); return insert(Object::Special(m), RIGHT_READ | RIGHT_WRITE); }
    if let Some(i) = crate::linux_tty::pty_index(&path) { let s = crate::linux_tty::open_slave(p, i, flags & 0x100 != 0, flags & 0x800 != 0)?; return insert(Object::Special(s), tty_rights); }
    let write = flags & (WRONLY | RDWR) != 0;
    if crate::linux_proc::is_proc(&path) || crate::linux_proc::is_sys(&path) || synthetic(&path).is_some() {
        if write || flags & CREAT != 0 { return Err(EACCES); }
        let node = lookup_node(p, &path)?;
        if node.is_symlink() { return Err(ELOOP); }
        if flags & DIRECTORY != 0 && !node.is_dir() { return Err(ENOTDIR); }
        return insert(Object::File(Arc::new(fs::OpenFile { node, pos: crate::sync::SpinLock::new(0), writable: false, path, caller_uid: p.uid })), RIGHT_READ);
    }
    if fs::lookup(&path).is_ok_and(|n| n.is_symlink()) { return Err(ELOOP); } // O_NOFOLLOW on a link
    let exists = fs::lookup(&path).is_ok();
    if flags & CREAT != 0 && flags & EXCL != 0 && exists { return Err(EEXIST); }
    if flags & DIRECTORY != 0 && flags & CREAT != 0 { return Err(EINVAL); }
    let hk = (if flags & CREAT != 0 && flags & EXCL != 0 { fs::O_EXCL } else { 0 }) | (if write { fs::O_WRITE } else { 0 }) | (if flags & CREAT != 0 { fs::O_CREATE } else { 0 }) | (if flags & TRUNC != 0 { fs::O_TRUNC } else { 0 }) | (if flags & APPEND != 0 { fs::O_APPEND } else { 0 });
    let mode = mode as u16 & !with(p, |s| s.umask) & 0o777;
    let file = fs::open_as_mode(&path, hk, p.uid, p.gid, mode).map_err(|e| e.errno())?;
    if flags & DIRECTORY != 0 && !file.node.is_dir() { return Err(ENOTDIR); }
    let rights = (if flags & WRONLY == 0 { RIGHT_READ } else { 0 }) | RIGHT_DUP | RIGHT_TRANSFER | if file.writable { RIGHT_WRITE } else { 0 };
    let fd = p.handles.lock().insert(Handle { obj: Object::File(file), rights })?;
    with(p, |s| s.cloexec(fd, flags & 0x80000 != 0)); Ok(fd)
}
/// Atomic namespace rename for files and same-parent directories.
pub(crate) fn rename(p: &Process, src: &str, dst: &str, noreplace: bool) -> Result<u64, i64> {
    fs::rename_file_as(src, dst, p.uid, p.gid, noreplace).map_err(|e| e.errno())?;
    Ok(0)
}
fn stat_path_bytes(p: &Process, path: &str) -> Result<[u8; 144], i64> {
    if path == "/dev/tty" || path == "/dev/console" { return Ok(console_stat()); }
    if let Some(d) = dev_of(path) { return Ok(dev_stat(d)); }
    if path == "/dev/dri/card0" { return Ok(abi::stat_bytes(226, abi::S_IFCHR | 0o666, 0, 0, 0, 226 << 8, 0)); }
    if let Some((m, r, i)) = audio_path_stat(path) { return Ok(abi::stat_bytes(i, m, 0, 0, 0, r, 0)); }
    if let Some((m, r, i)) = pty_path_stat(path) { return Ok(abi::stat_bytes(i, m, p.uid, 5, 0, r, 0)); }
    let n = lookup_node(p, path)?; Ok(file_stat(&n))
}
fn fstat_bytes(p: &Process, fd: u64) -> Result<[u8; 144], i64> {
    let h = p.handles.lock().get(fd, 0).map_err(|_| EBADF)?;
    Ok(abi::object_stat(object_kind(p, &h.obj)))
}
/// Convert x86-64 `struct stat` (144 bytes) into i386 `struct stat64` (96 bytes).
fn stat64_from_stat(s: &[u8; 144]) -> [u8; 96] {
    let mut o = [0u8; 96];
    o[0..8].copy_from_slice(&s[0..8]);     // st_dev
    o[12..16].copy_from_slice(&s[8..12]);  // __st_ino (low 32)
    o[16..20].copy_from_slice(&s[24..28]); // st_mode
    o[20..24].copy_from_slice(&s[16..20]); // st_nlink
    o[24..28].copy_from_slice(&s[28..32]); // st_uid
    o[28..32].copy_from_slice(&s[32..36]); // st_gid
    o[32..40].copy_from_slice(&s[40..48]); // st_rdev
    o[44..52].copy_from_slice(&s[48..56]); // st_size
    o[52..56].copy_from_slice(&s[56..60]); // st_blksize
    o[56..64].copy_from_slice(&s[64..72]); // st_blocks
    o[64..68].copy_from_slice(&s[72..76]); // st_atime
    o[72..76].copy_from_slice(&s[88..92]); // st_mtime
    o[80..84].copy_from_slice(&s[104..108]); // st_ctime
    o[88..96].copy_from_slice(&s[8..16]);  // st_ino
    o
}
fn clock_gettime_ns(p: &Process, clock: i32) -> Result<u64, i64> {
    match clock {
        0 | 5 => Ok(now_ms().saturating_mul(1_000_000)),
        1 | 4 | 7 => Ok(crate::time::uptime_ns()),
        6 => Ok(crate::time::uptime_ms().saturating_mul(1_000_000)),
        2 => Ok(p.cpu_ticks.load(core::sync::atomic::Ordering::Relaxed).saturating_mul(10_000_000)),
        3 => sched::list().iter().find(|t| t.tid == sched::current_tid()).map(|t| t.ticks.saturating_mul(10_000_000)).ok_or(EINVAL),
        _ => Err(EINVAL),
    }
}
fn futex_impl(p: &Arc<Process>, a0: u64, a1: u64, a2: u64, a3: u64, a4: u64, a5: u64, compat32: bool) -> Result<u64, i64> {
    if a0 & 3 != 0 || a1 & !0x1ff != 0 { return Err(EINVAL); }
    if a0 == 0 { return Err(EFAULT); }
    if p.space.lock().read_u32(a0).is_none() { return Err(EFAULT); }
    let op = a1 & 0x7f;
    if a1 & 0x100 != 0 && op != 9 { return Err(EINVAL); }
    let mask = if matches!(op, 9 | 10) { a5 as u32 } else { u32::MAX };
    if mask == 0 { return Err(EINVAL); }
    match op {
        0 | 9 => {
            let timeout = if a3 != 0 {
                let ms = if compat32 { timespec32_ms(p, a3)? } else { timespec_ms(p, a3)? };
                let remaining = if op == 9 { ms.saturating_sub(if a1 & 0x100 != 0 { now_ms() } else { crate::time::uptime_ms() }) } else { ms };
                // Bound multiplication in ms_to_ticks and preserve immediate expiry.
                Some(crate::time::ms_to_ticks(remaining.min((u64::MAX - 999) / 100)))
            } else { None };
            let pp = p.clone();
            let r = crate::ipc::futex_wait_mask(p.pid, a0, a2 as u32, timeout, mask, move || pp.space.lock().read_u32(a0));
            if r == ETIMEDOUT { Err(-110) } else if r < 0 { Err(r) } else { Ok(0) }
        }
        1 | 10 => {
            if (a2 as u32 as i32) < 0 { return Err(EINVAL); }
            Ok(crate::ipc::futex_wake_mask(p.pid, a0, a2 as u32 as usize, mask) as u64)
        }
        3 | 4 => {
            if a4 & 3 != 0 || a0 == a4 || (a2 as u32 as i32) < 0 || (a3 as u32 as i32) < 0 { return Err(EINVAL); }
            if a4 == 0 || p.space.lock().read_u32(a4).is_none() { return Err(EFAULT); }
            let compare = if op == 4 { Some(a5 as u32) } else { None };
            crate::ipc::futex_requeue(p.pid, a0, a4, a2 as u32 as usize, a3 as u32 as usize, compare, || p.space.lock().read_u32(a0)).map(|n| n as u64)
        }
        5 => {
            if a4 & 3 != 0 || (a2 as i32) < 0 || (a3 as i32) < 0 { return Err(EINVAL); }
            if a4 == 0 { return Err(EFAULT); }
            let update = abi::WakeOp::decode(a5 as u32).ok_or(ENOSYS)?;
            crate::ipc::futex_wake_op(p.pid,a0,a4,a2 as u32 as usize,a3 as u32 as usize,
                || p.space.lock().futex_modify(a4,&update))
        }
        _ => unsupported(p, 0x2020_0000 | (a1 & 0x7f)),
    }
}
fn stat_path(p: &Process, path: &str, out: u64) -> Result<u64, i64> {
    copy_out(p, out, &stat_path_bytes(p, path)?)?; Ok(0)
}
fn fstat(p: &Process, fd: u64, out: u64) -> Result<u64, i64> {
    copy_out(p, out, &fstat_bytes(p, fd)?)?; Ok(0)
}
fn statx_fd(p: &Process, fd: u64, out: u64) -> Result<u64, i64> {
    let h = p.handles.lock().get(fd, 0).map_err(|_| EBADF)?;
    let b = abi::object_statx(object_kind(p, &h.obj));
    copy_out(p, out, &b)?; Ok(0)
}
fn access(p: &Process, path: &str, mode: u64) -> Result<u64, i64> {
    let mode = mode as u32 as u64;
    if mode & !7 != 0 { return Err(EINVAL); }
    if dev_of(path).is_some() || path == "/dev/tty" || path == "/dev/console" || path == "/dev/dri/card0" || audio_path_stat(path).is_some() || pty_path_stat(path).is_some() { return if mode & 1 != 0 { Err(EACCES) } else { Ok(0) }; }
    if crate::linux_proc::is_proc(path) || crate::linux_proc::is_sys(path) || synthetic(path).is_some() { lookup_node(p, path)?; return if mode & 2 != 0 { Err(EACCES) } else { Ok(0) }; }
    if mode == 0 { fs::stat_as(path, p.uid, p.gid).map_err(|e| e.errno())?; return Ok(0); }
    fs::access(path, p.uid, p.gid, mode as u16).map_err(|e| if e.errno() == ENOENT { ENOENT } else { EACCES })?; Ok(0)
}
static CONSOLE_TERMIOS: crate::sync::SpinLock<[u8;36]> = crate::sync::SpinLock::new([0,5,0,0,5,0,0,0,191,0,0,0,11,0,0,0,0,3,28,127,21,4,0,1,0,17,19,26,0,18,15,23,22,0,0,0]);
fn ioctl(p: &Process, fd: u64, req: u64, arg: u64) -> Result<u64, i64> {
    let h = p.handles.lock().get(fd, 0).map_err(|_| EBADF)?;
    if let Object::Special(s) = &h.obj {
        if req == 0x5441 { // TIOCGPTPEER: open the slave of this master
            let m = s.as_any().downcast_ref::<crate::linux_tty::PtyMaster>().ok_or(ENOTTY)?;
            let sl = m.peer(p, arg & 0x800 != 0)?;
            let fd = p.handles.lock().insert(process::Handle { obj: Object::Special(sl), rights: RIGHT_READ | RIGHT_WRITE | process::RIGHT_DUP | process::RIGHT_TRANSFER })?;
            with(p, |st| st.cloexec(fd, arg & 0x80000 != 0)); return Ok(fd);
        }
        if req == 0x5421 { let v = u32::from_le_bytes(copy_in(p, arg, 4)?[..4].try_into().unwrap()); s.nonblock().store(v != 0, Ordering::Relaxed); return Ok(0); } // FIONBIO
        return s.ioctl(p, req, arg);
    }
    if !matches!(h.obj, Object::Console) { return Err(ENOTTY); }
    if matches!(req, 0x5402..=0x5404 | 0x5410) { console_job_check_write(p)?; }
    match req {
        0x5401 => { let t = *CONSOLE_TERMIOS.lock(); copy_out(p, arg, &t)?; Ok(0) }
        0x5402..=0x5404 => { let t: [u8;36] = copy_in(p, arg, 36)?.as_slice().try_into().map_err(|_| EINVAL)?; let flags = u32::from_le_bytes(t[12..16].try_into().unwrap()); if req == 0x5404 { crate::console::flush_input(); } *CONSOLE_TERMIOS.lock() = t; crate::console::set_raw(flags & 2 == 0); Ok(0) }
        0x5413 => { let (rows, cols) = crate::console::dimensions(); let mut w = [0u8;8]; w[..2].copy_from_slice(&(rows as u16).to_le_bytes()); w[2..4].copy_from_slice(&(cols as u16).to_le_bytes()); copy_out(p, arg, &w)?; Ok(0) }
        0x540f => { let fg = crate::console::FG_PGRP.load(Ordering::Relaxed); copy_out(p, arg, &((if fg == 0 { pgid_of(p) } else { fg }) as u32).to_le_bytes())?; Ok(0) } // TIOCGPGRP
        0x5410 => { // TIOCSPGRP: the console's foreground job gets ^C / ^Z / ^\
            let csid = crate::console::CONTROLLING_SID.load(Ordering::Acquire);
            if csid != 0 && csid != sid_of(p) { return Err(ENOTTY); }
            let g = u32::from_le_bytes(copy_in(p, arg, 4)?[..4].try_into().unwrap()) as u64;
            if !linux_procs().iter().any(|q| pgid_of(q) == g && sid_of(q) == sid_of(p)) { return Err(EPERM); }
            crate::console::claim_linux_foreground(g)?; start_jobctl(); Ok(0)
        }
        0x5429 => { copy_out(p, arg, &(sid_of(p) as u32).to_le_bytes())?; Ok(0) } // TIOCGSID
        0x540E => { // TIOCSCTTY: session-leader ownership (arg == 1 && root may steal)
            let sid = sid_of(p);
            if sid != p.pid { return Err(EPERM); }
            let cur = crate::console::CONTROLLING_SID.load(Ordering::Acquire);
            if cur != 0 && cur != sid && !(arg == 1 && p.uid == 0) { return Err(EPERM); }
            crate::console::CONTROLLING_SID.store(sid, Ordering::Release);
            Ok(0)
        }
        0x5422 => { // TIOCNOTTY: relinquish controlling TTY if caller's session owns it
            let sid = sid_of(p);
            if crate::console::CONTROLLING_SID.load(Ordering::Acquire) != sid { return Err(ENOTTY); }
            crate::console::CONTROLLING_SID.store(0, Ordering::Release);
            let fg = crate::console::FG_PGRP.load(Ordering::Acquire);
            if fg != 0 && linux_procs().iter().any(|q| pgid_of(q) == fg && sid_of(q) == sid) {
                crate::console::clear_linux_foreground(fg);
            }
            Ok(0)
        }
        0x541B => { let n = crate::console::input_count().min(u32::MAX as usize) as u32; copy_out(p, arg, &n.to_le_bytes())?; Ok(0) } // FIONREAD (lower bound)
        _ => Err(ENOTTY),
    }
}
fn fcntl(p: &Process, fd: u64, cmd: u64, arg: u64) -> Result<u64, i64> {
    let h = p.handles.lock().get(fd, 0).map_err(|_| EBADF)?;
    match cmd {
        0 | 1030 => { let arg = arg as u32 as u64; if arg >= process::MAX_HANDLES as u64 { return Err(EINVAL); } let fd = { let mut t = p.handles.lock(); let mut want = arg; loop { if want >= process::MAX_HANDLES as u64 { return Err(-24); } if t.get(want, 0).is_err() { break t.insert_at(want, h)?; } want += 1; } };
            with(p, |s| s.cloexec(fd, cmd == 1030)); Ok(fd) }
        1 => Ok(with(p, |s| if fd < 256 && s.cloexec[(fd / 64) as usize] & (1 << (fd % 64)) != 0 { 1 } else { 0 })),
        2 => { with(p, |s| s.cloexec(fd, arg & 1 != 0)); Ok(0) }
        3 => { let nb = match &h.obj { Object::Pipe(e) if e.nonblock.load(Ordering::Relaxed) => 0x800, Object::Socket(s) if s.nonblock.load(Ordering::Relaxed) => 0x800, Object::Special(s) if s.nonblock().load(Ordering::Relaxed) => 0x800, _ => 0 };
            Ok(nb | match (h.rights & RIGHT_READ != 0, h.rights & RIGHT_WRITE != 0) { (true, true) => 2, (false, true) => 1, _ => 0 }) }
        4 => { match &h.obj { Object::Pipe(e) => e.nonblock.store(arg & 0x800 != 0, Ordering::Relaxed), Object::Socket(s) => s.nonblock.store(arg & 0x800 != 0, Ordering::Relaxed), Object::Special(s) => s.nonblock().store(arg & 0x800 != 0, Ordering::Relaxed), _ => {} } Ok(0) }
        1033 => { // F_ADD_SEALS
            let Object::File(ref file) = h.obj else { return Err(EINVAL); };
            if h.rights & RIGHT_WRITE == 0 || !file.writable { return Err(EPERM); }
            file.node.add_seals(arg as u32).map_err(|e| e.errno())?;
            Ok(0)
        }
        1034 => { // F_GET_SEALS
            let Object::File(ref file) = h.obj else { return Err(EINVAL); };
            file.node.get_seals().map(|s| s as u64).ok_or(EINVAL)
        }
        _ => Err(EINVAL),
    }
}
fn getdents(p: &Process, fd: u64, buf: u64, cap: u64) -> Result<u64, i64> {
    let h = p.handles.lock().get(fd, RIGHT_READ).map_err(|_| EBADF)?;
    let Object::File(file) = h.obj else { return Err(ENOTDIR) };
    if !file.node.is_dir() { return Err(ENOTDIR); }
    let mut names: Vec<(String, bool)> = vec![(String::from("."), true), (String::from(".."), true)];
    if crate::linux_proc::is_proc(&file.path) || crate::linux_proc::is_sys(&file.path) { names.extend(file.node.children()); }
    else { names.extend(fs::list_as(&file.path, p.uid, p.gid).map_err(|e| e.errno())?.into_iter().map(|(n, d, _)| (n, d))); }
    let mut pos = file.pos.lock(); let mut out = Vec::new(); let cap = cap.min(MAX_IO) as usize;
    let mut next = *pos;
    while next < names.len() {
        let (nm, d) = &names[next];
        let (ino, kind) = if nm == "." { (node_ino(&file.node), 4) } else if crate::linux_proc::is_proc(&file.path) || crate::linux_proc::is_sys(&file.path) { (next as u64 + 1, if *d { 4 } else { 0 }) } else {
            let path = if nm == ".." { abi::join_path(&file.path, "..").unwrap_or_else(|| String::from("/")) } else { alloc::format!("{}/{}", file.path.trim_end_matches('/'), nm) };
            match fs::lookup(&path) {
                Ok(node) => (node_ino(&node), if node.is_symlink() { 10 } else if node.is_dir() { 4 } else { 8 }),
                Err(_) => (next as u64 + 1, 0),
            }
        };
        if !abi::dirent64(&mut out, cap, ino, next as u64 + 1, kind, nm) { if out.is_empty() { return Err(EINVAL); } break; }
        next += 1;
    }
    // Commit the shared directory cursor only after successful user copy.
    if !out.is_empty() { copy_out(p, buf, &out)?; }
    *pos = next;
    Ok(out.len() as u64)
}

fn copy_file_range_overlaps(same_node: bool, in_pos: u64, out_pos: u64, len: usize) -> bool {
    if !same_node || len == 0 { return false; }
    let in_end = in_pos.saturating_add(len as u64);
    let out_end = out_pos.saturating_add(len as u64);
    in_pos < out_end && out_pos < in_end
}

fn statx_node(f: &Arc<fs::Node>) -> [u8; 256] {
    abi::statx_bytes(node_ino(f), node_mode(f), f.uid, f.gid, f.size() as u64, 0, f.mtime())
}

fn release_file_flock(h: Handle) {
    if let Object::File(file) = h.obj {
        let owner_id = Arc::as_ptr(&file) as u64;
        if Arc::strong_count(&file) == 1 {
            drop(file);
            fs::flock_release_owner(owner_id);
        }
    }
}

fn validate_flock_op(op: u32) -> Result<(u32, bool), i64> {
    if op & !(LOCK_SH | LOCK_EX | LOCK_NB | LOCK_UN) != 0 { return Err(EINVAL); }
    let cmd = op & !LOCK_NB;
    if !matches!(cmd, LOCK_SH | LOCK_EX | LOCK_UN) { return Err(EINVAL); }
    Ok((cmd, op & LOCK_NB != 0))
}

fn fadvise64_validate(offset: u64, len: u64, advice: u64) -> Result<(), i64> {
    if offset > i64::MAX as u64 || len > i64::MAX as u64 || advice > 5 { return Err(EINVAL); }
    Ok(())
}

fn fadvise64_impl(p: &Process, fd: u64, offset: u64, len: u64, advice: u64) -> Result<u64, i64> {
    fadvise64_validate(offset, len, advice)?;
    let h = p.handles.lock().get(fd as u32 as u64, 0).map_err(|_| EBADF)?;
    if !matches!(h.obj, Object::File(_)) { return Err(ESPIPE); }
    Ok(0)
}

fn fallocate_validate(mode: u64, offset: u64, len: u64) -> Result<(bool, u64), i64> {
    if mode != 0 && mode != FALLOC_FL_KEEP_SIZE { return Err(EOPNOTSUPP); }
    if offset > i64::MAX as u64 || len == 0 || len > i64::MAX as u64 { return Err(EINVAL); }
    let new_end = offset.checked_add(len).filter(|v| *v <= (1u64 << 34)).ok_or(-27i64)?;
    Ok((mode == FALLOC_FL_KEEP_SIZE, new_end))
}

fn fallocate_impl(p: &Process, fd: u64, mode: u64, offset: u64, len: u64) -> Result<u64, i64> {
    let (keep_size, new_end) = fallocate_validate(mode, offset, len)?;
    let h = p.handles.lock().get(fd as u32 as u64, RIGHT_WRITE).map_err(|_| EBADF)?;
    let Object::File(f) = h.obj else { return Err(ESPIPE); };
    if !f.writable { return Err(EBADF); }
    if f.node.is_dir() { return Err(ENODEV); }
    if !keep_size && new_end as usize > f.node.size() {
        f.set_len(new_end as usize).map_err(|e| e.errno())?;
    }
    Ok(0)
}

fn getrusage_impl(p: &Process, who: i32, usage_ptr: u64, compat32: bool) -> Result<u64, i64> {
    if !matches!(who, 0 | -1 | 1) { return Err(EINVAL); }
    if usage_ptr == 0 { return Err(EFAULT); }
    let hz = crate::time::HZ.max(1);
    let (ticks, maxrss_kb, minflt) = match who {
        0 => (
            p.cpu_ticks.load(Ordering::Relaxed),
            (p.space.lock().resident as u64).saturating_mul(4),
            p.fault_count.load(Ordering::Relaxed),
        ),
        1 => {
            let tid = sched::current_tid();
            let t = sched::list().into_iter().find(|t| t.tid == tid).map(|t| t.ticks).unwrap_or(0);
            (t, (p.space.lock().resident as u64).saturating_mul(4), p.fault_count.load(Ordering::Relaxed))
        }
        _ => (0, 0, 0),
    };
    let utime_us = ticks.saturating_mul(1_000_000) / hz;
    let buf = encode_rusage(compat32, utime_us, 0, maxrss_kb, minflt);
    copy_out(p, usage_ptr, &buf)?;
    Ok(0)
}

fn splice_endpoint(obj: &Object) -> SpliceEndpoint {
    match obj {
        Object::Pipe(e) if !e.write => SpliceEndpoint::PipeRead,
        Object::Pipe(_e) => SpliceEndpoint::PipeWrite,
        Object::File(f) => SpliceEndpoint::File { writable: f.writable, is_dir: f.node.is_dir() },
        _ => SpliceEndpoint::Other,
    }
}

fn splice_impl(p: &Process, fd_in: u64, off_in_ptr: u64, fd_out: u64, off_out_ptr: u64, len: u64, flags: u32) -> Result<u64, i64> {
    let (h_in, h_out) = {
        let h = p.handles.lock();
        (h.get(fd_in as u32 as u64, RIGHT_READ).map_err(|_| EBADF)?,
         h.get(fd_out as u32 as u64, RIGHT_WRITE).map_err(|_| EBADF)?)
    };
    let in_ep = splice_endpoint(&h_in.obj);
    let out_ep = splice_endpoint(&h_out.obj);
    let read_off = |ep: SpliceEndpoint, ptr: u64| -> Result<Option<i64>, i64> {
        if ptr == 0 { return Ok(None); }
        if matches!(ep, SpliceEndpoint::PipeRead | SpliceEndpoint::PipeWrite) { return Ok(Some(0)); }
        let b = copy_in(p, ptr, 8)?;
        Ok(Some(i64::from_le_bytes(b[..8].try_into().unwrap())))
    };
    let off_in = read_off(in_ep, off_in_ptr)?;
    let off_out = read_off(out_ep, off_out_ptr)?;
    splice_validate(in_ep, off_in, out_ep, off_out, flags)?;
    if let (Object::Pipe(e_in), Object::Pipe(e_out)) = (&h_in.obj, &h_out.obj) {
        if Arc::ptr_eq(&e_in.pipe, &e_out.pipe) { return Err(EINVAL); }
    }
    if len == 0 { return Ok(0); }
    let max = len.min(MAX_IO) as usize;
    let nonblock = flags & SPLICE_F_NONBLOCK != 0;

    let data = match &h_in.obj {
        Object::Pipe(e) => {
            if nonblock && !e.nonblock.load(Ordering::Relaxed) {
                let empty = e.pipe.buf.lock().is_empty();
                if empty && !e.pipe.wclosed.load(Ordering::Acquire) { return Err(EAGAIN); }
            }
            pipe_read(e, max)?
        }
        Object::File(f) => {
            let chunk = max.min(PIPE_CAP);
            if let Some(off) = off_in {
                let positional = OpenFile {
                    node: f.node.clone(),
                    pos: crate::sync::SpinLock::new(off as usize),
                    writable: false,
                    path: f.path.clone(),
                    caller_uid: f.caller_uid,
                };
                positional.read(chunk).map_err(|e| e.errno())?
            } else {
                f.read(chunk).map_err(|e| e.errno())?
            }
        }
        _ => return Err(EINVAL),
    };
    if data.is_empty() { return Ok(0); }

    let written = match &h_out.obj {
        Object::Pipe(e) => {
            if nonblock && !e.nonblock.load(Ordering::Relaxed) {
                let full = e.pipe.buf.lock().len() >= PIPE_CAP;
                if full && !e.pipe.rclosed.load(Ordering::Acquire) { return Err(EAGAIN); }
            }
            pipe_write(p, e, &data)? as usize
        }
        Object::File(f) => {
            if let Some(off) = off_out {
                let positional = OpenFile {
                    node: f.node.clone(),
                    pos: crate::sync::SpinLock::new(off as usize),
                    writable: true,
                    path: f.path.clone(),
                    caller_uid: f.caller_uid,
                };
                positional.write(&data).map_err(|e| e.errno())?
            } else {
                f.write(&data).map_err(|e| e.errno())?
            }
        }
        _ => return Err(EINVAL),
    };

    if written > 0 {
        if let Some(off) = off_in {
            let new_off = off.saturating_add(written as i64);
            copy_out(p, off_in_ptr, &new_off.to_le_bytes())?;
        }
        if let Some(off) = off_out {
            let new_off = off.saturating_add(written as i64);
            copy_out(p, off_out_ptr, &new_off.to_le_bytes())?;
        }
    }
    Ok(written as u64)
}

fn xattr_node_path(p: &Process, path_ptr: u64, follow: bool) -> Result<Arc<fs::Node>, i64> {
    let path = if follow { path_at(p, AT_FDCWD as u64, path_ptr)? } else { path_at_nofollow(p, AT_FDCWD as u64, path_ptr)? };
    lookup_node(p, &path)
}

fn xattr_node_fd(p: &Process, fd: u64) -> Result<Arc<fs::Node>, i64> {
    let h = p.handles.lock().get(fd as u32 as u64, 0).map_err(|_| EBADF)?;
    let Object::File(file) = h.obj else { return Err(EOPNOTSUPP); };
    Ok(file.node.clone())
}

fn setxattr_impl(p: &Process, node: &Arc<fs::Node>, name_ptr: u64, val_ptr: u64, size: u64, flags: u32) -> Result<u64, i64> {
    let name = user_cstr(p, name_ptr)?;
    XattrStore::validate_name(&name)?;
    if flags & !(XATTR_CREATE | XATTR_REPLACE) != 0 || flags == (XATTR_CREATE | XATTR_REPLACE) {
        return Err(EINVAL);
    }
    if size > XATTR_SIZE_MAX as u64 { return Err(E2BIG); }
    if node.readonly { return Err(EPERM); }
    if p.uid != 0 && p.uid != node.uid { return Err(EPERM); }
    let val = if size == 0 {
        Vec::new()
    } else {
        if val_ptr == 0 { return Err(EFAULT); }
        copy_in(p, val_ptr, size)?
    };
    XATTRS.lock().set(node_ino(node), &name, val, flags)?;
    Ok(0)
}

fn getxattr_impl(p: &Process, node: &Arc<fs::Node>, name_ptr: u64, val_ptr: u64, size: u64) -> Result<u64, i64> {
    let name = user_cstr(p, name_ptr)?;
    let val = XATTRS.lock().get(node_ino(node), &name)?;
    if size == 0 { return Ok(val.len() as u64); }
    if val_ptr == 0 { return Err(EFAULT); }
    if val.len() as u64 > size { return Err(ERANGE); }
    if !val.is_empty() { copy_out(p, val_ptr, &val)?; }
    Ok(val.len() as u64)
}

fn listxattr_impl(p: &Process, node: &Arc<fs::Node>, list_ptr: u64, size: u64) -> Result<u64, i64> {
    let buf = XATTRS.lock().list(node_ino(node));
    if size == 0 { return Ok(buf.len() as u64); }
    if list_ptr == 0 { return Err(EFAULT); }
    if buf.len() as u64 > size { return Err(ERANGE); }
    if !buf.is_empty() { copy_out(p, list_ptr, &buf)?; }
    Ok(buf.len() as u64)
}

fn removexattr_impl(p: &Process, node: &Arc<fs::Node>, name_ptr: u64) -> Result<u64, i64> {
    let name = user_cstr(p, name_ptr)?;
    if node.readonly { return Err(EPERM); }
    if p.uid != 0 && p.uid != node.uid { return Err(EPERM); }
    XATTRS.lock().remove(node_ino(node), &name)?;
    Ok(0)
}

fn persist_sync() -> Result<u64, i64> {
    if !crate::fs::persist::mounted() { return Ok(0); }
    crate::fs::persist::sync().map(|_| 0).map_err(|e| {
        crate::kprintln!("HKOS_SYNC_FAILED: {}", e);
        match e {
            "disk full" => -28,
            "no volume" => -19,
            "transaction too large" => -27,
            "path conflict" => -17,
            "not a directory" => -20,
            "is a directory" => -21,
            "path missing" => -2,
            "invalid storage operation" => -22,
            "unsafe package index" => -1,
            "filesystem corrupt" => -117,
            _ => -5,
        }
    })
}

fn chown_node(p: &Process, node: &fs::Node, uid: u32, gid: u32) -> Result<u64, i64> {
    if p.uid != 0 { return Err(EPERM); }
    if (uid != u32::MAX && uid != node.uid) || (gid != u32::MAX && gid != node.gid) { return Err(-95); }
    Ok(0)
}

/// Zero and futex-wake the thread's CLONE_CHILD_CLEARTID word (pthread_join relies on it).
pub(crate) fn thread_cleanup(p: &Process, tid: u64) {
    let (addr, robust, compat32) = {
        let mut state = p.linux.lock();
        let Some(s) = state.as_mut() else { return; };
        let addr = s.clear_tids.iter().find(|e| e.0 == tid).map(|e| e.1);
        s.clear_tids.retain(|e| e.0 != tid);
        s.thread_names.retain(|e| e.0 != tid);
        s.suspend_masks.retain(|e| e.0 != tid);
        s.alt_stacks.retain(|e| e.0 != tid);
        let robust = s.robust_lists.iter().find(|e| e.0 == tid).map(|e| e.1);
        s.robust_lists.retain(|e| e.0 != tid);
        (addr, robust, s.compat32)
    };
    if let Some(head) = robust { recover_robust_list(p, tid, head, compat32); }
    if let Some(a) = addr {
        let cleared = p.space.lock().copy_out(a, &0u32.to_le_bytes());
        if cleared { crate::ipc::futex_wake(p.pid, a, 1); }
    }
}

// Bounded non-PI robust-list recovery. Never trust user list pointers or offsets.
fn recover_robust_list(p: &Process, tid: u64, head: u64, compat32: bool) {
    fn word(p: &Process, addr: u64, compat32: bool) -> Option<u64> {
        let bytes = copy_in(p, addr, if compat32 { 4 } else { 8 }).ok()?;
        abi::parse_robust_list_next(&bytes, compat32)
    }
    fn recover(p: &Process, tid: u64, node: u64, offset: i64, pending: bool) {
        if node == 0 || node & 1 != 0 { return; } // PI lists are not supported.
        let Some(addr) = node.checked_add_signed(offset) else { return; };
        let changed = p.space.lock().robust_owner_died(addr, tid as u32, pending);
        if changed == Some(true) { crate::ipc::futex_wake(p.pid, addr, 1); }
    }
    let head_size = if compat32 { 12 } else { 24 };
    let Ok(bytes) = copy_in(p, head, head_size) else { return; };
    let Some(layout) = abi::parse_robust_list_head(&bytes, compat32) else { return; };
    let mut node = layout.first;
    let offset = layout.futex_offset;
    let pending = layout.pending;
    for _ in 0..2048 {
        if node == 0 || node & !1 == head { break; }
        let next = word(p, node & !1, compat32);
        if node & !1 != pending & !1 { recover(p, tid, node, offset, false); }
        let Some(n) = next else { break; }; node = n;
    }
    if pending & !1 != head { recover(p, tid, pending, offset, true); }
}

/// Pop the oldest queued siginfo fields `(si_code, sender pid, sender uid, si_value)` for `sig`.
pub(crate) fn take_siginfo_fields(p: &Process, sig: u32) -> (i32, u32, u32, u64) {
    with(p, |s| s.rtq.iter().position(|e| e.0 == sig).map(|i| { let (_, c, pid, uid, v) = s.rtq.remove(i); (c, pid, uid, v) })).unwrap_or((0, 0, 0, 0))
}
/// siginfo for the delivery of `sig`: the oldest queued record for it, else a plain SI_USER one.
fn take_siginfo(p: &Process, sig: u32) -> [u8; abi::SIGINFO_SIZE] {
    let e = with(p, |s| s.rtq.iter().position(|e| e.0 == sig).map(|i| s.rtq.remove(i)));
    match e { Some((sig, code, pid, uid, v)) => abi::siginfo_value(sig, code, pid, uid, v), None => abi::siginfo(sig, 0, 0, 0) }
}
const RTQ_MAX: usize = 1024;
/// Send `sig` with its siginfo (code, sender pid, sender uid, value). Real-time signals (32..64)
/// queue every instance in order; standard ones keep the HKOS bounded count.
fn send_signal(target: u64, sig: u32, info: (i32, u32, u32, u64)) -> Result<u64, i64> {
    let t = process::get(target).ok_or(-3)?;
    if sig == 9 { process::kill(target).map_err(|_| -3)?; return Ok(0); }
    let handler = t.linux.lock().as_ref().map(|s| s.acts[sig as usize].handler);
    if sig == 18 { continue_process(&t); }
    if matches!(sig, 19 | 20 | 21 | 22) && (sig == 19 || handler == Some(0)) { stop_process(&t, sig); return Ok(0); }
    if handler.is_some_and(|h| h == 1 || (h == 0 && abi::default_ignored(sig))) { return Ok(0); }
    if let Some(st) = t.linux.lock().as_mut() {
        if st.rtq.len() >= RTQ_MAX { return Err(EAGAIN); }
        st.rtq.push((sig, info.0, info.1, info.2, info.3));
    }
    match sched::signal_process(target, sig) { Ok(()) => Ok(0), Err(true) => Err(EAGAIN), Err(false) => Err(-3) }
}

// ---- Job control --------------------------------------------------------------------------------
fn linux_procs() -> Vec<Arc<Process>> { process::list().into_iter().filter(|i| !i.exited).filter_map(|i| process::get(i.pid)).filter(|q| q.linux.lock().is_some()).collect() }
pub(crate) fn pgid_of(p: &Process) -> u64 { p.linux.lock().as_ref().map(|s| if s.pgid == 0 { p.pid } else { s.pgid }).unwrap_or(p.pid) }
pub(crate) fn sid_of(p: &Process) -> u64 { p.linux.lock().as_ref().map(|s| if s.sid == 0 { p.pid } else { s.sid }).unwrap_or(p.pid) }
/// Tell the parent a child stopped (CLD_STOPPED) or continued (CLD_CONTINUED), unless it asked not to (SA_NOCLDSTOP).
fn notify_parent(t: &Process, code: i32, sig: u32) {
    let Some(parent) = process::get(t.ppid) else { return };
    let nocldstop = parent.linux.lock().as_ref().is_some_and(|s| s.acts[17].flags & 1 != 0);
    if !nocldstop && parent.linux.lock().is_some() { let _ = send_signal(parent.pid, 17, (code, t.pid as u32, t.uid, sig as u64)); }
    parent.child_exit.wake_all();
}
fn stop_process(t: &Arc<Process>, sig: u32) {
    let first = t.linux.lock().as_mut().map(|s| if s.stopped == 0 { s.stopped = sig; s.report = Some(sig); true } else { false }).unwrap_or(false);
    if !first { return; }
    crate::kprintln!("HKOS_LINUX_JOB pid={} stopped signal={}", t.pid, sig);
    let _ = sched::signal_process(t.pid, 19); // a thread parks on its way back to user mode
    notify_parent(t, 5, sig);
}
fn continue_process(t: &Arc<Process>) {
    let was = t.linux.lock().as_mut().map(|s| if s.stopped != 0 { s.stopped = 0; s.report = Some(0xffff); true } else { false }).unwrap_or(false);
    if was { crate::kprintln!("HKOS_LINUX_JOB pid={} continued", t.pid); notify_parent(t, 6, 18); }
}
/// The current thread stays here while its process is stopped (until SIGCONT or SIGKILL).
fn park_while_stopped(p: &Arc<Process>) {
    loop {
        if sched::current_killed() { sched::exit_current(-9); }
        if p.linux.lock().as_ref().map(|s| s.stopped).unwrap_or(0) == 0 { return; }
        sched::sleep_ms(10);
    }
}
static JOBCTL: AtomicBool = AtomicBool::new(false);
fn start_jobctl() { if !JOBCTL.swap(true, Ordering::AcqRel) { sched::spawn_kernel("linux-jobctl", jobctl, 0, sched::PRIO_NORMAL); } }
/// Sends the console's ^C / ^Z / ^\ to the foreground process group (from task context, not the keyboard IRQ).
extern "C" fn jobctl(_: u64) {
    loop {
        sched::sleep_ms(15);
        let now = crate::time::uptime_ms();
        for q in linux_procs() {
            let fired = {
                let mut g = q.linux.lock();
                g.as_mut().map(|s| itimer_tick(&mut s.itimers, now)).unwrap_or([false; 3])
            };
            const SIGS: [u32; 3] = [14, 26, 27]; // SIGALRM, SIGVTALRM, SIGPROF
            for (idx, &f) in fired.iter().enumerate() {
                if f { let _ = send_signal(q.pid, SIGS[idx], (0x80, 0, 0, 0)); }
            }
        }
        if let Some(group) = crate::console::take_resize_group() {
            if crate::console::FG_PGRP.load(Ordering::Acquire) == group {
                for q in linux_procs().into_iter().filter(|q| pgid_of(q) == group) {
                    let _ = send_signal(q.pid, 28, (0x80, 0, 0, 0)); // SIGWINCH, SI_KERNEL
                }
            }
        }
        let event = crate::console::take_linux_job_signal();
        let g = event.map(|(g,_)| g).unwrap_or_else(|| crate::console::FG_PGRP.load(Ordering::Acquire));
        if g == 0 { continue; }
        let members: Vec<Arc<Process>> = linux_procs().into_iter().filter(|q| pgid_of(q) == g).collect();
        if members.is_empty() { crate::console::clear_linux_foreground(g); continue; }
        if let Some((_,sig)) = event { for q in members { let _ = send_signal(q.pid, sig, (0x80, 0, 0, 0)); } } // SI_KERNEL
    }
}
fn wait4(p: &Arc<Process>, sel: i64, statusp: u64, opts: u64, rusage: u64) -> Result<u64, i64> {
    if opts & !(1 | 2 | 8 | 0x4000_0000 | 0x8000_0000) != 0 { return Err(EINVAL); }
    let mut st = [0u8; 4];
    let pid = wait4_status(p, sel, opts, &mut st)?;
    if pid != 0 { if statusp != 0 { copy_out(p, statusp, &st)?; } if rusage != 0 { copy_out(p, rusage, &[0u8; 144])?; } }
    Ok(pid)
}
/// wait for a child selected like waitpid (pid, -1 any, 0 my group, -g group g); WUNTRACED (2) and
/// WCONTINUED (8) also report stops and continues. Returns 0 for WNOHANG with nothing to report.
fn wait4_status(p: &Arc<Process>, sel: i64, opts: u64, st: &mut [u8; 4]) -> Result<u64, i64> {
    let mine = pgid_of(p);
    loop {
        let kids: Vec<Arc<Process>> = process::list().into_iter().filter(|i| i.ppid == p.pid && i.pid != p.pid).filter_map(|i| process::get(i.pid))
            .filter(|c| match sel { s if s > 0 => c.pid == s as u64, -1 => true, 0 => pgid_of(c) == mine, g => pgid_of(c) == g.unsigned_abs() }).collect();
        if kids.is_empty() { return Err(-10); } // ECHILD
        for c in &kids {
            let rep = c.linux.lock().as_mut().and_then(|s| match s.report { Some(0xffff) if opts & 8 != 0 => s.report.take(), Some(x) if x != 0xffff && opts & 2 != 0 => s.report.take(), _ => None });
            if let Some(r) = rep { *st = if r == 0xffff { 0xffffu32 } else { (r << 8) | 0x7f }.to_le_bytes(); return Ok(c.pid); }
            if let Ok(Some((pid, code))) = process::wait_any(p, c.pid as i64, true) { *st = abi::wait_status(code).to_le_bytes(); return Ok(pid); }
        }
        if opts & 1 != 0 { return Ok(0); }
        if interrupted() { return Err(EINTR); }
        sched::sleep_ms(5); sched::reap();
    }
}

const CLONE_VM: u64 = 0x100; const CLONE_THREAD: u64 = 0x10000; const CLONE_SETTLS: u64 = 0x80000;
const CLONE_PARENT_SETTID: u64 = 0x100000; const CLONE_CHILD_CLEARTID: u64 = 0x200000; const CLONE_CHILD_SETTID: u64 = 0x1000000;
/// clone(flags, newsp, parent_tid, child_tid, tls). With CLONE_THREAD: a new thread sharing everything;
/// otherwise a new process with a copy-on-write copy of the address space (CLONE_VM|CLONE_VFORK as used by
/// posix_spawn also gets a copy, which keeps the success path correct).
fn fork_clone(p: &Arc<Process>, f: &TrapFrame, flags: u64, newsp: u64, ptid: u64, ctid: u64, tls: u64) -> Result<u64, i64> {
    if newsp != 0 && !vmm::in_user(newsp) { return Err(EFAULT); }
    if flags & CLONE_SETTLS != 0 && tls != 0 && !vmm::in_user(tls) { return Err(EFAULT); }
    let mut fr = *f; fr.rax = 0; if newsp != 0 { fr.rsp = newsp; }
    let tls = if flags & CLONE_SETTLS != 0 { Some(tls) } else { None };
    let caller_tid = sched::current_tid();
    let inherited_name = with(p, |s| s.thread_names.iter().find(|e| e.0 == caller_tid).map(|e| e.1));
    if flags & CLONE_THREAD != 0 {
        // Linux requires CLONE_SIGHAND and CLONE_VM for CLONE_THREAD.
        if flags & CLONE_VM == 0 || flags & 0x800 == 0 { return Err(EINVAL); }
        let pp = p.clone();
        let tid = process::add_thread_with(p, fr, true, tls, |tid| {
            let v = (tid as u32).to_le_bytes();
            if flags & CLONE_PARENT_SETTID != 0 && !pp.space.lock().copy_out(ptid, &v) { return Err(EFAULT); }
            if flags & CLONE_CHILD_SETTID != 0 && !pp.space.lock().copy_out(ctid, &v) { return Err(EFAULT); }
            if flags & CLONE_CHILD_CLEARTID != 0 { with(&pp, |s| s.clear_tids.push((tid, ctid))); }
            if let Some(name) = inherited_name { with(&pp, |s| s.thread_names.push((tid, name))); }
            Ok(())
        })?;
        return Ok(tid);
    }
    let inherited_alt = with(p, |s| s.alt_stacks.iter().find(|e| e.0 == caller_tid).map(|e| e.1));
    let child_space = p.space.lock().fork();
    crate::arch::smp::shootdown();
    let child_space = child_space.ok_or(ENOMEM)?;
    let handles = p.handles.lock().clone();
    let c = process::register(p.pid, &p.name, child_space, handles);
    let mut st = with(p, |s| s.clone()); st.clear_tids.clear(); st.robust_lists.clear(); st.thread_names.clear(); st.suspend_masks.clear(); st.alt_stacks.clear(); st.rtq.clear(); st.stopped = 0; st.report = None; st.pdeathsig = 0; st.itimers = [(0, 0); 3];
    st.pgid = pgid_of(p); st.sid = sid_of(p);
    c.set_linux_personality(st);
    let cc = c.clone();
    let r = process::add_thread_with(&c, fr, true, tls, |tid| {
        let v = (tid as u32).to_le_bytes();
        if flags & CLONE_CHILD_SETTID != 0 && !cc.space.lock().copy_out(ctid, &v) { return Err(EFAULT); }
        if flags & CLONE_CHILD_CLEARTID != 0 { with(&cc, |s| s.clear_tids.push((tid, ctid))); }
        if let Some(name) = inherited_name { with(&cc, |s| s.thread_names.push((tid, name))); }
        if let Some(alt) = inherited_alt { with(&cc, |s| s.alt_stacks.push((tid, alt))); }
        Ok(())
    });
    match r {
        Err(e) => { process::discard_unstarted(&c); Err(e) }
        Ok(tid) => {
            if flags & CLONE_PARENT_SETTID != 0 { let _ = p.space.lock().copy_out(ptid, &(tid as u32).to_le_bytes()); }
            crate::kprintln!("HKOS_LINUX_FORK parent={} child={}", p.pid, c.pid);
            Ok(c.pid)
        }
    }
}

/// /bin/sh is the HKOS shell; Linux programs that exec it get the installed POSIX shell (dash).
/// HKOS keeps its own /bin, so on merged-/usr distributions (Fedora, Arch, newer Debian) a missing
/// /bin/X or /sbin/X is looked up in /usr/bin or /usr/sbin, as their /bin -> usr/bin link would do.
fn linux_view(path: &str) -> String {
    if path == "/bin/sh" {
        for alt in ["/usr/bin/sh", "/bin/dash", "/usr/bin/dash", "/usr/bin/bash"] { if let Ok(r) = resolve(None, alt, true) { if fs::lookup(&r).is_ok() { return r; } } }
    }
    if path == "/usr/bin/sh" && fs::lookup(path).is_err() { for alt in ["/bin/dash", "/usr/bin/dash"] { if fs::lookup(alt).is_ok() { return String::from(alt); } } }
    if fs::lookup(path).is_err() {
        for (from, to) in [("/bin/", "/usr/bin/"), ("/sbin/", "/usr/sbin/"), ("/sbin/", "/usr/bin/")] {
            if let Some(rest) = path.strip_prefix(from) { let alt = alloc::format!("{}{}", to, rest); if let Ok(r) = resolve(None, &alt, true) { if fs::lookup(&r).is_ok() { return r; } } }
        }
    }
    String::from(path)
}

fn read_strv(p: &Process, mut ptr: u64) -> Result<Vec<String>, i64> {
    let mut v = Vec::new(); let mut total = 0usize;
    if ptr == 0 { return Ok(v); }
    let compat32 = with(p, |s| s.compat32);
    loop {
        let (w, step) = if compat32 {
            (u32::from_le_bytes(copy_in(p, ptr, 4)?[..4].try_into().unwrap()) as u64, 4u64)
        } else {
            (u64::from_le_bytes(copy_in(p, ptr, 8)?[..8].try_into().unwrap()), 8u64)
        };
        if w == 0 { return Ok(v); }
        let s = user_cstr(p, w)?; total += s.len() + 1;
        if v.len() >= 4096 || total > 120 * 1024 { return Err(-7); } // E2BIG
        v.push(s); ptr += step;
    }
}

/// execve: build the new image completely first; only then (point of no return) end the other
/// threads, close close-on-exec descriptors and swap the address space in place, keeping the pid.
fn execve(p: &Arc<Process>, f: &mut TrapFrame, path: String, argvp: u64, envp: u64) -> Result<u64, i64> {
    execve_with_fd(p, f, path, None, argvp, envp)
}

fn execve_with_fd(p: &Arc<Process>, f: &mut TrapFrame, path: String, fd_file: Option<Arc<fs::OpenFile>>, argvp: u64, envp: u64) -> Result<u64, i64> {
    let mut argv = read_strv(p, argvp)?; let env = read_strv(p, envp)?;
    if argv.is_empty() { argv.push(path.clone()); }
    let mut path = linux_view(&path);
    let mut exec_node: Option<alloc::sync::Arc<fs::Node>> = None;
    let mut head = [0u8; 4096];
    let mut head_len = 0usize;
    for depth in 0..3 {
        let node = if depth == 0 {
            if let Some(ref file) = fd_file {
                let mode = *file.node.mode.lock();
                let perm = if p.uid == 0 {
                    if mode & 0o111 != 0 { 1 } else { 0 }
                } else if p.uid == file.node.uid {
                    (mode >> 6) & 7
                } else if p.gid == file.node.gid {
                    (mode >> 3) & 7
                } else {
                    mode & 7
                };
                if perm & 1 == 0 || file.node.is_dir() { return Err(EACCES); }
                file.node.clone()
            } else {
                path = resolve(Some(p), &path, true)?;
                fs::access(&path, p.uid, p.gid, 1).map_err(|e| if e.errno() == ENOENT { ENOENT } else { EACCES })?;
                let n = fs::lookup(&path).map_err(|e| e.errno())?;
                if n.is_dir() { return Err(EACCES); }
                n
            }
        } else {
            path = resolve(Some(p), &path, true)?;
            fs::access(&path, p.uid, p.gid, 1).map_err(|e| if e.errno() == ENOENT { ENOENT } else { EACCES })?;
            let n = fs::lookup(&path).map_err(|e| e.errno())?;
            if n.is_dir() { return Err(EACCES); }
            n
        };
        head_len = fs::read_at_node(&node, 0, &mut head).map_err(|e| e.errno())?;
        if let Some((interp, arg)) = abi::shebang(&head[..head_len]) {
            if depth == 2 { return Err(-40); } // ELOOP
            let interp = linux_view(&interp);
            let mut nv = vec![interp.clone()]; if let Some(a) = arg { nv.push(a); } nv.push(path.clone()); nv.extend(argv.into_iter().skip(1));
            argv = nv; path = interp;
            continue;
        }
        exec_node = Some(node);
        break;
    }
    let node = exec_node.ok_or(ENOEXEC)?;
    let mut space = AddressSpace::new().ok_or(ENOMEM)?;
    space.mmap_next = 0x4000_0000;
    let (frame, mut st, tls_base, interp_name) = if head[..head_len].starts_with(b"\x7fELF\x01") {
        let image = match &node.kind {
            Kind::File(d) => d.lock().bytes.try_to_vec().map_err(|_| { space.destroy(); ENOMEM })?,
            Kind::Dir(_) => { space.destroy(); return Err(EACCES); }
        };
        match build32(&mut space, &path, &image, &argv, &env, p.uid, p.gid) {
            Ok((fr, st, tls, interp)) => (fr, st, tls, interp),
            Err(e) => { space.destroy(); return Err(e); }
        }
    } else {
        let img = abi::parse_from_header(&head[..head_len], node.size() as u64)
            .map_err(|_| { space.destroy(); ENOEXEC })?;
        if !abi::is_linux(&img) { space.destroy(); return Err(ENOEXEC); }
        match build_with(&mut space, &path, &img, &argv, &env, p.uid, p.gid, |sp, bias| map_image_node(sp, &node, &img, bias)) {
            Ok((fr, st)) => (fr, st, None, img.interp),
            Err(e) => { space.destroy(); return Err(e); }
        }
    };
    // ---- point of no return ----
    let me = sched::current_tid();
    if sched::kill_other_threads(p.pid, me) > 0 {
        for _ in 0..5000 { if sched::other_threads_alive(p.pid, me) == 0 { break; } sched::sleep_ms(1); }
    }
    // Never destroy an address space while a sibling may still be using it.
    if sched::other_threads_alive(p.pid, me) != 0 {
        space.destroy();
        return Err(EAGAIN);
    }
    let old = with(p, |s| s.clone());
    st.cwd = old.cwd; st.pgid = old.pgid; st.sid = old.sid; st.umask = old.umask;
    st.no_new_privs = old.no_new_privs; st.cap_bset = old.cap_bset; st.pdeathsig = old.pdeathsig;
    st.dumpable = old.dumpable; st.timer_slack_ns = old.timer_slack_ns; st.seccomp_mode = old.seccomp_mode; st.personality = old.personality;
    for (i, a) in old.acts.iter().enumerate() { if a.handler == 1 { st.acts[i].handler = 1; } } // ignored stays ignored
    { let mut t = p.handles.lock(); for fd in 0..256u64 { if old.cloexec[(fd / 64) as usize] & (1 << (fd % 64)) != 0 { let _ = t.remove(fd); } } }
    let root = space.root;
    let mut prev = core::mem::replace(&mut *p.space.lock(), space);
    sched::set_current_cr3(root); unsafe { crate::arch::cpu::set_cr3(root); }
    prev.destroy();
    p.set_linux_personality(st);
    let _ = sched::set_fs_base(tls_base.unwrap_or(0));
    let _ = sched::set_user_gs_base(tls_base.unwrap_or(0));
    crate::kprintln!("HKOS_LINUX_EXEC pid={} path={} interp={} via=execve", p.pid, path, interp_name.as_deref().unwrap_or("none"));
    *f = frame;
    Ok(0)
}

/// Deliver `sig` to the current Linux thread on its way back to user mode (called from sched with
/// the signal already dequeued and blocked). Builds a Linux rt_sigframe; rt_sigreturn undoes it.
pub fn deliver_signal(frame: &mut TrapFrame, sig: u32, old_mask: u128) {
    let Some(p) = process::current() else { return };
    let t = sched::current_tid();
    let (act, saved, alt) = with(&p, |s| {
        let m = s.suspend_masks.iter().find(|e| e.0 == t).map(|e| e.1);
        s.suspend_masks.retain(|e| e.0 != t);
        let alt = s.alt_stacks.iter().find(|e| e.0 == t).map(|e| e.1);
        (s.acts[sig as usize], m, alt)
    });
    let old_mask = saved.unwrap_or(old_mask);
    if matches!(sig, 19..=22) && act.handler == 0 { park_while_stopped(&p); sched::set_mask(old_mask); return; }
    if act.handler == 1 || (act.handler == 0 && abi::default_ignored(sig)) { sched::set_mask(old_mask); return; }
    if act.handler == 0 || act.flags & 0x0400_0000 == 0 || !vmm::in_user(act.restorer) {
        crate::kprintln!("HKOS_LINUX_SIGNAL pid={} name={} signal={} action=terminate", p.pid, p.name, sig);
        crate::syscall::kill_siblings_and_exit(p, -(sig as i64));
    }
    let r = abi::Regs { r8: frame.r8, r9: frame.r9, r10: frame.r10, r11: frame.r11, r12: frame.r12, r13: frame.r13, r14: frame.r14, r15: frame.r15,
        rdi: frame.rdi, rsi: frame.rsi, rbp: frame.rbp, rbx: frame.rbx, rdx: frame.rdx, rax: frame.rax, rcx: frame.rcx, rsp: frame.rsp, rip: frame.rip, rflags: frame.rflags };
    // The live FPU registers are this thread's user state (the kernel is soft-float and FPU state is
    // switched eagerly), so save them into the frame and give the handler a clean FPU.
    let mut fx = crate::arch::cpu::FpuState::new(); unsafe { fx.save(); }
    let mut img = fx.bytes().to_vec(); let xs = crate::arch::cpu::FpuState::uses_xsave();
    if xs { abi::mark_xstate(&mut img, crate::arch::cpu::xcr0()); }
    let use_alt = act.flags & SA_ONSTACK != 0
        && alt.is_some_and(|a| a.flags & SS_DISABLE == 0 && !on_sig_stack(frame.rsp, a));
    let stack_top = if use_alt { let a = alt.unwrap(); a.sp + a.size } else { frame.rsp };
    let (sp, uc, info, fp) = abi::sigframe_layout_fp(stack_top, crate::arch::cpu::FpuState::area_size() as u64);
    let alt_ok = !use_alt || alt.is_some_and(|a| sp >= a.sp && sp < a.sp + a.size);
    let si = take_siginfo(&p, sig);
    let ok = alt_ok && { let mut s = p.space.lock();
        s.copy_out(fp, &img) && s.copy_out(sp, &act.restorer.to_le_bytes()) && s.copy_out(uc, &abi::encode_ucontext_fp(&r, abi::mask_from_native(old_mask), fp, if xs { abi::UC_FP_XSTATE } else { 0 })) && s.copy_out(info, &si) };
    if ok {
        unsafe { crate::arch::cpu::FpuState::new().restore(); }
        if use_alt && alt.is_some_and(|a| a.flags & SS_AUTODISARM != 0) {
            with(&p, |s| s.alt_stacks.retain(|e| e.0 != t));
        }
    }
    if !ok { crate::kprintln!("HKOS_LINUX_SIGNAL pid={} signal={} action=terminate reason=bad-stack", p.pid, sig); crate::syscall::kill_siblings_and_exit(p, -(sig as i64)); }
    if act.flags & 0x8000_0000 != 0 { with(&p, |s| s.acts[sig as usize] = SigAct::default()); } // SA_RESETHAND
    let defer = if act.flags & 0x4000_0000 != 0 { 0 } else { 1 << sig };
    sched::set_mask(old_mask | abi::mask_to_native(act.mask) | defer);
    frame.rip = act.handler; frame.rdi = sig as u64; frame.rsi = info; frame.rdx = uc; frame.rsp = sp; frame.rax = 0;
}

fn sigreturn(p: &Arc<Process>, f: &mut TrapFrame) -> Result<u64, i64> {
    let b = copy_in(p, f.rsp, abi::UCONTEXT_SIZE as u64)?;
    let (r, mask) = abi::decode_ucontext(&b).ok_or(EFAULT)?;
    if !vmm::in_user(r.rip) { crate::syscall::kill_siblings_and_exit(p.clone(), -11); }
    // FPU: reload the image the frame points at (validated so XRSTOR cannot fault), or the init state.
    let fp = abi::ucontext_fpstate(&b).unwrap_or(0);
    let mut fx = crate::arch::cpu::FpuState::new();
    if fp != 0 {
        let n = crate::arch::cpu::FpuState::area_size();
        let ok = p.space.lock().copy_in(fp, fx.bytes_mut()) && abi::fpstate_loadable(&fx.bytes()[..n], crate::arch::cpu::FpuState::uses_xsave(), crate::arch::cpu::xcr0());
        if !ok { crate::kprintln!("HKOS_LINUX_SIGNAL pid={} action=terminate reason=bad-fpstate", p.pid); crate::syscall::kill_siblings_and_exit(p.clone(), -11); }
    }
    unsafe { fx.restore(); }
    f.r8 = r.r8; f.r9 = r.r9; f.r10 = r.r10; f.r11 = r.r11; f.r12 = r.r12; f.r13 = r.r13; f.r14 = r.r14; f.r15 = r.r15;
    f.rdi = r.rdi; f.rsi = r.rsi; f.rbp = r.rbp; f.rbx = r.rbx; f.rdx = r.rdx; f.rcx = r.rcx; f.rsp = r.rsp; f.rip = r.rip;
    f.rflags = (r.rflags & 0xCD5) | 0x202; // arithmetic flags + DF; IF on, IOPL 0
    sched::set_mask(abi::mask_to_native(mask));
    Ok(r.rax)
}

fn mmsghdr_layout(compat32: bool) -> (u64, u64) {
    if compat32 { (32, 28) } else { (64, 56) }
}

fn mmsghdr_entry_addr(msgvec: u64, index: u64, compat32: bool) -> Result<u64, i64> {
    if msgvec == 0 { return Err(EFAULT); }
    let (stride, _) = mmsghdr_layout(compat32);
    let off = index.checked_mul(stride).ok_or(EFAULT)?;
    let entry = msgvec.checked_add(off).ok_or(EFAULT)?;
    if !crate::mm::is_user_range(entry, stride) { return Err(EFAULT); }
    Ok(entry)
}

fn parse_mmsg_timespec(raw: &[u8], compat32: bool) -> Result<u64, i64> {
    let (sec, nsec) = if compat32 {
        if raw.len() < 8 { return Err(EINVAL); }
        (
            i32::from_le_bytes(raw[0..4].try_into().unwrap()) as i64,
            i32::from_le_bytes(raw[4..8].try_into().unwrap()) as i64,
        )
    } else {
        if raw.len() < 16 { return Err(EINVAL); }
        (
            i64::from_le_bytes(raw[0..8].try_into().unwrap()),
            i64::from_le_bytes(raw[8..16].try_into().unwrap()),
        )
    };
    if sec < 0 || !(0..1_000_000_000).contains(&nsec) {
        return Err(EINVAL);
    }
    Ok((sec as u64).saturating_mul(1000).saturating_add((nsec as u64) / 1_000_000))
}

fn ensure_socket_fd(p: &Process, fd: u64) -> Result<(), i64> {
    let h = p.handles.lock().get(fd, 0).map_err(|_| EBADF)?;
    if matches!(h.obj, Object::Socket(_)) { Ok(()) } else { Err(ENOTSOCK) }
}

fn sendmmsg_impl(p: &Arc<Process>, fd: u64, msgvec: u64, vlen_raw: u64, flags: u64) -> Result<u64, i64> {
    ensure_socket_fd(p, fd)?;
    let compat32 = with(p, |s| s.compat32);
    let (_, msg_len_off) = mmsghdr_layout(compat32);
    let vlen = (vlen_raw as u32 as u64).min(UIO_MAXIOV);
    if vlen == 0 { return Ok(0); }
    let mut sent = 0u64;
    for i in 0..vlen {
        let entry = match mmsghdr_entry_addr(msgvec, i, compat32) {
            Ok(a) => a,
            Err(e) => return if sent > 0 { Ok(sent) } else { Err(e) },
        };
        match crate::linux_net::dispatch(p, 46, [fd, entry, flags, 0, 0, 0]) {
            Some(Ok(len)) => {
                if let Err(e) = copy_out(p, entry + msg_len_off, &(len as u32).to_le_bytes()) {
                    return if sent > 0 { Ok(sent) } else { Err(e) };
                }
                sent += 1;
            }
            Some(Err(e)) => return if sent > 0 { Ok(sent) } else { Err(e) },
            None => return Err(ENOSYS),
        }
    }
    Ok(sent)
}

fn recvmmsg_impl(p: &Arc<Process>, fd: u64, msgvec: u64, vlen_raw: u64, flags: u64, timeout_ptr: u64) -> Result<u64, i64> {
    ensure_socket_fd(p, fd)?;
    let compat32 = with(p, |s| s.compat32);
    let (_, msg_len_off) = mmsghdr_layout(compat32);
    let timeout_ms = if timeout_ptr != 0 {
        let sz = if compat32 { 8 } else { 16 };
        let b = copy_in(p, timeout_ptr, sz)?;
        Some(parse_mmsg_timespec(&b, compat32)?)
    } else {
        None
    };
    let vlen = (vlen_raw as u32 as u64).min(UIO_MAXIOV);
    if vlen == 0 { return Ok(0); }
    let deadline = timeout_ms.map(|ms| crate::time::uptime_ms().saturating_add(ms));
    let mut recvd = 0u64;
    let mut cur_flags = flags;
    for i in 0..vlen {
        let entry = match mmsghdr_entry_addr(msgvec, i, compat32) {
            Ok(a) => a,
            Err(e) => return if recvd > 0 { Ok(recvd) } else { Err(e) },
        };
        let len = if let Some(dl) = deadline {
            loop {
                match crate::linux_net::dispatch(p, 47, [fd, entry, cur_flags | MSG_DONTWAIT, 0, 0, 0]) {
                    Some(Ok(len)) => break len,
                    Some(Err(EAGAIN)) => {
                        if recvd > 0 { return Ok(recvd); }
                        let now = crate::time::uptime_ms();
                        if now >= dl { return Err(EAGAIN); }
                        if interrupted() { return Err(EINTR); }
                        sched::sleep_ms((dl - now).min(5));
                    }
                    Some(Err(e)) => return if recvd > 0 { Ok(recvd) } else { Err(e) },
                    None => return Err(ENOSYS),
                }
            }
        } else {
            match crate::linux_net::dispatch(p, 47, [fd, entry, cur_flags, 0, 0, 0]) {
                Some(Ok(len)) => len,
                Some(Err(e)) => return if recvd > 0 { Ok(recvd) } else { Err(e) },
                None => return Err(ENOSYS),
            }
        };
        if let Err(e) = copy_out(p, entry + msg_len_off, &(len as u32).to_le_bytes()) {
            return if recvd > 0 { Ok(recvd) } else { Err(e) };
        }
        recvd += 1;
        if flags & MSG_WAITFORONE != 0 {
            cur_flags |= MSG_DONTWAIT;
        }
    }
    Ok(recvd)
}

fn prctl_state_op(st: &mut State, opt: u64, a1: u64, a2: u64, a3: u64, a4: u64) -> Result<u64, i64> {
    match opt {
        1 => { // PR_SET_PDEATHSIG
            if a1 > 64 { return Err(EINVAL); }
            st.pdeathsig = a1 as u32;
            Ok(0)
        }
        2 => Ok(st.pdeathsig as u64), // PR_GET_PDEATHSIG
        3 => Ok(st.dumpable as u64),  // PR_GET_DUMPABLE
        4 => { // PR_SET_DUMPABLE
            if a1 > 1 { return Err(EINVAL); }
            st.dumpable = a1 as u8;
            Ok(0)
        }
        23 => { // PR_CAPBSET_READ
            if a1 > CAP_LAST_CAP { return Err(EINVAL); }
            Ok((st.cap_bset >> a1) & 1)
        }
        29 => { // PR_SET_TIMERSLACK
            st.timer_slack_ns = if (a1 as i64) <= 0 { DEFAULT_TIMER_SLACK_NS } else { a1 };
            Ok(0)
        }
        30 => Ok(st.timer_slack_ns), // PR_GET_TIMERSLACK
        38 => { // PR_SET_NO_NEW_PRIVS
            if a1 != 1 || a2 != 0 || a3 != 0 || a4 != 0 { return Err(EINVAL); }
            st.no_new_privs = true;
            Ok(0)
        }
        39 => { // PR_GET_NO_NEW_PRIVS
            if a1 != 0 || a2 != 0 || a3 != 0 || a4 != 0 { return Err(EINVAL); }
            Ok(u64::from(st.no_new_privs))
        }
        _ => Err(EINVAL),
    }
}

fn seccomp_action_avail(action: u32) -> Result<u64, i64> {
    match action {
        SECCOMP_RET_KILL_PROCESS | SECCOMP_RET_KILL_THREAD | SECCOMP_RET_ALLOW => Ok(0),
        _ => Err(EOPNOTSUPP),
    }
}

fn seccomp_op(st: &mut State, op: u64, flags: u64, args: u64, action: Option<u32>) -> Result<u64, i64> {
    match op {
        SECCOMP_SET_MODE_STRICT => {
            if flags != 0 || args != 0 { return Err(EINVAL); }
            st.seccomp_mode = 1;
            Ok(0)
        }
        SECCOMP_SET_MODE_FILTER => {
            if flags & !0x3f != 0 { return Err(EINVAL); }
            if args == 0 { return Err(EFAULT); }
            Err(ENOSYS)
        }
        SECCOMP_GET_ACTION_AVAIL => {
            if flags != 0 { return Err(EINVAL); }
            seccomp_action_avail(action.ok_or(EFAULT)?)
        }
        SECCOMP_GET_NOTIF_SIZES => {
            if flags != 0 { return Err(EINVAL); }
            Err(ENOSYS)
        }
        _ => Err(EINVAL),
    }
}

fn seccomp_impl(p: &Process, op: u64, flags: u64, args: u64) -> Result<u64, i64> {
    let action = if op == SECCOMP_GET_ACTION_AVAIL && flags == 0 && args != 0 {
        let b = copy_in(p, args, 4)?;
        Some(u32::from_le_bytes(b[..4].try_into().unwrap()))
    } else {
        None
    };
    with(p, |s| seccomp_op(s, op, flags, args, action))
}

/// Boot-time QEMU check of Linux `fstat` and `statx` across all 9 `process::Object` variants.
pub(crate) fn fstat_selftest() -> bool {
    let Some(mut space) = AddressSpace::new() else { return false; };
    let buf_va: u64 = 0x40_0000;
    if space.add_vma(buf_va, crate::mm::PAGE, PROT_R | PROT_W).is_err() {
        space.destroy();
        return false;
    }
    let Ok(shm) = crate::ipc::ShmObject::create(8192) else {
        space.destroy();
        return false;
    };
    let shm_id = shm.id();
    let file = Arc::new(OpenFile {
        node: fs::anon_file(),
        pos: crate::sync::SpinLock::new(0),
        writable: false,
        path: String::from("/selftest-anon"),
        caller_uid: 0,
    });
    let (chan, _chan_peer) = crate::ipc::channel_pair();
    let (pipe_r, _pipe_w) = pipe_pair(false);
    let sock = crate::linux_net::dummy_socket();
    let special = crate::linux_tty::EventFd::new(0, false, false);
    let event = crate::events::EventObject::new(false, false);

    let mut handles = process::HandleTable::default();
    let objs = [
        Object::Console,
        Object::File(file.clone()),
        Object::Channel(chan),
        Object::Pipe(pipe_r),
        Object::Socket(sock),
        Object::Dev(2),
        Object::Special(special),
        Object::Shm(shm),
        Object::Event(event),
    ];
    for obj in objs {
        if handles.insert(Handle { obj, rights: RIGHT_READ | RIGHT_WRITE | RIGHT_DUP | RIGHT_TRANSFER }).is_err() {
            space.destroy();
            return false;
        }
    }

    let proc = process::register(0, "fstat-selftest", space, handles);
    let uid = proc.uid;
    let file_ino = node_ino(&file.node);
    let expected: [(u64, u32, u32, u32, u64, u64); 9] = [
        (1, abi::S_IFCHR | 0o620, 0, 5, 0, 136 << 8),
        (file_ino, abi::S_IFREG | 0o666, 0, 0, 0, 0),
        (2, abi::S_IFIFO | 0o600, 0, 0, 0, 0),
        (3, abi::S_IFIFO | 0o600, 0, 0, 0, 0),
        (4, abi::S_IFSOCK | 0o777, 0, 0, 0, 0),
        (12, abi::S_IFCHR | 0o666, 0, 0, 0, (1 << 8) | 9),
        (20, 0o600, uid, 5, 0, 0),
        (shm_id, abi::S_IFREG | 0o600, 0, 0, 8192, 0),
        (22, 0o600, 0, 0, 0, 0),
    ];

    let mut ok = true;
    for (fd, (ino, mode, euid, egid, size, rdev)) in expected.into_iter().enumerate() {
        let fd = fd as u64;
        ok &= fstat(&proc, fd, buf_va) == Ok(0);
        ok &= statx_fd(&proc, fd, buf_va + 256) == Ok(0);
        let Ok(st) = copy_in(&proc, buf_va, 144) else { ok = false; break; };
        let Ok(sx) = copy_in(&proc, buf_va + 256, 256) else { ok = false; break; };
        ok &= u64::from_le_bytes(st[8..16].try_into().unwrap()) == ino;
        ok &= u32::from_le_bytes(st[24..28].try_into().unwrap()) == mode;
        ok &= u32::from_le_bytes(st[28..32].try_into().unwrap()) == euid;
        ok &= u32::from_le_bytes(st[32..36].try_into().unwrap()) == egid;
        ok &= u64::from_le_bytes(st[40..48].try_into().unwrap()) == rdev;
        ok &= u64::from_le_bytes(st[48..56].try_into().unwrap()) == size;
        ok &= u32::from_le_bytes(sx[20..24].try_into().unwrap()) == euid;
        ok &= u32::from_le_bytes(sx[24..28].try_into().unwrap()) == egid;
        ok &= u16::from_le_bytes(sx[28..30].try_into().unwrap()) == mode as u16;
        ok &= u64::from_le_bytes(sx[32..40].try_into().unwrap()) == ino;
        ok &= u64::from_le_bytes(sx[40..48].try_into().unwrap()) == size;
    }
    ok &= fstat(&proc, 99, buf_va) == Err(EBADF);
    ok &= statx_fd(&proc, 99, buf_va + 256) == Err(EBADF);
    ok &= fstat(&proc, 0, 0x1000) == Err(EFAULT);
    ok &= statx_fd(&proc, 0, 0x1000) == Err(EFAULT);

    process::discard_unstarted(&proc);
    crate::kprintln!("{}", if ok { "HKOS_LINUX_FSTAT_OK" } else { "HKOS_LINUX_FSTAT_ERROR" });
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mock_links(full: &str) -> Result<Option<String>, i64> {
        Ok(match full {
            "/sandbox/sym_rel" => Some(String::from("sub/file")),
            "/sandbox/dir_sym" => Some(String::from("sub")),
            "/sandbox/sym_abs" => Some(String::from("/etc/passwd")),
            "/sandbox/sym_abs_inside" => Some(String::from("/inside")),
            "/sandbox/sym_esc" => Some(String::from("../../etc/passwd")),
            _ => None,
        })
    }

    #[test]
    fn openat2_resolve_no_symlinks_rejects_links_with_eloop() {
        assert_eq!(
            resolve_with_flags("/sandbox", "dir_sym/file", true, RESOLVE_NO_SYMLINKS, mock_links),
            Err(ELOOP)
        );
        assert_eq!(
            resolve_with_flags("/sandbox", "sym_rel", false, RESOLVE_NO_SYMLINKS, mock_links),
            Err(ELOOP)
        );
        assert_eq!(
            resolve_with_flags("/sandbox", "sub/file", true, RESOLVE_NO_SYMLINKS, mock_links),
            Ok(String::from("/sandbox/sub/file"))
        );
    }

    #[test]
    fn openat2_resolve_beneath_rejects_escapes_with_exdev() {
        assert_eq!(
            resolve_with_flags("/sandbox", "/etc/passwd", true, RESOLVE_BENEATH, mock_links),
            Err(EXDEV)
        );
        assert_eq!(
            resolve_with_flags("/sandbox", "../etc/passwd", true, RESOLVE_BENEATH, mock_links),
            Err(EXDEV)
        );
        assert_eq!(
            resolve_with_flags("/sandbox", "sub/../../etc", true, RESOLVE_BENEATH, mock_links),
            Err(EXDEV)
        );
        assert_eq!(
            resolve_with_flags("/sandbox", "sym_abs", true, RESOLVE_BENEATH, mock_links),
            Err(EXDEV)
        );
        assert_eq!(
            resolve_with_flags("/sandbox", "sym_esc", true, RESOLVE_BENEATH, mock_links),
            Err(EXDEV)
        );
        assert_eq!(
            resolve_with_flags("/sandbox", "sub/../file", true, RESOLVE_BENEATH, mock_links),
            Ok(String::from("/sandbox/file"))
        );
        assert_eq!(
            resolve_with_flags("/sandbox", "sym_rel", true, RESOLVE_BENEATH, mock_links),
            Ok(String::from("/sandbox/sub/file"))
        );
    }

    #[test]
    fn openat2_resolve_in_root_reroots_and_clamps_dotdot() {
        assert_eq!(
            resolve_with_flags("/sandbox", "/etc/passwd", true, RESOLVE_IN_ROOT, mock_links),
            Ok(String::from("/sandbox/etc/passwd"))
        );
        assert_eq!(
            resolve_with_flags("/sandbox", "/../../etc/passwd", true, RESOLVE_IN_ROOT, mock_links),
            Ok(String::from("/sandbox/etc/passwd"))
        );
        assert_eq!(
            resolve_with_flags("/sandbox", "../etc", true, RESOLVE_IN_ROOT, mock_links),
            Ok(String::from("/sandbox/etc"))
        );
        assert_eq!(
            resolve_with_flags("/sandbox", "sym_abs_inside", true, RESOLVE_IN_ROOT, mock_links),
            Ok(String::from("/sandbox/inside"))
        );
    }

    #[test]
    fn dispatch32_maps_thread_and_openat2_syscalls() {
        assert_eq!(translate_i386_syscall(224), Some(186)); // gettid
        assert_eq!(translate_i386_syscall(238), Some(200)); // tkill
        assert_eq!(translate_i386_syscall(270), Some(234)); // tgkill
        assert_eq!(translate_i386_syscall(436), Some(436)); // close_range
        assert_eq!(translate_i386_syscall(437), Some(437)); // openat2
    }

    #[test]
    fn dispatch32_maps_time64_syscalls() {
        assert_eq!(translate_i386_syscall(403), Some(228)); // clock_gettime64
        assert_eq!(translate_i386_syscall(407), Some(230)); // clock_nanosleep_time64
        assert_eq!(translate_i386_syscall(413), Some(270)); // pselect6_time64
        assert_eq!(translate_i386_syscall(414), Some(271)); // ppoll_time64
        assert_eq!(translate_i386_syscall(422), Some(202)); // futex_time64
    }

    #[test]
    fn x32_syscall_translation_maps_512_to_547() {
        assert_eq!(translate_x32_syscall(0), Some(0));
        assert_eq!(translate_x32_syscall(511), Some(511));
        assert_eq!(translate_x32_syscall(512), Some(13));  // rt_sigaction
        assert_eq!(translate_x32_syscall(513), Some(15));  // rt_sigreturn
        assert_eq!(translate_x32_syscall(514), Some(16));  // ioctl
        assert_eq!(translate_x32_syscall(515), Some(19));  // readv
        assert_eq!(translate_x32_syscall(516), Some(20));  // writev
        assert_eq!(translate_x32_syscall(517), Some(45));  // recvfrom
        assert_eq!(translate_x32_syscall(518), Some(46));  // sendmsg
        assert_eq!(translate_x32_syscall(519), Some(47));  // recvmsg
        assert_eq!(translate_x32_syscall(520), Some(59));  // execve
        assert_eq!(translate_x32_syscall(529), Some(247)); // waitid
        assert_eq!(translate_x32_syscall(534), Some(295)); // preadv
        assert_eq!(translate_x32_syscall(535), Some(296)); // pwritev
        assert_eq!(translate_x32_syscall(541), Some(54));  // setsockopt
        assert_eq!(translate_x32_syscall(542), Some(55));  // getsockopt
        assert_eq!(translate_x32_syscall(548), None);
    }

    #[test]
    fn msg_peek_pipe_peek_is_non_destructive() {
        let (r, w) = pipe_pair(true);
        w.pipe.buf.lock().extend(b"hello");
        assert_eq!(pipe_peek(&r, 3), Ok(b"hel".to_vec()));
        assert_eq!(pipe_peek(&r, 10), Ok(b"hello".to_vec()));
        assert_eq!(r.pipe.buf.lock().len(), 5);
        assert_eq!(pipe_read(&r, 2), Ok(b"he".to_vec()));
        assert_eq!(pipe_peek(&r, 10), Ok(b"llo".to_vec()));
        assert_eq!(pipe_read(&r, 10), Ok(b"llo".to_vec()));
        assert_eq!(pipe_peek(&r, 10), Err(EAGAIN));
        drop(w);
        assert_eq!(pipe_peek(&r, 10), Ok(Vec::new()));
    }

    #[test]
    fn dispatch32_maps_wave11_memfd_copy_file_range_statx() {
        assert_eq!(translate_i386_syscall(356), Some(319)); // memfd_create
        assert_eq!(translate_i386_syscall(377), Some(326)); // copy_file_range
        assert_eq!(translate_i386_syscall(383), Some(332)); // statx
    }

    #[test]
    fn memfd_create_node_supports_sealing_and_io() {
        let node = fs::anon_file();
        node.enable_sealing();
        assert_eq!(node.get_seals(), Some(0));
        let f = fs::OpenFile {
            node: node.clone(),
            pos: crate::sync::SpinLock::new(0),
            writable: true,
            path: String::from("/memfd:w11 (deleted)"),
            caller_uid: 0,
        };
        assert_eq!(f.write(b"hello"), Ok(5));
        assert_eq!(f.set_len(10), Ok(()));
        assert_eq!(node.size(), 10);
        f.seek(0);
        let mut buf = [0u8; 10];
        assert_eq!(f.read(&mut buf), Ok(10));
        assert_eq!(&buf[..5], b"hello");
        assert_eq!(&buf[5..], &[0u8; 5]);
        assert_eq!(node.add_seals(fs::F_SEAL_WRITE), Ok(()));
        assert_eq!(f.set_len(12), Err(fs::FsError::ReadOnly));
    }

    #[test]
    fn copy_file_range_overlap_and_copy_work() {
        assert!(copy_file_range_overlaps(true, 0, 4, 8));
        assert!(copy_file_range_overlaps(true, 4, 0, 8));
        assert!(!copy_file_range_overlaps(true, 0, 8, 8));
        assert!(!copy_file_range_overlaps(false, 0, 4, 8));
        assert!(!copy_file_range_overlaps(true, 0, 0, 0));

        let src = fs::OpenFile {
            node: fs::anon_file(),
            pos: crate::sync::SpinLock::new(0),
            writable: true,
            path: String::from("/memfd:src (deleted)"),
            caller_uid: 0,
        };
        let dst = fs::OpenFile {
            node: fs::anon_file(),
            pos: crate::sync::SpinLock::new(0),
            writable: true,
            path: String::from("/memfd:dst (deleted)"),
            caller_uid: 0,
        };
        assert_eq!(src.write(b"abcdef"), Ok(6));
        src.seek(2);
        let data = pread(&src, 2, 3).unwrap();
        assert_eq!(data, b"cde");
        assert_eq!(dst.write(&data), Ok(3));
        dst.seek(0);
        let mut out = [0u8; 3];
        assert_eq!(dst.read(&mut out), Ok(3));
        assert_eq!(&out, b"cde");
    }

    #[test]
    fn statx_fills_256_byte_layout() {
        let node = fs::anon_file();
        let f = fs::OpenFile {
            node: node.clone(),
            pos: crate::sync::SpinLock::new(0),
            writable: true,
            path: String::from("/memfd:sx (deleted)"),
            caller_uid: 0,
        };
        assert_eq!(f.write(b"0123456789"), Ok(10));
        node.set_mtime(1_700_000_000);
        let sx = statx_node(&node);
        assert_eq!(sx.len(), 256);
        assert_eq!(u32::from_le_bytes(sx[0..4].try_into().unwrap()), 0x7ff);
        assert_eq!(u32::from_le_bytes(sx[4..8].try_into().unwrap()), 4096);
        assert_eq!(u64::from_le_bytes(sx[40..48].try_into().unwrap()), 10);
        assert_eq!(u64::from_le_bytes(sx[48..56].try_into().unwrap()), 1);
        assert_eq!(u64::from_le_bytes(sx[112..120].try_into().unwrap()), 1_700_000_000);
    }

    fn test_state() -> State {
        State {
            compat32: false, tls_base: 0, brk_start: 0, brk: 0,
            cwd: String::from("/"), exe: String::from("/bin/test"), reported: Vec::new(), umask: 0o022,
            thread_names: Vec::new(), clear_tids: Vec::new(), robust_lists: Vec::new(),
            suspend_masks: Vec::new(), alt_stacks: Vec::new(), cloexec: [0; 4],
            acts: [SigAct::default(); 65], rtq: Vec::new(), cmdline: Vec::new(), environ: Vec::new(),
            pgid: 0, sid: 0, stopped: 0, report: None,
            no_new_privs: false, cap_bset: DEFAULT_CAP_BSET, pdeathsig: 0, dumpable: 1,
            timer_slack_ns: DEFAULT_TIMER_SLACK_NS, seccomp_mode: 0,
            cpu_affinity: u64::MAX, rlimits: default_rlimits(),
            personality: 0, itimers: [(0, 0); 3], membarrier_registered: 0,
        }
    }

    #[test]
    fn dispatch32_maps_wave12_mmsg_prctl_seccomp() {
        assert_eq!(translate_i386_syscall(172), Some(157)); // prctl
        assert_eq!(translate_i386_syscall(337), Some(299)); // recvmmsg
        assert_eq!(translate_i386_syscall(345), Some(307)); // sendmmsg
        assert_eq!(translate_i386_syscall(354), Some(317)); // seccomp
    }

    #[test]
    fn mmsghdr_bounds_and_timespec_validation() {
        assert_eq!(mmsghdr_layout(false), (64, 56));
        assert_eq!(mmsghdr_layout(true), (32, 28));
        assert_eq!(mmsghdr_entry_addr(0, 0, false), Err(EFAULT));
        assert_eq!(mmsghdr_entry_addr(0x1000_0000, u64::MAX, false), Err(EFAULT));
        assert_eq!(mmsghdr_entry_addr(0x0000_7fff_ffff_ffe0, 0, false), Err(EFAULT));
        assert_eq!(mmsghdr_entry_addr(0x4000_0000, 2, false), Ok(0x4000_0080));
        assert_eq!(mmsghdr_entry_addr(0x4000_0000, 2, true), Ok(0x4000_0040));

        let mut ts64 = [0u8; 16];
        ts64[0..8].copy_from_slice(&2i64.to_le_bytes());
        ts64[8..16].copy_from_slice(&500_000_000i64.to_le_bytes());
        assert_eq!(parse_mmsg_timespec(&ts64, false), Ok(2500));
        ts64[8..16].copy_from_slice(&1_000_000_000i64.to_le_bytes());
        assert_eq!(parse_mmsg_timespec(&ts64, false), Err(EINVAL));
        ts64[0..8].copy_from_slice(&(-1i64).to_le_bytes());
        ts64[8..16].copy_from_slice(&0i64.to_le_bytes());
        assert_eq!(parse_mmsg_timespec(&ts64, false), Err(EINVAL));

        let mut ts32 = [0u8; 8];
        ts32[0..4].copy_from_slice(&1i32.to_le_bytes());
        ts32[4..8].copy_from_slice(&250_000_000i32.to_le_bytes());
        assert_eq!(parse_mmsg_timespec(&ts32, true), Ok(1250));
    }

    #[test]
    fn prctl_wave12_state_transitions() {
        let mut st = test_state();
        assert_eq!(prctl_state_op(&mut st, 39, 0, 0, 0, 0), Ok(0));
        assert_eq!(prctl_state_op(&mut st, 38, 0, 0, 0, 0), Err(EINVAL));
        assert_eq!(prctl_state_op(&mut st, 38, 1, 1, 0, 0), Err(EINVAL));
        assert_eq!(prctl_state_op(&mut st, 38, 1, 0, 0, 0), Ok(0));
        assert_eq!(prctl_state_op(&mut st, 39, 0, 0, 0, 0), Ok(1));

        assert_eq!(prctl_state_op(&mut st, 23, 0, 0, 0, 0), Ok(1));
        assert_eq!(prctl_state_op(&mut st, 23, 40, 0, 0, 0), Ok(1));
        assert_eq!(prctl_state_op(&mut st, 23, 41, 0, 0, 0), Err(EINVAL));

        assert_eq!(prctl_state_op(&mut st, 2, 0, 0, 0, 0), Ok(0));
        assert_eq!(prctl_state_op(&mut st, 1, 15, 0, 0, 0), Ok(0));
        assert_eq!(prctl_state_op(&mut st, 2, 0, 0, 0, 0), Ok(15));
        assert_eq!(prctl_state_op(&mut st, 1, 65, 0, 0, 0), Err(EINVAL));

        assert_eq!(prctl_state_op(&mut st, 3, 0, 0, 0, 0), Ok(1));
        assert_eq!(prctl_state_op(&mut st, 4, 0, 0, 0, 0), Ok(0));
        assert_eq!(prctl_state_op(&mut st, 3, 0, 0, 0, 0), Ok(0));
        assert_eq!(prctl_state_op(&mut st, 4, 2, 0, 0, 0), Err(EINVAL));

        assert_eq!(prctl_state_op(&mut st, 30, 0, 0, 0, 0), Ok(DEFAULT_TIMER_SLACK_NS));
        assert_eq!(prctl_state_op(&mut st, 29, 123_456, 0, 0, 0), Ok(0));
        assert_eq!(prctl_state_op(&mut st, 30, 0, 0, 0, 0), Ok(123_456));
        assert_eq!(prctl_state_op(&mut st, 29, 0, 0, 0, 0), Ok(0));
        assert_eq!(prctl_state_op(&mut st, 30, 0, 0, 0, 0), Ok(DEFAULT_TIMER_SLACK_NS));
    }

    #[test]
    fn seccomp_honest_modes_and_errors() {
        let mut st = test_state();
        assert_eq!(seccomp_op(&mut st, SECCOMP_GET_ACTION_AVAIL, 0, 0x1000, Some(SECCOMP_RET_ALLOW)), Ok(0));
        assert_eq!(seccomp_op(&mut st, SECCOMP_GET_ACTION_AVAIL, 0, 0x1000, Some(SECCOMP_RET_KILL_PROCESS)), Ok(0));
        assert_eq!(seccomp_op(&mut st, SECCOMP_GET_ACTION_AVAIL, 0, 0x1000, Some(0x0005_0000)), Err(EOPNOTSUPP));
        assert_eq!(seccomp_op(&mut st, SECCOMP_GET_ACTION_AVAIL, 1, 0x1000, Some(SECCOMP_RET_ALLOW)), Err(EINVAL));

        assert_eq!(seccomp_op(&mut st, SECCOMP_SET_MODE_FILTER, 0, 0x1000, None), Err(ENOSYS));
        assert_eq!(seccomp_op(&mut st, SECCOMP_SET_MODE_FILTER, 0x80, 0x1000, None), Err(EINVAL));
        assert_eq!(seccomp_op(&mut st, SECCOMP_SET_MODE_FILTER, 0, 0, None), Err(EFAULT));

        assert_eq!(seccomp_op(&mut st, SECCOMP_SET_MODE_STRICT, 1, 0, None), Err(EINVAL));
        assert_eq!(seccomp_op(&mut st, SECCOMP_SET_MODE_STRICT, 0, 1, None), Err(EINVAL));
        assert_eq!(seccomp_op(&mut st, SECCOMP_SET_MODE_STRICT, 0, 0, None), Ok(0));
        assert_eq!(st.seccomp_mode, 1);
    }

    #[test]
    fn dispatch32_maps_wave13_xattr_and_flock() {
        assert_eq!(translate_i386_syscall(143), Some(73)); // flock
        for (i386_nr, x64_nr) in (226..=237).zip(188..=199) {
            assert_eq!(translate_i386_syscall(i386_nr), Some(x64_nr));
        }
    }

    #[test]
    fn xattr_store_crud_flags_and_bounds() {
        let mut store = XattrStore::new();
        let ino = 42;

        // Missing attribute / empty store returns ENODATA, list is empty.
        assert_eq!(store.get(ino, "user.missing"), Err(ENODATA));
        assert_eq!(store.remove(ino, "user.missing"), Err(ENODATA));
        assert!(store.list(ino).is_empty());

        // Invalid names & flags & oversized value.
        assert_eq!(store.set(ino, "", b"v".to_vec(), 0), Err(EINVAL));
        let too_long_name = "a".repeat(XATTR_NAME_MAX + 1);
        assert_eq!(store.set(ino, &too_long_name, b"v".to_vec(), 0), Err(ERANGE));
        assert_eq!(store.set(ino, "user.k", b"v".to_vec(), XATTR_CREATE | XATTR_REPLACE), Err(EINVAL));
        assert_eq!(store.set(ino, "user.k", b"v".to_vec(), 0x80), Err(EINVAL));
        assert_eq!(store.set(ino, "user.k", vec![0u8; XATTR_SIZE_MAX + 1], 0), Err(E2BIG));

        // XATTR_REPLACE on missing fails with ENODATA.
        assert_eq!(store.set(ino, "user.k", b"v1".to_vec(), XATTR_REPLACE), Err(ENODATA));

        // XATTR_CREATE succeeds, duplicate XATTR_CREATE fails with EEXIST.
        assert_eq!(store.set(ino, "user.k", b"v1".to_vec(), XATTR_CREATE), Ok(()));
        assert_eq!(store.set(ino, "user.k", b"v2".to_vec(), XATTR_CREATE), Err(EEXIST));

        // XATTR_REPLACE updates existing.
        assert_eq!(store.set(ino, "user.k", b"v2".to_vec(), XATTR_REPLACE), Ok(()));
        assert_eq!(store.get(ino, "user.k"), Ok(b"v2".to_vec()));

        // Second attribute & NUL-separated list.
        assert_eq!(store.set(ino, "user.a", b"va".to_vec(), 0), Ok(()));
        assert_eq!(store.list(ino), b"user.a\0user.k\0".to_vec());

        // Remove cleans up; second remove returns ENODATA.
        assert_eq!(store.remove(ino, "user.a"), Ok(()));
        assert_eq!(store.remove(ino, "user.a"), Err(ENODATA));
        assert_eq!(store.list(ino), b"user.k\0".to_vec());
        assert_eq!(store.remove(ino, "user.k"), Ok(()));
        assert!(store.list(ino).is_empty());
    }

    #[test]
    fn flock_validation_and_per_inode_locking() {
        assert_eq!(validate_flock_op(0), Err(EINVAL));
        assert_eq!(validate_flock_op(LOCK_NB), Err(EINVAL));
        assert_eq!(validate_flock_op(LOCK_SH | LOCK_EX), Err(EINVAL));
        assert_eq!(validate_flock_op(0x10 | LOCK_SH), Err(EINVAL));
        assert_eq!(validate_flock_op(LOCK_SH), Ok((LOCK_SH, false)));
        assert_eq!(validate_flock_op(LOCK_EX | LOCK_NB), Ok((LOCK_EX, true)));
        assert_eq!(validate_flock_op(LOCK_UN), Ok((LOCK_UN, false)));

        let node1 = fs::memory_file(Vec::new(), 0o644);
        let node2 = fs::memory_file(Vec::new(), 0o644);
        let o1 = 0x1001u64;
        let o2 = 0x1002u64;

        // Shared locks coexist; exclusive lock conflicts with other shared lock.
        assert_eq!(fs::flock_op(&node1, o1, LOCK_SH | LOCK_NB), Ok(()));
        assert_eq!(fs::flock_op(&node1, o2, LOCK_SH | LOCK_NB), Ok(()));
        assert_eq!(fs::flock_op(&node1, o2, LOCK_EX | LOCK_NB), Err(EAGAIN));

        // Different inode is independent.
        assert_eq!(fs::flock_op(&node2, o2, LOCK_EX | LOCK_NB), Ok(()));

        // Releasing o1 allows o2 to upgrade to LOCK_EX.
        assert_eq!(fs::flock_op(&node1, o1, LOCK_UN), Ok(()));
        assert_eq!(fs::flock_op(&node1, o2, LOCK_EX | LOCK_NB), Ok(()));
        assert_eq!(fs::flock_op(&node1, o1, LOCK_SH | LOCK_NB), Err(EAGAIN));

        // Release owner cleans up across all inodes.
        fs::flock_release_owner(o2);
        assert_eq!(fs::flock_op(&node1, o1, LOCK_EX | LOCK_NB), Ok(()));
        assert_eq!(fs::flock_op(&node2, o1, LOCK_EX | LOCK_NB), Ok(()));
        fs::flock_release_owner(o1);
    }

    #[test]
    fn fallocate_and_fadvise64_validation() {
        assert_eq!(fallocate_validate(0, 0, 4096), Ok((false, 4096)));
        assert_eq!(fallocate_validate(FALLOC_FL_KEEP_SIZE, 1024, 2048), Ok((true, 3072)));
        assert_eq!(fallocate_validate(2, 0, 4096), Err(EOPNOTSUPP));
        assert_eq!(fallocate_validate(0, 0, 0), Err(EINVAL));
        assert_eq!(fallocate_validate(0, u64::MAX, 1), Err(EINVAL));
        assert_eq!(fallocate_validate(0, 1u64 << 34, 1), Err(-27));

        for advice in 0..=5 {
            assert_eq!(fadvise64_validate(0, 4096, advice), Ok(()));
        }
        assert_eq!(fadvise64_validate(0, 4096, 6), Err(EINVAL));
        assert_eq!(fadvise64_validate(u64::MAX, 4096, 0), Err(EINVAL));
        assert_eq!(fadvise64_validate(0, u64::MAX, 0), Err(EINVAL));
    }

    #[test]
    fn dispatch32_maps_wave14_sched_prlimit_splice() {
        assert_eq!(translate_i386_syscall(241), Some(203)); // sched_setaffinity
        assert_eq!(translate_i386_syscall(242), Some(204)); // sched_getaffinity
        assert_eq!(translate_i386_syscall(340), Some(302)); // prlimit64
        assert_eq!(translate_i386_syscall(313), Some(275)); // splice
    }

    #[test]
    fn sched_affinity_bounded_by_online_cpus() {
        let mut st = test_state();
        // Online mask: CPUs 0 and 1 (0b11).
        let online = 0b11u64;
        assert_eq!(affinity_get_mask(st.cpu_affinity, online), 0b11);
        assert_eq!(affinity_set_mask(&mut st.cpu_affinity, 0b1110, online), Ok(0b10));
        assert_eq!(affinity_get_mask(st.cpu_affinity, online), 0b10);
        // Mask with no online CPUs fails with EINVAL and preserves prior mask.
        assert_eq!(affinity_set_mask(&mut st.cpu_affinity, 0b1100, online), Err(EINVAL));
        assert_eq!(st.cpu_affinity, 0b10);
    }

    #[test]
    fn prlimit64_soft_hard_validation_and_eperm() {
        let mut st = test_state();
        // Defaults: RLIMIT_STACK(3) = (STACK_SIZE, INF), RLIMIT_NOFILE(7) = (MAX_HANDLES, MAX_HANDLES)
        assert_eq!(prlimit_update(&mut st.rlimits, 3, None, false), Ok((STACK_SIZE, u64::MAX)));
        assert_eq!(prlimit_update(&mut st.rlimits, 16, None, true), Err(EINVAL));

        // soft > hard -> EINVAL
        assert_eq!(prlimit_update(&mut st.rlimits, 7, Some((200, 100)), true), Err(EINVAL));

        // Lowering soft/hard as unprivileged user succeeds and returns old limit.
        let max_h = process::MAX_HANDLES as u64;
        assert_eq!(prlimit_update(&mut st.rlimits, 7, Some((16, 64)), false), Ok((max_h, max_h)));
        assert_eq!(st.rlimits[7], (16, 64));

        // Raising hard limit as unprivileged user -> EPERM.
        assert_eq!(prlimit_update(&mut st.rlimits, 7, Some((16, 128)), false), Err(EPERM));
        assert_eq!(st.rlimits[7], (16, 64));

        // Raising hard limit as root succeeds.
        assert_eq!(prlimit_update(&mut st.rlimits, 7, Some((32, 128)), true), Ok((16, 64)));
        assert_eq!(st.rlimits[7], (32, 128));
    }

    #[test]
    fn getrusage_layouts_64_and_32() {
        let r64 = encode_rusage(false, 2_500_000, 1_000_250, 512, 9);
        assert_eq!(r64.len(), 144);
        assert_eq!(i64::from_le_bytes(r64[0..8].try_into().unwrap()), 2);
        assert_eq!(i64::from_le_bytes(r64[8..16].try_into().unwrap()), 500_000);
        assert_eq!(i64::from_le_bytes(r64[16..24].try_into().unwrap()), 1);
        assert_eq!(i64::from_le_bytes(r64[24..32].try_into().unwrap()), 250);
        assert_eq!(i64::from_le_bytes(r64[32..40].try_into().unwrap()), 512);
        assert_eq!(i64::from_le_bytes(r64[64..72].try_into().unwrap()), 9);

        let r32 = encode_rusage(true, 2_500_000, 1_000_250, 512, 9);
        assert_eq!(r32.len(), 72);
        assert_eq!(i32::from_le_bytes(r32[0..4].try_into().unwrap()), 2);
        assert_eq!(i32::from_le_bytes(r32[4..8].try_into().unwrap()), 500_000);
        assert_eq!(i32::from_le_bytes(r32[8..12].try_into().unwrap()), 1);
        assert_eq!(i32::from_le_bytes(r32[12..16].try_into().unwrap()), 250);
        assert_eq!(i32::from_le_bytes(r32[16..20].try_into().unwrap()), 512);
        assert_eq!(i32::from_le_bytes(r32[32..36].try_into().unwrap()), 9);
    }

    #[test]
    fn splice_requires_pipe_and_validates_offsets() {
        let file_ro = SpliceEndpoint::File { writable: false, is_dir: false };
        let file_rw = SpliceEndpoint::File { writable: true, is_dir: false };
        let dir = SpliceEndpoint::File { writable: false, is_dir: true };

        // Neither fd is a pipe -> EINVAL
        assert_eq!(splice_validate(file_ro, None, file_rw, None, 0), Err(EINVAL));
        // Pipe -> Pipe, Pipe -> File, File -> Pipe are valid
        assert_eq!(splice_validate(SpliceEndpoint::PipeRead, None, SpliceEndpoint::PipeWrite, None, 0), Ok(()));
        assert_eq!(splice_validate(SpliceEndpoint::PipeRead, None, file_rw, Some(128), SPLICE_F_NONBLOCK), Ok(()));
        assert_eq!(splice_validate(file_ro, Some(0), SpliceEndpoint::PipeWrite, None, SPLICE_F_MOVE), Ok(()));
        // Pipe with offset -> ESPIPE
        assert_eq!(splice_validate(SpliceEndpoint::PipeRead, Some(0), file_rw, None, 0), Err(ESPIPE));
        assert_eq!(splice_validate(file_ro, None, SpliceEndpoint::PipeWrite, Some(0), 0), Err(ESPIPE));
        // Negative file offset, directory, wrong pipe direction, or bad flags
        assert_eq!(splice_validate(file_ro, Some(-1), SpliceEndpoint::PipeWrite, None, 0), Err(EINVAL));
        assert_eq!(splice_validate(dir, None, SpliceEndpoint::PipeWrite, None, 0), Err(EINVAL));
        assert_eq!(splice_validate(SpliceEndpoint::PipeWrite, None, file_rw, None, 0), Err(EBADF));
        assert_eq!(splice_validate(SpliceEndpoint::PipeRead, None, file_ro, None, 0), Err(EBADF));
        assert_eq!(splice_validate(SpliceEndpoint::PipeRead, None, SpliceEndpoint::PipeWrite, None, 0x100), Err(EINVAL));
    }

    #[test]
    fn dispatch32_maps_wave15_ldso_syscalls() {
        assert_eq!(translate_i386_syscall(125), Some(10));  // mprotect
        assert_eq!(translate_i386_syscall(258), Some(218)); // set_tid_address
        assert_eq!(translate_i386_syscall(305), Some(267)); // readlinkat
        assert_eq!(translate_i386_syscall(386), Some(334)); // rseq
        assert_eq!(translate_i386_syscall(435), Some(435)); // clone3
        assert_eq!(translate_i386_syscall(439), Some(439)); // faccessat2
    }

    #[test]
    fn mprotect_validates_relro_and_rx_transitions() {
        // RELRO (PROT_R) and RX (PROT_R | PROT_X) and PROT_NONE
        assert_eq!(mprotect_validate(0x10000, 1, PROT_R as u64), Ok(Some((4096, PROT_R))));
        assert_eq!(mprotect_validate(0x10000, 4097, (PROT_R | PROT_X) as u64), Ok(Some((8192, PROT_R | PROT_X))));
        assert_eq!(mprotect_validate(0x10000, 4096, 0), Ok(Some((4096, 0))));
        assert_eq!(mprotect_validate(0x10000, 0, PROT_R as u64), Ok(None));
        // W^X, unaligned address, invalid prot bits, and length overflow
        assert_eq!(mprotect_validate(0x10000, 4096, (PROT_W | PROT_X) as u64), Err(EACCES));
        assert_eq!(mprotect_validate(0x10001, 4096, PROT_R as u64), Err(EINVAL));
        assert_eq!(mprotect_validate(0x10000, 4096, 0x8), Err(EINVAL));
        assert_eq!(mprotect_validate(0x10000, u64::MAX, PROT_R as u64), Err(EINVAL));
    }

    #[test]
    fn arch_prctl_validates_fs_gs_and_rejects_cet() {
        assert_eq!(arch_prctl_validate(ARCH_SET_FS, 0x7000_0000), Ok(()));
        assert_eq!(arch_prctl_validate(ARCH_SET_GS, 0x7000_1000), Ok(()));
        assert_eq!(arch_prctl_validate(ARCH_GET_FS, 0x7000_2000), Ok(()));
        assert_eq!(arch_prctl_validate(ARCH_GET_GS, 0x7000_2000), Ok(()));
        assert_eq!(arch_prctl_validate(ARCH_GET_FS, 0), Err(EFAULT));
        assert_eq!(arch_prctl_validate(ARCH_GET_GS, 0), Err(EFAULT));
        assert_eq!(arch_prctl_validate(ARCH_CET_STATUS, 0x7000_2000), Err(EINVAL));
        assert_eq!(arch_prctl_validate(0x9999, 0), Err(EINVAL));
    }

    #[test]
    fn robust_list_per_thread_storage_64_and_32() {
        let mut st = test_state();
        assert_eq!(set_robust_list_state(&mut st, 10, 0x1000, 12, false), Err(EINVAL));
        assert_eq!(set_robust_list_state(&mut st, 10, 0x1000, 24, true), Err(EINVAL));

        assert_eq!(set_robust_list_state(&mut st, 10, 0x1000, 24, false), Ok(0));
        assert_eq!(set_robust_list_state(&mut st, 11, 0x2000, 12, true), Ok(0));
        assert_eq!(get_robust_list_head(&st, 10), 0x1000);
        assert_eq!(get_robust_list_head(&st, 11), 0x2000);
        assert_eq!(get_robust_list_head(&st, 12), 0);

        // Replacing and clearing one thread leaves the other intact.
        assert_eq!(set_robust_list_state(&mut st, 10, 0x3000, 24, false), Ok(0));
        assert_eq!(get_robust_list_head(&st, 10), 0x3000);
        assert_eq!(set_robust_list_state(&mut st, 10, 0, 24, false), Ok(0));
        assert_eq!(get_robust_list_head(&st, 10), 0);
        assert_eq!(get_robust_list_head(&st, 11), 0x2000);
    }

    #[test]
    fn personality_capget_capset_and_itimer_helpers() {
        let mut p = 0u32;
        assert_eq!(personality_update(&mut p, u32::MAX as u64), 0);
        assert_eq!(personality_update(&mut p, 0x0008), 0);
        assert_eq!(personality_update(&mut p, u32::MAX as u64), 0x0008);

        assert_eq!(capget_encode(0x1234, 0, DEFAULT_CAP_BSET), Err(EINVAL));
        let (len1, out1) = capget_encode(LINUX_CAPABILITY_VERSION_1, 0, 0x15).unwrap();
        assert_eq!(len1, 12);
        assert_eq!(u32::from_le_bytes(out1[0..4].try_into().unwrap()), 0x15);
        assert_eq!(u32::from_le_bytes(out1[4..8].try_into().unwrap()), 0x15);
        let (len3, out3) = capget_encode(LINUX_CAPABILITY_VERSION_3, 1000, DEFAULT_CAP_BSET).unwrap();
        assert_eq!(len3, 24);
        assert!(out3[..24].iter().all(|&b| b == 0));

        let mut bad_cap = [0u8; 24];
        bad_cap[0..4].copy_from_slice(&1u32.to_le_bytes()); // eff without perm
        assert_eq!(capset_validate(LINUX_CAPABILITY_VERSION_3, true, DEFAULT_CAP_BSET, &bad_cap), Err(EPERM));
        bad_cap[4..8].copy_from_slice(&1u32.to_le_bytes());
        assert_eq!(capset_validate(LINUX_CAPABILITY_VERSION_3, false, DEFAULT_CAP_BSET, &bad_cap), Err(EPERM));
        assert_eq!(capset_validate(LINUX_CAPABILITY_VERSION_3, true, DEFAULT_CAP_BSET, &bad_cap), Ok(()));
        assert_eq!(capset_validate(LINUX_CAPABILITY_VERSION_3, false, DEFAULT_CAP_BSET, &[0u8; 24]), Ok(()));

        let mut timers = [(0u64, 0u64); 3];
        let old = itimer_set(&mut timers, 0, 1000, 250, 500);
        assert_eq!(old, (0, 0));
        assert_eq!(itimer_get(&timers, 0, 1200), (250, 300));
        assert_eq!(itimer_tick(&mut timers, 1499), [false, false, false]);
        assert_eq!(itimer_tick(&mut timers, 1500), [true, false, false]);
        assert_eq!(itimer_get(&timers, 0, 1500), (250, 250));
        let raw = encode_itimerval(250, 1500);
        assert_eq!(parse_itimerval(&raw), Ok((250, 1500)));
    }

    #[test]
    fn dispatch32_and_x32_map_w16_syscalls() {
        assert_eq!(translate_i386_syscall(163), Some(25));  // mremap
        assert_eq!(translate_i386_syscall(144), Some(26));  // msync
        assert_eq!(translate_i386_syscall(218), Some(27));  // mincore
        assert_eq!(translate_i386_syscall(219), Some(28));  // madvise
        assert_eq!(translate_i386_syscall(29), Some(34));   // pause
        assert_eq!(translate_i386_syscall(27), Some(37));   // alarm
        assert_eq!(translate_i386_syscall(118), Some(74));  // fsync
        assert_eq!(translate_i386_syscall(148), Some(75));  // fdatasync
        assert_eq!(translate_i386_syscall(92), Some(76));   // truncate
        assert_eq!(translate_i386_syscall(93), Some(77));   // ftruncate
        assert_eq!(translate_i386_syscall(60), Some(95));   // umask
        assert_eq!(translate_i386_syscall(57), Some(109));  // setpgid
        assert_eq!(translate_i386_syscall(65), Some(111));  // getpgrp
        assert_eq!(translate_i386_syscall(66), Some(112));  // setsid
        assert_eq!(translate_i386_syscall(205), Some(115)); // getgroups32
        assert_eq!(translate_i386_syscall(206), Some(116)); // setgroups32
        assert_eq!(translate_i386_syscall(208), Some(117)); // setresuid32
        assert_eq!(translate_i386_syscall(209), Some(118)); // getresuid32
        assert_eq!(translate_i386_syscall(210), Some(119)); // setresgid32
        assert_eq!(translate_i386_syscall(211), Some(120)); // getresgid32
        assert_eq!(translate_i386_syscall(132), Some(121)); // getpgid
        assert_eq!(translate_i386_syscall(215), Some(122)); // setfsuid32
        assert_eq!(translate_i386_syscall(216), Some(123)); // setfsgid32
        assert_eq!(translate_i386_syscall(147), Some(124)); // getsid
        assert_eq!(translate_i386_syscall(184), Some(125)); // capget
        assert_eq!(translate_i386_syscall(185), Some(126)); // capset
        assert_eq!(translate_i386_syscall(176), Some(127)); // rt_sigpending
        assert_eq!(translate_i386_syscall(421), Some(128)); // rt_sigtimedwait_time64
        assert_eq!(translate_i386_syscall(179), Some(130)); // rt_sigsuspend
        assert_eq!(translate_i386_syscall(136), Some(135)); // personality
        assert_eq!(translate_i386_syscall(96), Some(140));  // getpriority
        assert_eq!(translate_i386_syscall(97), Some(141));  // setpriority
        assert_eq!(translate_i386_syscall(150), Some(149)); // mlock
        assert_eq!(translate_i386_syscall(151), Some(150)); // munlock
        assert_eq!(translate_i386_syscall(152), Some(151)); // mlockall
        assert_eq!(translate_i386_syscall(153), Some(152)); // munlockall
        assert_eq!(translate_i386_syscall(36), Some(162));  // sync
        assert_eq!(translate_i386_syscall(74), Some(170));  // sethostname
        assert_eq!(translate_i386_syscall(121), Some(171)); // setdomainname
        assert_eq!(translate_i386_syscall(412), Some(280)); // utimensat_time64
        assert_eq!(translate_i386_syscall(344), Some(306)); // syncfs

        // Struct-incompatible i386 syscalls must NOT be forwarded blindly.
        assert_eq!(translate_i386_syscall(99), None);  // statfs (32-bit struct)
        assert_eq!(translate_i386_syscall(100), None); // fstatfs (32-bit struct)
        assert_eq!(translate_i386_syscall(116), None); // sysinfo (32-bit struct)
        assert_eq!(translate_i386_syscall(43), None);  // times (32-bit struct)
        assert_eq!(translate_i386_syscall(105), None); // getitimer (32-bit timeval)
        assert_eq!(translate_i386_syscall(104), None); // setitimer (32-bit timeval)
        assert_eq!(translate_i386_syscall(186), None); // sigaltstack (32-bit stack_t)

        // x32 ABI-specific >= 512 mappings
        assert_eq!(translate_x32_syscall(522), Some(127)); // rt_sigpending
        assert_eq!(translate_x32_syscall(523), Some(128)); // rt_sigtimedwait
        assert_eq!(translate_x32_syscall(525), Some(131)); // sigaltstack
        assert_eq!(translate_x32_syscall(537), Some(299)); // recvmmsg
        assert_eq!(translate_x32_syscall(538), Some(307)); // sendmmsg
        assert_eq!(translate_x32_syscall(545), Some(322)); // execveat
    }

    #[test]
    fn w18_realapps_syscall_translations_and_helpers() {
        // i386 translations for eventfd, timerfd, signalfd, epoll_pwait2, pidfd_getfd, membarrier, getrandom
        assert_eq!(translate_i386_syscall(321), Some(282)); // signalfd
        assert_eq!(translate_i386_syscall(322), Some(283)); // timerfd_create
        assert_eq!(translate_i386_syscall(323), Some(284)); // eventfd
        assert_eq!(translate_i386_syscall(327), Some(289)); // signalfd4
        assert_eq!(translate_i386_syscall(355), Some(318)); // getrandom
        assert_eq!(translate_i386_syscall(375), Some(324)); // membarrier
        assert_eq!(translate_i386_syscall(438), Some(438)); // pidfd_getfd
        assert_eq!(translate_i386_syscall(441), Some(441)); // epoll_pwait2

        // x32 pass-through (< 512)
        for nr in [282, 283, 284, 286, 287, 289, 318, 324, 438, 441] {
            assert_eq!(translate_x32_syscall(nr), Some(nr));
        }

        // membarrier registration & validation
        let mut reg = 0u32;
        assert_eq!(membarrier_exec(&mut reg, MEMBARRIER_CMD_QUERY, 0), Ok(MEMBARRIER_SUPPORTED_MASK as u64));
        assert_eq!(membarrier_exec(&mut reg, MEMBARRIER_CMD_QUERY, 1), Err(EINVAL));
        assert_eq!(membarrier_exec(&mut reg, MEMBARRIER_CMD_GLOBAL, 0), Ok(0));
        assert_eq!(membarrier_exec(&mut reg, MEMBARRIER_CMD_PRIVATE_EXPEDITED, 0), Err(EPERM));
        assert_eq!(membarrier_exec(&mut reg, MEMBARRIER_CMD_REGISTER_PRIVATE_EXPEDITED, 0), Ok(0));
        assert_eq!(membarrier_exec(&mut reg, MEMBARRIER_CMD_PRIVATE_EXPEDITED, 0), Ok(0));
        assert_eq!(membarrier_exec(&mut reg, MEMBARRIER_CMD_PRIVATE_EXPEDITED_SYNC_CORE, 0), Err(EPERM));
        assert_eq!(membarrier_exec(&mut reg, MEMBARRIER_CMD_REGISTER_PRIVATE_EXPEDITED_SYNC_CORE, 0), Ok(0));
        assert_eq!(membarrier_exec(&mut reg, MEMBARRIER_CMD_PRIVATE_EXPEDITED_SYNC_CORE, 0), Ok(0));
        assert_eq!(membarrier_exec(&mut reg, 0x1000, 0), Err(EINVAL));

        // 64-bit and 32-bit itimerspec encoding round-trip
        let raw64 = encode_itimerspec(1_500_000_000, 2_250_000_000);
        assert_eq!(parse_timespec_ns(&raw64[0..16]), Ok(1_500_000_000));
        assert_eq!(parse_timespec_ns(&raw64[16..32]), Ok(2_250_000_000));
        let raw32 = encode_itimerspec32(1_500_000_000, 2_250_000_000);
        assert_eq!(parse_timespec32_ns(&raw32[0..8]), Ok(1_500_000_000));
        assert_eq!(parse_timespec32_ns(&raw32[8..16]), Ok(2_250_000_000));
    }
}

