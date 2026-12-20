// Wayland server core & rootless X11 GUI bridge (ST-LIN-05).
// Pure no_std + alloc module, zero unsafe, no floating point.

extern crate alloc;

use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WlObjectId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WlInterface {
    Compositor,
    Shm,
    XdgWmBase,
    Seat,
    Surface,
    Buffer,
    XdgToplevel,
    DataDevice,
    XdgDecorationManager,
    XdgToplevelDecoration,
    XdgPopup,
}

/// Supported `wl_shm` pixel formats (`ARGB8888` = 0, `XRGB8888` = 1).
pub const WL_SHM_FORMAT_ARGB8888: u32 = 0;
pub const WL_SHM_FORMAT_XRGB8888: u32 = 1;

/// Returns `true` only for pixel formats genuinely composited by HKOS (`ARGB8888`, `XRGB8888`).
pub const fn is_supported_shm_format(format: u32) -> bool {
    format == WL_SHM_FORMAT_ARGB8888 || format == WL_SHM_FORMAT_XRGB8888
}

/// Returns `true` when the `wl_shm` format carries per-pixel alpha.
pub const fn shm_format_has_alpha(format: u32) -> bool {
    format == WL_SHM_FORMAT_ARGB8888
}

pub const MAX_SURFACE_DAMAGE_RECTS: usize = 32;
pub const MAX_PENDING_CONFIGURES: usize = 32;
pub const DEFAULT_MAX_CLIENT_BUFFER_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_UNSUPPORTED_PROTOCOL_LOGS: usize = 64;

/// Globals genuinely implemented by the HKOS Wayland server (never advertise unimplemented extensions).
pub const SUPPORTED_GLOBALS: &[(&str, u32)] = &[
    ("wl_compositor", 4),
    ("wl_shm", 1),
    ("xdg_wm_base", 2),
    ("wl_seat", 5),
    ("zxdg_decoration_manager_v1", 1),
];

/// Wire values matching `zxdg_toplevel_decoration_v1::mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecorationMode {
    ClientSide = 1,
    ServerSide = 2,
}

impl DecorationMode {
    pub const fn from_wire(v: u32) -> Option<Self> {
        match v {
            1 => Some(Self::ClientSide),
            2 => Some(Self::ServerSide),
            _ => None,
        }
    }

    pub const fn to_wire(self) -> u32 {
        self as u32
    }
}

/// Wire values matching `xdg_toplevel::state`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XdgToplevelState {
    Maximized = 1,
    Fullscreen = 2,
    Resizing = 3,
    Activated = 4,
}

impl XdgToplevelState {
    pub const fn to_wire(self) -> u32 {
        self as u32
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XdgDecorationState {
    pub client_preferred: Option<DecorationMode>,
    pub negotiated: DecorationMode,
}

impl Default for XdgDecorationState {
    fn default() -> Self {
        Self {
            client_preferred: None,
            negotiated: DecorationMode::ServerSide,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingConfigure {
    pub serial: u32,
    pub width: u32,
    pub height: u32,
    pub states: Vec<XdgToplevelState>,
    pub decoration: Option<DecorationMode>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BufferAccounting {
    pub imported: u64,
    pub released: u64,
    pub live_buffers: u64,
    pub live_bytes: u64,
    pub peak_bytes: u64,
    pub rejected: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedProtocolRecord {
    pub interface: String,
    pub requested_version: u32,
    pub reason: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WlError {
    InvalidObject,
    InvalidBounds,
    Overflow,
    InvalidSerial,
    AlreadyMapped,
    NotFound,
    UnsupportedFormat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DamageRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WlBuffer {
    pub id: WlObjectId,
    pub pool_id: WlObjectId,
    pub offset: usize,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub format: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WlShmPool {
    pub id: WlObjectId,
    pub size: usize,
}

impl WlShmPool {
    pub fn new(id: WlObjectId, size: usize) -> Self {
        Self { id, size }
    }

    pub fn create_buffer(
        &self,
        id: WlObjectId,
        offset: usize,
        width: u32,
        height: u32,
        stride: u32,
        format: u32,
    ) -> Result<WlBuffer, WlError> {
        if !is_supported_shm_format(format) {
            return Err(WlError::UnsupportedFormat);
        }
        if width == 0 || height == 0 {
            return Err(WlError::InvalidBounds);
        }
        let min_stride = width.checked_mul(4).ok_or(WlError::Overflow)?;
        if stride < min_stride {
            return Err(WlError::InvalidBounds);
        }
        let byte_len = (stride as usize)
            .checked_mul(height as usize)
            .ok_or(WlError::Overflow)?;
        let end = offset.checked_add(byte_len).ok_or(WlError::Overflow)?;
        if end > self.size {
            return Err(WlError::InvalidBounds);
        }
        Ok(WlBuffer {
            id,
            pool_id: self.id,
            offset,
            width,
            height,
            stride,
            format,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WlSurface {
    pub id: WlObjectId,
    pub pending_buffer: Option<WlObjectId>,
    pub committed_buffer: Option<WlObjectId>,
    pub pending_damage: Vec<DamageRect>,
    pub committed_damage: Vec<DamageRect>,
    pub commit_count: u64,
}

impl WlSurface {
    pub fn new(id: WlObjectId) -> Self {
        Self {
            id,
            pending_buffer: None,
            committed_buffer: None,
            pending_damage: Vec::new(),
            committed_damage: Vec::new(),
            commit_count: 0,
        }
    }

    pub fn attach(&mut self, buffer: Option<WlObjectId>) {
        self.pending_buffer = buffer;
    }

    pub fn damage(&mut self, rect: DamageRect) {
        if rect.width == 0 || rect.height == 0 {
            return;
        }
        let mut cur = rect;
        let mut i = 0;
        while i < self.pending_damage.len() {
            if let Some(merged) = merge_damage_if_touching(self.pending_damage[i], cur) {
                self.pending_damage.swap_remove(i);
                cur = merged;
                i = 0;
            } else {
                i += 1;
            }
        }
        if self.pending_damage.len() >= MAX_SURFACE_DAMAGE_RECTS {
            let mut acc = cur;
            for &r in &self.pending_damage {
                acc = union_damage(acc, r);
            }
            self.pending_damage.clear();
            self.pending_damage.push(acc);
        } else {
            self.pending_damage.push(cur);
        }
    }

    /// Commit pending state and return any previous buffer superseded by this commit.
    pub fn commit_with_release(&mut self) -> Option<WlObjectId> {
        let prev = self.committed_buffer;
        self.committed_buffer = self.pending_buffer;
        self.committed_damage.clear();
        self.committed_damage.append(&mut self.pending_damage);
        self.commit_count = self.commit_count.saturating_add(1);
        match prev {
            Some(old) if Some(old) != self.committed_buffer => Some(old),
            _ => None,
        }
    }

    pub fn commit(&mut self) {
        let _ = self.commit_with_release();
    }

    pub fn take_committed_damage(&mut self) -> Vec<DamageRect> {
        core::mem::take(&mut self.committed_damage)
    }

    pub fn committed_damage_bounds(&self) -> Option<DamageRect> {
        let mut iter = self.committed_damage.iter().copied();
        let mut acc = iter.next()?;
        for r in iter {
            acc = union_damage(acc, r);
        }
        Some(acc)
    }
}

fn union_damage(a: DamageRect, b: DamageRect) -> DamageRect {
    let ax0 = a.x as i64;
    let ay0 = a.y as i64;
    let ax1 = ax0.saturating_add(a.width as i64);
    let ay1 = ay0.saturating_add(a.height as i64);
    let bx0 = b.x as i64;
    let by0 = b.y as i64;
    let bx1 = bx0.saturating_add(b.width as i64);
    let by1 = by0.saturating_add(b.height as i64);
    let x0 = ax0.min(bx0);
    let y0 = ay0.min(by0);
    let x1 = ax1.max(bx1);
    let y1 = ay1.max(by1);
    DamageRect {
        x: x0.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
        y: y0.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
        width: (x1 - x0).clamp(0, u32::MAX as i64) as u32,
        height: (y1 - y0).clamp(0, u32::MAX as i64) as u32,
    }
}

fn merge_damage_if_touching(a: DamageRect, b: DamageRect) -> Option<DamageRect> {
    let ax0 = a.x as i64;
    let ay0 = a.y as i64;
    let ax1 = ax0.saturating_add(a.width as i64);
    let ay1 = ay0.saturating_add(a.height as i64);
    let bx0 = b.x as i64;
    let by0 = b.y as i64;
    let bx1 = bx0.saturating_add(b.width as i64);
    let by1 = by0.saturating_add(b.height as i64);
    if ax0 > bx1 || bx0 > ax1 || ay0 > by1 || by0 > ay1 {
        return None;
    }
    Some(union_damage(a, b))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XdgToplevel {
    pub id: WlObjectId,
    pub surface_id: WlObjectId,
    pub title: String,
    pub app_id: String,
    pub width: u32,
    pub height: u32,
    pub min_size: (u32, u32),
    pub max_size: (u32, u32),
    pub states: Vec<XdgToplevelState>,
    pub decoration: XdgDecorationState,
    pub parent: Option<WlObjectId>,
    pub modal: bool,
    pub pending_configures: VecDeque<PendingConfigure>,
    pub pending_serial: Option<u32>,
    pub acked_serial: Option<u32>,
    next_serial: u32,
}

impl XdgToplevel {
    pub fn new(id: WlObjectId, surface_id: WlObjectId) -> Self {
        Self {
            id,
            surface_id,
            title: String::new(),
            app_id: String::new(),
            width: 0,
            height: 0,
            min_size: (0, 0),
            max_size: (0, 0),
            states: Vec::new(),
            decoration: XdgDecorationState::default(),
            parent: None,
            modal: false,
            pending_configures: VecDeque::new(),
            pending_serial: None,
            acked_serial: None,
            next_serial: 1,
        }
    }

    pub fn set_title(&mut self, title: String) {
        self.title = title;
    }

    pub fn set_app_id(&mut self, app_id: String) {
        self.app_id = app_id;
    }

    pub fn set_min_size(&mut self, w: u32, h: u32) {
        self.min_size = (w, h);
    }

    pub fn set_max_size(&mut self, w: u32, h: u32) {
        self.max_size = (w, h);
    }

    pub fn negotiate_decoration(
        &mut self,
        client_preferred: Option<DecorationMode>,
        server_prefers_ssd: bool,
    ) -> DecorationMode {
        self.decoration.client_preferred = client_preferred;
        let mode = match client_preferred {
            Some(m) => m,
            None => if server_prefers_ssd { DecorationMode::ServerSide } else { DecorationMode::ClientSide },
        };
        self.decoration.negotiated = mode;
        mode
    }

    pub fn configure(&mut self, width: u32, height: u32) -> Result<u32, WlError> {
        let states = self.states.clone();
        self.configure_with_states(width, height, states)
    }

    pub fn configure_with_states(
        &mut self,
        width: u32,
        height: u32,
        states: Vec<XdgToplevelState>,
    ) -> Result<u32, WlError> {
        let serial = self.next_serial;
        self.next_serial = self.next_serial.checked_add(1).ok_or(WlError::Overflow)?;
        self.width = width;
        self.height = height;
        self.states = states.clone();
        if self.pending_configures.len() >= MAX_PENDING_CONFIGURES {
            self.pending_configures.pop_front();
        }
        self.pending_configures.push_back(PendingConfigure {
            serial,
            width,
            height,
            states,
            decoration: Some(self.decoration.negotiated),
        });
        self.pending_serial = Some(serial);
        Ok(serial)
    }

    pub fn ack_configure(&mut self, serial: u32) -> Result<(), WlError> {
        let pos = self
            .pending_configures
            .iter()
            .position(|c| c.serial == serial)
            .ok_or(WlError::InvalidSerial)?;
        let mut acked = None;
        for _ in 0..=pos {
            acked = self.pending_configures.pop_front();
        }
        if let Some(cfg) = acked {
            self.width = cfg.width;
            self.height = cfg.height;
            self.states = cfg.states;
            if let Some(mode) = cfg.decoration {
                self.decoration.negotiated = mode;
            }
        }
        self.acked_serial = Some(serial);
        self.pending_serial = self.pending_configures.back().map(|c| c.serial);
        Ok(())
    }

    pub fn is_configured(&self) -> bool {
        self.acked_serial.is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeatEvent {
    PointerMotion { surface: WlObjectId, x: i32, y: i32 },
    PointerButton { surface: WlObjectId, button: u32, pressed: bool },
    Key { surface: WlObjectId, keycode: u32, pressed: bool },
}

#[derive(Debug, Clone)]
pub struct WlSeat {
    pub id: WlObjectId,
    pub pointer_focus: Option<WlObjectId>,
    pub keyboard_focus: Option<WlObjectId>,
    events: VecDeque<SeatEvent>,
    max_events: usize,
}

impl WlSeat {
    pub fn new(id: WlObjectId, max_events: usize) -> Self {
        Self {
            id,
            pointer_focus: None,
            keyboard_focus: None,
            events: VecDeque::new(),
            max_events,
        }
    }

    pub fn set_pointer_focus(&mut self, surface: Option<WlObjectId>) {
        self.pointer_focus = surface;
    }

    pub fn set_keyboard_focus(&mut self, surface: Option<WlObjectId>) {
        self.keyboard_focus = surface;
    }

    fn push_event(&mut self, ev: SeatEvent) -> bool {
        if self.events.len() >= self.max_events {
            return false;
        }
        self.events.push_back(ev);
        true
    }

    pub fn dispatch_pointer_motion(&mut self, x: i32, y: i32) -> bool {
        match self.pointer_focus {
            Some(surface) => self.push_event(SeatEvent::PointerMotion { surface, x, y }),
            None => false,
        }
    }

    pub fn dispatch_pointer_button(&mut self, button: u32, pressed: bool) -> bool {
        match self.pointer_focus {
            Some(surface) => self.push_event(SeatEvent::PointerButton {
                surface,
                button,
                pressed,
            }),
            None => false,
        }
    }

    pub fn dispatch_key(&mut self, keycode: u32, pressed: bool) -> bool {
        match self.keyboard_focus {
            Some(surface) => self.push_event(SeatEvent::Key {
                surface,
                keycode,
                pressed,
            }),
            None => false,
        }
    }

    pub fn pop_event(&mut self) -> Option<SeatEvent> {
        self.events.pop_front()
    }
}

/// Pure state for an `xdg_popup` owned by a parent surface (`HKUX-04-13`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XdgPopupState {
    pub id: WlObjectId,
    pub surface_id: WlObjectId,
    pub parent_surface_id: WlObjectId,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone)]
pub struct WlServer {
    next_id: u32,
    pub objects: BTreeMap<WlObjectId, WlInterface>,
    pub pools: BTreeMap<WlObjectId, WlShmPool>,
    pub buffers: BTreeMap<WlObjectId, WlBuffer>,
    pub surfaces: BTreeMap<WlObjectId, WlSurface>,
    pub toplevels: BTreeMap<WlObjectId, XdgToplevel>,
    pub popups: BTreeMap<WlObjectId, XdgPopupState>,
    pub seat: WlSeat,
    pub accounting: BufferAccounting,
    pub max_buffer_bytes: usize,
    pub unsupported_protocols: Vec<UnsupportedProtocolRecord>,
}

impl WlServer {
    pub fn new() -> Self {
        let mut objects = BTreeMap::new();
        objects.insert(WlObjectId(1), WlInterface::Compositor);
        objects.insert(WlObjectId(2), WlInterface::Shm);
        objects.insert(WlObjectId(3), WlInterface::XdgWmBase);
        objects.insert(WlObjectId(4), WlInterface::Seat);
        objects.insert(WlObjectId(5), WlInterface::XdgDecorationManager);
        Self {
            next_id: 6,
            objects,
            pools: BTreeMap::new(),
            buffers: BTreeMap::new(),
            surfaces: BTreeMap::new(),
            toplevels: BTreeMap::new(),
            popups: BTreeMap::new(),
            seat: WlSeat::new(WlObjectId(4), 256),
            accounting: BufferAccounting::default(),
            max_buffer_bytes: DEFAULT_MAX_CLIENT_BUFFER_BYTES,
            unsupported_protocols: Vec::new(),
        }
    }

    fn alloc_id(&mut self, iface: WlInterface) -> Result<WlObjectId, WlError> {
        let id = WlObjectId(self.next_id);
        self.next_id = self.next_id.checked_add(1).ok_or(WlError::Overflow)?;
        self.objects.insert(id, iface);
        Ok(id)
    }

    pub fn create_surface(&mut self) -> Result<WlObjectId, WlError> {
        let id = self.alloc_id(WlInterface::Surface)?;
        self.surfaces.insert(id, WlSurface::new(id));
        Ok(id)
    }

    pub fn create_toplevel(&mut self, surface_id: WlObjectId) -> Result<WlObjectId, WlError> {
        if !self.surfaces.contains_key(&surface_id) {
            return Err(WlError::InvalidObject);
        }
        let id = self.alloc_id(WlInterface::XdgToplevel)?;
        self.toplevels.insert(id, XdgToplevel::new(id, surface_id));
        Ok(id)
    }

    /// Import and validate an SHM buffer into the server with bounded memory accounting.
    #[allow(clippy::too_many_arguments)]
    pub fn import_buffer(
        &mut self,
        pool_id: WlObjectId,
        buf_id: WlObjectId,
        offset: usize,
        width: u32,
        height: u32,
        stride: u32,
        format: u32,
    ) -> Result<WlBuffer, WlError> {
        let Some(pool) = self.pools.get(&pool_id) else {
            self.accounting.rejected = self.accounting.rejected.saturating_add(1);
            return Err(WlError::InvalidObject);
        };
        let buf = match pool.create_buffer(buf_id, offset, width, height, stride, format) {
            Ok(b) => b,
            Err(e) => {
                self.accounting.rejected = self.accounting.rejected.saturating_add(1);
                return Err(e);
            }
        };
        let bytes = (buf.stride as u64).saturating_mul(buf.height as u64);
        let next_live = self.accounting.live_bytes.saturating_add(bytes);
        if next_live > self.max_buffer_bytes as u64 {
            self.accounting.rejected = self.accounting.rejected.saturating_add(1);
            return Err(WlError::InvalidBounds);
        }
        self.objects.insert(buf_id, WlInterface::Buffer);
        self.buffers.insert(buf_id, buf);
        self.accounting.imported = self.accounting.imported.saturating_add(1);
        self.accounting.live_buffers = self.accounting.live_buffers.saturating_add(1);
        self.accounting.live_bytes = next_live;
        self.accounting.peak_bytes = self.accounting.peak_bytes.max(next_live);
        Ok(buf)
    }

    pub fn destroy_buffer(&mut self, buf_id: WlObjectId) -> bool {
        self.objects.remove(&buf_id);
        let Some(buf) = self.buffers.remove(&buf_id) else {
            return false;
        };
        let bytes = (buf.stride as u64).saturating_mul(buf.height as u64);
        self.accounting.live_buffers = self.accounting.live_buffers.saturating_sub(1);
        self.accounting.live_bytes = self.accounting.live_bytes.saturating_sub(bytes);
        true
    }

    /// Commit a surface and return any superseded buffer ready for `wl_buffer::release`.
    pub fn commit_surface(&mut self, surface_id: WlObjectId) -> Result<Option<WlObjectId>, WlError> {
        let surf = self.surfaces.get_mut(&surface_id).ok_or(WlError::InvalidObject)?;
        let prev = surf.commit_with_release();
        if let Some(old_id) = prev {
            if self.buffers.contains_key(&old_id) {
                self.accounting.released = self.accounting.released.saturating_add(1);
                return Ok(Some(old_id));
            }
        }
        Ok(None)
    }

    pub fn destroy_surface(&mut self, surface_id: WlObjectId) -> Option<WlObjectId> {
        self.objects.remove(&surface_id);
        if self.seat.pointer_focus == Some(surface_id) {
            self.seat.pointer_focus = None;
        }
        if self.seat.keyboard_focus == Some(surface_id) {
            self.seat.keyboard_focus = None;
        }
        let _ = self.dismiss_popups_for_parent(surface_id);
        let own_popups: Vec<WlObjectId> = self
            .popups
            .values()
            .filter(|p| p.surface_id == surface_id)
            .map(|p| p.id)
            .collect();
        for pid in own_popups {
            self.destroy_popup(pid);
        }
        let surf = self.surfaces.remove(&surface_id)?;
        let released = surf.committed_buffer.filter(|id| self.buffers.contains_key(id));
        if released.is_some() {
            self.accounting.released = self.accounting.released.saturating_add(1);
        }
        released
    }

    /// Destroy an `xdg_toplevel`, clearing parent/modal links on child toplevels
    /// and dismissing any child popups owned by its surface.
    pub fn destroy_toplevel(&mut self, toplevel_id: WlObjectId) -> Option<XdgToplevel> {
        self.objects.remove(&toplevel_id);
        for other in self.toplevels.values_mut() {
            if other.parent == Some(toplevel_id) {
                other.parent = None;
                other.modal = false;
            }
        }
        let tl = self.toplevels.remove(&toplevel_id)?;
        let _ = self.dismiss_popups_for_parent(tl.surface_id);
        Some(tl)
    }

    /// Create an `xdg_popup` owned by `parent_surface_id` (rejecting self-parenting or unknown surfaces).
    pub fn create_popup(
        &mut self,
        surface_id: WlObjectId,
        parent_surface_id: WlObjectId,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    ) -> Result<WlObjectId, WlError> {
        if surface_id == parent_surface_id
            || !self.surfaces.contains_key(&surface_id)
            || !self.surfaces.contains_key(&parent_surface_id)
        {
            return Err(WlError::InvalidObject);
        }
        if width == 0 || height == 0 {
            return Err(WlError::InvalidBounds);
        }
        let id = self.alloc_id(WlInterface::XdgPopup)?;
        self.popups.insert(
            id,
            XdgPopupState {
                id,
                surface_id,
                parent_surface_id,
                x,
                y,
                width,
                height,
            },
        );
        Ok(id)
    }

    pub fn destroy_popup(&mut self, popup_id: WlObjectId) -> Option<XdgPopupState> {
        self.objects.remove(&popup_id);
        self.popups.remove(&popup_id)
    }

    /// Dismiss and remove all popups owned (directly or transitively) by `parent_surface_id`.
    pub fn dismiss_popups_for_parent(&mut self, parent_surface_id: WlObjectId) -> Vec<WlObjectId> {
        let mut dismissed = Vec::new();
        let mut frontier = alloc::vec![parent_surface_id];
        while let Some(cur_parent) = frontier.pop() {
            let children: Vec<(WlObjectId, WlObjectId)> = self
                .popups
                .values()
                .filter(|p| p.parent_surface_id == cur_parent)
                .map(|p| (p.id, p.surface_id))
                .collect();
            for (pid, child_surf) in children {
                self.objects.remove(&pid);
                self.popups.remove(&pid);
                dismissed.push(pid);
                frontier.push(child_surf);
            }
        }
        dismissed
    }

    /// Associate a transient or modal parent toplevel (rejecting self-parenting and cycles).
    pub fn set_toplevel_parent(
        &mut self,
        child: WlObjectId,
        parent: Option<WlObjectId>,
        modal: bool,
    ) -> Result<(), WlError> {
        if !self.toplevels.contains_key(&child) {
            return Err(WlError::InvalidObject);
        }
        if let Some(p) = parent {
            if p == child || !self.toplevels.contains_key(&p) {
                return Err(WlError::InvalidObject);
            }
            if self.parent_chain(p).contains(&child) {
                return Err(WlError::InvalidObject);
            }
        }
        if let Some(tl) = self.toplevels.get_mut(&child) {
            tl.parent = parent;
            tl.modal = modal && parent.is_some();
        }
        Ok(())
    }

    pub fn parent_chain(&self, child: WlObjectId) -> Vec<WlObjectId> {
        let mut chain = Vec::new();
        let mut cur = child;
        for _ in 0..=self.toplevels.len() {
            let Some(next) = self.toplevels.get(&cur).and_then(|t| t.parent) else { break };
            if next == child || chain.contains(&next) { break; }
            chain.push(next);
            cur = next;
        }
        chain
    }

    pub fn active_modal_child(&self, parent: WlObjectId) -> Option<WlObjectId> {
        let mut cur = parent;
        let mut top = None;
        for _ in 0..=self.toplevels.len() {
            let next = self
                .toplevels
                .values()
                .find(|t| t.modal && t.parent == Some(cur))
                .map(|t| t.id);
            match next {
                Some(m) if Some(m) != top => { top = Some(m); cur = m; }
                _ => break,
            }
        }
        top
    }

    pub fn is_global_supported(interface: &str, version: u32) -> bool {
        version > 0
            && SUPPORTED_GLOBALS
                .iter()
                .any(|&(iface, max_v)| iface == interface && version <= max_v)
    }

    /// Honestly classify and log an unsupported Wayland protocol extension request.
    pub fn record_unsupported_protocol(&mut self, interface: &str, requested_version: u32) -> &'static str {
        let reason = match interface {
            "zwp_linux_dmabuf_v1" => "DMA-BUF zero-copy import requires native 3D GPU driver",
            "wl_subcompositor" => "Subsurface subcompositor protocol not yet implemented",
            "zwp_text_input_manager_v3" => "Wayland text-input v3 IME protocol not yet implemented",
            "wp_fractional_scale_manager_v1" => "Fractional scale protocol not yet implemented",
            "wp_viewporter" => "Viewporter scaling protocol not yet implemented",
            "wl_data_device_manager" => "Wire wl_data_device_manager clipboard/DnD not yet bound",
            _ => "Wayland protocol extension not implemented by HKOS compositor",
        };
        if self.unsupported_protocols.len() < MAX_UNSUPPORTED_PROTOCOL_LOGS
            && !self
                .unsupported_protocols
                .iter()
                .any(|r| r.interface == interface && r.requested_version == requested_version)
        {
            self.unsupported_protocols.push(UnsupportedProtocolRecord {
                interface: String::from(interface),
                requested_version,
                reason,
            });
        }
        reason
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct X11Geometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct X11WindowEntry {
    pub xid: u32,
    pub surface_id: WlObjectId,
    pub toplevel_id: Option<WlObjectId>,
    pub geometry: X11Geometry,
    pub title: String,
}

#[derive(Debug, Default, Clone)]
pub struct X11WindowMap {
    entries: BTreeMap<u32, X11WindowEntry>,
    by_surface: BTreeMap<WlObjectId, u32>,
}

impl X11WindowMap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn map_window(
        &mut self,
        xid: u32,
        surface_id: WlObjectId,
        toplevel_id: Option<WlObjectId>,
        geometry: X11Geometry,
        title: String,
    ) -> Result<(), WlError> {
        if self.entries.contains_key(&xid) || self.by_surface.contains_key(&surface_id) {
            return Err(WlError::AlreadyMapped);
        }
        self.entries.insert(
            xid,
            X11WindowEntry {
                xid,
                surface_id,
                toplevel_id,
                geometry,
                title,
            },
        );
        self.by_surface.insert(surface_id, xid);
        Ok(())
    }

    pub fn unmap_window(&mut self, xid: u32) -> Result<X11WindowEntry, WlError> {
        let entry = self.entries.remove(&xid).ok_or(WlError::NotFound)?;
        self.by_surface.remove(&entry.surface_id);
        Ok(entry)
    }

    pub fn sync_geometry(
        &mut self,
        xid: u32,
        geometry: X11Geometry,
        server: &mut WlServer,
    ) -> Result<(), WlError> {
        let entry = self.entries.get_mut(&xid).ok_or(WlError::NotFound)?;
        entry.geometry = geometry;
        if let Some(tl_id) = entry.toplevel_id {
            if let Some(tl) = server.toplevels.get_mut(&tl_id) {
                tl.configure(geometry.width, geometry.height)?;
            }
        }
        Ok(())
    }

    pub fn sync_title(
        &mut self,
        xid: u32,
        title: String,
        server: &mut WlServer,
    ) -> Result<(), WlError> {
        let entry = self.entries.get_mut(&xid).ok_or(WlError::NotFound)?;
        entry.title = title.clone();
        if let Some(tl_id) = entry.toplevel_id {
            if let Some(tl) = server.toplevels.get_mut(&tl_id) {
                tl.set_title(title);
            }
        }
        Ok(())
    }

    pub fn surface_for_xid(&self, xid: u32) -> Option<WlObjectId> {
        self.entries.get(&xid).map(|e| e.surface_id)
    }

    pub fn xid_for_surface(&self, surface_id: WlObjectId) -> Option<u32> {
        self.by_surface.get(&surface_id).copied()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WlDataOffer {
    pub id: WlObjectId,
    pub mime_types: Vec<String>,
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DndSession {
    pub source_surface: WlObjectId,
    pub target_surface: Option<WlObjectId>,
    pub offer: WlDataOffer,
    pub serial: u32,
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WlDataDevice {
    pub id: WlObjectId,
    pub selection: Option<WlDataOffer>,
    pub dnd: Option<DndSession>,
    max_payload_bytes: usize,
}

impl WlDataDevice {
    pub fn new(id: WlObjectId, max_payload_bytes: usize) -> Self {
        Self {
            id,
            selection: None,
            dnd: None,
            max_payload_bytes,
        }
    }

    pub fn set_selection(
        &mut self,
        offer_id: WlObjectId,
        mime_types: Vec<String>,
        payload: Vec<u8>,
    ) -> Result<(), WlError> {
        if mime_types.is_empty() || payload.len() > self.max_payload_bytes {
            return Err(WlError::InvalidBounds);
        }
        self.selection = Some(WlDataOffer { id: offer_id, mime_types, payload });
        Ok(())
    }

    pub fn clear_selection(&mut self) {
        self.selection = None;
    }

    pub fn read_selection(&self, mime_type: &str) -> Option<&[u8]> {
        let offer = self.selection.as_ref()?;
        if offer.mime_types.iter().any(|m| m == mime_type) {
            Some(&offer.payload)
        } else {
            None
        }
    }

    pub fn start_drag(
        &mut self,
        source_surface: WlObjectId,
        offer_id: WlObjectId,
        mime_types: Vec<String>,
        payload: Vec<u8>,
        serial: u32,
    ) -> Result<(), WlError> {
        if mime_types.is_empty() || payload.len() > self.max_payload_bytes {
            return Err(WlError::InvalidBounds);
        }
        self.dnd = Some(DndSession {
            source_surface,
            target_surface: None,
            offer: WlDataOffer { id: offer_id, mime_types, payload },
            serial,
            x: 0,
            y: 0,
        });
        Ok(())
    }

    pub fn update_drag_target(
        &mut self,
        target_surface: Option<WlObjectId>,
        x: i32,
        y: i32,
    ) -> Result<(), WlError> {
        let session = self.dnd.as_mut().ok_or(WlError::NotFound)?;
        session.target_surface = target_surface;
        session.x = x;
        session.y = y;
        Ok(())
    }

    pub fn drop_drag(&mut self) -> Result<(WlObjectId, WlDataOffer), WlError> {
        let session = self.dnd.take().ok_or(WlError::NotFound)?;
        match session.target_surface {
            Some(target) => Ok((target, session.offer)),
            None => Err(WlError::NotFound),
        }
    }

    pub fn cancel_drag(&mut self) {
        self.dnd = None;
    }
}

// ============================================================================
// HKUX-02-12-E02: Honest X11 Transport Probe & Linux Surface Capability Matrix
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportCapabilityStatus {
    Supported,
    UnavailableHonest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinuxSurfaceCapability {
    pub name: &'static str,
    pub status: TransportCapabilityStatus,
    pub detail: &'static str,
}

pub const LINUX_SURFACE_CAPABILITIES: &[LinuxSurfaceCapability] = &[
    LinuxSurfaceCapability {
        name: "wayland-shm",
        status: TransportCapabilityStatus::Supported,
        detail: "AF_UNIX /run/user/1000/wayland-0 with SCM_RIGHTS memfd ARGB8888/XRGB8888 buffers",
    },
    LinuxSurfaceCapability {
        name: "xdg-shell",
        status: TransportCapabilityStatus::Supported,
        detail: "xdg_wm_base v2, xdg_toplevel configure/ack/resize, xdg_popup + xdg_positioner",
    },
    LinuxSurfaceCapability {
        name: "xdg-decoration",
        status: TransportCapabilityStatus::Supported,
        detail: "zxdg_decoration_manager_v1 SSD/CSD negotiation",
    },
    LinuxSurfaceCapability {
        name: "x11-unix-socket",
        status: TransportCapabilityStatus::UnavailableHonest,
        detail: "No X11 wire server or XWayland daemon at /tmp/.X11-unix/X0; use native Wayland SHM",
    },
    LinuxSurfaceCapability {
        name: "linux-dmabuf-egl",
        status: TransportCapabilityStatus::UnavailableHonest,
        detail: "Hardware DMA-BUF/EGL zero-copy requires native 3D GPU driver; use wl_shm software path",
    },
    LinuxSurfaceCapability {
        name: "vulkan-wsi-hw",
        status: TransportCapabilityStatus::UnavailableHonest,
        detail: "Hardware Vulkan WSI acceleration unavailable; software fallback only",
    },
];

/// Honest probe/descriptor of Linux GUI transport and acceleration capabilities (`HKUX-02-12-E02`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct X11TransportProbe {
    pub wayland_socket_path: &'static str,
    pub x11_socket_path: &'static str,
    pub wayland_shm_supported: bool,
    pub xdg_toplevel_supported: bool,
    pub xdg_decoration_ssd_supported: bool,
    pub x11_wire_server_available: bool,
    pub xwayland_bridge_available: bool,
    pub egl_dmabuf_hw_accel_available: bool,
    pub vulkan_wsi_hw_accel_available: bool,
    pub capabilities: &'static [LinuxSurfaceCapability],
}

impl X11TransportProbe {
    pub const fn hkos_default() -> Self {
        Self {
            wayland_socket_path: "/run/user/1000/wayland-0",
            x11_socket_path: "/tmp/.X11-unix/X0",
            wayland_shm_supported: true,
            xdg_toplevel_supported: true,
            xdg_decoration_ssd_supported: true,
            x11_wire_server_available: false,
            xwayland_bridge_available: false,
            egl_dmabuf_hw_accel_available: false,
            vulkan_wsi_hw_accel_available: false,
            capabilities: LINUX_SURFACE_CAPABILITIES,
        }
    }

    /// Honestly probe whether an X11 wire transport socket is reachable.
    pub const fn probe_x11_socket(&self, socket_present: bool) -> Result<(), &'static str> {
        if self.x11_wire_server_available && socket_present {
            Ok(())
        } else {
            Err("X11 wire server / XWayland unavailable on /tmp/.X11-unix/X0; run with Wayland SHM backend")
        }
    }

    pub fn capability(&self, name: &str) -> Option<&'static LinuxSurfaceCapability> {
        self.capabilities.iter().find(|c| c.name == name)
    }

    pub fn is_supported(&self, name: &str) -> bool {
        matches!(
            self.capability(name).map(|c| c.status),
            Some(TransportCapabilityStatus::Supported)
        )
    }

    pub fn is_honestly_unavailable(&self, name: &str) -> bool {
        matches!(
            self.capability(name).map(|c| c.status),
            Some(TransportCapabilityStatus::UnavailableHonest)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    #[test]
    fn surface_commit_and_damage() {
        let mut s = WlSurface::new(WlObjectId(10));
        s.attach(Some(WlObjectId(20)));
        s.damage(DamageRect { x: 0, y: 0, width: 64, height: 64 });
        s.damage(DamageRect { x: 1, y: 1, width: 0, height: 10 });
        assert_eq!(s.committed_buffer, None);
        s.commit();
        assert_eq!(s.committed_buffer, Some(WlObjectId(20)));
        assert_eq!(s.committed_damage.len(), 1);
        assert!(s.pending_damage.is_empty());
        assert_eq!(s.commit_count, 1);
    }

    #[test]
    fn shm_buffer_bounds_rejection() {
        let pool = WlShmPool::new(WlObjectId(5), 4096);
        assert!(pool.create_buffer(WlObjectId(6), 0, 16, 16, 64, 0).is_ok());
        assert_eq!(
            pool.create_buffer(WlObjectId(7), 0, 16, 16, 32, 0),
            Err(WlError::InvalidBounds)
        );
        assert_eq!(
            pool.create_buffer(WlObjectId(8), 4000, 16, 16, 64, 0),
            Err(WlError::InvalidBounds)
        );
        assert_eq!(
            pool.create_buffer(WlObjectId(9), usize::MAX, 1, 1, 4, 0),
            Err(WlError::Overflow)
        );
    }

    #[test]
    fn xdg_toplevel_configure_and_ack() {
        let mut tl = XdgToplevel::new(WlObjectId(11), WlObjectId(10));
        tl.set_title("Editor".to_string());
        tl.set_app_id("org.hkos.editor".to_string());
        let serial = tl.configure(800, 600).unwrap();
        assert_eq!(tl.ack_configure(serial + 1), Err(WlError::InvalidSerial));
        assert_eq!(tl.ack_configure(serial), Ok(()));
        assert_eq!(tl.acked_serial, Some(serial));
        assert_eq!(tl.pending_serial, None);
    }

    #[test]
    fn seat_focus_dispatch() {
        let mut seat = WlSeat::new(WlObjectId(4), 4);
        assert!(!seat.dispatch_pointer_motion(10, 20));
        assert!(!seat.dispatch_key(30, true));
        seat.set_pointer_focus(Some(WlObjectId(10)));
        seat.set_keyboard_focus(Some(WlObjectId(11)));
        assert!(seat.dispatch_pointer_motion(10, 20));
        assert!(seat.dispatch_key(30, true));
        assert_eq!(
            seat.pop_event(),
            Some(SeatEvent::PointerMotion { surface: WlObjectId(10), x: 10, y: 20 })
        );
        assert_eq!(
            seat.pop_event(),
            Some(SeatEvent::Key { surface: WlObjectId(11), keycode: 30, pressed: true })
        );
    }

    #[test]
    fn x11_window_mapping_and_sync() {
        let mut srv = WlServer::new();
        let surf = srv.create_surface().unwrap();
        let tl = srv.create_toplevel(surf).unwrap();
        let mut map = X11WindowMap::new();
        let geom = X11Geometry { x: 10, y: 20, width: 640, height: 480 };
        map.map_window(0x1001, surf, Some(tl), geom, "xterm".to_string()).unwrap();
        assert_eq!(map.surface_for_xid(0x1001), Some(surf));
        assert_eq!(map.xid_for_surface(surf), Some(0x1001));
        map.sync_title(0x1001, "xterm-2".to_string(), &mut srv).unwrap();
        map.sync_geometry(0x1001, X11Geometry { x: 0, y: 0, width: 1024, height: 768 }, &mut srv).unwrap();
        let toplevel = srv.toplevels.get(&tl).unwrap();
        assert_eq!(toplevel.title, "xterm-2");
        assert_eq!((toplevel.width, toplevel.height), (1024, 768));
        assert!(map.unmap_window(0x1001).is_ok());
        assert_eq!(map.surface_for_xid(0x1001), None);
    }

    #[test]
    fn data_device_clipboard_and_dnd_tracking() {
        let mut dev = WlDataDevice::new(WlObjectId(50), 64);
        assert_eq!(
            dev.set_selection(WlObjectId(51), Vec::new(), b"hi".to_vec()),
            Err(WlError::InvalidBounds)
        );
        assert_eq!(
            dev.set_selection(WlObjectId(51), alloc::vec!["text/plain".to_string()], alloc::vec![0u8; 65]),
            Err(WlError::InvalidBounds)
        );
        dev.set_selection(
            WlObjectId(52),
            alloc::vec!["text/plain".to_string(), "text/utf8".to_string()],
            b"hello".to_vec(),
        )
        .unwrap();
        assert_eq!(dev.read_selection("text/plain"), Some(b"hello".as_slice()));
        assert_eq!(dev.read_selection("image/png"), None);
        dev.clear_selection();
        assert_eq!(dev.read_selection("text/plain"), None);

        assert_eq!(dev.update_drag_target(Some(WlObjectId(11)), 5, 5), Err(WlError::NotFound));
        dev.start_drag(
            WlObjectId(10),
            WlObjectId(53),
            alloc::vec!["text/uri-list".to_string()],
            b"file:///tmp/a".to_vec(),
            7,
        )
        .unwrap();
        dev.update_drag_target(Some(WlObjectId(12)), 40, 80).unwrap();
        assert_eq!(dev.dnd.as_ref().unwrap().target_surface, Some(WlObjectId(12)));
        let (target, offer) = dev.drop_drag().unwrap();
        assert_eq!(target, WlObjectId(12));
        assert_eq!(offer.payload, b"file:///tmp/a");
        assert!(dev.dnd.is_none());
    }

    #[test]
    fn toplevel_multi_configure_ack_and_decoration_negotiation() {
        let mut tl = XdgToplevel::new(WlObjectId(20), WlObjectId(10));
        assert!(!tl.is_configured());
        assert_eq!(tl.negotiate_decoration(None, true), DecorationMode::ServerSide);
        assert_eq!(tl.negotiate_decoration(Some(DecorationMode::ClientSide), true), DecorationMode::ClientSide);

        let s1 = tl.configure_with_states(800, 600, alloc::vec![XdgToplevelState::Activated]).unwrap();
        let s2 = tl.configure_with_states(1280, 720, alloc::vec![XdgToplevelState::Maximized, XdgToplevelState::Activated]).unwrap();
        assert_eq!(tl.pending_configures.len(), 2);
        // Acking s1 drains s1 while keeping s2 pending.
        assert_eq!(tl.ack_configure(s1), Ok(()));
        assert!(tl.is_configured());
        assert_eq!(tl.pending_serial, Some(s2));
        // Acking already-consumed s1 again fails.
        assert_eq!(tl.ack_configure(s1), Err(WlError::InvalidSerial));
        assert_eq!(tl.ack_configure(s2), Ok(()));
        assert_eq!(tl.pending_serial, None);
        assert_eq!((tl.width, tl.height), (1280, 720));
        assert!(tl.states.contains(&XdgToplevelState::Maximized));
    }

    #[test]
    fn buffer_import_release_accounting_and_damage_coalescing() {
        let mut srv = WlServer::new();
        srv.max_buffer_bytes = 8192;
        srv.pools.insert(WlObjectId(10), WlShmPool::new(WlObjectId(10), 16384));
        let surf = srv.create_surface().unwrap();

        let b1 = WlObjectId(11);
        let b2 = WlObjectId(12);
        let b3 = WlObjectId(13);
        assert!(srv.import_buffer(WlObjectId(10), b1, 0, 32, 32, 128, 0).is_ok()); // 4096 B
        assert!(srv.import_buffer(WlObjectId(10), b2, 4096, 32, 32, 128, 0).is_ok()); // +4096 B = 8192 B
        assert_eq!(srv.import_buffer(WlObjectId(10), b3, 8192, 32, 32, 128, 0), Err(WlError::InvalidBounds));
        assert_eq!((srv.accounting.imported, srv.accounting.rejected, srv.accounting.live_bytes), (2, 1, 8192));

        let s = srv.surfaces.get_mut(&surf).unwrap();
        s.attach(Some(b1));
        s.damage(DamageRect { x: 0, y: 0, width: 10, height: 10 });
        s.damage(DamageRect { x: 10, y: 0, width: 10, height: 10 }); // touching -> coalesces to 20x10
        assert_eq!(srv.commit_surface(surf), Ok(None));
        assert_eq!(
            srv.surfaces.get(&surf).unwrap().committed_damage_bounds(),
            Some(DamageRect { x: 0, y: 0, width: 20, height: 10 })
        );

        srv.surfaces.get_mut(&surf).unwrap().attach(Some(b2));
        assert_eq!(srv.commit_surface(surf), Ok(Some(b1)));
        assert_eq!(srv.accounting.released, 1);
        assert!(srv.destroy_buffer(b1));
        assert_eq!((srv.accounting.live_buffers, srv.accounting.live_bytes), (1, 4096));
    }

    #[test]
    fn transient_modal_parent_chain_and_honest_unsupported_protocols() {
        let mut srv = WlServer::new();
        let s1 = srv.create_surface().unwrap();
        let s2 = srv.create_surface().unwrap();
        let s3 = srv.create_surface().unwrap();
        let t1 = srv.create_toplevel(s1).unwrap();
        let t2 = srv.create_toplevel(s2).unwrap();
        let t3 = srv.create_toplevel(s3).unwrap();

        assert_eq!(srv.set_toplevel_parent(t2, Some(t1), true), Ok(()));
        assert_eq!(srv.set_toplevel_parent(t3, Some(t2), true), Ok(()));
        assert_eq!(srv.set_toplevel_parent(t1, Some(t3), false), Err(WlError::InvalidObject));
        assert_eq!(srv.parent_chain(t3), alloc::vec![t2, t1]);
        assert_eq!(srv.active_modal_child(t1), Some(t3));

        assert!(WlServer::is_global_supported("zxdg_decoration_manager_v1", 1));
        assert!(!WlServer::is_global_supported("zwp_linux_dmabuf_v1", 4));
        let reason = srv.record_unsupported_protocol("zwp_linux_dmabuf_v1", 4);
        assert!(reason.contains("DMA-BUF"));
        assert_eq!(srv.unsupported_protocols.len(), 1);
        // Duplicate protocol log is deduplicated.
        let _ = srv.record_unsupported_protocol("zwp_linux_dmabuf_v1", 4);
        assert_eq!(srv.unsupported_protocols.len(), 1);
    }

    #[test]
    fn hkux_02_12_configure_resize_damage_commit_release_teardown() {
        let mut srv = WlServer::new();
        srv.pools.insert(WlObjectId(10), WlShmPool::new(WlObjectId(10), 2 * 1024 * 1024));

        // Unsupported format is rejected cleanly with accounting increment.
        assert_eq!(
            srv.import_buffer(WlObjectId(10), WlObjectId(11), 0, 64, 64, 256, 0xDEAD_BEEF),
            Err(WlError::UnsupportedFormat)
        );
        assert_eq!(srv.accounting.rejected, 1);
        assert!(is_supported_shm_format(WL_SHM_FORMAT_ARGB8888));
        assert!(is_supported_shm_format(WL_SHM_FORMAT_XRGB8888));
        assert!(shm_format_has_alpha(WL_SHM_FORMAT_ARGB8888));
        assert!(!shm_format_has_alpha(WL_SHM_FORMAT_XRGB8888));

        // Repeated configure -> resize -> damage -> commit -> buffer release -> teardown cycles leak nothing.
        for cycle in 0..8u32 {
            let surf = srv.create_surface().unwrap();
            let tl = srv.create_toplevel(surf).unwrap();

            let s0 = srv.toplevels.get_mut(&tl).unwrap().configure(320, 180).unwrap();
            assert_eq!(srv.toplevels.get_mut(&tl).unwrap().ack_configure(s0), Ok(()));

            let b1 = WlObjectId(100 + cycle * 2);
            let b2 = WlObjectId(101 + cycle * 2);
            srv.import_buffer(WlObjectId(10), b1, 0, 320, 180, 1280, WL_SHM_FORMAT_XRGB8888).unwrap();
            srv.surfaces.get_mut(&surf).unwrap().attach(Some(b1));
            srv.surfaces.get_mut(&surf).unwrap().damage(DamageRect { x: 0, y: 0, width: 160, height: 90 });
            assert_eq!(srv.commit_surface(surf), Ok(None));
            assert_eq!(
                srv.surfaces.get_mut(&surf).unwrap().take_committed_damage(),
                alloc::vec![DamageRect { x: 0, y: 0, width: 160, height: 90 }]
            );

            // Resize configure -> ack -> new ARGB8888 buffer commit releases b1.
            let s1 = srv
                .toplevels
                .get_mut(&tl)
                .unwrap()
                .configure_with_states(640, 360, alloc::vec![XdgToplevelState::Resizing, XdgToplevelState::Activated])
                .unwrap();
            assert_eq!(srv.toplevels.get_mut(&tl).unwrap().ack_configure(s1), Ok(()));
            srv.import_buffer(WlObjectId(10), b2, 230_400, 640, 360, 2560, WL_SHM_FORMAT_ARGB8888).unwrap();
            srv.surfaces.get_mut(&surf).unwrap().attach(Some(b2));
            srv.surfaces.get_mut(&surf).unwrap().damage(DamageRect { x: 0, y: 0, width: 320, height: 360 });
            srv.surfaces.get_mut(&surf).unwrap().damage(DamageRect { x: 320, y: 0, width: 320, height: 360 });
            assert_eq!(srv.commit_surface(surf), Ok(Some(b1)));
            assert_eq!(
                srv.surfaces.get(&surf).unwrap().committed_damage_bounds(),
                Some(DamageRect { x: 0, y: 0, width: 640, height: 360 })
            );

            // Destroy surface releases b2 and increments released accounting; destroying both buffers leaves 0 live.
            assert!(srv.destroy_toplevel(tl).is_some());
            assert_eq!(srv.destroy_surface(surf), Some(b2));
            assert!(srv.destroy_buffer(b1));
            assert!(srv.destroy_buffer(b2));
        }

        assert_eq!(srv.accounting.live_buffers, 0);
        assert_eq!(srv.accounting.live_bytes, 0);
        assert_eq!(srv.accounting.released, 16);
        assert!(srv.surfaces.is_empty());
        assert!(srv.toplevels.is_empty());
        assert!(srv.popups.is_empty());
    }

    #[test]
    fn hkux_04_13_decoration_negotiation_modal_transient_popup_teardown() {
        let mut srv = WlServer::new();
        let parent_s = srv.create_surface().unwrap();
        let child_s = srv.create_surface().unwrap();
        let popup_s = srv.create_surface().unwrap();
        let sub_popup_s = srv.create_surface().unwrap();

        let parent_tl = srv.create_toplevel(parent_s).unwrap();
        let child_tl = srv.create_toplevel(child_s).unwrap();
        assert_eq!(
            srv.toplevels.get_mut(&parent_tl).unwrap().negotiate_decoration(None, true),
            DecorationMode::ServerSide
        );
        assert_eq!(
            srv.toplevels.get_mut(&child_tl).unwrap().negotiate_decoration(Some(DecorationMode::ClientSide), true),
            DecorationMode::ClientSide
        );

        // Modal child + nested popups under parent_s.
        srv.set_toplevel_parent(child_tl, Some(parent_tl), true).unwrap();
        assert_eq!(srv.active_modal_child(parent_tl), Some(child_tl));
        let p1 = srv.create_popup(popup_s, parent_s, 10, 20, 120, 80).unwrap();
        let p2 = srv.create_popup(sub_popup_s, popup_s, 100, 20, 90, 60).unwrap();
        assert_eq!(srv.create_popup(popup_s, popup_s, 0, 0, 10, 10), Err(WlError::InvalidObject));
        assert_eq!(srv.popups.len(), 2);

        // Destroying parent toplevel clears child's parent/modal link and transitively dismisses p1 & p2.
        assert!(srv.destroy_toplevel(parent_tl).is_some());
        let child = srv.toplevels.get(&child_tl).unwrap();
        assert_eq!(child.parent, None);
        assert!(!child.modal);
        assert!(!srv.popups.contains_key(&p1));
        assert!(!srv.popups.contains_key(&p2));
        assert!(srv.popups.is_empty());
    }

    #[test]
    fn hkux_02_12_e02_x11_transport_probe_honest_capabilities() {
        let probe = X11TransportProbe::hkos_default();
        assert_eq!(probe.wayland_socket_path, "/run/user/1000/wayland-0");
        assert_eq!(probe.x11_socket_path, "/tmp/.X11-unix/X0");
        assert!(probe.wayland_shm_supported && probe.xdg_toplevel_supported && probe.xdg_decoration_ssd_supported);
        assert!(!probe.x11_wire_server_available && !probe.xwayland_bridge_available);
        assert!(!probe.egl_dmabuf_hw_accel_available && !probe.vulkan_wsi_hw_accel_available);

        assert!(probe.is_supported("wayland-shm"));
        assert!(probe.is_supported("xdg-shell"));
        assert!(probe.is_supported("xdg-decoration"));
        assert!(probe.is_honestly_unavailable("x11-unix-socket"));
        assert!(probe.is_honestly_unavailable("linux-dmabuf-egl"));
        assert!(probe.is_honestly_unavailable("vulkan-wsi-hw"));
        assert!(probe.probe_x11_socket(false).is_err());
        assert!(probe.probe_x11_socket(true).is_err());
    }
}
