//! Experimental transitional PCI entropy device. Serialized requests; DMA
//! pages are retained if reset cannot be confirmed, never recycled while live.
use crate::arch::cpu::{inb,inw,outb,outw,outl};
use crate::mm::{frame,phys_to_virt};
use core::ptr::{read_volatile,write_volatile};
use core::sync::atomic::{fence,Ordering,AtomicBool};
static BUSY: AtomicBool = AtomicBool::new(false);
static FAILED_RESET: AtomicBool = AtomicBool::new(false);
static PNP_MARKED: AtomicBool = AtomicBool::new(false);
struct Lease;
impl Drop for Lease { fn drop(&mut self) { BUSY.store(false, Ordering::Release); } }

pub fn seed(out: &mut [u8;64]) -> bool {
    out.fill(0);
    if BUSY.compare_exchange(false,true,Ordering::Acquire,Ordering::Relaxed).is_err() { return false; }
    let _lease = Lease;
    if super::virtio_rng_modern::seed(out) {
        let healthy=out.chunks_exact(8).all(|w| w.iter().any(|&x|x!=0)&&w.iter().any(|&x|x!=255)) && !out.chunks_exact(8).zip(out[8..].chunks_exact(8)).any(|(a,b)|a==b);
        if healthy {return true;}
        out.fill(0);
    }
    if FAILED_RESET.load(Ordering::Acquire) { return false; }
    let Some(d) = super::pci::DEVICES.lock().iter().find(|d| d.vendor==0x1af4 && d.device==0x1005).copied() else { return false; };
    let bar=super::pci::read32(d.bus,d.dev,d.func,0x10);
    if bar&1==0 || bar&!3>0xffe0 || bar&!3==0 {return false;}
    let io=(bar&!3) as u16;
    let cmd=super::pci::read32(d.bus,d.dev,d.func,4)&0xffff;
    super::pci::write32(d.bus,d.dev,d.func,4,cmd|5|0x400);
    unsafe {
        outb(io+0x12,0);
        if !(0..100000).any(|_| inb(io+0x12)==0) {FAILED_RESET.store(true,Ordering::Release);super::pci::write32(d.bus,d.dev,d.func,4,cmd & !4);return false;}
        outb(io+0x12,1);outb(io+0x12,3);outl(io+4,0);outw(io+0xe,0);
        let n=inw(io+0xc) as u64;
        if n==0 || n>1024 || !n.is_power_of_two() {outb(io+0x12,0);return false;}
        let used=(16*n+6+2*n+4095)&!4095;
        let bytes=used+6+8*n;
        let order=((bytes+4095)/4096).next_power_of_two().trailing_zeros() as u8;
        let Some(q)=frame::alloc_order(order) else {outb(io+0x12,0);return false;};
        let Some(b)=frame::alloc() else {frame::free_order(q,order);outb(io+0x12,0);return false;};
        if q>>12>u32::MAX as u64 {frame::free_order(q,order);frame::free(b);outb(io+0x12,0);return false;}
        let v=phys_to_virt(q);let p=phys_to_virt(b);
        core::ptr::write_bytes(v as *mut u8,0,(4096usize)<<order);
        core::ptr::write_bytes(p as *mut u8,0,4096);
        write_volatile(v as *mut u64,b);
        write_volatile((v+8) as *mut u32,64);
        write_volatile((v+12) as *mut u16,2);
        write_volatile((v+16*n) as *mut u16,1); // suppress interrupts
        fence(Ordering::SeqCst);
        write_volatile((v+16*n+2) as *mut u16,1);
        outl(io+8,(q>>12) as u32);outb(io+0x12,7);outw(io+0x10,0);
        let mut ok=false;
        for _ in 0..2_000_000 {
            if read_volatile((v+used+2) as *const u16)==1 {
                fence(Ordering::SeqCst);
                if read_volatile((v+used+4) as *const u32)==0 && read_volatile((v+used+8) as *const u32)==64 {
                    for (i,x) in out.iter_mut().enumerate(){*x=read_volatile((p+i as u64) as *const u8);}
                    ok=out.chunks_exact(8).all(|w| w.iter().any(|&x|x!=0)&&w.iter().any(|&x|x!=255)) && !out.chunks_exact(8).zip(out[8..].chunks_exact(8)).any(|(a,b)|a==b);
                }break;
            }core::hint::spin_loop();
        }
        outb(io+0x12,0);
        if (0..100000).any(|_|inb(io+0x12)==0){fence(Ordering::SeqCst);frame::free_order(q,order);frame::free(b);} else {FAILED_RESET.store(true,Ordering::Release);super::pci::write32(d.bus,d.dev,d.func,4,cmd & !4);ok=false;}
        if !ok {out.fill(0);}
        else if !PNP_MARKED.swap(true, Ordering::AcqRel) { super::pnp::mark_stateless_ready(d, "virtio-rng"); }
        ok
    }
}
