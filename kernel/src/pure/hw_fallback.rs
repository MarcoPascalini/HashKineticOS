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
}
