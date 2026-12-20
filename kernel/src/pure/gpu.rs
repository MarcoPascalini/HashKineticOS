//! Identification and inventory of PCI display-class devices, preferred mode selection,
//! multi-monitor layout helpers, and DRM/KMS GEM dumb buffer management (`ST-GFX-01`).
//! Vendor identification does not bind a driver or claim acceleration.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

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

/// Display mode with integer refresh rate in Hz for safe mode switching.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimedDisplayMode {
    pub mode: DisplayMode,
    pub refresh_hz: u16,
}

impl TimedDisplayMode {
    pub fn is_valid(&self) -> bool {
        self.mode.width > 0
            && self.mode.height > 0
            && self.mode.scale_pct > 0
            && self.refresh_hz > 0
    }
}

/// Safe resolution/refresh-rate switch guard with confirmation timeout.
/// Reverts to the prior confirmed mode if the switch is not confirmed before `deadline_ms`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModeRollbackGuard {
    active: TimedDisplayMode,
    pending_prior: Option<TimedDisplayMode>,
    deadline_ms: u64,
}

impl ModeRollbackGuard {
    pub fn new(initial: TimedDisplayMode) -> Self {
        Self {
            active: initial,
            pending_prior: None,
            deadline_ms: 0,
        }
    }

    pub fn active_mode(&self) -> TimedDisplayMode {
        self.active
    }

    pub fn is_pending(&self) -> bool {
        self.pending_prior.is_some()
    }

    /// Switch to `next` with a confirmation timeout of `timeout_ms` starting at `now_ms`.
    /// Chained unconfirmed switches preserve the last confirmed safe mode as the rollback target.
    pub fn begin_switch(
        &mut self,
        next: TimedDisplayMode,
        now_ms: u64,
        timeout_ms: u64,
    ) -> Result<TimedDisplayMode, DrmError> {
        if !next.is_valid() || timeout_ms == 0 {
            return Err(DrmError::InvalidDimensions);
        }
        let deadline = now_ms.checked_add(timeout_ms).ok_or(DrmError::Overflow)?;
        if self.pending_prior.is_none() {
            self.pending_prior = Some(self.active);
        }
        self.active = next;
        self.deadline_ms = deadline;
        Ok(self.active)
    }

    /// Confirm the pending mode switch, making it the new safe baseline.
    pub fn confirm(&mut self) -> bool {
        if self.pending_prior.take().is_some() {
            self.deadline_ms = 0;
            true
        } else {
            false
        }
    }

    /// Explicitly revert an unconfirmed mode switch back to the prior safe mode.
    pub fn revert(&mut self) -> Option<TimedDisplayMode> {
        let prior = self.pending_prior.take()?;
        self.active = prior;
        self.deadline_ms = 0;
        Some(prior)
    }

    /// Check whether the confirmation timeout has elapsed at `now_ms`; if so, revert.
    pub fn poll_timeout(&mut self, now_ms: u64) -> Option<TimedDisplayMode> {
        if self.pending_prior.is_some() && now_ms >= self.deadline_ms {
            self.revert()
        } else {
            None
        }
    }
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

/// Default 1920x1080@60Hz fallback mode when no display modes are reported.
pub const FALLBACK_MODE_1080P: TimedDisplayMode = TimedDisplayMode {
    mode: DisplayMode { width: 1920, height: 1080, scale_pct: 100 },
    refresh_hz: 60,
};

/// Safe 1280x800@60Hz fallback mode when reported modes are invalid or below 640x480.
pub const FALLBACK_MODE_1280X800: TimedDisplayMode = TimedDisplayMode {
    mode: DisplayMode { width: 1280, height: 800, scale_pct: 100 },
    refresh_hz: 60,
};

/// Select the optimum screen resolution:
/// 1. Prefer the valid EDID-preferred native mode (matched against `available_modes` when non-empty,
///    choosing the highest refresh rate for that native resolution).
/// 2. Otherwise pick the highest valid resolution (>= 640x480) and refresh rate from `available_modes`.
/// 3. Fall back to 1920x1080@60Hz when no modes are available, or 1280x800@60Hz when all reported
///    modes are invalid/too small.
pub fn select_optimum_resolution(
    available_modes: &[TimedDisplayMode],
    edid_preferred: Option<TimedDisplayMode>,
) -> TimedDisplayMode {
    let pixel_key = |m: &TimedDisplayMode| -> (u64, u16) {
        let pixels = u64::from(m.mode.width)
            .checked_mul(u64::from(m.mode.height))
            .unwrap_or(u64::MAX);
        (pixels, m.refresh_hz)
    };

    if let Some(pref) = edid_preferred.filter(|m| m.is_valid() && m.mode.width >= 640 && m.mode.height >= 480) {
        if available_modes.is_empty() {
            return pref;
        }
        if let Some(matched) = available_modes
            .iter()
            .copied()
            .filter(|m| m.is_valid() && m.mode.width == pref.mode.width && m.mode.height == pref.mode.height)
            .max_by_key(|m| m.refresh_hz)
        {
            return matched;
        }
    }

    if let Some(best) = available_modes
        .iter()
        .copied()
        .filter(|m| m.is_valid() && m.mode.width >= 640 && m.mode.height >= 480)
        .max_by_key(pixel_key)
    {
        return best;
    }

    if available_modes.is_empty() {
        FALLBACK_MODE_1080P
    } else {
        FALLBACK_MODE_1280X800
    }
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

// ---------------------------------------------------------------------------
// ST-GFX-01: DRM/KMS GEM Dumb Buffer Management
// ---------------------------------------------------------------------------

/// Default per-client maximum number of simultaneously allocated dumb buffers.
pub const DEFAULT_MAX_BUFFERS_PER_CLIENT: usize = 32;
/// Default per-client maximum total dumb buffer memory (64 MiB).
pub const DEFAULT_MAX_BYTES_PER_CLIENT: u64 = 64 * 1024 * 1024;

const DUMB_STRIDE_ALIGN: u64 = 64;
const DUMB_PAGE_SIZE: u64 = 4096;

/// Opaque GEM buffer object handle scoped to a DRM device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GemHandle(pub u32);

/// Errors returned by DRM/KMS dumb buffer operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrmError {
    InvalidDimensions,
    UnsupportedBpp,
    Overflow,
    QuotaExceeded,
    NotFound,
    PermissionDenied,
    Busy,
    InvalidFramebuffer,
}

/// Metadata for a GEM dumb buffer allocated for scanout or software rendering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DumbBuffer {
    pub handle: GemHandle,
    pub client_id: u32,
    pub width: u32,
    pub height: u32,
    pub bpp: u32,
    pub pitch: u32,
    pub size: u64,
    pub mmap_offset: u64,
    pub mapped: bool,
    pub fb_id: Option<u32>,
}

/// Pure DRM/KMS device state managing GEM dumb buffers, framebuffers, and CRTC page flips.
#[derive(Clone, Debug)]
pub struct DrmDevice {
    max_buffers_per_client: usize,
    max_bytes_per_client: u64,
    next_handle: u32,
    next_fb_id: u32,
    next_mmap_offset: u64,
    buffers: BTreeMap<GemHandle, DumbBuffer>,
    fb_to_handle: BTreeMap<u32, GemHandle>,
    crtc_active_fb: BTreeMap<u32, u32>,
    crtc_flip_seq: BTreeMap<u32, u64>,
    client_usage: BTreeMap<u32, (usize, u64)>,
}

impl Default for DrmDevice {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_BUFFERS_PER_CLIENT, DEFAULT_MAX_BYTES_PER_CLIENT)
    }
}

impl DrmDevice {
    /// Create a new DRM device with explicit per-client buffer count and byte quotas.
    pub fn new(max_buffers_per_client: usize, max_bytes_per_client: u64) -> Self {
        Self {
            max_buffers_per_client,
            max_bytes_per_client,
            next_handle: 1,
            next_fb_id: 1,
            next_mmap_offset: DUMB_PAGE_SIZE,
            buffers: BTreeMap::new(),
            fb_to_handle: BTreeMap::new(),
            crtc_active_fb: BTreeMap::new(),
            crtc_flip_seq: BTreeMap::new(),
            client_usage: BTreeMap::new(),
        }
    }

    /// Compute 64-byte aligned pitch and page-aligned total size with checked arithmetic.
    pub fn compute_dumb_layout(width: u32, height: u32, bpp: u32) -> Result<(u32, u64), DrmError> {
        if width == 0 || height == 0 {
            return Err(DrmError::InvalidDimensions);
        }
        let bytes_per_pixel: u64 = match bpp {
            16 => 2,
            24 => 3,
            32 => 4,
            _ => return Err(DrmError::UnsupportedBpp),
        };
        let raw_stride = (width as u64)
            .checked_mul(bytes_per_pixel)
            .ok_or(DrmError::Overflow)?;
        let aligned_stride = raw_stride
            .checked_add(DUMB_STRIDE_ALIGN - 1)
            .ok_or(DrmError::Overflow)?
            & !(DUMB_STRIDE_ALIGN - 1);
        let pitch = u32::try_from(aligned_stride).map_err(|_| DrmError::Overflow)?;
        let raw_size = aligned_stride
            .checked_mul(height as u64)
            .ok_or(DrmError::Overflow)?;
        let aligned_size = raw_size
            .checked_add(DUMB_PAGE_SIZE - 1)
            .ok_or(DrmError::Overflow)?
            & !(DUMB_PAGE_SIZE - 1);
        Ok((pitch, aligned_size))
    }

    /// Allocate a new GEM dumb buffer for `client_id`, enforcing checked layout and quotas.
    pub fn create_dumb(
        &mut self,
        client_id: u32,
        width: u32,
        height: u32,
        bpp: u32,
    ) -> Result<DumbBuffer, DrmError> {
        let (pitch, size) = Self::compute_dumb_layout(width, height, bpp)?;
        let (cur_count, cur_bytes) = self.client_usage.get(&client_id).copied().unwrap_or((0, 0));
        let new_count = cur_count.checked_add(1).ok_or(DrmError::Overflow)?;
        let new_bytes = cur_bytes.checked_add(size).ok_or(DrmError::Overflow)?;
        if new_count > self.max_buffers_per_client || new_bytes > self.max_bytes_per_client {
            return Err(DrmError::QuotaExceeded);
        }

        let handle_id = self.next_handle;
        self.next_handle = self.next_handle.checked_add(1).ok_or(DrmError::Overflow)?;
        let mmap_offset = self.next_mmap_offset;
        self.next_mmap_offset = self
            .next_mmap_offset
            .checked_add(size)
            .ok_or(DrmError::Overflow)?;

        let handle = GemHandle(handle_id);
        let buf = DumbBuffer {
            handle,
            client_id,
            width,
            height,
            bpp,
            pitch,
            size,
            mmap_offset,
            mapped: false,
            fb_id: None,
        };
        self.buffers.insert(handle, buf);
        self.client_usage.insert(client_id, (new_count, new_bytes));
        Ok(buf)
    }

    /// Prepare a dumb buffer for userspace mmap and return its fake mmap offset.
    pub fn map_dumb(&mut self, client_id: u32, handle: GemHandle) -> Result<u64, DrmError> {
        let buf = self.buffers.get_mut(&handle).ok_or(DrmError::NotFound)?;
        if buf.client_id != client_id {
            return Err(DrmError::PermissionDenied);
        }
        buf.mapped = true;
        Ok(buf.mmap_offset)
    }

    /// Register a KMS framebuffer object backed by `handle` and return its `fb_id`.
    pub fn add_fb(&mut self, client_id: u32, handle: GemHandle) -> Result<u32, DrmError> {
        let buf = self.buffers.get_mut(&handle).ok_or(DrmError::NotFound)?;
        if buf.client_id != client_id {
            return Err(DrmError::PermissionDenied);
        }
        if let Some(existing) = buf.fb_id {
            return Ok(existing);
        }
        let fb_id = self.next_fb_id;
        self.next_fb_id = self.next_fb_id.checked_add(1).ok_or(DrmError::Overflow)?;
        buf.fb_id = Some(fb_id);
        self.fb_to_handle.insert(fb_id, handle);
        Ok(fb_id)
    }

    /// Flip `crtc_id` to scan out `fb_id`, returning the new monotonic flip sequence number.
    pub fn page_flip(&mut self, client_id: u32, crtc_id: u32, fb_id: u32) -> Result<u64, DrmError> {
        let handle = *self
            .fb_to_handle
            .get(&fb_id)
            .ok_or(DrmError::InvalidFramebuffer)?;
        let buf = self.buffers.get(&handle).ok_or(DrmError::NotFound)?;
        if buf.client_id != client_id {
            return Err(DrmError::PermissionDenied);
        }
        let next_seq = self
            .crtc_flip_seq
            .get(&crtc_id)
            .copied()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or(DrmError::Overflow)?;
        self.crtc_active_fb.insert(crtc_id, fb_id);
        self.crtc_flip_seq.insert(crtc_id, next_seq);
        Ok(next_seq)
    }

    /// Destroy a dumb buffer owned by `client_id` and release its quota.
    /// Fails with `DrmError::Busy` if the buffer is currently being scanned out on any CRTC.
    pub fn destroy_dumb(&mut self, client_id: u32, handle: GemHandle) -> Result<(), DrmError> {
        let buf = self.buffers.get(&handle).ok_or(DrmError::NotFound)?;
        if buf.client_id != client_id {
            return Err(DrmError::PermissionDenied);
        }
        if let Some(fb_id) = buf.fb_id {
            if self.crtc_active_fb.values().any(|&active| active == fb_id) {
                return Err(DrmError::Busy);
            }
        }
        let removed = self.buffers.remove(&handle).ok_or(DrmError::NotFound)?;
        if let Some(fb_id) = removed.fb_id {
            self.fb_to_handle.remove(&fb_id);
        }
        if let Some((count, bytes)) = self.client_usage.get_mut(&client_id) {
            *count = count.saturating_sub(1);
            *bytes = bytes.saturating_sub(removed.size);
            if *count == 0 {
                self.client_usage.remove(&client_id);
            }
        }
        Ok(())
    }

    /// Look up a dumb buffer by handle.
    pub fn get_dumb(&self, handle: GemHandle) -> Option<&DumbBuffer> {
        self.buffers.get(&handle)
    }

    /// Return the currently active `fb_id` on `crtc_id`, if any.
    pub fn active_fb(&self, crtc_id: u32) -> Option<u32> {
        self.crtc_active_fb.get(&crtc_id).copied()
    }

    /// Return `(buffer_count, total_bytes)` currently charged to `client_id`.
    pub fn client_usage(&self, client_id: u32) -> (usize, u64) {
        self.client_usage.get(&client_id).copied().unwrap_or((0, 0))
    }
}

// ---------------------------------------------------------------------------
// VirtIO-GPU / VMSVGA 2D Blit Batching
// ---------------------------------------------------------------------------

/// Default maximum number of coalesced dirty rectangles retained per frame.
pub const DEFAULT_MAX_DIRTY_RECTS: usize = 16;

/// 2D framebuffer dirty rectangle in pixel coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blit2dRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Blit2dRect {
    pub const fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }

    /// Clip this rectangle to `(0..max_w, 0..max_h)`, returning `None` if empty.
    pub fn clip(&self, max_w: u32, max_h: u32) -> Option<Self> {
        if self.is_empty() || self.x >= max_w || self.y >= max_h {
            return None;
        }
        let x1 = u64::from(self.x).checked_add(u64::from(self.width))?.min(u64::from(max_w));
        let y1 = u64::from(self.y).checked_add(u64::from(self.height))?.min(u64::from(max_h));
        let w = u32::try_from(x1.checked_sub(u64::from(self.x))?).ok()?;
        let h = u32::try_from(y1.checked_sub(u64::from(self.y))?).ok()?;
        if w == 0 || h == 0 { None } else { Some(Self { x: self.x, y: self.y, width: w, height: h }) }
    }

    /// True if `self` and `other` overlap or share an edge (suitable for 2D blit coalescing).
    pub fn intersects_or_adjacent(&self, other: &Self) -> bool {
        let (Some(ax1), Some(ay1), Some(bx1), Some(by1)) = (
            u64::from(self.x).checked_add(u64::from(self.width)),
            u64::from(self.y).checked_add(u64::from(self.height)),
            u64::from(other.x).checked_add(u64::from(other.width)),
            u64::from(other.y).checked_add(u64::from(other.height)),
        ) else {
            return false;
        };
        u64::from(self.x) <= bx1
            && u64::from(other.x) <= ax1
            && u64::from(self.y) <= by1
            && u64::from(other.y) <= ay1
    }

    /// Return the tight bounding box covering both `self` and `other`.
    pub fn union(&self, other: &Self) -> Option<Self> {
        let x0 = self.x.min(other.x);
        let y0 = self.y.min(other.y);
        let ax1 = u64::from(self.x).checked_add(u64::from(self.width))?;
        let ay1 = u64::from(self.y).checked_add(u64::from(self.height))?;
        let bx1 = u64::from(other.x).checked_add(u64::from(other.width))?;
        let by1 = u64::from(other.y).checked_add(u64::from(other.height))?;
        let w = u32::try_from(ax1.max(bx1).checked_sub(u64::from(x0))?).ok()?;
        let h = u32::try_from(ay1.max(by1).checked_sub(u64::from(y0))?).ok()?;
        Some(Self { x: x0, y: y0, width: w, height: h })
    }
}

/// 2D display command emitted for VirtIO-GPU / VMSVGA host scanout updates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VirtGpu2dCommand {
    TransferToHost2d { resource_id: u32, rect: Blit2dRect, offset: u64 },
    ResourceFlush { resource_id: u32, rect: Blit2dRect },
}

/// Bounded dirty-rect coalescer and 2D transfer/flush command queue for VirtIO-GPU / VMSVGA.
#[derive(Clone, Debug)]
pub struct VirtGpu2dQueue {
    fb_width: u32,
    fb_height: u32,
    stride_bytes: u32,
    bpp_bytes: u32,
    max_rects: usize,
    dirty: Vec<Blit2dRect>,
    frame_seq: u64,
}

impl VirtGpu2dQueue {
    pub fn new(fb_width: u32, fb_height: u32, bpp: u32, max_rects: usize) -> Result<Self, DrmError> {
        if fb_width == 0 || fb_height == 0 || max_rects == 0 {
            return Err(DrmError::InvalidDimensions);
        }
        let bpp_bytes: u32 = match bpp {
            16 => 2,
            24 => 3,
            32 => 4,
            _ => return Err(DrmError::UnsupportedBpp),
        };
        let stride_bytes = fb_width.checked_mul(bpp_bytes).ok_or(DrmError::Overflow)?;
        Ok(Self {
            fb_width,
            fb_height,
            stride_bytes,
            bpp_bytes,
            max_rects,
            dirty: Vec::new(),
            frame_seq: 0,
        })
    }

    /// Record a dirty rectangle, clipping to framebuffer bounds and coalescing overlapping/adjacent regions.
    pub fn mark_dirty(&mut self, rect: Blit2dRect) -> bool {
        let Some(mut cur) = rect.clip(self.fb_width, self.fb_height) else {
            return false;
        };
        let mut merged = true;
        while merged {
            merged = false;
            let mut i = 0;
            while i < self.dirty.len() {
                if cur.intersects_or_adjacent(&self.dirty[i]) {
                    if let Some(u) = cur.union(&self.dirty[i]) {
                        cur = u;
                        self.dirty.swap_remove(i);
                        merged = true;
                        continue;
                    }
                }
                i += 1;
            }
        }
        if self.dirty.len() >= self.max_rects {
            for r in self.dirty.drain(..) {
                if let Some(u) = cur.union(&r) {
                    cur = u;
                }
            }
        }
        self.dirty.push(cur);
        true
    }

    pub fn pending_rects(&self) -> &[Blit2dRect] {
        &self.dirty
    }

    pub fn frame_seq(&self) -> u64 {
        self.frame_seq
    }

    /// Drain all queued dirty rectangles into paired `TransferToHost2d` + `ResourceFlush` commands.
    pub fn drain_commands(&mut self, resource_id: u32) -> Result<Vec<VirtGpu2dCommand>, DrmError> {
        if self.dirty.is_empty() {
            return Ok(Vec::new());
        }
        let next_seq = self.frame_seq.checked_add(1).ok_or(DrmError::Overflow)?;
        let mut cmds = Vec::with_capacity(self.dirty.len().saturating_mul(2));
        for &rect in &self.dirty {
            let row_off = u64::from(rect.y)
                .checked_mul(u64::from(self.stride_bytes))
                .ok_or(DrmError::Overflow)?;
            let col_off = u64::from(rect.x)
                .checked_mul(u64::from(self.bpp_bytes))
                .ok_or(DrmError::Overflow)?;
            let offset = row_off.checked_add(col_off).ok_or(DrmError::Overflow)?;
            cmds.push(VirtGpu2dCommand::TransferToHost2d { resource_id, rect, offset });
            cmds.push(VirtGpu2dCommand::ResourceFlush { resource_id, rect });
        }
        self.dirty.clear();
        self.frame_seq = next_seq;
        Ok(cmds)
    }
}

// ---------------------------------------------------------------------------
// HKUX-02-01: Compositor Capability Inspection & Honest Backend Probing
// ---------------------------------------------------------------------------

/// Active presentation backend selected by the compositor probe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompositorBackend {
    Unavailable,
    SoftwareFb,
    VirtioGpu2d,
    VirtioGpuVirgl,
    HardwareKms,
}

/// Truthful capability availability report (never claims acceleration without bound HW support).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapabilityStatus {
    Supported,
    EmulatedSoftware,
    Unavailable { reason: &'static str },
}

impl CapabilityStatus {
    pub const fn is_supported(self) -> bool {
        matches!(self, Self::Supported)
    }
}

/// Safe baseline visual profile recommended from probed compositor & machine capabilities.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SafeVisualProfile {
    UltraLegacy,
    Classic,
    Balanced,
    Premium,
    Cinematic,
}

/// Structured compositor capability probe returned to shell, settings, and QA harnesses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompositorCaps {
    pub backend: CompositorBackend,
    pub adapter_name: &'static str,
    pub binding: DisplayBindingState,
    pub hw_accelerated_2d: CapabilityStatus,
    pub hw_accelerated_3d: CapabilityStatus,
    pub vsync: CapabilityStatus,
    pub hdr: CapabilityStatus,
    pub partial_present: bool,
    pub hardware_cursor: bool,
    pub max_surface_width: u32,
    pub max_surface_height: u32,
    pub max_outputs: u8,
    pub vram_mb: u32,
    pub recommended_profile: SafeVisualProfile,
}

impl CompositorCaps {
    /// Probe compositor capabilities from an optional PCI display entry, linear framebuffer state,
    /// and system resources. Never reports HW acceleration for `DetectedOnly` or software paths.
    pub fn probe(
        entry: Option<DisplayInventoryEntry>,
        has_linear_fb: bool,
        fb_width: u32,
        fb_height: u32,
        vram_mb: u32,
        ram_mb: u64,
        cpu_cores: u8,
    ) -> Self {
        let valid_fb = has_linear_fb && fb_width > 0 && fb_height > 0;
        let Some(inv) = entry else {
            if !valid_fb {
                return Self {
                    backend: CompositorBackend::Unavailable,
                    adapter_name: "none",
                    binding: DisplayBindingState::DetectedOnly,
                    hw_accelerated_2d: CapabilityStatus::Unavailable { reason: "no display adapter or framebuffer" },
                    hw_accelerated_3d: CapabilityStatus::Unavailable { reason: "no display adapter or framebuffer" },
                    vsync: CapabilityStatus::Unavailable { reason: "no display output" },
                    hdr: CapabilityStatus::Unavailable { reason: "no display output" },
                    partial_present: false,
                    hardware_cursor: false,
                    max_surface_width: 0,
                    max_surface_height: 0,
                    max_outputs: 0,
                    vram_mb: 0,
                    recommended_profile: SafeVisualProfile::UltraLegacy,
                };
            }
            return Self::software_fb("uefi-bios-linear-fb", DisplayBindingState::DetectedOnly, fb_width, fb_height, ram_mb, cpu_cores);
        };

        match inv.state {
            DisplayBindingState::Accelerated { .. } => {
                let is_virtio = inv.device_family == "virtio-gpu";
                let backend = if is_virtio { CompositorBackend::VirtioGpuVirgl } else { CompositorBackend::HardwareKms };
                let profile = if ram_mb >= 8192 && cpu_cores >= 4 && vram_mb >= 512 {
                    SafeVisualProfile::Cinematic
                } else if ram_mb >= 4096 && vram_mb >= 128 {
                    SafeVisualProfile::Premium
                } else {
                    SafeVisualProfile::Balanced
                };
                Self {
                    backend,
                    adapter_name: inv.device_family,
                    binding: inv.state,
                    hw_accelerated_2d: CapabilityStatus::Supported,
                    hw_accelerated_3d: CapabilityStatus::Supported,
                    vsync: CapabilityStatus::Supported,
                    hdr: CapabilityStatus::Unavailable { reason: "SDR 8-bit scanout pipeline" },
                    partial_present: true,
                    hardware_cursor: true,
                    max_surface_width: fb_width.max(7680),
                    max_surface_height: fb_height.max(4320),
                    max_outputs: 4,
                    vram_mb,
                    recommended_profile: profile,
                }
            }
            DisplayBindingState::DriverBound { .. } if inv.device_family == "virtio-gpu" => {
                let profile = if ram_mb <= 1024 || cpu_cores <= 1 {
                    SafeVisualProfile::UltraLegacy
                } else if ram_mb <= 2048 || cpu_cores <= 2 {
                    SafeVisualProfile::Classic
                } else {
                    SafeVisualProfile::Balanced
                };
                Self {
                    backend: CompositorBackend::VirtioGpu2d,
                    adapter_name: inv.device_family,
                    binding: inv.state,
                    hw_accelerated_2d: CapabilityStatus::Supported,
                    hw_accelerated_3d: CapabilityStatus::Unavailable { reason: "virtio-gpu 2D mode; VirGL not active" },
                    vsync: CapabilityStatus::Unavailable { reason: "virtio-gpu 2D flush is host-paced" },
                    hdr: CapabilityStatus::Unavailable { reason: "SDR 8-bit scanout pipeline" },
                    partial_present: true,
                    hardware_cursor: true,
                    max_surface_width: fb_width.max(4096),
                    max_surface_height: fb_height.max(2160),
                    max_outputs: 2,
                    vram_mb,
                    recommended_profile: profile,
                }
            }
            DisplayBindingState::DriverBound { .. } | DisplayBindingState::DetectedOnly => {
                if valid_fb {
                    Self::software_fb(inv.device_family, inv.state, fb_width, fb_height, ram_mb, cpu_cores)
                } else {
                    Self {
                        backend: CompositorBackend::Unavailable,
                        adapter_name: inv.device_family,
                        binding: inv.state,
                        hw_accelerated_2d: CapabilityStatus::Unavailable { reason: "adapter detected without active scanout" },
                        hw_accelerated_3d: CapabilityStatus::Unavailable { reason: "no bound 3D driver" },
                        vsync: CapabilityStatus::Unavailable { reason: "no active scanout" },
                        hdr: CapabilityStatus::Unavailable { reason: "no active scanout" },
                        partial_present: false,
                        hardware_cursor: false,
                        max_surface_width: 0,
                        max_surface_height: 0,
                        max_outputs: 0,
                        vram_mb: 0,
                        recommended_profile: SafeVisualProfile::UltraLegacy,
                    }
                }
            }
        }
    }

    fn software_fb(
        adapter_name: &'static str,
        binding: DisplayBindingState,
        fb_width: u32,
        fb_height: u32,
        ram_mb: u64,
        cpu_cores: u8,
    ) -> Self {
        let profile = if ram_mb <= 1024 || cpu_cores <= 1 {
            SafeVisualProfile::UltraLegacy
        } else if ram_mb <= 2048 || cpu_cores <= 2 {
            SafeVisualProfile::Classic
        } else {
            SafeVisualProfile::Balanced
        };
        Self {
            backend: CompositorBackend::SoftwareFb,
            adapter_name,
            binding,
            hw_accelerated_2d: CapabilityStatus::EmulatedSoftware,
            hw_accelerated_3d: CapabilityStatus::Unavailable { reason: "software linear framebuffer" },
            vsync: CapabilityStatus::Unavailable { reason: "linear framebuffer lacks vblank IRQ" },
            hdr: CapabilityStatus::Unavailable { reason: "SDR 8-bit linear framebuffer" },
            partial_present: true,
            hardware_cursor: false,
            max_surface_width: fb_width,
            max_surface_height: fb_height,
            max_outputs: 1,
            vram_mb: 0,
            recommended_profile: profile,
        }
    }

    pub const fn is_usable(&self) -> bool {
        !matches!(self.backend, CompositorBackend::Unavailable)
    }

    pub const fn supports_hw_accel(&self) -> bool {
        self.hw_accelerated_3d.is_supported()
    }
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

    #[test]
    fn drm_dumb_buffer_lifecycle_and_page_flip() {
        let mut dev = DrmDevice::default();
        let b1 = dev.create_dumb(1, 640, 480, 32).unwrap();
        assert_eq!(b1.pitch, 640 * 4);
        assert_eq!(b1.size, 640 * 4 * 480);
        assert!(!b1.mapped);

        let off = dev.map_dumb(1, b1.handle).unwrap();
        assert_eq!(off, b1.mmap_offset);
        assert!(dev.get_dumb(b1.handle).unwrap().mapped);

        let fb1 = dev.add_fb(1, b1.handle).unwrap();
        assert_eq!(dev.add_fb(1, b1.handle).unwrap(), fb1);
        assert_eq!(dev.page_flip(1, 0, fb1).unwrap(), 1);
        assert_eq!(dev.active_fb(0), Some(fb1));

        // Active scanout buffer cannot be destroyed while in use.
        assert_eq!(dev.destroy_dumb(1, b1.handle), Err(DrmError::Busy));

        // Flip to a second buffer, then destroy the first.
        let b2 = dev.create_dumb(1, 640, 480, 32).unwrap();
        let fb2 = dev.add_fb(1, b2.handle).unwrap();
        assert_eq!(dev.page_flip(1, 0, fb2).unwrap(), 2);
        assert_eq!(dev.active_fb(0), Some(fb2));
        dev.destroy_dumb(1, b1.handle).unwrap();
        assert!(dev.get_dumb(b1.handle).is_none());
        assert_eq!(dev.client_usage(1), (1, b2.size));
    }

    #[test]
    fn drm_dumb_layout_rejects_invalid_and_overflow() {
        assert_eq!(DrmDevice::compute_dumb_layout(0, 480, 32), Err(DrmError::InvalidDimensions));
        assert_eq!(DrmDevice::compute_dumb_layout(640, 0, 32), Err(DrmError::InvalidDimensions));
        assert_eq!(DrmDevice::compute_dumb_layout(640, 480, 8), Err(DrmError::UnsupportedBpp));
        // Width * 4 overflows u32 pitch.
        assert_eq!(DrmDevice::compute_dumb_layout(u32::MAX, 1, 32), Err(DrmError::Overflow));
        // Pitch fits in u32 but stride * height overflows u64 when aligned.
        assert_eq!(DrmDevice::compute_dumb_layout(1 << 30, 1, 32), Err(DrmError::Overflow));
    }

    #[test]
    fn drm_dumb_enforces_per_client_quota_and_isolation() {
        let mut dev = DrmDevice::new(2, 4096 * 4);
        let b1 = dev.create_dumb(10, 16, 16, 32).unwrap(); // 64 * 16 = 1024 -> 4096 aligned
        let b2 = dev.create_dumb(10, 16, 16, 32).unwrap();
        assert_eq!(dev.client_usage(10), (2, 8192));

        // Third buffer exceeds count quota (2).
        assert_eq!(dev.create_dumb(10, 16, 16, 32), Err(DrmError::QuotaExceeded));

        // Different client has independent quota.
        let other = dev.create_dumb(20, 16, 16, 32).unwrap();
        assert_eq!(dev.map_dumb(10, other.handle), Err(DrmError::PermissionDenied));
        assert_eq!(dev.add_fb(10, other.handle), Err(DrmError::PermissionDenied));
        assert_eq!(dev.destroy_dumb(10, other.handle), Err(DrmError::PermissionDenied));

        // Byte quota exceeded for client 20 (already at 4096, limit 16384; request > 12288).
        assert_eq!(dev.create_dumb(20, 64, 64, 32), Err(DrmError::QuotaExceeded));

        // Destroying frees quota for client 10.
        dev.destroy_dumb(10, b1.handle).unwrap();
        dev.destroy_dumb(10, b2.handle).unwrap();
        assert_eq!(dev.client_usage(10), (0, 0));
        assert!(dev.create_dumb(10, 16, 16, 32).is_ok());
    }

    #[test]
    fn mode_rollback_guard_reverts_on_timeout_and_preserves_confirmed_baseline() {
        let safe = TimedDisplayMode {
            mode: DisplayMode { width: 1920, height: 1080, scale_pct: 100 },
            refresh_hz: 60,
        };
        let high = TimedDisplayMode {
            mode: DisplayMode { width: 2560, height: 1440, scale_pct: 125 },
            refresh_hz: 120,
        };
        let ultra = TimedDisplayMode {
            mode: DisplayMode { width: 3840, height: 2160, scale_pct: 150 },
            refresh_hz: 60,
        };
        let mut guard = ModeRollbackGuard::new(safe);
        assert!(!guard.is_pending());

        // Reject invalid mode or zero timeout or timestamp overflow.
        let bad = TimedDisplayMode { mode: DisplayMode { width: 0, height: 1080, scale_pct: 100 }, refresh_hz: 60 };
        assert_eq!(guard.begin_switch(bad, 100, 15_000), Err(DrmError::InvalidDimensions));
        assert_eq!(guard.begin_switch(high, 100, 0), Err(DrmError::InvalidDimensions));
        assert_eq!(guard.begin_switch(high, u64::MAX, 1), Err(DrmError::Overflow));

        // Unconfirmed switch reverts at deadline.
        assert_eq!(guard.begin_switch(high, 1_000, 15_000), Ok(high));
        assert!(guard.is_pending());
        assert_eq!(guard.poll_timeout(15_999), None);
        assert_eq!(guard.poll_timeout(16_000), Some(safe));
        assert_eq!(guard.active_mode(), safe);
        assert!(!guard.is_pending());

        // Chained unconfirmed switches still revert to the last confirmed safe mode.
        assert_eq!(guard.begin_switch(high, 20_000, 10_000), Ok(high));
        assert_eq!(guard.begin_switch(ultra, 25_000, 10_000), Ok(ultra));
        assert_eq!(guard.revert(), Some(safe));
        assert_eq!(guard.active_mode(), safe);

        // Confirmed switch becomes the new baseline.
        assert_eq!(guard.begin_switch(high, 40_000, 10_000), Ok(high));
        assert!(guard.confirm());
        assert!(!guard.is_pending());
        assert_eq!(guard.poll_timeout(99_999), None);
        assert_eq!(guard.active_mode(), high);
    }

    #[test]
    fn select_optimum_resolution_prefers_edid_then_highest_then_fallbacks() {
        let fhd60 = TimedDisplayMode {
            mode: DisplayMode { width: 1920, height: 1080, scale_pct: 100 },
            refresh_hz: 60,
        };
        let fhd144 = TimedDisplayMode {
            mode: DisplayMode { width: 1920, height: 1080, scale_pct: 100 },
            refresh_hz: 144,
        };
        let qhd60 = TimedDisplayMode {
            mode: DisplayMode { width: 2560, height: 1440, scale_pct: 125 },
            refresh_hz: 60,
        };
        let qhd120 = TimedDisplayMode {
            mode: DisplayMode { width: 2560, height: 1440, scale_pct: 125 },
            refresh_hz: 120,
        };

        // 1. EDID preferred native mode matched in available_modes picks highest refresh for that resolution.
        assert_eq!(
            select_optimum_resolution(&[fhd60, fhd144, qhd120], Some(fhd60)),
            fhd144
        );

        // 2. Without EDID (or unsupported EDID), picks highest valid resolution and refresh rate.
        assert_eq!(select_optimum_resolution(&[fhd144, qhd60, qhd120], None), qhd120);

        // 3. Empty available_modes with valid EDID returns EDID; without EDID falls back to 1920x1080.
        assert_eq!(select_optimum_resolution(&[], Some(qhd60)), qhd60);
        assert_eq!(select_optimum_resolution(&[], None), FALLBACK_MODE_1080P);

        // 4. All-invalid or sub-VGA available_modes falls back to 1280x800.
        let invalid = TimedDisplayMode {
            mode: DisplayMode { width: 320, height: 200, scale_pct: 100 },
            refresh_hz: 60,
        };
        assert_eq!(select_optimum_resolution(&[invalid], None), FALLBACK_MODE_1280X800);
    }

    #[test]
    fn virtgpu_2d_queue_coalesces_bounds_and_emits_flush_commands() {
        let mut q = VirtGpu2dQueue::new(1920, 1080, 32, 2).unwrap();
        // Empty or out-of-bounds rects are ignored.
        assert!(!q.mark_dirty(Blit2dRect { x: 0, y: 0, width: 0, height: 10 }));
        assert!(!q.mark_dirty(Blit2dRect { x: 1920, y: 0, width: 10, height: 10 }));

        // Overlapping/adjacent rects coalesce into one union rect.
        assert!(q.mark_dirty(Blit2dRect { x: 10, y: 20, width: 30, height: 40 }));
        assert!(q.mark_dirty(Blit2dRect { x: 40, y: 20, width: 20, height: 40 }));
        assert_eq!(q.pending_rects(), &[Blit2dRect { x: 10, y: 20, width: 50, height: 40 }]);

        // Disjoint rect stays separate while within max_rects (2), then 3rd collapses to bounding box.
        assert!(q.mark_dirty(Blit2dRect { x: 200, y: 100, width: 50, height: 50 }));
        assert_eq!(q.pending_rects().len(), 2);
        assert!(q.mark_dirty(Blit2dRect { x: 1900, y: 1060, width: 100, height: 100 }));
        assert_eq!(
            q.pending_rects(),
            &[Blit2dRect { x: 10, y: 20, width: 1910, height: 1060 }]
        );

        // Drain emits TransferToHost2d (checked byte offset) + ResourceFlush and advances frame_seq.
        let cmds = q.drain_commands(7).unwrap();
        let expected_rect = Blit2dRect { x: 10, y: 20, width: 1910, height: 1060 };
        let expected_offset = (20u64 * 1920 + 10) * 4;
        assert_eq!(
            cmds,
            alloc::vec![
                VirtGpu2dCommand::TransferToHost2d { resource_id: 7, rect: expected_rect, offset: expected_offset },
                VirtGpu2dCommand::ResourceFlush { resource_id: 7, rect: expected_rect },
            ]
        );
        assert!(q.pending_rects().is_empty());
        assert_eq!(q.frame_seq(), 1);
    }

    #[test]
    fn compositor_caps_probe_honest_backends_and_profiles() {
        // 1. No adapter and no framebuffer -> Unavailable with honest reasons.
        let none = CompositorCaps::probe(None, false, 0, 0, 0, 512, 1);
        assert_eq!(none.backend, CompositorBackend::Unavailable);
        assert!(!none.is_usable());
        assert!(!none.supports_hw_accel());
        assert_eq!(none.recommended_profile, SafeVisualProfile::UltraLegacy);

        // 2. DetectedOnly NVIDIA GPU with linear FB must NOT claim HW acceleration.
        let nv_info = DisplayAdapterInfo {
            bus: 1, device: 0, function: 0,
            vendor_id: 0x10de, device_id: 0x2684,
            subsys_vendor_id: 0, subsys_device_id: 0,
            class: 0x03, subclass: 0x00, prog_if: 0x00,
        };
        let nv_inv = classify_display_adapter(nv_info).unwrap();
        let sw = CompositorCaps::probe(Some(nv_inv), true, 1920, 1080, 0, 4096, 4);
        assert_eq!(sw.backend, CompositorBackend::SoftwareFb);
        assert!(sw.is_usable());
        assert!(!sw.supports_hw_accel());
        assert_eq!(sw.hw_accelerated_2d, CapabilityStatus::EmulatedSoftware);
        assert!(matches!(sw.hw_accelerated_3d, CapabilityStatus::Unavailable { .. }));
        assert_eq!(sw.recommended_profile, SafeVisualProfile::Balanced);

        // 3. Bound VirtIO-GPU 2D reports 2D support and honest 3D unavailability.
        let vio_info = DisplayAdapterInfo {
            bus: 0, device: 2, function: 0,
            vendor_id: 0x1af4, device_id: 0x1050,
            subsys_vendor_id: 0x1af4, subsys_device_id: 0x1100,
            class: 0x03, subclass: 0x00, prog_if: 0x00,
        };
        let mut vio_inv = classify_display_adapter(vio_info).unwrap();
        vio_inv.state = DisplayBindingState::DriverBound { driver: "virtio-gpu" };
        let v2d = CompositorCaps::probe(Some(vio_inv), true, 1280, 800, 64, 512, 1);
        assert_eq!(v2d.backend, CompositorBackend::VirtioGpu2d);
        assert_eq!(v2d.hw_accelerated_2d, CapabilityStatus::Supported);
        assert!(!v2d.supports_hw_accel());
        assert_eq!(v2d.recommended_profile, SafeVisualProfile::UltraLegacy);

        // 4. Accelerated VirGL reports 3D acceleration and Premium/Cinematic profile on strong hardware.
        vio_inv.state = DisplayBindingState::Accelerated { driver: "virtio-gpu", api: "virgl" };
        let virgl = CompositorCaps::probe(Some(vio_inv), true, 1920, 1080, 1024, 16384, 8);
        assert_eq!(virgl.backend, CompositorBackend::VirtioGpuVirgl);
        assert!(virgl.supports_hw_accel());
        assert_eq!(virgl.recommended_profile, SafeVisualProfile::Cinematic);
    }
}
