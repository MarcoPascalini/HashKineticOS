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
    pub handshake_done: bool,
    pub seq: u16,
    pub resource_id_base: u32,
    pub screen_w: u16,
    pub screen_h: u16,
    pub windows: BTreeMap<u32, X11Window>,
    pub gcs: BTreeMap<u32, X11Gc>,
    pub atoms: BTreeMap<String, u32>,
    properties: BTreeMap<(u32,u32),(u32,u8,Vec<u8>)>,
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
            handshake_done: false,
            seq: 0,
            resource_id_base: base,
            screen_w: screen_w.max(320),
            screen_h: screen_h.max(200),
            windows: BTreeMap::new(),
            gcs: BTreeMap::new(),
            atoms,
            properties: BTreeMap::new(),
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

    /// Consume all complete X11 messages from `rx_buf`, returning `(reply_and_event_bytes, surface_dirty)`.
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
                if req.len() < 32 || self.windows.len() >= MAX_WINDOWS_PER_CLIENT {
                    return false;
                }
                let depth = if detail == 0 { 24 } else { detail };
                let wid = get_u32(req, 4);
                let parent = get_u32(req, 8);
                let x = get_i16(req, 12);
                let y = get_i16(req, 14);
                let width = get_u16(req, 16).clamp(1, MAX_WINDOW_DIM);
                let height = get_u16(req, 18).clamp(1, MAX_WINDOW_DIM);
                let value_mask = get_u32(req, 28);
                let mut bg_pixel = 0u32;
                let mut event_mask = 0u32;
                parse_window_attrs(value_mask, &req[32..], &mut bg_pixel, &mut event_mask);
                let count = (width as usize).saturating_mul(height as usize);
                let pixels = vec![bg_pixel | 0xFF00_0000; count];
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
                }
                false
            }
            OP_MAP_WINDOW => {
                if req.len() < 8 {
                    return false;
                }
                let wid = get_u32(req, 4);
                if let Some(w) = self.windows.get_mut(&wid) {
                    w.mapped = true;
                    let (ww, wh) = (w.width, w.height);
                    self.focus_window = wid;
                    out.extend_from_slice(&encode_map_notify(seq, wid));
                    out.extend_from_slice(&encode_expose(seq, wid, 0, 0, ww, wh));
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
                    w.mapped = false;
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
                    self.properties.retain(|(owner,_),_| *owner != wid);
                    if self.focus_window == wid {
                        self.focus_window = X11_ROOT_WINDOW;
                    }
                    out.extend_from_slice(&encode_destroy_notify(seq, wid));
                    return true;
                }
                false
            }
            OP_GET_GEOMETRY => {
                if req.len() < 8 {
                    return false;
                }
                let drawable = get_u32(req, 4);
                let (depth, x, y, w, h) = if drawable == X11_ROOT_WINDOW {
                    (24, 0i16, 0i16, self.screen_w, self.screen_h)
                } else if let Some(win) = self.windows.get(&drawable) {
                    (win.depth, win.x, win.y, win.width, win.height)
                } else {
                    (24, 0, 0, 0, 0)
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
                    self.properties.remove(&key);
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
                if matches!(prop,ATOM_WM_NAME|ATOM_NET_WM_NAME) {
                    if let Some(w)=self.windows.get_mut(&wid) {
                        let title=self.properties.get(&(wid,ATOM_NET_WM_NAME)).or_else(||self.properties.get(&(wid,ATOM_WM_NAME)));
                        w.title=title.filter(|v|v.1==8).map(|v|String::from_utf8_lossy(&v.2[..v.2.len().min(128)]).into_owned()).unwrap_or_default();
                        return w.mapped;
                    }
                }
                false
            }
            OP_SET_INPUT_FOCUS => {
                if req.len() >= 12 {
                    self.focus_window = get_u32(req, 8);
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
            OP_CREATE_GC => {
                if req.len() >= 16 && self.gcs.len() < MAX_GCS_PER_CLIENT {
                    let cid = get_u32(req, 4);
                    let drawable = get_u32(req, 8);
                    self.gcs.insert(cid, X11Gc { id: cid, drawable, fg: 0x00FF_FFFF, bg: 0 });
                }
                false
            }
            OP_FREE_GC => {
                if req.len() >= 8 {
                    let cid = get_u32(req, 4);
                    self.gcs.remove(&cid);
                }
                false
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
                if let Some(win) = self.windows.get_mut(&wid) {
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
            _ => false,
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
    body.push(1); // number of pixmap formats
    body.push(0); // image-byte-order LSBFirst
    body.push(0); // bitmap-format-bit-order LeastSignificant
    body.push(32); // bitmap-format-scanline-unit
    body.push(32); // bitmap-format-scanline-pad
    body.push(8); // min-keycode
    body.push(255); // max-keycode
    body.extend_from_slice(&[0u8; 4]); // unused
    body.extend_from_slice(vendor);
    body.resize(body.len() + (vendor_pad - vendor.len()), 0);
    // 1 FORMAT (8 bytes): depth=24, bpp=32, scanline-pad=32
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
    body.push(1); // allowed-depths-len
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
        cw.extend_from_slice(&0u32.to_le_bytes()); // value_mask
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
