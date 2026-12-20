// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! M08 Opt-in Experimental Spatial Desktop Innovations (`HKUX-08-01`..`HKUX-08-06`).
//!
//! Every experimental feature is strictly gated behind explicit `ExperimentalFlags`
//! (all default `false`), so classic desktop behavior is never compromised.
//!
//! Pure `#![no_std]` + `alloc` logic: zero floating-point, zero `unsafe`, zero panics.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::wm_registry::{
    LogicalRect, SizeConstraints, WindowAbi, WindowHandle, WindowRegistry,
};

/// Minimum integer zoom in permille (`25%`).
pub const ZOOM_MIN_PERMILLE: u16 = 250;
/// Default integer zoom in permille (`100%`).
pub const ZOOM_DEFAULT_PERMILLE: u16 = 1000;
/// Maximum integer zoom in permille (`200%`).
pub const ZOOM_MAX_PERMILLE: u16 = 2000;
/// Below this zoom threshold (`60%`), canvas switches surfaces to bounded thumbnails.
pub const THUMBNAIL_ZOOM_THRESHOLD_PERMILLE: u16 = 600;
/// Default ambient frame-time budget in microseconds (`12 ms` for 60 Hz headroom).
pub const DEFAULT_AMBIENT_FRAME_BUDGET_US: u32 = 12_000;

/// Explicit opt-in gates for all M08 experimental innovations (ALL default `false`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExperimentalFlags {
    pub infinite_canvas: bool,
    pub cross_app_docking: bool,
    pub live_portals: bool,
    pub adaptive_tiling: bool,
    pub context_modes: bool,
    pub ambient_fx: bool,
}

impl ExperimentalFlags {
    pub const fn all_off() -> Self {
        Self {
            infinite_canvas: false,
            cross_app_docking: false,
            live_portals: false,
            adaptive_tiling: false,
            context_modes: false,
            ambient_fx: false,
        }
    }
}

/// Errors returned by M08 spatial desktop subsystems.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpatialError {
    FeatureDisabled,
    StaleHandle,
    DockUnsupportedByApp,
    AlreadyDocked,
    NotFound,
    ProtectedCaptureDenied,
    PortalReadOnly,
    BlockedByModal,
    OutOfBounds,
    InvalidRect,
}

/// Directional key for accessible keyboard navigation on `InfiniteCanvas`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavDirection {
    Left,
    Right,
    Up,
    Down,
}

/// Surface detail level chosen by `InfiniteCanvas` to keep render memory bounded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanvasRenderMode {
    LiveSurface,
    Thumbnail,
}

/// Spatial cluster container grouping related windows on `InfiniteCanvas`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanvasCluster {
    pub id: u32,
    pub name: String,
    pub bounds: LogicalRect,
}

/// Window placement on the integer-scaled `InfiniteCanvas` (`HKUX-08-01`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CanvasItem {
    pub handle: WindowHandle,
    pub world_rect: LogicalRect,
    pub classic_rect: LogicalRect,
    pub cluster_id: Option<u32>,
}

/// Opt-in infinite zoomable spatial desktop canvas with minimap, distance thumbnails,
/// keyboard navigation, and instant return to classic desktop (`HKUX-08-01`).
#[derive(Clone, Debug)]
pub struct InfiniteCanvas {
    active: bool,
    camera_x: i32,
    camera_y: i32,
    zoom_permille: u16,
    viewport_w: u32,
    viewport_h: u32,
    items: BTreeMap<WindowHandle, CanvasItem>,
    clusters: Vec<CanvasCluster>,
}

impl InfiniteCanvas {
    pub fn new(viewport_w: u32, viewport_h: u32) -> Self {
        Self {
            active: false,
            camera_x: 0,
            camera_y: 0,
            zoom_permille: ZOOM_DEFAULT_PERMILLE,
            viewport_w: viewport_w.max(1),
            viewport_h: viewport_h.max(1),
            items: BTreeMap::new(),
            clusters: Vec::new(),
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn zoom_permille(&self) -> u16 {
        self.zoom_permille
    }

    pub fn enter(&mut self, flags: ExperimentalFlags) -> Result<(), SpatialError> {
        if !flags.infinite_canvas {
            return Err(SpatialError::FeatureDisabled);
        }
        self.active = true;
        Ok(())
    }

    /// Instantly exit spatial canvas back to classic desktop, returning saved classic rects.
    pub fn return_to_classic(&mut self) -> Vec<(WindowHandle, LogicalRect)> {
        self.active = false;
        self.camera_x = 0;
        self.camera_y = 0;
        self.zoom_permille = ZOOM_DEFAULT_PERMILLE;
        self.items
            .values()
            .map(|it| (it.handle, it.classic_rect))
            .collect()
    }

    pub fn pan(&mut self, flags: ExperimentalFlags, dx: i32, dy: i32) -> Result<(), SpatialError> {
        if !flags.infinite_canvas {
            return Err(SpatialError::FeatureDisabled);
        }
        self.camera_x = self.camera_x.saturating_add(dx);
        self.camera_y = self.camera_y.saturating_add(dy);
        Ok(())
    }

    pub fn set_zoom(&mut self, flags: ExperimentalFlags, permille: u16) -> Result<u16, SpatialError> {
        if !flags.infinite_canvas {
            return Err(SpatialError::FeatureDisabled);
        }
        self.zoom_permille = permille.clamp(ZOOM_MIN_PERMILLE, ZOOM_MAX_PERMILLE);
        Ok(self.zoom_permille)
    }

    pub fn place_window(
        &mut self,
        flags: ExperimentalFlags,
        handle: WindowHandle,
        world_rect: LogicalRect,
        classic_rect: LogicalRect,
        cluster_id: Option<u32>,
    ) -> Result<(), SpatialError> {
        if !flags.infinite_canvas {
            return Err(SpatialError::FeatureDisabled);
        }
        if world_rect.width == 0 || world_rect.height == 0 {
            return Err(SpatialError::InvalidRect);
        }
        self.items.insert(
            handle,
            CanvasItem { handle, world_rect, classic_rect, cluster_id },
        );
        Ok(())
    }

    pub fn add_cluster(&mut self, flags: ExperimentalFlags, cluster: CanvasCluster) -> Result<(), SpatialError> {
        if !flags.infinite_canvas {
            return Err(SpatialError::FeatureDisabled);
        }
        self.clusters.push(cluster);
        Ok(())
    }

    pub fn clusters(&self) -> &[CanvasCluster] {
        &self.clusters
    }

    /// Convert world coordinate `(wx, wy)` to viewport screen coordinate (exact integer math).
    pub fn world_to_screen(&self, wx: i32, wy: i32) -> (i32, i32) {
        let z = self.zoom_permille as i64;
        let sx = (((wx as i64 - self.camera_x as i64) * z) / 1000)
            .clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        let sy = (((wy as i64 - self.camera_y as i64) * z) / 1000)
            .clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        (sx, sy)
    }

    /// Convert viewport screen coordinate `(sx, sy)` to world coordinate (prevents misrouted input).
    pub fn screen_to_world(&self, sx: i32, sy: i32) -> (i32, i32) {
        let z = (self.zoom_permille as i64).max(1);
        let wx = (self.camera_x as i64 + (sx as i64 * 1000) / z)
            .clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        let wy = (self.camera_y as i64 + (sy as i64 * 1000) / z)
            .clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        (wx, wy)
    }

    /// Select `LiveSurface` vs `Thumbnail` based on zoom level and viewport intersection.
    pub fn render_mode_for(&self, handle: WindowHandle) -> Option<CanvasRenderMode> {
        let item = self.items.get(&handle)?;
        if self.zoom_permille < THUMBNAIL_ZOOM_THRESHOLD_PERMILLE {
            return Some(CanvasRenderMode::Thumbnail);
        }
        let (x0, y0) = self.world_to_screen(item.world_rect.x, item.world_rect.y);
        let (x1, y1) = self.world_to_screen(item.world_rect.right(), item.world_rect.bottom());
        let visible = x1 > 0 && y1 > 0 && x0 < self.viewport_w as i32 && y0 < self.viewport_h as i32;
        Some(if visible {
            CanvasRenderMode::LiveSurface
        } else {
            CanvasRenderMode::Thumbnail
        })
    }

    /// Project all placed windows onto a bounded minimap rectangle `(minimap_w x minimap_h)`.
    pub fn minimap_projection(&self, minimap_w: u32, minimap_h: u32) -> Vec<(WindowHandle, LogicalRect)> {
        if self.items.is_empty() || minimap_w == 0 || minimap_h == 0 {
            return Vec::new();
        }
        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;
        for it in self.items.values() {
            min_x = min_x.min(it.world_rect.x);
            min_y = min_y.min(it.world_rect.y);
            max_x = max_x.max(it.world_rect.right());
            max_y = max_y.max(it.world_rect.bottom());
        }
        let span_x = (max_x as i64 - min_x as i64).max(1);
        let span_y = (max_y as i64 - min_y as i64).max(1);
        let mut out = Vec::with_capacity(self.items.len());
        for it in self.items.values() {
            let rx = (((it.world_rect.x as i64 - min_x as i64) * minimap_w as i64) / span_x) as i32;
            let ry = (((it.world_rect.y as i64 - min_y as i64) * minimap_h as i64) / span_y) as i32;
            let rw = (((it.world_rect.width as i64 * minimap_w as i64) / span_x).max(1)) as u32;
            let rh = (((it.world_rect.height as i64 * minimap_h as i64) / span_y).max(1)) as u32;
            out.push((it.handle, LogicalRect::new(rx, ry, rw.min(minimap_w), rh.min(minimap_h))));
        }
        out
    }

    /// Accessible keyboard spatial navigation from `current` in `dir`.
    pub fn keyboard_navigate(
        &self,
        current: WindowHandle,
        dir: NavDirection,
    ) -> Option<WindowHandle> {
        let cur = self.items.get(&current)?;
        let cx = cur.world_rect.x as i64 + (cur.world_rect.width as i64) / 2;
        let cy = cur.world_rect.y as i64 + (cur.world_rect.height as i64) / 2;
        let mut best: Option<(i64, WindowHandle)> = None;
        for it in self.items.values() {
            if it.handle == current {
                continue;
            }
            let nx = it.world_rect.x as i64 + (it.world_rect.width as i64) / 2;
            let ny = it.world_rect.y as i64 + (it.world_rect.height as i64) / 2;
            let dx = nx - cx;
            let dy = ny - cy;
            let in_dir = match dir {
                NavDirection::Left => dx < 0,
                NavDirection::Right => dx > 0,
                NavDirection::Up => dy < 0,
                NavDirection::Down => dy > 0,
            };
            if !in_dir {
                continue;
            }
            let dist = dx.abs().saturating_mul(dx.abs()).saturating_add(dy.abs().saturating_mul(dy.abs()));
            if best.map_or(true, |(bd, _)| dist < bd) {
                best = Some((dist, it.handle));
            }
        }
        best.map(|(_, h)| h)
    }
}

/// Host-managed layout mode for cross-application docking containers (`HKUX-08-02`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockLayout {
    HorizontalSplit,
    VerticalSplit,
    Tabbed,
}

/// Member tracked inside a `DockContainer` with its original pre-dock geometry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DockedMember {
    pub handle: WindowHandle,
    pub abi: WindowAbi,
    pub original_rect: LogicalRect,
    pub constraints: SizeConstraints,
}

/// Host-managed cross-application split/tab layout container (`HKUX-08-02`).
/// Preserves client modality, refuses apps with `caps.dock == false`, and restores original geometry on detach.
#[derive(Clone, Debug)]
pub struct DockContainer {
    pub bounds: LogicalRect,
    pub layout: DockLayout,
    pub active_tab: usize,
    members: Vec<DockedMember>,
}

impl DockContainer {
    pub fn new(bounds: LogicalRect, layout: DockLayout) -> Self {
        Self { bounds, layout, active_tab: 0, members: Vec::new() }
    }

    pub fn members(&self) -> &[DockedMember] {
        &self.members
    }

    /// Attach a compatible Native/PE/ELF window without modifying its client modality.
    pub fn attach(
        &mut self,
        flags: ExperimentalFlags,
        registry: &WindowRegistry,
        handle: WindowHandle,
    ) -> Result<Vec<(WindowHandle, LogicalRect)>, SpatialError> {
        if !flags.cross_app_docking {
            return Err(SpatialError::FeatureDisabled);
        }
        let rec = registry.get(handle).ok_or(SpatialError::StaleHandle)?;
        if !rec.caps.dock {
            return Err(SpatialError::DockUnsupportedByApp);
        }
        if self.members.iter().any(|m| m.handle == handle) {
            return Err(SpatialError::AlreadyDocked);
        }
        self.members.push(DockedMember {
            handle,
            abi: rec.abi,
            original_rect: rec.frame_rect,
            constraints: rec.constraints,
        });
        Ok(self.compute_layout())
    }

    /// Detach a docked window and return its saved original geometry for restoration.
    pub fn detach(&mut self, handle: WindowHandle) -> Result<LogicalRect, SpatialError> {
        let pos = self
            .members
            .iter()
            .position(|m| m.handle == handle)
            .ok_or(SpatialError::NotFound)?;
        let removed = self.members.remove(pos);
        if self.active_tab >= self.members.len() && !self.members.is_empty() {
            self.active_tab = self.members.len() - 1;
        }
        Ok(removed.original_rect)
    }

    /// Remove any docked handles that closed or crashed in `registry`.
    pub fn reconcile_closed(&mut self, registry: &WindowRegistry) -> usize {
        let before = self.members.len();
        self.members.retain(|m| registry.get(m.handle).is_some());
        before.saturating_sub(self.members.len())
    }

    /// Compute non-overlapping host-managed split/tab target rectangles respecting min/max constraints.
    pub fn compute_layout(&self) -> Vec<(WindowHandle, LogicalRect)> {
        let n = self.members.len() as u32;
        if n == 0 {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(self.members.len());
        match self.layout {
            DockLayout::Tabbed => {
                for m in &self.members {
                    let (w, h) = m.constraints.clamp(self.bounds.width, self.bounds.height);
                    out.push((m.handle, LogicalRect::new(self.bounds.x, self.bounds.y, w, h)));
                }
            }
            DockLayout::HorizontalSplit => {
                let slot_w = (self.bounds.width / n).max(1);
                for (i, m) in self.members.iter().enumerate() {
                    let x = self.bounds.x.saturating_add((i as u32 * slot_w) as i32);
                    let w_raw = if i as u32 + 1 == n {
                        self.bounds.width.saturating_sub(i as u32 * slot_w).max(1)
                    } else {
                        slot_w
                    };
                    let (w, h) = m.constraints.clamp(w_raw, self.bounds.height);
                    out.push((m.handle, LogicalRect::new(x, self.bounds.y, w, h)));
                }
            }
            DockLayout::VerticalSplit => {
                let slot_h = (self.bounds.height / n).max(1);
                for (i, m) in self.members.iter().enumerate() {
                    let y = self.bounds.y.saturating_add((i as u32 * slot_h) as i32);
                    let h_raw = if i as u32 + 1 == n {
                        self.bounds.height.saturating_sub(i as u32 * slot_h).max(1)
                    } else {
                        slot_h
                    };
                    let (w, h) = m.constraints.clamp(self.bounds.width, h_raw);
                    out.push((m.handle, LogicalRect::new(self.bounds.x, y, w, h)));
                }
            }
        }
        out
    }
}

/// Explicit distinction between read-only live preview and authorized interactive portal (`HKUX-08-03`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortalMode {
    ReadOnlyPreview,
    InteractiveAuthorized,
}

/// Live window portal mirroring a cropped region of a compatible window (`HKUX-08-03`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowPortal {
    pub portal_id: u64,
    pub source: WindowHandle,
    pub source_crop: LogicalRect,
    pub dest_rect: LogicalRect,
    pub mode: PortalMode,
    pub active: bool,
    pub active_refresh_hz: u16,
    pub inactive_refresh_hz: u16,
}

/// Manager for live window portals enforcing protected-capture denial and source-close cleanup.
#[derive(Clone, Debug, Default)]
pub struct PortalManager {
    next_id: u64,
    portals: Vec<WindowPortal>,
}

impl PortalManager {
    pub fn new() -> Self {
        Self { next_id: 1, portals: Vec::new() }
    }

    pub fn portals(&self) -> &[WindowPortal] {
        &self.portals
    }

    pub fn create_portal(
        &mut self,
        flags: ExperimentalFlags,
        registry: &WindowRegistry,
        source: WindowHandle,
        source_crop: LogicalRect,
        dest_rect: LogicalRect,
        mode: PortalMode,
        protected_content: bool,
    ) -> Result<u64, SpatialError> {
        if !flags.live_portals {
            return Err(SpatialError::FeatureDisabled);
        }
        if source_crop.width == 0 || source_crop.height == 0 || dest_rect.width == 0 || dest_rect.height == 0 {
            return Err(SpatialError::InvalidRect);
        }
        let rec = registry.get(source).ok_or(SpatialError::StaleHandle)?;
        if protected_content || !rec.caps.capture {
            return Err(SpatialError::ProtectedCaptureDenied);
        }
        let id = self.next_id.max(1);
        self.next_id = id.saturating_add(1);
        self.portals.push(WindowPortal {
            portal_id: id,
            source,
            source_crop,
            dest_rect,
            mode,
            active: true,
            active_refresh_hz: 30,
            inactive_refresh_hz: 4,
        });
        Ok(id)
    }

    pub fn set_active(&mut self, portal_id: u64, active: bool) -> Result<(), SpatialError> {
        let p = self.portals.iter_mut().find(|p| p.portal_id == portal_id).ok_or(SpatialError::NotFound)?;
        p.active = active;
        Ok(())
    }

    pub fn effective_refresh_hz(&self, portal_id: u64) -> Option<u16> {
        self.portals.iter().find(|p| p.portal_id == portal_id).map(|p| {
            if p.active { p.active_refresh_hz } else { p.inactive_refresh_hz }
        })
    }

    /// Map pointer `(px, py)` inside an interactive portal back to source surface coordinates.
    pub fn map_interactive_input(
        &self,
        portal_id: u64,
        registry: &WindowRegistry,
        px: i32,
        py: i32,
    ) -> Result<(i32, i32), SpatialError> {
        let p = self.portals.iter().find(|p| p.portal_id == portal_id).ok_or(SpatialError::NotFound)?;
        if p.mode != PortalMode::InteractiveAuthorized {
            return Err(SpatialError::PortalReadOnly);
        }
        if registry.get(p.source).is_none() {
            return Err(SpatialError::StaleHandle);
        }
        if registry.blocking_modal(p.source).is_some() {
            return Err(SpatialError::BlockedByModal);
        }
        if !p.dest_rect.contains(px, py) {
            return Err(SpatialError::OutOfBounds);
        }
        let rel_x = (px - p.dest_rect.x) as i64;
        let rel_y = (py - p.dest_rect.y) as i64;
        let sx = p.source_crop.x.saturating_add(((rel_x * p.source_crop.width as i64) / p.dest_rect.width.max(1) as i64) as i32);
        let sy = p.source_crop.y.saturating_add(((rel_y * p.source_crop.height as i64) / p.dest_rect.height.max(1) as i64) as i32);
        Ok((sx, sy))
    }

    /// Cleanly disable and remove all portals referencing a closed/crashed source window.
    pub fn on_source_closed(&mut self, source: WindowHandle) -> usize {
        let before = self.portals.len();
        self.portals.retain(|p| p.source != source);
        before.saturating_sub(self.portals.len())
    }
}

/// Previewed adaptive tiling proposal (`HKUX-08-04`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutSuggestion {
    pub id: u64,
    pub label: String,
    pub placements: Vec<(WindowHandle, LogicalRect)>,
}

/// Preview-first adaptive tiling suggester with accept, reject, and undo (`HKUX-08-04`).
#[derive(Clone, Debug, Default)]
pub struct AdaptiveLayoutSuggester {
    next_id: u64,
    pending: Option<LayoutSuggestion>,
    undo_stack: Vec<Vec<(WindowHandle, LogicalRect)>>,
}

impl AdaptiveLayoutSuggester {
    pub fn new() -> Self {
        Self { next_id: 1, pending: None, undo_stack: Vec::new() }
    }

    pub fn pending(&self) -> Option<&LayoutSuggestion> {
        self.pending.as_ref()
    }

    /// Generate a preview layout respecting every window's min/max constraints; never mutates windows.
    pub fn suggest(
        &mut self,
        flags: ExperimentalFlags,
        registry: &WindowRegistry,
        handles: &[WindowHandle],
        work_area: LogicalRect,
    ) -> Result<LayoutSuggestion, SpatialError> {
        if !flags.adaptive_tiling {
            return Err(SpatialError::FeatureDisabled);
        }
        if work_area.width == 0 || work_area.height == 0 || handles.is_empty() {
            return Err(SpatialError::InvalidRect);
        }
        let mut live = Vec::new();
        for &h in handles {
            if let Some(rec) = registry.get(h) {
                live.push((h, rec.constraints));
            }
        }
        if live.is_empty() {
            return Err(SpatialError::StaleHandle);
        }

        let mut placements = Vec::with_capacity(live.len());
        if live.len() == 1 {
            let (h, c) = live[0];
            let (w, ht) = c.clamp(work_area.width, work_area.height);
            placements.push((h, LogicalRect::new(work_area.x, work_area.y, w, ht)));
        } else {
            // Master-left + stacked-right layout respecting min/max constraints.
            let left_w = (work_area.width / 2).max(1);
            let right_w = work_area.width.saturating_sub(left_w).max(1);
            let (mw, mh) = live[0].1.clamp(left_w, work_area.height);
            placements.push((live[0].0, LogicalRect::new(work_area.x, work_area.y, mw, mh)));

            let right_count = (live.len() - 1) as u32;
            let slot_h = (work_area.height / right_count).max(1);
            for (idx, &(h, c)) in live[1..].iter().enumerate() {
                let y = work_area.y.saturating_add((idx as u32 * slot_h) as i32);
                let raw_h = if idx as u32 + 1 == right_count {
                    work_area.height.saturating_sub(idx as u32 * slot_h).max(1)
                } else {
                    slot_h
                };
                let (w, ht) = c.clamp(right_w, raw_h);
                let max_x = work_area.x.saturating_add((work_area.width as i32).saturating_sub(w as i32).max(0));
                let max_y = work_area.y.saturating_add((work_area.height as i32).saturating_sub(ht as i32).max(0));
                let rx = work_area.x.saturating_add(left_w as i32).clamp(work_area.x, max_x);
                let ry = y.clamp(work_area.y, max_y);
                placements.push((h, LogicalRect::new(rx, ry, w, ht)));
            }
        }

        let id = self.next_id.max(1);
        self.next_id = id.saturating_add(1);
        let suggestion = LayoutSuggestion {
            id,
            label: "Master-Stack Adaptive Tile".to_string(),
            placements,
        };
        self.pending = Some(suggestion.clone());
        Ok(suggestion)
    }

    /// Accept pending suggestion, saving prior geometry for undo and applying to `registry`.
    pub fn accept(&mut self, registry: &mut WindowRegistry) -> Result<usize, SpatialError> {
        let suggestion = self.pending.take().ok_or(SpatialError::NotFound)?;
        let mut prior = Vec::new();
        let mut applied = 0;
        for (h, rect) in suggestion.placements {
            if let Some(rec) = registry.get(h) {
                prior.push((h, rec.frame_rect));
                if registry.set_bounds(h, rect, rect).is_ok() {
                    applied += 1;
                }
            }
        }
        if !prior.is_empty() {
            self.undo_stack.push(prior);
        }
        Ok(applied)
    }

    /// Reject pending preview without touching any window positions.
    pub fn reject(&mut self) -> bool {
        self.pending.take().is_some()
    }

    /// Undo the last accepted adaptive layout.
    pub fn undo(&mut self, registry: &mut WindowRegistry) -> Result<usize, SpatialError> {
        let prior = self.undo_stack.pop().ok_or(SpatialError::NotFound)?;
        let mut restored = 0;
        for (h, rect) in prior {
            if registry.set_bounds(h, rect, rect).is_ok() {
                restored += 1;
            }
        }
        Ok(restored)
    }
}

/// Explicit user-selectable desktop context profiles (`HKUX-08-05`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContextMode {
    Classic,
    Work,
    Focus,
    Gaming,
    Presentation,
}

/// Explicit non-sensitive context triggers (time, active task/app, or device docking).
/// Never infers disability or personal traits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContextTrigger {
    Manual,
    TimeWindow { start_hour: u8, end_hour: u8 },
    TaskAppPrefix(String),
    ExternalDisplayDocked,
}

/// User-configured context switching rule (`HKUX-08-05`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextRule {
    pub name: String,
    pub mode: ContextMode,
    pub trigger: ContextTrigger,
}

/// Explicit living-desktop context engine with opt-out and undo (`HKUX-08-05`).
#[derive(Clone, Debug)]
pub struct ContextModeEngine {
    active_mode: ContextMode,
    opt_out: bool,
    rules: Vec<ContextRule>,
    history: Vec<ContextMode>,
}

impl Default for ContextModeEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl ContextModeEngine {
    pub fn new() -> Self {
        Self {
            active_mode: ContextMode::Classic,
            opt_out: false,
            rules: Vec::new(),
            history: Vec::new(),
        }
    }

    pub fn active_mode(&self) -> ContextMode {
        self.active_mode
    }

    pub fn is_opted_out(&self) -> bool {
        self.opt_out
    }

    /// Opt out immediately: reverts to `Classic` and clears transition history.
    pub fn set_opt_out(&mut self, opt_out: bool) {
        self.opt_out = opt_out;
        if opt_out {
            self.active_mode = ContextMode::Classic;
            self.history.clear();
        }
    }

    pub fn add_rule(&mut self, rule: ContextRule) {
        self.rules.push(rule);
    }

    /// Evaluate explicit rules without mutating state (preview before apply).
    pub fn preview_for(
        &self,
        flags: ExperimentalFlags,
        hour_utc: u8,
        active_app_id: Option<&str>,
        external_docked: bool,
    ) -> Result<ContextMode, SpatialError> {
        if !flags.context_modes {
            return Err(SpatialError::FeatureDisabled);
        }
        if self.opt_out {
            return Ok(ContextMode::Classic);
        }
        for rule in &self.rules {
            let matched = match &rule.trigger {
                ContextTrigger::Manual => false,
                ContextTrigger::TimeWindow { start_hour, end_hour } => {
                    if start_hour <= end_hour {
                        hour_utc >= *start_hour && hour_utc < *end_hour
                    } else {
                        hour_utc >= *start_hour || hour_utc < *end_hour
                    }
                }
                ContextTrigger::TaskAppPrefix(pref) => active_app_id.map_or(false, |a| {
                    a.to_ascii_lowercase().starts_with(&pref.to_ascii_lowercase())
                }),
                ContextTrigger::ExternalDisplayDocked => external_docked,
            };
            if matched {
                return Ok(rule.mode);
            }
        }
        Ok(ContextMode::Classic)
    }

    pub fn apply_mode(&mut self, flags: ExperimentalFlags, mode: ContextMode) -> Result<(), SpatialError> {
        if !flags.context_modes {
            return Err(SpatialError::FeatureDisabled);
        }
        if self.opt_out && mode != ContextMode::Classic {
            return Err(SpatialError::FeatureDisabled);
        }
        if self.active_mode != mode {
            self.history.push(self.active_mode);
            self.active_mode = mode;
        }
        Ok(())
    }

    pub fn undo(&mut self) -> Option<ContextMode> {
        let prev = self.history.pop()?;
        self.active_mode = prev;
        Some(prev)
    }
}

/// Runtime hardware/power/accessibility inputs evaluated by `AmbientFxBudget` (`HKUX-08-06`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct AmbientConditions {
    pub on_battery: bool,
    pub fullscreen_active: bool,
    pub reduced_motion: bool,
    pub software_renderer: bool,
    pub frame_time_us: u32,
}

/// Computed ambient-effect plan guaranteeing zero excess animation when paused/disabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AmbientEffectPlan {
    pub enabled: bool,
    pub wallpaper_motion_permille: u16,
    pub particle_cap: u16,
    pub dynamic_light: bool,
    pub reason: &'static str,
}

/// Strict performance and power governor for optional ambient visual effects (`HKUX-08-06`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AmbientFxBudget {
    pub max_frame_time_us: u32,
    pub max_particles: u16,
    pub max_wallpaper_motion_permille: u16,
}

impl Default for AmbientFxBudget {
    fn default() -> Self {
        Self {
            max_frame_time_us: DEFAULT_AMBIENT_FRAME_BUDGET_US,
            max_particles: 48,
            max_wallpaper_motion_permille: 600,
        }
    }
}

impl AmbientFxBudget {
    /// Compute ambient effect output strictly honoring opt-in flag, reduced-motion,
    /// battery power, fullscreen, software renderer fallback, and frame-time budget.
    pub fn evaluate(&self, flags: ExperimentalFlags, cond: AmbientConditions) -> AmbientEffectPlan {
        let paused = |reason: &'static str| AmbientEffectPlan {
            enabled: false,
            wallpaper_motion_permille: 0,
            particle_cap: 0,
            dynamic_light: false,
            reason,
        };
        if !flags.ambient_fx {
            return paused("opt_in_disabled");
        }
        if cond.reduced_motion {
            return paused("reduced_motion");
        }
        if cond.on_battery {
            return paused("on_battery");
        }
        if cond.fullscreen_active {
            return paused("fullscreen_active");
        }
        if cond.software_renderer {
            return paused("software_fallback");
        }
        if cond.frame_time_us > self.max_frame_time_us {
            return paused("frame_budget_exceeded");
        }
        let half_budget = self.max_frame_time_us / 2;
        if cond.frame_time_us > half_budget {
            AmbientEffectPlan {
                enabled: true,
                wallpaper_motion_permille: self.max_wallpaper_motion_permille / 2,
                particle_cap: self.max_particles / 2,
                dynamic_light: false,
                reason: "throttled_budget",
            }
        } else {
            AmbientEffectPlan {
                enabled: true,
                wallpaper_motion_permille: self.max_wallpaper_motion_permille,
                particle_cap: self.max_particles,
                dynamic_light: true,
                reason: "active",
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wm_registry::{
        BridgeRef, DisplayId, IconId, ModalScope, SessionId, WindowCaps, WindowCreateSpec,
        WindowState, WorkspaceId,
    };

    fn mk_win(
        reg: &mut WindowRegistry,
        pid: u32,
        abi: WindowAbi,
        rect: LogicalRect,
        caps: WindowCaps,
        constraints: SizeConstraints,
    ) -> WindowHandle {
        reg.register_window(WindowCreateSpec {
            owner_session: SessionId(1),
            pid,
            tid: pid * 10,
            app_id: alloc::format!("app.{}", pid),
            abi,
            bridge_ref: BridgeRef(pid as u64),
            title: alloc::format!("Win {}", pid),
            icon_id: IconId(pid),
            client_rect: rect,
            frame_rect: rect,
            constraints,
            display_id: DisplayId(1),
            workspace_id: WorkspaceId(0),
            state: WindowState::Visible,
            parent: None,
            owner: None,
            modal_scope: ModalScope::None,
            caps,
            transient: false,
            splash: false,
            topmost: false,
        })
        .unwrap()
    }

    #[test]
    fn default_flags_gate_all_m08_features_off() {
        let off = ExperimentalFlags::default();
        assert_eq!(off, ExperimentalFlags::all_off());
        let mut reg = WindowRegistry::new();
        let w = mk_win(&mut reg, 1, WindowAbi::Native, LogicalRect::new(0, 0, 500, 400), WindowCaps::standard(), SizeConstraints::default());

        let mut canvas = InfiniteCanvas::new(1280, 800);
        assert_eq!(canvas.enter(off), Err(SpatialError::FeatureDisabled));
        let mut dock = DockContainer::new(LogicalRect::new(0, 0, 1200, 800), DockLayout::HorizontalSplit);
        assert_eq!(dock.attach(off, &reg, w), Err(SpatialError::FeatureDisabled));
        let mut pm = PortalManager::new();
        assert_eq!(
            pm.create_portal(off, &reg, w, LogicalRect::new(0, 0, 200, 200), LogicalRect::new(0, 0, 100, 100), PortalMode::ReadOnlyPreview, false),
            Err(SpatialError::FeatureDisabled)
        );
        let mut sug = AdaptiveLayoutSuggester::new();
        assert_eq!(sug.suggest(off, &reg, &[w], LogicalRect::new(0, 0, 1280, 760)), Err(SpatialError::FeatureDisabled));
        let ctx = ContextModeEngine::new();
        assert_eq!(ctx.preview_for(off, 10, None, false), Err(SpatialError::FeatureDisabled));
        let plan = AmbientFxBudget::default().evaluate(off, AmbientConditions::default());
        assert!(!plan.enabled);
        assert_eq!(plan.particle_cap, 0);
    }

    #[test]
    fn infinite_canvas_pan_zoom_thumbnails_minimap_keyboard_and_classic_return() {
        let flags = ExperimentalFlags { infinite_canvas: true, ..ExperimentalFlags::all_off() };
        let mut reg = WindowRegistry::new();
        let w1 = mk_win(&mut reg, 10, WindowAbi::Native, LogicalRect::new(0, 0, 600, 400), WindowCaps::standard(), SizeConstraints::default());
        let w2 = mk_win(&mut reg, 20, WindowAbi::Elf64, LogicalRect::new(20, 20, 600, 400), WindowCaps::standard(), SizeConstraints::default());

        let mut canvas = InfiniteCanvas::new(1280, 800);
        canvas.enter(flags).unwrap();
        canvas.add_cluster(flags, CanvasCluster { id: 1, name: "Code".to_string(), bounds: LogicalRect::new(0, 0, 2000, 1000) }).unwrap();
        canvas.place_window(flags, w1, LogicalRect::new(100, 100, 600, 400), LogicalRect::new(0, 0, 600, 400), Some(1)).unwrap();
        canvas.place_window(flags, w2, LogicalRect::new(1000, 100, 600, 400), LogicalRect::new(20, 20, 600, 400), Some(1)).unwrap();

        canvas.pan(flags, 50, 25).unwrap();
        canvas.set_zoom(flags, 500).unwrap(); // 50% zoom -> Thumbnail mode!
        let (sx, sy) = canvas.world_to_screen(250, 225);
        assert_eq!((sx, sy), (100, 100));
        assert_eq!(canvas.screen_to_world(sx, sy), (250, 225));
        assert_eq!(canvas.render_mode_for(w1), Some(CanvasRenderMode::Thumbnail));

        canvas.set_zoom(flags, 1000).unwrap();
        assert_eq!(canvas.render_mode_for(w1), Some(CanvasRenderMode::LiveSurface));
        assert_eq!(canvas.keyboard_navigate(w1, NavDirection::Right), Some(w2));
        assert_eq!(canvas.keyboard_navigate(w2, NavDirection::Left), Some(w1));

        let mini = canvas.minimap_projection(200, 100);
        assert_eq!(mini.len(), 2);
        let classic = canvas.return_to_classic();
        assert!(!canvas.is_active());
        assert_eq!(classic.len(), 2);
    }

    #[test]
    fn cross_app_docking_and_live_window_portals() {
        let flags = ExperimentalFlags {
            cross_app_docking: true,
            live_portals: true,
            ..ExperimentalFlags::all_off()
        };
        let mut reg = WindowRegistry::new();
        let w_nat = mk_win(&mut reg, 1, WindowAbi::Native, LogicalRect::new(10, 10, 500, 400), WindowCaps::standard(), SizeConstraints::default());
        let w_pe = mk_win(&mut reg, 2, WindowAbi::Pe32Plus, LogicalRect::new(60, 60, 500, 400), WindowCaps::standard(), SizeConstraints::default());
        let w_nodock = mk_win(
            &mut reg, 3, WindowAbi::Wow64, LogicalRect::new(80, 80, 320, 240),
            WindowCaps { dock: false, capture: false, ..WindowCaps::standard() },
            SizeConstraints::default(),
        );

        let mut dock = DockContainer::new(LogicalRect::new(0, 0, 1000, 600), DockLayout::HorizontalSplit);
        assert_eq!(dock.attach(flags, &reg, w_nodock), Err(SpatialError::DockUnsupportedByApp));
        dock.attach(flags, &reg, w_nat).unwrap();
        let layout = dock.attach(flags, &reg, w_pe).unwrap();
        assert_eq!(layout.len(), 2);
        assert_eq!(layout[0].1, LogicalRect::new(0, 0, 500, 600));
        assert_eq!(layout[1].1, LogicalRect::new(500, 0, 500, 600));
        // Detach restores original floating geometry.
        assert_eq!(dock.detach(w_pe), Ok(LogicalRect::new(60, 60, 500, 400)));

        // Portals: protected capture denied, read-only rejects input, interactive maps coords, close cleans up.
        let mut pm = PortalManager::new();
        assert_eq!(
            pm.create_portal(flags, &reg, w_nat, LogicalRect::new(0, 0, 400, 200), LogicalRect::new(0, 0, 200, 100), PortalMode::ReadOnlyPreview, true),
            Err(SpatialError::ProtectedCaptureDenied)
        );
        assert_eq!(
            pm.create_portal(flags, &reg, w_nodock, LogicalRect::new(0, 0, 200, 200), LogicalRect::new(0, 0, 100, 100), PortalMode::ReadOnlyPreview, false),
            Err(SpatialError::ProtectedCaptureDenied)
        );
        let p_ro = pm.create_portal(flags, &reg, w_nat, LogicalRect::new(10, 20, 400, 200), LogicalRect::new(0, 0, 200, 100), PortalMode::ReadOnlyPreview, false).unwrap();
        assert_eq!(pm.map_interactive_input(p_ro, &reg, 50, 50), Err(SpatialError::PortalReadOnly));

        let p_int = pm.create_portal(flags, &reg, w_pe, LogicalRect::new(100, 200, 400, 200), LogicalRect::new(0, 0, 200, 100), PortalMode::InteractiveAuthorized, false).unwrap();
        assert_eq!(pm.map_interactive_input(p_int, &reg, 100, 50), Ok((300, 300)));
        pm.set_active(p_int, false).unwrap();
        assert_eq!(pm.effective_refresh_hz(p_int), Some(4));

        reg.destroy_window(w_pe).unwrap();
        assert_eq!(pm.on_source_closed(w_pe), 1);
    }

    #[test]
    fn adaptive_tiling_context_modes_and_ambient_fx_budget() {
        let flags = ExperimentalFlags {
            adaptive_tiling: true,
            context_modes: true,
            ambient_fx: true,
            ..ExperimentalFlags::all_off()
        };
        let mut reg = WindowRegistry::new();
        let w1 = mk_win(&mut reg, 10, WindowAbi::Native, LogicalRect::new(50, 50, 400, 300), WindowCaps::standard(), SizeConstraints::default());
        let w2 = mk_win(
            &mut reg, 20, WindowAbi::Elf64, LogicalRect::new(120, 120, 500, 350),
            WindowCaps::standard(),
            SizeConstraints { min_width: 600, min_height: 300, max_width: 0, max_height: 0 },
        );

        let mut sug = AdaptiveLayoutSuggester::new();
        let preview = sug.suggest(flags, &reg, &[w1, w2], LogicalRect::new(0, 0, 1000, 800)).unwrap();
        // w2 min_width=600 respected!
        assert_eq!(preview.placements[1].1.width, 600);
        // Reject leaves original bounds untouched.
        assert!(sug.reject());
        assert_eq!(reg.get(w1).unwrap().frame_rect, LogicalRect::new(50, 50, 400, 300));

        // Re-suggest -> accept -> undo restores original geometry!
        sug.suggest(flags, &reg, &[w1, w2], LogicalRect::new(0, 0, 1000, 800)).unwrap();
        assert_eq!(sug.accept(&mut reg), Ok(2));
        assert_eq!(reg.get(w1).unwrap().frame_rect, LogicalRect::new(0, 0, 500, 800));
        assert_eq!(sug.undo(&mut reg), Ok(2));
        assert_eq!(reg.get(w1).unwrap().frame_rect, LogicalRect::new(50, 50, 400, 300));

        // ContextModeEngine: explicit rules + undo + opt-out reverts to Classic!
        let mut ctx = ContextModeEngine::new();
        ctx.add_rule(ContextRule {
            name: "WorkHours".to_string(),
            mode: ContextMode::Work,
            trigger: ContextTrigger::TimeWindow { start_hour: 9, end_hour: 17 },
        });
        assert_eq!(ctx.preview_for(flags, 10, None, false), Ok(ContextMode::Work));
        ctx.apply_mode(flags, ContextMode::Work).unwrap();
        assert_eq!(ctx.active_mode(), ContextMode::Work);
        assert_eq!(ctx.undo(), Some(ContextMode::Classic));
        ctx.apply_mode(flags, ContextMode::Presentation).unwrap();
        ctx.set_opt_out(true);
        assert_eq!(ctx.active_mode(), ContextMode::Classic);
        assert_eq!(ctx.apply_mode(flags, ContextMode::Gaming), Err(SpatialError::FeatureDisabled));

        // AmbientFxBudget: pauses on battery, fullscreen, reduced-motion, software fallback, or budget overflow.
        let bud = AmbientFxBudget::default();
        let active = bud.evaluate(flags, AmbientConditions { frame_time_us: 4_000, ..Default::default() });
        assert!(active.enabled && active.dynamic_light && active.particle_cap == 48);
        assert!(!bud.evaluate(flags, AmbientConditions { on_battery: true, ..Default::default() }).enabled);
        assert!(!bud.evaluate(flags, AmbientConditions { fullscreen_active: true, ..Default::default() }).enabled);
        assert!(!bud.evaluate(flags, AmbientConditions { reduced_motion: true, ..Default::default() }).enabled);
        assert!(!bud.evaluate(flags, AmbientConditions { software_renderer: true, ..Default::default() }).enabled);
        assert!(!bud.evaluate(flags, AmbientConditions { frame_time_us: 15_000, ..Default::default() }).enabled);
    }

    #[test]
    fn hkux_08_07_experimental_gate_records_and_clean_classic_restore() {
        assert_eq!(EXPERIMENTAL_GATE_RECORDS.len(), 6);
        for rec in EXPERIMENTAL_GATE_RECORDS {
            assert!(!rec.default_opt_in, "{} must default off", rec.feature_id);
            assert!(!rec.hypothesis.is_empty() && !rec.privacy_note.is_empty() && !rec.fallback_behavior.is_empty());
            assert!(!rec.supported_abis.is_empty());
            assert!(rec.ram_budget_kib > 0 && rec.gpu_budget_us > 0);
        }

        let mut flags = ExperimentalFlags {
            infinite_canvas: true,
            cross_app_docking: true,
            live_portals: true,
            adaptive_tiling: true,
            context_modes: true,
            ambient_fx: true,
        };
        let mut ctx = ContextModeEngine::new();
        ctx.apply_mode(flags, ContextMode::Gaming).unwrap();
        assert_eq!(ctx.active_mode(), ContextMode::Gaming);

        let report = disable_all_and_restore_classic(&mut flags, &mut ctx);
        assert!(report.flags_cleared && report.ambient_disabled);
        assert_eq!(report.restored_mode, ContextMode::Classic);
        assert_eq!(report.leaked_state_count, 0);
        assert_eq!(flags, ExperimentalFlags::all_off());
        assert_eq!(ctx.active_mode(), ContextMode::Classic);
    }
}

// ============================================================================
// HKUX-08-07: Experimental Gate Record & Clean Return to Classic Shell
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExperimentalGateRecord {
    pub feature_id: &'static str,
    pub hypothesis: &'static str,
    pub supported_abis: &'static [WindowAbi],
    pub privacy_note: &'static str,
    pub ram_budget_kib: u32,
    pub gpu_budget_us: u32,
    pub default_opt_in: bool,
    pub fallback_behavior: &'static str,
}

const ALL_ABIS: &[WindowAbi] = &[WindowAbi::Native, WindowAbi::Pe32, WindowAbi::Pe32Plus, WindowAbi::Elf64, WindowAbi::Elf32];

pub const EXPERIMENTAL_GATE_RECORDS: &[ExperimentalGateRecord] = &[
    ExperimentalGateRecord {
        feature_id: "HKUX-08-01",
        hypothesis: "Infinite 2D spatial canvas improves multi-project orientation",
        supported_abis: ALL_ABIS,
        privacy_note: "Local geometry only; zero cloud telemetry",
        ram_budget_kib: 4096,
        gpu_budget_us: 4000,
        default_opt_in: false,
        fallback_behavior: "Standard paged virtual workspaces",
    },
    ExperimentalGateRecord {
        feature_id: "HKUX-08-02",
        hypothesis: "2.5D depth stacks improve window layering legibility",
        supported_abis: ALL_ABIS,
        privacy_note: "Protected windows render zero-pixel placeholder",
        ram_budget_kib: 4096,
        gpu_budget_us: 4000,
        default_opt_in: false,
        fallback_behavior: "Flat 2D Kinetic Glass Z-order",
    },
    ExperimentalGateRecord {
        feature_id: "HKUX-08-03",
        hypothesis: "Spatial Explorer clusters clarify large directories",
        supported_abis: ALL_ABIS,
        privacy_note: "Respects VFS permissions and /home/.hkos exclusion",
        ram_budget_kib: 2048,
        gpu_budget_us: 3000,
        default_opt_in: false,
        fallback_behavior: "Virtualized 2D Details/List Explorer",
    },
    ExperimentalGateRecord {
        feature_id: "HKUX-08-04",
        hypothesis: "Radial quick-action menu speeds pointer/touch commands",
        supported_abis: ALL_ABIS,
        privacy_note: "Local session actions only",
        ram_budget_kib: 512,
        gpu_budget_us: 1500,
        default_opt_in: false,
        fallback_behavior: "Classic keyboard-accessible context menu",
    },
    ExperimentalGateRecord {
        feature_id: "HKUX-08-05",
        hypothesis: "Explicit context modes reduce manual window rearrangement",
        supported_abis: ALL_ABIS,
        privacy_note: "No background screen scraping; explicit rules only",
        ram_budget_kib: 512,
        gpu_budget_us: 1000,
        default_opt_in: false,
        fallback_behavior: "ContextMode::Classic",
    },
    ExperimentalGateRecord {
        feature_id: "HKUX-08-06",
        hypothesis: "Budget-capped ambient effects add visual polish on AC GPU systems",
        supported_abis: ALL_ABIS,
        privacy_note: "Pure procedural shaders/pixels; zero network access",
        ram_budget_kib: 2048,
        gpu_budget_us: DEFAULT_AMBIENT_FRAME_BUDGET_US,
        default_opt_in: false,
        fallback_behavior: "Static wallpaper (paused on battery/software/reduced-motion)",
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClassicRestoreReport {
    pub flags_cleared: bool,
    pub restored_mode: ContextMode,
    pub ambient_disabled: bool,
    pub leaked_state_count: usize,
}

/// Disable every experimental M08 flag and return cleanly to the stable classic shell (`HKUX-08-07`).
pub fn disable_all_and_restore_classic(
    flags: &mut ExperimentalFlags,
    ctx: &mut ContextModeEngine,
) -> ClassicRestoreReport {
    *flags = ExperimentalFlags::all_off();
    ctx.set_opt_out(true);
    let ambient = AmbientFxBudget::default().evaluate(*flags, AmbientConditions::default());
    let leaked = usize::from(*flags != ExperimentalFlags::all_off())
        + usize::from(ctx.active_mode() != ContextMode::Classic)
        + usize::from(ambient.enabled);
    ClassicRestoreReport {
        flags_cleared: *flags == ExperimentalFlags::all_off(),
        restored_mode: ctx.active_mode(),
        ambient_disabled: !ambient.enabled,
        leaked_state_count: leaked,
    }
}
