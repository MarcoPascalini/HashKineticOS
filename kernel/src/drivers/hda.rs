// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Intel High Definition Audio (HDA) PCI discovery and controller/codec probe.
//!
//! Probes PCI class 0x04 / subclass 0x03 controllers, maps BAR0 MMIO, resets
//! the controller via `GCTL.CRST`, and reads `GCAP`, `VMAJ`, `VMIN`, and the
//! `STATESTS` codec presence bitmap. PCM stream playback is not implemented yet.
use crate::sync::SpinLock;
use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};

const HDA_MMIO_LEN: u64 = 0x4000;

const REG_GCAP: u64 = 0x00;
const REG_VMIN: u64 = 0x02;
const REG_VMAJ: u64 = 0x03;
const REG_GCTL: u64 = 0x08;
const REG_STATESTS: u64 = 0x0E;

const GCTL_CRST: u32 = 1 << 0;
const STATESTS_MASK: u16 = 0x7FFF;
const RESET_TIMEOUT_MS: u64 = 50;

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

#[inline]
fn r8(base: u64, off: u64) -> u8 {
    unsafe { read_volatile((base + off) as *const u8) }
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
        };
    };

    // Enter controller reset: clear GCTL.CRST and wait until CRST reads 0.
    let gctl = r32(base, REG_GCTL);
    w32(base, REG_GCTL, gctl & !GCTL_CRST);
    let entered_reset = wait_crst(base, false);

    let mut reset_ok = false;
    let mut statests = 0u16;
    if entered_reset {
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

    crate::kprintln!(
        "HKOS_HDA {:02x}:{:02x}.{} {:04x}:{:04x} bar0={:#x} reset_ok={} ver={}.{} gcap={:#06x} statests={:#06x} codecs={}",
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
        (statests & STATESTS_MASK).count_ones()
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
    }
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
        probed.push(probe_controller(d));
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
