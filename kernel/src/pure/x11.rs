// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Clean-room X11 core wire-protocol engine (`HKUX-02-12-E02`).
//!
//! Pure `#![no_std]` + `alloc` logic with zero `unsafe` and bounded resource allocations.
//! Supports little-endian X11R6 setup handshake (`0x6c`), resource IDs, core window/GC/image/atom
//! opcodes, and 32-byte X11 wire event encoders.
extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

pub const X11_BYTE_ORDER_LE: u8 = 0x6c;
pub const X11_ROOT_WINDOW: u32 = 1;
pub const X11_ROOT_VISUAL: u32 = 0x21;
pub const X11_DEFAULT_COLORMAP: u32 = 0x20;
pub const X11_RESOURCE_ID_MASK: u32 = 0x001F_FFFF;

pub const MAX_WINDOW_DIM: u16 = 2048;
pub const MAX_WINDOWS_PER_CLIENT: usize = 32;
pub const MAX_GCS_PER_CLIENT: usize = 64;
pub const MAX_ATOMS: usize = 256;

// Core X11 request opcodes
pub const OP_CREATE_WINDOW: u8 = 1;
pub const OP_CHANGE_WINDOW_ATTRIBUTES: u8 = 2;
pub const OP_DESTROY_WINDOW: u8 = 4;
pub const OP_MAP_WINDOW: u8 = 8;
pub const OP_UNMAP_WINDOW: u8 = 10;
pub const OP_CONFIGURE_WINDOW: u8 = 12;
pub const OP_GET_GEOMETRY: u8 = 14;
pub const OP_INTERN_ATOM: u8 = 16;
pub const OP_CHANGE_PROPERTY: u8 = 18;
pub const OP_SET_INPUT_FOCUS: u8 = 42;
pub const OP_GET_INPUT_FOCUS: u8 = 43;
pub const OP_CREATE_GC: u8 = 55;
pub const OP_FREE_GC: u8 = 60;
pub const OP_PUT_IMAGE: u8 = 72;

// Core X11 event codes
pub const EV_KEY_PRESS: u8 = 2;
pub const EV_KEY_RELEASE: u8 = 3;
pub const EV_BUTTON_PRESS: u8 = 4;
pub const EV_BUTTON_RELEASE: u8 = 5;
pub const EV_EXPOSE: u8 = 12;
pub const EV_DESTROY_NOTIFY: u8 = 17;
pub const EV_MAP_NOTIFY: u8 = 19;
pub const EV_CONFIGURE_NOTIFY: u8 = 22;
pub const EV_CLIENT_MESSAGE: u8 = 33;

// Predefined atoms
pub const ATOM_STRING: u32 = 31;
pub const ATOM_WM_NAME: u32 = 39;
pub const ATOM_UTF8_STRING: u32 = 256;
pub const ATOM_NET_WM_NAME: u32 = 257;
pub const ATOM_WM_PROTOCOLS: u32 = 258;
pub const ATOM_WM_DELETE_WINDOW: u32 = 259;

// Image format
pub const IMAGE_FORMAT_ZPIXMAP: u8 = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct X11Window {
    pub id: u32,
    pub parent: u32,
    pub x: i16,
    pub y: i16,
    pub width: u16,
    pub height: u16,
    pub depth: u8,
    pub mapped: bool,
    pub event_mask: u32,
    pub bg_pixel: u32,
    pub title: String,
    pub pixels: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct X11Gc {
    pub id: u32,
    pub drawable: u32,
    pub fg: u32,
    pub bg: u32,
}

#[derive(Clone, Debug)]
pub struct X11ClientState {
    pub server_time_ms: u32,
    pub pointer: (i16,i16),
    pub handshake_done: bool,
    pub seq: u16,
    pub bitmap_font:Option<&'static [[u8;8];128]>,
    fonts:BTreeMap<u32,u32>,
    colormaps: BTreeMap<u32,u32>,
    pub unhandled: Option<(u8,u16)>,
    pub resource_id_base: u32,
    pub screen_w: u16,
    pub screen_h: u16,
    pub windows: BTreeMap<u32, X11Window>,
    pixmaps: BTreeMap<u32,X11Window>,
    pub gcs: BTreeMap<u32, X11Gc>,
    pub atoms: BTreeMap<String, u32>,
    properties: BTreeMap<(u32,u32),(u32,u8,Vec<u8>)>,
    selections: BTreeMap<u32,u32>,
    root_event_mask: u32,
    next_atom: u32,
    pub focus_window: u32,
}

impl X11ClientState {
    pub fn new(conn_id: u64, screen_w: u16, screen_h: u16) -> Self {
        let mut atoms = BTreeMap::new();
        atoms.insert(String::from("STRING"), ATOM_STRING);
        atoms.insert(String::from("WM_NAME"), ATOM_WM_NAME);
        atoms.insert(String::from("UTF8_STRING"), ATOM_UTF8_STRING);
        atoms.insert(String::from("_NET_WM_NAME"), ATOM_NET_WM_NAME);
        atoms.insert(String::from("WM_PROTOCOLS"), ATOM_WM_PROTOCOLS);
        atoms.insert(String::from("WM_DELETE_WINDOW"), ATOM_WM_DELETE_WINDOW);
        let base = (((conn_id as u32) & 0xFF).max(1)) << 21;
        Self {
            pointer:(0,0),
            handshake_done: false,
            seq: 0,
            bitmap_font:None, fonts:BTreeMap::new(), colormaps:BTreeMap::new(),
            unhandled: None,
            resource_id_base: base,
            screen_w: screen_w.max(320),
            screen_h: screen_h.max(200),
            windows: BTreeMap::new(),
            pixmaps:BTreeMap::new(),
            gcs: BTreeMap::new(),
            atoms,
            properties: BTreeMap::new(),
            selections: BTreeMap::new(),
            root_event_mask: 0,
            server_time_ms: 0,
            next_atom: 260,
            focus_window: X11_ROOT_WINDOW,
        }
    }

    pub fn intern_atom(&mut self, name: &str, only_if_exists: bool) -> u32 {
        if let Some(&id) = self.atoms.get(name) {
            return id;
        }
        if only_if_exists || self.atoms.len() >= MAX_ATOMS || name.is_empty() || name.len() > 128 {
            return 0;
        }
        let id = self.next_atom;
        self.next_atom = self.next_atom.saturating_add(1);
        self.atoms.insert(String::from(name), id);
        id
    }

    fn tooltip(&self,id:u32)->bool {
        let Some(&key)=self.atoms.get("_NET_WM_WINDOW_TYPE") else{return false;};
        let Some(&kind)=self.atoms.get("_NET_WM_WINDOW_TYPE_TOOLTIP") else{return false;};
        self.properties.get(&(id,key)).is_some_and(|(_,format,data)|
            *format==32 && data.chunks_exact(4).any(|v|get_u32(v,0)==kind))
    }

    // Descend in reverse paint order, respecting each parent clip. Events
    // propagate up to the nearest ancestor selecting the requested mask.
    pub fn input_target(&self, top: u32, x: i16, y: i16, mask: u32) -> (u32,i16,i16) {
        let mut target = (top,x,y);
        let (mut id, mut px, mut py) = (top,x as i32,y as i32);
        for _ in 0..self.windows.len() {
            let Some(w) = self.windows.get(&id) else { break };
            if !w.mapped || px < 0 || py < 0 || px >= w.width as i32 || py >= w.height as i32 { break; }
            if w.event_mask & mask != 0 { target = (id,px as i16,py as i16); }
            let Some(child) = self.windows.values().rev().find(|c| {
                let (dx,dy) = (px-c.x as i32, py-c.y as i32);
                c.parent == id && c.mapped && dx >= 0 && dy >= 0 &&
                    dx < c.width as i32 && dy < c.height as i32
            }) else { break };
            id = child.id;
            px -= child.x as i32;
            py -= child.y as i32;
        }
        target
    }

    pub fn keyboard_target(&self, top: u32, pressed: bool) -> (u32,i16,i16) {
        let Some(w) = self.windows.get(&top) else { return (top,0,0) };
        let (rx,ry) = self.pointer;
        let mut id = self.focus_window;
        for _ in 0..self.windows.len() {
            if id == top { break; }
            let Some(child) = self.windows.get(&id).filter(|c| c.mapped) else { break };
            if child.parent == top {
                if let Some((x,y)) = self.origin(self.focus_window) {
                    return (self.focus_window,rx.wrapping_sub(x as i16),ry.wrapping_sub(y as i16));
                }
                break;
            }
            id = child.parent;
        }
        self.input_target(top,rx.wrapping_sub(w.x),ry.wrapping_sub(w.y),if pressed {1} else {2})
    }

    /// Composite mapped descendants within the clipping rectangle of every parent.
    pub fn composite(&self, root:u32) -> Option<Vec<u32>> {
        let top=self.windows.get(&root)?;
        if !top.mapped || top.parent!=X11_ROOT_WINDOW || self.tooltip(root) {return None;}
        let mut pixels=top.pixels.clone();
        let stride=top.width as usize;
        let mut pending=vec![(root,0i32,0i32,0,0,top.width as i32,top.height as i32)];
        // Tooltip coordinates are root-relative. Draw them above the underlying
        // client without registering another focusable desktop application.
        for tip in self.windows.values().filter(|w|w.mapped && w.parent==X11_ROOT_WINDOW && self.tooltip(w.id)) {
            let x=tip.x as i32-top.x as i32;
            let y=tip.y as i32-top.y as i32;
            let r=(x+tip.width as i32).min(top.width as i32);
            let b=(y+tip.height as i32).min(top.height as i32);
            if r>x.max(0) && b>y.max(0) {
                pending.insert(0,(tip.id,x,y,x.max(0),y.max(0),r,b));
            }
        }
        while let Some((id,x,y,left,up,right,bottom))=pending.pop(){
            let w=self.windows.get(&id)?;
            if id!=root {
                for row in up..bottom {
                    let dst=row as usize*stride+left as usize;
                    let src=(row-y) as usize*w.width as usize+(left-x) as usize;
                    let length=(right-left) as usize;
                    pixels.get_mut(dst..dst+length)?.copy_from_slice(w.pixels.get(src..src+length)?);
                }
            }
            for child in self.windows.values().rev().filter(|v| v.mapped && v.parent==id && v.id!=root) {
                let (cx,cy)=(x+child.x as i32,y+child.y as i32);
                let (l,t,r,b)=(left.max(cx),up.max(cy),right.min(cx+child.width as i32),bottom.min(cy+child.height as i32));
                if l<r && t<b {pending.push((child.id,cx,cy,l,t,r,b));}
            }
        }
        Some(pixels)
    }

    pub fn process_bytes(&mut self, rx_buf: &mut Vec<u8>) -> (Vec<u8>, bool) {
        let mut out = Vec::new();
        let mut dirty = false;

        if !self.handshake_done {
            if rx_buf.len() < 12 {
                return (out, false);
            }
            let byte_order = rx_buf[0];
            let proto_len = u16::from_le_bytes([rx_buf[6], rx_buf[7]]) as usize;
            let data_len = u16::from_le_bytes([rx_buf[8], rx_buf[9]]) as usize;
            let total = 12usize
                .saturating_add(pad4(proto_len))
                .saturating_add(pad4(data_len));
            if rx_buf.len() < total {
                return (out, false);
            }
            rx_buf.drain(..total);
            if byte_order != X11_BYTE_ORDER_LE {
                out.extend_from_slice(&encode_setup_failed("Only little-endian X11 supported"));
                return (out, false);
            }
            self.handshake_done = true;
            out.extend_from_slice(&encode_setup_success(
                self.resource_id_base,
                self.screen_w,
                self.screen_h,
            ));
        }

        while rx_buf.len() >= 4 {
            let opcode = rx_buf[0];
            let detail = rx_buf[1];
            let len_words = u16::from_le_bytes([rx_buf[2], rx_buf[3]]) as usize;
            if len_words == 0 {
                // Reject zero-length malformed request by draining header.
                rx_buf.drain(..4);
                continue;
            }
            let total_bytes = len_words * 4;
            if rx_buf.len() < total_bytes {
                break;
            }
            let req: Vec<u8> = rx_buf.drain(..total_bytes).collect();
            self.seq = self.seq.wrapping_add(1);
            let seq = self.seq;
            if self.handle_request(opcode, detail, &req, seq, &mut out) {
                dirty = true;
            }
        }

        (out, dirty)
    }

    fn origin(&self, mut id:u32)->Option<(i32,i32)> {
        let (mut x,mut y)=(0i32,0i32);
        // Bound traversal even for malformed cyclic window trees.
        for _ in 0..=self.windows.len() {
            if id==X11_ROOT_WINDOW {return Some((x,y));}
            let w=self.windows.get(&id)?;
            x=x.checked_add(w.x as i32)?;
            y=y.checked_add(w.y as i32)?;
            id=w.parent;
        }
        None
    }

    fn handle_request(
        &mut self,
        opcode: u8,
        detail: u8,
        req: &[u8],
        seq: u16,
        out: &mut Vec<u8>,
    ) -> bool {
        match opcode {
            // Clients synchronously probe extensions before creating their first
            // window. This server currently exposes only the core protocol.
            98 | 99 => {
                let mut packet = [0u8; 32];
                packet[2..4].copy_from_slice(&seq.to_le_bytes());
                let valid = if opcode == 98 {
                    req.len() >= 8 && req.len() == 8 + pad4(get_u16(req, 4) as usize)
                } else { req.len() == 4 };
                if valid {
                    packet[0] = 1; // QueryExtension.present = false or ListExtensions.count = 0
                } else {
                    packet[1] = 16; // BadLength
                    packet[10] = opcode;
                }
                out.extend_from_slice(&packet);
                false
            }
            17 => {
                let mut reply = [0u8; 32];
                reply[2..4].copy_from_slice(&seq.to_le_bytes());
                if req.len() != 8 {
                    reply[1] = 16;
                    reply[10] = opcode;
                    out.extend_from_slice(&reply);
                    return false;
                }
                let id = get_u32(req, 4);
                if let Some((name,_)) = self.atoms.iter().find(|(_, value)| **value == id) {
                    reply[0] = 1;
                    reply[4..8].copy_from_slice(&((pad4(name.len())/4) as u32).to_le_bytes());
                    reply[8..10].copy_from_slice(&(name.len() as u16).to_le_bytes());
                    out.extend_from_slice(&reply);
                    out.extend_from_slice(name.as_bytes());
                    out.resize(out.len() + pad4(name.len()) - name.len(), 0);
                } else {
                    reply[1] = 5; // BadAtom
                    reply[4..8].copy_from_slice(&id.to_le_bytes());
                    reply[10] = opcode;
                    out.extend_from_slice(&reply);
                }
                false
            }
            OP_CREATE_WINDOW => {
                if req.len() < 32 {
                    return false;
                }
                let depth = if detail == 0 { 24 } else { detail };
                let wid = get_u32(req, 4);
                let parent = get_u32(req, 8);
                if self.windows.contains_key(&wid) || wid==X11_ROOT_WINDOW || self.pixmaps.contains_key(&wid) {return false;}
                if parent==X11_ROOT_WINDOW && self.windows.values().filter(|w|w.parent==parent).count()>=MAX_WINDOWS_PER_CLIENT {return false;}
                if parent!=X11_ROOT_WINDOW && !self.windows.contains_key(&parent) {return false;}
                let x = get_i16(req, 12);
                let y = get_i16(req, 14);
                let width = get_u16(req, 16).clamp(1, MAX_WINDOW_DIM);
                let height = get_u16(req, 18).clamp(1, MAX_WINDOW_DIM);
                let value_mask = get_u32(req, 28);
                let mut bg_pixel = 0u32;
                let mut event_mask = 0u32;
                parse_window_attrs(value_mask, &req[32..], &mut bg_pixel, &mut event_mask);
                let count = (width as usize).saturating_mul(height as usize);
                // Child widgets share a storage budget instead of consuming desktop slots.
                let used:usize=self.windows.values().map(|w|w.pixels.len()+64).sum();
                if used+count+64>MAX_WINDOWS_PER_CLIENT*(MAX_WINDOW_DIM as usize).pow(2) {return false;}
                let mut pixels=Vec::new();
                if pixels.try_reserve_exact(count).is_err(){return false;}
                pixels.resize(count,bg_pixel | 0xFF00_0000);
                self.windows.insert(
                    wid,
                    X11Window {
                        id: wid,
                        parent,
                        x,
                        y,
                        width,
                        height,
                        depth,
                        mapped: false,
                        event_mask,
                        bg_pixel,
                        title: String::new(),
                        pixels,
                    },
                );
                false
            }
            OP_CHANGE_WINDOW_ATTRIBUTES => {
                if req.len() < 12 {
                    return false;
                }
                let wid = get_u32(req, 4);
                let value_mask = get_u32(req, 8);
                if let Some(w) = self.windows.get_mut(&wid) {
                    parse_window_attrs(value_mask, &req[12..], &mut w.bg_pixel, &mut w.event_mask);
                } else if wid==X11_ROOT_WINDOW {
                    parse_window_attrs(value_mask,&req[12..],&mut 0,&mut self.root_event_mask);
                }
                false
            }
            9 | 11 if req.len()==8 => {
                let parent=get_u32(req,4);
                let mut changed=false;
                for child in self.windows.values_mut().filter(|w|w.parent==parent) {
                    if child.mapped==(opcode==9) {continue;}
                    child.mapped=opcode==9;
                    mapped_events(child,seq,out);
                    changed=true;
                }
                changed
            }
            OP_MAP_WINDOW => {
                if req.len() < 8 {
                    return false;
                }
                let wid = get_u32(req, 4);
                if let Some(w) = self.windows.get_mut(&wid) {
                    if w.mapped {return false;}
                    w.mapped = true;
                    mapped_events(w,seq,out);
                    if w.parent == X11_ROOT_WINDOW && !self.tooltip(wid) {self.focus_window = wid;}
                    return true;
                }
                false
            }
            OP_UNMAP_WINDOW => {
                if req.len() < 8 {
                    return false;
                }
                let wid = get_u32(req, 4);
                if let Some(w) = self.windows.get_mut(&wid) {
                    if !w.mapped {return false;}
                    w.mapped = false;
                    mapped_events(w,seq,out);
                    return true;
                }
                false
            }
            OP_CONFIGURE_WINDOW => {
                if req.len() < 12 {
                    return false;
                }
                let wid = get_u32(req, 4);
                let mask = get_u16(req, 8);
                let mut off = 12usize;
                if let Some(w) = self.windows.get_mut(&wid) {
                    let old_w = w.width;
                    let old_h = w.height;
                    if mask & 0x0001 != 0 && off + 4 <= req.len() {
                        w.x = get_u32(req, off) as i16;
                        off += 4;
                    }
                    if mask & 0x0002 != 0 && off + 4 <= req.len() {
                        w.y = get_u32(req, off) as i16;
                        off += 4;
                    }
                    if mask & 0x0004 != 0 && off + 4 <= req.len() {
                        w.width = (get_u32(req, off) as u16).clamp(1, MAX_WINDOW_DIM);
                        off += 4;
                    }
                    if mask & 0x0008 != 0 && off + 4 <= req.len() {
                        w.height = (get_u32(req, off) as u16).clamp(1, MAX_WINDOW_DIM);
                    }
                    if w.width != old_w || w.height != old_h {
                        let nw = w.width as usize;
                        let nh = w.height as usize;
                        let mut new_px = vec![w.bg_pixel | 0xFF00_0000; nw.saturating_mul(nh)];
                        let copy_w = (old_w as usize).min(nw);
                        let copy_h = (old_h as usize).min(nh);
                        for row in 0..copy_h {
                            let src_start = row * (old_w as usize);
                            let dst_start = row * nw;
                            if src_start + copy_w <= w.pixels.len() && dst_start + copy_w <= new_px.len() {
                                new_px[dst_start..dst_start + copy_w]
                                    .copy_from_slice(&w.pixels[src_start..src_start + copy_w]);
                            }
                        }
                        w.pixels = new_px;
                    }
                    out.extend_from_slice(&encode_configure_notify(seq, wid, w.x, w.y, w.width, w.height));
                    return w.mapped;
                }
                false
            }
            OP_DESTROY_WINDOW => {
                if req.len() < 8 {
                    return false;
                }
                let wid = get_u32(req, 4);
                if self.windows.remove(&wid).is_some() {
                    self.selections.retain(|_,owner| *owner != wid);
                    self.properties.retain(|(owner,_),_| *owner != wid);
                    if self.focus_window == wid {
                        self.focus_window = X11_ROOT_WINDOW;
                    }
                    out.extend_from_slice(&encode_destroy_notify(seq, wid));
                    return true;
                }
                false
            }
            3 | 15 if req.len()==8 => {
                let id=get_u32(req,4);
                let mut reply=[0u8;44];
                reply[2..4].copy_from_slice(&seq.to_le_bytes());
                let (parent,mask,mapped)=if id==X11_ROOT_WINDOW {
                    (0,self.root_event_mask,true)
                } else if let Some(win)=self.windows.get(&id) {
                    (win.parent,win.event_mask,win.mapped)
                } else {
                    reply[1]=3;
                    reply[4..8].copy_from_slice(&id.to_le_bytes());
                    reply[10]=opcode;
                    out.extend_from_slice(&reply[..32]);
                    return false;
                };
                reply[0]=1;
                if opcode==3 {
                    reply[4]=3;
                    reply[8..12].copy_from_slice(&X11_ROOT_VISUAL.to_le_bytes());
                    reply[12]=1; // InputOutput
                    reply[15]=1; // NorthWestGravity
                    reply[16..20].fill(255);
                    reply[25]=1;
                    reply[26]=if !mapped {0} else if parent==0 || parent==X11_ROOT_WINDOW ||
                        self.windows.get(&parent).is_some_and(|p|p.mapped) {2} else {1};
                    reply[28..32].copy_from_slice(&X11_DEFAULT_COLORMAP.to_le_bytes());
                    reply[32..36].copy_from_slice(&mask.to_le_bytes());
                    reply[36..40].copy_from_slice(&mask.to_le_bytes());
                    out.extend_from_slice(&reply);
                } else {
                    let start=out.len();
                    reply[8..12].copy_from_slice(&X11_ROOT_WINDOW.to_le_bytes());
                    reply[12..16].copy_from_slice(&parent.to_le_bytes());
                    out.extend_from_slice(&reply[..32]);
                    for child in self.windows.values().filter(|w|w.parent==id).take(u16::MAX as usize) {
                        out.extend_from_slice(&child.id.to_le_bytes());
                    }
                    let n=((out.len()-start-32)/4) as u16;
                    out[start+4..start+6].copy_from_slice(&n.to_le_bytes());
                    out[start+16..start+18].copy_from_slice(&n.to_le_bytes());
                }
                false
            }
            OP_GET_GEOMETRY => {
                let mut error = |code: u8, value: u32| {
                    let mut packet = [0u8; 32];
                    packet[1] = code;
                    packet[2..4].copy_from_slice(&seq.to_le_bytes());
                    packet[4..8].copy_from_slice(&value.to_le_bytes());
                    packet[10] = opcode;
                    out.extend_from_slice(&packet);
                    false
                };
                if req.len() != 8 { return error(16, 0); } // BadLength
                let drawable = get_u32(req, 4);
                let (depth, x, y, w, h) = if drawable == X11_ROOT_WINDOW {
                    (24, 0i16, 0i16, self.screen_w, self.screen_h)
                } else if let Some(win) = self.windows.get(&drawable) {
                    (win.depth, win.x, win.y, win.width, win.height)
                } else if let Some(pix) = self.pixmaps.get(&drawable) {
                    (pix.depth, 0, 0, pix.width, pix.height)
                } else {
                    return error(9, drawable); // BadDrawable
                };
                let mut rep = [0u8; 32];
                rep[0] = 1; // Reply
                rep[1] = depth;
                rep[2..4].copy_from_slice(&seq.to_le_bytes());
                rep[8..12].copy_from_slice(&X11_ROOT_WINDOW.to_le_bytes());
                rep[12..14].copy_from_slice(&x.to_le_bytes());
                rep[14..16].copy_from_slice(&y.to_le_bytes());
                rep[16..18].copy_from_slice(&w.to_le_bytes());
                rep[18..20].copy_from_slice(&h.to_le_bytes());
                out.extend_from_slice(&rep);
                false
            }
            OP_INTERN_ATOM => {
                if req.len() < 8 {
                    return false;
                }
                let only_if_exists = detail != 0;
                let name_len = get_u16(req, 4) as usize;
                let atom = if 8 + name_len <= req.len() {
                    let s = core::str::from_utf8(&req[8..8 + name_len]).unwrap_or("");
                    self.intern_atom(s, only_if_exists)
                } else {
                    0
                };
                let mut rep = [0u8; 32];
                rep[0] = 1;
                rep[2..4].copy_from_slice(&seq.to_le_bytes());
                rep[8..12].copy_from_slice(&atom.to_le_bytes());
                out.extend_from_slice(&rep);
                false
            }
            // Core selection ownership within this connection.
            22 if req.len()==16 => {
                let owner=get_u32(req,4);
                let selection=get_u32(req,8);
                if owner==0 {
                    self.selections.remove(&selection);
                } else if owner==X11_ROOT_WINDOW || self.windows.contains_key(&owner) {
                    self.selections.insert(selection,owner);
                } else {
                    let mut error=[0u8;32];
                    error[1]=3;
                    error[2..4].copy_from_slice(&seq.to_le_bytes());
                    error[4..8].copy_from_slice(&owner.to_le_bytes());
                    error[10]=opcode;
                    out.extend_from_slice(&error);
                }
                false
            }
            23 if req.len()==8 => {
                let owner=self.selections.get(&get_u32(req,4)).copied().unwrap_or(0);
                let mut reply=[0u8;32];
                reply[0]=1;
                reply[2..4].copy_from_slice(&seq.to_le_bytes());
                reply[8..12].copy_from_slice(&owner.to_le_bytes());
                out.extend_from_slice(&reply);
                false
            }
            OP_CHANGE_PROPERTY | 19 | 20 => {
                let mut packet = [0u8;32];
                packet[2..4].copy_from_slice(&seq.to_le_bytes());
                let mut error = |code: u8, value: u32| {
                    let mut e = [0u8;32];
                    e[2..4].copy_from_slice(&seq.to_le_bytes());
                    e[1] = code;
                    e[4..8].copy_from_slice(&value.to_le_bytes());
                    e[10] = opcode;
                    out.extend_from_slice(&e);
                    false
                };
                if req.len() < if opcode==19 {12} else {24} {return error(16,0);}
                let wid=get_u32(req,4);
                if wid!=X11_ROOT_WINDOW && !self.windows.contains_key(&wid) {return error(3,wid);}
                let prop=get_u32(req,8);
                let key=(wid,prop);
                if prop==0 {return error(5,prop);}
                if opcode==19 {
                    if self.properties.remove(&key).is_none() { return false; }
                } else if opcode==20 {
                    let requested=get_u32(req,12);
                    let mut remove=false;
                    packet[0]=1;
                    if let Some((kind,format,data))=self.properties.get(&key) {
                        let matched=requested==0 || requested==*kind;
                        let start=if matched {get_u32(req,16) as usize*4} else {0};
                        if start>data.len(){return error(2,get_u32(req,16));}
                        let len=if matched {(get_u32(req,20) as usize*4).min(data.len()-start)} else {0};
                        let remaining=data.len()-start-len;
                        packet[1]=*format;
                        packet[4..8].copy_from_slice(&((pad4(len)/4) as u32).to_le_bytes());
                        packet[8..12].copy_from_slice(&kind.to_le_bytes());
                        packet[12..16].copy_from_slice(&(remaining as u32).to_le_bytes());
                        packet[16..20].copy_from_slice(&((len/(*format as usize/8)) as u32).to_le_bytes());
                        out.extend_from_slice(&packet);
                        out.extend_from_slice(&data[start..start+len]);
                        out.resize(out.len()+pad4(len)-len,0);
                        remove=matched && remaining==0 && detail!=0;
                    } else {out.extend_from_slice(&packet);}
                    if !remove {return false;}
                    self.properties.remove(&key);
                } else {
                    let kind=get_u32(req,12);
                    let format=req[16];
                    if !matches!(format,8|16|32) || detail>2 {return error(2,format as u32);}
                    let len=get_u32(req,20) as usize*(format as usize/8);
                    if 24+pad4(len)!=req.len() {return error(16,0);}
                    let raw=&req[24..24+len];
                    let total:usize=self.properties.values().map(|(_,_,d)|d.len()+64).sum();
                    let old=self.properties.get(&key);
                    let credit=if detail==0 {old.map_or(0,|v| v.2.len())} else {0};
                    if total-credit+len+64>16*1024*1024 {return error(11,0);}
                    let mut value=raw.to_vec();
                    if detail!=0 {
                        if let Some((ty,bits,existing))=old {
                            if *ty!=kind || *bits!=format {return error(8,prop);}
                            if detail==1 {value.extend_from_slice(existing);}
                            else {value=existing.clone(); value.extend_from_slice(raw);}
                        }
                    }
                    self.properties.insert(key,(kind,format,value));
                }
                // Clients use PropertyNotify on unmapped helper windows to
                // obtain a server timestamp. Even zero-length changes count.
                let mask = if wid == X11_ROOT_WINDOW { self.root_event_mask }
                    else { self.windows.get(&wid).map_or(0, |w| w.event_mask) };
                if mask & (1 << 22) != 0 {
                    let mut event = [0u8;32];
                    event[0] = 28;
                    event[2..4].copy_from_slice(&seq.to_le_bytes());
                    event[4..8].copy_from_slice(&wid.to_le_bytes());
                    event[8..12].copy_from_slice(&prop.to_le_bytes());
                    event[12..16].copy_from_slice(&self.server_time_ms.to_le_bytes());
                    event[16] = (opcode != OP_CHANGE_PROPERTY) as u8;
                    out.extend_from_slice(&event);
                }
                if matches!(prop,ATOM_WM_NAME|ATOM_NET_WM_NAME) {
                    if let Some(w)=self.windows.get_mut(&wid) {
                        let title=self.properties.get(&(wid,ATOM_NET_WM_NAME)).or_else(||self.properties.get(&(wid,ATOM_WM_NAME)));
                        w.title=title.filter(|v|v.1==8).map(|v|String::from_utf8_lossy(&v.2[..v.2.len().min(128)]).into_owned()).unwrap_or_default();
                        return w.mapped;
                    }
                }
                false
            }
            40 if req.len()==16 => {
                let src=get_u32(req,4);
                let dst=get_u32(req,8);
                let mut reply=[0u8;32];
                reply[2..4].copy_from_slice(&seq.to_le_bytes());
                let origins=(self.origin(src),self.origin(dst));
                if let (Some((sx,sy)),Some((dx,dy)))=origins {
                    let x=sx as i64-dx as i64+get_i16(req,12) as i64;
                    let y=sy as i64-dy as i64+get_i16(req,14) as i64;
                    reply[0]=1;
                    reply[1]=1; // single screen
                    if let Some(child)=self.windows.values().rev().find(|c|c.mapped && c.parent==dst &&
                        (0..c.width as i64).contains(&(x-c.x as i64)) &&
                        (0..c.height as i64).contains(&(y-c.y as i64))) {
                        reply[8..12].copy_from_slice(&child.id.to_le_bytes());
                    }
                    reply[12..14].copy_from_slice(&(x as i16).to_le_bytes());
                    reply[14..16].copy_from_slice(&(y as i16).to_le_bytes());
                } else {
                    reply[1]=3;
                    let bad=if origins.0.is_none(){src}else{dst};
                    reply[4..8].copy_from_slice(&bad.to_le_bytes());
                    reply[10]=opcode;
                }
                out.extend_from_slice(&reply);
                false
            }
            38 if req.len()==8 => {
                let wid=get_u32(req,4);
                let mut reply=[0u8;32];
                reply[2..4].copy_from_slice(&seq.to_le_bytes());
                let (x,y)=self.pointer;
                let origin=self.origin(wid);
                if let Some((ox,oy))=origin {
                    reply[0]=1; reply[1]=1;
                    reply[8..12].copy_from_slice(&X11_ROOT_WINDOW.to_le_bytes());
                    let local=(x.wrapping_sub(ox as i16),y.wrapping_sub(oy as i16));
                    if let Some(child)=self.windows.values().rev().find(|c|c.mapped && c.parent==wid &&
                        (0..c.width as i32).contains(&(local.0 as i32-c.x as i32)) &&
                        (0..c.height as i32).contains(&(local.1 as i32-c.y as i32))) {
                        reply[12..16].copy_from_slice(&child.id.to_le_bytes());
                    }
                    for (dst,value) in reply[16..24].chunks_exact_mut(2).zip([x,y,local.0,local.1]){
                        dst.copy_from_slice(&value.to_le_bytes());
                    }
                } else {
                    reply[1]=3; reply[10]=opcode;
                    reply[4..8].copy_from_slice(&wid.to_le_bytes());
                }
                out.extend_from_slice(&reply);
                false
            }
            OP_SET_INPUT_FOCUS => {
                if req.len() >= 12 {
                    self.focus_window = get_u32(req, 4);
                }
                false
            }
            OP_GET_INPUT_FOCUS => {
                let mut rep = [0u8; 32];
                rep[0] = 1;
                rep[1] = 1; // RevertToPointerRoot
                rep[2..4].copy_from_slice(&seq.to_le_bytes());
                rep[8..12].copy_from_slice(&self.focus_window.to_le_bytes());
                out.extend_from_slice(&rep);
                false
            }
            78 if req.len() == 16 => { // CreateColormap for the advertised TrueColor visual
                let id = get_u32(req,4);
                let window = get_u32(req,8);
                let visual = get_u32(req,12);
                let error = if window != X11_ROOT_WINDOW && !self.windows.contains_key(&window) {
                    Some((3,window))
                } else if visual != X11_ROOT_VISUAL || detail != 0 {
                    Some((8,visual))
                } else if id == 0 || id == X11_DEFAULT_COLORMAP || id == X11_ROOT_WINDOW ||
                    self.windows.contains_key(&id) || self.pixmaps.contains_key(&id) ||
                    self.gcs.contains_key(&id) || self.colormaps.contains_key(&id) {
                    Some((14,id))
                } else { None };
                if let Some((code,value)) = error {
                    let mut packet = [0u8;32];
                    packet[1] = code;
                    packet[2..4].copy_from_slice(&seq.to_le_bytes());
                    packet[4..8].copy_from_slice(&value.to_le_bytes());
                    packet[10] = opcode;
                    out.extend_from_slice(&packet);
                } else {
                    self.colormaps.insert(id,visual);
                }
                false
            }
            79 if req.len() == 8 => {
                let id = get_u32(req,4);
                if id != X11_DEFAULT_COLORMAP && self.colormaps.remove(&id).is_none() {
                    let mut error = [0u8;32];
                    error[1] = 12;
                    error[2..4].copy_from_slice(&seq.to_le_bytes());
                    error[4..8].copy_from_slice(&id.to_le_bytes());
                    error[10] = opcode;
                    out.extend_from_slice(&error);
                }
                false
            }
            25 if req.len() == 44 => { // SendEvent within this connection
                let mut dst = get_u32(req,4);
                let mask = get_u32(req,8);
                if dst == 0 {
                    let (x,y) = self.pointer;
                    dst = self.windows.values().rev().find(|w| w.mapped && w.parent == X11_ROOT_WINDOW &&
                        (0..w.width as i32).contains(&(x as i32 - w.x as i32)) &&
                        (0..w.height as i32).contains(&(y as i32 - w.y as i32)))
                        .map_or(X11_ROOT_WINDOW,|w| w.id);
                } else if dst == 1 {
                    dst = self.focus_window;
                }
                for _ in 0..=self.windows.len() {
                    let (selected,parent) = if dst == X11_ROOT_WINDOW {
                        (self.root_event_mask,0)
                    } else if let Some(w) = self.windows.get(&dst) {
                        (w.event_mask,w.parent)
                    } else { break };
                    if mask == 0 || selected & mask != 0 {
                        let mut event = [0u8;32];
                        event.copy_from_slice(&req[12..44]);
                        let kind = event[0] & 0x7f;
                        if !(2..=34).contains(&kind) { self.unhandled = Some((opcode,seq)); break; }
                        event[0] |= 0x80;
                        if kind != 11 { event[2..4].copy_from_slice(&seq.to_le_bytes()); }
                        out.extend_from_slice(&event);
                        break;
                    }
                    if detail == 0 || parent == 0 { break; }
                    dst = parent;
                }
                false
            }
            84 | 85 | 91 | 92 => {
                let mut reply=[0u8;32];
                reply[2..4].copy_from_slice(&seq.to_le_bytes());
                let rgb=|pixel:u32| [(pixel>>16) as u8,(pixel>>8) as u8,pixel as u8];
                let write_rgb=|dst:&mut [u8],color:[u8;3]|{
                    for (dst,c) in dst.chunks_exact_mut(2).zip(color){dst.fill(c);}
                };
                if req.len()<8 || (opcode==84 && req.len()!=16) || (matches!(opcode,85|92) && req.len()<12) {
                    reply[1]=16;
                } else if get_u32(req,4)!=X11_DEFAULT_COLORMAP && !self.colormaps.contains_key(&get_u32(req,4)) {
                    reply[1]=12;
                    reply[4..8].copy_from_slice(&req[4..8]);
                } else if opcode==91 {
                    let count=(req.len()-8)/4;
                    reply[0]=1;
                    reply[4..8].copy_from_slice(&((count*2) as u32).to_le_bytes());
                    reply[8..10].copy_from_slice(&(count as u16).to_le_bytes());
                    out.extend_from_slice(&reply);
                    for pixel in req[8..].chunks_exact(4){
                        let mut record=[0;8];
                        write_rgb(&mut record,rgb(get_u32(pixel,0)));
                        out.extend_from_slice(&record);
                    }
                    return false;
                } else {
                    let color=if opcode==84 {Some([req[9],req[11],req[13]])}else{
                        let n=get_u16(req,8) as usize;
                        let name=req.get(12..12+n).unwrap_or_default().to_ascii_lowercase();
                        match name.as_slice(){
                            b"white"=>Some([255;3]),b"black"=>Some([0;3]),
                            b"red"=>Some([255,0,0]),b"green"=>Some([0,255,0]),b"blue"=>Some([0,0,255]),
                            b"yellow"=>Some([255,255,0]),b"gray"|b"grey"=>Some([190;3]),_=>None
                        }
                    };
                    if let Some([r,g,b])=color {
                        reply[0]=1;
                        let pixel=[b,g,r,0];
                        if opcode==84 {
                            write_rgb(&mut reply[8..14],[r,g,b]);
                            reply[16..20].copy_from_slice(&pixel);
                        }else{
                            let at=if opcode==85 {reply[8..12].copy_from_slice(&pixel);12}else{8};
                            write_rgb(&mut reply[at..at+6],[r,g,b]);
                            write_rgb(&mut reply[at+6..at+12],[r,g,b]);
                        }
                    } else {reply[1]=15;}
                }
                if reply[0]==0 {reply[10]=opcode;}
                out.extend_from_slice(&reply);
                false
            }
            // The desktop console font is a fixed 8x16 cell with a 12 px baseline.
            45 if req.len()>=12 => {
                let id=get_u32(req,4);
                let len=get_u16(req,8) as usize;
                if self.bitmap_font.is_some() && self.fonts.len()<MAX_GCS_PER_CLIENT && len>0 && len<=req.len()-12 {
                    let atom=self.intern_atom("fixed",false);
                    self.fonts.insert(id,atom);
                } else {
                    let mut e=[0u8;32];e[1]=15;e[10]=opcode;
                    e[2..4].copy_from_slice(&seq.to_le_bytes());out.extend_from_slice(&e);
                }
                false
            }
            46 if req.len()==8 => {self.fonts.remove(&get_u32(req,4));false}
            47 | 48 if req.len()>=8 => {
                let id=get_u32(req,4);
                let mut packet=[0u8;60];
                packet[2..4].copy_from_slice(&seq.to_le_bytes());
                if !self.fonts.contains_key(&id) && !self.gcs.contains_key(&id) {
                    packet[1]=7;
                    packet[4..8].copy_from_slice(&id.to_le_bytes());
                    packet[10]=opcode;
                    out.extend_from_slice(&packet[..32]);
                    return false;
                }
                packet[0]=1;
                if opcode==47 {
                    packet[4]=7;
                    for start in [8,24] {
                        packet[start+2]=8;
                        packet[start+4]=8;
                        packet[start+6]=12;
                        packet[start+8]=4;
                    }
                    packet[40]=32;packet[42]=126;packet[44]=b'?';
                    packet[51]=1;packet[52]=12;packet[54]=4;
                    out.extend_from_slice(&packet);
                } else {
                    let chars=((req.len()-8)/2).saturating_sub((detail!=0) as usize);
                    let width=(chars as i32*8).to_le_bytes();
                    packet[8]=12;packet[10]=4;packet[12]=12;packet[14]=4;
                    packet[16..20].copy_from_slice(&width);
                    packet[24..28].copy_from_slice(&width);
                    out.extend_from_slice(&packet[..32]);
                }
                false
            }
            49 if req.len()>=8 => {
                let n=get_u16(req,6) as usize;
                let mut reply=[0u8;32];reply[0]=1;
                reply[2..4].copy_from_slice(&seq.to_le_bytes());
                let pattern=req.get(8..8+n).unwrap_or_default();
                if self.bitmap_font.is_some() && get_u16(req,4)>0 &&
                    (pattern==b"*" || pattern.eq_ignore_ascii_case(b"fixed") || pattern==b"*fixed*") {
                    reply[4]=2;reply[8]=1;
                    out.extend_from_slice(&reply);
                    out.extend_from_slice(b"\x05fixed\0\0");
                } else {out.extend_from_slice(&reply);}
                false
            }
            74..=77 if req.len()>=16 => {
                let Some(font)=self.bitmap_font else{return false;};
                let Some(gc)=self.gcs.get(&get_u32(req,8)) else{return false;};
                let id=get_u32(req,4);
                let Some(draw)=self.windows.get_mut(&id).or_else(||self.pixmaps.get_mut(&id)) else{return false;};
                let mut x=get_i16(req,12) as i32;
                let y=get_i16(req,14) as i32-12;
                let step=if opcode&1==1 {2}else{1};
                let mut pos=16;
                while pos<req.len() {
                    let count=if opcode>=76 {detail as usize} else {
                        if pos+2>req.len(){break;}
                        if req[pos]==255 {pos+=5;continue;}
                        let n=req[pos] as usize;
                        x+=req[pos+1] as i8 as i32;
                        pos+=2;n
                    };
                    let Some(run)=req.get(pos..pos+count*step) else{break;};
                    for ch in run.chunks_exact(step) {
                        let code=if step==2 {u16::from_be_bytes([ch[0],ch[1]])}else{ch[0] as u16};
                        let glyph=&font[if (32..=126).contains(&code){code as usize}else{63}];
                        for py in y.max(0)..(y+16).min(draw.height as i32) {
                            let bits=glyph[(py-y) as usize/2];
                            for px in x.max(0)..(x+8).min(draw.width as i32) {
                                let color=if bits&(1<<(px-x))!=0 {gc.fg} else if opcode>=76 {gc.bg} else {continue};
                                draw.pixels[py as usize*draw.width as usize+px as usize]=color|0xff000000;
                            }
                        }
                        x+=8;
                    }
                    if opcode>=76 {break;}
                    pos+=count*step;
                }
                draw.mapped
            }
            53 if req.len()==16 => {
                let id=get_u32(req,4);
                let width=get_u16(req,12);
                let height=get_u16(req,14);
                let count=width as usize*height as usize;
                let used:usize=self.pixmaps.values().map(|p|p.pixels.len()).sum();
                if id==0 || id==X11_ROOT_WINDOW || self.windows.contains_key(&id) || self.pixmaps.contains_key(&id)
                    || !matches!(detail,1|24|32) || count==0 || width>MAX_WINDOW_DIM || height>MAX_WINDOW_DIM ||
                    self.pixmaps.len()>=MAX_WINDOWS_PER_CLIENT || used+count>(MAX_WINDOW_DIM as usize).pow(2) {
                    self.unhandled=Some((opcode,seq));
                    return false;
                }
                let mut pixels=Vec::new();
                if pixels.try_reserve_exact(count).is_err(){return false;}
                pixels.resize(count,0xff000000);
                self.pixmaps.insert(id,X11Window{id,parent:0,x:0,y:0,width,height,depth:detail,mapped:false,
                    event_mask:0,bg_pixel:0,title:String::new(),pixels});
                false
            }
            54 if req.len()==8 => {self.pixmaps.remove(&get_u32(req,4));false}
            62 | 63 | 73 if req.len()==match opcode {62=>28,63=>32,_=>20} => {
                let id=get_u32(req,4);
                let src=self.windows.get(&id).or_else(||self.pixmaps.get(&id));
                let offset=if opcode==73 {8}else{16};
                let x=get_i16(req,offset) as i32;
                let y=get_i16(req,offset+2) as i32;
                let w=get_u16(req,offset+if opcode==73 {4}else{8}) as i32;
                let h=get_u16(req,offset+if opcode==73 {6}else{10}) as i32;
                if opcode==73 {
                    let mut reply=[0u8;32];
                    reply[2..4].copy_from_slice(&seq.to_le_bytes());
                    if let Some(draw)=src.filter(|d|detail==IMAGE_FORMAT_ZPIXMAP && x>=0 && y>=0 &&
                        w>0 && h>0 && x+w<=d.width as i32 && y+h<=d.height as i32) {
                        reply[0]=1;
                        reply[1]=draw.depth;
                        let words = if draw.depth == 1 { (w + 31) / 32 } else { w };
                        reply[4..8].copy_from_slice(&(words*h).to_le_bytes());
                        if self.windows.contains_key(&id){reply[8..12].copy_from_slice(&X11_ROOT_VISUAL.to_le_bytes());}
                        out.extend_from_slice(&reply);
                        let mask=get_u32(req,16) & if draw.depth==24 {0xffffff}else{u32::MAX};
                        for row in y..y+h {
                            if draw.depth == 1 {
                                let start = (row * draw.width as i32 + x) as usize;
                                for chunk in draw.pixels[start..start+w as usize].chunks(32) {
                                    let mut bits = 0u32;
                                    for (i, px) in chunk.iter().enumerate() {
                                        bits |= (px & mask & 1) << i;
                                    }
                                    out.extend_from_slice(&bits.to_le_bytes());
                                }
                                continue;
                            }
                            let start=(row*draw.width as i32+x) as usize;
                            for px in &draw.pixels[start..start+w as usize] {out.extend_from_slice(&(px&mask).to_le_bytes());}
                        }
                    } else {
                        reply[1]=if src.is_none(){9}else{8};
                        reply[4..8].copy_from_slice(&id.to_le_bytes());
                        reply[10]=opcode;
                        out.extend_from_slice(&reply);
                    }
                    return false;
                }
                let Some(src)=src else{return false;};
                let dst=get_u32(req,8);
                let Some(dest)=self.windows.get(&dst).or_else(||self.pixmaps.get(&dst)) else{return false;};
                let plane = if opcode == 63 {
                    let bit = get_u32(req, 28);
                    if !bit.is_power_of_two() || bit.trailing_zeros() >= src.depth as u32 { return false; }
                    let Some(gc) = self.gcs.get(&get_u32(req,12)) else { return false };
                    Some((bit, gc.fg, gc.bg))
                } else {
                    if src.depth != dest.depth { return false; }
                    None
                };
                let dx=get_i16(req,20) as i32;
                let dy=get_i16(req,22) as i32;
                let left=0.max(-x).max(-dx);
                let top=0.max(-y).max(-dy);
                let right=w.min(src.width as i32-x).min(dest.width as i32-dx);
                let bottom=h.min(src.height as i32-y).min(dest.height as i32-dy);
                if right<=left || bottom<=top {return false;}
                let n=(right-left) as usize;
                let mut data=Vec::new();
                if data.try_reserve_exact(n*(bottom-top) as usize).is_err(){return false;}
                for row in top..bottom {
                    let start=((row+y)*src.width as i32+x+left) as usize;
                    data.extend_from_slice(&src.pixels[start..start+n]);
                }
                let Some(dest)=self.windows.get_mut(&dst).or_else(||self.pixmaps.get_mut(&dst)) else{return false;};
                for (row,line) in (top..bottom).zip(data.chunks_exact(n)) {
                    let start=((row+dy)*dest.width as i32+dx+left) as usize;
                    if let Some((bit, fg, bg)) = plane {
                        for (pixel, source) in dest.pixels[start..start+n].iter_mut().zip(line) {
                            *pixel = 0xff000000 | if source & bit != 0 { fg } else { bg };
                        }
                    } else {
                        dest.pixels[start..start+n].copy_from_slice(line);
                    }
                }
                dest.mapped
            }
            OP_CREATE_GC | 56 => {
                let start=if opcode==56 {12}else{16};
                if req.len()<start {return false;}
                let cid=get_u32(req,4);
                let mask=get_u32(req,start-4);
                if req.len()!=start+mask.count_ones() as usize*4 {return false;}
                if opcode==OP_CREATE_GC && self.gcs.len()<MAX_GCS_PER_CLIENT {
                    self.gcs.insert(cid,X11Gc{id:cid,drawable:get_u32(req,8),fg:0,bg:1});
                }
                if let Some(gc)=self.gcs.get_mut(&cid){
                    for bit in [4u32,8] {
                        if mask&bit==0 {continue;}
                        let pixel=get_u32(req,start+4*(mask&(bit-1)).count_ones() as usize)&0xffffff;
                        if bit==4 {gc.fg=pixel;}else{gc.bg=pixel;}
                    }
                }
                false
            }
            61 if req.len()==16 => {
                let Some(w)=self.windows.get_mut(&get_u32(req,4)) else{return false;};
                let x=get_i16(req,8) as i32;
                let y=get_i16(req,10) as i32;
                let width=get_u16(req,12) as i32;
                let height=get_u16(req,14) as i32;
                let r=if width==0 {w.width as i32}else{(x+width).min(w.width as i32)};
                let b=if height==0 {w.height as i32}else{(y+height).min(w.height as i32)};
                if r<=x.max(0) || b<=y.max(0) {return false;}
                for row in y.max(0)..b {
                    let start=row as usize*w.width as usize;
                    w.pixels[start+x.max(0) as usize..start+r as usize].fill(w.bg_pixel|0xff000000);
                }
                if detail!=0 && w.mapped && w.event_mask&(1<<15)!=0 {
                    out.extend_from_slice(&encode_expose(seq,w.id,x.max(0) as u16,y.max(0) as u16,
                        (r-x.max(0)) as u16,(b-y.max(0)) as u16));
                }
                w.mapped
            }
            64..=67 if req.len()>=12 => {
                let Some(gc)=self.gcs.get(&get_u32(req,8)) else{return false;};
                let id=get_u32(req,4);
                let Some(w)=self.windows.get_mut(&id).or_else(||self.pixmaps.get_mut(&id)) else{return false;};
                let color=gc.fg|0xff000000;
                let mut prev=None;
                for data in req[12..].chunks_exact(if opcode>=66 {8}else{4}) {
                    let mut a=(get_i16(data,0) as i32,get_i16(data,2) as i32);
                    if opcode<=65 {
                        if let Some(last)=prev {
                            let (lx,ly):(i32,i32)=last;
                            if detail==1 {a=(lx+a.0,ly+a.1);}
                            if opcode==65 {draw_segment(w,last,a,color);}
                        }
                        if opcode==64 {draw_segment(w,a,a,color);}
                        prev=Some(a);
                    } else if opcode==66 {
                        draw_segment(w,a,(get_i16(data,4) as i32,get_i16(data,6) as i32),color);
                    } else {
                        let b=(a.0+get_u16(data,4) as i32,a.1+get_u16(data,6) as i32);
                        for (start,end) in [(a,(a.0,b.1)),(a,(b.0,a.1)),(b,(a.0,b.1)),(b,(b.0,a.1))] {
                            draw_segment(w,start,end,color);
                        }
                    }
                }
                w.mapped
            }
            69 if req.len() >= 28 && req[12] <= 2 && req[13] <= 1 => {
                let Some(gc) = self.gcs.get(&get_u32(req, 8)) else { return false };
                let id = get_u32(req, 4);
                let Some(w) = self.windows.get_mut(&id).or_else(|| self.pixmaps.get_mut(&id))
                    else { return false };
                fill_polygon(w, &req[16..], req[13] == 1, gc.fg | 0xff000000);
                w.mapped
            }
            70 | 71 if req.len()>=12 => {
                let Some(gc)=self.gcs.get(&get_u32(req,8)) else{return false;};
                let Some(win)=self.windows.get_mut(&get_u32(req,4)).or_else(||self.pixmaps.get_mut(&get_u32(req,4))) else{return false;};
                let mut changed=false;
                for item in req[12..].chunks_exact(if opcode==71 {12}else{8}) {
                    let x=get_u16(item,0) as i16 as i64;
                    let y=get_u16(item,2) as i16 as i64;
                    let w=get_u16(item,4) as i64;
                    let h=get_u16(item,6) as i64;
                    if opcode==71 && (get_u16(item,10) as i16 as i32).abs()<360*64 {continue;}
                    for py in y.max(0)..(y+h).min(win.height as i64) {
                        for px in x.max(0)..(x+w).min(win.width as i64) {
                            if opcode==71 {
                                let dx=((2*(px-x)+1-w)*h) as i128;
                                let dy=((2*(py-y)+1-h)*w) as i128;
                                if dx*dx+dy*dy>(w*h) as i128*(w*h) as i128 {continue;}
                            }
                            win.pixels[py as usize*win.width as usize+px as usize]=gc.fg|0xff000000;
                            changed=true;
                        }
                    }
                }
                changed && win.mapped
            }
            OP_FREE_GC => {
                if req.len() >= 8 {
                    let cid = get_u32(req, 4);
                    self.gcs.remove(&cid);
                }
                false
            }
            OP_PUT_IMAGE if req.len() >= 24 && req[21] == 1 && detail <= 2 => {
                let id = get_u32(req, 4);
                let Some(gc) = self.gcs.get(&get_u32(req, 8)) else { return false };
                let Some(dst) = self.windows.get_mut(&id).or_else(|| self.pixmaps.get_mut(&id))
                    else { return false };
                let pad = req[20] as usize;
                if pad >= 32 || (detail == 2 && pad != 0) || (detail != 0 && dst.depth != 1) {
                    return false;
                }
                let width = get_u16(req, 12) as usize;
                let height = get_u16(req, 14) as usize;
                let stride = (pad + width).div_ceil(32) * 4;
                if width == 0 || height == 0 || req.len() != 24 + stride * height { return false; }
                let x = get_i16(req, 16) as i32;
                let y = get_i16(req, 18) as i32;
                for row in y.max(0)..(y + height as i32).min(dst.height as i32) {
                    let base = 24 + (row - y) as usize * stride;
                    for col in x.max(0)..(x + width as i32).min(dst.width as i32) {
                        let bit = pad + (col - x) as usize;
                        let value = (req[base + bit / 8] >> (bit % 8)) & 1;
                        let color = if detail != 0 { value as u32 }
                            else if value != 0 { gc.fg } else { gc.bg };
                        dst.pixels[row as usize * dst.width as usize + col as usize] = 0xff000000 | color;
                    }
                }
                dst.mapped
            }
            OP_PUT_IMAGE => {
                if req.len() < 24 || detail != IMAGE_FORMAT_ZPIXMAP {
                    return false;
                }
                let wid = get_u32(req, 4);
                let w = get_u16(req, 12) as usize;
                let h = get_u16(req, 14) as usize;
                let dst_x = get_i16(req, 16) as isize;
                let dst_y = get_i16(req, 18) as isize;
                let depth = req[21];
                if (depth != 24 && depth != 32) || w == 0 || h == 0 {
                    return false;
                }
                let Some(src_bytes_needed) = w.checked_mul(h).and_then(|n| n.checked_mul(4)) else {
                    return false;
                };
                if 24 + src_bytes_needed > req.len() {
                    return false;
                }
                let src = &req[24..24 + src_bytes_needed];
                if let Some(win) = self.windows.get_mut(&wid).or_else(||self.pixmaps.get_mut(&wid)) {
                    let ww = win.width as usize;
                    let wh = win.height as usize;
                    for sy in 0..h {
                        let ty = dst_y + sy as isize;
                        if ty < 0 || ty >= wh as isize {
                            continue;
                        }
                        for sx in 0..w {
                            let tx = dst_x + sx as isize;
                            if tx < 0 || tx >= ww as isize {
                                continue;
                            }
                            let so = (sy * w + sx) * 4;
                            let px = u32::from_le_bytes([src[so], src[so + 1], src[so + 2], src[so + 3]]);
                            win.pixels[(ty as usize) * ww + (tx as usize)] = px | 0xFF00_0000;
                        }
                    }
                    return win.mapped;
                }
                false
            }
            // Core GetModifierMapping. HKOS sends evdev codes offset by eight.
            101 => { // GetKeyboardMapping
                let mut reply = [0u8; 32];
                reply[2..4].copy_from_slice(&seq.to_le_bytes());
                if req.len() != 8 || req[4] < 8 || req[5] == 0 || req[4] as u16 + req[5] as u16 > 256 {
                    reply[1] = if req.len() != 8 { 16 } else { 2 };
                    reply[10] = opcode;
                    if req.len() == 8 {
                        reply[4] = if req[4] < 8 { req[4] } else { req[5] };
                    }
                    out.extend_from_slice(&reply);
                    return false;
                }
                reply[0] = 1;
                reply[1] = 2;
                reply[4..8].copy_from_slice(&(req[5] as u32 * 2).to_le_bytes());
                out.extend_from_slice(&reply);
                for offset in 0..req[5] {
                    for symbol in keyboard_symbols(req[4] + offset) {
                        out.extend_from_slice(&symbol.to_le_bytes());
                    }
                }
                false
            }
            119 => {
                let mut reply = [0u8; 32];
                reply[2..4].copy_from_slice(&seq.to_le_bytes());
                if req.len() != 4 {
                    reply[1] = 16;
                    reply[10] = opcode;
                    out.extend_from_slice(&reply);
                    return false;
                }
                reply[0] = 1;
                reply[1] = 2;
                reply[4..8].copy_from_slice(&4u32.to_le_bytes());
                out.extend_from_slice(&reply);
                // Shift, Lock, Control, Alt, NumLock, ScrollLock, Super, AltGr.
                out.extend_from_slice(&[50,62, 66,0, 37,105, 64,0, 77,0, 78,0, 133,134, 108,0]);
                false
            }
            127 => false, // NoOperation
            _ => {
                self.unhandled=Some((opcode,seq));
                false
            },
        }
    }
}

fn parse_window_attrs(mask: u32, data: &[u8], bg_pixel: &mut u32, event_mask: &mut u32) {
    let mut off = 0usize;
    for bit in 0..15u32 {
        if mask & (1u32 << bit) == 0 {
            continue;
        }
        if off + 4 > data.len() {
            break;
        }
        let val = get_u32(data, off);
        off += 4;
        if bit == 1 {
            // CWBackPixel
            *bg_pixel = val;
        } else if bit == 11 {
            // CWEventMask
            *event_mask = val;
        }
    }
}

pub fn encode_setup_failed(reason: &str) -> Vec<u8> {
    let rb = reason.as_bytes();
    let len = rb.len().min(255);
    let padded = pad4(len);
    let mut out = Vec::with_capacity(8 + padded);
    out.push(0); // Failed
    out.push(len as u8);
    out.extend_from_slice(&11u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&((padded / 4) as u16).to_le_bytes());
    out.extend_from_slice(&rb[..len]);
    out.resize(8 + padded, 0);
    out
}

pub fn encode_setup_success(resource_id_base: u32, screen_w: u16, screen_h: u16) -> Vec<u8> {
    let vendor = b"HKOS-X11";
    let vendor_pad = pad4(vendor.len());
    let mut body = Vec::new();
    body.extend_from_slice(&1u32.to_le_bytes()); // release-number
    body.extend_from_slice(&resource_id_base.to_le_bytes());
    body.extend_from_slice(&X11_RESOURCE_ID_MASK.to_le_bytes());
    body.extend_from_slice(&256u32.to_le_bytes()); // motion-buffer-size
    body.extend_from_slice(&(vendor.len() as u16).to_le_bytes());
    body.extend_from_slice(&65535u16.to_le_bytes()); // maximum-request-length
    body.push(1); // number of screens
    body.push(2); // number of pixmap formats
    body.push(0); // image-byte-order LSBFirst
    body.push(0); // bitmap-format-bit-order LeastSignificant
    body.push(32); // bitmap-format-scanline-unit
    body.push(32); // bitmap-format-scanline-pad
    body.push(8); // min-keycode
    body.push(255); // max-keycode
    body.extend_from_slice(&[0u8; 4]); // unused
    body.extend_from_slice(vendor);
    body.resize(body.len() + (vendor_pad - vendor.len()), 0);
    // Depth-one bitmaps use the advertised LSB-first, 32-bit padded rows.
    body.extend_from_slice(&[1, 1, 32, 0, 0, 0, 0, 0]);
    body.extend_from_slice(&[24, 32, 32, 0, 0, 0, 0, 0]);
    // 1 SCREEN (40 bytes header + 1 DEPTH (8 bytes) + 1 VISUALTYPE (24 bytes))
    body.extend_from_slice(&X11_ROOT_WINDOW.to_le_bytes());
    body.extend_from_slice(&X11_DEFAULT_COLORMAP.to_le_bytes());
    body.extend_from_slice(&0x00FF_FFFFu32.to_le_bytes()); // white-pixel
    body.extend_from_slice(&0x0000_0000u32.to_le_bytes()); // black-pixel
    body.extend_from_slice(&0u32.to_le_bytes()); // current-input-masks
    body.extend_from_slice(&screen_w.to_le_bytes());
    body.extend_from_slice(&screen_h.to_le_bytes());
    body.extend_from_slice(&340u16.to_le_bytes()); // width-in-millimeters
    body.extend_from_slice(&210u16.to_le_bytes()); // height-in-millimeters
    body.extend_from_slice(&1u16.to_le_bytes()); // min-installed-maps
    body.extend_from_slice(&1u16.to_le_bytes()); // max-installed-maps
    body.extend_from_slice(&X11_ROOT_VISUAL.to_le_bytes());
    body.push(0); // backing-stores
    body.push(0); // save-unders
    body.push(24); // root-depth
    body.push(2); // allowed-depths-len
    // DEPTH (8 bytes): depth=24, visuals-len=1
    body.extend_from_slice(&[24, 0, 1, 0, 0, 0, 0, 0]);
    // VISUALTYPE (24 bytes): TrueColor (4)
    body.extend_from_slice(&X11_ROOT_VISUAL.to_le_bytes());
    body.push(4); // TrueColor
    body.push(8); // bits-per-rgb-value
    body.extend_from_slice(&256u16.to_le_bytes()); // colormap-entries
    body.extend_from_slice(&0x00FF_0000u32.to_le_bytes()); // red-mask
    body.extend_from_slice(&0x0000_FF00u32.to_le_bytes()); // green-mask
    body.extend_from_slice(&0x0000_00FFu32.to_le_bytes()); // blue-mask
    body.extend_from_slice(&[0u8; 4]);

    body.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0]); // pixmaps only
    let mut out = Vec::with_capacity(8 + body.len());
    out.push(1); // Success
    out.push(0);
    out.extend_from_slice(&11u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&((body.len() / 4) as u16).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

pub fn encode_expose(seq: u16, window: u32, x: u16, y: u16, w: u16, h: u16) -> [u8; 32] {
    let mut ev = [0u8; 32];
    ev[0] = EV_EXPOSE;
    ev[2..4].copy_from_slice(&seq.to_le_bytes());
    ev[4..8].copy_from_slice(&window.to_le_bytes());
    ev[8..10].copy_from_slice(&x.to_le_bytes());
    ev[10..12].copy_from_slice(&y.to_le_bytes());
    ev[12..14].copy_from_slice(&w.to_le_bytes());
    ev[14..16].copy_from_slice(&h.to_le_bytes());
    ev
}

// Iterate the visible portion of the major axis only, even when both
// endpoints are far outside a small child window.
// The input bridge sends evdev + 8. Return base and Shift for the US layout.
// NoSymbol in the second column lets Xlib repeat an unshifted special key.
fn keyboard_symbols(key: u8) -> [u32; 2] {
    for (first, plain, shifted) in [
        (10, &b"1234567890-="[..], &b"!@#$%^&*()_+"[..]),
        (24, b"qwertyuiop[]", b"QWERTYUIOP{}"),
        (38, b"asdfghjkl;'\x60", b"ASDFGHJKL:\x22~"),
        (52, b"zxcvbnm,./", b"ZXCVBNM<>?"),
    ] {
        if let Some(i) = key.checked_sub(first).map(usize::from).filter(|&i| i < plain.len()) {
            return [plain[i] as u32, shifted[i] as u32];
        }
    }
    let symbol = match key {
        9 => 0xff1b, 22 => 0xff08, 23 => 0xff09, 36 => 0xff0d, 37 => 0xffe3,
        50 => 0xffe1, 51 => return [92, 124], 62 => 0xffe2, 63 => 0xffaa,
        64 => 0xffe9, 65 => 32, 66 => 0xffe5, 67..=76 => 0xffbe + (key - 67) as u32,
        77 => 0xff7f, 78 => 0xff14,
        79..=91 => return [
            [0xff95,0xff97,0xff9a,0xffad,0xff96,0xff9d,0xff98,0xffab,0xff9c,0xff99,0xff9b,0xff9e,0xff9f][(key-79) as usize],
            [0xffb7,0xffb8,0xffb9,0xffad,0xffb4,0xffb5,0xffb6,0xffab,0xffb1,0xffb2,0xffb3,0xffb0,0xffae][(key-79) as usize],
        ],
        95 => 0xffc8, 96 => 0xffc9, 104 => 0xff8d, 105 => 0xffe4, 106 => 0xffaf,
        107 => 0xff61, 108 => 0xfe03, 110 => 0xff50, 111 => 0xff52, 112 => 0xff55,
        113 => 0xff51, 114 => 0xff53, 115 => 0xff57, 116 => 0xff54, 117 => 0xff56,
        118 => 0xff63, 119 => 0xffff, 127 => 0xff13, 133 => 0xffeb, 134 => 0xffec,
        135 => 0xff67, _ => 0,
    };
    [symbol, 0]
}

// X11 even-odd fill. Include upper/left edges and exclude lower/right edges.
// Clip before walking scanlines so offscreen vertices never extend the raster.
fn fill_polygon(w: &mut X11Window, data: &[u8], relative: bool, color: u32) {
    let mut points = Vec::with_capacity(data.len() / 4);
    let (mut x, mut y) = (0i64, 0i64);
    for pair in data.chunks_exact(4) {
        if !relative { x = 0; y = 0; }
        x += get_i16(pair, 0) as i64;
        y += get_i16(pair, 2) as i64;
        points.push((x, y));
    }
    let top = points.iter().map(|p| p.1).min().unwrap_or(0).max(0);
    let bottom = points.iter().map(|p| p.1).max().unwrap_or(0).min(w.height as i64);
    let mut cuts = Vec::new();
    for row in top..bottom {
        cuts.clear();
        let mut previous = points[points.len() - 1];
        for &point in &points {
            let ((ax, ay), (bx, by)) = if previous.1 < point.1 {
                (previous, point)
            } else { (point, previous) };
            previous = point;
            if ay <= row && row < by {
                let edge = ax - ((row - ay) * (ax - bx)).div_euclid(by - ay);
                cuts.push(edge.clamp(0, w.width as i64) as usize);
            }
        }
        cuts.sort_unstable();
        let base = row as usize * w.width as usize;
        for span in cuts.chunks_exact(2) {
            w.pixels[base + span[0]..base + span[1]].fill(color);
        }
    }
}

fn draw_segment(w:&mut X11Window,a:(i32,i32),b:(i32,i32),color:u32) {
    let steep=(b.1 as i64-a.1 as i64).abs()>(b.0 as i64-a.0 as i64).abs();
    let axes=|(x,y)|if steep {(y,x)}else{(x,y)};
    let (mut start,mut end)=(axes(a),axes(b));
    if start.0>end.0 {core::mem::swap(&mut start,&mut end);}
    let dx=end.0 as i64-start.0 as i64;
    let dy=end.1 as i64-start.1 as i64;
    let limit=if steep {w.height}else{w.width} as i32;
    for i in start.0.max(0)..=end.0.min(limit-1) {
        let j=if dx==0 {start.1} else {
            (start.1 as i64+((i as i64-start.0 as i64)*dy+dy.signum()*(dx/2))/dx) as i32
        };
        let (x,y)=axes((i,j));
        if x>=0 && y>=0 && x<w.width as i32 && y<w.height as i32 {
            w.pixels[y as usize*w.width as usize+x as usize]=color;
        }
    }
}

// StructureNotify and Exposure are independent selections. Repeating a map
// request must not tell GTK to thaw a window whose updates already resumed.
fn mapped_events(w:&X11Window,seq:u16,out:&mut Vec<u8>) {
    if w.event_mask & (1<<17)!=0 {
        let mut event=encode_map_notify(seq,w.id);
        if !w.mapped {event[0]=18;} // UnmapNotify, from_configure = false
        out.extend_from_slice(&event);
    }
    if w.mapped && w.event_mask & (1<<15)!=0 {
        out.extend_from_slice(&encode_expose(seq,w.id,0,0,w.width,w.height));
    }
}

pub fn encode_map_notify(seq: u16, window: u32) -> [u8; 32] {
    let mut ev = [0u8; 32];
    ev[0] = EV_MAP_NOTIFY;
    ev[2..4].copy_from_slice(&seq.to_le_bytes());
    ev[4..8].copy_from_slice(&window.to_le_bytes());
    ev[8..12].copy_from_slice(&window.to_le_bytes());
    ev
}

pub fn encode_destroy_notify(seq: u16, window: u32) -> [u8; 32] {
    let mut ev = [0u8; 32];
    ev[0] = EV_DESTROY_NOTIFY;
    ev[2..4].copy_from_slice(&seq.to_le_bytes());
    ev[4..8].copy_from_slice(&window.to_le_bytes());
    ev[8..12].copy_from_slice(&window.to_le_bytes());
    ev
}

pub fn encode_configure_notify(seq: u16, window: u32, x: i16, y: i16, w: u16, h: u16) -> [u8; 32] {
    let mut ev = [0u8; 32];
    ev[0] = EV_CONFIGURE_NOTIFY;
    ev[2..4].copy_from_slice(&seq.to_le_bytes());
    ev[4..8].copy_from_slice(&window.to_le_bytes());
    ev[8..12].copy_from_slice(&window.to_le_bytes());
    ev[16..18].copy_from_slice(&x.to_le_bytes());
    ev[18..20].copy_from_slice(&y.to_le_bytes());
    ev[20..22].copy_from_slice(&w.to_le_bytes());
    ev[22..24].copy_from_slice(&h.to_le_bytes());
    ev
}

pub fn encode_key_event(is_press: bool, seq: u16, keycode: u8, time_ms: u32, window: u32, x: i16, y: i16) -> [u8; 32] {
    let mut ev = [0u8; 32];
    ev[0] = if is_press { EV_KEY_PRESS } else { EV_KEY_RELEASE };
    ev[1] = keycode;
    ev[2..4].copy_from_slice(&seq.to_le_bytes());
    ev[4..8].copy_from_slice(&time_ms.to_le_bytes());
    ev[8..12].copy_from_slice(&X11_ROOT_WINDOW.to_le_bytes());
    ev[12..16].copy_from_slice(&window.to_le_bytes());
    ev[20..22].copy_from_slice(&x.to_le_bytes());
    ev[22..24].copy_from_slice(&y.to_le_bytes());
    ev[24..26].copy_from_slice(&x.to_le_bytes());
    ev[26..28].copy_from_slice(&y.to_le_bytes());
    ev[30] = 1; // same-screen
    ev
}

pub fn encode_button_event(is_press: bool, seq: u16, button: u8, time_ms: u32, window: u32, x: i16, y: i16) -> [u8; 32] {
    let mut ev = [0u8; 32];
    ev[0] = if is_press { EV_BUTTON_PRESS } else { EV_BUTTON_RELEASE };
    ev[1] = button;
    ev[2..4].copy_from_slice(&seq.to_le_bytes());
    ev[4..8].copy_from_slice(&time_ms.to_le_bytes());
    ev[8..12].copy_from_slice(&X11_ROOT_WINDOW.to_le_bytes());
    ev[12..16].copy_from_slice(&window.to_le_bytes());
    ev[20..22].copy_from_slice(&x.to_le_bytes());
    ev[22..24].copy_from_slice(&y.to_le_bytes());
    ev[24..26].copy_from_slice(&x.to_le_bytes());
    ev[26..28].copy_from_slice(&y.to_le_bytes());
    if !is_press && (1..=5).contains(&button) {
        ev[28..30].copy_from_slice(&(1u16 << (7+button)).to_le_bytes());
    }
    ev[30] = 1;
    ev
}

pub fn encode_client_message(seq: u16, window: u32, msg_type: u32, data: [u32; 5]) -> [u8; 32] {
    let mut ev = [0u8; 32];
    ev[0] = EV_CLIENT_MESSAGE;
    ev[1] = 32; // format = 32-bit
    ev[2..4].copy_from_slice(&seq.to_le_bytes());
    ev[4..8].copy_from_slice(&window.to_le_bytes());
    ev[8..12].copy_from_slice(&msg_type.to_le_bytes());
    for (i, w) in data.iter().enumerate() {
        let off = 12 + i * 4;
        ev[off..off + 4].copy_from_slice(&w.to_le_bytes());
    }
    ev
}

fn pad4(n: usize) -> usize {
    (n + 3) & !3
}
fn get_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}
fn get_i16(b: &[u8], off: usize) -> i16 {
    i16::from_le_bytes([b[off], b[off + 1]])
}
fn get_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

#[cfg(test)]
mod tests {
    #[test]
    fn tooltip_is_composited_without_focus_and_release_has_state() {
        let mut state=super::X11ClientState::new(1,640,480);
        let key=state.intern_atom("_NET_WM_WINDOW_TYPE",false);
        let kind=state.intern_atom("_NET_WM_WINDOW_TYPE_TOOLTIP",false);
        state.properties.insert((13,key),(4,32,kind.to_le_bytes().to_vec()));
        let mut out=Vec::new();
        for id in [12u32,13] {
            state.windows.insert(id,super::X11Window{id,parent:super::X11_ROOT_WINDOW,x:id as i16,y:5,width:2,height:1,depth:24,mapped:false,
                event_mask:0,bg_pixel:0,title:String::new(),pixels:vec![id;2]});
            state.handle_request(8,0,&[8,0,2,0,id as u8,0,0,0],1,&mut out);
        }
        assert_eq!(state.focus_window,12);
        assert!(state.composite(13).is_none());
        assert_eq!(state.composite(12).unwrap(),vec![12,13]);
        assert_eq!(super::get_u16(&super::encode_button_event(false,1,1,1,12,1,0),28),256);
    }

    #[test]
    fn polygon_relative_clips_and_closes() {
        let mut state = super::X11ClientState::new(1,640,480);
        state.windows.insert(12,super::X11Window{id:12,parent:super::X11_ROOT_WINDOW,x:0,y:0,width:3,height:2,depth:24,mapped:true,
            event_mask:0,bg_pixel:2,title:String::new(),pixels:vec![0;6]});
        state.gcs.insert(5,super::X11Gc{id:5,drawable:12,fg:1,bg:2});
        let req = [69,0,8,0,12,0,0,0,5,0,0,0,2,1,0,0,
                   255,255,255,255,3,0,0,0,0,0,2,0,253,255,0,0];
        assert!(state.handle_request(69,0,&req,1,&mut Vec::new()));
        assert_eq!(state.windows[&12].pixels,vec![0xff000001,0xff000001,0,0,0,0]);
    }

    #[test]
    fn segments_clip_and_clear_restores_background() {
        let mut state=super::X11ClientState::new(1,640,480);
        let mut out=Vec::new();
        state.windows.insert(12,super::X11Window{id:12,parent:super::X11_ROOT_WINDOW,x:0,y:0,width:3,height:2,depth:24,mapped:true,
            event_mask:0,bg_pixel:2,title:String::new(),pixels:vec![0;6]});
        state.gcs.insert(5,super::X11Gc{id:5,drawable:12,fg:1,bg:2});
        state.handle_request(65,0,&[65,0,5,0,12,0,0,0,5,0,0,0,255,255,0,0,4,0,0,0],1,&mut out);
        state.handle_request(61,0,&[61,0,4,0,12,0,0,0,1,0,0,0,0,0,1,0],2,&mut out);
        assert_eq!(state.windows[&12].pixels,vec![0xff000001,0xff000002,0xff000002,0,0,0]);
    }

    #[test]
    fn fixed_font_metrics_and_clipped_image_text() {
        let mut state=super::X11ClientState::new(1,640,480);
        static FONT:[[u8;8];128]=[[1;8];128];
        state.bitmap_font=Some(&FONT);
        let mut out=Vec::new();
        state.handle_request(45,0,b"\x2d\0\x05\0\x09\0\0\0\x05\0\0\0fixed\0\0\0",1,&mut out);
        state.handle_request(47,0,&[47,0,2,0,9,0,0,0],2,&mut out);
        assert_eq!(out.len(),60);
        assert_eq!(super::get_u16(&out,12),8);
        state.handle_request(48,1,&[48,1,3,0,9,0,0,0,0,65,0,0],3,&mut out);
        assert_eq!(super::get_u32(&out,76),8);
        state.gcs.insert(5,super::X11Gc{id:5,drawable:12,fg:1,bg:2});
        state.handle_request(53,24,&[53,24,4,0,12,0,0,0,1,0,0,0,2,0,1,0],4,&mut out);
        state.handle_request(76,1,&[76,1,5,0,12,0,0,0,5,0,0,0,0,0,12,0,65,0,0,0],5,&mut out);
        assert_eq!(state.pixmaps[&12].pixels,vec![0xff000001,0xff000002]);
    }

    #[test]
    fn mapping_notifications_follow_mask_and_transition() {
        let mut state=super::X11ClientState::new(1,640,480);
        let mut out=Vec::new();
        state.windows.insert(12,super::X11Window{id:12,parent:super::X11_ROOT_WINDOW,x:0,y:0,width:1,height:1,depth:24,mapped:false,
            event_mask:1<<17,bg_pixel:0,title:String::new(),pixels:vec![0]});
        for op in [8,8,10,10] {state.handle_request(op,0,&[op,0,2,0,12,0,0,0],1,&mut out);}
        assert_eq!(out.len(),64);
        assert_eq!((out[0],out[32]),(19,18));
        state.windows.get_mut(&12).unwrap().event_mask=1<<15;
        state.handle_request(8,0,&[8,0,2,0,12,0,0,0],2,&mut out);
        assert_eq!(out.len(),96);
        assert_eq!(out[64],12);
    }

    #[test]
    fn bitmap_padding_readback_and_plane_expansion() {
        let mut state = super::X11ClientState::new(1,640,480);
        let mut out = Vec::new();
        for (id, depth) in [(9,1),(10,24)] {
            state.handle_request(53,depth,&[53,depth,4,0,id,0,0,0,1,0,0,0,3,0,2,0],1,&mut out);
        }
        state.gcs.insert(5,super::X11Gc{id:5,drawable:9,fg:1,bg:0});
        state.handle_request(72,0,&[72,0,8,0,9,0,0,0,5,0,0,0,3,0,2,0,0,0,0,0,2,1,0,0,
                                    20,0,0,0,8,0,0,0],2,&mut out);
        state.handle_request(73,2,&[73,2,5,0,9,0,0,0,0,0,0,0,3,0,2,0,1,0,0,0],3,&mut out);
        assert_eq!(&out[32..], &[5,0,0,0,2,0,0,0]);
        state.gcs.insert(6,super::X11Gc{id:6,drawable:10,fg:7,bg:3});
        state.handle_request(63,0,&[63,0,8,0,9,0,0,0,10,0,0,0,6,0,0,0,
                                    0,0,0,0,0,0,0,0,3,0,2,0,1,0,0,0],4,&mut out);
        let (a,b) = (0xff000007,0xff000003);
        assert_eq!(state.pixmaps[&10].pixels,vec![a,b,a,b,a,b]);
    }

    #[test]
    fn pixmap_copy_overlap_and_readback() {
        let mut state=super::X11ClientState::new(1,640,480);
        let mut out=Vec::new();
        state.handle_request(53,24,&[53,24,4,0,9,0,0,0,1,0,0,0,3,0,1,0],1,&mut out);
        state.pixmaps.get_mut(&9).unwrap().pixels=vec![1,2,3];
        state.handle_request(62,0,&[62,0,7,0,9,0,0,0,9,0,0,0,1,0,0,0,0,0,0,0,1,0,0,0,2,0,1,0],2,&mut out);
        let req=[73,2,5,0,9,0,0,0,0,0,0,0,3,0,1,0,255,255,255,255];
        state.handle_request(73,2,&req,3,&mut out);
        assert_eq!(&out[32..],&[1,0,0,0,1,0,0,0,2,0,0,0]);
        state.handle_request(54,0,&[54,0,2,0,9,0,0,0],4,&mut out);
        state.handle_request(73,2,&req,5,&mut out);
        assert_eq!(&out[44..48],&[0,9,5,0]);
    }

    #[test]
    fn translate_nested_coordinates_and_invalid_id() {
        let mut state=super::X11ClientState::new(1,640,480);
        for (id,parent,x) in [(12,super::X11_ROOT_WINDOW,10),(13,12,-2)] {
            state.windows.insert(id,super::X11Window{id,parent,x,y:5,width:20,height:20,depth:24,mapped:true,
                event_mask:0,bg_pixel:0,title:String::new(),pixels:vec![]});
        }
        let mut req=[40,0,4,0,13,0,0,0,0,0,0,0,3,0,1,0];
        req[8..12].copy_from_slice(&super::X11_ROOT_WINDOW.to_le_bytes());
        let mut out=Vec::new();
        state.handle_request(40,0,&req,7,&mut out);
        assert_eq!(&out[..4],&[1,1,7,0]);
        assert_eq!(super::get_u32(&out,8),12);
        assert_eq!(&out[12..16],&[11,0,11,0]);
        req[4]=99;
        state.handle_request(40,0,&req,8,&mut out);
        assert_eq!(&out[32..36],&[0,3,8,0]);
        assert_eq!(super::get_u32(&out,36),99);
    }

    #[test]
    fn child_surface_is_clipped_and_not_published_separately(){
        let mut state=super::X11ClientState::new(1,640,480);
        state.handshake_done=true;
        for (id,parent,x,color) in [(12,super::X11_ROOT_WINDOW,0,0xff123456),(13,12,-1,0xff665544)] {
            state.windows.insert(id,super::X11Window{id,parent,x,y:0,width:2,height:1,depth:24,mapped:id==12,
                event_mask:0,bg_pixel:color,title:String::new(),pixels:vec![color;2]});
        }
        state.process_bytes(&mut vec![9,0,2,0,12,0,0,0]);
        assert_eq!(state.composite(12).unwrap(),vec![0xff665544,0xff123456]);
        assert!(state.composite(13).is_none());
        state.process_bytes(&mut vec![11,0,2,0,12,0,0,0]);
        assert_eq!(state.composite(12).unwrap(),vec![0xff123456;2]);
    }

    #[test]
    fn private_colormap_and_local_client_message() {
        let mut state = super::X11ClientState::new(1,640,480);
        let mut out = Vec::new();
        state.handle_request(78,0,&[78,0,4,0,5,0,0,0,1,0,0,0,33,0,0,0],1,&mut out);
        state.handle_request(91,0,&[91,0,3,0,5,0,0,0,1,2,3,0],2,&mut out);
        assert_eq!(out[0],1);
        out.clear();
        state.handle_request(79,0,&[79,0,2,0,5,0,0,0],3,&mut out);
        state.handle_request(91,0,&[91,0,3,0,5,0,0,0,1,2,3,0],4,&mut out);
        assert_eq!(&out[..2], &[0,12]);
        out.clear();
        let mut req = [0u8;44];
        req[4]=1;
        req[12]=33;
        req[13]=32;
        req[24]=77;
        state.handle_request(25,0,&req,5,&mut out);
        assert_eq!(&out[..4], &[161,32,5,0]);
        assert_eq!(out[12],77);
        req[8]=4;
        state.handle_request(25,0,&req,6,&mut out);
        assert_eq!(out.len(),32);
    }

    #[test]
    fn truecolor_query_returns_rgb16() {
        let mut state=super::X11ClientState::new(1,640,480);
        state.handshake_done=true;
        let mut packet=vec![91,0,3,0];
        packet.extend_from_slice(&super::X11_DEFAULT_COLORMAP.to_le_bytes());
        packet.extend_from_slice(&[0x56,0x34,0x12,0]);
        let reply=state.process_bytes(&mut packet).0;
        assert_eq!(&reply[32..], &[0x12,0x12,0x34,0x34,0x56,0x56,0,0]);
    }

    #[test]
    fn input_respects_nested_clips_stacking_and_focus() {
        let mut state = super::X11ClientState::new(1,640,480);
        for (id,parent,x,mask) in [(12,super::X11_ROOT_WINDOW,10,5),(13,12,4,5),(14,13,2,4),(15,13,2,4)] {
            state.windows.insert(id,super::X11Window{id,parent,x,y:0,width:10,height:10,
                depth:24,mapped:true,event_mask:mask,bg_pixel:0,title:String::new(),pixels:vec![0;100]});
        }
        assert_eq!(state.input_target(12,7,3,4),(15,1,3));
        assert_eq!(state.input_target(12,7,3,1),(13,3,3));
        assert_eq!(state.input_target(12,11,3,4),(12,11,3));
        state.pointer=(11,3);
        state.handle_request(42,0,&[42,0,3,0,13,0,0,0,99,0,0,0],1,&mut Vec::new());
        assert_eq!(state.keyboard_target(12,true),(13,-3,3));
        state.windows.get_mut(&13).unwrap().mapped=false;
        assert_eq!(state.keyboard_target(12,true),(12,1,3));
    }

    #[test]
    fn keyboard_map_includes_shift_and_rejects_overflow() {
        let mut state = super::X11ClientState::new(1,640,480);
        let mut out = Vec::new();
        state.handle_request(101,0,&[101,0,2,0,8,248,0,0],7,&mut out);
        assert_eq!(out.len(),32 + 248*8);
        assert_eq!(&out[..8], &[1,2,7,0,240,1,0,0]);
        let at = 32 + (38-8)*8;
        assert_eq!(&out[at..at+8], &[97,0,0,0,65,0,0,0]);
        out.clear();
        state.handle_request(101,0,&[101,0,2,0,255,2,0,0],8,&mut out);
        assert_eq!(&out[..4], &[0,2,8,0]);
    }

    #[test]
    fn modifier_map_matches_evdev_and_checks_length() {
        let mut state=super::X11ClientState::new(1,640,480);
        let mut out=Vec::new();
        state.handle_request(119,0,&[119,0,1,0],257,&mut out);
        assert_eq!(&out[..8], &[1,2,1,1,4,0,0,0]);
        assert_eq!(out.len(),48);
        assert_eq!(&out[32..38], &[42+8,54+8,58+8,0,29+8,97+8]);
        out.clear();
        state.handle_request(119,0,&[119,0,2,0,0,0,0,0],2,&mut out);
        assert_eq!(out.len(),32);
        assert_eq!((out[0],out[1],out[10]),(0,16,119));
    }

    #[test]
    fn root_attributes_and_tree_reply_lengths() {
        let mut state=super::X11ClientState::new(1,640,480);
        let mut out=Vec::new();
        let mut request=[3,0,2,0,0,0,0,0];
        request[4..].copy_from_slice(&super::X11_ROOT_WINDOW.to_le_bytes());
        state.handle_request(3,0,&request,1,&mut out);
        assert_eq!(out.len(),44);
        assert_eq!(out[26],2);
        assert_eq!(super::get_u32(&out,8),super::X11_ROOT_VISUAL);
        request[0]=15;
        state.handle_request(15,0,&request,2,&mut out);
        assert_eq!(out.len(),76);
        assert_eq!(super::get_u32(&out,52),super::X11_ROOT_WINDOW);
    }

    #[test]
    fn selection_owner_can_be_claimed_and_released() {
        let mut state=super::X11ClientState::new(1,640,480);
        let mut out=Vec::new();
        for owner in [0,super::X11_ROOT_WINDOW,0] {
            let mut request=[22,0,4,0,0,0,0,0,1,0,0,0,0,0,0,0];
            request[4..8].copy_from_slice(&owner.to_le_bytes());
            state.handle_request(22,0,&request,1,&mut out);
            state.handle_request(23,0,&[23,0,2,0,1,0,0,0],2,&mut out);
            assert_eq!(out.len(),32);
            assert_eq!(super::get_u32(&out,8),owner);
            out.clear();
        }
    }

    #[test]
    fn property_notify_timestamp_and_delete_order() {
        let mut state = super::X11ClientState::new(1,640,480);
        state.handshake_done = true;
        state.server_time_ms = 1234;
        state.root_event_mask = 1 << 22;
        let mut set = vec![18,2,6,0];
        for field in [super::X11_ROOT_WINDOW,39,31,8,0] { set.extend_from_slice(&field.to_le_bytes()); }
        let event = state.process_bytes(&mut set).0;
        assert_eq!(event.len(),32);
        assert_eq!(&event[..4], &[28,0,1,0]);
        assert_eq!(super::get_u32(&event,8),39);
        assert_eq!(super::get_u32(&event,12),1234);
        assert_eq!(event[16],0);
        let mut get = vec![20,1,6,0];
        for field in [super::X11_ROOT_WINDOW,39,0,0,4] { get.extend_from_slice(&field.to_le_bytes()); }
        let reply = state.process_bytes(&mut get).0;
        assert_eq!(reply.len(),64);
        assert_eq!((reply[0],reply[32],reply[48]),(1,28,1));
        let mut delete = vec![19,0,3,0,1,0,0,0,39,0,0,0];
        assert!(state.process_bytes(&mut delete).0.is_empty());
    }

    #[test]
    fn property_replies_preserve_padding_offsets_and_delete() {
        let mut state=super::X11ClientState::new(1,640,480);
        state.handshake_done=true;
        let mut set=vec![18,0,8,0];
        for field in [super::X11_ROOT_WINDOW,39,31,8,5] {set.extend_from_slice(&field.to_le_bytes());}
        set.extend_from_slice(b"hello\0\0\0");
        assert!(state.process_bytes(&mut set).0.is_empty());
        let mut get=vec![20,1,6,0];
        for field in [super::X11_ROOT_WINDOW,39,0,1,10] {get.extend_from_slice(&field.to_le_bytes());}
        let reply=state.process_bytes(&mut get.clone()).0;
        assert_eq!(&reply[32..],b"o\0\0\0");
        assert_eq!(state.process_bytes(&mut get).0.len(),32);
    }

    #[test]
    fn extension_queries_and_atom_names_preserve_sequence() {
        let mut state = super::X11ClientState::new(1, 640, 480);
        state.handshake_done = true;
        let mut requests = vec![98,0,3,0,3,0,0,0,88,89,90,0, 99,0,1,0, 17,0,2,0];
        requests.extend_from_slice(&super::ATOM_WM_NAME.to_le_bytes());
        let (reply, dirty) = state.process_bytes(&mut requests);
        assert!(!dirty && requests.is_empty());
        assert_eq!(&reply[..4], &[1,0,1,0]);
        assert_eq!(&reply[32..36], &[1,0,2,0]);
        assert_eq!(&reply[64..68], &[1,0,3,0]);
        assert_eq!(&reply[96..103], b"WM_NAME");
        let (bad, _) = state.process_bytes(&mut vec![98,0,1,0]);
        assert_eq!(&bad[..4], &[0,16,4,0]);
    }

    use super::*;

    fn mk_req(opcode: u8, detail: u8, payload: &[u8]) -> Vec<u8> {
        let padded = pad4(payload.len());
        let len_words = ((4 + padded) / 4) as u16;
        let mut out = Vec::with_capacity(4 + padded);
        out.push(opcode);
        out.push(detail);
        out.extend_from_slice(&len_words.to_le_bytes());
        out.extend_from_slice(payload);
        out.resize(4 + padded, 0);
        out
    }

    #[test]
    fn x11_handshake_window_putimage_configure_atoms_focus_and_destroy() {
        let mut st = X11ClientState::new(1, 1280, 800);
        let mut rx = vec![X11_BYTE_ORDER_LE, 0, 11, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let (rep, dirty) = st.process_bytes(&mut rx);
        assert!(st.handshake_done);
        assert!(!dirty);
        assert_eq!(rep[0], 1); // Setup Success
        assert!(rx.is_empty());

        let wid = st.resource_id_base | 1;
        // CreateWindow 16x8
        let mut cw = Vec::new();
        cw.extend_from_slice(&wid.to_le_bytes());
        cw.extend_from_slice(&X11_ROOT_WINDOW.to_le_bytes());
        cw.extend_from_slice(&10i16.to_le_bytes());
        cw.extend_from_slice(&20i16.to_le_bytes());
        cw.extend_from_slice(&16u16.to_le_bytes());
        cw.extend_from_slice(&8u16.to_le_bytes());
        cw.extend_from_slice(&0u16.to_le_bytes()); // border
        cw.extend_from_slice(&1u16.to_le_bytes()); // InputOutput
        cw.extend_from_slice(&X11_ROOT_VISUAL.to_le_bytes());
        cw.extend_from_slice(&(1u32<<11).to_le_bytes()); // CWEventMask
        cw.extend_from_slice(&((1u32<<17)|(1<<15)).to_le_bytes());
        rx.extend_from_slice(&mk_req(OP_CREATE_WINDOW, 24, &cw));

        // ChangeProperty WM_NAME = "X11 Test"
        let title = b"X11 Test";
        let mut cp = Vec::new();
        cp.extend_from_slice(&wid.to_le_bytes());
        cp.extend_from_slice(&ATOM_WM_NAME.to_le_bytes());
        cp.extend_from_slice(&ATOM_STRING.to_le_bytes());
        cp.push(8);
        cp.extend_from_slice(&[0u8; 3]);
        cp.extend_from_slice(&(title.len() as u32).to_le_bytes());
        cp.extend_from_slice(title);
        rx.extend_from_slice(&mk_req(OP_CHANGE_PROPERTY, 0, &cp));

        // MapWindow -> MapNotify + Expose
        rx.extend_from_slice(&mk_req(OP_MAP_WINDOW, 0, &wid.to_le_bytes()));
        let (out, dirty) = st.process_bytes(&mut rx);
        assert!(dirty);
        assert_eq!(out.len(), 64);
        assert_eq!(out[0], EV_MAP_NOTIFY);
        assert_eq!(out[32], EV_EXPOSE);
        assert_eq!(st.windows.get(&wid).unwrap().title, "X11 Test");

        // PutImage ZPixmap 2x2 purple #8B2FC9
        let mut pi = Vec::new();
        pi.extend_from_slice(&wid.to_le_bytes());
        pi.extend_from_slice(&(st.resource_id_base | 2).to_le_bytes());
        pi.extend_from_slice(&2u16.to_le_bytes());
        pi.extend_from_slice(&2u16.to_le_bytes());
        pi.extend_from_slice(&1i16.to_le_bytes());
        pi.extend_from_slice(&1i16.to_le_bytes());
        pi.push(0); // left-pad
        pi.push(24); // depth
        pi.extend_from_slice(&[0u8; 2]);
        for _ in 0..4 {
            pi.extend_from_slice(&0x008B_2FC9u32.to_le_bytes());
        }
        rx.extend_from_slice(&mk_req(OP_PUT_IMAGE, IMAGE_FORMAT_ZPIXMAP, &pi));
        let (_, dirty) = st.process_bytes(&mut rx);
        assert!(dirty);
        assert_eq!(st.windows.get(&wid).unwrap().pixels[1 * 16 + 1], 0xFF8B_2FC9);

        // ConfigureWindow resize to 32x16
        let mut cfg = Vec::new();
        cfg.extend_from_slice(&wid.to_le_bytes());
        cfg.extend_from_slice(&0x000Cu16.to_le_bytes()); // width | height
        cfg.extend_from_slice(&0u16.to_le_bytes());
        cfg.extend_from_slice(&32u32.to_le_bytes());
        cfg.extend_from_slice(&16u32.to_le_bytes());
        rx.extend_from_slice(&mk_req(OP_CONFIGURE_WINDOW, 0, &cfg));
        let (out, dirty) = st.process_bytes(&mut rx);
        assert!(dirty);
        assert_eq!(out[0], EV_CONFIGURE_NOTIFY);
        assert_eq!(st.windows.get(&wid).unwrap().width, 32);
        assert_eq!(st.windows.get(&wid).unwrap().height, 16);

        // InternAtom + GetGeometry + GetInputFocus
        let mut ia = Vec::new();
        ia.extend_from_slice(&7u16.to_le_bytes());
        ia.extend_from_slice(&0u16.to_le_bytes());
        ia.extend_from_slice(b"WM_NAME");
        rx.extend_from_slice(&mk_req(OP_INTERN_ATOM, 1, &ia));
        rx.extend_from_slice(&mk_req(OP_GET_GEOMETRY, 0, &wid.to_le_bytes()));
        rx.extend_from_slice(&mk_req(OP_GET_INPUT_FOCUS, 0, &[]));
        let (out, _) = st.process_bytes(&mut rx);
        assert_eq!(out.len(), 96);
        assert_eq!(get_u32(&out, 8), ATOM_WM_NAME);
        assert_eq!(get_u16(&out, 32 + 16), 32);
        assert_eq!(get_u32(&out, 64 + 8), wid);

        // Event encoders
        let kp = encode_key_event(true, 1, 9, 100, wid, 5, 6);
        assert_eq!(kp[0], EV_KEY_PRESS);
        assert_eq!(kp[1], 9);
        let bp = encode_button_event(true, 2, 1, 101, wid, 5, 6);
        assert_eq!(bp[0], EV_BUTTON_PRESS);
        let cm = encode_client_message(3, wid, ATOM_WM_PROTOCOLS, [ATOM_WM_DELETE_WINDOW, 0, 0, 0, 0]);
        assert_eq!(cm[0], EV_CLIENT_MESSAGE);

        // DestroyWindow
        rx.extend_from_slice(&mk_req(OP_DESTROY_WINDOW, 0, &wid.to_le_bytes()));
        let (out, dirty) = st.process_bytes(&mut rx);
        assert!(dirty);
        assert_eq!(out[0], EV_DESTROY_NOTIFY);
        assert!(st.windows.is_empty());
    }
}
