// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! AHCI (SATA) block driver: polled DMA reads/writes through one command slot.
use crate::mm::{frame, phys_ptr, phys_to_virt};
use alloc::{string::String, vec::Vec};
use core::{ptr::{read_volatile, write_volatile}, sync::atomic::{fence, Ordering}};

pub struct Port { failed: bool, atapi: bool, regs: u64, clb: u64, table: u64, bounce: u64, pub sectors: u64, pub model: String, pub serial: String }

fn r(base: u64, off: u64) -> u32 { unsafe { read_volatile((base + off) as *const u32) } }
fn w(base: u64, off: u64, v: u32) { unsafe { write_volatile((base + off) as *mut u32, v) } }

impl Port {
    fn wait_clear(&self, off: u64, mask: u32) -> bool { for _ in 0..5_000_000 { if r(self.regs, off) & mask == 0 { return true; } core::hint::spin_loop(); } false }
    /// Issue one ATA command transferring `count` sectors through the bounce frame.
    fn command(&mut self, cmd: u8, lba: u64, count: u16, write: bool) -> bool {
        if self.failed { return false; }
        if !self.wait_clear(0x20, 0x88) || !self.wait_clear(0x38, 1) { self.failed = true; return false; }
        unsafe {
            let hdr = phys_ptr::<u32>(self.clb);
            write_volatile(hdr, 5 | if write { 1 << 6 } else { 0 } | if count != 0 { 1 << 16 } else { 0 });
            write_volatile(hdr.add(1), 0);
            write_volatile(hdr.add(2), self.table as u32); write_volatile(hdr.add(3), (self.table >> 32) as u32);
            let t = phys_ptr::<u8>(self.table);
            core::ptr::write_bytes(t, 0, 0x90);
            let f = core::slice::from_raw_parts_mut(t, 20);
            f[0] = 0x27; f[1] = 0x80; f[2] = cmd; f[7] = 0x40;
            f[4] = lba as u8; f[5] = (lba >> 8) as u8; f[6] = (lba >> 16) as u8;
            f[8] = (lba >> 24) as u8; f[9] = (lba >> 32) as u8; f[10] = (lba >> 40) as u8;
            f[12] = count as u8; f[13] = (count >> 8) as u8;
            let prd = t.add(0x80) as *mut u32;
            write_volatile(prd, self.bounce as u32); write_volatile(prd.add(1), (self.bounce >> 32) as u32);
            write_volatile(prd.add(3), (count as u32 * 512).max(512) - 1);
        }
        w(self.regs, 0x10, u32::MAX); // clear IS
        fence(Ordering::SeqCst); // publish DMA descriptors and write payload
        w(self.regs, 0x38, 1);
        for _ in 0..50_000_000u64 {
            if r(self.regs, 0x38) & 1 == 0 { break; }
            if r(self.regs, 0x10) & (1 << 30) != 0 { self.failed = true; return false; }
            core::hint::spin_loop();
        }
        let ok = r(self.regs, 0x38) & 1 == 0 && r(self.regs, 0x20) & 0x21 == 0 && r(self.regs, 0x10) & (1 << 30) == 0;
        if ok { fence(Ordering::SeqCst); } else { self.failed = true; }
        ok
    }
    fn packet(&mut self, cdb: &[u8; 12], bytes: usize) -> bool {
        if self.failed { return false; }
        if !self.wait_clear(0x20, 0x88) || !self.wait_clear(0x38, 1) { self.failed = true; return false; }
        unsafe {
            let hdr = phys_ptr::<u32>(self.clb);
            write_volatile(hdr, 5 | (1 << 5) | if bytes > 0 { 1 << 16 } else { 0 });
            write_volatile(hdr.add(1), 0);
            write_volatile(hdr.add(2), self.table as u32); write_volatile(hdr.add(3), (self.table >> 32) as u32);
            let t = phys_ptr::<u8>(self.table);
            core::ptr::write_bytes(t, 0, 0x90);
            let f = core::slice::from_raw_parts_mut(t, 20);
            f[0] = 0x27; f[1] = 0x80; f[2] = 0xA0; f[3] = 1; // PACKET + DMA
            core::ptr::copy_nonoverlapping(cdb.as_ptr(), t.add(0x40), 12);
            let prd = t.add(0x80) as *mut u32;
            write_volatile(prd, self.bounce as u32); write_volatile(prd.add(1), (self.bounce >> 32) as u32);
            write_volatile(prd.add(3), (bytes.max(2) as u32) - 1);
        }
        w(self.regs, 0x10, u32::MAX);
        fence(Ordering::SeqCst);
        w(self.regs, 0x38, 1);
        for _ in 0..50_000_000u64 {
            if r(self.regs, 0x38) & 1 == 0 { break; }
            if r(self.regs, 0x10) & (1 << 30) != 0 { self.failed = true; return false; }
            core::hint::spin_loop();
        }
        let ok = r(self.regs, 0x38) & 1 == 0 && r(self.regs, 0x20) & 0x21 == 0 && r(self.regs, 0x10) & (1 << 30) == 0;
        if ok { fence(Ordering::SeqCst); } else { self.failed = true; }
        ok
    }
    pub fn read(&mut self, lba: u64, out: &mut [u8]) -> bool {
        if !hkos_kernel::disk_safety::sector_io_valid(lba, out.len(), self.sectors) { return false; }
        if self.atapi {
            let mut cur_lba = lba;
            for chunk in out.chunks_mut(512) {
                let blk = (cur_lba / 4) as u32;
                let mut cdb = [0u8; 12];
                cdb[0] = 0xA8; // READ (12)
                cdb[2..6].copy_from_slice(&blk.to_be_bytes());
                cdb[9] = 1; // 1 x 2048-byte block
                if !self.packet(&cdb, 2048) { return false; }
                let off = ((cur_lba % 4) * 512) as usize;
                unsafe { core::ptr::copy_nonoverlapping(phys_ptr::<u8>(self.bounce).add(off), chunk.as_mut_ptr(), 512); }
                cur_lba += 1;
            }
            return true;
        }
        for (i, chunk) in out.chunks_mut(4096).enumerate() {
            let n = (chunk.len() / 512) as u16;
            if !self.command(0x25, lba + i as u64 * 8, n, false) { return false; }
            unsafe { core::ptr::copy_nonoverlapping(phys_ptr::<u8>(self.bounce), chunk.as_mut_ptr(), chunk.len()); }
        }
        true
    }
    pub fn write(&mut self, lba: u64, data: &[u8]) -> bool {
        if self.atapi { return false; }
        if !hkos_kernel::disk_safety::sector_io_valid(lba, data.len(), self.sectors) { return false; }
        for (i, chunk) in data.chunks(4096).enumerate() {
            unsafe { core::ptr::copy_nonoverlapping(chunk.as_ptr(), phys_ptr::<u8>(self.bounce), chunk.len()); }
            if !self.command(0x35, lba + i as u64 * 8, (chunk.len() / 512) as u16, true) { return false; }
        }
        true
    }
    // ATAPI is read-only here. FLUSH CACHE EXT is an ATA disk command.
    pub fn flush(&mut self) -> bool { self.atapi || self.command(0xEA, 0, 0, false) } // FLUSH CACHE EXT
    /// True for optical (ATAPI/SATAPI) ports, which the block layer reports as optical media.
    pub fn is_optical(&self) -> bool { self.atapi }
}

fn init_port(regs: u64) -> Option<Port> {
    // Stop the engine before reprogramming.
    w(regs, 0x18, r(regs, 0x18) & !0x11);
    for _ in 0..1_000_000 { if r(regs, 0x18) & 0xC000 == 0 { break; } }
    if r(regs, 0x18) & 0xC000 != 0 { return None; }
    let clb = frame::alloc()?; let table = frame::alloc()?; let bounce = frame::alloc()?;
    unsafe { core::ptr::write_bytes(phys_ptr::<u8>(clb), 0, 4096); }
    w(regs, 0x00, clb as u32); w(regs, 0x04, (clb >> 32) as u32);
    let fb = clb + 1024; w(regs, 0x08, fb as u32); w(regs, 0x0C, (fb >> 32) as u32);
    w(regs, 0x30, u32::MAX); w(regs, 0x10, u32::MAX); w(regs, 0x14, 0);
    w(regs, 0x18, r(regs, 0x18) | 0x10); w(regs, 0x18, r(regs, 0x18) | 0x01);
    let mut p = Port { failed: false, atapi: false, regs, clb, table, bounce, sectors: 1, model: String::new(), serial: String::new() };
    if !p.command(0xEC, 0, 1, false) { return None; }
    let id = unsafe { core::slice::from_raw_parts(phys_ptr::<u16>(bounce), 256) };
    if id[83] & (1 << 10) == 0 { return None; } // EXT commands require LBA48
    if id[106] & 0xC000 == 0x4000 && id[106] & (1 << 12) != 0 {
        let words = id[117] as u32 | (id[118] as u32) << 16;
        if words != 256 { return None; } // block layer requires 512-byte logical sectors
    }
    p.sectors = id[100] as u64 | (id[101] as u64) << 16 | (id[102] as u64) << 32 | (id[103] as u64) << 48;
    if p.sectors == 0 || p.sectors > (1u64 << 48) { return None; }
    p.serial = id[10..20].iter().flat_map(|w| [(w >> 8) as u8 as char, *w as u8 as char]).filter(|c| c.is_ascii_graphic() || *c == ' ').collect::<String>().trim().into();
    p.model = id[27..47].iter().flat_map(|w| [(w >> 8) as u8 as char, *w as u8 as char]).collect::<String>().trim().into();
    Some(p)
}

fn init_atapi_port(regs: u64) -> Option<Port> {
    w(regs, 0x18, r(regs, 0x18) & !0x11);
    for _ in 0..1_000_000 { if r(regs, 0x18) & 0xC000 == 0 { break; } }
    if r(regs, 0x18) & 0xC000 != 0 { return None; }
    let clb = frame::alloc()?; let table = frame::alloc()?; let bounce = frame::alloc()?;
    unsafe { core::ptr::write_bytes(phys_ptr::<u8>(clb), 0, 4096); }
    w(regs, 0x00, clb as u32); w(regs, 0x04, (clb >> 32) as u32);
    let fb = clb + 1024; w(regs, 0x08, fb as u32); w(regs, 0x0C, (fb >> 32) as u32);
    w(regs, 0x30, u32::MAX); w(regs, 0x10, u32::MAX); w(regs, 0x14, 0);
    w(regs, 0x18, r(regs, 0x18) | 0x10); w(regs, 0x18, r(regs, 0x18) | 0x01);
    let mut p = Port { failed: false, atapi: true, regs, clb, table, bounce, sectors: 1, model: String::new(), serial: String::new() };
    if !p.command(0xA1, 0, 1, false) { return None; }
    let id = unsafe { core::slice::from_raw_parts(phys_ptr::<u16>(bounce), 256) };
    p.serial = id[10..20].iter().flat_map(|w| [(w >> 8) as u8 as char, *w as u8 as char]).filter(|c| c.is_ascii_graphic() || *c == ' ').collect::<String>().trim().into();
    p.model = id[27..47].iter().flat_map(|w| [(w >> 8) as u8 as char, *w as u8 as char]).collect::<String>().trim().into();
    let mut cdb = [0u8; 12];
    cdb[0] = 0x25; // READ CAPACITY (10)
    if !p.packet(&cdb, 8) { return None; }
    let cap = unsafe { core::slice::from_raw_parts(phys_ptr::<u8>(bounce), 8) };
    let last_lba = u32::from_be_bytes([cap[0], cap[1], cap[2], cap[3]]) as u64;
    let blk_len = u32::from_be_bytes([cap[4], cap[5], cap[6], cap[7]]) as u64;
    if blk_len == 0 || blk_len % 512 != 0 { return None; }
    p.sectors = (last_lba + 1) * (blk_len / 512);
    Some(p)
}

/// Probe every AHCI controller found during PCI enumeration.
pub fn init() -> Vec<Port> {
    let devs: Vec<_> = super::pci::DEVICES.lock().iter().filter(|d| d.class == 1 && d.subclass == 6 && d.prog_if == 1).copied().collect();
    let mut found = Vec::new();
    for d in devs {
        let bar = super::pci::read32(d.bus, d.dev, d.func, 0x24) as u64 & !0xF;
        if bar == 0 { continue; }
        let before = found.len();
        let _ = super::pnp::install(d, "ahci", || {
            let cmd = super::pci::read32(d.bus, d.dev, d.func, 0x04);
            super::pci::write32(d.bus, d.dev, d.func, 0x04, cmd | 0x6); // memory + bus master
            let hba = phys_to_virt(bar);
            w(hba, 0x04, r(hba, 0x04) | (1 << 31));
            let pi = r(hba, 0x0C);
            for i in 0..32 {
                if pi & (1 << i) == 0 { continue; }
                let regs = hba + 0x100 + i as u64 * 0x80;
                if r(regs, 0x28) & 0xF != 3 { continue; }
                let sig = r(regs, 0x24);
                if sig == 0x0000_0101 {
                    if let Some(p) = init_port(regs) { crate::kprintln!("HKOS_AHCI_DISK port={} sectors={} ({} MiB) model='{}'", i, p.sectors, p.sectors / 2048, p.model); found.push(p); }
                } else if sig == 0xEB14_0101 {
                    if let Some(p) = init_atapi_port(regs) { crate::kprintln!("HKOS_AHCI_OPTICAL port={} sectors={} ({} MiB) model='{}'", i, p.sectors, p.sectors / 2048, p.model); found.push(p); }
                }
            }
            (found.len() > before).then_some(())
        });
    }
    found
}
