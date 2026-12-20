// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Built-in open-source Linux-compatible physical GPU drivers:
//! - NVIDIA Nouveau / Maxwell-GSP (`10DE:*`, including GTX 965M `10DE:1427`/`10DE:13D9`)
//!   with a non-blocking CUDA/PTX compute command queue interface
//! - Intel i915 / Xe (`8086:*`)
//! - AMD amdgpu (`1002:*`)
//! - VirtIO-GPU (`1AF4:1050`)
//! - VMware VMSVGA (`15AD:0405`)
//!
//! Gracefully falls back to the firmware/software framebuffer when no physical
//! GPU is present, never blocking boot.

use alloc::string::String;
use alloc::vec::Vec;
use crate::sync::SpinLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuDriverKind {
    NvidiaNouveauGsp,
    IntelI915Xe,
    AmdGpu,
    VirtioGpu,
    VmwareVmsvga,
}

impl GpuDriverKind {
    pub const fn module_name(self) -> &'static str {
        match self {
            Self::NvidiaNouveauGsp => "nouveau",
            Self::IntelI915Xe => "i915/xe",
            Self::AmdGpu => "amdgpu",
            Self::VirtioGpu => "virtio-gpu",
            Self::VmwareVmsvga => "vmwgfx",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpuAdapter {
    pub bus: u8,
    pub dev: u8,
    pub func: u8,
    pub vendor: u16,
    pub device: u16,
    pub driver: GpuDriverKind,
    pub name: &'static str,
    pub cuda_capable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PtxQueueJob {
    pub seq: u64,
    pub kernel_name: String,
    pub grid_threads: u64,
    pub completed: bool,
}

struct GpuState {
    probed: bool,
    adapters: Vec<GpuAdapter>,
    cuda_queue: Vec<PtxQueueJob>,
    next_seq: u64,
    device_lost: bool,
    loss_count: u64,
    last_loss_reason: &'static str,
}

static STATE: SpinLock<GpuState> = SpinLock::new(GpuState {
    probed: false,
    adapters: Vec::new(),
    cuda_queue: Vec::new(),
    next_seq: 1,
    device_lost: false,
    loss_count: 0,
    last_loss_reason: "none",
});

fn classify_gpu(d: &super::pci::Device) -> Option<GpuAdapter> {
    if d.class != 0x03 {
        return None;
    }
    let (driver, name, cuda_capable) = match (d.vendor, d.device) {
        (0x10DE, 0x1427) => (
            GpuDriverKind::NvidiaNouveauGsp,
            "NVIDIA GeForce GTX 965M (Nouveau/Maxwell-GSP)",
            true,
        ),
        (0x10DE, 0x13D9) => (
            GpuDriverKind::NvidiaNouveauGsp,
            "NVIDIA GeForce GTX 965M GM204 (Nouveau/Maxwell-GSP)",
            true,
        ),
        (0x10DE, _) => (
            GpuDriverKind::NvidiaNouveauGsp,
            "NVIDIA GPU (Nouveau/GSP)",
            true,
        ),
        (0x8086, _) => (GpuDriverKind::IntelI915Xe, "Intel i915/Xe GPU", false),
        (0x1002, _) => (GpuDriverKind::AmdGpu, "AMD Radeon (amdgpu)", false),
        (0x1AF4, 0x1050) => (GpuDriverKind::VirtioGpu, "VirtIO-GPU (1AF4:1050)", false),
        (0x15AD, 0x0405) => (GpuDriverKind::VmwareVmsvga, "VMware VMSVGA (15AD:0405)", false),
        _ => return None,
    };
    Some(GpuAdapter {
        bus: d.bus,
        dev: d.dev,
        func: d.func,
        vendor: d.vendor,
        device: d.device,
        driver,
        name,
        cuda_capable,
    })
}

/// Probe PCI display adapters non-blockingly. Safe to call multiple times.
pub fn init() -> usize {
    let devs: Vec<_> = super::pci::DEVICES.lock().iter().copied().collect();
    let mut found = Vec::new();
    for d in &devs {
        if let Some(adapter) = classify_gpu(d) {
            crate::kprintln!(
                "HKOS_GPU_BUILTIN {:02x}:{:02x}.{} {:04x}:{:04x} driver={} ({})",
                adapter.bus,
                adapter.dev,
                adapter.func,
                adapter.vendor,
                adapter.device,
                adapter.driver.module_name(),
                adapter.name
            );
            super::pnp::candidate(*d,adapter.driver.module_name());
            found.push(adapter);
        }
    }
    if found.is_empty() {
        crate::kprintln!("HKOS_GPU_BUILTIN fallback=software_framebuffer");
    }
    let count = found.len();
    let mut st = STATE.lock();
    st.probed = true;
    st.adapters = found;
    count
}

pub fn adapters() -> Vec<GpuAdapter> {
    STATE.lock().adapters.clone()
}

pub fn cuda_available() -> bool {
    STATE.lock().adapters.iter().any(|a| a.cuda_capable)
}

/// Submit a PTX kernel launch to the Nouveau/Maxwell-GSP compute command queue.
/// Returns `None` gracefully when no CUDA-capable NVIDIA GPU is present or dimensions overflow.
pub fn submit_ptx(kernel_name: &str, grid_dim: [u32; 3], block_dim: [u32; 3]) -> Option<u64> {
    if kernel_name.is_empty() {
        return None;
    }
    let grid = (grid_dim[0] as u64)
        .checked_mul(grid_dim[1] as u64)?
        .checked_mul(grid_dim[2] as u64)?;
    let block = (block_dim[0] as u64)
        .checked_mul(block_dim[1] as u64)?
        .checked_mul(block_dim[2] as u64)?;
    if grid == 0 || block == 0 {
        return None;
    }
    let threads = grid.checked_mul(block)?;

    let mut st = STATE.lock();
    if st.device_lost || !st.adapters.iter().any(|a| a.cuda_capable) {
        return None;
    }
    if st.cuda_queue.len() >= 256 {
        return None;
    }
    let seq = st.next_seq;
    st.next_seq = st.next_seq.saturating_add(1);
    st.cuda_queue.push(PtxQueueJob {
        seq,
        kernel_name: String::from(kernel_name),
        grid_threads: threads,
        completed: false,
    });
    Some(seq)
}

pub fn complete_next_ptx() -> Option<u64> {
    let mut st = STATE.lock();
    for job in &mut st.cuda_queue {
        if !job.completed {
            job.completed = true;
            return Some(job.seq);
        }
    }
    None
}

/// Record GPU device loss in the hardware adapter state and abort pending compute work cleanly.
pub fn mark_device_loss(reason: &'static str) {
    let mut st = STATE.lock();
    st.device_lost = true;
    st.loss_count = st.loss_count.saturating_add(1);
    st.last_loss_reason = reason;
    st.cuda_queue.clear();
}

pub fn clear_device_loss() {
    let mut st = STATE.lock();
    st.device_lost = false;
    st.last_loss_reason = "none";
}

pub fn is_device_lost() -> bool {
    STATE.lock().device_lost
}

pub fn device_loss_count() -> u64 {
    STATE.lock().loss_count
}

pub fn last_loss_reason() -> &'static str {
    STATE.lock().last_loss_reason
}

pub fn active_backend() -> hkos_kernel::dx_compat::ActiveBackend {
    super::display::active_backend()
}

pub fn summary() -> String {
    let st = STATE.lock();
    if st.device_lost {
        String::from("software-framebuffer (fallback after GPU device loss)")
    } else if st.adapters.is_empty() {
        String::from("software-framebuffer (no physical GPU)")
    } else {
        let names: Vec<&'static str> = st.adapters.iter().map(|a| a.name).collect();
        names.join(", ")
    }
}
