// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Executes real kernel VFS, persistence, VM and process code with mock hardware.
#![allow(dead_code)]
extern crate alloc;
pub mod sync {
    pub struct SpinLock<T>(std::sync::Mutex<T>);
    impl<T> SpinLock<T> {
        pub const fn new(v:T)->Self{Self(std::sync::Mutex::new(v))}
        pub fn lock(&self)->std::sync::MutexGuard<'_,T>{self.0.lock().unwrap_or_else(|e|e.into_inner())}
        pub fn try_lock(&self)->Option<std::sync::MutexGuard<'_,T>>{self.0.try_lock().ok()}
    }
}
#[macro_export] macro_rules! kprintln {($($arg:tt)*)=>{std::println!($($arg)*)};}
pub mod syscall {
    pub const EPERM:i64=-1;pub const ENOENT:i64=-2;pub const ESRCH:i64=-3;pub const EINTR:i64=-4;pub const EIO:i64=-5;
    pub const ENOEXEC:i64=-8;pub const EBADF:i64=-9;pub const ECHILD:i64=-10;pub const EAGAIN:i64=-11;pub const ETIMEDOUT:i64=-110;pub const ENOMEM:i64=-12;pub const EFAULT:i64=-14;
    pub const EEXIST:i64=-17;pub const ENOTDIR:i64=-20;pub const EISDIR:i64=-21;pub const EINVAL:i64=-22;pub const EMFILE:i64=-24;pub const ENOSPC:i64=-28;
}
pub mod arch {
    pub mod idt {#[derive(Clone,Copy,Default)] pub struct TrapFrame {pub rax:u64}}
    pub mod cpu {pub fn rdtsc()->u64{1}pub fn flush_tlb(){}pub unsafe fn invlpg(_:u64){}}
    pub mod smp {pub fn shootdown(){}}
}
pub mod sched {
    pub type Pid=u64;pub type Tid=u64;pub const PRIO_UI:u8=0;pub const PRIO_IDLE_WORK:u8=2;
    pub static FAIL_THREAD:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
    pub struct WaitQueue;
    impl WaitQueue {pub const fn new()->Self{Self}pub fn wake_one(&self){}pub fn remove(&self,_:u64){}pub fn wake_all(&self){}pub fn prepare(&self,_:Option<u64>) {}}
    pub fn current_pid()->u64{0}
    pub fn current_tid()->u64{0}
    // No runnable scheduler in this host harness. Never claim a stop acknowledgement.
    pub fn wake_native_suspended(_:u64){}
    pub fn nudge_native_stop(_:u64){}
    pub fn native_stop_counts(_: &[Pid],_:u64,_:bool)->(u64,u64){panic!("native stop accounting requires a real scheduler")}
    pub fn spawn_user(_:u64,_:&str,_:u64,_:crate::arch::idt::TrapFrame,_:bool)->Option<u64>{if FAIL_THREAD.load(std::sync::atomic::Ordering::Relaxed){None}else{Some(1)}}
    pub fn spawn_user_with(a:u64,b:&str,c:u64,d:crate::arch::idt::TrapFrame,e:bool,_:Option<u64>,prep:impl FnOnce(u64)->Result<(),i64>)->Result<u64,i64>{let t=spawn_user(a,b,c,d,e).ok_or(crate::syscall::ENOMEM)?;prep(t)?;Ok(t)}
    pub fn spawn_user_with_gs(a:u64,b:&str,c:u64,d:crate::arch::idt::TrapFrame,e:bool,tls:Option<u64>,gs:Option<u64>,suspended:bool,prep:impl FnOnce(u64)->Result<(),i64>)->Result<u64,i64>{
        let t=spawn_user(a,b,c,d,e).ok_or(crate::syscall::ENOMEM)?;
        if suspended { return Err(crate::syscall::EPERM); }
        let _=(tls,gs);
        prep(t)?;Ok(t)
    }
    pub fn signal_process(_:u64,_:u32)->Result<(),bool>{Ok(())} pub fn wake(_:u64){}
    pub fn user_frame(_:u64,_:u64,_:u64,_:u64)->crate::arch::idt::TrapFrame{Default::default()}
    pub fn kill_process_threads(_:u64)->usize{1} pub fn schedule(){}pub fn reap(){}pub fn current_killed()->bool{false}
    pub fn yield_now(){}pub fn sleep_ms(_:u64){}pub fn spawn_kernel(_:&str,_:extern "C" fn(u64),_:u64,_:u8){}
}
/// Linux personality stand-in: the regressions exercise native processes only.
pub mod linux {
    pub struct State; pub struct PipeEnd;
    pub fn spawn32(_: &str,_:&[u8],_:&[u8],_:u64)->Result<u64,i64>{Err(crate::syscall::ENOEXEC)}
    pub fn thread_cleanup(p:&crate::process::Process,_:u64){assert!(p.linux.lock().is_none());}
    pub fn spawn(_:&str,_:&[u8],_:hkos_kernel::linux_abi::Image,_:&[u8],_:u64)->Result<u64,i64>{Err(crate::syscall::ENOEXEC)}
    pub fn spawn_node(_:&str,_:&alloc::sync::Arc<crate::fs::Node>,_:hkos_kernel::linux_abi::Image,_:&[u8],_:u64)->Result<u64,i64>{Err(crate::syscall::ENOEXEC)}
    pub fn resolve(_:Option<&crate::process::Process>,p:&str,_:bool)->Result<alloc::string::String,i64>{Ok(p.into())}
}
pub mod linux_net { pub struct Socket; }
pub mod linux_tty { pub trait Special: Send + Sync {} }
pub mod windows { pub struct State; pub fn thread_cleanup(p:&crate::process::Process,_:u64,_:i64){assert!(p.windows.lock().is_none());} pub fn is_pe(image: &[u8]) -> bool { image.len()>0x40 && &image[..2]==b"MZ" } pub fn is_clr(_: &[u8]) -> bool { false } pub fn spawn(_: &str, _: &[u8], _: &[u8], _: u64) -> Result<u64, i64> { Err(-8) } }
// Personality and console adapters are host-only; no guest execution is simulated.
pub mod windows32 {
    pub struct State;
    pub fn is_pe32(b:&[u8])->bool { b.get(60..64).and_then(|v|v.try_into().ok()).map(u32::from_le_bytes).and_then(|o|(o as usize).checked_add(24)).and_then(|o|o.checked_add(2).and_then(|e|b.get(o..e))) == Some(&[0x0b,0x01][..]) }
    pub fn spawn(_: &str,_:&[u8],_:&[u8],_:u64)->Result<u64,i64>{Err(crate::syscall::ENOEXEC)}
    pub fn thread_cleanup(p:&crate::process::Process,_:u64,_:i64){assert!(p.windows32.lock().is_none());}
    pub fn thread_reaped(p:&crate::process::Process,_:u64){assert!(p.windows32.lock().is_none());}
}
pub mod console {pub fn bind_new_native_group(_:u64,_:u64){} pub fn release_native_foreground(_:u64){}}
pub mod win_user {
    pub static SHELL_REFRESH: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    pub fn gone(_:u64){panic!("Windows GUI teardown requires a real personality")}
}
#[path="../../../kernel/src/events.rs"] pub mod events;
pub mod audit {pub fn log(_:&str){}}
pub mod tcp {pub fn release_owner(_:u64){}}
pub mod random {pub fn u64()->u64{0}}
pub mod time {pub fn uptime_ms()->u64{1}pub fn ticks()->u64{1}pub fn ms_to_ticks(v:u64)->u64{v}}
pub mod ipc {
    pub struct Endpoint;
    pub struct ShmObject;
    pub fn pi_thread_exit(_:u64,_:u64){}pub fn futex_cleanup(_:u64){}pub fn pi_cleanup(_:u64){}
}
pub mod drivers {pub mod block {
    use crate::sync::SpinLock;
    pub static DISKS:SpinLock<Vec<SpinLock<Disk>>>=SpinLock::new(Vec::new());
    pub fn is_removed(i:usize)->bool{DISKS.lock().get(i).map_or(true,|d| d.lock().removed)}
    pub fn disk_medium(i:usize)->hkos_kernel::drive_letters::MediumKind{DISKS.lock().get(i).map_or(hkos_kernel::drive_letters::MediumKind::Unknown,|d| d.lock().medium)}
    pub struct Disk {
        pub bytes: Vec<u8>,
        pub fail_flush: bool,
        pub fail_read: bool,
        pub removed: bool,
        pub medium: hkos_kernel::drive_letters::MediumKind,
        durable: Option<Vec<u8>>,
        pub write_count: usize,
        pub fail_write_at: Option<usize>,
        pub did_fail_write_at: bool,
        pub flush_count: usize,
        pub fail_flush_at: Option<usize>,
        pub did_fail_flush_at: bool,
        pub fail_flush_after_durable: bool,
    }
    impl Disk {
        pub fn new(bytes: Vec<u8>, fail_flush: bool, fail_read: bool) -> Self {
            Self {
                bytes,
                fail_flush,
                fail_read,
                removed: false,
                medium: hkos_kernel::drive_letters::MediumKind::Fixed,
                durable: None,
                write_count: 0,
                fail_write_at: None,
                did_fail_write_at: false,
                flush_count: 0,
                fail_flush_at: None,
                did_fail_flush_at: false,
                fail_flush_after_durable: false,
            }
        }
        pub fn mark_removed(&mut self) { self.removed = true; }
        pub fn set_medium(&mut self, medium: hkos_kernel::drive_letters::MediumKind) { self.medium = medium; }
        pub fn enable_durability(&mut self) { self.durable = Some(self.bytes.clone()); }
        pub fn power_cut(&mut self) {
            if let Some(durable) = &self.durable { self.bytes.clone_from(durable); }
        }
        pub fn sectors(&self)->u64{if self.removed{0}else{self.bytes.len() as u64/512}}
        pub fn read(&mut self,lba:u64,b:&mut[u8])->bool {if self.removed||self.fail_read{return false;}let s=lba as usize*512;let Some(src)=self.bytes.get(s..s+b.len())else{return false;};b.copy_from_slice(src);true}
        pub fn write(&mut self,lba:u64,b:&[u8])->bool{
            if self.removed { return false; }
            self.write_count = self.write_count.saturating_add(1);
            if self.fail_write_at.is_some_and(|fail_at| self.write_count >= fail_at) {
                self.did_fail_write_at = true;
                return false;
            }
            let s=lba as usize*512;let Some(dst)=self.bytes.get_mut(s..s+b.len())else{return false;};dst.copy_from_slice(b);true
        }
        pub fn flush(&mut self)->bool{
            if self.removed { return false; }
            self.flush_count = self.flush_count.saturating_add(1);
            if self.fail_flush_at == Some(self.flush_count) {
                self.did_fail_flush_at = true;
                if self.fail_flush_after_durable {
                    if let Some(durable) = &mut self.durable { durable.clone_from(&self.bytes); }
                }
                return false;
            }
            if self.fail_flush { return false; }
            if let Some(durable) = &mut self.durable { durable.clone_from(&self.bytes); }
            true
        }
        pub fn model(&self)->alloc::string::String{"mock".into()} pub fn serial(&self)->alloc::string::String{"MOCK1".into()}
    }
}}
pub mod mm;
#[path="../../../kernel/src/fs/mod.rs"] pub mod fs;
#[path="../../../kernel/src/process.rs"] pub mod process;
#[cfg(test)] mod tests;
