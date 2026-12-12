//! Identification of PCI display-class devices; this does not bind a driver.

/// Return a vendor name only for a PCI display-class function.
pub fn display_vendor(class: u8, vendor: u16) -> Option<&'static str> {
    if class != 0x03 { return None; }
    Some(match vendor {
        0x10de => "NVIDIA",
        0x1002 => "AMD",
        0x8086 => "Intel",
        0x1af4 => "VirtIO",
        0x1234 => "QEMU",
        _ => "other",
    })
}

#[cfg(test)]
mod tests {
    use super::display_vendor;

    #[test]
    fn identifies_display_vendors_without_claiming_driver_support() {
        assert_eq!(display_vendor(3, 0x10de), Some("NVIDIA"));
        assert_eq!(display_vendor(3, 0x1002), Some("AMD"));
        assert_eq!(display_vendor(3, 0x8086), Some("Intel"));
        assert_eq!(display_vendor(3, 0xffff), Some("other"));
        assert_eq!(display_vendor(2, 0x10de), None);
    }
}
