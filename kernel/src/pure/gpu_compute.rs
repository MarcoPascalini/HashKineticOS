// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! GPU compute backend capability gating and NVIDIA CUDA compatibility runtime (§33).
//! Pure `no_std` + `alloc`, zero `unsafe`, checked integer arithmetic, no floating point.
extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

pub const PCI_VENDOR_INTEL: u16 = 0x8086;
pub const PCI_VENDOR_AMD: u16 = 0x1002;
pub const PCI_VENDOR_NVIDIA: u16 = 0x10DE;
pub const PCI_VENDOR_VIRTIO: u16 = 0x1AF4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ComputeBackend {
    VulkanCompute,
    DirectCompute,
    OpenCl,
    CudaCompat,
    HipRocm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuVendor {
    Intel,
    Amd,
    Nvidia,
    Virtio,
    Other,
}

impl GpuVendor {
    pub fn from_pci_vendor(id: u16) -> Self {
        match id {
            PCI_VENDOR_INTEL => Self::Intel,
            PCI_VENDOR_AMD => Self::Amd,
            PCI_VENDOR_NVIDIA => Self::Nvidia,
            PCI_VENDOR_VIRTIO => Self::Virtio,
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuComputeDevice {
    pub vendor: GpuVendor,
    pub pci_vendor_id: u16,
    pub pci_device_id: u16,
    pub name: String,
    pub vram_bytes: u64,
    pub max_workgroup_size: u32,
    pub max_grid_dim: [u32; 3],
    pub max_block_dim: [u32; 3],
    pub supported_backends: Vec<ComputeBackend>,
    pub cuda_driver_qualified: bool,
    pub ptx_to_spirv_ready: bool,
    pub compute_capability: Option<(u16, u16)>,
}

impl GpuComputeDevice {
    /// Honest CUDA qualification: never inferred solely from NVIDIA PCI vendor ID.
    pub fn is_cuda_qualified(&self) -> bool {
        self.cuda_driver_qualified
            && self.ptx_to_spirv_ready
            && self.compute_capability.is_some()
            && self.supported_backends.contains(&ComputeBackend::CudaCompat)
    }

    pub fn supports_backend(&self, backend: ComputeBackend) -> bool {
        match backend {
            ComputeBackend::CudaCompat => self.is_cuda_qualified(),
            other => self.supported_backends.contains(&other),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CudaError {
    RuntimeUnqualified,
    InvalidContext,
    OutOfMemory,
    ZeroAllocation,
    InvalidPointer,
    InvalidStream,
    InvalidLaunchConfig,
    GridBoundsExceeded,
    BlockBoundsExceeded,
    ArithmeticOverflow,
    KernelEmpty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CudaContext {
    pub id: u32,
    pub active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CudaDeviceMem {
    pub ptr: u64,
    pub size: u64,
    pub ctx_id: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CudaStream {
    pub id: u32,
    pub ctx_id: u32,
    pub pending_ops: u32,
    pub synced: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CudaLaunchConfig {
    pub grid: [u32; 3],
    pub block: [u32; 3],
    pub shared_mem_bytes: u32,
    pub stream_id: u32,
}

pub struct CudaRuntime {
    device: GpuComputeDevice,
    contexts: BTreeMap<u32, CudaContext>,
    allocations: BTreeMap<u64, CudaDeviceMem>,
    streams: BTreeMap<u32, CudaStream>,
    allocated_vram: u64,
    next_ctx_id: u32,
    next_stream_id: u32,
    next_ptr: u64,
    dispatched_kernels: u64,
}

impl CudaRuntime {
    pub fn new(device: GpuComputeDevice) -> Result<Self, CudaError> {
        if !device.is_cuda_qualified() {
            return Err(CudaError::RuntimeUnqualified);
        }
        Ok(Self {
            device,
            contexts: BTreeMap::new(),
            allocations: BTreeMap::new(),
            streams: BTreeMap::new(),
            allocated_vram: 0,
            next_ctx_id: 1,
            next_stream_id: 1,
            next_ptr: 0x1000_0000,
            dispatched_kernels: 0,
        })
    }

    pub fn device(&self) -> &GpuComputeDevice { &self.device }
    pub fn allocated_vram(&self) -> u64 { self.allocated_vram }
    pub fn dispatched_kernels(&self) -> u64 { self.dispatched_kernels }

    pub fn create_context(&mut self) -> Result<u32, CudaError> {
        let id = self.next_ctx_id;
        self.next_ctx_id = id.checked_add(1).ok_or(CudaError::ArithmeticOverflow)?;
        self.contexts.insert(id, CudaContext { id, active: true });
        Ok(id)
    }

    fn require_ctx(&self, ctx_id: u32) -> Result<(), CudaError> {
        match self.contexts.get(&ctx_id) {
            Some(c) if c.active => Ok(()),
            _ => Err(CudaError::InvalidContext),
        }
    }

    pub fn alloc_vram(&mut self, ctx_id: u32, bytes: u64) -> Result<CudaDeviceMem, CudaError> {
        self.require_ctx(ctx_id)?;
        if bytes == 0 {
            return Err(CudaError::ZeroAllocation);
        }
        let next_total = self.allocated_vram.checked_add(bytes).ok_or(CudaError::ArithmeticOverflow)?;
        if next_total > self.device.vram_bytes {
            return Err(CudaError::OutOfMemory);
        }
        let aligned = bytes.checked_add(255).ok_or(CudaError::ArithmeticOverflow)? & !255u64;
        let ptr = self.next_ptr;
        self.next_ptr = ptr.checked_add(aligned).ok_or(CudaError::ArithmeticOverflow)?;
        self.allocated_vram = next_total;
        let mem = CudaDeviceMem { ptr, size: bytes, ctx_id };
        self.allocations.insert(ptr, mem);
        Ok(mem)
    }

    pub fn free_vram(&mut self, ptr: u64) -> Result<u64, CudaError> {
        let mem = self.allocations.remove(&ptr).ok_or(CudaError::InvalidPointer)?;
        self.allocated_vram = self.allocated_vram.checked_sub(mem.size).ok_or(CudaError::ArithmeticOverflow)?;
        Ok(mem.size)
    }

    pub fn create_stream(&mut self, ctx_id: u32) -> Result<u32, CudaError> {
        self.require_ctx(ctx_id)?;
        let id = self.next_stream_id;
        self.next_stream_id = id.checked_add(1).ok_or(CudaError::ArithmeticOverflow)?;
        self.streams.insert(id, CudaStream { id, ctx_id, pending_ops: 0, synced: true });
        Ok(id)
    }

    pub fn launch_kernel(&mut self, ctx_id: u32, kernel: &str, cfg: CudaLaunchConfig) -> Result<u64, CudaError> {
        self.require_ctx(ctx_id)?;
        if kernel.is_empty() {
            return Err(CudaError::KernelEmpty);
        }
        for i in 0..3 {
            if cfg.grid[i] == 0 || cfg.block[i] == 0 {
                return Err(CudaError::InvalidLaunchConfig);
            }
            if cfg.grid[i] > self.device.max_grid_dim[i] {
                return Err(CudaError::GridBoundsExceeded);
            }
            if cfg.block[i] > self.device.max_block_dim[i] {
                return Err(CudaError::BlockBoundsExceeded);
            }
        }
        let threads_per_block = cfg.block[0]
            .checked_mul(cfg.block[1])
            .and_then(|v| v.checked_mul(cfg.block[2]))
            .ok_or(CudaError::ArithmeticOverflow)?;
        if threads_per_block > self.device.max_workgroup_size {
            return Err(CudaError::BlockBoundsExceeded);
        }
        let stream = self.streams.get_mut(&cfg.stream_id).ok_or(CudaError::InvalidStream)?;
        if stream.ctx_id != ctx_id {
            return Err(CudaError::InvalidStream);
        }
        stream.pending_ops = stream.pending_ops.checked_add(1).ok_or(CudaError::ArithmeticOverflow)?;
        stream.synced = false;
        self.dispatched_kernels = self.dispatched_kernels.checked_add(1).ok_or(CudaError::ArithmeticOverflow)?;
        Ok(self.dispatched_kernels)
    }

    pub fn sync_stream(&mut self, stream_id: u32) -> Result<u32, CudaError> {
        let stream = self.streams.get_mut(&stream_id).ok_or(CudaError::InvalidStream)?;
        let completed = stream.pending_ops;
        stream.pending_ops = 0;
        stream.synced = true;
        Ok(completed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn sample_nvidia(driver_ok: bool, ptx_ok: bool) -> GpuComputeDevice {
        GpuComputeDevice {
            vendor: GpuVendor::from_pci_vendor(PCI_VENDOR_NVIDIA),
            pci_vendor_id: PCI_VENDOR_NVIDIA,
            pci_device_id: 0x2684,
            name: String::from("NVIDIA RTX"),
            vram_bytes: 1024 * 1024,
            max_workgroup_size: 1024,
            max_grid_dim: [65535, 65535, 65535],
            max_block_dim: [1024, 1024, 64],
            supported_backends: vec![ComputeBackend::VulkanCompute, ComputeBackend::CudaCompat],
            cuda_driver_qualified: driver_ok,
            ptx_to_spirv_ready: ptx_ok,
            compute_capability: Some((8, 9)),
        }
    }

    #[test]
    fn honest_cuda_gating_refuses_unqualified_nvidia_pci() {
        let no_drv = sample_nvidia(false, true);
        assert_eq!(no_drv.vendor, GpuVendor::Nvidia);
        assert!(no_drv.supports_backend(ComputeBackend::VulkanCompute));
        assert!(!no_drv.supports_backend(ComputeBackend::CudaCompat));
        assert_eq!(CudaRuntime::new(no_drv).err(), Some(CudaError::RuntimeUnqualified));

        let no_ptx = sample_nvidia(true, false);
        assert!(!no_ptx.supports_backend(ComputeBackend::CudaCompat));
        assert_eq!(CudaRuntime::new(no_ptx).err(), Some(CudaError::RuntimeUnqualified));
    }

    #[test]
    fn vram_allocation_bounds_and_free() {
        let mut rt = CudaRuntime::new(sample_nvidia(true, true)).unwrap();
        let ctx = rt.create_context().unwrap();
        assert_eq!(rt.alloc_vram(ctx, 0), Err(CudaError::ZeroAllocation));
        let m1 = rt.alloc_vram(ctx, 512 * 1024).unwrap();
        assert_eq!(rt.allocated_vram(), 512 * 1024);
        assert_eq!(rt.alloc_vram(ctx, 600 * 1024), Err(CudaError::OutOfMemory));
        assert_eq!(rt.free_vram(m1.ptr), Ok(512 * 1024));
        assert_eq!(rt.allocated_vram(), 0);
        assert_eq!(rt.free_vram(m1.ptr), Err(CudaError::InvalidPointer));
    }

    #[test]
    fn compute_dispatch_validation_and_stream_sync() {
        let mut rt = CudaRuntime::new(sample_nvidia(true, true)).unwrap();
        let ctx = rt.create_context().unwrap();
        let stream = rt.create_stream(ctx).unwrap();

        let bad_grid = CudaLaunchConfig { grid: [70000, 1, 1], block: [32, 1, 1], shared_mem_bytes: 0, stream_id: stream };
        assert_eq!(rt.launch_kernel(ctx, "saxpy", bad_grid), Err(CudaError::GridBoundsExceeded));

        let bad_block = CudaLaunchConfig { grid: [1, 1, 1], block: [32, 32, 2], shared_mem_bytes: 0, stream_id: stream };
        assert_eq!(rt.launch_kernel(ctx, "saxpy", bad_block), Err(CudaError::BlockBoundsExceeded));

        let ok_cfg = CudaLaunchConfig { grid: [16, 1, 1], block: [256, 1, 1], shared_mem_bytes: 1024, stream_id: stream };
        assert_eq!(rt.launch_kernel(ctx, "", ok_cfg), Err(CudaError::KernelEmpty));
        assert_eq!(rt.launch_kernel(ctx, "saxpy", ok_cfg), Ok(1));
        assert_eq!(rt.launch_kernel(ctx, "gemm", ok_cfg), Ok(2));
        assert_eq!(rt.sync_stream(stream), Ok(2));
        assert_eq!(rt.sync_stream(stream), Ok(0));
    }
}
