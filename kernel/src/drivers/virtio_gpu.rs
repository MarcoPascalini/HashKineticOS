//! Experimental VirtIO 1.0 PCI 2D scanout. CPU rasterization, device presentation.
use crate::{mm::{frame, phys_to_virt, paging}, sync::SpinLock};
use core::{ptr::{read_volatile,write_volatile},sync::atomic::{fence,Ordering}};
use super::pci;
#[derive(Clone, Copy, Default)]
pub struct PresentStats { pub frames: u64, pub skipped: u64, pub bytes: u64, pub failures: u64, pub device_losses: u64 }
static STATS: SpinLock<PresentStats> = SpinLock::new(PresentStats { frames:0, skipped:0, bytes:0, failures:0, device_losses:0 });
pub fn stats()->PresentStats { *STATS.lock() }
static GPU: SpinLock<Option<Gpu>> = SpinLock::new(None);
fn r8(a:u64)->u8 {unsafe{read_volatile(a as *const u8)}}
fn r16(a:u64)->u16 {unsafe{read_volatile(a as *const u16)}}
fn r32(a:u64)->u32 {unsafe{read_volatile(a as *const u32)}}
fn w8(a:u64,v:u8){unsafe{write_volatile(a as *mut u8,v)}}
fn w16(a:u64,v:u16){unsafe{write_volatile(a as *mut u16,v)}}
fn w32(a:u64,v:u32){unsafe{write_volatile(a as *mut u32,v)}}
fn w64(a:u64,v:u64){w32(a,v as u32);w32(a+4,(v>>32) as u32);}
struct Gpu { common:u64, notify:u64, ring:u64, packet:u64, pixels:u64, width:usize,height:usize, capacity_w:usize, capacity_h:usize, idx:u16, force_upload:bool, queue_failed:bool }
impl Gpu {
    // Two descriptors, one command and one device-writable response. One in flight.
    fn command(&mut self, kind:u32, body:&[u32])->bool {
        if self.queue_failed || body.len()>250{return false;}
        if r8(self.common+20)&0xc0!=0{return false;}
        let p=phys_to_virt(self.packet); let q=phys_to_virt(self.ring);
        unsafe{core::ptr::write_bytes(p as *mut u8,0,4096);}
        w32(p,kind); for (i,v) in body.iter().enumerate(){w32(p+24+i as u64*4,*v);}
        w64(q,self.packet);w32(q+8,(24+body.len()*4) as u32);w16(q+12,1);w16(q+14,1);
        w64(q+16,self.packet+2048);w32(q+24,2048);w16(q+28,2);w16(q+30,0);
        w16(q+32+4+2*(self.idx%2) as u64,0);
        fence(Ordering::SeqCst);self.idx=self.idx.wrapping_add(1);w16(q+34,self.idx);fence(Ordering::SeqCst);w16(self.notify,0);
        for _ in 0..200_000 {if r16(q+4098)==self.idx {fence(Ordering::SeqCst);let used=q+4100+8*((self.idx.wrapping_sub(1))%2) as u64;return r32(used)==0 && r32(used+4)>=24 && r32(p+2048)==0x1100;}core::hint::spin_loop();}
        // A timed-out descriptor may still be owned by the device. Never reuse it.
        self.queue_failed=true; false
    }
    fn upload(&mut self,c:&crate::ui::fb::Canvas,x:usize,y:usize,w:usize,h:usize)->bool {
        let dst=phys_to_virt(self.pixels) as *mut u32;
        // The backing store is also the last successfully uploaded image. Trim unchanged
        // outer rows and columns on full-frame presents; pointer damage stays small.
        let (mut x,mut y,mut w,mut h)=(x,y,w,h);
        if !self.force_upload {
            let mut left=x+w; let mut right=x; let mut top=y+h; let mut bottom=y;
            for row in y..y+h {
                let src=&c.buf[row*c.w+x..row*c.w+x+w];
                let old=unsafe{core::slice::from_raw_parts(dst.add(row*self.capacity_w+x),w)};
                if src==old {continue;}
                let first=src.iter().zip(old).position(|(a,b)|a!=b).unwrap_or(0);
                let last=src.iter().zip(old).rposition(|(a,b)|a!=b).unwrap_or(first);
                left=left.min(x+first);right=right.max(x+last+1);top=top.min(row);bottom=bottom.max(row+1);
            }
            if bottom==y {let mut s=STATS.lock();s.skipped=s.skipped.saturating_add(1);return true;}
            x=left;y=top;w=right-left;h=bottom-top;
        }
        for row in y..y+h {unsafe{core::ptr::copy_nonoverlapping(c.buf.as_ptr().add(row*c.w+x),dst.add(row*self.capacity_w+x),w);}}
        let offset=((y*self.capacity_w+x)*4) as u64;
        let ok=self.command(0x105,&[x as u32,y as u32,w as u32,h as u32,offset as u32,(offset>>32) as u32,1,0]) && self.command(0x104,&[x as u32,y as u32,w as u32,h as u32,1,0]);
        if !ok {self.force_upload=true;}
        if ok {self.force_upload=false;let mut s=STATS.lock();s.frames=s.frames.saturating_add(1);s.bytes=s.bytes.saturating_add((w*h*4) as u64);} ok
    }
}
fn reset_device(common:u64)->bool{
    w8(common+20,0);
    for _ in 0..10000{if r8(common+20)==0{return true;}core::hint::spin_loop();}
    r8(common+20)==0
}
fn setup(d:pci::Device,w:usize,h:usize)->Option<Gpu>{
    let rd=|o|pci::read32(d.bus,d.dev,d.func,o);
    if rd(4)&0x0010_0000==0{return None;}
    let mut cap=(rd(0x34)&0xfc) as u8;let(mut common,mut notify,mut mult,mut notify_len)=(0,0,0,0);
    for _ in 0..48 {if !(0x40..=0xec).contains(&cap){break;}let hdr=rd(cap);if hdr&255==9 {
        let kind=hdr>>24;let clen=(hdr>>16)&255;let bar=(rd(cap+4)&255) as u8;
        if bar<6 && clen>=16 && (kind==1 || (kind==2 && clen>=20)) {
            let lo=rd(0x10+bar*4);let off=rd(cap+8) as u64;let len=rd(cap+12) as u64;
            if lo&1==0 && len>=if kind==1{56}else{2} && len<=0x100000 {
                let base=(lo as u64&!15)|if lo&6==4 && bar<5{(rd(0x14+bar*4) as u64)<<32}else{0};
                if base!=0 {let a=base.checked_add(off)?;let v=paging::map_mmio(a,len).ok()?;if kind==1{common=v;}else{notify=v;mult=rd(cap+16) as u64;notify_len=len;}}
            }
        }
    }cap=((hdr>>8)&0xfc) as u8;}
    if common==0||notify==0{return None;}
    // Write zero to the write-one-to-clear PCI status half.
    pci::write32(d.bus,d.dev,d.func,4,(rd(4)&0xffff)|0x406);
    if !reset_device(common){return None;}
    w8(common+20,3);w32(common,1);if r32(common+4)&1==0{return None;}w32(common+8,0);w32(common+12,0);w32(common+8,1);w32(common+12,1);w8(common+20,11);if r8(common+20)&8==0{return None;}
    w16(common+22,0);if r16(common+24)<2{return None;}w16(common+24,2);w16(common+26,0xffff);w16(common+16,0xffff);
    let off=(r16(common+30) as u64).checked_mul(mult)?;if off.checked_add(2)?>notify_len{return None;}let notify=notify+off;
    let capacity_w=w.max(1920); let capacity_h=h.max(1080);
    let bytes=capacity_w.checked_mul(capacity_h)?.checked_mul(4)?;if bytes==0||bytes>32*1024*1024{return None;}
    let order=(usize::BITS-(bytes.div_ceil(4096)-1).leading_zeros()) as u8;
    let ring=frame::alloc_order(1)?;
    let Some(packet)=frame::alloc() else {frame::free_order(ring,1);return None;};
    let Some(pixels)=frame::alloc_order(order) else {frame::free(packet);frame::free_order(ring,1);return None;};
    unsafe {core::ptr::write_bytes(phys_to_virt(ring) as *mut u8,0,8192);core::ptr::write_bytes(phys_to_virt(pixels) as *mut u8,0,bytes);}
    w16(phys_to_virt(ring)+32,1); // suppress interrupts; polling only
    w64(common+32,ring);w64(common+40,ring+32);w64(common+48,ring+4096);w16(common+28,1);w8(common+20,15);
    let mut g=Gpu{common,notify,ring,packet,pixels,width:w,height:h,capacity_w,capacity_h,idx:0,force_upload:true,queue_failed:false};
    // B8G8R8X8_UNORM matches the Canvas's little-endian 0x00RRGGBB.
    if !g.command(0x101,&[1,2,capacity_w as u32,capacity_h as u32]) || !g.command(0x106,&[1,1,pixels as u32,(pixels>>32) as u32,bytes as u32,0]) || !g.command(0x103,&[0,0,w as u32,h as u32,0,1]) {
        if reset_device(common) {
            frame::free_order(pixels,order);
            frame::free(packet);
            frame::free_order(ring,1);
        } else {
            w8(common+20,0x80);
        }
        return None;
    }
    Some(g)
}
pub fn init(){
    let Some((w,h))=crate::ui::fb::size() else{super::display::sync_virtio_absent();return;};
    let d=pci::DEVICES.lock().iter().find(|d|d.vendor==0x1af4&&d.device==0x1050).copied();
    if let Some(d)=d{
        let g=super::pnp::install(d,"virtio-gpu",|| setup(d,w,h));
        let ok=g.is_some();
        crate::kprintln!("HKOS_GPU virtio2d ready={}",ok);
        *GPU.lock()=g;
        if ok {super::display::sync_virtio_ready(w,h);}
        else {super::display::sync_virtio_init_failed();}
    } else {
        super::display::sync_virtio_absent();
    }
}
/// Safely tear down the VirtIO-GPU device on loss without panicking or dropping user processes.
fn release_gpu(){
    let dev=pci::DEVICES.lock().iter().find(|d|d.vendor==0x1af4&&d.device==0x1050).copied();
    if let Some(d)=dev {super::pnp::lost(d,"virtio-gpu");}
}
pub fn force_device_loss()->bool {
    let old = GPU.lock().take();
    if let Some(mut g) = old {
        g.queue_failed = true;
        w8(g.common + 20, 0x80);
        release_gpu();
        let mut s = STATS.lock();
        s.device_losses = s.device_losses.saturating_add(1);
        true
    } else {
        false
    }
}
/// Attempt to re-probe and re-initialize VirtIO-GPU 2D after device loss.
pub fn try_reinit()->Option<(usize,usize)> {
    let (w,h) = crate::ui::fb::FB.lock().as_ref().map(|f|(f.width,f.height))?;
    let d = pci::DEVICES.lock().iter().find(|d|d.vendor==0x1af4&&d.device==0x1050).copied()?;
    if size().is_some(){return size()}
    let g = super::pnp::install(d,"virtio-gpu",|| setup(d,w,h))?;
    *GPU.lock() = Some(g);
    Some((w,h))
}
pub fn present(c:&crate::ui::fb::Canvas,r:(i32,i32,i32,i32))->bool{
    let mut lock=GPU.lock();let Some(g)=lock.as_mut() else{return false;};
    if g.queue_failed { return false; }
    let r=if g.force_upload {(0,0,g.width as i32,g.height as i32)}else{r};
    let Some((x,y,w,h))=hkos_kernel::damage::clip(r,c.w.min(g.width) as i32,c.h.min(g.height) as i32) else{return true;};
    if g.upload(c,x as usize,y as usize,w as usize,h as usize){
        true
    } else {
        let timed_out = g.queue_failed;
        w8(g.common+20,0x80);
        *lock=None;
        drop(lock);
        release_gpu();
        {
            let mut s=STATS.lock();
            s.failures=s.failures.saturating_add(1);
            s.device_losses=s.device_losses.saturating_add(1);
        }
        let reason = if timed_out {
            hkos_kernel::dx_compat::FallbackReason::QueueTimeout
        } else {
            hkos_kernel::dx_compat::FallbackReason::PresentFailed
        };
        super::display::report_device_loss_with_reason(reason);
        false
    }
}

/// Scanout dimensions, not the boot firmware framebuffer dimensions.
pub fn size()->Option<(usize,usize)> { GPU.lock().as_ref().filter(|g| !g.queue_failed).map(|g|(g.width,g.height)) }
pub fn modes()->alloc::vec::Vec<(usize,usize)> {
    let lock=GPU.lock(); let Some(g)=lock.as_ref().filter(|g| !g.queue_failed) else {return alloc::vec::Vec::new();};
    let mut modes=alloc::vec![(g.width,g.height)];
    for (w,h) in [(800,600),(1024,768),(1280,720),(1366,768),(1600,900),(1920,1080),(2560,1440),(3840,2160)] {
        if w<=g.capacity_w && h<=g.capacity_h && !modes.contains(&(w,h)) {modes.push((w,h));}
    } modes.sort_unstable(); modes
}
pub fn set_mode(w:usize,h:usize)->bool {
    let mut lock=GPU.lock(); let Some(g)=lock.as_mut() else{return false;};
    if g.queue_failed || w==0 || h==0 || w>g.capacity_w || h>g.capacity_h {return false;}
    if !g.command(0x103,&[0,0,w as u32,h as u32,0,1]) {
        if g.queue_failed {
            w8(g.common+20,0x80);
            *lock=None;
            drop(lock);
            release_gpu();
            super::display::report_device_loss_with_reason(hkos_kernel::dx_compat::FallbackReason::QueueTimeout);
        }
        return false;
    }
    g.width=w;g.height=h;g.force_upload=true;true
}

pub fn present_rects(c: &crate::ui::fb::Canvas, rects: &[(i32, i32, i32, i32)]) -> bool {
    if rects.is_empty() { return true; }
    let mut lock = GPU.lock();
    let Some(g) = lock.as_mut() else { return false; };
    if g.queue_failed { return false; }
    let (cw, ch) = (c.w.min(g.width) as i32, c.h.min(g.height) as i32);
    if g.force_upload {
        let Some((x, y, w, h)) = hkos_kernel::damage::clip((0, 0, g.width as i32, g.height as i32), cw, ch) else { return true; };
        if g.upload(c, x as usize, y as usize, w as usize, h as usize) { return true; }
    } else {
        let mut ok = true;
        for &r in rects {
            if let Some((x, y, w, h)) = hkos_kernel::damage::clip(r, cw, ch) {
                if !g.upload(c, x as usize, y as usize, w as usize, h as usize) { ok = false; break; }
            }
        }
        if ok { return true; }
    }
    let timed_out = g.queue_failed;
    w8(g.common + 20, 0x80);
    *lock = None;
    drop(lock);
    release_gpu();
    {
        let mut s = STATS.lock();
        s.failures = s.failures.saturating_add(1);
        s.device_losses = s.device_losses.saturating_add(1);
    }
    let reason = if timed_out {
        hkos_kernel::dx_compat::FallbackReason::QueueTimeout
    } else {
        hkos_kernel::dx_compat::FallbackReason::PresentFailed
    };
    super::display::report_device_loss_with_reason(reason);
    false
}
