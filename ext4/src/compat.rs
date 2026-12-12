//! alloc/core-only adapters. Filesystem calls must never originate in an IRQ.
pub use core::{cmp,fmt,iter,mem,ops,result,str,time};
pub mod borrow { pub use crate::heap::borrow::*; }
pub mod collections {
    pub use crate::heap::collections::{BTreeMap,BTreeSet};
    pub type HashMap<K,V> = BTreeMap<K,V>;
    pub type HashSet<K> = BTreeSet<K>;
    pub use crate::heap::collections::btree_map;
    pub use crate::heap::collections::btree_map as hash_map;
}
pub mod error { pub use core::error::*; }
pub mod io {
    #[derive(Debug)] pub struct Error(pub &'static str);
    impl Error { pub fn raw_os_error(&self)->Option<i32>{Some(5)} }
    impl core::fmt::Display for Error {
        fn fmt(&self,f:&mut core::fmt::Formatter<'_>)->core::fmt::Result {f.write_str(self.0)}
    }
    impl core::error::Error for Error {}
}
pub mod sync {
    pub use crate::heap::sync::Arc;
    pub use core::sync::atomic;
    use core::{cell::UnsafeCell,mem::MaybeUninit,ops::{Deref,DerefMut},sync::atomic::{AtomicBool,AtomicU8,Ordering}};
    #[derive(Debug)] pub struct PoisonError;
    pub struct Mutex<T> { locked:AtomicBool,value:UnsafeCell<T> }
    unsafe impl<T:Send> Send for Mutex<T>{}
    unsafe impl<T:Send> Sync for Mutex<T>{}
    impl<T> Mutex<T> {
        pub const fn new(value:T)->Self {Self{locked:AtomicBool::new(false),value:UnsafeCell::new(value)}}
        // HKOS panics abort; unwinding through this driver is unsupported.
        pub fn is_poisoned(&self)->bool{false}
        pub fn get_mut(&mut self)->Result<&mut T,PoisonError>{Ok(self.value.get_mut())}
        pub fn lock(&self)->Result<MutexGuard<'_,T>,PoisonError> {
            while self.locked.compare_exchange_weak(false,true,Ordering::Acquire,Ordering::Relaxed).is_err() {core::hint::spin_loop();}
            Ok(MutexGuard(self))
        }
    }
    impl<T:Default> Default for Mutex<T>{fn default()->Self{Self::new(T::default())}}
    impl<T:core::fmt::Debug> core::fmt::Debug for Mutex<T> {
        fn fmt(&self,f:&mut core::fmt::Formatter<'_>)->core::fmt::Result {
            match self.lock(){Ok(g)=>f.debug_tuple("Mutex").field(&*g).finish(),Err(_)=>f.write_str("Mutex")}
        }
    }
    pub struct MutexGuard<'a,T>(&'a Mutex<T>);
    impl<T> Deref for MutexGuard<'_,T> {type Target=T;fn deref(&self)->&T{unsafe{&*self.0.value.get()}}}
    impl<T> DerefMut for MutexGuard<'_,T> {fn deref_mut(&mut self)->&mut T{unsafe{&mut *self.0.value.get()}}}
    impl<T> Drop for MutexGuard<'_,T> {fn drop(&mut self){self.0.locked.store(false,Ordering::Release);}}
    pub struct OnceLock<T>{state:AtomicU8,value:UnsafeCell<MaybeUninit<T>>}
    unsafe impl<T:Send> Send for OnceLock<T>{}
    unsafe impl<T:Send+Sync> Sync for OnceLock<T>{}
    impl<T> OnceLock<T>{
        pub const fn new()->Self{Self{state:AtomicU8::new(0),value:UnsafeCell::new(MaybeUninit::uninit())}}
        pub fn get(&self)->Option<&T>{
            if self.state.load(Ordering::Acquire)==2 {Some(unsafe{(&*self.value.get()).assume_init_ref()})}else{None}
        }
        pub fn get_or_init(&self,f:impl FnOnce()->T)->&T{
            if self.state.compare_exchange(0,1,Ordering::Acquire,Ordering::Acquire).is_ok(){
                unsafe{(*self.value.get()).write(f());}self.state.store(2,Ordering::Release);
            }
            while self.state.load(Ordering::Acquire)!=2{core::hint::spin_loop();}
            unsafe{(&*self.value.get()).assume_init_ref()}
        }
    }
    impl<T> Drop for OnceLock<T>{fn drop(&mut self){if *self.state.get_mut()==2{unsafe{self.value.get_mut().assume_init_drop();}}}}
}