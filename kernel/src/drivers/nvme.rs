// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! NVMe driver: admin queue + one polled I/O queue pair, namespace 1, 512-byte LBAs.
use crate::mm::{frame, phys_ptr, phys_to_virt};
use alloc::{string::String, vec::Vec};
use core::ptr::{read_volatile, write_volatile};

const QS: u16 = 16;
pub struct Nvme { failed: bool, regs: u64, dstrd: u64, asq: u64, acq: u64, isq: u64, icq: u64, at: u16, ah: u16, aphase: bool, it: u16, ih: u16, iphase: bool, cid: u16, bounce: u64, pub sectors: u64, pub model: String, pub serial: String }

impl Nvme {
    fn r32(&self, o: u64) -> u32 { unsafe { read_volatile((self.regs + o) as *const u32) } }
    fn w32(&self, o: u64, v: u32) { unsafe { write_volatile((self.regs + o) as *mut u32, v) } }
    fn r64(&self, o: u64) -> u64 { self.r32(o) as u64 | (self.r32(o + 4) as u64) << 32 }
    fn w64(&self, o: u64, v: u64) { self.w32(o, v as u32); self.w32(o + 4, (v >> 32) as u32); }
    fn db(&self, idx: u64) -> u64 { 0x1000 + idx * (4 << self.dstrd) }
    /// Submit to admin (io=false) or I/O queue and poll for completion. Returns status (0 = ok).
    fn submit(&mut self, io: bool, cmd: [u32; 16]) -> Option<u16> {
        if self.failed { return None; }
        self.cid = self.cid.wrapping_add(1);
        let mut c = cmd; c[0] |= (self.cid as u32) << 16;
        let (sq, cq, tail, head, phase, qid) = if io { (self.isq, self.icq, &mut self.it, &mut self.ih, &mut self.iphase, 1u64) } else { (self.asq, self.acq, &mut self.at, &mut self.ah, &mut self.aphase, 0u64) };
        unsafe { let e = phys_ptr::<u32>(sq).add(*tail as usize * 16); for (i, v) in c.iter().enumerate() { write_volatile(e.add(i), *v); } }
        *tail = (*tail + 1) % QS;
        let (t, h_ptr) = (*tail, cq);
        let regs = self.regs; let stride = 4u64 << self.dstrd;
        unsafe { write_volatile((regs + 0x1000 + (2 * qid) * stride) as *mut u32, t as u32); }
        for _ in 0..50_000_000u64 {
            let e = unsafe { phys_ptr::<u32>(h_ptr).add(*head as usize * 4) };
            let dw3 = unsafe { read_volatile(e.add(3)) };
            if ((dw3 >> 16) & 1 != 0) == *phase {
                if dw3 as u16 != self.cid { self.failed = true; return None; }
                let status = ((dw3 >> 17) & 0x7FFF) as u16;
                *head += 1; if *head == QS { *head = 0; *phase = !*phase; }
                unsafe { write_volatile((regs + 0x1000 + (2 * qid + 1) * stride) as *mut u32, *head as u32); }
                return Some(status);
            }
            core::hint::spin_loop();
        }
        self.failed = true; // do not reuse DMA buffers after an uncertain completion
        None
    }
    fn io(&mut self, opc: u32, lba: u64, n: u32) -> bool {
        let mut c = [0u32; 16]; c[0] = opc; c[1] = 1;
        c[6] = self.bounce as u32; c[7] = (self.bounce >> 32) as u32;
        c[10] = lba as u32; c[11] = (lba >> 32) as u32; c[12] = n.saturating_sub(1);
        self.submit(true, c) == Some(0)
    }
    pub fn read(&mut self, lba: u64, out: &mut [u8]) -> bool {
        if !hkos_kernel::disk_safety::sector_io_valid(lba, out.len(), self.sectors) { return false; }
        for (i, ch) in out.chunks_mut(4096).enumerate() {
            if !self.io(2, lba + i as u64 * 8, (ch.len() / 512) as u32) { return false; }
            unsafe { core::ptr::copy_nonoverlapping(phys_ptr::<u8>(self.bounce), ch.as_mut_ptr(), ch.len()); }
        }
        true
    }
    pub fn write(&mut self, lba: u64, data: &[u8]) -> bool {
        if !hkos_kernel::disk_safety::sector_io_valid(lba, data.len(), self.sectors) { return false; }
        for (i, ch) in data.chunks(4096).enumerate() {
            unsafe { core::ptr::copy_nonoverlapping(ch.as_ptr(), phys_ptr::<u8>(self.bounce), ch.len()); }
            if !self.io(1, lba + i as u64 * 8, (ch.len() / 512) as u32) { return false; }
        }
        true
    }
    pub fn flush(&mut self) -> bool { let mut c = [0u32; 16]; c[1] = 1; self.submit(true, c) == Some(0) }
}

fn init_one(bar: u64) -> Option<Nvme> {
    let f = || frame::alloc();
    let mut n = Nvme { failed: false, regs: phys_to_virt(bar), dstrd: 0, asq: f()?, acq: f()?, isq: f()?, icq: f()?, at: 0, ah: 0, aphase: true, it: 0, ih: 0, iphase: true, cid: 0, bounce: f()?, sectors: 0, model: String::new(), serial: String::new() };
    for q in [n.asq, n.acq, n.isq, n.icq] { unsafe { core::ptr::write_bytes(phys_ptr::<u8>(q), 0, 4096); } }
    let cap = n.r64(0); n.dstrd = (cap >> 32) & 0xF;
    if (cap & 0xFFFF) + 1 < QS as u64 { return None; }
    let timeout = ((cap >> 24) & 0xFF).max(1) * 500; // ms
    let wait_rdy = |n: &Nvme, want: u32| { let end = crate::time::uptime_ms() + timeout; while n.r32(0x1C) & 1 != want { if n.r32(0x1C) & 2 != 0 || crate::time::uptime_ms() > end { return false; } core::hint::spin_loop(); } true };
    n.w32(0x14, n.r32(0x14) & !1);
    if !wait_rdy(&n, 0) { return None; }
    n.w32(0x24, ((QS as u32 - 1) << 16) | (QS as u32 - 1)); n.w64(0x28, n.asq); n.w64(0x30, n.acq);
    n.w32(0x0C, u32::MAX); // mask interrupts (INTMS)
    n.w32(0x14, 1 | (6 << 16) | (4 << 20));
    if !wait_rdy(&n, 1) { crate::kprintln!("HKOS_NVME controller did not become ready"); return None; }
    let _ = n.db(0);
    // Identify controller.
    let mut c = [0u32; 16]; c[0] = 6; c[6] = n.bounce as u32; c[7] = (n.bounce >> 32) as u32; c[10] = 1;
    if n.submit(false, c) != Some(0) { return None; }
    let id = unsafe { core::slice::from_raw_parts(phys_ptr::<u8>(n.bounce), 4096) };
    n.serial = id[4..24].iter().map(|&b| b as char).filter(|c| c.is_ascii_graphic() || *c == ' ').collect::<String>().trim().into();
    n.model = String::from_utf8_lossy(&id[24..64]).trim().into();
    // Identify namespace 1.
    let mut c = [0u32; 16]; c[0] = 6; c[1] = 1; c[6] = n.bounce as u32; c[7] = (n.bounce >> 32) as u32; c[10] = 0;
    if n.submit(false, c) != Some(0) { return None; }
    let ns = unsafe { core::slice::from_raw_parts(phys_ptr::<u8>(n.bounce), 4096) };
    let nsze = u64::from_le_bytes(ns[0..8].try_into().ok()?);
    let fmt = (ns[26] & 0xF) as usize; let lbads = ns[128 + fmt * 4 + 2];
    if nsze == 0 || ns[128 + fmt * 4] != 0 || ns[129 + fmt * 4] != 0 || ns[29] & 7 != 0 { return None; }
    if lbads != 9 { crate::kprintln!("HKOS_NVME namespace uses {}-byte sectors (only 512 supported); skipped", 1u64.checked_shl(lbads as u32).unwrap_or(0)); return None; }
    n.sectors = nsze;
    // I/O completion queue 1, then submission queue 1.
    let mut c = [0u32; 16]; c[0] = 5; c[6] = n.icq as u32; c[7] = (n.icq >> 32) as u32; c[10] = ((QS as u32 - 1) << 16) | 1; c[11] = 1;
    if n.submit(false, c) != Some(0) { return None; }
    let mut c = [0u32; 16]; c[0] = 1; c[6] = n.isq as u32; c[7] = (n.isq >> 32) as u32; c[10] = ((QS as u32 - 1) << 16) | 1; c[11] = (1 << 16) | 1;
    if n.submit(false, c) != Some(0) { return None; }
    Some(n)
}

pub fn init() -> Vec<Nvme> {
    let devs: Vec<_> = super::pci::DEVICES.lock().iter().filter(|d| d.class == 1 && d.subclass == 8 && d.prog_if == 2).copied().collect();
    let mut out = Vec::new();
    for d in devs {
        let lo = super::pci::read32(d.bus, d.dev, d.func, 0x10);
        let bar = (lo as u64 & !0xF) | if lo & 0x6 == 0x4 { (super::pci::read32(d.bus, d.dev, d.func, 0x14) as u64) << 32 } else { 0 };
        if bar == 0 { continue; }
        match super::pnp::install(d, "nvme", || {
            let cmd = super::pci::read32(d.bus, d.dev, d.func, 0x04); super::pci::write32(d.bus, d.dev, d.func, 0x04, cmd | 0x6);
            if crate::mm::paging::map_mmio(bar, 0x4000).is_err() { crate::kprintln!("HKOS_NVME cannot map BAR {:#x}; skipped", bar); return None; }
            init_one(bar)
        }) {
            Some(n) => { crate::kprintln!("HKOS_NVME_DISK sectors={} ({} MiB) model='{}'", n.sectors, n.sectors / 2048, n.model); out.push(n); }
            None => crate::kprintln!("HKOS_NVME init failed at {:02x}:{:02x}.{}", d.bus, d.dev, d.func),
        }
    }
    out
}
