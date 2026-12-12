// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Linux kernel driver KPI subset (ST-DRV-02): PCI ID matching, coherent DMA regions,
//! IRQ handlers, workqueues, and deterministic bind/unbind/teardown registry.
use alloc::{collections::BTreeMap, string::String, vec::Vec};

pub const PCI_ANY_ID: u16 = 0xFFFF;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PciDeviceId {
    pub vendor: u16,
    pub device: u16,
    pub subvendor: u16,
    pub subdevice: u16,
    pub class: u32,
    pub class_mask: u32,
}

impl PciDeviceId {
    pub const fn new(vendor: u16, device: u16) -> Self {
        Self {
            vendor,
            device,
            subvendor: PCI_ANY_ID,
            subdevice: PCI_ANY_ID,
            class: 0,
            class_mask: 0,
        }
    }

    pub const fn matches(
        &self,
        vendor: u16,
        device: u16,
        subvendor: u16,
        subdevice: u16,
        class: u32,
    ) -> bool {
        (self.vendor == PCI_ANY_ID || self.vendor == vendor)
            && (self.device == PCI_ANY_ID || self.device == device)
            && (self.subvendor == PCI_ANY_ID || self.subvendor == subvendor)
            && (self.subdevice == PCI_ANY_ID || self.subdevice == subdevice)
            && ((class & self.class_mask) == (self.class & self.class_mask))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PciDriver {
    pub name: String,
    pub id_table: Vec<PciDeviceId>,
    pub active_devices: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DmaCoherentRegion {
    pub id: u32,
    pub dev_id: u32,
    pub cpu_addr: u64,
    pub dma_addr: u64,
    pub size: u64,
}

impl DmaCoherentRegion {
    pub const fn is_valid(&self) -> bool {
        self.size > 0
            && self.cpu_addr.checked_add(self.size).is_some()
            && self.dma_addr.checked_add(self.size).is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IrqHandler {
    pub irq: u32,
    pub dev_id: u32,
    pub name: String,
    pub shared: bool,
    pub handled_count: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkItem {
    pub id: u64,
    pub dev_id: u32,
    pub tag: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkQueue {
    pub name: String,
    pub max_pending: usize,
    pending: Vec<WorkItem>,
    pub completed_count: u64,
    next_id: u64,
}

impl WorkQueue {
    pub fn new(name: &str, max_pending: usize) -> Self {
        Self {
            name: String::from(name),
            max_pending: max_pending.max(1),
            pending: Vec::new(),
            completed_count: 0,
            next_id: 1,
        }
    }

    pub fn enqueue(&mut self, dev_id: u32, tag: &str) -> Result<u64, KpiError> {
        if self.pending.len() >= self.max_pending {
            return Err(KpiError::WorkQueueFull);
        }
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1).ok_or(KpiError::WorkQueueFull)?;
        self.pending.push(WorkItem { id, dev_id, tag: String::from(tag) });
        Ok(id)
    }

    pub fn run_next(&mut self) -> Option<WorkItem> {
        if self.pending.is_empty() {
            return None;
        }
        let item = self.pending.remove(0);
        self.completed_count = self.completed_count.saturating_add(1);
        Some(item)
    }

    pub fn flush_device(&mut self, dev_id: u32) -> usize {
        let before = self.pending.len();
        self.pending.retain(|w| w.dev_id != dev_id);
        before.saturating_sub(self.pending.len())
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KpiError {
    DuplicateDriver,
    DriverNotFound,
    DriverBusy,
    DeviceAlreadyBound,
    DeviceNotBound,
    NoMatchingDriver,
    InvalidDmaRegion,
    DmaLimitExceeded,
    DmaNotFound,
    IrqConflict,
    IrqNotFound,
    WorkQueueNotFound,
    WorkQueueFull,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TeardownSummary {
    pub freed_dma_regions: usize,
    pub freed_irqs: usize,
    pub flushed_work_items: usize,
}

/// Registry for Linux-KPI-style PCI drivers, coherent DMA allocations, IRQs, and workqueues.
pub struct KpiRegistry {
    drivers: BTreeMap<String, PciDriver>,
    bindings: BTreeMap<u32, String>,
    dma_regions: BTreeMap<u32, DmaCoherentRegion>,
    dma_total_bytes: u64,
    dma_limit_bytes: u64,
    next_dma_id: u32,
    irqs: Vec<IrqHandler>,
    workqueues: BTreeMap<String, WorkQueue>,
}

impl KpiRegistry {
    pub const fn new(dma_limit_bytes: u64) -> Self {
        Self {
            drivers: BTreeMap::new(),
            bindings: BTreeMap::new(),
            dma_regions: BTreeMap::new(),
            dma_total_bytes: 0,
            dma_limit_bytes,
            next_dma_id: 1,
            irqs: Vec::new(),
            workqueues: BTreeMap::new(),
        }
    }

    pub fn register_driver(&mut self, name: &str, id_table: &[PciDeviceId]) -> Result<(), KpiError> {
        if name.is_empty() || self.drivers.contains_key(name) {
            return Err(KpiError::DuplicateDriver);
        }
        self.drivers.insert(
            String::from(name),
            PciDriver {
                name: String::from(name),
                id_table: id_table.to_vec(),
                active_devices: Vec::new(),
            },
        );
        Ok(())
    }

    pub fn unregister_driver(&mut self, name: &str) -> Result<(), KpiError> {
        let drv = self.drivers.get(name).ok_or(KpiError::DriverNotFound)?;
        if !drv.active_devices.is_empty() {
            return Err(KpiError::DriverBusy);
        }
        self.drivers.remove(name);
        Ok(())
    }

    pub fn bind_device(
        &mut self,
        dev_id: u32,
        vendor: u16,
        device: u16,
        subvendor: u16,
        subdevice: u16,
        class: u32,
    ) -> Result<String, KpiError> {
        if self.bindings.contains_key(&dev_id) {
            return Err(KpiError::DeviceAlreadyBound);
        }
        let matched = self
            .drivers
            .values()
            .find(|d| d.id_table.iter().any(|id| id.matches(vendor, device, subvendor, subdevice, class)))
            .map(|d| d.name.clone())
            .ok_or(KpiError::NoMatchingDriver)?;
        if let Some(drv) = self.drivers.get_mut(&matched) {
            drv.active_devices.push(dev_id);
        }
        self.bindings.insert(dev_id, matched.clone());
        Ok(matched)
    }

    pub fn dma_alloc_coherent(
        &mut self,
        dev_id: u32,
        cpu_addr: u64,
        dma_addr: u64,
        size: u64,
    ) -> Result<DmaCoherentRegion, KpiError> {
        if !self.bindings.contains_key(&dev_id) {
            return Err(KpiError::DeviceNotBound);
        }
        let region = DmaCoherentRegion { id: self.next_dma_id, dev_id, cpu_addr, dma_addr, size };
        if !region.is_valid() {
            return Err(KpiError::InvalidDmaRegion);
        }
        let new_total = self.dma_total_bytes.checked_add(size).ok_or(KpiError::DmaLimitExceeded)?;
        if new_total > self.dma_limit_bytes {
            return Err(KpiError::DmaLimitExceeded);
        }
        self.next_dma_id = self.next_dma_id.checked_add(1).ok_or(KpiError::DmaLimitExceeded)?;
        self.dma_total_bytes = new_total;
        self.dma_regions.insert(region.id, region);
        Ok(region)
    }

    pub fn dma_free_coherent(&mut self, region_id: u32) -> Result<DmaCoherentRegion, KpiError> {
        let reg = self.dma_regions.remove(&region_id).ok_or(KpiError::DmaNotFound)?;
        self.dma_total_bytes = self.dma_total_bytes.saturating_sub(reg.size);
        Ok(reg)
    }

    pub fn request_irq(&mut self, irq: u32, dev_id: u32, name: &str, shared: bool) -> Result<(), KpiError> {
        if !self.bindings.contains_key(&dev_id) {
            return Err(KpiError::DeviceNotBound);
        }
        for existing in &self.irqs {
            if existing.irq == irq {
                if !existing.shared || !shared || existing.dev_id == dev_id {
                    return Err(KpiError::IrqConflict);
                }
            }
        }
        self.irqs.push(IrqHandler {
            irq,
            dev_id,
            name: String::from(name),
            shared,
            handled_count: 0,
        });
        Ok(())
    }

    pub fn free_irq(&mut self, irq: u32, dev_id: u32) -> Result<(), KpiError> {
        let pos = self
            .irqs
            .iter()
            .position(|h| h.irq == irq && h.dev_id == dev_id)
            .ok_or(KpiError::IrqNotFound)?;
        self.irqs.remove(pos);
        Ok(())
    }

    pub fn dispatch_irq(&mut self, irq: u32) -> usize {
        let mut count = 0usize;
        for h in &mut self.irqs {
            if h.irq == irq {
                h.handled_count = h.handled_count.saturating_add(1);
                count = count.saturating_add(1);
            }
        }
        count
    }

    pub fn create_workqueue(&mut self, name: &str, max_pending: usize) {
        self.workqueues.entry(String::from(name)).or_insert_with(|| WorkQueue::new(name, max_pending));
    }

    pub fn queue_work(&mut self, wq_name: &str, dev_id: u32, tag: &str) -> Result<u64, KpiError> {
        if !self.bindings.contains_key(&dev_id) {
            return Err(KpiError::DeviceNotBound);
        }
        let wq = self.workqueues.get_mut(wq_name).ok_or(KpiError::WorkQueueNotFound)?;
        wq.enqueue(dev_id, tag)
    }

    pub fn run_workqueue_next(&mut self, wq_name: &str) -> Result<Option<WorkItem>, KpiError> {
        let wq = self.workqueues.get_mut(wq_name).ok_or(KpiError::WorkQueueNotFound)?;
        Ok(wq.run_next())
    }

    /// Unbind a device and deterministically release all its DMA, IRQ, and workqueue resources.
    pub fn unbind_device(&mut self, dev_id: u32) -> Result<TeardownSummary, KpiError> {
        let drv_name = self.bindings.remove(&dev_id).ok_or(KpiError::DeviceNotBound)?;
        if let Some(drv) = self.drivers.get_mut(&drv_name) {
            drv.active_devices.retain(|&d| d != dev_id);
        }
        let dma_ids: Vec<u32> = self
            .dma_regions
            .values()
            .filter(|r| r.dev_id == dev_id)
            .map(|r| r.id)
            .collect();
        for id in &dma_ids {
            let _ = self.dma_free_coherent(*id);
        }
        let irq_before = self.irqs.len();
        self.irqs.retain(|h| h.dev_id != dev_id);
        let freed_irqs = irq_before.saturating_sub(self.irqs.len());
        let mut flushed_work_items = 0usize;
        for wq in self.workqueues.values_mut() {
            flushed_work_items = flushed_work_items.saturating_add(wq.flush_device(dev_id));
        }
        Ok(TeardownSummary {
            freed_dma_regions: dma_ids.len(),
            freed_irqs,
            flushed_work_items,
        })
    }

    pub fn dma_total_bytes(&self) -> u64 {
        self.dma_total_bytes
    }

    pub fn bound_driver(&self, dev_id: u32) -> Option<&str> {
        self.bindings.get(&dev_id).map(|s| s.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kpi_bind_dma_irq_workqueue_and_teardown() {
        let mut reg = KpiRegistry::new(0x1_0000);
        let ids = [PciDeviceId::new(0x8086, 0x100e)];
        reg.register_driver("e1000", &ids).unwrap();
        assert_eq!(reg.register_driver("e1000", &ids), Err(KpiError::DuplicateDriver));

        assert_eq!(reg.bind_device(1, 0x1af4, 0x1000, 0, 0, 0), Err(KpiError::NoMatchingDriver));
        assert_eq!(reg.bind_device(1, 0x8086, 0x100e, 0, 0, 0x020000).unwrap(), "e1000");
        assert_eq!(reg.unregister_driver("e1000"), Err(KpiError::DriverBusy));

        // DMA coherent allocation + limit check.
        let r1 = reg.dma_alloc_coherent(1, 0xffff_8000_0000, 0x2000_0000, 0x8000).unwrap();
        assert_eq!(reg.dma_total_bytes(), 0x8000);
        assert_eq!(
            reg.dma_alloc_coherent(1, 0xffff_8000_8000, 0x2000_8000, 0x9000),
            Err(KpiError::DmaLimitExceeded)
        );
        assert_eq!(reg.dma_alloc_coherent(1, u64::MAX - 4, 0x1000, 16), Err(KpiError::InvalidDmaRegion));

        // IRQ exclusive vs shared + dispatch.
        reg.request_irq(11, 1, "e1000_rx", false).unwrap();
        assert_eq!(reg.request_irq(11, 1, "e1000_tx", false), Err(KpiError::IrqConflict));
        assert_eq!(reg.dispatch_irq(11), 1);

        // Workqueue enqueue and run.
        reg.create_workqueue("net_wq", 2);
        let w1 = reg.queue_work("net_wq", 1, "link_up").unwrap();
        let _w2 = reg.queue_work("net_wq", 1, "rx_poll").unwrap();
        assert_eq!(reg.queue_work("net_wq", 1, "overflow"), Err(KpiError::WorkQueueFull));
        let ran = reg.run_workqueue_next("net_wq").unwrap().unwrap();
        assert_eq!(ran.id, w1);

        // Teardown releases remaining DMA, IRQ, and pending work items.
        let summary = reg.unbind_device(1).unwrap();
        assert_eq!(summary, TeardownSummary { freed_dma_regions: 1, freed_irqs: 1, flushed_work_items: 1 });
        assert_eq!(reg.dma_total_bytes(), 0);
        assert_eq!(reg.dma_free_coherent(r1.id), Err(KpiError::DmaNotFound));
        reg.unregister_driver("e1000").unwrap();
    }
}
