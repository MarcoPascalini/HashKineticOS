//! AMD PCnet PCI Ethernet, 32-bit software style 2, polled single-frame rings.
use crate::arch::cpu::{inw,outw};
use crate::mm::{frame,phys_ptr};
use core::{ptr::{read_volatile,write_volatile},sync::atomic::{fence,Ordering}};
const N:usize=8;
const OWN:u16=0x8000;
#[repr(C)] #[derive(Clone,Copy)]
struct Desc { addr:u32, count:u16, status:u16, misc:u32, reserved:u32 }
pub struct Nic { port:u16, page:u64, buffers:[u64;N*2], rx:usize, tx:usize, pub mac:[u8;6] }
impl Nic {
    fn csr(&self,i:u16)->u16 { unsafe {outw(self.port+0x12,i);inw(self.port+0x10)} }
    fn set(&self,i:u16,v:u16) { unsafe {outw(self.port+0x12,i);outw(self.port+0x10,v);} }
    fn bcr(&self,i:u16)->u16 { unsafe {outw(self.port+0x12,i);inw(self.port+0x16)} }
    fn set_bcr(&self,i:u16,v:u16) { unsafe {outw(self.port+0x12,i);outw(self.port+0x16,v);} }
    fn desc(&self,tx:bool,i:usize)->*mut Desc {phys_ptr::<Desc>(self.page+32+if tx {128}else{0}).wrapping_add(i)}
    fn reset_desc(&self,tx:bool,i:usize,len:usize,status:u16) {unsafe {let d=self.desc(tx,i);write_volatile(d,Desc{addr:self.buffers[i+if tx {N}else{0}] as u32,count:0xf000|((0u16.wrapping_sub(len as u16))&0xfff),status:0,misc:0,reserved:0});fence(Ordering::Release);write_volatile(core::ptr::addr_of_mut!((*d).status),status);}}
    pub fn link_up(&self)->bool { self.bcr(4)&0x8000!=0 }
    pub fn send(&mut self,f:&[u8])->bool {if !(14..=1518).contains(&f.len()){return false;} let i=self.tx;let d=self.desc(true,i);if unsafe{read_volatile(core::ptr::addr_of!((*d).status))}&OWN!=0{return false;} fence(Ordering::Acquire);unsafe{core::ptr::copy_nonoverlapping(f.as_ptr(),phys_ptr::<u8>(self.buffers[N+i]),f.len());} self.reset_desc(true,i,f.len(),OWN|0x0300);self.set(0,0x000a);self.tx=(i+1)%N;true}
    pub fn recv(&mut self,out:&mut alloc::vec::Vec<u8>)->bool {let i=self.rx;let d=self.desc(false,i);let status=unsafe{read_volatile(core::ptr::addr_of!((*d).status))};if status&OWN!=0{return false;}fence(Ordering::Acquire);let len=(unsafe{read_volatile(core::ptr::addr_of!((*d).misc))}&0xfff) as usize;out.clear();if status&0x4300==0x0300 && (18..=1522).contains(&len){out.extend_from_slice(unsafe{core::slice::from_raw_parts(phys_ptr::<u8>(self.buffers[i]),len-4)});}self.reset_desc(false,i,2048,OWN);self.rx=(i+1)%N;true}
}
fn dma()->Option<u64>{let p=frame::alloc()?;if p>0xffff_f000{frame::free(p);None}else{Some(p)}}
pub fn init_pci(d:super::pci::Device)->Option<Nic>{
    let bar=super::pci::read32(d.bus,d.dev,d.func,0x10);if bar&1==0||bar&!3>0xffe0||bar&!3==0{return None;}
    let port=(bar&!3) as u16;
    let cmd=super::pci::read32(d.bus,d.dev,d.func,4);super::pci::write32(d.bus,d.dev,d.func,4,(cmd&0xffff)|5);
    unsafe{let _=inw(port+0x14);}
    let mut n=Nic{port,page:dma()?,buffers:[0;N*2],rx:0,tx:0,mac:[0;6]};
    n.set(0,4);n.set_bcr(20,2);n.set(4,0x0800);
    for i in 0..3{let w=unsafe{inw(port+(i*2) as u16)};n.mac[i*2]=w as u8;n.mac[i*2+1]=(w>>8) as u8;}
    for i in 0..N*2{match dma(){Some(p)=>n.buffers[i]=p,None=>{for &p in &n.buffers[..i]{frame::free(p);}frame::free(n.page);return None;}}}
    unsafe{let p=phys_ptr::<u8>(n.page);core::ptr::write_bytes(p,0,4096);write_volatile(p.add(2),0x30);write_volatile(p.add(3),0x30);core::ptr::copy_nonoverlapping(n.mac.as_ptr(),p.add(4),6);write_volatile(p.add(20).cast::<u32>(),(n.page+32) as u32);write_volatile(p.add(24).cast::<u32>(),(n.page+160) as u32);}
    // Style 2 init block: mode/ring lengths, MAC, reserved, 64-bit filter, RX/TX pointers.
    // The filter starts at offset 12, RX at 20, TX at 24.
    for i in 0..N{n.reset_desc(false,i,2048,OWN);n.reset_desc(true,i,0,0);}
    fence(Ordering::Release);n.set(1,n.page as u16);n.set(2,(n.page>>16) as u16);n.set(0,1);
    for _ in 0..1_000_000{if n.csr(0)&0x0100!=0{n.set(0,0x0102);crate::kprintln!("HKOS_NIC pcnet link={}",n.link_up());return Some(n);}core::hint::spin_loop();}
    n.set(0,4); // Retain DMA pages on failed initialization: device quiescence not verified.
    None
}

pub fn init_all(limit:usize)->alloc::vec::Vec<Nic>{
    let devs:alloc::vec::Vec<_>=super::pci::DEVICES.lock().iter().filter(|d|d.vendor==0x1022&&d.device==0x2000).copied().collect();
    let mut out=alloc::vec::Vec::new();
    for d in devs {
        if out.len()>=limit { break; }
        if let Some(nic)=super::pnp::install(d, "pcnet", || init_pci(d)) { out.push(nic); }
    }
    out
}

pub fn init()->Option<Nic>{
    init_all(1).into_iter().next()
}
