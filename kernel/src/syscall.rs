// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! System call ABI. Number in RAX; arguments in RDI, RSI, RDX, R10, R8, R9;
//! result in RAX (negative values are -errno). Every user pointer is
//! validated against the caller's VMAs and copied through the kernel.
use crate::arch::idt::TrapFrame;
use crate::process::{self, Handle, Object, RIGHT_DUP, RIGHT_READ, RIGHT_TRANSFER, RIGHT_WRITE};
use crate::sched;
use alloc::{string::String, vec, vec::Vec};
use core::fmt::Write;

pub const EPERM: i64 = -1; pub const ENOENT: i64 = -2; pub const ESRCH: i64 = -3; pub const EINTR: i64 = -4; pub const EIO: i64 = -5;
pub const ENOEXEC: i64 = -8; pub const EBADF: i64 = -9; pub const ECHILD: i64 = -10; pub const EAGAIN: i64 = -11; pub const ENOMEM: i64 = -12;
pub const EFAULT: i64 = -14; pub const EEXIST: i64 = -17; pub const ENOTDIR: i64 = -20; pub const EISDIR: i64 = -21; pub const EINVAL: i64 = -22; pub const ETIMEDOUT: i64 = -110;
pub const EDEADLK: i64 = -35; pub const EMFILE: i64 = -24; pub const EPIPE: i64 = -32; pub const ENOSPC: i64 = -28; pub const ENOSYS: i64 = -38;

pub mod nr {
    pub const EXIT: u64 = 0; pub const WRITE: u64 = 1; pub const READ: u64 = 2; pub const YIELD: u64 = 3; pub const GETPID: u64 = 4;
    pub const SLEEP_MS: u64 = 5; pub const MMAP: u64 = 6; pub const MUNMAP: u64 = 7; pub const OPEN: u64 = 8; pub const CLOSE: u64 = 9;
    pub const SPAWN: u64 = 10; pub const WAIT: u64 = 11; pub const FUTEX_WAIT: u64 = 12; pub const FUTEX_WAKE: u64 = 13;
    pub const CHANNEL_CREATE: u64 = 14; pub const CHANNEL_SEND: u64 = 15; pub const CHANNEL_RECV: u64 = 16; pub const CLOCK_MS: u64 = 17;
    pub const THREAD_CREATE: u64 = 18; pub const THREAD_EXIT: u64 = 19; pub const FORK: u64 = 20; pub const READDIR: u64 = 21;
    pub const SYSINFO: u64 = 22; pub const PS: u64 = 23; pub const KILL: u64 = 24; pub const MKDIR: u64 = 25; pub const UNLINK: u64 = 26;
    pub const DUP: u64 = 27; pub const GETTID: u64 = 28; pub const POWER: u64 = 29; pub const LOG: u64 = 30; pub const SEEK: u64 = 31;
    pub const RAW_INPUT: u64 = 32; pub const SYNC: u64 = 33;
    pub const NET_INFO: u64 = 34; pub const NET_PING: u64 = 35; pub const NET_RESOLVE: u64 = 36;
    pub const TCP_CONNECT: u64 = 37; pub const TCP_SEND: u64 = 38; pub const TCP_RECV: u64 = 39; pub const TCP_CLOSE: u64 = 40;
    pub const GETRANDOM: u64 = 41; pub const AUDIT_READ: u64 = 42; pub const SECINFO: u64 = 43; pub const DEVINFO: u64 = 44;
    pub const SIGACTION: u64 = 45; pub const SIGRETURN: u64 = 46; pub const SIGNAL: u64 = 47; pub const SET_FS_BASE: u64 = 48;
    pub const SIGPROCMASK: u64 = 49; pub const SIGPENDING: u64 = 50;
    pub const PI_LOCK: u64 = 51; pub const PI_UNLOCK: u64 = 52; pub const SETPRIO: u64 = 53; pub const GETPRIO: u64 = 54;
    pub const MMAP_FILE: u64 = 55; pub const MSYNC: u64 = 56; pub const MEMINFO: u64 = 57; pub const MEMWAIT: u64 = 58; pub const SETMEMQUOTA: u64 = 59;
    pub const FSCK: u64 = 60; pub const CHMOD: u64 = 61; pub const STAT: u64 = 62; pub const QUOTA: u64 = 63; pub const INDEX: u64 = 64; pub const SNAPSHOT: u64 = 65; pub const DRIVES: u64 = 66; pub const TIME_UNIX: u64 = 67; pub const NET_PING6: u64 = 68;
    pub const NET_RESOLVE6: u64 = 69; pub const TCP_CONNECT6: u64 = 70; pub const NET_QUERY: u64 = 71; pub const NET_LOOKUP: u64 = 72; pub const NET_SETTINGS_SET: u64 = 73; pub const NET_TRACE: u64 = 74; pub const SYMLINK: u64 = 75; pub const RENAME_FILE: u64 = 76; pub const GETUID: u64 = 77; pub const COPY_FILE: u64 = 78; pub const PIPE_CREATE: u64 = 79; pub const DUP2: u64 = 80; pub const SPAWN_REDIRECTED: u64 = 81; pub const WAIT_POLL: u64 = 82; pub const CONSOLE_INTERRUPT_GENERATION: u64 = 83;
    pub const SHM_CREATE: u64 = 95; pub const SHM_MAP: u64 = 96; pub const EVENT_CREATE: u64 = 97; pub const EVENT_CTL: u64 = 98;
    pub const SET_AFFINITY: u64 = 99; pub const GET_AFFINITY: u64 = 100; pub const SET_SCHED_POLICY: u64 = 101; pub const GET_SCHED_POLICY: u64 = 102;
    pub const KERNEL_EVENTS: u64 = 103; pub const KERNEL_MODULES: u64 = 104; pub const KERNEL_TOPOLOGY: u64 = 105; pub const SLEEP_NS: u64 = 106;
    pub const DRIVER_CTL: u64 = 107;
}

const MAX_IO: usize = 1 << 20;

/// Path argument: also accepts drive-letter paths such as `D:\\Users\\a.txt`.
fn user_path(p: &process::Process, ptr: u64, len: u64) -> Result<String, i64> {
    let s = user_str(p, ptr, len)?;
    if s.as_bytes().get(1) == Some(&b':') { let drives = crate::fs::foreign::drives(); return hkos_kernel::drive_letters::translate(&s, &drives).ok_or(if hkos_kernel::drive_letters::unavailable(&s, &drives) { -19 } else { ENOENT }); }
    Ok(s)
}
fn user_str(p: &process::Process, ptr: u64, len: u64) -> Result<String, i64> {
    if len > 4096 { return Err(EINVAL); }
    let mut b = vec![0u8; len as usize];
    if !p.space.lock().copy_in(ptr, &mut b) { return Err(EFAULT); }
    String::from_utf8(b).map_err(|_| EINVAL)
}
pub(crate) fn copy_in(p: &process::Process, ptr: u64, len: u64) -> Result<Vec<u8>, i64> {
    if len as usize > MAX_IO { return Err(EINVAL); }
    let mut b = vec![0u8; len as usize];
    if !p.space.lock().copy_in(ptr, &mut b) { return Err(EFAULT); }
    Ok(b)
}
pub(crate) fn copy_out(p: &process::Process, ptr: u64, data: &[u8]) -> Result<(), i64> {
    if p.space.lock().copy_out(ptr, data) { Ok(()) } else { Err(EFAULT) }
}

pub fn dispatch_frame(f: &mut TrapFrame) {
    if !f.from_user() { f.rax = EPERM as u64; return; }
    crate::arch::cpu::enable_interrupts();
    let cur = process::current();
    let linux = cur.as_ref().is_some_and(|p| p.linux.lock().is_some());
    let windows32 = cur.as_ref().is_some_and(|p| p.windows32.lock().is_some());
    // Dispatch against the same process whose personality was checked.
    // Other ABIs still acquire their own reference and can exit without returning.
    let result = if let Some(p) = cur.filter(|p| !windows32 && p.windows.lock().is_some()) {
        crate::windows::dispatch(f,p)
    } else if windows32 { crate::windows32::dispatch(f) }
    else if linux { crate::linux::dispatch(f) }
    else { dispatch(f) };
    let r = match result { Ok(v) => v as i64, Err(e) => e };
    f.rax = r as u64;
    crate::arch::cpu::disable_interrupts();
}

fn dispatch(f: &mut TrapFrame) -> Result<u64, i64> {
    let (n, a0, a1, a2, a3, a4) = (f.rax, f.rdi, f.rsi, f.rdx, f.r10, f.r8);
    let p = process::current().ok_or(ESRCH)?;
    p.syscall_count.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    match n {
        nr::EXIT => kill_siblings_and_exit(p, a0 as i64),
        nr::THREAD_EXIT => { drop(p); sched::exit_current(a0 as i64) }
        nr::WRITE => {
            let data = copy_in(&p, a1, a2)?;
            let h = p.handles.lock().get(a0, RIGHT_WRITE)?;
            match h.obj {
                Object::Console => { crate::console::user_write(&data); Ok(data.len() as u64) }
                Object::File(file) => file.write(&data).map(|n| n as u64).map_err(|e| e.errno()),
                Object::Special(output) => output.write(&p, &data),
                Object::Pipe(e) => crate::linux::pipe_write(&p, &e, &data),
                Object::Channel(_) | Object::Socket(_) | Object::Dev(_) | Object::Shm(_) | Object::Event(_) => Err(EINVAL),
            }
        }
        nr::READ => {
            let h = p.handles.lock().get(a0, RIGHT_READ)?;
            let max = (a2 as usize).min(MAX_IO);
            let data = match h.obj {
                Object::Console => crate::console::read_native(&p, max)?,
                Object::File(file) => file.read(max).map_err(|e| e.errno())?,
                Object::Special(input) => input.read(&p, max)?,
                Object::Pipe(e) => crate::linux::pipe_read(&e, max)?,
                Object::Channel(_) | Object::Socket(_) | Object::Dev(_) | Object::Shm(_) | Object::Event(_) => return Err(EINVAL),
            };
            copy_out(&p, a1, &data)?; Ok(data.len() as u64)
        }
        nr::SEEK => { let h = p.handles.lock().get(a0, 0)?; if let Object::File(file) = h.obj { file.seek(a1 as usize); Ok(0) } else { Err(EINVAL) } }
        nr::YIELD => { sched::yield_now(); Ok(0) }
        nr::GETPID => Ok(p.pid),
        nr::GETTID => Ok(sched::current_tid()),
        nr::SLEEP_MS => { sched::sleep_ms(a0.min(3_600_000)); Ok(0) }
        nr::CLOCK_MS => Ok(crate::time::uptime_ms()),
        nr::MMAP => {
            let len = crate::mm::align_up(a1, crate::mm::PAGE);
            if len == 0 || len > 1 << 34 { return Err(EINVAL); }
            let prot = (a2 as u8) & 7;
            if prot & crate::mm::vmm::PROT_W != 0 && prot & crate::mm::vmm::PROT_X != 0 { return Err(EPERM); } // W^X
            let mut s = p.space.lock();
            let addr = if a0 != 0 { a0 } else { s.find_free(len).ok_or(ENOMEM)? };
            s.add_vma(addr, len, prot)?; Ok(addr)
        }
        nr::MUNMAP => { let any = p.space.lock().unmap(a0, crate::mm::align_up(a1, crate::mm::PAGE))?; if any { crate::arch::smp::shootdown(); } Ok(0) }
        nr::MMAP_FILE => {
            let len = crate::mm::align_up(a1, crate::mm::PAGE);
            if len == 0 || len > 1 << 34 || a4 % crate::mm::PAGE != 0 { return Err(EINVAL); }
            let prot = (a2 as u8) & 7;
            if prot & crate::mm::vmm::PROT_W != 0 && prot & crate::mm::vmm::PROT_X != 0 { return Err(EPERM); }
            let h = p.handles.lock().get(a3, RIGHT_READ)?;
            let Object::File(file) = h.obj else { return Err(EINVAL); };
            if file.node.is_dir() || a4.checked_add(len).is_none_or(|end| end > file.node.size() as u64) { return Err(EINVAL); }
            if prot & crate::mm::vmm::PROT_W != 0 && !file.writable { return Err(EPERM); }
            let id = crate::mm::page_cache::register(&file.node);
            let mut s = p.space.lock(); let addr = if a0 != 0 { a0 } else { s.find_free(len).ok_or(ENOMEM)? };
            s.add_file_vma(addr, len, prot, id, a4)?; Ok(addr)
        }
        nr::MSYNC => p.space.lock().sync(a0, crate::mm::align_up(a1, crate::mm::PAGE)).map(|n| n as u64),
        nr::MEMINFO => {
            let st = crate::mm::frame::stats(); let ps = crate::mm::pressure::stats(); let sw = crate::mm::swap::used(); let pc = crate::mm::page_cache::stats();
            let s = p.space.lock(); let largest = (0..st.blocks.len()).rev().find(|&o| st.blocks[o] != 0).unwrap_or(0);
            let huge = crate::mm::vmm::huge_stats(); let disk = crate::mm::swap::disk_info();
            let out = alloc::format!("pressure={} events={} oom_kills={} reclaimed={}\nworking_set_pages={} reserved_pages={} quota_pages={}\nswap_pages={} swap_bytes={} swap_out={} swap_in={} swap_rejected={} disk_swap_pages={} disk_swap_capacity={}\ncache_pages={} cache_dirty={} hits={} misses={} readahead={} evictions={} writebacks={}\nhuge_promoted={} huge_demoted={}\nfragmentation_largest_order={} free_pages={} total_pages={}\n",
                ps.0, ps.1, ps.2, ps.3, s.resident, s.reserved, s.quota_pages, sw.0, sw.1, sw.2, sw.3, sw.4, disk.0, disk.1,
                pc.0, pc.1, pc.2, pc.3, pc.4, pc.5, pc.6, huge.0, huge.1, largest, st.free, st.total);
            drop(s);
            let b = out.as_bytes(); let n = b.len().min(a1 as usize); copy_out(&p, a0, &b[..n])?; Ok(n as u64)
        }
        nr::MEMWAIT => { let pid = p.pid; drop(p); let v = crate::mm::pressure::wait_change(a0 as u8, a1); let _ = pid; Ok(v as u64) }
        nr::SETMEMQUOTA => { p.space.lock().set_quota(a0)?; Ok(0) }
        nr::FSCK => { let s = crate::fs::persist::fsck(); let b = s.as_bytes(); let n = b.len().min(a1 as usize); copy_out(&p, a0, &b[..n])?; Ok(n as u64) }
        nr::CHMOD => { let path = user_path(&p, a0, a1)?; crate::fs::chmod_as(&path, a2 as u16, p.uid, p.gid).map_err(|e| e.errno())?; Ok(0) }
        nr::STAT => { let path = user_path(&p, a0, a1)?; let s = crate::fs::stat_as(&path, p.uid, p.gid).map_err(|e| e.errno())?; let b = s.as_bytes(); let n = b.len().min(a3 as usize); copy_out(&p, a2, &b[..n])?; Ok(n as u64) }
        nr::QUOTA => { let s = crate::fs::quota_info(p.uid); let b = s.as_bytes(); let n = b.len().min(a1 as usize); copy_out(&p, a0, &b[..n])?; Ok(n as u64) }
        nr::TIME_UNIX => crate::drivers::rtc::unix_now().ok_or(EIO),
        nr::DRIVES => { let mut s = hkos_kernel::drive_letters::list_text(&crate::fs::foreign::drives()); if let Some((u,t)) = crate::fs::persist::usage() { use hkos_kernel::drive_letters::bytes_text; s += &alloc::format!("C: used={} free={} total={}\n",bytes_text(u.saturating_mul(4096)),bytes_text(t.saturating_sub(u).saturating_mul(4096)),bytes_text(t.saturating_mul(4096))); } else { s += "C: persistent usage unavailable\n"; } let b = s.as_bytes(); let n = b.len().min(a1 as usize); copy_out(&p, a0, &b[..n])?; Ok(n as u64) }
        nr::INDEX => { let q = user_str(&p, a0, a1)?; let s = crate::fs::index_search(&q, p.uid, p.gid); let b = s.as_bytes(); let n = b.len().min(a3 as usize); copy_out(&p, a2, &b[..n])?; Ok(n as u64) }
        nr::SNAPSHOT => { if !hkos_kernel::authorization::system_snapshot(p.uid) { return Err(EPERM); } match a0 {
            0 => crate::fs::persist::snapshot_create(p.uid).map_err(|_| EIO),
            1 => { let s = crate::fs::persist::snapshot_list(p.uid).map_err(|_| EPERM)?; let b = s.as_bytes(); let n = b.len().min(a2 as usize); copy_out(&p, a1, &b[..n])?; Ok(n as u64) }
            2 => crate::fs::persist::snapshot_restore(a1, p.uid).map(|_| 0).map_err(|e| if e == "not found" { ENOENT } else { EIO }),
            _ => Err(EINVAL),
        } }
        nr::OPEN => {
            let path = user_path(&p, a0, a1)?;
            let file = crate::fs::open_as(&path, a2, p.uid, p.gid).map_err(|e| e.errno())?;
            let rights = RIGHT_READ | RIGHT_DUP | RIGHT_TRANSFER | if file.writable { RIGHT_WRITE } else { 0 };
            p.handles.lock().insert(Handle { obj: Object::File(file), rights })
        }
        nr::CLOSE => { p.handles.lock().remove(a0)?; Ok(0) }
        nr::DUP2 => {
            let mut t = p.handles.lock();
            let h = t.get(a0, RIGHT_DUP)?;
            t.insert_at(a1, h)
        }
        nr::SPAWN_REDIRECTED | 84 => {
            let path = user_path(&p, a0, a1)?;
            if a3 > 4000 { return Err(EINVAL); }
            let args = if a3 == 0 { Vec::new() } else { copy_in(&p, a2, a3)? };
            let raw = copy_in(&p, a4, if n == 84 { 32 } else { 24 })?;
            let mut ids = [0u64; 3];
            for i in 0..3 { let mut b = [0u8;8]; b.copy_from_slice(&raw[i*8..i*8+8]); ids[i] = u64::from_le_bytes(b); }
            let group = if n == 84 { let mut b = [0u8; 8]; b.copy_from_slice(&raw[24..32]); let g = u64::from_le_bytes(b); if g != 0 && !process::owns_pipeline_group(p.pid, g) { return Err(EPERM); } Some(g) } else { None };
            process::spawn_redirected(&path, &args, &p, ids, group)
        }
        nr::DUP => {
            let mut t = p.handles.lock(); let h = t.get(a0, RIGHT_DUP)?;
            let rights = h.rights & (a1 as u32 | 0); // can only drop rights
            t.insert(Handle { obj: h.obj, rights: if a1 == 0 { h.rights } else { rights } })
        }
        nr::MKDIR => { let path = user_path(&p, a0, a1)?; crate::fs::mkdir_as(&path, p.uid, p.gid).map_err(|e| e.errno())?; Ok(0) }
        nr::UNLINK => { let path = user_path(&p, a0, a1)?; match a2 { 0 => crate::fs::remove_as(&path, p.uid, p.gid), 1 => crate::fs::remove_permanent_as(&path, p.uid, p.gid), 2 => crate::fs::remove_typed_as(&path, p.uid, p.gid, false), 3 => crate::fs::remove_typed_as(&path, p.uid, p.gid, true), _ => return Err(EINVAL) }.map_err(|e| e.errno())?; Ok(0) }
        nr::GETUID => Ok(p.uid as u64),
        nr::COPY_FILE => { let src = user_path(&p, a0, a1)?; let dst = user_path(&p, a2, a3)?; crate::fs::copy_atomic_as(&src, &dst, p.uid, p.gid, true).map_err(|e| e.errno())?; Ok(0) }
        nr::RENAME_FILE => { let src = user_path(&p, a0, a1)?; let dst = user_path(&p, a2, a3)?; crate::fs::rename_file_as(&src, &dst, p.uid, p.gid, a4 != 0).map_err(|e| e.errno())?; Ok(0) }
        nr::SYMLINK => { let path = user_path(&p, a0, a1)?; let target = user_str(&p, a2, a3)?; crate::fs::symlink_as(&path, &target, p.uid, p.gid).map_err(|e| e.errno())?; Ok(0) }
        nr::READDIR => {
            let path = user_path(&p, a0, a1)?;
            let entries = crate::fs::list_as(&path, p.uid, p.gid).map_err(|e| e.errno())?;
            let mut out = String::new();
            for (name, dir, size) in entries { if name.contains('\t') || name.contains('\n') || name.contains('\r') { return Err(EINVAL); } let _ = writeln!(out, "{}{}\t{}", name, if dir { "/" } else { "" }, size); }
            let b = out.as_bytes(); if b.len() as u64 > a3 { return Err(-34); }
            copy_out(&p, a2, b)?; Ok(b.len() as u64)
        }
        nr::SPAWN => {
            let path = user_path(&p, a0, a1)?;
            let args = if a3 > 0 { copy_in(&p, a2, a3.min(4000))? } else { Vec::new() };
            process::spawn(&path, &args, p.pid).map(|pid| pid)
        }
        85 => { if !matches!(a1, 2 | 9 | 18 | 19) { return Err(EINVAL); } process::signal_pipeline_group(&p, a0, a1 as u32) },
        86 => process::release_pipeline_group(p.pid, a0),
        87 => process::pipeline_group_active(p.pid, a0),
        88 => {
            let h = p.handles.lock().get(0, RIGHT_READ)?;
            if !matches!(h.obj, Object::Console) { return Err(EINVAL); }
            crate::console::claim_native_foreground(p.pid)
        }
        89 => { crate::console::release_native_foreground(p.pid); Ok(0) }
        90 => crate::console::native_interrupt_generation(p.pid),
        91 => crate::console::take_native_suspend(p.pid),
        92 => crate::console::bind_native_group(p.pid, a0),
        93 => process::pipeline_stop_snapshot(p.pid, a0, false),
        94 => process::pipeline_stop_snapshot(p.pid, a0, true),
        nr::CONSOLE_INTERRUPT_GENERATION => {
            let h = p.handles.lock().get(0, RIGHT_READ)?;
            if !matches!(h.obj, Object::Console) { return Err(EINVAL); }
            Ok(crate::console::INTERRUPT_GENERATION.load(core::sync::atomic::Ordering::Acquire))
        }
        nr::WAIT_POLL => {
            if a0 == 0 || a0 > i64::MAX as u64 { return Err(EINVAL); }
            sched::reap();
            match process::wait_any(&p, a0 as i64, true)? {
                Some((_, code)) => { copy_out(&p, a1, &code.to_le_bytes())?; Ok(1) }
                None => Ok(0),
            }
        }
        nr::WAIT => { let code = process::wait(&p, a0)?; if a1 != 0 { copy_out(&p, a1, &code.to_le_bytes())?; } Ok(0) }
        nr::FORK => process::fork(&p, f),
        nr::KILL => { if a0 == p.pid || a0 <= 1 { return Err(EPERM); } process::authorize_control(&p, a0)?; crate::audit::log(&alloc::format!("kill pid={} by pid={}", a0, p.pid)); process::kill(a0).map(|_| 0) }
        nr::THREAD_CREATE => process::spawn_thread(&p, a0, a1, a2),
        nr::FUTEX_WAIT => {
            let timeout = if a2 == 0 { None } else { Some(crate::time::ms_to_ticks(a2)) };
            let pp = p.clone();
            let r = crate::ipc::futex_wait(p.pid, a0, a1 as u32, timeout, move || pp.space.lock().read_u32(a0));
            if r < 0 { Err(r) } else { Ok(0) }
        }
        nr::FUTEX_WAKE => Ok(crate::ipc::futex_wake(p.pid, a0, a1 as usize) as u64),
        nr::PIPE_CREATE => {
            let (r, w) = crate::linux::pipe_pair(false);
            let mut space = p.space.lock();
            let mut t = p.handles.lock();
            t.publish_pair(Handle { obj: Object::Pipe(r), rights: RIGHT_READ | RIGHT_DUP | RIGHT_TRANSFER }, Handle { obj: Object::Pipe(w), rights: RIGHT_WRITE | RIGHT_DUP | RIGHT_TRANSFER }, |a,b| {
                let mut buf = [0u8;16]; buf[..8].copy_from_slice(&a.to_le_bytes()); buf[8..].copy_from_slice(&b.to_le_bytes());
                if space.copy_out(a0, &buf) { Ok(()) } else { Err(EFAULT) }
            })?; Ok(0)
        }
        nr::CHANNEL_CREATE => {
            let (a, b) = crate::ipc::channel_pair();
            let mut space = p.space.lock();
            let mut t = p.handles.lock();
            let r = RIGHT_READ | RIGHT_WRITE | RIGHT_DUP | RIGHT_TRANSFER;
            t.publish_pair(Handle { obj: Object::Channel(a), rights: r }, Handle { obj: Object::Channel(b), rights: r }, |ha, hb| {
                let mut buf = [0u8; 16]; buf[..8].copy_from_slice(&ha.to_le_bytes()); buf[8..].copy_from_slice(&hb.to_le_bytes());
                if space.copy_out(a0, &buf) { Ok(()) } else { Err(EFAULT) }
            })?; Ok(0)
        }
        nr::CHANNEL_SEND => {
            let h = p.handles.lock().get(a0, RIGHT_WRITE)?;
            let Object::Channel(ep) = h.obj else { return Err(EINVAL); };
            let data = copy_in(&p, a1, a2)?; ep.send(data)?; Ok(0)
        }
        nr::CHANNEL_RECV => {
            let h = p.handles.lock().get(a0, RIGHT_READ)?;
            let Object::Channel(ep) = h.obj else { return Err(EINVAL); };
            let timeout = if a3 == 0 { None } else { Some(crate::time::ms_to_ticks(a3)) };
            let msg = ep.recv(timeout)?;
            if msg.len() > a2 as usize { return Err(EINVAL); }
            copy_out(&p, a1, &msg)?; Ok(msg.len() as u64)
        }
        nr::SYSINFO => {
            let st = crate::mm::frame::stats();
            let vals: [u64; 8] = [st.total, st.free, crate::arch::percpu::ONLINE.load(core::sync::atomic::Ordering::Relaxed) as u64,
                crate::time::uptime_ms(), process::count() as u64, crate::mm::heap::live_objects(), sched::SWITCHES.load(core::sync::atomic::Ordering::Relaxed), crate::time::ticks()];
            let mut b = [0u8; 64]; for (i, v) in vals.iter().enumerate() { b[i * 8..i * 8 + 8].copy_from_slice(&v.to_le_bytes()); }
            let n = (a1 as usize).min(64); copy_out(&p, a0, &b[..n])?; Ok(n as u64)
        }
        nr::PS => {
            let mut out = String::new();
            let _ = writeln!(out, "PID  PPID THR  PAGES  TICKS HND ABI     NAME");
            for i in process::list() { let _ = writeln!(out, "{:<4} {:<4} {:<4} {:<6} {:<6} {:<3} {:<7} {}{}", i.pid, i.ppid, i.threads, i.pages, i.ticks, i.handles, i.abi, i.name, if i.exited { " (exited)" } else { "" }); }
            let b = out.as_bytes(); let n = b.len().min(a1 as usize); copy_out(&p, a0, &b[..n])?; Ok(n as u64)
        }
        nr::LOG => { let s = user_str(&p, a0, a1)?; crate::kprintln!("[{}:{}] {}", p.name, p.pid, s); Ok(0) }
        nr::SYNC => crate::fs::persist::sync().map_err(|e| { if e != "no volume" { crate::kprintln!("HKOS_SYNC_FAILED: {}", e); } match e { "disk full" => -28, "no volume" => -19, "transaction too large" => -27, "path conflict" => -17, "not a directory" => -20, "is a directory" => -21, "path missing" => -2, "invalid storage operation" => -22, "unsafe package index" => -1, "filesystem corrupt" => -117, _ => EIO } }),
        nr::NET_INFO => { let s = crate::net::info(); let b = s.as_bytes(); let n = b.len().min(a1 as usize); copy_out(&p, a0, &b[..n])?; Ok(n as u64) }
        nr::NET_PING => { drop(p); crate::net::ping((a0 as u32).to_be_bytes(), a1.clamp(100, 10_000)).map_err(|_| ETIMEDOUT) }
        nr::NET_PING6 => { let b = copy_in(&p, a0, 16)?; drop(p); let mut ip = [0u8; 16]; ip.copy_from_slice(&b); crate::net::ping6(ip, a1.clamp(100, 10_000)).map_err(|_| ETIMEDOUT) }
        nr::NET_RESOLVE => { let s = user_str(&p, a0, a1)?; drop(p); crate::net::resolve(&s).map(|ip| u32::from_be_bytes(ip) as u64).map_err(|_| ENOENT) }
        nr::TCP_CONNECT => { let pid = p.pid; drop(p); crate::tcp::connect(pid, hkos_kernel::net6::Addr::V4((a0 as u32).to_be_bytes()), a1 as u16, a2.clamp(100, 30_000)) }
        nr::NET_RESOLVE6 => { let s = user_str(&p, a0, a1)?; let ip = crate::net::resolve6(&s).map_err(|_| ENOENT)?; copy_out(&p, a2, &ip)?; Ok(16) }
        nr::TCP_CONNECT6 => { let b = copy_in(&p, a0, 16)?; let pid = p.pid; drop(p); let mut ip = [0u8; 16]; ip.copy_from_slice(&b); crate::tcp::connect(pid, hkos_kernel::net6::Addr::V6(ip), a1 as u16, a2.clamp(100, 30_000)) }
        // 0 connections, 1 neighbors, 2 routes, 3 saved settings (text).
        nr::NET_QUERY => { let t = match a0 { 0 => crate::tcp::list(), 1 => crate::net::neighbors(), 2 => crate::net::routes(), 3 => crate::net::settings().format(), _ => return Err(EINVAL) };
            let b = t.as_bytes(); let n = b.len().min(a2 as usize); copy_out(&p, a1, &b[..n])?; Ok(n as u64) }
        // All A (qtype 1) or AAAA (28) records, concatenated; 0 bytes = the name has none.
        nr::NET_LOOKUP => { if a2 != 1 && a2 != 28 { return Err(EINVAL); } let s = user_str(&p, a0, a1)?;
            let r: Vec<u8> = crate::net::lookup(&s, a2 as u16).map_err(|e| if e.starts_with("no answer") || e.contains("unreachable") { ETIMEDOUT } else { ENOENT })?.concat();
            let n = r.len().min(a4 as usize / if a2 == 1 { 4 } else { 16 } * if a2 == 1 { 4 } else { 16 }); copy_out(&p, a3, &r[..n])?; Ok(n as u64) }
        // Changing network settings affects every user: root only (the My Network window is the owner's way in).
        nr::NET_SETTINGS_SET => { if p.uid != 0 { return Err(EPERM); } let t = user_str(&p, a0, a1)?; drop(p);
            let s = hkos_kernel::netcfg::NetSettings::parse_strict(&t).map_err(|_| EINVAL)?; crate::net::save_settings(s).map(|_| 0).map_err(|_| EIO) }
        // a1 = 4 or 6, a2 = hop limit; writes the responder (16 bytes, IPv4 in the first 4). Returns rtt_us | kind << 56 (0 reached, 1 hop, 2 unreachable).
        nr::NET_TRACE => { let b = copy_in(&p, a0, 16)?; let dst = if a1 == 6 { let mut ip = [0u8; 16]; ip.copy_from_slice(&b); hkos_kernel::net6::Addr::V6(ip) } else { hkos_kernel::net6::Addr::V4([b[0], b[1], b[2], b[3]]) };
            let (k, from, us) = crate::net::trace(dst, a2.clamp(1, 64) as u8, a3.clamp(100, 5000)).map_err(|_| ETIMEDOUT)?;
            let mut o = [0u8; 16]; match from { hkos_kernel::net6::Addr::V4(x) => o[..4].copy_from_slice(&x), hkos_kernel::net6::Addr::V6(x) => o = x }
            copy_out(&p, a4, &o)?; Ok(us.min((1 << 56) - 1) | (match k { hkos_kernel::net6::Probe::Reached => 0u64, hkos_kernel::net6::Probe::TimeExceeded => 1, hkos_kernel::net6::Probe::Unreachable => 2 } << 56)) }
        nr::TCP_SEND => { let d = copy_in(&p, a1, a2.min(65536))?; let pid = p.pid; drop(p); crate::tcp::send(pid, a0, &d).map(|n| n as u64) }
        nr::TCP_RECV => { let mut b = vec![0u8; a2.min(65536) as usize]; let pid = p.pid;
            let n = crate::tcp::recv(pid, a0, &mut b, a3.min(60_000))?; copy_out(&p, a1, &b[..n])?; Ok(n as u64) }
        nr::TCP_CLOSE => crate::tcp::close(p.pid, a0).map(|_| 0),
        // a2 bit0 = caller explicitly accepts jitter-only (degraded) randomness; default refuses it.
        nr::GETRANDOM => { if a1 > 4096 || a2 & !1 != 0 { return Err(EINVAL); }
            if a2 & 1 == 0 && !crate::random::try_recover() { return Err(EAGAIN); }
            let mut b = vec![0u8; a1 as usize];
            crate::random::fill(&mut b).map_err(|_| EAGAIN)?; copy_out(&p, a0, &b)?; Ok(a1) }
        nr::AUDIT_READ => { let s = crate::audit::dump(); let b = s.as_bytes(); let st = b.len().saturating_sub(a1 as usize); copy_out(&p, a0, &b[st..])?; Ok((b.len() - st) as u64) }
        nr::SECINFO => { let s = alloc::format!("random: {}\ncrypto provider: v{} (SHA-256, HMAC, ChaCha20 DRBG, AES-XTS, Argon2id; boot self-test {})\nmemory: W^X kernel mappings, NX, SMEP/SMAP where supported, guard pages\naslr: user stack and mmap base randomised per process\n",
                crate::random::status(), hkos_kernel::crypto::PROVIDER_VERSION, if crate::random::STATE.load(core::sync::atomic::Ordering::SeqCst) == 3 { "FAILED" } else { "passed" });
            let b = s.as_bytes(); let n = b.len().min(a1 as usize); copy_out(&p, a0, &b[..n])?; Ok(n as u64) }
        nr::DEVINFO => { let s = match a2 { 1 => crate::drivers::pnp::unbound(), 2 => crate::drivers::pnp::inventory(), _ => crate::drivers::describe() }; let b = s.as_bytes(); let n = b.len().min(a1 as usize); copy_out(&p, a0, &b[..n])?; Ok(n as u64) }
        nr::RAW_INPUT => crate::console::set_raw_native(&p, a0 != 0),
        nr::POWER => { let op = hkos_kernel::power::op_from_syscall(a0).ok_or(EINVAL)?; if !hkos_kernel::authorization::system_power(p.uid) { return Err(EPERM); } crate::acpi::clean(op); Err(EIO) }
        nr::SIGACTION => {
            if a0 == 0 || a0 >= sched::NSIG as u64 || a0 == sched::SIGKILL as u64 { return Err(EINVAL); }
            if a1 != 0 && !crate::mm::vmm::in_user(a1) { return Err(EFAULT); }
            let mut h = p.sig_handlers.lock(); let old = h[a0 as usize]; h[a0 as usize] = a1; Ok(old)
        }
        nr::SIGRETURN => { drop(p); sched::sigreturn(f, a0) }
        nr::SIGNAL => {
            // Same permission rule as KILL for other processes; a process may signal itself (not SIGKILL).
            if a1 == 0 || a1 >= sched::NSIG as u64 { return Err(EINVAL); }
            if a1 == sched::SIGKILL as u64 || a0 != p.pid { if a0 <= 1 || a0 == p.pid { return Err(EPERM); } }
            process::authorize_control(&p, a0)?;
            if a1 == sched::SIGKILL as u64 { return process::kill(a0).map(|_| 0); }
            match sched::signal_process(a0, a1 as u32) { Ok(()) => Ok(0), Err(true) => Err(EAGAIN), Err(false) => Err(ESRCH) }
        }
        nr::SET_FS_BASE => sched::set_fs_base(a0),
        nr::SIGPROCMASK => sched::sigprocmask(a0, (a1 & 0xFFFF_FFFF) as u128).map(|m| (m & 0xFFFF_FFFF) as u64),
        nr::PI_LOCK => { if !crate::mm::vmm::in_user(a0) { return Err(EFAULT); } let pid = p.pid; drop(p); let r = crate::ipc::pi_lock(pid, a0); if r < 0 { Err(r) } else { Ok(r as u64) } }
        nr::PI_UNLOCK => { let pid = p.pid; drop(p); let r = crate::ipc::pi_unlock(pid, a0); if r < 0 { Err(r) } else { Ok(0) } }
        nr::SETPRIO => {
            if a0 > sched::PRIO_IDLE_WORK as u64 { return Err(EINVAL); }
            let floor = p.prio_floor.load(core::sync::atomic::Ordering::Relaxed);
            if (a0 as u8) < floor { return Err(EPERM); }
            // a1 bit 0: also drop the right to ask for anything better than this priority, for good.
            if a1 & 1 != 0 { p.prio_floor.fetch_max(a0 as u8, core::sync::atomic::Ordering::Relaxed); }
            drop(p); crate::ipc::set_my_priority(a0 as u8); Ok(0)
        }
        nr::GETPRIO => { let tid = if a0 == 0 { sched::current_tid() } else { a0 };
            match sched::priority_of(tid) { Some((e, b, pid)) if pid == p.pid => Ok(e as u64 | (b as u64) << 8), _ => Err(ESRCH) } }
        nr::SIGPENDING => Ok((sched::pending_signals() & 0xFFFF_FFFF) as u64),
        nr::SHM_CREATE => {
            let shm = crate::ipc::ShmObject::create(a0 as usize)?;
            let rights = RIGHT_READ | RIGHT_WRITE | RIGHT_DUP | RIGHT_TRANSFER;
            p.handles.lock().insert(Handle { obj: Object::Shm(shm), rights })
        }
        nr::SHM_MAP => {
            let need = RIGHT_READ | if (a2 as u8) & crate::mm::vmm::PROT_W != 0 { RIGHT_WRITE } else { 0 };
            let h = p.handles.lock().get(a0, need)?;
            let Object::Shm(shm) = h.obj else { return Err(EINVAL); };
            let prot = (a2 as u8) & 7;
            if prot & crate::mm::vmm::PROT_W != 0 && prot & crate::mm::vmm::PROT_X != 0 { return Err(EPERM); }
            let mut s = p.space.lock();
            let len = shm.size() as u64;
            let addr = if a1 != 0 { a1 } else { s.find_free(len).ok_or(ENOMEM)? };
            s.add_shared_shm_vma(addr, len, prot, shm.id(), 0)?;
            Ok(addr)
        }
        nr::EVENT_CREATE => {
            let ev = crate::events::EventObject::new(a0 != 0, a1 != 0);
            let rights = RIGHT_READ | RIGHT_WRITE | RIGHT_DUP | RIGHT_TRANSFER;
            p.handles.lock().insert(Handle { obj: Object::Event(ev), rights })
        }
        nr::EVENT_CTL => {
            let need = if a1 == 2 { RIGHT_READ } else { RIGHT_WRITE };
            let h = p.handles.lock().get(a0, need)?;
            let Object::Event(ev) = h.obj else { return Err(EINVAL); };
            match a1 {
                0 => Ok(ev.signal()),
                1 => { ev.reset(); Ok(0) }
                2 => { let timeout = if a2 == u64::MAX { None } else { Some(a2) }; drop(p); ev.wait(timeout) }
                _ => Err(EINVAL),
            }
        }
        nr::SET_AFFINITY => {
            let tid = if a0 == 0 { sched::current_tid() } else { a0 };
            if sched::live_thread_owner(tid) != Some(p.pid) && p.uid != 0 { return Err(EPERM); }
            sched::set_affinity(tid, a1)?; Ok(0)
        }
        nr::GET_AFFINITY => {
            let tid = if a0 == 0 { sched::current_tid() } else { a0 };
            if sched::live_thread_owner(tid) != Some(p.pid) && p.uid != 0 { return Err(EPERM); }
            sched::get_affinity(tid).ok_or(ESRCH)
        }
        nr::SET_SCHED_POLICY => {
            use hkos_kernel::sched_policy::SchedPolicy;
            let tid = if a0 == 0 { sched::current_tid() } else { a0 };
            if sched::live_thread_owner(tid) != Some(p.pid) && p.uid != 0 { return Err(EPERM); }
            let pol = match a1 {
                0 => {
                    let prio = a2 as u8;
                    if prio < p.prio_floor.load(core::sync::atomic::Ordering::Relaxed) { return Err(EPERM); }
                    SchedPolicy::Normal { prio }
                }
                1 => { if p.uid != 0 { return Err(EPERM); } SchedPolicy::RtFifo { level: a2 as u8 } }
                2 => { if p.uid != 0 { return Err(EPERM); } SchedPolicy::RtRr { level: a2 as u8 } }
                _ => return Err(EINVAL),
            };
            sched::set_sched_policy(tid, pol)?; Ok(0)
        }
        nr::GET_SCHED_POLICY => {
            use hkos_kernel::sched_policy::SchedPolicy;
            let tid = if a0 == 0 { sched::current_tid() } else { a0 };
            if sched::live_thread_owner(tid) != Some(p.pid) && p.uid != 0 { return Err(EPERM); }
            let pol = sched::get_sched_policy(tid).ok_or(ESRCH)?;
            Ok(match pol {
                SchedPolicy::Normal { prio } => prio as u64,
                SchedPolicy::RtFifo { level } => (1 << 8) | level as u64,
                SchedPolicy::RtRr { level } => (2 << 8) | level as u64,
                SchedPolicy::RtDeadline { .. } => 3 << 8,
            })
        }
        nr::KERNEL_EVENTS => {
            let evs = crate::events::since(a0, None, 64);
            let mut out = String::new();
            for e in evs { let _ = writeln!(out, "{} {} {:?} {} {}", e.seq, e.time_ms, e.topic, e.code, e.message); }
            let b = out.as_bytes(); let n = b.len().min(a2 as usize); copy_out(&p, a1, &b[..n])?; Ok(n as u64)
        }
        nr::KERNEL_MODULES => {
            let s = crate::modules::report();
            let b = s.as_bytes(); let n = b.len().min(a1 as usize); copy_out(&p, a0, &b[..n])?; Ok(n as u64)
        }
        nr::KERNEL_TOPOLOGY => {
            let s = crate::power_state::telemetry_report();
            let b = s.as_bytes(); let n = b.len().min(a1 as usize); copy_out(&p, a0, &b[..n])?; Ok(n as u64)
        }
        nr::SLEEP_NS => { drop(p); crate::timer::sleep_ns(a0.min(3_600_000_000_000)); Ok(0) }
        nr::DRIVER_CTL => {
            if p.uid != 0 { return Err(EPERM); }
            match a0 {
                0 => {
                    let raw = copy_in(&p, a1, 56)?;
                    let u64_at = |o: usize| u64::from_le_bytes(raw[o..o + 8].try_into().unwrap());
                    let name = user_str(&p, u64_at(0), u64_at(8))?;
                    let hw_key = user_str(&p, u64_at(16), u64_at(24))?;
                    let inst = user_str(&p, u64_at(32), u64_at(40))?;
                    let version = u64_at(48);
                    let img = if a3 > 0 && a3 <= 8 << 20 {
                        let mut b = vec![0u8; a3 as usize];
                        if !p.space.lock().copy_in(a2, &mut b) { return Err(EFAULT); }
                        b
                    } else { return Err(EINVAL); };
                    drop(p);
                    crate::modules::activate_external_driver(&name, &hw_key, &inst, version, &img)
                        .map(|_| 0)
                        .map_err(|_| EIO)
                }
                1 => {
                    let name = user_str(&p, a1, a2)?;
                    drop(p);
                    crate::modules::deactivate_external_driver(&name)
                        .map(|_| 0)
                        .map_err(|_| ENOENT)
                }
                2 => {
                    let s = crate::modules::external_report();
                    let b = s.as_bytes();
                    let n = b.len().min(a2 as usize);
                    copy_out(&p, a1, &b[..n])?;
                    Ok(n as u64)
                }
                _ => Err(EINVAL),
            }
        }
        _ => Err(ENOSYS),
    }
}

pub(crate) fn kill_siblings_and_exit(p: alloc::sync::Arc<process::Process>, code: i64) -> ! {
    let pid = p.pid;
    { let mut st = p.state.lock(); if *st == process::PState::Running { *st = process::PState::Exited(code); } }
    drop(p);
    sched::kill_process_threads(pid);
    sched::exit_current(code)
}
