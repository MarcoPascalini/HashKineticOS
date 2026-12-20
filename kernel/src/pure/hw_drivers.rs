// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Built-in open-source Linux-compatible hardware & peripheral driver models.
//!
//! Pure `#![no_std]` + `alloc` logic with zero `unsafe`, checked integer
//! arithmetic, and non-blocking graceful fallback when hardware is absent.
extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

// ============================================================================
// PCI & USB Identification Constants
// ============================================================================

pub const PCI_CLASS_NETWORK: u8 = 0x02;
pub const PCI_SUBCLASS_ETHERNET: u8 = 0x00;
pub const PCI_SUBCLASS_WIFI: u8 = 0x80;
pub const PCI_CLASS_DISPLAY: u8 = 0x03;

pub const VENDOR_NVIDIA: u16 = 0x10DE;
pub const VENDOR_INTEL: u16 = 0x8086;
pub const VENDOR_AMD: u16 = 0x1002;
pub const VENDOR_VIRTIO: u16 = 0x1AF4;
pub const VENDOR_VMWARE: u16 = 0x15AD;
pub const VENDOR_REALTEK: u16 = 0x10EC;
pub const VENDOR_QUALCOMM_ATHEROS: u16 = 0x168C;
pub const VENDOR_QUALCOMM: u16 = 0x17CB;

pub const USB_CLASS_AUDIO: u8 = 0x01;
pub const USB_CLASS_HID: u8 = 0x03;
pub const USB_CLASS_PRINTER: u8 = 0x07;
pub const USB_CLASS_VIDEO: u8 = 0x0E;
pub const USB_CLASS_WIRELESS: u8 = 0xE0;

// ============================================================================
// Driver Identifiers & Matching Inputs
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DriverCategory {
    Gpu,
    Wifi,
    Bluetooth,
    Ethernet,
    UsbPrinter,
    UsbCamera,
    UsbAudio,
    UsbHidInput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BuiltinDriverId {
    NvidiaNouveauGsp,
    IntelI915Xe,
    AmdGpu,
    VirtioGpu,
    VmwareVmsvga,
    IntelIwlwifi,
    RealtekRtw88Rtw89,
    QualcommAth10kAth11k,
    UsbBtHci,
    RealtekR8168R8169,
    UsbPrinter,
    UsbUvcCamera,
    UsbAudio,
    UsbHidInput,
}

impl BuiltinDriverId {
    pub const ALL: [BuiltinDriverId; 14] = [
        Self::NvidiaNouveauGsp,
        Self::IntelI915Xe,
        Self::AmdGpu,
        Self::VirtioGpu,
        Self::VmwareVmsvga,
        Self::IntelIwlwifi,
        Self::RealtekRtw88Rtw89,
        Self::QualcommAth10kAth11k,
        Self::UsbBtHci,
        Self::RealtekR8168R8169,
        Self::UsbPrinter,
        Self::UsbUvcCamera,
        Self::UsbAudio,
        Self::UsbHidInput,
    ];

    pub const fn linux_module_name(self) -> &'static str {
        match self {
            Self::NvidiaNouveauGsp => "nouveau",
            Self::IntelI915Xe => "i915/xe",
            Self::AmdGpu => "amdgpu",
            Self::VirtioGpu => "virtio-gpu",
            Self::VmwareVmsvga => "vmwgfx",
            Self::IntelIwlwifi => "iwlwifi",
            Self::RealtekRtw88Rtw89 => "rtw88/rtw89",
            Self::QualcommAth10kAth11k => "ath10k/ath11k",
            Self::UsbBtHci => "btusb",
            Self::RealtekR8168R8169 => "r8169/r8168",
            Self::UsbPrinter => "usblp",
            Self::UsbUvcCamera => "uvcvideo",
            Self::UsbAudio => "snd-usb-audio",
            Self::UsbHidInput => "usbhid",
        }
    }

    pub const fn category(self) -> DriverCategory {
        match self {
            Self::NvidiaNouveauGsp
            | Self::IntelI915Xe
            | Self::AmdGpu
            | Self::VirtioGpu
            | Self::VmwareVmsvga => DriverCategory::Gpu,
            Self::IntelIwlwifi | Self::RealtekRtw88Rtw89 | Self::QualcommAth10kAth11k => {
                DriverCategory::Wifi
            }
            Self::UsbBtHci => DriverCategory::Bluetooth,
            Self::RealtekR8168R8169 => DriverCategory::Ethernet,
            Self::UsbPrinter => DriverCategory::UsbPrinter,
            Self::UsbUvcCamera => DriverCategory::UsbCamera,
            Self::UsbAudio => DriverCategory::UsbAudio,
            Self::UsbHidInput => DriverCategory::UsbHidInput,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PciMatchInput {
    pub vendor_id: u16,
    pub device_id: u16,
    pub class: u8,
    pub subclass: u8,
    pub prog_if: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsbMatchInput {
    pub vendor_id: u16,
    pub product_id: u16,
    pub device_class: u8,
    pub device_subclass: u8,
    pub device_protocol: u8,
    pub interface_class: u8,
    pub interface_subclass: u8,
    pub interface_protocol: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinDriverMatch {
    pub driver: BuiltinDriverId,
    pub variant: &'static str,
    pub zero_download_builtin: bool,
}

// ============================================================================
// 1. Physical GPUs + NVIDIA Maxwell-GSP + CUDA/PTX Compute Queue Interface
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NvidiaArch {
    Maxwell,
    Pascal,
    Turing,
    Ampere,
    AdaLovelace,
    OtherNvidia,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GspFirmwareMode {
    NouveauOpenKernel,
    MaxwellLegacyCtx,
    GspRmOffload,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NvidiaGpuDesc {
    pub device_id: u16,
    pub name: &'static str,
    pub arch: NvidiaArch,
    pub gsp_mode: GspFirmwareMode,
    pub compute_capability: (u16, u16),
    pub cuda_cores: u32,
}

pub fn classify_nvidia_gpu(device_id: u16) -> NvidiaGpuDesc {
    match device_id {
        0x1427 => NvidiaGpuDesc {
            device_id,
            name: "NVIDIA GeForce GTX 965M (GM206)",
            arch: NvidiaArch::Maxwell,
            gsp_mode: GspFirmwareMode::MaxwellLegacyCtx,
            compute_capability: (5, 2),
            cuda_cores: 1024,
        },
        0x13D9 => NvidiaGpuDesc {
            device_id,
            name: "NVIDIA GeForce GTX 965M (GM204)",
            arch: NvidiaArch::Maxwell,
            gsp_mode: GspFirmwareMode::MaxwellLegacyCtx,
            compute_capability: (5, 2),
            cuda_cores: 1024,
        },
        0x13C0..=0x14FF => NvidiaGpuDesc {
            device_id,
            name: "NVIDIA Maxwell GPU",
            arch: NvidiaArch::Maxwell,
            gsp_mode: GspFirmwareMode::MaxwellLegacyCtx,
            compute_capability: (5, 2),
            cuda_cores: 1024,
        },
        0x15F0..=0x1D80 => NvidiaGpuDesc {
            device_id,
            name: "NVIDIA Pascal GPU",
            arch: NvidiaArch::Pascal,
            gsp_mode: GspFirmwareMode::NouveauOpenKernel,
            compute_capability: (6, 1),
            cuda_cores: 1280,
        },
        0x1E00..=0x21FF => NvidiaGpuDesc {
            device_id,
            name: "NVIDIA Turing GPU (GSP-RM)",
            arch: NvidiaArch::Turing,
            gsp_mode: GspFirmwareMode::GspRmOffload,
            compute_capability: (7, 5),
            cuda_cores: 2048,
        },
        0x2200..=0x25FF => NvidiaGpuDesc {
            device_id,
            name: "NVIDIA Ampere GPU (GSP-RM)",
            arch: NvidiaArch::Ampere,
            gsp_mode: GspFirmwareMode::GspRmOffload,
            compute_capability: (8, 6),
            cuda_cores: 3584,
        },
        0x2600..=0x28FF => NvidiaGpuDesc {
            device_id,
            name: "NVIDIA Ada Lovelace GPU (GSP-RM)",
            arch: NvidiaArch::AdaLovelace,
            gsp_mode: GspFirmwareMode::GspRmOffload,
            compute_capability: (8, 9),
            cuda_cores: 4608,
        },
        _ => NvidiaGpuDesc {
            device_id,
            name: "NVIDIA Nouveau GPU",
            arch: NvidiaArch::OtherNvidia,
            gsp_mode: GspFirmwareMode::NouveauOpenKernel,
            compute_capability: (5, 0),
            cuda_cores: 512,
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntelGpuGen {
    Gen9Skylake,
    Gen11IceLake,
    Gen12XeLp,
    XeLpgMeteorLake,
    Xe2Battlemage,
    OtherIntel,
}

pub fn classify_intel_gpu(device_id: u16) -> (&'static str, IntelGpuGen) {
    match device_id {
        0x1900..=0x193F | 0x5900..=0x593F | 0x3E90..=0x3EA9 => {
            ("Intel i915 Gen9 Graphics", IntelGpuGen::Gen9Skylake)
        }
        0x8A50..=0x8A71 => ("Intel i915 Gen11 Iris Plus", IntelGpuGen::Gen11IceLake),
        0x9A40..=0x9A7F | 0x4680..=0x46FF | 0xA780..=0xA7AF => {
            ("Intel i915/Xe Gen12 Iris Xe", IntelGpuGen::Gen12XeLp)
        }
        0x7D40..=0x7D6F => ("Intel Xe-LPG Arc Graphics", IntelGpuGen::XeLpgMeteorLake),
        0xE200..=0xE2FF | 0x64A0..=0x64BF => {
            ("Intel Xe2 Arc Graphics", IntelGpuGen::Xe2Battlemage)
        }
        _ => ("Intel i915/Xe Graphics", IntelGpuGen::OtherIntel),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmdGpuFamily {
    GcnPolarisVega,
    Rdna1Navi1x,
    Rdna2Navi2x,
    Rdna3Navi3x,
    OtherAmd,
}

pub fn classify_amd_gpu(device_id: u16) -> (&'static str, AmdGpuFamily) {
    match device_id {
        0x67DF | 0x67EF | 0x6860..=0x687F | 0x6FDF => {
            ("AMD Radeon GCN (amdgpu)", AmdGpuFamily::GcnPolarisVega)
        }
        0x7310..=0x736F => ("AMD Radeon RDNA1 (amdgpu)", AmdGpuFamily::Rdna1Navi1x),
        0x73A0..=0x73FF | 0x7420..=0x743F => {
            ("AMD Radeon RDNA2 (amdgpu)", AmdGpuFamily::Rdna2Navi2x)
        }
        0x7440..=0x749F | 0x15BF | 0x15C8 => {
            ("AMD Radeon RDNA3 (amdgpu)", AmdGpuFamily::Rdna3Navi3x)
        }
        _ => ("AMD Radeon (amdgpu)", AmdGpuFamily::OtherAmd),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PtxKernelDesc {
    pub name: String,
    pub ptx_version: (u8, u8),
    pub grid_dim: [u32; 3],
    pub block_dim: [u32; 3],
    pub shared_mem_bytes: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputeQueueEntry {
    pub seq: u64,
    pub kernel_name: String,
    pub grid_threads: u64,
    pub completed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComputeQueueError {
    HardwareAbsent,
    QueueFull,
    InvalidDimensions,
    EmptyKernelName,
    ArithmeticOverflow,
}

/// Non-blocking CUDA/PTX compute command queue interface for Nouveau/Maxwell-GSP.
#[derive(Debug, Clone)]
pub struct CudaCommandQueue {
    pub hardware_present: bool,
    pub device_id: u16,
    pub capacity: usize,
    next_seq: u64,
    entries: Vec<ComputeQueueEntry>,
}

impl CudaCommandQueue {
    pub fn new(hardware_present: bool, device_id: u16, capacity: usize) -> Self {
        Self {
            hardware_present,
            device_id,
            capacity: capacity.max(1),
            next_seq: 1,
            entries: Vec::new(),
        }
    }

    pub fn submit_ptx(&mut self, desc: &PtxKernelDesc) -> Result<u64, ComputeQueueError> {
        if !self.hardware_present {
            return Err(ComputeQueueError::HardwareAbsent);
        }
        if desc.name.is_empty() {
            return Err(ComputeQueueError::EmptyKernelName);
        }
        if self.entries.len() >= self.capacity {
            return Err(ComputeQueueError::QueueFull);
        }
        let grid_total = (desc.grid_dim[0] as u64)
            .checked_mul(desc.grid_dim[1] as u64)
            .and_then(|v| v.checked_mul(desc.grid_dim[2] as u64))
            .ok_or(ComputeQueueError::ArithmeticOverflow)?;
        let block_total = (desc.block_dim[0] as u64)
            .checked_mul(desc.block_dim[1] as u64)
            .and_then(|v| v.checked_mul(desc.block_dim[2] as u64))
            .ok_or(ComputeQueueError::ArithmeticOverflow)?;
        if grid_total == 0 || block_total == 0 {
            return Err(ComputeQueueError::InvalidDimensions);
        }
        let total_threads = grid_total
            .checked_mul(block_total)
            .ok_or(ComputeQueueError::ArithmeticOverflow)?;
        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        self.entries.push(ComputeQueueEntry {
            seq,
            kernel_name: desc.name.clone(),
            grid_threads: total_threads,
            completed: false,
        });
        Ok(seq)
    }

    pub fn complete_next(&mut self) -> Option<u64> {
        for entry in &mut self.entries {
            if !entry.completed {
                entry.completed = true;
                return Some(entry.seq);
            }
        }
        None
    }

    pub fn pending_count(&self) -> usize {
        self.entries.iter().filter(|e| !e.completed).count()
    }
}

// ============================================================================
// 2. Wi-Fi & Bluetooth Models (iwlwifi, rtw88/rtw89, ath10k/ath11k, btusb)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiStandard {
    Wifi5Ac,
    Wifi6Ax,
    Wifi6EAx,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WifiAdapterSpec {
    pub driver: BuiltinDriverId,
    pub name: &'static str,
    pub standard: WifiStandard,
    pub max_mbps: u32,
}

pub fn match_wifi_pci(input: &PciMatchInput) -> Option<WifiAdapterSpec> {
    if input.class != PCI_CLASS_NETWORK || input.subclass != PCI_SUBCLASS_WIFI {
        return None;
    }
    match (input.vendor_id, input.device_id) {
        (VENDOR_INTEL, 0x095A | 0x095B) => Some(WifiAdapterSpec {
            driver: BuiltinDriverId::IntelIwlwifi,
            name: "Intel Wireless 7265 (iwlwifi)",
            standard: WifiStandard::Wifi5Ac,
            max_mbps: 867,
        }),
        (VENDOR_INTEL, 0x24FD | 0x2526) => Some(WifiAdapterSpec {
            driver: BuiltinDriverId::IntelIwlwifi,
            name: "Intel Wireless 8265/9260 (iwlwifi)",
            standard: WifiStandard::Wifi5Ac,
            max_mbps: 1733,
        }),
        (VENDOR_INTEL, 0x2723 | 0xA0F0 | 0x06F0) => Some(WifiAdapterSpec {
            driver: BuiltinDriverId::IntelIwlwifi,
            name: "Intel Wi-Fi 6 AX200/AX201 (iwlwifi)",
            standard: WifiStandard::Wifi6Ax,
            max_mbps: 2402,
        }),
        (VENDOR_INTEL, 0x2725 | 0x51F0 | 0x51F1 | 0x7A70) => Some(WifiAdapterSpec {
            driver: BuiltinDriverId::IntelIwlwifi,
            name: "Intel Wi-Fi 6E AX210/AX211 (iwlwifi)",
            standard: WifiStandard::Wifi6EAx,
            max_mbps: 2402,
        }),
        (VENDOR_REALTEK, 0xB822 | 0xC821 | 0xC822 | 0xD723) => Some(WifiAdapterSpec {
            driver: BuiltinDriverId::RealtekRtw88Rtw89,
            name: "Realtek rtw88 802.11ac",
            standard: WifiStandard::Wifi5Ac,
            max_mbps: 867,
        }),
        (VENDOR_REALTEK, 0x8852 | 0xB852 | 0xC852) => Some(WifiAdapterSpec {
            driver: BuiltinDriverId::RealtekRtw88Rtw89,
            name: "Realtek rtw89 802.11ax",
            standard: WifiStandard::Wifi6Ax,
            max_mbps: 1201,
        }),
        (VENDOR_QUALCOMM_ATHEROS, 0x003E | 0x0042 | 0x0046) => Some(WifiAdapterSpec {
            driver: BuiltinDriverId::QualcommAth10kAth11k,
            name: "Qualcomm Atheros ath10k 802.11ac",
            standard: WifiStandard::Wifi5Ac,
            max_mbps: 867,
        }),
        (VENDOR_QUALCOMM, 0x1101 | 0x1103) => Some(WifiAdapterSpec {
            driver: BuiltinDriverId::QualcommAth10kAth11k,
            name: "Qualcomm ath11k 802.11ax",
            standard: WifiStandard::Wifi6Ax,
            max_mbps: 2402,
        }),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HciPacketType {
    Command = 0x01,
    AclData = 0x02,
    ScoData = 0x03,
    Event = 0x04,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HciResetPacket {
    pub opcode: u16,
    pub param_len: u8,
}

impl HciResetPacket {
    pub const fn new() -> Self {
        Self {
            opcode: 0x0C03,
            param_len: 0,
        }
    }

    pub const fn to_bytes(self) -> [u8; 4] {
        [
            HciPacketType::Command as u8,
            (self.opcode & 0xFF) as u8,
            (self.opcode >> 8) as u8,
            self.param_len,
        ]
    }
}

// ============================================================================
// 3. Realtek r8168/r8169 & USB Peripherals (Printer, UVC, Audio, HID)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkSpeed {
    Down,
    Mbps10,
    Mbps100,
    Mbps1000,
    Mbps2500,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct R8168Descriptor {
    pub opts1: u32,
    pub opts2: u32,
    pub addr_lo: u32,
    pub addr_hi: u32,
}

impl R8168Descriptor {
    pub const OWN_BIT: u32 = 1 << 31;
    pub const EOR_BIT: u32 = 1 << 30;
    pub const FS_BIT: u32 = 1 << 29;
    pub const LS_BIT: u32 = 1 << 28;

    pub fn tx_single(dma_addr: u64, len: u16, end_of_ring: bool) -> Self {
        let mut opts1 = Self::OWN_BIT | Self::FS_BIT | Self::LS_BIT | (len as u32 & 0x3FFF);
        if end_of_ring {
            opts1 |= Self::EOR_BIT;
        }
        Self {
            opts1,
            opts2: 0,
            addr_lo: dma_addr as u32,
            addr_hi: (dma_addr >> 32) as u32,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsbPrinterStatus {
    pub paper_empty: bool,
    pub selected: bool,
    pub no_error: bool,
}

impl UsbPrinterStatus {
    pub const fn from_port_status_byte(b: u8) -> Self {
        Self {
            paper_empty: (b & 0x20) != 0,
            selected: (b & 0x10) != 0,
            no_error: (b & 0x08) != 0,
        }
    }

    pub const fn is_ready(self) -> bool {
        self.selected && self.no_error && !self.paper_empty
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UvcPixelFormat {
    Yuy2,
    Mjpeg,
    Nv12,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UvcStreamProfile {
    pub format: UvcPixelFormat,
    pub width: u16,
    pub height: u16,
    pub fps: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsbAudioFormat {
    pub sample_rate_hz: u32,
    pub channels: u8,
    pub bit_depth: u8,
}

impl UsbAudioFormat {
    pub const DEFAULT_48K_STEREO: Self = Self {
        sample_rate_hz: 48_000,
        channels: 2,
        bit_depth: 16,
    };

    pub fn bytes_per_second(&self) -> Option<u32> {
        let bytes_per_sample = (self.bit_depth as u32) / 8;
        self.sample_rate_hz
            .checked_mul(self.channels as u32)?
            .checked_mul(bytes_per_sample)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GamepadState {
    pub buttons: u16,
    pub left_x: i8,
    pub left_y: i8,
    pub right_x: i8,
    pub right_y: i8,
    pub left_trigger: u8,
    pub right_trigger: u8,
}

impl GamepadState {
    pub fn parse_hid_report(report: &[u8]) -> Option<Self> {
        if report.len() < 8 {
            return None;
        }
        Some(Self {
            buttons: u16::from_le_bytes([report[0], report[1]]),
            left_x: report[2] as i8,
            left_y: report[3] as i8,
            right_x: report[4] as i8,
            right_y: report[5] as i8,
            left_trigger: report[6],
            right_trigger: report[7],
        })
    }
}

// ============================================================================
// Unified PCI & USB Driver Matching + Non-Blocking Registry
// ============================================================================

pub fn match_pci_driver(input: &PciMatchInput) -> Option<BuiltinDriverMatch> {
    if input.class == PCI_CLASS_DISPLAY {
        return match (input.vendor_id, input.device_id) {
            (VENDOR_NVIDIA, id) => {
                let desc = classify_nvidia_gpu(id);
                Some(BuiltinDriverMatch {
                    driver: BuiltinDriverId::NvidiaNouveauGsp,
                    variant: desc.name,
                    zero_download_builtin: true,
                })
            }
            (VENDOR_INTEL, id) => {
                let (name, _) = classify_intel_gpu(id);
                Some(BuiltinDriverMatch {
                    driver: BuiltinDriverId::IntelI915Xe,
                    variant: name,
                    zero_download_builtin: true,
                })
            }
            (VENDOR_AMD, id) => {
                let (name, _) = classify_amd_gpu(id);
                Some(BuiltinDriverMatch {
                    driver: BuiltinDriverId::AmdGpu,
                    variant: name,
                    zero_download_builtin: true,
                })
            }
            (VENDOR_VIRTIO, 0x1050) => Some(BuiltinDriverMatch {
                driver: BuiltinDriverId::VirtioGpu,
                variant: "VirtIO-GPU (1AF4:1050)",
                zero_download_builtin: true,
            }),
            (VENDOR_VMWARE, 0x0405) => Some(BuiltinDriverMatch {
                driver: BuiltinDriverId::VmwareVmsvga,
                variant: "VMware VMSVGA (15AD:0405)",
                zero_download_builtin: true,
            }),
            _ => None,
        };
    }

    if let Some(wifi) = match_wifi_pci(input) {
        return Some(BuiltinDriverMatch {
            driver: wifi.driver,
            variant: wifi.name,
            zero_download_builtin: true,
        });
    }

    if input.class == PCI_CLASS_NETWORK && input.subclass == PCI_SUBCLASS_ETHERNET {
        if input.vendor_id == VENDOR_REALTEK
            && matches!(input.device_id, 0x8168 | 0x8169 | 0x8136 | 0x8125)
        {
            return Some(BuiltinDriverMatch {
                driver: BuiltinDriverId::RealtekR8168R8169,
                variant: if input.device_id == 0x8125 {
                    "Realtek RTL8125/r8169 2.5GbE"
                } else {
                    "Realtek r8168/r8169 Gigabit Ethernet"
                },
                zero_download_builtin: true,
            });
        }
    }

    None
}

pub fn match_usb_driver(input: &UsbMatchInput) -> Option<BuiltinDriverMatch> {
    let class = if input.interface_class != 0 {
        input.interface_class
    } else {
        input.device_class
    };
    let subclass = if input.interface_class != 0 {
        input.interface_subclass
    } else {
        input.device_subclass
    };
    let protocol = if input.interface_class != 0 {
        input.interface_protocol
    } else {
        input.device_protocol
    };

    match class {
        USB_CLASS_WIRELESS => {
            if subclass == 0x01 && protocol == 0x01 {
                Some(BuiltinDriverMatch {
                    driver: BuiltinDriverId::UsbBtHci,
                    variant: "USB Bluetooth HCI (btusb)",
                    zero_download_builtin: true,
                })
            } else {
                Some(BuiltinDriverMatch {
                    driver: BuiltinDriverId::UsbBtHci,
                    variant: "USB Wireless Controller (btusb)",
                    zero_download_builtin: true,
                })
            }
        }
        USB_CLASS_PRINTER => Some(BuiltinDriverMatch {
            driver: BuiltinDriverId::UsbPrinter,
            variant: "USB Printer Class (usblp 0x07)",
            zero_download_builtin: true,
        }),
        USB_CLASS_VIDEO => Some(BuiltinDriverMatch {
            driver: BuiltinDriverId::UsbUvcCamera,
            variant: "USB UVC Camera (uvcvideo 0x0E)",
            zero_download_builtin: true,
        }),
        USB_CLASS_AUDIO => Some(BuiltinDriverMatch {
            driver: BuiltinDriverId::UsbAudio,
            variant: "USB Audio Class (snd-usb-audio 0x01)",
            zero_download_builtin: true,
        }),
        USB_CLASS_HID => Some(BuiltinDriverMatch {
            driver: BuiltinDriverId::UsbHidInput,
            variant: match protocol {
                0x01 => "USB HID Keyboard (usbhid 0x03)",
                0x02 => "USB HID Mouse (usbhid 0x03)",
                _ => "USB HID Gamepad/Input (usbhid 0x03)",
            },
            zero_download_builtin: true,
        }),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackPolicy {
    ActiveHardware,
    SoftwareFramebuffer,
    OfflineRadio,
    NullAudioSink,
    DisabledGracefully,
}

impl FallbackPolicy {
    pub const fn for_absent_category(cat: DriverCategory) -> Self {
        match cat {
            DriverCategory::Gpu => Self::SoftwareFramebuffer,
            DriverCategory::Wifi | DriverCategory::Bluetooth => Self::OfflineRadio,
            DriverCategory::UsbAudio => Self::NullAudioSink,
            DriverCategory::Ethernet
            | DriverCategory::UsbPrinter
            | DriverCategory::UsbCamera
            | DriverCategory::UsbHidInput => Self::DisabledGracefully,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriverProbeSummary {
    pub matched: Vec<BuiltinDriverMatch>,
    pub boot_blocking: bool,
    pub gpu_fallback: FallbackPolicy,
    pub wifi_fallback: FallbackPolicy,
    pub bluetooth_fallback: FallbackPolicy,
    pub ethernet_fallback: FallbackPolicy,
    pub printer_fallback: FallbackPolicy,
    pub camera_fallback: FallbackPolicy,
    pub audio_fallback: FallbackPolicy,
    pub hid_fallback: FallbackPolicy,
}

impl DriverProbeSummary {
    pub fn evaluate(pci_devs: &[PciMatchInput], usb_devs: &[UsbMatchInput]) -> Self {
        let mut matched = Vec::new();
        for p in pci_devs {
            if let Some(m) = match_pci_driver(p) {
                matched.push(m);
            }
        }
        for u in usb_devs {
            if let Some(m) = match_usb_driver(u) {
                matched.push(m);
            }
        }
        let has = |cat: DriverCategory| matched.iter().any(|m| m.driver.category() == cat);
        let policy = |cat: DriverCategory| {
            if has(cat) {
                FallbackPolicy::ActiveHardware
            } else {
                FallbackPolicy::for_absent_category(cat)
            }
        };
        Self {
            gpu_fallback: policy(DriverCategory::Gpu),
            wifi_fallback: policy(DriverCategory::Wifi),
            bluetooth_fallback: policy(DriverCategory::Bluetooth),
            ethernet_fallback: policy(DriverCategory::Ethernet),
            printer_fallback: policy(DriverCategory::UsbPrinter),
            camera_fallback: policy(DriverCategory::UsbCamera),
            audio_fallback: policy(DriverCategory::UsbAudio),
            hid_fallback: policy(DriverCategory::UsbHidInput),
            matched,
            boot_blocking: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_all_physical_gpus_and_gtx965m() {
        let gtx965m_a = PciMatchInput {
            vendor_id: 0x10DE,
            device_id: 0x1427,
            class: 0x03,
            subclass: 0x00,
            prog_if: 0x00,
        };
        let gtx965m_b = PciMatchInput {
            device_id: 0x13D9,
            ..gtx965m_a
        };
        assert_eq!(
            match_pci_driver(&gtx965m_a).unwrap().driver,
            BuiltinDriverId::NvidiaNouveauGsp
        );
        assert_eq!(
            match_pci_driver(&gtx965m_b).unwrap().driver,
            BuiltinDriverId::NvidiaNouveauGsp
        );
        assert_eq!(classify_nvidia_gpu(0x1427).compute_capability, (5, 2));

        let intel = PciMatchInput {
            vendor_id: 0x8086,
            device_id: 0x9A49,
            class: 0x03,
            subclass: 0x00,
            prog_if: 0x00,
        };
        assert_eq!(
            match_pci_driver(&intel).unwrap().driver,
            BuiltinDriverId::IntelI915Xe
        );

        let amd = PciMatchInput {
            vendor_id: 0x1002,
            device_id: 0x73DF,
            class: 0x03,
            subclass: 0x00,
            prog_if: 0x00,
        };
        assert_eq!(
            match_pci_driver(&amd).unwrap().driver,
            BuiltinDriverId::AmdGpu
        );

        let virtio = PciMatchInput {
            vendor_id: 0x1AF4,
            device_id: 0x1050,
            class: 0x03,
            subclass: 0x00,
            prog_if: 0x00,
        };
        assert_eq!(
            match_pci_driver(&virtio).unwrap().driver,
            BuiltinDriverId::VirtioGpu
        );

        let vmsvga = PciMatchInput {
            vendor_id: 0x15AD,
            device_id: 0x0405,
            class: 0x03,
            subclass: 0x00,
            prog_if: 0x00,
        };
        assert_eq!(
            match_pci_driver(&vmsvga).unwrap().driver,
            BuiltinDriverId::VmwareVmsvga
        );
    }

    #[test]
    fn cuda_ptx_queue_handles_absent_and_present_hardware() {
        let desc = PtxKernelDesc {
            name: String::from("matmul_f32"),
            ptx_version: (7, 8),
            grid_dim: [4, 4, 1],
            block_dim: [16, 16, 1],
            shared_mem_bytes: 4096,
        };
        let mut absent = CudaCommandQueue::new(false, 0, 8);
        assert_eq!(absent.submit_ptx(&desc), Err(ComputeQueueError::HardwareAbsent));

        let mut present = CudaCommandQueue::new(true, 0x1427, 4);
        let seq = present.submit_ptx(&desc).unwrap();
        assert_eq!(seq, 1);
        assert_eq!(present.pending_count(), 1);
        assert_eq!(present.complete_next(), Some(1));
        assert_eq!(present.pending_count(), 0);
    }

    #[test]
    fn matches_wifi_bt_and_r8168_and_usb_peripherals() {
        let iwl_7265 = PciMatchInput {
            vendor_id: 0x8086,
            device_id: 0x095A,
            class: 0x02,
            subclass: 0x80,
            prog_if: 0x00,
        };
        let iwl_ax210 = PciMatchInput {
            device_id: 0x2725,
            ..iwl_7265
        };
        let rtw89 = PciMatchInput {
            vendor_id: 0x10EC,
            device_id: 0x8852,
            ..iwl_7265
        };
        let ath11k = PciMatchInput {
            vendor_id: 0x17CB,
            device_id: 0x1103,
            ..iwl_7265
        };
        let r8168 = PciMatchInput {
            vendor_id: 0x10EC,
            device_id: 0x8168,
            class: 0x02,
            subclass: 0x00,
            prog_if: 0x00,
        };

        assert_eq!(
            match_pci_driver(&iwl_7265).unwrap().driver,
            BuiltinDriverId::IntelIwlwifi
        );
        assert_eq!(
            match_pci_driver(&iwl_ax210).unwrap().driver,
            BuiltinDriverId::IntelIwlwifi
        );
        assert_eq!(
            match_pci_driver(&rtw89).unwrap().driver,
            BuiltinDriverId::RealtekRtw88Rtw89
        );
        assert_eq!(
            match_pci_driver(&ath11k).unwrap().driver,
            BuiltinDriverId::QualcommAth10kAth11k
        );
        assert_eq!(
            match_pci_driver(&r8168).unwrap().driver,
            BuiltinDriverId::RealtekR8168R8169
        );

        let usb_classes = [
            (0xE0, 0x01, 0x01, BuiltinDriverId::UsbBtHci),
            (0x07, 0x01, 0x02, BuiltinDriverId::UsbPrinter),
            (0x0E, 0x01, 0x00, BuiltinDriverId::UsbUvcCamera),
            (0x01, 0x02, 0x00, BuiltinDriverId::UsbAudio),
            (0x03, 0x00, 0x00, BuiltinDriverId::UsbHidInput),
        ];
        for (cls, sub, proto, expected) in usb_classes {
            let u = UsbMatchInput {
                vendor_id: 0x1234,
                product_id: 0x5678,
                device_class: 0,
                device_subclass: 0,
                device_protocol: 0,
                interface_class: cls,
                interface_subclass: sub,
                interface_protocol: proto,
            };
            assert_eq!(match_usb_driver(&u).unwrap().driver, expected);
        }
    }

    #[test]
    fn graceful_non_blocking_fallback_when_hardware_absent() {
        let summary = DriverProbeSummary::evaluate(&[], &[]);
        assert!(!summary.boot_blocking);
        assert!(summary.matched.is_empty());
        assert_eq!(summary.gpu_fallback, FallbackPolicy::SoftwareFramebuffer);
        assert_eq!(summary.wifi_fallback, FallbackPolicy::OfflineRadio);
        assert_eq!(summary.bluetooth_fallback, FallbackPolicy::OfflineRadio);
        assert_eq!(summary.audio_fallback, FallbackPolicy::NullAudioSink);
        assert_eq!(summary.printer_fallback, FallbackPolicy::DisabledGracefully);
        assert_eq!(summary.camera_fallback, FallbackPolicy::DisabledGracefully);
        assert_eq!(summary.hid_fallback, FallbackPolicy::DisabledGracefully);
    }

    #[test]
    fn peripheral_helpers_parse_descriptors_safely() {
        let tx = R8168Descriptor::tx_single(0x1_0000_0000, 1514, true);
        assert_ne!(tx.opts1 & R8168Descriptor::OWN_BIT, 0);
        assert_ne!(tx.opts1 & R8168Descriptor::EOR_BIT, 0);
        assert_eq!(tx.addr_hi, 1);

        let printer = UsbPrinterStatus::from_port_status_byte(0x18);
        assert!(printer.is_ready());

        assert_eq!(
            UsbAudioFormat::DEFAULT_48K_STEREO.bytes_per_second(),
            Some(192_000)
        );
        assert_eq!(
            HciResetPacket::new().to_bytes(),
            [0x01, 0x03, 0x0C, 0x00]
        );

        let gp = GamepadState::parse_hid_report(&[0x05, 0x00, 10, 246, 0, 0, 255, 128]).unwrap();
        assert_eq!(gp.buttons, 0x0005);
        assert_eq!(gp.left_x, 10);
        assert_eq!(gp.left_y, -10);
        assert_eq!(gp.left_trigger, 255);
    }

    #[test]
    fn hk_18_02_deterministic_driver_ranking_and_tie_breaking() {
        let q = DriverRankQuery {
            vendor_id: 0x10EC,
            device_id: 0x8168,
            subsys_vendor_id: 0x1043,
            subsys_device_id: 0x200F,
            class: 0x02,
            subclass: 0x00,
            prog_if: 0x00,
        };
        let rules = alloc::vec![
            RankedDriverRule {
                driver_name: String::from("nic_safe_fallback"),
                version: (1, 0, 0),
                track_priority: 3,
                signed_verified: true,
                vendor_id: None,
                device_id: None,
                subsys_vendor_id: None,
                subsys_device_id: None,
                class: Some(0x02),
                subclass: None,
                prog_if: None,
                is_safe_fallback: true,
            },
            RankedDriverRule {
                driver_name: String::from("eth_class_compat"),
                version: (2, 0, 0),
                track_priority: 3,
                signed_verified: true,
                vendor_id: None,
                device_id: None,
                subsys_vendor_id: None,
                subsys_device_id: None,
                class: Some(0x02),
                subclass: Some(0x00),
                prog_if: Some(0x00),
                is_safe_fallback: false,
            },
            RankedDriverRule {
                driver_name: String::from("asus_subsys_nic"),
                version: (1, 5, 0),
                track_priority: 2,
                signed_verified: true,
                vendor_id: Some(0x10EC),
                device_id: None,
                subsys_vendor_id: Some(0x1043),
                subsys_device_id: Some(0x200F),
                class: Some(0x02),
                subclass: None,
                prog_if: None,
                is_safe_fallback: false,
            },
            RankedDriverRule {
                driver_name: String::from("r8169_exact_v1"),
                version: (1, 2, 0),
                track_priority: 2,
                signed_verified: true,
                vendor_id: Some(0x10EC),
                device_id: Some(0x8168),
                subsys_vendor_id: None,
                subsys_device_id: None,
                class: None,
                subclass: None,
                prog_if: None,
                is_safe_fallback: false,
            },
            RankedDriverRule {
                driver_name: String::from("r8169_exact_subsys"),
                version: (1, 1, 0),
                track_priority: 2,
                signed_verified: true,
                vendor_id: Some(0x10EC),
                device_id: Some(0x8168),
                subsys_vendor_id: Some(0x1043),
                subsys_device_id: Some(0x200F),
                class: None,
                subclass: None,
                prog_if: None,
                is_safe_fallback: false,
            },
        ];

        let ranked = rank_driver_candidates(&q, &rules);
        let names: Vec<&str> = ranked.iter().map(|r| r.driver_name.as_str()).collect();
        assert_eq!(
            names,
            alloc::vec![
                "r8169_exact_subsys",
                "r8169_exact_v1",
                "asus_subsys_nic",
                "eth_class_compat",
                "nic_safe_fallback",
            ]
        );
        assert_eq!(ranked[0].tier, MatchTier::ExactHwid);
        assert_eq!(ranked[2].tier, MatchTier::SubsystemMatch);
        assert_eq!(ranked[3].tier, MatchTier::ClassCompatible);
        assert_eq!(ranked[4].tier, MatchTier::SafeFallback);

        // Input order independence (determinism check).
        let mut rev_rules = rules.clone();
        rev_rules.reverse();
        assert_eq!(rank_driver_candidates(&q, &rev_rules), ranked);
        assert_eq!(select_best_driver(&q, &rev_rules).unwrap().driver_name, "r8169_exact_subsys");
    }
}

// ============================================================================
// HK-18-02: Deterministic Driver Ranking Table
// ============================================================================

/// Match specificity tier: `ExactHwid > SubsystemMatch > ClassCompatible > SafeFallback`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MatchTier {
    SafeFallback = 1,
    ClassCompatible = 2,
    SubsystemMatch = 3,
    ExactHwid = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DriverRankQuery {
    pub vendor_id: u16,
    pub device_id: u16,
    pub subsys_vendor_id: u16,
    pub subsys_device_id: u16,
    pub class: u8,
    pub subclass: u8,
    pub prog_if: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankedDriverRule {
    pub driver_name: String,
    pub version: (u16, u16, u16),
    pub track_priority: u8,
    pub signed_verified: bool,
    pub vendor_id: Option<u16>,
    pub device_id: Option<u16>,
    pub subsys_vendor_id: Option<u16>,
    pub subsys_device_id: Option<u16>,
    pub class: Option<u8>,
    pub subclass: Option<u8>,
    pub prog_if: Option<u8>,
    pub is_safe_fallback: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankedDriverDecision {
    pub driver_name: String,
    pub tier: MatchTier,
    pub subsys_exact: bool,
    pub signed_verified: bool,
    pub track_priority: u8,
    pub version: (u16, u16, u16),
}

impl RankedDriverRule {
    pub fn evaluate(&self, q: &DriverRankQuery) -> Option<RankedDriverDecision> {
        if self.vendor_id.is_some_and(|v| v != q.vendor_id)
            || self.device_id.is_some_and(|d| d != q.device_id)
            || self.subsys_vendor_id.is_some_and(|sv| sv != q.subsys_vendor_id)
            || self.subsys_device_id.is_some_and(|sd| sd != q.subsys_device_id)
            || self.class.is_some_and(|c| c != q.class)
            || self.subclass.is_some_and(|sc| sc != q.subclass)
            || self.prog_if.is_some_and(|pi| pi != q.prog_if)
        {
            return None;
        }
        let subsys_exact = self.subsys_vendor_id.is_some() && self.subsys_device_id.is_some();
        let tier = if self.is_safe_fallback {
            MatchTier::SafeFallback
        } else if self.vendor_id.is_some() && self.device_id.is_some() {
            MatchTier::ExactHwid
        } else if subsys_exact || (self.vendor_id.is_some() && self.class.is_some()) {
            MatchTier::SubsystemMatch
        } else {
            MatchTier::ClassCompatible
        };
        Some(RankedDriverDecision {
            driver_name: self.driver_name.clone(),
            tier,
            subsys_exact,
            signed_verified: self.signed_verified,
            track_priority: self.track_priority,
            version: self.version,
        })
    }
}

/// Rank all matching driver rules deterministically (independent of input slice order).
pub fn rank_driver_candidates(
    query: &DriverRankQuery,
    rules: &[RankedDriverRule],
) -> Vec<RankedDriverDecision> {
    let mut out: Vec<RankedDriverDecision> = rules.iter().filter_map(|r| r.evaluate(query)).collect();
    out.sort_by(|a, b| {
        b.tier
            .cmp(&a.tier)
            .then_with(|| b.subsys_exact.cmp(&a.subsys_exact))
            .then_with(|| b.signed_verified.cmp(&a.signed_verified))
            .then_with(|| b.track_priority.cmp(&a.track_priority))
            .then_with(|| b.version.cmp(&a.version))
            .then_with(|| a.driver_name.cmp(&b.driver_name))
    });
    out
}

/// Return the single highest-ranked driver candidate for `query`, if any.
pub fn select_best_driver(
    query: &DriverRankQuery,
    rules: &[RankedDriverRule],
) -> Option<RankedDriverDecision> {
    rank_driver_candidates(query, rules).into_iter().next()
}

// ============================================================================
// HK-18-08: Optional Online Driver Updates (Opt-In, Resumable, Metered, Pinned)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkPolicy {
    Unmetered,
    Metered,
    Offline,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineUpdatePolicy {
    pub opt_in_enabled: bool,
    pub allow_on_metered: bool,
    pub network: NetworkPolicy,
    pub trusted_key_ids: Vec<String>,
}

impl Default for OnlineUpdatePolicy {
    fn default() -> Self {
        Self {
            opt_in_enabled: false,
            allow_on_metered: false,
            network: NetworkPolicy::Offline,
            trusted_key_ids: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriverUpdatePackage {
    pub driver_name: String,
    pub version: (u16, u16, u16),
    pub total_bytes: u64,
    pub sha256_hex: String,
    pub offline_available: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedDriverMetadata {
    pub metadata_version: u64,
    pub key_id: String,
    pub signature_verified: bool,
    pub issued_at_secs: u64,
    pub expires_at_secs: u64,
    pub packages: Vec<DriverUpdatePackage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadState {
    NotStarted,
    InProgress { received_bytes: u64, total_bytes: u64 },
    Interrupted { received_bytes: u64, total_bytes: u64, reason: String },
    Completed { sha256_hex: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminDriverPin {
    pub driver_name: String,
    pub version: (u16, u16, u16),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceDriverSlot {
    pub device_id: String,
    pub active_driver: String,
    pub active_version: (u16, u16, u16),
    pub previous_binding: Option<(String, (u16, u16, u16))>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnlineUpdateError {
    OptInDisabled,
    UntrustedKey,
    InvalidSignature,
    MetadataExpired,
    MetadataDowngrade,
    MeteredNetworkBlocked,
    OfflineNetwork,
    PackageNotFound,
    PinnedByAdmin,
    DigestMismatch,
    DownloadIncomplete,
    DeviceNotFound,
    NoRollbackTarget,
    InvalidChunk,
}

/// Optional online driver update coordinator with opt-in signed metadata refresh,
/// resumable downloads, metered-network controls, local admin pinning, offline fallback,
/// and rollback to original bindings (`HK-18-08`).
#[derive(Debug, Clone)]
pub struct OnlineDriverUpdateManager {
    pub policy: OnlineUpdatePolicy,
    metadata: Option<SignedDriverMetadata>,
    offline_packages: alloc::collections::BTreeMap<String, DriverUpdatePackage>,
    downloads: alloc::collections::BTreeMap<String, DownloadState>,
    pins: alloc::collections::BTreeMap<String, AdminDriverPin>,
    devices: alloc::collections::BTreeMap<String, DeviceDriverSlot>,
}

impl OnlineDriverUpdateManager {
    pub fn new(policy: OnlineUpdatePolicy) -> Self {
        Self {
            policy,
            metadata: None,
            offline_packages: alloc::collections::BTreeMap::new(),
            downloads: alloc::collections::BTreeMap::new(),
            pins: alloc::collections::BTreeMap::new(),
            devices: alloc::collections::BTreeMap::new(),
        }
    }

    pub fn set_network_policy(&mut self, network: NetworkPolicy) {
        self.policy.network = network;
    }

    pub fn set_opt_in(&mut self, enabled: bool) {
        self.policy.opt_in_enabled = enabled;
    }

    pub fn set_allow_on_metered(&mut self, allow: bool) {
        self.policy.allow_on_metered = allow;
    }

    pub fn register_offline_package(&mut self, mut pkg: DriverUpdatePackage) {
        pkg.offline_available = true;
        self.offline_packages.insert(pkg.driver_name.clone(), pkg);
    }

    pub fn register_device(&mut self, device_id: &str, driver_name: &str, version: (u16, u16, u16)) {
        self.devices.insert(
            String::from(device_id),
            DeviceDriverSlot {
                device_id: String::from(device_id),
                active_driver: String::from(driver_name),
                active_version: version,
                previous_binding: None,
            },
        );
    }

    pub fn device(&self, device_id: &str) -> Option<&DeviceDriverSlot> {
        self.devices.get(device_id)
    }

    pub fn pin_device_driver(&mut self, device_id: &str, driver_name: &str, version: (u16, u16, u16)) {
        self.pins.insert(
            String::from(device_id),
            AdminDriverPin {
                driver_name: String::from(driver_name),
                version,
            },
        );
    }

    pub fn unpin_device_driver(&mut self, device_id: &str) -> Option<AdminDriverPin> {
        self.pins.remove(device_id)
    }

    pub fn download_state(&self, driver_name: &str) -> Option<&DownloadState> {
        self.downloads.get(driver_name)
    }

    fn check_online_transport(&self) -> Result<(), OnlineUpdateError> {
        if !self.policy.opt_in_enabled {
            return Err(OnlineUpdateError::OptInDisabled);
        }
        match self.policy.network {
            NetworkPolicy::Offline => Err(OnlineUpdateError::OfflineNetwork),
            NetworkPolicy::Metered if !self.policy.allow_on_metered => {
                Err(OnlineUpdateError::MeteredNetworkBlocked)
            }
            NetworkPolicy::Unmetered | NetworkPolicy::Metered => Ok(()),
        }
    }

    /// Refresh signed online metadata if opt-in and transport allow it, signature & key are trusted,
    /// metadata is not expired, and version does not roll back.
    pub fn refresh_metadata(
        &mut self,
        meta: SignedDriverMetadata,
        now_secs: u64,
    ) -> Result<(), OnlineUpdateError> {
        self.check_online_transport()?;
        if !meta.signature_verified {
            return Err(OnlineUpdateError::InvalidSignature);
        }
        if !self.policy.trusted_key_ids.iter().any(|k| k == &meta.key_id) {
            return Err(OnlineUpdateError::UntrustedKey);
        }
        if meta.expires_at_secs <= now_secs || meta.expires_at_secs <= meta.issued_at_secs {
            return Err(OnlineUpdateError::MetadataExpired);
        }
        if let Some(ref cur) = self.metadata {
            if meta.metadata_version < cur.metadata_version {
                return Err(OnlineUpdateError::MetadataDowngrade);
            }
        }
        self.metadata = Some(meta);
        Ok(())
    }

    pub fn is_metadata_valid(&self, now_secs: u64) -> bool {
        self.metadata
            .as_ref()
            .is_some_and(|m| m.signature_verified && m.expires_at_secs > now_secs)
    }

    fn find_online_package(&self, driver_name: &str, now_secs: u64) -> Result<&DriverUpdatePackage, OnlineUpdateError> {
        let meta = self.metadata.as_ref().ok_or(OnlineUpdateError::MetadataExpired)?;
        if meta.expires_at_secs <= now_secs {
            return Err(OnlineUpdateError::MetadataExpired);
        }
        meta.packages
            .iter()
            .find(|p| p.driver_name == driver_name)
            .ok_or(OnlineUpdateError::PackageNotFound)
    }

    /// Start a fresh download or resume an interrupted download from its saved byte offset.
    pub fn begin_or_resume_download(
        &mut self,
        driver_name: &str,
        now_secs: u64,
    ) -> Result<u64, OnlineUpdateError> {
        self.check_online_transport()?;
        let total_bytes = self.find_online_package(driver_name, now_secs)?.total_bytes;
        let resume_offset = match self.downloads.get(driver_name) {
            Some(DownloadState::Interrupted { received_bytes, total_bytes: prev_total, .. })
                if *prev_total == total_bytes =>
            {
                *received_bytes
            }
            Some(DownloadState::InProgress { received_bytes, total_bytes: prev_total })
                if *prev_total == total_bytes =>
            {
                *received_bytes
            }
            Some(DownloadState::Completed { .. }) => return Ok(total_bytes),
            _ => 0,
        };
        self.downloads.insert(
            String::from(driver_name),
            DownloadState::InProgress {
                received_bytes: resume_offset,
                total_bytes,
            },
        );
        Ok(resume_offset)
    }

    pub fn advance_download(
        &mut self,
        driver_name: &str,
        chunk_bytes: u64,
    ) -> Result<DownloadState, OnlineUpdateError> {
        if chunk_bytes == 0 {
            return Err(OnlineUpdateError::InvalidChunk);
        }
        let state = self
            .downloads
            .get_mut(driver_name)
            .ok_or(OnlineUpdateError::PackageNotFound)?;
        match state {
            DownloadState::InProgress { received_bytes, total_bytes } => {
                let next = received_bytes
                    .checked_add(chunk_bytes)
                    .ok_or(OnlineUpdateError::InvalidChunk)?;
                if next > *total_bytes {
                    return Err(OnlineUpdateError::InvalidChunk);
                }
                *received_bytes = next;
                Ok(state.clone())
            }
            _ => Err(OnlineUpdateError::DownloadIncomplete),
        }
    }

    /// Record an interrupted download while preserving received bytes for resume.
    pub fn interrupt_download(
        &mut self,
        driver_name: &str,
        reason: &str,
    ) -> Result<u64, OnlineUpdateError> {
        let state = self
            .downloads
            .get_mut(driver_name)
            .ok_or(OnlineUpdateError::PackageNotFound)?;
        match state {
            DownloadState::InProgress { received_bytes, total_bytes } => {
                let saved = *received_bytes;
                let total = *total_bytes;
                *state = DownloadState::Interrupted {
                    received_bytes: saved,
                    total_bytes: total,
                    reason: String::from(reason),
                };
                Ok(saved)
            }
            DownloadState::Interrupted { received_bytes, .. } => Ok(*received_bytes),
            _ => Err(OnlineUpdateError::DownloadIncomplete),
        }
    }

    /// Finalize a completed download after verifying its SHA-256 digest against signed metadata.
    pub fn finalize_download(
        &mut self,
        driver_name: &str,
        observed_sha256: &str,
        now_secs: u64,
    ) -> Result<(), OnlineUpdateError> {
        let expected_sha256 = self.find_online_package(driver_name, now_secs)?.sha256_hex.clone();
        let state = self
            .downloads
            .get_mut(driver_name)
            .ok_or(OnlineUpdateError::PackageNotFound)?;
        match state {
            DownloadState::InProgress { received_bytes, total_bytes } if *received_bytes == *total_bytes => {
                if observed_sha256 != expected_sha256 {
                    return Err(OnlineUpdateError::DigestMismatch);
                }
                *state = DownloadState::Completed {
                    sha256_hex: expected_sha256,
                };
                Ok(())
            }
            _ => Err(OnlineUpdateError::DownloadIncomplete),
        }
    }

    /// Apply a verified online driver update to a device, respecting admin pins and saving rollback state.
    pub fn apply_online_update(
        &mut self,
        device_id: &str,
        driver_name: &str,
        now_secs: u64,
    ) -> Result<(), OnlineUpdateError> {
        let pkg = self.find_online_package(driver_name, now_secs)?.clone();
        if !matches!(self.downloads.get(driver_name), Some(DownloadState::Completed { .. })) {
            return Err(OnlineUpdateError::DownloadIncomplete);
        }
        if let Some(pin) = self.pins.get(device_id) {
            if pin.driver_name != pkg.driver_name || pin.version != pkg.version {
                return Err(OnlineUpdateError::PinnedByAdmin);
            }
        }
        let slot = self
            .devices
            .get_mut(device_id)
            .ok_or(OnlineUpdateError::DeviceNotFound)?;
        slot.previous_binding = Some((slot.active_driver.clone(), slot.active_version));
        slot.active_driver = pkg.driver_name;
        slot.active_version = pkg.version;
        Ok(())
    }

    /// Apply an offline driver package even when online opt-in is off, network is offline/metered,
    /// or online metadata is expired.
    pub fn apply_offline_package(
        &mut self,
        device_id: &str,
        driver_name: &str,
    ) -> Result<(), OnlineUpdateError> {
        let pkg = self
            .offline_packages
            .get(driver_name)
            .ok_or(OnlineUpdateError::PackageNotFound)?
            .clone();
        if let Some(pin) = self.pins.get(device_id) {
            if pin.driver_name != pkg.driver_name || pin.version != pkg.version {
                return Err(OnlineUpdateError::PinnedByAdmin);
            }
        }
        let slot = self
            .devices
            .get_mut(device_id)
            .ok_or(OnlineUpdateError::DeviceNotFound)?;
        slot.previous_binding = Some((slot.active_driver.clone(), slot.active_version));
        slot.active_driver = pkg.driver_name;
        slot.active_version = pkg.version;
        Ok(())
    }

    /// Roll back a device to its original binding prior to the last update.
    pub fn rollback_device(
        &mut self,
        device_id: &str,
    ) -> Result<(String, (u16, u16, u16)), OnlineUpdateError> {
        let slot = self
            .devices
            .get_mut(device_id)
            .ok_or(OnlineUpdateError::DeviceNotFound)?;
        let (prev_drv, prev_ver) = slot
            .previous_binding
            .take()
            .ok_or(OnlineUpdateError::NoRollbackTarget)?;
        slot.active_driver = prev_drv.clone();
        slot.active_version = prev_ver;
        Ok((prev_drv, prev_ver))
    }
}

#[cfg(test)]
mod hk_18_08_tests {
    use super::*;

    fn sample_meta(ver: u64, expires_at: u64, sig_ok: bool) -> SignedDriverMetadata {
        SignedDriverMetadata {
            metadata_version: ver,
            key_id: String::from("hkos-drv-root-2026"),
            signature_verified: sig_ok,
            issued_at_secs: 1_000,
            expires_at_secs: expires_at,
            packages: alloc::vec![DriverUpdatePackage {
                driver_name: String::from("r8169_online"),
                version: (2, 1, 0),
                total_bytes: 1024,
                sha256_hex: String::from("deadbeef0123456789"),
                offline_available: false,
            }],
        }
    }

    #[test]
    fn opt_in_metered_resumable_expired_offline_pin_and_rollback() {
        let mut mgr = OnlineDriverUpdateManager::new(OnlineUpdatePolicy {
            opt_in_enabled: false,
            allow_on_metered: false,
            network: NetworkPolicy::Metered,
            trusted_key_ids: alloc::vec![String::from("hkos-drv-root-2026")],
        });
        mgr.register_device("PCI\\00:03.0", "r8169_builtin", (1, 0, 0));
        mgr.register_offline_package(DriverUpdatePackage {
            driver_name: String::from("r8169_offline_hotfix"),
            version: (1, 2, 0),
            total_bytes: 512,
            sha256_hex: String::from("offline123"),
            offline_available: true,
        });

        // Opt-in disabled blocks online refresh, but offline packages still work.
        assert_eq!(mgr.refresh_metadata(sample_meta(1, 2_000, true), 1_500), Err(OnlineUpdateError::OptInDisabled));
        mgr.apply_offline_package("PCI\\00:03.0", "r8169_offline_hotfix").unwrap();
        assert_eq!(mgr.device("PCI\\00:03.0").unwrap().active_driver, "r8169_offline_hotfix");
        assert_eq!(mgr.rollback_device("PCI\\00:03.0").unwrap(), (String::from("r8169_builtin"), (1, 0, 0)));

        // Enable opt-in; metered network still blocks until unmetered or allowed.
        mgr.set_opt_in(true);
        assert_eq!(mgr.refresh_metadata(sample_meta(1, 2_000, true), 1_500), Err(OnlineUpdateError::MeteredNetworkBlocked));
        mgr.set_network_policy(NetworkPolicy::Unmetered);

        // Bad signature and expired metadata are rejected.
        assert_eq!(mgr.refresh_metadata(sample_meta(1, 2_000, false), 1_500), Err(OnlineUpdateError::InvalidSignature));
        assert_eq!(mgr.refresh_metadata(sample_meta(1, 1_400, true), 1_500), Err(OnlineUpdateError::MetadataExpired));

        // Valid signed metadata refresh succeeds; downgrade rejected.
        mgr.refresh_metadata(sample_meta(2, 2_000, true), 1_500).unwrap();
        assert_eq!(mgr.refresh_metadata(sample_meta(1, 2_500, true), 1_500), Err(OnlineUpdateError::MetadataDowngrade));

        // Start download, receive 400 bytes, interrupt, and resume from byte 400.
        assert_eq!(mgr.begin_or_resume_download("r8169_online", 1_600).unwrap(), 0);
        mgr.advance_download("r8169_online", 400).unwrap();
        assert_eq!(mgr.interrupt_download("r8169_online", "link drop").unwrap(), 400);
        assert_eq!(mgr.begin_or_resume_download("r8169_online", 1_700).unwrap(), 400);
        mgr.advance_download("r8169_online", 624).unwrap();

        // Digest mismatch is rejected; matching digest completes download.
        assert_eq!(mgr.finalize_download("r8169_online", "wrong", 1_750), Err(OnlineUpdateError::DigestMismatch));
        mgr.finalize_download("r8169_online", "deadbeef0123456789", 1_750).unwrap();

        // Local administrator pin blocks online update until unpinned.
        mgr.pin_device_driver("PCI\\00:03.0", "r8169_builtin", (1, 0, 0));
        assert_eq!(mgr.apply_online_update("PCI\\00:03.0", "r8169_online", 1_800), Err(OnlineUpdateError::PinnedByAdmin));
        mgr.unpin_device_driver("PCI\\00:03.0");

        // Expired metadata blocks online apply, while offline packages still work.
        assert_eq!(mgr.apply_online_update("PCI\\00:03.0", "r8169_online", 2_500), Err(OnlineUpdateError::MetadataExpired));
        mgr.apply_offline_package("PCI\\00:03.0", "r8169_offline_hotfix").unwrap();
        assert_eq!(mgr.rollback_device("PCI\\00:03.0").unwrap(), (String::from("r8169_builtin"), (1, 0, 0)));

        // Within validity window, online update applies and rollback restores original binding.
        mgr.apply_online_update("PCI\\00:03.0", "r8169_online", 1_800).unwrap();
        assert_eq!(mgr.device("PCI\\00:03.0").unwrap().active_driver, "r8169_online");
        assert_eq!(mgr.device("PCI\\00:03.0").unwrap().active_version, (2, 1, 0));
        assert_eq!(mgr.rollback_device("PCI\\00:03.0").unwrap(), (String::from("r8169_builtin"), (1, 0, 0)));
        assert_eq!(mgr.device("PCI\\00:03.0").unwrap().active_driver, "r8169_builtin");
    }
}
