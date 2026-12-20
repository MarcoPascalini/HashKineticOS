// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Realtek RTL8139 Fast Ethernet over PCI I/O, polled: 8 KiB WRAP receive ring, four transmit slots.
use crate::arch::cpu::{inb, inl, outb, outl, outw};
use crate::mm::{frame, phys_to_virt};
use alloc::vec::Vec;

const RING: usize = 8192; const TX_MAX: usize = 1792;
const CR: u16 = 0x37; const CAPR: u16 = 0x38; const ISR: u16 = 0x3E; const RCR: u16 = 0x44; const RCR_VAL: u32 = 0x0E | 1 << 7; // APM|AM|AB, WRAP

pub struct Nic { io: u16, rx_phys: u64, rx_v: u64, rx_off: usize, tx: [u64; 4], tx_next: usize, pub mac: [u8; 6] }
impl Nic {
    pub fn link_up(&self) -> bool { (unsafe { inb(self.io + 0x58) }) & 4 == 0 }
    pub fn send(&mut self, frame: &[u8]) -> bool {
        if frame.len() > TX_MAX { return false; }
        let i = self.tx_next; let tsd = self.io + 0x10 + 4 * i as u16;
        for _ in 0..1_000_000 { if unsafe { inl(tsd) } & (1 << 13) != 0 { break; } core::hint::spin_loop(); }
        if unsafe { inl(tsd) } & (1 << 13) == 0 { return false; }
        let len = frame.len().max(60);
        unsafe {
            let p = phys_to_virt(self.tx[i]) as *mut u8; core::ptr::write_bytes(p, 0, len); core::ptr::copy_nonoverlapping(frame.as_ptr(), p, frame.len());
            outl(self.io + 0x20 + 4 * i as u16, self.tx[i] as u32); outl(tsd, len as u32);
        }
        self.tx_next = (i + 1) % 4; true
    }
    fn restart_rx(&mut self) {
        unsafe { outb(self.io + CR, 0x04); outl(self.io + 0x30, self.rx_phys as u32); outl(self.io + RCR, RCR_VAL); outb(self.io + CR, 0x0C); outw(self.io + CAPR, 0xFFF0); }
        self.rx_off = 0;
    }
    pub fn recv(&mut self, out: &mut Vec<u8>) -> bool {
        if unsafe { inb(self.io + CR) } & 1 != 0 { return false; } // BUFE: ring empty
        out.clear();
        let h = unsafe { core::ptr::read_volatile((self.rx_v + self.rx_off as u64) as *const u32) };
        let (status, len) = (h & 0xFFFF, (h >> 16) as usize);
        if status & 1 == 0 || !(64..=1522).contains(&len) { self.restart_rx(); return true; } // corrupt header: drop ring
        out.extend_from_slice(unsafe { core::slice::from_raw_parts((self.rx_v + self.rx_off as u64 + 4) as *const u8, len - 4) });
        self.rx_off = ((self.rx_off + len + 4 + 3) & !3) % RING;
        unsafe { outw(self.io + CAPR, (self.rx_off as u16).wrapping_sub(16)); outw(self.io + ISR, 0x0011); }
        true
    }
}

pub fn init_pci(d: super::pci::Device) -> Option<Nic> {
    let bar = super::pci::read32(d.bus, d.dev, d.func, 0x10); if bar & 1 == 0 || bar & !3 == 0 || bar & !3 > 0xff00 { return None; }
    let io = (bar & !3) as u16;
    let cmd = super::pci::read32(d.bus, d.dev, d.func, 0x04); super::pci::write32(d.bus, d.dev, d.func, 0x04, cmd | 0x5);
    unsafe {
        outb(io + 0x52, 0); outb(io + CR, 0x10);
        for _ in 0..1_000_000 { if inb(io + CR) & 0x10 == 0 { break; } core::hint::spin_loop(); }
        if inb(io+CR)&0x10!=0{return None}
    }
    let rx = frame::alloc_order(2)?; let t = (frame::alloc()?, frame::alloc()?);
    if rx + 16384 > 1 << 32 || t.0 >> 32 != 0 || t.1 >> 32 != 0 { crate::kprintln!("HKOS_NIC rtl8139 needs buffers below 4 GiB"); return None; }
    unsafe {
        core::ptr::write_bytes(phys_to_virt(rx) as *mut u8, 0, 16384);
        outw(io + 0x3C, 0); outl(io + 0x08, u32::MAX); outl(io + 0x0C, u32::MAX);
    }
    let mut mac = [0u8; 6]; for (i, m) in mac.iter_mut().enumerate() { *m = unsafe { inb(io + i as u16) }; }
    let mut nic = Nic { io, rx_phys: rx, rx_v: phys_to_virt(rx), rx_off: 0, tx: [t.0, t.0 + 2048, t.1, t.1 + 2048], tx_next: 0, mac };
    nic.restart_rx();
    unsafe { outl(io + 0x40, 0x0300_0700); } // TCR: IFG normal, max DMA burst
    crate::kprintln!("HKOS_NIC rtl8139 {:04x}:{:04x} mac={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} link={}", d.vendor, d.device, mac[0], mac[1], mac[2], mac[3], mac[4], mac[5], nic.link_up());
    Some(nic)
}

pub fn init_all(limit: usize) -> Vec<Nic> {
    let devs: Vec<_> = super::pci::DEVICES.lock().iter().filter(|d| d.vendor == 0x10EC && d.device == 0x8139).copied().collect();
    let mut out = Vec::new();
    for d in devs {
        if out.len() >= limit { break; }
        if let Some(nic) = super::pnp::install(d, "rtl8139", || init_pci(d)) { out.push(nic); }
    }
    out
}

pub fn init() -> Option<Nic> {
    init_all(1).into_iter().next()
}
