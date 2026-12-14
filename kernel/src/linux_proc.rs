// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! The /proc view Linux programs see (M1-D1). Built on demand from live kernel state as detached
//! read-only nodes; nothing is stored in the VFS. Covers the files glibc, coreutils, procps-style
//! tools and language runtimes commonly read: per-process status/stat/statm/cmdline/environ/comm/
//! maps/fd/exe/cwd/task, and cpuinfo, meminfo, stat, uptime, loadavg, version, mounts, filesystems,
//! self/thread-self links and a few /proc/sys/kernel values.
use crate::fs::{self, Node};
use crate::process::{self, Object, Process};
use alloc::{format, string::String, sync::Arc, vec::Vec};
use core::fmt::Write;

const ENOENT: i64 = -2;
const EACCES: i64 = -13;
pub fn is_proc(path: &str) -> bool { path == "/proc" || path.starts_with("/proc/") }
pub fn is_sys(path: &str) -> bool { path == "/sys" || path.starts_with("/sys/") }

fn file(s: String) -> Arc<Node> { fs::memory_file(s.into_bytes(), 0o444) }
fn bytes(b: Vec<u8>) -> Arc<Node> { fs::memory_file(b, 0o444) }
fn dir(items: Vec<(String, Arc<Node>)>) -> Arc<Node> { fs::memory_dir(items) }
/// Placeholder child used only for directory listings (name + type).
fn stub(is_dir: bool) -> Arc<Node> { if is_dir { dir(Vec::new()) } else { fs::memory_file(Vec::new(), 0o444) } }
fn link_stub() -> Arc<Node> { fs::memory_file(Vec::new(), fs::MODE_SYMLINK | 0o777) }

fn pid_of(part: &str) -> Option<Arc<Process>> { part.parse::<u64>().ok().and_then(process::get) }

/// Symbolic links inside /proc: Ok(Some(target)) when `path` is one, Err(EACCES) on unauthorized PID access.
pub fn link(me: &Process, path: &str) -> Result<Option<String>, i64> {
    if path == "/proc/self" { return Ok(Some(format!("/proc/{}", me.pid))); }
    if path == "/proc/thread-self" { return Ok(Some(format!("/proc/{}/task/{}", me.pid, crate::sched::current_tid()))); }
    let Some(rest) = path.strip_prefix("/proc/") else { return Ok(None); };
    let mut it = rest.split('/');
    let Some(t) = it.next().and_then(pid_of) else { return Ok(None); };
    match (it.next(), it.next(), it.next()) {
        (Some("exe"), None, _) => {
            if me.uid != 0 && me.uid != t.uid { return Err(EACCES); }
            Ok(t.linux.lock().as_ref().map(|s| s.exe.clone()).or_else(|| Some(format!("/bin/{}", t.name))))
        }
        (Some("cwd"), None, _) => {
            if me.uid != 0 && me.uid != t.uid { return Err(EACCES); }
            Ok(Some(t.linux.lock().as_ref().map(|s| s.cwd.clone()).unwrap_or_else(|| String::from("/"))))
        }
        (Some("root"), None, _) => {
            if me.uid != 0 && me.uid != t.uid { return Err(EACCES); }
            Ok(Some(String::from("/")))
        }
        (Some("fd"), Some(n), None) => {
            if me.uid != 0 && me.uid != t.uid { return Err(EACCES); }
            Ok(n.parse().ok().and_then(|fd| fd_target(&t, fd)))
        }
        _ => Ok(None),
    }
}
fn fd_target(t: &Process, fd: u64) -> Option<String> {
    let h = t.handles.lock().get(fd, 0).ok()?;
    Some(match &h.obj {
        Object::Console => String::from("/dev/console"),
        Object::File(f) => f.path.clone(),
        Object::Pipe(e) => format!("pipe:[{}]", (Arc::as_ptr(e) as u64 >> 4) & 0xffff_ffff),
        Object::Socket(s) => format!("socket:[{}]", (Arc::as_ptr(s) as u64 >> 4) & 0xffff_ffff),
        Object::Channel(_) => String::from("anon_inode:[hkos-channel]"),
        Object::Shm(s) => format!("anon_inode:[hkos-shm:{}]", s.id()),
        Object::Event(_) => String::from("anon_inode:[hkos-event]"),
        Object::Special(s) => s.name(),
        Object::Dev(d) => String::from(["/dev/null", "/dev/zero", "/dev/urandom", "/dev/full"][(*d as usize).min(3)]),
    })
}
fn open_fds(t: &Process) -> Vec<u64> { let h = t.handles.lock(); (0..process::MAX_HANDLES as u64).filter(|&f| h.get(f, 0).is_ok()).collect() }

/// The node at `path` (already free of /proc/self links). Directories carry their children.
pub fn node(me: &Process, path: &str) -> Result<Arc<Node>, i64> {
    let rest = path.strip_prefix("/proc").ok_or(ENOENT)?.trim_start_matches('/');
    let parts: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
    if parts.is_empty() { return Ok(root_dir()); }
    if let Some(t) = pid_of(parts[0]) { return pid_node(me, &t, &parts[1..]); }
    Ok(match parts.as_slice() {
        ["cpuinfo"] => file(cpuinfo()),
        ["meminfo"] => file(meminfo()),
        ["uptime"] => { let ms = crate::time::uptime_ms(); file(format!("{}.{:02} {}.{:02}\n", ms / 1000, ms % 1000 / 10, ms / 1000, ms % 1000 / 10)) }
        ["loadavg"] => file(format!("0.00 0.00 0.00 1/{} {}\n", process::count(), process::list().iter().map(|i| i.pid).max().unwrap_or(1))),
        ["version"] => file(String::from("Linux version 6.1.0-hkos (HashKineticOS Linux personality) #1 SMP\n")),
        ["stat"] => file(stat()),
        ["mounts"] => file(mounts()),
        ["devices"] => file(devices()),
        ["filesystems"] => file(String::from("nodev\tproc\nnodev\tsysfs\nnodev\ttmpfs\n\thkfs2\n")),
        ["cmdline"] => file(String::from("hkos\n")),
        ["sys"] => dir(alloc::vec![(String::from("kernel"), stub(true)), (String::from("vm"), stub(true))]),
        ["sys", "kernel"] => dir(["ostype", "osrelease", "hostname", "pid_max", "random", "ngroups_max"].iter().map(|n| (String::from(*n), stub(*n == "random"))).collect()),
        ["sys", "kernel", "ostype"] => file(String::from("Linux\n")),
        ["sys", "kernel", "osrelease"] => file(String::from("6.1.0-hkos\n")),
        ["sys", "kernel", "hostname"] => file(String::from("hkos\n")),
        ["sys", "kernel", "pid_max"] => file(String::from("4194304\n")),
        ["sys", "kernel", "ngroups_max"] => file(String::from("65536\n")),
        ["sys", "kernel", "random"] => dir(alloc::vec![(String::from("boot_id"), stub(false)), (String::from("uuid"), stub(false))]),
        ["sys", "kernel", "random", "boot_id"] => file(boot_id()),
        ["sys", "kernel", "random", "uuid"] => file(uuid()),
        ["sys", "vm"] => dir(alloc::vec![(String::from("overcommit_memory"), stub(false))]),
        ["sys", "vm", "overcommit_memory"] => file(String::from("0\n")),
        _ => return Err(ENOENT),
    })
}
fn root_dir() -> Arc<Node> {
    let mut v: Vec<(String, Arc<Node>)> = process::list().into_iter().filter(|i| !i.exited).map(|i| (format!("{}", i.pid), stub(true))).collect();
    for n in ["cpuinfo", "meminfo", "uptime", "loadavg", "version", "stat", "mounts", "devices", "filesystems", "cmdline"] { v.push((String::from(n), stub(false))); }
    v.push((String::from("sys"), stub(true))); v.push((String::from("self"), link_stub())); v.push((String::from("thread-self"), link_stub()));
    dir(v)
}
fn pid_node(me: &Process, t: &Arc<Process>, parts: &[&str]) -> Result<Arc<Node>, i64> {
    let lin = |f: &dyn Fn(&crate::linux::State) -> Vec<u8>| t.linux.lock().as_ref().map(f).unwrap_or_default();
    Ok(match parts {
        [] => {
            let mut v: Vec<(String, Arc<Node>)> = ["status", "stat", "statm", "cmdline", "comm", "environ", "maps", "mounts", "limits", "cgroup", "oom_score_adj"].iter().map(|n| (String::from(*n), stub(false))).collect();
            for n in ["fd", "task"] { v.push((String::from(n), stub(true))); }
            for n in ["exe", "cwd", "root"] { v.push((String::from(n), link_stub())); }
            dir(v)
        }
        ["status"] => file(status(t)),
        ["stat"] => file(pstat(t, t.pid)),
        ["statm"] => { let s = t.space.lock(); file(format!("{} {} 0 0 0 {} 0\n", s.reserved, s.resident, s.reserved)) }
        ["cmdline"] => { let c = lin(&|s| s.cmdline.clone()); bytes(if c.is_empty() { let mut n = t.name.clone().into_bytes(); n.push(0); n } else { c }) }
        ["comm"] => file(format!("{}\n", &t.name[..t.name.len().min(15)])),
        ["environ"] => { if me.uid != 0 && me.uid != t.uid { return Err(-13); } bytes(lin(&|s| s.environ.clone())) }
        ["maps"] => { if me.uid != 0 && me.uid != t.uid { return Err(-13); } file(maps(t)) }
        ["mounts"] => file(mounts()),
        ["limits"] => file(String::from("Limit                     Soft Limit           Hard Limit           Units     \nMax stack size            8388608              unlimited            bytes     \nMax open files            256                  256                  files     \n")),
        ["cgroup"] => file(String::from("0::/\n")),
        ["oom_score_adj"] => file(String::from("0\n")),
        ["fd"] => { if me.uid != 0 && me.uid != t.uid { return Err(-13); } dir(open_fds(t).into_iter().map(|f| (format!("{}", f), link_stub())).collect()) }
        ["fd", n] => { if me.uid != 0 && me.uid != t.uid { return Err(EACCES); } let fd: u64 = n.parse().map_err(|_| ENOENT)?; if fd_target(t, fd).is_none() { return Err(ENOENT); } link_stub() }
        ["task"] => dir(t.threads.lock().iter().map(|tid| (format!("{}", tid), stub(true))).collect()),
        ["task", tid] => { let id: u64 = tid.parse().map_err(|_| ENOENT)?; if !t.threads.lock().contains(&id) { return Err(ENOENT); } dir(["status", "stat", "comm"].iter().map(|n| (String::from(*n), stub(false))).collect()) }
        ["task", tid, "stat"] => file(pstat(t, tid.parse().map_err(|_| ENOENT)?)),
        ["task", _, "status"] => file(status(t)),
        ["task", _, "comm"] => file(format!("{}\n", &t.name[..t.name.len().min(15)])),
        ["exe"] | ["cwd"] | ["root"] => link_stub(),
        _ => return Err(ENOENT),
    })
}
fn state_char(t: &Process) -> (char, &'static str) {
    if !matches!(*t.state.lock(), process::PState::Running) { return ('Z', "zombie"); }
    if t.linux.lock().as_ref().is_some_and(|s| s.stopped != 0) { ('T', "stopped") } else { ('S', "sleeping") }
}
fn status(t: &Process) -> String {
    let (c, w) = state_char(t); let s = t.space.lock(); let (vm, rss) = (s.reserved * 4, s.resident * 4); drop(s);
    let pg = crate::linux::pgid_of(t); let mut o = String::new();
    let _ = write!(o, "Name:\t{}\nUmask:\t0022\nState:\t{} ({})\nTgid:\t{}\nNgid:\t0\nPid:\t{}\nPPid:\t{}\nTracerPid:\t0\nUid:\t{u}\t{u}\t{u}\t{u}\nGid:\t{g}\t{g}\t{g}\t{g}\nFDSize:\t{}\nGroups:\t\nNSpgid:\t{}\nVmPeak:\t{} kB\nVmSize:\t{} kB\nVmRSS:\t{} kB\nRssAnon:\t{} kB\nThreads:\t{}\nSigQ:\t0/63000\nCapInh:\t0000000000000000\nCapPrm:\t0000000000000000\nCapEff:\t0000000000000000\nCapBnd:\t000001ffffffffff\nSeccomp:\t0\nCpus_allowed:\t1\nCpus_allowed_list:\t0\nvoluntary_ctxt_switches:\t0\nnonvoluntary_ctxt_switches:\t0\n",
        &t.name[..t.name.len().min(15)], c, w, t.pid, t.pid, t.ppid, process::MAX_HANDLES, pg, vm, vm, rss, rss, t.threads.lock().len(), u = t.uid, g = t.gid);
    o
}
fn pstat(t: &Process, tid: u64) -> String {
    let (c, _) = state_char(t); let ticks = t.cpu_ticks.load(core::sync::atomic::Ordering::Relaxed);
    let s = t.space.lock(); let (vsz, rss) = (s.reserved * 4096, s.resident); drop(s);
    let (pg, sid) = (crate::linux::pgid_of(t), crate::linux::sid_of(t));
    let fg = crate::console::FG_PGRP.load(core::sync::atomic::Ordering::Relaxed);
    // 52 fields as in proc(5); times in clock ticks (100 Hz).
    format!("{} ({}) {} {} {} {} 1025 {} 4194304 0 0 0 0 {} 0 0 0 20 0 {} 0 0 {} {} 18446744073709551615 0 0 0 0 0 0 0 0 0 0 0 0 17 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n",
        tid, &t.name[..t.name.len().min(15)], c, t.ppid, pg, sid, if fg != 0 { fg as i64 } else { -1 }, ticks, t.threads.lock().len(), vsz, rss)
}
fn maps(t: &Process) -> String {
    let heap = t.linux.lock().as_ref().map(|s| (s.brk_start & !4095, s.brk));
    let s = t.space.lock(); let mut o = String::new();
    for v in s.vmas.values() {
        let p = |b: u8, c: char| if v.prot & b != 0 { c } else { '-' };
        let name = if heap.is_some_and(|(a, b)| v.start >= a && v.start < b.max(a + 1)) { "[heap]" } else if v.end >= crate::mm::vmm::USER_STACK_TOP - (0x4000 << 12) - (8 << 20) && v.shared == 0 && v.file.is_none() && v.end - v.start >= 8 << 20 { "[stack]" } else { "" };
        let _ = writeln!(o, "{:08x}-{:08x} {}{}{}{} {:08x} 00:00 0 {}", v.start, v.end, p(1, 'r'), p(2, 'w'), p(4, 'x'), if v.shared != 0 { 's' } else { 'p' }, v.file.map(|f| f.offset).unwrap_or(0), name);
    }
    o
}
fn mounts() -> String { String::from("hkfs2 / hkfs2 rw,relatime 0 0\nproc /proc proc rw,nosuid,nodev,noexec 0 0\nsysfs /sys sysfs rw,nosuid,nodev,noexec 0 0\ntmpfs /dev/shm tmpfs rw,nosuid,nodev 0 0\n") }
fn devices() -> String { String::from("Character devices:\n  1 mem\n  5 /dev/tty\n136 pts\n226 drm\n\nBlock devices:\n") }
fn ncpu() -> usize { (crate::arch::percpu::ONLINE.load(core::sync::atomic::Ordering::Relaxed) as usize).max(1) }
fn cpuinfo() -> String {
    use crate::arch::cpu::cpuid;
    let (_, b, c, d) = cpuid(0, 0); let mut vendor = Vec::new(); for r in [b, d, c] { vendor.extend_from_slice(&r.to_le_bytes()); }
    let mut brand = Vec::new(); if cpuid(0x8000_0000, 0).0 >= 0x8000_0004 { for l in 0x8000_0002..=0x8000_0004u32 { let (a, b, c, d) = cpuid(l, 0); for r in [a, b, c, d] { brand.extend_from_slice(&r.to_le_bytes()); } } }
    let brand = String::from_utf8_lossy(&brand).trim_matches(|c: char| c == '\0' || c == ' ').replace('\0', "");
    let (sig, _, f1c, f1d) = cpuid(1, 0); let (_, f7b, f7c, _) = cpuid(7, 0); let x = crate::arch::cpu::xcr0();
    let mut flags: Vec<&str> = Vec::new();
    for (bit, n) in [(0, "fpu"), (4, "tsc"), (8, "cx8"), (15, "cmov"), (19, "clflush"), (23, "mmx"), (24, "fxsr"), (25, "sse"), (26, "sse2")] { if f1d & (1 << bit) != 0 { flags.push(n); } }
    for (bit, n) in [(0, "pni"), (1, "pclmulqdq"), (9, "ssse3"), (12, "fma"), (13, "cx16"), (19, "sse4_1"), (20, "sse4_2"), (22, "movbe"), (23, "popcnt"), (25, "aes"), (26, "xsave"), (29, "f16c"), (30, "rdrand")] { if f1c & (1 << bit) != 0 && (!(n == "fma" || n == "f16c") || x & 4 != 0) { flags.push(n); } }
    if f1c & (1 << 28) != 0 && x & 4 != 0 { flags.push("avx"); }
    for (bit, n) in [(3, "bmi1"), (5, "avx2"), (8, "bmi2"), (9, "erms"), (16, "avx512f"), (18, "rdseed"), (19, "adx"), (29, "sha_ni"), (30, "avx512bw"), (31, "avx512vl")] {
        if f7b & (1 << bit) != 0 && (!(n.starts_with("avx")) || (n == "avx2" && x & 4 != 0) || (n.starts_with("avx512") && x & 0xE0 == 0xE0)) { flags.push(n); }
    }
    if f7c & (1 << 22) != 0 { flags.push("rdpid"); }
    let (fam, model, step) = (((sig >> 8) & 0xf) + ((sig >> 20) & 0xff), ((sig >> 4) & 0xf) | ((sig >> 12) & 0xf0), sig & 0xf);
    let mut o = String::new();
    for i in 0..ncpu() {
        let _ = write!(o, "processor\t: {}\nvendor_id\t: {}\ncpu family\t: {}\nmodel\t\t: {}\nmodel name\t: {}\nstepping\t: {}\ncpu MHz\t\t: 0.000\ncache size\t: 0 KB\nphysical id\t: 0\nsiblings\t: {}\ncore id\t\t: {}\ncpu cores\t: {}\napicid\t\t: {}\nfpu\t\t: yes\nfpu_exception\t: yes\ncpuid level\t: {}\nwp\t\t: yes\nflags\t\t: {}\nbogomips\t: 0.00\nclflush size\t: 64\ncache_alignment\t: 64\naddress sizes\t: 48 bits physical, 48 bits virtual\n\n",
            i, String::from_utf8_lossy(&vendor), fam, model, brand, step, ncpu(), i, ncpu(), i, cpuid(0, 0).0, flags.join(" "));
    }
    o
}
fn meminfo() -> String {
    let st = crate::mm::frame::stats(); let pc = crate::mm::page_cache::stats();
    let (t, f) = (st.total as u64 * 4, st.free as u64 * 4);
    format!("MemTotal:       {:8} kB\nMemFree:        {:8} kB\nMemAvailable:   {:8} kB\nBuffers:               0 kB\nCached:         {:8} kB\nSwapCached:            0 kB\nShmem:          {:8} kB\nSwapTotal:             0 kB\nSwapFree:              0 kB\nHugePagesize:       2048 kB\n",
        t, f, f + pc.0 as u64 * 4, pc.0 as u64 * 4, crate::mm::vmm::shared_pages() as u64 * 4)
}
fn stat() -> String {
    let mut o = String::new(); let up = crate::time::uptime_ms() / 10;
    let busy: u64 = process::list().iter().map(|i| i.ticks).sum();
    let _ = writeln!(o, "cpu  {} 0 0 {} 0 0 0 0 0 0", busy, (up * ncpu() as u64).saturating_sub(busy));
    for i in 0..ncpu() { let _ = writeln!(o, "cpu{} {} 0 0 {} 0 0 0 0 0 0", i, busy / ncpu() as u64, up.saturating_sub(busy / ncpu() as u64)); }
    let boot = crate::drivers::rtc::unix_now().unwrap_or(0).saturating_sub(crate::time::uptime_ms() / 1000);
    let _ = write!(o, "intr 0\nctxt 0\nbtime {}\nprocesses {}\nprocs_running 1\nprocs_blocked 0\n", boot, process::count());
    o
}
fn hex_uuid(b: [u8; 16]) -> String { let h: Vec<String> = b.iter().map(|x| format!("{:02x}", x)).collect(); format!("{}-{}-{}-{}-{}\n", h[0..4].concat(), h[4..6].concat(), h[6..8].concat(), h[8..10].concat(), h[10..16].concat()) }
fn uuid() -> String { let mut b = [0u8; 16]; let _ = crate::random::fill(&mut b); b[6] = (b[6] & 0x0f) | 0x40; b[8] = (b[8] & 0x3f) | 0x80; hex_uuid(b) }
static BOOT_ID: crate::sync::SpinLock<Option<String>> = crate::sync::SpinLock::new(None);
fn boot_id() -> String { BOOT_ID.lock().get_or_insert_with(uuid).clone() }

fn cpu_range() -> String {
    let n = ncpu();
    if n <= 1 { String::from("0\n") } else { format!("0-{}\n", n - 1) }
}
/// Read-only /sys virtual sysfs tree reporting live CPU and NIC state.
pub fn sys_node(path: &str) -> Result<Arc<Node>, i64> {
    let rest = path.strip_prefix("/sys").ok_or(ENOENT)?.trim_start_matches('/');
    let parts: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
    Ok(match parts.as_slice() {
        [] => dir(alloc::vec![(String::from("devices"), stub(true)), (String::from("kernel"), stub(true)), (String::from("class"), stub(true))]),
        ["devices"] => dir(alloc::vec![(String::from("system"), stub(true))]),
        ["devices", "system"] => dir(alloc::vec![(String::from("cpu"), stub(true))]),
        ["devices", "system", "cpu"] => {
            let mut v = alloc::vec![
                (String::from("online"), stub(false)),
                (String::from("possible"), stub(false)),
                (String::from("present"), stub(false)),
            ];
            for i in 0..ncpu() { v.push((format!("cpu{}", i), stub(true))); }
            dir(v)
        }
        ["devices", "system", "cpu", "online" | "possible" | "present"] => file(cpu_range()),
        ["devices", "system", "cpu", name] => {
            let idx: usize = name.strip_prefix("cpu").and_then(|s| s.parse().ok()).ok_or(ENOENT)?;
            if idx >= ncpu() { return Err(ENOENT); }
            dir(alloc::vec![(String::from("online"), stub(false))])
        }
        ["devices", "system", "cpu", name, "online"] => {
            let idx: usize = name.strip_prefix("cpu").and_then(|s| s.parse().ok()).ok_or(ENOENT)?;
            if idx >= ncpu() { return Err(ENOENT); }
            file(String::from("1\n"))
        }
        ["kernel"] => dir(alloc::vec![(String::from("osrelease"), stub(false)), (String::from("ostype"), stub(false)), (String::from("hostname"), stub(false))]),
        ["kernel", "osrelease"] => file(String::from("6.1.0-hkos\n")),
        ["kernel", "ostype"] => file(String::from("Linux\n")),
        ["kernel", "hostname"] => file(String::from("hkos\n")),
        ["class"] => dir(alloc::vec![(String::from("net"), stub(true)), (String::from("drm"), stub(true))]),
        ["class", "drm"] => dir(alloc::vec![(String::from("card0"), stub(true))]),
        ["class", "drm", "card0"] => dir(alloc::vec![(String::from("dev"), stub(false))]),
        ["class", "drm", "card0", "dev"] => file(String::from("226:0\n")),
        ["class", "net"] => {
            let mut v = alloc::vec![(String::from("lo"), stub(true))];
            for nic in crate::drivers::nic::list() {
                v.push((format!("eth{}", nic.index), stub(true)));
            }
            dir(v)
        }
        ["class", "net", "lo"] => dir(["operstate", "address", "mtu", "carrier", "type", "ifindex"].iter().map(|n| (String::from(*n), stub(false))).collect()),
        ["class", "net", "lo", "operstate"] => file(String::from("unknown\n")),
        ["class", "net", "lo", "address"] => file(String::from("00:00:00:00:00:00\n")),
        ["class", "net", "lo", "mtu"] => file(String::from("65536\n")),
        ["class", "net", "lo", "carrier"] => file(String::from("1\n")),
        ["class", "net", "lo", "type"] => file(String::from("772\n")),
        ["class", "net", "lo", "ifindex"] => file(String::from("1\n")),
        ["class", "net", name] => {
            let idx: usize = name.strip_prefix("eth").and_then(|s| s.parse().ok()).ok_or(ENOENT)?;
            if !crate::drivers::nic::list().iter().any(|n| n.index == idx) { return Err(ENOENT); }
            dir(["operstate", "address", "mtu", "carrier", "type", "ifindex"].iter().map(|n| (String::from(*n), stub(false))).collect())
        }
        ["class", "net", name, attr] => {
            let idx: usize = name.strip_prefix("eth").and_then(|s| s.parse().ok()).ok_or(ENOENT)?;
            let nic = crate::drivers::nic::list().into_iter().find(|n| n.index == idx).ok_or(ENOENT)?;
            let (up, m) = (nic.link_up, nic.mac);
            match *attr {
                "operstate" => file(String::from(if up { "up\n" } else { "down\n" })),
                "address" => file(format!("{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}\n", m[0], m[1], m[2], m[3], m[4], m[5])),
                "mtu" => file(String::from("1500\n")),
                "carrier" => file(String::from(if up { "1\n" } else { "0\n" })),
                "type" => file(String::from("1\n")),
                "ifindex" => file(format!("{}\n", idx + 2)),
                _ => return Err(ENOENT),
            }
        }
        _ => return Err(ENOENT),
    })
}
