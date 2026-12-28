// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Processes: address space, capability handle table, threads, lifecycle.
use crate::fs::OpenFile;
use crate::ipc::Endpoint;
use crate::mm::vmm::{self, AddressSpace, PROT_R, PROT_W, PROT_X};
use crate::sched::{self, Pid, Tid, WaitQueue};
use crate::sync::SpinLock;
use crate::syscall::*;
use alloc::{collections::BTreeMap, string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering};

pub const RIGHT_READ: u32 = 1; pub const RIGHT_WRITE: u32 = 2; pub const RIGHT_DUP: u32 = 4; pub const RIGHT_TRANSFER: u32 = 8;
pub const MAX_HANDLES: usize = 256;

#[derive(Clone)]
pub enum Object { Console, File(Arc<OpenFile>), Channel(Arc<Endpoint>), Pipe(Arc<crate::linux::PipeEnd>), Socket(Arc<crate::linux_net::Socket>),
    /// Linux character devices: 0 /dev/null, 1 /dev/zero, 2 /dev/urandom and /dev/random, 3 /dev/full.
    Dev(u8),
    /// eventfd, epoll and pseudo-terminal descriptors of the Linux personality (linux_tty.rs).
    Special(Arc<dyn crate::linux_tty::Special>),
    /// Native HKOS shared memory object.
    Shm(Arc<crate::ipc::ShmObject>),
    /// Native HKOS waitable event object.
    Event(Arc<crate::events::EventObject>) }
#[derive(Clone)]
pub struct Handle { pub obj: Object, pub rights: u32 }
#[derive(Clone, Default)]
pub struct HandleTable { slots: Vec<Option<Handle>> }
impl HandleTable {
    /// Descriptor aliases of one open description, excluding independent opens of the same node.
    pub fn io_aliases(&self, fd:u64) -> Result<Vec<u64>,i64> {
        let source = self.get(fd,0)?;
        let mut ids = Vec::new();
        for (index,slot) in self.slots.iter().enumerate() {
            let Some(other) = slot else { continue; };
            let same = match (&source.obj,&other.obj) {
                (Object::File(a),Object::File(b)) => Arc::ptr_eq(a,b),
                (Object::Pipe(a),Object::Pipe(b)) => Arc::ptr_eq(a,b),
                _ => false,
            };
            if same { ids.push(index as u64); }
        }
        if ids.is_empty() { Err(EBADF) } else { Ok(ids) }
    }

    pub fn insert(&mut self, h: Handle) -> Result<u64, i64> {
        if let Some(i) = self.slots.iter().position(|s| s.is_none()) { self.slots[i] = Some(h); return Ok(i as u64); }
        if self.slots.len() >= MAX_HANDLES { return Err(EMFILE); }
        self.slots.push(Some(h)); Ok(self.slots.len() as u64 - 1)
    }
    pub fn get(&self, id: u64, need: u32) -> Result<Handle, i64> {
        let h = self.slots.get(id as usize).and_then(|s| s.clone()).ok_or(EBADF)?;
        if h.rights & need != need { return Err(EPERM); }
        Ok(h)
    }
    pub fn remove(&mut self, id: u64) -> Result<Handle, i64> { self.slots.get_mut(id as usize).and_then(|s| s.take()).ok_or(EBADF) }
    /// Place `h` at exactly `id` (dup2), replacing whatever was there.
    pub fn insert_at(&mut self, id: u64, h: Handle) -> Result<u64, i64> {
        let i = id as usize; if i >= MAX_HANDLES { return Err(EBADF); }
        if self.slots.len() <= i { self.slots.resize(i + 1, None); }
        self.slots[i] = Some(h); Ok(id)
    }
    pub fn count(&self) -> usize { self.slots.iter().filter(|s| s.is_some()).count() }
    /// Hold the table lock through publication so rollback cannot remove reused IDs.
    pub fn publish_pair(&mut self, a: Handle, b: Handle, publish: impl FnOnce(u64, u64) -> Result<(), i64>) -> Result<(), i64> {
        let ha = self.insert(a)?;
        let hb = match self.insert(b) { Ok(id) => id, Err(e) => { let _ = self.remove(ha); return Err(e); } };
        if let Err(e) = publish(ha, hb) { let _ = self.remove(ha); let _ = self.remove(hb); return Err(e); }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PState { Running, Exited(i64) }

struct PipelineState { closed: bool, stopped_by: Option<u32>, epoch: u64, admission: u64, stop_started_ms: u64 }
static STOP_EPOCH: AtomicU64 = AtomicU64::new(1);
impl PipelineState { fn new(closed: bool) -> Self { Self { closed, stopped_by: None, epoch: 0, admission: 0, stop_started_ms: 0 } } }

pub struct Process {
    pub pid: Pid, pub ppid: Pid, pub name: String,
    pub pipeline_group: AtomicU64,
    pub pipeline_owner: AtomicU64,
    pipeline_closed: Arc<SpinLock<PipelineState>>,
    /// Inherited filesystem credentials. The initial user session is uid/gid 1000.
    pub uid: u32, pub gid: u32,
    pub space: SpinLock<AddressSpace>,
    pub handles: SpinLock<HandleTable>,
    pub threads: SpinLock<Vec<Tid>>,
    pub unreaped: SpinLock<usize>,
    pub state: SpinLock<PState>,
    pub child_exit: WaitQueue,
    pub cpu_ticks: AtomicU64,
    pub syscall_count: AtomicU64,
    pub fault_count: AtomicU64,
    pub ipc_count: AtomicU64,
    pub memory_freed: core::sync::atomic::AtomicBool,
    /// User signal handler entry points (0 = default action: terminate).
    pub sig_handlers: SpinLock<[u64; 32]>,
    /// Best (lowest) priority this process's threads may ask for. Inherited from the parent and
    /// can only be raised (made less privileged), so a sandboxed app cannot claim UI priority.
    pub prio_floor: core::sync::atomic::AtomicU8,
    /// Linux personality state; `None` for HKOS native programs.
    pub linux: SpinLock<Option<crate::linux::State>>,
    /// Windows personality state; `None` unless the program is a PE executable.
    pub windows: SpinLock<Option<crate::windows::State>>,
    pub windows32: SpinLock<Option<crate::windows32::State>>,
}

// Serialize personality publication with group admission and snapshot validation.
// Lock order: group gate -> personality state (never the reverse here).
impl Process {
    pub(crate) fn set_linux_personality(&self, state: crate::linux::State) {
        let mut gate = self.pipeline_closed.lock();
        *self.linux.lock() = Some(state);
        gate.admission = gate.admission.wrapping_add(1);
    }
    pub(crate) fn set_windows_personality(&self, state: crate::windows::State) {
        let mut gate = self.pipeline_closed.lock();
        *self.windows.lock() = Some(state);
        gate.admission = gate.admission.wrapping_add(1);
    }
    pub(crate) fn set_windows32_personality(&self, state: crate::windows32::State) {
        let mut gate = self.pipeline_closed.lock();
        *self.windows32.lock() = Some(state);
        gate.admission = gate.admission.wrapping_add(1);
    }
}

static PROCS: SpinLock<BTreeMap<Pid, Arc<Process>>> = SpinLock::new(BTreeMap::new());
const MAX_GROUPS_PER_OWNER: usize = 64;
const MAX_PIPELINE_GROUPS: usize = 1024;
static PIPELINE_GROUPS: SpinLock<BTreeMap<(Pid, u64), Arc<SpinLock<PipelineState>>>> = SpinLock::new(BTreeMap::new());
static NEXT_PID: AtomicU64 = AtomicU64::new(1);

pub fn get(pid: Pid) -> Option<Arc<Process>> { PROCS.lock().get(&pid).cloned() }
pub fn current() -> Option<Arc<Process>> { get(sched::current_pid()) }
pub fn account_tick(pid: Pid) { if let Some(p) = PROCS.try_lock().and_then(|m| m.get(&pid).cloned()) { p.cpu_ticks.fetch_add(1, Ordering::Relaxed); } }

pub(crate) fn default_handles() -> HandleTable {
    let mut t = HandleTable::default();
    let _ = t.insert(Handle { obj: Object::Console, rights: RIGHT_READ | RIGHT_DUP });
    let _ = t.insert(Handle { obj: Object::Console, rights: RIGHT_WRITE | RIGHT_DUP });
    let _ = t.insert(Handle { obj: Object::Console, rights: RIGHT_WRITE | RIGHT_DUP });
    t
}

/// uid/gid for processes with no parent (the signed-in session); set at sign-in.
pub static SESSION_UID: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(1000);
/// The signed-in account is an administrator (set at sign-in).
pub static SESSION_ADMIN: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// The package manager runs as root only when the read-only system copy is started by the administrator's session;
/// hk itself installs only signature-verified packages and removes only files its database records.
pub const PACKAGE_TOOL: &str = "/bin/hk";
pub const SUDO_TOOL: &str = "/bin/sudo";
pub const SU_TOOL: &str = "/bin/su";
fn elevate_package_tool(path: &str, parent_uid: u32) -> bool {
    (path == PACKAGE_TOOL || path == SUDO_TOOL || path == SU_TOOL)
        && SESSION_ADMIN.load(Ordering::SeqCst)
        && parent_uid == SESSION_UID.load(Ordering::SeqCst)
        && crate::fs::lookup(path).is_ok_and(|n| n.readonly)
}
pub(crate) fn register(ppid: Pid, name: &str, space: AddressSpace, handles: HandleTable) -> Arc<Process> { register_as(ppid, name, space, handles, false) }
pub(crate) fn register_as(ppid: Pid, name: &str, space: AddressSpace, handles: HandleTable, elevate: bool) -> Arc<Process> {
    register_grouped(ppid, name, space, handles, elevate, None)
}
fn register_grouped(ppid: Pid, name: &str, space: AddressSpace, handles: HandleTable, elevate: bool, group: Option<u64>) -> Arc<Process> {
    let pid = NEXT_PID.fetch_add(1, Ordering::Relaxed);
    let parent = get(ppid);
    let (uid, gid) = parent.as_ref().map(|p| (p.uid, p.gid)).unwrap_or_else(|| { let u = SESSION_UID.load(Ordering::Relaxed); (u, u) });
    let (uid, gid) = if elevate { (0, 0) } else { (uid, gid) };
    let pipeline_closed = match group {
        Some(0) => {
            let mut groups = PIPELINE_GROUPS.lock();
            let full = groups.len() >= MAX_PIPELINE_GROUPS || groups.keys().filter(|(owner, _)| *owner == ppid).count() >= MAX_GROUPS_PER_OWNER;
            let gate = Arc::new(SpinLock::new(PipelineState::new(full)));
            if !full { groups.insert((ppid, pid), gate.clone()); }
            gate
        },
        Some(g) => PIPELINE_GROUPS.lock().get(&(ppid, g)).cloned().unwrap_or_else(|| Arc::new(SpinLock::new(PipelineState::new(true)))),
        None => parent.as_ref().map(|p| p.pipeline_closed.clone()).unwrap_or_else(|| Arc::new(SpinLock::new(PipelineState::new(false)))),
    };
    let p = Arc::new(Process { pipeline_closed, pid, ppid, name: name.into(), pipeline_group: AtomicU64::new(parent.as_ref().map(|p| p.pipeline_group.load(Ordering::Acquire)).unwrap_or(0)), pipeline_owner: AtomicU64::new(parent.as_ref().map(|p| p.pipeline_owner.load(Ordering::Acquire)).unwrap_or(0)), uid, gid, space: SpinLock::new(space), handles: SpinLock::new(handles),
        threads: SpinLock::new(Vec::new()), unreaped: SpinLock::new(0), state: SpinLock::new(PState::Running), child_exit: WaitQueue::new(),
        cpu_ticks: AtomicU64::new(0), syscall_count: AtomicU64::new(0), fault_count: AtomicU64::new(0), ipc_count: AtomicU64::new(0), memory_freed: core::sync::atomic::AtomicBool::new(false), sig_handlers: SpinLock::new([0; 32]),
        prio_floor: core::sync::atomic::AtomicU8::new(get(ppid).map(|pp| pp.prio_floor.load(Ordering::Relaxed)).unwrap_or(sched::PRIO_UI)), linux: SpinLock::new(None), windows: SpinLock::new(None), windows32: SpinLock::new(None) });
    if let Some(g) = group { p.pipeline_owner.store(ppid, Ordering::Release); p.pipeline_group.store(if g == 0 { pid } else { g }, Ordering::Release); }
    {
        let mut gate = p.pipeline_closed.lock();
        PROCS.lock().insert(pid, p.clone());
        gate.admission = gate.admission.wrapping_add(1);
    }
    p
}

pub(crate) fn add_thread(p: &Arc<Process>, frame: crate::arch::idt::TrapFrame, inherit: bool) -> Result<Tid, i64> {
    add_thread_with(p, frame, inherit, None, |_| Ok(()))
}
/// Publish a Windows initial thread only after its TEB client IDs have been written.
pub(crate) fn add_windows_thread(p: &Arc<Process>, frame: crate::arch::idt::TrapFrame, teb: u64) -> Result<Tid, i64> {
    add_windows_thread_with(p, frame, teb, |_| Ok(()))
}
pub(crate) fn add_windows_thread_with(p: &Arc<Process>, frame: crate::arch::idt::TrapFrame, teb: u64, prep: impl FnOnce(Tid) -> Result<(), i64>) -> Result<Tid, i64> {
    add_windows_thread_start(p,frame,teb,false,prep)
}
pub(crate) fn add_windows_thread_start(p: &Arc<Process>, frame: crate::arch::idt::TrapFrame, teb: u64, suspended:bool, prep: impl FnOnce(Tid) -> Result<(), i64>) -> Result<Tid, i64> {
    let mut gate = p.pipeline_closed.lock();
    if gate.closed { return Err(EPERM); }
    gate.admission = gate.admission.wrapping_add(1);
    let root = p.space.lock().root;
    *p.unreaped.lock() += 1;
    let mut threads = p.threads.lock();
    match sched::spawn_user_with_gs(p.pid, &p.name, root, frame, false, None, Some(teb), suspended, |tid| {
        let mut ids = [0u8; 16]; ids[..8].copy_from_slice(&p.pid.to_le_bytes()); ids[8..].copy_from_slice(&tid.to_le_bytes());
        let written = p.space.lock().copy_out(teb + 0x40, &ids);
        if written { prep(tid) } else { Err(crate::syscall::EFAULT) }
    }) {
        Ok(tid) => { threads.push(tid); Ok(tid) }
        Err(e) => { *p.unreaped.lock() -= 1; Err(e) }
    }
}
/// `prep(tid)` runs before the thread can be scheduled; an error aborts creation.
pub(crate) fn add_thread_with(p: &Arc<Process>, frame: crate::arch::idt::TrapFrame, inherit: bool, tls: Option<u64>, prep: impl FnOnce(Tid) -> Result<(), i64>) -> Result<Tid, i64> {
    let mut gate = p.pipeline_closed.lock();
    if gate.closed { return Err(EPERM); }
    gate.admission = gate.admission.wrapping_add(1);
    let root = p.space.lock().root;
    // Register the thread count before it can possibly run and exit.
    *p.unreaped.lock() += 1;
    let mut threads = p.threads.lock();
    match sched::spawn_user_with(p.pid, &p.name, root, frame, inherit, tls, prep) {
        Ok(tid) => { threads.push(tid); Ok(tid) }
        Err(e) => { *p.unreaped.lock() -= 1; Err(e) }
    }
}

/// Load an ELF executable from the VFS and start it.
pub fn spawn(path: &str, args: &[u8], ppid: Pid) -> Result<Pid, i64> {
    spawn_native(path, args, ppid, None, false, None)
}
/// Spawn a native HKOS ELF with explicitly selected standard handles.
pub(crate) fn spawn_redirected(path: &str, args: &[u8], parent: &Process, ids: [u64; 3], group: Option<u64>) -> Result<Pid, i64> {
    let mut handles = HandleTable::default();
    {
        let source = parent.handles.lock();
        for (i, id) in ids.into_iter().enumerate() {
            let need = if i == 0 { RIGHT_READ } else { RIGHT_WRITE };
            let h = source.get(id, need | RIGHT_DUP)?;
            handles.insert_at(i as u64, h)?;
        }
    }
    spawn_native(path, args, parent.pid, Some(handles), false, group)
}
/// Desktop-only entry: a fixed read-only hk executable, fixed protocol operations and private handles.
/// The child is published with its output handles BEFORE the first user instruction can run.
pub(crate) fn spawn_package_ui(args: &str, handles: HandleTable) -> Result<Arc<Process>, i64> {
    if !hkos_kernel::programs::command_ok(args) || !crate::fs::lookup(PACKAGE_TOOL).is_ok_and(|n| n.readonly) { return Err(EPERM); }
    let pid = spawn_native(PACKAGE_TOOL, args.as_bytes(), 0, Some(handles), true, None)?;
    get(pid).ok_or(ECHILD)
}
fn spawn_native(path: &str, args: &[u8], ppid: Pid, handles: Option<HandleTable>, package_ui: bool, group: Option<u64>) -> Result<Pid, i64> {
    // Linux trees use symbolic links for programs and whole directories (e.g. Fedora's /bin -> usr/bin).
    let resolved = crate::linux::resolve(None, path, true).unwrap_or_else(|_| path.into()); let path = resolved.as_str();
    if let Some(parent) = get(ppid) { crate::fs::access(path, parent.uid, parent.gid, 5).map_err(|e| e.errno())?; }
    let node = crate::fs::lookup(path).map_err(|e| e.errno())?;
    node.ensure_loaded().map_err(|e| e.errno())?;
    if node.size() > 8 * 1024 * 1024 && handles.is_none() {
        let hdr = crate::fs::read_range(path, 0, 65536).map_err(|e| e.errno())?;
        if hdr.starts_with(b"\x7fELF\x02") {
            if let Ok(img) = hkos_kernel::linux_abi::parse_from_header(&hdr, node.size() as u64) {
                if hkos_kernel::linux_abi::is_linux(&img) {
                    return crate::linux::spawn_node(path, &node, img, args, ppid);
                }
            }
        }
    }
    let image = crate::fs::read_all(path).map_err(|e| e.errno())?;
    if image.starts_with(b"#!") && handles.is_none() {
        if path.ends_with("/usr/bin/chromium") {
            let elf_path = if path.starts_with("/home/user/.local") { "/home/user/.local/usr/lib/chromium/chromium" } else { "/usr/lib/chromium/chromium" };
            if crate::fs::lookup(elf_path).is_ok() {
                let mut combined = alloc::vec::Vec::from(b"--no-sandbox --disable-gpu --disable-dev-shm-usage" as &[u8]);
                if !args.is_empty() { combined.push(b' '); combined.extend_from_slice(args); }
                return spawn_native(elf_path, &combined, ppid, handles, package_ui, group);
            }
        }
        let line_end = image.iter().position(|&b| b == b'\n').unwrap_or(image.len()).min(256);
        if let Ok(first) = core::str::from_utf8(&image[2..line_end]) {
            let trimmed = first.trim();
            let mut parts = trimmed.splitn(2, char::is_whitespace);
            if let Some(interp) = parts.next().filter(|s| !s.is_empty() && *s != path) {
                let mut new_args = alloc::vec::Vec::new();
                if let Some(opt) = parts.next().map(str::trim).filter(|s| !s.is_empty()) {
                    new_args.extend_from_slice(opt.as_bytes());
                    new_args.push(b' ');
                }
                new_args.extend_from_slice(path.as_bytes());
                if !args.is_empty() { new_args.push(b' '); new_args.extend_from_slice(args); }
                return spawn_native(interp, &new_args, ppid, handles, package_ui, group);
            }
        }
    }
    if image.starts_with(b"\x7fELF\x01") { if handles.is_some() { return Err(ENOEXEC); } return crate::linux::spawn32(path, &image, args, ppid); }
    if crate::windows::is_pe(&image) && crate::windows32::is_pe32(&image) && !crate::windows::is_clr(&image) { if handles.is_some() { return Err(ENOEXEC); } return crate::windows32::spawn(path, &image, args, ppid); }
    if crate::windows::is_pe(&image) { if handles.is_some() { return Err(ENOEXEC); } return crate::windows::spawn(path, &image, args, ppid); }
    if let Ok(img) = hkos_kernel::linux_abi::parse(&image) {
        if hkos_kernel::linux_abi::is_linux(&img) { if handles.is_some() { return Err(ENOEXEC); } return crate::linux::spawn(path, &image, img, args, ppid); }
    }
    let header = hkos_boot::elf::validate_image(&image).ok_or(ENOEXEC)?;
    let mut space = AddressSpace::new().ok_or(ENOMEM)?;
    let fail = |mut s: AddressSpace, e: i64| { s.destroy(); Err(e) };
    for i in 0..header.program_count as usize {
        let Some(seg) = hkos_boot::elf::segment(&image, &header, i) else { continue; };
        if seg.memory_size == 0 { continue; }
        let start = crate::mm::align_down(seg.address, crate::mm::PAGE);
        let end = crate::mm::align_up(seg.address + seg.memory_size, crate::mm::PAGE);
        if !crate::mm::is_user_range(start, end - start) { return fail(space, ENOEXEC); }
        let prot = PROT_R | if seg.flags & 2 != 0 { PROT_W } else { 0 } | if seg.flags & 1 != 0 { PROT_X } else { 0 };
        if space.add_vma(start, end - start, prot).is_err() { return fail(space, ENOEXEC); }
        let data = &image[seg.offset as usize..(seg.offset + seg.file_size) as usize];
        if space.map_with_data(seg.address, seg.memory_size, data, prot).is_err() { return fail(space, ENOMEM); }
    }
    if !vmm::in_user(header.entry) { return fail(space, ENOEXEC); }
    // ASLR: up to 1 GiB of stack offset and 16 TiB of mmap base offset, page-granular.
    let r = crate::random::u64();
    let stack_top = vmm::USER_STACK_TOP - (r & 0x3FFFF) * crate::mm::PAGE;
    space.mmap_next = vmm::MMAP_BASE + ((r >> 18) & 0xFFF_FFFF) * crate::mm::PAGE;
    let stack_base = stack_top - vmm::USER_STACK_SIZE;
    if space.add_vma(stack_base, vmm::USER_STACK_SIZE, PROT_R | PROT_W).is_err() { return fail(space, ENOMEM); }
    let args = &args[..args.len().min(4000)];
    let args_addr = (stack_top - args.len() as u64 - 16) & !15;
    if !space.copy_out(args_addr, args) { return fail(space, ENOMEM); }
    let rsp = args_addr - 8; // as if a return address had been pushed
    let name = path.rsplit('/').next().unwrap_or(path);
    let elevate = get(ppid).is_some_and(|pp| elevate_package_tool(path, pp.uid)) || (package_ui && elevate_package_tool(path, SESSION_UID.load(Ordering::SeqCst)));
    let p = register_grouped(ppid, name, space, handles.unwrap_or_else(default_handles), elevate, group);
    if elevate { crate::audit::log(&alloc::format!("package tool elevated pid={} for session uid={}", p.pid, SESSION_UID.load(Ordering::SeqCst))); }
    crate::audit::log(&alloc::format!("exec pid={} parent={} path={}", p.pid, ppid, path));
    let _ = crate::events::publish(hkos_kernel::events::EventTopic::ProcessSpawn, p.pid, alloc::format!("exec {} (ppid {})", path, ppid));
    if group == Some(0) { crate::console::bind_new_native_group(ppid, p.pid); }
    let frame = sched::user_frame(header.entry, rsp, args_addr, args.len() as u64);
    if let Err(e) = add_thread(&p, frame, false) { discard_unstarted(&p); return Err(e); }
    Ok(p.pid)
}

pub fn spawn_thread(p: &Arc<Process>, entry: u64, stack_top: u64, arg: u64) -> Result<Tid, i64> {
    if !vmm::in_user(entry) || !vmm::in_user(stack_top) { return Err(EFAULT); }
    let frame = sched::user_frame(entry, (stack_top & !15) - 8, arg, 0);
    add_thread(p, frame, false)
}

pub fn fork(parent: &Arc<Process>, frame: &crate::arch::idt::TrapFrame) -> Result<Pid, i64> {
    let child_space = parent.space.lock().fork();
    crate::arch::smp::shootdown();
    let child_space = child_space.ok_or(ENOMEM)?;
    let handles = parent.handles.lock().clone();
    let c = register(parent.pid, &parent.name, child_space, handles);
    let mut f = *frame; f.rax = 0;
    *c.sig_handlers.lock() = *parent.sig_handlers.lock();
    if let Err(e) = add_thread(&c, f, true) { discard_unstarted(&c); return Err(e); }
    Ok(c.pid)
}

pub(crate) fn discard_unstarted(p: &Arc<Process>) {
    if p.pipeline_group.load(Ordering::Acquire) == p.pid { let _ = release_pipeline_group(p.pipeline_owner.load(Ordering::Acquire), p.pid); }
    PROCS.lock().remove(&p.pid);
    *p.handles.lock() = HandleTable::default();
    p.space.lock().destroy();
    p.memory_freed.store(true, Ordering::Release);
}

pub fn authorize_control(caller: &Process, pid: Pid) -> Result<(), i64> {
    let target = get(pid).ok_or(ESRCH)?;
    if hkos_kernel::authorization::process_control(caller.uid, target.uid) { Ok(()) }
    else { crate::audit::log(&alloc::format!("denied: pid {} tried to control pid {}", caller.pid, pid)); Err(EPERM) }
}

/// A thread finished. When the last one exits, the process becomes a zombie.
pub fn thread_exited(pid: Pid, tid: Tid, code: i64) {
    let Some(p) = get(pid) else { return; };
    crate::windows::thread_cleanup(&p, tid, code);
    crate::windows32::thread_cleanup(&p, tid, code);
    crate::linux::thread_cleanup(&p, tid);
    // Locks this thread still holds pass to their best waiter instead of staying locked.
    crate::ipc::pi_thread_exit(pid, tid);
    let last = { let mut t = p.threads.lock(); t.retain(|&x| x != tid); t.is_empty() };
    if last {
        crate::console::release_native_foreground(pid);
        let gates: Vec<_> = {
            let mut groups = PIPELINE_GROUPS.lock();
            let gates = groups.iter().filter(|((owner, _), _)| *owner == pid).map(|(_, gate)| gate.clone()).collect();
            groups.retain(|(owner, _), _| *owner != pid);
            gates
        };
        for gate in gates { close_and_terminate_group(&p, &gate); }
        if p.windows.lock().is_some() || p.windows32.lock().is_some() { crate::win_user::gone(pid); }
        // The last worker may have been killed during process teardown.
        // Report the process exit status already published to its parent.
        let code = {
            let mut st=p.state.lock();
            match *st {
                PState::Exited(status)=>status,
                PState::Running=>{*st=PState::Exited(code);code}
            }
        };
        sched::kill_process_threads(pid);
        // Handles close now; memory is freed once every thread is reaped.
        *p.handles.lock() = HandleTable::default();
        crate::ipc::futex_cleanup(pid);
        crate::ipc::pi_cleanup(pid);
        crate::tcp::release_owner(pid);
        if let Some(parent) = get(p.ppid) { parent.child_exit.wake_all(); }
        crate::kprintln!("HKOS_PROCESS_EXIT pid={} name={} code={}", pid, p.name, code);
        let _ = crate::events::publish(hkos_kernel::events::EventTopic::ProcessExit, pid, alloc::format!("{} exited ({})", p.name, code));
    }
}
/// Called by the reaper once a thread's kernel stack is free.
pub fn thread_reaped(pid: Pid, tid: Tid) {
    let Some(p) = get(pid) else { return; };
    crate::windows32::thread_reaped(&p, tid);
    let remaining = { let mut u = p.unreaped.lock(); if *u == 0 { return; } *u -= 1; *u };
    if remaining == 0 && matches!(*p.state.lock(), PState::Exited(_)) && !p.memory_freed.load(Ordering::Acquire) {
        // The last reaper owns destruction; publish completion only afterwards.
        p.space.lock().destroy();
        p.memory_freed.store(true, Ordering::Release);
        // Orphans (parent gone or kernel-spawned) are removed immediately.
        if p.ppid == 0 || get(p.ppid).is_none() { PROCS.lock().remove(&pid); }
        if let Some(parent) = get(p.ppid) {
            parent.child_exit.wake_all();
            // Linux parents learn of the exit by SIGCHLD once the child is collectable (dash waits this way).
            if parent.linux.lock().is_some() { let _ = sched::signal_process(parent.pid, 17); }
        }
    }
}

/// Wait for a child to exit; returns its code and removes it.
pub fn wait(parent: &Arc<Process>, pid: Pid) -> Result<i64, i64> {
    loop {
        let child = get(pid).ok_or(ECHILD)?;
        if child.ppid != parent.pid { return Err(ECHILD); }
        {
            let st = *child.state.lock();
            if let PState::Exited(code) = st {
                if child.memory_freed.load(Ordering::Acquire) { PROCS.lock().remove(&pid); return Ok(code); }
            }
            parent.child_exit.prepare(Some(crate::time::ms_to_ticks(50)));
        }
        sched::schedule();
        sched::reap();
        if sched::current_killed() { return Err(EINTR); }
    }
}

/// Linux wait4: `sel` > 0 one child, -1 (or 0 / < -1: one process group per process here) any child.
/// Returns Ok(None) with `nohang` when children exist but none has exited yet.
pub fn wait_any(parent: &Arc<Process>, sel: i64, nohang: bool) -> Result<Option<(Pid, i64)>, i64> {
    loop {
        let kids: Vec<Arc<Process>> = PROCS.lock().values().filter(|c| c.ppid == parent.pid && c.pid != parent.pid && (sel <= 0 || c.pid == sel as u64) && !(sel < -1 && c.pid != (-sel) as u64 && c.pid != parent.pid)).cloned().collect();
        if kids.is_empty() { return Err(ECHILD); }
        for c in &kids {
            if let PState::Exited(code) = *c.state.lock() {
                if c.memory_freed.load(Ordering::Acquire) { PROCS.lock().remove(&c.pid); return Ok(Some((c.pid, code))); }
            }
        }
        if nohang { return Ok(None); }
        // A wake-up lost between the scan and here costs at most one 50 ms timeout.
        parent.child_exit.prepare(Some(crate::time::ms_to_ticks(50)));
        sched::schedule();
        sched::reap();
        if sched::current_killed() { return Err(EINTR); }
    }
}

pub fn kill(pid: Pid) -> Result<(), i64> {
    let p = get(pid).ok_or(ESRCH)?;
    { let mut st = p.state.lock(); if *st == PState::Running { *st = PState::Exited(-9); } }
    if sched::kill_process_threads(pid) == 0 { return Err(ESRCH); }
    Ok(())
}

pub struct Info { pub abi: &'static str, pub pid: Pid, pub ppid: Pid, pub uid: u32, pub name: String, pub threads: usize, pub pages: u64, pub ticks: u64, pub handles: usize, pub exited: bool }
pub fn list() -> Vec<Info> {
    let procs: Vec<Arc<Process>> = PROCS.lock().values().cloned().collect();
    procs.iter().map(|p| {
        let abi = if p.windows32.lock().is_some() { "Windows32" } else if p.windows.lock().is_some() { "Windows" } else if p.linux.lock().is_some() { "Linux" } else { "HKOS" };
        Info { abi, pid: p.pid, ppid: p.ppid, uid: p.uid, name: p.name.clone(), threads: p.threads.lock().len(),
        pages: p.space.lock().resident, ticks: p.cpu_ticks.load(Ordering::Relaxed), handles: p.handles.lock().count(),
        exited: !matches!(*p.state.lock(), PState::Running) } }).collect()
}
pub fn count() -> usize { PROCS.lock().len() }

/// Only the creating shell may join or signal its pipeline group.
pub fn owns_pipeline_group(owner: Pid, group: u64) -> bool {
    group != 0 && PIPELINE_GROUPS.lock().contains_key(&(owner, group))
}
/// Close admission before taking a member snapshot. Do not hold registry or
/// process-table locks while requesting scheduler termination.
fn close_and_terminate_group(owner: &Process, gate: &Arc<SpinLock<PipelineState>>) -> u64 {
    { let mut state = gate.lock(); state.closed = true; state.stopped_by = None; }
    let members: Vec<_> = PROCS.lock().values().filter(|p|
        p.pid > 1 && p.pid != owner.pid && Arc::ptr_eq(&p.pipeline_closed, gate)
    ).cloned().collect();
    let mut delivered = 0;
    for member in members {
        sched::wake_native_suspended(member.pid);
        if authorize_control(owner, member.pid).is_ok() && kill(member.pid).is_ok() {
            delivered += 1;
        }
    }
    delivered
}
/// Release the owner's registry reference and request termination of remaining members.
pub fn release_pipeline_group(owner: Pid, group: u64) -> Result<u64, i64> {
    let gate = PIPELINE_GROUPS.lock().remove(&(owner, group)).ok_or(ESRCH)?;
    if let Some(p) = get(owner) { Ok(close_and_terminate_group(&p, &gate)) }
    else {
        { let mut state = gate.lock(); state.closed = true; state.stopped_by = None; }
        let members: Vec<_> = PROCS.lock().values().filter(|p| Arc::ptr_eq(&p.pipeline_closed, &gate)).cloned().collect();
        for p in members { sched::wake_native_suspended(p.pid); }
        Ok(0)
    }
}
pub fn signal_pipeline_group(caller: &Process, group: u64, sig: u32) -> Result<u64, i64> {
    if group == 0 || !matches!(sig, 2 | 9 | 18 | 19) { return Err(EINVAL); }
    let gate = PIPELINE_GROUPS.lock().get(&(caller.pid, group)).cloned().ok_or(ESRCH)?;
    signal_pipeline_gate(caller, gate, sig)
}
fn signal_pipeline_gate(caller: &Process, gate: Arc<SpinLock<PipelineState>>, sig: u32) -> Result<u64, i64> {
    {
        let mut state = gate.lock();
        match sig {
            2 | 9 => { state.closed = true; state.stopped_by = None; },
            19 if !state.closed => { state.stopped_by = Some(caller.uid); state.epoch = STOP_EPOCH.fetch_add(1, Ordering::Relaxed); state.stop_started_ms = crate::time::uptime_ms(); },
            19 => return Err(EPERM),
            18 => state.stopped_by = None,
            _ => unreachable!(),
        }
    }
    let members: Vec<Arc<Process>> = PROCS.lock().values().filter(|p| Arc::ptr_eq(&p.pipeline_closed, &gate) && p.pid > 1 && p.pid != caller.pid).cloned().collect();
    let mut delivered = 0;
    for p in members {
        // A new stop generation also wakes old-generation waiters.
        sched::wake_native_suspended(p.pid);
        if authorize_control(caller, p.pid).is_err() { continue; }
        let ok = match sig {
            18 | 19 => {
                if p.linux.lock().is_some() || p.windows.lock().is_some() || p.windows32.lock().is_some() { false }
                else { if sig == 19 { sched::nudge_native_stop(p.pid); } true }
            },
            9 => kill(p.pid).is_ok(),
            _ => sched::signal_process(p.pid, sig).is_ok()
        };
        if ok { delivered += 1; }
    }
    Ok(delivered)
}

/// Desktop control is restricted to sessions authorized to control the owner.
/// The existing owner-scoped operation retains its member credential checks.
pub fn desktop_signal_pipeline_group(uid: u32, owner: Pid, group: u64, sig: u32) -> Result<u64, i64> {
    if !matches!(sig, 9 | 18 | 19) || owner <= 1 { return Err(EINVAL); }
    let p = get(owner).ok_or(ESRCH)?;
    if !hkos_kernel::authorization::process_control(uid, p.uid) { return Err(EPERM); }
    signal_pipeline_group(&p, group, sig)
}

/// Retain the exact group identity while a desktop confirmation is pending.
#[derive(Clone)]
pub struct DesktopJobToken { owner: Pid, group: u64, gate: Arc<SpinLock<PipelineState>> }
impl PartialEq for DesktopJobToken { fn eq(&self, other: &Self) -> bool { self.owner == other.owner && self.group == other.group && Arc::ptr_eq(&self.gate, &other.gate) } }
impl DesktopJobToken { pub fn group(&self) -> u64 { self.group } pub fn key(&self) -> (Pid,u64) { (self.owner,self.group) } }
pub fn desktop_job_token(uid: u32, owner: Pid, group: u64) -> Result<DesktopJobToken, i64> {
    let p = get(owner).ok_or(ESRCH)?;
    if owner <= 1 || !hkos_kernel::authorization::process_control(uid, p.uid) { return Err(EPERM); }
    let gate = PIPELINE_GROUPS.lock().get(&(owner, group)).cloned().ok_or(ESRCH)?;
    Ok(DesktopJobToken { owner, group, gate })
}
pub fn desktop_confirm_job(uid: u32, token: DesktopJobToken) -> Result<u64, i64> {
    desktop_signal_job_token(uid, &token, 9)
}
pub fn desktop_signal_job_token(uid: u32, token: &DesktopJobToken, sig: u32) -> Result<u64,i64> {
    if !matches!(sig, 9 | 18 | 19) { return Err(EINVAL); }
    let p = get(token.owner).ok_or(ESRCH)?;
    if !hkos_kernel::authorization::process_control(uid, p.uid) { return Err(EPERM); }
    let current = PIPELINE_GROUPS.lock().get(&(token.owner, token.group)).cloned().ok_or(ESRCH)?;
    if !Arc::ptr_eq(&current, &token.gate) { return Err(ESRCH); }
    signal_pipeline_gate(&p, token.gate.clone(), sig)
}

/// Owner-scoped diagnostic: count group members with registered threads.
/// A zero count is a snapshot, not a scheduler/reaper barrier.
pub fn pipeline_group_active(owner: Pid, group: u64) -> Result<u64, i64> {
    if !owns_pipeline_group(owner, group) { return Err(ESRCH); }
    let members: Vec<_> = PROCS.lock().values().filter(|p| p.pipeline_owner.load(Ordering::Acquire) == owner && p.pipeline_group.load(Ordering::Acquire) == group).cloned().collect();
    Ok(members.iter().filter(|p| !p.threads.lock().is_empty()).count() as u64)
}

/// Shared suspension policy covers late joiners and descendants, without
/// suspending foreign personalities or bypassing credential authorization.
pub fn native_stop_epoch(p: &Process) -> u64 {
    let (uid, epoch) = { let state = p.pipeline_closed.lock(); (state.stopped_by, state.epoch) };
    let Some(uid) = uid else { return 0; };
    if hkos_kernel::authorization::process_control(uid, p.uid)
        && p.linux.lock().is_none() && p.windows.lock().is_none() && p.windows32.lock().is_none() { epoch } else { 0 }
}
/// Packed snapshot: low 31 bits live eligible tasks, next 31 acknowledged,
/// bit 62 indicates an active stop request. Not a suspension barrier.
pub fn pipeline_stop_snapshot(owner: Pid, group: u64, parked_only: bool) -> Result<u64, i64> {
    pipeline_stop_snapshot_timed(owner, group, parked_only).map(|(bits, _)| bits)
}
/// Diagnostic elapsed time belongs to the same validated stop generation.
pub fn pipeline_stop_snapshot_timed(owner: Pid, group: u64, parked_only: bool) -> Result<(u64,u64), i64> {
    let gate = PIPELINE_GROUPS.lock().get(&(owner, group)).cloned().ok_or(ESRCH)?;
    let (uid, epoch, admission, closed) = { let s = gate.lock(); (s.stopped_by, s.epoch, s.admission, s.closed) };
    let members: Vec<_> = PROCS.lock().values().filter(|p| Arc::ptr_eq(&p.pipeline_closed, &gate)).cloned().collect();
    let eligible = || -> Vec<Pid> { members.iter().filter(|p| uid.map_or(true, |u| hkos_kernel::authorization::process_control(u,p.uid)) && p.linux.lock().is_none() && p.windows.lock().is_none() && p.windows32.lock().is_none()).map(|p| p.pid).collect() };
    let pids = eligible();
    let (live, ack) = sched::native_stop_counts(&pids, if uid.is_some() { epoch } else { 0 }, parked_only);
    // Reject observed personality eligibility changes during scheduler sampling.
    // Do not acquire personality locks while holding the group or scheduler lock.
    // Publication setters also advance admission, detecting intervening replacements.
    // This remains an optimistic scheduler observation, not a suspension barrier.
    if eligible() != pids { return Err(EAGAIN); }
    let s = gate.lock();
    if s.stopped_by != uid || s.epoch != epoch || s.admission != admission || s.closed != closed { return Err(EAGAIN); }
    let elapsed = if uid.is_some() { crate::time::uptime_ms().saturating_sub(s.stop_started_ms) } else { 0 };
    drop(s);
    let current = PIPELINE_GROUPS.lock().get(&(owner, group)).cloned().ok_or(ESRCH)?;
    if !Arc::ptr_eq(&current, &gate) { return Err(EAGAIN); }
    Ok((live.min(0x7fff_ffff) | (ack.min(0x7fff_ffff) << 31) | ((uid.is_some() as u64) << 62), elapsed))
}
