// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! virtio-net over the legacy (transitional) PCI I/O interface or the virtio 1.0 "modern"
//! PCI capability interface (MMIO), polled. Queue 0 = receive, 1 = transmit; no offloads.
//! Header: 10 bytes legacy, 12 bytes modern (VIRTIO_F_VERSION_1).
use crate::arch::cpu::{inb, inl, inw, outb, outl, outw};
use crate::mm::{frame, phys_to_virt};
use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{fence, Ordering};

const BUF: usize = 2048; const RX_USE: u16 = 64; const TX_USE: u16 = 32;
const F_MAC: u32 = 1 << 5; const F_STATUS: u32 = 1 << 16;
#[repr(C)] #[derive(Clone, Copy)] struct Desc { addr: u64, len: u32, flags: u16, next: u16 }

struct Queue { v: u64, n: u16, used_off: u64, last_used: u16, bufs: Vec<u64> }
impl Queue {
    fn desc(&self, i: u16) -> *mut Desc { (self.v + 16 * i as u64) as *mut Desc }
    fn avail_idx(&self) -> *mut u16 { (self.v + 16 * self.n as u64 + 2) as *mut u16 }
    fn avail_slot(&self, i: u16) -> *mut u16 { (self.v + 16 * self.n as u64 + 4 + 2 * (i % self.n) as u64) as *mut u16 }
    fn used_idx(&self) -> *const u16 { (self.v + self.used_off + 2) as *const u16 }
    fn used_elem(&self, i: u16) -> (u32, u32) { let p = (self.v + self.used_off + 4 + 8 * (i % self.n) as u64) as *const u32; unsafe { (read_volatile(p), read_volatile(p.add(1))) } }
    fn push(&mut self, d: u16) {
        unsafe { let idx = read_volatile(self.avail_idx()); write_volatile(self.avail_slot(idx), d); fence(Ordering::SeqCst); write_volatile(self.avail_idx(), idx.wrapping_add(1)); }
        fence(Ordering::SeqCst);
    }
}
fn align(v: u64) -> u64 { (v + 4095) & !4095 }
/// Allocate and zero one virtqueue of `n` entries; returns (queue, physical base).
fn make_queue(n: u16, use_bufs: u16) -> Option<(Queue, u64)> {
    let used_off = align(16 * n as u64 + 6 + 2 * n as u64);
    let bytes = used_off + align(6 + 8 * n as u64);
    let pages = bytes / 4096; let order = (64 - (pages - 1).leading_zeros()) as u8;
    let phys = frame::alloc_order(order)?; let v = phys_to_virt(phys);
    unsafe { core::ptr::write_bytes(v as *mut u8, 0, (4096u64 << order) as usize); }
    let mut bufs = Vec::new();
    for _ in 0..(use_bufs as usize).div_ceil(2) { let f = frame::alloc()?; bufs.push(f); bufs.push(f + BUF as u64); }
    bufs.truncate(use_bufs as usize);
    Some((Queue { v, n, used_off, last_used: 0, bufs }, phys))
}

#[derive(Clone, Copy)]
enum Tr { Legacy(u16), Modern { notify: [u64; 2], dev: u64 } }
pub struct Nic { tr: Tr, hdr: usize, rx: Queue, tx: Queue, tx_next: u16, status: bool, pub mac: [u8; 6] }
fn r8(a: u64) -> u8 { unsafe { read_volatile(phys_to_virt(a) as *const u8) } }
fn r16(a: u64) -> u16 { unsafe { read_volatile(phys_to_virt(a) as *const u16) } }
fn r32(a: u64) -> u32 { unsafe { read_volatile(phys_to_virt(a) as *const u32) } }
fn w8(a: u64, v: u8) { unsafe { write_volatile(phys_to_virt(a) as *mut u8, v) } }
fn w16(a: u64, v: u16) { unsafe { write_volatile(phys_to_virt(a) as *mut u16, v) } }
fn w32(a: u64, v: u32) { unsafe { write_volatile(phys_to_virt(a) as *mut u32, v) } }
fn w64(a: u64, v: u64) { w32(a, v as u32); w32(a + 4, (v >> 32) as u32); }
impl Nic {
    fn kick(&self, q: u16) { match self.tr { Tr::Legacy(io) => unsafe { outw(io + 0x10, q) }, Tr::Modern { notify, .. } => w16(notify[q as usize], q) } }
    pub fn link_up(&self) -> bool { !self.status || match self.tr { Tr::Legacy(io) => (unsafe { inw(io + 0x14 + 6) } & 1 != 0), Tr::Modern { dev, .. } => r16(dev + 6) & 1 != 0 } }
    pub fn send(&mut self, frame: &[u8]) -> bool {
        #[allow(non_snake_case)] let HDR = self.hdr;
        if frame.len() + HDR > BUF { return false; }
        // Never reuse a buffer the device may still be reading.
        for _ in 0..1_000_000 { let used = unsafe { read_volatile(self.tx.used_idx()) }; if self.tx_next.wrapping_sub(used) < TX_USE { break; } core::hint::spin_loop(); }
        let used = unsafe { read_volatile(self.tx.used_idx()) }; if self.tx_next.wrapping_sub(used) >= TX_USE { return false; }
        let slot = self.tx_next % TX_USE; let b = self.tx.bufs[slot as usize];
        unsafe {
            let p = phys_to_virt(b) as *mut u8; core::ptr::write_bytes(p, 0, HDR); core::ptr::copy_nonoverlapping(frame.as_ptr(), p.add(HDR), frame.len());
            write_volatile(self.tx.desc(slot), Desc { addr: b, len: (HDR + frame.len()) as u32, flags: 0, next: 0 });
        }
        self.tx.push(slot); self.tx_next = self.tx_next.wrapping_add(1);
        self.kick(1); true
    }
    pub fn recv(&mut self, out: &mut Vec<u8>) -> bool {
        #[allow(non_snake_case)] let HDR = self.hdr;
        fence(Ordering::SeqCst);
        if unsafe { read_volatile(self.rx.used_idx()) } == self.rx.last_used { return false; }
        let (id, len) = self.rx.used_elem(self.rx.last_used); self.rx.last_used = self.rx.last_used.wrapping_add(1);
        out.clear();
        if (id as u16) < RX_USE {
            let len = len as usize;
            if len > HDR && len <= BUF { out.extend_from_slice(unsafe { core::slice::from_raw_parts((phys_to_virt(self.rx.bufs[id as usize]) as *const u8).add(HDR), len - HDR) }); }
            self.rx.push(id as u16); self.kick(0);
        }
        true
    }
}

pub fn init_pci(d: super::pci::Device) -> Option<Nic> {
    let bar = super::pci::read32(d.bus, d.dev, d.func, 0x10);
    if d.device == 0x1041 || bar & 1 == 0 { return init_modern(d); }
    let io = (bar & !3) as u16;
    let cmd = super::pci::read32(d.bus, d.dev, d.func, 0x04); super::pci::write32(d.bus, d.dev, d.func, 0x04, cmd | 0x5);
    unsafe {
        outb(io + 0x12, 0); outb(io + 0x12, 1); outb(io + 0x12, 3);
        let host = inl(io); let feat = host & (F_MAC | F_STATUS);
        if feat & F_MAC == 0 { outb(io + 0x12, 0x80); return None; }
        outl(io + 4, feat);
        let mut qs = Vec::new();
        for (q, use_bufs) in [(0u16, RX_USE), (1, TX_USE)] {
            outw(io + 0x0E, q); let n = inw(io + 0x0C);
            if n < RX_USE || n > 1024 { outb(io + 0x12, 0x80); return None; }
            let Some((queue, phys)) = make_queue(n, use_bufs) else { outb(io + 0x12, 0x80); return None; };
            outl(io + 0x08, (phys >> 12) as u32); qs.push(queue);
        }
        let tx = qs.pop()?; let mut rx = qs.pop()?;
        for i in 0..RX_USE { write_volatile(rx.desc(i), Desc { addr: rx.bufs[i as usize], len: BUF as u32, flags: 2, next: 0 }); rx.push(i); }
        let mut mac = [0u8; 6]; for (i, m) in mac.iter_mut().enumerate() { *m = inb(io + 0x14 + i as u16); }
        outb(io + 0x12, 7); outw(io + 0x10, 0);
        let nic = Nic { tr: Tr::Legacy(io), hdr: 10, rx, tx, tx_next: 0, status: feat & F_STATUS != 0, mac };
        crate::kprintln!("HKOS_NIC virtio-net {:04x}:{:04x} mac={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} link={}", d.vendor, d.device, mac[0], mac[1], mac[2], mac[3], mac[4], mac[5], nic.link_up());
        Some(nic)
    }
}

/// Physical address of `off` inside memory BAR `bar` (mapped for `len` bytes), or None for I/O BARs.
fn bar_addr(d: &super::pci::Device, bar: u8, off: u32, len: u32) -> Option<u64> {
    if bar > 5 { return None; }
    let lo = super::pci::read32(d.bus, d.dev, d.func, 0x10 + 4 * bar);
    if lo & 1 != 0 { return None; }
    let base = (lo as u64 & !0xF) | if lo & 0x6 == 0x4 && bar < 5 { (super::pci::read32(d.bus, d.dev, d.func, 0x14 + 4 * bar) as u64) << 32 } else { 0 };
    if base == 0 { return None; }
    let a = base + off as u64; let start = a & !0xfff; let size = ((a + len.max(1) as u64 + 0xfff) & !0xfff) - start;
    crate::mm::paging::map_mmio(start, size).ok()?; Some(a)
}
/// virtio 1.0 PCI transport: common / notify / device config structures found through vendor capabilities.
fn init_modern(d: super::pci::Device) -> Option<Nic> {
    let rd = |o: u8| super::pci::read32(d.bus, d.dev, d.func, o);
    if (rd(0x04) >> 16) & 0x10 == 0 { crate::kprintln!("HKOS_NIC virtio-net modern: no PCI capabilities"); return None; }
    let (mut common, mut notify, mut mult, mut dev) = (None, None, 0u32, None);
    let mut ptr = (rd(0x34) & 0xfc) as u8; let mut guard = 0;
    while ptr >= 0x40 && guard < 48 {
        guard += 1;
        let h = rd(ptr);
        if h & 0xff == 0x09 {
            let kind = (h >> 24) as u8; let bar = rd(ptr + 4) as u8; let off = rd(ptr + 8); let len = rd(ptr + 12);
            match kind { 1 if common.is_none() => common = bar_addr(&d, bar, off, len), 2 if notify.is_none() => { notify = bar_addr(&d, bar, off, len); mult = rd(ptr + 16); } 4 if dev.is_none() => dev = bar_addr(&d, bar, off, len), _ => {} }
        }
        ptr = ((h >> 8) & 0xfc) as u8;
    }
    let (Some(c), Some(nb), Some(dv)) = (common, notify, dev) else { crate::kprintln!("HKOS_NIC virtio-net modern: required capabilities missing"); return None; };
    let cmd = rd(0x04); super::pci::write32(d.bus, d.dev, d.func, 0x04, cmd | 0x6); // memory space + bus master
    let fail = || { w8(c + 0x14, 0x80); None::<Nic> };
    w8(c + 0x14, 0); for _ in 0..100_000 { if r8(c + 0x14) == 0 { break; } core::hint::spin_loop(); }
    w8(c + 0x14, 1); w8(c + 0x14, 3);
    w32(c, 0); let lo = r32(c + 4); w32(c, 1); let hi = r32(c + 4);
    if hi & 1 == 0 { crate::kprintln!("HKOS_NIC virtio-net modern: device lacks VIRTIO_F_VERSION_1"); return fail(); }
    let feat = lo & (F_MAC | F_STATUS);
    if feat & F_MAC == 0 { return fail(); }
    w32(c + 8, 0); w32(c + 0x0C, feat); w32(c + 8, 1); w32(c + 0x0C, 1);
    w8(c + 0x14, 0x0B);
    if r8(c + 0x14) & 0x08 == 0 { crate::kprintln!("HKOS_NIC virtio-net modern: features refused"); return fail(); }
    if r16(c + 0x12) < 2 { return fail(); }
    let mut qs = Vec::new(); let mut notes = [0u64; 2];
    for (q, use_bufs) in [(0u16, RX_USE), (1, TX_USE)] {
        w16(c + 0x16, q); let max = r16(c + 0x18);
        if max < RX_USE { return fail(); }
        let n = max.min(256); w16(c + 0x18, n);
        let Some((queue, phys)) = make_queue(n, use_bufs) else { return fail(); };
        w64(c + 0x20, phys); w64(c + 0x28, phys + 16 * n as u64); w64(c + 0x30, phys + queue.used_off);
        notes[q as usize] = nb + r16(c + 0x1E) as u64 * mult as u64;
        w16(c + 0x1C, 1); qs.push(queue);
    }
    let tx = qs.pop()?; let mut rx = qs.pop()?;
    for i in 0..RX_USE { unsafe { write_volatile(rx.desc(i), Desc { addr: rx.bufs[i as usize], len: BUF as u32, flags: 2, next: 0 }); } rx.push(i); }
    let mut mac = [0u8; 6]; for (i, m) in mac.iter_mut().enumerate() { *m = r8(dv + i as u64); }
    w8(c + 0x14, 0x0F);
    let nic = Nic { tr: Tr::Modern { notify: notes, dev: dv }, hdr: 12, rx, tx, tx_next: 0, status: feat & F_STATUS != 0, mac };
    nic.kick(0);
    crate::kprintln!("HKOS_NIC virtio-net {:04x}:{:04x} modern mac={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} link={}", d.vendor, d.device, mac[0], mac[1], mac[2], mac[3], mac[4], mac[5], nic.link_up());
    Some(nic)
}

pub fn init_all(limit: usize) -> Vec<Nic> {
    let devs: Vec<_> = super::pci::DEVICES.lock().iter().filter(|d| d.vendor == 0x1AF4 && (d.device == 0x1000 || d.device == 0x1041)).copied().collect();
    let mut out = Vec::new();
    for d in devs {
        if out.len() >= limit { break; }
        if let Some(nic) = super::pnp::install(d, "virtio-net", || init_pci(d)) { out.push(nic); }
    }
    out
}

pub fn init() -> Option<Nic> {
    init_all(1).into_iter().next()
}
