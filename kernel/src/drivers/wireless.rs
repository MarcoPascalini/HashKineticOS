// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Built-in open-source Linux-compatible Wi-Fi & Bluetooth drivers:
//! - Intel `iwlwifi` (`8086:095A` Wireless 7265, AX200/AX210, etc.)
//! - Realtek `rtw88` / `rtw89`
//! - Qualcomm `ath10k` / `ath11k`
//! - USB Bluetooth HCI (`btusb`, USB class `0xE0`)
//!
//! Non-blocking offline-radio fallback when wireless hardware is absent.

use alloc::string::String;
use alloc::vec::Vec;
use crate::sync::SpinLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiDriverKind {
    IntelIwlwifi,
    RealtekRtw88Rtw89,
    QualcommAth10kAth11k,
}

impl WifiDriverKind {
    pub const fn module_name(self) -> &'static str {
        match self {
            Self::IntelIwlwifi => "iwlwifi",
            Self::RealtekRtw88Rtw89 => "rtw88/rtw89",
            Self::QualcommAth10kAth11k => "ath10k/ath11k",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WifiAdapter {
    pub bus: u8,
    pub dev: u8,
    pub func: u8,
    pub vendor: u16,
    pub device: u16,
    pub driver: WifiDriverKind,
    pub name: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BtHciAdapter {
    pub host: u8,
    pub usb_slot: u8,
    pub vendor: u16,
    pub product: u16,
    pub class: u8,
    pub subclass: u8,
    pub protocol: u8,
}

struct WirelessState {
    probed: bool,
    wifi: Vec<WifiAdapter>,
    bt: Vec<BtHciAdapter>,
}

static STATE: SpinLock<WirelessState> = SpinLock::new(WirelessState {
    probed: false,
    wifi: Vec::new(),
    bt: Vec::new(),
});

fn classify_wifi(d: &super::pci::Device) -> Option<WifiAdapter> {
    if d.class != 0x02 || d.subclass != 0x80 {
        return None;
    }
    let (driver, name) = match (d.vendor, d.device) {
        (0x8086, 0x095A | 0x095B) => (WifiDriverKind::IntelIwlwifi, "Intel Wireless 7265 (iwlwifi)"),
        (0x8086, 0x24FD | 0x2526) => (WifiDriverKind::IntelIwlwifi, "Intel Wireless 8265/9260 (iwlwifi)"),
        (0x8086, 0x2723 | 0xA0F0 | 0x06F0) => (WifiDriverKind::IntelIwlwifi, "Intel Wi-Fi 6 AX200/AX201 (iwlwifi)"),
        (0x8086, 0x2725 | 0x51F0 | 0x51F1 | 0x7A70) => (WifiDriverKind::IntelIwlwifi, "Intel Wi-Fi 6E AX210/AX211 (iwlwifi)"),
        (0x10EC, 0xB822 | 0xC821 | 0xC822 | 0xD723) => (WifiDriverKind::RealtekRtw88Rtw89, "Realtek rtw88 802.11ac"),
        (0x10EC, 0x8852 | 0xB852 | 0xC852) => (WifiDriverKind::RealtekRtw88Rtw89, "Realtek rtw89 802.11ax"),
        (0x168C, 0x003E | 0x0042 | 0x0046) => (WifiDriverKind::QualcommAth10kAth11k, "Qualcomm ath10k 802.11ac"),
        (0x17CB, 0x1101 | 0x1103) => (WifiDriverKind::QualcommAth10kAth11k, "Qualcomm ath11k 802.11ax"),
        _ => return None,
    };
    Some(WifiAdapter {
        bus: d.bus,
        dev: d.dev,
        func: d.func,
        vendor: d.vendor,
        device: d.device,
        driver,
        name,
    })
}

/// Probe PCI Wi-Fi devices non-blockingly. Falls back to offline radio when absent.
pub fn init() -> usize {
    let devs: Vec<_> = super::pci::DEVICES.lock().iter().copied().collect();
    let mut found = Vec::new();
    for d in &devs {
        if let Some(w) = classify_wifi(d) {
            crate::kprintln!(
                "HKOS_WIFI_BUILTIN {:02x}:{:02x}.{} {:04x}:{:04x} driver={} ({})",
                w.bus,
                w.dev,
                w.func,
                w.vendor,
                w.device,
                w.driver.module_name(),
                w.name
            );
            super::pnp::candidate(*d,w.driver.module_name());
            found.push(w);
        }
    }
    if found.is_empty() {
        crate::kprintln!("HKOS_WIFI_BUILTIN fallback=offline_radio");
    }
    let count = found.len();
    let mut st = STATE.lock();
    st.probed = true;
    st.wifi = found;
    count
}

/// Register a USB Bluetooth HCI (`btusb`, class `0xE0`) device discovered by xHCI.
pub fn register_usb_bt(host:u8, usb_slot: u8, vendor: u16, product: u16, class: u8, subclass: u8, protocol: u8) -> bool {
    if (class,subclass,protocol) != (0xe0,1,1) {
        return false;
    }
    let mut st = STATE.lock();
    if st.bt.iter().any(|b| b.host == host && b.usb_slot == usb_slot) {
        return false;
    }
    st.bt.push(BtHciAdapter {
        host,
        usb_slot,
        vendor,
        product,
        class,
        subclass,
        protocol,
    });
    crate::kprintln!(
        "HKOS_BT_BUILTIN slot={} {:04x}:{:04x} driver=btusb class={:#04x}",
        usb_slot,
        vendor,
        product,
        class
    );
    true
}

pub fn unregister_usb_bt(host:u8,slot:u8) {
    STATE.lock().bt.retain(|b| b.host != host || b.usb_slot != slot);
}
pub fn wifi_adapters() -> Vec<WifiAdapter> {
    STATE.lock().wifi.clone()
}

pub fn bt_adapters() -> Vec<BtHciAdapter> {
    STATE.lock().bt.clone()
}

pub fn summary() -> String {
    let st = STATE.lock();
    let wifi_str = if st.wifi.is_empty() {
        String::from("wifi=offline-radio")
    } else {
        alloc::format!("wifi={} ({})", st.wifi.len(), st.wifi[0].driver.module_name())
    };
    let bt_str = if st.bt.is_empty() {
        String::from("bt=offline-radio")
    } else {
        alloc::format!("bt={} (btusb)", st.bt.len())
    };
    alloc::format!("{}, {}", wifi_str, bt_str)
}
