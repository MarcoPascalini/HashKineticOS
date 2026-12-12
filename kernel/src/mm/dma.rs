// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kernel pinned page-aligned DMA buffer allocator backed by `mm::frame`
//! and tracked by `hkos_kernel::dma::DmaRegistry` (Ticket 042 / G03-G).

use core::sync::atomic::{fence, Ordering};
use crate::sync::SpinLock;
pub use hkos_kernel::dma::{
    DmaDevice, DmaDirection, DmaError, DmaMapping, DmaRegistry, PAGE_SIZE,
};
use super::{frame, phys_ptr};

/// Default global pinned DMA budget: 64 MiB.
const DEFAULT_GLOBAL_DMA_BUDGET: usize = 64 * 1024 * 1024;

static REGISTRY: SpinLock<Option<DmaRegistry>> = SpinLock::new(None);

fn with_registry<R>(f: impl FnOnce(&mut DmaRegistry) -> R) -> R {
    let mut guard = REGISTRY.lock();
    let reg = guard.get_or_insert_with(|| DmaRegistry::new(DEFAULT_GLOBAL_DMA_BUDGET));
    f(reg)
}

pub fn register_device(spec: DmaDevice) {
    with_registry(|r| r.register_device(spec));
}

pub struct DmaBuffer {
    mapping: DmaMapping,
    released: bool,
}

impl DmaBuffer {
    /// Allocate a zeroed, pinned, page-aligned DMA buffer for `device_id`.
    pub fn alloc(device_id: u32, len: usize, direction: DmaDirection) -> Result<Self, DmaError> {
        let (_pages, order) = hkos_kernel::dma::pages_and_order(len)?;
        let order_u8 = u8::try_from(order).map_err(|_| DmaError::AddressOverflow)?;
        let phys = frame::alloc_order(order_u8).ok_or(DmaError::MemoryPressure)?;
        let bytes = (1usize << order) * PAGE_SIZE;
        unsafe { core::ptr::write_bytes(phys_ptr::<u8>(phys), 0, bytes); }
        match with_registry(|r| r.map(device_id, phys, len, direction)) {
            Ok(mapping) => Ok(Self { mapping, released: false }),
            Err(e) => {
                frame::free_order(phys, order_u8);
                Err(e)
            }
        }
    }

    pub fn phys(&self) -> u64 { self.mapping.phys }
    pub fn iova(&self) -> u64 { self.mapping.iova }
    pub fn len(&self) -> usize { self.mapping.len }
    pub fn is_empty(&self) -> bool { self.mapping.len == 0 }
    pub fn device_id(&self) -> u32 { self.mapping.device_id }

    pub fn as_slice(&self) -> &[u8] {
        unsafe { core::slice::from_raw_parts(phys_ptr::<u8>(self.mapping.phys), self.mapping.len) }
    }

    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        unsafe { core::slice::from_raw_parts_mut(phys_ptr::<u8>(self.mapping.phys), self.mapping.len) }
    }

    pub fn sync_for_device(&self) -> Result<(), DmaError> {
        let _ = with_registry(|r| r.sync_for_device(self.mapping.id, self.mapping.device_id))?;
        fence(Ordering::SeqCst);
        Ok(())
    }

    pub fn sync_for_cpu(&self) -> Result<(), DmaError> {
        fence(Ordering::SeqCst);
        let _ = with_registry(|r| r.sync_for_cpu(self.mapping.id, self.mapping.device_id))?;
        Ok(())
    }
}

impl Drop for DmaBuffer {
    fn drop(&mut self) {
        if !self.released {
            self.released = true;
            if let Ok(m) = with_registry(|r| r.unmap(self.mapping.id, self.mapping.device_id)) {
                frame::free_order(m.phys, m.order as u8);
            }
        }
    }
}

/// Release all pinned DMA buffers owned by `device_id` on device failure/teardown.
pub fn cleanup_device(device_id: u32) -> usize {
    let released = with_registry(|r| r.cleanup_device(device_id));
    let count = released.len();
    for m in released {
        frame::free_order(m.phys, m.order as u8);
    }
    count
}
