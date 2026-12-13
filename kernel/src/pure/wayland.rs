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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WlError {
    InvalidObject,
    InvalidBounds,
    Overflow,
    InvalidSerial,
    AlreadyMapped,
    NotFound,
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
        if rect.width > 0 && rect.height > 0 {
            self.pending_damage.push(rect);
        }
    }

    pub fn commit(&mut self) {
        self.committed_buffer = self.pending_buffer;
        self.committed_damage.clear();
        self.committed_damage.append(&mut self.pending_damage);
        self.commit_count = self.commit_count.saturating_add(1);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XdgToplevel {
    pub id: WlObjectId,
    pub surface_id: WlObjectId,
    pub title: String,
    pub app_id: String,
    pub width: u32,
    pub height: u32,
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

    pub fn configure(&mut self, width: u32, height: u32) -> Result<u32, WlError> {
        let serial = self.next_serial;
        self.next_serial = self.next_serial.checked_add(1).ok_or(WlError::Overflow)?;
        self.width = width;
        self.height = height;
        self.pending_serial = Some(serial);
        Ok(serial)
    }

    pub fn ack_configure(&mut self, serial: u32) -> Result<(), WlError> {
        match self.pending_serial {
            Some(expected) if expected == serial => {
                self.acked_serial = Some(serial);
                self.pending_serial = None;
                Ok(())
            }
            _ => Err(WlError::InvalidSerial),
        }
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

#[derive(Debug, Clone)]
pub struct WlServer {
    next_id: u32,
    pub objects: BTreeMap<WlObjectId, WlInterface>,
    pub pools: BTreeMap<WlObjectId, WlShmPool>,
    pub buffers: BTreeMap<WlObjectId, WlBuffer>,
    pub surfaces: BTreeMap<WlObjectId, WlSurface>,
    pub toplevels: BTreeMap<WlObjectId, XdgToplevel>,
    pub seat: WlSeat,
}

impl WlServer {
    pub fn new() -> Self {
        let mut objects = BTreeMap::new();
        objects.insert(WlObjectId(1), WlInterface::Compositor);
        objects.insert(WlObjectId(2), WlInterface::Shm);
        objects.insert(WlObjectId(3), WlInterface::XdgWmBase);
        objects.insert(WlObjectId(4), WlInterface::Seat);
        Self {
            next_id: 5,
            objects,
            pools: BTreeMap::new(),
            buffers: BTreeMap::new(),
            surfaces: BTreeMap::new(),
            toplevels: BTreeMap::new(),
            seat: WlSeat::new(WlObjectId(4), 256),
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
}
