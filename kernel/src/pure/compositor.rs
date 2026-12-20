// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Pure compositor contracts for multi-display DPI/rotation transforms (HKUX-02-07),
//! throttled live thumbnails with protected placeholders (HKUX-02-08),
//! per-monitor wallpaper & low-power ambient pause (HKUX-02-09),
//! pixel format / stride / premultiplied alpha / HDR / capture guard (HKUX-02-14),
//! and surface validation, per-app GPU memory quotas & client isolation (HKUX-02-15).
//! Strictly `#![no_std]` + `alloc`, integer-only (no `f32`/`f64`), zero `unsafe`.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

/// Unified error type for pure compositor operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompositorError {
    InvalidDimensions,
    InvalidScale,
    InvalidRefreshRate,
    InvalidStride,
    InvalidFormat,
    BufferTooSmall,
    SurfaceTooLarge,
    Overflow,
    QuotaExceeded,
    DuplicateId,
    NotFound,
    ClientDisconnected,
    OwnershipViolation,
    BufferOwnershipViolation,
    FrameQueueFull,
    UnsupportedHdr,
}

// ============================================================================
// HKUX-02-07: Multi-display, DPI scaling, rotation & coordinate transforms
// ============================================================================

pub const SCALE_100: u16 = 1000;
pub const SCALE_125: u16 = 1250;
pub const SCALE_150: u16 = 1500;
pub const SCALE_200: u16 = 2000;
pub const VALID_SCALES: [u16; 4] = [SCALE_100, SCALE_125, SCALE_150, SCALE_200];
pub const MAX_DISPLAY_OUTPUTS: usize = 16;
pub const MIN_DISPLAY_WIDTH: u32 = 320;
pub const MIN_DISPLAY_HEIGHT: u32 = 200;
pub const MAX_DISPLAY_DIM: u32 = 8192;
pub const MIN_RESCUED_WINDOW_W: i32 = 160;
pub const MIN_RESCUED_WINDOW_H: i32 = 100;

/// Panel clockwise rotation in degrees.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rotation {
    Deg0,
    Deg90,
    Deg180,
    Deg270,
}

impl Rotation {
    pub const fn swaps_axes(self) -> bool {
        matches!(self, Rotation::Deg90 | Rotation::Deg270)
    }
}

/// Signed axis-aligned rectangle in logical desktop space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RectI32 {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl RectI32 {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self { x, y, width, height }
    }

    pub const fn is_valid(&self) -> bool {
        self.width > 0 && self.height > 0
    }

    pub const fn right(&self) -> i64 {
        (self.x as i64) + (self.width as i64)
    }

    pub const fn bottom(&self) -> i64 {
        (self.y as i64) + (self.height as i64)
    }

    pub const fn contains(&self, px: i32, py: i32) -> bool {
        self.is_valid()
            && (px as i64) >= (self.x as i64)
            && (px as i64) < self.right()
            && (py as i64) >= (self.y as i64)
            && (py as i64) < self.bottom()
    }

    pub fn intersect(&self, other: &RectI32) -> Option<RectI32> {
        if !self.is_valid() || !other.is_valid() {
            return None;
        }
        let x0 = (self.x as i64).max(other.x as i64);
        let y0 = (self.y as i64).max(other.y as i64);
        let x1 = self.right().min(other.right());
        let y1 = self.bottom().min(other.bottom());
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let w = i32::try_from(x1 - x0).ok()?;
        let h = i32::try_from(y1 - y0).ok()?;
        let x = i32::try_from(x0).ok()?;
        let y = i32::try_from(y0).ok()?;
        Some(RectI32 { x, y, width: w, height: h })
    }

    pub fn overlap_area(&self, other: &RectI32) -> u64 {
        match self.intersect(other) {
            Some(r) => (r.width as u64).saturating_mul(r.height as u64),
            None => 0,
        }
    }
}

/// Unsigned axis-aligned rectangle in physical panel pixel space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RectU32 {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl RectU32 {
    pub const fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self { x, y, width, height }
    }

    pub const fn is_valid(&self) -> bool {
        self.width > 0 && self.height > 0
    }
}

/// EDID-reported display mode with integer refresh rate in millihertz (e.g. 60_000 = 60 Hz).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdidMode {
    pub width: u32,
    pub height: u32,
    pub refresh_mhz: u32,
    pub preferred: bool,
}

impl EdidMode {
    pub const fn is_valid(&self) -> bool {
        self.width >= MIN_DISPLAY_WIDTH
            && self.width <= MAX_DISPLAY_DIM
            && self.height >= MIN_DISPLAY_HEIGHT
            && self.height <= MAX_DISPLAY_DIM
            && self.refresh_mhz >= 10_000
    }
}

/// Validate that `scale_permille` is one of the supported compositor scales (100/125/150/200%).
pub const fn is_valid_scale_permille(scale_permille: u16) -> bool {
    matches!(scale_permille, SCALE_100 | SCALE_125 | SCALE_150 | SCALE_200)
}

/// Returns true for fractional scaling factors (125%, 150%).
pub const fn is_fractional_scale(scale_permille: u16) -> bool {
    matches!(scale_permille, SCALE_125 | SCALE_150)
}

fn compute_logical_size(phys_w: u32, phys_h: u32, scale_permille: u16, rotation: Rotation) -> (i32, i32) {
    let (rot_w, rot_h) = if rotation.swaps_axes() { (phys_h, phys_w) } else { (phys_w, phys_h) };
    let lw = (((rot_w as u64) * 1000) / (scale_permille as u64)).max(1) as i32;
    let lh = (((rot_h as u64) * 1000) / (scale_permille as u64)).max(1) as i32;
    (lw, lh)
}

/// Stable physical/virtual display output with per-output DPI scale, rotation, refresh rate, and EDID preferred mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayOutput {
    pub id: u32,
    pub logical_rect: RectI32,
    pub physical_rect: RectU32,
    pub scale_permille: u16,
    pub rotation: Rotation,
    pub refresh_mhz: u32,
    pub edid_preferred: EdidMode,
    pub primary: bool,
    pub enabled: bool,
}

impl DisplayOutput {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: u32,
        logical_x: i32,
        logical_y: i32,
        phys_width: u32,
        phys_height: u32,
        scale_permille: u16,
        rotation: Rotation,
        refresh_mhz: u32,
        edid_preferred: EdidMode,
        primary: bool,
    ) -> Result<Self, CompositorError> {
        if phys_width < MIN_DISPLAY_WIDTH
            || phys_width > MAX_DISPLAY_DIM
            || phys_height < MIN_DISPLAY_HEIGHT
            || phys_height > MAX_DISPLAY_DIM
        {
            return Err(CompositorError::InvalidDimensions);
        }
        if !is_valid_scale_permille(scale_permille) {
            return Err(CompositorError::InvalidScale);
        }
        if refresh_mhz < 10_000 {
            return Err(CompositorError::InvalidRefreshRate);
        }
        let (lw, lh) = compute_logical_size(phys_width, phys_height, scale_permille, rotation);
        Ok(Self {
            id,
            logical_rect: RectI32::new(logical_x, logical_y, lw, lh),
            physical_rect: RectU32::new(0, 0, phys_width, phys_height),
            scale_permille,
            rotation,
            refresh_mhz,
            edid_preferred,
            primary,
            enabled: true,
        })
    }

    pub const fn rotated_physical_size(&self) -> (u32, u32) {
        if self.rotation.swaps_axes() {
            (self.physical_rect.height, self.physical_rect.width)
        } else {
            (self.physical_rect.width, self.physical_rect.height)
        }
    }

    /// Effective integer DPI (96 at 100%, 120 at 125%, 144 at 150%, 192 at 200%).
    pub const fn effective_dpi(&self) -> u32 {
        (96 * (self.scale_permille as u32) + 500) / 1000
    }

    /// Apply a new physical mode, refresh rate, scale, and rotation while keeping logical origin.
    pub fn apply_mode(
        &mut self,
        phys_width: u32,
        phys_height: u32,
        refresh_mhz: u32,
        scale_permille: u16,
        rotation: Rotation,
    ) -> Result<(), CompositorError> {
        if phys_width < MIN_DISPLAY_WIDTH
            || phys_width > MAX_DISPLAY_DIM
            || phys_height < MIN_DISPLAY_HEIGHT
            || phys_height > MAX_DISPLAY_DIM
        {
            return Err(CompositorError::InvalidDimensions);
        }
        if !is_valid_scale_permille(scale_permille) {
            return Err(CompositorError::InvalidScale);
        }
        if refresh_mhz < 10_000 {
            return Err(CompositorError::InvalidRefreshRate);
        }
        let (lw, lh) = compute_logical_size(phys_width, phys_height, scale_permille, rotation);
        self.physical_rect.width = phys_width;
        self.physical_rect.height = phys_height;
        self.scale_permille = scale_permille;
        self.rotation = rotation;
        self.refresh_mhz = refresh_mhz;
        self.logical_rect.width = lw;
        self.logical_rect.height = lh;
        Ok(())
    }
}

impl DisplayOutput {
    /// Map a global logical point `(lx, ly)` to physical panel coordinates `(px, py)`.
    /// Uses `ceil(local * scale / 1000)` so `physical_to_logical_point(logical_to_physical_point(p))`
    /// is an exact round-trip identity for every supported scale >= 1000 and every rotation.
    pub fn logical_to_physical_point(&self, lx: i32, ly: i32) -> Option<(u32, u32)> {
        if !self.enabled || !self.logical_rect.contains(lx, ly) {
            return None;
        }
        let dx = (lx as i64 - self.logical_rect.x as i64) as u64;
        let dy = (ly as i64 - self.logical_rect.y as i64) as u64;
        let (rot_w, rot_h) = self.rotated_physical_size();
        if rot_w == 0 || rot_h == 0 {
            return None;
        }
        let scale = self.scale_permille as u64;
        let rx = ((dx * scale + 999) / 1000).min((rot_w - 1) as u64) as u32;
        let ry = ((dy * scale + 999) / 1000).min((rot_h - 1) as u64) as u32;
        let pw = self.physical_rect.width;
        let ph = self.physical_rect.height;
        let (px, py) = match self.rotation {
            Rotation::Deg0 => (rx, ry),
            Rotation::Deg90 => (pw.saturating_sub(1).saturating_sub(ry), rx),
            Rotation::Deg180 => (
                pw.saturating_sub(1).saturating_sub(rx),
                ph.saturating_sub(1).saturating_sub(ry),
            ),
            Rotation::Deg270 => (ry, ph.saturating_sub(1).saturating_sub(rx)),
        };
        Some((px, py))
    }

    /// Map physical panel coordinates `(px, py)` back into global logical desktop coordinates.
    pub fn physical_to_logical_point(&self, px: u32, py: u32) -> Option<(i32, i32)> {
        if !self.enabled || px >= self.physical_rect.width || py >= self.physical_rect.height {
            return None;
        }
        let pw = self.physical_rect.width;
        let ph = self.physical_rect.height;
        let (rx, ry) = match self.rotation {
            Rotation::Deg0 => (px, py),
            Rotation::Deg90 => (py, pw.saturating_sub(1).saturating_sub(px)),
            Rotation::Deg180 => (
                pw.saturating_sub(1).saturating_sub(px),
                ph.saturating_sub(1).saturating_sub(py),
            ),
            Rotation::Deg270 => (ph.saturating_sub(1).saturating_sub(py), px),
        };
        let scale = self.scale_permille as u64;
        let max_lx = self.logical_rect.width.saturating_sub(1).max(0) as u64;
        let max_ly = self.logical_rect.height.saturating_sub(1).max(0) as u64;
        let dx = (((rx as u64) * 1000) / scale).min(max_lx) as i32;
        let dy = (((ry as u64) * 1000) / scale).min(max_ly) as i32;
        Some((
            self.logical_rect.x.saturating_add(dx),
            self.logical_rect.y.saturating_add(dy),
        ))
    }

    /// Clip a logical surface rect to this output and transform it into physical panel pixels.
    pub fn logical_to_physical_rect(&self, rect: RectI32) -> Option<RectU32> {
        if !self.enabled {
            return None;
        }
        let clipped = rect.intersect(&self.logical_rect)?;
        let (p0x, p0y) = self.logical_to_physical_point(clipped.x, clipped.y)?;
        let last_x = clipped.x.saturating_add(clipped.width.saturating_sub(1));
        let last_y = clipped.y.saturating_add(clipped.height.saturating_sub(1));
        let (p1x, p1y) = self.logical_to_physical_point(last_x, last_y)?;
        let min_x = p0x.min(p1x);
        let min_y = p0y.min(p1y);
        let max_x = p0x.max(p1x);
        let max_y = p0y.max(p1y);
        let extra = ((self.scale_permille as u32 + 999) / 1000).max(1);
        let end_x = max_x.saturating_add(extra).min(self.physical_rect.width);
        let end_y = max_y.saturating_add(extra).min(self.physical_rect.height);
        Some(RectU32::new(
            min_x,
            min_y,
            end_x.saturating_sub(min_x).max(1),
            end_y.saturating_sub(min_y).max(1),
        ))
    }
}

/// Multi-display topology managing mixed-DPI/mixed-refresh outputs and window rescue on mode changes.
#[derive(Clone, Debug, Default)]
pub struct DisplayTopology {
    outputs: Vec<DisplayOutput>,
}

impl DisplayTopology {
    pub const fn new() -> Self {
        Self { outputs: Vec::new() }
    }

    pub fn outputs(&self) -> &[DisplayOutput] {
        &self.outputs
    }

    pub fn add_output(&mut self, output: DisplayOutput) -> Result<(), CompositorError> {
        if self.outputs.len() >= MAX_DISPLAY_OUTPUTS {
            return Err(CompositorError::QuotaExceeded);
        }
        if self.outputs.iter().any(|o| o.id == output.id) {
            return Err(CompositorError::DuplicateId);
        }
        if output.primary {
            for existing in &mut self.outputs {
                existing.primary = false;
            }
        }
        self.outputs.push(output);
        Ok(())
    }

    pub fn remove_output(&mut self, id: u32) -> bool {
        if let Some(pos) = self.outputs.iter().position(|o| o.id == id) {
            let was_primary = self.outputs[pos].primary;
            self.outputs.remove(pos);
            if was_primary {
                if let Some(first) = self.outputs.iter_mut().find(|o| o.enabled) {
                    first.primary = true;
                }
            }
            true
        } else {
            false
        }
    }
}

impl DisplayTopology {
    pub fn get_output(&self, id: u32) -> Option<&DisplayOutput> {
        self.outputs.iter().find(|o| o.id == id)
    }

    pub fn primary_output(&self) -> Option<&DisplayOutput> {
        self.outputs
            .iter()
            .find(|o| o.enabled && o.primary)
            .or_else(|| self.outputs.iter().find(|o| o.enabled))
    }

    pub fn output_at_logical(&self, lx: i32, ly: i32) -> Option<&DisplayOutput> {
        self.outputs
            .iter()
            .find(|o| o.enabled && o.logical_rect.contains(lx, ly))
    }

    /// Map a logical pointer coordinate into `(output_id, phys_x, phys_y)`.
    pub fn logical_to_physical_pointer(&self, lx: i32, ly: i32) -> Option<(u32, u32, u32)> {
        let out = self.output_at_logical(lx, ly)?;
        let (px, py) = out.logical_to_physical_point(lx, ly)?;
        Some((out.id, px, py))
    }

    /// Map a physical pointer coordinate on `output_id` into global logical desktop coordinates.
    pub fn physical_to_logical_pointer(&self, output_id: u32, px: u32, py: u32) -> Option<(i32, i32)> {
        self.get_output(output_id)?.physical_to_logical_point(px, py)
    }

    /// Project a logical surface rectangle onto every enabled display it intersects.
    pub fn logical_to_physical_surface(&self, rect: RectI32) -> Vec<(u32, RectU32)> {
        let mut out = Vec::new();
        for disp in &self.outputs {
            if let Some(phys) = disp.logical_to_physical_rect(rect) {
                out.push((disp.id, phys));
            }
        }
        out
    }

    /// Update mode/scale/rotation of `output_id` safely (supports 800x600..4K+ transitions).
    pub fn change_output_mode(
        &mut self,
        output_id: u32,
        phys_width: u32,
        phys_height: u32,
        refresh_mhz: u32,
        scale_permille: u16,
        rotation: Rotation,
    ) -> Result<(), CompositorError> {
        let out = self
            .outputs
            .iter_mut()
            .find(|o| o.id == output_id)
            .ok_or(CompositorError::NotFound)?;
        out.apply_mode(phys_width, phys_height, refresh_mhz, scale_permille, rotation)
    }

    /// Ensure a window rect stays fully reachable inside an enabled output after mode changes or unplugs.
    pub fn rescue_window(&self, win: RectI32) -> RectI32 {
        let target = self
            .outputs
            .iter()
            .filter(|o| o.enabled)
            .max_by_key(|o| win.overlap_area(&o.logical_rect))
            .filter(|o| win.overlap_area(&o.logical_rect) > 0)
            .or_else(|| self.primary_output());
        let Some(out) = target else {
            return win;
        };
        let r = out.logical_rect;
        let min_w = MIN_RESCUED_WINDOW_W.min(r.width.max(1));
        let min_h = MIN_RESCUED_WINDOW_H.min(r.height.max(1));
        let w = win.width.clamp(min_w, r.width.max(1));
        let h = win.height.clamp(min_h, r.height.max(1));
        let max_x = r.x.saturating_add(r.width.saturating_sub(w).max(0));
        let max_y = r.y.saturating_add(r.height.saturating_sub(h).max(0));
        RectI32::new(win.x.clamp(r.x, max_x), win.y.clamp(r.y, max_y), w, h)
    }

    /// Rescue an entire slice of window rects after a resolution/topology change.
    pub fn rescue_windows(&self, windows: &mut [RectI32]) {
        for w in windows.iter_mut() {
            *w = self.rescue_window(*w);
        }
    }

    /// Fastest frame interval in microseconds across all enabled outputs (for mixed refresh pacing).
    pub fn fastest_refresh_interval_us(&self) -> Option<u32> {
        let max_mhz = self
            .outputs
            .iter()
            .filter(|o| o.enabled && o.refresh_mhz > 0)
            .map(|o| o.refresh_mhz)
            .max()?;
        Some(((1_000_000_000u64) / (max_mhz as u64)).max(1) as u32)
    }
}

// ============================================================================
// HKUX-02-08: Throttled live thumbnails & guaranteed protected placeholders
// ============================================================================

/// Privacy classification controlling live window thumbnail capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThumbnailPrivacy {
    /// Normal surface eligible for live thumbnail capture.
    Allowed,
    /// User or application explicitly opted out of live thumbnails.
    OptOut,
    /// Protected/secure surface (DRM, password, credential) — zero pixel capture allowed.
    Protected,
}

/// Visibility tier determining thumbnail refresh throttling interval.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThumbnailVisibility {
    Active,
    Inactive,
    Offscreen,
}

/// Guaranteed zero-pixel placeholder returned for protected surfaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProtectedPlaceholder {
    pub surface_id: u32,
    pub width: u32,
    pub height: u32,
    pub accent_rgb: u32,
}

/// Stored thumbnail payload for a surface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThumbnailContent {
    Empty,
    Live {
        width: u32,
        height: u32,
        pixels: Vec<u32>,
        captured_at_ms: u64,
        generation: u64,
    },
    ProtectedPlaceholder(ProtectedPlaceholder),
    OptOutPlaceholder {
        surface_id: u32,
        width: u32,
        height: u32,
    },
}

impl ThumbnailContent {
    pub fn contains_live_pixels(&self) -> bool {
        matches!(self, ThumbnailContent::Live { pixels, .. } if !pixels.is_empty())
    }
}

/// Outcome of a `ThumbnailPool::submit_capture` call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThumbnailCaptureOutcome {
    Captured { generation: u64, bytes: usize },
    Throttled,
    ReplacedWithProtectedPlaceholder,
    ReplacedWithOptOutPlaceholder,
}

/// Bounds and refresh throttle configuration for `ThumbnailPool`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThumbnailPoolConfig {
    pub max_slots: usize,
    pub max_bytes: usize,
    pub max_thumb_width: u32,
    pub max_thumb_height: u32,
    pub active_interval_ms: u64,
    pub inactive_interval_ms: u64,
    pub offscreen_interval_ms: u64,
    pub protected_accent_rgb: u32,
}

impl ThumbnailPoolConfig {
    pub const fn default_bounded() -> Self {
        Self {
            max_slots: 32,
            max_bytes: 4 * 1024 * 1024,
            max_thumb_width: 320,
            max_thumb_height: 200,
            active_interval_ms: 100,
            inactive_interval_ms: 1_000,
            offscreen_interval_ms: 5_000,
            protected_accent_rgb: 0x06B6D4,
        }
    }

    pub const fn interval_for(&self, vis: ThumbnailVisibility) -> u64 {
        match vis {
            ThumbnailVisibility::Active => self.active_interval_ms,
            ThumbnailVisibility::Inactive => self.inactive_interval_ms,
            ThumbnailVisibility::Offscreen => self.offscreen_interval_ms,
        }
    }
}

#[derive(Clone, Debug)]
struct ThumbnailEntry {
    surface_id: u32,
    privacy: ThumbnailPrivacy,
    visibility: ThumbnailVisibility,
    dirty: bool,
    last_capture_ms: u64,
    last_access_ms: u64,
    generation: u64,
    byte_size: usize,
    content: ThumbnailContent,
}

/// Bounded-memory live thumbnail pool with dirty invalidation, throttling, and protected placeholders.
#[derive(Clone, Debug)]
pub struct ThumbnailPool {
    config: ThumbnailPoolConfig,
    entries: BTreeMap<u32, ThumbnailEntry>,
    used_bytes: usize,
}

impl ThumbnailPool {
    pub fn new(config: ThumbnailPoolConfig) -> Self {
        Self {
            config,
            entries: BTreeMap::new(),
            used_bytes: 0,
        }
    }

    pub fn with_defaults() -> Self {
        Self::new(ThumbnailPoolConfig::default_bounded())
    }

    pub fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    pub fn slot_count(&self) -> usize {
        self.entries.len()
    }

    fn zero_and_clear_entry(entry: &mut ThumbnailEntry, used_bytes: &mut usize) {
        if let ThumbnailContent::Live { ref mut pixels, .. } = entry.content {
            for px in pixels.iter_mut() {
                *px = 0;
            }
        }
        *used_bytes = used_bytes.saturating_sub(entry.byte_size);
        entry.byte_size = 0;
    }

    fn evict_one_lru(&mut self, exclude_id: u32) -> bool {
        let victim = self
            .entries
            .iter()
            .filter(|(&id, e)| id != exclude_id && e.byte_size > 0)
            .min_by_key(|(_, e)| (e.last_access_ms, e.surface_id))
            .map(|(&id, _)| id);
        let Some(vid) = victim else {
            return false;
        };
        if let Some(entry) = self.entries.get_mut(&vid) {
            Self::zero_and_clear_entry(entry, &mut self.used_bytes);
            entry.content = ThumbnailContent::Empty;
            entry.dirty = true;
            true
        } else {
            false
        }
    }

    fn evict_oldest_slot(&mut self, exclude_id: u32) -> bool {
        let victim = self
            .entries
            .iter()
            .filter(|(&id, _)| id != exclude_id)
            .min_by_key(|(_, e)| (e.last_access_ms, e.surface_id))
            .map(|(&id, _)| id);
        if let Some(vid) = victim {
            self.remove(vid)
        } else {
            false
        }
    }

    pub fn register(
        &mut self,
        surface_id: u32,
        privacy: ThumbnailPrivacy,
        visibility: ThumbnailVisibility,
        now_ms: u64,
    ) -> Result<(), CompositorError> {
        if self.config.max_slots == 0 {
            return Err(CompositorError::QuotaExceeded);
        }
        if !self.entries.contains_key(&surface_id) && self.entries.len() >= self.config.max_slots {
            if !self.evict_oldest_slot(surface_id) {
                return Err(CompositorError::QuotaExceeded);
            }
        }
        let content = match privacy {
            ThumbnailPrivacy::Protected => ThumbnailContent::ProtectedPlaceholder(ProtectedPlaceholder {
                surface_id,
                width: 0,
                height: 0,
                accent_rgb: self.config.protected_accent_rgb,
            }),
            ThumbnailPrivacy::OptOut => ThumbnailContent::OptOutPlaceholder {
                surface_id,
                width: 0,
                height: 0,
            },
            ThumbnailPrivacy::Allowed => ThumbnailContent::Empty,
        };
        if let Some(existing) = self.entries.get_mut(&surface_id) {
            Self::zero_and_clear_entry(existing, &mut self.used_bytes);
            existing.privacy = privacy;
            existing.visibility = visibility;
            existing.dirty = privacy == ThumbnailPrivacy::Allowed;
            existing.last_access_ms = now_ms;
            existing.content = content;
        } else {
            self.entries.insert(
                surface_id,
                ThumbnailEntry {
                    surface_id,
                    privacy,
                    visibility,
                    dirty: privacy == ThumbnailPrivacy::Allowed,
                    last_capture_ms: 0,
                    last_access_ms: now_ms,
                    generation: 0,
                    byte_size: 0,
                    content,
                },
            );
        }
        Ok(())
    }

    /// Change privacy classification; immediately scrubs any live pixels when becoming Protected/OptOut.
    pub fn set_privacy(&mut self, surface_id: u32, privacy: ThumbnailPrivacy) -> bool {
        let Some(entry) = self.entries.get_mut(&surface_id) else {
            return false;
        };
        entry.privacy = privacy;
        match privacy {
            ThumbnailPrivacy::Protected => {
                let (w, h) = match entry.content {
                    ThumbnailContent::Live { width, height, .. } => (width, height),
                    ThumbnailContent::ProtectedPlaceholder(p) => (p.width, p.height),
                    ThumbnailContent::OptOutPlaceholder { width, height, .. } => (width, height),
                    ThumbnailContent::Empty => (0, 0),
                };
                Self::zero_and_clear_entry(entry, &mut self.used_bytes);
                entry.content = ThumbnailContent::ProtectedPlaceholder(ProtectedPlaceholder {
                    surface_id,
                    width: w,
                    height: h,
                    accent_rgb: self.config.protected_accent_rgb,
                });
                entry.dirty = false;
            }
            ThumbnailPrivacy::OptOut => {
                let (w, h) = match entry.content {
                    ThumbnailContent::Live { width, height, .. } => (width, height),
                    ThumbnailContent::ProtectedPlaceholder(p) => (p.width, p.height),
                    ThumbnailContent::OptOutPlaceholder { width, height, .. } => (width, height),
                    ThumbnailContent::Empty => (0, 0),
                };
                Self::zero_and_clear_entry(entry, &mut self.used_bytes);
                entry.content = ThumbnailContent::OptOutPlaceholder {
                    surface_id,
                    width: w,
                    height: h,
                };
                entry.dirty = false;
            }
            ThumbnailPrivacy::Allowed => {
                if !entry.content.contains_live_pixels() {
                    entry.content = ThumbnailContent::Empty;
                    entry.dirty = true;
                }
            }
        }
        true
    }
}

impl ThumbnailPool {
    pub fn set_visibility(&mut self, surface_id: u32, visibility: ThumbnailVisibility) -> bool {
        let Some(entry) = self.entries.get_mut(&surface_id) else {
            return false;
        };
        entry.visibility = visibility;
        true
    }

    pub fn mark_dirty(&mut self, surface_id: u32) -> bool {
        let Some(entry) = self.entries.get_mut(&surface_id) else {
            return false;
        };
        if entry.privacy == ThumbnailPrivacy::Allowed {
            entry.dirty = true;
        }
        true
    }

    /// Returns true if `surface_id` is allowed, dirty (or never captured), and past its throttle interval.
    pub fn needs_capture(&self, surface_id: u32, now_ms: u64) -> bool {
        let Some(entry) = self.entries.get(&surface_id) else {
            return false;
        };
        if entry.privacy != ThumbnailPrivacy::Allowed || !entry.dirty {
            return false;
        }
        if entry.generation == 0 {
            return true;
        }
        let interval = self.config.interval_for(entry.visibility);
        now_ms.saturating_sub(entry.last_capture_ms) >= interval
    }

    /// Submit a live thumbnail capture. Protected and opt-out surfaces never store pixels.
    pub fn submit_capture(
        &mut self,
        surface_id: u32,
        width: u32,
        height: u32,
        mut pixels: Vec<u32>,
        now_ms: u64,
    ) -> Result<ThumbnailCaptureOutcome, CompositorError> {
        let Some(privacy) = self.entries.get(&surface_id).map(|e| e.privacy) else {
            return Err(CompositorError::NotFound);
        };
        match privacy {
            ThumbnailPrivacy::Protected => {
                for px in pixels.iter_mut() {
                    *px = 0;
                }
                drop(pixels);
                if let Some(entry) = self.entries.get_mut(&surface_id) {
                    Self::zero_and_clear_entry(entry, &mut self.used_bytes);
                    entry.content = ThumbnailContent::ProtectedPlaceholder(ProtectedPlaceholder {
                        surface_id,
                        width,
                        height,
                        accent_rgb: self.config.protected_accent_rgb,
                    });
                    entry.dirty = false;
                    entry.last_access_ms = now_ms;
                }
                return Ok(ThumbnailCaptureOutcome::ReplacedWithProtectedPlaceholder);
            }
            ThumbnailPrivacy::OptOut => {
                for px in pixels.iter_mut() {
                    *px = 0;
                }
                drop(pixels);
                if let Some(entry) = self.entries.get_mut(&surface_id) {
                    Self::zero_and_clear_entry(entry, &mut self.used_bytes);
                    entry.content = ThumbnailContent::OptOutPlaceholder {
                        surface_id,
                        width,
                        height,
                    };
                    entry.dirty = false;
                    entry.last_access_ms = now_ms;
                }
                return Ok(ThumbnailCaptureOutcome::ReplacedWithOptOutPlaceholder);
            }
            ThumbnailPrivacy::Allowed => {}
        }

        if width == 0
            || height == 0
            || width > self.config.max_thumb_width
            || height > self.config.max_thumb_height
        {
            return Err(CompositorError::InvalidDimensions);
        }
        let expected_pixels = (width as usize)
            .checked_mul(height as usize)
            .ok_or(CompositorError::Overflow)?;
        if pixels.len() != expected_pixels {
            return Err(CompositorError::BufferTooSmall);
        }
        let needed_bytes = expected_pixels
            .checked_mul(4)
            .ok_or(CompositorError::Overflow)?;
        if needed_bytes > self.config.max_bytes {
            return Err(CompositorError::QuotaExceeded);
        }
        if !self.needs_capture(surface_id, now_ms) {
            return Ok(ThumbnailCaptureOutcome::Throttled);
        }

        let current_entry_bytes = self
            .entries
            .get(&surface_id)
            .map_or(0, |e| e.byte_size);
        while self
            .used_bytes
            .saturating_sub(current_entry_bytes)
            .saturating_add(needed_bytes)
            > self.config.max_bytes
        {
            if !self.evict_one_lru(surface_id) {
                return Err(CompositorError::QuotaExceeded);
            }
        }

        let Some(entry) = self.entries.get_mut(&surface_id) else {
            return Err(CompositorError::NotFound);
        };
        Self::zero_and_clear_entry(entry, &mut self.used_bytes);
        entry.generation = entry.generation.saturating_add(1);
        let gen = entry.generation;
        entry.last_capture_ms = now_ms;
        entry.last_access_ms = now_ms;
        entry.dirty = false;
        entry.byte_size = needed_bytes;
        entry.content = ThumbnailContent::Live {
            width,
            height,
            pixels,
            captured_at_ms: now_ms,
            generation: gen,
        };
        self.used_bytes = self.used_bytes.saturating_add(needed_bytes);
        Ok(ThumbnailCaptureOutcome::Captured {
            generation: gen,
            bytes: needed_bytes,
        })
    }

    pub fn get(&self, surface_id: u32) -> Option<&ThumbnailContent> {
        self.entries.get(&surface_id).map(|e| &e.content)
    }

    pub fn touch_and_get(&mut self, surface_id: u32, now_ms: u64) -> Option<&ThumbnailContent> {
        let entry = self.entries.get_mut(&surface_id)?;
        entry.last_access_ms = now_ms;
        Some(&entry.content)
    }

    pub fn remove(&mut self, surface_id: u32) -> bool {
        if let Some(mut entry) = self.entries.remove(&surface_id) {
            Self::zero_and_clear_entry(&mut entry, &mut self.used_bytes);
            true
        } else {
            false
        }
    }
}

// ============================================================================
// HKUX-02-09: Wallpaper fit/crop, per-monitor assignment & ambient pause
// ============================================================================

/// Scaling / framing mode for desktop wallpaper rendering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallpaperFit {
    Fill,
    Fit,
    Stretch,
    Center,
    Crop,
}

/// Source media for a monitor's wallpaper.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WallpaperMedia {
    StaticDefault,
    Preset(u8),
    CustomImage(String),
    Animated { asset_id: u32, target_fps: u8 },
}

impl WallpaperMedia {
    pub const fn is_animated(&self) -> bool {
        matches!(self, WallpaperMedia::Animated { .. })
    }
}

/// Per-monitor wallpaper configuration including optional slideshow and animated background flag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorWallpaper {
    pub output_id: u32,
    pub fit: WallpaperFit,
    pub media: WallpaperMedia,
    pub crop_rect: Option<RectU32>,
    pub slideshow_interval_ms: u64,
    pub slideshow_items: Vec<WallpaperMedia>,
    pub slideshow_index: usize,
    pub last_slide_ms: u64,
    pub animated_enabled: bool,
}

impl MonitorWallpaper {
    pub fn static_default(output_id: u32) -> Self {
        Self {
            output_id,
            fit: WallpaperFit::Fill,
            media: WallpaperMedia::StaticDefault,
            crop_rect: None,
            slideshow_interval_ms: 0,
            slideshow_items: Vec::new(),
            slideshow_index: 0,
            last_slide_ms: 0,
            animated_enabled: false,
        }
    }

    pub fn active_media(&self) -> &WallpaperMedia {
        if self.slideshow_interval_ms > 0 && !self.slideshow_items.is_empty() {
            let idx = self.slideshow_index % self.slideshow_items.len();
            &self.slideshow_items[idx]
        } else {
            &self.media
        }
    }
}

/// Runtime desktop/power conditions that gate wallpaper rendering and animation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AmbientConditions {
    pub on_battery: bool,
    pub fullscreen_active: bool,
    pub occluded: bool,
    pub reduced_motion: bool,
    pub focus_mode: bool,
}

/// Reason why ambient wallpaper animation or rendering is paused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallpaperPauseReason {
    None,
    Occluded,
    Fullscreen,
    Battery,
    ReducedMotion,
    FocusMode,
    StaticOnly,
}

/// Deterministic wallpaper frame evaluation result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WallpaperRenderPlan {
    /// False when hidden (occluded or fullscreen) — guarantees zero GPU work.
    pub should_render: bool,
    /// True only when an animated background should advance a frame.
    pub animate_tick: bool,
    pub pause_reason: WallpaperPauseReason,
    pub src_rect: RectU32,
    pub dst_rect: RectI32,
}

/// System-wide wallpaper policy with static defaults, per-monitor overrides, and low-power pause rules.
#[derive(Clone, Debug)]
pub struct WallpaperPolicy {
    pub default_fit: WallpaperFit,
    pub default_media: WallpaperMedia,
    pub pause_on_battery: bool,
    pub pause_on_fullscreen: bool,
    pub pause_on_occluded: bool,
    pub pause_on_reduced_motion: bool,
    pub pause_on_focus_mode: bool,
    per_monitor: BTreeMap<u32, MonitorWallpaper>,
}

impl WallpaperPolicy {
    pub fn default_static() -> Self {
        Self {
            default_fit: WallpaperFit::Fill,
            default_media: WallpaperMedia::StaticDefault,
            pause_on_battery: true,
            pause_on_fullscreen: true,
            pause_on_occluded: true,
            pause_on_reduced_motion: true,
            pause_on_focus_mode: true,
            per_monitor: BTreeMap::new(),
        }
    }

    pub fn assign_monitor(&mut self, cfg: MonitorWallpaper) {
        self.per_monitor.insert(cfg.output_id, cfg);
    }

    pub fn remove_monitor(&mut self, output_id: u32) -> bool {
        self.per_monitor.remove(&output_id).is_some()
    }

    pub fn monitor_config(&self, output_id: u32) -> Option<&MonitorWallpaper> {
        self.per_monitor.get(&output_id)
    }

    /// Advance a monitor's slideshow if enabled, unpaused, and due. Returns true if index changed.
    pub fn advance_slideshow(
        &mut self,
        output_id: u32,
        now_ms: u64,
        cond: AmbientConditions,
    ) -> bool {
        if (cond.occluded && self.pause_on_occluded)
            || (cond.fullscreen_active && self.pause_on_fullscreen)
            || (cond.on_battery && self.pause_on_battery)
            || (cond.focus_mode && self.pause_on_focus_mode)
        {
            return false;
        }
        let Some(cfg) = self.per_monitor.get_mut(&output_id) else {
            return false;
        };
        if cfg.slideshow_interval_ms == 0 || cfg.slideshow_items.len() <= 1 {
            return false;
        }
        if now_ms.saturating_sub(cfg.last_slide_ms) < cfg.slideshow_interval_ms {
            return false;
        }
        cfg.slideshow_index = (cfg.slideshow_index + 1) % cfg.slideshow_items.len();
        cfg.last_slide_ms = now_ms;
        true
    }

    /// Compute integer source and destination rectangles for the given wallpaper fit mode.
    pub fn compute_fit_rects(
        fit: WallpaperFit,
        src_w: u32,
        src_h: u32,
        dst_w: u32,
        dst_h: u32,
        crop: Option<RectU32>,
    ) -> Option<(RectU32, RectI32)> {
        if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
            return None;
        }
        let dst_wi = i32::try_from(dst_w).ok()?;
        let dst_hi = i32::try_from(dst_h).ok()?;
        let full_dst = RectI32::new(0, 0, dst_wi, dst_hi);
        let full_src = RectU32::new(0, 0, src_w, src_h);
        match fit {
            WallpaperFit::Stretch => Some((full_src, full_dst)),
            WallpaperFit::Center => {
                let (sx, sw, dx, dw) = if src_w >= dst_w {
                    ((src_w - dst_w) / 2, dst_w, 0, dst_wi)
                } else {
                    let sw_i = i32::try_from(src_w).ok()?;
                    (0, src_w, (dst_wi - sw_i) / 2, sw_i)
                };
                let (sy, sh, dy, dh) = if src_h >= dst_h {
                    ((src_h - dst_h) / 2, dst_h, 0, dst_hi)
                } else {
                    let sh_i = i32::try_from(src_h).ok()?;
                    (0, src_h, (dst_hi - sh_i) / 2, sh_i)
                };
                Some((RectU32::new(sx, sy, sw, sh), RectI32::new(dx, dy, dw, dh)))
            }
            WallpaperFit::Fit => {
                let lhs = (src_w as u64).saturating_mul(dst_h as u64);
                let rhs = (dst_w as u64).saturating_mul(src_h as u64);
                if lhs >= rhs {
                    let out_h = (((dst_w as u64).saturating_mul(src_h as u64)) / (src_w as u64))
                        .clamp(1, dst_h as u64) as i32;
                    let dy = (dst_hi - out_h) / 2;
                    Some((full_src, RectI32::new(0, dy, dst_wi, out_h)))
                } else {
                    let out_w = (((dst_h as u64).saturating_mul(src_w as u64)) / (src_h as u64))
                        .clamp(1, dst_w as u64) as i32;
                    let dx = (dst_wi - out_w) / 2;
                    Some((full_src, RectI32::new(dx, 0, out_w, dst_hi)))
                }
            }
            WallpaperFit::Fill => {
                let lhs = (src_w as u64).saturating_mul(dst_h as u64);
                let rhs = (dst_w as u64).saturating_mul(src_h as u64);
                if lhs >= rhs {
                    let crop_w = (((src_h as u64).saturating_mul(dst_w as u64)) / (dst_h as u64))
                        .clamp(1, src_w as u64) as u32;
                    let sx = (src_w - crop_w) / 2;
                    Some((RectU32::new(sx, 0, crop_w, src_h), full_dst))
                } else {
                    let crop_h = (((src_w as u64).saturating_mul(dst_h as u64)) / (dst_w as u64))
                        .clamp(1, src_h as u64) as u32;
                    let sy = (src_h - crop_h) / 2;
                    Some((RectU32::new(0, sy, src_w, crop_h), full_dst))
                }
            }
            WallpaperFit::Crop => {
                let c = crop.unwrap_or(full_src);
                let sx = c.x.min(src_w.saturating_sub(1));
                let sy = c.y.min(src_h.saturating_sub(1));
                let sw = c.width.clamp(1, src_w.saturating_sub(sx).max(1));
                let sh = c.height.clamp(1, src_h.saturating_sub(sy).max(1));
                Some((RectU32::new(sx, sy, sw, sh), full_dst))
            }
        }
    }

    /// Evaluate whether a monitor's wallpaper should render or animate under `cond`.
    pub fn evaluate_frame(
        &self,
        output_id: u32,
        src_w: u32,
        src_h: u32,
        dst_w: u32,
        dst_h: u32,
        cond: AmbientConditions,
    ) -> WallpaperRenderPlan {
        let zero_src = RectU32::new(0, 0, 0, 0);
        let zero_dst = RectI32::new(0, 0, 0, 0);
        if cond.occluded && self.pause_on_occluded {
            return WallpaperRenderPlan {
                should_render: false,
                animate_tick: false,
                pause_reason: WallpaperPauseReason::Occluded,
                src_rect: zero_src,
                dst_rect: zero_dst,
            };
        }
        if cond.fullscreen_active && self.pause_on_fullscreen {
            return WallpaperRenderPlan {
                should_render: false,
                animate_tick: false,
                pause_reason: WallpaperPauseReason::Fullscreen,
                src_rect: zero_src,
                dst_rect: zero_dst,
            };
        }
        let cfg = self.per_monitor.get(&output_id);
        let fit = cfg.map_or(self.default_fit, |c| c.fit);
        let crop = cfg.and_then(|c| c.crop_rect);
        let Some((src_rect, dst_rect)) = Self::compute_fit_rects(fit, src_w, src_h, dst_w, dst_h, crop) else {
            return WallpaperRenderPlan {
                should_render: false,
                animate_tick: false,
                pause_reason: WallpaperPauseReason::StaticOnly,
                src_rect: zero_src,
                dst_rect: zero_dst,
            };
        };
        let wants_anim = cfg.map_or(false, |c| c.animated_enabled && c.active_media().is_animated());
        let pause_reason = if !wants_anim {
            WallpaperPauseReason::StaticOnly
        } else if cond.reduced_motion && self.pause_on_reduced_motion {
            WallpaperPauseReason::ReducedMotion
        } else if cond.on_battery && self.pause_on_battery {
            WallpaperPauseReason::Battery
        } else if cond.focus_mode && self.pause_on_focus_mode {
            WallpaperPauseReason::FocusMode
        } else {
            WallpaperPauseReason::None
        };
        WallpaperRenderPlan {
            should_render: true,
            animate_tick: pause_reason == WallpaperPauseReason::None,
            pause_reason,
            src_rect,
            dst_rect,
        }
    }
}

// ============================================================================
// HKUX-02-14: Pixel formats, stride validation, alpha premul, HDR & capture guard
// ============================================================================

/// Supported 32-bit compositor surface pixel formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    Rgbx8888,
    Bgrx8888,
    Rgba8888Premul,
    Bgra8888Premul,
    Rgba8888Straight,
}

pub const SUPPORTED_PIXEL_FORMATS: [PixelFormat; 5] = [
    PixelFormat::Rgbx8888,
    PixelFormat::Bgrx8888,
    PixelFormat::Rgba8888Premul,
    PixelFormat::Bgra8888Premul,
    PixelFormat::Rgba8888Straight,
];

impl PixelFormat {
    pub const fn bytes_per_pixel(self) -> u32 {
        4
    }

    pub const fn has_alpha(self) -> bool {
        matches!(
            self,
            PixelFormat::Rgba8888Premul
                | PixelFormat::Bgra8888Premul
                | PixelFormat::Rgba8888Straight
        )
    }

    pub const fn is_premultiplied(self) -> bool {
        matches!(
            self,
            PixelFormat::Rgba8888Premul | PixelFormat::Bgra8888Premul
        )
    }

    pub const fn is_bgr(self) -> bool {
        matches!(self, PixelFormat::Bgrx8888 | PixelFormat::Bgra8888Premul)
    }

    /// Validate `(width, height, stride_bytes)` with overflow protection and pixel alignment.
    pub fn validate_stride(
        self,
        width: u32,
        height: u32,
        stride_bytes: u32,
    ) -> Result<u64, CompositorError> {
        if width == 0 || height == 0 {
            return Err(CompositorError::InvalidDimensions);
        }
        let bpp = self.bytes_per_pixel();
        let min_stride = width.checked_mul(bpp).ok_or(CompositorError::Overflow)?;
        if stride_bytes < min_stride || stride_bytes % bpp != 0 {
            return Err(CompositorError::InvalidStride);
        }
        (stride_bytes as u64)
            .checked_mul(height as u64)
            .ok_or(CompositorError::Overflow)
    }
}

/// Honest HDR output capability reporting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HdrSupport {
    Unsupported,
    Supported { max_nits: u16, pq_st2084: bool },
}

/// Supported compositor color space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorSpace {
    Srgb8,
}

/// Reported color and pixel format capabilities for cross-ABI negotiation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorCapabilities {
    pub color_space: ColorSpace,
    pub hdr: HdrSupport,
    pub supported_formats: &'static [PixelFormat],
}

impl ColorCapabilities {
    pub const fn honest_default() -> Self {
        Self {
            color_space: ColorSpace::Srgb8,
            hdr: HdrSupport::Unsupported,
            supported_formats: &SUPPORTED_PIXEL_FORMATS,
        }
    }
}

/// Exact rounded integer channel premultiplication: `round(c * a / 255)`.
pub const fn premultiply_channel(c: u8, a: u8) -> u8 {
    (((c as u16) * (a as u16) + 127) / 255) as u8
}

/// Convert a straight `[r, g, b, a]` pixel into premultiplied `[r', g', b', a]`.
pub const fn straight_to_premul_rgba(rgba: [u8; 4]) -> [u8; 4] {
    let a = rgba[3];
    [
        premultiply_channel(rgba[0], a),
        premultiply_channel(rgba[1], a),
        premultiply_channel(rgba[2], a),
        a,
    ]
}

const fn unpremultiply_channel(c: u8, a: u8) -> u8 {
    if a == 0 {
        return 0;
    }
    if a == 255 {
        return c;
    }
    let v = ((c as u32) * 255 + (a as u32) / 2) / (a as u32);
    if v > 255 { 255 } else { v as u8 }
}

/// Convert a single 4-byte pixel between any two `PixelFormat` variants safely without floats.
pub const fn convert_pixel(src: [u8; 4], from: PixelFormat, to: PixelFormat) -> [u8; 4] {
    let premul = match from {
        PixelFormat::Rgbx8888 => [src[0], src[1], src[2], 255],
        PixelFormat::Bgrx8888 => [src[2], src[1], src[0], 255],
        PixelFormat::Rgba8888Premul => {
            let a = src[3];
            [
                if src[0] > a { a } else { src[0] },
                if src[1] > a { a } else { src[1] },
                if src[2] > a { a } else { src[2] },
                a,
            ]
        }
        PixelFormat::Bgra8888Premul => {
            let a = src[3];
            [
                if src[2] > a { a } else { src[2] },
                if src[1] > a { a } else { src[1] },
                if src[0] > a { a } else { src[0] },
                a,
            ]
        }
        PixelFormat::Rgba8888Straight => straight_to_premul_rgba(src),
    };
    match to {
        PixelFormat::Rgba8888Premul => premul,
        PixelFormat::Bgra8888Premul => [premul[2], premul[1], premul[0], premul[3]],
        PixelFormat::Rgbx8888 => [premul[0], premul[1], premul[2], 255],
        PixelFormat::Bgrx8888 => [premul[2], premul[1], premul[0], 255],
        PixelFormat::Rgba8888Straight => [
            unpremultiply_channel(premul[0], premul[3]),
            unpremultiply_channel(premul[1], premul[3]),
            unpremultiply_channel(premul[2], premul[3]),
            premul[3],
        ],
    }
}

/// Convert a strided pixel buffer between formats, with optional vertical flip (e.g. Win32 bottom-up DIBs).
#[allow(clippy::too_many_arguments)]
pub fn convert_buffer(
    src: &[u8],
    width: u32,
    height: u32,
    src_stride: u32,
    src_fmt: PixelFormat,
    dst: &mut [u8],
    dst_stride: u32,
    dst_fmt: PixelFormat,
    flip_y: bool,
) -> Result<(), CompositorError> {
    let src_total = src_fmt.validate_stride(width, height, src_stride)?;
    let dst_total = dst_fmt.validate_stride(width, height, dst_stride)?;
    if (src.len() as u64) < src_total || (dst.len() as u64) < dst_total {
        return Err(CompositorError::BufferTooSmall);
    }
    let w = usize::try_from(width).map_err(|_| CompositorError::Overflow)?;
    let h = usize::try_from(height).map_err(|_| CompositorError::Overflow)?;
    let ss = usize::try_from(src_stride).map_err(|_| CompositorError::Overflow)?;
    let ds = usize::try_from(dst_stride).map_err(|_| CompositorError::Overflow)?;
    for row in 0..h {
        let src_row = if flip_y { h - 1 - row } else { row };
        let s_base = src_row.checked_mul(ss).ok_or(CompositorError::Overflow)?;
        let d_base = row.checked_mul(ds).ok_or(CompositorError::Overflow)?;
        for col in 0..w {
            let so = s_base + col * 4;
            let doff = d_base + col * 4;
            if so + 4 > src.len() || doff + 4 > dst.len() {
                return Err(CompositorError::BufferTooSmall);
            }
            let px = [src[so], src[so + 1], src[so + 2], src[so + 3]];
            let out = convert_pixel(px, src_fmt, dst_fmt);
            dst[doff] = out[0];
            dst[doff + 1] = out[1];
            dst[doff + 2] = out[2];
            dst[doff + 3] = out[3];
        }
    }
    Ok(())
}

/// Originating ABI of a compositor client or capture requester.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientAbi {
    Native,
    Win32,
    LinuxWayland,
    LinuxX11,
    ManagedDotNet,
}

/// Purpose of a surface pixel capture request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureKind {
    Thumbnail,
    Screenshot,
    ScreenRecord,
    Accessibility,
}

/// Identity and privileges of the entity requesting surface capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptureCaller {
    pub client_id: u32,
    pub abi: ClientAbi,
    pub is_compositor_shell: bool,
    pub is_root: bool,
    pub has_capture_grant: bool,
}

/// Security attributes of the surface being captured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptureTarget {
    pub owner_client_id: u32,
    pub abi: ClientAbi,
    pub protected: bool,
    pub private_capture_blocked: bool,
    pub privacy_opt_out: bool,
}

/// Result of cross-ABI surface capture permission evaluation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureDecision {
    Allow,
    DenyProtected,
    DenyPrivate,
    DenyOptOut,
    DenyUnauthorized,
}

impl CaptureDecision {
    pub const fn is_allowed(self) -> bool {
        matches!(self, CaptureDecision::Allow)
    }
}

/// Cross-ABI capture permission guard enforcing protected-surface, private-capture, and opt-out rules.
pub const fn can_capture_surface(
    caller: &CaptureCaller,
    target: &CaptureTarget,
    kind: CaptureKind,
) -> CaptureDecision {
    if target.protected {
        return CaptureDecision::DenyProtected;
    }
    if target.private_capture_blocked && caller.client_id != target.owner_client_id {
        return CaptureDecision::DenyPrivate;
    }
    if matches!(kind, CaptureKind::Thumbnail) && target.privacy_opt_out {
        return CaptureDecision::DenyOptOut;
    }
    if caller.client_id == target.owner_client_id
        || caller.is_compositor_shell
        || caller.has_capture_grant
        || caller.is_root
    {
        CaptureDecision::Allow
    } else {
        CaptureDecision::DenyUnauthorized
    }
}

// ============================================================================
// HKUX-02-15: Surface validation, per-app GPU quotas & client isolation
// ============================================================================

/// Hard maximum byte size of any single client surface (64 MiB).
pub const MAX_SURFACE_BYTES: u64 = 64 * 1024 * 1024;
/// Hard maximum pixel dimension for any single client surface.
pub const MAX_SURFACE_DIM: u32 = 8192;
/// Default maximum simultaneous surfaces owned by one client application.
pub const DEFAULT_MAX_SURFACES_PER_APP: usize = 32;
/// Default per-app total GPU surface memory quota (128 MiB).
pub const DEFAULT_APP_MEMORY_QUOTA_BYTES: u64 = 128 * 1024 * 1024;
/// Default consecutive missed frame deadlines before disconnecting a frozen client.
pub const DEFAULT_MAX_MISSED_DEADLINES: u32 = 5;
/// Default malformed submits before disconnecting an abusive/broken client.
pub const DEFAULT_MAX_MALFORMED_SUBMITS: u32 = 3;
/// Default maximum in-flight uncomposited frames queued per surface.
pub const DEFAULT_MAX_PENDING_FRAMES: u32 = 4;

/// Health classification of a connected compositor client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientHealth {
    Healthy,
    Degraded,
    UnhealthyDisconnected,
}

/// Client-submitted surface geometry, stride, format, and buffer ownership descriptor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfaceSpec {
    pub width: u32,
    pub height: u32,
    pub stride_bytes: u32,
    pub format: PixelFormat,
    pub buffer_id: u64,
    pub protected: bool,
    pub private_capture_blocked: bool,
}

/// Registered surface tracked by `SurfaceRegistry`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientSurface {
    pub surface_id: u32,
    pub client_id: u32,
    pub abi: ClientAbi,
    pub spec: SurfaceSpec,
    pub byte_size: u64,
    pub pending_frames: u32,
    pub commit_count: u64,
    pub last_commit_ms: u64,
}

/// Per-client resource accounting and health counters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientRecord {
    pub client_id: u32,
    pub abi: ClientAbi,
    pub health: ClientHealth,
    pub surface_count: usize,
    pub memory_bytes: u64,
    pub missed_deadlines: u32,
    pub malformed_submits: u32,
}

/// Summary of resources reclaimed when disconnecting or destroying a client's surfaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReclaimedResources {
    pub surfaces_freed: usize,
    pub bytes_freed: u64,
}

/// Configurable isolation limits for `SurfaceRegistry`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegistryPolicy {
    pub max_surface_bytes: u64,
    pub max_surfaces_per_app: usize,
    pub max_bytes_per_app: u64,
    pub max_missed_deadlines: u32,
    pub max_malformed_submits: u32,
    pub max_pending_frames: u32,
}

impl RegistryPolicy {
    pub const fn default_isolated() -> Self {
        Self {
            max_surface_bytes: MAX_SURFACE_BYTES,
            max_surfaces_per_app: DEFAULT_MAX_SURFACES_PER_APP,
            max_bytes_per_app: DEFAULT_APP_MEMORY_QUOTA_BYTES,
            max_missed_deadlines: DEFAULT_MAX_MISSED_DEADLINES,
            max_malformed_submits: DEFAULT_MAX_MALFORMED_SUBMITS,
            max_pending_frames: DEFAULT_MAX_PENDING_FRAMES,
        }
    }
}

/// Compositor surface registry enforcing strict validation, buffer ownership, per-app memory caps,
/// unhealthy client disconnect, and guaranteed 100% memory reclamation on destroy/disconnect.
#[derive(Clone, Debug)]
pub struct SurfaceRegistry {
    policy: RegistryPolicy,
    next_surface_id: u32,
    clients: BTreeMap<u32, ClientRecord>,
    surfaces: BTreeMap<u32, ClientSurface>,
    buffer_owners: BTreeMap<u64, (u32, u32)>,
    total_memory_bytes: u64,
}

impl SurfaceRegistry {
    pub fn new(policy: RegistryPolicy) -> Self {
        Self {
            policy,
            next_surface_id: 1,
            clients: BTreeMap::new(),
            surfaces: BTreeMap::new(),
            buffer_owners: BTreeMap::new(),
            total_memory_bytes: 0,
        }
    }

    pub fn with_defaults() -> Self {
        Self::new(RegistryPolicy::default_isolated())
    }

    pub fn register_client(&mut self, client_id: u32, abi: ClientAbi) -> Result<(), CompositorError> {
        if self.clients.contains_key(&client_id) {
            return Err(CompositorError::DuplicateId);
        }
        self.clients.insert(
            client_id,
            ClientRecord {
                client_id,
                abi,
                health: ClientHealth::Healthy,
                surface_count: 0,
                memory_bytes: 0,
                missed_deadlines: 0,
                malformed_submits: 0,
            },
        );
        Ok(())
    }

    /// Strictly validate client surface geometry, stride, integer overflow, and 64 MiB hard cap.
    pub fn validate_spec(&self, spec: &SurfaceSpec) -> Result<u64, CompositorError> {
        if spec.width == 0
            || spec.height == 0
            || spec.width > MAX_SURFACE_DIM
            || spec.height > MAX_SURFACE_DIM
            || spec.buffer_id == 0
        {
            return Err(CompositorError::InvalidDimensions);
        }
        let bytes = spec
            .format
            .validate_stride(spec.width, spec.height, spec.stride_bytes)?;
        let cap = self.policy.max_surface_bytes.min(MAX_SURFACE_BYTES);
        if bytes > cap {
            return Err(CompositorError::SurfaceTooLarge);
        }
        Ok(bytes)
    }

    fn note_malformed(&mut self, client_id: u32) {
        let should_disconnect = if let Some(c) = self.clients.get_mut(&client_id) {
            c.malformed_submits = c.malformed_submits.saturating_add(1);
            if c.malformed_submits >= self.policy.max_malformed_submits.max(1) {
                true
            } else {
                if c.health == ClientHealth::Healthy {
                    c.health = ClientHealth::Degraded;
                }
                false
            }
        } else {
            false
        };
        if should_disconnect {
            let _ = self.disconnect_client(client_id);
        }
    }

    pub fn create_surface(
        &mut self,
        client_id: u32,
        spec: SurfaceSpec,
        now_ms: u64,
    ) -> Result<u32, CompositorError> {
        let client = self.clients.get(&client_id).ok_or(CompositorError::NotFound)?;
        if client.health == ClientHealth::UnhealthyDisconnected {
            return Err(CompositorError::ClientDisconnected);
        }
        let client_abi = client.abi;
        let bytes = match self.validate_spec(&spec) {
            Ok(b) => b,
            Err(e) => {
                self.note_malformed(client_id);
                return Err(e);
            }
        };
        if self.buffer_owners.contains_key(&spec.buffer_id) {
            self.note_malformed(client_id);
            return Err(CompositorError::BufferOwnershipViolation);
        }
        let client = self.clients.get(&client_id).ok_or(CompositorError::NotFound)?;
        if client.surface_count >= self.policy.max_surfaces_per_app {
            return Err(CompositorError::QuotaExceeded);
        }
        let new_client_mem = client
            .memory_bytes
            .checked_add(bytes)
            .ok_or(CompositorError::Overflow)?;
        if new_client_mem > self.policy.max_bytes_per_app {
            return Err(CompositorError::QuotaExceeded);
        }
        let new_total_mem = self
            .total_memory_bytes
            .checked_add(bytes)
            .ok_or(CompositorError::Overflow)?;
        let sid = self.next_surface_id;
        self.next_surface_id = self
            .next_surface_id
            .checked_add(1)
            .ok_or(CompositorError::Overflow)?;

        self.surfaces.insert(
            sid,
            ClientSurface {
                surface_id: sid,
                client_id,
                abi: client_abi,
                spec,
                byte_size: bytes,
                pending_frames: 0,
                commit_count: 0,
                last_commit_ms: now_ms,
            },
        );
        self.buffer_owners.insert(spec.buffer_id, (client_id, sid));
        if let Some(c) = self.clients.get_mut(&client_id) {
            c.surface_count = c.surface_count.saturating_add(1);
            c.memory_bytes = new_client_mem;
        }
        self.total_memory_bytes = new_total_mem;
        Ok(sid)
    }
}

impl SurfaceRegistry {
    pub fn commit_surface(
        &mut self,
        client_id: u32,
        surface_id: u32,
        spec: SurfaceSpec,
        now_ms: u64,
    ) -> Result<(), CompositorError> {
        let client = self.clients.get(&client_id).ok_or(CompositorError::NotFound)?;
        if client.health == ClientHealth::UnhealthyDisconnected {
            return Err(CompositorError::ClientDisconnected);
        }
        let Some(&existing) = self.surfaces.get(&surface_id) else {
            return Err(CompositorError::NotFound);
        };
        if existing.client_id != client_id {
            self.note_malformed(client_id);
            return Err(CompositorError::OwnershipViolation);
        }
        if existing.pending_frames >= self.policy.max_pending_frames {
            return Err(CompositorError::FrameQueueFull);
        }
        let new_bytes = match self.validate_spec(&spec) {
            Ok(b) => b,
            Err(e) => {
                self.note_malformed(client_id);
                return Err(e);
            }
        };
        if let Some(&(owner_cid, owner_sid)) = self.buffer_owners.get(&spec.buffer_id) {
            if owner_cid != client_id || owner_sid != surface_id {
                self.note_malformed(client_id);
                return Err(CompositorError::BufferOwnershipViolation);
            }
        }
        let client = self.clients.get(&client_id).ok_or(CompositorError::NotFound)?;
        let base_client_mem = client.memory_bytes.saturating_sub(existing.byte_size);
        let next_client_mem = base_client_mem
            .checked_add(new_bytes)
            .ok_or(CompositorError::Overflow)?;
        if next_client_mem > self.policy.max_bytes_per_app {
            return Err(CompositorError::QuotaExceeded);
        }
        let base_total = self.total_memory_bytes.saturating_sub(existing.byte_size);
        let next_total = base_total
            .checked_add(new_bytes)
            .ok_or(CompositorError::Overflow)?;

        if spec.buffer_id != existing.spec.buffer_id {
            self.buffer_owners.remove(&existing.spec.buffer_id);
            self.buffer_owners.insert(spec.buffer_id, (client_id, surface_id));
        }
        if let Some(s) = self.surfaces.get_mut(&surface_id) {
            s.spec = spec;
            s.byte_size = new_bytes;
            s.pending_frames = s.pending_frames.saturating_add(1);
            s.commit_count = s.commit_count.saturating_add(1);
            s.last_commit_ms = now_ms;
        }
        if let Some(c) = self.clients.get_mut(&client_id) {
            c.memory_bytes = next_client_mem;
            c.missed_deadlines = 0;
        }
        self.total_memory_bytes = next_total;
        Ok(())
    }

    pub fn complete_frame(&mut self, surface_id: u32) -> bool {
        if let Some(s) = self.surfaces.get_mut(&surface_id) {
            if s.pending_frames > 0 {
                s.pending_frames -= 1;
                return true;
            }
        }
        false
    }

    /// Record a missed frame deadline for `client_id`; disconnects client once threshold is hit.
    pub fn record_missed_deadline(&mut self, client_id: u32) -> Option<ClientHealth> {
        let should_disconnect = {
            let c = self.clients.get_mut(&client_id)?;
            if c.health == ClientHealth::UnhealthyDisconnected {
                return Some(ClientHealth::UnhealthyDisconnected);
            }
            c.missed_deadlines = c.missed_deadlines.saturating_add(1);
            if c.missed_deadlines >= self.policy.max_missed_deadlines.max(1) {
                true
            } else {
                if c.missed_deadlines >= 2 {
                    c.health = ClientHealth::Degraded;
                }
                false
            }
        };
        if should_disconnect {
            let _ = self.disconnect_client(client_id);
        }
        self.clients.get(&client_id).map(|c| c.health)
    }

    pub fn destroy_surface(
        &mut self,
        client_id: u32,
        surface_id: u32,
    ) -> Result<u64, CompositorError> {
        let Some(&existing) = self.surfaces.get(&surface_id) else {
            return Err(CompositorError::NotFound);
        };
        if existing.client_id != client_id {
            self.note_malformed(client_id);
            return Err(CompositorError::OwnershipViolation);
        }
        self.surfaces.remove(&surface_id);
        self.buffer_owners.remove(&existing.spec.buffer_id);
        if let Some(c) = self.clients.get_mut(&client_id) {
            c.surface_count = c.surface_count.saturating_sub(1);
            c.memory_bytes = c.memory_bytes.saturating_sub(existing.byte_size);
        }
        self.total_memory_bytes = self.total_memory_bytes.saturating_sub(existing.byte_size);
        Ok(existing.byte_size)
    }

    /// Safely disconnect `client_id` and reclaim 100% of its surfaces and GPU memory
    /// without affecting any unrelated client or shell window.
    pub fn disconnect_client(&mut self, client_id: u32) -> ReclaimedResources {
        let owned: Vec<(u32, u64, u64)> = self
            .surfaces
            .iter()
            .filter(|(_, s)| s.client_id == client_id)
            .map(|(&sid, s)| (sid, s.spec.buffer_id, s.byte_size))
            .collect();
        let mut bytes_freed = 0u64;
        for (sid, buf_id, bytes) in &owned {
            self.surfaces.remove(sid);
            self.buffer_owners.remove(buf_id);
            bytes_freed = bytes_freed.saturating_add(*bytes);
        }
        self.total_memory_bytes = self.total_memory_bytes.saturating_sub(bytes_freed);
        if let Some(c) = self.clients.get_mut(&client_id) {
            c.health = ClientHealth::UnhealthyDisconnected;
            c.surface_count = 0;
            c.memory_bytes = 0;
        }
        ReclaimedResources {
            surfaces_freed: owned.len(),
            bytes_freed,
        }
    }

    pub fn client_record(&self, client_id: u32) -> Option<&ClientRecord> {
        self.clients.get(&client_id)
    }

    pub fn client_health(&self, client_id: u32) -> Option<ClientHealth> {
        self.clients.get(&client_id).map(|c| c.health)
    }

    pub fn client_memory_bytes(&self, client_id: u32) -> u64 {
        self.clients.get(&client_id).map_or(0, |c| c.memory_bytes)
    }

    pub fn total_memory_bytes(&self) -> u64 {
        self.total_memory_bytes
    }

    pub fn surface(&self, surface_id: u32) -> Option<&ClientSurface> {
        self.surfaces.get(&surface_id)
    }

    pub fn active_surface_count(&self) -> usize {
        self.surfaces.len()
    }

    pub fn active_buffer_count(&self) -> usize {
        self.buffer_owners.len()
    }
}

// ============================================================================
// HKUX-03-08: Per-surface capture redaction, mixed-DPI region projection &
// honest screen recorder capability probe
// ============================================================================

/// Visible surface rectangle paired with its capture security attributes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptureSurfaceRect {
    pub rect: RectI32,
    pub target: CaptureTarget,
}

/// Physical pixel capture slice projected onto a single display output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptureOutputProjection {
    pub output_id: u32,
    pub scale_permille: u16,
    pub physical_rect: RectU32,
}

/// Captured RGB24 buffer together with per-surface privacy redaction counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureRgbResult {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
    pub redacted_surfaces: usize,
    pub full_redacted: bool,
}

/// Video encoder backend probe result (no encoder is currently installed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoEncoderBackend {
    None,
}

/// Honest screen recorder availability state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenRecorderStatus {
    UnavailableNoEncoder,
}

/// Probed screen recorder capabilities; never fakes recording when no encoder exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenRecorderCaps {
    pub available: bool,
    pub backend: VideoEncoderBackend,
    pub status: ScreenRecorderStatus,
}

impl ScreenRecorderCaps {
    pub const fn probe() -> Self {
        Self {
            available: false,
            backend: VideoEncoderBackend::None,
            status: ScreenRecorderStatus::UnavailableNoEncoder,
        }
    }

    pub const fn reason(self) -> &'static str {
        match self.status {
            ScreenRecorderStatus::UnavailableNoEncoder => {
                "No video encoder is installed. Screen recording is unavailable."
            }
        }
    }

    pub const fn try_start(self) -> Result<(), ScreenRecorderStatus> {
        if self.available {
            Ok(())
        } else {
            Err(self.status)
        }
    }
}

/// Normalize forward or reverse drag endpoints `(ax, ay)..(bx, by)` into an inclusive logical
/// capture rectangle clipped to `bounds`.
pub fn normalize_capture_rect(
    ax: i32,
    ay: i32,
    bx: i32,
    by: i32,
    bounds: RectI32,
) -> Option<RectI32> {
    let x0 = ax.min(bx);
    let y0 = ay.min(by);
    let w = (ax.max(bx) as i64 - x0 as i64).saturating_add(1);
    let h = (ay.max(by) as i64 - y0 as i64).saturating_add(1);
    if w <= 0 || h <= 0 {
        return None;
    }
    let raw = RectI32::new(
        x0,
        y0,
        w.min(i32::MAX as i64) as i32,
        h.min(i32::MAX as i64) as i32,
    );
    raw.intersect(&bounds)
}

/// Map a logical capture rectangle onto exact physical pixel bounds of a single `DisplayOutput`.
/// For unrotated outputs uses `[floor(local_start * scale / 1000), ceil(local_end * scale / 1000))`
/// clamped to the physical panel dimensions so 100/125/150/200% DPI captures have exact pixel sizes.
pub fn map_capture_rect_to_output(output: &DisplayOutput, logical_rect: RectI32) -> Option<RectU32> {
    if !output.enabled {
        return None;
    }
    let clipped = logical_rect.intersect(&output.logical_rect)?;
    if output.rotation != Rotation::Deg0 {
        return output.logical_to_physical_rect(clipped);
    }
    let scale = output.scale_permille as u64;
    let lx0 = (clipped.x as i64 - output.logical_rect.x as i64).max(0) as u64;
    let ly0 = (clipped.y as i64 - output.logical_rect.y as i64).max(0) as u64;
    let lx1 = lx0.saturating_add(clipped.width as u64);
    let ly1 = ly0.saturating_add(clipped.height as u64);
    let pw = output.physical_rect.width as u64;
    let ph = output.physical_rect.height as u64;
    if pw == 0 || ph == 0 {
        return None;
    }
    let px0 = ((lx0 * scale) / 1000).min(pw - 1);
    let py0 = ((ly0 * scale) / 1000).min(ph - 1);
    let px1 = ((lx1 * scale + 999) / 1000).clamp(px0 + 1, pw);
    let py1 = ((ly1 * scale + 999) / 1000).clamp(py0 + 1, ph);
    Some(RectU32::new(
        px0 as u32,
        py0 as u32,
        (px1 - px0) as u32,
        (py1 - py0) as u32,
    ))
}

/// Project a logical capture selection rectangle across all intersecting enabled displays in a
/// mixed-DPI `DisplayTopology`.
pub fn project_capture_region(
    topology: &DisplayTopology,
    logical_rect: RectI32,
) -> Vec<CaptureOutputProjection> {
    let mut out = Vec::new();
    for disp in topology.outputs() {
        if let Some(physical_rect) = map_capture_rect_to_output(disp, logical_rect) {
            out.push(CaptureOutputProjection {
                output_id: disp.id,
                scale_permille: disp.scale_permille,
                physical_rect,
            });
        }
    }
    out
}

fn intersect_rect_u32(a: RectU32, b: RectU32) -> Option<RectU32> {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = a.x.saturating_add(a.width).min(b.x.saturating_add(b.width));
    let y1 = a.y.saturating_add(a.height).min(b.y.saturating_add(b.height));
    if x1 > x0 && y1 > y0 {
        Some(RectU32::new(x0, y0, x1 - x0, y1 - y0))
    } else {
        None
    }
}

/// Capture an RGB24 pixel buffer from `canvas_argb` (0x00RRGGBB / 0xAARRGGBB) over `capture_rect`,
/// enforcing per-surface protected/private capture exclusion via `can_capture_surface`.
///
/// Any pixel intersecting a denied surface is replaced by a deterministic placeholder pattern
/// (`placeholder_bg` / `placeholder_stripe`) without reading the underlying framebuffer pixel,
/// guaranteeing zero pixel leakage.
#[allow(clippy::too_many_arguments)]
pub fn capture_canvas_rgb(
    canvas_w: usize,
    canvas_h: usize,
    canvas_argb: &[u32],
    capture_rect: RectU32,
    caller: &CaptureCaller,
    surfaces: &[CaptureSurfaceRect],
    output: Option<&DisplayOutput>,
    placeholder_bg: [u8; 3],
    placeholder_stripe: [u8; 3],
) -> Option<CaptureRgbResult> {
    if canvas_w == 0 || canvas_h == 0 || canvas_argb.len() < canvas_w.checked_mul(canvas_h)? {
        return None;
    }
    let bounds = RectU32::new(0, 0, canvas_w as u32, canvas_h as u32);
    let cap = intersect_rect_u32(capture_rect, bounds)?;
    let cw = cap.width as usize;
    let ch = cap.height as usize;
    let mut rgb = Vec::new();
    rgb.try_reserve_exact(cw.checked_mul(ch)?.checked_mul(3)?).ok()?;

    let mut denied_rects: Vec<RectU32> = Vec::new();
    for s in surfaces {
        if !can_capture_surface(caller, &s.target, CaptureKind::Screenshot).is_allowed() {
            let phys = if let Some(disp) = output {
                map_capture_rect_to_output(disp, s.rect)
            } else {
                let bx = RectI32::new(0, 0, canvas_w as i32, canvas_h as i32);
                s.rect.intersect(&bx).map(|r| {
                    RectU32::new(r.x as u32, r.y as u32, r.width as u32, r.height as u32)
                })
            };
            if let Some(p) = phys.and_then(|p| intersect_rect_u32(p, cap)) {
                denied_rects.push(p);
            }
        }
    }

    let redacted_surfaces = denied_rects.len();
    let mut redacted_pixels = 0usize;
    let x0 = cap.x as usize;
    let y0 = cap.y as usize;
    let x1 = x0 + cw;
    let y1 = y0 + ch;

    for py in y0..y1 {
        let py32 = py as u32;
        for px in x0..x1 {
            let px32 = px as u32;
            let denied = denied_rects.iter().any(|r| {
                px32 >= r.x
                    && px32 < r.x.saturating_add(r.width)
                    && py32 >= r.y
                    && py32 < r.y.saturating_add(r.height)
            });
            if denied {
                redacted_pixels += 1;
                let px_rgb = if ((px + py) / 8) % 2 == 0 {
                    placeholder_bg
                } else {
                    placeholder_stripe
                };
                rgb.extend_from_slice(&px_rgb);
            } else {
                let c = canvas_argb[py * canvas_w + px];
                rgb.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8]);
            }
        }
    }

    let full_redacted = redacted_surfaces > 0 && redacted_pixels == cw * ch;
    Some(CaptureRgbResult {
        width: cw,
        height: ch,
        rgb,
        redacted_surfaces,
        full_redacted,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn edid(w: u32, h: u32, mhz: u32) -> EdidMode {
        EdidMode {
            width: w,
            height: h,
            refresh_mhz: mhz,
            preferred: true,
        }
    }

    #[test]
    fn hkux_02_07_mixed_dpi_rotation_round_trip_and_pointer_mapping() {
        let mut topo = DisplayTopology::new();
        // Output 1: 1920x1080 @ 100% (1000), 0 deg, 60 Hz -> logical [0..1920, 0..1080]
        let out1 = DisplayOutput::new(
            1, 0, 0, 1920, 1080, SCALE_100, Rotation::Deg0, 60_000, edid(1920, 1080, 60_000), true,
        )
        .unwrap();
        // Output 2: 3840x2160 @ 150% (1500), 0 deg, 120 Hz -> logical [1920..4480, 0..1440]
        let out2 = DisplayOutput::new(
            2, 1920, 0, 3840, 2160, SCALE_150, Rotation::Deg0, 120_000, edid(3840, 2160, 120_000), false,
        )
        .unwrap();
        // Output 3: 3840x2160 @ 200% (2000), 90 deg portrait, 144 Hz -> logical [4480..5560, 0..1920]
        let out3 = DisplayOutput::new(
            3, 4480, 0, 3840, 2160, SCALE_200, Rotation::Deg90, 144_000, edid(3840, 2160, 144_000), false,
        )
        .unwrap();
        assert_eq!(out1.effective_dpi(), 96);
        assert_eq!(out2.effective_dpi(), 144);
        assert_eq!(out3.effective_dpi(), 192);
        assert_eq!(out3.logical_rect, RectI32::new(4480, 0, 1080, 1920));
        assert!(is_fractional_scale(SCALE_125));
        assert!(is_fractional_scale(SCALE_150));
        assert!(!is_fractional_scale(SCALE_200));

        topo.add_output(out1).unwrap();
        topo.add_output(out2).unwrap();
        topo.add_output(out3).unwrap();
        assert_eq!(topo.fastest_refresh_interval_us(), Some(6944));

        // Exact logical <-> physical round-trip across all three mixed-DPI/rotated displays
        for &(lx, ly, expected_id) in &[
            (0, 0, 1),
            (959, 540, 1),
            (1919, 1079, 1),
            (1920, 0, 2),
            (2501, 777, 2),
            (4479, 1439, 2),
            (4480, 0, 3),
            (5000, 950, 3),
            (5559, 1919, 3),
        ] {
            let (oid, px, py) = topo.logical_to_physical_pointer(lx, ly).unwrap();
            assert_eq!(oid, expected_id);
            let back = topo.physical_to_logical_pointer(oid, px, py).unwrap();
            assert_eq!(back, (lx, ly), "round-trip failed for ({lx},{ly}) on output {oid}");
        }

        // Verify all 4 rotations round-trip at 125% fractional scale
        for rot in [Rotation::Deg0, Rotation::Deg90, Rotation::Deg180, Rotation::Deg270] {
            let d = DisplayOutput::new(
                9, 100, 50, 1920, 1080, SCALE_125, rot, 60_000, edid(1920, 1080, 60_000), false,
            )
            .unwrap();
            let pts = [
                (d.logical_rect.x, d.logical_rect.y),
                (d.logical_rect.x + d.logical_rect.width / 2, d.logical_rect.y + d.logical_rect.height / 2),
                (d.logical_rect.x + d.logical_rect.width - 1, d.logical_rect.y + d.logical_rect.height - 1),
            ];
            for (x, y) in pts {
                let (px, py) = d.logical_to_physical_point(x, y).unwrap();
                assert_eq!(d.physical_to_logical_point(px, py), Some((x, y)));
            }
        }

        // Window spanning Output 1 (100%) and Output 2 (150%) projects onto both outputs
        let span = RectI32::new(1820, 100, 200, 300);
        let mapped = topo.logical_to_physical_surface(span);
        assert_eq!(mapped.len(), 2);
        assert_eq!(mapped[0].0, 1);
        assert_eq!(mapped[1].0, 2);
        assert_eq!(mapped[0].1.width, 100);
        assert!(mapped[1].1.width >= 150);
    }

    #[test]
    fn hkux_02_07_mode_change_4k_to_800x600_rescues_all_windows() {
        let mut topo = DisplayTopology::new();
        let primary = DisplayOutput::new(
            1, 0, 0, 3840, 2160, SCALE_100, Rotation::Deg0, 60_000, edid(3840, 2160, 60_000), true,
        )
        .unwrap();
        let secondary = DisplayOutput::new(
            2, 3840, 0, 1920, 1080, SCALE_100, Rotation::Deg0, 60_000, edid(1920, 1080, 60_000), false,
        )
        .unwrap();
        topo.add_output(primary).unwrap();
        topo.add_output(secondary).unwrap();

        // Reject invalid scale and invalid dimensions
        assert_eq!(
            topo.change_output_mode(1, 800, 600, 60_000, 1333, Rotation::Deg0),
            Err(CompositorError::InvalidScale)
        );
        assert_eq!(
            topo.change_output_mode(1, 100, 100, 60_000, SCALE_100, Rotation::Deg0),
            Err(CompositorError::InvalidDimensions)
        );

        let mut windows = [
            RectI32::new(3000, 1500, 1200, 900),
            RectI32::new(4200, 200, 600, 400),
            RectI32::new(-500, -200, 400, 300),
        ];

        // Drop primary from 4K to 800x600 and unplug secondary
        topo.change_output_mode(1, 800, 600, 60_000, SCALE_100, Rotation::Deg0)
            .unwrap();
        assert!(topo.remove_output(2));
        topo.rescue_windows(&mut windows);

        let bounds = topo.primary_output().unwrap().logical_rect;
        assert_eq!(bounds, RectI32::new(0, 0, 800, 600));
        for w in windows {
            assert!(w.x >= bounds.x && w.y >= bounds.y);
            assert!(w.right() <= bounds.right() && w.bottom() <= bounds.bottom());
            assert!(w.width >= MIN_RESCUED_WINDOW_W && w.height >= MIN_RESCUED_WINDOW_H);
        }
    }

    #[test]
    fn hkux_02_08_thumbnail_pool_throttling_eviction_and_protected_zero_leak() {
        let cfg = ThumbnailPoolConfig {
            max_slots: 3,
            max_bytes: 2 * 10 * 10 * 4, // fits 2 thumbnails of 10x10
            max_thumb_width: 64,
            max_thumb_height: 64,
            active_interval_ms: 100,
            inactive_interval_ms: 1_000,
            offscreen_interval_ms: 5_000,
            protected_accent_rgb: 0x06B6D4,
        };
        let mut pool = ThumbnailPool::new(cfg);
        pool.register(1, ThumbnailPrivacy::Allowed, ThumbnailVisibility::Active, 0)
            .unwrap();
        pool.register(2, ThumbnailPrivacy::Allowed, ThumbnailVisibility::Offscreen, 1)
            .unwrap();
        pool.register(3, ThumbnailPrivacy::Protected, ThumbnailVisibility::Active, 2)
            .unwrap();

        // Protected surface NEVER stores pixels and always returns ProtectedPlaceholder
        assert!(!pool.needs_capture(3, 10));
        let prot_res = pool.submit_capture(3, 10, 10, vec![0xDEADBEEF; 100], 10).unwrap();
        assert_eq!(prot_res, ThumbnailCaptureOutcome::ReplacedWithProtectedPlaceholder);
        assert!(matches!(pool.get(3), Some(ThumbnailContent::ProtectedPlaceholder(_))));
        assert!(!pool.get(3).unwrap().contains_live_pixels());
        assert_eq!(pool.used_bytes(), 0);

        // First capture for surface 1 and 2 succeeds
        assert!(pool.needs_capture(1, 10));
        assert!(matches!(
            pool.submit_capture(1, 10, 10, vec![0x112233; 100], 10).unwrap(),
            ThumbnailCaptureOutcome::Captured { generation: 1, bytes: 400 }
        ));
        assert!(matches!(
            pool.submit_capture(2, 10, 10, vec![0x445566; 100], 20).unwrap(),
            ThumbnailCaptureOutcome::Captured { generation: 1, bytes: 400 }
        ));
        assert_eq!(pool.used_bytes(), 800);

        // Dirty invalidation + offscreen throttling
        pool.mark_dirty(1);
        pool.mark_dirty(2);
        assert!(!pool.needs_capture(1, 50)); // < 100ms
        assert_eq!(
            pool.submit_capture(1, 10, 10, vec![0; 100], 50).unwrap(),
            ThumbnailCaptureOutcome::Throttled
        );
        assert!(pool.needs_capture(1, 110)); // >= 100ms
        assert!(!pool.needs_capture(2, 4_000)); // offscreen < 5000ms
        assert!(pool.needs_capture(2, 5_020)); // offscreen >= 5000ms

        // Transitioning live surface 1 to Protected immediately scrubs pixels & frees bytes
        assert!(pool.set_privacy(1, ThumbnailPrivacy::Protected));
        assert!(matches!(pool.get(1), Some(ThumbnailContent::ProtectedPlaceholder(_))));
        assert_eq!(pool.used_bytes(), 400);

        // Privacy opt-out returns OptOutPlaceholder with zero stored pixels
        assert!(pool.set_privacy(2, ThumbnailPrivacy::OptOut));
        assert_eq!(pool.used_bytes(), 0);
        assert_eq!(
            pool.submit_capture(2, 10, 10, vec![0xAABBCC; 100], 6_000).unwrap(),
            ThumbnailCaptureOutcome::ReplacedWithOptOutPlaceholder
        );

        // LRU byte-budget eviction keeps used_bytes <= max_bytes
        let mut lru = ThumbnailPool::new(cfg);
        lru.register(10, ThumbnailPrivacy::Allowed, ThumbnailVisibility::Active, 1).unwrap();
        lru.register(11, ThumbnailPrivacy::Allowed, ThumbnailVisibility::Active, 2).unwrap();
        lru.register(12, ThumbnailPrivacy::Allowed, ThumbnailVisibility::Active, 3).unwrap();
        lru.submit_capture(10, 10, 10, vec![1; 100], 10).unwrap();
        lru.submit_capture(11, 10, 10, vec![2; 100], 20).unwrap();
        let _ = lru.touch_and_get(10, 25); // 11 is now LRU
        lru.submit_capture(12, 10, 10, vec![3; 100], 30).unwrap();
        assert_eq!(lru.used_bytes(), 800);
        assert!(lru.get(10).unwrap().contains_live_pixels());
        assert!(!lru.get(11).unwrap().contains_live_pixels());
        assert!(lru.get(12).unwrap().contains_live_pixels());
        assert!(lru.remove(10));
        assert!(lru.remove(12));
        assert_eq!(lru.used_bytes(), 0);
    }

    #[test]
    fn hkux_02_09_wallpaper_fit_crop_slideshow_and_low_power_pause() {
        let mut pol = WallpaperPolicy::default_static();
        let mut m1 = MonitorWallpaper::static_default(1);
        m1.fit = WallpaperFit::Fill;
        m1.animated_enabled = true;
        m1.slideshow_interval_ms = 30_000;
        m1.slideshow_items = vec![
            WallpaperMedia::Animated { asset_id: 1, target_fps: 30 },
            WallpaperMedia::Preset(2),
        ];
        pol.assign_monitor(m1);

        let mut m2 = MonitorWallpaper::static_default(2);
        m2.fit = WallpaperFit::Crop;
        m2.crop_rect = Some(RectU32::new(100, 50, 800, 600));
        pol.assign_monitor(m2);

        // Normal conditions: animated wallpaper renders and ticks
        let p_norm = pol.evaluate_frame(1, 3840, 2160, 1920, 1080, AmbientConditions::default());
        assert!(p_norm.should_render && p_norm.animate_tick);
        assert_eq!(p_norm.pause_reason, WallpaperPauseReason::None);

        // Battery, reduced-motion, focus mode pause animation but keep static render
        let p_bat = pol.evaluate_frame(1, 3840, 2160, 1920, 1080, AmbientConditions { on_battery: true, ..Default::default() });
        assert!(p_bat.should_render && !p_bat.animate_tick && p_bat.pause_reason == WallpaperPauseReason::Battery);
        let p_rm = pol.evaluate_frame(1, 3840, 2160, 1920, 1080, AmbientConditions { reduced_motion: true, ..Default::default() });
        assert!(p_rm.should_render && !p_rm.animate_tick && p_rm.pause_reason == WallpaperPauseReason::ReducedMotion);
        let p_foc = pol.evaluate_frame(1, 3840, 2160, 1920, 1080, AmbientConditions { focus_mode: true, ..Default::default() });
        assert!(p_foc.should_render && !p_foc.animate_tick && p_foc.pause_reason == WallpaperPauseReason::FocusMode);

        // Occluded & fullscreen guarantee ZERO GPU work (should_render == false)
        let p_occ = pol.evaluate_frame(1, 3840, 2160, 1920, 1080, AmbientConditions { occluded: true, ..Default::default() });
        assert!(!p_occ.should_render && !p_occ.animate_tick && p_occ.pause_reason == WallpaperPauseReason::Occluded);
        let p_fs = pol.evaluate_frame(1, 3840, 2160, 1920, 1080, AmbientConditions { fullscreen_active: true, ..Default::default() });
        assert!(!p_fs.should_render && !p_fs.animate_tick && p_fs.pause_reason == WallpaperPauseReason::Fullscreen);

        // Slideshow advances when unpaused and due, blocked when occluded/battery
        assert!(!pol.advance_slideshow(1, 30_000, AmbientConditions { occluded: true, ..Default::default() }));
        assert!(!pol.advance_slideshow(1, 10_000, AmbientConditions::default()));
        assert!(pol.advance_slideshow(1, 30_000, AmbientConditions::default()));
        assert_eq!(pol.monitor_config(1).unwrap().slideshow_index, 1);

        // Verify all 5 fit modes produce valid aspect-preserving geometry
        let (fs, fd) = WallpaperPolicy::compute_fit_rects(WallpaperFit::Fit, 1920, 1080, 1000, 1000, None).unwrap();
        assert_eq!(fs, RectU32::new(0, 0, 1920, 1080));
        assert_eq!(fd.width, 1000);
        assert_eq!(fd.height, 562);
        let (cs, cd) = WallpaperPolicy::compute_fit_rects(WallpaperFit::Center, 400, 300, 1000, 800, None).unwrap();
        assert_eq!(cs, RectU32::new(0, 0, 400, 300));
        assert_eq!(cd, RectI32::new(300, 250, 400, 300));
        let p_crop = pol.evaluate_frame(2, 1920, 1080, 1280, 720, AmbientConditions::default());
        assert_eq!(p_crop.src_rect, RectU32::new(100, 50, 800, 600));
        assert_eq!(p_crop.dst_rect, RectI32::new(0, 0, 1280, 720));
    }

    #[test]
    fn hkux_02_14_pixel_formats_stride_premul_flip_hdr_and_capture_guard() {
        let caps = ColorCapabilities::honest_default();
        assert_eq!(caps.hdr, HdrSupport::Unsupported);
        assert_eq!(caps.color_space, ColorSpace::Srgb8);
        assert_eq!(caps.supported_formats.len(), 5);

        // Stride validation catches undersized, misaligned, 0-size, and overflow
        assert_eq!(PixelFormat::Bgra8888Premul.validate_stride(100, 50, 400), Ok(20_000));
        assert_eq!(PixelFormat::Bgra8888Premul.validate_stride(100, 50, 396), Err(CompositorError::InvalidStride));
        assert_eq!(PixelFormat::Bgra8888Premul.validate_stride(100, 50, 402), Err(CompositorError::InvalidStride));
        assert_eq!(PixelFormat::Rgbx8888.validate_stride(0, 50, 400), Err(CompositorError::InvalidDimensions));
        assert_eq!(PixelFormat::Rgbx8888.validate_stride(u32::MAX, 2, 4), Err(CompositorError::Overflow));

        // Straight -> premultiplied alpha + BGR channel swizzle
        assert_eq!(straight_to_premul_rgba([200, 100, 50, 128]), [100, 50, 25, 128]);
        assert_eq!(straight_to_premul_rgba([255, 255, 255, 0]), [0, 0, 0, 0]);
        assert_eq!(
            convert_pixel([200, 100, 50, 128], PixelFormat::Rgba8888Straight, PixelFormat::Bgra8888Premul),
            [25, 50, 100, 128]
        );
        assert_eq!(
            convert_pixel([10, 20, 30, 0], PixelFormat::Rgbx8888, PixelFormat::Bgrx8888),
            [30, 20, 10, 255]
        );

        // Buffer conversion with bottom-up flip_y (Win32 DIB -> top-down compositor)
        let src = [
            // Row 0 (bottom in DIB): red straight alpha=255, green straight alpha=128
            255, 0, 0, 255,   0, 200, 0, 128,
            // Row 1 (top in DIB): blue straight alpha=255, white straight alpha=0
            0, 0, 255, 255,   255, 255, 255, 0,
        ];
        let mut dst = [0u8; 16];
        convert_buffer(
            &src, 2, 2, 8, PixelFormat::Rgba8888Straight,
            &mut dst, 8, PixelFormat::Bgra8888Premul, true,
        )
        .unwrap();
        assert_eq!(&dst[0..8], &[255, 0, 0, 255, 0, 0, 0, 0]);
        assert_eq!(&dst[8..16], &[0, 0, 255, 255, 0, 100, 0, 128]);

        // Cross-ABI capture permission guard
        let shell = CaptureCaller { client_id: 1, abi: ClientAbi::Native, is_compositor_shell: true, is_root: false, has_capture_grant: false };
        let foreign = CaptureCaller { client_id: 2, abi: ClientAbi::Win32, is_compositor_shell: false, is_root: false, has_capture_grant: false };
        let owner = CaptureCaller { client_id: 3, abi: ClientAbi::LinuxWayland, is_compositor_shell: false, is_root: false, has_capture_grant: false };

        let protected_target = CaptureTarget { owner_client_id: 3, abi: ClientAbi::LinuxWayland, protected: true, private_capture_blocked: false, privacy_opt_out: false };
        assert_eq!(can_capture_surface(&shell, &protected_target, CaptureKind::Thumbnail), CaptureDecision::DenyProtected);
        assert_eq!(can_capture_surface(&owner, &protected_target, CaptureKind::Screenshot), CaptureDecision::DenyProtected);

        let private_target = CaptureTarget { owner_client_id: 3, abi: ClientAbi::LinuxWayland, protected: false, private_capture_blocked: true, privacy_opt_out: false };
        assert_eq!(can_capture_surface(&shell, &private_target, CaptureKind::Screenshot), CaptureDecision::DenyPrivate);
        assert_eq!(can_capture_surface(&foreign, &private_target, CaptureKind::Screenshot), CaptureDecision::DenyPrivate);
        assert_eq!(can_capture_surface(&owner, &private_target, CaptureKind::Screenshot), CaptureDecision::Allow);

        let normal_target = CaptureTarget { owner_client_id: 3, abi: ClientAbi::LinuxWayland, protected: false, private_capture_blocked: false, privacy_opt_out: false };
        assert_eq!(can_capture_surface(&shell, &normal_target, CaptureKind::Thumbnail), CaptureDecision::Allow);
        assert_eq!(can_capture_surface(&foreign, &normal_target, CaptureKind::Screenshot), CaptureDecision::DenyUnauthorized);
    }

    #[test]
    fn hkux_02_15_surface_validation_quotas_isolation_and_full_reclamation() {
        let mut reg = SurfaceRegistry::new(RegistryPolicy {
            max_surface_bytes: MAX_SURFACE_BYTES,
            max_surfaces_per_app: 3,
            max_bytes_per_app: 16 * 1024 * 1024,
            max_missed_deadlines: 3,
            max_malformed_submits: 3,
            max_pending_frames: 2,
        });
        reg.register_client(1, ClientAbi::Native).unwrap();
        reg.register_client(2, ClientAbi::Win32).unwrap();

        let good_spec = |buf_id: u64| SurfaceSpec {
            width: 1024,
            height: 1024,
            stride_bytes: 4096,
            format: PixelFormat::Bgra8888Premul,
            buffer_id: buf_id,
            protected: false,
            private_capture_blocked: false,
        };

        // Healthy client 1 creates a 4 MiB surface
        let s1 = reg.create_surface(1, good_spec(100), 1).unwrap();
        assert_eq!(reg.client_memory_bytes(1), 4 * 1024 * 1024);

        // Client 2 cannot hijack client 1's buffer_id
        assert_eq!(
            reg.create_surface(2, good_spec(100), 2),
            Err(CompositorError::BufferOwnershipViolation)
        );
        // Oversized (>64 MiB), zero-size, and overflowing surfaces fail safely
        let oversized = SurfaceSpec { width: 4096, height: 4097, stride_bytes: 16384, format: PixelFormat::Rgba8888Premul, buffer_id: 200, protected: false, private_capture_blocked: false };
        assert_eq!(reg.create_surface(2, oversized, 3), Err(CompositorError::SurfaceTooLarge));
        // Third malformed submit (zero-size) auto-disconnects client 2!
        let zero = SurfaceSpec { width: 0, height: 100, stride_bytes: 400, format: PixelFormat::Rgbx8888, buffer_id: 201, protected: false, private_capture_blocked: false };
        assert_eq!(reg.create_surface(2, zero, 4), Err(CompositorError::InvalidDimensions));
        assert_eq!(reg.client_health(2), Some(ClientHealth::UnhealthyDisconnected));
        assert_eq!(reg.create_surface(2, good_spec(202), 5), Err(CompositorError::ClientDisconnected));

        // Unrelated client 1 is completely unaffected
        assert_eq!(reg.client_health(1), Some(ClientHealth::Healthy));
        reg.commit_surface(1, s1, good_spec(101), 10).unwrap();
        reg.commit_surface(1, s1, good_spec(102), 11).unwrap();
        assert_eq!(reg.commit_surface(1, s1, good_spec(103), 12), Err(CompositorError::FrameQueueFull));
        assert!(reg.complete_frame(s1));

        // Frozen client 3 disconnected on missed deadlines with 100% memory reclamation
        reg.register_client(3, ClientAbi::LinuxWayland).unwrap();
        let _s3a = reg.create_surface(3, good_spec(301), 20).unwrap();
        let _s3b = reg.create_surface(3, good_spec(302), 21).unwrap();
        assert_eq!(reg.client_memory_bytes(3), 8 * 1024 * 1024);
        assert_eq!(reg.record_missed_deadline(3), Some(ClientHealth::Healthy));
        assert_eq!(reg.record_missed_deadline(3), Some(ClientHealth::Degraded));
        assert_eq!(reg.record_missed_deadline(3), Some(ClientHealth::UnhealthyDisconnected));
        assert_eq!(reg.client_memory_bytes(3), 0);
        assert_eq!(reg.total_memory_bytes(), 4 * 1024 * 1024); // only client 1 remains

        // Repeated open-close cycles return memory to exactly 0
        reg.destroy_surface(1, s1).unwrap();
        assert_eq!(reg.total_memory_bytes(), 0);
        assert_eq!(reg.active_surface_count(), 0);
        assert_eq!(reg.active_buffer_count(), 0);
        for cycle in 0..20u64 {
            let sid = reg.create_surface(1, good_spec(1000 + cycle), cycle).unwrap();
            assert_eq!(reg.destroy_surface(1, sid), Ok(4 * 1024 * 1024));
        }
        assert_eq!(reg.total_memory_bytes(), 0);
        assert_eq!(reg.client_memory_bytes(1), 0);
    }

    #[test]
    fn hkux_03_08_per_surface_protected_and_private_redaction_never_leaks_pixels() {
        let (cw, ch) = (32usize, 24usize);
        let mut canvas = vec![0x0011_2233u32; cw * ch];
        // Paint secret pixels inside protected window [4..14, 4..12)
        for y in 4..12 {
            for x in 4..14 {
                canvas[y * cw + x] = 0x00DE_ADBE;
            }
        }
        // Paint secret pixels inside foreign private window [18..28, 8..18)
        for y in 8..18 {
            for x in 18..28 {
                canvas[y * cw + x] = 0x00CA_FE01;
            }
        }
        let caller = CaptureCaller {
            client_id: 1000,
            abi: ClientAbi::Native,
            is_compositor_shell: true,
            is_root: false,
            has_capture_grant: true,
        };
        let surfaces = [
            CaptureSurfaceRect {
                rect: RectI32::new(4, 4, 10, 8),
                target: CaptureTarget {
                    owner_client_id: 1000,
                    abi: ClientAbi::Native,
                    protected: true,
                    private_capture_blocked: false,
                    privacy_opt_out: false,
                },
            },
            CaptureSurfaceRect {
                rect: RectI32::new(18, 8, 10, 10),
                target: CaptureTarget {
                    owner_client_id: 2000,
                    abi: ClientAbi::Win32,
                    protected: false,
                    private_capture_blocked: true,
                    privacy_opt_out: false,
                },
            },
            // Normal visible window must NOT be redacted
            CaptureSurfaceRect {
                rect: RectI32::new(0, 0, 4, 4),
                target: CaptureTarget {
                    owner_client_id: 2000,
                    abi: ClientAbi::LinuxWayland,
                    protected: false,
                    private_capture_blocked: false,
                    privacy_opt_out: false,
                },
            },
        ];
        let bg = [0x18, 0x1B, 0x24];
        let stripe = [0x26, 0x2B, 0x38];
        let res = capture_canvas_rgb(
            cw,
            ch,
            &canvas,
            RectU32::new(0, 0, cw as u32, ch as u32),
            &caller,
            &surfaces,
            None,
            bg,
            stripe,
        )
        .expect("capture");
        assert_eq!((res.width, res.height), (cw, ch));
        assert_eq!(res.redacted_surfaces, 2);
        assert!(!res.full_redacted);
        // Zero secret pixels anywhere in captured RGB buffer
        for chunk in res.rgb.chunks_exact(3) {
            assert_ne!(chunk, [0xDE, 0xAD, 0xBE], "protected pixel leaked");
            assert_ne!(chunk, [0xCA, 0xFE, 0x01], "private pixel leaked");
        }
        // Unredacted pixel at (0,0) preserved verbatim
        assert_eq!(&res.rgb[0..3], &[0x11, 0x22, 0x33]);
        // Redacted pixel at (6,6) uses placeholder palette
        let idx = (6 * cw + 6) * 3;
        let px = &res.rgb[idx..idx + 3];
        assert!(px == bg || px == stripe);

        // Capture strictly inside the protected window -> full_redacted == true
        let full = capture_canvas_rgb(
            cw,
            ch,
            &canvas,
            RectU32::new(4, 4, 10, 8),
            &caller,
            &surfaces,
            None,
            bg,
            stripe,
        )
        .expect("full redacted");
        assert_eq!(full.redacted_surfaces, 1);
        assert!(full.full_redacted);
    }

    #[test]
    fn hkux_03_08_mixed_dpi_region_capture_projection_and_scaled_redaction() {
        let mut topo = DisplayTopology::new();
        let out1 = DisplayOutput::new(
            1, 0, 0, 1920, 1080, SCALE_100, Rotation::Deg0, 60_000, edid(1920, 1080, 60_000), true,
        )
        .unwrap();
        let out2 = DisplayOutput::new(
            2, 1920, 0, 3840, 2160, SCALE_150, Rotation::Deg0, 60_000, edid(3840, 2160, 60_000), false,
        )
        .unwrap();
        let out3 = DisplayOutput::new(
            3, 4480, 0, 2560, 1440, SCALE_125, Rotation::Deg0, 60_000, edid(2560, 1440, 60_000), false,
        )
        .unwrap();
        let out4 = DisplayOutput::new(
            4, 6528, 0, 3840, 2160, SCALE_200, Rotation::Deg0, 60_000, edid(3840, 2160, 60_000), false,
        )
        .unwrap();
        topo.add_output(out1.clone()).unwrap();
        topo.add_output(out2.clone()).unwrap();
        topo.add_output(out3).unwrap();
        topo.add_output(out4).unwrap();

        // Reverse drag normalization
        let norm = normalize_capture_rect(200, 150, 101, 51, RectI32::new(0, 0, 1920, 1080)).unwrap();
        assert_eq!(norm, RectI32::new(101, 51, 100, 100));

        // Exact scaled dimensions per DPI
        assert_eq!(
            map_capture_rect_to_output(&out1, RectI32::new(10, 20, 100, 80)),
            Some(RectU32::new(10, 20, 100, 80))
        );
        assert_eq!(
            map_capture_rect_to_output(&out2, RectI32::new(1920 + 20, 40, 100, 80)),
            Some(RectU32::new(30, 60, 150, 120))
        );
        let p3 = project_capture_region(&topo, RectI32::new(4480, 0, 100, 80));
        assert_eq!(p3.len(), 1);
        assert_eq!(p3[0].output_id, 3);
        assert_eq!(p3[0].scale_permille, SCALE_125);
        assert_eq!(p3[0].physical_rect, RectU32::new(0, 0, 125, 100));

        let p4 = project_capture_region(&topo, RectI32::new(6528 + 10, 10, 50, 40));
        assert_eq!(p4.len(), 1);
        assert_eq!(p4[0].physical_rect, RectU32::new(20, 20, 100, 80));

        // Cross-monitor capture spanning Output 1 (100%) and Output 2 (150%)
        let span = project_capture_region(&topo, RectI32::new(1820, 100, 200, 100));
        assert_eq!(span.len(), 2);
        assert_eq!(span[0].output_id, 1);
        assert_eq!(span[0].physical_rect, RectU32::new(1820, 100, 100, 100));
        assert_eq!(span[1].output_id, 2);
        assert_eq!(span[1].physical_rect, RectU32::new(0, 150, 150, 150));

        // Scaled protected surface redaction on a 150% output (logical 20x20 -> physical 30x30)
        let small_out = DisplayOutput::new(
            9, 0, 0, 800, 600, SCALE_150, Rotation::Deg0, 60_000, edid(800, 600, 60_000), true,
        )
        .unwrap();
        let mut fb = vec![0x0022_4466u32; 60 * 60];
        for y in 15..45 {
            for x in 15..45 {
                fb[y * 60 + x] = 0x00FF_00FF;
            }
        }
        let caller = CaptureCaller {
            client_id: 1,
            abi: ClientAbi::Native,
            is_compositor_shell: true,
            is_root: false,
            has_capture_grant: true,
        };
        let prot = [CaptureSurfaceRect {
            rect: RectI32::new(10, 10, 20, 20), // physical [15..45, 15..45)
            target: CaptureTarget {
                owner_client_id: 1,
                abi: ClientAbi::Native,
                protected: true,
                private_capture_blocked: false,
                privacy_opt_out: false,
            },
        }];
        let cap = capture_canvas_rgb(
            60,
            60,
            &fb,
            RectU32::new(0, 0, 60, 60),
            &caller,
            &prot,
            Some(&small_out),
            [0x10, 0x10, 0x10],
            [0x20, 0x20, 0x20],
        )
        .unwrap();
        assert_eq!(cap.redacted_surfaces, 1);
        for chunk in cap.rgb.chunks_exact(3) {
            assert_ne!(chunk, [0xFF, 0x00, 0xFF], "scaled protected pixel leaked");
        }
        assert_eq!(&cap.rgb[0..3], &[0x22, 0x44, 0x66]);
    }

    #[test]
    fn hkux_03_08_honest_screen_recorder_reports_no_encoder() {
        let caps = ScreenRecorderCaps::probe();
        assert!(!caps.available);
        assert_eq!(caps.backend, VideoEncoderBackend::None);
        assert_eq!(caps.status, ScreenRecorderStatus::UnavailableNoEncoder);
        assert_eq!(caps.try_start(), Err(ScreenRecorderStatus::UnavailableNoEncoder));
        assert!(caps.reason().contains("No video encoder"));
    }
}
