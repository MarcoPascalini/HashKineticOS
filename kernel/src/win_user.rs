// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! user32 + gdi32 for the HKOS Windows personality (no Wine). Window classes, HWNDs, message queues and
//! GDI drawing come from pure/win32_gui.rs; this file binds them to the Win32 calls, runs window procedures
//! through windows::run (callbacks in user mode), and publishes every visible top-level window's client
//! pixels (children composited in) to the desktop, which draws them inside Kinetic Glass frames and feeds
//! keyboard, mouse, resize and close back through INPUT. Built-in controls: BUTTON (WM_COMMAND on click)
//! and STATIC/EDIT drawn by HKOS (EDIT is display-only today). The desktop owns top-level placement and size.
use crate::arch::idt::TrapFrame;
use crate::process::Process;
use crate::sync::SpinLock;
use crate::syscall::{copy_in, copy_out};
use crate::windows::{self as w, arg, cstr, fail, get32, put32, with, Cont, Finish};
use crate::ui::{fb::Canvas, text::{self as tx, Face}};
use alloc::{collections::{BTreeMap, VecDeque}, format, string::String, sync::Arc, vec, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering};
use hkos_kernel::win32_gui::{self as g, Class, Msg, Obj};

/// A top-level window as the desktop sees it.
pub struct Shown { pub title: String, pub w: i32, pub h: i32, pub pixels: Vec<u32>, gen: u64 }
static SHOWN: SpinLock<BTreeMap<(u64, u64), Shown>> = SpinLock::new(BTreeMap::new());
static INPUT: SpinLock<BTreeMap<u64, VecDeque<Msg>>> = SpinLock::new(BTreeMap::new());
static LAST_SIZE: SpinLock<BTreeMap<(u64, u64), (i32, i32)>> = SpinLock::new(BTreeMap::new());
/// Bumped whenever a published window changes, so the desktop knows to redraw.
pub static GENERATION: AtomicU64 = AtomicU64::new(0);
const RESIZE_MARK: u64 = 0xD35C_0000;
const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400; const ERROR_CLASS_ALREADY_EXISTS: u32 = 1410; const ERROR_CANNOT_FIND_WND_CLASS: u32 = 1407;
const BUILTIN: [&str; 3] = ["button", "static", "edit"];
const WM_GETTEXT: u32 = 0x000D;
const WM_GETTEXTLENGTH: u32 = 0x000E;
const EM_GETSEL: u32 = 0x00B0;
const EM_SETSEL: u32 = 0x00B1;
const EN_CHANGE: u32 = 0x0300;
const ES_PASSWORD: u32 = 0x0020;
const ES_READONLY: u32 = 0x0800;

// ---- Desktop side ----------------------------------------------------------------------------------
pub fn list() -> Vec<(u64, u64, String, i32, i32)> { SHOWN.lock().iter().map(|(k, s)| (k.0, k.1, s.title.clone(), s.w, s.h)).collect() }
pub fn blit(pid: u64, hwnd: u64, f: impl FnOnce(&[u32], i32, i32)) { if let Some(s) = SHOWN.lock().get(&(pid, hwnd)) { f(&s.pixels, s.w, s.h); } }
fn input(pid: u64, m: Msg) { let mut q = INPUT.lock(); let e = q.entry(pid).or_default(); if e.len() < 1024 { e.push_back(m); } }
fn now() -> u32 { crate::time::uptime_ms() as u32 }
/// Key press from the desktop: virtual key plus the character it types (0 for none).
pub fn key(pid: u64, hwnd: u64, vk: u32, ch: u32) { input(pid, Msg { hwnd, message: g::WM_KEYDOWN, wparam: vk as u64, lparam: ((ch as u64) << 32) | 1, time: now(), ..Msg::default() }); }
pub fn click(pid: u64, hwnd: u64, x: i32, y: i32) {
    for m in [g::WM_LBUTTONDOWN, g::WM_LBUTTONUP] { input(pid, Msg { hwnd, message: m, wparam: if m == g::WM_LBUTTONDOWN { 1 } else { 0 }, lparam: g::make_lparam(x, y), time: now(), x, y }); }
}
pub fn right_click(pid: u64, hwnd: u64, x: i32, y: i32) {
    for m in [0x0204,0x0205] { input(pid,Msg { hwnd,message:m,wparam:if m==0x0204 {2} else {0},lparam:g::make_lparam(x,y),time:now(),x,y }); }
}
pub fn close(pid: u64, hwnd: u64) { input(pid, Msg { hwnd, message: g::WM_CLOSE, time: now(), ..Msg::default() }); }
pub fn resize(pid: u64, hwnd: u64, cw: i32, ch: i32) {
    if cw < 1 || ch < 1 { return; }
    let mut l = LAST_SIZE.lock(); if l.get(&(pid, hwnd)) == Some(&(cw, ch)) { return; } l.insert((pid, hwnd), (cw, ch)); drop(l);
    input(pid, Msg { hwnd, message: g::WM_SIZE, wparam: RESIZE_MARK, lparam: g::make_lparam(cw, ch), time: now(), ..Msg::default() });
}
/// The program ended: its windows leave the desktop.
pub fn gone(pid: u64) {
    SHOWN.lock().retain(|k, _| k.0 != pid); INPUT.lock().remove(&pid); LAST_SIZE.lock().retain(|k, _| k.0 != pid);
    GENERATION.fetch_add(1, Ordering::Relaxed);
}
/// Desktop housekeeping: windows of processes that no longer run are dropped.
pub fn reap() {
    let pids: Vec<u64> = SHOWN.lock().keys().map(|k| k.0).collect();
    for pid in pids { let alive = crate::process::get(pid).is_some_and(|p| *p.state.lock() == crate::process::PState::Running); if !alive { gone(pid); } }
}

// ---- Publishing ------------------------------------------------------------------------------------
fn publish(p: &Process) {
    let pid = p.pid;
    with(p, |s| {
        let gui = &s.gui; let mut shown = SHOWN.lock(); let mut changed = false;
        let tops: Vec<u64> = gui.shown().map(|x| x.hwnd).collect();
        shown.retain(|k, _| { let keep = k.0 != pid || tops.contains(&k.1); changed |= !keep; keep });
        for h in tops {
            let win = &gui.wins[&h];
            let kids: Vec<&g::Win> = gui.wins.values().filter(|c| c.parent == h && c.visible).collect();
            let gen = win.generation + kids.iter().map(|c| c.generation).sum::<u64>();
            if shown.get(&(pid, h)).is_some_and(|x| x.gen == gen && x.title == win.title) { continue; }
            let mut px = win.surface.clone();
            for c in kids { for y in 0..c.h { let ty = c.y + y; if ty < 0 || ty >= win.h { continue; } for x in 0..c.w { let tx_ = c.x + x; if tx_ < 0 || tx_ >= win.w { continue; } px[(ty * win.w + tx_) as usize] = c.surface[(y * c.w + x) as usize]; } } }
            shown.insert((pid, h), Shown { title: win.title.clone(), w: win.w, h: win.h, pixels: px, gen }); changed = true;
        }
        if changed { GENERATION.fetch_add(1, Ordering::Relaxed); }
    });
}

// ---- Text -----------------------------------------------------------------------------------------
fn font_px(s: &w::State, hdc: u64) -> i32 {
    let f = s.gui.dcs.get(&hdc).map(|d| d.font).unwrap_or(0);
    match s.gui.object(f) { Some(Obj::Font { height }) if height != 0 => (height.unsigned_abs() as i32 * if height < 0 { 1 } else { 4 } / if height < 0 { 1 } else { 5 }).clamp(7, 96), _ => 13 }
}
fn measure(text: &str, size: i32) -> (i32, i32) { (tx::measure(text, Face::Regular, size), tx::line_h(Face::Regular, size)) }
/// Draws text into the window behind `hdc` (top-left at x,y); returns the text extent.
fn text_out(s: &mut w::State, hdc: u64, x: i32, y: i32, text: &str) -> (i32, i32) {
    let size = font_px(s, hdc); let ext = measure(text, size);
    let Some(dc) = s.gui.dcs.get(&hdc).cloned() else { return ext };
    let Some(win) = s.gui.wins.get_mut(&dc.hwnd) else { return ext };
    let mut c = Canvas::new(0, 0); c.buf = core::mem::take(&mut win.surface); c.w = win.w as usize; c.h = win.h as usize; c.reset_clip();
    if dc.opaque { c.fill(x, y, ext.0, ext.1, dc.bk); }
    tx::draw(&mut c, x, y, text, Face::Regular, size, dc.text);
    win.surface = core::mem::take(&mut c.buf); win.generation += 1; ext
}
fn read_rect(p: &Process, ptr: u64) -> Result<(i32, i32, i32, i32), i64> { let b = copy_in(p, ptr, 16)?; let v = |i: usize| i32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap()); Ok((v(0), v(1), v(2), v(3))) }
fn write_rect(p: &Process, ptr: u64, r: (i32, i32, i32, i32)) -> Result<(), i64> { let mut b = [0u8; 16]; for (i, v) in [r.0, r.1, r.2, r.3].iter().enumerate() { b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes()); } copy_out(p, ptr, &b) }
fn str_arg(p: &Process, ptr: u64, len: i64, wide: bool) -> Result<String, i64> {
    if ptr == 0 { return Ok(String::new()); }
    if len < 0 { return cstr(p, ptr, wide); }
    let n = (len as u64).min(1 << 16);
    if wide { let raw = copy_in(p, ptr, n * 2)?; let u: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect(); Ok(String::from_utf16_lossy(&u)) }
    else { Ok(String::from_utf8_lossy(&copy_in(p, ptr, n)?).into()) }
}

/// Built-in controls are drawn by HKOS: BUTTON as a Kinetic button, STATIC as text, EDIT as a field.
fn render_control(s: &mut w::State, hwnd: u64) {
    let Some(win) = s.gui.wins.get(&hwnd) else { return };
    let (cls, title, ww, wh) = (win.class.to_ascii_lowercase(), win.title.clone(), win.w, win.h);
    let Some(hdc) = s.gui.get_dc(hwnd) else { return };
    let win = s.gui.wins.get_mut(&hwnd).unwrap();
    let mut c = Canvas::new(0, 0); c.buf = core::mem::take(&mut win.surface); c.w = ww as usize; c.h = wh as usize; c.reset_clip();
    match cls.as_str() {
        "button" => { c.fill(0, 0, ww, wh, 0xF4F6FA); c.fill_rounded(0, 0, ww, wh, [6; 4], 0x3B82F6, 255); let tw = tx::measure(&title, Face::Semibold, 13); tx::draw(&mut c, (ww - tw) / 2, (wh - tx::line_h(Face::Semibold, 13)) / 2, &title, Face::Semibold, 13, 0xFFFFFF); }
        "edit" => {
            let masked;
            let shown = if win.style & ES_PASSWORD != 0 {
                masked = "*".repeat(title.chars().count());
                masked.as_str()
            } else {
                title.as_str()
            };
            let focused = s.gui.focus == hwnd;
            let caret = s.edit_sel.get(&hwnd).map(|&(_, e)| e).unwrap_or_else(|| shown.chars().count()).min(shown.chars().count());
            c.fill(0, 0, ww, wh, 0xFFFFFF);
            c.rect(0, 0, ww, wh, if focused { 0x3B82F6 } else { 0x94A3B8 });
            let ty = (wh - tx::line_h(Face::Regular, 13)) / 2;
            tx::draw_fit(&mut c, 6, ty, shown, Face::Regular, 13, 0x111827, ww - 12);
            if focused && wh > 8 {
                let prefix: String = shown.chars().take(caret).collect();
                let cx = 6 + tx::measure(&prefix, Face::Regular, 13);
                if cx < ww - 6 { c.fill(cx, 4, 1, wh - 8, 0x111827); }
            }
        }
        _ => { c.fill(0, 0, ww, wh, g::sys_color(15)); tx::draw_wrapped(&mut c, 0, 0, ww, wh, &title, Face::Regular, 13, 0x111827); }
    }
    let win = s.gui.wins.get_mut(&hwnd).unwrap(); win.surface = core::mem::take(&mut c.buf); win.generation += 1; win.invalid = false; let _ = hdc;
}
fn ensure_builtins(s: &mut w::State) {
    for n in BUILTIN.iter().chain(["#32770"].iter()) { if s.gui.class(n).is_none() { let _ = s.gui.register_class(Class { name: String::from(*n), wndproc: 0, style: 0, background: 16, extra: 0 }); } }
}

// ---- Input from the desktop ---------------------------------------------------------------------------
fn drain(p: &Process) {
    let Some(q) = INPUT.lock().remove(&p.pid) else { return };
    with(p, |s| for mut m in q {
        match m.message {
            g::WM_SIZE if m.wparam == RESIZE_MARK => { let (cw, ch) = ((m.lparam & 0xFFFF) as i32, ((m.lparam >> 16) & 0xFFFF) as i32); if s.gui.resize(m.hwnd, cw, ch) { m.wparam = 0; s.gui.post(m); } }
            g::WM_KEYDOWN => { let ch = (m.lparam >> 32) as u32; if ch != 0 && s.gui.chars.len() < 256 { s.gui.chars.push_back((m.wparam as u32, ch)); } m.lparam = 1; let f = s.gui.focus; if f != 0 && s.gui.wins.contains_key(&f) { m.hwnd = f; } s.gui.post(m); }
            g::WM_LBUTTONDOWN | g::WM_LBUTTONUP | 0x0204 | 0x0205 => {
                // Hit-test children (top-most last created): buttons report WM_COMMAND to their parent.
                let hit = s.gui.wins.values().filter(|c| c.parent == m.hwnd && c.visible && m.x >= c.x && m.y >= c.y && m.x < c.x + c.w && m.y < c.y + c.h).map(|c| (c.hwnd, c.x, c.y, c.class.to_ascii_lowercase(), c.id)).last();
                match hit {
                    Some((ch, _, _, cls, id)) if cls == "button" && matches!(m.message,g::WM_LBUTTONDOWN | g::WM_LBUTTONUP) => { if m.message == g::WM_LBUTTONUP { s.gui.post(Msg { hwnd: m.hwnd, message: g::WM_COMMAND, wparam: id & 0xFFFF, lparam: ch, time: m.time, ..Msg::default() }); } }
                    Some((ch, cx, cy, _, _)) => { s.gui.focus = ch; let (x, y) = (m.x - cx, m.y - cy); s.gui.post(Msg { hwnd: ch, lparam: g::make_lparam(x, y), x, y, ..m }); }
                    None => { s.gui.post(m); }
                }
            }
            _ => { s.gui.post(m); }
        }
    });
}
fn fire_timers(p: &Process) {
    let t = crate::time::uptime_ms();
    with(p, |s| { let due: Vec<((u64, u64), u64)> = s.gui.timers.iter().filter(|(_, v)| v.1 <= t).map(|(k, v)| (*k, v.2)).collect();
        for ((h, id), proc_) in due { if let Some(v) = s.gui.timers.get_mut(&(h, id)) { v.1 = t + v.0; }
            if !s.gui.queue.iter().any(|m| m.message == g::WM_TIMER && m.hwnd == h && m.wparam == id) { s.gui.post(Msg { hwnd: h, message: g::WM_TIMER, wparam: id, lparam: proc_, time: t as u32, ..Msg::default() }); } } });
}

// ---- Callbacks -------------------------------------------------------------------------------------
fn wndproc(p: &Process, hwnd: u64) -> Option<u64> { with(p, |s| s.gui.wins.get(&hwnd).map(|x| x.wndproc)) }
/// Calls the window procedure for (hwnd, msg) and returns its result to the API caller.
fn send(p: &Arc<Process>, f: &mut TrapFrame, hwnd: u64, msg: u32, wp: u64, lp: u64, wide: bool) -> Result<u64, i64> {
    match wndproc(p, hwnd) {
        None => fail(p, ERROR_INVALID_WINDOW_HANDLE, 0),
        Some(0) => def_proc(p, f, hwnd, msg, wp, lp, wide),
        Some(proc_) => w::run(p, f, Cont::new(f, VecDeque::from([(proc_, [hwnd, msg as u64, wp, lp])]), Finish::Last)),
    }
}
fn destroy(p: &Arc<Process>, f: &mut TrapFrame, hwnd: u64) -> Result<u64, i64> {
    let order = with(p, |s| s.gui.destroy_order(hwnd));
    if order.is_empty() { return fail(p, ERROR_INVALID_WINDOW_HANDLE, 0); }
    let steps: VecDeque<(u64, [u64; 4])> = order.iter().filter_map(|&h| wndproc(p, h).filter(|&x| x != 0).map(|pr| (pr, [h, g::WM_DESTROY as u64, 0, 0]))).collect();
    with(p, |s| for h in &order { if let Some(x) = s.gui.wins.get_mut(h) { x.visible = false; } }); publish(p);
    w::run(p, f, Cont::new(f, steps, Finish::Destroy(order)))
}
pub(crate) fn destroy_done(p: &Process, list: &[u64]) {
    with(p, |s| { for h in list { s.edit_sel.remove(h); } s.gui.remove(list); });
    publish(p);
}
pub(crate) fn create_done(p: &Process, h: u64, last: u64) -> u64 {
    if last as i64 == -1 { with(p, |s| { s.gui.remove(&[h]); }); crate::sched::set_win_last_error(1400); return 0; }
    with(p, |s| { if let Some(x) = s.gui.wins.get(&h) { let lp = g::make_lparam(x.w, x.h); s.gui.post(Msg { hwnd: h, message: g::WM_SIZE, lparam: lp, ..Msg::default() }); } });
    crate::kprintln!("HKOS_WIN_WINDOW pid={} hwnd={:#x} title=\"{}\"", p.pid, h, with(p, |s| s.gui.wins.get(&h).map(|x| x.title.clone()).unwrap_or_default()));
    publish(p); h
}
fn edit_replace(s: &str, start: usize, end: usize, insert: &str) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i == start { out.push_str(insert); }
        if i < start || i >= end { out.push(ch); }
    }
    if start >= s.chars().count() { out.push_str(insert); }
    out
}
fn edit_sel_clamped(s: &w::State, hwnd: u64, len: usize) -> (usize, usize) {
    let (a, b) = s.edit_sel.get(&hwnd).copied().unwrap_or((len, len));
    let (a, b) = (a.min(len), b.min(len));
    if a <= b { (a, b) } else { (b, a) }
}
fn edit_notify_change(s: &mut w::State, hwnd: u64, parent: u64, id: u64) {
    if parent != 0 {
        s.gui.post(Msg { hwnd: parent, message: g::WM_COMMAND, wparam: ((EN_CHANGE as u64) << 16) | (id & 0xFFFF), lparam: hwnd, time: now(), ..Msg::default() });
    }
}
fn edit_apply_change(p: &Process, hwnd: u64, new_title: String, caret: usize) {
    with(p, |s| {
        let Some((parent, id)) = s.gui.wins.get_mut(&hwnd).map(|x| { x.title = new_title; x.generation += 1; (x.parent, x.id) }) else { return };
        s.edit_sel.insert(hwnd, (caret, caret));
        edit_notify_change(s, hwnd, parent, id);
        render_control(s, hwnd);
    });
    publish(p);
}
fn edit_char(p: &Process, hwnd: u64, wp: u64) {
    let Some((title, style)) = with(p, |s| s.gui.wins.get(&hwnd).filter(|x| x.class.eq_ignore_ascii_case("edit")).map(|x| (x.title.clone(), x.style))) else { return };
    if style & ES_READONLY != 0 { return; }
    let len = title.chars().count();
    let (st, en) = with(p, |s| edit_sel_clamped(s, hwnd, len));
    if wp == 8 {
        if st != en { edit_apply_change(p, hwnd, edit_replace(&title, st, en, ""), st); }
        else if st > 0 { edit_apply_change(p, hwnd, edit_replace(&title, st - 1, st, ""), st - 1); }
    } else if let Some(ch) = char::from_u32(wp as u32).filter(|&c| c >= ' ' && c != '\x7f') {
        let mut buf = [0u8; 4];
        let ins = ch.encode_utf8(&mut buf);
        edit_apply_change(p, hwnd, edit_replace(&title, st, en, ins), st + 1);
    }
}
fn edit_keydown(p: &Process, hwnd: u64, wp: u64) {
    let Some((title, style)) = with(p, |s| s.gui.wins.get(&hwnd).filter(|x| x.class.eq_ignore_ascii_case("edit")).map(|x| (x.title.clone(), x.style))) else { return };
    let len = title.chars().count();
    let (st, en) = with(p, |s| edit_sel_clamped(s, hwnd, len));
    let new_caret = match wp as u32 {
        0x25 => Some(if st != en { st } else { st.saturating_sub(1) }), // VK_LEFT
        0x27 => Some(if st != en { en } else { (en + 1).min(len) }),     // VK_RIGHT
        0x24 => Some(0),                                                // VK_HOME
        0x23 => Some(len),                                              // VK_END
        0x2E if style & ES_READONLY == 0 => {                           // VK_DELETE
            if st != en { edit_apply_change(p, hwnd, edit_replace(&title, st, en, ""), st); }
            else if st < len { edit_apply_change(p, hwnd, edit_replace(&title, st, st + 1, ""), st); }
            return;
        }
        _ => None,
    };
    if let Some(c) = new_caret {
        with(p, |s| { s.edit_sel.insert(hwnd, (c, c)); render_control(s, hwnd); });
        publish(p);
    }
}

fn def_proc(p: &Arc<Process>, f: &mut TrapFrame, hwnd: u64, msg: u32, wp: u64, lp: u64, wide: bool) -> Result<u64, i64> {
    match msg {
        g::WM_CLOSE => { destroy(p, f, hwnd)?; Ok(0) }
        g::WM_PAINT => { with(p, |s| { let builtin = s.gui.wins.get(&hwnd).is_some_and(|x| x.wndproc == 0); if builtin { render_control(s, hwnd); } else { s.gui.begin_paint(hwnd); } }); publish(p); Ok(0) }
        g::WM_ERASEBKGND => Ok(1),
        g::WM_NCCREATE => Ok(1),
        g::WM_SETTEXT => {
            let t = if lp == 0 { String::new() } else { cstr(p, lp, wide)? };
            let end = t.chars().count();
            with(p, |s| {
                if let Some(x) = s.gui.wins.get_mut(&hwnd) {
                    let (is_edit, parent, id, builtin) = (x.class.eq_ignore_ascii_case("edit"), x.parent, x.id, x.wndproc == 0);
                    x.title = t; x.generation += 1;
                    if is_edit { s.edit_sel.insert(hwnd, (end, end)); edit_notify_change(s, hwnd, parent, id); }
                    if builtin { render_control(s, hwnd); }
                }
            });
            publish(p); Ok(1)
        }
        WM_GETTEXT => {
            let cap = wp as u32 as u64;
            if cap == 0 || lp == 0 { return Ok(0); }
            let t = with(p, |s| s.gui.wins.get(&hwnd).map(|x| x.title.clone())).unwrap_or_default();
            let t: String = t.chars().take(cap as usize - 1).collect();
            match w::put_str(p, lp, cap, &t, wide)? { Ok(n) => Ok(n), Err(_) => Ok(0) }
        }
        WM_GETTEXTLENGTH => Ok(with(p, |s| s.gui.wins.get(&hwnd).map(|x| if wide { x.title.encode_utf16().count() } else { x.title.len() })).unwrap_or(0) as u64),
        EM_GETSEL => {
            let Some((st, en)) = with(p, |s| s.gui.wins.get(&hwnd).filter(|x| x.class.eq_ignore_ascii_case("edit")).map(|x| edit_sel_clamped(s, hwnd, x.title.chars().count()))) else { return Ok(0) };
            if wp != 0 { put32(p, wp, st as u32)?; }
            if lp != 0 { put32(p, lp, en as u32)?; }
            Ok((((en as u64) & 0xFFFF) << 16) | ((st as u64) & 0xFFFF))
        }
        EM_SETSEL => {
            let ok = with(p, |s| {
                let Some(len) = s.gui.wins.get(&hwnd).filter(|x| x.class.eq_ignore_ascii_case("edit")).map(|x| x.title.chars().count()) else { return false };
                let (s_raw, e_raw) = (wp as u32 as i32, lp as u32 as i32);
                let sel = if s_raw == -1 {
                    let cur = edit_sel_clamped(s, hwnd, len).1;
                    (cur, cur)
                } else {
                    let a = (s_raw.max(0) as usize).min(len);
                    let b = if e_raw == -1 { len } else { (e_raw.max(0) as usize).min(len) };
                    if a <= b { (a, b) } else { (b, a) }
                };
                s.edit_sel.insert(hwnd, sel);
                render_control(s, hwnd);
                true
            });
            if ok { publish(p); }
            Ok(ok as u64)
        }
        g::WM_CHAR => { edit_char(p, hwnd, wp); Ok(0) }
        g::WM_KEYDOWN => { edit_keydown(p, hwnd, wp); Ok(0) }
        _ => Ok(0),
    }
}

// ---- MessageBox ------------------------------------------------------------------------------------
fn message_box(p: &Arc<Process>, text: &str, caption: &str, kind: u32) -> Result<u64, i64> {
    let (labels, ids): (&[&str], &[u64]) = match kind & 0xF { 1 => (&["OK", "Cancel"], &[1, 2]), 4 => (&["Yes", "No"], &[6, 7]), 3 => (&["Yes", "No", "Cancel"], &[6, 7, 2]), _ => (&["OK"], &[1]) };
    let cancel = *ids.last().unwrap();
    crate::kprintln!("HKOS_WIN_MSGBOX pid={} caption=\"{}\" text=\"{}\"", p.pid, caption, text.replace('\n', " "));
    if !crate::ui::desktop::active() { let _ = crate::linux::write_fd(p, 1, format!("[{}] {}\n", caption, text).as_bytes()); return Ok(ids[0]); }
    let (bw, bh, mw) = (88, 30, 420); let lines = tx::wrap(text, Face::Regular, 14, mw - 40).len().max(1) as i32; let mh = 70 + lines * tx::line_h(Face::Regular, 14) + bh;
    let hwnd = with(p, |s| { ensure_builtins(s); s.gui.create("#32770", caption, g::WS_VISIBLE, 0, 0, 0, mw, mh, 0, 0) }).map_err(|_| -12i64)?;
    let btn = |i: usize| (mw - 20 - (labels.len() - i) as i32 * (bw + 10) + 10, mh - bh - 16);
    with(p, |s| { let win = s.gui.wins.get_mut(&hwnd).unwrap(); let mut c = Canvas::new(0, 0); c.buf = core::mem::take(&mut win.surface); c.w = mw as usize; c.h = mh as usize; c.reset_clip();
        c.fill(0, 0, mw, mh, 0xF4F6FA); tx::draw_wrapped(&mut c, 20, 20, mw - 40, mh - 60, text, Face::Regular, 14, 0x111827);
        for (i, l) in labels.iter().enumerate() { let (x, y) = btn(i); c.fill_rounded(x, y, bw, bh, [6; 4], if i == 0 { 0x3B82F6 } else { 0xE5E7EB }, 255); let tw = tx::measure(l, Face::Semibold, 13); tx::draw(&mut c, x + (bw - tw) / 2, y + (bh - tx::line_h(Face::Semibold, 13)) / 2, l, Face::Semibold, 13, if i == 0 { 0xFFFFFF } else { 0x111827 }); }
        win.surface = core::mem::take(&mut c.buf); win.generation += 1; win.invalid = false; });
    publish(p);
    let mut result = None;
    while result.is_none() {
        if crate::sched::current_killed() { result = Some(cancel); break; }
        if let Some(q) = INPUT.lock().remove(&p.pid) {
            let mut keep = VecDeque::new();
            for m in q { if m.hwnd != hwnd { keep.push_back(m); continue; }
                match m.message {
                    g::WM_KEYDOWN => match m.wparam { 0x0D | 0x20 => result = Some(ids[0]), 0x1B => result = Some(cancel), _ => {} },
                    g::WM_LBUTTONUP => for i in 0..labels.len() { let (x, y) = btn(i); if m.x >= x && m.x < x + bw && m.y >= y && m.y < y + bh { result = Some(ids[i]); } },
                    g::WM_CLOSE => result = Some(cancel), _ => {} } }
            if !keep.is_empty() { let mut all = INPUT.lock(); let e = all.entry(p.pid).or_default(); for m in keep.into_iter().rev() { e.push_front(m); } }
        }
        if result.is_none() { crate::sched::sleep_ms(15); }
    }
    with(p, |s| s.gui.remove(&[hwnd])); publish(p);
    crate::kprintln!("HKOS_WIN_MSGBOX_RESULT pid={} {}", p.pid, result.unwrap());
    Ok(result.unwrap())
}

fn class_name(p: &Process, ptr: u64, wide: bool) -> Result<String, i64> { if ptr < 0x10000 { Ok(format!("#{}", ptr)) } else { cstr(p, ptr, wide) } }
fn register(p: &Process, name: String, wndproc: u64, style: u32, bg: u64, extra: u32) -> Result<u64, i64> {
    let r = with(p, |s| { let c = Class { name: name.clone(), wndproc, style, background: bg, extra }; let r = s.gui.register_class(c.clone()); if let Ok(atom) = r { s.gui.classes.insert(format!("#{}", atom), c); } r });
    match r { Ok(atom) => Ok(atom as u64), Err(_) => fail(p, ERROR_CLASS_ALREADY_EXISTS, 0) }
}

// exports:user32
pub(crate) fn user32(p: &Arc<Process>, f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    let wide = name.ends_with('W');
    Some((|| -> Result<u64, i64> { match name {
        "RegisterClassA" | "RegisterClassW" => { let b = copy_in(p, a[0], 72)?; let q = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
            let n = class_name(p, q(64), wide)?; register(p, n, q(8), u32::from_le_bytes(b[0..4].try_into().unwrap()), q(48), u32::from_le_bytes(b[20..24].try_into().unwrap())) }
        "RegisterClassExA" | "RegisterClassExW" => { let b = copy_in(p, a[0], 80)?; let q = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
            let n = class_name(p, q(64), wide)?; register(p, n, q(8), u32::from_le_bytes(b[4..8].try_into().unwrap()), q(48), u32::from_le_bytes(b[20..24].try_into().unwrap())) }
        "UnregisterClassA" | "UnregisterClassW" => { let n = class_name(p, a[0], wide)?.to_ascii_lowercase(); Ok(with(p, |s| s.gui.classes.remove(&n).is_some()) as u64) }
        "GetClassInfoA" | "GetClassInfoW" | "GetClassInfoExA" | "GetClassInfoExW" => { let n = class_name(p, a[1], wide)?; Ok(with(p, |s| { ensure_builtins(s); s.gui.class(&n).is_some() }) as u64) }
        "CreateWindowExA" | "CreateWindowExW" => {
            let (ex, cls, title, style) = (a[0] as u32, class_name(p, a[1], wide)?, if a[2] == 0 { String::new() } else { cstr(p, a[2], wide)? }, a[3] as u32);
            let v: Vec<i32> = (4..8).map(|i| arg(p, f, i).map(|x| x as u32 as i32)).collect::<Result<_, _>>()?;
            let (parent, menu, param) = (arg(p, f, 8)?, arg(p, f, 9)?, arg(p, f, 11)?);
            let r = with(p, |s| { ensure_builtins(s); s.gui.create(&cls, &title, style, ex, v[0], v[1], v[2], v[3], parent, if style & g::WS_CHILD != 0 { menu } else { 0 }) });
            let h = match r { Ok(h) => h, Err(g::GuiError::NoClass) => return fail(p, ERROR_CANNOT_FIND_WND_CLASS, 0), Err(_) => return fail(p, 8, 0) };
            let proc_ = wndproc(p, h).unwrap_or(0);
            if proc_ == 0 { with(p, |s| render_control(s, h)); return Ok(create_done(p, h, 0)); }
            // CREATESTRUCT for WM_CREATE (80 bytes).
            let cs = w::heap_alloc(p, 80, true)?; let mut b = [0u8; 80];
            b[0..8].copy_from_slice(&param.to_le_bytes()); b[8..16].copy_from_slice(&with(p, |s| s.image_base).to_le_bytes()); b[16..24].copy_from_slice(&menu.to_le_bytes()); b[24..32].copy_from_slice(&parent.to_le_bytes());
            let (ww, hh, xx, yy) = with(p, |s| { let x = &s.gui.wins[&h]; (x.w, x.h, x.x, x.y) });
            b[32..36].copy_from_slice(&hh.to_le_bytes()); b[36..40].copy_from_slice(&ww.to_le_bytes()); b[40..44].copy_from_slice(&yy.to_le_bytes()); b[44..48].copy_from_slice(&xx.to_le_bytes());
            b[48..52].copy_from_slice(&style.to_le_bytes()); b[56..64].copy_from_slice(&a[2].to_le_bytes()); b[64..72].copy_from_slice(&a[1].to_le_bytes()); b[72..76].copy_from_slice(&ex.to_le_bytes());
            copy_out(p, cs, &b)?;
            w::run(p, f, Cont::new(f, VecDeque::from([(proc_, [h, g::WM_CREATE as u64, 0, cs])]), Finish::Create(h)))
        }
        "DestroyWindow" => destroy(p, f, a[0]),
        "ShowWindow" => { let was = with(p, |s| s.gui.wins.get_mut(&a[0]).map(|x| { let v = x.visible; x.visible = a[1] as u32 != g::SW_HIDE; x.invalid = true; v })); publish(p); Ok(was.unwrap_or(false) as u64) }
        "UpdateWindow" => { let need = with(p, |s| s.gui.wins.get(&a[0]).map(|x| x.invalid && x.visible)); match need { None => fail(p, ERROR_INVALID_WINDOW_HANDLE, 0), Some(false) => Ok(1), Some(true) => { send(p, f, a[0], g::WM_PAINT, 0, 0, wide)?; Ok(1) } } }
        "GetMessageA" | "GetMessageW" | "PeekMessageA" | "PeekMessageW" => {
            let peek = name.starts_with("Peek"); let (hf, lo, hi) = (a[1], a[2] as u32, a[3] as u32);
            let remove = if peek { arg(p, f, 4)? & 1 != 0 } else { true };
            loop {
                drain(p); fire_timers(p);
                let m = with(p, |s| s.gui.next((hf, lo, hi), remove, now()));
                if let Some(m) = m { copy_out(p, a[0], &g::encode_msg(&m))?; return Ok(if peek { 1 } else { (m.message != g::WM_QUIT) as u64 }); }
                publish(p);
                if peek { return Ok(0); }
                if crate::sched::current_killed() { return Ok(0); }
                crate::sched::sleep_ms(15);
            }
        }
        "WaitMessage" => { for _ in 0..200 { drain(p); if with(p, |s| !s.gui.queue.is_empty()) { break; } publish(p); crate::sched::sleep_ms(15); } Ok(1) }
        "TranslateMessage" => { let m = g::decode_msg(&copy_in(p, a[0], 48)?).unwrap_or_default();
            if m.message != g::WM_KEYDOWN { return Ok(0); }
            let ch = with(p, |s| { if s.gui.chars.front().is_some_and(|c| c.0 == m.wparam as u32) { s.gui.chars.pop_front().map(|c| c.1) } else { None } });
            if let Some(ch) = ch { with(p, |s| s.gui.queue.push_front(Msg { hwnd: m.hwnd, message: g::WM_CHAR, wparam: ch as u64, lparam: 1, time: m.time, ..Msg::default() })); Ok(1) } else { Ok(0) } }
        "DispatchMessageA" | "DispatchMessageW" => { let m = g::decode_msg(&copy_in(p, a[0], 48)?).unwrap_or_default();
            if m.message == g::WM_TIMER && m.lparam != 0 { return w::run(p, f, Cont::new(f, VecDeque::from([(m.lparam, [m.hwnd, g::WM_TIMER as u64, m.wparam, now() as u64])]), Finish::Value(0))); }
            if m.hwnd == 0 { return Ok(0); } send(p, f, m.hwnd, m.message, m.wparam, m.lparam, wide) }
        "DefWindowProcA" | "DefWindowProcW" => def_proc(p, f, a[0], a[1] as u32, a[2], a[3], wide),
        "CallWindowProcA" | "CallWindowProcW" => { let (pr, h, m, wp, lp) = (a[0], a[1], a[2], a[3], arg(p, f, 4)?); if pr == 0 { return def_proc(p, f, h, m as u32, wp, lp, wide); } w::run(p, f, Cont::new(f, VecDeque::from([(pr, [h, m, wp, lp])]), Finish::Last)) }
        "SendMessageA" | "SendMessageW" => send(p, f, a[0], a[1] as u32, a[2], a[3], wide),
        "PostMessageA" | "PostMessageW" => { let ok = with(p, |s| (a[0] == 0 || s.gui.wins.contains_key(&a[0])) && s.gui.post(Msg { hwnd: a[0], message: a[1] as u32, wparam: a[2], lparam: a[3], time: now(), ..Msg::default() })); if ok { Ok(1) } else { fail(p, ERROR_INVALID_WINDOW_HANDLE, 0) } }
        "PostThreadMessageA" | "PostThreadMessageW" => Ok(with(p, |s| s.gui.post(Msg { hwnd: 0, message: a[1] as u32, wparam: a[2], lparam: a[3], time: now(), ..Msg::default() })) as u64),
        "PostQuitMessage" => { with(p, |s| s.gui.post_quit(a[0] as u32 as i32)); Ok(0) }
        "BeginPaint" => { let r = with(p, |s| { let builtin = s.gui.wins.get(&a[0]).is_some_and(|x| x.wndproc == 0); let r = s.gui.begin_paint(a[0]); (r, s.gui.wins.get(&a[0]).map(|x| (x.w, x.h)), builtin) });
            let (Some((hdc, erase)), Some((ww, hh)), _) = r else { return Ok(0) };
            let mut b = [0u8; 72]; b[0..8].copy_from_slice(&hdc.to_le_bytes()); b[8..12].copy_from_slice(&(erase as u32).to_le_bytes()); b[20..24].copy_from_slice(&ww.to_le_bytes()); b[24..28].copy_from_slice(&hh.to_le_bytes());
            copy_out(p, a[1], &b)?; Ok(hdc) }
        "EndPaint" => { publish(p); Ok(1) }
        "InvalidateRect" | "InvalidateRgn" | "RedrawWindow" => { let ok = with(p, |s| s.gui.invalidate(a[0], name == "RedrawWindow" || a[2] != 0)); Ok(ok as u64) }
        "ValidateRect" => { with(p, |s| if let Some(x) = s.gui.wins.get_mut(&a[0]) { x.invalid = false; }); Ok(1) }
        "GetClientRect" => { let r = with(p, |s| s.gui.wins.get(&a[0]).map(|x| (x.w, x.h))); match r { Some((ww, hh)) => { write_rect(p, a[1], (0, 0, ww, hh))?; Ok(1) } None => fail(p, ERROR_INVALID_WINDOW_HANDLE, 0) } }
        "GetWindowRect" => { let r = with(p, |s| s.gui.wins.get(&a[0]).map(|x| (x.x, x.y, x.w, x.h))); match r { Some((x, y, ww, hh)) => { write_rect(p, a[1], (x, y, x + ww, y + hh))?; Ok(1) } None => fail(p, ERROR_INVALID_WINDOW_HANDLE, 0) } }
        "AdjustWindowRect" | "AdjustWindowRectEx" => Ok(1), // HKOS draws frames outside the client area
        "MoveWindow" | "SetWindowPos" => {
            let (x, y, ww, hh) = if name == "MoveWindow" { (a[1] as u32 as i32, a[2] as u32 as i32, a[3] as u32 as i32, arg(p, f, 4)? as u32 as i32) } else { (a[2] as u32 as i32, a[3] as u32 as i32, arg(p, f, 4)? as u32 as i32, arg(p, f, 5)? as u32 as i32) };
            let flags = if name == "SetWindowPos" { arg(p, f, 6)? as u32 } else { 0 };
            with(p, |s| { if flags & 2 == 0 { if let Some(wn) = s.gui.wins.get_mut(&a[0]) { wn.x = x; wn.y = y; } } if flags & 1 == 0 && ww > 0 && hh > 0 && s.gui.resize(a[0], ww, hh) { let lp = g::make_lparam(ww, hh); s.gui.post(Msg { hwnd: a[0], message: g::WM_SIZE, lparam: lp, ..Msg::default() }); }
                if flags & 0x40 != 0 { if let Some(wn) = s.gui.wins.get_mut(&a[0]) { wn.visible = true; } } if flags & 0x80 != 0 { if let Some(wn) = s.gui.wins.get_mut(&a[0]) { wn.visible = false; } } });
            publish(p); Ok(1)
        }
        "SetWindowTextA" | "SetWindowTextW" => send(p, f, a[0], g::WM_SETTEXT, 0, a[1], wide),
        "GetWindowTextA" | "GetWindowTextW" => { let t = with(p, |s| s.gui.wins.get(&a[0]).map(|x| x.title.clone())).unwrap_or_default(); let cap = a[2] as u32 as u64; if cap == 0 { return Ok(0); }
            let t: String = t.chars().take(cap as usize - 1).collect(); match w::put_str(p, a[1], cap, &t, wide)? { Ok(n) => Ok(n), Err(_) => Ok(0) } }
        "GetWindowTextLengthA" | "GetWindowTextLengthW" => Ok(with(p, |s| s.gui.wins.get(&a[0]).map(|x| if wide { x.title.encode_utf16().count() } else { x.title.len() })).unwrap_or(0) as u64),
        "GetDlgItem" => Ok(with(p, |s| s.gui.wins.values().find(|x| x.parent == a[0] && x.id == a[1] & 0xFFFF).map(|x| x.hwnd)).unwrap_or(0)),
        "SetDlgItemTextA" | "SetDlgItemTextW" => { let h = with(p, |s| s.gui.wins.values().find(|x| x.parent == a[0] && x.id == a[1] & 0xFFFF).map(|x| x.hwnd)); match h { Some(h) => send(p, f, h, g::WM_SETTEXT, 0, a[2], wide), None => fail(p, ERROR_INVALID_WINDOW_HANDLE, 0) } }
        "GetDC" | "GetWindowDC" => Ok(with(p, |s| { let h = if a[0] == 0 { s.gui.shown().next().map(|x| x.hwnd).unwrap_or(0) } else { a[0] }; s.gui.get_dc(h).unwrap_or(0) })),
        "ReleaseDC" => { publish(p); Ok(1) }
        "FillRect" => { let r = read_rect(p, a[1])?; let ok = with(p, |s| s.gui.fill_rect(a[0], r, a[2])); Ok(ok as u64) }
        "FrameRect" => { let r = read_rect(p, a[1])?; let ok = with(p, |s| { let b = a[2]; s.gui.fill_rect(a[0], (r.0, r.1, r.2, r.1 + 1), b) && s.gui.fill_rect(a[0], (r.0, r.3 - 1, r.2, r.3), b) && s.gui.fill_rect(a[0], (r.0, r.1, r.0 + 1, r.3), b) && s.gui.fill_rect(a[0], (r.2 - 1, r.1, r.2, r.3), b) }); Ok(ok as u64) }
        "DrawTextA" | "DrawTextW" => { // (hdc, text, len, rect, format)
            let t = str_arg(p, a[1], a[2] as u32 as i32 as i64, wide)?; let r = read_rect(p, a[3])?; let fl = arg(p, f, 4)? as u32;
            let (tw, th) = with(p, |s| { let size = font_px(s, a[0]); measure(&t, size) });
            if fl & 0x400 != 0 { write_rect(p, a[3], (r.0, r.1, r.0 + tw, r.1 + th))?; return Ok(th as u64); }
            let x = if fl & 1 != 0 { r.0 + (r.2 - r.0 - tw) / 2 } else if fl & 2 != 0 { r.2 - tw } else { r.0 };
            let y = if fl & 0x24 == 0x24 { r.1 + (r.3 - r.1 - th) / 2 } else if fl & 0x28 == 0x28 { r.3 - th } else { r.1 };
            with(p, |s| text_out(s, a[0], x, y, &t)); Ok(th as u64)
        }
        "MessageBoxA" | "MessageBoxW" | "MessageBoxExA" | "MessageBoxExW" => { let t = if a[1] == 0 { String::new() } else { cstr(p, a[1], wide)? }; let c = if a[2] == 0 { String::from("Error") } else { cstr(p, a[2], wide)? }; message_box(p, &t, &c, a[3] as u32) }
        "LoadCursorA" | "LoadCursorW" | "LoadIconA" | "LoadIconW" => Ok(0x1_0000 | (a[1] & 0xFFFF)),
        "LoadImageA" | "LoadImageW" => Ok(0x1_0000 | (a[1] & 0xFFFF)),
        "SetCursor" | "DestroyCursor" | "DestroyIcon" => Ok(0),
        "ShowCursor" => Ok(1),
        "GetSystemMetrics" => { let (sw, sh) = crate::ui::fb::size().unwrap_or((1024, 768)); Ok(match a[0] { 0 | 16 => sw as u64, 1 => sh as u64, 17 => (sh as u64).saturating_sub(48), 4 => 34, 5 | 6 | 32 | 33 => 1, 11 | 12 => 32, 49 | 50 => 16, _ => 0 }) }
        "GetSysColor" => Ok({ let c = g::sys_color(a[0] as u32); (((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF)) as u64 }),
        "GetSysColorBrush" => Ok(a[0] + 1),
        "SetWindowLongPtrA" | "SetWindowLongPtrW" | "SetWindowLongA" | "SetWindowLongW" | "GetWindowLongPtrA" | "GetWindowLongPtrW" | "GetWindowLongA" | "GetWindowLongW" => {
            let set = name.starts_with("Set"); let idx = a[1] as u32 as i32 as i64; let v = if name.contains("Ptr") { a[2] } else { a[2] as u32 as i32 as i64 as u64 };
            let base = with(p, |s| s.image_base);
            let r = with(p, |s| { let Some(x) = s.gui.wins.get_mut(&a[0]) else { return None };
                let slot: &mut u64 = match idx { -21 => &mut x.user_data, -4 => &mut x.wndproc, -12 => &mut x.id, -6 => return Some(base),
                    -16 => { let old = x.style as u64; if set { x.style = v as u32; } return Some(old) } -20 => { let old = x.ex_style as u64; if set { x.ex_style = v as u32; } return Some(old) }
                    _ => { let e = s.wlong.entry((a[0], idx)).or_insert(0); let old = *e; if set { *e = v; } return Some(old) } };
                let old = *slot; if set { *slot = v; } Some(old) });
            match r { Some(v) => Ok(v), None => fail(p, ERROR_INVALID_WINDOW_HANDLE, 0) }
        }
        "SetPropA" | "SetPropW" => Ok(1),
        "IsWindow" => Ok(with(p, |s| s.gui.wins.contains_key(&a[0])) as u64),
        "IsWindowVisible" => Ok(with(p, |s| s.gui.wins.get(&a[0]).is_some_and(|x| x.visible)) as u64),
        "IsWindowEnabled" | "EnableWindow" | "SetForegroundWindow" | "BringWindowToTop" | "SetActiveWindow" | "IsIconic" | "IsZoomed" | "FlashWindow" | "DrawMenuBar" | "ReleaseCapture" | "ScreenToClient" | "ClientToScreen" | "MessageBeep" => Ok(if matches!(name, "IsIconic" | "IsZoomed") { 0 } else { 1 }),
        "SetCapture" | "GetCapture" => Ok(0),
        "GetFocus" | "GetActiveWindow" | "GetForegroundWindow" => Ok(with(p, |s| s.gui.focus)),
        "SetFocus" => Ok(with(p, |s| { let old = s.gui.focus; if s.gui.wins.contains_key(&a[0]) { s.gui.focus = a[0]; } old })),
        "GetParent" => Ok(with(p, |s| s.gui.wins.get(&a[0]).map(|x| x.parent)).unwrap_or(0)),
        "GetDesktopWindow" => Ok(0x10000),
        "FindWindowA" | "FindWindowW" => Ok(0),
        "GetKeyState" | "GetAsyncKeyState" => Ok(0),
        "GetCursorPos" => { copy_out(p, a[0], &[0u8; 8])?; Ok(1) }
        "SetTimer" => { let id = if a[1] == 0 { 0x7000 + with(p, |s| s.gui.timers.len() as u64) } else { a[1] }; let ms = (a[2] as u32 as u64).clamp(10, 0x7FFF_FFFF);
            with(p, |s| { if s.gui.timers.len() < 256 { s.gui.timers.insert((a[0], id), (ms, crate::time::uptime_ms() + ms, a[3])); } }); Ok(id) }
        "KillTimer" => Ok(with(p, |s| s.gui.timers.remove(&(a[0], a[1])).is_some()) as u64),
        "GetMessageTime" => Ok(now() as u64),
        "CreateMenu" | "CreatePopupMenu" => Ok(0x3_0000), "SetMenu" | "AppendMenuA" | "AppendMenuW" | "DestroyMenu" => Ok(1),
        "wsprintfA" | "wsprintfW" => { // cdecl varargs: (buf, fmt, ...), at most 1024 chars
            let fmtb: Vec<u8> = cstr(p, a[1], wide)?.into_bytes(); let mut args = crate::win_crt::CallArgs::new(p, f, 2);
            let out = hkos_kernel::win_fmt::format(&fmtb, &mut args); let s = String::from_utf8_lossy(&out[..out.len().min(1023)]).into_owned();
            match w::put_str(p, a[0], 1025, &s, wide)? { Ok(n) => Ok(n), Err(_) => Ok(0) } }
        "CharUpperA" | "CharLowerA" => { if a[0] < 0x10000 { let c = a[0] as u8; return Ok(if name == "CharUpperA" { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() } as u64); } let s = w::cstr_bytes(p, a[0], 1 << 16)?; let t: Vec<u8> = s.iter().map(|c| if name == "CharUpperA" { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() }).collect(); copy_out(p, a[0], &t)?; Ok(a[0]) }
        _ => Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

// exports:gdi32
pub(crate) fn gdi32(p: &Arc<Process>, f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    let wide = name.ends_with('W');
    Some((|| -> Result<u64, i64> { match name {
        "GetStockObject" => Ok(if a[0] < 20 { g::STOCK_BASE | a[0] } else { 0 }),
        "CreateSolidBrush" => Ok(with(p, |s| s.gui.add_object(Obj::Brush(g::colorref(a[0] as u32))))),
        "CreatePen" => Ok(with(p, |s| s.gui.add_object(Obj::Pen { color: g::colorref(a[2] as u32), width: (a[1] as u32 as i32).clamp(1, 64), null: a[0] as u32 == 5 }))),
        "CreateFontA" | "CreateFontW" => Ok(with(p, |s| s.gui.add_object(Obj::Font { height: a[0] as u32 as i32 }))),
        "CreateFontIndirectA" | "CreateFontIndirectW" => { let h = get32(p, a[0])? as i32; Ok(with(p, |s| s.gui.add_object(Obj::Font { height: h }))) }
        "SelectObject" => Ok(with(p, |s| s.gui.select(a[0], a[1]))),
        "DeleteObject" => Ok(with(p, |s| s.gui.delete_object(a[0])) as u64),
        "SetTextColor" | "SetBkColor" => { let c = g::colorref(a[1] as u32); let old = with(p, |s| s.gui.dcs.get_mut(&a[0]).map(|d| { let slot = if name == "SetTextColor" { &mut d.text } else { &mut d.bk }; core::mem::replace(slot, c) }));
            match old { Some(o) => Ok(g::colorref(o) as u64), None => Ok(0xFFFF_FFFF) } }
        "GetTextColor" | "GetBkColor" => Ok(with(p, |s| s.gui.dcs.get(&a[0]).map(|d| g::colorref(if name == "GetTextColor" { d.text } else { d.bk }))).unwrap_or(0xFFFF_FFFF) as u64),
        "SetBkMode" => Ok(with(p, |s| s.gui.dcs.get_mut(&a[0]).map(|d| { let old = if d.opaque { 2 } else { 1 }; d.opaque = a[1] as u32 == 2; old })).unwrap_or(0)),
        "SetTextAlign" | "SetMapMode" | "SetStretchBltMode" | "SetROP2" | "GdiFlush" => Ok(if name == "GdiFlush" { 1 } else { 0 }),
        "TextOutA" | "TextOutW" => { let t = str_arg(p, arg(p, f, 3)?, arg(p, f, 4)? as u32 as i32 as i64, wide)?; with(p, |s| text_out(s, a[0], a[1] as u32 as i32, a[2] as u32 as i32, &t)); Ok(1) }
        "ExtTextOutA" | "ExtTextOutW" => { let t = str_arg(p, arg(p, f, 5)?, arg(p, f, 6)? as u32 as i32 as i64, wide)?; with(p, |s| text_out(s, a[0], a[1] as u32 as i32, a[2] as u32 as i32, &t)); Ok(1) }
        "GetTextExtentPoint32A" | "GetTextExtentPoint32W" | "GetTextExtentPointA" | "GetTextExtentPointW" => {
            let t = str_arg(p, a[1], a[2] as u32 as i32 as i64, wide)?; let (tw, th) = with(p, |s| { let size = font_px(s, a[0]); measure(&t, size) });
            put32(p, a[3], tw as u32)?; put32(p, a[3] + 4, th as u32)?; Ok(1) }
        "GetTextMetricsA" | "GetTextMetricsW" => { let h = with(p, |s| { let size = font_px(s, a[0]); measure("M", size) }); let mut b = vec![0u8; if wide { 60 } else { 56 }];
            b[0..4].copy_from_slice(&(h.1 as u32).to_le_bytes()); b[4..8].copy_from_slice(&((h.1 * 4 / 5) as u32).to_le_bytes()); b[8..12].copy_from_slice(&((h.1 / 5) as u32).to_le_bytes()); b[20..24].copy_from_slice(&((h.0 * 3 / 4) as u32).to_le_bytes()); b[24..28].copy_from_slice(&(h.0 as u32).to_le_bytes());
            copy_out(p, a[1], &b)?; Ok(1) }
        "Rectangle" => { let r = (a[1] as u32 as i32, a[2] as u32 as i32, a[3] as u32 as i32, arg(p, f, 4)? as u32 as i32); Ok(with(p, |s| s.gui.rectangle(a[0], r)) as u64) }
        "MoveToEx" => { let old = with(p, |s| s.gui.move_to(a[0], a[1] as u32 as i32, a[2] as u32 as i32)); if let Some((x, y)) = old { put32(p, a[3], x as u32)?; put32(p, a[3] + 4, y as u32).ok(); Ok(1) } else { Ok(0) } }
        "LineTo" => Ok(with(p, |s| s.gui.line_to(a[0], a[1] as u32 as i32, a[2] as u32 as i32)) as u64),
        "SetPixel" | "SetPixelV" => { let c = g::colorref(a[3] as u32); with(p, |s| s.gui.set_pixel(a[0], a[1] as u32 as i32, a[2] as u32 as i32, c)); Ok(if name == "SetPixel" { a[3] & 0xFF_FFFF } else { 1 }) }
        "GetPixel" => Ok(with(p, |s| s.gui.get_pixel(a[0], a[1] as u32 as i32, a[2] as u32 as i32)).map(|c| g::colorref(c) as u64).unwrap_or(0xFFFF_FFFF)),
        "GetDeviceCaps" => { let (sw, sh) = crate::ui::fb::size().unwrap_or((1024, 768)); Ok(match a[1] { 8 => sw as u64, 10 => sh as u64, 12 => 32, 88 | 90 => 96, _ => 0 }) }
        _ => Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports
