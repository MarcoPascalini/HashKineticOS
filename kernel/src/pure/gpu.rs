//! Identification and inventory of PCI display-class devices, preferred mode selection,
//! and multi-monitor layout helpers. Vendor identification does not bind a driver or claim acceleration.

/// Return a vendor name only for a PCI display-class function.
pub fn display_vendor(class: u8, vendor: u16) -> Option<&'static str> {
    if class != 0x03 { return None; }
    Some(match vendor {
        0x10de => "NVIDIA",
        0x1002 => "AMD",
        0x8086 => "Intel",
        0x1af4 => "VirtIO",
        0x1234 => "QEMU",
        0x15ad => "VMware",
        0x80ee => "VirtualBox",
        _ => "other",
    })
}

/// PCI display function identity including topology and subsystem IDs (G05-F).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayAdapterInfo {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
    pub vendor_id: u16,
    pub device_id: u16,
    pub subsys_vendor_id: u16,
    pub subsys_device_id: u16,
    pub class: u8,
    pub subclass: u8,
    pub prog_if: u8,
}

/// Truthful separation of detected vs driver-bound vs accelerated display state (G05-F).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayBindingState {
    DetectedOnly,
    DriverBound { driver: &'static str },
    Accelerated { driver: &'static str, api: &'static str },
}

/// Inventory record for a PCI display-class function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayInventoryEntry {
    pub info: DisplayAdapterInfo,
    pub vendor_name: &'static str,
    pub device_family: &'static str,
    pub state: DisplayBindingState,
}

/// Classify a PCI display-class function with subsystem/topology metadata.
/// Always starts as `DetectedOnly`; callers must explicitly upgrade state after binding/acceleration.
pub fn classify_display_adapter(info: DisplayAdapterInfo) -> Option<DisplayInventoryEntry> {
    let vendor_name = display_vendor(info.class, info.vendor_id)?;
    let device_family = match (info.vendor_id, info.device_id) {
        (0x1af4, 0x1050) => "virtio-gpu",
        (0x1234, 0x1111) => "bochs-dispi",
        (0x15ad, 0x0405) => "vmware-svga2",
        (0x80ee, 0xbeef) => "vbox-vga",
        (0x10de, _) => "nvidia-gpu",
        (0x1002, _) => "amd-gpu",
        (0x8086, _) => "intel-gpu",
        _ => "generic-vga",
    };
    Some(DisplayInventoryEntry {
        info,
        vendor_name,
        device_family,
        state: DisplayBindingState::DetectedOnly,
    })
}

/// Display resolution and integer DPI scaling percentage (M1-C4 / UI-05).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayMode {
    pub width: u32,
    pub height: u32,
    pub scale_pct: u16,
}

/// Preferred live default is 1920x1080 when supported, otherwise a safe auto-detected fallback
/// (largest valid mode >= 640x480, or the first non-zero mode).
pub fn select_preferred_mode(supported: &[DisplayMode]) -> Option<DisplayMode> {
    if let Some(&m) = supported.iter().find(|m| m.width == 1920 && m.height == 1080) {
        return Some(m);
    }
    supported
        .iter()
        .copied()
        .filter(|m| m.width >= 640 && m.height >= 480)
        .max_by_key(|m| (m.width as u64).saturating_mul(m.height as u64))
        .or_else(|| supported.iter().copied().find(|m| m.width > 0 && m.height > 0))
}

/// Multi-monitor virtual desktop rectangle (M1-C4 / UI-05).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonitorRect {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale_pct: u16,
    pub primary: bool,
}

impl MonitorRect {
    pub fn contains(&self, px: i32, py: i32) -> bool {
        let x1 = self.x.saturating_add(self.width as i32);
        let y1 = self.y.saturating_add(self.height as i32);
        px >= self.x && px < x1 && py >= self.y && py < y1
    }
}

/// Return the monitor containing point `(px, py)`, or the primary monitor if outside all bounds.
pub fn monitor_at_point(monitors: &[MonitorRect], px: i32, py: i32) -> Option<MonitorRect> {
    monitors
        .iter()
        .copied()
        .find(|m| m.contains(px, py))
        .or_else(|| monitors.iter().copied().find(|m| m.primary))
        .or_else(|| monitors.first().copied())
}

/// Clamp a window's top-left origin so it remains reachable on its target monitor.
pub fn clamp_window_to_monitors(
    monitors: &[MonitorRect],
    win_x: i32,
    win_y: i32,
    win_w: i32,
    win_h: i32,
) -> (i32, i32) {
    let Some(m) = monitor_at_point(monitors, win_x, win_y) else {
        return (win_x, win_y);
    };
    let max_x = m.x.saturating_add((m.width as i32).saturating_sub(win_w.max(1)).max(0));
    let max_y = m.y.saturating_add((m.height as i32).saturating_sub(win_h.max(1)).max(0));
    (win_x.clamp(m.x, max_x), win_y.clamp(m.y, max_y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_display_vendors_without_claiming_driver_support() {
        assert_eq!(display_vendor(3, 0x10de), Some("NVIDIA"));
        assert_eq!(display_vendor(3, 0x1002), Some("AMD"));
        assert_eq!(display_vendor(3, 0x8086), Some("Intel"));
        assert_eq!(display_vendor(3, 0x15ad), Some("VMware"));
        assert_eq!(display_vendor(3, 0x80ee), Some("VirtualBox"));
        assert_eq!(display_vendor(3, 0xffff), Some("other"));
        assert_eq!(display_vendor(2, 0x10de), None);
    }

    #[test]
    fn classifies_display_adapter_as_detected_only_by_default() {
        let info = DisplayAdapterInfo {
            bus: 0, device: 2, function: 0,
            vendor_id: 0x1af4, device_id: 0x1050,
            subsys_vendor_id: 0x1af4, subsys_device_id: 0x1100,
            class: 0x03, subclass: 0x00, prog_if: 0x00,
        };
        let entry = classify_display_adapter(info).unwrap();
        assert_eq!(entry.vendor_name, "VirtIO");
        assert_eq!(entry.device_family, "virtio-gpu");
        assert_eq!(entry.state, DisplayBindingState::DetectedOnly);
    }

    #[test]
    fn prefers_1920x1080_with_safe_fallback() {
        let modes = [
            DisplayMode { width: 1024, height: 768, scale_pct: 100 },
            DisplayMode { width: 1920, height: 1080, scale_pct: 100 },
            DisplayMode { width: 2560, height: 1440, scale_pct: 125 },
        ];
        assert_eq!(select_preferred_mode(&modes), Some(modes[1]));

        let fallback_modes = [
            DisplayMode { width: 800, height: 600, scale_pct: 100 },
            DisplayMode { width: 1280, height: 720, scale_pct: 100 },
        ];
        assert_eq!(select_preferred_mode(&fallback_modes), Some(fallback_modes[1]));
    }

    #[test]
    fn multi_monitor_lookup_and_window_clamping() {
        let monitors = [
            MonitorRect { id: 0, x: 0, y: 0, width: 1920, height: 1080, scale_pct: 100, primary: true },
            MonitorRect { id: 1, x: 1920, y: 0, width: 1280, height: 720, scale_pct: 100, primary: false },
        ];
        assert_eq!(monitor_at_point(&monitors, 2000, 100).unwrap().id, 1);
        assert_eq!(monitor_at_point(&monitors, -50, -50).unwrap().id, 0);
        assert_eq!(clamp_window_to_monitors(&monitors, 3100, 700, 400, 200), (2800, 520));
    }
}
