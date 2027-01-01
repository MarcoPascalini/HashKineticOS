// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! HKOS Windows personality (M1 apps track): runs x86-64 PE32+ console and GUI programs natively, without Wine.
//! The PE is parsed by pure/pe.rs, mapped with per-section W^X protections and relocated; every import
//! is bound to an HKOS thunk (`mov eax, 0x5700_0000|slot; mov r10, rcx; syscall; ret`) so a Win32 call
//! enters here with the Windows x64 arguments (rcx->r10, rdx, r8, r9, then the stack above the 32-byte
//! shadow space). APIs live in three groups: kernel32 (this file), user32/gdi32 (win_user.rs, windows on the
//! HKOS desktop) and the msvcrt/ucrt C runtime subset (win_crt.rs). Calls back into the program (window
//! procedures, _initterm, atexit) rewrite the trap frame to call the target with a return address on the
//! callback-return stub, keeping a continuation stack; nothing runs the program's code in kernel mode.
//! An import outside the implemented set stops the program with HKOS_WIN_UNIMPLEMENTED naming dll!function;
//! GetProcAddress returns NULL for imports that are outside the implemented set. Threads, sections,
//! exception dispatch, DLL resolution, COM and GDI/DC support are partial and must not be inferred
//! complete from successful import resolution alone.
use crate::process::{self, Object, Process, RIGHT_READ, RIGHT_WRITE};
use crate::mm::vmm::{self, AddressSpace, PROT_R, PROT_W, PROT_X};
use crate::sched;
use crate::syscall::{copy_in, copy_out};
use crate::arch::idt::TrapFrame;
use alloc::{collections::{BTreeMap, BTreeSet, VecDeque}, format, string::String, sync::Arc, vec, vec::Vec};
use hkos_kernel::pe::{self, Symbol};

const ENOEXEC: i64 = -8; const ENOMEM: i64 = -12;
pub const THUNK_MAGIC: u64 = 0x5700_0000;
const EXIT_SLOT: u64 = 0xFFFF; const CALLBACK_SLOT: u64 = 0xFFFE;
/// Spare thunk slots for GetProcAddress results.
const DYN_SLOTS: usize = 512;
const MAX_NEST: usize = 64;
pub(crate) const INVALID_HANDLE: u64 = u64::MAX;
// Win32 error codes
pub(crate) const ERROR_FILE_NOT_FOUND: u32 = 2; pub(crate) const ERROR_PATH_NOT_FOUND: u32 = 3; pub(crate) const ERROR_ACCESS_DENIED: u32 = 5;
pub(crate) const ERROR_INVALID_HANDLE: u32 = 6; pub(crate) const ERROR_NOT_ENOUGH_MEMORY: u32 = 8; pub(crate) const ERROR_NO_MORE_FILES: u32 = 18;
pub(crate) const ERROR_NOT_SUPPORTED: u32 = 50;
pub(crate) const ERROR_SHARING_VIOLATION: u32 = 32;
pub(crate) const ERROR_FILE_EXISTS: u32 = 80; pub(crate) const ERROR_INVALID_PARAMETER: u32 = 87; pub(crate) const ERROR_BROKEN_PIPE: u32 = 109; pub(crate) const ERROR_DISK_FULL: u32 = 112; pub(crate) const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const ERROR_SEM_TIMEOUT: u32 = 121;
const ERROR_INVALID_NAME: u32 = 123;
const ERROR_BAD_PIPE: u32 = 230;
const ERROR_PIPE_BUSY: u32 = 231;
const ERROR_NO_DATA: u32 = 232;
const ERROR_PIPE_NOT_CONNECTED: u32 = 233;
const ERROR_MORE_DATA: u32 = 234;
const ERROR_WAIT_TIMEOUT: u32 = 258;
const ERROR_PIPE_CONNECTED: u32 = 535;
const ERROR_PIPE_LISTENING: u32 = 536;
const ERROR_IO_PENDING: u32 = 997;
const PIPE_ACCESS_INBOUND: u32 = 1;
const PIPE_ACCESS_OUTBOUND: u32 = 2;
const PIPE_ACCESS_DUPLEX: u32 = 3;
const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
const PIPE_NOWAIT: u32 = 0x0000_0001;
const PIPE_READMODE_MESSAGE: u32 = 0x0000_0002;
const PIPE_TYPE_MESSAGE: u32 = 0x0000_0004;
const WAIT_IO_COMPLETION: u64 = 0xC0;
pub(crate) const ERROR_MOD_NOT_FOUND: u32 = 126; pub(crate) const ERROR_PROC_NOT_FOUND: u32 = 127; pub(crate) const ERROR_ALREADY_EXISTS: u32 = 183;
pub(crate) const ERROR_ENVVAR_NOT_FOUND: u32 = 203; pub(crate) const ERROR_DIR_NOT_EMPTY: u32 = 145;
pub(crate) const ERROR_NO_TOKEN: u32 = 1008;
pub(crate) const ERROR_INVALID_FLAGS: u32 = 1004;
pub(crate) const ERROR_NONE_MAPPED: u32 = 1332;
pub(crate) const ERROR_INVALID_SID: u32 = 1337;
pub(crate) const ERROR_RESOURCE_DATA_NOT_FOUND: u32 = 1812;
pub(crate) const ERROR_RESOURCE_NAME_NOT_FOUND: u32 = 1814;
pub(crate) const ERROR_NOT_ENOUGH_QUOTA: u32 = 1816;
const ERROR_CALL_NOT_IMPLEMENTED: u32 = 120;
const DNS_ERROR_RCODE_NAME_ERROR: u32 = 9003;
const DNS_TYPE_A: u16 = 1;
const DNS_TYPE_AAAA: u16 = 28;
const S_OK: u64 = 0;
const E_HANDLE: u64 = 0x8007_0006;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExceptionPhase { Veh, Catch(u64), Frame(u16), Unhandled, Vch }

/// Program state finished after a sequence of callbacks into the program.
pub(crate) enum Finish { ListText { hwnd:u64, row:usize, col:usize, buffer:u64, wide:bool, result:u64 }, Sort(crate::win_crt::Sort), Search(crate::win_crt::Search), CFilter { args:[u64;4], target:u64, next:u32 }, Subclass { hwnd:u64, wide:bool, id:u64, data:u64, pending:Vec<(u64,u64)> }, Dialog(u64), Last, Value(u64), Create(u64,u64), EnumFonts(u64), Destroy(Vec<u64>), Exit(i64), ExitThread(i64), Attach { handle: u64, pending_entry: Option<u64> }, Detach(u64, u64, Option<i64>), Exception { code: u32, buf: u64, phase: ExceptionPhase }, LookupFnEntry { out_image_base: u64, base_addr: u64 } }
pub(crate) struct Cont { pub ret_rsp: u64, pub steps: VecDeque<(u64, [u64; 4])>, pub finish: Finish, pub last: u64, pub stop_nonzero: bool }
impl Cont { pub fn new(f: &TrapFrame, steps: VecDeque<(u64, [u64; 4])>, finish: Finish) -> Self { Cont { ret_rsp: f.rsp, steps, finish, last: 0, stop_nonzero: false } } }

struct Library { entry: u64, base: u64, size: u64, path: String, exports: BTreeMap<String,u64>, ordinals: BTreeMap<u16,u64>, tls_callbacks: Vec<u64>, ref_count: u32, pinned: bool, as_datafile: bool }
type DirectoryState = BTreeMap<String,(usize,u64,u32)>;
struct DirectoryWatch {
    subscriber_id:u64,
    path:String,
    recursive:bool,
    filter:u32,
    baseline:DirectoryState,
    signaled:bool,
    generation:u64,
}
impl Drop for DirectoryWatch {
    fn drop(&mut self) {
        crate::fs::WATCH_BROKER.lock().remove_subscriber(self.subscriber_id);
    }
}

fn directory_state(p:&Process, root:&str, recursive:bool, filter:u32)->Result<DirectoryState,u32>{
    let mut pending=vec![String::from(root)];
    let mut state=BTreeMap::new();
    let mut budget=4096usize;
    let mut bytes=1024*1024usize;
    while let Some(dir)=pending.pop(){
        crate::fs::access(&dir,p.uid,p.gid,5).map_err(|_|ERROR_ACCESS_DENIED)?;
        let entries=crate::fs::list_as(&dir,p.uid,p.gid).map_err(|_|ERROR_PATH_NOT_FOUND)?;
        budget=budget.checked_sub(entries.len()).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        for (name,is_dir,size) in entries {
            if name=="." || name==".." {continue}
            let path=format!("{}/{}",dir.trim_end_matches('/'),name);
            bytes=bytes.checked_sub(path.len()).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
            if recursive && is_dir {pending.push(path.clone());}
            let name_filter=if is_dir {2}else{1};
            if filter & (name_filter|0x1c|0x40)==0 {continue}
            let (time,attrs)=if filter&0x14!=0 {
                let node=crate::fs::lookup(&path).map_err(|_|ERROR_PATH_NOT_FOUND)?;
                (if filter&16!=0 {node.mtime()}else{0},if filter&4!=0 {file_attrs(&path,&node)}else{0})
            }else{(0,0)};
            state.insert(path,(if filter&8!=0 {size}else{0},time,attrs));
        }
    }
    Ok(state)
}

// Never walk VFS under the Windows state or event lock. A concurrent rearm
// invalidates an older poll, even if a duplicate handle performed the rearm.
fn refresh_wait_source(p:&Arc<Process>,h:u64,rearm:bool)->Result<(),u32>{
    let event=with(p,|s|s.events.get(&h).cloned()).ok_or(ERROR_INVALID_HANDLE)?;
    let (subscriber_id,path,recursive,filter,generation)={
        let obj=event.lock();
        if let WaitObject::Child{pid,code}=&*obj{
            if rearm{return Err(ERROR_INVALID_HANDLE)}
            if code.is_some() || *pid==0{return Ok(())}
            let child=*pid;
            drop(obj);
            if let Ok(Some((_,exit)))=process::wait_any(p,child as i64,true){
                if let WaitObject::Child{code,..}=&mut *event.lock(){*code=Some(exit as u32)}
            }
            return Ok(())
        }
        let WaitObject::Directory(w)=&*obj else{return Err(ERROR_INVALID_HANDLE)};
        if !rearm && w.signaled{return Ok(())}
        (w.subscriber_id,w.path.clone(),w.recursive,w.filter,w.generation)
    };
    if !rearm {
        let broker_hit = {
            let mut b = crate::fs::WATCH_BROKER.lock();
            if b.has_pending(subscriber_id) {
                let _ = b.drain_subscriber(subscriber_id, hkos_kernel::fs_watch::MAX_EVENTS_PER_SUBSCRIBER);
                true
            } else { false }
        };
        if broker_hit {
            let mut obj=event.lock();
            if let WaitObject::Directory(w)=&mut *obj {
                if generation==w.generation { w.signaled=true; }
            }
            return Ok(());
        }
    } else {
        let _ = crate::fs::WATCH_BROKER.lock().drain_subscriber(subscriber_id, hkos_kernel::fs_watch::MAX_EVENTS_PER_SUBSCRIBER);
    }
    let snapshot=directory_state(p,&path,recursive,filter);
    let mut obj=event.lock();
    let WaitObject::Directory(w)=&mut *obj else{return Err(ERROR_INVALID_HANDLE)};
    if rearm {
        w.baseline=snapshot?;
        w.generation=w.generation.wrapping_add(1);
        w.signaled=false;
    }else if generation==w.generation && snapshot.as_ref().ok()!=Some(&w.baseline){
        w.signaled=true;
    }
    Ok(())
}

enum WaitObject {
    Directory(DirectoryWatch),
    Child { pid:u64, code:Option<u32> },
    Thread { tid: u64, code: Option<u32> },
    Event { manual: bool, signaled: bool },
    Semaphore { count: u32, max: u32 },
    Mutex { owner: Option<u64>, depth: u32, abandoned: bool },
    Timer { manual: bool, signaled: bool, due_ms: Option<u64>, period_ms: u32 },
}
#[derive(Default)]
struct JobObject {
    name: Option<String>,
    processes: BTreeSet<u64>,
    per_process_user_time_limit: i64,
    per_job_user_time_limit: i64,
    limit_flags: u32,
    min_working_set: u64,
    max_working_set: u64,
    active_process_limit: u32,
    affinity: u64,
    priority_class: u32,
    scheduling_class: u32,
    process_memory_limit: u64,
    job_memory_limit: u64,
    ui_restrictions_class: u32,
    end_of_job_action: u32,
    completion_port: Option<(u64, u64)>,
    terminated: bool,
    exit_code: u32,
    total_terminated: u32,
}
#[derive(Clone, Copy)]
struct WinToken {
    access: u32,
    uid: u32,
    is_admin: bool,
    elevated: bool,
}
#[derive(Clone)]
struct RegValue { ty: u32, data: Vec<u8> }
struct RegKey { values: BTreeMap<String, RegValue> }
struct Fiber { data: u64, _entry: u64 }
#[derive(Clone, Copy)]
struct WaveOutStream { channels: u16, sample_rate: u32, bits_per_sample: u16 }
#[derive(Clone, Copy)]
struct GlContext { hdc: u64, viewport: (i32, i32, i32, i32), clear_color: [f32; 4], last_error: u32 }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct IocpPacket { status: u32, bytes: u32, key: u64, overlapped: u64 }
type PortRef = Arc<crate::sync::SpinLock<IocpPort>>;
struct IocpPort { _max_concurrency: u32, queue: VecDeque<IocpPacket> }
#[derive(Clone, Copy, PartialEq, Eq)]
enum PipeRole { Server, Client }
#[derive(Clone, Copy, PartialEq, Eq)]
enum PipeConnState { Listening, Connected, Closed }
struct PipeInstance {
    name: String,
    open_mode: u32,
    pipe_mode: u32,
    max_instances: u32,
    out_buf_size: usize,
    in_buf_size: usize,
    default_timeout: u32,
    state: PipeConnState,
    server_open: bool,
    client_open: bool,
    s2c: VecDeque<u8>,
    c2s: VecDeque<u8>,
    s2c_msgs: VecDeque<usize>,
    c2s_msgs: VecDeque<usize>,
    pending_connect_ov: Option<(u64, u64, u64)>,
}
#[derive(Clone, Copy)]
struct PipeHandleEntry { instance_id: u64, role: PipeRole }
#[derive(Clone, Copy, PartialEq, Eq)]
enum ComVtableKind {
    Unknown = 0, ClassFactory = 1, Dispatch = 2, Stream = 3, PersistFile = 4,
    DxgiFactory = 5, DxgiAdapter = 6, D3d11Device = 7, D3d11DeviceContext = 8, DxgiSwapChain = 9,
    Malloc = 10, Texture2D = 11, RenderView = 12, DxgiOutput = 13, VertexBuffer = 14, InputLayout = 15, VertexShader = 16, PixelShader = 17, DesktopFolder = 18,
}
// A bound buffer keeps its storage alive independently of the caller's COM handle.
// Draw snapshots share the allocation until a write requires a separate version.
struct BufferStorage {
    data: Arc<Vec<u8>>,
    mapped: u64,
}
type SharedBuffer = Arc<crate::sync::SpinLock<BufferStorage>>;
#[derive(Clone,Default)]
struct DrawBindings {
    vs:Option<Arc<hkos_kernel::vulkan_icd::DxbcProgram>>,
    ps:Option<Arc<hkos_kernel::vulkan_icd::DxbcProgram>>,
    layout:Option<hkos_kernel::vulkan_icd::PositionColorLayout>,
    vertices: Option<(SharedBuffer,usize,usize)>,
    indices: Option<(SharedBuffer,usize,usize)>,
    target: Option<Arc<crate::sync::SpinLock<hkos_kernel::vulkan_icd::DxgiD3dAdapter>>>,
    topology:u32,
    viewport:Option<hkos_kernel::vulkan_icd::VkViewport>,
}
enum ComObjectKind {
    Shader{device:u64,pixel:bool,program:Arc<hkos_kernel::vulkan_icd::DxbcProgram>},
    InputLayout{device:u64,layout:hkos_kernel::vulkan_icd::PositionColorLayout},
    VertexBuffer {device:u64, bytes:SharedBuffer, desc:[u8;24]},
    Unknown { clsid: [u8; 16] },
    ClassFactory { target_clsid: [u8; 16], lock_count: u32 },
    Dispatch { clsid: [u8; 16], dispids: BTreeMap<String, i32> },
    Stream { data: Vec<u8>, pos: usize, hglobal: u64, delete_on_release: bool },
    PersistFile { clsid: [u8; 16], cur_file: Option<String>, dirty: bool },
    DesktopFolder,
    DxgiFactory,
    DxgiAdapter,
    DxgiOutput,
    D3d11Device {
        feature_level: u32,
        ctx_ptr: u64,
    },
    D3d11DeviceContext {
        device_ptr: u64,
        bindings: DrawBindings,
    },
    DxgiSwapChain {
        hwnd:u64, presents:u32, fullscreen:bool,
        adapter: Arc<crate::sync::SpinLock<hkos_kernel::vulkan_icd::DxgiD3dAdapter>>,
        device_ptr: u64,
        width: u32,
        height: u32,
    },
    BackBuffer { device:u64, adapter:Arc<crate::sync::SpinLock<hkos_kernel::vulkan_icd::DxgiD3dAdapter>>, view:bool },
    Malloc,
}
struct ComObject { ref_count: u32, kind: ComObjectKind }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DynFunctionTable {
    table_ptr: u64,
    entry_count: u32,
    base_addr: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DynFunctionCallback {
    table_id: u64,
    base_addr: u64,
    length: u64,
    callback: u64,
    context: u64,
}

#[derive(Clone)]
struct SectionObject {
    read_only_handle: bool,
    backing: Arc<vmm::SectionBacking>,
    size: u64,
    protect: u32,
    alloc_attrs: u32,
    file: Option<Arc<crate::fs::OpenFile>>,
    name: Option<String>,
}

#[derive(Clone)]
enum WinNetHandle {
    HttpSession { agent: String },
    HttpConnect { host: String, port: u16 },
    HttpRequest {
        host: String,
        port: u16,
        verb: String,
        path: String,
        headers: Vec<u8>,
        body: Vec<u8>,
        response: Vec<u8>,
        pos: usize,
        sent: bool,
        received: bool,
    },
    InetSession { agent: String },
    InetUrl {
        host: String,
        port: u16,
        path: String,
        response: Vec<u8>,
        pos: usize,
    },
}

struct ManagedStart {
    image:Vec<u8>, header:pe::ClrHeader, args:Vec<u8>, path:String,
}
#[derive(Clone, Copy)]
enum CngAlgorithm { Sha1, Sha256 }

enum CngDigest {
    Sha1(sha1::Sha1),
    Sha256(hkos_kernel::crypto::Sha256Stream),
}

impl CngAlgorithm {
    fn len(self) -> u32 {
        match self { Self::Sha1 => 20, Self::Sha256 => 32 }
    }
    fn start(self) -> CngDigest {
        match self {
            Self::Sha1 => CngDigest::Sha1(sha1::Sha1::default()),
            Self::Sha256 => CngDigest::Sha256(hkos_kernel::crypto::Sha256Stream::new()),
        }
    }
}
impl CngDigest {
    fn update(&mut self, data: &[u8]) {
        match self {
            Self::Sha1(h) => sha1::Digest::update(h, data),
            Self::Sha256(h) => h.update(data),
        }
    }
}

pub struct State {
    managed_start:Option<ManagedStart>,
    dll_directory: Option<String>,
    dll_search: u32,
    libraries: Vec<Library>,
    loader_busy: bool,
    loader_owner: Option<(u64, u32)>,
    critical_sections: crate::win_critical::CriticalSections,
    cv_waiters: BTreeMap<(u64, u64), bool>,
    srw: BTreeMap<u64, (Option<u64>, BTreeMap<u64, u32>)>,
    init_once: BTreeMap<u64, crate::win_once::InitOnceState>,
    wait_flags: BTreeMap<u64,u32>,
    events: BTreeMap<u64, Arc<crate::sync::SpinLock<WaitObject>>>, next_event: u64,
    std_handles: [u64; 3], startup_handles: [u64; 3], worker_threads: BTreeMap<u64, Arc<crate::sync::SpinLock<WaitObject>>>, thread_creations: usize, pending_threads: usize,
    pub image_base: u64, pub(crate) image_size: u64, pub imports: Vec<(String, String)>, teb: u64,
    pub(crate) cmd_a: u64, pub(crate) cmd_w: u64, pub(crate) crt_data: u64, heap_next: u64, heap_end: u64,
    primary_wait: Option<Arc<crate::sync::SpinLock<WaitObject>>>,
    file_apis_oem: bool,
    error_mode: u32,
    thread_error_modes: BTreeMap<u64, u32>,
    cng_next: u64,
    cng_providers: BTreeMap<u64,(bool,CngAlgorithm)>,
    cng_hashes: BTreeMap<u64,(bool,CngAlgorithm,Option<CngDigest>)>,
    pub(crate) heap_live: BTreeMap<u64, u64>, heap_free: Vec<(u64, u64)>, virt: BTreeMap<u64, u64>, pub(crate) cwd: String,
    tbase: u64, cap: usize, conts: BTreeMap<u64, Vec<Cont>>,
    pub(crate) argv: Vec<String>, pub(crate) env: Vec<(String, String)>, module_path: String,
    tls: Vec<Option<BTreeMap<u64, u64>>>, fls: Vec<Option<(u64, BTreeMap<u64, u64>)>>, finds: BTreeMap<u64, (Vec<(String, u32, usize)>, usize)>, next_find: u64,
    gdip_images:BTreeMap<u64,(usize,usize,Vec<u32>)>,
    pub(crate) accelerators:BTreeMap<u64,Vec<(u16,u16,u16)>>,
    pub(crate) modifiers:u16,
    pub(crate) dialogs:BTreeMap<u64,(Option<u64>,u64)>,
    rng_contexts:BTreeSet<u64>, next_rng_context:u64,
    pub(crate) gui: hkos_kernel::win32_gui::Session, pub(crate) crt: crate::win_crt::Crt, pub gui_app: bool,
    unhandled_filter: u64, env_blocks: Vec<u64>,
    /// SetWindowLongPtr extra slots (hwnd, index) for indexes HKOS does not keep in the window record.
    pub(crate) wlong: BTreeMap<(u64, i64), u64>,
    /// Per-process in-memory Windows Registry (lowercase normalized key path -> key values) and open handles.
    pub(crate) image_lists:BTreeMap<u64,(u32,u32,Vec<u64>)>,
    owned_list_icons:BTreeMap<u64,u64>,
    recent_docs: VecDeque<String>,
    reg_keys: BTreeMap<String, RegKey>,
    reg_handles: BTreeMap<u64, String>,
    // ETW registrations belong to the process. No trace controllers are enabled.
    etw_providers: BTreeMap<u64, ([u8; 16], u64, u64, Vec<u8>)>,
    next_etw: u64,
    event_sources: BTreeMap<u64, String>,
    next_reg_handle: u64,
    reg_generation: u64,
    /// Vectored exception handlers: (handle, callback_addr).
    veh_handlers: Vec<(u64, u64)>,
    next_veh: u64,
    /// Vectored continue handlers: (handle, callback_addr).
    vch_handlers: Vec<(u64, u64)>,
    next_vch: u64,
    /// Dynamic x64 RUNTIME_FUNCTION tables registered via RtlAddFunctionTable / RtlInstallFunctionTableCallback.
    dyn_func_tables: Vec<DynFunctionTable>,
    dyn_func_callbacks: Vec<DynFunctionCallback>,
    /// Per-thread queued user APCs: tid -> deque of (func, arg).
    apcs: BTreeMap<u64, VecDeque<(u64, u64)>>,
    /// PE32+ TLS callbacks collected from the main executable: (module_base, callback_va).
    tls_callbacks: Vec<(u64, u64)>,
    /// Next PE32+ TLS directory index.
    dll_tls: BTreeMap<u64,(u32,Arc<Vec<u8>>,Vec<(u64,u64,u64)>)>,
    pub(crate) thread_dpi: BTreeMap<u64,u64>,
    worker_tebs: BTreeMap<u64,u64>,
    /// Per-thread COM initialization state: tid -> (refcount, coinit_flags).
    pub(crate) drop_targets: BTreeMap<u64,(u64,u64)>,
    com_init: BTreeMap<u64, (u32, u32)>,
    /// Per-process fiber objects and per-thread active fiber handle.
    fibers: BTreeMap<u64, Fiber>,
    thread_fiber: BTreeMap<u64, u64>,
    next_fiber: u64,
    /// Monotonic counter for GetTempFileName unique IDs.
    temp_seq: u16,
    /// Selection / caret state `(start, end)` in chars for built-in EDIT controls.
    pub(crate) edit_sel: BTreeMap<u64, (usize, usize)>,
    /// Distinct Win32 heap handles (`1` = process heap) mapped to their live allocation pointers.
    heaps: BTreeMap<u64, BTreeSet<u64>>,
    pub(crate) scaled_icons: BTreeMap<(u64,i32),u64>,
    pub(crate) private_icons: alloc::collections::BTreeSet<u64>,
    pub(crate) shared_icons: BTreeMap<u64, hkos_kernel::icons::RasterIcon>,
    policy_handles: BTreeSet<u64>,
    next_policy: u32,
    next_heap: u64,
    /// Winsock2 WSAStartup reference count.
    wsa_refs: u32,
    /// WinRT HSTRING table: guest heap UTF-16 buffer pointer -> length in UTF-16 code units.
    hstrings: BTreeMap<u64, u32>,
    /// Cached 2-byte zeroed UTF-16 empty string in guest heap for WindowsGetStringRawBuffer(NULL).
    empty_hstring_buf: u64,
    /// Per-process COM class-factory registry: cookie -> (CLSID, factory pUnk, flags).
    com_classes: BTreeMap<u64, ([u8; 16], u64, u32)>,
    next_com_cookie: u32,
    /// Concrete kernel-backed COM objects (guest object ptr -> ComObject) and cached vtable pointers.
    com_objects: BTreeMap<u64, ComObject>,
    com_vtables: [u64; 19],
    /// Open winmm waveOut handles.
    wave_outs: BTreeMap<u64, WaveOutStream>,
    next_wave_out: u64,
    /// Software OpenGL contexts (HGLRC -> GlContext), per-thread current HGLRC, and cached glGetString pointers.
    gl_contexts: BTreeMap<u64, GlContext>,
    gl_current: BTreeMap<u64, u64>,
    next_gl_ctx: u64,
    gl_strings: BTreeMap<u32, u64>,
    /// Per-process I/O Completion Ports (0x3000_0000..) and handle -> (port, key) associations.
    iocps: BTreeMap<u64, PortRef>,
    iocp_assoc: BTreeMap<u64, (PortRef, u64)>,
    next_iocp: u64,
    /// Per-process Named Pipe instances and open server/client handles (0x4000_0000..).
    pipe_instances: BTreeMap<u64, PipeInstance>,
    pipe_handles: BTreeMap<u64, PipeHandleEntry>,
    next_pipe_instance: u64,
    next_pipe_handle: u64,
    /// Per-process Job Objects (0x8000_0000..), named jobs, and named waitable timers.
    jobs: BTreeMap<u64, Arc<crate::sync::SpinLock<JobObject>>>,
    job_names: BTreeMap<String, Arc<crate::sync::SpinLock<JobObject>>>,
    next_job: u64,
    timer_names: BTreeMap<String, Arc<crate::sync::SpinLock<WaitObject>>>,
    /// Per-process Security Tokens (0x9000_0000..).
    process_queries: alloc::collections::BTreeSet<u64>,
    tokens: BTreeMap<u64, WinToken>,
    next_token: u64,
    /// Per-process Certificate Store handles (0xA000_0000..).
    cert_stores: BTreeMap<u64, String>,
    next_cert_store: u64,
    /// Per-process dbghelp symbol handler state.
    sym_initialized: bool,
    sym_options: u32,
    /// Per-window DWM attributes set via DwmSetWindowAttribute.
    dwm_attrs: BTreeMap<(u64, u32), Vec<u8>>,
    /// Per-process uxtheme HTHEME handles (0xB000_0000..).
    themes: BTreeMap<u64, String>,
    next_theme: u64,
    /// Per-process NT Section objects (0xC000_0000..) and mapped view ranges.
    sections: BTreeMap<u64, SectionObject>,
    section_views: BTreeMap<u64, SectionObject>,
    next_section: u64,
    /// Per-process WinHTTP / WinINet handles (0xD000_0000..).
    net_handles: BTreeMap<u64, WinNetHandle>,
    next_net_handle: u64,
    /// Per-process SetupAPI HDEVINFO handles (0xE000_0000..).
    devinfos: BTreeSet<u64>,
    next_devinfo: u64,
    /// Per-process AVRT MMCSS task handles (0xE800_0000..).
    avrt_handles: BTreeSet<u64>,
    next_avrt: u64,
    /// Per-thread LCID set via SetThreadLocale (defaults to 0x0409 en-US).
    execution_state: BTreeMap<u64,u32>,
    pub(crate) thread_locales: BTreeMap<u64, u32>,
    /// Per-process cabinet.dll FDI contexts (0xE900_0000..).
    fdi_contexts: BTreeMap<u64, FdiContext>,
    next_fdi: u64,
}

#[derive(Clone, Copy)]
#[allow(dead_code)]
struct FdiContext {
    pfnalloc: u64,
    pfnfree: u64,
    pfnopen: u64,
    pfnread: u64,
    pfnwrite: u64,
    pfnclose: u64,
    pfnseek: u64,
    perf: u64,
}

fn builtin_ordinal_name(group: &str, ord: u16) -> Option<&'static str> {
    match (group, ord) {
        ("oleaut32", 2) => Some("SysAllocString"),
        ("oleaut32", 4) => Some("SysAllocStringLen"),
        ("oleaut32", 6) => Some("SysFreeString"),
        ("oleaut32", 7) => Some("SysStringLen"),
        ("oleaut32", 8) => Some("VariantInit"),
        ("oleaut32", 9) => Some("VariantClear"),
        ("oleaut32", 10) => Some("VariantCopy"),
        ("oleaut32", 149) => Some("SysStringByteLen"),
        ("oleaut32", 150) => Some("SysAllocStringByteLen"),
        ("oleaut32", 12) => Some("VariantChangeType"),
        ("oleaut32", 16) => Some("SafeArrayDestroy"),
        ("oleaut32", 17) => Some("SafeArrayGetDim"),
        ("oleaut32", 18) => Some("SafeArrayGetElemsize"),
        ("oleaut32", 20) => Some("SafeArrayGetLBound"),
        ("oleaut32", 26) => Some("SafeArrayPutElement"),
        ("oleaut32", 37) => Some("SafeArrayAllocData"),
        ("oleaut32", 41) => Some("SafeArrayAllocDescriptorEx"),
        ("oleaut32", 44) => Some("SafeArraySetRecordInfo"),
        ("oleaut32", 77) => Some("SafeArrayGetVartype"),
        ("oleaut32", 147) => Some("VariantChangeTypeEx"),
        ("oleaut32", 162) => Some("LoadRegTypeLib"),
        ("oleaut32", 164) => Some("QueryPathOfRegTypeLib"),
        ("oleaut32", 183) => Some("LoadTypeLibEx"),
        ("oleaut32", 200) => Some("GetErrorInfo"),
        ("oleaut32", 201) => Some("SetErrorInfo"),
        ("oleaut32", 202) => Some("CreateErrorInfo"),
        ("oleaut32", 228) => Some("VarCyFromDec"),
        ("oleaut32", 323) => Some("GetRecordInfoFromTypeInfo"),
        ("oleaut32", 411) => Some("SafeArrayCreateVector"),
        ("comctl32", 410) => Some("SetWindowSubclass"),
        ("comctl32", 411) => Some("GetWindowSubclass"),
        ("comctl32", 412) => Some("RemoveWindowSubclass"),
        ("comctl32", 413) => Some("DefSubclassProc"),
        ("comctl32", 17) => Some("InitCommonControls"),
        _ => None,
    }
}
fn resolve_import_name(dll: &str, s: &Symbol) -> String {
    match s {
        Symbol::Name(n) => n.clone(),
        Symbol::Ordinal(o) => group(dll)
            .and_then(|g| builtin_ordinal_name(g, *o))
            .map(String::from)
            .unwrap_or_else(|| format!("#{}", o)),
    }
}
fn prot_of(flags: u32) -> u8 { (if flags & pe::SCN_READ != 0 { PROT_R } else { 0 }) | (if flags & pe::SCN_WRITE != 0 { PROT_W } else { 0 }) | (if flags & pe::SCN_EXEC != 0 { PROT_X | PROT_R } else { 0 }) }

fn clr_u16(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}
fn clr_u32(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}
fn clr_u64(b: &[u8], off: usize) -> Option<u64> {
    let s = b.get(off..off + 8)?;
    Some(u64::from_le_bytes(s.try_into().ok()?))
}
fn clr_idx(b: &[u8], off: &mut usize, sz: usize) -> Option<u32> {
    let v = match sz {
        2 => clr_u16(b, *off)? as u32,
        4 => clr_u32(b, *off)?,
        _ => return None,
    };
    *off += sz;
    Some(v)
}
fn clr_compressed_uint(b: &[u8], off: &mut usize) -> Option<usize> {
    let b0 = *b.get(*off)?;
    if b0 & 0x80 == 0 {
        *off += 1;
        Some(b0 as usize)
    } else if b0 & 0xC0 == 0x80 {
        let b1 = *b.get(*off + 1)?;
        *off += 2;
        Some((((b0 & 0x3F) as usize) << 8) | (b1 as usize))
    } else if b0 & 0xE0 == 0xC0 {
        let s = b.get(*off..*off + 4)?;
        *off += 4;
        Some((((s[0] & 0x1F) as usize) << 24) | ((s[1] as usize) << 16) | ((s[2] as usize) << 8) | (s[3] as usize))
    } else {
        None
    }
}
fn clr_cstr(heap: &[u8], idx: u32) -> String {
    let start = idx as usize;
    if start >= heap.len() { return String::new(); }
    let end = heap[start..].iter().position(|&c| c == 0).map(|p| start + p).unwrap_or(heap.len());
    String::from_utf8_lossy(&heap[start..end]).into_owned()
}
fn clr_blob(heap: &[u8], idx: u32) -> Option<&[u8]> {
    let mut off = idx as usize;
    let len = clr_compressed_uint(heap, &mut off)?;
    heap.get(off..off.checked_add(len)?)
}

/// Parse ECMA-335 metadata streams/tables from a laid-out PE32+ image and execute `clr.entry_point_token`
/// via `hkos_kernel::clr_runtime`, returning `(exit_code, stdout_lines)`.
fn execute_clr_pe(mem: &[u8], clr: &pe::ClrHeader, args:&[u8], parent:Option<&Arc<Process>>, cwd:&str) -> Result<(i32, Vec<String>), i64> {
    use hkos_kernel::clr_runtime::{CilInterpreter, CilValue, CoreClrPal};

    let clr_info = hkos_kernel::clr_pe::ClrHeaderInfo {
        metadata_rva: clr.metadata_rva,
        metadata_size: clr.metadata_size,
        entry_point_token: clr.entry_point_token,
        flags: clr.flags,
    };
    let asm = hkos_kernel::clr_pe::parse_pe_clr_mapped(mem, &clr_info, false)
        .map_err(|_| ENOEXEC)?
        .asm;
    let entry = asm.methods.get(&clr.entry_point_token).ok_or(ENOEXEC)?;
    let init_args=match entry.arg_count{
        0=>Vec::new(),
        1=>vec![CilValue::Arguments(hkos_kernel::linux_abi::split_args(args).into())],
        _=>return Err(ENOEXEC)
    };
    let mut pal = CoreClrPal::new();
    let file_path=|name:&str| {
        if name.is_empty() || name.len()>4096 || name.contains('\0') || name.ends_with(['/','\\']) {return None}
        Some(resolve_app_path(cwd,name))
    };
    let read_file=|name:&str,read:bool|->Option<Vec<u8>>{
        let caller=parent?;
        let path=file_path(name)?;
        let file=crate::fs::open_as(&path,0,caller.uid,caller.gid).ok()?;
        if file.node.is_dir(){return None}
        if !read{return Some(Vec::new())}
        let size=file.node.size();
        let mut bytes=Vec::new();
        bytes.try_reserve_exact(size).ok()?;
        while bytes.len()<size {
            let chunk=file.read((size-bytes.len()).min(65536)).ok()?;
            if chunk.is_empty(){return None}
            bytes.extend_from_slice(&chunk);
        }
        Some(bytes)
    };
    let write_file=|name:&str,text:&[u8],append:bool|{
        let (Some(caller),Some(path))=(parent,file_path(name)) else{return false};
        let flags=crate::fs::O_WRITE|crate::fs::O_CREATE|
            if append{crate::fs::O_APPEND}else{crate::fs::O_TRUNC};
        let Ok(file)=crate::fs::open_as(&path,flags,caller.uid,caller.gid) else{return false};
        let mut rest=text;
        while !rest.is_empty(){
            let Ok(n)=file.write(&rest[..rest.len().min(65536)]) else{return false};
            if n==0 || n>rest.len(){return false}
            rest=&rest[n..];
        }
        true
    };
    let mut interpreter=CilInterpreter::new(&mut pal,&asm);
    let show=|text:&str,title:&str,kind:u32|{
        if !crate::ui::desktop::active() || text.len()>4096 || title.len()>512{return None}
        crate::win_user::message_box(parent?,text,title,kind).ok().map(|n|n as i32)
    };
    let editor=|title:&str,text:&str|crate::win_user::managed_editor(parent?,title,text);
    interpreter.clock=Some(crate::time::uptime_ms);
    interpreter.sleep=Some(crate::sched::sleep_ms);
    interpreter.editor=Some(&editor);
    interpreter.dialog=Some(&show);
    interpreter.write_file=Some(&write_file);
    interpreter.read_file=Some(&read_file);
    let ret = interpreter.execute_method(clr.entry_point_token, &init_args)
        .map_err(|e|{crate::kprintln!("HKOS_CLR_ERROR {:?}",e);ENOEXEC})?;
    let exit_code = match ret {
        Some(CilValue::Int32(v)) => v,
        _ => 0,
    };
    Ok((exit_code, pal.stdout_lines().to_vec()))
}

pub fn is_pe(image: &[u8]) -> bool { image.len() > 0x40 && &image[..2] == b"MZ" }
pub fn is_clr(image: &[u8]) -> bool { is_pe(image) && pe::directory(image, pe::DIR_CLR).is_some_and(|(r, n)| r != 0 && n != 0) }

fn crt_data_slot(crt_data: u64, name: &str) -> Option<u64> {
    if crt_data == 0 { return None; }
    let off = match name {
        "_fmode" => 0x000,
        "_commode" => 0x008,
        "__initenv" => 0x010,
        "_environ" => 0x018,
        "_wenviron" => 0x020,
        "_acmdln" => 0x028,
        "_wcmdln" => 0x030,
        "__argc" => 0x038,
        "__argv" => 0x040,
        "__wargv" => 0x048,
        "_pgmptr" => 0x050,
        "_wpgmptr" => 0x058,
        "_mb_cur_max" | "__mb_cur_max" => 0x060,
        "_timezone" => 0x068,
        "_daylight" => 0x070,
        "_tzname" => 0x078,
        "_HUGE" => 0x088,
        "_osver" => 0x090,
        "_winver" => 0x094,
        "_winmajor" => 0x098,
        "_winminor" => 0x09C,
        "_pctype" => 0x0A0,
        "_pwctype" => 0x0A8,
        "_sys_errlist" => 0x0B0,
        "_sys_nerr" => 0x0B8,
        "_iob" => 0x100,
        _ => return None,
    };
    Some(crt_data + off)
}

fn init_crt_data(space: &mut AddressSpace, cmd_a: u64, cmd_w: u64, argc: u32) -> Result<u64, i64> {
    let base = space.find_free(4096).ok_or(ENOMEM)?;
    space.add_vma(base, 4096, PROT_R | PROT_W)?;
    let mut page = [0u8; 4096];
    let env_empty = base + 0x200;
    let wenv_empty = base + 0x208;
    let utc_str = base + 0x210;
    page[0x210..0x214].copy_from_slice(b"UTC\0");
    page[0x010..0x018].copy_from_slice(&env_empty.to_le_bytes()); // __initenv
    page[0x018..0x020].copy_from_slice(&env_empty.to_le_bytes()); // _environ
    page[0x020..0x028].copy_from_slice(&wenv_empty.to_le_bytes()); // _wenviron
    page[0x028..0x030].copy_from_slice(&cmd_a.to_le_bytes()); // _acmdln
    page[0x030..0x038].copy_from_slice(&cmd_w.to_le_bytes()); // _wcmdln
    page[0x038..0x03C].copy_from_slice(&argc.to_le_bytes()); // __argc
    page[0x050..0x058].copy_from_slice(&cmd_a.to_le_bytes()); // _pgmptr
    page[0x058..0x060].copy_from_slice(&cmd_w.to_le_bytes()); // _wpgmptr
    page[0x060..0x064].copy_from_slice(&1u32.to_le_bytes()); // _mb_cur_max
    page[0x078..0x080].copy_from_slice(&utc_str.to_le_bytes()); // _tzname[0]
    page[0x080..0x088].copy_from_slice(&utc_str.to_le_bytes()); // _tzname[1]
    page[0x088..0x090].copy_from_slice(&f64::INFINITY.to_bits().to_le_bytes()); // _HUGE
    page[0x090..0x094].copy_from_slice(&0x4A65u32.to_le_bytes()); // _osver
    page[0x094..0x098].copy_from_slice(&0x0A00u32.to_le_bytes()); // _winver
    page[0x098..0x09C].copy_from_slice(&10u32.to_le_bytes()); // _winmajor
    page[0x09C..0x0A0].copy_from_slice(&0u32.to_le_bytes()); // _winminor
    let ctype_tbl = base + 0x400;
    page[0x0A0..0x0A8].copy_from_slice(&ctype_tbl.to_le_bytes()); // _pctype
    page[0x0A8..0x0B0].copy_from_slice(&ctype_tbl.to_le_bytes()); // _pwctype
    // Minimal 3 * 48-byte MSVC x64 _iob FILE entries (stdin=0, stdout=1, stderr=2 at offset 28).
    for idx in 0..3usize {
        let off = 0x100 + idx * 48;
        page[off + 24] = if idx == 0 { 1 } else { 2 }; // _flag
        page[off + 28..off + 32].copy_from_slice(&(idx as i32).to_le_bytes());
    }
    // Standard Windows CRT ASCII ctype bitmask table at 0x400..0x600.
    for c in 0u16..256 {
        let mut f = 0u16;
        let b = c as u8;
        if b.is_ascii_uppercase() { f |= 0x0001; }
        if b.is_ascii_lowercase() { f |= 0x0002; }
        if b.is_ascii_digit() { f |= 0x0004; }
        if matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r') { f |= 0x0008; }
        if b.is_ascii_punctuation() { f |= 0x0010; }
        if b < 0x20 || b == 0x7f { f |= 0x0020; }
        if b == b' ' { f |= 0x0040; }
        if b.is_ascii_hexdigit() { f |= 0x0080; }
        let o = 0x400 + (c as usize) * 2;
        page[o..o + 2].copy_from_slice(&f.to_le_bytes());
    }
    space.map_with_data(base, 4096, &page, PROT_R | PROT_W).map_err(|_| ENOMEM)?;
    Ok(base)
}

pub fn spawn(path: &str, image: &[u8], args: &[u8], ppid: sched::Pid) -> Result<sched::Pid, i64> {
    spawn_in(path,image,args,ppid,None)
}
fn spawn_in(path:&str,image:&[u8],args:&[u8],ppid:sched::Pid,cwd:Option<&str>)->Result<sched::Pid,i64>{
    spawn_primary(path,image,args,ppid,cwd,None)
}
fn spawn_primary(path:&str,image:&[u8],args:&[u8],ppid:sched::Pid,cwd:Option<&str>,primary:Option<Arc<crate::sync::SpinLock<WaitObject>>>)->Result<sched::Pid,i64>{
    let clr_dir = pe::directory(image, pe::DIR_CLR).filter(|&(r, n)| r != 0 && n != 0);
    let parsed = if clr_dir.is_some() && pe::detect_bitness(image) == Ok(pe::PeBitness::Pe32) {
        pe::parse_pe32(image)
    } else {
        pe::parse(image)
    };
    let img = match parsed { Ok(i) => i, Err(e) => { crate::kprintln!("HKOS_WIN_EXEC_REFUSED path={} {:?}", path, e); return Err(ENOEXEC); } };
    if let Some(dir) = clr_dir {
        let mem = pe::try_layout(image, &img).map_err(|_| ENOMEM)?;
        let Some(clr) = pe::parse_clr(&mem, dir) else {
            crate::kprintln!("HKOS_WIN_CLR_INVALID path={}", path);
            return Err(ENOEXEC);
        };
        let mut space = AddressSpace::new().ok_or(ENOMEM)?;
        return match build(&mut space, path, image, &img, args,cwd) {
            Ok((mut frame, mut st)) => {
                let name = path.rsplit('/').next().unwrap_or(path);
                frame.rip=st.tbase+(st.cap as u64)*16;
                frame.rax=0;
                let teb=st.teb;
                st.managed_start=Some(ManagedStart{image:mem,header:clr,args:args.to_vec(),path:path.into()});
                let p=process::register(ppid,name,space,process::default_handles());
                p.set_windows_personality(st);
                crate::audit::log(&format!("exec windows clr pid={} parent={} path={}",p.pid,ppid,path));
                if let Err(e) = process::add_windows_thread_with(&p,frame,teb,|tid|{
                    if let Some(obj)=&primary {
                        *obj.lock()=WaitObject::Thread{tid,code:None};
                        with(&p,|s|s.primary_wait=Some(obj.clone()));
                    }
                    Ok(())
                }) { process::discard_unstarted(&p); return Err(e); }
                Ok(p.pid)
            }
            Err(e) => { space.destroy(); crate::kprintln!("HKOS_WIN_EXEC_REFUSED path={} errno={}", path, e); Err(e) }
        };
    }
    let mut space = AddressSpace::new().ok_or(ENOMEM)?;
    match build(&mut space, path, image, &img, args,cwd) {
        Ok((mut frame, st)) => {
            let name = path.rsplit('/').next().unwrap_or(path);
            let p = process::register(ppid, name, space, process::default_handles());
            let n = st.imports.len(); let teb = st.teb;
            p.set_windows_personality(st);
            // Resolve external imports before any application thread can execute.
            if let Err(e) = bind_startup_libraries(&p, path, &img) {
                crate::kprintln!("HKOS_WIN_DEPENDENCY_REFUSED path={} errno={}", path, e);
                process::discard_unstarted(&p); return Err(e);
            }
            if let Err(e) = prepare_startup_attach(&p, &mut frame) {
                process::discard_unstarted(&p); return Err(e);
            }
            crate::audit::log(&format!("exec windows pid={} parent={} path={}", p.pid, ppid, path));
            crate::kprintln!("HKOS_WIN_EXEC pid={} path={} base={:#x} imports={} subsystem={}", p.pid, path, img.image_base, n, if img.subsystem == pe::SUBSYSTEM_GUI { "gui" } else { "console" });
            if let Err(e) = process::add_windows_thread_with(&p,frame,teb,|tid|{
                    if let Some(obj)=&primary {
                        *obj.lock()=WaitObject::Thread{tid,code:None};
                        with(&p,|s|s.primary_wait=Some(obj.clone()));
                    }
                    Ok(())
                }) { process::discard_unstarted(&p); return Err(e); }
            Ok(p.pid)
        }
        Err(e) => { space.destroy(); crate::kprintln!("HKOS_WIN_EXEC_REFUSED path={} errno={}", path, e); Err(e) }
    }
}

core::arch::global_asm!(include_str!("guest_pow.s"));
extern "C" { static hkos_guest_pow: [u8; 320]; }

fn thunk(id: u32) -> [u8; 16] { let mut t = [0xCCu8; 16]; t[0] = 0xB8; t[1..5].copy_from_slice(&id.to_le_bytes()); t[5..8].copy_from_slice(&[0x49, 0x89, 0xCA]); t[8..10].copy_from_slice(&[0x0F, 0x05]); t[10] = 0xC3; t }
/// `mov rcx, rax; mov eax, id; mov r10, rcx; syscall` - hands the callee's rax to the kernel.
fn result_stub(id: u32) -> [u8; 16] { let mut t = [0xCCu8; 16]; t[0..3].copy_from_slice(&[0x48, 0x89, 0xC1]); t[3] = 0xB8; t[4..8].copy_from_slice(&id.to_le_bytes()); t[8..11].copy_from_slice(&[0x49, 0x89, 0xCA]); t[11..13].copy_from_slice(&[0x0F, 0x05]); t }

/// Parse IMAGE_TLS_DIRECTORY64 (directory index 9) in a relocated PE32+ image:
/// initialize the TLS index slot and return `(callbacks, start_va, end_va)`.
fn init_pe_tls(image: &[u8], mem: &mut [u8], base: u64, size: u64, tls_index: u32) -> (Vec<u64>, u64, u64) {
    let Some((rva, dir_size)) = pe::directory(image, 9) else { return (Vec::new(), 0, 0); };
    if rva == 0 || dir_size < 32 { return (Vec::new(), 0, 0); }
    let off = rva as usize;
    if off.checked_add(32).is_none_or(|e| e > mem.len()) { return (Vec::new(), 0, 0); }
    let start_va = u64::from_le_bytes(mem[off..off + 8].try_into().unwrap());
    let end_va = u64::from_le_bytes(mem[off + 8..off + 16].try_into().unwrap());
    let addr_of_index = u64::from_le_bytes(mem[off + 16..off + 24].try_into().unwrap());
    let addr_of_callbacks = u64::from_le_bytes(mem[off + 24..off + 32].try_into().unwrap());
    if addr_of_index >= base && addr_of_index.saturating_add(4) <= base.saturating_add(size) {
        let idx_off = (addr_of_index - base) as usize;
        if idx_off + 4 <= mem.len() {
            mem[idx_off..idx_off + 4].copy_from_slice(&tls_index.to_le_bytes());
        }
    }
    let mut cbs = Vec::new();
    if addr_of_callbacks >= base && addr_of_callbacks < base.saturating_add(size) {
        let mut cur = (addr_of_callbacks - base) as usize;
        for _ in 0..64 {
            if cur + 8 > mem.len() { break; }
            let cb = u64::from_le_bytes(mem[cur..cur + 8].try_into().unwrap());
            if cb == 0 { break; }
            if cb >= base && cb < base.saturating_add(size) { cbs.push(cb); }
            cur += 8;
        }
    }
    (cbs, start_va, end_va)
}

/// Resolve PE32+ delay-import directory (directory index 13) entries for built-in DLLs.
/// Unimplemented or missing delay-import targets are left untouched so runtime fallbacks work.
fn resolve_delay_imports_static(
    image: &[u8],
    mem: &mut [u8],
    base: u64,
    tbase: u64,
    cap: usize,
    imports: &mut Vec<(String, String)>,
) {
    let Some((dir_rva, dir_size)) = pe::directory(image, 13) else { return; };
    if dir_rva == 0 || dir_size < 32 { return; }
    let to_rva = |v: u32, is_rva: bool| -> Option<usize> {
        if v == 0 { return None; }
        let r = if is_rva { v as u64 } else { (v as u64).checked_sub(base)? };
        usize::try_from(r).ok()
    };
    let mut off = dir_rva as usize;
    for _ in 0..64 {
        if off + 32 > mem.len() { break; }
        let attrs = u32::from_le_bytes(mem[off..off + 4].try_into().unwrap());
        let dll_rva = u32::from_le_bytes(mem[off + 4..off + 8].try_into().unwrap());
        let iat_rva = u32::from_le_bytes(mem[off + 12..off + 16].try_into().unwrap());
        let int_rva = u32::from_le_bytes(mem[off + 16..off + 20].try_into().unwrap());
        off += 32;
        if dll_rva == 0 { break; }
        let is_rva = (attrs & 1) != 0;
        let (Some(dn), Some(mut iat), Some(mut int)) = (to_rva(dll_rva, is_rva), to_rva(iat_rva, is_rva), to_rva(int_rva, is_rva)) else { continue; };
        let Some(tail) = mem.get(dn..) else { continue; };
        let Some(len) = tail.iter().take(256).position(|&b| b == 0) else { continue; };
        let Ok(dll_str) = core::str::from_utf8(&tail[..len]) else { continue; };
        let dll = String::from(dll_str);
        let Some(g) = group(&dll) else { continue; };
        for _ in 0..1024 {
            if int + 8 > mem.len() || iat + 8 > mem.len() { break; }
            let entry = u64::from_le_bytes(mem[int..int + 8].try_into().unwrap());
            if entry == 0 { break; }
            if entry & (1u64 << 63) == 0 {
                let name_rva = if is_rva { entry } else { entry.saturating_sub(base) } as usize;
                if let Some(nt) = mem.get(name_rva.saturating_add(2)..) {
                    if let Some(nlen) = nt.iter().take(256).position(|&b| b == 0) {
                        if let Ok(sym) = core::str::from_utf8(&nt[..nlen]) {
                            if implemented(g, sym) {
                                let slot = if let Some(idx) = imports.iter().position(|(d, n)| group(d) == Some(g) && n == sym) {
                                    Some(idx)
                                } else if imports.len() < cap {
                                    imports.push((dll.clone(), String::from(sym)));
                                    Some(imports.len() - 1)
                                } else { None };
                                if let Some(idx) = slot {
                                    let thunk_addr = tbase + idx as u64 * 16;
                                    mem[iat..iat + 8].copy_from_slice(&thunk_addr.to_le_bytes());
                                }
                            }
                        }
                    }
                }
            }
            int += 8;
            iat += 8;
        }
    }
}

fn build(space: &mut AddressSpace, path: &str, image: &[u8], img: &pe::Image, args: &[u8],initial_cwd:Option<&str>) -> Result<(TrapFrame, State), i64> {
    let size = hkos_kernel::linux_abi::align_up(img.size_of_image as u64);
    // Preferred base when it is a free user address, otherwise anywhere (needs relocations).
    let base = if crate::mm::is_user_range(img.image_base, size) && img.image_base + size < vmm::MMAP_BASE { img.image_base }
        else if !img.relocs.is_empty() { space.find_free(size).ok_or(ENOMEM)? } else { return Err(ENOEXEC) };
    let mut mem = pe::try_layout(image, img).map_err(|_| ENOMEM)?;
    let is_pe32_clr = pe::detect_bitness(image) == Ok(pe::PeBitness::Pe32) && is_clr(image);
    if !is_pe32_clr {
        pe::relocate(&mut mem, img, base);
    }
    // Command line (ANSI and UTF-16) in its own page (allocated before IAT binding so CRT data symbols can reference it).
    let module_path = to_win(path);
    let mut argv: Vec<String> = vec![module_path.clone()]; argv.extend(hkos_kernel::linux_abi::split_args(args));
    let av: Vec<&str> = argv.iter().map(|s| s.as_str()).collect();
    let cl = pe::command_line(&av);
    let mut blk = cl.as_bytes().to_vec(); blk.push(0); while blk.len() % 2 != 0 { blk.push(0); }
    let cmd_w_off = blk.len(); for u in cl.encode_utf16() { blk.extend_from_slice(&u.to_le_bytes()); } blk.extend_from_slice(&[0, 0]);
    let clen = hkos_kernel::linux_abi::align_up(blk.len() as u64);
    let cbase = space.find_free(clen).ok_or(ENOMEM)?; space.add_vma(cbase, clen, PROT_R)?; space.map_with_data(cbase, clen, &blk, PROT_R).map_err(|_| ENOMEM)?;
    let crt_data = init_crt_data(space, cbase, cbase + cmd_w_off as u64, argv.len() as u32)?;
    // Initialize PE32+ TLS directory (if present) and collect TLS callbacks.
    let (raw_tls_cbs, tls_start, tls_end) = if is_pe32_clr { (Vec::new(), 0, 0) } else { init_pe_tls(image, &mut mem, base, size, 0) };
    let tls_callbacks: Vec<(u64, u64)> = raw_tls_cbs.into_iter().map(|cb| (base, cb)).collect();
    // Thunk page(s): one 16-byte stub per import, spare stubs for GetProcAddress/delay-imports, then the exit and callback-return stubs.
    let n = img.imports.len(); let cap = n + DYN_SLOTS;
    if cap >= CALLBACK_SLOT as usize { return Err(ENOEXEC); }
    let pow_offset = (cap + 2) * 16;
    // The assembler pads the relocation-free guest routine to exactly 320 bytes.
    let pow_code = unsafe { &hkos_guest_pow };
    let tsize = hkos_kernel::linux_abi::align_up((pow_offset + pow_code.len()) as u64);
    let tbase = space.find_free(tsize).ok_or(ENOMEM)?;
    let mut thunks = vec![0xCCu8; tsize as usize];
    for i in 0..cap { thunks[i * 16..i * 16 + 16].copy_from_slice(&thunk((THUNK_MAGIC as u32) | i as u32)); }
    let mut imports = Vec::new();
    for (i, im) in img.imports.iter().enumerate() {
        let name = resolve_import_name(&im.dll, &im.symbol);
        if !is_pe32_clr {
            let target = if group(&im.dll) == Some("msvcrt") {
                crt_data_slot(crt_data, &name).unwrap_or(tbase + i as u64 * 16)
            } else {
                tbase + i as u64 * 16
            };
            mem[im.iat_rva as usize..im.iat_rva as usize + 8].copy_from_slice(&target.to_le_bytes());
        }
        imports.push((im.dll.clone(), name));
    }
    if !is_pe32_clr {
        resolve_delay_imports_static(image, &mut mem, base, tbase, cap, &mut imports);
    }
    // A Windows x64 float travels in XMM0. Use a user-mode MOVD pair to
    // shuttle the bits through EDX/EAX. Pre-bind for later LoadLibrary calls.
    if !imports.iter().any(|(d,n)|group(d)==Some("msvcrt") && n=="ceilf") && imports.len()<cap {
        imports.push((String::from("msvcrt.dll"),String::from("ceilf")));
    }
    if !imports.iter().any(|(d,n)|group(d)==Some("msvcrt") && n=="pow") {
        if imports.len() >= cap { return Err(ENOEXEC); }
        imports.push((String::from("msvcrt.dll"),String::from("pow")));
    }
    thunks[pow_offset..pow_offset+pow_code.len()].copy_from_slice(pow_code);
    for (i,(dll,name)) in imports.iter().enumerate() {
        if group(dll)==Some("msvcrt") && name=="pow" {
            let at = i * 16;
            thunks[at] = 0xe9;
            thunks[at+1..at+5].copy_from_slice(&((pow_offset-at-5) as i32).to_le_bytes());
        }
        if group(dll)==Some("msvcrt") && name=="ceilf" {
            let code=&mut thunks[i*16..i*16+16];
            code[..5].copy_from_slice(&[0x66,0x0f,0x7e,0xc2,0xb8]);
            code[5..9].copy_from_slice(&((THUNK_MAGIC as u32)|i as u32).to_le_bytes());
            code[9..].copy_from_slice(&[0x0f,0x05,0x66,0x0f,0x6e,0xc0,0xc3]);
        }
    }
    thunks[cap * 16..cap * 16 + 16].copy_from_slice(&result_stub((THUNK_MAGIC | EXIT_SLOT) as u32));
    thunks[(cap + 1) * 16..(cap + 2) * 16].copy_from_slice(&result_stub((THUNK_MAGIC | CALLBACK_SLOT) as u32));
    // Headers read-only, each section with its own protection; writable+executable sections are refused (W^X).
    if !is_pe32_clr {
        let hdr = hkos_kernel::linux_abi::align_up(img.size_of_headers as u64);
        space.add_vma(base, hdr, PROT_R)?; space.map_with_data(base, hdr, &mem[..hdr as usize], PROT_R).map_err(|_| ENOMEM)?;
        for s in &img.sections {
            let prot = prot_of(s.flags); if prot & PROT_W != 0 && prot & PROT_X != 0 { return Err(ENOEXEC); }
            let len = hkos_kernel::linux_abi::align_up(s.vsize.max(s.raw_size) as u64); if len == 0 { continue; }
            let end = (s.rva as u64 + len).min(mem.len() as u64);
            space.add_vma(base + s.rva as u64, len, prot.max(PROT_R))?;
            space.map_with_data(base + s.rva as u64, len, &mem[s.rva as usize..end as usize], prot.max(PROT_R)).map_err(|_| ENOMEM)?;
        }
    }
    space.add_vma(tbase, tsize, PROT_R | PROT_X)?; space.map_with_data(tbase, tsize, &thunks, PROT_R | PROT_X).map_err(|_| ENOMEM)?;
    // Stack: the entry point sees a call frame (return address to the exit stub, 32-byte shadow space).
    let r = crate::random::u64();
    let ssize = img.stack_reserve.clamp(256 << 10, 64 << 20) & !0xfff;
    let top = vmm::USER_STACK_TOP - (r & 0x3FFF) * crate::mm::PAGE;
    space.add_vma(top - ssize, ssize, PROT_R | PROT_W)?;
    let rsp = top - 0x48;
    if !space.copy_out(rsp, &(tbase + cap as u64 * 16).to_le_bytes()) { return Err(ENOMEM); }
    // Initial x64 NT_TIB and a minimal PEB: self, stack bounds, client IDs (filled before
    // publication), PEB pointer and image base. Remaining Windows process structures are absent.
    let teb = space.find_free(8192).ok_or(ENOMEM)?;
    space.add_vma(teb, 8192, PROT_R | PROT_W)?;
    let peb = teb + 4096;
    let tls_array = teb + 0x200;
    let tls_data_len = if tls_start >= base && tls_end > tls_start && tls_end <= base + size { (tls_end - tls_start) as usize } else { 0 };
    let tls_data_addr = if tls_data_len > 0xD00 {
        let tlen = hkos_kernel::linux_abi::align_up(tls_data_len as u64);
        let addr = space.find_free(tlen).ok_or(ENOMEM)?;
        space.add_vma(addr, tlen, PROT_R | PROT_W)?;
        addr
    } else { teb + 0x300 };
    if tls_data_len > 0 {
        let off = (tls_start - base) as usize;
        if off + tls_data_len <= mem.len() && !space.copy_out(tls_data_addr, &mem[off..off + tls_data_len]) { return Err(ENOMEM); }
    }
    let mut tib = [0u8; 0x68];
    tib[0..8].copy_from_slice(&u64::MAX.to_le_bytes());
    tib[8..16].copy_from_slice(&top.to_le_bytes());
    tib[16..24].copy_from_slice(&(top - ssize).to_le_bytes());
    tib[0x30..0x38].copy_from_slice(&teb.to_le_bytes());
    tib[0x58..0x60].copy_from_slice(&tls_array.to_le_bytes());
    tib[0x60..0x68].copy_from_slice(&peb.to_le_bytes());
    let proc_params = peb + 0x400;
    let mut pp = [0u8; 0x100];
    pp[0..4].copy_from_slice(&0x100u32.to_le_bytes());
    pp[4..8].copy_from_slice(&0x100u32.to_le_bytes());
    pp[8..12].copy_from_slice(&1u32.to_le_bytes()); // RTL_USER_PROC_PARAMS_NORMALIZED
    pp[0x20..0x28].copy_from_slice(&fd2h(1).to_le_bytes());
    pp[0x30..0x38].copy_from_slice(&fd2h(0).to_le_bytes());
    pp[0x38..0x40].copy_from_slice(&fd2h(1).to_le_bytes());
    pp[0x40..0x48].copy_from_slice(&fd2h(2).to_le_bytes());
    let cmd_w_bytes = (blk.len().saturating_sub(cmd_w_off + 2)).min(0xFFFE) as u16;
    pp[0x80..0x82].copy_from_slice(&cmd_w_bytes.to_le_bytes());
    pp[0x82..0x84].copy_from_slice(&(cmd_w_bytes + 2).to_le_bytes());
    pp[0x88..0x90].copy_from_slice(&(cbase + cmd_w_off as u64).to_le_bytes());
    pp[0xC0..0xC4].copy_from_slice(&1u32.to_le_bytes()); // SW_SHOWNORMAL
    if !space.copy_out(teb, &tib)
        || !space.copy_out(tls_array, &tls_data_addr.to_le_bytes())
        || !space.copy_out(peb + 0x10, &base.to_le_bytes())
        || !space.copy_out(peb + 0x20, &proc_params.to_le_bytes())
        || !space.copy_out(proc_params, &pp)
    { return Err(ENOMEM); }
    // GUI programs get WinMain-style registers too (hInstance in rcx); console entry points ignore them.
    let mut f = sched::user_frame(base + img.entry_rva as u64, rsp, 0, 0); f.rcx = base;
    // Relative paths start in the user's folder (HKOS's native shell has no per-process current directory).
    let cwd = String::from(initial_cwd.unwrap_or_else(||if crate::fs::lookup("/home/user").is_ok() { "/home/user" } else { "/" }));
    // Ask compatible .NET runtimes to use distinct writable and executable views.
    let env = vec![("DOTNET_EnableWriteXorExecute".into(), "1".into()), ("ProgramFiles".into(), PROGRAMS_DIR.into()), ("ProgramW6432".into(), PROGRAMS_DIR.into()), ("PATH".into(), "C:\\bin;C:\\usr\\bin".into()), ("USERPROFILE".into(), "C:\\home\\user".into()), ("HOMEDRIVE".into(), "C:".into()), ("HOMEPATH".into(), "\\home\\user".into()),
        ("TEMP".into(), "C:\\tmp".into()), ("TMP".into(), "C:\\tmp".into()), ("COMPUTERNAME".into(), "HKOS".into()), ("USERNAME".into(), "user".into()), ("OS".into(), "Windows_NT".into()),
        ("HKOS".into(), "1".into()), ("NUMBER_OF_PROCESSORS".into(), format!("{}", (crate::arch::percpu::ONLINE.load(core::sync::atomic::Ordering::Relaxed) as usize).max(1)))];
    let reg_keys = default_registry();
    Ok((f, State { managed_start:None, dll_directory:None, dll_search:0x1000, libraries: Vec::new(), loader_busy: false, loader_owner: None, critical_sections: crate::win_critical::CriticalSections::default(), srw: BTreeMap::new(), cv_waiters: BTreeMap::new(), init_once: BTreeMap::new(), wait_flags:BTreeMap::new(), events: BTreeMap::new(), next_event: 0x10000000, worker_threads: BTreeMap::new(), thread_creations: 0, pending_threads: 0, std_handles: [fd2h(0), fd2h(1), fd2h(2)], startup_handles: [fd2h(0), fd2h(1), fd2h(2)], image_base: base, image_size: size, imports, teb, cmd_a: cbase, cmd_w: cbase + cmd_w_off as u64, crt_data, heap_next: 0, heap_end: 0,
        primary_wait:None, file_apis_oem:false, error_mode:0, thread_error_modes:BTreeMap::new(),
        cng_next: 0x434e47000000, cng_providers: BTreeMap::new(), cng_hashes: BTreeMap::new(),
        heap_live: BTreeMap::new(), heap_free: Vec::new(), virt: BTreeMap::new(), cwd, tbase, cap, conts: BTreeMap::new(), argv, env, module_path,
        rng_contexts:BTreeSet::new(),next_rng_context:0x4353500000000000,
        tls: Vec::new(), fls: Vec::new(), finds: BTreeMap::new(), next_find: 0x7000, gdip_images:BTreeMap::new(), accelerators:BTreeMap::new(), modifiers:0, dialogs:BTreeMap::new(), gui: hkos_kernel::win32_gui::Session::new(), crt: Default::default(),
        gui_app: img.subsystem == pe::SUBSYSTEM_GUI, unhandled_filter: 0, env_blocks: Vec::new(), wlong: BTreeMap::new(),
        etw_providers: BTreeMap::new(), next_etw: 1, event_sources: BTreeMap::new(),
        owned_list_icons:BTreeMap::new(), image_lists:BTreeMap::new(), recent_docs: VecDeque::new(), reg_keys, reg_handles: BTreeMap::new(), next_reg_handle: 0x5000_0000, reg_generation: 0,
        veh_handlers: Vec::new(), next_veh: 1, vch_handlers: Vec::new(), next_vch: 1,
        dyn_func_tables: Vec::new(), dyn_func_callbacks: Vec::new(),
        apcs: BTreeMap::new(),
        tls_callbacks, dll_tls:BTreeMap::new(),thread_dpi:BTreeMap::new(),worker_tebs:BTreeMap::new(), drop_targets:BTreeMap::new(), com_init: BTreeMap::new(),
        fibers: BTreeMap::new(), thread_fiber: BTreeMap::new(), next_fiber: 1, temp_seq: 1, edit_sel: BTreeMap::new(),
        scaled_icons: BTreeMap::new(), private_icons: Default::default(), shared_icons: BTreeMap::new(),
        policy_handles: BTreeSet::new(), next_policy: 0x5555_0001,
        heaps: BTreeMap::from([(1, BTreeSet::new())]), next_heap: 2, wsa_refs: 0,
        hstrings: BTreeMap::new(), empty_hstring_buf: 0, com_classes: BTreeMap::new(), next_com_cookie: 1,
        com_objects: BTreeMap::new(), com_vtables: [0; 19],
        wave_outs: BTreeMap::new(), next_wave_out: 0x6000_0000,
        gl_contexts: BTreeMap::new(), gl_current: BTreeMap::new(), next_gl_ctx: 0x7000_0000, gl_strings: BTreeMap::new(),
        iocps: BTreeMap::new(), iocp_assoc: BTreeMap::new(), next_iocp: 0x3000_0000,
        pipe_instances: BTreeMap::new(), pipe_handles: BTreeMap::new(),
        next_pipe_instance: 1, next_pipe_handle: 0x4000_0000,
        jobs: BTreeMap::new(), job_names: BTreeMap::new(), next_job: 0x8000_0000,
        timer_names: BTreeMap::new(),
        process_queries: alloc::collections::BTreeSet::new(), tokens: BTreeMap::new(), next_token: 0x9000_0000,
        cert_stores: BTreeMap::new(), next_cert_store: 0xA000_0000,
        sym_initialized: false, sym_options: 0,
        dwm_attrs: BTreeMap::new(),
        themes: BTreeMap::new(), next_theme: 0xB000_0000,
        sections: BTreeMap::new(), section_views: BTreeMap::new(), next_section: 0xC000_0000,
        net_handles: BTreeMap::new(), next_net_handle: 0xD000_0000,
        devinfos: BTreeSet::new(), next_devinfo: 0xE000_0000,
        avrt_handles: BTreeSet::new(), next_avrt: 0xE800_0000,
        execution_state: BTreeMap::new(),
        thread_locales: BTreeMap::new(),
        fdi_contexts: BTreeMap::new(), next_fdi: 0xE900_0000 }))
}

/// Release compatibility TLS values when a kernel thread terminates.
pub(crate) fn thread_cleanup(p: &Process, tid: u64, code: i64) {
    if let Some(s) = p.windows.lock().as_mut() {
        s.conts.remove(&tid);
        s.apcs.remove(&tid);
        s.cv_waiters.retain(|&(_, t), _| t != tid);
        s.critical_sections.abandon(tid);
        s.srw.retain(|_, (writer, readers)| { if *writer == Some(tid) { *writer = None; } readers.remove(&tid); writer.is_some() || !readers.is_empty() });
        for once in s.init_once.values_mut() { once.abandon(tid); }
        s.init_once.retain(|_, once| !once.is_uninitialized());
        if let Some(primary)=&s.primary_wait {
            if let WaitObject::Thread{tid:owner,code:result}=&mut *primary.lock(){
                if *owner==tid {*result=Some(code as u32);}
            }
        }
        s.thread_dpi.remove(&tid);
        s.worker_tebs.remove(&tid);
        if let Some(object) = s.worker_threads.remove(&tid) { if let WaitObject::Thread { code: status, .. } = &mut *object.lock() { *status = Some(code as u32); } }
        for object in s.events.values() {
            if let WaitObject::Mutex { owner, depth, abandoned } = &mut *object.lock() {
                if *owner == Some(tid) { *owner = None; *depth = 0; *abandoned = true; }
            }
        }
        for values in s.tls.iter_mut().flatten() { values.remove(&tid); }
        for (_, values) in s.fls.iter_mut().flatten() { values.remove(&tid); }
        s.com_init.remove(&tid);
        s.gl_current.remove(&tid);
        s.execution_state.remove(&tid);
        s.thread_error_modes.remove(&tid);
        s.thread_locales.remove(&tid);
        s.crt.thread_cleanup(tid);
        if let Some(fh) = s.thread_fiber.remove(&tid) { s.fibers.remove(&fh); }
        if s.loader_owner.is_some_and(|(t, _)| t == tid) {
            s.loader_busy = false;
            s.loader_owner = None;
        }
    }
}
pub(crate) fn with<R>(p: &Process, f: impl FnOnce(&mut State) -> R) -> R { f(p.windows.lock().as_mut().expect("windows state")) }
pub(crate) fn fail(_p: &Process, err: u32, ret: u64) -> Result<u64, i64> { sched::set_win_last_error(err); Ok(ret) }
pub(crate) fn ok_clear(_p: &Process, ret: u64) -> Result<u64, i64> { sched::set_win_last_error(0); Ok(ret) }
/// Convert between UTC SYSTEMTIME and local SYSTEMTIME using a fixed-bias TIME_ZONE_INFORMATION.
/// Adapted from Wine's `TzSpecificLocalTimeToSystemTime` (`dlls/kernelbase/locale.c`, LGPL-2.1-or-later).
fn tz_convert_system_time(p: &Process, tz_ptr: u64, in_ptr: u64, out_ptr: u64, to_local: bool) -> Result<u64, i64> {
    if in_ptr == 0 || out_ptr == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
    let input = copy_in(p, in_ptr, 16)?;
    let field = |i: usize| u16::from_le_bytes([input[i * 2], input[i * 2 + 1]]);
    let (y, m, d, h, mi, sec, ms) = (field(0), field(1), field(3), field(4), field(5), field(6), field(7));
    if !(1601..=9999).contains(&y) || m > 12 || d > 31 || h > 23 || mi > 59 || sec > 59 || ms > 999 {
        return fail(p, ERROR_INVALID_PARAMETER, 0);
    }
    // HKOS system zone is UTC. Honor explicit fixed offsets in minutes.
    let bias = if tz_ptr == 0 { 0 } else {
        let tz = copy_in(p, tz_ptr, 172)?;
        if tz[70..72] != [0, 0] || tz[154..156] != [0, 0] {
            return fail(p, 50, 0); // transition rules not supported
        }
        i32::from_le_bytes(tz[..4].try_into().unwrap()) as i64
    };
    let shift = if y < 1970 { 400 } else { 0 };
    let Some(t) = hkos_kernel::civil_time::unix_seconds(y + shift, m as u8, d as u8, h as u8, mi as u8, sec as u8)
        else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
    let delta = if to_local { -bias * 60 } else { bias * 60 };
    let converted = t as i64 + if shift == 0 { 12622780800 } else { 0 } + delta;
    if !(978307200..266025081600).contains(&converted) { return fail(p, ERROR_INVALID_PARAMETER, 0); }
    let (yr, mo, day, hr, min, s) = hkos_kernel::civil_time::civil(converted as u64);
    let fields = [yr - 400, mo as u16, ((converted / 86400 + 4) % 7) as u16, day as u16, hr as u16, min as u16, s as u16, ms];
    copy_out(p, out_ptr, &fields.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>())?;
    Ok(1)
}
pub(crate) fn h2fd(h: u64) -> Option<u64> { if h == 0 || h % 4 != 0 || h > 4 * 4096 { None } else { Some(h / 4 - 1) } }
pub(crate) fn fd2h(fd: u64) -> u64 { (fd + 1) * 4 }
pub(crate) fn put32(p: &Process, ptr: u64, v: u32) -> Result<(), i64> { if ptr != 0 { copy_out(p, ptr, &v.to_le_bytes())?; } Ok(()) }
pub(crate) fn put64(p: &Process, ptr: u64, v: u64) -> Result<(), i64> { if ptr != 0 { copy_out(p, ptr, &v.to_le_bytes())?; } Ok(()) }
pub(crate) fn get64(p: &Process, ptr: u64) -> Result<u64, i64> { Ok(u64::from_le_bytes(copy_in(p, ptr, 8)?[..8].try_into().unwrap())) }
pub(crate) fn get32(p: &Process, ptr: u64) -> Result<u32, i64> { Ok(u32::from_le_bytes(copy_in(p, ptr, 4)?[..4].try_into().unwrap())) }
/// NUL-terminated string from program memory, read page-chunk-wise; `wide` reads UTF-16 units. Bounded by `max` units.
pub(crate) fn read_units(p: &Process, ptr: u64, wide: bool, max: usize) -> Result<Vec<u16>, i64> {
    if ptr == 0 { return Err(-14); }
    let unit = if wide { 2 } else { 1 }; let mut out = Vec::new(); let mut a = ptr;
    while out.len() < max {
        let n = ((crate::mm::PAGE - (a % crate::mm::PAGE)) as usize).min(256).max(unit) / unit * unit;
        let b = copy_in(p, a, n as u64)?;
        for c in b.chunks_exact(unit) { let v = if wide { u16::from_le_bytes([c[0], c[1]]) } else { c[0] as u16 }; if v == 0 || out.len() >= max { return Ok(out); } out.push(v); }
        a += n as u64;
    }
    Ok(out)
}
pub(crate) fn cstr_bytes(p: &Process, ptr: u64, max: usize) -> Result<Vec<u8>, i64> { Ok(read_units(p, ptr, false, max)?.into_iter().map(|u| u as u8).collect()) }
pub(crate) fn cstr_a(p: &Process, ptr: u64) -> Result<String, i64> { Ok(String::from_utf8_lossy(&cstr_bytes(p, ptr, 32768)?).into()) }
pub(crate) fn cstr_w(p: &Process, ptr: u64) -> Result<String, i64> { Ok(String::from_utf16_lossy(&read_units(p, ptr, true, 32768)?)) }
pub(crate) fn cstr(p: &Process, ptr: u64, wide: bool) -> Result<String, i64> { if wide { cstr_w(p, ptr) } else { cstr_a(p, ptr) } }
/// Writes `s` NUL-terminated into a caller buffer of `cap` units (A: UTF-8 bytes, W: UTF-16). Returns units written
/// without the NUL, or Err(needed units incl. NUL) when it does not fit.
pub(crate) fn put_str(p: &Process, ptr: u64, cap: u64, s: &str, wide: bool) -> Result<Result<u64, u64>, i64> {
    if wide { let u: Vec<u16> = s.encode_utf16().collect(); if (u.len() as u64) >= cap { return Ok(Err(u.len() as u64 + 1)); }
        let mut b: Vec<u8> = u.iter().flat_map(|x| x.to_le_bytes()).collect(); b.extend_from_slice(&[0, 0]); copy_out(p, ptr, &b)?; Ok(Ok(u.len() as u64)) }
    else { let b = s.as_bytes(); if (b.len() as u64) >= cap { return Ok(Err(b.len() as u64 + 1)); } let mut v = b.to_vec(); v.push(0); copy_out(p, ptr, &v)?; Ok(Ok(b.len() as u64)) }
}
/// Argument `i` (0-based) of the current Win32 call: rcx/rdx/r8/r9, then the caller's stack above the shadow space.
pub(crate) fn arg(p: &Process, f: &TrapFrame, i: u64) -> Result<u64, i64> {
    match i { 0 => Ok(f.r10), 1 => Ok(f.rdx), 2 => Ok(f.r8), 3 => Ok(f.r9), _ => get64(p, f.rsp + 0x28 + (i - 4) * 8) }
}

/// Windows path -> HKOS path: C:\ is the HKOS root (drive letters), / and \ both separate, relative = current directory.
pub(crate) fn win_path(p: &Process, w: &str) -> String {
    let cwd=with(p,|st|st.cwd.clone());
    resolve_app_path(&cwd,w)
}

pub(crate) fn resolve_app_path(cwd:&str,w:&str)->String {
    let slash=w.replace('\\',"/");
    let s=slash.strip_prefix("//?/").or_else(||slash.strip_prefix("/??/"))
        .filter(|tail|tail.as_bytes().get(1..3)==Some(b":/")).unwrap_or(&slash);
    let mounted = mounted_letter(cwd);
    let current = mounted.map(|(letter, _)| letter as u8).unwrap_or_else(|| {
        cwd.strip_prefix("/drives/").and_then(|v| v.split('/').next())
            .filter(|v| v.len()==1 && v.as_bytes()[0].is_ascii_alphabetic())
            .map_or(b'C', |v| v.as_bytes()[0].to_ascii_uppercase())
    });
    let drive=s.as_bytes().first().filter(|c|c.is_ascii_alphabetic() && s.as_bytes().get(1)==Some(&b':'));
    let (letter,tail)=match drive {
        Some(c)=> (c.to_ascii_uppercase(),&s[2..]),
        None if w.starts_with('\\') && !w.starts_with("\\\\")=>(current,s),
        None if s.starts_with('/')=>return normalize(s),
        None=>(current,s)
    };
    // Keep an existing mounted cwd pinned to its disk when resolving relative names.
    let root = if letter == b'C' {
        String::new()
    } else if let Some((_, base)) = mounted.filter(|_| current == letter) {
        String::from(base)
    } else {
        hkos_kernel::drive_letters::translate(&format!("{}:", letter as char), &crate::fs::foreign::drives())
            .unwrap_or_else(|| format!("/drives/{}", letter as char))
    };
    let base = if !tail.starts_with('/') && current == letter {
        cwd.strip_prefix(&root).unwrap_or("")
    } else { "" };
    let local=normalize(&format!("{}/{}",base,tail));
    if root.is_empty(){local}else if local=="/"{root}else{format!("{}{}",root,local)}
}
fn normalize(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for c in path.split('/') { match c { "" | "." => {}, ".." => { parts.pop(); } x => parts.push(x) } }
    let mut s = String::new(); for x in parts { s.push('/'); s.push_str(x); } if s.is_empty() { s.push('/'); } s
}
fn mounted_letter(path: &str) -> Option<(char, &str)> {
    if !path.starts_with("/mnt/disk") { return None; }
    crate::fs::foreign::drives().into_iter().find_map(|drive| {
        let base = drive.vol.path.as_deref()?;
        let tail = path.strip_prefix(base)?;
        if !tail.is_empty() && !tail.starts_with('/') { return None; }
        Some((drive.letter?, &path[..base.len()]))
    })
}

pub(crate) fn to_win(path: &str) -> String {
    if let Some((letter, base)) = mounted_letter(path) {
        return format!("{}:\\{}", letter, path[base.len()..].trim_start_matches('/').replace('/', "\\"));
    }
    if let Some(rest) = path.strip_prefix("/drives/") {
        let b = rest.as_bytes();
        if b.first().is_some_and(|c| c.is_ascii_alphabetic()) && (b.len() == 1 || b[1] == b'/') {
            return format!("{}:\\{}", (b[0] as char).to_ascii_uppercase(), rest[1..].trim_start_matches('/').replace('/', "\\"));
        }
    }
    format!("C:{}", if path == "/" { String::from("\\") } else { path.replace('/', "\\") }) }

pub(crate) fn open_path(p: &Process, path: &str, write: bool, disposition: u64) -> Result<Result<u64, u32>, i64> {
    open_descriptor(p, path, if write { 2 } else { 0 }, disposition, false, 0x180)
}
pub(crate) fn open_descriptor(p: &Process, path: &str, access: u32, disposition: u64, append: bool, permissions: u32) -> Result<Result<u64, u32>, i64> {
    let write = access != 0;
    let exists = crate::fs::lookup(path).is_ok();
    let mut fl = if write { crate::fs::O_WRITE } else { 0 };
    if append { fl |= crate::fs::O_APPEND; }
    match disposition {
        1 => { if exists { return Ok(Err(ERROR_FILE_EXISTS)); } fl |= crate::fs::O_CREATE | crate::fs::O_WRITE | crate::fs::O_EXCL; } // CREATE_NEW
        2 => fl |= crate::fs::O_CREATE | crate::fs::O_TRUNC | crate::fs::O_WRITE, // CREATE_ALWAYS
        3 => { if !exists { return Ok(Err(ERROR_FILE_NOT_FOUND)); } } // OPEN_EXISTING
        4 => fl |= crate::fs::O_CREATE | crate::fs::O_WRITE, // OPEN_ALWAYS
        5 => { if !exists { return Ok(Err(ERROR_FILE_NOT_FOUND)); } fl |= crate::fs::O_TRUNC | crate::fs::O_WRITE; } // TRUNCATE_EXISTING
        _ => return Ok(Err(ERROR_INVALID_PARAMETER)),
    }
    if exists && crate::fs::lookup(path).is_ok_and(|n| n.is_dir()) { return Ok(Err(ERROR_ACCESS_DENIED)); }
    // Set the creation mode atomically. Existing files retain their permissions.
    let mode=if permissions & 0x80 == 0 {0o444} else if path.starts_with("/home/user/Programs/") && path.to_ascii_lowercase().ends_with(".exe"){0o744}else{0o644};
    let f = match crate::fs::open_as_mode(path, fl, p.uid, p.gid,mode) { Ok(f) => f, Err(crate::fs::FsError::NotFound) => return Ok(Err(ERROR_PATH_NOT_FOUND)), Err(crate::fs::FsError::Exists) => return Ok(Err(ERROR_FILE_EXISTS)), Err(_) => return Ok(Err(ERROR_ACCESS_DENIED)) };
    let rights = (if access == 1 { 0 } else { RIGHT_READ }) | if f.writable { RIGHT_WRITE } else { 0 } | process::RIGHT_DUP;
    Ok(Ok(p.handles.lock().insert(process::Handle { obj: Object::File(f), rights })?))
}
static FILE_SHARES: crate::sync::SpinLock<BTreeMap<usize, Vec<(u64, u64, u8, u8)>>> = crate::sync::SpinLock::new(BTreeMap::new());
fn share_access_bits(access: u64) -> u8 {
    ((if access & 0xb000_0021 != 0 { 1 } else { 0 })
        | (if access & 0x5000_0006 != 0 { 2 } else { 0 })
        | (if access & 0x1001_0000 != 0 { 4 } else { 0 })) as u8
}
fn share_conflict(entries: &[(u64, u64, u8, u8)], access_bits: u8, share_bits: u8) -> bool {
    entries.iter().any(|&(_, _, ex_acc, ex_shr)| (access_bits & !ex_shr) != 0 || (ex_acc & 7 & !share_bits) != 0)
}
fn release_file_share(pid: u64, fd: u64) {
    let mut shares = FILE_SHARES.lock();
    shares.retain(|_, entries| {
        entries.retain(|&(p, f, _, _)| p != pid || f != fd);
        !entries.is_empty()
    });
}
fn release_process_shares(pid: u64) {
    let mut shares = FILE_SHARES.lock();
    shares.retain(|_, entries| {
        entries.retain(|&(p, _, _, _)| p != pid);
        !entries.is_empty()
    });
}
fn normalize_pipe_name(raw: &str) -> Option<String> {
    let norm = raw.replace('/', "\\");
    let lower = norm.to_ascii_lowercase();
    let rest = lower.strip_prefix("\\\\.\\pipe\\").or_else(|| lower.strip_prefix("\\\\?\\pipe\\"))?;
    if rest.is_empty() { None } else { Some(String::from(rest)) }
}

fn iocp_push_packet(port: &mut IocpPort, pkt: IocpPacket) -> Result<(), u32> {
    if port.queue.len() >= 65536 { return Err(ERROR_NOT_ENOUGH_MEMORY); }
    port.queue.push_back(pkt);
    Ok(())
}

fn iocp_pop_packets(port: &mut IocpPort, max: usize) -> Vec<IocpPacket> {
    let count = max.min(port.queue.len());
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        if let Some(pkt) = port.queue.pop_front() { out.push(pkt); }
    }
    out
}

fn insert_port(s: &mut State, port: PortRef) -> Result<u64,u32> {
    if s.iocps.len() >= 256 { return Err(ERROR_NOT_ENOUGH_MEMORY); }
    let h = s.next_iocp;
    s.next_iocp = h.checked_add(4).filter(|v| *v < 0x4000_0000).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    s.iocps.insert(h,port);
    Ok(h)
}

fn is_associable_handle(p: &Process, h: u64) -> bool {
    if with(p, |s| s.pipe_handles.contains_key(&h)) { return true; }
    let Some(fd) = h2fd(h) else { return false; };
    p.handles.lock().get(fd, 0).is_ok_and(|h| matches!(h.obj,Object::File(_) | Object::Pipe(_)))
}

fn post_iocp_if_associated(p: &Process, handle: u64, bytes: u32, ov: u64) {
    post_iocp_status(p,handle,bytes,ov,0);
}
fn post_iocp_status(p: &Process, handle: u64, bytes: u32, ov: u64, status:u32) {
    if ov == 0 { return; }
    if get64(p, ov + 24).unwrap_or(0) & 1 != 0 { return; }
    with(p, |s| {
        if let Some((port, key)) = s.iocp_assoc.get(&handle) {
            let _ = iocp_push_packet(&mut port.lock(), IocpPacket { status, bytes, key:*key, overlapped: ov });
        }
    });
}

fn pipe_write_to_buf(buf: &mut VecDeque<u8>, msgs: &mut VecDeque<usize>, msg_mode: bool, data: &[u8]) {
    buf.extend(data.iter().copied());
    if msg_mode { msgs.push_back(data.len()); }
}

fn pipe_read_from_buf(buf: &mut VecDeque<u8>, msgs: &mut VecDeque<usize>, msg_mode: bool, max: usize) -> (Vec<u8>, bool) {
    if buf.is_empty() { return (Vec::new(), false); }
    if msg_mode {
        if let Some(&msg_len) = msgs.front() {
            let take = max.min(msg_len).min(buf.len());
            let mut out = Vec::with_capacity(take);
            for _ in 0..take { if let Some(b) = buf.pop_front() { out.push(b); } }
            if take < msg_len {
                if let Some(rem) = msgs.front_mut() { *rem -= take; }
                return (out, true);
            }
            msgs.pop_front();
            return (out, false);
        }
    }
    let take = max.min(buf.len());
    let mut out = Vec::with_capacity(take);
    for _ in 0..take { if let Some(b) = buf.pop_front() { out.push(b); } }
    (out, false)
}

fn pipe_peek_from_buf(buf: &VecDeque<u8>, msgs: &VecDeque<usize>, msg_mode: bool, max: usize) -> (Vec<u8>, u32, u32) {
    let total = buf.len().min(u32::MAX as usize) as u32;
    let take = max.min(buf.len());
    let data: Vec<u8> = buf.iter().take(take).copied().collect();
    let left_msg = if msg_mode {
        msgs.front().map(|&m| m.saturating_sub(take).min(u32::MAX as usize) as u32).unwrap_or(0)
    } else {
        0
    };
    (data, total, left_msg)
}

const JOB_OBJECT_LIMIT_ACTIVE_PROCESS: u32 = 0x0000_0008;

fn job_assign_process(job: &mut JobObject, pid: u64) -> Result<(), u32> {
    if (job.limit_flags & JOB_OBJECT_LIMIT_ACTIVE_PROCESS) != 0
        && job.active_process_limit > 0
        && !job.processes.contains(&pid)
        && job.processes.len() >= job.active_process_limit as usize
    {
        return Err(ERROR_NOT_ENOUGH_QUOTA);
    }
    job.processes.insert(pid);
    Ok(())
}

fn job_write_basic_limits(buf: &mut [u8], job: &JobObject) {
    buf[0..8].copy_from_slice(&job.per_process_user_time_limit.to_le_bytes());
    buf[8..16].copy_from_slice(&job.per_job_user_time_limit.to_le_bytes());
    buf[16..20].copy_from_slice(&job.limit_flags.to_le_bytes());
    buf[24..32].copy_from_slice(&job.min_working_set.to_le_bytes());
    buf[32..40].copy_from_slice(&job.max_working_set.to_le_bytes());
    buf[40..44].copy_from_slice(&job.active_process_limit.to_le_bytes());
    buf[48..56].copy_from_slice(&job.affinity.to_le_bytes());
    buf[56..60].copy_from_slice(&job.priority_class.to_le_bytes());
    buf[60..64].copy_from_slice(&job.scheduling_class.to_le_bytes());
}

fn job_read_basic_limits(buf: &[u8], job: &mut JobObject) {
    job.per_process_user_time_limit = i64::from_le_bytes(buf[0..8].try_into().unwrap());
    job.per_job_user_time_limit = i64::from_le_bytes(buf[8..16].try_into().unwrap());
    job.limit_flags = u32::from_le_bytes(buf[16..20].try_into().unwrap());
    job.min_working_set = u64::from_le_bytes(buf[24..32].try_into().unwrap());
    job.max_working_set = u64::from_le_bytes(buf[32..40].try_into().unwrap());
    job.active_process_limit = u32::from_le_bytes(buf[40..44].try_into().unwrap());
    job.affinity = u64::from_le_bytes(buf[48..56].try_into().unwrap());
    job.priority_class = u32::from_le_bytes(buf[56..60].try_into().unwrap());
    job.scheduling_class = u32::from_le_bytes(buf[60..64].try_into().unwrap());
}

fn job_query_info(job: &JobObject, info_class: u32, buf_len: usize) -> Result<Vec<u8>, u32> {
    match info_class {
        1 => {
            // JobObjectBasicAccountingInformation (48 bytes)
            if buf_len < 48 { return Err(ERROR_INSUFFICIENT_BUFFER); }
            let mut out = vec![0u8; 48];
            let active = if job.terminated { 0 } else { job.processes.len() as u32 };
            out[36..40].copy_from_slice(&(job.processes.len() as u32).to_le_bytes());
            out[40..44].copy_from_slice(&active.to_le_bytes());
            out[44..48].copy_from_slice(&job.total_terminated.to_le_bytes());
            Ok(out)
        }
        2 => {
            // JobObjectBasicLimitInformation (64 bytes on x64)
            if buf_len < 64 { return Err(ERROR_INSUFFICIENT_BUFFER); }
            let mut out = vec![0u8; 64];
            job_write_basic_limits(&mut out, job);
            Ok(out)
        }
        3 => {
            // JobObjectBasicProcessIdList
            let n = job.processes.len();
            let needed = 8 + n * 8;
            if buf_len < 8 { return Err(ERROR_INSUFFICIENT_BUFFER); }
            if buf_len < needed { return Err(ERROR_MORE_DATA); }
            let mut out = vec![0u8; needed];
            out[0..4].copy_from_slice(&(n as u32).to_le_bytes());
            out[4..8].copy_from_slice(&(n as u32).to_le_bytes());
            for (i, &pid) in job.processes.iter().enumerate() {
                out[8 + i * 8..16 + i * 8].copy_from_slice(&pid.to_le_bytes());
            }
            Ok(out)
        }
        4 => {
            if buf_len < 4 { return Err(ERROR_INSUFFICIENT_BUFFER); }
            Ok(job.ui_restrictions_class.to_le_bytes().to_vec())
        }
        6 => {
            if buf_len < 4 { return Err(ERROR_INSUFFICIENT_BUFFER); }
            Ok(job.end_of_job_action.to_le_bytes().to_vec())
        }
        7 => {
            if buf_len < 16 { return Err(ERROR_INSUFFICIENT_BUFFER); }
            let mut out = vec![0u8; 16];
            if let Some((key, port)) = job.completion_port {
                out[0..8].copy_from_slice(&key.to_le_bytes());
                out[8..16].copy_from_slice(&port.to_le_bytes());
            }
            Ok(out)
        }
        9 => {
            // JobObjectExtendedLimitInformation (144 bytes on x64)
            if buf_len < 144 { return Err(ERROR_INSUFFICIENT_BUFFER); }
            let mut out = vec![0u8; 144];
            job_write_basic_limits(&mut out[0..64], job);
            out[112..120].copy_from_slice(&job.process_memory_limit.to_le_bytes());
            out[120..128].copy_from_slice(&job.job_memory_limit.to_le_bytes());
            Ok(out)
        }
        _ => Err(ERROR_INVALID_PARAMETER),
    }
}

fn job_set_info(job: &mut JobObject, info_class: u32, data: &[u8]) -> Result<(), u32> {
    match info_class {
        2 => {
            if data.len() < 64 { return Err(ERROR_INVALID_PARAMETER); }
            job_read_basic_limits(&data[..64], job);
            Ok(())
        }
        4 => {
            if data.len() < 4 { return Err(ERROR_INVALID_PARAMETER); }
            job.ui_restrictions_class = u32::from_le_bytes(data[..4].try_into().unwrap());
            Ok(())
        }
        6 => {
            if data.len() < 4 { return Err(ERROR_INVALID_PARAMETER); }
            job.end_of_job_action = u32::from_le_bytes(data[..4].try_into().unwrap());
            Ok(())
        }
        7 => {
            if data.len() < 16 { return Err(ERROR_INVALID_PARAMETER); }
            let key = u64::from_le_bytes(data[0..8].try_into().unwrap());
            let port = u64::from_le_bytes(data[8..16].try_into().unwrap());
            job.completion_port = if port == 0 { None } else { Some((key, port)) };
            Ok(())
        }
        9 => {
            if data.len() < 144 { return Err(ERROR_INVALID_PARAMETER); }
            job_read_basic_limits(&data[..64], job);
            job.process_memory_limit = u64::from_le_bytes(data[112..120].try_into().unwrap());
            job.job_memory_limit = u64::from_le_bytes(data[120..128].try_into().unwrap());
            Ok(())
        }
        _ => Err(ERROR_INVALID_PARAMETER),
    }
}

fn encode_sid(auth: [u8; 6], subs: &[u32]) -> Option<Vec<u8>> {
    if subs.len() > 15 { return None; }
    let mut out = Vec::with_capacity(8 + subs.len() * 4);
    out.push(1); // SID_REVISION
    out.push(subs.len() as u8);
    out.extend_from_slice(&auth);
    for &s in subs {
        out.extend_from_slice(&s.to_le_bytes());
    }
    Some(out)
}

fn parse_numeric_sid(text:&str)->Option<Vec<u8>> {
    let mut fields=text.split('-');
    if !fields.next()?.eq_ignore_ascii_case("S") || fields.next()? != "1"{return None}
    let id=fields.next()?;
    let authority=if let Some(hex)=id.strip_prefix("0x").or_else(||id.strip_prefix("0X")){
        u64::from_str_radix(hex,16).ok()?
    }else{id.parse::<u64>().ok()?};
    if authority>>48!=0{return None}
    let mut subs=Vec::new();
    for field in fields {
        if subs.len()==15 || !field.bytes().all(|b|b.is_ascii_digit()){return None}
        subs.push(field.parse::<u32>().ok()?);
    }
    encode_sid(authority.to_be_bytes()[2..].try_into().ok()?,&subs)
}

fn sid_len_from_header(rev: u8, count: u8) -> Option<usize> {
    if rev == 1 && count <= 15 { Some(8 + 4 * count as usize) } else { None }
}

fn read_guest_sid(p: &Process, ptr: u64) -> Result<Vec<u8>, u32> {
    if ptr == 0 { return Err(ERROR_INVALID_SID); }
    let hdr = copy_in(p, ptr, 2).map_err(|_| ERROR_INVALID_SID)?;
    let Some(len) = sid_len_from_header(hdr[0], hdr[1]) else { return Err(ERROR_INVALID_SID); };
    let sid=copy_in(p, ptr, len as u64).map_err(|_| ERROR_INVALID_SID)?;
    if sid[..2]!=hdr[..] {return Err(ERROR_INVALID_SID)}
    Ok(sid)
}

fn token_user_sid(uid: u32) -> Vec<u8> {
    encode_sid([0, 0, 0, 0, 0, 5], &[21, 0x1122_3344, 0x5566_7788, 0x99aa_bbcc, 1000 + uid]).unwrap()
}

fn token_group_sids(is_admin: bool) -> Vec<(Vec<u8>, u32)> {
    let mut groups = vec![
        (encode_sid([0, 0, 0, 0, 0, 5], &[32, 545]).unwrap(), 0x7), // BUILTIN\Users
    ];
    if is_admin {
        groups.push((encode_sid([0, 0, 0, 0, 0, 5], &[32, 544]).unwrap(), 0x7)); // BUILTIN\Administrators
    }
    groups
}

fn token_integrity_sid(elevated: bool) -> Vec<u8> {
    encode_sid([0, 0, 0, 0, 0, 16], &[if elevated { 0x3000 } else { 0x2000 }]).unwrap()
}

fn token_query_info(tok: &WinToken, info_class: u32, buf_base: u64, buf_len: usize) -> Result<Vec<u8>, (u32, usize)> {
    match info_class {
        1 => {
            // TokenUser: SID_AND_ATTRIBUTES (16 bytes) + SID
            let sid = token_user_sid(tok.uid);
            let needed = 16 + sid.len();
            if buf_base == 0 || buf_len < needed { return Err((ERROR_INSUFFICIENT_BUFFER, needed)); }
            let mut out = vec![0u8; needed];
            out[0..8].copy_from_slice(&(buf_base + 16).to_le_bytes());
            out[16..].copy_from_slice(&sid);
            Ok(out)
        }
        2 => {
            // TokenGroups: GroupCount(4) + pad(4) + N*16 + SIDs
            let groups = token_group_sids(tok.is_admin);
            let hdr_len = 8 + groups.len() * 16;
            let sids_len: usize = groups.iter().map(|(s, _)| s.len()).sum();
            let needed = hdr_len + sids_len;
            if buf_base == 0 || buf_len < needed { return Err((ERROR_INSUFFICIENT_BUFFER, needed)); }
            let mut out = vec![0u8; needed];
            out[0..4].copy_from_slice(&(groups.len() as u32).to_le_bytes());
            let mut cur = hdr_len;
            for (i, (sid, attrs)) in groups.iter().enumerate() {
                let off = 8 + i * 16;
                out[off..off + 8].copy_from_slice(&(buf_base + cur as u64).to_le_bytes());
                out[off + 8..off + 12].copy_from_slice(&attrs.to_le_bytes());
                out[cur..cur + sid.len()].copy_from_slice(sid);
                cur += sid.len();
            }
            Ok(out)
        }
        3 => {
            // HKOS identities have no assignable NT privileges.
            if buf_base == 0 || buf_len < 4 { return Err((ERROR_INSUFFICIENT_BUFFER,4)); }
            Ok(0u32.to_le_bytes().to_vec())
        }
        18 => {
            // TokenElevationType: 1=Default, 2=Full
            let needed = 4;
            if buf_base == 0 || buf_len < needed { return Err((ERROR_INSUFFICIENT_BUFFER, needed)); }
            let val: u32 = if tok.elevated { 2 } else { 1 };
            Ok(val.to_le_bytes().to_vec())
        }
        20 => {
            // TokenElevation: TokenIsElevated (u32)
            let needed = 4;
            if buf_base == 0 || buf_len < needed { return Err((ERROR_INSUFFICIENT_BUFFER, needed)); }
            let val: u32 = if tok.elevated { 1 } else { 0 };
            Ok(val.to_le_bytes().to_vec())
        }
        25 => {
            // TokenIntegrityLevel: TOKEN_MANDATORY_LABEL (16 bytes) + SID
            let sid = token_integrity_sid(tok.elevated);
            let needed = 16 + sid.len();
            if buf_base == 0 || buf_len < needed { return Err((ERROR_INSUFFICIENT_BUFFER, needed)); }
            let mut out = vec![0u8; needed];
            out[0..8].copy_from_slice(&(buf_base + 16).to_le_bytes());
            out[8..12].copy_from_slice(&0x60u32.to_le_bytes()); // SE_GROUP_INTEGRITY | SE_GROUP_INTEGRITY_ENABLED
            out[16..].copy_from_slice(&sid);
            Ok(out)
        }
        _ => Err((ERROR_INVALID_PARAMETER, 0)),
    }
}

fn token_check_membership(tok: &WinToken, sid: &[u8]) -> bool {
    if sid == token_user_sid(tok.uid).as_slice() {
        return true;
    }
    token_group_sids(tok.is_admin).iter().any(|(g, _)| g.as_slice() == sid)
}

fn due_time_to_delay_ms(raw: i64, now_ft_ms: u64) -> u64 {
    if raw == 0 {
        0
    } else if raw < 0 {
        let rel_ms = ((-raw) as u64) / 10_000;
        if rel_ms == 0 { 1 } else { rel_ms }
    } else {
        ((raw as u64) / 10_000).saturating_sub(now_ft_ms)
    }
}

fn poll_wait_object(obj: &mut WaitObject, now_uptime_ms: u64) {
    if let WaitObject::Timer { signaled, due_ms, period_ms, .. } = obj {
        if let Some(due) = *due_ms {
            if now_uptime_ms >= due {
                *signaled = true;
                *due_ms = if *period_ms > 0 {
                    Some(now_uptime_ms.saturating_add(*period_ms as u64))
                } else {
                    None
                };
            }
        }
    }
}

fn try_acquire_wait_object(obj: &mut WaitObject, tid: u64, now_uptime_ms: u64) -> Option<u64> {
    poll_wait_object(obj, now_uptime_ms);
    match obj {
        WaitObject::Directory(w) => w.signaled.then_some(0),
        WaitObject::Child{code,..} => code.map(|_|0),
        WaitObject::Thread { code, .. } => code.map(|_| 0),
        WaitObject::Event { manual, signaled } => {
            if *signaled {
                if !*manual { *signaled = false; }
                Some(0)
            } else {
                None
            }
        }
        WaitObject::Semaphore { count, .. } => {
            if *count == 0 { None } else { *count -= 1; Some(0) }
        }
        WaitObject::Mutex { owner, depth, abandoned } => {
            if *owner == Some(tid) {
                if let Some(next) = depth.checked_add(1) { *depth = next; Some(0) } else { Some(0xffff_ffff) }
            } else if owner.is_none() {
                *owner = Some(tid);
                *depth = 1;
                let result = if *abandoned { 0x80 } else { 0 };
                *abandoned = false;
                Some(result)
            } else {
                None
            }
        }
        WaitObject::Timer { manual, signaled, .. } => {
            if *signaled {
                if !*manual { *signaled = false; }
                Some(0)
            } else {
                None
            }
        }
    }
}

fn open_named_pipe_client(p: &Process, pipe_name: &str, _access: u64) -> Result<u64, i64> {
    let mut completed_ov: Option<(u64, u64, u64)> = None;
    let res = with(p, |s| {
        if s.pipe_handles.len() >= 1024 { return Err(ERROR_NOT_ENOUGH_MEMORY); }
        let mut found_any = false;
        let mut target_id = None;
        for (&id, inst) in s.pipe_instances.iter() {
            if inst.name == pipe_name {
                found_any = true;
                if inst.state == PipeConnState::Listening && inst.server_open && !inst.client_open {
                    target_id = Some(id);
                    break;
                }
            }
        }
        let Some(id) = target_id else {
            return Err(if found_any { ERROR_PIPE_BUSY } else { ERROR_FILE_NOT_FOUND });
        };
        let h = s.next_pipe_handle;
        s.next_pipe_handle = h.checked_add(4).filter(|v| *v < 0x5000_0000).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        let inst = s.pipe_instances.get_mut(&id).unwrap();
        inst.state = PipeConnState::Connected;
        inst.client_open = true;
        completed_ov = inst.pending_connect_ov.take();
        s.pipe_handles.insert(h, PipeHandleEntry { instance_id: id, role: PipeRole::Client });
        Ok(h)
    });
    match res {
        Ok(h) => {
            if let Some((ov, srv_h, _)) = completed_ov {
                let _ = put64(p, ov, 0);
                let _ = put64(p, ov + 8, 0);
                if let Ok(ev) = get64(p, ov + 24) { signal_overlapped_event(p, ev); }
                post_iocp_if_associated(p, srv_h, 0, ov);
            }
            ok_clear(p, h)
        }
        Err(e) => fail(p, e, INVALID_HANDLE),
    }
}

fn create_file(p: &Process, name: String, access: u64, share_mode: u64, disposition: u64) -> Result<u64, i64> {
    if name.is_empty() { return fail(p, ERROR_PATH_NOT_FOUND, INVALID_HANDLE); }
    if let Some(pipe_name) = normalize_pipe_name(&name) {
        return open_named_pipe_client(p, &pipe_name, access);
    }
    let path = win_path(p, &name);
    let access_bits = share_access_bits(access);
    let share_bits = (share_mode as u8) & 0x7;
    if let Ok(existing) = crate::fs::lookup(&path) {
        if !existing.is_dir() {
            let key = Arc::as_ptr(&existing) as usize;
            let shares = FILE_SHARES.lock();
            if shares.get(&key).is_some_and(|e| share_conflict(e, access_bits, share_bits)) {
                return fail(p, ERROR_SHARING_VIOLATION, INVALID_HANDLE);
            }
        }
    }
    let write = access & 0x4000_0000 != 0 || access & 0x1000_0000 != 0 || access & 0x2 != 0; // GENERIC_WRITE / GENERIC_ALL / FILE_WRITE_DATA
    let existed = crate::fs::lookup(&path).is_ok();
    match open_path(p, &path, write, disposition)? {
        Ok(fd) => {
            if let Some(f) = file_of(p, fd2h(fd)) {
                let key = Arc::as_ptr(&f.node) as usize;
                let mut shares = FILE_SHARES.lock();
                let entries = shares.entry(key).or_default();
                if share_conflict(entries, access_bits, share_bits) {
                    drop(shares);
                    let _ = p.handles.lock().remove(fd);
                    return fail(p, ERROR_SHARING_VIOLATION, INVALID_HANDLE);
                }
                // Keep execute+read authorization alongside the share record so
                // duplicates retain it and closing the last fd removes it.
                let rx=access & 0x9000_0001!=0 && access & 0x3000_0020!=0;
                entries.push((p.pid, fd, access_bits | if rx {8}else{0}, share_bits));
            }
            sched::set_win_last_error(if existed && (disposition == 2 || disposition == 4) { ERROR_ALREADY_EXISTS } else { 0 });
            Ok(fd2h(fd))
        }
        Err(e) => {
            fail(p,e,INVALID_HANDLE)
        }
    }
}
pub(crate) fn file_of(p: &Process, h: u64) -> Option<Arc<crate::fs::OpenFile>> {
    let fd = h2fd(h)?; match p.handles.lock().get(fd, 0) { Ok(process::Handle { obj: Object::File(f), .. }) => Some(f), _ => None }
}
pub(crate) fn heap_alloc(p: &Process, size: u64, zero: bool) -> Result<u64, i64> {
    if size > 1 << 30 { return Ok(0); }
    let need = (size.max(1) + 15) & !15;
    let got = with(p, |s| {
        if let Some(i) = s.heap_free.iter().position(|&(_, n)| n >= need) { let (a, n) = s.heap_free.swap_remove(i); if n > need { s.heap_free.push((a + need, n - need)); } s.heap_live.insert(a, need); return Some((a, true)); }
        if s.heap_next + need > s.heap_end { return None; }
        let a = s.heap_next; s.heap_next += need; s.heap_live.insert(a, need); Some((a, false))
    });
    let (a, reused) = match got { Some(x) => x, None => {
        let chunk = hkos_kernel::linux_abi::align_up(need.max(1 << 20));
        let mut sp = p.space.lock(); let Some(at) = sp.find_free(chunk) else { return Ok(0) }; sp.add_vma(at, chunk, PROT_R | PROT_W)?; drop(sp);
        with(p, |s| { if s.heap_next < s.heap_end { let (n, e) = (s.heap_next, s.heap_end); s.heap_free.push((n, e - n)); } s.heap_next = at + need; s.heap_end = at + chunk; s.heap_live.insert(at, need); });
        (at, false)
    } };
    if zero && reused { let mut off = 0; while off < need { let n = (need - off).min(1 << 20); copy_out(p, a + off, &vec![0u8; n as usize])?; off += n; } }
    Ok(a)
}
pub(crate) fn heap_free(p: &Process, a: u64) -> bool { with(p, |s| match s.heap_live.remove(&a) { Some(n) => { s.heap_free.push((a, n)); true } None => false }) }
pub(crate) fn heap_realloc(p: &Process, old: u64, size: u64, zero: bool) -> Result<u64, i64> {
    if old == 0 { return heap_alloc(p, size, zero); }
    let Some(on) = with(p, |s| s.heap_live.get(&old).copied()) else { return Ok(0) };
    if size <= on && size > 0 { return Ok(old); }
    let n = heap_alloc(p, size, zero)?; if n == 0 { return Ok(0); }
    let mut off = 0; let keep = on.min(size); while off < keep { let c = (keep - off).min(1 << 20); let b = copy_in(p, old + off, c)?; copy_out(p, n + off, &b)?; off += c; }
    heap_free(p, old); Ok(n)
}
/// Copies bytes into a fresh heap block (NUL-terminated); used for strings the program keeps.
pub(crate) fn heap_bytes(p: &Process, b: &[u8]) -> Result<u64, i64> { let a = heap_alloc(p, b.len() as u64 + 2, false)?; if a == 0 { return Ok(0); } let mut v = b.to_vec(); v.extend_from_slice(&[0, 0]); copy_out(p, a, &v)?; Ok(a) }

// ---- Callbacks into the program -------------------------------------------------------------------

fn callback_stub(p: &Process) -> u64 { with(p, |s| s.tbase + (s.cap as u64 + 1) * 16) }
/// Runs the continuation's next callback (or finishes it). Returns the value for rax.
pub(crate) fn run(p: &Arc<Process>, f: &mut TrapFrame, mut c: Cont) -> Result<u64, i64> {
    loop {
        if matches!(&c.finish,Finish::Create(..)) && c.steps.len()==1 && c.last as u32==0 {
            c.last=u64::MAX;
            return finish(p,f,c);
        }
        if let Finish::Attach { pending_entry, .. } = &mut c.finish {
            if let Some(base) = pending_entry.take() {
                if c.last as u32 == 0 {
                    let path = with(p, |s| s.libraries.iter().find(|l| l.base == base).map(|l| l.path.clone()));
                    crate::kprintln!("HKOS_WIN_DLL_INIT_FAILED pid={} module={:?}", p.pid, path);
                    exit(p.clone(), 1114);
                }
            }
        }
        if matches!(&c.finish,Finish::EnumFonts(_)) && c.last as u32==0 {
            return finish(p,f,c);
        }
        if c.stop_nonzero && c.last as u32 != 0 {
            if matches!(c.finish, Finish::Exception { .. }) { return finish(p, f, c); }
            let v = c.last as u32 as u64; return finish(p, f, Cont { finish: Finish::Value(v), ..c });
        }
        let Some((proc, args)) = c.steps.pop_front() else { return finish(p, f, c) };
        if proc == 0 { continue; }
        // TLS callbacks return void. Only DllMain returns a BOOL.
        if let Finish::Attach { pending_entry, .. } = &mut c.finish {
            *pending_entry = with(p, |s| s.libraries.iter().find(|l| l.base == args[0] && l.entry == proc).map(|l| l.base));
        }
        let tid = sched::current_tid();
        if with(p, |s| s.conts.get(&tid).map_or(0, |v| v.len())) >= MAX_NEST { stop(p.clone(), "too many nested window or startup callbacks (recursion limit)") }
        let sp = (c.ret_rsp.checked_sub(0x80).ok_or(crate::syscall::EFAULT)? & !0xF).checked_sub(8).ok_or(crate::syscall::EFAULT)?;
        copy_out(p, sp, &callback_stub(p).to_le_bytes())?;
        if let Finish::Subclass { id, data, .. } = &c.finish {
            copy_out(p, sp+0x28, &id.to_le_bytes())?;
            copy_out(p, sp+0x30, &data.to_le_bytes())?;
        }
        f.rsp = sp; f.rip = proc; f.rcx = args[0]; f.rdx = args[1]; f.r8 = args[2]; f.r9 = args[3];
        with(p, |s| s.conts.entry(tid).or_default().push(c));
        return Ok(0);
    }
}
fn finish(p: &Arc<Process>, f: &mut TrapFrame, c: Cont) -> Result<u64, i64> {
    let v = match c.finish {
        Finish::Search(mut search) => match search.advance(c.last as i32) {
            Some(ptr) => ptr,
            None => return search.compare(p, f, c.ret_rsp),
        },
        Finish::Sort(mut sort) => {
            if sort.advance(p, c.last as i32)? {
                return sort.compare(p, f, c.ret_rsp);
            }
            0
        }
        Finish::CFilter { args,target,next } => match c.last as i32 {
            n if n < 0 => 0,
            // EXCEPTION_CONTINUE_SEARCH rejects only this scope. Keep the
            // original handler stack pointer across subsequent filter calls.
            0 => match scan_c_scopes(p,args,next,c.ret_rsp)? {
                ScopeAction::Return(v) => v,
                ScopeAction::Call(cont) => return run(p,f,cont),
            },
            _ => select_c_handler(p,args[2],target),
        },
        Finish::Dialog(h) => match crate::win_user::dialog::next(p,h) {
            Ok(value)=>value,
            Err(step)=>return run(p,f,Cont{ret_rsp:c.ret_rsp,steps:VecDeque::from([step]),finish:Finish::Dialog(h),last:0,stop_nonzero:false}),
        },
        Finish::ListText { hwnd,row,col,buffer,wide,result } => {
            let text = get64(p,buffer+48).and_then(|ptr| {
                if ptr==0 || ptr==u64::MAX {Ok(String::new())} else {cstr(p,ptr,wide)}
            });
            heap_free(p,buffer);
            if let Ok(value)=text {
                if value.is_empty(){crate::kprintln!("HKOS_LIST_EMPTY row={} col={} param={}",row,col,c.last);}
                with(p,|s| {
                    if let Some((cells,_,_))=s.gui.reports.get_mut(&hwnd).and_then(|r|r.rows.get_mut(row)) {
                        if cells.len()<=col {cells.resize(col+1,String::new());}
                        cells[col]=value;
                        if let Some(win)=s.gui.wins.get_mut(&hwnd){win.invalid=true;}
                    }
                });
            }
            result
        }
        Finish::EnumFonts(buf) => {heap_free(p,buf);c.last as u32 as u64}
        Finish::Subclass { .. } | Finish::Last => c.last, Finish::Value(v) => v,
        Finish::Create(h,cs) => {
            heap_free(p,cs);
            crate::win_user::create_done(p,h,c.last as i32 as i64 as u64)
        },
        Finish::Destroy(list) => { crate::win_user::destroy_done(p, &list); 1 }
        Finish::Exit(code) => exit(p.clone(), code),
        Finish::ExitThread(code) => { let _ = (p, f); sched::exit_current(code); }
        Finish::Attach { handle, .. } => { release_loader(p); sched::set_win_last_error(0); handle },
        Finish::Detach(base, size, exit_code) => {
            release_dll_tls(p,base);
            if p.space.lock().unmap(base, size)? { crate::arch::smp::shootdown(); }
            if let Some(code)=exit_code {
                let steps=worker_cleanup(p);
                if steps.is_empty() {sched::exit_current(code);}
                return run(p,f,Cont::new(f,steps,Finish::ExitThread(code)));
            }
            sched::set_win_last_error(0);
            1
        },
        Finish::Exception { code, buf, phase } => {
            let ptrs_ptr = if buf != 0 { buf + 0x580 } else { 0 };
            match phase {
                ExceptionPhase::Veh => {
                    if c.last as i32 == -1 {
                        let vch: Vec<u64> = with(p, |s| s.vch_handlers.iter().map(|&(_, addr)| addr).collect());
                        if !vch.is_empty() && ptrs_ptr != 0 {
                            let steps = vch.into_iter().map(|h| (h, [ptrs_ptr, 0, 0, 0])).collect();
                            return run(p, f, Cont { ret_rsp: c.ret_rsp, steps, finish: Finish::Exception { code, buf, phase: ExceptionPhase::Vch }, last: 0, stop_nonzero: false });
                        }
                        if buf != 0 { heap_free(p, buf); }
                        0
                    } else {
                        return search_exception_frames(p,f,c.ret_rsp,code,buf,0);
                    }
                }
                ExceptionPhase::Catch(target) => {
                    let ctx=copy_in(p,buf,0x100)?;
                    let (regs,_,flags)=context_read_regs(&ctx).ok_or(crate::syscall::EFAULT)?;
                    heap_free(p,buf);
                    apply_context_to_frame(f,&regs,target,flags);
                    return Ok(code as u64);
                }
                ExceptionPhase::Frame(depth) => match c.last as u32 {
                    1 => return search_exception_frames(p,f,c.ret_rsp,code,buf,depth),
                    0 if get32(p,buf+0x4e4)? & 1 == 0 => {
                        return finish(p,f,Cont { ret_rsp:c.ret_rsp, steps:VecDeque::new(),
                            finish:Finish::Exception { code,buf,phase:ExceptionPhase::Veh },
                            last:u64::MAX,stop_nonzero:false });
                    }
                    _ => stop(p.clone(),"invalid or unsupported frame handler disposition"),
                },
                ExceptionPhase::Unhandled => {
                    if c.last as i32 == -1 {
                        let vch: Vec<u64> = with(p, |s| s.vch_handlers.iter().map(|&(_, addr)| addr).collect());
                        if !vch.is_empty() && ptrs_ptr != 0 {
                            let steps = vch.into_iter().map(|h| (h, [ptrs_ptr, 0, 0, 0])).collect();
                            return run(p, f, Cont { ret_rsp: c.ret_rsp, steps, finish: Finish::Exception { code, buf, phase: ExceptionPhase::Vch }, last: 0, stop_nonzero: false });
                        }
                        if buf != 0 { heap_free(p, buf); }
                        0
                    } else if c.last as i32 == 1 {
                        if buf != 0 { heap_free(p, buf); }
                        exit(p.clone(), code as i64)
                    } else {
                        if buf != 0 { heap_free(p, buf); }
                        stop(p.clone(), &format!("it raised Windows exception {:#x} (unhandled exception)", code))
                    }
                }
                ExceptionPhase::Vch => {
                    if buf != 0 { heap_free(p, buf); }
                    0
                }
            }
        }
        Finish::LookupFnEntry { out_image_base, base_addr } => {
            put64(p, out_image_base, if c.last != 0 { base_addr } else { 0 })?;
            c.last
        }
    };
    let ra = get64(p, c.ret_rsp)?; f.rip = ra; f.rsp = c.ret_rsp + 8; Ok(v)
}
pub(crate) fn exit(p: Arc<Process>, code: i64) -> ! { crate::win_user::gone(p.pid); release_process_shares(p.pid); crate::syscall::kill_siblings_and_exit(p, code) }
pub(crate) fn stop(p: Arc<Process>, why: &str) -> ! {
    crate::kprintln!("HKOS_WIN_STOPPED pid={} {}", p.pid, why);
    let _ = crate::linux::write_fd(&p, 2, format!("This Windows program was stopped: {}.\n", why).as_bytes());
    exit(p, 0xC000_0409u32 as i64)
}

// ---- Groups and dynamic binding ------------------------------------------------------------------

include!("windows_exports.rs");
fn resolve_apiset(d: &str) -> Option<&'static str> {
    crate::win32_modules::api_set_group(d)
}
pub(crate) fn group(dll: &str) -> Option<&'static str> {
    let lower = dll.rsplit(['\\', '/']).next().unwrap_or(dll).to_ascii_lowercase();
    let d = lower.trim_end_matches(".dll").trim_end_matches(".drv");
    Some(match d {
        "kernel32" | "kernelbase" | "ntdll" | "advapi32" | "bcrypt" | "ole32" | "combase" => "kernel32",
        "user32" | "shcore" | "api-ms-win-shcore-scaling-l1-1-0" | "api-ms-win-shcore-scaling-l1-1-1" => "user32",
        "gdi32" => "gdi32",
        "ws2_32" | "wsock32" => "ws2_32",
        "winmm" => "winmm",
        "xinput1_4" | "xinput1_3" | "xinput9_1_0" | "xinput" => "xinput",
        "opengl32" => "opengl32",
        "version" => "version",
        "dxgi" => "dxgi",
         "d3d9" => "d3d9",
        "d3d12" => "d3d12",
        "d3d11" | "d3d10" | "d3d10_1" | "d3dcompiler_47" | "d3dcompiler_43" => "d3d11",
        "iphlpapi" => "iphlpapi",
        "userenv" => "userenv",
        "psapi" => "psapi",
        "crypt32" | "wintrust" => "crypt32",
        "dbghelp" => "dbghelp",
        "secur32" => "secur32",
        "dnsapi" => "dnsapi",
        "dwmapi" => "dwmapi",
        "uxtheme" => "uxtheme",
        "winhttp" => "winhttp",
        "wininet" | "sensapi" => "wininet",
        "powrprof" => "powrprof",
        "hid" => "hid",
        "winspool" => "winspool",
        "setupapi" => "setupapi",
        "wtsapi32" => "wtsapi32",
        "msimg32" => "msimg32",
        "rpcrt4" => "rpcrt4",
        "avrt" => "avrt",
        "mscoree" => "mscoree",
        "comctl32" => "comctl32",
        "oleaut32" => "oleaut32",
        "shell32" => "shell32",
        "comdlg32" => "comdlg32",
        "gdiplus" => "gdiplus",
        "imm32" => "imm32",
        "shlwapi" => "shlwapi",
        "cabinet" => "cabinet",
        "msvcrt" | "ucrtbase" | "vcruntime140" | "vcruntime140_1" | "msvcp140" | "msvcp140_1" | "msvcp140_2" | "concrt140" | "msvcr100" | "msvcr110" | "msvcr120" | "msvcp100" | "msvcp110" | "msvcp120" => "msvcrt",
        _ => return resolve_apiset(d),
    })
}
pub(crate) fn implemented(group: &str, name: &str) -> bool {
    if (group == "msvcrt" && crate::win_crt::unsupported_export(name))
        || (group == "wininet" && unsupported_wininet_export(name))
        || (group == "ws2_32" && unsupported_ws2_export(name))
        || (group == "user32" && crate::win_user::unsupported_user32_export(name))
        || (group == "gdi32" && crate::win_user::unsupported_gdi_export(name))
        || (group == "kernel32" && unsupported_kernel32_export(name))
    {
        return false;
    }
    IMPLEMENTED.iter().any(|(g, n)| *g == group && *n == name)
}
// KernelBase shares the kernel32 dispatcher but has a distinct dynamic export surface.
const KERNELBASE_MODULE:u64=0x7FF1_0100_0000;
fn module_handle(dll: &str) -> Option<u64> {
    let leaf=dll.rsplit(['\\','/']).next()?.to_ascii_lowercase();
    let stem=leaf.strip_suffix(".dll").unwrap_or(&leaf);
    if stem=="kernelbase" || stem.starts_with("api-ms-win-core-synch-") {
        return Some(KERNELBASE_MODULE);
    }
    let g = group(dll)?; Some(match g { "rpcrt4" => 0x7FF1_0200_0000, "kernel32" => 0x7FF1_0000_0000, "user32" => 0x7FF2_0000_0000, "gdi32" => 0x7FF3_0000_0000, "ws2_32" => 0x7FF5_0000_0000, "winmm" => 0x7FF6_0000_0000, "xinput" => 0x7FF7_0000_0000, "opengl32" => 0x7FF8_0000_0000, "version" => 0x7FF9_0000_0000, "dxgi" => 0x7FFA_0000_0000, "d3d11" => 0x7FFB_0000_0000, "iphlpapi" => 0x7FFC_0000_0000, "userenv" => 0x7FFD_0000_0000, "psapi" => 0x7FFE_0000_0000, "crypt32" => 0x7FFF_0000_0000, "dbghelp" => 0x7FE0_0000_0000, "secur32" => 0x7FE1_0000_0000, "dnsapi" => 0x7FE2_0000_0000, "dwmapi" => 0x7FE3_0000_0000, "uxtheme" => 0x7FE4_0000_0000, "winhttp" => 0x7FE5_0000_0000, "wininet" => 0x7FE6_0000_0000, "powrprof" => 0x7FE7_0000_0000, "hid" => 0x7FE8_0000_0000, "winspool" => 0x7FE9_0000_0000, "setupapi" => 0x7FEA_0000_0000, "wtsapi32" => 0x7FEB_0000_0000, "msimg32" => 0x7FEC_0000_0000, "avrt" => 0x7FED_0000_0000, "mscoree" => 0x7FEE_0000_0000, "comctl32" => 0x7FEF_0000_0000, "oleaut32" => 0x7FC0_0000_0000, "shell32" => 0x7FC1_0000_0000, "comdlg32" => 0x7FC2_0000_0000, "gdiplus" => 0x7FC3_0000_0000, "imm32" => 0x7FC4_0000_0000, "shlwapi" => 0x7FC5_0000_0000, "cabinet" => 0x7FC6_0000_0000, "d3d9" => 0x7FC7_0000_0000, "d3d12" => 0x7FC8_0000_0000, "msvcrt" => 0x7FF4_0000_0000, _ => return None }) }
fn module_group(h: u64) -> Option<&'static str> { Some(match h { 0x7FF1_0200_0000 => "rpcrt4", KERNELBASE_MODULE | 0x7FF1_0000_0000 => "kernel32", 0x7FF2_0000_0000 => "user32", 0x7FF3_0000_0000 => "gdi32", 0x7FF4_0000_0000 => "msvcrt", 0x7FF5_0000_0000 => "ws2_32", 0x7FF6_0000_0000 => "winmm", 0x7FF7_0000_0000 => "xinput", 0x7FF8_0000_0000 => "opengl32", 0x7FF9_0000_0000 => "version", 0x7FFA_0000_0000 => "dxgi", 0x7FFB_0000_0000 => "d3d11", 0x7FFC_0000_0000 => "iphlpapi", 0x7FFD_0000_0000 => "userenv", 0x7FFE_0000_0000 => "psapi", 0x7FFF_0000_0000 => "crypt32", 0x7FE0_0000_0000 => "dbghelp", 0x7FE1_0000_0000 => "secur32", 0x7FE2_0000_0000 => "dnsapi", 0x7FE3_0000_0000 => "dwmapi", 0x7FE4_0000_0000 => "uxtheme", 0x7FE5_0000_0000 => "winhttp", 0x7FE6_0000_0000 => "wininet", 0x7FE7_0000_0000 => "powrprof", 0x7FE8_0000_0000 => "hid", 0x7FE9_0000_0000 => "winspool", 0x7FEA_0000_0000 => "setupapi", 0x7FEB_0000_0000 => "wtsapi32", 0x7FEC_0000_0000 => "msimg32", 0x7FED_0000_0000 => "avrt", 0x7FEE_0000_0000 => "mscoree", 0x7FEF_0000_0000 => "comctl32", 0x7FC0_0000_0000 => "oleaut32", 0x7FC1_0000_0000 => "shell32", 0x7FC2_0000_0000 => "comdlg32", 0x7FC3_0000_0000 => "gdiplus", 0x7FC4_0000_0000 => "imm32", 0x7FC5_0000_0000 => "shlwapi", 0x7FC6_0000_0000 => "cabinet", 0x7FC7_0000_0000 => "d3d9", 0x7FC8_0000_0000 => "d3d12", _ => return None }) }
fn dll_name(n: &str) -> String { let l = n.rsplit(['\\', '/']).next().unwrap_or(n).to_ascii_lowercase(); if l.contains('.') { l } else { format!("{}.dll", l) } }
// Resolve already loaded modules without loading or searching the working directory.
fn loaded_module(p: &Process, name: &str) -> Option<u64> {
    let qualified = name.contains(['/', '\\', ':']);
    if !qualified { if let Some(h) = module_handle(&dll_name(name)) { return Some(h); } }
    let path = if qualified { win_path(p, name) } else { String::new() };
    with(p, |s| {
        if (qualified && to_win(&path).eq_ignore_ascii_case(&s.module_path)) ||
            (!qualified && dll_name(name) == dll_name(&s.module_path)) { return Some(s.image_base); }
        let mut matches = s.libraries.iter().filter(|l| if qualified { l.path.eq_ignore_ascii_case(&path) } else { dll_name(&l.path) == dll_name(name) });
        let first = matches.next()?.base;
        if matches.next().is_some() { None } else { Some(first) }
    })
}
fn bind_dynamic(p: &Process, g: &str, name: &str) -> u64 {
    with(p, |s| {
        if g == "msvcrt" {
            if let Some(slot) = crt_data_slot(s.crt_data, name) { return slot; }
        }
        let dll = format!("{}.dll", g);
        if let Some(i) = s.imports.iter().position(|(d, n)| group(d) == Some(g) && n == name) { return s.tbase + i as u64 * 16; }
        if s.imports.len() >= s.cap { return 0; }
        s.imports.push((dll, String::from(name))); s.tbase + (s.imports.len() as u64 - 1) * 16
    })
}

// Forwarders may target built-in APIs or an already mapped library only.
fn builtin_export<'a>(g:&str,symbol:&'a Symbol) -> Option<&'a str> {
    let name = match symbol {
        Symbol::Name(name) => name.as_str(),
        Symbol::Ordinal(ord) => builtin_ordinal_name(g,*ord)?,
    };
    implemented(g,name).then_some(name)
}

fn forward_address(p: &Process, dll: &str, symbol: &Symbol) -> Option<u64> {
    if let Some(g)=group(dll) {
        let name = builtin_export(g,symbol)?;
        let addr=bind_dynamic(p,g,name); return (addr!=0).then_some(addr);
    }
    let h=loaded_module(p,dll)?;
    with(p,|s| s.libraries.iter().find(|l| l.base==h).and_then(|l| match symbol {
        Symbol::Name(n)=>l.exports.get(n).copied(), Symbol::Ordinal(o)=>l.ordinals.get(o).copied(),
    }))
}

// Resolve a forwarder through a sibling DLL if it is not already available.
fn forward_with_dependency(p: &Process, parent: &str, dll: &str, symbol: &Symbol, active: &mut Vec<String>, startup: bool) -> Option<u64> {
    if let Some(addr) = forward_address(p, dll, symbol) { return Some(addr); }
    if group(dll).is_some() || dll.is_empty() || dll == "." || dll == ".." || dll.contains(['/', '\\', ':', '\0']) { return None; }
    let name = if dll.to_ascii_lowercase().ends_with(".dll") { String::from(dll) } else { format!("{}.dll", dll) };
    let dir = parent.rsplit_once('/')?.0;
    let sibling = format!("{}/{}", dir, name);
    let h = load_library_inner(p, &sibling, active, startup).ok()?;
    with(p, |s| s.libraries.iter().find(|l| l.base == h).and_then(|l| match symbol {
        Symbol::Name(n) => l.exports.get(n).copied(), Symbol::Ordinal(o) => l.ordinals.get(o).copied(),
    }))
}

fn read_u16_guest(p: &Process, addr: u64) -> Option<u16> {
    let b = copy_in(p, addr, 2).ok()?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}
fn read_u32_guest(p: &Process, addr: u64) -> Option<u32> {
    let b = copy_in(p, addr, 4).ok()?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}
/// Resolve a procedure address, following PE32+ forwarded exports (`DLL.Symbol`) recursively.
fn resolve_proc_address(p: &Process, hmod: u64, sym: &Symbol, depth: usize) -> Result<Option<u64>, u32> {
    if depth >= 16 { return Ok(None); }
    if let Some(g) = module_group(hmod) {
        let Some(name) = builtin_export(g,sym) else { return Ok(None); };
        if g=="kernel32" && hmod!=KERNELBASE_MODULE &&
            matches!(name,"WaitOnAddress"|"WakeByAddressAll"|"WakeByAddressSingle") {
            return Ok(None);
        }
        let addr = bind_dynamic(p,g,name);
        return if addr == 0 { Err(ERROR_NOT_ENOUGH_MEMORY) } else { Ok(Some(addr)) };
    }
    if let Some(addr) = with(p, |s| s.libraries.iter().find(|l| l.base == hmod).and_then(|l| match sym {
        Symbol::Name(n) => l.exports.get(n).copied(),
        Symbol::Ordinal(o) => l.ordinals.get(o).copied(),
    })) {
        return Ok(Some(addr));
    }
    let Some(dos) = copy_in(p, hmod, 64).ok() else { return Ok(None); };
    if dos.len() < 64 || &dos[0..2] != b"MZ" { return Ok(None); }
    let e_lfanew = u32::from_le_bytes([dos[60], dos[61], dos[62], dos[63]]) as u64;
    let Some(pe_hdr) = hmod.checked_add(e_lfanew).and_then(|a| copy_in(p, a, 264).ok()) else { return Ok(None); };
    if pe_hdr.len() < 264 || &pe_hdr[0..4] != b"PE\0\0" || u16::from_le_bytes([pe_hdr[24], pe_hdr[25]]) != 0x20b {
        return Ok(None);
    }
    let num_dirs = u32::from_le_bytes(pe_hdr[24 + 108..24 + 112].try_into().unwrap_or([0; 4]));
    if num_dirs == 0 { return Ok(None); }
    let dir_rva = u32::from_le_bytes(pe_hdr[24 + 112..24 + 116].try_into().unwrap_or([0; 4]));
    let dir_size = u32::from_le_bytes(pe_hdr[24 + 116..24 + 120].try_into().unwrap_or([0; 4]));
    if dir_rva == 0 || dir_size < 40 { return Ok(None); }
    let Some(ed) = hmod.checked_add(dir_rva as u64).and_then(|a| copy_in(p, a, 40).ok()) else { return Ok(None); };
    if ed.len() < 40 { return Ok(None); }
    let u32_at = |o: usize| u32::from_le_bytes([ed[o], ed[o + 1], ed[o + 2], ed[o + 3]]);
    let ord_base = u32_at(16);
    let num_funcs = u32_at(20);
    let num_names = u32_at(24);
    let funcs_rva = u32_at(28);
    let names_rva = u32_at(32);
    let ords_rva = u32_at(36);
    if num_funcs > 65536 || num_names > 65536 { return Ok(None); }
    let func_idx = match sym {
        Symbol::Ordinal(o) => match (*o as u32).checked_sub(ord_base) { Some(i) => i, None => return Ok(None) },
        Symbol::Name(target_name) => {
            let mut found = None;
            for i in 0..num_names as u64 {
                let Some(nrva) = hmod.checked_add(names_rva as u64 + i * 4).and_then(|a| read_u32_guest(p, a)) else { break; };
                let Ok(nstr) = hmod.checked_add(nrva as u64).map(|a| cstr_a(p, a)).unwrap_or(Ok(String::new())) else { continue; };
                if &nstr == target_name {
                    found = hmod.checked_add(ords_rva as u64 + i * 2).and_then(|a| read_u16_guest(p, a)).map(|v| v as u32);
                    break;
                }
            }
            match found { Some(i) => i, None => return Ok(None) }
        }
    };
    if func_idx >= num_funcs { return Ok(None); }
    let Some(target_rva) = hmod.checked_add(funcs_rva as u64 + func_idx as u64 * 4).and_then(|a| read_u32_guest(p, a)) else {
        return Ok(None);
    };
    if target_rva == 0 { return Ok(None); }
    let dir_end = dir_rva.saturating_add(dir_size);
    if target_rva >= dir_rva && target_rva < dir_end {
        let max_len = ((dir_end - target_rva) as u64).min(512);
        let Some(raw) = hmod.checked_add(target_rva as u64).and_then(|a| copy_in(p, a, max_len).ok()) else {
            return Ok(None);
        };
        let len = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
        let Ok(fwd) = core::str::from_utf8(&raw[..len]) else { return Ok(None); };
        let Some((dll, sym_str)) = fwd.rsplit_once('.') else { return Ok(None); };
        if dll.is_empty() || sym_str.is_empty() || !dll.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')) {
            return Ok(None);
        }
        let next_sym = if let Some(n) = sym_str.strip_prefix('#') {
            let Ok(o) = n.parse::<u16>() else { return Ok(None); };
            Symbol::Ordinal(o)
        } else {
            Symbol::Name(String::from(sym_str))
        };
        let Some(target_mod) = loaded_module(p, dll) else { return Ok(None); };
        return resolve_proc_address(p, target_mod, &next_sym, depth + 1);
    }
    Ok(hmod.checked_add(target_rva as u64))
}

// Serialize runtime loads without holding a spinlock across filesystem, VM, or guest DllMain.
fn acquire_loader(p: &Process) {
    let tid = sched::current_tid();
    loop {
        let ok = with(p, |s| {
            if !s.loader_busy {
                s.loader_busy = true;
                s.loader_owner = Some((tid, 1));
                true
            } else if let Some((owner, depth)) = s.loader_owner.as_mut() {
                if *owner == tid {
                    *depth = depth.saturating_add(1);
                    true
                } else {
                    false
                }
            } else {
                false
            }
        });
        if ok { return; }
        sched::yield_now();
    }
}
fn release_loader(p: &Process) {
    with(p, |s| {
        if let Some((_, depth)) = s.loader_owner.as_mut() {
            if *depth > 1 {
                *depth -= 1;
                return;
            }
        }
        s.loader_busy = false;
        s.loader_owner = None;
    });
}
struct LoaderGuard<'a>(&'a Process);
impl Drop for LoaderGuard<'_> {
    fn drop(&mut self) { release_loader(self.0); }
}
fn load_library(p: &Arc<Process>, f: &mut TrapFrame, path: &str, as_datafile: bool) -> Result<u64,i64> {
    acquire_loader(p);
    let guard = LoaderGuard(p);
    let before = with(p, |s| s.libraries.len());
    let h = match load_library_inner(p, path, &mut Vec::new(), true) {
        Ok(h) => h,
        Err(e) => {
            // Never expose a partly initialized dependency graph to the caller.
            if with(p, |s| s.libraries.len()) != before { exit(p.clone(), 1114); }
            return Err(e);
        }
    };
    if with(p, |s| s.libraries[..before].iter_mut().find(|l| l.base == h).map(|l| l.ref_count = l.ref_count.saturating_add(1)).is_some()) {
        return Ok(h);
    }
    if as_datafile {
        with(p, |s| { for l in &mut s.libraries[before..] { l.as_datafile = true; } });
        return Ok(h);
    }
    let steps: VecDeque<_> = with(p, |s| {
        let mut q = VecDeque::new();
        for l in &s.libraries[before..] {
            for &cb in &l.tls_callbacks { q.push_back((cb, [l.base, 1, 0, 0])); }
            if l.entry != 0 { q.push_back((l.entry, [l.base, 1, 0, 0])); }
        }
        q
    });
    if steps.is_empty() { return Ok(h); }
    let c = Cont::new(f, steps, Finish::Attach { handle: h, pending_entry: None });
    // Keep the loader busy until the final callback returns.
    core::mem::forget(guard);
    match run(p, f, c) { Ok(v) => Ok(v), Err(_) => exit(p.clone(), 1114) }
}

// Prefer an exact name; otherwise accept one unambiguous ASCII case-insensitive
// sibling match. Never search PATH or the working directory.
fn library_path(p: &Process, path: &str) -> Result<String,i64> {
    if crate::fs::lookup(path).is_ok() { return Ok(String::from(path)); }
    let (parent, leaf) = path.rsplit_once('/').ok_or(ENOEXEC)?;
    let dir = if parent.is_empty() { "/" } else { parent };
    let entries = crate::fs::list_as(dir, p.uid, p.gid).map_err(|e| e.errno())?;
    let mut matches = entries.iter().filter(|(name, is_dir, _)| !*is_dir && name.eq_ignore_ascii_case(leaf));
    let (name, _, _) = matches.next().ok_or(-2i64)?;
    if matches.next().is_some() { return Err(ENOEXEC); }
    Ok(format!("{}/{}", parent, name))
}
fn load_library_inner(p: &Process, path: &str, active: &mut Vec<String>, startup: bool) -> Result<u64,i64> {
    let path = library_path(p, path)?;
    if active.len() >= 16 || active.iter().any(|v| v == &path) { return Err(ENOEXEC); }
    active.push(path.clone());
    let result = map_library(p, &path, active, startup);
    active.pop();
    result
}
fn release_dll_tls(p:&Process,base:u64){
    let mut space=p.space.lock();
    let Some((index,_,blocks))=with(p,|s|s.dll_tls.remove(&base)) else {return};
    let mut flush=false;
    for (teb,addr,len) in blocks {
        let _=space.copy_out(teb+0x200+8*index as u64,&[0;8]);
        flush |= space.unmap(addr,len).unwrap_or(false);
    }
    drop(space);
    if flush {crate::arch::smp::shootdown();}
}

fn map_dll_tls(space:&mut AddressSpace,teb:u64,index:u32,data:&[u8])->Result<(u64,u64),i64>{
    let len=hkos_kernel::linux_abi::align_up(data.len() as u64);
    let addr=space.find_free(len).ok_or(ENOMEM)?;
    space.add_vma(addr,len,PROT_R|PROT_W)?;
    if !space.copy_out(addr,data) || !space.copy_out(teb+0x200+8*index as u64,&addr.to_le_bytes()){
        let _=space.unmap(addr,len);
        return Err(ENOMEM);
    }
    Ok((addr,len))
}
fn map_library(p: &Process, path: &str, active: &mut Vec<String>, startup: bool) -> Result<u64,i64> {
    let path=String::from(path);
    if let Some(base)=with(p,|s| s.libraries.iter().find(|l| l.path==path).map(|l| l.base)) { return Ok(base); }
    crate::fs::access(&path,p.uid,p.gid,4).map_err(|_| -13i64)?;
    let bytes=crate::fs::read_all(&path).map_err(|e| e.errno())?;
    let managed = pe::directory(&bytes,14).filter(|dir| *dir != (0,0));
    let pe32 = matches!(pe::detect_bitness(&bytes),Ok(pe::PeBitness::Pe32));
    let img = match (managed.is_some(),pe32) {
        (true,true) => pe::parse_pe32(&bytes).or_else(|_|pe::parse_pe32_library(&bytes)),
        (true,false) => pe::parse_library(&bytes).or_else(|_|pe::parse(&bytes)),
        (false,_) => pe::parse_library(&bytes),
    }.map_err(|_| ENOEXEC)?;
    if !startup && img.entry_rva!=0 { return Err(ENOEXEC); }
    let mut mem=pe::try_layout(&bytes,&img).map_err(|_| ENOMEM)?;
    // CoreCLR loads ReadyToRun assemblies as PE images and owns managed
    // startup. Do not treat a mixed-mode entry point as native DllMain.
    if let Some((rva,size)) = managed {
        if rva == 0 || size < 72 { return Err(ENOEXEC); }
        let header = mem.get(rva as usize..rva as usize+72).ok_or(ENOEXEC)?;
        let field = |i:usize| u32::from_le_bytes(header[i..i+4].try_into().unwrap());
        let metadata = field(8) as usize;
        let length = field(12) as usize;
        if field(0) < 72 || field(0) > size || field(16) & 0x10 != 0 ||
            !mem.get(metadata..metadata+length).is_some_and(|m| m.starts_with(b"BSJB")) {
            return Err(ENOEXEC);
        }
        // A pure IL application may have an x86 mscoree bootstrap stub.
        // Map only data for the CLR. Never execute native callbacks or
        // expose native exports from this cross-bitness image.
        if field(16) & 1 != 0 && field(64) == 0 && field(68) == 0 {
            if field(16) & 0x20002 == 2 { return Err(ENOEXEC); }
            let size = img.size_of_image as u64;
            let mut sp = p.space.lock();
            let base = sp.find_free_aligned(size,65536).ok_or(ENOMEM)?;
            sp.add_vma(base,size,PROT_R)?;
            if sp.map_with_data(base,size,&mem,PROT_R).is_err() {
                let _ = sp.unmap(base,size);
                drop(sp);
                crate::arch::smp::shootdown();
                return Err(ENOMEM);
            }
            drop(sp);
            with(p,|s| s.libraries.push(Library {entry:0,base,size,path,
                exports:BTreeMap::new(),ordinals:BTreeMap::new(),tls_callbacks:Vec::new(),
                ref_count:1,pinned:false,as_datafile:false}));
            return Ok(base);
        }
        if pe32 || img.entry_rva != 0 { return Err(ENOEXEC); }
    }
    for im in &img.imports {
        let addr = if let Some(g) = group(&im.dll) {
            let name = match &im.symbol {
                Symbol::Name(n) => n.clone(),
                Symbol::Ordinal(o) => match builtin_ordinal_name(g, *o) {
                    Some(n) => String::from(n),
                    None => return Err(ENOEXEC),
                },
            };
            if g == "msvcrt" {
                if let Some(slot) = crt_data_slot(with(p, |s| s.crt_data), &name) {
                    slot
                } else {
                    // These are function imports, never data. Like executable imports,
                    // resolve their thunks now and fail explicitly if actually called.
                    if !implemented(g, &name) && !name.starts_with('?') && !matches!(name.as_str(),
                        "_seh_filter_dll"|"_wcserror_s"|"_invoke_watson"|
                        "setvbuf"|"_wfsopen"|"fputwc"|"_gmtime64_s"|"wcsftime"|
                        "_free_locale"|"_create_locale") {
                        crate::kprintln!("HKOS_WIN_IMPORT_DEFERRED pid={} {}!{}", p.pid, im.dll, name);
                    }
                    bind_dynamic(p, g, &name)
                }
            } else {
                if !implemented(g, &name) && !(g == "kernel32" && name == "InterlockedFlushSList") {
                    crate::kprintln!("HKOS_WIN_IMPORT_DEFERRED pid={} {}!{}", p.pid, im.dll, name);
                }
                bind_dynamic(p, g, &name)
            }
        } else {
            // Reject path-bearing import names and resolve siblings by explicit path.
            if im.dll.is_empty() || im.dll == "." || im.dll == ".." || im.dll.contains(['/', '\\', ':', '\0']) { return Err(ENOEXEC); }
            let parent = path.rsplit_once('/').map(|(d,_)| d).ok_or(ENOEXEC)?;
            let sibling = format!("{}/{}", parent, im.dll);
            // A nested plug-in may import the DLL already mapped by its host.
            // Keep explicit paths exact and reject ambiguous basename matches.
            let handle = match loaded_module(p, &sibling).or_else(|| loaded_module(p, &im.dll)) {
                Some(h) => h,
                None => load_library_inner(p, &sibling, active, startup)?,
            };
            with(p, |s| s.libraries.iter().find(|l| l.base == handle).and_then(|l| match &im.symbol {
                Symbol::Name(n) => l.exports.get(n).copied(),
                Symbol::Ordinal(o) => l.ordinals.get(o).copied(),
            })).ok_or(ENOEXEC)?
        };
        if addr == 0 { return Err(ENOMEM); }
        let o=im.iat_rva as usize; mem.get_mut(o..o.checked_add(8).ok_or(ENOEXEC)?).ok_or(ENOEXEC)?.copy_from_slice(&addr.to_le_bytes());
    }
    let dir=pe::directory(&bytes,0).unwrap_or((0,0));
    let mut exports=BTreeMap::new();
    let mut ordinals=BTreeMap::new();
    let mut forwarded_names=BTreeMap::new();
    let mut forwarded_ordinals=BTreeMap::new();
    // Keep only direct exports, bounded to 4096 entries.
    if dir != (0,0) {
    let d=dir.0 as usize;
    let rd=|o:usize| -> Option<u32> { Some(u32::from_le_bytes(mem.get(o..o.checked_add(4)?)?.try_into().ok()?)) };
    let n=rd(d+24).ok_or(ENOEXEC)?; let nt=rd(d+32).ok_or(ENOEXEC)? as usize;
    if dir.0==0 || dir.1<40 || n>4096 { return Err(ENOEXEC); }
    let first=rd(d+16).ok_or(ENOEXEC)?;
    let count=rd(d+20).ok_or(ENOEXEC)?;
    if count>4096 { return Err(ENOEXEC); }
    for i in 0..count {
        if let Some(o)=first.checked_add(i).and_then(|v| u16::try_from(v).ok()) {
            match pe::export_target(&mem,dir,&Symbol::Ordinal(o)) {
                Some(pe::ExportTarget::Direct(r))=>{ ordinals.insert(o,r as u64); },
                Some(pe::ExportTarget::Forward(d,s))=>{ if let Some(a)=forward_with_dependency(p,&path,&d,&s,active,startup) { forwarded_ordinals.insert(o,a); } }, None=>{},
            }
        }
    }
    for i in 0..n as usize {
        let o=rd(nt+i*4).ok_or(ENOEXEC)? as usize;
        let tail=mem.get(o..).ok_or(ENOEXEC)?; let len=tail.iter().take(512).position(|&x|x==0).ok_or(ENOEXEC)?;
        let name=String::from(core::str::from_utf8(&tail[..len]).map_err(|_| ENOEXEC)?);
        match pe::export_target(&mem,dir,&Symbol::Name(name.clone())) {
            Some(pe::ExportTarget::Direct(r))=>{ exports.insert(name,r as u64); },
            Some(pe::ExportTarget::Forward(d,s))=>{ if let Some(a)=forward_with_dependency(p,&path,&d,&s,active,startup) { forwarded_names.insert(name,a); } }, None=>{},
        }
    }
    }
    let size=img.size_of_image as u64;
    let mut sp=p.space.lock();
    let base=if img.relocs.is_empty() { img.image_base } else { sp.find_free(size).ok_or(ENOMEM)? };
    #[cfg(debug_assertions)]
    crate::kprintln!("HKOS_DLL_MAP pid={} path={} base={:#x} size={:#x}",p.pid,path,base,size);
    pe::relocate(&mut mem,&img,base);
    // TEB+0x200 has 32 pointers before the executable TLS data at +0x300.
    // Allocate a private copy of each DLL template before any callbacks run.
    let tls_index=with(p,|s|(1..32u32).find(|i|!s.dll_tls.values().any(|(slot,_,_)|slot==i))).ok_or(ENOMEM)?;
    let (tls_callbacks,start,end)=init_pe_tls(&bytes,&mut mem,base,size,tls_index);
    let mut template=None;
    if let Some((rva,n))=pe::directory(&bytes,9).filter(|(r,n)|*r!=0 && *n>=32) {
        let start_off=if start==0 && end==0 {0} else {start.checked_sub(base).ok_or(ENOEXEC)? as usize};
        let raw=end.checked_sub(start).ok_or(ENOEXEC)? as usize;
        let zero=if n>=36 {
            let at=rva as usize+32;
            u32::from_le_bytes(mem.get(at..at+4).ok_or(ENOEXEC)?.try_into().unwrap()) as usize
        } else {0};
        let total=raw.checked_add(zero).filter(|&v|v<=1<<20).ok_or(ENOEXEC)?;
        let mut data=alloc::vec![0u8;total.max(1)];
        data[..raw].copy_from_slice(mem.get(start_off..start_off.checked_add(raw).ok_or(ENOEXEC)?).ok_or(ENOEXEC)?);
        template=Some(Arc::new(data));
    }
    let (tbase, cap) = with(p, |s| (s.tbase, s.cap));
    with(p, |s| resolve_delay_imports_static(&bytes, &mut mem, base, tbase, cap, &mut s.imports));
    let mut mapped=Vec::new();
    let result=(|| -> Result<(),i64> {
        let hdr=hkos_kernel::linux_abi::align_up(img.size_of_headers as u64);
        if hdr as usize > mem.len() { return Err(ENOEXEC); }
        sp.add_vma(base,hdr,PROT_R)?; mapped.push((base,hdr));
        sp.map_with_data(base,hdr,&mem[..hdr as usize],PROT_R).map_err(|_| ENOMEM)?;
        for sec in &img.sections {
            let prot=prot_of(sec.flags)|PROT_R;
            if prot & PROT_W !=0 && prot & PROT_X !=0 { return Err(ENOEXEC); }
            let len=hkos_kernel::linux_abi::align_up(sec.vsize.max(sec.raw_size) as u64); if len==0 { continue; }
            let at=base.checked_add(sec.rva as u64).ok_or(ENOEXEC)?;
            sp.add_vma(at,len,prot)?; mapped.push((at,len));
            let start=sec.rva as usize; let end=(start+len as usize).min(mem.len());
            sp.map_with_data(at,len,&mem[start..end],prot).map_err(|_| ENOMEM)?;
        }
        if let Some(ref data)=template {
            let tebs=with(p,|s|core::iter::once(s.teb).chain(s.worker_tebs.values().copied()).collect::<Vec<_>>());
            let mut blocks=Vec::new();
            for teb in tebs {
                let allocation=map_dll_tls(&mut sp,teb,tls_index,data)?;
                blocks.push((teb,allocation.0,allocation.1));
                mapped.push(allocation);
            }
            with(p,|s|s.dll_tls.insert(base,(tls_index,data.clone(),blocks)));
        }
        Ok(())
    })();
    if let Err(e)=result { for (at,len) in mapped { let _=sp.unmap(at,len); } drop(sp); crate::arch::smp::shootdown(); return Err(e); }
    drop(sp);
    for value in exports.values_mut() { *value+=base; }
    for value in ordinals.values_mut() { *value+=base; }
    exports.extend(forwarded_names); ordinals.extend(forwarded_ordinals);
    with(p,|s| s.libraries.push(Library{entry: if img.entry_rva == 0 { 0 } else { base + img.entry_rva as u64 },base,size,path,exports,ordinals,tls_callbacks,ref_count: 1, pinned: false, as_datafile: false})); Ok(base)
}

// The initial user stack already contains the executable's return address.
// A private RX trampoline calls each dependency in mapping order, then tail
// jumps to the original entry with the original stack. No foreign ring-0 code.
fn prepare_startup_attach(p: &Process, f: &mut TrapFrame) -> Result<(), i64> {
    let (base, libs, exe_tls) = with(p, |s| {
        let libs = s.libraries.iter().map(|l| (l.base, l.entry, l.tls_callbacks.clone())).collect::<Vec<_>>();
        (s.image_base, libs, s.tls_callbacks.clone())
    });
    if exe_tls.is_empty() && libs.iter().all(|l| l.1 == 0 && l.2.is_empty()) { return Ok(()); }
    let mut code = Vec::new();
    // Windows x64: entry RSP is 8 mod 16; reserve shadow space and align.
    code.extend_from_slice(&[0x48,0x83,0xec,0x28]);
    // Per-DLL initialization in dependency order: TLS callbacks then DllMain(DLL_PROCESS_ATTACH).
    for (module, entry, cbs) in libs {
        for cb in cbs {
            code.extend_from_slice(&[0x48,0xb9]); code.extend_from_slice(&module.to_le_bytes());
            code.extend_from_slice(&[0xba,1,0,0,0,0x45,0x31,0xc0]); // rdx=1 (DLL_PROCESS_ATTACH), r8=0
            code.extend_from_slice(&[0x48,0xb8]); code.extend_from_slice(&cb.to_le_bytes());
            code.extend_from_slice(&[0xff,0xd0]); // call rax (void return)
        }
        if entry != 0 {
            code.extend_from_slice(&[0x48,0xb9]); code.extend_from_slice(&module.to_le_bytes());
            code.extend_from_slice(&[0xba,1,0,0,0,0x49,0xb8]); // attach, non-NULL for static load
            code.extend_from_slice(&base.to_le_bytes());
            code.extend_from_slice(&[0x48,0xb8]); code.extend_from_slice(&entry.to_le_bytes());
            code.extend_from_slice(&[0xff,0xd0,0x85,0xc0,0x75,19]); // call; skip failure if TRUE
            code.extend_from_slice(&[0xb9,0x5a,0x04,0,0,0x49,0x89,0xca,0xb8]);
            code.extend_from_slice(&((THUNK_MAGIC | EXIT_SLOT) as u32).to_le_bytes());
            code.extend_from_slice(&[0x0f,0x05,0x0f,0x0b,0x90,0x90]);
        }
    }
    // Main executable TLS callbacks run after all dependency DLLs are initialized.
    for (module, cb) in exe_tls {
        code.extend_from_slice(&[0x48,0xb9]); code.extend_from_slice(&module.to_le_bytes());
        code.extend_from_slice(&[0xba,1,0,0,0,0x45,0x31,0xc0]);
        code.extend_from_slice(&[0x48,0xb8]); code.extend_from_slice(&cb.to_le_bytes());
        code.extend_from_slice(&[0xff,0xd0]);
    }
    code.extend_from_slice(&[0x48,0x83,0xc4,0x28,0x48,0xb9]);
    code.extend_from_slice(&base.to_le_bytes());
    code.extend_from_slice(&[0x31,0xd2,0x45,0x31,0xc0,0x45,0x31,0xc9,0x48,0xb8]);
    code.extend_from_slice(&f.rip.to_le_bytes());
    code.extend_from_slice(&[0xff,0xe0]);
    let len = hkos_kernel::linux_abi::align_up(code.len() as u64);
    let mut sp = p.space.lock();
    let at = sp.find_free(len).ok_or(ENOMEM)?;
    sp.add_vma(at,len,PROT_R | PROT_X)?;
    sp.map_with_data(at,len,&code,PROT_R | PROT_X).map_err(|_| ENOMEM)?;
    f.rip = at;
    Ok(())
}

// Startup-only IAT patching: no user thread exists yet. Temporarily grant write
// access to non-executable IAT pages, then restore their original protection.
fn bind_startup_libraries(p: &Process, path: &str, img: &pe::Image) -> Result<(), i64> {
    let base = with(p, |s| s.image_base);
    for im in &img.imports {
        if group(&im.dll).is_some() { continue; }
        let parent = path.rsplit_once('/').map(|(d, _)| d).ok_or(ENOEXEC)?;
        if im.dll.is_empty() || im.dll == "." || im.dll == ".." || im.dll.contains(['/', '\\', ':', '\0']) { return Err(ENOEXEC); }
        let sibling = format!("{}/{}", parent, im.dll);
        let h = load_library_inner(p, &sibling, &mut Vec::new(), true)?;
        let addr = with(p, |s| s.libraries.iter().find(|l| l.base == h).and_then(|l| match &im.symbol {
            Symbol::Name(n) => l.exports.get(n).copied(),
            Symbol::Ordinal(o) => l.ordinals.get(o).copied(),
        })).ok_or(ENOEXEC)?;
        let rva = im.iat_rva as u64;
        let sec = img.sections.iter().find(|s| rva >= s.rva as u64 && rva + 8 <= s.rva as u64 + s.vsize.max(s.raw_size) as u64).ok_or(ENOEXEC)?;
        let prot = prot_of(sec.flags) | PROT_R;
        if prot & PROT_X != 0 { return Err(ENOEXEC); }
        let at = base.checked_add(rva).ok_or(ENOEXEC)?;
        let page = at & !4095;
        let len = if at & 4095 > 4088 { 8192 } else { 4096 };
        let mut sp = p.space.lock();
        if prot & PROT_W == 0 { sp.protect(page, len, prot | PROT_W)?; }
        let written = sp.copy_out(at, &addr.to_le_bytes());
        if prot & PROT_W == 0 { sp.protect(page, len, prot)?; }
        if !written { return Err(ENOEXEC); }
    }
    Ok(())
}

/// Return a pending detach only when the last reference is released.
fn dll_release_action(p:&Process,handle:u64)->Option<Option<(u64,u64,u64)>> {
    with(p, |s| {
                if s.image_base == handle { return Some(None); }
                let idx = s.libraries.iter().position(|l| l.base == handle)?;
                if s.libraries[idx].pinned { return Some(None); }
                s.libraries[idx].ref_count = s.libraries[idx].ref_count.saturating_sub(1);
                if s.libraries[idx].ref_count == 0 {
                    let lib = s.libraries.remove(idx);
                    let entry = if lib.as_datafile { 0 } else { lib.entry };
                    Some(Some((lib.base, lib.size, entry)))
                } else {
                    Some(None)
                }
            })
}

fn worker_cleanup(p:&Process)->VecDeque<(u64,[u64;4])> {
        let tid = sched::current_tid();
        let steps: VecDeque<(u64, [u64; 4])> = with(p, |s| {
            let mut q = VecDeque::new();
            for (cb, values) in s.fls.iter_mut().flatten() {
                if let Some(val) = values.remove(&tid) {
                    if *cb != 0 && val != 0 { q.push_back((*cb, [val, 0, 0, 0])); }
                }
            }
            q
        });
        steps
}

fn exit_worker(p:Arc<Process>,f:&mut TrapFrame,code:i64)->Result<u64,i64> {
    let steps=worker_cleanup(&p);
    if !steps.is_empty() {return run(&p,f,Cont::new(f,steps,Finish::ExitThread(code)));}
    drop(p);
    sched::exit_current(code)
}

/// One Win32 call from a thunk; the result goes back in rax.
pub fn dispatch(f: &mut TrapFrame, p: Arc<Process>) -> Result<u64, i64> {
    if f.rax & !0xFFFF != THUNK_MAGIC { return Err(-38); }
    let slot = f.rax & 0xFFFF;
    let a = [f.r10, f.rdx, f.r8, f.r9];
    if slot==EXIT_SLOT {
        // Run on the registered guest thread so modal input, credentials and lifetime
        // belong to the child. Never hold the process state lock across managed calls.
        let pending=with(&p,|s|s.managed_start.take().map(|start|(start,s.cwd.clone())));
        if let Some((start,cwd))=pending {
            crate::kprintln!("HKOS_WIN_CLR_START pid={} path={} entry={:#x}",p.pid,start.path,start.header.entry_point_token);
            let code=match execute_clr_pe(&start.image,&start.header,&start.args,Some(&p),&cwd){
                Ok((status,lines))=>{
                    for line in lines {
                        let mut out=line.into_bytes();
                        out.push(10);
                        let _=crate::linux::write_fd(&p,1,&out);
                    }
                    crate::kprintln!("HKOS_WIN_CLR_EXEC pid={} path={} entry={:#x} exit={}",p.pid,start.path,start.header.entry_point_token,status);
                    status
                }
                Err(_)=>{crate::kprintln!("HKOS_WIN_CLR_FAILED path={}",start.path);126}
            };
            drop(start);
            return crate::win_crt::exit_with_atexit(&p,f,code as u32 as i64)
        }
    }
    if slot == EXIT_SLOT { if with(&p, |s| s.worker_threads.contains_key(&sched::current_tid())) { drop(p); sched::exit_current(a[0] as u32 as i64); } return crate::win_crt::exit_with_atexit(&p, f, (a[0] & 0xffff_ffff) as i64); }
    if slot == CALLBACK_SLOT {
        let tid = sched::current_tid();
        let Some(mut c) = with(&p, |s| s.conts.get_mut(&tid).and_then(|v| v.pop())) else { stop(p, "returned from a callback that HKOS did not start") };
        c.last = a[0];
        let saved = c.ret_rsp;
        let resume = f.rip;
        let result = run(&p, f, c);
        // The callback trampoline ends at the syscall. Never resume in its INT3 padding.
        if f.rip == resume || result.is_err() {
            crate::kprintln!("HKOS_CALLBACK_FAIL saved={:#x} ra={:#x} rip={:#x} rsp={:#x} result={:?}",saved,get64(&p,saved).unwrap_or(0),f.rip,f.rsp,result);
            stop(p, "invalid Windows callback continuation");
        }
        return result;
    }
    let (dll,name) = {
        let state=p.windows.lock();
        let state=state.as_ref().ok_or(-3i64)?;
        state.imports.get(slot as usize).cloned().ok_or(-22i64)?
    };
    if matches!(name.as_str(), "_CxxThrowException"|"_purecall"|"terminate"|"abort"|"?terminate@@YAXXZ"|"?_Xlength_error@std@@YAXPEBD@Z") {
        crate::kprintln!("HKOS_WIN_CRT_FAILURE pid={} function={} caller={:#x}", p.pid, name, get64(&p,f.rsp).unwrap_or(0));
    }
    if dll == "__com" { return com_vtable_dispatch(&p, f, &name, a); }
    if group(&dll)==Some("kernel32") && matches!(name.as_str(),"ExitThread"|"FreeLibraryAndExitThread") {
        if name=="ExitThread" {return exit_worker(p,f,a[0] as u32 as i64);}
        let code=a[1] as u32 as i64;
        if let Some(Some((base,size,entry)))=dll_release_action(&p,a[0]) {
            let mut steps=VecDeque::new();
            if entry!=0 {steps.push_back((entry,[base,0,0,0]));}
            return run(&p,f,Cont::new(f,steps,Finish::Detach(base,size,Some(code))));
        }
        return exit_worker(p,f,code);
    }
    let r = match group(&dll) {
        Some("kernel32") => kernel32(&p, f, &name, a),
        Some("user32") => user32_extra(&p, f, &name, a).or_else(|| crate::win_user::user32(&p, f, &name, a)),
        Some("gdi32") => crate::win_user::gdi32(&p, f, &name, a),
        Some("msvcrt") => msvcrt_extra(&p, f, &name, a).or_else(|| crate::win_crt::msvcrt(&p, f, &name, a)),
        Some("ws2_32") => ws2_32(&p, f, &name, a),
        Some("winmm") => winmm(&p, f, &name, a),
        Some("xinput") => xinput(&p, f, &name, a),
        Some("opengl32") => opengl32(&p, f, &name, a),
        Some("version") => version(&p, f, &name, a),
        Some("dxgi") => dxgi(&p, f, &name, a),
        Some("d3d9") => d3d9(&p, f, &name, a),
        Some("d3d11") => d3d11(&p, f, &name, a),
        Some("d3d12") => d3d12(&p, f, &name, a),
        Some("iphlpapi") => iphlpapi(&p, f, &name, a),
        Some("userenv") => userenv(&p, f, &name, a),
        Some("psapi") => psapi(&p, f, &name, a),
        Some("crypt32") => crypt32(&p, f, &name, a),
        Some("dbghelp") => dbghelp(&p, f, &name, a),
        Some("secur32") => secur32(&p, f, &name, a),
        Some("dnsapi") => dnsapi(&p, f, &name, a),
        Some("dwmapi") => dwmapi(&p, f, &name, a),
        Some("uxtheme") => uxtheme(&p, f, &name, a),
        Some("winhttp") => winhttp(&p, f, &name, a),
        Some("wininet") => wininet(&p, f, &name, a),
        Some("powrprof") => powrprof(&p, f, &name, a),
        Some("hid") => hid(&p, f, &name, a),
        Some("winspool") => winspool(&p, f, &name, a),
        Some("setupapi") => setupapi(&p, f, &name, a),
        Some("wtsapi32") => wtsapi32(&p, f, &name, a),
        Some("msimg32") => msimg32(&p, f, &name, a),
        Some("rpcrt4") => rpcrt4(&p,&name,a),
        Some("avrt") => avrt(&p, f, &name, a),
        Some("mscoree") => mscoree(&p, f, &name, a),
        Some("comctl32") => comctl32(&p, f, &name, a),
        Some("oleaut32") => oleaut32(&p, f, &name, a),
        Some("shell32") => shell32(&p, f, &name, a),
        Some("comdlg32") => comdlg32(&p, f, &name, a),
        Some("gdiplus") => gdiplus(&p, f, &name, a),
        Some("imm32") => imm32(&p, f, &name, a),
        Some("shlwapi") => shlwapi(&p, f, &name, a),
        Some("cabinet") => cabinet(&p, f, &name, a),
        _ => None,
    };
    #[cfg(debug_assertions)]
    if matches!(name.as_str(),"VirtualProtect"|"VirtualAlloc"|"CreateFileMappingW"|"CreateFileMappingA"|"MapViewOfFile"|"MapViewOfFileEx"|"VirtualAllocExNuma"|"TlsAlloc") {
        if let Some(Ok(value))=&r {
            static VM_LOG_COUNT:core::sync::atomic::AtomicUsize=core::sync::atomic::AtomicUsize::new(0);
            if (if name=="TlsAlloc" {*value as u32==u32::MAX} else {*value==0}) && VM_LOG_COUNT.fetch_add(1,core::sync::atomic::Ordering::Relaxed)<64 {
                crate::kprintln!("HKOS_WIN_VM_RESULT pid={} api={} arg1={:#x} arg2={:#x} arg3={:#x} arg4={:#x} result={:#x} error={}",p.pid,name,a[0],a[1],a[2],a[3],value,sched::win_last_error());
            }
        }
    }

    match r { Some(r) => r, None => unimplemented(p, &dll, &name) }
}

fn find_matches(p: &Process, pat: String) -> Result<Vec<(String, u32, usize)>, u32> {
    let full = win_path(p, &pat); let (dir, mask) = match full.rfind('/') { Some(0) => (String::from("/"), String::from(&full[1..])), Some(i) => (String::from(&full[..i]), String::from(&full[i + 1..])), None => (String::from("/"), full.clone()) };
    let Ok(list) = crate::fs::list_as(&dir, p.uid, p.gid) else { return Err(ERROR_PATH_NOT_FOUND) };
    let mut all = vec![(String::from("."), true, 0usize), (String::from(".."), true, 0usize)]; all.extend(list);
    let hits: Vec<(String, u32, usize)> = all.into_iter().filter(|e| wildcard(&mask, &e.0)).map(|(name,is_dir,size)|{
        let path=format!("{}/{}",dir.trim_end_matches('/'),name);
        let attrs=if matches!(name.as_str(),"."|".."){0x10}else{
            crate::fs::lookup(&path).map_or(if is_dir{0x10}else{0x80},|node|file_attrs(&path,&node))
        };
        (name,attrs,size)
    }).collect();
    Ok(hits)
}

pub(crate) fn crt_find(p: &Process, op: &str, arg: u64, out: u64) -> Result<u64, u32> {
    if op == "_findclose" {
        return with(p, |s| s.finds.remove(&arg)).map(|_| 0).ok_or(22);
    }
    if out == 0 { return Err(22); }
    let write = |entry: &(String, u32, usize)| {
        // Win64 _wfinddata64_t. Directory listings lack timestamps, so use
        // the CRT unavailable value (-1) for all three time fields.
        let mut data = [0u8; 560];
        data[..4].copy_from_slice(&entry.1.to_le_bytes());
        data[8..32].fill(0xff);
        data[32..40].copy_from_slice(&(entry.2 as u64).to_le_bytes());
        for (i, unit) in entry.0.encode_utf16().enumerate() {
            if i >= 259 { return Err(34u32); }
            data[40+i*2..42+i*2].copy_from_slice(&unit.to_le_bytes());
        }
        copy_out(p, out, &data).map_err(|_| 14u32)
    };
    if op == "_wfindfirst64" {
        let pat = cstr_w(p, arg).map_err(|_| 22u32)?;
        if pat.is_empty() { return Err(22); }
        let hits = find_matches(p, pat).map_err(|_| 2u32)?;
        write(hits.first().ok_or(2u32)?)?;
        Ok(with(p, |s| {
            let h = s.next_find;
            s.next_find += 4;
            s.finds.insert(h, (hits, 1));
            h
        }))
    } else {
        let entry = with(p, |s| {
            let (entries, pos) = s.finds.get_mut(&arg).ok_or(22u32)?;
            let entry = entries.get(*pos).cloned().ok_or(2u32)?;
            *pos += 1;
            Ok::<_, u32>(entry)
        })?;
        write(&entry)?;
        Ok(0)
    }
}

fn find_data(p: &Process, ptr: u64, name: &str, attrs: u32, size: usize, wide: bool) -> Result<(), i64> {
    // WIN32_FIND_DATA: attrs@0, 3 FILETIMEs@4, sizeHigh@28, sizeLow@32, reserved 2x u32, cFileName[260]@44, cAlternate[14].
    let mut b = vec![0u8; if wide { 44 + 520 + 28 } else { 44 + 260 + 14 + 2 }];
    b[0..4].copy_from_slice(&attrs.to_le_bytes());
    b[28..32].copy_from_slice(&((size as u64 >> 32) as u32).to_le_bytes()); b[32..36].copy_from_slice(&(size as u32).to_le_bytes());
    if wide { for (i, u) in name.encode_utf16().take(259).enumerate() { b[44 + i * 2..46 + i * 2].copy_from_slice(&u.to_le_bytes()); } }
    else { for (i, c) in name.bytes().take(259).enumerate() { b[44 + i] = c; } }
    copy_out(p, ptr, &b)
}
fn wildcard(pat: &str, s: &str) -> bool {
    // Iterative Unicode char-based wildcard matching with case-folding: bounded stack usage.
    let p: Vec<char> = pat.chars().collect();
    let t: Vec<char> = s.chars().collect();
    let (mut i, mut j) = (0usize, 0usize);
    let mut star = None;
    let mut retry = 0usize;
    while j < t.len() {
        if i < p.len() && p[i] == '*' { star = Some(i); i += 1; retry = j; }
        else if i < p.len() && (p[i] == '?' || p[i].to_lowercase().eq(t[j].to_lowercase())) { i += 1; j += 1; }
        else if let Some(k) = star { retry += 1; j = retry; i = k + 1; }
        else { return false; }
    }
    while i < p.len() && p[i] == '*' { i += 1; }
    i == p.len()
}
fn unix_to_filetime(unix_secs: u64) -> u64 {
    unix_secs.saturating_add(11_644_473_600).saturating_mul(10_000_000)
}
fn file_attrs(path: &str, n: &crate::fs::Node) -> u32 {
    let mut attrs = if n.is_dir() { 0x10 } else { 0 };
    if n.readonly || (*n.mode.lock() & 0o222 == 0) { attrs |= 0x01; }
    let name = path.rsplit('/').next().unwrap_or("");
    let dos=n.dos_attrs.load(core::sync::atomic::Ordering::Relaxed);
    if dos!=0 {attrs|=dos & 0x2126;}
    else if name.starts_with('.') && name != "." && name != ".." {attrs|=0x02;}
    if attrs == 0 { attrs = 0x80; }
    attrs
}
fn medium_to_drive_type(m: hkos_kernel::drive_letters::MediumKind) -> u64 {
    use hkos_kernel::drive_letters::MediumKind;
    match m {
        MediumKind::Removable => 2,
        MediumKind::Fixed => 3,
        MediumKind::Network => 4,
        MediumKind::Optical => 5,
        MediumKind::Unknown => 0,
    }
}
fn systemtime(p: &Process, ptr: u64, unix: u64, ms: u64) -> Result<(), i64> {
    let (y, mo, d, h, mi, s) = hkos_kernel::civil_time::civil(unix);
    let wd = ((unix / 86400 + 4) % 7) as u16; // 1970-01-01 was a Thursday
    let v: [u16; 8] = [y, mo as u16, wd, d as u16, h as u16, mi as u16, s as u16, ms as u16];
    copy_out(p, ptr, &v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>())
}
fn now_ms() -> u64 { crate::drivers::rtc::unix_now().unwrap_or(0) * 1000 + crate::time::uptime_ms() % 1000 }
pub(crate) fn set_process_env(p:&Process,k:String,v:Option<String>)->bool {
    with(p, |s| {
                if let Some(i) = s.env.iter().position(|(n, _)| n.eq_ignore_ascii_case(&k)) {
                    if let Some(v) = v { s.env[i] = (k, v); } else { s.env.remove(i); }
                    true
                } else if let Some(v) = v {
                    if s.env.len() >= 4096 { false } else { s.env.push((k, v)); true }
                } else { false }
            })
}
fn env_get(p: &Process, k: &str) -> Option<String> { with(p, |s| s.env.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v.clone())) }
pub(crate) fn getenv(p: &Process, k: &str) -> Option<String> { env_get(p, k) }

/// Copy user memory in bounded chunks, preserving memmove semantics for overlapping ranges.
fn rtl_move(p: &Process, dst: u64, src: u64, len: u64) -> Result<(), i64> {
    let src_end = src.checked_add(len).ok_or(crate::syscall::EFAULT)?;
    dst.checked_add(len).ok_or(crate::syscall::EFAULT)?;
    let backwards = dst > src && dst < src_end;
    let mut done = 0u64;
    while done < len {
        let n = (len - done).min(65536);
        let off = if backwards { len - done - n } else { done };
        let data = copy_in(p, src + off, n)?;
        copy_out(p, dst + off, &data)?;
        done += n;
    }
    Ok(())
}
fn rtl_fill(p: &Process, dst: u64, len: u64, byte: u8) -> Result<(), i64> {
    dst.checked_add(len).ok_or(crate::syscall::EFAULT)?;
    let data = vec![byte; len.min(65536) as usize];
    let mut done = 0u64;
    while done < len { let n = (len - done).min(65536); copy_out(p, dst + done, &data[..n as usize])?; done += n; }
    Ok(())
}

fn fill_csprng_bytes(p: &Process, dst: u64, len: u64) -> Result<bool, i64> {
    dst.checked_add(len).ok_or(crate::syscall::EFAULT)?;
    let mut done = 0u64;
    while done < len {
        let n = (len - done).min(4096) as usize;
        let mut buf = vec![0u8; n];
        if crate::random::fill(&mut buf).is_err() {
            return Ok(false);
        }
        copy_out(p, dst + done, &buf)?;
        done += n as u64;
    }
    Ok(true)
}

fn fill_random_bytes(p: &Process, dst: u64, len: u64) -> Result<(), i64> {
    dst.checked_add(len).ok_or(crate::syscall::EFAULT)?;
    let mut done = 0u64;
    while done < len {
        let n = (len - done).min(4096) as usize;
        let mut buf = vec![0u8; n];
        let mut i = 0;
        while i < n {
            let r = crate::random::u64().to_le_bytes();
            let k = (n - i).min(8);
            buf[i..i + k].copy_from_slice(&r[..k]);
            i += k;
        }
        copy_out(p, dst + done, &buf)?;
        done += n as u64;
    }
    Ok(())
}

fn expand_env_string(p:&Process,src:&str) -> String {
    let mut out = String::new(); let mut rest = src;
    while let Some(i) = rest.find('%') { out.push_str(&rest[..i]); let r = &rest[i + 1..]; match r.find('%') { Some(j) => { let k = &r[..j]; match env_get(p, k) { Some(v) => out.push_str(&v), None => { out.push('%'); out.push_str(k); out.push('%'); } } rest = &r[j + 1..]; } None => { out.push('%'); rest = r; break; } } }
    out.push_str(rest);
    out
}

fn reg_utf16_sz(s: &str) -> Vec<u8> {
    let mut out: Vec<u8> = s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    out.extend_from_slice(&[0, 0]);
    out
}

const PROGRAMS_DIR:&str=r"C:\home\user\Programs";
fn default_registry() -> BTreeMap<String, RegKey> {
    let mut m = BTreeMap::new();
    let mut cv = BTreeMap::new();
    cv.insert("productname".into(), RegValue { ty: 1, data: reg_utf16_sz("HashKineticOS Windows Compatibility") });
    cv.insert("currentversion".into(), RegValue { ty: 1, data: reg_utf16_sz("6.3") });
    cv.insert("currentbuild".into(), RegValue { ty: 1, data: reg_utf16_sz("19045") });
    cv.insert("currentbuildnumber".into(), RegValue { ty: 1, data: reg_utf16_sz("19045") });
    cv.insert("currentmajorversionnumber".into(), RegValue { ty: 4, data: 10u32.to_le_bytes().to_vec() });
    cv.insert("currentminorversionnumber".into(), RegValue { ty: 4, data: 0u32.to_le_bytes().to_vec() });
    cv.insert("systemroot".into(), RegValue { ty: 1, data: reg_utf16_sz("C:\\Windows") });
    let mut paths=BTreeMap::new();
    for key in ["programfilesdir","programw6432dir"]{
        paths.insert(String::from(key),RegValue{ty:1,data:reg_utf16_sz(PROGRAMS_DIR)});
    }
    m.insert(r"hklm\software\microsoft\windows".into(),RegKey{values:BTreeMap::new()});
    m.insert(r"hklm\software\microsoft\windows\currentversion".into(),RegKey{values:paths});
    m.insert("hklm\\software\\microsoft\\windows nt\\currentversion".into(), RegKey { values: cv });
    m.insert("hklm\\software\\microsoft\\windows nt".into(), RegKey { values: BTreeMap::new() });
    m.insert("hklm\\software\\microsoft".into(), RegKey { values: BTreeMap::new() });
    m.insert("hklm\\software".into(), RegKey { values: BTreeMap::new() });
    m.insert("hklm\\software\\wow6432node".into(), RegKey { values: BTreeMap::new() });
    m.insert("hklm\\software\\dotnet".into(), RegKey { values: BTreeMap::new() });
    m.insert("hklm\\system\\currentcontrolset\\control\\session manager\\environment".into(), RegKey { values: BTreeMap::new() });
    m.insert("hkcu\\environment".into(), RegKey { values: BTreeMap::new() });
    m.insert("hkcu\\software".into(), RegKey { values: BTreeMap::new() });
    m.insert("hklm".into(), RegKey { values: BTreeMap::new() });
    m.insert("hkcu".into(), RegKey { values: BTreeMap::new() });
    m.insert("hkcr".into(), RegKey { values: BTreeMap::new() });
    m.insert("hku".into(), RegKey { values: BTreeMap::new() });
    m
}

fn reg_base_path(s: &State, hkey: u64) -> Option<String> {
    match hkey as u32 {
        0x8000_0000 => Some("hkcr".into()),
        0x8000_0001 => Some("hkcu".into()),
        0x8000_0002 => Some("hklm".into()),
        0x8000_0003 => Some("hku".into()),
        _ => s.reg_handles.get(&hkey).cloned(),
    }
}

fn reg_join(base: &str, sub: &str) -> String {
    let sub_clean = sub.trim_matches(['\\', '/']).replace('/', "\\").to_ascii_lowercase();
    if sub_clean.is_empty() { base.into() } else { format!("{}\\{}", base, sub_clean) }
}

const REG_HIVE_MAGIC: &[u8; 8] = b"HKRG\x01\x00\x00\x00";
const REG_HIVE_FILE: &str = "/home/.hkos/registry.hk";
const KEY_WOW64_64KEY: u32 = 0x0100;
const KEY_WOW64_32KEY: u32 = 0x0200;

fn reg_apply_wow64(full: String, sam: u32) -> String {
    if (sam & KEY_WOW64_32KEY) != 0 && (sam & KEY_WOW64_64KEY) == 0 {
        if let Some(rest) = full.strip_prefix("hklm\\software\\") {
            if !rest.is_empty() && rest != "wow6432node" && !rest.starts_with("wow6432node\\") {
                return format!("hklm\\software\\wow6432node\\{}", rest);
            }
        }
    }
    full
}

fn reg_serialize_hive(keys: &BTreeMap<String, RegKey>) -> Vec<u8> {
    let mut out = Vec::from(&REG_HIVE_MAGIC[..]);
    let mut count = 0u32;
    let count_pos = out.len();
    out.extend_from_slice(&0u32.to_le_bytes());
    for (kpath, key) in keys {
        if count >= 4096 { break; }
        let kb = kpath.as_bytes();
        out.extend_from_slice(&(kb.len() as u32).to_le_bytes());
        out.extend_from_slice(kb);
        out.extend_from_slice(&(key.values.len().min(1024) as u32).to_le_bytes());
        for (vname, val) in key.values.iter().take(1024) {
            let vb = vname.as_bytes();
            out.extend_from_slice(&(vb.len() as u32).to_le_bytes());
            out.extend_from_slice(vb);
            out.extend_from_slice(&val.ty.to_le_bytes());
            let dlen = val.data.len().min(65536);
            out.extend_from_slice(&(dlen as u32).to_le_bytes());
            out.extend_from_slice(&val.data[..dlen]);
        }
        count += 1;
    }
    out[count_pos..count_pos + 4].copy_from_slice(&count.to_le_bytes());
    out
}

fn reg_deserialize_hive(bytes: &[u8], out: &mut BTreeMap<String, RegKey>) -> bool {
    if bytes.len() < 12 || &bytes[..8] != REG_HIVE_MAGIC { return false; }
    let mut pos = 8usize;
    let rd32 = |p: &mut usize| -> Option<u32> {
        let s = bytes.get(*p..p.checked_add(4)?)?;
        *p += 4;
        Some(u32::from_le_bytes(s.try_into().ok()?))
    };
    let Some(kcount) = rd32(&mut pos) else { return false; };
    if kcount > 4096 { return false; }
    for _ in 0..kcount {
        let Some(klen) = rd32(&mut pos) else { return false; };
        let Some(kb) = bytes.get(pos..pos.checked_add(klen as usize).unwrap_or(usize::MAX)) else { return false; };
        pos += klen as usize;
        let Ok(kpath) = core::str::from_utf8(kb) else { return false; };
        let Some(vcount) = rd32(&mut pos) else { return false; };
        let mut cur = String::new();
        for part in kpath.split('\\') {
            if !cur.is_empty() { cur.push('\\'); }
            cur.push_str(part);
            out.entry(cur.clone()).or_insert_with(|| RegKey { values: BTreeMap::new() });
        }
        let Some(entry) = out.get_mut(kpath) else { return false; };
        if vcount > 1024 { return false; }
        for _ in 0..vcount {
            let Some(vlen) = rd32(&mut pos) else { return false; };
            let Some(vb) = bytes.get(pos..pos.checked_add(vlen as usize).unwrap_or(usize::MAX)) else { return false; };
            pos += vlen as usize;
            let Ok(vname) = core::str::from_utf8(vb) else { return false; };
            let Some(ty) = rd32(&mut pos) else { return false; };
            let Some(dlen) = rd32(&mut pos) else { return false; };
            if dlen > 65536 { return false; }
            let Some(db) = bytes.get(pos..pos.checked_add(dlen as usize).unwrap_or(usize::MAX)) else { return false; };
            pos += dlen as usize;
            entry.values.insert(String::from(vname), RegValue { ty, data: db.to_vec() });
        }
    }
    pos == bytes.len()
}

// Keep the registry read-modify-publish sequence serialized without holding
// a kernel spinlock across filesystem I/O.
static REG_BUSY: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
static REG_GENERATION: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);
struct RegistryGuard;
impl Drop for RegistryGuard {
    fn drop(&mut self) { REG_BUSY.store(false,core::sync::atomic::Ordering::Release); }
}
fn reg_begin(p:&Process) -> Result<RegistryGuard,u32> {
    use core::sync::atomic::Ordering;
    if REG_BUSY.compare_exchange(false,true,Ordering::Acquire,Ordering::Relaxed).is_err() {
        return Err(170); // ERROR_BUSY
    }
    let guard = RegistryGuard;
    let generation = REG_GENERATION.load(Ordering::Relaxed);
    if with(p,|s|s.reg_generation != generation) {
        let keys = match crate::fs::read_all(REG_HIVE_FILE) {
            Ok(bytes) => {
                let mut keys = BTreeMap::new();
                if !reg_deserialize_hive(&bytes,&mut keys) { return Err(1015); }
                keys
            }
            Err(crate::fs::FsError::NotFound) => default_registry(),
            Err(_) => return Err(1016),
        };
        with(p,|s| { s.reg_keys = keys; s.reg_generation = generation; });
    }
    Ok(guard)
}

fn reg_save_hive(p:&Process) -> Result<(),u32> {
    use crate::fs;
    // A failed commit forces the next operation to reload the old hive.
    let data = with(p,|s| {
        s.reg_generation = 0;
        if s.reg_keys.len()>4096 || s.reg_keys.values().any(|k|
            k.values.len()>1024 || k.values.values().any(|v|v.data.len()>65536)) {
            return Err(1019u32);
        }
        Ok(reg_serialize_hive(&s.reg_keys))
    })?;
    if fs::lookup("/home/.hkos").is_err() {
        fs::mkdir_as("/home/.hkos",0,0).map_err(|_|1016u32)?;
    }
    let tmp = format!("/home/.hkos/registry-{}-{}.tmp",p.pid,crate::time::uptime_ms());
    let file = fs::open_as(&tmp,fs::O_CREATE|fs::O_EXCL|fs::O_WRITE,0,0).map_err(|_|1016u32)?;
    let complete = matches!(file.write(&data),Ok(n) if n as usize == data.len());
    drop(file);
    if !complete || fs::rename_file_as(&tmp,REG_HIVE_FILE,0,0,false).is_err() {
        let _ = fs::remove_permanent_as(&tmp,0,0);
        return Err(1016);
    }
    let generation = REG_GENERATION.fetch_add(1,core::sync::atomic::Ordering::Relaxed)+1;
    with(p,|s|s.reg_generation=generation);
    Ok(())
}

fn parse_guid_str(s: &str) -> Option<[u8; 16]> {
    let inner = s.strip_prefix('{').and_then(|t| t.strip_suffix('}')).unwrap_or(s);
    let mut parts = inner.split('-');
    let p1 = parts.next()?; let p2 = parts.next()?; let p3 = parts.next()?;
    let p4 = parts.next()?; let p5 = parts.next()?;
    if parts.next().is_some() || p1.len() != 8 || p2.len() != 4 || p3.len() != 4 || p4.len() != 4 || p5.len() != 12 { return None; }
    let d1 = u32::from_str_radix(p1, 16).ok()?;
    let d2 = u16::from_str_radix(p2, 16).ok()?;
    let d3 = u16::from_str_radix(p3, 16).ok()?;
    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&d1.to_le_bytes());
    out[4..6].copy_from_slice(&d2.to_le_bytes());
    out[6..8].copy_from_slice(&d3.to_le_bytes());
    let tail = format!("{}{}", p4, p5);
    for i in 0..8 { out[8 + i] = u8::from_str_radix(&tail[i * 2..i * 2 + 2], 16).ok()?; }
    Some(out)
}

fn format_guid_str(g: &[u8]) -> String {
    let d1 = u32::from_le_bytes(g[0..4].try_into().unwrap());
    let d2 = u16::from_le_bytes(g[4..6].try_into().unwrap());
    let d3 = u16::from_le_bytes(g[6..8].try_into().unwrap());
    format!("{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        d1, d2, d3, g[8], g[9], g[10], g[11], g[12], g[13], g[14], g[15])
}

fn rtl_pc_to_module(p: &Process, pc: u64) -> Option<(u64, u64)> {
    with(p, |s| {
        if pc >= s.image_base && pc < s.image_base.saturating_add(s.image_size) {
            return Some((s.image_base, s.image_size));
        }
        s.libraries.iter().find(|l| pc >= l.base && pc < l.base.saturating_add(l.size)).map(|l| (l.base, l.size))
    })
}

fn vectored_add(list: &mut Vec<(u64, u64)>, next_id: &mut u64, first: bool, handler: u64) -> u64 {
    if handler == 0 { return 0; }
    let id = *next_id;
    *next_id = id.wrapping_add(1).max(1);
    if first { list.insert(0, (id, handler)); } else { list.push((id, handler)); }
    id
}

fn vectored_remove(list: &mut Vec<(u64, u64)>, handle: u64) -> bool {
    let before = list.len();
    list.retain(|(id, _)| *id != handle);
    list.len() != before
}

fn dyn_table_add(tables: &mut Vec<DynFunctionTable>, table_ptr: u64, entry_count: u32, base_addr: u64) -> bool {
    if table_ptr == 0 || entry_count == 0 || tables.len() >= 1024 { return false; }
    if let Some(existing) = tables.iter_mut().find(|t| t.table_ptr == table_ptr) {
        existing.entry_count = entry_count;
        existing.base_addr = base_addr;
    } else {
        tables.push(DynFunctionTable { table_ptr, entry_count, base_addr });
    }
    true
}

fn dyn_table_delete(tables: &mut Vec<DynFunctionTable>, callbacks: &mut Vec<DynFunctionCallback>, id_or_ptr: u64) -> bool {
    let tb = tables.len();
    tables.retain(|t| t.table_ptr != id_or_ptr);
    let cb = callbacks.len();
    callbacks.retain(|c| c.table_id != id_or_ptr);
    tables.len() != tb || callbacks.len() != cb
}

fn dyn_callback_install(
    callbacks: &mut Vec<DynFunctionCallback>,
    table_id: u64,
    base_addr: u64,
    length: u64,
    callback: u64,
    context: u64,
) -> bool {
    if callback == 0 || length == 0 || callbacks.len() >= 1024 { return false; }
    if let Some(existing) = callbacks.iter_mut().find(|c| c.table_id == table_id) {
        existing.base_addr = base_addr;
        existing.length = length;
        existing.callback = callback;
        existing.context = context;
    } else {
        callbacks.push(DynFunctionCallback { table_id, base_addr, length, callback, context });
    }
    true
}

/// Binary-search a raw `RUNTIME_FUNCTION` table slice (12 bytes per entry) for `pc`.
fn runtime_function_lookup_slice(entries: &[u8], base_addr: u64, table_ptr: u64, pc: u64) -> Option<u64> {
    if pc < base_addr { return None; }
    let rva = u32::try_from(pc - base_addr).ok()?;
    let count = entries.len() / 12;
    let (mut lo, mut hi) = (0usize, count);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let off = mid * 12;
        let begin = u32::from_le_bytes(entries[off..off + 4].try_into().ok()?);
        let end = u32::from_le_bytes(entries[off + 4..off + 8].try_into().ok()?);
        if rva < begin { hi = mid; }
        else if rva >= end { lo = mid + 1; }
        else { return table_ptr.checked_add(off as u64); }
    }
    None
}

/// Build a 0x4D0-byte x64 CONTEXT buffer from GP registers (`[rax..r15]`), `rip`, `rflags`, `cs`, `ss`.
fn build_captured_context(regs: &[u64; 16], rip: u64, rflags: u32, cs: u16, ss: u16) -> Vec<u8> {
    let mut ctx = vec![0u8; 0x4D0];
    // ContextFlags = CONTEXT_AMD64 (0x100000) | CONTEXT_CONTROL (0x1) | CONTEXT_INTEGER (0x2) | CONTEXT_SEGMENTS (0x8)
    ctx[0x30..0x34].copy_from_slice(&0x0010_000Bu32.to_le_bytes());
    ctx[0x34..0x38].copy_from_slice(&0x1F80u32.to_le_bytes()); // MxCsr
    ctx[0x38..0x3A].copy_from_slice(&cs.to_le_bytes());
    ctx[0x3A..0x3C].copy_from_slice(&ss.to_le_bytes());
    ctx[0x3C..0x3E].copy_from_slice(&ss.to_le_bytes());
    ctx[0x42..0x44].copy_from_slice(&ss.to_le_bytes());
    ctx[0x44..0x48].copy_from_slice(&rflags.to_le_bytes());
    for (i, val) in regs.iter().enumerate() {
        let off = 0x78 + i * 8;
        ctx[off..off + 8].copy_from_slice(&val.to_le_bytes());
    }
    ctx[0xF8..0x100].copy_from_slice(&rip.to_le_bytes());
    ctx[0x100..0x102].copy_from_slice(&0x027Fu16.to_le_bytes()); // XMM_SAVE_AREA32.ControlWord
    ctx[0x118..0x11C].copy_from_slice(&0x1F80u32.to_le_bytes()); // XMM_SAVE_AREA32.MxCsr
    ctx
}

/// Read GP registers (`[rax..r15]`), `rip`, and `eflags` from an x64 CONTEXT buffer.
fn context_read_regs(ctx: &[u8]) -> Option<([u64; 16], u64, u32)> {
    if ctx.len() < 0x100 { return None; }
    let mut regs = [0u64; 16];
    for (i, slot) in regs.iter_mut().enumerate() {
        let off = 0x78 + i * 8;
        *slot = u64::from_le_bytes(ctx[off..off + 8].try_into().ok()?);
    }
    let rip = u64::from_le_bytes(ctx[0xF8..0x100].try_into().ok()?);
    let eflags = u32::from_le_bytes(ctx[0x44..0x48].try_into().ok()?);
    Some((regs, rip, eflags))
}

fn apply_context_to_frame(f: &mut TrapFrame, regs: &[u64; 16], rip: u64, eflags: u32) {
    f.rax = regs[0];  f.rcx = regs[1];  f.rdx = regs[2];  f.rbx = regs[3];
    f.rsp = regs[4];  f.rbp = regs[5];  f.rsi = regs[6];  f.rdi = regs[7];
    f.r8  = regs[8];  f.r9  = regs[9];  f.r10 = regs[10]; f.r11 = regs[11];
    f.r12 = regs[12]; f.r13 = regs[13]; f.r14 = regs[14]; f.r15 = regs[15];
    f.rip = rip;
    if eflags != 0 {
        f.rflags = (f.rflags & !0xCD5) | (eflags as u64 & 0xCD5);
    }
}

/// Capture x64 CONTEXT (0x4D0 bytes) from the current TrapFrame and caller stack.
fn rtl_capture_context(p: &Process, f: &TrapFrame, ctx_ptr: u64) -> Result<(), i64> {
    if ctx_ptr == 0 { return Err(crate::syscall::EFAULT); }
    copy_out(p,ctx_ptr,&capture_caller(p,f)?)
}

fn capture_caller(p:&Process,f:&TrapFrame) -> Result<Vec<u8>,i64> {
    let caller_rip = get64(p, f.rsp)?;
    let caller_rsp = f.rsp.saturating_add(8);
    let regs = [
        0, f.r10, f.rdx, f.rbx, caller_rsp, f.rbp, f.rsi, f.rdi,
        f.r8, f.r9, f.r10, f.r11, f.r12, f.r13, f.r14, f.r15,
    ];
    Ok(build_captured_context(&regs, caller_rip, f.rflags as u32, f.cs as u16, f.ss as u16))
}

/// Restore x64 CONTEXT into the current TrapFrame so execution resumes at `ContextRecord->Rip`.
fn rtl_restore_context(p: &Process, f: &mut TrapFrame, ctx_ptr: u64, _exc_rec: u64) -> Result<u64, i64> {
    if ctx_ptr == 0 { return Err(crate::syscall::EFAULT); }
    let ctx = copy_in(p, ctx_ptr, 0x100)?;
    let (regs, rip, eflags) = context_read_regs(&ctx).ok_or(crate::syscall::EFAULT)?;
    apply_context_to_frame(f, &regs, rip, eflags);
    Ok(f.rax)
}

/// Binary-search PE32+ .pdata or dynamic RtlAddFunctionTable tables for `pc`.
fn rtl_lookup_function_entry(p: &Process, pc: u64) -> Result<(u64, u64), i64> {
    if let Some((base, size)) = rtl_pc_to_module(p, pc) {
        let rva = (pc - base) as u32;
        let e_lfanew = u32::from_le_bytes(copy_in(p, base + 0x3C, 4)?.try_into().unwrap_or([0; 4])) as u64;
        if e_lfanew + 0xA8 <= size {
            // PE32+ OptionalHeader starts at e_lfanew + 24; DataDirectory[3] (Exception) is at +112 + 3*8 = +136 => e_lfanew + 160 (0xA0).
            let dd = copy_in(p, base + e_lfanew + 0xA0, 8)?;
            let exc_rva = u32::from_le_bytes(dd[0..4].try_into().unwrap()) as u64;
            let exc_size = u32::from_le_bytes(dd[4..8].try_into().unwrap()) as u64;
            if exc_rva != 0 && exc_size >= 12 && exc_rva + exc_size <= size {
                let count = (exc_size / 12) as usize;
                let (mut lo, mut hi) = (0usize, count);
                while lo < hi {
                    let mid = lo + (hi - lo) / 2;
                    let entry_addr = base + exc_rva + (mid as u64) * 12;
                    let e = copy_in(p, entry_addr, 12)?;
                    let begin = u32::from_le_bytes(e[0..4].try_into().unwrap());
                    let end = u32::from_le_bytes(e[4..8].try_into().unwrap());
                    if rva < begin { hi = mid; }
                    else if rva >= end { lo = mid + 1; }
                    else { return Ok((base, entry_addr)); }
                }
            }
        }
        return Ok((base, 0));
    }
    let dyn_tables = with(p, |s| s.dyn_func_tables.clone());
    for tbl in dyn_tables {
        if pc < tbl.base_addr { continue; }
        let byte_len = (tbl.entry_count as u64).min(65536) * 12;
        if let Ok(raw) = copy_in(p, tbl.table_ptr, byte_len) {
            if let Some(entry_addr) = runtime_function_lookup_slice(&raw, tbl.base_addr, tbl.table_ptr, pc) {
                return Ok((tbl.base_addr, entry_addr));
            }
        }
    }
    Ok((0, 0))
}

fn rtl_lookup_function_entry_dispatch(p: &Arc<Process>, f: &mut TrapFrame, pc: u64, out_image_base: u64) -> Result<u64, i64> {
    let (base, entry) = rtl_lookup_function_entry(p, pc)?;
    if entry != 0 {
        put64(p, out_image_base, base)?;
        return Ok(entry);
    }
    let cb = with(p, |s| {
        s.dyn_func_callbacks.iter().find(|c| pc >= c.base_addr && pc < c.base_addr.saturating_add(c.length)).copied()
    });
    if let Some(c) = cb {
        let steps = VecDeque::from([(c.callback, [pc, c.context, 0, 0])]);
        return run(p, f, Cont::new(f, steps, Finish::LookupFnEntry { out_image_base, base_addr: c.base_addr }));
    }
    put64(p, out_image_base, 0)?;
    Ok(0)
}

fn ctx_reg_off(reg: u8) -> Option<usize> {
    Some(match reg & 0xF {
        0 => 0x78, 1 => 0x80, 2 => 0x88, 3 => 0x90, 4 => 0x98, 5 => 0xA0, 6 => 0xA8, 7 => 0xB0,
        8 => 0xB8, 9 => 0xC0, 10 => 0xC8, 11 => 0xD0, 12 => 0xD8, 13 => 0xE0, 14 => 0xE8, 15 => 0xF0,
        _ => return None,
    })
}

/// Decode the remaining v1 epilogue before touching the supplied context.
/// A body instruction that merely looks like stack cleanup must fall back
/// to the unwind codes unless the entire suffix ends in a legal transfer.
struct Epilogue {
    rsp: u64,
    pops: [u8; 16],
    count: usize,
    cleanup: u64,
}

fn decode_epilogue(code: &[u8], pc:u64, begin:u64, end:u64, frame:u8, ctx:&[u8]) -> Option<Epilogue> {
    let reg = |n| {
        let at = ctx_reg_off(n)?;
        Some(u64::from_le_bytes(ctx.get(at..at+8)?.try_into().ok()?))
    };
    let mut plan = Epilogue { rsp:reg(4)?, pops:[0;16], count:0, cleanup:0 };
    let mut i = 0;
    match code {
        [0x48,0x83,0xc4,n,..] if *n < 128 => {
            plan.rsp = plan.rsp.checked_add(*n as u64)?;
            i = 4;
        }
        [0x48,0x81,0xc4,a,b,c,d,..] if *d < 128 => {
            plan.rsp = plan.rsp.checked_add(u32::from_le_bytes([*a,*b,*c,*d]) as u64)?;
            i = 7;
        }
        [rex @ (0x48 | 0x49),0x8d,m,..] if frame != 0 && m & 0x38 == 0x20 => {
            i = 3;
            let mut base = m & 7;
            if base == 4 {
                let sib = *code.get(i)?;
                if sib & 0x38 != 0x20 { return None; }
                base = sib & 7;
                i += 1;
            }
            if base + (rex & 1)*8 != frame { return None; }
            let delta = match m >> 6 {
                1 => { i += 1; *code.get(i-1)? as i8 as i64 }
                2 => { i += 4; i32::from_le_bytes(code.get(i-4..i)?.try_into().ok()?) as i64 }
                _ => return None,
            };
            plan.rsp = reg(frame)?.checked_add_signed(delta)?;
        }
        _ => {}
    }
    loop {
        let (r,size) = match code.get(i..)? {
            [0xc3,..] | [0xf3,0xc3,..] => return Some(plan),
            [0xc2,a,b,..] => {
                plan.cleanup = u16::from_le_bytes([*a,*b]) as u64;
                return Some(plan);
            }
            [0xeb,..] | [0xe9,..] => {
                let (len,disp) = if code[i] == 0xeb { (2,*code.get(i+1)? as i8 as i64) }
                    else { (5,i32::from_le_bytes(code.get(i+1..i+5)?.try_into().ok()?) as i64) };
                let target = pc.checked_add((i+len) as u64)?.checked_add_signed(disp)?;
                return (!(begin..end).contains(&target)).then_some(plan);
            }
            [op @ 0x58..=0x5f,..] => (op & 7,1),
            [rex @ 0x40..=0x4f,op @ 0x58..=0x5f,..] => ((op & 7)+(rex & 1)*8,2),
            _ => return None,
        };
        if !matches!(r,3|5|6|7|12..=15) { return None; }
        *plan.pops.get_mut(plan.count)? = r;
        plan.count += 1;
        i += size;
    }
}

/// Real x64 UNWIND_INFO walker for RtlVirtualUnwind / RtlUnwindEx.
fn rtl_virtual_unwind_inner(p: &Process, handler_type: u64, image_base: u64, control_pc: u64, fn_entry: u64, ctx: &mut [u8], pointers: u64) -> Result<(u64, u64, u64), i64> {
    if fn_entry == 0 || ctx.len() < 0x300 { return Err(crate::syscall::EFAULT); }
    let read_reg = |c: &[u8], off: usize| u64::from_le_bytes(c[off..off + 8].try_into().unwrap());
    let write_reg = |c: &mut [u8], off: usize, v: u64| c[off..off + 8].copy_from_slice(&v.to_le_bytes());

    let mut saved = [0u64;32];
    let mut cur_entry = fn_entry;
    let mut est_frame = read_reg(ctx, 0x98);
    let mut mach_frame = false;
    let mut cleanup = 0;
    let mut top_flags = 0u8;
    let mut top_trailer = 0u64;

    for chain_depth in 0..16 {
        let rf = copy_in(p, cur_entry, 12)?;
        let begin_rva = u32::from_le_bytes(rf[0..4].try_into().unwrap());
        let unwind_rva = u32::from_le_bytes(rf[8..12].try_into().unwrap()) as u64;
        let ui_addr = image_base.checked_add(unwind_rva).ok_or(crate::syscall::EFAULT)?;
        let hdr = copy_in(p, ui_addr, 4)?;
        let flags = hdr[0] >> 3;
        let count_of_codes = hdr[2] as usize;
        let frame_reg = hdr[3] & 0xF;
        let frame_off = ((hdr[3] >> 4) as u64) * 16;
        let prolog_off = control_pc.saturating_sub(image_base.checked_add(begin_rva as u64).ok_or(crate::syscall::EFAULT)?);

        let mut rsp = read_reg(ctx, 0x98);
        let frame_base = if frame_reg != 0 {
            if let Some(off) = ctx_reg_off(frame_reg) { read_reg(ctx, off).saturating_sub(frame_off) } else { rsp }
        } else { rsp };
        if chain_depth == 0 { est_frame = frame_base; }
        if chain_depth == 0 && hdr[0] & 7 == 1 && prolog_off >= hdr[1] as u64 {
            let begin = image_base.checked_add(begin_rva as u64).ok_or(crate::syscall::EFAULT)?;
            let end_rva = u32::from_le_bytes(rf[4..8].try_into().unwrap());
            let end = image_base.checked_add(end_rva as u64).ok_or(crate::syscall::EFAULT)?;
            if (begin..end).contains(&control_pc) {
                let code = copy_in(p,control_pc,(end-control_pc).min(48))?;
                if let Some(plan) = decode_epilogue(&code,control_pc,begin,end,frame_reg,ctx) {
                    rsp = plan.rsp;
                    for &r in &plan.pops[..plan.count] {
                        write_reg(ctx,ctx_reg_off(r).unwrap(),get64(p,rsp)?);
                        saved[16+r as usize] = rsp;
                        rsp = rsp.checked_add(8).ok_or(crate::syscall::EFAULT)?;
                    }
                    cleanup = plan.cleanup;
                    write_reg(ctx,0x98,rsp);
                    break;
                }
            }
        }

        let codes_bytes = copy_in(p, ui_addr + 4, (count_of_codes * 2) as u64)?;
        let mut i = 0usize;
        while i < count_of_codes {
            let code_off = codes_bytes[i * 2] as u64;
            let op = codes_bytes[i * 2 + 1] & 0xF;
            let info = codes_bytes[i * 2 + 1] >> 4;
            let active = chain_depth > 0 || prolog_off >= code_off;
            let slots = match (op,info) {
                (1,0) | (4,_) | (8,_) => 2,
                (1,1) | (5,_) | (9,_) => 3,
                (1,_) => return Err(crate::syscall::EINVAL),
                _ => 1,
            };
            if i + slots > count_of_codes { return Err(crate::syscall::EINVAL); }
            match op {
                0 => { // UWOP_PUSH_NONVOL
                    if active {
                        let v = get64(p, rsp)?;
                        saved[16+info as usize] = rsp;
                        if let Some(off) = ctx_reg_off(info) { write_reg(ctx, off, v); }
                        rsp = rsp.saturating_add(8);
                    }
                    i += 1;
                }
                1 => { // UWOP_ALLOC_LARGE
                    let alloc = if info == 0 {
                        let s = if i + 1 < count_of_codes { u16::from_le_bytes([codes_bytes[(i + 1) * 2], codes_bytes[(i + 1) * 2 + 1]]) as u64 * 8 } else { 0 };
                        i += 2; s
                    } else {
                        let s = if i + 2 < count_of_codes { u32::from_le_bytes([codes_bytes[(i + 1) * 2], codes_bytes[(i + 1) * 2 + 1], codes_bytes[(i + 2) * 2], codes_bytes[(i + 2) * 2 + 1]]) as u64 } else { 0 };
                        i += 3; s
                    };
                    if active { rsp = rsp.saturating_add(alloc); }
                }
                2 => { // UWOP_ALLOC_SMALL
                    if active { rsp = rsp.saturating_add((info as u64) * 8 + 8); }
                    i += 1;
                }
                3 => { // UWOP_SET_FPREG
                    if active && frame_reg != 0 {
                        if let Some(off) = ctx_reg_off(frame_reg) { rsp = read_reg(ctx, off).saturating_sub(frame_off); }
                    }
                    i += 1;
                }
                4 | 5 | 8 | 9 => {
                    // Near offsets count register-sized slots. Far offsets count bytes.
                    if active {
                        let vector = op >= 8;
                        let start = (i+1)*2;
                        let offset = if slots == 2 {
                            u16::from_le_bytes(codes_bytes[start..start+2].try_into().unwrap()) as u64
                                * if vector {16} else {8}
                        } else {
                            u32::from_le_bytes(codes_bytes[start..start+4].try_into().unwrap()) as u64
                        };
                        let addr = frame_base.checked_add(offset).ok_or(crate::syscall::EFAULT)?;
                        if vector {
                            let at = 0x1a0 + info as usize * 16;
                            ctx[at..at+16].copy_from_slice(&copy_in(p,addr,16)?);
                            saved[info as usize] = addr;
                        } else {
                            write_reg(ctx,ctx_reg_off(info).unwrap(),get64(p,addr)?);
                            saved[16+info as usize] = addr;
                        }
                    }
                    i += slots;
                }
                10 => { // UWOP_PUSH_MACHFRAME
                    if active {
                        if info != 0 { rsp = rsp.saturating_add(8); }
                        let rip = get64(p, rsp)?;
                        let new_rsp = get64(p, rsp.saturating_add(24))?;
                        write_reg(ctx, 0xF8, rip);
                        rsp = new_rsp;
                        mach_frame = true;
                    }
                    i += 1;
                }
                _ => { i += 1; }
            }
        }
        write_reg(ctx, 0x98, rsp);

        let aligned_codes = (count_of_codes + 1) & !1;
        let trailer_addr = ui_addr + 4 + (aligned_codes as u64) * 2;
        if flags & 4 == 0 && control_pc >= image_base.saturating_add(begin_rva as u64) && (chain_depth > 0 || prolog_off >= hdr[1] as u64) {
            top_flags = flags;
            top_trailer = trailer_addr;
        }
        if flags & 0x4 != 0 { // UNW_FLAG_CHAININFO
            if chain_depth == 15 { return Err(crate::syscall::EINVAL); }
            cur_entry = trailer_addr;
            continue;
        }
        break;
    }

    if !mach_frame {
        let rsp = read_reg(ctx, 0x98);
        let ret_rip = get64(p, rsp)?;
        write_reg(ctx, 0xF8, ret_rip);
        write_reg(ctx, 0x98, rsp.checked_add(8+cleanup).ok_or(crate::syscall::EFAULT)?);
    }
    if pointers != 0 {
        // KNONVOLATILE_CONTEXT_POINTERS contains 16 XMM then 16 integer pointers.
        for (index,addr) in saved.iter().enumerate() {
            if *addr != 0 {
                put64(p,pointers.checked_add(index as u64*8).ok_or(crate::syscall::EFAULT)?,*addr)?;
            }
        }
    }

    if handler_type != 0 && (top_flags as u64 & handler_type & 0x3) != 0 { // UNW_FLAG_EHANDLER (1) | UNW_FLAG_UHANDLER (2)
        let h_rva = u32::from_le_bytes(copy_in(p, top_trailer, 4)?.try_into().unwrap_or([0; 4])) as u64;
        let handler = if h_rva != 0 { image_base.saturating_add(h_rva) } else { 0 };
        Ok((handler, top_trailer + 4, est_frame))
    } else {
        Ok((0, 0, est_frame))
    }
}

fn rtl_virtual_unwind(p: &Process, handler_type: u64, image_base: u64, control_pc: u64, fn_entry: u64, ctx_ptr: u64, handler_data_out: u64, est_frame_out: u64, pointers:u64) -> Result<u64, i64> {
    let mut ctx = copy_in(p,ctx_ptr,0x300)?;
    let (handler, handler_data, est_frame) = rtl_virtual_unwind_inner(p, handler_type, image_base, control_pc, fn_entry, &mut ctx, pointers)?;
    copy_out(p,ctx_ptr,&ctx)?;
    put64(p, est_frame_out, est_frame)?;
    put64(p, handler_data_out, handler_data)?;
    Ok(handler)
}

/// Unwind frames from the current trap frame to `target_frame` and resume at `target_ip` with `ret_val`.
fn rtl_unwind_ex(p: &Process, f: &mut TrapFrame, target_frame: u64, target_ip: u64, ret_val: u64, ctx_ptr: u64) -> Result<u64, i64> {
    use crate::syscall::{EINVAL,EFAULT};
    if target_frame == 0 || target_ip == 0 { return Err(crate::syscall::ENOSYS); }
    if !crate::mm::is_user_range(target_ip,1) || !crate::mm::is_user_range(target_frame,8) {
        return Err(EFAULT);
    }
    // Keep intermediate contexts private. Resume inside the target frame,
    // before applying its unwind codes, never in the target's caller.
    let mut ctx = capture_caller(p,f)?;
    for _ in 0..256 {
        let (mut regs,pc,flags) = context_read_regs(&ctx).ok_or(EFAULT)?;
        let rsp = regs[4];
        if pc == 0 || rsp > target_frame { return Err(EINVAL); }
        let mut next = ctx.clone();
        let (base,entry) = rtl_lookup_function_entry(p,pc)?;
        let (handler,_,est) = if entry != 0 {
            rtl_virtual_unwind_inner(p,2,base,pc,entry,&mut next,0)?
        } else {
            next[0xf8..0x100].copy_from_slice(&get64(p,rsp)?.to_le_bytes());
            next[0x98..0xa0].copy_from_slice(&rsp.checked_add(8).ok_or(EFAULT)?.to_le_bytes());
            (0,0,rsp)
        };
        // Never skip a language-specific cleanup handler.
        if handler != 0 { return Err(crate::syscall::ENOSYS); }
        if est == target_frame {
            regs[0] = ret_val;
            ctx[0x78..0x80].copy_from_slice(&ret_val.to_le_bytes());
            ctx[0xf8..0x100].copy_from_slice(&target_ip.to_le_bytes());
            if ctx_ptr != 0 { copy_out(p,ctx_ptr,&ctx)?; }
            apply_context_to_frame(f,&regs,target_ip,flags);
            return Ok(ret_val);
        }
        if est > target_frame || context_read_regs(&next).ok_or(EFAULT)?.0[4] <= rsp {
            return Err(EINVAL);
        }
        ctx = next;
    }
    Err(EINVAL)
}

const ERROR_IO_DEVICE: u32 = 1117;
const STATUS_IO_DEVICE_ERROR: u32 = 0xc0000185;

pub(crate) fn errno_to_win32(e: i64) -> u32 {
    use crate::syscall::*;
    match e {
        EIO => ERROR_IO_DEVICE,
        EPERM | -13 | EISDIR => ERROR_ACCESS_DENIED,
        ENOENT => ERROR_FILE_NOT_FOUND,
        ENOTDIR => ERROR_PATH_NOT_FOUND,
        ENOSPC => ERROR_DISK_FULL,
        EPIPE => ERROR_BROKEN_PIPE,
        EBADF => ERROR_INVALID_HANDLE,
        EEXIST => ERROR_FILE_EXISTS,
        EINVAL => ERROR_INVALID_PARAMETER,
        ENOMEM => ERROR_NOT_ENOUGH_MEMORY,
        _ => ERROR_INVALID_HANDLE,
    }
}

pub(crate) fn pread_fd(p: &Process, fd: u64, off: u64, max: usize) -> Result<Vec<u8>, i64> {
    if off > i64::MAX as u64 { return Err(crate::syscall::EINVAL); }
    let h = p.handles.lock().get(fd, RIGHT_READ).map_err(|_| crate::syscall::EBADF)?;
    let Object::File(file) = h.obj else { return Err(-29); };
    let positional = crate::fs::OpenFile {
        node: file.node.clone(),
        pos: crate::sync::SpinLock::new(off as usize),
        writable: file.writable,
        path: file.path.clone(),
        caller_uid: file.caller_uid,
    };
    positional.read(max).map_err(|e| e.errno())
}

pub(crate) fn pwrite_fd(p: &Process, fd: u64, off: u64, data: &[u8]) -> Result<u64, i64> {
    if off > i64::MAX as u64 { return Err(crate::syscall::EINVAL); }
    let h = p.handles.lock().get(fd, RIGHT_WRITE).map_err(|_| crate::syscall::EBADF)?;
    let Object::File(file) = h.obj else { return Err(-29); };
    if !file.writable { return Err(crate::syscall::EPERM); }
    let positional = crate::fs::OpenFile {
        node: file.node.clone(),
        pos: crate::sync::SpinLock::new(off as usize),
        writable: true,
        path: file.path.clone(),
        caller_uid: file.caller_uid,
    };
    positional.write(data).map(|n| n as u64).map_err(|e| e.errno())
}

fn signal_overlapped_event(p: &Process, h_event: u64) {
    let h = h_event & !1;
    if h == 0 { return; }
    with(p, |s| {
        if let Some(e) = s.events.get(&h) {
            if let WaitObject::Event { signaled, .. } = &mut *e.lock() { *signaled = true; }
        }
    });
}

fn drain_apcs(p: &Arc<Process>, f: &mut TrapFrame) -> Result<Option<u64>, i64> {
    let tid = sched::current_tid();
    let Some(queued) = with(p, |s| s.apcs.remove(&tid)) else { return Ok(None); };
    let steps: VecDeque<(u64, [u64; 4])> = queued.into_iter().filter(|&(func, _)| func != 0).map(|(func, arg)| (func, [arg, 0, 0, 0])).collect();
    if steps.is_empty() { return Ok(None); }
    run(p, f, Cont::new(f, steps, Finish::Value(WAIT_IO_COMPLETION))).map(Some)
}

// A same-frame catch needs no intervening stack unwinds. Do not skip
// termination scopes or claim an outer frame without a cleanup pass.
fn select_c_handler(p:&Process,buf:u64,target:u64)->u64 {
    let tid=sched::current_tid();
    with(p,|s| {
        if let Some(c)=s.conts.get_mut(&tid).and_then(|v|v.last_mut()) {
            if let Finish::Exception {buf:active,phase,..}=&mut c.finish {
                if *active==buf && matches!(phase,ExceptionPhase::Frame(1)) {
                    *phase=ExceptionPhase::Catch(target);
                    return 0;
                }
            }
        }
        1
    })
}

pub(crate) fn c_specific_handler(p:&Arc<Process>,f:&mut TrapFrame,a:[u64;4])->Result<u64,i64>{
    match scan_c_scopes(p,a,0,f.rsp)? {
        ScopeAction::Return(v) => Ok(v),
        ScopeAction::Call(cont) => run(p,f,cont),
    }
}

enum ScopeAction { Return(u64), Call(Cont) }

fn scan_c_scopes(p:&Process,a:[u64;4],start:u32,ret_rsp:u64)->Result<ScopeAction,i64>{
    let buf=a[2];
    let d=a[3];
    if buf.checked_add(0xb00)!=Some(d) || a[0]!=buf+0x4e0 {return Ok(ScopeAction::Return(1))}
    let base=get64(p,d+8)?;
    let Some(pc)=get64(p,d)?.checked_sub(base) else {return Ok(ScopeAction::Return(1))};
    let table=get64(p,d+56)?;
    if table==0 || table.checked_add(4+4096*16).is_none(){return Ok(ScopeAction::Return(1))}
    let count=get32(p,table)?;
    if count>4096 {return Ok(ScopeAction::Return(1))}
    for index in start..count {
        let row=table+4+16*index as u64;
        if pc<get32(p,row)? as u64 || pc>=get32(p,row+4)? as u64 {continue}
        let filter=get32(p,row+8)?;
        let jump=get32(p,row+12)?;
        if jump==0 || filter==0 {return Ok(ScopeAction::Return(1))}
        let Some(target)=base.checked_add(jump as u64) else {return Ok(ScopeAction::Return(1))};
        if filter==1 {return Ok(ScopeAction::Return(select_c_handler(p,buf,target)))}
        let Some(proc)=base.checked_add(filter as u64) else {return Ok(ScopeAction::Return(1))};
        let steps=VecDeque::from([(proc,[buf+0x580,a[1],0,0])]);
        return Ok(ScopeAction::Call(Cont {
            ret_rsp,steps,finish:Finish::CFilter {args:a,target,next:index+1},
            last:0,stop_nonzero:false,
        }));
    }
    Ok(ScopeAction::Return(1))
}

// Keep the original exception context separate from the virtual unwind cursor.
// The continuation resumes at the caller when a handler returns ContinueSearch.
fn search_exception_frames(p:&Arc<Process>, f:&mut TrapFrame, ret_rsp:u64, code:u32, buf:u64, depth:u16) -> Result<u64,i64> {
    let cursor = buf+0x600;
    let dispatch = buf+0xb00;
    let mut ctx = copy_in(p,if depth==0 {buf} else {cursor},0x4d0)?;
    for level in depth..128 {
        let Some((regs,pc,_)) = context_read_regs(&ctx) else {break};
        #[cfg(debug_assertions)]
        if code==0xe06d7363 && level<8 {
            crate::kprintln!("HKOS_WIN_THROW_FRAME pid={} depth={} pc={:#x}",p.pid,level,pc);
        }
        let rsp=regs[4];
        if pc==0 || rsp==0 {break}
        let Ok((base,entry))=rtl_lookup_function_entry(p,pc) else {break};
        let (handler,data,frame)=if entry==0 {
            let Ok(ip)=get64(p,rsp) else {break};
            let Some(sp)=rsp.checked_add(8) else {break};
            ctx[0xf8..0x100].copy_from_slice(&ip.to_le_bytes());
            ctx[0x98..0xa0].copy_from_slice(&sp.to_le_bytes());
            (0,0,rsp)
        } else {
            let Ok(result)=rtl_virtual_unwind_inner(p,1,base,pc,entry,&mut ctx,0) else {break};
            result
        };
        if context_read_regs(&ctx).map_or(true,|(r,_,_)|r[4]<=rsp) {break}
        if handler!=0 {
            copy_out(p,cursor,&ctx)?;
            for (i,v) in [pc,base,entry,frame,0,cursor,handler,data,0,0].into_iter().enumerate() {
                put64(p,dispatch+i as u64*8,v)?;
            }
            crate::kprintln!("HKOS_WIN_FRAME_HANDLER pid={} depth={} pc={:#x} base={:#x} handler={:#x}",p.pid,level,pc,base,handler);
            let steps=VecDeque::from([(handler,[buf+0x4e0,frame,buf,dispatch])]);
            return run(p,f,Cont {ret_rsp,steps,finish:Finish::Exception {code,buf,phase:ExceptionPhase::Frame(level+1)},last:0,stop_nonzero:false});
        }
    }
    let uf=with(p,|s|s.unhandled_filter);
    if uf==0 {heap_free(p,buf);stop(p.clone(),&format!("unhandled Windows exception {:#x}",code))}
    let steps=VecDeque::from([(uf,[buf+0x580,0,0,0])]);
    run(p,f,Cont {ret_rsp,steps,finish:Finish::Exception {code,buf,phase:ExceptionPhase::Unhandled},last:0,stop_nonzero:false})
}

fn raise_exception(p: &Arc<Process>, f: &mut TrapFrame, a: [u64; 4]) -> Result<u64, i64> {
    let code = a[0] as u32;
    crate::kprintln!("HKOS_WIN_RAISE pid={} code={:#x} flags={:#x} count={} caller={:#x}", p.pid, code, a[1] as u32, a[2] as u32, get64(p,f.rsp).unwrap_or(0));
    if code == 0xe0434352 && a[2] == 5 {
        if let Ok(hr) = get64(p, a[3]) {
            crate::kprintln!("HKOS_CLR_EXCEPTION pid={} tid={} hresult={:#x} rsp={:#x}", p.pid, sched::current_tid(), hr as u32, f.rsp);
        }
    }
    if code==0xe06d7363 && a[2]==4 {
        let ty=(|| -> Option<String> {
            let args=copy_in(p,a[3],32).ok()?;
            let base=u64::from_le_bytes(args[24..32].try_into().ok()?);
            let info=u64::from_le_bytes(args[16..24].try_into().ok()?);
            let rva=|at|base.checked_add(get32(p,at).ok()? as u64);
            let arr=rva(info.checked_add(12)?)?;
            let first=rva(arr.checked_add(4)?)?;
            let desc=rva(first.checked_add(4)?)?;
            let bytes=cstr_bytes(p,desc.checked_add(16)?,128).ok()?;
            bytes.iter().all(u8::is_ascii_graphic).then(||String::from_utf8_lossy(&bytes).into_owned())
        })();
        if let Some(t)=ty {crate::kprintln!("HKOS_WIN_THROW_TYPE pid={} type={}",p.pid,t);}
    }
    // MSVC delay-load exceptions include a pointer to a guest DelayLoadInfo.
    // Log only bounded printable module and import names for missing exports.
    if code == 0xc06d007f && a[2] == 1 {
        let detail = (|| -> Option<(String,String)> {
            let info=get64(p,a[3]).ok()?;
            if get32(p,info).ok()? < 64 || get32(p,info.checked_add(32)?).ok()? != 1 {return None}
            let read=|off| {
                let ptr=get64(p,info.checked_add(off)?).ok()?;
                let units=read_units(p,ptr,false,128).ok()?;
                if !units.iter().all(|c| (32..=126).contains(c)) {return None}
                Some(String::from_utf16_lossy(&units))
            };
            Some((read(24)?,read(40)?))
        })();
        if let Some((dll,sym))=detail{crate::kprintln!("HKOS_WIN_DELAY_MISSING pid={} {}!{}",p.pid,dll,sym);}
    }
    let handlers=with(p,|s|s.veh_handlers.iter().map(|&(_,addr)|addr).collect::<Vec<_>>());
    let buf = heap_alloc(p, 0xb50, true)?;
    if buf == 0 {
        stop(p.clone(), &format!("it raised Windows exception {:#x} (out of memory for exception record)", code));
    }
    let ctx_ptr = buf;
    let rec_ptr = buf + 0x4E0;
    let ptrs_ptr = buf + 0x580;
    if rtl_capture_context(p, f, ctx_ptr).is_err() {
        heap_free(p, buf);
        stop(p.clone(), &format!("it raised Windows exception {:#x} (context capture failed)", code));
    }
    let caller_rip = get64(p, f.rsp)?;
    let mut rec = [0u8; 0x98];
    rec[0..4].copy_from_slice(&code.to_le_bytes());
    rec[4..8].copy_from_slice(&(a[1] as u32).to_le_bytes());
    rec[0x10..0x18].copy_from_slice(&caller_rip.to_le_bytes());
    let nargs = if a[3] != 0 { (a[2] as usize).min(15) } else { 0 };
    rec[0x18..0x1C].copy_from_slice(&(nargs as u32).to_le_bytes());
    if nargs > 0 {
        let args_raw = copy_in(p, a[3], (nargs * 8) as u64)?;
        rec[0x20..0x20 + nargs * 8].copy_from_slice(&args_raw);
    }
    copy_out(p, rec_ptr, &rec)?;
    let mut ptrs = [0u8; 16];
    ptrs[0..8].copy_from_slice(&rec_ptr.to_le_bytes());
    ptrs[8..16].copy_from_slice(&ctx_ptr.to_le_bytes());
    copy_out(p, ptrs_ptr, &ptrs)?;
    if !handlers.is_empty() {
        let steps: VecDeque<(u64, [u64; 4])> = handlers.into_iter().map(|h| (h, [ptrs_ptr, 0, 0, 0])).collect();
        let mut c = Cont::new(f, steps, Finish::Exception { code, buf, phase: ExceptionPhase::Veh });
        c.stop_nonzero = true;
        run(p, f, c)
    } else {
        search_exception_frames(p,f,f.rsp,code,buf,0)
    }
}

const STATUS_SUCCESS: u32 = 0x0000_0000;
const STATUS_TIMEOUT_NT: u32 = 0x0000_0102;
const STATUS_PENDING: u32 = 0x0000_0103;
const STATUS_NOT_IMPLEMENTED: u32 = 0xC000_0002;
const STATUS_INFO_LENGTH_MISMATCH: u32 = 0xC000_0004;
const STATUS_INVALID_HANDLE: u32 = 0xC000_0008;
const STATUS_INVALID_PARAMETER: u32 = 0xC000_000D;
const STATUS_END_OF_FILE: u32 = 0xC000_0011;
const STATUS_NO_MEMORY: u32 = 0xC000_0017;
const STATUS_CONFLICTING_ADDRESSES: u32 = 0xC000_0018;
const STATUS_ACCESS_DENIED: u32 = 0xC000_0022;
const STATUS_BUFFER_TOO_SMALL: u32 = 0xC000_0023;
const STATUS_OBJECT_NAME_NOT_FOUND: u32 = 0xC000_0034;
const STATUS_OBJECT_NAME_COLLISION: u32 = 0xC000_0035;
const STATUS_OBJECT_PATH_NOT_FOUND: u32 = 0xC000_003A;
const STATUS_SHARING_VIOLATION: u32 = 0xC000_0043;
const STATUS_CANCELLED: u32 = 0xC000_0120;
const ERROR_HANDLE_EOF: u32 = 38;
const ERROR_OPERATION_ABORTED: u32 = 995;
const ERROR_IO_INCOMPLETE: u32 = 996;
const ERROR_NOT_FOUND: u32 = 1168;
const REGDB_E_CLASSNOTREG: u32 = 0x8004_0154;
const E_NOTIMPL: u32 = 0x8000_4001;
const E_NOINTERFACE: u32 = 0x8000_4002;
const E_POINTER: u32 = 0x8000_4003;
const E_FAIL: u32 = 0x8000_4005;
const E_INVALIDARG: u32 = 0x8007_0057;
const E_OUTOFMEMORY: u32 = 0x8007_000E;
const CO_E_NOTINITIALIZED: u32 = 0x8004_01F0;
const CLASS_E_NOAGGREGATION: u32 = 0x8004_0110;
const DISP_E_MEMBERNOTFOUND: u32 = 0x8002_0003;
const DISP_E_UNKNOWNNAME: u32 = 0x8002_0006;
const TYPE_E_ELEMENTNOTFOUND: u32 = 0x8002_802B;
const STG_E_INVALIDFUNCTION: u32 = 0x8003_0001;
const STG_E_INVALIDPOINTER: u32 = 0x8003_0009;
const STG_E_MEDIUMFULL: u32 = 0x8003_0070;

pub(crate) fn win32_to_ntstatus(err: u32) -> u32 {
    if err == ERROR_IO_DEVICE { return STATUS_IO_DEVICE_ERROR; }
    match err {
        0 => STATUS_SUCCESS,
        ERROR_FILE_NOT_FOUND => STATUS_OBJECT_NAME_NOT_FOUND,
        ERROR_PATH_NOT_FOUND => STATUS_OBJECT_PATH_NOT_FOUND,
        ERROR_ACCESS_DENIED => STATUS_ACCESS_DENIED,
        ERROR_INVALID_HANDLE => STATUS_INVALID_HANDLE,
        ERROR_NOT_ENOUGH_MEMORY => STATUS_NO_MEMORY,
        ERROR_SHARING_VIOLATION => STATUS_SHARING_VIOLATION,
        ERROR_NOT_SUPPORTED => STATUS_NOT_IMPLEMENTED,
        ERROR_FILE_EXISTS | ERROR_ALREADY_EXISTS => STATUS_OBJECT_NAME_COLLISION,
        ERROR_INVALID_PARAMETER => STATUS_INVALID_PARAMETER,
        ERROR_BROKEN_PIPE => 0xC000_014B,
        ERROR_DISK_FULL => 0xC000_007F,
        ERROR_INSUFFICIENT_BUFFER => STATUS_BUFFER_TOO_SMALL,
        _ => 0xC000_0001,
    }
}

fn online_cpu_mask() -> (u64, u32) {
    let mut mask = 0u64;
    for i in 0..crate::arch::percpu::MAX_CPUS.min(64) {
        if crate::arch::percpu::get(i).is_some_and(|c| c.online.load(core::sync::atomic::Ordering::Acquire)) {
            mask |= 1u64 << i;
        }
    }
    (mask, mask.count_ones())
}

fn own_process_query(p: &Process, h: u64) -> bool {
    h == u64::MAX || with(p, |s| s.process_queries.contains(&h))
}
fn close_handle_raw(p: &Process, h: u64) -> bool {
    if with(p, |s| {
        if s.iocps.remove(&h).is_some() {
            // Associated files and duplicate handles retain the queue independently.
            return true;
        }
        if let Some(entry) = s.pipe_handles.remove(&h) {
            s.iocp_assoc.remove(&h);
            if let Some(inst) = s.pipe_instances.get_mut(&entry.instance_id) {
                match entry.role {
                    PipeRole::Server => {
                        inst.server_open = false;
                        inst.pending_connect_ov = None;
                        if inst.state == PipeConnState::Connected { inst.state = PipeConnState::Closed; }
                    }
                    PipeRole::Client => {
                        inst.client_open = false;
                        if inst.state == PipeConnState::Connected { inst.state = PipeConnState::Closed; }
                    }
                }
                if !inst.server_open && !inst.client_open {
                    s.pipe_instances.remove(&entry.instance_id);
                }
            }
            return true;
        }
        if s.jobs.remove(&h).is_some() {
            s.job_names.retain(|_, j| s.jobs.values().any(|other| Arc::ptr_eq(j, other)));
            return true;
        }
        if s.process_queries.remove(&h) || s.tokens.remove(&h).is_some() {
            return true;
        }
        if s.sections.remove(&h).is_some() {
            return true;
        }
        if s.wait_flags.get(&h).copied().unwrap_or(0)&2!=0 {return false}
        if s.events.remove(&h).is_some() {
            s.wait_flags.remove(&h);
            s.timer_names.retain(|_, t| s.events.values().any(|other| Arc::ptr_eq(t, other)));
            return true;
        }
        s.finds.remove(&h).is_some()
    }) {
        return true;
    }
    let Some(fd) = h2fd(h) else { return false; };
    if fd < 3 { return true; }
    close_fd(p,fd)
}

pub(crate) fn close_fd(p:&Process,fd:u64) -> bool {
    if fd < 3 { return false; }
    // Serialize descriptor reuse with removal of the Windows side tables.
    // Drop the object after releasing both locks.
    with(p,|s| {
        let mut table = p.handles.lock();
        let removed = table.remove(fd).ok()?;
        s.iocp_assoc.remove(&fd2h(fd));
        release_file_share(p.pid,fd);
        Some(removed)
    }).is_some()
}

/// Convert an NT 100ns relative/absolute timeout to milliseconds.
fn nt_timeout_to_ms(raw: i64, now_unix_ms: u64) -> u32 {
    if raw == 0 {
        0
    } else if raw < 0 {
        let rel_ms = ((-raw) as u64) / 10_000;
        if rel_ms == 0 { 1 } else { rel_ms.min((u32::MAX - 1) as u64) as u32 }
    } else {
        let now_ft = (now_unix_ms + 11_644_473_600_000) * 10_000;
        let diff = (raw as u64).saturating_sub(now_ft) / 10_000;
        diff.min((u32::MAX - 1) as u64) as u32
    }
}

/// Build a 48-byte `MEMORY_BASIC_INFORMATION` for `VirtualQuery` and `NtQueryVirtualMemory`.
fn query_virtual_memory_basic(p: &Process, addr: u64) -> [u8; 48] {
    let page = addr & !0xfff;
    let allocation = with(p, |s| s.virt.range(..=page).next_back()
        .filter(|&(&base, &len)| page - base < len)
        .map(|(&base, &len)| (base, base + len, s.section_views.contains_key(&base))));
    // PE sections have separate VMAs but share the image allocation base.
    let image = rtl_pc_to_module(p, page);
    let sp = p.space.lock();
    let (end, alloc, initial, prot, state, kind) = if let Some(v) = sp.find(page) {
        let (origin, limit, mapped) = image
            .map(|(base, size)| (base, base.saturating_add(size), false))
            .or(allocation)
            .unwrap_or((v.start, v.end, false));
        // VMA splits are internal. Report the forward run of identical pages.
        let mut end = v.end.min(limit);
        while end < limit {
            let Some(next) = sp.vmas.get(&end) else { break };
            if next.uncommitted != v.uncommitted || next.prot != v.prot { break; }
            end = next.end.min(limit);
        }
        let current = if v.uncommitted { 0 } else { win32_prot_from_vm(v.prot).unwrap_or(1) };
        let initial = if v.allocation_protect == 0 { current } else { v.allocation_protect };
        (end, origin, initial, current, if v.uncommitted { 0x2000u32 } else { 0x1000u32 },
            if image.is_some() { 0x1000000u32 } else if mapped || v.file.is_some() { 0x40000u32 } else { 0x20000u32 })
    } else {
        let end = sp.vmas.range(page..).next().map(|(&start, _)| start).unwrap_or(crate::mm::USER_END);
        (end, 0, 0, 0, 0x10000u32, 0)
    };
    let base = page;
    let mut b = [0u8; 48];
    b[..8].copy_from_slice(&base.to_le_bytes());
    b[8..16].copy_from_slice(&alloc.to_le_bytes());
    b[16..20].copy_from_slice(&initial.to_le_bytes());
    b[24..32].copy_from_slice(&(end - base).to_le_bytes());
    b[32..36].copy_from_slice(&state.to_le_bytes());
    b[36..40].copy_from_slice(&prot.to_le_bytes());
    b[40..44].copy_from_slice(&kind.to_le_bytes());
    b
}

/// Flush buffered writes for a Win32/NT file or pipe handle.
pub(crate) fn flush_file_handle(p: &Process, handle: u64) -> Result<(), u32> {
    if with(p, |s| s.pipe_handles.contains_key(&handle)) {
        return Ok(());
    }
    let Some(fd) = h2fd(handle) else { return Err(ERROR_INVALID_HANDLE); };
    let h = p.handles.lock().get(fd, RIGHT_WRITE);
    match h {
        Ok(h) if matches!(h.obj, Object::File(_)) => {
            if crate::fs::persist::mounted() && crate::fs::persist::sync().is_err() {
                return Err(ERROR_ACCESS_DENIED);
            }
            Ok(())
        }
        _ => Err(ERROR_INVALID_HANDLE),
    }
}

/// Duplicate a handle within the current process (shared by DuplicateHandle and NtDuplicateObject).
fn duplicate_handle_raw(p: &Process, src: u64) -> Result<u64, u32> {
    if src==u64::MAX-1 || (0x10000000..0x20000000).contains(&src) {
        let tid=sched::current_tid();
        return with(p, |s| {
            // The pseudo-handle is relative to the calling thread. Resolve it
            // once so another thread can wait on the duplicate after exit.
            let event=if src==u64::MAX-1 {
                if let Some(worker)=s.worker_threads.get(&tid) {
                    worker.clone()
                } else {
                    let primary=s.primary_wait.get_or_insert_with(||Arc::new(
                        crate::sync::SpinLock::new(WaitObject::Thread{tid,code:None})));
                    if !matches!(&*primary.lock(),WaitObject::Thread{tid:owner,..} if *owner==tid) {
                        return Err(ERROR_INVALID_HANDLE);
                    }
                    primary.clone()
                }
            } else {s.events.get(&src).cloned().ok_or(ERROR_INVALID_HANDLE)?};
            if s.events.len() + s.pending_threads >= 256 { return Err(ERROR_NOT_ENOUGH_MEMORY); }
            let h = s.next_event;
            s.next_event = h.checked_add(4).filter(|v| *v < 0x20000000).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
            s.events.insert(h, event);
            Ok(h)
        });
    }
    if let Some(res) = with(p, |s| {
        if let Some(job) = s.jobs.get(&src).cloned() {
            let h = s.next_job;
            let Some(next) = h.checked_add(4).filter(|v| *v < 0x9000_0000) else { return Some(Err(ERROR_NOT_ENOUGH_MEMORY)); };
            s.next_job = next;
            s.jobs.insert(h, job);
            return Some(Ok(h));
        }
        if let Some(tok) = s.tokens.get(&src).copied() {
            let h = s.next_token;
            let Some(next) = h.checked_add(4).filter(|v| *v < 0xA000_0000) else { return Some(Err(ERROR_NOT_ENOUGH_MEMORY)); };
            s.next_token = next;
            s.tokens.insert(h, tok);
            return Some(Ok(h));
        }
        if let Some(port) = s.iocps.get(&src).cloned() {
            return Some(insert_port(s,port));
        }
        if let Some(sec) = s.sections.get(&src).cloned() {
            let h = s.next_section;
            let Some(next) = h.checked_add(4).filter(|v| *v < 0xD000_0000) else { return Some(Err(ERROR_NOT_ENOUGH_MEMORY)); };
            s.next_section = next;
            s.sections.insert(h, sec);
            return Some(Ok(h));
        }
        None
    }) {
        return res;
    }
    let Some(fd) = h2fd(src) else { return Err(ERROR_INVALID_HANDLE); };
    duplicate_fd(p,fd).map(fd2h).map_err(|e| if e == crate::syscall::EMFILE {
        ERROR_NOT_ENOUGH_MEMORY
    } else { ERROR_INVALID_HANDLE })
}

pub(crate) fn duplicate_fd(p:&Process,fd:u64) -> Result<u64,i64> {
    with(p,|s| {
        let mut table = p.handles.lock();
        let h = table.get(fd,process::RIGHT_DUP)?;
        let node = match &h.obj {
            Object::File(file) => Some(Arc::as_ptr(&file.node) as usize),
            _ => None,
        };
        let nfd = table.insert(h)?;
        if let Some(node) = node {
            if let Some(entries) = FILE_SHARES.lock().get_mut(&node) {
                if let Some((pid,_,access,share)) = entries.iter().copied().find(|x| x.0==p.pid && x.1==fd) {
                    entries.push((pid,nfd,access,share));
                }
            }
        }
        if let Some(binding) = s.iocp_assoc.get(&fd2h(fd)).cloned() {
            s.iocp_assoc.insert(fd2h(nfd),binding);
        }
        Ok(nfd)
    })
}

/// Resolve an NT handle's kernel object type name for `NtQueryObject`.
fn nt_object_type_name(p: &Process, h: u64) -> Option<&'static str> {
    if h == u64::MAX { return Some("Process"); }
    if h == u64::MAX - 1 { return Some("Thread"); }
    if let Some(name) = with(p, |s| {
        if let Some(obj) = s.events.get(&h) {
            return Some(match &*obj.lock() {
                WaitObject::Event { .. } => "Event",
                WaitObject::Mutex { .. } => "Mutant",
                WaitObject::Semaphore { .. } => "Semaphore",
                WaitObject::Thread { .. } => "Thread",
                WaitObject::Directory(_) => "File",
                WaitObject::Child{..} => "Process",
                WaitObject::Timer { .. } => "Timer",
            });
        }
        if s.sections.contains_key(&h) { return Some("Section"); }
        if s.jobs.contains_key(&h) { return Some("Job"); }
        if s.process_queries.contains(&h) { return Some("Process"); }
        if s.tokens.contains_key(&h) { return Some("Token"); }
        if s.iocps.contains_key(&h) { return Some("IoCompletion"); }
        if s.pipe_handles.contains_key(&h) { return Some("File"); }
        None
    }) {
        return Some(name);
    }
    let fd = h2fd(h)?;
    let handle = p.handles.lock().get(fd, 0).ok()?;
    Some(match handle.obj {
        Object::File(_) | Object::Pipe(_) | Object::Console => "File",
        _ => "Handle",
    })
}

fn vm_prot_from_win32(prot: u32) -> Result<u8, u32> {
    match prot {
        1 => Ok(0),
        2 => Ok(PROT_R),
        4 => Ok(PROT_R | PROT_W),
        0x10 | 0x20 => Ok(PROT_R | PROT_X),
        0x40 | 0x80 => Err(ERROR_ACCESS_DENIED),
        _ => Err(ERROR_INVALID_PARAMETER),
    }
}

fn win32_prot_from_vm(prot: u8) -> Result<u32, u32> {
    match prot {
        0 => Ok(1),
        PROT_R => Ok(2),
        x if x == (PROT_R | PROT_W) => Ok(4),
        x if x == (PROT_R | PROT_X) => Ok(0x20),
        _ => Err(ERROR_INVALID_PARAMETER),
    }
}

// Copy from an independent file position so mapping never moves the caller's cursor.
// The Win32 namespace is process-local until session object directories exist.
fn mapping_handle(p:&Process, name:Option<String>, create:Option<SectionObject>, access:u32) -> Result<u64,i64> {
    let result=with(p, |s| {
        let existing=name.as_ref().and_then(|key| {
            s.sections.values().chain(s.section_views.values())
                .find(|obj| obj.name.as_ref()==Some(key)).cloned()
        });
        let reopened=existing.is_some() && create.is_some();
        let mut obj=existing.or(create).ok_or(ERROR_FILE_NOT_FOUND)?;
        if access!=4 && obj.protect==2 { return Err(ERROR_ACCESS_DENIED); }
        obj.read_only_handle=access==4;
        let h=s.next_section;
        s.next_section=h.checked_add(4).filter(|v| *v<0xd0000000).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        s.sections.insert(h,obj);
        Ok((h,reopened))
    });
    match result {
        Ok((h,true))=>fail(p,ERROR_ALREADY_EXISTS,h),
        Ok((h,false))=>ok_clear(p,h),
        Err(err)=>fail(p,err,0),
    }
}

fn populate_section(p:&Process,sec:&SectionObject,at:u64,offset:u64,raw:u64,len:u64,prot:u32)->Result<(),u32>{
    if sec.read_only_handle && !matches!(prot,1|2) { return Err(ERROR_ACCESS_DENIED); }
    if sec.file.is_none() {
        let rights=vm_prot_from_win32(prot)?;
        if sec.protect!=0x40 && rights & !vm_prot_from_win32(sec.protect)? != 0 { return Err(ERROR_ACCESS_DENIED); }
        let mut sp = p.space.lock();
        let reserve=sec.alloc_attrs==0x0400_0000;
        if reserve && !matches!(prot,2|4|0x20) {return Err(ERROR_ACCESS_DENIED)}
        return if sp.attach_section(at,len,&sec.backing,offset,if reserve {0}else{rights}) {
            sp.vmas.get_mut(&at).unwrap().allocation_protect = prot;
            if reserve && !sp.commit_section(&sec.backing,0,0,None) {return Err(ERROR_NOT_ENOUGH_MEMORY)}
            Ok(())
        } else { Err(ERROR_INVALID_PARAMETER) };
    }
    if let Some(fobj)=&sec.file {
        if hkos_kernel::win_vm::file_mapping_writeback_required(sec.protect,prot) {
            return Err(ERROR_ACCESS_DENIED);
        }
        if (prot==0x20 && sec.protect!=0x20) || !matches!(prot,1|2|4|8|0x20) {return Err(ERROR_ACCESS_DENIED)}
        let positional=crate::fs::OpenFile{
            node:fobj.node.clone(),pos:crate::sync::SpinLock::new(offset as usize),
            writable:false,path:fobj.path.clone(),caller_uid:fobj.caller_uid,
        };
        let end=raw.min((fobj.node.size() as u64).saturating_sub(offset));
        let mut done=0;
        while done<end {
            let data=positional.read((end-done).min(65536) as usize).map_err(|_|30u32)?;
            if data.is_empty(){return Err(30);}
            copy_out(p,at+done,&data).map_err(|_|998u32)?;
            done+=data.len() as u64;
        }
    }
    if prot!=4 {vm_protect(p,at,len,prot).map_err(|(err,_)|err)?;}
    if let Some(v) = p.space.lock().vmas.get_mut(&at) { v.allocation_protect = prot; }
    Ok(())
}

/// Shared virtual-memory allocator for VirtualAlloc and NtAllocateVirtualMemory.
fn vm_alloc(p: &Process, base: u64, raw_size: u64, alloc_type: u32, protect: u32, align_base: bool) -> Result<(u64, u64), (u32, i64)> {
    if raw_size == 0 || alloc_type == 0 || (alloc_type & !(0x1000 | 0x2000)) != 0 {
        return Err((ERROR_INVALID_PARAMETER, 0));
    }
    let prot = vm_prot_from_win32(protect).map_err(|e| (e, 0))?;
    let effective_prot = if alloc_type & 0x1000 != 0 { prot } else { 0 };
    if base != 0 {
        let req = if align_base { base & !0xfff } else { base };
        let span = if align_base { raw_size.checked_add(base & 0xfff) } else { Some(raw_size) };
        let len = span.and_then(|v| v.checked_add(4095)).map(|v| v & !4095).ok_or((ERROR_INVALID_PARAMETER, 0))?;
        if len == 0 || (alloc_type & 0x1000 != 0 && len > 1 << 34) { return Err((ERROR_INVALID_PARAMETER, 0)); }
        if with(p, |s| s.virt.range(..=req).next_back().is_some_and(|(&b, &l)| req >= b && req.checked_add(len).is_some_and(|end| end <= b + l))) {
            if alloc_type!=0x1000 {return Err((ERROR_INVALID_PARAMETER,0))}
            if let Some(sec)=with(p,|s|s.virt.range(..=req).next_back()
                .and_then(|(b,_)|s.section_views.get(b).cloned())) {
                if sec.alloc_attrs!=0x0400_0000 || sec.file.is_some() {return Err((ERROR_INVALID_PARAMETER,0))}
                let mut sp=p.space.lock();
                let offset=sp.section_offset(&sec.backing,req).ok_or((ERROR_INVALID_PARAMETER,0))?;
                let initial = sp.find(req).ok_or((ERROR_INVALID_PARAMETER,0))?.allocation_protect;
                // A dual-capability JIT view may select RW or RX per page, never RWX.
                let dual = sec.protect == 0x20 && !sec.read_only_handle;
                if initial != protect && !(dual && protect == 4) {return Err((ERROR_ACCESS_DENIED,0))}
                if !sp.commit_section(&sec.backing,offset,len,Some((req,prot))) {return Err((ERROR_NOT_ENOUGH_MEMORY,0))}
                return Ok((req,len));
            }
            p.space.lock().protect(req & !0xfff, len, prot).map_err(|e| (ERROR_INVALID_PARAMETER, e))?;
            return Ok((req, len));
        }
        if alloc_type == 0x1000 { return Err((487,0)); } // ERROR_INVALID_ADDRESS
        if req & 0xfff != 0 || !crate::mm::is_user_range(req, len) { return Err((ERROR_INVALID_PARAMETER, 0)); }
        let mut sp = p.space.lock();
        if sp.vmas.range(..req + len).next_back().is_some_and(|(_, v)| v.end > req) {
            return Err((ERROR_ALREADY_EXISTS, 0));
        }
        sp.add_windows_vma(req, len, effective_prot, protect, alloc_type & 0x1000 == 0).map_err(|e| (ERROR_NOT_ENOUGH_MEMORY, e))?;
        drop(sp);
        with(p, |s| s.virt.insert(req, len));
        return Ok((req, len));
    }
    let len = raw_size.checked_add(4095).map(|v| v & !4095).ok_or((ERROR_INVALID_PARAMETER, 0))?;
    if len == 0 || (alloc_type & 0x1000 != 0 && len > 1 << 34) { return Err((ERROR_INVALID_PARAMETER, 0)); }
    let mut sp = p.space.lock();
    let Some(at) = sp.find_free_aligned(len,65536) else { return Err((ERROR_NOT_ENOUGH_MEMORY, 0)); };
    sp.add_windows_vma(at, len, effective_prot, protect, alloc_type & 0x1000 == 0).map_err(|e| (ERROR_NOT_ENOUGH_MEMORY, e))?;
    drop(sp);
    with(p, |s| s.virt.insert(at, len));
    Ok((at, len))
}

/// Shared virtual-memory release/decommit for VirtualFree and NtFreeVirtualMemory.
fn vm_free(p: &Process, base: u64, size: u64, free_type: u32) -> Result<u64, (u32, i64)> {
    if with(p, |s| s.section_views.contains_key(&base)) { return Err((487, 0)); }
    vm_discard(p, base, size, free_type)
}

fn vm_discard(p: &Process, base: u64, size: u64, free_type: u32) -> Result<u64, (u32, i64)> {
    if free_type == 0x8000 {
        let Some(len) = with(p, |s| s.virt.get(&base).copied()) else { return Err((ERROR_INVALID_PARAMETER, 0)); };
        if size != 0 { return Err((ERROR_INVALID_PARAMETER, 0)); }
        if p.space.lock().unmap(base, len).map_err(|e| (ERROR_INVALID_PARAMETER, e))? {
            crate::arch::smp::shootdown();
        }
        with(p, |s| { s.section_views.remove(&base); s.virt.remove(&base) });
        Ok(len)
    } else if free_type == 0x4000 {
        let (origin,limit)=with(p,|s| {
            let (&b,&l)=s.virt.range(..=base).next_back()?;
            if s.section_views.contains_key(&b) {return None;}
            Some((b,b.checked_add(l)?))
        }).ok_or((ERROR_INVALID_PARAMETER,0))?;
        let start=base & !4095;
        let end=if size==0 && base==origin { limit } else {
            if size==0 {return Err((ERROR_INVALID_PARAMETER,0));}
            base.checked_add(size).and_then(|v|v.checked_add(4095))
                .map(|v|v & !4095).ok_or((ERROR_INVALID_PARAMETER,0))?
        };
        if end>limit || start>=end {return Err((ERROR_INVALID_PARAMETER,0));}
        let len=end-start;
        // Decommit discards resident and swapped contents. Keep the reservation
        // under the same address-space lock so no other mapping can take it.
        let mut space=p.space.lock();
        let initial = space.find(start).ok_or((ERROR_INVALID_PARAMETER,0))?.allocation_protect;
        let flush=space.unmap(start,len).map_err(|e|(ERROR_INVALID_PARAMETER,e))?;
        space.add_vma(start,len,0).map_err(|e|(ERROR_INVALID_PARAMETER,e))?;
        let v = space.vmas.get_mut(&start).unwrap();
        v.uncommitted = true;
        v.allocation_protect = initial;
        drop(space);
        if flush {crate::arch::smp::shootdown();}
        Ok(len)
    } else {
        Err((ERROR_INVALID_PARAMETER, 0))
    }
}

/// Shared page-protection update for VirtualProtect and NtProtectVirtualMemory.
fn vm_protect(p: &Process, base: u64, raw_size: u64, new_prot: u32) -> Result<(u64, u64, u32), (u32, i64)> {
    let prot = vm_prot_from_win32(new_prot).map_err(|e| if e == ERROR_INVALID_PARAMETER { (ERROR_ACCESS_DENIED, 0) } else { (e, 0) })?;
    if raw_size == 0 { return Err((ERROR_INVALID_PARAMETER, 0)); }
    let aligned_base = base & !0xfff;
    let len = raw_size.checked_add(base & 0xfff).and_then(|v| v.checked_add(4095)).map(|v| v & !4095).ok_or((ERROR_INVALID_PARAMETER, 0))?;
    let end=aligned_base.checked_add(len).ok_or((ERROR_INVALID_PARAMETER,0))?;
    let denied=with(p,|s|s.section_views.range(..end).any(|(start,sec)| {
        s.virt.get(start).is_some_and(|size| start.saturating_add(*size)>aligned_base)
            && ((prot & PROT_W != 0 && (sec.read_only_handle || sec.protect==2)) ||
                (prot & PROT_X != 0 && !matches!(sec.protect,0x10|0x20)))
    }));
    if denied { return Err((ERROR_ACCESS_DENIED,0)); }
    if with(p, |s| s.virt.range(..end).next_back().is_some_and(|(&b,&size)|
        b > aligned_base || (aligned_base < b + size && end > b + size))) {
        return Err((ERROR_INVALID_PARAMETER,0));
    }
    let mut sp = p.space.lock();
    let v = sp.find(base).ok_or((ERROR_INVALID_PARAMETER,0))?;
    if sp.vmas.range(v.start..end).any(|(_, region)| region.uncommitted) {
        return Err((ERROR_INVALID_PARAMETER,0));
    }
    let old = win32_prot_from_vm(v.prot).map_err(|e| (e, 0))?;
    sp.protect(aligned_base, len, prot).map_err(|e| (ERROR_INVALID_PARAMETER, e))?;
    Ok((aligned_base, len, old))
}

/// Shared single-object wait for WaitForSingleObject(Ex) and NtWaitForSingleObject.
fn wait_single_object(p: &Arc<Process>, f: &mut TrapFrame, handle: u64, ms: u32, alertable: bool) -> Result<Result<u64, u32>, i64> {
    if (0x10000000..0x20000000).contains(&handle) {
        let deadline = crate::time::uptime_ms().saturating_add(ms as u64);
        let tid = sched::current_tid();
        loop {
            if sched::current_killed() {return Ok(Err(995))}
            let now = crate::time::uptime_ms();
            let _=refresh_wait_source(p,handle,false);
            let ready = with(p, |s| s.events.get(&handle).map(|e| {
                let mut e = e.lock();
                try_acquire_wait_object(&mut *e, tid, now)
            }));
            match ready {
                None => return Ok(Err(ERROR_INVALID_HANDLE)),
                Some(Some(0xffff_ffff)) => return Ok(Err(ERROR_NOT_ENOUGH_MEMORY)),
                Some(Some(result)) => return Ok(Ok(result)),
                Some(None) => {}
            }
            if alertable { if let Some(v) = drain_apcs(p, f)? { return Ok(Ok(v)); } }
            let remaining = deadline.saturating_sub(crate::time::uptime_ms());
            if ms != u32::MAX && remaining == 0 { return Ok(Ok(0x102)); }
            sched::sleep_ms(if ms == u32::MAX { 10 } else { remaining.min(10) });
        }
    }
    if handle != u64::MAX - 1 && handle != u64::MAX {
        return Ok(Err(ERROR_INVALID_HANDLE));
    }
    // Current-process and current-thread handles cannot signal while
    // this caller is alive. Still allow alertable delivery and termination.
    let deadline=crate::time::uptime_ms().saturating_add(ms as u64);
    loop {
        if sched::current_killed() {return Ok(Err(995))}
        if alertable {if let Some(v)=drain_apcs(p,f)? {return Ok(Ok(v))}}
        let remaining=deadline.saturating_sub(crate::time::uptime_ms());
        if ms!=u32::MAX && remaining==0 {return Ok(Ok(0x102))}
        sched::sleep_ms(if ms==u32::MAX {10} else {remaining.min(10)});
    }
}

fn com_init_thread(p: &Process, flags: u32) -> u32 {
    let tid = sched::current_tid();
    with(p, |s| {
        if let Some((cnt, existing)) = s.com_init.get_mut(&tid) {
            if (*existing & 0x2) != (flags & 0x2) { return 0x8001_0106; } // RPC_E_CHANGED_MODE
            *cnt = cnt.saturating_add(1);
            1 // S_FALSE
        } else {
            s.com_init.insert(tid, (1, flags));
            0 // S_OK
        }
    })
}

fn com_uninit_thread(p: &Process) {
    let tid = sched::current_tid();
    with(p, |s| {
        if let Some((cnt, _)) = s.com_init.get_mut(&tid) {
            if *cnt <= 1 { s.com_init.remove(&tid); } else { *cnt -= 1; }
        }
    });
}

const IID_IUNKNOWN: [u8; 16] = [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46];
const IID_ICLASSFACTORY: [u8; 16] = [0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46];
const IID_IDISPATCH: [u8; 16] = [0x00, 0x04, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46];
const IID_ISEQUENTIALSTREAM: [u8; 16] = [0x30, 0x3A, 0x73, 0x0C, 0x1C, 0x2A, 0xCE, 0x11, 0xAD, 0xE5, 0x00, 0xAA, 0x00, 0x44, 0x77, 0x3D];
const IID_ISTREAM: [u8; 16] = [0x0C, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46];
const IID_IPERSIST: [u8; 16] = [0x0C, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46];
const IID_IPERSISTFILE: [u8; 16] = [0x0B, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46];
const IID_IDXGIFACTORY: [u8; 16] = [0xEC, 0x66, 0x71, 0x7B, 0xC7, 0x21, 0xAE, 0x44, 0xB2, 0x1A, 0xC9, 0xAE, 0x32, 0x1A, 0xE3, 0x69];
const IID_IDXGIFACTORY1: [u8; 16] = [0x78, 0xAE, 0x0A, 0x77, 0x6F, 0xF2, 0xBA, 0x4D, 0xA8, 0x29, 0x25, 0x3C, 0x83, 0xD1, 0xB3, 0x87];
const IID_IDXGIADAPTER: [u8; 16] = [0xE1, 0xE7, 0x11, 0x24, 0xAC, 0x12, 0xCF, 0x4C, 0xBD, 0x14, 0x97, 0x98, 0xE8, 0x53, 0x4D, 0xC0];
const IID_IDXGIADAPTER1: [u8; 16] = [0x61, 0x8F, 0x03, 0x29, 0x39, 0x38, 0x26, 0x46, 0x91, 0xFD, 0x08, 0x68, 0x79, 0x01, 0x1A, 0x05];
const IID_ID3D11DEVICE: [u8; 16] = [0xDB, 0x6D, 0x6F, 0xDB, 0x77, 0xAC, 0x88, 0x4E, 0x82, 0x53, 0x81, 0x9D, 0xF9, 0xBB, 0xF1, 0x40];
const IID_ID3D11DEVICECONTEXT: [u8; 16] = [0x6C, 0xA9, 0xBF, 0xC0, 0x89, 0xE0, 0xFB, 0x44, 0x8E, 0xAF, 0x26, 0xF8, 0x79, 0x61, 0x90, 0xDA];
const IID_TEXTURE:[u8;16]=[0xf2,0xaa,0x15,0x6f,8,0xd2,0x89,0x4e,0x9a,0xb4,0x48,0x95,0x35,0xd3,0x4f,0x9c];
const IID_RTV:[u8;16]=[0x67,0xa0,0xdb,0xdf,0x8d,0x0b,0x65,0x48,0x87,0x5b,0xd7,0xb4,0x51,0x6c,0xc1,0x64];
const IID_IDXGISWAPCHAIN: [u8; 16] = [0xA0, 0x36, 0x0D, 0x31, 0xE7, 0xD2, 0x0A, 0x4C, 0xAA, 0x04, 0x6A, 0x9D, 0x23, 0xB8, 0x88, 0x6A];
const IID_IMALLOC: [u8; 16] = [0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46];

fn com_supports_iid(kind: ComVtableKind, iid: &[u8; 16]) -> bool {
    if *iid == IID_IUNKNOWN { return true; }
    match kind {
        ComVtableKind::Unknown => false,
        ComVtableKind::ClassFactory => *iid == IID_ICLASSFACTORY,
        ComVtableKind::Dispatch => *iid == IID_IDISPATCH,
        ComVtableKind::Stream => *iid == IID_ISTREAM || *iid == IID_ISEQUENTIALSTREAM,
        ComVtableKind::PersistFile => *iid == IID_IPERSISTFILE || *iid == IID_IPERSIST,
        ComVtableKind::DesktopFolder => *iid == [0xe6,0x14,0x02,0,0,0,0,0,0xc0,0,0,0,0,0,0,0x46],
        ComVtableKind::DxgiFactory => *iid == IID_IDXGIFACTORY || *iid == IID_IDXGIFACTORY1,
        ComVtableKind::VertexShader => *iid==[0x64,0x1d,0x30,0x3b,0x78,0xd6,0x89,0x42,0x88,0x97,0x22,0xf8,0x92,0x8b,0x72,0xf3],
        ComVtableKind::PixelShader => *iid==[0x0d,0xe4,0x82,0xea,0xdc,0x51,0x33,0x4f,0x93,0xd4,0xdb,0x7c,0x91,0x25,0xae,0x8c],
        ComVtableKind::InputLayout => *iid==[0xdc,0x9d,0x81,0xe4,0xf0,0x4c,0x25,0x40,0xbd,0x26,0x5d,0xe8,0x2a,0x3e,0x07,0xb7],
        ComVtableKind::VertexBuffer => *iid==[0x85,0x0b,0x57,0x48,0xee,0xd1,0xcd,0x4f,0xa2,0x50,0xeb,0x35,7,0x22,0xb0,0x37],
        ComVtableKind::DxgiOutput => *iid == [0xdb,0xee,0x02,0xae,0x35,0xc7,0x90,0x46,0x8d,0x52,0x5a,0x8d,0xc2,2,0x13,0xaa],
        ComVtableKind::DxgiAdapter => *iid == IID_IDXGIADAPTER || *iid == IID_IDXGIADAPTER1,
        ComVtableKind::D3d11Device => *iid == IID_ID3D11DEVICE,
        ComVtableKind::D3d11DeviceContext => *iid == IID_ID3D11DEVICECONTEXT,
        ComVtableKind::DxgiSwapChain => *iid == IID_IDXGISWAPCHAIN,
        ComVtableKind::Texture2D => *iid==IID_TEXTURE,
        ComVtableKind::RenderView => *iid==IID_RTV,
        ComVtableKind::Malloc => *iid == IID_IMALLOC,
    }
}

fn stream_seek_pos(cur_pos: usize, len: usize, move_off: i64, origin: u32) -> Option<usize> {
    let base: i128 = match origin {
        0 => 0,
        1 => cur_pos as i128,
        2 => len as i128,
        _ => return None,
    };
    let next = base + (move_off as i128);
    if next < 0 || next > usize::MAX as i128 { None } else { Some(next as usize) }
}

fn overlapped_status_to_win32(status: u32) -> u32 {
    if status == STATUS_IO_DEVICE_ERROR { return ERROR_IO_DEVICE; }
    match status {
        0 => 0,
        STATUS_PENDING => ERROR_IO_INCOMPLETE,
        STATUS_CANCELLED => ERROR_OPERATION_ABORTED,
        STATUS_END_OF_FILE => ERROR_HANDLE_EOF,
        STATUS_INVALID_HANDLE => ERROR_INVALID_HANDLE,
        STATUS_INVALID_PARAMETER => ERROR_INVALID_PARAMETER,
        STATUS_ACCESS_DENIED => ERROR_ACCESS_DENIED,
        _ => ERROR_INVALID_PARAMETER,
    }
}

fn alloc_com_thunk(p: &Process, method: &str) -> Result<u64, i64> {
    with(p, |s| {
        let slot = if let Some(idx) = s.imports.iter().position(|(d, n)| d == "__com" && n == method) {
            idx
        } else if s.imports.len() < s.cap {
            s.imports.push((String::from("__com"), String::from(method)));
            s.imports.len() - 1
        } else {
            return Err(ENOMEM);
        };
        Ok(s.tbase + (slot as u64) * 16)
    })
}

fn ensure_com_vtable(p: &Process, kind: ComVtableKind) -> Result<u64, i64> {
    let cached = with(p, |s| s.com_vtables[kind as usize]);
    if cached != 0 { return Ok(cached); }
    let methods: &[&str] = match kind {
        ComVtableKind::Unknown => &["IUnknown_QueryInterface", "IUnknown_AddRef", "IUnknown_Release"],
        ComVtableKind::ClassFactory => &[
            "IUnknown_QueryInterface", "IUnknown_AddRef", "IUnknown_Release",
            "IClassFactory_CreateInstance", "IClassFactory_LockServer",
        ],
        ComVtableKind::Dispatch => &[
            "IUnknown_QueryInterface", "IUnknown_AddRef", "IUnknown_Release",
            "IDispatch_GetTypeInfoCount", "IDispatch_GetTypeInfo", "IDispatch_GetIDsOfNames", "IDispatch_Invoke",
        ],
        ComVtableKind::Stream => &[
            "IUnknown_QueryInterface", "IUnknown_AddRef", "IUnknown_Release",
            "IStream_Read", "IStream_Write", "IStream_Seek", "IStream_SetSize",
            "IStream_CopyTo", "IStream_Commit", "IStream_Revert",
            "IStream_LockRegion", "IStream_UnlockRegion", "IStream_Stat", "IStream_Clone",
        ],
        ComVtableKind::PersistFile => &[
            "IUnknown_QueryInterface", "IUnknown_AddRef", "IUnknown_Release",
            "IPersist_GetClassID", "IPersistFile_IsDirty", "IPersistFile_Load",
            "IPersistFile_Save", "IPersistFile_SaveCompleted", "IPersistFile_GetCurFile",
        ],
        ComVtableKind::DesktopFolder => &[
            "IUnknown_QueryInterface", "IUnknown_AddRef", "IUnknown_Release",
            "IShellFolder_ParseDisplayName", "IShellFolder_EnumObjects", "IShellFolder_BindToObject",
            "IShellFolder_BindToStorage", "IShellFolder_CompareIDs", "IShellFolder_CreateViewObject",
            "IShellFolder_GetAttributesOf", "IShellFolder_GetUIObjectOf", "IShellFolder_GetDisplayNameOf",
            "IShellFolder_SetNameOf",
        ],
        ComVtableKind::DxgiFactory => &[
            "IUnknown_QueryInterface", "IUnknown_AddRef", "IUnknown_Release",
            "IDXGIObject_SetPrivateData", "IDXGIObject_SetPrivateDataInterface",
            "IDXGIObject_GetPrivateData", "IDXGIObject_GetParent",
            "IDXGIFactory_EnumAdapters", "IDXGIFactory_MakeWindowAssociation",
            "IDXGIFactory_GetWindowAssociation", "IDXGIFactory_CreateSwapChain",
            "IDXGIFactory_CreateSoftwareAdapter",
            "IDXGIFactory1_EnumAdapters1", "IDXGIFactory1_IsCurrent",
        ],
        ComVtableKind::DxgiOutput => &[
            "IUnknown_QueryInterface","IUnknown_AddRef","IUnknown_Release",
            "IDXGIObject_SetPrivateData","IDXGIObject_SetPrivateDataInterface",
            "IDXGIObject_GetPrivateData","IDXGIObject_GetParent",
            "IDXGIOutput_GetDesc","IDXGIOutput_GetDisplayModeList","IDXGIOutput_FindClosestMatchingMode",
            "Output_Unsupported","Output_Unsupported","Output_Unsupported","Output_Unsupported",
            "Output_Unsupported","Output_Unsupported","Output_Unsupported","Output_Unsupported","Output_Unsupported",
        ],
        ComVtableKind::DxgiAdapter => &[
            "IUnknown_QueryInterface", "IUnknown_AddRef", "IUnknown_Release",
            "IDXGIObject_SetPrivateData", "IDXGIObject_SetPrivateDataInterface",
            "IDXGIObject_GetPrivateData", "IDXGIObject_GetParent",
            "IDXGIAdapter_EnumOutputs", "IDXGIAdapter_GetDesc",
            "IDXGIAdapter_CheckInterfaceSupport", "IDXGIAdapter1_GetDesc1",
        ],
        ComVtableKind::D3d11Device => &[
            "IUnknown_QueryInterface", "IUnknown_AddRef", "IUnknown_Release",
            "ID3D11Device_CreateBuffer", "ID3D11Device_Stub", "ID3D11Device_CreateTexture2D",
            "ID3D11Device_Stub", "ID3D11Device_Stub", "ID3D11Device_Stub",
            "ID3D11Device_CreateRenderTargetView", "ID3D11Device_Stub", "ID3D11Device_CreateInputLayout",
            "ID3D11Device_CreateVertexShader", "ID3D11Device_Stub", "ID3D11Device_Stub",
            "ID3D11Device_CreatePixelShader", "ID3D11Device_Stub", "ID3D11Device_Stub",
            "ID3D11Device_Stub", "ID3D11Device_Stub", "ID3D11Device_Stub",
            "ID3D11Device_Stub", "ID3D11Device_Stub", "ID3D11Device_Stub",
            "ID3D11Device_Stub", "ID3D11Device_Stub", "ID3D11Device_Stub",
            "ID3D11Device_Stub", "ID3D11Device_Stub", "ID3D11Device_Stub",
            "ID3D11Device_Stub", "ID3D11Device_Stub", "ID3D11Device_Stub",
            "ID3D11Device_Stub", "ID3D11Device_Stub", "ID3D11Device_Stub",
            "ID3D11Device_Stub", "ID3D11Device_GetFeatureLevel", "ID3D11Device_GetCreationFlags",
            "ID3D11Device_GetDeviceRemovedReason", "ID3D11Device_GetImmediateContext",
            "ID3D11Device_Stub", "ID3D11Device_Stub",
        ],
        ComVtableKind::D3d11DeviceContext => &[
            "IUnknown_QueryInterface", "IUnknown_AddRef", "IUnknown_Release",
            "ID3D11DeviceContext_GetDevice", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_PSSetShader", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_VSSetShader", "ID3D11DeviceContext_DrawIndexed", "ID3D11DeviceContext_Draw", "ID3D11DeviceContext_Map",
            "ID3D11DeviceContext_Unmap", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_IASetInputLayout", "ID3D11DeviceContext_IASetVertexBuffers",
            "ID3D11DeviceContext_IASetIndexBuffer", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_IASetPrimitiveTopology", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_OMSetRenderTargets", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_RSSetViewports", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_CopyResource", "ID3D11DeviceContext_UpdateSubresource", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_ClearRenderTargetView",
            "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub",
            "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_Stub", "ID3D11DeviceContext_ClearState",
            "ID3D11DeviceContext_Flush",
        ],
        ComVtableKind::DxgiSwapChain => &[
            "IUnknown_QueryInterface", "IUnknown_AddRef", "IUnknown_Release",
            "IDXGIObject_SetPrivateData", "IDXGIObject_SetPrivateDataInterface",
            "IDXGIObject_GetPrivateData", "IDXGIObject_GetParent",
            "IDXGISwapChain_GetDevice", "IDXGISwapChain_Present", "IDXGISwapChain_GetBuffer",
            "IDXGISwapChain_SetFullscreenState", "IDXGISwapChain_GetFullscreenState",
            "IDXGISwapChain_GetDesc", "IDXGISwapChain_ResizeBuffers", "IDXGISwapChain_ResizeTarget",
            "IDXGISwapChain_GetContainingOutput", "IDXGISwapChain_GetFrameStatistics",
            "IDXGISwapChain_GetLastPresentCount",
        ],
        ComVtableKind::VertexShader | ComVtableKind::PixelShader | ComVtableKind::InputLayout => &[
            "IUnknown_QueryInterface","IUnknown_AddRef","IUnknown_Release","ID3D11InputLayout_GetDevice",
            "Resource_Unsupported","Resource_Unsupported","Resource_Unsupported"],
        ComVtableKind::VertexBuffer => &[
            "IUnknown_QueryInterface","IUnknown_AddRef","IUnknown_Release","ID3D11Buffer_GetDevice",
            "Resource_Unsupported","Resource_Unsupported","Resource_Unsupported","ID3D11Buffer_GetType",
            "Resource_Unsupported","Resource_Unsupported","ID3D11Buffer_GetDesc"],
        ComVtableKind::Texture2D => &[
            "IUnknown_QueryInterface","IUnknown_AddRef","IUnknown_Release","ID3D11Resource_GetDevice",
            "Resource_Unsupported","Resource_Unsupported","Resource_Unsupported","ID3D11Resource_GetType",
            "Resource_Unsupported","Resource_Unsupported","ID3D11Texture2D_GetDesc"],
        ComVtableKind::RenderView => &[
            "IUnknown_QueryInterface","IUnknown_AddRef","IUnknown_Release","ID3D11Resource_GetDevice",
            "Resource_Unsupported","Resource_Unsupported","Resource_Unsupported","ID3D11View_GetResource","ID3D11View_GetDesc"],
        ComVtableKind::Malloc => &[
            "IUnknown_QueryInterface", "IUnknown_AddRef", "IUnknown_Release",
            "IMalloc_Alloc", "IMalloc_Realloc", "IMalloc_Free",
            "IMalloc_GetSize", "IMalloc_DidAlloc", "IMalloc_HeapMinimize",
        ],
    };
    let mut raw = Vec::with_capacity(methods.len() * 8);
    for m in methods {
        raw.extend_from_slice(&alloc_com_thunk(p, m)?.to_le_bytes());
    }
    let vtbl = heap_alloc(p, raw.len() as u64, false)?;
    if vtbl == 0 { return Err(ENOMEM); }
    if let Err(e) = copy_out(p, vtbl, &raw) {
        heap_free(p, vtbl);
        return Err(e);
    }
    with(p, |s| s.com_vtables[kind as usize] = vtbl);
    Ok(vtbl)
}

fn alloc_com_object(p: &Process, kind: ComObjectKind) -> Result<u64, i64> {
    let vt_kind = match &kind {
        ComObjectKind::Unknown { .. } => ComVtableKind::Unknown,
        ComObjectKind::ClassFactory { .. } => ComVtableKind::ClassFactory,
        ComObjectKind::Dispatch { .. } => ComVtableKind::Dispatch,
        ComObjectKind::Stream { .. } => ComVtableKind::Stream,
        ComObjectKind::PersistFile { .. } => ComVtableKind::PersistFile,
        ComObjectKind::DesktopFolder => ComVtableKind::DesktopFolder,
        ComObjectKind::DxgiFactory => ComVtableKind::DxgiFactory,
        ComObjectKind::DxgiAdapter => ComVtableKind::DxgiAdapter,
        ComObjectKind::DxgiOutput => ComVtableKind::DxgiOutput,
        ComObjectKind::VertexBuffer{..} => ComVtableKind::VertexBuffer,
        ComObjectKind::InputLayout{..} => ComVtableKind::InputLayout,
        ComObjectKind::Shader{pixel,..}=>if *pixel {ComVtableKind::PixelShader}else{ComVtableKind::VertexShader},
        ComObjectKind::D3d11Device { .. } => ComVtableKind::D3d11Device,
        ComObjectKind::D3d11DeviceContext { .. } => ComVtableKind::D3d11DeviceContext,
        ComObjectKind::DxgiSwapChain { .. } => ComVtableKind::DxgiSwapChain,
        ComObjectKind::BackBuffer{view,..}=>if *view{ComVtableKind::RenderView}else{ComVtableKind::Texture2D},
        ComObjectKind::Malloc => ComVtableKind::Malloc,
    };
    let vtbl = ensure_com_vtable(p, vt_kind)?;
    let obj_ptr = heap_alloc(p, 8, false)?;
    if obj_ptr == 0 { return Err(ENOMEM); }
    if let Err(e) = put64(p, obj_ptr, vtbl) {
        heap_free(p, obj_ptr);
        return Err(e);
    }
    with(p, |s| s.com_objects.insert(obj_ptr, ComObject { ref_count: 1, kind }));
    Ok(obj_ptr)
}

pub(crate) fn dxgi_fullscreen(s:&State, window:u64)->bool {
    s.com_objects.values().any(|o| matches!(&o.kind,
        ComObjectKind::DxgiSwapChain{hwnd,fullscreen:true,..} if *hwnd==window))
}

fn com_vtable_dispatch(p: &Arc<Process>, f: &TrapFrame, name: &str, a: [u64; 4]) -> Result<u64, i64> {
    let this = a[0];
    match name {
        method if method.starts_with("IShellFolder_") => {
            if !with(p, |s| matches!(s.com_objects.get(&this).map(|o| &o.kind), Some(ComObjectKind::DesktopFolder))) {
                return Ok(E_POINTER as u64);
            }
            let folder = |ptr| -> Option<u32> {
                let item = copy_in(p, ptr, 8).ok()?;
                let id = item[4] as u32;
                (item[..4] == [6,0,b'H',b'K'] && item[5..] == [0,0,0] && shell_folder_supported(id)).then_some(id)
            };
            match method {
                "IShellFolder_GetDisplayNameOf" => {
                    if a[3] == 0 { return Ok(E_POINTER as u64); }
                    let Some(id) = folder(a[1]) else { return Ok(E_INVALIDARG as u64); };
                    let path = shell_folder_path(id);
                    let text = if a[2] & 0x8001 == 0x8000 { path } else { path.rsplit('\\').next().unwrap_or(path) };
                    let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
                    let ptr = heap_bytes(p, &bytes)?;
                    if ptr == 0 { return Ok(0x8007000e); }
                    // STRRET_WSTR, with the pointer aligned to 8 bytes on Win64.
                    let mut result = [0u8;16];
                    result[8..].copy_from_slice(&ptr.to_le_bytes());
                    if let Err(e) = copy_out(p,a[3],&result) { heap_free(p,ptr); return Err(e); }
                    Ok(0)
                }
                "IShellFolder_CompareIDs" if a[1] == 0 => {
                    let (Some(left), Some(right)) = (folder(a[2]),folder(a[3])) else { return Ok(E_INVALIDARG as u64); };
                    Ok(shell_folder_path(left).cmp(shell_folder_path(right)) as i16 as u16 as u64)
                }
                _ => Ok(E_NOTIMPL as u64),
            }
        }
        "IUnknown_QueryInterface" => {
            if a[2] == 0 { return Ok(E_POINTER as u64); }
            put64(p, a[2], 0)?;
            if a[1] == 0 { return Ok(E_INVALIDARG as u64); }
            let raw = copy_in(p, a[1], 16)?;
            let iid: [u8; 16] = raw.try_into().unwrap();
            let ok = with(p, |s| {
                let Some(obj) = s.com_objects.get_mut(&this) else { return false; };
                let vt_kind = match &obj.kind {
                    ComObjectKind::Unknown { .. } => ComVtableKind::Unknown,
                    ComObjectKind::ClassFactory { .. } => ComVtableKind::ClassFactory,
                    ComObjectKind::Dispatch { .. } => ComVtableKind::Dispatch,
                    ComObjectKind::Stream { .. } => ComVtableKind::Stream,
                    ComObjectKind::PersistFile { .. } => ComVtableKind::PersistFile,
        ComObjectKind::DesktopFolder => ComVtableKind::DesktopFolder,
        ComObjectKind::DxgiFactory => ComVtableKind::DxgiFactory,
        ComObjectKind::DxgiAdapter => ComVtableKind::DxgiAdapter,
        ComObjectKind::DxgiOutput => ComVtableKind::DxgiOutput,
        ComObjectKind::VertexBuffer{..} => ComVtableKind::VertexBuffer,
        ComObjectKind::InputLayout{..} => ComVtableKind::InputLayout,
        ComObjectKind::Shader{pixel,..}=>if *pixel {ComVtableKind::PixelShader}else{ComVtableKind::VertexShader},
        ComObjectKind::D3d11Device { .. } => ComVtableKind::D3d11Device,
        ComObjectKind::D3d11DeviceContext { .. } => ComVtableKind::D3d11DeviceContext,
        ComObjectKind::DxgiSwapChain { .. } => ComVtableKind::DxgiSwapChain,
        ComObjectKind::BackBuffer{view,..}=>if *view{ComVtableKind::RenderView}else{ComVtableKind::Texture2D},
        ComObjectKind::Malloc => ComVtableKind::Malloc,
                };
                if com_supports_iid(vt_kind, &iid) {
                    obj.ref_count = obj.ref_count.saturating_add(1);
                    true
                } else {
                    false
                }
            });
            if ok { put64(p, a[2], this)?; Ok(0) } else { Ok(E_NOINTERFACE as u64) }
        }
        "IUnknown_AddRef" => {
            let rc = with(p, |s| s.com_objects.get_mut(&this).map(|o| { o.ref_count = o.ref_count.saturating_add(1); o.ref_count }).unwrap_or(0));
            Ok(rc as u64)
        }
        "IUnknown_Release" => {
            let (rc, free_hg, restore) = with(p, |s| {
                let Some(obj) = s.com_objects.get_mut(&this) else { return (0, 0, false); };
                obj.ref_count = obj.ref_count.saturating_sub(1);
                if obj.ref_count == 0 {
                    let restore=matches!(&obj.kind,ComObjectKind::DxgiSwapChain{fullscreen:true,..});
                    let removed = s.com_objects.remove(&this);
                    let hg = match removed.map(|o| o.kind) {
                        Some(ComObjectKind::Stream { hglobal, delete_on_release: true, .. }) => hglobal,
                        Some(ComObjectKind::VertexBuffer{bytes,..}) => core::mem::take(&mut bytes.lock().mapped),
                        _ => 0,
                    };
                    (0, hg, restore)
                } else {
                    (obj.ref_count, 0, false)
                }
            });
            if restore {crate::win_user::publish(p)}
            if rc == 0 {
                heap_free(p, this);
                if free_hg != 0 { heap_free(p, free_hg); }
            }
            Ok(rc as u64)
        }
        "IClassFactory_CreateInstance" => {
            if a[3] == 0 { return Ok(E_POINTER as u64); }
            put64(p, a[3], 0)?;
            if a[1] != 0 { return Ok(CLASS_E_NOAGGREGATION as u64); }
            if a[2] == 0 { return Ok(E_INVALIDARG as u64); }
            let Some(target_clsid) = with(p, |s| match s.com_objects.get(&this).map(|o| &o.kind) {
                Some(ComObjectKind::ClassFactory { target_clsid, .. }) => Some(*target_clsid),
                _ => None,
            }) else { return Ok(E_FAIL as u64); };
            let raw = copy_in(p, a[2], 16)?;
            let iid: [u8; 16] = raw.try_into().unwrap();
            let kind = if iid == IID_IUNKNOWN {
                ComObjectKind::Unknown { clsid: target_clsid }
            } else if iid == IID_IDISPATCH {
                ComObjectKind::Dispatch { clsid: target_clsid, dispids: BTreeMap::new() }
            } else if iid == IID_ISTREAM || iid == IID_ISEQUENTIALSTREAM {
                ComObjectKind::Stream { data: Vec::new(), pos: 0, hglobal: 0, delete_on_release: false }
            } else if iid == IID_IPERSISTFILE || iid == IID_IPERSIST {
                ComObjectKind::PersistFile { clsid: target_clsid, cur_file: None, dirty: false }
            } else if iid == IID_ICLASSFACTORY {
                ComObjectKind::ClassFactory { target_clsid, lock_count: 0 }
            } else {
                return Ok(E_NOINTERFACE as u64);
            };
            let obj = match alloc_com_object(p, kind) { Ok(o) => o, Err(_) => return Ok(E_OUTOFMEMORY as u64) };
            put64(p, a[3], obj)?;
            Ok(0)
        }
        "IClassFactory_LockServer" => {
            let lock = a[1] as u32 != 0;
            let ok = with(p, |s| {
                if let Some(ComObject { kind: ComObjectKind::ClassFactory { lock_count, .. }, .. }) = s.com_objects.get_mut(&this) {
                    if lock { *lock_count = lock_count.saturating_add(1); } else { *lock_count = lock_count.saturating_sub(1); }
                    true
                } else { false }
            });
            Ok(if ok { 0 } else { E_FAIL as u64 })
        }
        "IDispatch_GetTypeInfoCount" => {
            if a[1] == 0 { return Ok(E_POINTER as u64); }
            put32(p, a[1], 0)?;
            Ok(0)
        }
        "IDispatch_GetTypeInfo" => {
            if a[3] != 0 { put64(p, a[3], 0)?; }
            Ok(TYPE_E_ELEMENTNOTFOUND as u64)
        }
        "IDispatch_GetIDsOfNames" => {
            let rgsz_names = a[2];
            let c_names = a[3] as u32;
            let rg_dispid = arg(p, f, 5)?;
            if rgsz_names == 0 || rg_dispid == 0 { return Ok(E_POINTER as u64); }
            if c_names == 0 { return Ok(0); }
            let mut all_found = true;
            for i in 0..(c_names.min(64) as u64) {
                let np = get64(p, rgsz_names + i * 8)?;
                let dispid = if np == 0 { None } else {
                    let sname = cstr(p, np, true)?;
                    with(p, |s| match s.com_objects.get(&this).map(|o| &o.kind) {
                        Some(ComObjectKind::Dispatch { dispids, .. }) => dispids.get(&sname).copied(),
                        _ => None,
                    })
                };
                if let Some(id) = dispid {
                    put32(p, rg_dispid + i * 4, id as u32)?;
                } else {
                    put32(p, rg_dispid + i * 4, (-1i32) as u32)?;
                    all_found = false;
                }
            }
            Ok(if all_found { 0 } else { DISP_E_UNKNOWNNAME as u64 })
        }
        "IDispatch_Invoke" => Ok(DISP_E_MEMBERNOTFOUND as u64),
        "IStream_Read" => {
            let (pv, cb, pcb_read) = (a[1], a[2] as u32 as usize, a[3]);
            if cb > 0 && pv == 0 { return Ok(STG_E_INVALIDPOINTER as u64); }
            let chunk = with(p, |s| {
                let Some(ComObject { kind: ComObjectKind::Stream { data, pos, .. }, .. }) = s.com_objects.get_mut(&this) else { return None; };
                let avail = data.len().saturating_sub(*pos);
                let n = cb.min(avail);
                let out = data[*pos..*pos + n].to_vec();
                *pos += n;
                Some(out)
            });
            let Some(chunk) = chunk else { return Ok(E_FAIL as u64); };
            if !chunk.is_empty() { copy_out(p, pv, &chunk)?; }
            if pcb_read != 0 { put32(p, pcb_read, chunk.len() as u32)?; }
            Ok(if chunk.len() == cb { 0 } else { 1 }) // S_OK or S_FALSE
        }
        "IStream_Write" => {
            let (pv, cb, pcb_written) = (a[1], a[2] as u32 as usize, a[3]);
            if cb > 0 && pv == 0 { return Ok(STG_E_INVALIDPOINTER as u64); }
            if cb > (64 << 20) { return Ok(STG_E_MEDIUMFULL as u64); }
            let bytes = if cb > 0 { copy_in(p, pv, cb as u64)? } else { Vec::new() };
            let ok = with(p, |s| {
                let Some(ComObject { kind: ComObjectKind::Stream { data, pos, .. }, .. }) = s.com_objects.get_mut(&this) else { return false; };
                let end = pos.saturating_add(bytes.len());
                if end > data.len() { data.resize(end, 0); }
                data[*pos..end].copy_from_slice(&bytes);
                *pos = end;
                true
            });
            if !ok { return Ok(E_FAIL as u64); }
            if pcb_written != 0 { put32(p, pcb_written, bytes.len() as u32)?; }
            Ok(0)
        }
        "IStream_Seek" => {
            let (move_off, origin, plib_new) = (a[1] as i64, a[2] as u32, a[3]);
            let res = with(p, |s| {
                let Some(ComObject { kind: ComObjectKind::Stream { data, pos, .. }, .. }) = s.com_objects.get_mut(&this) else { return Err(E_FAIL); };
                let Some(next) = stream_seek_pos(*pos, data.len(), move_off, origin) else { return Err(STG_E_INVALIDFUNCTION); };
                *pos = next;
                Ok(next as u64)
            });
            match res {
                Ok(new_pos) => { if plib_new != 0 { put64(p, plib_new, new_pos)?; } Ok(0) }
                Err(hr) => Ok(hr as u64),
            }
        }
        "IStream_SetSize" => {
            let new_size = a[1];
            if new_size > (64 << 20) { return Ok(STG_E_MEDIUMFULL as u64); }
            let ok = with(p, |s| {
                let Some(ComObject { kind: ComObjectKind::Stream { data, .. }, .. }) = s.com_objects.get_mut(&this) else { return false; };
                data.resize(new_size as usize, 0);
                true
            });
            Ok(if ok { 0 } else { E_FAIL as u64 })
        }
        "IStream_CopyTo" => {
            let (pstm, cb, pcb_read, pcb_written) = (a[1], a[2] as usize, a[3], arg(p, f, 4)?);
            if pstm == 0 { return Ok(STG_E_INVALIDPOINTER as u64); }
            let copied = with(p, |s| {
                let chunk = {
                    let Some(ComObject { kind: ComObjectKind::Stream { data, pos, .. }, .. }) = s.com_objects.get_mut(&this) else { return Err(E_FAIL); };
                    let avail = data.len().saturating_sub(*pos);
                    let n = cb.min(avail);
                    let out = data[*pos..*pos + n].to_vec();
                    *pos += n;
                    out
                };
                if let Some(ComObject { kind: ComObjectKind::Stream { data, pos, .. }, .. }) = s.com_objects.get_mut(&pstm) {
                    let end = pos.saturating_add(chunk.len());
                    if end > data.len() { data.resize(end, 0); }
                    data[*pos..end].copy_from_slice(&chunk);
                    *pos = end;
                    Ok(chunk.len() as u64)
                } else {
                    Err(E_NOTIMPL)
                }
            });
            match copied {
                Ok(n) => {
                    if pcb_read != 0 { put64(p, pcb_read, n)?; }
                    if pcb_written != 0 { put64(p, pcb_written, n)?; }
                    Ok(0)
                }
                Err(hr) => Ok(hr as u64),
            }
        }
        "IStream_Commit" | "IStream_Revert" => Ok(0),
        "IStream_LockRegion" | "IStream_UnlockRegion" => Ok(STG_E_INVALIDFUNCTION as u64),
        "IStream_Stat" => {
            if a[1] == 0 { return Ok(STG_E_INVALIDPOINTER as u64); }
            let Some(len) = with(p, |s| match s.com_objects.get(&this).map(|o| &o.kind) {
                Some(ComObjectKind::Stream { data, .. }) => Some(data.len() as u64),
                _ => None,
            }) else { return Ok(E_FAIL as u64); };
            let mut stat = [0u8; 80];
            if a[2] as u32 & 1 == 0 {
                let name_u16: Vec<u8> = "HGlobalStream".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
                let name_ptr = heap_bytes(p, &name_u16)?;
                stat[0..8].copy_from_slice(&name_ptr.to_le_bytes());
            }
            stat[8..12].copy_from_slice(&2u32.to_le_bytes()); // STGTY_STREAM
            stat[16..24].copy_from_slice(&len.to_le_bytes());
            copy_out(p, a[1], &stat)?;
            Ok(0)
        }
        "IStream_Clone" => {
            if a[1] == 0 { return Ok(STG_E_INVALIDPOINTER as u64); }
            put64(p, a[1], 0)?;
            let cloned = with(p, |s| match s.com_objects.get(&this).map(|o| &o.kind) {
                Some(ComObjectKind::Stream { data, pos, .. }) => Some(ComObjectKind::Stream {
                    data: data.clone(), pos: *pos, hglobal: 0, delete_on_release: false,
                }),
                _ => None,
            });
            let Some(kind) = cloned else { return Ok(E_FAIL as u64); };
            let obj = match alloc_com_object(p, kind) { Ok(o) => o, Err(_) => return Ok(E_OUTOFMEMORY as u64) };
            put64(p, a[1], obj)?;
            Ok(0)
        }
        "IPersist_GetClassID" => {
            if a[1] == 0 { return Ok(E_POINTER as u64); }
            let clsid = with(p, |s| match s.com_objects.get(&this).map(|o| &o.kind) {
                Some(ComObjectKind::PersistFile { clsid, .. })
                | Some(ComObjectKind::Unknown { clsid })
                | Some(ComObjectKind::Dispatch { clsid, .. }) => Some(*clsid),
                Some(ComObjectKind::ClassFactory { target_clsid, .. }) => Some(*target_clsid),
                _ => None,
            });
            let Some(clsid) = clsid else { return Ok(E_FAIL as u64); };
            copy_out(p, a[1], &clsid)?;
            Ok(0)
        }
        "IPersistFile_IsDirty" => {
            let dirty = with(p, |s| matches!(s.com_objects.get(&this).map(|o| &o.kind), Some(ComObjectKind::PersistFile { dirty: true, .. })));
            Ok(if dirty { 0 } else { 1 }) // S_OK if dirty, S_FALSE if clean
        }
        "IPersistFile_Load" => {
            if a[1] == 0 { return Ok(E_INVALIDARG as u64); }
            let path = cstr(p, a[1], true)?;
            let ok = with(p, |s| {
                if let Some(ComObject { kind: ComObjectKind::PersistFile { cur_file, dirty, .. }, .. }) = s.com_objects.get_mut(&this) {
                    *cur_file = Some(path);
                    *dirty = false;
                    true
                } else { false }
            });
            Ok(if ok { 0 } else { E_FAIL as u64 })
        }
        "IPersistFile_Save" => {
            let new_path = if a[1] != 0 { Some(cstr(p, a[1], true)?) } else { None };
            let remember = a[2] as u32 != 0;
            let hr = with(p, |s| {
                let Some(ComObject { kind: ComObjectKind::PersistFile { cur_file, dirty, .. }, .. }) = s.com_objects.get_mut(&this) else { return E_FAIL; };
                if let Some(np) = new_path {
                    if remember { *cur_file = Some(np); *dirty = false; }
                    0
                } else if cur_file.is_some() {
                    *dirty = false;
                    0
                } else {
                    E_FAIL
                }
            });
            Ok(hr as u64)
        }
        "IPersistFile_SaveCompleted" => {
            let new_path = if a[1] != 0 { Some(cstr(p, a[1], true)?) } else { None };
            let ok = with(p, |s| {
                if let Some(ComObject { kind: ComObjectKind::PersistFile { cur_file, dirty, .. }, .. }) = s.com_objects.get_mut(&this) {
                    if let Some(np) = new_path { *cur_file = Some(np); }
                    *dirty = false;
                    true
                } else { false }
            });
            Ok(if ok { 0 } else { E_FAIL as u64 })
        }
        "IPersistFile_GetCurFile" => {
            if a[1] == 0 { return Ok(E_POINTER as u64); }
            put64(p, a[1], 0)?;
            let cur = with(p, |s| match s.com_objects.get(&this).map(|o| &o.kind) {
                Some(ComObjectKind::PersistFile { cur_file, .. }) => Some(cur_file.clone()),
                _ => None,
            });
            let Some(cur) = cur else { return Ok(E_FAIL as u64); };
            let Some(path) = cur else { return Ok(1); }; // S_FALSE
            let raw: Vec<u8> = path.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
            let ptr = heap_bytes(p, &raw)?;
            if ptr == 0 { return Ok(E_OUTOFMEMORY as u64); }
            put64(p, a[1], ptr)?;
            Ok(0)
        }
        "IDXGIObject_SetPrivateData" | "IDXGIObject_SetPrivateDataInterface" | "IDXGIObject_GetParent" => Ok(0),
        "IDXGIObject_GetPrivateData" => Ok(0x887A_0002), // DXGI_ERROR_NOT_FOUND
        "IDXGIFactory_EnumAdapters" | "IDXGIFactory1_EnumAdapters1" => {
            let idx = a[1] as u32;
            let pp_adapter = a[2];
            if pp_adapter == 0 { return Ok(E_INVALIDARG as u64); }
            put64(p, pp_adapter, 0)?;
            if idx > 0 { return Ok(0x887A_0002); } // DXGI_ERROR_NOT_FOUND
            let obj = alloc_com_object(p, ComObjectKind::DxgiAdapter)?;
            put64(p, pp_adapter, obj)?;
            Ok(0)
        }
        "IDXGIFactory_MakeWindowAssociation" | "IDXGIFactory_GetWindowAssociation" => Ok(0),
        "IDXGIFactory1_IsCurrent" => Ok(1),
        "IDXGIFactory_CreateSwapChain" => {
            let dev_ptr = a[1];
            let p_desc = a[2];
            let pp_sc = a[3];
            if pp_sc == 0 { return Ok(E_INVALIDARG as u64); }
            put64(p, pp_sc, 0)?;
            let (w, h) = if p_desc != 0 {
                (get32(p, p_desc)?.clamp(1, 4096), get32(p, p_desc + 4)?.clamp(1, 4096))
            } else { (640, 480) };
            if !with(p,|s|matches!(s.com_objects.get(&dev_ptr).map(|o|&o.kind),Some(ComObjectKind::D3d11Device{..}))){
                return Ok(E_INVALIDARG as u64)
            }
            if p_desc==0 || get32(p,p_desc+16)?!=28 || get32(p,p_desc+28)?!=1{return Ok(E_INVALIDARG as u64)}
            // Independent swapchain images; a second window must not alias the first.
            let ad=hkos_kernel::vulkan_icd::DxgiD3dAdapter::new(w,h,
                hkos_kernel::vulkan_icd::VkFormat::R8G8B8A8Unorm,
                hkos_kernel::vulkan_icd::D3dFeatureLevel::Level11_0).map_err(|_|ENOMEM)?;
            let adapter=Arc::new(crate::sync::SpinLock::new(ad));
            let hwnd=if p_desc!=0{get64(p,p_desc.checked_add(48).ok_or(crate::syscall::EFAULT)?)?}else{0};
            let sc = alloc_com_object(p, ComObjectKind::DxgiSwapChain { hwnd,presents:0,fullscreen:false,adapter, device_ptr: dev_ptr, width: w, height: h })?;
            put64(p, pp_sc, sc)?;
            Ok(0)
        }
        "IDXGIFactory_CreateSoftwareAdapter" => {
            if a[2] == 0 { return Ok(E_INVALIDARG as u64); }
            let obj = alloc_com_object(p, ComObjectKind::DxgiAdapter)?;
            put64(p, a[2], obj)?;
            Ok(0)
        }
        "IDXGIAdapter_EnumOutputs" | "IDXGISwapChain_GetContainingOutput" => {
            let enumerate=name=="IDXGIAdapter_EnumOutputs";
            let out=if enumerate {a[2]} else {a[1]};
            if out==0 {return Ok(E_INVALIDARG as u64)}
            put64(p,out,0)?;
            if enumerate && a[1] as u32 != 0 {return Ok(0x887a0002)}
            put64(p,out,alloc_com_object(p,ComObjectKind::DxgiOutput)?)?;
            Ok(0)
        }
        "IDXGIOutput_GetDesc" => {
            if a[1]==0 {return Ok(E_INVALIDARG as u64)}
            let (w,h)=crate::ui::fb::size().unwrap_or((1024,768));
            let mut desc=[0u8;96];
            for (dst,ch) in desc.chunks_exact_mut(2).zip(r"\\.\DISPLAY1".encode_utf16()) {
                dst.copy_from_slice(&ch.to_le_bytes());
            }
            desc[72..76].copy_from_slice(&(w as u32).to_le_bytes());
            desc[76..80].copy_from_slice(&(h as u32).to_le_bytes());
            desc[80]=1; // AttachedToDesktop
            desc[84]=1; // identity rotation
            desc[88]=1; // primary monitor
            copy_out(p,a[1],&desc)?;
            Ok(0)
        }
        "IDXGIOutput_GetDisplayModeList" | "IDXGIOutput_FindClosestMatchingMode" => {
            let list=name=="IDXGIOutput_GetDisplayModeList";
            let dest=if list {
                if a[3]==0 {return Ok(E_INVALIDARG as u64)}
                let out=arg(p,f,4)?;
                if a[1] as u32!=28 {put32(p,a[3],0)?;return Ok(0)}
                let short=out!=0 && get32(p,a[3])?==0;
                put32(p,a[3],1)?;
                if short {return Ok(0x887a0003)}
                if out==0 {return Ok(0)}
                out
            } else {
                if a[1]==0 || a[2]==0 {return Ok(E_INVALIDARG as u64)}
                let format=get32(p,a[1].checked_add(16).ok_or(crate::syscall::EFAULT)?)?;
                if format!=28 && !(format==0 && a[3]!=0) {return Ok(0x887a0002)}
                a[2]
            };
            let (w,h)=crate::ui::fb::size().unwrap_or((1024,768));
            let mut mode=[0u8;28];
            mode[..4].copy_from_slice(&(w as u32).to_le_bytes());
            mode[4..8].copy_from_slice(&(h as u32).to_le_bytes());
            mode[12]=1; // refresh rate unspecified
            mode[16]=28;
            copy_out(p,dest,&mode)?;
            Ok(0)
        }
        "Output_Unsupported"=>Ok(E_NOTIMPL as u64),
        "IDXGIAdapter_GetDesc" | "IDXGIAdapter1_GetDesc1" => {
            if a[1] == 0 { return Ok(E_INVALIDARG as u64); }
            let desc = dxgi_adapter_desc_bytes(name == "IDXGIAdapter1_GetDesc1");
            copy_out(p, a[1], &desc)?;
            Ok(0)
        }
        "IDXGIAdapter_CheckInterfaceSupport" => {
            if a[2] != 0 { put64(p, a[2], 1)?; }
            Ok(0)
        }
        "ID3D11Device_GetFeatureLevel" => {
            let fl = with(p, |s| match s.com_objects.get(&this).map(|o| &o.kind) {
                Some(ComObjectKind::D3d11Device { feature_level, .. }) => *feature_level,
                _ => 0xB000,
            });
            Ok(fl as u64)
        }
        "ID3D11Device_GetImmediateContext" => {
            if a[1] == 0 { return Ok(E_INVALIDARG as u64); }
            let ctx = with(p, |s| {
                let ctx_ptr = match s.com_objects.get(&this).map(|o| &o.kind) {
                    Some(ComObjectKind::D3d11Device { ctx_ptr, .. }) => *ctx_ptr,
                    _ => 0,
                };
                if ctx_ptr != 0 {
                    if let Some(c) = s.com_objects.get_mut(&ctx_ptr) {
                        c.ref_count = c.ref_count.saturating_add(1);
                    }
                }
                ctx_ptr
            });
            put64(p, a[1], ctx)?;
            Ok(0)
        }
        "Resource_Unsupported"=>Ok(E_NOTIMPL as u64),
        "IDXGISwapChain_GetBuffer" | "ID3D11Device_CreateRenderTargetView"=>{
            if a[3]==0{return Ok(E_POINTER as u64)}
            put64(p,a[3],0)?;
            let view=name=="ID3D11Device_CreateRenderTargetView";
            if !view {
                if a[1] as u32!=0 || a[2]==0{return Ok(E_INVALIDARG as u64)}
                if copy_in(p,a[2],16)?.as_slice()!=IID_TEXTURE{return Ok(E_NOINTERFACE as u64)}
            }else if a[2]!=0{return Ok(E_NOTIMPL as u64)}
            let source=with(p,|s|match &s.com_objects.get(&(if view{a[1]}else{this}))?.kind{
                ComObjectKind::DxgiSwapChain{adapter,device_ptr,..} if !view=>Some((*device_ptr,adapter.clone())),
                ComObjectKind::BackBuffer{adapter,device,view:false} if view && this==*device=>Some((*device,adapter.clone())),
                _=>None,
            });
            let Some((device,adapter))=source else{return Ok(E_INVALIDARG as u64)};
            let obj=alloc_com_object(p,ComObjectKind::BackBuffer{device,adapter,view})?;
            put64(p,a[3],obj)?;Ok(0)
        }
        "ID3D11Resource_GetDevice"|"ID3D11Resource_GetType"|"ID3D11Texture2D_GetDesc"|"ID3D11View_GetDesc"|"ID3D11View_GetResource"=>{
            let Some((device,adapter))=with(p,|s|match &s.com_objects.get(&this)?.kind{
                ComObjectKind::BackBuffer{device,adapter,..}=>Some((*device,adapter.clone())),_=>None,
            })else{return Ok(E_INVALIDARG as u64)};
            match name{
                "ID3D11Resource_GetDevice"=>{
                    let dev=with(p,|s|s.com_objects.get_mut(&device).map(|o|{o.ref_count=o.ref_count.saturating_add(1);device}).unwrap_or(0));
                    put64(p,a[1],dev)?;
                }
                "ID3D11Resource_GetType"=>put32(p,a[1],3)?,
                "ID3D11View_GetResource"=>put64(p,a[1],alloc_com_object(p,ComObjectKind::BackBuffer{device,adapter,view:false})?)?,
                _=>{
                    let (w,h)={let ad=adapter.lock();(ad.width,ad.height)};
                    let fields=if name=="ID3D11Texture2D_GetDesc"{vec![w,h,1,1,28,1,0,0,32,0,0]}else{vec![28u32,4,0,0,0]};
                    let bytes:Vec<u8>=fields.iter().flat_map(|x|x.to_le_bytes()).collect();
                    copy_out(p,a[1],&bytes)?;
                }
            }
            Ok(0)
        }
        "ID3D11InputLayout_GetDevice" => {
            let device=with(p,|s|{
                let (ComObjectKind::InputLayout{device,..}|ComObjectKind::Shader{device,..})=&s.com_objects.get(&this)?.kind else{return None};
                let id=*device;
                let obj=s.com_objects.get_mut(&id)?;
                obj.ref_count=obj.ref_count.saturating_add(1);
                Some(id)
            });
            put64(p,a[1],device.unwrap_or(0))?;
            Ok(0)
        }
        "ID3D11Device_CreateVertexShader" | "ID3D11Device_CreatePixelShader" => {
            let out=arg(p,f,4)?;
            if out!=0 {put64(p,out,0)?}
            if a[3]!=0 {return Ok(E_NOTIMPL as u64)}
            if a[1]==0 || !(32..=1048576).contains(&a[2]) {return Ok(E_INVALIDARG as u64)}
            let pixel=name=="ID3D11Device_CreatePixelShader";
            let code=copy_in(p,a[1],a[2])?;
            let Some(program)=hkos_kernel::vulkan_icd::DxbcProgram::decode(&code,pixel) else{return Ok(E_INVALIDARG as u64)};
            if out==0{return Ok(1)}
            let handle=alloc_com_object(p,ComObjectKind::Shader{device:this,pixel,program:Arc::new(program)})?;
            put64(p,out,handle)?;
            Ok(0)
        }
        "ID3D11Device_CreateInputLayout" => {
            let size=arg(p,f,4)?;
            let out=arg(p,f,5)?;
            if out!=0 {put64(p,out,0)?}
            if a[1]==0 || a[2] as u32!=2 || a[3]==0 || !(32..=1048576).contains(&size) {return Ok(E_INVALIDARG as u64)}
            let raw=copy_in(p,a[1],64)?;
            let mut elems=[(false,0,0);2];
            for (dst,e) in elems.iter_mut().zip(raw.chunks_exact(32)) {
                let field=|i:usize|u32::from_le_bytes(e[i..i+4].try_into().unwrap());
                if field(8)!=0 || field(16)!=0 || field(24)!=0 || field(28)!=0 {return Ok(E_NOTIMPL as u64)}
                let ptr=u64::from_le_bytes(e[..8].try_into().unwrap());
                if ptr==0 {return Ok(E_INVALIDARG as u64)}
                let semantic=cstr(p,ptr,false)?;
                let position=semantic.eq_ignore_ascii_case("POSITION");
                if !position && !semantic.eq_ignore_ascii_case("COLOR"){return Ok(E_NOTIMPL as u64)}
                *dst=(position,field(12),field(20));
            }
            let blob=copy_in(p,a[3],size)?;
            let Some(layout)=hkos_kernel::vulkan_icd::PositionColorLayout::from_dxbc(&blob,elems) else{return Ok(E_INVALIDARG as u64)};
            if out==0{return Ok(1)}
            let handle=alloc_com_object(p,ComObjectKind::InputLayout{device:this,layout})?;
            put64(p,out,handle)?;
            Ok(0)
        }
        "ID3D11Device_CreateBuffer" => {
            if a[3]!=0 {put64(p,a[3],0)?}
            if a[1]==0 {return Ok(E_INVALIDARG as u64)}
            let desc:[u8;24]=copy_in(p,a[1],24)?.try_into().unwrap();
            let word=|i:usize|u32::from_le_bytes(desc[i..i+4].try_into().unwrap());
            let size=word(0);
            let src=if a[2]==0 {0}else{get64(p,a[2])?};
            if size==0 || size>16*1024*1024 || (src==0 && (word(4)==1 || a[2]!=0)) {
                return Ok(E_INVALIDARG as u64)
            }
            if !matches!((word(4),word(12)),(0|1,0)|(2,0x10000)) ||
                !matches!(word(8),1|2) || word(16)!=0 {return Ok(E_NOTIMPL as u64)}
            if a[3]==0 {return Ok(1)}
            let initial=if src==0 {vec![0u8;size as usize]}else{copy_in(p,src,size as u64)?};
            let bytes=Arc::new(crate::sync::SpinLock::new(BufferStorage{data:Arc::new(initial),mapped:0}));
            let buffer=alloc_com_object(p,ComObjectKind::VertexBuffer{device:this,bytes,desc})?;
            put64(p,a[3],buffer)?;
            Ok(0)
        }
        "ID3D11Buffer_GetDesc" | "ID3D11Buffer_GetDevice" | "ID3D11Buffer_GetType" => {
            let Some((device,desc))=with(p,|s|match &s.com_objects.get(&this)?.kind{
                ComObjectKind::VertexBuffer{device,desc,..}=>Some((*device,*desc)),_=>None
            }) else{return Ok(E_INVALIDARG as u64)};
            match name {
                "ID3D11Buffer_GetDesc"=>copy_out(p,a[1],&desc)?,
                "ID3D11Buffer_GetType"=>put32(p,a[1],1)?,
                _=>{
                    let dev=with(p,|s|s.com_objects.get_mut(&device).map(|o|{o.ref_count=o.ref_count.saturating_add(1);device}).unwrap_or(0));
                    put64(p,a[1],dev)?;
                }
            }
            Ok(0)
        }
        "ID3D11Device_CreateTexture2D" => {
            if a[3] == 0 { return Ok(E_INVALIDARG as u64); }
            put64(p, a[3], 0)?;
            Ok(E_NOTIMPL as u64)
        }
        "ID3D11Device_GetCreationFlags" | "ID3D11Device_GetDeviceRemovedReason" => Ok(0),
        "ID3D11Device_Stub" => Ok(E_NOTIMPL as u64),
        "ID3D11DeviceContext_GetDevice" => {
            if a[1] == 0 { return Ok(E_INVALIDARG as u64); }
            let dev = with(p, |s| {
                let dev_ptr = match s.com_objects.get(&this).map(|o| &o.kind) {
                    Some(ComObjectKind::D3d11DeviceContext { device_ptr, .. }) => *device_ptr,
                    _ => 0,
                };
                if dev_ptr != 0 {
                    if let Some(d) = s.com_objects.get_mut(&dev_ptr) {
                        d.ref_count = d.ref_count.saturating_add(1);
                    }
                }
                dev_ptr
            });
            put64(p, a[1], dev)?;
            Ok(0)
        }
        "ID3D11DeviceContext_Map" | "ID3D11DeviceContext_Unmap" |
        "ID3D11DeviceContext_CopyResource" | "ID3D11DeviceContext_UpdateSubresource" |
        "ID3D11DeviceContext_ClearRenderTargetView" => {
            let clear=name=="ID3D11DeviceContext_ClearRenderTargetView";
            let lookup=|handle|with(p,|s|{
                let ComObjectKind::D3d11DeviceContext{device_ptr,..}=&s.com_objects.get(&this)?.kind else{return None};
                match &s.com_objects.get(&handle)?.kind{
                    ComObjectKind::VertexBuffer{device,bytes,desc} if device==device_ptr=>Some((bytes.clone(),desc[4])),
                    _=>None,
                }
            });
            if let Some((buffer,usage))=lookup(a[1]) {
                let size=buffer.lock().data.len();
                match name {
                    "ID3D11DeviceContext_Map"=>{
                        let out=arg(p,f,5)?;
                        if out==0 {return Ok(E_INVALIDARG as u64)}
                        copy_out(p,out,&[0;16])?;
                        let mode=a[3] as u32;
                        if usage!=2 || a[2] as u32!=0 || !matches!(mode,4|5) || arg(p,f,4)? as u32!=0 {
                            return Ok(E_INVALIDARG as u64)
                        }
                        let previous={
                            let b=buffer.lock();
                            if b.mapped!=0{return Ok(E_INVALIDARG as u64)}
                            b.data.clone()
                        };
                        let ptr=heap_alloc(p,size as u64,mode==4)?;
                        if ptr==0 {return Ok(0x8007000e)}
                        let mut result=[0u8;16];
                        result[..8].copy_from_slice(&ptr.to_le_bytes());
                        result[8..12].copy_from_slice(&(size as u32).to_le_bytes());
                        result[12..].copy_from_slice(&(size as u32).to_le_bytes());
                        let write=(||->Result<(),i64>{
                            if mode==5 {copy_out(p,ptr,&previous)?}
                            copy_out(p,out,&result)
                        })();
                        if let Err(e)=write {heap_free(p,ptr);return Err(e)}
                        let mut b=buffer.lock();
                        if b.mapped!=0 {
                            drop(b);heap_free(p,ptr);copy_out(p,out,&[0;16])?;
                            return Ok(E_INVALIDARG as u64)
                        }
                        b.mapped=ptr;
                    }
                    "ID3D11DeviceContext_Unmap"=>{
                        if a[2] as u32!=0 {return Ok(E_INVALIDARG as u64)}
                        let ptr=buffer.lock().mapped;
                        if ptr==0 {return Ok(E_INVALIDARG as u64)}
                        let next=copy_in(p,ptr,size as u64);
                        let mut b=buffer.lock();
                        if b.mapped!=ptr {return Ok(E_INVALIDARG as u64)}
                        b.mapped=0;
                        let result=next.map(|data|b.data=Arc::new(data));
                        drop(b);
                        heap_free(p,ptr);
                        result?;
                    }
                    "ID3D11DeviceContext_CopyResource"=>{
                        let Some((source,_))=lookup(a[2]) else{return Ok(E_INVALIDARG as u64)};
                        if usage!=0 || Arc::ptr_eq(&buffer,&source){return Ok(E_INVALIDARG as u64)}
                        let data={
                            let b=source.lock();
                            if b.mapped!=0 || b.data.len()!=size{return Ok(E_INVALIDARG as u64)}
                            b.data.clone()
                        };
                        buffer.lock().data=data;
                    }
                    "ID3D11DeviceContext_UpdateSubresource"=>{
                        if usage!=0 || a[2] as u32!=0{return Ok(E_INVALIDARG as u64)}
                        let (start,end)=if a[3]==0 {(0,size)} else {
                            let raw=copy_in(p,a[3],24)?;
                            let field=|i:usize|u32::from_le_bytes(raw[i..i+4].try_into().unwrap()) as usize;
                            if field(4)!=0 || field(8)!=0 || field(16)!=1 || field(20)!=1 {return Ok(E_INVALIDARG as u64)}
                            (field(0),field(12))
                        };
                        if end>size || start>=end{return Ok(E_INVALIDARG as u64)}
                        let patch=copy_in(p,arg(p,f,4)?,(end-start) as u64)?;
                        Arc::make_mut(&mut buffer.lock().data)[start..end].copy_from_slice(&patch);
                    }
                    _=>return Ok(E_INVALIDARG as u64),
                }
                return Ok(0)
            }
            if !clear && name!="ID3D11DeviceContext_UpdateSubresource" {return Ok(E_NOTIMPL as u64)}
            let Some(adapter)=with(p,|s|{
                let ComObjectKind::D3d11DeviceContext{device_ptr,..}=&s.com_objects.get(&this)?.kind else{return None};
                match &s.com_objects.get(&a[1])?.kind{
                    ComObjectKind::BackBuffer{adapter,device,view} if device==device_ptr && *view==clear=>Some(adapter.clone()),
                    _=>None
                }
            })else{return Ok(E_INVALIDARG as u64)};
            if clear{
                let raw=copy_in(p,a[2],16)?;
                let rgba=core::array::from_fn(|i|u32::from_le_bytes(raw[i*4..i*4+4].try_into().unwrap()));
                if !adapter.lock().clear_rgba_bits(rgba){return Ok(E_FAIL as u64)}
                return Ok(0)
            }
            if a[2]!=0{return Ok(E_INVALIDARG as u64)}
            let (w,h)={let ad=adapter.lock();(ad.width,ad.height)};
            let rect=if a[3]==0{[0,0,w,h]}else{
                let raw=copy_in(p,a[3],24)?;
                let field=|i:usize|u32::from_le_bytes(raw[i..i+4].try_into().unwrap());
                if field(8)!=0 || field(20)!=1{return Ok(E_INVALIDARG as u64)}
                [field(0),field(4),field(12),field(16)]
            };
            let [l,t,r,b]=rect;
            let pitch=arg(p,f,5)? as u32 as u64;
            if l>=r || t>=b || r>w || b>h || pitch<4*(r-l) as u64{return Ok(E_INVALIDARG as u64)}
            let size=pitch*(b-t-1) as u64+4*(r-l) as u64;
            if size>64*1024*1024{return Ok(E_INVALIDARG as u64)}
            let bytes=copy_in(p,arg(p,f,4)?,size)?;
            adapter.lock().update_rgba(rect,pitch as usize,&bytes);
            Ok(0)
        }
        "ID3D11DeviceContext_IASetVertexBuffers" | "ID3D11DeviceContext_OMSetRenderTargets"
        | "ID3D11DeviceContext_IASetPrimitiveTopology" | "ID3D11DeviceContext_RSSetViewports"
        | "ID3D11DeviceContext_VSSetShader" | "ID3D11DeviceContext_PSSetShader"
        | "ID3D11DeviceContext_IASetInputLayout" | "ID3D11DeviceContext_IASetIndexBuffer" | "ID3D11DeviceContext_ClearState" => {
            let Some((dev,mut state))=with(p,|s|match &s.com_objects.get(&this)?.kind{
                ComObjectKind::D3d11DeviceContext{device_ptr,bindings,..}=>Some((*device_ptr,bindings.clone())),_=>None
            }) else{return Ok(E_INVALIDARG as u64)};
            match name {
                "ID3D11DeviceContext_VSSetShader" | "ID3D11DeviceContext_PSSetShader"=>{
                    if a[3] as u32!=0 {return Ok(E_NOTIMPL as u64)}
                    let fragment=name=="ID3D11DeviceContext_PSSetShader";
                    let shader=with(p,|s|match &s.com_objects.get(&a[1])?.kind{
                        ComObjectKind::Shader{device,pixel,program} if *device==dev && *pixel==fragment=>Some(program.clone()),
                        _=>None,
                    });
                    if a[1]!=0 && shader.is_none(){return Ok(E_INVALIDARG as u64)}
                    if fragment {state.ps=shader}else{state.vs=shader}
                }
                "ID3D11DeviceContext_IASetInputLayout"=>{
                    state.layout=with(p,|s|match &s.com_objects.get(&a[1])?.kind{
                        ComObjectKind::InputLayout{device,layout} if *device==dev=>Some(*layout),_=>None,
                    });
                }
                "ID3D11DeviceContext_ClearState"=>state=DrawBindings::default(),
                "ID3D11DeviceContext_IASetPrimitiveTopology"=>state.topology=a[1] as u32,
                "ID3D11DeviceContext_IASetVertexBuffers"=>{
                    if a[1] as u32!=0 || a[2] as u32==0 {return Ok(0)}
                    let handle=if a[3]==0 {0}else{get64(p,a[3])?};
                    state.vertices=None;
                    if handle!=0 && a[2] as u32==1 {
                        let stride=get32(p,arg(p,f,4)?)? as usize;
                        let offset=get32(p,arg(p,f,5)?)? as usize;
                        state.vertices=with(p,|s|match &s.com_objects.get(&handle)?.kind{
                            ComObjectKind::VertexBuffer{device,bytes,desc} if desc[8]==1 && *device==dev=>Some((bytes.clone(),stride,offset)),
                            _=>None,
                        });
                    }
                }
                "ID3D11DeviceContext_IASetIndexBuffer"=>{
                    let width=match a[2] as u32 {57=>2,42=>4,_=>0};
                    let offset=a[3] as u32 as usize;
                    state.indices=with(p,|s|match &s.com_objects.get(&a[1])?.kind{
                        ComObjectKind::VertexBuffer{device,bytes,desc} if desc[8]==2 && *device==dev
                            && width!=0 && offset%width==0=>Some((bytes.clone(),width,offset)),
                        _=>None,
                    });
                }
                "ID3D11DeviceContext_OMSetRenderTargets"=>{
                    let handle=if a[1] as u32==1 && a[2]!=0 && a[3]==0 {get64(p,a[2])?}else{0};
                    state.target=with(p,|s|match &s.com_objects.get(&handle)?.kind{
                        ComObjectKind::BackBuffer{device,adapter,view:true} if *device==dev=>Some(adapter.clone()),_=>None
                    });
                }
                _=>{
                    state.viewport=None;
                    if a[1] as u32==1 && a[2]!=0 {
                        let raw=copy_in(p,a[2],24)?;
                        let v=|i:usize| f32::from_le_bytes(raw[i..i+4].try_into().unwrap());
                        state.viewport=Some(hkos_kernel::vulkan_icd::VkViewport{
                            x:v(0),y:v(4),width:v(8),height:v(12),min_depth:v(16),max_depth:v(20)
                        });
                    }
                }
            }
            with(p,|s|if let Some(ComObjectKind::D3d11DeviceContext{bindings,..})=s.com_objects.get_mut(&this).map(|o|&mut o.kind){*bindings=state});
            Ok(0)
        }
        "ID3D11DeviceContext_Draw" | "ID3D11DeviceContext_DrawIndexed" => {
            let Some(state)=with(p,|s|match &s.com_objects.get(&this)?.kind{
                ComObjectKind::D3d11DeviceContext{bindings,..}=>Some(bindings.clone()),_=>None
            }) else{return Ok(E_INVALIDARG as u64)};
            if let (Some(target),Some((data,stride,offset)),Some(vp))=(state.target,state.vertices,state.viewport) {
                let snapshot=|buffer:&SharedBuffer|{
                    let b=buffer.lock();
                    (b.mapped==0).then(||b.data.clone())
                };
                let Some(data)=snapshot(&data) else{return Ok(0)};
                if name=="ID3D11DeviceContext_DrawIndexed" {
                    let Some((indices,width,base))=state.indices else{return Ok(0)};
                    let Some(indices)=snapshot(&indices) else{return Ok(0)};
                    let expanded=if let Some(layout)=state.layout {
                        layout.expand(&data,offset,stride,a[2] as u32,a[1] as u32,Some((&indices,base,width,a[3] as i32)))
                    }else{hkos_kernel::vulkan_icd::position_color_indices(
                        &data,offset,stride,&indices,base,width,a[2] as u32,a[1] as u32,a[3] as i32
                    )};
                    let Some(expanded)=expanded else{return Ok(0)};
                    target.lock().draw_programmed(&expanded,0,32,a[1] as u32,state.topology,vp,state.vs.as_deref(),state.ps.as_deref());
                } else if let Some(layout)=state.layout {
                    if let Some(expanded)=layout.expand(&data,offset,stride,a[2] as u32,a[1] as u32,None) {
                        target.lock().draw_programmed(&expanded,0,32,a[1] as u32,state.topology,vp,state.vs.as_deref(),state.ps.as_deref());
                    }
                } else if let Some(start)=(a[2] as u32 as usize).checked_mul(stride).and_then(|n|n.checked_add(offset)){
                    target.lock().draw_programmed(&data,start,stride,a[1] as u32,state.topology,vp,state.vs.as_deref(),state.ps.as_deref());
                }
            }
            Ok(0)
        }
        // Software draws complete synchronously. Only Present rotates the buffers.
        "ID3D11DeviceContext_Flush" => Ok(0),
        "ID3D11DeviceContext_Stub" => Ok(E_NOTIMPL as u64),
        "IDXGISwapChain_Present" => {
            if a[1]>4{return Ok(E_INVALIDARG as u64)}
            let result=with(p,|s|{
                let Some(ComObjectKind::DxgiSwapChain{adapter,hwnd,presents,..})=s.com_objects.get_mut(&this).map(|o|&mut o.kind) else{return false};
                let Some(win)=s.gui.wins.get_mut(hwnd) else{return false};
                if a[2]&1!=0{return true} // DXGI_PRESENT_TEST
                let mut ad=adapter.lock();
                if !ad.present().is_ok(){return false}
                let Some((w,h,pixels))=ad.presented_framebuffer()else{return false};
                let (w,h)=(w as usize,h as usize);
                let (dw,dh)=(win.w as usize,win.h as usize);
                if w==0||h==0||pixels.len()<w*h||win.surface.len()!=dw*dh{return false}
                if w==dw&&h==dh{for (dst,src) in win.surface.iter_mut().zip(pixels){*dst=hkos_kernel::win32_gui::colorref(*src)}}
                else{for (y,row) in win.surface.chunks_exact_mut(dw.max(1)).enumerate(){
                    let src=&pixels[y*h/dh*w..];
                    for (x,pixel) in row.iter_mut().enumerate(){*pixel=hkos_kernel::win32_gui::colorref(src[x*w/dw])}
                }}
                win.generation=win.generation.wrapping_add(1);
                *presents=presents.wrapping_add(1);
                true
            });
            if !result{return Ok(E_FAIL as u64)}
            if a[2]&1==0{crate::win_user::publish(p)}
            Ok(0)
        }
        "IDXGISwapChain_GetLastPresentCount" => {
            let count=with(p,|s|match s.com_objects.get(&this).map(|o|&o.kind){
                Some(ComObjectKind::DxgiSwapChain{presents,..})=>Some(*presents),_=>None
            });
            let Some(count)=count else{return Ok(E_FAIL as u64)};
            if a[1]==0{return Ok(E_INVALIDARG as u64)}
            put32(p,a[1],count)?;Ok(0)
        }
        "IDXGISwapChain_GetDevice" => {
            if a[2] == 0 { return Ok(E_INVALIDARG as u64); }
            let dev = with(p, |s| {
                let dev_ptr = match s.com_objects.get(&this).map(|o| &o.kind) {
                    Some(ComObjectKind::DxgiSwapChain { device_ptr, .. }) => *device_ptr,
                    _ => 0,
                };
                if dev_ptr != 0 {
                    if let Some(d) = s.com_objects.get_mut(&dev_ptr) {
                        d.ref_count = d.ref_count.saturating_add(1);
                    }
                }
                dev_ptr
            });
            put64(p, a[2], dev)?;
            Ok(0)
        }
        "IDXGISwapChain_ResizeBuffers" => {
            const INVALID_CALL:u64 = 0x887a0001;
            // Software swap chains currently use two RGBA8 images.
            if !matches!(a[1] as u32, 0 | 2) || !matches!(arg(p,f,4)? as u32, 0 | 28)
                || arg(p,f,5)? as u32 != 0 { return Ok(INVALID_CALL) }
            let Some((old,w,h)) = with(p, |s| {
                let ComObjectKind::DxgiSwapChain{adapter,hwnd,..} = &s.com_objects.get(&this)?.kind else {return None};
                let win = s.gui.wins.get(hwnd)?;
                let width = match a[2] as u32 {0 => win.w as u32, n => n};
                let height = match a[3] as u32 {0 => win.h as u32, n => n};
                if !(1..=4096).contains(&width) || !(1..=4096).contains(&height) {return None}
                if s.com_objects.values().any(|o| matches!(&o.kind,
                    ComObjectKind::D3d11DeviceContext{bindings,..} if bindings.target.as_ref().is_some_and(|t|Arc::ptr_eq(t,adapter))) ||
                    matches!(&o.kind,
                    ComObjectKind::BackBuffer{adapter:resource,..} if Arc::ptr_eq(resource,adapter))) {return None}
                Some((adapter.clone(),width,height))
            }) else {return Ok(INVALID_CALL)};
            let Ok(new) = hkos_kernel::vulkan_icd::DxgiD3dAdapter::new(w,h,
                hkos_kernel::vulkan_icd::VkFormat::R8G8B8A8Unorm,
                hkos_kernel::vulkan_icd::D3dFeatureLevel::Level11_0) else {return Ok(0x8007000e)};
            // Recheck outstanding textures and views after allocating outside the state lock.
            with(p, |s| {
                if s.com_objects.values().any(|o| matches!(&o.kind,
                    ComObjectKind::D3d11DeviceContext{bindings,..} if bindings.target.as_ref().is_some_and(|t|Arc::ptr_eq(t,&old))) ||
                    matches!(&o.kind,
                    ComObjectKind::BackBuffer{adapter,..} if Arc::ptr_eq(adapter,&old))) {return Ok(INVALID_CALL)}
                let Some(ComObjectKind::DxgiSwapChain{adapter,width,height,..}) =
                    s.com_objects.get_mut(&this).map(|o| &mut o.kind) else {return Ok(INVALID_CALL)};
                if !Arc::ptr_eq(adapter,&old) {return Ok(INVALID_CALL)}
                *adapter = Arc::new(crate::sync::SpinLock::new(new));
                *width = w;
                *height = h;
                Ok(0)
            })
        }
        "IDXGISwapChain_GetDesc" => {
            if a[1] == 0 { return Ok(E_INVALIDARG as u64); }
            let (w, h) = with(p, |s| match s.com_objects.get(&this).map(|o| &o.kind) {
                Some(ComObjectKind::DxgiSwapChain { width, height, .. }) => (*width, *height),
                _ => (640, 480),
            });
            let mut desc = vec![0u8; 72];
            desc[0..4].copy_from_slice(&w.to_le_bytes());
            desc[4..8].copy_from_slice(&h.to_le_bytes());
            desc[16..20].copy_from_slice(&28u32.to_le_bytes());
            desc[28]=1;desc[36]=32;desc[40]=2;desc[56]=with(p,|s|(!matches!(s.com_objects.get(&this).map(|o|&o.kind),Some(ComObjectKind::DxgiSwapChain{fullscreen:true,..}))) as u8);
            let hwnd=with(p,|s|match s.com_objects.get(&this).map(|o|&o.kind){Some(ComObjectKind::DxgiSwapChain{hwnd,..})=>*hwnd,_=>0});
            desc[48..56].copy_from_slice(&hwnd.to_le_bytes());
            copy_out(p, a[1], &desc)?;
            Ok(0)
        }
        "IDXGISwapChain_SetFullscreenState" => {
            let enable=a[1] as u32 != 0;
            let result=with(p,|s|{
                if a[2]!=0 && (!enable || !matches!(s.com_objects.get(&a[2]).map(|o|&o.kind),Some(ComObjectKind::DxgiOutput))){
                    return false
                }
                let Some(ComObjectKind::DxgiSwapChain{hwnd,fullscreen,..})=s.com_objects.get_mut(&this).map(|o|&mut o.kind) else{return false};
                if !s.gui.wins.contains_key(hwnd){return false}
                *fullscreen=enable;
                true
            });
            if !result{return Ok(0x887a0001)}
            crate::win_user::publish(p);
            Ok(0)
        }
        "IDXGISwapChain_GetFullscreenState" => {
            let active=with(p,|s|matches!(s.com_objects.get(&this).map(|o|&o.kind),
                Some(ComObjectKind::DxgiSwapChain{fullscreen:true,..})));
            if a[1]!=0 {put32(p,a[1],active as u32)?}
            if a[2]!=0 {
                put64(p,a[2],0)?;
                if active {put64(p,a[2],alloc_com_object(p,ComObjectKind::DxgiOutput)?)?}
            }
            Ok(0)
        }
        "IDXGISwapChain_ResizeTarget" => Ok(E_NOTIMPL as u64),
        "IDXGISwapChain_GetFrameStatistics" => Ok(0x887a0004),
        "IMalloc_Alloc" => Ok(heap_alloc(p, a[1], false).unwrap_or(0)),
        "IMalloc_Realloc" => {
            if a[1] != 0 && a[2] == 0 {
                heap_free(p, a[1]);
                return Ok(0);
            }
            Ok(heap_realloc(p, a[1], a[2], false).unwrap_or(0))
        }
        "IMalloc_Free" => {
            if a[1] != 0 { heap_free(p, a[1]); }
            Ok(0)
        }
        "IMalloc_GetSize" => {
            if a[1] == 0 { return Ok((-1i64) as u64); }
            Ok(with(p, |s| s.heap_live.get(&a[1]).copied()).unwrap_or((-1i64) as u64))
        }
        "IMalloc_DidAlloc" => {
            if a[1] == 0 { return Ok((-1i32) as u32 as u64); }
            Ok(with(p, |s| s.heap_live.contains_key(&a[1])) as u64)
        }
        "IMalloc_HeapMinimize" => Ok(0),
        _ => Ok(E_NOTIMPL as u64),
    }
}

fn empty_hstring_ptr(p: &Process) -> Result<u64, i64> {
    let cached = with(p, |s| s.empty_hstring_buf);
    if cached != 0 { return Ok(cached); }
    let ptr = heap_alloc(p, 2, true)?;
    if ptr != 0 { with(p, |s| s.empty_hstring_buf = ptr); }
    Ok(ptr)
}

fn nt_object_name(p: &Process, oa: u64) -> Result<Option<String>, i64> {
    let root = get64(p, oa + 8)?;
    let obj_name = get64(p, oa + 16)?;
    if obj_name == 0 { return Ok(None); }
    let byte_len = (get32(p, obj_name)? & 0xFFFF) as u64;
    let buf = get64(p, obj_name + 8)?;
    if buf == 0 || byte_len == 0 || byte_len > 65534 { return Ok(None); }
    let raw = copy_in(p, buf, byte_len & !1)?;
    let units: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let mut path = String::from_utf16_lossy(&units);
    if path.get(..4).is_some_and(|prefix|prefix.eq_ignore_ascii_case("\\??\\")) {
        path = String::from(&path[4..]);
    } else if path.get(..12).is_some_and(|prefix|prefix.eq_ignore_ascii_case("\\DosDevices\\")) {
        path = String::from(&path[12..]);
    }
    if root != 0 && root != INVALID_HANDLE {
        if let Some(f) = file_of(p, root) {
            let base = to_win(&f.path);
            let rel = path.trim_start_matches(['\\', '/']);
            path = format!("{}\\{}", base.trim_end_matches(['\\', '/']), rel);
        }
    }
    Ok(Some(path))
}

// exports:kernel32
fn kernel32(p: &Arc<Process>, f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    let w = name.ends_with('W');
    Some((|| -> Result<u64, i64> { match name {
        // Local text event sources use the kernel diagnostic stream. Reject
        // unsupported remote servers, security identifiers and binary payloads.
        "RegisterEventSourceW" => {
            if a[0] != 0 && !cstr_w(p, a[0])?.is_empty() { return fail(p, 50, 0); }
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let source = cstr_w(p, a[1])?;
            if source.is_empty() || source.len() > 255 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let id = with(p, |s| {
                if s.event_sources.len() >= 256 || s.next_etw >= 1 << 60 { return None; }
                let id = (1u64 << 60) | s.next_etw;
                s.next_etw += 1;
                s.event_sources.insert(id, source);
                Some(id)
            });
            match id { Some(id) => Ok(id), None => fail(p, ERROR_NOT_ENOUGH_MEMORY, 0) }
        }
        "DeregisterEventSource" => {
            if with(p, |s| s.event_sources.remove(&a[0]).is_some()) { Ok(1) }
            else { fail(p, ERROR_INVALID_HANDLE, 0) }
        }
        "ReportEventW" => {
            let Some(source) = with(p, |s| s.event_sources.get(&a[0]).cloned()) else {
                return fail(p, ERROR_INVALID_HANDLE, 0);
            };
            let count = arg(p, f, 5)? as u16;
            let strings = arg(p, f, 7)?;
            if arg(p, f, 4)? != 0 || arg(p, f, 6)? as u32 != 0 { return fail(p, 50, 0); }
            if count > 64 || (count != 0 && strings == 0) { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let mut message = String::new();
            for i in 0..count {
                let Some(slot) = strings.checked_add(8 * i as u64) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
                let ptr = get64(p, slot)?;
                if ptr == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
                let text = cstr_w(p, ptr)?;
                if message.len() + text.len() + 1 > 8192 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
                if i != 0 { message.push(' '); }
                message.push_str(&text);
            }
            crate::kprintln!("HKOS_WIN_EVENT pid={} source={:?} type={} category={} id={} message={:?}",
                p.pid, source, a[1] as u16, a[2] as u16, a[3] as u32, message);
            Ok(1)
        }
        "EventRegister" => {
            if a[0] == 0 || a[3] == 0 { return Ok(ERROR_INVALID_PARAMETER as u64); }
            let mut guid = [0u8; 16];
            guid.copy_from_slice(&copy_in(p, a[0], 16)?);
            let handle = with(p, |s| {
                if s.etw_providers.len() >= 1024 || s.next_etw == u64::MAX { return None; }
                let id = s.next_etw;
                s.next_etw += 1;
                s.etw_providers.insert(id, (guid, a[1], a[2], Vec::new()));
                Some(id)
            });
            let Some(id) = handle else { return Ok(ERROR_NOT_ENOUGH_MEMORY as u64); };
            if let Err(err) = put64(p, a[3], id) {
                with(p, |s| s.etw_providers.remove(&id));
                return Err(err);
            }
            Ok(0)
        }
        "EventSetInformation" => {
            // EventProviderSetTraits owns a length-prefixed UTF-8 name and
            // optional binary traits for the lifetime of the registration.
            if a[1] as u32 != 2 { return Ok(50); }
            let len = a[3] as u32;
            if a[2] == 0 || !(3..=65535).contains(&len) {
                return Ok(ERROR_INVALID_PARAMETER as u64);
            }
            let traits = copy_in(p, a[2], len as u64)?;
            if u16::from_le_bytes([traits[0],traits[1]]) as u32 != len ||
                !traits[2..].contains(&0) {
                return Ok(ERROR_INVALID_PARAMETER as u64);
            }
            Ok(with(p, |s| match s.etw_providers.get_mut(&a[0]) {
                Some(provider) => { provider.3 = traits; 0 }
                None => ERROR_INVALID_HANDLE as u64,
            }))
        }
        "EventUnregister" => {
            let removed = with(p, |s| s.etw_providers.remove(&a[0]).is_some());
            Ok(if removed { 0 } else { ERROR_INVALID_HANDLE as u64 })
        }
        "EventWrite" | "EventWriteTransfer" => {
            if !with(p, |s| s.etw_providers.contains_key(&a[0])) {
                return Ok(ERROR_INVALID_HANDLE as u64);
            }
            let (count, data) = if name == "EventWrite" { (a[2] as u32, a[3]) }
                else { (arg(p, f, 4)? as u32, arg(p, f, 5)?) };
            if a[1] == 0 || count > 128 || (count != 0 && data == 0) {
                return Ok(ERROR_INVALID_PARAMETER as u64);
            }
            // With no enabled sessions, ETW filters the event before reading its payload.
            Ok(0)
        }
        "RtlMoveMemory" | "RtlCopyMemory" => { rtl_move(p, a[0], a[1], a[2])?; Ok(0) }
        "RtlFillMemory" => { rtl_fill(p, a[0], a[1], a[2] as u8)?; Ok(0) }
        "RtlZeroMemory" => { rtl_fill(p, a[0], a[1], 0)?; Ok(0) }
        "ExitProcess" | "FatalExit" => exit(p.clone(), (a[0] & 0xffff_ffff) as i64),
        "ExitThread" => unreachable!("handled by dispatch"),
        "TerminateProcess" => if a[0] == u64::MAX { exit(p.clone(), (a[1] & 0xffff_ffff) as i64) } else { fail(p, ERROR_ACCESS_DENIED, 0) },
        "GetStdHandle" | "SetStdHandle" => {
            let idx = match a[0] as u32 as i32 { -10 => 0, -11 => 1, -12 => 2,
                _ => return fail(p, 87, if name == "GetStdHandle" { INVALID_HANDLE } else { 0 }) };
            if name == "GetStdHandle" { Ok(with(p, |s| s.std_handles[idx])) }
            else { with(p, |s| s.std_handles[idx] = a[1]); Ok(1) }
        }
        "WriteFile" | "WriteConsoleA" => {
            let ov = if name == "WriteFile" { arg(p, f, 4)? } else { 0 };
            let data = copy_in(p, a[1], (a[2] & 0xffff_ffff).min(1 << 20))?;
            if name == "WriteFile" && with(p, |s| s.pipe_handles.contains_key(&a[0])) {
                let res = with(p, |s| {
                    let Some(entry) = s.pipe_handles.get(&a[0]).copied() else { return Err(ERROR_INVALID_HANDLE); };
                    let Some(inst) = s.pipe_instances.get_mut(&entry.instance_id) else { return Err(ERROR_INVALID_HANDLE); };
                    let mode = inst.open_mode & 0x3;
                    if (entry.role == PipeRole::Server && mode == PIPE_ACCESS_INBOUND)
                        || (entry.role == PipeRole::Client && mode == PIPE_ACCESS_OUTBOUND) {
                        return Err(ERROR_ACCESS_DENIED);
                    }
                    if inst.state != PipeConnState::Connected { return Err(ERROR_BROKEN_PIPE); }
                    let msg_mode = inst.pipe_mode & PIPE_TYPE_MESSAGE != 0;
                    match entry.role {
                        PipeRole::Server => pipe_write_to_buf(&mut inst.s2c, &mut inst.s2c_msgs, msg_mode, &data),
                        PipeRole::Client => pipe_write_to_buf(&mut inst.c2s, &mut inst.c2s_msgs, msg_mode, &data),
                    }
                    Ok(data.len() as u64)
                });
                return match res {
                    Ok(n) => {
                        if ov != 0 {
                            let h_event = get64(p, ov + 24)?;
                            put64(p, ov, 0)?; put64(p, ov + 8, n)?;
                            signal_overlapped_event(p, h_event);
                            post_iocp_if_associated(p, a[0], n as u32, ov);
                        }
                        if a[3] != 0 { put32(p, a[3], n as u32)?; }
                        ok_clear(p, 1)
                    }
                    Err(e) => fail(p, e, 0),
                };
            }
            let Some(fd) = h2fd(a[0]) else { return fail(p, ERROR_INVALID_HANDLE, 0) };
            if ov != 0 {
                let off = (get32(p, ov + 16)? as u64) | ((get32(p, ov + 20)? as u64) << 32);
                let h_event = get64(p, ov + 24)?;
                match pwrite_fd(p, fd, off, &data) {
                    Ok(n) => {
                        put64(p, ov, 0)?; put64(p, ov + 8, n)?;
                        if a[3] != 0 { put32(p, a[3], n as u32)?; }
                        signal_overlapped_event(p, h_event);
                        post_iocp_if_associated(p, a[0], n as u32, ov);
                        ok_clear(p, 1)
                    }
                    Err(e) => fail(p, errno_to_win32(e), 0),
                }
            } else {
                match crate::linux::write_fd(p, fd, &data) {
                    Ok(n) => { if a[3] != 0 { put32(p, a[3], n as u32)?; } ok_clear(p, 1) }
                    Err(e) => fail(p, errno_to_win32(e), 0),
                }
            }
        }
        "WriteConsoleW" => {
            let Some(fd) = h2fd(a[0]) else { return fail(p, ERROR_INVALID_HANDLE, 0) };
            let n = (a[2] & 0xffff_ffff).min(1 << 19); let raw = copy_in(p, a[1], n * 2)?;
            let u: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            match crate::linux::write_fd(p, fd, String::from_utf16_lossy(&u).as_bytes()) {
                Ok(_) => { if a[3] != 0 { put32(p, a[3], n as u32)?; } ok_clear(p, 1) }
                Err(e) => fail(p, errno_to_win32(e), 0),
            }
        }
        "ReadFile" | "ReadConsoleA" => {
            if name == "ReadFile" && a[3] != 0 { put32(p, a[3], 0)?; }
            let ov = if name == "ReadFile" { arg(p, f, 4)? } else { 0 };
            let max = (a[2] & 0xffff_ffff).min(1 << 20) as usize;
            if name == "ReadFile" && with(p, |s| s.pipe_handles.contains_key(&a[0])) {
                let (d, more) = loop {
                    let step = with(p, |s| {
                        let Some(entry) = s.pipe_handles.get(&a[0]).copied() else { return Err(ERROR_INVALID_HANDLE); };
                        let Some(inst) = s.pipe_instances.get_mut(&entry.instance_id) else { return Err(ERROR_INVALID_HANDLE); };
                        let mode = inst.open_mode & 0x3;
                        if (entry.role == PipeRole::Server && mode == PIPE_ACCESS_OUTBOUND)
                            || (entry.role == PipeRole::Client && mode == PIPE_ACCESS_INBOUND) {
                            return Err(ERROR_ACCESS_DENIED);
                        }
                        let msg_mode = inst.pipe_mode & (PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE) != 0;
                        let (data, more) = match entry.role {
                            PipeRole::Server => pipe_read_from_buf(&mut inst.c2s, &mut inst.c2s_msgs, msg_mode, max),
                            PipeRole::Client => pipe_read_from_buf(&mut inst.s2c, &mut inst.s2c_msgs, msg_mode, max),
                        };
                        if !data.is_empty() || max == 0 {
                            return Ok(Some((data, more)));
                        }
                        if inst.state != PipeConnState::Connected { return Err(ERROR_BROKEN_PIPE); }
                        if inst.pipe_mode & PIPE_NOWAIT != 0 { return Err(ERROR_NO_DATA); }
                        Ok(None)
                    });
                    match step {
                        Ok(Some(res)) => break res,
                        Ok(None) => sched::sleep_ms(5),
                        Err(e) => return fail(p, e, 0),
                    }
                };
                copy_out(p, a[1], &d)?;
                let n = d.len() as u64;
                if ov != 0 {
                    let h_event = get64(p, ov + 24)?;
                    put64(p, ov, 0)?; put64(p, ov + 8, n)?;
                    signal_overlapped_event(p, h_event);
                    post_iocp_if_associated(p, a[0], n as u32, ov);
                }
                if a[3] != 0 { put32(p, a[3], n as u32)?; }
                return if more { fail(p, ERROR_MORE_DATA, 0) } else { ok_clear(p, 1) };
            }
            let Some(fd) = h2fd(a[0]) else { return fail(p, ERROR_INVALID_HANDLE, 0) };
            if ov != 0 {
                let off = (get32(p, ov + 16)? as u64) | ((get32(p, ov + 20)? as u64) << 32);
                let h_event = get64(p, ov + 24)?;
                match pread_fd(p, fd, off, max) {
                    Ok(d) => {
                        copy_out(p, a[1], &d)?;
                        let n = d.len() as u64;
                        put64(p, ov, 0)?; put64(p, ov + 8, n)?;
                        if a[3] != 0 { put32(p, a[3], n as u32)?; }
                        signal_overlapped_event(p, h_event);
                        post_iocp_if_associated(p, a[0], n as u32, ov);
                        ok_clear(p, 1)
                    }
                    Err(e) => {
                        let error = errno_to_win32(e);
                        put64(p, ov, win32_to_ntstatus(error) as u64)?;
                        put64(p, ov + 8, 0)?;
                        signal_overlapped_event(p, h_event);
                        fail(p, error, 0)
                    }
                }
            } else {
                match crate::linux::read_fd(p, fd, max) {
                    Ok(d) => { copy_out(p, a[1], &d)?; if a[3] != 0 { put32(p, a[3], d.len() as u32)?; } ok_clear(p, 1) }
                    Err(e) => fail(p, errno_to_win32(e), 0),
                }
            }
        }
        "ReadConsoleW" => {
            let Some(fd) = h2fd(a[0]) else { return fail(p, ERROR_INVALID_HANDLE, 0) };
            match crate::linux::read_fd(p, fd, (a[2] & 0xffff_ffff).min(1 << 18) as usize) { Ok(d) => {
                let u: Vec<u8> = String::from_utf8_lossy(&d).encode_utf16().take((a[2] & 0xffff_ffff) as usize).flat_map(|x| x.to_le_bytes()).collect();
                copy_out(p, a[1], &u)?; if a[3] != 0 { put32(p, a[3], (u.len() / 2) as u32)?; } ok_clear(p, 1) } Err(e) => fail(p, errno_to_win32(e), 0) }
        }
        "GetOverlappedResult" | "GetOverlappedResultEx" => {
            if !is_associable_handle(p, a[0]) { return fail(p, ERROR_INVALID_HANDLE, 0); }
            if a[1] == 0 || a[2] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let alertable = name == "GetOverlappedResultEx" && arg(p, f, 4)? as u32 != 0;
            let status = get64(p, a[1])? as u32;
            if status == STATUS_PENDING && alertable {
                if let Some(v) = drain_apcs(p, f)? { return Ok(v); }
            }
            if status != 0 {
                return fail(p, overlapped_status_to_win32(status), 0);
            }
            let transferred = get64(p, a[1] + 8)?;
            put32(p, a[2], transferred as u32)?;
            ok_clear(p, 1)
        }
        "CancelIo" | "CancelIoEx" => {
            if !is_associable_handle(p,a[0]) { return fail(p,ERROR_INVALID_HANDLE,0); }
            let local = name == "CancelIo";
            let tid = sched::current_tid() as u64;
            // Claim the request under the same lock as client connection.
            let claimed = with(p,|s| {
                let entry = s.pipe_handles.get(&a[0])?;
                let inst = s.pipe_instances.get_mut(&entry.instance_id)?;
                let (ov,server,owner) = inst.pending_connect_ov?;
                if server != a[0] || (local && owner != tid) ||
                    (!local && a[1] != 0 && ov != a[1]) { return None; }
                inst.pending_connect_ov.take()
            });
            if let Some((ov,server,_)) = claimed {
                let event = get64(p,ov+24)?;
                put64(p,ov+8,0)?;
                put64(p,ov,STATUS_CANCELLED as u64)?;
                signal_overlapped_event(p,event);
                post_iocp_status(p,server,0,ov,STATUS_CANCELLED);
                return ok_clear(p,1);
            }
            if local { ok_clear(p,1) } else { fail(p,ERROR_NOT_FOUND,0) }
        }
        "CreateIoCompletionPort" => {
            let file_h = a[0];
            let existing = a[1];
            let key = a[2];
            let concurrency = a[3] as u32;
            if file_h == INVALID_HANDLE && existing != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let result = with(p, |s| {
                let aliases = if file_h == INVALID_HANDLE {
                    Vec::new()
                } else if s.pipe_handles.contains_key(&file_h) {
                    vec![file_h]
                } else {
                    let fd = h2fd(file_h).ok_or(ERROR_INVALID_HANDLE)?;
                    p.handles.lock().io_aliases(fd).map_err(|_|ERROR_INVALID_HANDLE)?
                        .into_iter().map(fd2h).collect()
                };
                if aliases.iter().any(|h|s.iocp_assoc.contains_key(h)) { return Err(ERROR_INVALID_PARAMETER); }
                let port = if existing == 0 {
                    Arc::new(crate::sync::SpinLock::new(IocpPort {
                        _max_concurrency: concurrency, queue: VecDeque::new()
                    }))
                } else {
                    s.iocps.get(&existing).cloned().ok_or(ERROR_INVALID_HANDLE)?
                };
                let handle = if existing == 0 { insert_port(s,port.clone())? } else { existing };
                for h in aliases { s.iocp_assoc.insert(h,(port.clone(),key)); }
                Ok(handle)
            });
            match result { Ok(h) => ok_clear(p,h), Err(e) => fail(p,e,0) }
        }
        "PostQueuedCompletionStatus" => {
            let res = with(p, |s| {
                let Some(port) = s.iocps.get_mut(&a[0]) else { return Err(ERROR_INVALID_HANDLE); };
                iocp_push_packet(&mut port.lock(), IocpPacket { status: 0, bytes: a[1] as u32, key: a[2], overlapped: a[3] })
            });
            match res { Ok(()) => ok_clear(p, 1), Err(e) => fail(p, e, 0) }
        }
        "GetQueuedCompletionStatus" => {
            if a[1] == 0 || a[2] == 0 || a[3] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let ms = arg(p, f, 4)? as u32;
            let deadline = crate::time::uptime_ms().saturating_add(ms as u64);
            loop {
                let pkt = with(p, |s| s.iocps.get_mut(&a[0]).map(|port| port.lock().queue.pop_front()));
                match pkt {
                    None => { let _ = put64(p, a[3], 0); return fail(p, ERROR_INVALID_HANDLE, 0); }
                    Some(Some(p0)) => {
                        put32(p, a[1], p0.bytes)?;
                        put64(p, a[2], p0.key)?;
                        put64(p, a[3], p0.overlapped)?;
                        if p0.status != 0 { return fail(p,overlapped_status_to_win32(p0.status),0); }
                        return ok_clear(p, 1);
                    }
                    Some(None) => {}
                }
                let remaining = deadline.saturating_sub(crate::time::uptime_ms());
                if ms != u32::MAX && remaining == 0 {
                    put64(p, a[3], 0)?;
                    return fail(p, ERROR_WAIT_TIMEOUT, 0);
                }
                if sched::current_killed() {return fail(p,995,0xffff_ffff)}
                sched::sleep_ms(if ms == u32::MAX { 10 } else { remaining.min(10) });
            }
        }
        "GetQueuedCompletionStatusEx" => {
            let entries_ptr = a[1];
            let count = a[2] as u32;
            let removed_ptr = a[3];
            if entries_ptr == 0 || count == 0 || removed_ptr == 0 {
                return fail(p, ERROR_INVALID_PARAMETER, 0);
            }
            let ms = arg(p, f, 4)? as u32;
            let alertable = arg(p, f, 5)? as u32 != 0;
            let deadline = crate::time::uptime_ms().saturating_add(ms as u64);
            loop {
                if alertable {
                    if let Some(v) = drain_apcs(p, f)? { return Ok(v); }
                }
                let pkts = with(p, |s| {
                    s.iocps.get_mut(&a[0]).map(|port| iocp_pop_packets(&mut port.lock(), count as usize))
                });
                match pkts {
                    None => { let _ = put32(p, removed_ptr, 0); return fail(p, ERROR_INVALID_HANDLE, 0); }
                    Some(list) if !list.is_empty() => {
                        for (i, pkt) in list.iter().enumerate() {
                            let base = entries_ptr + (i as u64) * 32;
                            put64(p, base, pkt.key)?;
                            put64(p, base + 8, pkt.overlapped)?;
                            put64(p, base + 16, pkt.status as u64)?;
                            put32(p, base + 24, pkt.bytes)?;
                        }
                        put32(p, removed_ptr, list.len() as u32)?;
                        return ok_clear(p, 1);
                    }
                    Some(_) => {}
                }
                let remaining = deadline.saturating_sub(crate::time::uptime_ms());
                if ms != u32::MAX && remaining == 0 {
                    put32(p, removed_ptr, 0)?;
                    return fail(p, ERROR_WAIT_TIMEOUT, 0);
                }
                if sched::current_killed() {return fail(p,995,0xffff_ffff)}
                sched::sleep_ms(if ms == u32::MAX { 10 } else { remaining.min(10) });
            }
        }
        "CreateNamedPipeA" | "CreateNamedPipeW" => {
            let Ok(raw_name) = cstr(p, a[0], w) else { return fail(p, ERROR_INVALID_PARAMETER, INVALID_HANDLE); };
            let Some(pipe_name) = normalize_pipe_name(&raw_name) else {
                return fail(p, ERROR_INVALID_NAME, INVALID_HANDLE);
            };
            let open_mode = a[1] as u32;
            let pipe_mode = a[2] as u32;
            let max_inst = a[3] as u32;
            let out_sz = (arg(p, f, 4)? as usize).clamp(64, 1 << 20);
            let in_sz = (arg(p, f, 5)? as usize).clamp(64, 1 << 20);
            let def_to = arg(p, f, 6)? as u32;
            if (open_mode & 0x3) == 0 || max_inst == 0 || max_inst > 255 {
                return fail(p, ERROR_INVALID_PARAMETER, INVALID_HANDLE);
            }
            let res = with(p, |s| {
                if s.pipe_handles.len() >= 1024 { return Err(ERROR_NOT_ENOUGH_MEMORY); }
                let mut existing_count = 0u32;
                let mut limit = max_inst;
                for inst in s.pipe_instances.values() {
                    if inst.name == pipe_name {
                        existing_count += 1;
                        limit = limit.min(inst.max_instances);
                    }
                }
                if limit != 255 && existing_count >= limit {
                    return Err(ERROR_PIPE_BUSY);
                }
                let h = s.next_pipe_handle;
                s.next_pipe_handle = h.checked_add(4).filter(|v| *v < 0x5000_0000).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
                let id = s.next_pipe_instance;
                s.next_pipe_instance += 1;
                s.pipe_instances.insert(id, PipeInstance {
                    name: pipe_name,
                    open_mode,
                    pipe_mode,
                    max_instances: max_inst,
                    out_buf_size: out_sz,
                    in_buf_size: in_sz,
                    default_timeout: if def_to == 0 { 50 } else { def_to },
                    state: PipeConnState::Listening,
                    server_open: true,
                    client_open: false,
                    s2c: VecDeque::new(),
                    c2s: VecDeque::new(),
                    s2c_msgs: VecDeque::new(),
                    c2s_msgs: VecDeque::new(),
                    pending_connect_ov: None,
                });
                s.pipe_handles.insert(h, PipeHandleEntry { instance_id: id, role: PipeRole::Server });
                Ok(h)
            });
            match res { Ok(h) => ok_clear(p, h), Err(e) => fail(p, e, INVALID_HANDLE) }
        }
        "ConnectNamedPipe" => {
            let ov = a[1];
            loop {
                let step = with(p, |s| {
                    let Some(entry) = s.pipe_handles.get(&a[0]).copied() else { return Err(ERROR_INVALID_HANDLE); };
                    if entry.role != PipeRole::Server { return Err(ERROR_ACCESS_DENIED); }
                    let Some(inst) = s.pipe_instances.get_mut(&entry.instance_id) else { return Err(ERROR_INVALID_HANDLE); };
                    match inst.state {
                        PipeConnState::Connected => Err(ERROR_PIPE_CONNECTED),
                        PipeConnState::Closed => Err(ERROR_NO_DATA),
                        PipeConnState::Listening => {
                            if ov != 0 && (inst.open_mode & FILE_FLAG_OVERLAPPED != 0) {
                                if inst.pending_connect_ov.is_some() { return Err(ERROR_INVALID_PARAMETER); }
                                put64(p,ov+8,0).map_err(|_|998u32)?;
                                put64(p,ov,STATUS_PENDING as u64).map_err(|_|998u32)?;
                                inst.pending_connect_ov = Some((ov, a[0], sched::current_tid() as u64));
                                Ok(Some(true))
                            } else if inst.pipe_mode & PIPE_NOWAIT != 0 {
                                Err(ERROR_PIPE_LISTENING)
                            } else {
                                Ok(None)
                            }
                        }
                    }
                });
                match step {
                    Ok(Some(true)) => {

                        return fail(p, ERROR_IO_PENDING, 0);
                    }
                    Ok(Some(false)) => return ok_clear(p, 1),
                    Ok(None) => sched::sleep_ms(5),
                    Err(ERROR_PIPE_CONNECTED) => {
                        if ov != 0 {
                            let h_event = get64(p, ov + 24)?;
                            put64(p, ov, 0)?; put64(p, ov + 8, 0)?;
                            signal_overlapped_event(p, h_event);
                            post_iocp_if_associated(p, a[0], 0, ov);
                        }
                        return fail(p, ERROR_PIPE_CONNECTED, 0);
                    }
                    Err(e) => return fail(p, e, 0),
                }
            }
        }
        "DisconnectNamedPipe" => {
            let res = with(p, |s| {
                let Some(entry) = s.pipe_handles.get(&a[0]).copied() else { return Err(ERROR_INVALID_HANDLE); };
                if entry.role != PipeRole::Server { return Err(ERROR_ACCESS_DENIED); }
                let Some(inst) = s.pipe_instances.get_mut(&entry.instance_id) else { return Err(ERROR_INVALID_HANDLE); };
                inst.state = PipeConnState::Listening;
                inst.client_open = false;
                inst.s2c.clear();
                inst.c2s.clear();
                inst.s2c_msgs.clear();
                inst.c2s_msgs.clear();
                inst.pending_connect_ov = None;
                Ok(())
            });
            match res { Ok(()) => ok_clear(p, 1), Err(e) => fail(p, e, 0) }
        }
        "WaitNamedPipeA" | "WaitNamedPipeW" => {
            let Ok(raw_name) = cstr(p, a[0], w) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
            let Some(pipe_name) = normalize_pipe_name(&raw_name) else {
                return fail(p, ERROR_INVALID_NAME, 0);
            };
            let req_to = a[1] as u32;
            let def_to = with(p, |s| s.pipe_instances.values().find(|i| i.name == pipe_name).map(|i| i.default_timeout));
            let Some(def_ms) = def_to else { return fail(p, ERROR_FILE_NOT_FOUND, 0); };
            let ms = if req_to == 0 { def_ms } else { req_to };
            let deadline = crate::time::uptime_ms().saturating_add(ms as u64);
            loop {
                let status = with(p, |s| {
                    let mut any = false;
                    for inst in s.pipe_instances.values() {
                        if inst.name == pipe_name {
                            any = true;
                            if inst.state == PipeConnState::Listening && inst.server_open && !inst.client_open {
                                return Ok(true);
                            }
                        }
                    }
                    if !any { Err(ERROR_FILE_NOT_FOUND) } else { Ok(false) }
                });
                match status {
                    Ok(true) => return ok_clear(p, 1),
                    Err(e) => return fail(p, e, 0),
                    Ok(false) => {}
                }
                let remaining = deadline.saturating_sub(crate::time::uptime_ms());
                if ms != u32::MAX && remaining == 0 {
                    return fail(p, ERROR_SEM_TIMEOUT, 0);
                }
                if sched::current_killed() {return fail(p,995,0xffff_ffff)}
                sched::sleep_ms(if ms == u32::MAX { 10 } else { remaining.min(10) });
            }
        }
        "GetNamedPipeInfo" => {
            // Adapted from Wine's GetNamedPipeInfo (dlls/kernelbase/file.c, LGPL-2.1-or-later).
            if h2fd(a[0]).is_none() { return fail(p, ERROR_INVALID_HANDLE, 0); }
            put32(p, a[1], 0)?; // PIPE_TYPE_BYTE | PIPE_WAIT
            put32(p, a[2], 4096)?;
            put32(p, a[3], 4096)?;
            let max_inst = arg(p, f, 4)?;
            put32(p, max_inst, 1)?;
            ok_clear(p, 1)
        }
        "GetNamedPipeClientProcessId" | "GetNamedPipeServerProcessId" => {
            // Adapted from Wine's GetNamedPipeClientProcessId/ServerProcessId (dlls/kernelbase/file.c, LGPL-2.1-or-later).
            if h2fd(a[0]).is_none() { return fail(p, ERROR_INVALID_HANDLE, 0); }
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            put32(p, a[1], p.pid as u32)?;
            ok_clear(p, 1)
        }
        "PeekNamedPipe" => {
            let buf_ptr = a[1];
            let buf_sz = a[2] as u32 as usize;
            let bytes_read_ptr = a[3];
            let total_avail_ptr = arg(p, f, 4)?;
            let left_msg_ptr = arg(p, f, 5)?;
            let res = with(p, |s| {
                let Some(entry) = s.pipe_handles.get(&a[0]).copied() else { return Err(ERROR_INVALID_HANDLE); };
                let Some(inst) = s.pipe_instances.get(&entry.instance_id) else { return Err(ERROR_INVALID_HANDLE); };
                let msg_mode = inst.pipe_mode & (PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE) != 0;
                let (data, total, left_msg) = match entry.role {
                    PipeRole::Server => pipe_peek_from_buf(&inst.c2s, &inst.c2s_msgs, msg_mode, if buf_ptr != 0 { buf_sz } else { 0 }),
                    PipeRole::Client => pipe_peek_from_buf(&inst.s2c, &inst.s2c_msgs, msg_mode, if buf_ptr != 0 { buf_sz } else { 0 }),
                };
                if total == 0 && inst.state != PipeConnState::Connected {
                    return Err(if inst.state == PipeConnState::Listening { ERROR_BAD_PIPE } else { ERROR_BROKEN_PIPE });
                }
                Ok((data, total, left_msg))
            });
            match res {
                Ok((data, total, left_msg)) => {
                    if buf_ptr != 0 && !data.is_empty() { copy_out(p, buf_ptr, &data)?; }
                    put32(p, bytes_read_ptr, data.len() as u32)?;
                    put32(p, total_avail_ptr, total)?;
                    put32(p, left_msg_ptr, left_msg)?;
                    ok_clear(p, 1)
                }
                Err(e) => fail(p, e, 0),
            }
        }
        "CloseHandle" => if close_handle_raw(p, a[0]) { Ok(1) } else { fail(p, ERROR_INVALID_HANDLE, 0) },
        "DuplicateHandle" => { // same-process duplicates of this process's own handles
            if a[0] != u64::MAX || a[2] != u64::MAX { return fail(p, ERROR_ACCESS_DENIED, 0); }
            let options = arg(p, f, 6)? as u32;
            if a[3] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let inherit=arg(p,f,5)? as u32!=0;
            if options & !3 != 0 || options == 0 || (inherit && a[1]!=u64::MAX-1 && !with(p,|s|s.events.contains_key(&a[1]))) { return fail(p, 120, 0); }
            let new_h = match duplicate_handle_raw(p, a[1]) {
                Ok(h) => h,
                Err(e) => return fail(p, e, 0),
            };
            if inherit {with(p,|s|s.wait_flags.insert(new_h,1));}
            if let Err(e) = put64(p, a[3], new_h) {
                let _ = close_handle_raw(p, new_h);
                return Err(e);
            }
            if options & 1 != 0 { let _ = close_handle_raw(p, a[1]); }
            ok_clear(p, 1)
        }
        "CreateFileA" | "CreateFileW" => { let Ok(nm) = cstr(p, a[0], w) else { return fail(p, ERROR_INVALID_PARAMETER, INVALID_HANDLE); }; create_file(p, nm, a[1] as u32 as u64, a[2] as u32 as u64, arg(p, f, 4)? as u32 as u64) }
        "DeleteFileA" | "DeleteFileW" => {
            let path = win_path(p, &cstr(p, a[0], w)?);
            match crate::fs::remove_typed_as(&path, p.uid, p.gid, false) { Ok(()) => ok_clear(p, 1), Err(crate::fs::FsError::NotFound) => fail(p, ERROR_FILE_NOT_FOUND, 0), Err(_) => fail(p, ERROR_ACCESS_DENIED, 0) }
        }
        "CreateDirectoryA" | "CreateDirectoryW" => {
            let path = win_path(p, &cstr(p, a[0], w)?);
            if crate::fs::lookup(&path).is_ok() { return fail(p, ERROR_ALREADY_EXISTS, 0); }
            match crate::fs::mkdir_as(&path, p.uid, p.gid) { Ok(()) => ok_clear(p, 1), Err(crate::fs::FsError::NotFound) => fail(p, ERROR_PATH_NOT_FOUND, 0), Err(_) => fail(p, ERROR_ACCESS_DENIED, 0) }
        }
        "RemoveDirectoryA" | "RemoveDirectoryW" => {
            let Ok(raw) = cstr(p, a[0], w) else { return fail(p, ERROR_INVALID_PARAMETER, 0xffff_ffff); };
            if raw.is_empty() { return fail(p, ERROR_PATH_NOT_FOUND, 0xffff_ffff); }
            let path = win_path(p, &raw);
            match crate::fs::lookup(&path) { Ok(n) if n.is_dir() => {}, Ok(_) => return fail(p, 267, 0), Err(_) => return fail(p, ERROR_FILE_NOT_FOUND, 0) } // ERROR_DIRECTORY
            if crate::fs::list(&path).map(|l| !l.is_empty()).unwrap_or(false) { return fail(p, ERROR_DIR_NOT_EMPTY, 0); }
            match crate::fs::remove_typed_as(&path, p.uid, p.gid, true) { Ok(()) => ok_clear(p, 1), Err(crate::fs::FsError::Exists) => fail(p, ERROR_DIR_NOT_EMPTY, 0), Err(_) => fail(p, ERROR_ACCESS_DENIED, 0) }
        }
        "MoveFileA" | "MoveFileW" | "MoveFileExA" | "MoveFileExW" => {
            let (Ok(raw_src), Ok(raw_dst)) = (cstr(p, a[0], w), cstr(p, a[1], w)) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
            if raw_src.is_empty() || raw_dst.is_empty() { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let (src, dst) = (win_path(p, &raw_src), win_path(p, &raw_dst));
            if name.starts_with("MoveFileEx") && a[2] & !1 != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let replace = name.starts_with("MoveFileEx") && a[2] & 1 != 0; // MOVEFILE_REPLACE_EXISTING
            match crate::linux::rename(p, &src, &dst, !replace) { Ok(_) => ok_clear(p, 1), Err(-2) => fail(p, ERROR_FILE_NOT_FOUND, 0), Err(-17) => fail(p, ERROR_ALREADY_EXISTS, 0), Err(_) => fail(p, ERROR_ACCESS_DENIED, 0) }
        }
        "CopyFileA" | "CopyFileW" => {
            let (Ok(raw_src), Ok(raw_dst)) = (cstr(p, a[0], w), cstr(p, a[1], w)) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
            if raw_src.is_empty() || raw_dst.is_empty() { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let (src, dst) = (win_path(p, &raw_src), win_path(p, &raw_dst));
            match crate::fs::copy_atomic_as(&src, &dst, p.uid, p.gid, a[2] != 0) {
                Ok(()) => ok_clear(p, 1),
                Err(crate::fs::FsError::Exists) => fail(p, ERROR_FILE_EXISTS, 0),
                Err(crate::fs::FsError::NotFound) => fail(p, ERROR_FILE_NOT_FOUND, 0),
                Err(crate::fs::FsError::Quota) => fail(p, 112, 0),
                Err(_) => fail(p, ERROR_ACCESS_DENIED, 0),
            }
        }
        "GetFileAttributesA" | "GetFileAttributesW" => {
            let path = win_path(p, &cstr(p, a[0], w)?);
            match crate::fs::lookup(&path) { Ok(n) => ok_clear(p, file_attrs(&path, &n) as u64), Err(_) => fail(p, ERROR_FILE_NOT_FOUND, 0xFFFF_FFFF) }
        }
        "GetFileAttributesExA" | "GetFileAttributesExW" => {
            if a[1] as u32 != 0 || a[2] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let Ok(raw) = cstr(p, a[0], w) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
            if raw.is_empty() { return fail(p, ERROR_PATH_NOT_FOUND, 0); }
            let path = win_path(p, &raw);
            let Ok(n) = crate::fs::lookup(&path) else { return fail(p, ERROR_FILE_NOT_FOUND, 0) };
            let mut b = [0u8; 36];
            b[0..4].copy_from_slice(&file_attrs(&path, &n).to_le_bytes());
            let ft = unix_to_filetime(n.mtime()).to_le_bytes();
            b[4..12].copy_from_slice(&ft);
            b[12..20].copy_from_slice(&ft);
            b[20..28].copy_from_slice(&ft);
            let sz = n.size() as u64; b[28..32].copy_from_slice(&((sz >> 32) as u32).to_le_bytes()); b[32..36].copy_from_slice(&(sz as u32).to_le_bytes());
            if copy_out(p, a[2], &b).is_err() { return fail(p, 998, 0); } ok_clear(p, 1)
        }
        "SetFileAttributesA" | "SetFileAttributesW" => {
            let Ok(raw) = cstr(p, a[0], w) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
            if raw.is_empty() { return fail(p, ERROR_PATH_NOT_FOUND, 0); }
            let attrs = a[1] as u32;
            if attrs & !(0x01 | 0x80 | 0x2126 | 0x10) != 0 { return fail(p, ERROR_NOT_SUPPORTED, 0); }
            let path = win_path(p, &raw);
            let Ok(n) = crate::fs::lookup(&path) else { return fail(p, ERROR_FILE_NOT_FOUND, 0); };
            let cur_mode = *n.mode.lock();
            let new_mode = if attrs & 0x01 != 0 { cur_mode & !0o222 } else { cur_mode | 0o200 };
            match crate::fs::chmod_as(&path, new_mode, p.uid, p.gid) {
                Ok(()) => {
                    n.dos_attrs.store(0x80000000 | (attrs & 0x2126),core::sync::atomic::Ordering::Relaxed);
                    ok_clear(p,1)
                },
                Err(crate::fs::FsError::NotFound) => fail(p, ERROR_FILE_NOT_FOUND, 0),
                Err(_) => fail(p, ERROR_ACCESS_DENIED, 0),
            }
        }
        "FindFirstFileA" | "FindFirstFileW" | "FindFirstFileExA" | "FindFirstFileExW" => {
            let Ok(pat) = cstr(p, a[0], w) else { return fail(p, ERROR_INVALID_PARAMETER, INVALID_HANDLE); }; let out = if name.contains("Ex") { a[2] } else { a[1] };
            if pat.is_empty() || out == 0 { return fail(p, ERROR_INVALID_PARAMETER, INVALID_HANDLE); }
            if name.contains("Ex") && (a[1] as u32 > 1 || a[3] as u32 != 0 || arg(p, f, 4)? != 0 || arg(p, f, 5)? as u32 & !2 != 0) { return fail(p, 120, INVALID_HANDLE); }
            let hits = match find_matches(p, pat) {
                Ok(hits) => hits,
                Err(code) => return fail(p, code, INVALID_HANDLE),
            };
            let Some(first) = hits.first().cloned() else { return fail(p, ERROR_FILE_NOT_FOUND, INVALID_HANDLE) };
            if find_data(p, out, &first.0, first.1, first.2, w).is_err() { return fail(p, 998, INVALID_HANDLE); }
            let h = with(p, |s| { let h = s.next_find; s.next_find += 4; s.finds.insert(h, (hits, 1)); h }); ok_clear(p, h)
        }
        "FindNextFileA" | "FindNextFileW" => {
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let e = with(p, |s| s.finds.get_mut(&a[0]).map(|(v, i)| { let e = v.get(*i).cloned(); if e.is_some() { *i += 1; } e }));
            match e { None => fail(p, ERROR_INVALID_HANDLE, 0), Some(None) => fail(p, ERROR_NO_MORE_FILES, 0), Some(Some(e)) => { if find_data(p, a[1], &e.0, e.1, e.2, w).is_err() { return fail(p, 998, 0); } Ok(1) } }
        }
        "FindClose" => { if with(p, |s| s.finds.remove(&a[0]).is_some()) { Ok(1) } else { fail(p, ERROR_INVALID_HANDLE, 0) } },
        "SetThreadExecutionState" => {
            // HKOS has no automatic sleep transition. Preserve continuous requests
            // per thread and return the previous state for restoration.
            let flags=a[0] as u32;
            if flags & !0x8000_0043 != 0 || flags & 0x40 != 0 && flags & 0x8000_0000 == 0 {
                return fail(p,ERROR_INVALID_PARAMETER,0)
            }
            let tid=sched::current_tid();
            Ok(with(p,|s|{
                let old=s.execution_state.get(&tid).copied().unwrap_or(0x8000_0000);
                if flags & 0x8000_0000 != 0 {s.execution_state.insert(tid,flags);}
                old as u64
            }))
        }
        "SetFileTime" => {
            let Some(fd)=h2fd(a[0]) else {return fail(p,ERROR_INVALID_HANDLE,0)};
            let file=match p.handles.lock().get(fd,RIGHT_WRITE){
                Ok(process::Handle{obj:Object::File(file),..}) if file.writable && !file.node.readonly=>file,
                _=>return fail(p,ERROR_ACCESS_DENIED,0)
            };
            let mut times=[0u64;3];
            for (dst,ptr) in times.iter_mut().zip(&a[1..]){
                if *ptr!=0 {let Ok(v)=get64(p,*ptr)else{return fail(p,998,0)};*dst=v;}
            }
            // Native files have a single modification time with second precision.
            if !matches!(times[2],0|u64::MAX) {
                let Some(seconds)=(times[2]/10_000_000).checked_sub(11_644_473_600)else{return fail(p,ERROR_INVALID_PARAMETER,0)};
                if file.path.starts_with("/mnt/")||file.path.starts_with("/drives/"){return fail(p,ERROR_NOT_SUPPORTED,0)}
                file.node.set_mtime(seconds);
            } else if times[..2].iter().any(|&v|!matches!(v,0|u64::MAX)){return fail(p,ERROR_NOT_SUPPORTED,0)}
            Ok(1)
        }
        "GetFileInformationByHandleEx" => {
            let Some(file)=file_of(p,a[0]) else{return fail(p,ERROR_INVALID_HANDLE,0)};
            let mut info=[0u8;40];
            let attrs=file_attrs(&file.path,&file.node);
            let len=match a[1] as u32 {
                0 => { // FileBasicInfo, using the same VFS timestamp as GetFileTime.
                    let stamp=unix_to_filetime(file.node.mtime()).to_le_bytes();
                    for field in info[..32].chunks_exact_mut(8) { field.copy_from_slice(&stamp); }
                    info[32..36].copy_from_slice(&attrs.to_le_bytes());
                    40
                }
                1 => { // FileStandardInfo
                    let size=file.node.size() as u64;
                    info[..8].copy_from_slice(&size.next_multiple_of(4096).to_le_bytes());
                    info[8..16].copy_from_slice(&size.to_le_bytes());
                    info[16..20].copy_from_slice(&1u32.to_le_bytes());
                    info[21]=file.node.is_dir() as u8;
                    24
                }
                9 => { // FileAttributeTagInfo
                    info[..4].copy_from_slice(&attrs.to_le_bytes());
                    8
                }
                _ => return fail(p,ERROR_INVALID_PARAMETER,0),
            };
            if (a[3] as u32) < len as u32 { return fail(p,122,0); }
            if copy_out(p,a[2],&info[..len]).is_err(){return fail(p,998,0)}
            Ok(1)
        }
        "GetFileTime" | "GetFileInformationByHandle" => {
            let Some(file)=file_of(p,a[0]) else{return fail(p,ERROR_INVALID_HANDLE,0)};
            // VFS currently exposes only one persistent timestamp.
            let stamp=unix_to_filetime(file.node.mtime());
            if name=="GetFileTime" {
                for &dst in &a[1..] {if dst!=0 && put64(p,dst,stamp).is_err(){return fail(p,998,0)}}
            } else {
                let mut info=[0u8;52];
                info[..4].copy_from_slice(&file_attrs(&file.path,&file.node).to_le_bytes());
                for off in [4,12,20]{info[off..off+8].copy_from_slice(&stamp.to_le_bytes());}
                let size=file.node.size() as u64;
                info[32..36].copy_from_slice(&((size>>32)as u32).to_le_bytes());
                info[36..40].copy_from_slice(&(size as u32).to_le_bytes());
                info[40..44].copy_from_slice(&1u32.to_le_bytes());
                if copy_out(p,a[1],&info).is_err(){return fail(p,998,0)}
            }
            Ok(1)
        }
        "GetFileSize" => {
            let Some(file) = file_of(p, a[0]) else { return fail(p, ERROR_INVALID_HANDLE, 0xffff_ffff) };
            let sz = file.node.size() as u64; if put32(p, a[1], (sz >> 32) as u32).is_err() { return fail(p, 998, 0xffff_ffff); } ok_clear(p, sz & 0xffff_ffff)
        }
        "GetFileSizeEx" => { if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); } let Some(file) = file_of(p, a[0]) else { return fail(p, ERROR_INVALID_HANDLE, 0) }; if put64(p, a[1], file.node.size() as u64).is_err() { return fail(p, 998, 0); } Ok(1) }
        "GetFileType" => {
            if with(p, |s| s.pipe_handles.contains_key(&a[0])) { return Ok(3); }
            let Some(fd) = h2fd(a[0]) else { return fail(p, ERROR_INVALID_HANDLE, 0) };
            match p.handles.lock().get(fd, 0) { Ok(h) => Ok(match h.obj { Object::File(_) => 1, Object::Pipe(_) => 3, _ => 2 }), Err(_) => fail(p, ERROR_INVALID_HANDLE, 0) }
        }
        "SetFilePointer" | "SetFilePointerEx" => {
            let Some(file) = file_of(p, a[0]) else { return fail(p, ERROR_INVALID_HANDLE, if name.ends_with("Ex") { 0 } else { 0xffff_ffff }) };
            let ex = name.ends_with("Ex");
            let d = if ex { a[1] as i64 } else { let hi = if a[2] != 0 { get32(p, a[2])? as i32 as i64 } else { (a[1] as u32 as i32 as i64) >> 63 }; if a[2] != 0 { (hi << 32) | (a[1] as u32 as i64) } else { a[1] as u32 as i32 as i64 } };
            let how = a[3];
            let failure = if ex { 0 } else { 0xffff_ffff };
            let size = file.node.size() as i64;
            let mut cursor = file.pos.lock(); let cur = *cursor as i64;
            let base = match how { 0 => 0, 1 => cur, 2 => size, _ => return fail(p, ERROR_INVALID_PARAMETER, failure) };
            let Some(np) = base.checked_add(d) else { return fail(p, ERROR_INVALID_PARAMETER, failure) };
            if !ex && a[2] == 0 && np > u32::MAX as i64 { return fail(p, ERROR_INVALID_PARAMETER, failure); }
            if np < 0 { return fail(p, 131, failure); }
            *cursor = np as usize; drop(cursor);
            if ex { put64(p, a[2], np as u64)?; Ok(1) } else { if a[2] != 0 { put32(p, a[2], (np >> 32) as u32)?; } ok_clear(p, np as u64 & 0xffff_ffff) }
        }
        "SetEndOfFile" => {
            let Some(file) = file_of(p, a[0]) else { return fail(p, ERROR_INVALID_HANDLE, 0) };
            let pos = *file.pos.lock(); if pos > 1usize << 34 { return fail(p, ERROR_INVALID_PARAMETER, 0); } match file.set_len(pos) { Ok(()) => Ok(1), Err(_) => fail(p, ERROR_ACCESS_DENIED, 0) }
        }
        "GetCommandLineA" => Ok(with(p, |s| s.cmd_a)),
        "GetCommandLineW" => Ok(with(p, |s| s.cmd_w)),
        "GetLastError" => Ok(sched::win_last_error() as u64),
        "SetLastError" => { sched::set_win_last_error(a[0] as u32); Ok(0) }
        "GetModuleHandleA" | "GetModuleHandleW" => if a[0] == 0 { Ok(with(p, |s| s.image_base)) } else { let n = cstr(p, a[0], w)?; match loaded_module(p, &n) { Some(h) => Ok(h), None => fail(p, ERROR_MOD_NOT_FOUND, 0) } },
        "GetModuleHandleExA" | "GetModuleHandleExW" => {
            let flags = a[0] as u32;
            if a[2] == 0 || (flags & !7) != 0 || (flags & 3) == 3 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let h = if flags & 4 != 0 {
                match with(p, |s| if a[1] >= s.image_base && a[1] - s.image_base < s.image_size { Some(s.image_base) } else { s.libraries.iter().find(|l| a[1] >= l.base && a[1] - l.base < l.size).map(|l| l.base) }) {
                    Some(h) => h, None => return fail(p, ERROR_MOD_NOT_FOUND, 0),
                }
            } else if a[1] == 0 { with(p, |s| s.image_base) } else {
                match loaded_module(p, &cstr(p, a[1], w)?) { Some(h) => h, None => return fail(p, ERROR_MOD_NOT_FOUND, 0) }
            };
            put64(p, a[2], h)?;
            with(p, |s| {
                if let Some(l) = s.libraries.iter_mut().find(|l| l.base == h) {
                    if flags & 1 != 0 { l.pinned = true; }
                    if flags & 2 == 0 { l.ref_count = l.ref_count.saturating_add(1); }
                }
            });
            ok_clear(p, 1)
        }
        "SetDllDirectoryA" | "SetDllDirectoryW" => {
            let dir = if a[0] == 0 { None } else {
                let value = cstr(p, a[0], w)?;
                if value.is_empty() { None } else { Some(win_path(p, &value)) }
            };
            with(p, |s| s.dll_directory = dir);
            Ok(1)
        }
        "SetDefaultDllDirectories" => {
            let mask = a[0] as u32;
            if mask == 0 || mask & !0x1e00 != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            with(p, |s| s.dll_search = mask);
            Ok(1)
        }
        "LoadLibraryA" | "LoadLibraryW" | "LoadLibraryExA" | "LoadLibraryExW" => {
            const LOAD_LIBRARY_AS_DATAFILE: u64 = 0x2;
            const ALLOWED_EX_FLAGS: u64 = 0x2 | 0x8 | 0x10 | 0x20 | 0x40 | 0x100 | 0x200 | 0x400 | 0x800 | 0x1000;
            if name.starts_with("LoadLibraryEx") && (a[1] != 0 || (a[2] & !ALLOWED_EX_FLAGS) != 0) {
                return fail(p, ERROR_INVALID_PARAMETER, 0);
            }
            let as_datafile = name.starts_with("LoadLibraryEx") && (a[2] & LOAD_LIBRARY_AS_DATAFILE) != 0;
            if a[0] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let name_arg = cstr(p, a[0], w)?;
            if name_arg.is_empty() { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let qualified = name_arg.contains(['/', '\\', ':']);
            let flags = if name.starts_with("LoadLibraryEx") { a[2] as u32 } else { 0 };
            if (flags & 0x100 != 0 && !qualified) || (flags & 8 != 0 && flags & 0x1f00 != 0) {
                return fail(p, ERROR_INVALID_PARAMETER, 0);
            }
            if !qualified {
                if let Some(h) = module_handle(&dll_name(&name_arg)) { return ok_clear(p, h); }
                if name_arg == "." || name_arg == ".." { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            }
            let path = if qualified { win_path(p, &name_arg) } else {
                let (exe, user, default) = with(p, |s| (s.module_path.clone(), s.dll_directory.clone(), s.dll_search));
                let mask = if flags & 0x1e00 != 0 { flags } else { default };
                let native = win_path(p, &exe);
                let parent = native.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
                let leaf = if name_arg.contains('.') { name_arg } else { format!("{}.dll", name_arg) };
                let system = win_path(p, r"C:\Windows\System32");
                let dirs = [
                    (mask & 0x1200 != 0).then_some(parent),
                    user.as_deref().filter(|_| mask & 0x1400 != 0),
                    (mask & 0x1800 != 0).then_some(system.as_str()),
                ];
                let mut found = None;
                for dir in dirs.into_iter().flatten() {
                    let candidate = format!("{}/{}", dir.trim_end_matches('/'), leaf);
                    match library_path(p, &candidate) {
                        Ok(path) => { found = Some(path); break; }
                        Err(-2) => continue,
                        Err(_) => return fail(p, 193, 0),
                    }
                }
                let Some(path) = found else { return fail(p, ERROR_MOD_NOT_FOUND, 0); };
                path
            };
            let result = load_library(p, f, &path, as_datafile);
            #[cfg(debug_assertions)]
            if let Err(status) = result {
                crate::kprintln!("HKOS_DLL_LOOKUP pid={} path={:?} status={}",p.pid,path,status);
            }
            match result {
                Err(-16) => fail(p, 170, 0),
                Ok(h) => ok_clear(p, h), Err(-2) => fail(p, ERROR_MOD_NOT_FOUND, 0),
                Err(ENOMEM) => fail(p, ERROR_NOT_ENOUGH_MEMORY, 0), Err(_) => fail(p, 193, 0),
            }
        }
        "FreeLibrary" => {
            if module_group(a[0]).is_some() { return Ok(1); }
            let action = dll_release_action(p,a[0]);
            match action {
                None => fail(p, ERROR_INVALID_HANDLE, 0),
                Some(None) => Ok(1),
                Some(Some((base, size, entry))) => {
                    if entry != 0 {
                        let mut steps = VecDeque::new();
                        steps.push_back((entry, [base, 0, 0, 0]));
                        let mut c = Cont::new(f, steps, Finish::Detach(base, size, None));
                        c.last = 1;
                        return run(p, f, c);
                    }
                    release_dll_tls(p,base);
                    if p.space.lock().unmap(base, size)? { crate::arch::smp::shootdown(); }
                    Ok(1)
                }
            }
        }
        "GetProcAddress" => {
            if module_group(a[0]).is_none() && !with(p, |s| s.image_base == a[0] || s.libraries.iter().any(|l| l.base == a[0])) {
                return fail(p, ERROR_INVALID_HANDLE, 0);
            }
            if a[1] == 0 { return fail(p, ERROR_PROC_NOT_FOUND, 0); }
            let sym = if a[1] < 0x10000 {
                Symbol::Ordinal(a[1] as u16)
            } else {
                let fname = cstr_a(p, a[1])?;
                if fname.is_empty() { return fail(p, ERROR_PROC_NOT_FOUND, 0); }
                Symbol::Name(fname)
            };
            match resolve_proc_address(p, a[0], &sym, 0) {
                Ok(Some(addr)) => ok_clear(p, addr),
                Ok(None) => {
                    #[cfg(debug_assertions)]
                    if let Symbol::Name(ref import) = sym {
                        static MISSES: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
                        if MISSES.fetch_add(1, core::sync::atomic::Ordering::Relaxed) < 256 {
                            crate::kprintln!("HKOS_WIN_MISSING_EXPORT pid={} module={:#x} name={:?}", p.pid, a[0], import.get(..128).unwrap_or(import));
                        }
                    }
                    fail(p, ERROR_PROC_NOT_FOUND, 0)
                },
                Err(err) => fail(p, err, 0),
            }
        }
        "GetModuleFileNameA" | "GetModuleFileNameW" => {
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let path = if a[0]==0 || a[0]==with(p,|s| s.image_base) { with(p,|s| s.module_path.clone()) }
                else if let Some(path)=with(p,|s| s.libraries.iter().find(|l| l.base==a[0]).map(|l| l.path.clone())) { to_win(&path) }
                else { return fail(p,ERROR_INVALID_HANDLE,0); };
            let cap = a[2] & 0xffff_ffff;
            if cap == 0 { return fail(p, ERROR_INSUFFICIENT_BUFFER, 0); }
            match put_str(p, a[1], cap, &path, w) {
                Err(_) => fail(p, 998, 0),
                Ok(Ok(n)) => ok_clear(p, n),
                Ok(Err(_)) => {
                    let mut bytes: Vec<u8> = if w {
                        path.encode_utf16().take((cap - 1) as usize).flat_map(|u| u.to_le_bytes()).collect()
                    } else { path.as_bytes().iter().copied().take((cap - 1) as usize).collect() };
                    bytes.push(0); if w { bytes.push(0); }
                    if copy_out(p, a[1], &bytes).is_err() { return fail(p, 998, 0); }
                    fail(p, ERROR_INSUFFICIENT_BUFFER, cap)
                }
            }
        }
        "GetLogicalDrives" => {
            let mut mask = 1u64 << ('C' as u32 - 'A' as u32);
            for d in crate::fs::foreign::drives() { if let Some(c) = d.letter { if c.is_ascii_uppercase() { mask |= 1u64 << (c as u32 - 'A' as u32); } } }
            Ok(mask)
        }
        "GetLogicalDriveStringsA" | "GetLogicalDriveStringsW" => {
            let mut letters: Vec<char> = vec!['C'];
            for d in crate::fs::foreign::drives() {
                if let Some(c) = d.letter {
                    if c.is_ascii_uppercase() && !letters.contains(&c) { letters.push(c); }
                }
            }
            letters.sort_unstable();
            let need = (letters.len() * 4 + 1) as u64;
            let cap = a[0] & 0xffff_ffff;
            if cap < need || a[1] == 0 { return Ok(need); }
            let mut bytes = Vec::with_capacity(if w { (need as usize) * 2 } else { need as usize });
            for c in letters {
                if w {
                    for u in [c as u16, b':' as u16, b'\\' as u16, 0u16] { bytes.extend_from_slice(&u.to_le_bytes()); }
                } else {
                    bytes.extend_from_slice(&[c as u8, b':', b'\\', 0]);
                }
            }
            if w { bytes.extend_from_slice(&[0, 0]); } else { bytes.push(0); }
            if copy_out(p, a[1], &bytes).is_err() { return fail(p, 998, 0); }
            ok_clear(p, need - 1)
        }
        "GetDriveTypeA" | "GetDriveTypeW" => {
            // DRIVE_UNKNOWN=0, DRIVE_NO_ROOT_DIR=1, DRIVE_REMOVABLE=2, DRIVE_FIXED=3, DRIVE_REMOTE=4, DRIVE_CDROM=5
            if a[0] == 0 { return Ok(3); }
            let Ok(raw) = cstr(p, a[0], w) else { return Ok(1); };
            let b = raw.as_bytes();
            if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
                let ch = (b[0] as char).to_ascii_uppercase();
                if let Some(d) = crate::fs::foreign::drives().into_iter().find(|d| d.letter == Some(ch)) {
                    return Ok(medium_to_drive_type(d.vol.medium));
                }
                return Ok(if ch == 'C' { 3 } else { 1 });
            }
            let path = win_path(p, &raw);
            if path == "/drives" || path.starts_with("/drives/") || path == "/mnt" || path.starts_with("/mnt/") {
                if let Some(d) = crate::fs::foreign::drives().into_iter().find(|d| {
                    d.vol.path.as_deref().is_some_and(|vp| path == vp || path.starts_with(&format!("{}/", vp)))
                }) {
                    return Ok(medium_to_drive_type(d.vol.medium));
                }
            }
            if crate::fs::lookup(&path).is_ok() { Ok(3) } else { Ok(1) }
        }
        "GetDiskFreeSpaceExA" | "GetDiskFreeSpaceExW" => {
            let path = if a[0] == 0 { with(p, |s| s.cwd.clone()) } else { let Ok(raw) = cstr(p,a[0],w) else { return fail(p,ERROR_INVALID_PARAMETER,0); }; if raw.is_empty() { return fail(p,ERROR_INVALID_PARAMETER,0); } win_path(p,&raw) };
            if crate::fs::stat_as(&path, p.uid, p.gid).is_err() { return fail(p, ERROR_PATH_NOT_FOUND, 0); }
            if path == "/drives" || path.starts_with("/drives/") || path == "/mnt" || path.starts_with("/mnt/") {
                let Some((total, _used, free)) = crate::fs::foreign::volume_usage(&path) else { return fail(p, ERROR_NOT_SUPPORTED, 0); };
                if put64(p, a[1], free).is_err() || put64(p, a[2], total).is_err() || put64(p, a[3], free).is_err() { return fail(p, 998, 0); }
                return ok_clear(p, 1);
            }
            let Some((used,total)) = crate::fs::persist::usage() else { return fail(p,ERROR_NOT_SUPPORTED,0); };
            let free = total.saturating_sub(used).saturating_mul(4096);
            let available = free.min(crate::fs::quota_available(p.uid));
            if put64(p,a[1],available).is_err() || put64(p,a[2],total.saturating_mul(4096)).is_err() || put64(p,a[3],free).is_err() { return fail(p,998,0); }
            ok_clear(p,1)
        }
        "GetCurrentDirectoryA" | "GetCurrentDirectoryW" => {
            let c = to_win(&with(p, |s| s.cwd.clone()));
            match put_str(p, a[1], a[0] & 0xffff_ffff, &c, w) { Ok(Ok(n)) => Ok(n), Ok(Err(need)) => Ok(need), Err(_) => fail(p, 998, 0) }
        }
        "SetCurrentDirectoryA" | "SetCurrentDirectoryW" => {
            let Ok(raw) = cstr(p, a[0], w) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
            if raw.is_empty() { return fail(p, ERROR_PATH_NOT_FOUND, 0); }
            let path = win_path(p, &raw);
            match crate::fs::lookup(&path) { Ok(n) if n.is_dir() => { if crate::fs::access(&path, p.uid, p.gid, 1).is_err() { return fail(p, ERROR_ACCESS_DENIED, 0); } with(p, |s| s.cwd = path); ok_clear(p, 1) } _ => fail(p, ERROR_PATH_NOT_FOUND, 0) }
        }
        "GetFullPathNameA" | "GetFullPathNameW" => {
            let Ok(raw) = cstr(p, a[0], w) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
            if raw.is_empty() { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let full = to_win(&win_path(p, &raw));
            match put_str(p, a[2], a[1] & 0xffff_ffff, &full, w) {
                Ok(Ok(n)) => {
                    if a[3] != 0 {
                        let prefix = &full[..full.rfind('\\').map(|i| i + 1).unwrap_or(0)];
                        let off = if w { prefix.encode_utf16().count() * 2 } else { prefix.len() } as u64;
                        let part = if full.ends_with('\\') { 0 } else { match a[2].checked_add(off) { Some(v) => v, None => return fail(p, 998, 0) } };
                        if put64(p, a[3], part).is_err() { return fail(p, 998, 0); }
                    }
                    Ok(n)
                }
                Ok(Err(need)) => Ok(need), Err(_) => fail(p, 998, 0),
            }
        }
        "GetTempPathA" | "GetTempPathW" | "GetTempPath2A" | "GetTempPath2W" => {
            if crate::fs::lookup("/tmp").is_err() { let _ = crate::fs::mkdir_as("/tmp", p.uid, p.gid); }
            match put_str(p, a[1], a[0] & 0xffff_ffff, "C:\\tmp\\", w) { Ok(Ok(n)) => Ok(n), Ok(Err(need)) => Ok(need), Err(_) => fail(p, 998, 0) }
        }
        "GetTempFileNameA" | "GetTempFileNameW" => {
            let Ok(path_raw) = cstr(p, a[0], w) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
            let Ok(prefix_raw) = cstr(p, a[1], w) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
            if path_raw.is_empty() || a[3] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let dir = win_path(p, &path_raw);
            if !crate::fs::lookup(&dir).is_ok_and(|n| n.is_dir()) { return fail(p, ERROR_PATH_NOT_FOUND, 0); }
            let mut prefix: String = prefix_raw.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').take(3).collect();
            if prefix.is_empty() { prefix.push_str("tmp"); }
            let u_unique = (a[2] & 0xffff) as u16;
            let dir_trim = dir.trim_end_matches('/');
            if u_unique != 0 {
                let hkos_path = format!("{}/{}{:04X}.TMP", dir_trim, prefix, u_unique);
                let full = to_win(&hkos_path);
                return match put_str(p, a[3], 260, &full, w) {
                    Ok(Ok(_)) => ok_clear(p, u_unique as u64),
                    Ok(Err(_)) => fail(p, ERROR_INSUFFICIENT_BUFFER, 0),
                    Err(_) => fail(p, 998, 0),
                };
            }
            for _ in 0..256 {
                let id = with(p, |s| {
                    let cur = if s.temp_seq == 0 { 1 } else { s.temp_seq };
                    s.temp_seq = cur.wrapping_add(1);
                    if s.temp_seq == 0 { s.temp_seq = 1; }
                    cur
                });
                let hkos_path = format!("{}/{}{:04X}.TMP", dir_trim, prefix, id);
                if crate::fs::lookup(&hkos_path).is_err() {
                    let fl = crate::fs::O_CREATE | crate::fs::O_WRITE;
                    if crate::fs::open_as(&hkos_path, fl, p.uid, p.gid).is_ok() {
                        let full = to_win(&hkos_path);
                        return match put_str(p, a[3], 260, &full, w) {
                            Ok(Ok(_)) => ok_clear(p, id as u64),
                            Ok(Err(_)) => fail(p, ERROR_INSUFFICIENT_BUFFER, 0),
                            Err(_) => fail(p, 998, 0),
                        };
                    }
                }
            }
            fail(p, ERROR_FILE_EXISTS, 0)
        }
        "ConvertThreadToFiber" | "ConvertThreadToFiberEx" => {
            let tid = sched::current_tid();
            let handle = with(p, |s| {
                if s.thread_fiber.contains_key(&tid) { return None; }
                let h = 0x4649_0000u64.wrapping_add(s.next_fiber);
                s.next_fiber = s.next_fiber.wrapping_add(1);
                s.fibers.insert(h, Fiber { data: a[0], _entry: 0 });
                s.thread_fiber.insert(tid, h);
                Some(h)
            });
            match handle { Some(h) => ok_clear(p, h), None => fail(p, 1280, 0) }
        }
        "ConvertFiberToThread" => {
            let tid = sched::current_tid();
            let ok = with(p, |s| match s.thread_fiber.remove(&tid) {
                Some(h) => { s.fibers.remove(&h); true }
                None => false,
            });
            if ok { ok_clear(p, 1) } else { fail(p, 1281, 0) }
        }
        "IsThreadAFiber" => {
            let tid = sched::current_tid();
            Ok(if with(p, |s| s.thread_fiber.contains_key(&tid)) { 1 } else { 0 })
        }
        "GetCurrentFiber" => {
            let tid = sched::current_tid();
            Ok(with(p, |s| s.thread_fiber.get(&tid).copied().unwrap_or(0)))
        }
        "GetFiberData" => {
            let tid = sched::current_tid();
            Ok(with(p, |s| s.thread_fiber.get(&tid).and_then(|h| s.fibers.get(h)).map(|fb| fb.data).unwrap_or(0)))
        }
        "CreateFiber" | "CreateFiberEx" => {
            let (entry, param) = if name == "CreateFiberEx" { (a[3], arg(p, f, 4)?) } else { (a[1], a[2]) };
            if entry == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let h = with(p, |s| {
                let h = 0x4649_0000u64.wrapping_add(s.next_fiber);
                s.next_fiber = s.next_fiber.wrapping_add(1);
                s.fibers.insert(h, Fiber { data: param, _entry: entry });
                h
            });
            ok_clear(p, h)
        }
        "DeleteFiber" => {
            with(p, |s| {
                s.fibers.remove(&a[0]);
                s.thread_fiber.retain(|_, &mut h| h != a[0]);
            });
            Ok(0)
        }
        "GetEnvironmentVariableA" | "GetEnvironmentVariableW" => {
            let Ok(k) = cstr(p, a[0], w) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
            if k.is_empty() || k.contains('=') { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            #[cfg(debug_assertions)]
            if k.to_ascii_lowercase().ends_with("enablewritexorexecute") {
                crate::kprintln!("HKOS_WIN_WX_CONFIG pid={} dotnet={} found={} cap={}",p.pid,k.starts_with("DOTNET_"),env_get(p,&k).is_some(),a[2] as u32);
            }
            match env_get(p, &k) { None => fail(p, ERROR_ENVVAR_NOT_FOUND, 0), Some(v) => match put_str(p, a[1], a[2] & 0xffff_ffff, &v, w) { Ok(Ok(n)) => ok_clear(p, n), Ok(Err(need)) => Ok(need), Err(_) => fail(p, 998, 0) } }
        }
        "SetEnvironmentVariableA" | "SetEnvironmentVariableW" => {
            let Ok(k) = cstr(p, a[0], w) else { return fail(p, ERROR_INVALID_PARAMETER, 0); }; if k.is_empty() || k.contains('=') { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let v = if a[1] == 0 { None } else { match cstr(p, a[1], w) { Ok(v) => Some(v), Err(_) => return fail(p, ERROR_INVALID_PARAMETER, 0) } };
            let changed = set_process_env(p,k,v);
            if changed { Ok(1) } else if a[1] == 0 { fail(p, ERROR_ENVVAR_NOT_FOUND, 0) } else { fail(p, ERROR_NOT_ENOUGH_MEMORY, 0) }
        }
        "GetEnvironmentStringsA" | "GetEnvironmentStrings" | "GetEnvironmentStringsW" => {
            let env = with(p, |s| s.env.clone());
            let blk = build_env_block(&env,w);
            let at = heap_bytes(p, &blk)?; with(p, |s| s.env_blocks.push(at)); Ok(at)
        }
        "FreeEnvironmentStringsA" | "FreeEnvironmentStringsW" => {
            let owned = with(p, |s| match s.env_blocks.iter().position(|&v| v == a[0]) { Some(i) => { s.env_blocks.swap_remove(i); true }, None => false });
            if owned && heap_free(p, a[0]) { Ok(1) } else { fail(p, ERROR_INVALID_PARAMETER, 0) }
        }
        "ExpandEnvironmentStringsA" | "ExpandEnvironmentStringsW" => {
            let src = cstr(p, a[0], w)?; let out = expand_env_string(p,&src);
            match put_str(p, a[1], a[2] & 0xffff_ffff, &out, w)? { Ok(n) => Ok(n + 1), Err(need) => Ok(need) }
        }
        "GetCurrentProcessId" => Ok(p.pid),
        "MulDiv" => {
            let product=(a[0] as i32 as i64)*(a[1] as i32 as i64);
            let d=a[2] as i32 as i64;
            if d==0 {return Ok(u32::MAX as u64)}
            let magnitude=(product.abs()+d.abs()/2)/d.abs();
            let value=if magnitude>i32::MAX as i64 {-1} else if (product<0)!=(d<0) {-magnitude} else {magnitude};
            Ok(value as u32 as u64)
        }
        "GetCurrentThreadId" => Ok(sched::current_tid()),
        "GetProcessIdOfThread" => {
            if a[0] == u64::MAX - 1 { return Ok(p.pid); }
            let valid = with(p, |s| s.events.get(&a[0]).is_some_and(|o| matches!(&*o.lock(), WaitObject::Thread { .. })));
            if valid { Ok(p.pid) } else { fail(p, ERROR_INVALID_HANDLE, 0) }
        },
        "GetThreadId" | "GetThreadIOPendingFlag" => {
            let tid = if a[0] == u64::MAX - 1 {
                sched::current_tid()
            } else {
                let found = with(p, |s| s.events.get(&a[0]).and_then(|o| match &*o.lock() {
                    WaitObject::Thread { tid, .. } => Some(*tid),
                    _ => None,
                }));
                let Some(tid) = found else { return fail(p, ERROR_INVALID_HANDLE, 0); };
                tid
            };
            if name == "GetThreadId" { return Ok(tid); }
            // Overlapped pipe connects remain outstanding until completion or
            // cancellation. A queued completion is no longer pending I/O.
            let pending = with(p, |s| s.pipe_instances.values().any(|pipe|
                pipe.pending_connect_ov.is_some_and(|(_, _, owner)| owner == tid)
            ));
            if put32(p, a[1], pending as u32).is_err() { return fail(p, 998, 0); }
            Ok(1)
        }
        "SetThreadDescription" | "GetThreadDescription" => {
            // HRESULT APIs, not BOOL/LastError APIs. Only own live threads supported.
            let tid = if a[0] == u64::MAX - 1 { Some(sched::current_tid()) } else {
                with(p, |s| s.events.get(&a[0]).and_then(|o| match &*o.lock() {
                    WaitObject::Thread { tid, .. } => Some(*tid), _ => None,
                }))
            };
            let Some(tid) = tid else { return Ok(0x80070006); };
            if a[1] == 0 { return Ok(0x80070057); }
            if name == "SetThreadDescription" {
                let desc = match cstr_w(p, a[1]) { Ok(v) => v, Err(_) => return Ok(0x80070057) };
                if !sched::set_user_task_name(p.pid, tid, desc) { return Ok(0x80070006); }
            } else {
                let Some(desc) = sched::user_task_name(p.pid, tid) else { return Ok(0x80070006); };
                let mut bytes = Vec::new();
                for unit in desc.encode_utf16() { bytes.extend_from_slice(&unit.to_le_bytes()); }
                let ptr = match heap_bytes(p, &bytes) { Ok(v) if v != 0 => v, _ => return Ok(0x8007000e) };
                if put64(p, a[1], ptr).is_err() { heap_free(p, ptr); return Ok(0x80070057); }
            }
            Ok(0)
        }
        "GetPriorityClass" | "SetPriorityClass" => {
            if a[0] != u64::MAX { return fail(p, ERROR_INVALID_HANDLE, 0); }
            if name == "GetPriorityClass" { return Ok(0x20); }
            if a[1] as u32 == 0x20 { Ok(1) } else { fail(p, 50, 0) }
        }
        "GetThreadPriority" | "SetThreadPriority" => {
            let get = name == "GetThreadPriority";
            let error = if get { 0x7fff_ffff } else { 0 };
            let valid = a[0] == u64::MAX - 1 || with(p, |s| s.events.get(&a[0]).is_some_and(|o| match &*o.lock() {
                WaitObject::Thread { tid, .. } => sched::live_thread_owner(*tid) == Some(p.pid), _ => false,
            }));
            if !valid { return fail(p, ERROR_INVALID_HANDLE, error); }
            if get { return Ok(0); }
            if a[1] as u32 == 0 { Ok(1) } else { fail(p, 50, 0) }
        }
        "GetProcessAffinityMask" => {
            if a[0] != u64::MAX { return fail(p, ERROR_INVALID_HANDLE, 0); }
            if a[1] == 0 || a[2] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let mut mask = 0u64;
            for i in 0..crate::arch::percpu::MAX_CPUS.min(64) {
                if crate::arch::percpu::get(i).is_some_and(|c| c.online.load(core::sync::atomic::Ordering::Acquire)) { mask |= 1u64 << i; }
            }
            put64(p, a[1], mask)?; put64(p, a[2], mask)?; Ok(1)
        }
        "SetProcessAffinityMask" | "SetThreadAffinityMask" => {
            let thread = name == "SetThreadAffinityMask";
            let valid = if thread {
                a[0] == u64::MAX - 1 || with(p, |s| s.events.get(&a[0]).is_some_and(|o| match &*o.lock() {
                    WaitObject::Thread { tid, .. } => sched::live_thread_owner(*tid) == Some(p.pid), _ => false,
                }))
            } else { a[0] == u64::MAX };
            if !valid { return fail(p, ERROR_INVALID_HANDLE, 0); }
            let mut mask = 0u64;
            for i in 0..crate::arch::percpu::MAX_CPUS.min(64) {
                if crate::arch::percpu::get(i).is_some_and(|c| c.online.load(core::sync::atomic::Ordering::Acquire)) { mask |= 1u64 << i; }
            }
            if a[1] == 0 || a[1] & !mask != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            // No scheduler pinning yet: only a no-op full-mask request is supported.
            if a[1] != mask { return fail(p, 50, 0); }
            Ok(if thread { mask } else { 1 })
        }
        "SetThreadGroupAffinity" | "GetThreadGroupAffinity" => {
            let (mask, _) = online_cpu_mask();
            let mut prev = [0u8; 16];
            prev[0..8].copy_from_slice(&mask.to_le_bytes());
            if name == "GetThreadGroupAffinity" {
                if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
                copy_out(p, a[1], &prev)?;
            } else if a[2] != 0 {
                copy_out(p, a[2], &prev)?;
            }
            Ok(1)
        }
        "GetProcessGroupAffinity" => {
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let cap = get16(p, a[1])?;
            copy_out(p, a[1], &1u16.to_le_bytes())?;
            if cap < 1 { return fail(p, ERROR_INSUFFICIENT_BUFFER, 0); }
            if a[2] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            copy_out(p, a[2], &0u16.to_le_bytes())?;
            Ok(1)
        }
        "LocateXStateFeature" => {
            if a[2] != 0 { put32(p, a[2], 0)?; }
            Ok(0)
        }
        "InitializeContext" | "InitializeContext2" => {
            if a[3] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let cap = get32(p, a[3])?;
            put32(p, a[3], 1232)?;
            if a[0] == 0 || cap < 1232 { return fail(p, ERROR_INSUFFICIENT_BUFFER, 0); }
            rtl_fill(p, a[0], 1232, 0)?;
            put32(p, a[0] + 48, a[1] as u32)?;
            if a[2] != 0 { put64(p, a[2], a[0])?; }
            Ok(1)
        }
        "GetEnabledXStateFeatures" => Ok(0),
        "GetXStateFeaturesMask" => {
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            put64(p, a[1], 0)?;
            Ok(1)
        }
        "SetXStateFeaturesMask" => Ok(1),
        "CopyContext" => {
            if a[0] == 0 || a[2] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let bytes = copy_in(p, a[2], 1232)?;
            copy_out(p, a[0], &bytes)?;
            put32(p, a[0] + 48, a[1] as u32)?;
            Ok(1)
        }
        "FlushProcessWriteBuffers" => {
            core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
            Ok(0)
        }
        "GetCurrentProcessorNumber" => Ok(crate::arch::percpu::index() as u64),
        "GetCurrentProcessorNumberEx" => {
            // PROCESSOR_NUMBER: WORD Group, BYTE Number, BYTE Reserved.
            let cpu = crate::arch::percpu::index();
            if a[0] == 0 || cpu >= 64 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            copy_out(p, a[0], &[0, 0, cpu as u8, 0])?;
            Ok(0)
        }
        "GetMaximumProcessorGroupCount" => Ok(1),
        "GetMaximumProcessorCount" => {
            if a[0] as u16 != 0 && a[0] as u16 != 0xffff { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            Ok(crate::arch::percpu::MAX_CPUS.min(64) as u64)
        }

        "GetActiveProcessorGroupCount" => Ok(1),
        "GetActiveProcessorCount" => {
            // HKOS exposes a single processor group, limited to 64 logical CPUs.
            if a[0] as u16 != 0 && a[0] as u16 != 0xffff { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let mut count = 0u64;
            for i in 0..crate::arch::percpu::MAX_CPUS.min(64) {
                if crate::arch::percpu::get(i).is_some_and(|c| c.online.load(core::sync::atomic::Ordering::Acquire)) { count += 1; }
            }
            Ok(count)
        }
        "FindResourceW" | "FindResourceA" | "LoadResource" | "SizeofResource" => {
            let (base, size, lang) = with(p, |s| (s.image_base, s.image_size, s.thread_locales.get(&sched::current_tid()).copied().unwrap_or(0x409)));
            if a[0] != 0 && a[0] != base { return fail(p, ERROR_INVALID_HANDLE, 0); }
            let missing = || fail(p, ERROR_RESOURCE_NAME_NOT_FOUND, 0);
            if name.starts_with("Find") {
                return match resource_leaf(p, base, a[2], a[1], lang,w) {
                    Some(ptr) if ptr >= base && ptr - base <= size.saturating_sub(16) => Ok(ptr),
                    _ => missing(),
                };
            }
            let Some((root, len)) = resource_root(p, base) else { return missing(); };
            let leaf = a[1];
            if leaf < root || leaf - root > len - 16 || leaf - base > size.saturating_sub(16) { return missing(); }
            let rva = get32(p, leaf)? as u64;
            let bytes = get32(p, leaf + 4)? as u64;
            if rva == 0 || rva + bytes > size { return missing(); }
            Ok(if name == "SizeofResource" { bytes } else { base + rva })
        }
        "LockResource" => Ok(a[0]),
        "FreeResource" => Ok(0),
        "GetCurrentProcess" => Ok(u64::MAX),
        "GetCurrentThread" => Ok(u64::MAX - 1),
        "OpenProcess" => {
            if a[2] as u32 == 0 {return fail(p,ERROR_INVALID_PARAMETER,0);}
            // Query-only handles for the caller. Never issue cross-process rights.
            let access=a[0] as u32;
            if a[2] as u32 != p.pid as u32 || access==0 || access & !0x1400 != 0 {
                return fail(p,5,0);
            }
            if a[1] as u32 != 0 {return fail(p,ERROR_CALL_NOT_IMPLEMENTED,0);}
            let handle=with(p, |s| {
                let h=s.next_token;
                s.next_token=h.checked_add(4).filter(|v|*v<0xa0000000)?;
                s.process_queries.insert(h);
                Some(h)
            });
            match handle {Some(h)=>ok_clear(p,h), None=>fail(p,ERROR_NOT_ENOUGH_MEMORY,0)}
        }
        "GetProcessId" => if own_process_query(p,a[0]) { Ok(p.pid) } else { fail(p, ERROR_INVALID_HANDLE, 0) },
        "IsDebuggerPresent" => Ok(0),
        "CheckRemoteDebuggerPresent" => {
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            copy_out(p, a[1], &0u32.to_le_bytes())?;
            Ok(1)
        }
        "GetFinalPathNameByHandleA" | "GetFinalPathNameByHandleW" => {
            let Ok(h) = p.handles.lock().get(a[0], 0) else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            let Object::File(f) = h.obj else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            let wp = if (a[3] & 0xf) == 8 { f.path.replace('/', "\\") } else { format!("\\\\?\\C:{}", f.path.replace('/', "\\")) };
            match put_str(p, a[1], a[2] & 0xffff_ffff, &wp, w) {
                Ok(Ok(n)) => Ok(n),
                Ok(Err(need)) => Ok(need),
                Err(_) => fail(p, 998, 0),
            }
        }
        "OutputDebugStringA" | "OutputDebugStringW" => { let s = cstr(p, a[0], w)?; crate::kprintln!("HKOS_WIN_DEBUG pid={} {}", p.pid, s.trim_end()); Ok(0) }
        "GetTickCount" => Ok(crate::time::uptime_ms() & 0xffff_ffff), "GetTickCount64" => Ok(crate::time::uptime_ms()),
        "Sleep" | "SleepEx" => {
            let ms = a[0] as u32;
            let alertable = name == "SleepEx" && a[1] as u32 != 0;
            if alertable { if let Some(v) = drain_apcs(p, f)? { return Ok(v); } }
            if ms == 0 {
                sched::yield_now();
                if alertable { if let Some(v) = drain_apcs(p, f)? { return Ok(v); } }
            } else {
                let deadline = (ms != u32::MAX).then(|| crate::time::uptime_ms().saturating_add(ms as u64));
                loop {
                    if sched::current_killed() { break; }
                    if alertable { if let Some(v) = drain_apcs(p, f)? { return Ok(v); } }
                    let remaining = deadline.map(|end| end.saturating_sub(crate::time::uptime_ms()));
                    if remaining == Some(0) { break; }
                    let delay = if alertable { Some(remaining.unwrap_or(10).min(10)) } else { remaining };
                    if !sched::win_sleep_unless_killed(delay) { break; }
                }
            }
            Ok(0)
        }
        "QueueUserAPC" => {
            if a[0] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let target_tid = if a[1] == u64::MAX - 1 { Some(sched::current_tid()) } else {
                with(p, |s| s.events.get(&a[1]).and_then(|o| match &*o.lock() {
                    WaitObject::Thread { tid, code } if code.is_none() => Some(*tid),
                    _ => None,
                }))
            };
            let Some(target_tid) = target_tid else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            with(p, |s| s.apcs.entry(target_tid).or_default().push_back((a[0], a[2])));
            Ok(1)
        }
        "SwitchToThread" => Ok(sched::schedule_switch() as u64),
        "QueryPerformanceFrequency" => { if a[0] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); } if put64(p, a[0], 1_000_000_000).is_err() { return fail(p, ERROR_INVALID_PARAMETER, 0); } Ok(1) }
        "QueryPerformanceCounter" => { if a[0] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); } if put64(p, a[0], crate::time::uptime_ns()).is_err() { return fail(p, ERROR_INVALID_PARAMETER, 0); } Ok(1) }
        "QueryUnbiasedInterruptTime" => {
            if a[0] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            // Count running timer interrupts, excluding suspended wall time.
            let elapsed = crate::time::ticks() as u128 * 10_000_000 / crate::time::HZ as u128;
            put64(p, a[0], elapsed as u64)?;
            Ok(1)
        }
        "GetSystemTimes" => {
            let [idle, supervisor, user] = crate::sched::system_ticks();
            // Win32 reports idle time as part of kernel time. Outputs are optional.
            for (addr, ticks) in a[..3].iter().zip([idle, idle + supervisor, user]) {
                if *addr != 0 {
                    put64(p, *addr, ((ticks as u128 * 10_000_000) / crate::time::HZ as u128) as u64)?;
                }
            }
            Ok(1)
        }
        "GetSystemTimeAsFileTime" | "GetSystemTimePreciseAsFileTime" => { put64(p, a[0], (now_ms() + 11_644_473_600_000) * 10_000)?; Ok(0) }
        "GetDateFormatW" | "GetDateFormatA" | "GetDateFormatEx" | "GetTimeFormatW" | "GetTimeFormatA" | "GetTimeFormatEx" => {
            let extended=name.ends_with("Ex");
            let wide=w || extended;
            if extended && a[0]!=0 {
                let locale=cstr(p,a[0],true)?;
                if !locale.is_empty() && !locale.eq_ignore_ascii_case("en-US") && !locale.eq_ignore_ascii_case("en") && locale!="!x-sys-default-locale" {
                    return fail(p,ERROR_INVALID_PARAMETER,0);
                }
            }
            let date=name.starts_with("GetDate");
            if date && extended && arg(p,f,6)?!=0 {return fail(p,ERROR_INVALID_PARAMETER,0);}
            let fields=if a[2]==0 {
                let t=crate::drivers::rtc::local_now();
                [t.year,t.month as u16,0,t.day as u16,t.hour as u16,t.minute as u16,t.second as u16,0]
            } else {
                let bytes=copy_in(p,a[2],16)?;
                core::array::from_fn(|i|u16::from_le_bytes([bytes[2*i],bytes[2*i+1]]))
            };
            let pattern=if a[3]==0 {None}else{Some(cstr(p,a[3],wide)?)};
            let Some(text)=hkos_kernel::win_fmt::calendar_format(fields,date,a[1] as u32 & !0x80000000,pattern.as_deref()) else {
                return fail(p,ERROR_INVALID_PARAMETER,0);
            };
            let out=arg(p,f,4)?;
            let cap=arg(p,f,5)? as i32;
            if cap<0 || (cap>0 && out==0) {return fail(p,ERROR_INVALID_PARAMETER,0);}
            if cap==0 {return Ok(1+if wide {text.encode_utf16().count()} else {text.len()} as u64);}
            match put_str(p,out,cap as u64,&text,wide)? {
                Ok(n)=>Ok(n+1),Err(_)=>fail(p,ERROR_INSUFFICIENT_BUFFER,0)
            }
        }
        "GetSystemTime" => { let ms = now_ms(); systemtime(p, a[0], ms / 1000, ms % 1000)?; Ok(0) }
        "GetLocalTime" => { let ms = now_ms(); let t = crate::drivers::rtc::local_now(); let local = hkos_kernel::civil_time::unix_seconds(t.year, t.month, t.day, t.hour, t.minute, t.second).unwrap_or(ms / 1000); systemtime(p, a[0], local, ms % 1000)?; Ok(0) }
        "FileTimeToSystemTime" => {
            if a[0] == 0 || a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let ft = get64(p, a[0])?;
            // Shift the calendar by a full Gregorian 400-year cycle for pre-Unix dates.
            let ms = ft / 10_000;
            if ms >= 265_046_774_400_000 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let shifted = ms + 12_622_780_800_000 - 11_644_473_600_000;
            let (y, mo, d, h, mi, sec) = hkos_kernel::civil_time::civil(shifted / 1000);
            let fields = [y - 400, mo as u16, ((ms / 86_400_000 + 1) % 7) as u16, d as u16, h as u16, mi as u16, sec as u16, (ms % 1000) as u16];
            copy_out(p, a[1], &fields.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>())?; Ok(1)
        }
        "SystemTimeToFileTime" => {
            if a[0] == 0 || a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let b = copy_in(p, a[0], 16)?;
            let field = |i: usize| u16::from_le_bytes([b[i * 2], b[i * 2 + 1]]);
            let (y, mo, d, h, mi, sec, ms) = (field(0), field(1), field(3), field(4), field(5), field(6), field(7));
            if !(1601..=9999).contains(&y) || mo > 12 || d > 31 || h > 23 || mi > 59 || sec > 59 || ms > 999 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let shift = if y < 1970 { 400 } else { 0 };
            let Some(t) = hkos_kernel::civil_time::unix_seconds(y + shift, mo as u8, d as u8, h as u8, mi as u8, sec as u8) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
            let ticks = (t + 11_644_473_600 - if shift != 0 { 12_622_780_800 } else { 0 }) * 10_000_000 + ms as u64 * 10_000;
            put64(p, a[1], ticks)?; Ok(1)
        }
        "CompareFileTime" => {
            let x = get64(p, a[0])?; let y = get64(p, a[1])?;
            Ok(if x < y { u32::MAX as u64 } else if x > y { 1 } else { 0 })
        }
        "FileTimeToLocalFileTime" | "LocalFileTimeToFileTime" => { let ft = get64(p, a[0])?; put64(p, a[1], ft)?; Ok(1) }
        "SystemTimeToTzSpecificLocalTime" => tz_convert_system_time(p, a[0], a[1], a[2], true),
        "TzSpecificLocalTimeToSystemTime" => tz_convert_system_time(p, a[0], a[1], a[2], false),
        "GetTimeZoneInformation" | "GetDynamicTimeZoneInformation" => {
            // HKOS currently uses fixed UTC without daylight transitions.
            let mut info=[0u8;432];
            let utc=reg_utf16_sz("UTC");
            for offset in [4,88,172] {
                info[offset..offset+utc.len()].copy_from_slice(&utc);
            }
            let len=if name=="GetDynamicTimeZoneInformation" {432} else {172};
            if copy_out(p,a[0],&info[..len]).is_err() {return fail(p,998,u32::MAX as u64);}
            Ok(0)
        }
        "GetProcessHeap" => Ok(1),
        "HeapCreate" => {
            let h = with(p, |s| { let h = s.next_heap; s.next_heap += 1; s.heaps.insert(h, BTreeSet::new()); h });
            Ok(h)
        }
        "HeapDestroy" => {
            if a[0] == 1 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let Some(ptrs) = with(p, |s| s.heaps.remove(&a[0])) else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            for ptr in ptrs { heap_free(p, ptr); }
            Ok(1)
        }
        "HeapValidate" => {
            let valid = with(p, |s| match s.heaps.get(&a[0]) {
                None => false,
                Some(ptrs) => a[2] == 0 || (ptrs.contains(&a[2]) && s.heap_live.contains_key(&a[2])),
            });
            Ok(valid as u64)
        }
        "HeapSetInformation" => {
            if a[0] != 0 && with(p, |s| !s.heaps.contains_key(&a[0])) { return fail(p, ERROR_INVALID_HANDLE, 0); }
            Ok(1)
        }
        "HeapAlloc" => {
            if with(p, |s| !s.heaps.contains_key(&a[0])) { return fail(p, ERROR_INVALID_HANDLE, 0); }
            let r = heap_alloc(p, a[2], a[1] & 8 != 0)?;
            if r == 0 { return fail(p, ERROR_NOT_ENOUGH_MEMORY, 0); }
            with(p, |s| { if let Some(set) = s.heaps.get_mut(&a[0]) { set.insert(r); } });
            Ok(r)
        }
        "HeapFree" => {
            if with(p, |s| !s.heaps.contains_key(&a[0])) { return fail(p, ERROR_INVALID_HANDLE, 0); }
            let owned = with(p, |s| s.heaps.get_mut(&a[0]).is_some_and(|set| set.remove(&a[2])));
            if owned && heap_free(p, a[2]) { Ok(1) } else { fail(p, ERROR_INVALID_PARAMETER, 0) }
        }
        "HeapReAlloc" => {
            let chk = with(p, |s| match s.heaps.get(&a[0]) {
                None => Err(ERROR_INVALID_HANDLE),
                Some(set) if !set.contains(&a[2]) => Err(ERROR_INVALID_PARAMETER),
                Some(_) => match s.heap_live.get(&a[2]) {
                    None => Err(ERROR_INVALID_PARAMETER),
                    Some(&n) if a[1] & 0x10 != 0 && a[3] > n => Err(ERROR_NOT_ENOUGH_MEMORY),
                    Some(_) => Ok(()),
                },
            });
            if let Err(e) = chk { return fail(p, e, 0); }
            let n = heap_realloc(p, a[2], a[3], a[1] & 8 != 0)?;
            if n == 0 { return fail(p, ERROR_NOT_ENOUGH_MEMORY, 0); }
            if n != a[2] { with(p, |s| { if let Some(set) = s.heaps.get_mut(&a[0]) { set.remove(&a[2]); set.insert(n); } }); }
            Ok(n)
        }
        "HeapSize" => {
            if with(p, |s| !s.heaps.contains_key(&a[0])) { return fail(p, ERROR_INVALID_HANDLE, u64::MAX); }
            match with(p, |s| s.heaps.get(&a[0]).filter(|set| set.contains(&a[2])).and_then(|_| s.heap_live.get(&a[2]).copied())) {
                Some(n) => Ok(n),
                None => fail(p, ERROR_INVALID_PARAMETER, u64::MAX),
            }
        }
        "LocalAlloc" | "GlobalAlloc" => { let r = heap_alloc(p, a[1], a[0] & 0x40 != 0)?; if r == 0 { fail(p, ERROR_NOT_ENOUGH_MEMORY, 0) } else { Ok(r) } }
        "LocalFree" | "GlobalFree" => if a[0] == 0 || heap_free(p, a[0]) { Ok(0) } else { fail(p, ERROR_INVALID_HANDLE, a[0]) },
        "LocalReAlloc" | "GlobalReAlloc" => { let n = heap_realloc(p, a[0], a[1], a[2] & 0x40 != 0)?; if n == 0 { fail(p, ERROR_NOT_ENOUGH_MEMORY, 0) } else { Ok(n) } }
        "GlobalLock" | "LocalLock" => Ok(a[0]), "GlobalUnlock" | "LocalUnlock" => Ok(1),
        "VirtualAlloc" | "VirtualAllocEx" | "VirtualAllocExNuma" => {
            let i = usize::from(name != "VirtualAlloc");
            if i != 0 && a[0] != u64::MAX { return fail(p, ERROR_INVALID_HANDLE, 0); }
            let rights = if i == 0 { a[3] } else { arg(p,f,4)? };
            let allocation_type = a[i+2] as u32;
            let (base, size) = if a[i] == 0 {
                (a[i], a[i+1])
            } else {
                match hkos_kernel::win_vm::virtual_alloc_span(a[i], a[i+1], allocation_type) {
                    Some(span) => span,
                    None => return fail(p, ERROR_INVALID_PARAMETER, 0),
                }
            };
            match vm_alloc(p, base, size, allocation_type, rights as u32, false) {
                Ok((at, _)) => Ok(at),
                Err((err, _)) => fail(p, err, 0),
            }
        }
        "VirtualFree" | "VirtualFreeEx" => {
            let i = usize::from(name == "VirtualFreeEx");
            if i != 0 && a[0] != u64::MAX { return fail(p, ERROR_INVALID_HANDLE, 0); }
            match vm_free(p, a[i], a[i+1], a[i+2] as u32) {
                Ok(_) => Ok(1),
                Err((err, _)) => fail(p, err, 0),
            }
        }
        "VirtualProtect" | "VirtualProtectEx" => {
            let i = usize::from(name == "VirtualProtectEx");
            if i != 0 && a[0] != u64::MAX { return fail(p, ERROR_INVALID_HANDLE, 0); }
            let out = if i == 0 { a[3] } else { arg(p,f,4)? };
            if out == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            match vm_protect(p, a[i], a[i+1], a[i+2] as u32) {
                Ok((_, _, old)) => { put32(p, out, old)?; Ok(1) }
                Err((err, _)) => fail(p, err, 0),
            }
        }
        "VirtualQuery" | "VirtualQueryEx" => {
            let offset = if name == "VirtualQueryEx" {
                if a[0] != u64::MAX { return fail(p, ERROR_INVALID_HANDLE, 0); }
                1
            } else { 0 };
            let page = a[offset] & !0xfff;
            if a[offset+1] == 0 || a[offset+2] < 48 || !crate::mm::is_user_range(page, 4096) {
                return fail(p, ERROR_INVALID_PARAMETER, 0);
            }
            copy_out(p, a[offset+1], &query_virtual_memory_basic(p, page))?;
            Ok(48)
        }
        "lstrlenA" => Ok(if a[0] == 0 { 0 } else { cstr_bytes(p, a[0], 1 << 20)?.len() as u64 }),
        "lstrlenW" => Ok(if a[0] == 0 { 0 } else { read_units(p, a[0], true, 1 << 20)?.len() as u64 }),
        "lstrcpyA" | "lstrcpyW" => { let s = read_units(p, a[1], w, 1 << 20)?; let mut b: Vec<u8> = if w { s.iter().flat_map(|u| u.to_le_bytes()).collect() } else { s.iter().map(|&u| u as u8).collect() }; b.extend_from_slice(if w { &[0, 0] } else { &[0] }); copy_out(p, a[0], &b)?; Ok(a[0]) }
        "lstrcmpA" | "lstrcmpW" | "lstrcmpiA" | "lstrcmpiW" => {
            let (x, y) = (cstr(p, a[0], w)?, cstr(p, a[1], w)?); let ci = name.contains('i');
            let o = if ci { x.to_lowercase().cmp(&y.to_lowercase()) } else { x.cmp(&y) }; Ok(match o { core::cmp::Ordering::Less => u64::MAX, core::cmp::Ordering::Equal => 0, _ => 1 })
        }
        "MultiByteToWideChar" => { // (cp, flags, src, srclen, dst, dstlen) - ACP and UTF-8 are both UTF-8 on HKOS
            let (src, n) = (a[2], a[3] as u32 as i32); let dst = arg(p, f, 4)?; let cap = arg(p, f, 5)? as u32 as i32;
            if !matches!(a[0] as u32, 0 | 1 | 3 | 65001) || a[1] & !8 != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            if src == 0 || n == 0 || n < -1 || n > 1 << 20 || cap < 0 || (cap > 0 && dst == 0) { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let bytes = if n == -1 { let mut b = cstr_bytes(p, src, 1 << 20)?; b.push(0); b } else { copy_in(p, src, n as u64)? };
            if a[1] & 8 != 0 && core::str::from_utf8(&bytes).is_err() { return fail(p, 1113, 0); }
            let u: Vec<u16> = String::from_utf8_lossy(&bytes).encode_utf16().collect();
            if cap == 0 { return Ok(u.len() as u64); } if (cap as usize) < u.len() { return fail(p, ERROR_INSUFFICIENT_BUFFER, 0); }
            copy_out(p, dst, &u.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>())?; Ok(u.len() as u64)
        }
        "WideCharToMultiByte" => { // (cp, flags, src, srclen, dst, dstlen, default, used)
            let (src, n) = (a[2], a[3] as u32 as i32); let dst = arg(p, f, 4)?; let cap = arg(p, f, 5)? as u32 as i32;
            if !matches!(a[0] as u32, 0 | 1 | 3 | 65001) || a[1] & !0x80 != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            if src == 0 || n == 0 || n < -1 || n > 1 << 19 || cap < 0 || (cap > 0 && dst == 0) { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            if a[0] == 65001 && (arg(p, f, 6)? != 0 || arg(p, f, 7)? != 0) { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let u = if n == -1 { let mut v = read_units(p, src, true, 1 << 19)?; v.push(0); v } else { let raw = copy_in(p, src, n as u64 * 2)?; raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect() };
            if a[1] & 0x80 != 0 && core::char::decode_utf16(u.iter().copied()).any(|c| c.is_err()) { return fail(p, 1113, 0); }
            let s = String::from_utf16_lossy(&u); let b = s.as_bytes();
            put32(p, arg(p, f, 7)?, 0)?;
            if cap == 0 { return Ok(b.len() as u64); } if (cap as usize) < b.len() { return fail(p, ERROR_INSUFFICIENT_BUFFER, 0); }
            copy_out(p, dst, b)?; Ok(b.len() as u64)
        }
        "GetStringTypeW" => {
            let (info, src, n, out) = (a[0] as u32, a[1], a[2] as u32 as i32, a[3]);
            if info != 1 || src == 0 || out == 0 || n == 0 || n < -1 || n > 4096 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let units = if n < 0 {
                let mut u = read_units(p, src, true, 4095)?;
                u.push(0);
                u
            } else {
                let raw = copy_in(p, src, (n as usize * 2) as u64)?;
                raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()
            };
            let mut bytes = Vec::with_capacity(units.len() * 2);
            for u in units {
                let mut mask = 0u16;
                if let Some(c) = char::from_u32(u as u32) {
                    if c.is_ascii_uppercase() { mask |= 0x0101; } // C1_UPPER | C1_ALPHA
                    else if c.is_ascii_lowercase() { mask |= 0x0102; } // C1_LOWER | C1_ALPHA
                    else if c.is_ascii_digit() { mask |= 0x0004; } // C1_DIGIT
                    if c == ' ' || c == '\t' { mask |= 0x0048; } // C1_SPACE | C1_BLANK
                    else if c.is_ascii_whitespace() { mask |= 0x0008; } // C1_SPACE
                    if c.is_ascii_punctuation() { mask |= 0x0010; } // C1_PUNCT
                    if c.is_ascii_control() { mask |= 0x0020; } // C1_CNTRL
                    if c.is_ascii_hexdigit() { mask |= 0x0080; } // C1_XDIGIT
                    if mask == 0 && c.is_alphabetic() { mask |= 0x0100; }
                }
                bytes.extend_from_slice(&mask.to_le_bytes());
            }
            copy_out(p, out, &bytes)?;
            Ok(1)
        }
        "CompareStringOrdinal" => {
            let ignore=arg(p,f,4)? as u32;
            if ignore>1 {return fail(p,ERROR_INVALID_PARAMETER,0);}
            let load=|ptr:u64,n:i32|->Result<Vec<u16>,i64>{
                let mut units=if n<0 {read_units(p,ptr,true,1<<20)?} else {
                    copy_in(p,ptr,n as u64*2)?.chunks_exact(2).map(|c|u16::from_le_bytes([c[0],c[1]])).collect()
                };
                if ignore==1 {
                    for u in &mut units {
                        if let Some(ch)=char::from_u32(*u as u32) {
                            let mut upper=ch.to_uppercase();
                            if let Some(c)=upper.next() {
                                if upper.next().is_none() && c.len_utf16()==1 {*u=c as u16;}
                            }
                        }
                    }
                }
                Ok(units)
            };
            let (n,m)=(a[1] as i32,a[3] as i32);
            if a[0]==0 || a[2]==0 || n>1<<20 || m>1<<20 {return fail(p,ERROR_INVALID_PARAMETER,0);}
            Ok(match load(a[0],n)?.cmp(&load(a[2],m)?) {
                core::cmp::Ordering::Less=>1,core::cmp::Ordering::Equal=>2,core::cmp::Ordering::Greater=>3
            })
        }
        "CompareStringW" | "CompareStringEx" => {
            if name=="CompareStringEx" {
                if arg(p,f,6)?!=0 || arg(p,f,7)?!=0 || arg(p,f,8)?!=0 {
                    return fail(p,ERROR_INVALID_PARAMETER,0);
                }
                if a[0]!=0 && !matches!(cstr(p,a[0],true)?.to_ascii_lowercase().as_str(),""|"en"|"en-us") {
                    return fail(p,ERROR_INVALID_PARAMETER,0);
                }
            }
            let flags = a[1] as u32;
            let (p1, n1, p2) = (a[2], a[3] as u32 as i32, arg(p, f, 4)?);
            let n2 = arg(p, f, 5)? as u32 as i32;
            if p1 == 0 || p2 == 0 || n1 < -1 || n2 < -1 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            // Keep the existing basic English comparison but avoid prefix
            // truncation and whole-string allocations for counted strings.
            let mut offset=0u64;
            let load=|ptr:u64,n:i32,off:u64| -> Result<Vec<u16>,i64> {
                let left=if n<0 {u64::MAX} else {(n as u64).saturating_sub(off)};
                if left==0 {return Ok(Vec::new());}
                let at=ptr.checked_add(off.checked_mul(2).ok_or(-14i64)?).ok_or(-14i64)?;
                if n<0 {
                    let mut part=Vec::new();
                    for i in 0..256 {
                        let b=copy_in(p,at.checked_add(i*2).ok_or(-14i64)?,2)?;
                        let ch=u16::from_le_bytes([b[0],b[1]]);
                        if ch==0 {break;}
                        part.push(ch);
                    }
                    Ok(part)
                } else {
                    Ok(copy_in(p,at,left.min(256)*2)?.chunks_exact(2)
                        .map(|c|u16::from_le_bytes([c[0],c[1]])).collect())
                }
            };
            let norm=|u:u16| if flags&1!=0 && u<128 {(u as u8).to_ascii_lowercase() as u16} else {u};
            loop {
                let x=load(p1,n1,offset)?;
                let y=load(p2,n2,offset)?;
                match x.into_iter().map(norm).cmp(y.iter().copied().map(norm)) {
                    core::cmp::Ordering::Less=>break Ok(1),
                    core::cmp::Ordering::Greater=>break Ok(3),
                    _ if y.len()<256=>break Ok(2),
                    _=>offset+=256,
                }
            }
        }
        "LCMapStringW" | "LCMapStringEx" => {
            if name == "LCMapStringEx" && (arg(p,f,6)? != 0 || arg(p,f,7)? != 0 || arg(p,f,8)? != 0) {
                return fail(p,ERROR_INVALID_PARAMETER,0);
            }
            let flags = a[1] as u32;
            let (src_ptr, cch_src) = (a[2], a[3] as u32 as i32);
            let dst_ptr = arg(p, f, 4)?;
            let cch_dest = arg(p, f, 5)? as u32 as i32;
            if src_ptr == 0 || cch_src == 0 || cch_src < -1 || cch_dest < 0 {
                return fail(p, ERROR_INVALID_PARAMETER, 0);
            }
            let units: Vec<u16> = if cch_src < 0 {
                let mut u = read_units(p, src_ptr, true, 65536)?;
                u.push(0);
                u
            } else {
                let cnt = (cch_src as usize).min(65536);
                let raw = copy_in(p, src_ptr, (cnt * 2) as u64)?;
                raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()
            };
            if (flags & 0x0400) != 0 {
                let mut key: Vec<u8> = units.iter().take_while(|&&u| u != 0).flat_map(|u| u.to_be_bytes()).collect();
                key.push(0);
                if cch_dest == 0 { return ok_clear(p, key.len() as u64); }
                if dst_ptr == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
                if (cch_dest as usize) < key.len() { return fail(p, ERROR_INSUFFICIENT_BUFFER, 0); }
                copy_out(p, dst_ptr, &key)?;
                return ok_clear(p, key.len() as u64);
            }
            if (flags & 0x0300) == 0x0300 {
                return fail(p, ERROR_INVALID_PARAMETER, 0);
            }
            let mapped: Vec<u16> = units.iter().map(|&u| {
                let mut v = if (flags & 0x0100) != 0 {
                    char::from_u32(u as u32).and_then(|c| {
                        let mut it = c.to_lowercase();
                        let first = it.next()?;
                        if it.next().is_none() && (first as u32) <= 0xFFFF { Some(first as u16) } else { None }
                    }).unwrap_or(u)
                } else if (flags & 0x0200) != 0 {
                    char::from_u32(u as u32).and_then(|c| {
                        let mut it = c.to_uppercase();
                        let first = it.next()?;
                        if it.next().is_none() && (first as u32) <= 0xFFFF { Some(first as u16) } else { None }
                    }).unwrap_or(u)
                } else {
                    u
                };
                if (flags & 0x0800) != 0 { v = v.swap_bytes(); }
                v
            }).collect();
            if cch_dest == 0 { return ok_clear(p, mapped.len() as u64); }
            if dst_ptr == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            if (cch_dest as usize) < mapped.len() { return fail(p, ERROR_INSUFFICIENT_BUFFER, 0); }
            let raw: Vec<u8> = mapped.iter().flat_map(|u| u.to_le_bytes()).collect();
            if !raw.is_empty() { copy_out(p, dst_ptr, &raw)?; }
            ok_clear(p, mapped.len() as u64)
        }
        "GetCPInfo" | "GetCPInfoExW" | "GetCPInfoExA" => {
            let extended=name!="GetCPInfo";
            if extended && a[1] as u32!=0{return fail(p,ERROR_INVALID_FLAGS,0)}
            let cp=match a[0] as u32 {0|1|3=>65001u32,n=>n};
            let label=match cp{
                65001=>"Unicode (UTF-8)",437=>"OEM United States",1252=>"Western European (Windows)",
                20127=>"US-ASCII",_=>return fail(p,ERROR_INVALID_PARAMETER,0)
            };
            let mut buf=[0u8;544];
            buf[0]=if cp==65001{4}else{1};buf[4]=b'?';
            let (ptr,len)=if extended {
                buf[18..20].copy_from_slice(&0xfffdu16.to_le_bytes());
                buf[20..24].copy_from_slice(&cp.to_le_bytes());
                let text=format!("{} ({})",cp,label);
                for (i,c) in text.bytes().enumerate(){buf[24+i*if w{2}else{1}]=c;}
                (a[2],if w{544}else{284})
            }else{(a[1],20)};
            if ptr==0{return fail(p,ERROR_INVALID_PARAMETER,0)}
            copy_out(p,ptr,&buf[..len])?;Ok(1)
        }
        "IsValidCodePage" => Ok(matches!(a[0], 65001 | 437 | 1252 | 20127) as u64),
        "IsDBCSLeadByte" | "IsDBCSLeadByteEx" => {
            let (page,byte)=if name=="IsDBCSLeadByte" {(0,a[0] as u8)}else{(a[0] as u32,a[1] as u8)};
            let lead=match page {
                932=>matches!(byte,0x81..=0x9f|0xe0..=0xfc),
                936|949|950=>matches!(byte,0x81..=0xfe),
                1361=>matches!(byte,0x84..=0xd3|0xd8..=0xde|0xe0..=0xf9),
                _=>false,
            };
            Ok(lead as u64)
        }
        "SetHandleCount" => Ok(a[0] as u32 as u64),
        "GetConsoleMode" => {
            let Some(fd) = h2fd(a[0]) else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            if !matches!(p.handles.lock().get(fd, 0), Ok(h) if matches!(h.obj, Object::Console)) { return fail(p, ERROR_INVALID_HANDLE, 0); }
            if a[1] == 0 { return fail(p, 87, 0); }
            if put32(p, a[1], 3).is_err() { return fail(p, 998, 0); }
            Ok(1)
        }
        "SetConsoleMode" => {
            let Some(fd) = h2fd(a[0]) else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            if !matches!(p.handles.lock().get(fd, 0), Ok(h) if matches!(h.obj, Object::Console)) { return fail(p, ERROR_INVALID_HANDLE, 0); }
            // Only the existing fixed console mode is implemented.
            if a[1] as u32 != 3 { return fail(p, 50, 0); }
            Ok(1)
        }
        "SetConsoleOutputCP" | "SetConsoleCP" => {
            if a[0] as u32 != 65001 { return fail(p, 50, 0); }
            Ok(1)
        }
        "FlushFileBuffers" => {
            match flush_file_handle(p, a[0]) {
                Ok(()) => ok_clear(p, 1),
                Err(e) => fail(p, e, 0),
            }
        }
        "SetConsoleTitleA" | "SetConsoleTitleW" | "SetConsoleCtrlHandler" | "AllocConsole" | "FreeConsole" | "AttachConsole" | "FlushConsoleInputBuffer" | "SetConsoleTextAttribute" => Ok(1),
        "GetHandleInformation" => {
            let Some(flags)=with(p,|s|s.events.contains_key(&a[0]).then(||s.wait_flags.get(&a[0]).copied().unwrap_or(0))) else {
                return fail(p,ERROR_INVALID_HANDLE,0);
            };
            if put32(p,a[1],flags).is_err(){return fail(p,998,0)}
            Ok(1)
        }
        "SetHandleInformation" => {
            let mask=a[1] as u32;
            if mask & !3 != 0 {return fail(p,ERROR_INVALID_PARAMETER,0)}
            let changed=with(p,|s|{
                if !s.events.contains_key(&a[0]) {return false}
                let old=s.wait_flags.get(&a[0]).copied().unwrap_or(0);
                s.wait_flags.insert(a[0],(old & !mask)|(a[2] as u32 & mask));
                true
            });
            if changed {Ok(1)} else {fail(p,ERROR_INVALID_HANDLE,0)}
        }
        "GetConsoleOutputCP" | "GetConsoleCP" | "GetACP" | "GetOEMCP" => Ok(65001),
        "GetConsoleWindow" => Ok(0),
        "GetConsoleScreenBufferInfo" => {
            // size 80x25, cursor 0,0, attributes 7, window 0,0-79,24, max 80x25
            let v: [u16; 11] = [80, 25, 0, 0, 7, 0, 0, 79, 24, 80, 25]; copy_out(p, a[1], &v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>())?; Ok(1)
        }
        "GetNumberOfConsoleInputEvents" => { put32(p, a[1], if crate::console::has_input() { 1 } else { 0 })?; Ok(1) }
        "GetStartupInfoA" | "GetStartupInfoW" => {
            // STARTUPINFOA/W have identical x64 layout. Keep the launch snapshot separate
            // from mutable GetStdHandle/SetStdHandle state.
            let mut b = [0u8; 104];
            b[0..4].copy_from_slice(&104u32.to_le_bytes());
            b[60..64].copy_from_slice(&0x100u32.to_le_bytes()); // STARTF_USESTDHANDLES
            let handles = with(p, |s| s.startup_handles);
            for (i, h) in handles.iter().enumerate() {
                b[80 + i * 8..88 + i * 8].copy_from_slice(&h.to_le_bytes());
            }
            copy_out(p, a[0], &b)?; Ok(0)
        }
        "CreateProcessW" | "CreateProcessA" => {
            let startup=arg(p,f,8)?;
            let info=arg(p,f,9)?;
            if startup==0 || info==0 || get32(p,startup)?<104 || (a[0]==0 && a[1]==0){return fail(p,87,0);}
            // The child receives the same console endpoints through default_handles.
            // Never silently substitute the console for redirected streams.
            let inherit=arg(p,f,4)? as u32!=0;
            let startup_flags=get32(p,startup+60)?;
            if a[2]!=0 || a[3]!=0 || arg(p,f,5)? as u32 & !0x400!=0 ||
                arg(p,f,6)?!=0 || startup_flags & !0x100 !=0 {
                return fail(p,50,0);
            }
            if inherit || startup_flags&0x100!=0 {
                let handles=with(p,|s|s.std_handles);
                for i in 0..3 {
                    let h=handles[i];
                    if h!=fd2h(i as u64) || (startup_flags&0x100!=0 && get64(p,startup+80+i as u64*8)?!=h)
                        || !matches!(p.handles.lock().get(i as u64,0).map(|h|h.obj),Ok(Object::Console)){
                        return fail(p,50,0);
                    }
                }
            }
            let read=|v|if v==0 {Ok(String::new())}else{cstr(p,v,w)};
            let mut target=read(a[0])?;
            let line=read(a[1])?;
            let cmd=line.trim_start();
            let (exe,args)=if let Some(rest)=cmd.strip_prefix('"'){
                let Some(pair)=rest.split_once('"') else {return fail(p,87,0)};
                pair
            } else {cmd.split_once([' ','\t']).unwrap_or((cmd,""))};
            if target.is_empty(){target=String::from(exe);}
            if target.is_empty(){return fail(p,87,0);}
            if !target.rsplit(['\\','/']).next().unwrap_or("").contains('.') {target.push_str(".exe");}
            let cwd=read(arg(p,f,7)?)?;
            copy_out(p,info,&[0;24])?;
            let thread=Arc::new(crate::sync::SpinLock::new(WaitObject::Thread{tid:0,code:None}));
            let Some(th)=with(p,|s|{
                if s.events.len()+s.pending_threads>=255{return None;}
                let h=s.next_event;
                s.next_event=h.checked_add(4).filter(|v|*v<0x20000000)?;
                s.events.insert(h,thread.clone());Some(h)
            }) else {return fail(p,8,0)};
            let ph=match launch_child(p,&target,args.trim_start(),&cwd,true,Some(thread.clone())){
                Ok(h)=>h,Err(e)=>{with(p,|s|s.events.remove(&th));return fail(p,e,0);}
            };
            let pid=with(p,|s|match &*s.events.get(&ph)?.lock(){
                WaitObject::Child{pid,..}=>Some(*pid),_=>None
            }).ok_or(-9i64)?;
            let tid=match &*thread.lock(){WaitObject::Thread{tid,..}=>*tid,_=>return Err(-9)};
            put64(p,info,ph)?;put64(p,info+8,th)?;
            put32(p,info+16,pid as u32)?;put32(p,info+20,tid as u32)?;
            Ok(1)
        }
        "GetProductInfo" => {
            let out=arg(p,f,4)?;
            if out==0 {return fail(p,ERROR_INVALID_PARAMETER,0);}
            // The Windows API level is independent of SKU. HKOS has no licensed Windows edition.
            put32(p,out,0)?; // PRODUCT_UNDEFINED
            Ok(1)
        }
        "QueryFullProcessImageNameW" | "QueryFullProcessImageNameA" => {
            if !own_process_query(p,a[0]) {return fail(p,ERROR_INVALID_HANDLE,0);}
            if a[1] as u32>1 || a[2]==0 || a[3]==0 {return fail(p,ERROR_INVALID_PARAMETER,0);}
            let path=with(p,|s|s.module_path.clone());
            let path=if a[1] as u32==1 {win_path(p,&path)} else {path};
            let cap=get32(p,a[3])? as u64;
            match put_str(p,a[2],cap,&path,w)? {
                Ok(n)=>{put32(p,a[3],n as u32)?;Ok(1)}
                Err(_)=>fail(p,ERROR_INSUFFICIENT_BUFFER,0)
            }
        }
        "GetVersion" => Ok((19045u64 << 16) | 10), // 10.0 build 19045 API level
        "VerSetConditionMask" => {
            let fields = a[1] as u32 & 255;
            let op = a[2] & 7;
            if fields == 0 || op == 0 { return Ok(a[0]); }
            let shift = (31 - fields.leading_zeros()) * 3;
            Ok(a[0] | (op << shift))
        }
        // Ported/adapted from ReactOS 0.4.14 (sdk/lib/rtl/version.c, GPL-2.0-or-later / LGPL-2.1-or-later)
        // Copyright (C) ReactOS Team (Filip Navara, Hermes Belusca-Maito)
        "VerifyVersionInfoW" | "VerifyVersionInfoA" | "RtlVerifyVersionInfo" => {
            let is_rtl = name == "RtlVerifyVersionInfo";
            let wide = is_rtl || name.ends_with('W');
            let size = if wide {284} else {156};
            let mask = a[1] as u32;
            let cond_mask = a[2];
            if a[0] == 0 || mask == 0 || mask & !255 != 0 || cond_mask == 0 || get32(p, a[0])? != size {
                return if is_rtl { Ok(0xC000_000Du32 as u64) } else { fail(p, ERROR_INVALID_PARAMETER, 0) };
            }
            let b = copy_in(p, a[0], size as u64)?;
            let dword = |i:usize| u32::from_le_bytes([b[i],b[i+1],b[i+2],b[i+3]]);
            let word = |i:usize| u16::from_le_bytes([b[i],b[i+1]]) as u32;
            let sp = size as usize - 8;
            let requested = [dword(8),dword(4),dword(12),dword(16),word(sp+2),word(sp),word(sp+4),b[sp+6] as u32];
            let actual = [0u32,10,19045,2,0,0,0,1];
            let mut decided = false;
            for i in [1usize,0,5,4,2,3,6,7] {
                if mask & (1<<i) == 0 {continue;}
                let (x,y) = (actual[i],requested[i]);
                let op = (cond_mask >> (3*i)) & 7;
                if (i==6 && op<6) || (i!=6 && !(1..=5).contains(&op)) {
                    return if is_rtl { Ok(0xC000_000Du32 as u64) } else { fail(p, ERROR_INVALID_PARAMETER, 0) };
                }
                // Compare major, minor and service pack as an ordered version.
                if matches!(i,1|0|5|4) {
                    if decided {continue;}
                    let lower = match i {1=>0x31,0=>0x30,5=>0x10,_=>0};
                    if x==y && mask & lower != 0 {continue;}
                    decided = true;
                }
                let pass = match op {1=>x==y,2=>x>y,3=>x>=y,4=>x<y,5=>x<=y,6=>x&y==y,_=>x&y!=0};
                if !pass {
                    return if is_rtl { Ok(0xC000_0059u32 as u64) } else { fail(p, 1150, 0) };
                }
            }
            Ok(if is_rtl { 0 } else { 1 })
        }
        "GetVersionExA" | "GetVersionExW" => {
            let size = get32(p, a[0])? as usize; let mut b = vec![0u8; size.clamp(20, 284)];
            b[0..4].copy_from_slice(&(size as u32).to_le_bytes()); b[4..8].copy_from_slice(&10u32.to_le_bytes()); b[12..16].copy_from_slice(&19045u32.to_le_bytes()); b[16..20].copy_from_slice(&2u32.to_le_bytes());
            copy_out(p, a[0], &b)?; Ok(1)
        }
        "RtlGetVersion" => {
            if a[0] == 0 { return Ok(0xC000_000Du32 as u64); }
            let size = get32(p, a[0])? as usize;
            if size < 20 { return Ok(0xC000_000Du32 as u64); }
            let mut b = vec![0u8; size.clamp(20, 284)];
            b[0..4].copy_from_slice(&(size as u32).to_le_bytes()); b[4..8].copy_from_slice(&10u32.to_le_bytes()); b[12..16].copy_from_slice(&19045u32.to_le_bytes()); b[16..20].copy_from_slice(&2u32.to_le_bytes());
            copy_out(p, a[0], &b)?; Ok(0)
        }
        // Ported/adapted from ReactOS 0.4.14 (sdk/lib/rtl/version.c, ntdll, GPL-2.0-or-later / LGPL-2.1-or-later)
        "RtlGetNtVersionNumbers" => {
            if a[0] != 0 { put32(p, a[0], 10)?; }
            if a[1] != 0 { put32(p, a[1], 0)?; }
            if a[2] != 0 { put32(p, a[2], 0xF000_0000 | 19045)?; }
            Ok(0)
        }
        // Ported/adapted from ReactOS 0.4.14 (sdk/lib/rtl/error.c, LGPL-2.1-or-later)
        // Copyright 2000 Alexandre Julliard, 2002 Andriy Palamarchuk, 2010 Andre Hentschel
        "RtlNtStatusToDosError" | "RtlNtStatusToDosErrorNoTeb" => {
            let mut status = a[0] as u32;
            if status == 0 || (status & 0x2000_0000) != 0 {
                return Ok(status as u64);
            }
            if (status & 0xF000_0000) == 0xD000_0000 {
                status &= !0x1000_0000;
            }
            let hi = (status >> 16) as u16;
            if hi == 0xC001 || hi == 0x8007 {
                return Ok((status & 0xFFFF) as u64);
            }
            let err: u32 = match status {
                0x0000_0102 => 258,  // STATUS_TIMEOUT -> WAIT_TIMEOUT
                0x0000_0103 => 997,  // STATUS_PENDING -> ERROR_IO_PENDING
                0x8000_0005 => 234,  // STATUS_BUFFER_OVERFLOW -> ERROR_MORE_DATA
                0x8000_0006 => 18,   // STATUS_NO_MORE_FILES -> ERROR_NO_MORE_FILES
                0xC000_0001 => 31,   // STATUS_UNSUCCESSFUL -> ERROR_GEN_FAILURE
                0xC000_0002 => 1,    // STATUS_NOT_IMPLEMENTED -> ERROR_INVALID_FUNCTION
                0xC000_0005 => 998,  // STATUS_ACCESS_VIOLATION -> ERROR_NOACCESS
                0xC000_0008 => 6,    // STATUS_INVALID_HANDLE -> ERROR_INVALID_HANDLE
                0xC000_000D => 87,   // STATUS_INVALID_PARAMETER -> ERROR_INVALID_PARAMETER
                0xC000_000E => 2,    // STATUS_NO_SUCH_DEVICE -> ERROR_FILE_NOT_FOUND
                0xC000_000F => 2,    // STATUS_NO_SUCH_FILE -> ERROR_FILE_NOT_FOUND
                0xC000_0010 => 1,    // STATUS_INVALID_DEVICE_REQUEST -> ERROR_INVALID_FUNCTION
                0xC000_0011 => 38,   // STATUS_END_OF_FILE -> ERROR_HANDLE_EOF
                0xC000_0017 => 8,    // STATUS_NO_MEMORY -> ERROR_NOT_ENOUGH_MEMORY
                0xC000_0022 => 5,    // STATUS_ACCESS_DENIED -> ERROR_ACCESS_DENIED
                0xC000_0023 => 122,  // STATUS_BUFFER_TOO_SMALL -> ERROR_INSUFFICIENT_BUFFER
                0xC000_0034 => 2,    // STATUS_OBJECT_NAME_NOT_FOUND -> ERROR_FILE_NOT_FOUND
                0xC000_0035 => 183,  // STATUS_OBJECT_NAME_COLLISION -> ERROR_ALREADY_EXISTS
                0xC000_003A => 3,    // STATUS_OBJECT_PATH_NOT_FOUND -> ERROR_PATH_NOT_FOUND
                0xC000_0043 => 32,   // STATUS_SHARING_VIOLATION -> ERROR_SHARING_VIOLATION
                0xC000_0059 => 1150, // STATUS_REVISION_MISMATCH -> ERROR_OLD_WIN_VERSION
                0xC000_009A => 1450, // STATUS_INSUFFICIENT_RESOURCES -> ERROR_NO_SYSTEM_RESOURCES
                0xC000_00BA => 5,    // STATUS_FILE_IS_A_DIRECTORY -> ERROR_ACCESS_DENIED
                0xC000_00BB => 50,   // STATUS_NOT_SUPPORTED -> ERROR_NOT_SUPPORTED
                _ => 317,            // ERROR_MR_MID_NOT_FOUND
            };
            Ok(err as u64)
        }
        // Ported/adapted from ReactOS 0.4.14 (sdk/lib/rtl/unicode.c, GPL-2.0-or-later / LGPL-2.1-or-later)
        "RtlInitUnicodeString" => {
            if a[0] == 0 { return Ok(0); }
            let src = a[1];
            if src != 0 {
                let s = cstr(p, src, true)?;
                let max_bytes = 0xFFFCusize;
                let byte_len = (s.len().saturating_mul(2)).min(max_bytes) as u16;
                copy_out(p, a[0], &byte_len.to_le_bytes())?;
                copy_out(p, a[0] + 2, &byte_len.saturating_add(2).to_le_bytes())?;
                put64(p, a[0] + 8, src)?;
            } else {
                copy_out(p, a[0], &0u16.to_le_bytes())?;
                copy_out(p, a[0] + 2, &0u16.to_le_bytes())?;
                put64(p, a[0] + 8, 0)?;
            }
            Ok(0)
        }
        "RtlCompareUnicodeString" | "RtlEqualUnicodeString" => {
            if a[0] == 0 || a[1] == 0 {
                return Ok(if name == "RtlEqualUnicodeString" { (a[0] == a[1]) as u64 } else { 0 });
            }
            let len1 = get16(p, a[0])? as usize;
            let buf1 = get64(p, a[0] + 8)?;
            let len2 = get16(p, a[1])? as usize;
            let buf2 = get64(p, a[1] + 8)?;
            let n = (len1.min(len2)) / 2;
            let b1 = if n > 0 && buf1 != 0 { copy_in(p, buf1, (n * 2) as u64)? } else { Vec::new() };
            let b2 = if n > 0 && buf2 != 0 { copy_in(p, buf2, (n * 2) as u64)? } else { Vec::new() };
            let ci = (a[2] & 0xFF) != 0;
            let mut cmp: i32 = 0;
            for i in 0..n {
                let mut c1 = u16::from_le_bytes([b1[i * 2], b1[i * 2 + 1]]);
                let mut c2 = u16::from_le_bytes([b2[i * 2], b2[i * 2 + 1]]);
                if ci {
                    if (b'a' as u16..=b'z' as u16).contains(&c1) { c1 -= 32; }
                    if (b'a' as u16..=b'z' as u16).contains(&c2) { c2 -= 32; }
                }
                if c1 != c2 {
                    cmp = (c1 as i32) - (c2 as i32);
                    break;
                }
            }
            if cmp == 0 {
                cmp = (len1 as i32) - (len2 as i32);
            }
            if name == "RtlEqualUnicodeString" {
                Ok((cmp == 0) as u64)
            } else {
                Ok((cmp as i64) as u64)
            }
        }
        "IsWow64Process" => {
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            if a[0] != u64::MAX && a[0] != p.pid { return fail(p, ERROR_INVALID_HANDLE, 0); }
            put32(p, a[1], 0)?; Ok(1)
        }
        "IsWow64Process2" => {
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            if a[0] != u64::MAX && a[0] != p.pid { return fail(p, ERROR_INVALID_HANDLE, 0); }
            copy_out(p, a[1], &0u16.to_le_bytes())?;
            if a[2] != 0 { copy_out(p, a[2], &0x8664u16.to_le_bytes())?; }
            Ok(1)
        }
        "GetSystemDirectoryA" | "GetSystemDirectoryW" => {
            match put_str(p, a[0], a[1] & 0xffff_ffff, "C:\\Windows\\System32", w) {
                Ok(Ok(n)) => Ok(n),
                Ok(Err(need)) => Ok(need),
                Err(_) => fail(p, ERROR_INVALID_PARAMETER, 0),
            }
        }
        "GetWindowsDirectoryA" | "GetWindowsDirectoryW" => {
            match put_str(p, a[0], a[1] & 0xffff_ffff, "C:\\Windows", w) {
                Ok(Ok(n)) => Ok(n),
                Ok(Err(need)) => Ok(need),
                Err(_) => fail(p, ERROR_INVALID_PARAMETER, 0),
            }
        }
        "GetSystemWow64DirectoryA" | "GetSystemWow64DirectoryW" => {
            match put_str(p, a[0], a[1] & 0xffff_ffff, "C:\\Windows\\SysWOW64", w) {
                Ok(Ok(n)) => Ok(n),
                Ok(Err(need)) => Ok(need),
                Err(_) => fail(p, ERROR_INVALID_PARAMETER, 0),
            }
        }
        "GetSystemInfo" | "GetNativeSystemInfo" => {
            let mut b = [0u8; 48]; b[0..2].copy_from_slice(&9u16.to_le_bytes()); b[4..8].copy_from_slice(&4096u32.to_le_bytes());
            b[8..16].copy_from_slice(&0x10000u64.to_le_bytes()); b[16..24].copy_from_slice(&(vmm::USER_STACK_TOP - 1).to_le_bytes());
            let (mask, n) = online_cpu_mask();
            b[24..32].copy_from_slice(&mask.to_le_bytes()); b[32..36].copy_from_slice(&n.to_le_bytes());
            b[36..40].copy_from_slice(&8664u32.to_le_bytes()); b[40..44].copy_from_slice(&0x10000u32.to_le_bytes()); b[44..46].copy_from_slice(&6u16.to_le_bytes());
            copy_out(p, a[0], &b)?; Ok(0)
        }
        "GetLogicalProcessorInformationEx" => {
            let rel = a[0] as u32;
            let buf_ptr = a[1];
            let len_ptr = a[2];
            if len_ptr == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let cap = get32(p, len_ptr)?;
            let (mask, n) = online_cpu_mask();
            let mut out = Vec::<u8>::new();
            let push_proc = |out: &mut Vec<u8>, kind: u32, flags: u8| {
                let mut rec = [0u8; 48];
                rec[0..4].copy_from_slice(&kind.to_le_bytes());
                rec[4..8].copy_from_slice(&48u32.to_le_bytes());
                rec[8] = flags;
                rec[30..32].copy_from_slice(&1u16.to_le_bytes()); // GroupCount
                rec[32..40].copy_from_slice(&mask.to_le_bytes()); // GroupMask[0].Mask
                out.extend_from_slice(&rec);
            };
            let push_numa = |out: &mut Vec<u8>, kind: u32| {
                let mut rec = [0u8; 48];
                rec[0..4].copy_from_slice(&kind.to_le_bytes());
                rec[4..8].copy_from_slice(&48u32.to_le_bytes());
                rec[30..32].copy_from_slice(&1u16.to_le_bytes()); // GroupCount
                rec[32..40].copy_from_slice(&mask.to_le_bytes());
                out.extend_from_slice(&rec);
            };
            let push_cache = |out: &mut Vec<u8>| {
                let mut rec = [0u8; 56];
                rec[0..4].copy_from_slice(&2u32.to_le_bytes()); // RelationCache
                rec[4..8].copy_from_slice(&56u32.to_le_bytes());
                rec[8] = 1; // Level 1
                rec[9] = 8; // Associativity
                rec[10..12].copy_from_slice(&64u16.to_le_bytes()); // LineSize
                rec[12..16].copy_from_slice(&(32 * 1024u32).to_le_bytes()); // CacheSize
                rec[16..20].copy_from_slice(&0u32.to_le_bytes()); // CacheUnified
                rec[38..40].copy_from_slice(&1u16.to_le_bytes()); // GroupCount
                rec[40..48].copy_from_slice(&mask.to_le_bytes());
                out.extend_from_slice(&rec);
            };
            let push_group = |out: &mut Vec<u8>| {
                let mut rec = [0u8; 80];
                rec[0..4].copy_from_slice(&4u32.to_le_bytes()); // RelationGroup
                rec[4..8].copy_from_slice(&80u32.to_le_bytes());
                rec[8..10].copy_from_slice(&1u16.to_le_bytes()); // MaximumGroupCount
                rec[10..12].copy_from_slice(&1u16.to_le_bytes()); // ActiveGroupCount
                rec[32] = n.min(64) as u8; // MaximumProcessorCount
                rec[33] = n.min(64) as u8; // ActiveProcessorCount
                rec[72..80].copy_from_slice(&mask.to_le_bytes()); // ActiveProcessorMask
                out.extend_from_slice(&rec);
            };
            match rel {
                0 => push_proc(&mut out, 0, 0),
                1 | 6 => push_numa(&mut out, rel),
                2 => push_cache(&mut out),
                3 => push_proc(&mut out, 3, 0),
                4 => push_group(&mut out),
                0xffff => {
                    push_proc(&mut out, 0, 0);
                    push_numa(&mut out, 1);
                    push_cache(&mut out);
                    push_proc(&mut out, 3, 0);
                    push_group(&mut out);
                }
                _ => return fail(p, ERROR_INVALID_PARAMETER, 0),
            }
            let need = out.len() as u32;
            put32(p, len_ptr, need)?;
            if buf_ptr == 0 || cap < need {
                return fail(p, ERROR_INSUFFICIENT_BUFFER, 0);
            }
            copy_out(p, buf_ptr, &out)?;
            Ok(1)
        }
        "IsProcessorFeaturePresent" => Ok(matches!(a[0], 6 | 7 | 10 | 13) as u64), // SSE, 3DNow-free x64 baseline: XMMI, XMMI64, SSE3 reported
        "GetComputerNameA" | "GetComputerNameW" => { let cap = get32(p, a[1])? as u64; match put_str(p, a[0], cap, "HKOS", w)? { Ok(n) => { put32(p, a[1], n as u32)?; Ok(1) } Err(need) => { put32(p, a[1], need as u32)?; fail(p, 111, 0) } } }
        "GetUserNameA" | "GetUserNameW" => { let cap = get32(p, a[1])? as u64; let u = String::from(if p.uid == 0 { "root" } else { "user" }); match put_str(p, a[0], cap, &u, w)? { Ok(n) => { put32(p, a[1], n as u32 + 1)?; Ok(1) } Err(need) => { put32(p, a[1], need as u32)?; fail(p, ERROR_INSUFFICIENT_BUFFER, 0) } } }
        // Process-local recursive critical sections. Never sleep while holding the state lock.
        "InitializeCriticalSection" | "InitializeCriticalSectionAndSpinCount" | "InitializeCriticalSectionEx" => {
            if a[0] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            copy_out(p, a[0], &[0u8; 40])?;
            with(p, |s| { s.critical_sections.initialize(a[0]); });
            Ok(1)
        }
        "EnterCriticalSection" | "TryEnterCriticalSection" => {
            if a[0] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let tid = sched::current_tid();
            loop {
                let result = with(p, |s| s.critical_sections.try_enter(a[0], tid));
                match result {
                    crate::win_critical::EnterResult::Acquired => return Ok(1),
                    crate::win_critical::EnterResult::Invalid => return fail(p, ERROR_INVALID_PARAMETER, 0),
                    crate::win_critical::EnterResult::Busy if name == "TryEnterCriticalSection" => return Ok(0),
                    crate::win_critical::EnterResult::Busy => sched::sleep_ms(1),
                }
            }
        }
        "LeaveCriticalSection" => {
            let tid = sched::current_tid();
            let valid = with(p, |s| s.critical_sections.leave(a[0], tid));
            if valid { Ok(0) } else { fail(p, ERROR_INVALID_PARAMETER, 0) }
        }
        "DeleteCriticalSection" => { with(p, |s| { s.critical_sections.delete(a[0]); }); Ok(0) }
        "InitializeSRWLock" => {
            if a[0] == 0 || a[0] & 7 != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            copy_out(p, a[0], &[0u8; 8])?;
            with(p, |s| { s.srw.remove(&a[0]); }); Ok(0)
        }
        "AcquireSRWLockExclusive" | "AcquireSRWLockShared" | "TryAcquireSRWLockExclusive" | "TryAcquireSRWLockShared" => {
            if a[0] == 0 || a[0] & 7 != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            get64(p, a[0])?;
            let tid = sched::current_tid();
            let shared = matches!(name, "AcquireSRWLockShared" | "TryAcquireSRWLockShared");
            let nonblocking = matches!(name, "TryAcquireSRWLockExclusive" | "TryAcquireSRWLockShared");
            loop {
                let acquired = with(p, |s| {
                    let (writer, readers) = s.srw.entry(a[0]).or_insert_with(|| (None, BTreeMap::new()));
                    if writer.is_some() { return false; }
                    if shared {
                        let depth = readers.entry(tid).or_insert(0);
                        if *depth == u32::MAX { return false; }
                        *depth += 1;
                    } else {
                        if !readers.is_empty() { return false; }
                        *writer = Some(tid);
                    }
                    true
                });
                if acquired { return Ok(if nonblocking { 1 } else { 0 }); }
                if nonblocking { return Ok(0); }
                sched::sleep_ms(1);
            }
        }
        "ReleaseSRWLockExclusive" | "ReleaseSRWLockShared" => {
            let tid = sched::current_tid();
            let valid = with(p, |s| {
                let Some((writer, readers)) = s.srw.get_mut(&a[0]) else { return false; };
                if name == "ReleaseSRWLockExclusive" {
                    if *writer != Some(tid) { return false; }
                    *writer = None;
                } else {
                    let Some(depth) = readers.get_mut(&tid) else { return false; };
                    *depth -= 1;
                    if *depth == 0 { readers.remove(&tid); }
                }
                if writer.is_none() && readers.is_empty() { s.srw.remove(&a[0]); }
                true
            });
            if valid { Ok(0) } else { fail(p, ERROR_INVALID_PARAMETER, 0) }
        }
        "InitializeConditionVariable" => {
            if a[0] == 0 || a[0] & 7 != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            copy_out(p, a[0], &[0u8; 8])?; Ok(0)
        }
        "WakeAllConditionVariable" | "WakeConditionVariable" => {
            if a[0] == 0 || a[0] & 7 != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            get64(p, a[0])?;
            with(p, |s| { for (&(addr, _), ready) in s.cv_waiters.iter_mut() {
                if addr == a[0] && !*ready { *ready = true; if name == "WakeConditionVariable" { break; } }
            }}); Ok(0)
        }
        "SleepConditionVariableCS" | "SleepConditionVariableSRW" => {
            if a[0] == 0 || a[0] & 7 != 0 || a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            get64(p, a[0])?; get64(p, a[1])?;
            let tid = sched::current_tid(); let key = (a[0], tid);
            let srw = name == "SleepConditionVariableSRW";
            if srw && (a[1] & 7 != 0 || a[3] & !1 != 0) { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let shared = srw && a[3] == 1;
            let registered = with(p, |s| {
                if s.cv_waiters.contains_key(&key) { return false; }
                if srw {
                    let Some((writer, readers)) = s.srw.get_mut(&a[1]) else { return false; };
                    if shared {
                        if readers.get(&tid) != Some(&1) { return false; }
                        readers.remove(&tid);
                    } else {
                        if *writer != Some(tid) { return false; }
                        *writer = None;
                    }
                    if writer.is_none() && readers.is_empty() { s.srw.remove(&a[1]); }
                } else {
                    if !s.critical_sections.release_for_wait(a[1], tid) { return false; }
                }
                s.cv_waiters.insert(key, false); true
            });
            if !registered { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let ms = a[2] as u32;
            let deadline = crate::time::uptime_ms().saturating_add(ms as u64);
            let signaled = loop {
                let result = with(p, |s| {
                    let ready = s.cv_waiters.get(&key).copied().unwrap_or(false);
                    if ready || (ms != u32::MAX && crate::time::uptime_ms() >= deadline) {
                        s.cv_waiters.remove(&key); Some(ready)
                    } else { None }
                });
                if let Some(v) = result { break v; }
                sched::sleep_ms(1);
            };
            loop {
                let result = with(p, |s| {
                    if srw {
                        let (writer, readers) = s.srw.entry(a[1]).or_insert_with(|| (None, BTreeMap::new()));
                        if writer.is_some() { return crate::win_critical::EnterResult::Busy; }
                        if shared { readers.insert(tid, 1); }
                        else { if !readers.is_empty() { return crate::win_critical::EnterResult::Busy; } *writer = Some(tid); }
                        crate::win_critical::EnterResult::Acquired
                    } else {
                        s.critical_sections.try_enter(a[1], tid)
                    }
                });
                match result {
                    crate::win_critical::EnterResult::Acquired => break,
                    crate::win_critical::EnterResult::Busy => sched::sleep_ms(1),
                    crate::win_critical::EnterResult::Invalid => return fail(p, ERROR_INVALID_PARAMETER, 0),
                }
            }
            if signaled { Ok(1) } else { fail(p, 1460, 0) }
        }
        "InitOnceBeginInitialize" => {
            let address = a[0];
            let flags = a[1] as u32;
            let pending_out = a[2];
            let context_out = a[3];
            if address == 0 || address & 7 != 0 || pending_out == 0 || flags & !3 != 0 {
                return fail(p, ERROR_INVALID_PARAMETER, 0);
            }
            let once_word = get64(p, address)?;
            put64(p, address, once_word)?;
            let pending_word = get32(p, pending_out)?;
            put32(p, pending_out, pending_word)?;
            let asynchronous = flags & 2 != 0;
            let check_only = flags & 1 != 0;
            let tid = sched::current_tid();
            loop {
                let result = with(p, |s| {
                    s.init_once
                        .entry(address)
                        .or_default()
                        .begin(tid, asynchronous, check_only)
                });
                match result {
                    crate::win_once::BeginResult::Started => {
                        put32(p, pending_out, 1)?;
                        return Ok(1);
                    }
                    crate::win_once::BeginResult::Complete(context) => {
                        put32(p, pending_out, 0)?;
                        if context_out != 0 { put64(p, context_out, context)?; }
                        return Ok(1);
                    }
                    crate::win_once::BeginResult::NotComplete => {
                        put32(p, pending_out, 1)?;
                        return Ok(0);
                    }
                    crate::win_once::BeginResult::Pending if check_only => {
                        put32(p, pending_out, 1)?;
                        return Ok(0);
                    }
                    crate::win_once::BeginResult::Pending => sched::sleep_ms(1),
                    crate::win_once::BeginResult::ModeMismatch
                    | crate::win_once::BeginResult::Reentrant => {
                        return fail(p, ERROR_INVALID_PARAMETER, 0);
                    }
                }
            }
        }
        "InitOnceComplete" => {
            let address = a[0];
            let flags = a[1] as u32;
            let context = a[2];
            let asynchronous = flags & 2 != 0;
            let failed = flags & 4 != 0;
            if address == 0 || address & 7 != 0 || flags & !6 != 0
                || (asynchronous && failed) || (failed && context != 0)
                || (!failed && context & 3 != 0)
            {
                return fail(p, ERROR_INVALID_PARAMETER, 0);
            }
            let once_word = get64(p, address)?;
            put64(p, address, once_word)?;
            let tid = sched::current_tid();
            let valid = with(p, |s| {
                s.init_once.get_mut(&address).is_some_and(|once| {
                    once.complete(tid, asynchronous, failed, context)
                })
            });
            if valid { Ok(1) } else { fail(p, ERROR_INVALID_PARAMETER, 0) }
        }
        "TlsAlloc" => {
            let index = with(p, |s| { if let Some(i) = s.tls.iter().position(|x| x.is_none()) { s.tls[i] = Some(BTreeMap::new()); Some(i as u64) } else if s.tls.len() < 1088 { s.tls.push(Some(BTreeMap::new())); Some(s.tls.len() as u64 - 1) } else { None } });
            match index { Some(i) => Ok(i), None => fail(p, ERROR_NOT_ENOUGH_MEMORY, 0xffff_ffff) }
        }
        "FlsAlloc" => {
            let cb = a[0];
            let index = with(p, |s| { if let Some(i) = s.fls.iter().position(|x| x.is_none()) { s.fls[i] = Some((cb, BTreeMap::new())); Some(i as u64) } else if s.fls.len() < 128 { s.fls.push(Some((cb, BTreeMap::new()))); Some(s.fls.len() as u64 - 1) } else { None } });
            match index { Some(i) => Ok(i), None => fail(p, ERROR_NOT_ENOUGH_MEMORY, 0xffff_ffff) }
        }
        "TlsFree" => { let valid = with(p, |s| match s.tls.get_mut(a[0] as u32 as usize) { Some(x @ Some(_)) => { *x = None; true } _ => false }); if valid { Ok(1) } else { fail(p, ERROR_INVALID_PARAMETER, 0) } }
        "FlsFree" => {
            let freed = with(p, |s| match s.fls.get_mut(a[0] as u32 as usize) { Some(x @ Some(_)) => x.take(), _ => None });
            match freed {
                Some((cb, values)) => {
                    let steps: VecDeque<(u64, [u64; 4])> = if cb != 0 {
                        values.into_values().filter(|&v| v != 0).map(|v| (cb, [v, 0, 0, 0])).collect()
                    } else {
                        VecDeque::new()
                    };
                    if steps.is_empty() { Ok(1) } else { run(p, f, Cont::new(f, steps, Finish::Value(1))) }
                }
                None => fail(p, ERROR_INVALID_PARAMETER, 0),
            }
        }
        "TlsGetValue" | "FlsGetValue" | "FlsGetValue2" => {
            let tid = sched::current_tid();
            let v = with(p, |s| {
                let idx = a[0] as u32 as usize;
                if name == "TlsGetValue" { s.tls.get(idx).and_then(|slot| slot.as_ref()).map(|values| values.get(&tid).copied().unwrap_or(0)) }
                else { s.fls.get(idx).and_then(|slot| slot.as_ref()).map(|(_, values)| values.get(&tid).copied().unwrap_or(0)) }
            });
            match v { Some(v) if name == "FlsGetValue2" => Ok(v), Some(v) => ok_clear(p, v), None => fail(p, ERROR_INVALID_PARAMETER, 0) }
        }
        "TlsSetValue" | "FlsSetValue" => {
            let tid = sched::current_tid();
            let valid = with(p, |s| {
                let idx = a[0] as u32 as usize;
                let values = if name == "TlsSetValue" { s.tls.get_mut(idx).and_then(|slot| slot.as_mut()) } else { s.fls.get_mut(idx).and_then(|slot| slot.as_mut()).map(|(_, v)| v) };
                match values { Some(values) => { if a[1] == 0 { values.remove(&tid); } else { values.insert(tid, a[1]); } true } None => false }
            });
            if valid { Ok(1) } else { fail(p, ERROR_INVALID_PARAMETER, 0) }
        }
        "SetUnhandledExceptionFilter" => Ok(with(p, |s| core::mem::replace(&mut s.unhandled_filter, a[0]))),
        "UnhandledExceptionFilter" => {
            let uf = with(p, |s| s.unhandled_filter);
            if uf == 0 { return Ok(0); }
            let steps = VecDeque::from([(uf, [a[0], 0, 0, 0])]);
            run(p, f, Cont::new(f, steps, Finish::Last))
        }
        "DebugBreak" => raise_exception(p, f, [0x80000003,0,0,0]),
        "RaiseFailFastException" => {
            let code = if a[0] == 0 { 0xc0000602 } else { get32(p,a[0]).unwrap_or(0xc0000602) };
            crate::kprintln!("HKOS_WIN_FAIL_FAST pid={} code={:#x}",p.pid,code);
            exit(p.clone(),code as i64)
        }
        "RaiseException" => raise_exception(p, f, a),
        "SetErrorMode" => {
            let mode = a[0] as u32 & 0x8007;
            Ok(with(p, |s| core::mem::replace(&mut s.error_mode, mode)) as u64)
        }
        "GetErrorMode" => Ok(with(p, |s| s.error_mode) as u64),
        "SetThreadErrorMode" => {
            let mode = a[0] as u32;
            if mode & !0x8007 != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let tid = sched::current_tid();
            let old = with(p, |s| s.thread_error_modes.get(&tid).copied().unwrap_or(0));
            if a[1] != 0 { put32(p, a[1], old)?; }
            with(p, |s| {
                if mode == 0 { s.thread_error_modes.remove(&tid); }
                else { s.thread_error_modes.insert(tid, mode); }
            });
            ok_clear(p, 1)
        }
        "FindFirstChangeNotificationA" | "FindFirstChangeNotificationW" => {
            let filter=a[2] as u32;
            if filter==0 || filter & !0x5f!=0 {return fail(p,ERROR_INVALID_PARAMETER,INVALID_HANDLE)}
            let raw=cstr(p,a[0],w)?;
            if raw.is_empty(){return fail(p,ERROR_PATH_NOT_FOUND,INVALID_HANDLE)}
            let path=win_path(p,&raw);
            let recursive=a[1] as u32!=0;
            let baseline=match directory_state(p,&path,recursive,filter){
                Ok(state)=>state,Err(err)=>return fail(p,err,INVALID_HANDLE)
            };
            let subscriber_id = crate::fs::alloc_watch_subscriber();
            let _ = crate::fs::WATCH_BROKER.lock().add_watch(hkos_kernel::fs_watch::WatchSpec {
                subscriber_id,
                path: path.clone(),
                recursive,
                inotify_mask: 0,
                win32_filter: filter,
            });
            let handle=with(p,|s|{
                if s.events.len()+s.pending_threads>=256 {return None}
                let h=s.next_event;
                s.next_event=h.checked_add(4).filter(|v|*v<0x20000000)?;
                let watch=DirectoryWatch{subscriber_id,path,recursive,filter,baseline,signaled:false,generation:0};
                s.events.insert(h,Arc::new(crate::sync::SpinLock::new(WaitObject::Directory(watch))));
                Some(h)
            });
            if handle.is_none() { crate::fs::WATCH_BROKER.lock().remove_subscriber(subscriber_id); }
            match handle{Some(h)=>Ok(h),None=>fail(p,ERROR_NOT_ENOUGH_MEMORY,INVALID_HANDLE)}
        }
        "FindNextChangeNotification" => match refresh_wait_source(p,a[0],true){
            Ok(())=>Ok(1),Err(err)=>fail(p,err,0)
        },
        "FindCloseChangeNotification" => {
            let closed=with(p,|s|{
                if !s.events.get(&a[0]).is_some_and(|e|matches!(&*e.lock(),WaitObject::Directory(_))){return false}
                s.wait_flags.remove(&a[0]);s.events.remove(&a[0]);true
            });
            if closed {Ok(1)}else{fail(p,ERROR_INVALID_HANDLE,0)}
        }
        "CreateEventA" | "CreateEventW" | "CreateEventExA" | "CreateEventExW" => {
            let (event_name, manual, signaled) = if name.starts_with("CreateEventEx") {
                let flags = a[2] as u32;
                if flags & !3 != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
                // CoreCLR requests MAXIMUM_ALLOWED with SYNCHRONIZE and
                // EVENT_MODIFY_STATE. Only private, default-security events
                // are supported below. Reject handles lacking either operation.
                let access = a[3] as u32 & !0x0200_0000;
                if !matches!(access, 0x001f0003 | 0x00100002 | 0x10000000) { return fail(p, 120, 0); }
                (a[1], flags & 1 != 0, flags & 2 != 0)
            } else {
                (a[3], a[1] as u32 != 0, a[2] as u32 != 0)
            };
            if event_name!=0 {return fail(p,120,0)}
            let inherit=if a[0]==0 {false} else {
                let Ok(sa)=copy_in(p,a[0],24) else {return fail(p,998,0)};
                if sa[..4]!=24u32.to_le_bytes() {return fail(p,ERROR_INVALID_PARAMETER,0)}
                if sa[8..16]!=[0;8] {return fail(p,120,0)}
                sa[16..20]!=[0;4]
            };
            let handle = with(p, |s| {
                if s.events.len() + s.pending_threads >= 256 { return None; }
                let h = s.next_event;
                s.next_event = h.checked_add(4).filter(|v| *v < 0x20000000)?;
                if inherit {s.wait_flags.insert(h,1);}
                s.events.insert(h, Arc::new(crate::sync::SpinLock::new(WaitObject::Event { manual, signaled })));
                Some(h)
            });
            match handle { Some(h) => { sched::set_win_last_error(0); Ok(h) }, None => fail(p, ERROR_NOT_ENOUGH_MEMORY, 0) }
        }
        "SetEvent" | "ResetEvent" => {
            if with(p, |s| { if let Some(e) = s.events.get(&a[0]) { if let WaitObject::Event { signaled, .. } = &mut *e.lock() { *signaled = name == "SetEvent"; return true; } } false }) { Ok(1) }
            else { fail(p, ERROR_INVALID_HANDLE, 0) }
        }
        "CreateSemaphoreA" | "CreateSemaphoreW" | "CreateSemaphoreExA" | "CreateSemaphoreExW" => {
            if name.starts_with("CreateSemaphoreEx") {
                if arg(p,f,4)? as u32 != 0 { return fail(p,ERROR_INVALID_PARAMETER,0); }
                // Do not hand out a fully capable handle for a restricted request.
                let rights = arg(p,f,5)? as u32;
                if !matches!(rights, 0x1f0003 | 0x10000000) { return fail(p,120,0); }
            }
            if a[0] != 0 || a[3] != 0 { return fail(p, 120, 0); }
            let initial = a[1] as i32; let max = a[2] as i32;
            if initial < 0 || max <= 0 || initial > max { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let handle = with(p, |s| {
                if s.events.len() + s.pending_threads >= 256 { return None; }
                let h = s.next_event;
                s.next_event = h.checked_add(4).filter(|v| *v < 0x20000000)?;
                s.events.insert(h, Arc::new(crate::sync::SpinLock::new(WaitObject::Semaphore { count: initial as u32, max: max as u32 })));
                Some(h)
            });
            match handle { Some(h) => ok_clear(p, h), None => fail(p, ERROR_NOT_ENOUGH_MEMORY, 0) }
        }
        "ReleaseSemaphore" => {
            let release = a[1] as i32;
            if release <= 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let object = with(p, |s| s.events.get(&a[0]).cloned());
            let Some(object) = object else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            let mut object = object.lock();
            let WaitObject::Semaphore { count, max } = &mut *object else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            let Some(next) = count.checked_add(release as u32).filter(|n| *n <= *max) else { return fail(p, 298, 0); };
            put32(p, a[2], *count)?;
            *count = next;
            Ok(1)
        }
        "CreateMutexA" | "CreateMutexW" => {
            if a[0] != 0 || a[2] != 0 { return fail(p, 120, 0); }
            let initial = a[1] as u32 != 0;
            let tid = sched::current_tid();
            let handle = with(p, |s| {
                if s.events.len() + s.pending_threads >= 256 { return None; }
                let h = s.next_event;
                s.next_event = h.checked_add(4).filter(|v| *v < 0x20000000)?;
                s.events.insert(h, Arc::new(crate::sync::SpinLock::new(WaitObject::Mutex { owner: if initial { Some(tid) } else { None }, depth: if initial { 1 } else { 0 }, abandoned: false })));
                Some(h)
            });
            match handle { Some(h) => ok_clear(p, h), None => fail(p, ERROR_NOT_ENOUGH_MEMORY, 0) }
        }
        "ReleaseMutex" => {
            let tid = sched::current_tid();
            let object = with(p, |s| s.events.get(&a[0]).cloned());
            let Some(object) = object else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            let mut object = object.lock();
            let WaitObject::Mutex { owner, depth, .. } = &mut *object else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            if *owner != Some(tid) || *depth == 0 { return fail(p, 288, 0); }
            *depth -= 1;
            if *depth == 0 { *owner = None; }
            Ok(1)
        }
        "WaitForMultipleObjects" | "WaitForMultipleObjectsEx" => {
            let count = a[0] as u32 as usize;
            if count == 0 || count > 64 || a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0xffff_ffff); }
            let alertable = name == "WaitForMultipleObjectsEx" && arg(p, f, 4)? as u32 != 0;
            let raw = match copy_in(p, a[1], (count * 8) as u64) { Ok(b) => b, Err(_) => return fail(p, 998, 0xffff_ffff) };
            let handles: Vec<u64> = raw.chunks_exact(8).map(|b| u64::from_le_bytes(b.try_into().unwrap())).collect();
            let all = a[2] as u32 != 0;
            let ms = a[3] as u32;
            let tid = sched::current_tid();
            let deadline = crate::time::uptime_ms().saturating_add(ms as u64);
            loop {
                for &h in &handles {let _=refresh_wait_source(p,h,false);}
                // Serialize multi-object acquisition with single-object waits and cleanup.
                // Reject aliases as well as duplicate handles to avoid locking an object twice.
                let result = with(p, |s| -> Result<Option<u64>, u32> {
                    let mut objects = Vec::with_capacity(count);
                    for h in &handles {
                        let object = s.events.get(h).ok_or(ERROR_INVALID_HANDLE)?;
                        if objects.iter().any(|other| Arc::ptr_eq(other, object)) { return Err(ERROR_INVALID_PARAMETER); }
                        objects.push(object.clone());
                    }
                    let now = crate::time::uptime_ms();
                    let mut guards: Vec<_> = objects.iter().map(|o| {
                        let mut g = o.lock();
                        poll_wait_object(&mut *g, now);
                        g
                    }).collect();
                    let available = |o: &WaitObject| match o {
                        WaitObject::Thread { code, .. } => code.is_some(),
                        WaitObject::Event { signaled, .. } => *signaled,
                        WaitObject::Semaphore { count, .. } => *count != 0,
                        WaitObject::Mutex { owner, .. } => owner.is_none() || *owner == Some(tid),
                        WaitObject::Directory(w) => w.signaled,
                        WaitObject::Child{code,..} => code.is_some(),
                        WaitObject::Timer { signaled, .. } => *signaled,
                    };
                    let selected: Vec<usize> = if all {
                        if !guards.iter().all(|g| available(&**g)) { return Ok(None); }
                        (0..count).collect()
                    } else {
                        match guards.iter().position(|g| available(&**g)) { Some(i) => vec![i], None => return Ok(None) }
                    };
                    for &i in &selected {
                        if matches!(&*guards[i], WaitObject::Mutex { owner, depth, .. } if *owner == Some(tid) && *depth == u32::MAX) { return Err(ERROR_NOT_ENOUGH_MEMORY); }
                    }
                    let mut abandoned_index = None;
                    for &i in &selected {
                        match &mut *guards[i] {
                            WaitObject::Thread { .. } => {},
                            WaitObject::Event { manual, signaled } => { if !*manual { *signaled = false; } },
                            WaitObject::Semaphore { count, .. } => *count -= 1,
                            WaitObject::Mutex { owner, depth, abandoned } => {
                                if *owner == Some(tid) { *depth += 1; }
                                else { *owner = Some(tid); *depth = 1; if *abandoned { abandoned_index.get_or_insert(i); } *abandoned = false; }
                            }
                            WaitObject::Directory(_) | WaitObject::Child{..} => {},
                            WaitObject::Timer { manual, signaled, .. } => { if !*manual { *signaled = false; } },
                        }
                    }
                    Ok(Some(if let Some(i) = abandoned_index { 0x80 + i as u64 } else if all { 0 } else { selected[0] as u64 }))
                });
                match result { Err(e) => return fail(p, e, 0xffff_ffff), Ok(Some(v)) => return Ok(v), Ok(None) => {} }
                if alertable { if let Some(v) = drain_apcs(p, f)? { return Ok(v); } }
                let remaining = deadline.saturating_sub(crate::time::uptime_ms());
                if ms != u32::MAX && remaining == 0 { return Ok(0x102); }
                if sched::current_killed() {return fail(p,995,0xffff_ffff)}
                sched::sleep_ms(if ms == u32::MAX { 10 } else { remaining.min(10) });
            }
        }
        "WaitForSingleObject" | "WaitForSingleObjectEx" => {
            let alertable = name == "WaitForSingleObjectEx" && a[2] as u32 != 0;
            match wait_single_object(p, f, a[0], a[1] as u32, alertable)? {
                Ok(v) => Ok(v),
                Err(e) => fail(p, e, 0xffff_ffff),
            }
        }
        "GetExitCodeThread" => {
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let code = if a[0] == u64::MAX - 1 { Some(259) } else { with(p, |s| s.events.get(&a[0]).and_then(|o| match &*o.lock() { WaitObject::Thread { code, .. } => Some(code.unwrap_or(259)), _ => None })) };
            let Some(code) = code else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            if put32(p, a[1], code).is_err() { return fail(p, ERROR_INVALID_PARAMETER, 0); } Ok(1)
        }
        "GetExitCodeProcess" => {
            if !own_process_query(p,a[0]) {
                if a[1]==0{return fail(p,87,0)}
                let _=refresh_wait_source(p,a[0],false);
                let code=with(p,|s|match &*s.events.get(&a[0])?.lock(){
                    WaitObject::Child{code,..}=>Some(code.unwrap_or(259)),_=>None
                });
                let Some(code)=code else{return fail(p,ERROR_INVALID_HANDLE,0)};
                put32(p,a[1],code)?;return Ok(1)
            }
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            if put32(p, a[1], 259).is_err() { return fail(p, ERROR_INVALID_PARAMETER, 0); } Ok(1)
        } // STILL_ACTIVE (only the own process is reachable)
        "FormatMessageA" | "FormatMessageW" => { // FORMAT_MESSAGE_FROM_SYSTEM with a caller buffer: short English text
            let code = a[2] as u32; let msg = match code { 0 => "The operation completed successfully.", 2 => "The system cannot find the file specified.", 3 => "The system cannot find the path specified.", 5 => "Access is denied.", 6 => "The handle is invalid.", 8 => "Not enough memory resources are available to process this command.", 87 => "The parameter is incorrect.", _ => "Unknown error." };
            let text = format!("{}\r\n", msg); let flags = a[0] as u32; let (buf, cap) = (arg(p, f, 4)?, arg(p, f, 5)? as u32 as u64);
            if flags & 0x100 != 0 { let b: Vec<u8> = if w { text.encode_utf16().flat_map(|u| u.to_le_bytes()).collect() } else { text.as_bytes().to_vec() }; let at = heap_bytes(p, &b)?; put64(p, buf, at)?; return Ok(text.len() as u64); }
            match put_str(p, buf, cap, &text, w)? { Ok(n) => Ok(n), Err(_) => fail(p, ERROR_INSUFFICIENT_BUFFER, 0) }
        }
        "GetThreadLocale" => Ok(with(&p, |s| s.thread_locales.get(&sched::current_tid()).copied().unwrap_or(0x0409)) as u64),
        "SetThreadLocale" => {
            with(&p, |s| { s.thread_locales.insert(sched::current_tid(), a[0] as u32); });
            Ok(1)
        }
        "GetUserDefaultLCID" | "GetSystemDefaultLCID" | "GetUserDefaultLangID" | "GetSystemDefaultLangID" | "GetUserDefaultUILanguage" => Ok(0x409),
        "GetNumberFormatA" | "GetNumberFormatW" => {
            let out=arg(p,f,4)?;
            let cap=arg(p,f,5)? as i32;
            let fmt=a[3];
            if cap<0 || (cap>0 && out==0) || a[2]==0 || (fmt!=0 && a[1]!=0) {return fail(p,87,0)}
            let raw=cstr(p,a[2],w)?;
            let (digits,leading,grouping,decimal,sep,order)=if fmt==0{
                (2,1,3,String::from("."),String::from(","),1)
            }else{
                if fmt.checked_add(36).is_none(){return fail(p,87,0)}
                (get32(p,fmt)?,get32(p,fmt+4)?,get32(p,fmt+8)?,cstr(p,get64(p,fmt+16)?,w)?,cstr(p,get64(p,fmt+24)?,w)?,get32(p,fmt+32)?)
            };
            let Some(value)=hkos_kernel::win32_gui::number_text(&raw,digits as usize,leading!=0,grouping,&decimal,&sep,order) else{return fail(p,87,0)};
            let needed=1+if w{value.encode_utf16().count()}else{value.len()};
            if cap>0 && put_str(p,out,cap as u64,&value,w)?.is_err(){return fail(p,122,0)}
            Ok(needed as u64)
        }
        "GetLocaleInfoEx" => {
            if a[0]!=0 {
                let locale=cstr(p,a[0],true)?;
                if !locale.is_empty() && !locale.eq_ignore_ascii_case("en-US") && !locale.eq_ignore_ascii_case("en") && locale!="!x-sys-default-locale" {
                    return fail(p,ERROR_INVALID_PARAMETER,0);
                }
            }
            let neutral = a[0] != 0 && cstr_w(p, a[0])?.eq_ignore_ascii_case("en");
            get_locale_info(p,a,true,neutral)
        }
        "GetLocaleInfoA" | "GetLocaleInfoW" => get_locale_info(p, a, w, a[0] as u32 == 9),
        "EncodePointer" | "DecodePointer" => Ok(a[0]),
        "InitializeSListHead" => { copy_out(p, a[0], &[0u8; 16])?; Ok(0) }
        "CreateThread" => {
            let flags = arg(p, f, 4)? as u32; let out = arg(p, f, 5)?;
            const STACK_RESERVATION: u32 = 0x10000;
            if a[0] != 0 || flags & !(4 | STACK_RESERVATION) != 0 { return fail(p, 120, 0); }
            // Stack reservations round up to allocation granularity. HKOS
            // allocates physical pages lazily as the new thread touches them.
            let size = if flags & STACK_RESERVATION != 0 && a[1] != 0 {
                let Some(n) = a[1].checked_add(65535) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
                n & !65535
            } else { a[1] };
            match create_win_thread_start(p, size, a[2], a[3], out, 0,flags&4!=0)? {
                Ok(handle) => Ok(handle),
                Err(werr) => fail(p, werr, 0),
            }
        }
        "RtlCaptureContext" => { rtl_capture_context(p, f, a[0])?; Ok(0) }
        "RtlRestoreContext" => rtl_restore_context(p, f, a[0], a[1]),
        "RtlPcToFileHeader" => {
            let base = rtl_pc_to_module(p, a[0]).map(|(b, _)| b).unwrap_or(0);
            put64(p, a[1], base)?;
            Ok(base)
        }
        "RtlLookupFunctionEntry" => rtl_lookup_function_entry_dispatch(p, f, a[0], a[1]),
        "RtlVirtualUnwind" => {
            let ctx_ptr = arg(p, f, 4)?;
            let handler_data = arg(p, f, 5)?;
            let est_frame = arg(p, f, 6)?;
            rtl_virtual_unwind(p, a[0], a[1], a[2], a[3], ctx_ptr, handler_data, est_frame, arg(p,f,7)?)
        }
        "RtlAddFunctionTable" => {
            let ok = with(p, |s| dyn_table_add(&mut s.dyn_func_tables, a[0], a[1] as u32, a[2]));
            Ok(if ok { 1 } else { 0 })
        }
        "RtlDeleteFunctionTable" => {
            let ok = with(p, |s| dyn_table_delete(&mut s.dyn_func_tables, &mut s.dyn_func_callbacks, a[0]));
            Ok(if ok { 1 } else { 0 })
        }
        "RtlInstallFunctionTableCallback" => {
            let context = arg(p, f, 4)?;
            let ok = with(p, |s| dyn_callback_install(&mut s.dyn_func_callbacks, a[0], a[1], a[2] as u32 as u64, a[3], context));
            Ok(if ok { 1 } else { 0 })
        }
        "AddVectoredExceptionHandler" => {
            Ok(with(p, |s| vectored_add(&mut s.veh_handlers, &mut s.next_veh, a[0] != 0, a[1])))
        }
        "RemoveVectoredExceptionHandler" => {
            Ok(if with(p, |s| vectored_remove(&mut s.veh_handlers, a[0])) { 1 } else { 0 })
        }
        "AddVectoredContinueHandler" => {
            Ok(with(p, |s| vectored_add(&mut s.vch_handlers, &mut s.next_vch, a[0] != 0, a[1])))
        }
        "RemoveVectoredContinueHandler" => {
            Ok(if with(p, |s| vectored_remove(&mut s.vch_handlers, a[0])) { 1 } else { 0 })
        }
        "RegOpenKeyExW" | "RegOpenKeyExA" => {
            let _registry = match reg_begin(p) { Ok(g)=>g, Err(e)=>return Ok(e as u64) };
            let sub = if a[1] != 0 { cstr(p, a[1], w)? } else { String::new() };
            let sam = a[3] as u32;
            let out = arg(p, f, 4)?;
            if out == 0 { return Ok(ERROR_INVALID_PARAMETER as u64); }
            let res = with(p, |s| {
                let base = reg_base_path(s, a[0])?;
                let full = reg_apply_wow64(reg_join(&base, &sub), sam);
                if !s.reg_keys.contains_key(&full) { return None; }
                let h = s.next_reg_handle; s.next_reg_handle += 4;
                s.reg_handles.insert(h, full);
                Some(h)
            });
            match res {
                Some(h) => {
                    if let Err(e) = put64(p, out, h) {
                        with(p, |s| { s.reg_handles.remove(&h); });
                        return Err(e);
                    }
                    Ok(0)
                }
                None => Ok(ERROR_FILE_NOT_FOUND as u64),
            }
        }
        "RegCreateKeyExW" | "RegCreateKeyExA" => {
            let _registry = match reg_begin(p) { Ok(g)=>g, Err(e)=>return Ok(e as u64) };
            let sub = if a[1] != 0 { cstr(p, a[1], w)? } else { String::new() };
            let sam = arg(p, f, 5)? as u32;
            let out = arg(p, f, 7)?;
            let disp = arg(p, f, 8)?;
            if out == 0 { return Ok(ERROR_INVALID_PARAMETER as u64); }
            let res = with(p, |s| {
                let base = reg_base_path(s, a[0])?;
                let full = reg_apply_wow64(reg_join(&base, &sub), sam);
                let existed = s.reg_keys.contains_key(&full);
                if !existed {
                    let mut cur = String::new();
                    for part in full.split('\\') {
                        if !cur.is_empty() { cur.push('\\'); }
                        cur.push_str(part);
                        s.reg_keys.entry(cur.clone()).or_insert_with(|| RegKey { values: BTreeMap::new() });
                    }
                }
                let h = s.next_reg_handle; s.next_reg_handle += 4;
                s.reg_handles.insert(h, full);
                Some((h, if existed { 2u32 } else { 1u32 }, !existed))
            });
            match res {
                Some((h, d, created)) => {
                    if created {
                        if let Err(e) = reg_save_hive(p) {
                            with(p,|s|s.reg_handles.remove(&h));
                            return Ok(e as u64);
                        }
                    }
                    if let Err(e) = put64(p, out, h) {
                        with(p, |s| { s.reg_handles.remove(&h); });
                        return Err(e);
                    }
                    if disp != 0 {
                        if let Err(e) = put32(p, disp, d) {
                            with(p, |s| { s.reg_handles.remove(&h); });
                            return Err(e);
                        }
                    }
                    Ok(0)
                }
                None => Ok(ERROR_INVALID_HANDLE as u64),
            }
        }
        "RegQueryValueExW" | "RegQueryValueExA" => {
            let _registry = match reg_begin(p) { Ok(g)=>g, Err(e)=>return Ok(e as u64) };
            if a[2] != 0 { return Ok(ERROR_INVALID_PARAMETER as u64); }
            let vname = if a[1] != 0 { cstr(p, a[1], w)?.to_ascii_lowercase() } else { String::new() };
            let ty_out = a[3];
            let data_out = arg(p, f, 4)?;
            let len_inout = arg(p, f, 5)?;
            if data_out != 0 && len_inout == 0 { return Ok(ERROR_INVALID_PARAMETER as u64); }
            let val = with(p, |s| {
                let kpath = reg_base_path(s, a[0])?;
                s.reg_keys.get(&kpath)?.values.get(&vname).cloned()
            });
            let Some(val) = val else { return Ok(ERROR_FILE_NOT_FOUND as u64); };
            if ty_out != 0 { put32(p, ty_out, val.ty)?; }
            let bytes: Vec<u8> = if !w && val.ty == 7 {
                let Some(bytes) = hkos_kernel::win_registry::multi_sz_to_ansi(&val.data) else {
                    return Ok(ERROR_INVALID_DATA as u64);
                };
                bytes
            } else if !w && (val.ty == 1 || val.ty == 2) {
                let u16s: Vec<u16> = val.data.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                let s = String::from_utf16_lossy(&u16s);
                let mut b = s.trim_end_matches('\0').as_bytes().to_vec(); b.push(0); b
            } else { val.data };
            if len_inout != 0 {
                let cap = u32::from_le_bytes(copy_in(p, len_inout, 4)?.try_into().unwrap()) as usize;
                put32(p, len_inout, bytes.len() as u32)?;
                if data_out != 0 {
                    if cap < bytes.len() { return Ok(234); } // ERROR_MORE_DATA
                    copy_out(p, data_out, &bytes)?;
                }
            }
            Ok(0)
        }
        "RegGetValueA" | "RegGetValueW" => {
            let _registry = match reg_begin(p) { Ok(g)=>g, Err(e)=>return Ok(e as u64) };
            let sub = if a[1] != 0 { cstr(p,a[1],w)? } else { String::new() };
            let vname = if a[2] != 0 { cstr(p,a[2],w)?.to_ascii_lowercase() } else { String::new() };
            let flags = a[3] as u32;
            let ty_out = arg(p,f,4)?;
            let data_out = arg(p,f,5)?;
            let len_out = arg(p,f,6)?;
            if data_out != 0 && len_out == 0 { return Ok(87); }
            let cap = if data_out != 0 { get32(p,len_out)? as usize } else { 0 };
            let reject = |error:u64| -> Result<u64,i64> {
                if flags & 0x20000000 != 0 && cap != 0 {
                    if !crate::mm::is_user_range(data_out,cap as u64) { return Ok(998); }
                    let zero = [0u8;512];
                    for n in (0..cap).step_by(zero.len()) {
                        copy_out(p,data_out+n as u64,&zero[..zero.len().min(cap-n)])?;
                    }
                }
                Ok(error)
            };
            let view = (flags >> 8) & 0x300;
            let filter = flags & 0xffff;
            if view == 0x300 || flags & !0x3003ffff != 0 ||
                (filter != 0xffff && filter & 4 != 0 && flags & 0x10000000 == 0) {
                return reject(87);
            }
            let result = with(p,|s| {
                let base = reg_base_path(s,a[0]).ok_or(6u64)?;
                let full = reg_apply_wow64(reg_join(&base,&sub),view);
                s.reg_keys.get(&full).and_then(|k|k.values.get(&vname)).cloned().ok_or(2u64)
            });
            let mut val = match result { Ok(v)=>v, Err(e)=>return reject(e) };
            if matches!(val.ty,1|2|7) {
                if val.data.len()%2 != 0 { return reject(13); }
                let mut units:Vec<u16> = val.data.chunks_exact(2)
                    .map(|pair|u16::from_le_bytes([pair[0],pair[1]])).collect();
                if units.last()!=Some(&0) { units.push(0); }
                if val.ty == 7 && !units.ends_with(&[0,0]) { units.push(0); }
                if val.ty == 2 && flags & 0x10000000 == 0 {
                    let text = String::from_utf16_lossy(&units[..units.len()-1]);
                    units = expand_env_string(p,&text).encode_utf16().chain(core::iter::once(0)).collect();
                    val.ty = 1;
                }
                val.data = if w { units.into_iter().flat_map(u16::to_le_bytes).collect() }
                    else { String::from_utf16_lossy(&units).into_bytes() };
            }
            let bit = match val.ty { 0=>1,1=>2,2=>4,3=>8,4=>16,7=>32,11=>64,_=>0 };
            if ty_out != 0 { put32(p,ty_out,val.ty)?; }
            put32(p,len_out,val.data.len() as u32)?;
            if filter != 0 && filter != 0xffff && filter & bit == 0 { return reject(1630); }
            if val.ty == 3 && ((filter == 24 && val.data.len()!=4) || (filter == 72 && val.data.len()!=8)) {
                return reject(1629);
            }
            if data_out != 0 {
                if cap < val.data.len() { return reject(234); }
                copy_out(p,data_out,&val.data)?;
            }
            Ok(0)
        }
        "RegSetValueExW" | "RegSetValueExA" => {
            let _registry = match reg_begin(p) { Ok(g)=>g, Err(e)=>return Ok(e as u64) };
            let vname = if a[1] != 0 { cstr(p, a[1], w)?.to_ascii_lowercase() } else { String::new() };
            let ty = a[3] as u32;
            let data_ptr = arg(p, f, 4)?;
            let cb = arg(p,f,5)? as u32 as u64;
            if cb > 65536 || (cb != 0 && data_ptr == 0) || a[2] as u32 != 0 { return Ok(ERROR_INVALID_PARAMETER as u64); }
            let raw = if cb > 0 && data_ptr != 0 { copy_in(p, data_ptr, cb)? } else { Vec::new() };
            let data = if !w && ty == 7 {
                String::from_utf8_lossy(&raw).encode_utf16().flat_map(u16::to_le_bytes).collect()
            } else if !w && (ty == 1 || ty == 2) {
                let s = String::from_utf8_lossy(&raw);
                reg_utf16_sz(s.trim_end_matches('\0'))
            } else { raw };
            let ok = with(p, |s| {
                let kpath = reg_base_path(s, a[0])?;
                s.reg_keys.get_mut(&kpath)?.values.insert(vname, RegValue { ty, data });
                Some(())
            });
            if ok.is_some() {
                Ok(reg_save_hive(p).err().unwrap_or(0) as u64)
            } else { Ok(ERROR_INVALID_HANDLE as u64) }
        }
        "RegDeleteValueW" | "RegDeleteValueA" => {
            let _registry = match reg_begin(p) { Ok(g)=>g, Err(e)=>return Ok(e as u64) };
            let vname = if a[1] != 0 { cstr(p, a[1], w)?.to_ascii_lowercase() } else { String::new() };
            let ok = with(p, |s| {
                let kpath = reg_base_path(s, a[0])?;
                s.reg_keys.get_mut(&kpath)?.values.remove(&vname)?;
                Some(())
            });
            if ok.is_some() {
                Ok(reg_save_hive(p).err().unwrap_or(0) as u64)
            } else { Ok(ERROR_FILE_NOT_FOUND as u64) }
        }
        "RegDeleteKeyW" | "RegDeleteKeyA" | "RegDeleteKeyExW" | "RegDeleteKeyExA" => {
            let _registry = match reg_begin(p) { Ok(g)=>g, Err(e)=>return Ok(e as u64) };
            let sub = if a[1] != 0 { cstr(p, a[1], w)? } else { String::new() };
            let view = if name.starts_with("RegDeleteKeyEx") {
                if a[3] as u32 != 0 || !matches!(a[2] as u32,0|0x100|0x200) { return Ok(87); }
                a[2] as u32
            } else { 0 };
            if sub.trim_matches(['/', '\\']).is_empty() { return Ok(87); }
            let result = with(p,|s| {
                let base = reg_base_path(s,a[0]).ok_or(ERROR_INVALID_HANDLE)?;
                let full = reg_apply_wow64(reg_join(&base,&sub),view);
                let prefix = format!("{}\\",full);
                if s.reg_keys.keys().any(|k|k.starts_with(&prefix)) { return Err(ERROR_ACCESS_DENIED); }
                s.reg_keys.remove(&full).ok_or(ERROR_FILE_NOT_FOUND)?;
                Ok(())
            });
            if let Err(e) = result { return Ok(e as u64); }
            Ok(reg_save_hive(p).err().unwrap_or(0) as u64)
        }
        "RegFlushKey" => {
            let _registry = match reg_begin(p) { Ok(g)=>g, Err(e)=>return Ok(e as u64) };
            let kpath = with(p, |s| reg_base_path(s, a[0]));
            if kpath.is_none() { return Ok(ERROR_INVALID_HANDLE as u64); }
            if let Err(e) = reg_save_hive(p) { return Ok(e as u64); }
            if crate::fs::persist::mounted() && crate::fs::persist::sync().is_err() { return Ok(1016); }
            Ok(0)
        }
        "RegEnumKeyExW" => {
            let _registry = match reg_begin(p) { Ok(g)=>g, Err(e)=>return Ok(e as u64) };
            let idx = a[1] as usize;
            let name_ptr = a[2];
            let cch_ptr = a[3];
            let subkey = with(p, |s| {
                let kpath = reg_base_path(s, a[0])?;
                let prefix = format!("{}\\", kpath);
                let mut children: Vec<String> = s.reg_keys.keys()
                    .filter_map(|k| k.strip_prefix(&prefix))
                    .filter(|rest| !rest.contains('\\') && !rest.is_empty())
                    .map(|r| String::from(r))
                    .collect();
                children.sort(); children.dedup();
                children.get(idx).cloned()
            });
            let Some(child) = subkey else { return Ok(259); }; // ERROR_NO_MORE_ITEMS
            if cch_ptr == 0 || name_ptr == 0 { return Ok(ERROR_INVALID_PARAMETER as u64); }
            let cap = u32::from_le_bytes(copy_in(p, cch_ptr, 4)?.try_into().unwrap()) as u64;
            match put_str(p, name_ptr, cap, &child, true)? {
                Ok(n) => { put32(p, cch_ptr, n as u32)?; Ok(0) }
                Err(need) => { put32(p, cch_ptr, need as u32)?; Ok(234) }
            }
        }
        "RegEnumValueW" => {
            let _registry = match reg_begin(p) { Ok(g)=>g, Err(e)=>return Ok(e as u64) };
            if arg(p, f, 4)? != 0 { return Ok(ERROR_INVALID_PARAMETER as u64); }
            let idx = a[1] as usize;
            let name_ptr = a[2];
            let cch_ptr = a[3];
            let ty_out = arg(p, f, 5)?;
            let data_out = arg(p, f, 6)?;
            let len_inout = arg(p, f, 7)?;
            if data_out != 0 && len_inout == 0 { return Ok(ERROR_INVALID_PARAMETER as u64); }
            let item = with(p, |s| {
                let kpath = reg_base_path(s, a[0])?;
                s.reg_keys.get(&kpath)?.values.iter().nth(idx).map(|(k, v)| (k.clone(), v.clone()))
            });
            let Some((vname, val)) = item else { return Ok(259); };
            if cch_ptr == 0 || name_ptr == 0 { return Ok(ERROR_INVALID_PARAMETER as u64); }
            let cap = u32::from_le_bytes(copy_in(p, cch_ptr, 4)?.try_into().unwrap()) as u64;
            match put_str(p, name_ptr, cap, &vname, true)? {
                Ok(n) => put32(p, cch_ptr, n as u32)?,
                Err(need) => { put32(p, cch_ptr, need as u32)?; return Ok(234); }
            }
            if ty_out != 0 { put32(p, ty_out, val.ty)?; }
            if len_inout != 0 {
                let dcap = u32::from_le_bytes(copy_in(p, len_inout, 4)?.try_into().unwrap()) as usize;
                put32(p, len_inout, val.data.len() as u32)?;
                if data_out != 0 {
                    if dcap < val.data.len() { return Ok(234); }
                    copy_out(p, data_out, &val.data)?;
                }
            }
            Ok(0)
        }
        "RegCloseKey" => {
            let h = a[0];
            if (h as u32) >= 0x8000_0000 && (h as u32) <= 0x8000_0007 { return Ok(0); }
            let ok = with(p, |s| s.reg_handles.remove(&h).is_some());
            Ok(if ok { 0 } else { ERROR_INVALID_HANDLE as u64 })
        }
        "WaitOnAddress" => {
            let (addr, cmp_addr, sz, ms) = (a[0], a[1], a[2] as usize, a[3] as u32);
            if addr == 0 || cmp_addr == 0 || !matches!(sz, 1 | 2 | 4 | 8) { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let Ok(cmp) = copy_in(p,cmp_addr,sz as u64) else { return fail(p,998,0); };
            let timeout = (ms != u32::MAX).then(|| crate::time::ms_to_ticks(ms as u64));
            // Compare all bytes while holding the same queue lock as wake.
            // The futex predicate is equality, not a truncated 32-bit value.
            let result = crate::ipc::futex_wait_mask(p.pid,addr,1,timeout,u32::MAX,|| {
                copy_in(p,addr,sz as u64).ok().map(|current| u32::from(current == cmp))
            });
            match result {
                0 | crate::syscall::EAGAIN => Ok(1),
                crate::syscall::ETIMEDOUT => fail(p,1460,0),
                crate::syscall::EFAULT => fail(p,998,0),
                _ => fail(p,ERROR_OPERATION_ABORTED,0),
            }
        }
        "WakeByAddressSingle" | "WakeByAddressAll" => {
            let count = if name == "WakeByAddressSingle" { 1 } else { usize::MAX };
            crate::ipc::futex_wake(p.pid,a[0],count);
            Ok(0)
        }
        "BCryptOpenAlgorithmProvider" | "BCryptCreateHash" => {
            let provider = name == "BCryptOpenAlgorithmProvider";
            let out = if provider {a[0]} else {a[1]};
            if out == 0 { return Ok(0xc000000d); }
            const REUSABLE: u32 = 0x20;
            let flags = if provider { a[3] } else { arg(p,f,6)? } as u32;
            let mut reusable = flags & REUSABLE != 0;
            if flags & !REUSABLE != 0 { return Ok(0xc00000bb); }
            let alg;
            if provider {
                let algorithm = cstr(p,a[1],true)?;
                if a[2] != 0 { return Ok(0xc00000bb); }
                if algorithm.eq_ignore_ascii_case("SHA256") { alg = CngAlgorithm::Sha256; }
                else if algorithm.eq_ignore_ascii_case("SHA1") { alg = CngAlgorithm::Sha1; }
                else {
                    return Ok(0xc00000bb);
                }
            } else {
                let Some((inherit,kind))=with(p,|s|s.cng_providers.get(&a[0]).copied()) else {return Ok(0xc0000008)};
                alg = kind;
                reusable |= inherit;
                if arg(p,f,4)? != 0 || arg(p,f,5)? as u32 != 0 {return Ok(0xc00000bb);}
                if a[2]!=0 && (a[3] as u32)<256 {return Ok(0xc0000023);}
            }
            let id = with(p,|s|{
                if s.cng_providers.len()+s.cng_hashes.len()>=1024 {return 0}
                s.cng_next+=1;
                if provider {s.cng_providers.insert(s.cng_next,(reusable,alg));}
                else {s.cng_hashes.insert(s.cng_next,(reusable,alg,Some(alg.start())));}
                s.cng_next
            });
            if id == 0 {return Ok(0xc0000017);}
            if put64(p,out,id).is_err(){
                with(p,|s|{s.cng_providers.remove(&id);s.cng_hashes.remove(&id);});
                return Ok(0xc000000d);
            }
            Ok(0)
        }
        "BCryptCloseAlgorithmProvider" | "BCryptDestroyHash" => {
            if name == "BCryptCloseAlgorithmProvider" && a[1] as u32 != 0 { return Ok(0xc000000d); }
            let removed=with(p,|s|if name=="BCryptDestroyHash" {s.cng_hashes.remove(&a[0]).is_some()} else {s.cng_providers.remove(&a[0]).is_some()});
            Ok(if removed {0} else {0xc0000008})
        }
        "BCryptGetProperty" => {
            let Some(alg)=with(p,|s|s.cng_providers.get(&a[0]).map(|v|v.1)
                .or_else(||s.cng_hashes.get(&a[0]).map(|v|v.1))) else {return Ok(0xc0000008)};
            let value = match cstr(p,a[1],true)?.as_str() {
                "ObjectLength"=>256, "HashDigestLength"=>alg.len(), "HashBlockLength"=>64, _=>return Ok(0xc00000bb)
            };
            let count=arg(p,f,4)?;
            if count==0 || arg(p,f,5)? as u32 != 0 {return Ok(0xc000000d);}
            put32(p,count,4)?;
            if a[2]!=0 {
                if (a[3] as u32)<4 {return Ok(0xc0000023);}
                put32(p,a[2],value)?;
            }
            Ok(0)
        }
        "BCryptHashData" | "BCryptFinishHash" => {
            if a[3] as u32 != 0 {return Ok(0xc000000d);}
            let n=a[2] as u32 as u64;
            if name=="BCryptFinishHash" {
                if a[1]==0 {return Ok(0xc000000d);}
                let hash=with(p,|s| {
                    let (reuse,alg,state)=s.cng_hashes.get_mut(&a[0]).ok_or(0xc0000008u64)?;
                    if n!=alg.len() as u64 {return Err(0xc000000d);}
                    let old=state.take().ok_or(0xc0000008u64)?;
                    if *reuse { *state=Some(alg.start()); }
                    Ok(old)
                });
                match hash {
                    Err(status) => return Ok(status),
                    Ok(CngDigest::Sha1(h)) => copy_out(p,a[1],&sha1::Digest::finalize(h))?,
                    Ok(CngDigest::Sha256(h)) => copy_out(p,a[1],&h.finish())?,
                }
            } else {
                if !with(p,|s|s.cng_hashes.get(&a[0]).is_some_and(|(_,_,h)|h.is_some())){return Ok(0xc0000008);}
                let mut pos=0;
                while pos<n {
                    let len=(n-pos).min(65536);
                    let bytes=copy_in(p,a[1].checked_add(pos).ok_or(-14i64)?,len)?;
                    if with(p,|s|s.cng_hashes.get_mut(&a[0]).and_then(|(_,_,h)|h.as_mut()).map(|h|h.update(&bytes))).is_none(){return Ok(0xc0000008);}
                    pos+=len;
                }
            }
            Ok(0)
        }
        "CryptAcquireContextA" | "CryptAcquireContextW" => {
            // Only transient contexts. Never create or delete persistent key containers.
            if a[0]==0 {return fail(p,87,0);}
            let flags=arg(p,f,4)? as u32;
            if flags & !0x40 != 0xf0000000 {return fail(p,0x80090009,0);}
            if !matches!(a[3] as u32,1|24) {return fail(p,0x80090014,0);}
            if a[1]!=0 && !cstr(p,a[1],w)?.is_empty() {return fail(p,0x80090016,0);}
            if a[2]!=0 && !cstr(p,a[2],w)?.is_empty() {return fail(p,0x80090013,0);}
            let handle=with(p,|s|{
                let id=s.next_rng_context;
                s.next_rng_context=id.checked_add(1)?;
                s.rng_contexts.insert(id);
                Some(id)
            });
            let Some(handle)=handle else{return fail(p,8,0);};
            if put64(p,a[0],handle).is_err() {
                with(p,|s|{s.rng_contexts.remove(&handle);});
                return fail(p,998,0);
            }
            Ok(1)
        }
        "CryptGenRandom" => {
            if !with(p,|s|s.rng_contexts.contains(&a[0])) {return fail(p,6,0);}
            let len=a[1] as u32 as u64;
            if len!=0 && a[2]==0 {return fail(p,87,0);}
            match fill_csprng_bytes(p,a[2],len) {
                Ok(true)=>Ok(1),
                Ok(false)=>fail(p,0x80090020,0),
                Err(_)=>fail(p,998,0),
            }
        }
        "CryptReleaseContext" => {
            if a[1] as u32!=0 {return fail(p,87,0);}
            if !with(p,|s|s.rng_contexts.remove(&a[0])) {return fail(p,6,0);}
            Ok(1)
        }
        "BCryptGenRandom" => {
            let pb = a[1];
            let cb = a[2] as u32 as u64;
            if pb == 0 { return Ok(0xC000_000Du32 as u64); } // STATUS_INVALID_PARAMETER
            if cb == 0 { return Ok(0); } // STATUS_SUCCESS
            if !fill_csprng_bytes(p, pb, cb)? { return Ok(0xC000_0001u32 as u64); } // STATUS_UNSUCCESSFUL
            Ok(0) // STATUS_SUCCESS
        }
        "SystemFunction036" => {
            if a[0] == 0 && a[1] > 0 { return Ok(0); }
            fill_random_bytes(p, a[0], (a[1] as u32) as u64)?;
            Ok(1)
        }
        "CoCreateGuid" => {
            if a[0] == 0 { return Ok(0x8007_0057u32 as u64); } // E_INVALIDARG
            let mut g = [0u8; 16];
            if crate::random::fill(&mut g).is_err() {
                g[0..8].copy_from_slice(&crate::random::u64().to_le_bytes());
                g[8..16].copy_from_slice(&crate::random::u64().to_le_bytes());
            }
            g[7] = (g[7] & 0x0F) | 0x40; // GUID.Data3 is little-endian
            g[8] = (g[8] & 0x3F) | 0x80; // RFC 4122 variant 1
            copy_out(p, a[0], &g)?;
            Ok(0) // S_OK
        }
        "RegisterDragDrop" => {
            let hwnd=a[0]; let target=a[1];
            if target==0 {return Ok(E_INVALIDARG as u64)}
            if !with(p,|s|s.com_init.get(&sched::current_tid()).is_some_and(|(_,mode)|mode&2!=0)){return Ok(0x8004_01f0)}
            let vt=get64(p,target)?;
            let add_ref=get64(p,vt.checked_add(8).ok_or(crate::syscall::EFAULT)?)?;
            let release=get64(p,vt.checked_add(16).ok_or(crate::syscall::EFAULT)?)?;
            if add_ref==0||release==0{return Ok(E_INVALIDARG as u64)}
            let hr=with(p,|s|{
                if !s.gui.wins.contains_key(&hwnd){return 0x8004_0102u64}
                if s.drop_targets.contains_key(&hwnd){return 0x8004_0101}
                s.drop_targets.insert(hwnd,(target,release));0
            });
            if hr!=0{return Ok(hr)}
            let result=run(p,f,Cont::new(f,VecDeque::from([(add_ref,[target,0,0,0])]),Finish::Value(0)));
            if result.is_err(){with(p,|s|s.drop_targets.remove(&hwnd));}
            result
        }
        "RevokeDragDrop" => {
            let Some((target,release))=with(p,|s|s.drop_targets.remove(&a[0]))else{return Ok(0x8004_0100)};
            run(p,f,Cont::new(f,VecDeque::from([(release,[target,0,0,0])]),Finish::Value(0)))
        }
        "OleInitialize" | "CoInitialize" | "CoInitializeEx" => {
            if a[0] != 0 { return Ok(E_INVALIDARG as u64); }
            let flags = if name != "CoInitializeEx" { 2u32 } else { a[1] as u32 }; // COINIT_APARTMENTTHREADED = 2
            Ok(com_init_thread(p, flags) as u64)
        }
        "CoUninitialize" | "OleUninitialize" => {
            com_uninit_thread(p);
            Ok(0)
        }
        "CoTaskMemAlloc" => Ok(heap_alloc(p, a[0], false)?),
        "CoTaskMemFree" => { if a[0] != 0 { heap_free(p, a[0]); } Ok(0) }
        "CoTaskMemRealloc" => {
            if a[0] == 0 { return Ok(heap_alloc(p, a[1], false)?); }
            if a[1] == 0 { heap_free(p, a[0]); return Ok(0); }
            Ok(heap_realloc(p, a[0], a[1], false)?)
        }
        "CLSIDFromString" | "IIDFromString" => {
            if a[0] == 0 || a[1] == 0 { return Ok(0x8007_0057u32 as u64); } // E_INVALIDARG
            let s = cstr(p, a[0], true)?;
            let Some(guid) = parse_guid_str(&s) else { return Ok(0x8004_01F3u32 as u64); }; // CO_E_CLASSSTRING
            copy_out(p, a[1], &guid)?;
            Ok(0) // S_OK
        }
        "StringFromGUID2" => {
            if a[0] == 0 || a[1] == 0 || (a[2] as i32) < 39 { return Ok(0); }
            let g = copy_in(p, a[0], 16)?;
            let formatted = format_guid_str(&g);
            let mut out: Vec<u8> = formatted.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
            out.extend_from_slice(&[0, 0]);
            copy_out(p, a[1], &out)?;
            Ok(39)
        }
        "CoRegisterClassObject" => {
            let reg_out = arg(p, f, 4)?;
            if a[0] == 0 || a[1] == 0 || reg_out == 0 { return Ok(E_INVALIDARG as u64); }
            let raw = copy_in(p, a[0], 16)?;
            let clsid: [u8; 16] = raw.try_into().unwrap();
            let flags = a[3] as u32;
            let cookie = with(p, |s| {
                let mut c = s.next_com_cookie;
                while c == 0 || s.com_classes.contains_key(&(c as u64)) { c = c.wrapping_add(1).max(1); }
                s.next_com_cookie = c.wrapping_add(1).max(1);
                s.com_classes.insert(c as u64, (clsid, a[1], flags));
                c
            });
            put32(p, reg_out, cookie)?;
            Ok(0) // S_OK
        }
        "CoRevokeClassObject" => {
            let removed = with(p, |s| s.com_classes.remove(&(a[0] as u32 as u64)).is_some());
            Ok(if removed { 0 } else { E_INVALIDARG as u64 })
        }
        "CoGetClassObject" => {
            let ppv = arg(p, f, 4)?;
            if a[0] == 0 || a[3] == 0 || ppv == 0 { return Ok(E_INVALIDARG as u64); }
            put64(p, ppv, 0)?;
            let tid = sched::current_tid();
            if !with(p, |s| s.com_init.contains_key(&tid)) { return Ok(CO_E_NOTINITIALIZED as u64); }
            let raw = copy_in(p, a[0], 16)?;
            let clsid: [u8; 16] = raw.try_into().unwrap();
            let Some(factory_ptr) = with(p, |s| s.com_classes.values().find(|(c, _, _)| *c == clsid).map(|&(_, ptr, _)| ptr)) else {
                return Ok(REGDB_E_CLASSNOTREG as u64);
            };
            if let Ok(vt) = get64(p, factory_ptr) {
                if let Ok(qi) = get64(p, vt) {
                    if qi != 0 && p.space.lock().vmas.range(..=qi).next_back().is_some_and(|(_, v)| qi < v.end && v.prot & PROT_X != 0) {
                        return run(p, f, Cont::new(f, VecDeque::from([(qi, [factory_ptr, a[3], ppv, 0])]), Finish::Last));
                    }
                }
            }
            put64(p, ppv, factory_ptr)?;
            Ok(0)
        }
        "CoCreateInstance" => {
            let ppv = arg(p, f, 4)?;
            if ppv == 0 || a[0] == 0 || a[3] == 0 { return Ok(E_INVALIDARG as u64); }
            put64(p, ppv, 0)?;
            let tid = sched::current_tid();
            if !with(p, |s| s.com_init.contains_key(&tid)) { return Ok(CO_E_NOTINITIALIZED as u64); }
            let raw = copy_in(p, a[0], 16)?;
            let clsid: [u8; 16] = raw.try_into().unwrap();
            let Some(factory_ptr) = with(p, |s| s.com_classes.values().find(|(c, _, _)| *c == clsid).map(|&(_, ptr, _)| ptr)) else {
                return Ok(REGDB_E_CLASSNOTREG as u64);
            };
            if let Ok(vt) = get64(p, factory_ptr) {
                if let Ok(create_inst) = get64(p, vt + 24) {
                    if create_inst != 0 && p.space.lock().vmas.range(..=create_inst).next_back().is_some_and(|(_, v)| create_inst < v.end && v.prot & PROT_X != 0) {
                        return run(p, f, Cont::new(f, VecDeque::from([(create_inst, [factory_ptr, a[1], a[3], ppv])]), Finish::Last));
                    }
                }
            }
            Ok(0x8000_4002u32 as u64) // E_NOINTERFACE
        }
        "CreateStreamOnHGlobal" => {
            let (mut hg, del_on_rel, ppstm) = (a[0], a[1] as u32 != 0, a[2]);
            if ppstm == 0 { return Ok(E_POINTER as u64); }
            put64(p, ppstm, 0)?;
            let data = if hg == 0 {
                hg = heap_alloc(p, 1, true)?;
                if hg == 0 { return Ok(E_OUTOFMEMORY as u64); }
                Vec::new()
            } else {
                let Some(sz) = with(p, |s| s.heap_live.get(&hg).copied()) else {
                    return Ok(E_INVALIDARG as u64);
                };
                copy_in(p, hg, sz.min(64 << 20))?
            };
            let obj = match alloc_com_object(p, ComObjectKind::Stream {
                data, pos: 0, hglobal: hg, delete_on_release: del_on_rel,
            }) {
                Ok(o) => o,
                Err(_) => return Ok(E_OUTOFMEMORY as u64),
            };
            put64(p, ppstm, obj)?;
            Ok(0)
        }
        "GetHGlobalFromStream" => {
            let (pstm, phg) = (a[0], a[1]);
            if pstm == 0 || phg == 0 { return Ok(E_INVALIDARG as u64); }
            put64(p, phg, 0)?;
            let snap = with(p, |s| match s.com_objects.get(&pstm).map(|o| &o.kind) {
                Some(ComObjectKind::Stream { data, hglobal, .. }) => Some((*hglobal, data.clone())),
                _ => None,
            });
            let Some((old_hg, data)) = snap else { return Ok(E_INVALIDARG as u64); };
            let need = (data.len() as u64).max(1);
            let new_hg = if old_hg == 0 { heap_alloc(p, need, true)? } else { heap_realloc(p, old_hg, need, true)? };
            if new_hg == 0 { return Ok(E_OUTOFMEMORY as u64); }
            if !data.is_empty() { copy_out(p, new_hg, &data)?; }
            with(p, |s| {
                if let Some(ComObject { kind: ComObjectKind::Stream { hglobal, .. }, .. }) = s.com_objects.get_mut(&pstm) {
                    *hglobal = new_hg;
                }
            });
            put64(p, phg, new_hg)?;
            Ok(0)
        }
        // ---- WinRT HSTRING & activation (combase.dll) -------------------------------------------------
        "RoInitialize" => {
            let flags = match a[0] as u32 { 0 => 2u32, 1 => 0u32, _ => return Ok(E_INVALIDARG as u64) };
            Ok(com_init_thread(p, flags) as u64)
        }
        "RoUninitialize" => {
            com_uninit_thread(p);
            Ok(0)
        }
        "WindowsCreateString" => {
            if a[2] == 0 { return Ok(E_POINTER as u64); }
            put64(p, a[2], 0)?;
            let len = a[1] as u32;
            if len == 0 { return Ok(0); }
            if a[0] == 0 { return Ok(E_POINTER as u64); }
            if len > (1 << 24) { return Ok(E_OUTOFMEMORY as u64); }
            let byte_len = (len as u64) * 2;
            let raw = copy_in(p, a[0], byte_len)?;
            let ptr = heap_alloc(p, byte_len + 2, false)?;
            if ptr == 0 { return Ok(E_OUTOFMEMORY as u64); }
            if let Err(e) = copy_out(p, ptr, &raw).and_then(|_| copy_out(p, ptr + byte_len, &[0, 0])) {
                heap_free(p, ptr);
                return Err(e);
            }
            with(p, |s| s.hstrings.insert(ptr, len));
            put64(p, a[2], ptr)?;
            Ok(0)
        }
        "WindowsDeleteString" => {
            if a[0] != 0 && with(p, |s| s.hstrings.remove(&a[0])).is_some() {
                heap_free(p, a[0]);
            }
            Ok(0)
        }
        "WindowsGetStringRawBuffer" => {
            if a[0] == 0 {
                if a[1] != 0 { put32(p, a[1], 0)?; }
                return Ok(empty_hstring_ptr(p)?);
            }
            if let Some(len) = with(p, |s| s.hstrings.get(&a[0]).copied()) {
                if a[1] != 0 { put32(p, a[1], len)?; }
                Ok(a[0])
            } else {
                if a[1] != 0 { put32(p, a[1], 0)?; }
                Ok(empty_hstring_ptr(p)?)
            }
        }
        "WindowsGetStringLen" => {
            if a[0] == 0 { return Ok(0); }
            Ok(with(p, |s| s.hstrings.get(&a[0]).copied().unwrap_or(0)) as u64)
        }
        "RoGetActivationFactory" => {
            if a[1] == 0 || a[2] == 0 { return Ok(E_POINTER as u64); }
            put64(p, a[2], 0)?;
            let tid = sched::current_tid();
            if !with(p, |s| s.com_init.contains_key(&tid)) { return Ok(CO_E_NOTINITIALIZED as u64); }
            Ok(REGDB_E_CLASSNOTREG as u64)
        }
        "RoActivateInstance" => {
            if a[1] == 0 { return Ok(E_POINTER as u64); }
            put64(p, a[1], 0)?;
            let tid = sched::current_tid();
            if !with(p, |s| s.com_init.contains_key(&tid)) { return Ok(CO_E_NOTINITIALIZED as u64); }
            Ok(REGDB_E_CLASSNOTREG as u64)
        }
        // ---- NT Native APIs (ntdll.dll) ---------------------------------------------------------------
        "NtClose" => Ok(if close_handle_raw(p, a[0]) { STATUS_SUCCESS } else { STATUS_INVALID_HANDLE } as u64),
        "NtTerminateProcess" => {
            if a[0] == u64::MAX || a[0] == 0 { exit(p.clone(), (a[1] & 0xffff_ffff) as i64) }
            else { Ok(STATUS_ACCESS_DENIED as u64) }
        }
        "NtCreateThreadEx" => {
            if a[0] == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            if a[3] != u64::MAX { return Ok(STATUS_INVALID_HANDLE as u64); }
            let start = arg(p, f, 4)?;
            let param = arg(p, f, 5)?;
            let create_flags = arg(p, f, 6)? as u32;
            let stack_commit = arg(p, f, 8)?;
            let stack_reserve = arg(p, f, 9)?;
            if create_flags & !(0x1 | 0x2 | 0x4) != 0 { return Ok(STATUS_NOT_IMPLEMENTED as u64); }
            let req_stack = if stack_commit > 0 { stack_commit } else { stack_reserve };
            match create_win_thread_start(p, req_stack, start, param, 0, a[0],create_flags&1!=0)? {
                Ok(_) => Ok(STATUS_SUCCESS as u64),
                Err(werr) => Ok(win32_to_ntstatus(werr) as u64),
            }
        }
        "NtAllocateVirtualMemory" => {
            if a[0] != u64::MAX { return Ok(STATUS_INVALID_HANDLE as u64); }
            if a[1] == 0 || a[3] == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let base = get64(p, a[1])?;
            let raw_size = get64(p, a[3])?;
            let alloc_type = arg(p, f, 4)? as u32;
            let protect = arg(p, f, 5)? as u32;
            match vm_alloc(p, base, raw_size, alloc_type, protect, true) {
                Ok((at, len)) => { put64(p, a[1], at)?; put64(p, a[3], len)?; Ok(STATUS_SUCCESS as u64) }
                Err((ERROR_ALREADY_EXISTS, _)) => Ok(STATUS_CONFLICTING_ADDRESSES as u64),
                Err((werr, _)) => Ok(win32_to_ntstatus(werr) as u64),
            }
        }
        // Ported/adapted from ReactOS 0.4.14 (ntoskrnl/mm/ARM3/virtual.c, GPL-2.0-or-later)
        "NtLockVirtualMemory" | "NtUnlockVirtualMemory" => {
            if a[0] != u64::MAX { return Ok(STATUS_INVALID_HANDLE as u64); }
            if a[1] == 0 || a[2] == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let map_type = a[3] as u32;
            if map_type != 1 && map_type != 2 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let base = get64(p, a[1])?;
            let raw_size = get64(p, a[2])?;
            if raw_size == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            if map_type != 1 { return Ok(0xc00000bb); }
            let result=p.space.lock().lock_range(base,raw_size,name=="NtLockVirtualMemory",true);
            match result {
                Ok((start,len)) => {
                    put64(p,a[1],start)?;
                    put64(p,a[2],len)?;
                    Ok(0)
                }
                Err(-37)=>Ok(0xc000002a),
                Err(_)=>Ok(STATUS_INVALID_PARAMETER as u64),
            }
        }
        "NtFreeVirtualMemory" => {
            if a[0] != u64::MAX { return Ok(STATUS_INVALID_HANDLE as u64); }
            if a[1] == 0 || a[2] == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let base = get64(p, a[1])?;
            let size = get64(p, a[2])?;
            match vm_free(p, base, size, a[3] as u32) {
                Ok(len) => { put64(p, a[2], len)?; Ok(STATUS_SUCCESS as u64) }
                Err((werr, _)) => Ok(win32_to_ntstatus(werr) as u64),
            }
        }
        // Ported/adapted from ReactOS 0.4.14 (ntoskrnl/io/iomgr/iofunc.c, GPL-2.0-or-later)
        "NtQueryVolumeInformationFile" => {
            if a[0] == 0 { return Ok(STATUS_INVALID_HANDLE as u64); }
            let iosb = a[1];
            let buf = a[2];
            let len = a[3] as usize;
            let fs_class = arg(p, f, 4)? as u32;
            if iosb == 0 || buf == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let written: usize = match fs_class {
                1 => {
                    // FileFsVolumeInformation (18 + 8 = 26 bytes for "HKOS")
                    if len < 18 { return Ok(0xC000_0004u32 as u64); }
                    let mut b = vec![0u8; len.min(26)];
                    b[8..12].copy_from_slice(&0x484B_4F53u32.to_le_bytes());
                    let label = [b'H' as u16, b'K' as u16, b'O' as u16, b'S' as u16];
                    let avail = len.saturating_sub(18).min(8) & !1;
                    b[12..16].copy_from_slice(&(avail as u32).to_le_bytes());
                    for (i, ch) in label.iter().take(avail / 2).enumerate() {
                        b[18 + i * 2..20 + i * 2].copy_from_slice(&ch.to_le_bytes());
                    }
                    copy_out(p, buf, &b)?;
                    b.len()
                }
                3 => {
                    // FileFsSizeInformation (24 bytes)
                    if len < 24 { return Ok(0xC000_0004u32 as u64); }
                    let mut b = [0u8; 24];
                    b[0..8].copy_from_slice(&(1024i64 * 1024).to_le_bytes());
                    b[8..16].copy_from_slice(&(512i64 * 1024).to_le_bytes());
                    b[16..20].copy_from_slice(&8u32.to_le_bytes());
                    b[20..24].copy_from_slice(&512u32.to_le_bytes());
                    copy_out(p, buf, &b)?;
                    24
                }
                4 => {
                    // FileFsDeviceInformation (8 bytes)
                    if len < 8 { return Ok(0xC000_0004u32 as u64); }
                    let mut b = [0u8; 8];
                    b[0..4].copy_from_slice(&7u32.to_le_bytes());    // FILE_DEVICE_DISK
                    b[4..8].copy_from_slice(&0x20u32.to_le_bytes()); // FILE_DEVICE_IS_MOUNTED
                    copy_out(p, buf, &b)?;
                    8
                }
                5 => {
                    // FileFsAttributeInformation (12 + 8 = 20 bytes for "NTFS")
                    if len < 12 { return Ok(0xC000_0004u32 as u64); }
                    let mut b = vec![0u8; len.min(20)];
                    b[0..4].copy_from_slice(&0x0000_000Fu32.to_le_bytes());
                    b[4..8].copy_from_slice(&255i32.to_le_bytes());
                    let fs_name = [b'N' as u16, b'T' as u16, b'F' as u16, b'S' as u16];
                    let avail = len.saturating_sub(12).min(8) & !1;
                    b[8..12].copy_from_slice(&(avail as u32).to_le_bytes());
                    for (i, ch) in fs_name.iter().take(avail / 2).enumerate() {
                        b[12 + i * 2..14 + i * 2].copy_from_slice(&ch.to_le_bytes());
                    }
                    copy_out(p, buf, &b)?;
                    b.len()
                }
                7 => {
                    // FileFsFullSizeInformation (32 bytes)
                    if len < 32 { return Ok(0xC000_0004u32 as u64); }
                    let mut b = [0u8; 32];
                    b[0..8].copy_from_slice(&(1024i64 * 1024).to_le_bytes());
                    b[8..16].copy_from_slice(&(512i64 * 1024).to_le_bytes());
                    b[16..24].copy_from_slice(&(512i64 * 1024).to_le_bytes());
                    b[24..28].copy_from_slice(&8u32.to_le_bytes());
                    b[28..32].copy_from_slice(&512u32.to_le_bytes());
                    copy_out(p, buf, &b)?;
                    32
                }
                _ => return Ok(0xC000_0003u32 as u64),
            };
            put64(p, iosb, 0)?;
            put64(p, iosb + 8, written as u64)?;
            Ok(STATUS_SUCCESS as u64)
        }
        // Ported/adapted from ReactOS 0.4.14 (ntoskrnl/ex/time.c, GPL-2.0-or-later)
        "NtQueryTimerResolution" => {
            if a[0] == 0 || a[1] == 0 || a[2] == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            put32(p, a[0], 156_250)?; // MinimumResolution (15.625ms in 100ns units)
            put32(p, a[1], 5_000)?;   // MaximumResolution (0.5ms)
            put32(p, a[2], 156_250)?; // CurrentResolution
            Ok(STATUS_SUCCESS as u64)
        }
        "NtSetTimerResolution" => {
            if a[2] == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let desired = (a[0] as u32).clamp(5_000, 156_250);
            put32(p, a[2], desired)?;
            Ok(STATUS_SUCCESS as u64)
        }
        // Ported/adapted from ReactOS 0.4.14 (ntoskrnl/ob/oblife.c, GPL-2.0-or-later)
        "NtSetInformationObject" => {
            if a[0] == 0 { return Ok(STATUS_INVALID_HANDLE as u64); }
            if a[2] == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let info_class = a[1] as u32;
            let len = a[3] as usize;
            if info_class == 4 {
                // ObjectHandleFlagInformation (2 bytes)
                if len < 2 { return Ok(0xC000_0004u32 as u64); }
                Ok(0xc00000bbu64)
            } else {
                Ok(0xC000_0003u32 as u64)
            }
        }
        // Ported/adapted from ReactOS 0.4.14 (ntoskrnl/ps/query.c, GPL-2.0-or-later)
        "NtSetInformationProcess" => {
            if a[0] != u64::MAX && a[0] != p.pid {
                return Ok(STATUS_INVALID_HANDLE as u64);
            }
            let info_class = a[1] as u32;
            let buf = a[2];
            let len = a[3] as usize;
            if buf == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            match info_class {
                12 | 18 | 29 | 34 => {
                    if len < 4 { return Ok(0xC000_0004u32 as u64); }
                    Ok(0xc00000bbu64)
                }
                21 => {
                    if len < 8 { return Ok(0xC000_0004u32 as u64); }
                    Ok(0xc00000bbu64)
                }
                _ => Ok(0xC000_0003u32 as u64),
            }
        }
        // Ported/adapted from ReactOS 0.4.14 (ntoskrnl/ps/query.c, GPL-2.0-or-later)
        "NtQueryInformationThread" => {
            if a[0] != u64::MAX && a[0] != crate::sched::current_tid() {
                return Ok(STATUS_INVALID_HANDLE as u64);
            }
            let info_class = a[1] as u32;
            let buf = a[2];
            let len = a[3] as usize;
            let ret_len_ptr = arg(p, f, 4)?;
            match info_class {
                0 => {
                    // ThreadBasicInformation (48 bytes on x64)
                    if len < 48 {
                        if ret_len_ptr != 0 { put32(p, ret_len_ptr, 48)?; }
                        return Ok(0xC000_0004u32 as u64); // STATUS_INFO_LENGTH_MISMATCH
                    }
                    if buf == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
                    let mut b = [0u8; 48];
                    b[0..4].copy_from_slice(&0x0000_0103u32.to_le_bytes()); // STATUS_PENDING
                    b[8..16].copy_from_slice(&0u64.to_le_bytes());
                    b[16..24].copy_from_slice(&p.pid.to_le_bytes());
                    b[24..32].copy_from_slice(&crate::sched::current_tid().to_le_bytes());
                    b[32..40].copy_from_slice(&1u64.to_le_bytes()); // AffinityMask
                    b[40..44].copy_from_slice(&8i32.to_le_bytes()); // Priority
                    b[44..48].copy_from_slice(&8i32.to_le_bytes()); // BasePriority
                    copy_out(p, buf, &b)?;
                    if ret_len_ptr != 0 { put32(p, ret_len_ptr, 48)?; }
                    Ok(STATUS_SUCCESS as u64)
                }
                1 => {
                    // ThreadTimes (32 bytes)
                    if len < 32 {
                        if ret_len_ptr != 0 { put32(p, ret_len_ptr, 32)?; }
                        return Ok(0xC000_0004u32 as u64);
                    }
                    if buf == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
                    copy_out(p, buf, &[0u8; 32])?;
                    if ret_len_ptr != 0 { put32(p, ret_len_ptr, 32)?; }
                    Ok(STATUS_SUCCESS as u64)
                }
                9 => {
                    // ThreadQuerySetWin32StartAddress (8 bytes)
                    if len < 8 {
                        if ret_len_ptr != 0 { put32(p, ret_len_ptr, 8)?; }
                        return Ok(0xC000_0004u32 as u64);
                    }
                    if buf == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
                    put64(p, buf, 0)?;
                    if ret_len_ptr != 0 { put32(p, ret_len_ptr, 8)?; }
                    Ok(STATUS_SUCCESS as u64)
                }
                16 | 18 => {
                    // ThreadIsIoPending / ThreadIdealProcessor (4 bytes)
                    if len < 4 {
                        if ret_len_ptr != 0 { put32(p, ret_len_ptr, 4)?; }
                        return Ok(0xC000_0004u32 as u64);
                    }
                    if buf == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
                    put32(p, buf, 0)?;
                    if ret_len_ptr != 0 { put32(p, ret_len_ptr, 4)?; }
                    Ok(STATUS_SUCCESS as u64)
                }
                _ => Ok(0xC000_0003u32 as u64), // STATUS_INVALID_INFO_CLASS
            }
        }
        "NtSetInformationThread" => {
            if a[0] != u64::MAX && a[0] != crate::sched::current_tid() {
                return Ok(STATUS_INVALID_HANDLE as u64);
            }
            let info_class = a[1] as u32;
            let len = a[3] as usize;
            match info_class {
                2 | 3 | 12 | 18 => {
                    if len < 4 { return Ok(0xC000_0004u32 as u64); }
                    Ok(STATUS_SUCCESS as u64)
                }
                4 => {
                    if len < 8 { return Ok(0xC000_0004u32 as u64); }
                    Ok(STATUS_SUCCESS as u64)
                }
                17 => Ok(STATUS_SUCCESS as u64), // ThreadHideFromDebugger
                _ => Ok(0xC000_0003u32 as u64),
            }
        }
        "NtProtectVirtualMemory" => {
            if a[0] != u64::MAX { return Ok(STATUS_INVALID_HANDLE as u64); }
            let old_out = arg(p, f, 4)?;
            if a[1] == 0 || a[2] == 0 || old_out == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let base = get64(p, a[1])?;
            let raw_size = get64(p, a[2])?;
            match vm_protect(p, base, raw_size, a[3] as u32) {
                Ok((aligned, len, old)) => {
                    put64(p, a[1], aligned)?; put64(p, a[2], len)?; put32(p, old_out, old)?;
                    Ok(STATUS_SUCCESS as u64)
                }
                Err((werr, _)) => Ok(win32_to_ntstatus(werr) as u64),
            }
        }
        "NtCreateFile" => {
            if a[0] == 0 || a[2] == 0 || a[3] == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let share_access = arg(p, f, 6)? as u32 as u64;
            let nt_disp = arg(p, f, 7)? as u32;
            let win32_disp = match nt_disp {
                0 | 5 => 2u64, // FILE_SUPERSEDE / FILE_OVERWRITE_IF -> CREATE_ALWAYS
                1 => 3u64,     // FILE_OPEN -> OPEN_EXISTING
                2 => 1u64,     // FILE_CREATE -> CREATE_NEW
                3 => 4u64,     // FILE_OPEN_IF -> OPEN_ALWAYS
                4 => 5u64,     // FILE_OVERWRITE -> TRUNCATE_EXISTING
                _ => return Ok(STATUS_INVALID_PARAMETER as u64),
            };
            let Some(path) = nt_object_name(p, a[2])? else { return Ok(STATUS_OBJECT_NAME_NOT_FOUND as u64); };
            let h = create_file(p, path, a[1] as u32 as u64, share_access, win32_disp)?;
            if h == INVALID_HANDLE {
                let st = win32_to_ntstatus(sched::win_last_error());
                put64(p, a[3], st as u64)?; put64(p, a[3] + 8, 0)?;
                return Ok(st as u64);
            }
            put64(p, a[0], h)?;
            let info: u64 = match nt_disp {
                2 => 2, // FILE_CREATED
                1 => 1, // FILE_OPENED
                4 | 5 => 3, // FILE_OVERWRITTEN
                _ => if sched::win_last_error() == ERROR_ALREADY_EXISTS { 1 } else { 2 },
            };
            put64(p, a[3], 0)?; put64(p, a[3] + 8, info)?;
            Ok(STATUS_SUCCESS as u64)
        }
        "NtReadFile" => {
            let Some(fd) = h2fd(a[0]) else { return Ok(STATUS_INVALID_HANDLE as u64); };
            let io_status = arg(p, f, 4)?;
            let buf = arg(p, f, 5)?;
            let len = arg(p, f, 6)? as u32;
            let byte_off_ptr = arg(p, f, 7)?;
            if io_status == 0 || (len > 0 && buf == 0) { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let max = (len as usize).min(1 << 20);
            let off_val = if byte_off_ptr != 0 { get64(p, byte_off_ptr)? as i64 } else { -1 };
            let res = if off_val >= 0 { pread_fd(p, fd, off_val as u64, max) } else { crate::linux::read_fd(p, fd, max) };
            match res {
                Ok(d) => {
                    if d.is_empty() && max > 0 {
                        put64(p, io_status, STATUS_END_OF_FILE as u64)?; put64(p, io_status + 8, 0)?;
                        return Ok(STATUS_END_OF_FILE as u64);
                    }
                    copy_out(p, buf, &d)?;
                    put64(p, io_status, 0)?; put64(p, io_status + 8, d.len() as u64)?;
                    if a[1] != 0 { signal_overlapped_event(p, a[1]); }
                    Ok(STATUS_SUCCESS as u64)
                }
                Err(e) => {
                    let st = win32_to_ntstatus(errno_to_win32(e));
                    put64(p, io_status, st as u64)?; put64(p, io_status + 8, 0)?;
                    Ok(st as u64)
                }
            }
        }
        "NtWriteFile" => {
            let Some(fd) = h2fd(a[0]) else { return Ok(STATUS_INVALID_HANDLE as u64); };
            let io_status = arg(p, f, 4)?;
            let buf = arg(p, f, 5)?;
            let len = arg(p, f, 6)? as u32;
            let byte_off_ptr = arg(p, f, 7)?;
            if io_status == 0 || (len > 0 && buf == 0) { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let data = copy_in(p, buf, (len as u64).min(1 << 20))?;
            let off_val = if byte_off_ptr != 0 { get64(p, byte_off_ptr)? as i64 } else { -1 };
            let res = if off_val >= 0 { pwrite_fd(p, fd, off_val as u64, &data) } else { crate::linux::write_fd(p, fd, &data) };
            match res {
                Ok(n) => {
                    put64(p, io_status, 0)?; put64(p, io_status + 8, n)?;
                    if a[1] != 0 { signal_overlapped_event(p, a[1]); }
                    Ok(STATUS_SUCCESS as u64)
                }
                Err(e) => {
                    let st = win32_to_ntstatus(errno_to_win32(e));
                    put64(p, io_status, st as u64)?; put64(p, io_status + 8, 0)?;
                    Ok(st as u64)
                }
            }
        }
        "NtWaitForSingleObject" => {
            let alertable = (a[1] & 0xFF) != 0;
            let ms = if a[2] == 0 {
                u32::MAX
            } else {
                let raw = get64(p, a[2])? as i64;
                nt_timeout_to_ms(raw, now_ms())
            };
            match wait_single_object(p, f, a[0], ms, alertable)? {
                Ok(v) => Ok(v),
                Err(werr) => Ok(win32_to_ntstatus(werr) as u64),
            }
        }
        "NtTestAlert" => {
            if let Some(v) = drain_apcs(p, f)? { return Ok(v); }
            Ok(STATUS_SUCCESS as u64)
        }
        "NtQuerySystemInformation" => {
            let class = a[0] as u32;
            let out_ptr = a[1];
            let out_len = a[2] as u32;
            let ret_len_ptr = a[3];
            let (mask, ncpus) = online_cpu_mask();
            match class {
                0 => { // SystemBasicInformation (64 bytes)
                    let need = 64u32;
                    if ret_len_ptr != 0 { put32(p, ret_len_ptr, need)?; }
                    if out_len < need { return Ok(STATUS_INFO_LENGTH_MISMATCH as u64); }
                    if out_ptr == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
                    let pages = (crate::mm::frame::stats().total as u32).max(1024);
                    let mut b = [0u8; 64];
                    b[0x04..0x08].copy_from_slice(&156250u32.to_le_bytes());
                    b[0x08..0x0C].copy_from_slice(&4096u32.to_le_bytes());
                    b[0x0C..0x10].copy_from_slice(&pages.to_le_bytes());
                    b[0x10..0x14].copy_from_slice(&1u32.to_le_bytes());
                    b[0x14..0x18].copy_from_slice(&pages.to_le_bytes());
                    b[0x18..0x1C].copy_from_slice(&65536u32.to_le_bytes());
                    b[0x20..0x28].copy_from_slice(&0x10000u64.to_le_bytes());
                    b[0x28..0x30].copy_from_slice(&(vmm::USER_STACK_TOP - 1).to_le_bytes());
                    b[0x30..0x38].copy_from_slice(&mask.to_le_bytes());
                    b[0x38] = ncpus.min(255) as u8;
                    copy_out(p, out_ptr, &b)?;
                    Ok(STATUS_SUCCESS as u64)
                }
                1 => { // SystemProcessorInformation (12 bytes)
                    let need = 12u32;
                    if ret_len_ptr != 0 { put32(p, ret_len_ptr, need)?; }
                    if out_len < need { return Ok(STATUS_INFO_LENGTH_MISMATCH as u64); }
                    if out_ptr == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
                    let mut b = [0u8; 12];
                    b[0..2].copy_from_slice(&9u16.to_le_bytes()); // PROCESSOR_ARCHITECTURE_AMD64
                    b[2..4].copy_from_slice(&6u16.to_le_bytes());
                    b[6..8].copy_from_slice(&(ncpus.min(u16::MAX as u32) as u16).to_le_bytes());
                    copy_out(p, out_ptr, &b)?;
                    Ok(STATUS_SUCCESS as u64)
                }
                3 => { // SystemTimeOfDayInformation (48 bytes)
                    let need = 48u32;
                    if ret_len_ptr != 0 { put32(p, ret_len_ptr, need)?; }
                    if out_len < need { return Ok(STATUS_INFO_LENGTH_MISMATCH as u64); }
                    if out_ptr == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
                    let cur_ms = now_ms();
                    let boot_ms = cur_ms.saturating_sub(crate::time::uptime_ms());
                    let cur_ft = (cur_ms + 11_644_473_600_000) * 10_000;
                    let boot_ft = (boot_ms + 11_644_473_600_000) * 10_000;
                    let mut b = [0u8; 48];
                    b[0x00..0x08].copy_from_slice(&boot_ft.to_le_bytes());
                    b[0x08..0x10].copy_from_slice(&cur_ft.to_le_bytes());
                    copy_out(p, out_ptr, &b)?;
                    Ok(STATUS_SUCCESS as u64)
                }
        _ => Ok(STATUS_NOT_IMPLEMENTED as u64),
            }
        }
        "NtQueryInformationProcess" => {
            if a[0] != u64::MAX { return Ok(STATUS_INVALID_HANDLE as u64); }
            let class = a[1] as u32;
            let out_ptr = a[2];
            let out_len = a[3] as u32;
            let ret_len_ptr = arg(p, f, 4)?;
            match class {
                0 => { // ProcessBasicInformation (48 bytes)
                    let need = 48u32;
                    if ret_len_ptr != 0 { put32(p, ret_len_ptr, need)?; }
                    if out_len < need { return Ok(STATUS_INFO_LENGTH_MISMATCH as u64); }
                    if out_ptr == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
                    let peb = with(p, |s| s.teb + 4096);
                    let (mask, _) = online_cpu_mask();
                    let mut b = [0u8; 48];
                    b[0x00..0x04].copy_from_slice(&259u32.to_le_bytes()); // STILL_ACTIVE
                    b[0x08..0x10].copy_from_slice(&peb.to_le_bytes());
                    b[0x10..0x18].copy_from_slice(&mask.to_le_bytes());
                    b[0x18..0x1C].copy_from_slice(&8i32.to_le_bytes());
                    b[0x20..0x28].copy_from_slice(&(p.pid as u64).to_le_bytes());
                    b[0x28..0x30].copy_from_slice(&(p.ppid as u64).to_le_bytes());
                    copy_out(p, out_ptr, &b)?;
                    Ok(STATUS_SUCCESS as u64)
                }
                26 => { // ProcessWow64Information (8 bytes = 0 for native x64)
                    let need = 8u32;
                    if ret_len_ptr != 0 { put32(p, ret_len_ptr, need)?; }
                    if out_len < need { return Ok(STATUS_INFO_LENGTH_MISMATCH as u64); }
                    if out_ptr == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
                    put64(p, out_ptr, 0)?;
                    Ok(STATUS_SUCCESS as u64)
                }
                27 => { // ProcessImageFileName (UNICODE_STRING + UTF-16 path)
                    let mpath = with(p, |s| s.module_path.clone());
                    let mut utf16: Vec<u8> = mpath.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
                    let str_bytes = utf16.len();
                    utf16.extend_from_slice(&[0, 0]);
                    let need = (16 + utf16.len()) as u32;
                    if ret_len_ptr != 0 { put32(p, ret_len_ptr, need)?; }
                    if out_len < need { return Ok(STATUS_INFO_LENGTH_MISMATCH as u64); }
                    if out_ptr == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
                    let mut hdr = [0u8; 16];
                    hdr[0..2].copy_from_slice(&(str_bytes.min(u16::MAX as usize) as u16).to_le_bytes());
                    hdr[2..4].copy_from_slice(&(utf16.len().min(u16::MAX as usize) as u16).to_le_bytes());
                    hdr[8..16].copy_from_slice(&(out_ptr + 16).to_le_bytes());
                    copy_out(p, out_ptr, &hdr)?;
                    copy_out(p, out_ptr + 16, &utf16)?;
                    Ok(STATUS_SUCCESS as u64)
                }
                _ => Ok(STATUS_NOT_IMPLEMENTED as u64),
            }
        }
        // Ported/adapted from ReactOS 0.4.14 (ntoskrnl/mm/section.c, GPL-2.0-or-later)
        "NtOpenSection" => {
            if a[0] == 0 || a[2] == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let Some(name) = nt_object_name(p, a[2])? else { return Ok(0xC000_0034); };
            let insensitive = get32(p, a[2] + 24)? & 0x40 != 0;
            // Allocate an independent handle. Closing the new one must not close the creator's.
            let opened = with(p, |s| {
                let section = s.sections.values().chain(s.section_views.values()).find(|sec| sec.name.as_ref().is_some_and(|n|
                    if insensitive { n.eq_ignore_ascii_case(&name) } else { n == &name }
                )).cloned().ok_or(0xC000_0034u64)?;
                let h = s.next_section;
                s.next_section = h.checked_add(4).filter(|v| *v < 0xD000_0000).ok_or(0xC000_009Au64)?;
                s.sections.insert(h,section);
                Ok::<u64,u64>(h)
            });
            let handle = match opened { Ok(h) => h, Err(status) => return Ok(status) };
            if let Err(e) = put64(p,a[0],handle) {
                with(p, |s| { s.sections.remove(&handle); });
                return Err(e);
            }
            Ok(STATUS_SUCCESS as u64)
        }
        "NtCreateSection" => {
            if a[0] == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let protect = arg(p, f, 4)? as u32;
            let alloc_attrs = arg(p, f, 5)? as u32;
            let file_handle = arg(p, f, 6)?;
            if vm_prot_from_win32(protect).is_err() { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let sec_name = if a[2] != 0 { nt_object_name(p, a[2])? } else { None };
            let file = if file_handle != 0 && file_handle != u64::MAX {
                let Some(fobj) = file_of(p, file_handle) else { return Ok(STATUS_INVALID_HANDLE as u64); };
                Some(fobj)
            } else {
                None
            };
            let req_size = if a[3] != 0 { get64(p, a[3])? } else { 0 };
            let raw_size = if req_size > 0 {
                req_size
            } else if let Some(ref fobj) = file {
                fobj.node.size() as u64
            } else {
                return Ok(STATUS_INVALID_PARAMETER as u64);
            };
            let Some(size) = raw_size.max(1).checked_add(4095).map(|v| v & !4095) else {
                return Ok(STATUS_INVALID_PARAMETER as u64);
            };
            if size > 1 << 34 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let h = with(p, |s| {
                let h = s.next_section;
                s.next_section = h.checked_add(4).filter(|v| *v < 0xD000_0000)?;
                s.sections.insert(h, SectionObject { read_only_handle:false, backing: Arc::new(vmm::SectionBacking::new()), size, protect, alloc_attrs, file, name: sec_name });
                Some(h)
            });
            match h {
                Some(h) => { put64(p, a[0], h)?; Ok(STATUS_SUCCESS as u64) }
                None => Ok(STATUS_NO_MEMORY as u64),
            }
        }
        "NtMapViewOfSection" => {
            if a[1] != u64::MAX { return Ok(STATUS_INVALID_HANDLE as u64); }
            let view_size_ptr = arg(p, f, 6)?;
            if a[2] == 0 || view_size_ptr == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let Some(sec) = with(p, |s| s.sections.get(&a[0]).cloned()) else {
                return Ok(STATUS_INVALID_HANDLE as u64);
            };
            let Ok(req_base) = get64(p, a[2]) else {return Ok(0xc0000005)};
            let sec_off_ptr = arg(p, f, 5)?;
            let offset = if sec_off_ptr != 0 { get64(p, sec_off_ptr)? } else { 0 };
            if offset & 0xfff != 0 || offset >= sec.size { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let Ok(req_view) = get64(p, view_size_ptr) else {return Ok(0xc0000005)};
            if a[2].abs_diff(view_size_ptr)<8 {return Ok(STATUS_INVALID_PARAMETER as u64)}
            // Probe both in/out arguments before reserving address space.
            if put64(p,a[2],req_base).is_err() || put64(p,view_size_ptr,req_view).is_err() {
                return Ok(0xc0000005);
            }
            let max_avail = sec.size - offset;
            let raw_view = if req_view == 0 { max_avail } else { req_view };
            let Some(view_len) = raw_view.checked_add(4095).map(|v| v & !4095) else {
                return Ok(STATUS_INVALID_PARAMETER as u64);
            };
            if view_len == 0 || raw_view > max_avail { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let protect = arg(p, f, 9)? as u32;
            let target_prot = if protect != 0 { protect } else { sec.protect };
            if vm_prot_from_win32(target_prot).is_err() { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let allocation=if sec.alloc_attrs==0x0400_0000 && sec.file.is_none() {0x2000} else {0x3000};
            let (at, len) = match vm_alloc(p, req_base, view_len, allocation, 4, true) {
                Ok(v) => v,
                Err((ERROR_ALREADY_EXISTS, _)) => return Ok(STATUS_CONFLICTING_ADDRESSES as u64),
                Err((werr, _)) => return Ok(win32_to_ntstatus(werr) as u64),
            };
            if let Err(err)=populate_section(p,&sec,at,offset,raw_view,len,target_prot) {
                let _=vm_free(p,at,0,0x8000);
                return Ok(win32_to_ntstatus(err) as u64);
            }
            let mut view=sec;
            if view.protect==0x40 {
                view.read_only_handle=target_prot!=4;
                view.protect=target_prot;
            }
            with(p, |s| { s.section_views.insert(at, view); });
            if put64(p,a[2],at).is_err() || put64(p,view_size_ptr,len).is_err() {
                let _=vm_discard(p,at,0,0x8000);
                let _=put64(p,a[2],req_base);
                return Ok(0xc0000005);
            }
            if sec_off_ptr != 0 { put64(p, sec_off_ptr, offset)?; }
            Ok(STATUS_SUCCESS as u64)
        }
        "NtUnmapViewOfSection" => {
            if a[0] != u64::MAX { return Ok(STATUS_INVALID_HANDLE as u64); }
            let Some(base) = with(p, |s| {
                let (&b,&len) = s.virt.range(..=a[1]).next_back()?;
                (a[1]-b < len && s.section_views.contains_key(&b)).then_some(b)
            }) else { return Ok(0xC000_0019u32 as u64); };
            match vm_discard(p, base, 0, 0x8000) {
                Ok(_) => Ok(STATUS_SUCCESS as u64),
                Err((werr, _)) => Ok(win32_to_ntstatus(werr) as u64),
            }
        }
        "NtQueryVirtualMemory" => {
            if a[0] != u64::MAX { return Ok(STATUS_INVALID_HANDLE as u64); }
            let class = a[2] as u32;
            let out_ptr = a[3];
            let out_len = arg(p, f, 4)?;
            let ret_len_ptr = arg(p, f, 5)?;
            match class {
                0 => { // MemoryBasicInformation
                    let need = 48u64;
                    if ret_len_ptr != 0 { put64(p, ret_len_ptr, need)?; }
                    if out_len < need { return Ok(STATUS_INFO_LENGTH_MISMATCH as u64); }
                    let page = a[1] & !0xfff;
                    if out_ptr == 0 || !crate::mm::is_user_range(page, 4096) {
                        return Ok(STATUS_INVALID_PARAMETER as u64);
                    }
                    let b = query_virtual_memory_basic(p, a[1]);
                    copy_out(p, out_ptr, &b)?;
                    Ok(STATUS_SUCCESS as u64)
                }
                _ => Ok(STATUS_NOT_IMPLEMENTED as u64),
            }
        }
        "NtDelayExecution" => {
            if a[1] == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let alertable = (a[0] & 0xFF) != 0;
            let raw = get64(p, a[1])? as i64;
            let ms = nt_timeout_to_ms(raw, now_ms());
            if alertable {
                if let Some(v) = drain_apcs(p, f)? { return Ok(v); }
                let deadline = crate::time::uptime_ms().saturating_add(ms as u64);
                while crate::time::uptime_ms() < deadline {
                    let rem = deadline.saturating_sub(crate::time::uptime_ms());
                    sched::sleep_ms(rem.min(10));
                    if let Some(v) = drain_apcs(p, f)? { return Ok(v); }
                }
            } else if ms > 0 {
                sched::sleep_ms(ms as u64);
            }
            Ok(STATUS_SUCCESS as u64)
        }
        "NtQueryPerformanceCounter" => {
            if a[0] == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            put64(p, a[0], crate::time::uptime_ns())?;
            if a[1] != 0 { put64(p, a[1], 1_000_000_000)?; }
            Ok(STATUS_SUCCESS as u64)
        }
        "NtYieldExecution" => {
            let _ = sched::schedule_switch();
            Ok(STATUS_SUCCESS as u64)
        }
        "NtFlushBuffersFile" => {
            if a[1] == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let st = match flush_file_handle(p, a[0]) {
                Ok(()) => STATUS_SUCCESS,
                Err(werr) => win32_to_ntstatus(werr),
            };
            put64(p, a[1], st as u64)?;
            put64(p, a[1] + 8, 0)?;
            Ok(st as u64)
        }
        "NtSetInformationFile" => {
            if a[1] == 0 || a[2] == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let len = a[3] as u32 as usize;
            let class = arg(p, f, 4)? as u32;
            let Some(file) = file_of(p, a[0]) else { return Ok(STATUS_INVALID_HANDLE as u64); };
            let st = match class {
                4 => { // FileBasicInformation (40 bytes)
                    if len < 40 { STATUS_INFO_LENGTH_MISMATCH } else { STATUS_SUCCESS }
                }
                13 => { // FileDispositionInformation (1 byte DeleteFile)
                    if len < 1 {
                        STATUS_INFO_LENGTH_MISMATCH
                    } else {
                        let del = copy_in(p, a[2], 1)?[0] != 0;
                        if del && !file.path.is_empty() {
                            let _ = crate::fs::remove_typed_as(&file.path, p.uid, p.gid, file.node.is_dir());
                        }
                        STATUS_SUCCESS
                    }
                }
                14 => { // FilePositionInformation (8 bytes)
                    if len < 8 {
                        STATUS_INFO_LENGTH_MISMATCH
                    } else {
                        let pos = get64(p, a[2])? as usize;
                        *file.pos.lock() = pos;
                        STATUS_SUCCESS
                    }
                }
                19 => { // FileEndOfFileInformation (8 bytes)
                    if len < 8 {
                        STATUS_INFO_LENGTH_MISMATCH
                    } else {
                        let new_len = get64(p, a[2])?;
                        if new_len > 1 << 34 {
                            STATUS_INVALID_PARAMETER
                        } else if file.set_len(new_len as usize).is_ok() {
                            STATUS_SUCCESS
                        } else {
                            STATUS_ACCESS_DENIED
                        }
                    }
                }
                _ => STATUS_NOT_IMPLEMENTED,
            };
            put64(p, a[1], st as u64)?;
            put64(p, a[1] + 8, 0)?;
            Ok(st as u64)
        }
        "NtQueryInformationFile" => {
            if a[1] == 0 || a[2] == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            let len = a[3] as u32 as usize;
            let class = arg(p, f, 4)? as u32;
            let Some(file) = file_of(p, a[0]) else { return Ok(STATUS_INVALID_HANDLE as u64); };
            let (st, info_len): (u32, usize) = match class {
                4 => { // FileBasicInformation (40 bytes)
                    if len < 40 {
                        (STATUS_INFO_LENGTH_MISMATCH, 0)
                    } else {
                        let mut b = [0u8; 40];
                        let ft = unix_to_filetime(now_ms() / 1000);
                        b[0..8].copy_from_slice(&ft.to_le_bytes());
                        b[8..16].copy_from_slice(&ft.to_le_bytes());
                        b[16..24].copy_from_slice(&ft.to_le_bytes());
                        b[24..32].copy_from_slice(&ft.to_le_bytes());
                        let attrs = file_attrs(&file.path, &file.node);
                        b[32..36].copy_from_slice(&attrs.to_le_bytes());
                        copy_out(p, a[2], &b)?;
                        (STATUS_SUCCESS, 40)
                    }
                }
                5 => { // FileStandardInformation (24 bytes)
                    if len < 24 {
                        (STATUS_INFO_LENGTH_MISMATCH, 0)
                    } else {
                        let sz = file.node.size() as u64;
                        let alloc = (sz + 4095) & !4095;
                        let mut b = [0u8; 24];
                        b[0..8].copy_from_slice(&alloc.to_le_bytes());
                        b[8..16].copy_from_slice(&sz.to_le_bytes());
                        b[16..20].copy_from_slice(&1u32.to_le_bytes());
                        b[21] = if file.node.is_dir() { 1 } else { 0 };
                        copy_out(p, a[2], &b)?;
                        (STATUS_SUCCESS, 24)
                    }
                }
                14 => { // FilePositionInformation (8 bytes)
                    if len < 8 {
                        (STATUS_INFO_LENGTH_MISMATCH, 0)
                    } else {
                        let pos = *file.pos.lock() as u64;
                        put64(p, a[2], pos)?;
                        (STATUS_SUCCESS, 8)
                    }
                }
                34 => { // FileNetworkOpenInformation (56 bytes)
                    if len < 56 {
                        (STATUS_INFO_LENGTH_MISMATCH, 0)
                    } else {
                        let sz = file.node.size() as u64;
                        let alloc = (sz + 4095) & !4095;
                        let ft = unix_to_filetime(now_ms() / 1000);
                        let attrs = file_attrs(&file.path, &file.node);
                        let mut b = [0u8; 56];
                        b[0..8].copy_from_slice(&ft.to_le_bytes());
                        b[8..16].copy_from_slice(&ft.to_le_bytes());
                        b[16..24].copy_from_slice(&ft.to_le_bytes());
                        b[24..32].copy_from_slice(&ft.to_le_bytes());
                        b[32..40].copy_from_slice(&alloc.to_le_bytes());
                        b[40..48].copy_from_slice(&sz.to_le_bytes());
                        b[48..52].copy_from_slice(&attrs.to_le_bytes());
                        copy_out(p, a[2], &b)?;
                        (STATUS_SUCCESS, 56)
                    }
                }
                _ => (STATUS_NOT_IMPLEMENTED, 0),
            };
            put64(p, a[1], st as u64)?;
            put64(p, a[1] + 8, info_len as u64)?;
            Ok(st as u64)
        }
        "NtDuplicateObject" => {
            if a[0] != u64::MAX || a[2] != u64::MAX { return Ok(STATUS_ACCESS_DENIED as u64); }
            let options = arg(p, f, 6)? as u32;
            if a[3] == 0 && (options & 1 == 0) { return Ok(STATUS_INVALID_PARAMETER as u64); }
            if a[3] != 0 {
                let new_h = match duplicate_handle_raw(p, a[1]) {
                    Ok(h) => h,
                    Err(werr) => return Ok(win32_to_ntstatus(werr) as u64),
                };
                if let Err(e) = put64(p, a[3], new_h) {
                    let _ = close_handle_raw(p, new_h);
                    return Err(e);
                }
            }
            if options & 1 != 0 { let _ = close_handle_raw(p, a[1]); }
            Ok(STATUS_SUCCESS as u64)
        }
        "NtQueryObject" => {
            let class = a[1] as u32;
            let out_ptr = a[2];
            let out_len = a[3] as u32;
            let ret_len_ptr = arg(p, f, 4)?;
            let type_name = nt_object_type_name(p, a[0]);
            let Some(tname) = type_name else { return Ok(STATUS_INVALID_HANDLE as u64); };
            match class {
                0 => { // ObjectBasicInformation (56 bytes)
                    let need = 56u32;
                    if ret_len_ptr != 0 { put32(p, ret_len_ptr, need)?; }
                    if out_len < need { return Ok(STATUS_INFO_LENGTH_MISMATCH as u64); }
                    if out_ptr == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
                    let mut b = [0u8; 56];
                    b[4..8].copy_from_slice(&0x001F_0003u32.to_le_bytes()); // GrantedAccess
                    b[8..12].copy_from_slice(&1u32.to_le_bytes()); // HandleCount
                    b[12..16].copy_from_slice(&2u32.to_le_bytes()); // PointerCount
                    copy_out(p, out_ptr, &b)?;
                    Ok(STATUS_SUCCESS as u64)
                }
                2 => { // ObjectTypeInformation (PUBLIC_OBJECT_TYPE_INFORMATION = 104-byte header + UTF-16 TypeName)
                    let mut utf16: Vec<u8> = tname.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
                    let str_bytes = utf16.len();
                    utf16.extend_from_slice(&[0, 0]);
                    let need = (104 + utf16.len()) as u32;
                    if ret_len_ptr != 0 { put32(p, ret_len_ptr, need)?; }
                    if out_len < need { return Ok(STATUS_INFO_LENGTH_MISMATCH as u64); }
                    if out_ptr == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
                    let mut b = [0u8; 104];
                    b[0..2].copy_from_slice(&(str_bytes as u16).to_le_bytes());
                    b[2..4].copy_from_slice(&(utf16.len() as u16).to_le_bytes());
                    b[8..16].copy_from_slice(&(out_ptr + 104).to_le_bytes());
                    copy_out(p, out_ptr, &b)?;
                    copy_out(p, out_ptr + 104, &utf16)?;
                    Ok(STATUS_SUCCESS as u64)
                }
                _ => Ok(STATUS_NOT_IMPLEMENTED as u64),
            }
        }
        "RtlUnwind" | "RtlUnwindEx" => {
            let ctx_ptr = if name == "RtlUnwindEx" {
                let ptr = arg(p,f,4)?;
                if ptr == 0 { return Err(crate::syscall::EFAULT); }
                ptr
            } else { 0 };
            rtl_unwind_ex(p, f, a[0], a[1], a[3], ctx_ptr)
        }
        "GetLongPathNameW" | "GetLongPathNameA" => {
            let src = cstr(p, a[0], w)?;
            let hp = win_path(p, &src);
            if crate::fs::lookup(&hp).is_err() { return fail(p, ERROR_FILE_NOT_FOUND, 0); }
            let out = to_win(&hp);
            match put_str(p, a[1], a[2] as u32 as u64, &out, w)? { Ok(n) => Ok(n), Err(need) => Ok(need) }
        }
        "SearchPathW" | "SearchPathA" => {
            let fname = cstr(p, a[1], w)?;
            let ext = if a[2] != 0 { cstr(p, a[2], w)? } else { String::new() };
            let candidate = if !ext.is_empty() && !fname.contains('.') { format!("{}{}", fname, ext) } else { fname };
            let dirs: Vec<String> = if a[0] != 0 {
                cstr(p, a[0], w)?.split(';').map(String::from).collect()
            } else {
                let mut v = vec![to_win(&with(p, |s| s.cwd.clone()))];
                if let Some(pv) = env_get(p, "PATH") { v.extend(pv.split(';').map(String::from)); }
                v
            };
            let mut found = None;
            for d in dirs {
                if d.is_empty() { continue; }
                let joined = format!("{}\\{}", d.trim_end_matches(['\\', '/']), candidate);
                let hp = win_path(p, &joined);
                if crate::fs::lookup(&hp).is_ok() { found = Some(to_win(&hp)); break; }
            }
            let Some(res) = found else { return fail(p, ERROR_FILE_NOT_FOUND, 0); };
            let (cap, buf, part_out) = (a[3] as u32 as u64, arg(p, f, 4)?, arg(p, f, 5)?);
            match put_str(p, buf, cap, &res, w)? {
                Ok(n) => {
                    if part_out != 0 {
                        let off = res.rfind('\\').map(|i| i + 1).unwrap_or(0) as u64;
                        let step = if w { 2 } else { 1 };
                        put64(p, part_out, buf + off * step)?;
                    }
                    Ok(n)
                }
                Err(need) => Ok(need),
            }
        }
        // ---- Job Objects (Wave 12) ----
        "CreateJobObjectA" | "CreateJobObjectW" => {
            let jname = if a[1] != 0 {
                let s = cstr(p, a[1], w)?;
                if s.is_empty() { None } else { Some(s) }
            } else {
                None
            };
            let res = with(p, |s| -> Result<(u64, bool), u32> {
                if let Some(ref nm) = jname {
                    if let Some(existing) = s.job_names.get(nm).cloned() {
                        let h = s.next_job;
                        s.next_job = h.checked_add(4).filter(|v| *v < 0x9000_0000).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
                        s.jobs.insert(h, existing);
                        return Ok((h, true));
                    }
                }
                let h = s.next_job;
                s.next_job = h.checked_add(4).filter(|v| *v < 0x9000_0000).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
                let mut job = JobObject::default();
                job.name = jname.clone();
                let arc = Arc::new(crate::sync::SpinLock::new(job));
                s.jobs.insert(h, arc.clone());
                if let Some(nm) = jname { s.job_names.insert(nm, arc); }
                Ok((h, false))
            });
            match res {
                Ok((h, existed)) => {
                    sched::set_win_last_error(if existed { ERROR_ALREADY_EXISTS } else { 0 });
                    Ok(h)
                }
                Err(e) => fail(p, e, 0),
            }
        }
        "OpenJobObjectA" | "OpenJobObjectW" => {
            if a[2] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let jname = cstr(p, a[2], w)?;
            if jname.is_empty() { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let res = with(p, |s| -> Result<u64, u32> {
                let job = s.job_names.get(&jname).cloned().ok_or(ERROR_FILE_NOT_FOUND)?;
                let h = s.next_job;
                s.next_job = h.checked_add(4).filter(|v| *v < 0x9000_0000).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
                s.jobs.insert(h, job);
                Ok(h)
            });
            match res {
                Ok(h) => ok_clear(p, h),
                Err(e) => fail(p, e, 0),
            }
        }
        "AssignProcessToJobObject" => {
            if a[1] != u64::MAX { return fail(p, ERROR_INVALID_HANDLE, 0); }
            let Some(job) = with(p, |s| s.jobs.get(&a[0]).cloned()) else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            let mut job = job.lock();
            match job_assign_process(&mut job, p.pid) {
                Ok(()) => ok_clear(p, 1),
                Err(e) => fail(p, e, 0),
            }
        }
        "QueryInformationJobObject" => {
            let job = with(p, |s| {
                if a[0] == 0 {
                    s.jobs.values().find(|j| j.lock().processes.contains(&p.pid)).cloned()
                } else {
                    s.jobs.get(&a[0]).cloned()
                }
            });
            let Some(job) = job else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            let buf_len = a[3] as u32 as usize;
            if a[2] == 0 && buf_len > 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let ret_len_ptr = arg(p, f, 4)?;
            let res = {
                let job = job.lock();
                job_query_info(&job, a[1] as u32, buf_len)
            };
            match res {
                Ok(bytes) => {
                    if a[2] != 0 && !bytes.is_empty() { copy_out(p, a[2], &bytes)?; }
                    put32(p, ret_len_ptr, bytes.len() as u32)?;
                    ok_clear(p, 1)
                }
                Err(e) => fail(p, e, 0),
            }
        }
        "SetInformationJobObject" => {
            let Some(job) = with(p, |s| s.jobs.get(&a[0]).cloned()) else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            let len = (a[3] as u32 as u64).min(1 << 20);
            if a[2] == 0 || len == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let data = copy_in(p, a[2], len)?;
            let mut job = job.lock();
            match job_set_info(&mut job, a[1] as u32, &data) {
                Ok(()) => ok_clear(p, 1),
                Err(e) => fail(p, e, 0),
            }
        }
        "TerminateJobObject" => {
            let Some(job) = with(p, |s| s.jobs.get(&a[0]).cloned()) else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            let code = a[1] as u32;
            let contains_self = {
                let mut job = job.lock();
                job.terminated = true;
                job.exit_code = code;
                job.total_terminated = job.total_terminated.saturating_add(job.processes.len() as u32);
                job.processes.contains(&p.pid)
            };
            if contains_self {
                exit(p.clone(), (code as u64) as i64)
            } else {
                ok_clear(p, 1)
            }
        }
        "IsProcessInJob" => {
            if a[0] != u64::MAX { return fail(p, ERROR_INVALID_HANDLE, 0); }
            if a[2] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let res = with(p, |s| -> Result<bool, u32> {
                if a[1] == 0 {
                    Ok(s.jobs.values().any(|j| j.lock().processes.contains(&p.pid)))
                } else {
                    let job = s.jobs.get(&a[1]).ok_or(ERROR_INVALID_HANDLE)?;
                    Ok(job.lock().processes.contains(&p.pid))
                }
            });
            match res {
                Ok(in_job) => { put32(p, a[2], if in_job { 1 } else { 0 })?; ok_clear(p, 1) }
                Err(e) => fail(p, e, 0),
            }
        }

        // ---- Tokens & SIDs (Wave 12) ----
        "LookupPrivilegeValueA" | "LookupPrivilegeValueW" => {
            if a[0]!=0 && !cstr(p,a[0],w)?.is_empty() { return fail(p, 53, 0); }
            if a[1]==0 || a[2]==0 { return fail(p,ERROR_INVALID_PARAMETER,0); }
            let privilege=cstr(p,a[1],w)?;
            // Local NT privilege identifiers start at 2. A lookup never grants rights.
            let names = [
                "SeCreateTokenPrivilege","SeAssignPrimaryTokenPrivilege","SeLockMemoryPrivilege",
                "SeIncreaseQuotaPrivilege","SeMachineAccountPrivilege","SeTcbPrivilege",
                "SeSecurityPrivilege","SeTakeOwnershipPrivilege","SeLoadDriverPrivilege",
                "SeSystemProfilePrivilege","SeSystemtimePrivilege","SeProfileSingleProcessPrivilege",
                "SeIncreaseBasePriorityPrivilege","SeCreatePagefilePrivilege","SeCreatePermanentPrivilege",
                "SeBackupPrivilege","SeRestorePrivilege","SeShutdownPrivilege","SeDebugPrivilege",
                "SeAuditPrivilege","SeSystemEnvironmentPrivilege","SeChangeNotifyPrivilege",
                "SeRemoteShutdownPrivilege","SeUndockPrivilege","SeSyncAgentPrivilege",
                "SeEnableDelegationPrivilege","SeManageVolumePrivilege","SeImpersonatePrivilege",
                "SeCreateGlobalPrivilege","SeTrustedCredManAccessPrivilege","SeRelabelPrivilege",
                "SeIncreaseWorkingSetPrivilege","SeTimeZonePrivilege","SeCreateSymbolicLinkPrivilege",
                "SeDelegateSessionUserImpersonatePrivilege"
            ];
            let Some(i)=names.iter().position(|n|n.eq_ignore_ascii_case(&privilege)) else {return fail(p,1313,0)};
            put64(p,a[2],i as u64+2)?;
            Ok(1)
        }
        "AdjustTokenPrivileges" => {
            let Some(token)=with(p,|s|s.tokens.get(&a[0]).copied()) else {
                return fail(p,ERROR_INVALID_HANDLE,0);
            };
            let previous=arg(p,f,4)?;
            let required=if previous==0 {0x20} else {0x28};
            if token.access & required != required {return fail(p,5,0);}
            let count=if a[1] as u32 != 0 {0} else {
                if a[2]==0 {return fail(p,87,0);}
                get32(p,a[2])?
            };
            if previous!=0 {
                let ret=arg(p,f,5)?;
                if ret==0 {return fail(p,87,0);}
                put32(p,ret,4)?;
                if (a[3] as u32)<4 {return fail(p,122,0);}
                put32(p,previous,0)?;
            }
            // Win32 returns TRUE with ERROR_NOT_ALL_ASSIGNED when the
            // token lacks requested privileges. Never elevate the HKOS uid.
            sched::set_win_last_error(if count==0 {0} else {1300});
            Ok(1)
        }
        "OpenProcessToken" => {
            if !own_process_query(p,a[0]) { return fail(p, ERROR_INVALID_HANDLE, 0); }
            if a[2] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let tok = WinToken { access: a[1] as u32, uid: p.uid, is_admin: p.uid == 0, elevated: p.uid == 0 };
            let h = with(p, |s| {
                let h = s.next_token;
                s.next_token = h.checked_add(4).filter(|v| *v < 0xA000_0000)?;
                s.tokens.insert(h, tok);
                Some(h)
            });
            match h {
                Some(h) => { put64(p, a[2], h)?; ok_clear(p, 1) }
                None => fail(p, ERROR_NOT_ENOUGH_MEMORY, 0),
            }
        }
        "OpenThreadToken" => {
            if a[3] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let valid = a[0] == u64::MAX - 1
                || with(p, |s| s.events.get(&a[0]).is_some_and(|o| matches!(&*o.lock(), WaitObject::Thread { .. })));
            if !valid { return fail(p, ERROR_INVALID_HANDLE, 0); }
            fail(p, ERROR_NO_TOKEN, 0)
        }
        "GetTokenInformation" => {
            let tok = if matches!(a[0] as i64, -4 | -5 | -6) {
                Some(WinToken { access: 0, uid: p.uid, is_admin: p.uid == 0, elevated: p.uid == 0 })
            } else {
                with(p, |s| s.tokens.get(&a[0]).copied())
            };
            let Some(tok) = tok else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            let ret_len_ptr = arg(p, f, 4)?;
            let buf_len = a[3] as u32 as usize;
            match token_query_info(&tok, a[1] as u32, a[2], buf_len) {
                Ok(bytes) => {
                    copy_out(p, a[2], &bytes)?;
                    put32(p, ret_len_ptr, bytes.len() as u32)?;
                    ok_clear(p, 1)
                }
                Err((e, needed)) => {
                    if needed > 0 { put32(p, ret_len_ptr, needed as u32)?; }
                    fail(p, e, 0)
                }
            }
        }
        "CheckTokenMembership" => {
            if a[2] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let tok = if a[0] == 0 || matches!(a[0] as i64, -4 | -5 | -6) {
                Some(WinToken { access: 0, uid: p.uid, is_admin: p.uid == 0, elevated: p.uid == 0 })
            } else {
                with(p, |s| s.tokens.get(&a[0]).copied())
            };
            let Some(tok) = tok else { return fail(p, ERROR_INVALID_HANDLE, 0); };
            let sid = match read_guest_sid(p, a[1]) {
                Ok(s) => s,
                Err(e) => return fail(p, e, 0),
            };
            let member = token_check_membership(&tok, &sid);
            put32(p, a[2], if member { 1 } else { 0 })?;
            ok_clear(p, 1)
        }
        "AllocateAndInitializeSid" => {
            let count = (a[1] & 0xFF) as usize;
            let p_sid_out = arg(p, f, 10)?;
            if a[0] == 0 || count > 8 || p_sid_out == 0 {
                return fail(p, ERROR_INVALID_PARAMETER, 0);
            }
            let auth_bytes = copy_in(p, a[0], 6)?;
            let mut auth = [0u8; 6];
            auth.copy_from_slice(&auth_bytes);
            let mut subs = Vec::with_capacity(count);
            for i in 0..count {
                let v = match i {
                    0 => a[2] as u32,
                    1 => a[3] as u32,
                    _ => arg(p, f, (2 + i) as u64)? as u32,
                };
                subs.push(v);
            }
            let Some(sid) = encode_sid(auth, &subs) else { return fail(p, ERROR_INVALID_PARAMETER, 0); };
            let ptr = heap_alloc(p, sid.len() as u64, false)?;
            if ptr == 0 { return fail(p, ERROR_NOT_ENOUGH_MEMORY, 0); }
            copy_out(p, ptr, &sid)?;
            put64(p, p_sid_out, ptr)?;
            ok_clear(p, 1)
        }
        "FreeSid" => {
            if a[0] != 0 { heap_free(p, a[0]); }
            Ok(0)
        }
        "EqualSid" => {
            let (Ok(s1), Ok(s2)) = (read_guest_sid(p, a[0]), read_guest_sid(p, a[1])) else {
                return fail(p, ERROR_INVALID_SID, 0);
            };
            ok_clear(p, if s1 == s2 { 1 } else { 0 })
        }
        "IsValidSid" => Ok(read_guest_sid(p,a[0]).is_ok() as u64),
        "GetSidSubAuthorityCount" | "GetSidSubAuthority" | "GetSidIdentifierAuthority" => {
            let Ok(sid)=read_guest_sid(p,a[0]) else{return fail(p,ERROR_INVALID_SID,0)};
            let offset=match name {
                "GetSidSubAuthorityCount"=>1,
                "GetSidIdentifierAuthority"=>2,
                _=>{
                    let index=a[1] as u32;
                    if index>=sid[1] as u32 {return fail(p,ERROR_INVALID_PARAMETER,0)}
                    8+4*index as u64
                }
            };
            Ok(a[0]+offset)
        }
        "ConvertSidToStringSidA" | "ConvertSidToStringSidW" | "ConvertStringSidToSidA" | "ConvertStringSidToSidW" => {
            if a[1]==0 {return fail(p,ERROR_INVALID_PARAMETER,0)}
            put64(p,a[1],0)?;
            let wide=name.ends_with('W');
            let bytes=if name.starts_with("ConvertSidTo"){
                let Ok(sid)=read_guest_sid(p,a[0]) else{return fail(p,ERROR_INVALID_SID,0)};
                let authority=sid[2..8].iter().fold(0u64,|acc,b|(acc<<8)|*b as u64);
                let mut text=if authority>u32::MAX as u64 {format!("S-1-0x{:012x}",authority)}else{format!("S-1-{}",authority)};
                for part in sid[8..].chunks_exact(4){
                    text.push_str(&format!("-{}",u32::from_le_bytes(part.try_into().unwrap())));
                }
                text.push(char::from(0));
                if wide {text.encode_utf16().flat_map(u16::to_le_bytes).collect()}else{text.into_bytes()}
            }else{
                let text=cstr(p,a[0],wide)?;
                let Some(bytes)=parse_numeric_sid(&text) else{return fail(p,ERROR_INVALID_SID,0)};
                bytes
            };
            let addr=heap_alloc(p,bytes.len() as u64,false)?;
            if addr==0{return fail(p,ERROR_NOT_ENOUGH_MEMORY,0)}
            if let Err(e)=copy_out(p,addr,&bytes).and_then(|_|put64(p,a[1],addr)){
                heap_free(p,addr);return Err(e)
            }
            Ok(1)
        }
        "GetLengthSid" => {
            let Ok(sid) = read_guest_sid(p, a[0]) else {
                return fail(p, ERROR_INVALID_SID, 0);
            };
            ok_clear(p, sid.len() as u64)
        }
        "CopySid" => {
            let dst_len = a[0] as u32 as usize;
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let Ok(src) = read_guest_sid(p, a[2]) else {
                return fail(p, ERROR_INVALID_SID, 0);
            };
            if dst_len < src.len() { return fail(p, ERROR_INSUFFICIENT_BUFFER, 0); }
            copy_out(p, a[1], &src)?;
            ok_clear(p, 1)
        }
        "LookupAccountSidA" => lookup_account_sid_a(p, f, a),

        // ---- Waitable Timers (Wave 12) ----
        "CreateWaitableTimerA" | "CreateWaitableTimerW" | "CreateWaitableTimerExW" => {
            let is_ex = name == "CreateWaitableTimerExW";
            let (manual, name_ptr) = if is_ex {
                ((a[2] as u32 & 1) != 0, a[1])
            } else {
                (a[1] as u32 != 0, a[2])
            };
            let tname = if name_ptr != 0 {
                let s = cstr(p, name_ptr, w)?;
                if s.is_empty() { None } else { Some(s) }
            } else {
                None
            };
            let res = with(p, |s| -> Result<(u64, bool), u32> {
                if s.events.len() + s.pending_threads >= 256 { return Err(ERROR_NOT_ENOUGH_MEMORY); }
                if let Some(ref nm) = tname {
                    if let Some(existing) = s.timer_names.get(nm).cloned() {
                        let h = s.next_event;
                        s.next_event = h.checked_add(4).filter(|v| *v < 0x20000000).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
                        s.events.insert(h, existing);
                        return Ok((h, true));
                    }
                }
                let h = s.next_event;
                s.next_event = h.checked_add(4).filter(|v| *v < 0x20000000).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
                let obj = Arc::new(crate::sync::SpinLock::new(WaitObject::Timer {
                    manual, signaled: false, due_ms: None, period_ms: 0,
                }));
                s.events.insert(h, obj.clone());
                if let Some(nm) = tname { s.timer_names.insert(nm, obj); }
                Ok((h, false))
            });
            match res {
                Ok((h, existed)) => {
                    sched::set_win_last_error(if existed { ERROR_ALREADY_EXISTS } else { 0 });
                    Ok(h)
                }
                Err(e) => fail(p, e, 0),
            }
        }
        "OpenWaitableTimerA" | "OpenWaitableTimerW" => {
            // Adapted from Wine's OpenWaitableTimerW (dlls/kernelbase/sync.c, LGPL-2.1-or-later).
            if a[2] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let tname = cstr(p, a[2], w)?;
            if tname.is_empty() { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let found: Option<u64> = None;
            match found {
                Some(h) => ok_clear(p, h),
                None => fail(p, ERROR_FILE_NOT_FOUND, 0),
            }
        }
        "SetWaitableTimer" | "SetWaitableTimerEx" => {
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let period = a[2] as i32;
            if period < 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let raw_due = get64(p, a[1])? as i64;
            let now_ft_ms = now_ms() + 11_644_473_600_000;
            let delay_ms = due_time_to_delay_ms(raw_due, now_ft_ms);
            let now_up = crate::time::uptime_ms();
            let ok = with(p, |s| {
                if let Some(obj) = s.events.get(&a[0]) {
                    if let WaitObject::Timer { signaled, due_ms, period_ms, .. } = &mut *obj.lock() {
                        *period_ms = period as u32;
                        if delay_ms == 0 {
                            *signaled = true;
                            *due_ms = if period > 0 { Some(now_up.saturating_add(period as u64)) } else { None };
                        } else {
                            *signaled = false;
                            *due_ms = Some(now_up.saturating_add(delay_ms));
                        }
                        return true;
                    }
                }
                false
            });
            if ok { ok_clear(p, 1) } else { fail(p, ERROR_INVALID_HANDLE, 0) }
        }
        "CancelWaitableTimer" => {
            let ok = with(p, |s| {
                if let Some(obj) = s.events.get(&a[0]) {
                    if let WaitObject::Timer { due_ms, period_ms, .. } = &mut *obj.lock() {
                        *due_ms = None;
                        *period_ms = 0;
                        return true;
                    }
                }
                false
            });
            if ok { ok_clear(p, 1) } else { fail(p, ERROR_INVALID_HANDLE, 0) }
        }
        "SetFileApisToOEM" | "SetFileApisToANSI" => {
            with(p,|s|s.file_apis_oem=name=="SetFileApisToOEM");
            Ok(0)
        }
        "AreFileApisANSI" => Ok(with(p,|s|!s.file_apis_oem) as u64),
        "GetLargePageMinimum" => ok_clear(p, 0),
        "FlushInstructionCache" => ok_clear(p, 1),
        "GlobalMemoryStatusEx" | "GlobalMemoryStatus" => {
            if a[0] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let total_virtual = 0x7FFF_FFFF_0000;
            let used_virtual = p.space.lock().vmas.values().fold(0u64, |total, vma| {
                total.saturating_add(vma.end.saturating_sub(vma.start))
            });
            let frames = crate::mm::frame::stats();
            let (used_swap_slots, swap_capacity) = crate::mm::swap::disk_info();
            let status = crate::win_memory_status::WindowsMemoryStatus::from_resources(
                frames.total,
                frames.free,
                swap_capacity,
                used_swap_slots as u64,
                total_virtual,
                used_virtual,
            );
            if name == "GlobalMemoryStatus" {
                copy_out(p, a[0], &status.legacy_bytes())?;
                return ok_clear(p, 1);
            }
            let sz = get32(p, a[0])?;
            if sz < 64 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            copy_out(p, a[0], &status.extended_bytes())?;
            ok_clear(p, 1)
        }
        "SuspendThread" | "ResumeThread" => {
            let tid=with(p,|s|match *s.events.get(&a[0])?.lock(){
                WaitObject::Thread{tid,code:None}=>Some(tid),_=>None
            });
            let Some(tid)=tid else {sched::set_win_last_error(ERROR_INVALID_HANDLE);return Ok(0xffff_ffff)};
            match sched::win_start_control(p.pid,tid,name=="ResumeThread"){
                Some(old)=>Ok(old),
                None=>{sched::set_win_last_error(120);Ok(0xffff_ffff)}
            }
        }
        "GetProcessTimes" => {
            let ticks = crate::time::uptime_ms().saturating_mul(10_000);
            for &ptr in &[a[1], a[2], a[3]] {
                if ptr != 0 { copy_out(p, ptr, &0u64.to_le_bytes())?; }
            }
            let user_ptr = arg(p, f, 4)?;
            if user_ptr != 0 { copy_out(p, user_ptr, &ticks.to_le_bytes())?; }
            ok_clear(p, 1)
        }
        "BindIoCompletionCallback" => {
            // Adapted from Wine's BindIoCompletionCallback (dlls/kernelbase/file.c, LGPL-2.1-or-later).
            if h2fd(a[0]).is_none() { return fail(p, ERROR_INVALID_HANDLE, 0); }
            if a[1] == 0 || a[2] as u32 != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            ok_clear(p, 1)
        }
        "SetFileCompletionNotificationModes" => {
            // Adapted from Wine's SetFileCompletionNotificationModes (dlls/kernelbase/file.c, LGPL-2.1-or-later).
            if h2fd(a[0]).is_none() { return fail(p, ERROR_INVALID_HANDLE, 0); }
            if (a[1] as u8 & !0x03) != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            ok_clear(p, 1)
        }
        "CancelSynchronousIo" => {
            // Adapted from Wine's CancelSynchronousIo (dlls/kernelbase/file.c, LGPL-2.1-or-later).
            if a[0] == 0 { return fail(p, ERROR_INVALID_HANDLE, 0); }
            fail(p, 1168, 0) // ERROR_NOT_FOUND: no pending synchronous I/O to cancel
        }
        "CallNamedPipeA" | "CallNamedPipeW" => {
            // Adapted from Wine's CallNamedPipeA/W (dlls/kernelbase/file.c, LGPL-2.1-or-later).
            let bytes_read_ptr = arg(p, f, 5)?;
            if a[0] == 0 || bytes_read_ptr == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let pname = cstr(p, a[0], name.ends_with('W'))?;
            if pname.is_empty() { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            put32(p, bytes_read_ptr, 0)?;
            fail(p, ERROR_FILE_NOT_FOUND, 0)
        }
        "CreateMailslotA" | "CreateMailslotW" => {
            // Adapted from Wine's CreateMailslotA/W (dlls/kernelbase/file.c, LGPL-2.1-or-later).
            if a[0] == 0 { return fail(p, ERROR_INVALID_PARAMETER, u64::MAX); }
            let mname = cstr(p, a[0], name.ends_with('W'))?;
            if mname.is_empty() { return fail(p, ERROR_INVALID_PARAMETER, u64::MAX); }
            let _ = crate::linux::pipe_pair(false);
            fail(p, 50, u64::MAX)
        }
        "GetMailslotInfo" => {
            // Adapted from Wine's GetMailslotInfo (dlls/kernelbase/file.c, LGPL-2.1-or-later).
            if h2fd(a[0]).is_none() { return fail(p, ERROR_INVALID_HANDLE, 0); }
            put32(p, a[1], 4096)?;
            put32(p, a[2], u32::MAX)?; // MAILSLOT_NO_MESSAGE
            put32(p, a[3], 0)?;
            let timeout_ptr = arg(p, f, 4)?;
            put32(p, timeout_ptr, 0)?;
            ok_clear(p, 1)
        }
        "SetMailslotInfo" => {
            // Adapted from Wine's SetMailslotInfo (dlls/kernelbase/file.c, LGPL-2.1-or-later).
            if h2fd(a[0]).is_none() { return fail(p, ERROR_INVALID_HANDLE, 0); }
            ok_clear(p, 1)
        }
        "OpenEventW" | "OpenEventA" | "OpenMutexA" | "OpenMutexW" | "OpenSemaphoreA" | "OpenSemaphoreW" => {
            // Adapted from Wine's OpenEventW/OpenMutexW/OpenSemaphoreW (dlls/kernelbase/sync.c, LGPL-2.1-or-later).
            if a[2] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let oname = cstr(p, a[2], name.ends_with('W'))?;
            if oname.is_empty() { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let found: Option<u64> = None;
            match found { Some(h) => ok_clear(p, h), None => fail(p, ERROR_FILE_NOT_FOUND, 0) }
        }
        "CreateFileMappingW" | "CreateFileMappingA" => {
            let requested = ((a[3] as u32 as u64)<<32) | arg(p,f,4)? as u32 as u64;
            // SEC_COMMIT is the default for paging-file backed sections.
            // Keep unsupported flags in the protection value so validation rejects them.
            let alloc_attrs = a[2] as u32 & 0x0c00_0000;
            if alloc_attrs==0x0c00_0000 || (alloc_attrs==0x0400_0000 && a[0]!=INVALID_HANDLE) {
                return fail(p,ERROR_INVALID_PARAMETER,0);
            }
            let protect = a[2] as u32 & !alloc_attrs;
            let file = if a[0]==INVALID_HANDLE { None } else {
                let Some(file)=file_of(p,a[0]) else {return fail(p,ERROR_INVALID_HANDLE,0)};
                // File-backed views are read-only or private copies. Shared writes
                // require dirty-page writeback and must not silently lose changes.
                if protect==0x20 {
                    let key=Arc::as_ptr(&file.node) as usize;
                    let authorized=FILE_SHARES.lock().get(&key).is_some_and(|entries|
                        entries.iter().any(|&(pid,fd,access,_)|pid==p.pid && fd2h(fd)==a[0] && access&8!=0));
                    if !authorized {return fail(p,ERROR_ACCESS_DENIED,0)}
                } else if !matches!(protect,2|8) {return fail(p,ERROR_ACCESS_DENIED,0);}
                Some(file)
            };
            let size = if let Some(ref file)=file {
                let length=file.node.size() as u64;
                if requested>length {return fail(p,ERROR_ACCESS_DENIED,0);}
                if requested==0 {length} else {requested}
            } else {requested};
            if size==0 {return fail(p,if file.is_some(){1006}else{ERROR_INVALID_PARAMETER},0);}
            // A private JIT section is a backing object only. No individual
            // mapping can be both writable and executable.
            let jit=protect==0x40 && alloc_attrs==0x0400_0000 && a[1]==0 && arg(p,f,5)?==0;
            if file.is_none() && !jit && !matches!(protect,2|4) {return fail(p,ERROR_INVALID_PARAMETER,0);}
            let ptr=arg(p,f,5)?;
            let key=if ptr==0 {None} else {Some(cstr(p,ptr,name.ends_with('W'))?)}.filter(|n|!n.is_empty());
            let obj=SectionObject {read_only_handle:false,backing:Arc::new(vmm::SectionBacking::new()),
                size,protect,alloc_attrs,file,name:key.clone()};
            mapping_handle(p,key,Some(obj),if protect==2 {4}else{2})
        }
        "OpenFileMappingW" | "OpenFileMappingA" => {
            if a[2]==0 || !matches!(a[0],2|4|6|0xf001f) {return fail(p,ERROR_INVALID_PARAMETER,0);}
            let key=cstr(p,a[2],name.ends_with('W'))?;
            mapping_handle(p,Some(key),None,a[0] as u32)
        }
        "MapViewOfFile" | "MapViewOfFileEx" => {
            let target = if name == "MapViewOfFileEx" { arg(p,f,5)? } else { 0 };
            if target & 0xffff != 0 { return fail(p,1132,0); }
            let Some(sec)=with(p,|s|s.sections.get(&a[0]).cloned()) else {return fail(p,ERROR_INVALID_HANDLE,0)};
            let offset=((a[2] as u32 as u64)<<32) | a[3] as u32 as u64;
            if offset&0xffff!=0 || offset>=sec.size {return fail(p,ERROR_INVALID_PARAMETER,0);}
            let count=arg(p,f,4)?;
            let raw=if count==0 {sec.size-offset} else {count};
            // Shared anonymous pages are faulted in on demand. Only the eager
            // file-copy path needs a separate bound below the VM allocation limit.
            if raw>sec.size-offset || raw>(1u64<<34) || (sec.file.is_some() && raw>64*1024*1024) {return fail(p,ERROR_INVALID_PARAMETER,0);}
            let access=a[1] as u32;
            if sec.read_only_handle && access!=4 {return fail(p,ERROR_ACCESS_DENIED,0);}
            // FILE_MAP_EXECUTE | FILE_MAP_READ | FILE_MAP_WRITE on a reserve
            // request describes capabilities, not committed page permissions.
            // Default to RX for alias commits. Only 0x26 also permits switching to RW.
            let execute=(matches!(access,0x24|0x26) && sec.protect==0x40 && sec.alloc_attrs==0x0400_0000)
                || (access==0x24 && sec.protect==0x20 && sec.file.is_some());
            if !execute && sec.file.is_none() && (!matches!(access,2|4|6|0xf001f) || (access!=4 && sec.protect==2)) {
                return fail(p,ERROR_ACCESS_DENIED,0);
            }
            if sec.file.is_some() && !execute && (!matches!(access,1|4) || !matches!(sec.protect,2|8|0x20)) {
                return fail(p,ERROR_ACCESS_DENIED,0);
            }
            let allocation=if sec.alloc_attrs==0x0400_0000 {0x2000} else {0x3000};
            let (base,len)=match vm_alloc(p,target,raw,allocation,4,true) {
                Ok(pair)=>pair, Err((err,_))=>return fail(p,err,0)
            };
            let prot=if execute {0x20} else if access==4 || (sec.file.is_none() && sec.protect==2) {2} else {4};
            if let Err(err)=populate_section(p,&sec,base,offset,raw,len,prot) {
                let _=vm_free(p,base,0,0x8000);
                return fail(p,err,0);
            }
            with(p,|s|{s.section_views.insert(base,SectionObject{read_only_handle:access==4 || (execute && access!=0x26),protect:if execute {0x20}else{sec.protect},..sec});});
            ok_clear(p,base)
        }
        "UnmapViewOfFile" => {
            if !with(p,|s|s.section_views.contains_key(&a[0])) {return fail(p,ERROR_INVALID_PARAMETER,0);}
            match vm_discard(p,a[0],0,0x8000){
                Ok(_)=>ok_clear(p,1),
                Err((err,_))=>fail(p,err,0)
            }
        }
        "FileTimeToDosDateTime" => {
            if a[0] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let ft = get64(p, a[0])?;
            let unix = ft.saturating_sub(116_444_736_000_000_000) / 10_000_000;
            let days = (unix / 86400) as i64;
            let secs = (unix % 86400) as u32;
            let (year, month, day) = {
                let z = days + 719468;
                let era = z.div_euclid(146097);
                let doe = z.rem_euclid(146097) as u64;
                let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
                let y = yoe as i64 + era * 400;
                let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
                let mp = (5 * doy + 2) / 153;
                let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
                let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
                let yr = (y + if m <= 2 { 1 } else { 0 }) as i32;
                (yr.clamp(1980, 2107) as u32, m, d)
            };
            let dos_date = (((year - 1980) & 0x7f) << 9) | ((month & 0x0f) << 5) | (day & 0x1f);
            let dos_time = (((secs / 3600) & 0x1f) << 11) | ((((secs % 3600) / 60) & 0x3f) << 5) | (((secs % 60) / 2) & 0x1f);
            if a[1] != 0 { copy_out(p, a[1], &(dos_date as u16).to_le_bytes())?; }
            if a[2] != 0 { copy_out(p, a[2], &(dos_time as u16).to_le_bytes())?; }
            ok_clear(p, 1)
        }
        "DosDateTimeToFileTime" => {
            let dos_date = a[0] as u16;
            let dos_time = a[1] as u16;
            let year = ((dos_date >> 9) & 0x7f) as i64 + 1980;
            let month = (((dos_date >> 5) & 0x0f) as i64).clamp(1, 12);
            let day = ((dos_date & 0x1f) as i64).clamp(1, 31);
            let hour = ((dos_time >> 11) & 0x1f) as u64;
            let min = ((dos_time >> 5) & 0x3f) as u64;
            let sec = ((dos_time & 0x1f) as u64) * 2;
            let y = year - if month <= 2 { 1 } else { 0 };
            let era = y.div_euclid(400);
            let yoe = y.rem_euclid(400) as u64;
            let m = if month > 2 { month - 3 } else { month + 9 } as u64;
            let doy = (153 * m + 2) / 5 + (day as u64) - 1;
            let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
            let days = era * 146097 + doe as i64 - 719468;
            let unix = (days.max(0) as u64) * 86400 + hour * 3600 + min * 60 + sec;
            let ft = unix.saturating_mul(10_000_000).saturating_add(116_444_736_000_000_000);
            if a[2] != 0 { copy_out(p, a[2], &ft.to_le_bytes())?; }
            ok_clear(p, 1)
        }
        "GetDiskFreeSpaceW" | "GetDiskFreeSpaceA" => {
            if a[1] != 0 { put32(p, a[1], 8)?; } // sectors per cluster
            if a[2] != 0 { put32(p, a[2], 512)?; } // bytes per sector
            if a[3] != 0 { put32(p, a[3], 65536)?; } // free clusters (~256 MiB)
            let tot = arg(p, f, 4)?;
            if tot != 0 { put32(p, tot, 131072)?; } // total clusters (~512 MiB)
            ok_clear(p, 1)
        }
        "GetVolumeInformationW" | "GetVolumeInformationA" => {
            let wide = name.ends_with('W');
            if a[1] != 0 && a[2] != 0 {
                if put_str(p, a[1], a[2] as u32 as u64, "HKOS", wide)?.is_err() {
                    return fail(p, ERROR_INSUFFICIENT_BUFFER, 0);
                }
            }
            if a[3] != 0 { put32(p, a[3], 0x484B_4F53)?; }
            let max_comp = arg(p, f, 4)?;
            if max_comp != 0 { put32(p, max_comp, 255)?; }
            let flags_ptr = arg(p, f, 5)?;
            if flags_ptr != 0 { put32(p, flags_ptr, 0x0000_0006)?; }
            let fs_buf = arg(p, f, 6)?;
            let fs_len = arg(p, f, 7)?;
            if fs_buf != 0 && fs_len != 0
                && put_str(p, fs_buf, fs_len as u32 as u64, "HKFS2", wide)?.is_err()
            {
                return fail(p, ERROR_INSUFFICIENT_BUFFER, 0);
            }
            ok_clear(p, 1)
        }
        "MoveFileWithProgressW" => {
            let src = win_path(p, &cstr_w(p, a[0])?);
            let dst = win_path(p, &cstr_w(p, a[1])?);
            let flags = arg(p, f, 4)? as u32;
            match crate::linux::rename(p, &src, &dst, flags & 1 != 0) {
                Ok(_) => ok_clear(p, 1),
                Err(_) => fail(p, ERROR_FILE_NOT_FOUND, 0),
            }
        }
        "CreateHardLinkW" | "CreateHardLinkA" => fail(p, 50, 0),
        "FindFirstStreamW" => fail(p, 38, u64::MAX),
        "FindNextStreamW" => fail(p, 38, 0),
        "DeviceIoControl" => fail(p, 1, 0),
        "GlobalSize" => ok_clear(p, with(p, |s| s.heap_live.get(&a[0]).copied().unwrap_or(0))),
        "GetFileSecurityW" | "SetFileSecurityW" => fail(p, 50, 0),
        "LsaOpenPolicy" => {
            if a[3] == 0 { return Ok(0xc000000d); }
            put64(p, a[3], 0)?;
            // Local, read-only policy. No remote authority or account mutations.
            if a[0] != 0 { return Ok(0xc00000bb); }
            let read_mask = 0x0002_0807u32;
            if a[2] as u32 & !read_mask != 0 { return Ok(0xc0000022); }
            let handle = with(p, |s| {
                let h = s.next_policy as u64;
                s.next_policy = s.next_policy.checked_add(1)?;
                s.policy_handles.insert(h);
                Some(h)
            });
            let Some(h) = handle else { return Ok(0xc000009a); };
            if let Err(e) = put64(p, a[3], h) {
                with(p, |s| s.policy_handles.remove(&h));
                return Err(e);
            }
            Ok(0)
        }
        "LsaClose" => Ok(if with(p, |s| s.policy_handles.remove(&a[0])) { 0 } else { 0xc0000008 }),
        "LsaAddAccountRights" => Ok(if with(p, |s| s.policy_handles.contains(&a[0])) {
            0xc0000022 // No policy handle grants POLICY_CREATE_ACCOUNT.
        } else { 0xc0000008 }),
        "LookupAccountNameW" | "LookupAccountNameA" => fail(p, 1332, 0),
        "lstrcpynA" => {
            let max = a[2] as u32 as usize;
            if a[0] == 0 || max == 0 { return Ok(a[0]); }
            let src = if a[1] == 0 { Vec::new() } else { cstr_bytes(p, a[1], max.saturating_sub(1))? };
            let mut out = src[..src.len().min(max.saturating_sub(1))].to_vec();
            out.push(0);
            copy_out(p, a[0], &out)?;
            Ok(a[0])
        }
        "lstrcpynW" => {
            let max = a[2] as u32 as usize;
            if a[0] == 0 || max == 0 { return Ok(a[0]); }
            let src = if a[1] == 0 { Vec::new() } else { read_units(p, a[1], true, max.saturating_sub(1))? };
            let mut out = Vec::with_capacity((src.len() + 1) * 2);
            for u in src.iter().take(max.saturating_sub(1)) { out.extend_from_slice(&u.to_le_bytes()); }
            out.extend_from_slice(&[0, 0]);
            copy_out(p, a[0], &out)?;
            Ok(a[0])
        }
        "CreateToolhelp32Snapshot" => fail(p, 50, u64::MAX),
        "Process32FirstW" | "Process32NextW" => fail(p, 18, 0),
        // ---- CoreCLR / .NET 8 host activation (kernel32 / advapi32 / ole32) ----
        "VirtualLock" | "VirtualUnlock" => {
            let result=p.space.lock().lock_range(a[0],a[1],name=="VirtualLock",true);
            match result {
                Ok(_)=>ok_clear(p,1),
                Err(-37)=>fail(p,158,0),
                Err(_)=>fail(p,ERROR_INVALID_PARAMETER,0),
            }
        }
        "DisableThreadLibraryCalls" | "SetThreadStackGuarantee" | "SetThreadIdealProcessorEx" | "GetThreadIdealProcessorEx" | "WerRegisterRuntimeExceptionModule" => Ok(1),
        "GetNumaHighestNodeNumber" => { if a[0] != 0 { put32(p, a[0], 0)?; } Ok(1) }
        "GetNumaProcessorNodeEx" => { if a[1] != 0 { copy_out(p, a[1], &0u16.to_le_bytes())?; } Ok(1) }
        "GetUserPreferredUILanguages" | "GetSystemPreferredUILanguages" => {
            // HKOS currently provides one Windows UI language. The size is
            // in UTF-16 units including the final empty MULTI_SZ entry.
            let language = match a[0] as u32 {
                0 | 8 => "en-US",
                4 => "0409",
                _ => return fail(p, ERROR_INVALID_FLAGS, 0),
            };
            if a[1] == 0 || a[3] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let capacity = get32(p, a[3])?;
            if capacity != 0 && a[2] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let units = language.len() as u32 + 2;
            put32(p, a[1], 1)?;
            put32(p, a[3], units)?;
            if capacity == 0 { return ok_clear(p, 1); }
            if capacity < units { return fail(p, ERROR_INSUFFICIENT_BUFFER, 0); }
            let bytes: Vec<u8> = language.encode_utf16().chain([0,0]).flat_map(u16::to_le_bytes).collect();
            copy_out(p, a[2], &bytes)?;
            ok_clear(p, 1)
        }
        "ResolveLocaleName" | "GetUserDefaultLocaleName" => {
            let resolve = name == "ResolveLocaleName";
            let (dst, cap) = if resolve { (a[1], a[2] as i32) } else { (a[0], a[1] as i32) };
            if cap < 0 || (cap != 0 && dst == 0) { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            // Only the invariant locale and the HKOS default are available.
            let locale = if resolve && a[0] != 0 {
                let input = cstr(p,a[0],true)?;
                match input.to_ascii_lowercase().as_str() {
                    "" => "",
                    "en" | "en-us" | "!x-sys-default-locale" => "en-US",
                    _ => return fail(p, ERROR_INVALID_PARAMETER, 0),
                }
            } else { "en-US" };
            let data = reg_utf16_sz(locale);
            let count = data.len()/2;
            if cap == 0 && resolve { return Ok(count as u64); }
            if (cap as usize) < count { return fail(p,122,0); }
            copy_out(p,dst,&data)?;
            Ok(count as u64)
        }
        "GetStringTypeExW" => {
            // (Locale, dwInfoType, lpSrcStr, cchSrc, lpCharType)
            let cch = a[3] as i32;
            let len = if cch < 0 { read_units(p, a[2], true, 4096)?.len() + 1 } else { cch as usize };
            let lp_char_type = arg(p, f, 4)?;
            if lp_char_type != 0 && len > 0 {
                let zeros = alloc::vec![0u8; len * 2];
                copy_out(p, lp_char_type, &zeros)?;
            }
            Ok(1)
        }
        "CreateMemoryResourceNotification" => {
            fail(p, ERROR_NOT_SUPPORTED, 0)
        }
        "CreateThreadpoolTimer" => {
            fail(p, ERROR_NOT_SUPPORTED, 0)
        }
        "SetThreadpoolTimer" | "CloseThreadpoolTimer" => {
            fail(p, ERROR_NOT_SUPPORTED, 0)
        }
        "SignalObjectAndWait" => {
            let tid = sched::current_tid();
            let signaled = with(p,|s| {
                if !s.events.contains_key(&a[1]) && a[1] != u64::MAX && a[1] != u64::MAX-1 {
                    return Err(ERROR_INVALID_HANDLE);
                }
                let obj = s.events.get(&a[0]).ok_or(ERROR_INVALID_HANDLE)?;
                let mut guard = obj.lock();
                match &mut *guard {
                    WaitObject::Event { signaled,.. } => *signaled = true,
                    WaitObject::Semaphore { count,max } => {
                        if *count >= *max { return Err(298); }
                        *count += 1;
                    }
                    WaitObject::Mutex {owner,depth,..} => {
                        if *owner != Some(tid) || *depth == 0 { return Err(288); }
                        *depth -= 1;
                        if *depth == 0 { *owner = None; }
                    }
                    _ => return Err(ERROR_INVALID_HANDLE),
                }
                Ok(())
            });
            if let Err(e) = signaled { return fail(p,e,0xffff_ffff); }
            match wait_single_object(p,f,a[1],a[2] as u32,a[3] as u32 != 0)? {
                Ok(value) => Ok(value),
                Err(e) => fail(p,e,0xffff_ffff),
            }
        }
        "InterlockedPushEntrySList" | "InterlockedPopEntrySList" | "InterlockedFlushSList" => Ok(0),
        "QueryThreadCycleTime" => { if a[1] != 0 { put64(p, a[1], crate::time::uptime_ms() * 1000)?; } Ok(1) }
        "K32GetProcessMemoryInfo" => get_process_memory_info(p, a[0], a[1], a[2] as u32),
        "GetLogicalProcessorInformation" => fail(p, 122, 0), // ERROR_INSUFFICIENT_BUFFER
        // ole32
        "IsEqualGUID" => {
            // Adapted from Wine's IsEqualGUID (dlls/ole32/compobj.c, LGPL-2.1-or-later).
            if a[0] == 0 || a[1] == 0 { return Ok(0); }
            let g1 = copy_in(p, a[0], 16)?;
            let g2 = copy_in(p, a[1], 16)?;
            Ok((g1 == g2) as u64)
        }
        "CoCreateFreeThreadedMarshaler" | "CoRevokeInitializeSpy" | "CoGetContextToken" | "CoGetObjectContext" => Ok(0x8000_4001),
        "CoUnmarshalInterface" | "CoGetMarshalSizeMax" | "CLSIDFromProgID" | "CoReleaseMarshalData" => Ok(0x8000_4001),
        "CoRegisterInitializeSpy" | "CoMarshalInterface" => Ok(0x8000_4001),
        "CoWaitForMultipleHandles" => Ok(0),
        name if unsupported_kernel32_export(name) => Err(i64::MIN),
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// ---- Winsock2 (ws2_32.dll) ----------------------------------------------------------------------

const INVALID_SOCKET: u64 = u64::MAX;
const SOCKET_ERROR: u64 = (-1i32 as u32) as u64;
const WSAEFAULT: u32 = 10014;
const WSAEINVAL: u32 = 10022;
const WSAENOTSOCK: u32 = 10038;
const WSANOTINITIALISED: u32 = 10093;
const WSAHOST_NOT_FOUND: u32 = 11001;

fn errno_to_wsa(e: i64) -> u32 {
    use crate::syscall::*;
    match e {
        -4 => 10004,         // EINTR -> WSAEINTR
        EBADF => 10009,      // WSAEBADF
        EPERM | -13 => 10013,// EACCES -> WSAEACCES
        -14 => WSAEFAULT,    // EFAULT
        EINVAL => WSAEINVAL,
        -24 => 10024,        // EMFILE -> WSAEMFILE
        -11 => 10035,        // EAGAIN/EWOULDBLOCK -> WSAEWOULDBLOCK
        -115 => 10036,       // EINPROGRESS -> WSAEINPROGRESS
        -114 => 10037,       // EALREADY -> WSAEALREADY
        -88 => WSAENOTSOCK,  // ENOTSOCK
        -90 => 10040,        // EMSGSIZE -> WSAEMSGSIZE
        -92 => 10042,        // ENOPROTOOPT -> WSAENOPROTOOPT
        -93 => 10043,        // EPROTONOSUPPORT -> WSAEPROTONOSUPPORT
        -95 => 10045,        // EOPNOTSUPP -> WSAEOPNOTSUPP
        -97 => 10047,        // EAFNOSUPPORT -> WSAEAFNOSUPPORT
        -98 => 10048,        // EADDRINUSE -> WSAEADDRINUSE
        -99 => 10049,        // EADDRNOTAVAIL -> WSAEADDRNOTAVAIL
        -101 => 10051,       // ENETUNREACH -> WSAENETUNREACH
        -103 => 10053,       // ECONNABORTED -> WSAECONNABORTED
        -104 => 10054,       // ECONNRESET -> WSAECONNRESET
        ENOMEM => 10055,     // WSAENOBUFS
        -106 => 10056,       // EISCONN -> WSAEISCONN
        -107 => 10057,       // ENOTCONN -> WSAENOTCONN
        -110 => 10060,       // ETIMEDOUT -> WSAETIMEDOUT
        -111 => 10061,       // ECONNREFUSED -> WSAECONNREFUSED
        -113 => 10065,       // EHOSTUNREACH -> WSAEHOSTUNREACH
        _ => WSAEINVAL,
    }
}

fn wsa_fail(p: &Process, err: u32, ret: u64) -> Result<u64, i64> { fail(p, err, ret) }

fn wsa_sock_fd(p: &Process, s: u64) -> Option<u64> {
    let fd = h2fd(s)?;
    let tbl = p.handles.lock();
    let h = tbl.get(fd, 0).ok()?;
    matches!(h.obj, Object::Socket(_)).then_some(fd)
}

fn get16(p: &Process, ptr: u64) -> Result<u16, i64> {
    let b = copy_in(p, ptr, 2)?;
    Ok(u16::from_le_bytes([b[0], b[1]]))
}

fn wsa_addr_in(p: &Process, ptr: u64, len: u64) -> Result<(u64, Option<u64>), i64> {
    if ptr == 0 || len < 2 { return Ok((ptr, None)); }
    if get16(p, ptr)? != 23 { return Ok((ptr, None)); } // only translate Windows AF_INET6 (23 -> 10)
    let n = (len as usize).min(28);
    let mut buf = [0u8; 28];
    let src = copy_in(p, ptr, n as u64)?;
    buf[..n].copy_from_slice(&src);
    buf[0..2].copy_from_slice(&10u16.to_le_bytes());
    let tmp = heap_alloc(p, 28, true)?;
    if let Err(e) = copy_out(p, tmp, &buf[..n]) {
        heap_free(p, tmp);
        return Err(e);
    }
    Ok((tmp, Some(tmp)))
}

fn wsa_addr_out(p: &Process, ptr: u64, len_ptr: u64) -> Result<(), i64> {
    if ptr == 0 || len_ptr == 0 { return Ok(()); }
    if get32(p, len_ptr)? >= 2 && get16(p, ptr)? == 10 {
        copy_out(p, ptr, &23u16.to_le_bytes())?;
    }
    Ok(())
}

fn wsa_translate_sockopt(level: u64, opt: u64) -> (u64, u64) {
    if (level as u32) != 0xFFFF { return (level as u32 as u64, opt as u32 as u64); }
    let linux_opt = match opt as u32 {
        0x0004 => 2,  // SO_REUSEADDR
        0x0008 => 9,  // SO_KEEPALIVE
        0x0020 => 6,  // SO_BROADCAST
        0x0080 => 13, // SO_LINGER
        0x1001 => 7,  // SO_SNDBUF
        0x1002 => 8,  // SO_RCVBUF
        0x1005 => 21, // SO_SNDTIMEO
        0x1006 => 20, // SO_RCVTIMEO
        0x1007 => 4,  // SO_ERROR
        0x1008 => 3,  // SO_TYPE
        other => other as u64,
    };
    (1, linux_opt)
}

fn wsa_parse_ipv4(s: &str) -> Option<[u8; 4]> {
    let mut parts = s.split('.');
    let mut out = [0u8; 4];
    for slot in &mut out {
        let seg = parts.next()?;
        if seg.is_empty() || seg.len() > 3 || !seg.bytes().all(|b| b.is_ascii_digit()) { return None; }
        *slot = seg.parse::<u8>().ok()?;
    }
    if parts.next().is_some() { return None; }
    Some(out)
}

fn wsa_read_fd_set(p: &Process, ptr: u64) -> Result<Vec<u64>, i64> {
    if ptr == 0 { return Ok(Vec::new()); }
    let count = (get32(p, ptr)? as usize).min(64);
    let mut fds = Vec::with_capacity(count);
    for i in 0..count {
        fds.push(get64(p, ptr + 8 + (i as u64) * 8)?);
    }
    Ok(fds)
}

fn wsa_write_fd_set(p: &Process, ptr: u64, ready: &[u64]) -> Result<(), i64> {
    if ptr == 0 { return Ok(()); }
    let count = ready.len().min(64);
    put32(p, ptr, count as u32)?;
    for (i, &sock) in ready.iter().take(count).enumerate() {
        put64(p, ptr + 8 + (i as u64) * 8, sock)?;
    }
    Ok(())
}

fn wsa_select(p: &Arc<Process>, f: &TrapFrame, a: [u64; 4]) -> Result<u64, i64> {
    let tv_ptr = arg(p, f, 4)?;
    let r_in = wsa_read_fd_set(p, a[1])?;
    let w_in = wsa_read_fd_set(p, a[2])?;
    let e_in = wsa_read_fd_set(p, a[3])?;
    let timeout_ms = if tv_ptr != 0 {
        let sec = get32(p, tv_ptr)? as i32;
        let usec = get32(p, tv_ptr + 4)? as i32;
        Some((sec.max(0) as u64).saturating_mul(1000) + (usec.max(0) as u64) / 1000)
    } else {
        None
    };
    let end = timeout_ms.map(|t| crate::time::uptime_ms().saturating_add(t));
    let mut r_out = Vec::new();
    let mut w_out = Vec::new();
    let mut e_out = Vec::new();
    loop {
        r_out.clear(); w_out.clear(); e_out.clear();
        for &s in &r_in {
            if let Some(fd) = wsa_sock_fd(p, s) {
                if let Some((r, _, h)) = crate::linux_net::ready(p, fd) { if r || h { r_out.push(s); } }
            }
        }
        for &s in &w_in {
            if let Some(fd) = wsa_sock_fd(p, s) {
                if let Some((_, w, _)) = crate::linux_net::ready(p, fd) { if w { w_out.push(s); } }
            }
        }
        for &s in &e_in {
            if let Some(fd) = wsa_sock_fd(p, s) {
                if let Some((_, _, h)) = crate::linux_net::ready(p, fd) { if h { e_out.push(s); } }
            }
        }
        let total = r_out.len() + w_out.len() + e_out.len();
        if total > 0 || end.is_some_and(|e| crate::time::uptime_ms() >= e) {
            wsa_write_fd_set(p, a[1], &r_out)?;
            wsa_write_fd_set(p, a[2], &w_out)?;
            wsa_write_fd_set(p, a[3], &e_out)?;
            return ok_clear(p, total as u64);
        }
        sched::sleep_ms(5);
    }
}

fn wsa_getaddrinfo(p: &Process, node_p: u64, svc_p: u64, hints_p: u64, res_pp: u64) -> Result<u64, i64> {
    if res_pp == 0 { return wsa_fail(p, WSAEFAULT, WSAEFAULT as u64); }
    put64(p, res_pp, 0)?;
    let (flags, req_family, socktype, proto) = if hints_p != 0 {
        (get32(p, hints_p)? as i32, get32(p, hints_p + 4)? as i32, get32(p, hints_p + 8)? as i32, get32(p, hints_p + 12)? as i32)
    } else {
        (0, 0, 0, 0)
    };
    if !matches!(req_family, 0 | 2 | 23) { return wsa_fail(p, 10047, 10047); } // WSAEAFNOSUPPORT
    let port: u16 = if svc_p != 0 {
        let svc = cstr_a(p, svc_p)?;
        if svc.is_empty() { 0 }
        else if svc.eq_ignore_ascii_case("http") { 80 }
        else if svc.eq_ignore_ascii_case("https") { 443 }
        else if svc.eq_ignore_ascii_case("domain") || svc.eq_ignore_ascii_case("dns") { 53 }
        else if let Ok(v) = svc.parse::<u16>() { v }
        else { return wsa_fail(p, 10109, 10109); } // WSATYPE_NOT_FOUND
    } else {
        0
    };
    let use_v6 = req_family == 23;
    let family: i32 = if use_v6 { 23 } else { 2 };
    let host = if node_p != 0 { cstr_a(p, node_p)? } else { String::new() };
    let sockaddr: Vec<u8> = if use_v6 {
        let ip6 = if host.is_empty() {
            if flags & 1 != 0 { [0u8; 16] } else { [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1] }
        } else if host.eq_ignore_ascii_case("localhost") {
            [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]
        } else {
            match crate::net::resolve6(&host) { Ok(ip) => ip, Err(_) => return wsa_fail(p, WSAHOST_NOT_FOUND, WSAHOST_NOT_FOUND as u64) }
        };
        let mut sa = vec![0u8; 28];
        sa[0..2].copy_from_slice(&23u16.to_le_bytes());
        sa[2..4].copy_from_slice(&port.to_be_bytes());
        sa[8..24].copy_from_slice(&ip6);
        sa
    } else {
        let ip4 = if host.is_empty() {
            if flags & 1 != 0 { [0, 0, 0, 0] } else { [127, 0, 0, 1] }
        } else if host.eq_ignore_ascii_case("localhost") {
            [127, 0, 0, 1]
        } else if let Some(ip) = wsa_parse_ipv4(&host) {
            ip
        } else {
            match crate::net::resolve(&host) { Ok(ip) => ip, Err(_) => return wsa_fail(p, WSAHOST_NOT_FOUND, WSAHOST_NOT_FOUND as u64) }
        };
        let mut sa = vec![0u8; 16];
        sa[0..2].copy_from_slice(&2u16.to_le_bytes());
        sa[2..4].copy_from_slice(&port.to_be_bytes());
        sa[4..8].copy_from_slice(&ip4);
        sa
    };
    let ai_socktype = if socktype != 0 { socktype } else if proto == 17 { 2 } else { 1 };
    let ai_proto = if proto != 0 { proto } else if ai_socktype == 2 { 17 } else { 6 };
    let addrlen = sockaddr.len();
    let ptr = heap_alloc(p, 48 + addrlen as u64, true)?;
    let addr_ptr = ptr + 48;
    let mut ai = [0u8; 48];
    ai[4..8].copy_from_slice(&family.to_le_bytes());
    ai[8..12].copy_from_slice(&ai_socktype.to_le_bytes());
    ai[12..16].copy_from_slice(&ai_proto.to_le_bytes());
    ai[16..24].copy_from_slice(&(addrlen as u64).to_le_bytes());
    ai[32..40].copy_from_slice(&addr_ptr.to_le_bytes());
    if let Err(e) = copy_out(p, ptr, &ai).and_then(|_| copy_out(p, addr_ptr, &sockaddr)) {
        heap_free(p, ptr);
        return Err(e);
    }
    put64(p, res_pp, ptr)?;
    ok_clear(p, 0)
}

fn wsa_freeaddrinfo(p: &Process, mut cur: u64) -> Result<u64, i64> {
    for _ in 0..64 {
        if cur == 0 { break; }
        let next = get64(p, cur + 40)?;
        heap_free(p, cur);
        cur = next;
    }
    Ok(0)
}

// exports:ws2_32
fn ws2_32(p: &Arc<Process>, f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "WSAStartup" => {
            if a[1] == 0 { return Ok(WSAEFAULT as u64); }
            let req = a[0] as u16;
            let ver = if req == 0 { 0x0202 } else { req };
            let mut data = [0u8; 408];
            data[0..2].copy_from_slice(&ver.to_le_bytes());
            data[2..4].copy_from_slice(&0x0202u16.to_le_bytes());
            let desc = b"WinSock 2.0";
            data[16..16 + desc.len()].copy_from_slice(desc);
            let status = b"Running";
            data[273..273 + status.len()].copy_from_slice(status);
            copy_out(p, a[1], &data)?;
            with(p, |s| s.wsa_refs = s.wsa_refs.saturating_add(1));
            ok_clear(p, 0)
        }
        "WSACleanup" => {
            let ok = with(p, |s| if s.wsa_refs > 0 { s.wsa_refs -= 1; true } else { false });
            if ok { ok_clear(p, 0) } else { wsa_fail(p, WSANOTINITIALISED, SOCKET_ERROR) }
        }
        "WSAGetLastError" => Ok(sched::win_last_error() as u64),
        "WSASetLastError" => { sched::set_win_last_error(a[0] as u32); Ok(0) }
        "socket" => {
            let af = match a[0] as i32 { 23 => 10u64, v => v as u64 };
            match crate::linux_net::dispatch(p, 41, [af, a[1] as i32 as u64, a[2] as i32 as u64, 0, 0, 0]) {
                Some(Ok(fd)) => ok_clear(p, fd2h(fd)),
                Some(Err(e)) => wsa_fail(p, errno_to_wsa(e), INVALID_SOCKET),
                None => wsa_fail(p, WSAEINVAL, INVALID_SOCKET),
            }
        }
        "closesocket" => {
            let Some(fd) = wsa_sock_fd(p, a[0]) else { return wsa_fail(p, WSAENOTSOCK, SOCKET_ERROR); };
            match p.handles.lock().remove(fd) {
                Ok(_) => ok_clear(p, 0),
                Err(_) => wsa_fail(p, WSAENOTSOCK, SOCKET_ERROR),
            }
        }
        "connect" | "bind" => {
            let Some(fd) = wsa_sock_fd(p, a[0]) else { return wsa_fail(p, WSAENOTSOCK, SOCKET_ERROR); };
            let sys = if name == "connect" { 42 } else { 49 };
            let len = (a[2] as i32).max(0) as u64;
            let (addr, tmp) = wsa_addr_in(p, a[1], len)?;
            let res = crate::linux_net::dispatch(p, sys, [fd, addr, len, 0, 0, 0]);
            if let Some(t) = tmp { heap_free(p, t); }
            match res {
                Some(Ok(_)) => ok_clear(p, 0),
                Some(Err(e)) => wsa_fail(p, errno_to_wsa(e), SOCKET_ERROR),
                None => wsa_fail(p, WSAEINVAL, SOCKET_ERROR),
            }
        }
        "listen" => {
            let Some(fd) = wsa_sock_fd(p, a[0]) else { return wsa_fail(p, WSAENOTSOCK, SOCKET_ERROR); };
            match crate::linux_net::dispatch(p, 50, [fd, a[1] as i32 as u64, 0, 0, 0, 0]) {
                Some(Ok(_)) => ok_clear(p, 0),
                Some(Err(e)) => wsa_fail(p, errno_to_wsa(e), SOCKET_ERROR),
                None => wsa_fail(p, WSAEINVAL, SOCKET_ERROR),
            }
        }
        "accept" => {
            let Some(fd) = wsa_sock_fd(p, a[0]) else { return wsa_fail(p, WSAENOTSOCK, INVALID_SOCKET); };
            match crate::linux_net::dispatch(p, 43, [fd, a[1], a[2], 0, 0, 0]) {
                Some(Ok(new_fd)) => {
                    wsa_addr_out(p, a[1], a[2])?;
                    ok_clear(p, fd2h(new_fd))
                }
                Some(Err(e)) => wsa_fail(p, errno_to_wsa(e), INVALID_SOCKET),
                None => wsa_fail(p, WSAEINVAL, INVALID_SOCKET),
            }
        }
        "send" | "sendto" => {
            let Some(fd) = wsa_sock_fd(p, a[0]) else { return wsa_fail(p, WSAENOTSOCK, SOCKET_ERROR); };
            let len = (a[2] as i32).max(0) as u64;
            let flags = a[3] as i32 as u64;
            let (to, tolen) = if name == "sendto" { (arg(p, f, 4)?, (arg(p, f, 5)? as i32).max(0) as u64) } else { (0, 0) };
            let (addr, tmp) = wsa_addr_in(p, to, tolen)?;
            let res = crate::linux_net::dispatch(p, 44, [fd, a[1], len, flags, addr, tolen]);
            if let Some(t) = tmp { heap_free(p, t); }
            match res {
                Some(Ok(n)) => ok_clear(p, n),
                Some(Err(e)) => wsa_fail(p, errno_to_wsa(e), SOCKET_ERROR),
                None => wsa_fail(p, WSAEINVAL, SOCKET_ERROR),
            }
        }
        "recv" | "recvfrom" => {
            let Some(fd) = wsa_sock_fd(p, a[0]) else { return wsa_fail(p, WSAENOTSOCK, SOCKET_ERROR); };
            let len = (a[2] as i32).max(0) as u64;
            let flags = a[3] as i32 as u64;
            let (from, fromlen) = if name == "recvfrom" { (arg(p, f, 4)?, arg(p, f, 5)?) } else { (0, 0) };
            match crate::linux_net::dispatch(p, 45, [fd, a[1], len, flags, from, fromlen]) {
                Some(Ok(n)) => {
                    wsa_addr_out(p, from, fromlen)?;
                    ok_clear(p, n)
                }
                Some(Err(e)) => wsa_fail(p, errno_to_wsa(e), SOCKET_ERROR),
                None => wsa_fail(p, WSAEINVAL, SOCKET_ERROR),
            }
        }
        "setsockopt" | "getsockopt" => {
            let Some(fd) = wsa_sock_fd(p, a[0]) else { return wsa_fail(p, WSAENOTSOCK, SOCKET_ERROR); };
            let (lvl, opt) = wsa_translate_sockopt(a[1], a[2]);
            let optlen = arg(p, f, 4)?;
            let sys = if name == "setsockopt" { 54 } else { 55 };
            match crate::linux_net::dispatch(p, sys, [fd, lvl, opt, a[3], optlen, 0]) {
                Some(Ok(_)) => ok_clear(p, 0),
                Some(Err(e)) => wsa_fail(p, errno_to_wsa(e), SOCKET_ERROR),
                None => wsa_fail(p, WSAEINVAL, SOCKET_ERROR),
            }
        }
        "select" => wsa_select(p, f, a),
        "ioctlsocket" => {
            let Some(fd) = h2fd(a[0]) else { return wsa_fail(p, WSAENOTSOCK, SOCKET_ERROR); };
            let sock = {
                let tbl = p.handles.lock();
                match tbl.get(fd, 0) {
                    Ok(h) => match &h.obj { Object::Socket(s) => s.clone(), _ => return wsa_fail(p, WSAENOTSOCK, SOCKET_ERROR) },
                    Err(_) => return wsa_fail(p, WSAENOTSOCK, SOCKET_ERROR),
                }
            };
            if a[2] == 0 { return wsa_fail(p, WSAEFAULT, SOCKET_ERROR); }
            match a[1] as u32 {
                0x8004_667E => { // FIONBIO
                    let v = get32(p, a[2])?;
                    sock.nonblock.store(v != 0, core::sync::atomic::Ordering::Relaxed);
                    ok_clear(p, 0)
                }
                0x4004_667F => { // FIONREAD
                    let avail = if crate::linux_net::ready(p, fd).is_some_and(|(r, _, _)| r) { 1u32 } else { 0u32 };
                    put32(p, a[2], avail)?;
                    ok_clear(p, 0)
                }
                _ => wsa_fail(p, WSAEINVAL, SOCKET_ERROR),
            }
        }
        "getaddrinfo" => wsa_getaddrinfo(p, a[0], a[1], a[2], a[3]),
        "freeaddrinfo" => wsa_freeaddrinfo(p, a[0]),
        "htons" => Ok((a[0] as u16).to_be() as u64),
        "ntohs" => Ok(u16::from_be(a[0] as u16) as u64),
        "htonl" => Ok((a[0] as u32).to_be() as u64),
        "ntohl" => Ok(u32::from_be(a[0] as u32) as u64),
        "inet_pton" => {
            // Adapted from Wine's WS_inet_pton (dlls/ws2_32/socket.c, LGPL-2.1-or-later).
            let af = a[0] as i32;
            if a[1] == 0 || a[2] == 0 { return fail(p, 10014, u64::MAX); } // WSAEFAULT
            let s = cstr(p, a[1], false)?;
            match af {
                2 => {
                    let Ok(ip) = s.parse::<core::net::Ipv4Addr>() else { return Ok(0); };
                    copy_out(p, a[2], &ip.octets())?;
                    Ok(1)
                }
                23 => {
                    let Ok(ip) = s.parse::<core::net::Ipv6Addr>() else { return Ok(0); };
                    copy_out(p, a[2], &ip.octets())?;
                    Ok(1)
                }
                _ => fail(p, 10022, u64::MAX), // WSAEINVAL
            }
        }
        "inet_ntop" => {
            // Adapted from Wine's WS_inet_ntop (dlls/ws2_32/socket.c, LGPL-2.1-or-later).
            let af = a[0] as i32;
            let size = a[3] as usize;
            if a[1] == 0 || a[2] == 0 || size == 0 { return fail(p, 10022, 0); }
            let formatted = match af {
                2 => {
                    let octets: [u8; 4] = copy_in(p, a[1], 4)?.try_into().unwrap();
                    alloc::format!("{}", core::net::Ipv4Addr::from(octets))
                }
                23 => {
                    let octets: [u8; 16] = copy_in(p, a[1], 16)?.try_into().unwrap();
                    alloc::format!("{}", core::net::Ipv6Addr::from(octets))
                }
                _ => return fail(p, 10022, 0),
            };
            if formatted.len() + 1 > size { return fail(p, 10022, 0); }
            if put_str(p, a[2], size as u64, &formatted, false)?.is_err() {
                return fail(p, 10022, 0); // WSAEINVAL
            }
            Ok(a[2])
        }
        "inet_addr" => {
            if a[0] == 0 { return Ok(0xFFFF_FFFF); }
            let s = cstr_a(p, a[0])?;
            Ok(wsa_parse_ipv4(&s).map(|b| u32::from_le_bytes(b) as u64).unwrap_or(0xFFFF_FFFF))
        }
        name if unsupported_ws2_export(name) => Err(i64::MIN),
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// exports:winmm
fn winmm(p: &Arc<Process>, f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    const MMSYSERR_NOERROR: u64 = 0;
    const MMSYSERR_BADDEVICEID: u64 = 2;
    const MMSYSERR_INVALHANDLE: u64 = 5;
    const MMSYSERR_INVALPARAM: u64 = 11;
    const WAVERR_BADFORMAT: u64 = 32;
    const WAVERR_UNPREPARED: u64 = 34;
    const WAVE_FORMAT_QUERY: u32 = 0x0001;
    const WHDR_DONE: u32 = 0x0000_0001;
    const WHDR_PREPARED: u32 = 0x0000_0002;
    const WHDR_INQUEUE: u32 = 0x0000_0010;
    Some((|| -> Result<u64, i64> { match name {
        "timeGetTime" => Ok(crate::time::uptime_ms() & 0xffff_ffff),
        "waveOutOpen" => {
            let dev_id = a[1] as u32;
            if dev_id != u32::MAX && dev_id != 0 { return Ok(MMSYSERR_BADDEVICEID); }
            if a[2] == 0 { return Ok(MMSYSERR_INVALPARAM); }
            let wfx = copy_in(p, a[2], 16)?;
            let fmt_tag = u16::from_le_bytes([wfx[0], wfx[1]]);
            let channels = u16::from_le_bytes([wfx[2], wfx[3]]);
            let sample_rate = u32::from_le_bytes([wfx[4], wfx[5], wfx[6], wfx[7]]);
            let bits_per_sample = u16::from_le_bytes([wfx[14], wfx[15]]);
            if fmt_tag != 1 || !(1..=2).contains(&channels) || !(1000..=192_000).contains(&sample_rate) || !matches!(bits_per_sample, 8 | 16) {
                return Ok(WAVERR_BADFORMAT);
            }
            let flags = arg(p, f, 5)? as u32;
            if flags & WAVE_FORMAT_QUERY != 0 { return Ok(MMSYSERR_NOERROR); }
            if a[0] == 0 { return Ok(MMSYSERR_INVALPARAM); }
            let h = with(p, |s| {
                let h = s.next_wave_out;
                s.next_wave_out = h.wrapping_add(4);
                s.wave_outs.insert(h, WaveOutStream { channels, sample_rate, bits_per_sample });
                h
            });
            put64(p, a[0], h)?;
            Ok(MMSYSERR_NOERROR)
        }
        "waveOutPrepareHeader" => {
            if !with(p, |s| s.wave_outs.contains_key(&a[0])) { return Ok(MMSYSERR_INVALHANDLE); }
            if a[1] == 0 || (a[2] as u32) < 48 { return Ok(MMSYSERR_INVALPARAM); }
            let flags = get32(p, a[1] + 24)?;
            put32(p, a[1] + 24, (flags | WHDR_PREPARED) & !WHDR_DONE)?;
            Ok(MMSYSERR_NOERROR)
        }
        "waveOutWrite" => {
            let Some(stream) = with(p, |s| s.wave_outs.get(&a[0]).copied()) else { return Ok(MMSYSERR_INVALHANDLE); };
            if a[1] == 0 || (a[2] as u32) < 48 { return Ok(MMSYSERR_INVALPARAM); }
            let hdr = copy_in(p, a[1], 48)?;
            let data_ptr = u64::from_le_bytes(hdr[0..8].try_into().unwrap());
            let buf_len = u32::from_le_bytes(hdr[8..12].try_into().unwrap()) as usize;
            let flags = u32::from_le_bytes(hdr[24..28].try_into().unwrap());
            if flags & WHDR_PREPARED == 0 { return Ok(WAVERR_UNPREPARED); }
            if buf_len > 0 {
                if data_ptr == 0 { return Ok(MMSYSERR_INVALPARAM); }
                let len = buf_len.min(4 * 1024 * 1024);
                let raw = copy_in(p, data_ptr, len as u64)?;
                let samples: Vec<i16> = match (stream.channels, stream.bits_per_sample) {
                    (2, 16) => raw.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect(),
                    (1, 16) => raw.chunks_exact(2).flat_map(|c| { let v = i16::from_le_bytes([c[0], c[1]]); [v, v] }).collect(),
                    (2, 8) => raw.iter().map(|&b| ((b as i16) - 128) << 8).collect(),
                    (1, 8) => raw.iter().flat_map(|&b| { let v = ((b as i16) - 128) << 8; [v, v] }).collect(),
                    _ => Vec::new(),
                };
                if samples.len() >= 2 {
                    let _ = crate::drivers::hda::play_pcm(&samples, stream.sample_rate);
                }
            }
            put32(p, a[1] + 24, (flags | WHDR_DONE) & !WHDR_INQUEUE)?;
            Ok(MMSYSERR_NOERROR)
        }
        "waveOutUnprepareHeader" => {
            if !with(p, |s| s.wave_outs.contains_key(&a[0])) { return Ok(MMSYSERR_INVALHANDLE); }
            if a[1] == 0 || (a[2] as u32) < 48 { return Ok(MMSYSERR_INVALPARAM); }
            let flags = get32(p, a[1] + 24)?;
            put32(p, a[1] + 24, flags & !WHDR_PREPARED)?;
            Ok(MMSYSERR_NOERROR)
        }
        "waveOutClose" => {
            if with(p, |s| s.wave_outs.remove(&a[0]).is_some()) { Ok(MMSYSERR_NOERROR) }
            else { Ok(MMSYSERR_INVALHANDLE) }
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// exports:xinput
fn xinput(_p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    const ERROR_DEVICE_NOT_CONNECTED: u64 = 1167;
    Some(Ok(match name {
        "XInputGetState" | "XInputSetState" => {
            if (a[0] as u32) < 4 && a[1] == 0 { ERROR_INVALID_PARAMETER as u64 }
            else { ERROR_DEVICE_NOT_CONNECTED }
        }
        "XInputGetCapabilities" => {
            if (a[0] as u32) < 4 && a[2] == 0 { ERROR_INVALID_PARAMETER as u64 }
            else { ERROR_DEVICE_NOT_CONNECTED }
        }
        _ => return None,
    }))
}
// end exports

// exports:opengl32
fn opengl32(p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    const GL_NO_ERROR: u32 = 0;
    const GL_INVALID_ENUM: u32 = 0x0500;
    const GL_INVALID_VALUE: u32 = 0x0501;
    const GL_VENDOR: u32 = 0x1F00;
    const GL_RENDERER: u32 = 0x1F01;
    const GL_VERSION: u32 = 0x1F02;
    const GL_EXTENSIONS: u32 = 0x1F03;
    const GL_DEPTH_BUFFER_BIT: u32 = 0x0000_0100;
    const GL_STENCIL_BUFFER_BIT: u32 = 0x0000_0400;
    const GL_COLOR_BUFFER_BIT: u32 = 0x0000_4000;
    let tid = sched::current_tid();
    Some((|| -> Result<u64, i64> { match name {
        "wglCreateContext" => {
            if a[0] == 0 { return fail(p, ERROR_INVALID_HANDLE, 0); }
            let h = with(p, |s| {
                let h = s.next_gl_ctx;
                s.next_gl_ctx = h.wrapping_add(4);
                s.gl_contexts.insert(h, GlContext { hdc: a[0], viewport: (0, 0, 0, 0), clear_color: [0.0; 4], last_error: GL_NO_ERROR });
                h
            });
            ok_clear(p, h)
        }
        "wglMakeCurrent" => {
            let hdc = a[0];
            let hglrc = a[1];
            if hglrc == 0 {
                with(p, |s| { s.gl_current.remove(&tid); });
                return ok_clear(p, 1);
            }
            if hdc == 0 { return fail(p, ERROR_INVALID_HANDLE, 0); }
            let ok = with(p, |s| {
                let Some(ctx) = s.gl_contexts.get_mut(&hglrc) else { return false; };
                ctx.hdc = hdc;
                s.gl_current.insert(tid, hglrc);
                true
            });
            if ok { ok_clear(p, 1) } else { fail(p, ERROR_INVALID_HANDLE, 0) }
        }
        "wglDeleteContext" => {
            let ok = with(p, |s| {
                let removed = s.gl_contexts.remove(&a[0]).is_some();
                if removed { s.gl_current.retain(|_, v| *v != a[0]); }
                removed
            });
            if ok { ok_clear(p, 1) } else { fail(p, ERROR_INVALID_HANDLE, 0) }
        }
        "wglGetProcAddress" => {
            if a[0] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let sym = cstr_a(p, a[0])?;
            if implemented("opengl32", &sym) {
                let addr = bind_dynamic(p, "opengl32", &sym);
                if addr != 0 { return ok_clear(p, addr); }
            }
            fail(p, ERROR_PROC_NOT_FOUND, 0)
        }
        "glViewport" => {
            let (x, y, w, h) = (a[0] as i32, a[1] as i32, a[2] as i32, a[3] as i32);
            with(p, |s| {
                if let Some(ctx) = s.gl_current.get(&tid).copied().and_then(|id| s.gl_contexts.get_mut(&id)) {
                    if w < 0 || h < 0 { ctx.last_error = GL_INVALID_VALUE; }
                    else { ctx.viewport = (x, y, w, h); }
                }
            });
            Ok(0)
        }
        "glClearColor" => {
            let mut fx = crate::arch::cpu::FpuState::new();
            unsafe { fx.save(); }
            let b = fx.bytes();
            let xmm_f32 = |idx: usize| -> f32 {
                let off = 160 + idx * 16;
                let v = f32::from_bits(u32::from_le_bytes(b[off..off + 4].try_into().unwrap()));
                if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) }
            };
            let color = [xmm_f32(0), xmm_f32(1), xmm_f32(2), xmm_f32(3)];
            with(p, |s| {
                if let Some(ctx) = s.gl_current.get(&tid).copied().and_then(|id| s.gl_contexts.get_mut(&id)) {
                    ctx.clear_color = color;
                }
            });
            Ok(0)
        }
        "glClear" => {
            let mask = a[0] as u32;
            with(p, |s| {
                if let Some(ctx) = s.gl_current.get(&tid).copied().and_then(|id| s.gl_contexts.get_mut(&id)) {
                    if mask & !(GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT | GL_COLOR_BUFFER_BIT) != 0 {
                        ctx.last_error = GL_INVALID_VALUE;
                    }
                }
            });
            Ok(0)
        }
        "glFlush" => Ok(0),
        "glGetString" => {
            let key = a[0] as u32;
            let has_ctx = with(p, |s| s.gl_current.get(&tid).copied().is_some_and(|id| s.gl_contexts.contains_key(&id)));
            if !has_ctx { return Ok(0); }
            let text = match key {
                GL_VENDOR => "HashKineticOS",
                GL_RENDERER => "HKOS Software Renderer",
                GL_VERSION => "1.1",
                GL_EXTENSIONS => "",
                _ => {
                    with(p, |s| {
                        if let Some(ctx) = s.gl_current.get(&tid).copied().and_then(|id| s.gl_contexts.get_mut(&id)) {
                            ctx.last_error = GL_INVALID_ENUM;
                        }
                    });
                    return Ok(0);
                }
            };
            if let Some(ptr) = with(p, |s| s.gl_strings.get(&key).copied()) {
                return Ok(ptr);
            }
            let ptr = heap_bytes(p, text.as_bytes())?;
            if ptr != 0 { with(p, |s| { s.gl_strings.insert(key, ptr); }); }
            Ok(ptr)
        }
        "glGetError" => {
            let err = with(p, |s| {
                if let Some(ctx) = s.gl_current.get(&tid).copied().and_then(|id| s.gl_contexts.get_mut(&id)) {
                    let e = ctx.last_error;
                    ctx.last_error = GL_NO_ERROR;
                    e
                } else {
                    GL_NO_ERROR
                }
            });
            Ok(err as u64)
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

fn u16_le(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(off..off + 2)?.try_into().ok()?))
}
fn u32_le(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(off..off + 4)?.try_into().ok()?))
}

/// Extract the first RT_VERSION (type 16) resource bytes from a PE32/PE32+ image, bounded to 64 KiB.
fn extract_pe_version_resource(bytes: &[u8]) -> Option<Vec<u8>> {
    let (rsrc_rva, rsrc_size) = pe::directory(bytes, pe::DIR_RESOURCE)?;
    if rsrc_rva == 0 || rsrc_size < 16 { return None; }
    let img = pe::parse(bytes)
        .or_else(|_| pe::parse_library(bytes))
        .or_else(|_| pe::parse_pe32(bytes))
        .or_else(|_| pe::parse_pe32_library(bytes))
        .ok()?;
    let rsrc_off = pe::rva_to_off(&img, rsrc_rva)?;

    let find_dir_entry = |dir_rel: usize, want_id: Option<u32>| -> Option<u32> {
        let dir_off = rsrc_off.checked_add(dir_rel)?;
        let named = u16_le(bytes, dir_off.checked_add(12)?)? as usize;
        let id_cnt = u16_le(bytes, dir_off.checked_add(14)?)? as usize;
        let total = named.checked_add(id_cnt)?.min(1024);
        let entries_off = dir_off.checked_add(16)?;
        for i in 0..total {
            let e_off = entries_off.checked_add(i * 8)?;
            let name_or_id = u32_le(bytes, e_off)?;
            let offset_to_data = u32_le(bytes, e_off + 4)?;
            if let Some(id) = want_id {
                if name_or_id == id { return Some(offset_to_data); }
            } else {
                return Some(offset_to_data);
            }
        }
        None
    };

    let type_entry = find_dir_entry(0, Some(16))?;
    if type_entry & 0x8000_0000 == 0 { return None; }
    let name_entry = find_dir_entry((type_entry & 0x7FFF_FFFF) as usize, None)?;
    if name_entry & 0x8000_0000 == 0 { return None; }
    let lang_entry = find_dir_entry((name_entry & 0x7FFF_FFFF) as usize, None)?;
    if lang_entry & 0x8000_0000 != 0 { return None; }

    let data_entry_off = rsrc_off.checked_add(lang_entry as usize)?;
    let data_rva = u32_le(bytes, data_entry_off)?;
    let data_size = u32_le(bytes, data_entry_off.checked_add(4)?)? as usize;
    if data_size == 0 || data_size > 65536 { return None; }
    let data_off = pe::rva_to_off(&img, data_rva)?;
    let end = data_off.checked_add(data_size)?;
    Some(bytes.get(data_off..end)?.to_vec())
}

/// Locate `(offset, len)` of `VS_FIXEDFILEINFO` inside a `VS_VERSION_INFO` resource block.
fn find_vs_fixed_file_info(block: &[u8]) -> Option<(usize, usize)> {
    let w_length = u16_le(block, 0)? as usize;
    let w_value_length = u16_le(block, 2)? as usize;
    if w_length < 6 || w_length > block.len() || w_value_length < 52 { return None; }
    let mut pos = 6usize;
    let max_key_end = w_length.min(6 + 128);
    let mut found_nul = false;
    while pos + 2 <= max_key_end {
        let ch = u16_le(block, pos)?;
        pos += 2;
        if ch == 0 { found_nul = true; break; }
    }
    if !found_nul { return None; }
    let val_off = (pos + 3) & !3;
    let val_end = val_off.checked_add(w_value_length)?;
    if val_end > w_length { return None; }
    if u32_le(block, val_off)? != 0xFEEF_04BD { return None; }
    Some((val_off, w_value_length))
}

fn read_pe_version_info(p: &Process, path_ptr: u64, wide: bool) -> Result<Result<Vec<u8>, u32>, i64> {
    let raw = cstr(p, path_ptr, wide)?;
    let path = win_path(p, &raw);
    if crate::fs::access(&path, p.uid, p.gid, 4).is_err() {
        return Ok(Err(ERROR_FILE_NOT_FOUND));
    }
    let Ok(node) = crate::fs::lookup(&path) else {
        return Ok(Err(ERROR_FILE_NOT_FOUND));
    };
    if node.is_dir() || node.size() > 16 * 1024 * 1024 {
        return Ok(Err(ERROR_RESOURCE_DATA_NOT_FOUND));
    }
    let Ok(bytes) = crate::fs::read_all(&path) else {
        return Ok(Err(ERROR_FILE_NOT_FOUND));
    };
    match extract_pe_version_resource(&bytes) {
        Some(ver) => Ok(Ok(ver)),
        None => Ok(Err(ERROR_RESOURCE_DATA_NOT_FOUND)),
    }
}

// exports:version
fn version(p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    // Extended queries add a flags argument before the ordinary parameters.
    // The local version resource reader has no external MUI satellite files.
    if matches!(name,"GetFileVersionInfoSizeExW"|"GetFileVersionInfoExW") {
        if a[0] & !7 != 0 { return Some(fail(p, ERROR_INVALID_PARAMETER, 0)); }
        if name=="GetFileVersionInfoSizeExW" {
            return version(p, _f, "GetFileVersionInfoSizeW", [a[1],a[2],0,0]);
        }
        let dst = match arg(p, _f, 4) { Ok(ptr) => ptr, Err(e) => return Some(Err(e)) };
        return version(p, _f, "GetFileVersionInfoW", [a[1],a[2],a[3],dst]);
    }
    Some((|| -> Result<u64, i64> { match name {
        "GetFileVersionInfoSizeA" | "GetFileVersionInfoSizeW" => {
            if a[1] != 0 { put32(p, a[1], 0)?; }
            if a[0] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let wide = name.ends_with('W');
            match read_pe_version_info(p, a[0], wide)? {
                Ok(ver) => ok_clear(p, ver.len() as u64),
                Err(err) => fail(p, err, 0),
            }
        }
        "GetFileVersionInfoA" | "GetFileVersionInfoW" => {
            let len = a[2] as u32 as usize;
            let dst = a[3];
            if a[0] == 0 || dst == 0 || len == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let wide = name.ends_with('W');
            match read_pe_version_info(p, a[0], wide)? {
                Ok(ver) => {
                    if len < ver.len() { return fail(p, ERROR_INSUFFICIENT_BUFFER, 0); }
                    copy_out(p, dst, &ver)?;
                    ok_clear(p, 1)
                }
                Err(err) => fail(p, err, 0),
            }
        }
        "VerQueryValueA" | "VerQueryValueW" => {
            let (block_ptr, sub_ptr, out_buf, out_len) = (a[0], a[1], a[2], a[3]);
            if out_buf != 0 { put64(p, out_buf, 0)?; }
            if out_len != 0 { put32(p, out_len, 0)?; }
            if block_ptr == 0 || sub_ptr == 0 || out_buf == 0 || out_len == 0 {
                return fail(p, ERROR_INVALID_PARAMETER, 0);
            }
            let wide = name.ends_with('W');
            let sub = cstr(p, sub_ptr, wide)?;
            if sub != "\\" {
                return fail(p, ERROR_RESOURCE_DATA_NOT_FOUND, 0);
            }
            let hdr = copy_in(p, block_ptr, 6)?;
            let w_length = u16_le(&hdr, 0).unwrap_or(0) as usize;
            if w_length < 6 || w_length > 65536 {
                return fail(p, ERROR_RESOURCE_DATA_NOT_FOUND, 0);
            }
            let block = copy_in(p, block_ptr, w_length as u64)?;
            let Some((val_off, val_len)) = find_vs_fixed_file_info(&block) else {
                return fail(p, ERROR_RESOURCE_DATA_NOT_FOUND, 0);
            };
            put64(p, out_buf, block_ptr + val_off as u64)?;
            put32(p, out_len, val_len as u32)?;
            ok_clear(p, 1)
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

const DXGI_ADAPTER_NAME: &str = "HKOS Software/VirGL 3D Adapter";

fn dxgi_adapter_desc_bytes(desc1: bool) -> Vec<u8> {
    let mut b = vec![0u8; if desc1 { 312 } else { 304 }];
    for (i, u) in DXGI_ADAPTER_NAME.encode_utf16().take(127).enumerate() {
        b[i * 2..i * 2 + 2].copy_from_slice(&u.to_le_bytes());
    }
    b[256..260].copy_from_slice(&0x1AF4u32.to_le_bytes()); // VendorId (VirtIO / VirGL)
    b[260..264].copy_from_slice(&0x1050u32.to_le_bytes()); // DeviceId (VirtIO-GPU)
    b[264..268].copy_from_slice(&0x0001u32.to_le_bytes()); // SubSysId
    b[268..272].copy_from_slice(&0x0001u32.to_le_bytes()); // Revision
    b[272..280].copy_from_slice(&(256u64 * 1024 * 1024).to_le_bytes()); // DedicatedVideoMemory
    b[280..288].copy_from_slice(&0u64.to_le_bytes()); // DedicatedSystemMemory
    b[288..296].copy_from_slice(&(512u64 * 1024 * 1024).to_le_bytes()); // SharedSystemMemory
    b[296..300].copy_from_slice(&1u32.to_le_bytes()); // AdapterLuid.LowPart
    b
}

// exports:d3d9
// Adapted from DXVK (src/d3d9/d3d9_main.cpp, zlib/libpng license).
fn d3d9(p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    const D3DERR_INVALIDCALL: u64 = 0x8876_086C;
    Some((|| -> Result<u64, i64> { match name {
        // A DXGI factory does not implement IDirect3D9.
        "Direct3DCreate9" => Ok(0),
        "Direct3DCreate9Ex" => {
            if a[1] == 0 { return Ok(D3DERR_INVALIDCALL); }
            put64(p,a[1],0)?;
            Ok(0x8876_086a) // D3DERR_NOTAVAILABLE
        }
        "D3DPERF_BeginEvent" | "D3DPERF_EndEvent" | "D3DPERF_QueryRepeatFrame"
        | "D3DPERF_GetStatus" | "DebugSetLevel" | "Direct3D9EnableMaximizedWindowedModeShim" => Ok(0),
        "D3DPERF_SetMarker" | "D3DPERF_SetRegion" | "D3DPERF_SetOptions"
        | "DebugSetMute" | "Direct3D9ForceHybridEnumeration" => Ok(0),
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// exports:dxgi
fn dxgi(p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "CreateDXGIFactory" | "CreateDXGIFactory1" => {
            if a[1] != 0 { put64(p, a[1], 0)?; }
            if a[0] == 0 || a[1] == 0 { return Ok(E_INVALIDARG as u64); }
            let factory = alloc_com_object(p, ComObjectKind::DxgiFactory)?;
            put64(p, a[1], factory)?;
            Ok(0)
        }
        "CreateDXGIFactory2" => {
            if a[2] != 0 { put64(p, a[2], 0)?; }
            if a[1] == 0 || a[2] == 0 { return Ok(E_INVALIDARG as u64); }
            let factory = alloc_com_object(p, ComObjectKind::DxgiFactory)?;
            put64(p, a[2], factory)?;
            Ok(0)
        }
        // Adapted from DXVK (src/dxgi/dxgi_main.cpp, zlib/libpng license).
        "DXGIDeclareAdapterRemovalSupport" => Ok(0),
        "DXGIGetDebugInterface1" => {
            if a[2] != 0 { put64(p, a[2], 0)?; }
            Ok(0x8000_4002u64) // E_NOINTERFACE
        }
        "DXGIGetDebugInterface" => {
            if a[1] != 0 { put64(p, a[1], 0)?; }
            Ok(0x8000_4002u64) // E_NOINTERFACE
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// exports:d3d12
fn d3d12(p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "D3D12CreateDevice" => {
            // Do not publish an ID3D11Device through an incompatible vtable.
            if a[3] != 0 { put64(p,a[3],0)?; }
            Ok(0x887a_0004) // DXGI_ERROR_UNSUPPORTED, including capability probes
        }
        "D3D12GetDebugInterface" => {
            if a[1] != 0 { put64(p, a[1], 0)?; }
            Ok(0x8000_4002u64) // E_NOINTERFACE
        }
        "D3D12SerializeRootSignature"
        | "D3D12CreateRootSignatureDeserializer"
        | "D3D12SerializeVersionedRootSignature" => {
            Ok(0x8000_4001u64) // E_NOTIMPL
        }
        "D3D12EnableExperimentalFeatures" => {
            if a[0] == 0 { Ok(0) } else { Ok(0x8000_4002u64) }
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// exports:d3d11
fn d3d11(p: &Arc<Process>, f: &mut TrapFrame, name: &str, _a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "D3D11CreateDevice" | "D3D11CoreCreateDevice" | "D3D11On12CreateDevice" => {
            let pp_device = arg(p, f, 7)?;
            let p_feature_level = arg(p, f, 8)?;
            let pp_context = arg(p, f, 9)?;
            if pp_device != 0 { put64(p, pp_device, 0)?; }
            if pp_context != 0 { put64(p, pp_context, 0)?; }
            if pp_device == 0 && pp_context == 0 {
                if p_feature_level != 0 { put32(p, p_feature_level, 0xB000)?; }
                return Ok(0);
            }
            // The swap chain owns its images. A standalone device needs no framebuffer.
            let ctx_ptr = alloc_com_object(p, ComObjectKind::D3d11DeviceContext {
                device_ptr: 0,
                bindings: DrawBindings::default(),
            })?;
            let dev_ptr = alloc_com_object(p, ComObjectKind::D3d11Device {
                feature_level: 0xB000,
                ctx_ptr,
            })?;
            with(p, |s| {
                if let Some(ComObject { kind: ComObjectKind::D3d11DeviceContext { device_ptr, .. }, .. }) = s.com_objects.get_mut(&ctx_ptr) {
                    *device_ptr = dev_ptr;
                }
            });
            if p_feature_level != 0 { put32(p, p_feature_level, 0xB000)?; }
            if pp_device != 0 { put64(p, pp_device, dev_ptr)?; }
            if pp_context != 0 { put64(p, pp_context, ctx_ptr)?; }
            Ok(0)
        }
        "D3D11CreateDeviceAndSwapChain" => {
            let p_sc_desc = arg(p, f, 7)?;
            let pp_swap_chain = arg(p, f, 8)?;
            let pp_device = arg(p, f, 9)?;
            let p_feature_level = arg(p, f, 10)?;
            let pp_context = arg(p, f, 11)?;
            if pp_swap_chain != 0 { put64(p, pp_swap_chain, 0)?; }
            if pp_device != 0 { put64(p, pp_device, 0)?; }
            if pp_context != 0 { put64(p, pp_context, 0)?; }
            let (w, h) = if p_sc_desc != 0 {
                (get32(p, p_sc_desc)?.clamp(1, 4096), get32(p, p_sc_desc + 4)?.clamp(1, 4096))
            } else { (640, 480) };
            let ad = hkos_kernel::vulkan_icd::DxgiD3dAdapter::new(
                w, h,
                hkos_kernel::vulkan_icd::VkFormat::R8G8B8A8Unorm,
                hkos_kernel::vulkan_icd::D3dFeatureLevel::Level11_0,
            ).map_err(|_| ENOMEM)?;
            let adapter = Arc::new(crate::sync::SpinLock::new(ad));
            let ctx_ptr = alloc_com_object(p, ComObjectKind::D3d11DeviceContext {
                device_ptr: 0,
                bindings: DrawBindings::default(),
            })?;
            let dev_ptr = alloc_com_object(p, ComObjectKind::D3d11Device {
                feature_level: 0xB000,
                ctx_ptr,
            })?;
            let sc_ptr = alloc_com_object(p, ComObjectKind::DxgiSwapChain {
                hwnd:if p_sc_desc!=0{get64(p,p_sc_desc.checked_add(48).ok_or(crate::syscall::EFAULT)?)?}else{0}, presents:0, fullscreen:false,
                adapter,
                device_ptr: dev_ptr,
                width: w,
                height: h,
            })?;
            with(p, |s| {
                if let Some(ComObject { kind: ComObjectKind::D3d11DeviceContext { device_ptr, .. }, .. }) = s.com_objects.get_mut(&ctx_ptr) {
                    *device_ptr = dev_ptr;
                }
            });
            if p_feature_level != 0 { put32(p, p_feature_level, 0xB000)?; }
            if pp_swap_chain != 0 { put64(p, pp_swap_chain, sc_ptr)?; }
            if pp_device != 0 { put64(p, pp_device, dev_ptr)?; }
            if pp_context != 0 { put64(p, pp_context, ctx_ptr)?; }
            Ok(0)
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// ---- IP Helper (iphlpapi.dll) -------------------------------------------------------------------

const ERROR_BUFFER_OVERFLOW: u32 = 111;
const ERROR_NETWORK_UNREACHABLE: u32 = 1231;

struct NetAdapterSnapshot {
    index: u32,
    if_type: u32,
    oper_status: u32,
    mtu: u32,
    mac: [u8; 6],
    name: &'static str,
    desc: &'static str,
    ipv4: Option<([u8; 4], [u8; 4], [u8; 4])>,
    ipv6_ll: Option<[u8; 16]>,
    ipv6_global: Option<[u8; 16]>,
    dns4: Vec<[u8; 4]>,
    dns6: Vec<[u8; 16]>,
    dhcp_enabled: bool,
}

fn net_adapter_snapshots() -> Vec<NetAdapterSnapshot> {
    let c4 = *crate::net::CONFIG.lock();
    let c6 = *crate::net::CONFIG6.lock();
    let dns4 = crate::net::dns4_servers();
    let dns6 = crate::net::dns6_servers();
    let dhcp = !crate::net::settings().v4_static;
    let mut out = Vec::new();
    if c4.is_some() || c6.is_some() {
        let mac = c4.map(|c| c.mac).unwrap_or([0; 6]);
        let mtu = c6.and_then(|c| c.mtu).unwrap_or(1500);
        out.push(NetAdapterSnapshot {
            index: 2,
            if_type: 6, // MIB_IF_TYPE_ETHERNET
            oper_status: 1, // IfOperStatusUp
            mtu,
            mac,
            name: "{HKOS-ETH0}",
            desc: "HKOS Ethernet Adapter",
            ipv4: c4.map(|c| (c.ip, c.mask, c.router)),
            ipv6_ll: c6.map(|c| c.link_local),
            ipv6_global: c6.and_then(|c| c.global),
            dns4,
            dns6,
            dhcp_enabled: dhcp,
        });
    }
    out.push(NetAdapterSnapshot {
        index: 1,
        if_type: 24, // MIB_IF_TYPE_LOOPBACK
        oper_status: 1,
        mtu: 65536,
        mac: [0; 6],
        name: "{HKOS-LOOPBACK}",
        desc: "Software Loopback Interface 1",
        ipv4: Some(([127, 0, 0, 1], [255, 0, 0, 0], [0, 0, 0, 0])),
        ipv6_ll: None,
        ipv6_global: Some([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]),
        dns4: Vec::new(),
        dns6: Vec::new(),
        dhcp_enabled: false,
    });
    out
}

fn fmt_ipv4_buf(ip: [u8; 4], dst: &mut [u8]) {
    let s = format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3]);
    let b = s.as_bytes();
    let n = b.len().min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&b[..n]);
}

fn write_ip_addr_string(buf: &mut [u8], off: usize, next: u64, ip: [u8; 4], mask: [u8; 4], ctx: u32) {
    buf[off..off + 8].copy_from_slice(&next.to_le_bytes());
    fmt_ipv4_buf(ip, &mut buf[off + 8..off + 24]);
    fmt_ipv4_buf(mask, &mut buf[off + 24..off + 40]);
    buf[off + 40..off + 44].copy_from_slice(&ctx.to_le_bytes());
}

fn build_adapters_info_buf(adapters: &[NetAdapterSnapshot], base_ptr: u64) -> Vec<u8> {
    const STRIDE: usize = 704; // sizeof(IP_ADAPTER_INFO) on Win64
    let v4: Vec<&NetAdapterSnapshot> = adapters.iter().filter(|a| a.ipv4.is_some()).collect();
    if v4.is_empty() { return Vec::new(); }
    let mut buf = vec![0u8; v4.len() * STRIDE];
    for (i, a) in v4.iter().enumerate() {
        let off = i * STRIDE;
        let next = if i + 1 < v4.len() { base_ptr + ((i + 1) * STRIDE) as u64 } else { 0 };
        buf[off..off + 8].copy_from_slice(&next.to_le_bytes());
        buf[off + 8..off + 12].copy_from_slice(&a.index.to_le_bytes());
        let nb = a.name.as_bytes();
        let nn = nb.len().min(259);
        buf[off + 12..off + 12 + nn].copy_from_slice(&nb[..nn]);
        let db = a.desc.as_bytes();
        let dn = db.len().min(131);
        buf[off + 272..off + 272 + dn].copy_from_slice(&db[..dn]);
        let alen = if a.if_type == 6 { 6u32 } else { 0u32 };
        buf[off + 404..off + 408].copy_from_slice(&alen.to_le_bytes());
        buf[off + 408..off + 414].copy_from_slice(&a.mac);
        buf[off + 416..off + 420].copy_from_slice(&a.index.to_le_bytes());
        buf[off + 420..off + 424].copy_from_slice(&a.if_type.to_le_bytes());
        buf[off + 424..off + 428].copy_from_slice(&(a.dhcp_enabled as u32).to_le_bytes());
        let cur_ip_ptr = base_ptr + (off + 440) as u64;
        buf[off + 432..off + 440].copy_from_slice(&cur_ip_ptr.to_le_bytes());
        if let Some((ip, mask, gw)) = a.ipv4 {
            write_ip_addr_string(&mut buf, off + 440, 0, ip, mask, a.index);
            if gw != [0; 4] {
                write_ip_addr_string(&mut buf, off + 488, 0, gw, [255, 255, 255, 255], 0);
            }
        }
    }
    buf
}

fn push_aligned(buf: &mut Vec<u8>, bytes: &[u8]) -> usize {
    let off = (buf.len() + 7) & !7;
    buf.resize(off, 0);
    buf.extend_from_slice(bytes);
    off
}

fn encode_sockaddr_v4(ip: [u8; 4]) -> [u8; 16] {
    let mut sa = [0u8; 16];
    sa[0..2].copy_from_slice(&2u16.to_le_bytes()); // AF_INET
    sa[4..8].copy_from_slice(&ip);
    sa
}

fn encode_sockaddr_v6(ip: [u8; 16], scope_id: u32) -> [u8; 28] {
    let mut sa = [0u8; 28];
    sa[0..2].copy_from_slice(&23u16.to_le_bytes()); // AF_INET6
    sa[8..24].copy_from_slice(&ip);
    sa[24..28].copy_from_slice(&scope_id.to_le_bytes());
    sa
}

fn build_adapters_addresses_buf(adapters: &[NetAdapterSnapshot], family: u32, base_ptr: u64) -> Vec<u8> {
    const HDR_SZ: usize = 184; // sizeof(IP_ADAPTER_ADDRESSES_XP) on Win64
    const UNI_SZ: usize = 56;
    const DNS_SZ: usize = 32;
    let want_v4 = family == 0 || family == 2;
    let want_v6 = family == 0 || family == 23;
    let mut buf = Vec::new();
    let mut hdr_offs = Vec::with_capacity(adapters.len());
    for _ in adapters {
        let off = push_aligned(&mut buf, &[0u8; HDR_SZ]);
        hdr_offs.push(off);
    }
    for (i, a) in adapters.iter().enumerate() {
        let h = hdr_offs[i];
        let next = if i + 1 < hdr_offs.len() { base_ptr + hdr_offs[i + 1] as u64 } else { 0 };
        buf[h..h + 4].copy_from_slice(&(HDR_SZ as u32).to_le_bytes());
        buf[h + 4..h + 8].copy_from_slice(&a.index.to_le_bytes());
        buf[h + 8..h + 16].copy_from_slice(&next.to_le_bytes());

        let mut name_b = a.name.as_bytes().to_vec();
        name_b.push(0);
        let name_off = push_aligned(&mut buf, &name_b);
        buf[h + 16..h + 24].copy_from_slice(&(base_ptr + name_off as u64).to_le_bytes());

        let mut desc_w: Vec<u8> = a.desc.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        desc_w.extend_from_slice(&[0, 0]);
        let desc_off = push_aligned(&mut buf, &desc_w);
        buf[h + 64..h + 72].copy_from_slice(&(base_ptr + desc_off as u64).to_le_bytes());
        buf[h + 72..h + 80].copy_from_slice(&(base_ptr + desc_off as u64).to_le_bytes());

        let suffix_off = push_aligned(&mut buf, &[0, 0]);
        buf[h + 56..h + 64].copy_from_slice(&(base_ptr + suffix_off as u64).to_le_bytes());

        let alen = if a.if_type == 6 { 6u32 } else { 0u32 };
        buf[h + 80..h + 86].copy_from_slice(&a.mac);
        buf[h + 88..h + 92].copy_from_slice(&alen.to_le_bytes());
        let flags = if a.dhcp_enabled { 0x0004u32 } else { 0u32 } | if !a.dns4.is_empty() || !a.dns6.is_empty() { 0x0008 } else { 0 };
        buf[h + 92..h + 96].copy_from_slice(&flags.to_le_bytes());
        buf[h + 96..h + 100].copy_from_slice(&a.mtu.to_le_bytes());
        buf[h + 100..h + 104].copy_from_slice(&a.if_type.to_le_bytes());
        buf[h + 104..h + 108].copy_from_slice(&a.oper_status.to_le_bytes());
        buf[h + 108..h + 112].copy_from_slice(&a.index.to_le_bytes());

        let mut uni_offs = Vec::new();
        if want_v4 {
            if let Some((ip, _, _)) = a.ipv4 {
                let sa_off = push_aligned(&mut buf, &encode_sockaddr_v4(ip));
                let u_off = push_aligned(&mut buf, &[0u8; UNI_SZ]);
                buf[u_off..u_off + 4].copy_from_slice(&(UNI_SZ as u32).to_le_bytes());
                buf[u_off + 16..u_off + 24].copy_from_slice(&(base_ptr + sa_off as u64).to_le_bytes());
                buf[u_off + 24..u_off + 28].copy_from_slice(&16i32.to_le_bytes());
                buf[u_off + 40..u_off + 44].copy_from_slice(&4u32.to_le_bytes());
                uni_offs.push(u_off);
            }
        }
        if want_v6 {
            for (ip6, scope) in [a.ipv6_global.map(|x| (x, 0u32)), a.ipv6_ll.map(|x| (x, a.index))].into_iter().flatten() {
                let sa_off = push_aligned(&mut buf, &encode_sockaddr_v6(ip6, scope));
                let u_off = push_aligned(&mut buf, &[0u8; UNI_SZ]);
                buf[u_off..u_off + 4].copy_from_slice(&(UNI_SZ as u32).to_le_bytes());
                buf[u_off + 16..u_off + 24].copy_from_slice(&(base_ptr + sa_off as u64).to_le_bytes());
                buf[u_off + 24..u_off + 28].copy_from_slice(&28i32.to_le_bytes());
                buf[u_off + 40..u_off + 44].copy_from_slice(&4u32.to_le_bytes());
                uni_offs.push(u_off);
            }
        }
        for (j, &u_off) in uni_offs.iter().enumerate() {
            let unext = if j + 1 < uni_offs.len() { base_ptr + uni_offs[j + 1] as u64 } else { 0 };
            buf[u_off + 8..u_off + 16].copy_from_slice(&unext.to_le_bytes());
        }
        if let Some(&first_u) = uni_offs.first() {
            buf[h + 24..h + 32].copy_from_slice(&(base_ptr + first_u as u64).to_le_bytes());
        }

        let mut dns_offs = Vec::new();
        if want_v4 {
            for &ip in &a.dns4 {
                let sa_off = push_aligned(&mut buf, &encode_sockaddr_v4(ip));
                let d_off = push_aligned(&mut buf, &[0u8; DNS_SZ]);
                buf[d_off..d_off + 4].copy_from_slice(&(DNS_SZ as u32).to_le_bytes());
                buf[d_off + 16..d_off + 24].copy_from_slice(&(base_ptr + sa_off as u64).to_le_bytes());
                buf[d_off + 24..d_off + 28].copy_from_slice(&16i32.to_le_bytes());
                dns_offs.push(d_off);
            }
        }
        if want_v6 {
            for &ip6 in &a.dns6 {
                let sa_off = push_aligned(&mut buf, &encode_sockaddr_v6(ip6, 0));
                let d_off = push_aligned(&mut buf, &[0u8; DNS_SZ]);
                buf[d_off..d_off + 4].copy_from_slice(&(DNS_SZ as u32).to_le_bytes());
                buf[d_off + 16..d_off + 24].copy_from_slice(&(base_ptr + sa_off as u64).to_le_bytes());
                buf[d_off + 24..d_off + 28].copy_from_slice(&28i32.to_le_bytes());
                dns_offs.push(d_off);
            }
        }
        for (j, &d_off) in dns_offs.iter().enumerate() {
            let dnext = if j + 1 < dns_offs.len() { base_ptr + dns_offs[j + 1] as u64 } else { 0 };
            buf[d_off + 8..d_off + 16].copy_from_slice(&dnext.to_le_bytes());
        }
        if let Some(&first_d) = dns_offs.first() {
            buf[h + 48..h + 56].copy_from_slice(&(base_ptr + first_d as u64).to_le_bytes());
        }
    }
    buf
}

fn build_network_params_buf(dns4: &[[u8; 4]], base_ptr: u64) -> Vec<u8> {
    const FIXED_SZ: usize = 600;
    const NODE_SZ: usize = 48;
    let extra = dns4.len().saturating_sub(1);
    let mut buf = vec![0u8; FIXED_SZ + extra * NODE_SZ];
    buf[0..4].copy_from_slice(b"HKOS");
    if let Some(&first) = dns4.first() {
        buf[264..272].copy_from_slice(&(base_ptr + 272).to_le_bytes());
        let first_next = if extra > 0 { base_ptr + FIXED_SZ as u64 } else { 0 };
        write_ip_addr_string(&mut buf, 272, first_next, first, [0; 4], 0);
        for (i, &ip) in dns4.iter().skip(1).enumerate() {
            let off = FIXED_SZ + i * NODE_SZ;
            let next = if i + 1 < extra { base_ptr + (off + NODE_SZ) as u64 } else { 0 };
            write_ip_addr_string(&mut buf, off, next, ip, [0; 4], 0);
        }
    }
    buf[320..324].copy_from_slice(&1u32.to_le_bytes());
    buf[592..596].copy_from_slice(&1u32.to_le_bytes());
    buf
}

fn best_interface_for_ipv4(dest_be: u32, has_eth0: bool) -> Option<u32> {
    let octets = dest_be.to_be_bytes();
    if octets[0] == 127 { Some(1) } else if has_eth0 { Some(2) } else { None }
}

// exports:iphlpapi
fn iphlpapi(p: &Arc<Process>, f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "GetAdaptersInfo" => {
            if a[1] == 0 { return Ok(ERROR_INVALID_PARAMETER as u64); }
            let cap = get32(p, a[1])?;
            let snaps = net_adapter_snapshots();
            let buf = build_adapters_info_buf(&snaps, a[0]);
            let need = buf.len() as u32;
            put32(p, a[1], need)?;
            if a[0] == 0 || cap < need { return Ok(ERROR_BUFFER_OVERFLOW as u64); }
            copy_out(p, a[0], &buf)?;
            Ok(0)
        }
        "GetAdaptersAddresses" => {
            let family = a[0] as u32;
            let size_ptr = arg(p, f, 4)?;
            if size_ptr == 0 || (family != 0 && family != 2 && family != 23) {
                return Ok(ERROR_INVALID_PARAMETER as u64);
            }
            let cap = get32(p, size_ptr)?;
            let snaps = net_adapter_snapshots();
            let buf = build_adapters_addresses_buf(&snaps, family, a[3]);
            let need = buf.len() as u32;
            put32(p, size_ptr, need)?;
            if a[3] == 0 || cap < need { return Ok(ERROR_BUFFER_OVERFLOW as u64); }
            copy_out(p, a[3], &buf)?;
            Ok(0)
        }
        "GetBestInterface" => {
            if a[1] == 0 { return Ok(ERROR_INVALID_PARAMETER as u64); }
            let has_eth0 = crate::net::CONFIG.lock().is_some() || crate::net::CONFIG6.lock().is_some();
            match best_interface_for_ipv4(a[0] as u32, has_eth0) {
                Some(idx) => { put32(p, a[1], idx)?; Ok(0) }
                None => Ok(ERROR_NETWORK_UNREACHABLE as u64),
            }
        }
        "GetNetworkParams" => {
            if a[1] == 0 { return Ok(ERROR_INVALID_PARAMETER as u64); }
            let cap = get32(p, a[1])?;
            let dns4 = crate::net::dns4_servers();
            let buf = build_network_params_buf(&dns4, a[0]);
            let need = buf.len() as u32;
            put32(p, a[1], need)?;
            if a[0] == 0 || cap < need { return Ok(ERROR_BUFFER_OVERFLOW as u64); }
            copy_out(p, a[0], &buf)?;
            Ok(0)
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// ---- User Environment (userenv.dll) --------------------------------------------------------------

fn user_profile_dir(uid: u32, env: &[(String, String)]) -> String {
    if uid == 0 {
        return String::from("C:\\home\\root");
    }
    env.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("USERPROFILE"))
        .map(|(_, v)| v.clone())
        .unwrap_or_else(|| String::from("C:\\home\\user"))
}

fn build_env_block_w(env: &[(String,String)]) -> Vec<u8> { build_env_block(env,true) }

fn build_env_block(env:&[(String,String)],wide:bool)->Vec<u8> {
    let mut sorted:Vec<_>=env.iter().collect();
    sorted.sort_by_cached_key(|(k,_)|k.to_uppercase());
    let mut blk=Vec::new();
    for (k,v) in sorted {
        let entry=format!("{}={}\0",k,v);
        if wide { blk.extend(entry.encode_utf16().flat_map(u16::to_le_bytes)); }
        else { blk.extend_from_slice(entry.as_bytes()); }
    }
    let width=if wide {2} else {1};
    blk.resize(blk.len()+if blk.is_empty(){2*width}else{width},0);
    blk
}

// exports:userenv
fn userenv(p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "GetUserProfileDirectoryA" | "GetUserProfileDirectoryW" => {
            let wide = name.ends_with('W');
            if a[2] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let Some(tok) = with(p, |s| s.tokens.get(&a[0]).copied()) else {
                return fail(p, ERROR_INVALID_HANDLE, 0);
            };
            let env = with(p, |s| s.env.clone());
            let dir = user_profile_dir(tok.uid, &env);
            let need = if wide { dir.encode_utf16().count() as u32 + 1 } else { dir.len() as u32 + 1 };
            let cap = get32(p, a[2])?;
            if a[1] == 0 || cap < need {
                put32(p, a[2], need)?;
                return fail(p, ERROR_INSUFFICIENT_BUFFER, 0);
            }
            match put_str(p, a[1], cap as u64, &dir, wide)? {
                Ok(_) => { put32(p, a[2], need)?; ok_clear(p, 1) }
                Err(n) => { put32(p, a[2], n as u32)?; fail(p, ERROR_INSUFFICIENT_BUFFER, 0) }
            }
        }
        "CreateEnvironmentBlock" => {
            if a[0] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let uid = if a[1] != 0 {
                match with(p, |s| s.tokens.get(&a[1]).copied()) {
                    Some(t) => t.uid,
                    None => return fail(p, ERROR_INVALID_HANDLE, 0),
                }
            } else {
                p.uid
            };
            let env = if a[2] as u32 != 0 {
                with(p, |s| s.env.clone())
            } else {
                let profile = user_profile_dir(uid, &[]);
                let uname = if uid == 0 { "root" } else { "user" };
                vec![
                    ("COMPUTERNAME".into(), "HKOS".into()),
                    ("HOMEDRIVE".into(), "C:".into()),
                    ("HOMEPATH".into(), profile.strip_prefix("C:").unwrap_or("\\home\\user").into()),
                    ("OS".into(), "Windows_NT".into()),
                    ("PATH".into(), "C:\\bin;C:\\usr\\bin".into()),
                    ("SystemRoot".into(), "C:\\Windows".into()),
                    ("TEMP".into(), "C:\\tmp".into()),
                    ("TMP".into(), "C:\\tmp".into()),
                    ("USERNAME".into(), uname.into()),
                    ("USERPROFILE".into(), profile),
                ]
            };
            let blk = build_env_block_w(&env);
            let at = heap_alloc(p, blk.len() as u64, false)?;
            if at == 0 { return fail(p, ERROR_NOT_ENOUGH_MEMORY, 0); }
            copy_out(p, at, &blk)?;
            with(p, |s| s.env_blocks.push(at));
            put64(p, a[0], at)?;
            ok_clear(p, 1)
        }
        "DestroyEnvironmentBlock" => {
            if a[0] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let owned = with(p, |s| match s.env_blocks.iter().position(|&v| v == a[0]) {
                Some(i) => { s.env_blocks.swap_remove(i); true }
                None => false,
            });
            if owned && heap_free(p, a[0]) { ok_clear(p, 1) } else { fail(p, ERROR_INVALID_PARAMETER, 0) }
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// ---- Process Status API (psapi.dll) --------------------------------------------------------------

fn encode_process_memory_counters(cb: u32, faults: u32, working_set: u64) -> Option<Vec<u8>> {
    if cb < 72 { return None; }
    let out_sz = if cb >= 80 { 80 } else { 72 };
    let mut b = vec![0u8; out_sz];
    b[0..4].copy_from_slice(&(out_sz as u32).to_le_bytes());
    b[4..8].copy_from_slice(&faults.to_le_bytes());
    b[8..16].copy_from_slice(&working_set.to_le_bytes());
    b[16..24].copy_from_slice(&working_set.to_le_bytes());
    b[56..64].copy_from_slice(&working_set.to_le_bytes());
    b[64..72].copy_from_slice(&working_set.to_le_bytes());
    if out_sz == 80 {
        b[72..80].copy_from_slice(&working_set.to_le_bytes());
    }
    Some(b)
}

fn get_process_memory_info(p: &Process, process: u64, out: u64, cb: u32) -> Result<u64, i64> {
    if process != u64::MAX { return fail(p, ERROR_INVALID_HANDLE, 0); }
    if out == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
    let working_set = p.space.lock().resident.saturating_mul(4096);
    let faults = p.fault_count.load(core::sync::atomic::Ordering::Relaxed) as u32;
    let Some(buf) = encode_process_memory_counters(cb, faults, working_set) else {
        return fail(p, ERROR_INSUFFICIENT_BUFFER, 0);
    };
    copy_out(p, out, &buf)?;
    ok_clear(p, 1)
}

fn resolve_module_win_path(p: &Process, hmod: u64) -> Option<String> {
    if hmod == 0 || hmod == with(p, |s| s.image_base) {
        return Some(with(p, |s| s.module_path.clone()));
    }
    if let Some(path) = with(p, |s| s.libraries.iter().find(|l| l.base == hmod).map(|l| l.path.clone())) {
        return Some(to_win(&path));
    }
    if hmod==KERNELBASE_MODULE {return Some(String::from("C:\\Windows\\System32\\kernelbase.dll"));}
    module_group(hmod).map(|g| format!("C:\\Windows\\System32\\{}.dll", g))
}

// exports:psapi
fn psapi(p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "GetProcessMemoryInfo" => {
            get_process_memory_info(p, a[0], a[1], a[2] as u32)
        }
        "EnumProcesses" => {
            if a[2] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let max_count = (a[1] as u32 as usize) / 4;
            let pids: Vec<u32> = crate::process::list().into_iter()
                .filter(|info| !info.exited)
                .map(|info| info.pid as u32)
                .collect();
            let count = pids.len().min(max_count);
            if a[0] != 0 && count > 0 {
                let mut bytes = Vec::with_capacity(count * 4);
                for pid in &pids[..count] { bytes.extend_from_slice(&pid.to_le_bytes()); }
                copy_out(p, a[0], &bytes)?;
            }
            put32(p, a[2], (count * 4) as u32)?;
            ok_clear(p, 1)
        }
        "EnumProcessModules" => {
            if a[0] != u64::MAX { return fail(p, ERROR_INVALID_HANDLE, 0); }
            if a[3] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let mods = with(p, |s| {
                let mut v = vec![s.image_base];
                v.extend(s.libraries.iter().map(|l| l.base));
                v
            });
            let needed = (mods.len() * 8) as u32;
            put32(p, a[3], needed)?;
            let max_count = (a[2] as u32 as usize) / 8;
            let count = mods.len().min(max_count);
            if a[1] != 0 && count > 0 {
                let mut bytes = Vec::with_capacity(count * 8);
                for &m in &mods[..count] { bytes.extend_from_slice(&m.to_le_bytes()); }
                copy_out(p, a[1], &bytes)?;
            }
            ok_clear(p, 1)
        }
        "GetModuleFileNameExA" | "GetModuleFileNameExW" | "GetModuleBaseNameA" | "GetModuleBaseNameW" => {
            if a[0] != u64::MAX { return fail(p, ERROR_INVALID_HANDLE, 0); }
            if a[2] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let cap = a[3] as u32 as u64;
            if cap == 0 { return fail(p, ERROR_INSUFFICIENT_BUFFER, 0); }
            let Some(full) = resolve_module_win_path(p, a[1]) else {
                return fail(p, ERROR_INVALID_HANDLE, 0);
            };
            let text = if name.starts_with("GetModuleBaseName") {
                full.rsplit(['\\', '/']).next().unwrap_or(&full)
            } else {
                full.as_str()
            };
            let wide = name.ends_with('W');
            match put_str(p, a[2], cap, text, wide)? {
                Ok(n) => ok_clear(p, n),
                Err(_) => {
                    let mut bytes: Vec<u8> = if wide {
                        text.encode_utf16().take((cap - 1) as usize).flat_map(|u| u.to_le_bytes()).collect()
                    } else {
                        text.as_bytes().iter().copied().take((cap - 1) as usize).collect()
                    };
                    bytes.push(0);
                    if wide { bytes.push(0); }
                    copy_out(p, a[2], &bytes)?;
                    ok_clear(p, cap - 1)
                }
            }
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// ---- Crypto API (crypt32.dll) --------------------------------------------------------------------

const DPAPI_MAGIC: &[u8; 8] = b"HKDPAPI1";
const DPAPI_HDR_LEN: usize = 32;
const DPAPI_TAG_LEN: usize = 32;
const DPAPI_OVERHEAD: usize = DPAPI_HDR_LEN + DPAPI_TAG_LEN;
const DPAPI_MAX_BYTES: usize = 16 * 1024 * 1024;
const CRYPTPROTECT_LOCAL_MACHINE: u32 = 0x4;
const ERROR_INVALID_DATA: u32 = 13;

fn dpapi_derive_key(flags: u32, uid: u32, entropy: &[u8]) -> [u8; 32] {
    let mut material = Vec::with_capacity(20 + entropy.len());
    material.extend_from_slice(b"HKOS-DPAPI-LOCAL");
    if flags & CRYPTPROTECT_LOCAL_MACHINE == 0 {
        material.extend_from_slice(&uid.to_le_bytes());
    } else {
        material.extend_from_slice(b"MACH");
    }
    material.extend_from_slice(entropy);
    hkos_kernel::crypto::sha256(&material)
}

fn dpapi_xor_stream(key: &[u8; 32], nonce: &[u8; 16], data: &mut [u8]) {
    let mut msg = [0u8; 27];
    msg[0..3].copy_from_slice(b"enc");
    msg[3..19].copy_from_slice(nonce);
    for (idx, chunk) in data.chunks_mut(32).enumerate() {
        msg[19..27].copy_from_slice(&(idx as u64).to_le_bytes());
        let ks = hkos_kernel::crypto::hmac_sha256(key, &msg);
        for (b, k) in chunk.iter_mut().zip(ks.iter()) { *b ^= *k; }
    }
}

fn dpapi_mac(key: &[u8; 32], header: &[u8], ct: &[u8]) -> [u8; 32] {
    let mut msg = Vec::with_capacity(3 + header.len() + ct.len());
    msg.extend_from_slice(b"mac");
    msg.extend_from_slice(header);
    msg.extend_from_slice(ct);
    hkos_kernel::crypto::hmac_sha256(key, &msg)
}

fn dpapi_seal(key: &[u8; 32], flags: u32, uid: u32, nonce: &[u8; 16], plaintext: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(DPAPI_OVERHEAD + plaintext.len());
    out.extend_from_slice(DPAPI_MAGIC);
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&uid.to_le_bytes());
    out.extend_from_slice(nonce);
    out.extend_from_slice(&[0u8; DPAPI_TAG_LEN]);
    out.extend_from_slice(plaintext);
    let (hdr, rest) = out.split_at_mut(DPAPI_HDR_LEN);
    let (tag_slot, ct) = rest.split_at_mut(DPAPI_TAG_LEN);
    dpapi_xor_stream(key, nonce, ct);
    let tag = dpapi_mac(key, hdr, ct);
    tag_slot.copy_from_slice(&tag);
    out
}

fn dpapi_unseal(key: &[u8; 32], caller_uid: u32, blob: &[u8]) -> Result<Vec<u8>, u32> {
    if blob.len() < DPAPI_OVERHEAD || &blob[0..8] != DPAPI_MAGIC {
        return Err(ERROR_INVALID_DATA);
    }
    let flags = u32::from_le_bytes(blob[8..12].try_into().unwrap());
    let uid = u32::from_le_bytes(blob[12..16].try_into().unwrap());
    if flags & CRYPTPROTECT_LOCAL_MACHINE == 0 && uid != caller_uid {
        return Err(ERROR_ACCESS_DENIED);
    }
    let nonce: [u8; 16] = blob[16..32].try_into().unwrap();
    let tag = &blob[32..64];
    let ct = &blob[64..];
    let expected = dpapi_mac(key, &blob[0..DPAPI_HDR_LEN], ct);
    if !hkos_kernel::crypto::ct_eq(tag, &expected) {
        return Err(ERROR_INVALID_DATA);
    }
    let mut pt = ct.to_vec();
    dpapi_xor_stream(key, &nonce, &mut pt);
    Ok(pt)
}

fn read_data_blob(p: &Process, ptr: u64, max_len: usize) -> Result<Result<Vec<u8>, u32>, i64> {
    let cb = get32(p, ptr)? as usize;
    let pb = get64(p, ptr + 8)?;
    if cb > max_len || (cb > 0 && pb == 0) {
        return Ok(Err(ERROR_INVALID_PARAMETER));
    }
    if cb == 0 { return Ok(Ok(Vec::new())); }
    Ok(Ok(copy_in(p, pb, cb as u64)?))
}

fn write_data_blob(p: &Process, ptr: u64, data: &[u8]) -> Result<Result<(), u32>, i64> {
    let out_ptr = heap_alloc(p, data.len().max(1) as u64, false)?;
    if out_ptr == 0 { return Ok(Err(ERROR_NOT_ENOUGH_MEMORY)); }
    if !data.is_empty() { copy_out(p, out_ptr, data)?; }
    put32(p, ptr, data.len() as u32)?;
    put64(p, ptr + 8, out_ptr)?;
    Ok(Ok(()))
}

// exports:crypt32
fn crypt32(p: &Arc<Process>, f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "WinVerifyTrust" => {
            // HKOS has no Authenticode trust provider. A missing provider is
            // an explicit trust failure, including when a file exists locally.
            if a[1]==0 || a[2]==0 {return Ok(E_INVALIDARG as u64);}
            Ok(0x800b0001) // TRUST_E_PROVIDER_UNKNOWN
        }
        "CryptProtectData" => {
            let out_blob_ptr = arg(p, f, 6)?;
            if a[0] == 0 || out_blob_ptr == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let pt = match read_data_blob(p, a[0], DPAPI_MAX_BYTES)? {
                Ok(v) => v,
                Err(e) => return fail(p, e, 0),
            };
            let entropy = if a[2] != 0 {
                match read_data_blob(p, a[2], 65536)? {
                    Ok(v) => v,
                    Err(e) => return fail(p, e, 0),
                }
            } else { Vec::new() };
            let flags = arg(p, f, 5)? as u32;
            let mut nonce = [0u8; 16];
            if crate::random::fill(&mut nonce).is_err() {
                return fail(p, 31, 0);
            }
            let key = dpapi_derive_key(flags, p.uid, &entropy);
            let sealed = dpapi_seal(&key, flags, p.uid, &nonce, &pt);
            match write_data_blob(p, out_blob_ptr, &sealed)? {
                Ok(()) => ok_clear(p, 1),
                Err(e) => fail(p, e, 0),
            }
        }
        "CryptUnprotectData" => {
            let out_blob_ptr = arg(p, f, 6)?;
            if a[0] == 0 || out_blob_ptr == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            if a[1] != 0 { put64(p, a[1], 0)?; }
            let blob = match read_data_blob(p, a[0], DPAPI_MAX_BYTES + DPAPI_OVERHEAD)? {
                Ok(v) => v,
                Err(e) => return fail(p, e, 0),
            };
            if blob.len() < DPAPI_OVERHEAD { return fail(p, ERROR_INVALID_DATA, 0); }
            let flags = u32::from_le_bytes(blob[8..12].try_into().unwrap());
            let entropy = if a[2] != 0 {
                match read_data_blob(p, a[2], 65536)? {
                    Ok(v) => v,
                    Err(e) => return fail(p, e, 0),
                }
            } else { Vec::new() };
            let key = dpapi_derive_key(flags, p.uid, &entropy);
            let pt = match dpapi_unseal(&key, p.uid, &blob) {
                Ok(v) => v,
                Err(e) => return fail(p, e, 0),
            };
            match write_data_blob(p, out_blob_ptr, &pt)? {
                Ok(()) => ok_clear(p, 1),
                Err(e) => fail(p, e, 0),
            }
        }
        "CertOpenSystemStoreA" | "CertOpenSystemStoreW" => {
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let store_name = cstr(p, a[1], name.ends_with('W'))?;
            if store_name.is_empty() { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let handle = with(p, |s| {
                if s.cert_stores.len() >= 256 { return Err(ERROR_NOT_ENOUGH_MEMORY); }
                let h = s.next_cert_store;
                s.next_cert_store = h.checked_add(4).filter(|v| *v < 0xB000_0000).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
                s.cert_stores.insert(h, store_name);
                Ok(h)
            });
            match handle {
                Ok(h) => ok_clear(p, h),
                Err(e) => fail(p, e, 0),
            }
        }
        "CertCloseStore" => {
            if with(p, |s| s.cert_stores.remove(&a[0]).is_some()) {
                ok_clear(p, 1)
            } else {
                fail(p, ERROR_INVALID_HANDLE, 0)
            }
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// ---- Wave 14: dbghelp, secur32, dnsapi, dwmapi, uxtheme --------------------

// exports:dbghelp
fn dbghelp(p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "SymInitialize" => {
            if a[0] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            with(p, |s| s.sym_initialized = true);
            ok_clear(p, 1)
        }
        "SymCleanup" => {
            if a[0] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            if with(p, |s| core::mem::replace(&mut s.sym_initialized, false)) {
                ok_clear(p, 1)
            } else {
                fail(p, ERROR_INVALID_HANDLE, 0)
            }
        }
        "SymSetOptions" => {
            let opts = a[0] as u32;
            with(p, |s| s.sym_options = opts);
            ok_clear(p, opts as u64)
        }
        "SymGetOptions" => {
            let opts = with(p, |s| s.sym_options);
            ok_clear(p, opts as u64)
        }
        "SymFromAddr" => {
            if a[0] == 0 || a[3] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            fail(p, ERROR_CALL_NOT_IMPLEMENTED, 0)
        }
        "MiniDumpWriteDump" => fail(p, ERROR_CALL_NOT_IMPLEMENTED, 0),
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

fn format_extended_user_name(uid: u32, fmt: u32) -> Option<String> {
    let user = if uid == 0 { "root" } else { "user" };
    Some(match fmt {
        1 => format!("CN={user},CN=Users,DC=hkos,DC=local"), // NameFullyQualifiedDN
        2 => format!("HKOS\\{user}"),                         // NameSamCompatible
        3 => String::from(user),                              // NameDisplay
        7 => format!("hkos.local/Users/{user}"),              // NameCanonical
        8 => format!("{user}@hkos.local"),                    // NameUserPrincipal
        9 => format!("hkos.local/Users\n{user}"),             // NameCanonicalEx
        12 => format!("hkos.local\\{user}"),                  // NameDnsDomain
        _ => return None,
    })
}

// exports:secur32
fn secur32(p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "GetUserNameExA" | "GetUserNameExW" => {
            let wide = name.ends_with('W');
            if a[2] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let Some(formatted) = format_extended_user_name(p.uid, a[0] as u32) else {
                return fail(p, ERROR_INVALID_PARAMETER, 0);
            };
            let cap = get32(p, a[2])? as u64;
            if a[1] == 0 {
                if cap != 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
                let need = if wide { formatted.encode_utf16().count() + 1 } else { formatted.len() + 1 };
                put32(p, a[2], need as u32)?;
                return fail(p, ERROR_MORE_DATA, 0);
            }
            match put_str(p, a[1], cap, &formatted, wide)? {
                Ok(n) => { put32(p, a[2], n as u32)?; ok_clear(p, 1) }
                Err(need) => { put32(p, a[2], need as u32)?; fail(p, ERROR_MORE_DATA, 0) }
            }
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

fn build_dns_record_buf(name: &str, wide: bool, rtype: u16, data: &[u8], base_ptr: u64) -> Vec<u8> {
    let hdr_sz = 64usize;
    let name_bytes: Vec<u8> = if wide {
        let mut v: Vec<u8> = name.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        v.extend_from_slice(&[0, 0]);
        v
    } else {
        let mut v = name.as_bytes().to_vec();
        v.push(0);
        v
    };
    let mut buf = vec![0u8; hdr_sz + name_bytes.len()];
    let flags: u32 = 1 | if wide { 0x08 } else { 0x10 }; // DnsSectionAnswer | CharSet
    buf[8..16].copy_from_slice(&(base_ptr + hdr_sz as u64).to_le_bytes()); // pName
    buf[16..18].copy_from_slice(&rtype.to_le_bytes()); // wType
    buf[18..20].copy_from_slice(&(data.len() as u16).to_le_bytes()); // wDataLength
    buf[20..24].copy_from_slice(&flags.to_le_bytes()); // Flags.DW
    buf[24..28].copy_from_slice(&60u32.to_le_bytes()); // dwTtl
    let copy_len = data.len().min(32);
    buf[32..32 + copy_len].copy_from_slice(&data[..copy_len]);
    buf[hdr_sz..].copy_from_slice(&name_bytes);
    buf
}

// exports:dnsapi
fn dnsapi(p: &Arc<Process>, f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "DnsQuery_A" | "DnsQuery_W" => {
            let wide = name.ends_with('W');
            let pp_res = arg(p, f, 4)?;
            if a[0] == 0 || pp_res == 0 { return fail(p, ERROR_INVALID_PARAMETER, ERROR_INVALID_PARAMETER as u64); }
            put64(p, pp_res, 0)?;
            let qname = cstr(p, a[0], wide)?;
            if qname.is_empty() { return fail(p, ERROR_INVALID_PARAMETER, ERROR_INVALID_PARAMETER as u64); }
            let rtype = a[1] as u16;
            let rdata: Vec<u8> = match rtype {
                DNS_TYPE_A => {
                    if qname.eq_ignore_ascii_case("localhost") {
                        vec![127, 0, 0, 1]
                    } else if let Some(ip4) = wsa_parse_ipv4(&qname) {
                        ip4.to_vec()
                    } else {
                        match crate::net::resolve(&qname) {
                            Ok(ip4) => ip4.to_vec(),
                            Err(_) => return fail(p, DNS_ERROR_RCODE_NAME_ERROR, DNS_ERROR_RCODE_NAME_ERROR as u64),
                        }
                    }
                }
                DNS_TYPE_AAAA => {
                    if qname.eq_ignore_ascii_case("localhost") {
                        vec![0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]
                    } else {
                        match crate::net::resolve6(&qname) {
                            Ok(ip6) => ip6.to_vec(),
                            Err(_) => return fail(p, DNS_ERROR_RCODE_NAME_ERROR, DNS_ERROR_RCODE_NAME_ERROR as u64),
                        }
                    }
                }
                _ => return fail(p, DNS_ERROR_RCODE_NAME_ERROR, DNS_ERROR_RCODE_NAME_ERROR as u64),
            };
            let total_len = 64 + if wide { (qname.encode_utf16().count() + 1) * 2 } else { qname.len() + 1 };
            let ptr = heap_alloc(p, total_len as u64, true)?;
            let buf = build_dns_record_buf(&qname, wide, rtype, &rdata, ptr);
            if let Err(e) = copy_out(p, ptr, &buf) {
                heap_free(p, ptr);
                return Err(e);
            }
            put64(p, pp_res, ptr)?;
            ok_clear(p, 0)
        }
        "DnsRecordListFree" => {
            let mut cur = a[0];
            for _ in 0..64 {
                if cur == 0 { break; }
                let next = get64(p, cur)?;
                heap_free(p, cur);
                cur = next;
            }
            ok_clear(p, 0)
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

fn dwm_default_attr(attr: u32) -> Option<[u8; 4]> {
    match attr {
        1 => Some(1u32.to_le_bytes()),       // DWMWA_NCRENDERING_ENABLED
        14 => Some(0u32.to_le_bytes()),      // DWMWA_CLOAKED
        19 | 20 => Some(0u32.to_le_bytes()), // DWMWA_USE_IMMERSIVE_DARK_MODE
        33 => Some(0u32.to_le_bytes()),      // DWMWA_WINDOW_CORNER_PREFERENCE
        _ => None,
    }
}

// exports:dwmapi
fn dwmapi(p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "DwmGetColorizationColor" => {
            if a[0]==0 || a[1]==0 {return Ok(E_INVALIDARG as u64);}
            let color=crate::ui::kit::active_colors().accent;
            put32(p,a[0],0xff000000 | color)?;
            put32(p,a[1],1)?;
            Ok(S_OK)
        }
        "DwmIsCompositionEnabled" => {
            if a[0] == 0 { return Ok(E_INVALIDARG as u64); }
            put32(p, a[0], 1)?;
            ok_clear(p, S_OK)
        }
        "DwmGetWindowAttribute" => {
            let hwnd = a[0];
            let attr = a[1] as u32;
            let pv = a[2];
            let cb = a[3] as u32 as usize;
            if hwnd == 0 || pv == 0 || cb == 0 { return Ok(E_INVALIDARG as u64); }
            if let Some(val) = with(p, |s| s.dwm_attrs.get(&(hwnd, attr)).cloned()) {
                if cb < val.len() { return Ok(E_INVALIDARG as u64); }
                copy_out(p, pv, &val)?;
                return ok_clear(p, S_OK);
            }
            if attr == 9 { // DWMWA_EXTENDED_FRAME_BOUNDS (RECT)
                if cb < 16 { return Ok(E_INVALIDARG as u64); }
                let rect = with(p, |s| s.gui.wins.get(&hwnd).map(|w| [w.x, w.y, w.x + w.w, w.y + w.h]).unwrap_or([0, 0, 0, 0]));
                let mut b = [0u8; 16];
                for (i, v) in rect.iter().enumerate() { b[i * 4..(i + 1) * 4].copy_from_slice(&v.to_le_bytes()); }
                copy_out(p, pv, &b)?;
                return ok_clear(p, S_OK);
            }
            if let Some(def) = dwm_default_attr(attr) {
                if cb < 4 { return Ok(E_INVALIDARG as u64); }
                copy_out(p, pv, &def)?;
                return ok_clear(p, S_OK);
            }
            Ok(E_NOTIMPL as u64)
        }
        "DwmSetWindowAttribute" => {
            let hwnd = a[0];
            let attr = a[1] as u32;
            let pv = a[2];
            let cb = a[3] as u32 as usize;
            if hwnd == 0 || pv == 0 || cb == 0 || cb > 64 { return Ok(E_INVALIDARG as u64); }
            let val = copy_in(p, pv, cb as u64)?;
            let stored = with(p, |s| {
                if !s.dwm_attrs.contains_key(&(hwnd, attr)) && s.dwm_attrs.len() >= 256 { return false; }
                s.dwm_attrs.insert((hwnd, attr), val);
                true
            });
            if !stored { return Ok(E_INVALIDARG as u64); }
            ok_clear(p, S_OK)
        }
        "DwmFlush" => ok_clear(p, S_OK),
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// exports:uxtheme
fn uxtheme(p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "IsThemeActive" | "IsAppThemed" => ok_clear(p, 1),
        "OpenThemeData" => {
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let cls = cstr_w(p, a[1])?;
            if cls.is_empty() { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let handle = with(p, |s| {
                if s.themes.len() >= 256 { return Err(ERROR_NOT_ENOUGH_MEMORY); }
                let h = s.next_theme;
                s.next_theme = h.checked_add(4).filter(|v| *v < 0xC000_0000).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
                s.themes.insert(h, cls);
                Ok(h)
            });
            match handle {
                Ok(h) => ok_clear(p, h),
                Err(e) => fail(p, e, 0),
            }
        }
        "CloseThemeData" => {
            if a[0] != 0 && with(p, |s| s.themes.remove(&a[0]).is_some()) {
                ok_clear(p, S_OK)
            } else {
                Ok(E_HANDLE)
            }
        }
        "SetWindowTheme" => {
            if a[0] == 0 { return Ok(E_HANDLE); }
            if a[1] != 0 { let _ = cstr_w(p, a[1])?; }
            if a[2] != 0 { let _ = cstr_w(p, a[2])?; }
            ok_clear(p, S_OK)
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

/// Parse an `http://` or `https://` URL into `(is_https, host, port, path)`.
fn parse_http_url(url: &str) -> Option<(bool, String, u16, String)> {
    let (is_https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return None;
    };
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() { return None; }
    let (host, port) = if let Some((h, p_str)) = authority.rsplit_once(':') {
        if h.is_empty() { return None; }
        let port = p_str.parse::<u16>().ok()?;
        if port == 0 { return None; }
        (String::from(h), port)
    } else {
        (String::from(authority), if is_https { 443 } else { 80 })
    };
    Some((is_https, host, port, String::from(path)))
}

/// Format an HTTP/1.1 request buffer for WinHTTP/WinINet.
fn build_http_request_bytes(verb: &str, host: &str, port: u16, path: &str, headers: &[u8], body: &[u8]) -> Vec<u8> {
    let v = if verb.is_empty() { "GET" } else { verb };
    let p = if path.is_empty() { "/" } else { path };
    let mut out = format!("{v} {p} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n").into_bytes();
    if !headers.is_empty() {
        out.extend_from_slice(headers);
        if !headers.ends_with(b"\r\n") { out.extend_from_slice(b"\r\n"); }
    }
    if !body.is_empty() {
        out.extend_from_slice(format!("Content-Length: {}\r\n", body.len()).as_bytes());
    }
    out.extend_from_slice(b"\r\n");
    out.extend_from_slice(body);
    out
}

fn alloc_net_handle(p: &Process, hobj: WinNetHandle) -> Result<u64, u32> {
    with(p, |s| {
        if s.net_handles.len() >= 256 { return Err(ERROR_NOT_ENOUGH_MEMORY); }
        let h = s.next_net_handle;
        s.next_net_handle = h.checked_add(4).filter(|v| *v < 0xE000_0000).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        s.net_handles.insert(h, hobj);
        Ok(h)
    })
}

fn close_net_handle(p: &Process, h: u64) -> bool {
    h != 0 && with(p, |s| s.net_handles.remove(&h).is_some())
}

// exports:winhttp
fn winhttp(p: &Arc<Process>, f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    const ERROR_WINHTTP_CANNOT_CONNECT: u32 = 12029;
    const ERROR_WINHTTP_INCORRECT_HANDLE_STATE: u32 = 12019;
    Some((|| -> Result<u64, i64> { match name {
        "WinHttpOpen" => {
            let agent = if a[0] != 0 { cstr_w(p, a[0])? } else { String::new() };
            match alloc_net_handle(p, WinNetHandle::HttpSession { agent }) {
                Ok(h) => ok_clear(p, h),
                Err(e) => fail(p, e, 0),
            }
        }
        "WinHttpConnect" => {
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let host = cstr_w(p, a[1])?;
            if host.is_empty() { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let valid = with(p, |s| matches!(s.net_handles.get(&a[0]), Some(WinNetHandle::HttpSession { .. })));
            if !valid { return fail(p, ERROR_INVALID_HANDLE, 0); }
            let port = if a[2] == 0 { 80 } else { a[2] as u16 };
            match alloc_net_handle(p, WinNetHandle::HttpConnect { host, port }) {
                Ok(h) => ok_clear(p, h),
                Err(e) => fail(p, e, 0),
            }
        }
        "WinHttpOpenRequest" => {
            let Some((host, port)) = with(p, |s| match s.net_handles.get(&a[0]) {
                Some(WinNetHandle::HttpConnect { host, port }) => Some((host.clone(), *port)),
                _ => None,
            }) else {
                return fail(p, ERROR_INVALID_HANDLE, 0);
            };
            let verb = if a[1] != 0 { cstr_w(p, a[1])? } else { String::from("GET") };
            let path = if a[2] != 0 { cstr_w(p, a[2])? } else { String::from("/") };
            match alloc_net_handle(p, WinNetHandle::HttpRequest {
                host, port, verb, path, headers: Vec::new(), body: Vec::new(),
                response: Vec::new(), pos: 0, sent: false, received: false,
            }) {
                Ok(h) => ok_clear(p, h),
                Err(e) => fail(p, e, 0),
            }
        }
        "WinHttpSendRequest" => {
            let hdr_bytes = if a[1] != 0 {
                let s = cstr_w(p, a[1])?;
                s.into_bytes()
            } else {
                Vec::new()
            };
            let opt_len = arg(p, f, 4)? as u32 as u64;
            let body = if a[3] != 0 && opt_len > 0 { copy_in(p, a[3], opt_len.min(1 << 20))? } else { Vec::new() };
            let found = with(p, |s| {
                let Some(WinNetHandle::HttpRequest { host, port, verb, path, headers, body: rbody, sent, .. }) = s.net_handles.get_mut(&a[0]) else {
                    return false;
                };
                *headers = hdr_bytes;
                *rbody = body;
                let _req = build_http_request_bytes(verb, host, *port, path, headers, rbody);
                *sent = true;
                true
            });
            if !found { return fail(p, ERROR_INVALID_HANDLE, 0); }
            fail(p, ERROR_WINHTTP_CANNOT_CONNECT, 0)
        }
        "WinHttpReceiveResponse" => {
            let res = with(p, |s| {
                let Some(WinNetHandle::HttpRequest { sent, received, .. }) = s.net_handles.get_mut(&a[0]) else {
                    return Err(ERROR_INVALID_HANDLE);
                };
                if !*sent { return Err(ERROR_WINHTTP_INCORRECT_HANDLE_STATE); }
                *received = true;
                Ok(())
            });
            match res {
                Ok(()) => ok_clear(p, 1),
                Err(e) => fail(p, e, 0),
            }
        }
        "WinHttpReadData" => {
            let to_read = (a[2] as u32 as usize).min(1 << 20);
            if a[3] == 0 || (to_read > 0 && a[1] == 0) { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let res = with(p, |s| {
                let Some(WinNetHandle::HttpRequest { received, response, pos, .. }) = s.net_handles.get_mut(&a[0]) else {
                    return Err(ERROR_INVALID_HANDLE);
                };
                if !*received { return Err(ERROR_WINHTTP_INCORRECT_HANDLE_STATE); }
                let avail = response.len().saturating_sub(*pos);
                let n = avail.min(to_read);
                let chunk = response[*pos..*pos + n].to_vec();
                *pos += n;
                Ok(chunk)
            });
            match res {
                Ok(chunk) => {
                    if !chunk.is_empty() { copy_out(p, a[1], &chunk)?; }
                    put32(p, a[3], chunk.len() as u32)?;
                    ok_clear(p, 1)
                }
                Err(e) => fail(p, e, 0),
            }
        }
        "WinHttpCloseHandle" => {
            if close_net_handle(p, a[0]) { ok_clear(p, 1) } else { fail(p, ERROR_INVALID_HANDLE, 0) }
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// exports:wininet
fn unsupported_ws2_export(name: &str) -> bool {
    matches!(name,
        "WSACloseEvent" | "WSACreateEvent" | "WSAEnumNetworkEvents" | "WSAEventSelect"
        | "WSARecv" | "WSARecvFrom" | "WSASendTo" | "WSAWaitForMultipleEvents"
        | "__WSAFDIsSet" | "gethostname" | "getnameinfo" | "getpeername"
        | "getsockname" | "shutdown"
    )
}

fn unsupported_wininet_export(name: &str) -> bool {
    matches!(name,
        "HttpAddRequestHeadersW" | "HttpOpenRequestW" | "HttpQueryInfoW" | "HttpSendRequestW"
        | "InternetConnectW" | "InternetCrackUrlW" | "InternetQueryDataAvailable"
        | "InternetSetOptionW"
    )
}

fn unsupported_kernel32_export(name: &str) -> bool {
    matches!(name,
        "CreateTimerQueueTimer" | "DeleteTimerQueueTimer"
        | "EnumResourceLanguagesA" | "EnumSystemLocalesA"
        | "GetProcessWorkingSetSize"
        | "GetThreadContext" | "GetThreadTimes"
        | "OpenThread" | "RevertToSelf"
        | "SetKernelObjectSecurity" | "SetNamedPipeHandleState" | "SetThreadContext" | "SetThreadToken" | "Beep"
        | "TerminateThread" | "TransactNamedPipe"
    )
}

fn wininet(p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    const ERROR_INTERNET_UNRECOGNIZED_SCHEME: u32 = 12006;
    const ERROR_INTERNET_CANNOT_CONNECT: u32 = 12029;
    let w = name.ends_with('W');
    Some((|| -> Result<u64, i64> { match name {
        "InternetOpenA" | "InternetOpenW" => {
            let agent = if a[0] != 0 { cstr(p, a[0], w)? } else { String::new() };
            match alloc_net_handle(p, WinNetHandle::InetSession { agent }) {
                Ok(h) => ok_clear(p, h),
                Err(e) => fail(p, e, 0),
            }
        }
        "InternetOpenUrlA" | "InternetOpenUrlW" => {
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let valid = with(p, |s| matches!(s.net_handles.get(&a[0]), Some(WinNetHandle::InetSession { .. })));
            if !valid { return fail(p, ERROR_INVALID_HANDLE, 0); }
            let url = cstr(p, a[1], w)?;
            let Some((_, _host, _port, _path)) = parse_http_url(&url) else {
                return fail(p, ERROR_INTERNET_UNRECOGNIZED_SCHEME, 0);
            };
            fail(p, ERROR_INTERNET_CANNOT_CONNECT, 0)
        }
        "InternetReadFile" => {
            let to_read = (a[2] as u32 as usize).min(1 << 20);
            if a[3] == 0 || (to_read > 0 && a[1] == 0) { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let res = with(p, |s| {
                let Some(WinNetHandle::InetUrl { response, pos, .. }) = s.net_handles.get_mut(&a[0]) else {
                    return Err(ERROR_INVALID_HANDLE);
                };
                let n = response.len().saturating_sub(*pos).min(to_read);
                let chunk = response[*pos..*pos + n].to_vec();
                *pos += n;
                Ok(chunk)
            });
            match res {
                Ok(chunk) => {
                    if !chunk.is_empty() { copy_out(p, a[1], &chunk)?; }
                    put32(p, a[3], chunk.len() as u32)?;
                    ok_clear(p, 1)
                }
                Err(e) => fail(p, e, 0),
            }
        }
        "InternetCloseHandle" => {
            if close_net_handle(p, a[0]) { ok_clear(p, 1) } else { fail(p, ERROR_INVALID_HANDLE, 0) }
        }
        name if unsupported_wininet_export(name) => Err(i64::MIN),
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

fn powrprof_info_bytes(level: u32, ncpus: u32) -> Option<Vec<u8>> {
    match level {
        4 => { // SystemBatteryState (32 bytes)
            let mut b = vec![0u8; 32];
            b[0] = 1; // AcOnLine = TRUE
            Some(b)
        }
        5 => { // SystemPowerInformation (16 bytes)
            let mut b = vec![0u8; 16];
            b[0..4].copy_from_slice(&100u32.to_le_bytes()); // MaxIdlenessAllowed
            Some(b)
        }
        11 => { // ProcessorInformation (24 bytes per CPU)
            let count = ncpus.max(1) as usize;
            let mut b = vec![0u8; count * 24];
            for i in 0..count {
                let off = i * 24;
                b[off..off + 4].copy_from_slice(&(i as u32).to_le_bytes());
                b[off + 4..off + 8].copy_from_slice(&2400u32.to_le_bytes());
                b[off + 8..off + 12].copy_from_slice(&2400u32.to_le_bytes());
                b[off + 12..off + 16].copy_from_slice(&2400u32.to_le_bytes());
                b[off + 16..off + 20].copy_from_slice(&1u32.to_le_bytes());
            }
            Some(b)
        }
        12 => { // SystemPowerCapabilities (76 bytes)
            let mut b = vec![0u8; 76];
            b[0] = 1; // PowerButtonPresent
            b[7] = 1; // SystemS5
            Some(b)
        }
        _ => None,
    }
}

// exports:powrprof
fn powrprof(p: &Arc<Process>, f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "CallNtPowerInformation" => {
            let level = a[0] as u32;
            let out_ptr = a[3];
            let out_len = arg(p, f, 4)? as u32 as usize;
            let (_, ncpus) = online_cpu_mask();
            let Some(data) = powrprof_info_bytes(level, ncpus) else {
                return Ok(STATUS_NOT_IMPLEMENTED as u64);
            };
            if out_len < data.len() { return Ok(STATUS_BUFFER_TOO_SMALL as u64); }
            if out_ptr == 0 { return Ok(STATUS_INVALID_PARAMETER as u64); }
            copy_out(p, out_ptr, &data)?;
            Ok(STATUS_SUCCESS as u64)
        }
        "PowerDeterminePlatformRole" => Ok(1), // PlatformRoleDesktop
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

fn hid_guid_bytes() -> [u8; 16] {
    // {4D1E55B2-F16F-11CF-88CB-001111000030}
    [0xB2, 0x55, 0x1E, 0x4D, 0x6F, 0xF1, 0xCF, 0x11, 0x88, 0xCB, 0x00, 0x11, 0x11, 0x00, 0x00, 0x30]
}

// exports:hid
fn hid(p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "HidD_GetHidGuid" => {
            if a[0] != 0 { copy_out(p, a[0], &hid_guid_bytes())?; }
            Ok(0)
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// exports:winspool
fn winspool(p: &Arc<Process>, f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "EnumPrintersA" | "EnumPrintersW" => {
            let pcb_needed = arg(p, f, 5)?;
            let pc_returned = arg(p, f, 6)?;
            if pcb_needed != 0 { put32(p, pcb_needed, 0)?; }
            if pc_returned != 0 { put32(p, pc_returned, 0)?; }
            ok_clear(p, 1)
        }
        "GetDefaultPrinterA" | "GetDefaultPrinterW" => {
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            put32(p, a[1], 0)?;
            fail(p, ERROR_FILE_NOT_FOUND, 0)
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// exports:setupapi
fn setupapi(p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "SetupDiGetClassDevsA" | "SetupDiGetClassDevsW" => {
            let res = with(p, |s| {
                if s.devinfos.len() >= 256 { return Err(ERROR_NOT_ENOUGH_MEMORY); }
                let h = s.next_devinfo;
                s.next_devinfo = h.checked_add(4).filter(|v| *v < 0xE800_0000).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
                s.devinfos.insert(h);
                Ok(h)
            });
            match res {
                Ok(h) => ok_clear(p, h),
                Err(e) => fail(p, e, INVALID_HANDLE),
            }
        }
        "SetupDiDestroyDeviceInfoList" => {
            if a[0] != 0 && with(p, |s| s.devinfos.remove(&a[0])) {
                ok_clear(p, 1)
            } else {
                fail(p, ERROR_INVALID_HANDLE, 0)
            }
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

fn wts_encode_session_info(uid: u32, class: u32, wide: bool) -> Option<Vec<u8>> {
    let user = if uid == 0 { "root" } else { "user" };
    match class {
        4 => Some(1u32.to_le_bytes().to_vec()), // WTSSessionId
        5 => Some(if wide {
            user.encode_utf16().chain(core::iter::once(0)).flat_map(|u| u.to_le_bytes()).collect()
        } else {
            let mut b = user.as_bytes().to_vec(); b.push(0); b
        }),
        7 => Some(if wide {
            "HKOS".encode_utf16().chain(core::iter::once(0)).flat_map(|u| u.to_le_bytes()).collect()
        } else {
            b"HKOS\0".to_vec()
        }),
        8 => Some(0u32.to_le_bytes().to_vec()), // WTSConnectState = WTSActive
        10 => Some(if wide { vec![0, 0] } else { vec![0] }), // WTSClientName
        _ => None,
    }
}

// exports:wtsapi32
fn wtsapi32(p: &Arc<Process>, f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    let w = name.ends_with('W');
    Some((|| -> Result<u64, i64> { match name {
        "WTSQuerySessionInformationA" | "WTSQuerySessionInformationW" => {
            let pp_buf = a[3];
            let p_bytes = arg(p, f, 4)?;
            if pp_buf == 0 || p_bytes == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let Some(bytes) = wts_encode_session_info(p.uid, a[2] as u32, w) else {
                return fail(p, ERROR_NOT_SUPPORTED, 0);
            };
            let ptr = heap_alloc(p, bytes.len() as u64, false)?;
            if ptr == 0 { return fail(p, ERROR_NOT_ENOUGH_MEMORY, 0); }
            if let Err(e) = copy_out(p, ptr, &bytes) {
                heap_free(p, ptr);
                return Err(e);
            }
            put64(p, pp_buf, ptr)?;
            put32(p, p_bytes, bytes.len() as u32)?;
            ok_clear(p, 1)
        }
        "WTSFreeMemory" => {
            if a[0] != 0 { let _ = heap_free(p, a[0]); }
            Ok(0)
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

fn msimg32_dims_valid(w_dst: i32, h_dst: i32, w_src: i32, h_src: i32) -> bool {
    w_dst >= 0 && h_dst >= 0 && w_src >= 0 && h_src >= 0
}

// exports:msimg32
fn msimg32(p: &Arc<Process>, f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "AlphaBlend" | "TransparentBlt" => {
            let w_dst = a[3] as i32;
            let h_dst = arg(p, f, 4)? as i32;
            let w_src = arg(p, f, 8)? as i32;
            let h_src = arg(p, f, 9)? as i32;
            if a[0] == 0 || arg(p, f, 5)? == 0 || !msimg32_dims_valid(w_dst, h_dst, w_src, h_src) {
                return fail(p, ERROR_INVALID_PARAMETER, 0);
            }
            ok_clear(p, 1)
        }
        "GradientFill" => {
            let mode = arg(p, f, 5)? as u32;
            if a[0] == 0 || a[1] == 0 || a[3] == 0 || mode > 2 {
                return fail(p, ERROR_INVALID_PARAMETER, 0);
            }
            ok_clear(p, 1)
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// exports:rpcrt4
fn rpcrt4(p:&Process,name:&str,a:[u64;4])->Option<Result<u64,i64>> {
    match name {
        "UuidCreate" => {
            if a[0]==0 {return Some(Ok(87));}
            let mut guid=[0u8;16];
            if crate::random::fill(&mut guid).is_err() {return Some(Ok(1726));}
            guid[7]=(guid[7]&0x0f)|0x40;
            guid[8]=(guid[8]&0x3f)|0x80;
            Some(Ok(if copy_out(p,a[0],&guid).is_ok(){0}else{998}))
        }
        _=>None,
    }
}
// end exports

// exports:avrt
fn avrt(p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "AvSetMmThreadCharacteristicsW" => {
            if a[0] == 0 || a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let task = cstr_w(p, a[0])?;
            if task.is_empty() { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let res = with(p, |s| {
                if s.avrt_handles.len() >= 256 { return Err(ERROR_NOT_ENOUGH_MEMORY); }
                let h = s.next_avrt;
                s.next_avrt = h.checked_add(4).filter(|v| *v < 0xF000_0000).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
                s.avrt_handles.insert(h);
                Ok(h)
            });
            match res {
                Ok(h) => {
                    if get32(p, a[1])? == 0 { put32(p, a[1], 1)?; }
                    ok_clear(p, h)
                }
                Err(e) => fail(p, e, 0),
            }
        }
        "AvRevertMmThreadCharacteristics" => {
            if a[0] != 0 && with(p, |s| s.avrt_handles.remove(&a[0])) {
                ok_clear(p, 1)
            } else {
                fail(p, ERROR_INVALID_HANDLE, 0)
            }
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// exports:mscoree
fn mscoree(p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "CorExitProcess" => exit(p.clone(), (a[0] & 0xffff_ffff) as i64),
        "CLRCreateInstance" => {
            if a[2] != 0 { let _ = put64(p, a[2], 0); }
            Ok(E_NOTIMPL as u64)
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// Shared logical icon indexes for document, directory, application, archive.
const SHELL_LARGE:u64=0x53590000;
const SHELL_SMALL:u64=SHELL_LARGE+1;
fn shell_icon(index:u32)->u64 { 0x10000 + 32512 + index as u64 }
// exports:comctl32
fn comctl32(p: &Arc<Process>, f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "SetWindowSubclass" | "GetWindowSubclass" | "RemoveWindowSubclass" | "DefSubclassProc" => {
            let [h,proc,id,data]=a;
            if name=="DefSubclassProc" {
                let tid=sched::current_tid();
                let next=with(p,|s| s.conts.get(&tid)?.iter().rev().find_map(|c| match &c.finish {
                    Finish::Subclass { hwnd,wide,pending,.. } if *hwnd==h => Some((*wide,pending.clone())),
                    _=>None,
                }));
                let Some((wide,pending))=next else{return Ok(0)};
                return crate::win_user::send_chain(p,f,h,proc as u32,id,data,wide,pending);
            }
            let found=with(p,|s| {
                if proc==0 || !s.gui.wins.contains_key(&h){return None}
                let chain=s.gui.subclasses.entry(h).or_default();
                if let Some(i)=chain.iter().position(|v| (v.0,v.1)==(proc,id)){
                    let old=chain[i].2;
                    match name {
                        "SetWindowSubclass"=>chain[i].2=data,
                        "RemoveWindowSubclass"=>{chain.remove(i);},
                        _=>{}
                    }
                    Some(old)
                }else if name=="SetWindowSubclass" && chain.len()<64 {
                    chain.push((proc,id,data)); Some(data)
                }else{None}
            });
            let Some(value)=found else{return Ok(0)};
            if name=="GetWindowSubclass" && data!=0 {copy_out(p,data,&value.to_le_bytes())?;}
            Ok(1)
        }
        "CreateStatusWindowW" | "CreateStatusWindowA" => {
            let text=if a[1]==0{String::new()}else{cstr(p,a[1],name.ends_with('W'))?};
            Ok(crate::win_user::status_window(p,a[2],a[3],a[0] as u32,&text))
        }
        "InitCommonControls" => Ok(0),
        "InitCommonControlsEx" => {
            if a[0] == 0 { return Ok(0); }
            let sz = get32(p, a[0])?;
            Ok(if sz >= 8 { 1 } else { 0 })
        }
        "ImageList_Create" => {
            let (x,y)=(a[0] as u32,a[1] as u32);
            if !(1..=4096).contains(&x)||!(1..=4096).contains(&y){return Ok(0)}
            let h=heap_alloc(p,16,true)?;
            if h!=0 {with(p,|s|s.image_lists.insert(h,(x,y,Vec::new())));}
            Ok(h)
        }
        "ImageList_Destroy" => {
            let removed=with(p,|s|{
                if s.image_lists.remove(&a[0]).is_none(){return false;}
                s.gui.toolbar_images.retain(|_,list|*list!=a[0]);
                s.owned_list_icons.retain(|key,owner|{
                    if *owner!=a[0] {return true;}
                    s.shared_icons.remove(key);
                    false
                });
                true
            });
            if removed {heap_free(p,a[0]);}
            Ok(removed as u64)
        }
        "ImageList_AddMasked" => {
            // The caller can delete the source bitmap immediately after this call.
            Ok(with(p, |s| {
                let Some((cx,cy,imgs))=s.image_lists.get_mut(&a[0]) else {return u64::MAX};
                let Some(b)=s.gui.bitmaps.get(&a[1]) else {return u64::MAX};
                let n=*cx as usize;
                if cx!=cy || b.h<*cy as i32 || b.w<*cx as i32 {return u64::MAX;}
                let count=b.w as usize/n;
                let start=imgs.len();
                if start+count>65536 || imgs.try_reserve(count).is_err(){return u64::MAX;}
                let mask=hkos_kernel::win32_gui::colorref(a[2] as u32);
                let mut strip=Vec::new();
                for index in 0..count {
                    let mut pixels=Vec::new();
                    if pixels.try_reserve_exact(n*n).is_err(){return u64::MAX;}
                    for row in b.surface.chunks_exact(b.w as usize).take(n) {
                        for &pixel in &row[index*n..(index+1)*n] {
                            let rgb=pixel&0xffffff;
                            pixels.push(if rgb==mask {0} else {0xff000000|rgb});
                        }
                    }
                    strip.push(pixels);
                }
                // Opaque process-local IDs, distinct from PE resource addresses.
                let mut id=s.owned_list_icons.keys().next_back().copied().unwrap_or(0x7000_0000_0000_0000);
                for pixels in strip {
                    id+=1;
                    s.shared_icons.insert(id,hkos_kernel::icons::RasterIcon{
                        id:hkos_kernel::icons::IconId::Programs,size:n as u16,pixels
                    });
                    s.owned_list_icons.insert(id,a[0]);
                    imgs.push(id);
                }
                start as u64
            }))
        }
        "CreateToolbarEx" => {
            Ok(crate::win_user::status_window(p, a[0], a[2], a[1] as u32, ""))
        }
        "PropertySheetW" | "PropertySheetA" => Ok(0),
        "ImageList_GetIconSize" => {
            let size=match a[0] {
                SHELL_LARGE=>Some((32,32)), SHELL_SMALL=>Some((16,16)),
                h=>with(p,|s|s.image_lists.get(&h).map(|v|(v.0,v.1)))
            };
            let Some((x,y))=size else{return Ok(0)};
            put32(p,a[1],x)?;put32(p,a[2],y)?; Ok(1)
        }
        "ImageList_GetImageCount" => Ok(match a[0] {
            SHELL_LARGE|SHELL_SMALL=>4,
            h=>with(p,|s|s.image_lists.get(&h).map_or(0,|v|v.2.len() as u64))
        }),
        "ImageList_GetIcon" => Ok(match a[0] {
            SHELL_LARGE|SHELL_SMALL if a[1]<4=>shell_icon(a[1] as u32),
            h=>with(p,|s|s.image_lists.get(&h).and_then(|v|v.2.get(a[1] as usize)).copied().unwrap_or(0))
        }),
        "ImageList_ReplaceIcon" => Ok(with(p,|s|{
            let err=u32::MAX as u64;
            let Some((_,_,icons))=s.image_lists.get_mut(&a[0]) else{return err};
            let index=a[1] as i32;
            if a[2]==0{return err}
            if index == -1 && icons.len()<65536 {
                icons.push(a[2]);(icons.len()-1) as u64
            } else if let Some(icon)=icons.get_mut(index as usize) {
                *icon=a[2];index as u64
            }else{err}
        })),
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// exports:oleaut32
fn oleaut32(p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "SysAllocString" => {
            if a[0] == 0 { return Ok(0); }
            let units = read_units(p, a[0], true, 65536)?;
            let byte_len = (units.len() * 2) as u32;
            let buf = heap_alloc(p, 4 + byte_len as u64 + 2, true)?;
            if buf == 0 { return Ok(0); }
            put32(p, buf, byte_len)?;
            let raw: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
            if !raw.is_empty() { copy_out(p, buf + 4, &raw)?; }
            Ok(buf + 4)
        }
        "SysReAllocStringLen" => {
            if a[0] == 0 { return Ok(0); }
            let len = (a[2] as u32) as usize;
            if len > 0x0FFF_FFFF { return Ok(0); }
            let byte_len = (len as u64) * 2;
            let old_bstr = get64(p, a[0])?;
            let new_buf = heap_alloc(p, 4 + byte_len + 2, true)?;
            if new_buf == 0 { return Ok(0); }
            put32(p, new_buf, byte_len as u32)?;
            if a[1] != 0 && len > 0 {
                let raw = copy_in(p, a[1], byte_len)?;
                copy_out(p, new_buf + 4, &raw)?;
            }
            if old_bstr >= 4 { heap_free(p, old_bstr - 4); }
            put64(p, a[0], new_buf + 4)?;
            Ok(1)
        }
        "SysFreeString" => {
            if a[0] >= 4 { heap_free(p, a[0] - 4); }
            Ok(0)
        }
        "SysStringLen" => {
            if a[0] < 4 { return Ok(0); }
            let byte_len = get32(p, a[0] - 4)?;
            Ok((byte_len / 2) as u64)
        }
        "VariantInit" => {
            if a[0] != 0 { copy_out(p, a[0], &[0u8; 24])?; }
            Ok(0)
        }
        "SysAllocStringLen" => {
            let len = (a[1] as u32) as usize;
            if len > 0x0FFF_FFFF { return Ok(0); }
            let byte_len = (len as u64) * 2;
            let buf = heap_alloc(p, 4 + byte_len + 2, true)?;
            if buf == 0 { return Ok(0); }
            put32(p, buf, byte_len as u32)?;
            if a[0] != 0 && byte_len > 0 {
                let raw = copy_in(p, a[0], byte_len)?;
                copy_out(p, buf + 4, &raw)?;
            }
            Ok(buf + 4)
        }
        "SysAllocStringByteLen" => {
            let byte_len = (a[1] as u32) as u64;
            if byte_len > 0x1FFF_FFFF { return Ok(0); }
            let buf = heap_alloc(p, 4 + byte_len + 2, true)?;
            if buf == 0 { return Ok(0); }
            put32(p, buf, byte_len as u32)?;
            if a[0] != 0 && byte_len > 0 {
                let raw = copy_in(p, a[0], byte_len)?;
                copy_out(p, buf + 4, &raw)?;
            }
            Ok(buf + 4)
        }
        "SysStringByteLen" => {
            if a[0] < 4 { return Ok(0); }
            Ok(get32(p, a[0] - 4)? as u64)
        }
        "VariantCopy" => {
            if a[0] == 0 || a[1] == 0 { return Ok(E_INVALIDARG as u64); }
            if a[0] == a[1] { return Ok(0); }
            let old_vt = get32(p, a[0])? & 0xFFFF;
            if old_vt == 8 {
                let bstr = get64(p, a[0] + 8)?;
                if bstr >= 4 { heap_free(p, bstr - 4); }
            }
            let mut raw = copy_in(p, a[1], 24)?;
            let src_vt = u16::from_le_bytes([raw[0], raw[1]]);
            if src_vt == 8 {
                let bstr = u64::from_le_bytes(raw[8..16].try_into().unwrap());
                if bstr >= 4 {
                    let blen = get32(p, bstr - 4)? as u64;
                    let nb = heap_alloc(p, 4 + blen + 2, true)?;
                    if nb == 0 { return Ok(0x8007_000Eu32 as u64); }
                    put32(p, nb, blen as u32)?;
                    if blen > 0 {
                        let sdata = copy_in(p, bstr, blen)?;
                        copy_out(p, nb + 4, &sdata)?;
                    }
                    raw[8..16].copy_from_slice(&(nb + 4).to_le_bytes());
                }
            }
            copy_out(p, a[0], &raw)?;
            Ok(0)
        }
        "VariantClear" => {
            if a[0] == 0 { return Ok(E_INVALIDARG as u64); }
            let vt = get32(p, a[0])? & 0xFFFF;
            if vt == 8 { // VT_BSTR
                let bstr = get64(p, a[0] + 8)?;
                if bstr >= 4 { heap_free(p, bstr - 4); }
            }
            copy_out(p, a[0], &[0u8; 24])?;
            Ok(0)
        }
        // end exports
        // Ordinal imports can reach these unsupported operations. Do not
        // advertise them to GetProcAddress or return HRESULTs as pointers.
        "SafeArrayCreateVector" | "SafeArrayGetDim" | "SafeArrayGetElemsize" => Ok(0),
        "VariantChangeType" | "VariantChangeTypeEx" | "SafeArrayDestroy"
        | "SafeArrayGetLBound"
        | "SafeArrayPutElement" | "SafeArrayAllocData" | "SafeArrayAllocDescriptorEx"
        | "SafeArraySetRecordInfo" | "SafeArrayGetVartype" | "LoadRegTypeLib"
        | "QueryPathOfRegTypeLib" | "LoadTypeLibEx" | "GetErrorInfo"
        | "SetErrorInfo" | "CreateErrorInfo" | "VarCyFromDec"
        | "GetRecordInfoFromTypeInfo" => Ok(0x8000_4001), // E_NOTIMPL
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}


// exports:msvcrt
fn msvcrt_extra(_p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    if crate::win_crt::unsupported_export(name) { return None; }
    Some((|| -> Result<u64, i64> { match name {
        "_seh_filter_dll" => Ok(0), // EXCEPTION_CONTINUE_SEARCH
        "iswupper" => Ok(if (a[0] as u32) >= b'A' as u32 && (a[0] as u32) <= b'Z' as u32 { 1 } else { 0 }),
        "iswspace" => Ok(if matches!(a[0] as u32, 0x20 | 0x09..=0x0D) { 1 } else { 0 }),
        "iswascii" => Ok(if (a[0] as u32) < 0x80 { 1 } else { 0 }),
        "towlower" => {
            let c = a[0] as u32;
            Ok(if c >= b'A' as u32 && c <= b'Z' as u32 { (c + 32) as u64 } else { c as u64 })
        }
        "towupper" => {
            let c = a[0] as u32;
            Ok(if c >= b'a' as u32 && c <= b'z' as u32 { (c - 32) as u64 } else { c as u64 })
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

fn shell_folder_supported(id: u32) -> bool {
    matches!(id, 0 | 5 | 0x10 | 0x1a | 0x1c | 0x24 | 0x25 | 0x26 | 0x28)
}

fn shell_folder_path(csidl: u32) -> &'static str {
    match csidl & 0xFF {
        0x00 | 0x10 => "C:\\home\\user\\Desktop",
        0x05 => "C:\\home\\user\\Documents",
        0x1A => "C:\\home\\user\\AppData\\Roaming",
        0x1C => "C:\\home\\user\\AppData\\Local",
        0x24 => "C:\\Windows",
        0x25 => "C:\\Windows\\System32",
        0x26 => PROGRAMS_DIR,
        _ => "C:\\home\\user",
    }
}

// Archive launch never evaluates a registry command line. Only a user-owned
// installed executable and one quoted absolute document path are passed on.
const ARCHIVER:&str="/home/user/Programs/WinRAR/WinRAR.exe";
pub(crate) fn archive_target(path:&str,uid:u32)->Option<&'static str>{
    if uid!=hkos_kernel::login::FIRST_UID || !path.starts_with('/') || path.contains(['"','\\','\r','\n','\0']){return None}
    let ext=path.rsplit('/').next()?.rsplit_once('.')?.1;
    if !matches!(ext.to_ascii_lowercase().as_str(),"rar"|"zip"|"7z"|"gz"|"bz2"|"xz"|"tar"|"jar"|"cab"|"iso"|"arj"|"lz"|"lzh"|"zst"|"uue"|"z"|"zipx"|"001"){return None}
    let node=crate::fs::lookup(ARCHIVER).ok()?;
    if node.uid!=uid || node.is_dir() || node.is_symlink() || *node.mode.lock()&0o022!=0{return None}
    crate::fs::access(ARCHIVER,uid,uid,5).ok()?;
    Some(ARCHIVER)
}

pub(crate) fn registered_archive(path:&str,uid:u32)->bool{
    if archive_target(path,uid).is_none(){return false}
    let Some((_,ext))=path.rsplit_once('.') else{return false};
    let ext=ext.to_ascii_lowercase();
    let Ok(node)=crate::fs::lookup(REG_HIVE_FILE) else{return false};
    if node.size()>4*1024*1024{return false}
    let Ok(bytes)=crate::fs::read_all(REG_HIVE_FILE) else{return false};
    let mut keys=BTreeMap::new();
    if !reg_deserialize_hive(&bytes,&mut keys){return false}
    for base in [r"hkcu\software\classes","hkcr",r"hklm\software\classes"]{
        let Some(v)=keys.get(&format!(r"{}\.{}",base,ext)).and_then(|k|k.values.get("")) else{continue};
        if v.ty!=1 || v.data.len()>256 || v.data.len()%2!=0{return false}
        let units:Vec<u16>=v.data.chunks_exact(2).map(|p|u16::from_le_bytes([p[0],p[1]])).take_while(|&x|x!=0).collect();
        let id=String::from_utf16_lossy(&units).to_ascii_lowercase();
        return id=="winrar" || id.starts_with("winrar.");
    }
    false
}

pub(crate) fn archive_args(path:&str)->String{
    format!("\"{}\"",to_win(path).replace('\\',"\\\\"))
}

// Resolve a PE target relative to the shell request's directory. Windows
// names are case-insensitive, but ambiguous case-folded names are rejected.
fn shell_launch(p:&Arc<Process>,target:&str,params:&str,dir:&str,keep:bool)->Result<u64,u32>{
    launch_child(p,target,params,dir,keep,None)
}
fn launch_child(p:&Arc<Process>,target:&str,params:&str,dir:&str,keep:bool,primary:Option<Arc<crate::sync::SpinLock<WaitObject>>>)->Result<u64,u32>{
    if target.is_empty(){return Err(1155)}
    let cwd=if dir.is_empty(){with(p,|s|s.cwd.clone())}else{win_path(p,dir)};
    crate::fs::access(&cwd,p.uid,p.gid,1).map_err(|_|5u32)?;
    if !crate::fs::lookup(&cwd).is_ok_and(|n|n.is_dir()){return Err(3)}
    let mut path=if target.starts_with(['/', '\\']) || target.as_bytes().get(1)==Some(&b':'){
        win_path(p,target)
    }else{win_path(p,&format!("{}/{}",cwd,target))};
    if crate::fs::lookup(&path).is_err(){
        let (parent,leaf)=path.rsplit_once('/').ok_or(2u32)?;
        let parent=if parent.is_empty(){"/"}else{parent};
        let files=crate::fs::list_as(parent,p.uid,p.gid).map_err(|_|3u32)?;
        let mut matches=files.iter().filter(|v|!v.1&&v.0.eq_ignore_ascii_case(leaf));
        let found=matches.next().ok_or(2u32)?;
        if matches.next().is_some(){return Err(2)}
        path=format!("{}/{}",parent.trim_end_matches('/'),found.0);
    }
    if !path.to_ascii_lowercase().ends_with(".exe"){
        if primary.is_some() || !params.is_empty() || !registered_archive(&path,p.uid){return Err(1155)}
        crate::fs::access(&path,p.uid,p.gid,4).map_err(|_|5u32)?;
        return shell_launch(p,ARCHIVER,&archive_args(&path),&cwd,keep)
    }
    crate::fs::access(&path,p.uid,p.gid,5).map_err(|_|5u32)?;
    let image=crate::fs::read_all(&path).map_err(|_|2u32)?;
    if !is_pe(&image) || crate::windows32::is_pe32(&image){return Err(193)}
    let event=Arc::new(crate::sync::SpinLock::new(WaitObject::Child{pid:0,code:None}));
    let h=if keep{
        with(p,|s|{
            if s.events.len()+s.pending_threads>=256{return None}
            let h=s.next_event;
            s.next_event=h.checked_add(4).filter(|v|*v<0x20000000)?;
            s.events.insert(h,event.clone());Some(h)
        }).ok_or(8u32)?
    }else{0};
    match spawn_primary(&path,&image,params.as_bytes(),p.pid,Some(&cwd),primary){
        Ok(pid)=>{*event.lock()=WaitObject::Child{pid,code:None};Ok(h)}
        Err(_)=>{if keep {with(p,|s|s.events.remove(&h));}Err(193)}
    }
}

// exports:shell32
fn shell32(p: &Arc<Process>, f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "CommandLineToArgvW" => {
            if a[0] == 0 || a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let mut input = read_units(p, a[0], true, 32768)?;
            if input.len() == 32768 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let mut args = Vec::new();
            if input.is_empty() {
                args.push(with(p, |s| s.module_path.encode_utf16().collect::<Vec<_>>()));
            } else {
                let mut it = input.drain(..).peekable();
                let mut exe = Vec::new();
                if it.peek() == Some(&34) {
                    it.next();
                    exe.extend(it.by_ref().take_while(|&u| u != 34));
                } else {
                    exe.extend(it.by_ref().take_while(|&u| u != 32 && u != 9));
                }
                args.push(exe);
                while it.peek().is_some() {
                    while matches!(it.peek(), Some(32 | 9)) { it.next(); }
                    if it.peek().is_none() { break; }
                    let mut word = Vec::new();
                    let mut quoted = false;
                    while let Some(&u) = it.peek() {
                        if !quoted && matches!(u, 32 | 9) { break; }
                        let mut slashes = 0;
                        while it.peek() == Some(&92) { it.next(); slashes += 1; }
                        if it.peek() != Some(&34) {
                            word.resize(word.len()+slashes, 92);
                            if slashes == 0 { word.push(it.next().unwrap()); }
                            continue;
                        }
                        it.next();
                        word.resize(word.len()+slashes/2, 92);
                        if slashes % 2 == 1 { word.push(34); }
                        else if quoted && it.peek() == Some(&34) {
                            it.next(); word.push(34); quoted = false;
                        } else { quoted = !quoted; }
                    }
                    args.push(word);
                }
            }
            // One allocation, including the terminating null pointer, for LocalFree.
            let table = 8 * (args.len()+1);
            let bytes = table + args.iter().map(|arg| 2*(arg.len()+1)).sum::<usize>();
            let base = heap_alloc(p, bytes as u64, true)?;
            let mut data = alloc::vec![0u8;table];
            for (i,arg) in args.iter().enumerate() {
                let ptr = base + data.len() as u64;
                data[i*8..i*8+8].copy_from_slice(&ptr.to_le_bytes());
                for unit in arg { data.extend_from_slice(&unit.to_le_bytes()); }
                data.extend_from_slice(&[0,0]);
            }
            if copy_out(p,base,&data).is_err() || put32(p,a[1],args.len() as u32).is_err() {
                heap_free(p,base);
                return fail(p, ERROR_INVALID_PARAMETER, 0);
            }
            Ok(base)
        }
        "SHGetFileInfoA" | "SHGetFileInfoW" => {
            let flags=arg(p,f,4)? as u32;
            let wide=name.ends_with('W');
            let out=a[2];
            let size=if wide{696}else{360};
            // PIDLs, executable signature queries and icon locations need separate decoders.
            if flags & (8|0x1000|0x2000)!=0 || a[0]==0 || out==0 || (a[3] as u32) < size {return Ok(0)}
            let raw=cstr(p,a[0],wide)?;
            if raw.is_empty(){return Ok(0)}
            let attrs=if flags&16!=0 {a[1] as u32} else {
                let path=win_path(p,&raw);
                let Ok(node)=crate::fs::lookup(&path) else{return Ok(0)};
                file_attrs(&path,&node)
            };
            let leaf=raw.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or("");
            let ext=leaf.rsplit_once('.').map_or("",|x|x.1);
            let (index,kind)=if attrs&16!=0 {(1,String::from("File folder"))} else {
                match ext.to_ascii_lowercase().as_str(){
                    "exe"=>(2,String::from("Application")),
                    "rar"|"7z"|"zip"=>(3,format!("{} archive",ext.to_ascii_uppercase())),
                    ""=>(0,String::from("File")),
                    _=>(0,format!("{} File",ext.to_ascii_uppercase())),
                }
            };
            let mask=if flags&0x20000!=0 {get32(p,out+12)?}else{u32::MAX};
            copy_out(p,out,&[0u8;696][..size as usize])?;
            if flags&0x100!=0 {put64(p,out,shell_icon(index))?;}
            if flags&0x4100!=0 {put32(p,out+8,index)?;}
            if flags&0x800!=0 {
                let sfgao=0x40000000 | if attrs&16!=0 {0x20000000}else{0} | if attrs&1!=0 {0x40000}else{0};
                put32(p,out+12,sfgao&mask)?;
            }
            if flags&0x200!=0 && put_str(p,out+16,260,leaf,wide)?.is_err(){return Ok(0)}
            if flags&0x400!=0 && put_str(p,out+if wide{536}else{276},80,&kind,wide)?.is_err(){return Ok(0)}
            Ok(if flags&0x4000!=0 {SHELL_LARGE+(flags&1) as u64}else{1})
        }
        "SHAddToRecentDocs" => {
            // Keep path history private to this process.
            if a[1]==0 {
                with(p,|s|s.recent_docs.clear());
            } else if matches!(a[0] as u32,2|3) {
                let raw=cstr(p,a[1],a[0] as u32==3)?;
                if !raw.is_empty() {
                    let path=win_path(p,&raw);
                    with(p,|s|{
                        s.recent_docs.retain(|v|!v.eq_ignore_ascii_case(&path));
                        s.recent_docs.push_front(path);
                        s.recent_docs.truncate(32);
                    });
                }
            }
            Ok(0)
        }
        "SHChangeNotify" => {
            if a[0] as u32!=0{crate::win_user::SHELL_REFRESH.store(true,core::sync::atomic::Ordering::Release);}
            Ok(0)
        }
        "ShellExecuteExA" | "ShellExecuteExW" | "ShellExecuteA" | "ShellExecuteW" => {
            let extended=name.starts_with("ShellExecuteEx");
            let wide=name.ends_with('W');
            let info=a[0];
            let (mask,verb,file,args,dir)=if extended {
                if info==0 || info.checked_add(112).is_none() || get32(p,info)?!=112{return fail(p,87,0)}
                put64(p,info+56,0)?;
                put64(p,info+104,0)?;
                (get32(p,info+4)?,get64(p,info+16)?,get64(p,info+24)?,get64(p,info+32)?,get64(p,info+40)?)
            }else{(0,a[1],a[2],a[3],arg(p,f,4)?)};
            let read=|ptr|if ptr==0{Ok(String::new())}else{cstr(p,ptr,wide)};
            let verb=read(verb)?;
            let target=read(file)?;
            let result=if !verb.is_empty() && !verb.eq_ignore_ascii_case("open") {Err(5)}
                else{shell_launch(p,&target,&read(args)?,&read(dir)?,mask&0x40!=0)};
            match result{
                Ok(h) if extended=>{put64(p,info+56,33)?;put64(p,info+104,h)?;Ok(1)}
                Ok(_)=>Ok(33),
                Err(e)=>{
                    let se=match e{2|3|5|8=>e as u64,193=>11,_=>31};
                    if extended {put64(p,info+56,se)?;}
                    fail(p,e,if extended{0}else{se})
                }
            }
        }
        "SHGetSpecialFolderPathA" | "SHGetSpecialFolderPathW" => {
            // Adapted from Wine's SHGetSpecialFolderPathA/W (dlls/shell32/shellpath.c, LGPL-2.1-or-later).
            if a[1] == 0 { return Ok(0); }
            let wide = name.ends_with('W');
            let path = shell_folder_path(a[2] as u32);
            if put_str(p, a[1], 260, path, wide)?.is_err() { return Ok(0); }
            Ok(1)
        }
        "SHGetFolderPathA" | "SHGetFolderPathW" => {
            let wide = name == "SHGetFolderPathW";
            let psz_path = arg(p, f, 4)?;
            if psz_path == 0 { return Ok(E_INVALIDARG as u64); }
            let path = shell_folder_path(a[1] as u32);
            if wide {
                let mut raw: Vec<u8> = path.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
                raw.extend_from_slice(&[0, 0]);
                copy_out(p, psz_path, &raw)?;
            } else {
                let mut raw = path.as_bytes().to_vec();
                raw.push(0);
                copy_out(p, psz_path, &raw)?;
            }
            Ok(0)
        }
        "DragAcceptFiles" => Ok(0),
        "SHGetDesktopFolder" => {
            if a[0] == 0 { return Ok(E_POINTER as u64); }
            put64(p,a[0],0)?;
            let desktop = alloc_com_object(p,ComObjectKind::DesktopFolder)?;
            put64(p,a[0],desktop)?;
            Ok(0)
        }
        "SHGetFolderLocation" | "SHGetSpecialFolderLocation" => {
            let extended = name == "SHGetFolderLocation";
            let out = if extended { arg(p, f, 4)? } else { a[2] };
            if out == 0 { return Ok(E_INVALIDARG as u64); }
            put64(p, out, 0)?;
            if extended && (a[2] != 0 || a[3] as u32 != 0) { return Ok(E_INVALIDARG as u64); }
            let id = a[1] as u32 & 0xff;
            if !shell_folder_supported(id) { return Ok(E_INVALIDARG as u64); }
            // One shell-owned SHITEMID (size, namespace tag, CSIDL), then a null item.
            let item = [6, 0, b'H', b'K', id as u8, 0];
            let ptr = heap_bytes(p, &item)?;
            if ptr == 0 { return Ok(0x8007000eu64); }
            if let Err(e) = put64(p, out, ptr) { heap_free(p, ptr); return Err(e); }
            Ok(0)
        }
        "SHGetPathFromIDListW" | "SHGetPathFromIDListA" | "SHGetPathFromIDListEx" => {
            if a[0] == 0 || a[1] == 0 { return Ok(0); }
            let Ok(item) = copy_in(p, a[0], 8) else { return Ok(0); };
            let id = item[4] as u32;
            if item[..4] != [6, 0, b'H', b'K'] || item[5..] != [0, 0, 0] ||
                !shell_folder_supported(id) { return Ok(0); }
            let extended = name == "SHGetPathFromIDListEx";
            let cap = if extended { a[2] as u32 as u64 } else { 260 };
            let wide = extended || name.ends_with('W');
            let path = shell_folder_path(id);
            if extended && (a[3] as u32 != 0 || cap <= path.encode_utf16().count() as u64) {
                return Ok(0);
            }
            Ok(matches!(put_str(p, a[1], cap, path, wide), Ok(Ok(_))) as u64)
        }
        "ILFree" => { if a[0] != 0 { heap_free(p, a[0]); } Ok(0) }
        "SHGetMalloc" => {
            if a[0] == 0 { return Ok(E_INVALIDARG as u64); }
            let Ok(obj) = alloc_com_object(p, ComObjectKind::Malloc) else {
                put64(p, a[0], 0)?;
                return Ok(E_OUTOFMEMORY as u64);
            };
            put64(p, a[0], obj)?;
            Ok(0)
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// exports:comdlg32
fn comdlg32(p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "GetOpenFileNameA" | "GetOpenFileNameW" => crate::win_user::dialog::comdlg_open_save(p, a[0], false),
        "GetSaveFileNameA" | "GetSaveFileNameW" => crate::win_user::dialog::comdlg_open_save(p, a[0], true),
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// exports:gdiplus
fn gdiplus(p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "GdiplusStartup" => { put64(p, a[0], 1)?; Ok(0) }
        "GdiplusShutdown" => Ok(0),
        "GdipCreateBitmapFromFile" => { put64(p, a[1], 0)?; Ok(2) }
        "GdipCreateBitmapFromStream" | "GdipLoadImageFromStream" => {
            if a[1]==0{return Ok(2)}
            put64(p,a[1],0)?;
            let bytes=with(p,|s|match &s.com_objects.get(&a[0])?.kind{
                ComObjectKind::Stream{data,pos,..} if data.len()<=4*1024*1024=>Some(data.get(*pos..)?.to_vec()),
                _=>None,
            });
            let Some(bytes)=bytes else{return Ok(2)};
            let Some(image)=hkos_kernel::png::decode(&bytes)else{return Ok(13)};
            let handle=heap_alloc(p,8,true)?;
            if handle==0{return Ok(3)}
            if !with(p,|s|{
                if s.gdip_images.len()>=32{return false}
                s.gdip_images.insert(handle,image);true
            }){heap_free(p,handle);return Ok(3)}
            if let Err(e)=put64(p,a[1],handle){with(p,|s|s.gdip_images.remove(&handle));heap_free(p,handle);return Err(e)}
            Ok(0)
        }
        "GdipGetImageWidth" | "GdipGetImageHeight" => {
            let Some(n)=with(p,|s|s.gdip_images.get(&a[0]).map(|im|if name.ends_with("Width"){im.0}else{im.1}))else{return Ok(2)};
            if a[1]==0{return Ok(2)}put32(p,a[1],n as u32)?;Ok(0)
        }
        "GdipCloneImage" | "GdipCreateHBITMAPFromBitmap" => {
            if a[1]==0{return Ok(2)}
            put64(p,a[1],0)?;
            let Some((width,height,mut pixels))=with(p,|s|s.gdip_images.get(&a[0]).cloned())else{return Ok(2)};
            let clone=name=="GdipCloneImage";
            let h=if clone{
                let h=heap_alloc(p,8,true)?;
                if h==0{return Ok(3)}
                if !with(p,|s|{if s.gdip_images.len()>=32{return false}s.gdip_images.insert(h,(width,height,pixels));true}){
                    heap_free(p,h);return Ok(3)
                }
                h
            }else{
                let bg=a[2] as u32;
                for px in &mut pixels{
                    let alpha=*px>>24;
                    let blend=|shift:u32|(((*px>>shift&255)*alpha+(bg>>shift&255)*(255-alpha)+127)/255)<<shift;
                    *px=blend(16)|blend(8)|blend(0);
                }
                with(p,|s|s.gui.bitmap(width as i32,height as i32,pixels))
            };
            if h==0{return Ok(3)}
            if let Err(e)=put64(p,a[1],h){
                if clone{with(p,|s|s.gdip_images.remove(&h));heap_free(p,h);}
                else{with(p,|s|s.gui.delete_object(h));}
                return Err(e)
            }
            Ok(0)
        }
        "GdipDisposeImage" => {
            if with(p,|s|s.gdip_images.remove(&a[0])).is_none(){return Ok(2)}
            heap_free(p,a[0]);Ok(0)
        }
        "GdipAlloc" => heap_alloc(p, a[0], false),
        "GdipFree" => { heap_free(p, a[0]); Ok(0) }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// exports:imm32
fn imm32(_p: &Arc<Process>, _f: &mut TrapFrame, name: &str, _a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "ImmGetContext" | "ImmGetCompositionStringW" | "ImmAssociateContext" | "ImmGetDefaultIMEWnd" => Ok(0),
        "ImmReleaseContext" | "ImmSetCompositionWindow" | "ImmAssociateContextEx" => Ok(1),
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// exports:shlwapi
// Lexical shell operations must preserve drive and UNC roots without looking
// the file up or translating names into the internal HKOS mount namespace.
fn shell_path(base:&str,leaf:&str)->Option<String>{
    let base=base.replace('/',"\\");
    let leaf=leaf.replace('/',"\\");
    let drive=|v:&str|v.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) && v.as_bytes().get(1)==Some(&b':');
    let joined=if leaf.is_empty(){base}
        else if base.is_empty() || drive(&leaf) || leaf.starts_with("\\\\"){leaf}
        else if leaf.starts_with('\\') {
            if drive(&base){format!("{}{}",&base[..2],leaf)}
            else if let Some(unc)=base.strip_prefix("\\\\"){
                let mut it=unc.split('\\');
                format!("\\\\{}\\{}{}",it.next()?,it.next()?,leaf)
            } else {leaf}
        } else {format!("{}\\{}",base.trim_end_matches('\\'),leaf)};
    let unc=joined.starts_with("\\\\");
    let (mut prefix,rest)=if drive(&joined){(String::from(&joined[..2]),&joined[2..])}
        else {(String::new(),joined.as_str())};
    let rooted=rest.starts_with('\\');
    if rooted {prefix.push('\\');}
    if unc {prefix.push('\\');}
    let mut parts:Vec<&str>=Vec::new();
    for piece in rest.split('\\'){
        match piece{
            ""|"."=>{},
            ".." if parts.len()>if unc {2}else{0} && parts.last()!=Some(&"..")=>{parts.pop();},
            ".." if rooted=>{},
            _=>parts.push(piece)
        }
    }
    prefix.push_str(&parts.join("\\"));
    if prefix.is_empty(){prefix.push('.');}
    (prefix.encode_utf16().count()<260).then_some(prefix)
}

fn shlwapi(p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    Some((|| -> Result<u64, i64> { match name {
        "SHAutoComplete" | "StrCmpLogicalW" => Ok(0),
        "AssocQueryStringW" => Ok(0x8000_4005u32 as u64),
        "PathRemoveFileSpecW" | "PathRemoveFileSpecA" => {
            if a[0] == 0 { return Ok(0); }
            let wide = name.ends_with('W');
            let s = cstr(p, a[0], wide)?;
            let bytes = s.as_bytes();
            let mut cut = bytes.len();
            while cut > 0 && bytes[cut - 1] != b'\\' && bytes[cut - 1] != b'/' { cut -= 1; }
            if cut == bytes.len() { return Ok(0); }
            let new_len = if cut > 1 && !(cut == 3 && bytes.get(1) == Some(&b':')) { cut - 1 } else { cut };
            let trimmed = &s[..new_len];
            Ok(if put_str(p, a[0], (s.len() + 1) as u64, trimmed, wide)?.is_ok() { 1 } else { 0 })
        }
        "ColorRGBToHLS" => {
            let [r,g,b]=( [a[0]&255,(a[0]>>8)&255,(a[0]>>16)&255] ).map(|x|x as i32);
            let hi=r.max(g).max(b);
            let lo=r.min(g).min(b);
            let sum=hi+lo;
            let delta=hi-lo;
            let light=(sum*120+127)/255;
            let (hue,sat)=if delta==0 {(160,0)} else {
                let denom=sum.min(510-sum);
                let d=|c| ((hi-c)*40+delta/2)/delta;
                let h=if hi==r {d(b)-d(g)} else if hi==g {80+d(r)-d(b)} else {160+d(g)-d(r)};
                (h.rem_euclid(240),(delta*240+denom/2)/denom)
            };
            for (dst,v) in [(a[1],hue),(a[2],light),(a[3],sat)] {
                if dst!=0 {copy_out(p,dst,&(v as u16).to_le_bytes())?;}
            }
            Ok(0)
        }
        "ColorHLSToRGB" => {
            let (h,l,s)=((a[0] as u16 as i32)%240,(a[1] as u16 as i32).min(240),(a[2] as u16 as i32).min(240));
            let hi=if l<=120 {(l*(240+s)+120)/240} else {l+s-(l*s+120)/240};
            let lo=2*l-hi;
            let channel=|angle:i32|{
                let x=angle.rem_euclid(240);
                let c=match x {0..=39=>lo+((hi-lo)*x+20)/40,40..=119=>hi,120..=159=>lo+((hi-lo)*(160-x)+20)/40,_=>lo};
                ((c*255+120)/240) as u64
            };
            Ok(channel(h+80)|(channel(h)<<8)|(channel(h-80)<<16))
        }
        "PathAddBackslashA" | "PathAddBackslashW" => {
            // Adapted from Wine's PathAddBackslashA/W (dlls/shlwapi/path.c, LGPL-2.1-or-later).
            if a[0] == 0 { return Ok(0); }
            let wide = name.ends_with('W');
            let mut s = cstr(p, a[0], wide)?;
            let char_len = if wide { s.encode_utf16().count() } else { s.len() };
            if char_len >= 260 { return Ok(0); }
            if !s.is_empty() && !s.ends_with('\\') {
                if char_len + 1 >= 260 { return Ok(0); }
                s.push('\\');
                if put_str(p, a[0], 260, &s, wide)?.is_err() { return Ok(0); }
            }
            let new_len = if wide { s.encode_utf16().count() * 2 } else { s.len() } as u64;
            Ok(a[0] + new_len)
        }
        "PathRemoveBackslashA" | "PathRemoveBackslashW" => {
            // Adapted from Wine's PathRemoveBackslashA/W (dlls/shlwapi/path.c, LGPL-2.1-or-later).
            if a[0] == 0 { return Ok(0); }
            let wide = name.ends_with('W');
            let mut s = cstr(p, a[0], wide)?;
            let is_root = s == "\\" || (s.len() == 3 && s.as_bytes()[1] == b':' && s.as_bytes()[2] == b'\\');
            if !is_root && s.ends_with('\\') {
                s.pop();
                if put_str(p, a[0], 260, &s, wide)?.is_err() { return Ok(0); }
            }
            let new_len = if wide { s.encode_utf16().count() * 2 } else { s.len() } as u64;
            Ok(a[0] + new_len)
        }
        "PathIsRelativeW" | "PathIsRelativeA" => {
            if a[0]==0 {return Ok(1);}
            let path=cstr(p,a[0],name.ends_with('W'))?;
            Ok((!path.starts_with(['\\','/']) && path.as_bytes().get(1)!=Some(&b':')) as u64)
        }
        "PathGetDriveNumberW" | "PathGetDriveNumberA" => {
            if a[0]==0 {return Ok(u32::MAX as u64);}
            let path=cstr(p,a[0],name.ends_with('W'))?;
            let bytes=path.as_bytes();
            if bytes.get(1)==Some(&b':') && bytes[0].is_ascii_alphabetic(){
                Ok((bytes[0].to_ascii_uppercase()-b'A') as u64)
            } else {Ok(u32::MAX as u64)}
        }
        "PathMatchSpecW" | "PathMatchSpecA" => {
            if a[0]==0 || a[1]==0 {return Ok(0);}
            let w=name.ends_with('W');
            let path=cstr(p,a[0],w)?;
            let spec=cstr(p,a[1],w)?;
            if path.len()>1024 || spec.len()>4096 {return Ok(0);}
            Ok(spec.split(';').any(|pat|pat.trim()=="*.*" || wildcard(pat.trim(),&path)) as u64)
        }
        "PathCanonicalizeW" | "PathCombineW" => {
            let combine=name=="PathCombineW";
            if a[0]==0 || (a[1]==0 && (!combine || a[2]==0)){return Ok(0);}
            let base=if a[1]==0 {String::new()}else{cstr_w(p,a[1])?};
            let leaf=if !combine || a[2]==0 {String::new()}else{cstr_w(p,a[2])?};
            let Some(result)=shell_path(&base,&leaf) else {return fail(p,ERROR_INSUFFICIENT_BUFFER,0)};
            if put_str(p,a[0],260,&result,true)?.is_err(){return Ok(0);}
            Ok(if combine {a[0]} else {1})
        }
        "PathRemoveExtensionW" | "PathStripPathW" => {
            if a[0]==0 {return Ok(0);}
            let mut units=read_units(p,a[0],true,32768)?;
            let leaf=units.iter().rposition(|&x|matches!(x,47|92|58)).map_or(0,|i|i+1);
            if name=="PathStripPathW" {units.drain(..leaf);}
            else if let Some(dot)=units[leaf..].iter().rposition(|&x|x==46){units.truncate(leaf+dot);}
            units.push(0);
            copy_out(p,a[0],&units.iter().flat_map(|x|x.to_le_bytes()).collect::<Vec<_>>())?;
            Ok(0)
        }
        "PathIsNetworkPathW" | "PathIsNetworkPathA" => {
            if a[0] == 0 { return Ok(0); }
            let path = cstr(p, a[0], name.ends_with('W'))?;
            // HKOS drive letters currently map local volumes only.
            let unc = path.strip_prefix(r"\\").is_some_and(|tail| {
                !tail.is_empty() && !tail.starts_with(r".\") &&
                    (!tail.starts_with(r"?\") || tail.get(..6).is_some_and(|x| x.eq_ignore_ascii_case(r"?\UNC\")))
            });
            Ok(unc as u64)
        }
        "PathFileExistsW" | "PathFileExistsA" => {
            if a[0] == 0 { return Ok(0); }
            let path = win_path(p, &cstr(p, a[0], name.ends_with('W'))?);
            Ok(crate::fs::lookup(&path).is_ok() as u64)
        }
        "PathIsDirectoryW" | "PathIsDirectoryA" => {
            if a[0] == 0 { return Ok(0); }
            let path = win_path(p, &cstr(p, a[0], name.ends_with('W'))?);
            Ok(crate::fs::lookup(&path).is_ok_and(|n| n.is_dir()) as u64)
        }
        "PathFindFileNameW" => {
            if a[0] == 0 { return Ok(0); }
            let units = read_units(p, a[0], true, 32768)?;
            let mut last = 0usize;
            for (i, &u) in units.iter().enumerate() {
                if u == b'\\' as u16 || u == b'/' as u16 { last = i + 1; }
            }
            Ok(a[0] + (last as u64) * 2)
        }
        "PathFindExtensionW" => {
            if a[0] == 0 { return Ok(0); }
            let units = read_units(p, a[0], true, 32768)?;
            let mut dot = units.len();
            for (i, &u) in units.iter().enumerate().rev() {
                if u == b'\\' as u16 || u == b'/' as u16 { break; }
                if u == b'.' as u16 { dot = i; break; }
            }
            Ok(a[0] + (dot as u64) * 2)
        }
        "PathAppendW" => {
            if a[0] == 0 || a[1] == 0 { return Ok(0); }
            let mut base = cstr_w(p, a[0])?;
            let more = cstr_w(p, a[1])?;
            let m = more.trim_start_matches(['\\', '/']);
            if !base.is_empty() && !base.ends_with(['\\', '/']) { base.push('\\'); }
            base.push_str(m);
            Ok(if put_str(p, a[0], 260, &base, true)?.is_ok() { 1 } else { 0 })
        }
        _ => return Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

pub(crate) fn create_win_thread(p: &Arc<Process>, stack_size: u64, start: u64, param: u64, out_tid: u64, out_handle: u64) -> Result<Result<u64, u32>, i64> {
    create_win_thread_start(p,stack_size,start,param,out_tid,out_handle,false)
}
pub(crate) fn create_win_thread_start(p: &Arc<Process>, stack_size: u64, start: u64, param: u64, out_tid: u64, out_handle: u64,suspended:bool) -> Result<Result<u64, u32>, i64> {
    if with(p, |s| s.loader_busy) { return Ok(Err(170)); }
    if stack_size > 16 * 1024 * 1024 || start == 0 { return Ok(Err(ERROR_INVALID_PARAMETER)); }
    let size = (stack_size.max(1024 * 1024) + 4095) & !4095;
    // Reject invalid entry points before consuming a creation slot.
    let executable = { let space = p.space.lock(); space.vmas.range(..=start).next_back().is_some_and(|(_, v)| start < v.end && v.prot & PROT_X != 0) };
    if !executable { return Ok(Err(ERROR_INVALID_PARAMETER)); }
    let (peb, ret, handle) = match with(p, |s| {
        if s.thread_creations >= 128 || s.events.len() + s.pending_threads >= 256 { return None; }
        let h = s.next_event; s.next_event = h.checked_add(4).filter(|v| *v < 0x20000000)?;
        s.thread_creations += 1; s.pending_threads += 1;
        Some((s.teb + 4096, s.tbase + s.cap as u64 * 16, h))
    }) { Some(v) => v, None => return Ok(Err(ERROR_NOT_ENOUGH_MEMORY)) };
    // Reserve separate stack and TEB. Keep mappings until process teardown to avoid
    // reclaiming a stack still in use by the scheduler on another CPU.
    let allocation = (|| -> Result<(u64, u64), i64> {
        let mut space = p.space.lock();
        if !space.vmas.range(..=start).next_back().is_some_and(|(_, v)| start < v.end && v.prot & PROT_X != 0) { return Err(-22); }
        let base = space.find_free(size + 8192).ok_or(ENOMEM)?;
        let teb = base + size + 4096;
        space.add_vma(base, size, PROT_R | PROT_W)?;
        space.add_vma(teb, 4096, PROT_R | PROT_W)?;
        let top = base + size; let rsp = top - 0x48;
        let mut tib = [0u8; 0x68];
        tib[..8].copy_from_slice(&u64::MAX.to_le_bytes());
        tib[8..16].copy_from_slice(&top.to_le_bytes()); tib[16..24].copy_from_slice(&base.to_le_bytes());
        tib[0x30..0x38].copy_from_slice(&teb.to_le_bytes()); tib[0x58..0x60].copy_from_slice(&(teb + 0x200).to_le_bytes()); tib[0x60..0x68].copy_from_slice(&peb.to_le_bytes());
        let templates=with(p,|s|s.dll_tls.iter().map(|(&module,(i,data,_))|(module,*i,data.clone())).collect::<Vec<_>>());
        for (module,index,data) in templates {
            let (at,len)=map_dll_tls(&mut space,teb,index,&data)?;
            with(p,|s|if let Some((_,_,blocks))=s.dll_tls.get_mut(&module){blocks.push((teb,at,len));});
        }
        if !space.copy_out(teb, &tib) || !space.copy_out(teb + 0x200, &(teb + 0x300).to_le_bytes()) || !space.copy_out(rsp, &ret.to_le_bytes()) { return Err(ENOMEM); }
        Ok((teb, rsp))
    })();
    let (teb, rsp) = match allocation {
        Ok(v) => v,
        Err(e) => {
            with(p, |s| s.pending_threads -= 1);
            return Ok(Err(if e == -22 { ERROR_INVALID_PARAMETER } else { ERROR_NOT_ENOUGH_MEMORY }));
        }
    };
    let mut frame = sched::user_frame(start, rsp, 0, 0); frame.rcx = param;
    match process::add_windows_thread_start(p, frame, teb, suspended, |tid| {
        if out_tid != 0 { put32(p, out_tid, tid as u32)?; }
        if out_handle != 0 { put64(p, out_handle, handle)?; }
        with(p, |s| {
            let object = Arc::new(crate::sync::SpinLock::new(WaitObject::Thread { tid, code: None }));
            s.pending_threads -= 1;
            s.events.insert(handle, object.clone());
            s.worker_tebs.insert(tid,teb);
            s.worker_threads.insert(tid, object);
        });
        Ok(())
    }) {
        Ok(_) => Ok(Ok(handle)),
        Err(_) => { with(p, |s| s.pending_threads -= 1); Ok(Err(ERROR_NOT_ENOUGH_MEMORY)) }
    }
}

/// Locate `(byte_offset, char_len)` of string `idx` (0..15) inside a PE `RT_STRING` resource bundle.
fn rt_string_from_bundle(bundle: &[u8], idx: usize) -> Option<(usize, usize)> {
    if idx >= 16 { return None; }
    let mut off = 0usize;
    for i in 0..=idx {
        let len = u16_le(bundle, off)? as usize;
        off += 2;
        let byte_len = len.checked_mul(2)?;
        if off.checked_add(byte_len)? > bundle.len() { return None; }
        if i == idx {
            return if len == 0 { None } else { Some((off, len)) };
        }
        off += byte_len;
    }
    None
}

/// Named resource strings are length-prefixed UTF-16 offsets relative to the resource directory.
fn find_rsrc_entry(p:&Process, root:u64, size:u64, dir:u32, key:Option<(u64,bool)>, lang:u32)->Option<u32>{
    let off=dir as u64;
    if off.checked_add(16)?>size{return None}
    let hdr=copy_in(p,root.checked_add(off)?,16).ok()?;
    let count=(u16_le(&hdr,12)? as usize+u16_le(&hdr,14)? as usize).min(4096);
    if count==0||off+16+count as u64*8>size{return None}
    let entries=copy_in(p,root.checked_add(off+16)?,count as u64*8).ok()?;
    let mut numeric=None;
    let mut named=None;
    if let Some((v,wide))=key {
        if v<=65535 {numeric=Some(v as u32)}
        else{
            let text=cstr(p,v,wide).ok()?;
            if text.len()>1024{return None}
            if let Some(digits)=text.strip_prefix('#'){numeric=Some(digits.parse::<u16>().ok()? as u32)}
            else{named=Some(text)}
        }
    }
    let mut fallback=None;
    for entry in entries.chunks_exact(8){
        let n=u32_le(entry,0)?;let target=u32_le(entry,4)?;
        if key.is_none(){if n==lang{return Some(target)}if fallback.is_none()||n==0{fallback=Some(target)}continue}
        if numeric==Some(n){return Some(target)}
        if let Some(text)=&named{
            if n&0x80000000==0{continue}
            let rel=(n&0x7fffffff)as u64;
            if rel+2>size{return None}
            let ptr=root.checked_add(rel)?;
            let len=u16_le(&copy_in(p,ptr,2).ok()?,0)? as u64;
            if len>1024||rel+2+len*2>size{return None}
            let bytes=copy_in(p,ptr.checked_add(2)?,len*2).ok()?;
            let units:Vec<u16>=bytes.chunks_exact(2).map(|v|u16::from_le_bytes([v[0],v[1]])).collect();
            if String::from_utf16_lossy(&units).eq_ignore_ascii_case(text){return Some(target)}
        }
    }
    fallback
}

fn resource_root(p: &Process, base: u64) -> Option<(u64,u64)> {
    let dos = copy_in(p, base, 64).ok()?;
    if &dos[0..2] != b"MZ" { return None; }
    let e_lfanew = u32_le(&dos, 60)? as u64;
    if e_lfanew < 64 || e_lfanew > 0x10000 { return None; }
    let pe_hdr_va = base.checked_add(e_lfanew)?;
    let sig_and_opt = copy_in(p, pe_hdr_va, 26).ok()?;
    if &sig_and_opt[0..4] != b"PE\0\0" { return None; }
    let magic = u16_le(&sig_and_opt, 24)?;
    let (num_dirs_off, dd_off) = match magic {
        0x20B => (108u64, 112u64),
        0x10B => (92u64, 96u64),
        _ => return None,
    };
    let opt_va = pe_hdr_va.checked_add(24)?;
    let num_dirs = get32(p, opt_va.checked_add(num_dirs_off)?).ok()?;
    if num_dirs <= 2 { return None; }
    let dd_rsrc = copy_in(p, opt_va.checked_add(dd_off + 16)?, 8).ok()?;
    let rsrc_rva = u32_le(&dd_rsrc, 0)?;
    let rsrc_size = u32_le(&dd_rsrc, 4)?;
    if rsrc_rva == 0 || rsrc_size < 16 { return None; }

    let rsrc_base = base.checked_add(rsrc_rva as u64)?;
    Some((rsrc_base, rsrc_size as u64))
}

pub(crate) fn resource_leaf(p: &Process, base: u64, kind: u64, id: u64, lcid: u32, wide:bool) -> Option<u64> {
    let (rsrc_base, size) = resource_root(p, base)?;
    let type_entry = find_rsrc_entry(p, rsrc_base, size, 0, Some((kind,wide)), 0)?;
    if type_entry & 0x8000_0000 == 0 { return None; }
    if (type_entry & 0x7fff_ffff) as u64 > size - 16 { return None; }
    let name_entry = find_rsrc_entry(p, rsrc_base, size, type_entry & 0x7FFF_FFFF, Some((id,wide)), 0)?;
    if name_entry & 0x8000_0000 == 0 { return None; }
    if (name_entry & 0x7fff_ffff) as u64 > size - 16 { return None; }
    let lang_entry = find_rsrc_entry(p, rsrc_base, size, name_entry & 0x7FFF_FFFF, None, lcid)?;
    if lang_entry & 0x8000_0000 != 0 { return None; }

    if lang_entry as u64 > size - 16 { return None; }
    rsrc_base.checked_add(lang_entry as u64)
}

fn read_rt_string_bundle(p: &Process, base: u64, u_id: u32, lcid: u32) -> Option<(u64, Vec<u8>)> {
    let leaf = resource_leaf(p, base, 6, (u_id >> 4) as u64 + 1, lcid,true)?;
    let data_entry = copy_in(p, leaf, 16).ok()?;
    let data_rva = u32_le(&data_entry, 0)?;
    let data_size = u32_le(&data_entry, 4)? as usize;
    if data_rva == 0 || data_size == 0 || data_size > 256 * 1024 { return None; }
    let data_va = base.checked_add(data_rva as u64)?;
    let bundle = copy_in(p, data_va, data_size as u64).ok()?;
    Some((data_va, bundle))
}

fn load_string_w(p: &Arc<Process>, a: [u64; 4]) -> Result<u64, i64> {
    let cch_max = a[3] as i32;
    if cch_max < 0 || a[2] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
    let (base, lcid) = with(p, |s| {
        let b = if a[0] == 0 { s.image_base } else { a[0] };
        let l = s.thread_locales.get(&sched::current_tid()).copied().unwrap_or(0x0409);
        (b, l)
    });
    if base == 0 || module_group(base).is_some() {
        return fail(p, ERROR_RESOURCE_NAME_NOT_FOUND, 0);
    }
    let u_id = a[1] as u32;
    let Some((data_va, bundle)) = read_rt_string_bundle(p, base, u_id, lcid) else {
        return fail(p, ERROR_RESOURCE_NAME_NOT_FOUND, 0);
    };
    let Some((str_off, char_len)) = rt_string_from_bundle(&bundle, (u_id & 0x0F) as usize) else {
        return fail(p, ERROR_RESOURCE_NAME_NOT_FOUND, 0);
    };
    if cch_max == 0 {
        put64(p, a[2], data_va + str_off as u64)?;
        return ok_clear(p, char_len as u64);
    }
    let copy_chars = char_len.min((cch_max - 1) as usize);
    let mut out = Vec::with_capacity(copy_chars * 2 + 2);
    out.extend_from_slice(&bundle[str_off..str_off + copy_chars * 2]);
    out.extend_from_slice(&[0, 0]);
    copy_out(p, a[2], &out)?;
    ok_clear(p, copy_chars as u64)
}

fn build_logfont_w(height: i32) -> [u8; 92] {
    let mut lf = [0u8; 92];
    lf[0..4].copy_from_slice(&height.to_le_bytes());
    lf[16..20].copy_from_slice(&400i32.to_le_bytes()); // FW_NORMAL
    lf[23] = 1; // DEFAULT_CHARSET
    for (i, ch) in "Segoe UI".encode_utf16().enumerate() {
        let off = 28 + i * 2;
        lf[off..off + 2].copy_from_slice(&ch.to_le_bytes());
    }
    lf
}

fn build_nonclient_metrics_w(cb_size: u32) -> Option<Vec<u8>> {
    if cb_size != 500 && cb_size != 504 { return None; }
    let mut buf = vec![0u8; cb_size as usize];
    let lf = build_logfont_w(-12);
    buf[0..4].copy_from_slice(&cb_size.to_le_bytes());
    buf[4..8].copy_from_slice(&1i32.to_le_bytes());    // iBorderWidth
    buf[8..12].copy_from_slice(&17i32.to_le_bytes());  // iScrollWidth
    buf[12..16].copy_from_slice(&17i32.to_le_bytes()); // iScrollHeight
    buf[16..20].copy_from_slice(&34i32.to_le_bytes()); // iCaptionWidth
    buf[20..24].copy_from_slice(&22i32.to_le_bytes()); // iCaptionHeight
    buf[24..116].copy_from_slice(&lf);                 // lfCaptionFont
    buf[116..120].copy_from_slice(&17i32.to_le_bytes()); // iSmCaptionWidth
    buf[120..124].copy_from_slice(&17i32.to_le_bytes()); // iSmCaptionHeight
    buf[124..216].copy_from_slice(&lf);                  // lfSmCaptionFont
    buf[216..220].copy_from_slice(&19i32.to_le_bytes()); // iMenuWidth
    buf[220..224].copy_from_slice(&19i32.to_le_bytes()); // iMenuHeight
    buf[224..316].copy_from_slice(&lf);                  // lfMenuFont
    buf[316..408].copy_from_slice(&lf);                  // lfStatusFont
    buf[408..500].copy_from_slice(&lf);                  // lfMessageFont
    if cb_size == 504 {
        buf[500..504].copy_from_slice(&4i32.to_le_bytes()); // iPaddedBorderWidth
    }
    Some(buf)
}

fn system_parameters_info_w(p: &Arc<Process>, a: [u64; 4]) -> Result<u64, i64> {
    let action = a[0] as u32;
    let ui_param = a[1] as u32;
    let pv_param = a[2];
    match action {
        0x0030 => { // SPI_GETWORKAREA
            if pv_param == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let (sw, sh) = crate::ui::fb::size().unwrap_or((1024, 768));
            let mut rect = [0u8; 16];
            rect[8..12].copy_from_slice(&(sw as i32).to_le_bytes());
            rect[12..16].copy_from_slice(&(sh.saturating_sub(48) as i32).to_le_bytes());
            copy_out(p, pv_param, &rect)?;
            ok_clear(p, 1)
        }
        0x0029 => { // SPI_GETNONCLIENTMETRICS
            if pv_param == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let caller_cb = get32(p, pv_param)?;
            let cb_size = if caller_cb != 0 { caller_cb } else { ui_param };
            let Some(buf) = build_nonclient_metrics_w(cb_size) else {
                return fail(p, ERROR_INVALID_PARAMETER, 0);
            };
            copy_out(p, pv_param, &buf)?;
            ok_clear(p, 1)
        }
        0x001F => { // SPI_GETICONTITLELOGFONT
            if pv_param == 0 || (ui_param != 0 && ui_param < 92) {
                return fail(p, ERROR_INVALID_PARAMETER, 0);
            }
            copy_out(p, pv_param, &build_logfont_w(-12))?;
            ok_clear(p, 1)
        }
        0x0042 => { // SPI_GETHIGHCONTRAST (HKUX-06-10)
            if pv_param == 0 || (ui_param != 0 && ui_param < 16) {
                return fail(p, ERROR_INVALID_PARAMETER, 0);
            }
            let caller_cb = get32(p, pv_param)?;
            if caller_cb != 0 && caller_cb != 16 {
                return fail(p, ERROR_INVALID_PARAMETER, 0);
            }
            let mut hc = [0u8; 16];
            hc[0..4].copy_from_slice(&16u32.to_le_bytes());
            let flags = if crate::ui::kit::active_colors().is_high_contrast() {
                hkos_kernel::win32_gui::HCF_HIGHCONTRASTON
            } else {
                0
            };
            hc[4..8].copy_from_slice(&flags.to_le_bytes());
            copy_out(p, pv_param, &hc)?;
            ok_clear(p, 1)
        }
        0x0048 => { // SPI_GETANIMATION
            if pv_param == 0 || (ui_param != 0 && ui_param < 8) {
                return fail(p, ERROR_INVALID_PARAMETER, 0);
            }
            let caller_cb = get32(p, pv_param)?;
            if caller_cb != 0 && caller_cb != 8 {
                return fail(p, ERROR_INVALID_PARAMETER, 0);
            }
            let mut anim = [0u8; 8];
            anim[0..4].copy_from_slice(&8u32.to_le_bytes());
            copy_out(p, pv_param, &anim)?;
            ok_clear(p, 1)
        }
        _ => fail(p, ERROR_INVALID_PARAMETER, 0),
    }
}

// exports:user32
fn user32_extra(p: &Arc<Process>, _f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    match name {
        "SetUserObjectInformationW" | "SetUserObjectInformationA" => Some((|| {
            // UOI_TIMERPROC_EXCEPTION_SUPPRESSION. WM_TIMER callbacks already
            // propagate faults through the normal guest exception path.
            if a[1] as u32 != 7 || a[3] as u32 != 4 || a[2] == 0 {
                return fail(p, ERROR_INVALID_PARAMETER, 0);
            }
            if a[0] != u64::MAX { return fail(p, ERROR_INVALID_HANDLE, 0); }
            if get32(p, a[2])? != 0 { return fail(p, 50, 0); } // ERROR_NOT_SUPPORTED
            Ok(1)
        })()),
        "CharLowerW" | "CharUpperW" => Some(char_case_w(p, a, name=="CharUpperW")),
        "LoadStringW" => Some(load_string_w(p, a)),
        "SystemParametersInfoW" => Some(system_parameters_info_w(p, a)),
        "OemToCharA" => Some(oem_to_char_a(p, a)),
        "OemToCharW" => Some(oem_to_char_w(p, a)),
        "CharToOemA" => Some(char_to_oem_a(p, a)),
        "CharToOemW" => Some(char_to_oem_w(p, a)),
        _ => None,
    }
}
// end exports

fn oem_to_char_a(p: &Arc<Process>, a: [u64; 4]) -> Result<u64, i64> {
    if a[0] == 0 || a[1] == 0 { return Ok(0); }
    let mut b = cstr_bytes(p, a[0], 65536)?;
    b.push(0);
    copy_out(p, a[1], &b)?;
    Ok(1)
}

fn oem_to_char_w(p: &Arc<Process>, a: [u64; 4]) -> Result<u64, i64> {
    if a[0] == 0 || a[1] == 0 { return Ok(0); }
    let s = cstr_a(p, a[0])?;
    let mut out = Vec::with_capacity(s.len() * 2 + 2);
    for u in s.encode_utf16() { out.extend_from_slice(&u.to_le_bytes()); }
    out.extend_from_slice(&[0, 0]);
    copy_out(p, a[1], &out)?;
    Ok(1)
}

fn char_to_oem_a(p: &Arc<Process>, a: [u64; 4]) -> Result<u64, i64> {
    oem_to_char_a(p, a)
}

fn char_to_oem_w(p: &Arc<Process>, a: [u64; 4]) -> Result<u64, i64> {
    if a[0] == 0 || a[1] == 0 { return Ok(0); }
    let s = cstr_w(p, a[0])?;
    let mut out = s.into_bytes();
    out.push(0);
    copy_out(p, a[1], &out)?;
    Ok(1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CabHeaderInfo {
    cb_cabinet: u32,
    c_folders: u16,
    c_files: u16,
    set_id: u16,
    i_cabinet: u16,
    flags: u16,
}

fn parse_cab_header_exact(hdr: &[u8]) -> Option<CabHeaderInfo> {
    if hdr.len() < 36 || &hdr[0..4] != b"MSCF" {
        return None;
    }
    Some(CabHeaderInfo {
        cb_cabinet: u32::from_le_bytes(hdr[8..12].try_into().ok()?),
        c_folders: u16::from_le_bytes(hdr[26..28].try_into().ok()?),
        c_files: u16::from_le_bytes(hdr[28..30].try_into().ok()?),
        set_id: u16::from_le_bytes(hdr[32..34].try_into().ok()?),
        i_cabinet: u16::from_le_bytes(hdr[34..36].try_into().ok()?),
        flags: u16::from_le_bytes(hdr[30..32].try_into().ok()?),
    })
}

fn decompress_cab_block(comp_type: u16, payload: &[u8], uncomp_len: usize) -> Option<Vec<u8>> {
    match comp_type & 0x000F {
        0 => {
            if payload.len() < uncomp_len { return None; }
            Some(payload[..uncomp_len].to_vec())
        }
        1 => {
            if payload.len() < 2 || &payload[0..2] != b"CK" { return None; }
            let out = miniz_oxide::inflate::decompress_to_vec(&payload[2..]).ok()?;
            if out.len() != uncomp_len { return None; }
            Some(out)
        }
        _ => None,
    }
}

// exports:cabinet
fn cabinet(p: &Arc<Process>, f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    match name {
        "FDICreate" => Some((|| {
            let pfnwrite = arg(p, f, 4)?;
            let pfnclose = arg(p, f, 5)?;
            let pfnseek = arg(p, f, 6)?;
            let perf = arg(p, f, 8)?;
            if a[0] == 0 || a[1] == 0 || a[2] == 0 || a[3] == 0 || pfnwrite == 0 || pfnclose == 0 || pfnseek == 0 {
                return Ok(0);
            }
            let ctx = FdiContext {
                pfnalloc: a[0], pfnfree: a[1], pfnopen: a[2], pfnread: a[3],
                pfnwrite, pfnclose, pfnseek, perf,
            };
            let h = with(p, |s| {
                let h = s.next_fdi;
                s.next_fdi += 1;
                s.fdi_contexts.insert(h, ctx);
                h
            });
            Ok(h)
        })()),
        "FDIDestroy" => Some(Ok(with(p, |s| s.fdi_contexts.remove(&a[0]).is_some()) as u64)),
        "FDIIsCabinet" => Some((|| {
            if with(p, |s| !s.fdi_contexts.contains_key(&a[0])) {
                return Ok(0);
            }
            let hf = a[1];
            let pfdici = a[2];
            let fd = h2fd(hf).unwrap_or(hf);
            let Ok(hdr) = pread_fd(p, fd, 0, 36) else { return Ok(0); };
            let Some(info) = parse_cab_header_exact(&hdr) else {
                return Ok(0);
            };
            if pfdici != 0 {
                let mut out = [0u8; 24];
                out[0..4].copy_from_slice(&info.cb_cabinet.to_le_bytes());
                out[4..6].copy_from_slice(&info.c_folders.to_le_bytes());
                out[6..8].copy_from_slice(&info.c_files.to_le_bytes());
                out[8..10].copy_from_slice(&info.set_id.to_le_bytes());
                out[10..12].copy_from_slice(&info.i_cabinet.to_le_bytes());
                out[12..16].copy_from_slice(&((info.flags & 4 != 0) as u32).to_le_bytes());
                out[16..20].copy_from_slice(&((info.flags & 1 != 0) as u32).to_le_bytes());
                out[20..24].copy_from_slice(&((info.flags & 2 != 0) as u32).to_le_bytes());
                copy_out(p, pfdici, &out)?;
            }
            Ok(1)
        })()),
        "FDICopy" => Some((|| {
            let ctx = with(p, |s| s.fdi_contexts.get(&a[0]).copied());
            let Some(ctx) = ctx else { return Ok(0); };
            let pfnfdin = arg(p, f, 4)?;
            if a[1] == 0 || a[2] == 0 || pfnfdin == 0 {
                return Ok(0);
            }
            let cab_name = cstr_a(p, a[1])?;
            let cab_path = cstr_a(p, a[2])?;
            let full_win = if cab_path.ends_with(['\\', '/']) || cab_path.is_empty() {
                format!("{}{}", cab_path, cab_name)
            } else {
                format!("{}\\{}", cab_path, cab_name)
            };
            let hkos_path = win_path(p, &full_win);
            let Ok(data) = crate::fs::read_all(&hkos_path) else {
                if ctx.perf != 0 {
                    let mut erf = [0u8; 12];
                    erf[0..4].copy_from_slice(&1u32.to_le_bytes()); // FDIERROR_CABINET_NOT_FOUND
                    erf[8..12].copy_from_slice(&1u32.to_le_bytes());
                    let _ = copy_out(p, ctx.perf, &erf);
                }
                return Ok(0);
            };
            if parse_cab_header_exact(&data).is_none() {
                if ctx.perf != 0 {
                    let mut erf = [0u8; 12];
                    erf[0..4].copy_from_slice(&2u32.to_le_bytes()); // FDIERROR_NOT_A_CABINET
                    erf[8..12].copy_from_slice(&1u32.to_le_bytes());
                    let _ = copy_out(p, ctx.perf, &erf);
                }
                return Ok(0);
            }
            // FDI callback extraction is not implemented. Header recognition above
            // is a diagnostic-only result and must never be reported as extraction.
            if ctx.perf != 0 {
                let mut erf = [0u8; 12];
                erf[0..4].copy_from_slice(&3u32.to_le_bytes()); // FDIERROR_UNKNOWN_CABINET
                erf[8..12].copy_from_slice(&1u32.to_le_bytes());
                let _ = copy_out(p, ctx.perf, &erf);
            }
            Ok(0)
        })()),
        _ => None,
    }
}
// end exports

fn utf16_unit_to_lower(u: u16) -> u16 {
    char::from_u32(u as u32)
        .and_then(|c| {
            let mut it = c.to_lowercase();
            let first = it.next()?;
            if it.next().is_none() && (first as u32) <= 0xFFFF {
                Some(first as u16)
            } else {
                None
            }
        })
        .unwrap_or(u)
}

fn char_case_w(p: &Arc<Process>, a: [u64; 4], upper:bool) -> Result<u64, i64> {
    let convert=|unit:u16|{
        if !upper{return utf16_unit_to_lower(unit)}
        let Some(ch)=char::from_u32(unit as u32)else{return unit};
        let mut chars=ch.to_uppercase();
        match (chars.next(),chars.next()){(Some(c),None) if c.len_utf16()==1=>c as u16,_=>unit}
    };
    if (a[0] >> 16) == 0 {
        return Ok(convert(a[0] as u16) as u64);
    }
    let units = read_units(p, a[0], true, 65536)?;
    let mut bytes = Vec::with_capacity(units.len() * 2);
    for u in units {
        bytes.extend_from_slice(&convert(u).to_le_bytes());
    }
    copy_out(p, a[0], &bytes)?;
    Ok(a[0])
}

fn locale_info_en_us(lctype: u32) -> Option<&'static str> {
    match lctype & 0x0FFF_FFFF {
        0x0001 | 0x0009 => Some("0409"),                    // LOCALE_ILANGUAGE / LOCALE_IDEFAULTLANGUAGE
        0x0002 => Some("English (United States)"),          // LOCALE_SLANGUAGE
        0x0003 => Some("ENU"),                              // LOCALE_SABBREVLANGNAME
        0x0004 | 0x1001 => Some("English"),                 // LOCALE_SNATIVELANGNAME / LOCALE_SENGLANGUAGE
        0x0005 | 0x000A => Some("1"),                       // LOCALE_ICOUNTRY / LOCALE_IDEFAULTCOUNTRY
        0x0006 | 0x0008 | 0x1002 => Some("United States"),  // LOCALE_SCOUNTRY / SNATIVECTRYNAME / SENGCOUNTRY
        0x0007 => Some("USA"),                              // LOCALE_SABBREVCTRYNAME
        0x000B => Some("437"),                              // LOCALE_IDEFAULTCODEPAGE
        0x1004 => Some("1252"),                             // LOCALE_IDEFAULTANSICODEPAGE
        0x1005 => Some("10000"),                            // LOCALE_IDEFAULTMACCODEPAGE
        0x000C | 0x000F | 0x0017 => Some(","),              // LOCALE_SLIST / STHOUSAND / SMONTHOUSANDSEP
        0x000D => Some("1"),                                // LOCALE_IMEASURE
        0x000E | 0x0016 => Some("."),                       // LOCALE_SDECIMAL / SMONDECIMALSEP
        0x0010 | 0x0018 => Some("3;0"),                     // LOCALE_SGROUPING / SMONGROUPING
        0x0011 | 0x0019 => Some("2"),                       // LOCALE_IDIGITS / ICURRDIGITS
        0x0012 | 0x0013 | 0x0025 => Some("1"),              // LOCALE_ILZERO / INEGNUMBER / ICENTURY
        0x0014 => Some("$"),                                // LOCALE_SCURRENCY
        0x0015 => Some("USD"),                              // LOCALE_SINTLSYMBOL
        0x001B | 0x001C => Some("0"),                       // LOCALE_ICURRENCY / INEGCURR
        0x001D => Some("/"),                                // LOCALE_SDATE
        0x001E => Some(":"),                                // LOCALE_STIME
        0x001F => Some("M/d/yyyy"),                         // LOCALE_SSHORTDATE
        0x0020 => Some("dddd, MMMM d, yyyy"),               // LOCALE_SLONGDATE
        0x1003 => Some("h:mm:ss tt"),                       // LOCALE_STIMEFORMAT
        0x0021 | 0x0022 | 0x0023 | 0x0026 => Some("0"),     // LOCALE_IDATE / ILDATE / ITIME / ITLZERO
        0x0028 => Some("AM"),                               // LOCALE_S1159
        0x0029 => Some("PM"),                               // LOCALE_S2359
        0x0050 => Some(""),                                 // LOCALE_SPOSITIVESIGN
        0x0051 => Some("-"),                                // LOCALE_SNEGATIVESIGN
        0x0059 => Some("en"),                               // LOCALE_SISO639LANGNAME
        0x005A => Some("US"),                               // LOCALE_SISO3166CTRYNAME
        0x005C => Some("en-US"),                            // LOCALE_SNAME
        0x007A => Some("MMMM yyyy"),                        // LOCALE_SYEARMONTH
        _ => None,
    }
}

fn get_locale_info(p: &Arc<Process>, a: [u64; 4], wide:bool, neutral:bool) -> Result<u64, i64> {
    let lctype = a[1] as u32;
    let lp_data = a[2];
    let cch_data = a[3] as u32 as i32;
    if cch_data < 0 || (cch_data > 0 && lp_data == 0) {
        return fail(p, ERROR_INVALID_PARAMETER, 0);
    }
    let value = match lctype & 0x0fff_ffff {
        0x005c if neutral => Some("en"),
        0x006d => Some(if neutral { "" } else { "en" }),
        0x0071 => Some(if neutral { "1" } else { "0" }),
        0x0001 if neutral => Some("0009"),
        _ => locale_info_en_us(lctype),
    };
    let Some(val) = value else {
        return fail(p, ERROR_INVALID_FLAGS, 0);
    };
    if (lctype & 0x2000_0000) != 0 {
        let num = match lctype & 0x0FFF_FFFF {
            0x0001 if neutral => 9,
            0x0001 | 0x0009 => 0x0409u32,
            _ => match val.parse::<u32>() {
                Ok(n) => n,
                Err(_) => return fail(p, ERROR_INVALID_FLAGS, 0),
            },
        };
        if cch_data == 0 {
            return ok_clear(p, if wide{2}else{4});
        }
        if cch_data < if wide{2}else{4} {
            return fail(p, ERROR_INSUFFICIENT_BUFFER, 0);
        }
        copy_out(p, lp_data, &num.to_le_bytes())?;
        return ok_clear(p, if wide{2}else{4});
    }
    let needed = if wide {val.encode_utf16().count()+1}else{val.len()+1};
    if cch_data == 0 {
        return ok_clear(p, needed as u64);
    }
    if (cch_data as usize) < needed {
        return fail(p, ERROR_INSUFFICIENT_BUFFER, 0);
    }
    let buf:Vec<u8>=if wide{val.encode_utf16().chain(core::iter::once(0)).flat_map(u16::to_le_bytes).collect()}
        else{val.bytes().chain(core::iter::once(0)).collect()};
    copy_out(p, lp_data, &buf)?;
    ok_clear(p, needed as u64)
}

fn lookup_sid_account(sid: &[u8]) -> Option<(&'static str, &'static str, u32)> {
    if sid.len() < 8 || sid[0] != 1 {
        return None;
    }
    let sub_count = sid[1] as usize;
    if sid.len() != 8 + sub_count * 4 {
        return None;
    }
    let auth = &sid[2..8];
    let sub = |i: usize| -> u32 {
        let off = 8 + i * 4;
        u32::from_le_bytes([sid[off], sid[off + 1], sid[off + 2], sid[off + 3]])
    };
    if auth == [0, 0, 0, 0, 0, 1] && sub_count == 1 && sub(0) == 0 {
        return Some(("Everyone", "", 5));
    }
    if auth != [0, 0, 0, 0, 0, 5] {
        return None;
    }
    match sub_count {
        1 if sub(0) == 18 => Some(("SYSTEM", "NT AUTHORITY", 5)),
        2 if sub(0) == 32 && sub(1) == 544 => Some(("Administrators", "BUILTIN", 4)),
        2 if sub(0) == 32 && sub(1) == 545 => Some(("Users", "BUILTIN", 4)),
        5 if sub(0) == 21 && sub(1) == 0x1122_3344 && sub(2) == 0x5566_7788 && sub(3) == 0x99aa_bbcc => {
            Some(("user", "HKOS", 1))
        }
        _ => None,
    }
}

fn lookup_account_sid_a(p: &Arc<Process>, f: &TrapFrame, a: [u64; 4]) -> Result<u64, i64> {
    let sid_ptr = a[1];
    let name_ptr = a[2];
    let cch_name_ptr = a[3];
    let domain_ptr = arg(p, f, 4)?;
    let cch_domain_ptr = arg(p, f, 5)?;
    let pe_use_ptr = arg(p, f, 6)?;
    if sid_ptr == 0 || cch_name_ptr == 0 || cch_domain_ptr == 0 || pe_use_ptr == 0 {
        return fail(p, ERROR_INVALID_PARAMETER, 0);
    }
    let sid = match read_guest_sid(p, sid_ptr) {
        Ok(s) => s,
        Err(e) => return fail(p, e, 0),
    };
    let Some((acct, dom, sid_use)) = lookup_sid_account(&sid) else {
        return fail(p, ERROR_NONE_MAPPED, 0);
    };
    let cap_name = get32(p, cch_name_ptr)? as usize;
    let cap_dom = get32(p, cch_domain_ptr)? as usize;
    let need_name = acct.len() + 1;
    let need_dom = dom.len() + 1;
    if cap_name < need_name || cap_dom < need_dom || name_ptr == 0 || domain_ptr == 0 {
        put32(p, cch_name_ptr, need_name as u32)?;
        put32(p, cch_domain_ptr, need_dom as u32)?;
        return fail(p, ERROR_INSUFFICIENT_BUFFER, 0);
    }
    let mut name_buf = Vec::with_capacity(need_name);
    name_buf.extend_from_slice(acct.as_bytes());
    name_buf.push(0);
    copy_out(p, name_ptr, &name_buf)?;

    let mut dom_buf = Vec::with_capacity(need_dom);
    dom_buf.extend_from_slice(dom.as_bytes());
    dom_buf.push(0);
    copy_out(p, domain_ptr, &dom_buf)?;

    put32(p, cch_name_ptr, acct.len() as u32)?;
    put32(p, cch_domain_ptr, dom.len() as u32)?;
    put32(p, pe_use_ptr, sid_use)?;
    ok_clear(p, 1)
}

fn unimplemented(p: Arc<Process>, dll: &str, name: &str) -> Result<u64, i64> {
    crate::kprintln!("HKOS_WIN_UNIMPLEMENTED pid={} {}!{}", p.pid, dll, name);
    let msg = format!("This Windows program needs {}!{}, which HKOS does not provide yet.\n", dll, name);
    let _ = crate::linux::write_fd(&p, 2, msg.as_bytes());
    crate::win_user::gone(p.pid);
    crate::syscall::kill_siblings_and_exit(p, 0xC000_0139u32 as i64) // STATUS_ENTRYPOINT_NOT_FOUND
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wave9_dll_groups_and_exports_registered() {
        assert_eq!(group("bcrypt.dll"), Some("kernel32"));
        assert_eq!(group("version.dll"), Some("version"));
        assert_eq!(group("dxgi.dll"), Some("dxgi"));
        assert_eq!(group("d3d11.dll"), Some("d3d11"));
        assert_eq!(group("api-ms-win-core-file-l1-1-0.dll"), Some("kernel32"));
        assert_eq!(group("ext-ms-win-ntuser-window-l1-1-0.dll"), Some("user32"));
        assert_eq!(group("api-ms-win-unknown-l1-1-0.dll"), None);
        assert!(implemented("kernel32", "BCryptGenRandom"));
        assert!(implemented("kernel32", "K32GetProcessMemoryInfo"));
        assert!(implemented("psapi", "GetProcessMemoryInfo"));
        assert!(implemented("user32", "MessageBoxA"));
        assert!(!implemented("user32", "GetLastError"));
        assert!(!implemented("kernel32", "MessageBoxA"));
        for name in [
            "GetFileVersionInfoSizeA", "GetFileVersionInfoSizeW",
            "GetFileVersionInfoA", "GetFileVersionInfoW",
            "VerQueryValueA", "VerQueryValueW",
        ] {
            assert!(implemented("version", name), "missing version!{name}");
        }
        for name in ["CreateDXGIFactory", "CreateDXGIFactory1", "CreateDXGIFactory2"] {
            assert!(implemented("dxgi", name), "missing dxgi!{name}");
        }
        for name in ["D3D11CreateDevice", "D3D11CreateDeviceAndSwapChain"] {
            assert!(implemented("d3d11", name), "missing d3d11!{name}");
        }
        for name in ["qsort", "_flushall", "acos", "strtok_s", "_gmtime64_s"] {
            assert!(!implemented("msvcrt", name), "unsupported msvcrt!{name} must not be advertised");
        }
        for name in ["InternetConnectW", "HttpOpenRequestW", "HttpSendRequestW", "InternetCrackUrlW"] {
            assert!(!implemented("wininet", name), "unsupported wininet!{name} must not be advertised");
        }
        for name in ["WSACreateEvent", "WSARecv", "WSASendTo", "getpeername", "shutdown"] {
            assert!(!implemented("ws2_32", name), "unsupported ws2_32!{name} must not be advertised");
        }
        for name in [
            "OpenClipboard", "SetClipboardData", "CheckMenuRadioItem",
            "DestroyCursor",
            "GetSysColorBrush", "ShowCursor",
        ] {
            assert!(!implemented("user32", name), "unsupported user32!{name} must not be advertised");
        }
        for name in ["CreateDIBSection", "SetTextAlign", "SetStretchBltMode", "SetROP2"] {
            assert!(!implemented("gdi32", name), "unsupported gdi32!{name} must not be advertised");
        }
        for name in ["GdiFlush","GetMapMode","SetMapMode","CreateBitmap","DPtoLP","LPtoDP"] {
            assert!(implemented("gdi32", name));
        }
        for api in ["CryptAcquireContextA","CryptAcquireContextW","CryptGenRandom","CryptReleaseContext"] {
            assert!(implemented("kernel32",api));
        }
        for name in [
            "Beep", "CreateTimerQueueTimer", "DeleteTimerQueueTimer",
            "EnumResourceLanguagesA", "EnumSystemLocalesA", "GetThreadContext",
            "GetProcessWorkingSetSize", "GetThreadTimes",
            "OpenThread",
            "RevertToSelf", "SetKernelObjectSecurity",
            "SetNamedPipeHandleState", "SetThreadContext", "SetThreadToken",
            "TerminateThread", "TransactNamedPipe",
        ] {
            assert!(!implemented("kernel32", name), "unsupported kernel32!{name} must not be advertised");
        }
        assert!(implemented("kernel32", "GlobalMemoryStatus"));
        assert!(implemented("kernel32", "GlobalMemoryStatusEx"));
    }

    #[test]
    fn wave9_version_resource_and_fixed_file_info_parsing() {
        assert_eq!(extract_pe_version_resource(&[]), None);
        assert_eq!(extract_pe_version_resource(b"not a pe"), None);

        let mut vs = vec![0u8; 92];
        vs[0..2].copy_from_slice(&92u16.to_le_bytes()); // wLength
        vs[2..4].copy_from_slice(&52u16.to_le_bytes()); // wValueLength
        for (i, ch) in "VS_VERSION_INFO\0".encode_utf16().enumerate() {
            vs[6 + i * 2..8 + i * 2].copy_from_slice(&ch.to_le_bytes());
        }
        vs[40..44].copy_from_slice(&0xFEEF_04BDu32.to_le_bytes());
        assert_eq!(find_vs_fixed_file_info(&vs), Some((40, 52)));
        vs[40..44].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(find_vs_fixed_file_info(&vs), None);
    }

    #[test]
    fn wave10_exports_registered() {
        for name in [
            "QueueUserAPC", "SleepEx", "WaitForSingleObjectEx", "WaitForMultipleObjectsEx", "NtTestAlert",
            "GetOverlappedResult", "GetOverlappedResultEx", "CancelIo", "CancelIoEx",
            "CreateStreamOnHGlobal", "GetHGlobalFromStream",
        ] {
            assert!(implemented("kernel32", name), "missing kernel32!{name}");
        }
        assert!(group("ole32.dll") == Some("kernel32"));
        assert!(group("ntdll.dll") == Some("kernel32"));
    }

    #[test]
    fn wave10_com_iid_and_stream_seek_and_overlapped_helpers() {
        assert!(com_supports_iid(ComVtableKind::Unknown, &IID_IUNKNOWN));
        assert!(!com_supports_iid(ComVtableKind::Unknown, &IID_ISTREAM));
        assert!(com_supports_iid(ComVtableKind::ClassFactory, &IID_ICLASSFACTORY));
        assert!(com_supports_iid(ComVtableKind::Dispatch, &IID_IDISPATCH));
        assert!(com_supports_iid(ComVtableKind::Stream, &IID_ISTREAM));
        assert!(com_supports_iid(ComVtableKind::Stream, &IID_ISEQUENTIALSTREAM));
        assert!(com_supports_iid(ComVtableKind::PersistFile, &IID_IPERSISTFILE));
        assert!(com_supports_iid(ComVtableKind::PersistFile, &IID_IPERSIST));

        assert_eq!(stream_seek_pos(5, 10, 3, 0), Some(3));
        assert_eq!(stream_seek_pos(5, 10, 2, 1), Some(7));
        assert_eq!(stream_seek_pos(5, 10, -3, 2), Some(7));
        assert_eq!(stream_seek_pos(5, 10, -1, 0), None);
        assert_eq!(stream_seek_pos(5, 10, 0, 99), None);

        assert_eq!(overlapped_status_to_win32(0), 0);
        assert_eq!(overlapped_status_to_win32(STATUS_PENDING), ERROR_IO_INCOMPLETE);
        assert_eq!(overlapped_status_to_win32(STATUS_CANCELLED), ERROR_OPERATION_ABORTED);
        assert_eq!(overlapped_status_to_win32(STATUS_END_OF_FILE), ERROR_HANDLE_EOF);
    }

    #[test]
    fn wave11_exports_registered() {
        for name in [
            "CreateIoCompletionPort", "GetQueuedCompletionStatus", "GetQueuedCompletionStatusEx", "PostQueuedCompletionStatus",
            "CreateNamedPipeA", "CreateNamedPipeW", "ConnectNamedPipe", "DisconnectNamedPipe",
            "WaitNamedPipeA", "WaitNamedPipeW", "PeekNamedPipe",
            "InitializeSRWLock", "AcquireSRWLockExclusive", "AcquireSRWLockShared",
            "ReleaseSRWLockExclusive", "ReleaseSRWLockShared",
            "InitializeConditionVariable", "SleepConditionVariableSRW",
            "WakeConditionVariable", "WakeAllConditionVariable",
        ] {
            assert!(implemented("kernel32", name), "missing kernel32!{name}");
        }
    }

    #[test]
    fn wave11_iocp_queue_fifo_and_batch_pop() {
        let mut port = IocpPort { _max_concurrency: 2, queue: VecDeque::new() };
        assert_eq!(iocp_push_packet(&mut port, IocpPacket { status: 0, bytes: 10, key: 1, overlapped: 0x1000 }), Ok(()));
        assert_eq!(iocp_push_packet(&mut port, IocpPacket { status: 0, bytes: 20, key: 2, overlapped: 0x2000 }), Ok(()));
        assert_eq!(iocp_push_packet(&mut port, IocpPacket { status: 0, bytes: 30, key: 3, overlapped: 0x3000 }), Ok(()));

        let batch = iocp_pop_packets(&mut port, 2);
        assert_eq!(batch, vec![
            IocpPacket { status: 0, bytes: 10, key: 1, overlapped: 0x1000 },
            IocpPacket { status: 0, bytes: 20, key: 2, overlapped: 0x2000 },
        ]);
        let rest = iocp_pop_packets(&mut port, 4);
        assert_eq!(rest, vec![IocpPacket { status: 0, bytes: 30, key: 3, overlapped: 0x3000 }]);
        assert!(iocp_pop_packets(&mut port, 4).is_empty());
    }

    #[test]
    fn wave11_named_pipe_name_and_buffer_semantics() {
        assert_eq!(normalize_pipe_name(r"\\.\pipe\MyPipe"), Some(String::from("mypipe")));
        assert_eq!(normalize_pipe_name(r"\\?\pipe\Sub\Pipe"), Some(String::from(r"sub\pipe")));
        assert_eq!(normalize_pipe_name("//./pipe/ipc"), Some(String::from("ipc")));
        assert_eq!(normalize_pipe_name(r"\\.\pipe\"), None);
        assert_eq!(normalize_pipe_name(r"C:\tmp\file"), None);

        // Byte mode
        let mut buf = VecDeque::new();
        let mut msgs = VecDeque::new();
        pipe_write_to_buf(&mut buf, &mut msgs, false, b"hello ");
        pipe_write_to_buf(&mut buf, &mut msgs, false, b"world");
        let (peek, total, left) = pipe_peek_from_buf(&buf, &msgs, false, 5);
        assert_eq!(peek, b"hello");
        assert_eq!(total, 11);
        assert_eq!(left, 0);
        let (read, more) = pipe_read_from_buf(&mut buf, &mut msgs, false, 6);
        assert_eq!(read, b"hello ");
        assert!(!more);

        // Message mode
        let mut mbuf = VecDeque::new();
        let mut mmsgs = VecDeque::new();
        pipe_write_to_buf(&mut mbuf, &mut mmsgs, true, b"abcdef");
        pipe_write_to_buf(&mut mbuf, &mut mmsgs, true, b"xy");
        let (mpeek, mtotal, mleft) = pipe_peek_from_buf(&mbuf, &mmsgs, true, 2);
        assert_eq!(mpeek, b"ab");
        assert_eq!(mtotal, 8);
        assert_eq!(mleft, 4);
        let (mread1, mmore1) = pipe_read_from_buf(&mut mbuf, &mut mmsgs, true, 4);
        assert_eq!(mread1, b"abcd");
        assert!(mmore1);
        let (mread2, mmore2) = pipe_read_from_buf(&mut mbuf, &mut mmsgs, true, 16);
        assert_eq!(mread2, b"ef");
        assert!(!mmore2);
        let (mread3, mmore3) = pipe_read_from_buf(&mut mbuf, &mut mmsgs, true, 16);
        assert_eq!(mread3, b"xy");
        assert!(!mmore3);
    }

    #[test]
    fn wave12_exports_registered() {
        assert_eq!(group("advapi32.dll"), Some("kernel32"));
        for name in [
            "CreateJobObjectA", "CreateJobObjectW", "OpenJobObjectA", "OpenJobObjectW",
            "AssignProcessToJobObject", "QueryInformationJobObject", "SetInformationJobObject",
            "TerminateJobObject", "IsProcessInJob",
            "OpenProcessToken", "OpenThreadToken", "GetTokenInformation", "CheckTokenMembership",
            "AllocateAndInitializeSid", "FreeSid", "EqualSid", "GetLengthSid", "CopySid",
            "CreateWaitableTimerA", "CreateWaitableTimerW", "CreateWaitableTimerExW",
            "SetWaitableTimer", "CancelWaitableTimer",
        ] {
            assert!(implemented("kernel32", name), "missing kernel32!{name}");
        }
    }

    #[test]
    fn wave12_job_object_limits_and_accounting() {
        let mut job = JobObject::default();
        let mut ext = vec![0u8; 144];
        ext[16..20].copy_from_slice(&(JOB_OBJECT_LIMIT_ACTIVE_PROCESS | 0x2000).to_le_bytes());
        ext[40..44].copy_from_slice(&1u32.to_le_bytes()); // ActiveProcessLimit = 1
        ext[112..120].copy_from_slice(&(64 * 1024 * 1024u64).to_le_bytes());
        ext[120..128].copy_from_slice(&(128 * 1024 * 1024u64).to_le_bytes());
        assert_eq!(job_set_info(&mut job, 9, &ext), Ok(()));

        assert_eq!(job_assign_process(&mut job, 100), Ok(()));
        assert_eq!(job_assign_process(&mut job, 100), Ok(())); // idempotent for same pid
        assert_eq!(job_assign_process(&mut job, 101), Err(ERROR_NOT_ENOUGH_QUOTA));

        let q_ext = job_query_info(&job, 9, 144).unwrap();
        assert_eq!(u32::from_le_bytes(q_ext[16..20].try_into().unwrap()), JOB_OBJECT_LIMIT_ACTIVE_PROCESS | 0x2000);
        assert_eq!(u64::from_le_bytes(q_ext[112..120].try_into().unwrap()), 64 * 1024 * 1024);

        let q_pids = job_query_info(&job, 3, 16).unwrap();
        assert_eq!(u32::from_le_bytes(q_pids[0..4].try_into().unwrap()), 1);
        assert_eq!(u64::from_le_bytes(q_pids[8..16].try_into().unwrap()), 100);

        let q_acct = job_query_info(&job, 1, 48).unwrap();
        assert_eq!(u32::from_le_bytes(q_acct[40..44].try_into().unwrap()), 1);

        let mut iocp = [0u8; 16];
        iocp[0..8].copy_from_slice(&0x1234u64.to_le_bytes());
        iocp[8..16].copy_from_slice(&0x3000_0000u64.to_le_bytes());
        assert_eq!(job_set_info(&mut job, 7, &iocp), Ok(()));
        assert_eq!(job_query_info(&job, 7, 16).unwrap(), iocp);
    }

    #[test]
    fn wave12_sid_encoding_and_token_information() {
        let admin_sid = encode_sid([0, 0, 0, 0, 0, 5], &[32, 544]).unwrap();
        let users_sid = encode_sid([0, 0, 0, 0, 0, 5], &[32, 545]).unwrap();
        assert_eq!(sid_len_from_header(admin_sid[0], admin_sid[1]), Some(16));
        assert_eq!(sid_len_from_header(2, 1), None);
        assert_eq!(sid_len_from_header(1, 16), None);

        let root_tok = WinToken { access: 0, uid: 0, is_admin: true, elevated: true };
        assert!(token_check_membership(&root_tok, &admin_sid));
        assert!(token_check_membership(&root_tok, &users_sid));

        let user_tok = WinToken { access: 0, uid: 1000, is_admin: false, elevated: false };
        assert!(!token_check_membership(&user_tok, &admin_sid));
        assert!(token_check_membership(&user_tok, &users_sid));

        let base = 0x1000_0000u64;
        let tu = token_query_info(&user_tok, 1, base, 64).unwrap();
        assert_eq!(u64::from_le_bytes(tu[0..8].try_into().unwrap()), base + 16);
        assert_eq!(&tu[16..], token_user_sid(1000).as_slice());

        assert_eq!(token_query_info(&root_tok, 20, base, 4).unwrap(), 1u32.to_le_bytes());
        assert_eq!(token_query_info(&root_tok, 18, base, 4).unwrap(), 2u32.to_le_bytes());
        assert_eq!(token_query_info(&user_tok, 20, base, 4).unwrap(), 0u32.to_le_bytes());
        assert_eq!(token_query_info(&user_tok, 18, base, 4).unwrap(), 1u32.to_le_bytes());

        let ti = token_query_info(&root_tok, 25, base, 64).unwrap();
        assert_eq!(u64::from_le_bytes(ti[0..8].try_into().unwrap()), base + 16);
        assert_eq!(&ti[16..], token_integrity_sid(true).as_slice());
    }

    #[test]
    fn wave12_waitable_timer_due_time_and_wait_dispatch() {
        assert_eq!(due_time_to_delay_ms(0, 1_000_000), 0);
        assert_eq!(due_time_to_delay_ms(-1, 1_000_000), 1);
        assert_eq!(due_time_to_delay_ms(-500_000, 1_000_000), 50);
        assert_eq!(due_time_to_delay_ms(10_005_000_000, 1_000_000), 500);
        assert_eq!(due_time_to_delay_ms(9_000_000_000, 1_000_000), 0);

        let mut auto_timer = WaitObject::Timer { manual: false, signaled: false, due_ms: Some(150), period_ms: 50 };
        assert_eq!(try_acquire_wait_object(&mut auto_timer, 1, 100), None);
        assert_eq!(try_acquire_wait_object(&mut auto_timer, 1, 150), Some(0));
        // Auto-reset clears signaled, periodic re-arms to 150 + 50 = 200
        assert_eq!(try_acquire_wait_object(&mut auto_timer, 1, 160), None);
        assert_eq!(try_acquire_wait_object(&mut auto_timer, 1, 200), Some(0));

        let mut manual_timer = WaitObject::Timer { manual: true, signaled: false, due_ms: Some(300), period_ms: 0 };
        assert_eq!(try_acquire_wait_object(&mut manual_timer, 1, 299), None);
        assert_eq!(try_acquire_wait_object(&mut manual_timer, 1, 300), Some(0));
        // Manual-reset stays signaled across waits
        assert_eq!(try_acquire_wait_object(&mut manual_timer, 1, 301), Some(0));
    }

    #[test]
    fn wave13_dll_groups_and_exports_registered() {
        assert_eq!(group("iphlpapi.dll"), Some("iphlpapi"));
        assert_eq!(group("userenv.dll"), Some("userenv"));
        assert_eq!(group("psapi.dll"), Some("psapi"));
        assert_eq!(group("crypt32.dll"), Some("crypt32"));
        assert_ne!(module_handle("kernel32.dll"),module_handle("KernelBase.dll"));
        assert_eq!(module_handle("kernelbase"),module_handle("api-ms-win-core-synch-l1-2-0.dll"));
        assert_eq!(module_group(module_handle("KernelBase.dll").unwrap()),Some("kernel32"));
        assert_eq!(module_group(module_handle("iphlpapi.dll").unwrap()), Some("iphlpapi"));
        assert_eq!(module_group(module_handle("userenv.dll").unwrap()), Some("userenv"));
        assert_eq!(module_group(module_handle("psapi.dll").unwrap()), Some("psapi"));
        assert_eq!(module_group(module_handle("crypt32.dll").unwrap()), Some("crypt32"));

        for name in ["GetAdaptersAddresses", "GetAdaptersInfo", "GetBestInterface", "GetNetworkParams"] {
            assert!(implemented("iphlpapi", name), "missing iphlpapi!{name}");
        }
        for name in ["GetUserProfileDirectoryA", "GetUserProfileDirectoryW", "CreateEnvironmentBlock", "DestroyEnvironmentBlock"] {
            assert!(implemented("userenv", name), "missing userenv!{name}");
        }
        for name in ["GetProcessMemoryInfo", "EnumProcesses", "EnumProcessModules", "GetModuleFileNameExA", "GetModuleFileNameExW", "GetModuleBaseNameA", "GetModuleBaseNameW"] {
            assert!(implemented("psapi", name), "missing psapi!{name}");
        }
        for name in ["CryptProtectData", "CryptUnprotectData", "CertOpenSystemStoreA", "CertOpenSystemStoreW", "CertCloseStore"] {
            assert!(implemented("crypt32", name), "missing crypt32!{name}");
        }
    }

    #[test]
    fn wave13_iphlpapi_layouts_and_best_interface() {
        let snaps = vec![
            NetAdapterSnapshot {
                index: 2,
                if_type: 6,
                oper_status: 1,
                mtu: 1500,
                mac: [0x52, 0x54, 0x00, 0x12, 0x34, 0x56],
                name: "{HKOS-ETH0}",
                desc: "HKOS Ethernet Adapter",
                ipv4: Some(([10, 0, 2, 15], [255, 255, 255, 0], [10, 0, 2, 2])),
                ipv6_ll: Some([0xfe, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 15]),
                ipv6_global: None,
                dns4: vec![[10, 0, 2, 3]],
                dns6: Vec::new(),
                dhcp_enabled: true,
            },
            NetAdapterSnapshot {
                index: 1,
                if_type: 24,
                oper_status: 1,
                mtu: 65536,
                mac: [0; 6],
                name: "{HKOS-LOOPBACK}",
                desc: "Software Loopback Interface 1",
                ipv4: Some(([127, 0, 0, 1], [255, 0, 0, 0], [0, 0, 0, 0])),
                ipv6_ll: None,
                ipv6_global: Some([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]),
                dns4: Vec::new(),
                dns6: Vec::new(),
                dhcp_enabled: false,
            },
        ];

        let info = build_adapters_info_buf(&snaps, 0x1000_0000);
        assert_eq!(info.len(), 704 * 2);
        assert_eq!(u64::from_le_bytes(info[0..8].try_into().unwrap()), 0x1000_0000 + 704);
        assert_eq!(u64::from_le_bytes(info[704..712].try_into().unwrap()), 0);
        assert_eq!(&info[448..457], b"10.0.2.15");

        let addrs = build_adapters_addresses_buf(&snaps, 0, 0x2000_0000);
        assert!(addrs.len() > 184 * 2);
        assert_eq!(u32::from_le_bytes(addrs[0..4].try_into().unwrap()), 184);
        assert_eq!(u32::from_le_bytes(addrs[4..8].try_into().unwrap()), 2);

        let fixed = build_network_params_buf(&[[1, 1, 1, 1], [8, 8, 8, 8]], 0x3000_0000);
        assert_eq!(fixed.len(), 600 + 48);
        assert_eq!(u64::from_le_bytes(fixed[264..272].try_into().unwrap()), 0x3000_0000 + 272);
        assert_eq!(u64::from_le_bytes(fixed[272..280].try_into().unwrap()), 0x3000_0000 + 600);

        assert_eq!(best_interface_for_ipv4(u32::from_be_bytes([127, 0, 0, 1]), false), Some(1));
        assert_eq!(best_interface_for_ipv4(u32::from_be_bytes([8, 8, 8, 8]), false), None);
        assert_eq!(best_interface_for_ipv4(u32::from_be_bytes([8, 8, 8, 8]), true), Some(2));
    }

    #[test]
    fn wave13_userenv_psapi_and_dpapi_helpers() {
        assert_eq!(user_profile_dir(0, &[]), "C:\\home\\root");
        assert_eq!(user_profile_dir(1000, &[]), "C:\\home\\user");
        let blk = build_env_block_w(&[("A".into(), "1".into())]);
        assert_eq!(blk, b"A\0=\01\0\0\0\0\0");

        assert!(encode_process_memory_counters(68, 1, 4096).is_none());
        let mc = encode_process_memory_counters(72, 7, 8192).unwrap();
        assert_eq!(mc.len(), 72);
        assert_eq!(u32::from_le_bytes(mc[4..8].try_into().unwrap()), 7);
        assert_eq!(u64::from_le_bytes(mc[16..24].try_into().unwrap()), 8192);
        let mc_ex = encode_process_memory_counters(80, 2, 16384).unwrap();
        assert_eq!(mc_ex.len(), 80);
        assert_eq!(u64::from_le_bytes(mc_ex[72..80].try_into().unwrap()), 16384);

        let key = dpapi_derive_key(0, 1000, b"salt");
        let nonce = [7u8; 16];
        let mut sealed = dpapi_seal(&key, 0, 1000, &nonce, b"secret-token");
        assert_eq!(dpapi_unseal(&key, 1000, &sealed).unwrap(), b"secret-token");
        assert_eq!(dpapi_unseal(&key, 1001, &sealed), Err(ERROR_ACCESS_DENIED));
        let wrong_key = dpapi_derive_key(0, 1000, b"other");
        assert_eq!(dpapi_unseal(&wrong_key, 1000, &sealed), Err(ERROR_INVALID_DATA));
        sealed[64] ^= 0x01;
        assert_eq!(dpapi_unseal(&key, 1000, &sealed), Err(ERROR_INVALID_DATA));

        let mach_key = dpapi_derive_key(CRYPTPROTECT_LOCAL_MACHINE, 1000, b"");
        let mach_sealed = dpapi_seal(&mach_key, CRYPTPROTECT_LOCAL_MACHINE, 1000, &nonce, b"mach");
        assert_eq!(dpapi_unseal(&mach_key, 1001, &mach_sealed).unwrap(), b"mach");
    }

    #[test]
    fn wave14_dll_groups_and_exports_registered() {
        for dll in ["dbghelp", "secur32", "dnsapi", "dwmapi", "uxtheme"] {
            let with_ext = format!("{dll}.dll");
            assert_eq!(group(&with_ext), Some(dll));
            assert_eq!(module_group(module_handle(&with_ext).unwrap()), Some(dll));
        }

        for name in ["SymInitialize", "SymCleanup", "SymSetOptions", "SymGetOptions", "SymFromAddr", "MiniDumpWriteDump"] {
            assert!(implemented("dbghelp", name), "missing dbghelp!{name}");
        }
        for name in ["GetUserNameExA", "GetUserNameExW"] {
            assert!(implemented("secur32", name), "missing secur32!{name}");
        }
        for name in ["DnsQuery_A", "DnsQuery_W", "DnsRecordListFree"] {
            assert!(implemented("dnsapi", name), "missing dnsapi!{name}");
        }
        for name in ["DwmIsCompositionEnabled", "DwmGetWindowAttribute", "DwmSetWindowAttribute", "DwmFlush"] {
            assert!(implemented("dwmapi", name), "missing dwmapi!{name}");
        }
        for name in ["IsThemeActive", "IsAppThemed", "OpenThemeData", "CloseThemeData", "SetWindowTheme"] {
            assert!(implemented("uxtheme", name), "missing uxtheme!{name}");
        }
    }

    #[test]
    fn wave14_secur32_dnsapi_dwm_helpers() {
        assert_eq!(format_extended_user_name(0, 2).as_deref(), Some("HKOS\\root"));
        assert_eq!(format_extended_user_name(1000, 2).as_deref(), Some("HKOS\\user"));
        assert_eq!(format_extended_user_name(1000, 3).as_deref(), Some("user"));
        assert_eq!(format_extended_user_name(1000, 8).as_deref(), Some("user@hkos.local"));
        assert_eq!(format_extended_user_name(1000, 0), None);

        let rec_a = build_dns_record_buf("example.com", false, DNS_TYPE_A, &[93, 184, 216, 34], 0x2000_0000);
        assert_eq!(u64::from_le_bytes(rec_a[0..8].try_into().unwrap()), 0);
        assert_eq!(u64::from_le_bytes(rec_a[8..16].try_into().unwrap()), 0x2000_0040);
        assert_eq!(u16::from_le_bytes(rec_a[16..18].try_into().unwrap()), DNS_TYPE_A);
        assert_eq!(u16::from_le_bytes(rec_a[18..20].try_into().unwrap()), 4);
        assert_eq!(&rec_a[32..36], &[93, 184, 216, 34]);
        assert_eq!(&rec_a[64..], b"example.com\0");

        let rec_w = build_dns_record_buf("localhost", true, DNS_TYPE_AAAA, &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1], 0x3000_0000);
        assert_eq!(u16::from_le_bytes(rec_w[16..18].try_into().unwrap()), DNS_TYPE_AAAA);
        assert_eq!(u16::from_le_bytes(rec_w[18..20].try_into().unwrap()), 16);
        assert_eq!(rec_w[47], 1);
        assert_eq!(rec_w.len(), 64 + 10 * 2);

        assert_eq!(dwm_default_attr(1), Some(1u32.to_le_bytes()));
        assert_eq!(dwm_default_attr(14), Some(0u32.to_le_bytes()));
        assert_eq!(dwm_default_attr(20), Some(0u32.to_le_bytes()));
        assert_eq!(dwm_default_attr(999), None);
    }

    #[test]
    fn wave15_veh_vch_and_unwind_exports_registered() {
        for name in [
            "AddVectoredExceptionHandler",
            "RemoveVectoredExceptionHandler",
            "AddVectoredContinueHandler",
            "RemoveVectoredContinueHandler",
            "RtlCaptureContext",
            "RtlRestoreContext",
            "RtlLookupFunctionEntry",
            "RtlVirtualUnwind",
            "RtlAddFunctionTable",
            "RtlDeleteFunctionTable",
            "RtlInstallFunctionTableCallback",
            "SetUnhandledExceptionFilter",
            "UnhandledExceptionFilter",
        ] {
            assert!(implemented("kernel32", name), "missing kernel32!{name}");
        }
    }

    #[test]
    fn wave15_vectored_handler_lists_and_dyn_function_tables() {
        let mut veh = Vec::new();
        let mut next = 1u64;
        assert_eq!(vectored_add(&mut veh, &mut next, false, 0), 0);
        let h1 = vectored_add(&mut veh, &mut next, false, 0x1000);
        let h2 = vectored_add(&mut veh, &mut next, false, 0x2000);
        let h3 = vectored_add(&mut veh, &mut next, true, 0x3000);
        assert_eq!(veh, vec![(h3, 0x3000), (h1, 0x1000), (h2, 0x2000)]);
        assert!(vectored_remove(&mut veh, h1));
        assert!(!vectored_remove(&mut veh, h1));
        assert_eq!(veh, vec![(h3, 0x3000), (h2, 0x2000)]);

        let mut tables = Vec::new();
        let mut cbs = Vec::new();
        assert!(!dyn_table_add(&mut tables, 0, 1, 0x4000_0000));
        assert!(!dyn_table_add(&mut tables, 0x5000, 0, 0x4000_0000));
        assert!(dyn_table_add(&mut tables, 0x5000, 2, 0x4000_0000));
        assert!(dyn_callback_install(&mut cbs, 0x6003, 0x7000_0000, 0x1000, 0x8000, 0x9000));
        assert!(!dyn_callback_install(&mut cbs, 0x6007, 0x7000_0000, 0, 0x8000, 0));
        assert!(dyn_table_delete(&mut tables, &mut cbs, 0x5000));
        assert!(tables.is_empty());
        assert!(dyn_table_delete(&mut tables, &mut cbs, 0x6003));
        assert!(cbs.is_empty());
        assert!(!dyn_table_delete(&mut tables, &mut cbs, 0x6003));
    }

    #[test]
    fn wave15_context_capture_restore_and_runtime_function_lookup() {
        let mut regs = [0u64; 16];
        for (i, slot) in regs.iter_mut().enumerate() {
            *slot = 0x1000 + i as u64;
        }
        let ctx = build_captured_context(&regs, 0x14000_1234, 0x246, 0x33, 0x2B);
        assert_eq!(ctx.len(), 0x4D0);
        let (out_regs, rip, eflags) = context_read_regs(&ctx).unwrap();
        assert_eq!(out_regs, regs);
        assert_eq!(rip, 0x14000_1234);
        assert_eq!(eflags, 0x246);

        let mut raw = Vec::new();
        for (b, e, u) in [(0x100u32, 0x180u32, 0x1000u32), (0x200, 0x240, 0x1040)] {
            raw.extend_from_slice(&b.to_le_bytes());
            raw.extend_from_slice(&e.to_le_bytes());
            raw.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(runtime_function_lookup_slice(&raw, 0x14000_0000, 0x2000_0000, 0x14000_0100), Some(0x2000_0000));
        assert_eq!(runtime_function_lookup_slice(&raw, 0x14000_0000, 0x2000_0000, 0x14000_0220), Some(0x2000_000C));
        assert_eq!(runtime_function_lookup_slice(&raw, 0x14000_0000, 0x2000_0000, 0x14000_0180), None);
        assert_eq!(runtime_function_lookup_slice(&raw, 0x14000_0000, 0x2000_0000, 0x13FF0_0000), None);
    }

    #[test]
    fn wave16_dll_groups_and_exports_registered() {
        assert_eq!(group("ntdll.dll"), Some("kernel32"));
        assert_eq!(group("winspool.drv"), Some("winspool"));
        for dll in [
            "winhttp", "wininet", "powrprof", "hid", "winspool",
            "setupapi", "wtsapi32", "msimg32", "avrt", "mscoree",
        ] {
            let with_ext = format!("{dll}.dll");
            assert_eq!(group(&with_ext), Some(dll));
            assert_eq!(module_group(module_handle(&with_ext).unwrap()), Some(dll));
        }

        for name in [
            "NtCreateSection", "NtMapViewOfSection", "NtUnmapViewOfSection",
            "NtQueryVirtualMemory", "NtQuerySystemInformation", "NtDelayExecution",
            "NtQueryPerformanceCounter", "NtYieldExecution", "NtFlushBuffersFile",
            "NtSetInformationFile", "NtQueryInformationFile", "NtDuplicateObject", "NtQueryObject",
        ] {
            assert!(implemented("kernel32", name), "missing ntdll/kernel32!{name}");
        }
        for name in [
            "WinHttpOpen", "WinHttpConnect", "WinHttpOpenRequest",
            "WinHttpSendRequest", "WinHttpReceiveResponse", "WinHttpReadData", "WinHttpCloseHandle",
        ] {
            assert!(implemented("winhttp", name), "missing winhttp!{name}");
        }
        for name in [
            "InternetOpenA", "InternetOpenW", "InternetOpenUrlA", "InternetOpenUrlW",
            "InternetReadFile", "InternetCloseHandle",
        ] {
            assert!(implemented("wininet", name), "missing wininet!{name}");
        }
        for name in ["CallNtPowerInformation", "PowerDeterminePlatformRole"] {
            assert!(implemented("powrprof", name), "missing powrprof!{name}");
        }
        assert!(implemented("hid", "HidD_GetHidGuid"));
        for name in ["EnumPrintersA", "EnumPrintersW", "GetDefaultPrinterA", "GetDefaultPrinterW"] {
            assert!(implemented("winspool", name), "missing winspool!{name}");
        }
        for name in ["SetupDiGetClassDevsA", "SetupDiGetClassDevsW", "SetupDiDestroyDeviceInfoList"] {
            assert!(implemented("setupapi", name), "missing setupapi!{name}");
        }
        for name in ["WTSQuerySessionInformationA", "WTSQuerySessionInformationW", "WTSFreeMemory"] {
            assert!(implemented("wtsapi32", name), "missing wtsapi32!{name}");
        }
        for name in ["AlphaBlend", "TransparentBlt", "GradientFill"] {
            assert!(implemented("msimg32", name), "missing msimg32!{name}");
        }
        for name in ["AvSetMmThreadCharacteristicsW", "AvRevertMmThreadCharacteristics"] {
            assert!(implemented("avrt", name), "missing avrt!{name}");
        }
        for name in ["CorExitProcess", "CLRCreateInstance"] {
            assert!(implemented("mscoree", name), "missing mscoree!{name}");
        }
    }

    #[test]
    fn wave16_nt_timeout_and_http_url_and_request_helpers() {
        assert_eq!(nt_timeout_to_ms(0, 1_000_000), 0);
        assert_eq!(nt_timeout_to_ms(-1, 1_000_000), 1);
        assert_eq!(nt_timeout_to_ms(-250_000, 1_000_000), 25);

        assert_eq!(
            parse_http_url("https://example.com/api/v1"),
            Some((true, String::from("example.com"), 443, String::from("/api/v1")))
        );
        assert_eq!(
            parse_http_url("http://localhost:8080"),
            Some((false, String::from("localhost"), 8080, String::from("/")))
        );
        assert_eq!(parse_http_url("ftp://example.com/a"), None);
        assert_eq!(parse_http_url("http://:80/a"), None);

        let req = build_http_request_bytes("POST", "example.com", 443, "/submit", b"X-Test: 1", b"abc");
        let text = core::str::from_utf8(&req).unwrap();
        assert!(text.starts_with("POST /submit HTTP/1.1\r\nHost: example.com:443\r\n"));
        assert!(text.contains("X-Test: 1\r\nContent-Length: 3\r\n\r\nabc"));
    }

    #[test]
    fn wave16_powrprof_hid_wts_msimg32_helpers() {
        let bat = powrprof_info_bytes(4, 2).unwrap();
        assert_eq!(bat.len(), 32);
        assert_eq!(bat[0], 1);
        let cpu = powrprof_info_bytes(11, 2).unwrap();
        assert_eq!(cpu.len(), 48);
        assert_eq!(u32::from_le_bytes(cpu[0..4].try_into().unwrap()), 0);
        assert_eq!(u32::from_le_bytes(cpu[24..28].try_into().unwrap()), 1);
        assert!(powrprof_info_bytes(999, 1).is_none());

        let guid = hid_guid_bytes();
        assert_eq!(u32::from_le_bytes(guid[0..4].try_into().unwrap()), 0x4D1E_55B2);

        assert_eq!(wts_encode_session_info(0, 5, false).unwrap(), b"root\0");
        assert_eq!(wts_encode_session_info(1000, 7, false).unwrap(), b"HKOS\0");
        assert_eq!(wts_encode_session_info(1000, 4, false).unwrap(), 1u32.to_le_bytes());
        assert!(wts_encode_session_info(1000, 99, true).is_none());

        assert!(msimg32_dims_valid(10, 20, 10, 20));
        assert!(!msimg32_dims_valid(-1, 20, 10, 20));
    }

    #[test]
    fn wave17_gui_installer_dll_groups_and_exports_registered() {
        for dll in ["comctl32", "oleaut32", "shell32", "comdlg32"] {
            let with_ext = format!("{dll}.dll");
            assert_eq!(group(&with_ext), Some(dll));
            assert_eq!(module_group(module_handle(&with_ext).unwrap()), Some(dll));
        }
        for name in ["InitCommonControls", "InitCommonControlsEx", "ImageList_Create", "ImageList_Destroy"] {
            assert!(implemented("comctl32", name), "missing comctl32!{name}");
        }
        for name in ["SysAllocString", "SysFreeString", "SysStringLen", "VariantInit", "VariantClear"] {
            assert!(implemented("oleaut32", name), "missing oleaut32!{name}");
        }
        for name in ["ShellExecuteA", "ShellExecuteW", "SHGetFolderPathA", "SHGetFolderPathW", "DragAcceptFiles"] {
            assert!(implemented("shell32", name), "missing shell32!{name}");
        }
        for name in ["GetOpenFileNameA", "GetOpenFileNameW", "GetSaveFileNameA", "GetSaveFileNameW"] {
            assert!(implemented("comdlg32", name), "missing comdlg32!{name}");
        }
        assert_eq!(shell_folder_path(0x0005), "C:\\home\\user\\Documents");
        assert_eq!(shell_folder_path(0x0024), "C:\\Windows");
        assert_eq!(shell_folder_path(0x0026), PROGRAMS_DIR);
    }

    #[test]
    fn wave17_dxgi_adapter_desc_and_com_vtable_iids() {
        let desc = dxgi_adapter_desc_bytes(false);
        assert_eq!(desc.len(), 304);
        let units: Vec<u16> = desc[0..256]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&u| u != 0)
            .collect();
        assert_eq!(String::from_utf16(&units).unwrap(), "HKOS Software/VirGL 3D Adapter");
        assert_eq!(dxgi_adapter_desc_bytes(true).len(), 312);

        assert!(com_supports_iid(ComVtableKind::DxgiFactory, &IID_IDXGIFACTORY));
        assert!(com_supports_iid(ComVtableKind::DxgiFactory, &IID_IDXGIFACTORY1));
        assert!(com_supports_iid(ComVtableKind::DxgiAdapter, &IID_IDXGIADAPTER));
        assert!(com_supports_iid(ComVtableKind::DxgiAdapter, &IID_IDXGIADAPTER1));
        assert!(com_supports_iid(ComVtableKind::D3d11Device, &IID_ID3D11DEVICE));
        assert!(com_supports_iid(ComVtableKind::D3d11DeviceContext, &IID_ID3D11DEVICECONTEXT));
        assert!(com_supports_iid(ComVtableKind::DxgiSwapChain, &IID_IDXGISWAPCHAIN));
        assert!(!com_supports_iid(ComVtableKind::DxgiAdapter, &IID_ID3D11DEVICE));

        let mut ad = hkos_kernel::vulkan_icd::DxgiD3dAdapter::new(
            64, 64,
            hkos_kernel::vulkan_icd::VkFormat::R8G8B8A8Unorm,
            hkos_kernel::vulkan_icd::D3dFeatureLevel::Level11_0,
        ).expect("vulkan_icd adapter");
        assert!(ad.submit_clear_and_triangles([0.2, 0.4, 0.6, 1.0], &[]).is_ok());
        assert!(ad.presented_framebuffer().is_some());
    }

    #[test]
    fn wave17_clr_pe_metadata_and_execution() {
        // Construct a synthetic laid-out PE32+ image buffer containing:
        // - Method body at RVA 0x200: ldstr 0x70000001; call 0x0A000001; ldc.i4.s 42; ret
        // - Metadata root ("BSJB") at RVA 0x300
        // - CLR header at RVA 0x100
        let mut mem = vec![0u8; 0x800];
        let il: [u8; 13] = [
            0x72, 0x01, 0x00, 0x00, 0x70, // ldstr 0x70000001
            0x28, 0x01, 0x00, 0x00, 0x0A, // call 0x0A000001
            0x1F, 42,                     // ldc.i4.s 42
            0x2A,                         // ret
        ];
        mem[0x200] = ((il.len() as u8) << 2) | 0x02; // Tiny method header
        mem[0x201..0x201 + il.len()].copy_from_slice(&il);

        // Build streams
        // #Strings: \0Main\0WriteLine\0Console\0System\0
        let s_strings = b"\0Main\0WriteLine\0Console\0System\0";
        // #US: \0 + len + UTF-16LE("Hello from HKOS CLR!") + 0x00
        let msg = "Hello from HKOS CLR!";
        let mut s_us = vec![0u8];
        let mut msg_bytes: Vec<u8> = msg.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        msg_bytes.push(0);
        s_us.push(msg_bytes.len() as u8);
        s_us.extend_from_slice(&msg_bytes);
        // #Blob: \0 + Main sig (0x00, 0x00, 0x01=VOID) + WriteLine(string) sig (0x00, 0x01, 0x01, 0x0E)
        let s_blob: [u8; 10] = [0x00, 0x03, 0x00, 0x00, 0x01, 0x04, 0x00, 0x01, 0x01, 0x0E];
        // #~ tables: TypeRef (0x01, 1 row), MethodDef (0x06, 1 row), MemberRef (0x0A, 1 row)
        let mut s_tables = Vec::new();
        s_tables.extend_from_slice(&0u32.to_le_bytes()); // Reserved
        s_tables.push(2); // Major
        s_tables.push(0); // Minor
        s_tables.push(0); // HeapSizes (2-byte indices)
        s_tables.push(1); // Reserved
        let valid: u64 = (1 << 0x01) | (1 << 0x06) | (1 << 0x0A);
        s_tables.extend_from_slice(&valid.to_le_bytes());
        s_tables.extend_from_slice(&0u64.to_le_bytes()); // Sorted
        s_tables.extend_from_slice(&1u32.to_le_bytes()); // TypeRef rows = 1
        s_tables.extend_from_slice(&1u32.to_le_bytes()); // MethodDef rows = 1
        s_tables.extend_from_slice(&1u32.to_le_bytes()); // MemberRef rows = 1
        // TypeRef row 1: ResolutionScope(2)=0, Name(2)=16("Console"), Namespace(2)=24("System")
        s_tables.extend_from_slice(&0u16.to_le_bytes());
        s_tables.extend_from_slice(&16u16.to_le_bytes());
        s_tables.extend_from_slice(&24u16.to_le_bytes());
        // MethodDef row 1: RVA(4)=0x200, ImplFlags(2)=0, Flags(2)=0, Name(2)=1("Main"), Sig(2)=1, Param(2)=1
        s_tables.extend_from_slice(&0x200u32.to_le_bytes());
        s_tables.extend_from_slice(&0u16.to_le_bytes());
        s_tables.extend_from_slice(&0u16.to_le_bytes());
        s_tables.extend_from_slice(&1u16.to_le_bytes());
        s_tables.extend_from_slice(&1u16.to_le_bytes());
        s_tables.extend_from_slice(&1u16.to_le_bytes());
        // MemberRef row 1: Class(2)=((1<<3)|1)=9 (TypeRef 1), Name(2)=6("WriteLine"), Sig(2)=5
        s_tables.extend_from_slice(&9u16.to_le_bytes());
        s_tables.extend_from_slice(&6u16.to_le_bytes());
        s_tables.extend_from_slice(&5u16.to_le_bytes());

        // Assemble BSJB metadata root at 0x300
        let mut meta = Vec::new();
        meta.extend_from_slice(&0x424A_5342u32.to_le_bytes()); // "BSJB"
        meta.extend_from_slice(&1u16.to_le_bytes());
        meta.extend_from_slice(&1u16.to_le_bytes());
        meta.extend_from_slice(&0u32.to_le_bytes());
        meta.extend_from_slice(&4u32.to_le_bytes()); // ver_len
        meta.extend_from_slice(b"v4.0");
        meta.extend_from_slice(&0u16.to_le_bytes()); // Flags
        meta.extend_from_slice(&4u16.to_le_bytes()); // 4 streams
        // Header size placeholder: 4 stream headers (#~\0\0=8+4, #Strings\0\0\0\0=8+12, #US\0=8+4, #Blob\0\0\0=8+8)
        let hdr_end = meta.len() + (8 + 4) + (8 + 12) + (8 + 4) + (8 + 8);
        let off_tables = hdr_end;
        let off_strings = off_tables + s_tables.len();
        let off_us = off_strings + s_strings.len();
        let off_blob = off_us + s_us.len();
        for (off, sz, name) in [
            (off_tables, s_tables.len(), b"#~\0\0".as_slice()),
            (off_strings, s_strings.len(), b"#Strings\0\0\0\0".as_slice()),
            (off_us, s_us.len(), b"#US\0".as_slice()),
            (off_blob, s_blob.len(), b"#Blob\0\0\0".as_slice()),
        ] {
            meta.extend_from_slice(&(off as u32).to_le_bytes());
            meta.extend_from_slice(&(sz as u32).to_le_bytes());
            meta.extend_from_slice(name);
        }
        meta.extend_from_slice(&s_tables);
        meta.extend_from_slice(s_strings);
        meta.extend_from_slice(&s_us);
        meta.extend_from_slice(&s_blob);
        mem[0x300..0x300 + meta.len()].copy_from_slice(&meta);

        // CLR header at 0x100
        mem[0x100..0x104].copy_from_slice(&72u32.to_le_bytes());
        mem[0x104..0x106].copy_from_slice(&2u16.to_le_bytes());
        mem[0x106..0x108].copy_from_slice(&5u16.to_le_bytes());
        mem[0x108..0x10C].copy_from_slice(&0x300u32.to_le_bytes());
        mem[0x10C..0x110].copy_from_slice(&(meta.len() as u32).to_le_bytes());
        mem[0x114..0x118].copy_from_slice(&0x0600_0001u32.to_le_bytes()); // EntryPointToken

        let clr = pe::parse_clr(&mem, (0x100, 72)).expect("valid clr header");
        let (code, stdout) = execute_clr_pe(&mem, &clr,b"",None,"/").expect("clr execution");
        assert_eq!(code, 42);
        assert_eq!(stdout, vec![String::from("Hello from HKOS CLR!")]);
    }

    #[test]
    fn rt_string_bundle_and_spi_layouts() {
        let mut bundle = Vec::new();
        bundle.extend_from_slice(&0u16.to_le_bytes()); // idx 0: empty
        let hello: Vec<u16> = "Hello".encode_utf16().collect();
        bundle.extend_from_slice(&(hello.len() as u16).to_le_bytes());
        for u in &hello { bundle.extend_from_slice(&u.to_le_bytes()); }
        bundle.extend_from_slice(&0u16.to_le_bytes()); // idx 2: empty
        assert_eq!(rt_string_from_bundle(&bundle, 0), None);
        assert_eq!(rt_string_from_bundle(&bundle, 1), Some((4, 5)));
        assert_eq!(rt_string_from_bundle(&bundle, 2), None);
        assert_eq!(rt_string_from_bundle(&bundle, 3), None);

        let lf = build_logfont_w(-12);
        assert_eq!(lf.len(), 92);
        assert_eq!(i32::from_le_bytes(lf[0..4].try_into().unwrap()), -12);
        assert_eq!(i32::from_le_bytes(lf[16..20].try_into().unwrap()), 400);
        assert_eq!(u16::from_le_bytes(lf[28..30].try_into().unwrap()), 'S' as u16);

        assert_eq!(build_nonclient_metrics_w(500).unwrap().len(), 500);
        let ncm = build_nonclient_metrics_w(504).unwrap();
        assert_eq!(ncm.len(), 504);
        assert_eq!(u32::from_le_bytes(ncm[0..4].try_into().unwrap()), 504);
        assert_eq!(i32::from_le_bytes(ncm[500..504].try_into().unwrap()), 4);
        assert_eq!(build_nonclient_metrics_w(123), None);
    }

    #[test]
    fn char_lower_locale_and_sid_lookup_helpers() {
        assert_eq!(utf16_unit_to_lower('A' as u16), 'a' as u16);
        assert_eq!(utf16_unit_to_lower('z' as u16), 'z' as u16);
        assert_eq!(utf16_unit_to_lower(0x00C4), 0x00E4);

        assert_eq!(locale_info_en_us(0x005C), Some("en-US"));
        assert_eq!(locale_info_en_us(0x8000_005C), Some("en-US"));
        assert_eq!(locale_info_en_us(0x1004), Some("1252"));
        assert_eq!(locale_info_en_us(0x0001), Some("0409"));
        assert_eq!(locale_info_en_us(0xFFFF), None);

        let user_sid = token_user_sid(1000);
        assert_eq!(lookup_sid_account(&user_sid), Some(("user", "HKOS", 1)));
        let admin_sid = encode_sid([0, 0, 0, 0, 0, 5], &[32, 544]).unwrap();
        assert_eq!(lookup_sid_account(&admin_sid), Some(("Administrators", "BUILTIN", 4)));
        let unknown_sid = encode_sid([0, 0, 0, 0, 0, 5], &[99, 123]).unwrap();
        assert_eq!(lookup_sid_account(&unknown_sid), None);
    }

    #[test]
    fn cab_header_and_block_helpers() {
        let mut hdr = [0u8; 36];
        hdr[0..4].copy_from_slice(b"MSCF");
        hdr[8..12].copy_from_slice(&1024u32.to_le_bytes());
        hdr[26..28].copy_from_slice(&1u16.to_le_bytes());
        hdr[28..30].copy_from_slice(&2u16.to_le_bytes());
        hdr[30..32].copy_from_slice(&0x0004u16.to_le_bytes());
        hdr[32..34].copy_from_slice(&0x1234u16.to_le_bytes());
        hdr[34..36].copy_from_slice(&0u16.to_le_bytes());
        let info = parse_cab_header_exact(&hdr).unwrap();
        assert_eq!(info.cb_cabinet, 1024);
        assert_eq!(info.c_folders, 1);
        assert_eq!(info.c_files, 2);
        assert_eq!(info.set_id, 0x1234);
        assert_eq!(info.flags, 4);
        assert_eq!(decompress_cab_block(0, b"hello", 5), Some(b"hello".to_vec()));
        let mut mszip = b"CK".to_vec();
        mszip.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(b"world!", 6));
        assert_eq!(decompress_cab_block(1, &mszip, 6), Some(b"world!".to_vec()));
    }
}
