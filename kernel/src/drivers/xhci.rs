// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! xHCI USB host controller (polled): root-port reset, slot/address setup,
//! control transfers, HID boot-protocol keyboards and mice, and USB mass
//! storage (Bulk-Only Transport, SCSI) exposed through the block layer.
use crate::mm::{frame, phys_ptr};
use crate::sync::SpinLock;
use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};

const RING: usize = 256; // TRBs per ring (one 4 KiB frame); last is a Link TRB
struct Ring { phys: u64, idx: usize, cycle: u32 }
impl Ring {
    fn new() -> Option<Ring> { let p = frame::alloc()?; unsafe { core::ptr::write_bytes(phys_ptr::<u8>(p), 0, 4096); } Some(Ring { phys: p, idx: 0, cycle: 1 }) }
    /// Enqueue one TRB; returns its physical address.
    fn push(&mut self, d0: u32, d1: u32, d2: u32, ctl: u32) -> u64 {
        let at = self.phys + self.idx as u64 * 16;
        unsafe { let t = phys_ptr::<u32>(at); write_volatile(t, d0); write_volatile(t.add(1), d1); write_volatile(t.add(2), d2); write_volatile(t.add(3), (ctl & !1) | self.cycle); }
        self.idx += 1;
        if self.idx == RING - 1 {
            unsafe { let t = phys_ptr::<u32>(self.phys + (RING as u64 - 1) * 16);
                write_volatile(t, self.phys as u32); write_volatile(t.add(1), (self.phys >> 32) as u32); write_volatile(t.add(2), 0);
                write_volatile(t.add(3), (6 << 10) | (1 << 1) | self.cycle); } // Link TRB, toggle cycle
            self.idx = 0; self.cycle ^= 1;
        }
        at
    }
}

#[derive(Clone, Copy, PartialEq, Eq)] enum Kind { Keyboard, Mouse }
/// Where a device sits: route string below its root port, speed, transaction-translator (dw2) and hub info.
#[derive(Clone, Copy)] struct Dev { route: u32, root: u32, speed: u32, tt: u32, hub_ports: u32, depth: u32 }
impl Dev { const NONE: Dev = Dev { route: 0, root: 0, speed: 0, tt: 0, hub_ports: 0, depth: 0 }; }
struct Uas { stream_pages: [u64;3], cmd_dci: u8, st_dci: u8, cmd: Ring, st: Ring, streams: bool }
struct Msc { context: Option<[u64;3]>, uas: Option<Uas>, slot: u8, in_dci: u8, out_dci: u8, in_ep: u8, out_ep: u8, in_ring: Ring, out_ring: Ring, buf: u64, small: u64, tag: u32, pub sectors: u64, pub model: alloc::string::String, gone: bool }
struct Hid { input_context: u64, output_context: u64, descriptors: u64, slot: u8, dci: u8, kind: Kind, ring: Ring, buf: u64, prev: [u8; 8], pending: bool }
struct HubPoll { slot: u8, buffer: u64, port: u32 }
struct Xhci { hubs: Vec<HubPoll>, hub_cursor: usize, next_poll: u64, host: u8, parent: alloc::string::String, bindings: alloc::collections::BTreeMap<u8,super::pnp::Binding>, op: u64, rt: u64, db: u64, ports: u32, ctx64: bool, dcbaa: u64, cmd: Ring, ev: u64, ev_idx: usize, ev_cycle: u32,
    ep0: [Option<Ring>; 256], hids: Vec<Hid>, mscs: Vec<Msc>, devs: [Dev; 256] }
static HC: SpinLock<Vec<Xhci>> = SpinLock::new(Vec::new());

fn r32(a: u64) -> u32 { unsafe { read_volatile(a as *const u32) } }
fn w32(a: u64, v: u32) { unsafe { write_volatile(a as *mut u32, v) } }
/// Busy wait (callers may hold HC; sleeping with it held would stall other users of the controller).
fn spin_ms(ms: u64) { let end = crate::time::uptime_ms() + ms; while crate::time::uptime_ms() < end { core::hint::spin_loop(); } }
fn w64(a: u64, v: u64) { w32(a, v as u32); w32(a + 4, (v >> 32) as u32); }

struct Event { kind: u32, ptr: u64, code: u32, slot: u8, ep: u8, d2: u32 }
impl Xhci {
    fn next_event(&mut self) -> Option<Event> {
        let t = phys_ptr::<u32>(self.ev + self.ev_idx as u64 * 16);
        let ctl = unsafe { read_volatile(t.add(3)) };
        if ctl & 1 != self.ev_cycle { return None; }
        let e = unsafe { Event { kind: (ctl >> 10) & 0x3f, ptr: read_volatile(t) as u64 | (read_volatile(t.add(1)) as u64) << 32, d2: read_volatile(t.add(2)), code: read_volatile(t.add(2)) >> 24, slot: (ctl >> 24) as u8, ep: ((ctl >> 16) & 0x1f) as u8 } };
        self.ev_idx += 1; if self.ev_idx == RING { self.ev_idx = 0; self.ev_cycle ^= 1; }
        w64(self.rt + 0x20 + 0x18, (self.ev + self.ev_idx as u64 * 16) | 8);
        Some(e)
    }
    /// Wait for a command/transfer completion matching `ptr`; HID events seen meanwhile are handled.
    fn wait(&mut self, ptr: u64, ms: u64) -> Option<Event> {
        let end = crate::time::uptime_ms() + ms;
        loop {
            while let Some(e) = self.next_event() { if (e.kind == 33 || e.kind == 32) && e.ptr == ptr { return Some(e); } if e.kind == 32 { self.hid_event(&e); } }
            if crate::time::uptime_ms() > end { return None; }
            core::hint::spin_loop();
        }
    }
    fn command(&mut self, d0: u32, d1: u32, d2: u32, ctl: u32) -> Option<Event> {
        let p = self.cmd.push(d0, d1, d2, ctl); w32(self.db, 0);
        self.wait(p, 500).filter(|e| e.code == 1)
    }
    fn ctx(&self, base: u64, i: usize) -> *mut u32 { unsafe { phys_ptr::<u32>(base).add(i * if self.ctx64 { 16 } else { 8 }) } }
    /// Control transfer on EP0. `data` = physical buffer, `len` bytes, `inp` = device-to-host.
    fn control(&mut self, slot: u8, req_type: u8, req: u8, value: u16, index: u16, data: u64, len: u16) -> bool {
        let inp = req_type & 0x80 != 0;
        let Some(ring) = self.ep0[slot as usize].as_mut() else { return false; };
        let trt = if len == 0 { 0 } else if inp { 3 } else { 2 };
        ring.push(req_type as u32 | (req as u32) << 8 | (value as u32) << 16, index as u32 | (len as u32) << 16, 8, (2 << 10) | (1 << 6) | (trt << 16));
        if len > 0 { ring.push(data as u32, (data >> 32) as u32, len as u32, (3 << 10) | if inp { 1 << 16 } else { 0 }); }
        let st = ring.push(0, 0, 0, (4 << 10) | (1 << 5) | if len > 0 && inp { 0 } else { 1 << 16 });
        w32(self.db + slot as u64 * 4, 1);
        matches!(self.wait(st, 500), Some(e) if e.code == 1 || e.code == 13)
    }
    fn hid_event(&mut self, e: &Event) {
        let Some(h) = self.hids.iter_mut().find(|h| h.slot == e.slot && h.dci == e.ep) else { return; };
        h.pending = false;
        if e.code == 1 || e.code == 13 {
            let mut r = [0u8; 8]; unsafe { core::ptr::copy_nonoverlapping(phys_ptr::<u8>(h.buf), r.as_mut_ptr(), 8); }
            match h.kind {
                Kind::Keyboard => { let mut out = [0u8; 64]; let n = hkos_kernel::keymap::hid_report_diff(&h.prev, &r, &mut out); h.prev = r; for &b in &out[..n] { super::ps2::scancode(b); } }
                Kind::Mouse => { h.prev = r; crate::ui::desktop::on_mouse(r[1] as i8 as i32, r[2] as i8 as i32, r[0] & 7); }
            }
        }
        let _ = e.d2;
    }
    fn requeue(&mut self) {
        for h in self.hids.iter_mut() {
            if h.pending { continue; }
            h.ring.push(h.buf as u32, (h.buf >> 32) as u32, 8, (1 << 10) | (1 << 5) | (1 << 2));
            h.pending = true; w32(self.db + h.slot as u64 * 4, h.dci as u32);
        }
    }

    fn setup_port(&mut self, port: u32) -> Option<()> {
        let pr = self.op + 0x400 + 0x10 * port as u64;
        let sc = r32(pr);
        if sc & 1 == 0 { return None; }
        let keep = sc & !(0x00FE_0002u32); // don't write-1 to change bits or PED
        w32(pr, keep | (1 << 4)); // port reset
        let end = crate::time::uptime_ms() + 500;
        while r32(pr) & (1 << 21) == 0 { if crate::time::uptime_ms() > end { break; } core::hint::spin_loop(); }
        w32(pr, (r32(pr) & !0x0000_0002) | (1 << 21)); // clear PRC
        let sc = r32(pr); if sc & 2 == 0 { return None; }
        let speed = (sc >> 10) & 0xF;
        while let Some(e) = self.next_event() { if e.kind == 32 { self.hid_event(&e); } }
        self.enumerate(Dev { route: 0, root: port + 1, speed, tt: 0, hub_ports: 0, depth: 0 })
    }
    /// Slot context dwords 0..2 for `slot` with `entries` context entries.
    unsafe fn write_slot_ctx(&self, input: u64, slot: u8, entries: u32) {
        let d = self.devs[slot as usize]; let s = self.ctx(input, 1);
        write_volatile(s, d.route | (d.speed << 20) | if d.hub_ports > 0 { 1 << 26 } else { 0 } | (entries << 27));
        write_volatile(s.add(1), (d.root << 16) | (d.hub_ports << 24));
        write_volatile(s.add(2), d.tt);
    }
    /// Address and configure one device (root port or behind hubs); hubs recurse into their ports.
    fn enumerate(&mut self, dev: Dev) -> Option<()> {
        let (speed, port) = (dev.speed, dev.root - 1);
        let slot = self.command(0, 0, 0, 9 << 10)?.slot;
        if slot == 0 { return None; }
        let out = frame::alloc()?; let input = frame::alloc()?;
        for f in [out, input] { unsafe { core::ptr::write_bytes(phys_ptr::<u8>(f), 0, 4096); } }
        unsafe { write_volatile(phys_ptr::<u64>(self.dcbaa).add(slot as usize), out); }
        self.devs[slot as usize] = dev;
        let ep0 = Ring::new()?;
        let mps: u32 = match speed { 2 => 8, 1 => 64, 3 => 64, _ => 512 }; // LS, FS (64 after descriptor), HS, SS
        unsafe {
            write_volatile(self.ctx(input, 0).add(1), 0b11); // add slot + EP0
            self.write_slot_ctx(input, slot, 1);
            let e = self.ctx(input, 2); write_volatile(e.add(1), (3 << 1) | (4 << 3) | (mps << 16));
            write_volatile(e.add(2), ep0.phys as u32 | 1); write_volatile(e.add(3), (ep0.phys >> 32) as u32); write_volatile(e.add(4), 8);
        }
        self.ep0[slot as usize] = Some(ep0);
        self.command(input as u32, (input >> 32) as u32, 0, (11 << 10) | (slot as u32) << 24)?;
        let buf = frame::alloc()?;
        if !self.control(slot, 0x80, 6, 0x0100, 0, buf, 18) { crate::kprintln!("HKOS_USB port {} device descriptor failed", port + 1); return None; }
        let dd = unsafe { core::slice::from_raw_parts(phys_ptr::<u8>(buf), 18) };
        let (vid, pid) = (u16::from_le_bytes([dd[8], dd[9]]), u16::from_le_bytes([dd[10], dd[11]]));
        let is_hub = dd[4] == 9;
        let revision = dd[12];
        // Preserve the device descriptor before reusing its page for configuration.
        let device_codes = (0u8, dd[4], dd[5], dd[6]);
        let mut first_interface = None;
        let mut bluetooth = (dd[4..7]==[0xe0,1,1]).then_some(0u8);
        if !self.control(slot, 0x80, 6, 0x0200, 0, buf, 255) { return None; }
        let cfg: Vec<u8> = unsafe { core::slice::from_raw_parts(phys_ptr::<u8>(buf), 255) }.to_vec();
        let total = (u16::from_le_bytes([cfg[2], cfg[3]]) as usize).min(255); let cfg_val = cfg[5];
        let (mut iface, mut kind, mut ep) = (None, None, None);
        let mut bot_iface = 0;
        let (mut msc, mut bin, mut bout) = (false, None, None);
        // UAS (USB Attached SCSI): pipes identified by Pipe Usage descriptors (1 cmd, 2 status, 3 data-in, 4 data-out).
        let (mut in_uas, mut uas_if) = (false, None::<(u8, u8)>); let mut uas: [Option<(u8, u16, u8)>; 5] = [None; 5]; let mut last_ep: Option<(u8, u16, u8)> = None;
        let mut i = 0;
        while i + 2 <= total && cfg[i] >= 2 {
            let len = cfg[i] as usize;
            if i + len > total || len < match cfg[i+1] {4=>9,5=>7,0x24|0x30=>3,_=>2} {return None;}
            if cfg[i+1] == 4 && cfg[i+3] == 0 && first_interface.is_none() {
                first_interface = Some((cfg[i+2], cfg[i+5], cfg[i+6], cfg[i+7]));
            }
            if cfg[i+1]==4 && cfg[i+5..i+8]==[0xe0,1,1] { bluetooth=Some(cfg[i+2]); }
            match cfg[i + 1] {
                4 if kind.is_none() && cfg[i + 5] == 3 && cfg[i + 6] == 1 => { iface = Some(cfg[i + 2]); kind = match cfg[i + 7] { 1 => Some(Kind::Keyboard), 2 => Some(Kind::Mouse), _ => None }; }
                4 => { in_uas = cfg[i + 5] == 8 && cfg[i + 6] == 6 && cfg[i + 7] == hkos_kernel::usb_msc::PROTO_UAS; if in_uas && uas_if.is_none() { uas_if = Some((cfg[i + 2], cfg[i + 3])); } else if in_uas { in_uas = uas_if == Some((cfg[i + 2], cfg[i + 3])); }
                    msc = cfg[i + 5] == hkos_kernel::usb_msc::CLASS && cfg[i + 6] == hkos_kernel::usb_msc::SUBCLASS_SCSI && cfg[i + 7] == hkos_kernel::usb_msc::PROTO_BOT && bin.is_none(); if msc { bot_iface=cfg[i+2]; } }
                5 if in_uas && cfg[i + 3] & 3 == 2 => last_ep = Some((cfg[i + 2], u16::from_le_bytes([cfg[i + 4], cfg[i + 5]]) & 0x7FF, 0)),
                0x30 if in_uas => if let Some(e) = last_ep.as_mut() { e.2 = cfg[i + 3] & 0x1F; },
                0x24 if in_uas && (1..=4).contains(&cfg[i + 2]) => uas[cfg[i + 2] as usize] = last_ep,
                5 if msc && cfg[i + 3] & 3 == 2 => { let e = (cfg[i + 2], u16::from_le_bytes([cfg[i + 4], cfg[i + 5]]) & 0x7FF); if cfg[i + 2] & 0x80 != 0 { bin.get_or_insert(e); } else { bout.get_or_insert(e); } }
                5 if kind.is_some() && ep.is_none() && cfg[i + 2] & 0x80 != 0 && cfg[i + 3] & 3 == 3 => ep = Some((cfg[i + 2] & 0xF, u16::from_le_bytes([cfg[i + 4], cfg[i + 5]]) & 0x7FF, cfg[i + 6])),
                _ => {}
            }
            i += cfg[i] as usize;
        }
        if bluetooth.is_some() {
            super::wireless::register_usb_bt(self.host,slot,vid,pid,0xe0,1,1);
        }
        let fallback = first_interface.unwrap_or(device_codes);
        let (driver, interface, class) = if is_hub { ("usb-hub", 0, 9) }
        else if let Some(k) = kind { (if k == Kind::Keyboard {"usb-keyboard"} else {"usb-mouse"}, iface?, 3) }
        else if bin.is_some() && bout.is_some() { ("usb-bot", bot_iface, 8) }
        else if let Some((id,_)) = uas_if { ("usb-uas", id, 8) }
        else if let Some(id)=bluetooth { ("",id,0xe0) }
        else { ("", fallback.0, fallback.1) };
        let (subclass, prog_if) = if class == 0xe0 && bluetooth.is_some() {
            (1, 1)
        } else if (interface, class) == (fallback.0, fallback.1) {
            (fallback.2, fallback.3)
        } else { (0, 0) };
        let mut path = alloc::vec![dev.root as u8];
        let mut route = dev.route;
        while route != 0 { path.push((route & 15) as u8); route >>= 4; }
        let identity = hkos_kernel::kmod::DeviceIdentityInput {
            location: hkos_kernel::kmod::BusLocation::Usb { host_bus:self.host, port_route:path, interface },
            parent_id:Some(self.parent.clone()),vendor_id:vid,device_id:pid,revision,class,
            subsys_vendor_id:0,subsys_device_id:0,subclass,prog_if,serial:None,capabilities:Vec::new()
        };
        let binding = super::pnp::stage(identity,driver);
        if driver.is_empty() && !is_hub {
            super::peripherals::register_usb_peripheral(self.host, slot, vid, pid, fallback.1, fallback.2, fallback.3);
        }
        let result = (|| {
        if is_hub { crate::kprintln!("HKOS_USB_HUB port={} route={:#x} slot={} speed={} id={:04x}:{:04x}", port + 1, dev.route, slot, speed, vid, pid); return self.setup_hub(slot, input, cfg_val); }
        crate::kprintln!("HKOS_USB_DEVICE port={} route={:#x} slot={} speed={} id={:04x}:{:04x} hid={}", port + 1, dev.route, slot, speed, vid, pid,
            match kind { Some(Kind::Keyboard) => "keyboard", Some(Kind::Mouse) => "mouse", None => "none" });
        if let (Some(i), Some(o)) = (bin, bout) { if kind.is_none() { return self.setup_msc(slot, speed, port, input, cfg_val, i, o); } }
        if let (Some(ifc), Some(c), Some(st), Some(di), Some(dout)) = (uas_if, uas[1], uas[2], uas[3], uas[4]) { if kind.is_none() { return self.setup_uas(slot, speed, port, input, cfg_val, ifc, [c, st, di, dout]); } }
        let (Some(iface), Some(kind), Some((epn, mpsz, interval))) = (iface, kind, ep) else { return Some(()); };
        if !self.control(slot, 0x00, 9, cfg_val as u16, 0, 0, 0) { return None; }
        let _ = self.control(slot, 0x21, 0x0B, 0, iface as u16, 0, 0); // SET_PROTOCOL boot
        let _ = self.control(slot, 0x21, 0x0A, 0, iface as u16, 0, 0); // SET_IDLE
        let dci = epn * 2 + 1;
        let ring = Ring::new()?;
        let ival = match speed { 3 | 4 => (interval.clamp(1, 16) - 1) as u32, _ => { let mut f = interval.max(1) as u32 * 8; let mut l = 0; while f > 1 { f >>= 1; l += 1; } l.clamp(3, 10) } };
        unsafe {
            core::ptr::write_bytes(phys_ptr::<u8>(input), 0, 4096);
            write_volatile(self.ctx(input, 0).add(1), 1 | (1 << dci));
            self.write_slot_ctx(input, slot, dci as u32);
            let e = self.ctx(input, 1 + dci as usize);
            write_volatile(e, ival << 16); write_volatile(e.add(1), (3 << 1) | (7 << 3) | ((mpsz as u32) << 16));
            write_volatile(e.add(2), ring.phys as u32 | 1); write_volatile(e.add(3), (ring.phys >> 32) as u32); write_volatile(e.add(4), 8 | ((mpsz as u32) << 16));
        }
        self.command(input as u32, (input >> 32) as u32, 0, (12 << 10) | (slot as u32) << 24)?;
        let hb = frame::alloc()?;
        self.hids.push(Hid { input_context: input, output_context: out, descriptors: buf, slot, dci, kind, ring, buf: hb, prev: [0; 8], pending: false });
        Some(())
        })();
        if let Some(disk) = self.mscs.iter_mut().rev().find(|x| x.slot == slot && !x.gone) {
            disk.context = Some([input,out,buf]);
        }
        if let Some(binding) = binding {
            if !driver.is_empty() && (class != 8 || result.is_none() || !self.mscs.iter().any(|m| m.slot == slot && !m.gone)) {
                binding.finish(result.is_some() && (is_hub || self.hids.iter().any(|h|h.slot == slot)));
            }
            self.bindings.insert(slot,binding);
        }
        result
    }

    /// USB 2.0 / 3.x hub: mark the slot as a hub, power and reset each port, enumerate what is attached.
    fn setup_hub(&mut self, slot: u8, input: u64, cfg_val: u8) -> Option<()> {
        let d = self.devs[slot as usize];
        if d.depth >= 5 { crate::kprintln!("HKOS_USB_HUB too deep"); return None; }
        if !self.control(slot, 0x00, 9, cfg_val as u16, 0, 0, 0) { return None; }
        let ss = d.speed >= 4; let buf = frame::alloc()?;
        if ss { let _ = self.control(slot, 0x20, 12, d.depth as u16, 0, 0, 0); } // SET_HUB_DEPTH
        if !self.control(slot, 0xA0, 6, if ss { 0x2A00 } else { 0x2900 }, 0, buf, 12) { return None; }
        let hd = unsafe { core::slice::from_raw_parts(phys_ptr::<u8>(buf), 12) };
        let (nports, pwr) = ((hd[2] as u32).min(15), hd[5] as u64 * 2);
        if nports == 0 { return None; }
        let ttt = if d.speed == 3 { ((u16::from_le_bytes([hd[3], hd[4]]) >> 5) & 3) as u32 } else { 0 };
        { let x = &mut self.devs[slot as usize]; x.hub_ports = nports; x.tt = (x.tt & 0xFFFF) | (ttt << 16); }
        unsafe { core::ptr::write_bytes(phys_ptr::<u8>(input), 0, 4096); write_volatile(self.ctx(input, 0).add(1), 1); self.write_slot_ctx(input, slot, 1); }
        // Evaluate Context: tell the xHC this slot is a hub (ports, TT think time).
        self.command(input as u32, (input >> 32) as u32, 0, (13 << 10) | (slot as u32) << 24)?;
        for p in 1..=nports { let _ = self.control(slot, 0x23, 3, 8, p as u16, 0, 0); } // PORT_POWER
        spin_ms(pwr.max(20) + 20);
        crate::kprintln!("HKOS_USB_HUB_OK slot={} ports={}", slot, nports);
        self.hubs.push(HubPoll { slot, buffer: buf, port: 1 });
        for p in 1..=nports {
            if let Some(status) = self.hub_status(slot, buf, p) {
                if status & 1 != 0 { self.attach_child(slot, buf, p); }
                else if status & (1<<16) != 0 { self.clear_connection(slot, p); }
            }
        }
        Some(())
    }

    fn hub_status(&mut self, slot:u8, buf:u64, port:u32) -> Option<u32> {
        if !self.control(slot, 0xA3, 0, 0, port as u16, buf, 4) { return None; }
        Some(unsafe { read_volatile(phys_ptr::<u32>(buf)) })
    }

    fn clear_connection(&mut self, slot:u8, port:u32) -> bool {
        self.control(slot, 0x23, 1, 16, port as u16, 0, 0)
    }

    fn attach_child(&mut self, slot:u8, buf:u64, p:u32) {
        let d = self.devs[slot as usize];
        if d.depth >= 5 || p == 0 || p > d.hub_ports { return; }
        // Never block the scheduler under the controller's IRQ-disabling lock.
        if !self.clear_connection(slot, p) || !self.control(slot, 0x23, 3, 4, p as u16, 0, 0) { return; }
        let mut v = 0;
        for _ in 0..50 {
            spin_ms(10);
            let Some(status) = self.hub_status(slot, buf, p) else { return };
            if status & 1 == 0 { return; }
            v = status;
            if v & 0x12 == 2 { break; }
        }
        if v & 0x12 != 2 { return; }
        let _ = self.control(slot, 0x23, 1, 20, p as u16, 0, 0);
        spin_ms(10);
        let speed = if d.speed >= 4 { 4 } else if v & (1<<9) != 0 { 2 } else if v & (1<<10) != 0 { 3 } else { 1 };
        let tt = if d.speed == 3 && speed < 3 { slot as u32 | (p<<8) } else if speed < 3 { d.tt & 0xffff } else { 0 };
        let child = Dev { route:d.route | (p << (4*d.depth)), root:d.root, speed, tt, hub_ports:0, depth:d.depth+1 };
        if self.enumerate(child).is_none() { crate::kprintln!("HKOS_USB_HUB port {} setup failed", p); }
    }

    // One control transfer per cycle, rotating across hubs and downstream ports.
    // Reuse the descriptor DMA page instead of allocating on every poll.
    fn poll_hubs(&mut self) -> (Vec<usize>,Vec<usize>) {
        let (mut added,mut gone)=(Vec::new(),Vec::new());
        let now=crate::time::uptime_ms();
        if self.hubs.is_empty() || now < self.next_poll { return (added,gone); }
        self.next_poll=now+40;
        self.hub_cursor %= self.hubs.len();
        let h=&mut self.hubs[self.hub_cursor];
        self.hub_cursor+=1;
        let (slot,buf,p)=(h.slot,h.buffer,h.port);
        let d=self.devs[slot as usize];
        h.port=if p>=d.hub_ports {1} else {p+1};
        let Some(status)=self.hub_status(slot,buf,p) else {return (added,gone)};
        if status & (1<<16)==0 { return (added,gone); }
        if !self.clear_connection(slot,p) {return (added,gone)}
        let prefix=d.route | (p << (4*d.depth));
        let mask=(1u32 << (4*(d.depth+1)))-1;
        self.retire_branch(d.root,prefix,mask,&mut gone);
        if status & 1 != 0 {
            spin_ms(100);
            if self.hub_status(slot,buf,p).is_some_and(|v|v&1!=0) {
                let before=self.mscs.len();
                self.attach_child(slot,buf,p);
                self.probe_new(before,d.root,&mut added);
            }
        }
        (added,gone)
    }

    fn retire_branch(&mut self,root:u32,prefix:u32,mask:u32,gone:&mut Vec<usize>) {
        let mut slots: Vec<_>=(1..self.devs.len()).filter(|&i|{
            let d=self.devs[i];
            d.root==root && d.route & mask == prefix && self.ep0[i].is_some()
        }).collect();
        slots.sort_unstable_by_key(|&i|core::cmp::Reverse(self.devs[i].depth));
        for i in slots {
            let slot=i as u8;
            self.hubs.retain(|h|h.slot!=slot);
            super::wireless::unregister_usb_bt(self.host,slot);
            super::peripherals::unregister_usb_peripheral(self.host, slot);
            if let Some(binding)=self.bindings.remove(&slot){binding.unplug();}
            for (m,x) in self.mscs.iter_mut().enumerate(){
                if x.slot==slot && !x.gone {x.gone=true;gone.push(m);}
            }
            for h in self.hids.iter().filter(|h|h.slot==slot){
                if h.kind==Kind::Keyboard {
                    let mut out=[0u8;64];
                    let n=hkos_kernel::keymap::hid_report_diff(&h.prev,&[0;8],&mut out);
                    for &b in &out[..n]{super::ps2::scancode(b);}
                } else if h.prev[0]&7!=0 {crate::ui::desktop::on_mouse(0,0,0);}
            }
            // Stop routing transfers before waiting. A timed-out controller
            // may still DMA into its slot, so never recycle those frames.
            let hid = self.hids.iter().position(|h|h.slot==slot)
                .map(|index| self.hids.swap_remove(index));
            let stopped = self.command(0,0,0,(10<<10)|(slot as u32)<<24)
                .is_some_and(|e| e.kind == 33 && e.slot == slot);
            let ep0 = self.ep0[i].take();
            // Keep the disk index as a tombstone. A replacement may reuse
            // this controller slot but must never inherit the old disk handle.
            if let Some(disk) = self.mscs.iter_mut().find(|x| x.slot == slot) {
                disk.slot = 0;
                disk.gone = true;
                if stopped {
                    if let (Some(context), Some(control)) = (disk.context.take(), ep0.as_ref()) {
                        unsafe { write_volatile(phys_ptr::<u64>(self.dcbaa).add(i), 0); }
                        for page in context { frame::free(page); }
                        for page in [control.phys,disk.in_ring.phys,disk.out_ring.phys,disk.small] {
                            frame::free(page);
                        }
                        frame::free_order(disk.buf,4);
                        let mut pages = 23;
                        if let Some(uas) = disk.uas.take() {
                            frame::free(uas.cmd.phys);
                            frame::free(uas.st.phys);
                            pages += 2;
                            for page in uas.stream_pages {
                                if page != 0 { frame::free(page); pages += 1; }
                            }
                        }
                        disk.buf = 0;
                        disk.small = 0;
                        crate::kprintln!("HKOS_MSC_DMA_RELEASED slot={} pages={}", slot,pages);
                    }
                } else {
                    crate::kprintln!("HKOS_MSC_DMA_RETAINED slot={} reason=disable_failed",slot);
                }
            }
            if let (Some(h),Some(control)) = (hid,ep0) {
                if stopped {
                    unsafe { write_volatile(phys_ptr::<u64>(self.dcbaa).add(i), 0); }
                    for page in [h.ring.phys,h.buf,h.input_context,h.output_context,h.descriptors,control.phys] {
                        frame::free(page);
                    }
                    crate::kprintln!("HKOS_HID_DMA_RELEASED slot={} pages=6",slot);
                } else {
                    crate::kprintln!("HKOS_HID_DMA_RETAINED slot={} reason=disable_failed",slot);
                }
            }
            self.devs[i]=Dev::NONE;
        }
    }

    fn probe_new(&mut self,before:usize,root:u32,added:&mut Vec<usize>) {
        for m in before..self.mscs.len() {
            if self.msc_probe(m) {
                #[cfg(debug_assertions)]
                if let Some(old) = self.mscs[..before].iter().rposition(|d| d.gone && d.slot == 0 && d.sectors != 0) {
                    let mut sentinel = [0xa5; 512];
                    assert!(!self.msc_rw(old, 0, DiskIo::Read(&mut sentinel)));
                    assert_eq!(sentinel, [0xa5; 512]);
                    assert!(!self.msc_rw(old, 0, DiskIo::Write(&[])));
                    assert!(!self.msc_cmd(old, &hkos_kernel::usb_msc::sync_cache10(), false, 0));
                    crate::kprintln!("HKOS_USB_STALE_REJECTED old={} new={}", old, m);
                }
                let x=&self.mscs[m];
                crate::kprintln!("HKOS_USB_HOTPLUG added port={} sectors={} model='{}'",root,x.sectors,x.model);
                added.push(m);
            } else { self.mscs[m].gone=true; }
        }
    }
    fn setup_msc(&mut self, slot: u8, _speed: u32, port: u32, input: u64, cfg_val: u8, (iep, imps): (u8, u16), (oep, omps): (u8, u16)) -> Option<()> {
        if !self.control(slot, 0x00, 9, cfg_val as u16, 0, 0, 0) { return None; }
        let (in_dci, out_dci) = ((iep & 0xF) * 2 + 1, (oep & 0xF) * 2);
        let (in_ring, out_ring) = (Ring::new()?, Ring::new()?);
        unsafe {
            core::ptr::write_bytes(phys_ptr::<u8>(input), 0, 4096);
            write_volatile(self.ctx(input, 0).add(1), 1 | (1 << in_dci) | (1 << out_dci));
            self.write_slot_ctx(input, slot, in_dci.max(out_dci) as u32);
            for (dci, ty, mps, r) in [(in_dci, 6u32, imps, &in_ring), (out_dci, 2u32, omps, &out_ring)] {
                let e = self.ctx(input, 1 + dci as usize);
                write_volatile(e.add(1), (3 << 1) | (ty << 3) | ((mps as u32) << 16));
                write_volatile(e.add(2), r.phys as u32 | 1); write_volatile(e.add(3), (r.phys >> 32) as u32); write_volatile(e.add(4), 3072);
            }
        }
        self.command(input as u32, (input >> 32) as u32, 0, (12 << 10) | (slot as u32) << 24)?;
        let buf = frame::alloc_order(4)?; let small = frame::alloc()?; // 64 KiB data (64 KiB aligned: no TRB boundary crossing), CBW/CSW page
        self.mscs.push(Msc { context: None, uas: None, slot, in_dci, out_dci, in_ep: iep, out_ep: oep, in_ring, out_ring, buf, small, tag: 1, sectors: 0, model: alloc::string::String::new(), gone: false });
        crate::kprintln!("HKOS_USB_MSC port={} slot={} bulk_in={:#x} bulk_out={:#x}", port + 1, slot, iep, oep);
        Some(())
    }
    /// UAS device: configure the 4 bulk pipes; at SuperSpeed the status/data pipes use one stream (ID 1 = command tag).
    fn setup_uas(&mut self, slot: u8, speed: u32, port: u32, input: u64, cfg_val: u8, (ifc, alt): (u8, u8), eps: [(u8, u16, u8); 4]) -> Option<()> {
        if !self.control(slot, 0x00, 9, cfg_val as u16, 0, 0, 0) { return None; }
        if alt != 0 && !self.control(slot, 0x01, 11, alt as u16, ifc as u16, 0, 0) { return None; }
        let streams = speed >= 4;
        if streams && eps[1..].iter().any(|e| e.2 == 0) { crate::kprintln!("HKOS_USB_UAS needs streams but device reports none"); return None; }
        let dci = |a: u8| (a & 0xF) * 2 + if a & 0x80 != 0 { 1 } else { 0 };
        let mut stream_pages = [0u64;3];
        let rings = [Ring::new()?, Ring::new()?, Ring::new()?, Ring::new()?];
        let mut mask = 1u32; let mut maxd = 0;
        unsafe {
            core::ptr::write_bytes(phys_ptr::<u8>(input), 0, 4096);
            for (k, e) in eps.iter().enumerate() {
                let d = dci(e.0); mask |= 1 << d; maxd = maxd.max(d);
                let c = self.ctx(input, 1 + d as usize); let ty = if e.0 & 0x80 != 0 { 6u32 } else { 2 };
                write_volatile(c.add(1), (3 << 1) | (ty << 3) | ((e.1 as u32) << 16)); write_volatile(c.add(4), 3072);
                if streams && k > 0 {
                    // Primary stream context array: 4 entries (MaxPStreams=1), entry 1 = our ring, SCT=1, DCS=1.
                    let sca = frame::alloc()?; stream_pages[k-1] = sca; core::ptr::write_bytes(phys_ptr::<u8>(sca), 0, 4096);
                    write_volatile(phys_ptr::<u64>(sca + 16), rings[k].phys | (1 << 1) | 1);
                    write_volatile(c, (1 << 10) | (1 << 15)); write_volatile(c.add(2), sca as u32); write_volatile(c.add(3), (sca >> 32) as u32);
                } else { write_volatile(c.add(2), rings[k].phys as u32 | 1); write_volatile(c.add(3), (rings[k].phys >> 32) as u32); }
            }
            write_volatile(self.ctx(input, 0).add(1), mask);
            self.write_slot_ctx(input, slot, maxd as u32);
        }
        self.command(input as u32, (input >> 32) as u32, 0, (12 << 10) | (slot as u32) << 24)?;
        let [cmd, st, di, dout] = rings;
        let buf = frame::alloc_order(4)?; let small = frame::alloc()?;
        self.mscs.push(Msc { context: None, uas: Some(Uas { stream_pages, cmd_dci: dci(eps[0].0), st_dci: dci(eps[1].0), cmd, st, streams }), slot, in_dci: dci(eps[2].0), out_dci: dci(eps[3].0), in_ep: eps[2].0, out_ep: eps[3].0, in_ring: di, out_ring: dout, buf, small, tag: 1, sectors: 0, model: alloc::string::String::new(), gone: false });
        crate::kprintln!("HKOS_USB_UAS port={} slot={} streams={}", port + 1, slot, streams);
        Some(())
    }
    /// Wait until every TRB in `ptrs` completed; events are matched by TRB address (no lost completions when several are queued).
    fn wait_all(&mut self, ptrs: &[u64], ms: u64) -> Option<Vec<Event>> {
        let end = crate::time::uptime_ms() + ms; let mut got: Vec<Option<Event>> = ptrs.iter().map(|_| None).collect();
        loop {
            while let Some(e) = self.next_event() { if e.kind == 32 { if let Some(k) = ptrs.iter().position(|&p| p == e.ptr) { got[k] = Some(e); continue; } self.hid_event(&e); } }
            if got.iter().all(|g| g.is_some()) { return Some(got.into_iter().map(|g| g.unwrap()).collect()); }
            if crate::time::uptime_ms() > end { return None; }
            core::hint::spin_loop();
        }
    }
    /// One UAS command (tag/stream 1). Strict: transport error, non-GOOD status or short data = false.
    fn uas_cmd(&mut self, m: usize, cdb: &[u8], inp: bool, len: u32) -> bool {
        use hkos_kernel::usb_msc as u;
        let (slot, small, buf, ddci) = { let x = &self.mscs[m]; (x.slot, x.small, x.buf, if inp { x.in_dci } else { x.out_dci }) };
        let iu = u::uas_command_iu(1, cdb); unsafe { core::ptr::copy_nonoverlapping(iu.as_ptr(), phys_ptr::<u8>(small), 32); core::ptr::write_bytes(phys_ptr::<u8>(small + 256), 0, 64); }
        let streams = self.mscs[m].uas.as_ref().unwrap().streams; let sid = if streams { 1u32 << 16 } else { 0 };
        let st_dci = self.mscs[m].uas.as_ref().unwrap().st_dci; let cmd_dci = self.mscs[m].uas.as_ref().unwrap().cmd_dci;
        let push_st = |hc: &mut Self| { let p = hc.mscs[m].uas.as_mut().unwrap().st.push((small + 256) as u32, ((small + 256) >> 32) as u32, 64, (1 << 10) | (1 << 5) | (1 << 2)); w32(hc.db + slot as u64 * 4, st_dci as u32 | sid); p };
        let push_data = |hc: &mut Self| { let r = if inp { &mut hc.mscs[m].in_ring } else { &mut hc.mscs[m].out_ring }; let p = r.push(buf as u32, (buf >> 32) as u32, len, (1 << 10) | (1 << 5) | (1 << 2)); w32(hc.db + slot as u64 * 4, ddci as u32 | sid); p };
        let sp = push_st(self);
        let dp = if streams && len > 0 { Some(push_data(self)) } else { None };
        let cp = self.mscs[m].uas.as_mut().unwrap().cmd.push(small as u32, (small >> 32) as u32, 32, (1 << 10) | (1 << 5)); w32(self.db + slot as u64 * 4, cmd_dci as u32);
        let mut ptrs = alloc::vec![cp, sp]; if let Some(d) = dp { ptrs.push(d); }
        let Some(ev) = self.wait_all(&ptrs, 10_000) else { return false };
        if ev.iter().any(|e| e.code != 1 && e.code != 13) { return false; }
        let moved = |e: &Event| len - (e.d2 & 0xFF_FFFF).min(len);
        let mut data_ok = len == 0 || dp.is_some() && moved(&ev[2]) == len;
        let mut status = unsafe { core::slice::from_raw_parts(phys_ptr::<u8>(small + 256), 64) }.to_vec();
        if !streams && (status[0] == u::UAS_READ_READY || status[0] == u::UAS_WRITE_READY) {
            // High-speed UAS: device announced the data phase; then the Sense IU follows.
            let sp2 = push_st(self); let dp2 = if len > 0 { Some(push_data(self)) } else { None };
            let mut ptrs = alloc::vec![sp2]; if let Some(d) = dp2 { ptrs.push(d); }
            let Some(ev) = self.wait_all(&ptrs, 10_000) else { return false };
            if ev.iter().any(|e| e.code != 1 && e.code != 13) { return false; }
            data_ok = len == 0 || moved(&ev[1]) == len;
            status = unsafe { core::slice::from_raw_parts(phys_ptr::<u8>(small + 256), 64) }.to_vec();
        }
        data_ok && u::uas_sense_ok(&status, 1)
    }
    /// One bulk transfer; returns bytes moved.
    fn bulk(&mut self, m: usize, inp: bool, phys: u64, len: u32) -> Option<u32> {
        let (slot, dci) = { let x = &self.mscs[m]; (x.slot, if inp { x.in_dci } else { x.out_dci }) };
        let r = if inp { &mut self.mscs[m].in_ring } else { &mut self.mscs[m].out_ring };
        let p = r.push(phys as u32, (phys >> 32) as u32, len, (1 << 10) | (1 << 5) | (1 << 2));
        w32(self.db + slot as u64 * 4, dci as u32);
        match self.wait(p, 10_000) { Some(e) if e.code == 1 || e.code == 13 => Some(len - (e.d2 & 0xFF_FFFF).min(len)), Some(e) if e.code == 6 => { self.clear_stall(m, inp); None } _ => None }
    }
    /// Recover a halted bulk endpoint: Reset Endpoint, Set TR Dequeue to our enqueue point, CLEAR_FEATURE(HALT).
    fn clear_stall(&mut self, m: usize, inp: bool) {
        let x = &self.mscs[m]; let (slot, dci, ep) = (x.slot, if inp { x.in_dci } else { x.out_dci }, if inp { x.in_ep } else { x.out_ep });
        let r = if inp { &x.in_ring } else { &x.out_ring }; let deq = (r.phys + r.idx as u64 * 16) | r.cycle as u64;
        let _ = self.command(0, 0, 0, (14 << 10) | (dci as u32) << 16 | (slot as u32) << 24);
        let _ = self.command(deq as u32, (deq >> 32) as u32, 0, (16 << 10) | (dci as u32) << 16 | (slot as u32) << 24);
        let _ = self.control(slot, 0x02, 1, 0, ep as u16, 0, 0);
    }
    /// BOT command: CBW, optional data stage via the 64 KiB buffer, CSW. Strict: any failure/residue = false.
    fn msc_cmd(&mut self, m: usize, cdb: &[u8], inp: bool, len: u32) -> bool {
        use hkos_kernel::usb_msc as u;
        if len > 65536 { return false; }
        if !self.mscs.get(m).is_some_and(|disk| !disk.gone && disk.slot != 0) { return false; }
        if self.mscs[m].uas.is_some() { return self.uas_cmd(m, cdb, inp, len); }
        let tag = { let x = &mut self.mscs[m]; x.tag = x.tag.wrapping_add(1); x.tag }; let small = self.mscs[m].small; let buf = self.mscs[m].buf;
        let c = u::cbw(tag, len, inp, 0, cdb); unsafe { core::ptr::copy_nonoverlapping(c.as_ptr(), phys_ptr::<u8>(small), 31); }
        if self.bulk(m, false, small, 31) != Some(31) { return false; }
        let data_ok = len == 0 || self.bulk(m, inp, buf, len) == Some(len);
        let Some(n) = self.bulk(m, true, small + 64, 13).or_else(|| self.bulk(m, true, small + 64, 13)) else { return false };
        let csw = unsafe { core::slice::from_raw_parts(phys_ptr::<u8>(small + 64), n as usize) };
        data_ok && u::check_csw(csw, tag).is_ok()
    }
    fn msc_probe(&mut self, m: usize) -> bool {
        let ok = self.probe_capacity(m) && self.mscs[m].sectors != 0;
        if let Some(binding) = self.bindings.get(&self.mscs[m].slot) { binding.finish(ok); }
        ok
    }
    fn probe_capacity(&mut self, m: usize) -> bool {
        use hkos_kernel::usb_msc as u;
        let buf = self.mscs[m].buf;
        if self.msc_cmd(m, &u::inquiry(), true, 36) { self.mscs[m].model = u::inquiry_name(unsafe { core::slice::from_raw_parts(phys_ptr::<u8>(buf), 36) }); }
        let mut ready = false;
        for _ in 0..20 { if self.msc_cmd(m, &u::test_unit_ready(), false, 0) { ready = true; break; } let _ = self.msc_cmd(m, &u::request_sense(), true, 18); spin_ms(50); }
        if !ready { return false; }
        let mut cap = if self.msc_cmd(m, &u::read_capacity10(), true, 8) { u::parse_capacity10(unsafe { core::slice::from_raw_parts(phys_ptr::<u8>(buf), 8) }) } else { None };
        if cap.is_none() && self.msc_cmd(m, &u::read_capacity16(), true, 32) { cap = u::parse_capacity16(unsafe { core::slice::from_raw_parts(phys_ptr::<u8>(buf), 32) }); }
        match cap { Some((n, 512)) => { self.mscs[m].sectors = n; true } Some((_, bs)) => { crate::kprintln!("HKOS_USB_MSC unsupported block size {}", bs); false } None => false }
    }
    fn msc_rw(&mut self, m: usize, mut lba: u64, mut data: DiskIo<'_>) -> bool {
        use hkos_kernel::usb_msc as u;
        let Some(disk) = self.mscs.get(m) else { return false; };
        let (write, len) = match &data {
            DiskIo::Read(dst) => (false, dst.len()),
            DiskIo::Write(src) => (true, src.len()),
        };
        if disk.gone || disk.slot == 0 || len % 512 != 0 ||
            !lba.checked_add((len / 512) as u64).is_some_and(|end| end <= disk.sectors) {
            return false;
        }
        // HC stays locked through the transfer. Only the fixed DMA window is device-visible.
        let buf = disk.buf;
        let limit = (u::MAX_SECTORS_PER_CMD * 512) as usize;
        for start in (0..len).step_by(limit) {
            let bytes = (len - start).min(limit);
            let sectors = bytes / 512;
            let (cdb, cl) = u::rw(write, lba, sectors as u16);
            if let DiskIo::Write(src) = &data {
                unsafe { core::ptr::copy_nonoverlapping(src[start..].as_ptr(), phys_ptr::<u8>(buf), bytes); }
            }
            if !self.msc_cmd(m, &cdb[..cl], !write, bytes as u32) { return false; }
            if let DiskIo::Read(dst) = &mut data {
                unsafe { core::ptr::copy_nonoverlapping(phys_ptr::<u8>(buf), dst[start..].as_mut_ptr(), bytes); }
            }
            lba += sectors as u64;
        }
        true
    }
}

enum DiskIo<'a> {
    Read(&'a mut [u8]),
    Write(&'a [u8]),
}

/// A USB stick / disk behind an xHCI controller, addressed through `HC`.
pub struct UsbDisk { hc: usize, m: usize, pub sectors: u64, pub model: alloc::string::String }
impl UsbDisk {
    pub fn is(&self, hc: usize, m: usize) -> bool { self.hc == hc && self.m == m }
    pub fn read(&mut self, lba: u64, out: &mut [u8]) -> bool { if out.len() % 512 != 0 { return false; } HC.lock().get_mut(self.hc).is_some_and(|h| h.msc_rw(self.m, lba, DiskIo::Read(out))) }
    pub fn write(&mut self, lba: u64, d: &[u8]) -> bool { if d.len() % 512 != 0 { return false; } HC.lock().get_mut(self.hc).is_some_and(|h| h.msc_rw(self.m, lba, DiskIo::Write(d))) }
    pub fn flush(&mut self) -> bool { HC.lock().get_mut(self.hc).is_some_and(|h| { let m = self.m; h.msc_cmd(m, &hkos_kernel::usb_msc::sync_cache10(), false, 0) }) }
}

fn init_one(bar: u64, host:u8, parent:alloc::string::String) -> Option<Xhci> {
    let cap = crate::mm::paging::map_mmio(bar, 0x10000).ok()?;
    let caplen = r32(cap) & 0xFF; let hcs1 = r32(cap + 4); let hcs2 = r32(cap + 8); let hcc1 = r32(cap + 0x10);
    let op = cap + caplen as u64; let db = cap + (r32(cap + 0x14) & !3) as u64; let rt = cap + (r32(cap + 0x18) & !0x1F) as u64;
    // BIOS hand-off (USB legacy support capability).
    let mut x = ((hcc1 >> 16) & 0xFFFF) as u64 * 4;
    while x != 0 {
        let v = r32(cap + x);
        if v & 0xFF == 1 { w32(cap + x, v | (1 << 24)); let end = crate::time::uptime_ms() + 1000; while r32(cap + x) & (1 << 16) != 0 && crate::time::uptime_ms() < end {} w32(cap + x + 4, 0); }
        let next = (v >> 8) & 0xFF; if next == 0 { break; } x += next as u64 * 4;
    }
    w32(op, r32(op) & !1); let end = crate::time::uptime_ms() + 100; while r32(op + 4) & 1 == 0 && crate::time::uptime_ms() < end {}
    w32(op, 2); let end = crate::time::uptime_ms() + 1000;
    while (r32(op) & 2 != 0 || r32(op + 4) & (1 << 11) != 0) && crate::time::uptime_ms() < end {}
    if r32(op + 4) & (1 << 11) != 0 { return None; }
    let slots = hcs1 & 0xFF; w32(op + 0x38, slots);
    let dcbaa = frame::alloc()?; unsafe { core::ptr::write_bytes(phys_ptr::<u8>(dcbaa), 0, 4096); }
    let sp = ((hcs2 >> 27) & 0x1F) | (((hcs2 >> 21) & 0x1F) << 5);
    if sp > 0 {
        let arr = frame::alloc()?;
        for i in 0..sp.min(512) as usize { let f = frame::alloc()?; unsafe { core::ptr::write_bytes(phys_ptr::<u8>(f), 0, 4096); write_volatile(phys_ptr::<u64>(arr).add(i), f); } }
        unsafe { write_volatile(phys_ptr::<u64>(dcbaa), arr); }
    }
    w64(op + 0x30, dcbaa);
    let cmd = Ring::new()?; w64(op + 0x18, cmd.phys | 1);
    let ev = frame::alloc()?; unsafe { core::ptr::write_bytes(phys_ptr::<u8>(ev), 0, 4096); }
    let erst = frame::alloc()?; unsafe { let e = phys_ptr::<u32>(erst); write_volatile(e as *mut u64, ev); write_volatile(e.add(2), RING as u32); write_volatile(e.add(3), 0); }
    let ir = rt + 0x20; w32(ir + 8, 1); w64(ir + 0x18, ev); w64(ir + 0x10, erst); w32(ir, 0);
    w32(op, 1); // run
    let end = crate::time::uptime_ms() + 100; while r32(op + 4) & 1 != 0 && crate::time::uptime_ms() < end {}
    if r32(op + 4) & 1 != 0 { return None; }
    const NONE: Option<Ring> = None;
    Some(Xhci { hubs: Vec::new(), hub_cursor: 0, next_poll: 0, host, parent, bindings: alloc::collections::BTreeMap::new(), op, rt, db, ports: (hcs1 >> 24) & 0xFF, ctx64: hcc1 & 4 != 0, dcbaa, cmd, ev, ev_idx: 0, ev_cycle: 1, ep0: [NONE; 256], hids: Vec::new(), mscs: Vec::new(), devs: [Dev::NONE; 256] })
}

pub fn has_keyboard() -> bool {
    HC.lock().iter().any(|hc| hc.hids.iter().any(|hid| hid.kind == Kind::Keyboard))
}

pub fn init() -> usize {
    let devs: Vec<_> = super::pci::DEVICES.lock().iter().filter(|d| d.class == 0x0C && d.subclass == 3 && d.prog_if == 0x30).copied().collect();
    let mut hcs = Vec::new(); let mut hid = 0; let mut usb_disks = Vec::new();
    for d in devs {
        let lo = super::pci::read32(d.bus, d.dev, d.func, 0x10);
        let bar = (lo as u64 & !0xF) | if lo & 0x6 == 0x4 { (super::pci::read32(d.bus, d.dev, d.func, 0x14) as u64) << 32 } else { 0 };
        if bar == 0 { continue; }
        let Ok(host) = u8::try_from(hcs.len()) else { break };
        let Some(mut hc) = super::pnp::install(d, "xhci", || {
            let cmd = super::pci::read32(d.bus, d.dev, d.func, 0x04);
            super::pci::write32(d.bus, d.dev, d.func, 0x04, cmd | 0x6);
            init_one(bar, host, super::pnp::parent(d))
        }) else { crate::kprintln!("HKOS_XHCI init failed"); continue; };
        crate::sched::sleep_ms(50); // let ports report connections
        for p in 0..hc.ports { let _ = hc.setup_port(p); }
        hid += hc.hids.len();
        for m in 0..hc.mscs.len() { if hc.msc_probe(m) { let x = &hc.mscs[m]; crate::kprintln!("HKOS_USB_DISK sectors={} ({} MiB) model='{}'", x.sectors, x.sectors / 2048, x.model); usb_disks.push(UsbDisk { hc: hcs.len(), m, sectors: x.sectors, model: x.model.clone() }); } }
        crate::kprintln!("HKOS_XHCI_OK ports={} hid_devices={} storage={}", hc.ports, hc.hids.len(), hc.mscs.len());
        hc.requeue(); hcs.push(hc);
    }
    *HC.lock() = hcs;
    // Added after boot-time persistence selection: USB disks are never auto-formatted; the installer and file tools see them.
    for d in usb_disks {
        #[cfg(feature = "usb-storage-test")]
        verify_disposable_disk(&d);
        super::block::add(super::block::Disk::Usb(d));
    }
    crate::fs::foreign::refresh(); // boot-time USB disks get letters too
    if !HC.lock().is_empty() { crate::sched::spawn_kernel("usbd", usbd, 0, crate::sched::PRIO_IDLE_WORK); }
    hid
}
impl Xhci {
    /// Handle a root-port status change: enumerate a new device, or retire everything below a disconnected port.
    /// Returns (new mass-storage indices, retired mass-storage indices).
    fn port_change(&mut self, port: u32) -> (Vec<usize>, Vec<usize>) {
        let (mut added, mut gone) = (Vec::new(), Vec::new());
        if port >= self.ports { return (added, gone); }
        let pr = self.op + 0x400 + 0x10 * port as u64;
        let sc = r32(pr);
        w32(pr, (sc & !0x00FE_0002) | (sc & 0x00FE_0000)); // write-1-to-clear the change bits, never PED
        if sc & (1 << 17) == 0 { return (added, gone); }
        let root = port + 1;
        // A fast disconnect/reconnect may leave only one latched change bit.
        self.retire_branch(root,0,0,&mut gone);
        if sc & 1 != 0 {
            spin_ms(100);
            let before=self.mscs.len();
            let _=self.setup_port(port);
            self.probe_new(before,root,&mut added);
            self.requeue();
        } else {
            crate::kprintln!("HKOS_USB_HOTPLUG removed port={} disks={}", root, gone.len());
        }
        (added, gone)
    }
}
extern "C" fn usbd(_: u64) {
    #[cfg(feature = "usb-storage-test")]
    let mut held: Option<alloc::sync::Arc<crate::fs::OpenFile>> = None;
    loop {
        let mut changed: Vec<(usize, Vec<usize>, Vec<usize>, Vec<(u64, alloc::string::String)>)> = Vec::new();
        { let mut g = HC.lock(); for (i, hc) in g.iter_mut().enumerate() {
            let mut ports = Vec::new();
            while let Some(e) = hc.next_event() { if e.kind == 32 { hc.hid_event(&e); } else if e.kind == 34 { ports.push(((e.ptr >> 24) & 0xFF) as u32); } }
            // Change events can be consumed by command waits; the port's own change bit is the source of truth.
            for p in 0..hc.ports { if r32(hc.op + 0x400 + 0x10 * p as u64) & (1 << 17) != 0 && !ports.contains(&(p + 1)) { ports.push(p + 1); } }
            let mut queue=|hc:&Xhci,a:Vec<usize>,r:Vec<usize>| {
                if a.is_empty() && r.is_empty(){return}
                let info=a.iter().map(|&m|(hc.mscs[m].sectors,hc.mscs[m].model.clone())).collect();
                changed.push((i,a,r,info));
            };
            for p in ports {
                if p==0 {continue}
                let (a,r)=hc.port_change(p-1);
                queue(hc,a,r);
            }
            let (a,r)=hc.poll_hubs();
            queue(hc,a,r);
            hc.requeue();
        } }
        // Outside HC: block-list and partition updates do disk I/O that needs HC again.
        if !changed.is_empty() {
            for (hc, added, gone, info) in changed {
                for m in gone { if let Some(i) = super::block::remove_usb(hc, m) { crate::kprintln!("HKOS_DISK_REMOVED disk={}", i); } }
                for (m, (sectors, model)) in added.into_iter().zip(info) { let i = super::block::add(super::block::Disk::Usb(UsbDisk { hc, m, sectors, model })); crate::kprintln!("HKOS_DISK_ADDED disk={}", i); }
            }
            #[cfg(feature = "usb-storage-test")]
            if let Some(file) = &held {
                file.seek(0);
                if matches!(file.read(32), Err(crate::fs::FsError::Io)) {
                    crate::kprintln!("HKOS_USB_FD_REJECTED before-refresh");
                }
            }
            crate::fs::foreign::refresh();
            #[cfg(feature = "usb-storage-test")]
            {
                if let Some(file) = &held {
                    file.seek(0);
                    if matches!(file.read(32), Err(crate::fs::FsError::Io)) {
                        crate::kprintln!("HKOS_USB_FD_REJECTED after-refresh");
                    }
                }
                for drive in crate::fs::foreign::drives() {
                    let Some(base) = drive.vol.path else { continue; };
                    let path = alloc::format!("{}/./HKPROBE.TXT", base);
                    let Ok(file) = crate::fs::open(&path, 0) else { continue; };
                    let Ok(bytes) = file.read(32) else { continue; };
                    if bytes == b"HKOS-FIRST" && held.is_none() {
                        held = Some(file);
                        crate::kprintln!("HKOS_USB_FD_OPEN first");
                    } else if bytes == b"HKOS-SECOND" && held.is_some() {
                        crate::kprintln!("HKOS_USB_FD_OPEN second");
                    }
                }
            }
        }
        crate::sched::sleep_ms(4);
    }
}


// Only the explicit test kernel can write the marked, otherwise zero test extent.
#[cfg(feature = "usb-storage-test")]
fn verify_disposable_disk(disk: &UsbDisk) {
    if disk.sectors != 65536 || disk.model != "QEMU QEMU HARDDISK" { return; }
    let mut d = UsbDisk { hc: disk.hc, m: disk.m, sectors: disk.sectors, model: disk.model.clone() };
    let mut label = [0; 512];
    let magic = b"HKOS-QEMU-USB-SCRATCH-129";
    if !d.read(0, &mut label) || !label.starts_with(magic) || label[magic.len()..].iter().any(|&v| v != 0) { return; }
    let mut data = alloc::vec![0u8; 129 * 512];
    let start = d.sectors - 129;
    assert!(!d.read(u64::MAX, &mut label));
    assert!(!d.write(start + 1, &data));
    assert!(!d.write(start, &data[..511]));
    assert!(d.read(start, &mut data));
    let expected: Vec<u8> = (0..data.len()).map(|i| ((i * 17 + i / 512) % 251) as u8).collect();
    let blank = data.iter().all(|&b| b == 0);
    if blank {
        assert!(d.write(start, &expected) && d.flush());
        assert!(d.read(start, &mut data));
    }
    assert!(data == expected);
    crate::kprintln!("HKOS_USB_EXTENT_OK sectors=129 mode={}", if blank { "write" } else { "restore" });
}
