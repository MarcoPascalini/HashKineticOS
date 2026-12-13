// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Hardware-independent DMA allocation, IOVA/IOMMU mapping, cache coherency,
//! and device-ownership lifetime tracking (Ticket 042 / G03-G).

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

pub const PAGE_SIZE: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DmaDirection {
    ToDevice,
    FromDevice,
    Bidirectional,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheCoherency {
    Coherent,
    NonCoherent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IommuMode {
    /// Physical address == IOVA (no IOMMU translation).
    Identity,
    /// Dedicated non-overlapping IOVA window starting at `base`.
    Remapped { base: u64, limit: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DmaError {
    InvalidSize,
    AlignmentViolation,
    AddressOverflow,
    DmaMaskExceeded,
    BoundaryCrossed,
    MemoryPressure,
    UnknownDevice,
    DeviceMismatch,
    NotFound,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DmaDevice {
    pub id: u32,
    /// Maximum addressable DMA address (e.g. `u32::MAX as u64` for 32-bit DMA).
    pub dma_mask: u64,
    /// Optional power-of-two boundary that a single mapping may not cross (0 = none).
    pub boundary: u64,
    /// Per-device pinned DMA byte budget.
    pub max_bytes: usize,
    pub coherency: CacheCoherency,
    pub iommu: IommuMode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DmaMapping {
    pub id: u64,
    pub device_id: u32,
    pub phys: u64,
    pub iova: u64,
    pub len: usize,
    pub pages: usize,
    pub order: usize,
    pub direction: DmaDirection,
    pub pinned: bool,
    pub sync_to_device_count: u64,
    pub sync_from_device_count: u64,
}

/// Compute the smallest power-of-two page order that holds `len` bytes.
pub fn pages_and_order(len: usize) -> Result<(usize, usize), DmaError> {
    if len == 0 {
        return Err(DmaError::InvalidSize);
    }
    let pages = len.checked_add(PAGE_SIZE - 1).ok_or(DmaError::AddressOverflow)? / PAGE_SIZE;
    let mut order = 0usize;
    let mut span = 1usize;
    while span < pages {
        span = span.checked_shl(1).ok_or(DmaError::AddressOverflow)?;
        order += 1;
    }
    Ok((pages, order))
}

struct DeviceState {
    spec: DmaDevice,
    pinned_bytes: usize,
    next_iova: u64,
    /// Reclaimed IOVA intervals (`start -> len`) for `IommuMode::Remapped`, kept coalesced.
    free_iovas: BTreeMap<u64, u64>,
}

impl DeviceState {
    fn alloc_iova(&mut self, alloc_bytes: u64, boundary: u64) -> Result<u64, DmaError> {
        match self.spec.iommu {
            IommuMode::Identity => Err(DmaError::InvalidSize),
            IommuMode::Remapped { limit, .. } => {
                // First-fit search in reclaimed IOVA intervals.
                let mut found = None;
                for (&start, &len) in &self.free_iovas {
                    if len < alloc_bytes {
                        continue;
                    }
                    let Some(end) = start.checked_add(alloc_bytes - 1) else { continue; };
                    if end > limit || end > self.spec.dma_mask {
                        continue;
                    }
                    if boundary != 0 {
                        let mask = boundary - 1;
                        if (start & !mask) != (end & !mask) {
                            continue;
                        }
                    }
                    found = Some((start, len));
                    break;
                }
                if let Some((start, len)) = found {
                    self.free_iovas.remove(&start);
                    if len > alloc_bytes {
                        self.free_iovas.insert(start + alloc_bytes, len - alloc_bytes);
                    }
                    return Ok(start);
                }
                let start = self.next_iova;
                let end = start.checked_add(alloc_bytes - 1).ok_or(DmaError::AddressOverflow)?;
                if end > limit {
                    return Err(DmaError::DmaMaskExceeded);
                }
                let next = end.checked_add(1).ok_or(DmaError::AddressOverflow)?;
                if boundary != 0 {
                    let mask = boundary - 1;
                    if (start & !mask) != (end & !mask) {
                        return Err(DmaError::BoundaryCrossed);
                    }
                }
                self.next_iova = next;
                Ok(start)
            }
        }
    }

    fn free_iova(&mut self, mut start: u64, mut len: u64) {
        if !matches!(self.spec.iommu, IommuMode::Remapped { .. }) || len == 0 {
            return;
        }
        // Coalesce with preceding interval if adjacent.
        if let Some((&prev_start, &prev_len)) = self.free_iovas.range(..start).next_back() {
            if prev_start.saturating_add(prev_len) == start {
                self.free_iovas.remove(&prev_start);
                start = prev_start;
                len = len.saturating_add(prev_len);
            }
        }
        // Coalesce with following interval if adjacent.
        let end = start.saturating_add(len);
        if let Some(next_len) = self.free_iovas.remove(&end) {
            len = len.saturating_add(next_len);
        }
        // If this interval reaches the bump cursor, rewind next_iova.
        if start.saturating_add(len) == self.next_iova {
            self.next_iova = start;
        } else {
            self.free_iovas.insert(start, len);
        }
    }
}

/// Tracks pinned DMA mappings, IOVA assignments, cache syncs, and per-device cleanup.
pub struct DmaRegistry {
    global_max_bytes: usize,
    global_pinned_bytes: usize,
    next_id: u64,
    devices: BTreeMap<u32, DeviceState>,
    mappings: BTreeMap<u64, DmaMapping>,
}

impl DmaRegistry {
    pub fn new(global_max_bytes: usize) -> Self {
        Self {
            global_max_bytes,
            global_pinned_bytes: 0,
            next_id: 1,
            devices: BTreeMap::new(),
            mappings: BTreeMap::new(),
        }
    }

    pub fn register_device(&mut self, spec: DmaDevice) {
        let next_iova = match spec.iommu {
            IommuMode::Identity => 0,
            IommuMode::Remapped { base, .. } => base,
        };
        self.devices.insert(
            spec.id,
            DeviceState { spec, pinned_bytes: 0, next_iova, free_iovas: BTreeMap::new() },
        );
    }

    pub fn global_pinned_bytes(&self) -> usize {
        self.global_pinned_bytes
    }

    pub fn device_pinned_bytes(&self, device_id: u32) -> Option<usize> {
        self.devices.get(&device_id).map(|d| d.pinned_bytes)
    }

    pub fn active_mappings(&self) -> usize {
        self.mappings.len()
    }

    /// Validate and register a pinned, page-aligned physical buffer for `device_id`.
    pub fn map(
        &mut self,
        device_id: u32,
        phys: u64,
        len: usize,
        direction: DmaDirection,
    ) -> Result<DmaMapping, DmaError> {
        if phys % PAGE_SIZE as u64 != 0 {
            return Err(DmaError::AlignmentViolation);
        }
        let (pages, order) = pages_and_order(len)?;
        let alloc_bytes = (1usize << order).checked_mul(PAGE_SIZE).ok_or(DmaError::AddressOverflow)?;
        let _phys_end = phys.checked_add(alloc_bytes as u64 - 1).ok_or(DmaError::AddressOverflow)?;

        let dev = self.devices.get_mut(&device_id).ok_or(DmaError::UnknownDevice)?;
        if dev.spec.boundary != 0 && !dev.spec.boundary.is_power_of_two() {
            return Err(DmaError::AlignmentViolation);
        }
        if self.global_pinned_bytes.checked_add(alloc_bytes).is_none_or(|b| b > self.global_max_bytes)
            || dev.pinned_bytes.checked_add(alloc_bytes).is_none_or(|b| b > dev.spec.max_bytes)
        {
            return Err(DmaError::MemoryPressure);
        }

        let iova = match dev.spec.iommu {
            IommuMode::Identity => {
                let iova_end = phys.checked_add(alloc_bytes as u64 - 1).ok_or(DmaError::AddressOverflow)?;
                if iova_end > dev.spec.dma_mask {
                    return Err(DmaError::DmaMaskExceeded);
                }
                if dev.spec.boundary != 0 {
                    let mask = dev.spec.boundary - 1;
                    if (phys & !mask) != (iova_end & !mask) {
                        return Err(DmaError::BoundaryCrossed);
                    }
                }
                phys
            }
            IommuMode::Remapped { .. } => {
                let addr = dev.alloc_iova(alloc_bytes as u64, dev.spec.boundary)?;
                let iova_end = addr.checked_add(alloc_bytes as u64 - 1).ok_or(DmaError::AddressOverflow)?;
                if iova_end > dev.spec.dma_mask {
                    dev.free_iova(addr, alloc_bytes as u64);
                    return Err(DmaError::DmaMaskExceeded);
                }
                addr
            }
        };

        let id = self.next_id;
        self.next_id += 1;
        self.global_pinned_bytes += alloc_bytes;
        dev.pinned_bytes += alloc_bytes;

        let mapping = DmaMapping {
            id,
            device_id,
            phys,
            iova,
            len,
            pages,
            order,
            direction,
            pinned: true,
            sync_to_device_count: 0,
            sync_from_device_count: 0,
        };
        self.mappings.insert(id, mapping);
        Ok(mapping)
    }

    /// Record a cache-coherency sync before device DMA read/write.
    pub fn sync_for_device(&mut self, id: u64, device_id: u32) -> Result<CacheCoherency, DmaError> {
        let m = self.mappings.get_mut(&id).ok_or(DmaError::NotFound)?;
        if m.device_id != device_id {
            return Err(DmaError::DeviceMismatch);
        }
        m.sync_to_device_count += 1;
        Ok(self.devices[&device_id].spec.coherency)
    }

    /// Record a cache-coherency sync before CPU reads device-written DMA data.
    pub fn sync_for_cpu(&mut self, id: u64, device_id: u32) -> Result<CacheCoherency, DmaError> {
        let m = self.mappings.get_mut(&id).ok_or(DmaError::NotFound)?;
        if m.device_id != device_id {
            return Err(DmaError::DeviceMismatch);
        }
        m.sync_from_device_count += 1;
        Ok(self.devices[&device_id].spec.coherency)
    }

    /// Unmap a single DMA buffer owned by `device_id`, returning its metadata for frame release.
    pub fn unmap(&mut self, id: u64, device_id: u32) -> Result<DmaMapping, DmaError> {
        let owner = self.mappings.get(&id).ok_or(DmaError::NotFound)?.device_id;
        if owner != device_id {
            return Err(DmaError::DeviceMismatch);
        }
        let m = self.mappings.remove(&id).unwrap();
        let alloc_bytes = (1usize << m.order) * PAGE_SIZE;
        self.global_pinned_bytes = self.global_pinned_bytes.saturating_sub(alloc_bytes);
        if let Some(dev) = self.devices.get_mut(&device_id) {
            dev.pinned_bytes = dev.pinned_bytes.saturating_sub(alloc_bytes);
            dev.free_iova(m.iova, alloc_bytes as u64);
        }
        Ok(m)
    }

    /// Check whether `[iova, iova + len)` is within an active DMA mapping owned by `device_id`.
    pub fn is_mapped_iova(&self, device_id: u32, iova: u64, len: usize) -> bool {
        if len == 0 {
            return false;
        }
        let Some(req_end) = iova.checked_add(len as u64 - 1) else { return false; };
        self.mappings.values().any(|m| {
            m.device_id == device_id
                && iova >= m.iova
                && m.iova
                    .checked_add(((1usize << m.order) * PAGE_SIZE) as u64 - 1)
                    .is_some_and(|end| req_end <= end)
        })
    }

    /// Tear down a device, releasing all its pinned mappings and removing it from the registry.
    pub fn unregister_device(&mut self, device_id: u32) -> Result<Vec<DmaMapping>, DmaError> {
        if !self.devices.contains_key(&device_id) {
            return Err(DmaError::UnknownDevice);
        }
        let released = self.cleanup_device(device_id);
        self.devices.remove(&device_id);
        Ok(released)
    }

    /// Release all pinned DMA mappings owned by `device_id` (e.g. on device failure/reset).
    pub fn cleanup_device(&mut self, device_id: u32) -> Vec<DmaMapping> {
        let ids: Vec<u64> = self
            .mappings
            .values()
            .filter(|m| m.device_id == device_id)
            .map(|m| m.id)
            .collect();
        let mut released = Vec::with_capacity(ids.len());
        for id in ids {
            if let Ok(m) = self.unmap(id, device_id) {
                released.push(m);
            }
        }
        released
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev32(id: u32) -> DmaDevice {
        DmaDevice {
            id,
            dma_mask: u32::MAX as u64,
            boundary: 64 * 1024,
            max_bytes: 32 * 1024,
            coherency: CacheCoherency::NonCoherent,
            iommu: IommuMode::Identity,
        }
    }

    #[test]
    fn alignment_size_and_boundary_checks() {
        let mut reg = DmaRegistry::new(64 * 1024);
        reg.register_device(dev32(1));
        assert_eq!(reg.map(1, 0x1001, 4096, DmaDirection::ToDevice), Err(DmaError::AlignmentViolation));
        assert_eq!(reg.map(1, 0x1000, 0, DmaDirection::ToDevice), Err(DmaError::InvalidSize));
        // 0xF000 + 8192 crosses 64 KiB boundary at 0x10000
        assert_eq!(reg.map(1, 0xF000, 8192, DmaDirection::Bidirectional), Err(DmaError::BoundaryCrossed));
        // Above 32-bit DMA mask
        assert_eq!(reg.map(1, 0x1_0000_0000, 4096, DmaDirection::FromDevice), Err(DmaError::DmaMaskExceeded));
    }

    #[test]
    fn remapped_iommu_and_coherency_syncs() {
        let mut reg = DmaRegistry::new(64 * 1024);
        reg.register_device(DmaDevice {
            id: 7,
            dma_mask: u32::MAX as u64,
            boundary: 0,
            max_bytes: 32 * 1024,
            coherency: CacheCoherency::Coherent,
            iommu: IommuMode::Remapped { base: 0x1000_0000, limit: 0x1000_FFFF },
        });
        let m = reg.map(7, 0x2_0000_0000, 5000, DmaDirection::Bidirectional).unwrap();
        assert_eq!(m.iova, 0x1000_0000);
        assert_eq!(m.pages, 2);
        assert_eq!(m.order, 1);
        assert_eq!(reg.sync_for_device(m.id, 7), Ok(CacheCoherency::Coherent));
        assert_eq!(reg.sync_for_cpu(m.id, 7), Ok(CacheCoherency::Coherent));
        assert_eq!(reg.sync_for_cpu(m.id, 99), Err(DmaError::DeviceMismatch));
        assert_eq!(reg.unmap(m.id, 99), Err(DmaError::DeviceMismatch));
        assert!(reg.unmap(m.id, 7).is_ok());
        assert_eq!(reg.global_pinned_bytes(), 0);
    }

    #[test]
    fn memory_pressure_and_device_failure_cleanup() {
        let mut reg = DmaRegistry::new(16 * 1024);
        reg.register_device(dev32(1));
        reg.register_device(dev32(2));
        let a = reg.map(1, 0x1000, 4096, DmaDirection::ToDevice).unwrap();
        let b = reg.map(1, 0x2000, 8192, DmaDirection::FromDevice).unwrap();
        // 12 KiB pinned; another 8 KiB exceeds 16 KiB global budget.
        assert_eq!(reg.map(2, 0x4000, 8192, DmaDirection::ToDevice), Err(DmaError::MemoryPressure));
        // Device 1 fails -> cleanup releases all its pinned mappings.
        let freed = reg.cleanup_device(1);
        assert_eq!(freed.len(), 2);
        assert!(freed.iter().any(|m| m.id == a.id) && freed.iter().any(|m| m.id == b.id));
        assert_eq!(reg.global_pinned_bytes(), 0);
        assert_eq!(reg.device_pinned_bytes(1), Some(0));
        // Device 2 can now allocate.
        assert!(reg.map(2, 0x4000, 8192, DmaDirection::ToDevice).is_ok());
    }

    #[test]
    fn remapped_iova_reclaimed_and_coalesced_on_unmap() {
        let mut reg = DmaRegistry::new(64 * 1024);
        reg.register_device(DmaDevice {
            id: 10,
            dma_mask: u32::MAX as u64,
            boundary: 0,
            max_bytes: 32 * 1024,
            coherency: CacheCoherency::Coherent,
            // Tight 8 KiB IOVA window: 2 pages total.
            iommu: IommuMode::Remapped { base: 0x2000_0000, limit: 0x2000_1FFF },
        });
        let m1 = reg.map(10, 0x1_0000_0000, 4096, DmaDirection::ToDevice).unwrap();
        let m2 = reg.map(10, 0x1_0000_1000, 4096, DmaDirection::ToDevice).unwrap();
        assert_eq!(m1.iova, 0x2000_0000);
        assert_eq!(m2.iova, 0x2000_1000);
        // Window is full.
        assert_eq!(reg.map(10, 0x1_0000_2000, 4096, DmaDirection::ToDevice), Err(DmaError::DmaMaskExceeded));
        // Unmap both -> intervals coalesce and rewind, allowing a contiguous 8 KiB mapping.
        reg.unmap(m1.id, 10).unwrap();
        reg.unmap(m2.id, 10).unwrap();
        let m3 = reg.map(10, 0x1_0000_2000, 8192, DmaDirection::Bidirectional).unwrap();
        assert_eq!(m3.iova, 0x2000_0000);
        assert!(reg.is_mapped_iova(10, 0x2000_0000, 8192));
        assert!(!reg.is_mapped_iova(10, 0x2000_2000, 4096));
    }

    #[test]
    fn iommu_isolation_and_unregister_device_teardown() {
        let mut reg = DmaRegistry::new(64 * 1024);
        reg.register_device(dev32(1));
        reg.register_device(dev32(2));
        let m1 = reg.map(1, 0x1000, 4096, DmaDirection::ToDevice).unwrap();
        assert!(reg.is_mapped_iova(1, m1.iova, 4096));
        assert!(!reg.is_mapped_iova(2, m1.iova, 4096));
        let released = reg.unregister_device(1).unwrap();
        assert_eq!(released.len(), 1);
        assert!(!reg.is_mapped_iova(1, m1.iova, 4096));
        assert_eq!(reg.global_pinned_bytes(), 0);
        assert_eq!(reg.map(1, 0x1000, 4096, DmaDirection::ToDevice), Err(DmaError::UnknownDevice));
        assert_eq!(reg.unregister_device(1), Err(DmaError::UnknownDevice));
    }
}
