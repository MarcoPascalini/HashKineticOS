// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Intel High Definition Audio (HDA) PCI discovery, CORB/RIRB codec setup,
//! and OSD0 48 kHz 16-bit stereo PCM output stream.
//!
//! Probes PCI class 0x04 / subclass 0x03 controllers, maps BAR0 MMIO, resets
//! the controller via `GCTL.CRST`, initializes DMA-aligned CORB/RIRB rings,
//! configures an Audio Function Group (AFG) -> DAC -> Output Pin path, and
//! drives `OSD0` with a Buffer Descriptor List (BDL) for PCM playback.
use crate::mm::{frame, phys_to_virt};
use crate::sync::{Mutex, SpinLock};
use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{fence, AtomicBool, Ordering};

const HDA_MMIO_LEN: u64 = 0x4000;

const REG_GCAP: u64 = 0x00;
const REG_VMIN: u64 = 0x02;
const REG_VMAJ: u64 = 0x03;
const REG_GCTL: u64 = 0x08;
const REG_STATESTS: u64 = 0x0E;

const REG_CORBLBASE: u64 = 0x40;
const REG_CORBUBASE: u64 = 0x44;
const REG_CORBWP: u64 = 0x48;
const REG_CORBRP: u64 = 0x4A;
const REG_CORBCTL: u64 = 0x4C;
const REG_CORBSIZE: u64 = 0x4E;

const REG_RIRBLBASE: u64 = 0x50;
const REG_RIRBUBASE: u64 = 0x54;
const REG_RIRBWP: u64 = 0x58;
const REG_RINTCNT: u64 = 0x5A;
const REG_RIRBCTL: u64 = 0x5C;
const REG_RIRBSTS: u64 = 0x5D;
const REG_RIRBSIZE: u64 = 0x5E;

// Stream descriptor register offsets (relative to OSD0 base).
const SD_CTL0: u64 = 0x00;
const SD_CTL2: u64 = 0x02;
const SD_STS: u64 = 0x03;
const SD_CBL: u64 = 0x08;
const SD_LVI: u64 = 0x0C;
const SD_FMT: u64 = 0x12;
const SD_BDLPL: u64 = 0x18;
const SD_BDLPU: u64 = 0x1C;

const SD_CTL_SRST: u8 = 1 << 0;
const SD_CTL_RUN: u8 = 1 << 1;
const SD_CTL_IOCE: u8 = 1 << 2;
const SD_STS_BCIS: u8 = 1 << 2;
const SD_STS_FIFOE: u8 = 1 << 3;
const SD_STS_DESE: u8 = 1 << 4;

const GCTL_CRST: u32 = 1 << 0;
const STATESTS_MASK: u16 = 0x7FFF;
const RESET_TIMEOUT_MS: u64 = 50;
const VERB_TIMEOUT_MS: u64 = 20;

const HDA_SAMPLE_RATE: u32 = 48_000;
/// 48 kHz * 2 channels * 2 bytes/sample = 192,000 bytes/sec.
const FMT_48K_16BIT_STEREO: u16 = 0x0011;
/// 64 KiB contiguous DMA buffer (order 4 = 16 * 4 KiB pages).
const PCM_DMA_ORDER: u8 = 4;
const PCM_DMA_BYTES: usize = 4096 << (PCM_DMA_ORDER as usize);
const PCM_STREAM_ID: u8 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
struct BdlEntry {
    addr: u64,
    len: u32,
    ioc: u32,
}

/// Probed state for one Intel HDA PCI controller.
#[derive(Clone, Debug)]
pub struct HdaControllerInfo {
    pub bus: u8,
    pub dev: u8,
    pub func: u8,
    pub vendor: u16,
    pub device: u16,
    pub bar0: u64,
    pub reset_ok: bool,
    pub gcap: u16,
    pub vmaj: u8,
    pub vmin: u8,
    pub statests: u16,
    pub pcm_ready: bool,
}

impl HdaControllerInfo {
    /// Number of codecs indicated in `STATESTS` (SDI bits 0..14).
    pub fn codec_count(&self) -> u32 {
        (self.statests & STATESTS_MASK).count_ones()
    }

    /// Number of output streams supported (`GCAP.OSS`, bits 15:12).
    pub fn output_streams(&self) -> u8 {
        ((self.gcap >> 12) & 0xF) as u8
    }

    /// Number of input streams supported (`GCAP.ISS`, bits 11:8).
    pub fn input_streams(&self) -> u8 {
        ((self.gcap >> 8) & 0xF) as u8
    }

    /// Number of bidirectional streams supported (`GCAP.BSS`, bits 7:3).
    pub fn bidir_streams(&self) -> u8 {
        ((self.gcap >> 3) & 0x1F) as u8
    }

    /// Whether 64-bit DMA addressing is supported (`GCAP.64OK`, bit 0).
    pub fn supports_64bit(&self) -> bool {
        (self.gcap & 1) != 0
    }
}

/// Snapshot of Intel HDA probe state.
#[derive(Clone, Debug)]
pub struct HdaStatus {
    pub initialized: bool,
    pub controllers: Vec<HdaControllerInfo>,
}

static STATE: SpinLock<Option<Vec<HdaControllerInfo>>> = SpinLock::new(None);
static PCM_DEVICE: Mutex<Option<HdaPcmDevice>> = Mutex::new(None);
static PCM_READY: AtomicBool = AtomicBool::new(false);

struct HdaPcmDevice {
    base: u64,
    osd0: u64,
    corb_phys: u64,
    rirb_phys: u64,
    bdl_phys: u64,
    pcm_phys: u64,
    corb_entries: u16,
    rirb_entries: u16,
    corb_wp: u16,
    rirb_rp: u16,
    cad: u8,
    dac_nid: u8,
    pin_nid: u8,
}

#[inline]
fn r8(base: u64, off: u64) -> u8 {
    unsafe { read_volatile((base + off) as *const u8) }
}

#[inline]
fn w8(base: u64, off: u64, v: u8) {
    unsafe { write_volatile((base + off) as *mut u8, v) }
}

#[inline]
fn r16(base: u64, off: u64) -> u16 {
    unsafe { read_volatile((base + off) as *const u16) }
}

#[inline]
fn w16(base: u64, off: u64, v: u16) {
    unsafe { write_volatile((base + off) as *mut u16, v) }
}

#[inline]
fn r32(base: u64, off: u64) -> u32 {
    unsafe { read_volatile((base + off) as *const u32) }
}

#[inline]
fn w32(base: u64, off: u64, v: u32) {
    unsafe { write_volatile((base + off) as *mut u32, v) }
}

fn wait_crst(base: u64, expected_set: bool) -> bool {
    let deadline = crate::time::uptime_ms() + RESET_TIMEOUT_MS;
    loop {
        let set = (r32(base, REG_GCTL) & GCTL_CRST) != 0;
        if set == expected_set {
            return true;
        }
        if crate::time::uptime_ms() >= deadline {
            return false;
        }
        core::hint::spin_loop();
    }
}

fn probe_controller(d: super::pci::Device) -> HdaControllerInfo {
    let lo = super::pci::read32(d.bus, d.dev, d.func, 0x10);
    let is_io = (lo & 0x01) != 0;
    let is_mem64 = !is_io && ((lo & 0x06) == 0x04);
    let bar0 = if is_io {
        0
    } else {
        (u64::from(lo) & !0xF)
            | if is_mem64 {
                u64::from(super::pci::read32(d.bus, d.dev, d.func, 0x14)) << 32
            } else {
                0
            }
    };

    if bar0 == 0 {
        crate::kprintln!(
            "HKOS_HDA invalid BAR0 at {:02x}:{:02x}.{} ({:04x}:{:04x})",
            d.bus, d.dev, d.func, d.vendor, d.device
        );
        return HdaControllerInfo {
            bus: d.bus,
            dev: d.dev,
            func: d.func,
            vendor: d.vendor,
            device: d.device,
            bar0: 0,
            reset_ok: false,
            gcap: 0,
            vmaj: 0,
            vmin: 0,
            statests: 0,
            pcm_ready: false,
        };
    }

    // Enable PCI Memory Space (bit 1) and Bus Master (bit 2).
    let cmd = super::pci::read32(d.bus, d.dev, d.func, 0x04);
    super::pci::write32(d.bus, d.dev, d.func, 0x04, cmd | 0x06);

    let Ok(base) = crate::mm::paging::map_mmio(bar0, HDA_MMIO_LEN) else {
        crate::kprintln!(
            "HKOS_HDA cannot map BAR0 {:#x} at {:02x}:{:02x}.{}",
            bar0, d.bus, d.dev, d.func
        );
        return HdaControllerInfo {
            bus: d.bus,
            dev: d.dev,
            func: d.func,
            vendor: d.vendor,
            device: d.device,
            bar0,
            reset_ok: false,
            gcap: 0,
            vmaj: 0,
            vmin: 0,
            statests: 0,
            pcm_ready: false,
        };
    };

    // Some controllers signal SDI presence before or during CRST and do
    // not reassert it after the write-one-to-clear below. These bits are
    // hints only. Verify a responding audio function before reporting it.
    let mut hints = r16(base, REG_STATESTS) & STATESTS_MASK;
    // Enter controller reset: clear GCTL.CRST and wait until CRST reads 0.
    let gctl = r32(base, REG_GCTL);
    w32(base, REG_GCTL, gctl & !GCTL_CRST);
    let entered_reset = wait_crst(base, false);

    let mut reset_ok = false;
    let mut statests = 0u16;
    if entered_reset {
        hints |= r16(base, REG_STATESTS) & STATESTS_MASK;
        crate::time::busy_wait_us(100);
        // Clear any stale codec state change bits before exiting reset.
        w16(base, REG_STATESTS, STATESTS_MASK);
        // Exit controller reset: set GCTL.CRST and wait until CRST reads 1.
        let gctl = r32(base, REG_GCTL);
        w32(base, REG_GCTL, gctl | GCTL_CRST);
        if wait_crst(base, true) {
            // HDA spec >= 521 us for codecs to finish initialization and assert STATESTS.
            crate::time::busy_wait_us(1000);
            statests = r16(base, REG_STATESTS) & STATESTS_MASK;
            reset_ok = true;
        }
    }

    let gcap = r16(base, REG_GCAP);
    let vmin = r8(base, REG_VMIN);
    let vmaj = r8(base, REG_VMAJ);

    let mut pcm_ready = false;
    let candidates = if statests != 0 { statests } else { hints };
    if reset_ok && candidates != 0 && !PCM_READY.load(Ordering::Acquire) {
        if let Some(dev) = init_pcm_device(base, gcap, candidates) {
            statests |= 1u16 << dev.cad;
            crate::kprintln!(
                "HKOS_HDA pcm ready cad={} dac={} pin={} osd0={:#x}",
                dev.cad,
                dev.dac_nid,
                dev.pin_nid,
                dev.osd0 - base
            );
            *PCM_DEVICE.lock() = Some(dev);
            PCM_READY.store(true, Ordering::Release);
            pcm_ready = true;
        }
    }

    crate::kprintln!(
        "HKOS_HDA {:02x}:{:02x}.{} {:04x}:{:04x} bar0={:#x} reset_ok={} ver={}.{} gcap={:#06x} statests={:#06x} codecs={} pcm={}",
        d.bus,
        d.dev,
        d.func,
        d.vendor,
        d.device,
        bar0,
        reset_ok,
        vmaj,
        vmin,
        gcap,
        statests,
        (statests & STATESTS_MASK).count_ones(),
        pcm_ready
    );

    HdaControllerInfo {
        bus: d.bus,
        dev: d.dev,
        func: d.func,
        vendor: d.vendor,
        device: d.device,
        bar0,
        reset_ok,
        gcap,
        vmaj,
        vmin,
        statests,
        pcm_ready,
    }
}

fn dma_ok(phys: u64, supports_64: bool) -> bool {
    supports_64 || (phys >> 32) == 0
}

fn select_ring_size(cap: u8) -> (u16, u8) {
    let szcap = cap >> 4;
    if (szcap & 0x04) != 0 {
        (256, 0x02)
    } else if (szcap & 0x02) != 0 {
        (16, 0x01)
    } else {
        (2, 0x00)
    }
}

fn stop_ring(base: u64, reg: u64, run_bit: u8) {
    w8(base, reg, r8(base, reg) & !run_bit);
    let deadline = crate::time::uptime_ms() + 10;
    while (r8(base, reg) & run_bit) != 0 && crate::time::uptime_ms() < deadline {
        core::hint::spin_loop();
    }
}

fn init_pcm_device(base: u64, gcap: u16, statests: u16) -> Option<HdaPcmDevice> {
    let oss = ((gcap >> 12) & 0xF) as u8;
    let iss = ((gcap >> 8) & 0xF) as u8;
    if oss == 0 {
        return None;
    }
    let supports_64 = (gcap & 1) != 0;

    let corb_phys = frame::alloc()?;
    let Some(rirb_phys) = frame::alloc() else {
        frame::free(corb_phys);
        return None;
    };
    let Some(bdl_phys) = frame::alloc() else {
        frame::free(rirb_phys);
        frame::free(corb_phys);
        return None;
    };
    let Some(pcm_phys) = frame::alloc_order(PCM_DMA_ORDER) else {
        frame::free(bdl_phys);
        frame::free(rirb_phys);
        frame::free(corb_phys);
        return None;
    };

    if !dma_ok(corb_phys, supports_64)
        || !dma_ok(rirb_phys, supports_64)
        || !dma_ok(bdl_phys, supports_64)
        || !dma_ok(pcm_phys, supports_64)
    {
        frame::free_order(pcm_phys, PCM_DMA_ORDER);
        frame::free(bdl_phys);
        frame::free(rirb_phys);
        frame::free(corb_phys);
        return None;
    }

    unsafe {
        core::ptr::write_bytes(phys_to_virt(corb_phys) as *mut u8, 0, 4096);
        core::ptr::write_bytes(phys_to_virt(rirb_phys) as *mut u8, 0, 4096);
        core::ptr::write_bytes(phys_to_virt(bdl_phys) as *mut u8, 0, 4096);
        core::ptr::write_bytes(phys_to_virt(pcm_phys) as *mut u8, 0, PCM_DMA_BYTES);
    }

    stop_ring(base, REG_CORBCTL, 0x02);
    stop_ring(base, REG_RIRBCTL, 0x02);

    let (corb_entries, corb_sz_bits) = select_ring_size(r8(base, REG_CORBSIZE));
    w8(base, REG_CORBSIZE, (r8(base, REG_CORBSIZE) & !0x03) | corb_sz_bits);
    let (rirb_entries, rirb_sz_bits) = select_ring_size(r8(base, REG_RIRBSIZE));
    w8(base, REG_RIRBSIZE, (r8(base, REG_RIRBSIZE) & !0x03) | rirb_sz_bits);

    w32(base, REG_CORBLBASE, corb_phys as u32);
    w32(base, REG_CORBUBASE, (corb_phys >> 32) as u32);
    w16(base, REG_CORBRP, 1 << 15);
    let dl1 = crate::time::uptime_ms() + 10;
    while (r16(base, REG_CORBRP) & (1 << 15)) == 0 && crate::time::uptime_ms() < dl1 {
        core::hint::spin_loop();
    }
    w16(base, REG_CORBRP, 0);
    let dl2 = crate::time::uptime_ms() + 10;
    while (r16(base, REG_CORBRP) & (1 << 15)) != 0 && crate::time::uptime_ms() < dl2 {
        core::hint::spin_loop();
    }
    w16(base, REG_CORBWP, 0);

    w32(base, REG_RIRBLBASE, rirb_phys as u32);
    w32(base, REG_RIRBUBASE, (rirb_phys >> 32) as u32);
    w16(base, REG_RIRBWP, 1 << 15);
    w16(base, REG_RINTCNT, 1);
    w8(base, REG_RIRBSTS, 0x05);

    w8(base, REG_CORBCTL, 0x02);
    w8(base, REG_RIRBCTL, 0x03);

    let mut dev = HdaPcmDevice {
        base,
        osd0: base + 0x80 + 0x20 * u64::from(iss),
        corb_phys,
        rirb_phys,
        bdl_phys,
        pcm_phys,
        corb_entries,
        rirb_entries,
        corb_wp: 0,
        rirb_rp: 0,
        cad: 0,
        dac_nid: 0,
        pin_nid: 0,
    };

    for cad in 0..15u8 {
        if (statests & (1 << cad)) == 0 {
            continue;
        }
        if let Some((dac_nid, pin_nid)) = dev.setup_codec(cad) {
            dev.cad = cad;
            dev.dac_nid = dac_nid;
            dev.pin_nid = pin_nid;
            return Some(dev);
        }
    }

    stop_ring(base, REG_CORBCTL, 0x02);
    stop_ring(base, REG_RIRBCTL, 0x02);
    frame::free_order(pcm_phys, PCM_DMA_ORDER);
    frame::free(bdl_phys);
    frame::free(rirb_phys);
    frame::free(corb_phys);
    None
}

impl HdaPcmDevice {
    fn send_verb(&mut self, cad: u8, nid: u8, verb_payload: u32) -> Option<u32> {
        let cmd = ((u32::from(cad) & 0xF) << 28)
            | (u32::from(nid) << 20)
            | (verb_payload & 0xF_FFFF);
        let next_wp = (self.corb_wp + 1) % self.corb_entries;
        let corb_virt = phys_to_virt(self.corb_phys) as *mut u32;
        unsafe { write_volatile(corb_virt.add(usize::from(next_wp)), cmd) };
        fence(Ordering::SeqCst);
        self.corb_wp = next_wp;
        w16(self.base, REG_CORBWP, next_wp);

        let rirb_virt = phys_to_virt(self.rirb_phys) as *const u32;
        let deadline = crate::time::uptime_ms() + VERB_TIMEOUT_MS;
        while crate::time::uptime_ms() < deadline {
            let hw_wp = (r16(self.base, REG_RIRBWP) & 0xFF) % self.rirb_entries;
            while self.rirb_rp != hw_wp {
                self.rirb_rp = (self.rirb_rp + 1) % self.rirb_entries;
                fence(Ordering::SeqCst);
                let idx = usize::from(self.rirb_rp) * 2;
                let resp = unsafe { read_volatile(rirb_virt.add(idx)) };
                let resp_ex = unsafe { read_volatile(rirb_virt.add(idx + 1)) };
                if (resp_ex & (1 << 4)) == 0 && (resp_ex & 0xF) == u32::from(cad) {
                    w8(self.base, REG_RIRBSTS, 0x01);
                    return Some(resp);
                }
            }
            core::hint::spin_loop();
        }
        None
    }

    fn get_param(&mut self, cad: u8, nid: u8, param: u8) -> Option<u32> {
        self.send_verb(cad, nid, 0xF0000 | u32::from(param))
    }

    fn conn_list(&mut self, cad: u8, nid: u8) -> Vec<u8> {
        let Some(len_reg) = self.get_param(cad, nid, 0x0E) else {
            return Vec::new();
        };
        let long_form = (len_reg & 0x80) != 0;
        let len = (len_reg & 0x7F) as usize;
        let mut out = Vec::with_capacity(len);
        let step = if long_form { 2 } else { 4 };
        let mut i = 0usize;
        while i < len {
            let Some(val) = self.send_verb(cad, nid, 0xF0200 | (i as u32 & 0xFF)) else {
                break;
            };
            if long_form {
                for j in 0..2 {
                    if out.len() >= len {
                        break;
                    }
                    let entry = ((val >> (j * 16)) & 0xFFFF) as u16;
                    let n = (entry & 0x7FFF) as u8;
                    if (entry & 0x8000) != 0 {
                        if let Some(&prev) = out.last() {
                            for x in (prev + 1)..=n {
                                out.push(x);
                            }
                        }
                    } else {
                        out.push(n);
                    }
                }
            } else {
                for j in 0..4 {
                    if out.len() >= len {
                        break;
                    }
                    let entry = ((val >> (j * 8)) & 0xFF) as u8;
                    let n = entry & 0x7F;
                    if (entry & 0x80) != 0 {
                        if let Some(&prev) = out.last() {
                            for x in (prev + 1)..=n {
                                out.push(x);
                            }
                        }
                    } else {
                        out.push(n);
                    }
                }
            }
            i += step;
        }
        out
    }

    fn find_dac_path(&mut self, cad: u8, nid: u8, depth: u8, path: &mut Vec<(u8, u8)>) -> Option<u8> {
        if depth > 6 {
            return None;
        }
        let conns = self.conn_list(cad, nid);
        for (idx, &child) in conns.iter().enumerate() {
            if child == 0 {
                continue;
            }
            let Some(wcap) = self.get_param(cad, child, 0x09) else {
                continue;
            };
            let wtype = (wcap >> 20) & 0xF;
            path.push((nid, idx as u8));
            if wtype == 0x0 {
                return Some(child);
            }
            if wtype == 0x2 || wtype == 0x3 {
                if let Some(dac) = self.find_dac_path(cad, child, depth + 1, path) {
                    return Some(dac);
                }
            }
            path.pop();
        }
        None
    }

    fn unmute_node(&mut self, cad: u8, nid: u8, in_idx: Option<u8>) {
        let Some(wcap) = self.get_param(cad, nid, 0x09) else {
            return;
        };
        // Output amplifier present (bit 2).
        if (wcap & (1 << 2)) != 0 {
            let amp = self.get_param(cad, nid, 0x12).unwrap_or(0);
            let offset = amp & 0x7F;
            let steps = (amp >> 8) & 0x7F;
            let gain = offset.min(steps);
            let _ = self.send_verb(cad, nid, 0x3_B000 | gain);
        }
        // Input amplifier present (bit 1).
        if (wcap & (1 << 1)) != 0 {
            let amp = self.get_param(cad, nid, 0x0D).unwrap_or(0);
            let offset = amp & 0x7F;
            let steps = (amp >> 8) & 0x7F;
            let gain = offset.min(steps);
            let idx = u32::from(in_idx.unwrap_or(0)) & 0xF;
            let _ = self.send_verb(cad, nid, 0x3_7000 | (idx << 8) | gain);
        }
    }

    fn setup_codec(&mut self, cad: u8) -> Option<(u8, u8)> {
        let root_sub = self.get_param(cad, 0, 0x04)?;
        let fg_start = ((root_sub >> 16) & 0xFF) as u8;
        let fg_count = (root_sub & 0xFF) as u8;

        let mut afg_nid = None;
        for nid in fg_start..fg_start.saturating_add(fg_count) {
            if let Some(fgt) = self.get_param(cad, nid, 0x05) {
                if (fgt & 0xFF) == 0x01 {
                    afg_nid = Some(nid);
                    break;
                }
            }
        }
        let afg = afg_nid?;
        let _ = self.send_verb(cad, afg, 0x70500);
        crate::time::busy_wait_us(1000);

        let afg_sub = self.get_param(cad, afg, 0x04)?;
        let w_start = ((afg_sub >> 16) & 0xFF) as u8;
        let w_count = (afg_sub & 0xFF) as u8;

        let mut candidates: Vec<(u8, u8, u32)> = Vec::new();
        for nid in w_start..w_start.saturating_add(w_count) {
            let Some(wcap) = self.get_param(cad, nid, 0x09) else {
                continue;
            };
            if ((wcap >> 20) & 0xF) != 0x4 {
                continue;
            }
            let Some(pin_caps) = self.get_param(cad, nid, 0x0C) else {
                continue;
            };
            if (pin_caps & (1 << 4)) == 0 {
                continue;
            }
            let cfg = self.send_verb(cad, nid, 0xF1C00).unwrap_or(0);
            let port_conn = (cfg >> 30) & 0x3;
            if port_conn == 0x1 {
                continue;
            }
            let def_dev = (cfg >> 20) & 0xF;
            let prio = match def_dev {
                0x1 => 0, // Speaker
                0x0 => 1, // Line Out
                0x2 => 2, // HP Out
                _ => 3,
            };
            candidates.push((prio, nid, pin_caps));
        }
        candidates.sort_by_key(|c| c.0);

        for &(_, pin_nid, pin_caps) in &candidates {
            let mut path = Vec::new();
            let Some(dac_nid) = self.find_dac_path(cad, pin_nid, 0, &mut path) else {
                continue;
            };

            let _ = self.send_verb(cad, dac_nid, 0x70500);
            self.unmute_node(cad, dac_nid, None);
            let _ = self.send_verb(cad, dac_nid, 0x70600 | (u32::from(PCM_STREAM_ID) << 4));
            let _ = self.send_verb(cad, dac_nid, 0x2_0000 | u32::from(FMT_48K_16BIT_STEREO));

            for &(node, child_idx) in &path {
                let _ = self.send_verb(cad, node, 0x70500);
                let conns = self.conn_list(cad, node);
                if conns.len() > 1 {
                    let _ = self.send_verb(cad, node, 0x70100 | u32::from(child_idx));
                }
                self.unmute_node(cad, node, Some(child_idx));
            }

            let pin_ctl = if (pin_caps & (1 << 3)) != 0 { 0xC0 } else { 0x40 };
            let _ = self.send_verb(cad, pin_nid, 0x70700 | pin_ctl);
            if (pin_caps & (1 << 16)) != 0 {
                let _ = self.send_verb(cad, pin_nid, 0x70C02);
            }
            return Some((dac_nid, pin_nid));
        }
        None
    }

    fn play_chunk_48k(&mut self, pcm_bytes: &[u8]) -> bool {
        if pcm_bytes.is_empty() || pcm_bytes.len() > PCM_DMA_BYTES {
            return false;
        }
        // Pad tiny buffers to >= 8 bytes so we always have >= 2 valid BDL entries (LVI >= 1).
        let total = pcm_bytes.len().max(8);
        let half = (total / 2) & !3;
        let half = half.max(4);
        let second = total - half;

        let pcm_virt = phys_to_virt(self.pcm_phys) as *mut u8;
        unsafe {
            core::ptr::copy_nonoverlapping(pcm_bytes.as_ptr(), pcm_virt, pcm_bytes.len());
            if total > pcm_bytes.len() {
                core::ptr::write_bytes(pcm_virt.add(pcm_bytes.len()), 0, total - pcm_bytes.len());
            }
        }

        let bdl_virt = phys_to_virt(self.bdl_phys) as *mut BdlEntry;
        unsafe {
            write_volatile(
                bdl_virt.add(0),
                BdlEntry {
                    addr: self.pcm_phys,
                    len: half as u32,
                    ioc: 0,
                },
            );
            write_volatile(
                bdl_virt.add(1),
                BdlEntry {
                    addr: self.pcm_phys + half as u64,
                    len: second as u32,
                    ioc: 1,
                },
            );
        }

        // Stop and reset OSD0 stream descriptor.
        w8(self.osd0, SD_CTL0, r8(self.osd0, SD_CTL0) & !SD_CTL_RUN);
        let dl_stop = crate::time::uptime_ms() + 10;
        while (r8(self.osd0, SD_CTL0) & SD_CTL_RUN) != 0 && crate::time::uptime_ms() < dl_stop {
            core::hint::spin_loop();
        }
        w8(self.osd0, SD_CTL0, SD_CTL_SRST);
        let dl_rst1 = crate::time::uptime_ms() + 10;
        while (r8(self.osd0, SD_CTL0) & SD_CTL_SRST) == 0 && crate::time::uptime_ms() < dl_rst1 {
            core::hint::spin_loop();
        }
        w8(self.osd0, SD_CTL0, 0);
        let dl_rst0 = crate::time::uptime_ms() + 10;
        while (r8(self.osd0, SD_CTL0) & SD_CTL_SRST) != 0 && crate::time::uptime_ms() < dl_rst0 {
            core::hint::spin_loop();
        }
        w8(self.osd0, SD_STS, SD_STS_BCIS | SD_STS_FIFOE | SD_STS_DESE);

        w32(self.osd0, SD_CBL, total as u32);
        w16(self.osd0, SD_LVI, 1);
        w16(self.osd0, SD_FMT, FMT_48K_16BIT_STEREO);
        w32(self.osd0, SD_BDLPL, self.bdl_phys as u32);
        w32(self.osd0, SD_BDLPU, (self.bdl_phys >> 32) as u32);
        w8(self.osd0, SD_CTL2, PCM_STREAM_ID << 4);
        fence(Ordering::SeqCst);

        w8(self.osd0, SD_CTL0, SD_CTL_RUN | SD_CTL_IOCE);

        let expected_ms = (total as u64 * 1000) / 192_000;
        let deadline = crate::time::uptime_ms() + expected_ms + 250;
        let mut ok = false;
        loop {
            let sts = r8(self.osd0, SD_STS);
            if (sts & (SD_STS_FIFOE | SD_STS_DESE)) != 0 {
                break;
            }
            if (sts & SD_STS_BCIS) != 0 {
                ok = true;
                break;
            }
            if crate::time::uptime_ms() >= deadline {
                break;
            }
            if crate::arch::cpu::interrupts_enabled() {
                crate::sched::sleep_ms(1);
            } else {
                crate::time::busy_wait_us(500);
            }
        }

        w8(self.osd0, SD_CTL0, r8(self.osd0, SD_CTL0) & !SD_CTL_RUN);
        w8(self.osd0, SD_STS, SD_STS_BCIS | SD_STS_FIFOE | SD_STS_DESE);
        ok
    }
}

/// Return `true` when an Intel HDA controller, codec AFG/DAC/Pin, and `OSD0`
/// stream are initialized and ready for 48 kHz 16-bit stereo PCM playback.
pub fn pcm_ready() -> bool {
    PCM_READY.load(Ordering::Acquire)
}

/// Play interleaved 16-bit stereo PCM samples at `rate` Hz via Intel HDA `OSD0`.
/// Resamples to 48 kHz when `rate != 48000`. Returns `false` if HDA PCM is not ready
/// or playback fails.
pub fn play_pcm(samples: &[i16], rate: u32) -> bool {
    if samples.len() < 2 || rate == 0 || !pcm_ready() {
        return false;
    }

    let mut guard = PCM_DEVICE.lock();
    let Some(ref mut dev) = *guard else {
        return false;
    };

    let frames_in = samples.len() / 2;
    let resampled: Vec<i16>;
    let pcm_i16: &[i16] = if rate == HDA_SAMPLE_RATE {
        &samples[..frames_in * 2]
    } else {
        let frames_out = ((frames_in as u64 * u64::from(HDA_SAMPLE_RATE)) / u64::from(rate)).max(1) as usize;
        resampled = {
            let mut v = Vec::with_capacity(frames_out * 2);
            for i in 0..frames_out {
                let pos = (i as u64 * u64::from(rate)) / u64::from(HDA_SAMPLE_RATE);
                let idx = (pos as usize).min(frames_in - 1);
                v.push(samples[idx * 2]);
                v.push(samples[idx * 2 + 1]);
            }
            v
        };
        &resampled
    };

    let byte_len = pcm_i16.len() * 2;
    let bytes = unsafe { core::slice::from_raw_parts(pcm_i16.as_ptr() as *const u8, byte_len) };
    let mut offset = 0usize;
    while offset < bytes.len() {
        let end = (offset + PCM_DMA_BYTES).min(bytes.len());
        if !dev.play_chunk_48k(&bytes[offset..end]) {
            return false;
        }
        offset = end;
    }
    true
}

/// Probe all PCI Intel HDA controllers (`class == 0x04 && subclass == 0x03`).
/// Idempotent: subsequent calls return the already-probed controller count.
pub fn init() -> usize {
    if let Some(ref existing) = *STATE.lock() {
        return existing.len();
    }

    let devs: Vec<_> = super::pci::DEVICES
        .lock()
        .iter()
        .filter(|d| d.class == 0x04 && d.subclass == 0x03)
        .copied()
        .collect();

    let mut probed = Vec::with_capacity(devs.len());
    for d in devs {
        let _ = super::pnp::install(d, "intel-hda", || {
            let info = probe_controller(d);
            let usable = info.reset_ok && info.pcm_ready;
            probed.push(info);
            usable.then_some(())
        });
    }

    let count = probed.len();
    let mut state = STATE.lock();
    if let Some(ref existing) = *state {
        return existing.len();
    }
    *state = Some(probed);
    count
}

/// Return a snapshot of the probed Intel HDA controllers and codec bitmaps.
pub fn status() -> HdaStatus {
    let state = STATE.lock();
    match &*state {
        Some(list) => HdaStatus {
            initialized: true,
            controllers: list.clone(),
        },
        None => HdaStatus {
            initialized: false,
            controllers: Vec::new(),
        },
    }
}
