// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Intel 8254x (e1000) Ethernet driver: polled RX/TX descriptor rings.
use crate::mm::{frame, phys_ptr, phys_to_virt};
use core::ptr::{read_volatile, write_volatile};

const RX_N: usize = 32; const TX_N: usize = 16; const BUF: usize = 2048;
#[repr(C)] #[derive(Clone, Copy)] struct Desc { addr: u64, len: u16, a: u8, b: u8, status: u8, c: u8, d: u16 }

pub struct Nic { mmio: u64, rx: u64, tx: u64, rx_bufs: [u64; RX_N], tx_bufs: [u64; TX_N], rx_next: usize, tx_next: usize, pub mac: [u8; 6] }

impl Nic {
    fn r(&self, o: u64) -> u32 { unsafe { read_volatile((self.mmio + o) as *const u32) } }
    fn w(&self, o: u64, v: u32) { unsafe { write_volatile((self.mmio + o) as *mut u32, v) } }
    fn rxd(&self, i: usize) -> *mut Desc { unsafe { phys_ptr::<Desc>(self.rx).add(i) } }
    fn txd(&self, i: usize) -> *mut Desc { unsafe { phys_ptr::<Desc>(self.tx).add(i) } }
    pub fn link_up(&self) -> bool { self.r(0x8) & 2 != 0 }
    pub fn send(&mut self, frame: &[u8]) -> bool {
        if frame.len() < 14 || frame.len() > BUF { return false; }
        let i = self.tx_next; let d = self.txd(i);
        unsafe {
            let mut ready = false;
            for _ in 0..100_000 { if read_volatile(d).status & 1 != 0 { ready = true; break; } core::hint::spin_loop(); }
            if !ready { return false; }
            core::ptr::copy_nonoverlapping(frame.as_ptr(), phys_ptr::<u8>(self.tx_bufs[i]), frame.len());
            write_volatile(d, Desc { addr: self.tx_bufs[i], len: frame.len() as u16, a: 0, b: 0x0B, status: 0, c: 0, d: 0 }); // EOP|IFCS|RS
        }
        core::sync::atomic::fence(core::sync::atomic::Ordering::Release);
        self.tx_next = (i + 1) % TX_N; self.w(0x3818, self.tx_next as u32); true
    }
    pub fn recv(&mut self, out: &mut alloc::vec::Vec<u8>) -> bool {
        let i = self.rx_next; let d = self.rxd(i);
        let desc = unsafe { read_volatile(d) };
        if desc.status & 1 == 0 { return false; }
        core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
        out.clear();
        if desc.status & 2 != 0 && desc.c == 0 && (14..=BUF).contains(&(desc.len as usize)) { out.extend_from_slice(unsafe { core::slice::from_raw_parts(phys_ptr::<u8>(self.rx_bufs[i]), (desc.len as usize).min(BUF)) }); }
        unsafe { write_volatile(d, Desc { addr: self.rx_bufs[i], len: 0, a: 0, b: 0, status: 0, c: 0, d: 0 }); }
        core::sync::atomic::fence(core::sync::atomic::Ordering::Release);
        self.w(0x2818, i as u32); self.rx_next = (i + 1) % RX_N; true
    }
}

/// Intel 8254x-family IDs that share this legacy-descriptor register set (82540..82547, 82571/2/3, 82574L, I217/82577 as before).
const IDS: &[u16] = &[0x1000, 0x1001, 0x1004, 0x1008, 0x1009, 0x100C, 0x100D, 0x100E, 0x100F, 0x1010, 0x1011, 0x1012, 0x1013, 0x1015, 0x1016, 0x1017, 0x1018, 0x1019, 0x101A, 0x101D, 0x101E, 0x1026, 0x1027, 0x1028, 0x1075, 0x1076, 0x1077, 0x1078, 0x1079, 0x107A, 0x107B, 0x107C, 0x105E, 0x105F, 0x1060, 0x107D, 0x107E, 0x107F, 0x10B9, 0x10D3, 0x10EA, 0x153A];
pub fn init_pci(d: super::pci::Device) -> Option<Nic> {
    let bar = super::pci::read32(d.bus, d.dev, d.func, 0x10) as u64 & !0xF;
    let cmd = super::pci::read32(d.bus, d.dev, d.func, 0x04); super::pci::write32(d.bus, d.dev, d.func, 0x04, cmd | 0x6);
    let rx = frame::alloc()?;
    let Some(tx) = frame::alloc() else { frame::free(rx); return None; };
    let mut nic = Nic { mmio: phys_to_virt(bar), rx, tx, rx_bufs: [0; RX_N], tx_bufs: [0; TX_N], rx_next: 0, tx_next: 0, mac: [0; 6] };
    nic.w(0xD8, u32::MAX); nic.w(0x0, nic.r(0x0) | (1 << 26)); // mask IRQs, reset
    for _ in 0..1_000_000 { if nic.r(0x0) & (1 << 26) == 0 { break; } core::hint::spin_loop(); }
    nic.w(0xD8, u32::MAX); nic.w(0x0, (nic.r(0x0) | 0x40) & !(1 << 3)); // SLU, clear LRST
    let (lo, hi) = (nic.r(0x5400), nic.r(0x5404));
    nic.mac = [lo as u8, (lo >> 8) as u8, (lo >> 16) as u8, (lo >> 24) as u8, hi as u8, (hi >> 8) as u8];
    for i in 0..128 { nic.w(0x5200 + i * 4, 0); }
    for i in 0..RX_N / 2 + TX_N / 2 {
        let Some(f) = frame::alloc() else {
            for &page in nic.rx_bufs.iter().step_by(2).chain(nic.tx_bufs.iter().step_by(2)) { if page != 0 { frame::free(page); } }
            frame::free(rx); frame::free(tx); return None;
        };
        if i < RX_N / 2 { nic.rx_bufs[2*i] = f; nic.rx_bufs[2*i+1] = f + 2048; }
        else { let j = i - RX_N / 2; nic.tx_bufs[2*j] = f; nic.tx_bufs[2*j+1] = f + 2048; }
    }
    unsafe {
        for i in 0..RX_N { write_volatile(nic.rxd(i), Desc { addr: nic.rx_bufs[i], len: 0, a: 0, b: 0, status: 0, c: 0, d: 0 }); }
        for i in 0..TX_N { write_volatile(nic.txd(i), Desc { addr: nic.tx_bufs[i], len: 0, a: 0, b: 0, status: 1, c: 0, d: 0 }); }
    }
    nic.w(0x2800, rx as u32); nic.w(0x2804, (rx >> 32) as u32); nic.w(0x2808, (RX_N * 16) as u32); nic.w(0x2810, 0); nic.w(0x2818, (RX_N - 1) as u32);
    nic.w(0x0100, 1 << 1 | 1 << 15 | 1 << 26 | 1 << 4); // EN, BAM, SECRC, MPE
    nic.w(0x3800, tx as u32); nic.w(0x3804, (tx >> 32) as u32); nic.w(0x3808, (TX_N * 16) as u32); nic.w(0x3810, 0); nic.w(0x3818, 0);
    nic.w(0x0410, 0x0060_200A); nic.w(0x0400, 1 << 1 | 1 << 3 | 0x10 << 4 | 0x40 << 12);
    nic.rx_next = 0;
    crate::kprintln!("HKOS_NIC e1000 {:04x}:{:04x} mac={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} link={}", d.vendor, d.device, nic.mac[0], nic.mac[1], nic.mac[2], nic.mac[3], nic.mac[4], nic.mac[5], nic.link_up());
    Some(nic)
}

pub fn init_all(limit: usize) -> alloc::vec::Vec<Nic> {
    let devs: alloc::vec::Vec<_> = super::pci::DEVICES.lock().iter().filter(|d| d.vendor == 0x8086 && IDS.contains(&d.device)).copied().collect();
    let mut out = alloc::vec::Vec::new();
    for d in devs {
        if out.len() >= limit { break; }
        if let Some(nic) = super::pnp::install(d, "e1000", || init_pci(d)) { out.push(nic); }
    }
    out
}

pub fn init() -> Option<Nic> {
    init_all(1).into_iter().next()
}
