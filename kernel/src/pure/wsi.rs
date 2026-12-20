//! Pure Vulkan WSI swapchain state machine (`ST-GFX-02`).
//! Manages surface-bound swapchain images, present modes, damage rectangles,
//! vsync counters, and out-of-date recreation without `unsafe` or `std`.

extern crate alloc;

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use crate::compositor::{HdrSupport, PixelFormat, MAX_SURFACE_BYTES};

/// Maximum number of images permitted in a single swapchain.
pub const MAX_SWAPCHAIN_IMAGES: u32 = 8;
/// Maximum number of damage rectangles retained per presentation.
pub const MAX_DAMAGE_RECTS: usize = 32;

/// Opaque window/display surface identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SurfaceId(pub u32);

/// Vulkan WSI presentation mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentMode {
    /// Strict FIFO queue synchronized to vsync.
    Fifo,
    /// Single pending slot; newer presents replace an unpresented pending image.
    Mailbox,
    /// Present immediately without waiting for vsync.
    Immediate,
}

/// Axis-aligned dirty region in surface pixel coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DamageRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Configuration for creating or recreating a swapchain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwapchainConfig {
    pub surface: SurfaceId,
    pub width: u32,
    pub height: u32,
    pub image_count: u32,
    pub present_mode: PresentMode,
}

/// Lifecycle state of an individual swapchain image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwapchainImageState {
    Available,
    Acquired,
    Queued,
    Presenting,
}

/// Metadata for a single swapchain image slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwapchainImage {
    pub index: u32,
    pub width: u32,
    pub height: u32,
    pub state: SwapchainImageState,
    pub generation: u64,
}

/// Surface lifecycle state for WSI swapchain integration (HKUX-02-14/15).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WsiSurfaceLifecycle {
    Active,
    OutOfDate,
    Destroyed,
}

/// Negotiated pixel format, stride, HDR, and protection contract for a swapchain (HKUX-02-14).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwapchainFormatContract {
    pub format: PixelFormat,
    pub stride_bytes: u32,
    pub hdr: HdrSupport,
    pub protected: bool,
    pub flip_y: bool,
}

impl SwapchainFormatContract {
    /// Validate stride alignment, overflow, 64 MiB per-surface cap, and honest HDR support.
    pub fn validate(&self, width: u32, height: u32) -> Result<u64, WsiError> {
        if !matches!(self.hdr, HdrSupport::Unsupported) {
            return Err(WsiError::UnsupportedHdr);
        }
        let bytes = self
            .format
            .validate_stride(width, height, self.stride_bytes)
            .map_err(|e| match e {
                crate::compositor::CompositorError::Overflow => WsiError::Overflow,
                crate::compositor::CompositorError::InvalidStride => WsiError::InvalidStride,
                _ => WsiError::InvalidConfig,
            })?;
        if bytes > MAX_SURFACE_BYTES {
            return Err(WsiError::SurfaceTooLarge);
        }
        Ok(bytes)
    }
}

/// Errors returned by WSI swapchain operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WsiError {
    InvalidConfig,
    OutOfDate,
    NoAvailableImage,
    InvalidImageIndex,
    ImageNotAcquired,
    InvalidDamageRect,
    TooManyDamageRects,
    Overflow,
    InvalidStride,
    SurfaceTooLarge,
    UnsupportedHdr,
    SurfaceDestroyed,
}

/// Outcome of a `queue_present` call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresentResult {
    pub image_index: u32,
    pub vsync_counter: u64,
    pub damage_count: usize,
    pub replaced_pending: Option<u32>,
}

/// Pure Vulkan WSI swapchain state machine.
#[derive(Clone, Debug)]
pub struct WsiSwapchain {
    config: SwapchainConfig,
    images: Vec<SwapchainImage>,
    present_queue: VecDeque<u32>,
    presenting_index: Option<u32>,
    next_acquire_cursor: usize,
    vsync_counter: u64,
    generation: u64,
    out_of_date: bool,
    destroyed: bool,
    format_contract: Option<SwapchainFormatContract>,
    last_damage: Vec<DamageRect>,
}

impl WsiSwapchain {
    /// Validate `config` and construct a new swapchain with all images `Available`.
    pub fn new(config: SwapchainConfig) -> Result<Self, WsiError> {
        Self::validate_config(&config)?;
        let images = Self::build_images(&config, 1);
        Ok(Self {
            config,
            images,
            present_queue: VecDeque::new(),
            presenting_index: None,
            next_acquire_cursor: 0,
            vsync_counter: 0,
            generation: 1,
            out_of_date: false,
            destroyed: false,
            format_contract: None,
            last_damage: Vec::new(),
        })
    }

    fn validate_config(config: &SwapchainConfig) -> Result<(), WsiError> {
        if config.width == 0
            || config.height == 0
            || config.image_count < 2
            || config.image_count > MAX_SWAPCHAIN_IMAGES
        {
            return Err(WsiError::InvalidConfig);
        }
        config
            .width
            .checked_mul(config.height)
            .ok_or(WsiError::Overflow)?;
        Ok(())
    }

    fn build_images(config: &SwapchainConfig, generation: u64) -> Vec<SwapchainImage> {
        (0..config.image_count)
            .map(|index| SwapchainImage {
                index,
                width: config.width,
                height: config.height,
                state: SwapchainImageState::Available,
                generation,
            })
            .collect()
    }

    fn validate_damage(&self, damage: &[DamageRect]) -> Result<(), WsiError> {
        if damage.len() > MAX_DAMAGE_RECTS {
            return Err(WsiError::TooManyDamageRects);
        }
        for rect in damage {
            let x_end = rect
                .x
                .checked_add(rect.width)
                .ok_or(WsiError::Overflow)?;
            let y_end = rect
                .y
                .checked_add(rect.height)
                .ok_or(WsiError::Overflow)?;
            if x_end > self.config.width || y_end > self.config.height {
                return Err(WsiError::InvalidDamageRect);
            }
        }
        Ok(())
    }

    /// Acquire the next available swapchain image index in round-robin order.
    pub fn acquire_next_image(&mut self) -> Result<u32, WsiError> {
        if self.destroyed {
            return Err(WsiError::SurfaceDestroyed);
        }
        if self.out_of_date {
            return Err(WsiError::OutOfDate);
        }
        let len = self.images.len();
        for offset in 0..len {
            let idx = (self.next_acquire_cursor + offset) % len;
            if self.images[idx].state == SwapchainImageState::Available {
                self.images[idx].state = SwapchainImageState::Acquired;
                self.next_acquire_cursor = (idx + 1) % len;
                return Ok(self.images[idx].index);
            }
        }
        Err(WsiError::NoAvailableImage)
    }

    /// Queue an acquired image for presentation with optional damage rectangles.
    pub fn queue_present(
        &mut self,
        image_index: u32,
        damage: &[DamageRect],
    ) -> Result<PresentResult, WsiError> {
        if self.destroyed {
            return Err(WsiError::SurfaceDestroyed);
        }
        if self.out_of_date {
            return Err(WsiError::OutOfDate);
        }
        let idx = usize::try_from(image_index).map_err(|_| WsiError::InvalidImageIndex)?;
        let img = self.images.get(idx).ok_or(WsiError::InvalidImageIndex)?;
        if img.state != SwapchainImageState::Acquired {
            return Err(WsiError::ImageNotAcquired);
        }
        self.validate_damage(damage)?;

        self.last_damage.clear();
        self.last_damage.extend_from_slice(damage);

        let mut replaced_pending = None;
        match self.config.present_mode {
            PresentMode::Fifo => {
                self.images[idx].state = SwapchainImageState::Queued;
                self.present_queue.push_back(image_index);
                self.advance_vsync()?;
            }
            PresentMode::Mailbox => {
                if let Some(old_pending) = self.present_queue.pop_front() {
                    self.images[old_pending as usize].state = SwapchainImageState::Available;
                    replaced_pending = Some(old_pending);
                }
                self.images[idx].state = SwapchainImageState::Queued;
                self.present_queue.push_back(image_index);
            }
            PresentMode::Immediate => {
                if let Some(prev) = self.presenting_index.replace(image_index) {
                    self.images[prev as usize].state = SwapchainImageState::Available;
                }
                self.images[idx].state = SwapchainImageState::Presenting;
            }
        }

        Ok(PresentResult {
            image_index,
            vsync_counter: self.vsync_counter,
            damage_count: damage.len(),
            replaced_pending,
        })
    }

    /// Advance one vsync tick, promoting the head of the present queue to `Presenting`.
    pub fn advance_vsync(&mut self) -> Result<u64, WsiError> {
        self.vsync_counter = self
            .vsync_counter
            .checked_add(1)
            .ok_or(WsiError::Overflow)?;
        if let Some(next_idx) = self.present_queue.pop_front() {
            if let Some(prev) = self.presenting_index.replace(next_idx) {
                self.images[prev as usize].state = SwapchainImageState::Available;
            }
            self.images[next_idx as usize].state = SwapchainImageState::Presenting;
        }
        Ok(self.vsync_counter)
    }

    /// Mark this swapchain out of date (e.g. after surface resize), blocking acquire/present.
    pub fn mark_out_of_date(&mut self) {
        self.out_of_date = true;
    }

    /// Recreate the swapchain with a new configuration, bumping generation and resetting images.
    pub fn recreate(&mut self, new_config: SwapchainConfig) -> Result<(), WsiError> {
        if self.destroyed {
            return Err(WsiError::SurfaceDestroyed);
        }
        Self::validate_config(&new_config)?;
        let next_gen = self
            .generation
            .checked_add(1)
            .ok_or(WsiError::Overflow)?;
        self.config = new_config;
        self.generation = next_gen;
        self.images = Self::build_images(&new_config, next_gen);
        self.present_queue.clear();
        self.presenting_index = None;
        self.next_acquire_cursor = 0;
        self.out_of_date = false;
        self.format_contract = None;
        self.last_damage.clear();
        Ok(())
    }

    /// Negotiate and validate the pixel format, stride, HDR, and protection contract for this swapchain.
    pub fn set_format_contract(&mut self, contract: SwapchainFormatContract) -> Result<u64, WsiError> {
        if self.destroyed {
            return Err(WsiError::SurfaceDestroyed);
        }
        let bytes = contract.validate(self.config.width, self.config.height)?;
        self.format_contract = Some(contract);
        Ok(bytes)
    }

    pub fn format_contract(&self) -> Option<SwapchainFormatContract> {
        self.format_contract
    }

    /// Permanently destroy this swapchain surface, releasing all queued and active images.
    pub fn destroy(&mut self) {
        self.destroyed = true;
        self.out_of_date = true;
        self.present_queue.clear();
        self.presenting_index = None;
        self.images.clear();
        self.last_damage.clear();
        self.format_contract = None;
    }

    pub fn lifecycle(&self) -> WsiSurfaceLifecycle {
        if self.destroyed {
            WsiSurfaceLifecycle::Destroyed
        } else if self.out_of_date {
            WsiSurfaceLifecycle::OutOfDate
        } else {
            WsiSurfaceLifecycle::Active
        }
    }

    pub fn config(&self) -> SwapchainConfig {
        self.config
    }

    pub fn images(&self) -> &[SwapchainImage] {
        &self.images
    }

    pub fn vsync_counter(&self) -> u64 {
        self.vsync_counter
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn is_out_of_date(&self) -> bool {
        self.out_of_date
    }

    pub fn last_damage(&self) -> &[DamageRect] {
        &self.last_damage
    }
}

// ============================================================================
// HKUX-02-13: Foreign App GPU, Fullscreen & Device-Loss Arbitration
// ============================================================================

/// Maximum concurrent swapchains tracked by `FullscreenArbiter`.
pub const MAX_ARBITER_SWAPCHAINS: usize = 64;

/// Originating ABI / graphics API stack of a swapchain surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwapchainClientKind {
    Native,
    Win32Dxgi,
    LinuxWaylandVulkan,
}

/// Honest GPU feature-level classification (never claims unsupported HW 3D / RT).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuFeatureLevel {
    SoftwareFb,
    Virtio2d,
    D3d11Software,
    Vulkan13Software,
    Hardware3dUnsupported,
    RayTracingUnsupported,
}

impl GpuFeatureLevel {
    pub const fn is_supported(self) -> bool {
        matches!(
            self,
            Self::SoftwareFb | Self::Virtio2d | Self::D3d11Software | Self::Vulkan13Software
        )
    }

    pub const fn diagnostic(self) -> &'static str {
        match self {
            Self::SoftwareFb => "Software linear framebuffer active",
            Self::Virtio2d => "VirtIO-GPU 2D scanout active",
            Self::D3d11Software => "D3D11 software adapter active",
            Self::Vulkan13Software => "Vulkan 1.3 clean-room software ICD active",
            Self::Hardware3dUnsupported => "Hardware 3D GPU acceleration is unsupported on this host",
            Self::RayTracingUnsupported => "Hardware ray tracing is unsupported on this host",
        }
    }
}

/// Emergency shell shortcuts that MUST remain routable even during exclusive fullscreen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmergencyShellKey {
    AltTab,
    CtrlEsc,
    Super,
}

/// Key routing decision returned by `FullscreenArbiter::route_key`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArbiterKeyRoute {
    ShellEmergency(EmergencyShellKey),
    FullscreenApp(SurfaceId),
    DesktopCompositor,
}

/// Compositor effect policy chosen by the arbiter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompositorEffectPolicy {
    Normal,
    BypassForFullscreen,
    ReducedSoftwareFallback,
}

/// Active presentation backend state after optional GPU device-loss recovery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArbiterBackend {
    Active,
    SoftwareFallback { device_loss_count: u32 },
}

/// Tracked swapchain entry inside `FullscreenArbiter`.
#[derive(Clone, Debug)]
pub struct RegisteredSwapchain {
    pub surface: SurfaceId,
    pub client: SwapchainClientKind,
    pub feature_level: GpuFeatureLevel,
    pub fullscreen: bool,
    pub focused: bool,
    pub swapchain: WsiSwapchain,
}

/// Summary produced when recovering from a GPU device-loss event without killing apps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceLossReport {
    pub recovered_to_software: bool,
    pub invalidated_surfaces: Vec<SurfaceId>,
    pub killed_apps: usize,
    pub device_loss_count: u32,
}

/// Arbitrates concurrent Native + Win32/DXGI + Linux/Wayland/Vulkan swapchains,
/// fullscreen effect bypass, guaranteed emergency key escape, and GPU device-loss recovery.
#[derive(Clone, Debug)]
pub struct FullscreenArbiter {
    backend: ArbiterBackend,
    swapchains: Vec<RegisteredSwapchain>,
    unsupported_reports: Vec<(SurfaceId, GpuFeatureLevel, &'static str)>,
}

impl Default for FullscreenArbiter {
    fn default() -> Self {
        Self::new()
    }
}

impl FullscreenArbiter {
    pub const fn new() -> Self {
        Self {
            backend: ArbiterBackend::Active,
            swapchains: Vec::new(),
            unsupported_reports: Vec::new(),
        }
    }

    pub const fn backend(&self) -> ArbiterBackend {
        self.backend
    }

    pub fn unsupported_feature_reports(&self) -> &[(SurfaceId, GpuFeatureLevel, &'static str)] {
        &self.unsupported_reports
    }

    pub fn get(&self, surface: SurfaceId) -> Option<&RegisteredSwapchain> {
        self.swapchains.iter().find(|s| s.surface == surface)
    }

    pub fn get_mut(&mut self, surface: SurfaceId) -> Option<&mut RegisteredSwapchain> {
        self.swapchains.iter_mut().find(|s| s.surface == surface)
    }

    /// Register a swapchain for a Native, Win32/DXGI, or Linux/Wayland/Vulkan client.
    /// Rejects unsupported feature levels honestly and records a diagnostic entry.
    pub fn register_swapchain(
        &mut self,
        surface: SurfaceId,
        client: SwapchainClientKind,
        feature_level: GpuFeatureLevel,
        config: SwapchainConfig,
    ) -> Result<(), WsiError> {
        if !feature_level.is_supported() {
            if self.unsupported_reports.len() < MAX_ARBITER_SWAPCHAINS {
                self.unsupported_reports
                    .push((surface, feature_level, feature_level.diagnostic()));
            }
            return Err(WsiError::InvalidConfig);
        }
        if self.swapchains.len() >= MAX_ARBITER_SWAPCHAINS
            || self.swapchains.iter().any(|s| s.surface == surface)
        {
            return Err(WsiError::InvalidConfig);
        }
        let swapchain = WsiSwapchain::new(config)?;
        self.swapchains.push(RegisteredSwapchain {
            surface,
            client,
            feature_level,
            fullscreen: false,
            focused: false,
            swapchain,
        });
        Ok(())
    }

    pub fn unregister_swapchain(&mut self, surface: SurfaceId) -> bool {
        if let Some(pos) = self.swapchains.iter().position(|s| s.surface == surface) {
            self.swapchains[pos].swapchain.destroy();
            self.swapchains.remove(pos);
            true
        } else {
            false
        }
    }

    pub fn request_fullscreen(
        &mut self,
        surface: SurfaceId,
        focused: bool,
    ) -> Result<CompositorEffectPolicy, WsiError> {
        if !self.swapchains.iter().any(|s| s.surface == surface) {
            return Err(WsiError::SurfaceDestroyed);
        }
        for entry in &mut self.swapchains {
            if entry.surface == surface {
                entry.fullscreen = true;
                entry.focused = focused;
            } else {
                entry.fullscreen = false;
                if focused {
                    entry.focused = false;
                }
            }
        }
        Ok(self.effect_policy())
    }

    pub fn exit_fullscreen(&mut self, surface: SurfaceId) -> Result<CompositorEffectPolicy, WsiError> {
        let entry = self
            .swapchains
            .iter_mut()
            .find(|s| s.surface == surface)
            .ok_or(WsiError::SurfaceDestroyed)?;
        entry.fullscreen = false;
        Ok(self.effect_policy())
    }

    pub fn effect_policy(&self) -> CompositorEffectPolicy {
        if self.swapchains.iter().any(|s| s.fullscreen && s.focused) {
            CompositorEffectPolicy::BypassForFullscreen
        } else if matches!(self.backend, ArbiterBackend::SoftwareFallback { .. }) {
            CompositorEffectPolicy::ReducedSoftwareFallback
        } else {
            CompositorEffectPolicy::Normal
        }
    }

    /// Route keyboard input while guaranteeing emergency shell keys (`Alt+Tab`, `Ctrl+Esc`, `Super`)
    /// always escape fullscreen without trapping the user.
    pub fn route_key(&mut self, emergency: Option<EmergencyShellKey>) -> ArbiterKeyRoute {
        if let Some(key) = emergency {
            for entry in &mut self.swapchains {
                if entry.fullscreen {
                    entry.focused = false;
                }
            }
            return ArbiterKeyRoute::ShellEmergency(key);
        }
        if let Some(fs) = self.swapchains.iter().find(|s| s.fullscreen && s.focused) {
            ArbiterKeyRoute::FullscreenApp(fs.surface)
        } else {
            ArbiterKeyRoute::DesktopCompositor
        }
    }

    /// Recover from GPU device loss by switching to software fallback and marking all swapchains
    /// `OutOfDate` for graceful client recreation without killing any app or hanging the compositor.
    pub fn on_gpu_device_loss(&mut self) -> DeviceLossReport {
        let count = match self.backend {
            ArbiterBackend::Active => 1,
            ArbiterBackend::SoftwareFallback { device_loss_count } => {
                device_loss_count.saturating_add(1)
            }
        };
        self.backend = ArbiterBackend::SoftwareFallback { device_loss_count: count };
        let mut invalidated = Vec::with_capacity(self.swapchains.len());
        for entry in &mut self.swapchains {
            entry.fullscreen = false;
            entry.focused = false;
            entry.feature_level = GpuFeatureLevel::SoftwareFb;
            entry.swapchain.mark_out_of_date();
            invalidated.push(entry.surface);
        }
        DeviceLossReport {
            recovered_to_software: true,
            invalidated_surfaces: invalidated,
            killed_apps: 0,
            device_loss_count: count,
        }
    }

    /// Recreate an invalidated swapchain after device loss or resize.
    pub fn recreate_after_loss(
        &mut self,
        surface: SurfaceId,
        new_config: SwapchainConfig,
    ) -> Result<(), WsiError> {
        let entry = self
            .swapchains
            .iter_mut()
            .find(|s| s.surface == surface)
            .ok_or(WsiError::SurfaceDestroyed)?;
        entry.swapchain.recreate(new_config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_config(mode: PresentMode) -> SwapchainConfig {
        SwapchainConfig {
            surface: SurfaceId(1),
            width: 1280,
            height: 720,
            image_count: 3,
            present_mode: mode,
        }
    }

    #[test]
    fn rejects_invalid_and_overflowing_configs() {
        let mut cfg = base_config(PresentMode::Fifo);
        cfg.width = 0;
        assert_eq!(WsiSwapchain::new(cfg).unwrap_err(), WsiError::InvalidConfig);

        cfg = base_config(PresentMode::Fifo);
        cfg.image_count = 1;
        assert_eq!(WsiSwapchain::new(cfg).unwrap_err(), WsiError::InvalidConfig);

        cfg = base_config(PresentMode::Fifo);
        cfg.image_count = MAX_SWAPCHAIN_IMAGES + 1;
        assert_eq!(WsiSwapchain::new(cfg).unwrap_err(), WsiError::InvalidConfig);

        cfg = base_config(PresentMode::Fifo);
        cfg.width = u32::MAX;
        cfg.height = 2;
        assert_eq!(WsiSwapchain::new(cfg).unwrap_err(), WsiError::Overflow);
    }

    #[test]
    fn fifo_acquire_present_and_damage_validation() {
        let mut sc = WsiSwapchain::new(base_config(PresentMode::Fifo)).unwrap();
        let i0 = sc.acquire_next_image().unwrap();
        let dmg = [DamageRect { x: 10, y: 20, width: 100, height: 50 }];
        let res = sc.queue_present(i0, &dmg).unwrap();
        assert_eq!(res.image_index, 0);
        assert_eq!(res.vsync_counter, 1);
        assert_eq!(res.damage_count, 1);
        assert_eq!(sc.last_damage(), &dmg);
        assert_eq!(sc.images()[0].state, SwapchainImageState::Presenting);

        // Presenting an unacquired image fails.
        assert_eq!(sc.queue_present(1, &[]).unwrap_err(), WsiError::ImageNotAcquired);

        // Out-of-bounds and overflowing damage rects are rejected.
        let i1 = sc.acquire_next_image().unwrap();
        let bad_oob = [DamageRect { x: 1200, y: 0, width: 100, height: 10 }];
        assert_eq!(sc.queue_present(i1, &bad_oob).unwrap_err(), WsiError::InvalidDamageRect);
        let bad_ovf = [DamageRect { x: u32::MAX, y: 0, width: 1, height: 1 }];
        assert_eq!(sc.queue_present(i1, &bad_ovf).unwrap_err(), WsiError::Overflow);
    }

    #[test]
    fn mailbox_replaces_pending_and_immediate_presents_without_vsync() {
        let mut mb = WsiSwapchain::new(base_config(PresentMode::Mailbox)).unwrap();
        let a = mb.acquire_next_image().unwrap();
        let b = mb.acquire_next_image().unwrap();
        assert_eq!(mb.queue_present(a, &[]).unwrap().replaced_pending, None);
        let r2 = mb.queue_present(b, &[]).unwrap();
        assert_eq!(r2.replaced_pending, Some(a));
        assert_eq!(mb.images()[a as usize].state, SwapchainImageState::Available);
        assert_eq!(mb.advance_vsync().unwrap(), 1);
        assert_eq!(mb.images()[b as usize].state, SwapchainImageState::Presenting);

        let mut imm = WsiSwapchain::new(base_config(PresentMode::Immediate)).unwrap();
        let x = imm.acquire_next_image().unwrap();
        let rx = imm.queue_present(x, &[]).unwrap();
        assert_eq!(rx.vsync_counter, 0);
        assert_eq!(imm.images()[x as usize].state, SwapchainImageState::Presenting);
    }

    #[test]
    fn out_of_date_blocks_until_recreate() {
        let mut sc = WsiSwapchain::new(base_config(PresentMode::Fifo)).unwrap();
        let idx = sc.acquire_next_image().unwrap();
        sc.mark_out_of_date();
        assert!(sc.is_out_of_date());
        assert_eq!(sc.acquire_next_image().unwrap_err(), WsiError::OutOfDate);
        assert_eq!(sc.queue_present(idx, &[]).unwrap_err(), WsiError::OutOfDate);

        let new_cfg = SwapchainConfig {
            surface: SurfaceId(1),
            width: 1920,
            height: 1080,
            image_count: 2,
            present_mode: PresentMode::Fifo,
        };
        sc.recreate(new_cfg).unwrap();
        assert!(!sc.is_out_of_date());
        assert_eq!(sc.generation(), 2);
        assert_eq!(sc.images().len(), 2);
        assert_eq!(sc.images()[0].width, 1920);
        assert_eq!(sc.acquire_next_image().unwrap(), 0);
    }

    #[test]
    fn format_contract_validation_and_destroy_lifecycle() {
        let mut sc = WsiSwapchain::new(base_config(PresentMode::Fifo)).unwrap();
        assert_eq!(sc.lifecycle(), WsiSurfaceLifecycle::Active);

        // Rejects undersized stride and dishonest HDR requests
        let bad_stride = SwapchainFormatContract {
            format: PixelFormat::Bgra8888Premul,
            stride_bytes: 1280 * 4 - 4,
            hdr: HdrSupport::Unsupported,
            protected: false,
            flip_y: false,
        };
        assert_eq!(sc.set_format_contract(bad_stride), Err(WsiError::InvalidStride));

        let bad_hdr = SwapchainFormatContract {
            format: PixelFormat::Rgba8888Premul,
            stride_bytes: 1280 * 4,
            hdr: HdrSupport::Supported { max_nits: 1000, pq_st2084: true },
            protected: false,
            flip_y: false,
        };
        assert_eq!(sc.set_format_contract(bad_hdr), Err(WsiError::UnsupportedHdr));

        // Valid premultiplied format contract succeeds
        let good = SwapchainFormatContract {
            format: PixelFormat::Bgra8888Premul,
            stride_bytes: 1280 * 4,
            hdr: HdrSupport::Unsupported,
            protected: true,
            flip_y: true,
        };
        assert_eq!(sc.set_format_contract(good), Ok(1280 * 720 * 4));
        assert_eq!(sc.format_contract(), Some(good));

        // Destroy releases images and blocks all further acquire/present/recreate calls
        sc.destroy();
        assert_eq!(sc.lifecycle(), WsiSurfaceLifecycle::Destroyed);
        assert!(sc.images().is_empty());
        assert_eq!(sc.acquire_next_image(), Err(WsiError::SurfaceDestroyed));
        assert_eq!(sc.queue_present(0, &[]), Err(WsiError::SurfaceDestroyed));
        assert_eq!(sc.recreate(base_config(PresentMode::Fifo)), Err(WsiError::SurfaceDestroyed));
    }

    #[test]
    fn hkux_02_13_fullscreen_arbiter_concurrent_abis_emergency_keys_and_device_loss() {
        let mut arb = FullscreenArbiter::new();

        // Unsupported feature levels rejected honestly and recorded
        let bad_cfg = SwapchainConfig {
            surface: SurfaceId(99),
            width: 1280,
            height: 720,
            image_count: 3,
            present_mode: PresentMode::Fifo,
        };
        assert_eq!(
            arb.register_swapchain(
                SurfaceId(99),
                SwapchainClientKind::Win32Dxgi,
                GpuFeatureLevel::RayTracingUnsupported,
                bad_cfg,
            ),
            Err(WsiError::InvalidConfig)
        );
        assert_eq!(arb.unsupported_feature_reports().len(), 1);
        assert_eq!(arb.unsupported_feature_reports()[0].1, GpuFeatureLevel::RayTracingUnsupported);

        // Register concurrent Native + Win32/DXGI + Linux/Wayland/Vulkan swapchains
        let clients = [
            (SurfaceId(1), SwapchainClientKind::Native, GpuFeatureLevel::SoftwareFb),
            (SurfaceId(2), SwapchainClientKind::Win32Dxgi, GpuFeatureLevel::D3d11Software),
            (SurfaceId(3), SwapchainClientKind::LinuxWaylandVulkan, GpuFeatureLevel::Vulkan13Software),
        ];
        for (sid, kind, level) in clients {
            let mut cfg = base_config(PresentMode::Fifo);
            cfg.surface = sid;
            arb.register_swapchain(sid, kind, level, cfg).unwrap();
        }
        assert_eq!(arb.effect_policy(), CompositorEffectPolicy::Normal);

        // Focused fullscreen on Win32/DXGI bypasses expensive compositor effects
        assert_eq!(
            arb.request_fullscreen(SurfaceId(2), true),
            Ok(CompositorEffectPolicy::BypassForFullscreen)
        );
        assert_eq!(arb.route_key(None), ArbiterKeyRoute::FullscreenApp(SurfaceId(2)));

        // Emergency switcher keys ALWAYS escape fullscreen
        for key in [EmergencyShellKey::AltTab, EmergencyShellKey::CtrlEsc, EmergencyShellKey::Super] {
            assert_eq!(arb.request_fullscreen(SurfaceId(2), true), Ok(CompositorEffectPolicy::BypassForFullscreen));
            assert_eq!(arb.route_key(Some(key)), ArbiterKeyRoute::ShellEmergency(key));
            assert_eq!(arb.effect_policy(), CompositorEffectPolicy::Normal);
            assert_eq!(arb.route_key(None), ArbiterKeyRoute::DesktopCompositor);
        }

        // GPU device loss recovers safely to software fallback with 0 killed apps
        let report = arb.on_gpu_device_loss();
        assert!(report.recovered_to_software);
        assert_eq!(report.killed_apps, 0);
        assert_eq!(report.device_loss_count, 1);
        assert_eq!(report.invalidated_surfaces, alloc::vec![SurfaceId(1), SurfaceId(2), SurfaceId(3)]);
        assert_eq!(arb.effect_policy(), CompositorEffectPolicy::ReducedSoftwareFallback);

        // All 3 apps recreate their swapchains cleanly on software fallback and present
        for (sid, _, _) in clients {
            assert!(arb.get(sid).unwrap().swapchain.is_out_of_date());
            let mut cfg = base_config(PresentMode::Fifo);
            cfg.surface = sid;
            arb.recreate_after_loss(sid, cfg).unwrap();
            let entry = arb.get_mut(sid).unwrap();
            let idx = entry.swapchain.acquire_next_image().unwrap();
            entry.swapchain.queue_present(idx, &[]).unwrap();
            assert!(entry.swapchain.advance_vsync().is_ok());
            assert_eq!(entry.swapchain.images()[idx as usize].state, SwapchainImageState::Presenting);
        }
    }
}
