// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! NT/WDM/KMDF driver contracts (ST-DRV-03): DriverObject, DeviceObject, IRP dispatch,
//! IoStatusBlock, WdfDeviceConfig, and deterministic device/driver teardown.
use alloc::{collections::BTreeMap, string::String, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NtStatus {
    Success,
    InvalidDeviceRequest,
    InsufficientResources,
    NoSuchDevice,
    DeviceBusy,
    BufferTooSmall,
    Pending,
    Cancelled,
    AccessDenied,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IrpMajor {
    Create,
    Close,
    Read,
    Write,
    DeviceControl,
    Pnp,
    Power,
    Cleanup,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IoStatusBlock {
    pub status: NtStatus,
    pub information: usize,
}

impl IoStatusBlock {
    pub const fn success(information: usize) -> Self {
        Self { status: NtStatus::Success, information }
    }

    pub const fn error(status: NtStatus) -> Self {
        Self { status, information: 0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Irp {
    pub id: u64,
    pub major: IrpMajor,
    pub minor: u8,
    pub device_id: u32,
    pub ioctl_code: u32,
    pub input_len: usize,
    pub output_cap: usize,
    pub io_status: IoStatusBlock,
    pub completed: bool,
}

impl Irp {
    pub const fn new(id: u64, major: IrpMajor, device_id: u32) -> Self {
        Self {
            id,
            major,
            minor: 0,
            device_id,
            ioctl_code: 0,
            input_len: 0,
            output_cap: 0,
            io_status: IoStatusBlock { status: NtStatus::Pending, information: 0 },
            completed: false,
        }
    }

    pub fn complete(&mut self, status: NtStatus, information: usize) {
        self.io_status = IoStatusBlock { status, information };
        self.completed = true;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WdfDeviceConfig {
    pub name: String,
    pub exclusive: bool,
    pub buffered_io: bool,
    pub max_concurrent_irps: usize,
    pub power_policy_owner: bool,
}

impl WdfDeviceConfig {
    pub fn is_valid(&self) -> bool {
        !self.name.is_empty() && self.max_concurrent_irps > 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceObject {
    pub id: u32,
    pub driver_name: String,
    pub config: WdfDeviceConfig,
    pub attached_lower: Option<u32>,
    pub open_handles: u32,
    pub inflight_irps: usize,
    pub removing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriverObject {
    pub name: String,
    pub supported_majors: Vec<IrpMajor>,
    pub devices: Vec<u32>,
    pub unloaded: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WdmError {
    DuplicateDriver,
    DriverNotFound,
    DriverBusy,
    DriverUnloaded,
    DuplicateDevice,
    DeviceNotFound,
    DeviceRemoving,
    DeviceBusy,
    UnsupportedIrp,
    TooManyIrps,
    ExclusiveDeviceBusy,
    InvalidConfig,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WdmTeardownSummary {
    pub devices_removed: usize,
    pub handles_closed: u32,
    pub irps_cancelled: usize,
}

/// Registry and IRP dispatcher for WDM/KMDF driver and device objects.
#[derive(Default)]
pub struct WdmRegistry {
    drivers: BTreeMap<String, DriverObject>,
    devices: BTreeMap<u32, DeviceObject>,
    next_irp_id: u64,
}

impl WdmRegistry {
    pub const fn new() -> Self {
        Self {
            drivers: BTreeMap::new(),
            devices: BTreeMap::new(),
            next_irp_id: 1,
        }
    }

    pub fn register_driver(&mut self, name: &str, supported_majors: &[IrpMajor]) -> Result<(), WdmError> {
        if name.is_empty() || self.drivers.contains_key(name) {
            return Err(WdmError::DuplicateDriver);
        }
        self.drivers.insert(
            String::from(name),
            DriverObject {
                name: String::from(name),
                supported_majors: supported_majors.to_vec(),
                devices: Vec::new(),
                unloaded: false,
            },
        );
        Ok(())
    }

    pub fn create_device(
        &mut self,
        driver_name: &str,
        device_id: u32,
        config: WdfDeviceConfig,
        attached_lower: Option<u32>,
    ) -> Result<(), WdmError> {
        if !config.is_valid() {
            return Err(WdmError::InvalidConfig);
        }
        if self.devices.contains_key(&device_id) {
            return Err(WdmError::DuplicateDevice);
        }
        if let Some(lower_id) = attached_lower {
            if !self.devices.contains_key(&lower_id) {
                return Err(WdmError::DeviceNotFound);
            }
        }
        let drv = self.drivers.get_mut(driver_name).ok_or(WdmError::DriverNotFound)?;
        if drv.unloaded {
            return Err(WdmError::DriverUnloaded);
        }
        drv.devices.push(device_id);
        self.devices.insert(
            device_id,
            DeviceObject {
                id: device_id,
                driver_name: String::from(driver_name),
                config,
                attached_lower,
                open_handles: 0,
                inflight_irps: 0,
                removing: false,
            },
        );
        Ok(())
    }

    pub fn allocate_irp(&mut self, major: IrpMajor, device_id: u32) -> Result<Irp, WdmError> {
        let id = self.next_irp_id;
        self.next_irp_id = self.next_irp_id.checked_add(1).ok_or(WdmError::TooManyIrps)?;
        Ok(Irp::new(id, major, device_id))
    }

    /// Validate and dispatch an IRP to its target `DeviceObject`, completing `irp.io_status`.
    pub fn dispatch_irp(&mut self, irp: &mut Irp) -> Result<IoStatusBlock, WdmError> {
        let driver_name = {
            let dev = self.devices.get(&irp.device_id).ok_or(WdmError::DeviceNotFound)?;
            if dev.removing {
                irp.complete(NtStatus::NoSuchDevice, 0);
                return Err(WdmError::DeviceRemoving);
            }
            if dev.inflight_irps >= dev.config.max_concurrent_irps {
                irp.complete(NtStatus::DeviceBusy, 0);
                return Err(WdmError::TooManyIrps);
            }
            dev.driver_name.clone()
        };

        let supported = {
            let drv = self.drivers.get(&driver_name).ok_or(WdmError::DriverNotFound)?;
            if drv.unloaded {
                irp.complete(NtStatus::NoSuchDevice, 0);
                return Err(WdmError::DriverUnloaded);
            }
            drv.supported_majors.contains(&irp.major)
        };
        if !supported {
            irp.complete(NtStatus::InvalidDeviceRequest, 0);
            return Err(WdmError::UnsupportedIrp);
        }

        let dev = self.devices.get_mut(&irp.device_id).ok_or(WdmError::DeviceNotFound)?;
        dev.inflight_irps = dev.inflight_irps.checked_add(1).ok_or(WdmError::TooManyIrps)?;

        let result = match irp.major {
            IrpMajor::Create => {
                if dev.config.exclusive && dev.open_handles > 0 {
                    irp.complete(NtStatus::AccessDenied, 0);
                    Err(WdmError::ExclusiveDeviceBusy)
                } else {
                    dev.open_handles = dev.open_handles.saturating_add(1);
                    irp.complete(NtStatus::Success, 0);
                    Ok(irp.io_status)
                }
            }
            IrpMajor::Close | IrpMajor::Cleanup => {
                dev.open_handles = dev.open_handles.saturating_sub(1);
                irp.complete(NtStatus::Success, 0);
                Ok(irp.io_status)
            }
            IrpMajor::Read => {
                irp.complete(NtStatus::Success, irp.output_cap);
                Ok(irp.io_status)
            }
            IrpMajor::Write => {
                irp.complete(NtStatus::Success, irp.input_len);
                Ok(irp.io_status)
            }
            IrpMajor::DeviceControl | IrpMajor::Pnp | IrpMajor::Power => {
                irp.complete(NtStatus::Success, irp.input_len.min(irp.output_cap));
                Ok(irp.io_status)
            }
        };

        dev.inflight_irps = dev.inflight_irps.saturating_sub(1);
        result
    }

    pub fn teardown_device(&mut self, device_id: u32) -> Result<WdmTeardownSummary, WdmError> {
        let mut dev = self.devices.remove(&device_id).ok_or(WdmError::DeviceNotFound)?;
        dev.removing = true;
        if let Some(drv) = self.drivers.get_mut(&dev.driver_name) {
            drv.devices.retain(|&id| id != device_id);
        }
        Ok(WdmTeardownSummary {
            devices_removed: 1,
            handles_closed: dev.open_handles,
            irps_cancelled: dev.inflight_irps,
        })
    }

    pub fn teardown_driver(&mut self, driver_name: &str) -> Result<WdmTeardownSummary, WdmError> {
        let dev_ids = {
            let drv = self.drivers.get(driver_name).ok_or(WdmError::DriverNotFound)?;
            drv.devices.clone()
        };
        let mut total = WdmTeardownSummary { devices_removed: 0, handles_closed: 0, irps_cancelled: 0 };
        for id in dev_ids {
            let s = self.teardown_device(id)?;
            total.devices_removed = total.devices_removed.saturating_add(s.devices_removed);
            total.handles_closed = total.handles_closed.saturating_add(s.handles_closed);
            total.irps_cancelled = total.irps_cancelled.saturating_add(s.irps_cancelled);
        }
        if let Some(drv) = self.drivers.get_mut(driver_name) {
            drv.unloaded = true;
        }
        Ok(total)
    }

    pub fn get_device(&self, device_id: u32) -> Option<&DeviceObject> {
        self.devices.get(&device_id)
    }

    pub fn get_driver(&self, name: &str) -> Option<&DriverObject> {
        self.drivers.get(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wdm_driver_device_irp_dispatch_and_teardown() {
        let mut reg = WdmRegistry::new();
        reg.register_driver(
            "wdm_hda",
            &[IrpMajor::Create, IrpMajor::Close, IrpMajor::Read, IrpMajor::DeviceControl],
        )
        .unwrap();

        let cfg = WdfDeviceConfig {
            name: String::from("\\Device\\HdaAudio0"),
            exclusive: true,
            buffered_io: true,
            max_concurrent_irps: 4,
            power_policy_owner: true,
        };
        reg.create_device("wdm_hda", 10, cfg, None).unwrap();

        // Exclusive Create succeeds once, rejects second concurrent open.
        let mut open1 = reg.allocate_irp(IrpMajor::Create, 10).unwrap();
        assert_eq!(reg.dispatch_irp(&mut open1).unwrap(), IoStatusBlock::success(0));
        assert!(open1.completed);

        let mut open2 = reg.allocate_irp(IrpMajor::Create, 10).unwrap();
        assert_eq!(reg.dispatch_irp(&mut open2), Err(WdmError::ExclusiveDeviceBusy));
        assert_eq!(open2.io_status.status, NtStatus::AccessDenied);

        // Supported Read & DeviceControl succeed; unsupported Write is rejected.
        let mut read_irp = reg.allocate_irp(IrpMajor::Read, 10).unwrap();
        read_irp.output_cap = 512;
        assert_eq!(reg.dispatch_irp(&mut read_irp).unwrap(), IoStatusBlock::success(512));

        let mut write_irp = reg.allocate_irp(IrpMajor::Write, 10).unwrap();
        assert_eq!(reg.dispatch_irp(&mut write_irp), Err(WdmError::UnsupportedIrp));
        assert_eq!(write_irp.io_status.status, NtStatus::InvalidDeviceRequest);

        // Driver teardown removes devices and closes remaining handles.
        let summary = reg.teardown_driver("wdm_hda").unwrap();
        assert_eq!(summary, WdmTeardownSummary { devices_removed: 1, handles_closed: 1, irps_cancelled: 0 });
        assert!(reg.get_device(10).is_none());
        assert!(reg.get_driver("wdm_hda").unwrap().unloaded);
    }
}
