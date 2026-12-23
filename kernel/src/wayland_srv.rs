// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kernel Wayland wire-protocol server attached to `/run/user/1000/wayland-0`.
//!
//! Wires `hkos_kernel::wayland::WlServer` to AF_UNIX stream sockets in `linux_net.rs`,
//! decoding client requests (including `SCM_RIGHTS` memfd handles for `wl_shm::create_pool`)
//! and emitting Wayland wire-protocol event packets back to the client socket.

use crate::fs::Kind;
use crate::linux::{self, PipeEnd};
use crate::process::{Handle, Object, Process};
use crate::sync::SpinLock;
use alloc::{
    collections::{BTreeMap, VecDeque},
    string::String,
    sync::{Arc, Weak},
    vec::Vec,
};
use core::sync::atomic::{AtomicU64, Ordering};
use hkos_kernel::wayland::{
    shm_format_has_alpha, BufferAccounting, DamageRect, DecorationMode, WlInterface, WlObjectId,
    WlServer, WlShmPool, WlSurface, XdgToplevel, XdgToplevelState, WL_SHM_FORMAT_ARGB8888,
    WL_SHM_FORMAT_XRGB8888,
};

pub const WAYLAND_SOCKET_PATH: &str = "/run/user/1000/wayland-0";

const MAX_SURFACE_DIM: u32 = 4096;
const MAX_PENDING_CLOSES: usize = 64;
const MAX_PENDING_INPUT: usize = 256;

/// Bumped whenever a Wayland surface is committed, retitled, closed, or disconnected.
pub static GENERATION: AtomicU64 = AtomicU64::new(0);
static NEXT_CONN_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaylandSurfaceInfo {
    pub conn_id: u64,
    pub surface_id: u32,
    pub title: String,
    pub app_id: String,
    pub width: u32,
    pub height: u32,
    pub generation: u64,
}

#[path="popup_position.rs"] mod popup_position;
use popup_position::Position;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
struct Popup { parent:u32, surface:u32, x:i32,y:i32,role:u32 }
pub struct WaylandSurfaceEntry {
    popup:Option<Popup>,
    pub title: String,
    pub app_id: String,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
    pub has_alpha: bool,
    pub damage: Vec<DamageRect>,
    pub decoration: DecorationMode,
    pub parent_surface: Option<u32>,
    pub generation: u64,
}

#[derive(Clone, Debug)]
struct PendingConfigureReq {
    conn_id: u64,
    surface_id: u32,
    width: u32,
    height: u32,
    states: Vec<XdgToplevelState>,
}

/// Shared registry of committed Wayland client surfaces keyed by `(conn_id, surface_id)`.
pub static WAYLAND_SURFACES: SpinLock<BTreeMap<(u64, u32), WaylandSurfaceEntry>> =
    SpinLock::new(BTreeMap::new());
static PENDING_CLOSES: SpinLock<VecDeque<(u64, u32)>> = SpinLock::new(VecDeque::new());
static PENDING_CONFIGURES: SpinLock<VecDeque<PendingConfigureReq>> = SpinLock::new(VecDeque::new());
static PENDING_INPUT: SpinLock<VecDeque<PendingInput>> = SpinLock::new(VecDeque::new());
static CONNECTIONS: SpinLock<BTreeMap<u64, Weak<WaylandConn>>> = SpinLock::new(BTreeMap::new());

#[derive(Clone, Copy, Debug)]
enum InputEventKind {
    PointerMotion { x: i32, y: i32 },
    PointerButton { button: u32, pressed: bool },
    Key { scancode: u32, pressed: bool },
}

#[derive(Clone, Copy, Debug)]
struct PendingInput {
    conn_id: u64,
    surface_id: u32,
    kind: InputEventKind,
}

fn bump_generation() -> u64 {
    GENERATION.fetch_add(1, Ordering::Relaxed).wrapping_add(1)
}

/// Return a snapshot of all currently committed Wayland surfaces.
pub fn snapshot_surfaces() -> Vec<WaylandSurfaceInfo> {
    WAYLAND_SURFACES
        .lock()
        .iter()
        .filter(|(_,e)|e.popup.is_none())
        .map(|(&(conn_id, surface_id), e)| WaylandSurfaceInfo {
            conn_id,
            surface_id,
            title: e.title.clone(),
            app_id: e.app_id.clone(),
            width: e.width,
            height: e.height,
            generation: e.generation,
        })
        .collect()
}

/// Read the latest committed `ARGB8888`/`XRGB8888` pixels of a Wayland surface under the registry lock.
pub fn surface_pixels<F: FnOnce(&[u32], u32, u32)>(conn_id: u64, surface_id: u32, f: F) -> bool {
    let map = WAYLAND_SURFACES.lock();
    let Some(entry) = map.get(&(conn_id, surface_id)) else {
        return false;
    };
    let expected = (entry.width as usize).saturating_mul(entry.height as usize);
    if entry.width == 0 || entry.height == 0 || entry.pixels.len() < expected {
        return false;
    }
    let mut overlays:Vec<_>=map.iter().filter_map(|(&(cid,_),e)|{
        let popup=e.popup?;
        (cid==conn_id&&popup.parent==surface_id).then_some((popup,e))
    }).collect();
    if overlays.is_empty(){f(&entry.pixels[..expected],entry.width,entry.height);return true}
    overlays.sort_by_key(|(_,e)|e.generation);
    let mut pixels=entry.pixels[..expected].to_vec();
    for (popup,e) in overlays {
        let start=popup.x.max(0) as usize;
        let skip=popup.x.saturating_neg().max(0) as usize;
        let count=(entry.width as usize).saturating_sub(start).min((e.width as usize).saturating_sub(skip));
        if count==0{continue}
        for (row,line) in e.pixels.chunks_exact(e.width.max(1) as usize).enumerate(){
            let y=popup.y as i64+row as i64;if y<0||y>=entry.height as i64{continue}
            let dst=y as usize*entry.width as usize+start;
            if !e.has_alpha {
                pixels[dst..dst+count].copy_from_slice(&line[skip..skip+count]);
            } else {
                for i in 0..count {
                    pixels[dst + i] = blend_src_over(pixels[dst + i], line[skip + i]);
                }
            }
        }
    }
    f(&pixels, entry.width, entry.height);
    true
}

/// Request closing a Wayland surface from the desktop shell.
pub fn close_surface(conn_id: u64, surface_id: u32) {
    if WAYLAND_SURFACES.lock().remove(&(conn_id, surface_id)).is_some() {
        bump_generation();
    }
    let mut q = PENDING_CLOSES.lock();
    if q.len() < MAX_PENDING_CLOSES && !q.contains(&(conn_id, surface_id)) {
        q.push_back((conn_id, surface_id));
    }
}

/// Drain committed damage rectangles for a Wayland surface.
pub fn take_surface_damage(conn_id: u64, surface_id: u32) -> Vec<DamageRect> {
    WAYLAND_SURFACES
        .lock()
        .get_mut(&(conn_id, surface_id))
        .map_or_else(Vec::new, |e| core::mem::take(&mut e.damage))
}

/// Query negotiated CSD/SSD decoration mode for a committed Wayland surface.
pub fn surface_decoration(conn_id: u64, surface_id: u32) -> DecorationMode {
    WAYLAND_SURFACES
        .lock()
        .get(&(conn_id, surface_id))
        .map_or(DecorationMode::ServerSide, |e| e.decoration)
}

/// Query transient/modal parent surface ID for a committed Wayland surface.
pub fn surface_parent(conn_id: u64, surface_id: u32) -> Option<u32> {
    WAYLAND_SURFACES
        .lock()
        .get(&(conn_id, surface_id))
        .and_then(|e| e.parent_surface)
}

/// Query whether a committed Wayland surface carries per-pixel alpha (`ARGB8888`).
pub fn surface_has_alpha(conn_id: u64, surface_id: u32) -> bool {
    WAYLAND_SURFACES
        .lock()
        .get(&(conn_id, surface_id))
        .is_some_and(|e| e.has_alpha)
}

/// Request a compositor-driven `xdg_toplevel::configure` + `xdg_surface::configure` round-trip.
pub fn request_configure(
    conn_id: u64,
    surface_id: u32,
    width: u32,
    height: u32,
    states: Vec<XdgToplevelState>,
) {
    let mut q = PENDING_CONFIGURES.lock();
    if q.len() >= MAX_PENDING_CLOSES {
        q.pop_front();
    }
    q.push_back(PendingConfigureReq {
        conn_id,
        surface_id,
        width,
        height,
        states,
    });
}

/// Read live SHM buffer import/release accounting for a Wayland client connection.
pub fn buffer_accounting(conn_id: u64) -> Option<BufferAccounting> {
    let conn = CONNECTIONS.lock().get(&conn_id).and_then(Weak::upgrade)?;
    let acc = conn.state.lock().server.accounting;
    Some(acc)
}

fn enqueue_input(conn_id: u64, surface_id: u32, kind: InputEventKind) {
    {
        let mut q = PENDING_INPUT.lock();
        if q.len() >= MAX_PENDING_INPUT {
            q.pop_front();
        }
        q.push_back(PendingInput {
            conn_id,
            surface_id,
            kind,
        });
    }
    if let Some(p) = crate::process::current() {
        if let Some(conn) = CONNECTIONS.lock().get(&conn_id).and_then(Weak::upgrade) {
            if !linux::pipe_poll(&conn.tx).2 && linux::pipe_poll(&conn.tx).1 {
                conn.flush_pending_input(&p);
            }
        }
    }
}

/// Forward a pointer motion event to a Wayland client surface (surface-local coordinates).
pub fn send_pointer_motion(conn_id: u64, surface_id: u32, x: i32, y: i32) {
    enqueue_input(conn_id, surface_id, InputEventKind::PointerMotion { x, y });
}

/// Forward a pointer button press/release event to a Wayland client surface.
pub fn send_pointer_button(conn_id: u64, surface_id: u32, button: u32, pressed: bool) {
    enqueue_input(
        conn_id,
        surface_id,
        InputEventKind::PointerButton { button, pressed },
    );
}

/// Forward a keyboard key press/release event (Linux evdev scancode) to a Wayland client surface.
pub fn send_key(conn_id: u64, surface_id: u32, scancode: u32, pressed: bool) {
    enqueue_input(
        conn_id,
        surface_id,
        InputEventKind::Key { scancode, pressed },
    );
}

const GLOBAL_COMPOSITOR: u32 = 1;
const GLOBAL_SHM: u32 = 2;
const GLOBAL_XDG_WM_BASE: u32 = 3;
const GLOBAL_SEAT: u32 = 4;
const GLOBAL_XDG_DECORATION: u32 = 5;

const WL_SEAT_CAP_POINTER: u32 = 1;
const WL_SEAT_CAP_KEYBOARD: u32 = 2;

const WL_DISPLAY_ID: u32 = 1;
const WL_DISPLAY_ERR_INVALID_OBJECT: u32 = 0;
const WL_DISPLAY_ERR_INVALID_METHOD: u32 = 1;
const WL_DISPLAY_ERR_NO_MEMORY: u32 = 2;

type CmsgQueue = Arc<SpinLock<VecDeque<Vec<Handle>>>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WireObject {
    Display,
    Registry,
    Compositor,
    Shm,
    ShmPool,
    Buffer,
    Surface,
    Region,
    XdgWmBase,
    XdgPositioner(Position),
    XdgSurface { surface_id: WlObjectId },
    XdgToplevel,
    XdgPopup(Popup),
    XdgDecorationManager,
    XdgToplevelDecoration { toplevel_id: WlObjectId },
    Seat,
    Pointer,
    Keyboard,
}

struct WaylandState {
    conn_id: u64,
    server: WlServer,
    wire_objs: BTreeMap<u32, WireObject>,
    pool_fds: BTreeMap<WlObjectId, Handle>,
    pending_fds: VecDeque<Handle>,
    pending_frames: BTreeMap<WlObjectId, Vec<u32>>,
    surface_xdg: BTreeMap<WlObjectId, u32>,
    pointer_ids: Vec<u32>,
    keyboard_ids: Vec<u32>,
    last_pointer: Option<(u32,i32,i32)>,
    pointer_focus: Option<u32>,
    keyboard_focus: Option<u32>,
    rx_buf: Vec<u8>,
    next_serial: u32,
    last_ping_serial: Option<u32>,
    last_pong_serial: Option<u32>,
}

impl WaylandState {
    fn new(conn_id: u64) -> Self {
        let mut wire_objs = BTreeMap::new();
        wire_objs.insert(WL_DISPLAY_ID, WireObject::Display);
        Self {
            conn_id,
            server: WlServer::new(),
            wire_objs,
            pool_fds: BTreeMap::new(),
            pending_fds: VecDeque::new(),
            pending_frames: BTreeMap::new(),
            surface_xdg: BTreeMap::new(),
            pointer_ids: Vec::new(),
            keyboard_ids: Vec::new(),
            last_pointer: None,
            pointer_focus: None,
            keyboard_focus: None,
            rx_buf: Vec::new(),
            next_serial: 1,
            last_ping_serial: None,
            last_pong_serial: None,
        }
    }

    fn alloc_serial(&mut self) -> u32 {
        let s = self.next_serial;
        self.next_serial = self.next_serial.wrapping_add(1).max(1);
        s
    }

    fn dismiss_child_popups(&mut self, parent_surface: u32, out: &mut Vec<u8>) {
        let mut stale: Vec<(u32, u32)> = Vec::new();
        for (&wire_id, obj) in &self.wire_objs {
            if let WireObject::XdgPopup(pop) = *obj {
                if pop.parent == parent_surface || pop.surface == parent_surface {
                    stale.push((wire_id, pop.surface));
                }
            }
        }
        if stale.is_empty() {
            return;
        }
        let mut map = WAYLAND_SURFACES.lock();
        let mut removed_any = false;
        for (role_id, pop_surf) in stale {
            self.wire_objs.remove(&role_id);
            push_msg(out, role_id, 1, &[]); // xdg_popup::popup_done
            emit_delete_id(out, role_id);
            if map.remove(&(self.conn_id, pop_surf)).is_some() {
                removed_any = true;
            }
        }
        if removed_any {
            bump_generation();
        }
    }

    fn handle_packet(&mut self, obj_id: u32, opcode: u16, payload: &[u8], out: &mut Vec<u8>) {
        let Some(kind) = self.wire_objs.get(&obj_id).copied() else {
            emit_display_error(out, obj_id, WL_DISPLAY_ERR_INVALID_OBJECT, "unknown object");
            return;
        };

        match kind {
            WireObject::Display => self.handle_display(opcode, payload, out),
            WireObject::Registry => self.handle_registry(opcode, payload, out),
            WireObject::Compositor => self.handle_compositor(opcode, payload, out),
            WireObject::Shm => self.handle_shm(opcode, payload, out),
            WireObject::ShmPool => self.handle_shm_pool(obj_id, opcode, payload, out),
            WireObject::Buffer => self.handle_buffer(obj_id, opcode, out),
            WireObject::Surface => self.handle_surface(obj_id, opcode, payload, out),
            WireObject::Region => self.handle_region(obj_id, opcode, out),
            WireObject::XdgWmBase => self.handle_xdg_wm_base(obj_id, opcode, payload, out),
            WireObject::XdgPositioner(pos) => self.handle_xdg_positioner(obj_id, opcode, payload, pos, out),
            WireObject::XdgSurface { surface_id } => {
                self.handle_xdg_surface(obj_id, surface_id, opcode, payload, out)
            }
            WireObject::XdgToplevel => self.handle_xdg_toplevel(obj_id, opcode, payload, out),
            WireObject::XdgPopup(pop) => self.handle_xdg_popup(obj_id, opcode, pop, out),
            WireObject::XdgDecorationManager => {
                self.handle_xdg_decoration_manager(obj_id, opcode, payload, out)
            }
            WireObject::XdgToplevelDecoration { toplevel_id } => {
                self.handle_xdg_toplevel_decoration(obj_id, toplevel_id, opcode, payload, out)
            }
            WireObject::Seat => self.handle_seat(obj_id, opcode, payload, out),
            WireObject::Pointer => self.handle_pointer(obj_id, opcode, out),
            WireObject::Keyboard => self.handle_keyboard(obj_id, opcode, out),
        }
    }

    fn handle_display(&mut self, opcode: u16, payload: &[u8], out: &mut Vec<u8>) {
        let mut off = 0;
        match opcode {
            0 => {
                // wl_display::sync(callback: new_id)
                let Some(cb_id) = read_u32(payload, &mut off) else {
                    emit_display_error(out, WL_DISPLAY_ID, WL_DISPLAY_ERR_INVALID_METHOD, "bad sync");
                    return;
                };
                let serial = self.alloc_serial();
                emit_callback_done(out, cb_id, serial);
                emit_delete_id(out, cb_id);
            }
            1 => {
                // wl_display::get_registry(registry: new_id)
                let Some(reg_id) = read_u32(payload, &mut off) else {
                    emit_display_error(out, WL_DISPLAY_ID, WL_DISPLAY_ERR_INVALID_METHOD, "bad get_registry");
                    return;
                };
                self.wire_objs.insert(reg_id, WireObject::Registry);
                emit_registry_global(out, reg_id, GLOBAL_COMPOSITOR, "wl_compositor", 4);
                emit_registry_global(out, reg_id, GLOBAL_SHM, "wl_shm", 1);
                emit_registry_global(out, reg_id, GLOBAL_XDG_WM_BASE, "xdg_wm_base", 2);
                emit_registry_global(out, reg_id, GLOBAL_SEAT, "wl_seat", 5);
                emit_registry_global(out, reg_id, GLOBAL_XDG_DECORATION, "zxdg_decoration_manager_v1", 1);
            }
            _ => {
                emit_display_error(out, WL_DISPLAY_ID, WL_DISPLAY_ERR_INVALID_METHOD, "unknown display opcode");
            }
        }
    }

    fn handle_registry(&mut self, opcode: u16, payload: &[u8], out: &mut Vec<u8>) {
        if opcode != 0 {
            emit_display_error(out, WL_DISPLAY_ID, WL_DISPLAY_ERR_INVALID_METHOD, "unknown registry opcode");
            return;
        }
        // wl_registry::bind(name: uint, interface: string, version: uint, id: new_id)
        let mut off = 0;
        let Some(name) = read_u32(payload, &mut off) else { return; };
        let Some(iface) = read_string(payload, &mut off) else { return; };
        let Some(version) = read_u32(payload, &mut off) else { return; };
        let Some(new_id) = read_u32(payload, &mut off) else { return; };

        match (name, iface.as_str()) {
            (GLOBAL_COMPOSITOR, _) | (_, "wl_compositor") => {
                self.wire_objs.insert(new_id, WireObject::Compositor);
                self.server.objects.insert(WlObjectId(new_id), WlInterface::Compositor);
            }
            (GLOBAL_SHM, _) | (_, "wl_shm") => {
                self.wire_objs.insert(new_id, WireObject::Shm);
                self.server.objects.insert(WlObjectId(new_id), WlInterface::Shm);
                emit_shm_format(out, new_id, WL_SHM_FORMAT_ARGB8888);
                emit_shm_format(out, new_id, WL_SHM_FORMAT_XRGB8888);
            }
            (GLOBAL_XDG_WM_BASE, _) | (_, "xdg_wm_base") => {
                self.wire_objs.insert(new_id, WireObject::XdgWmBase);
                self.server.objects.insert(WlObjectId(new_id), WlInterface::XdgWmBase);
                let serial = self.alloc_serial();
                self.last_ping_serial = Some(serial);
                emit_xdg_ping(out, new_id, serial);
            }
            (GLOBAL_SEAT, _) | (_, "wl_seat") => {
                self.wire_objs.insert(new_id, WireObject::Seat);
                self.server.objects.insert(WlObjectId(new_id), WlInterface::Seat);
                emit_seat_capabilities(out, new_id, WL_SEAT_CAP_POINTER | WL_SEAT_CAP_KEYBOARD);
                emit_seat_name(out, new_id, "seat0");
            }
            (GLOBAL_XDG_DECORATION, _) | (_, "zxdg_decoration_manager_v1") => {
                self.wire_objs.insert(new_id, WireObject::XdgDecorationManager);
                self.server.objects.insert(WlObjectId(new_id), WlInterface::XdgDecorationManager);
            }
            _ => {
                let reason = self.server.record_unsupported_protocol(&iface, version);
                crate::kprintln!(
                    "HKOS_WL_UNSUPPORTED_PROTOCOL conn={} iface={} ver={} reason=\"{}\"",
                    self.conn_id,
                    iface,
                    version,
                    reason
                );
                emit_display_error(out, new_id, WL_DISPLAY_ERR_INVALID_OBJECT, reason);
            }
        }
    }

    fn handle_compositor(&mut self, opcode: u16, payload: &[u8], out: &mut Vec<u8>) {
        let mut off = 0;
        match opcode {
            0 => {
                // wl_compositor::create_surface(id: new_id)
                let Some(id) = read_u32(payload, &mut off) else { return; };
                let wl_id = WlObjectId(id);
                self.wire_objs.insert(id, WireObject::Surface);
                self.server.objects.insert(wl_id, WlInterface::Surface);
                self.server.surfaces.insert(wl_id, WlSurface::new(wl_id));
            }
            1 => {
                // wl_compositor::create_region(id: new_id)
                let Some(id) = read_u32(payload, &mut off) else { return; };
                self.wire_objs.insert(id, WireObject::Region);
            }
            _ => {
                emit_display_error(out, WL_DISPLAY_ID, WL_DISPLAY_ERR_INVALID_METHOD, "unknown compositor opcode");
            }
        }
    }

    fn handle_shm(&mut self, opcode: u16, payload: &[u8], out: &mut Vec<u8>) {
        let mut off = 0;
        match opcode {
            0 => {
                // wl_shm::create_pool(id: new_id, fd: fd (SCM_RIGHTS), size: int)
                let Some(id) = read_u32(payload, &mut off) else { return; };
                let Some(size) = read_i32(payload, &mut off) else { return; };
                let fd_handle = self.pending_fds.pop_front();
                if size <= 0 || fd_handle.is_none() {
                    emit_display_error(out, id, WL_DISPLAY_ERR_NO_MEMORY, "invalid shm pool");
                    return;
                }
                let wl_id = WlObjectId(id);
                self.wire_objs.insert(id, WireObject::ShmPool);
                self.server.pools.insert(wl_id, WlShmPool::new(wl_id, size as usize));
                if let Some(h) = fd_handle {
                    self.pool_fds.insert(wl_id, h);
                }
            }
            1 => {
                // wl_shm::release()
            }
            _ => {
                emit_display_error(out, WL_DISPLAY_ID, WL_DISPLAY_ERR_INVALID_METHOD, "unknown shm opcode");
            }
        }
    }

    fn handle_shm_pool(&mut self, obj_id: u32, opcode: u16, payload: &[u8], out: &mut Vec<u8>) {
        let pool_id = WlObjectId(obj_id);
        let mut off = 0;
        match opcode {
            0 => {
                // wl_shm_pool::create_buffer(id, offset, width, height, stride, format)
                let Some(id) = read_u32(payload, &mut off) else { return; };
                let Some(offset) = read_i32(payload, &mut off) else { return; };
                let Some(width) = read_i32(payload, &mut off) else { return; };
                let Some(height) = read_i32(payload, &mut off) else { return; };
                let Some(stride) = read_i32(payload, &mut off) else { return; };
                let Some(format) = read_u32(payload, &mut off) else { return; };
                if offset < 0 || width <= 0 || height <= 0 || stride <= 0 {
                    emit_display_error(out, obj_id, WL_DISPLAY_ERR_INVALID_METHOD, "invalid buffer bounds");
                    return;
                }
                let wl_buf_id = WlObjectId(id);
                match self.server.import_buffer(
                    pool_id,
                    wl_buf_id,
                    offset as usize,
                    width as u32,
                    height as u32,
                    stride as u32,
                    format,
                ) {
                    Ok(_) => {
                        self.wire_objs.insert(id, WireObject::Buffer);
                    }
                    Err(_) => {
                        emit_display_error(out, obj_id, WL_DISPLAY_ERR_INVALID_METHOD, "buffer out of bounds or over budget");
                    }
                }
            }
            1 => {
                // wl_shm_pool::destroy()
                self.wire_objs.remove(&obj_id);
                self.server.pools.remove(&pool_id);
                self.pool_fds.remove(&pool_id);
                emit_delete_id(out, obj_id);
            }
            2 => {
                // wl_shm_pool::resize(size: int)
                let Some(size) = read_i32(payload, &mut off) else { return; };
                if size > 0 {
                    if let Some(pool) = self.server.pools.get_mut(&pool_id) {
                        if (size as usize) > pool.size {
                            pool.size = size as usize;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_buffer(&mut self, obj_id: u32, opcode: u16, out: &mut Vec<u8>) {
        if opcode == 0 {
            // wl_buffer::destroy()
            let wl_id = WlObjectId(obj_id);
            self.wire_objs.remove(&obj_id);
            self.server.destroy_buffer(wl_id);
            emit_delete_id(out, obj_id);
        }
    }

    fn handle_surface(&mut self, obj_id: u32, opcode: u16, payload: &[u8], out: &mut Vec<u8>) {
        let surf_id = WlObjectId(obj_id);
        let mut off = 0;
        match opcode {
            0 => {
                // wl_surface::destroy()
                self.wire_objs.remove(&obj_id);
                if self.pointer_focus == Some(obj_id) {
                    self.pointer_focus = None;
                }
                if self.keyboard_focus == Some(obj_id) {
                    self.keyboard_focus = None;
                }
                self.dismiss_child_popups(obj_id, out);
                if let Some(buf) = self.server.destroy_surface(surf_id) {
                    emit_buffer_release(out, buf.0);
                }
                self.pending_frames.remove(&surf_id);
                self.surface_xdg.remove(&surf_id);
                if WAYLAND_SURFACES.lock().remove(&(self.conn_id, obj_id)).is_some() {
                    bump_generation();
                }
                emit_delete_id(out, obj_id);
            }
            1 => {
                // wl_surface::attach(buffer: object, x: int, y: int)
                let Some(buf_id) = read_u32(payload, &mut off) else { return; };
                if let Some(surf) = self.server.surfaces.get_mut(&surf_id) {
                    surf.attach(if buf_id == 0 { None } else { Some(WlObjectId(buf_id)) });
                }
            }
            2 | 9 => {
                // wl_surface::damage / wl_surface::damage_buffer(x, y, width, height)
                let Some(x) = read_i32(payload, &mut off) else { return; };
                let Some(y) = read_i32(payload, &mut off) else { return; };
                let Some(w) = read_i32(payload, &mut off) else { return; };
                let Some(h) = read_i32(payload, &mut off) else { return; };
                if let Some(surf) = self.server.surfaces.get_mut(&surf_id) {
                    surf.damage(DamageRect {
                        x,
                        y,
                        width: w.max(0) as u32,
                        height: h.max(0) as u32,
                    });
                }
            }
            3 => {
                // wl_surface::frame(callback: new_id)
                let Some(cb_id) = read_u32(payload, &mut off) else { return; };
                self.pending_frames.entry(surf_id).or_default().push(cb_id);
            }
            6 => {
                // wl_surface::commit()
                let released_buf = self.server.commit_surface(surf_id).ok().flatten();
                let (committed_buf, mut damage) = self
                    .server
                    .surfaces
                    .get_mut(&surf_id)
                    .map(|s| (s.committed_buffer, s.take_committed_damage()))
                    .unwrap_or((None, Vec::new()));

                // Copy the committed SHM buffer backing (memfd) into WAYLAND_SURFACES if present.
                if let Some(buf_id) = committed_buf {
                    if let Some(buf) = self.server.buffers.get(&buf_id).copied() {
                        if let Some(handle) = self.pool_fds.get(&buf.pool_id) {
                            if let Some(pixels) = read_shm_pixels(handle, &buf) {
                                let (title, app_id, decoration, parent_surface) = self
                                    .server
                                    .toplevels
                                    .values()
                                    .find(|tl| tl.surface_id == surf_id)
                                    .map(|tl| {
                                        let parent_surf = tl
                                            .parent
                                            .and_then(|pid| self.server.toplevels.get(&pid))
                                            .map(|ptl| ptl.surface_id.0);
                                        (
                                            tl.title.clone(),
                                            tl.app_id.clone(),
                                            tl.decoration.negotiated,
                                            parent_surf,
                                        )
                                    })
                                    .unwrap_or_else(|| {
                                        (String::new(), String::new(), DecorationMode::ServerSide, None)
                                    });
                                if damage.is_empty() {
                                    damage.push(DamageRect {
                                        x: 0,
                                        y: 0,
                                        width: buf.width,
                                        height: buf.height,
                                    });
                                }
                                let gen = bump_generation();
                                let popup = self.wire_objs.values().find_map(|o| match o {
                                    WireObject::XdgPopup(pop) if pop.surface == obj_id => Some(*pop),
                                    _ => None,
                                });
                                let mut map = WAYLAND_SURFACES.lock();
                                if let Some(pop) = popup {
                                    if let Some(parent) = map.get_mut(&(self.conn_id, pop.parent)) {
                                        parent.generation = gen;
                                    }
                                }
                                map.insert(
                                    (self.conn_id, obj_id),
                                    WaylandSurfaceEntry {
                                        popup,
                                        title,
                                        app_id,
                                        width: buf.width,
                                        height: buf.height,
                                        pixels,
                                        has_alpha: shm_format_has_alpha(buf.format),
                                        damage,
                                        decoration,
                                        parent_surface,
                                        generation: gen,
                                    },
                                );
                            }
                        }
                    }
                } else {
                    self.dismiss_child_popups(obj_id, out);
                    if WAYLAND_SURFACES.lock().remove(&(self.conn_id, obj_id)).is_some() {
                        bump_generation();
                    }
                }

                if let Some(prev) = released_buf {
                    emit_buffer_release(out, prev.0);
                }

                if let Some(cbs) = self.pending_frames.remove(&surf_id) {
                    let ts = crate::time::uptime_ms() as u32;
                    for cb_id in cbs {
                        emit_callback_done(out, cb_id, ts);
                        emit_delete_id(out, cb_id);
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_region(&mut self, obj_id: u32, opcode: u16, out: &mut Vec<u8>) {
        if opcode == 0 {
            self.wire_objs.remove(&obj_id);
            emit_delete_id(out, obj_id);
        }
    }

    fn handle_xdg_wm_base(&mut self, obj_id: u32, opcode: u16, payload: &[u8], out: &mut Vec<u8>) {
        let mut off = 0;
        match opcode {
            0 => {
                // xdg_wm_base::destroy()
                self.wire_objs.remove(&obj_id);
                self.server.objects.remove(&WlObjectId(obj_id));
                emit_delete_id(out, obj_id);
            }
            1 => {
                // xdg_wm_base::create_positioner(id: new_id)
                let Some(id) = read_u32(payload, &mut off) else { return; };
                self.wire_objs.insert(id, WireObject::XdgPositioner(Position::default()));
            }
            2 => {
                // xdg_wm_base::get_xdg_surface(id: new_id, surface: object)
                let Some(id) = read_u32(payload, &mut off) else { return; };
                let Some(surface_id) = read_u32(payload, &mut off) else { return; };
                let wl_surf = WlObjectId(surface_id);
                self.wire_objs.insert(id, WireObject::XdgSurface { surface_id: wl_surf });
                self.surface_xdg.insert(wl_surf, id);
            }
            3 => {
                // xdg_wm_base::pong(serial: uint)
                if let Some(serial) = read_u32(payload, &mut off) {
                    self.last_pong_serial = Some(serial);
                }
            }
            _ => {}
        }
    }

    fn handle_xdg_positioner(&mut self, obj_id:u32,opcode:u16,payload:&[u8],mut pos:Position,out:&mut Vec<u8>){
        let mut off=0;
        let mut read=||read_i32(payload,&mut off);
        match opcode {
            0=>{self.wire_objs.remove(&obj_id);emit_delete_id(out,obj_id);return}
            1|6=>{let (Some(x),Some(y))=(read(),read())else{return};if opcode==1{pos.size=[x,y]}else{pos.offset=[x,y]}}
            2=>{let (Some(x),Some(y),Some(w),Some(h))=(read(),read(),read(),read())else{return};pos.rect=[x,y,w,h]}
            3=>pos.anchor=read().unwrap_or(-1),
            4=>pos.gravity=read().unwrap_or(-1),
            5=>pos.adjust=read().unwrap_or(0),
            _=>return
        }
        self.wire_objs.insert(obj_id,WireObject::XdgPositioner(pos));
    }

    fn handle_xdg_surface(
        &mut self,
        obj_id: u32,
        surface_id: WlObjectId,
        opcode: u16,
        payload: &[u8],
        out: &mut Vec<u8>,
    ) {
        let mut off = 0;
        match opcode {
            0 => {
                // xdg_surface::destroy()
                self.wire_objs.remove(&obj_id);
                self.surface_xdg.remove(&surface_id);
                emit_delete_id(out, obj_id);
            }
            1 => {
                // xdg_surface::get_toplevel(id: new_id)
                let Some(tl_id) = read_u32(payload, &mut off) else { return; };
                let wl_tl = WlObjectId(tl_id);
                self.wire_objs.insert(tl_id, WireObject::XdgToplevel);
                self.server.objects.insert(wl_tl, WlInterface::XdgToplevel);
                let mut tl = XdgToplevel::new(wl_tl, surface_id);
                let serial = tl.configure(0, 0).unwrap_or_else(|_| self.alloc_serial());
                self.server.toplevels.insert(wl_tl, tl);
                emit_xdg_toplevel_configure(out, tl_id, 0, 0, &[]);
                emit_xdg_surface_configure(out, obj_id, serial);
            }
            2 => {
                // xdg_surface::get_popup(id: new_id, ...)
                let Some(pop_id) = read_u32(payload, &mut off) else { return; };
                let Some(parent_id)=read_u32(payload,&mut off)else{return};
                let Some(pos_id)=read_u32(payload,&mut off)else{return};
                let Some(&WireObject::XdgSurface{surface_id:parent})=self.wire_objs.get(&parent_id)else{return};
                let Some(&WireObject::XdgPositioner(pos))=self.wire_objs.get(&pos_id)else{return};
                if parent==surface_id||self.wire_objs.contains_key(&pop_id){return}
                let (bounds,ancestor)={
                    let map=WAYLAND_SURFACES.lock();
                    let Some(e)=map.get(&(self.conn_id,parent.0))else{return};
                    ([e.width as i32,e.height as i32],e.popup)
                };
                let Some(rect)=pos.place(bounds)else{return};
                let mut pop=Popup{parent:parent.0,surface:surface_id.0,x:rect[0],y:rect[1],role:pop_id};
                if let Some(a)=ancestor{pop.parent=a.parent;pop.x=pop.x.saturating_add(a.x);pop.y=pop.y.saturating_add(a.y)}
                self.wire_objs.insert(pop_id,WireObject::XdgPopup(pop));
                let bytes:Vec<u8>=rect.into_iter().flat_map(i32::to_le_bytes).collect();
                push_msg(out,pop_id,0,&bytes);
                emit_xdg_surface_configure(out,obj_id,self.alloc_serial());
            }
            4 => {
                // xdg_surface::ack_configure(serial: uint)
                if let Some(serial) = read_u32(payload, &mut off) {
                    for tl in self.server.toplevels.values_mut() {
                        if tl.surface_id == surface_id {
                            let _ = tl.ack_configure(serial);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_xdg_toplevel(&mut self, obj_id: u32, opcode: u16, payload: &[u8], out: &mut Vec<u8>) {
        let wl_id = WlObjectId(obj_id);
        let mut off = 0;
        match opcode {
            0 => {
                // xdg_toplevel::destroy()
                self.wire_objs.remove(&obj_id);
                if let Some(tl) = self.server.destroy_toplevel(wl_id) {
                    self.dismiss_child_popups(tl.surface_id.0, out);
                    if WAYLAND_SURFACES
                        .lock()
                        .remove(&(self.conn_id, tl.surface_id.0))
                        .is_some()
                    {
                        bump_generation();
                    }
                }
                emit_delete_id(out, obj_id);
            }
            1 => {
                // xdg_toplevel::set_parent(parent: object)
                let Some(parent_id) = read_u32(payload, &mut off) else { return; };
                let parent = (parent_id != 0).then_some(WlObjectId(parent_id));
                if self.server.set_toplevel_parent(wl_id, parent, false).is_ok() {
                    if let Some(tl) = self.server.toplevels.get(&wl_id) {
                        let surf_id = tl.surface_id.0;
                        let parent_surf = parent
                            .and_then(|pid| self.server.toplevels.get(&pid))
                            .map(|ptl| ptl.surface_id.0);
                        if let Some(entry) = WAYLAND_SURFACES.lock().get_mut(&(self.conn_id, surf_id)) {
                            entry.parent_surface = parent_surf;
                            entry.generation = bump_generation();
                        }
                    }
                }
            }
            2 => {
                // xdg_toplevel::set_title(title: string)
                if let Some(title) = read_string(payload, &mut off) {
                    if let Some(tl) = self.server.toplevels.get_mut(&wl_id) {
                        tl.set_title(title.clone());
                        let surf_id = tl.surface_id.0;
                        if let Some(entry) = WAYLAND_SURFACES.lock().get_mut(&(self.conn_id, surf_id)) {
                            entry.title = title;
                            entry.generation = bump_generation();
                        }
                    }
                }
            }
            3 => {
                // xdg_toplevel::set_app_id(app_id: string)
                if let Some(app_id) = read_string(payload, &mut off) {
                    if let Some(tl) = self.server.toplevels.get_mut(&wl_id) {
                        tl.set_app_id(app_id.clone());
                        let surf_id = tl.surface_id.0;
                        if let Some(entry) = WAYLAND_SURFACES.lock().get_mut(&(self.conn_id, surf_id)) {
                            entry.app_id = app_id;
                            entry.generation = bump_generation();
                        }
                    }
                }
            }
            7 | 8 => {
                // xdg_toplevel::set_max_size (7) / set_min_size (8)
                let (Some(w), Some(h)) = (read_i32(payload, &mut off), read_i32(payload, &mut off)) else { return; };
                if let Some(tl) = self.server.toplevels.get_mut(&wl_id) {
                    if opcode == 7 { tl.set_max_size(w.max(0) as u32, h.max(0) as u32); }
                    else { tl.set_min_size(w.max(0) as u32, h.max(0) as u32); }
                }
            }
            9..=12 => {
                // set_maximized(9), unset_maximized(10), set_fullscreen(11), unset_fullscreen(12)
                let (fb_w, fb_h) = crate::ui::fb::size().unwrap_or((1280, 800));
                let target_state = if matches!(opcode, 9 | 10) {
                    XdgToplevelState::Maximized
                } else {
                    XdgToplevelState::Fullscreen
                };
                let enable = matches!(opcode, 9 | 11);
                if let Some(tl) = self.server.toplevels.get_mut(&wl_id) {
                    let mut states = tl.states.clone();
                    if enable {
                        if !states.contains(&target_state) { states.push(target_state); }
                    } else {
                        states.retain(|&s| s != target_state);
                    }
                    let (w, h) = if enable { (fb_w as u32, fb_h as u32) } else { (0, 0) };
                    let surf_id = tl.surface_id;
                    if let Ok(serial) = tl.configure_with_states(w, h, states.clone()) {
                        let raw_states = encode_xdg_states(&states);
                        emit_xdg_toplevel_configure(out, obj_id, w as i32, h as i32, &raw_states);
                        if let Some(&xdg_surf_id) = self.surface_xdg.get(&surf_id) {
                            emit_xdg_surface_configure(out, xdg_surf_id, serial);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_xdg_decoration_manager(&mut self, obj_id: u32, opcode: u16, payload: &[u8], out: &mut Vec<u8>) {
        let mut off = 0;
        match opcode {
            0 => {
                // zxdg_decoration_manager_v1::destroy()
                self.wire_objs.remove(&obj_id);
                self.server.objects.remove(&WlObjectId(obj_id));
                emit_delete_id(out, obj_id);
            }
            1 => {
                // zxdg_decoration_manager_v1::get_toplevel_decoration(id: new_id, toplevel: object)
                let Some(dec_id) = read_u32(payload, &mut off) else { return; };
                let Some(tl_id) = read_u32(payload, &mut off) else { return; };
                let wl_tl = WlObjectId(tl_id);
                if !self.server.toplevels.contains_key(&wl_tl) {
                    emit_display_error(out, obj_id, WL_DISPLAY_ERR_INVALID_OBJECT, "unknown toplevel");
                    return;
                }
                self.wire_objs.insert(dec_id, WireObject::XdgToplevelDecoration { toplevel_id: wl_tl });
                self.server.objects.insert(WlObjectId(dec_id), WlInterface::XdgToplevelDecoration);
                let mode = self.server.toplevels.get(&wl_tl).map_or(DecorationMode::ServerSide, |t| t.decoration.negotiated);
                emit_xdg_decoration_configure(out, dec_id, mode);
            }
            _ => {}
        }
    }

    fn handle_xdg_toplevel_decoration(
        &mut self,
        obj_id: u32,
        toplevel_id: WlObjectId,
        opcode: u16,
        payload: &[u8],
        out: &mut Vec<u8>,
    ) {
        let mut off = 0;
        match opcode {
            0 => {
                // zxdg_toplevel_decoration_v1::destroy()
                self.wire_objs.remove(&obj_id);
                self.server.objects.remove(&WlObjectId(obj_id));
                emit_delete_id(out, obj_id);
            }
            1 | 2 => {
                // set_mode(1) / unset_mode(2)
                let pref = if opcode == 1 {
                    let Some(raw) = read_u32(payload, &mut off) else { return; };
                    DecorationMode::from_wire(raw)
                } else {
                    None
                };
                if let Some(tl) = self.server.toplevels.get_mut(&toplevel_id) {
                    let mode = tl.negotiate_decoration(pref, true);
                    let surf_id = tl.surface_id;
                    let (w, h) = (tl.width, tl.height);
                    if let Some(entry) = WAYLAND_SURFACES.lock().get_mut(&(self.conn_id, surf_id.0)) {
                        entry.decoration = mode;
                        entry.generation = bump_generation();
                    }
                    emit_xdg_decoration_configure(out, obj_id, mode);
                    if let Ok(serial) = tl.configure(w, h) {
                        if let Some(&xdg_surf_id) = self.surface_xdg.get(&surf_id) {
                            emit_xdg_surface_configure(out, xdg_surf_id, serial);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_xdg_popup(&mut self, obj_id: u32, opcode: u16, pop:Popup, out: &mut Vec<u8>) {
        if opcode == 0 {
            let mut map=WAYLAND_SURFACES.lock();
            map.remove(&(self.conn_id,pop.surface));
            if let Some(parent)=map.get_mut(&(self.conn_id,pop.parent)){parent.generation=bump_generation()}
            self.wire_objs.remove(&obj_id);
            emit_delete_id(out, obj_id);
        }
    }

    fn handle_seat(&mut self, obj_id: u32, opcode: u16, payload: &[u8], out: &mut Vec<u8>) {
        let mut off = 0;
        match opcode {
            0 => {
                // wl_seat::get_pointer(id: new_id)
                let Some(id) = read_u32(payload, &mut off) else { return; };
                self.wire_objs.insert(id, WireObject::Pointer);
                if !self.pointer_ids.contains(&id) {
                    self.pointer_ids.push(id);
                }
            }
            1 => {
                // wl_seat::get_keyboard(id: new_id)
                let Some(id) = read_u32(payload, &mut off) else { return; };
                self.wire_objs.insert(id, WireObject::Keyboard);
                if !self.keyboard_ids.contains(&id) {
                    self.keyboard_ids.push(id);
                }
            }
            3 => {
                // wl_seat::release()
                self.wire_objs.remove(&obj_id);
                self.server.objects.remove(&WlObjectId(obj_id));
                emit_delete_id(out, obj_id);
            }
            _ => {}
        }
    }

    fn handle_pointer(&mut self, obj_id: u32, opcode: u16, out: &mut Vec<u8>) {
        if opcode == 1 {
            // wl_pointer::release()
            self.wire_objs.remove(&obj_id);
            self.pointer_ids.retain(|&id| id != obj_id);
            emit_delete_id(out, obj_id);
        }
    }

    fn handle_keyboard(&mut self, obj_id: u32, opcode: u16, out: &mut Vec<u8>) {
        if opcode == 0 {
            // wl_keyboard::release()
            self.wire_objs.remove(&obj_id);
            self.keyboard_ids.retain(|&id| id != obj_id);
            emit_delete_id(out, obj_id);
        }
    }

    fn emit_input(&mut self, mut ev: PendingInput, out: &mut Vec<u8>) {
        if let InputEventKind::PointerMotion{x,y}=ev.kind{self.last_pointer=Some((ev.surface_id,x,y))}
        if let Some((parent,x,y))=self.last_pointer.filter(|p|p.0==ev.surface_id){
            let mut map=WAYLAND_SURFACES.lock();
            let mut overlays:Vec<_>=map.iter().filter_map(|(&(cid,_),e)|{
                let p=e.popup?;
                (cid==self.conn_id&&p.parent==parent).then_some((e.generation,p,e.width,e.height))
            }).collect();
            overlays.sort_by_key(|v|v.0);
            for (_,p,w,h) in overlays.into_iter().rev(){
                let dx=x.saturating_sub(p.x);let dy=y.saturating_sub(p.y);
                if dx>=0&&dy>=0&&(dx as u32)<w&&(dy as u32)<h{
                    if matches!(ev.kind,InputEventKind::PointerMotion{..}){ev.kind=InputEventKind::PointerMotion{x:dx,y:dy}}
                    if !matches!(ev.kind,InputEventKind::Key{..}){ev.surface_id=p.surface}
                    break
                }
                if matches!(ev.kind,InputEventKind::PointerButton{pressed:true,..}){
                    push_msg(out,p.role,1,&[]);
                    map.remove(&(self.conn_id,p.surface));
                    if let Some(e)=map.get_mut(&(self.conn_id,parent)){e.generation=bump_generation()}
                }
            }
        }
        let time_ms = crate::time::uptime_ms() as u32;
        match ev.kind {
            InputEventKind::PointerMotion { x, y } => {
                for i in 0..self.pointer_ids.len() {
                    let ptr_id = self.pointer_ids[i];
                    if self.pointer_focus != Some(ev.surface_id) {
                        if let Some(old_surf) = self.pointer_focus {
                            let serial = self.alloc_serial();
                            emit_pointer_leave(out, ptr_id, serial, old_surf);
                        }
                        let serial = self.alloc_serial();
                        emit_pointer_enter(out, ptr_id, serial, ev.surface_id, x, y);
                    }
                    emit_pointer_motion(out, ptr_id, time_ms, x, y);
                    emit_pointer_frame(out, ptr_id);
                }
                if !self.pointer_ids.is_empty() {
                    self.pointer_focus = Some(ev.surface_id);
                }
            }
            InputEventKind::PointerButton { button, pressed } => {
                for i in 0..self.pointer_ids.len() {
                    let ptr_id = self.pointer_ids[i];
                    if self.pointer_focus != Some(ev.surface_id) {
                        if let Some(old_surf) = self.pointer_focus {
                            let serial = self.alloc_serial();
                            emit_pointer_leave(out, ptr_id, serial, old_surf);
                        }
                        let enter_serial = self.alloc_serial();
                        emit_pointer_enter(out, ptr_id, enter_serial, ev.surface_id, 0, 0);
                    }
                    let serial = self.alloc_serial();
                    emit_pointer_button(out, ptr_id, serial, time_ms, button, u32::from(pressed));
                    emit_pointer_frame(out, ptr_id);
                }
                if !self.pointer_ids.is_empty() {
                    self.pointer_focus = Some(ev.surface_id);
                }
            }
            InputEventKind::Key { scancode, pressed } => {
                for i in 0..self.keyboard_ids.len() {
                    let kbd_id = self.keyboard_ids[i];
                    if self.keyboard_focus != Some(ev.surface_id) {
                        if let Some(old_surf) = self.keyboard_focus {
                            let serial = self.alloc_serial();
                            emit_keyboard_leave(out, kbd_id, serial, old_surf);
                        }
                        let enter_serial = self.alloc_serial();
                        emit_keyboard_enter(out, kbd_id, enter_serial, ev.surface_id, &[]);
                    }
                    let serial = self.alloc_serial();
                    emit_keyboard_key(out, kbd_id, serial, time_ms, scancode, u32::from(pressed));
                }
                if !self.keyboard_ids.is_empty() {
                    self.keyboard_focus = Some(ev.surface_id);
                }
            }
        }
    }
}

/// Kernel-side Wayland connection state attached to an `AF_UNIX` client socket.
pub struct WaylandConn {
    conn_id: u64,
    rx: Arc<PipeEnd>,
    tx: Arc<PipeEnd>,
    rx_cmsg: CmsgQueue,
    state: SpinLock<WaylandState>,
}

impl WaylandConn {
    pub fn new(rx: Arc<PipeEnd>, tx: Arc<PipeEnd>, rx_cmsg: CmsgQueue) -> Arc<Self> {
        let conn_id = NEXT_CONN_ID.fetch_add(1, Ordering::Relaxed);
        let conn = Arc::new(Self {
            conn_id,
            rx,
            tx,
            rx_cmsg,
            state: SpinLock::new(WaylandState::new(conn_id)),
        });
        CONNECTIONS.lock().insert(conn_id, Arc::downgrade(&conn));
        conn
    }

    fn take_pending_input(&self) -> Vec<PendingInput> {
        let mut events = Vec::new();
        let mut q = PENDING_INPUT.lock();
        let mut i = 0;
        while i < q.len() {
            if q[i].conn_id == self.conn_id {
                if let Some(ev) = q.remove(i) {
                    events.push(ev);
                }
            } else {
                i += 1;
            }
        }
        events
    }

    fn flush_pending_input(&self, p: &Process) {
        let events = self.take_pending_input();
        if events.is_empty() {
            return;
        }
        let out = {
            let mut st = self.state.lock();
            let mut out = Vec::new();
            for ev in events {
                st.emit_input(ev, &mut out);
            }
            out
        };
        if !out.is_empty() && !linux::pipe_poll(&self.tx).2 {
            let _ = linux::pipe_write(p, &self.tx, &out);
        }
    }

    /// Drain incoming Wayland requests + `SCM_RIGHTS` handles from the socket and
    /// write any resulting Wayland event packets back to the client.
    pub fn pump(&self, p: &Process) {
        let mut incoming = Vec::new();
        while linux::pipe_poll(&self.rx).0 {
            match linux::pipe_read(&self.rx, 4096) {
                Ok(chunk) if !chunk.is_empty() => incoming.extend_from_slice(&chunk),
                _ => break,
            }
        }

        let mut cmsgs = Vec::new();
        {
            let mut q = self.rx_cmsg.lock();
            while let Some(batch) = q.pop_front() {
                cmsgs.extend(batch);
            }
        }

        let mut close_surfs = Vec::new();
        {
            let mut q = PENDING_CLOSES.lock();
            let mut i = 0;
            while i < q.len() {
                if q[i].0 == self.conn_id {
                    if let Some((_, sid)) = q.remove(i) {
                        close_surfs.push(sid);
                    }
                } else {
                    i += 1;
                }
            }
        }

        let mut config_reqs = Vec::new();
        {
            let mut q = PENDING_CONFIGURES.lock();
            let mut i = 0;
            while i < q.len() {
                if q[i].conn_id == self.conn_id {
                    if let Some(req) = q.remove(i) {
                        config_reqs.push(req);
                    }
                } else {
                    i += 1;
                }
            }
        }

        let pending_input = self.take_pending_input();

        if incoming.is_empty()
            && cmsgs.is_empty()
            && close_surfs.is_empty()
            && config_reqs.is_empty()
            && pending_input.is_empty()
        {
            return;
        }

        let out = {
            let mut st = self.state.lock();
            st.pending_fds.extend(cmsgs);
            st.rx_buf.extend_from_slice(&incoming);

            let mut out = Vec::new();
            for sid in close_surfs {
                for tl in st.server.toplevels.values() {
                    if tl.surface_id.0 == sid {
                        emit_xdg_toplevel_close(&mut out, tl.id.0);
                    }
                }
            }
            for req in config_reqs {
                let target_tl = st
                    .server
                    .toplevels
                    .values()
                    .find(|tl| tl.surface_id.0 == req.surface_id)
                    .map(|tl| (tl.id, tl.surface_id));
                if let Some((tl_id, surf_id)) = target_tl {
                    if let Some(tl) = st.server.toplevels.get_mut(&tl_id) {
                        if let Ok(serial) = tl.configure_with_states(req.width, req.height, req.states.clone()) {
                            let raw_states = encode_xdg_states(&req.states);
                            emit_xdg_toplevel_configure(&mut out, tl_id.0, req.width as i32, req.height as i32, &raw_states);
                            if let Some(&xdg_surf_id) = st.surface_xdg.get(&surf_id) {
                                emit_xdg_surface_configure(&mut out, xdg_surf_id, serial);
                            }
                        }
                    }
                }
            }
            for ev in pending_input {
                st.emit_input(ev, &mut out);
            }
            let mut consumed = 0usize;
            while st.rx_buf.len() - consumed >= 8 {
                let hdr = &st.rx_buf[consumed..consumed + 8];
                let obj_id = u32::from_le_bytes(hdr[0..4].try_into().unwrap());
                let size_op = u32::from_le_bytes(hdr[4..8].try_into().unwrap());
                let opcode = (size_op & 0xffff) as u16;
                let size = (size_op >> 16) as usize;
                if size < 8 || size % 4 != 0 {
                    emit_display_error(&mut out, obj_id, WL_DISPLAY_ERR_INVALID_METHOD, "malformed header");
                    consumed = st.rx_buf.len();
                    break;
                }
                if st.rx_buf.len() - consumed < size {
                    break;
                }
                let payload = st.rx_buf[consumed + 8..consumed + size].to_vec();
                consumed += size;
                st.handle_packet(obj_id, opcode, &payload, &mut out);
            }
            if consumed > 0 {
                st.rx_buf.drain(..consumed);
            }
            out
        };

        if !out.is_empty() && !linux::pipe_poll(&self.tx).2 {
            let _ = linux::pipe_write(p, &self.tx, &out);
        }
    }
}

impl Drop for WaylandConn {
    fn drop(&mut self) {
        CONNECTIONS.lock().remove(&self.conn_id);
        PENDING_INPUT.lock().retain(|ev| ev.conn_id != self.conn_id);
        PENDING_CONFIGURES.lock().retain(|req| req.conn_id != self.conn_id);
        let mut map = WAYLAND_SURFACES.lock();
        let before = map.len();
        map.retain(|&(cid, _), _| cid != self.conn_id);
        if map.len() != before {
            bump_generation();
        }
    }
}

fn blend_src_over(dst: u32, src: u32) -> u32 {
    let a = (src >> 24) & 0xFF;
    if a == 0xFF {
        return src;
    }
    if a == 0 {
        return dst;
    }
    let inv = 255 - a;
    let r = (((src >> 16) & 0xFF) * a + ((dst >> 16) & 0xFF) * inv + 127) / 255;
    let g = (((src >> 8) & 0xFF) * a + ((dst >> 8) & 0xFF) * inv + 127) / 255;
    let b = ((src & 0xFF) * a + (dst & 0xFF) * inv + 127) / 255;
    0xFF00_0000 | (r << 16) | (g << 8) | b
}

fn read_shm_pixels(h: &Handle, buf: &hkos_kernel::wayland::WlBuffer) -> Option<Vec<u32>> {
    if buf.format != WL_SHM_FORMAT_ARGB8888 && buf.format != WL_SHM_FORMAT_XRGB8888 {
        return None;
    }
    if buf.width == 0 || buf.height == 0 || buf.width > MAX_SURFACE_DIM || buf.height > MAX_SURFACE_DIM {
        return None;
    }
    let w = buf.width as usize;
    let h_px = buf.height as usize;
    let stride = buf.stride as usize;
    let row_bytes = w.checked_mul(4)?;
    if stride < row_bytes {
        return None;
    }
    let Object::File(f) = &h.obj else { return None; };
    let Kind::File(d) = &f.node.kind else { return None; };
    let data = d.lock();
    let bytes = &data.bytes;
    let total_px = w.checked_mul(h_px)?;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(total_px).ok()?;
    let opaque = buf.format == WL_SHM_FORMAT_XRGB8888;
    for y in 0..h_px {
        let row_off = buf.offset.checked_add(y.checked_mul(stride)?)?;
        let row_end = row_off.checked_add(row_bytes)?;
        if row_end > bytes.len() {
            return None;
        }
        let row = bytes.read_range(row_off, row_end);
        for chunk in row.chunks_exact(4) {
            let raw = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            pixels.push(if opaque { 0xFF00_0000 | (raw & 0x00FF_FFFF) } else { raw });
        }
    }
    Some(pixels)
}

fn read_u32(buf: &[u8], off: &mut usize) -> Option<u32> {
    if buf.len().saturating_sub(*off) < 4 {
        return None;
    }
    let v = u32::from_le_bytes(buf[*off..*off + 4].try_into().unwrap());
    *off += 4;
    Some(v)
}

fn read_i32(buf: &[u8], off: &mut usize) -> Option<i32> {
    read_u32(buf, off).map(|v| v as i32)
}

fn read_string(buf: &[u8], off: &mut usize) -> Option<String> {
    let len = read_u32(buf, off)? as usize;
    if len == 0 {
        return Some(String::new());
    }
    let aligned = (len + 3) & !3;
    if buf.len().saturating_sub(*off) < aligned {
        return None;
    }
    let raw = &buf[*off..*off + len - 1];
    *off += aligned;
    core::str::from_utf8(raw).ok().map(String::from)
}

fn push_wl_string(buf: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    let len_with_nul = bytes.len() + 1;
    buf.extend_from_slice(&(len_with_nul as u32).to_le_bytes());
    buf.extend_from_slice(bytes);
    buf.push(0);
    while buf.len() % 4 != 0 {
        buf.push(0);
    }
}

fn push_wl_array(buf: &mut Vec<u8>, data: &[u8]) {
    buf.extend_from_slice(&(data.len() as u32).to_le_bytes());
    buf.extend_from_slice(data);
    while buf.len() % 4 != 0 {
        buf.push(0);
    }
}

fn push_msg(out: &mut Vec<u8>, obj_id: u32, opcode: u16, payload: &[u8]) {
    let total = 8 + payload.len();
    let size_op = ((total as u32) << 16) | (opcode as u32);
    out.extend_from_slice(&obj_id.to_le_bytes());
    out.extend_from_slice(&size_op.to_le_bytes());
    out.extend_from_slice(payload);
}

fn emit_display_error(out: &mut Vec<u8>, obj_id: u32, code: u32, msg: &str) {
    let mut p = Vec::new();
    p.extend_from_slice(&obj_id.to_le_bytes());
    p.extend_from_slice(&code.to_le_bytes());
    push_wl_string(&mut p, msg);
    push_msg(out, WL_DISPLAY_ID, 0, &p);
}

fn emit_delete_id(out: &mut Vec<u8>, id: u32) {
    push_msg(out, WL_DISPLAY_ID, 1, &id.to_le_bytes());
}

fn emit_callback_done(out: &mut Vec<u8>, cb_id: u32, callback_data: u32) {
    push_msg(out, cb_id, 0, &callback_data.to_le_bytes());
}

fn emit_registry_global(out: &mut Vec<u8>, reg_id: u32, name: u32, iface: &str, version: u32) {
    let mut p = Vec::new();
    p.extend_from_slice(&name.to_le_bytes());
    push_wl_string(&mut p, iface);
    p.extend_from_slice(&version.to_le_bytes());
    push_msg(out, reg_id, 0, &p);
}

fn emit_shm_format(out: &mut Vec<u8>, shm_id: u32, format: u32) {
    push_msg(out, shm_id, 0, &format.to_le_bytes());
}

fn emit_buffer_release(out: &mut Vec<u8>, buf_id: u32) {
    push_msg(out, buf_id, 0, &[]);
}

fn emit_xdg_ping(out: &mut Vec<u8>, wm_base_id: u32, serial: u32) {
    push_msg(out, wm_base_id, 0, &serial.to_le_bytes());
}

fn emit_xdg_surface_configure(out: &mut Vec<u8>, xdg_surf_id: u32, serial: u32) {
    push_msg(out, xdg_surf_id, 0, &serial.to_le_bytes());
}

fn emit_xdg_toplevel_configure(out: &mut Vec<u8>, tl_id: u32, width: i32, height: i32, states: &[u8]) {
    let mut p = Vec::new();
    p.extend_from_slice(&width.to_le_bytes());
    p.extend_from_slice(&height.to_le_bytes());
    push_wl_array(&mut p, states);
    push_msg(out, tl_id, 0, &p);
}

fn emit_xdg_toplevel_close(out: &mut Vec<u8>, tl_id: u32) {
    push_msg(out, tl_id, 1, &[]);
}

fn emit_xdg_decoration_configure(out: &mut Vec<u8>, dec_id: u32, mode: DecorationMode) {
    push_msg(out, dec_id, 0, &mode.to_wire().to_le_bytes());
}

fn encode_xdg_states(states: &[XdgToplevelState]) -> Vec<u8> {
    let mut out = Vec::with_capacity(states.len() * 4);
    for &st in states {
        out.extend_from_slice(&st.to_wire().to_le_bytes());
    }
    out
}

fn emit_seat_capabilities(out: &mut Vec<u8>, seat_id: u32, caps: u32) {
    push_msg(out, seat_id, 0, &caps.to_le_bytes());
}

fn emit_seat_name(out: &mut Vec<u8>, seat_id: u32, name: &str) {
    let mut p = Vec::new();
    push_wl_string(&mut p, name);
    push_msg(out, seat_id, 1, &p);
}

fn emit_pointer_enter(out: &mut Vec<u8>, ptr_id: u32, serial: u32, surface_id: u32, x: i32, y: i32) {
    let mut p = Vec::new();
    p.extend_from_slice(&serial.to_le_bytes());
    p.extend_from_slice(&surface_id.to_le_bytes());
    p.extend_from_slice(&(x << 8).to_le_bytes());
    p.extend_from_slice(&(y << 8).to_le_bytes());
    push_msg(out, ptr_id, 0, &p);
}

fn emit_pointer_leave(out: &mut Vec<u8>, ptr_id: u32, serial: u32, surface_id: u32) {
    let mut p = Vec::new();
    p.extend_from_slice(&serial.to_le_bytes());
    p.extend_from_slice(&surface_id.to_le_bytes());
    push_msg(out, ptr_id, 1, &p);
}

fn emit_pointer_motion(out: &mut Vec<u8>, ptr_id: u32, time: u32, x: i32, y: i32) {
    let mut p = Vec::new();
    p.extend_from_slice(&time.to_le_bytes());
    p.extend_from_slice(&(x << 8).to_le_bytes());
    p.extend_from_slice(&(y << 8).to_le_bytes());
    push_msg(out, ptr_id, 2, &p);
}

fn emit_pointer_button(out: &mut Vec<u8>, ptr_id: u32, serial: u32, time: u32, button: u32, state: u32) {
    let mut p = Vec::new();
    p.extend_from_slice(&serial.to_le_bytes());
    p.extend_from_slice(&time.to_le_bytes());
    p.extend_from_slice(&button.to_le_bytes());
    p.extend_from_slice(&state.to_le_bytes());
    push_msg(out, ptr_id, 3, &p);
}

fn emit_pointer_frame(out: &mut Vec<u8>, ptr_id: u32) {
    push_msg(out, ptr_id, 5, &[]);
}

fn emit_keyboard_enter(out: &mut Vec<u8>, kbd_id: u32, serial: u32, surface_id: u32, keys: &[u8]) {
    let mut p = Vec::new();
    p.extend_from_slice(&serial.to_le_bytes());
    p.extend_from_slice(&surface_id.to_le_bytes());
    push_wl_array(&mut p, keys);
    push_msg(out, kbd_id, 1, &p);
}

fn emit_keyboard_leave(out: &mut Vec<u8>, kbd_id: u32, serial: u32, surface_id: u32) {
    let mut p = Vec::new();
    p.extend_from_slice(&serial.to_le_bytes());
    p.extend_from_slice(&surface_id.to_le_bytes());
    push_msg(out, kbd_id, 2, &p);
}

fn emit_keyboard_key(out: &mut Vec<u8>, kbd_id: u32, serial: u32, time: u32, key: u32, state: u32) {
    let mut p = Vec::new();
    p.extend_from_slice(&serial.to_le_bytes());
    p.extend_from_slice(&time.to_le_bytes());
    p.extend_from_slice(&key.to_le_bytes());
    p.extend_from_slice(&state.to_le_bytes());
    push_msg(out, kbd_id, 3, &p);
}
