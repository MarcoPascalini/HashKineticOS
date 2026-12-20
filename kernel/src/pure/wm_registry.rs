// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Unified cross-ABI window registry, snapping/tiling, multi-monitor continuity,
//! searchable MRU switcher, input/modality router, and taskbar projection.
//!
//! Pure `#![no_std]` + `alloc` logic: zero floating-point, zero `unsafe`, zero panics.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Maximum number of simultaneous windows tracked in a registry (DoS bound).
pub const MAX_WINDOWS: usize = 1024;
/// Maximum number of saved snap presets.
pub const MAX_SNAP_PRESETS: usize = 64;
/// Maximum UTF-8 byte length stored for a window title.
pub const MAX_TITLE_BYTES: usize = 256;
/// Maximum UTF-8 byte length stored for a normalized application ID.
pub const MAX_APP_ID_BYTES: usize = 128;

/// Emergency key code constants (layout-independent logical codes).
pub const KEY_TAB: u16 = 0x0009;
pub const KEY_ESC: u16 = 0x001B;
pub const KEY_F4: u16 = 0x0073;

/// Session-scoped stable window identifier (never zero).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowId(pub u64);

/// Generation-guarded window handle rejecting stale IDs and PID-reuse races.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowHandle {
    pub id: WindowId,
    pub generation: u64,
}

/// User session identifier isolating windows, focus, and input across sessions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SessionId(pub u32);

/// Stable display output identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DisplayId(pub u32);

/// Virtual workspace identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WorkspaceId(pub u16);

/// Application/window icon resource identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IconId(pub u32);

/// Opaque bridge handle (e.g., native slot, Win32 HWND, Wayland/X11 surface ID).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BridgeRef(pub u64);

/// Originating application ABI participating in the unified HKOS desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WindowAbi {
    Native,
    Pe32Plus,
    Pe32,
    Wow64,
    Elf64,
    ElfX32,
    Elf32,
}

/// Top-level window lifecycle visibility/presentation state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WindowState {
    Visible,
    Hidden,
    Minimized,
    Maximized,
    Fullscreen,
}

impl WindowState {
    /// True if the window is currently mapped on screen and eligible for hit-testing.
    pub fn is_mapped(self) -> bool {
        matches!(self, Self::Visible | Self::Maximized | Self::Fullscreen)
    }
}

/// Modal isolation scope: never blocks unrelated applications or other sessions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModalScope {
    None,
    /// Blocks only its direct owner/parent ancestor chain.
    OwnerChain,
    /// Blocks all windows of the same `(owner_session, pid)` process except itself/descendants.
    Application,
}

/// Explicit per-window shell and adapter capabilities.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct WindowCaps {
    pub resize: bool,
    pub capture: bool,
    pub dock: bool,
    pub accessible_actions: bool,
    pub restore_session: bool,
}

impl WindowCaps {
    /// Default capabilities for a standard interactive resizable top-level window.
    pub const fn standard() -> Self {
        Self {
            resize: true,
            capture: true,
            dock: true,
            accessible_actions: true,
            restore_session: false,
        }
    }
}

/// Integer logical rectangle in virtual desktop coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct LogicalRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl LogicalRect {
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self { x, y, width, height }
    }

    pub fn right(self) -> i32 {
        self.x.saturating_add(self.width.min(i32::MAX as u32) as i32)
    }

    pub fn bottom(self) -> i32 {
        self.y.saturating_add(self.height.min(i32::MAX as u32) as i32)
    }

    pub fn contains(self, px: i32, py: i32) -> bool {
        self.width > 0
            && self.height > 0
            && px >= self.x
            && px < self.right()
            && py >= self.y
            && py < self.bottom()
    }
}

/// Min/max size bounds in logical pixels (`0` for max means unbounded).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SizeConstraints {
    pub min_width: u32,
    pub min_height: u32,
    pub max_width: u32,
    pub max_height: u32,
}

impl Default for SizeConstraints {
    fn default() -> Self {
        Self {
            min_width: 120,
            min_height: 80,
            max_width: 0,
            max_height: 0,
        }
    }
}

impl SizeConstraints {
    /// Clamp `(w, h)` to satisfy min and optional max constraints.
    pub fn clamp(self, w: u32, h: u32) -> (u32, u32) {
        let min_w = self.min_width.max(1);
        let min_h = self.min_height.max(1);
        let mut cw = w.max(min_w);
        let mut ch = h.max(min_h);
        if self.max_width > 0 {
            let max_w = self.max_width.max(min_w);
            cw = cw.min(max_w);
        }
        if self.max_height > 0 {
            let max_h = self.max_height.max(min_h);
            ch = ch.min(max_h);
        }
        (cw, ch)
    }
}

/// Connected display output geometry and usable work area (excluding taskbar/dock).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayWorkArea {
    pub id: DisplayId,
    pub bounds: LogicalRect,
    pub work_area: LogicalRect,
    pub scale_pct: u16,
    pub primary: bool,
}

/// Window snapping/tiling zones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SnapZone {
    LeftHalf,
    RightHalf,
    TopHalf,
    BottomHalf,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Maximize,
}

/// Saved snap layout preset using integer permille (`0..=1000`) when custom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapPreset {
    pub name: String,
    pub zone: SnapZone,
    pub display_id: Option<DisplayId>,
    /// Optional custom `(x_pm, y_pm, w_pm, h_pm)` in `0..=1000` permille of `work_area`.
    pub custom_permille: Option<(u16, u16, u16, u16)>,
}

/// Close-veto handshake state machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseState {
    Open,
    CloseRequested { request_seq: u64, requested_at_ms: u64 },
    Vetoed { request_seq: u64, reason_code: u32 },
}

/// Errors returned by unified window management operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WmError {
    StaleHandle,
    CrossSessionDenied,
    PidMismatch,
    InvalidBounds,
    InvalidParentOrOwner,
    CycleDetected,
    BlockedByModal { modal: WindowHandle },
    NotActivatable,
    FocusStealingDenied,
    SnappingDisabled,
    NotResizable,
    PresetNotFound,
    CloseSequenceMismatch,
    CapacityExceeded,
}

/// Creation descriptor for registering a native, PE/Win32, or Linux/ELF window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowCreateSpec {
    pub owner_session: SessionId,
    pub pid: u32,
    pub tid: u32,
    pub app_id: String,
    pub abi: WindowAbi,
    pub bridge_ref: BridgeRef,
    pub title: String,
    pub icon_id: IconId,
    pub client_rect: LogicalRect,
    pub frame_rect: LogicalRect,
    pub constraints: SizeConstraints,
    pub display_id: DisplayId,
    pub workspace_id: WorkspaceId,
    pub state: WindowState,
    pub parent: Option<WindowHandle>,
    pub owner: Option<WindowHandle>,
    pub modal_scope: ModalScope,
    pub caps: WindowCaps,
    pub transient: bool,
    pub splash: bool,
    pub topmost: bool,
}

/// Canonical unified window record held by `WindowRegistry`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowRecord {
    pub handle: WindowHandle,
    pub owner_session: SessionId,
    pub pid: u32,
    pub tid: u32,
    pub app_id: String,
    pub abi: WindowAbi,
    pub bridge_ref: BridgeRef,
    pub title: String,
    pub icon_id: IconId,
    pub client_rect: LogicalRect,
    pub frame_rect: LogicalRect,
    pub restore_rect: LogicalRect,
    pub constraints: SizeConstraints,
    pub display_id: DisplayId,
    pub preferred_display_id: Option<DisplayId>,
    pub preferred_rel_rect: Option<LogicalRect>,
    pub workspace_id: WorkspaceId,
    pub state: WindowState,
    pub parent: Option<WindowHandle>,
    pub owner: Option<WindowHandle>,
    pub modal_scope: ModalScope,
    pub caps: WindowCaps,
    pub transient: bool,
    pub splash: bool,
    pub topmost: bool,
    pub snap_zone: Option<SnapZone>,
    pub z_order: u64,
    pub mru_seq: u64,
    pub needs_attention: bool,
    pub close_state: CloseState,
}

fn truncate_utf8(input: &str, max_bytes: usize) -> String {
    let trimmed = input.trim();
    if trimmed.len() <= max_bytes {
        return trimmed.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !trimmed.is_char_boundary(end) {
        end -= 1;
    }
    trimmed[..end].to_string()
}

fn normalize_app_id(raw: &str, pid: u32, abi: WindowAbi) -> String {
    let mut out = String::new();
    for ch in raw.trim().chars() {
        if out.len() >= MAX_APP_ID_BYTES {
            break;
        }
        let lower = ch.to_ascii_lowercase();
        if !lower.is_control() {
            out.push(lower);
        }
    }
    if out.is_empty() {
        let tag = match abi {
            WindowAbi::Native => "native",
            WindowAbi::Pe32Plus => "pe64",
            WindowAbi::Pe32 => "pe32",
            WindowAbi::Wow64 => "wow64",
            WindowAbi::Elf64 => "elf64",
            WindowAbi::ElfX32 => "elfx32",
            WindowAbi::Elf32 => "elf32",
        };
        alloc::format!("app.{}.{}", tag, pid)
    } else {
        out
    }
}

/// Compute the target logical rectangle for a snap zone inside `work_area`,
/// clamping strictly to `constraints` while keeping the window reachable inside `work_area`.
pub fn compute_snap_rect(
    zone: SnapZone,
    work_area: LogicalRect,
    constraints: SizeConstraints,
) -> LogicalRect {
    let wa_w = work_area.width.max(1);
    let wa_h = work_area.height.max(1);
    let half_w = (wa_w / 2).max(1);
    let rem_w = wa_w.saturating_sub(half_w).max(1);
    let half_h = (wa_h / 2).max(1);
    let rem_h = wa_h.saturating_sub(half_h).max(1);

    let (raw_x, raw_y, raw_w, raw_h) = match zone {
        SnapZone::LeftHalf => (work_area.x, work_area.y, half_w, wa_h),
        SnapZone::RightHalf => (work_area.x.saturating_add(half_w as i32), work_area.y, rem_w, wa_h),
        SnapZone::TopHalf => (work_area.x, work_area.y, wa_w, half_h),
        SnapZone::BottomHalf => (work_area.x, work_area.y.saturating_add(half_h as i32), wa_w, rem_h),
        SnapZone::TopLeft => (work_area.x, work_area.y, half_w, half_h),
        SnapZone::TopRight => (work_area.x.saturating_add(half_w as i32), work_area.y, rem_w, half_h),
        SnapZone::BottomLeft => (work_area.x, work_area.y.saturating_add(half_h as i32), half_w, rem_h),
        SnapZone::BottomRight => (
            work_area.x.saturating_add(half_w as i32),
            work_area.y.saturating_add(half_h as i32),
            rem_w,
            rem_h,
        ),
        SnapZone::Maximize => (work_area.x, work_area.y, wa_w, wa_h),
    };

    clamp_rect_to_work_area(LogicalRect::new(raw_x, raw_y, raw_w, raw_h), work_area, constraints)
}

fn clamp_rect_to_work_area(
    rect: LogicalRect,
    work_area: LogicalRect,
    constraints: SizeConstraints,
) -> LogicalRect {
    let (cw, ch) = constraints.clamp(rect.width, rect.height);
    let max_x = work_area.x.saturating_add(
        (work_area.width.min(i32::MAX as u32) as i32)
            .saturating_sub(cw.min(i32::MAX as u32) as i32)
            .max(0),
    );
    let max_y = work_area.y.saturating_add(
        (work_area.height.min(i32::MAX as u32) as i32)
            .saturating_sub(ch.min(i32::MAX as u32) as i32)
            .max(0),
    );
    let x = rect.x.clamp(work_area.x, max_x);
    let y = rect.y.clamp(work_area.y, max_y);
    LogicalRect::new(x, y, cw, ch)
}

/// Unified cross-ABI window registry with generation-checked handles, modality isolation,
/// snapping/tiling presets, multi-monitor continuity, and anti-focus-stealing policy.
#[derive(Clone, Debug)]
pub struct WindowRegistry {
    windows: BTreeMap<WindowId, WindowRecord>,
    next_id: u64,
    next_generation: u64,
    next_z: u64,
    next_mru: u64,
    next_close_seq: u64,
    focused_by_session: BTreeMap<SessionId, WindowHandle>,
    last_user_input_by_session: BTreeMap<SessionId, u64>,
    snapping_enabled: bool,
    snap_presets: Vec<SnapPreset>,
}

impl Default for WindowRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowRegistry {
    pub fn new() -> Self {
        Self {
            windows: BTreeMap::new(),
            next_id: 1,
            next_generation: 1,
            next_z: 1,
            next_mru: 1,
            next_close_seq: 1,
            focused_by_session: BTreeMap::new(),
            last_user_input_by_session: BTreeMap::new(),
            snapping_enabled: true,
            snap_presets: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.windows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }

    /// Look up a window only if both `WindowId` AND monotonic `generation` match.
    pub fn get(&self, handle: WindowHandle) -> Option<&WindowRecord> {
        self.windows
            .get(&handle.id)
            .filter(|w| w.handle.generation == handle.generation)
    }

    /// Verify a handle is currently live.
    pub fn verify_handle(&self, handle: WindowHandle) -> Result<(), WmError> {
        if self.get(handle).is_some() {
            Ok(())
        } else {
            Err(WmError::StaleHandle)
        }
    }

    /// Verify a handle is live AND belongs to `(session, pid)` (prevents PID reuse races).
    pub fn verify_handle_for_process(
        &self,
        handle: WindowHandle,
        session: SessionId,
        pid: u32,
    ) -> Result<&WindowRecord, WmError> {
        let rec = self.get(handle).ok_or(WmError::StaleHandle)?;
        if rec.owner_session != session {
            return Err(WmError::CrossSessionDenied);
        }
        if rec.pid != pid {
            return Err(WmError::PidMismatch);
        }
        Ok(rec)
    }

    /// Register a new window across Native, PE/Win32/WOW64, or Linux ELF ABIs.
    pub fn register_window(&mut self, spec: WindowCreateSpec) -> Result<WindowHandle, WmError> {
        if self.windows.len() >= MAX_WINDOWS {
            return Err(WmError::CapacityExceeded);
        }
        if spec.frame_rect.width == 0 || spec.frame_rect.height == 0 {
            return Err(WmError::InvalidBounds);
        }
        for rel in [spec.parent, spec.owner].into_iter().flatten() {
            let parent_rec = self.get(rel).ok_or(WmError::InvalidParentOrOwner)?;
            if parent_rec.owner_session != spec.owner_session {
                return Err(WmError::CrossSessionDenied);
            }
        }

        let (fw, fh) = spec.constraints.clamp(spec.frame_rect.width, spec.frame_rect.height);
        let frame_rect = LogicalRect::new(spec.frame_rect.x, spec.frame_rect.y, fw, fh);
        let cw = if spec.client_rect.width == 0 { fw } else { spec.client_rect.width.min(fw) };
        let ch = if spec.client_rect.height == 0 { fh } else { spec.client_rect.height.min(fh) };
        let client_rect = LogicalRect::new(spec.client_rect.x, spec.client_rect.y, cw, ch);

        let id = WindowId(self.next_id);
        let generation = self.next_generation;
        self.next_id = self.next_id.saturating_add(1);
        self.next_generation = self.next_generation.saturating_add(1);
        let z_order = self.alloc_z();
        let mru_seq = self.alloc_mru();
        let handle = WindowHandle { id, generation };

        let record = WindowRecord {
            handle,
            owner_session: spec.owner_session,
            pid: spec.pid,
            tid: spec.tid,
            app_id: normalize_app_id(&spec.app_id, spec.pid, spec.abi),
            abi: spec.abi,
            bridge_ref: spec.bridge_ref,
            title: truncate_utf8(&spec.title, MAX_TITLE_BYTES),
            icon_id: spec.icon_id,
            client_rect,
            frame_rect,
            restore_rect: frame_rect,
            constraints: spec.constraints,
            display_id: spec.display_id,
            preferred_display_id: Some(spec.display_id),
            preferred_rel_rect: None,
            workspace_id: spec.workspace_id,
            state: spec.state,
            parent: spec.parent,
            owner: spec.owner,
            modal_scope: spec.modal_scope,
            caps: spec.caps,
            transient: spec.transient,
            splash: spec.splash,
            topmost: spec.topmost,
            snap_zone: None,
            z_order,
            mru_seq,
            needs_attention: false,
            close_state: CloseState::Open,
        };
        self.windows.insert(id, record);
        Ok(handle)
    }

    fn alloc_z(&mut self) -> u64 {
        let z = self.next_z;
        self.next_z = self.next_z.saturating_add(1);
        z
    }

    fn alloc_mru(&mut self) -> u64 {
        let m = self.next_mru;
        self.next_mru = self.next_mru.saturating_add(1);
        m
    }

    /// Update window title (generation-checked).
    pub fn set_title(&mut self, handle: WindowHandle, title: &str) -> Result<(), WmError> {
        let rec = self.get_mut(handle).ok_or(WmError::StaleHandle)?;
        rec.title = truncate_utf8(title, MAX_TITLE_BYTES);
        Ok(())
    }

    /// Update window icon ID (generation-checked).
    pub fn set_icon(&mut self, handle: WindowHandle, icon_id: IconId) -> Result<(), WmError> {
        let rec = self.get_mut(handle).ok_or(WmError::StaleHandle)?;
        rec.icon_id = icon_id;
        Ok(())
    }

    /// Transition window presentation state, clearing focus if hidden/minimized.
    pub fn set_state(&mut self, handle: WindowHandle, state: WindowState) -> Result<(), WmError> {
        let session = {
            let rec = self.get_mut(handle).ok_or(WmError::StaleHandle)?;
            if state == WindowState::Visible && rec.state == WindowState::Maximized {
                rec.frame_rect = rec.restore_rect;
                rec.snap_zone = None;
            }
            rec.state = state;
            rec.owner_session
        };
        if !state.is_mapped() && self.focused_window(session) == Some(handle) {
            self.focused_by_session.remove(&session);
            self.repair_focus_for_session(session);
        }
        Ok(())
    }

    /// Resize/move a window, enforcing `SizeConstraints` and `WindowCaps::resize`.
    pub fn set_bounds(
        &mut self,
        handle: WindowHandle,
        frame_rect: LogicalRect,
        client_rect: LogicalRect,
    ) -> Result<LogicalRect, WmError> {
        if frame_rect.width == 0 || frame_rect.height == 0 {
            return Err(WmError::InvalidBounds);
        }
        let rec = self.get_mut(handle).ok_or(WmError::StaleHandle)?;
        let size_changed =
            frame_rect.width != rec.frame_rect.width || frame_rect.height != rec.frame_rect.height;
        if size_changed && !rec.caps.resize {
            return Err(WmError::NotResizable);
        }
        let (fw, fh) = rec.constraints.clamp(frame_rect.width, frame_rect.height);
        let clamped_frame = LogicalRect::new(frame_rect.x, frame_rect.y, fw, fh);
        let cw = if client_rect.width == 0 { fw } else { client_rect.width.min(fw) };
        let ch = if client_rect.height == 0 { fh } else { client_rect.height.min(fh) };
        rec.frame_rect = clamped_frame;
        rec.client_rect = LogicalRect::new(client_rect.x, client_rect.y, cw, ch);
        if rec.snap_zone.is_none() && rec.state == WindowState::Visible {
            rec.restore_rect = clamped_frame;
        }
        Ok(clamped_frame)
    }

    /// Move a window to another virtual workspace.
    pub fn move_to_workspace(
        &mut self,
        handle: WindowHandle,
        workspace: WorkspaceId,
    ) -> Result<(), WmError> {
        let rec = self.get_mut(handle).ok_or(WmError::StaleHandle)?;
        rec.workspace_id = workspace;
        Ok(())
    }

    /// Initiate the close-veto handshake; returns a monotonic `request_seq` for `respond_close`.
    pub fn request_close(&mut self, handle: WindowHandle, now_ms: u64) -> Result<u64, WmError> {
        let seq = self.next_close_seq;
        self.next_close_seq = self.next_close_seq.saturating_add(1);
        let rec = self.get_mut(handle).ok_or(WmError::StaleHandle)?;
        rec.close_state = CloseState::CloseRequested {
            request_seq: seq,
            requested_at_ms: now_ms,
        };
        Ok(seq)
    }

    /// Complete the close-veto handshake. Returns `Ok(true)` if closed, `Ok(false)` if vetoed.
    pub fn respond_close(
        &mut self,
        handle: WindowHandle,
        request_seq: u64,
        allow: bool,
        reason_code: u32,
    ) -> Result<bool, WmError> {
        {
            let rec = self.get(handle).ok_or(WmError::StaleHandle)?;
            match rec.close_state {
                CloseState::CloseRequested { request_seq: cur, .. } if cur == request_seq => {}
                _ => return Err(WmError::CloseSequenceMismatch),
            }
        }
        if allow {
            let _ = self.destroy_window(handle)?;
            Ok(true)
        } else {
            if let Some(rec) = self.get_mut(handle) {
                rec.close_state = CloseState::Vetoed {
                    request_seq,
                    reason_code,
                };
            }
            Ok(false)
        }
    }

    /// Destroy a window and recursively clean up any orphaned child/owned surfaces.
    pub fn destroy_window(&mut self, handle: WindowHandle) -> Result<Vec<WindowHandle>, WmError> {
        let session = self.get(handle).ok_or(WmError::StaleHandle)?.owner_session;
        let removed = self.remove_cascade(&[handle]);
        if removed
            .iter()
            .any(|h| self.focused_window(session) == Some(*h))
        {
            self.focused_by_session.remove(&session);
            self.repair_focus_for_session(session);
        }
        Ok(removed)
    }

    /// Clean up all windows of an exiting/crashed process and any orphaned owned/child windows.
    pub fn on_process_exit(&mut self, session: SessionId, pid: u32) -> Vec<WindowHandle> {
        let roots: Vec<WindowHandle> = self
            .windows
            .values()
            .filter(|w| w.owner_session == session && w.pid == pid)
            .map(|w| w.handle)
            .collect();
        if roots.is_empty() {
            return Vec::new();
        }
        let removed = self.remove_cascade(&roots);
        if removed
            .iter()
            .any(|h| self.focused_window(session) == Some(*h))
        {
            self.focused_by_session.remove(&session);
            self.repair_focus_for_session(session);
        }
        removed
    }

    fn remove_cascade(&mut self, roots: &[WindowHandle]) -> Vec<WindowHandle> {
        let mut queue: Vec<WindowHandle> = roots.to_vec();
        let mut removed = Vec::new();
        while let Some(h) = queue.pop() {
            let matches_gen = self
                .windows
                .get(&h.id)
                .map_or(false, |w| w.handle.generation == h.generation);
            if !matches_gen {
                continue;
            }
            self.windows.remove(&h.id);
            removed.push(h);
            let orphans: Vec<WindowHandle> = self
                .windows
                .values()
                .filter(|w| w.parent == Some(h) || w.owner == Some(h))
                .map(|w| w.handle)
                .collect();
            for o in orphans {
                queue.push(o);
            }
        }
        removed
    }

    fn get_mut(&mut self, handle: WindowHandle) -> Option<&mut WindowRecord> {
        self.windows
            .get_mut(&handle.id)
            .filter(|w| w.handle.generation == handle.generation)
    }

    /// Returns true if `ancestor` is in `descendant`'s `owner`/`parent` chain (bounded walk).
    fn is_in_owner_chain(&self, ancestor: WindowHandle, descendant: WindowHandle) -> bool {
        let mut cur = descendant;
        for _ in 0..32 {
            let Some(rec) = self.get(cur) else {
                return false;
            };
            if rec.owner == Some(ancestor) || rec.parent == Some(ancestor) {
                return true;
            }
            match rec.owner.or(rec.parent) {
                Some(next) if next != cur => cur = next,
                _ => return false,
            }
        }
        false
    }

    /// Return the topmost active modal window currently blocking `target`, if any.
    /// Guarantees modal dialogs NEVER block unrelated applications or other sessions.
    pub fn blocking_modal(&self, target: WindowHandle) -> Option<WindowHandle> {
        let t_rec = self.get(target)?;
        let mut best: Option<(u64, WindowHandle)> = None;
        for cand in self.windows.values() {
            if cand.handle == target {
                continue;
            }
            if cand.owner_session != t_rec.owner_session {
                continue;
            }
            if !cand.state.is_mapped() {
                continue;
            }
            let blocks = match cand.modal_scope {
                ModalScope::None => false,
                ModalScope::OwnerChain => self.is_in_owner_chain(target, cand.handle),
                ModalScope::Application => {
                    cand.pid == t_rec.pid && !self.is_in_owner_chain(cand.handle, target)
                }
            };
            if blocks {
                if best.map_or(true, |(bz, _)| cand.z_order > bz) {
                    best = Some((cand.z_order, cand.handle));
                }
            }
        }
        best.map(|(_, h)| h)
    }

    /// Currently focused window for `session`, if still live.
    pub fn focused_window(&self, session: SessionId) -> Option<WindowHandle> {
        self.focused_by_session
            .get(&session)
            .copied()
            .filter(|&h| self.get(h).is_some())
    }

    /// Record timestamp of genuine user interaction in `session` for anti-focus-stealing.
    pub fn record_user_input(&mut self, session: SessionId, timestamp_ms: u64) {
        let entry = self.last_user_input_by_session.entry(session).or_insert(0);
        if timestamp_ms > *entry {
            *entry = timestamp_ms;
        }
    }

    /// Request focus/activation for `handle` enforcing modality isolation and
    /// anti-focus-stealing timestamp policy (`HKUX-04-18`).
    pub fn request_focus(
        &mut self,
        handle: WindowHandle,
        event_timestamp_ms: u64,
        user_initiated: bool,
    ) -> Result<(), WmError> {
        let (session, pid, state, splash) = {
            let rec = self.get(handle).ok_or(WmError::StaleHandle)?;
            (rec.owner_session, rec.pid, rec.state, rec.splash)
        };
        if state == WindowState::Hidden || splash {
            return Err(WmError::NotActivatable);
        }
        if let Some(modal) = self.blocking_modal(handle) {
            return Err(WmError::BlockedByModal { modal });
        }

        if !user_initiated {
            let last_input = self
                .last_user_input_by_session
                .get(&session)
                .copied()
                .unwrap_or(0);
            if let Some(cur_h) = self.focused_window(session) {
                if cur_h != handle {
                    let same_pid = self.get(cur_h).map_or(false, |w| w.pid == pid);
                    if !same_pid && event_timestamp_ms < last_input {
                        if let Some(rec) = self.get_mut(handle) {
                            rec.needs_attention = true;
                        }
                        return Err(WmError::FocusStealingDenied);
                    }
                }
            }
        } else {
            self.record_user_input(session, event_timestamp_ms);
        }

        let new_z = self.alloc_z();
        let new_mru = self.alloc_mru();
        if let Some(rec) = self.get_mut(handle) {
            if rec.state == WindowState::Minimized {
                rec.state = WindowState::Visible;
            }
            rec.z_order = new_z;
            rec.mru_seq = new_mru;
            rec.needs_attention = false;
        }
        self.focused_by_session.insert(session, handle);
        Ok(())
    }

    fn repair_focus_for_session(&mut self, session: SessionId) {
        let next = self
            .windows
            .values()
            .filter(|w| {
                w.owner_session == session
                    && w.state.is_mapped()
                    && !w.splash
                    && self.blocking_modal(w.handle).is_none()
            })
            .max_by_key(|w| (w.topmost, w.mru_seq, w.z_order))
            .map(|w| w.handle);
        if let Some(h) = next {
            self.focused_by_session.insert(session, h);
        }
    }

    /// Hit-test topmost mapped window in `session` at logical `(x, y)`.
    pub fn hit_test(&self, session: SessionId, x: i32, y: i32) -> Option<WindowHandle> {
        self.windows
            .values()
            .filter(|w| {
                w.owner_session == session
                    && w.state.is_mapped()
                    && !w.splash
                    && w.frame_rect.contains(x, y)
            })
            .max_by_key(|w| (w.topmost, w.z_order))
            .map(|w| w.handle)
    }

    /// Toggle window snapping on or off (`HKUX-04-02`).
    pub fn set_snapping_enabled(&mut self, enabled: bool) {
        self.snapping_enabled = enabled;
    }

    pub fn snapping_enabled(&self) -> bool {
        self.snapping_enabled
    }

    /// Save or replace a named snap preset (bounded by `MAX_SNAP_PRESETS`).
    pub fn save_snap_preset(&mut self, preset: SnapPreset) -> Result<(), WmError> {
        let name = truncate_utf8(&preset.name, 64);
        if name.is_empty() {
            return Err(WmError::InvalidBounds);
        }
        let clean = SnapPreset {
            name: name.clone(),
            zone: preset.zone,
            display_id: preset.display_id,
            custom_permille: preset.custom_permille,
        };
        if let Some(existing) = self.snap_presets.iter_mut().find(|p| p.name == name) {
            *existing = clean;
            return Ok(());
        }
        if self.snap_presets.len() >= MAX_SNAP_PRESETS {
            return Err(WmError::CapacityExceeded);
        }
        self.snap_presets.push(clean);
        Ok(())
    }

    pub fn snap_presets(&self) -> &[SnapPreset] {
        &self.snap_presets
    }

    /// Snap a window into `zone` within `work_area`, enforcing min/max constraints.
    pub fn snap_window(
        &mut self,
        handle: WindowHandle,
        zone: SnapZone,
        work_area: LogicalRect,
    ) -> Result<LogicalRect, WmError> {
        if !self.snapping_enabled {
            return Err(WmError::SnappingDisabled);
        }
        if work_area.width == 0 || work_area.height == 0 {
            return Err(WmError::InvalidBounds);
        }
        let rec = self.get_mut(handle).ok_or(WmError::StaleHandle)?;
        if !rec.caps.resize {
            return Err(WmError::NotResizable);
        }
        if rec.snap_zone.is_none() && rec.state == WindowState::Visible {
            rec.restore_rect = rec.frame_rect;
        }
        let target = compute_snap_rect(zone, work_area, rec.constraints);
        rec.frame_rect = target;
        rec.client_rect = target;
        rec.snap_zone = Some(zone);
        rec.state = if zone == SnapZone::Maximize {
            WindowState::Maximized
        } else {
            WindowState::Visible
        };
        Ok(target)
    }

    /// Apply a saved snap preset by name within `work_area`.
    pub fn apply_snap_preset(
        &mut self,
        handle: WindowHandle,
        preset_name: &str,
        work_area: LogicalRect,
    ) -> Result<LogicalRect, WmError> {
        if !self.snapping_enabled {
            return Err(WmError::SnappingDisabled);
        }
        let preset = self
            .snap_presets
            .iter()
            .find(|p| p.name == preset_name)
            .cloned()
            .ok_or(WmError::PresetNotFound)?;
        if let Some((xp, yp, wp, hp)) = preset.custom_permille {
            let rec = self.get_mut(handle).ok_or(WmError::StaleHandle)?;
            if !rec.caps.resize {
                return Err(WmError::NotResizable);
            }
            if rec.snap_zone.is_none() && rec.state == WindowState::Visible {
                rec.restore_rect = rec.frame_rect;
            }
            let x = work_area
                .x
                .saturating_add(((work_area.width as u64 * xp.min(1000) as u64) / 1000) as i32);
            let y = work_area
                .y
                .saturating_add(((work_area.height as u64 * yp.min(1000) as u64) / 1000) as i32);
            let w = ((work_area.width as u64 * wp.clamp(1, 1000) as u64) / 1000).max(1) as u32;
            let h = ((work_area.height as u64 * hp.clamp(1, 1000) as u64) / 1000).max(1) as u32;
            let target = clamp_rect_to_work_area(
                LogicalRect::new(x, y, w, h),
                work_area,
                rec.constraints,
            );
            rec.frame_rect = target;
            rec.client_rect = target;
            rec.snap_zone = Some(preset.zone);
            rec.state = WindowState::Visible;
            Ok(target)
        } else {
            self.snap_window(handle, preset.zone, work_area)
        }
    }

    /// Restore a snapped/maximized window to its floating `restore_rect`.
    pub fn unsnap_window(&mut self, handle: WindowHandle) -> Result<LogicalRect, WmError> {
        let rec = self.get_mut(handle).ok_or(WmError::StaleHandle)?;
        let restored = rec.restore_rect;
        rec.frame_rect = restored;
        rec.client_rect = restored;
        rec.snap_zone = None;
        if rec.state == WindowState::Maximized {
            rec.state = WindowState::Visible;
        }
        Ok(restored)
    }

    /// Relocate all windows from a disconnected display onto an active fallback display
    /// (preferring primary), saving preferred monitor/relative rect for reattach (`HKUX-04-04`).
    pub fn relocate_on_display_disconnect(
        &mut self,
        disconnected: DisplayId,
        disconnected_work_area: LogicalRect,
        active_displays: &[DisplayWorkArea],
    ) -> Vec<WindowHandle> {
        let Some(target) = active_displays
            .iter()
            .copied()
            .find(|d| d.id != disconnected && d.primary)
            .or_else(|| active_displays.iter().copied().find(|d| d.id != disconnected))
        else {
            return Vec::new();
        };

        let mut moved = Vec::new();
        for rec in self.windows.values_mut() {
            if rec.display_id != disconnected {
                continue;
            }
            if rec.preferred_display_id.is_none() || rec.preferred_display_id == Some(disconnected) {
                rec.preferred_display_id = Some(disconnected);
                rec.preferred_rel_rect = Some(LogicalRect::new(
                    rec.frame_rect.x.saturating_sub(disconnected_work_area.x),
                    rec.frame_rect.y.saturating_sub(disconnected_work_area.y),
                    rec.frame_rect.width,
                    rec.frame_rect.height,
                ));
            }
            let rel_x = rec.frame_rect.x.saturating_sub(disconnected_work_area.x).max(0);
            let rel_y = rec.frame_rect.y.saturating_sub(disconnected_work_area.y).max(0);
            let desired = LogicalRect::new(
                target.work_area.x.saturating_add(rel_x),
                target.work_area.y.saturating_add(rel_y),
                rec.frame_rect.width.min(target.work_area.width.max(1)),
                rec.frame_rect.height.min(target.work_area.height.max(1)),
            );
            let clamped = clamp_rect_to_work_area(desired, target.work_area, rec.constraints);
            rec.display_id = target.id;
            rec.frame_rect = clamped;
            rec.client_rect = clamped;
            moved.push(rec.handle);
        }
        moved
    }

    /// Restore windows back to their preferred display when it is reattached (`HKUX-04-04`).
    pub fn restore_on_display_reattach(
        &mut self,
        reattached: &DisplayWorkArea,
    ) -> Vec<WindowHandle> {
        let mut restored = Vec::new();
        for rec in self.windows.values_mut() {
            if rec.preferred_display_id != Some(reattached.id) || rec.display_id == reattached.id {
                continue;
            }
            let rel = rec.preferred_rel_rect.unwrap_or(LogicalRect::new(
                0,
                0,
                rec.frame_rect.width,
                rec.frame_rect.height,
            ));
            let desired = LogicalRect::new(
                reattached.work_area.x.saturating_add(rel.x),
                reattached.work_area.y.saturating_add(rel.y),
                rel.width,
                rel.height,
            );
            let clamped = clamp_rect_to_work_area(desired, reattached.work_area, rec.constraints);
            rec.display_id = reattached.id;
            rec.frame_rect = clamped;
            rec.client_rect = clamped;
            restored.push(rec.handle);
        }
        restored
    }
}

/// Single entry inside the MRU window switcher (`HKUX-04-06`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwitcherEntry {
    pub handle: WindowHandle,
    pub app_id: String,
    pub title: String,
    pub abi: WindowAbi,
    pub icon_id: IconId,
    pub workspace_id: WorkspaceId,
    pub state: WindowState,
    pub mru_seq: u64,
    pub blocked_by_modal: Option<WindowHandle>,
}

/// Application-grouped switcher entries preserving MRU order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwitcherGroup {
    pub app_id: String,
    pub entries: Vec<SwitcherEntry>,
}

/// Searchable MRU window switcher model (`HKUX-04-06`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwitcherModel {
    pub entries: Vec<SwitcherEntry>,
    pub groups: Vec<SwitcherGroup>,
}

fn contains_ignore_ascii_case(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let h: String = haystack.chars().map(|c| c.to_ascii_lowercase()).collect();
    let n: String = needle.chars().map(|c| c.to_ascii_lowercase()).collect();
    h.contains(&n)
}

impl SwitcherModel {
    /// Build a live MRU switcher snapshot filtered by session, optional workspace,
    /// and case-insensitive substring query against window title or app_id.
    pub fn build(
        registry: &WindowRegistry,
        session: SessionId,
        workspace_filter: Option<WorkspaceId>,
        query: &str,
    ) -> Self {
        let q = query.trim();
        let mut entries: Vec<SwitcherEntry> = registry
            .windows
            .values()
            .filter(|w| {
                w.owner_session == session
                    && w.state != WindowState::Hidden
                    && !w.splash
                    && workspace_filter.map_or(true, |ws| w.workspace_id == ws)
                    && (contains_ignore_ascii_case(&w.title, q)
                        || contains_ignore_ascii_case(&w.app_id, q))
            })
            .map(|w| SwitcherEntry {
                handle: w.handle,
                app_id: w.app_id.clone(),
                title: w.title.clone(),
                abi: w.abi,
                icon_id: w.icon_id,
                workspace_id: w.workspace_id,
                state: w.state,
                mru_seq: w.mru_seq,
                blocked_by_modal: registry.blocking_modal(w.handle),
            })
            .collect();

        entries.sort_by(|a, b| b.mru_seq.cmp(&a.mru_seq).then_with(|| a.handle.id.cmp(&b.handle.id)));

        let mut groups: Vec<SwitcherGroup> = Vec::new();
        for entry in &entries {
            if let Some(g) = groups.iter_mut().find(|g| g.app_id == entry.app_id) {
                g.entries.push(entry.clone());
            } else {
                groups.push(SwitcherGroup {
                    app_id: entry.app_id.clone(),
                    entries: alloc::vec![entry.clone()],
                });
            }
        }
        Self { entries, groups }
    }

    /// Return the next activatable handle from `start_index`, skipping windows blocked behind modals.
    pub fn next_activatable(&self, start_index: usize) -> Option<WindowHandle> {
        if self.entries.is_empty() {
            return None;
        }
        let len = self.entries.len();
        for offset in 0..len {
            let idx = (start_index + offset) % len;
            let e = &self.entries[idx];
            if e.state != WindowState::Hidden && e.blocked_by_modal.is_none() {
                return Some(e.handle);
            }
        }
        None
    }

    /// Activate `handle` through the switcher; never activates a hidden or modal-blocked window.
    /// When `redirect_to_modal` is true and `handle` is blocked, focuses the blocking modal instead.
    pub fn activate(
        registry: &mut WindowRegistry,
        handle: WindowHandle,
        now_ms: u64,
        redirect_to_modal: bool,
    ) -> Result<WindowHandle, WmError> {
        match registry.request_focus(handle, now_ms, true) {
            Ok(()) => Ok(handle),
            Err(WmError::BlockedByModal { modal }) if redirect_to_modal => {
                registry.request_focus(modal, now_ms, true)?;
                Ok(modal)
            }
            Err(e) => Err(e),
        }
    }
}

/// Per-window item inside a unified taskbar group (`HKUX-04-14`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskbarWindowItem {
    pub handle: WindowHandle,
    pub title: String,
    pub icon_id: IconId,
    pub abi: WindowAbi,
    pub state: WindowState,
    pub focused: bool,
    pub needs_attention: bool,
    pub pid: u32,
}

/// Unified taskbar application group coherently merging Native/PE/ELF windows by `app_id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskbarGroup {
    pub app_id: String,
    pub icon_id: IconId,
    pub abis: Vec<WindowAbi>,
    pub windows: Vec<TaskbarWindowItem>,
    pub has_focused: bool,
    pub has_attention: bool,
    pub pinned: bool,
}

impl WindowRegistry {
    /// Project top-level windows in `session` into coherent taskbar groups by `app_id`,
    /// preserving pinned apps without duplicate groups or stale PID handles (`HKUX-04-14`).
    pub fn project_taskbar(
        &self,
        session: SessionId,
        pinned_app_ids: &[&str],
    ) -> Vec<TaskbarGroup> {
        let focused = self.focused_window(session);
        let mut groups: Vec<TaskbarGroup> = Vec::new();
        let mut index_by_app: BTreeMap<String, usize> = BTreeMap::new();

        for &raw_pin in pinned_app_ids {
            let key = raw_pin.trim().to_ascii_lowercase();
            if key.is_empty() || index_by_app.contains_key(&key) {
                continue;
            }
            let idx = groups.len();
            index_by_app.insert(key.clone(), idx);
            groups.push(TaskbarGroup {
                app_id: key,
                icon_id: IconId(0),
                abis: Vec::new(),
                windows: Vec::new(),
                has_focused: false,
                has_attention: false,
                pinned: true,
            });
        }

        for w in self.windows.values() {
            if w.owner_session != session || w.state == WindowState::Hidden || w.splash {
                continue;
            }
            if w.transient && w.owner.is_some() {
                continue;
            }
            let idx = match index_by_app.get(&w.app_id).copied() {
                Some(i) => i,
                None => {
                    let i = groups.len();
                    index_by_app.insert(w.app_id.clone(), i);
                    groups.push(TaskbarGroup {
                        app_id: w.app_id.clone(),
                        icon_id: w.icon_id,
                        abis: Vec::new(),
                        windows: Vec::new(),
                        has_focused: false,
                        has_attention: false,
                        pinned: false,
                    });
                    i
                }
            };
            let g = &mut groups[idx];
            if g.icon_id == IconId(0) && w.icon_id != IconId(0) {
                g.icon_id = w.icon_id;
            }
            if !g.abis.contains(&w.abi) {
                g.abis.push(w.abi);
            }
            let is_focused = focused == Some(w.handle);
            g.has_focused |= is_focused;
            g.has_attention |= w.needs_attention;
            g.windows.push(TaskbarWindowItem {
                handle: w.handle,
                title: w.title.clone(),
                icon_id: w.icon_id,
                abi: w.abi,
                state: w.state,
                focused: is_focused,
                needs_attention: w.needs_attention,
                pid: w.pid,
            });
        }
        groups
    }
}

/// Active input modality tracked by `InputRouter` (`HKUX-04-08`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InputModality {
    Pointer,
    Keyboard,
    Touch,
    Pen,
    Ime,
}

/// Logical keyboard modifier bitset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub alt: bool,
    pub ctrl: bool,
    pub shift: bool,
    pub meta: bool,
}

/// Reserved OS emergency global shortcuts that bypass captures, modals, and fullscreen grabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EmergencyShortcut {
    AltTab,
    CtrlEsc,
    AltF4,
}

/// Unified input events across pointer, keyboard, touch, pen, and IME.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputEvent {
    PointerMove { x: i32, y: i32, timestamp_ms: u64 },
    PointerButton { x: i32, y: i32, button: u8, pressed: bool, timestamp_ms: u64 },
    Key { key: u16, modifiers: Modifiers, pressed: bool, timestamp_ms: u64 },
    Touch { contact_id: u32, x: i32, y: i32, down: bool, timestamp_ms: u64 },
    Pen { x: i32, y: i32, pressure: u16, tip_down: bool, timestamp_ms: u64 },
    ImeCommit { byte_len: usize, preedit: bool, timestamp_ms: u64 },
}

/// Reason an input event was safely dropped rather than leaked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputDropReason {
    NoTarget,
    NoFocusedWindow,
    BlockedByModal(WindowHandle),
    StaleCaptureReleased,
}

/// Routing decision produced by `InputRouter::route`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputRouteDecision {
    EmergencyBypass {
        shortcut: EmergencyShortcut,
        target: Option<WindowHandle>,
    },
    DeliverTo {
        target: WindowHandle,
        modality: InputModality,
    },
    Dropped {
        reason: InputDropReason,
    },
}

/// Unified input and modality arbitration engine (`HKUX-04-08`, `HKUX-04-18`).
#[derive(Clone, Debug)]
pub struct InputRouter {
    active_session: SessionId,
    pointer_capture: Option<WindowHandle>,
    touch_captures: BTreeMap<u32, WindowHandle>,
    active_modality: InputModality,
    last_input_ms: u64,
}

impl InputRouter {
    pub fn new(active_session: SessionId) -> Self {
        Self {
            active_session,
            pointer_capture: None,
            touch_captures: BTreeMap::new(),
            active_modality: InputModality::Pointer,
            last_input_ms: 0,
        }
    }

    pub fn active_session(&self) -> SessionId {
        self.active_session
    }

    pub fn active_modality(&self) -> InputModality {
        self.active_modality
    }

    pub fn pointer_capture(&self) -> Option<WindowHandle> {
        self.pointer_capture
    }

    /// Switch active user session, dropping any captures from the previous session.
    pub fn switch_session(&mut self, session: SessionId) {
        if self.active_session != session {
            self.active_session = session;
            self.pointer_capture = None;
            self.touch_captures.clear();
        }
    }

    /// Grant pointer capture to a live, mapped, unblocked window in the active session.
    pub fn set_pointer_capture(
        &mut self,
        registry: &WindowRegistry,
        handle: WindowHandle,
    ) -> Result<(), WmError> {
        let rec = registry.get(handle).ok_or(WmError::StaleHandle)?;
        if rec.owner_session != self.active_session {
            return Err(WmError::CrossSessionDenied);
        }
        if !rec.state.is_mapped() || !rec.caps.capture {
            return Err(WmError::NotActivatable);
        }
        if let Some(modal) = registry.blocking_modal(handle) {
            return Err(WmError::BlockedByModal { modal });
        }
        self.pointer_capture = Some(handle);
        Ok(())
    }

    /// Release pointer/touch captures held by any closed or crashed window.
    pub fn release_capture_for(&mut self, handle: WindowHandle) {
        if self.pointer_capture == Some(handle) {
            self.pointer_capture = None;
        }
        self.touch_captures.retain(|_, v| *v != handle);
    }

    /// Reconcile captures with `registry` after close/crash/process exit so desktop is never trapped.
    pub fn reconcile_with_registry(&mut self, registry: &WindowRegistry) {
        let valid = |h: WindowHandle| {
            registry.get(h).map_or(false, |w| {
                w.owner_session == self.active_session
                    && w.state.is_mapped()
                    && registry.blocking_modal(h).is_none()
            })
        };
        if let Some(h) = self.pointer_capture {
            if !valid(h) {
                self.pointer_capture = None;
            }
        }
        self.touch_captures.retain(|_, h| valid(*h));
    }

    fn check_emergency(key: u16, m: Modifiers) -> Option<EmergencyShortcut> {
        if m.alt && !m.ctrl && key == KEY_TAB {
            Some(EmergencyShortcut::AltTab)
        } else if m.ctrl && !m.alt && key == KEY_ESC {
            Some(EmergencyShortcut::CtrlEsc)
        } else if m.alt && !m.ctrl && key == KEY_F4 {
            Some(EmergencyShortcut::AltF4)
        } else {
            None
        }
    }

    /// Route an input event through emergency shortcut bypass, capture reconciliation,
    /// hit-testing, and modal/session isolation.
    pub fn route(
        &mut self,
        registry: &mut WindowRegistry,
        event: InputEvent,
    ) -> InputRouteDecision {
        match event {
            InputEvent::Key { key, modifiers, pressed, timestamp_ms } => {
                self.active_modality = InputModality::Keyboard;
                self.last_input_ms = self.last_input_ms.max(timestamp_ms);
                registry.record_user_input(self.active_session, timestamp_ms);
                if pressed {
                    if let Some(shortcut) = Self::check_emergency(key, modifiers) {
                        let target = if shortcut == EmergencyShortcut::AltF4 {
                            registry.focused_window(self.active_session)
                        } else {
                            None
                        };
                        return InputRouteDecision::EmergencyBypass { shortcut, target };
                    }
                }
                self.route_to_focused(registry, InputModality::Keyboard)
            }
            InputEvent::ImeCommit { timestamp_ms, .. } => {
                self.active_modality = InputModality::Ime;
                self.last_input_ms = self.last_input_ms.max(timestamp_ms);
                registry.record_user_input(self.active_session, timestamp_ms);
                self.route_to_focused(registry, InputModality::Ime)
            }
            InputEvent::PointerMove { x, y, timestamp_ms } => {
                self.active_modality = InputModality::Pointer;
                self.last_input_ms = self.last_input_ms.max(timestamp_ms);
                self.route_spatial(registry, x, y, false, InputModality::Pointer)
            }
            InputEvent::PointerButton { x, y, pressed, timestamp_ms, .. } => {
                self.active_modality = InputModality::Pointer;
                self.last_input_ms = self.last_input_ms.max(timestamp_ms);
                registry.record_user_input(self.active_session, timestamp_ms);
                self.route_spatial(registry, x, y, pressed, InputModality::Pointer)
            }
            InputEvent::Pen { x, y, tip_down, timestamp_ms, .. } => {
                self.active_modality = InputModality::Pen;
                self.last_input_ms = self.last_input_ms.max(timestamp_ms);
                if tip_down {
                    registry.record_user_input(self.active_session, timestamp_ms);
                }
                self.route_spatial(registry, x, y, tip_down, InputModality::Pen)
            }
            InputEvent::Touch { contact_id, x, y, down, timestamp_ms } => {
                self.active_modality = InputModality::Touch;
                self.last_input_ms = self.last_input_ms.max(timestamp_ms);
                if down {
                    registry.record_user_input(self.active_session, timestamp_ms);
                }
                if let Some(cap) = self.touch_captures.get(&contact_id).copied() {
                    let live = registry
                        .get(cap)
                        .map_or(false, |w| w.owner_session == self.active_session && w.state.is_mapped());
                    if !live {
                        self.touch_captures.remove(&contact_id);
                        return InputRouteDecision::Dropped {
                            reason: InputDropReason::StaleCaptureReleased,
                        };
                    }
                    if let Some(modal) = registry.blocking_modal(cap) {
                        self.touch_captures.remove(&contact_id);
                        return InputRouteDecision::Dropped {
                            reason: InputDropReason::BlockedByModal(modal),
                        };
                    }
                    if !down {
                        self.touch_captures.remove(&contact_id);
                    }
                    return InputRouteDecision::DeliverTo {
                        target: cap,
                        modality: InputModality::Touch,
                    };
                }
                let decision = self.route_spatial(registry, x, y, down, InputModality::Touch);
                if down {
                    if let InputRouteDecision::DeliverTo { target, .. } = decision {
                        self.touch_captures.insert(contact_id, target);
                    }
                }
                decision
            }
        }
    }

    fn route_to_focused(
        &self,
        registry: &WindowRegistry,
        modality: InputModality,
    ) -> InputRouteDecision {
        let Some(focused) = registry.focused_window(self.active_session) else {
            return InputRouteDecision::Dropped {
                reason: InputDropReason::NoFocusedWindow,
            };
        };
        let Some(rec) = registry.get(focused) else {
            return InputRouteDecision::Dropped {
                reason: InputDropReason::NoFocusedWindow,
            };
        };
        if !rec.state.is_mapped() {
            return InputRouteDecision::Dropped {
                reason: InputDropReason::NoFocusedWindow,
            };
        }
        if let Some(modal) = registry.blocking_modal(focused) {
            return InputRouteDecision::Dropped {
                reason: InputDropReason::BlockedByModal(modal),
            };
        }
        InputRouteDecision::DeliverTo {
            target: focused,
            modality,
        }
    }

    fn route_spatial(
        &mut self,
        registry: &mut WindowRegistry,
        x: i32,
        y: i32,
        activate_on_hit: bool,
        modality: InputModality,
    ) -> InputRouteDecision {
        if let Some(cap) = self.pointer_capture {
            let live = registry
                .get(cap)
                .map_or(false, |w| w.owner_session == self.active_session && w.state.is_mapped());
            if !live {
                self.pointer_capture = None;
                return InputRouteDecision::Dropped {
                    reason: InputDropReason::StaleCaptureReleased,
                };
            }
            if let Some(modal) = registry.blocking_modal(cap) {
                self.pointer_capture = None;
                return InputRouteDecision::Dropped {
                    reason: InputDropReason::BlockedByModal(modal),
                };
            }
            return InputRouteDecision::DeliverTo {
                target: cap,
                modality,
            };
        }

        let Some(hit) = registry.hit_test(self.active_session, x, y) else {
            return InputRouteDecision::Dropped {
                reason: InputDropReason::NoTarget,
            };
        };
        if let Some(modal) = registry.blocking_modal(hit) {
            return InputRouteDecision::Dropped {
                reason: InputDropReason::BlockedByModal(modal),
            };
        }
        if activate_on_hit {
            let ts = self.last_input_ms;
            let _ = registry.request_focus(hit, ts, true);
        }
        InputRouteDecision::DeliverTo {
            target: hit,
            modality,
        }
    }
}

/// Unified cross-ABI window placement operation (`HKUX-04-21`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowPlacementOp {
    Move { x: i32, y: i32 },
    Resize { width: u32, height: u32 },
    MoveResize(LogicalRect),
    Snap(SnapZone),
}

/// Heterogeneous cross-ABI window group (Native + PE32/PE32+ + ELF64/ELF32).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrossAbiWindowGroup {
    pub group_id: u32,
    pub label: String,
    pub session: SessionId,
    pub members: Vec<WindowHandle>,
}

/// Accessibility bounds & state snapshot for a single window across any ABI (`HKUX-04-21`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct A11yWindowBounds {
    pub handle: WindowHandle,
    pub abi: WindowAbi,
    pub app_id: String,
    pub title: String,
    pub frame_rect: LogicalRect,
    pub client_rect: LogicalRect,
    pub focused: bool,
    pub mapped: bool,
    pub z_order: u64,
}

impl WindowRegistry {
    /// Unified cross-ABI move, resize, or snap operating identically on Native, Win32, and Linux windows.
    /// Rejects stale generations (`StaleHandle`), invalid/off-screen coordinates (`InvalidBounds`),
    /// and non-resizable windows (`NotResizable`).
    pub fn move_resize_snap_window(
        &mut self,
        handle: WindowHandle,
        op: WindowPlacementOp,
        work_area: LogicalRect,
    ) -> Result<LogicalRect, WmError> {
        if work_area.width == 0 || work_area.height == 0 {
            return Err(WmError::InvalidBounds);
        }
        if let WindowPlacementOp::Snap(zone) = op {
            return self.snap_window(handle, zone, work_area);
        }
        let rec = self.get_mut(handle).ok_or(WmError::StaleHandle)?;
        let (tx, ty, tw, th, is_resize) = match op {
            WindowPlacementOp::Move { x, y } => (x, y, rec.frame_rect.width, rec.frame_rect.height, false),
            WindowPlacementOp::Resize { width, height } => (rec.frame_rect.x, rec.frame_rect.y, width, height, true),
            WindowPlacementOp::MoveResize(r) => (r.x, r.y, r.width, r.height, true),
            WindowPlacementOp::Snap(_) => unreachable!(),
        };
        if is_resize && !rec.caps.resize {
            return Err(WmError::NotResizable);
        }
        if tw == 0 || th == 0 {
            return Err(WmError::InvalidBounds);
        }
        // Reject completely off-screen target rectangles
        let target = LogicalRect::new(tx, ty, tw, th);
        let wa_right = work_area.x.saturating_add(work_area.width as i32);
        let wa_bottom = work_area.y.saturating_add(work_area.height as i32);
        let t_right = target.x.saturating_add(target.width as i32);
        let t_bottom = target.y.saturating_add(target.height as i32);
        if t_right <= work_area.x || target.x >= wa_right || t_bottom <= work_area.y || target.y >= wa_bottom {
            return Err(WmError::InvalidBounds);
        }
        let min_w = rec.constraints.min_width.max(1);
        let max_w = if rec.constraints.max_width == 0 {
            work_area.width
        } else {
            rec.constraints.max_width.min(work_area.width)
        }
        .max(min_w);
        let min_h = rec.constraints.min_height.max(1);
        let max_h = if rec.constraints.max_height == 0 {
            work_area.height
        } else {
            rec.constraints.max_height.min(work_area.height)
        }
        .max(min_h);
        let cw = tw.clamp(min_w, max_w);
        let ch = th.clamp(min_h, max_h);
        let max_x = wa_right.saturating_sub(cw.min(48) as i32).max(work_area.x);
        let max_y = wa_bottom.saturating_sub(ch.min(48) as i32).max(work_area.y);
        let cx = tx.clamp(work_area.x, max_x);
        let cy = ty.clamp(work_area.y, max_y);
        let final_rect = LogicalRect::new(cx, cy, cw, ch);
        rec.frame_rect = final_rect;
        rec.client_rect = final_rect;
        Ok(final_rect)
    }

    /// Group heterogeneous cross-ABI windows belonging to `session`, rejecting stale or foreign-session handles.
    pub fn group_windows(
        &mut self,
        session: SessionId,
        label: &str,
        members: &[WindowHandle],
    ) -> Result<CrossAbiWindowGroup, WmError> {
        if members.is_empty() || label.trim().is_empty() {
            return Err(WmError::InvalidBounds);
        }
        let mut unique = Vec::with_capacity(members.len());
        for &h in members {
            let rec = self.get(h).ok_or(WmError::StaleHandle)?;
            if rec.owner_session != session {
                return Err(WmError::CrossSessionDenied);
            }
            if !unique.contains(&h) {
                unique.push(h);
            }
        }
        let group_id = (self.next_mru & 0xFFFF_FFFF).max(1) as u32;
        self.next_mru = self.next_mru.saturating_add(1);
        Ok(CrossAbiWindowGroup {
            group_id,
            label: String::from(label.trim()),
            session,
            members: unique,
        })
    }

    /// Snapshot live accessibility bounds and state for every window in `session` across all ABIs,
    /// ordered back-to-front by `z_order`.
    pub fn a11y_bounds_snapshot(&self, session: SessionId) -> Vec<A11yWindowBounds> {
        let focused = self.focused_window(session);
        let mut out: Vec<A11yWindowBounds> = self
            .windows
            .values()
            .filter(|w| w.owner_session == session)
            .map(|w| A11yWindowBounds {
                handle: w.handle,
                abi: w.abi,
                app_id: w.app_id.clone(),
                title: w.title.clone(),
                frame_rect: w.frame_rect,
                client_rect: w.client_rect,
                focused: focused == Some(w.handle),
                mapped: w.state.is_mapped(),
                z_order: w.z_order,
            })
            .collect();
        out.sort_by_key(|e| e.z_order);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn make_spec(
        session: u32,
        pid: u32,
        app_id: &str,
        abi: WindowAbi,
        title: &str,
        rect: LogicalRect,
    ) -> WindowCreateSpec {
        WindowCreateSpec {
            owner_session: SessionId(session),
            pid,
            tid: pid * 10 + 1,
            app_id: app_id.to_string(),
            abi,
            bridge_ref: BridgeRef(pid as u64 * 100),
            title: title.to_string(),
            icon_id: IconId(pid),
            client_rect: rect,
            frame_rect: rect,
            constraints: SizeConstraints::default(),
            display_id: DisplayId(1),
            workspace_id: WorkspaceId(0),
            state: WindowState::Visible,
            parent: None,
            owner: None,
            modal_scope: ModalScope::None,
            caps: WindowCaps::standard(),
            transient: false,
            splash: false,
            topmost: false,
        }
    }

    #[test]
    fn mixed_abi_lifecycle_and_taskbar_grouping() {
        let mut reg = WindowRegistry::new();
        let h_nat = reg
            .register_window(make_spec(
                1, 10, "org.hkos.Editor", WindowAbi::Native, "Notes - Native",
                LogicalRect::new(10, 10, 800, 600),
            ))
            .unwrap();
        let h_pe64 = reg
            .register_window(make_spec(
                1, 20, "org.hkos.editor", WindowAbi::Pe32Plus, "Notes - PE64",
                LogicalRect::new(50, 50, 800, 600),
            ))
            .unwrap();
        let h_wow64 = reg
            .register_window(make_spec(
                1, 30, "win.legacy.app", WindowAbi::Wow64, "Legacy Tool",
                LogicalRect::new(100, 100, 640, 480),
            ))
            .unwrap();
        let h_elf64 = reg
            .register_window(make_spec(
                1, 40, "org.debian.terminal", WindowAbi::Elf64, "Debian GTK Term",
                LogicalRect::new(120, 120, 720, 500),
            ))
            .unwrap();
        // Owned transient popup should NOT create a duplicate taskbar button.
        let mut popup = make_spec(
            1, 20, "org.hkos.editor", WindowAbi::Pe32Plus, "Find",
            LogicalRect::new(60, 60, 300, 120),
        );
        popup.owner = Some(h_pe64);
        popup.transient = true;
        let _h_popup = reg.register_window(popup).unwrap();

        reg.request_focus(h_elf64, 100, true).unwrap();
        let groups = reg.project_taskbar(SessionId(1), &["org.hkos.Editor", "pinned.empty"]);
        assert_eq!(groups.len(), 4);
        // Pinned org.hkos.editor coalesces Native + PE32+ into ONE group without duplicate!
        assert_eq!(groups[0].app_id, "org.hkos.editor");
        assert!(groups[0].pinned);
        assert_eq!(groups[0].windows.len(), 2);
        assert!(groups[0].abis.contains(&WindowAbi::Native));
        assert!(groups[0].abis.contains(&WindowAbi::Pe32Plus));
        // Pinned empty app kept with 0 windows.
        assert_eq!(groups[1].app_id, "pinned.empty");
        assert_eq!(groups[1].windows.len(), 0);
        // WOW64 and ELF64 groups present; ELF64 group is focused.
        assert!(groups.iter().any(|g| g.app_id == "win.legacy.app" && g.windows[0].handle == h_wow64));
        assert!(groups.iter().any(|g| g.app_id == "org.debian.terminal" && g.has_focused));
        assert!(reg.get(h_nat).is_some());
    }

    #[test]
    fn stale_handle_and_pid_reuse_rejected() {
        let mut reg = WindowRegistry::new();
        let old_h = reg
            .register_window(make_spec(
                1, 500, "app.one", WindowAbi::Pe32Plus, "Old Instance",
                LogicalRect::new(0, 0, 500, 400),
            ))
            .unwrap();
        let removed = reg.on_process_exit(SessionId(1), 500);
        assert_eq!(removed, vec![old_h]);
        assert_eq!(reg.verify_handle(old_h), Err(WmError::StaleHandle));

        // New process reuses exact same PID 500!
        let new_h = reg
            .register_window(make_spec(
                1, 500, "app.two", WindowAbi::Elf64, "Reused PID App",
                LogicalRect::new(0, 0, 500, 400),
            ))
            .unwrap();
        assert_ne!(old_h.id, new_h.id);
        assert!(new_h.generation > old_h.generation);
        // Stale handle with old generation OR forged generation on new ID is rejected.
        assert_eq!(reg.request_focus(old_h, 200, true), Err(WmError::StaleHandle));
        let forged = WindowHandle { id: new_h.id, generation: old_h.generation };
        assert_eq!(reg.verify_handle(forged), Err(WmError::StaleHandle));
        assert_eq!(
            reg.verify_handle_for_process(new_h, SessionId(1), 501),
            Err(WmError::PidMismatch)
        );
        assert_eq!(
            reg.verify_handle_for_process(new_h, SessionId(2), 500),
            Err(WmError::CrossSessionDenied)
        );
    }

    #[test]
    fn close_veto_handshake_and_orphan_cleanup() {
        let mut reg = WindowRegistry::new();
        let owner = reg
            .register_window(make_spec(
                1, 77, "app.doc", WindowAbi::Native, "Unsaved Doc",
                LogicalRect::new(10, 10, 600, 400),
            ))
            .unwrap();
        let mut child_spec = make_spec(
            1, 77, "app.doc", WindowAbi::Native, "Save Prompt",
            LogicalRect::new(100, 100, 320, 180),
        );
        child_spec.owner = Some(owner);
        let child = reg.register_window(child_spec).unwrap();

        let seq = reg.request_close(owner, 1000).unwrap();
        assert_eq!(reg.respond_close(owner, seq + 99, true, 0), Err(WmError::CloseSequenceMismatch));
        // App vetoes close (e.g., unsaved changes).
        assert_eq!(reg.respond_close(owner, seq, false, 42), Ok(false));
        assert_eq!(
            reg.get(owner).unwrap().close_state,
            CloseState::Vetoed { request_seq: seq, reason_code: 42 }
        );
        // Second close accepted -> cleans up owner AND orphaned child.
        let seq2 = reg.request_close(owner, 2000).unwrap();
        assert_eq!(reg.respond_close(owner, seq2, true, 0), Ok(true));
        assert!(reg.get(owner).is_none());
        assert!(reg.get(child).is_none());
    }

    #[test]
    fn snapping_clamping_presets_and_disable_toggle() {
        let mut reg = WindowRegistry::new();
        let mut spec = make_spec(
            1, 10, "app.code", WindowAbi::Native, "Code",
            LogicalRect::new(100, 100, 700, 500),
        );
        spec.constraints = SizeConstraints {
            min_width: 600,
            min_height: 400,
            max_width: 1200,
            max_height: 900,
        };
        let h = reg.register_window(spec).unwrap();
        let wa = LogicalRect::new(0, 0, 1000, 800);

        // TopRight quadrant raw is (500, 0, 500, 400); min_width=600 clamps width to 600
        // and shifts x left to 400 so it stays fully inside work_area!
        let r_tr = reg.snap_window(h, SnapZone::TopRight, wa).unwrap();
        assert_eq!(r_tr, LogicalRect::new(400, 0, 600, 400));

        // Maximize respects max_width=1200, max_height=900 on a 1920x1040 monitor.
        let wa_big = LogicalRect::new(0, 0, 1920, 1040);
        let r_max = reg.snap_window(h, SnapZone::Maximize, wa_big).unwrap();
        assert_eq!(r_max, LogicalRect::new(0, 0, 1200, 900));
        assert_eq!(reg.get(h).unwrap().state, WindowState::Maximized);

        // Unsnap restores original floating rect.
        let restored = reg.unsnap_window(h).unwrap();
        assert_eq!(restored, LogicalRect::new(100, 100, 700, 500));
        assert_eq!(reg.get(h).unwrap().state, WindowState::Visible);

        // Saved custom permille preset (70% width left pane).
        reg.save_snap_preset(SnapPreset {
            name: "wide-left".to_string(),
            zone: SnapZone::LeftHalf,
            display_id: None,
            custom_permille: Some((0, 0, 700, 1000)),
        })
        .unwrap();
        let r_preset = reg.apply_snap_preset(h, "wide-left", wa).unwrap();
        assert_eq!(r_preset, LogicalRect::new(0, 0, 700, 800));

        // Disable toggle rejects further snapping.
        reg.set_snapping_enabled(false);
        assert_eq!(
            reg.snap_window(h, SnapZone::LeftHalf, wa),
            Err(WmError::SnappingDisabled)
        );
    }

    #[test]
    fn multi_monitor_disconnect_relocate_and_reattach_restore() {
        let mut reg = WindowRegistry::new();
        let d_primary = DisplayWorkArea {
            id: DisplayId(1),
            bounds: LogicalRect::new(0, 0, 1920, 1080),
            work_area: LogicalRect::new(0, 0, 1920, 1032),
            scale_pct: 100,
            primary: true,
        };
        let d_ext = DisplayWorkArea {
            id: DisplayId(2),
            bounds: LogicalRect::new(1920, 0, 1280, 720),
            work_area: LogicalRect::new(1920, 0, 1280, 680),
            scale_pct: 125,
            primary: false,
        };
        let mut s = make_spec(
            1, 22, "app.win", WindowAbi::Pe32Plus, "On External",
            LogicalRect::new(2020, 80, 640, 480),
        );
        s.display_id = DisplayId(2);
        let h = reg.register_window(s).unwrap();

        // Disconnect Display 2 -> window relocates safely onto Display 1.
        let moved = reg.relocate_on_display_disconnect(
            DisplayId(2),
            d_ext.work_area,
            &[d_primary],
        );
        assert_eq!(moved, vec![h]);
        let rec = reg.get(h).unwrap();
        assert_eq!(rec.display_id, DisplayId(1));
        assert!(d_primary.work_area.contains(rec.frame_rect.x, rec.frame_rect.y));

        // Reattach Display 2 -> window restores to preferred Display 2 at original relative coords.
        let restored = reg.restore_on_display_reattach(&d_ext);
        assert_eq!(restored, vec![h]);
        let rec2 = reg.get(h).unwrap();
        assert_eq!(rec2.display_id, DisplayId(2));
        assert_eq!(rec2.frame_rect, LogicalRect::new(2020, 80, 640, 480));
    }

    #[test]
    fn switcher_mru_search_grouping_and_modal_block_guard() {
        let mut reg = WindowRegistry::new();
        let w1 = reg
            .register_window(make_spec(
                1, 10, "app.docs", WindowAbi::Native, "Quarterly Report",
                LogicalRect::new(0, 0, 600, 400),
            ))
            .unwrap();
        let w2 = reg
            .register_window(make_spec(
                1, 20, "app.browser", WindowAbi::Elf64, "HashKinetic Docs",
                LogicalRect::new(20, 20, 600, 400),
            ))
            .unwrap();
        let mut hidden_spec = make_spec(
            1, 30, "app.bg", WindowAbi::Wow64, "Hidden Report",
            LogicalRect::new(0, 0, 400, 300),
        );
        hidden_spec.state = WindowState::Hidden;
        let w_hidden = reg.register_window(hidden_spec).unwrap();

        let mut modal_spec = make_spec(
            1, 10, "app.docs", WindowAbi::Native, "Print Dialog",
            LogicalRect::new(50, 50, 320, 200),
        );
        modal_spec.owner = Some(w1);
        modal_spec.modal_scope = ModalScope::OwnerChain;
        let w_modal = reg.register_window(modal_spec).unwrap();

        reg.request_focus(w2, 10, true).unwrap();
        reg.request_focus(w_modal, 20, true).unwrap();

        let sw_all = SwitcherModel::build(&reg, SessionId(1), None, "");
        assert_eq!(sw_all.entries[0].handle, w_modal);
        assert_eq!(sw_all.entries[1].handle, w2);
        assert!(sw_all.entries.iter().all(|e| e.handle != w_hidden));

        // Substring search matches "report" case-insensitively and still excludes hidden window.
        let sw_q = SwitcherModel::build(&reg, SessionId(1), None, "REPORT");
        assert_eq!(sw_q.entries.len(), 1);
        assert_eq!(sw_q.entries[0].handle, w1);
        assert_eq!(sw_q.entries[0].blocked_by_modal, Some(w_modal));

        // Never activates hidden or blocked window behind modal!
        assert_eq!(
            SwitcherModel::activate(&mut reg, w_hidden, 30, false),
            Err(WmError::NotActivatable)
        );
        assert_eq!(
            SwitcherModel::activate(&mut reg, w1, 30, false),
            Err(WmError::BlockedByModal { modal: w_modal })
        );
        // With redirect_to_modal=true, surfaces the modal rather than the blocked owner.
        assert_eq!(SwitcherModel::activate(&mut reg, w1, 35, true), Ok(w_modal));
        assert_eq!(reg.focused_window(SessionId(1)), Some(w_modal));
    }

    #[test]
    fn input_router_modal_isolation_capture_release_anti_steal_and_emergency_keys() {
        let mut reg = WindowRegistry::new();
        let mut router = InputRouter::new(SessionId(1));

        let app_a = reg
            .register_window(make_spec(
                1, 100, "app.a", WindowAbi::Pe32Plus, "App A",
                LogicalRect::new(0, 0, 400, 400),
            ))
            .unwrap();
        let mut modal_a_spec = make_spec(
            1, 100, "app.a", WindowAbi::Pe32Plus, "App A Modal",
            LogicalRect::new(100, 100, 200, 150),
        );
        modal_a_spec.owner = Some(app_a);
        modal_a_spec.modal_scope = ModalScope::OwnerChain;
        let modal_a = reg.register_window(modal_a_spec).unwrap();

        let app_b = reg
            .register_window(make_spec(
                1, 200, "app.b", WindowAbi::Elf64, "Unrelated App B",
                LogicalRect::new(500, 0, 400, 400),
            ))
            .unwrap();

        // Clicking blocked App A owner drops delivery to App A (BlockedByModal).
        let d1 = router.route(
            &mut reg,
            InputEvent::PointerButton { x: 20, y: 20, button: 1, pressed: true, timestamp_ms: 100 },
        );
        assert_eq!(d1, InputRouteDecision::Dropped { reason: InputDropReason::BlockedByModal(modal_a) });

        // Clicking UNRELATED App B succeeds immediately (modal never blocks unrelated apps!).
        let d2 = router.route(
            &mut reg,
            InputEvent::PointerButton { x: 550, y: 50, button: 1, pressed: true, timestamp_ms: 150 },
        );
        assert_eq!(d2, InputRouteDecision::DeliverTo { target: app_b, modality: InputModality::Pointer });
        assert_eq!(reg.focused_window(SessionId(1)), Some(app_b));

        // Anti-focus-stealing: stale background focus request from modal_a (ts=120 < last_input=150) is denied!
        assert_eq!(reg.request_focus(modal_a, 120, false), Err(WmError::FocusStealingDenied));
        assert!(reg.get(modal_a).unwrap().needs_attention);
        assert_eq!(reg.focused_window(SessionId(1)), Some(app_b));

        // IME & Keyboard go strictly to focused App B.
        let d_ime = router.route(
            &mut reg,
            InputEvent::ImeCommit { byte_len: 4, preedit: false, timestamp_ms: 160 },
        );
        assert_eq!(d_ime, InputRouteDecision::DeliverTo { target: app_b, modality: InputModality::Ime });

        // Pointer capture on App B -> Emergency shortcuts STILL bypass capture!
        router.set_pointer_capture(&reg, app_b).unwrap();
        let d_alt_tab = router.route(
            &mut reg,
            InputEvent::Key {
                key: KEY_TAB,
                modifiers: Modifiers { alt: true, ..Default::default() },
                pressed: true,
                timestamp_ms: 170,
            },
        );
        assert_eq!(
            d_alt_tab,
            InputRouteDecision::EmergencyBypass { shortcut: EmergencyShortcut::AltTab, target: None }
        );
        let d_ctrl_esc = router.route(
            &mut reg,
            InputEvent::Key {
                key: KEY_ESC,
                modifiers: Modifiers { ctrl: true, ..Default::default() },
                pressed: true,
                timestamp_ms: 175,
            },
        );
        assert_eq!(
            d_ctrl_esc,
            InputRouteDecision::EmergencyBypass { shortcut: EmergencyShortcut::CtrlEsc, target: None }
        );
        let d_alt_f4 = router.route(
            &mut reg,
            InputEvent::Key {
                key: KEY_F4,
                modifiers: Modifiers { alt: true, ..Default::default() },
                pressed: true,
                timestamp_ms: 180,
            },
        );
        assert_eq!(
            d_alt_f4,
            InputRouteDecision::EmergencyBypass {
                shortcut: EmergencyShortcut::AltF4,
                target: Some(app_b),
            }
        );

        // App B crashes while holding pointer capture -> capture releases cleanly, never traps desktop!
        reg.on_process_exit(SessionId(1), 200);
        let d_after_crash = router.route(
            &mut reg,
            InputEvent::PointerMove { x: 150, y: 150, timestamp_ms: 200 },
        );
        assert_eq!(
            d_after_crash,
            InputRouteDecision::Dropped { reason: InputDropReason::StaleCaptureReleased }
        );
        assert_eq!(router.pointer_capture(), None);

        // Subsequent pen/touch event delivers cleanly to modal_a.
        let d_pen = router.route(
            &mut reg,
            InputEvent::Pen { x: 150, y: 150, pressure: 512, tip_down: true, timestamp_ms: 210 },
        );
        assert_eq!(d_pen, InputRouteDecision::DeliverTo { target: modal_a, modality: InputModality::Pen });
    }

    #[test]
    fn hkux_04_21_unified_cross_abi_move_resize_snap_group_and_a11y_bounds() {
        let mut reg = WindowRegistry::new();
        let wa = LogicalRect::new(0, 0, 1280, 728);
        let abis = [
            (WindowAbi::Native, "hkos.terminal", "Terminal", 10),
            (WindowAbi::Pe32, "win.gui32", "PE32 Probe", 20),
            (WindowAbi::Pe32Plus, "win.wpf", "WPF App", 30),
            (WindowAbi::Elf64, "linux.wayland", "Wayland Client", 40),
            (WindowAbi::Elf32, "linux.i386", "ELF32 Tool", 50),
        ];
        let mut handles = Vec::new();
        for (abi, app_id, title, pid) in abis {
            let spec = make_spec(1, pid, app_id, abi, title, LogicalRect::new(20, 20, 400, 300));
            handles.push(reg.register_window(spec).unwrap());
        }

        // Unified Move, Resize, MoveResize, and Snap across all 5 ABIs
        let r0 = reg.move_resize_snap_window(handles[0], WindowPlacementOp::Move { x: 40, y: 50 }, wa).unwrap();
        assert_eq!((r0.x, r0.y), (40, 50));
        let r1 = reg.move_resize_snap_window(handles[1], WindowPlacementOp::Resize { width: 500, height: 300 }, wa).unwrap();
        assert_eq!((r1.width, r1.height), (500, 300));
        let r2 = reg.move_resize_snap_window(handles[2], WindowPlacementOp::Snap(SnapZone::LeftHalf), wa).unwrap();
        assert_eq!(r2, LogicalRect::new(0, 0, 640, 728));
        let r3 = reg.move_resize_snap_window(handles[3], WindowPlacementOp::Snap(SnapZone::RightHalf), wa).unwrap();
        assert_eq!(r3, LogicalRect::new(640, 0, 640, 728));
        let r4 = reg.move_resize_snap_window(handles[4], WindowPlacementOp::MoveResize(LogicalRect::new(100, 120, 420, 280)), wa).unwrap();
        assert_eq!(r4, LogicalRect::new(100, 120, 420, 280));

        // Reject completely off-screen coordinates
        assert_eq!(
            reg.move_resize_snap_window(handles[0], WindowPlacementOp::Move { x: 5000, y: 5000 }, wa),
            Err(WmError::InvalidBounds)
        );

        // Focus PE32 window and group all 5 ABIs together
        reg.request_focus(handles[1], 100, true).unwrap();
        let grp = reg.group_windows(SessionId(1), "Mixed ABI Workspace", &handles).unwrap();
        assert_eq!(grp.members.len(), 5);
        assert_eq!(grp.label, "Mixed ABI Workspace");

        // Cross-session grouping rejected
        assert_eq!(reg.group_windows(SessionId(2), "Wrong", &handles), Err(WmError::CrossSessionDenied));

        // Accessibility bounds snapshot covers all 5 ABIs with exact focus & z-order
        let snap = reg.a11y_bounds_snapshot(SessionId(1));
        assert_eq!(snap.len(), 5);
        assert!(snap.iter().any(|s| s.abi == WindowAbi::Pe32 && s.focused && s.frame_rect.width == 500));
        assert!(snap.iter().any(|s| s.abi == WindowAbi::Elf64 && s.frame_rect == LogicalRect::new(640, 0, 640, 728)));
        assert!(snap.windows(2).all(|w| w[0].z_order <= w[1].z_order));

        // Stale generation handle rejected after destroy
        let stale = handles[4];
        reg.destroy_window(stale).unwrap();
        assert_eq!(
            reg.move_resize_snap_window(stale, WindowPlacementOp::Move { x: 10, y: 10 }, wa),
            Err(WmError::StaleHandle)
        );
        assert_eq!(reg.group_windows(SessionId(1), "Stale", &[stale]), Err(WmError::StaleHandle));
    }
}
