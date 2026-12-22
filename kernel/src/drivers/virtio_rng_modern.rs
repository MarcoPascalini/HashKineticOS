//! VirtIO 1.x PCI entropy, single request, reset before DMA reclamation.
use crate::mm::{frame,phys_to_virt,paging};
use core::{ptr::{read_volatile,write_volatile},sync::atomic::{fence,Ordering,AtomicBool}};
use super::pci;
static QUARANTINED: AtomicBool = AtomicBool::new(false);
static PNP_MARKED: AtomicBool = AtomicBool::new(false);
fn r8(a:u64)->u8 {unsafe{read_volatile(a as *const u8)}}
fn r16(a:u64)->u16 {unsafe{read_volatile(a as *const u16)}}
fn r32(a:u64)->u32 {unsafe{read_volatile(a as *const u32)}}
fn w8(a:u64,v:u8){unsafe{write_volatile(a as *mut u8,v)}}
fn w16(a:u64,v:u16){unsafe{write_volatile(a as *mut u16,v)}}
fn w32(a:u64,v:u32){unsafe{write_volatile(a as *mut u32,v)}}
fn w64(a:u64,v:u64){w32(a,v as u32);w32(a+4,(v>>32) as u32);}
fn reset(c:u64)->bool {w8(c+20,0);(0..100000).any(|_|{core::hint::spin_loop();r8(c+20)==0})}
fn regions(d:pci::Device)->Option<(u64,u64,u64,u64)> {
    let rd=|o|pci::read32(d.bus,d.dev,d.func,o);
    if rd(4)&0x0010_0000==0{return None;}
    let mut cap=(rd(0x34)&0xfc) as u8;
    let(mut common,mut notify,mut mult,mut notify_len)=(0,0,0,0);
    for _ in 0..48 {
        if !(0x40..=0xec).contains(&cap){break;}
        let hdr=rd(cap);let kind=hdr>>24;let clen=(hdr>>16)&255;
        if hdr&255==9 && clen>=16 && (cap as u32+clen)<=256 && (kind==1 || (kind==2 && clen>=20)) {
            let bar=(rd(cap+4)&255) as u8;
            if bar<6 {
                let lo=rd(0x10+bar*4);let off=rd(cap+8) as u64;let len=rd(cap+12) as u64;
                if lo&1==0 && (lo&6==0 || (lo&6==4 && bar<5)) && len>=if kind==1{56}else{2} && len<=0x100000 {
                    let base=(lo as u64&!15)|if lo&6==4{(rd(0x14+bar*4) as u64)<<32}else{0};
                    if base!=0 {let a=base.checked_add(off)?;if a%4!=0 || a.checked_add(len)?.checked_add(4095)? >= (1u64<<46){return None;}let v=paging::map_mmio(a,len).ok()?;if kind==1{common=v;}else{notify=v;mult=rd(cap+16) as u64;notify_len=len;}}
                }
            }
        }
        cap=((hdr>>8)&0xfc) as u8;
    }
    if common==0||notify==0 {None}else{Some((common,notify,mult,notify_len))}
}
/// Caller serializes against all other entropy requests.
pub(super) fn seed(out:&mut [u8;64])->bool {
    if QUARANTINED.load(Ordering::Acquire){return false;}
    let Some(d)=pci::DEVICES.lock().iter().find(|d|d.vendor==0x1af4 && d.device==0x1044).copied() else{return false;};
    let Some((c,n,m,l))=regions(d) else{return false;};
    let cmd=pci::read32(d.bus,d.dev,d.func,4)&0xffff;
    pci::write32(d.bus,d.dev,d.func,4,cmd|0x406);
    if !reset(c){QUARANTINED.store(true,Ordering::Release);pci::write32(d.bus,d.dev,d.func,4,cmd & !4);return false;}
    let mut dma=None;
    let ok=(||->Option<bool>{
        w8(c+20,3);w32(c,1);if r32(c+4)&1==0{return None;}
        w32(c+8,0);w32(c+12,0);w32(c+8,1);w32(c+12,1);
        w8(c+20,11);if r8(c+20)&8==0{return None;}
        w16(c+22,0);if r16(c+24)==0 || r16(c+28)!=0{return None;}
        w16(c+24,1);w16(c+26,0xffff);w16(c+16,0xffff);
        let off=(r16(c+30) as u64).checked_mul(m)?;if off%2!=0||off.checked_add(2)?>l{return None;}
        let q=frame::alloc()?;dma=Some(q);let v=phys_to_virt(q);
        unsafe{core::ptr::write_bytes(v as *mut u8,0,4096);}
        w64(v,q+128);w32(v+8,64);w16(v+12,2);
        w16(v+16,1);w16(v+20,0);
        w64(c+32,q);w64(c+40,q+16);w64(c+48,q+32);
        w16(c+28,1);w8(c+20,15);
        fence(Ordering::SeqCst);w16(v+18,1);fence(Ordering::SeqCst);w16(n+off,0);
        for _ in 0..2_000_000 {
            if r16(v+34)==1 {fence(Ordering::SeqCst);if r32(v+36)!=0||r32(v+40)!=64{return None;}for(i,b)in out.iter_mut().enumerate(){*b=r8(v+128+i as u64);}return Some(true);}
            core::hint::spin_loop();
        }None
    })().unwrap_or(false);
    if !reset(c){QUARANTINED.store(true,Ordering::Release);pci::write32(d.bus,d.dev,d.func,4,cmd & !4);out.fill(0);return false;}
    fence(Ordering::SeqCst);if let Some(q)=dma{frame::free(q);}
    pci::write32(d.bus,d.dev,d.func,4,cmd);
    if !ok{out.fill(0);}
    else if !PNP_MARKED.swap(true, Ordering::AcqRel) { super::pnp::mark_stateless_ready(d, "virtio-rng"); }
    ok
}
