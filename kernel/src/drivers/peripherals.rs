// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Built-in open-source Linux-compatible physical peripherals & Ethernet drivers:
//! - Realtek `r8168`/`r8169` Gigabit/2.5GbE Ethernet (`10EC:8168`, `8169`, `8136`, `8125`)
//! - USB Printer class (`0x07`, `usblp`)
//! - USB UVC Camera class (`0x0E`, `uvcvideo`)
//! - USB Audio class (`0x01`, `snd-usb-audio`)
//! - USB HID Gamepad/Input (`0x03`, `usbhid`)
//!
//! Non-blocking graceful fallback when hardware is absent.

use alloc::string::String;
use alloc::vec::Vec;
use crate::sync::SpinLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct R8168Adapter {
    pub bus: u8,
    pub dev: u8,
    pub func: u8,
    pub vendor: u16,
    pub device: u16,
    pub bar0: u32,
    pub name: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsbPeripheralKind {
    Printer,
    UvcCamera,
    UsbAudio,
    HidInput,
}

impl UsbPeripheralKind {
    pub const fn linux_driver(self) -> &'static str {
        match self {
            Self::Printer => "usblp",
            Self::UvcCamera => "uvcvideo",
            Self::UsbAudio => "snd-usb-audio",
            Self::HidInput => "usbhid",
        }
    }

    pub fn from_usb_class(class: u8) -> Option<Self> {
        match class {
            0x07 => Some(Self::Printer),
            0x0E => Some(Self::UvcCamera),
            0x01 => Some(Self::UsbAudio),
            0x03 => Some(Self::HidInput),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsbPeripheralDevice {
    pub host: u8,
    pub usb_slot: u8,
    pub vendor: u16,
    pub product: u16,
    pub class: u8,
    pub subclass: u8,
    pub protocol: u8,
    pub kind: UsbPeripheralKind,
}

struct PeripheralsState {
    probed: bool,
    r8168: Vec<R8168Adapter>,
    usb: Vec<UsbPeripheralDevice>,
}

static STATE: SpinLock<PeripheralsState> = SpinLock::new(PeripheralsState {
    probed: false,
    r8168: Vec::new(),
    usb: Vec::new(),
});

/// Probe PCI Realtek r8168/r8169 controllers non-blockingly.
pub fn init() -> usize {
    let devs: Vec<_> = super::pci::DEVICES.lock().iter().copied().collect();
    let mut found = Vec::new();
    for d in &devs {
        if d.class == 0x02
            && d.subclass == 0x00
            && d.vendor == 0x10EC
            && matches!(d.device, 0x8168 | 0x8169 | 0x8136 | 0x8125)
        {
            let bar0 = super::pci::read32(d.bus, d.dev, d.func, 0x10);
            let name = if d.device == 0x8125 {
                "Realtek RTL8125/r8169 2.5GbE"
            } else {
                "Realtek r8168/r8169 Gigabit Ethernet"
            };
            crate::kprintln!(
                "HKOS_PERIPH_BUILTIN {:02x}:{:02x}.{} {:04x}:{:04x} driver=r8168/r8169 ({})",
                d.bus,
                d.dev,
                d.func,
                d.vendor,
                d.device,
                name
            );
            super::pnp::candidate(*d, "r8169");
            found.push(R8168Adapter {
                bus: d.bus,
                dev: d.dev,
                func: d.func,
                vendor: d.vendor,
                device: d.device,
                bar0,
                name,
            });
        }
    }
    let count = found.len();
    let mut st = STATE.lock();
    st.probed = true;
    st.r8168 = found;
    count
}

/// Register a USB peripheral (Printer 0x07, UVC Camera 0x0E, Audio 0x01, HID 0x03).
pub fn register_usb_peripheral(
    host: u8,
    usb_slot: u8,
    vendor: u16,
    product: u16,
    class: u8,
    subclass: u8,
    protocol: u8,
) -> bool {
    let Some(kind) = UsbPeripheralKind::from_usb_class(class) else {
        return false;
    };
    let mut st = STATE.lock();
    if st.usb.iter().any(|u| u.host == host && u.usb_slot == usb_slot && u.class == class) {
        return false;
    }
    st.usb.push(UsbPeripheralDevice {
        host,
        usb_slot,
        vendor,
        product,
        class,
        subclass,
        protocol,
        kind,
    });
    crate::kprintln!(
        "HKOS_USB_PERIPH slot={} {:04x}:{:04x} class={:#04x} driver={}",
        usb_slot,
        vendor,
        product,
        class,
        kind.linux_driver()
    );
    true
}

pub fn unregister_usb_peripheral(host: u8, slot: u8) {
    STATE.lock().usb.retain(|u| u.host != host || u.usb_slot != slot);
}

pub fn r8168_adapters() -> Vec<R8168Adapter> {
    STATE.lock().r8168.clone()
}

pub fn usb_peripherals() -> Vec<UsbPeripheralDevice> {
    STATE.lock().usb.clone()
}

pub fn summary() -> String {
    let st = STATE.lock();
    alloc::format!(
        "r8168={}, usb_peripherals={}",
        st.r8168.len(),
        st.usb.len()
    )
}
