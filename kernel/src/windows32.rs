//! Restricted PE32 console personality. All application code executes at ring 3.
use alloc::{vec, vec::Vec, string::String, collections::BTreeMap};
use crate::{process, sched, arch::idt::TrapFrame, mm::vmm::{AddressSpace,PROT_R,PROT_W,PROT_X}, ui::{fb::Canvas, text::{self as tx, Face}}};
use crate::win32_modules::module_handle as listed_builtin_module_handle;
use crate::win32_modules::module_name as builtin_module_name;
use alloc::collections::VecDeque;
use hkos_kernel::win32_gui::{self as g, Class, Msg, Obj};
const BAD:i64=-8; const OOM:i64=-12;
const STUB:u32=0x70000000; const DATA:u32=0x70010000; const STACK:u32=0x71000000;
const TEB:u32=DATA+0x2000; const PARAM:u32=DATA+0x4000; const LDR:u32=DATA+0x6000;
const MAGIC:u32=0x58320000;
const NT_MAJOR:u32=6; const NT_MINOR:u32=1; const NT_BUILD:u32=7601;
const NT_SP:u16=1; const NT_PLATFORM:u32=2; const NT_CSD:&str="Service Pack 1";
fn builtin_module_handle(lib:&str)->Option<u32>{
 let group=crate::windows::group(lib)?;
 listed_builtin_module_handle(lib).or_else(||crate::win32_modules::group_handle(group))
}
fn is_builtin_dll(lib:&str)->bool{builtin_module_handle(lib).is_some()}
#[derive(Clone)]
struct RegValue { ty:u32, data:Vec<u8> }
struct RegKey { values:BTreeMap<String,RegValue> }
enum Finish32 { Last, Value(u32), Create { hwnd: u64, cs: u32 }, Destroy(Vec<u64>) }
struct Cont32 { ret_rsp: u32, ret_rip: u32, steps: VecDeque<(u32, [u32; 4])>, finish: Finish32, last: u32 }
struct GlContext32 { hdc: u32, last_error: u32 }
struct PipeEnd { id:u32, writable:bool }
struct PipeBuffer { data:VecDeque<u8>, cap:usize, read_open:bool, write_open:bool }
struct WaitableTimer { manual_reset:bool, signaled:bool, due_ms:Option<u64>, period_ms:u32 }
struct IocpQueue { packets:VecDeque<(u32,u32,u32)> }
struct MemDc32 { w: i32, h: i32, bitmap: u32, text: u32, bk: u32, opaque: bool, brush: u64, pen: u64, font: u64 }
struct Bitmap32 { w: i32, h: i32, pixels: Vec<u32> }
pub struct State { initial_tid:Option<sched::Tid>, base:u32, exe_size:u32, exe_path:String, allocations:BTreeMap<u32,u32>, protections:BTreeMap<u32,(u32,u32)>, tls:Vec<bool>, fls:[bool;128], fls_callbacks:[u32;128], fls_high:u32, fls_busy:[bool;128], fls_release:BTreeMap<sched::Tid,(usize,u32,Vec<u32>)>, templates:Vec<Vec<u8>>, workers:BTreeMap<sched::Tid,(u32,u32)>, slots:[bool;64], handles:BTreeMap<u32,(u32,Option<u32>)>, events:BTreeMap<u32,(bool,bool)>, mutexes:BTreeMap<u32,crate::win_critical::WindowsMutex>, semaphores:BTreeMap<u32,(u32,u32)>, critical_sections:crate::win_critical::CriticalSections, pipes:BTreeMap<u32,PipeEnd>, pipe_buffers:BTreeMap<u32,PipeBuffer>, next_pipe_id:u32, srw_locks:crate::win_critical::SrwLocks, tokens:BTreeMap<u32,u32>, waitable_timers:BTreeMap<u32,WaitableTimer>, iocps:BTreeMap<u32,IocpQueue>, next_handle:u32, reg_keys:BTreeMap<String,RegKey>, reg_handles:BTreeMap<u32,String>, next_reg_handle:u32, exiting:Vec<sched::Tid>, modules:Vec<Module>, static_modules:Vec<u32>, disabled:Vec<u32>, loader_owner:Option<sched::Tid>, loader_depth:u32, activation_frames:BTreeMap<sched::Tid,Vec<(u32,u32)>>, activation_cookie:u32, contexts:BTreeMap<u32,(u32,Vec<u8>)>, next_context:u32, seh:BTreeMap<sched::Tid,Vec<SehPending>>, veh_handlers:Vec<(u32,u32)>, next_veh_handle:u32, unhandled_filter:u32, cwd:String, env:Vec<(String,String)>, gui:g::Session, modifiers:u16, mem_dcs:BTreeMap<u32,MemDc32>, bitmaps:BTreeMap<u32,Bitmap32>, next_gdi_handle:u32, conts:BTreeMap<sched::Tid,Vec<Cont32>>, wsa_refs:u32, wave_outs:BTreeMap<u32,(u16,u32,u16)>, com_init:BTreeMap<sched::Tid,(u32,u32)>, gl_contexts:BTreeMap<u32,GlContext32>, gl_current:BTreeMap<sched::Tid,u32>, next_gl_ctx:u32, gl_strings:BTreeMap<u32,u32>, wow64_fs_disabled:BTreeMap<sched::Tid,bool>, dialog_results:BTreeMap<u64,u32>, sym_procs:Vec<u32>, sym_options:u32, inet_handles:Vec<u32>, next_inet_handle:u32, devinfo_sets:Vec<u32>, next_devinfo:u32 }
fn h(b:&[u8],o:usize)->Result<u16,i64>{Ok(u16::from_le_bytes(b.get(o..o.checked_add(2).ok_or(BAD)?).ok_or(BAD)?.try_into().map_err(|_|BAD)?))}
fn w(b:&[u8],o:usize)->Result<u32,i64>{Ok(u32::from_le_bytes(b.get(o..o.checked_add(4).ok_or(BAD)?).ok_or(BAD)?.try_into().map_err(|_|BAD)?))}
fn put(b:&mut[u8],o:usize,v:u32)->Result<(),i64>{b.get_mut(o..o.checked_add(4).ok_or(BAD)?).ok_or(BAD)?.copy_from_slice(&v.to_le_bytes());Ok(())}
fn name(b:&[u8],o:usize)->Result<&str,i64>{let s=b.get(o..).ok_or(BAD)?;let n=s.iter().take(256).position(|&x|x==0).ok_or(BAD)?;core::str::from_utf8(&s[..n]).map_err(|_|BAD)}
pub fn is_pe32(b:&[u8])->bool{w(b,60).ok().is_some_and(|o|h(b,o as usize+24)==Ok(0x10b))}
const APIS:[(&str,u16);338]=[("ExitProcess",4),("GetStdHandle",4),("WriteFile",20),("GetCurrentProcessId",0),("GetLastError",0),("SetLastError",4),("GetModuleHandleA",4),("Sleep",4),("GetCurrentThreadId",0),("GetCommandLineA",0),("VirtualAlloc",16),("VirtualFree",12),("GetProcessHeap",0),("HeapAlloc",12),("HeapFree",12),("HeapSize",12),("GetCurrentProcess",0),("GetCurrentThread",0),("TlsAlloc",0),("TlsFree",4),("TlsGetValue",4),("TlsSetValue",8),("HeapValidate",12),("GetProcessId",4),("VirtualProtect",16),("GetModuleHandleW",4),("CreateThread",24),("ExitThread",4),("WaitForSingleObject",8),("GetExitCodeThread",8),("CloseHandle",4),("GetThreadId",4),("FlsAlloc",4),("FlsFree",4),("FlsGetValue",4),("FlsSetValue",8),("DisableThreadLibraryCalls",4),("GetCommandLineW",0),("GetCurrentThreadStackLimits",8),("DuplicateHandle",28),("GetEnvironmentStringsW",0),("FreeEnvironmentStringsW",4),("GetStartupInfoW",4),("GetCurrentDirectoryW",8),("GetCurrentActCtx",4),("ActivateActCtx",8),("DeactivateActCtx",8),("CreateActCtxW",4),("AddRefActCtx",4),("ReleaseActCtx",4),("RaiseException",16),("RtlUnwind",16),("RtlGetLastNtStatus",0),("RtlSetLastWin32Error",4),("GetVersion",0),("GetVersionExW",4),("GetVersionExA",4),("IsWow64Process",8),("GetSystemInfo",4),("GetNativeSystemInfo",4),("GetModuleHandleExA",12),("GetModuleHandleExW",12),("GetFileAttributesA",4),("GetFileAttributesW",4),("GetFileAttributesExA",12),("GetFileAttributesExW",12),("GetDiskFreeSpaceExA",16),("GetDiskFreeSpaceExW",16),("GetDriveTypeA",4),("GetDriveTypeW",4),("FlushFileBuffers",4),("SetFilePointerEx",20),("GetTickCount64",0),("QueryPerformanceCounter",4),("QueryPerformanceFrequency",4),("GetEnvironmentVariableA",12),("GetEnvironmentVariableW",12),("GetTempPathA",8),("GetTempPathW",8),("CreateDirectoryA",8),("CreateDirectoryW",8),("DeleteFileA",4),("DeleteFileW",4),("MoveFileA",8),("MoveFileW",8),("InitializeCriticalSection",4),("EnterCriticalSection",4),("LeaveCriticalSection",4),("DeleteCriticalSection",4),("CreateEventA",16),("CreateEventW",16),("SetEvent",4),("ResetEvent",4),("RegOpenKeyExA",20),("RegOpenKeyExW",20),("RegQueryValueExA",24),("RegQueryValueExW",24),("RegSetValueExA",24),("RegSetValueExW",24),("RegCloseKey",4),("LoadLibraryA",4),("LoadLibraryW",4),("GetProcAddress",8),("FreeLibrary",4),("GetModuleFileNameA",12),("GetModuleFileNameW",12),("GetCurrentDirectoryA",8),("SetCurrentDirectoryA",4),("SetCurrentDirectoryW",4),("CreateMutexA",12),("CreateMutexW",12),("ReleaseMutex",4),("CreateSemaphoreA",16),("CreateSemaphoreW",16),("ReleaseSemaphore",12),("InterlockedIncrement",4),("InterlockedDecrement",4),("InterlockedExchange",8),("MessageBoxA",16),("MessageBoxW",16),("RegisterClassExA",4),("RegisterClassExW",4),("CreateWindowExA",48),("CreateWindowExW",48),("ShowWindow",8),("UpdateWindow",4),("DestroyWindow",4),("DefWindowProcA",16),("DefWindowProcW",16),("GetMessageA",16),("GetMessageW",16),("PeekMessageA",20),("PeekMessageW",20),("TranslateMessage",4),("DispatchMessageA",4),("DispatchMessageW",4),("PostQuitMessage",4),("BeginPaint",8),("EndPaint",8),("GetDC",4),("ReleaseDC",8),("FillRect",12),("TextOutA",20),("TextOutW",20),("GetSystemMetrics",4),("malloc",0),("free",0),("calloc",0),("realloc",0),("memcpy",0),("memset",0),("strlen",0),("strcmp",0),("puts",0),("exit",0),("WSAStartup",8),("WSACleanup",0),("WSAGetLastError",0),("socket",12),("closesocket",4),("connect",12),("send",16),("recv",16),("timeGetTime",0),("waveOutOpen",24),("waveOutWrite",12),("waveOutClose",4),("SHGetFolderPathA",20),("SHGetFolderPathW",20),("ShellExecuteA",24),("ShellExecuteW",24),("GetUserNameA",8),("GetUserNameW",8),("RegCreateKeyExA",36),("RegCreateKeyExW",36),("RegDeleteKeyA",8),("RegDeleteKeyW",8),("RegDeleteValueA",8),("RegDeleteValueW",8),("GetOpenFileNameA",4),("GetOpenFileNameW",4),("GetSaveFileNameA",4),("GetSaveFileNameW",4),("CoInitialize",4),("CoInitializeEx",8),("CoUninitialize",0),("CoTaskMemAlloc",4),("CoTaskMemFree",4),("CoCreateGuid",4),("BCryptGenRandom",16),("wglCreateContext",4),("wglMakeCurrent",8),("wglDeleteContext",4),("glGetString",4),("glGetError",0),("Wow64DisableWow64FsRedirection",4),("Wow64RevertWow64FsRedirection",4),("GetSystemWow64DirectoryA",8),("GetSystemWow64DirectoryW",8),("GetWindowRect",8),("GetClientRect",8),("InvalidateRect",12),("DrawTextA",20),("DrawTextW",20),("GetDlgItem",8),("SetDlgItemTextA",12),("EndDialog",8),("Wow64Transition",0),("NtQuerySystemInformation",16),("NtQueryInformationProcess",20),("NtClose",4),("NtAllocateVirtualMemory",24),("NtFreeVirtualMemory",16),("CreatePipe",16),("PeekNamedPipe",24),("InitializeSRWLock",4),("AcquireSRWLockExclusive",4),("ReleaseSRWLockExclusive",4),("OpenProcessToken",12),("GetTokenInformation",20),("AllocateAndInitializeSid",44),("FreeSid",4),("CheckTokenMembership",12),("CreateWaitableTimerW",12),("SetWaitableTimer",24),("CancelWaitableTimer",4),("CreateIoCompletionPort",16),("PostQueuedCompletionStatus",16),("GetQueuedCompletionStatus",20),("PathFileExistsA",4),("PathFileExistsW",4),("PathCombineA",12),("PathCombineW",12),("SHGetKnownFolderPath",16),("GetProcessMemoryInfo",12),("EnumProcesses",12),("GetModuleFileNameExA",16),("GetModuleFileNameExW",16),("GetAdaptersAddresses",20),("GetAdaptersInfo",8),("GetUserProfileDirectoryA",12),("GetUserProfileDirectoryW",12),("GetFileVersionInfoSizeA",8),("GetFileVersionInfoSizeW",8),("GetFileVersionInfoA",16),("GetFileVersionInfoW",16),("VerQueryValueA",16),("VerQueryValueW",16),("DwmIsCompositionEnabled",4),("DwmGetWindowAttribute",16),("DwmSetWindowAttribute",16),("DwmFlush",0),("IsThemeActive",0),("IsAppThemed",0),("OpenThemeData",8),("CloseThemeData",4),("SetWindowTheme",12),("GetUserNameExA",12),("GetUserNameExW",12),("SymInitialize",12),("SymCleanup",4),("SymSetOptions",4),("SymGetOptions",0),("SetUnhandledExceptionFilter",4),("AddVectoredExceptionHandler",8),("RemoveVectoredExceptionHandler",4),("MoveWindow",24),("SetWindowPos",28),("PostMessageA",16),("PostMessageW",16),("SendMessageA",16),("SendMessageW",16),("CreateCompatibleDC",4),("CreateCompatibleBitmap",12),("SelectObject",8),("BitBlt",36),("DeleteDC",4),("DeleteObject",4),("CreateSolidBrush",4),("SetTextColor",8),("SetBkMode",8),("AlphaBlend",44),("TransparentBlt",44),("GradientFill",24),("CallNtPowerInformation",20),("WinHttpOpen",20),("WinHttpCloseHandle",4),("InternetOpenA",20),("InternetOpenW",20),("InternetCloseHandle",4),("SetupDiGetClassDevsA",16),("SetupDiDestroyDeviceInfoList",4),("WTSFreeMemory",4),("CorExitProcess",4),("NtDelayExecution",8),("NtQueryPerformanceCounter",8),("NtYieldExecution",0),("InitCommonControls",0),("InitCommonControlsEx",4),("SysAllocString",4),("SysFreeString",4),("SysStringLen",4),("VariantInit",4),("VariantClear",4),("DragAcceptFiles",8),("CreateDXGIFactory",8),("CreateDXGIFactory1",8),("D3D11CreateDevice",40),("LoadStringW",16),("SystemParametersInfoW",16),("CharLowerW",4),("OemToCharA",8),("SetUserObjectInformationW",16),("SetThreadLocale",4),("GetWindowsDirectoryA",8),("GetLocaleInfoA",16),("LCMapStringW",24),("LookupAccountSidA",28),("FDICreate",0),("FDICopy",0),("FDIIsCabinet",0),("FDIDestroy",0),("SetLayeredWindowAttributes",16),("GetLayeredWindowAttributes",16),("SetFocus",4),("GetFocus",0),("EnableWindow",8),("IsWindow",4),("IsWindowVisible",4),("IsWindowEnabled",4),("GetParent",4),("SetWindowTextA",8),("SetWindowTextW",8),("GetWindowTextA",12),("GetWindowTextW",12),("CreateFileA",28),("CreateFileW",28),("ReadFile",20)];
fn is_ntdll_api(api:&str)->bool{matches!(api,"RtlUnwind"|"_RtlUnwind@16"|"RtlGetLastNtStatus"|"_RtlGetLastNtStatus@0"|"RtlSetLastWin32Error"|"_RtlSetLastWin32Error@4"|"Wow64Transition"|"_Wow64Transition@0"|"NtQuerySystemInformation"|"_NtQuerySystemInformation@16"|"NtQueryInformationProcess"|"_NtQueryInformationProcess@20"|"NtClose"|"_NtClose@4"|"NtAllocateVirtualMemory"|"_NtAllocateVirtualMemory@24"|"NtFreeVirtualMemory"|"_NtFreeVirtualMemory@16"|"NtDelayExecution"|"_NtDelayExecution@8"|"NtQueryPerformanceCounter"|"_NtQueryPerformanceCounter@8"|"NtYieldExecution"|"_NtYieldExecution@0")}
// PE32 has its own registry dispatch, independent of the PE32+ export table.
fn supported_api32(module:&str, group:&str, api:&str)->bool {
 if matches!(api,"RegEnumKeyW"|"RegEnumValueW") {
  return module.eq_ignore_ascii_case("advapi32.dll") || module.eq_ignore_ascii_case("advapi32");
 }
 crate::windows::implemented(group,api)
}
fn api_slot(api:&str)->Option<usize>{
 APIS.iter().position(|a|a.0==api||alloc::format!("_{}@{}",a.0,a.1)==api)
  .or_else(||EXTRA_APIS.iter().position(|a|a.0==api||alloc::format!("_{}@{}",a.0,a.1)==api).map(|i|APIS.len()+i))
}
fn api_entry(slot:usize)->Option<(&'static str,u16)>{
 if slot<APIS.len(){APIS.get(slot).copied()}else{EXTRA_APIS.get(slot-APIS.len()).copied()}
}
const EXTRA_APIS:[(&str,u16);11]=[("TryEnterCriticalSection",4),("TryAcquireSRWLockExclusive",4),("TryAcquireSRWLockShared",4),("AcquireSRWLockShared",4),("ReleaseSRWLockShared",4),("SleepConditionVariableCS",12),("WakeConditionVariable",4),("WakeAllConditionVariable",4),("SleepConditionVariableSRW",16),("RegEnumKeyW",16),("RegEnumValueW",32)];
const fn api_offset(i:usize)->usize{if i<47{i*16}else{0xe000+(i-47)*16}}
fn image(s:&mut AddressSpace,b:&[u8],path:&str, dll:bool, ctx:&mut Loader)->Result<(u32,u32),i64>{
 let p=w(b,60)? as usize; if w(b,p)?!=0x4550 || h(b,p+4)?!=0x14c || (h(b,p+22)?&0x2000!=0)!=dll{return Err(BAD)}
 let n=h(b,p+6)? as usize;let os=h(b,p+20)? as usize;let o=p+24;
 if n==0||n>96||os<96||h(b,o)?!=0x10b||w(b,o+32)?!=4096{return Err(BAD)}
 let nx_compat=h(b,o+70)?&0x0100!=0;
 let size=w(b,o+56)? as usize;let headers=w(b,o+60)? as usize;let preferred=w(b,o+28)?;let entry=w(b,o+16)? as usize;
 if size==0||size>128*1024*1024||size%4096!=0||headers==0||headers>size||headers>b.len()||entry>=size{return Err(BAD)}
 if o.checked_add(os+n*40).is_none_or(|x|x>headers){return Err(BAD)} let dirs=w(b,o+92)? as usize; if dirs>16||96+dirs*8>os{return Err(BAD)}
 let dir=|i:usize|->Result<(usize,usize),i64>{if i>=dirs{Ok((0,0))}else{Ok((w(b,o+96+i*8)? as usize,w(b,o+100+i*8)? as usize))}};
 for i in [14]{if dir(i)?!=(0,0){return Err(BAD)}}
 let base=if !dll && preferred>=0x10000&&preferred%4096==0&&(preferred as u64+size as u64)<0x6f000000{preferred}else if !dll{0x400000}else{let mut a=if preferred>=0x10000000&&preferred<=0x1f800000&&preferred%4096==0{preferred}else{0x10000000}; while ctx.ranges.iter().any(|&(x,y)| a<y && x<a+size as u32){a+=0x800000;} if a+size as u32>0x20000000{return Err(OOM)} a};
 if ctx.ranges.iter().any(|&(x,y)|base<y&&x<base+size as u32){return Err(BAD)}ctx.ranges.push((base,base+size as u32));
 let mut mem=Vec::new();mem.try_reserve_exact(size).map_err(|_|OOM)?;mem.resize(size,0u8);mem[..headers].copy_from_slice(&b[..headers]);let mut regions=Vec::new();let head=(headers+4095)&!4095;regions.push((0,head,PROT_R));let mut exec=false;
 for i in 0..n{let t=o+os+i*40;let va=w(b,t+12)? as usize;let raw=w(b,t+16)? as usize;let off=w(b,t+20)? as usize;let len=(w(b,t+8)? as usize).max(raw);let flags=w(b,t+36)?;if len==0{continue}let end=va.checked_add(len).ok_or(BAD)?;let rounded=(end+4095)&!4095;
 if va%4096!=0||rounded>size||off.checked_add(raw).is_none_or(|x|x>b.len())||(nx_compat&&flags&0xa0000000==0xa0000000){return Err(BAD)}
 let prot=PROT_R|if flags&0x80000000!=0{PROT_W}else{0}|if flags&0x20000000!=0||!nx_compat{PROT_X}else{0};if prot&PROT_X!=0&&entry>=va&&entry<va+raw{exec=true}mem[va..va+raw].copy_from_slice(&b[off..off+raw]);regions.push((va,rounded,prot));}
 regions.sort_by_key(|r|r.0);if (!exec&&(!dll||entry!=0))||regions.windows(2).any(|r|r[0].1>r[1].0){return Err(BAD)}
 if base!=preferred{let (mut r,len)=dir(5)?;let end=r.checked_add(len).ok_or(BAD)?;if r==0||len==0||end>size{return Err(BAD)}while r<end{let page=w(&mem,r)? as usize;let block=w(&mem,r+4)? as usize;if block<8||block%2!=0||block>end-r{return Err(BAD)}for j in (r+8..r+block).step_by(2){let v=h(&mem,j)?;match v>>12{0=>{},3=>{let at=page+(v&4095) as usize;let old=w(&mem,at)?;put(&mut mem,at,old.wrapping_add(base.wrapping_sub(preferred)))?},_=>return Err(BAD)}}r+=block;}}
 let (mut d,len)=dir(1)?;if d!=0||len!=0{let end=d.checked_add(len).ok_or(BAD)?;if d==0||end>size{return Err(BAD)}let mut terminated=false;let mut count=0;while d+20<=end{let lookup=w(&mem,d)? as usize;let dllname=w(&mem,d+12)? as usize;let iat=w(&mem,d+16)? as usize;if lookup==0&&dllname==0&&iat==0{terminated=true;break}if iat==0{return Err(BAD)}let lib=String::from(name(&mem,dllname)?);bind(s,path,&lib,lookup,iat,&mut mem,ctx,&mut count)?;d+=20;}if !terminated{return Err(BAD)}}
 // Eager binding of RVA-based delay descriptors; no runtime delay helper required.
 let (mut d,len)=dir(13)?;if d!=0||len!=0{let end=d.checked_add(len).ok_or(BAD)?;if d==0||end>size{return Err(BAD)}let mut done=false;let mut count=0;while d+32<=end{if mem[d..d+32].iter().all(|&x|x==0){done=true;break}if w(&mem,d)?!=1||w(&mem,d+24)?!=0{return Err(BAD)}let lib=String::from(name(&mem,w(&mem,d+4)? as usize)?);let handle=w(&mem,d+8)? as usize;let iat=w(&mem,d+12)? as usize;let lookup=w(&mem,d+16)? as usize;if iat==0||lookup==0{return Err(BAD)}bind(s,path,&lib,lookup,iat,&mut mem,ctx,&mut count)?;if handle!=0{let module=if is_builtin_dll(&lib){builtin_module_handle(&lib).ok_or(BAD)?}else{load(s,path,&lib,ctx)?};put(&mut mem,handle,module)?;}d+=32;}if !done{return Err(BAD)}}
 // Static TLS for the initial thread. Allocate a separate low-address template per image.
 let (r,n)=dir(9)?;if r!=0||n!=0{if r==0||n<24||r.checked_add(n).is_none_or(|e|e>size){return Err(BAD)}let a=w(&mem,r)?;let e=w(&mem,r+4)?;let idx=w(&mem,r+8)?;let callbacks=w(&mem,r+12)?;let zero=w(&mem,r+16)? as usize;let off=|v:u32|v.checked_sub(base).map(|x|x as usize).filter(|&x|x<=size).ok_or(BAD);let raw=if a==0&&e==0{&mem[0..0]}else{mem.get(off(a)?..off(e)?).ok_or(BAD)?};let total=raw.len().checked_add(zero).ok_or(BAD)?;if total>65536||ctx.tls.len()>=17{return Err(BAD)}let addr=0x6f000000+ctx.tls.len() as u32*0x10000;let len=((total.max(1)+4095)&!4095) as u64;let mut template=vec![0;len as usize];template[..raw.len()].copy_from_slice(raw);s.add_vma(addr as u64,len,PROT_R|PROT_W)?;s.map_with_data(addr as u64,len,&template,PROT_R|PROT_W).map_err(|_|OOM)?;let slot=ctx.tls.len() as u32;ctx.tls.push(addr);ctx.static_modules.push(base);ctx.templates.push(template);put(&mut mem,off(idx)?,slot)?;if callbacks!=0{let c=off(callbacks)?;let mut done=false;for i in 0..32{let v=w(&mem,c+i*4)?;if v==0{done=true;break}let o=off(v)?;if !regions.iter().any(|&(a,e,p)|a<=o&&o<e&&p&PROT_X!=0){return Err(BAD)}ctx.attach.push((base,v,false));}if !done{return Err(BAD)}}}
 if dll{let (r,n)=dir(0)?;let mut m=Module{base,size:size as u32,entry:if entry==0{0}else{base+entry as u32},path:String::from(path),names:BTreeMap::new(),ord:BTreeMap::new(),refs:1,pinned:true};if r!=0||n!=0{let end=r.checked_add(n).ok_or(BAD)?;if r==0||n<40||end>size{return Err(BAD)}let first=w(&mem,r+16)?;let nf=w(&mem,r+20)? as usize;let nn=w(&mem,r+24)? as usize;let ft=w(&mem,r+28)? as usize;let nt=w(&mem,r+32)? as usize;let ot=w(&mem,r+36)? as usize;if nf>8192||nn>8192{return Err(BAD)}for i in 0..nf{let v=w(&mem,ft+i*4)? as usize;if v==0{continue}if v>=size{return Err(BAD)}if v>=r&&v<end{continue}m.ord.insert(first.checked_add(i as u32).ok_or(BAD)?,base+v as u32);}for i in 0..nn{let k=first.checked_add(h(&mem,ot+i*2)? as u32).ok_or(BAD)?;if let Some(&v)=m.ord.get(&k){m.names.insert(String::from(name(&mem,w(&mem,nt+i*4)? as usize)?),v);}}}ctx.modules.push(m);if entry!=0{ctx.attach.push((base,base+entry as u32,true));}}
 for (a,e,prot) in regions{let addr=base as u64+a as u64;let len=(e-a) as u64;s.add_vma(addr,len,prot)?;s.map_with_data(addr,len,&mem[a..e],prot).map_err(|_|OOM)?;}
 Ok((base,base+entry as u32))
}
fn bind(s:&mut AddressSpace,path:&str,lib:&str,lookup:usize,iat:usize,mem:&mut[u8],ctx:&mut Loader,count:&mut usize)->Result<(),i64>{
 let builtin=is_builtin_dll(lib);let module=if builtin{0}else{load(s,path,lib,ctx)?};let mut j=0;
 loop{
  let v=w(mem,if lookup==0{iat+j}else{lookup+j})?;if v==0{break}
  *count+=1;if *count>4096{return Err(BAD)}
  let target=if builtin{
   if v&0x80000000!=0{
    crate::kprintln!("HKOS_WIN32_IMPORT_UNSUPPORTED {}!#{}",lib,v&0xffff);return Err(BAD)
   }
   let api=name(mem,v as usize+2)?;
   if lib.eq_ignore_ascii_case("ntdll.dll")&&!is_ntdll_api(api){
    crate::kprintln!("HKOS_WIN32_IMPORT_UNSUPPORTED {}!{}",lib,api);return Err(BAD)
   }
   let Some(slot)=api_slot(api) else{
    crate::kprintln!("HKOS_WIN32_IMPORT_UNSUPPORTED {}!{}",lib,api);return Err(BAD)
   };
   let Some((canonical_api,_))=api_entry(slot) else{return Err(BAD)};
   let Some(group)=crate::windows::group(lib) else{
    crate::kprintln!("HKOS_WIN32_IMPORT_UNSUPPORTED {}!{}",lib,api);return Err(BAD)
   };
   if !supported_api32(lib,group,canonical_api){
    crate::kprintln!("HKOS_WIN32_IMPORT_UNSUPPORTED {}!{}",lib,api);return Err(BAD)
   }
   STUB+api_offset(slot) as u32
  }else{
   let m=ctx.modules.iter().find(|m|m.base==module).ok_or(BAD)?;
   if v&0x80000000!=0{*m.ord.get(&(v&0xffff)).ok_or(BAD)?}
   else{*m.names.get(name(mem,v as usize+2)?).ok_or(BAD)?}
  };
  put(mem,iat+j,target)?;j+=4;
 }
 Ok(())
}
#[derive(Clone)]
struct Module{base:u32,size:u32,entry:u32,path:String,names:BTreeMap<String,u32>,ord:BTreeMap<u32,u32>,refs:u32,pinned:bool}
struct Loader{ranges:Vec<(u32,u32)>,modules:Vec<Module>,active:Vec<String>,attach:Vec<(u32,u32,bool)>,tls:Vec<u32>,templates:Vec<Vec<u8>>,static_modules:Vec<u32>,uid:u32,gid:u32}
fn load(s:&mut AddressSpace,parent:&str,leaf:&str,ctx:&mut Loader)->Result<u32,i64>{
 if leaf.is_empty()||leaf.contains('/')||leaf.contains('\\')||leaf.contains(':')||leaf=="."||leaf==".."{return Err(BAD)}
 let dir=parent.rsplit_once('/').map(|x|x.0).unwrap_or("");let dir=if dir.is_empty(){"/"}else{dir};
 let entries=crate::fs::list_as(dir,ctx.uid,ctx.gid).map_err(|e|e.errno())?;let mut matches=entries.iter().filter(|(n,d,_)| !*d&&n.eq_ignore_ascii_case(leaf));let Some((n,_,_))=matches.next() else { crate::kprintln!("HKOS_WIN32_DLL_MISSING {}", leaf); return Err(-2i64); };if matches.next().is_some(){return Err(BAD)}let path=alloc::format!("{}/{}",dir.trim_end_matches('/'),n);
 if let Some(m)=ctx.modules.iter().find(|m|m.path==path){return Ok(m.base)}if ctx.ranges.len()>=17||ctx.active.iter().any(|x|x==&path){return Err(BAD)}
 crate::fs::access(&path,ctx.uid,ctx.gid,4).map_err(|e|e.errno())?;let node=crate::fs::lookup(&path).map_err(|e|e.errno())?;if node.size()>128*1024*1024{return Err(OOM)}let bytes=crate::fs::read_all(&path).map_err(|e|e.errno())?;ctx.active.push(path.clone());let result=image(s,&bytes,&path,true,ctx);ctx.active.pop();result.map(|x|x.0)
}
fn emit_notification(code:&mut[u8],pos:&mut usize,module:u32,init:u32,reason:u8)->Result<(),i64>{
 let mut guard=[0x68,0,0,0,0,0x6a,0,0xb8,0,0,0,0,0xcd,0x80,0x83,0xc4,8,0x85,0xc0,0x74,17];
 put(&mut guard,1,module)?;put(&mut guard,8,MAGIC+0x1001)?;
 let end=pos.checked_add(guard.len()).ok_or(BAD)?;if end>code.len(){return Err(BAD)}code[*pos..end].copy_from_slice(&guard);*pos=end;
 let mut bytes=[0x6a,0,0x6a,reason,0x68,0,0,0,0,0xb8,0,0,0,0,0xff,0xd0];
 put(&mut bytes,5,module)?;put(&mut bytes,10,init)?;
 let end=pos.checked_add(bytes.len()).ok_or(BAD)?;if end>code.len(){return Err(BAD)}code[*pos..end].copy_from_slice(&bytes);*pos=end;Ok(())
}
// Internal ring-3 trampoline calls. Never hold a kernel spinlock while
// executing foreign callbacks or sleeping for the loader owner.
fn emit_loader_gate(code:&mut[u8],pos:&mut usize,acquire:bool)->Result<(),i64>{
 let end=pos.checked_add(7).ok_or(BAD)?;
 if end>code.len(){return Err(BAD)}
 code[*pos]=0xb8;put(code,*pos+1,MAGIC+if acquire{0x1002}else{0x1003})?;
 code[*pos+5..end].copy_from_slice(&[0xcd,0x80]);*pos=end;Ok(())
}
fn build(s:&mut AddressSpace,b:&[u8],path:&str,args:&[u8],uid:u32,gid:u32)->Result<(TrapFrame,State),i64>{
 let mut ctx=Loader{ranges:Vec::new(),modules:Vec::new(),active:Vec::new(),attach:Vec::new(),tls:Vec::new(),templates:Vec::new(),static_modules:Vec::new(),uid,gid};let (base,entry)=image(s,b,path,false,&mut ctx)?;
 let mut code=vec![0xcc;65536];for (i,(_,pop)) in APIS.iter().enumerate(){let t=api_offset(i);code[t]=0xb8;put(&mut code,t+1,MAGIC+i as u32)?;code[t+5..t+7].copy_from_slice(&[0xcd,0x80]);code[t+7]=0xc2;code[t+8..t+10].copy_from_slice(&pop.to_le_bytes());}for (i,(_,pop)) in EXTRA_APIS.iter().enumerate(){let slot=APIS.len()+i;let t=api_offset(slot);code[t]=0xb8;put(&mut code,t+1,MAGIC+slot as u32)?;code[t+5..t+7].copy_from_slice(&[0xcd,0x80]);code[t+7]=0xc2;code[t+8..t+10].copy_from_slice(&pop.to_le_bytes());} // entry return terminates with eax
 code[768..771].copy_from_slice(&[0x50,0x6a,0]);code[771]=0xb8;put(&mut code,772,MAGIC)?;code[776..778].copy_from_slice(&[0xcd,0x80]);
 code[800..803].copy_from_slice(&[0x50,0x6a,0]);code[803]=0xb8;put(&mut code,804,MAGIC+27)?;code[808..810].copy_from_slice(&[0xcd,0x80]);
 // Initial-thread ExitThread cleanup, without DLL_THREAD_DETACH for the
 // process's initial thread. ExitProcess remains a separate lifecycle.
 let mut initial_cleanup=vec![0x50,0xbb,1,0,0,0,0xb8];
 initial_cleanup.extend_from_slice(&(MAGIC+0x1004).to_le_bytes());
 initial_cleanup.extend_from_slice(&[0xcd,0x80,0x85,0xc0,0x74,5,0x52,0xff,0xd0,0xeb,0xf0]);
 initial_cleanup.extend_from_slice(&[0x58,0x50,0x6a,0,0xb8]);
 initial_cleanup.extend_from_slice(&(MAGIC+0x1000).to_le_bytes());
 initial_cleanup.extend_from_slice(&[0xcd,0x80]);
 if 832+initial_cleanup.len()>896{return Err(BAD)}
 code[832..832+initial_cleanup.len()].copy_from_slice(&initial_cleanup);
 // FlsFree callback continuation: stdcall callback(value), then return BOOL.
 // No kernel lock is held while application code runs.
 let mut release=vec![0xb8];release.extend_from_slice(&(MAGIC+0x1005).to_le_bytes());
 release.extend_from_slice(&[0xcd,0x80,0x85,0xc0,0x74,5,0x52,0xff,0xd0,0xeb,0xf0,0xb8,1,0,0,0,0xc2,4,0]);
 code[896..896+release.len()].copy_from_slice(&release);
 // SEH handler return: EAX is disposition, transfer to kernel.
 code[0xff00..0xff09].copy_from_slice(&[0x89,0xc2,0xb8,0x06,0x10,0x32,0x58,0xcd,0x80]);
 // GUI callback return: EAX is WndProc result, transfer to kernel.
 code[0xff20..0xff29].copy_from_slice(&[0x89,0xc2,0xb8,0x07,0x10,0x32,0x58,0xcd,0x80]);
 let mut pos=1024usize;emit_loader_gate(&mut code,&mut pos,true)?;for &(module,init,check) in &ctx.attach{let mut bytes=vec![0x6a,0,0x6a,1,0x68];bytes.extend_from_slice(&module.to_le_bytes());bytes.push(0xb8);bytes.extend_from_slice(&init.to_le_bytes());bytes.extend_from_slice(&[0xff,0xd0]);if check{bytes.extend_from_slice(&[0x85,0xc0,0x75,0x0e,0x68,0x5a,0x04,0,0,0x6a,0,0xb8]);bytes.extend_from_slice(&MAGIC.to_le_bytes());bytes.extend_from_slice(&[0xcd,0x80]);}if pos+bytes.len()+14>0x8000{return Err(BAD)}code[pos..pos+bytes.len()].copy_from_slice(&bytes);pos+=bytes.len();}emit_loader_gate(&mut code,&mut pos,false)?;code[pos]=0xb8;put(&mut code,pos+1,entry)?;code[pos+5..pos+7].copy_from_slice(&[0xff,0xe0]);
 // Worker startup receives [return, parameter, entry] on its stack.
 // Callbacks run in user mode with the worker's own FS and TLS already installed.
 let mut pos=0x8000usize;emit_loader_gate(&mut code,&mut pos,true)?;
 for &(module,init,_) in &ctx.attach { if pos+38+11>0xc000{return Err(BAD)}emit_notification(&mut code,&mut pos,module,init,2)?; }
 emit_loader_gate(&mut code,&mut pos,false)?;if pos+4>0xc000{return Err(BAD)}
 // Tail jump to worker entry, preserving its stdcall return and argument.
 code[pos..pos+4].copy_from_slice(&[0xff,0x64,0x24,0x08]);
 // Normal worker return: preserve EAX across detach notifications.
 let mut pos=0xc000usize;code[pos]=0x50;pos+=1;
 // Preserve exit code on stack; EBX is the stdcall-preserved slot cursor.
 // mov ebx,1; mov eax,MAGIC+104; int 80h; test eax,eax; jz done;
 // push edx; call eax; jmp next. Kernel advances cursor and clears value.
 let mut cleanup=vec![0xbb,1,0,0,0,0xb8];cleanup.extend_from_slice(&(MAGIC+0x1004).to_le_bytes());
 cleanup.extend_from_slice(&[0xcd,0x80,0x85,0xc0,0x74,5,0x52,0xff,0xd0,0xeb,0xf0]);
 code[pos..pos+cleanup.len()].copy_from_slice(&cleanup);pos+=cleanup.len();emit_loader_gate(&mut code,&mut pos,true)?;
 for &(module,init,_) in ctx.attach.iter().rev(){if pos+38+18>0xe000{return Err(BAD)}emit_notification(&mut code,&mut pos,module,init,3)?;}
 emit_loader_gate(&mut code,&mut pos,false)?;if pos+11>0xe000{return Err(BAD)}code[pos]=0x58;pos+=1;code[pos..pos+3].copy_from_slice(&[0x50,0x6a,0]);pos+=3;code[pos]=0xb8;put(&mut code,pos+1,MAGIC+0x1000)?;code[pos+5..pos+7].copy_from_slice(&[0xcd,0x80]);
 s.add_vma(STUB as u64,65536,PROT_R|PROT_X)?;s.map_with_data(STUB as u64,65536,&code,PROT_R|PROT_X).map_err(|_|OOM)?;
 let mut cmd=String::from(path);if !args.is_empty(){cmd.push(' ');cmd.push_str(core::str::from_utf8(args).map_err(|_|BAD)?);}if cmd.len()>2047{return Err(BAD)}
 let mut data=process_data(base,entry,ctx.ranges[0].1-base,path,&cmd,&ctx)?;
 let opt=w(b,60)? as usize+24;
 for (off,value) in [(0xb4,h(b,opt+68)? as u32),(0xb8,h(b,opt+48)? as u32),(0xbc,h(b,opt+50)? as u32)] {put(&mut data,off,value)?;}
 s.add_vma(DATA as u64,data.len() as u64,PROT_R|PROT_W)?;s.map_with_data(DATA as u64,data.len() as u64,&data,PROT_R|PROT_W).map_err(|_|OOM)?;
 let cwd=String::from(path.rsplit_once('/').map(|x|if x.0.is_empty(){"/"}else{x.0}).unwrap_or("/"));
 let env=vec![
  (String::from("PATH"),String::from("C:\\bin;C:\\usr\\bin")),
  (String::from("USERPROFILE"),String::from("C:\\home\\user")),
  (String::from("HOMEDRIVE"),String::from("C:")),
  (String::from("HOMEPATH"),String::from("\\home\\user")),
  (String::from("TEMP"),String::from("C:\\tmp")),
  (String::from("TMP"),String::from("C:\\tmp")),
  (String::from("COMPUTERNAME"),String::from("HKOS")),
  (String::from("USERNAME"),String::from("user")),
  (String::from("OS"),String::from("Windows_NT")),
  (String::from("HKOS"),String::from("1")),
  (String::from("NUMBER_OF_PROCESSORS"),alloc::format!("{}",(crate::arch::smp::AP_STARTED.load(core::sync::atomic::Ordering::Acquire) as usize).saturating_add(1))),
 ];
 let mut reg_keys=default_registry();reg_load_hives(&mut reg_keys);
 s.add_vma((STACK-0x100000) as u64,0x100000,PROT_R|PROT_W)?;let sp=STACK-16;if !s.copy_out(sp as u64,&(STUB+768).to_le_bytes()){return Err(OOM)}let mut f=sched::user_frame((STUB+1024) as u64,sp as u64,0,0);f.cs=crate::arch::gdt::USER_CS32 as u64;Ok((f,State{initial_tid:None,base,exe_size:ctx.ranges[0].1-base,exe_path:String::from(path),allocations:BTreeMap::new(),protections:BTreeMap::new(),tls:Vec::new(),fls:[false;128],fls_callbacks:[0;128],fls_high:0,fls_busy:[false;128],fls_release:BTreeMap::new(),templates:ctx.templates,workers:BTreeMap::new(),slots:[false;64],handles:BTreeMap::new(),events:BTreeMap::new(),mutexes:BTreeMap::new(),semaphores:BTreeMap::new(),critical_sections:crate::win_critical::CriticalSections::default(),pipes:BTreeMap::new(),pipe_buffers:BTreeMap::new(),next_pipe_id:1,srw_locks:crate::win_critical::SrwLocks::default(),tokens:BTreeMap::new(),waitable_timers:BTreeMap::new(),iocps:BTreeMap::new(),next_handle:0x10000,reg_keys,reg_handles:BTreeMap::new(),next_reg_handle:0x5000_0000,exiting:Vec::new(),modules:ctx.modules,static_modules:ctx.static_modules,disabled:Vec::new(),loader_owner:None,loader_depth:0,activation_frames:BTreeMap::new(),activation_cookie:0,contexts:BTreeMap::new(),next_context:0x40000000,seh:BTreeMap::new(),veh_handlers:Vec::new(),next_veh_handle:0x4800_0000,unhandled_filter:0,cwd,env,gui:g::Session::new(),modifiers:0,mem_dcs:BTreeMap::new(),bitmaps:BTreeMap::new(),next_gdi_handle:0x4400_0000,conts:BTreeMap::new(),wsa_refs:0,wave_outs:BTreeMap::new(),com_init:BTreeMap::new(),gl_contexts:BTreeMap::new(),gl_current:BTreeMap::new(),next_gl_ctx:0x6000_0000,gl_strings:BTreeMap::new(),wow64_fs_disabled:BTreeMap::new(),dialog_results:BTreeMap::new(),sym_procs:Vec::new(),sym_options:0x0000_0002,inet_handles:Vec::new(),next_inet_handle:0x4600_0000,devinfo_sets:Vec::new(),next_devinfo:0x4700_0000}))
}
// NT x86 ABI subset. Explicit padding keeps host pointer width irrelevant.
#[repr(C)]
struct Tib32 { exception:u32, stack_base:u32, stack_limit:u32, subsystem:u32,
 fiber:u32, arbitrary:u32, self_ptr:u32 }
#[repr(C)]
struct Teb32Layout { tib:Tib32, environment:u32, pid:u32, tid:u32,
 rpc:u32, static_tls:u32, peb:u32, last_error:u32,
 critical_section_count:u32, csr_client_thread:u32, win32_thread_info:u32,
 user32_reserved:[u32;26], user_reserved:[u32;5], wow32_reserved:u32, current_locale:u32, fp_software_status:u32,
 system_reserved1:[u32;54], exception_code:i32, activation_stack:u32,
 reserved_activation_instrumentation:[u8;0x1d4-0x1ac], gdi_batch_offset:u32, gdi_batch_hdc:u32, gdi_batch_buffer:[u32;310], real_client_pid:u32, real_client_tid:u32, gdi_cached_process_handle:u32, gdi_client_pid:u32, gdi_client_tid:u32, gdi_thread_local_info:u32, win32_client_info:[u32;62], gl_dispatch_table:[u32;233], gl_reserved1:[u32;29], gl_reserved2:u32, gl_section_info:u32, gl_section:u32, gl_table:u32, gl_current_rc:u32, gl_context:u32, last_status:u32, static_unicode_length:u16, static_unicode_maximum:u16, static_unicode_pointer:u32, static_unicode_buffer:[u16;261], unicode_padding:[u8;2], deallocation_stack:u32, tls_slots:[u32;64],
 tls_links:[u32;2], vdm:u32, reserved_nt_rpc:u32, dbg_reserved:[u32;2], hard_error_mode:u32, instrumentation:[u32;9], activity_id:[u8;16], subprocess_tag:u32, perflib_data:u32, etw_trace_data:u32, winsock_data:u32, gdi_batch_count:u32, ideal_processor:u32, guaranteed_stack_bytes:u32, reserved_perf:u32, reserved_ole:u32, waiting_on_loader_lock:u32, saved_priority_state:u32, soft_patch_ptr:u32, thread_pool_data:u32, expansion:u32, mui_generation:u32, is_impersonating:u32, nls_cache:u32, shim_data:u32, heap_virtual_affinity:u32, current_transaction:u32, active_frame:u32, fls:u32,
 preferred_languages:u32, user_pref_languages:u32, merged_pref_languages:u32, mui_impersonation:u32, cross_teb_flags:u16, same_teb_flags:u16, txn_scope_enter_callback:u32, txn_scope_exit_callback:u32, txn_scope_context:u32, lock_count:u32, spare_ulong:u32, resource_ret_value:u32 }
const _: () = {
 assert!(core::mem::size_of::<Tib32>()==0x1c);
 assert!(core::mem::offset_of!(Tib32,exception)==0);
 assert!(core::mem::offset_of!(Tib32,stack_base)==4);
 assert!(core::mem::offset_of!(Tib32,stack_limit)==8);
 assert!(core::mem::offset_of!(Tib32,subsystem)==0xc);
 assert!(core::mem::offset_of!(Tib32,fiber)==0x10);
 assert!(core::mem::offset_of!(Tib32,arbitrary)==0x14);
 assert!(core::mem::offset_of!(Tib32,self_ptr)==0x18);
 assert!(core::mem::offset_of!(Teb32Layout,environment)==0x1c);
 assert!(core::mem::offset_of!(Teb32Layout,rpc)==0x28);
 assert!(core::mem::offset_of!(Teb32Layout,static_unicode_pointer)==0xbfc);
 assert!(core::mem::offset_of!(Teb32Layout,vdm)==0xf18);
 assert!(core::mem::offset_of!(Teb32Layout,reserved_nt_rpc)==0xf1c);
 assert!(core::mem::size_of::<Teb32Layout>()==0xfe4);
 assert!(core::mem::offset_of!(Teb32Layout,preferred_languages)==0xfb8);
 assert!(core::mem::offset_of!(Teb32Layout,same_teb_flags)==0xfca);
 assert!(core::mem::offset_of!(Teb32Layout,lock_count)==0xfd8);
 assert!(core::mem::offset_of!(Teb32Layout,resource_ret_value)==0xfe0);
 assert!(core::mem::offset_of!(Teb32Layout, peb)==0x30);
 assert!(core::mem::offset_of!(Teb32Layout, last_status)==0xbf4);
 assert!(core::mem::offset_of!(Teb32Layout,system_reserved1)==0xcc);
 assert!(core::mem::offset_of!(Teb32Layout,exception_code)==0x1a4);
 assert!(core::mem::offset_of!(Teb32Layout,gdi_batch_offset)==0x1d4);
 assert!(core::mem::offset_of!(Teb32Layout,real_client_pid)==0x6b4);
 assert!(core::mem::offset_of!(Teb32Layout,real_client_tid)==0x6b8);
 assert!(core::mem::offset_of!(Teb32Layout,win32_client_info)==0x6cc);
 assert!(core::mem::offset_of!(Teb32Layout,gl_dispatch_table)==0x7c4);
 assert!(core::mem::offset_of!(Teb32Layout,gl_reserved1)==0xb68);
 assert!(core::mem::offset_of!(Teb32Layout,gl_context)==0xbf0);
 assert!(core::mem::offset_of!(Teb32Layout, hard_error_mode)==0xf28);
 assert!(core::mem::offset_of!(Teb32Layout, static_unicode_length)==0xbf8);
 assert!(core::mem::offset_of!(Teb32Layout, static_unicode_buffer)==0xc00);
 assert!(core::mem::offset_of!(Teb32Layout, deallocation_stack)==0xe0c);
 assert!(core::mem::offset_of!(Teb32Layout, current_locale)==0xc4);
 assert!(core::mem::offset_of!(Teb32Layout, fp_software_status)==0xc8);
 assert!(core::mem::offset_of!(Teb32Layout, last_error)==0x34);
 assert!(core::mem::offset_of!(Teb32Layout, activation_stack)==0x1a8);
 assert!(core::mem::offset_of!(Teb32Layout, tls_slots)==0xe10);
 assert!(core::mem::offset_of!(Teb32Layout, tls_links)==0xf10);
 assert!(core::mem::offset_of!(Teb32Layout, pid)==0x20);
 assert!(core::mem::offset_of!(Teb32Layout, tid)==0x24);
 assert!(core::mem::offset_of!(Teb32Layout, static_tls)==0x2c);
 assert!(core::mem::offset_of!(Teb32Layout, critical_section_count)==0x38);
 assert!(core::mem::offset_of!(Teb32Layout, instrumentation)==0xf2c);
 assert!(core::mem::offset_of!(Teb32Layout, activity_id)==0xf50);
 assert!(core::mem::offset_of!(Teb32Layout, gdi_batch_count)==0xf70);
 assert!(core::mem::offset_of!(Teb32Layout, waiting_on_loader_lock)==0xf84);
 assert!(core::mem::offset_of!(Teb32Layout, expansion)==0xf94);
 assert!(core::mem::offset_of!(Teb32Layout, active_frame)==0xfb0);
 assert!(core::mem::offset_of!(Teb32Layout, fls)==0xfb4);
};
// NT x86 PEB subset through tracing flags. Reserved fields
// are deliberately zero; this is not a claim of a complete NT version ABI.
#[repr(C, align(8))]
struct Peb32Layout {
 flags:[u8;4], mutant:u32, image_base:u32, ldr:u32, parameters:u32,
 subsystem:u32, heap:u32, fast_lock:u32, atl_thunk_slist_ptr:u32, ifeo_key:u32, cross_process_flags:u32, kernel_callback_table:u32, system_reserved:u32, atl_thunk_slist_ptr32:u32, api_set_map:u32,
 tls_expansion_counter:u32, tls_bitmap:u32, tls_bits:[u32;2], read_only_shared_memory_base:u32, hotpatch_information:u32, read_only_static_server_data:u32, ansi_code_page_data:u32, oem_code_page_data:u32, unicode_case_table_data:u32,
 processors:u32, global_flag:u32, alignment_6c:u32, critical_section_timeout:[u32;2], heap_segment_reserve:u32, heap_segment_commit:u32, heap_decommit_total_free_threshold:u32, heap_decommit_free_block_threshold:u32,
 number_of_heaps:u32, maximum_number_of_heaps:u32, process_heaps:u32,
 gdi_shared_handle_table:u32, process_starter_helper:u32, gdi_dc_attribute_list:u32, loader_lock:u32,
 os_major:u32, os_minor:u32, os_build:u16, os_csd:u16, os_platform:u32,
 image_subsystem:u32, image_subsystem_major:u32, image_subsystem_minor:u32, active_process_affinity_mask:u32, gdi_handle_buffer:[u32;34], post_process_init_routine:u32, expansion_bitmap:u32, expansion_bits:[u32;32],
 session_id:u32, appcompat_flags:[u32;2], appcompat_flags_user:[u32;2],
 shim_data:u32, appcompat_info:u32, csd_version:[u32;2],
 activation_context_data:u32, process_assembly_storage_map:u32,
 system_default_activation_context_data:u32, system_assembly_storage_map:u32,
 minimum_stack_commit:u32, fls_callback:u32, fls_list_head:[u32;2],
 fls_bitmap:u32, fls_bitmap_bits:[u32;4], fls_high_index:u32,
 wer_registration_data:u32, wer_ship_assert_ptr:u32, context_data:u32,
 image_header_hash:u32, tracing_flags:u32,
}
const _: () = {
 assert!(core::mem::size_of::<Peb32Layout>()==0x248);
 assert!(core::mem::offset_of!(Peb32Layout,image_base)==8);
 assert!(core::mem::offset_of!(Peb32Layout,heap)==0x18);
 assert!(core::mem::offset_of!(Peb32Layout,tls_expansion_counter)==0x3c);
 assert!(core::mem::offset_of!(Peb32Layout,tls_bitmap)==0x40);
 assert!(core::mem::offset_of!(Peb32Layout,tls_bits)==0x44);
 assert!(core::mem::offset_of!(Peb32Layout,read_only_shared_memory_base)==0x4c);
 assert!(core::mem::offset_of!(Peb32Layout,unicode_case_table_data)==0x60);
 assert!(core::mem::offset_of!(Peb32Layout,api_set_map)==0x38);
 assert!(core::mem::offset_of!(Peb32Layout,critical_section_timeout)==0x70);
 assert!(core::mem::offset_of!(Peb32Layout,processors)==0x64);
 assert!(core::mem::offset_of!(Peb32Layout,os_major)==0xa4);
 assert!(core::mem::offset_of!(Peb32Layout,number_of_heaps)==0x88);
 assert!(core::mem::offset_of!(Peb32Layout,process_heaps)==0x90);
 assert!(core::mem::offset_of!(Peb32Layout,image_subsystem)==0xb4);
 assert!(core::mem::offset_of!(Peb32Layout,active_process_affinity_mask)==0xc0);
 assert!(core::mem::offset_of!(Peb32Layout,gdi_handle_buffer)==0xc4);
 assert!(core::mem::offset_of!(Peb32Layout,post_process_init_routine)==0x14c);
 assert!(core::mem::offset_of!(Peb32Layout,expansion_bitmap)==0x150);
 assert!(core::mem::offset_of!(Peb32Layout,expansion_bits)==0x154);
 assert!(core::mem::offset_of!(Peb32Layout,session_id)==0x1d4);
 assert!(core::mem::offset_of!(Peb32Layout,csd_version)==0x1f0);
 assert!(core::mem::offset_of!(Peb32Layout,minimum_stack_commit)==0x208);
 assert!(core::mem::offset_of!(Peb32Layout,fls_callback)==0x20c);
 assert!(core::mem::offset_of!(Peb32Layout,fls_list_head)==0x210);
 assert!(core::mem::offset_of!(Peb32Layout,fls_bitmap)==0x218);
 assert!(core::mem::offset_of!(Peb32Layout,fls_bitmap_bits)==0x21c);
 assert!(core::mem::offset_of!(Peb32Layout,fls_high_index)==0x22c);
 assert!(core::mem::offset_of!(Peb32Layout,tracing_flags)==0x240);
};
// Empty ACTIVATION_CONTEXT_STACK32: active frame null, circular frame cache,
// flags and cookie sequence zero. No manifest activation is implied.
fn init_activation(d:&mut [u8], teb_offset:usize, backing_offset:usize, base:u32)->Result<(),i64>{
 let addr=base.checked_add(backing_offset as u32).ok_or(BAD)?;
 put(d,teb_offset+0x1a8,addr)?;
 put(d,backing_offset+4,addr+4)?;
 put(d,backing_offset+8,addr+4)?;
 Ok(())
}
// Initialize an unlinked LIST_ENTRY, rather than null pointers that crash
// consumers testing whether the list is empty. Each thread owns its entry.
fn init_teb_links(d:&mut [u8], offset:usize, teb:u32)->Result<(),i64>{
 let link=teb.checked_add(0xf10).ok_or(BAD)?;
 put(d,offset+0xf10,link)?;put(d,offset+0xf14,link)?;
 // Empty per-thread UNICODE_STRING backed by the inline 261-WCHAR buffer.
 put(d,offset+0xbf8,522u32<<16)?;
 put(d,offset+0xbfc,teb.checked_add(0xc00).ok_or(BAD)?)?;
 Ok(())
}
// NT 6.1 x86 compatibility target; only the verified prefix is represented.
#[repr(C)]
struct Unicode32 { length:u16, maximum:u16, buffer:u32 }
#[repr(C)]
struct Params32Prefix {
 maximum:u32,length:u32,flags:u32,debug:u32,console:u32,console_flags:u32,
 stdin:u32,stdout:u32,stderr:u32,cwd:Unicode32,cwd_handle:u32,
 dll_path:Unicode32,image:Unicode32,command:Unicode32,environment:u32,
 startup:[u32;9],window_title:Unicode32,desktop:Unicode32,shell:Unicode32,runtime:Unicode32,
}
const _: () = {
 assert!(core::mem::size_of::<Params32Prefix>()==0x90);
 assert!(core::mem::offset_of!(Params32Prefix,command)==0x40);
 assert!(core::mem::offset_of!(Params32Prefix,environment)==0x48);
 assert!(core::mem::offset_of!(Params32Prefix,window_title)==0x70);
};
// Windows 32-bit NT layout subset, with distinct PEB, TEB, parameters and loader storage.
fn process_data(base:u32,entry:u32,size:u32,path:&str,cmd:&str,ctx:&Loader)->Result<Vec<u8>,i64>{
 let mut d=vec![0u8;0x23000];let mut cursor=0x8000usize;
 fn wide(d:&mut[u8],cursor:&mut usize,at:usize,value:&str)->Result<(),i64>{
  let units:Vec<u16>=value.encode_utf16().collect();let bytes=units.len().checked_mul(2).ok_or(BAD)?;let end=cursor.checked_add(bytes+2).ok_or(BAD)?;if end>0x20000||bytes>65532{return Err(BAD)}
  d[at..at+2].copy_from_slice(&(bytes as u16).to_le_bytes());d[at+2..at+4].copy_from_slice(&((bytes+2) as u16).to_le_bytes());put(d,at+4,DATA+*cursor as u32)?;for (i,v) in units.iter().enumerate(){d[*cursor+i*2..*cursor+i*2+2].copy_from_slice(&v.to_le_bytes());}*cursor=end;Ok(())
 }
 for (o,v) in [(8,base),(0xc,LDR),(0x10,PARAM),(0x18,1),(4,u32::MAX),(0x64,crate::arch::smp::AP_STARTED.load(core::sync::atomic::Ordering::Acquire).saturating_add(1))]{put(&mut d,o,v)?;}
 // NT 6.1 SP1 is the target ABI, not a claim of full Windows compatibility.
 for (o,v) in [(0xa4,NT_MAJOR),(0xa8,NT_MINOR),(0xac,NT_BUILD|((NT_SP as u32)<<24)),(0xb0,NT_PLATFORM)]{put(&mut d,o,v)?;}
 let cpu_count=w(&d,0x64)?.clamp(1,32);
 put(&mut d,0xc0,u32::MAX >> (32-cpu_count))?;
 // One logical process heap; the handle matches GetProcessHeap, not an NT heap header.
 for (o,v) in [(0x88,1),(0x8c,1),(0x90,DATA+0x5010),(0x5010,1)] {put(&mut d,o,v)?;}
 // Service-pack string and initial default-fiber FLS list.
 for (o,v) in [(0x1f0,(30u32<<16)|28),(0x1f4,DATA+0x5020),(0x210,DATA+0x21000),(0x214,DATA+0x21000),(0x21000,DATA+0x210),(0x21004,DATA+0x210),(0x20c,DATA+0x5100),(0x218,DATA+0x5040),(0x5040,128),(0x5044,DATA+0x21c),(0x21c,1)] {put(&mut d,o,v)?;}
 for (i,c) in NT_CSD.encode_utf16().enumerate(){d[0x5020+i*2..0x5022+i*2].copy_from_slice(&c.to_le_bytes());}
 // PEB TLS bitmap descriptors and backing words (NT x86 offsets).
 for (o,v) in [(0x40,DATA+0x5000),(0x150,DATA+0x5008),(0x5000,64),(0x5004,DATA+0x44),(0x5008,1024),(0x500c,DATA+0x154)]{put(&mut d,o,v)?;}
 // NT_TIB and commonly consumed TEB fields. Unsupported fields remain zero.
 for (o,v) in [(0,u32::MAX),(4,STACK),(8,STACK-0x100000),(0x18,TEB),(0xc4,0x409),(0x2c,TEB+0x1000),(0x30,DATA),(0x34,0),(0xe0c,STACK-0x100000),(0xf94,tls_expansion(TEB as u64) as u32),(0xfb4,fls_base(TEB as u64) as u32)]{put(&mut d,0x2000+o,v)?;}
 init_activation(&mut d,0x2000,0x22000,DATA)?;
 init_teb_links(&mut d,0x2000,TEB)?;
 // SameTebFlags.InitialThread (bit 3), only for the process initial thread.
 d[0x2000+0xfca..0x2000+0xfcc].copy_from_slice(&8u16.to_le_bytes());
 for (i,&addr) in ctx.tls.iter().enumerate(){put(&mut d,0x3000+i*4,addr)?;}
 d[0x800..0x800+cmd.len()].copy_from_slice(cmd.as_bytes());
 for (o,v) in [(0,0x100),(4,0x90),(8,1),(0x18,0),(0x1c,1),(0x20,2),(0x48,DATA+0x7ff0),(0x68,0x100)]{put(&mut d,0x4000+o,v)?;}
 wide(&mut d,&mut cursor,0x4024,path.rsplit_once('/').map(|x|if x.0.is_empty(){"/"}else{x.0}).unwrap_or("/"))?;
 wide(&mut d,&mut cursor,0x4038,path)?;
 wide(&mut d,&mut cursor,0x4030,"")?;
 wide(&mut d,&mut cursor,0x4070,path)?;
 wide(&mut d,&mut cursor,0x4078,"")?;
 wide(&mut d,&mut cursor,0x4080,"")?;
 wide(&mut d,&mut cursor,0x4088,"")?;
 // Stable UTF-16 command line, separate from the ANSI buffer and TEB.
 let mut units=0usize;
 for v in cmd.encode_utf16(){if units>=2047{return Err(BAD)}let off=0x1000+units*2;d[off..off+2].copy_from_slice(&v.to_le_bytes());units+=1;}
 d[0x4040..0x4042].copy_from_slice(&((units*2) as u16).to_le_bytes());
 d[0x4042..0x4044].copy_from_slice(&((units*2+2) as u16).to_le_bytes());
 put(&mut d,0x4044,DATA+0x1000)?;
 put(&mut d,0x6000,0x30)?;d[0x6004]=1;
 let mut modules=vec![(base,entry,size,path)];for m in &ctx.modules{modules.push((m.base,m.entry,m.size,m.path.as_str()));}
 for (i,&(b,e,n,p)) in modules.iter().enumerate(){let o=0x6100+i*0x80;put(&mut d,o+0x18,b)?;put(&mut d,o+0x1c,e)?;put(&mut d,o+0x20,n)?;wide(&mut d,&mut cursor,o+0x24,p)?;wide(&mut d,&mut cursor,o+0x2c,p.rsplit('/').next().unwrap_or(p))?;}
 // Load/memory order include the executable; initialization order contains dependencies only.
 for (head,link,first) in [(0x600c,0usize,0usize),(0x6014,8,0),(0x601c,16,1)]{let count=modules.len();let node=|i:usize|0x6100+i*0x80+link;let addr=|o:usize|DATA+o as u32;put(&mut d,head,addr(if first<count{node(first)}else{head}))?;put(&mut d,head+4,addr(if first<count{node(count-1)}else{head}))?;for i in first..count{let o=node(i);put(&mut d,o,addr(if i+1<count{node(i+1)}else{head}))?;put(&mut d,o+4,addr(if i>first{node(i-1)}else{head}))?;}}
 Ok(d)
}
pub fn spawn(path:&str,b:&[u8],args:&[u8],ppid:sched::Pid)->Result<sched::Pid,i64>{let mut s=AddressSpace::new().ok_or(OOM)?;let (f,st)=match build(&mut s,b,path,args,process::get(ppid).map_or(0,|p|p.uid),process::get(ppid).map_or(0,|p|p.gid)){Ok(x)=>x,Err(e)=>{s.destroy();return Err(e)}};let p=process::register(ppid,path.rsplit('/').next().unwrap_or(path),s,process::default_handles());p.set_windows32_personality(st);if let Err(e)=process::add_thread_with(&p,f,false,Some(TEB as u64),|tid| { let mut ids=[0u8;8]; ids[..4].copy_from_slice(&(p.pid as u32).to_le_bytes()); ids[4..].copy_from_slice(&(tid as u32).to_le_bytes()); {let mut sp=p.space.lock();if !sp.copy_out((TEB+0x20) as u64,&ids)||!sp.copy_out((TEB+0x6b4) as u64,&ids){return Err(-14)}} let mut g=p.windows32.lock();g.as_mut().ok_or(BAD)?.initial_tid=Some(tid);Ok(()) }){process::discard_unstarted(&p);return Err(e)}crate::kprintln!("HKOS_WIN_EXEC pid={} path={} abi=PE32",p.pid,path);Ok(p.pid)}
pub fn thread_cleanup(p:&process::Process,tid:sched::Tid,code:i64) {
 if let Some(st)=p.windows32.lock().as_mut(){
  if st.initial_tid==Some(tid){st.initial_tid=None;let mut sp=p.space.lock();let _=publish_fls_list(&mut sp,st);let _=sp.copy_out(fls_base(TEB as u64),&[0;520]);}
  st.critical_sections.abandon(tid);
  st.srw_locks.abandon(tid);
  for mutex in st.mutexes.values_mut(){mutex.abandon(tid);}
  for (target,status) in st.handles.values_mut(){if *target==tid as u32{*status=Some(code as u32);}}
  st.exiting.retain(|&t|t!=tid);
  st.seh.remove(&tid);
  st.conts.remove(&tid);
  if let Some((i,_,_))=st.fls_release.remove(&tid){st.fls_busy[i]=false;}
  if let Some(frames)=st.activation_frames.remove(&tid){for (_,handle) in frames{context_release(st,handle);}}
  if st.loader_owner==Some(tid){st.loader_owner=None;st.loader_depth=0;}
 }
 // TLS values reside in the TEB; worker storage is released by thread_reaped.
}
// NT x86 TEB.TlsSlots[64] and TlsExpansionSlots[1024]. The expansion
// backing is private to each thread and separate from the static TLS vector.
fn tls_expansion(teb:u64)->u64 {if teb==TEB as u64 {DATA as u64+0x20000} else {teb+0x112000}}
fn tls_address(teb:u64,i:usize)->u64 {
 if i<64 {teb+0xe10+i as u64*4} else {tls_expansion(teb)+(i-64) as u64*4}
}
// Publish the authoritative allocation state, never follow user-written pointers.
fn publish_tls_bitmap(p:&process::Process,st:&State,i:usize,allocated:bool)->bool {
 if i>=1088 {return false}
 let start=if i<64 {0}else{64};
 let word=(i-start)/32;
 let mut bits=0u32;
 for j in 0..32 {let k=start+word*32+j;if if k==i {allocated}else{st.tls.get(k)==Some(&true)} {bits|=1u32<<j;}}
 let offset=if i<64 {0x44}else{0x154};
 p.space.lock().copy_out(DATA as u64+offset+word as u64*4,&bits.to_le_bytes())
}
fn clear_tls_slot(p:&process::Process,st:&State,i:usize)->bool {
 if i>=1088 {return false}
 let mut sp=p.space.lock();
 if st.initial_tid.is_some()&&!sp.copy_out(tls_address(TEB as u64,i),&[0;4]) {return false}
 for &(base,_) in st.workers.values(){if !sp.copy_out(tls_address(base as u64,i),&[0;4]){return false}}
 true
}
// FLS backing for the default (non-converted) fiber.
fn fls_base(teb:u64)->u64 {if teb==TEB as u64 {DATA as u64+0x21000} else {teb+0x113000}}
fn fls_address(teb:u64,i:usize)->u64 {fls_base(teb)+8+i as u64*4}
// Rebuild the guest-visible circular list from trusted thread metadata only.
// Caller holds the process personality lock and address-space lock.
fn publish_fls_list(sp:&mut AddressSpace,st:&State)->bool {
 let head=DATA as u64+0x210;
 let mut nodes=[0u64;66];nodes[0]=head;let mut n=1;
 if st.initial_tid.is_some(){nodes[n]=fls_base(TEB as u64);n+=1;}
 for &(base,_) in st.workers.values(){if n==nodes.len(){return false}nodes[n]=fls_base(base as u64);n+=1;}
 for i in 0..n {let mut links=[0u8;8];links[..4].copy_from_slice(&(nodes[(i+1)%n] as u32).to_le_bytes());links[4..].copy_from_slice(&(nodes[(i+n-1)%n] as u32).to_le_bytes());if !sp.copy_out(nodes[i],&links){return false}}
 true
}
fn fls_has_values(p:&process::Process,st:&State,i:usize)->bool {
 let mut sp=p.space.lock();let mut b=[0;4];
 for teb in st.initial_tid.iter().map(|_|TEB).chain(st.workers.values().map(|&(base,_)|base)) {
  if !sp.copy_in(fls_address(teb as u64,i),&mut b)||u32::from_le_bytes(b)!=0{return true}
 }false
}
// Publish the FLS bitmap and high-water index as one contiguous write.
// Slot zero is reserved. The kernel allocation table remains authoritative.
fn publish_fls_bitmap(p:&process::Process,st:&State,i:usize,allocated:bool,callback:u32)->bool {
 let mut bytes=[0u8;20];let mut words=[0u32;4];words[0]=1;
 let mut high=st.fls_high;
 for k in 1..128 {if if k==i {allocated}else{st.fls[k]} {words[k/32]|=1u32<<(k%32);high=high.max(k as u32);}}
 for (j,w) in words.iter().enumerate(){bytes[j*4..j*4+4].copy_from_slice(&w.to_le_bytes());}
 bytes[16..20].copy_from_slice(&high.to_le_bytes());
 let mut sp=p.space.lock();
 // Guest-visible callback mirror; never used as a kernel dispatch source.
 let mut callbacks=[0u8;512];
 for k in 1..128 {let cb=if k==i {callback}else{st.fls_callbacks[k]};callbacks[k*4..k*4+4].copy_from_slice(&cb.to_le_bytes());}
 if !sp.copy_out(DATA as u64+0x5100,&callbacks){return false}
 if !sp.copy_out(DATA as u64+0x21c,&bytes){let _=sp.copy_out(DATA as u64+0x5100+i as u64*4,&st.fls_callbacks[i].to_le_bytes());return false}
 true
}
fn clear_fls(p:&process::Process,st:&State,i:usize)->bool {
 let mut sp=p.space.lock();
 if st.initial_tid.is_some()&&!sp.copy_out(fls_address(TEB as u64,i),&[0;4]){return false}
 for &(base,_) in st.workers.values(){if !sp.copy_out(fls_address(base as u64,i),&[0;4]){return false}}
 true
}
// Validate the actual split API trampoline layout, not a contiguous table.
const _: () = {
    let mut i = 0;
    while i < APIS.len() + EXTRA_APIS.len() {
        let start = api_offset(i);
        let end = start + 16;
        assert!(end <= 768 || (start >= 0xe000 && end <= 0xff00));
        if i > 0 { assert!(api_offset(i - 1) + 16 <= start); }
        i += 1;
    }
};
const _: () = assert!(0x113000+8+128*4 <= 0x120000);
pub fn dispatch(f:&mut TrapFrame)->Result<u64,i64>{if f.cs!=crate::arch::gdt::USER_CS32 as u64||f.vector!=0x80{return Err(-38)}let p=process::current().ok_or(-3)?;let teb=sched::current_compat_teb().ok_or(-14)?;{let g=p.windows32.lock();let st=g.as_ref().ok_or(BAD)?;let tid=sched::current_tid();let expected=if st.initial_tid==Some(tid){TEB}else{st.workers.get(&tid).ok_or(BAD)?.0};if teb!=expected as u64{return Err(BAD)}}let mut error=[0u8;4];if !p.space.lock().copy_in(teb+0x34,&mut error){return Err(-14)}sched::set_win_last_error(u32::from_le_bytes(error));let id=(f.rax as u32).wrapping_sub(MAGIC);if id==0x1006{return seh_return(&p,f);}if id==0x1007{return gui_callback_return(&p,f,teb);}let arg=|i:u64|->Result<u32,i64>{let a=(f.rsp as u32 as u64).checked_add(4+i*4).ok_or(-14)?;let mut b=[0;4];if !p.space.lock().copy_in(a,&mut b){return Err(-14)}Ok(u32::from_le_bytes(b))};if id==51 {
 let target=arg(0)?;let ip=arg(1)?;let record=arg(2)?;let value=arg(3)?;
 if begin_unwind(&p,f,target,ip,record,value){return Ok(f.rax)}
 crate::syscall::kill_siblings_and_exit(p,0xc0000027u32 as i64)
 }if id==50 {
 let code=arg(0)?;let flags=arg(1)? & 1;let count=arg(2)?.min(15);let ptr=arg(3)?;
 let mut info=[0u32;15];if count!=0 {let bytes=crate::syscall::copy_in(&p,ptr as u64,count as u64*4)?;for i in 0..count as usize{info[i]=w(&bytes,i*4)?;}}
 let mut resume=*f;let ret={let mut b=[0;4];if !p.space.lock().copy_in(f.rsp,&mut b){return Err(-14)}u32::from_le_bytes(b)};resume.rip=ret as u64;resume.rsp=f.rsp.checked_add(20).ok_or(BAD)?;
 if dispatch_exception_inner(&mut resume,code,flags,&info[..count as usize],f.rip as u32){*f=resume;return Ok(f.rax)}
 crate::syscall::kill_siblings_and_exit(p,code as i64)
 }let val=match id{0=>{let code=arg(0)?;crate::syscall::kill_siblings_and_exit(p,code as i64)},1=>match arg(0)? as i32{-10=>0,-11=>1,-12=>2,_=>u32::MAX},2=>{let h=arg(0)?;let ptr=arg(1)?;let len=arg(2)?;let out=arg(3)?;let overlap=arg(4)?;if overlap==0&&!matches!(h,1|2)&&p.windows32.lock().as_ref().is_some_and(|st|st.pipes.contains_key(&h)){write_pipe(&p,h,ptr,len,out)}else if !matches!(h,1|2){file_io32(&p,h,ptr,len,out,overlap,true)?}else{let mut ok=false;if overlap==0&&matches!(h,1|2)&&len<=65536&&out!=0{if let Ok(bytes)=crate::syscall::copy_in(&p,ptr as u64,len as u64){if p.space.lock().copy_out(out as u64,&len.to_le_bytes()){crate::console::user_write(&bytes);ok=true;}}}if !ok{sched::set_win_last_error(87);}ok as u32}},3=>p.pid as u32,4=>sched::win_last_error(),5=>{let e=arg(0)?;sched::set_win_last_error(e);0},6=>module_handle(&p,arg(0)?,false),7=>{let ms=arg(0)?;if ms==0{sched::yield_now();}else{sched::sleep_ms(ms as u64);}0},8=>sched::current_tid() as u32,9=>DATA+0x800,
10=>virtual_alloc32(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?),
11=>virtual_free32(&p,arg(0)?,arg(1)?,arg(2)?),
12=>1,
13=>{if arg(0)?!=1||arg(1)?&!8!=0{sched::set_win_last_error(87);0}else{allocate(&p,arg(2)?.max(1),PROT_R|PROT_W,true)}},
14=>{if arg(0)?!=1||arg(1)?!=0{sched::set_win_last_error(87);0}else{release(&p,arg(2)?,true) as u32}},
15=>{if arg(0)?!=1||arg(1)?!=0{u32::MAX}else{let a=arg(2)?;p.windows32.lock().as_ref().and_then(|s|s.allocations.get(&a)).filter(|n|**n&1!=0).map(|n|n&!1).unwrap_or(u32::MAX)}},
16=>u32::MAX,17=>u32::MAX-1,
18=>{let mut guard=p.windows32.lock();let st=guard.as_mut().ok_or(-3)?;let i=st.tls.iter().position(|v|!*v).unwrap_or(st.tls.len());if i>=1088||!clear_tls_slot(&p,st,i)||!publish_tls_bitmap(&p,st,i,true){sched::set_win_last_error(8);u32::MAX}else{if i==st.tls.len(){st.tls.push(true)}else{st.tls[i]=true}i as u32}},
19=>{let i=arg(0)? as usize;let mut guard=p.windows32.lock();let st=guard.as_mut().ok_or(-3)?;if st.tls.get(i)==Some(&true)&&clear_tls_slot(&p,st,i)&&publish_tls_bitmap(&p,st,i,false){st.tls[i]=false;1}else{sched::set_win_last_error(87);0}},
20=>{let i=arg(0)? as usize;let guard=p.windows32.lock();let st=guard.as_ref().ok_or(-3)?;let mut bytes=[0;4];if st.tls.get(i)==Some(&true)&&p.space.lock().copy_in(tls_address(teb,i),&mut bytes){sched::set_win_last_error(0);u32::from_le_bytes(bytes)}else{sched::set_win_last_error(87);0}},
21=>{let i=arg(0)? as usize;let v=arg(1)?;let guard=p.windows32.lock();let st=guard.as_ref().ok_or(-3)?;if st.tls.get(i)==Some(&true)&&p.space.lock().copy_out(tls_address(teb,i),&v.to_le_bytes()){1}else{sched::set_win_last_error(87);0}},
22=>{let h=arg(0)?;let flags=arg(1)?;let a=arg(2)?;if h!=1||flags!=0{0}else if a==0{1}else{p.windows32.lock().as_ref().and_then(|s|s.allocations.get(&a)).is_some_and(|n|n&1!=0) as u32}},
23=>{if arg(0)?==u32::MAX{p.pid as u32}else{sched::set_win_last_error(6);0}},
24=>virtual_protect32(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?),
25=>module_handle(&p,arg(0)?,true),26=>{let a=arg(0)?;let n=arg(1)?;let entry=arg(2)?;let param=arg(3)?;let flags=arg(4)?;let out=arg(5)?;if a!=0||flags!=0||n>0x100000{sched::set_win_last_error(87);0}else{match create_worker(&p,entry,param,out){Ok(t)=>t,Err(_)=>{sched::set_win_last_error(8);0}}}},27=>{let code=arg(0)?;let tid=sched::current_tid();let mut g=p.windows32.lock();let st=g.as_mut().ok_or(BAD)?;if st.exiting.contains(&tid){drop(g);sched::exit_current(code as i64)}let target=if teb==TEB as u64{STUB+832}else if st.workers.get(&tid).is_some_and(|&(base,_)|base as u64==teb){STUB+0xc000}else{return Err(BAD)};st.exiting.push(tid);f.rip=target as u64;code},
0x1004=>{let tid=sched::current_tid();let mut g=p.windows32.lock();let st=g.as_mut().ok_or(BAD)?;let expected=if teb==TEB as u64{STUB+832+13}else if st.workers.get(&tid).is_some_and(|&(base,_)|base as u64==teb){STUB+0xc000+13}else{return Err(BAD)};if f.rip!=expected as u64{return Err(BAD)}if !st.exiting.contains(&tid){st.exiting.push(tid);}let mut sp=p.space.lock();let mut cb=0;let mut value=0;let mut i=(f.rbx as usize).clamp(1,128);while i<128{let slot=i;i+=1;if !st.fls[slot]||st.fls_callbacks[slot]==0{continue}let addr=fls_address(teb,slot);let mut b=[0;4];if !sp.copy_in(addr,&mut b){return Err(-14)}let v=u32::from_le_bytes(b);if v==0{continue}if !sp.copy_out(addr,&[0;4]){return Err(-14)}let candidate=st.fls_callbacks[slot];if sp.vmas.values().any(|v|v.start<=candidate as u64&&(candidate as u64)<v.end&&v.prot&PROT_X!=0){cb=candidate;value=v;break}}f.rbx=i as u64;f.rdx=value as u64;cb},
0x1000=>sched::exit_current(arg(0)? as i64),
0x1002=>{let tid=sched::current_tid();loop{let acquired={let mut g=p.windows32.lock();let st=g.as_mut().ok_or(BAD)?;match st.loader_owner{None=>{st.loader_owner=Some(tid);st.loader_depth=1;true},Some(t) if t==tid=>{st.loader_depth=st.loader_depth.checked_add(1).ok_or(BAD)?;true},_=>false}};if acquired{break 1}sched::sleep_ms(1);}},
0x1003=>{let mut g=p.windows32.lock();let st=g.as_mut().ok_or(BAD)?;if st.loader_owner!=Some(sched::current_tid())||st.loader_depth==0{return Err(BAD)}st.loader_depth-=1;if st.loader_depth==0{st.loader_owner=None;}1},
0x1001=>{let m=arg(0)?;(!p.windows32.lock().as_ref().ok_or(BAD)?.disabled.contains(&m)) as u32},
28=>{
 let h=arg(0)?;
 let ms=arg(1)?;
 let tid=sched::current_tid();
 let start=crate::time::uptime_ms();
 loop{
  enum WaitRes{Ready,Abandoned,Pending,Invalid,RecursionOverflow}
  let res={
   let mut g=p.windows32.lock();
   let st=g.as_mut().ok_or(BAD)?;
   if let Some((_,status))=st.handles.get(&h).copied(){
    if status.is_some(){WaitRes::Ready}else{WaitRes::Pending}
   }else if let Some((manual,signaled))=st.events.get_mut(&h){
    if *signaled{if !*manual{*signaled=false;}WaitRes::Ready}else{WaitRes::Pending}
   }else if let Some(mutex)=st.mutexes.get_mut(&h){
    match mutex.try_acquire(tid){
     crate::win_critical::MutexAcquireResult::Acquired=>WaitRes::Ready,
     crate::win_critical::MutexAcquireResult::Abandoned=>WaitRes::Abandoned,
     crate::win_critical::MutexAcquireResult::Busy=>WaitRes::Pending,
     crate::win_critical::MutexAcquireResult::Invalid=>WaitRes::RecursionOverflow,
    }
   }else if let Some((count,_))=st.semaphores.get_mut(&h){
    if *count>0{*count-=1;WaitRes::Ready}else{WaitRes::Pending}
   }else if let Some(timer)=st.waitable_timers.get_mut(&h){
    let now=crate::time::uptime_ms();
    if let Some(due)=timer.due_ms{if now>=due{timer.signaled=true;timer.due_ms=if timer.period_ms>0{Some(now.saturating_add(timer.period_ms as u64))}else{None};}}
    if timer.signaled{if !timer.manual_reset{timer.signaled=false;}WaitRes::Ready}else{WaitRes::Pending}
   }else{WaitRes::Invalid}
  };
  match res{
   WaitRes::Invalid=>{sched::set_win_last_error(6);break u32::MAX}
   WaitRes::RecursionOverflow=>{sched::set_win_last_error(87);break u32::MAX}
   WaitRes::Ready=>break 0,
   WaitRes::Abandoned=>break 0x80,
   WaitRes::Pending=>{
    if ms!=u32::MAX&&crate::time::uptime_ms().saturating_sub(start)>=ms as u64{break 258}
    sched::sleep_ms(1);
   }
  }
 }
},
29=>{let h=arg(0)?;let out=arg(1)?;let status=p.windows32.lock().as_ref().ok_or(BAD)?.handles.get(&h).copied();match status{Some((_,v))=>{if p.space.lock().copy_out(out as u64,&v.unwrap_or(259).to_le_bytes()){1}else{sched::set_win_last_error(998);0}},None=>{sched::set_win_last_error(6);0}}},
30=>{let h=arg(0)?;if close_handle_inner(&p,h)?{1}else{sched::set_win_last_error(6);0}},
31=>{let h=arg(0)?;if let Some(&(tid,_))=p.windows32.lock().as_ref().ok_or(BAD)?.handles.get(&h){tid}else{sched::set_win_last_error(6);0}},
32=>{let cb=arg(0)?;let mut g=p.windows32.lock();let st=g.as_mut().ok_or(BAD)?;if cb!=0&&!p.space.lock().vmas.values().any(|v|v.start<=cb as u64&&(cb as u64)<v.end&&v.prot&PROT_X!=0){sched::set_win_last_error(87);u32::MAX}else if let Some(i)=(1..128).find(|&i|!st.fls[i]&&!st.fls_busy[i]){if clear_fls(&p,st,i)&&publish_fls_bitmap(&p,st,i,true,cb){st.fls[i]=true;st.fls_high=st.fls_high.max(i as u32);st.fls_callbacks[i]=cb;i as u32}else{sched::set_win_last_error(998);u32::MAX}}else{sched::set_win_last_error(8);u32::MAX}},
33=>{let i=arg(0)? as usize;let tid=sched::current_tid();let mut g=p.windows32.lock();let st=g.as_mut().ok_or(BAD)?;
 if st.fls.get(i)!=Some(&true)||st.fls_busy[i]||st.fls_release.contains_key(&tid){sched::set_win_last_error(87);0}else{
 let cb=st.fls_callbacks[i];let mut values=Vec::new();values.try_reserve_exact(65).map_err(|_|OOM)?;
 if cb!=0{let mut sp=p.space.lock();if !sp.vmas.values().any(|v|v.start<=cb as u64&&(cb as u64)<v.end&&v.prot&PROT_X!=0){return Err(BAD)}
 for base in st.initial_tid.iter().map(|_|TEB).chain(st.workers.values().map(|&(base,_)|base)){let mut bytes=[0;4];if !sp.copy_in(fls_address(base as u64,i),&mut bytes){return Err(-14)}let value=u32::from_le_bytes(bytes);if value!=0{values.push(value)}}}
 if clear_fls(&p,st,i)&&publish_fls_bitmap(&p,st,i,false,0){st.fls[i]=false;st.fls_callbacks[i]=0;if !values.is_empty(){st.fls_busy[i]=true;st.fls_release.insert(tid,(i,cb,values));f.rip=(STUB+896) as u64;}1}else{sched::set_win_last_error(998);0}}},
0x1005=>{if f.rip!=(STUB+903) as u64{return Err(BAD)}let tid=sched::current_tid();let mut g=p.windows32.lock();let st=g.as_mut().ok_or(BAD)?;let (i,cb,values)=st.fls_release.get_mut(&tid).ok_or(BAD)?;if let Some(value)=values.pop(){let cb=*cb;if !p.space.lock().vmas.values().any(|v|v.start<=cb as u64&&(cb as u64)<v.end&&v.prot&PROT_X!=0){return Err(BAD)}f.rdx=value as u64;cb}else{let i=*i;st.fls_release.remove(&tid);st.fls_busy[i]=false;0}},
34=>{let i=arg(0)? as usize;let g=p.windows32.lock();let st=g.as_ref().ok_or(BAD)?;let mut b=[0;4];if st.fls.get(i)==Some(&true)&&p.space.lock().copy_in(fls_address(teb,i),&mut b){sched::set_win_last_error(0);u32::from_le_bytes(b)}else{sched::set_win_last_error(87);0}},
35=>{let i=arg(0)? as usize;let v=arg(1)?;let g=p.windows32.lock();let st=g.as_ref().ok_or(BAD)?;if st.fls.get(i)==Some(&true)&&p.space.lock().copy_out(fls_address(teb,i),&v.to_le_bytes()){1}else{sched::set_win_last_error(87);0}},36=>{let m=arg(0)?;let mut g=p.windows32.lock();let st=g.as_mut().ok_or(BAD)?;if !st.modules.iter().any(|x|x.base==m)||st.static_modules.contains(&m){sched::set_win_last_error(87);0}else{if !st.disabled.contains(&m){st.disabled.push(m);}1}},37=>DATA+0x1000,
38=>{let low=arg(0)?;let high=arg(1)?;let top=if teb==TEB as u64{STACK}else{let g=p.windows32.lock();let st=g.as_ref().ok_or(BAD)?;let &(base,top)=st.workers.get(&sched::current_tid()).ok_or(BAD)?;if base as u64!=teb{return Err(BAD)}top};let mut sp=p.space.lock();if low==0||high==0||!sp.copy_out(low as u64,&(top-0x100000).to_le_bytes())||!sp.copy_out(high as u64,&top.to_le_bytes()){sched::set_win_last_error(998);}0},39=>{let src=arg(0)?;let h=arg(1)?;let dst=arg(2)?;let out=arg(3)?;let access=arg(4)?;let inherit=arg(5)?;let options=arg(6)?;let mut g=p.windows32.lock();let st=g.as_mut().ok_or(BAD)?;if src!=u32::MAX||dst!=u32::MAX||access!=0||inherit!=0||options!=2||st.handles.len()>=1024{sched::set_win_last_error(87);0}else if let Some(record)=st.handles.get(&h).copied(){let new=st.next_handle;st.next_handle=st.next_handle.checked_add(1).ok_or(OOM)?;if p.space.lock().copy_out(out as u64,&new.to_le_bytes()){st.handles.insert(new,record);1}else{sched::set_win_last_error(998);0}}else{sched::set_win_last_error(6);0}},40=>DATA+0x7ff0,41=>{if arg(0)?==DATA+0x7ff0{1}else{sched::set_win_last_error(87);0}},42=>{let out=arg(0)?;let mut info=[0u8;68];put(&mut info,0,68)?;let mut params=[0u8;0x90];if !p.space.lock().copy_in(PARAM as u64,&mut params){return Err(-14)}for (dst,src) in [(8,0x7c),(12,0x74),(16,0x4c),(20,0x50),(24,0x54),(28,0x58),(32,0x5c),(36,0x60),(40,0x64),(44,0x68),(56,0x18),(60,0x1c),(64,0x20)]{put(&mut info,dst,w(&params,src)?)?;}if !p.space.lock().copy_out(out as u64,&info){sched::set_win_last_error(998);}0},43=>get_current_directory(&p,arg(0)?,arg(1)?,true),44=>activation_current(&p,arg(0)?),45=>activation_push(&p,teb,arg(0)?,arg(1)?),46=>{let flags=arg(0)?;let cookie=arg(1)?;if flags&!1!=0{sched::set_win_last_error(87);0}else{activation_pop(&p,teb,cookie,flags==1)}},47=>context_create(&p,arg(0)?),48=>{let handle=arg(0)?;let mut g=p.windows32.lock();if !context_addref(g.as_mut().ok_or(BAD)?,handle){sched::set_win_last_error(6);}0},52=>{let mut b=[0;4];if !p.space.lock().copy_in(teb+0xbf4,&mut b){return Err(-14)}u32::from_le_bytes(b)},53=>{sched::set_win_last_error(arg(0)?);0},54=>NT_MAJOR|(NT_MINOR<<8)|(NT_BUILD<<16),55|56=>version_info(&p,arg(0)?,id==55),49=>{let handle=arg(0)?;let mut g=p.windows32.lock();context_release(g.as_mut().ok_or(BAD)?,handle);0},
57=>is_wow64_process(&p,arg(0)?,arg(1)?),
58|59=>system_info(&p,arg(0)?,id==59),
60|61=>module_handle_ex(&p,arg(0)?,arg(1)?,arg(2)?,id==61),
62|63=>get_file_attributes(&p,arg(0)?,id==63),
64|65=>get_file_attributes_ex(&p,arg(0)?,arg(1)?,arg(2)?,id==65),
66|67=>disk_free_space_ex(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?,id==67),
68|69=>drive_type(&p,arg(0)?,id==69),
70=>flush_file_buffers(&p,arg(0)?),
71=>set_file_pointer_ex(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?,arg(4)?),
72=>{let ms=crate::time::uptime_ms();f.rdx=(ms>>32) as u64;ms as u32},
73=>{let out=arg(0)?;if out==0{sched::set_win_last_error(87);0}else if p.space.lock().copy_out(out as u64,&crate::time::uptime_ns().to_le_bytes()){1}else{sched::set_win_last_error(87);0}},
74=>{let out=arg(0)?;if out==0{sched::set_win_last_error(87);0}else if p.space.lock().copy_out(out as u64,&1_000_000_000u64.to_le_bytes()){1}else{sched::set_win_last_error(87);0}},
75|76=>get_env_var(&p,arg(0)?,arg(1)?,arg(2)?,id==76),
77|78=>get_temp_path(&p,arg(0)?,arg(1)?,id==78),
79|80=>create_directory(&p,arg(0)?,id==80),
81|82=>delete_file(&p,arg(0)?,id==82),
83|84=>move_file(&p,arg(0)?,arg(1)?,id==84),
85=>init_critical_section(&p,arg(0)?),
86=>enter_critical_section(&p,arg(0)?),
87=>leave_critical_section(&p,arg(0)?),
88=>delete_critical_section(&p,arg(0)?),
 347=>reg_enum_key_w(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?),
 348=>reg_enum_value_w(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?,arg(4)?,arg(5)?,arg(6)?,arg(7)?),
 338=>try_enter_critical_section(&p,arg(0)?),
 339=>try_acquire_srw_lock_exclusive(&p,arg(0)?),
89|90=>create_event(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?),
91|92=>set_event(&p,arg(0)?,id==91),
93|94=>reg_open_key_ex(&p,arg(0)?,arg(1)?,arg(4)?,id==94),
95|96=>reg_query_value_ex(&p,arg(0)?,arg(1)?,arg(3)?,arg(4)?,arg(5)?,id==96),
97|98=>reg_set_value_ex(&p,arg(0)?,arg(1)?,arg(3)?,arg(4)?,arg(5)?,id==98),
99=>reg_close_key(&p,arg(0)?),
100|101=>load_library(&p,arg(0)?,id==101),
102=>get_proc_address(&p,arg(0)?,arg(1)?),
103=>free_library(&p,arg(0)?),
104|105=>get_module_file_name(&p,arg(0)?,arg(1)?,arg(2)?,id==105),
106=>get_current_directory(&p,arg(0)?,arg(1)?,false),
107|108=>set_current_directory(&p,arg(0)?,id==108),
109|110=>create_mutex(&p,arg(0)?,arg(1)?,arg(2)?),
111=>release_mutex(&p,arg(0)?),
112|113=>create_semaphore(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?),
114=>release_semaphore(&p,arg(0)?,arg(1)?,arg(2)?),
115=>interlocked_add(&p,arg(0)?,1),
116=>interlocked_add(&p,arg(0)?,-1),
117=>interlocked_exchange(&p,arg(0)?,arg(1)? as i32),
118|119=>gui_message_box(&p,arg(1)?,arg(2)?,arg(3)?,id==119),
120|121=>gui_register_class_ex(&p,arg(0)?,id==121),
122|123=>return gui_create_window_ex(&p,f,teb,arg(0)?,arg(1)?,arg(2)?,arg(3)?,[arg(4)?,arg(5)?,arg(6)?,arg(7)?],arg(8)?,arg(9)?,arg(11)?,id==123),
124=>gui_show_window(&p,arg(0)?,arg(1)?),
125=>return gui_update_window(&p,f,teb,arg(0)?),
126=>return gui_destroy_window(&p,f,teb,arg(0)?),
127|128=>return gui_def_window_proc(&p,f,teb,arg(0)?,arg(1)?,arg(2)?,arg(3)?,id==128),
129..=132=>gui_get_peek_message(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?,if id>=131{Some(arg(4)?)}else{None}),
133=>gui_translate_message(&p,arg(0)?),
134|135=>return gui_dispatch_message(&p,f,teb,arg(0)?,id==135),
136=>{if let Some(st)=p.windows32.lock().as_mut(){st.gui.post_quit(arg(0)? as i32);}0},
137=>gui_begin_paint(&p,arg(0)?,arg(1)?),
138=>gui_end_paint(&p,arg(0)?,arg(1)?),
139=>gui_get_dc(&p,arg(0)?),
140=>gui_release_dc(&p,arg(0)?,arg(1)?),
141=>gui_fill_rect(&p,arg(0)?,arg(1)?,arg(2)?),
142|143=>gui_text_out(&p,arg(0)?,arg(1)? as i32,arg(2)? as i32,arg(3)?,arg(4)? as i32,id==143),
144=>gui_get_system_metrics(arg(0)?),
145=>allocate(&p,arg(0)?.max(1),PROT_R|PROT_W,true),
146=>{let a=arg(0)?;if a!=0{release(&p,a,true);}0},
147=>match arg(0)?.checked_mul(arg(1)?){Some(n)=>allocate(&p,n.max(1),PROT_R|PROT_W,true),None=>{sched::set_win_last_error(8);0}},
148=>crt_realloc(&p,arg(0)?,arg(1)?),
149=>crt_memcpy(&p,arg(0)?,arg(1)?,arg(2)?),
150=>crt_memset(&p,arg(0)?,arg(1)? as u8,arg(2)?),
151=>crt_strlen(&p,arg(0)?),
152=>crt_strcmp(&p,arg(0)?,arg(1)?),
153=>crt_puts(&p,arg(0)?),
154=>{let code=arg(0)? as i32 as i64;crate::syscall::kill_siblings_and_exit(p,code)},
155=>wsa_startup(&p,arg(0)?,arg(1)?),
156=>wsa_cleanup(&p),
157=>sched::win_last_error(),
158=>wsa_socket(&p,arg(0)? as i32,arg(1)? as i32,arg(2)? as i32),
159=>wsa_closesocket(&p,arg(0)?),
160=>wsa_connect(&p,arg(0)?,arg(1)?,arg(2)? as i32),
161=>wsa_send(&p,arg(0)?,arg(1)?,arg(2)? as i32,arg(3)? as i32),
162=>wsa_recv(&p,arg(0)?,arg(1)?,arg(2)? as i32,arg(3)? as i32),
163=>crate::time::uptime_ms() as u32,
164=>winmm_wave_out_open(&p,arg(0)?,arg(1)?,arg(2)?,arg(5)?),
165=>winmm_wave_out_write(&p,arg(0)?,arg(1)?,arg(2)?),
166=>winmm_wave_out_close(&p,arg(0)?),
167|168=>sh_get_folder_path(&p,arg(1)?,arg(4)?,id==168),
169|170=>shell_execute(&p,arg(1)?,arg(2)?,id==170),
171|172=>get_user_name(&p,arg(0)?,arg(1)?,id==172),
173|174=>reg_create_key_ex(&p,arg(0)?,arg(1)?,arg(7)?,arg(8)?,id==174),
175|176=>reg_delete_key(&p,arg(0)?,arg(1)?,id==176),
177|178=>reg_delete_value(&p,arg(0)?,arg(1)?,id==178),
179..=182=>comdlg_file_dialog(&p,arg(0)?),
183|184=>com_initialize(&p,arg(0)?,if id==183{2}else{arg(1)?}),
185=>{com_uninitialize(&p);0},
186=>allocate(&p,arg(0)?.max(1),PROT_R|PROT_W,true),
187=>{let a=arg(0)?;if a!=0{release(&p,a,true);}0},
188=>com_create_guid(&p,arg(0)?),
189=>bcrypt_gen_random(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?),
190=>wgl_create_context(&p,arg(0)?),
191=>wgl_make_current(&p,arg(0)?,arg(1)?),
192=>wgl_delete_context(&p,arg(0)?),
193=>gl_get_string(&p,arg(0)?),
194=>gl_get_error(&p),
195=>wow64_disable_fs_redirection(&p,arg(0)?),
196=>wow64_revert_fs_redirection(&p,arg(0)?),
197|198=>get_system_wow64_directory(&p,arg(0)?,arg(1)?,id==198),
199=>gui_get_rect(&p,arg(0)?,arg(1)?,false),
200=>gui_get_rect(&p,arg(0)?,arg(1)?,true),
201=>gui_invalidate_rect(&p,arg(0)?,arg(1)?,arg(2)?),
202|203=>gui_draw_text(&p,arg(0)?,arg(1)?,arg(2)? as i32,arg(3)?,arg(4)?,id==203),
204=>gui_get_dlg_item(&p,arg(0)?,arg(1)?),
205=>gui_set_dlg_item_text(&p,arg(0)?,arg(1)?,arg(2)?,false),
206=>gui_end_dialog(&p,arg(0)?,arg(1)?),
208=>nt_query_system_information(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?),
209=>nt_query_information_process(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?,arg(4)?),
210=>nt_close(&p,arg(0)?),
211=>nt_allocate_virtual_memory(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?,arg(4)?,arg(5)?),
212=>nt_free_virtual_memory(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?),
213=>create_pipe(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?),
214=>peek_named_pipe(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?,arg(4)?,arg(5)?),
215=>init_srw_lock(&p,arg(0)?),
216=>acquire_srw_lock_exclusive(&p,arg(0)?),
217=>release_srw_lock_exclusive(&p,arg(0)?),
 340=>try_acquire_srw_lock_shared(&p,arg(0)?),
 341=>acquire_srw_lock_shared(&p,arg(0)?),
 342=>release_srw_lock_shared(&p,arg(0)?),
 343=>sleep_condition_variable_cs(&p,arg(0)?,arg(1)?,arg(2)?),
 344=>wake_condition_variable(&p,arg(0)?),
 345=>wake_all_condition_variable(&p,arg(0)?),
 346=>sleep_condition_variable_srw(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?),
218=>open_process_token(&p,arg(0)?,arg(1)?,arg(2)?),
219=>get_token_information(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?,arg(4)?),
220=>allocate_and_initialize_sid(&p,arg(0)?,arg(1)?,[arg(2)?,arg(3)?,arg(4)?,arg(5)?,arg(6)?,arg(7)?,arg(8)?,arg(9)?],arg(10)?),
221=>free_sid(&p,arg(0)?),
222=>check_token_membership(&p,arg(0)?,arg(1)?,arg(2)?),
223=>create_waitable_timer(&p,arg(0)?,arg(1)?,arg(2)?),
224=>set_waitable_timer(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?,arg(4)?,arg(5)?),
225=>cancel_waitable_timer(&p,arg(0)?),
226=>create_io_completion_port(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?),
227=>post_queued_completion_status(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?),
228=>get_queued_completion_status(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?,arg(4)?),
229|230=>path_file_exists(&p,arg(0)?,id==230),
231|232=>path_combine(&p,arg(0)?,arg(1)?,arg(2)?,id==232),
233=>sh_get_known_folder_path(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?),
234=>get_process_memory_info(&p,arg(0)?,arg(1)?,arg(2)?),
235=>enum_processes(&p,arg(0)?,arg(1)?,arg(2)?),
236|237=>get_module_file_name_ex(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?,id==237),
238=>get_adapters_addresses(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?,arg(4)?),
239=>get_adapters_info(&p,arg(0)?,arg(1)?),
240|241=>get_user_profile_directory(&p,arg(0)?,arg(1)?,arg(2)?,id==241),
242|243=>get_file_version_info_size(&p,arg(0)?,arg(1)?,id==243),
244|245=>get_file_version_info(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?,id==245),
246|247=>ver_query_value(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?,id==247),
248=>dwm_is_composition_enabled(&p,arg(0)?),
249=>dwm_get_window_attribute(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?),
250=>dwm_set_window_attribute(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?),
251=>0,
252|253=>0,
254=>uxtheme_open_theme_data(&p,arg(0)?,arg(1)?),
255=>uxtheme_close_theme_data(arg(0)?),
256=>uxtheme_set_window_theme(&p,arg(0)?,arg(1)?,arg(2)?),
257|258=>get_user_name_ex(&p,arg(0)?,arg(1)?,arg(2)?,id==258),
259=>dbghelp_sym_initialize(&p,arg(0)?,arg(1)?,arg(2)?),
260=>dbghelp_sym_cleanup(&p,arg(0)?),
261=>dbghelp_sym_set_options(&p,arg(0)?),
262=>dbghelp_sym_get_options(&p),
263=>set_unhandled_exception_filter(&p,arg(0)?),
264=>add_vectored_exception_handler(&p,arg(0)?,arg(1)?),
265=>remove_vectored_exception_handler(&p,arg(0)?),
266=>gui_move_window(&p,arg(0)?,arg(1)? as i32,arg(2)? as i32,arg(3)? as i32,arg(4)? as i32,arg(5)?),
267=>gui_set_window_pos(&p,arg(0)?,arg(1)?,arg(2)? as i32,arg(3)? as i32,arg(4)? as i32,arg(5)? as i32,arg(6)?),
268|269=>gui_post_message(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?),
270|271=>return gui_send_message(&p,f,teb,arg(0)?,arg(1)?,arg(2)?,arg(3)?,id==271),
272=>gdi_create_compatible_dc(&p,arg(0)?),
273=>gdi_create_compatible_bitmap(&p,arg(0)?,arg(1)? as i32,arg(2)? as i32),
274=>gdi_select_object(&p,arg(0)?,arg(1)?),
275=>gdi_bit_blt(&p,arg(0)?,arg(1)? as i32,arg(2)? as i32,arg(3)? as i32,arg(4)? as i32,arg(5)?,arg(6)? as i32,arg(7)? as i32,arg(8)?),
276=>gdi_delete_dc(&p,arg(0)?),
277=>gdi_delete_object(&p,arg(0)?),
278=>gdi_create_solid_brush(&p,arg(0)?),
279=>gdi_set_text_color(&p,arg(0)?,arg(1)?),
280=>gdi_set_bk_mode(&p,arg(0)?,arg(1)? as i32),
281=>gdi_alpha_blend(&p,arg(0)?,arg(1)? as i32,arg(2)? as i32,arg(3)? as i32,arg(4)? as i32,arg(5)?,arg(6)? as i32,arg(7)? as i32,arg(8)? as i32,arg(9)? as i32,arg(10)?),
282=>gdi_transparent_blt(&p,arg(0)?,arg(1)? as i32,arg(2)? as i32,arg(3)? as i32,arg(4)? as i32,arg(5)?,arg(6)? as i32,arg(7)? as i32,arg(8)? as i32,arg(9)? as i32,arg(10)?),
283=>gdi_gradient_fill(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?,arg(4)?,arg(5)?),
284=>call_nt_power_information(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?,arg(4)?),
285=>inet_open(&p,arg(0)?,true),
286|289=>inet_close_handle(&p,arg(0)?),
287|288=>inet_open(&p,arg(0)?,id==288),
290=>setup_di_get_class_devs(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?),
291=>setup_di_destroy_device_info_list(&p,arg(0)?),
292=>{let a=arg(0)?;if a!=0{release(&p,a,true);}0},
293=>{let code=arg(0)?;crate::syscall::kill_siblings_and_exit(p,code as i64)},
294=>nt_delay_execution(&p,arg(0)?,arg(1)?),
295=>nt_query_performance_counter(&p,arg(0)?,arg(1)?),
296=>nt_yield_execution(),
297=>comctl32_init_common_controls(),
298=>comctl32_init_common_controls_ex(&p,arg(0)?),
299=>oleaut32_sys_alloc_string(&p,arg(0)?),
300=>oleaut32_sys_free_string(&p,arg(0)?),
301=>oleaut32_sys_string_len(&p,arg(0)?),
302=>oleaut32_variant_init(&p,arg(0)?),
303=>oleaut32_variant_clear(&p,arg(0)?),
304=>shell_drag_accept_files(&p,arg(0)?,arg(1)?),
305|306=>dxgi_create_factory(&p,arg(0)?,arg(1)?),
307=>d3d11_create_device(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?,arg(4)?,arg(5)?,arg(6)?,arg(7)?,arg(8)?,arg(9)?),
308=>load_string_w(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)? as i32),
309=>system_parameters_info_w(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?),
310=>char_lower_w(&p,arg(0)?),
311=>oem_to_char_a(&p,arg(0)?,arg(1)?),
312=>set_user_object_information_w(&p,arg(0)?,arg(1)? as i32,arg(2)?,arg(3)?),
313=>set_thread_locale(arg(0)?),
314=>get_windows_directory_a(&p,arg(0)?,arg(1)?),
315=>get_locale_info_a(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)? as i32),
316=>lc_map_string_w(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)? as i32,arg(4)?,arg(5)? as i32),
317=>lookup_account_sid_a(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?,arg(4)?,arg(5)?,arg(6)?),
318=>cabinet_fdi_create(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?,arg(4)?,arg(5)?,arg(6)?,arg(7)?,arg(8)?),
319=>cabinet_fdi_copy(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?,arg(4)?,arg(5)?,arg(6)?),
320=>cabinet_fdi_is_cabinet(&p,arg(0)?,arg(1)?,arg(2)?),
321=>cabinet_fdi_destroy(arg(0)?),
322=>gui_set_layered_attrs(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?),
323=>gui_get_layered_attrs(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?),
324=>gui_set_focus(&p,arg(0)?),
325=>gui_get_focus(&p),
326=>gui_enable_window(&p,arg(0)?,arg(1)?),
327=>gui_is_window(&p,arg(0)?),
328=>gui_is_window_visible(&p,arg(0)?),
329=>gui_is_window_enabled(&p,arg(0)?),
330=>gui_get_parent(&p,arg(0)?),
331|332=>gui_set_window_text(&p,arg(0)?,arg(1)?,id==332),
335|336=>{
 let result=if let Some(raw)=read_cstr(&p,arg(0)?,id==336){
  let path=win_path(&p,&raw);
  crate::windows::open_path(&p,&path,arg(1)?&0x40000000!=0,arg(4)? as u64)?
 }else{Err(87)};
 match result{Ok(fd)=>fd as u32,Err(e)=>{sched::set_win_last_error(e);u32::MAX}}
},
337=>file_io32(&p,arg(0)?,arg(1)?,arg(2)?,arg(3)?,arg(4)?,false)?,
333|334=>gui_get_window_text(&p,arg(0)?,arg(1)?,arg(2)? as i32,id==334),
_=>return Err(-38)};
 if matches!(id,124|138|140|266|267|322|331|332) {present32(&p);}
 if !p.space.lock().copy_out(teb+0x34,&sched::win_last_error().to_le_bytes()){return Err(-14)}Ok(val as u64)}

// OSVERSIONINFO(A/W) and OSVERSIONINFOEX(A/W), sharing the PEB target.
fn version_info(p:&process::Process,out:u32,wide:bool)->u32 {
 let mut sp=p.space.lock();let mut size=[0u8;4];
 if out==0||!sp.copy_in(out as u64,&mut size){sched::set_win_last_error(998);return 0}
 let n=u32::from_le_bytes(size) as usize;let base=if wide{276}else{148};
 if n!=base&&n!=base+8{sched::set_win_last_error(87);return 0}
 let mut buf=[0u8;284];
 for (i,v) in [n as u32,NT_MAJOR,NT_MINOR,NT_BUILD,NT_PLATFORM].iter().enumerate(){buf[i*4..i*4+4].copy_from_slice(&v.to_le_bytes());}
 if wide{for (i,c) in NT_CSD.encode_utf16().enumerate(){buf[20+i*2..22+i*2].copy_from_slice(&c.to_le_bytes());}}else{buf[20..20+NT_CSD.len()].copy_from_slice(NT_CSD.as_bytes());}
 if n==base+8{buf[base..base+2].copy_from_slice(&NT_SP.to_le_bytes());buf[base+6]=1;}
 if !sp.copy_out(out as u64,&buf[..n]){sched::set_win_last_error(998);return 0}1
}
// Dedicated low-address allocation arena. Never unmap image, stack or another allocation.
fn nt_region_span(base:u32,size:u32)->Option<(u32,u32)> {
 let aligned_base=base&!4095;
 let offset=base&4095;
 let size=size.checked_add(offset)?.checked_add(4095)?&!4095;
 if size==0||size>64*1024*1024{return None;}
 Some((aligned_base,size))
}

fn nt_decommit_span(base:u32,size:u32)->Option<(u32,u32)> {
 let (start,_) = nt_region_span(base,size)?;
 Some((start,size.checked_add(base&4095)?.checked_add(4095)?&!4095))
}

fn allocate(p:&process::Process,size:u32,prot:u8,heap:bool)->u32 {
 let Some(len)=size.checked_add(4095).map(|n|n&!4095) else {sched::set_win_last_error(8);return 0};
 if len==0||len>64*1024*1024 {sched::set_win_last_error(8);return 0}
 let mut state=p.windows32.lock();let Some(st)=state.as_mut() else{return 0};
 if st.allocations.len()>=1024 {sched::set_win_last_error(8);return 0}
 let mut space=p.space.lock();let mut addr=0x20000000u32;
 while addr<=0x60000000-len {
  if space.add_vma(addr as u64,len as u64,prot).is_ok(){st.allocations.insert(addr,len|heap as u32);if !heap{st.protections.insert(addr,(len,if prot==PROT_R{2}else{4}));}return addr}
  addr+=0x10000;
 }
 sched::set_win_last_error(8);0
}

fn vm_protection(protect:u32)->Option<u8>{
 match protect{1=>Some(0),2=>Some(PROT_R),4=>Some(PROT_R|PROT_W),0x10=>Some(PROT_X),
  0x20=>Some(PROT_R|PROT_X),0x40=>Some(PROT_R|PROT_W|PROT_X),_=>None}
}
fn vm_protection_win32(prot:u8)->u32{
 if prot&PROT_W!=0 {if prot&PROT_X!=0{0x40}else{4}}
 else if prot&PROT_X!=0 {if prot&PROT_R!=0{0x20}else{0x10}}
 else if prot&PROT_R!=0 {2}else{1}
}
fn vm_last_error(error:i64)->u32{
 match error{crate::syscall::ENOMEM=>8,crate::syscall::EEXIST=>487,_=>87}
}
fn virtual_alloc32(p:&process::Process,base:u32,size:u32,kind:u32,protect:u32)->u32{
 if size==0||kind==0||kind&!0x3000!=0 {sched::set_win_last_error(87);return 0}
 let Some(prot)=vm_protection(protect) else{sched::set_win_last_error(87);return 0};
 let reserve=kind&0x2000!=0;
 if base==0&&!reserve {sched::set_win_last_error(487);return 0}
 let reserve_only=reserve&&kind&0x1000==0;
 let span=if base==0 {
  size.checked_add(4095).map(|n|n&!4095).map(|len|(0,len))
 }else{
  hkos_kernel::win_vm::virtual_alloc_span(base as u64,size as u64,kind)
      .and_then(|(start,len)|Some((u32::try_from(start).ok()?,u32::try_from(len).ok()?)))
 };
 let Some((start,len))=span.filter(|(_,len)|*len!=0&&*len<=64*1024*1024) else{
  sched::set_win_last_error(87);return 0
 };
 let end=match start.checked_add(len){Some(end)=>end,None=>{sched::set_win_last_error(87);return 0}};
 let mut state=p.windows32.lock();
 let Some(st)=state.as_mut() else{return 0};
 let mut space=p.space.lock();
 if !reserve&&base!=0 {
  let allocation=st.allocations.range(..=start).next_back().and_then(|(&b,&n)|{
   let size=n&!1;
   (! (n&1!=0) && start>=b && end<=b.checked_add(size)?).then_some((b,size))
  });
  let Some((_allocation_base,_allocation_len))=allocation else{
   sched::set_win_last_error(487);return 0
  };
  if let Err(error)=space.protect(start as u64,len as u64,prot){
   sched::set_win_last_error(vm_last_error(error));return 0
  }
  return start
 }
 if st.allocations.len()>=1024{sched::set_win_last_error(8);return 0}
 let at=if base==0 {
  let mut candidate=0x20000000u32;
  loop{
   if candidate.checked_add(len).is_none_or(|limit|limit>0x60000000){
    sched::set_win_last_error(8);return 0
   }
   match space.add_windows_vma(candidate as u64,len as u64,if reserve_only{0}else{prot},protect,reserve_only){
    Ok(())=>break candidate,
    Err(crate::syscall::EEXIST)=>candidate+=0x10000,
    Err(error)=>{sched::set_win_last_error(vm_last_error(error));return 0}
   }
  }
 }else{
  if !crate::mm::is_user_range(start as u64,len as u64)
   ||space.vmas.range(..end as u64).next_back().is_some_and(|(_,v)|v.end>start as u64)
  {sched::set_win_last_error(487);return 0}
  if let Err(error)=space.add_windows_vma(start as u64,len as u64,if reserve_only{0}else{prot},protect,reserve_only){
   sched::set_win_last_error(vm_last_error(error));return 0
  }
  start
 };
 st.allocations.insert(at,len);
 st.protections.insert(at,(len,protect));
 at
}
fn virtual_free32(p:&process::Process,base:u32,size:u32,kind:u32)->u32{
 if kind==0x8000 {
  if size==0&&release(p,base,false){1}else{sched::set_win_last_error(87);0}
 }else if kind==0x4000 {
  if base==0||size==0 {sched::set_win_last_error(87);return 0}
  let Some((start,len))=hkos_kernel::win_vm::virtual_alloc_span(base as u64,size as u64,0x1000)
      .and_then(|(a,n)|Some((u32::try_from(a).ok()?,u32::try_from(n).ok()?))) else{
   sched::set_win_last_error(87);return 0
  };
  let Some(end)=start.checked_add(len) else{sched::set_win_last_error(87);return 0};
  let mut state=p.windows32.lock();
  let Some(st)=state.as_mut() else{return 0};
  let Some((&allocation,&record))=st.allocations.range(..=start).next_back() else{
   sched::set_win_last_error(87);return 0
  };
  let reserved=record&!1;
  if record&1!=0||start<allocation||end>allocation.saturating_add(reserved){
   sched::set_win_last_error(87);return 0
  }
  let mut space=p.space.lock();
  let Some(initial)=space.find(start as u64).map(|v|v.allocation_protect) else{
   sched::set_win_last_error(87);return 0
  };
  let flush=match space.unmap(start as u64,len as u64){Ok(flush)=>flush,Err(error)=>{
   sched::set_win_last_error(vm_last_error(error));return 0
  }};
  if let Err(error)=space.add_windows_vma(start as u64,len as u64,0,initial,true){
   sched::set_win_last_error(vm_last_error(error));return 0
  }
  drop(space);drop(state);
  if flush{crate::arch::smp::shootdown();}
  1
 }else{sched::set_win_last_error(87);0}
}
fn virtual_protect32(p:&process::Process,base:u32,size:u32,protect:u32,old_out:u32)->u32{
 if size==0||old_out==0 {sched::set_win_last_error(87);return 0}
 let Some(prot)=vm_protection(protect) else{sched::set_win_last_error(87);return 0};
 let Some((start,len))=hkos_kernel::win_vm::virtual_alloc_span(base as u64,size as u64,0x1000)
     .and_then(|(a,n)|Some((u32::try_from(a).ok()?,u32::try_from(n).ok()?))) else{
  sched::set_win_last_error(87);return 0
 };
 let Some(end)=start.checked_add(len) else{sched::set_win_last_error(87);return 0};
 let state=p.windows32.lock();
 let Some(st)=state.as_ref() else{return 0};
 let allocation=st.allocations.range(..=start).next_back().and_then(|(&b,&n)|{
  let size=n&!1;
  (n&1==0&&start>=b&&end<=b.checked_add(size)?).then_some((b,size))
 });
 if allocation.is_none(){sched::set_win_last_error(87);return 0}
 let mut space=p.space.lock();
 let Some(first)=space.find(start as u64) else{sched::set_win_last_error(87);return 0};
 let old=vm_protection_win32(first.prot);
 let mut cursor=start as u64;
 while cursor<end as u64{
  let Some(v)=space.find(cursor) else{sched::set_win_last_error(87);return 0};
  if v.uncommitted {sched::set_win_last_error(87);return 0}
  cursor=v.end.min(end as u64);
 }
 if !space.copy_out(old_out as u64,&old.to_le_bytes()){
  sched::set_win_last_error(87);return 0
 }
 if let Err(error)=space.protect(start as u64,len as u64,prot){
  sched::set_win_last_error(vm_last_error(error));return 0
 }
 1
}
fn release(p:&process::Process,addr:u32,heap:bool)->bool {
 let mut state=p.windows32.lock();let Some(st)=state.as_mut() else{return false};
 let Some(&n)=st.allocations.get(&addr) else{sched::set_win_last_error(87);return false};
 if (n&1!=0)!=heap {sched::set_win_last_error(87);return false}
 let mut sp=p.space.lock();let start=addr as u64;let len=(n&!1) as u64;let end=start+len;if sp.unmap(start,len).is_ok()&&!sp.vmas.values().any(|v|v.start<end&&v.end>start){st.allocations.remove(&addr);st.protections.remove(&addr);true}else{sched::set_win_last_error(87);false}
}

// Worker slots are never reused before the scheduler reaps the dead task.
fn create_worker(p:&alloc::sync::Arc<process::Process>,entry:u32,param:u32,out:u32)->Result<u32,i64>{
 let (base,top,handle)={let mut g=p.windows32.lock();let st=g.as_mut().ok_or(BAD)?;if st.handles.len()>=1024{return Err(OOM)}let handle=st.next_handle;st.next_handle=st.next_handle.checked_add(1).ok_or(OOM)?;let slot=st.slots.iter().enumerate().find(|&(i,v)| !*v && worker_slot_clear(&p.space.lock(),0x72000000+i as u32*0x400000)).map(|(i,_)|i).ok_or(OOM)?;
 let base=0x72000000+slot as u32*0x400000;let top=base+0x400000;
 let mut sp=p.space.lock();if !sp.vmas.values().any(|v|v.start<=entry as u64&&(entry as u64)<v.end&&v.prot&PROT_X!=0){return Err(BAD)}
 let mut data=vec![0u8;0x120000];for (o,v) in [(0,u32::MAX),(4,top),(8,top-0x100000),(0x18,base),(0xc4,0x409),(0x20,p.pid as u32),(0x2c,base+0x1000),(0x30,DATA),(0x34,0),(0xe0c,top-0x100000),(0xf94,tls_expansion(base as u64) as u32),(0xfb4,fls_base(base as u64) as u32)]{put(&mut data,o,v)?;}
 init_activation(&mut data,0,0x114000,base)?;
 init_teb_links(&mut data,0,base)?;
 for (i,t) in st.templates.iter().enumerate(){let off=0x2000+i*0x10000;put(&mut data,0x1000+i*4,base+off as u32)?;data[off..off+t.len()].copy_from_slice(t);}
 sp.add_vma(base as u64,0x120000,PROT_R|PROT_W)?;
 if sp.map_with_data(base as u64,0x120000,&data,PROT_R|PROT_W).is_err(){let _=sp.unmap(base as u64,0x120000);return Err(OOM)}
 if let Err(e)=sp.add_vma((top-0x100000) as u64,0x100000,PROT_R|PROT_W){let _=sp.unmap(base as u64,0x120000);return Err(e)}
 let mut args=[0u8;12];args[..4].copy_from_slice(&(STUB+0xc000).to_le_bytes());args[4..8].copy_from_slice(&param.to_le_bytes());args[8..].copy_from_slice(&entry.to_le_bytes());if !sp.copy_out((top-12) as u64,&args){let _=sp.unmap(base as u64,0x120000);let _=sp.unmap((top-0x100000) as u64,0x100000);return Err(OOM)}
 st.slots[slot]=true;(base,top,handle)};
 let mut f=sched::user_frame((STUB+0x8000) as u64,(top-12) as u64,0,0);f.cs=crate::arch::gdt::USER_CS32 as u64;
 let result=process::add_thread_with(p,f,false,Some(base as u64),|tid|{let mut sp=p.space.lock();let mut ids=[0u8;8];ids[..4].copy_from_slice(&(p.pid as u32).to_le_bytes());ids[4..].copy_from_slice(&(tid as u32).to_le_bytes());if !sp.copy_out((base+0x24) as u64,&(tid as u32).to_le_bytes())||!sp.copy_out((base+0x6b4) as u64,&ids)||(out!=0&&!sp.copy_out(out as u64,&(tid as u32).to_le_bytes())){return Err(-14)}drop(sp);let mut g=p.windows32.lock();let st=g.as_mut().ok_or(BAD)?;// Synchronize unpublished TEB with the current TLS/FLS allocation state.
 let mut sp=p.space.lock();
 for i in 0..1088 { if !sp.copy_out(tls_address(base as u64,i),&[0;4]) {return Err(-14)} }
 for i in 0..128 { if !sp.copy_out(fls_address(base as u64,i),&[0;4]) {return Err(-14)} }
 drop(sp);
 if st.handles.len()>=1024{return Err(OOM)}
 st.workers.insert(tid,(base,top));
 {let mut sp=p.space.lock();if !publish_fls_list(&mut sp,st){st.workers.remove(&tid);let _=publish_fls_list(&mut sp,st);return Err(-14)}}
 st.handles.insert(handle,(tid as u32,None));Ok(())});
 if result.is_err(){release_worker_slot(p,base,top);}result.map(|_|handle)
}
// unmap's boolean reports resident pages removed, not VMA removal.
// Verify the entire reserved slot is free before allowing reuse.
fn worker_slot_clear(sp:&AddressSpace,base:u32)->bool {
 let start=base as u64;let end=start+0x400000;
 !sp.vmas.values().any(|v|v.start<end&&v.end>start)
}
fn release_worker_slot(p:&process::Process,base:u32,top:u32){
 let mut g=p.windows32.lock();let mut sp=p.space.lock();
 let a=sp.unmap(base as u64,0x120000);let b=sp.unmap((top-0x100000) as u64,0x100000);
 if a.is_ok()&&b.is_ok()&&worker_slot_clear(&sp,base){if let Some(st)=g.as_mut(){st.slots[((base-0x72000000)/0x400000) as usize]=false;}}
}

pub fn thread_reaped(p:&process::Process,tid:sched::Tid){let region={let mut g=p.windows32.lock();g.as_mut().and_then(|st|{st.com_init.remove(&tid);st.gl_current.remove(&tid);st.wow64_fs_disabled.remove(&tid);let region=st.workers.remove(&tid);if region.is_some(){let _=publish_fls_list(&mut p.space.lock(),st);}region})};if let Some((base,top))=region{release_worker_slot(p,base,top);}}

// Resolve only already loaded external modules. Never trust user PEB links.
fn module_handle(p:&process::Process,ptr:u32,wide:bool)->u32 {
 if ptr==0{return p.windows32.lock().as_ref().map(|s|s.base).unwrap_or(0)}
 let mut units=Vec::new();let mut terminated=false;
 {let mut space=p.space.lock();for i in 0..260u64 {let mut b=[0u8;2];let n=if wide{2}else{1};if !space.copy_in(ptr as u64+i*n as u64,&mut b[..n]){break}let v=u16::from_le_bytes(b);if v==0{terminated=true;break}units.push(v);}}
 if terminated {if let Ok(name)=String::from_utf16(&units){if !name.contains(['/','\\',':']){let leaf=if name.contains('.'){name.clone()}else{alloc::format!("{}.dll",name)};if crate::windows::group(&leaf).is_some(){if let Some(handle)=builtin_module_handle(&leaf){sched::set_win_last_error(0);return handle}}}let g=p.windows32.lock();if let Some(st)=g.as_ref(){if let Some(m)=st.modules.iter().find(|m|m.path.eq_ignore_ascii_case(&name)||m.path.rsplit('/').next().is_some_and(|x|x.eq_ignore_ascii_case(&name))){return m.base}}}}
 sched::set_win_last_error(126);0
}

// Restricted manifest contexts; no side-by-side redirection is advertised.
// Trusted kernel stack metadata determines all frame addresses, never user pointers.
fn activation_base(teb:u64)->u64 { if teb==TEB as u64 { DATA as u64+0x22000 } else { teb+0x114000 } }
const ACT_LIMIT:usize=64;
fn activation_push(p:&process::Process,teb:u64,handle:u32,out:u32)->u32 {
 let tid=sched::current_tid();let mut g=p.windows32.lock();let Some(st)=g.as_mut() else{return 0};
 if out==0 || (handle!=0 && !st.contexts.get(&handle).is_some_and(|(refs,_)|*refs<u32::MAX)){sched::set_win_last_error(87);return 0}
 let depth=st.activation_frames.get(&tid).map_or(0,|v|v.len());
 if depth>=ACT_LIMIT {sched::set_win_last_error(8);return 0}
 let Some(cookie)=st.activation_cookie.checked_add(1) else {sched::set_win_last_error(8);return 0};
 let base=activation_base(teb);let frame=base+0x40+depth as u64*16;
 // Do not allow the cookie output to alias runtime activation storage.
 if (out as u64)<base+4096 && (out as u64+4)>base {sched::set_win_last_error(87);return 0}
 let prev=if depth==0{0}else{(frame-16) as u32};let mut bytes=[0u8;16];bytes[..4].copy_from_slice(&prev.to_le_bytes());bytes[4..8].copy_from_slice(&handle.to_le_bytes());
 let mut sp=p.space.lock();
 if !sp.copy_out(frame,&bytes)||!sp.copy_out(out as u64,&cookie.to_le_bytes())||!sp.copy_out(base,&(frame as u32).to_le_bytes()){sched::set_win_last_error(998);return 0}
 st.activation_cookie=cookie;let _=context_addref(st,handle);st.activation_frames.entry(tid).or_default().push((cookie,handle));1
}
fn activation_pop(p:&process::Process,teb:u64,cookie:u32,force:bool)->u32 {
 let tid=sched::current_tid();let mut g=p.windows32.lock();let Some(st)=g.as_mut() else{return 0};
 let Some(frames)=st.activation_frames.get_mut(&tid) else{sched::set_win_last_error(87);return 0};
 let Some(index)=frames.iter().position(|x|x.0==cookie) else{sched::set_win_last_error(87);return 0};
 if !force && index+1!=frames.len(){sched::set_win_last_error(87);return 0}
 let base=activation_base(teb);let prev=if index==0{0}else{(base+0x40+(index-1) as u64*16) as u32};
 if !p.space.lock().copy_out(base,&prev.to_le_bytes()){sched::set_win_last_error(998);return 0}
 let removed=frames.split_off(index);for (_,handle) in removed.into_iter().rev(){context_release(st,handle);}1
}

fn context_addref(st:&mut State,handle:u32)->bool {
 if handle==0{return true} if let Some((refs,_))=st.contexts.get_mut(&handle){if let Some(n)=refs.checked_add(1){*refs=n;return true}}false
}
fn context_release(st:&mut State,handle:u32){
 if let Some((refs,_))=st.contexts.get_mut(&handle){*refs-=1;if *refs==0{st.contexts.remove(&handle);}}
}
fn activation_current(p:&process::Process,out:u32)->u32 {
 let mut g=p.windows32.lock();let Some(st)=g.as_mut() else{return 0};
 let handle=st.activation_frames.get(&sched::current_tid()).and_then(|v|v.last()).map_or(0,|x|x.1);
 if !context_addref(st,handle){sched::set_win_last_error(8);return 0}
 if out==0||!p.space.lock().copy_out(out as u64,&handle.to_le_bytes()){context_release(st,handle);sched::set_win_last_error(998);return 0}1
}
// Deliberately narrow XML subset: empty assembly or one self-closing identity.
// Reject dependencies, entities, DTDs, processing instructions and unknown tags.
fn supported_manifest(bytes:&[u8])->bool {
 let Ok(xml)=core::str::from_utf8(bytes) else{return false};
 let xml=xml.trim_start_matches('\u{feff}').trim();
 let xml=if let Some(rest)=xml.strip_prefix("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"){rest.trim_start()}else if let Some(rest)=xml.strip_prefix("<?xml version=\"1.0\"?>"){rest.trim_start()}else{xml};let Some(body)=xml.strip_prefix("<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">").and_then(|x|x.strip_suffix("</assembly>")) else{return false};
 let body=body.trim();if body.is_empty(){return true}
 let Some(attrs)=body.strip_prefix("<assemblyIdentity ").and_then(|x|x.strip_suffix("/>")) else{return false};
 let mut seen=0u8;let mut rest=attrs.trim();while !rest.is_empty(){
 let Some((key,value))=rest.split_once('=') else{return false};let bit=match key.trim(){"name"=>1,"version"=>2,"type"=>4,"processorArchitecture"=>8,_=>return false};if seen&bit!=0{return false}seen|=bit;
 let Some(value)=value.trim_start().strip_prefix('"') else{return false};let Some((value,tail))=value.split_once('"') else{return false};
 if value.is_empty()||!value.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'.'|b'_'|b'-'|b'*')){return false}
 if bit==2&&(value.split('.').count()!=4||!value.split('.').all(|v|v.parse::<u16>().is_ok())){return false}
 if bit==4&&value!="win32"{return false}if bit==8&&!matches!(value,"x86"|"*"){return false}
 if !tail.is_empty()&&!tail.starts_with(char::is_whitespace){return false}rest=tail.trim_start();
 }seen&3==3
}
fn context_create(p:&process::Process,ptr:u32)->u32 {
 let path={let mut sp=p.space.lock();let mut desc=[0u8;32];if !sp.copy_in(ptr as u64,&mut desc)||w(&desc,0)!=Ok(32)||w(&desc,4)!=Ok(0){sched::set_win_last_error(87);return u32::MAX}
 let source=w(&desc,8).unwrap_or(0);let mut units=Vec::new();let mut ended=false;for i in 0..1024u64{let mut b=[0;2];if !sp.copy_in(source as u64+i*2,&mut b){break}let v=u16::from_le_bytes(b);if v==0{ended=true;break}units.push(v)}
 if !ended{sched::set_win_last_error(87);return u32::MAX}let Ok(path)=String::from_utf16(&units) else{sched::set_win_last_error(87);return u32::MAX};path};
 if !path.starts_with('/')||path.split('/').any(|x|x=="..")||crate::fs::access(&path,p.uid,p.gid,4).is_err(){sched::set_win_last_error(5);return u32::MAX}
 let Ok(node)=crate::fs::lookup(&path) else{sched::set_win_last_error(2);return u32::MAX};if node.size()>65536{sched::set_win_last_error(8);return u32::MAX}
 let Ok(bytes)=crate::fs::read_all(&path) else{sched::set_win_last_error(2);return u32::MAX};if bytes.len()>65536||!supported_manifest(&bytes){sched::set_win_last_error(14001);return u32::MAX}
 let mut g=p.windows32.lock();let Some(st)=g.as_mut() else{return u32::MAX};if st.contexts.len()>=64{sched::set_win_last_error(8);return u32::MAX}
 let handle=st.next_context;let Some(next)=handle.checked_add(1).filter(|v|*v<0x50000000) else{sched::set_win_last_error(8);return u32::MAX};st.next_context=next;st.contexts.insert(handle,(1,bytes));handle
}

// Bounded x86 registration-chain dispatch with nested, collided unwind, VEH, and UEF support.
const EH_NONCONTINUABLE: u32 = 0x01;
const EH_UNWINDING: u32 = 0x02;
const EH_EXIT_UNWIND: u32 = 0x04;
const EH_COLLIDED_UNWIND: u32 = 0x20;
const EXCEPTION_CONTINUE_EXECUTION: u32 = 0xFFFF_FFFF;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SehPhase { Veh(usize), Seh, UnhandledFilter, Unwind }

struct SehPending { original:TrapFrame, next:u32, record:u32, context:u32, disp_ctx:u32, exc_ptrs:u32, stack:u32, top:u32, count:u32, code:u32, flags:u32, unwind:Option<(u32,u32,u32)>, active:u32, phase:SehPhase }

fn seh_unwind_flags(is_exit_unwind:bool, is_collided:bool, base_flags:u32)->u32 {
 let mut flags=base_flags|EH_UNWINDING;
 if is_exit_unwind{flags|=EH_EXIT_UNWIND;}
 if is_collided{flags|=EH_COLLIDED_UNWIND;}
 flags
}

fn seh_restore_context(sp:&mut AddressSpace, pending:&SehPending, f:&mut TrapFrame)->bool {
 let mut ctx=[0u8;716];
 if !sp.copy_in(pending.context as u64,&mut ctx){return false}
 let (Ok(ip),Ok(stack))=(w(&ctx,184),w(&ctx,196)) else{return false};
 if stack<pending.top-0x100000||stack>pending.top||!sp.vmas.values().any(|v|v.start<=ip as u64&&(ip as u64)<v.end&&v.prot&PROT_X!=0){return false}
 let (Ok(rdi),Ok(rsi),Ok(rbx),Ok(rdx),Ok(rcx),Ok(rax),Ok(rbp),Ok(efl))=(w(&ctx,156),w(&ctx,160),w(&ctx,164),w(&ctx,168),w(&ctx,172),w(&ctx,176),w(&ctx,180),w(&ctx,192)) else{return false};
 *f=pending.original;f.rip=ip as u64;f.rsp=stack as u64;f.rdi=rdi as u64;f.rsi=rsi as u64;f.rbx=rbx as u64;f.rdx=rdx as u64;f.rcx=rcx as u64;f.rax=rax as u64;f.rbp=rbp as u64;
 let mask=0x0000_0cd5u64;f.rflags=(pending.original.rflags&!mask)|(efl as u64&mask);true
}

fn veh_call(sp:&mut AddressSpace, pending:&SehPending, handler:u32, f:&mut TrapFrame)->bool {
 if handler==0||!sp.vmas.values().any(|v|v.start<=handler as u64&&(handler as u64)<v.end&&v.prot&PROT_X!=0){return false}
 let mut args=[0u8;8];
 if put(&mut args,0,STUB+0xff00).is_err()||put(&mut args,4,pending.exc_ptrs).is_err(){return false}
 if !sp.copy_out(pending.stack as u64,&args){return false}
 *f=pending.original;f.rip=handler as u64;f.rsp=pending.stack as u64;true
}

fn seh_next(sp:&mut AddressSpace, pending:&mut SehPending, f:&mut TrapFrame)->bool {
 let node=pending.next;
 if node==0||node==u32::MAX||pending.count>=64||node%4!=0||node<pending.original.rsp as u32||node.checked_add(8).is_none_or(|e|e>pending.top){return false}
 let mut link=[0u8;8];if !sp.copy_in(node as u64,&mut link){return false}
 let next=w(&link,0).unwrap_or(0);let handler=w(&link,4).unwrap_or(0);
 if next!=u32::MAX&&(next<=node||next>=pending.top){return false}
 if !sp.vmas.values().any(|v|v.start<=handler as u64&&(handler as u64)<v.end&&v.prot&PROT_X!=0){return false}
 if !sp.copy_out(pending.disp_ctx as u64,&0u32.to_le_bytes()){return false}
 let mut args=[0u8;20];for (i,v) in [STUB+0xff00,pending.record,node,pending.context,pending.disp_ctx].into_iter().enumerate(){if put(&mut args,i*4,v).is_err(){return false}}
 if !sp.copy_out(pending.stack as u64,&args){return false}
 pending.active=node;pending.next=next;pending.count+=1;*f=pending.original;f.rip=handler as u64;f.rsp=pending.stack as u64;true
}

pub fn dispatch_exception(f:&mut TrapFrame,code:u32,address:u64)->bool {
 let info=[if f.error&16!=0{8}else if f.error&2!=0{1}else{0},address as u32];let ip=f.rip as u32;
 dispatch_exception_inner(f,code,0,if code==0xc0000005{&info[..]}else{&[]},ip)
}

fn dispatch_exception_inner(f:&mut TrapFrame,code:u32,flags:u32,info:&[u32],exception_address:u32)->bool {
 if f.cs!=crate::arch::gdt::USER_CS32 as u64{return false}
 let Some(p)=process::current() else{return false};let Some(teb)=sched::current_compat_teb() else{return false};let tid=sched::current_tid();
 let mut g=p.windows32.lock();let Some(st)=g.as_mut() else{return false};
 if st.seh.get(&tid).map_or(0,|v|v.len())>=16{return false}
 let (base,top)=if st.initial_tid==Some(tid){(TEB,STACK)}else{let Some(&pair)=st.workers.get(&tid) else{return false};pair};if teb!=base as u64{return false}
 let Some(stack)=(f.rsp as u32).checked_sub(1024).map(|v|v&!15) else{return false};if stack<top-0x100000||f.rsp>top as u64{return false}
 let mut sp=p.space.lock();let mut head=[0u8;4];if !sp.copy_in(teb,&mut head){return false}
 let record=stack+32;let context=stack+128;let disp_ctx=stack+844;let exc_ptrs=stack+848;
 let mut rec=[0u8;80];let mut ctx=[0u8;716];let mut ptrs=[0u8;8];
 if info.len()>15{return false}
 for (o,v) in [(0,code),(4,flags),(12,exception_address),(16,info.len() as u32)]{if put(&mut rec,o,v).is_err(){return false}}
 for (i,&v) in info.iter().enumerate(){if put(&mut rec,20+i*4,v).is_err(){return false}}
 // CONTEXT_i386 control and integer registers; no floating point state advertised.
 for (o,v) in [(0,0x10003),(156,f.rdi as u32),(160,f.rsi as u32),(164,f.rbx as u32),(168,f.rdx as u32),(172,f.rcx as u32),(176,f.rax as u32),(180,f.rbp as u32),(184,f.rip as u32),(188,f.cs as u32),(192,f.rflags as u32),(196,f.rsp as u32),(200,f.ss as u32)]{if put(&mut ctx,o,v).is_err(){return false}}
 if put(&mut ptrs,0,record).is_err()||put(&mut ptrs,4,context).is_err(){return false}
 if !sp.copy_out(record as u64,&rec)||!sp.copy_out(context as u64,&ctx)||!sp.copy_out(exc_ptrs as u64,&ptrs)||!sp.copy_out(teb+0x1a4,&code.to_le_bytes()){return false}
 let mut pending=SehPending{original:*f,next:u32::from_le_bytes(head),record,context,disp_ctx,exc_ptrs,stack,top,count:0,code,flags,unwind:None,active:0,phase:SehPhase::Seh};
 let started=if let Some(&(_,veh))=st.veh_handlers.first(){
  pending.phase=SehPhase::Veh(0);
  veh_call(&mut sp,&pending,veh,f)
 } else if seh_next(&mut sp,&mut pending,f){
  true
 } else if st.unhandled_filter!=0{
  pending.phase=SehPhase::UnhandledFilter;
  veh_call(&mut sp,&pending,st.unhandled_filter,f)
 } else{false};
 if !started{return false}
 st.seh.entry(tid).or_default().push(pending);true
}

fn seh_return(p:&process::Process,f:&mut TrapFrame)->Result<u64,i64>{
 if f.rip!=(STUB+0xff09) as u64{return Err(BAD)}
 let tid=sched::current_tid();let mut g=p.windows32.lock();let st=g.as_mut().ok_or(BAD)?;
 let mut pending=st.seh.get_mut(&tid).and_then(|v|v.pop()).ok_or(BAD)?;
 let mut sp=p.space.lock();
 let disp=f.rdx as u32;
 match pending.phase {
  SehPhase::Veh(idx)=>{
   if disp==EXCEPTION_CONTINUE_EXECUTION && pending.flags&EH_NONCONTINUABLE==0 {
    if seh_restore_context(&mut sp,&pending,f){return Ok(f.rax)}
   } else if let Some(&(_,next_veh))=st.veh_handlers.get(idx+1) {
    pending.phase=SehPhase::Veh(idx+1);
    if veh_call(&mut sp,&pending,next_veh,f){st.seh.entry(tid).or_default().push(pending);return Ok(f.rax)}
   } else {
    pending.phase=SehPhase::Seh;
    if seh_next(&mut sp,&mut pending,f){st.seh.entry(tid).or_default().push(pending);return Ok(f.rax)}
    if st.unhandled_filter!=0 {
     pending.phase=SehPhase::UnhandledFilter;
     if veh_call(&mut sp,&pending,st.unhandled_filter,f){st.seh.entry(tid).or_default().push(pending);return Ok(f.rax)}
    }
   }
   let code=pending.code;drop(sp);drop(g);crate::syscall::kill_siblings_and_exit(process::current().ok_or(BAD)?,code as i64)
  }
  SehPhase::Seh=>{
   match disp {
    0 if pending.flags&EH_NONCONTINUABLE==0=>{if seh_restore_context(&mut sp,&pending,f){return Ok(f.rax)}},
    1|2=>{
     if seh_next(&mut sp,&mut pending,f){st.seh.entry(tid).or_default().push(pending);return Ok(f.rax)}
     if st.unhandled_filter!=0 {
      pending.phase=SehPhase::UnhandledFilter;
      if veh_call(&mut sp,&pending,st.unhandled_filter,f){st.seh.entry(tid).or_default().push(pending);return Ok(f.rax)}
     }
    }
    _=>{}
   }
   drop(sp);drop(g);crate::syscall::kill_siblings_and_exit(process::current().ok_or(BAD)?,-11)
  }
  SehPhase::UnhandledFilter=>{
   if disp==EXCEPTION_CONTINUE_EXECUTION && pending.flags&EH_NONCONTINUABLE==0 {
    if seh_restore_context(&mut sp,&pending,f){return Ok(f.rax)}
   }
   let code=pending.code;drop(sp);drop(g);crate::syscall::kill_siblings_and_exit(process::current().ok_or(BAD)?,code as i64)
  }
  SehPhase::Unwind=>{
   let teb=sched::current_compat_teb().ok_or(BAD)?;
   let ok=match disp {
    1=>sp.copy_out(teb,&pending.next.to_le_bytes()) && unwind_step(&mut sp,&mut pending,f),
    3=>{
     let mut nb=[0u8;4];
     if sp.copy_in(pending.disp_ctx as u64,&mut nb) {
      let new_node=u32::from_le_bytes(nb);
      if new_node!=0 {pending.next=new_node;}
      pending.flags|=EH_COLLIDED_UNWIND;
      sp.copy_out((pending.record+4) as u64,&pending.flags.to_le_bytes()) && sp.copy_out(teb,&pending.next.to_le_bytes()) && unwind_step(&mut sp,&mut pending,f)
     } else {false}
    }
    _=>false
   };
   if ok{
    if pending.unwind.is_some(){st.seh.entry(tid).or_default().push(pending);}
    return Ok(f.rax)
   }
   drop(sp);drop(g);crate::syscall::kill_siblings_and_exit(process::current().ok_or(BAD)?,0xc0000027u32 as i64)
  }
 }
}

fn unwind_step(sp:&mut AddressSpace,pending:&mut SehPending,f:&mut TrapFrame)->bool {
 let Some((target,ip,value))=pending.unwind else{return false};
 let is_exit=target==0||target==u32::MAX;
 if (is_exit && pending.next==u32::MAX) || (!is_exit && pending.next==target) {
  if !sp.vmas.values().any(|v|v.start<=ip as u64&&(ip as u64)<v.end&&v.prot&PROT_X!=0){return false}
  *f=pending.original;f.rip=ip as u64;f.rsp=if is_exit{pending.original.rsp}else{target as u64};f.rax=value as u64;pending.unwind=None;return true
 }
 if !is_exit && pending.next>target{return false}
 seh_next(sp,pending,f)
}

fn begin_unwind(p:&process::Process,f:&mut TrapFrame,target:u32,ip:u32,record:u32,value:u32)->bool {
 let tid=sched::current_tid();let Some(teb)=sched::current_compat_teb() else{return false};
 let mut g=p.windows32.lock();let Some(st)=g.as_mut() else{return false};
 if st.seh.get(&tid).map_or(0,|v|v.len())>=16{return false}
 let is_collided=st.seh.get(&tid).is_some_and(|v|v.iter().any(|s|s.phase==SehPhase::Unwind));
 let is_exit=target==0||target==u32::MAX;
 let (base,top)=if st.initial_tid==Some(tid){(TEB,STACK)}else{let Some(&pair)=st.workers.get(&tid) else{return false};pair};
 if teb!=base as u64||f.rsp>top as u64{return false}
 if !is_exit&&(target%4!=0||target<f.rsp as u32||target.checked_add(8).is_none_or(|e|e>top)){return false}
 let Some(stack)=(f.rsp as u32).checked_sub(1024).map(|v|v&!15) else{return false};if stack<top-0x100000{return false}
 let mut sp=p.space.lock();let mut head=[0;4];if !sp.copy_in(teb,&mut head){return false}let head=u32::from_le_bytes(head);
 let ip=if ip==0{let mut b=[0u8;4];if !sp.copy_in(f.rsp,&mut b){return false}u32::from_le_bytes(b)}else{ip};
 if !sp.vmas.values().any(|v|v.start<=ip as u64&&(ip as u64)<v.end&&v.prot&PROT_X!=0){return false}
 // Validate reachability before executing any termination handlers.
 let mut node=head;let mut found=false;
 for _ in 0..64 {
  if is_exit && node==u32::MAX{found=true;break}
  if node%4!=0||node<f.rsp as u32||node.checked_add(8).is_none_or(|e|e>top){return false}
  if !is_exit && node==target{found=true;break}
  let mut link=[0;8];if !sp.copy_in(node as u64,&mut link){return false}
  let Ok(next)=w(&link,0) else{return false};
  if next!=u32::MAX&&(next<=node||(!is_exit&&next>target)){return false}
  node=next;
 }
 if !found{return false}
 let mut rec=[0u8;80];if record!=0{if !sp.copy_in(record as u64,&mut rec)||w(&rec,16).unwrap_or(16)>15{return false}}else{if put(&mut rec,0,0xc0000027).is_err()||put(&mut rec,12,ip).is_err(){return false}}
 let flags=seh_unwind_flags(is_exit,is_collided,w(&rec,4).unwrap_or(0));if put(&mut rec,4,flags).is_err(){return false}
 let mut ctx=[0u8;716];for (o,v) in [(0,0x10003),(156,f.rdi as u32),(160,f.rsi as u32),(164,f.rbx as u32),(168,f.rdx as u32),(172,f.rcx as u32),(176,value),(180,f.rbp as u32),(184,ip),(188,f.cs as u32),(192,f.rflags as u32),(196,if is_exit{f.rsp as u32}else{target}),(200,f.ss as u32)]{if put(&mut ctx,o,v).is_err(){return false}}
 if !sp.copy_out((stack+32) as u64,&rec)||!sp.copy_out((stack+128) as u64,&ctx){return false}
 let mut pending=SehPending{original:*f,next:head,record:stack+32,context:stack+128,disp_ctx:stack+844,exc_ptrs:stack+848,stack,top,count:0,code:0xc0000027,flags,unwind:Some((target,ip,value)),active:0,phase:SehPhase::Unwind};
 if !unwind_step(&mut sp,&mut pending,f){return false}
 if pending.unwind.is_some(){st.seh.entry(tid).or_default().push(pending);}true
}

fn set_unhandled_exception_filter(p:&process::Process,filter:u32)->u32 {
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 core::mem::replace(&mut st.unhandled_filter,filter)
}

fn add_vectored_exception_handler(p:&process::Process,first:u32,handler:u32)->u32 {
 if handler==0||!p.space.lock().vmas.values().any(|v|v.start<=handler as u64&&(handler as u64)<v.end&&v.prot&PROT_X!=0){
  sched::set_win_last_error(87);return 0
 }
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 if st.veh_handlers.len()>=64{sched::set_win_last_error(8);return 0}
 let handle=st.next_veh_handle;
 let Some(next)=handle.checked_add(1).filter(|&v|v<0x4C00_0000) else{sched::set_win_last_error(8);return 0};
 st.next_veh_handle=next;
 if first!=0{st.veh_handlers.insert(0,(handle,handler));}else{st.veh_handlers.push((handle,handler));}
 sched::set_win_last_error(0);handle
}

fn remove_vectored_exception_handler(p:&process::Process,handle:u32)->u32 {
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 let before=st.veh_handlers.len();
 st.veh_handlers.retain(|&(h,_)|h!=handle);
 (st.veh_handlers.len()!=before) as u32
}

fn read_cstr(p:&process::Process,ptr:u32,wide:bool)->Option<String> {
 if ptr==0{return None}
 let mut sp=p.space.lock();
 if wide {
  let mut units=Vec::new();
  for i in 0..1024u64 {
   let mut b=[0u8;2];
   if !sp.copy_in(ptr as u64+i*2,&mut b){return None}
   let v=u16::from_le_bytes(b);
   if v==0{return String::from_utf16(&units).ok()}
   units.push(v);
  }
  None
 } else {
  let mut bytes=Vec::new();
  for i in 0..1024u64 {
   let mut b=[0u8;1];
   if !sp.copy_in(ptr as u64+i,&mut b){return None}
   if b[0]==0{return core::str::from_utf8(&bytes).ok().map(String::from)}
   bytes.push(b[0]);
  }
  None
 }
}

fn write_win_str(p:&process::Process,ptr:u32,cap:u32,value:&str,wide:bool)->Result<u32,u32> {
 if wide {
  let units:Vec<u16>=value.encode_utf16().collect();
  let len=units.len() as u32;
  if cap<=len{return Ok(len+1)}
  if ptr==0{return Err(998)}
  let mut buf=Vec::with_capacity((units.len()+1)*2);
  for u in units{buf.extend_from_slice(&u.to_le_bytes());}
  buf.extend_from_slice(&[0,0]);
  if !p.space.lock().copy_out(ptr as u64,&buf){return Err(998)}
  Ok(len)
 } else {
  let bytes=value.as_bytes();
  let len=bytes.len() as u32;
  if cap<=len{return Ok(len+1)}
  if ptr==0{return Err(998)}
  let mut buf=Vec::with_capacity(bytes.len()+1);
  buf.extend_from_slice(bytes);
  buf.push(0);
  if !p.space.lock().copy_out(ptr as u64,&buf){return Err(998)}
  Ok(len)
 }
}

fn win_path(p:&process::Process,w:&str)->String {
 let tid=sched::current_tid();
 let (cwd,fs_disabled)={
  let g=p.windows32.lock();
  g.as_ref().map_or_else(||(String::from("/"),false),|st|(st.cwd.clone(),st.wow64_fs_disabled.get(&tid).copied().unwrap_or(false)))
 };
 let out=crate::windows::resolve_app_path(&cwd,w);
 // WOW64 filesystem redirection for 32-bit processes on C: (unless disabled per-thread).
 if !fs_disabled {
  if out.as_bytes().get(..17).is_some_and(|b|b.eq_ignore_ascii_case(b"/Windows/System32"))
   && matches!(out.as_bytes().get(17),None|Some(b'/')) {
   let cand=alloc::format!("/Windows/SysWOW64{}",&out[17..]);
   if crate::fs::lookup(&cand).is_ok(){return cand}
  }
  if out.as_bytes().get(..14).is_some_and(|b|b.eq_ignore_ascii_case(b"/Program Files"))
   && matches!(out.as_bytes().get(14),None|Some(b'/')) {
   let cand=alloc::format!("/Program Files (x86){}",&out[14..]);
   if crate::fs::lookup(&cand).is_ok(){return cand}
  }
 }
 out
}

fn file_attrs(path:&str,n:&crate::fs::Node)->u32 {
 let mut attrs=if n.is_dir(){0x10}else{0};
 if n.readonly||(*n.mode.lock()&0o222==0){attrs|=0x01;}
 let leaf=path.rsplit('/').next().unwrap_or("");
 if leaf.starts_with('.')&&leaf!="."&&leaf!=".."{attrs|=0x02;}
 if attrs==0{attrs=0x80;}
 attrs
}

fn is_wow64_process(p:&process::Process,h:u32,out:u32)->u32 {
 if out==0{sched::set_win_last_error(87);return 0}
 if h!=u32::MAX&&h!=p.pid as u32{sched::set_win_last_error(6);return 0}
 if !p.space.lock().copy_out(out as u64,&1u32.to_le_bytes()){sched::set_win_last_error(998);return 0}
 sched::set_win_last_error(0);1
}

fn wow64_disable_fs_redirection(p:&process::Process,out:u32)->u32 {
 if out==0{sched::set_win_last_error(87);return 0}
 let tid=sched::current_tid();
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 let prev=st.wow64_fs_disabled.get(&tid).copied().unwrap_or(false) as u32;
 if !p.space.lock().copy_out(out as u64,&prev.to_le_bytes()){sched::set_win_last_error(998);return 0}
 st.wow64_fs_disabled.insert(tid,true);
 sched::set_win_last_error(0);1
}

fn wow64_revert_fs_redirection(p:&process::Process,old_value:u32)->u32 {
 if old_value>1{sched::set_win_last_error(87);return 0}
 let tid=sched::current_tid();
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 if old_value==0{st.wow64_fs_disabled.remove(&tid);}else{st.wow64_fs_disabled.insert(tid,true);}
 sched::set_win_last_error(0);1
}

fn get_system_wow64_directory(p:&process::Process,buf_ptr:u32,cap:u32,wide:bool)->u32 {
 match write_win_str(p,buf_ptr,cap,"C:\\Windows\\SysWOW64",wide) {
  Ok(n)=>{sched::set_win_last_error(0);n},
  Err(e)=>{sched::set_win_last_error(e);0},
 }
}

fn active_cpu_mask_and_count()->(u32,u32) {
 let mut mask=0u32;
 for i in 0..crate::arch::percpu::MAX_CPUS.min(32) {
  if crate::arch::percpu::get(i).is_some_and(|c|c.online.load(core::sync::atomic::Ordering::Acquire)){mask|=1u32<<i;}
 }
 if mask==0{mask=1;}
 (mask,mask.count_ones())
}

fn system_info(p:&process::Process,out:u32,native:bool)->u32 {
 if out==0{sched::set_win_last_error(87);return 0}
 let (mask,n)=active_cpu_mask_and_count();
 let mut b=[0u8;36];
 let arch:u16=if native{9}else{0};
 let proc_type:u32=if native{8664}else{586};
 b[0..2].copy_from_slice(&arch.to_le_bytes());
 b[4..8].copy_from_slice(&4096u32.to_le_bytes());
 b[8..12].copy_from_slice(&0x10000u32.to_le_bytes());
 b[12..16].copy_from_slice(&0x7fff_ffffu32.to_le_bytes());
 b[16..20].copy_from_slice(&mask.to_le_bytes());
 b[20..24].copy_from_slice(&n.to_le_bytes());
 b[24..28].copy_from_slice(&proc_type.to_le_bytes());
 b[28..32].copy_from_slice(&0x10000u32.to_le_bytes());
 b[32..34].copy_from_slice(&6u16.to_le_bytes());
 if !p.space.lock().copy_out(out as u64,&b){sched::set_win_last_error(998);}
 0
}

fn module_handle_ex(p:&process::Process,flags:u32,name_or_addr:u32,out:u32,wide:bool)->u32 {
 if out==0||(flags&!7!=0)||(flags&3==3){sched::set_win_last_error(87);return 0}
 let hmod=if flags&4!=0 {
  if name_or_addr==0{sched::set_win_last_error(87);return 0}
  let g=p.windows32.lock();
  let Some(st)=g.as_ref() else{return 0};
  if name_or_addr>=st.base&&name_or_addr<st.base.saturating_add(st.exe_size){
   st.base
  } else if let Some(m) = st.modules.iter().find(|m|name_or_addr>=m.base&&name_or_addr<m.base.saturating_add(m.size)) {
   m.base
  } else {
   sched::set_win_last_error(126);return 0
  }
 } else {
  let h=module_handle(p,name_or_addr,wide);
  if h==0{return 0}
  h
 };
 if !p.space.lock().copy_out(out as u64,&hmod.to_le_bytes()){sched::set_win_last_error(998);return 0}
 sched::set_win_last_error(0);1
}

fn get_file_attributes(p:&process::Process,ptr:u32,wide:bool)->u32 {
 let Some(raw)=read_cstr(p,ptr,wide) else{sched::set_win_last_error(87);return u32::MAX};
 if raw.is_empty(){sched::set_win_last_error(3);return u32::MAX}
 let path=win_path(p,&raw);
 match crate::fs::lookup(&path) {
  Ok(n)=>{sched::set_win_last_error(0);file_attrs(&path,&n)},
  Err(_)=>{sched::set_win_last_error(2);u32::MAX},
 }
}

fn get_file_attributes_ex(p:&process::Process,ptr:u32,level:u32,out:u32,wide:bool)->u32 {
 if level!=0||out==0{sched::set_win_last_error(87);return 0}
 let Some(raw)=read_cstr(p,ptr,wide) else{sched::set_win_last_error(87);return 0};
 if raw.is_empty(){sched::set_win_last_error(3);return 0}
 let path=win_path(p,&raw);
 let Ok(n)=crate::fs::lookup(&path) else{sched::set_win_last_error(2);return 0};
 let mut b=[0u8;36];
 b[0..4].copy_from_slice(&file_attrs(&path,&n).to_le_bytes());
 let ft=n.mtime().saturating_add(11_644_473_600).saturating_mul(10_000_000).to_le_bytes();
 b[4..12].copy_from_slice(&ft);
 b[12..20].copy_from_slice(&ft);
 b[20..28].copy_from_slice(&ft);
 let sz=n.size() as u64;
 b[28..32].copy_from_slice(&((sz>>32) as u32).to_le_bytes());
 b[32..36].copy_from_slice(&(sz as u32).to_le_bytes());
 if !p.space.lock().copy_out(out as u64,&b){sched::set_win_last_error(998);return 0}
 sched::set_win_last_error(0);1
}

fn disk_free_space_ex(p:&process::Process,dir_ptr:u32,avail_ptr:u32,total_ptr:u32,free_ptr:u32,wide:bool)->u32 {
 let path=if dir_ptr==0{
  p.windows32.lock().as_ref().map_or_else(||String::from("/"),|st|st.cwd.clone())
 } else {
  let Some(raw)=read_cstr(p,dir_ptr,wide) else{sched::set_win_last_error(87);return 0};
  if raw.is_empty(){sched::set_win_last_error(87);return 0}
  win_path(p,&raw)
 };
 if crate::fs::stat_as(&path,p.uid,p.gid).is_err(){sched::set_win_last_error(3);return 0}
 let (avail,total_bytes,free_bytes)=if path=="/drives"||path.starts_with("/drives/")||path=="/mnt"||path.starts_with("/mnt/") {
  let Some((total,_used,free))=crate::fs::foreign::volume_usage(&path) else{sched::set_win_last_error(50);return 0};
  (free,total,free)
 } else {
  let Some((used,total))=crate::fs::persist::usage() else{sched::set_win_last_error(50);return 0};
  let free=total.saturating_sub(used).saturating_mul(4096);
  (free.min(crate::fs::quota_available(p.uid)),total.saturating_mul(4096),free)
 };
 let mut sp=p.space.lock();
 if (avail_ptr!=0&&!sp.copy_out(avail_ptr as u64,&avail.to_le_bytes()))
  ||(total_ptr!=0&&!sp.copy_out(total_ptr as u64,&total_bytes.to_le_bytes()))
  ||(free_ptr!=0&&!sp.copy_out(free_ptr as u64,&free_bytes.to_le_bytes())) {
  sched::set_win_last_error(998);return 0
 }
 sched::set_win_last_error(0);1
}

fn drive_type(p:&process::Process,root_ptr:u32,wide:bool)->u32 {
 if root_ptr==0{return 3}
 let Some(raw)=read_cstr(p,root_ptr,wide) else{return 1};
 let map_medium=|m:hkos_kernel::drive_letters::MediumKind|->u32 {
  use hkos_kernel::drive_letters::MediumKind;
  match m{MediumKind::Removable=>2,MediumKind::Fixed=>3,MediumKind::Network=>4,MediumKind::Optical=>5,MediumKind::Unknown=>0}
 };
 let b=raw.as_bytes();
 if b.len()>=2&&b[0].is_ascii_alphabetic()&&b[1]==b':' {
  let ch=(b[0] as char).to_ascii_uppercase();
  if let Some(d)=crate::fs::foreign::drives().into_iter().find(|d|d.letter==Some(ch)){return map_medium(d.vol.medium)}
  return if ch=='C'{3}else{1};
 }
 let path=win_path(p,&raw);
 if path=="/drives"||path.starts_with("/drives/")||path=="/mnt"||path.starts_with("/mnt/") {
  if let Some(d)=crate::fs::foreign::drives().into_iter().find(|d|d.vol.path.as_deref().is_some_and(|vp|path==vp||path.starts_with(&alloc::format!("{}/",vp)))) {
   return map_medium(d.vol.medium);
  }
 }
 if crate::fs::lookup(&path).is_ok(){3}else{1}
}

fn flush_file_buffers(p:&process::Process,h:u32)->u32 {
 if h>=0x10000{sched::set_win_last_error(6);return 0}
 match p.handles.lock().get(h as u64,process::RIGHT_WRITE) {
  Ok(handle) if matches!(handle.obj,process::Object::File(_))=>{
   if crate::fs::persist::mounted()&&crate::fs::persist::sync().is_err(){sched::set_win_last_error(5);0}else{sched::set_win_last_error(0);1}
  },
  _=>{sched::set_win_last_error(6);0},
 }
}

fn set_file_pointer_ex(p:&process::Process,h:u32,dist_lo:u32,dist_hi:u32,new_ptr:u32,method:u32)->u32 {
 if h>=0x10000{sched::set_win_last_error(6);return 0}
 let Ok(handle)=p.handles.lock().get(h as u64,0) else{sched::set_win_last_error(6);return 0};
 let process::Object::File(ref file)=handle.obj else{sched::set_win_last_error(6);return 0};
 let d=((dist_hi as i32 as i64)<<32)|(dist_lo as i64);
 let size=file.node.size() as i64;
 let mut cursor=file.pos.lock();
 let base=match method{0=>0,1=>*cursor as i64,2=>size,_=>{sched::set_win_last_error(87);return 0}};
 let Some(np)=base.checked_add(d) else{sched::set_win_last_error(87);return 0};
 if np<0{sched::set_win_last_error(131);return 0}
 *cursor=np as usize;drop(cursor);
 if new_ptr!=0&&!p.space.lock().copy_out(new_ptr as u64,&(np as u64).to_le_bytes()){sched::set_win_last_error(998);return 0}
 sched::set_win_last_error(0);1
}

fn get_env_var(p:&process::Process,name_ptr:u32,buf_ptr:u32,size:u32,wide:bool)->u32 {
 let Some(k)=read_cstr(p,name_ptr,wide) else{sched::set_win_last_error(87);return 0};
 if k.is_empty()||k.contains('='){sched::set_win_last_error(87);return 0}
 let val=p.windows32.lock().as_ref().and_then(|st|st.env.iter().find(|(n,_)|n.eq_ignore_ascii_case(&k)).map(|(_,v)|v.clone()));
 match val {
  None=>{sched::set_win_last_error(203);0},
  Some(v)=>match write_win_str(p,buf_ptr,size,&v,wide){
   Ok(n)=>{if size>n{sched::set_win_last_error(0);}n},
   Err(e)=>{sched::set_win_last_error(e);0},
  },
 }
}

fn get_temp_path(p:&process::Process,cap:u32,buf_ptr:u32,wide:bool)->u32 {
 if crate::fs::lookup("/tmp").is_err(){let _=crate::fs::mkdir_as("/tmp",p.uid,p.gid);}
 match write_win_str(p,buf_ptr,cap,"C:\\tmp\\",wide) {
  Ok(n)=>n,
  Err(e)=>{sched::set_win_last_error(e);0},
 }
}

fn create_directory(p:&process::Process,ptr:u32,wide:bool)->u32 {
 let Some(raw)=read_cstr(p,ptr,wide) else{sched::set_win_last_error(87);return 0};
 if raw.is_empty(){sched::set_win_last_error(3);return 0}
 let path=win_path(p,&raw);
 if crate::fs::lookup(&path).is_ok(){sched::set_win_last_error(183);return 0}
 match crate::fs::mkdir_as(&path,p.uid,p.gid) {
  Ok(())=>{sched::set_win_last_error(0);1},
  Err(crate::fs::FsError::NotFound)=>{sched::set_win_last_error(3);0},
  Err(_)=>{sched::set_win_last_error(5);0},
 }
}

fn delete_file(p:&process::Process,ptr:u32,wide:bool)->u32 {
 let Some(raw)=read_cstr(p,ptr,wide) else{sched::set_win_last_error(87);return 0};
 if raw.is_empty(){sched::set_win_last_error(2);return 0}
 let path=win_path(p,&raw);
 match crate::fs::remove_typed_as(&path,p.uid,p.gid,false) {
  Ok(())=>{sched::set_win_last_error(0);1},
  Err(crate::fs::FsError::NotFound)=>{sched::set_win_last_error(2);0},
  Err(_)=>{sched::set_win_last_error(5);0},
 }
}

fn move_file(p:&process::Process,src_ptr:u32,dst_ptr:u32,wide:bool)->u32 {
 let (Some(raw_src),Some(raw_dst))=(read_cstr(p,src_ptr,wide),read_cstr(p,dst_ptr,wide)) else{sched::set_win_last_error(87);return 0};
 if raw_src.is_empty()||raw_dst.is_empty(){sched::set_win_last_error(87);return 0}
 let (src,dst)=(win_path(p,&raw_src),win_path(p,&raw_dst));
 match crate::linux::rename(p,&src,&dst,true) {
  Ok(_)=>{sched::set_win_last_error(0);1},
  Err(-2)=>{sched::set_win_last_error(2);0},
  Err(-17)=>{sched::set_win_last_error(183);0},
  Err(_)=>{sched::set_win_last_error(5);0},
 }
}

fn init_critical_section(p:&process::Process,cs:u32)->u32 {
 if cs==0{sched::set_win_last_error(87);return 0}
 if !p.space.lock().copy_out(cs as u64,&[0u8;24]){sched::set_win_last_error(998);return 0}
 if let Some(st)=p.windows32.lock().as_mut(){st.critical_sections.initialize(cs as u64);}
 0
}

fn enter_critical_section(p:&process::Process,cs:u32)->u32 {
 if cs==0{sched::set_win_last_error(87);return 0}
 let tid=sched::current_tid();
 loop {
  let acquired={
   let mut g=p.windows32.lock();
   let Some(st)=g.as_mut() else{return 0};
   st.critical_sections.try_enter(cs as u64,tid)
  };
  match acquired {
   crate::win_critical::EnterResult::Acquired=>return 0,
   crate::win_critical::EnterResult::Invalid=>{sched::set_win_last_error(87);return 0}
   crate::win_critical::EnterResult::Busy=>sched::sleep_ms(1),
  }
 }
}

fn leave_critical_section(p:&process::Process,cs:u32)->u32 {
 let tid=sched::current_tid();
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 if st.critical_sections.leave(cs as u64,tid){0}else{sched::set_win_last_error(87);0}
}

fn try_enter_critical_section(p:&process::Process,cs:u32)->u32 {
 if cs==0{sched::set_win_last_error(87);return 0}
 let tid=sched::current_tid();
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 match st.critical_sections.try_enter(cs as u64,tid) {
  crate::win_critical::EnterResult::Acquired=>1,
  crate::win_critical::EnterResult::Busy=>0,
  crate::win_critical::EnterResult::Invalid=>{sched::set_win_last_error(87);0},
 }
}

fn delete_critical_section(p:&process::Process,cs:u32)->u32 {
 if let Some(st)=p.windows32.lock().as_mut(){st.critical_sections.delete(cs as u64);}
 0
}

fn wait_condition_variable(p:&process::Process,condition:u32,tid:sched::Tid,ms:u32)->Option<bool> {
 let start=crate::time::uptime_ms();
 loop{
  let timeout=ms!=u32::MAX&&crate::time::uptime_ms().saturating_sub(start)>=ms as u64;
  let poll={
   let mut g=p.windows32.lock();
   g.as_mut().map_or(crate::win_critical::ConditionPoll::Invalid,|st|
    st.critical_sections.poll_condition(condition as u64,tid,timeout))
  };
  match poll{
   crate::win_critical::ConditionPoll::Pending=>sched::sleep_ms(1),
   crate::win_critical::ConditionPoll::Woken=>return Some(true),
   crate::win_critical::ConditionPoll::TimedOut=>return Some(false),
   crate::win_critical::ConditionPoll::Invalid=>{sched::set_win_last_error(87);return None},
  }
 }
}

fn condition_variable_result(outcome:Option<bool>)->u32 {
 match outcome{
  Some(true)=>1,
  Some(false)=>{sched::set_win_last_error(1460);0},
  None=>0,
 }
}

fn sleep_condition_variable_cs(p:&process::Process,condition:u32,cs:u32,ms:u32)->u32 {
 if condition==0||cs==0{sched::set_win_last_error(87);return 0}
 let tid=sched::current_tid();
 let registered={
  let mut g=p.windows32.lock();
  g.as_mut().is_some_and(|st|st.critical_sections.begin_condition_wait(condition as u64,cs as u64,tid))
 };
 if !registered{sched::set_win_last_error(87);return 0}
 let outcome=wait_condition_variable(p,condition,tid,ms);
 loop{
  let acquired={
   let mut g=p.windows32.lock();
   g.as_mut().map_or(crate::win_critical::EnterResult::Invalid,|st|
    st.critical_sections.try_enter(cs as u64,tid))
  };
  match acquired{
   crate::win_critical::EnterResult::Acquired=>break,
   crate::win_critical::EnterResult::Busy=>sched::sleep_ms(1),
   crate::win_critical::EnterResult::Invalid=>{sched::set_win_last_error(87);return 0},
  }
 }
 condition_variable_result(outcome)
}

fn sleep_condition_variable_srw(p:&process::Process,condition:u32,lock:u32,ms:u32,flags:u32)->u32 {
 if condition==0||lock==0||flags&!1!=0{sched::set_win_last_error(87);return 0}
 let tid=sched::current_tid();
 let shared=flags&1!=0;
 let registered={
  let mut g=p.windows32.lock();
  g.as_mut().is_some_and(|st|{
   if !st.critical_sections.register_condition_wait(condition as u64,tid){return false}
   if st.srw_locks.release_for_wait(lock as u64,tid,shared){true}else{
    st.critical_sections.cancel_condition_wait(condition as u64,tid);
    false
   }
  })
 };
 if !registered{sched::set_win_last_error(87);return 0}
 let outcome=wait_condition_variable(p,condition,tid,ms);
 loop{
  let acquired={
   let mut g=p.windows32.lock();
   g.as_mut().map_or(crate::win_critical::EnterResult::Invalid,|st|
    st.srw_locks.try_acquire(lock as u64,tid,shared))
  };
  match acquired{
   crate::win_critical::EnterResult::Acquired=>break,
   crate::win_critical::EnterResult::Busy=>sched::sleep_ms(1),
   crate::win_critical::EnterResult::Invalid=>{sched::set_win_last_error(87);return 0},
  }
 }
 condition_variable_result(outcome)
}

fn wake_condition_variable(p:&process::Process,condition:u32)->u32 {
 if let Some(st)=p.windows32.lock().as_mut(){st.critical_sections.wake_condition_one(condition as u64);}
 0
}

fn wake_all_condition_variable(p:&process::Process,condition:u32)->u32 {
 if let Some(st)=p.windows32.lock().as_mut(){st.critical_sections.wake_condition_all(condition as u64);}
 0
}

fn create_event(p:&process::Process,attrs:u32,manual:u32,initial:u32,name_ptr:u32)->u32 {
 if attrs!=0||name_ptr!=0{sched::set_win_last_error(120);return 0}
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 if st.handles.len()+st.events.len()+st.mutexes.len()+st.semaphores.len()>=1024{sched::set_win_last_error(8);return 0}
 let Some(next)=st.next_handle.checked_add(1) else{sched::set_win_last_error(8);return 0};
 let h=st.next_handle;
 st.next_handle=next;
 st.events.insert(h,(manual!=0,initial!=0));
 sched::set_win_last_error(0);
 h
}

fn set_event(p:&process::Process,h:u32,signaled:bool)->u32 {
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 if let Some((_,state))=st.events.get_mut(&h){
  *state=signaled;
  sched::set_win_last_error(0);
  1
 } else {
  sched::set_win_last_error(6);
  0
 }
}

fn reg_utf16_sz(s:&str)->Vec<u8> {
 let mut out:Vec<u8>=s.encode_utf16().flat_map(|u|u.to_le_bytes()).collect();
 out.extend_from_slice(&[0,0]);
 out
}

fn default_registry()->BTreeMap<String,RegKey> {
 let mut m=BTreeMap::new();
 let mut cv=BTreeMap::new();
 cv.insert(String::from("productname"),RegValue{ty:1,data:reg_utf16_sz("HashKineticOS Windows Compatibility")});
 cv.insert(String::from("currentversion"),RegValue{ty:1,data:reg_utf16_sz("6.3")});
 cv.insert(String::from("currentbuild"),RegValue{ty:1,data:reg_utf16_sz("19045")});
 cv.insert(String::from("currentbuildnumber"),RegValue{ty:1,data:reg_utf16_sz("19045")});
 cv.insert(String::from("currentmajorversionnumber"),RegValue{ty:4,data:10u32.to_le_bytes().to_vec()});
 cv.insert(String::from("currentminorversionnumber"),RegValue{ty:4,data:0u32.to_le_bytes().to_vec()});
 cv.insert(String::from("systemroot"),RegValue{ty:1,data:reg_utf16_sz("C:\\Windows")});
 m.insert(String::from("hklm\\software\\microsoft\\windows nt\\currentversion"),RegKey{values:cv});
 for k in [
  "hklm\\software\\microsoft\\windows nt",
  "hklm\\software\\microsoft",
  "hklm\\software",
  "hklm\\software\\dotnet",
  "hklm\\system\\currentcontrolset\\control\\session manager\\environment",
  "hkcu\\environment",
  "hkcu\\software",
  "hklm",
  "hkcu",
  "hkcr",
  "hku",
 ] {
  m.insert(String::from(k),RegKey{values:BTreeMap::new()});
 }
 m
}

fn reg_base_path(st:&State,hkey:u32)->Option<String> {
 match hkey {
  0x8000_0000=>Some(String::from("hkcr")),
  0x8000_0001=>Some(String::from("hkcu")),
  0x8000_0002=>Some(String::from("hklm")),
  0x8000_0003=>Some(String::from("hku")),
  _=>st.reg_handles.get(&hkey).cloned(),
 }
}

fn reg_join(base:&str,sub:&str)->String {
 let sub_clean=sub.trim_matches(['\\','/']).replace('/',"\\").to_ascii_lowercase();
 if sub_clean.is_empty(){String::from(base)}else{alloc::format!("{}\\{}",base,sub_clean)}
}

const REG_HIVE_MAGIC:&[u8;8]=b"HKRG\x01\x00\x00\x00";

fn reg_hive_prefix(full:&str)->Option<&'static str> {
 if full=="hkcu"||full.starts_with("hkcu\\"){Some("hkcu")}
 else if full=="hklm"||full.starts_with("hklm\\"){Some("hklm")}
 else{None}
}

fn reg_hive_path(prefix:&str)->&'static str {
 if prefix=="hklm"{"/home/user/.hkos_reg_hklm.hive"}else{"/home/user/.hkos_reg_hkcu.hive"}
}

fn reg_serialize_hive(keys:&BTreeMap<String,RegKey>,prefix:&str)->Vec<u8> {
 let mut out=Vec::from(&REG_HIVE_MAGIC[..]);
 let sub_prefix=alloc::format!("{}\\",prefix);
 let mut count=0u32;
 let count_pos=out.len();
 out.extend_from_slice(&0u32.to_le_bytes());
 for (kpath,key) in keys {
  if kpath!=prefix&&!kpath.starts_with(&sub_prefix){continue}
  if count>=4096{break}
  let kb=kpath.as_bytes();
  out.extend_from_slice(&(kb.len() as u32).to_le_bytes());
  out.extend_from_slice(kb);
  out.extend_from_slice(&(key.values.len().min(1024) as u32).to_le_bytes());
  for (vname,val) in key.values.iter().take(1024) {
   let vb=vname.as_bytes();
   out.extend_from_slice(&(vb.len() as u32).to_le_bytes());
   out.extend_from_slice(vb);
   out.extend_from_slice(&val.ty.to_le_bytes());
   let dlen=val.data.len().min(65536);
   out.extend_from_slice(&(dlen as u32).to_le_bytes());
   out.extend_from_slice(&val.data[..dlen]);
  }
  count+=1;
 }
 out[count_pos..count_pos+4].copy_from_slice(&count.to_le_bytes());
 out
}

fn reg_deserialize_hive(bytes:&[u8],out:&mut BTreeMap<String,RegKey>)->bool {
 if bytes.len()<12||&bytes[..8]!=REG_HIVE_MAGIC{return false}
 let mut pos=8usize;
 let rd32=|p:&mut usize|->Option<u32>{
  let s=bytes.get(*p..p.checked_add(4)?)?;
  *p+=4;
  Some(u32::from_le_bytes(s.try_into().ok()?))
 };
 let Some(kcount)=rd32(&mut pos) else{return false};
 for _ in 0..kcount.min(4096) {
  let Some(klen)=rd32(&mut pos) else{return false};
  let Some(kb)=bytes.get(pos..pos.checked_add(klen as usize).unwrap_or(usize::MAX)) else{return false};
  pos+=klen as usize;
  let Ok(kpath)=core::str::from_utf8(kb) else{return false};
  let Some(vcount)=rd32(&mut pos) else{return false};
  let mut cur=String::new();
  for part in kpath.split('\\') {
   if !cur.is_empty(){cur.push('\\');}
   cur.push_str(part);
   out.entry(cur.clone()).or_insert_with(||RegKey{values:BTreeMap::new()});
  }
  let Some(entry)=out.get_mut(kpath) else{return false};
  for _ in 0..vcount.min(1024) {
   let Some(vlen)=rd32(&mut pos) else{return false};
   let Some(vb)=bytes.get(pos..pos.checked_add(vlen as usize).unwrap_or(usize::MAX)) else{return false};
   pos+=vlen as usize;
   let Ok(vname)=core::str::from_utf8(vb) else{return false};
   let Some(ty)=rd32(&mut pos) else{return false};
   let Some(dlen)=rd32(&mut pos) else{return false};
   if dlen>65536{return false}
   let Some(db)=bytes.get(pos..pos.checked_add(dlen as usize).unwrap_or(usize::MAX)) else{return false};
   pos+=dlen as usize;
   entry.values.insert(String::from(vname),RegValue{ty,data:db.to_vec()});
  }
 }
 true
}

fn reg_load_hives(keys:&mut BTreeMap<String,RegKey>) {
 for prefix in ["hklm","hkcu"] {
  if let Ok(bytes)=crate::fs::read_all(reg_hive_path(prefix)){
   let _=reg_deserialize_hive(&bytes,keys);
  }
 }
}

fn reg_save_hive(p:&process::Process,prefix:&str) {
 let data={
  let g=p.windows32.lock();
  let Some(st)=g.as_ref() else{return};
  reg_serialize_hive(&st.reg_keys,prefix)
 };
 let fl=crate::fs::O_CREATE|crate::fs::O_TRUNC|crate::fs::O_WRITE;
 if let Ok(f)=crate::fs::open_as(reg_hive_path(prefix),fl,p.uid,p.gid){
  let _=f.write(&data);
 }
}

fn reg_open_key_ex(p:&process::Process,hkey:u32,sub_ptr:u32,out:u32,wide:bool)->u32 {
 if out==0{return 87}
 let sub=if sub_ptr!=0{let Some(s)=read_cstr(p,sub_ptr,wide) else{return 87};s}else{String::new()};
 let h={
  let mut g=p.windows32.lock();
  let Some(st)=g.as_mut() else{return 6};
  let Some(base)=reg_base_path(st,hkey) else{return 6};
  let full=reg_join(&base,&sub);
  if !st.reg_keys.contains_key(&full){return 2}
  let Some(next)=st.next_reg_handle.checked_add(4) else{return 8};
  let h=st.next_reg_handle;
  st.next_reg_handle=next;
  st.reg_handles.insert(h,full);
  h
 };
 if !p.space.lock().copy_out(out as u64,&h.to_le_bytes()){
  if let Some(st)=p.windows32.lock().as_mut(){st.reg_handles.remove(&h);}
  return 998;
 }
 0
}

fn reg_enum_key_w(p:&process::Process, handle:u32, index:u32, out:u32, capacity:u32)->u32 {
    if out==0 { return 87; }
    let name = {
        let guard=p.windows32.lock();
        let Some(st)=guard.as_ref() else { return 6; };
        let Some(mut prefix)=reg_base_path(st,handle) else { return 6; };
        prefix.push('\\');
        let mut last=None;
        let mut remaining=index;
        let mut selected=None;
        for key in st.reg_keys.range(prefix.clone()..) {
            let Some(rest)=key.0.strip_prefix(&prefix) else { break; };
            let child=rest.split('\\').next().unwrap_or("");
            if child.is_empty() || last==Some(child) {continue;}
            if remaining==0 {selected=Some(String::from(child));break;}
            last=Some(child);
            remaining-=1;
        }
        let Some(name)=selected else {return 259;};
        name
    };
    if name.encode_utf16().count()>=capacity as usize {return 234;}
    write_win_str(p,out,capacity,&name,true).err().unwrap_or(0)
}

fn reg_enum_value_w(p:&process::Process, handle:u32, index:u32, out:u32, chars:u32,
                    reserved:u32, ty:u32, data:u32, bytes:u32)->u32 {
    if out==0 || chars==0 || reserved!=0 || (data!=0 && bytes==0) {return 87;}
    let (name,value)={
        let guard=p.windows32.lock();
        let Some(st)=guard.as_ref() else {return 6;};
        let Some(path)=reg_base_path(st,handle) else {return 6;};
        let Some(key)=st.reg_keys.get(&path) else {return 6;};
        let Some((n,v))=key.values.iter().nth(index as usize) else {return 259;};
        (n.clone(),v.clone())
    };
    let mut buf=[0u8;4];
    if !p.space.lock().copy_in(chars as u64,&mut buf) {return 998;}
    let capacity=u32::from_le_bytes(buf);
    let len=name.encode_utf16().count() as u32;
    if capacity<=len {return 234;}
    if let Err(e)=write_win_str(p,out,capacity,&name,true) {return e;}
    if !p.space.lock().copy_out(chars as u64,&len.to_le_bytes()) {return 998;}
    reg_output_value(p,value,ty,data,bytes,true)
}

fn reg_query_value_ex(p:&process::Process,hkey:u32,vname_ptr:u32,ty_out:u32,data_out:u32,len_inout:u32,wide:bool)->u32 {
 let vname=if vname_ptr!=0{let Some(s)=read_cstr(p,vname_ptr,wide) else{return 87};s.to_ascii_lowercase()}else{String::new()};
 let val={
  let g=p.windows32.lock();
  let Some(st)=g.as_ref() else{return 6};
  let Some(kpath)=reg_base_path(st,hkey) else{return 6};
  let Some(key)=st.reg_keys.get(&kpath) else{return 6};
  key.values.get(&vname).cloned()
 };
 let Some(val)=val else{return 2};
 reg_output_value(p,val,ty_out,data_out,len_inout,wide)
}

fn reg_output_value(p:&process::Process,val:RegValue,ty_out:u32,data_out:u32,len_inout:u32,wide:bool)->u32 {
 let mut sp=p.space.lock();
 if ty_out!=0&&!sp.copy_out(ty_out as u64,&val.ty.to_le_bytes()){return 998}
 let bytes:Vec<u8>=if !wide&&(val.ty==1||val.ty==2){
  let u16s:Vec<u16>=val.data.chunks_exact(2).map(|c|u16::from_le_bytes([c[0],c[1]])).collect();
  let s=String::from_utf16_lossy(&u16s);
  let mut b=s.trim_end_matches('\0').as_bytes().to_vec();
  b.push(0);
  b
 } else {val.data};
 if len_inout!=0 {
  let mut cap_b=[0u8;4];
  if !sp.copy_in(len_inout as u64,&mut cap_b){return 998}
  let cap=u32::from_le_bytes(cap_b) as usize;
  if !sp.copy_out(len_inout as u64,&(bytes.len() as u32).to_le_bytes()){return 998}
  if data_out!=0 {
   if cap<bytes.len(){return 234}
   if !sp.copy_out(data_out as u64,&bytes){return 998}
  }
 }
 0
}

fn reg_set_value_ex(p:&process::Process,hkey:u32,vname_ptr:u32,ty:u32,data_ptr:u32,cb:u32,wide:bool)->u32 {
 let vname=if vname_ptr!=0{let Some(s)=read_cstr(p,vname_ptr,wide) else{return 87};s.to_ascii_lowercase()}else{String::new()};
 let cb=(cb as u64).min(65536);
 let raw=if cb>0&&data_ptr!=0{let Ok(b)=crate::syscall::copy_in(p,data_ptr as u64,cb) else{return 998};b}else{Vec::new()};
 let data=if !wide&&(ty==1||ty==2){
  let s=String::from_utf8_lossy(&raw);
  reg_utf16_sz(s.trim_end_matches('\0'))
 } else {raw};
 let hive={
  let mut g=p.windows32.lock();
  let Some(st)=g.as_mut() else{return 6};
  let Some(kpath)=reg_base_path(st,hkey) else{return 6};
  let prefix=reg_hive_prefix(&kpath);
  let Some(key)=st.reg_keys.get_mut(&kpath) else{return 6};
  key.values.insert(vname,RegValue{ty,data});
  prefix
 };
 if let Some(pr)=hive{reg_save_hive(p,pr);}
 0
}

fn reg_close_key(p:&process::Process,hkey:u32)->u32 {
 if (0x8000_0000..=0x8000_0007).contains(&hkey){return 0}
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 6};
 if st.reg_handles.remove(&hkey).is_some(){0}else{6}
}

fn reg_create_key_ex(p:&process::Process,hkey:u32,sub_ptr:u32,out:u32,disp_out:u32,wide:bool)->u32 {
 if out==0||sub_ptr==0{return 87}
 let Some(sub)=read_cstr(p,sub_ptr,wide) else{return 87};
 let (h,disp,prefix)={
  let mut g=p.windows32.lock();
  let Some(st)=g.as_mut() else{return 6};
  let Some(base)=reg_base_path(st,hkey) else{return 6};
  let full=reg_join(&base,&sub);
  let existed=st.reg_keys.contains_key(&full);
  if !existed {
   let mut cur=String::new();
   for part in full.split('\\') {
    if !cur.is_empty(){cur.push('\\');}
    cur.push_str(part);
    st.reg_keys.entry(cur.clone()).or_insert_with(||RegKey{values:BTreeMap::new()});
   }
  }
  let Some(next)=st.next_reg_handle.checked_add(4) else{return 8};
  let h=st.next_reg_handle;
  st.next_reg_handle=next;
  st.reg_handles.insert(h,full.clone());
  let disp=if existed{2u32}else{1u32};
  let prefix=if existed{None}else{reg_hive_prefix(&full)};
  (h,disp,prefix)
 };
 let mut sp=p.space.lock();
 if !sp.copy_out(out as u64,&h.to_le_bytes()) {
  drop(sp);
  if let Some(st)=p.windows32.lock().as_mut(){st.reg_handles.remove(&h);}
  return 998;
 }
 if disp_out!=0&&!sp.copy_out(disp_out as u64,&disp.to_le_bytes()) {
  drop(sp);
  if let Some(st)=p.windows32.lock().as_mut(){st.reg_handles.remove(&h);}
  return 998;
 }
 drop(sp);
 if let Some(pr)=prefix{reg_save_hive(p,pr);}
 0
}

fn reg_delete_key(p:&process::Process,hkey:u32,sub_ptr:u32,wide:bool)->u32 {
 if sub_ptr==0{return 87}
 let Some(sub)=read_cstr(p,sub_ptr,wide) else{return 87};
 if sub.is_empty(){return 87}
 let prefix={
  let mut g=p.windows32.lock();
  let Some(st)=g.as_mut() else{return 6};
  let Some(base)=reg_base_path(st,hkey) else{return 6};
  let full=reg_join(&base,&sub);
  if !st.reg_keys.contains_key(&full){return 2}
  let sub_prefix=alloc::format!("{}\\",full);
  if st.reg_keys.keys().any(|k|k.starts_with(&sub_prefix)){return 5}
  st.reg_keys.remove(&full);
  reg_hive_prefix(&full)
 };
 if let Some(pr)=prefix{reg_save_hive(p,pr);}
 0
}

fn reg_delete_value(p:&process::Process,hkey:u32,vname_ptr:u32,wide:bool)->u32 {
 let vname=if vname_ptr!=0{let Some(s)=read_cstr(p,vname_ptr,wide) else{return 87};s.to_ascii_lowercase()}else{String::new()};
 let prefix={
  let mut g=p.windows32.lock();
  let Some(st)=g.as_mut() else{return 6};
  let Some(kpath)=reg_base_path(st,hkey) else{return 6};
  let prefix=reg_hive_prefix(&kpath);
  let Some(key)=st.reg_keys.get_mut(&kpath) else{return 6};
  if key.values.remove(&vname).is_none(){return 2}
  prefix
 };
 if let Some(pr)=prefix{reg_save_hive(p,pr);}
 0
}

fn sh_get_folder_path(p:&process::Process,csidl:u32,psz_path:u32,wide:bool)->u32 {
 if psz_path==0{return 0x8007_0057}
 let folder=match csidl&0xff {
  0x00=>"C:\\home\\user\\Desktop",
  0x05=>"C:\\home\\user\\Documents",
  0x1a=>"C:\\home\\user\\AppData\\Roaming",
  0x1c=>"C:\\home\\user\\AppData\\Local",
  0x23=>"C:\\ProgramData",
  0x24=>"C:\\Windows",
  0x25=>"C:\\Windows\\System32",
  0x26=>"C:\\Program Files",
  0x28=>"C:\\home\\user",
  0x29=>"C:\\Windows\\SysWOW64",
  0x2a=>"C:\\Program Files (x86)",
  0x2b=>"C:\\Program Files\\Common Files",
  _=>"C:\\home\\user",
 };
 match write_win_str(p,psz_path,260,folder,wide) {
  Ok(_)=>0,
  Err(_)=>0x8007_0057,
 }
}

fn shell_execute(p:&process::Process,op_ptr:u32,file_ptr:u32,wide:bool)->u32 {
 if file_ptr==0{sched::set_win_last_error(2);return 2}
 let Some(file)=read_cstr(p,file_ptr,wide) else{sched::set_win_last_error(2);return 2};
 if file.is_empty(){sched::set_win_last_error(2);return 2}
 if op_ptr!=0&&read_cstr(p,op_ptr,wide).is_none(){sched::set_win_last_error(87);return 5}
 let low=file.to_ascii_lowercase();
 if low.starts_with("http://")||low.starts_with("https://")||low.starts_with("mailto:") {
  sched::set_win_last_error(0);
  return 33;
 }
 let path=win_path(p,&file);
 if crate::fs::lookup(&path).is_ok() {
  sched::set_win_last_error(0);
  33
 } else {
  sched::set_win_last_error(2);
  2
 }
}

fn get_user_name(p:&process::Process,buf_ptr:u32,pcb_ptr:u32,wide:bool)->u32 {
 if pcb_ptr==0{sched::set_win_last_error(87);return 0}
 let mut cap_b=[0u8;4];
 if !p.space.lock().copy_in(pcb_ptr as u64,&mut cap_b){sched::set_win_last_error(998);return 0}
 let cap=u32::from_le_bytes(cap_b);
 let user=p.windows32.lock().as_ref().and_then(|st|st.env.iter().find(|(n,_)|n.eq_ignore_ascii_case("USERNAME")).map(|(_,v)|v.clone())).unwrap_or_else(||String::from("user"));
 let need=(if wide{user.encode_utf16().count()}else{user.len()}+1) as u32;
 if cap<need {
  let _=p.space.lock().copy_out(pcb_ptr as u64,&need.to_le_bytes());
  sched::set_win_last_error(122);
  return 0;
 }
 if buf_ptr==0{sched::set_win_last_error(87);return 0}
 match write_win_str(p,buf_ptr,cap,&user,wide) {
  Ok(_)=>{
   if !p.space.lock().copy_out(pcb_ptr as u64,&need.to_le_bytes()){sched::set_win_last_error(998);return 0}
   sched::set_win_last_error(0);
   1
  }
  Err(e)=>{sched::set_win_last_error(e);0}
 }
}

fn comdlg_file_dialog(p:&process::Process,ofn_ptr:u32)->u32 {
 if ofn_ptr==0{sched::set_win_last_error(87);return 0}
 let mut hdr=[0u8;4];
 if !p.space.lock().copy_in(ofn_ptr as u64,&mut hdr){sched::set_win_last_error(998);return 0}
 let sz=u32::from_le_bytes(hdr);
 if sz<76{sched::set_win_last_error(87);return 0}
 let mut file_fields=[0u8;8];
 if !p.space.lock().copy_in((ofn_ptr as u64)+28,&mut file_fields){sched::set_win_last_error(998);return 0}
 let lpstr_file=u32::from_le_bytes([file_fields[0],file_fields[1],file_fields[2],file_fields[3]]);
 let n_max_file=u32::from_le_bytes([file_fields[4],file_fields[5],file_fields[6],file_fields[7]]);
 if lpstr_file==0||n_max_file==0{sched::set_win_last_error(87);return 0}
 sched::set_win_last_error(0);
 0
}

fn to_win(path:&str)->String {
 if let Some(rest)=path.strip_prefix("/drives/") {
  let b=rest.as_bytes();
  if b.first().is_some_and(|c|c.is_ascii_alphabetic())&&(b.len()==1||b[1]==b'/') {
   return alloc::format!("{}:\\{}",&rest[..1].to_ascii_uppercase(),rest[1..].trim_start_matches('/').replace('/',"\\"));
  }
 }
 alloc::format!("C:{}",if path=="/"{String::from("\\")}else{path.replace('/',"\\")})
}

fn load_library(p:&process::Process,ptr:u32,wide:bool)->u32 {
 let Some(raw)=read_cstr(p,ptr,wide) else{sched::set_win_last_error(87);return 0};
 if raw.is_empty()||raw=="."||raw==".."{sched::set_win_last_error(87);return 0}
 let qualified=raw.contains(['/','\\',':']);
 if !qualified {
  let leaf=if raw.contains('.'){raw.clone()}else{alloc::format!("{}.dll",raw)};
  if is_builtin_dll(&leaf) {
   if crate::windows::group(&leaf).is_some(){if let Some(handle)=builtin_module_handle(&leaf){sched::set_win_last_error(0);return handle}}
   sched::set_win_last_error(126);return 0
  }
  let mut g=p.windows32.lock();
  if let Some(st)=g.as_mut() {
   if let Some(m)=st.modules.iter_mut().find(|m|m.path.rsplit('/').next().is_some_and(|x|x.eq_ignore_ascii_case(&leaf))) {
    if !m.pinned{m.refs=m.refs.saturating_add(1);}
    sched::set_win_last_error(0);
    return m.base
   }
  }
 }
 let path=if qualified{win_path(p,&raw)}else{
  let exe=p.windows32.lock().as_ref().map(|st|st.exe_path.clone()).unwrap_or_default();
  let dir=exe.rsplit_once('/').map(|x|x.0).unwrap_or("");
  let leaf=if raw.contains('.'){raw}else{alloc::format!("{}.dll",raw)};
  alloc::format!("{}/{}",dir.trim_end_matches('/'),leaf)
 };
 {
  let mut g=p.windows32.lock();
  if let Some(st)=g.as_mut() {
   if let Some(m)=st.modules.iter_mut().find(|m|m.path==path) {
    if !m.pinned{m.refs=m.refs.saturating_add(1);}
    sched::set_win_last_error(0);
    return m.base
   }
  }
 }
 if crate::fs::access(&path,p.uid,p.gid,4).is_err(){sched::set_win_last_error(126);return 0}
 let Ok(node)=crate::fs::lookup(&path) else{sched::set_win_last_error(126);return 0};
 if node.size()>8*1024*1024{sched::set_win_last_error(8);return 0}
 let Ok(bytes)=crate::fs::read_all(&path) else{sched::set_win_last_error(126);return 0};
 let (mut ctx,existing_count)={
  let g=p.windows32.lock();
  let Some(st)=g.as_ref() else{return 0};
  let mut ranges=vec![(st.base,st.base.saturating_add(st.exe_size))];
  for m in &st.modules{ranges.push((m.base,m.base.saturating_add(m.size)));}
  let modules=st.modules.clone();
  let existing_count=modules.len();
  (Loader{ranges,modules,active:vec![path.clone()],attach:Vec::new(),tls:Vec::new(),templates:Vec::new(),static_modules:Vec::new(),uid:p.uid,gid:p.gid},existing_count)
 };
 let res={let mut sp=p.space.lock();image(&mut sp,&bytes,&path,true,&mut ctx)};
 match res {
  Ok((base,_))=>{
   let mut g=p.windows32.lock();
   let Some(st)=g.as_mut() else{return 0};
   if let Some(m)=st.modules.iter_mut().find(|m|m.path==path) {
    let mut sp=p.space.lock();
    for m in ctx.modules.drain(existing_count..){let _=sp.unmap(m.base as u64,m.size as u64);}
    if !m.pinned{m.refs=m.refs.saturating_add(1);}
    sched::set_win_last_error(0);
    return m.base
   }
   for mut m in ctx.modules.drain(existing_count..) {
    m.pinned=false;m.refs=1;
    st.modules.push(m);
   }
   sched::set_win_last_error(0);
   base
  }
  Err(e)=>{
   let mut sp=p.space.lock();
   for m in ctx.modules.drain(existing_count..){let _=sp.unmap(m.base as u64,m.size as u64);}
   sched::set_win_last_error(match e{OOM=>8,-2=>126,_=>193});
   0
  }
 }
}

fn get_proc_address(p:&process::Process,hmod:u32,proc_arg:u32)->u32 {
 if hmod==0{sched::set_win_last_error(6);return 0}
 if proc_arg==0{sched::set_win_last_error(127);return 0}
 let hi=proc_arg>>16;
 let lo=proc_arg&0xffff;
 if let Some(module)=builtin_module_name(hmod) {
  if hi==0{sched::set_win_last_error(127);return 0}
  let Some(api)=read_cstr(p,proc_arg,false) else{sched::set_win_last_error(127);return 0};
  if module.eq_ignore_ascii_case("ntdll.dll")&&!is_ntdll_api(&api){sched::set_win_last_error(127);return 0}
  let Some(slot)=api_slot(&api) else{sched::set_win_last_error(127);return 0};
  let Some(group)=crate::windows::group(module) else{sched::set_win_last_error(127);return 0};
  let Some((canonical_api,_))=api_entry(slot) else{sched::set_win_last_error(127);return 0};
  if supported_api32(module,group,canonical_api) {
   sched::set_win_last_error(0);
   return STUB+api_offset(slot) as u32
  }
  sched::set_win_last_error(127);
  return 0
 }
 if hi==0&&lo!=0 {
  let g=p.windows32.lock();
  let Some(st)=g.as_ref() else{return 0};
  if st.base!=hmod&&!st.modules.iter().any(|m|m.base==hmod){sched::set_win_last_error(6);return 0}
  if let Some(&addr)=st.modules.iter().find(|m|m.base==hmod).and_then(|m|m.ord.get(&lo)) {
   sched::set_win_last_error(0);
   return addr
  }
  sched::set_win_last_error(127);
  return 0
 }
 let Some(api)=read_cstr(p,proc_arg,false) else{sched::set_win_last_error(127);return 0};
 if api.is_empty(){sched::set_win_last_error(127);return 0}
 let g=p.windows32.lock();
 let Some(st)=g.as_ref() else{return 0};
 if st.base!=hmod&&!st.modules.iter().any(|m|m.base==hmod){sched::set_win_last_error(6);return 0}
 if let Some(&addr)=st.modules.iter().find(|m|m.base==hmod).and_then(|m|m.names.get(&api)) {
  sched::set_win_last_error(0);
  return addr
 }
 sched::set_win_last_error(127);
 0
}

fn free_library(p:&process::Process,hmod:u32)->u32 {
 if builtin_module_name(hmod).is_some(){sched::set_win_last_error(0);return 1}
 let unmap={
  let mut g=p.windows32.lock();
  let Some(st)=g.as_mut() else{return 0};
  if hmod==st.base{sched::set_win_last_error(0);return 1}
  let Some(idx)=st.modules.iter().position(|m|m.base==hmod) else{sched::set_win_last_error(6);return 0};
  if st.modules[idx].pinned{sched::set_win_last_error(0);return 1}
  st.modules[idx].refs=st.modules[idx].refs.saturating_sub(1);
  if st.modules[idx].refs==0 {
   let m=st.modules.remove(idx);
   Some((m.base,m.size))
  } else {None}
 };
 if let Some((base,size))=unmap {
  if p.space.lock().unmap(base as u64,size as u64).is_ok() {
   crate::arch::smp::shootdown();
  }
 }
 sched::set_win_last_error(0);
 1
}

fn get_module_file_name(p:&process::Process,hmod:u32,ptr:u32,cap:u32,wide:bool)->u32 {
 if ptr==0{sched::set_win_last_error(87);return 0}
 if cap==0{sched::set_win_last_error(122);return 0}
 let path={
  let g=p.windows32.lock();
  let Some(st)=g.as_ref() else{return 0};
  if hmod==0||hmod==st.base{st.exe_path.clone()}
  else if let Some(module)=builtin_module_name(hmod){alloc::format!("/Windows/SysWOW64/{}",module)}
  else if let Some(m)=st.modules.iter().find(|m|m.base==hmod){m.path.clone()}
  else{sched::set_win_last_error(126);return 0}
 };
 let win=to_win(&path);
 match write_win_str(p,ptr,cap,&win,wide) {
  Ok(n) if n<cap=>{sched::set_win_last_error(0);n}
  Ok(_)=>{
   let mut bytes:Vec<u8>=if wide {
    win.encode_utf16().take((cap-1) as usize).flat_map(|u|u.to_le_bytes()).collect()
   } else {
    win.as_bytes().iter().copied().take((cap-1) as usize).collect()
   };
   bytes.push(0);if wide{bytes.push(0);}
   if !p.space.lock().copy_out(ptr as u64,&bytes){sched::set_win_last_error(998);return 0}
   sched::set_win_last_error(122);
   cap
  }
  Err(e)=>{sched::set_win_last_error(e);0}
 }
}

fn get_current_directory(p:&process::Process,cap:u32,ptr:u32,wide:bool)->u32 {
 let cwd=p.windows32.lock().as_ref().map_or_else(||String::from("/"),|st|st.cwd.clone());
 let win=to_win(&cwd);
 match write_win_str(p,ptr,cap,&win,wide) {
  Ok(n)=>{if cap>n{sched::set_win_last_error(0);}n}
  Err(e)=>{sched::set_win_last_error(e);0}
 }
}

fn set_current_directory(p:&process::Process,ptr:u32,wide:bool)->u32 {
 let Some(raw)=read_cstr(p,ptr,wide) else{sched::set_win_last_error(87);return 0};
 if raw.is_empty(){sched::set_win_last_error(3);return 0}
 let path=win_path(p,&raw);
 match crate::fs::lookup(&path) {
  Ok(n) if n.is_dir()=>{
   if crate::fs::access(&path,p.uid,p.gid,1).is_err(){sched::set_win_last_error(5);return 0}
   if let Some(st)=p.windows32.lock().as_mut(){st.cwd=path;}
   sched::set_win_last_error(0);
   1
  }
  _=>{sched::set_win_last_error(3);0}
 }
}

fn create_mutex(p:&process::Process,attrs:u32,initial:u32,name_ptr:u32)->u32 {
 if attrs!=0||name_ptr!=0{sched::set_win_last_error(120);return 0}
 let tid=sched::current_tid();
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 if st.handles.len()+st.events.len()+st.mutexes.len()+st.semaphores.len()>=1024{sched::set_win_last_error(8);return 0}
 let Some(next)=st.next_handle.checked_add(1) else{sched::set_win_last_error(8);return 0};
 let h=st.next_handle;
 st.next_handle=next;
 let init=initial!=0;
 st.mutexes.insert(h,crate::win_critical::WindowsMutex::new(if init{Some(tid)}else{None}));
 sched::set_win_last_error(0);
 h
}

fn release_mutex(p:&process::Process,h:u32)->u32 {
 let tid=sched::current_tid();
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 let Some(mutex)=st.mutexes.get_mut(&h) else{sched::set_win_last_error(6);return 0};
 if !mutex.release(tid){sched::set_win_last_error(288);return 0}
 sched::set_win_last_error(0);
 1
}

fn create_semaphore(p:&process::Process,attrs:u32,initial:u32,max:u32,name_ptr:u32)->u32 {
 if attrs!=0||name_ptr!=0{sched::set_win_last_error(120);return 0}
 let (initial,max)=(initial as i32,max as i32);
 if initial<0||max<=0||initial>max{sched::set_win_last_error(87);return 0}
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 if st.handles.len()+st.events.len()+st.mutexes.len()+st.semaphores.len()>=1024{sched::set_win_last_error(8);return 0}
 let Some(next)=st.next_handle.checked_add(1) else{sched::set_win_last_error(8);return 0};
 let h=st.next_handle;
 st.next_handle=next;
 st.semaphores.insert(h,(initial as u32,max as u32));
 sched::set_win_last_error(0);
 h
}

fn release_semaphore(p:&process::Process,h:u32,release:u32,prev_ptr:u32)->u32 {
 let release=release as i32;
 if release<=0{sched::set_win_last_error(87);return 0}
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 let Some((count,max))=st.semaphores.get_mut(&h) else{sched::set_win_last_error(6);return 0};
 let Some(next)=count.checked_add(release as u32).filter(|n|*n<=*max) else{sched::set_win_last_error(298);return 0};
 if prev_ptr!=0&&!p.space.lock().copy_out(prev_ptr as u64,&count.to_le_bytes()){sched::set_win_last_error(998);return 0}
 *count=next;
 sched::set_win_last_error(0);
 1
}

fn interlocked_add(p:&process::Process,ptr:u32,delta:i32)->u32 {
 if ptr==0{sched::set_win_last_error(998);return 0}
 let mut sp=p.space.lock();
 let mut b=[0u8;4];
 if !sp.copy_in(ptr as u64,&mut b){sched::set_win_last_error(998);return 0}
 let next=i32::from_le_bytes(b).wrapping_add(delta);
 if !sp.copy_out(ptr as u64,&next.to_le_bytes()){sched::set_win_last_error(998);return 0}
 next as u32
}

fn interlocked_exchange(p:&process::Process,ptr:u32,val:i32)->u32 {
 if ptr==0{sched::set_win_last_error(998);return 0}
 let mut sp=p.space.lock();
 let mut b=[0u8;4];
 if !sp.copy_in(ptr as u64,&mut b){sched::set_win_last_error(998);return 0}
 if !sp.copy_out(ptr as u64,&val.to_le_bytes()){sched::set_win_last_error(998);return 0}
 u32::from_le_bytes(b)
}

fn sync_last_error32(p:&process::Process,teb:u64)->Result<(),i64> {
 if !p.space.lock().copy_out(teb+0x34,&sched::win_last_error().to_le_bytes()){return Err(-14)}
 Ok(())
}

fn run_cont32(p:&process::Process,f:&mut TrapFrame,teb:u64,mut c:Cont32)->Result<u64,i64> {
 loop {
  let Some((proc_,args))=c.steps.pop_front() else{return finish_cont32(p,f,teb,c)};
  if proc_==0{continue}
  let tid=sched::current_tid();
  {
   let g=p.windows32.lock();
   let st=g.as_ref().ok_or(BAD)?;
   if st.conts.get(&tid).map_or(0,|v|v.len())>=64{return Err(BAD)}
  }
  if !p.space.lock().vmas.values().any(|v|v.start<=proc_ as u64&&(proc_ as u64)<v.end&&v.prot&PROT_X!=0){return Err(BAD)}
  let sp=(c.ret_rsp.checked_sub(0x20).ok_or(-14)?)&!0xF;
  let mut frame=[0u8;20];
  put(&mut frame,0,STUB+0xff20)?;
  for (i,&v) in args.iter().enumerate(){put(&mut frame,4+i*4,v)?;}
  if !p.space.lock().copy_out(sp as u64,&frame){return Err(-14)}
  f.rsp=sp as u64;f.rip=proc_ as u64;
  p.windows32.lock().as_mut().ok_or(BAD)?.conts.entry(tid).or_default().push(c);
  sync_last_error32(p,teb)?;
  return Ok(0);
 }
}

fn finish_cont32(p:&process::Process,f:&mut TrapFrame,teb:u64,c:Cont32)->Result<u64,i64> {
 let v=match c.finish {
  Finish32::Last=>c.last,
  Finish32::Value(v)=>v,
  Finish32::Create{hwnd,cs}=>{
   if cs!=0{let _=release(p,cs,true);}
   if c.last as i32==-1 {
    if let Some(st)=p.windows32.lock().as_mut(){st.gui.remove(&[hwnd]);}
    sched::set_win_last_error(1400);
    0
   } else {
    if let Some(st)=p.windows32.lock().as_mut(){
     if let Some(x)=st.gui.wins.get(&hwnd){let lp=g::make_lparam(x.w,x.h);st.gui.post(Msg{hwnd,message:g::WM_SIZE,lparam:lp,..Msg::default()});}
    }
    present32(p);
    hwnd as u32
   }
  }
  Finish32::Destroy(list)=>{
   if let Some(st)=p.windows32.lock().as_mut(){
    for h in &list{st.dialog_results.remove(h);}
    st.gui.remove(&list);
    crate::win_user::publish32(p.pid,&mut st.gui);
   }
   1
  }
 };
 f.rsp=c.ret_rsp as u64;f.rip=c.ret_rip as u64;
 sync_last_error32(p,teb)?;
 Ok(v as u64)
}

fn gui_callback_return(p:&process::Process,f:&mut TrapFrame,teb:u64)->Result<u64,i64> {
 if f.rip!=(STUB+0xff29) as u64{return Err(BAD)}
 let tid=sched::current_tid();
 let mut c=p.windows32.lock().as_mut().and_then(|st|st.conts.get_mut(&tid)?.pop()).ok_or(BAD)?;
 c.last=f.rdx as u32;
 run_cont32(p,f,teb,c)
}

fn gui_ensure_builtins(gui:&mut g::Session) {
 for n in ["button","static","edit","#32770"] {
  if gui.class(n).is_none(){let _=gui.register_class(Class{name:String::from(n),wndproc:0,style:0,background:16,extra:0});}
 }
}

fn gui_class_name(p:&process::Process,ptr:u32,wide:bool)->Option<String> {
 if ptr==0{return None}
 if ptr<0x10000{Some(alloc::format!("#{}",ptr))}else{read_cstr(p,ptr,wide)}
}

fn gui_encode_msg32(m:&Msg)->[u8;28] {
 let mut b=[0u8;28];
 b[0..4].copy_from_slice(&(m.hwnd as u32).to_le_bytes());
 b[4..8].copy_from_slice(&m.message.to_le_bytes());
 b[8..12].copy_from_slice(&(m.wparam as u32).to_le_bytes());
 b[12..16].copy_from_slice(&(m.lparam as u32).to_le_bytes());
 b[16..20].copy_from_slice(&m.time.to_le_bytes());
 b[20..24].copy_from_slice(&m.x.to_le_bytes());
 b[24..28].copy_from_slice(&m.y.to_le_bytes());
 b
}

fn gui_decode_msg32(b:&[u8;28])->Msg {
 let d=|o:usize|u32::from_le_bytes(b[o..o+4].try_into().unwrap());
 Msg{hwnd:d(0) as u64,message:d(4),wparam:d(8) as u64,lparam:d(12) as u64,time:d(16),x:d(20) as i32,y:d(24) as i32}
}

fn gui_read_str_len(p:&process::Process,ptr:u32,len:i32,wide:bool)->Option<String> {
 if ptr==0{return Some(String::new())}
 if len<0{return read_cstr(p,ptr,wide)}
 let n=(len as usize).min(65536);
 if wide {
  let bytes=crate::syscall::copy_in(p,ptr as u64,(n*2) as u64).ok()?;
  let units:Vec<u16>=bytes.chunks_exact(2).map(|c|u16::from_le_bytes([c[0],c[1]])).collect();
  Some(String::from_utf16_lossy(&units))
 } else {
  let bytes=crate::syscall::copy_in(p,ptr as u64,n as u64).ok()?;
  Some(String::from_utf8_lossy(&bytes).into_owned())
 }
}

fn gui_font_px(gui:&g::Session,hdc:u64)->i32 {
 let f=gui.dcs.get(&hdc).map(|d|d.font).unwrap_or(0);
 match gui.object(f) {
  Some(Obj::Font{height}) if height!=0=>(height.unsigned_abs() as i32*if height<0{1}else{4}/if height<0{1}else{5}).clamp(7,96),
  _=>13,
 }
}

fn gui_message_box(p:&process::Process,text_ptr:u32,caption_ptr:u32,kind:u32,wide:bool)->u32 {
 let text=if text_ptr==0{String::new()}else{read_cstr(p,text_ptr,wide).unwrap_or_default()};
 let caption=if caption_ptr==0{String::from("Error")}else{read_cstr(p,caption_ptr,wide).unwrap_or_else(||String::from("Error"))};
 let ret=match kind&0xF{1=>1,3|4=>6,_=>1};
 crate::kprintln!("HKOS_WIN_MSGBOX pid={} caption=\"{}\" text=\"{}\"",p.pid,caption,text.replace('\n'," "));
 let line=alloc::format!("[{}] {}\n",caption,text);
 crate::console::user_write(line.as_bytes());
 ret
}

fn gui_register_class_ex(p:&process::Process,ptr:u32,wide:bool)->u32 {
 if ptr==0{sched::set_win_last_error(87);return 0}
 let mut b=[0u8;48];
 if !p.space.lock().copy_in(ptr as u64,&mut b){sched::set_win_last_error(998);return 0}
 let cb=u32::from_le_bytes(b[0..4].try_into().unwrap());
 if cb!=0&&cb!=48{sched::set_win_last_error(87);return 0}
 let style=u32::from_le_bytes(b[4..8].try_into().unwrap());
 let wndproc=u32::from_le_bytes(b[8..12].try_into().unwrap());
 let wnd_extra=u32::from_le_bytes(b[16..20].try_into().unwrap());
 let bg=u32::from_le_bytes(b[32..36].try_into().unwrap());
 let cls_ptr=u32::from_le_bytes(b[40..44].try_into().unwrap());
 let Some(name)=gui_class_name(p,cls_ptr,wide) else{sched::set_win_last_error(87);return 0};
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 let c=Class{name,wndproc:wndproc as u64,style,background:bg as u64,extra:wnd_extra};
 match st.gui.register_class(c.clone()) {
  Ok(atom)=>{st.gui.classes.insert(alloc::format!("#{}",atom),c);sched::set_win_last_error(0);atom as u32}
  Err(_)=>{sched::set_win_last_error(1410);0}
 }
}

fn gui_create_window_ex(p:&process::Process,f:&mut TrapFrame,teb:u64,ex:u32,cls_ptr:u32,title_ptr:u32,style:u32,xywh:[u32;4],parent:u32,menu:u32,param:u32,wide:bool)->Result<u64,i64> {
 let Some(cls)=gui_class_name(p,cls_ptr,wide) else{sched::set_win_last_error(87);sync_last_error32(p,teb)?;return Ok(0)};
 let title=if title_ptr==0{String::new()}else{read_cstr(p,title_ptr,wide).unwrap_or_default()};
 let (hwnd,proc_,base,dims)={
  let mut g=p.windows32.lock();
  let st=g.as_mut().ok_or(BAD)?;
  gui_ensure_builtins(&mut st.gui);
  let id=if style&g::WS_CHILD!=0{menu as u64}else{0};
  let parent_id=if style&g::WS_CHILD!=0{parent as u64}else{0};
  let hwnd=match st.gui.create(&cls,&title,style,ex,xywh[0] as i32,xywh[1] as i32,xywh[2] as i32,xywh[3] as i32,parent_id,id) {
   Ok(h)=>h,
   Err(g::GuiError::NoClass)=>{sched::set_win_last_error(1407);drop(g);sync_last_error32(p,teb)?;return Ok(0)}
   Err(_)=>{sched::set_win_last_error(8);drop(g);sync_last_error32(p,teb)?;return Ok(0)}
  };
  if style&g::WS_CHILD==0 && parent!=0 {let _=st.gui.set_owner(hwnd,parent as u64);}
  let w=st.gui.wins.get(&hwnd).ok_or(BAD)?;
  (hwnd,w.wndproc as u32,st.base,(w.w,w.h,w.x,w.y))
 };
 if style&g::WS_CHILD==0 {crate::kprintln!("HKOS_WIN_WINDOW pid={} hwnd={:#x} abi=PE32",p.pid,hwnd);}
 if proc_==0 {
  if let Some(st)=p.windows32.lock().as_mut(){
   let lp=g::make_lparam(dims.0,dims.1);
   st.gui.post(Msg{hwnd,message:g::WM_SIZE,lparam:lp,..Msg::default()});
  }
  present32(p);
  sync_last_error32(p,teb)?;
  return Ok(hwnd as u32 as u64);
 }
 let cs=allocate(p,48,PROT_R|PROT_W,true);
 if cs==0 {
  if let Some(st)=p.windows32.lock().as_mut(){st.gui.remove(&[hwnd]);}
  sched::set_win_last_error(8);
  sync_last_error32(p,teb)?;
  return Ok(0);
 }
 let mut b=[0u8;48];
 for (off,val) in [(0,param),(4,base),(8,menu),(12,parent),(16,dims.1 as u32),(20,dims.0 as u32),(24,dims.3 as u32),(28,dims.2 as u32),(32,style),(36,title_ptr),(40,cls_ptr),(44,ex)] {
  put(&mut b,off,val)?;
 }
 if !p.space.lock().copy_out(cs as u64,&b) {
  let _=release(p,cs,true);
  if let Some(st)=p.windows32.lock().as_mut(){st.gui.remove(&[hwnd]);}
  return Err(-14);
 }
 let c=Cont32{ret_rsp:f.rsp as u32,ret_rip:f.rip as u32,steps:VecDeque::from([(proc_,[hwnd as u32,g::WM_CREATE,0,cs])]),finish:Finish32::Create{hwnd,cs},last:0};
 run_cont32(p,f,teb,c)
}

fn present32(p: &process::Process) {
 if let Some(st) = p.windows32.lock().as_mut() {
  crate::win_user::publish32(p.pid, &mut st.gui);
 }
}

fn gui_show_window(p:&process::Process,hwnd:u32,cmd:u32)->u32 {
 let now=crate::time::uptime_ms() as u32;
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 st.gui.show_window(hwnd as u64,cmd,now).unwrap_or(false) as u32
}

fn gui_update_window(p:&process::Process,f:&mut TrapFrame,teb:u64,hwnd:u32)->Result<u64,i64> {
 let info=p.windows32.lock().as_ref().and_then(|st|st.gui.wins.get(&(hwnd as u64)).map(|x|(x.invalid&&x.visible,x.wndproc as u32)));
 match info {
  None=>{sched::set_win_last_error(1400);sync_last_error32(p,teb)?;Ok(0)}
  Some((false,_))=>{sync_last_error32(p,teb)?;Ok(1)}
  Some((true,0))=>{let painted=p.windows32.lock().as_mut().and_then(|st|{let(hdc,_)=st.gui.begin_paint(hwnd as u64)?;Some(st.gui.end_paint(hwnd as u64,hdc))}).unwrap_or(false);if painted{present32(p);sync_last_error32(p,teb)?;Ok(1)}else{sched::set_win_last_error(1400);sync_last_error32(p,teb)?;Ok(0)}}
  Some((true,proc_))=>{let c=Cont32{ret_rsp:f.rsp as u32,ret_rip:f.rip as u32,steps:VecDeque::from([(proc_,[hwnd,g::WM_PAINT,0,0])]),finish:Finish32::Value(1),last:0};run_cont32(p,f,teb,c)}
 }
}

fn gui_destroy_window(p:&process::Process,f:&mut TrapFrame,teb:u64,hwnd:u32)->Result<u64,i64> {
 let (order,steps)={
  let mut g=p.windows32.lock();
  let st=g.as_mut().ok_or(BAD)?;
  let order=st.gui.destroy_order(hwnd as u64);
  if order.is_empty(){sched::set_win_last_error(1400);drop(g);sync_last_error32(p,teb)?;return Ok(0)}
  let mut steps=VecDeque::new();
  for &h in &order {
   if let Some(x)=st.gui.wins.get_mut(&h) {
    x.visible=false;
    if x.wndproc!=0{steps.push_back((x.wndproc as u32,[h as u32,g::WM_DESTROY,0,0]));}
   }
  }
  (order,steps)
 };
 let c=Cont32{ret_rsp:f.rsp as u32,ret_rip:f.rip as u32,steps,finish:Finish32::Destroy(order),last:0};
 run_cont32(p,f,teb,c)
}

fn gui_def_window_proc(p:&process::Process,f:&mut TrapFrame,teb:u64,hwnd:u32,msg:u32,_wp:u32,lp:u32,wide:bool)->Result<u64,i64> {
 match msg {
  g::WM_CLOSE=>gui_destroy_window(p,f,teb,hwnd),
  g::WM_PAINT=>{if let Some(st)=p.windows32.lock().as_mut(){st.gui.begin_paint(hwnd as u64);}sync_last_error32(p,teb)?;Ok(0)}
  g::WM_ERASEBKGND|g::WM_NCCREATE=>{sync_last_error32(p,teb)?;Ok(1)}
  g::WM_SETTEXT=>{
   let t=if lp==0{String::new()}else{read_cstr(p,lp,wide).unwrap_or_default()};
   if let Some(st)=p.windows32.lock().as_mut(){if let Some(x)=st.gui.wins.get_mut(&(hwnd as u64)){x.title=t;x.generation+=1;}}
   sync_last_error32(p,teb)?;Ok(1)
  }
  _=>{sync_last_error32(p,teb)?;Ok(0)}
 }
}

fn gui_get_peek_message(p:&process::Process,msg_ptr:u32,hf:u32,lo:u32,hi:u32,peek_flags:Option<u32>)->u32 {
 if msg_ptr==0{sched::set_win_last_error(87);return 0}
 let peek=peek_flags.is_some();
 let remove=peek_flags.is_none_or(|fl|fl&1!=0);
 let mut first = true;
 loop {
  let now=crate::time::uptime_ms() as u32;
  let m={
   let mut g=p.windows32.lock();
   let Some(st)=g.as_mut() else{return 0};
   // Flush GDI once on entry, then only after desktop events while blocked.
   let received = crate::win_user::drain32(p.pid, &mut st.gui, &mut st.modifiers);
   if first || received { crate::win_user::publish32(p.pid, &mut st.gui); }
   first = false;
   let t=crate::time::uptime_ms();
   let due:Vec<((u64,u64),u64)>=st.gui.timers.iter().filter(|(_,v)|v.1<=t).map(|(k,v)|(*k,v.2)).collect();
   for ((h,id),proc_) in due {
    if let Some(v)=st.gui.timers.get_mut(&(h,id)){v.1=t+v.0;}
    if !st.gui.queue.iter().any(|m|m.message==g::WM_TIMER&&m.hwnd==h&&m.wparam==id){st.gui.post(Msg{hwnd:h,message:g::WM_TIMER,wparam:id,lparam:proc_,time:now,..Msg::default()});}
   }
   st.gui.next((hf as u64,lo,hi),remove,now)
  };
  if let Some(m)=m {
   let b=gui_encode_msg32(&m);
   if !p.space.lock().copy_out(msg_ptr as u64,&b){sched::set_win_last_error(998);return 0}
   return if peek{1}else{(m.message!=g::WM_QUIT) as u32};
  }
  if peek||sched::current_killed(){return 0}
  sched::sleep_ms(15);
 }
}

fn gui_translate_message(p:&process::Process,msg_ptr:u32)->u32 {
 if msg_ptr==0{return 0}
 let mut b=[0u8;28];
 if !p.space.lock().copy_in(msg_ptr as u64,&mut b){return 0}
 let m=gui_decode_msg32(&b);
 if m.message!=g::WM_KEYDOWN{return 0}
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 let ch=if st.gui.chars.front().is_some_and(|c|c.0==m.wparam as u32){st.gui.chars.pop_front().map(|c|c.1)}else{None};
 if let Some(ch)=ch{st.gui.queue.push_front(Msg{hwnd:m.hwnd,message:g::WM_CHAR,wparam:ch as u64,lparam:1,time:m.time,..Msg::default()});1}else{0}
}

fn gui_dispatch_message(p:&process::Process,f:&mut TrapFrame,teb:u64,msg_ptr:u32,wide:bool)->Result<u64,i64> {
 if msg_ptr==0{sync_last_error32(p,teb)?;return Ok(0)}
 let mut b=[0u8;28];
 if !p.space.lock().copy_in(msg_ptr as u64,&mut b){return Err(-14)}
 let m=gui_decode_msg32(&b);
 if m.message==g::WM_TIMER&&m.lparam!=0 {
  let c=Cont32{ret_rsp:f.rsp as u32,ret_rip:f.rip as u32,steps:VecDeque::from([(m.lparam as u32,[m.hwnd as u32,g::WM_TIMER,m.wparam as u32,crate::time::uptime_ms() as u32])]),finish:Finish32::Value(0),last:0};
  return run_cont32(p,f,teb,c);
 }
 if m.hwnd==0{sync_last_error32(p,teb)?;return Ok(0)}
 let proc_=p.windows32.lock().as_ref().and_then(|st|st.gui.wins.get(&m.hwnd).map(|x|x.wndproc as u32));
 match proc_ {
  None=>{sched::set_win_last_error(1400);sync_last_error32(p,teb)?;Ok(0)}
  Some(0)=>gui_def_window_proc(p,f,teb,m.hwnd as u32,m.message,m.wparam as u32,m.lparam as u32,wide),
  Some(proc_)=>{let c=Cont32{ret_rsp:f.rsp as u32,ret_rip:f.rip as u32,steps:VecDeque::from([(proc_,[m.hwnd as u32,m.message,m.wparam as u32,m.lparam as u32])]),finish:Finish32::Last,last:0};run_cont32(p,f,teb,c)}
 }
}

fn gui_begin_paint(p:&process::Process,hwnd:u32,ps_ptr:u32)->u32 {
 if ps_ptr==0{sched::set_win_last_error(87);return 0}
 let r={
  let mut g=p.windows32.lock();
  let Some(st)=g.as_mut() else{return 0};
  let r=st.gui.begin_paint(hwnd as u64);
  (r,st.gui.wins.get(&(hwnd as u64)).map(|x|(x.w,x.h)))
 };
 let (Some((hdc,erase)),Some((ww,hh)))=r else{return 0};
 let mut b=[0u8;64];
 b[0..4].copy_from_slice(&(hdc as u32).to_le_bytes());
 b[4..8].copy_from_slice(&(erase as u32).to_le_bytes());
 b[16..20].copy_from_slice(&ww.to_le_bytes());
 b[20..24].copy_from_slice(&hh.to_le_bytes());
 if !p.space.lock().copy_out(ps_ptr as u64,&b){if let Some(st)=p.windows32.lock().as_mut(){st.gui.end_paint(hwnd as u64,hdc);}sched::set_win_last_error(998);return 0}
 hdc as u32
}

fn gui_end_paint(p:&process::Process,hwnd:u32,ps_ptr:u32)->u32 {
 if ps_ptr==0{sched::set_win_last_error(87);return 0}
 let mut b=[0u8;4];
 if !p.space.lock().copy_in(ps_ptr as u64,&mut b){sched::set_win_last_error(998);return 0}
 let hdc=u32::from_le_bytes(b) as u64;
 let ended=p.windows32.lock().as_mut().is_some_and(|st|st.gui.end_paint(hwnd as u64,hdc));
 if ended{present32(p);1}else{sched::set_win_last_error(6);0}
}

fn gui_get_dc(p:&process::Process,hwnd:u32)->u32 {
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 let h=if hwnd==0{st.gui.shown().next().map(|x|x.hwnd).unwrap_or(0)}else{hwnd as u64};
 st.gui.acquire_dc(h).unwrap_or(0) as u32
}

fn gui_release_dc(p:&process::Process,hwnd:u32,hdc:u32)->u32 {
 let released=p.windows32.lock().as_mut().is_some_and(|st|st.gui.release_dc(hwnd as u64,hdc as u64));
 if released{present32(p);1}else{sched::set_win_last_error(6);0}
}

fn gui_fill_rect(p:&process::Process,hdc:u32,rc_ptr:u32,hbr:u32)->u32 {
 if rc_ptr==0{return 0}
 let mut b=[0u8;16];
 if !p.space.lock().copy_in(rc_ptr as u64,&mut b){return 0}
 let v=|i:usize|i32::from_le_bytes(b[i*4..i*4+4].try_into().unwrap());
 let r=(v(0),v(1),v(2),v(3));
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 if st.gui.fill_rect(hdc as u64,r,hbr as u64){return 1}
 if let Some(color)=st.gui.brush_color(hbr as u64) {
  if let Some(mdc)=st.mem_dcs.get(&hdc) {
   let bmp_h=mdc.bitmap;
   if let Some(bmp)=st.bitmaps.get_mut(&bmp_h) {
    g::fill(&mut bmp.pixels,bmp.w,bmp.h,r.0,r.1,r.2-r.0,r.3-r.1,color);
    return 1
   }
  }
 }
 0
}

fn gui_text_out(p:&process::Process,hdc:u32,x:i32,y:i32,ptr:u32,len:i32,wide:bool)->u32 {
 let Some(t)=gui_read_str_len(p,ptr,len,wide) else{return 0};
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 if let Some(dc)=st.gui.dcs.get(&(hdc as u64)).cloned() {
  let size=gui_font_px(&st.gui,hdc as u64);
  let (tw,th)=(tx::measure(&t,Face::Regular,size),tx::line_h(Face::Regular,size));
  let Some(win)=st.gui.wins.get_mut(&dc.hwnd) else{return 0};
  let mut c=Canvas::new(0,0);c.buf=core::mem::take(&mut win.surface);c.w=win.w as usize;c.h=win.h as usize;c.reset_clip();
  if dc.opaque{c.fill(x,y,tw,th,dc.bk);}
  tx::draw(&mut c,x,y,&t,Face::Regular,size,dc.text);
  win.surface=core::mem::take(&mut c.buf);win.generation+=1;
  st.gui.record_damage(dc.hwnd,(x,y,tw,th));
  return 1
 }
 if let Some(mdc)=st.mem_dcs.get(&hdc) {
  let (bmp_h,text,bk,opaque,font)=(mdc.bitmap,mdc.text,mdc.bk,mdc.opaque,mdc.font);
  let size=match st.gui.object(font){Some(Obj::Font{height}) if height!=0=>(height.unsigned_abs() as i32*if height<0{1}else{4}/if height<0{1}else{5}).clamp(7,96),_=>13};
  let (tw,th)=(tx::measure(&t,Face::Regular,size),tx::line_h(Face::Regular,size));
  if let Some(bmp)=st.bitmaps.get_mut(&bmp_h) {
   let mut c=Canvas::new(0,0);c.buf=core::mem::take(&mut bmp.pixels);c.w=bmp.w as usize;c.h=bmp.h as usize;c.reset_clip();
   if opaque{c.fill(x,y,tw,th,bk);}
   tx::draw(&mut c,x,y,&t,Face::Regular,size,text);
   bmp.pixels=core::mem::take(&mut c.buf);
   return 1
  }
 }
 0
}

fn gui_get_system_metrics(idx:u32)->u32 {
 let (sw,sh)=crate::ui::fb::size().unwrap_or((1024,768));
 match idx {0|16=>sw as u32,1=>sh as u32,17=>(sh as u32).saturating_sub(48),4=>34,5|6|32|33=>1,11|12=>32,49|50=>16,_=>0}
}

fn window_screen_rect(st:&State,hwnd:u32)->Option<[i32;4]> {
 let win=st.gui.wins.get(&(hwnd as u64))?;
 let mut sx=win.x;
 let mut sy=win.y;
 let mut cur=win.parent;
 for _ in 0..64 {
  if cur==0{break}
  let Some(pw)=st.gui.wins.get(&cur) else{break};
  sx=sx.saturating_add(pw.x);
  sy=sy.saturating_add(pw.y);
  cur=pw.parent;
 }
 Some([sx,sy,sx.saturating_add(win.w),sy.saturating_add(win.h)])
}

fn gui_get_rect(p:&process::Process,hwnd:u32,rc_ptr:u32,client:bool)->u32 {
 if rc_ptr==0{sched::set_win_last_error(87);return 0}
 let rect={
  let g=p.windows32.lock();
  let Some(st)=g.as_ref() else{return 0};
  if client {
   let Some(win)=st.gui.wins.get(&(hwnd as u64)) else{sched::set_win_last_error(1400);return 0};
   [0i32,0,win.w,win.h]
  } else {
   let Some(r)=window_screen_rect(st,hwnd) else{sched::set_win_last_error(1400);return 0};
   r
  }
 };
 let mut b=[0u8;16];
 for (i,v) in rect.into_iter().enumerate(){b[i*4..i*4+4].copy_from_slice(&v.to_le_bytes());}
 if !p.space.lock().copy_out(rc_ptr as u64,&b){sched::set_win_last_error(998);return 0}
 sched::set_win_last_error(0);1
}

fn gui_invalidate_rect(p:&process::Process,hwnd:u32,rc_ptr:u32,erase:u32)->u32 {
 let rect=if rc_ptr!=0 {
  let mut b=[0u8;16];
  if !p.space.lock().copy_in(rc_ptr as u64,&mut b){sched::set_win_last_error(998);return 0}
  let v=|i:usize|i32::from_le_bytes(b[i*4..i*4+4].try_into().unwrap());
  Some((v(0),v(1),v(2),v(3)))
 } else { None };
 let ok=p.windows32.lock().as_mut().is_some_and(|st|st.gui.invalidate_rect(hwnd as u64,rect,erase!=0));
 if ok{sched::set_win_last_error(0);1}else{sched::set_win_last_error(1400);0}
}

fn gui_set_layered_attrs(p:&process::Process,hwnd:u32,cr_key:u32,alpha:u32,flags:u32)->u32 {
 let ok=p.windows32.lock().as_mut().is_some_and(|st|st.gui.set_layered_attributes(hwnd as u64,g::colorref(cr_key),alpha as u8,flags));
 if ok{sched::set_win_last_error(0);1}else{sched::set_win_last_error(1400);0}
}

fn gui_get_layered_attrs(p:&process::Process,hwnd:u32,key_out:u32,alpha_out:u32,flags_out:u32)->u32 {
 let Some(attrs)=p.windows32.lock().as_ref().and_then(|st|st.gui.layered_attributes(hwnd as u64)) else{sched::set_win_last_error(1400);return 0};
 let mut sp=p.space.lock();
 if key_out!=0 && !sp.copy_out(key_out as u64,&g::colorref(attrs.color_key).to_le_bytes()){sched::set_win_last_error(998);return 0}
 if alpha_out!=0 && !sp.copy_out(alpha_out as u64,&[attrs.alpha]){sched::set_win_last_error(998);return 0}
 if flags_out!=0 && !sp.copy_out(flags_out as u64,&attrs.flags.to_le_bytes()){sched::set_win_last_error(998);return 0}
 sched::set_win_last_error(0);1
}

fn gui_set_focus(p:&process::Process,hwnd:u32)->u32 {
 let now=crate::time::uptime_ms() as u32;
 p.windows32.lock().as_mut().map_or(0,|st|st.gui.set_focus(hwnd as u64,now) as u32)
}

fn gui_get_focus(p:&process::Process)->u32 {
 p.windows32.lock().as_ref().map_or(0,|st|st.gui.focus as u32)
}

fn gui_enable_window(p:&process::Process,hwnd:u32,enable:u32)->u32 {
 p.windows32.lock().as_mut().and_then(|st|st.gui.wins.get_mut(&(hwnd as u64)).map(|v|{
  let was_disabled=v.style&g::WS_DISABLED!=0;
  if enable==0{v.style|=g::WS_DISABLED}else{v.style&=!g::WS_DISABLED}
  v.invalid=true;
  was_disabled as u32
 })).unwrap_or(0)
}

fn gui_is_window(p:&process::Process,hwnd:u32)->u32 {
 p.windows32.lock().as_ref().is_some_and(|st|st.gui.wins.contains_key(&(hwnd as u64))) as u32
}

fn gui_is_window_visible(p:&process::Process,hwnd:u32)->u32 {
 p.windows32.lock().as_ref().and_then(|st|st.gui.wins.get(&(hwnd as u64))).is_some_and(|w|w.visible) as u32
}

fn gui_is_window_enabled(p:&process::Process,hwnd:u32)->u32 {
 p.windows32.lock().as_ref().and_then(|st|st.gui.wins.get(&(hwnd as u64))).is_some_and(|w|w.style&g::WS_DISABLED==0) as u32
}

fn gui_get_parent(p:&process::Process,hwnd:u32)->u32 {
 p.windows32.lock().as_ref().and_then(|st|st.gui.wins.get(&(hwnd as u64)).map(|w|if w.parent!=0{w.parent}else{st.gui.owner_of(w.hwnd).unwrap_or(0)})).unwrap_or(0) as u32
}

fn gui_set_window_text(p:&process::Process,hwnd:u32,ptr:u32,wide:bool)->u32 {
 let t=if ptr==0{String::new()}else{read_cstr(p,ptr,wide).unwrap_or_default()};
 let ok=p.windows32.lock().as_mut().and_then(|st|st.gui.wins.get_mut(&(hwnd as u64)).map(|w|{w.title=t;w.generation+=1;})).is_some();
 if ok{sched::set_win_last_error(0);1}else{sched::set_win_last_error(1400);0}
}

fn gui_get_window_text(p:&process::Process,hwnd:u32,ptr:u32,cap:i32,wide:bool)->u32 {
 if ptr==0||cap<=0{return 0}
 let Some(t)=p.windows32.lock().as_ref().and_then(|st|st.gui.wins.get(&(hwnd as u64)).map(|w|w.title.clone())) else{sched::set_win_last_error(1400);return 0};
 match write_win_str(p,ptr,cap as u32,&t,wide) { Ok(n)=>{sched::set_win_last_error(0);n} Err(e)=>{sched::set_win_last_error(e);0} }
}

fn gui_draw_text(p:&process::Process,hdc:u32,ptr:u32,len:i32,rc_ptr:u32,format:u32,wide:bool)->u32 {
 const DT_CENTER:u32=0x0001;
 const DT_RIGHT:u32=0x0002;
 const DT_VCENTER:u32=0x0004;
 const DT_BOTTOM:u32=0x0008;
 const DT_SINGLELINE:u32=0x0020;
 const DT_CALCRECT:u32=0x0400;
 if rc_ptr==0{sched::set_win_last_error(87);return 0}
 let mut rb=[0u8;16];
 if !p.space.lock().copy_in(rc_ptr as u64,&mut rb){sched::set_win_last_error(998);return 0}
 let rv=|i:usize|i32::from_le_bytes(rb[i*4..i*4+4].try_into().unwrap());
 let (left,top,right,bottom)=(rv(0),rv(1),rv(2),rv(3));
 let Some(raw)=gui_read_str_len(p,ptr,len,wide) else{sched::set_win_last_error(87);return 0};
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 if !st.gui.dcs.contains_key(&(hdc as u64)){sched::set_win_last_error(6);return 0}
 let size=gui_font_px(&st.gui,hdc as u64);
 let lh=tx::line_h(Face::Regular,size).max(1);
 let lines:Vec<&str>=if format&DT_SINGLELINE!=0{vec![raw.as_str()]}else{raw.split('\n').map(|s|s.trim_end_matches('\r')).collect()};
 let max_w=lines.iter().map(|l|tx::measure(l,Face::Regular,size)).max().unwrap_or(0);
 let total_h=(lines.len() as i32).saturating_mul(lh);
 if format&DT_CALCRECT!=0 {
  let new_r=left.saturating_add(max_w);
  let new_b=top.saturating_add(total_h);
  rb[8..12].copy_from_slice(&new_r.to_le_bytes());
  rb[12..16].copy_from_slice(&new_b.to_le_bytes());
  drop(g);
  if !p.space.lock().copy_out(rc_ptr as u64,&rb){sched::set_win_last_error(998);return 0}
  sched::set_win_last_error(0);
  return total_h.max(1) as u32
 }
 let Some(dc)=st.gui.dcs.get(&(hdc as u64)).cloned() else{return 0};
 let Some(win)=st.gui.wins.get_mut(&dc.hwnd) else{return 0};
 let mut cur_y=if format&DT_SINGLELINE!=0&&format&DT_VCENTER!=0{
  top.saturating_add((bottom.saturating_sub(top).saturating_sub(total_h))/2)
 }else if format&DT_SINGLELINE!=0&&format&DT_BOTTOM!=0{
  bottom.saturating_sub(total_h)
 }else{top};
 let mut c=Canvas::new(0,0);
 c.buf=core::mem::take(&mut win.surface);
 c.w=win.w as usize;
 c.h=win.h as usize;
 c.set_clip(left,top,right.saturating_sub(left).max(0),bottom.saturating_sub(top).max(0));
 for line in lines {
  let lw=tx::measure(line,Face::Regular,size);
  let x=if format&DT_CENTER!=0{
   left.saturating_add((right.saturating_sub(left).saturating_sub(lw))/2)
  }else if format&DT_RIGHT!=0{
   right.saturating_sub(lw)
  }else{left};
  if dc.opaque{c.fill(x,cur_y,lw,lh,dc.bk);}
  tx::draw(&mut c,x,cur_y,line,Face::Regular,size,dc.text);
  cur_y=cur_y.saturating_add(lh);
 }
 win.surface=core::mem::take(&mut c.buf);
 win.generation+=1;
 sched::set_win_last_error(0);
 total_h.max(1) as u32
}

fn gui_get_dlg_item(p:&process::Process,hdlg:u32,id:u32)->u32 {
 let g=p.windows32.lock();
 let Some(st)=g.as_ref() else{return 0};
 if let Some(w)=st.gui.wins.values().find(|w|w.parent==hdlg as u64&&w.id==id as u64) {
  sched::set_win_last_error(0);
  w.hwnd as u32
 } else {
  sched::set_win_last_error(1421);
  0
 }
}

fn gui_set_dlg_item_text(p:&process::Process,hdlg:u32,id:u32,ptr:u32,wide:bool)->u32 {
 let text=if ptr==0{String::new()}else{read_cstr(p,ptr,wide).unwrap_or_default()};
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 let Some(hwnd)=st.gui.wins.values().find(|w|w.parent==hdlg as u64&&w.id==id as u64).map(|w|w.hwnd) else{
  sched::set_win_last_error(1421);
  return 0
 };
 if let Some(w)=st.gui.wins.get_mut(&hwnd) {
  w.title=text;
  w.generation+=1;
  w.invalid=true;
 }
 sched::set_win_last_error(0);1
}

fn gui_end_dialog(p:&process::Process,hdlg:u32,result:u32)->u32 {
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 let Some(w)=st.gui.wins.get_mut(&(hdlg as u64)) else{
  sched::set_win_last_error(1400);
  return 0
 };
 w.visible=false;
 w.generation+=1;
 st.dialog_results.insert(hdlg as u64,result);
 sched::set_win_last_error(0);1
}

fn alloc_gdi_handle(st:&mut State)->Option<u32> {
 let h=st.next_gdi_handle;
 let next=h.checked_add(4).filter(|&v|v<0x4800_0000)?;
 st.next_gdi_handle=next;
 Some(h)
}

fn gui_move_window(p:&process::Process,hwnd:u32,x:i32,y:i32,w:i32,h:i32,repaint:u32)->u32 {
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 let Some(win)=st.gui.wins.get_mut(&(hwnd as u64)) else{sched::set_win_last_error(1400);return 0};
 let moved=win.x!=x||win.y!=y;
 win.x=x;win.y=y;win.generation+=1;
 let resized=st.gui.resize(hwnd as u64,w,h);
 if moved{st.gui.post(Msg{hwnd:hwnd as u64,message:g::WM_MOVE,lparam:g::make_lparam(x,y),..Msg::default()});}
 if resized{st.gui.post(Msg{hwnd:hwnd as u64,message:g::WM_SIZE,lparam:g::make_lparam(w,h),..Msg::default()});}
 crate::win_user::place32(p.pid,hwnd as u64,&st.gui,true,true);
 if repaint!=0{st.gui.invalidate(hwnd as u64,true);}
 sched::set_win_last_error(0);1
}

fn gui_set_window_pos(p:&process::Process,hwnd:u32,_insert_after:u32,x:i32,y:i32,cx:i32,cy:i32,flags:u32)->u32 {
 const SWP_NOSIZE:u32=0x0001;
 const SWP_NOMOVE:u32=0x0002;
 const SWP_SHOWWINDOW:u32=0x0040;
 const SWP_HIDEWINDOW:u32=0x0080;
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 let Some(win)=st.gui.wins.get_mut(&(hwnd as u64)) else{sched::set_win_last_error(1400);return 0};
 let mut moved=false;
 if flags&SWP_NOMOVE==0{moved=win.x!=x||win.y!=y;win.x=x;win.y=y;}
 if flags&SWP_SHOWWINDOW!=0{win.visible=true;win.invalid=true;}
 if flags&SWP_HIDEWINDOW!=0{win.visible=false;}
 win.generation+=1;
 let resized=if flags&SWP_NOSIZE==0{st.gui.resize(hwnd as u64,cx,cy)}else{false};
 if moved{st.gui.post(Msg{hwnd:hwnd as u64,message:g::WM_MOVE,lparam:g::make_lparam(x,y),..Msg::default()});}
 if resized{st.gui.post(Msg{hwnd:hwnd as u64,message:g::WM_SIZE,lparam:g::make_lparam(cx,cy),..Msg::default()});}
 crate::win_user::place32(p.pid,hwnd as u64,&st.gui,flags&SWP_NOMOVE==0,flags&SWP_NOSIZE==0);
 sched::set_win_last_error(0);1
}

fn gui_post_message(p:&process::Process,hwnd:u32,msg:u32,wp:u32,lp:u32)->u32 {
 let now=crate::time::uptime_ms() as u32;
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 if hwnd==0xFFFF {
  let targets:Vec<u64>=st.gui.wins.keys().copied().collect();
  for h in targets{let _=st.gui.post(Msg{hwnd:h,message:msg,wparam:wp as u64,lparam:lp as u64,time:now,..Msg::default()});}
  sched::set_win_last_error(0);return 1
 }
 if hwnd!=0 && !st.gui.wins.contains_key(&(hwnd as u64)){sched::set_win_last_error(1400);return 0}
 let ok=st.gui.post(Msg{hwnd:hwnd as u64,message:msg,wparam:wp as u64,lparam:lp as u64,time:now,..Msg::default()});
 if ok{sched::set_win_last_error(0);1}else{sched::set_win_last_error(8);0}
}

fn gui_send_message(p:&process::Process,f:&mut TrapFrame,teb:u64,hwnd:u32,msg:u32,wp:u32,lp:u32,wide:bool)->Result<u64,i64> {
 let proc_=p.windows32.lock().as_ref().and_then(|st|st.gui.wins.get(&(hwnd as u64)).map(|w|w.wndproc as u32));
 match proc_ {
  None=>{sched::set_win_last_error(1400);sync_last_error32(p,teb)?;Ok(0)}
  Some(0)=>gui_def_window_proc(p,f,teb,hwnd,msg,wp,lp,wide),
  Some(proc_)=>{
   let c=Cont32{ret_rsp:f.rsp as u32,ret_rip:f.rip as u32,steps:VecDeque::from([(proc_,[hwnd,msg,wp,lp])]),finish:Finish32::Last,last:0};
   run_cont32(p,f,teb,c)
  }
 }
}

fn gdi_create_compatible_dc(p:&process::Process,hdc:u32)->u32 {
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 if hdc!=0 && !st.gui.dcs.contains_key(&(hdc as u64)) && !st.mem_dcs.contains_key(&hdc){sched::set_win_last_error(6);return 0}
 if st.mem_dcs.len()>=1024{sched::set_win_last_error(8);return 0}
 let Some(h)=alloc_gdi_handle(st) else{sched::set_win_last_error(8);return 0};
 st.mem_dcs.insert(h,MemDc32{w:1,h:1,bitmap:0,text:0,bk:0xFFFFFF,opaque:true,brush:g::STOCK_BASE,pen:g::STOCK_BASE|7,font:g::STOCK_BASE|13});
 sched::set_win_last_error(0);h
}

fn gdi_create_compatible_bitmap(p:&process::Process,hdc:u32,cx:i32,cy:i32)->u32 {
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 if !st.gui.dcs.contains_key(&(hdc as u64)) && !st.mem_dcs.contains_key(&hdc){sched::set_win_last_error(6);return 0}
 let (w,h)=(cx.max(1),cy.max(1));
 if w>g::MAX_DIM||h>g::MAX_DIM||st.bitmaps.len()>=1024{sched::set_win_last_error(87);return 0}
 let mut pixels=Vec::new();
 if pixels.try_reserve_exact((w*h) as usize).is_err(){sched::set_win_last_error(8);return 0}
 pixels.resize((w*h) as usize,0);
 let Some(hbmp)=alloc_gdi_handle(st) else{sched::set_win_last_error(8);return 0};
 st.bitmaps.insert(hbmp,Bitmap32{w,h,pixels});
 sched::set_win_last_error(0);hbmp
}

fn gdi_select_object(p:&process::Process,hdc:u32,obj:u32)->u32 {
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 if st.mem_dcs.contains_key(&hdc) {
  if let Some((bw,bh))=st.bitmaps.get(&obj).map(|b|(b.w,b.h)) {
   let mdc=st.mem_dcs.get_mut(&hdc).unwrap();
   mdc.w=bw;mdc.h=bh;
   let prev=core::mem::replace(&mut mdc.bitmap,obj);
   return if prev==0{1}else{prev}
  }
  if let Some(o)=st.gui.object(obj as u64) {
   let mdc=st.mem_dcs.get_mut(&hdc).unwrap();
   let slot=match o{Obj::Brush(_)|Obj::NullBrush=>&mut mdc.brush,Obj::Pen{..}=>&mut mdc.pen,Obj::Font{..}=>&mut mdc.font};
   return core::mem::replace(slot,obj as u64) as u32
  }
  return 0
 }
 st.gui.select(hdc as u64,obj as u64) as u32
}

fn blit_pixels(dst:&mut [u32],dw:i32,dh:i32,dx:i32,dy:i32,w:i32,h:i32,src:Option<(&[u32],i32,i32,i32,i32)>,pat:u32,rop:u32) {
 const SRCCOPY:u32=0x00CC_0020;
 const BLACKNESS:u32=0x0000_0042;
 const WHITENESS:u32=0x00FF_0062;
 const PATCOPY:u32=0x00F0_0021;
 const SRCINVERT:u32=0x0066_0046;
 const SRCPAINT:u32=0x00EE_0086;
 const SRCAND:u32=0x0088_00C6;
 if w<=0||h<=0||dw<=0||dh<=0{return}
 for row in 0..h {
  let yy=dy.saturating_add(row);
  if yy<0||yy>=dh{continue}
  for col in 0..w {
   let xx=dx.saturating_add(col);
   if xx<0||xx>=dw{continue}
   let di=(yy*dw+xx) as usize;
   let sp=match src {
    Some((sb,sw,sh,sx,sy))=>{
     let sxx=sx.saturating_add(col);
     let syy=sy.saturating_add(row);
     if sxx>=0&&sxx<sw&&syy>=0&&syy<sh{sb[(syy*sw+sxx) as usize]}else{0}
    }
    None=>0,
   };
   dst[di]=match rop {
    BLACKNESS=>0,
    WHITENESS=>0x00FF_FFFF,
    PATCOPY=>pat,
    SRCINVERT=>dst[di]^sp,
    SRCPAINT=>dst[di]|sp,
    SRCAND=>dst[di]&sp,
    SRCCOPY|_=>sp,
   };
  }
 }
}

fn alpha_blend_pixels(dst:&mut [u32],dw:i32,dh:i32,dx:i32,dy:i32,w:i32,h:i32,src:&[u32],sw:i32,sh:i32,sx:i32,sy:i32,src_w:i32,src_h:i32,ftn:u32) {
 if w<=0||h<=0||dw<=0||dh<=0||src_w<=0||src_h<=0||sw<=0||sh<=0{return}
 let sca=(ftn>>16)&0xff;
 let ac_src_alpha=((ftn>>24)&0xff)==1;
 for row in 0..h {
  let yy=dy.saturating_add(row);
  if yy<0||yy>=dh{continue}
  let syy=sy.saturating_add((row as i64*src_h as i64/h as i64) as i32);
  if syy<0||syy>=sh{continue}
  for col in 0..w {
   let xx=dx.saturating_add(col);
   if xx<0||xx>=dw{continue}
   let sxx=sx.saturating_add((col as i64*src_w as i64/w as i64) as i32);
   if sxx<0||sxx>=sw{continue}
   let sp=src[(syy*sw+sxx) as usize];
   let dp=dst[(yy*dw+xx) as usize];
   let sa=if ac_src_alpha{(((sp>>24)&0xff)*sca)/255}else{sca};
   let inv=255-sa;
   let mut out=0u32;
   for shift in [0u32,8,16] {
    let sc=(sp>>shift)&0xff;
    let dc=(dp>>shift)&0xff;
    let c=if ac_src_alpha{(sc*sca+dc*inv)/255}else{(sc*sa+dc*inv)/255};
    out|=(c.min(255))<<shift;
   }
   dst[(yy*dw+xx) as usize]=out;
  }
 }
}

fn transparent_blt_pixels(dst:&mut [u32],dw:i32,dh:i32,dx:i32,dy:i32,w:i32,h:i32,src:&[u32],sw:i32,sh:i32,sx:i32,sy:i32,src_w:i32,src_h:i32,transparent:u32) {
 if w<=0||h<=0||dw<=0||dh<=0||src_w<=0||src_h<=0||sw<=0||sh<=0{return}
 let key=transparent&0x00ff_ffff;
 for row in 0..h {
  let yy=dy.saturating_add(row);
  if yy<0||yy>=dh{continue}
  let syy=sy.saturating_add((row as i64*src_h as i64/h as i64) as i32);
  if syy<0||syy>=sh{continue}
  for col in 0..w {
   let xx=dx.saturating_add(col);
   if xx<0||xx>=dw{continue}
   let sxx=sx.saturating_add((col as i64*src_w as i64/w as i64) as i32);
   if sxx<0||sxx>=sw{continue}
   let sp=src[(syy*sw+sxx) as usize];
   if (sp&0x00ff_ffff)!=key {
    dst[(yy*dw+xx) as usize]=sp;
   }
  }
 }
}

fn dc_has_surface(st:&State,hdc:u32)->bool {
 st.gui.dcs.contains_key(&(hdc as u64))||st.mem_dcs.get(&hdc).is_some_and(|m|st.bitmaps.contains_key(&m.bitmap))
}

fn dc_read_surface(st:&State,hdc:u32)->Option<(Vec<u32>,i32,i32)> {
 if let Some(dc)=st.gui.dcs.get(&(hdc as u64)){st.gui.wins.get(&dc.hwnd).map(|win|(win.surface.clone(),win.w,win.h))}
 else if let Some(mdc)=st.mem_dcs.get(&hdc){st.bitmaps.get(&mdc.bitmap).map(|b|(b.pixels.clone(),b.w,b.h))}
 else{None}
}

fn dc_with_dst_mut<F:FnOnce(&mut [u32],i32,i32)>(st:&mut State,hdc_dst:u32,f:F)->bool {
 if let Some(hwnd)=st.gui.dcs.get(&(hdc_dst as u64)).map(|d|d.hwnd) {
  if let Some(win)=st.gui.wins.get_mut(&hwnd) {
   f(&mut win.surface,win.w,win.h);
   win.generation+=1;
   return true
  }
 }
 if let Some(bmp_h)=st.mem_dcs.get(&hdc_dst).map(|m|m.bitmap) {
  if let Some(bmp)=st.bitmaps.get_mut(&bmp_h) {
   f(&mut bmp.pixels,bmp.w,bmp.h);
   return true
  }
 }
 false
}

fn gdi_bit_blt(p:&process::Process,hdc_dst:u32,dx:i32,dy:i32,w:i32,h:i32,hdc_src:u32,sx:i32,sy:i32,rop:u32)->u32 {
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 let src_copy:Option<(Vec<u32>,i32,i32)>=if hdc_src==0{None}else{dc_read_surface(st,hdc_src)};
 let pat=if let Some(dc)=st.gui.dcs.get(&(hdc_dst as u64)){st.gui.brush_color(dc.brush).unwrap_or(0)}
  else if let Some(mdc)=st.mem_dcs.get(&hdc_dst){st.gui.brush_color(mdc.brush).unwrap_or(0)}
  else{0};
 let src_ref=src_copy.as_ref().map(|(v,sw,sh)|(v.as_slice(),*sw,*sh,sx,sy));
 dc_with_dst_mut(st,hdc_dst,|dst,dw,dh|blit_pixels(dst,dw,dh,dx,dy,w,h,src_ref,pat,rop)) as u32
}

fn gdi_alpha_blend(p:&process::Process,hdc_dst:u32,dx:i32,dy:i32,dw:i32,dh:i32,hdc_src:u32,sx:i32,sy:i32,sw:i32,sh:i32,ftn:u32)->u32 {
 if dw<=0||dh<=0||sw<=0||sh<=0{sched::set_win_last_error(87);return 0}
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 let Some((src,src_bw,src_bh))=dc_read_surface(st,hdc_src) else{sched::set_win_last_error(6);return 0};
 if !dc_with_dst_mut(st,hdc_dst,|dst,bw,bh|alpha_blend_pixels(dst,bw,bh,dx,dy,dw,dh,&src,src_bw,src_bh,sx,sy,sw,sh,ftn)) {
  sched::set_win_last_error(6);
  return 0
 }
 sched::set_win_last_error(0);
 1
}

fn gdi_transparent_blt(p:&process::Process,hdc_dst:u32,dx:i32,dy:i32,dw:i32,dh:i32,hdc_src:u32,sx:i32,sy:i32,sw:i32,sh:i32,cr_trans:u32)->u32 {
 if dw<=0||dh<=0||sw<=0||sh<=0{sched::set_win_last_error(87);return 0}
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 let Some((src,src_bw,src_bh))=dc_read_surface(st,hdc_src) else{sched::set_win_last_error(6);return 0};
 let key=g::colorref(cr_trans);
 if !dc_with_dst_mut(st,hdc_dst,|dst,bw,bh|transparent_blt_pixels(dst,bw,bh,dx,dy,dw,dh,&src,src_bw,src_bh,sx,sy,sw,sh,key)) {
  sched::set_win_last_error(6);
  return 0
 }
 sched::set_win_last_error(0);
 1
}

fn gdi_gradient_fill(p:&process::Process,hdc:u32,p_vertex:u32,n_vertex:u32,p_mesh:u32,n_mesh:u32,mode:u32)->u32 {
 if p_vertex==0||p_mesh==0||n_vertex==0||n_mesh==0||mode>2{sched::set_win_last_error(87);return 0}
 let valid_dc=p.windows32.lock().as_ref().is_some_and(|st|dc_has_surface(st,hdc));
 if !valid_dc{sched::set_win_last_error(6);return 0}
 let mut tmp=[0u8;16];
 if !p.space.lock().copy_in(p_vertex as u64,&mut tmp)||!p.space.lock().copy_in(p_mesh as u64,&mut tmp[..8]) {
  sched::set_win_last_error(998);
  return 0
 }
 sched::set_win_last_error(0);
 1
}

fn gdi_delete_dc(p:&process::Process,hdc:u32)->u32 {
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 if st.mem_dcs.remove(&hdc).is_some()||st.gui.dcs.remove(&(hdc as u64)).is_some(){1}else{0}
}

fn gdi_delete_object(p:&process::Process,obj:u32)->u32 {
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 if st.bitmaps.remove(&obj).is_some(){1}else{st.gui.delete_object(obj as u64) as u32}
}

fn gdi_create_solid_brush(p:&process::Process,color:u32)->u32 {
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 st.gui.add_object(Obj::Brush(g::colorref(color))) as u32
}

fn gdi_set_text_color(p:&process::Process,hdc:u32,color:u32)->u32 {
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return u32::MAX};
 let rgb=g::colorref(color);
 if let Some(dc)=st.gui.dcs.get_mut(&(hdc as u64)){return g::colorref(core::mem::replace(&mut dc.text,rgb))}
 if let Some(mdc)=st.mem_dcs.get_mut(&hdc){return g::colorref(core::mem::replace(&mut mdc.text,rgb))}
 u32::MAX
}

fn gdi_set_bk_mode(p:&process::Process,hdc:u32,mode:i32)->u32 {
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 let opaque=mode!=1;
 if let Some(dc)=st.gui.dcs.get_mut(&(hdc as u64)){let prev=core::mem::replace(&mut dc.opaque,opaque);return if prev{2}else{1}}
 if let Some(mdc)=st.mem_dcs.get_mut(&hdc){let prev=core::mem::replace(&mut mdc.opaque,opaque);return if prev{2}else{1}}
 0
}

fn crt_realloc(p:&process::Process,ptr:u32,size:u32)->u32 {
 if ptr==0{return allocate(p,size.max(1),PROT_R|PROT_W,true)}
 if size==0{release(p,ptr,true);return 0}
 let old_len=match p.windows32.lock().as_ref().and_then(|s|s.allocations.get(&ptr).copied()).filter(|n|n&1!=0) {
  Some(n)=>n&!1,
  None=>return 0,
 };
 if size<=old_len{return ptr}
 let dst=allocate(p,size,PROT_R|PROT_W,true);
 if dst==0{return 0}
 let mut off=0u32;
 let mut buf=[0u8;4096];
 while off<old_len {
  let chunk=(old_len-off).min(4096) as usize;
  let mut sp=p.space.lock();
  if !sp.copy_in((ptr+off) as u64,&mut buf[..chunk])||!sp.copy_out((dst+off) as u64,&buf[..chunk]){drop(sp);release(p,dst,true);return 0}
  off+=chunk as u32;
 }
 release(p,ptr,true);
 dst
}

fn crt_memcpy(p:&process::Process,dst:u32,src:u32,n:u32)->u32 {
 if n==0||dst==src{return dst}
 let mut off=0u32;
 let mut buf=[0u8;4096];
 let mut sp=p.space.lock();
 while off<n {
  let chunk=(n-off).min(4096) as usize;
  let Some(s)=src.checked_add(off) else{break};
  let Some(d)=dst.checked_add(off) else{break};
  if !sp.copy_in(s as u64,&mut buf[..chunk])||!sp.copy_out(d as u64,&buf[..chunk]){break}
  off+=chunk as u32;
 }
 dst
}

fn crt_memset(p:&process::Process,dst:u32,c:u8,n:u32)->u32 {
 if n==0{return dst}
 let buf=[c;4096];
 let mut off=0u32;
 let mut sp=p.space.lock();
 while off<n {
  let chunk=(n-off).min(4096) as usize;
  let Some(d)=dst.checked_add(off) else{break};
  if !sp.copy_out(d as u64,&buf[..chunk]){break}
  off+=chunk as u32;
 }
 dst
}

fn crt_strlen(p:&process::Process,s:u32)->u32 {
 if s==0{return 0}
 let mut sp=p.space.lock();
 let mut len=0u32;
 let mut b=[0u8;1];
 while len<16*1024*1024 {
  let Some(addr)=s.checked_add(len) else{break};
  if !sp.copy_in(addr as u64,&mut b)||b[0]==0{break}
  len+=1;
 }
 len
}

fn crt_strcmp(p:&process::Process,a:u32,b:u32)->u32 {
 if a==b{return 0}
 let mut sp=p.space.lock();
 let mut off=0u32;
 let (mut ba,mut bb)=([0u8;1],[0u8;1]);
 while off<16*1024*1024 {
  let (Some(pa),Some(pb))=(a.checked_add(off),b.checked_add(off)) else{return 0};
  if !sp.copy_in(pa as u64,&mut ba)||!sp.copy_in(pb as u64,&mut bb){return 0}
  if ba[0]!=bb[0]{return if ba[0]<bb[0]{u32::MAX}else{1}}
  if ba[0]==0{return 0}
  off+=1;
 }
 0
}

fn crt_puts(p:&process::Process,s:u32)->u32 {
 let Some(text)=read_cstr(p,s,false) else{return u32::MAX};
 crate::console::user_write(text.as_bytes());
 crate::console::user_write(b"\n");
 0
}

const WSA_INVALID_SOCKET:u32=u32::MAX;
const WSA_SOCKET_ERROR:u32=u32::MAX;

fn wsa_errno(e:i64)->u32 {
 use crate::syscall::*;
 match e {
  -4=>10004, EBADF=>10009, EPERM|-13=>10013, -14=>10014, EINVAL=>10022,
  -24=>10024, -11=>10035, -115=>10036, -114=>10037, -88=>10038, -90=>10040,
  -92=>10042, -93=>10043, -95=>10045, -97=>10047, -98=>10048, -99=>10049,
  -101=>10051, -103=>10053, -104=>10054, ENOMEM=>10055, -106=>10056,
  -107=>10057, -110=>10060, -111=>10061, -113=>10065, _=>10022,
 }
}

fn wsa_sock_fd(p:&process::Process,s:u32)->Option<u64> {
 if s==0||s%4!=0||s>4*4096{return None}
 let fd=(s as u64)/4-1;
 let tbl=p.handles.lock();
 let h=tbl.get(fd,0).ok()?;
 matches!(h.obj,crate::process::Object::Socket(_)).then_some(fd)
}

fn wsa_startup(p:&process::Process,ver_req:u32,out:u32)->u32 {
 if out==0{sched::set_win_last_error(10014);return 10014}
 let ver=if ver_req as u16==0{0x0202u16}else{ver_req as u16};
 let mut data=[0u8;400];
 data[0..2].copy_from_slice(&ver.to_le_bytes());
 data[2..4].copy_from_slice(&0x0202u16.to_le_bytes());
 data[4..15].copy_from_slice(b"WinSock 2.0");
 data[261..268].copy_from_slice(b"Running");
 if !p.space.lock().copy_out(out as u64,&data){sched::set_win_last_error(10014);return 10014}
 if let Some(st)=p.windows32.lock().as_mut(){st.wsa_refs=st.wsa_refs.saturating_add(1);}
 sched::set_win_last_error(0);
 0
}

fn wsa_cleanup(p:&process::Process)->u32 {
 let ok=p.windows32.lock().as_mut().is_some_and(|st|if st.wsa_refs>0{st.wsa_refs-=1;true}else{false});
 if ok{sched::set_win_last_error(0);0}else{sched::set_win_last_error(10093);WSA_SOCKET_ERROR}
}

fn wsa_socket(p:&alloc::sync::Arc<process::Process>,af:i32,ty:i32,proto:i32)->u32 {
 let af=if af==23{10u64}else{af as u64};
 match crate::linux_net::dispatch(p,41,[af,ty as u64,proto as u64,0,0,0]) {
  Some(Ok(fd))=>{sched::set_win_last_error(0);((fd+1)*4) as u32}
  Some(Err(e))=>{sched::set_win_last_error(wsa_errno(e));WSA_INVALID_SOCKET}
  None=>{sched::set_win_last_error(10022);WSA_INVALID_SOCKET}
 }
}

fn wsa_closesocket(p:&process::Process,s:u32)->u32 {
 let Some(fd)=wsa_sock_fd(p,s) else{sched::set_win_last_error(10038);return WSA_SOCKET_ERROR};
 match p.handles.lock().remove(fd) {
  Ok(_)=>{sched::set_win_last_error(0);0}
  Err(_)=>{sched::set_win_last_error(10038);WSA_SOCKET_ERROR}
 }
}

fn wsa_connect(p:&alloc::sync::Arc<process::Process>,s:u32,name:u32,namelen:i32)->u32 {
 let Some(fd)=wsa_sock_fd(p,s) else{sched::set_win_last_error(10038);return WSA_SOCKET_ERROR};
 let len=namelen.max(0) as u64;
 let mut tmp=0u32;
 let addr=if name!=0&&len>=2 {
  let mut fam=[0u8;2];
  if p.space.lock().copy_in(name as u64,&mut fam)&&u16::from_le_bytes(fam)==23 {
   let n=(len as usize).min(28);
   let mut buf=[0u8;28];
   if !p.space.lock().copy_in(name as u64,&mut buf[..n]){sched::set_win_last_error(10014);return WSA_SOCKET_ERROR}
   buf[0..2].copy_from_slice(&10u16.to_le_bytes());
   tmp=allocate(p,28,PROT_R|PROT_W,true);
   if tmp==0{sched::set_win_last_error(10055);return WSA_SOCKET_ERROR}
   if !p.space.lock().copy_out(tmp as u64,&buf[..n]){release(p,tmp,true);sched::set_win_last_error(10014);return WSA_SOCKET_ERROR}
   tmp as u64
  }else{name as u64}
 }else{name as u64};
 let res=crate::linux_net::dispatch(p,42,[fd,addr,len,0,0,0]);
 if tmp!=0{release(p,tmp,true);}
 match res {
  Some(Ok(_))=>{sched::set_win_last_error(0);0}
  Some(Err(e))=>{sched::set_win_last_error(wsa_errno(e));WSA_SOCKET_ERROR}
  None=>{sched::set_win_last_error(10022);WSA_SOCKET_ERROR}
 }
}

fn wsa_send(p:&alloc::sync::Arc<process::Process>,s:u32,buf:u32,len:i32,flags:i32)->u32 {
 let Some(fd)=wsa_sock_fd(p,s) else{sched::set_win_last_error(10038);return WSA_SOCKET_ERROR};
 match crate::linux_net::dispatch(p,44,[fd,buf as u64,len.max(0) as u64,flags as u64,0,0]) {
  Some(Ok(n))=>{sched::set_win_last_error(0);n as u32}
  Some(Err(e))=>{sched::set_win_last_error(wsa_errno(e));WSA_SOCKET_ERROR}
  None=>{sched::set_win_last_error(10022);WSA_SOCKET_ERROR}
 }
}

fn wsa_recv(p:&alloc::sync::Arc<process::Process>,s:u32,buf:u32,len:i32,flags:i32)->u32 {
 let Some(fd)=wsa_sock_fd(p,s) else{sched::set_win_last_error(10038);return WSA_SOCKET_ERROR};
 match crate::linux_net::dispatch(p,45,[fd,buf as u64,len.max(0) as u64,flags as u64,0,0]) {
  Some(Ok(n))=>{sched::set_win_last_error(0);n as u32}
  Some(Err(e))=>{sched::set_win_last_error(wsa_errno(e));WSA_SOCKET_ERROR}
  None=>{sched::set_win_last_error(10022);WSA_SOCKET_ERROR}
 }
}

fn winmm_wave_out_open(p:&process::Process,phwo:u32,dev_id:u32,pwfx:u32,flags:u32)->u32 {
 if dev_id!=u32::MAX&&dev_id!=0{return 2} // MMSYSERR_BADDEVICEID
 if pwfx==0||(phwo==0&&flags&1==0){return 11} // MMSYSERR_INVALPARAM
 let mut wfx=[0u8;16];
 if !p.space.lock().copy_in(pwfx as u64,&mut wfx){return 11}
 let tag=u16::from_le_bytes([wfx[0],wfx[1]]);
 let ch=u16::from_le_bytes([wfx[2],wfx[3]]);
 let rate=u32::from_le_bytes([wfx[4],wfx[5],wfx[6],wfx[7]]);
 let bits=u16::from_le_bytes([wfx[14],wfx[15]]);
 if tag!=1||!matches!(ch,1|2)||!matches!(bits,8|16)||rate==0||rate>192_000{return 32} // WAVERR_BADFORMAT
 if flags&1!=0{return 0} // WAVE_FORMAT_QUERY
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 11};
 if st.wave_outs.len()>=64{return 4} // MMSYSERR_ALLOCATED
 let h=st.next_handle;
 let Some(next)=h.checked_add(1) else{return 7}; // MMSYSERR_NOMEM
 if !p.space.lock().copy_out(phwo as u64,&h.to_le_bytes()){return 11}
 st.next_handle=next;
 st.wave_outs.insert(h,(ch,rate,bits));
 0
}

fn winmm_wave_out_write(p:&process::Process,hwo:u32,pwh:u32,cbwh:u32)->u32 {
 let Some((ch,rate,bits))=p.windows32.lock().as_ref().and_then(|st|st.wave_outs.get(&hwo).copied()) else{return 5}; // MMSYSERR_INVALHANDLE
 if pwh==0||cbwh<32{return 11}
 let mut hdr=[0u8;32];
 if !p.space.lock().copy_in(pwh as u64,&mut hdr){return 11}
 let data_ptr=u32::from_le_bytes([hdr[0],hdr[1],hdr[2],hdr[3]]);
 let len=u32::from_le_bytes([hdr[4],hdr[5],hdr[6],hdr[7]]);
 let flags=u32::from_le_bytes([hdr[16],hdr[17],hdr[18],hdr[19]]);
 if len>16*1024*1024||(len>0&&data_ptr==0){return 11}
 if len>0 {
  let Ok(raw)=crate::syscall::copy_in(p,data_ptr as u64,len as u64) else{return 11};
  let mut samples=Vec::new();
  match (bits,ch) {
   (16,2)=>{
    samples.reserve(raw.len()/2);
    for c in raw.chunks_exact(2){samples.push(i16::from_le_bytes([c[0],c[1]]));}
   }
   (16,1)=>{
    samples.reserve(raw.len());
    for c in raw.chunks_exact(2){let s=i16::from_le_bytes([c[0],c[1]]);samples.push(s);samples.push(s);}
   }
   (8,2)=>{
    samples.reserve(raw.len());
    for &b in &raw{samples.push(((b as i16)-128)<<8);}
   }
   (8,1)=>{
    samples.reserve(raw.len()*2);
    for &b in &raw{let s=((b as i16)-128)<<8;samples.push(s);samples.push(s);}
   }
   _=>return 32,
  }
  if samples.len()>=2{let _=crate::drivers::hda::play_pcm(&samples,rate);}
 }
 let done=(flags&!16)|1; // clear WHDR_INQUEUE, set WHDR_DONE
 let _=p.space.lock().copy_out((pwh+16) as u64,&done.to_le_bytes());
 0
}

fn winmm_wave_out_close(p:&process::Process,hwo:u32)->u32 {
 if p.windows32.lock().as_mut().and_then(|st|st.wave_outs.remove(&hwo)).is_some(){0}else{5}
}

fn com_initialize(p:&process::Process,reserved:u32,flags:u32)->u32 {
 if reserved!=0{return 0x8007_0057} // E_INVALIDARG
 let tid=sched::current_tid();
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0x8000_4005}; // E_FAIL
 if let Some((cnt,existing))=st.com_init.get_mut(&tid) {
  if (*existing&0x2)!=(flags&0x2){return 0x8001_0106} // RPC_E_CHANGED_MODE
  *cnt=cnt.saturating_add(1);
  1 // S_FALSE
 } else {
  st.com_init.insert(tid,(1,flags));
  0 // S_OK
 }
}

fn com_uninitialize(p:&process::Process) {
 let tid=sched::current_tid();
 if let Some(st)=p.windows32.lock().as_mut() {
  if let Some((cnt,_))=st.com_init.get_mut(&tid) {
   if *cnt<=1{st.com_init.remove(&tid);}else{*cnt-=1;}
  }
 }
}

fn com_create_guid(p:&process::Process,out_ptr:u32)->u32 {
 if out_ptr==0{return 0x8007_0057} // E_INVALIDARG
 let mut g=[0u8;16];
 if crate::random::fill(&mut g).is_err() {
  g[0..8].copy_from_slice(&crate::random::u64().to_le_bytes());
  g[8..16].copy_from_slice(&crate::random::u64().to_le_bytes());
 }
 g[6]=(g[6]&0x0F)|0x40; // RFC 4122 version 4
 g[8]=(g[8]&0x3F)|0x80; // RFC 4122 variant 1
 if !p.space.lock().copy_out(out_ptr as u64,&g){return 0x8000_4003} // E_POINTER
 0 // S_OK
}

fn bcrypt_gen_random(p:&process::Process,_alg:u32,buf_ptr:u32,len:u32,flags:u32)->u32 {
 const STATUS_SUCCESS:u32=0;
 const STATUS_INVALID_PARAMETER:u32=0xC000_000D;
 if flags&!0x3!=0||buf_ptr==0{return STATUS_INVALID_PARAMETER}
 if len==0{return STATUS_SUCCESS}
 let mut rem=len as usize;
 let mut off=0u64;
 let mut chunk=[0u8;4096];
 let mut sp=p.space.lock();
 while rem>0 {
  let n=rem.min(chunk.len());
  if crate::random::fill(&mut chunk[..n]).is_err() {
   let mut i=0;
   while i<n {
    let v=crate::random::u64().to_le_bytes();
    let take=(n-i).min(8);
    chunk[i..i+take].copy_from_slice(&v[..take]);
    i+=take;
   }
  }
  if !sp.copy_out(buf_ptr as u64+off,&chunk[..n]){return STATUS_INVALID_PARAMETER}
  off+=n as u64;
  rem-=n;
 }
 STATUS_SUCCESS
}

fn wgl_create_context(p:&process::Process,hdc:u32)->u32 {
 if hdc==0{sched::set_win_last_error(6);return 0}
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 if st.gl_contexts.len()>=256{sched::set_win_last_error(8);return 0}
 let mut h=st.next_gl_ctx;
 while h==0||st.gl_contexts.contains_key(&h) {
  let Some(next)=h.checked_add(4) else{sched::set_win_last_error(8);return 0};
  h=next;
 }
 let Some(next)=h.checked_add(4) else{sched::set_win_last_error(8);return 0};
 st.next_gl_ctx=next;
 st.gl_contexts.insert(h,GlContext32{hdc,last_error:0});
 sched::set_win_last_error(0);
 h
}

fn wgl_make_current(p:&process::Process,hdc:u32,hglrc:u32)->u32 {
 let tid=sched::current_tid();
 if hglrc==0 {
  if let Some(st)=p.windows32.lock().as_mut(){st.gl_current.remove(&tid);}
  sched::set_win_last_error(0);
  return 1
 }
 if hdc==0{sched::set_win_last_error(6);return 0}
 let ok=p.windows32.lock().as_mut().is_some_and(|st|{
  let Some(ctx)=st.gl_contexts.get_mut(&hglrc) else{return false};
  ctx.hdc=hdc;
  st.gl_current.insert(tid,hglrc);
  true
 });
 if ok{sched::set_win_last_error(0);1}else{sched::set_win_last_error(6);0}
}

fn wgl_delete_context(p:&process::Process,hglrc:u32)->u32 {
 let ok=p.windows32.lock().as_mut().is_some_and(|st|{
  let removed=st.gl_contexts.remove(&hglrc).is_some();
  if removed{st.gl_current.retain(|_,v|*v!=hglrc);}
  removed
 });
 if ok{sched::set_win_last_error(0);1}else{sched::set_win_last_error(6);0}
}

fn gl_get_string(p:&process::Process,key:u32)->u32 {
 const GL_INVALID_ENUM:u32=0x0500;
 const GL_VENDOR:u32=0x1F00;
 const GL_RENDERER:u32=0x1F01;
 const GL_VERSION:u32=0x1F02;
 const GL_EXTENSIONS:u32=0x1F03;
 let tid=sched::current_tid();
 let has_ctx=p.windows32.lock().as_ref().is_some_and(|st|{
  st.gl_current.get(&tid).copied().is_some_and(|id|st.gl_contexts.contains_key(&id))
 });
 if !has_ctx{return 0}
 let text=match key {
  GL_VENDOR=>"HashKineticOS",
  GL_RENDERER=>"HKOS Software Renderer",
  GL_VERSION=>"1.1",
  GL_EXTENSIONS=>"",
  _=>{
   if let Some(st)=p.windows32.lock().as_mut() {
    if let Some(ctx)=st.gl_current.get(&tid).copied().and_then(|id|st.gl_contexts.get_mut(&id)) {
     ctx.last_error=GL_INVALID_ENUM;
    }
   }
   return 0
  }
 };
 if let Some(ptr)=p.windows32.lock().as_ref().and_then(|st|st.gl_strings.get(&key).copied()){return ptr}
 let bytes=text.as_bytes();
 let ptr=allocate(p,(bytes.len()+1) as u32,PROT_R|PROT_W,true);
 if ptr==0{return 0}
 let mut buf=Vec::with_capacity(bytes.len()+1);
 buf.extend_from_slice(bytes);
 buf.push(0);
 if !p.space.lock().copy_out(ptr as u64,&buf){release(p,ptr,true);return 0}
 if let Some(st)=p.windows32.lock().as_mut(){st.gl_strings.insert(key,ptr);}
 ptr
}

fn gl_get_error(p:&process::Process)->u32 {
 let tid=sched::current_tid();
 p.windows32.lock().as_mut().and_then(|st|{
  st.gl_current.get(&tid).copied().and_then(|id|st.gl_contexts.get_mut(&id)).map(|ctx|{
   let e=ctx.last_error;
   ctx.last_error=0;
   e
  })
 }).unwrap_or(0)
}

fn file_io32(p:&process::Process,h:u32,buf:u32,len:u32,count:u32,ov:u32,write:bool)->Result<u32,i64>{
 let put=|ptr:u32,n:u32|crate::syscall::copy_out(p,ptr as u64,&n.to_le_bytes());
 if count!=0 {put(count,0)?;}
 let max=len.min(1<<20) as usize;
 let mut event=0;
 let offset=if ov!=0 {
  let data=crate::syscall::copy_in(p,ov as u64,20)?;
  event=u32::from_le_bytes(data[16..20].try_into().unwrap()) & !1;
  Some(u64::from_le_bytes(data[8..16].try_into().unwrap()))
 }else{None};
 let result=if write {
  let bytes=crate::syscall::copy_in(p,buf as u64,max as u64)?;
  match offset {
   Some(off)=>crate::windows::pwrite_fd(p,h as u64,off,&bytes),
   None=>crate::linux::write_fd(p,h as u64,&bytes),
  }
 }else{
  let read=match offset {
   Some(off)=>crate::windows::pread_fd(p,h as u64,off,max),
   None=>crate::linux::read_fd(p,h as u64,max),
  };
  if let Ok(bytes)=&read {crate::syscall::copy_out(p,buf as u64,bytes)?;}
  read.map(|bytes|bytes.len() as u64)
 };
 let (n,error)=match result {
  Ok(n)=>(n as u32,0),
  Err(e)=>(0,crate::windows::errno_to_win32(e)),
 };
 if ov!=0 {
  put(ov,if error==0{0}else{crate::windows::win32_to_ntstatus(error)})?;
  put(ov.checked_add(4).ok_or(-14i64)?,n)?;
  if event!=0 {set_event(p,event,true);}
 }
 if count!=0 {put(count,n)?;}
 sched::set_win_last_error(error);
 Ok((error==0) as u32)
}

fn close_handle_inner(p:&process::Process,h:u32)->Result<bool,i64> {
 if h<0x10000 {
  let mut handles=p.handles.lock();
  if handles.get(h as u64,0).is_ok_and(|v|matches!(v.obj,process::Object::File(_))){
   return Ok(handles.remove(h as u64).is_ok());
  }
 }
 let mut g=p.windows32.lock();
 let st=g.as_mut().ok_or(BAD)?;
 if st.handles.remove(&h).is_some()||st.events.remove(&h).is_some()||st.mutexes.remove(&h).is_some()||st.semaphores.remove(&h).is_some()||st.tokens.remove(&h).is_some()||st.waitable_timers.remove(&h).is_some()||st.iocps.remove(&h).is_some() {
  return Ok(true);
 }
 if let Some(end)=st.pipes.remove(&h) {
  if let Some(buf)=st.pipe_buffers.get_mut(&end.id) {
   if end.writable{buf.write_open=false;}else{buf.read_open=false;}
   if !buf.read_open&&!buf.write_open{st.pipe_buffers.remove(&end.id);}
  }
  return Ok(true);
 }
 Ok(false)
}

fn nt_close(p:&process::Process,h:u32)->u32 {
 match close_handle_inner(p,h) {
  Ok(true)=>0,
  _=>0xC000_0008,
 }
}

fn nt_query_system_information(p:&process::Process,info_class:u32,out:u32,len:u32,ret_len:u32)->u32 {
 let mut buf44=[0u8;44];
 let mut buf12=[0u8;12];
 let mut buf48=[0u8;48];
 let payload:&[u8]=match info_class {
  0=>{
   let (mask,n)=active_cpu_mask_and_count();
   let pages=65536u32;
   buf44[4..8].copy_from_slice(&156250u32.to_le_bytes());
   buf44[8..12].copy_from_slice(&4096u32.to_le_bytes());
   buf44[12..16].copy_from_slice(&pages.to_le_bytes());
   buf44[16..20].copy_from_slice(&1u32.to_le_bytes());
   buf44[20..24].copy_from_slice(&pages.to_le_bytes());
   buf44[24..28].copy_from_slice(&0x10000u32.to_le_bytes());
   buf44[28..32].copy_from_slice(&0x10000u32.to_le_bytes());
   buf44[32..36].copy_from_slice(&0x7fff_ffffu32.to_le_bytes());
   buf44[36..40].copy_from_slice(&mask.to_le_bytes());
   buf44[40]=n as u8;
   &buf44
  }
  1=>{
   buf12[0..2].copy_from_slice(&0u16.to_le_bytes());
   buf12[2..4].copy_from_slice(&6u16.to_le_bytes());
   &buf12
  }
  3=>{
   buf48[8..16].copy_from_slice(&crate::time::uptime_ns().to_le_bytes());
   &buf48
  }
  _=>return 0xC000_0003,
 };
 if ret_len!=0&&!p.space.lock().copy_out(ret_len as u64,&(payload.len() as u32).to_le_bytes()){return 0xC000_0005;}
 if (len as usize)<payload.len(){return 0xC000_0004;}
 if out==0||!p.space.lock().copy_out(out as u64,payload){return 0xC000_0005;}
 0
}

fn nt_query_information_process(p:&process::Process,h:u32,info_class:u32,out:u32,len:u32,ret_len:u32)->u32 {
 if h!=u32::MAX&&h!=p.pid as u32{return 0xC000_0008;}
 let mut buf24=[0u8;24];
 let mut buf4=[0u8;4];
 let payload:&[u8]=match info_class {
  0=>{
   buf24[0..4].copy_from_slice(&259u32.to_le_bytes());
   buf24[4..8].copy_from_slice(&DATA.to_le_bytes());
   buf24[8..12].copy_from_slice(&1u32.to_le_bytes());
   buf24[12..16].copy_from_slice(&8u32.to_le_bytes());
   buf24[16..20].copy_from_slice(&(p.pid as u32).to_le_bytes());
   buf24[20..24].copy_from_slice(&(p.ppid as u32).to_le_bytes());
   &buf24
  }
  7=>{buf4.copy_from_slice(&0u32.to_le_bytes());&buf4}
  26=>{buf4.copy_from_slice(&DATA.to_le_bytes());&buf4}
  31=>{buf4.copy_from_slice(&1u32.to_le_bytes());&buf4}
  34=>{buf4.copy_from_slice(&0x22u32.to_le_bytes());&buf4}
  36=>{buf4.copy_from_slice(&(0x1234_5678u32^(p.pid as u32)).to_le_bytes());&buf4}
  _=>return 0xC000_0003,
 };
 if ret_len!=0&&!p.space.lock().copy_out(ret_len as u64,&(payload.len() as u32).to_le_bytes()){return 0xC000_0005;}
 if (len as usize)<payload.len(){return 0xC000_0004;}
 if out==0||!p.space.lock().copy_out(out as u64,payload){return 0xC000_0005;}
 0
}

fn nt_allocate_virtual_memory(p:&process::Process,h:u32,base_ptr:u32,zero_bits:u32,size_ptr:u32,alloc_type:u32,prot:u32)->u32 {
 if h!=u32::MAX&&h!=p.pid as u32{return 0xC000_0008;}
 if base_ptr==0||size_ptr==0{return 0xC000_0005;}
 if zero_bits!=0||alloc_type==0||(alloc_type&!0x3000)!=0{return 0xC000_000D;}
 let prot_bits=match prot {
  0x02=>PROT_R,
  0x04=>PROT_R|PROT_W,
  0x20=>PROT_R|PROT_X,
  0x40=>PROT_R|PROT_W|PROT_X,
  _=>return 0xC000_000D,
 };
 let (mut bb,mut sb)=([0u8;4],[0u8;4]);
 {
  let mut sp=p.space.lock();
  if !sp.copy_in(base_ptr as u64,&mut bb)||!sp.copy_in(size_ptr as u64,&mut sb){return 0xC000_0005;}
 }
 let base=u32::from_le_bytes(bb);
 let size=u32::from_le_bytes(sb);
 if size==0{return 0xC000_000D;}
 let aligned_size=size.checked_add(4095).map(|n|n&!4095).unwrap_or(0);
 if aligned_size==0||aligned_size>64*1024*1024{return 0xC000_000D;}
 let addr=if base==0 {
  allocate(p,size,prot_bits,false)
 } else {
  let Some((addr,len))=nt_region_span(base,size) else{return 0xC000_0018};
  if addr==0||len==0{return 0xC000_0018;}
  let mut st=p.windows32.lock();
  let Some(st)=st.as_mut() else{return 0xC000_000D};
  let state_len=st.allocations.get(&addr).copied().map(|n|n&!1);
  if let Some(reserved_len)=state_len {
   if len>reserved_len{return 0xC000_0018;}
   let mut sp=p.space.lock();
   if sp.find(addr as u64).is_none(){drop(sp);drop(st);return 0xC000_0018;}
   if alloc_type&0x1000!=0 {
    if sp.protect(addr as u64,len as u64,prot_bits).is_err(){drop(sp);drop(st);return 0xC000_000D;}
   }
   st.protections.insert(addr,(len,if prot_bits==PROT_R{2}else if prot_bits&(PROT_R|PROT_W)==(PROT_R|PROT_W){4}else{4}));
   addr
  } else {
   if st.allocations.len()>=1024{return 0xC000_0017;}
   let mut sp=p.space.lock();
   let reserve_only=alloc_type&0x1000==0;
   let win_prot=if prot_bits==PROT_R{2}else if prot_bits&(PROT_R|PROT_W)==(PROT_R|PROT_W){4}else{0x20};
   match sp.add_windows_vma(addr as u64,len as u64,prot_bits,win_prot,reserve_only) {
    Ok(())=>{st.allocations.insert(addr,len);st.protections.insert(addr,(len,win_prot));addr}
    Err(_) =>0
   }
  }
 };
 if addr==0{return 0xC000_0017;}
 let aligned=aligned_size;
 let mut sp=p.space.lock();
 if !sp.copy_out(base_ptr as u64,&addr.to_le_bytes())||!sp.copy_out(size_ptr as u64,&aligned.to_le_bytes()) {
  drop(sp);
  let _=release(p,addr,false);
  return 0xC000_0005;
 }
 0
}

fn nt_free_virtual_memory(p:&process::Process,h:u32,base_ptr:u32,size_ptr:u32,free_type:u32)->u32 {
 if h!=u32::MAX&&h!=p.pid as u32{return 0xC000_0008;}
 if base_ptr==0||size_ptr==0{return 0xC000_0005;}
 let (mut bb,mut sb)=([0u8;4],[0u8;4]);
 {
  let mut sp=p.space.lock();
  if !sp.copy_in(base_ptr as u64,&mut bb)||!sp.copy_in(size_ptr as u64,&mut sb){return 0xC000_0005;}
 }
 let base=u32::from_le_bytes(bb);
 let size=u32::from_le_bytes(sb);
 if free_type==0x8000 {
  if size!=0{return 0xC000_000D;}
  if release(p,base,false) {
   let _=p.space.lock().copy_out(size_ptr as u64,&0u32.to_le_bytes());
   0
  } else {
   0xC000_0019
  }
 } else if free_type==0x4000 {
  if size==0{return 0xC000_000D;}
  let Some((start,len))=nt_decommit_span(base,size) else{return 0xC000_000D};
  let start=start as u64;
  let len64=len as u64;
  let mut st=p.windows32.lock();
  let Some(state)=st.as_mut() else{return 0xC000_000D};
  let Some(&record)=state.allocations.get(&(start as u32)) else{drop(st);return 0xC000_0019};
  let reserved=record&!1;
  if len>reserved{return 0xC000_0019;}
  let mut sp=p.space.lock();
  if sp.find(start).is_none(){drop(sp);drop(st);return 0xC000_0019;}
  if sp.unmap(start,len64).is_err(){drop(sp);drop(st);return 0xC000_0019;}
  let initial=state.protections.get(&(start as u32)).map(|&(_,old)|old).unwrap_or(4);
  if sp.add_windows_vma(start,len64,0,initial,true).is_err(){drop(sp);drop(st);return 0xC000_0019;}
  state.protections.insert(start as u32,(len as u32,initial));
  drop(sp);drop(st);
  let _=p.space.lock().copy_out(size_ptr as u64,&len.to_le_bytes());
  0
 } else {
  0xC000_000D
 }
}

fn create_pipe(p:&process::Process,read_out:u32,write_out:u32,_attrs:u32,size:u32)->u32 {
 if read_out==0||write_out==0{sched::set_win_last_error(87);return 0}
 let cap=if size==0{4096}else{(size as usize).clamp(64,1024*1024)};
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 if st.handles.len()+st.events.len()+st.mutexes.len()+st.semaphores.len()+st.pipes.len()+2>1024{sched::set_win_last_error(8);return 0}
 let Some(next_h)=st.next_handle.checked_add(2) else{sched::set_win_last_error(8);return 0};
 let Some(next_pid)=st.next_pipe_id.checked_add(1) else{sched::set_win_last_error(8);return 0};
 let read_h=st.next_handle;
 let write_h=read_h+1;
 let pipe_id=st.next_pipe_id;
 if !p.space.lock().copy_out(read_out as u64,&read_h.to_le_bytes())||!p.space.lock().copy_out(write_out as u64,&write_h.to_le_bytes()) {
  sched::set_win_last_error(998);
  return 0;
 }
 st.next_handle=next_h;
 st.next_pipe_id=next_pid;
 st.pipes.insert(read_h,PipeEnd{id:pipe_id,writable:false});
 st.pipes.insert(write_h,PipeEnd{id:pipe_id,writable:true});
 st.pipe_buffers.insert(pipe_id,PipeBuffer{data:VecDeque::new(),cap,read_open:true,write_open:true});
 sched::set_win_last_error(0);
 1
}

fn write_pipe(p:&process::Process,h:u32,ptr:u32,len:u32,out:u32)->u32 {
 if out==0||(len>0&&ptr==0)||len>65536{sched::set_win_last_error(87);return 0}
 let bytes=if len==0{Vec::new()}else{match crate::syscall::copy_in(p,ptr as u64,len as u64){Ok(b)=>b,Err(_)=>{sched::set_win_last_error(998);return 0}}};
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 let Some(end)=st.pipes.get(&h) else{sched::set_win_last_error(6);return 0};
 if !end.writable{sched::set_win_last_error(5);return 0}
 let Some(buf)=st.pipe_buffers.get_mut(&end.id) else{sched::set_win_last_error(6);return 0};
 if !buf.read_open{sched::set_win_last_error(109);return 0}
 let avail_cap=buf.cap.saturating_sub(buf.data.len());
 let count=bytes.len().min(avail_cap);
 buf.data.extend(&bytes[..count]);
 if !p.space.lock().copy_out(out as u64,&(count as u32).to_le_bytes()){sched::set_win_last_error(998);return 0}
 sched::set_win_last_error(0);
 1
}

fn peek_named_pipe(p:&process::Process,h:u32,buf_ptr:u32,buf_size:u32,bytes_read_ptr:u32,total_avail_ptr:u32,bytes_left_ptr:u32)->u32 {
 let g=p.windows32.lock();
 let Some(st)=g.as_ref() else{return 0};
 let Some(end)=st.pipes.get(&h) else{sched::set_win_last_error(6);return 0};
 if end.writable{sched::set_win_last_error(5);return 0}
 let Some(buf)=st.pipe_buffers.get(&end.id) else{sched::set_win_last_error(6);return 0};
 if buf.data.is_empty()&&!buf.write_open{sched::set_win_last_error(109);return 0}
 let avail=buf.data.len() as u32;
 let to_read=if buf_ptr!=0&&buf_size>0{avail.min(buf_size)}else{0};
 let mut sp=p.space.lock();
 if to_read>0 {
  let peek:Vec<u8>=buf.data.iter().take(to_read as usize).copied().collect();
  if !sp.copy_out(buf_ptr as u64,&peek){sched::set_win_last_error(998);return 0}
 }
 if bytes_read_ptr!=0&&!sp.copy_out(bytes_read_ptr as u64,&to_read.to_le_bytes()){sched::set_win_last_error(998);return 0}
 if total_avail_ptr!=0&&!sp.copy_out(total_avail_ptr as u64,&avail.to_le_bytes()){sched::set_win_last_error(998);return 0}
 if bytes_left_ptr!=0&&!sp.copy_out(bytes_left_ptr as u64,&0u32.to_le_bytes()){sched::set_win_last_error(998);return 0}
 sched::set_win_last_error(0);
 1
}

fn init_srw_lock(p:&process::Process,lock_ptr:u32)->u32 {
 if lock_ptr==0||lock_ptr&3!=0{sched::set_win_last_error(87);return 0}
 if !p.space.lock().copy_out(lock_ptr as u64,&0u32.to_le_bytes()){sched::set_win_last_error(998);return 0}
 if let Some(st)=p.windows32.lock().as_mut(){st.srw_locks.initialize(lock_ptr as u64);}
 0
}

fn acquire_srw_lock_exclusive(p:&process::Process,lock_ptr:u32)->u32 {
 if lock_ptr==0||lock_ptr&3!=0{sched::set_win_last_error(87);return 0}
 if p.space.lock().read_u32(lock_ptr as u64).is_none(){sched::set_win_last_error(998);return 0}
 let tid=sched::current_tid();
 loop {
  let result={
   let mut g=p.windows32.lock();
   let Some(st)=g.as_mut() else{return 0};
   st.srw_locks.try_acquire(lock_ptr as u64,tid,false)
  };
  match result {
   crate::win_critical::EnterResult::Acquired=>return 0,
   crate::win_critical::EnterResult::Busy=>sched::sleep_ms(1),
   crate::win_critical::EnterResult::Invalid=>{sched::set_win_last_error(87);return 0},
  }
 }
}

fn try_acquire_srw_lock_exclusive(p:&process::Process,lock_ptr:u32)->u32 {
 if lock_ptr==0||lock_ptr&3!=0{sched::set_win_last_error(87);return 0}
 if p.space.lock().read_u32(lock_ptr as u64).is_none(){sched::set_win_last_error(998);return 0}
 let tid=sched::current_tid();
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 match st.srw_locks.try_acquire(lock_ptr as u64,tid,false) {
  crate::win_critical::EnterResult::Acquired=>1,
  crate::win_critical::EnterResult::Busy=>0,
  crate::win_critical::EnterResult::Invalid=>{sched::set_win_last_error(87);0},
 }
}

fn acquire_srw_lock_shared(p:&process::Process,lock_ptr:u32)->u32 {
 if lock_ptr==0||lock_ptr&3!=0{sched::set_win_last_error(87);return 0}
 if p.space.lock().read_u32(lock_ptr as u64).is_none(){sched::set_win_last_error(998);return 0}
 let tid=sched::current_tid();
 loop {
  let result={
   let mut g=p.windows32.lock();
   let Some(st)=g.as_mut() else{return 0};
   st.srw_locks.try_acquire(lock_ptr as u64,tid,true)
  };
  match result {
   crate::win_critical::EnterResult::Acquired=>return 0,
   crate::win_critical::EnterResult::Busy=>sched::sleep_ms(1),
   crate::win_critical::EnterResult::Invalid=>{sched::set_win_last_error(87);return 0},
  }
 }
}

fn try_acquire_srw_lock_shared(p:&process::Process,lock_ptr:u32)->u32 {
 if lock_ptr==0||lock_ptr&3!=0{sched::set_win_last_error(87);return 0}
 if p.space.lock().read_u32(lock_ptr as u64).is_none(){sched::set_win_last_error(998);return 0}
 let tid=sched::current_tid();
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 match st.srw_locks.try_acquire(lock_ptr as u64,tid,true) {
  crate::win_critical::EnterResult::Acquired=>1,
  crate::win_critical::EnterResult::Busy=>0,
  crate::win_critical::EnterResult::Invalid=>{sched::set_win_last_error(87);0},
 }
}

fn release_srw_lock_exclusive(p:&process::Process,lock_ptr:u32)->u32 {
 if lock_ptr==0||lock_ptr&3!=0{sched::set_win_last_error(87);return 0}
 let tid=sched::current_tid();
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 if st.srw_locks.release(lock_ptr as u64,tid,false){0}else{sched::set_win_last_error(288);0}
}

fn release_srw_lock_shared(p:&process::Process,lock_ptr:u32)->u32 {
 if lock_ptr==0||lock_ptr&3!=0{sched::set_win_last_error(87);return 0}
 let tid=sched::current_tid();
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 if st.srw_locks.release(lock_ptr as u64,tid,true){0}else{sched::set_win_last_error(288);0}
}

fn alloc_win32_handle(st:&mut State)->Option<u32> {
 let total=st.handles.len()+st.events.len()+st.mutexes.len()+st.semaphores.len()+st.pipes.len()+st.tokens.len()+st.waitable_timers.len()+st.iocps.len();
 if total>=1024{return None}
 let next=st.next_handle.checked_add(1)?;
 let h=st.next_handle;
 st.next_handle=next;
 Some(h)
}

fn encode_sid(auth:[u8;6],subs:&[u32])->Vec<u8> {
 let mut out=Vec::with_capacity(8+subs.len()*4);
 out.push(1);
 out.push(subs.len() as u8);
 out.extend_from_slice(&auth);
 for &s in subs{out.extend_from_slice(&s.to_le_bytes());}
 out
}

fn sid_is_member(uid:u32,auth:[u8;6],subs:&[u32])->bool {
 match (auth,subs) {
  ([0,0,0,0,0,5],[32,544])=>uid==0,
  ([0,0,0,0,0,5],[32,545])=>true,
  ([0,0,0,0,0,5],[11])=>true,
  ([0,0,0,0,0,5],[18])=>uid==0,
  ([0,0,0,0,0,1],[0])=>true,
  _=>false,
 }
}

fn open_process_token(p:&process::Process,proc_h:u32,access:u32,out_ptr:u32)->u32 {
 if proc_h!=u32::MAX{sched::set_win_last_error(6);return 0}
 if out_ptr==0{sched::set_win_last_error(87);return 0}
 if access==0{sched::set_win_last_error(5);return 0}
 let h={
  let mut g=p.windows32.lock();
  let Some(st)=g.as_mut() else{return 0};
  let Some(h)=alloc_win32_handle(st) else{sched::set_win_last_error(8);return 0};
  st.tokens.insert(h,access);
  h
 };
 if !p.space.lock().copy_out(out_ptr as u64,&h.to_le_bytes()){
  if let Some(st)=p.windows32.lock().as_mut(){st.tokens.remove(&h);}
  sched::set_win_last_error(998);
  return 0;
 }
 sched::set_win_last_error(0);
 1
}

fn get_token_information(p:&process::Process,token_h:u32,info_class:u32,buf_ptr:u32,buf_len:u32,ret_len_ptr:u32)->u32 {
 {
  let g=p.windows32.lock();
  let Some(st)=g.as_ref() else{return 0};
  if !st.tokens.contains_key(&token_h){sched::set_win_last_error(6);return 0}
 }
 let mut payload=Vec::new();
 match info_class {
  1=>{
   let sid=if p.uid==0{encode_sid([0,0,0,0,0,5],&[18])}else{encode_sid([0,0,0,0,0,5],&[21,1000,1000,1000,1000+p.uid])};
   let needed=8+sid.len();
   if ret_len_ptr!=0&&!p.space.lock().copy_out(ret_len_ptr as u64,&(needed as u32).to_le_bytes()){sched::set_win_last_error(998);return 0}
   if buf_ptr==0||(buf_len as usize)<needed{sched::set_win_last_error(122);return 0}
   payload.extend_from_slice(&(buf_ptr+8).to_le_bytes());
   payload.extend_from_slice(&0u32.to_le_bytes());
   payload.extend_from_slice(&sid);
  }
  2=>{
   let rid=if p.uid==0{544}else{545};
   let sid=encode_sid([0,0,0,0,0,5],&[32,rid]);
   let needed=12+sid.len();
   if ret_len_ptr!=0&&!p.space.lock().copy_out(ret_len_ptr as u64,&(needed as u32).to_le_bytes()){sched::set_win_last_error(998);return 0}
   if buf_ptr==0||(buf_len as usize)<needed{sched::set_win_last_error(122);return 0}
   payload.extend_from_slice(&1u32.to_le_bytes());
   payload.extend_from_slice(&(buf_ptr+12).to_le_bytes());
   payload.extend_from_slice(&7u32.to_le_bytes());
   payload.extend_from_slice(&sid);
  }
  8|18|20=>{
   let val:u32=match info_class {
    8=>2,
    18=>if p.uid==0{2}else{1},
    _=>u32::from(p.uid==0),
   };
   if ret_len_ptr!=0&&!p.space.lock().copy_out(ret_len_ptr as u64,&4u32.to_le_bytes()){sched::set_win_last_error(998);return 0}
   if buf_ptr==0||buf_len<4{sched::set_win_last_error(122);return 0}
   payload.extend_from_slice(&val.to_le_bytes());
  }
  25=>{
   let level=if p.uid==0{0x3000}else{0x2000};
   let sid=encode_sid([0,0,0,0,0,16],&[level]);
   let needed=8+sid.len();
   if ret_len_ptr!=0&&!p.space.lock().copy_out(ret_len_ptr as u64,&(needed as u32).to_le_bytes()){sched::set_win_last_error(998);return 0}
   if buf_ptr==0||(buf_len as usize)<needed{sched::set_win_last_error(122);return 0}
   payload.extend_from_slice(&(buf_ptr+8).to_le_bytes());
   payload.extend_from_slice(&0x60u32.to_le_bytes());
   payload.extend_from_slice(&sid);
  }
  _=>{sched::set_win_last_error(87);return 0}
 }
 if !p.space.lock().copy_out(buf_ptr as u64,&payload){sched::set_win_last_error(998);return 0}
 sched::set_win_last_error(0);
 1
}

fn allocate_and_initialize_sid(p:&process::Process,auth_ptr:u32,sub_count_raw:u32,subs:[u32;8],out_ptr:u32)->u32 {
 let sub_count=(sub_count_raw&0xff) as usize;
 if auth_ptr==0||out_ptr==0||sub_count>8{sched::set_win_last_error(87);return 0}
 let mut auth=[0u8;6];
 if !p.space.lock().copy_in(auth_ptr as u64,&mut auth){sched::set_win_last_error(998);return 0}
 let sid_bytes=encode_sid(auth,&subs[..sub_count]);
 let sid_ptr=allocate(p,sid_bytes.len() as u32,PROT_R|PROT_W,true);
 if sid_ptr==0{return 0}
 let ok={
  let mut sp=p.space.lock();
  sp.copy_out(sid_ptr as u64,&sid_bytes)&&sp.copy_out(out_ptr as u64,&sid_ptr.to_le_bytes())
 };
 if !ok{
  release(p,sid_ptr,true);
  sched::set_win_last_error(998);
  return 0;
 }
 sched::set_win_last_error(0);
 1
}

fn free_sid(p:&process::Process,sid_ptr:u32)->u32 {
 if sid_ptr!=0{release(p,sid_ptr,true);}
 0
}

fn check_token_membership(p:&process::Process,token_h:u32,sid_ptr:u32,is_member_ptr:u32)->u32 {
 if token_h!=0 {
  let g=p.windows32.lock();
  let Some(st)=g.as_ref() else{return 0};
  if !st.tokens.contains_key(&token_h){sched::set_win_last_error(6);return 0}
 }
 if sid_ptr==0||is_member_ptr==0{sched::set_win_last_error(87);return 0}
 let mut hdr=[0u8;8];
 if !p.space.lock().copy_in(sid_ptr as u64,&mut hdr){sched::set_win_last_error(998);return 0}
 let rev=hdr[0];
 let sub_count=hdr[1] as usize;
 if rev!=1||sub_count>8{sched::set_win_last_error(1337);return 0}
 let mut auth=[0u8;6];
 auth.copy_from_slice(&hdr[2..8]);
 let mut subs=[0u32;8];
 if sub_count>0 {
  let mut raw=[0u8;32];
  if !p.space.lock().copy_in(sid_ptr as u64+8,&mut raw[..sub_count*4]){sched::set_win_last_error(998);return 0}
  for i in 0..sub_count{subs[i]=u32::from_le_bytes([raw[i*4],raw[i*4+1],raw[i*4+2],raw[i*4+3]]);}
 }
 let member=u32::from(sid_is_member(p.uid,auth,&subs[..sub_count]));
 if !p.space.lock().copy_out(is_member_ptr as u64,&member.to_le_bytes()){sched::set_win_last_error(998);return 0}
 sched::set_win_last_error(0);
 1
}

fn create_waitable_timer(p:&process::Process,attrs:u32,manual_reset:u32,name_ptr:u32)->u32 {
 if attrs!=0{sched::set_win_last_error(120);return 0}
 if name_ptr!=0&&read_cstr(p,name_ptr,true).is_none(){sched::set_win_last_error(87);return 0}
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 let Some(h)=alloc_win32_handle(st) else{sched::set_win_last_error(8);return 0};
 st.waitable_timers.insert(h,WaitableTimer{manual_reset:manual_reset!=0,signaled:false,due_ms:None,period_ms:0});
 sched::set_win_last_error(0);
 h
}

fn set_waitable_timer(p:&process::Process,h:u32,due_ptr:u32,period:u32,_apc:u32,_apc_arg:u32,_resume:u32)->u32 {
 let period=period as i32;
 if due_ptr==0||period<0{sched::set_win_last_error(87);return 0}
 let mut b=[0u8;8];
 if !p.space.lock().copy_in(due_ptr as u64,&mut b){sched::set_win_last_error(998);return 0}
 let due_raw=i64::from_le_bytes(b);
 let now=crate::time::uptime_ms();
 let target=if due_raw<0 {
  let delay_ms=((-due_raw) as u64)/10_000;
  now.saturating_add(delay_ms)
 } else {
  now
 };
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 let Some(timer)=st.waitable_timers.get_mut(&h) else{sched::set_win_last_error(6);return 0};
 timer.due_ms=Some(target);
 timer.period_ms=period as u32;
 timer.signaled=target<=now;
 sched::set_win_last_error(0);
 1
}

fn cancel_waitable_timer(p:&process::Process,h:u32)->u32 {
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 let Some(timer)=st.waitable_timers.get_mut(&h) else{sched::set_win_last_error(6);return 0};
 timer.due_ms=None;
 timer.period_ms=0;
 sched::set_win_last_error(0);
 1
}

fn create_io_completion_port(p:&process::Process,file_h:u32,existing:u32,_key:u32,_threads:u32)->u32 {
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 if existing!=0 {
  if file_h==u32::MAX{sched::set_win_last_error(87);return 0}
  if !st.iocps.contains_key(&existing){sched::set_win_last_error(6);return 0}
  sched::set_win_last_error(0);
  return existing;
 }
 let Some(h)=alloc_win32_handle(st) else{sched::set_win_last_error(8);return 0};
 st.iocps.insert(h,IocpQueue{packets:VecDeque::new()});
 sched::set_win_last_error(0);
 h
}

fn post_queued_completion_status(p:&process::Process,port:u32,bytes:u32,key:u32,overlapped:u32)->u32 {
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{return 0};
 let Some(q)=st.iocps.get_mut(&port) else{sched::set_win_last_error(6);return 0};
 if q.packets.len()>=4096{sched::set_win_last_error(8);return 0}
 q.packets.push_back((bytes,key,overlapped));
 sched::set_win_last_error(0);
 1
}

fn get_queued_completion_status(p:&process::Process,port:u32,bytes_ptr:u32,key_ptr:u32,ov_ptr:u32,timeout_ms:u32)->u32 {
 if bytes_ptr==0||key_ptr==0||ov_ptr==0{sched::set_win_last_error(87);return 0}
 let start=crate::time::uptime_ms();
 loop {
  enum Poll { Packet(u32,u32,u32), Empty, Invalid }
  let res={
   let mut g=p.windows32.lock();
   let Some(st)=g.as_mut() else{return 0};
   match st.iocps.get_mut(&port) {
    None=>Poll::Invalid,
    Some(q)=>match q.packets.pop_front() {
     Some((b,k,o))=>Poll::Packet(b,k,o),
     None=>Poll::Empty,
    }
   }
  };
  match res {
   Poll::Invalid=>{sched::set_win_last_error(6);return 0}
   Poll::Packet(b,k,o)=>{
    let mut sp=p.space.lock();
    if !sp.copy_out(bytes_ptr as u64,&b.to_le_bytes())||!sp.copy_out(key_ptr as u64,&k.to_le_bytes())||!sp.copy_out(ov_ptr as u64,&o.to_le_bytes()){
     sched::set_win_last_error(998);
     return 0;
    }
    sched::set_win_last_error(0);
    return 1;
   }
   Poll::Empty=>{
    if timeout_ms==0||(timeout_ms!=u32::MAX&&crate::time::uptime_ms().saturating_sub(start)>=timeout_ms as u64){
     let _=p.space.lock().copy_out(ov_ptr as u64,&0u32.to_le_bytes());
     sched::set_win_last_error(258);
     return 0;
    }
    sched::sleep_ms(1);
   }
  }
 }
}

fn path_file_exists(p:&process::Process,ptr:u32,wide:bool)->u32 {
 let Some(raw)=read_cstr(p,ptr,wide) else{sched::set_win_last_error(87);return 0};
 if raw.is_empty(){sched::set_win_last_error(2);return 0}
 let path=win_path(p,&raw);
 if crate::fs::lookup(&path).is_ok(){sched::set_win_last_error(0);1}else{sched::set_win_last_error(2);0}
}

fn path_combine_str(dir:&str,file:&str)->String {
 let d=dir.replace('/',"\\");
 let f=file.replace('/',"\\");
 let f_bytes=f.as_bytes();
 let has_drive=f_bytes.len()>=2&&f_bytes[0].is_ascii_alphabetic()&&f_bytes[1]==b':';
 let is_unc=f.starts_with("\\\\");
 let raw=if has_drive||is_unc {
  f
 } else if f.starts_with('\\') {
  let d_bytes=d.as_bytes();
  if d_bytes.len()>=2&&d_bytes[0].is_ascii_alphabetic()&&d_bytes[1]==b':' {
   alloc::format!("{}{}",&d[..2],f)
  } else {
   f
  }
 } else if d.is_empty() {
  f
 } else if f.is_empty() {
  d
 } else {
  alloc::format!("{}\\{}",d.trim_end_matches('\\'),f.trim_start_matches('\\'))
 };
 let rb=raw.as_bytes();
 let (prefix,rest)=if rb.len()>=2&&rb[0].is_ascii_alphabetic()&&rb[1]==b':' {
  let rooted=rb.get(2)==Some(&b'\\');
  (alloc::format!("{}{}",&raw[..2],if rooted{"\\"}else{""}),&raw[if rooted{3}else{2}..])
 } else if raw.starts_with("\\\\") {
  (String::from("\\\\"),&raw[2..])
 } else if raw.starts_with('\\') {
  (String::from("\\"),&raw[1..])
 } else {
  (String::new(),raw.as_str())
 };
 let mut parts:Vec<&str>=Vec::new();
 let rooted=!prefix.is_empty();
 for seg in rest.split('\\') {
  match seg {
   ""|"."=>{}
   ".."=>{
    if let Some(&last)=parts.last(){if last!=".."{parts.pop();}else if !rooted{parts.push("..");}}else if !rooted{parts.push("..");}
   }
   _=>parts.push(seg),
  }
 }
 if parts.is_empty()&&!prefix.is_empty(){return prefix}
 alloc::format!("{}{}",prefix,parts.join("\\"))
}

fn path_combine(p:&process::Process,dest:u32,dir_ptr:u32,file_ptr:u32,wide:bool)->u32 {
 if dest==0{sched::set_win_last_error(87);return 0}
 let dir=if dir_ptr!=0{let Some(s)=read_cstr(p,dir_ptr,wide) else{sched::set_win_last_error(87);return 0};s}else{String::new()};
 let file=if file_ptr!=0{let Some(s)=read_cstr(p,file_ptr,wide) else{sched::set_win_last_error(87);return 0};s}else{String::new()};
 let combined=path_combine_str(&dir,&file);
 match write_win_str(p,dest,260,&combined,wide) {
  Ok(n) if n<260=>{sched::set_win_last_error(0);dest}
  _=>{sched::set_win_last_error(87);0}
 }
}

fn known_folder_from_guid(g:&[u8;16])->&'static str {
 let d1=u32::from_le_bytes([g[0],g[1],g[2],g[3]]);
 let d2=u16::from_le_bytes([g[4],g[5]]);
 let d3=u16::from_le_bytes([g[6],g[7]]);
 let d4=[g[8],g[9],g[10],g[11],g[12],g[13],g[14],g[15]];
 match (d1,d2,d3,d4) {
  (0x5E6C858F,0x0E22,0x4760,[0x9A,0xFE,0xEA,0x33,0x17,0xB6,0x71,0x73])=>"C:\\home\\user",
  (0xB4BFCC3A,0xDB2C,0x424C,[0xB0,0x29,0x7F,0xE9,0x9A,0x87,0xC6,0x41])=>"C:\\home\\user\\Desktop",
  (0xFDD39AD0,0x238F,0x46AF,[0xAD,0xB4,0x6C,0x85,0x48,0x03,0x69,0xC7])=>"C:\\home\\user\\Documents",
  (0x374DE290,0x123F,0x4565,[0x91,0x64,0x39,0xC4,0x92,0x5E,0x46,0x7B])=>"C:\\home\\user\\Downloads",
  (0x3EB685DB,0x65F9,0x4CF6,[0xA0,0x3A,0xE3,0xEF,0x65,0x72,0x9F,0x3D])=>"C:\\home\\user\\AppData\\Roaming",
  (0xF1B32785,0x6FBA,0x4FCF,[0x9D,0x55,0x7B,0x8E,0x7F,0x15,0x70,0x91])=>"C:\\home\\user\\AppData\\Local",
  (0x62AB5D82,0xFDC1,0x4DC3,[0xA9,0xDD,0x07,0x0D,0x1D,0x49,0x5D,0x97])=>"C:\\ProgramData",
  (0xF38BF404,0x1D43,0x42F2,[0x93,0x05,0x67,0xDE,0x0B,0x28,0xFC,0x23])=>"C:\\Windows",
  (0x1AC14E77,0x02E7,0x4E5D,[0xB7,0x44,0x2E,0xB1,0xAE,0x51,0x98,0xB7])=>"C:\\Windows\\System32",
  (0xD65231B0,0xB2F1,0x4857,[0xA4,0xCE,0xA8,0xE7,0xC6,0xEA,0x7D,0x27])=>"C:\\Windows\\SysWOW64",
  (0x905E63B6,0xC1BF,0x494E,[0xB2,0x9C,0x65,0xB7,0x32,0xD3,0xD2,0x1A])=>"C:\\Program Files",
  (0x7C5A40EF,0xA0FB,0x4BFC,[0x87,0x4A,0xC0,0xF2,0xE0,0xB9,0xFA,0x8E])=>"C:\\Program Files (x86)",
  _=>"C:\\home\\user",
 }
}

fn sh_get_known_folder_path(p:&process::Process,rfid_ptr:u32,_flags:u32,token_h:u32,out_ptr:u32)->u32 {
 if rfid_ptr==0||out_ptr==0{return 0x8007_0057}
 if token_h!=0&&!p.windows32.lock().as_ref().is_some_and(|st|st.tokens.contains_key(&token_h)){return 0x8007_0006}
 let mut guid=[0u8;16];
 if !p.space.lock().copy_in(rfid_ptr as u64,&mut guid){return 0x8007_0057}
 let folder=known_folder_from_guid(&guid);
 let units:Vec<u16>=folder.encode_utf16().chain(core::iter::once(0)).collect();
 let ptr=allocate(p,(units.len()*2) as u32,PROT_R|PROT_W,true);
 if ptr==0{return 0x8007_000E}
 let mut bytes=Vec::with_capacity(units.len()*2);
 for u in units{bytes.extend_from_slice(&u.to_le_bytes());}
 let ok={
  let mut sp=p.space.lock();
  sp.copy_out(ptr as u64,&bytes)&&sp.copy_out(out_ptr as u64,&ptr.to_le_bytes())
 };
 if !ok{release(p,ptr,true);return 0x8007_0057}
 0
}

fn is_current_process_handle(p:&process::Process,h:u32)->bool {
 h==u32::MAX||h==p.pid as u32
}

fn get_process_memory_info(p:&process::Process,hproc:u32,out_ptr:u32,cb:u32)->u32 {
 if !is_current_process_handle(p,hproc){sched::set_win_last_error(6);return 0}
 if out_ptr==0{sched::set_win_last_error(87);return 0}
 if cb<40{sched::set_win_last_error(122);return 0}
 let ws={
  let g=p.windows32.lock();
  let Some(st)=g.as_ref() else{sched::set_win_last_error(6);return 0};
  let alloc_sz=st.allocations.values().copied().fold(0u32,|a,b|a.saturating_add(b));
  let mod_sz=st.modules.iter().map(|m|m.size).fold(0u32,|a,b|a.saturating_add(b));
  st.exe_size.saturating_add(mod_sz).saturating_add(alloc_sz).max(4096)
 };
 let write_len=if cb>=44{44}else{40};
 let mut buf=[0u8;44];
 buf[0..4].copy_from_slice(&(write_len as u32).to_le_bytes());
 buf[8..12].copy_from_slice(&ws.to_le_bytes());
 buf[12..16].copy_from_slice(&ws.to_le_bytes());
 buf[32..36].copy_from_slice(&ws.to_le_bytes());
 buf[36..40].copy_from_slice(&ws.to_le_bytes());
 if write_len>=44{buf[40..44].copy_from_slice(&ws.to_le_bytes());}
 if !p.space.lock().copy_out(out_ptr as u64,&buf[..write_len]){sched::set_win_last_error(998);return 0}
 sched::set_win_last_error(0);
 1
}

fn enum_processes(p:&process::Process,pids_ptr:u32,cb:u32,needed_ptr:u32)->u32 {
 if needed_ptr==0{sched::set_win_last_error(87);return 0}
 let max_entries=(cb/4) as usize;
 let pids=[p.pid as u32];
 let count=pids.len().min(max_entries);
 if count>0 {
  if pids_ptr==0{sched::set_win_last_error(87);return 0}
  let mut out=Vec::with_capacity(count*4);
  for pid in &pids[..count]{out.extend_from_slice(&pid.to_le_bytes());}
  if !p.space.lock().copy_out(pids_ptr as u64,&out){sched::set_win_last_error(998);return 0}
 }
 let bytes_returned=(count*4) as u32;
 if !p.space.lock().copy_out(needed_ptr as u64,&bytes_returned.to_le_bytes()){sched::set_win_last_error(998);return 0}
 sched::set_win_last_error(0);
 1
}

fn get_module_file_name_ex(p:&process::Process,hproc:u32,hmod:u32,ptr:u32,cap:u32,wide:bool)->u32 {
 if !is_current_process_handle(p,hproc){sched::set_win_last_error(6);return 0}
 get_module_file_name(p,hmod,ptr,cap,wide)
}

fn build_adapters_addresses_block(base_ptr:u32)->[u8;272] {
 let mut buf=[0u8;272];
 buf[0..4].copy_from_slice(&144u32.to_le_bytes());
 buf[4..8].copy_from_slice(&1u32.to_le_bytes());
 buf[12..16].copy_from_slice(&(base_ptr.wrapping_add(208)).to_le_bytes());
 buf[16..20].copy_from_slice(&(base_ptr.wrapping_add(144)).to_le_bytes());
 buf[32..36].copy_from_slice(&(base_ptr.wrapping_add(212)).to_le_bytes());
 buf[36..40].copy_from_slice(&(base_ptr.wrapping_add(214)).to_le_bytes());
 buf[40..44].copy_from_slice(&(base_ptr.wrapping_add(242)).to_le_bytes());
 buf[60..64].copy_from_slice(&65536u32.to_le_bytes());
 buf[64..68].copy_from_slice(&24u32.to_le_bytes());
 buf[68..72].copy_from_slice(&1u32.to_le_bytes());
 // IP_ADAPTER_UNICAST_ADDRESS at +144 (48 bytes)
 buf[144..148].copy_from_slice(&48u32.to_le_bytes());
 buf[152..156].copy_from_slice(&(base_ptr.wrapping_add(192)).to_le_bytes());
 buf[156..160].copy_from_slice(&16u32.to_le_bytes());
 buf[160..164].copy_from_slice(&4u32.to_le_bytes());
 buf[164..168].copy_from_slice(&4u32.to_le_bytes());
 buf[168..172].copy_from_slice(&4u32.to_le_bytes());
 buf[172..176].copy_from_slice(&u32::MAX.to_le_bytes());
 buf[176..180].copy_from_slice(&u32::MAX.to_le_bytes());
 buf[180..184].copy_from_slice(&u32::MAX.to_le_bytes());
 buf[184]=8;
 // sockaddr_in 127.0.0.1 at +192 (16 bytes)
 buf[192..194].copy_from_slice(&2u16.to_le_bytes());
 buf[196..200].copy_from_slice(&[127,0,0,1]);
 // Strings
 buf[208..212].copy_from_slice(b"lo0\0");
 for (i,u) in "HKOS Loopback\0".encode_utf16().enumerate(){buf[214+i*2..216+i*2].copy_from_slice(&u.to_le_bytes());}
 for (i,u) in "Loopback\0".encode_utf16().enumerate(){buf[242+i*2..244+i*2].copy_from_slice(&u.to_le_bytes());}
 buf
}

fn get_adapters_addresses(p:&process::Process,family:u32,_flags:u32,_reserved:u32,out_ptr:u32,size_ptr:u32)->u32 {
 if size_ptr==0{return 87}
 if family!=0&&family!=2&&family!=23{return 87}
 let mut sz_b=[0u8;4];
 if !p.space.lock().copy_in(size_ptr as u64,&mut sz_b){return 87}
 let cap=u32::from_le_bytes(sz_b);
 const NEEDED:u32=272;
 if out_ptr==0||cap<NEEDED {
  let _=p.space.lock().copy_out(size_ptr as u64,&NEEDED.to_le_bytes());
  return 111
 }
 let block=build_adapters_addresses_block(out_ptr);
 let ok={
  let mut sp=p.space.lock();
  sp.copy_out(out_ptr as u64,&block)&&sp.copy_out(size_ptr as u64,&NEEDED.to_le_bytes())
 };
 if !ok{return 87}
 0
}

fn build_adapters_info_block(base_ptr:u32)->[u8;640] {
 let mut buf=[0u8;640];
 buf[8..12].copy_from_slice(b"lo0\0");
 buf[268..282].copy_from_slice(b"HKOS Loopback\0");
 buf[412..416].copy_from_slice(&1u32.to_le_bytes());
 buf[416..420].copy_from_slice(&24u32.to_le_bytes());
 buf[424..428].copy_from_slice(&(base_ptr.wrapping_add(428)).to_le_bytes());
 buf[432..442].copy_from_slice(b"127.0.0.1\0");
 buf[448..458].copy_from_slice(b"255.0.0.0\0");
 buf
}

fn get_adapters_info(p:&process::Process,out_ptr:u32,len_ptr:u32)->u32 {
 if len_ptr==0{return 87}
 let mut len_b=[0u8;4];
 if !p.space.lock().copy_in(len_ptr as u64,&mut len_b){return 87}
 let cap=u32::from_le_bytes(len_b);
 const NEEDED:u32=640;
 if out_ptr==0||cap<NEEDED {
  let _=p.space.lock().copy_out(len_ptr as u64,&NEEDED.to_le_bytes());
  return 111
 }
 let block=build_adapters_info_block(out_ptr);
 let ok={
  let mut sp=p.space.lock();
  sp.copy_out(out_ptr as u64,&block)&&sp.copy_out(len_ptr as u64,&NEEDED.to_le_bytes())
 };
 if !ok{return 87}
 0
}

fn get_user_profile_directory(p:&process::Process,token_h:u32,out_ptr:u32,size_ptr:u32,wide:bool)->u32 {
 if size_ptr==0{sched::set_win_last_error(87);return 0}
 let (valid_token,dir)={
  let g=p.windows32.lock();
  let Some(st)=g.as_ref() else{sched::set_win_last_error(6);return 0};
  let valid=token_h!=0&&st.tokens.contains_key(&token_h);
  let dir=st.env.iter().find(|(n,_)|n.eq_ignore_ascii_case("USERPROFILE")).map(|(_,v)|v.clone()).unwrap_or_else(||String::from("C:\\home\\user"));
  (valid,dir)
 };
 if !valid_token{sched::set_win_last_error(6);return 0}
 let mut cap_b=[0u8;4];
 if !p.space.lock().copy_in(size_ptr as u64,&mut cap_b){sched::set_win_last_error(998);return 0}
 let cap=u32::from_le_bytes(cap_b);
 let need=(if wide{dir.encode_utf16().count()}else{dir.len()}+1) as u32;
 if cap<need {
  let _=p.space.lock().copy_out(size_ptr as u64,&need.to_le_bytes());
  sched::set_win_last_error(122);
  return 0
 }
 if out_ptr==0{sched::set_win_last_error(87);return 0}
 match write_win_str(p,out_ptr,cap,&dir,wide) {
  Ok(_)=>{
   if !p.space.lock().copy_out(size_ptr as u64,&need.to_le_bytes()){sched::set_win_last_error(998);return 0}
   sched::set_win_last_error(0);
   1
  }
  Err(e)=>{sched::set_win_last_error(e);0}
 }
}

fn version_file_exists(p:&process::Process,raw:&str)->bool {
 if raw.is_empty(){return false}
 let leaf=raw.rsplit(['\\','/']).next().unwrap_or(raw);
 if is_builtin_dll(leaf){return true}
 let wp=win_path(p,raw);
 if p.windows32.lock().as_ref().is_some_and(|st|st.exe_path.eq_ignore_ascii_case(&wp)||st.modules.iter().any(|m|m.path.eq_ignore_ascii_case(&wp))){return true}
 crate::fs::lookup(&wp).is_ok()
}

fn build_version_info_block()->[u8;92] {
 let mut buf=[0u8;92];
 buf[0..2].copy_from_slice(&92u16.to_le_bytes());
 buf[2..4].copy_from_slice(&52u16.to_le_bytes());
 buf[4..6].copy_from_slice(&0u16.to_le_bytes());
 for (i,u) in "VS_VERSION_INFO\0".encode_utf16().enumerate(){buf[6+i*2..8+i*2].copy_from_slice(&u.to_le_bytes());}
 // VS_FIXEDFILEINFO at offset 40 (52 bytes)
 let ver_ms=(NT_MAJOR<<16)|NT_MINOR;
 let ver_ls=NT_BUILD<<16;
 buf[40..44].copy_from_slice(&0xFEEF_04BDu32.to_le_bytes());
 buf[44..48].copy_from_slice(&0x0001_0000u32.to_le_bytes());
 buf[48..52].copy_from_slice(&ver_ms.to_le_bytes());
 buf[52..56].copy_from_slice(&ver_ls.to_le_bytes());
 buf[56..60].copy_from_slice(&ver_ms.to_le_bytes());
 buf[60..64].copy_from_slice(&ver_ls.to_le_bytes());
 buf[64..68].copy_from_slice(&0x3fu32.to_le_bytes());
 buf[72..76].copy_from_slice(&0x0004_0004u32.to_le_bytes());
 buf[76..80].copy_from_slice(&1u32.to_le_bytes());
 buf
}

fn get_file_version_info_size(p:&process::Process,filename_ptr:u32,handle_ptr:u32,wide:bool)->u32 {
 if handle_ptr!=0{let _=p.space.lock().copy_out(handle_ptr as u64,&0u32.to_le_bytes());}
 let Some(raw)=read_cstr(p,filename_ptr,wide) else{sched::set_win_last_error(87);return 0};
 if !version_file_exists(p,&raw){sched::set_win_last_error(2);return 0}
 sched::set_win_last_error(0);
 92
}

fn get_file_version_info(p:&process::Process,filename_ptr:u32,_handle:u32,len:u32,data_ptr:u32,wide:bool)->u32 {
 if data_ptr==0{sched::set_win_last_error(87);return 0}
 let Some(raw)=read_cstr(p,filename_ptr,wide) else{sched::set_win_last_error(87);return 0};
 if !version_file_exists(p,&raw){sched::set_win_last_error(2);return 0}
 if len<92{sched::set_win_last_error(122);return 0}
 let block=build_version_info_block();
 if !p.space.lock().copy_out(data_ptr as u64,&block){sched::set_win_last_error(998);return 0}
 sched::set_win_last_error(0);
 1
}

fn ver_query_value(p:&process::Process,block_ptr:u32,sub_ptr:u32,out_buf_ptr:u32,out_len_ptr:u32,wide:bool)->u32 {
 if block_ptr==0||sub_ptr==0||out_buf_ptr==0{sched::set_win_last_error(87);return 0}
 let Some(sub)=read_cstr(p,sub_ptr,wide) else{sched::set_win_last_error(87);return 0};
 let mut hdr=[0u8;4];
 let mut sig=[0u8;4];
 {
  let mut sp=p.space.lock();
  if !sp.copy_in(block_ptr as u64,&mut hdr)||!sp.copy_in(block_ptr as u64+40,&mut sig){sched::set_win_last_error(998);return 0}
 }
 let w_len=u16::from_le_bytes([hdr[0],hdr[1]]);
 let w_val=u16::from_le_bytes([hdr[2],hdr[3]]);
 if w_len<92||w_val!=52||u32::from_le_bytes(sig)!=0xFEEF_04BD{sched::set_win_last_error(1813);return 0}
 if sub=="\\" {
  let fixed_ptr=block_ptr.wrapping_add(40);
  let mut sp=p.space.lock();
  if !sp.copy_out(out_buf_ptr as u64,&fixed_ptr.to_le_bytes()){sched::set_win_last_error(998);return 0}
  if out_len_ptr!=0&&!sp.copy_out(out_len_ptr as u64,&52u32.to_le_bytes()){sched::set_win_last_error(998);return 0}
  sched::set_win_last_error(0);
  return 1
 }
 sched::set_win_last_error(1813);
 0
}

fn dwm_is_composition_enabled(p:&process::Process,enabled_ptr:u32)->u32 {
 if enabled_ptr==0{return 0x8007_0057}
 if !p.space.lock().copy_out(enabled_ptr as u64,&0u32.to_le_bytes()){return 0x8000_4003}
 0
}

fn dwm_get_window_attribute(p:&process::Process,hwnd:u32,attr:u32,out_ptr:u32,cb:u32)->u32 {
 if hwnd==0||out_ptr==0{return 0x8007_0057}
 let rect={
  let g=p.windows32.lock();
  let Some(st)=g.as_ref() else{return 0x8007_0006};
  let Some(r)=window_screen_rect(st,hwnd) else{return 0x8007_0006};
  r
 };
 match attr {
  1|14 => {
   if cb<4{return 0x8007_007A}
   if !p.space.lock().copy_out(out_ptr as u64,&0u32.to_le_bytes()){return 0x8000_4003}
   0
  }
  9 => {
   if cb<16{return 0x8007_007A}
   let mut b=[0u8;16];
   for (i,v) in rect.into_iter().enumerate(){b[i*4..i*4+4].copy_from_slice(&v.to_le_bytes());}
   if !p.space.lock().copy_out(out_ptr as u64,&b){return 0x8000_4003}
   0
  }
  _ => 0x8007_0057,
 }
}

fn dwm_set_window_attribute(p:&process::Process,hwnd:u32,_attr:u32,in_ptr:u32,cb:u32)->u32 {
 if hwnd==0||in_ptr==0||cb==0{return 0x8007_0057}
 if !p.windows32.lock().as_ref().is_some_and(|st|st.gui.wins.contains_key(&(hwnd as u64))){return 0x8007_0006}
 let mut tmp=[0u8;64];
 let n=(cb as usize).min(tmp.len());
 if !p.space.lock().copy_in(in_ptr as u64,&mut tmp[..n]){return 0x8000_4003}
 0
}

fn uxtheme_open_theme_data(p:&process::Process,_hwnd:u32,class_ptr:u32)->u32 {
 if class_ptr==0||read_cstr(p,class_ptr,true).is_none(){
  sched::set_win_last_error(87);
  return 0
 }
 sched::set_win_last_error(1168);
 0
}

fn uxtheme_close_theme_data(htheme:u32)->u32 {
 if htheme==0{0}else{0x8007_0006}
}

fn uxtheme_set_window_theme(p:&process::Process,hwnd:u32,sub_app_ptr:u32,sub_id_ptr:u32)->u32 {
 if hwnd==0||!p.windows32.lock().as_ref().is_some_and(|st|st.gui.wins.contains_key(&(hwnd as u64))){return 0x8007_0006}
 if sub_app_ptr!=0&&read_cstr(p,sub_app_ptr,true).is_none(){return 0x8007_0057}
 if sub_id_ptr!=0&&read_cstr(p,sub_id_ptr,true).is_none(){return 0x8007_0057}
 0
}

fn secur32_format_user_name(fmt:u32,computer:&str,user:&str)->Option<String> {
 match fmt {
  2|12 => Some(alloc::format!("{}\\{}",computer,user)),
  3 => Some(String::from(user)),
  8 => Some(alloc::format!("{}@hkos.local",user)),
  1|6|7|9|10 => Some(alloc::format!("{}\\{}",computer,user)),
  _ => None,
 }
}

fn get_user_name_ex(p:&process::Process,fmt:u32,buf_ptr:u32,size_ptr:u32,wide:bool)->u32 {
 if size_ptr==0{sched::set_win_last_error(87);return 0}
 let (computer,user)={
  let g=p.windows32.lock();
  let env=g.as_ref().map(|st|&st.env);
  let comp=env.and_then(|e|e.iter().find(|(n,_)|n.eq_ignore_ascii_case("COMPUTERNAME")).map(|(_,v)|v.clone())).unwrap_or_else(||String::from("HKOS"));
  let usr=env.and_then(|e|e.iter().find(|(n,_)|n.eq_ignore_ascii_case("USERNAME")).map(|(_,v)|v.clone())).unwrap_or_else(||String::from("user"));
  (comp,usr)
 };
 let Some(val)=secur32_format_user_name(fmt,&computer,&user) else{sched::set_win_last_error(87);return 0};
 let mut cap_b=[0u8;4];
 if !p.space.lock().copy_in(size_ptr as u64,&mut cap_b){sched::set_win_last_error(998);return 0}
 let cap=u32::from_le_bytes(cap_b);
 let chars=if wide{val.encode_utf16().count()}else{val.len()} as u32;
 let need=chars+1;
 if cap<need {
  let _=p.space.lock().copy_out(size_ptr as u64,&need.to_le_bytes());
  sched::set_win_last_error(234);
  return 0
 }
 if buf_ptr==0{sched::set_win_last_error(87);return 0}
 match write_win_str(p,buf_ptr,cap,&val,wide) {
  Ok(_)=>{
   if !p.space.lock().copy_out(size_ptr as u64,&chars.to_le_bytes()){sched::set_win_last_error(998);return 0}
   sched::set_win_last_error(0);
   1
  }
  Err(e)=>{sched::set_win_last_error(e);0}
 }
}

fn dbghelp_sym_initialize(p:&process::Process,hproc:u32,search_path_ptr:u32,_invade:u32)->u32 {
 if hproc==0{sched::set_win_last_error(87);return 0}
 if search_path_ptr!=0&&read_cstr(p,search_path_ptr,false).is_none(){sched::set_win_last_error(87);return 0}
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{sched::set_win_last_error(6);return 0};
 if st.sym_procs.contains(&hproc){sched::set_win_last_error(87);return 0}
 st.sym_procs.push(hproc);
 sched::set_win_last_error(0);
 1
}

fn dbghelp_sym_cleanup(p:&process::Process,hproc:u32)->u32 {
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{sched::set_win_last_error(6);return 0};
 if let Some(pos)=st.sym_procs.iter().position(|&h|h==hproc) {
  st.sym_procs.swap_remove(pos);
  sched::set_win_last_error(0);
  1
 } else {
  sched::set_win_last_error(6);
  0
 }
}

fn dbghelp_sym_set_options(p:&process::Process,options:u32)->u32 {
 let mut g=p.windows32.lock();
 if let Some(st)=g.as_mut(){st.sym_options=options;}
 options
}

fn dbghelp_sym_get_options(p:&process::Process)->u32 {
 p.windows32.lock().as_ref().map(|st|st.sym_options).unwrap_or(0)
}

fn call_nt_power_information(p:&process::Process,level:u32,_in_buf:u32,_in_len:u32,out_buf:u32,out_len:u32)->u32 {
 const STATUS_SUCCESS:u32=0;
 const STATUS_NOT_IMPLEMENTED:u32=0xC000_0002;
 const STATUS_ACCESS_VIOLATION:u32=0xC000_0005;
 const STATUS_BUFFER_TOO_SMALL:u32=0xC000_0023;
 match level {
  11 => {
   if out_buf==0||out_len<24{return STATUS_BUFFER_TOO_SMALL}
   let mut b=[0u8;24];
   b[4..8].copy_from_slice(&2000u32.to_le_bytes());
   b[8..12].copy_from_slice(&2000u32.to_le_bytes());
   b[12..16].copy_from_slice(&2000u32.to_le_bytes());
   b[16..20].copy_from_slice(&1u32.to_le_bytes());
   b[20..24].copy_from_slice(&1u32.to_le_bytes());
   if !p.space.lock().copy_out(out_buf as u64,&b){return STATUS_ACCESS_VIOLATION}
   STATUS_SUCCESS
  }
  4 => {
   if out_buf==0||out_len<76{return STATUS_BUFFER_TOO_SMALL}
   let b=[0u8;76];
   if !p.space.lock().copy_out(out_buf as u64,&b){return STATUS_ACCESS_VIOLATION}
   STATUS_SUCCESS
  }
  5 => {
   if out_buf==0||out_len<32{return STATUS_BUFFER_TOO_SMALL}
   let mut b=[0u8;32];
   b[0]=1;
   if !p.space.lock().copy_out(out_buf as u64,&b){return STATUS_ACCESS_VIOLATION}
   STATUS_SUCCESS
  }
  16 => {
   if out_buf==0||out_len<4{return STATUS_BUFFER_TOO_SMALL}
   if !p.space.lock().copy_out(out_buf as u64,&0u32.to_le_bytes()){return STATUS_ACCESS_VIOLATION}
   STATUS_SUCCESS
  }
  _ => STATUS_NOT_IMPLEMENTED,
 }
}

fn inet_open(p:&process::Process,agent_ptr:u32,wide:bool)->u32 {
 if agent_ptr!=0&&read_cstr(p,agent_ptr,wide).is_none(){sched::set_win_last_error(87);return 0}
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{sched::set_win_last_error(6);return 0};
 if st.inet_handles.len()>=256{sched::set_win_last_error(8);return 0}
 let h=st.next_inet_handle;
 st.next_inet_handle=st.next_inet_handle.wrapping_add(1);
 st.inet_handles.push(h);
 sched::set_win_last_error(0);
 h
}

fn inet_close_handle(p:&process::Process,handle:u32)->u32 {
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{sched::set_win_last_error(6);return 0};
 if let Some(pos)=st.inet_handles.iter().position(|&h|h==handle) {
  st.inet_handles.swap_remove(pos);
  sched::set_win_last_error(0);
  1
 } else {
  sched::set_win_last_error(6);
  0
 }
}

fn setup_di_get_class_devs(p:&process::Process,_guid:u32,enum_ptr:u32,_hwnd:u32,_flags:u32)->u32 {
 if enum_ptr!=0&&read_cstr(p,enum_ptr,false).is_none(){sched::set_win_last_error(87);return u32::MAX}
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{sched::set_win_last_error(6);return u32::MAX};
 if st.devinfo_sets.len()>=256{sched::set_win_last_error(8);return u32::MAX}
 let h=st.next_devinfo;
 st.next_devinfo=st.next_devinfo.wrapping_add(1);
 st.devinfo_sets.push(h);
 sched::set_win_last_error(0);
 h
}

fn setup_di_destroy_device_info_list(p:&process::Process,devinfo:u32)->u32 {
 let mut g=p.windows32.lock();
 let Some(st)=g.as_mut() else{sched::set_win_last_error(6);return 0};
 if let Some(pos)=st.devinfo_sets.iter().position(|&h|h==devinfo) {
  st.devinfo_sets.swap_remove(pos);
  sched::set_win_last_error(0);
  1
 } else {
  sched::set_win_last_error(6);
  0
 }
}

fn nt_delay_execution(p:&process::Process,_alertable:u32,interval_ptr:u32)->u32 {
 if interval_ptr==0{return 0xC000_000D}
 let mut b=[0u8;8];
 if !p.space.lock().copy_in(interval_ptr as u64,&mut b){return 0xC000_0005}
 let val=i64::from_le_bytes(b);
 if val<0 {
  let ms=((val.unsigned_abs()).saturating_add(9_999))/10_000;
  if ms==0{sched::yield_now();}else{sched::sleep_ms(ms);}
 } else if val==0 {
  sched::yield_now();
 }
 0
}

fn nt_query_performance_counter(p:&process::Process,counter_ptr:u32,freq_ptr:u32)->u32 {
 if counter_ptr==0{return 0xC000_000D}
 let now=crate::time::uptime_ns();
 if !p.space.lock().copy_out(counter_ptr as u64,&now.to_le_bytes()){return 0xC000_0005}
 if freq_ptr!=0&&!p.space.lock().copy_out(freq_ptr as u64,&1_000_000_000u64.to_le_bytes()){return 0xC000_0005}
 0
}

fn nt_yield_execution()->u32 {
 sched::yield_now();
 0
}

fn validate_init_common_controls_ex(dw_size:u32)->bool {
 dw_size==8
}

fn comctl32_init_common_controls()->u32 {
 sched::set_win_last_error(0);
 0
}

fn comctl32_init_common_controls_ex(p:&process::Process,picce:u32)->u32 {
 if picce==0{sched::set_win_last_error(87);return 0}
 let mut b=[0u8;8];
 if !p.space.lock().copy_in(picce as u64,&mut b){sched::set_win_last_error(998);return 0}
 let dw_size=u32::from_le_bytes([b[0],b[1],b[2],b[3]]);
 if !validate_init_common_controls_ex(dw_size){sched::set_win_last_error(87);return 0}
 sched::set_win_last_error(0);
 1
}

fn bstr_alloc_bytes(unit_len:usize)->Option<(u32,u32)> {
 let byte_len=u32::try_from(unit_len.checked_mul(2)?).ok()?;
 let total=byte_len.checked_add(6)?;
 Some((byte_len,total))
}

fn oleaut32_sys_alloc_string(p:&process::Process,psz:u32)->u32 {
 if psz==0{return 0}
 let mut units=Vec::new();
 {
  let mut sp=p.space.lock();
  for i in 0..65536u64 {
   let mut b=[0u8;2];
   if !sp.copy_in(psz as u64+i*2,&mut b){return 0}
   let v=u16::from_le_bytes(b);
   if v==0{break}
   units.push(v);
  }
 }
 let Some((byte_len,total))=bstr_alloc_bytes(units.len()) else{return 0};
 let base=allocate(p,total,PROT_R|PROT_W,true);
 if base==0{return 0}
 let mut raw=Vec::with_capacity(total as usize);
 raw.extend_from_slice(&byte_len.to_le_bytes());
 for u in units{raw.extend_from_slice(&u.to_le_bytes());}
 raw.extend_from_slice(&[0,0]);
 if !p.space.lock().copy_out(base as u64,&raw){
  release(p,base,true);
  return 0;
 }
 base.wrapping_add(4)
}

fn oleaut32_sys_free_string(p:&process::Process,bstr:u32)->u32 {
 if let Some(base)=bstr.checked_sub(4) {
  if bstr!=0{release(p,base,true);}
 }
 0
}

fn oleaut32_sys_string_len(p:&process::Process,bstr:u32)->u32 {
 let Some(base)=bstr.checked_sub(4) else{return 0};
 if bstr==0{return 0}
 let mut b=[0u8;4];
 if !p.space.lock().copy_in(base as u64,&mut b){return 0}
 u32::from_le_bytes(b)/2
}

fn oleaut32_variant_init(p:&process::Process,pvarg:u32)->u32 {
 if pvarg==0{sched::set_win_last_error(87);return 0}
 let zeros=[0u8;16];
 if !p.space.lock().copy_out(pvarg as u64,&zeros){sched::set_win_last_error(998);return 0}
 sched::set_win_last_error(0);
 0
}

fn variant_bstr_ptr(buf:&[u8;16])->Option<u32> {
 let vt=u16::from_le_bytes([buf[0],buf[1]]);
 if vt==8 {
  let ptr=u32::from_le_bytes([buf[8],buf[9],buf[10],buf[11]]);
  if ptr!=0{return Some(ptr)}
 }
 None
}

fn oleaut32_variant_clear(p:&process::Process,pvarg:u32)->u32 {
 if pvarg==0{return 0x8007_0057}
 let mut buf=[0u8;16];
 if !p.space.lock().copy_in(pvarg as u64,&mut buf){return 0x8000_4003}
 if let Some(bstr)=variant_bstr_ptr(&buf) {
  oleaut32_sys_free_string(p,bstr);
 }
 let zeros=[0u8;16];
 if !p.space.lock().copy_out(pvarg as u64,&zeros){return 0x8000_4003}
 0
}

fn shell_drag_accept_files(p:&process::Process,hwnd:u32,_accept:u32)->u32 {
 if hwnd==0||!p.windows32.lock().as_ref().is_some_and(|st|st.gui.wins.contains_key(&(hwnd as u64))) {
  sched::set_win_last_error(1400);
 } else {
  sched::set_win_last_error(0);
 }
 0
}

fn dxgi_create_factory(p:&process::Process,riid:u32,pp_factory:u32)->u32 {
 if riid==0||pp_factory==0{return 0x8007_0057}
 let mut iid=[0u8;16];
 if !p.space.lock().copy_in(riid as u64,&mut iid){return 0x8000_4003}
 if !p.space.lock().copy_out(pp_factory as u64,&0u32.to_le_bytes()){return 0x8000_4003}
 0x887A_0004
}

#[allow(clippy::too_many_arguments)]
fn d3d11_create_device(
 p:&process::Process,
 _adapter:u32,
 _driver_type:u32,
 _software:u32,
 _flags:u32,
 p_feature_levels:u32,
 feature_levels:u32,
 sdk_version:u32,
 pp_device:u32,
 p_feature_level:u32,
 pp_immediate_context:u32,
)->u32 {
 if pp_device!=0&&!p.space.lock().copy_out(pp_device as u64,&0u32.to_le_bytes()){return 0x8000_4003}
 if pp_immediate_context!=0&&!p.space.lock().copy_out(pp_immediate_context as u64,&0u32.to_le_bytes()){return 0x8000_4003}
 if p_feature_level!=0&&!p.space.lock().copy_out(p_feature_level as u64,&0u32.to_le_bytes()){return 0x8000_4003}
 if sdk_version==0||(feature_levels!=0&&p_feature_levels==0){return 0x8007_0057}
 0x887A_0004
}

fn load_string_w(p:&process::Process,_hinst:u32,_uid:u32,lp_buf:u32,cch_buf:i32)->u32 {
 if lp_buf==0||cch_buf<0{sched::set_win_last_error(87);return 0}
 if cch_buf>0 {
  let _=p.space.lock().copy_out(lp_buf as u64,&[0,0]);
 }
 sched::set_win_last_error(1814);
 0
}

fn system_parameters_info_w(p:&process::Process,action:u32,_param:u32,pv_param:u32,_win_ini:u32)->u32 {
 match action {
  0x0030 => { // SPI_GETWORKAREA
   if pv_param==0{sched::set_win_last_error(87);return 0}
   let (sw,sh)=crate::ui::fb::size().unwrap_or((1024,768));
   let mut rect=[0u8;16];
   rect[8..12].copy_from_slice(&(sw as i32).to_le_bytes());
   rect[12..16].copy_from_slice(&(sh.saturating_sub(48) as i32).to_le_bytes());
   if !p.space.lock().copy_out(pv_param as u64,&rect){sched::set_win_last_error(998);return 0}
   sched::set_win_last_error(0);1
  }
  0x0001 | 0x004A | 0x1022 | 0x1024 | 0x100A => { // BEEP, FONTSMOOTHING, FLATMENU, DROPSHADOW, KEYBOARDCUES
   if pv_param==0{sched::set_win_last_error(87);return 0}
   if !p.space.lock().copy_out(pv_param as u64,&1u32.to_le_bytes()){sched::set_win_last_error(998);return 0}
   sched::set_win_last_error(0);1
  }
  0x0068 => { // SPI_GETWHEELSCROLLLINES
   if pv_param==0{sched::set_win_last_error(87);return 0}
   if !p.space.lock().copy_out(pv_param as u64,&3u32.to_le_bytes()){sched::set_win_last_error(998);return 0}
   sched::set_win_last_error(0);1
  }
  0x2006 => { // SPI_GETCARETWIDTH
   if pv_param==0{sched::set_win_last_error(87);return 0}
   if !p.space.lock().copy_out(pv_param as u64,&1u32.to_le_bytes()){sched::set_win_last_error(998);return 0}
   sched::set_win_last_error(0);1
  }
  0x0042 => { // SPI_GETHIGHCONTRAST
   if pv_param==0{sched::set_win_last_error(87);return 0}
   sched::set_win_last_error(0);1
  }
  0x0029 => { // SPI_GETNONCLIENTMETRICS
   if pv_param==0{sched::set_win_last_error(87);return 0}
   let mut sz=[0u8;4];
   if !p.space.lock().copy_in(pv_param as u64,&mut sz){sched::set_win_last_error(998);return 0}
   if u32::from_le_bytes(sz)<340{sched::set_win_last_error(87);return 0}
   sched::set_win_last_error(0);1
  }
  _ => {sched::set_win_last_error(87);0}
 }
}

fn char_lower_w_unit(ch:u16)->u16 {
 if (b'A' as u16..=b'Z' as u16).contains(&ch){ch+32}else{ch}
}

fn char_lower_w(p:&process::Process,lpsz:u32)->u32 {
 if lpsz>>16==0 {
  return char_lower_w_unit(lpsz as u16) as u32;
 }
 let mut sp=p.space.lock();
 for i in 0..4096u64 {
  let mut b=[0u8;2];
  let addr=lpsz as u64+i*2;
  if !sp.copy_in(addr,&mut b){sched::set_win_last_error(998);return lpsz}
  let v=u16::from_le_bytes(b);
  if v==0{break}
  let low=char_lower_w_unit(v);
  if low!=v&&!sp.copy_out(addr,&low.to_le_bytes()){sched::set_win_last_error(998);return lpsz}
 }
 lpsz
}

fn oem_to_char_a(p:&process::Process,src:u32,dst:u32)->u32 {
 if src==0||dst==0{sched::set_win_last_error(87);return 0}
 let mut bytes=Vec::new();
 {
  let mut sp=p.space.lock();
  for i in 0..4096u64 {
   let mut b=[0u8;1];
   if !sp.copy_in(src as u64+i,&mut b){sched::set_win_last_error(998);return 0}
   bytes.push(b[0]);
   if b[0]==0{break}
  }
 }
 if bytes.last()!=Some(&0){bytes.push(0);}
 if !p.space.lock().copy_out(dst as u64,&bytes){sched::set_win_last_error(998);return 0}
 sched::set_win_last_error(0);
 1
}

fn set_user_object_information_w(p:&process::Process,h_obj:u32,_idx:i32,pv_info:u32,len:u32)->u32 {
 if h_obj==0||pv_info==0||len==0{sched::set_win_last_error(87);return 0}
 let probe_len=(len as usize).min(256);
 let mut buf=vec![0u8;probe_len];
 if !p.space.lock().copy_in(pv_info as u64,&mut buf){sched::set_win_last_error(998);return 0}
 sched::set_win_last_error(0);
 1
}

fn set_thread_locale(_locale:u32)->u32 {
 sched::set_win_last_error(0);
 1
}

fn get_windows_directory_a(p:&process::Process,buf_ptr:u32,cap:u32)->u32 {
 match write_win_str(p,buf_ptr,cap,"C:\\Windows",false) {
  Ok(n)=>{sched::set_win_last_error(0);n},
  Err(e)=>{sched::set_win_last_error(e);0},
 }
}

fn locale_info_str(lc_type:u32)->Option<&'static str> {
 let base=lc_type&0x0000_FFFF;
 match base {
  0x0002 | 0x1001 => Some("English"),
  0x000B => Some("437"),
  0x000C => Some(","),
  0x000E => Some("."),
  0x000F => Some(","),
  0x0014 => Some("$"),
  0x001D => Some("/"),
  0x001E => Some(":"),
  0x001F => Some("M/d/yyyy"),
  0x0020 => Some("dddd, MMMM dd, yyyy"),
  0x0059 => Some("en"),
  0x005A => Some("US"),
  0x005C => Some("en-US"),
  0x1003 => Some("h:mm:ss tt"),
  0x1004 => Some("1252"),
  _ => None,
 }
}

fn get_locale_info_a(p:&process::Process,_locale:u32,lc_type:u32,lp_data:u32,cch_data:i32)->u32 {
 if cch_data<0{sched::set_win_last_error(87);return 0}
 let Some(val)=locale_info_str(lc_type) else{sched::set_win_last_error(87);return 0};
 let need=(val.len()+1) as u32;
 if cch_data==0{sched::set_win_last_error(0);return need}
 if lp_data==0{sched::set_win_last_error(87);return 0}
 if (cch_data as u32)<need{sched::set_win_last_error(122);return 0}
 let mut buf=Vec::with_capacity(need as usize);
 buf.extend_from_slice(val.as_bytes());
 buf.push(0);
 if !p.space.lock().copy_out(lp_data as u64,&buf){sched::set_win_last_error(998);return 0}
 sched::set_win_last_error(0);
 need
}

fn lc_map_string_units(flags:u32,units:&[u16])->Vec<u16> {
 let to_lower=flags&0x0000_0100!=0;
 let to_upper=flags&0x0000_0200!=0;
 units.iter().map(|&u| {
  if to_lower{char_lower_w_unit(u)}
  else if to_upper && (b'a' as u16..=b'z' as u16).contains(&u){u-32}
  else{u}
 }).collect()
}

fn lc_map_string_w(p:&process::Process,_locale:u32,flags:u32,src:u32,cch_src:i32,dst:u32,cch_dst:i32)->u32 {
 if src==0||cch_src==0||cch_dst<0{sched::set_win_last_error(87);return 0}
 let mut units=Vec::new();
 {
  let mut sp=p.space.lock();
  if cch_src<0 {
   for i in 0..4096u64 {
    let mut b=[0u8;2];
    if !sp.copy_in(src as u64+i*2,&mut b){sched::set_win_last_error(998);return 0}
    let v=u16::from_le_bytes(b);
    units.push(v);
    if v==0{break}
   }
  } else {
   let n=(cch_src as usize).min(4096);
   for i in 0..n as u64 {
    let mut b=[0u8;2];
    if !sp.copy_in(src as u64+i*2,&mut b){sched::set_win_last_error(998);return 0}
    units.push(u16::from_le_bytes(b));
   }
  }
 }
 let mapped=lc_map_string_units(flags,&units);
 let need=mapped.len() as u32;
 if cch_dst==0{sched::set_win_last_error(0);return need}
 if dst==0||(cch_dst as u32)<need{sched::set_win_last_error(122);return 0}
 let mut out=Vec::with_capacity(mapped.len()*2);
 for u in mapped{out.extend_from_slice(&u.to_le_bytes());}
 if !p.space.lock().copy_out(dst as u64,&out){sched::set_win_last_error(998);return 0}
 sched::set_win_last_error(0);
 need
}

fn lookup_sid_account(auth:[u8;6],subs:&[u32])->(&'static str,&'static str,u32) {
 match (auth,subs) {
  ([0,0,0,0,0,5],[18])=>("SYSTEM","NT AUTHORITY",5),
  ([0,0,0,0,0,5],[32,544])=>("Administrators","BUILTIN",4),
  ([0,0,0,0,0,5],[32,545])=>("Users","BUILTIN",4),
  ([0,0,0,0,0,5],[11])=>("Authenticated Users","NT AUTHORITY",5),
  ([0,0,0,0,0,1],[0])=>("Everyone","",5),
  _=>("user","HKOS",1),
 }
}

fn lookup_account_sid_a(p:&process::Process,_sys:u32,sid_ptr:u32,name_ptr:u32,cch_name_ptr:u32,dom_ptr:u32,cch_dom_ptr:u32,use_ptr:u32)->u32 {
 if sid_ptr==0||cch_name_ptr==0||cch_dom_ptr==0||use_ptr==0{sched::set_win_last_error(87);return 0}
 let mut hdr=[0u8;8];
 if !p.space.lock().copy_in(sid_ptr as u64,&mut hdr){sched::set_win_last_error(998);return 0}
 let rev=hdr[0];
 let sub_count=hdr[1] as usize;
 if rev!=1||sub_count>8{sched::set_win_last_error(1337);return 0}
 let mut auth=[0u8;6];
 auth.copy_from_slice(&hdr[2..8]);
 let mut subs=[0u32;8];
 if sub_count>0 {
  let mut raw=[0u8;32];
  if !p.space.lock().copy_in(sid_ptr as u64+8,&mut raw[..sub_count*4]){sched::set_win_last_error(998);return 0}
  for i in 0..sub_count{subs[i]=u32::from_le_bytes([raw[i*4],raw[i*4+1],raw[i*4+2],raw[i*4+3]]);}
 }
 let (acct,dom,sid_use)=lookup_sid_account(auth,&subs[..sub_count]);
 let mut cap_n_b=[0u8;4];
 let mut cap_d_b=[0u8;4];
 if !p.space.lock().copy_in(cch_name_ptr as u64,&mut cap_n_b)||!p.space.lock().copy_in(cch_dom_ptr as u64,&mut cap_d_b){
  sched::set_win_last_error(998);return 0
 }
 let cap_n=u32::from_le_bytes(cap_n_b);
 let cap_d=u32::from_le_bytes(cap_d_b);
 let need_n=acct.len() as u32+1;
 let need_d=dom.len() as u32+1;
 if cap_n<need_n||cap_d<need_d {
  let mut sp=p.space.lock();
  let _=sp.copy_out(cch_name_ptr as u64,&need_n.to_le_bytes());
  let _=sp.copy_out(cch_dom_ptr as u64,&need_d.to_le_bytes());
  sched::set_win_last_error(122);
  return 0
 }
 if name_ptr==0||dom_ptr==0{sched::set_win_last_error(87);return 0}
 if write_win_str(p,name_ptr,cap_n,acct,false).is_err()||write_win_str(p,dom_ptr,cap_d,dom,false).is_err(){
  sched::set_win_last_error(998);return 0
 }
 let mut sp=p.space.lock();
 if !sp.copy_out(cch_name_ptr as u64,&(acct.len() as u32).to_le_bytes())
  ||!sp.copy_out(cch_dom_ptr as u64,&(dom.len() as u32).to_le_bytes())
  ||!sp.copy_out(use_ptr as u64,&sid_use.to_le_bytes()) {
  sched::set_win_last_error(998);return 0
 }
 sched::set_win_last_error(0);
 1
}

#[allow(clippy::too_many_arguments)]
fn cabinet_fdi_create(p:&process::Process,pfn_alloc:u32,pfn_free:u32,pfn_open:u32,pfn_read:u32,pfn_write:u32,pfn_close:u32,pfn_seek:u32,_cpu_type:u32,perf:u32)->u32 {
 if pfn_alloc==0||pfn_free==0||pfn_open==0||pfn_read==0||pfn_write==0||pfn_close==0||pfn_seek==0 {
  if perf!=0 {
   let mut erf=[0u8;12];
   erf[0..4].copy_from_slice(&10i32.to_le_bytes());
   erf[8..12].copy_from_slice(&1u32.to_le_bytes());
   let _=p.space.lock().copy_out(perf as u64,&erf);
  }
  sched::set_win_last_error(87);
  return 0
 }
 if perf!=0 {
  let _=p.space.lock().copy_out(perf as u64,&[0u8;12]);
 }
 // The cabinet parser exists, but the guest callback and virtual-file FDI
 // bridge do not. Returning a synthetic FDI handle here would be false success.
 sched::set_win_last_error(127);
 0
}

fn cabinet_fdi_copy(_p:&process::Process,hfdi:u32,psz_cab:u32,_psz_path:u32,_flags:u32,pfn_fdin:u32,_pfn_fdid:u32,_pv_user:u32)->u32 {
 if hfdi==0||psz_cab==0||pfn_fdin==0{return 0}
 sched::set_win_last_error(127);
 0
}

fn cabinet_fdi_is_cabinet(p:&process::Process,hfdi:u32,_hf:u32,pfdici:u32)->u32 {
 if hfdi==0||_hf==0{return 0}
 if pfdici!=0 {
  let _=p.space.lock().copy_out(pfdici as u64,&[0u8;20]);
 }
 sched::set_win_last_error(127);
 0
}

fn cabinet_fdi_destroy(hfdi:u32)->u32 {
 if hfdi==0 {0}else{0}
}

#[cfg(test)]
mod tests {
 use super::*;

 #[test]
 fn nonblocking_pe32_lock_apis_have_bounded_thunks() {
  for (offset,name) in [
   (0,"TryEnterCriticalSection"),
   (1,"TryAcquireSRWLockExclusive"),
   (2,"TryAcquireSRWLockShared"),
   (3,"AcquireSRWLockShared"),
   (4,"ReleaseSRWLockShared"),
  ] {
   let slot=APIS.len()+offset;
   assert_eq!(api_slot(name),Some(slot));
   assert_eq!(api_entry(slot),Some((name,4)));
   assert!(api_offset(slot)+16<=0xff00);
  }
  assert_eq!(api_slot("_TryEnterCriticalSection@4"),Some(APIS.len()));
  assert_eq!(api_slot("_TryAcquireSRWLockExclusive@4"),Some(APIS.len()+1));
  assert_eq!(api_slot("_TryAcquireSRWLockShared@4"),Some(APIS.len()+2));
 }

  #[test]
  fn condition_variable_trampolines_match_pe32_signatures() {
   for (offset,name,pop) in [
    (5,"SleepConditionVariableCS",12),
    (6,"WakeConditionVariable",4),
    (7,"WakeAllConditionVariable",4),
    (8,"SleepConditionVariableSRW",16),
   ] {
    let slot=APIS.len()+offset;
    assert_eq!(api_slot(name),Some(slot));
    assert_eq!(api_entry(slot),Some((name,pop)));
    assert!(api_offset(slot)+16<=0xff00);
   }
   assert_eq!(api_slot("_SleepConditionVariableCS@12"),Some(APIS.len()+5));
   assert_eq!(api_slot("_SleepConditionVariableSRW@16"),Some(APIS.len()+8));
  }

 #[test]
 fn nt_virtual_region_span_aligns_fixed_base_and_size() {
  assert_eq!(nt_region_span(0x20001001, 1), Some((0x20001000, 4096)));
  assert_eq!(nt_region_span(0x20001000, 8193), Some((0x20001000, 12288)));
  assert_eq!(nt_region_span(0x20001001, 64 * 1024 * 1024), None);
  assert_eq!(nt_decommit_span(0x20001001, 1), Some((0x20001000, 4096)));
 }

 #[test]
 fn wave9_builtin_dlls_and_api_table() {
  for dll in ["ole32.dll", "OLE32.DLL", "bcrypt.dll", "opengl32.dll"] {
   assert!(is_builtin_dll(dll), "missing builtin dll: {}", dll);
  }
  let expected = [
   ("CoInitialize", 4u16),
   ("CoInitializeEx", 8),
   ("CoUninitialize", 0),
   ("CoTaskMemAlloc", 4),
   ("CoTaskMemFree", 4),
   ("CoCreateGuid", 4),
   ("BCryptGenRandom", 16),
   ("wglCreateContext", 4),
   ("wglMakeCurrent", 8),
   ("wglDeleteContext", 4),
   ("glGetString", 4),
   ("glGetError", 0),
  ];
  assert_eq!(APIS.len(), 338);
  for (name, pop) in expected {
   let slot = APIS.iter().position(|a| a.0 == name && a.1 == pop);
   assert!(slot.is_some(), "missing or mismatched API {}@{}", name, pop);
  }
 }

 #[test]
 fn wave10_seh_wow64_and_gui_api_table() {
  let expected = [
   ("RtlUnwind", 16u16),
   ("RaiseException", 16),
   ("IsWow64Process", 8),
   ("Wow64DisableWow64FsRedirection", 4),
   ("Wow64RevertWow64FsRedirection", 4),
   ("GetSystemWow64DirectoryA", 8),
   ("GetSystemWow64DirectoryW", 8),
   ("GetWindowRect", 8),
   ("GetClientRect", 8),
   ("InvalidateRect", 12),
   ("BeginPaint", 8),
   ("EndPaint", 8),
   ("FillRect", 12),
   ("DrawTextA", 20),
   ("DrawTextW", 20),
   ("GetDlgItem", 8),
   ("SetDlgItemTextA", 12),
   ("EndDialog", 8),
  ];
  for (name, pop) in expected {
   let slot = APIS.iter().position(|a| a.0 == name && a.1 == pop);
   assert!(slot.is_some(), "missing or mismatched API {}@{}", name, pop);
  }
  assert!(api_offset(APIS.len() - 1) + 16 <= 0xff00);
 }

 #[test]
 fn wave11_wow64_and_pipe_sync_api_table() {
  let expected = [
   ("Wow64Transition", 0u16),
   ("NtQuerySystemInformation", 16),
   ("NtQueryInformationProcess", 20),
   ("NtClose", 4),
   ("NtAllocateVirtualMemory", 24),
   ("NtFreeVirtualMemory", 16),
   ("CreatePipe", 16),
   ("PeekNamedPipe", 24),
   ("CreateEventA", 16),
   ("CreateEventW", 16),
   ("SetEvent", 4),
   ("ResetEvent", 4),
   ("CreateMutexA", 12),
   ("CreateMutexW", 12),
   ("ReleaseMutex", 4),
   ("InitializeSRWLock", 4),
   ("AcquireSRWLockExclusive", 4),
   ("ReleaseSRWLockExclusive", 4),
  ];
  assert_eq!(APIS.len(), 338);
  for (name, pop) in expected {
   let slot = APIS.iter().position(|a| a.0 == name && a.1 == pop);
   assert!(slot.is_some(), "missing or mismatched API {}@{}", name, pop);
  }
  assert!(api_offset(APIS.len() - 1) + 16 <= 0xff00);
 }

 #[test]
 fn wave11_ntdll_allowlist_and_pipe_buffer() {
  for api in [
   "Wow64Transition",
   "_Wow64Transition@0",
   "NtQuerySystemInformation",
   "_NtQuerySystemInformation@16",
   "NtQueryInformationProcess",
   "_NtQueryInformationProcess@20",
   "NtClose",
   "_NtClose@4",
   "NtAllocateVirtualMemory",
   "_NtAllocateVirtualMemory@24",
   "NtFreeVirtualMemory",
   "_NtFreeVirtualMemory@16",
  ] {
   assert!(is_ntdll_api(api), "ntdll allowlist missing {}", api);
  }
  assert!(!is_ntdll_api("NtCreateFile"));
  let mut buf = PipeBuffer {
   data: VecDeque::new(),
   cap: 64,
   read_open: true,
   write_open: true,
  };
  buf.data.extend(b"hkos");
  assert_eq!(buf.data.len(), 4);
 }

 #[test]
 fn wave12_security_timer_iocp_path_api_table() {
  assert!(is_builtin_dll("shlwapi.dll"));
  assert!(is_builtin_dll("SHLWAPI.DLL"));
  let expected = [
   ("OpenProcessToken", 12u16),
   ("GetTokenInformation", 20),
   ("AllocateAndInitializeSid", 44),
   ("FreeSid", 4),
   ("CheckTokenMembership", 12),
   ("CreateWaitableTimerW", 12),
   ("SetWaitableTimer", 24),
   ("CancelWaitableTimer", 4),
   ("CreateIoCompletionPort", 16),
   ("PostQueuedCompletionStatus", 16),
   ("GetQueuedCompletionStatus", 20),
   ("PathFileExistsA", 4),
   ("PathFileExistsW", 4),
   ("PathCombineA", 12),
   ("PathCombineW", 12),
   ("SHGetKnownFolderPath", 16),
  ];
  assert_eq!(APIS.len(), 338);
  for (name, pop) in expected {
   let slot = APIS.iter().position(|a| a.0 == name && a.1 == pop);
   assert!(slot.is_some(), "missing or mismatched API {}@{}", name, pop);
  }
  assert!(api_offset(APIS.len() - 1) + 16 <= 0xff00);
 }

 #[test]
 fn wave12_sid_path_combine_and_known_folders() {
  let admin = encode_sid([0, 0, 0, 0, 0, 5], &[32, 544]);
  assert_eq!(admin.len(), 16);
  assert_eq!(admin[0], 1);
  assert_eq!(admin[1], 2);
  assert!(sid_is_member(0, [0, 0, 0, 0, 0, 5], &[32, 544]));
  assert!(!sid_is_member(1000, [0, 0, 0, 0, 0, 5], &[32, 544]));
  assert!(sid_is_member(1000, [0, 0, 0, 0, 0, 1], &[0]));

  assert_eq!(path_combine_str("C:\\foo", "bar\\baz"), "C:\\foo\\bar\\baz");
  assert_eq!(path_combine_str("C:\\foo\\bar", "..\\baz"), "C:\\foo\\baz");
  assert_eq!(path_combine_str("C:\\foo", "\\abs"), "C:\\abs");
  assert_eq!(path_combine_str("C:\\foo", "D:\\other"), "D:\\other");

  let mut local_appdata = [0u8; 16];
  local_appdata[0..4].copy_from_slice(&0xF1B32785u32.to_le_bytes());
  local_appdata[4..6].copy_from_slice(&0x6FBAu16.to_le_bytes());
  local_appdata[6..8].copy_from_slice(&0x4FCFu16.to_le_bytes());
  local_appdata[8..16].copy_from_slice(&[0x9D, 0x55, 0x7B, 0x8E, 0x7F, 0x15, 0x70, 0x91]);
  assert_eq!(known_folder_from_guid(&local_appdata), "C:\\home\\user\\AppData\\Local");
 }

 #[test]
 fn wave13_psapi_iphlpapi_userenv_version_api_table() {
  for dll in ["psapi.dll", "PSAPI.DLL", "iphlpapi.dll", "userenv.dll", "version.dll"] {
   assert!(is_builtin_dll(dll), "missing builtin dll: {}", dll);
  }
  let expected = [
   ("GetProcessMemoryInfo", 12u16),
   ("EnumProcesses", 12),
   ("GetModuleFileNameExA", 16),
   ("GetModuleFileNameExW", 16),
   ("GetAdaptersAddresses", 20),
   ("GetAdaptersInfo", 8),
   ("GetUserProfileDirectoryA", 12),
   ("GetUserProfileDirectoryW", 12),
   ("GetFileVersionInfoSizeA", 8),
   ("GetFileVersionInfoSizeW", 8),
   ("GetFileVersionInfoA", 16),
   ("GetFileVersionInfoW", 16),
   ("VerQueryValueA", 16),
   ("VerQueryValueW", 16),
  ];
  assert_eq!(APIS.len(), 338);
  for (name, pop) in expected {
   let slot = APIS.iter().position(|a| a.0 == name && a.1 == pop);
   assert!(slot.is_some(), "missing or mismatched API {}@{}", name, pop);
  }
  assert!(api_offset(APIS.len() - 1) + 16 <= 0xff00);
 }

 #[test]
 fn wave13_adapters_and_version_blocks() {
  let aa = build_adapters_addresses_block(0x2000_0000);
  assert_eq!(u32::from_le_bytes([aa[0], aa[1], aa[2], aa[3]]), 144);
  assert_eq!(u32::from_le_bytes([aa[4], aa[5], aa[6], aa[7]]), 1);
  assert_eq!(u32::from_le_bytes([aa[12], aa[13], aa[14], aa[15]]), 0x2000_0000 + 208);
  assert_eq!(u32::from_le_bytes([aa[16], aa[17], aa[18], aa[19]]), 0x2000_0000 + 144);
  assert_eq!(u32::from_le_bytes([aa[64], aa[65], aa[66], aa[67]]), 24);
  assert_eq!(u32::from_le_bytes([aa[68], aa[69], aa[70], aa[71]]), 1);
  assert_eq!(&aa[196..200], &[127, 0, 0, 1]);
  assert_eq!(&aa[208..212], b"lo0\0");

  let ai = build_adapters_info_block(0x2000_1000);
  assert_eq!(&ai[8..12], b"lo0\0");
  assert_eq!(u32::from_le_bytes([ai[412], ai[413], ai[414], ai[415]]), 1);
  assert_eq!(u32::from_le_bytes([ai[416], ai[417], ai[418], ai[419]]), 24);
  assert_eq!(u32::from_le_bytes([ai[424], ai[425], ai[426], ai[427]]), 0x2000_1000 + 428);
  assert_eq!(&ai[432..442], b"127.0.0.1\0");
  assert_eq!(&ai[448..458], b"255.0.0.0\0");

  let vi = build_version_info_block();
  assert_eq!(u16::from_le_bytes([vi[0], vi[1]]), 92);
  assert_eq!(u16::from_le_bytes([vi[2], vi[3]]), 52);
  assert_eq!(u32::from_le_bytes([vi[40], vi[41], vi[42], vi[43]]), 0xFEEF_04BD);
  assert_eq!(u32::from_le_bytes([vi[48], vi[49], vi[50], vi[51]]), (NT_MAJOR << 16) | NT_MINOR);
  assert_eq!(u32::from_le_bytes([vi[52], vi[53], vi[54], vi[55]]), NT_BUILD << 16);
 }

 #[test]
 fn wave14_dwm_uxtheme_secur32_dbghelp_api_table() {
  for dll in [
   "dwmapi.dll",
   "DWMAPI.DLL",
   "uxtheme.dll",
   "UXTHEME.DLL",
   "secur32.dll",
   "SECUR32.DLL",
   "dbghelp.dll",
   "DBGHELP.DLL",
  ] {
   assert!(is_builtin_dll(dll), "missing builtin dll: {}", dll);
  }
  let expected = [
   ("DwmIsCompositionEnabled", 4u16),
   ("DwmGetWindowAttribute", 16),
   ("DwmSetWindowAttribute", 16),
   ("DwmFlush", 0),
   ("IsThemeActive", 0),
   ("IsAppThemed", 0),
   ("OpenThemeData", 8),
   ("CloseThemeData", 4),
   ("SetWindowTheme", 12),
   ("GetUserNameExA", 12),
   ("GetUserNameExW", 12),
   ("SymInitialize", 12),
   ("SymCleanup", 4),
   ("SymSetOptions", 4),
   ("SymGetOptions", 0),
  ];
  assert_eq!(APIS.len(), 338);
  for (name, pop) in expected {
   let slot = APIS.iter().position(|a| a.0 == name && a.1 == pop);
   assert!(slot.is_some(), "missing or mismatched API {}@{}", name, pop);
  }
  assert!(api_offset(APIS.len() - 1) + 16 <= 0xff00);
 }

 #[test]
 fn wave14_secur32_name_formats() {
  assert_eq!(secur32_format_user_name(2, "HKOS", "alice").as_deref(), Some("HKOS\\alice"));
  assert_eq!(secur32_format_user_name(3, "HKOS", "alice").as_deref(), Some("alice"));
  assert_eq!(secur32_format_user_name(8, "HKOS", "alice").as_deref(), Some("alice@hkos.local"));
  assert_eq!(secur32_format_user_name(0, "HKOS", "alice"), None);
  assert_eq!(secur32_format_user_name(99, "HKOS", "alice"), None);
 }

 #[test]
 fn wave15_seh_veh_and_gui_api_table() {
  let expected = [
   ("SetUnhandledExceptionFilter", 4u16),
   ("AddVectoredExceptionHandler", 8),
   ("RemoveVectoredExceptionHandler", 4),
   ("MoveWindow", 24),
   ("SetWindowPos", 28),
   ("PostMessageA", 16),
   ("PostMessageW", 16),
   ("SendMessageA", 16),
   ("SendMessageW", 16),
   ("CreateCompatibleDC", 4),
   ("CreateCompatibleBitmap", 12),
   ("SelectObject", 8),
   ("BitBlt", 36),
   ("DeleteDC", 4),
   ("DeleteObject", 4),
   ("CreateSolidBrush", 4),
   ("SetTextColor", 8),
   ("SetBkMode", 8),
  ];
  assert_eq!(APIS.len(), 338);
  for (name, pop) in expected {
   let slot = APIS.iter().position(|a| a.0 == name && a.1 == pop);
   assert!(slot.is_some(), "missing or mismatched API {}@{}", name, pop);
  }
  assert!(api_offset(APIS.len() - 1) + 16 <= 0xff00);
 }

 #[test]
 fn wave15_seh_unwind_flags_and_phase() {
  assert_eq!(seh_unwind_flags(false, false, 0), EH_UNWINDING);
  assert_eq!(seh_unwind_flags(true, false, 0), EH_UNWINDING | EH_EXIT_UNWIND);
  assert_eq!(seh_unwind_flags(false, true, 0), EH_UNWINDING | EH_COLLIDED_UNWIND);
  assert_eq!(seh_unwind_flags(true, true, 1), 1 | EH_UNWINDING | EH_EXIT_UNWIND | EH_COLLIDED_UNWIND);
 }

 #[test]
 fn wave15_gdi_blit_pixels() {
  let src = [0x112233u32, 0x445566, 0x778899, 0xAABBCC];
  let mut dst = [0u32; 16];
  blit_pixels(&mut dst, 4, 4, 1, 1, 2, 2, Some((&src, 2, 2, 0, 0)), 0, 0x00CC_0020);
  assert_eq!(dst[1 * 4 + 1], 0x112233);
  assert_eq!(dst[1 * 4 + 2], 0x445566);
  assert_eq!(dst[2 * 4 + 1], 0x778899);
  assert_eq!(dst[2 * 4 + 2], 0xAABBCC);
  assert_eq!(dst[0], 0);
  // PATCOPY and WHITENESS
  blit_pixels(&mut dst, 4, 4, 0, 0, 1, 1, None, 0xFF0000, 0x00F0_0021);
  assert_eq!(dst[0], 0xFF0000);
  blit_pixels(&mut dst, 4, 4, 0, 0, 1, 1, None, 0, 0x00FF_0062);
  assert_eq!(dst[0], 0x00FF_FFFF);
 }

 #[test]
 fn wave16_win32_dll_matrix_api_table() {
  for dll in [
   "msimg32.dll",
   "MSIMG32.DLL",
   "powrprof.dll",
   "POWRPROF.DLL",
   "winhttp.dll",
   "WINHTTP.DLL",
   "wininet.dll",
   "WININET.DLL",
   "setupapi.dll",
   "SETUPAPI.DLL",
   "wtsapi32.dll",
   "WTSAPI32.DLL",
   "mscoree.dll",
   "MSCOREE.DLL",
   "ntdll.dll",
   "NTDLL.DLL",
  ] {
   assert!(is_builtin_dll(dll), "missing builtin dll: {}", dll);
  }
  let expected = [
   ("AlphaBlend", 44u16),
   ("TransparentBlt", 44),
   ("GradientFill", 24),
   ("CallNtPowerInformation", 20),
   ("WinHttpOpen", 20),
   ("WinHttpCloseHandle", 4),
   ("InternetOpenA", 20),
   ("InternetOpenW", 20),
   ("InternetCloseHandle", 4),
   ("SetupDiGetClassDevsA", 16),
   ("SetupDiDestroyDeviceInfoList", 4),
   ("WTSFreeMemory", 4),
   ("CorExitProcess", 4),
   ("NtDelayExecution", 8),
   ("NtQueryPerformanceCounter", 8),
   ("NtYieldExecution", 0),
  ];
  assert_eq!(APIS.len(), 338);
  for (name, pop) in expected {
   let slot = APIS.iter().position(|a| a.0 == name && a.1 == pop);
   assert!(slot.is_some(), "missing or mismatched API {}@{}", name, pop);
  }
  for api in [
   "NtDelayExecution",
   "_NtDelayExecution@8",
   "NtQueryPerformanceCounter",
   "_NtQueryPerformanceCounter@8",
   "NtYieldExecution",
   "_NtYieldExecution@0",
  ] {
   assert!(is_ntdll_api(api), "ntdll allowlist missing {}", api);
  }
  assert!(api_offset(APIS.len() - 1) + 16 <= 0xff00);
 }

 #[test]
 fn wave16_msimg32_alpha_and_transparent_blt() {
  // AlphaBlend with SourceConstantAlpha = 128 (~50%) over black
  let src = [0x00FF_0000u32];
  let mut dst = [0x0000_00FFu32];
  let ftn = 128u32 << 16;
  alpha_blend_pixels(&mut dst, 1, 1, 0, 0, 1, 1, &src, 1, 1, 0, 0, 1, 1, ftn);
  let r = (dst[0] >> 16) & 0xff;
  let b = dst[0] & 0xff;
  assert!((127..=129).contains(&r), "unexpected red {}", r);
  assert!((126..=128).contains(&b), "unexpected blue {}", b);

  // TransparentBlt skips crTransparent key (0x00FF00FF) and copies others
  let src2 = [0x00FF_00FFu32, 0x0011_2233];
  let mut dst2 = [0x0044_5566u32, 0x0000_0000];
  transparent_blt_pixels(&mut dst2, 2, 1, 0, 0, 2, 1, &src2, 2, 1, 0, 0, 2, 1, 0x00FF_00FF);
  assert_eq!(dst2[0], 0x0044_5566);
  assert_eq!(dst2[1], 0x0011_2233);
 }

 #[test]
 fn wave17_gui_dx_clr_api_table() {
  for dll in [
   "comctl32.dll",
   "COMCTL32.DLL",
   "oleaut32.dll",
   "OLEAUT32.DLL",
   "shell32.dll",
   "SHELL32.DLL",
   "dxgi.dll",
   "DXGI.DLL",
   "d3d11.dll",
   "D3D11.DLL",
  ] {
   assert!(is_builtin_dll(dll), "missing builtin dll: {}", dll);
  }
  let expected = [
   ("InitCommonControls", 0u16),
   ("InitCommonControlsEx", 4),
   ("SysAllocString", 4),
   ("SysFreeString", 4),
   ("SysStringLen", 4),
   ("VariantInit", 4),
   ("VariantClear", 4),
   ("ShellExecuteA", 24),
   ("ShellExecuteW", 24),
   ("SHGetFolderPathA", 20),
   ("SHGetFolderPathW", 20),
   ("DragAcceptFiles", 8),
   ("CreateDXGIFactory", 8),
   ("CreateDXGIFactory1", 8),
   ("D3D11CreateDevice", 40),
  ];
  assert_eq!(APIS.len(), 338);
  for (name, pop) in expected {
   let slot = APIS.iter().position(|a| a.0 == name && a.1 == pop);
   assert!(slot.is_some(), "missing or mismatched API {}@{}", name, pop);
  }
  assert!(api_offset(APIS.len() - 1) + 16 <= 0xff00);
 }

 #[test]
 fn wave17_comctl_and_oleaut_helpers() {
  assert!(validate_init_common_controls_ex(8));
  assert!(!validate_init_common_controls_ex(0));
  assert!(!validate_init_common_controls_ex(4));

  assert_eq!(bstr_alloc_bytes(0), Some((0, 6)));
  assert_eq!(bstr_alloc_bytes(5), Some((10, 16)));

  let mut var = [0u8; 16];
  assert_eq!(variant_bstr_ptr(&var), None);
  var[0..2].copy_from_slice(&8u16.to_le_bytes());
  var[8..12].copy_from_slice(&0x2000_0004u32.to_le_bytes());
  assert_eq!(variant_bstr_ptr(&var), Some(0x2000_0004));
 }

 #[test]
 fn wave18_realapps_api_table() {
  for dll in [
   "gdiplus.dll",
   "GDIPLUS.DLL",
   "imm32.dll",
   "IMM32.DLL",
   "cabinet.dll",
   "CABINET.DLL",
  ] {
   assert!(is_builtin_dll(dll), "missing builtin dll: {}", dll);
  }
  let expected = [
   ("LoadStringW", 16u16),
   ("SystemParametersInfoW", 16),
   ("CharLowerW", 4),
   ("OemToCharA", 8),
   ("SetUserObjectInformationW", 16),
   ("SetThreadLocale", 4),
   ("GetWindowsDirectoryA", 8),
   ("GetLocaleInfoA", 16),
   ("LCMapStringW", 24),
   ("LookupAccountSidA", 28),
   ("FDICreate", 0),
   ("FDICopy", 0),
   ("FDIIsCabinet", 0),
   ("FDIDestroy", 0),
  ];
  assert_eq!(APIS.len(), 338);
  for (name, pop) in expected {
   let slot = APIS.iter().position(|a| a.0 == name && a.1 == pop);
   assert!(slot.is_some(), "missing or mismatched API {}@{}", name, pop);
  }
  assert!(api_offset(APIS.len() - 1) + 16 <= 0xff00);
 }

 #[test]
 fn wave18_realapps_helpers() {
  assert_eq!(char_lower_w_unit(b'A' as u16), b'a' as u16);
  assert_eq!(char_lower_w_unit(b'Z' as u16), b'z' as u16);
  assert_eq!(char_lower_w_unit(b'9' as u16), b'9' as u16);

  assert_eq!(locale_info_str(0x1004), Some("1252"));
  assert_eq!(locale_info_str(0x8000_005C), Some("en-US"));
  assert_eq!(locale_info_str(0x0059), Some("en"));
  assert_eq!(locale_info_str(0xFFFF), None);

  let src = [b'H' as u16, b'e' as u16, b'L' as u16, 0];
  assert_eq!(lc_map_string_units(0x0100, &src), vec![b'h' as u16, b'e' as u16, b'l' as u16, 0]);
  assert_eq!(lc_map_string_units(0x0200, &src), vec![b'H' as u16, b'E' as u16, b'L' as u16, 0]);

  assert_eq!(lookup_sid_account([0, 0, 0, 0, 0, 5], &[18]), ("SYSTEM", "NT AUTHORITY", 5));
  assert_eq!(lookup_sid_account([0, 0, 0, 0, 0, 5], &[32, 544]), ("Administrators", "BUILTIN", 4));
  assert_eq!(lookup_sid_account([0, 0, 0, 0, 0, 9], &[1000]), ("user", "HKOS", 1));
 }
}
