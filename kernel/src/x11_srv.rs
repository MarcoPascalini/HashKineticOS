// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kernel X11 wire-protocol server attached to `/tmp/.X11-unix/X0` (`HKUX-02-12-E02`).
//!
//! Mirrors `wayland_srv.rs`: wires `hkos_kernel::x11::X11ClientState` to AF_UNIX stream
//! sockets in `linux_net.rs`, maintaining bounded `X11_SURFACES` for `ui/desktop.rs`
//! and forwarding keyboard/pointer events with leak-free teardown on destroy/disconnect.

use crate::linux::{self, PipeEnd};
use crate::process::Process;
use crate::sync::SpinLock;
use alloc::{
    collections::{BTreeMap, VecDeque},
    string::String,
    sync::{Arc, Weak},
    vec::Vec,
};
use core::sync::atomic::{AtomicU64, Ordering};
use hkos_kernel::x11::{
    encode_button_event, encode_client_message, encode_key_event, X11ClientState,
    ATOM_WM_DELETE_WINDOW, ATOM_WM_PROTOCOLS,
};

pub const X11_SOCKET_PATH: &str = "/tmp/.X11-unix/X0";
pub const X11_ABSTRACT_SOCKET_PATH: &str = "@/tmp/.X11-unix/X0";

const MAX_PENDING_INPUT: usize = 256;
const MAX_RX_BUFFER: usize = 2 << 20;

/// Bumped whenever an X11 window is mapped, painted, resized, retitled, closed, or disconnected.
pub static GENERATION: AtomicU64 = AtomicU64::new(0);
static NEXT_CONN_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct X11SurfaceInfo {
    pub conn_id: u64,
    pub window_id: u32,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub generation: u64,
}

pub struct X11SurfaceEntry {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
    pub generation: u64,
}

#[derive(Clone, Copy, Debug)]
enum X11InputKind {
    Key { keycode: u8, pressed: bool },
    Button { button: u8, pressed: bool, x: i16, y: i16 },
    CloseRequest,
}

#[derive(Clone, Copy, Debug)]
struct PendingX11Input {
    conn_id: u64,
    window_id: u32,
    kind: X11InputKind,
}

pub static X11_SURFACES: SpinLock<BTreeMap<(u64, u32), X11SurfaceEntry>> =
    SpinLock::new(BTreeMap::new());
static PENDING_INPUT: SpinLock<VecDeque<PendingX11Input>> = SpinLock::new(VecDeque::new());
static CONNECTIONS: SpinLock<BTreeMap<u64, Weak<X11Conn>>> = SpinLock::new(BTreeMap::new());

fn bump_generation() -> u64 {
    GENERATION.fetch_add(1, Ordering::Relaxed).wrapping_add(1)
}

pub fn is_x11_socket_path(name: &str) -> bool {
    name == X11_SOCKET_PATH || name == X11_ABSTRACT_SOCKET_PATH
}

pub fn snapshot_surfaces() -> Vec<X11SurfaceInfo> {
    X11_SURFACES
        .lock()
        .iter()
        .map(|(&(conn_id, window_id), e)| X11SurfaceInfo {
            conn_id,
            window_id,
            title: e.title.clone(),
            width: e.width,
            height: e.height,
            generation: e.generation,
        })
        .collect()
}

pub fn surface_pixels<F: FnOnce(&[u32], u32, u32)>(conn_id: u64, window_id: u32, f: F) -> bool {
    let map = X11_SURFACES.lock();
    let Some(entry) = map.get(&(conn_id, window_id)) else {
        return false;
    };
    let expected = (entry.width as usize).saturating_mul(entry.height as usize);
    if entry.width == 0 || entry.height == 0 || entry.pixels.len() < expected {
        return false;
    }
    f(&entry.pixels[..expected], entry.width, entry.height);
    true
}

fn enqueue_input(conn_id: u64, window_id: u32, kind: X11InputKind) {
    {
        let mut q = PENDING_INPUT.lock();
        if q.len() >= MAX_PENDING_INPUT {
            q.pop_front();
        }
        q.push_back(PendingX11Input { conn_id, window_id, kind });
    }
    if let Some(conn) = CONNECTIONS.lock().get(&conn_id).and_then(Weak::upgrade) {
        if !linux::pipe_poll(&conn.tx).2 && linux::pipe_poll(&conn.tx).1 {
            conn.flush_pending_input();
        }
    }
}

pub fn pointer_position(conn_id:u64,window_id:u32,x:i32,y:i32,ox:i32,oy:i32) {
    let conn=CONNECTIONS.lock().get(&conn_id).and_then(Weak::upgrade);
    if let Some(c)=conn {
        let mut inner=c.inner.lock();
        inner.state.pointer=(x as i16,y as i16);
        if let Some(w)=inner.state.windows.get_mut(&window_id) {
            if w.parent==hkos_kernel::x11::X11_ROOT_WINDOW {w.x=ox as i16;w.y=oy as i16;}
        }
    }
}

pub fn send_key(conn_id: u64, window_id: u32, evdev_scancode: u32, pressed: bool) {
    let x11_keycode = evdev_scancode.saturating_add(8).min(255) as u8;
    enqueue_input(conn_id, window_id, X11InputKind::Key { keycode: x11_keycode, pressed });
}

pub fn send_pointer_button(conn_id: u64, window_id: u32, button: u8, pressed: bool, x: i32, y: i32) {
    enqueue_input(
        conn_id,
        window_id,
        X11InputKind::Button {
            button,
            pressed,
            x: x.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
            y: y.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
        },
    );
}

pub fn close_surface(conn_id: u64, window_id: u32) {
    enqueue_input(conn_id, window_id, X11InputKind::CloseRequest);
    if X11_SURFACES.lock().remove(&(conn_id, window_id)).is_some() {
        bump_generation();
    }
}

struct X11ConnInner {
    state: X11ClientState,
    rx_buf: Vec<u8>,
}

pub struct X11Conn {
    conn_id: u64,
    rx: Arc<PipeEnd>,
    tx: Arc<PipeEnd>,
    inner: SpinLock<X11ConnInner>,
}

impl X11Conn {
    pub fn new(rx: Arc<PipeEnd>, tx: Arc<PipeEnd>) -> Arc<Self> {
        let conn_id = NEXT_CONN_ID.fetch_add(1, Ordering::Relaxed);
        crate::kprintln!("HKOS_X11_CONNECT id={}",conn_id);
        let conn = Arc::new(Self {
            conn_id,
            rx,
            tx,
            inner: SpinLock::new(X11ConnInner {
                state: {
                    let mut state=X11ClientState::new(conn_id,1280,800);
                    state.bitmap_font=Some(&font8x8::legacy::BASIC_LEGACY);
                    state
                },
                rx_buf: Vec::new(),
            }),
        });
        CONNECTIONS.lock().insert(conn_id, Arc::downgrade(&conn));
        conn
    }

    fn take_pending_input(&self) -> Vec<PendingX11Input> {
        let mut out = Vec::new();
        let mut q = PENDING_INPUT.lock();
        let mut i = 0;
        while i < q.len() {
            if q[i].conn_id == self.conn_id {
                if let Some(ev) = q.remove(i) {
                    out.push(ev);
                }
            } else {
                i += 1;
            }
        }
        out
    }

    fn flush_pending_input(&self) {
        let events = self.take_pending_input();
        if events.is_empty() {
            return;
        }
        let seq = self.inner.lock().state.seq;
        let now = crate::time::uptime_ms() as u32;
        let mut wire = Vec::with_capacity(events.len() * 32);
        for ev in events {
            match ev.kind {
                X11InputKind::Key { keycode, pressed } => {
                    let inner = self.inner.lock();
                    let state = &inner.state;
                    let (id,x,y) = state.keyboard_target(ev.window_id,pressed);
                    let mut event = encode_key_event(pressed,seq,keycode,now,id,x,y);
                    event[20..22].copy_from_slice(&state.pointer.0.to_le_bytes());
                    event[22..24].copy_from_slice(&state.pointer.1.to_le_bytes());
                    wire.extend_from_slice(&event);
                }
                X11InputKind::Button { button, pressed, x, y } => {
                    let inner = self.inner.lock();
                    let state = &inner.state;
                    let (id,cx,cy) = state.input_target(ev.window_id,x,y,if pressed {4} else {8});
                    let mut event=encode_button_event(pressed,seq,button,now,id,cx,cy);
                    if let Some(w)=state.windows.get(&ev.window_id) {
                        event[20..22].copy_from_slice(&w.x.wrapping_add(x).to_le_bytes());
                        event[22..24].copy_from_slice(&w.y.wrapping_add(y).to_le_bytes());
                    }
                    wire.extend_from_slice(&event);
                }
                X11InputKind::CloseRequest => {
                    wire.extend_from_slice(&encode_client_message(
                        seq,
                        ev.window_id,
                        ATOM_WM_PROTOCOLS,
                        [ATOM_WM_DELETE_WINDOW, now, 0, 0, 0],
                    ));
                }
            }
        }
        if !wire.is_empty() {
            let _ = linux::pipe_try_write(&self.tx, &wire);
        }
    }

    pub fn pump(&self, p: &Process) {
        let mut incoming = Vec::new();
        while linux::pipe_poll(&self.rx).0 {
            match linux::pipe_read(&self.rx, 65536) {
                Ok(chunk) if !chunk.is_empty() => {
                    if incoming.len().saturating_add(chunk.len()) <= MAX_RX_BUFFER {
                        incoming.extend_from_slice(&chunk);
                    }
                }
                _ => break,
            }
        }

        let (reply, dirty, mapped_snapshot) = {
            let mut g = self.inner.lock();
            if g.rx_buf.len().saturating_add(incoming.len()) <= MAX_RX_BUFFER {
                g.rx_buf.extend_from_slice(&incoming);
            }
            let X11ConnInner { state, rx_buf } = &mut *g;
            state.server_time_ms = crate::time::uptime_ms() as u32;
            let (out, dirty) = state.process_bytes(rx_buf);
            #[cfg(debug_assertions)]
            if let Some((opcode,seq))=state.unhandled.take() {
                if seq<512 {crate::kprintln!("HKOS_X11_UNHANDLED op={} seq={}",opcode,seq);}
            }
            let snap = if dirty {
                let mut v = Vec::new();
                for (&wid, win) in &state.windows {
                    if let Some(pixels)=state.composite(wid) {
                        v.push((wid, win.title.clone(), win.width as u32, win.height as u32, pixels));
                    }
                }
                Some(v)
            } else {
                None
            };
            (out, dirty, snap)
        };

        if let Some(snap) = mapped_snapshot {
            let gen = bump_generation();
            let mut map = X11_SURFACES.lock();
            map.retain(|&(cid, wid), _| cid != self.conn_id || snap.iter().any(|s| s.0 == wid));
            for (wid, title, width, height, pixels) in snap {
                map.insert(
                    (self.conn_id, wid),
                    X11SurfaceEntry { title, width, height, pixels, generation: gen },
                );
            }
        } else if dirty {
            bump_generation();
        }

        if !reply.is_empty() {
            let _ = linux::pipe_write(p, &self.tx, &reply);
        }
        self.flush_pending_input();
    }
}

impl Drop for X11Conn {
    fn drop(&mut self) {
        CONNECTIONS.lock().remove(&self.conn_id);
        PENDING_INPUT.lock().retain(|ev| ev.conn_id != self.conn_id);
        let mut map = X11_SURFACES.lock();
        let before = map.len();
        map.retain(|&(cid, _), _| cid != self.conn_id);
        if map.len() != before {
            bump_generation();
        }
    }
}
