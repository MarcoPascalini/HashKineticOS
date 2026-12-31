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
use crate::windows::{self as w, arg, cstr, fail, get32, put32, with, Cont, Finish, ERROR_INVALID_HANDLE, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED};
use crate::ui::{fb::Canvas, text::{self as tx, Face}};
use alloc::{collections::{BTreeMap, VecDeque}, format, string::String, sync::Arc, vec, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering};
use hkos_kernel::win32_gui::{self as g, Class, Msg, Obj};

#[path="win_menu.rs"] mod menu;
/// A top-level window as the desktop sees it.
pub struct Shown { pub title: String, pub w: i32, pub h: i32, pub pixels: Vec<u32>, pub damage: Vec<(i32, i32, i32, i32)>, pub layered: Option<g::LayeredAttrs>, pub is_pe32: bool, fullscreen:bool, gen: u64 }
pub(crate) static SHELL_REFRESH:core::sync::atomic::AtomicBool=core::sync::atomic::AtomicBool::new(false);
static SHOWN: SpinLock<BTreeMap<(u64, u64), Shown>> = SpinLock::new(BTreeMap::new());
static POINTER: AtomicU64 = AtomicU64::new(0);
static CURSORS: SpinLock<BTreeMap<u64, u64>> = SpinLock::new(BTreeMap::new());
pub fn pointer_shape(owner: Option<u64>, x: i32, y: i32) -> u64 {
    POINTER.store(x as u32 as u64 | ((y as u32 as u64) << 32), Ordering::Relaxed);
    owner.and_then(|pid| CURSORS.lock().get(&pid).copied()).unwrap_or(32512)
}
static INPUT: SpinLock<BTreeMap<u64, VecDeque<Msg>>> = SpinLock::new(BTreeMap::new());
static LAST_SIZE: SpinLock<BTreeMap<(u64, u64), (i32, i32)>> = SpinLock::new(BTreeMap::new());
/// Bumped whenever a published window changes, so the desktop knows to redraw.
pub static GENERATION: AtomicU64 = AtomicU64::new(0);
const RESIZE_MARK: u64 = 0xD35C_0000;
const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400; const ERROR_CLASS_ALREADY_EXISTS: u32 = 1410; const ERROR_CANNOT_FIND_WND_CLASS: u32 = 1407;
#[path="win_common.rs"] mod common;
#[path="win_tree.rs"] mod tree;
const BUILTIN: [&str; 11] = ["systreeview32","toolbarwindow32","rebarwindow32","comboboxex32","syslistview32","button", "static", "edit","combobox","listbox","msctls_statusbar32"];
const WM_GETTEXT: u32 = 0x000D;
const WM_GETTEXTLENGTH: u32 = 0x000E;
const EM_GETSEL: u32 = 0x00B0;
const EM_SETSEL: u32 = 0x00B1;
const EN_CHANGE: u32 = 0x0300;
const ES_PASSWORD: u32 = 0x0020;
const ES_READONLY: u32 = 0x0800;

// ---- Desktop side ----------------------------------------------------------------------------------
pub fn list() -> Vec<(u64, u64, String, i32, i32)> { SHOWN.lock().iter().map(|(k, s)| (k.0, k.1, s.title.clone(), s.w, s.h)).collect() }
pub fn fullscreen_size(pid:u64,hwnd:u64)->Option<(i32,i32)> {
    SHOWN.lock().get(&(pid,hwnd)).filter(|s|s.fullscreen).map(|s|(s.w,s.h))
}
pub fn blit(pid: u64, hwnd: u64, f: impl FnOnce(&[u32], i32, i32)) { if let Some(s) = SHOWN.lock().get(&(pid, hwnd)) { f(&s.pixels, s.w, s.h); } }
pub fn blit_layered(pid: u64, hwnd: u64, f: impl FnOnce(&[u32], i32, i32, Option<g::LayeredAttrs>)) { if let Some(s) = SHOWN.lock().get(&(pid, hwnd)) { f(&s.pixels, s.w, s.h, s.layered); } }
pub fn is_pe32(pid: u64, hwnd: u64) -> bool { SHOWN.lock().get(&(pid, hwnd)).is_some_and(|s| s.is_pe32) }
pub fn take_damage(pid: u64, hwnd: u64) -> Vec<(i32, i32, i32, i32)> {
    SHOWN.lock().get_mut(&(pid, hwnd)).map_or_else(Vec::new, |s| core::mem::take(&mut s.damage))
}
/// Notify focus gain / expose (e.g. restore from minimized or uncover after occlusion).
pub fn expose(pid: u64, hwnd: u64) { input(pid, Msg { hwnd, message: g::WM_SETFOCUS, time: now(), ..Msg::default() }); }
fn input(pid: u64, m: Msg) { let mut q = INPUT.lock(); let e = q.entry(pid).or_default(); if e.len() < 1024 { e.push_back(m); } }
fn now() -> u32 { crate::time::uptime_ms() as u32 }
/// Key press from the desktop: virtual key plus the character it types (0 for none).
pub fn key(pid: u64, hwnd: u64, vk: u32, ch: u32, mods:u16) { input(pid, Msg { hwnd, message: g::WM_KEYDOWN, wparam: vk as u64, lparam: ((ch as u64) << 32) | ((mods as u64)<<16) | 1, time: now(), ..Msg::default() }); }
/// Key release from the desktop.
pub fn key_up(pid: u64, hwnd: u64, vk: u32, mods: u16) { input(pid, Msg { hwnd, message: g::WM_KEYUP, wparam: vk as u64, lparam: 0xC000_0001 | ((mods as u64) << 16), time: now(), ..Msg::default() }); }
/// Notify focus loss so held keys synthesize `WM_KEYUP` and capture is released.
pub fn focus_lost(pid: u64, hwnd: u64) { input(pid, Msg { hwnd, message: g::WM_KILLFOCUS, time: now(), ..Msg::default() }); }
/// Notify a Win32 window of a monitor DPI change (`WM_DPICHANGED` for PerMonitorV2).
pub fn notify_dpi_change(pid: u64, hwnd: u64, new_dpi: u32) {
    let d = new_dpi.clamp(g::DEFAULT_DPI, 384) as u64;
    input(pid, Msg { hwnd, message: g::WM_DPICHANGED, wparam: (d << 16) | d, time: now(), ..Msg::default() });
}
/// Broadcast theme/high-contrast changes (`WM_SYSCOLORCHANGE`, `WM_THEMECHANGED`, `WM_SETTINGCHANGE`)
/// to all shown Win32 top-level HWNDs without repainting app-owned client pixels (`HKUX-06-10`).
pub fn notify_theme_change(dark: bool, hc: bool, accent: u32) {
    let targets: Vec<(u64, u64)> = SHOWN.lock().keys().copied().collect();
    if targets.is_empty() { return; }
    let flags = ((hc as u64) << 1) | (dark as u64);
    let t = now();
    for &(pid, hwnd) in &targets {
        input(pid, Msg { hwnd, message: g::WM_SYSCOLORCHANGE, wparam: flags, lparam: accent as u64, time: t, ..Msg::default() });
        input(pid, Msg { hwnd, message: g::WM_THEMECHANGED, wparam: flags, lparam: accent as u64, time: t, ..Msg::default() });
        input(pid, Msg { hwnd, message: g::WM_SETTINGCHANGE, wparam: g::SPI_GETHIGHCONTRAST as u64, lparam: 0, time: t, ..Msg::default() });
    }
    crate::kprintln!("HKOS_WIN32_THEME_SYNC windows={} dark={} hc={} accent={:#08x}", targets.len(), dark, hc, accent);
}
pub fn click(pid: u64, hwnd: u64, x: i32, y: i32) {
    for m in [g::WM_LBUTTONDOWN, g::WM_LBUTTONUP] { input(pid, Msg { hwnd, message: m, wparam: if m == g::WM_LBUTTONDOWN { 1 } else { 0 }, lparam: g::make_lparam(x, y), time: now(), x, y }); }
}
pub fn right_click(pid: u64, hwnd: u64, x: i32, y: i32) {
    for m in [0x0204,0x0205] { input(pid,Msg { hwnd,message:m,wparam:if m==0x0204 {2} else {0},lparam:g::make_lparam(x,y),time:now(),x,y }); }
}
// Outer desktop rectangle, restored size and show state. A guest request
// stays authoritative until the compositor consumes it on its next sync.
type Placement=(i32,i32,i32,i32,u32);
static PLACEMENT:SpinLock<BTreeMap<(u64,u64),(Placement,bool)>>=SpinLock::new(BTreeMap::new());
pub fn sync_placement(pid:u64,h:u64,current:Placement)->Option<Placement>{
    let mut positions=PLACEMENT.lock();
    let entry=positions.entry((pid,h)).or_insert((current,false));
    if entry.1 {entry.1=false;Some(entry.0)}else{entry.0=current;None}
}
// PE32 stores client sizes. Only the desktop knows the non-client insets.
pub(crate) fn place32(pid: u64, h: u64, gui: &g::Session, moved: bool, sized: bool) {
    let Some(win) = gui.wins.get(&h) else { return };
    if win.parent != 0 || !win.visible || !(moved || sized) { return; }
    let (width, height) = crate::ui::desktop::win_frame_size(win.w, win.h);
    let mut positions = PLACEMENT.lock();
    let (x, y, w, hgt, show) = positions.get(&(pid,h)).map(|p| p.0)
        .unwrap_or((win.x,win.y,width,height,1));
    let rect = (if moved {win.x} else {x}, if moved {win.y} else {y},
                if sized {width} else {w}, if sized {height} else {hgt}, show);
    positions.insert((pid,h),(rect,true));
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

fn window_placement(p:&Process,h:u64)->Option<Placement>{
    let fallback=with(p,|s|{
        let v=s.gui.wins.get(&h)?;
        Some((v.x,v.y,v.w,v.h,if v.visible{1}else{0}))
    })?;
    Some(PLACEMENT.lock().get(&(p.pid,h)).map_or(fallback,|e|e.0))
}
pub fn close(pid: u64, hwnd: u64) { input(pid, Msg { hwnd, message: g::WM_CLOSE, time: now(), ..Msg::default() }); }
pub fn resize(pid: u64, hwnd: u64, cw: i32, ch: i32) {
    if cw < 1 || ch < 1 { return; }
    let mut l = LAST_SIZE.lock(); if l.get(&(pid, hwnd)) == Some(&(cw, ch)) { return; } l.insert((pid, hwnd), (cw, ch)); drop(l);
    input(pid, Msg { hwnd, message: g::WM_SIZE, wparam: RESIZE_MARK, lparam: g::make_lparam(cw, ch), time: now(), ..Msg::default() });
}
/// The program ended: its windows leave the desktop.
pub fn gone(pid: u64) {
    CURSORS.lock().remove(&pid);
    PLACEMENT.lock().retain(|k,_|k.0!=pid);
    SHOWN.lock().retain(|k, _| k.0 != pid); INPUT.lock().remove(&pid); LAST_SIZE.lock().retain(|k, _| k.0 != pid);
    GENERATION.fetch_add(1, Ordering::Relaxed);
}
/// Desktop housekeeping: windows of processes that no longer run are dropped.
pub fn reap() {
    let pids: Vec<u64> = SHOWN.lock().keys().map(|k| k.0).collect();
    for pid in pids { let alive = crate::process::get(pid).is_some_and(|p| *p.state.lock() == crate::process::PState::Running); if !alive { gone(pid); } }
}

// ---- Publishing ------------------------------------------------------------------------------------
pub(crate) fn publish(p: &Process) {
    with(p, |s| {
        let tops = s.gui.shown().map(|x| (x.hwnd, w::dxgi_fullscreen(s, x.hwnd))).collect();
        publish_windows(p.pid, &mut s.gui, tops, false);
    });
}

pub(crate) fn publish32(pid: u64, gui: &mut g::Session) {
    let tops = gui.shown().map(|x| (x.hwnd, false)).collect();
    publish_windows(pid, gui, tops, true);
}

// HWND values are local to the owning process in both personalities.
fn publish_windows(pid: u64, gui: &mut g::Session, tops: Vec<(u64, bool)>, is_pe32: bool) {
    let mut shown = SHOWN.lock(); let mut changed = false;
    shown.retain(|k, _| { let keep = k.0 != pid || tops.iter().any(|&(h, _)| h == k.1); changed |= !keep; keep });
    for (h, fullscreen) in tops {
        let (title, ww, hh, gen, layered) = {
            let win = &gui.wins[&h];
            let l = if win.ex_style & g::WS_EX_LAYERED != 0 { gui.layered_attributes(h) } else { None };
            (win.title.clone(), win.w, win.h, gui.surface_revision(h), l)
        };
        if shown.get(&(pid, h)).is_some_and(|x| x.fullscreen == fullscreen && x.gen == gen && x.title == title && x.layered == layered) { continue; }
        let mut px = gui.composite(h);
        menu::paint(gui, h, &mut px);
        let mut dmg = gui.take_damage(h);
        if dmg.is_empty() && ww > 0 && hh > 0 { dmg.push((0, 0, ww, hh)); }
        shown.insert((pid, h), Shown { title, w: ww, h: hh, pixels: px, damage: dmg, layered, is_pe32, fullscreen, gen }); changed = true;
    }
    drop(shown);
    if changed {
        // A live process can create and destroy many windows before exiting.
        LAST_SIZE.lock().retain(|&(owner, h), _| owner != pid || gui.wins.contains_key(&h));
        PLACEMENT.lock().retain(|&(owner, h), _| owner != pid || gui.wins.contains_key(&h));
        GENERATION.fetch_add(1, Ordering::Relaxed);
    }
}

// ---- Text -----------------------------------------------------------------------------------------
fn font_px(s: &w::State, hdc: u64) -> i32 {
    let f = s.gui.dcs.get(&hdc).map(|d| d.font).unwrap_or(0);
    match s.gui.object(f) { Some(Obj::Font { height }) if height != 0 => (height.unsigned_abs() as i32 * if height < 0 { 1 } else { 4 } / if height < 0 { 1 } else { 5 }).clamp(7, 96), _ => 13 }
}
fn has_gdi_target(s: &w::State, hdc: u64) -> bool {
    s.gui.dcs.get(&hdc).is_some_and(|dc| s.gui.wins.contains_key(&dc.hwnd) || s.gui.bitmaps.contains_key(&dc.hwnd))
}
fn measure(text: &str, size: i32) -> (i32, i32) { (tx::measure(text, Face::Regular, size), tx::line_h(Face::Regular, size)) }
/// Draws text into the window or bitmap behind `hdc` (top-left at x,y).
fn text_out(s: &mut w::State, hdc: u64, x: i32, y: i32, text: &str) -> Option<(i32, i32)> {
    let dc = s.gui.dcs.get(&hdc)?.clone();
    let (x,y)=dc.map.point(x,y,false)?;
    let size = font_px(s, hdc); let ext = measure(text, size);
    let win = s.gui.wins.get_mut(&dc.hwnd).or_else(|| s.gui.bitmaps.get_mut(&dc.hwnd))?;
    let mut c = Canvas::new(0, 0); c.buf = core::mem::take(&mut win.surface); c.w = win.w as usize; c.h = win.h as usize; c.reset_clip();
    if dc.opaque { c.fill(x, y, ext.0, ext.1, dc.bk); }
    tx::draw(&mut c, x, y, text, Face::Regular, size, dc.text);
    win.surface = core::mem::take(&mut c.buf); win.generation += 1;
    s.gui.record_damage(dc.hwnd, (x, y, ext.0, ext.1));
    Some(ext)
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
        "button" if matches!(win.style&15,2..=7|9) => {
            use crate::ui::kit;
            let state=*s.gui.checks.get(&hwnd).unwrap_or(&0);
            let fg=if win.style&0x08000000!=0{kit::MUTED}else{kit::TEXT};
            let y=((wh-14)/2).max(0);
            let group=win.style&15==7;
            let radius=if matches!(win.style&15,4|9){7}else{3};
            c.fill(0,0,ww,wh,kit::SURFACE);
            if !group {
                c.fill_rounded(0,y,14,14,[radius;4],fg,255);
                c.fill_rounded(1,y+1,12,12,[radius-1;4],kit::SURFACE,255);
                if state==1{c.fill_rounded(3,y+3,8,8,[radius.min(4);4],kit::CYAN,255);}
                if state==2{c.fill(3,y+6,8,2,fg);}
            }
            let x=if group{4}else{18};
            let caption=tx::fit(&g::caption(&title),Face::Regular,12,(ww-x).max(0));
            tx::draw(&mut c,x,if group{0}else{y},&caption,Face::Regular,12,fg);
        }
        "button" => {
            use crate::ui::kit;
            let caption=tx::fit(&g::caption(&title),Face::Semibold,13,(ww-6).max(0));
            let color=if win.style&0x08000000!=0{kit::MUTED}else{kit::CYAN};
            c.fill(0,0,ww,wh,kit::SURFACE);
            c.fill_rounded(0,0,ww,wh,[6;4],color,255);
            let tw=tx::measure(&caption,Face::Semibold,13);
            tx::draw(&mut c,(ww-tw)/2,(wh-tx::line_h(Face::Semibold,13))/2,&caption,Face::Semibold,13,kit::NAVY);
        }
        "syslistview32" => {
            use crate::ui::kit;
            c.fill(0,0,ww,wh,kit::SURFACE);
            if let Some(report)=s.gui.reports.get(&hwnd){
                let mut x=0;
                for col in 0..report.columns.len().max(1){
                    if x>=ww {break}
                    let width=report.columns.get(col).map_or(ww,|v|v.1);
                    let mut y=0;
                    if let Some((header,_))=report.columns.get(col){
                        let text=tx::fit(header,Face::Semibold,13,(width-8).max(0));
                        tx::draw(&mut c,x+4,3,&text,Face::Semibold,13,kit::TEXT);
                        y=22;
                    }
                    for (cells,_,state) in report.rows.iter().skip(report.first) {
                        if y>=wh {break}
                        if state&2!=0{c.fill(x,y,width.min(ww-x),20,kit::CYAN_DIM);}
                        if let Some(value)=cells.get(col){
                            let text=tx::fit(value,Face::Regular,13,(width-8).max(0));
                            tx::draw(&mut c,x+4,y+2,&text,Face::Regular,13,kit::TEXT);
                        }
                        y+=20;
                    }
                    x+=width;
                }
            }
        }
        "systreeview32" => tree::paint(&mut c,&mut s.gui,hwnd,ww,wh),
        "toolbarwindow32" => common::paint_toolbar(&mut c,s,hwnd,ww,wh),
        "comboboxex32" | "combobox" | "listbox" => {
            use crate::ui::kit;
            c.fill(0,0,ww,wh,kit::SURFACE);
            if cls=="combobox" || cls=="comboboxex32" {
                tx::draw(&mut c,5,3,&title,Face::Regular,13,kit::TEXT);
                tx::draw(&mut c,ww-16,3,"▼",Face::Regular,12,kit::CYAN);
            } else if let Some(list)=s.gui.choices.get(&hwnd){
                for (i,(line,_)) in list.items.iter().enumerate(){
                    let top=i as i32*18;if top>=wh{break}
                    if Some(i)==list.selected{c.fill(0,top,ww,18,kit::CYAN_DIM);}
                    tx::draw(&mut c,4,top,line,Face::Regular,13,kit::TEXT);
                }
            }
        }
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
    if let Some(win) = s.gui.wins.get_mut(&hwnd) {
        win.surface = core::mem::take(&mut c.buf); win.generation += 1; win.invalid = false;
        s.gui.record_damage(hwnd, (0, 0, ww, wh));
    }
    let _ = hdc;
}
pub(crate) fn status_window(p:&Process,parent:u64,id:u64,style:u32,text:&str)->u64{
    let h=with(p,|s|{
        ensure_builtins(s);
        let Some(win)=s.gui.wins.get(&parent)else{return 0};
        let (w,y)=(win.w,(win.h-22).max(0));
        let Ok(h)=s.gui.create("msctls_statusbar32",text,style|g::WS_CHILD,0,0,y,w,22,parent,id)else{return 0};
        render_control(s,h);h
    });
    if h!=0{publish(p)}h
}
fn ensure_builtins(s: &mut w::State) {
    for n in BUILTIN.iter().chain(["#32770"].iter()) { if s.gui.class(n).is_none() { let _ = s.gui.register_class(Class { name: String::from(*n), wndproc: 0, style: 0, background: 16, extra: 0 }); } }
}

// ---- Input from the desktop ---------------------------------------------------------------------------
fn drain(p: &Process) {
    let Some(q) = INPUT.lock().remove(&p.pid) else { return };
    with(p, |s| deliver(&mut s.gui, &mut s.modifiers, q));
}

pub(crate) fn drain32(pid: u64, gui: &mut g::Session, modifiers: &mut u16) -> bool {
    let Some(q) = INPUT.lock().remove(&pid) else { return false };
    deliver(gui, modifiers, q);
    true
}

fn deliver(gui: &mut g::Session, modifiers: &mut u16, q: VecDeque<Msg>) {
    for mut m in q {
        if m.hwnd != 0 && !gui.wins.contains_key(&m.hwnd) { continue; }
        if menu::consume(gui,m){continue}
        match m.message {
            g::WM_SIZE if m.wparam == RESIZE_MARK => { let (cw, ch) = ((m.lparam & 0xFFFF) as i32, ((m.lparam >> 16) & 0xFFFF) as i32); if gui.resize(m.hwnd, cw, ch) { m.wparam = 0; gui.post(m); } }
            g::WM_KEYDOWN => {
                let raw_mods = ((m.lparam >> 16) & 0x3C) as u16;
                *modifiers = raw_mods & 28;
                let base_ch = (m.lparam >> 32) as u32;
                let ch = g::KeyTranslator::translate_altgr(m.wparam as u32, raw_mods, base_ch);
                m.lparam = 1;
                let f = gui.focus;
                if f != 0 && gui.wins.contains_key(&f) { m.hwnd = f; }
                gui.key_state.record_key_down(m.hwnd, m.wparam as u32);
                if ch != 0 && gui.chars.len() < 256 {
                    if let Some(c) = char::from_u32(ch) {
                        if matches!(c, '´' | '¨') || gui.key_state.pending_dead_key().is_some() {
                            match gui.key_state.feed_dead_key(c) {
                                g::DeadKeyOutcome::Pending(_) => {}
                                g::DeadKeyOutcome::Composed(out) | g::DeadKeyOutcome::PassThrough(out) => {
                                    gui.chars.push_back((m.wparam as u32, out as u32));
                                }
                                g::DeadKeyOutcome::Pair(a, b) => {
                                    gui.chars.push_back((m.wparam as u32, a as u32));
                                    if gui.chars.len() < 256 { gui.chars.push_back((m.wparam as u32, b as u32)); }
                                }
                            }
                        } else {
                            gui.chars.push_back((m.wparam as u32, ch));
                        }
                    }
                }
                gui.post(m);
            }
            g::WM_KEYUP => {
                let raw_mods = ((m.lparam >> 16) & 0x3C) as u16;
                *modifiers = raw_mods & 28;
                m.lparam = 0xC000_0001;
                let f = gui.focus;
                if f != 0 && gui.wins.contains_key(&f) { m.hwnd = f; }
                gui.key_state.record_key_up(m.hwnd, m.wparam as u32);
                gui.post(m);
            }
            g::WM_SETFOCUS => {
                let target = gui.active_modal_for(m.hwnd).unwrap_or(m.hwnd);
                let _ = gui.set_focus(target, m.time);
                let _ = gui.invalidate(target, false);
            }
            g::WM_KILLFOCUS => {
                let _ = gui.on_focus_loss(m.hwnd, m.time);
            }
            g::WM_DPICHANGED => {
                let new_dpi = (m.wparam & 0xFFFF) as u32;
                let _ = gui.notify_dpi_changed(m.hwnd, new_dpi, 0, m.time);
            }
            g::WM_LBUTTONDOWN | g::WM_LBUTTONUP | 0x0204 | 0x0205 => {
                if let Some(modal) = gui.active_modal_for(m.hwnd) {
                    gui.focus = modal;
                    continue;
                }
                let hit=gui.hit_child(m.hwnd,m.x,m.y).and_then(|(h,x,y)| {
                    let child=gui.wins.get(&h)?;
                    Some((h,x,y,child.parent,child.class.eq_ignore_ascii_case("button"),child.id))
                });
                match hit {
                    Some((ch,_,_,parent,true,id)) if matches!(m.message,g::WM_LBUTTONDOWN | g::WM_LBUTTONUP) => {
                        if m.message==g::WM_LBUTTONUP && gui.activate_button(ch) {
                            gui.post(Msg {hwnd:parent,message:g::WM_COMMAND,wparam:id&0xffff,lparam:ch,time:m.time,..Msg::default()});
                        }
                    }
                    Some((ch,x,y,_,_,_)) => {
                        gui.focus=ch;
                        gui.post(Msg {hwnd:ch,lparam:g::make_lparam(x,y),x,y,..m});
                    }
                    None => { gui.post(m); }
                }
            }
            _ => { gui.post(m); }
        }
    }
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
    let pending=with(p,|s| s.gui.subclasses.get(&hwnd).map(|v|v.iter().map(|x|(x.0,x.1)).collect()).unwrap_or_default());
    send_chain(p,f,hwnd,msg,wp,lp,wide,pending)
}
// Snapshot identities so callbacks can remove themselves or another layer during dispatch.
pub(crate) fn send_chain(p:&Arc<Process>,f:&mut TrapFrame,hwnd:u64,msg:u32,wp:u64,lp:u64,wide:bool,mut pending:Vec<(u64,u64)>)->Result<u64,i64>{
    while let Some((proc,id))=pending.pop(){
        let data=with(p,|s|s.gui.subclasses.get(&hwnd)?.iter().find(|x|(x.0,x.1)==(proc,id)).map(|x|x.2));
        if let Some(data)=data {
            let steps=VecDeque::from([(proc,[hwnd,msg as u64,wp,lp])]);
            return w::run(p,f,Cont::new(f,steps,Finish::Subclass{hwnd,wide,id,data,pending}));
        }
    }
    match wndproc(p, hwnd) {
        None => fail(p, ERROR_INVALID_WINDOW_HANDLE, 0),
        Some(0) => def_proc(p, f, hwnd, msg, wp, lp, wide),
        Some(proc_) => w::run(p, f, Cont::new(f, VecDeque::from([(proc_, [hwnd, msg as u64, wp, lp])]), Finish::Last)),
    }
}
fn destroy(p: &Arc<Process>, f: &mut TrapFrame, hwnd: u64) -> Result<u64, i64> {
    let order = with(p, |s| s.gui.destroy_order(hwnd));
    if order.is_empty() { return fail(p, ERROR_INVALID_WINDOW_HANDLE, 0); }
    let mut steps: VecDeque<(u64, [u64; 4])> = order.iter().filter_map(|&h| wndproc(p, h).filter(|&x| x != 0).map(|pr| (pr, [h, g::WM_DESTROY as u64, 0, 0]))).collect();
    with(p, |s| for h in &order {
        if let Some((target,release))=s.drop_targets.remove(h){steps.push_back((release,[target,0,0,0]));}
        if let Some(x) = s.gui.wins.get_mut(h) { x.visible = false; } }); publish(p);
    w::run(p, f, Cont::new(f, steps, Finish::Destroy(order)))
}
pub(crate) fn destroy_done(p: &Process, list: &[u64]) {
    PLACEMENT.lock().retain(|k,_|k.0!=p.pid || !list.contains(&k.1));
    let t = now();
    with(p, |s| { for h in list { s.edit_sel.remove(h); } let _ = s.gui.remove_with_cleanup(list, t); });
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

// x64 LVITEM and LVCOLUMN use different pointer offsets.
fn report_message(p:&Arc<Process>,_f:&mut TrapFrame,h:u64,msg:u32,wp:u64,lp:u64)->Result<u64,i64>{
    let op=msg-0x1000;
    if op==47 {
        let count=wp as u32 as usize;
        return Ok(with(p,|s|{
            let Some(win)=s.gui.wins.get_mut(&h) else{return 0;};
            let report=s.gui.reports.entry(h).or_default();
            if win.style&0x1000!=0 {
                if count>4096 || (count>report.rows.len() && report.rows.try_reserve(count-report.rows.len()).is_err()){return 0;}
                report.pending_text.retain(|&(i,_,_)|i<count);
                report.rows.resize_with(count,Default::default);
                report.first=report.first.min(count.saturating_sub(1));
                win.invalid=true;
            } // Non-virtual controls use this only as a capacity hint.
            1
        }));
    }
    let err=u32::MAX as u64;
    let wide=matches!(op,75|76|77|95|97|115|116);
    let mut state=None;
    if op==43 {
        if lp==0 || lp.checked_add(20).is_none(){return Ok(0)}
        state=Some((get32(p,lp+12)?,get32(p,lp+16)?));
    }
    let mut ask_parent=false;
    let insert=matches!(op,7|77);
    let column=matches!(op,27|97);
    let mut row=wp as u32 as usize;
    // LVM_GETCOLUMNA/W. Reports store columns in display order.
    if matches!(op, 25 | 95) {
        if lp == 0 || lp.checked_add(40).is_none() { return Ok(0); }
        let mask = get32(p, lp)?;
        let Some((label, width)) = with(p, |s| s.gui.reports.get(&h)?.columns.get(row).cloned())
            else { return Ok(0); };
        if mask & !0x3f != 0 { return Ok(0); }
        if mask & 4 != 0 {
            let buffer = w::get64(p, lp + 16)?;
            let capacity = get32(p, lp + 24)? as i32;
            if buffer == 0 || capacity <= 0 { return Ok(0); }
            let mut used = 0;
            let part: String = label.chars().take_while(|c| {
                used += if wide { c.len_utf16() } else { c.len_utf8() };
                used < capacity as usize
            }).collect();
            if w::put_str(p, buffer, capacity as u64, &part, wide)?.is_err() { return Ok(0); }
        }
        if mask & 1 != 0 { put32(p, lp+4, 0)?; } // rendered left-aligned
        if mask & 2 != 0 { put32(p, lp+8, width as u32)?; }
        if mask & 8 != 0 { put32(p, lp+28, row as u32)?; }
        if mask & 16 != 0 { put32(p, lp+32, u32::MAX)?; }
        if mask & 32 != 0 { put32(p, lp+36, row as u32)?; }
        return Ok(1);
    }
    let mut col=0usize;
    let mut text=None;
    let mut data=None;
    let mut width=140;
    if column || matches!(op,5|6|7|45|46|75|76|77|115|116) {
        if lp==0 || lp.checked_add(48).is_none(){return Ok(if column||insert{err}else{0})}
        let mask=get32(p,lp)?;
        if column {
            if mask&2!=0 {width=(get32(p,lp+8)? as i32).clamp(0,4096)}
        }else{
            if !matches!(op,45|46|115|116){row=get32(p,lp+4)? as usize}
            col=get32(p,lp+8)? as usize;
            if col>=64 {return Ok(if insert{err}else{0})}
            if matches!(op,5|75){
                let Some((flags,param))=with(p,|s|{
                    let entry=s.gui.reports.get(&h)?.rows.get(row)?;
                    Some((entry.2,entry.1))
                })else{return Ok(0)};
                if mask&8!=0{put32(p,lp+12,flags & get32(p,lp+16)?)?;}
                if mask&4!=0{w::put64(p,lp+40,param)?;}
                if mask&1==0{return Ok(1)}
            }
            if mask&8!=0 && matches!(op,6|7|76|77){state=Some((get32(p,lp+12)?,get32(p,lp+16)?));}
            if mask&4!=0 && !matches!(op,5|45|46|75|115|116){data=Some(w::get64(p,lp+40)?)}
        }
        if matches!(op,5|45|75|115){
            let cap=get32(p,lp+32)? as i32;
            if cap<=0{return Ok(0)}
            let value=with(p,|s|s.gui.reports.get(&h)?.rows.get(row)?.0.get(col).cloned()).unwrap_or_default();
            let ptr=w::get64(p,lp+24)?;
            if ptr==0{return Ok(0)}
            let mut units=0;
            let value:String=value.chars().take_while(|c|{
                units+=if wide{c.len_utf16()}else{c.len_utf8()};units<cap as usize
            }).collect();
            let n=w::put_str(p,ptr,cap as u64,&value,wide)?.unwrap_or(0);
            return Ok(if matches!(op,5|75){1}else{n})
        }
        if matches!(op,46|116) || mask & (if column{4}else{1})!=0 {
            let ptr=w::get64(p,lp+if column{16}else{24})?;
            if ptr==u64::MAX && column{return Ok(err)}
            ask_parent=ptr==u64::MAX;
            let value=if ptr==0 || ask_parent{String::new()}else{cstr(p,ptr,wide||op==97)?};
            if value.len()>4096{return Ok(if column||insert{err}else{0})}
            text=Some(value);
        }
    }
    let result=with(p,|s|{
        let Some(win)=s.gui.wins.get(&h) else{return 0};
        let (single,height)=(win.style&4!=0,win.h);
        let report=s.gui.reports.entry(h).or_default();
        let result=match op{
            4=>return report.rows.len() as u64,
            8 if row<report.rows.len()=>{report.rows.remove(row);
                report.pending_text.retain_mut(|(i,_,_)| {
                    if *i==row {return false;}
                    if *i>row {*i-=1;}
                    true
                });report.first=report.first.min(report.rows.len().saturating_sub(report.page(height)));1}
            9=>{report.pending_text.clear();report.rows.clear();report.first=0;1}
            12=>{
                let mask=lp as u32 & 15;
                let start=(wp as u32).wrapping_add(1) as usize;
                return report.rows.iter().enumerate().skip(start).find(|(_,v)|v.2&mask==mask).map_or(u64::MAX,|(i,_)|i as u64)
            }
            19 if row<report.rows.len()=>{report.reveal(row,height);1}
            39=>return report.first as u64,
            40=>return report.page(height) as u64,
            43=>{let Some((value,mask))=state else{return 0};report.state(row,value,mask,single) as u64}
            44=>return report.rows.get(row).map_or(0,|v|(v.2&lp as u32) as u64),
            50=>return report.rows.iter().filter(|v|v.2&2!=0).count() as u64,
            27|97=>{
                if report.columns.len()>=64{return err}
                let at=row.min(report.columns.len());
                report.columns.insert(at,(text.unwrap_or_default(),width));at as u64
            }
            29=>return report.columns.get(row).map_or(0,|v|v.1 as u64),
            30 if row<report.columns.len()=>{report.columns[row].1=(lp as u16 as i16 as i32).clamp(0,4096);1}
            6|7|46|76|77|116=>{
                if insert {
                    if report.rows.len()>=4096 || col!=0{return err}
                    row=row.min(report.rows.len());
                    if row<report.rows.len() {for (i,_,_) in &mut report.pending_text {if *i>=row {*i+=1;}}}
                    report.rows.insert(row,(Vec::new(),0,0));
                }
                let Some((cells,param,_))=report.rows.get_mut(row) else{return 0};
                if ask_parent || text.is_some() {
                    if !insert {report.pending_text.retain(|&(i,j,_)|i!=row || j!=col); }
                    if ask_parent {report.pending_text.push((row,col,wide));}
                }
                if let Some(data)=data{*param=data}
                if let Some(value)=text{
                    if cells.len()<=col{cells.resize(col+1,String::new())}
                    cells[col]=value;
                }
                if let Some((value,mask))=state{report.state(row,value,mask,single);}
                if insert{row as u64}else{1}
            }
            _=>return 0
        };
        if let Some(win)=s.gui.wins.get_mut(&h){win.invalid=true}
        result
    });

    Ok(result)
}
// Owners may suppress notifications while rebuilding their list. Resolve text
// only after insertion, when the list is actually asked to paint.
fn list_text(p:&Arc<Process>, f:&mut TrapFrame,h:u64,row:usize,col:usize,wide:bool)->Result<u64,i64>{
    let result=0;
    let Some((parent,proc,id,param))=with(p,|s|{
        let win=s.gui.wins.get(&h)?;
        let owner=s.gui.wins.get(&win.parent)?;
        Some((owner.hwnd,owner.wndproc,win.id,s.gui.reports.get(&h)?.rows.get(row)?.1))
    }) else {return Ok(result);};
    if proc==0 {return Ok(result);}
    // NMLVDISPINFO contains a 24-byte NMHDR followed by LVITEM on Win64.
    let buffer=w::heap_alloc(p,128+2048,true)?;
    let mut record=[0u8;128];
    record[0..8].copy_from_slice(&h.to_le_bytes());
    record[8..16].copy_from_slice(&id.to_le_bytes());
    record[16..20].copy_from_slice(&(if wide {-177i32}else{-150i32}).to_le_bytes());
    record[24..28].copy_from_slice(&1u32.to_le_bytes());
    record[28..32].copy_from_slice(&(row as u32).to_le_bytes());
    record[32..36].copy_from_slice(&(col as u32).to_le_bytes());
    record[48..56].copy_from_slice(&(buffer+128).to_le_bytes());
    record[56..60].copy_from_slice(&1024u32.to_le_bytes());
    record[64..72].copy_from_slice(&param.to_le_bytes());
    if let Err(e)=copy_out(p,buffer,&record){w::heap_free(p,buffer);return Err(e);}
    w::run(p,f,Cont::new(f,VecDeque::from([(proc,[parent,0x4e,id,buffer])]),
        Finish::ListText{hwnd:h,row,col,buffer,wide,result}))
}
fn def_proc(p: &Arc<Process>, f: &mut TrapFrame, hwnd: u64, msg: u32, wp: u64, lp: u64, wide: bool) -> Result<u64, i64> {
    if ((0x1100..=0x11ff).contains(&msg) || matches!(msg,g::WM_LBUTTONDOWN|g::WM_KEYDOWN))
        && with(p,|s|s.gui.wins.get(&hwnd).is_some_and(|win|win.class.eq_ignore_ascii_case("systreeview32"))) {
        return tree::message(p,hwnd,msg,wp,lp);
    }
    if matches!(msg,0xf0|0xf1|0xf2|0xf5) && with(p,|s|s.gui.wins.get(&hwnd).is_some_and(|v|v.class.eq_ignore_ascii_case("button"))){
        if msg==0xf5{
            let command=with(p,|s|{
                if !s.gui.activate_button(hwnd){return None}
                let v=s.gui.wins.get(&hwnd)?;Some((v.parent,v.id))
            });
            if let Some((parent,id))=command{return send(p,f,parent,g::WM_COMMAND,id&65535,hwnd,wide)}
        }else if msg==0xf1{
            with(p,|s|{s.gui.check_button(hwnd,wp);render_control(s,hwnd);});
        }else{return Ok(with(p,|s|*s.gui.checks.get(&hwnd).unwrap_or(&0) as u64))}
        return Ok(0)
    }
    if matches!(msg,g::WM_LBUTTONDOWN|g::WM_KEYDOWN){
        let changed=with(p,|s|{
            let Some(win)=s.gui.wins.get(&hwnd) else{return false};
            if win.style&0x08000000!=0{return false}
            let Some(report)=s.gui.reports.get_mut(&hwnd) else{return false};
            if !report.input(msg,wp,lp,win.h,win.style&4!=0){return false}
            s.gui.focus=hwnd;
            render_control(s,hwnd);
            true
        });
        if changed{publish(p);return Ok(0)}
    }
    if msg==g::WM_SIZE { with(p,|s| common::layout(&mut s.gui,hwnd)); }
    if (0x400..=0x4ff).contains(&msg) {
        if let Some(result)=common::handle(p,hwnd,msg,wp,lp)? { return Ok(result); }
    }
    if msg==g::WM_LBUTTONUP {
        let target=with(p,|s|{
            let mut x=(lp as u16 as i16) as i32;
            let mut parent=s.gui.wins.get(&hwnd)?.parent;
            if s.gui.bands.contains_key(&parent){parent=s.gui.wins.get(&parent)?.parent;}
            for button in s.gui.toolbars.get(&hwnd)? {
                x-=button.width();
                if x<0 {return (button.state&4!=0 && button.style&1==0).then_some((parent,button.command));}
            }
            None
        });
        if let Some((parent,command))=target{return send(p,f,parent,g::WM_COMMAND,command as u64,hwnd,wide);}
    }
    if (0x1000..=0x10ff).contains(&msg) && with(p,|s|s.gui.wins.get(&hwnd).is_some_and(|win|win.class.eq_ignore_ascii_case("syslistview32"))){
        return report_message(p,f,hwnd,msg,wp,lp)
    }
    if (0x401..=0x414).contains(&msg)&&with(p,|s|s.gui.wins.get(&hwnd).is_some_and(|v|v.class.eq_ignore_ascii_case("msctls_statusbar32"))){
        match msg{
            0x401|0x40b if wp&0x1000==0=>{
                let text=if lp==0{String::new()}else{cstr(p,lp,msg==0x40b)?};
                with(p,|s|{
                    let parts=&mut s.gui.choices.entry(hwnd).or_default().items;
                    let i=(wp&255)as usize;
                    if parts.len()<=i{parts.resize(i+1,Default::default())}
                    parts[i].0=text;
                    let title=parts.iter().map(|x|x.0.as_str()).collect::<Vec<_>>().join("   ");
                    if let Some(win)=s.gui.wins.get_mut(&hwnd){win.title=title;}
                    render_control(s,hwnd)
                });
                publish(p);return Ok(1)
            }
            0x404 if wp<=256=>{
                let edges=copy_in(p,lp,wp*4)?;
                with(p,|s|{let v=&mut s.gui.choices.entry(hwnd).or_default().items;
                    v.resize(wp as usize,Default::default());
                    for (item,b) in v.iter_mut().zip(edges.chunks_exact(4)){item.1=u32::from_le_bytes(b.try_into().unwrap())as u64}
                });return Ok(1)
            }
            0x402|0x403|0x40c|0x40d=>{
                let text=with(p,|s|s.gui.choices.get(&hwnd).and_then(|v|v.items.get((wp&255)as usize)).map(|e|e.0.clone()).unwrap_or_default());
                let utf=msg>=0x40c;
                let n=if utf{text.encode_utf16().count()}else{text.len()}as u64;
                if matches!(msg,0x402|0x40d)&&lp!=0{let _=w::put_str(p,lp,n+1,&text,utf)?;}
                return Ok(n)
            }
            _=>{}
        }
    }
    if msg==0xc2 {
        let insert=if lp==0{String::new()}else{cstr(p,lp,wide)?};
        if let Some((text,caret))=with(p,|s|{
            let win=s.gui.wins.get(&hwnd)?;
            if !win.class.eq_ignore_ascii_case("edit")||win.title.len()+insert.len()>262144{return None}
            let (start,end)=edit_sel_clamped(s,hwnd,win.title.chars().count());
            Some((edit_replace(&win.title,start,end,&insert),start+insert.chars().count()))
        }){edit_apply_change(p,hwnd,text,caret);}
        return Ok(0)
    }
    if (0x140..=0x165).contains(&msg)||(0x180..=0x1b3).contains(&msg){
        let combo=msg<0x180;
        if with(p,|s|s.gui.wins.get(&hwnd).is_some_and(|x|x.class.eq_ignore_ascii_case(if combo{"combobox"}else{"listbox"}) || (combo && x.class.eq_ignore_ascii_case("comboboxex32")))){
            return choices(p,hwnd,msg,wp,lp,wide)
        }
    }
    match msg {
        g::WM_CLOSE => {
            with(p,|s| for win in s.gui.wins.values() {
                crate::kprintln!("HKOS_CONTROL hwnd={:#x} parent={:#x} class={:?} xy={},{} size={}x{} visible={} report={:?}",win.hwnd,win.parent,win.class,win.x,win.y,win.w,win.h,win.visible,s.gui.reports.get(&win.hwnd).map(|r|(r.rows.len(),r.columns.len())));
            });
            destroy(p, f, hwnd)?; Ok(0) }
        g::WM_PAINT => {
            if let Some((row,col,unicode))=with(p,|s| {
                let height=s.gui.wins.get(&hwnd)?.h;
                let report=s.gui.reports.get_mut(&hwnd)?;
                let end=report.first+report.page(height)+1;
                let pos=report.pending_text.iter().position(|&(i,_,_)|i>=report.first && i<end)?;
                let (row,col,unicode)=report.pending_text.swap_remove(pos);
                // A callback item can supply its subitems without separate
                // LVM_SETITEM messages. Ask only for cells in the viewport.
                if col==0 {
                    let cells=report.rows.get(row)?.0.len();
                    let width=s.gui.wins.get(&hwnd)?.w;
                    let mut x=0i32;
                    for (j,(_,w)) in report.columns.iter().enumerate() {
                        if x>=width {break;}
                        if j>=cells && j>0 && *w>0 {
                            report.pending_text.push((row,j,unicode));
                        }
                        x=x.saturating_add(*w);
                    }
                }
                Some((row,col,unicode))
            }) {
                return list_text(p,f,hwnd,row,col,unicode);
            }
            with(p, |s| { let builtin = s.gui.wins.get(&hwnd).is_some_and(|x| x.wndproc == 0 || BUILTIN.iter().any(|c| x.class.eq_ignore_ascii_case(c))); if let Some((dc, _)) = s.gui.begin_paint(hwnd) {
                if builtin { render_control(s, hwnd); }
                s.gui.end_paint(hwnd, dc);
            } }); publish(p); Ok(0) }
        g::WM_ERASEBKGND => Ok(1),
        g::WM_NCCREATE => Ok(1),
        g::WM_SETTEXT => {
            let t = if lp == 0 { String::new() } else { cstr(p, lp, wide)? };
            set_control_text(p,hwnd,t)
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
pub(crate) fn message_box(p: &Arc<Process>, text: &str, caption: &str, kind: u32) -> Result<u64, i64> {
    let (labels, ids): (&[&str], &[u64]) = match kind & 0xF { 1 => (&["OK", "Cancel"], &[1, 2]), 4 => (&["Yes", "No"], &[6, 7]), 3 => (&["Yes", "No", "Cancel"], &[6, 7, 2]), _ => (&["OK"], &[1]) };
    let cancel = *ids.last().unwrap();
    crate::kprintln!("HKOS_WIN_MSGBOX pid={} caption=\"{}\" text=\"{}\"", p.pid, caption, text.replace('\n', " "));
    if !crate::ui::desktop::active() { let _ = crate::linux::write_fd(p, 1, format!("[{}] {}\n", caption, text).as_bytes()); return Ok(ids[0]); }
    let screen=crate::ui::fb::size().map_or(1024,|v|v.0 as i32);
    let mw=(screen-48).clamp(240,420);
    let bw=((mw-40)/labels.len() as i32-10).min(88);
    let bh=36; let lines = tx::wrap(text, Face::Regular, 14, mw - 40).len().max(1) as i32; let mh = 70 + lines * tx::line_h(Face::Regular, 14) + bh;
    let hwnd = with(p, |s| { ensure_builtins(s); s.gui.create("#32770", caption, g::WS_VISIBLE, 0, 0, 0, mw, mh, 0, 0) }).map_err(|_| -12i64)?;
    let btn = |i: usize| (mw - 20 - (labels.len() - i) as i32 * (bw + 10) + 10, mh - bh - 16);
    with(p, |s| { let win = s.gui.wins.get_mut(&hwnd).unwrap(); let mut c = Canvas::new(0, 0); c.buf = core::mem::take(&mut win.surface); c.w = mw as usize; c.h = mh as usize; c.reset_clip();
        c.fill(0, 0, mw, mh, 0xF4F6FA); tx::draw_wrapped(&mut c, 20, 20, mw - 40, mh - 60, text, Face::Regular, 14, 0x111827);
        for (i, l) in labels.iter().enumerate() { let (x, y) = btn(i); c.fill_rounded(x, y, bw, bh, [6; 4], if i == 0 { 0x3B82F6 } else { 0xE5E7EB }, 255); let tw = tx::measure(l, Face::Semibold, 13); tx::draw(&mut c, x + (bw - tw) / 2, y + (bh - tx::line_h(Face::Semibold, 13)) / 2, l, Face::Semibold, 13, if i == 0 { 0xFFFFFF } else { 0x111827 }); }
        win.surface = core::mem::take(&mut c.buf); win.generation += 1; win.invalid = false; });
    crate::kprintln!("HKOS_WIN_WINDOW pid={} hwnd={:#x} title={:?}",p.pid,hwnd,caption);
    publish(p);
    let mut result = None;
    while result.is_none() {
        if crate::sched::current_killed() { result = Some(cancel); break; }
        let pending=INPUT.lock().remove(&p.pid);
        if let Some(q) = pending {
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

#[path="win_dialog.rs"] pub(crate) mod dialog;
fn screen_origin(gui:&g::Session,mut h:u64)->Option<(i32,i32)>{
    let (mut x,mut y)=(0i32,0i32);
    for _ in 0..=gui.wins.len(){
        if h==0{return Some((x,y))}
        let win=gui.wins.get(&h)?;
        x=x.wrapping_add(win.x);y=y.wrapping_add(win.y);
        if win.style&g::WS_CHILD==0{return Some((x,y))}
        h=win.parent;
    }
    None
}
// Registered messages share a namespace for the lifetime of the desktop.
static CLIPBOARD_FORMATS:SpinLock<BTreeMap<String,u32>>=SpinLock::new(BTreeMap::new());
static REGISTERED_MESSAGES:SpinLock<BTreeMap<String,u32>>=SpinLock::new(BTreeMap::new());
pub(crate) fn unsupported_user32_export(name: &str) -> bool {
    matches!(name,
        "OpenClipboard" | "CloseClipboard" | "EmptyClipboard" | "SetClipboardData"
        | "CheckMenuRadioItem"
        | "WindowFromPoint" | "ChildWindowFromPointEx"
        | "GetCaretPos" | "GetClipboardOwner" | "GetClipboardViewer" | "GetInputState"
        | "GetMessagePos" | "GetOpenClipboardWindow" | "GetProcessWindowStation"
        | "BringWindowToTop" | "FlashWindow" | "MessageBeep" | "SetActiveWindow"
        | "SetForegroundWindow" | "DestroyCursor"
        | "GetSysColorBrush" | "ShowCursor"
    )
}
pub(crate) fn unsupported_gdi_export(name: &str) -> bool {
    matches!(name, "CreateDIBSection" | "SetTextAlign" | "SetStretchBltMode" | "SetROP2")
}
// RT_BITMAP stores a packed DIB without the on-disk BMP file header.
fn bitmap_resource(dib: &[u8]) -> Option<(i32, i32, Vec<u32>)> {
    let field = |i: usize| Some(u32::from_le_bytes(dib.get(i..i+4)?.try_into().ok()?));
    let header = field(0)? as usize;
    let width = field(4)? as i32;
    let signed = field(8)? as i32;
    let height = signed.checked_abs()?;
    let format = field(12)?;
    let bits = (format >> 16) as usize;
    if header < 40 || field(16)? != 0 || format & 65535 != 1 || !matches!(bits,1|4|8|24|32)
        || width <= 0 || height <= 0 || width.checked_mul(height)? > 8*1024*1024 { return None; }
    let used = field(32)? as usize;
    let colors = if bits <= 8 && used == 0 { 1usize << bits } else { used };
    let start = header.checked_add(colors.checked_mul(4)?)?;
    let stride = (width as usize * bits).div_ceil(32)*4;
    let data = dib.get(start..)?.get(..stride.checked_mul(height as usize)?)?;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact((width*height) as usize).ok()?;
    for y in 0..height as usize {
        let row = if signed < 0 { y } else { height as usize - 1 - y };
        let line = &data[row*stride..(row+1)*stride];
        for x in 0..width as usize {
            let at = x*bits/8;
            let color = if bits <= 8 {
                let idx = (line[at] as usize >> (8-bits-x*bits%8)) & ((1<<bits)-1);
                if idx >= colors { return None; }
                field(header+4*idx)? & 0xffffff
            } else {
                u32::from_le_bytes([line[at], line[at+1], line[at+2], 0])
            };
            pixels.push(color);
        }
    }
    Some((width,height,pixels))
}

fn load_shared_icon(p: &Process, module: u64, id: u64, wide: bool) -> Result<u64, i64> {
    use hkos_kernel::icons::{self, IconId, IconPalette, RasterIcon};
    let (base, size, lang) = with(p, |s| (s.image_base, s.image_size, s.thread_locales.get(&crate::sched::current_tid()).copied().unwrap_or(0x409)));
    let key = if module == 0 {
        if !(32512..=32518).contains(&id) { return fail(p, 1814, 0); }
        id + 0x10000
    } else {
        if module != base { return fail(p, 126, 0); }
        let Some(group) = w::resource_leaf(p, base, 14, id, lang, wide) else { return fail(p, 1814, 0); };
        group
    };
    if with(p, |s| s.shared_icons.contains_key(&key)) { return Ok(key); }
    let icon = if module == 0 {
        let kind = match id {
            32513 => IconId::StatusError, 32515 => IconId::StatusWarning,
            32514 | 32516 => IconId::StatusInfo, 32518 => IconId::StatusLock,
            _ => IconId::Programs,
        };
        icons::rasterize(kind, 32, &IconPalette::midnight())
    } else {
        let read = |leaf| -> Result<Vec<u8>, i64> {
            let off = get32(p, leaf)? as u64;
            let len = get32(p, leaf + 4)? as u64;
            if off + len > size || len > 1024 * 1024 { return Err(-22); }
            copy_in(p, base + off, len)
        };
        let Ok(group) = read(key) else { return fail(p, 13, 0); };
        if group.len() < 6 || group[..4] != [0,0,1,0] { return fail(p, 13, 0); }
        let count = u16::from_le_bytes([group[4], group[5]]) as usize;
        let mut entries: Vec<_> = group[6..].chunks_exact(14).take(count).collect();
        entries.sort_by_key(|r| (r[0] as i32 - 32).abs());
        let mut decoded = None;
        for r in entries {
            let n = r[0] as usize;
            if n == 0 || r[1] != r[0] { continue; }
            let item = u16::from_le_bytes([r[12],r[13]]) as u64;
            let Some(leaf) = w::resource_leaf(p, base, 3, item, lang, true) else { continue; };
            let Ok(dib) = read(leaf) else { continue; };
            if dib.len() < 40 + n*n*4 { continue; }
            let field = |i: usize| u32::from_le_bytes(dib[i..i+4].try_into().unwrap()) as usize;
            if field(0)!=40 || field(4)!=n || field(8)!=2*n || field(12)!=0x00200001 || field(16)!=0 { continue; }
            let mut pixels = Vec::with_capacity(32*32);
            for y in 0..32 {
                for x in 0..32 {
                    pixels.push(field(40+4*((n-1-y*n/32)*n+x*n/32)) as u32);
                }
            }
            if pixels.iter().all(|v| v>>24 == 0) { continue; }
            decoded = Some(RasterIcon { id: IconId::Programs, size: 32, pixels });
            break;
        }
        let Some(icon) = decoded else { return fail(p, 50, 0); };
        icon
    };
    with(p, |s| { s.shared_icons.insert(key, icon); });
    Ok(key)
}

fn set_control_text(p:&Process, hwnd:u64, t:String)->Result<u64,i64> {
            let end = t.chars().count();
            let changed=with(p, |s| {
                if let Some(x) = s.gui.wins.get_mut(&hwnd) {
                    let (is_edit, parent, id, builtin) = (x.class.eq_ignore_ascii_case("edit"), x.parent, x.id, x.wndproc == 0);
                    x.title = t; x.generation += 1;
                    if is_edit { s.edit_sel.insert(hwnd, (end, end)); edit_notify_change(s, hwnd, parent, id); }
                    if builtin { render_control(s, hwnd); }
                    true
                } else {false}
            });
            if changed {publish(p);}
            Ok(changed as u64)
}

// exports:user32
pub(crate) fn user32(p: &Arc<Process>, f: &mut TrapFrame, name: &str, a: [u64; 4]) -> Option<Result<u64, i64>> {
    let wide = name.ends_with('W');
    Some((|| -> Result<u64, i64> { match name {
        "LoadCursorA" | "LoadCursorW" => {
            if a[0] != 0 || !matches!(a[1], 32512..=32515 | 32650) { return fail(p, 1814, 0); }
            Ok(a[1])
        }
        "GetCursorPos" => {
            if a[0] == 0 { return fail(p, 87, 0); }
            copy_out(p, a[0], &POINTER.load(Ordering::Relaxed).to_le_bytes())?;
            Ok(1)
        }
        "SetCursor" => {
            if !matches!(a[0], 0 | 32512..=32515 | 32650) { return fail(p, 1402, 0); }
            let old = CURSORS.lock().insert(p.pid, a[0]).unwrap_or(32512);
            if old != a[0] { GENERATION.fetch_add(1, Ordering::Relaxed); }
            Ok(old)
        }
        "DestroyIcon" => {
            let removed=with(p,|s|{
                if !s.private_icons.remove(&a[0]) {return false;}
                s.shared_icons.remove(&a[0]);
                true
            });
            if removed {w::heap_free(p,a[0]);}
            Ok(removed as u64)
        }
        "LoadImageA" | "LoadImageW" => {
            let width=a[3] as i32;
            let height=arg(p,f,4)? as i32;
            let flags=arg(p,f,5)? as u32;
            if flags & !(0x8000|0x40)!=0 {return fail(p,50,0);}
            let kind=a[2] as u32;
            if kind==2 && flags&0x8000!=0 && matches!(width,0|32) && matches!(height,0|32) {
                return user32(p,f,if wide {"LoadCursorW"} else {"LoadCursorA"},a).unwrap();
            }
            if kind==0 && width==0 && height==0 && flags==0 {
                return user32(p,f,if wide {"LoadBitmapW"} else {"LoadBitmapA"},a).unwrap();
            }
            if kind!=1 {return fail(p,50,0);}
            let size=if width==0 {32} else {width};
            if !(1..=512).contains(&size) || (height!=0 && height!=size) {return fail(p,87,0);}
            let shared=load_shared_icon(p,a[0],a[1],wide)?;
            if shared==0 || (flags&0x8000!=0 && size==32) {return Ok(shared);}
            if flags&0x8000!=0 {
                if let Some(cached)=with(p,|s|s.scaled_icons.get(&(shared,size)).copied()) {return Ok(cached);}
            }
            let Some(mut icon)=with(p,|s|s.shared_icons.get(&shared).cloned()) else {return fail(p,6,0)};
            let n=size as usize;
            if n!=icon.size as usize {
                let old=icon.size as usize;
                let mut pixels=Vec::with_capacity(n*n);
                for y in 0..n {for x in 0..n {pixels.push(icon.pixels[(y*old/n)*old+x*old/n]);}}
                icon.pixels=pixels;
                icon.size=n as u16;
            }
            let handle=w::heap_alloc(p,16,true)?;
            if handle==0 {return fail(p,8,0);}
            with(p,|s|{
                if flags&0x8000!=0 {s.scaled_icons.insert((shared,size),handle);}
                else {s.private_icons.insert(handle);}
                s.shared_icons.insert(handle,icon);
            });
            Ok(handle)
        }
        "LoadBitmapA" | "LoadBitmapW" => {
            let (base,size,lang) = with(p, |s| (s.image_base,s.image_size,s.thread_locales.get(&crate::sched::current_tid()).copied().unwrap_or(0x409)));
            if a[0] != base { return fail(p, 1814, 0); }
            let Some(leaf) = w::resource_leaf(p,base,2,a[1],lang,wide) else { return fail(p,1814,0); };
            let off = get32(p,leaf)? as u64;
            let len = get32(p,leaf+4)? as u64;
            if off+len > size || len > 34*1024*1024 { return fail(p,13,0); }
            let dib = copy_in(p,base+off,len)?;
            let Some((width,height,pixels)) = bitmap_resource(&dib) else { return fail(p,13,0); };
            Ok(with(p,|s| s.gui.bitmap(width,height,pixels)))
        }
        "LoadIconA" | "LoadIconW" => load_shared_icon(p, a[0], a[1], wide),
        "DrawIcon" => Ok(with(p, |s| {
            let Some(icon) = s.shared_icons.get(&a[3]) else { return 0; };
            let Some(dc) = s.gui.dcs.get(&a[0]) else { return 0; };
            let Some(win) = s.gui.wins.get_mut(&dc.hwnd).or_else(|| s.gui.bitmaps.get_mut(&dc.hwnd)) else { return 0; };
            hkos_kernel::icons::blit_to_slice(&mut win.surface, win.w as usize, win.h as usize, icon, a[1] as i32, a[2] as i32);
            1
        })),
        "RegisterWindowMessageA" | "RegisterWindowMessageW" | "RegisterClipboardFormatA" | "RegisterClipboardFormatW" => {
            let label=cstr(p,a[0],wide)?;
            if label.is_empty() || label.encode_utf16().count()>255 {return fail(p,87,0)}
            let key=label.to_lowercase();
            let mut messages = if name.starts_with("RegisterClipboardFormat") { CLIPBOARD_FORMATS.lock() } else { REGISTERED_MESSAGES.lock() };
            if let Some(id)=messages.get(&key){return Ok(*id as u64)}
            if messages.len()>=0x4000 {drop(messages);return fail(p,8,0)}
            let id=0xc000+messages.len() as u32;
            messages.insert(key,id);
            Ok(id as u64)
        }
        "IsChild" => Ok(with(p,|s|{
            let mut h=a[1];
            for _ in 0..s.gui.wins.len(){
                let Some(win)=s.gui.wins.get(&h) else {break};
                if win.style & 0x40000000==0 || win.parent==0 {break}
                h=win.parent;
                if h==a[0]{return 1}
            }
            0
        })),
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
            // Docking controls are born with zero dimensions. Size them to the
            // parent before the owner measures them to arrange its content.
            let mut v=v;
            if style & g::WS_CHILD != 0 {
                let parent_width=with(p,|s|s.gui.wins.get(&parent).map(|w|w.w)).unwrap_or(1);
                match cls.to_ascii_lowercase().as_str() {
                    "toolbarwindow32"|"rebarwindow32"|"msctls_statusbar32"=>{
                        if v[2]<=0 {v[2]=parent_width;}
                        if v[3]<=0 {v[3]=if cls.eq_ignore_ascii_case("toolbarwindow32"){36}else{24};}
                    }
                    "comboboxex32"|"combobox" if style&3!=1=>v[3]=24,
                    _=>{}
                }
            }
            let r = with(p, |s| { ensure_builtins(s); s.gui.create(&cls, &title, style, ex, v[0], v[1], v[2], v[3], if style & g::WS_CHILD != 0 { parent } else { 0 }, if style & g::WS_CHILD != 0 { menu } else { 0 }) });
            let h = match r { Ok(h) => h, Err(g::GuiError::NoClass) => { crate::kprintln!("HKOS_WIN_CLASS_MISSING class={:?}",cls); return fail(p, ERROR_CANNOT_FIND_WND_CLASS, 0) }, Err(_) => return fail(p, 8, 0) };
            if cls.eq_ignore_ascii_case("comboboxex32") {
                with(p,|s| {
                    let Some(owner)=s.gui.wins.get(&parent) else{return};
                    if !owner.class.eq_ignore_ascii_case("msctls_statusbar32") {return;}
                    let (width,height)=(owner.w,owner.h);
                    s.gui.resize(h,width,height);
                });
            }
            if style & g::WS_CHILD == 0 && parent != 0 { with(p, |s| { let _ = s.gui.set_owner(h, parent); }); }
            if style & g::WS_CHILD == 0 && menu != 0 { with(p,|s|menu::op(&mut s.gui,"SetMenu",[h,menu,0,0])); }
            let proc_ = wndproc(p, h).unwrap_or(0);
            if proc_ == 0 { with(p, |s| render_control(s, h)); return Ok(create_done(p, h, 0)); }
            // CREATESTRUCT for WM_CREATE (80 bytes).
            let cs = w::heap_alloc(p, 80, true)?; let mut b = [0u8; 80];
            b[0..8].copy_from_slice(&param.to_le_bytes()); b[8..16].copy_from_slice(&with(p, |s| s.image_base).to_le_bytes()); b[16..24].copy_from_slice(&menu.to_le_bytes()); b[24..32].copy_from_slice(&parent.to_le_bytes());
            let (ww, hh, xx, yy) = with(p, |s| { let x = &s.gui.wins[&h]; (x.w, x.h, x.x, x.y) });
            b[32..36].copy_from_slice(&hh.to_le_bytes()); b[36..40].copy_from_slice(&ww.to_le_bytes()); b[40..44].copy_from_slice(&yy.to_le_bytes()); b[44..48].copy_from_slice(&xx.to_le_bytes());
            b[48..52].copy_from_slice(&style.to_le_bytes()); b[56..64].copy_from_slice(&a[2].to_le_bytes()); b[64..72].copy_from_slice(&a[1].to_le_bytes()); b[72..76].copy_from_slice(&ex.to_le_bytes());
            copy_out(p, cs, &b)?;
            w::run(p, f, Cont::new(f, VecDeque::from([
                (proc_, [h, g::WM_NCCREATE as u64, 0, cs]),
                (proc_, [h, g::WM_CREATE as u64, 0, cs]),
            ]), Finish::Create(h,cs)))
        }
        "DestroyWindow" => destroy(p, f, a[0]),
        "ShowWindow" => {
            let cmd = a[1] as u32;
            let t = now();
            let (was, top_state) = with(p, |s| {
                let was = s.gui.show_window(a[0], cmd, t);
                let top = s.gui.wins.get(&a[0]).filter(|w| w.parent == 0).map(|w| (w.x, w.y, w.w, w.h));
                (was, top)
            });
            if let Some((wx, wy, ww, wh)) = top_state {
                let state = match cmd { 0 => 0, 2 | 6 | 7 | 11 => 2, 3 => 3, _ => 1 };
                let (fw, fh) = crate::ui::desktop::win_frame_size(ww, wh);
                let mut pos = PLACEMENT.lock();
                let (x, y, w0, h0, _) = pos.get(&(p.pid, a[0])).map(|e| e.0).unwrap_or((wx, wy, fw, fh, 1));
                pos.insert((p.pid, a[0]), ((x, y, w0, h0, state), true));
            }
            publish(p);
            Ok(was.unwrap_or(false) as u64)
        }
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
        "BeginPaint" => { let r = with(p, |s| { let builtin = s.gui.wins.get(&a[0]).is_some_and(|x| x.wndproc == 0 || BUILTIN.iter().any(|c| x.class.eq_ignore_ascii_case(c))); let r = s.gui.begin_paint(a[0]); (r, s.gui.wins.get(&a[0]).map(|x| (x.w, x.h)), builtin) });
            let (Some((hdc, erase)), Some((ww, hh)), _) = r else { return Ok(0) };
            let mut b = [0u8; 72]; b[0..8].copy_from_slice(&hdc.to_le_bytes()); b[8..12].copy_from_slice(&(erase as u32).to_le_bytes()); b[20..24].copy_from_slice(&ww.to_le_bytes()); b[24..28].copy_from_slice(&hh.to_le_bytes());
            if let Err(error) = copy_out(p, a[1], &b) {
                with(p, |s| { s.gui.end_paint(a[0], hdc); });
                return Err(error);
            }
            Ok(hdc) }
        "EndPaint" => {
            if a[1] == 0 { return fail(p, ERROR_INVALID_PARAMETER, 0); }
            let hdc = u64::from_le_bytes(copy_in(p, a[1], 8)?.try_into().map_err(|_| crate::syscall::EFAULT)?);
            let ended = with(p, |s| s.gui.end_paint(a[0], hdc));
            if ended { publish(p); Ok(1) } else { fail(p, ERROR_INVALID_HANDLE, 0) }
        }
        "InvalidateRect" => {
            let rect = if a[1] != 0 { Some(read_rect(p, a[1])?) } else { None };
            let ok = with(p, |s| s.gui.invalidate_rect(a[0], rect, a[2] != 0));
            Ok(ok as u64)
        }
        "InvalidateRgn" | "RedrawWindow" => { let ok = with(p, |s| s.gui.invalidate(a[0], name == "RedrawWindow" || a[2] != 0)); Ok(ok as u64) }
        "ValidateRect" => { with(p, |s| if let Some(x) = s.gui.wins.get_mut(&a[0]) { x.invalid = false; }); Ok(1) }
        "GetClientRect" => { let r = with(p, |s| s.gui.wins.get(&a[0]).map(|x| (x.w, x.h))); match r { Some((ww, hh)) => { write_rect(p, a[1], (0, 0, ww, hh))?; Ok(1) } None => fail(p, ERROR_INVALID_WINDOW_HANDLE, 0) } }
        "CopyRect" => {
            if a[0]==0||a[1]==0{return Ok(0)}
            let r=read_rect(p,a[1])?;write_rect(p,a[0],r)?;Ok(1)
        }
        "GetWindowPlacement" | "SetWindowPlacement" => {
            let Some((x,y,width,height,show))=window_placement(p,a[0]) else{return fail(p,ERROR_INVALID_WINDOW_HANDLE,0)};
            let ptr=a[1];
            if ptr==0 || ptr.checked_add(44).is_none() || get32(p,ptr)?!=44{return fail(p,87,0)}
            if name=="GetWindowPlacement" {
                let fields=[44i32,0,show as i32,-1,-1,-1,-1,x,y,x.saturating_add(width),y.saturating_add(height)];
                let mut bytes=[0u8;44];
                for (offset,field) in fields.iter().enumerate(){bytes[offset*4..offset*4+4].copy_from_slice(&field.to_le_bytes());}
                copy_out(p,ptr,&bytes)?;
            }else{
                let cmd=get32(p,ptr+8)?;
                let (l,t,r,b)=read_rect(p,ptr+28)?;
                let width=r.saturating_sub(l);
                let height=b.saturating_sub(t);
                if width<=0 || height<=0 || cmd>11{return fail(p,87,0)}
                let state=match cmd{0=>0,2|6|7|11=>2,3=>3,_=>1};
                let valid=with(p,|s|{
                    let Some(v)=s.gui.wins.get_mut(&a[0]) else{return false};
                    if v.parent!=0{return false}
                    v.visible=state!=0;
                    v.invalid=true;
                    true
                });
                if !valid{return fail(p,87,0)}
                PLACEMENT.lock().insert((p.pid,a[0]),((l,t,width,height,state),true));
                publish(p);
                GENERATION.fetch_add(1,Ordering::Relaxed);
            }
            Ok(1)
        }
        "IsIconic" | "IsZoomed" => Ok(window_placement(p,a[0]).is_some_and(|v|v.4==if name=="IsIconic"{2}else{3}) as u64),
        "GetWindowRect" => {
            let rect=with(p,|s|{
                let win=s.gui.wins.get(&a[0])?;
                let (x,y)=screen_origin(&s.gui,a[0])?;
                Some((x,y,x.wrapping_add(win.w),y.wrapping_add(win.h)))
            });
            let Some(rect)=rect else{return fail(p,ERROR_INVALID_WINDOW_HANDLE,0)};
            write_rect(p,a[1],rect)?;Ok(1)
        }
        "MapWindowPoints" | "ScreenToClient" | "ClientToScreen" => {
            let (src,dst,ptr,n)=match name {
                "ScreenToClient"=>(0,a[0],a[1],1),
                "ClientToScreen"=>(a[0],0,a[1],1),
                _=>(a[0],a[1],a[2],a[3] as u32 as u64)
            };
            if n>65536||ptr==0||n==0{return fail(p,87,0)}
            let (Some((x,y)),Some((u,v)))=with(p,|s|(screen_origin(&s.gui,src),screen_origin(&s.gui,dst)))else{return fail(p,ERROR_INVALID_WINDOW_HANDLE,0)};
            let (dx,dy)=(x.wrapping_sub(u),y.wrapping_sub(v));
            let mut data=copy_in(p,ptr,n*8)?;
            for (i,c) in data.chunks_exact_mut(4).enumerate(){
                let val=i32::from_le_bytes(c[..].try_into().unwrap()).wrapping_add(if i%2==0{dx}else{dy});
                c.copy_from_slice(&val.to_le_bytes());
            }
            copy_out(p,ptr,&data)?;
            crate::sched::set_win_last_error(0);
            Ok(if name=="MapWindowPoints"{(dx as u16 as u64)|((dy as u16 as u64)<<16)}else{1})
        }
        "CopyImage" => {
            if a[1]!=0{return fail(p,50,0)}
            let flags=arg(p,f,4)?;
            Ok(with(p,|s|{
                let Some(src)=s.gui.bitmaps.get(&a[0])else{return 0};
                let width=if a[2]==0{src.w}else{a[2] as i32};
                let height=if a[3]==0{src.h}else{a[3] as i32};
                if flags&4!=0&&width==src.w&&height==src.h{return a[0]}
                if !(1..=4096).contains(&width)||!(1..=4096).contains(&height)||width*height>8*1024*1024{return 0}
                let mut out=Vec::new();
                if out.try_reserve_exact((width*height)as usize).is_err(){return 0}
                for y in 0..height{for x in 0..width{out.push(src.surface[((y*src.h/height)*src.w+x*src.w/width)as usize])}}
                let h=s.gui.bitmap(width,height,out);
                if h!=0&&flags&8!=0{s.gui.delete_object(a[0]);}h
            }))
        }
        "AdjustWindowRect" | "AdjustWindowRectEx" => Ok(1), // HKOS draws frames outside the client area
        "MoveWindow" | "SetWindowPos" => {
            let (x, y, ww, hh) = if name == "MoveWindow" { (a[1] as u32 as i32, a[2] as u32 as i32, a[3] as u32 as i32, arg(p, f, 4)? as u32 as i32) } else { (a[2] as u32 as i32, a[3] as u32 as i32, arg(p, f, 4)? as u32 as i32, arg(p, f, 5)? as u32 as i32) };
            let flags = if name == "SetWindowPos" { arg(p, f, 6)? as u32 } else { 0 };
            let t = now();
            with(p, |s| {
                let mut moved = false;
                if flags & 2 == 0 {
                    if let Some(wn) = s.gui.wins.get_mut(&a[0]) {
                        moved = wn.x != x || wn.y != y;
                        wn.x = x; wn.y = y; wn.generation += 1;
                    }
                }
                if moved { s.gui.post(Msg { hwnd: a[0], message: g::WM_MOVE, lparam: g::make_lparam(x, y), time: t, ..Msg::default() }); }
                if flags & 1 == 0 && ww > 0 && hh > 0 && s.gui.resize(a[0], ww, hh) { let lp = g::make_lparam(ww, hh); s.gui.post(Msg { hwnd: a[0], message: g::WM_SIZE, lparam: lp, time: t, ..Msg::default() }); }
                if flags & 0x40 != 0 { let _ = s.gui.show_window(a[0], g::SW_SHOW, t); }
                if flags & 0x80 != 0 { let _ = s.gui.show_window(a[0], g::SW_HIDE, t); }
            });
            publish(p); Ok(1)
        }
        "SetWindowTextA" | "SetWindowTextW" => send(p, f, a[0], g::WM_SETTEXT, 0, a[1], wide),
        "GetWindowTextA" | "GetWindowTextW" => { let t = with(p, |s| s.gui.wins.get(&a[0]).map(|x| x.title.clone())).unwrap_or_default(); let cap = a[2] as u32 as u64; if cap == 0 { return Ok(0); }
            let t: String = t.chars().take(cap as usize - 1).collect(); match w::put_str(p, a[1], cap, &t, wide)? { Ok(n) => Ok(n), Err(_) => Ok(0) } }
        "GetWindowTextLengthA" | "GetWindowTextLengthW" => Ok(with(p, |s| s.gui.wins.get(&a[0]).map(|x| if wide { x.title.encode_utf16().count() } else { x.title.len() })).unwrap_or(0) as u64),
        "DialogBoxParamW" | "DialogBoxParamA" | "DialogBoxIndirectParamW" | "DialogBoxIndirectParamA" | "CreateDialogParamW" | "CreateDialogParamA" | "CreateDialogIndirectParamW" | "CreateDialogIndirectParamA" => dialog::create(p,f,name,a),
        "IsDialogMessageW" | "IsDialogMessageA" => {
            let Some(msg)=g::decode_msg(&copy_in(p,a[1],48)?)else{return Ok(0)};
            let Some(cmd)=with(p,|s|dialog::navigate(s,a[0],msg))else{return Ok(0)};
            if cmd.hwnd==0{return Ok(1)}
            let Some(proc)=wndproc(p,cmd.hwnd)else{return Ok(0)};
            w::run(p,f,Cont::new(f,VecDeque::from([(proc,[cmd.hwnd,cmd.message as u64,cmd.wparam,cmd.lparam])]),Finish::Value(1)))
        }
        "EndDialog" => Ok(with(p,|s|{if let Some(d)=s.dialogs.get_mut(&a[0]){d.0=Some(a[1]);1}else{0}})),
        "SendDlgItemMessageA" | "SendDlgItemMessageW" | "GetDlgItemTextA" | "GetDlgItemTextW" => {
            let Some(h)=with(p,|s|s.gui.wins.values().find(|x|x.parent==a[0]&&x.id as u32==a[1] as u32).map(|x|x.hwnd))else{return fail(p,ERROR_INVALID_WINDOW_HANDLE,0)};
            if name.starts_with("Get"){send(p,f,h,WM_GETTEXT,a[3],a[2],wide)}
            else{let lp=arg(p,f,4)?;send(p,f,h,a[2] as u32,a[3],lp,wide)}
        }
        "GetComboBoxInfo" => {
            let ptr=a[1];
            if ptr==0||get32(p,ptr)?!=64{return fail(p,87,0)}
            let Some((width,height,edit,list))=with(p,|s|{
                let v=s.gui.wins.get(&a[0])?;
                if !v.class.eq_ignore_ascii_case("combobox"){return None}
                let child=|name:&str|s.gui.wins.values().find(|x|x.parent==a[0]&&x.class.eq_ignore_ascii_case(name)).map_or(0,|x|x.hwnd);
                Some((v.w,v.h,child("edit"),child("listbox")))
            })else{return fail(p,1400,0)};
            let edge=(width-18).max(0);
            write_rect(p,ptr+4,(0,0,edge,height))?;
            write_rect(p,ptr+20,(edge,0,width,height))?;
            put32(p,ptr+36,0)?;
            w::put64(p,ptr+40,a[0])?;w::put64(p,ptr+48,edit)?;w::put64(p,ptr+56,list)?;Ok(1)
        }
        "SetDlgItemInt" | "GetDlgItemInt" => {
            let get=name=="GetDlgItemInt";
            let signed=a[3] as u32!=0;
            if get {put32(p,a[2],0)?;}
            let Some(h)=with(p,|s|s.gui.wins.values().find(|x|x.parent==a[0] && x.id as u32==a[1] as u32).map(|x|x.hwnd))
                else {return fail(p,ERROR_INVALID_WINDOW_HANDLE,0)};
            if !get {
                let t=if signed {format!("{}",a[2] as i32)} else {format!("{}",a[2] as u32)};
                return set_control_text(p,h,t);
            }
            let Some(t)=with(p,|s|s.gui.wins.get(&h).map(|x|x.title.clone())) else {return Ok(0)};
            let t=t.trim_start();
            let sign=usize::from(t.starts_with('-') || t.starts_with('+'));
            let end=sign+t.as_bytes()[sign..].iter().take_while(|c|c.is_ascii_digit()).count();
            let value=if signed {t[..end].parse::<i32>().ok().map(|n|n as u32)}
                else {t[..end].parse::<u32>().ok()};
            if let Some(value)=value {put32(p,a[2],1)?;Ok(value as u64)} else {Ok(0)}
        }
        "GetDlgItem" => Ok(with(p, |s| s.gui.wins.values().find(|x| x.parent == a[0] && x.id == a[1] & 0xFFFF).map(|x| x.hwnd)).unwrap_or(0)),
        "SetDlgItemTextA" | "SetDlgItemTextW" => { let h = with(p, |s| s.gui.wins.values().find(|x| x.parent == a[0] && x.id == a[1] & 0xFFFF).map(|x| x.hwnd)); match h { Some(h) => send(p, f, h, g::WM_SETTEXT, 0, a[2], wide), None => fail(p, ERROR_INVALID_WINDOW_HANDLE, 0) } }
        "GetDC" | "GetWindowDC" => Ok(with(p, |s| { let h = if a[0] == 0 { s.gui.shown().next().map(|x| x.hwnd).unwrap_or(0) } else { a[0] }; s.gui.acquire_dc(h).unwrap_or(0) })),
        "ReleaseDC" => {
            let released = with(p, |s| s.gui.release_dc(a[0], a[1]));
            if released { publish(p); Ok(1) } else { fail(p, ERROR_INVALID_HANDLE, 0) }
        }
        "FillRect" => { let r = read_rect(p, a[1])?; let ok = with(p, |s| s.gui.fill_rect(a[0], r, a[2])); Ok(ok as u64) }
        "FrameRect" => { let r = read_rect(p, a[1])?; let ok = with(p, |s| { let b = a[2]; s.gui.fill_rect(a[0], (r.0, r.1, r.2, r.1 + 1), b) && s.gui.fill_rect(a[0], (r.0, r.3 - 1, r.2, r.3), b) && s.gui.fill_rect(a[0], (r.0, r.1, r.0 + 1, r.3), b) && s.gui.fill_rect(a[0], (r.2 - 1, r.1, r.2, r.3), b) }); Ok(ok as u64) }
        "DrawTextA" | "DrawTextW" => { // (hdc, text, len, rect, format)
            if !with(p, |s| has_gdi_target(s, a[0])) { return fail(p, ERROR_INVALID_HANDLE, 0); }
            let t = str_arg(p, a[1], a[2] as u32 as i32 as i64, wide)?; let r = read_rect(p, a[3])?; let fl = arg(p, f, 4)? as u32;
            let (tw, th) = with(p, |s| { let size = font_px(s, a[0]); measure(&t, size) });
            if fl & 0x400 != 0 { write_rect(p, a[3], (r.0, r.1, r.0 + tw, r.1 + th))?; return Ok(th as u64); }
            let x = if fl & 1 != 0 { r.0 + (r.2 - r.0 - tw) / 2 } else if fl & 2 != 0 { r.2 - tw } else { r.0 };
            let y = if fl & 0x24 == 0x24 { r.1 + (r.3 - r.1 - th) / 2 } else if fl & 0x28 == 0x28 { r.3 - th } else { r.1 };
            if with(p, |s| text_out(s, a[0], x, y, &t)).is_none() { return fail(p, ERROR_INVALID_HANDLE, 0); }
            Ok(th as u64)
        }
        "MessageBoxA" | "MessageBoxW" | "MessageBoxExA" | "MessageBoxExW" => { let t = if a[1] == 0 { String::new() } else { cstr(p, a[1], wide)? }; let c = if a[2] == 0 { String::from("Error") } else { cstr(p, a[2], wide)? }; message_box(p, &t, &c, a[3] as u32) }
        "GetSystemMetrics" => { let (sw, sh) = crate::ui::fb::size().unwrap_or((1024, 768)); Ok(match a[0] { 0 | 16 => sw as u64, 1 => sh as u64, 17 => (sh as u64).saturating_sub(48), 4 => 34, 5 | 6 | 32 | 33 => 1, 11 | 12 => 32, 49 | 50 => 16, _ => 0 }) }
        "GetCaretBlinkTime" => Ok(500), // matches the HKOS desktop caret period
        "GetSysColor" => Ok({ let c = g::sys_color_for_theme(a[0] as u32, crate::ui::kit::active_colors()); (((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF)) as u64 }),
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
        "SetPropA" | "SetPropW" | "GetPropA" | "GetPropW" | "RemovePropA" | "RemovePropW" => {
            if a[1]==0 {return fail(p,87,0);}
            let key=if a[1]<65536 {format!("atom:{}",a[1])} else {
                let key=cstr(p,a[1],wide)?;
                if key.is_empty() || key.len()>1024 {return fail(p,87,0);}
                format!("name:{}",key.to_lowercase())
            };
            let result=with(p,|s|{
                let win=s.gui.wins.get_mut(&a[0]).ok_or(1400u32)?;
                let props=&mut win.properties;
                if name.starts_with("Set") {
                    if props.len()>=1024 && !props.contains_key(&key){return Err(8);}
                    props.insert(key,a[2]);
                    Ok(1)
                } else if name.starts_with("Remove") {Ok(props.remove(&key).unwrap_or(0))}
                else {Ok(props.get(&key).copied().unwrap_or(0))}
            });
            match result {Ok(v)=>Ok(v),Err(e)=>fail(p,e,0)}
        }
        "GetDoubleClickTime" => Ok(500),
        "GetDlgCtrlID" => match with(p,|s|s.gui.wins.get(&a[0]).map(|w|w.id as u32 as u64)) {
            Some(id)=>Ok(id),None=>fail(p,1400,0)
        },
        "GetAncestor" => Ok(with(p,|s|{
            let gui=&s.gui;
            let mut h=a[0];
            if !(1..=3).contains(&a[1]) {return 0;}
            for _ in 0..=gui.wins.len() {
                let Some(win)=gui.wins.get(&h) else {return 0};
                if a[1]==1 {return win.parent;}
                let next=if win.parent==0 && a[1]==3 {gui.owners.get(&h).copied().unwrap_or(0)} else {win.parent};
                if next==0 {return h;}
                h=next;
            }
            0
        })),
        "PtInRect" => {
            let (l,t,r,b)=read_rect(p,a[0])?;
            let (x,y)=(a[1] as i32,(a[1]>>32) as i32);
            Ok((l<=x && x<r && t<=y && y<b) as u64)
        }
        "EqualRect" => Ok((read_rect(p,a[0])?==read_rect(p,a[1])?) as u64),
        "OffsetRect" | "InflateRect" => {
            let (l,t,r,b)=read_rect(p,a[0])?;
            let (x,y)=(a[1] as i32,a[2] as i32);
            let (dx,dy)=if name=="InflateRect" {(x.wrapping_neg(),y.wrapping_neg())} else {(x,y)};
            write_rect(p,a[0],(l.wrapping_add(dx),t.wrapping_add(dy),r.wrapping_add(x),b.wrapping_add(y)))?;
            Ok(1)
        }
        "IntersectRect" => {
            let (l,t,r,b)=read_rect(p,a[1])?;
            let (x,y,z,w)=read_rect(p,a[2])?;
            let rect=(l.max(x),t.max(y),r.min(z),b.min(w));
            let hit=rect.0<rect.2 && rect.1<rect.3;
            write_rect(p,a[0],if hit {rect} else {(0,0,0,0)})?;
            Ok(hit as u64)
        }
        "IsCharLowerW" | "IsCharAlphaW" | "IsCharAlphaNumericW" => {
            let Some(ch)=char::from_u32(a[0] as u16 as u32) else {return Ok(0)};
            Ok(match name {"IsCharLowerW"=>ch.is_lowercase(),"IsCharAlphaW"=>ch.is_alphabetic(),_=>ch.is_alphanumeric()} as u64)
        }
        "IsWindow" => Ok(with(p, |s| s.gui.wins.contains_key(&a[0])) as u64),
        "IsWindowVisible" => Ok(with(p, |s| s.gui.wins.get(&a[0]).is_some_and(|x| x.visible)) as u64),
        "IsWindowEnabled" | "EnableWindow" => Ok(with(p,|s|{
            let Some(v)=s.gui.wins.get_mut(&a[0]) else{return 0};
            let disabled=v.style&0x08000000!=0;
            if name=="IsWindowEnabled"{return (!disabled) as u64}
            if a[1] as u32==0 {v.style|=0x08000000}else{v.style&=!0x08000000}
            v.invalid=true;
            disabled as u64
        })),
        "CheckDlgButton" | "IsDlgButtonChecked" => Ok(with(p,|s|{
            let Some(h)=s.gui.wins.values().find(|v|v.parent==a[0] && v.id as u32==a[1] as u32).map(|v|v.hwnd) else{return 0};
            if name=="IsDlgButtonChecked"{return *s.gui.checks.get(&h).unwrap_or(&0) as u64}
            if !s.gui.check_button(h,a[2]){return 0}
            render_control(s,h);
            1
        })),
        "CheckRadioButton" => Ok(with(p,|s|{
            let ids:Vec<_>=s.gui.wins.values().filter(|v|v.parent==a[0] && (a[1] as u32..=a[2] as u32).contains(&(v.id as u32)) && v.class.eq_ignore_ascii_case("button")).map(|v|(v.hwnd,v.id)).collect();
            for &(h,id) in &ids {s.gui.check_button(h,(id as u32==a[3] as u32) as u64);render_control(s,h);}
            (!ids.is_empty()) as u64
        })),
        "ReleaseCapture" => { with(p, |s| { let _ = s.gui.release_capture(); }); Ok(1) }
        "SetCapture" => Ok(with(p, |s| s.gui.set_capture(a[0]))),
        "GetCapture" => Ok(with(p, |s| s.gui.get_capture())),
        "GetFocus" | "GetActiveWindow" | "GetForegroundWindow" => Ok(with(p, |s| s.gui.focus)),
        "SetFocus" => { let t = now(); Ok(with(p, |s| s.gui.set_focus(a[0], t))) }
        "SetLayeredWindowAttributes" => {
            let ok = with(p, |s| s.gui.set_layered_attributes(a[0], g::colorref(a[1] as u32), a[2] as u8, a[3] as u32));
            if ok { publish(p); }
            Ok(ok as u64)
        }
        "GetLayeredWindowAttributes" => {
            let Some(attrs) = with(p, |s| s.gui.layered_attributes(a[0])) else { return Ok(0) };
            if a[1] != 0 { put32(p, a[1], g::colorref(attrs.color_key))?; }
            if a[2] != 0 { copy_out(p, a[2], &[attrs.alpha])?; }
            if a[3] != 0 { put32(p, a[3], attrs.flags)?; }
            Ok(1)
        }
        "SetProcessDPIAware" => {
            with(p, |s| s.gui.set_dpi_awareness(g::DpiAwareness::System));
            Ok(1)
        }
        "IsProcessDPIAware" => Ok(with(p, |s|
            (!matches!(s.gui.dpi_awareness, g::DpiAwareness::Unaware)) as u64)),
        // The compositor currently only hosts children in their parent's DPI mode.
        "GetThreadDpiHostingBehavior" => Ok(0),
        "SetThreadDpiHostingBehavior" => match a[0] as i32 {
            0 => Ok(0),
            1 => fail(p,50,u32::MAX as u64),
            _ => fail(p,87,u32::MAX as u64),
        },
        "GetThreadDpiAwarenessContext" | "SetThreadDpiAwarenessContext" => {
            let tid=crate::sched::current_tid();
            let set=name.starts_with("Set");
            if set && !matches!(a[0] as i64,-5..=-1) {return fail(p,87,0)}
            Ok(with(p,|s| {
                let previous=s.thread_dpi.get(&tid).copied().unwrap_or_else(||match s.gui.dpi_awareness {
                    g::DpiAwareness::Unaware => u64::MAX,
                    g::DpiAwareness::System => u64::MAX-1,
                    g::DpiAwareness::PerMonitorV2 => u64::MAX-3,
                });
                if set { s.thread_dpi.insert(tid,a[0]); }
                previous
            }))
        }
        "GetAwarenessFromDpiAwarenessContext" => Ok(match a[0] as i64 {
            -1 | -5 => 0, -2 => 1, -3 | -4 => 2, _ => u32::MAX as u64,
        }),
        "AreDpiAwarenessContextsEqual" => Ok((a[0]==a[1] && matches!(a[0] as i64,-5..=-1)) as u64),
        "GetProcessDpiAwareness" => {
            if !matches!(a[0], 0 | u64::MAX) || a[1] == 0 { return Ok(0x80070057); }
            let mode = with(p, |s| match s.gui.dpi_awareness {
                g::DpiAwareness::Unaware => 0u32,
                g::DpiAwareness::System => 1,
                g::DpiAwareness::PerMonitorV2 => 2,
            });
            copy_out(p,a[1],&mode.to_le_bytes())?;
            Ok(0)
        }
        "GetDpiForWindow" => Ok(with(p, |s| s.gui.dpi_for_window(a[0]) as u64)),
        "GetDpiForSystem" => Ok(with(p, |s| s.gui.system_dpi as u64)),
        "SetProcessDpiAwareness" | "SetProcessDpiAwarenessContext" => {
            let mode = match a[0] as i64 {
                0 | -1 => g::DpiAwareness::Unaware,
                1 | -2 => g::DpiAwareness::System,
                2 | -3 | -4 => g::DpiAwareness::PerMonitorV2,
                _ => return fail(p, 87, 0),
            };
            with(p, |s| s.gui.set_dpi_awareness(mode));
            Ok(if name == "SetProcessDpiAwareness" { 0 } else { 1 })
        }
        "GetSystemMetricsForDpi" => {
            let (sw, sh) = crate::ui::fb::size().unwrap_or((1024, 768));
            let dpi = (a[1] as u32).clamp(g::DEFAULT_DPI, 384);
            let v: i32 = match a[0] {
                0 | 16 => sw as i32,
                1 => sh as i32,
                17 => (sh as i32).saturating_sub(g::scale_for_dpi(48, dpi)),
                4 => g::scale_for_dpi(34, dpi),
                5 | 6 | 32 | 33 => g::scale_for_dpi(1, dpi).max(1),
                11 | 12 => g::scale_for_dpi(32, dpi),
                49 | 50 => g::scale_for_dpi(16, dpi),
                _ => 0,
            };
            Ok(v.max(0) as u64)
        }
        "GetParent" => Ok(with(p, |s| s.gui.wins.get(&a[0]).map(|x| x.parent)).unwrap_or(0)),
        "GetDesktopWindow" => Ok(0x10000),
        "FindWindowA" | "FindWindowW" | "FindWindowExA" | "FindWindowExW" => {
            let (parent,after,cls,title)=if name.contains("Ex"){(a[0],a[1],a[2],a[3])}else{(0,0,a[0],a[1])};
            let class=if cls==0{None}else{Some(class_name(p,cls,wide)?)};
            let text=if title==0{None}else{Some(cstr(p,title,wide)?)};
            Ok(with(p,|s|s.gui.wins.values().find(|v|v.parent==parent&&v.hwnd>after&&
                class.as_ref().is_none_or(|x|x.eq_ignore_ascii_case(&v.class))&&text.as_ref().is_none_or(|x|x.eq_ignore_ascii_case(&v.title))).map_or(0,|v|v.hwnd)))
        }
        "GetKeyState" | "GetAsyncKeyState" => Ok(with(p,|s|if s.modifiers & match a[0]{16=>4,17=>8,18=>16,_=>0}!=0{0x8000}else{0})),
        "LoadAcceleratorsW" | "LoadAcceleratorsA" => {
            let (base,size,lang)=with(p,|s|(s.image_base,s.image_size,s.thread_locales.get(&crate::sched::current_tid()).copied().unwrap_or(0x409)));
            if a[0]!=0&&a[0]!=base{return fail(p,1814,0)}
            let Some(leaf)=w::resource_leaf(p,base,9,a[1],lang,wide)else{return fail(p,1814,0)};
            let off=get32(p,leaf)? as u64;let len=get32(p,leaf+4)? as u64;
            if len==0||len>32768||len%8!=0||off+len>size{return fail(p,13,0)}
            if with(p,|s|s.accelerators.contains_key(&leaf)){return Ok(leaf)}
            let bytes=copy_in(p,base+off,len)?;
            let mut list=Vec::new();
            for rec in bytes.chunks_exact(8){
                let field=|i:usize|u16::from_le_bytes([rec[i],rec[i+1]]);
                list.push((field(0),field(2),field(4)));
                if field(0)&128!=0{break}
            }
            Ok(with(p,|s|{if s.accelerators.len()>=128{return 0}s.accelerators.insert(leaf,list);leaf}))
        }
        "TranslateAcceleratorW" | "TranslateAcceleratorA" => {
            let Some(m)=g::decode_msg(&copy_in(p,a[2],48)?)else{return Ok(0)};
            let command=with(p,|s|{
                let table=s.accelerators.get(&a[1])?;
                table.iter().find_map(|&(flags,key,id)|{
                    let valid=if flags&1!=0{matches!(m.message,0x100|0x104)&&flags&28==s.modifiers}
                        else{matches!(m.message,0x102|0x106)&&flags&16==s.modifiers&16};
                    (valid&&m.wparam==key as u64).then_some(id)
                })
            });
            let Some(id)=command else{return Ok(0)};
            let Some(callback)=wndproc(p,a[0])else{return Ok(0)};
            let step=(callback,[a[0],g::WM_COMMAND as u64,0x10000|id as u64,0]);
            w::run(p,f,Cont::new(f,VecDeque::from([step]),Finish::Value(1)))
        }
        "GetWindow" => Ok(with(p,|s|{
            let wins=&s.gui.wins;let Some(win)=wins.get(&a[0])else{return 0};
            let mut siblings=wins.values().filter(|v|v.parent==win.parent);
            match a[1] as u32{
                0=>siblings.next(),1=>siblings.next_back(),
                2=>siblings.find(|v|v.hwnd>win.hwnd),3=>siblings.rev().find(|v|v.hwnd<win.hwnd),
                5=>wins.values().find(|v|v.parent==win.hwnd),6=>Some(win),_=>None
            }.map_or(0,|v|v.hwnd)
        })),
        "GetClassNameA" | "GetClassNameW" => {
            let Some(class)=with(p,|s|s.gui.wins.get(&a[0]).map(|v|v.class.clone()))else{return fail(p,1400,0)};
            let cap=a[2] as i32;if cap<=0{return Ok(0)}
            let mut n=0;let mut text=String::new();
            for c in class.chars(){let k=if wide{c.len_utf16()}else{c.len_utf8()};if n+k>=cap as usize{break}text.push(c);n+=k;}
            Ok(w::put_str(p,a[1],cap as u64,&text,wide)?.unwrap_or(0))
        }
        "SetTimer" => { let id = if a[1] == 0 { 0x7000 + with(p, |s| s.gui.timers.len() as u64) } else { a[1] }; let ms = (a[2] as u32 as u64).clamp(10, 0x7FFF_FFFF);
            with(p, |s| { if s.gui.timers.len() < 256 { s.gui.timers.insert((a[0], id), (ms, crate::time::uptime_ms() + ms, a[3])); } }); Ok(id) }
        "KillTimer" => Ok(with(p, |s| s.gui.timers.remove(&(a[0], a[1])).is_some()) as u64),
        "GetMessageTime" => Ok(now() as u64),
        "CreateMenu" | "CreatePopupMenu" | "DestroyMenu" | "IsMenu" | "GetMenu" | "SetMenu" | "DrawMenuBar" | "GetSystemMenu" | "GetSubMenu" | "GetMenuItemID" | "GetMenuItemCount" | "EndMenu" | "RemoveMenu" | "DeleteMenu" | "GetMenuState" | "EnableMenuItem" | "CheckMenuItem" => {
            let r=with(p,|s|menu::op(&mut s.gui,name,a));
            if matches!(name,"DrawMenuBar"|"SetMenu"|"DestroyMenu"){publish(p)} Ok(r)
        }
        "LoadMenuW" | "LoadMenuA" => menu::load(p,a,wide),
        "AppendMenuW" | "AppendMenuA" | "InsertMenuW" | "InsertMenuA" | "ModifyMenuW" | "ModifyMenuA" => menu::append(p,f,name,a),
        "InsertMenuItemW" | "InsertMenuItemA" | "GetMenuItemInfoW" | "GetMenuItemInfoA" | "SetMenuItemInfoW" | "SetMenuItemInfoA" => menu::item_info(p,name,a),
        "TrackPopupMenu" | "TrackPopupMenuEx" => menu::track(p,arg(p,f,if name=="TrackPopupMenu"{5}else{4})?,a),
        "SetMenuInfo" => {
            if get32(p,a[1])?!=40 || get32(p,a[1]+4)?!=0x10 {return fail(p,87,0)}
            let style=get32(p,a[1]+8)?;
            Ok(with(p,|s|{let m=&mut s.gui.menus;if !m.lists.contains_key(&a[0]){return 0}m.styles.insert(a[0],style);1}))
        }
        "wsprintfA" | "wsprintfW" => { // cdecl varargs: (buf, fmt, ...), at most 1024 chars
            let fmtb: Vec<u8> = cstr(p, a[1], wide)?.into_bytes(); let mut args = crate::win_crt::CallArgs::new(p, f, 2);
            let out = hkos_kernel::win_fmt::format(&fmtb, &mut args); let s = String::from_utf8_lossy(&out[..out.len().min(1023)]).into_owned();
            match w::put_str(p, a[0], 1025, &s, wide)? { Ok(n) => Ok(n), Err(_) => Ok(0) } }
        "CharUpperA" | "CharLowerA" => { if a[0] < 0x10000 { let c = a[0] as u8; return Ok(if name == "CharUpperA" { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() } as u64); } let s = w::cstr_bytes(p, a[0], 1 << 16)?; let t: Vec<u8> = s.iter().map(|c| if name == "CharUpperA" { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() }).collect(); copy_out(p, a[0], &t)?; Ok(a[0]) }
        "CharPrevExA" => Ok(if a[2] > a[1] { a[2] - 1 } else { a[1] }),
        "MonitorFromWindow" | "MonitorFromPoint" | "MonitorFromRect" => Ok(0x10001),
        "GetMonitorInfoW" | "GetMonitorInfoA" => {
            if a[1] == 0 { return Ok(0); }
            let sz = get32(p, a[1])?;
            if sz < 40 { return Ok(0); }
            let (sw, sh) = crate::ui::fb::size().unwrap_or((1280, 800));
            let mut info = [0u8; 40];
            info[0..4].copy_from_slice(&sz.to_le_bytes());
            info[12..16].copy_from_slice(&(sw as i32).to_le_bytes());
            info[16..20].copy_from_slice(&(sh as i32).to_le_bytes());
            info[28..32].copy_from_slice(&(sw as i32).to_le_bytes());
            info[32..36].copy_from_slice(&((sh.saturating_sub(72)) as i32).to_le_bytes());
            info[36..40].copy_from_slice(&1u32.to_le_bytes()); // MONITORINFOF_PRIMARY
            copy_out(p, a[1], &info)?;
            Ok(1)
        }
        "SetRectEmpty" => {
            if a[0] != 0 { copy_out(p, a[0], &[0u8; 16])?; }
            Ok(1)
        }
        "GetDialogBaseUnits" => Ok((16u64 << 16) | 8u64),
        "MapDialogRect" => {
            if a[1] == 0 { return Ok(0); }
            let raw = copy_in(p, a[1], 16)?;
            let mut out = [0u8; 16];
            for i in 0..4 {
                let v = i32::from_le_bytes(raw[i * 4..i * 4 + 4].try_into().unwrap());
                let scaled = if i % 2 == 0 { v.saturating_mul(2) } else { v.saturating_mul(2) };
                out[i * 4..i * 4 + 4].copy_from_slice(&scaled.to_le_bytes());
            }
            copy_out(p, a[1], &out)?;
            Ok(1)
        }
        "MapVirtualKeyW" | "MapVirtualKeyA" => Ok(a[0] & 0xFF),
        name if unsupported_user32_export(name) => Err(i64::MIN),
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
        "CreatePen" => {
            let Some(pen) = g::create_pen(a[0] as u32, a[1] as u32 as i32, g::colorref(a[2] as u32)) else {
                return fail(p, ERROR_NOT_SUPPORTED, 0);
            };
            Ok(with(p, |s| s.gui.add_object(pen)))
        }
        "CreateFontA" | "CreateFontW" => Ok(with(p, |s| s.gui.add_object(Obj::Font { height: a[0] as u32 as i32 }))),
        "CreateFontIndirectA" | "CreateFontIndirectW" => { let h = get32(p, a[0])? as i32; Ok(with(p, |s| s.gui.add_object(Obj::Font { height: h }))) }
        "CreateCompatibleDC" => Ok(with(p,|s|if a[0]==0||s.gui.dcs.contains_key(&a[0]){s.gui.memory_dc()}else{0})),
        "DeleteDC" => Ok(with(p,|s|s.gui.delete_dc(a[0])) as u64),
        "CreateBitmap" => {
            let (w,h) = (a[0] as i32,a[1] as i32);
            if w == 0 || h == 0 { return Ok(with(p,|s|s.gui.bitmap(1,1,Vec::new()))); }
            let bits = a[3] as u32 as usize;
            if w < 0 || h < 0 || w as i64 * h as i64 > 8*1024*1024 ||
                a[2] as u32 != 1 || !matches!(bits,1|24|32) { return fail(p,87,0); }
            let data = arg(p,f,4)?;
            let mut pixels = Vec::new();
            if data != 0 {
                // Device-dependent scan lines are WORD aligned, unlike packed DIBs.
                let stride = (w as usize * bits).div_ceil(16)*2;
                if pixels.try_reserve_exact((w*h) as usize).is_err() { return fail(p,8,0); }
                for y in 0..h as u64 {
                    let Some(addr) = data.checked_add(y * stride as u64) else { return fail(p,87,0); };
                    let Ok(line) = copy_in(p,addr,stride as u64) else { return fail(p,998,0); };
                    for x in 0..w as usize {
                        let at = x*bits/8;
                        let rgb = if bits == 1 {
                            if line[at] & (0x80 >> (x%8)) != 0 { 0xffffff } else { 0 }
                        } else { u32::from_le_bytes([line[at],line[at+1],line[at+2],0]) };
                        pixels.push(rgb);
                    }
                }
            }
            Ok(with(p,|s|s.gui.bitmap(w,h,pixels)))
        }
        "CreateCompatibleBitmap" => Ok(with(p,|s|if s.gui.dcs.contains_key(&a[0]){s.gui.bitmap(a[1] as i32,a[2] as i32,Vec::new())}else{0})),
        "GetObjectW" | "GetObjectA" => {
            let Some((width,height))=with(p,|s|s.gui.bitmaps.get(&a[0]).map(|b|(b.w,b.h)))else{return Ok(0)};
            if a[2]==0{return Ok(32)}
            if (a[1] as i32)<32{return Ok(0)}
            let mut info=[0u8;32];
            for (i,n) in [0,width,height,width*4,1|(32<<16)].iter().enumerate(){info[4*i..4*i+4].copy_from_slice(&n.to_le_bytes());}
            copy_out(p,a[2],&info)?;Ok(32)
        }
        "BitBlt" | "StretchBlt" => {
            let h=arg(p,f,4)? as i32;let src=arg(p,f,5)?;let sx=arg(p,f,6)? as i32;let sy=arg(p,f,7)? as i32;
            let (sw,sh,rop)=if name=="StretchBlt"{(arg(p,f,8)? as i32,arg(p,f,9)? as i32,arg(p,f,10)?)}else{(a[3] as i32,h,arg(p,f,8)?)};
            if rop as u32!=0xcc0020{return fail(p,50,0)}
            Ok(with(p,|s|s.gui.blit(a[0],[a[1] as i32,a[2] as i32,a[3] as i32,h],src,[sx,sy,sw,sh])) as u64)
        }
        "SelectObject" => Ok(with(p, |s| s.gui.select(a[0], a[1]))),
        "DeleteObject" => Ok(with(p, |s| s.gui.delete_object(a[0])) as u64),
        "SetTextColor" | "SetBkColor" => { let c = g::colorref(a[1] as u32); let old = with(p, |s| s.gui.dcs.get_mut(&a[0]).map(|d| { let slot = if name == "SetTextColor" { &mut d.text } else { &mut d.bk }; core::mem::replace(slot, c) }));
            match old { Some(o) => Ok(g::colorref(o) as u64), None => Ok(0xFFFF_FFFF) } }
        "GetTextColor" | "GetBkColor" => Ok(with(p, |s| s.gui.dcs.get(&a[0]).map(|d| g::colorref(if name == "GetTextColor" { d.text } else { d.bk }))).unwrap_or(0xFFFF_FFFF) as u64),
        "SetBkMode" => {
            if !with(p, |s| has_gdi_target(s, a[0])) { return fail(p, ERROR_INVALID_HANDLE, 0); }
            match with(p, |s| s.gui.set_background_mode(a[0], a[1] as u32)) {
                Some(previous) => Ok(previous as u64),
                None => fail(p, ERROR_INVALID_PARAMETER, 0),
            }
        }
        "GdiFlush" => Ok(1),
        name if unsupported_gdi_export(name) => Err(i64::MIN),
        "TextOutA" | "TextOutW" => {
            let t = str_arg(p, arg(p, f, 3)?, arg(p, f, 4)? as u32 as i32 as i64, wide)?;
            if with(p, |s| text_out(s, a[0], a[1] as u32 as i32, a[2] as u32 as i32, &t)).is_some() { Ok(1) }
            else { fail(p, ERROR_INVALID_HANDLE, 0) }
        }
        "ExtTextOutA" | "ExtTextOutW" => {
            if a[3] != 0 || arg(p, f, 7)? != 0 { return fail(p, ERROR_NOT_SUPPORTED, 0); }
            let t = str_arg(p, arg(p, f, 5)?, arg(p, f, 6)? as u32 as i32 as i64, wide)?;
            if with(p, |s| text_out(s, a[0], a[1] as u32 as i32, a[2] as u32 as i32, &t)).is_some() { Ok(1) }
            else { fail(p, ERROR_INVALID_HANDLE, 0) }
        }
        "GetTextExtentPoint32A" | "GetTextExtentPoint32W" | "GetTextExtentPointA" | "GetTextExtentPointW" => {
            if !with(p, |s| has_gdi_target(s, a[0])) { return fail(p, ERROR_INVALID_HANDLE, 0); }
            let t = str_arg(p, a[1], a[2] as u32 as i32 as i64, wide)?; let (tw, th) = with(p, |s| { let size = font_px(s, a[0]); measure(&t, size) });
            put32(p, a[3], tw as u32)?; put32(p, a[3] + 4, th as u32)?; Ok(1) }
        "EnumFontFamiliesExW" => {
            if a[1]==0 || a[2]==0 || arg(p,f,4)? as u32!=0 {return fail(p,87,0);}
            let Some(size)=with(p,|s|s.gui.dcs.contains_key(&a[0]).then(||font_px(s,a[0]))) else {return fail(p,6,0)};
            let lf=copy_in(p,a[1],92)?;
            let units:Vec<u16>=lf[28..].chunks_exact(2).map(|s|u16::from_le_bytes([s[0],s[1]])).take_while(|&u|u!=0).collect();
            let family=String::from_utf16_lossy(&units);
            if !matches!(lf[23],0|1) {return Ok(1);}
            let mut rows=Vec::new();
            for (face,family_name,style,weight,pitch) in [
                (Face::Regular,"Inter","Regular",400i32,0x22u8),
                (Face::Light,"Inter","Light",300,0x22),
                (Face::Semibold,"Inter","SemiBold",600,0x22),
                (Face::Mono,"JetBrains Mono","Regular",400,0x31)
            ] {
                if !family.is_empty() && !family.eq_ignore_ascii_case(family_name) {continue;}
                // ENUMLOGFONTEXW (348 bytes) and NEWTEXTMETRICEXW at offset 352.
                let mut row=[0u8;464];
                let height=tx::line_h(face,size);
                let avg=tx::measure("abcdefghijklmnopqrstuvwxyz",face,size)/26;
                let max=tx::measure("W",face,size);
                for (offset,value) in [(0,-size),(16,weight),(352,height),(356,height*4/5),
                    (360,height-height*4/5),(372,avg),(376,max),(380,weight),(388,96),(392,96),
                    (416,size),(420,height),(424,avg)] {
                    row[offset..offset+4].copy_from_slice(&value.to_le_bytes());
                }
                row[27]=pitch;
                let full=format!("{} {}",family_name,style);
                for (offset,text) in [(28,family_name),(92,full.as_str()),(220,style),(284,"Western")] {
                    for (i,u) in text.encode_utf16().enumerate(){row[offset+2*i..offset+2*i+2].copy_from_slice(&u.to_le_bytes());}
                }
                row[396..404].copy_from_slice(&[32,0,126,0,63,0,32,0]);
                row[407]=if pitch==0x31 {0x34} else {0x27};
                row[428]=1;
                row[444]=1;
                rows.push(row);
            }
            if rows.is_empty(){return Ok(1);}
            let buf=w::heap_alloc(p,(rows.len()*464) as u64,true)?;
            if buf==0 {return fail(p,8,0);}
            let mut steps=VecDeque::new();
            for (i,row) in rows.iter().enumerate(){
                let at=buf+(i*464) as u64;
                if let Err(e)=copy_out(p,at,row) {w::heap_free(p,buf);return Err(e);}
                steps.push_back((a[2],[at,at+352,4,a[3]]));
            }
            let mut cont=Cont::new(f,steps,Finish::EnumFonts(buf));
            cont.last=1;
            w::run(p,f,cont)
        }
        "GetTextMetricsA" | "GetTextMetricsW" => {
            if !with(p, |s| has_gdi_target(s, a[0])) { return fail(p, ERROR_INVALID_HANDLE, 0); }
            let h = with(p, |s| { let size = font_px(s, a[0]); measure("M", size) }); let mut b = vec![0u8; if wide { 60 } else { 56 }];
            b[0..4].copy_from_slice(&(h.1 as u32).to_le_bytes()); b[4..8].copy_from_slice(&((h.1 * 4 / 5) as u32).to_le_bytes()); b[8..12].copy_from_slice(&((h.1 / 5) as u32).to_le_bytes()); b[20..24].copy_from_slice(&((h.0 * 3 / 4) as u32).to_le_bytes()); b[24..28].copy_from_slice(&(h.0 as u32).to_le_bytes());
            copy_out(p, a[1], &b)?; Ok(1) }
        "Rectangle" => { let r = (a[1] as u32 as i32, a[2] as u32 as i32, a[3] as u32 as i32, arg(p, f, 4)? as u32 as i32); Ok(with(p, |s| s.gui.rectangle(a[0], r)) as u64) }
        "MoveToEx" => {
            let old = with(p, |s| s.gui.move_to(a[0], a[1] as u32 as i32, a[2] as u32 as i32));
            if let Some((x, y)) = old {
                if a[3] != 0 {
                    let mut point = [0u8; 8];
                    point[..4].copy_from_slice(&(x as u32).to_le_bytes());
                    point[4..].copy_from_slice(&(y as u32).to_le_bytes());
                    copy_out(p, a[3], &point)?;
                }
                Ok(1)
            } else { Ok(0) }
        }
        "LineTo" => Ok(with(p, |s| s.gui.line_to(a[0], a[1] as u32 as i32, a[2] as u32 as i32)) as u64),
        "SetPixel" | "SetPixelV" => {
            let c = g::colorref(a[3] as u32);
            let ok = with(p, |s| s.gui.set_pixel(a[0], a[1] as u32 as i32, a[2] as u32 as i32, c));
            if ok { Ok(if name == "SetPixel" { a[3] & 0xFF_FFFF } else { 1 }) }
            else { Ok(if name == "SetPixel" { 0xFFFF_FFFF } else { 0 }) }
        }
        "GetPixel" => Ok(with(p, |s| s.gui.get_pixel(a[0], a[1] as u32 as i32, a[2] as u32 as i32)).map(|c| g::colorref(c) as u64).unwrap_or(0xFFFF_FFFF)),
        "GetMapMode" | "SetMapMode" => {
            let Some(old)=with(p,|s| {
                let map=&mut s.gui.dcs.get_mut(&a[0])?.map;
                let old=map.mode;
                Some(if name=="SetMapMode" && !map.select(a[1] as i32) {0} else {old})
            }) else {return fail(p,6,0)};
            if old==0 {return fail(p,87,0);}
            Ok(old as u64)
        }
        "GetWindowOrgEx" | "GetViewportOrgEx" | "GetWindowExtEx" | "GetViewportExtEx" |
        "SetWindowOrgEx" | "SetViewportOrgEx" | "SetWindowExtEx" | "SetViewportExtEx" |
        "OffsetWindowOrgEx" | "OffsetViewportOrgEx" | "ScaleWindowExtEx" | "ScaleViewportExtEx" => {
            let Some(mut map)=with(p,|s|s.gui.dcs.get(&a[0]).map(|d|d.map)) else {return fail(p,6,0)};
            let get=name.starts_with("Get");
            let scale=name.starts_with("Scale");
            let extent=name.ends_with("ExtEx");
            let window=name.contains("Window");
            let out=if get {a[1]} else if scale {arg(p,f,5)?} else {a[3]};
            let slot=match (extent,window) {
                (true,true)=>&mut map.logical,(true,false)=>&mut map.device,
                (false,true)=>&mut map.window,(false,false)=>&mut map.viewport,
            };
            let old=*slot;
            if !get && (!extent || map.mode>=7) {
                let (x,y)=(a[1] as i32,a[2] as i32);
                let next=if scale {
                    let mul=|v:i32,n:i32,d:i32| (v as i64*n as i64).checked_div(d as i64).and_then(|v|i32::try_from(v).ok());
                    mul(old.0,x,y).zip(mul(old.1,a[3] as i32,arg(p,f,4)? as i32))
                } else if name.starts_with("Offset") {
                    old.0.checked_add(x).zip(old.1.checked_add(y))
                } else {Some((x,y))};
                let Some(pair)=next else {return fail(p,87,0)};
                if extent && (pair.0==0 || pair.1==0) {return fail(p,87,0);}
                *slot=pair;
                if extent {map.adjust();}
            }
            if out!=0 {w::put64(p,out,old.0 as u32 as u64 | ((old.1 as u32 as u64)<<32))?;}
            else if get {return fail(p,87,0);}
            if !get && !with(p,|s|s.gui.dcs.get_mut(&a[0]).map(|d|d.map=map).is_some()) {return fail(p,6,0);}
            Ok(1)
        }
        "DPtoLP" | "LPtoDP" => {
            let Some(map)=with(p,|s|s.gui.dcs.get(&a[0]).map(|d|d.map)) else {return fail(p,6,0)};
            let count=a[2] as i32;
            if count<=0 || a[1]==0 {return fail(p,87,0);}
            let inverse=name=="DPtoLP";
            let mut addr=a[1];
            let mut left=count as u64*8;
            while left!=0 {
                let n=left.min(4096);
                let Ok(mut points)=copy_in(p,addr,n) else {return Ok(0)};
                for pair in points.chunks_exact_mut(8) {
                    let x=i32::from_le_bytes(pair[..4].try_into().unwrap());
                    let y=i32::from_le_bytes(pair[4..].try_into().unwrap());
                    if inverse && [x,y].iter().any(|v|!(-(1<<26)..(1<<26)).contains(v)) {return Ok(0);}
                    let Some((u,v))=map.point(x,y,inverse) else {return Ok(0)};
                    pair[..4].copy_from_slice(&u.to_le_bytes());
                    pair[4..].copy_from_slice(&v.to_le_bytes());
                }
                if copy_out(p,addr,&points).is_err(){return Ok(0);}
                addr+=n;
                left-=n;
            }
            Ok(1)
        }
        "GetDeviceCaps" => {
            if !with(p, |s| has_gdi_target(s, a[0])) { return fail(p, ERROR_INVALID_HANDLE, 0); }
            let (sw, sh) = crate::ui::fb::size().unwrap_or((1024, 768)); Ok(match a[1] { 8 => sw as u64, 10 => sh as u64, 12 => 32, 88 | 90 => 96, _ => 0 })
        }
        _ => Err(i64::MIN),
    } })()).and_then(|r| if r == Err(i64::MIN) { None } else { Some(r) })
}
// end exports

fn choices(p:&Process,h:u64,msg:u32,wp:u64,lp:u64,wide:bool)->Result<u64,i64>{
    let idx=wp as u32 as usize;
    let err=u64::MAX;
    let len=|t:&str|if wide{t.encode_utf16().count()}else{t.len()};
    if matches!(msg,0x148|0x189){
        let Some(t)=with(p,|s|Some(s.gui.choices.get(&h)?.items.get(idx)?.0.clone()))else{return Ok(err)};
        return Ok(w::put_str(p,lp,len(&t) as u64+1,&t,wide)?.unwrap_or(err))
    }
    let text=if matches!(msg,0x143|0x14a|0x180|0x181){cstr(p,lp,wide)?}else{String::new()};
    let result=with(p,|s|{
        let v=s.gui.choices.entry(h).or_default();
        match msg{
            0x143|0x14a|0x180|0x181=>{
                if text.len()>4096||v.items.len()>=2048{return err}
                let i=if matches!(msg,0x143|0x180)||idx==u32::MAX as usize{v.items.len()}else{idx};
                if i>v.items.len(){return err}
                if let Some(n)=v.selected.as_mut(){if *n>=i{*n+=1}}
                v.items.insert(i,(text,0));i as u64
            }
            0x144|0x182=>{if idx>=v.items.len(){return err}v.items.remove(idx);v.selected=v.selected.and_then(|n|if n==idx{None}else{Some(n-usize::from(n>idx))});v.items.len()as u64}
            0x145|0x18b=>v.items.len()as u64,
            0x147|0x188=>v.selected.map_or(err,|i|i as u64),
            0x149|0x18a=>v.items.get(idx).map_or(err,|e|len(&e.0)as u64),
            0x14b|0x184=>{*v=Default::default();if let Some(w)=s.gui.wins.get_mut(&h){w.title.clear()}0}
            0x14e|0x186=>{
                if idx>=v.items.len()&&idx!=u32::MAX as usize{return err}
                v.selected=(idx<v.items.len()).then_some(idx);
                if let Some(win)=s.gui.wins.get_mut(&h){win.title=v.items.get(idx).map(|x|x.0.clone()).unwrap_or_default()}
                v.selected.map_or(err,|i|i as u64)
            }
            0x14f=>{v.dropped=wp!=0;1}
            0x157=>v.dropped as u64,
            0x150|0x199=>v.items.get(idx).map_or(err,|x|x.1),
            0x151|0x19a=>if let Some(e)=v.items.get_mut(idx){e.1=lp;0}else{err},
            _=>err
        }
    });
    if matches!(msg,0x143|0x14a|0x180|0x181|0x144|0x182|0x14b|0x184|0x14e|0x186){with(p,|s|render_control(s,h));}
    Ok(result)
}


/// Single-line managed editor. Keep the insertion point on a UTF-8 boundary.
pub(crate) fn managed_editor(p:&Arc<Process>, title:&str, initial:&str)->Option<String>{
    if !crate::ui::desktop::active() || title.len()>512 || initial.len()>4096{return None}
    let width=(crate::ui::fb::size()?.0 as i32-40).clamp(200,560);
    let mut text=String::from(initial);
    let mut caret=text.len();
    let hwnd=with(p, |s| {
        ensure_builtins(s);
        s.gui.create("#32770",title,g::WS_VISIBLE,0,0,0,width,112,0,0)
    }).ok()?;
    crate::kprintln!("HKOS_MANAGED_EDITOR pid={} title={:?}",p.pid,title);
    let mut dirty=true;
    let mut done=false;
    while !done && !crate::sched::current_killed(){
        if dirty {
            let mut start=caret;
            let mut left=0;
            for (i,ch) in text[..caret].char_indices().rev().take(128){
                let dx=tx::measure(ch.encode_utf8(&mut [0;4]),Face::Regular,16);
                if left+dx>width-60{break}
                left+=dx;
                start=i;
            }
            let mut end=caret;
            for ch in text[caret..].chars().take(128){
                let dx=tx::measure(ch.encode_utf8(&mut [0;4]),Face::Regular,16);
                if left+dx>width-60{break}
                left+=dx;
                end+=ch.len_utf8();
            }
            with(p,|s|{
                let Some(win)=s.gui.wins.get_mut(&hwnd) else{return};
                let mut c=Canvas::new(0,0);
                c.buf=core::mem::take(&mut win.surface);
                c.w=width as usize;c.h=112;c.reset_clip();
                c.fill(0,0,width,112,0xF1F5FB);
                c.fill_rounded(14,14,width-28,48,[9;4],0x1558AC,255);
                c.fill_rounded(16,16,width-32,44,[7;4],0xFFFFFF,255);
                tx::draw(&mut c,26,27,&text[start..end],Face::Regular,16,0x112339);
                c.fill(26+tx::measure(&text[start..caret],Face::Regular,16),25,2,25,0x1354B2);
                tx::draw(&mut c,18,76,"Esc to close",Face::Semibold,14,0x254368);
                win.surface=core::mem::take(&mut c.buf);
                win.generation+=1;win.invalid=false;
            });
            publish(p);
            dirty=false;
        }
        let pending=INPUT.lock().remove(&p.pid);
        if let Some(q)=pending{
            for m in q{
                if m.hwnd!=hwnd {continue}
                if m.message==g::WM_CLOSE {done=true;break}
                if m.message!=g::WM_KEYDOWN{continue}
                let prev=||text[..caret].char_indices().next_back().map_or(0,|(i,_)|i);
                let next=||caret+text[caret..].chars().next().map_or(0,char::len_utf8);
                match m.wparam{
                    0x1b=>{done=true;break}
                    0x24=>caret=0,
                    0x23=>caret=text.len(),
                    0x25=>caret=prev(),
                    0x27=>caret=next(),
                    8 if caret>0=>{caret=prev();text.remove(caret);}
                    0x2e if caret<text.len()=>{text.remove(caret);}
                    _=>{
                        let Some(ch)=char::from_u32((m.lparam>>32) as u32) else{continue};
                        if ch.is_control() || text.len()+ch.len_utf8()>4096{continue}
                        text.insert(caret,ch);caret+=ch.len_utf8();
                    }
                }
                dirty=true;
            }
        }
        if !dirty && !done {crate::sched::sleep_ms(20);}
    }
    with(p,|s|s.gui.remove(&[hwnd]));
    publish(p);
    done.then_some(text)
}
