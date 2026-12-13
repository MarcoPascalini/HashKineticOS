//! Pure Vulkan WSI swapchain state machine (`ST-GFX-02`).
//! Manages surface-bound swapchain images, present modes, damage rectangles,
//! vsync counters, and out-of-date recreation without `unsafe` or `std`.

extern crate alloc;

use alloc::collections::VecDeque;
use alloc::vec::Vec;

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
        self.last_damage.clear();
        Ok(())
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
}
