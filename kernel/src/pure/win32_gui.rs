// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Win32 GUI model for the HKOS Windows personality (no Wine): window classes, HWNDs, the per-thread
//! message queue (MSG layout, WM_PAINT synthesis, WM_QUIT), update regions and the GDI subset that
//! draws into each window's own 0xRRGGBB client surface (brushes, pens, rectangles, lines, pixels).
//! Pure and host-tested; kernel/src/windows.rs binds it to user32/gdi32 and the desktop shows the surfaces.
use alloc::{collections::{BTreeMap, VecDeque}, string::String, vec, vec::Vec};
use crate::damage::DamageList;
pub use crate::win_prefix::DpiAwareness;

pub const WM_NULL: u32 = 0; pub const WM_CREATE: u32 = 1; pub const WM_DESTROY: u32 = 2; pub const WM_MOVE: u32 = 3;
pub const WM_SIZE: u32 = 5; pub const WM_ACTIVATE: u32 = 6; pub const WM_SETFOCUS: u32 = 7; pub const WM_KILLFOCUS: u32 = 8;
pub const WM_SETTEXT: u32 = 0x0C; pub const WM_PAINT: u32 = 0x0F; pub const WM_CLOSE: u32 = 0x10; pub const WM_QUIT: u32 = 0x12;
pub const WM_ERASEBKGND: u32 = 0x14; pub const WM_SYSCOLORCHANGE: u32 = 0x15; pub const WM_SHOWWINDOW: u32 = 0x18; pub const WM_SETTINGCHANGE: u32 = 0x1A;
pub const WM_NCCREATE: u32 = 0x81; pub const WM_NCDESTROY: u32 = 0x82;
pub const WM_KEYDOWN: u32 = 0x100; pub const WM_KEYUP: u32 = 0x101; pub const WM_CHAR: u32 = 0x102; pub const WM_DEADCHAR: u32 = 0x103;
pub const WM_SYSKEYDOWN: u32 = 0x104; pub const WM_SYSKEYUP: u32 = 0x105; pub const WM_COMMAND: u32 = 0x111;
pub const WM_TIMER: u32 = 0x113; pub const WM_MOUSEMOVE: u32 = 0x200; pub const WM_LBUTTONDOWN: u32 = 0x201; pub const WM_LBUTTONUP: u32 = 0x202;
pub const WM_RBUTTONDOWN: u32 = 0x204; pub const WM_RBUTTONUP: u32 = 0x205; pub const WM_MOUSEWHEEL: u32 = 0x20A;
pub const WM_CAPTURECHANGED: u32 = 0x215; pub const WM_DPICHANGED: u32 = 0x2E0; pub const WM_THEMECHANGED: u32 = 0x031A; pub const WM_USER: u32 = 0x400;
pub const SPI_GETHIGHCONTRAST: u32 = 0x0042; pub const HCF_HIGHCONTRASTON: u32 = 0x0000_0001;
pub const WS_CHILD: u32 = 0x4000_0000; pub const WS_VISIBLE: u32 = 0x1000_0000; pub const WS_DISABLED: u32 = 0x0800_0000;
pub const WS_POPUP: u32 = 0x8000_0000; pub const WS_BORDER: u32 = 0x0080_0000; pub const WS_CAPTION: u32 = 0x00C0_0000;
pub const WS_THICKFRAME: u32 = 0x0004_0000;
pub const WS_EX_TOPMOST: u32 = 0x0000_0008; pub const WS_EX_TOOLWINDOW: u32 = 0x0000_0080; pub const WS_EX_LAYERED: u32 = 0x0008_0000;
pub const LWA_COLORKEY: u32 = 0x1; pub const LWA_ALPHA: u32 = 0x2;
pub const DEFAULT_DPI: u32 = 96;
pub const MOD_SHIFT: u16 = 0x04; pub const MOD_CTRL: u16 = 0x08; pub const MOD_ALT: u16 = 0x10; pub const MOD_ALTGR: u16 = 0x20;
pub const MAX_DAMAGE_RECTS_PER_WIN: usize = 16;
pub const MAX_HELD_KEYS: usize = 32;
pub const CW_USEDEFAULT: i32 = 0x8000_0000u32 as i32;
pub const SW_HIDE: u32 = 0;
pub const SW_SHOWNORMAL: u32 = 1;
pub const SW_SHOWMINIMIZED: u32 = 2;
pub const SW_SHOWMAXIMIZED: u32 = 3;
pub const SW_SHOW: u32 = 5;
pub const SW_MINIMIZE: u32 = 6;
pub const SW_RESTORE: u32 = 9;
/// Default client size for CW_USEDEFAULT (HKOS places top-level windows itself).
pub const DEFAULT_W: i32 = 640; pub const DEFAULT_H: i32 = 420; pub const MAX_DIM: i32 = 4096;
/// Bounded per-program resources so a buggy or hostile program cannot exhaust kernel memory.
pub const MAX_WINDOWS: usize = 256; pub const MAX_QUEUE: usize = 4096; pub const MAX_OBJECTS: usize = 8192;

/// COLORREF (0x00BBGGRR) -> 0xRRGGBB.
pub fn colorref(c: u32) -> u32 { ((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF) }
/// GetSysColor values HKOS reports (Kinetic Glass light client area), indexed by COLOR_*.
pub fn sys_color(i: u32) -> u32 { match i { 5 | 15 => 0xF4F6FA, 8 | 18 => 0x111827, 13 => 0x3B82F6, 14 => 0xFFFFFF, 1 | 2 => 0x1C2A44, _ => 0xE5E7EB } }

/// Theme-backed GetSysColor values (`0xRRGGBB`) derived from active `theme::Colors` (`HKUX-06-10`).
pub fn sys_color_for_theme(i: u32, pal: crate::theme::Colors) -> u32 {
    match i {
        0 | 3 | 12 | 15 => pal.control_bg(), // SCROLLBAR, INACTIVECAPTION, APPWORKSPACE, BTNFACE
        1 | 4 | 5 => pal.surface,            // DESKTOP, MENU, WINDOW
        2 | 10 | 13 => pal.accent,           // ACTIVECAPTION, ACTIVEBORDER, HIGHLIGHT
        6 | 20 => pal.border(true),          // WINDOWFRAME, BTNHIGHLIGHT
        7 | 8 | 18 => pal.text,              // MENUTEXT, WINDOWTEXT, BTNTEXT
        9 | 14 => pal.on_accent(),           // CAPTIONTEXT, HIGHLIGHTTEXT
        11 | 16 => pal.border(false),        // INACTIVEBORDER, BTNSHADOW
        17 | 19 => pal.text2,                // GRAYTEXT, INACTIVECAPTIONTEXT
        26 => pal.accent2,                   // HOTLIGHT
        _ => pal.control_bg(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Msg { pub hwnd: u64, pub message: u32, pub wparam: u64, pub lparam: u64, pub time: u32, pub x: i32, pub y: i32 }
/// x64 MSG: hwnd@0, message@8, wParam@16, lParam@24, time@32, pt@36, lPrivate@44; 48 bytes.
pub fn encode_msg(m: &Msg) -> [u8; 48] {
    let mut b = [0u8; 48];
    b[0..8].copy_from_slice(&m.hwnd.to_le_bytes()); b[8..12].copy_from_slice(&m.message.to_le_bytes());
    b[16..24].copy_from_slice(&m.wparam.to_le_bytes()); b[24..32].copy_from_slice(&m.lparam.to_le_bytes());
    b[32..36].copy_from_slice(&m.time.to_le_bytes()); b[36..40].copy_from_slice(&m.x.to_le_bytes()); b[40..44].copy_from_slice(&m.y.to_le_bytes()); b
}
pub fn decode_msg(b: &[u8]) -> Option<Msg> {
    if b.len() < 48 { return None; }
    let q = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap()); let d = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    Some(Msg { hwnd: q(0), message: d(8), wparam: q(16), lparam: q(24), time: d(32), x: d(36) as i32, y: d(40) as i32 })
}
pub fn make_lparam(lo: i32, hi: i32) -> u64 { ((lo as u32 & 0xFFFF) | ((hi as u32 & 0xFFFF) << 16)) as u64 }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Class { pub name: String, pub wndproc: u64, pub style: u32, pub background: u64, pub extra: u32 }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Obj { Brush(u32), NullBrush, Pen { color: u32, width: i32, null: bool }, Font { height: i32 } }
pub fn create_pen(style: u32, width: i32, color: u32) -> Option<Obj> {
    match style {
        0 if (0..=64).contains(&width) => Some(Obj::Pen { color, width: width.max(1), null: false }),
        5 => Some(Obj::Pen { color, width: 1, null: true }),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mapping {
    pub mode: i32,
    pub window: (i32,i32),
    pub viewport: (i32,i32),
    pub logical: (i32,i32),
    pub device: (i32,i32),
}
impl Default for Mapping {
    fn default() -> Self {
        Self { mode:1, window:(0,0), viewport:(0,0), logical:(1,1), device:(1,1) }
    }
}
impl Mapping {
    pub fn select(&mut self, mode:i32) -> bool {
        // Logical units per inch at the same 96 DPI reported by GetDeviceCaps.
        let units = match mode {
            1 => 1, 2|7 => 254, 3 => 2540, 4 => 100, 5 => 1000, 6 => 1440,
            8 => { self.mode=8; return true; }, _ => return false,
        };
        self.mode=mode;
        self.logical=(units,units);
        self.device=if mode==1 {(1,1)} else {(96,-96)};
        true
    }
    pub fn adjust(&mut self) {
        if self.mode != 7 { return; }
        let (x,y)=(self.logical.0.unsigned_abs() as i64,self.logical.1.unsigned_abs() as i64);
        let (w,h)=(self.device.0.unsigned_abs() as i64,self.device.1.unsigned_abs() as i64);
        if w*y > h*x {
            self.device.0 = (((h*x+y/2)/y).max(1)*self.device.0.signum() as i64) as i32;
        } else {
            self.device.1 = (((w*y+x/2)/x).max(1)*self.device.1.signum() as i64) as i32;
        }
    }
    pub fn point(&self, x:i32,y:i32,inverse:bool) -> Option<(i32,i32)> {
        let (a,b,m,n)=if inverse {(self.viewport,self.window,self.device,self.logical)}
            else {(self.window,self.viewport,self.logical,self.device)};
        let axis=|v:i32,src:i32,dst:i32,den:i32,num:i32| {
            if den==0 {return None;}
            let product=(v as i128-src as i128)*num as i128;
            let d=den as i128;
            let result=dst as i128+(product.abs()+d.abs()/2)/d.abs()*product.signum()*d.signum();
            let value=i32::try_from(result).ok()?;
            (inverse || (-(1<<26)..(1<<26)).contains(&value)).then_some(value)
        };
        Some((axis(x,a.0,b.0,m.0,n.0)?,axis(y,a.1,b.1,m.1,n.1)?))
    }
    pub fn bounds(&self,r:(i32,i32,i32,i32))->Option<(i32,i32,i32,i32)> {
        let (x,y)=self.point(r.0,r.1,false)?;
        let (u,v)=self.point(r.2,r.3,false)?;
        Some((x.min(u),y.min(v),x.max(u),y.max(v)))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dc { pub map: Mapping, pub hwnd: u64, pub text: u32, pub bk: u32, pub opaque: bool, pub brush: u64, pub pen: u64, pub font: u64, pub pos: (i32, i32) }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Win {
    pub properties: BTreeMap<String,u64>,
    pub hwnd: u64, pub class: String, pub title: String, pub style: u32, pub ex_style: u32, pub parent: u64,
    pub x: i32, pub y: i32, pub w: i32, pub h: i32, pub wndproc: u64, pub visible: bool, pub invalid: bool, pub erase: bool,
    pub user_data: u64, pub id: u64, pub surface: Vec<u32>, pub generation: u64, pub background: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuiError { ClassExists, NoClass, TooMany, BadSize, NoWindow }

#[path="menus.rs"] pub mod menus;
#[path="bitmap_dc.rs"] mod bitmap_dc;
#[derive(Default)]
pub struct Choice {pub items:Vec<(String,u64)>,pub selected:Option<usize>,pub dropped:bool}
#[derive(Default)]
pub struct ReportList {
    pub pending_text:Vec<(usize,usize,bool)>,
    pub columns:Vec<(String,i32)>,
    pub rows:Vec<(Vec<String>,u64,u32)>,
    pub first:usize,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayeredAttrs {
    pub color_key: u32,
    pub alpha: u8,
    pub flags: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NonClientMetrics {
    pub caption_h: i32,
    pub border_x: i32,
    pub border_y: i32,
    pub menu_h: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpiChangedInfo {
    pub msg: Msg,
    pub suggested_rect: (i32, i32, i32, i32),
    pub old_dpi: u32,
    pub new_dpi: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DestroyCleanup {
    pub lost_focus: bool,
    pub lost_capture: bool,
    pub restored_focus: u64,
    pub released_owners: Vec<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeadKeyOutcome {
    Pending(char),
    Composed(char),
    Pair(char, char),
    PassThrough(char),
}

/// Tracks held keys per HWND and AltGr/dead-key composition state (zero floats).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyTranslator {
    pressed: Vec<(u64, u32)>,
    pending_dead: Option<char>,
}

pub struct ToolButton {
    pub data:u64, pub string_ref:u64,
    pub image:i32,
    pub command:u32, pub label:String, pub state:u8, pub style:u8
}
impl ToolButton {
    pub fn width(&self)->i32 {
        if self.state&8!=0 {0} else if self.style&1!=0 {8}
        else {(self.label.chars().count().min(64) as i32*8+16).max(32)}
    }
}

pub struct TreeControl {
    pub view: crate::controls::TreeViewState,
    pub data: BTreeMap<u32,u64>,
    pub next: u32,
    pub top: usize,
}

pub struct Session {
    pub trees:BTreeMap<u64,TreeControl>,
    pub toolbar_images:BTreeMap<(u64,u16),u64>,
    pub toolbars:BTreeMap<u64,Vec<ToolButton>>,
    pub bands:BTreeMap<u64,Vec<(u64,i32)>>,
    pub checks:BTreeMap<u64,u8>,
    pub reports:BTreeMap<u64,ReportList>,
    pub subclasses: BTreeMap<u64,Vec<(u64,u64,u64)>>,
    pub choices:BTreeMap<u64,Choice>,
    pub bitmaps:BTreeMap<u64,Win>, defaults:BTreeMap<u64,u64>,
    pub menus: menus::Menus,
    pub classes: BTreeMap<String, Class>, pub wins: BTreeMap<u64, Win>, pub queue: VecDeque<Msg>, pub quit: Option<i32>,
    pub objects: BTreeMap<u64, Obj>, pub dcs: BTreeMap<u64, Dc>, next_hwnd: u64, next_obj: u64, pub focus: u64,
    paint_dcs: BTreeMap<u64, u64>, window_dc_refs: BTreeMap<u64, u32>,
    pub capture: u64,
    pub damage: BTreeMap<u64, DamageList>,
    pub layered: BTreeMap<u64, LayeredAttrs>,
    pub dpi_awareness: DpiAwareness,
    pub system_dpi: u32,
    pub window_dpi: BTreeMap<u64, u32>,
    pub owners: BTreeMap<u64, u64>,
    pub modal_owners: BTreeMap<u64, u64>,
    pub key_state: KeyTranslator,
    /// Characters waiting for TranslateMessage: (virtual key, character) in arrival order.
    pub chars: VecDeque<(u32, u32)>, pub timers: BTreeMap<(u64, u64), (u64, u64, u64)>,
}

/// Stock objects (GetStockObject index -> handle 0x8000_0000 | index).
pub const STOCK_BASE: u64 = 0x8000_0000;
fn stock(i: u64) -> Option<Obj> {
    Some(match i { 0 => Obj::Brush(0xFFFFFF), 1 => Obj::Brush(0xC0C0C0), 2 => Obj::Brush(0x808080), 3 => Obj::Brush(0x404040), 4 => Obj::Brush(0), 5 => Obj::NullBrush,
        6 => Obj::Pen { color: 0xFFFFFF, width: 1, null: false }, 7 => Obj::Pen { color: 0, width: 1, null: false }, 8 => Obj::Pen { color: 0, width: 1, null: true },
        10..=17 => Obj::Font { height: 16 }, 18 => Obj::Brush(0xFFFFFF), 19 => Obj::Pen { color: 0, width: 1, null: false }, _ => return None })
}

impl Default for Session { fn default() -> Self { Self::new() } }
impl Session {
    pub fn new() -> Self {
        Self {
            trees:BTreeMap::new(), toolbar_images:BTreeMap::new(), toolbars:BTreeMap::new(), bands:BTreeMap::new(),
            checks: BTreeMap::new(), reports: BTreeMap::new(), subclasses: BTreeMap::new(),
            choices: BTreeMap::new(), bitmaps: BTreeMap::new(), defaults: BTreeMap::new(),
            menus: menus::Menus::default(), classes: BTreeMap::new(), wins: BTreeMap::new(),
            queue: VecDeque::new(), quit: None, objects: BTreeMap::new(), dcs: BTreeMap::new(),
            next_hwnd: 0x10010, next_obj: 0x20000, focus: 0, capture: 0,
            paint_dcs: BTreeMap::new(), window_dc_refs: BTreeMap::new(),
            damage: BTreeMap::new(), layered: BTreeMap::new(),
            dpi_awareness: DpiAwareness::Unaware, system_dpi: DEFAULT_DPI, window_dpi: BTreeMap::new(),
            owners: BTreeMap::new(), modal_owners: BTreeMap::new(), key_state: KeyTranslator::default(),
            chars: VecDeque::new(), timers: BTreeMap::new(),
        }
    }
    pub fn register_class(&mut self, c: Class) -> Result<u16, GuiError> {
        let key = c.name.to_ascii_lowercase(); if self.classes.contains_key(&key) { return Err(GuiError::ClassExists); }
        if self.classes.len() >= 512 { return Err(GuiError::TooMany); }
        self.classes.insert(key, c); Ok(0xC000 + self.classes.len() as u16)
    }
    pub fn class(&self, name: &str) -> Option<&Class> { self.classes.get(&name.to_ascii_lowercase()) }
    /// CreateWindowEx bookkeeping: client size from the request (CW_USEDEFAULT -> HKOS default), surface allocated.
    pub fn create(&mut self, class: &str, title: &str, style: u32, ex_style: u32, x: i32, y: i32, w: i32, h: i32, parent: u64, id: u64) -> Result<u64, GuiError> {
        let c = self.class(class).ok_or(GuiError::NoClass)?.clone();
        if self.wins.len() >= MAX_WINDOWS { return Err(GuiError::TooMany); }
        let w = if w <= 0 { DEFAULT_W } else { w }; let h = if h <= 0 { DEFAULT_H } else { h };
        if w > MAX_DIM || h > MAX_DIM { return Err(GuiError::BadSize); }
        let (x, y) = (if x == CW_USEDEFAULT { 0 } else { x }, if y == CW_USEDEFAULT { 0 } else { y });
        let hwnd = self.next_hwnd; self.next_hwnd += 2;
        let bg = if c.background != 0 { c.background } else { 0 };
        let fill = self.brush_color(bg).unwrap_or(0xFFFFFF);
        self.wins.insert(hwnd, Win { properties: BTreeMap::new(), hwnd, class: c.name.clone(), title: title.into(), style, ex_style, parent, x, y, w, h, wndproc: c.wndproc,
            visible: style & WS_VISIBLE != 0, invalid: true, erase: true, user_data: 0, id, surface: vec![fill; (w * h) as usize], generation: 1, background: bg });
        self.record_damage(hwnd, (0, 0, w, h));
        self.window_dpi.insert(hwnd, self.system_dpi);
        if parent == 0 && self.focus == 0 { self.focus = hwnd; }
        Ok(hwnd)
    }
    /// Top-level windows the desktop should show.
    pub fn shown(&self) -> impl Iterator<Item = &Win> { self.wins.values().filter(|w| w.visible && w.parent == 0) }
    /// DestroyWindow order: the window, then its children (depth first). Callers send WM_DESTROY in this order.
    pub fn destroy_order(&self, hwnd: u64) -> Vec<u64> {
        let mut out = Vec::new(); if !self.wins.contains_key(&hwnd) { return out; }
        let mut st = vec![hwnd];
        while let Some(h) = st.pop() { out.push(h); for c in self.wins.values().filter(|w| w.parent == h) { st.push(c.hwnd); } }
        out
    }
    pub fn remove(&mut self, hwnds: &[u64]) {
        let _ = self.remove_with_cleanup(hwnds, 0);
    }
    /// Descend visible children in reverse creation order. Coordinates are
    /// relative to the parent at each level, including nested panels.
    pub fn hit_child(&self, root:u64, mut x:i32, mut y:i32)->Option<(u64,i32,i32)> {
        let mut parent=root;
        for _ in 0..=self.wins.len() {
            let Some(child)=self.wins.values().rev().find(|c| {
                c.parent==parent && c.visible && c.style&0x08000000==0 &&
                (0..c.w).contains(&x.saturating_sub(c.x)) &&
                (0..c.h).contains(&y.saturating_sub(c.y))
            }) else {return (parent!=root).then_some((parent,x,y));};
            x-=child.x;
            y-=child.y;
            parent=child.hwnd;
        }
        None
    }
    pub fn post(&mut self, m: Msg) -> bool { if self.queue.len() >= MAX_QUEUE { return false; } self.queue.push_back(m); true }
    pub fn post_quit(&mut self, code: i32) { self.quit = Some(code); }
    /// GetMessage/PeekMessage order: posted messages, then WM_QUIT, then WM_PAINT for an invalid window.
    /// `filter` is (hwnd, min, max) as in Win32 (0 = any). `remove` false peeks.
    pub fn next(&mut self, filter: (u64, u32, u32), remove: bool, now: u32) -> Option<Msg> {
        let (fh, lo, hi) = filter;
        let ok = |m: &Msg| (fh == 0 || m.hwnd == fh) && ((lo == 0 && hi == 0) || (m.message >= lo && m.message <= hi));
        if let Some(i) = self.queue.iter().position(ok) { return if remove { self.queue.remove(i) } else { self.queue.get(i).copied() }; }
        if let Some(code) = self.quit { let m = Msg { message: WM_QUIT, wparam: code as u64, time: now, ..Msg::default() }; if ok(&m) { if remove { self.quit = None; } return Some(m); } }
        let paint = self.wins.values().find(|w| w.visible && w.invalid && (fh == 0 || w.hwnd == fh)).map(|w| w.hwnd);
        if let Some(h) = paint { let m = Msg { hwnd: h, message: WM_PAINT, time: now, ..Msg::default() }; if ok(&m) { return Some(m); } }
        None
    }
    pub fn invalidate(&mut self, hwnd: u64, erase: bool) -> bool {
        self.invalidate_rect(hwnd, None, erase)
    }
    /// Invalidate a Win32 client `RECT` `(left, top, right, bottom)` (or whole client area when `None`).
    pub fn invalidate_rect(&mut self, hwnd: u64, rect: Option<(i32, i32, i32, i32)>, erase: bool) -> bool {
        if hwnd == 0 {
            let ids: Vec<(u64, i32, i32)> = self.wins.values().map(|w| (w.hwnd, w.w, w.h)).collect();
            for (h, ww, hh) in ids {
                if let Some(w) = self.wins.get_mut(&h) { w.invalid = true; w.erase |= erase; }
                let r = rect.map_or((0, 0, ww, hh), |(l, t, r, b)| (l, t, r.saturating_sub(l), b.saturating_sub(t)));
                self.record_damage(h, r);
            }
            return true;
        }
        let Some((ww, hh)) = self.wins.get_mut(&hwnd).map(|w| { w.invalid = true; w.erase |= erase; (w.w, w.h) }) else {
            return false;
        };
        let r = rect.map_or((0, 0, ww, hh), |(l, t, r, b)| (l, t, r.saturating_sub(l), b.saturating_sub(t)));
        self.record_damage(hwnd, r);
        true
    }
    pub fn record_damage(&mut self, hwnd: u64, r: (i32, i32, i32, i32)) {
        let Some((ww, hh)) = self.wins.get(&hwnd).map(|w| (w.w, w.h)) else { return };
        self.damage
            .entry(hwnd)
            .or_insert_with(|| DamageList::new(MAX_DAMAGE_RECTS_PER_WIN))
            .add(r, ww, hh);
    }
    pub fn take_damage(&mut self, hwnd: u64) -> Vec<(i32, i32, i32, i32)> {
        self.damage.get_mut(&hwnd).map_or_else(Vec::new, DamageList::take_all)
    }
    pub fn peek_damage(&self, hwnd: u64) -> &[(i32, i32, i32, i32)] {
        self.damage.get(&hwnd).map_or(&[], DamageList::rects)
    }
    /// BeginPaint: returns (hdc, erase-requested) and validates the window.
    pub fn begin_paint(&mut self, hwnd: u64) -> Option<(u64, bool)> {
        if self.paint_dcs.contains_key(&hwnd) { return None; }
        let (erase, bg, ww, hh) = {
            let w = self.wins.get_mut(&hwnd)?;
            let erase = w.erase; w.invalid = false; w.erase = false;
            (erase, w.background, w.w, w.h)
        };
        if erase {
            if let Some(c) = self.brush_color(bg) {
                if let Some(w) = self.wins.get_mut(&hwnd) { fill(&mut w.surface, ww, hh, 0, 0, ww, hh, c); }
                self.record_damage(hwnd, (0, 0, ww, hh));
            }
        }
        let hdc = self.get_dc(hwnd)?;
        self.paint_dcs.insert(hwnd, hdc);
        Some((hdc, erase))
    }
    pub fn end_paint(&mut self, hwnd: u64, hdc: u64) -> bool {
        if self.paint_dcs.get(&hwnd) != Some(&hdc) { return false; }
        self.paint_dcs.remove(&hwnd);
        if !self.window_dc_refs.contains_key(&hwnd) { self.dcs.remove(&hdc); }
        true
    }
    pub fn get_dc(&mut self, hwnd: u64) -> Option<u64> {
        if !self.wins.contains_key(&hwnd) { return None; }
        let hdc = hwnd | 0x4000_0000;
        self.dcs.entry(hdc).or_insert(Dc { map: Mapping::default(), hwnd, text: 0, bk: 0xFFFFFF, opaque: true, brush: STOCK_BASE, pen: STOCK_BASE | 7, font: STOCK_BASE | 13, pos: (0, 0) });
        Some(hdc)
    }
    pub fn acquire_dc(&mut self, hwnd: u64) -> Option<u64> {
        let hdc = self.get_dc(hwnd)?;
        let refs = self.window_dc_refs.entry(hwnd).or_default();
        *refs = refs.checked_add(1)?;
        Some(hdc)
    }
    pub fn release_dc(&mut self, hwnd: u64, hdc: u64) -> bool {
        let Some(owner) = self.dcs.get(&hdc).map(|dc| dc.hwnd) else { return false };
        if hwnd != 0 && hwnd != owner { return false; }
        let Some(refs) = self.window_dc_refs.get_mut(&owner) else { return false };
        if *refs == 0 { return false; }
        *refs -= 1;
        if *refs == 0 {
            self.window_dc_refs.remove(&owner);
            if self.paint_dcs.get(&owner) != Some(&hdc) { self.dcs.remove(&hdc); }
        }
        true
    }
    pub fn resize(&mut self, hwnd: u64, w: i32, h: i32) -> bool {
        let w = w.clamp(1, MAX_DIM); let h = h.clamp(1, MAX_DIM); let bgc = self.wins.get(&hwnd).and_then(|x| self.brush_color(x.background)).unwrap_or(0xFFFFFF);
        let Some(win) = self.wins.get_mut(&hwnd) else { return false };
        if win.w == w && win.h == h { return false; }
        let mut s = vec![bgc; (w * h) as usize];
        for y in 0..h.min(win.h) { for x in 0..w.min(win.w) { s[(y * w + x) as usize] = win.surface[(y * win.w + x) as usize]; } }
        win.surface = s; win.w = w; win.h = h; win.invalid = true; win.erase = true; win.generation += 1;
        self.record_damage(hwnd, (0, 0, w, h));
        true
    }
    pub fn add_object(&mut self, o: Obj) -> u64 { if self.objects.len() >= MAX_OBJECTS { return 0; } let h = self.next_obj; self.next_obj += 4; self.objects.insert(h, o); h }
    pub fn object(&self, h: u64) -> Option<Obj> { if h & STOCK_BASE != 0 && h < STOCK_BASE + 32 { stock(h & 0xFF) } else { self.objects.get(&h).copied() } }
    pub fn delete_object(&mut self, h: u64) -> bool { if h & STOCK_BASE != 0 { return true; } if self.bitmaps.contains_key(&h){
        if self.dcs.values().any(|d|d.hwnd==h)||self.defaults.values().any(|&b|b==h){return false}
        return self.bitmaps.remove(&h).is_some()
    } self.objects.remove(&h).is_some() }
    /// A brush handle may also be a system color index + 1 (COLOR_WINDOW+1 etc.), as WNDCLASS.hbrBackground allows.
    pub fn brush_color(&self, h: u64) -> Option<u32> {
        if h == 0 { return None; } if h <= 31 { return Some(sys_color(h as u32 - 1)); }
        match self.object(h)? { Obj::Brush(c) => Some(c), _ => None }
    }
    pub fn select(&mut self, hdc: u64, obj: u64) -> u64 {
        if self.bitmaps.contains_key(&obj){
            if !self.defaults.contains_key(&hdc)||self.dcs.iter().any(|(&h,d)|h!=hdc&&d.hwnd==obj)||self.defaults.iter().any(|(&h,&b)|b==obj&&h!=hdc){return 0}
            return core::mem::replace(&mut self.dcs.get_mut(&hdc).unwrap().hwnd,obj)
        }
        let Some(o) = self.object(obj) else { return 0 }; let Some(dc) = self.dcs.get_mut(&hdc) else { return 0 };
        let slot = match o { Obj::Brush(_) | Obj::NullBrush => &mut dc.brush, Obj::Pen { .. } => &mut dc.pen, Obj::Font { .. } => &mut dc.font };
        core::mem::replace(slot, obj)
    }
    fn target(&mut self, hdc: u64) -> Option<(Dc, &mut Win)> { let dc = self.dcs.get(&hdc)?.clone(); let w = self.wins.get_mut(&dc.hwnd).or_else(||self.bitmaps.get_mut(&dc.hwnd))?; w.generation += 1; Some((dc, w)) }
    pub fn fill_rect(&mut self, hdc: u64, r: (i32, i32, i32, i32), brush: u64) -> bool {
        let Some(r)=self.dcs.get(&hdc).and_then(|dc|dc.map.bounds(r)) else {return false};

        let Some(c) = self.brush_color(brush) else { return false };
        let Some((dc, w)) = self.target(hdc) else { return false };
        let (ww, hh) = (w.w, w.h);
        fill(&mut w.surface, ww, hh, r.0, r.1, r.2 - r.0, r.3 - r.1, c);
        self.record_damage(dc.hwnd, (r.0, r.1, r.2.saturating_sub(r.0), r.3.saturating_sub(r.1)));
        true
    }
    /// Rectangle/Ellipse-free subset: Rectangle fills with the selected brush and outlines with the selected pen.
    pub fn rectangle(&mut self, hdc: u64, r: (i32, i32, i32, i32)) -> bool {
        let Some(r)=self.dcs.get(&hdc).and_then(|dc|dc.map.bounds(r)) else {return false};

        let Some(dc) = self.dcs.get(&hdc).cloned() else { return false };
        let brush = match self.object(dc.brush) { Some(Obj::Brush(c)) => Some(c), _ => None };
        let pen = match self.object(dc.pen) { Some(Obj::Pen { color, width, null: false }) => Some((color, width.max(1))), _ => None };
        let Some((_, w)) = self.target(hdc) else { return false }; let (ww, hh) = (w.w, w.h);
        if let Some(c) = brush { fill(&mut w.surface, ww, hh, r.0, r.1, r.2 - r.0, r.3 - r.1, c); }
        if let Some((c, t)) = pen { let (x, y, rw, rh) = (r.0, r.1, r.2 - r.0, r.3 - r.1);
            fill(&mut w.surface, ww, hh, x, y, rw, t, c); fill(&mut w.surface, ww, hh, x, y + rh - t, rw, t, c); fill(&mut w.surface, ww, hh, x, y, t, rh, c); fill(&mut w.surface, ww, hh, x + rw - t, y, t, rh, c); }
        self.record_damage(dc.hwnd, (r.0, r.1, r.2.saturating_sub(r.0), r.3.saturating_sub(r.1)));
        true
    }
    pub fn set_pixel(&mut self, hdc: u64, x: i32, y: i32, c: u32) -> bool {
        let Some((x,y))=self.dcs.get(&hdc).and_then(|dc|dc.map.point(x,y,false)) else {return false};

        let Some(dc) = self.dcs.get(&hdc) else { return false };
        let Some(target) = self.wins.get(&dc.hwnd).or_else(|| self.bitmaps.get(&dc.hwnd)) else { return false };
        if x < 0 || y < 0 || x >= target.w || y >= target.h { return false; }
        let Some((dc, w)) = self.target(hdc) else { return false };
        w.surface[(y * w.w + x) as usize] = c;
        self.record_damage(dc.hwnd, (x, y, 1, 1));
        true
    }
    pub fn set_background_mode(&mut self, hdc: u64, mode: u32) -> Option<u32> {
        if !matches!(mode, 1 | 2) { return None; }
        let dc = self.dcs.get_mut(&hdc)?;
        let previous = if dc.opaque { 2 } else { 1 };
        dc.opaque = mode == 2;
        Some(previous)
    }
    pub fn get_pixel(&self, hdc: u64, x: i32, y: i32) -> Option<u32> {
        let (x,y)=self.dcs.get(&hdc)?.map.point(x,y,false)?;
         let key=self.dcs.get(&hdc)?.hwnd;let w=self.wins.get(&key).or_else(||self.bitmaps.get(&key))?; if x >= 0 && y >= 0 && x < w.w && y < w.h { Some(w.surface[(y * w.w + x) as usize]) } else { None } }
    pub fn move_to(&mut self, hdc: u64, x: i32, y: i32) -> Option<(i32, i32)> { let d = self.dcs.get_mut(&hdc)?; Some(core::mem::replace(&mut d.pos, (x, y))) }
    /// LineTo with the selected pen (Bresenham, end point excluded as in GDI).
    pub fn line_to(&mut self, hdc: u64, x1: i32, y1: i32) -> bool {
        let Some(dc) = self.dcs.get(&hdc).cloned() else { return false };
        let pen = match self.object(dc.pen) { Some(Obj::Pen { color, width, null }) => if null { None } else { Some((color, width.max(1))) }, _ => Some((0, 1)) };
        if let Some(d) = self.dcs.get_mut(&hdc) { d.pos = (x1, y1); }
        let Some(start)=dc.map.point(dc.pos.0,dc.pos.1,false) else {return false};
        let Some((x1,y1))=dc.map.point(x1,y1,false) else {return false};
        let Some((c, t)) = pen else { return true }; let Some((_, w)) = self.target(hdc) else { return false };
        let (mut x, mut y) = start; let (dx, dy) = ((x1 - x).abs(), -(y1 - y).abs()); let (sx, sy) = (if x < x1 { 1 } else { -1 }, if y < y1 { 1 } else { -1 });
        let mut err = dx + dy; let (ww, hh) = (w.w, w.h); let mut n = 0;
        let (x0, y0) = (start.0.min(x1).saturating_sub(t), start.1.min(y1).saturating_sub(t));
        let (bx1, by1) = (start.0.max(x1).saturating_add(t), start.1.max(y1).saturating_add(t));
        while (x, y) != (x1, y1) && n < 20000 { fill(&mut w.surface, ww, hh, x - (t - 1) / 2, y - (t - 1) / 2, t, t, c); let e2 = 2 * err; if e2 >= dy { err += dy; x += sx; } if e2 <= dx { err += dx; y += sy; } n += 1; }
        self.record_damage(dc.hwnd, (x0, y0, bx1.saturating_sub(x0), by1.saturating_sub(y0)));
        true
    }
}

/// Clipped solid fill on a w*h surface.
pub fn fill(s: &mut [u32], w: i32, h: i32, x: i32, y: i32, rw: i32, rh: i32, c: u32) {
    let (x0, y0) = (x.max(0), y.max(0)); let (x1, y1) = (x.saturating_add(rw).min(w), y.saturating_add(rh).min(h));
    for yy in y0..y1 { for xx in x0..x1 { s[(yy * w + xx) as usize] = c; } }
}

/// Virtual-key code for an HKOS key character (letters as uppercase VK, digits, Enter/Esc/Back/Tab/Space).
pub fn vk_for_char(ch: u8) -> u32 { match ch { b'a'..=b'z' => (ch - 32) as u32, b'A'..=b'Z' | b'0'..=b'9' | b' ' => ch as u32, b'\n' | b'\r' => 0x0D, 8 => 0x08, b'\t' => 0x09, 27 => 0x1B, _ => 0 } }

#[cfg(test)]
mod tests {
    use super::*;
    fn sess() -> (Session, u64) {
        let mut s = Session::new();
        s.register_class(Class { name: "HKWin".into(), wndproc: 0x1000, style: 0, background: 6, extra: 0 }).unwrap(); // COLOR_WINDOW+1
        let h = s.create("hkwin", "Hello", WS_VISIBLE, 0, CW_USEDEFAULT, CW_USEDEFAULT, 200, 100, 0, 0).unwrap(); (s, h)
    }
    #[test] fn nested_hit_uses_client_coordinates() {
        let (mut s,h)=sess();
        let panel=s.create("hkwin","",WS_CHILD|WS_VISIBLE,0,10,20,100,60,h,1).unwrap();
        let list=s.create("hkwin","",WS_CHILD|WS_VISIBLE,0,4,8,90,45,panel,2).unwrap();
        assert_eq!(s.hit_child(h,17,33),Some((list,3,5)));
        assert_eq!(s.hit_child(h,11,21),Some((panel,1,1)));
        assert_eq!(s.hit_child(h,110,30),None);
        s.wins.get_mut(&panel).unwrap().visible=false;
        assert_eq!(s.hit_child(h,17,33),None);
    }
    #[test] fn msg_layout_round_trips() {
        let m = Msg { hwnd: 0x10010, message: WM_KEYDOWN, wparam: 0x41, lparam: 7, time: 99, x: -3, y: 5 };
        let b = encode_msg(&m); assert_eq!(b.len(), 48); assert_eq!(u32::from_le_bytes(b[8..12].try_into().unwrap()), WM_KEYDOWN); assert_eq!(decode_msg(&b), Some(m));
    }
    #[test] fn class_names_case_insensitive_and_unique() {
        let (mut s, _) = sess(); assert_eq!(s.register_class(Class { name: "HKWIN".into(), wndproc: 1, style: 0, background: 0, extra: 0 }), Err(GuiError::ClassExists));
        assert_eq!(s.create("nope", "", 0, 0, 0, 0, 10, 10, 0, 0), Err(GuiError::NoClass));
    }
    #[test] fn create_uses_defaults_and_background() {
        let mut s = Session::new(); s.register_class(Class { name: "a".into(), wndproc: 1, style: 0, background: 0, extra: 0 }).unwrap();
        let h = s.create("a", "t", 0, 0, CW_USEDEFAULT, 0, CW_USEDEFAULT, 0, 0, 0).unwrap();
        let w = &s.wins[&h]; assert_eq!((w.w, w.h, w.visible), (DEFAULT_W, DEFAULT_H, false)); assert_eq!(s.shown().count(), 0);
        let (s2, h2) = sess(); assert_eq!(s2.wins[&h2].surface[0], sys_color(5)); assert_eq!(s2.shown().count(), 1);
        assert_eq!(s.create("a", "t", 0, 0, 0, 0, 5000, 10, 0, 0), Err(GuiError::BadSize));
    }
    #[test] fn queue_order_posted_then_quit_then_paint() {
        let (mut s, h) = sess();
        assert_eq!(s.next((0, 0, 0), true, 0).unwrap().message, WM_PAINT); // newly created windows need painting
        s.begin_paint(h).unwrap(); assert!(s.next((0, 0, 0), true, 0).is_none());
        s.post(Msg { hwnd: h, message: WM_USER, ..Msg::default() }); s.post_quit(3); s.invalidate(h, false);
        assert_eq!(s.next((0, 0, 0), false, 0).unwrap().message, WM_USER); // peek keeps it
        assert_eq!(s.next((0, 0, 0), true, 0).unwrap().message, WM_USER);
        let q = s.next((0, 0, 0), true, 0).unwrap(); assert_eq!((q.message, q.wparam), (WM_QUIT, 3));
        assert_eq!(s.next((0, 0, 0), true, 0).unwrap().message, WM_PAINT);
        assert_eq!(s.next((0, WM_KEYDOWN, WM_KEYUP), true, 0), None); // filter excludes WM_PAINT
    }
    #[test] fn begin_paint_erases_with_class_brush_and_validates() {
        let (mut s, h) = sess(); let (dc, erase) = s.begin_paint(h).unwrap(); assert!(erase);
        let red = s.add_object(Obj::Brush(colorref(0x0000FF))); assert!(s.fill_rect(dc, (10, 10, 20, 15), red));
        assert_eq!(s.get_pixel(dc, 10, 10), Some(0xFF0000)); assert_eq!(s.get_pixel(dc, 20, 10), Some(sys_color(5))); assert_eq!(s.get_pixel(dc, 15, 15), Some(sys_color(5)));
        assert!(!s.wins[&h].invalid);
        assert!(!s.fill_rect(dc, (0, 0, 1, 1), 0x9999)); // unknown brush
        assert!(s.fill_rect(dc, (-50, -50, 5000, 5000), red)); // clipped, no panic
    }
    #[test] fn paint_and_window_dc_lifetimes_are_validated() {
        let (mut s, h) = sess();
        let (paint_dc, _) = s.begin_paint(h).unwrap();
        assert!(s.begin_paint(h).is_none());
        assert!(!s.end_paint(h, paint_dc + 4));
        assert!(s.end_paint(h, paint_dc));
        assert!(!s.dcs.contains_key(&paint_dc));
        assert!(!s.end_paint(h, paint_dc));

        let dc = s.acquire_dc(h).unwrap();
        assert!(!s.release_dc(h + 2, dc));
        assert!(s.release_dc(0, dc));
        assert!(!s.dcs.contains_key(&dc));
        assert!(!s.release_dc(h, dc));
    }
    #[test] fn rectangle_uses_selected_pen_and_brush_and_select_returns_old() {
        let (mut s, h) = sess(); let dc = s.get_dc(h).unwrap();
        let b = s.add_object(Obj::Brush(0x00FF00)); let p = s.add_object(Obj::Pen { color: 0x0000FF, width: 1, null: false });
        assert_eq!(s.select(dc, b), STOCK_BASE); assert_eq!(s.select(dc, p), STOCK_BASE | 7);
        s.rectangle(dc, (0, 0, 10, 10)); assert_eq!(s.get_pixel(dc, 0, 0), Some(0x0000FF)); assert_eq!(s.get_pixel(dc, 5, 5), Some(0x00FF00)); assert_eq!(s.get_pixel(dc, 9, 9), Some(0x0000FF));
    }
    #[test] fn create_pen_rejects_unrendered_styles_and_widths() {
        assert_eq!(create_pen(0, 0, 0x123456), Some(Obj::Pen { color: 0x123456, width: 1, null: false }));
        assert_eq!(create_pen(5, -1, 0), Some(Obj::Pen { color: 0, width: 1, null: true }));
        assert_eq!(create_pen(1, 1, 0), None);
        assert_eq!(create_pen(0, -1, 0), None);
        assert_eq!(create_pen(0, 65, 0), None);
    }
    #[test] fn lines_and_pixels() {
        let (mut s, h) = sess(); let dc = s.get_dc(h).unwrap();
        s.move_to(dc, 0, 0); s.line_to(dc, 10, 0); assert_eq!(s.get_pixel(dc, 9, 0), Some(0)); assert_ne!(s.get_pixel(dc, 10, 0), Some(0));
        assert!(s.set_pixel(dc, 199, 99, 0x123456)); assert_eq!(s.get_pixel(dc, 199, 99), Some(0x123456));
        assert!(!s.set_pixel(dc, 500, 500, 1)); assert!(!s.set_pixel(0, 0, 0, 1));
    }
    #[test] fn background_mode_rejects_invalid_values_without_mutation() {
        let (mut s, h) = sess(); let dc = s.get_dc(h).unwrap();
        assert_eq!(s.set_background_mode(dc, 1), Some(2));
        assert_eq!(s.set_background_mode(dc, 3), None);
        assert!(!s.dcs[&dc].opaque);
        assert_eq!(s.set_background_mode(dc, 2), Some(1));
        assert_eq!(s.set_background_mode(0, 1), None);
    }
    #[test] fn destroy_includes_children_and_resize_keeps_pixels() {
        let (mut s, h) = sess(); let c = s.create("hkwin", "child", WS_CHILD | WS_VISIBLE, 0, 0, 0, 10, 10, h, 7).unwrap();
        assert_eq!(s.shown().count(), 1); assert_eq!(s.destroy_order(h), vec![h, c]);
        let dc = s.get_dc(h).unwrap(); s.set_pixel(dc, 1, 1, 0xABCDEF); assert!(s.resize(h, 300, 50)); assert!(!s.resize(h, 300, 50));
        assert_eq!(s.get_pixel(dc, 1, 1), Some(0xABCDEF)); assert!(s.wins[&h].invalid);
        s.remove(&[h, c]); assert!(s.wins.is_empty()); assert!(s.dcs.is_empty());
    }
    #[test] fn colors_and_keys() { assert_eq!(colorref(0x00332211), 0x112233); assert_eq!(vk_for_char(b'a'), 0x41); assert_eq!(vk_for_char(b'\n'), 0x0D); assert_eq!(make_lparam(-1, 2), 0x2FFFF); }
    #[test] fn queue_is_bounded() { let mut s = Session::new(); for _ in 0..MAX_QUEUE { assert!(s.post(Msg::default())); } assert!(!s.post(Msg::default())); }
    #[test] fn msg_decode_and_window_bounds() {
        assert_eq!(decode_msg(&[0u8; 47]), None);
        let (mut s, h1) = sess();
        assert!(s.destroy_order(0x99999).is_empty());
        let h2 = s.create("hkwin", "Second", WS_VISIBLE, 0, 0, 0, 50, 50, 0, 0).unwrap();
        s.post(Msg { hwnd: h1, message: WM_USER + 1, ..Msg::default() });
        s.post(Msg { hwnd: h2, message: WM_USER + 2, ..Msg::default() });
        // Filter for h2 skips h1's message
        let m = s.next((h2, 0, 0), true, 10).unwrap();
        assert_eq!((m.hwnd, m.message), (h2, WM_USER + 2));
        // h1's message is still queued
        let m1 = s.next((h1, WM_USER, WM_USER + 5), true, 10).unwrap();
        assert_eq!((m1.hwnd, m1.message), (h1, WM_USER + 1));
    }
}

/// Decimal-string arithmetic keeps Windows file sizes exact without kernel floating point.
pub fn number_text(raw:&str, digits:usize, leading:bool, grouping:u32, decimal:&str, sep:&str, order:u32)->Option<String>{
    if digits>9 || order>4 || (grouping>9 && grouping!=32) || raw.len()>4096 || decimal.len()>16 || sep.len()>16{return None}
    let unsigned=raw.strip_prefix('-').unwrap_or(raw);
    let (whole,frac)=unsigned.split_once('.').unwrap_or((unsigned,""));
    if whole.len()+frac.len()==0 || !whole.bytes().chain(frac.bytes()).all(|b|b.is_ascii_digit()){return None}
    let mut buffer=vec![b'0'];
    buffer.extend_from_slice(whole.trim_start_matches('0').as_bytes());
    buffer.extend(frac.bytes().chain(core::iter::repeat(b'0')).take(digits));
    if frac.as_bytes().get(digits).is_some_and(|b|*b>=b'5'){
        for b in buffer.iter_mut().rev(){
            if *b!=b'9'{*b+=1;break}
            *b=b'0';
        }
    }
    let negative=raw.starts_with('-') && buffer.iter().any(|b|*b!=b'0');
    let split=buffer.len()-digits;
    let mut result=String::new();
    if negative {result.push_str(match order{0=>"(",1=>"-",2=>"- ",_=>""});}
    let skip=if buffer[0]!=b'0'{0}else if split>1 || (!leading && digits>0){1}else{0};
    for i in skip..split {
        let left=split-i;
        if i>skip && match grouping{0=>false,32=>left>=3 && (left-3)%2==0,n=>left%n as usize==0}{result.push_str(sep);}
        result.push(buffer[i] as char);
    }
    if digits>0 {result.push_str(decimal);result.extend(buffer[split..].iter().map(|b|*b as char));}
    if negative {result.push_str(match order{0=>")",3=>"-",4=>" -",_=>""});}
    Some(result)
}

#[test]
fn decimal_formats(){
    assert_eq!(number_text("999.999",2,true,3,".",",",1).as_deref(),Some("1,000.00"));
    assert_eq!(number_text("-12345678.5",0,true,32,".",",",0).as_deref(),Some("(1,23,45,679)"));
    assert_eq!(number_text("-.01",2,false,0,","," ",4).as_deref(),Some(",01 -"));
    assert_eq!(number_text("1.2.3",2,true,0,".","",1),None);
}

impl Session {
    // Depth-first paint order, clipped at every ancestor. Use a work list so
    // untrusted guest nesting cannot overflow the kernel stack.
    pub fn composite(&self, root:u64)->Vec<u32>{
        let Some(top)=self.wins.get(&root) else{return Vec::new()};
        let mut pixels=top.surface.clone();
        let mut stack=vec![(root,0i32,0i32,0,0,top.w,top.h)];
        let mut visited=0;
        while let Some((id,x,y,left,up,right,bottom))=stack.pop(){
            visited+=1;
            if visited>self.wins.len(){break}
            if id!=root {
                let child=&self.wins[&id];
                let layer = if child.ex_style & WS_EX_LAYERED != 0 {
                    self.layered.get(&id).copied()
                } else {
                    None
                };
                for row in up..bottom {
                    let src=((row-y)*child.w+left-x) as usize;
                    let dest=(row*top.w+left) as usize;
                    let width=(right-left) as usize;
                    if let Some(attrs) = layer {
                        for col in 0..width {
                            let sp = child.surface[src + col];
                            if let Some(blended) = blend_layered_pixel(pixels[dest + col], sp, attrs) {
                                pixels[dest + col] = blended;
                            }
                        }
                    } else {
                        pixels[dest..dest+width].copy_from_slice(&child.surface[src..src+width]);
                    }
                }
            }
            for child in self.wins.values().rev().filter(|w|w.visible && w.parent==id && w.hwnd!=root){
                let cx=x.saturating_add(child.x);
                let cy=y.saturating_add(child.y);
                let l=left.max(cx);
                let t=up.max(cy);
                let r=right.min(cx.saturating_add(child.w));
                let b=bottom.min(cy.saturating_add(child.h));
                if l<r && t<b {stack.push((child.hwnd,cx,cy,l,t,r,b));}
            }
        }
        pixels
    }

    pub fn surface_revision(&self,root:u64)->u64 {
        let mut hash=self.menus.revision;
        for win in self.wins.values().filter(|w|w.hwnd==root || w.parent!=0){
            for value in [win.hwnd,win.parent,win.generation,win.x as u64,win.y as u64,win.visible as u64,win.ex_style as u64] {
                hash=(hash^value).wrapping_mul(1099511628211);
            }
            if let Some(l) = self.layered.get(&win.hwnd) {
                for value in [l.color_key as u64, l.alpha as u64, l.flags as u64] {
                    hash = (hash ^ value).wrapping_mul(1099511628211);
                }
            }
        }
        hash
    }
}

#[test]
fn nested_clip_and_move(){
    let mut s=Session::new();
    s.register_class(Class{name:"panel".into(),wndproc:0,style:0,background:0,extra:0}).unwrap();
    let top=s.create("panel","",WS_VISIBLE,0,0,0,6,6,0,0).unwrap();
    let mid=s.create("panel","",WS_VISIBLE|WS_CHILD,0,2,2,3,3,top,0).unwrap();
    let inner=s.create("panel","",WS_VISIBLE|WS_CHILD,0,-1,1,6,4,mid,0).unwrap();
    s.wins.get_mut(&inner).unwrap().surface.fill(42);
    let pixels=s.composite(top);
    assert_eq!(pixels.iter().filter(|x|**x==42).count(),6);
    assert_eq!(pixels[20],42);
    let before=s.surface_revision(top);
    s.wins.get_mut(&inner).unwrap().x=i32::MAX;
    assert_ne!(before,s.surface_revision(top));
    assert!(!s.composite(top).contains(&42));
}

impl Session {
    pub fn check_button(&mut self, h:u64, value:u64)->bool {
        let Some(win)=self.wins.get_mut(&h) else{return false};
        if !win.class.eq_ignore_ascii_case("button"){return false}
        let max=match win.style&15 {2|3|4|9=>1,5|6=>2,_=>0};
        self.checks.insert(h,value.min(max) as u8);
        win.invalid=true;
        true
    }
    pub fn activate_button(&mut self,h:u64)->bool{
        let Some(win)=self.wins.get(&h) else{return false};
        if win.style&0x08000000!=0 || !win.class.eq_ignore_ascii_case("button"){return false}
        let current=*self.checks.get(&h).unwrap_or(&0) as u64;
        match win.style&15 {
            3=>self.check_button(h,1-current.min(1)),
            6=>self.check_button(h,(current+1)%3),
            9=>{
                let parent=win.parent;
                let siblings:Vec<_>=self.wins.values().filter(|v|v.parent==parent).map(|v|(v.hwnd,v.style)).collect();
                let mut start=0;
                for (idx,&(id,style)) in siblings.iter().enumerate(){
                    if id>h{break}
                    if style&0x20000!=0 {start=idx}
                }
                for (idx,&(id,style)) in siblings.iter().enumerate().skip(start){
                    if idx>start && style&0x20000!=0{break}
                    if matches!(style&15,4|9){self.check_button(id,(id==h) as u64);}
                }
                true
            }
            7=>false,
            _=>true
        }
    }
}
#[test]
fn automatic_button_groups(){
    let mut s=Session::new();
    s.register_class(Class{name:"button".into(),wndproc:0,style:0,background:0,extra:0}).unwrap();
    let mut add=|style|s.create("button","",style,0,0,0,20,20,0,0).unwrap();
    let a=add(0x20009);let b=add(9);let c=add(0x20009);let d=add(6);let off=add(0x08000003);
    for id in [a,c,b,d,d]{assert!(s.activate_button(id));}
    assert_eq!((s.checks[&a],s.checks[&b],s.checks[&c],s.checks[&d]),(0,1,1,2));
    assert!(!s.activate_button(off));
    assert!(s.activate_button(d));assert_eq!(s.checks[&d],0);
}

/// Remove accelerator markers for display only. Preserve escaped ampersands.
pub fn caption(raw:&str)->String{
    let mut out=String::with_capacity(raw.len());
    let mut chars=raw.chars().peekable();
    while let Some(c)=chars.next(){
        if c!='&'{out.push(c)}
        else if chars.peek()==Some(&'&'){chars.next();out.push('&')}
    }
    out
}
#[test]
fn accelerator_caption(){
    assert_eq!(caption("E&xit && &Help"),"Exit & Help");
    assert_eq!(caption("&&&Run"),"&Run");
    assert_eq!(caption("A&&B"),"A&B");
}

impl ReportList {
    pub fn page(&self,height:i32)->usize{
        ((height-if self.columns.is_empty(){0}else{22})/20).max(1) as usize
    }
    pub fn reveal(&mut self,row:usize,height:i32){
        let page=self.page(height);
        self.first=self.first.min(row).max((row+1).saturating_sub(page)).min(self.rows.len().saturating_sub(page));
    }
    pub fn state(&mut self,index:usize,value:u32,mask:u32,single:bool)->bool{
        if index>=self.rows.len() && index!=u32::MAX as usize{return false}
        let unique=1 | if single{2}else{0};
        if index==u32::MAX as usize && mask&value&unique!=0{return false}
        for (i,(_,_,flags)) in self.rows.iter_mut().enumerate(){
            if i==index || index==u32::MAX as usize {*flags=(*flags & !mask)|(value&mask)}
            else {*flags &= !(mask&value&unique)}
        }
        true
    }
    pub fn input(&mut self,msg:u32,key:u64,lp:u64,height:i32,single:bool)->bool{
        if self.rows.is_empty(){return false}
        let last=self.rows.len()-1;
        let focus=self.rows.iter().position(|v|v.2&1!=0);
        let row=if msg==WM_LBUTTONDOWN {
            let y=(lp>>16) as i16 as i32-if self.columns.is_empty(){0}else{22};
            if y<0{return false}
            let i=self.first+(y/20)as usize;
            if i>last{return self.state(u32::MAX as usize,0,3,single)}
            i
        }else if msg==WM_KEYDOWN {
            match key{
                0x24=>0,0x23=>last,
                0x26=>focus.unwrap_or(0).saturating_sub(1),
                0x28=>focus.map_or(0,|v|(v+1).min(last)),
                0x21=>focus.unwrap_or(0).saturating_sub(self.page(height)),
                0x22=>(focus.unwrap_or(0)+self.page(height)).min(last),
                0x20=>focus.unwrap_or(0),
                _=>return false,
            }
        }else{return false};
        let toggle=!single && ((msg==WM_LBUTTONDOWN && key&8!=0) || (msg==WM_KEYDOWN && key==32));
        if !toggle{self.state(u32::MAX as usize,0,2,single);}
        let value=if toggle && self.rows[row].2&2!=0{1}else{3};
        self.reveal(row,height);
        self.state(row,value,3,single)
    }
}
#[test]
fn report_selection_and_scroll(){
    let mut list=ReportList::default();
    list.columns.push(("Name".into(),100));
    list.rows.resize(12,Default::default());
    assert!(!list.input(WM_LBUTTONDOWN,1,10<<16,82,false));
    assert!(list.input(WM_LBUTTONDOWN,1,43<<16,82,false));
    assert_eq!(list.rows[1].2,3);
    list.input(WM_LBUTTONDOWN,9,65<<16,82,false);
    assert_eq!((list.rows[1].2,list.rows[2].2),(2,3));
    list.input(WM_KEYDOWN,0x23,0,82,false);
    assert_eq!((list.first,list.rows[11].2),(9,3));
    assert_eq!(list.rows.iter().filter(|v|v.2&2!=0).count(),1);
    assert!(!list.state(12,2,2,true));
    list.state(0,2,2,true);
    assert_eq!(list.rows[11].2,1);
}

/// Borderless output uses the same sampling rule for presentation and hit testing.
pub fn output_point(pos:(i32,i32), screen:(i32,i32), client:(i32,i32))->Option<(i32,i32)> {
    let (x,y)=pos;
    let (w,h)=screen;
    let (cw,ch)=client;
    if x<0 || y<0 || x>=w || y>=h || cw<=0 || ch<=0 {return None}
    Some(((x as i64*cw as i64/w as i64) as i32,(y as i64*ch as i64/h as i64) as i32))
}

pub fn output_blit(dst:&mut [u32], screen:(usize,usize), src:&[u32], client:(usize,usize))->bool {
    let (w,h)=screen;
    let (cw,ch)=client;
    if w==0 || h==0 || cw==0 || ch==0 || w.checked_mul(h)!=Some(dst.len())
        || cw.checked_mul(ch)!=Some(src.len()) {return false}
    if screen==client {dst.copy_from_slice(src);return true}
    for (y,row) in dst.chunks_exact_mut(w).enumerate() {
        let start=(y*ch/h)*cw;
        let line=&src[start..start+cw];
        for (x,pixel) in row.iter_mut().enumerate(){*pixel=line[x*cw/w]}
    }
    true
}

#[test]
fn scaled_output_matches_pointer() {
    let src=[1,2,3,4,5,6];
    let mut dst=[0;35];
    assert!(output_blit(&mut dst,(7,5),&src,(3,2)));
    for y in 0..5 {for x in 0..7 {
        let (u,v)=output_point((x,y),(7,5),(3,2)).unwrap();
        assert_eq!(dst[(y*7+x) as usize],src[(v*3+u) as usize]);
    }}
    assert_eq!((dst[0],dst[34]),(1,6));
    assert!(!output_blit(&mut dst,(7,0),&src,(3,2)));
    assert_eq!(output_point((7,0),(7,5),(3,2)),None);
}

fn blend_rgb(dst: u32, src: u32, alpha: u32) -> u32 {
    let a = alpha.min(255);
    let inv = 255 - a;
    let r = (((dst >> 16) & 0xFF) * inv + ((src >> 16) & 0xFF) * a) / 255;
    let g = (((dst >> 8) & 0xFF) * inv + ((src >> 8) & 0xFF) * a) / 255;
    let b = ((dst & 0xFF) * inv + (src & 0xFF) * a) / 255;
    (r << 16) | (g << 8) | b
}

/// Apply Win32 `WS_EX_LAYERED` (`LWA_ALPHA` / `LWA_COLORKEY`) to a single pixel.
/// Returns `None` when the source pixel is fully transparent (color-keyed or alpha 0).
pub fn blend_layered_pixel(dst: u32, src: u32, attrs: LayeredAttrs) -> Option<u32> {
    if attrs.flags & LWA_COLORKEY != 0 && (src & 0x00FF_FFFF) == (attrs.color_key & 0x00FF_FFFF) {
        return None;
    }
    let alpha = if attrs.flags & LWA_ALPHA != 0 { attrs.alpha as u32 } else { 255 };
    if alpha == 0 {
        return None;
    }
    Some(if alpha >= 255 { src & 0x00FF_FFFF } else { blend_rgb(dst, src, alpha) })
}

/// Integer DPI scaling helper relative to 96 DPI (zero floats).
pub fn scale_for_dpi(value: i32, dpi: u32) -> i32 {
    let d = dpi.clamp(DEFAULT_DPI, 384) as i64;
    let v = value as i64;
    let scaled = if v >= 0 { (v.saturating_mul(d) + 48) / 96 } else { (v.saturating_mul(d) - 48) / 96 };
    scaled.clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

/// Client-vs-nonclient frame metrics for a Win32 window style at `dpi`.
pub fn nonclient_metrics(style: u32, ex_style: u32, has_menu: bool, dpi: u32) -> NonClientMetrics {
    if style & WS_CHILD != 0 {
        let b = if style & WS_BORDER != 0 { scale_for_dpi(1, dpi).max(1) } else { 0 };
        return NonClientMetrics { caption_h: 0, border_x: b, border_y: b, menu_h: 0 };
    }
    let caption_base = if style & WS_CAPTION == WS_CAPTION {
        if ex_style & WS_EX_TOOLWINDOW != 0 { 24 } else { 34 }
    } else {
        0
    };
    let border_base = if style & WS_THICKFRAME != 0 {
        4
    } else if style & WS_BORDER != 0 || caption_base > 0 {
        1
    } else {
        0
    };
    let menu_base = if has_menu && style & WS_POPUP == 0 { 24 } else { 0 };
    NonClientMetrics {
        caption_h: scale_for_dpi(caption_base, dpi),
        border_x: scale_for_dpi(border_base, dpi),
        border_y: scale_for_dpi(border_base, dpi),
        menu_h: scale_for_dpi(menu_base, dpi),
    }
}

/// Expand a client `RECT` `(left, top, right, bottom)` to outer window bounds.
pub fn adjust_window_rect(
    client: (i32, i32, i32, i32),
    style: u32,
    ex_style: u32,
    has_menu: bool,
    dpi: u32,
) -> (i32, i32, i32, i32) {
    let m = nonclient_metrics(style, ex_style, has_menu, dpi);
    (
        client.0.saturating_sub(m.border_x),
        client.1.saturating_sub(m.border_y.saturating_add(m.caption_h).saturating_add(m.menu_h)),
        client.2.saturating_add(m.border_x),
        client.3.saturating_add(m.border_y),
    )
}

/// Shrink an outer window `RECT` `(left, top, right, bottom)` to client bounds (never inverted).
pub fn client_rect_from_window(
    window: (i32, i32, i32, i32),
    style: u32,
    ex_style: u32,
    has_menu: bool,
    dpi: u32,
) -> (i32, i32, i32, i32) {
    let m = nonclient_metrics(style, ex_style, has_menu, dpi);
    let left = window.0.saturating_add(m.border_x);
    let top = window.1.saturating_add(m.border_y).saturating_add(m.caption_h).saturating_add(m.menu_h);
    let right = window.2.saturating_sub(m.border_x).max(left);
    let bottom = window.3.saturating_sub(m.border_y).max(top);
    (left, top, right, bottom)
}

impl Session {
    pub fn set_layered_attributes(&mut self, hwnd: u64, color_key: u32, alpha: u8, flags: u32) -> bool {
        let Some((ww, hh)) = self.wins.get_mut(&hwnd).map(|w| {
            w.ex_style |= WS_EX_LAYERED;
            w.generation += 1;
            (w.w, w.h)
        }) else {
            return false;
        };
        self.layered.insert(hwnd, LayeredAttrs { color_key, alpha, flags });
        self.record_damage(hwnd, (0, 0, ww, hh));
        true
    }

    pub fn layered_attributes(&self, hwnd: u64) -> Option<LayeredAttrs> {
        self.layered.get(&hwnd).copied()
    }

    /// ShowWindow state transition: updates visibility, posts `WM_SHOWWINDOW` on transitions,
    /// and schedules full-client repaint/damage when shown or restored.
    pub fn show_window(&mut self, hwnd: u64, cmd: u32, now: u32) -> Option<bool> {
        let new_vis = cmd != SW_HIDE;
        let (was, ww, hh) = {
            let win = self.wins.get_mut(&hwnd)?;
            let was = win.visible;
            win.visible = new_vis;
            if new_vis {
                win.invalid = true;
                win.erase = true;
            }
            win.generation += 1;
            (was, win.w, win.h)
        };
        if new_vis {
            self.record_damage(hwnd, (0, 0, ww, hh));
        }
        if was != new_vis {
            self.post(Msg { hwnd, message: WM_SHOWWINDOW, wparam: new_vis as u64, lparam: 0, time: now, ..Msg::default() });
        }
        Some(was)
    }

    /// Live per-window resource counts for leak/reclamation verification:
    /// `(wins, dcs, damage, layered, window_dpi, owners_and_modals)`.
    pub fn live_resource_counts(&self) -> (usize, usize, usize, usize, usize, usize) {
        (
            self.wins.len(),
            self.dcs.len(),
            self.damage.len(),
            self.layered.len(),
            self.window_dpi.len(),
            self.owners.len() + self.modal_owners.len(),
        )
    }

    pub fn set_dpi_awareness(&mut self, mode: DpiAwareness) {
        self.dpi_awareness = mode;
    }

    pub fn set_system_dpi(&mut self, dpi: u32) {
        self.system_dpi = dpi.clamp(DEFAULT_DPI, 384);
    }

    pub fn dpi_for_window(&self, hwnd: u64) -> u32 {
        match self.dpi_awareness {
            DpiAwareness::Unaware => DEFAULT_DPI,
            DpiAwareness::System => self.system_dpi,
            DpiAwareness::PerMonitorV2 => self.window_dpi.get(&hwnd).copied().unwrap_or(self.system_dpi),
        }
    }

    /// Notify a window of a monitor DPI change. Posts `WM_DPICHANGED` only for `PerMonitorV2` apps.
    /// Broadcast theme/system-color change messages to `hwnd` without mutating client pixels (`HKUX-06-10`).
    pub fn notify_theme_change(&mut self, hwnd: u64, dark: bool, high_contrast: bool, accent: u32, now: u32) -> bool {
        if !self.wins.contains_key(&hwnd) {
            return false;
        }
        let flags = ((high_contrast as u64) << 1) | (dark as u64);
        self.post(Msg { hwnd, message: WM_SYSCOLORCHANGE, wparam: flags, lparam: accent as u64, time: now, ..Msg::default() });
        self.post(Msg { hwnd, message: WM_THEMECHANGED, wparam: flags, lparam: accent as u64, time: now, ..Msg::default() });
        self.post(Msg { hwnd, message: WM_SETTINGCHANGE, wparam: SPI_GETHIGHCONTRAST as u64, lparam: 0, time: now, ..Msg::default() });
        true
    }

    pub fn notify_dpi_changed(
        &mut self,
        hwnd: u64,
        new_dpi: u32,
        suggested_rect_ptr: u64,
        now: u32,
    ) -> Option<DpiChangedInfo> {
        let new_dpi = new_dpi.clamp(DEFAULT_DPI, 384);
        let (x, y, w, h) = self.wins.get(&hwnd).map(|wn| (wn.x, wn.y, wn.w, wn.h))?;
        let old_dpi = self.window_dpi.get(&hwnd).copied().unwrap_or(self.system_dpi).max(DEFAULT_DPI);
        self.window_dpi.insert(hwnd, new_dpi);
        if self.dpi_awareness != DpiAwareness::PerMonitorV2 || old_dpi == new_dpi {
            return None;
        }
        let nw = (((w as i64).saturating_mul(new_dpi as i64) + (old_dpi as i64 / 2)) / old_dpi as i64).clamp(1, MAX_DIM as i64) as i32;
        let nh = (((h as i64).saturating_mul(new_dpi as i64) + (old_dpi as i64 / 2)) / old_dpi as i64).clamp(1, MAX_DIM as i64) as i32;
        let suggested_rect = (x, y, x.saturating_add(nw), y.saturating_add(nh));
        let wp = ((new_dpi as u64) << 16) | (new_dpi as u64);
        let msg = Msg { hwnd, message: WM_DPICHANGED, wparam: wp, lparam: suggested_rect_ptr, time: now, ..Msg::default() };
        self.post(msg);
        Some(DpiChangedInfo { msg, suggested_rect, old_dpi, new_dpi })
    }

    pub fn set_owner(&mut self, hwnd: u64, owner: u64) -> bool {
        if !self.wins.contains_key(&hwnd) { return false; }
        if owner == 0 {
            self.owners.remove(&hwnd);
            return true;
        }
        if owner == hwnd || !self.wins.contains_key(&owner) { return false; }
        if self.owner_chain(owner).contains(&hwnd) { return false; }
        self.owners.insert(hwnd, owner);
        true
    }

    pub fn owner_of(&self, hwnd: u64) -> Option<u64> {
        self.owners.get(&hwnd).copied()
    }

    pub fn owner_chain(&self, hwnd: u64) -> Vec<u64> {
        let mut chain = Vec::new();
        let mut cur = hwnd;
        for _ in 0..=self.owners.len() {
            let Some(&next) = self.owners.get(&cur) else { break };
            if next == 0 || next == hwnd || chain.contains(&next) { break; }
            chain.push(next);
            cur = next;
        }
        chain
    }

    pub fn enter_modal(&mut self, modal_hwnd: u64, owner_hwnd: u64) -> bool {
        if !self.set_owner(modal_hwnd, owner_hwnd) || owner_hwnd == 0 { return false; }
        self.modal_owners.insert(modal_hwnd, owner_hwnd);
        if let Some(ow) = self.wins.get_mut(&owner_hwnd) {
            ow.style |= WS_DISABLED;
            ow.invalid = true;
        }
        self.focus = modal_hwnd;
        true
    }

    pub fn leave_modal(&mut self, modal_hwnd: u64) -> Option<u64> {
        let owner = self.modal_owners.remove(&modal_hwnd)?;
        if !self.modal_owners.values().any(|&o| o == owner) {
            if let Some(ow) = self.wins.get_mut(&owner) {
                ow.style &= !WS_DISABLED;
                ow.invalid = true;
            }
        }
        Some(owner)
    }

    pub fn is_blocked_by_modal(&self, hwnd: u64) -> bool {
        self.modal_owners.values().any(|&o| o == hwnd)
    }

    /// Walk active modal links from `owner_hwnd` to the topmost active modal dialog.
    pub fn active_modal_for(&self, owner_hwnd: u64) -> Option<u64> {
        let mut cur = owner_hwnd;
        let mut top = None;
        for _ in 0..=self.modal_owners.len() {
            let next = self.modal_owners.iter().find_map(|(&m, &o)| (o == cur).then_some(m));
            match next {
                Some(m) if Some(m) != top => { top = Some(m); cur = m; }
                _ => break,
            }
        }
        top
    }

    pub fn set_capture(&mut self, hwnd: u64) -> u64 {
        let prev = self.capture;
        if hwnd == 0 || self.wins.contains_key(&hwnd) {
            self.capture = hwnd;
        }
        prev
    }

    pub fn get_capture(&self) -> u64 { self.capture }

    pub fn release_capture(&mut self) -> bool {
        let had = self.capture != 0;
        self.capture = 0;
        had
    }

    pub fn set_focus(&mut self, hwnd: u64, now: u32) -> u64 {
        let old = self.focus;
        if hwnd != 0 && !self.wins.contains_key(&hwnd) { return old; }
        if old == hwnd { return old; }
        if old != 0 && self.wins.contains_key(&old) {
            self.on_focus_loss(old, now);
        }
        self.focus = hwnd;
        if hwnd != 0 {
            self.post(Msg { hwnd, message: WM_SETFOCUS, wparam: old, time: now, ..Msg::default() });
        }
        old
    }

    /// Release held keys, dead-key state, and capture when `lost_hwnd` loses focus.
    pub fn on_focus_loss(&mut self, lost_hwnd: u64, now: u32) -> usize {
        let keyups = self.key_state.synth_focus_loss_keyups(lost_hwnd, now);
        let n = keyups.len();
        for m in keyups { self.post(m); }
        if self.capture == lost_hwnd {
            self.capture = 0;
            self.post(Msg { hwnd: lost_hwnd, message: WM_CAPTURECHANGED, time: now, ..Msg::default() });
        }
        if self.wins.contains_key(&lost_hwnd) {
            self.post(Msg { hwnd: lost_hwnd, message: WM_KILLFOCUS, time: now, ..Msg::default() });
        }
        n
    }

    /// DestroyWindow cleanup: clears DCs/timers/damage/layered/modal/capture/focus without leaks.
    pub fn remove_with_cleanup(&mut self, hwnds: &[u64], now: u32) -> DestroyCleanup {
        let mut out = DestroyCleanup::default();
        let mut preferred_owner = 0u64;
        for &h in hwnds {
            if self.capture == h {
                self.capture = 0;
                out.lost_capture = true;
            }
            if self.focus == h {
                self.focus = 0;
                out.lost_focus = true;
                if preferred_owner == 0 {
                    preferred_owner = self.owners.get(&h).copied().or_else(|| self.wins.get(&h).map(|w| w.parent)).unwrap_or(0);
                }
            }
            if let Some(owner) = self.leave_modal(h) {
                if !hwnds.contains(&owner) && !out.released_owners.contains(&owner) {
                    out.released_owners.push(owner);
                }
                if preferred_owner == 0 { preferred_owner = owner; }
            }
            let _ = self.key_state.synth_focus_loss_keyups(h, now);
            self.menus.remove_window(h);
            self.choices.remove(&h);
            self.subclasses.remove(&h);
            self.reports.remove(&h);
            self.trees.remove(&h);
            self.toolbar_images.retain(|(owner,_),_|*owner!=h); self.toolbars.remove(&h); self.bands.remove(&h);
            for v in self.bands.values_mut(){v.retain(|(id,_)|*id!=h);}
            self.checks.remove(&h);
            self.damage.remove(&h);
            self.layered.remove(&h);
            self.window_dpi.remove(&h);
            self.owners.remove(&h);
            self.owners.retain(|_, o| *o != h);
            self.modal_owners.retain(|m, o| *m != h && *o != h);
            self.wins.remove(&h);
            self.dcs.retain(|_, d| d.hwnd != h);
            self.paint_dcs.remove(&h);
            self.window_dc_refs.remove(&h);
            self.timers.retain(|k, _| k.0 != h);
            self.queue.retain(|m| m.hwnd != h);
        }
        if out.lost_focus {
            let fallback = if preferred_owner != 0 && self.wins.contains_key(&preferred_owner) {
                preferred_owner
            } else {
                self.shown().next().map_or(0, |w| w.hwnd)
            };
            self.focus = fallback;
            out.restored_focus = fallback;
            if fallback != 0 {
                self.post(Msg { hwnd: fallback, message: WM_SETFOCUS, time: now, ..Msg::default() });
            }
        }
        out
    }
}

impl KeyTranslator {
    pub fn new() -> Self { Self::default() }

    pub fn pending_dead_key(&self) -> Option<char> { self.pending_dead }

    pub fn held_count(&self, hwnd: u64) -> usize {
        self.pressed.iter().filter(|&&(h, _)| h == hwnd).count()
    }

    pub fn record_key_down(&mut self, hwnd: u64, vk: u32) {
        if vk == 0 || self.pressed.contains(&(hwnd, vk)) { return; }
        if self.pressed.len() >= MAX_HELD_KEYS {
            self.pressed.remove(0);
        }
        self.pressed.push((hwnd, vk));
    }

    pub fn record_key_up(&mut self, hwnd: u64, vk: u32) {
        self.pressed.retain(|&entry| entry != (hwnd, vk));
    }

    /// Synthesize `WM_KEYUP` events for every key held by `lost_hwnd` on focus loss.
    pub fn synth_focus_loss_keyups(&mut self, lost_hwnd: u64, time: u32) -> Vec<Msg> {
        self.pending_dead = None;
        let mut msgs = Vec::new();
        let mut remaining = Vec::with_capacity(self.pressed.len());
        for &(h, vk) in &self.pressed {
            if h == lost_hwnd {
                msgs.push(Msg {
                    hwnd: lost_hwnd,
                    message: WM_KEYUP,
                    wparam: vk as u64,
                    lparam: 0xC000_0001,
                    time,
                    ..Msg::default()
                });
            } else {
                remaining.push((h, vk));
            }
        }
        self.pressed = remaining;
        msgs
    }

    /// Translate AltGr (`MOD_ALTGR` or `MOD_CTRL | MOD_ALT`) European/Romanian/Spanish characters.
    pub fn translate_altgr(vk: u32, mods: u16, base_char: u32) -> u32 {
        let is_altgr = (mods & MOD_ALTGR) != 0 || (mods & (MOD_CTRL | MOD_ALT)) == (MOD_CTRL | MOD_ALT);
        if !is_altgr {
            return base_char;
        }
        let shifted = (mods & MOD_SHIFT) != 0;
        let mapped: Option<char> = match vk {
            0x41 => Some(if shifted { 'Ă' } else { 'ă' }), // A
            0x45 => Some('€'),                             // E
            0x49 => Some(if shifted { 'Î' } else { 'î' }), // I
            0x4E => Some(if shifted { 'Ñ' } else { 'ñ' }), // N
            0x51 => Some('@'),                             // Q
            0x53 => Some(if shifted { 'Ș' } else { 'ș' }), // S
            0x54 => Some(if shifted { 'Ț' } else { 'ț' }), // T
            0x32 => Some('²'),                             // 2
            0x33 => Some('³'),                             // 3
            _ => None,
        };
        mapped.map_or(base_char, |c| c as u32)
    }

    fn is_dead_key(ch: char) -> bool {
        matches!(ch, '^' | '´' | '`' | '~' | '¨')
    }

    fn compose_dead(dead: char, base: char) -> Option<char> {
        match (dead, base) {
            ('^', 'a') => Some('â'), ('^', 'A') => Some('Â'),
            ('^', 'e') => Some('ê'), ('^', 'E') => Some('Ê'),
            ('^', 'i') => Some('î'), ('^', 'I') => Some('Î'),
            ('^', 'o') => Some('ô'), ('^', 'O') => Some('Ô'),
            ('^', 'u') => Some('û'), ('^', 'U') => Some('Û'),
            ('´', 'a') => Some('á'), ('´', 'A') => Some('Á'),
            ('´', 'e') => Some('é'), ('´', 'E') => Some('É'),
            ('´', 'i') => Some('í'), ('´', 'I') => Some('Í'),
            ('´', 'o') => Some('ó'), ('´', 'O') => Some('Ó'),
            ('´', 'u') => Some('ú'), ('´', 'U') => Some('Ú'),
            ('`', 'a') => Some('à'), ('`', 'A') => Some('À'),
            ('`', 'e') => Some('è'), ('`', 'E') => Some('È'),
            ('~', 'n') => Some('ñ'), ('~', 'N') => Some('Ñ'),
            ('~', 'a') => Some('ã'), ('~', 'A') => Some('Ã'),
            ('¨', 'a') => Some('ä'), ('¨', 'A') => Some('Ä'),
            ('¨', 'o') => Some('ö'), ('¨', 'O') => Some('Ö'),
            ('¨', 'u') => Some('ü'), ('¨', 'U') => Some('Ü'),
            (d, ' ') => Some(d),
            _ => None,
        }
    }

    /// Feed a character through the dead-key state machine.
    pub fn feed_dead_key(&mut self, ch: char) -> DeadKeyOutcome {
        if let Some(dead) = self.pending_dead.take() {
            if let Some(composed) = Self::compose_dead(dead, ch) {
                DeadKeyOutcome::Composed(composed)
            } else {
                DeadKeyOutcome::Pair(dead, ch)
            }
        } else if Self::is_dead_key(ch) {
            self.pending_dead = Some(ch);
            DeadKeyOutcome::Pending(ch)
        } else {
            DeadKeyOutcome::PassThrough(ch)
        }
    }
}

#[cfg(test)]
mod hkux_win32_tests {
    use super::*;

    fn mk_session() -> (Session, u64) {
        let mut s = Session::new();
        s.register_class(Class { name: "App".into(), wndproc: 0x2000, style: 0, background: 6, extra: 0 }).unwrap();
        let h = s.create("App", "Main", WS_VISIBLE | WS_CAPTION | WS_THICKFRAME, 0, 10, 20, 400, 300, 0, 0).unwrap();
        (s, h)
    }

    #[test]
    fn dirty_rect_invalidation_and_take_damage() {
        let (mut s, h) = mk_session();
        assert_eq!(s.take_damage(h), vec![(0, 0, 400, 300)]);
        assert!(s.take_damage(h).is_empty());

        assert!(s.invalidate_rect(h, Some((10, 20, 50, 70)), false));
        assert!(s.invalidate_rect(h, Some((40, 60, 90, 110)), false));
        // Overlapping rects coalesce into one bounding rect (10,20,80,90).
        assert_eq!(s.take_damage(h), vec![(10, 20, 80, 90)]);
        assert!(s.peek_damage(h).is_empty());
    }

    #[test]
    fn layered_alpha_and_nonclient_metrics() {
        let (mut s, top) = mk_session();
        let child = s.create("App", "Overlay", WS_VISIBLE | WS_CHILD, WS_EX_LAYERED, 0, 0, 4, 4, top, 1).unwrap();
        s.wins.get_mut(&top).unwrap().surface.fill(0x000000);
        s.wins.get_mut(&child).unwrap().surface.fill(0xFE0000);
        s.wins.get_mut(&child).unwrap().surface[0] = 0xFF00FF;
        assert!(s.set_layered_attributes(child, 0xFF00FF, 128, LWA_ALPHA | LWA_COLORKEY));
        let px = s.composite(top);
        assert_eq!(px[0], 0x000000); // color-keyed pixel skipped
        assert!(((px[1] >> 16) & 0xFF) >= 120 && ((px[1] >> 16) & 0xFF) <= 135);

        let m96 = nonclient_metrics(WS_CAPTION | WS_THICKFRAME, 0, true, 96);
        assert_eq!((m96.caption_h, m96.border_x, m96.menu_h), (34, 4, 24));
        let m192 = nonclient_metrics(WS_CAPTION | WS_THICKFRAME, 0, true, 192);
        assert_eq!((m192.caption_h, m192.border_x, m192.menu_h), (68, 8, 48));
        let outer = adjust_window_rect((100, 100, 500, 400), WS_CAPTION | WS_THICKFRAME, 0, true, 96);
        assert_eq!(client_rect_from_window(outer, WS_CAPTION | WS_THICKFRAME, 0, true, 96), (100, 100, 500, 400));
    }

    #[test]
    fn dpi_awareness_and_wm_dpichanged_delivery() {
        let (mut s, h) = mk_session();
        assert_eq!(s.dpi_for_window(h), 96);
        assert!(s.notify_dpi_changed(h, 192, 0x5000, 10).is_none());
        assert_eq!(s.dpi_for_window(h), 96); // Unaware virtualizes to 96

        s.set_dpi_awareness(DpiAwareness::PerMonitorV2);
        assert_eq!(s.dpi_for_window(h), 192);
        let info = s.notify_dpi_changed(h, 96, 0x6000, 20).unwrap();
        assert_eq!(info.msg.message, WM_DPICHANGED);
        assert_eq!(info.msg.wparam, (96u64 << 16) | 96);
        assert_eq!(info.suggested_rect, (10, 20, 210, 170));
    }

    #[test]
    fn modal_owner_chain_and_destroy_focus_capture_cleanup() {
        let (mut s, owner) = mk_session();
        let dlg1 = s.create("App", "Dlg1", WS_VISIBLE, 0, 0, 0, 200, 100, 0, 0).unwrap();
        let dlg2 = s.create("App", "Dlg2", WS_VISIBLE, 0, 0, 0, 150, 80, 0, 0).unwrap();
        assert!(s.enter_modal(dlg1, owner));
        assert!(s.enter_modal(dlg2, dlg1));
        assert!(!s.set_owner(owner, dlg2)); // cycle rejected
        assert_eq!(s.owner_chain(dlg2), vec![dlg1, owner]);
        assert!(s.is_blocked_by_modal(owner));
        assert_eq!(s.active_modal_for(owner), Some(dlg2));

        s.set_capture(dlg2);
        assert_eq!(s.get_capture(), dlg2);
        let cleanup = s.remove_with_cleanup(&[dlg2], 42);
        assert!(cleanup.lost_focus && cleanup.lost_capture);
        assert_eq!(cleanup.restored_focus, dlg1);
        assert_eq!(cleanup.released_owners, vec![dlg1]);
        assert_eq!(s.get_capture(), 0);
        assert_eq!(s.focus, dlg1);
        assert_eq!(s.wins[&dlg1].style & WS_DISABLED, 0);
    }

    #[test]
    fn altgr_dead_keys_and_focus_loss_keyups() {
        assert_eq!(KeyTranslator::translate_altgr(0x45, MOD_ALTGR, b'e' as u32), '€' as u32);
        assert_eq!(KeyTranslator::translate_altgr(0x53, MOD_CTRL | MOD_ALT, b's' as u32), 'ș' as u32);
        assert_eq!(KeyTranslator::translate_altgr(0x54, MOD_ALTGR | MOD_SHIFT, b'T' as u32), 'Ț' as u32);

        let (mut s, h) = mk_session();
        assert_eq!(s.key_state.feed_dead_key('^'), DeadKeyOutcome::Pending('^'));
        assert_eq!(s.key_state.feed_dead_key('a'), DeadKeyOutcome::Composed('â'));
        assert_eq!(s.key_state.feed_dead_key('~'), DeadKeyOutcome::Pending('~'));
        assert_eq!(s.key_state.feed_dead_key('n'), DeadKeyOutcome::Composed('ñ'));
        assert_eq!(s.key_state.feed_dead_key('^'), DeadKeyOutcome::Pending('^'));
        assert_eq!(s.key_state.feed_dead_key('z'), DeadKeyOutcome::Pair('^', 'z'));

        s.key_state.record_key_down(h, 0x41);
        s.key_state.record_key_down(h, 0x10);
        s.set_capture(h);
        assert_eq!(s.on_focus_loss(h, 99), 2);
        assert_eq!(s.key_state.held_count(h), 0);
        assert_eq!(s.get_capture(), 0);
        assert_eq!(s.queue.iter().filter(|m| m.message == WM_KEYUP).count(), 2);
    }

    #[test]
    fn show_window_wm_showwindow_and_restore_repaint() {
        let (mut s, h) = mk_session();
        let _ = s.begin_paint(h);
        let _ = s.take_damage(h);
        assert!(!s.wins[&h].invalid);

        // Hide -> posts WM_SHOWWINDOW(0) and marks invisible.
        assert_eq!(s.show_window(h, SW_HIDE, 10), Some(true));
        assert!(!s.wins[&h].visible);
        let m = s.next((h, WM_SHOWWINDOW, WM_SHOWWINDOW), true, 10).unwrap();
        assert_eq!(m.wparam, 0);

        // Restore -> posts WM_SHOWWINDOW(1), invalidates, and records full damage for repaint.
        assert_eq!(s.show_window(h, SW_RESTORE, 20), Some(false));
        assert!(s.wins[&h].visible && s.wins[&h].invalid);
        let m2 = s.next((h, WM_SHOWWINDOW, WM_SHOWWINDOW), true, 20).unwrap();
        assert_eq!(m2.wparam, 1);
        assert_eq!(s.take_damage(h), vec![(0, 0, 400, 300)]);
        assert_eq!(s.next((h, 0, 0), true, 21).unwrap().message, WM_PAINT);
    }

    #[test]
    fn layered_top_level_blend_and_surface_revision() {
        let (mut s, top) = mk_session();
        let rev0 = s.surface_revision(top);
        assert!(s.set_layered_attributes(top, 0x00FF00, 128, LWA_ALPHA | LWA_COLORKEY));
        let rev1 = s.surface_revision(top);
        assert_ne!(rev0, rev1);
        let attrs = s.layered_attributes(top).unwrap();
        assert_eq!(blend_layered_pixel(0x102030, 0x00FF00, attrs), None);
        let mid = blend_layered_pixel(0x000000, 0xFE0000, attrs).unwrap();
        let r = (mid >> 16) & 0xFF;
        assert!(r >= 120 && r <= 135, "unexpected alpha blend r={}", r);
    }

    #[test]
    fn repeated_open_close_cycles_reclaim_all_surfaces() {
        let mut s = Session::new();
        s.register_class(Class { name: "Cycle".into(), wndproc: 0x3000, style: 0, background: 6, extra: 0 }).unwrap();
        for i in 0..120u32 {
            let top = s.create("Cycle", "Top", WS_VISIBLE, WS_EX_LAYERED, 10, 10, 160, 120, 0, 0).unwrap();
            let child = s.create("Cycle", "Child", WS_VISIBLE | WS_CHILD, 0, 4, 4, 40, 20, top, 1).unwrap();
            let dlg = s.create("Cycle", "Modal", WS_VISIBLE, 0, 20, 20, 100, 60, 0, 0).unwrap();
            assert!(s.set_layered_attributes(top, 0xFF00FF, 200, LWA_ALPHA | LWA_COLORKEY));
            assert!(s.enter_modal(dlg, top));
            let _ = s.get_dc(top);
            let _ = s.invalidate_rect(top, Some((0, 0, 32, 32)), true);
            s.post(Msg { hwnd: top, message: WM_USER, wparam: i as u64, ..Msg::default() });

            let dlg_order = s.destroy_order(dlg);
            let _ = s.remove_with_cleanup(&dlg_order, i);
            let top_order = s.destroy_order(top);
            assert_eq!(top_order, vec![top, child]);
            let _ = s.remove_with_cleanup(&top_order, i + 1);
        }
        assert_eq!(s.live_resource_counts(), (0, 0, 0, 0, 0, 0));
        assert!(s.queue.is_empty());
        assert_eq!(s.focus, 0);
        assert_eq!(s.capture, 0);
    }

    #[test]
    fn hkux_06_10_theme_sys_color_and_broadcast_never_mutates_client_pixels() {
        let midnight = crate::theme::MIDNIGHT;
        let daylight = crate::theme::DAYLIGHT;
        let hc = crate::theme::HIGH_CONTRAST;
        assert_eq!(sys_color_for_theme(5, midnight), midnight.surface);
        assert_eq!(sys_color_for_theme(8, midnight), midnight.text);
        assert_eq!(sys_color_for_theme(13, daylight), daylight.accent);
        assert_eq!(sys_color_for_theme(14, daylight), daylight.on_accent());
        assert_eq!(sys_color_for_theme(5, hc), hc.surface);
        assert_ne!(sys_color_for_theme(5, midnight), sys_color_for_theme(5, daylight));

        let (mut s, h) = mk_session();
        // Paint a known app-owned client pixel and verify theme broadcast never overwrites it
        s.wins.get_mut(&h).unwrap().surface[0] = 0x0012_3456;
        assert!(s.notify_theme_change(h, false, true, hc.accent, 777));
        assert_eq!(s.wins[&h].surface[0], 0x0012_3456);
        let msgs: Vec<u32> = s.queue.iter().map(|m| m.message).collect();
        assert_eq!(msgs, vec![WM_SYSCOLORCHANGE, WM_THEMECHANGED, WM_SETTINGCHANGE]);
        assert!(!s.notify_theme_change(0xDEAD, true, false, 0, 778));
    }
}
