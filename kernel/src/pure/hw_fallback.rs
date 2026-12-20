//! Non-blocking hardware fallback layer.
//!
//! Ensures every hardware-dependent OS feature degrades cleanly to a safe,
//! non-blocking fallback mode when physical hardware is absent so boot and
//! runtime operation never stall or fail.

#[cfg(test)]
extern crate alloc;

use alloc::vec::Vec;

/// Hardware-dependent feature categories tracked by the fallback layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HwFeatureKind {
    IntelGpu,
    AmdGpu,
    NvidiaGpu,
    NvidiaCuda,
    Wifi,
    Bluetooth,
    HdaAudio,
    UsbAudio,
    Camera,
    Printer,
    Touchpad,
    Battery,
    Thermal,
    PhysicalDualBoot,
}

impl HwFeatureKind {
    /// Complete ordered list of all tracked hardware features.
    pub const ALL: [HwFeatureKind; 14] = [
        HwFeatureKind::IntelGpu,
        HwFeatureKind::AmdGpu,
        HwFeatureKind::NvidiaGpu,
        HwFeatureKind::NvidiaCuda,
        HwFeatureKind::Wifi,
        HwFeatureKind::Bluetooth,
        HwFeatureKind::HdaAudio,
        HwFeatureKind::UsbAudio,
        HwFeatureKind::Camera,
        HwFeatureKind::Printer,
        HwFeatureKind::Touchpad,
        HwFeatureKind::Battery,
        HwFeatureKind::Thermal,
        HwFeatureKind::PhysicalDualBoot,
    ];

    /// Human-readable feature name for diagnostics.
    pub const fn name(self) -> &'static str {
        match self {
            HwFeatureKind::IntelGpu => "Intel GPU",
            HwFeatureKind::AmdGpu => "AMD GPU",
            HwFeatureKind::NvidiaGpu => "NVIDIA GPU",
            HwFeatureKind::NvidiaCuda => "NVIDIA CUDA",
            HwFeatureKind::Wifi => "Wi-Fi",
            HwFeatureKind::Bluetooth => "Bluetooth",
            HwFeatureKind::HdaAudio => "HDA Audio",
            HwFeatureKind::UsbAudio => "USB Audio",
            HwFeatureKind::Camera => "Camera",
            HwFeatureKind::Printer => "Printer",
            HwFeatureKind::Touchpad => "Touchpad",
            HwFeatureKind::Battery => "Battery",
            HwFeatureKind::Thermal => "Thermal Sensors",
            HwFeatureKind::PhysicalDualBoot => "Physical Dual-Boot",
        }
    }

    /// Safe non-blocking fallback mode used when physical hardware is absent.
    pub const fn fallback_mode(self) -> FallbackMode {
        match self {
            HwFeatureKind::IntelGpu | HwFeatureKind::AmdGpu | HwFeatureKind::NvidiaGpu => {
                FallbackMode::SoftwareRasterizer
            }
            HwFeatureKind::HdaAudio | HwFeatureKind::UsbAudio => FallbackMode::NullAudioSink,
            HwFeatureKind::Wifi | HwFeatureKind::Bluetooth => FallbackMode::OfflineRadio,
            HwFeatureKind::Battery => FallbackMode::AcPowerAssumed,
            HwFeatureKind::NvidiaCuda
            | HwFeatureKind::Camera
            | HwFeatureKind::Printer
            | HwFeatureKind::Touchpad
            | HwFeatureKind::Thermal
            | HwFeatureKind::PhysicalDualBoot => FallbackMode::DisabledGracefully,
        }
    }

    /// Diagnostic explanation for why a fallback mode is active.
    pub const fn fallback_reason(self) -> &'static str {
        match self {
            HwFeatureKind::IntelGpu | HwFeatureKind::AmdGpu | HwFeatureKind::NvidiaGpu => {
                "GPU absent; using software framebuffer rasterizer"
            }
            HwFeatureKind::HdaAudio | HwFeatureKind::UsbAudio => {
                "Audio device absent; routing to null audio sink"
            }
            HwFeatureKind::Wifi | HwFeatureKind::Bluetooth => {
                "Radio absent; staying in offline radio state"
            }
            HwFeatureKind::Battery => "Battery absent; assuming continuous AC power",
            HwFeatureKind::NvidiaCuda => "CUDA GPU absent; compute offload disabled",
            HwFeatureKind::Camera => "Camera absent; capture subsystem disabled",
            HwFeatureKind::Printer => "Printer absent; print spooler idle",
            HwFeatureKind::Touchpad => "Touchpad absent; using keyboard/mouse input",
            HwFeatureKind::Thermal => "Thermal sensor absent; using static safe policy",
            HwFeatureKind::PhysicalDualBoot => "Single-OS environment; dual-boot menu skipped",
        }
    }
}

/// Operational mode for a hardware-dependent feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackMode {
    HardwareActive,
    SoftwareRasterizer,
    NullAudioSink,
    OfflineRadio,
    AcPowerAssumed,
    DisabledGracefully,
}

/// Evaluated operational status of a single hardware feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HwFeatureStatus {
    pub feature: HwFeatureKind,
    pub hardware_present: bool,
    pub mode: FallbackMode,
    pub boot_blocking: bool,
    pub reason: &'static str,
}

/// Registry holding evaluated fallback statuses for all hardware features.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HwFallbackRegistry {
    statuses: Vec<HwFeatureStatus>,
}

impl HwFallbackRegistry {
    /// Evaluate every tracked hardware feature against the detected hardware list.
    pub fn evaluate(present_hw: &[HwFeatureKind]) -> Self {
        let mut statuses = Vec::with_capacity(HwFeatureKind::ALL.len());
        for &feature in &HwFeatureKind::ALL {
            let hardware_present = present_hw.contains(&feature);
            let (mode, reason) = if hardware_present {
                (FallbackMode::HardwareActive, "Physical hardware active")
            } else {
                (feature.fallback_mode(), feature.fallback_reason())
            };
            statuses.push(HwFeatureStatus {
                feature,
                hardware_present,
                mode,
                boot_blocking: false,
                reason,
            });
        }
        Self { statuses }
    }

    /// All evaluated feature statuses.
    pub fn statuses(&self) -> &[HwFeatureStatus] {
        &self.statuses
    }

    /// Look up the evaluated status for a specific feature.
    pub fn status_of(&self, feature: HwFeatureKind) -> Option<HwFeatureStatus> {
        self.statuses.iter().copied().find(|s| s.feature == feature)
    }

    /// Number of features running on physical hardware.
    pub fn active_count(&self) -> usize {
        let mut count: usize = 0;
        for s in &self.statuses {
            if s.mode == FallbackMode::HardwareActive {
                count = count.checked_add(1).unwrap_or(usize::MAX);
            }
        }
        count
    }

    /// Number of features running in a graceful fallback mode.
    pub fn fallback_count(&self) -> usize {
        let mut count: usize = 0;
        for s in &self.statuses {
            if s.mode != FallbackMode::HardwareActive {
                count = count.checked_add(1).unwrap_or(usize::MAX);
            }
        }
        count
    }

    /// Invariant: the OS can always boot and run because no feature blocks boot.
    pub fn os_can_boot_and_run(&self) -> bool {
        self.statuses.len() == HwFeatureKind::ALL.len()
            && self.statuses.iter().all(|s| !s.boot_blocking)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_hardware_boots_and_runs_cleanly() {
        let reg = HwFallbackRegistry::evaluate(&[]);
        assert!(reg.os_can_boot_and_run());
        assert_eq!(reg.active_count(), 0);
        assert_eq!(reg.fallback_count(), HwFeatureKind::ALL.len());
        for status in reg.statuses() {
            assert!(!status.hardware_present);
            assert!(!status.boot_blocking);
            assert_ne!(status.mode, FallbackMode::HardwareActive);
            assert!(!status.reason.is_empty());
        }
    }

    #[test]
    fn every_feature_kind_degrades_gracefully() {
        let reg = HwFallbackRegistry::evaluate(&[]);
        let expected = [
            (HwFeatureKind::IntelGpu, FallbackMode::SoftwareRasterizer),
            (HwFeatureKind::AmdGpu, FallbackMode::SoftwareRasterizer),
            (HwFeatureKind::NvidiaGpu, FallbackMode::SoftwareRasterizer),
            (HwFeatureKind::NvidiaCuda, FallbackMode::DisabledGracefully),
            (HwFeatureKind::Wifi, FallbackMode::OfflineRadio),
            (HwFeatureKind::Bluetooth, FallbackMode::OfflineRadio),
            (HwFeatureKind::HdaAudio, FallbackMode::NullAudioSink),
            (HwFeatureKind::UsbAudio, FallbackMode::NullAudioSink),
            (HwFeatureKind::Camera, FallbackMode::DisabledGracefully),
            (HwFeatureKind::Printer, FallbackMode::DisabledGracefully),
            (HwFeatureKind::Touchpad, FallbackMode::DisabledGracefully),
            (HwFeatureKind::Battery, FallbackMode::AcPowerAssumed),
            (HwFeatureKind::Thermal, FallbackMode::DisabledGracefully),
            (HwFeatureKind::PhysicalDualBoot, FallbackMode::DisabledGracefully),
        ];
        assert_eq!(expected.len(), HwFeatureKind::ALL.len());
        for (kind, mode) in expected {
            let st = reg.status_of(kind).expect("missing feature status");
            assert_eq!(st.mode, mode, "unexpected fallback for {}", kind.name());
            assert!(!st.boot_blocking);
        }
    }

    #[test]
    fn partial_hardware_activates_present_and_falls_back_rest() {
        let present = [
            HwFeatureKind::IntelGpu,
            HwFeatureKind::HdaAudio,
            HwFeatureKind::Wifi,
            HwFeatureKind::Battery,
        ];
        let reg = HwFallbackRegistry::evaluate(&present);
        assert!(reg.os_can_boot_and_run());
        assert_eq!(reg.active_count(), 4);
        assert_eq!(reg.fallback_count(), 10);
        for &kind in &present {
            let st = reg.status_of(kind).unwrap();
            assert!(st.hardware_present);
            assert_eq!(st.mode, FallbackMode::HardwareActive);
            assert!(!st.boot_blocking);
        }
        assert_eq!(
            reg.status_of(HwFeatureKind::NvidiaGpu).unwrap().mode,
            FallbackMode::SoftwareRasterizer
        );
        assert_eq!(
            reg.status_of(HwFeatureKind::Bluetooth).unwrap().mode,
            FallbackMode::OfflineRadio
        );
    }

    #[test]
    fn full_hardware_and_duplicates_handled_cleanly() {
        let full = HwFallbackRegistry::evaluate(&HwFeatureKind::ALL);
        assert!(full.os_can_boot_and_run());
        assert_eq!(full.active_count(), HwFeatureKind::ALL.len());
        assert_eq!(full.fallback_count(), 0);

        let dup = HwFallbackRegistry::evaluate(&[HwFeatureKind::Wifi, HwFeatureKind::Wifi]);
        assert!(dup.os_can_boot_and_run());
        assert_eq!(dup.active_count(), 1);
        assert_eq!(dup.fallback_count(), 13);
    }

    #[test]
    fn hk_18_03_to_07_pnp_staging_io_verify_unplug_rollback_offline_and_suspend_resume() {
        let mut mgr = DeviceSetupManager::new();
        mgr.on_detect("USB\\PORT1\\HID", "USB Mouse");
        mgr.on_detect("PCI\\00:1F.3\\HDA", "HD Audio");

        // Keyboard-accessible panel navigation.
        assert_eq!(mgr.selected_entry().unwrap().instance_id, "USB\\PORT1\\HID");
        mgr.select_next();
        assert_eq!(mgr.selected_entry().unwrap().instance_id, "PCI\\00:1F.3\\HDA");
        mgr.select_prev();
        assert_eq!(mgr.selected_entry().unwrap().instance_id, "USB\\PORT1\\HID");

        // Offline staging queues retry without pretending Ready.
        assert!(!mgr.begin_stage_driver("USB\\PORT1\\HID", "usbhid_v1", false));
        let st = mgr.get("USB\\PORT1\\HID").unwrap();
        assert_eq!(st.stage, DeviceSetupStage::FailedOffline);
        assert!(st.retry_queued && !st.io_verified);

        // Retry offline succeeds -> StagingDriver -> VerifyingIo -> Ready (only after io_ok=true).
        assert!(mgr.retry_offline("USB\\PORT1\\HID", "usbhid_v1"));
        assert!(mgr.begin_verify_io("USB\\PORT1\\HID"));
        assert!(mgr.complete_verify_io("USB\\PORT1\\HID", true));
        assert_eq!(mgr.get("USB\\PORT1\\HID").unwrap().stage, DeviceSetupStage::Ready);
        assert_eq!(mgr.get("USB\\PORT1\\HID").unwrap().active_driver.as_deref(), Some("usbhid_v1"));

        // Upgrade to v2 fails real I/O verification -> rolls back to v1 cleanly.
        assert!(mgr.begin_stage_driver("USB\\PORT1\\HID", "usbhid_v2", true));
        assert!(mgr.begin_verify_io("USB\\PORT1\\HID"));
        assert!(!mgr.complete_verify_io("USB\\PORT1\\HID", false));
        let after_rb = mgr.get("USB\\PORT1\\HID").unwrap();
        assert_eq!(after_rb.stage, DeviceSetupStage::Ready);
        assert_eq!(after_rb.active_driver.as_deref(), Some("usbhid_v1"));

        // Unplug mid-install on Audio device safely transitions to Unplugged.
        assert!(mgr.begin_stage_driver("PCI\\00:1F.3\\HDA", "hda_native", true));
        assert!(mgr.on_unplug("PCI\\00:1F.3\\HDA"));
        assert_eq!(mgr.get("PCI\\00:1F.3\\HDA").unwrap().stage, DeviceSetupStage::Unplugged);
        assert!(!mgr.begin_verify_io("PCI\\00:1F.3\\HDA"));

        // Suspend quiesces in reverse order; resume wakes in forward order.
        let quiesced = mgr.suspend_all();
        assert_eq!(quiesced, alloc::vec!["USB\\PORT1\\HID"]);
        assert_eq!(mgr.get("USB\\PORT1\\HID").unwrap().power, PowerQuiesceState::Quiesced);
        let resumed = mgr.resume_all();
        assert_eq!(resumed, alloc::vec!["USB\\PORT1\\HID"]);
        assert_eq!(mgr.get("USB\\PORT1\\HID").unwrap().power, PowerQuiesceState::Active);
    }
}

// ============================================================================
// HK-18-03..07: PnP Hotplug, Driver Staging/Rollback, Suspend/Resume & Setup Panel
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceSetupStage {
    Detected,
    StagingDriver,
    VerifyingIo,
    Ready,
    RollingBack,
    FailedOffline,
    Unplugged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerQuiesceState {
    Active,
    Quiesced,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceSetupEntry {
    pub instance_id: alloc::string::String,
    pub label: alloc::string::String,
    pub stage: DeviceSetupStage,
    pub power: PowerQuiesceState,
    pub active_driver: Option<alloc::string::String>,
    pub previous_driver: Option<alloc::string::String>,
    pub staged_driver: Option<alloc::string::String>,
    pub io_verified: bool,
    pub retry_queued: bool,
    pub focus_order: u16,
    pub last_error: Option<alloc::string::String>,
}

/// Manages PnP device setup, real I/O verification, unplug-mid-install recovery,
/// offline retry queue, suspend/resume quiesce ordering, and keyboard-accessible setup panel (`HK-18-03..07`).
#[derive(Debug, Default, Clone)]
pub struct DeviceSetupManager {
    entries: alloc::vec::Vec<DeviceSetupEntry>,
    selected: usize,
}

impl DeviceSetupManager {
    pub fn new() -> Self { Self::default() }

    pub fn on_detect(&mut self, instance_id: &str, label: &str) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.instance_id == instance_id) {
            if e.stage == DeviceSetupStage::Unplugged {
                e.stage = DeviceSetupStage::Detected;
                e.power = PowerQuiesceState::Active;
            }
            return;
        }
        let order = self.entries.len() as u16;
        self.entries.push(DeviceSetupEntry {
            instance_id: alloc::string::String::from(instance_id),
            label: alloc::string::String::from(label),
            stage: DeviceSetupStage::Detected,
            power: PowerQuiesceState::Active,
            active_driver: None,
            previous_driver: None,
            staged_driver: None,
            io_verified: false,
            retry_queued: false,
            focus_order: order,
            last_error: None,
        });
    }

    pub fn set_candidate(&mut self, id:&str, label:&str) {
        if let Some(e)=self.entries.iter_mut().find(|e|e.instance_id==id && e.stage==DeviceSetupStage::Detected){
            e.label=alloc::string::String::from(label);
        }
    }

    pub fn get(&self, instance_id: &str) -> Option<&DeviceSetupEntry> {
        self.entries.iter().find(|e| e.instance_id == instance_id)
    }

    pub fn begin_stage_driver(&mut self, instance_id: &str, driver: &str, package_available: bool) -> bool {
        let Some(e) = self.entries.iter_mut().find(|e| e.instance_id == instance_id) else { return false };
        if e.stage == DeviceSetupStage::Unplugged { return false; }
        if !package_available {
            e.stage = DeviceSetupStage::FailedOffline;
            e.retry_queued = true;
            e.last_error = Some(alloc::string::String::from("Driver package unavailable offline; queued for retry"));
            return false;
        }
        e.staged_driver = Some(alloc::string::String::from(driver));
        e.stage = DeviceSetupStage::StagingDriver;
        e.retry_queued = false;
        e.last_error = None;
        true
    }

    pub fn retry_offline(&mut self, instance_id: &str, driver: &str) -> bool {
        let queued = self.get(instance_id).is_some_and(|e| e.stage == DeviceSetupStage::FailedOffline && e.retry_queued);
        if !queued { return false; }
        self.begin_stage_driver(instance_id, driver, true)
    }

    pub fn begin_verify_io(&mut self, instance_id: &str) -> bool {
        let Some(e) = self.entries.iter_mut().find(|e| e.instance_id == instance_id) else { return false };
        if e.stage != DeviceSetupStage::StagingDriver { return false; }
        e.stage = DeviceSetupStage::VerifyingIo;
        true
    }

    /// Transition to `Ready` ONLY when real I/O verification succeeds; otherwise roll back to prior driver.
    pub fn complete_verify_io(&mut self, instance_id: &str, io_ok: bool) -> bool {
        let Some(e) = self.entries.iter_mut().find(|e| e.instance_id == instance_id) else { return false };
        if e.stage != DeviceSetupStage::VerifyingIo { return false; }
        if io_ok {
            if let Some(staged) = e.staged_driver.take() {
                if e.active_driver.as_deref() != Some(staged.as_str()) {
                    e.previous_driver = e.active_driver.take();
                    e.active_driver = Some(staged);
                }
            }
            e.io_verified = true;
            e.stage = DeviceSetupStage::Ready;
            e.last_error = None;
            true
        } else {
            e.stage = DeviceSetupStage::RollingBack;
            e.staged_driver = None;
            e.last_error = Some(alloc::string::String::from("I/O verification failed; rolled back"));
            if e.active_driver.is_some() {
                e.stage = DeviceSetupStage::Ready;
            } else if let Some(prev) = e.previous_driver.take() {
                e.active_driver = Some(prev);
                e.io_verified = true;
                e.stage = DeviceSetupStage::Ready;
            } else {
                e.io_verified = false;
                e.stage = DeviceSetupStage::FailedOffline;
            }
            false
        }
    }

    pub fn on_unplug(&mut self, instance_id: &str) -> bool {
        let Some(e) = self.entries.iter_mut().find(|e| e.instance_id == instance_id) else { return false };
        e.active_driver = None;
        e.previous_driver = None;
        e.retry_queued = false;
        e.last_error = None;
        e.stage = DeviceSetupStage::Unplugged;
        e.staged_driver = None;
        e.io_verified = false;
        true
    }

    /// Quiesce ready devices in reverse dependency order for suspend.
    pub fn suspend_all(&mut self) -> alloc::vec::Vec<alloc::string::String> {
        let mut order = alloc::vec::Vec::new();
        for e in self.entries.iter_mut().rev() {
            if e.stage == DeviceSetupStage::Ready && e.power == PowerQuiesceState::Active {
                e.power = PowerQuiesceState::Quiesced;
                order.push(e.instance_id.clone());
            }
        }
        order
    }

    /// Wake quiesced devices in forward dependency order on resume.
    pub fn resume_all(&mut self) -> alloc::vec::Vec<alloc::string::String> {
        let mut order = alloc::vec::Vec::new();
        for e in &mut self.entries {
            if e.stage == DeviceSetupStage::Ready && e.power == PowerQuiesceState::Quiesced {
                e.power = PowerQuiesceState::Active;
                order.push(e.instance_id.clone());
            }
        }
        order
    }

    pub fn select_next(&mut self) {
        if self.selected + 1 < self.entries.len() { self.selected += 1; }
    }

    pub fn select_prev(&mut self) {
        self.selected = self.selected.saturating_sub(1);
    }

    pub fn selected_entry(&self) -> Option<&DeviceSetupEntry> {
        self.entries.get(self.selected)
    }

    pub fn panel_rows(&self) -> &[DeviceSetupEntry] { &self.entries }
}
