//! The caller supplies a real clock and boot-specific generation seed.
use core::sync::atomic::{AtomicU32,AtomicU64,Ordering};
pub trait Runtime:Send+Sync {
    fn now_unix_seconds(&self)->i64;
    fn next_inode_generation(&self)->u32;
}
/// Read-only/default callers have no host wall-clock dependency. Native write
/// sessions must instead call mount_with_runtime with the HKOS provider.
pub struct SystemRuntime;
static GENERATION:AtomicU32=AtomicU32::new(1);
impl Runtime for SystemRuntime {
    fn now_unix_seconds(&self)->i64{0}
    fn next_inode_generation(&self)->u32{GENERATION.fetch_add(1,Ordering::Relaxed)}
}
static MONOTONIC_MS:AtomicU64=AtomicU64::new(0);
pub fn set_monotonic_ms(ms:u64){MONOTONIC_MS.store(ms,Ordering::Relaxed);}
pub(crate) struct Stopwatch{started:u64}
impl Stopwatch {
    pub(crate) fn start()->Self{Self{started:MONOTONIC_MS.load(Ordering::Relaxed)}}
    pub(crate) fn elapsed(&self)->core::time::Duration{core::time::Duration::from_millis(MONOTONIC_MS.load(Ordering::Relaxed).saturating_sub(self.started))}
}