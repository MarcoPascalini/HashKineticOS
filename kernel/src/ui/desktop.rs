// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! HKOS desktop shell: wallpaper, desktop icons (My Computer, My Documents,
//! My Network top-left; Recycle Bin bottom-right), taskbar with Start menu
//! (closes on any outside click), Kinetic Glass login, widgets, real blur and animations, tray clock, movable/snap-able windows,
//! terminal, file browser, system information and keyboard shortcuts.
use super::fb::{self, Canvas};
use super::text::{self as tx, Face};
use super::kit;
use crate::sync::SpinLock;
use alloc::{collections::VecDeque, format, string::{String, ToString}, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering};
use hkos_kernel::keymap::{Key, KeyEvent};
use hkos_kernel::launcher::{self, App};
use hkos_kernel::sound::Event as Sound;

const TASKBAR_H: i32 = 72;
const TITLE_H: i32 = 36;
pub(crate) fn win_frame_size(cw: i32, ch: i32) -> (i32, i32) {
    (cw.saturating_add(4), ch.saturating_add(TITLE_H + 8))
}
const ACCENT: u32 = 0x245EDB;
const ACCENT_DARK: u32 = 0x1A44A8;
const START_GREEN: u32 = 0x3C9A3C;
const WINDOW_BG: u32 = 0xF4F4F0;

static SCAN_RESULT: SpinLock<Option<Vec<hkos_kernel::installer_ui::DiskChoice>>> = SpinLock::new(None);
static SCAN_ESP: SpinLock<Option<u64>> = SpinLock::new(None);
static SCAN_BIOS: SpinLock<bool> = SpinLock::new(false);
extern "C" fn update_confirm(_: u64) { crate::updater::confirm_boot(); crate::sched::exit_current(0); }
extern "C" fn installer_scan(_: u64) { *SCAN_ESP.lock() = crate::fs::persist::live_esp_sectors(); *SCAN_BIOS.lock() = crate::fs::persist::live_file("HKBIOS.BIN", 64 << 10).is_some(); let v = crate::fs::persist::installer_disks(); *SCAN_RESULT.lock() = Some(v); crate::sched::exit_current(0); }
type Job = (usize, hkos_kernel::installer::DiskIdentity, hkos_kernel::installer::Existing, hkos_kernel::installer::Plan);
static INSTALL_JOB: SpinLock<Option<Job>> = SpinLock::new(None);
/// (progress text, finished, error note)
static INSTALL_STATE: SpinLock<Option<(String, u8, bool, String)>> = SpinLock::new(None);
extern "C" fn installer_run(_: u64) {
    if let Some((disk, id, ex, plan)) = INSTALL_JOB.lock().take() {
        crate::kprintln!("HKOS_INSTALLER_START disk={} {}", disk, id.describe());
        let mut last = String::new();
        let r = crate::fs::persist::install_to(disk, &id, &ex, &plan, &mut |s| { let l = s.label(); if l == last { return; } if !matches!(s, hkos_kernel::installer::Stage::Esp(p) if p % 25 != 0) { crate::kprintln!("HKOS_INSTALLER_STAGE {}", l); } last = l.clone(); *INSTALL_STATE.lock() = Some((l, s.percent(), false, String::new())); });
        match r {
            Ok(()) => { crate::kprintln!("HKOS_INSTALLER_OK disk={}", disk); *INSTALL_STATE.lock() = Some(("Installed and verified (partition table read back, HKOS partition passed fsck)".into(), 100, true, String::new())); }
            Err(e) => { crate::kprintln!("HKOS_INSTALLER_FAILED {:?}", e); *INSTALL_STATE.lock() = Some((format!("Stopped: {:?}", e), 0, true, format!("{:?}", e))); }
        }
    }
    crate::sched::exit_current(0);
}
static ACTIVE: AtomicBool = AtomicBool::new(false);
pub fn active() -> bool { ACTIVE.load(Ordering::Relaxed) }

enum Event { Key(KeyEvent), Mouse(i32, i32, u8, i32) }
static EVENTS: SpinLock<VecDeque<Event>> = SpinLock::new(VecDeque::new());

/// GFX-02: the desktop task sleeps here until input arrives or its next frame deadline.
static INPUT_WAIT: crate::sched::WaitQueue = crate::sched::WaitQueue::new();
static ASYNC_DIRTY: AtomicBool = AtomicBool::new(false);
pub(super) fn wake_ui() {
    ASYNC_DIRTY.store(true, Ordering::Release);
    INPUT_WAIT.wake_one();
}
/// Input events refused because the bounded queue was full (never silent).
pub static INPUT_DROPS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
pub fn on_key(ev: KeyEvent) {
    { let mut q = EVENTS.lock(); if q.len() < 256 { q.push_back(Event::Key(ev)); } else { INPUT_DROPS.fetch_add(1, Ordering::Relaxed); } }
    INPUT_WAIT.wake_one();
}
pub fn on_mouse(dx: i32, dy: i32, buttons: u8) { on_mouse_wheel(dx, dy, buttons, 0); }
pub fn on_mouse_wheel(dx: i32, dy: i32, buttons: u8, wheel: i32) {
    {
        let mut q = EVENTS.lock();
        // Coalesce motion only while the buttons are unchanged, so every press/release survives.
        let merged = if let Some(Event::Mouse(x, y, b, w)) = q.back_mut() { if *b == buttons && *w == 0 && wheel == 0 { *x = x.saturating_add(dx); *y = y.saturating_add(dy); true } else { false } } else { false };
        if !merged { if q.len() < 256 { q.push_back(Event::Mouse(dx, dy, buttons, wheel)); } else { INPUT_DROPS.fetch_add(1, Ordering::Relaxed); } }
    }
    INPUT_WAIT.wake_one();
}
/// Block until input is queued or `ms` elapse. Registration happens under the queue lock,
/// so an event pushed after the check always finds this task registered (no missed wakeup).
fn wait_input(ms: u64) {
    {
        let q = EVENTS.lock();
        if !q.is_empty() { return; }
        INPUT_WAIT.prepare(Some(crate::time::ms_to_ticks(ms.max(1))));
    }
    crate::sched::schedule();
    INPUT_WAIT.remove(crate::sched::current_tid());
}

#[derive(Clone, PartialEq)]
enum Kind { Terminal, SysInfo, Installer, Settings { row: usize }, ControlGallery, Accessibility, SmartExplorer, Files { path: String, entries: Vec<(String, bool, usize)>, selected: usize }, ThisPc { selected: usize }, Text { body: String }, Updates { status: String, result: String }, Network { form: hkos_kernel::netcfg::Form }, Win32 { pid: u64, hwnd: u64 }, Wayland { conn_id: u64, surface_id: u32 }, X11 { conn_id: u64, window_id: u32 }, TaskMgr { selected: u64, jobs: bool, job: Option<crate::process::DesktopJobToken>, confirm: Option<crate::process::DesktopJobToken> }, Programs, Devices, SupportUs, SoftwareHome, MediaPlayer, Photos { files: Vec<String>, idx: usize }, Paint, Writer, Calendar { year: u16, month: u8, day: u8 }, Meetings }
struct Window { id: u32, title: String, kind: Kind, x: i32, y: i32, w: i32, h: i32, minimized: bool, protected: bool, restore: Option<(i32, i32, i32, i32)>, born: u64, scroll: i32 }

#[derive(Clone, Copy, PartialEq)]
enum Icon { Computer, Documents, Network, Terminal, Recycle, Install }

use hkos_kernel::workspaces::{self as ws, COUNT as WS};
const DESKTOPS_FILE: &str = "/home/.hkos/desktops.conf";
/// Desktop overview (Super+Tab): previews of every desktop, drag windows between them, rename, organise by goal.
struct Overview { goal: String, rename: Option<(usize, String)>, drag: Option<(usize, usize)>, thumb: Vec<u32>, tw: usize, th: usize, note: String }
#[derive(Clone, Copy, PartialEq)]
enum Ov { Goal, Organize, Tile(usize), Name(usize), Win(usize, usize), Close }

#[derive(Clone)]
enum ContextAction { Extract(String), Archive(String), Open(String, bool), Run(String), Properties(String), Refresh(u32, String), Computer, Resolution, Settings, ChangeTheme, Screenshot, Snip, ScreenRecord, ToggleProtected(u32), Terminal, ProcessManager, Icon(Icon), NewWindow(u32), Close(u32), DriveInfo(usize), DetachDrive(hkos_kernel::drive_letters::Volume), Copy(String), Paste(u32, String), NewFolder(u32, String), Delete(u32, String, String, bool), Minimize(u32), SystemInfo, Network, Duplicate(u32, String, String), MoveFile(u32, String), NetworkInfo, SelectParent(u32, String), Transfers, PauseTransfers, ResumeTransfers, CancelTransfers }
struct ContextMenu { x: i32, y: i32, w: i32, row_h: i32, selected: usize, items: Vec<(&'static str, ContextAction)> }
pub(super) fn session_uid() -> u32 { crate::process::SESSION_UID.load(Ordering::Relaxed) }
fn session_home(uid: u32) -> String {
    if uid == 0 { return String::from("/home/root"); }
    if uid == hkos_kernel::login::FIRST_UID { return String::from("/home/user"); }
    crate::fs::read_all(super::login::RECORD)
        .ok()
        .and_then(|b| hkos_kernel::login::parse_accounts(&String::from_utf8_lossy(&b)))
        .and_then(|a| a.iter().find(|a| a.uid == uid).map(hkos_kernel::login::home))
        .unwrap_or_else(|| String::from("/home/user"))
}
fn session_documents(uid: u32) -> String {
    format!("{}/Documents", session_home(uid))
}
fn session_desktop(uid: u32) -> String {
    format!("{}/Desktop", session_home(uid))
}
fn explorer_entries(path: &str) -> Result<Vec<(String, bool, usize)>, crate::fs::FsError> {
    let uid = session_uid(); let mut entries = crate::fs::list_as(path, uid, uid)?;
    entries.sort_by(|a,b| b.1.cmp(&a.1).then_with(|| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()))); Ok(entries)
}
// Each transfer has a reserved slot until its result is consumed by its owner.
const TRANSFER_LIMIT: usize = 8;
struct Transfer { uid: u32, window: u32, folder: String, src: String, duplicate: bool }
struct TransferDone { uid: u32, window: u32, folder: String, result: Result<(), crate::fs::FsError> }
struct TransferSlot { job: Option<Transfer>, done: Option<TransferDone>, uid: u32, copied: usize, total: usize, cancel: bool, paused: bool, sample_ms: u64, sample_bytes: usize, speed: u64, history: [u64; 16], history_len: usize }
static TRANSFERS: SpinLock<Vec<Option<TransferSlot>>> = SpinLock::new(Vec::new());
fn queue_transfer(job: Transfer) -> bool {
    let index = {
        let mut slots = TRANSFERS.lock();
        let i = if let Some(i) = slots.iter().position(|s| s.is_none()) { i }
            else if slots.len() < TRANSFER_LIMIT { slots.push(None); slots.len()-1 }
            else { return false; };
        slots[i] = Some(TransferSlot { uid: job.uid, job: Some(job), done: None, copied: 0, total: 0, cancel: false, paused: false, sample_ms: crate::time::uptime_ms(), sample_bytes: 0, speed: 0, history: [0;16], history_len: 0 }); i
    };
    if crate::sched::spawn_kernel("explorer-copy", transfer_worker, index as u64, crate::sched::PRIO_NORMAL).is_none() {
        TRANSFERS.lock()[index] = None; return false;
    }
    true
}
extern "C" fn transfer_worker(index: u64) {
    let i = index as usize;
    let job = { TRANSFERS.lock()[i].as_mut().and_then(|s| s.job.take()) };
    if let Some(j) = job {
        let name = j.src.rsplit('/').next().unwrap_or("");
        let mut result = Err(crate::fs::FsError::Exists);
        for n in 1..=if j.duplicate {100} else {1} {
            let dst = if j.duplicate { format!("{}/Copy ({}) - {}",j.folder.trim_end_matches('/'),n,name) }
                else { format!("{}/{}",j.folder.trim_end_matches('/'),name) };
            result = crate::fs::copy_tree_as(&j.src,&dst,j.uid,j.uid, |copied,total| {
                loop {
                    { let mut slots = TRANSFERS.lock();
                      let Some(slot) = slots[i].as_mut() else { return false; };
                      slot.copied = copied; slot.total = total;
                      let now = crate::time::uptime_ms();
                      let dt = now.saturating_sub(slot.sample_ms);
                      if dt >= 250 { slot.speed = (copied.saturating_sub(slot.sample_bytes) as u64).saturating_mul(1000) / dt; slot.sample_ms = now; slot.sample_bytes = copied; slot.history.rotate_left(1); slot.history[15] = slot.speed; slot.history_len = (slot.history_len + 1).min(16); }
                      if slot.paused { slot.speed = 0; slot.sample_ms = now; slot.sample_bytes = copied; }
                      if slot.cancel { return false; }
                      if !slot.paused { return true; }
                    }
                    crate::sched::sleep_ms(50);
                }
            });
            if !matches!(&result, Err(crate::fs::FsError::Exists)) || TRANSFERS.lock()[i].as_ref().is_some_and(|s| s.cancel) { break; }
            crate::sched::yield_now();
        }
        if let Some(slot) = TRANSFERS.lock()[i].as_mut() {
            slot.done = Some(TransferDone { uid:j.uid, window:j.window, folder:j.folder, result });
        }
        INPUT_WAIT.wake_one();
    }
    crate::sched::exit_current(0);
}
pub(super) fn active_transfers(uid:u32)->usize {
    TRANSFERS.lock().iter().flatten().filter(|s|s.uid==uid && s.done.is_none()).count()
}
pub(super) fn transfer_summary(uid: u32) -> String {
    let slots = TRANSFERS.lock();
    let mut body = String::new();
    for (i, s) in slots.iter().enumerate() {
        if let Some(s) = s { if s.uid == uid {
            body += &format!("Transfer {}: {} / {} bytes ({})\n", i+1, s.copied,
                if s.total == 0 && s.done.is_none() { "unknown".into() } else { s.total.to_string() },
                if s.done.is_some() { "finished" } else if s.cancel { "cancel requested" } else if s.paused { "paused" } else { "active" });
            let speed = if s.paused || s.done.is_some() || crate::time::uptime_ms().saturating_sub(s.sample_ms) > 1500 { 0 } else { s.speed };
            body += &format!("{} KiB/s", speed / 1024);
            if s.total > 0 {
                let pct = (s.copied.saturating_mul(100) / s.total).min(100);
                body += &format!(" | {}%", pct);
                if speed > 0 { body += &format!(" | ETA {}s", (s.total.saturating_sub(s.copied) as u64).div_ceil(speed)); }
            }
            body.push('\n');
        } }
    }
    if body.is_empty() { body = "No active transfers.".into(); }
    body
}
// Reserve the built-in icon column and right-side widget area. Overflow is accessible in Explorer.
fn desktop_item_rect(i: usize, w: i32, h: i32) -> Option<R> {
    let rows = ((h-TASKBAR_H-100)/76).max(0) as usize;
    let right = super::widgets::panels(w,h,TASKBAR_H).first().map_or(w-96, |r| r.0-8);
    let cols = ((right-104)/84).max(0) as usize;
    if rows == 0 || i >= rows.saturating_mul(cols) { return None; }
    Some((104+(i/rows) as i32*84,90+(i%rows) as i32*76,80,72))
}
fn drive_first(selected: usize,len: usize,height: i32) -> usize { let visible=((height-TITLE_H-2-PC_TOP-30)/PC_ROW).max(1) as usize; selected.saturating_sub(visible-1).min(len.saturating_sub(visible)) }
pub(super) fn file_first(selected: usize, len: usize, visible: usize) -> usize {
    selected.saturating_sub(visible.saturating_sub(1)).min(len.saturating_sub(visible.saturating_sub(1)))
}
struct DisplayPreview { old: (usize,usize), deadline: u64, canvas: Canvas, wallpaper: Vec<u32>, backdrop: Vec<u32> }
struct DisplayDialog { modes: Vec<(usize,usize)>, selected: usize, preview: Option<DisplayPreview>, error: &'static str }
#[derive(Clone, PartialEq, Eq)]
struct DriverProgressOverlay {
    state: String,
    device: String,
    driver: String,
    file: String,
    pct: u8,
    done_at_ms: Option<u64>,
}

struct Desktop {
    display: Option<DisplayDialog>,
    w: i32, h: i32, wallpaper: Vec<u32>, canvas: Canvas,
    windows: Vec<Window>, next_id: u32,
    /// Virtual desktops: `windows` is the active one; `desk_at` = when the last switch happened (for the indicator).
    desks: hkos_kernel::workspaces::Desks<Window>, desk_at: u64,
    /// Super was pressed with no other key yet: Start opens on its release, so Super+key shortcuts don't flash the menu.
    super_alone: bool, mouse_mods: usize,
    /// Desktop names (saved with window assignments in DESKTOPS_FILE); overview state when open.
    desk_names: [String; WS], overview: Option<Overview>, restoring: bool,
    mx: i32, my: i32, buttons: u8, context: Option<ContextMenu>, file_clipboard: Option<(u32, String)>, cut_pending: bool,
    extractions: Vec<(alloc::sync::Arc<crate::process::Process>,String)>,
    desktop_folder: String, desktop_entries: Vec<(String, bool, usize)>, desktop_selected: Option<usize>, file_drag: Option<(String, i32, i32)>,
    start_open: bool, start_hover: Option<usize>, start_query: String, start_sel: usize, start_recent: Vec<String>, start_cat: usize, start_scroll: usize,
    /// HKOS mark pre-scaled for the top-left brand (48 px) and the Start orb (34 px).
    logo_brand: Vec<u32>, logo_orb: Vec<u32>,
    /// Kinetic Ripple: last press (time, x, y).
    press: (u64, i32, i32),
    drag: Option<(u32, i32, i32)>,
    resize: Option<(u32, u8, i32, i32, i32, i32, i32, i32)>,
    last_click: (u64, i32, i32), selected_icon: Option<Icon>, multi_icons: Vec<Icon>, marquee: Option<(i32,i32)>,
    snip: Option<R>, snip_anchor: Option<(i32,i32)>, capture_pending: Option<R>,
    dirty: bool, cursor_at: (i32, i32), cursor_under: [u32; CUR_W * CUR_H], full_due: u64, console_gen: u64, win32_gen: u64, presented_win32: Option<(u64, u64)>, wayland_gen: u64, x11_gen: u64, clock: String,
    installer: Option<hkos_kernel::installer_ui::Wizard>,
    /// Kinetic Glass: sign-in screen (None once signed in), pre-blurred wallpaper, animation clocks.
    login: Option<super::login::Login>, backdrop: Vec<u32>, start_at: u64, hover_icon: Option<Icon>, can_lock: bool,
    hub_focus:usize, frame_pressure:u8, smart_hub_open: bool, smart_hub: hkos_kernel::smart_hub::SmartHub, smart_hub_query: String,
    notif_open: bool, notif_center: hkos_kernel::notifications::NotificationCenter,
    software_store: hkos_kernel::software_home::SoftwareHomeStore, store_query: String,
    media_player: hkos_kernel::media_player::YouTubePlayer,
    daily: DailyAppsState,
    damage: hkos_kernel::damage::DamageList,
    pacer: hkos_kernel::damage::FramePacer,
    caps: hkos_kernel::gpu::CompositorCaps,
    gallery: super::gallery::GalleryHost,
    wm: super::switcher_ui::WmBridge,
    explorer_ui: super::explorer_ui::ExplorerHost,
    a11y: super::a11y_ui::A11yHost,
    smart_ui: super::smart_ui::SmartHost,
    anim_clock: hkos_kernel::kinetic_fx::AnimationClock,
    fx_budget: hkos_kernel::glass::EffectBudget,
    topology: hkos_kernel::compositor::DisplayTopology,
    thumbs: hkos_kernel::compositor::ThumbnailPool,
    wallpaper_policy: hkos_kernel::compositor::WallpaperPolicy,
    surfaces: hkos_kernel::compositor::SurfaceRegistry,
    driver_progress: Option<DriverProgressOverlay>,
    driver_progress_poll_ms: u64,
}

struct DailyAppsState {
    paint_buf: Vec<u32>,
    paint_color: u32,
    paint_size: i32,
    paint_drawing: bool,
    writer_doc: hkos_kernel::daily_apps::TextDocument,
    calendar: hkos_kernel::calendar_sync::CalendarStore,
    calendar_input: String,
    photo_cache: Option<(String, usize, usize, Vec<u32>)>,
}
impl DailyAppsState {
    fn new() -> Self {
        Self {
            paint_buf: Vec::new(),
            paint_color: 0x0F172A,
            paint_size: 4,
            paint_drawing: false,
            writer_doc: hkos_kernel::daily_apps::TextDocument::from_str("Welcome to HK Writer.\nType here and click Save to write to /home/user/Documents/document.txt.", 64),
            calendar: hkos_kernel::calendar_sync::CalendarStore::new(),
            calendar_input: String::new(),
            photo_cache: None,
        }
    }
}

/// What a Start menu hit target does.
#[derive(Clone, PartialEq)]
enum StartAct { App(App), Linux(usize), Recent(String), Cat(usize), Settings, Lock, Restart, Shutdown, SoftwareHome, MediaPlayer, SupportUs, Chromium, Firefox, Thunderbird }
impl StartAct {
    fn launch_target(&self) -> bool {
        matches!(self, Self::App(_) | Self::Linux(_) | Self::Recent(_) |
            Self::SoftwareHome | Self::MediaPlayer | Self::SupportUs | Self::Firefox | Self::Thunderbird)
    }
}

/// Taskbar / dock hit targets.
#[derive(Clone, Copy, PartialEq)]
enum Tb { Start, Search, Desk(usize), Overview, Pin(App), Win(u32), Net, Sound, Clock, Bell }
const DOCK_PINS: [App; 5] = [App::Files, App::Documents, App::Terminal, App::SystemInfo, App::Settings];
type R = (i32, i32, i32, i32);
fn inside((x, y, w, h): R, px: i32, py: i32) -> bool { px >= x && px < x + w && py >= y && py < y + h }
/// Appearance chosen in Settings (opacity, blur, text size, animations); saved in APPEARANCE_FILE.
static APPEARANCE: SpinLock<hkos_kernel::appearance::Appearance> = SpinLock::new(hkos_kernel::appearance::Appearance { opacity: 75, blur: 0, text_scale: 100, animations: true, dock: true, developer: false, widgets: true, focus: true, sounds: true });
const APPEARANCE_FILE: &str = "/home/.hkos/appearance.conf";

fn icon_pos(i: Icon, w: i32, h: i32) -> (i32, i32) {
    match i {
        Icon::Computer => (18, 90),
        Icon::Documents => (18, 174),
        Icon::Network => (18, 258),
        Icon::Terminal | Icon::Install => (18, 342),
        Icon::Recycle => {
            let panels = super::widgets::panels(w, h, TASKBAR_H);
            let rx = panels.first().map_or(w - 90, |p| p.0 - 90).max(18);
            (rx, (h - TASKBAR_H - 96).max(90))
        }
    }
}
fn desktop_icons() -> &'static [Icon] {
    if crate::fs::persist::live_esp_sectors().is_some() {
        &[Icon::Computer, Icon::Documents, Icon::Network, Icon::Install, Icon::Recycle]
    } else {
        &[Icon::Computer, Icon::Documents, Icon::Network, Icon::Recycle]
    }
}
fn icon_label(i: Icon) -> &'static str { match i { Icon::Computer => "My Computer", Icon::Documents => "Documents", Icon::Network => "Network", Icon::Terminal => "Terminal", Icon::Install => "Install HKOS", Icon::Recycle => "Recycle Bin" } }

impl Desktop {
    fn new(w: usize, h: usize) -> Self {
        let mut wp = Canvas::new(w, h);
        // Aurora Ring wallpaper (built-in asset); the procedural sky is the fallback if it is damaged.
        match super::brand::wallpaper(w, h) { Some(px) => wp.buf.copy_from_slice(&px), None => { kinetic_wallpaper(&mut wp); wp.blur(0, 0, w as i32, h as i32, 1); } }
        // Centre branding baked into the wallpaper: HKOS mark, wordmark, tagline.
        { let (cw, chh) = (w as i32, h as i32); let ls = (chh * 15 / 100).clamp(64, 256) as usize; let logo = super::brand::logo(ls);
          let cx = cw / 2; let top = chh * 24 / 100;
          super::brand::blit_alpha(&mut wp, &logo, ls, cx - ls as i32 / 2, top);
          let big = (chh * 8 / 100).clamp(36, 120); let wy = top + ls as i32 + chh / 60;
          tx::draw_center(&mut wp, cx + 2, wy + 3, cw, "H K O S", Face::Semibold, big, 0x0B1220);
          tx::draw_center(&mut wp, cx, wy, cw, "H K O S", Face::Semibold, big, 0xF1F5F9);
          let tg = (chh * 24 / 1000).clamp(14, 40);
          tx::draw_center(&mut wp, cx, wy + tx::line_h(Face::Semibold, big) + 4, cw, "K i n e t i c .   P o w e r f u l .   Y o u r s .", Face::Light, tg, 0xCFEFFF); }
        let mut bk = Canvas::new(w, h); bk.buf.copy_from_slice(&wp.buf); bk.blur(0, 0, w as i32, h as i32, 10); bk.tint(0, 0, w as i32, h as i32, 0x060B24, 60);
        let saved = load_user_settings(0);
        let login = super::login::Login::new();
        let can_lock = matches!(login.mode, super::login::Mode::Unlock(..) | super::login::Mode::Create { .. });
        let mut notif_center = hkos_kernel::notifications::NotificationCenter::default();
        if let Some(id) = notif_center.push("hkos", "Welcome to HashKineticOS", "Press Super+Space for Smart Hub, F7 for Control Gallery, or click Start.", hkos_kernel::notifications::NotifPriority::Info, 0) {
            notif_center.dismiss_toast(id);
        }
        let software_store = hkos_kernel::software_home::SoftwareHomeStore::with_default_catalog();
        let caps = probe_compositor_caps(w, h);
        crate::kprintln!("HKOS_COMPOSITOR_CAPS backend={:?} hw_2d={:?} hw_3d={:?} recommended={:?}", caps.backend, caps.hw_accelerated_2d, caps.hw_accelerated_3d, caps.recommended_profile);
        let mut topology = hkos_kernel::compositor::DisplayTopology::new();
        if let Ok(primary) = hkos_kernel::compositor::DisplayOutput::new(
            0, 0, 0, w as u32, h as u32, 1000,
            hkos_kernel::compositor::Rotation::Deg0, 60_000,
            hkos_kernel::compositor::EdidMode { width: w as u32, height: h as u32, refresh_mhz: 60_000, preferred: true },
            true,
        ) { let _ = topology.add_output(primary); }
        let thumbs = hkos_kernel::compositor::ThumbnailPool::new(hkos_kernel::compositor::ThumbnailPoolConfig::default_bounded());
        let anim_clock = hkos_kernel::kinetic_fx::AnimationClock::new(32, Self::reduced());
        let fx_budget = hkos_kernel::glass::EffectBudget::new(8 << 20, (w * h) as u64, 32);
        let wallpaper_policy = hkos_kernel::compositor::WallpaperPolicy::default_static();
        let surfaces = hkos_kernel::compositor::SurfaceRegistry::new(hkos_kernel::compositor::RegistryPolicy::default_isolated());
        crate::kprintln!("HKOS_ANIM_OK tracks=32 reduced={}", Self::reduced());
        crate::kprintln!("HKOS_THUMB_POOL_OK outputs={} slots={}", topology.outputs().len(), thumbs.slot_count());
        crate::kprintln!("HKOS_WM_REGISTRY_OK");
        let mut d = Desktop { display: None, w: w as i32, h: h as i32, wallpaper: wp.buf, canvas: Canvas::new(w, h), windows: Vec::new(), next_id: 1, desks: hkos_kernel::workspaces::Desks::new(), desk_at: 0, super_alone: false, mouse_mods: 0, desk_names: ws::default_names(), overview: None, restoring: false,
            mx: w as i32 / 2, my: h as i32 / 2, buttons: 0, context: None, file_clipboard: None, cut_pending: false, extractions:Vec::new(), desktop_folder: String::new(), desktop_entries: Vec::new(), desktop_selected: None, file_drag: None, start_open: false, start_hover: None, start_query: String::new(), start_sel: 0, start_recent: Vec::new(), start_cat: 0, start_scroll: 0, logo_brand: super::brand::logo(48), logo_orb: super::brand::logo(34), press: (0, 0, 0), drag: None, resize: None,
            last_click: (0, -100, -100), selected_icon: None, multi_icons: Vec::new(), marquee: None, snip: None, snip_anchor: None, capture_pending: None, dirty: true, cursor_at: (0, 0), cursor_under: [0; CUR_W * CUR_H], full_due: 0, console_gen: 0, win32_gen: 0, presented_win32: None, wayland_gen: 0, x11_gen: 0, clock: String::new(), installer: None,
            login: Some(login), backdrop: bk.buf, start_at: 0, hover_icon: None, can_lock,
            hub_focus:0, frame_pressure:0, smart_hub_open: false, smart_hub: hkos_kernel::smart_hub::SmartHub::new(), smart_hub_query: String::new(),
            notif_open: false, notif_center, software_store, store_query: String::new(),
            media_player: hkos_kernel::media_player::YouTubePlayer::with_default_playlist(),
            daily: DailyAppsState::new(),
            damage: hkos_kernel::damage::DamageList::new(16),
            pacer: hkos_kernel::damage::FramePacer::new(2, FRAME_MS as u32),
            caps,
            gallery: super::gallery::GalleryHost::new(),
            wm: super::switcher_ui::WmBridge::new(),
            explorer_ui: super::explorer_ui::ExplorerHost::new(),
            a11y: super::a11y_ui::A11yHost::new(),
            smart_ui: super::smart_ui::SmartHost::new(),
            anim_clock, fx_budget, topology, thumbs, wallpaper_policy, surfaces, driver_progress: None, driver_progress_poll_ms: 0 };
        // The terminal opens at sign-in only in developer mode (Settings); otherwise from Start or the dock.
        if saved.appearance.developer { d.open(Kind::Terminal); }
        d
    }

    fn poll_driver_progress(&mut self, now: u64) {
        if self.login.is_some() || now.saturating_sub(self.driver_progress_poll_ms) < 200 {
            return;
        }
        self.driver_progress_poll_ms = now;
        if let Some(dp) = &self.driver_progress {
            if matches!(dp.state.as_str(), "done" | "error") {
                if let Some(t) = dp.done_at_ms {
                    if now.saturating_sub(t) >= 2500 {
                        self.driver_progress = None;
                        self.dirty = true;
                        return;
                    }
                }
            }
        }
        let Ok(bytes) = crate::fs::read_all("/var/lib/hk/driver-progress") else {
            return;
        };
        if bytes.len() > 512 {
            return;
        }
        let Ok(text) = core::str::from_utf8(&bytes) else {
            return;
        };
        let mut lines = text.lines();
        let (Some(state), Some(device), Some(driver), Some(file), Some(pct_s)) =
            (lines.next(), lines.next(), lines.next(), lines.next(), lines.next())
        else {
            return;
        };
        let pct = pct_s.trim().parse::<u8>().unwrap_or(0).min(100);
        if matches!(state, "done" | "error") {
            let done_at = self
                .driver_progress
                .as_ref()
                .filter(|d| d.state == state && d.driver == driver && d.file == file)
                .and_then(|d| d.done_at_ms)
                .or(Some(now));
            let next = DriverProgressOverlay {
                state: String::from(state),
                device: String::from(device),
                driver: String::from(driver),
                file: String::from(file),
                pct: if state == "done" { 100 } else { pct },
                done_at_ms: done_at,
            };
            if self.driver_progress.as_ref() != Some(&next) {
                self.driver_progress = Some(next);
                self.dirty = true;
            }
        } else if matches!(state, "downloading" | "verifying" | "installing") {
            let next = DriverProgressOverlay {
                state: String::from(state),
                device: String::from(device),
                driver: String::from(driver),
                file: String::from(file),
                pct,
                done_at_ms: None,
            };
            if self.driver_progress.as_ref() != Some(&next) {
                self.driver_progress = Some(next);
                self.dirty = true;
            }
        }
    }

    fn open(&mut self, kind: Kind) {
        let (_title, _w, _h) = match &kind {
            Kind::Terminal => ("Kinetic Terminal".to_string(), 760, 460),
            Kind::SysInfo => ("My Computer - System Information".to_string(), 680, 470),
            Kind::Files { path, .. } => (format!("Files - {}", path), 520, 400),
            Kind::ThisPc { .. } => ("This PC".to_string(), 600, 440),
            Kind::Text { .. } => ("Viewer".to_string(), 520, 360),
            Kind::Updates { .. } => ("HKOS Updates".to_string(), 640, 420),
            Kind::Installer => ("Install HashKineticOS".to_string(), 820, 540),
            Kind::Settings { .. } => ("Settings".to_string(), 600, 650),
            Kind::ControlGallery => ("HKOS Control Gallery".to_string(), 640, 520),
            Kind::Accessibility => ("Accessibility & Adaptive UI".to_string(), 620, 500),
            Kind::SmartExplorer => ("Smart Explorer & Time Machine".to_string(), 680, 500),
            Kind::Network { .. } => ("My Network".to_string(), 720, 670),
            Kind::Win32 { .. } => ("Windows program".to_string(), 644, 420 + TITLE_H + 8),
            Kind::Wayland { .. } => ("Wayland App".to_string(), 644, 420 + TITLE_H + 8),
            Kind::X11 { .. } => ("X11 App".to_string(), 644, 420 + TITLE_H + 8),
            Kind::TaskMgr { .. } => ("Task Manager".to_string(), 640, 480),
            Kind::Programs => ("Add/Remove Programs".to_string(), 780, 640),
        Kind::Devices => ("Device Center".to_string(), 780, 620),
            Kind::SupportUs => ("Support Us".to_string(), 620, 440),
            Kind::SoftwareHome => ("Software Home".to_string(), 760, 520),
            Kind::MediaPlayer => ("YouTube Music".to_string(), 640, 420),
            Kind::Photos { .. } => ("Photos".to_string(), 680, 500),
            Kind::Paint => ("Paint & Draw".to_string(), 640, 460),
            Kind::Writer => ("HK Writer".to_string(), 680, 480),
            Kind::Calendar { .. } => ("Calendar & Google Sync".to_string(), 680, 480),
            Kind::Meetings => ("Online Meetings".to_string(), 620, 400),
        };
        let same = |w: &Window| w.kind == kind || (matches!(kind, Kind::Terminal) && matches!(w.kind, Kind::Terminal)) || (matches!(kind, Kind::Settings { .. }) && matches!(w.kind, Kind::Settings { .. })) || (matches!(kind, Kind::Network { .. }) && matches!(w.kind, Kind::Network { .. })) || (matches!(kind, Kind::TaskMgr { .. }) && matches!(w.kind, Kind::TaskMgr { .. }));
        if !self.windows.iter().any(same) { if let Some(d) = self.desks.find(same) { self.switch_desk(d); } }
        if let Some(i) = self.windows.iter().position(|w| w.kind == kind || (matches!(kind, Kind::Terminal) && matches!(w.kind, Kind::Terminal)) || (matches!(kind, Kind::Settings { .. }) && matches!(w.kind, Kind::Settings { .. })) || (matches!(kind, Kind::Network { .. }) && matches!(w.kind, Kind::Network { .. })) || (matches!(kind, Kind::TaskMgr { .. }) && matches!(w.kind, Kind::TaskMgr { .. }))) {
            let mut win = self.windows.remove(i); win.minimized = false; self.windows.push(win); self.dirty = true; return;
        }
        self.open_new(kind);
    }
    fn open_new(&mut self, kind: Kind) {
        let (title, w, h) = match &kind {
            Kind::Terminal => ("Kinetic Terminal".to_string(), 760, 460),
            Kind::Files { path, .. } => (format!("Files - {}", path), 700, 440),
            Kind::ThisPc { .. } => ("My Computer".to_string(), 700, 460),
            Kind::SysInfo => ("Computer properties".to_string(), 620, 480),
            Kind::Text { .. } => ("Details".to_string(), 580, 420),
            Kind::Updates { .. } => ("Software Updates".to_string(), 680, 480),
            Kind::Installer => ("Install HashKineticOS".to_string(), 820, 540),
            Kind::Settings { .. } => ("Settings".to_string(), 600, 650),
            Kind::ControlGallery => ("HKOS Control Gallery".to_string(), 640, 520),
            Kind::Accessibility => ("Accessibility & Adaptive UI".to_string(), 620, 500),
            Kind::SmartExplorer => ("Smart Explorer & Time Machine".to_string(), 680, 500),
            Kind::Network { .. } => ("My Network".to_string(), 720, 670),
            Kind::Win32 { .. } => ("Windows program".to_string(), 644, 420 + TITLE_H + 8),
            Kind::Wayland { .. } => ("Wayland App".to_string(), 644, 420 + TITLE_H + 8),
            Kind::X11 { .. } => ("X11 App".to_string(), 644, 420 + TITLE_H + 8),
            Kind::TaskMgr { .. } => ("Task Manager".to_string(), 640, 480),
            Kind::Programs => ("Add/Remove Programs".to_string(), 780, 640),
        Kind::Devices => ("Device Center".to_string(), 780, 620),
            Kind::SupportUs => ("Support Us".to_string(), 620, 440),
            Kind::SoftwareHome => ("Software Home".to_string(), 760, 520),
            Kind::MediaPlayer => ("YouTube Music".to_string(), 640, 420),
            Kind::Photos { .. } => ("Photos".to_string(), 680, 500),
            Kind::Paint => ("Paint & Draw".to_string(), 640, 460),
            Kind::Writer => ("HK Writer".to_string(), 680, 480),
            Kind::Calendar { .. } => ("Calendar & Google Sync".to_string(), 680, 480),
            Kind::Meetings => ("Online Meetings".to_string(), 620, 400),
        };
        let n = self.windows.len() as i32;
        let (w, h) = (w.min(self.w - 40), h.min(self.h - TASKBAR_H - 40));
        let x = (140 + n * 28).min(self.w - w); let y = (40 + n * 28).min(self.h - TASKBAR_H - h);
        let id = self.next_id; self.next_id += 1;
        crate::kprintln!("HKOS_APP_OPENED title={}", title);
        if matches!(kind, Kind::SoftwareHome) { load_debian_packages_into_store(&mut self.software_store); }
        self.windows.push(Window { id, title, kind, x, y, w, h, minimized: false, protected: false, restore: None, born: crate::time::uptime_ms(), scroll: 0 });
        self.dirty = true; self.save_layout();
    }
    fn open_files(&mut self, path: &str) {
        if path.starts_with("/home/") {
            let uid = session_uid();
            let home = session_home(uid);
            let docs = session_documents(uid);
            let desk = session_desktop(uid);
            super::explorer_ui::ensure_sample_images(uid, &home);
            super::explorer_ui::ensure_sample_images(uid, &docs);
            super::explorer_ui::ensure_sample_images(uid, &desk);
            self.refresh_desktop();
        }
        let entries = match explorer_entries(path) { Ok(v) => v, Err(e) => { self.open_text("Cannot open folder", format!("{}: {:?}", path, e)); return; } };
        self.open(Kind::Files { path: path.to_string(), entries, selected: 0 });
        if let Some(w) = self.windows.last_mut() { w.title = format!("Files - {}", path); }
    }
    fn open_network(&mut self) { self.open(Kind::Network { form: hkos_kernel::netcfg::Form::new(&crate::net::settings()) }); }
    fn open_text(&mut self, title: &str, body: String) {
        self.open(Kind::Text { body });
        if let Some(w) = self.windows.last_mut() { w.title = title.to_string(); }
    }
    fn apply_smart_actions(&mut self) {
        if let Some(path) = self.smart_ui.take_pending_open() {
            let body = crate::fs::read_all(&path)
                .map(|b| String::from_utf8_lossy(&b[..b.len().min(8192)]).into_owned())
                .unwrap_or_else(|_| format!("Unable to read {}", path));
            self.open_text(&path, body);
            self.dirty = true;
        }
        if let Some(text) = self.smart_ui.take_pending_paste() {
            let wid = self.focused().map(|w| w.id).unwrap_or(1);
            let _ = self.wm.copy_text(wid, &text, crate::time::uptime_ms());
            *TERM_CLIPBOARD.lock() = text.into_bytes();
            self.dirty = true;
        }
        if let Some(title) = self.smart_ui.take_pending_focus() {
            if let Some(id) = self.windows.iter().find(|w| w.title == title).map(|w| w.id) {
                self.focus(id);
                self.dirty = true;
            }
        }
        let rects = self.smart_ui.take_pending_restore_rects();
        if !rects.is_empty() {
            let max_h = (self.h - TASKBAR_H).max(120);
            for (title, rx, ry, rw, rh) in rects {
                if let Some(w) = self.windows.iter_mut().find(|w| w.title == title) {
                    w.w = rw.clamp(160, self.w.max(160));
                    w.h = rh.clamp(120, max_h);
                    w.x = rx.clamp(0, (self.w - w.w).max(0));
                    w.y = ry.clamp(0, (max_h - w.h).max(0));
                    w.minimized = false;
                }
            }
            self.dirty = true;
        }
    }
    fn sync_wm_bridge(&mut self) {
        use hkos_kernel::wm_registry::WindowAbi;
        let desk = self.desks.cur as u16;
        let snap: Vec<(u32, &'static str, String, WindowAbi, i32, i32, i32, i32, bool, u16)> = self.windows.iter().map(|w| {
            let (app_id, abi) = match &w.kind {
                Kind::Terminal => ("hkos.terminal", WindowAbi::Native),
                Kind::Files { .. } => ("hkos.explorer", WindowAbi::Native),
                Kind::Settings { .. } => ("hkos.settings", WindowAbi::Native),
                Kind::ControlGallery => ("hkos.gallery", WindowAbi::Native),
                Kind::Accessibility => ("hkos.a11y", WindowAbi::Native),
                Kind::SmartExplorer => ("hkos.smart", WindowAbi::Native),
                Kind::Win32 { pid, hwnd } => (
                    if crate::win_user::is_pe32(*pid, *hwnd) { "win32.pe32" } else { "win32.pe64" },
                    if crate::win_user::is_pe32(*pid, *hwnd) { WindowAbi::Pe32 } else { WindowAbi::Pe32Plus },
                ),
                Kind::Wayland { .. } => ("wayland.app", WindowAbi::Elf64),
                Kind::X11 { .. } => ("x11.app", WindowAbi::Elf64),
                _ => ("hkos.app", WindowAbi::Native),
            };
            (w.id, app_id, w.title.clone(), abi, w.x, w.y, w.w, w.h, w.minimized, desk)
        }).collect();
        let refs: Vec<(u32, &str, &str, WindowAbi, i32, i32, i32, i32, bool, u16)> = snap.iter().map(|t| (t.0, t.1, t.2.as_str(), t.3, t.4, t.5, t.6, t.7, t.8, t.9)).collect();
        self.wm.sync_windows(&refs, self.w, self.h - TASKBAR_H);
    }
    fn apply_a11y_hints(&mut self, hints: (Option<bool>, Option<u16>, Option<bool>)) {
        if let Some(hc) = hints.0 {
            let name = if hc { "High Contrast" } else { "Midnight" };
            let updated = with_preview(|pv| {
                let mut s = pv.active().clone();
                s.theme = String::from(name);
                pv.begin_preview(s, crate::time::uptime_ms(), 0);
                pv.commit()
            });
            apply_user_settings_live(&updated);
        }
        if hints.1.is_some() || hints.2.is_some() {
            let mut a = *APPEARANCE.lock();
            if let Some(sc) = hints.1 { a.text_scale = sc; }
            if let Some(rm) = hints.2 { a.animations = !rm; }
            apply_appearance(a, false);
        }
    }
    fn focused(&self) -> Option<&Window> { self.windows.iter().rev().find(|w| !w.minimized) }
    fn focus(&mut self, id: u32) {
        let prev = self.windows.iter().rev().find(|w| !w.minimized).map(|w| (w.id, w.kind.clone()));
        if let Some(i) = self.windows.iter().position(|w| w.id == id) {
            let mut w = self.windows.remove(i);
            let was_min = w.minimized;
            w.minimized = false;
            let new_kind = w.kind.clone();
            self.windows.push(w);
            if let Some((pid_id, Kind::Win32 { pid, hwnd })) = prev {
                if pid_id != id { crate::win_user::focus_lost(pid, hwnd); }
            }
            if let Kind::Win32 { pid, hwnd } = new_kind {
                if was_min || prev.as_ref().is_none_or(|(p, _)| *p != id) {
                    crate::win_user::expose(pid, hwnd);
                }
            }
        }
    }
    fn switch_desk(&mut self, to: usize) {
        if self.desks.switch(&mut self.windows, to) { self.context = None; self.drag = None; self.file_drag = None; self.start_open = false; self.desk_at = crate::time::uptime_ms(); self.dirty = true; crate::kprintln!("HKOS_DESKTOP {}", to + 1); }
    }
    fn move_focused_to(&mut self, to: usize) {
        if let Some(i) = self.windows.iter().rposition(|w| !w.minimized) { if self.desks.move_to(&mut self.windows, i, to) { self.desk_at = crate::time::uptime_ms(); self.dirty = true; self.save_layout(); crate::kprintln!("HKOS_DESKTOP_MOVE {}", to + 1); } }
    }
    fn close(&mut self, id: u32) {
        // A Windows program decides itself: it gets WM_CLOSE and its window leaves when the program destroys it.
        if let Some(Kind::Win32 { pid, hwnd }) = self.windows.iter().find(|w| w.id == id).map(|w| w.kind.clone()) { crate::win_user::close(pid, hwnd); return; }
        if let Some(Kind::Wayland { conn_id, surface_id }) = self.windows.iter().find(|w| w.id == id).map(|w| w.kind.clone()) {
            crate::wayland_srv::close_surface(conn_id, surface_id);
            self.windows.retain(|w| w.id != id);
            self.dirty = true;
            self.save_layout();
            return;
        }
        if let Some(Kind::X11 { conn_id, window_id }) = self.windows.iter().find(|w| w.id == id).map(|w| w.kind.clone()) {
            crate::x11_srv::close_surface(conn_id, window_id);
            self.windows.retain(|w| w.id != id);
            self.dirty = true;
            self.save_layout();
            return;
        }
        self.windows.retain(|w| w.id != id); self.save_layout();
    }
    /// Mirrors the Windows programs' visible top-level windows into desktop windows (open, retitle, close, resize).
    fn sync_win32(&mut self) {
        crate::win_user::reap();
        let list = crate::win_user::list();
        let before = self.windows.len();
        self.windows.retain(|w| match w.kind { Kind::Win32 { pid, hwnd } => list.iter().any(|l| l.0 == pid && l.1 == hwnd), _ => true });
        for (pid, hwnd, title, cw, ch) in list {
            if let Some(w) = self.windows.iter_mut().find(|w| w.kind == Kind::Win32 { pid, hwnd }) {
                if w.title != title { w.title = title; self.dirty = true; }
                let dmg = crate::win_user::take_damage(pid, hwnd);
                for (dx, dy, dw, dh) in dmg {
                    self.damage.add((w.x + 2 + dx, w.y + TITLE_H + dy, dw, dh), self.w, self.h);
                }
                crate::win_user::resize(pid, hwnd, w.w - 4, w.h - TITLE_H - 8);
                continue;
            }
            self.open(Kind::Win32 { pid, hwnd });
            if let Some(w) = self.windows.last_mut() {
                w.title = title;
                let (ww, wh) = win_frame_size(cw, ch); let (ww, wh) = (ww.min(self.w - 40), wh.min(self.h - TASKBAR_H - 40)); w.w = ww; w.h = wh;
                w.x = ((self.w - ww) / 2).max(0); w.y = ((self.h - TASKBAR_H - wh) / 2).max(0);
                let _ = crate::win_user::take_damage(pid, hwnd);
            }
        }
        for w in &mut self.windows {
            let Kind::Win32{pid,hwnd}=w.kind else{continue};
            let (x,y,width,height)=w.restore.unwrap_or((w.x,w.y,w.w,w.h));
            let show=if w.minimized{2}else if w.restore.is_some(){3}else{1};
            let Some((x,y,width,height,requested))=crate::win_user::sync_placement(pid,hwnd,(x,y,width,height,show)) else{continue};
            let max_h=(self.h-TASKBAR_H).max(TITLE_H+10);
            let width=width.clamp(120,self.w.max(120));
            let height=height.clamp(TITLE_H+10,max_h);
            let normal=(x.clamp(0,(self.w-width).max(0)),y.clamp(0,max_h-height),width,height);
            w.minimized=requested==2;
            w.restore=(requested==3).then_some(normal);
            (w.x,w.y,w.w,w.h)=if requested==3{(0,0,self.w,max_h)}else{normal};
            crate::win_user::resize(pid,hwnd,w.w-4,w.h-TITLE_H-8);
            self.dirty=true;
        }
        if self.windows.len() != before { self.dirty = true; }
    }

    /// Mirrors committed Wayland client surfaces into native desktop windows (open, retitle, resize, close).
    fn sync_wayland(&mut self) {
        let list = crate::wayland_srv::snapshot_surfaces();
        let before = self.windows.len();
        self.windows.retain(|w| match w.kind {
            Kind::Wayland { conn_id, surface_id } => {
                list.iter().any(|s| s.conn_id == conn_id && s.surface_id == surface_id)
            }
            _ => true,
        });
        for s in list {
            let title = if !s.title.is_empty() {
                s.title.clone()
            } else if !s.app_id.is_empty() {
                s.app_id.clone()
            } else {
                format!("Wayland Surface #{}", s.surface_id)
            };
            let target_w = (s.width as i32 + 4).clamp(160, (self.w - 40).max(160));
            let target_h = (s.height as i32 + TITLE_H + 8).clamp(120, (self.h - TASKBAR_H - 40).max(120));
            if let Some(w) = self.windows.iter_mut().find(|w| w.kind == Kind::Wayland { conn_id: s.conn_id, surface_id: s.surface_id }) {
                if w.title != title {
                    w.title = title;
                    self.dirty = true;
                }
                if w.restore.is_none() && (w.w != target_w || w.h != target_h) {
                    w.w = target_w;
                    w.h = target_h;
                    self.dirty = true;
                }
                continue;
            }
            self.open(Kind::Wayland { conn_id: s.conn_id, surface_id: s.surface_id });
            if let Some(w) = self.windows.last_mut() {
                w.title = title;
                w.w = target_w;
                w.h = target_h;
                w.x = ((self.w - target_w) / 2).max(0);
                w.y = ((self.h - TASKBAR_H - target_h) / 2).max(0);
            }
        }
        if self.windows.len() != before {
            self.dirty = true;
        }
    }

    /// Mirrors mapped X11 client windows into native desktop windows (open, retitle, resize, close).
    fn sync_x11(&mut self) {
        let list = crate::x11_srv::snapshot_surfaces();
        let before = self.windows.len();
        self.windows.retain(|w| match w.kind {
            Kind::X11 { conn_id, window_id } => {
                list.iter().any(|s| s.conn_id == conn_id && s.window_id == window_id)
            }
            _ => true,
        });
        for s in list {
            let title = if !s.title.is_empty() {
                s.title.clone()
            } else {
                format!("X11 Window #{}", s.window_id)
            };
            let target_w = (s.width as i32 + 4).clamp(160, (self.w - 40).max(160));
            let target_h = (s.height as i32 + TITLE_H + 8).clamp(120, (self.h - TASKBAR_H - 40).max(120));
            if let Some(w) = self.windows.iter_mut().find(|w| w.kind == Kind::X11 { conn_id: s.conn_id, window_id: s.window_id }) {
                if w.title != title {
                    w.title = title;
                    self.dirty = true;
                }
                if w.restore.is_none() && (w.w != target_w || w.h != target_h) {
                    w.w = target_w;
                    w.h = target_h;
                    self.dirty = true;
                }
                continue;
            }
            self.open(Kind::X11 { conn_id: s.conn_id, window_id: s.window_id });
            crate::kprintln!("HKOS_X11_WINDOW conn={} window={} size={}x{}", s.conn_id, s.window_id, s.width, s.height);
            if let Some(w) = self.windows.last_mut() {
                w.title = title;
                w.w = target_w;
                w.h = target_h;
                w.x = ((self.w - target_w) / 2).max(0);
                w.y = ((self.h - TASKBAR_H - target_h) / 2).max(0);
            }
        }
        if self.windows.len() != before {
            self.dirty = true;
        }
    }

    fn start_menu_rect(&self) -> R {
        let (w, h) = (520.min(self.w - 24), 500.min(self.h - TASKBAR_H - 24));
        let x = if appearance().dock { (self.w - w) / 2 } else { 12 };
        (x, self.h - TASKBAR_H - h - 8, w, h)
    }
    fn open_start(&mut self) {
        self.start_open = true; self.start_at = crate::time::uptime_ms(); self.start_query.clear(); self.start_sel = 0; self.start_hover = None; self.start_cat = 0; self.start_scroll = 0;
        let docs = session_documents(session_uid());
        super::linux_apps::refresh();
        self.start_recent = explorer_entries(&docs).unwrap_or_default().into_iter().filter(|e| !e.1).take(3).map(|e| format!("{}/{}", docs, e.0)).collect();
    }
    /// Apps in the current Start view (search results, or the chosen section).
    fn start_apps(&self) -> Vec<App> {
        if self.start_cat == 0 && self.start_query.is_empty() { return launcher::PINNED.to_vec(); }
        launcher::search(&self.start_query).into_iter().filter(|a| self.start_query.len() > 0 || launcher::in_category(*a, self.start_cat)).collect()
    }
    fn start_list_metrics(&self) -> (usize, usize) {
        let (_, _, _, h) = self.start_menu_rect();
        let cap = ((h - 160).max(38) / 38).max(1) as usize;
        if self.start_cat == 0 && self.start_query.is_empty() {
            return (0, cap);
        }
        let total = self.start_apps().len() + super::linux_apps::visible(&self.start_query, self.start_cat).len();
        (total, cap)
    }
    /// Every Start menu hit target, shared by drawing and clicking.
    fn start_layout(&self) -> Vec<(R, StartAct)> {
        let (x, y, w, h) = self.start_menu_rect();
        let mut v = Vec::new();
        // Header buttons: settings, restart, power (+ lock when a password exists).
        let mut bx = x + w - 52;
        for a in [StartAct::Shutdown, StartAct::Restart, StartAct::Settings] { v.push(((bx, y + 22, 36, 36), a)); bx -= 44; }
        if self.can_lock { v.push(((bx, y + 22, 36, 36), StartAct::Lock)); }
        let bottom = y + h - 14;
        for (i, _) in launcher::CATEGORIES.iter().enumerate() { let ry = y + 146 + i as i32 * 40; if ry + 36 <= bottom { v.push(((x + 18, ry, 164, 36), StartAct::Cat(i))); } }
        let (rx, rw) = (x + 200, w - 218);
        if self.start_cat == 0 && self.start_query.is_empty() {
            let cw = rw / 3;
            for (i, a) in launcher::PINNED.iter().enumerate() { let cy = y + 176 + (i as i32 / 3) * 76; if cy + 72 <= bottom { v.push(((rx + (i as i32 % 3) * cw, cy, cw, 72), StartAct::App(*a))); } }
            let extra_y = y + 176 + 2 * 76;
            if extra_y + 72 <= bottom {
                for (i, a) in [StartAct::SoftwareHome, StartAct::MediaPlayer, StartAct::SupportUs].into_iter().enumerate() {
                    v.push(((rx + i as i32 * cw, extra_y, cw, 72), a));
                }
            }
            let extra_y2 = y + 176 + 3 * 76;
            if extra_y2 + 72 <= bottom {
                for (i, a) in [StartAct::Chromium, StartAct::Firefox, StartAct::Thunderbird].into_iter().enumerate() {
                    v.push(((rx + i as i32 * cw, extra_y2, cw, 72), a));
                }
            }
            let ry = y + 176 + 4 * 76 + 24;
            for (i, p) in self.start_recent.iter().enumerate() { let yy = ry + i as i32 * 32; if yy + 30 <= bottom { v.push(((rx, yy, rw, 30), StartAct::Recent(p.clone()))); } }
        } else {
            let mut all_items = Vec::new();
            for a in self.start_apps() { all_items.push(StartAct::App(a)); }
            for l in super::linux_apps::visible(&self.start_query, self.start_cat) { all_items.push(StartAct::Linux(l)); }
            let cap = ((bottom - (y + 146)) / 38).max(1) as usize;
            let max_sc = all_items.len().saturating_sub(cap);
            let sc = self.start_scroll.min(max_sc);
            let list_rw = if all_items.len() > cap { rw - 10 } else { rw };
            for (idx, act) in all_items.into_iter().skip(sc).take(cap).enumerate() {
                let yy = y + 146 + idx as i32 * 38;
                if yy + 34 <= bottom {
                    v.push(((rx, yy, list_rw, 34), act));
                }
            }
        }
        v
    }
    fn start_act(&mut self, a: StartAct) {
        self.start_open = false;
        match a {
            StartAct::App(app) => self.launch(app),
            StartAct::Linux(i) => {
                if super::linux_apps::with(|apps| apps.get(i).is_some_and(|a| a.entry.terminal)) {
                    self.open(Kind::Terminal);
                }
                match super::linux_apps::launch(i) {
                    Ok((name, 0)) => { super::widgets::notify("App started", &format!("{} started in Kinetic Terminal.", name)); }
                    Ok((name, pid)) => { super::widgets::notify("App started", &format!("{} is running (process {}).", name, pid)); }
                    Err(why) => { super::sound::play(Sound::Error); super::widgets::notify("Could not open app", &why); }
                }
            },
            StartAct::Recent(p) => self.view_file(&p),
            StartAct::Lock => self.lock(),
            StartAct::Settings => self.launch(App::Settings),
            StartAct::SoftwareHome => self.open(Kind::SoftwareHome),
            StartAct::MediaPlayer => { self.media_player.restore_window(); self.open(Kind::MediaPlayer); }
            StartAct::SupportUs => self.open(Kind::SupportUs),
            StartAct::Chromium => self.launch_or_prompt_store(&["/usr/lib/chromium/chromium", "/usr/bin/chromium", "/home/user/.local/usr/lib/chromium/chromium", "/home/user/.local/usr/bin/chromium", "/mnt/disk0p1/apps/chromium/chromium"], "chromium", "Chromium"),
            StartAct::Firefox => self.launch_or_prompt_store(&["/usr/bin/firefox-esr", "/usr/bin/firefox"], "firefox", "Firefox"),
            StartAct::Thunderbird => self.launch_or_prompt_store(&["/usr/bin/thunderbird"], "thunderbird", "Thunderbird"),
            StartAct::Cat(i) => { self.start_open = true; self.start_cat = i; self.start_query.clear(); self.start_sel = 0; self.start_scroll = 0; }
            StartAct::Restart | StartAct::Shutdown => {
                let op = if a == StartAct::Restart { hkos_kernel::power::Op::Restart } else { hkos_kernel::power::Op::Shutdown };
                super::sound::play(Sound::Shutdown);
                let step = crate::acpi::clean(op);
                super::sound::play(Sound::Error);
                super::widgets::notify("Power off refused", hkos_kernel::power::refusal_text(step));
                self.open_text("Could not turn off safely", alloc::string::String::from(hkos_kernel::power::refusal_text(step)));
            }
        }
    }
    fn launch_or_prompt_store(&mut self, bins: &[&str], store_query: &str, app_name: &str) {
        let uid = session_uid();
        let home = session_home(uid);
        let mut candidates = Vec::new();
        for path in bins {
            let name = path.rsplit('/').next().unwrap_or(path);
            if uid != 0 {
                candidates.push(format!("{}/.local/apps/{}/{}", home, name, name));
            }
            candidates.push(format!("/Applications/{}/{}", name, name));
        }
        for path in bins {
            if let Some(relative) = path.strip_prefix("/home/user/") {
                if uid != 0 { candidates.push(format!("{}/{}", home, relative)); }
            } else {
                candidates.push(String::from(*path));
            }
        }
        if let Some(bin) = candidates.iter().map(|p| p.as_str()).find(|p| crate::fs::access(p, uid, uid, 5).is_ok()) {
            let args: &[u8] = if bin.contains("chromium") { b"--no-sandbox" } else { b"" };
            match crate::fs::access(bin, uid, uid, 5).map_err(|e| e.errno()).and_then(|_| crate::process::spawn(bin, args, 0)) {
                Ok(pid) => super::widgets::notify("App started", &format!("{} is running (process {}).", app_name, pid)),
                Err(e) => {
                    super::sound::play(Sound::Error);
                    super::widgets::notify(&format!("Could not start {}", app_name), &format!("{} (error {}).", bin, -e));
                }
            }
        } else {
            self.store_query = String::from(store_query);
            self.open(Kind::SoftwareHome);
            super::widgets::notify(&format!("{} is not installed", app_name), "Review and confirm installation in Software Home.");
        }
    }
    fn load_photo(&mut self, path: &str) {
        self.daily.photo_cache = None;
        let Ok(raw) = crate::fs::read_all(path) else { return; };
        let decoded = if path.ends_with(".png") {
            hkos_kernel::png::decode(&raw)
        } else if path.ends_with(".jpg") || path.ends_with(".jpeg") {
            hkos_kernel::jpeg::decode(&raw)
        } else if path.ends_with(".qoi") {
            hkos_kernel::qoi::decode(&raw)
        } else if path.ends_with(".bmp") && raw.len() >= 54 && &raw[0..2] == b"BM" {
            let off = u32::from_le_bytes([raw[10], raw[11], raw[12], raw[13]]) as usize;
            let w = i32::from_le_bytes([raw[18], raw[19], raw[20], raw[21]]).unsigned_abs() as usize;
            let h_raw = i32::from_le_bytes([raw[22], raw[23], raw[24], raw[25]]);
            let h = h_raw.unsigned_abs() as usize;
            let bpp = u16::from_le_bytes([raw[28], raw[29]]) as usize;
            if w > 0 && h > 0 && w <= 2048 && h <= 2048 && (bpp == 24 || bpp == 32) && off < raw.len() {
                let stride = ((w * (bpp / 8)) + 3) & !3;
                if off + stride * h <= raw.len() {
                    let mut px = alloc::vec![0u32; w * h];
                    for y in 0..h {
                        let sy = if h_raw < 0 { y } else { h - 1 - y };
                        for x in 0..w {
                            let p = off + sy * stride + x * (bpp / 8);
                            px[y * w + x] = ((raw[p + 2] as u32) << 16) | ((raw[p + 1] as u32) << 8) | (raw[p] as u32);
                        }
                    }
                    Some((w, h, px))
                } else { None }
            } else { None }
        } else { None };
        if let Some((w, h, px)) = decoded {
            self.daily.photo_cache = Some((String::from(path), w, h, px));
        }
    }
    fn launch(&mut self, app: App) {
        match app {
            App::Install => {
                if self.installer.is_none() {
                    let mut w = hkos_kernel::installer_ui::Wizard::new(Vec::new()); w.scanning = true; self.installer = Some(w);
                    // Blankness proofs read whole disks; run them off the desktop task.
                    crate::sched::spawn_kernel("installer-scan", installer_scan, 0, 2);
                }
                self.open(Kind::Installer);
            }
            App::Terminal => self.open_new(Kind::Terminal),
            App::Documents => { let docs = session_documents(session_uid()); self.open_files(&docs); }
            App::Files => {
                if let Ok(v) = explorer_entries("/") {
                    self.open_new(Kind::Files { path: "/".to_string(), entries: v, selected: 0 });
                } else { self.open_files("/"); }
            },
            App::SystemInfo => self.open(Kind::SysInfo),
            App::Settings => self.open(Kind::Settings { row: 0 }),
            App::BootLog => { let body = boot_log_report(); self.open_text("System Logs", body); }
            App::Network => self.open_network(),
            App::Updates => self.open(Kind::Updates { status: crate::updater::status(), result: String::new() }),
            App::TaskManager => { tm_sample(); crate::kprintln!("HKOS_TASKMGR_OPEN rows={}", TM.lock().rows.len()); self.open(Kind::TaskMgr { selected: 0, jobs: false, job: None, confirm: None }); }
            App::Programs => { super::programs::open(); self.open(Kind::Programs); }
        App::Devices => { super::devices::open(); self.open(Kind::Devices); }
            App::Browser => {
                if let Some(bin) = [
                    "/usr/lib/chromium/chromium",
                    "/home/user/.local/usr/lib/chromium/chromium",
                    "/usr/bin/chromium",
                    "/home/user/.local/usr/bin/chromium",
                    "/mnt/disk0p1/apps/chromium/chromium",
                ]
                    .iter()
                    .copied()
                    .find(|p| crate::fs::lookup(p).is_ok())
                {
                    let uid = session_uid();
                    match crate::fs::access(bin, uid, uid, 5)
                        .map_err(|e| e.errno())
                        .and_then(|_| crate::process::spawn(bin, b"--no-sandbox --disable-gpu --disable-dev-shm-usage", 0))
                    {
                        Ok(pid) => {
                            crate::kprintln!("HKOS_BROWSER_CHROMIUM_LAUNCHED bin={} pid={}", bin, pid);
                            super::widgets::notify("Chromium started", &format!("Chromium is running (PID {}).", pid));
                            return;
                        }
                        Err(e) => {
                            super::sound::play(Sound::Error);
                            super::widgets::notify("Could not start Chromium", &format!("{} (error {}).", bin, -e));
                        }
                    }
                }
                self.open(Kind::Terminal);
                self.open_text("HKBrowser - Preview", "HKBrowser HTTPS text preview\nOpen Kinetic Terminal and enter:\n\nhkbrowser https://example.com/\n\nDisplays safe plain text or HTML source.\nFollows HTTPS redirects (up to five).\nHTTP downgrades are blocked.\nInstall Chromium (`hk install chromium`) to launch full graphical Chromium directly from HKBrowser.".into());
            },
            App::About => self.open_text("About HashKineticOS", about_text()),
            App::Photos => {
                let mut files = Vec::new();
                for dir in ["/home/user/Pictures", "/home/user"] {
                    if let Ok(list) = crate::fs::list(dir) {
                        for (name, is_dir, _) in list {
                            if !is_dir && (name.ends_with(".png") || name.ends_with(".jpg") || name.ends_with(".jpeg") || name.ends_with(".bmp") || name.ends_with(".qoi")) {
                                files.push(format!("{}/{}", dir, name));
                            }
                        }
                    }
                }
                self.daily.photo_cache = None;
                if let Some(first) = files.first().cloned() { self.load_photo(&first); }
                self.open(Kind::Photos { files, idx: 0 });
            }
            App::Paint => {
                if self.daily.paint_buf.is_empty() { self.daily.paint_buf = alloc::vec![0xFFFFFF; 400 * 280]; }
                self.open(Kind::Paint);
            }
            App::Writer => self.open(Kind::Writer),
            App::Calendar => {
                let t = crate::drivers::rtc::local_now();
                self.open(Kind::Calendar { year: t.year.max(2026), month: t.month.clamp(1, 12), day: t.day.clamp(1, 31) });
            }
            App::Meetings => self.open(Kind::Meetings),
            App::Music => { self.media_player.restore_window(); self.open(Kind::MediaPlayer); }
            App::Vlc => self.launch_or_prompt_store(&["/usr/bin/vlc", "/home/user/.local/usr/bin/vlc", "/mnt/disk0p1/apps/vlc/vlc.exe", "/home/user/.local/apps/vlc/vlc.exe"], "vlc", "VLC Media Player"),
            App::Winamp => self.launch_or_prompt_store(&["/mnt/disk0p1/apps/winamp/winamp.exe", "/home/user/.local/apps/winamp/winamp.exe", "/usr/bin/audacious", "/home/user/.local/usr/bin/audacious"], "audacious", "Winamp (Audacious)"),
            App::Mirc => self.launch_or_prompt_store(&["/usr/bin/hexchat", "/home/user/.local/usr/bin/hexchat", "/mnt/disk0p1/apps/mirc/mirc.exe"], "hexchat", "mIRC (HexChat)"),
            App::Whatsapp => {
                if let Some(bin) = ["/usr/lib/chromium/chromium", "/usr/bin/chromium", "/home/user/.local/usr/lib/chromium/chromium", "/home/user/.local/usr/bin/chromium", "/usr/bin/firefox-esr"].iter().copied().find(|p| crate::fs::lookup(p).is_ok()) {
                    let _ = crate::process::spawn(bin, b"--no-sandbox --disable-gpu --disable-dev-shm-usage https://web.whatsapp.com", 0);
                    super::widgets::notify("WhatsApp Web", "Opening https://web.whatsapp.com");
                } else {
                    self.store_query = String::from("chromium");
                    self.open(Kind::SoftwareHome);
                    super::widgets::notify("WhatsApp Web", "Install Chromium or Firefox in Software Home to open WhatsApp Web.");
                }
            }
            App::Games => {
                if let Some(bin) = ["/mnt/disk0p1/apps/games/hk-arcade.elf", "/mnt/disk0p1/apps/games/suika3-win64.exe", "/usr/games/gnome-mines"].iter().copied().find(|p| crate::fs::lookup(p).is_ok()) {
                    let _ = crate::process::spawn(bin, b"", 0);
                    super::widgets::notify("Games", "Launching game...");
                } else {
                    self.store_query = String::from("gnome-mines");
                    self.open(Kind::SoftwareHome);
                }
            }
            App::OpenOffice => {
                if let Some(bin) = ["/opt/openoffice4/program/swriter", "/home/user/.local/opt/openoffice4/program/swriter"].iter().copied().find(|p| crate::fs::lookup(p).is_ok()) {
                    let _ = crate::process::spawn(bin, b"", 0);
                    super::widgets::notify("OpenOffice", "Starting OpenOffice Writer...");
                } else {
                    self.open(Kind::Writer);
                    super::widgets::notify("HK Writer", "Opened built-in HK Writer (OpenOffice .debs are in dvd/OPENOFF.ZIP).");
                }
            }
        }
    }
    fn app_window(&self, app: App) -> Option<u32> {
        self.windows.iter().find(|w| matches!((&w.kind, app), (Kind::Terminal, App::Terminal) | (Kind::Settings { .. }, App::Settings) | (Kind::Files { .. }, App::Files))).map(|w| w.id)
    }
    /// Floating dock (centered pill) or the full Kinetic taskbar; both share these targets.
    fn taskbar_layout(&self) -> Vec<(R, Tb)> {
        let (w, h) = (self.w, self.h); let mut v = Vec::new();
        let mut items: Vec<(i32, Tb)> = Vec::new();
        for p in DOCK_PINS { items.push((48, Tb::Pin(p))); }
        for win in &self.windows { if !matches!(win.kind, Kind::Terminal | Kind::Settings { .. } | Kind::Files { .. } | Kind::SysInfo) { items.push((48, Tb::Win(win.id))); } }
        if appearance().dock {
            items.insert(0, (30, Tb::Overview)); for i in (0..hkos_kernel::workspaces::COUNT).rev() { items.insert(0, (30, Tb::Desk(i))); }
            items.insert(0, (44, Tb::Search)); items.insert(0, (44, Tb::Start));
            items.push((44, Tb::Net)); items.push((36, Tb::Bell)); items.push((104, Tb::Clock));
            let max = w - 40; while items.iter().map(|i| i.0 + 6).sum::<i32>() > max && items.len() > 6 { items.remove(items.len() - 3); }
            let total: i32 = items.iter().map(|i| i.0 + 6).sum::<i32>() + 14;
            let mut x = (w - total) / 2 + 10;
            for (iw, t) in items { v.push(((x, h - 52, iw, 40), t)); x += iw + 6; }
        } else {
            let (by, bh) = (h - 62, 48);
            v.push(((16, h - 66, 56, 56), Tb::Start));
            v.push(((84, by, 44, bh), Tb::Search));
            for i in 0..hkos_kernel::workspaces::COUNT { v.push(((136 + i as i32 * 34, by + 8, 30, bh - 16), Tb::Desk(i))); }
            v.push(((136 + WS as i32 * 34 + 4, by + 8, 32, bh - 16), Tb::Overview));
            let right_w = 36 + 36 + 140 + 40;
            let left_edge = 136 + WS as i32 * 34 + 4 + 32;
            let right_edge = w - 24 - right_w;
            let max = (right_edge - left_edge - 16).max(0); while items.iter().map(|i| i.0 + 8).sum::<i32>() > max && items.len() > 1 { items.pop(); }
            let total: i32 = items.iter().map(|i| i.0 + 8).sum::<i32>() - 8;
            let mut x = left_edge + 8 + (max - total).max(0) / 2;
            for (iw, t) in items { v.push(((x, by, iw, bh), t)); x += iw + 8; }
            let mut rx = w - 24 - right_w;
            for (iw, t) in [(36, Tb::Net), (36, Tb::Sound), (140, Tb::Clock), (40, Tb::Bell)] { v.push(((rx, by, iw, bh), t)); rx += iw; }
        }
        v
    }
    fn dock_rect(&self) -> R {
        if !appearance().dock { return (8, self.h - 68, self.w - 16, 60); }
        let l = self.taskbar_layout(); let (a, b) = (l.first().map(|r| r.0 .0).unwrap_or(0), l.last().map(|r| r.0 .0 + r.0 .2).unwrap_or(0));
        (a - 10, self.h - 58, b - a + 20, 52)
    }
    fn toggle_window(&mut self, id: u32) {
        let top = self.focused().map(|w| w.id) == Some(id);
        if top { if let Some(w) = self.windows.iter_mut().find(|w| w.id == id) { w.minimized = true; } } else { self.focus(id); }
    }
    fn smart_hub_rect(&self) -> R {
        let w=560.min(self.w-40);
        let h=(if w<440 {304}else{250}).min(self.h-TASKBAR_H-40);
        ((self.w - w) / 2, ((self.h - TASKBAR_H - h) / 2).max(24), w, h)
    }
    fn notif_drawer_rect(&self) -> R {
        let (w, h) = (340.min(self.w - 24), 400.min(self.h - TASKBAR_H - 24));
        (self.w - w - 16, self.h - TASKBAR_H - h - 12, w, h)
    }
    fn toggle_smart_hub(&mut self) {
        self.hub_focus=0;
        self.smart_hub_open = !self.smart_hub_open;
        self.smart_hub.open = self.smart_hub_open;
        if self.smart_hub_open {
            self.start_open = false;
            self.notif_open = false;
            self.smart_hub_query.clear();
        }
        self.dirty = true;
    }
    fn launch_hub_target(&mut self, target: &str) {
        self.smart_hub_open = false;
        self.smart_hub.open = false;
        match target {
            "app://software-home" => self.open(Kind::SoftwareHome),
            "app://youtube-player" => { self.media_player.restore_window(); self.open(Kind::MediaPlayer); }
            "app://support-us" => self.open(Kind::SupportUs),
            "app://explorer" => { let home = session_home(session_uid()); self.open_files(&home); }
            "app://browser" => self.launch(App::Browser),
            "app://ai-assistant" => self.open_text("AI Assistant", "Type ? <prompt> in Smart Hub (Super+Space).".into()),
            _ => self.open_text("Smart Hub", format!("Target: {}", target)),
        }
    }
    fn launch_hub_intent(&mut self, intent: hkos_kernel::smart_hub::HubIntent) {
        use hkos_kernel::smart_hub::HubIntent;
        self.smart_hub_open = false;
        self.smart_hub.open = false;
        match intent {
            HubIntent::LaunchApp(name) => {
                let low = name.to_ascii_lowercase();
                if low.contains("software") { self.open(Kind::SoftwareHome); }
                else if low.contains("youtube") || low.contains("media") { self.media_player.restore_window(); self.open(Kind::MediaPlayer); }
                else if low.contains("support") { self.open(Kind::SupportUs); }
                else if low.contains("explorer") || low.contains("files") { let home = session_home(session_uid()); self.open_files(&home); }
                else if low.contains("browser") { self.launch(App::Browser); }
                else if low.contains("network") { self.open_network(); }
                else if low.contains("terminal") { self.open(Kind::Terminal); }
                else if low.contains("settings") { self.launch(App::Settings); }
                else { self.open_text("Smart Hub", format!("Launching {}", name)); }
            }
            HubIntent::FindFile(path) => self.open_files(&path),
            HubIntent::OpenUrl(url) => self.open_text("Smart Hub - URL", url),
            HubIntent::WebSearch(q) => self.open_text("Smart Hub - Web Search", format!("Search query: {}", q)),
            HubIntent::AskAi(p) => self.open_text("AI Assistant", format!("Prompt: {}", p)),
            HubIntent::MessageContact { contact, text } => self.open_text("Smart Hub - Message", format!("To @{}: {}", contact, text)),
            HubIntent::QuickCalc(expr) => self.open_text("Quick Calc", format!("= {}", expr)),
        }
    }
    fn taskbar_act(&mut self, t: Tb) {
        match t {
            Tb::Start => { self.smart_hub_open = false; self.notif_open = false; if self.start_open { self.start_open = false; } else { self.open_start(); } }
            Tb::Search => self.toggle_smart_hub(),
            Tb::Desk(i) => self.switch_desk(i),
            Tb::Overview => self.toggle_overview(),
            Tb::Pin(app) => match self.app_window(app) { Some(id) => self.toggle_window(id), None => self.launch(app) },
            Tb::Win(id) => self.toggle_window(id),
            Tb::Net => self.launch(App::Network),
            Tb::Clock => { let mut a = appearance(); a.widgets = !a.widgets; apply_appearance(a, true); }
            Tb::Bell => { self.notif_open = !self.notif_open; self.start_open = false; self.smart_hub_open = false; self.dirty = true; }
            Tb::Sound => { self.open_text("Audio devices", super::sound::device_report()); super::sound::play(Sound::Notification); }
        }
    }
    fn lock(&mut self) {
        self.cancel_snip();
        self.explorer_ui = super::explorer_ui::ExplorerHost::new();
        self.file_clipboard = None; self.file_drag = None; self.desktop_entries.clear(); self.desktop_selected = None; self.desktop_folder.clear(); self.multi_icons.clear(); self.marquee = None; *TERM_SELECTION.lock() = None; TERM_CLIPBOARD.lock().clear();
        self.start_open = false; self.drag = None; self.context = None;
        let mut l = super::login::Login::new(); l.relock();
        crate::console::set_locked(true);
        crate::kprintln!("HKOS_LOGIN_LOCKED");
        self.login = Some(l);
    }
    fn reduced() -> bool { super::boot::REDUCED_MOTION.load(Ordering::Relaxed) }
    fn login_outcome(&mut self, o: super::login::Outcome) {
        use super::login::Outcome;
        match o {
            Outcome::Stay => {}
            Outcome::SignedIn => { let uid = self.login.as_ref().map_or(1000, |l| l.session_uid()); crate::console::set_locked(false); crate::console::start_session(uid, self.login.as_ref().is_some_and(|l| l.session_admin())); crate::drivers::pnp::enable_notifications(); super::sound::play(Sound::Login); super::widgets::notify("Signed in", "Session started on this computer."); self.can_lock = self.login.as_ref().is_some_and(|l| !matches!(l.mode, super::login::Mode::Live)); self.login = None; let prof = load_user_settings(uid); if prof.appearance.developer { self.open(Kind::Terminal); } self.init_desktop_folder(); let t = crate::time::uptime_ms(); for w in &mut self.windows { w.born = t; } self.restore_layout(); crate::net::load_settings(); crate::drivers::rtc::load_clock(); crate::sched::spawn_kernel("update-confirm", update_confirm, 0, 2); log_shell_layout(self.w, self.h); }
            Outcome::ToggleMotion => { let v = !super::boot::REDUCED_MOTION.fetch_xor(true, Ordering::SeqCst); crate::kprintln!("HKOS_REDUCED_MOTION {}", v); }
            Outcome::Power(op) => { let step = crate::acpi::clean(op); if let Some(l) = self.login.as_mut() { l.msg = String::from(hkos_kernel::power::refusal_text(step)); } }
        }
    }
    /// Something is moving on screen (needs frames even without input).
    fn animating(&self) -> bool {
        if Self::reduced() { return false; }
        let now = crate::time::uptime_ms();
        if let Some(l) = &self.login { return l.animating(false); }
        (self.start_open && now - self.start_at < 220) || self.windows.iter().any(|w| now - w.born < 260) || now.saturating_sub(self.press.0) < 260 || now.saturating_sub(self.desk_at) < 1000
    }
    fn open_icon(&mut self, i: Icon) {
        match i {
            Icon::Computer => self.open(Kind::ThisPc { selected: 0 }),
            Icon::Documents => { let docs = session_documents(session_uid()); self.open_files(&docs); }
            Icon::Network => self.open_network(),
            Icon::Terminal => self.open(Kind::Terminal),
            Icon::Install => self.launch(App::Install),
            Icon::Recycle => self.open_files("/trash"),
        }
    }

    fn window_at(&self, x: i32, y: i32) -> Option<usize> {
        self.windows.iter().rposition(|w| !w.minimized && x >= w.x && x < w.x + w.w && y >= w.y && y < w.y + w.h)
    }
    fn context_action(&mut self, a: ContextAction) {
        match a {
            ContextAction::Extract(p) => self.extract_archive(&p),
            ContextAction::Archive(p) => self.open_archive(&p),
            ContextAction::Open(p, dir) => if dir { self.open_files(&p); } else { self.view_file(&p); },
            ContextAction::Run(p) => { let u=session_uid(); let result=crate::fs::access(&p,u,u,5).map_err(|e| e.errno()).and_then(|_| crate::process::spawn(&p,b"",0)); if let Err(e)=result { self.open_text("Cannot run application",format!("{}: error {}",p,e)); } },
            ContextAction::Properties(p) => { let u = session_uid(); let body = crate::fs::stat_as(&p,u,u).unwrap_or_else(|e| format!("{:?}",e)); self.open_text("Properties",body); },
            ContextAction::Refresh(id,p) => { self.navigate(id,&p); self.refresh_desktop(); },
            ContextAction::Computer => self.open(Kind::ThisPc { selected: 0 }),
            ContextAction::SystemInfo => self.open(Kind::SysInfo),
            ContextAction::Network => self.open_network(),
            ContextAction::Transfers => {
                self.open_text("File transfers (live)", transfer_summary(session_uid()));
            },
            action @ (ContextAction::PauseTransfers | ContextAction::ResumeTransfers) => {
                let pause = matches!(action, ContextAction::PauseTransfers);
                let uid = session_uid();
                let mut slots = TRANSFERS.lock();
                for slot in slots.iter_mut().flatten() { if slot.uid == uid && slot.done.is_none() { slot.paused = pause; } }
            },
            ContextAction::CancelTransfers => {
                let uid = session_uid();
                { let mut slots = TRANSFERS.lock(); for slot in slots.iter_mut().flatten() { if slot.uid == uid && slot.done.is_none() { slot.cancel = true; } } }
                super::widgets::notify("File transfers", "Cancellation requested; completed copies are retained.");
            },
            ContextAction::SelectParent(id, path) => {
                let parent = path.trim_end_matches('/').rsplit_once('/').map(|(p,_)| if p.is_empty() { "/" } else { p }).unwrap_or("/");
                self.navigate(id, parent);
            },
            ContextAction::NetworkInfo => self.open_text("Network information", crate::net::info()),
            ContextAction::Duplicate(id, folder, src) => {
                self.start_transfer(id, folder, src, true);
            },
            ContextAction::MoveFile(_id, folder) => {
                if let Some((uid, src)) = self.file_clipboard.clone() {
                    if uid != session_uid() { self.file_clipboard = None; return; }
                    let dst = format!("{}/{}", folder.trim_end_matches('/'), src.rsplit('/').next().unwrap_or(""));
                    match crate::fs::rename_file_as(&src, &dst, uid, uid, true) {
                        Ok(()) => {
                            self.file_clipboard = None; self.cut_pending=false;
                            let parent=src.rsplit_once('/').map(|(p,_)|if p.is_empty(){"/"}else{p}).unwrap_or("/");
                            let refresh:Vec<_>=self.windows.iter().filter_map(|w| match &w.kind {
                                Kind::Files{path,..} if path==parent || path==&folder => Some((w.id,path.clone())),
                                _=>None,
                            }).collect();
                            for (win,path) in refresh {self.navigate(win,&path);}
                            self.refresh_desktop();
                            super::widgets::notify("Move complete",&dst);
                        },
                        Err(e) => self.open_text("Move failed", format!("{}\nDestination: {}\n{:?}. Check permissions and name conflicts. For another volume, copy first and verify before deleting the original.",src,dst,e)),
                    }
                }
            },
            ContextAction::Resolution => self.open_display(),
            ContextAction::Settings => self.open(Kind::Settings { row: 0 }),
            ContextAction::ChangeTheme => self.open(Kind::Settings { row: 11 }),
            ContextAction::Screenshot => self.screenshot(false),
            ContextAction::Snip => self.begin_snip(),
            ContextAction::ScreenRecord => self.screen_record_request(),
            ContextAction::ToggleProtected(id) => self.toggle_window_protected(id),
            ContextAction::Terminal => self.open(Kind::Terminal),
            ContextAction::ProcessManager => self.launch(App::TaskManager),
            ContextAction::Icon(i) => self.open_icon(i),
            ContextAction::NewWindow(id) => {
                if let Some(kind) = self.windows.iter().find(|w| w.id == id).map(|w| w.kind.clone()) {
                    self.open_new(kind);
                }
            },
            ContextAction::Close(id) => self.close(id),
            ContextAction::Minimize(id) => { if let Some(w) = self.windows.iter_mut().find(|w| w.id == id) { w.minimized = true; } },
            ContextAction::Copy(p) => { self.cut_pending=false; self.file_clipboard = Some((session_uid(), p)); },
            ContextAction::Paste(id, folder) => {
                if let Some((uid, src)) = self.file_clipboard.clone() {
                    if uid != session_uid() { self.file_clipboard = None; return; }
                    if self.cut_pending {
                        self.context_action(ContextAction::MoveFile(id,folder));
                    } else { self.start_transfer(id, folder, src, false); }
                }
            },
            ContextAction::NewFolder(id, folder) => {
                let uid = session_uid();
                let mut result = Err(crate::fs::FsError::Exists);
                for n in 1..=100 {
                    let name = if n == 1 { "New folder".to_string() } else { format!("New folder ({})", n) };
                    result = crate::fs::mkdir_as(&format!("{}/{}", folder.trim_end_matches('/'), name), uid, uid);
                    if !matches!(&result, Err(crate::fs::FsError::Exists)) { break; }
                }
                match result { Ok(()) => { self.navigate(id, &folder); self.refresh_desktop(); }, Err(e) => self.open_text("New folder failed", format!("{:?}", e)) }
            },
            ContextAction::Delete(id, folder, p, dir) => {
                let uid = session_uid();
                if !dir && folder!="/trash" {
                    if self.explorer_ui.recycle_vfs(uid,&folder,p.rsplit('/').next().unwrap_or("")) {
                        self.navigate(id,&folder);self.refresh_desktop();
                    } else {self.open_text("Cannot recycle",format!("{} could not be moved to the Recycle Bin. The original was kept.",p));}
                    return;
                }
                match crate::fs::remove_typed_as(&p, uid, uid, dir) { Ok(()) => { self.navigate(id, &folder); self.refresh_desktop(); }, Err(e) => self.open_text("Delete failed", format!("{}: {:?}", p, e)) }
            },
            ContextAction::DetachDrive(v) => {
                match crate::fs::foreign::unmount_secondary(&v) {
                    Ok(()) => super::widgets::notify("Volume detached", "Read-only volume disconnected. Restart to mount again."),
                    Err(e) => self.open_text("Cannot detach volume", format!("{:?}", e)),
                }
                self.dirty = true;
            },
            ContextAction::DriveInfo(i) => { if let Some(d) = crate::fs::foreign::drives().get(i) {
                let medium = match d.vol.medium {
                    hkos_kernel::drive_letters::MediumKind::Optical => "Optical disc",
                    hkos_kernel::drive_letters::MediumKind::Removable => "Removable",
                    hkos_kernel::drive_letters::MediumKind::Network => "Network",
                    hkos_kernel::drive_letters::MediumKind::Fixed => "Fixed disk",
                    hkos_kernel::drive_letters::MediumKind::Unknown => "Unknown",
                };
                let mut body = format!("Drive: {}\nFilesystem: {}\nMedium: {}\nCapacity: {}\nAccess: {}\nPath: {}\n", d.letter.unwrap_or('-'),d.vol.fs,medium,hkos_kernel::drive_letters::bytes_text(d.vol.sectors.saturating_mul(512)),crate::fs::foreign::access_label(&d.vol),d.vol.path.as_deref().unwrap_or("Unavailable"));
                body += &format!("Copy destination: {}\nStructural maximum file size: {}\n", if d.vol.accepts_copy() { "Enabled (RAM destination staging; lazy HKFS2 copy sources read in bounded chunks)" } else { "Disabled" }, d.vol.max_file_bytes().map(hkos_kernel::drive_letters::bytes_text).unwrap_or_else(|| "Not reported".into()));
                if d.vol.disk != usize::MAX && !d.vol.writable {
                    body += "Write protection: enabled. Changes to this volume are not supported. Copy files to a writable HKOS drive to edit them.\n";
                }
                if let Some((u,t)) = (d.vol.disk == usize::MAX).then(|| crate::fs::persist::usage()).flatten() { body += &format!("Used: {}\nFree: {}\nTotal: {}\n",hkos_kernel::drive_letters::bytes_text(u.saturating_mul(4096)),hkos_kernel::drive_letters::bytes_text(t.saturating_sub(u).saturating_mul(4096)),hkos_kernel::drive_letters::bytes_text(t.saturating_mul(4096))); } else if let Some((u,t)) = crate::fs::foreign::usage(d.vol.disk,d.vol.part) { body += &format!("Used: {}\nUnallocated estimate: {}\nData capacity: {}\nAllocation measured at mount (includes allocated metadata; reserved space may not be user-available)\n",hkos_kernel::drive_letters::bytes_text(u),hkos_kernel::drive_letters::bytes_text(t.saturating_sub(u)),hkos_kernel::drive_letters::bytes_text(t)); } else { body += "Free space: not reported\n"; }
                if d.vol.fs.starts_with("HKFS2 extended") { body += "HKFS2 extended revision: experimental versioned header, compatibility feature masks, in-memory extent allocator and checksummed extent-page and internal tree-node codecs (read-only selected-path lookup and budgeted whole-tree audit via stable block reader; copy-on-write replacement planning from verified free blocks; experimental alternate-header publication through a flush-capable block interface; read-only dual-header recovery selection with whole-tree audits; experimental retired allocation metadata reclamation planning and ordered publication; no mounted disk I/O, automatic repair or full filesystem ownership validation). Unknown incompatible features are rejected; unknown read-only features prohibit future write access. No mount, formatting, encryption or writes enabled. Older experimental signatures are preserved.\n"; }
                if d.vol.fs.starts_with("HKFS2") && !d.vol.fs.starts_with("HKFS2 extended") { body += "HKFS2 v1: 128 GiB policy cap removed; structural ceiling just under 16 TiB (large-volume runtime qualification pending). Page-based format initialization and copy-on-write bitmap snapshots and full-byte allocation skipping; cached free-space accounting; on-demand bitmap cache (32 clean pages; dirty pages retained until commit); journal budget preflight and early allocation checks; protected storage pools are not enabled. Full-volume encryption is not enabled.\n"; }
                if d.vol.fs == "HKFS2 (detached)" { body += "Logically detached by administrator. Restart to mount again. This is not physical device eject.\n"; } else if d.vol.fs.starts_with("HKFS2 (") || d.vol.fs.starts_with("HKOSDATA (") {
                    body += "HKOS partition detected but not mounted. Clean read-only import refused (invalid, dirty, inaccessible or exceeds import limits). No formatting or journal replay was attempted.\n";
                }
                if d.vol.fs == "HKFS2" && d.vol.disk != usize::MAX { body += "Secondary HKFS2: retained read-only mount with on-demand reads of public ordinary files; private files, links and hidden entries excluded. Folder listings revalidate existing entries against disk metadata; new entries require remount. No journal replay or writes.\n"; }
                if d.vol.fs == "RAM" { body += "Changes are volatile; no persistent HKFS2 volume is mounted.\n"; body += &format!("{}\n", crate::fs::persist::STATUS.lock().clone()); }
                if d.vol.fs.starts_with("ISO9660") {
                    if d.vol.path.is_some() {
                        body += "ISO 9660 optical image with Joliet and/or Rock Ridge metadata when present. Read-only; nested folders and files are streamed from the disc in bounded chunks (multi-extent files included).\n";
                    } else {
                        body += "ISO 9660 volume descriptor was detected but the directory tree could not be validated; nothing was mounted and no files were exposed.\n";
                    }
                }
                if d.vol.fs == "XFS" { body += "XFS superblock allocation estimate; lazy counters and pending journal updates may make it stale. Not verified writable free space.\n"; }
                if d.vol.fs == "Btrfs" { body += "Btrfs counters are logical superblock usage, not physical or writable free space. Chunk reservations and redundancy can reduce available capacity.\n"; }
                if d.vol.disk != usize::MAX && d.vol.path.is_some() && !d.vol.writable && d.vol.fs != "HKFS2" && !d.vol.fs.starts_with("ISO9660") { body += "
Imported read-only snapshot, not a live filesystem. Some files may be omitted by reader limits. Supported FAT12/16/32 folder refresh checks current disk metadata for imported entries; newly added entries require remount. Supported FAT12/16/32 previews, ordinary file-handle reads and copies to writable drives read current disk contents (bounded chunks; destination quota applies). Writes remain disabled.
"; }
                if matches!(d.vol.fs.as_str(), "FAT12" | "FAT16") && !d.vol.writable { body += "Native legacy FAT engine: experimental offline short-name file and directory mutations, including directory rename. Live writes and Explorer editing are disabled pending recovery and interoperability validation.\n"; }
                if d.vol.fs == "FAT32" && !d.vol.writable { body += "Experimental FAT32 engine includes bounded offset writes and short-name rename. Explorer editing and rename remain disabled on this volume.\n"; }
                self.open_text("Drive properties",body);
            } }
        }
    }
    fn right_click(&mut self, x: i32, y: i32) {
        self.start_open = false; self.context = None; self.drag = None; self.file_drag = None;
        let mut items = Vec::new();
        if let Some((_,Tb::Win(id))) = self.taskbar_layout().into_iter().find(|(r,t)| matches!(t,Tb::Win(_)) && inside(*r,x,y)) { items.push(("New window",ContextAction::NewWindow(id))); items.push(("Close window",ContextAction::Close(id))); items.push(("Process Manager",ContextAction::ProcessManager)); } else if let Some(i) = self.window_at(x,y) {
            let w = &self.windows[i]; let id = w.id; let ry = y-w.y;
            if let Kind::Win32 { pid, hwnd } = w.kind { if ry >= TITLE_H { crate::win_user::right_click(pid,hwnd,x-w.x-2,ry-TITLE_H); return; } }
            match &w.kind {
                Kind::Files { path, entries, selected } => {
                    if let Some(row) = self.explorer_ui.primary_hit(x-w.x-2,ry-TITLE_H,w.w-4,w.h-TITLE_H-2,*selected,entries) { if row > 0 { let (name,dir,_) = &entries[row-1]; let p = format!("{}/{}",path.trim_end_matches('/'),name); items.push(("Open",ContextAction::Open(p.clone(),*dir))); if !*dir && crate::windows::archive_target(&p,session_uid()).is_some(){items.push(("Open with WinRAR",ContextAction::Archive(p.clone())));items.push(("Extract to new folder",ContextAction::Extract(p.clone())));} if !*dir { items.push(("Run application",ContextAction::Run(p.clone()))); } items.push((if *dir { "Copy folder" } else { "Copy file" },ContextAction::Copy(p.clone()))); if !crate::fs::lookup(path).is_ok_and(|n| n.readonly) && !crate::fs::lookup(&p).is_ok_and(|n| n.readonly) { items.push((if *dir { "Duplicate folder" } else { "Duplicate file" },ContextAction::Duplicate(id,path.clone(),p.clone()))); items.push(("Delete",ContextAction::Delete(id,path.clone(),p.clone(),*dir))); } if *dir && self.file_clipboard.as_ref().is_some_and(|(u,_)| *u == session_uid()) { items.push(("Paste into folder",ContextAction::Paste(id,p.clone()))); } items.push(("Properties",ContextAction::Properties(p))); } }
                    if !crate::fs::lookup(path).is_ok_and(|n| n.readonly) { if self.file_clipboard.as_ref().is_some_and(|(u,_)| *u == session_uid()) { items.push(("Paste",ContextAction::Paste(id,path.clone()))); items.push(("Move copied file here",ContextAction::MoveFile(id,path.clone()))); } items.push(("New folder",ContextAction::NewFolder(id,path.clone()))); } items.push(("Refresh",ContextAction::Refresh(id,path.clone()))); items.push(("Folder properties",ContextAction::Properties(path.clone()))); if path.starts_with('/') && path != "/" { items.push(("Parent folder",ContextAction::SelectParent(id,path.clone()))); } items.push(("File transfers",ContextAction::Transfers)); items.push(("Pause my transfers",ContextAction::PauseTransfers)); items.push(("Resume my transfers",ContextAction::ResumeTransfers)); items.push(("Cancel my transfers",ContextAction::CancelTransfers));
                }
                Kind::ThisPc { selected } => { if ry >= TITLE_H+PC_TOP && ry < w.h-30 { let row = ((ry-TITLE_H-PC_TOP)/PC_ROW) as usize + drive_first(*selected,crate::fs::foreign::drives().len(),w.h); if let Some(d) = crate::fs::foreign::drives().get(row) { if let Some(p) = &d.vol.path { items.push(("Open drive",ContextAction::Open(p.clone(),true))); if d.vol.writable && self.file_clipboard.as_ref().is_some_and(|(u,_)| *u == session_uid()) { items.push(("Paste into drive",ContextAction::Paste(0,p.clone()))); } } items.push(("Drive properties",ContextAction::DriveInfo(row))); if d.vol.disk != usize::MAX && d.vol.fs == "HKFS2" && d.vol.path.is_some() && !d.vol.writable && crate::process::SESSION_ADMIN.load(Ordering::SeqCst) { items.push(("Detach volume",ContextAction::DetachDrive(d.vol.clone()))); } } } }
                _ => {}
            }
            items.push((if w.protected { "Allow capture" } else { "Protect from capture" }, ContextAction::ToggleProtected(id)));
            items.push(("Minimize",ContextAction::Minimize(id)));
            items.push(("Close window",ContextAction::Close(id)));
        } else {
            if let Some(i) = desktop_icons().iter().copied().find(|&i| { let (a,b)=icon_pos(i,self.w,self.h); inside((a,b,72,76),x,y) }) { items.push(("Open",ContextAction::Icon(i))); }
            if !self.desktop_folder.is_empty() {
                if let Some(i) = self.desktop_hit(x,y) { if let Some(p) = self.desktop_item(i) {
                    let dir = self.desktop_entries[i].1; self.desktop_selected = Some(i);
                    items.push(("Open item",ContextAction::Open(p.clone(),dir))); if !dir && crate::windows::archive_target(&p,session_uid()).is_some(){items.push(("Open with WinRAR",ContextAction::Archive(p.clone())));items.push(("Extract to new folder",ContextAction::Extract(p.clone())));} items.push(("Copy",ContextAction::Copy(p.clone())));
                    if dir && self.file_clipboard.as_ref().is_some_and(|(u,_)| *u == session_uid()) { items.push(("Paste into folder",ContextAction::Paste(0,p.clone()))); }
                    items.push(("Delete item",ContextAction::Delete(0,self.desktop_folder.clone(),p,dir)));
                } }
                if self.file_clipboard.as_ref().is_some_and(|(u,_)| *u == session_uid()) { items.push(("Paste to desktop",ContextAction::Paste(0,self.desktop_folder.clone()))); }
                items.push(("New desktop folder",ContextAction::NewFolder(0,self.desktop_folder.clone())));
                items.push(("Open Desktop folder",ContextAction::Open(self.desktop_folder.clone(),true)));
                items.push(("Refresh desktop",ContextAction::Refresh(0,self.desktop_folder.clone())));
            }
            items.push(("Take screenshot (PrtSc)",ContextAction::Screenshot)); items.push(("Capture region (Win+Shift+S)",ContextAction::Snip)); items.push(("Screen recorder (no encoder)",ContextAction::ScreenRecord)); items.push(("Change theme",ContextAction::ChangeTheme)); items.push(("Set resolution",ContextAction::Resolution)); items.push(("My Computer",ContextAction::Computer)); items.push(("Computer properties",ContextAction::SystemInfo)); items.push(("Network settings",ContextAction::Network)); items.push(("Network information",ContextAction::NetworkInfo)); items.push(("Terminal",ContextAction::Terminal)); items.push(("Process Manager",ContextAction::ProcessManager)); items.push(("Settings",ContextAction::Settings));
        }
        let (mx, my, mw, _mh, row_h) = hkos_kernel::win32_gui::menus::clamp_context_menu_rect(x, y, items.len(), self.w, self.h, TASKBAR_H, 240);
        self.context = Some(ContextMenu { x: mx, y: my, w: mw, row_h, selected: 0, items }); self.dirty = true;
    }
    fn click(&mut self, x: i32, y: i32) {
        if let Some(m) = self.context.take() { self.dirty = true; if inside((m.x,m.y+6,m.w,m.items.len() as i32*m.row_h),x,y) { let i=((y-m.y-6)/m.row_h) as usize; self.context_action(m.items[i].1.clone()); } return; }
        let now = crate::time::uptime_ms();
        let double = now - self.last_click.0 < 500 && (x - self.last_click.1).abs() < 6 && (y - self.last_click.2).abs() < 6;
        self.last_click = (if double { 0 } else { now }, x, y);
        self.press = (now, x, y);
        // Smart Hub overlay: click pinned action or close on outside click.
        if self.smart_hub_open {
            let panel=self.smart_hub_rect();
            if inside(panel, x, y) {
                self.hub_focus=0;
                let actions = self.smart_hub.pinned_actions();
                let mut picked = None;
                for (i,act) in actions.iter().enumerate(){
                    if inside(hkos_kernel::smart_hub::pinned_rect(panel,i),x,y){picked=Some(act.target);break}
                }
                if let Some(target) = picked { self.launch_hub_target(target); }
                self.dirty = true;
                return;
            }
            self.smart_hub_open = false;
            self.smart_hub.open = false;
            if self.taskbar_layout().iter().any(|(r, t)| matches!(t, Tb::Search) && inside(*r, x, y)) { return; }
        }
        // Notifications drawer: DND toggle, Clear All, mark read, or close on outside click.
        if self.notif_open {
            let (nx, ny, nw, _nh) = self.notif_drawer_rect();
            if inside(self.notif_drawer_rect(), x, y) {
                if inside((nx + nw - 178, ny + 14, 82, 28), x, y) { self.notif_center.toggle_dnd(); }
                else if inside((nx + nw - 90, ny + 14, 76, 28), x, y) { self.notif_center.clear_all(); }
                else {
                    let ids: Vec<u64> = self.notif_center.items().iter().rev().map(|n| n.id).collect();
                    for (i, nid) in ids.into_iter().enumerate() {
                        let iy = ny + 58 + i as i32 * 64;
                        if inside((nx + 12, iy, nw - 24, 56), x, y) { self.notif_center.mark_read(nid); break; }
                    }
                }
                self.dirty = true;
                return;
            }
            self.notif_open = false;
            if self.taskbar_layout().iter().any(|(r, t)| matches!(t, Tb::Bell) && inside(*r, x, y)) { return; }
        }
        // Start menu: item, or close on any outside click.
        if self.start_open {
            if inside(self.start_menu_rect(), x, y) { if let Some((_, a)) = self.start_layout().into_iter().find(|(r, _)| inside(*r, x, y)) { self.start_act(a); } return; }
            self.start_open = false;
            if self.taskbar_layout().iter().any(|(r, t)| matches!(t, Tb::Start | Tb::Search) && inside(*r, x, y)) { return; } // clicking Start again just closes it
        }
        if let Some((_, t)) = self.taskbar_layout().into_iter().find(|(r, _)| inside(*r, x, y)) { self.taskbar_act(t); return; }
        if y >= self.h - TASKBAR_H && inside(self.dock_rect(), x, y) { return; }
        if let Some(i) = self.window_at(x, y) {
            let id = self.windows[i].id; self.focus(id);
            let w = self.windows.last_mut().unwrap();
            let (rx, ry) = (x - w.x, y - w.y);
            if ry < TITLE_H {
                let bx = w.w - 35;
                if rx >= bx { self.close(id); return; }
                if rx >= bx - 28 { if let Some(r) = w.restore.take() { (w.x, w.y, w.w, w.h) = r; } else { w.restore = Some((w.x, w.y, w.w, w.h)); w.x = 0; w.y = 0; w.w = self.w; w.h = self.h - TASKBAR_H; } return; }
                if rx >= bx - 56 { w.minimized = true; return; }
                if double { if let Some(r) = w.restore.take() { (w.x, w.y, w.w, w.h) = r; } else { w.restore = Some((w.x, w.y, w.w, w.h)); w.x = 0; w.y = 0; w.w = self.w; w.h = self.h - TASKBAR_H; } return; }
                self.drag = Some((id, rx, ry));
                return;
            }
            if matches!(w.kind, Kind::Terminal) && ry >= TITLE_H + 6 && ry < TITLE_H + 32 && rx >= 12 {
                let offset = rx - 12;
                if offset % 76 < 70 { match offset / 76 {
                    0 => term_font(-2), 1 => term_font(2),
                    2 => { TERM_LIGHT.fetch_xor(1, Ordering::Relaxed); },
                    3 => { TERM_SCROLL.store(0, Ordering::Relaxed); },
                    4 => { let _ = crate::console::stop_foreground(); }, 5 => { let _ = crate::console::suspend_native_foreground(); }, 6 => { self.open(Kind::TaskMgr { selected: 0, jobs: false, job: None, confirm: None }); tm_sample(); }, _ => {}
                } }
                self.dirty = true; return;
            }
            if let Kind::Win32 { pid, hwnd } = w.kind { crate::win_user::click(pid, hwnd, rx - 2, ry - TITLE_H); return; }
            if let Kind::Wayland { conn_id, surface_id } = w.kind {
                crate::wayland_srv::send_pointer_motion(conn_id, surface_id, rx - 2, ry - TITLE_H);
                crate::wayland_srv::send_pointer_button(conn_id, surface_id, 0x110, true);
                return;
            }
            if let Kind::X11 { conn_id, window_id } = w.kind {
                crate::x11_srv::send_pointer_button(conn_id, window_id, 1, true, rx - 2, ry - TITLE_H - 2);
                return;
            }
            if let Kind::Network { form } = &mut w.kind {
                use hkos_kernel::netcfg::{is_text, FIELDS, F_SAVE};
                for i in 0..FIELDS {
                    let top = net_row_y(TITLE_H, i);
                    if ry >= top && ry < top + NET_ROW_H && form.enabled(i) {
                        form.sel = i;
                        if i == F_SAVE { network_save(form); } else if !is_text(i) { form.toggle(); }
                    }
                }
                return;
            }
            if matches!(w.kind, Kind::Programs) { super::programs::click(rx - 2, ry - TITLE_H, w.w - 4, w.h - TITLE_H - 2); return; }
        if matches!(w.kind, Kind::Devices) { super::devices::click(rx - 2, ry - TITLE_H, w.w - 4, w.h - TITLE_H - 2); return; }
            if matches!(w.kind, Kind::SupportUs) {
                let row = ry - TITLE_H - 162;
                if rx >= 20 && rx < w.w - 20 && row >= 0 && row % 72 < 64 {
                    if let Some(method) = hkos_kernel::notifications::support_us_page().methods.get((row / 72) as usize) {
                        let _ = self.wm.copy_text(w.id, method.address, crate::time::uptime_ms());
                        *TERM_CLIPBOARD.lock() = method.address.as_bytes().to_vec();
                        super::widgets::notify(method.label, "Copied to clipboard");
                    }
                }
                return;
            }
            if matches!(w.kind, Kind::SoftwareHome) {
                let items = self.software_store.browse(None, false, &self.store_query);
                let total_h = items.len() as i32 * 72 + 12;
                let ih = w.h - TITLE_H - 2;
                let max_scroll = (total_h - (ih - 86)).max(0);
                let sy_off = w.scroll.clamp(0, max_scroll);
                let offset = ry - TITLE_H - 86 + sy_off;
                if ry >= TITLE_H + 86 && offset >= 0 && (14..48).contains(&(offset%72))
                    && (w.w-132..w.w-36).contains(&rx) {
                    if let Some(item) = items.get((offset/72) as usize) {
                        if item.source == hkos_kernel::software_home::StoreSource::LinuxRepo {
                            let name = item.id.rsplit('/').next().unwrap_or("").split('_').next().unwrap_or("").trim_end_matches(".deb");
                            if super::programs::find_available(name) { self.open(Kind::Programs); }
                            else { super::widgets::notify("Programs", "Finish the current operation or review first."); }
                            self.dirty = true;
                        }
                    }
                }
                return;
            }
            if matches!(w.kind, Kind::MediaPlayer) {
                let by = TITLE_H + 176;
                if ry >= by && ry < by + 34 {
                    if rx >= 20 && rx < 116 { self.media_player.play(); }
                    else if rx >= 126 && rx < 222 { self.media_player.pause(); }
                    else if rx >= 232 && rx < 396 { self.media_player.minimize_to_tray(); w.minimized = true; }
                    self.dirty = true;
                }
                return;
            }
            if let Kind::Photos { files, idx } = &mut w.kind {
                let by = TITLE_H + 18;
                let mut next_path: Option<String> = None;
                if ry >= by && ry < by + 30 && !files.is_empty() {
                    if rx >= 20 && rx < 100 { *idx = idx.saturating_sub(1); next_path = files.get(*idx).cloned(); }
                    else if rx >= 110 && rx < 190 { *idx = (*idx + 1).min(files.len() - 1); next_path = files.get(*idx).cloned(); }
                    self.dirty = true;
                }
                if let Some(p) = next_path { self.load_photo(&p); }
                return;
            }
            if matches!(w.kind, Kind::Paint) {
                let palette = [0x0F172A, 0xEF4444, 0xF97316, 0xEAB308, 0x22C55E, 0x0EA5E9, 0x8B5CF6, 0xFFFFFF];
                if ry >= TITLE_H + 12 && ry < TITLE_H + 38 {
                    for (ci, &col) in palette.iter().enumerate() {
                        let cx = 20 + ci as i32 * 30;
                        if rx >= cx && rx < cx + 24 { self.daily.paint_color = col; self.dirty = true; return; }
                    }
                    if rx >= 270 && rx < 340 { self.daily.paint_buf.fill(0xFFFFFF); self.dirty = true; return; }
                    if rx >= 350 && rx < 440 {
                        let _ = crate::fs::mkdir("/home/user/Pictures");
                        if self.daily.paint_buf.len() >= 400 * 280 {
                            let (pw, ph) = (400u32, 280u32);
                            let px_bytes = pw * ph * 4;
                            let file_sz = 54 + px_bytes;
                            let mut bmp = Vec::with_capacity(file_sz as usize);
                            bmp.extend_from_slice(b"BM");
                            bmp.extend_from_slice(&file_sz.to_le_bytes());
                            bmp.extend_from_slice(&0u32.to_le_bytes());
                            bmp.extend_from_slice(&54u32.to_le_bytes());
                            bmp.extend_from_slice(&40u32.to_le_bytes());
                            bmp.extend_from_slice(&pw.to_le_bytes());
                            bmp.extend_from_slice(&(-(ph as i32)).to_le_bytes());
                            bmp.extend_from_slice(&1u16.to_le_bytes());
                            bmp.extend_from_slice(&32u16.to_le_bytes());
                            bmp.extend_from_slice(&0u32.to_le_bytes());
                            bmp.extend_from_slice(&px_bytes.to_le_bytes());
                            bmp.extend_from_slice(&[0u8; 16]);
                            for &c in &self.daily.paint_buf[..400 * 280] {
                                bmp.extend_from_slice(&[c as u8, (c >> 8) as u8, (c >> 16) as u8, 255]);
                            }
                            if let Ok(f) = crate::fs::open("/home/user/Pictures/drawing.bmp", crate::fs::O_WRITE | crate::fs::O_CREATE | crate::fs::O_TRUNC) {
                                let _ = f.write(&bmp);
                                super::widgets::notify("Paint", "Saved /home/user/Pictures/drawing.bmp");
                            }
                        }
                        return;
                    }
                }
                let cx = rx - 20;
                let cy = ry - (TITLE_H + 48);
                if cx >= 0 && cx < 400 && cy >= 0 && cy < 280 {
                    let r = self.daily.paint_size;
                    for dy in -r..=r {
                        for dx in -r..=r {
                            let px = cx + dx; let py = cy + dy;
                            if px >= 0 && px < 400 && py >= 0 && py < 280 {
                                self.daily.paint_buf[py as usize * 400 + px as usize] = self.daily.paint_color;
                            }
                        }
                    }
                    self.dirty = true;
                }
                return;
            }
            if matches!(w.kind, Kind::Writer) {
                if ry >= TITLE_H + 12 && ry < TITLE_H + 40 {
                    if rx >= 20 && rx < 100 {
                        let _ = crate::fs::mkdir("/home/user/Documents");
                        if let Ok(f) = crate::fs::open("/home/user/Documents/document.txt", crate::fs::O_WRITE | crate::fs::O_CREATE | crate::fs::O_TRUNC) {
                            let _ = f.write(self.daily.writer_doc.as_str().as_bytes());
                            super::widgets::notify("HK Writer", "Saved /home/user/Documents/document.txt");
                        }
                    } else if rx >= 110 && rx < 180 {
                        let _ = self.daily.writer_doc.undo();
                    } else if rx >= 190 && rx < 260 {
                        let _ = self.daily.writer_doc.redo();
                    }
                    self.dirty = true;
                }
                return;
            }
            if let Kind::Calendar { year, month, day } = &mut w.kind {
                if ry >= TITLE_H + 12 && ry < TITLE_H + 40 {
                    if rx >= 20 && rx < 120 {
                        let ics = hkos_kernel::calendar_sync::export_ics(&self.daily.calendar.events);
                        let _ = crate::fs::mkdir("/home/user/Documents");
                        if let Ok(f) = crate::fs::open("/home/user/Documents/calendar.ics", crate::fs::O_WRITE | crate::fs::O_CREATE | crate::fs::O_TRUNC) {
                            let _ = f.write(ics.as_bytes());
                            super::widgets::notify("Calendar", "Exported /home/user/Documents/calendar.ics");
                        }
                    } else if rx >= 130 && rx < 250 {
                        if let Ok(b) = crate::fs::read_all("/home/user/Documents/calendar.ics") {
                            let n = self.daily.calendar.merge_ics(&String::from_utf8_lossy(&b), "ICS Import");
                            super::widgets::notify("Calendar", &format!("Imported {} event(s).", n));
                        } else {
                            let sample = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:hkos-gcal-demo\r\nDTSTART:20261225T150000Z\r\nDTEND:20261225T160000Z\r\nSUMMARY:Google Calendar Sync Ready\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
                            let n = self.daily.calendar.merge_ics(sample, "Google Calendar");
                            super::widgets::notify("Google Calendar", &format!("Synced {} event(s). Place .ics at /home/user/Documents/calendar.ics.", n));
                        }
                    } else if rx >= 260 && rx < 360 {
                        let sum = if self.daily.calendar_input.trim().is_empty() { String::from("New Event") } else { core::mem::take(&mut self.daily.calendar_input) };
                        let uid = format!("hkos-{:04}{:02}{:02}-{}", *year, *month, *day, self.daily.calendar.events.len());
                        self.daily.calendar.add_event(hkos_kernel::calendar_sync::CalendarEvent { uid, summary: sum, year: *year, month: *month, day: *day, start_hm: String::from("10:00"), end_hm: String::from("11:00"), source: String::from("Local") });
                    }
                    self.dirty = true;
                    return;
                }
                let gx = 20; let gy = TITLE_H + 54;
                if rx >= gx && rx < gx + 7 * 44 && ry >= gy && ry < gy + 5 * 36 {
                    let col = (rx - gx) / 44;
                    let row = (ry - gy) / 36;
                    let d_num = (row * 7 + col + 1) as u8;
                    if d_num >= 1 && d_num <= 31 { *day = d_num; self.dirty = true; }
                }
                return;
            }
            if matches!(w.kind, Kind::Meetings) {
                let urls = [
                    ("Jitsi Meet", "https://meet.jit.si/"),
                    ("Google Meet", "https://meet.google.com/"),
                    ("Zoom Web", "https://app.zoom.us/wc"),
                    ("Teams Web", "https://teams.microsoft.com/"),
                ];
                for (i, (label, url)) in urls.iter().enumerate() {
                    let by = TITLE_H + 64 + i as i32 * 44;
                    if ry >= by && ry < by + 34 && rx >= 20 && rx < 240 {
                        if let Some(bin) = ["/usr/lib/chromium/chromium", "/usr/bin/chromium", "/home/user/.local/usr/lib/chromium/chromium", "/usr/bin/firefox-esr"].iter().copied().find(|p| crate::fs::lookup(p).is_ok()) {
                            let args = format!("--no-sandbox --disable-gpu --disable-dev-shm-usage {}", url);
                            let _ = crate::process::spawn(bin, args.as_bytes(), 0);
                            super::widgets::notify(label, &format!("Opening {}", url));
                        } else {
                            self.store_query = String::from("chromium");
                            self.open(Kind::SoftwareHome);
                            super::widgets::notify(label, "Install Chromium or Firefox in Software Home to join online meetings.");
                        }
                        return;
                    }
                }
                return;
            }
            if let Kind::TaskMgr { selected, jobs, job, confirm } = &mut w.kind {
                if confirm.is_some() {
                    let y = ry - (w.h - TM_FOOT);
                    if y >= 40 && y < 68 { if rx >= 18 && rx < 114 { tm_confirm(confirm.take()); } else if rx >= 122 && rx < 218 { *confirm = None; } }
                    return;
                }
                if ry >= TITLE_H + 44 && ry < TITLE_H + 66 && rx >= 18 && rx < 198 { *jobs = rx >= 108; return; }
                if *jobs {
                    let y = ry - (w.h - TM_FOOT);
                    if y >= 42 && y < 70 {
                        let x = rx - 18;
                        if let Some(t) = job.as_ref() { if x >= 0 && x < 96 { tm_token_action(t, 19); } else if x >= 104 && x < 200 { tm_token_action(t, 18); } else if x >= 208 && x < 344 { *confirm = Some(t.clone()); } }
                    } else if ry >= TITLE_H + TM_TOP && ry < w.h - TM_FOOT {
                        let rows = tm_jobs(); let row = ((ry - TITLE_H - TM_TOP) / TM_ROW) as usize + tm_job_first(&rows, job.as_ref().map(|t| t.key()), w.h - TITLE_H - 2);
                        if let Some((k, _)) = rows.iter().nth(row) { *job = tm_request(*k); }
                    }
                    return;
                }
                if ry >= w.h - TM_FOOT {
                    let y = ry - (w.h - TM_FOOT);
                    if y >= 8 && y < 36 && rx >= w.w - 150 { tm_end(*selected); }
                    else if y >= 42 && y < 70 {
                        let x = rx - 18;
                        if x >= 0 && x < 96 { tm_group_action(*selected, 19); }
                        else if x >= 104 && x < 200 { tm_group_action(*selected, 18); }
                        else if x >= 208 && x < 344 { if let Some(p) = crate::process::get(*selected) { *confirm = tm_request((p.pipeline_owner.load(Ordering::Acquire), p.pipeline_group.load(Ordering::Acquire))); } }
                    }
                    return;
                }
                let row = (ry - TITLE_H - TM_TOP) / TM_ROW;
                if ry >= TITLE_H + TM_TOP && ry < w.h - TM_FOOT {
                    let state = TM.lock();
                    let first = tm_process_first(&state.rows, *selected, w.h - TITLE_H - 2);
                    if let Some(r) = state.rows.get(first + row as usize) { *selected = r.pid; }
                }
                return;
            }
            if let Kind::ThisPc { selected } = &mut w.kind {
                let drives = crate::fs::foreign::drives();
                let row = (ry - TITLE_H - PC_TOP) / PC_ROW + drive_first(*selected, drives.len(), w.h) as i32;
                if ry >= TITLE_H + PC_TOP && ry < w.h-30 && (row as usize) < drives.len() {
                    *selected = row as usize;
                    if double { if let Some(path) = drives[row as usize].vol.path.clone() { self.navigate(id, &path); } else { super::widgets::notify("Drive not mounted", "Disk detected. Check drive properties and Installer; back up before formatting."); } }
                }
                return;
            }
            if matches!(w.kind, Kind::ControlGallery) {
                self.gallery.on_click(x, y, session_uid(), &mut self.notif_center);
                return;
            }
            if matches!(w.kind, Kind::Accessibility) {
                let row = ((ry - TITLE_H - super::a11y_ui::A11Y_ROW_TOP) / super::a11y_ui::A11Y_ROW_STEP) as usize;
                if ry >= TITLE_H + super::a11y_ui::A11Y_ROW_TOP && row < super::a11y_ui::A11Y_ROWS {
                    let hints = self.a11y.activate_row(row, self.h);
                    self.apply_a11y_hints(hints);
                }
                return;
            }
            if matches!(w.kind, Kind::SmartExplorer) {
                let (wx, wy, ww) = (w.x + 2, w.y + TITLE_H, w.w - 4);
                self.sync_wm_bridge();
                let uid = session_uid();
                let home = session_home(uid);
                self.smart_ui.on_click(x, y, wx, wy, ww, uid, &home, &self.wm.registry);
                self.apply_smart_actions();
                return;
            }
            if let Kind::Settings { row } = &mut w.kind {
                let sry = ry + w.scroll;
                let mut open_gallery = false;
                let mut open_a11y = false;
                for i in 0..SETTINGS_ROWS {
                    let top = settings_row_y(TITLE_H, i) - 6;
                    if sry >= top && sry < top + settings_row_h(i) {
                        *row = i;
                        let (sx, sw) = (2 + 22, w.w - 4 - 44);
                        if i == 15 { open_gallery = true; }
                        else if i == 16 { open_a11y = true; }
                        else if i == 12 {
                            let frac = ((rx - sx) * 3 / sw.max(1)).clamp(0, 2);
                            settings_preview_action(frac as u8);
                        } else if i >= 3 { adjust_setting(i, 1, None); }
                        else if sry >= top + 26 { adjust_setting(i, 0, Some(((rx - sx) * 1000 / sw.max(1)).clamp(0, 1000))); }
                    }
                }
                if open_gallery { self.open(Kind::ControlGallery); }
                if open_a11y { self.open(Kind::Accessibility); }
                return;
            }
            if let Kind::Files { entries, selected, path } = &mut w.kind {
                let (px,py,iw,ih) = (rx-2,ry-TITLE_H,w.w-4,w.h-TITLE_H-2);
                if let Some(pill) = self.explorer_ui.pill_hit(px, py, iw) {
                    match pill {
                        0 => self.explorer_ui.toggle_view_mode(),
                        1 => {
                            let sec = session_documents(session_uid());
                            let sec_e = explorer_entries(&sec).unwrap_or_default();
                            self.explorer_ui.show_disks = false;
                            self.explorer_ui.toggle_dual_pane(&sec, sec_e);
                        }
                        2 => self.explorer_ui.show_transfers = !self.explorer_ui.show_transfers,
                        3 => {
                            self.explorer_ui.show_disks = false;
                            self.explorer_ui.show_preview = !self.explorer_ui.show_preview;
                            if self.explorer_ui.show_preview && *selected > 0 {
                                if let Some((nm, dir, _)) = entries.get(*selected - 1) {
                                    let full = if path == "/" { format!("/{}", nm) } else { format!("{}/{}", path, nm) };
                                    self.explorer_ui.load_preview(&full, *dir);
                                }
                            }
                        }
                        4 => self.explorer_ui.show_disks = !self.explorer_ui.show_disks,
                        5 => self.explorer_ui.cycle_persona(),
                        _ => {}
                    }
                    return;
                }
                if let Some(tab_idx) = self.explorer_ui.tab_hit(px, py, iw) {
                    if self.explorer_ui.view.switch_tab(tab_idx) {
                        if let Some(target) = self.explorer_ui.view.tabs().iter().find(|t| t.tab_id == tab_idx).map(|t| t.address.clone()) {
                            self.navigate(id, &target);
                        }
                    }
                    return;
                }
                if self.explorer_ui.search_box_hit(px, py, iw) {
                    self.explorer_ui.search_active = !self.explorer_ui.search_active;
                    return;
                }
                if let Some(target) = self.explorer_ui.breadcrumb_hit(px, py, iw, path) {
                    self.explorer_ui.search_active = false;
                    self.navigate(id, &target);
                    return;
                }
                if let Some(target) = self.explorer_ui.shortcut_hit(px, py, iw) {
                    self.explorer_ui.search_active = false;
                    self.explorer_ui.show_disks = false;
                    crate::kprintln!("HKOS_EXPLORER_SHORTCUT target={}", target);
                    self.navigate(id, target);
                    return;
                }
                if let Some(index)=self.explorer_ui.volume_hit(px,py,iw,ih) {
                    let id=w.id;
                    if let Some(d)=crate::fs::foreign::drives().get(index) {
                        if let Some(target)=d.vol.path.as_deref() {
                            self.explorer_ui.show_disks=false;
                            self.navigate(id,target);
                        } else {
                            super::widgets::notify("Volume not mounted","Open My Computer to inspect this drive. No files were changed.");
                        }
                    }
                    return;
                }
                if let Some(row)=self.explorer_ui.primary_hit(px,py,iw,ih,*selected,entries) {
                    if row <= entries.len() {
                        *selected = row;
                        if row > 0 {
                            let (nm, dir, _) = &entries[row - 1];
                            let full = if path == "/" { format!("/{}", nm) } else { format!("{}/{}", path, nm) };
                            if self.explorer_ui.show_preview { self.explorer_ui.load_preview(&full, *dir); }
                            if self.explorer_ui.show_properties { self.explorer_ui.load_properties(&full, *dir); }
                        }
                        if !double && row > 0 { self.file_drag = Some((format!("{}/{}",path.trim_end_matches('/'),entries[row-1].0),x,y)); }
                        if double {
                            let path = path.clone();
                            if row == 0 { let parent = match path.rfind('/') { Some(0) | None => "/".to_string(), Some(i) => path[..i].to_string() }; self.navigate(id, &parent); }
                            else { let (name, dir, _) = entries[row as usize - 1].clone(); let full = if path == "/" { format!("/{}", name) } else { format!("{}/{}", path, name) };
                                if dir { self.navigate(id, &full); } else { self.view_file(&full); } }
                        }
                    }
                }
            }
            return;
        }
        // Widgets: quick controls toggle settings; collapse/reveal; the Drives panel opens My Computer.
        use super::widgets::Hit;
        match super::widgets::hit(x, y, self.w, self.h, TASKBAR_H) {
            Some(Hit::Quick(i)) => { if i == 5 { self.launch(App::Network); } else { adjust_setting([3, 6, 4, 7, 8][i], 1, None); settings_preview_action(1); } return; }
            Some(Hit::ClearNotes) => { super::widgets::clear_notes(); return; }
            Some(Hit::Collapse) | Some(Hit::Reveal) => { let mut a = appearance(); a.widgets = !a.widgets; apply_appearance(a, true); return; }
            Some(Hit::Panel(_)) => return,
            None => {}
        }
        // Desktop icons.
        self.selected_icon = None; self.multi_icons.clear(); self.desktop_selected = None;
        if let Some(i) = self.desktop_hit(x,y) { if let Some(p) = self.desktop_item(i) {
            self.desktop_selected = Some(i);
            if double { if self.desktop_entries[i].1 { self.open_files(&p); } else { self.view_file(&p); } }
            else { self.file_drag = Some((p,x,y)); }
            return;
        } }
        for &i in desktop_icons() {
            let (ix, iy) = icon_pos(i, self.w, self.h);
            if x >= ix && x < ix + 72 && y >= iy && y < iy + 76 { self.selected_icon = Some(i); if double { self.open_icon(i); } return; }
        }
        self.marquee = Some((x,y));
    }
    fn init_desktop_folder(&mut self) {
        let uid = session_uid();
        let home = session_home(uid);
        self.desktop_folder.clear();
        if crate::fs::lookup(&home).is_ok() {
            for sub in ["Documents", "Downloads", "Pictures"] {
                let dir = format!("{}/{}", home, sub);
                if crate::fs::lookup(&dir).is_err() { let _ = crate::fs::mkdir_as_mode(&dir, uid, uid, 0o700); }
            }
            let path = format!("{}/Desktop", home);
            if crate::fs::lookup(&path).is_err() { let _ = crate::fs::mkdir_as_mode(&path, uid, uid, 0o700); }
            if crate::fs::list_as(&path, uid, uid).is_ok() { self.desktop_folder = path; }
        }
        self.refresh_desktop();
    }
    fn refresh_desktop(&mut self) {
        self.desktop_entries = if self.desktop_folder.is_empty() { Vec::new() } else { explorer_entries(&self.desktop_folder).unwrap_or_default() };
        self.desktop_selected = None; self.dirty = true;
    }
    fn desktop_hit(&self, x: i32, y: i32) -> Option<usize> {
        self.desktop_entries.iter().enumerate().find(|(i, _)| desktop_item_rect(*i, self.w, self.h).is_some_and(|r| inside(r,x,y))).map(|(i,_)| i)
    }
    fn desktop_item(&self, i: usize) -> Option<String> { self.desktop_entries.get(i).map(|e| format!("{}/{}", self.desktop_folder, e.0)) }
    fn drop_folder(&self, x: i32, y: i32) -> Option<(u32,String)> {
        if y >= self.h - TASKBAR_H || self.start_open || self.context.is_some() { return None; }
        if let Some(i) = self.window_at(x,y) {
            let w = &self.windows[i]; let ry = y-w.y;
            if ry < TITLE_H { return None; }
            match &w.kind {
                Kind::Files { path, entries, selected } => {
                    if let Some(row)=self.explorer_ui.volume_hit(x-w.x-2,ry-TITLE_H,w.w-4,w.h-TITLE_H-2) {
                        return crate::fs::foreign::drives().get(row).and_then(|d|d.vol.path.clone()).map(|p|(0,p));
                    }
                    if self.explorer_ui.show_disks {return None;}
                    let folder = match self.explorer_ui.primary_hit(x-w.x-2,ry-TITLE_H,w.w-4,w.h-TITLE_H-2,*selected,entries) {
                        Some(row) if row > 0 && entries[row-1].1 => format!("{}/{}",path.trim_end_matches('/'),entries[row-1].0),
                        _ => path.clone(),
                    }; Some((w.id,folder))
                }
                Kind::ThisPc { selected } if ry >= TITLE_H+PC_TOP && ry < w.h-30 => {
                    let drives = crate::fs::foreign::drives(); let row = ((ry-TITLE_H-PC_TOP)/PC_ROW) as usize + drive_first(*selected,drives.len(),w.h);
                    drives.get(row).and_then(|d| d.vol.path.clone()).map(|p| (0,p))
                }
                _ => None,
            }
        } else if !self.desktop_folder.is_empty() {
            if let Some(i) = self.desktop_hit(x,y) { if self.desktop_entries[i].1 { return self.desktop_item(i).map(|p| (0,p)); } }
            if desktop_icons().iter().any(|&i| { let (a,b)=icon_pos(i,self.w,self.h); inside((a,b,72,76),x,y) }) || super::widgets::hit(x,y,self.w,self.h,TASKBAR_H).is_some() { return None; }
            Some((0,self.desktop_folder.clone()))
        } else { None }
    }
    fn start_transfer(&mut self, window: u32, folder: String, src: String, duplicate: bool) {
        let uid = session_uid();
        if folder.is_empty() || crate::fs::access(&folder,uid,uid,3).is_err() || !crate::fs::lookup(&folder).is_ok_and(|n| n.is_dir() && !n.readonly) {
            self.open_text("Copy failed", "Destination is not a writable folder.".into()); return;
        }
        let duplicate = duplicate || src.rsplit_once('/').is_some_and(|(parent,_)| parent == folder.trim_end_matches('/'));
        if queue_transfer(Transfer { uid, window, folder, src, duplicate }) {
            super::widgets::notify("File transfer", "Copy started in background.");
        } else { self.open_text("Transfer unavailable", "Transfer queue full or worker allocation failed. Try again later.".into()); }
    }
    fn poll_transfers(&mut self) {
        if self.login.is_some() { return; }
        let uid = session_uid();
        loop {
            let done = {
                let mut slots = TRANSFERS.lock();
                let Some(i) = slots.iter().position(|s| s.as_ref().and_then(|s|s.done.as_ref()).is_some()) else { break; };
                slots[i].take().and_then(|s|s.done)
            };
            if let Some(d) = done {
                if d.uid != uid { continue; }
                match d.result {
                    Ok(()) => {
                        let ids: Vec<u32> = self.windows.iter().filter(|w| matches!(&w.kind, Kind::Files { path, .. } if path==&d.folder)).map(|w| w.id).collect();
                        for id in ids { self.navigate(id,&d.folder); }
                        self.refresh_desktop();
                        super::widgets::notify("File transfer", "Copy completed.");
                    }
                    Err(crate::fs::FsError::Exists) => self.open_text("Copy stopped",format!("An item with that name already exists in {}. Choose another folder or rename the item. Existing files were kept.",d.folder)),
                    Err(e) => self.open_text("Copy failed",format!("Destination: {}\nReason: {:?}\nCheck available space, write access and whether both drives are still connected.",d.folder,e)),
                }
                self.dirty=true;
            }
        }
    }
    fn navigate(&mut self, id: u32, path: &str) {
        let entries = match explorer_entries(path) { Ok(v) => v, Err(e) => { self.open_text("Cannot open folder", format!("{}: {:?}", path, e)); return; } };
        if let Some(w) = self.windows.iter_mut().find(|w| w.id == id) { w.kind = Kind::Files { path: path.to_string(), entries, selected: 0 }; w.title = format!("Files - {}", path); }
    }
    fn launch_detected_executable(&mut self, path: &str, fmt: hkos_kernel::compat_diag::DetectedFormat, uid: u32) {
        let file_name = path.rsplit('/').next().unwrap_or(path);
        let result = crate::fs::access(path, uid, uid, 5)
            .map_err(|e| e.errno())
            .and_then(|_| crate::process::spawn(path, b"", 0));
        match result {
            Ok(pid) => {
                super::widgets::notify(
                    "Application started",
                    &format!("{} ({}) running as PID {}.", file_name, fmt.label(), pid),
                );
            }
            Err(e) => {
                super::sound::play(Sound::Error);
                self.open_text(
                    "Cannot run application",
                    format!(
                        "Detected format: {}\nPath: {}\n\nFailed to launch as user {}: error {}.",
                        fmt.label(),
                        path,
                        uid,
                        e
                    ),
                );
                super::widgets::notify(
                    "Cannot run application",
                    &format!("{} ({}) failed: error {}.", file_name, fmt.label(), e),
                );
            }
        }
    }
    fn open_deb_in_software_home(&mut self, path: &str, size_bytes: usize) {
        let file_name = path.rsplit('/').next().unwrap_or(path);
        if !self.software_store.browse(None, false, "").iter().any(|l| l.id == path) {
            self.software_store.add_listing(hkos_kernel::software_home::StoreListing {
                id: String::from(path),
                name: String::from(file_name),
                version: String::from("local .deb"),
                source: hkos_kernel::software_home::StoreSource::LinuxRepo,
                price: hkos_kernel::software_home::PriceModel::Free,
                size_kb: (size_bytes as u64 / 1024).max(1),
                category: String::from("Debian Package"),
            });
        }
        self.store_query = String::from(file_name);
        self.open(Kind::SoftwareHome);
        super::widgets::notify(
            "Debian package (.deb)",
            &format!("Find the repository package for {} in Software Home.", file_name),
        );
    }
    fn open_compat_diagnostic_notice(&mut self, path: &str, fmt: hkos_kernel::compat_diag::DetectedFormat) {
        use hkos_kernel::compat_diag::{CompatDiagnostic, DetectedFormat, FailureKind, Severity};
        let (detail, remediation) = match fmt {
            DetectedFormat::MSI_OLE2 => (
                "Windows Installer package (MSI / OLE2 compound file) cannot be executed directly.",
                "Requires Windows Installer (msiexec) and OLE2 structured-storage extraction support.",
            ),
            DetectedFormat::MSIX_ZIP => (
                "Windows App Package or ZIP archive (MSIX/ZIP) cannot be executed directly.",
                "Requires MSIX/APPX package installer support, or extract with a ZIP archive tool if it is a standard archive.",
            ),
            DetectedFormat::RPM => (
                "Red Hat / Fedora RPM package cannot be executed directly.",
                "Requires RPM package manager (rpm/dnf) and CPIO payload support; HKOS currently supports Debian (.deb) packages via Software Home and hk.",
            ),
            DetectedFormat::AppImage => (
                "Linux AppImage bundle cannot be executed directly.",
                "Requires FUSE / SquashFS userspace mount support (or --appimage-extract) to unpack and run the bundled application.",
            ),
            DetectedFormat::PE_CLR => (
                ".NET / CLR managed Windows executable (PE/CLR) cannot be executed directly.",
                "Requires a .NET / CLR managed runtime (Mono or .NET Runtime) in addition to Win32 PE loading.",
            ),
            _ => (
                "Unsupported binary or package format cannot be executed directly.",
                "Install or enable the required runtime/installer support for this format.",
            ),
        };
        let diag = CompatDiagnostic::new(FailureKind::MissingRuntime, Severity::Warning, fmt.label(), detail)
            .with_remediation(remediation);
        let file_name = path.rsplit('/').next().unwrap_or(path);
        let body = format!(
            "File: {}\nDetected format: {}\nDiagnostic: {} ({:?})\n\n{}\n\nRequired runtime / installer support:\n{}",
            path,
            diag.component,
            diag.kind.as_str(),
            diag.severity,
            diag.detail,
            diag.remediation.as_deref().unwrap_or("No remediation available.")
        );
        self.open_text(&format!("Compatibility Notice - {}", file_name), body);
        super::widgets::notify("Compatibility notice", &format!("{}: {}", file_name, diag.component));
    }
    fn extract_archive(&mut self,path:&str){
        let uid=session_uid();
        let Some(exe)=crate::windows::archive_target(path,uid) else{return};
        if self.extractions.len()>=8 {
            self.open_text("Extraction busy",String::from("Wait for a running extraction to finish."));return
        }
        let Some((parent,leaf))=path.rsplit_once('/') else{return};
        if path.contains(['*','?',':']) || crate::fs::access(path,uid,uid,4).is_err(){
            self.open_text("Cannot read archive",String::from(path));return
        }
        let base=leaf.rsplit_once('.').map_or(leaf,|v|v.0);
        let base=if matches!(base,""|"."|".."){"Archive"}else{base};
        // Reserve a private destination atomically. Never merge with an existing directory.
        let mut destination=None;
        for n in 1..=100 {
            let folder=if n==1{format!("{}/{}",parent,base)}else{format!("{}/{} ({})",parent,base,n)};
            match crate::fs::mkdir_as_mode(&folder,uid,uid,0o700){
                Ok(())=>{destination=Some(folder);break}
                Err(crate::fs::FsError::Exists)=>continue,
                Err(_)=>break
            }
        }
        let Some(folder)=destination else{
            self.open_text("Cannot extract",String::from("Cannot create a new folder next to this archive."));return
        };
        let args=format!("x -cfg- -inul -o- -y {} {}",crate::windows::archive_args(path),
            crate::windows::archive_args(&format!("{}/",folder)));
        match crate::process::spawn(exe,args.as_bytes(),0){
            Ok(pid)=>{
                if let Some(process)=crate::process::get(pid){
                    self.extractions.push((process,folder));
                    super::widgets::notify("Extracting archive",leaf);
                }else{
                    self.refresh_desktop();
                    self.open_text("Check extraction result",folder);
                }
            }
            Err(code)=>{
                let _=crate::fs::remove_typed_as(&folder,uid,uid,true);
                self.open_text("Cannot start WinRAR",format!("Launch error {}",code));
            }
        }
    }

    fn poll_extractions(&mut self){
        for i in (0..self.extractions.len()).rev(){
            let code=match *self.extractions[i].0.state.lock(){
                crate::process::PState::Running=>continue,
                crate::process::PState::Exited(code)=>code,
            };
            let (process,folder)=self.extractions.swap_remove(i);
            if process.uid!=session_uid(){continue}
            self.refresh_desktop();
            let parent=folder.rsplit_once('/').map_or("/",|v|if v.0.is_empty(){"/"}else{v.0});
            let ids:Vec<u32>=self.windows.iter().filter(|w|matches!(&w.kind,Kind::Files{path,..} if path==parent)).map(|w|w.id).collect();
            for id in ids{self.navigate(id,parent)}
            if code==0 {
                super::widgets::notify("Archive extracted",&folder);
                self.open_files(&folder);
            }else{
                self.open_text("Extraction incomplete",format!("WinRAR exited with code {}. Files already extracted remain in {}.",code,folder));
            }
            self.dirty=true;
        }
    }
    fn open_archive(&mut self,path:&str){
        let uid=session_uid();
        let Some(exe)=crate::windows::archive_target(path,uid) else{
            self.open_text("Cannot open archive",String::from("WinRAR is unavailable for this account."));return
        };
        let args=crate::windows::archive_args(path);
        let result=crate::fs::access(path,uid,uid,4).map_err(|e|e.errno())
            .and_then(|_|crate::process::spawn(exe,args.as_bytes(),0));
        if let Err(e)=result{self.open_text("Cannot open archive",format!("{} (error {})",path,e));}
    }
    fn view_file(&mut self, path: &str) {
        let uid = session_uid();
        let result = crate::fs::open_as(path, 0, uid, uid).and_then(|f| {
            match crate::fs::foreign::preview(path, 16385) {
                Some(r) => r.map_err(|_| crate::fs::FsError::Io),
                None => f.read(16385),
            }
        });
        let data = match result { Ok(v) => v, Err(e) => { self.open_text("Cannot open file", format!("{}: {:?}", path, e)); return; } };
        let truncated = data.len() > 16384;
        if crate::windows::registered_archive(path,uid){self.open_archive(path);return}
        let slice = &data[..data.len().min(16384)];
        let fmt = hkos_kernel::compat_diag::detect_format(slice);
        match fmt {
            hkos_kernel::compat_diag::DetectedFormat::PE32
            | hkos_kernel::compat_diag::DetectedFormat::PE32Plus
            | hkos_kernel::compat_diag::DetectedFormat::ELF64
            | hkos_kernel::compat_diag::DetectedFormat::ELF32 => {
                self.launch_detected_executable(path, fmt, uid);
                return;
            }
            hkos_kernel::compat_diag::DetectedFormat::DEB_AR => {
                self.open_deb_in_software_home(path, data.len());
                return;
            }
            hkos_kernel::compat_diag::DetectedFormat::MSI_OLE2
            | hkos_kernel::compat_diag::DetectedFormat::MSIX_ZIP
            | hkos_kernel::compat_diag::DetectedFormat::RPM
            | hkos_kernel::compat_diag::DetectedFormat::AppImage
            | hkos_kernel::compat_diag::DetectedFormat::PE_CLR => {
                self.open_compat_diagnostic_notice(path, fmt);
                return;
            }
            _ => {}
        }
        let mut body = if slice.iter().take(512).all(|&b| b == b'\n' || b == b'\t' || (0x20..0x7f).contains(&b)) { String::from_utf8_lossy(slice).into_owned() }
            else { format!("{} is a binary file.\nPreview limited to 16 KiB. Run supported programs from the Terminal.", path) };
        if truncated { body.push_str("\n\n[Quick preview truncated at 16 KiB — open in Terminal for full file]"); }
        self.open_text(path, body);
    }

    fn cancel_snip(&mut self) {
        self.snip = None;
        self.snip_anchor = None;
        self.capture_pending = None;
        self.dirty = true;
    }

    fn begin_snip(&mut self) {
        if self.login.is_some() || self.display.is_some() { return; }
        if self.fullscreen_client().is_some() {
            super::widgets::notify("Capture region", "Leave exclusive fullscreen to select a region.");
            return;
        }
        self.context = None;
        self.start_open = false;
        self.super_alone = false;
        self.marquee = None;
        self.file_drag = None;
        self.drag = None;
        self.cancel_snip();
        self.snip = Some((self.w/4, self.h/4, (self.w/2).max(1), (self.h/2).max(1)));
    }

    fn snip_key(&mut self, ev: KeyEvent) {
        let Some((x,y,w,h)) = self.snip else { return };
        if !ev.pressed { return; }
        let step = if ev.ctrl { 1 } else { 8 };
        let (dx,dy) = match ev.key {
            Key::Escape => { self.cancel_snip(); return; }
            Key::Enter => {
                self.capture_pending = self.snip.take();
                self.snip_anchor = None;
                self.dirty = true;
                return;
            }
            Key::Left => (-step,0), Key::Right => (step,0),
            Key::Up => (0,-step), Key::Down => (0,step),
            _ => return,
        };
        self.snip = Some(if ev.shift {
            (x,y,(w+dx).clamp(1,self.w-x),(h+dy).clamp(1,self.h-y))
        } else {
            ((x+dx).clamp(0,self.w-w),(y+dy).clamp(0,self.h-h),w,h)
        });
        self.dirty = true;
    }

    fn snip_frame(&mut self) {
        if self.login.is_some() || self.display.is_some() { self.cancel_snip(); return; }
        // Capture from a freshly drawn scene, before the outline and cursor.
        if let Some(rect) = self.capture_pending.take() { self.save_capture(rect, "region"); }
        let Some((x,y,w,h)) = self.snip else { return };
        let c = &mut self.canvas;
        for (xx,yy,ww,hh) in [(0,0,self.w,y),(0,y+h,self.w,self.h-y-h),
                               (0,y,x,h),(x+w,y,self.w-x-w,h)] {
            if ww > 0 && hh > 0 { c.fill_rounded(xx,yy,ww,hh,[0;4],0,130); }
        }
        for (offset, color) in [(1,0),(0,0xffffff)] {
            c.fill(x-offset,y-offset,w+2*offset,1,color);
            c.fill(x-offset,y+h-1+offset,w+2*offset,1,color);
            c.fill(x-offset,y-offset,1,h+2*offset,color);
            c.fill(x+w-1+offset,y-offset,1,h+2*offset,color);
        }
        let hint = format!("{} x {}    Drag to select    Arrows move    Shift+arrows resize    Enter save    Esc cancel",w,h);
        let top = if y >= 44 {y-42} else {(y+h+4).min((self.h-40).max(0))};
        c.fill_rounded(6,top,self.w-12,36,[8;4],0,235);
        tx::draw_fit(c,16,top+8,&hint,Face::Semibold,14,0xffffff,self.w-32);
    }

    fn toggle_window_protected(&mut self, id: u32) {
        let Some(w) = self.windows.iter_mut().find(|w| w.id == id) else { return; };
        w.protected = !w.protected;
        let state = w.protected;
        let title = w.title.clone();
        let priv_mode = if state {
            hkos_kernel::compositor::ThumbnailPrivacy::Protected
        } else {
            hkos_kernel::compositor::ThumbnailPrivacy::Allowed
        };
        let _ = self.thumbs.set_privacy(id, priv_mode);
        let now = crate::time::uptime_ms();
        let msg = if state {
            format!("{} is protected from screenshots and thumbnails.", title)
        } else {
            format!("{} allows screenshot capture.", title)
        };
        self.notif_center.push_with_options("capture-privacy", "Capture privacy", &msg, hkos_kernel::notifications::NotifPriority::Info, now, Some(3500), None);
        super::widgets::notify("Capture privacy", &msg);
        crate::kprintln!("HKOS_WINDOW_PROTECTED id={} protected={}", id, state);
        self.dirty = true;
    }

    fn screen_record_request(&mut self) {
        let caps = hkos_kernel::compositor::ScreenRecorderCaps::probe();
        if caps.try_start().is_err() {
            let now = crate::time::uptime_ms();
            let reason = caps.reason();
            self.notif_center.push_with_options(
                "screen-recorder",
                "Screen recording unavailable",
                reason,
                hkos_kernel::notifications::NotifPriority::Warning,
                now,
                Some(4500),
                None,
            );
            super::widgets::notify("Screen recording unavailable", reason);
            crate::kprintln!("HKOS_SCREEN_RECORD_UNAVAILABLE reason=no_video_encoder");
            self.dirty = true;
        }
    }

    fn screenshot(&mut self, window: bool) {
        let rect = if window { match self.focused() { Some(v) => (v.x,v.y,v.w,v.h), None => return } }
                   else { (0,0,self.w,self.h) };
        self.save_capture(rect, if window { "window" } else { "fullscreen" });
    }

    fn save_capture(&mut self, (x,y,w,h): R, mode: &str) {
        use hkos_kernel::compositor::{
            capture_canvas_rgb, map_capture_rect_to_output, CaptureCaller, CaptureSurfaceRect,
            CaptureTarget, ClientAbi, RectI32, RectU32,
        };
        let uid = session_uid();
        let now = crate::time::uptime_ms();
        let caller = CaptureCaller { client_id: uid, abi: ClientAbi::Native, is_compositor_shell: true, is_root: uid == 0, has_capture_grant: true };
        let logical_rect = RectI32::new(x, y, w.max(0), h.max(0));
        let primary = self.topology.primary_output();
        let phys_rect = if let Some(out) = primary {
            match map_capture_rect_to_output(out, logical_rect) {
                Some(r) => r,
                None => return,
            }
        } else {
            let x0 = x.max(0).min(self.w) as u32;
            let y0 = y.max(0).min(self.h) as u32;
            let x1 = x.saturating_add(w).max(0).min(self.w) as u32;
            let y1 = y.saturating_add(h).max(0).min(self.h) as u32;
            if x1 <= x0 || y1 <= y0 { return; }
            RectU32::new(x0, y0, x1 - x0, y1 - y0)
        };
        let mut surfaces: Vec<CaptureSurfaceRect> = Vec::new();
        if self.login.is_some() {
            surfaces.push(CaptureSurfaceRect {
                rect: RectI32::new(0, 0, self.w, self.h),
                target: CaptureTarget { owner_client_id: uid, abi: ClientAbi::Native, protected: true, private_capture_blocked: true, privacy_opt_out: true },
            });
        }
        for win in &self.windows {
            if win.minimized { continue; }
            let abi = match win.kind {
                Kind::Win32 { .. } => ClientAbi::Win32,
                Kind::Wayland { .. } => ClientAbi::LinuxWayland,
                Kind::X11 { .. } => ClientAbi::LinuxX11,
                _ => ClientAbi::Native,
            };
            surfaces.push(CaptureSurfaceRect {
                rect: RectI32::new(win.x, win.y, win.w, win.h),
                target: CaptureTarget {
                    owner_client_id: uid,
                    abi,
                    protected: win.protected,
                    private_capture_blocked: win.protected,
                    privacy_opt_out: win.protected,
                },
            });
        }
        let (_, pal) = active_theme();
        let rgb_of = |c: u32| [(c >> 16) as u8, (c >> 8) as u8, c as u8];
        let Some(cap) = capture_canvas_rgb(
            self.canvas.w,
            self.canvas.h,
            &self.canvas.buf,
            phys_rect,
            &caller,
            &surfaces,
            primary,
            rgb_of(pal.surface),
            rgb_of(pal.control_bg()),
        ) else {
            super::widgets::notify("Screenshot failed", "Could not allocate capture buffer.");
            return;
        };
        let x0 = phys_rect.x as usize;
        let y0 = phys_rect.y as usize;
        let pics = format!("{}/Pictures", session_home(uid));
        if crate::fs::lookup(&pics).is_err() { let _ = crate::fs::mkdir_as_mode(&pics, uid, uid, 0o700); }
        let path = format!("{}/screenshot-{}.ppm", pics, now);
        let result = crate::fs::open_as_mode(&path, crate::fs::O_WRITE | crate::fs::O_CREATE | crate::fs::O_EXCL, uid, uid, 0o600);
        let Ok(file) = result else { super::widgets::notify("Screenshot failed", "Cannot create screenshot in Pictures."); return; };
        let header = format!("P6\n{} {}\n255\n", cap.width, cap.height);
        let mut total_bytes = header.len();
        let stride = cap.width * 3;
        let mut ok = file.write(header.as_bytes()).ok() == Some(header.len());
        if ok {
            for row in cap.rgb.chunks_exact(stride) {
                if file.write(row).ok() != Some(row.len()) { ok = false; break; }
                total_bytes += row.len();
            }
        }
        drop(file);
        if ok && mode == "region" {
            ok = crate::fs::lookup(&path).is_ok_and(|node| node.size() == total_bytes)
                && crate::fs::open_as_mode(&path,0,uid,uid,0)
                    .and_then(|f| f.read(header.len())).is_ok_and(|b| b == header.as_bytes());
        }
        if !ok {
            let _ = crate::fs::remove_as(&path, uid, uid);
            super::widgets::notify("Screenshot failed", "Could not write complete image.");
        } else {
            let mut clip_ok = false;
            if let Some(png_bytes) = hkos_kernel::png::encode_rgb(cap.width, cap.height, &cap.rgb) {
                if let Some(serial) = self.wm.copy_image_png(0, &png_bytes, now) {
                    clip_ok = self.wm.paste_image_png(now).is_some_and(|rb| {
                        rb == png_bytes && hkos_kernel::png::inspect_png(&rb) == Some((cap.width, cap.height, 2))
                    });
                    crate::kprintln!(
                        "HKOS_CLIPBOARD_IMAGE_COPIED serial={} bytes={} dims={}x{} readback_ok={}",
                        serial, png_bytes.len(), cap.width, cap.height, clip_ok
                    );
                }
            }
            let suffix = if cap.redacted_surfaces > 0 {
                " (protected content redacted)"
            } else if crate::fs::persist::mounted() {
                ""
            } else {
                " (RAM)"
            };
            let msg = format!("{}{}{}", path, suffix, if clip_ok { " + clipboard" } else { "" });
            self.notif_center.push_with_options("screenshot", "Screenshot saved", &msg, hkos_kernel::notifications::NotifPriority::Info, now, Some(4500), None);
            super::widgets::notify("Screenshot saved", &msg);
            crate::kprintln!(
                "HKOS_SCREENSHOT_SAVED path={} bytes={} mode={} rect={},{},{},{} redacted={}",
                path, total_bytes, mode, x0, y0, cap.width, cap.height, cap.redacted_surfaces
            );
            crate::kprintln!("HKOS_SCREEN_RECORD_UNAVAILABLE reason=no_video_encoder");
        }
        self.dirty = true;
    }
    fn key(&mut self, ev: KeyEvent) {
        if ev.pressed && ev.ctrl && ev.alt && ev.shift && ev.key == Key::End {
            self.start_act(StartAct::Shutdown);
            return;
        }
        self.mouse_mods = 4 * ev.shift as usize + 8 * ev.alt as usize + 16 * ev.ctrl as usize;
        if self.display.is_some() { if ev.pressed { self.display_key(ev.key); } return; }
        if ev.pressed && !ev.super_key && ev.key != Key::Super && !self.start_open && !self.smart_hub_open && self.focused().is_some_and(|w| matches!(w.kind, Kind::Writer)) {
            match ev.key {
                Key::Char(c) if ev.ctrl && matches!(c, b'z' | b'Z') => { let _ = self.daily.writer_doc.undo(); }
                Key::Char(c) if ev.ctrl && matches!(c, b'y' | b'Y') => { let _ = self.daily.writer_doc.redo(); }
                Key::Char(c) if !ev.ctrl && !ev.alt && (c as char).is_ascii() => {
                    let pos = self.daily.writer_doc.len();
                    let s = [c];
                    if let Ok(st) = core::str::from_utf8(&s) { let _ = self.daily.writer_doc.insert(pos, st); }
                }
                Key::Enter => { let pos = self.daily.writer_doc.len(); let _ = self.daily.writer_doc.insert(pos, "\n"); }
                Key::Backspace => {
                    let len = self.daily.writer_doc.len();
                    if len > 0 { let _ = self.daily.writer_doc.delete(len - 1, 1); }
                }
                _ => {}
            }
            self.dirty = true;
            return;
        }
        if ev.pressed && !ev.super_key && ev.key != Key::Super && !self.start_open && !self.smart_hub_open && self.focused().is_some_and(|w| matches!(w.kind, Kind::Calendar { .. })) {
            match ev.key {
                Key::Char(c) if !ev.ctrl && !ev.alt && (c as char).is_ascii() => {
                    if self.daily.calendar_input.len() < 64 { self.daily.calendar_input.push(c as char); }
                }
                Key::Backspace => { self.daily.calendar_input.pop(); }
                Key::Enter => {
                    if let Some(Kind::Calendar { year, month, day }) = self.focused().map(|w| &w.kind) {
                        let (y, m, d) = (*year, *month, *day);
                        let sum = if self.daily.calendar_input.trim().is_empty() { String::from("New Event") } else { core::mem::take(&mut self.daily.calendar_input) };
                        let uid = format!("hkos-{:04}{:02}{:02}-{}", y, m, d, self.daily.calendar.events.len());
                        self.daily.calendar.add_event(hkos_kernel::calendar_sync::CalendarEvent { uid, summary: sum, year: y, month: m, day: d, start_hm: String::from("10:00"), end_hm: String::from("11:00"), source: String::from("Local") });
                    }
                }
                _ => {}
            }
            self.dirty = true;
            return;
        }
        if self.login.is_some() {
            if self.login.as_ref().is_some_and(|l| l.needs_busy_frame(&ev)) { self.login.as_mut().unwrap().busy = true; self.draw(); }
            let o = self.login.as_mut().unwrap().key(ev); self.login_outcome(o); return;
        }
        if self.snip.is_some() { self.snip_key(ev); return; }
        if ev.pressed && ev.shift && (ev.key == Key::PrintScreen ||
            (ev.super_key && matches!(ev.key,Key::Char(b's'|b'S')))) {
            self.begin_snip(); return;
        }
        if ev.pressed && ev.super_key && ev.shift && matches!(ev.key, Key::Char(b'r' | b'R')) {
            self.super_alone = false; self.screen_record_request(); return;
        }
        if ev.pressed && ev.super_key && ev.shift && matches!(ev.key, Key::Char(b'p' | b'P')) {
            self.super_alone = false;
            if let Some(id) = self.focused().map(|w| w.id) { self.toggle_window_protected(id); }
            return;
        }
        if ev.pressed && ev.key == Key::F(7) { self.super_alone = false; self.start_open = false; self.open(Kind::ControlGallery); self.dirty = true; return; }
        if ev.pressed && ev.key == Key::F(8) { self.super_alone = false; self.start_open = false; self.open(Kind::Accessibility); self.dirty = true; return; }
        if ev.pressed && ev.key == Key::F(9) { self.super_alone = false; self.start_open = false; self.sync_wm_bridge(); let uid = session_uid(); let home = session_home(uid); self.smart_ui.refresh_from_vfs(uid, &home); self.open(Kind::SmartExplorer); self.dirty = true; return; }
        if ev.pressed && ev.key == Key::PrintScreen { self.super_alone=false; self.screenshot(ev.alt); return; }
        if ev.pressed && ev.ctrl && ev.shift && ev.key == Key::Escape { self.launch(App::TaskManager); self.dirty=true; return; }
        if ev.pressed && ev.ctrl && ev.alt && matches!(ev.key,Key::Char(b't'|b'T')) { self.launch(App::Terminal); self.dirty=true; return; }
        if ev.pressed && ev.super_key && ev.key == Key::F(1) { self.super_alone=false; self.launch(App::SystemInfo); self.dirty=true; return; }
        if ev.pressed && ev.super_key && matches!(ev.key,Key::Char(b'i'|b'I')) { self.super_alone=false; self.launch(App::Settings); self.dirty=true; return; }
        if ev.pressed && ev.key != Key::Super { self.super_alone = false; }
        if ev.pressed && ev.super_key && ev.key == Key::Char(b' ') { self.super_alone = false; self.toggle_smart_hub(); return; }
        if ev.pressed && ev.super_key && ev.key == Key::Tab { self.toggle_overview(); return; }
        if self.overview.is_some() && ev.key != Key::Super { if ev.pressed { self.overview_key(ev); } return; }
        if ev.pressed && ev.super_key && ev.key == Key::Char(b'l') { if self.can_lock { self.lock(); } return; }
        if ev.key == Key::Super && !ev.ctrl { if ev.pressed { self.super_alone = true; } else if core::mem::take(&mut self.super_alone) { if self.start_open { self.start_open = false; } else { self.open_start(); } } return; }
        if ev.pressed { self.super_alone = false; }
        if !ev.pressed {
            if !self.start_open && self.context.is_none() && !self.smart_hub_open && self.overview.is_none() {
                if let Some((conn_id, surface_id)) = self.focused().and_then(|w| match w.kind {
                    Kind::Wayland { conn_id, surface_id } => Some((conn_id, surface_id)),
                    _ => None,
                }) {
                    if let Some(sc) = wayland_evdev_key(ev.key) {
                        crate::wayland_srv::send_key(conn_id, surface_id, sc, false);
                    }
                }
            }
            return;
        }
        *TERM_SELECTION.lock() = None;
        if let Some(mut menu) = self.context.take() {
            self.dirty = true;
            match ev.key {
                Key::Up => { menu.selected = menu.selected.saturating_sub(1); self.context = Some(menu); }
                Key::Home => { menu.selected = 0; self.context = Some(menu); }
                Key::End => { menu.selected = menu.items.len().saturating_sub(1); self.context = Some(menu); }
                Key::Down => { menu.selected = (menu.selected+1).min(menu.items.len().saturating_sub(1)); self.context = Some(menu); }
                Key::Enter | Key::Char(b' ') => { if let Some((_, action)) = menu.items.get(menu.selected) { self.context_action(action.clone()); } }
                _ => {}
            }
            return;
        }
        if self.wm.switcher_open {
            match ev.key {
                Key::Escape => { self.wm.switcher_open = false; self.wm.switcher_query.clear(); }
                Key::Tab | Key::Down => {
                    let n = self.wm.switcher_entries().entries.len().max(1);
                    self.wm.switcher_sel = (self.wm.switcher_sel + 1) % n;
                }
                Key::Up => {
                    let n = self.wm.switcher_entries().entries.len().max(1);
                    self.wm.switcher_sel = (self.wm.switcher_sel + n - 1) % n;
                }
                Key::Enter => {
                    if let Some(id) = self.wm.selected_window_id() { self.focus(id); }
                    self.wm.switcher_open = false;
                    self.wm.switcher_query.clear();
                }
                Key::Backspace => { self.wm.switcher_query.pop(); self.wm.switcher_sel = 0; }
                Key::Char(c) if (0x20..0x7f).contains(&c) && self.wm.switcher_query.len() < 48 => {
                    self.wm.switcher_query.push(c as char);
                    self.wm.switcher_sel = 0;
                }
                _ => {}
            }
            self.dirty = true;
            return;
        }
        match ev.key {
            Key::Super | Key::Escape if ev.ctrl => { if self.start_open { self.start_open = false; } else { self.open_start(); } return; }
            Key::Escape if self.start_open => { self.start_open = false; return; }
            Key::Tab if ev.alt => {
                self.sync_wm_bridge();
                let n = self.wm.switcher_entries().entries.len();
                if n > 0 {
                    self.wm.switcher_open = true;
                    self.wm.switcher_query.clear();
                    self.wm.switcher_sel = if n > 1 { 1 } else { 0 };
                    crate::kprintln!("HKOS_SWITCHER_OPEN count={}", n);
                }
                self.dirty = true;
                return;
            }
            Key::Left | Key::Right if ev.super_key && ev.ctrl => { let c = self.desks.cur; let n = hkos_kernel::workspaces::COUNT; self.switch_desk(if ev.key == Key::Left { (c + n - 1) % n } else { (c + 1) % n }); return; }
            Key::Char(ch) if ev.super_key && desk_key(ch).is_some() => { let (i, shifted) = desk_key(ch).unwrap(); if shifted || ev.shift { self.move_focused_to(i); } else { self.switch_desk(i); } return; }
            Key::F(4) if ev.alt => { if let Some(id) = self.focused().map(|w| w.id) { self.close(id); } return; }
            Key::Char(b'd'|b'D') if ev.super_key || (ev.ctrl && ev.alt) => { for w in &mut self.windows { w.minimized = true; } self.dirty=true; return; }
            Key::Char(b'e'|b'E') if ev.super_key => { let home = session_home(session_uid()); self.open_files(&home); return; }
            Key::Left | Key::Right | Key::Up if ev.super_key => {
                self.sync_wm_bridge();
                let zone = match ev.key {
                    Key::Left => hkos_kernel::wm_registry::SnapZone::LeftHalf,
                    Key::Right => hkos_kernel::wm_registry::SnapZone::RightHalf,
                    _ => hkos_kernel::wm_registry::SnapZone::Maximize,
                };
                if let Some(id) = self.focused().map(|w| w.id) {
                    if let Some((nx, ny, nw, nh)) = self.wm.snap_rect(id, zone) {
                        if let Some(w) = self.windows.iter_mut().find(|w| w.id == id) {
                            if w.restore.is_none() { w.restore = Some((w.x, w.y, w.w, w.h)); }
                            (w.x, w.y, w.w, w.h) = (nx, ny, nw, nh);
                            crate::kprintln!("HKOS_WM_SNAP id={} zone={:?} rect={}x{}", id, zone, nw, nh);
                        }
                    }
                }
                return;
            }
            Key::Down if ev.super_key => { if let Some(w) = self.windows.iter_mut().rev().find(|w| !w.minimized) { if let Some(r) = w.restore.take() { (w.x, w.y, w.w, w.h) = r; } else { w.minimized = true; } } return; }
            _ => {}
        }
        if self.smart_hub_open {
            match ev.key {
                Key::Escape => { self.smart_hub_open = false; self.smart_hub.open = false; }
                Key::Tab | Key::Left | Key::Right | Key::Up | Key::Down => {
                    let (_,_,w,h)=self.smart_hub_rect();
                    let cols=if w<440 && h>=272 {2}else{3};
                    let delta=match ev.key {
                        Key::Tab if ev.shift=>-1,
                        Key::Left=>-1,
                        Key::Up if self.hub_focus<=cols=>-(self.hub_focus as i32),
                        Key::Up=>-(cols as i32),
                        Key::Down if self.hub_focus!=0=>cols as i32,
                        _=>1,
                    };
                    self.hub_focus=hkos_kernel::smart_hub::next_focus(self.hub_focus,delta,self.smart_hub.pinned_actions().len());
                }
                Key::Enter if self.hub_focus>0=>{
                    if let Some(action)=self.smart_hub.pinned_actions().get(self.hub_focus-1){
                        self.launch_hub_target(action.target);
                    }
                }
                Key::Backspace => { self.hub_focus=0;self.smart_hub_query.pop(); }
                Key::Enter => {
                    let q = self.smart_hub_query.clone();
                    if let Some(intent) = self.smart_hub.submit(&q) {
                        self.smart_hub_query.clear();
                        self.launch_hub_intent(intent);
                    }
                }
                Key::Char(c) if (0x20..0x7f).contains(&c) && self.smart_hub_query.len() < 120 => { self.hub_focus=0;self.smart_hub_query.push(c as char); }
                _ => {}
            }
            self.dirty = true;
            return;
        }
        if self.start_open {
            // Navigate the same visible targets used by painting and hit testing.
            // In All Apps / filtered list views, scrolling shifts the visible window cleanly.
            let is_home = self.start_cat == 0 && self.start_query.is_empty();
            let (total_list, cap_list) = self.start_list_metrics();
            let layout = self.start_layout();
            let visible_count = layout.iter().filter(|(_, a)| a.launch_target()).count();
            let last = visible_count.saturating_sub(1);
            let columns = if is_home { 3 } else { 1 };
            match ev.key {
                Key::Tab => {
                    self.start_cat = if ev.shift {
                        (self.start_cat + launcher::CATEGORIES.len() - 1) % launcher::CATEGORIES.len()
                    } else {
                        (self.start_cat + 1) % launcher::CATEGORIES.len()
                    };
                    self.start_sel = 0;
                    self.start_scroll = 0;
                    crate::kprintln!("HKOS_START_CAT cat={} name={}", self.start_cat, launcher::CATEGORIES[self.start_cat]);
                }
                Key::Home => { self.start_sel = 0; self.start_scroll = 0; }
                Key::End => {
                    if !is_home && total_list > cap_list {
                        self.start_scroll = total_list - cap_list;
                        self.start_sel = cap_list.saturating_sub(1);
                    } else {
                        self.start_sel = last;
                    }
                }
                Key::PageDown if !is_home => {
                    let max_sc = total_list.saturating_sub(cap_list);
                    self.start_scroll = (self.start_scroll + cap_list).min(max_sc);
                    self.start_sel = self.start_sel.min(last);
                }
                Key::PageUp if !is_home => {
                    self.start_scroll = self.start_scroll.saturating_sub(cap_list);
                    self.start_sel = 0;
                }
                Key::Right => self.start_sel = (self.start_sel + 1).min(last),
                Key::Left => self.start_sel = self.start_sel.saturating_sub(1),
                Key::Down => {
                    if is_home {
                        if self.start_sel / columns < last / columns {
                            self.start_sel = (self.start_sel + columns).min(last);
                        }
                    } else if self.start_sel < last {
                        self.start_sel += 1;
                    } else if self.start_scroll + cap_list < total_list {
                        self.start_scroll += 1;
                        crate::kprintln!("HKOS_START_SCROLL offset={} total={}", self.start_scroll, total_list);
                    }
                }
                Key::Up => {
                    if is_home {
                        if self.start_sel >= columns {
                            self.start_sel -= columns;
                        }
                    } else if self.start_sel > 0 {
                        self.start_sel -= 1;
                    } else if self.start_scroll > 0 {
                        self.start_scroll -= 1;
                        crate::kprintln!("HKOS_START_SCROLL offset={} total={}", self.start_scroll, total_list);
                    }
                }
                Key::F(6) => quick_switch_theme(if ev.shift { -1 } else { 1 }),
                Key::Enter => {
                    if let Some((_, action)) = self.start_layout().into_iter().filter(|(_, a)| a.launch_target()).nth(self.start_sel) {
                        self.start_act(action);
                    }
                }
                Key::Backspace => { self.start_query.pop(); self.start_sel = 0; self.start_scroll = 0; }
                Key::Char(c) if (0x20..0x7f).contains(&c) && self.start_query.len() < 40 => { self.start_query.push(c as char); self.start_sel = 0; self.start_scroll = 0; }
                _ => {}
            }
            return;
        }
        if ev.key == Key::F(5) && self.focused().is_none() { self.refresh_desktop(); return; }
        if ev.key == Key::F(6) && self.focused().is_none() { quick_switch_theme(if ev.shift { -1 } else { 1 }); return; }
        if ev.key == Key::Escape { self.file_drag = None; }
        if ev.ctrl && matches!(ev.key,Key::Char(b'c'|b'C'|b'v'|b'V'|b'x'|b'X')) {
            let target = match self.focused().map(|w| (&w.kind,w.id)) {
                Some((Kind::Files { path, entries, selected },id)) => Some((id,path.clone(),selected.checked_sub(1).and_then(|i| entries.get(i)).map(|e| format!("{}/{}",path.trim_end_matches('/'),e.0)))),
                Some((Kind::ThisPc { selected },_)) => crate::fs::foreign::drives().get(*selected).and_then(|d| d.vol.path.clone()).map(|p| (0,p,None)),
                None if !self.desktop_folder.is_empty() => Some((0,self.desktop_folder.clone(),self.desktop_selected.and_then(|i| self.desktop_item(i)))),
                _ => None,
            };
            if let Some((id,folder,source)) = target {
                if matches!(ev.key,Key::Char(b'c'|b'C'|b'x'|b'X')) {
                    if let Some(p)=source {
                        self.context_action(ContextAction::Copy(p));
                        self.cut_pending=matches!(ev.key,Key::Char(b'x'|b'X'));
                        if self.cut_pending {super::widgets::notify("Ready to move","Press Ctrl+V in the destination folder.");}
                    }
                }
                else { self.context_action(ContextAction::Paste(id,folder)); }
                self.dirty = true; return;
            }
        }
        let Some(top) = self.windows.iter().rposition(|w| !w.minimized) else { return; };
        let id = self.windows[top].id;
        if let Kind::Win32 { pid, hwnd } = self.windows[top].kind {
            let (vk, ch): (u32, u32) = match ev.key { Key::Char(c) => (hkos_kernel::win32_gui::vk_for_char(c), c as u32), Key::Enter => (0x0D, 13), Key::Escape => (0x1B, 27), Key::Backspace => (0x08, 8), Key::Tab => (0x09, 9),
                Key::Home => (0x24, 0), Key::End => (0x23, 0), Key::Delete => (0x2E, 0), Key::PageUp => (0x21, 0), Key::PageDown => (0x22, 0), Key::Left => (0x25, 0), Key::Up => (0x26, 0), Key::Right => (0x27, 0), Key::Down => (0x28, 0), Key::F(n) => (0x6F + n as u32, 0), _ => (0, 0) };
            if vk != 0 { crate::win_user::key(pid, hwnd, vk, ch, 4*ev.shift as u16 + 8*ev.ctrl as u16 + 16*ev.alt as u16); }
            return;
        }
        if let Kind::Wayland { conn_id, surface_id } = self.windows[top].kind {
            if let Some(sc) = wayland_evdev_key(ev.key) {
                crate::wayland_srv::send_key(conn_id, surface_id, sc, true);
            }
            return;
        }
        if let Kind::X11 { conn_id, window_id } = self.windows[top].kind {
            if let Some(sc) = wayland_evdev_key(ev.key) {
                crate::x11_srv::send_key(conn_id, window_id, sc, true);
            }
            return;
        }
        if matches!(self.windows[top].kind, Kind::Programs) { super::programs::key(ev, self.windows[top].h - TITLE_H - 2); return; }
        if matches!(self.windows[top].kind, Kind::Devices) { super::devices::key(ev, self.windows[top].h - TITLE_H - 2); return; }
        if matches!(self.windows[top].kind, Kind::SupportUs) && ev.key == Key::Enter {
            let url = hkos_kernel::notifications::GITHUB_SPONSORS;
            let _ = self.wm.copy_text(self.windows[top].id, url, crate::time::uptime_ms());
            *TERM_CLIPBOARD.lock() = url.as_bytes().to_vec();
            super::widgets::notify("GitHub Sponsors", "Copied to clipboard");
            return;
        }
        if matches!(self.windows[top].kind, Kind::SoftwareHome) {
            match ev.key {
                Key::Enter => {
                    if super::programs::find_available(&self.store_query) { self.open(Kind::Programs); }
                    else { super::widgets::notify("Programs","Finish the current operation or review first."); }
                }
                Key::Backspace => { self.store_query.pop(); self.windows[top].scroll = 0; }
                Key::Escape => { self.store_query.clear(); self.windows[top].scroll = 0; }
                Key::Char(c) if (32..127).contains(&c) => { if self.store_query.len() < 48 { self.store_query.push(c as char); self.windows[top].scroll = 0; } }
                _ => {}
            }
            return;
        }
        if matches!(self.windows[top].kind, Kind::ControlGallery) {
            self.gallery.on_key(ev, session_uid(), &mut self.notif_center);
            self.dirty = true;
            return;
        }
        if matches!(self.windows[top].kind, Kind::Accessibility) {
            let hints = self.a11y.on_key(ev, self.h);
            self.apply_a11y_hints(hints);
            self.dirty = true;
            return;
        }
        if matches!(self.windows[top].kind, Kind::SmartExplorer) {
            self.sync_wm_bridge();
            let uid = session_uid();
            let home = session_home(uid);
            self.smart_ui.on_key(ev, uid, &home, &self.wm.registry);
            self.apply_smart_actions();
            self.dirty = true;
            return;
        }
        if matches!(self.windows[top].kind, Kind::Files { .. }) {
            let uid = session_uid();
            if self.explorer_ui.search_active && !ev.ctrl && !ev.alt {
                match ev.key {
                    Key::Escape | Key::Enter => {
                        self.explorer_ui.search_active = false;
                        self.dirty = true;
                        return;
                    }
                    Key::Backspace => {
                        self.explorer_ui.view.search_query.pop();
                        self.dirty = true;
                        return;
                    }
                    Key::Char(c) if (0x20..=0x7E).contains(&c) => {
                        if self.explorer_ui.view.search_query.len() < 48 {
                            self.explorer_ui.view.search_query.push(c as char);
                        }
                        self.dirty = true;
                        return;
                    }
                    _ => {}
                }
            }
            match ev.key {
                Key::F(1) => { self.explorer_ui.toggle_disks(); self.dirty = true; return; }
                Key::F(2) => { self.explorer_ui.cycle_persona(); self.dirty = true; return; }
                Key::F(3) => {
                    let sec = session_documents(uid);
                    let sec_e = explorer_entries(&sec).unwrap_or_default();
                    self.explorer_ui.show_disks = false;
                    self.explorer_ui.toggle_dual_pane(&sec, sec_e);
                    self.dirty = true;
                    return;
                }
                Key::F(4) => { self.explorer_ui.toggle_transfers(); self.dirty = true; return; }
                Key::Char(b'v' | b'V') if !ev.ctrl => {
                    self.explorer_ui.toggle_view_mode();
                    self.dirty = true;
                    return;
                }
                Key::Char(b'f' | b'F') if ev.ctrl => {
                    self.explorer_ui.search_active = !self.explorer_ui.search_active;
                    self.dirty = true;
                    return;
                }
                Key::Char(b'p' | b'P') if !ev.ctrl => {
                    let (full, is_dir) = if let Kind::Files { path, entries, selected } = &self.windows[top].kind {
                        if *selected > 0 {
                            if let Some((nm, dir, _)) = entries.get(*selected - 1) {
                                (if path == "/" { format!("/{}", nm) } else { format!("{}/{}", path, nm) }, *dir)
                            } else { (path.clone(), true) }
                        } else { (path.clone(), true) }
                    } else { (String::from("/"), true) };
                    self.explorer_ui.toggle_properties(&full, is_dir);
                    self.dirty = true;
                    return;
                }
                Key::F(6) => {
                    self.explorer_ui.show_disks = false;
                    self.explorer_ui.show_preview = !self.explorer_ui.show_preview;
                    if self.explorer_ui.show_preview {
                        if let Kind::Files { path, entries, selected } = &self.windows[top].kind {
                            if *selected > 0 {
                                if let Some((nm, dir, _)) = entries.get(*selected - 1) {
                                    let full = if path == "/" { format!("/{}", nm) } else { format!("{}/{}", path, nm) };
                                    self.explorer_ui.load_preview(&full, *dir);
                                }
                            }
                        }
                    }
                    self.dirty = true;
                    return;
                }
                Key::Char(b'n' | b'N') if ev.ctrl => {
                    let p = if let Kind::Files { path, .. } = &self.windows[top].kind { path.clone() } else { String::from("/") };
                    if self.explorer_ui.create_folder_vfs(uid, &p) { self.navigate(id, &p); }
                    self.dirty = true;
                    return;
                }
                Key::Char(b'z' | b'Z') if ev.ctrl => {
                    let p = if let Kind::Files { path, .. } = &self.windows[top].kind { path.clone() } else { String::from("/") };
                    if self.explorer_ui.restore_latest_vfs(uid) {
                        self.navigate(id, &p); self.refresh_desktop();
                    } else {super::widgets::notify("Restore unavailable","Check for an existing file or a missing original folder.");}
                    self.dirty = true;
                    return;
                }
                Key::Char(b'r' | b'R') if !ev.ctrl => {
                    let p = if let Kind::Files { path, .. } = &self.windows[top].kind { path.clone() } else { String::from("/") };
                    if self.explorer_ui.restore_latest_vfs(uid) {
                        self.navigate(id, &p); self.refresh_desktop();
                    } else {super::widgets::notify("Restore unavailable","Check for an existing file or a missing original folder.");}
                    self.dirty = true;
                    return;
                }
                Key::Char(b't' | b'T') if ev.ctrl => {
                    let p = if let Kind::Files { path, .. } = &self.windows[top].kind { path.clone() } else { String::from("/") };
                    let _ = self.explorer_ui.view.open_tab(&p);
                    self.dirty = true;
                    return;
                }
                _ => {}
            }
        }
        if let Kind::Settings { row } = &mut self.windows[top].kind {
            let mut open_gallery = false;
            let mut open_a11y = false;
            match ev.key {
                Key::Up => *row = row.saturating_sub(1),
                Key::Down => *row = (*row + 1).min(SETTINGS_ROWS - 1),
                Key::F(6) => quick_switch_theme(if ev.shift { -1 } else { 1 }),
                Key::Escape => settings_preview_action(2),
                Key::Char(b'p') | Key::Char(b'P') => settings_preview_action(0),
                Key::Char(b'a') | Key::Char(b'A') => settings_preview_action(1),
                Key::Char(b'r') | Key::Char(b'R') => settings_preview_action(2),
                Key::Enter | Key::Char(b' ') if *row == 15 => open_gallery = true,
                Key::Enter | Key::Char(b' ') if *row == 16 => open_a11y = true,
                Key::Left if *row == 12 => settings_preview_action(0),
                Key::Right if *row == 12 => settings_preview_action(2),
                Key::Enter | Key::Char(b' ') if *row == 12 => settings_preview_action(1),
                Key::Left => adjust_setting(*row, -1, None),
                Key::Right | Key::Enter | Key::Char(b' ') => adjust_setting(*row, 1, None),
                _ => {}
            }
            let r_top = settings_row_y(0, *row);
            let r_bot = r_top + settings_row_h(*row) + 16;
            let ih = self.windows[top].h - TITLE_H - 2;
            if r_bot - self.windows[top].scroll > ih { self.windows[top].scroll = (r_bot - ih).max(0); }
            else if r_top < self.windows[top].scroll + 16 { self.windows[top].scroll = r_top.saturating_sub(16); }
            if open_gallery { self.open(Kind::ControlGallery); }
            if open_a11y { self.open(Kind::Accessibility); }
            return;
        }
        if let Kind::Updates { status, result } = &mut self.windows[top].kind {
            match ev.key {
                Key::Char(b'i') | Key::Char(b'I') => {
                    let mut steps = String::new();
                    let r = crate::updater::install_from_downloads(&mut |s| { steps.push_str("\u{2713} "); steps.push_str(s); steps.push('\n'); });
                    *result = match r { Ok(m) => format!("{}\n{}", steps, m), Err(e) => { crate::kprintln!("HKOS_UPDATE_REFUSED {}", e); format!("{}Update not installed: {}", steps, e) } };
                    *status = crate::updater::status();
                }
                Key::Char(b'c') | Key::Char(b'C') => { *result = crate::updater::cancel().unwrap_or_else(|e| e); *status = crate::updater::status(); }
                Key::Char(b'r') | Key::Char(b'R') => { self.start_act(StartAct::Restart); }
                _ => {}
            }
            return;
        }
        if let Kind::Network { form } = &mut self.windows[top].kind {
            use hkos_kernel::netcfg::{is_text, F_SAVE};
            match ev.key {
                Key::Up => form.move_sel(false), Key::Tab if ev.shift => form.move_sel(false), Key::Down | Key::Tab => form.move_sel(true),
                Key::Enter if form.sel == F_SAVE => network_save(form),
                Key::Enter | Key::Char(b' ') if !is_text(form.sel) => form.toggle(),
                Key::Enter => form.move_sel(true),
                Key::Left | Key::Right if !is_text(form.sel) => form.toggle(),
                Key::Backspace => form.backspace(),
                Key::Escape => *form = hkos_kernel::netcfg::Form::new(&crate::net::settings()),
                Key::Char(c) => form.type_char(c),
                _ => {}
            }
            self.dirty = true; return;
        }
        if matches!(self.windows[top].kind, Kind::Installer) {
            use hkos_kernel::installer_ui::{Input, Action};
            let i = match ev.key { Key::Up => Input::Up, Key::Down => Input::Down, Key::Left => Input::Left, Key::Right => Input::Right, Key::Enter => Input::Enter, Key::Escape => Input::Back, Key::Backspace => Input::Backspace, Key::F(1) => Input::Help, Key::Char(c) => Input::Char(c), _ => return };
            if let Some(w) = self.installer.as_mut() {
                if let Action::Install { disk, plan } = w.input(i) {
                    let c = &w.disks[disk];
                    crate::kprintln!("HKOS_INSTALLER_CONFIRMED disk={} partitions={}", disk, plan.parts.len());
                    *INSTALL_JOB.lock() = Some((disk, c.id.clone(), c.existing.clone(), plan));
                    crate::sched::spawn_kernel("installer-run", installer_run, 0, 2);
                }
            }
            self.dirty = true; return;
        }
        let mut open_drive: Option<String> = None;
        match &mut self.windows[top].kind {
            Kind::Terminal => match ev.key {
                Key::Char(b'+') | Key::Char(b'=') if ev.ctrl => term_font(2),
                Key::Char(b'-') if ev.ctrl => term_font(-2),
                Key::Char(b'0') if ev.ctrl => TERM_FONT.store(14, Ordering::Relaxed),
                Key::Char(b'V') | Key::Char(b'v') if ev.ctrl && (ev.shift || !crate::console::raw_input_active()) => { let text=TERM_CLIPBOARD.lock().clone(); for b in text { if b>=32 && b!=127 { crate::console::input(b); } else if b==b'\n' || b==b'\r' || b==b'\t' { crate::console::input(b' '); } } },
                Key::Char(c) if ev.ctrl && c.is_ascii_alphabetic() => crate::console::input(c.to_ascii_lowercase() - b'a' + 1),
                Key::Char(c) if ev.alt && crate::console::raw_input_active() => { TERM_SCROLL.store(0, Ordering::Relaxed); crate::console::input_sequence(&[27,c]); }
                Key::Char(c) => { TERM_SCROLL.store(0, Ordering::Relaxed); crate::console::input(c) } Key::Enter => { TERM_SCROLL.store(0, Ordering::Relaxed); crate::console::input(b'\n') }
                Key::Backspace => crate::console::input(0x08), Key::Tab if ev.shift => crate::console::input_sequence(b"\x1b[Z"), Key::Tab => crate::console::input(b'\t'),
                Key::Escape => crate::console::input(0x1b),
                Key::Up => crate::console::cursor_key(b'A', ev.shift, ev.alt, ev.ctrl),
                Key::Down => crate::console::cursor_key(b'B', ev.shift, ev.alt, ev.ctrl),
                Key::Left => crate::console::cursor_key(b'D', ev.shift, ev.alt, ev.ctrl),
                Key::Right => crate::console::cursor_key(b'C', ev.shift, ev.alt, ev.ctrl),
                Key::Home => crate::console::cursor_key(b'H', ev.shift, ev.alt, ev.ctrl),
                Key::End => crate::console::cursor_key(b'F', ev.shift, ev.alt, ev.ctrl),
                Key::Delete => crate::console::input_sequence(b"\x1b[3~"),
                Key::PageUp if ev.shift => { TERM_SCROLL.fetch_add(10, Ordering::Relaxed); }
                Key::PageDown if ev.shift => { let v = TERM_SCROLL.load(Ordering::Relaxed); TERM_SCROLL.store(v.saturating_sub(10), Ordering::Relaxed); }
                Key::PageUp => crate::console::input_sequence(b"\x1b[5~"),
                Key::PageDown => crate::console::input_sequence(b"\x1b[6~"),
                Key::F(n) => { let seq: &[u8] = match n { 1=>b"\x1bOP",2=>b"\x1bOQ",3=>b"\x1bOR",4=>b"\x1bOS",5=>b"\x1b[15~",6=>b"\x1b[17~",7=>b"\x1b[18~",8=>b"\x1b[19~",9=>b"\x1b[20~",10=>b"\x1b[21~",11=>b"\x1b[23~",12=>b"\x1b[24~",_=>b"" }; crate::console::input_sequence(seq); }
                _ => {}
            },
            Kind::TaskMgr { selected, jobs, job, confirm } => {
                if confirm.is_some() {
                    match ev.key { Key::Enter => tm_confirm(confirm.take()), Key::Escape => *confirm = None, _ => {} }
                } else if *jobs {
                    let keys: Vec<_> = tm_jobs().keys().copied().collect();
                    if matches!(ev.key, Key::Up | Key::Down) && !keys.is_empty() {
                        let i = keys.iter().position(|k| Some(*k) == job.as_ref().map(|t| t.key()));
                        let n = match i { Some(i) if ev.key == Key::Down => (i+1).min(keys.len()-1), Some(i) => i.saturating_sub(1), None => 0 };
                        *job = tm_request(keys[n]);
                    }
                } else { match ev.key {
                    Key::Down | Key::Up | Key::Home | Key::End | Key::PageUp | Key::PageDown => {
                        let state = TM.lock();
                        let rows = &state.rows;
                        if !rows.is_empty() {
                            let next = match rows.iter().position(|r| r.pid == *selected) {
                                Some(i) if ev.key == Key::Down => (i + 1).min(rows.len() - 1),
                                Some(i) if ev.key == Key::PageDown => i.saturating_add(10).min(rows.len() - 1),
                                Some(i) if ev.key == Key::PageUp => i.saturating_sub(10),
                                _ if ev.key == Key::Home => 0,
                                _ if ev.key == Key::End => rows.len() - 1,
                                Some(i) => i.saturating_sub(1),
                                None => 0,
                            };
                            *selected = rows[next].pid;
                        }
                    },
                    Key::Delete => { let s = *selected; tm_end(s); }
                    _ => {}
                } }
            }
            Kind::ThisPc { selected } => {
                let drives = crate::fs::foreign::drives(); let n = drives.len().max(1);
                match ev.key {
                    Key::Down | Key::Right => *selected = (*selected + 1).min(n - 1),
                    Key::Up | Key::Left => *selected = selected.saturating_sub(1),
                    Key::Home => *selected = 0, Key::End => *selected = n - 1,
                    Key::PageUp => *selected = selected.saturating_sub(10), Key::PageDown => *selected = (*selected + 10).min(n - 1),
                    Key::Enter => { if let Some(p) = drives.get(*selected).and_then(|d| d.vol.path.clone()) { open_drive = Some(p); } }
                    _ => {}
                }
            }
            Kind::Files { entries, selected, path } => {
                let n = entries.len() + 1;
                match ev.key {
                    Key::Down | Key::Right | Key::Up | Key::Left | Key::Home | Key::End | Key::PageUp | Key::PageDown => {
                        *selected = match ev.key {
                            Key::Down | Key::Right => (*selected + 1).min(n - 1),
                            Key::Up | Key::Left => selected.saturating_sub(1),
                            Key::Home => 0, Key::End => n - 1,
                            Key::PageUp => selected.saturating_sub(10),
                            _ => (*selected + 10).min(n - 1),
                        };
                        if *selected > 0 && (self.explorer_ui.show_preview || self.explorer_ui.show_properties) {
                            let (nm, dir, _) = &entries[*selected - 1];
                            let full = format!("{}/{}",path.trim_end_matches('/'),nm);
                            if self.explorer_ui.show_preview { self.explorer_ui.load_preview(&full, *dir); }
                            if self.explorer_ui.show_properties { self.explorer_ui.load_properties(&full, *dir); }
                        }
                    }
                    Key::Delete if *selected > 0 => {
                        let (nm, dir, _) = entries[*selected - 1].clone();
                        let p = if path == "/" { format!("/{}", nm) } else { format!("{}/{}", path, nm) };
                        let uid = session_uid();
                        let ok = if !dir && path != "/trash" {
                            self.explorer_ui.recycle_vfs(uid, path, &nm)
                        } else {
                            crate::fs::remove_as(&p, uid, uid).is_ok()
                        };
                        if !ok {super::widgets::notify("Delete failed","Check file permissions and the Recycle Bin.");}
                        super::sound::play(if ok { Sound::FileOp } else { Sound::Error });
                        let path = path.clone();
                        self.navigate(id, &path);
                    }
                    Key::F(5) => {
                        if *selected > 0 {
                            let src=format!("{}/{}",path.trim_end_matches('/'),entries[*selected-1].0);
                            let folder=path.clone();
                            self.start_transfer(id,folder,src,true);
                        }
                    }
                    Key::Backspace => { let path = path.clone(); let parent = match path.rfind('/') { Some(0) | None => "/".to_string(), Some(i) => path[..i].to_string() }; self.navigate(id, &parent); }
                    Key::Enter => {
                        let (path, sel) = (path.clone(), *selected);
                        if sel == 0 { let parent = match path.rfind('/') { Some(0) | None => "/".to_string(), Some(i) => path[..i].to_string() }; self.navigate(id, &parent); }
                        else { let (name, dir, _) = entries[sel - 1].clone(); let full = if path == "/" { format!("/{}", name) } else { format!("{}/{}", path, name) }; if dir { self.navigate(id, &full); } else { self.view_file(&full); } }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        if let Some(p) = open_drive { let id = self.windows[top].id; self.navigate(id, &p); }
    }

    fn fullscreen_client(&self)->Option<(u64,u64,(i32,i32))>{
        if self.start_open || self.context.is_some() || self.drag.is_some() || self.login.is_some()
            || self.overview.is_some() || self.display.is_some() || self.smart_hub_open || self.notif_open {return None}
        let Kind::Win32{pid,hwnd}=self.focused()?.kind else{return None};
        Some((pid,hwnd,crate::win_user::fullscreen_size(pid,hwnd)?))
    }

    fn mouse(&mut self, dx: i32, dy: i32, b: u8, wheel: i32) {
        self.mx = (self.mx + dx).clamp(0, self.w - 1); self.my = (self.my + dy).clamp(0, self.h - 1);
        let old_buttons = self.buttons;
        let pressed = b & 1 != 0 && self.buttons & 1 == 0;
        let right = b & 2 != 0 && self.buttons & 2 == 0;
        let released = b & 1 == 0 && self.buttons & 1 != 0;
        self.buttons = b;
        if self.snip.is_some() {
            if right { self.cancel_snip(); return; }
            if pressed { self.snip_anchor = Some((self.mx,self.my)); }
            if let Some((x,y)) = self.snip_anchor {
                self.snip = Some((x.min(self.mx),y.min(self.my),(x-self.mx).abs()+1,(y-self.my).abs()+1));
                if released {
                    if (x,y) != (self.mx,self.my) { self.capture_pending = self.snip.take(); }
                    self.snip_anchor = None;
                }
            }
            self.dirty = true;
            return;
        }
        if self.display.is_some() {
            if wheel != 0 {
                if let Some(d) = self.display.as_mut() {
                    if d.preview.is_none() && !d.modes.is_empty() {
                        let step = wheel.unsigned_abs().min(32) as usize;
                        d.selected = if wheel > 0 { d.selected.saturating_sub(step) }
                            else { d.selected.saturating_add(step).min(d.modes.len()-1) };
                        self.dirty = true;
                    }
                }
            }
            if pressed { self.display_click(self.mx,self.my); } return;
        }
        if self.login.is_some() {
            if pressed { let (w, h) = (self.w, self.h); let o = self.login.as_mut().unwrap().click(self.mx, self.my, w, h); self.login_outcome(o); }
            return;
        }
        if self.overview.is_some() {
            let (mx, my) = (self.mx, self.my);
            if pressed && !(my >= self.h - TASKBAR_H && self.taskbar_layout().iter().any(|(r, _)| inside(*r, mx, my))) { self.overview_press(mx, my); }
            else if pressed { self.click(mx, my); }
            if released { self.overview_release(mx, my); }
            return;
        }
        if let Some((pid,hwnd,size))=self.fullscreen_client(){
            if let Some((x,y))=hkos_kernel::win32_gui::output_point((self.mx,self.my),(self.w,self.h),size){
                if pressed {crate::win_user::click(pid,hwnd,x,y)}
                if right {crate::win_user::right_click(pid,hwnd,x,y)}
            }
            return;
        }
        if !self.start_open && self.context.is_none() && self.drag.is_none() && crate::console::mouse_reporting() {
            if let Some(w)=self.focused() {
                if matches!(w.kind,Kind::Terminal) && self.window_at(self.mx,self.my).is_some_and(|i| self.windows[i].id==w.id) {
                    let font=TERM_FONT.load(Ordering::Relaxed) as i32;
                    let cw=tx::mono_w(font); let lh=tx::line_h(Face::Mono,font);
                    let (rows,cols)=crate::console::dimensions();
                    let x=self.mx-w.x-12; let y=self.my-w.y-TITLE_H-48;
                    if x>=0 && y>=0 && x<cw*cols as i32 && y<lh*rows as i32 {
                        crate::console::mouse_event((x/cw) as usize+1,(y/lh) as usize+1,old_buttons,b,dx!=0||dy!=0,wheel,self.mouse_mods);
                        return;
                    }
                }
            }
        }
        if wheel != 0 && self.start_open && inside(self.start_menu_rect(), self.mx, self.my) {
            let step = wheel.unsigned_abs().min(8) as usize;
            self.start_scroll = if wheel > 0 {
                self.start_scroll.saturating_sub(step)
            } else {
                self.start_scroll.saturating_add(step)
            };
            let (mx, my) = (self.mx, self.my);
            self.start_hover = self.start_layout().iter().position(|(r, _)| inside(*r, mx, my));
            self.dirty = true;
            if old_buttons == b { return; }
        }
        if wheel != 0 && !self.start_open && self.context.is_none() && self.drag.is_none() && self.resize.is_none() {
            if let Some(i) = self.window_at(self.mx, self.my) {
                if matches!(self.windows[i].kind, Kind::Terminal) {
                    let back = TERM_SCROLL.load(Ordering::Relaxed);
                    let delta = wheel.unsigned_abs().min(32) as usize * 3;
                    TERM_SCROLL.store(if wheel > 0 { back.saturating_add(delta) } else { back.saturating_sub(delta) }, Ordering::Relaxed);
                } else {
                    self.windows[i].scroll = (self.windows[i].scroll - wheel * 32).clamp(0, 480);
                }
                self.dirty = true;
                if old_buttons == b { return; }
            }
        }
        if self.context.is_some() && (dx != 0 || dy != 0) { self.dirty = true; }
        if right {
            if let Some(i) = self.window_at(self.mx, self.my) {
                if let Kind::Wayland { conn_id, surface_id } = self.windows[i].kind {
                    let (rx, ry) = (self.mx - self.windows[i].x, self.my - self.windows[i].y);
                    if ry >= TITLE_H {
                        let id = self.windows[i].id;
                        self.focus(id);
                        crate::wayland_srv::send_pointer_motion(conn_id, surface_id, rx - 2, ry - TITLE_H);
                        crate::wayland_srv::send_pointer_button(conn_id, surface_id, 0x111, true);
                        return;
                    }
                }
            }
            if self.window_at(self.mx,self.my).is_some_and(|i| matches!(self.windows[i].kind, Kind::Terminal)) {
                let mut sel = TERM_SELECTION.lock();
                if let Some(t) = sel.take() { if self.window_at(self.mx,self.my).is_some_and(|i| self.windows[i].id == t.id) && t.gen == crate::console::GENERATION.load(Ordering::Relaxed) { let text = t.text(); if !text.is_empty() { let s = String::from_utf8_lossy(&text).into_owned(); let _ = self.wm.copy_text(t.id, &s, crate::time::uptime_ms()); self.smart_ui.record_clipboard(session_uid(), &s, hkos_kernel::wm_registry::WindowAbi::Native, false); *TERM_CLIPBOARD.lock() = text; } } }
                self.dirty = true; return;
            }
            self.right_click(self.mx,self.my); return;
        }
        if self.start_open { let (mx, my) = (self.mx, self.my); self.start_hover = self.start_layout().iter().position(|(r, _)| inside(*r, mx, my)); }
        self.hover_icon = desktop_icons().iter().copied().find(|&i| { let (ix, iy) = icon_pos(i, self.w, self.h); self.window_at(self.mx, self.my).is_none() && self.mx >= ix && self.mx < ix + 72 && self.my >= iy && self.my < iy + 76 });
        if pressed {
            let (osk_hit, osk_ev) = self.a11y.click_osk(self.mx, self.my, self.w, self.h);
            if osk_hit {
                if let Some(ev) = osk_ev { self.key(ev); }
                self.dirty = true;
                return;
            }
            if !self.start_open && self.context.is_none() {
                if let Some(i) = self.window_at(self.mx, self.my) {
                    let w = &self.windows[i];
                    let mut mask = 0u8;
                    if self.mx >= w.x && self.mx < w.x + 6 { mask |= 1; }
                    else if self.mx >= w.x + w.w - 6 && self.mx < w.x + w.w { mask |= 2; }
                    if self.my >= w.y + w.h - 6 && self.my < w.y + w.h { mask |= 4; }
                    else if self.my >= w.y && self.my < w.y + 5 && self.mx < w.x + w.w - 108 { mask |= 8; }
                    if mask != 0 {
                        let (id, wx, wy, ww, wh) = (w.id, w.x, w.y, w.w, w.h);
                        self.focus(id);
                        self.resize = Some((id, mask, self.mx, self.my, wx, wy, ww, wh));
                        self.dirty = true;
                        return;
                    }
                }
            }
            self.file_drag = None;
            *TERM_SELECTION.lock() = None;
            self.click(self.mx, self.my);
            if let Some(i) = self.window_at(self.mx,self.my) {
                let w = &self.windows[i];
                if matches!(w.kind, Kind::Terminal) && self.mx >= w.x+12 && self.mx < w.x+w.w-12 && self.my >= w.y + TITLE_H + 48 && self.my < w.y+w.h-8 {
                    let mut t = TermSelection::capture(w);
                    t.anchor = t.point(self.mx,self.my); t.end = t.anchor;
                    *TERM_SELECTION.lock() = Some(t);
                }
            }
        }
        if b & 1 != 0 || released {
            if let Some(t) = TERM_SELECTION.lock().as_mut() { if t.dragging { let end = t.point(self.mx,self.my); if t.end != end { t.end = end; self.dirty = true; } } }
            if let Some((x,y)) = self.marquee {
                let (l,r,t,b) = (x.min(self.mx),x.max(self.mx),y.min(self.my),y.max(self.my));
                self.multi_icons = desktop_icons().iter().copied().filter(|&i| { let (ix,iy)=icon_pos(i,self.w,self.h); ix<r && ix+72>l && iy<b && iy+76>t }).collect();
            }
        }
        if released { if let Some((src,x,y)) = self.file_drag.take() {
            if (self.mx-x).abs().max((self.my-y).abs()) >= 6 {
                if let Some((id,folder)) = self.drop_folder(self.mx,self.my) {
                    if src != folder && !folder.starts_with(&format!("{}/",src)) && !src.rsplit_once('/').is_some_and(|(p,_)| p == folder.trim_end_matches('/')) { self.start_transfer(id,folder,src,false); }
                }
            }
            self.dirty = true;
        } }
        if released { self.marquee = None; if let Some(t)=TERM_SELECTION.lock().as_mut() { t.dragging=false; } }
        let right_released = b & 2 == 0 && old_buttons & 2 != 0;
        if (released || right_released) && self.drag.is_none() && !self.start_open && self.context.is_none() {
            if released {
                if let Some(w)=self.focused() {
                    if let Kind::X11 {conn_id,window_id}=w.kind {
                        crate::x11_srv::send_pointer_button(conn_id,window_id,1,false,
                            self.mx-w.x-2,self.my-w.y-TITLE_H-2);
                    }
                }
            }
            if let Some((conn_id, surface_id)) = self.focused().and_then(|w| match w.kind {
                Kind::Wayland { conn_id, surface_id } => Some((conn_id, surface_id)),
                _ => None,
            }) {
                if released {
                    crate::wayland_srv::send_pointer_button(conn_id, surface_id, 0x110, false);
                }
                if right_released {
                    crate::wayland_srv::send_pointer_button(conn_id, surface_id, 0x111, false);
                }
            }
        }
        if (dx != 0 || dy != 0) && !self.start_open && self.context.is_none() && self.drag.is_none() {
            if let Some(w) = self.focused() {
                if let Kind::Wayland { conn_id, surface_id } = w.kind {
                    if self.window_at(self.mx, self.my).is_some_and(|i| self.windows[i].id == w.id) {
                        let (rx, ry) = (self.mx - w.x, self.my - w.y);
                        if rx >= 2 && rx < w.w - 2 && ry >= TITLE_H && ry < w.h - 2 {
                            crate::wayland_srv::send_pointer_motion(conn_id, surface_id, rx - 2, ry - TITLE_H);
                        }
                    }
                }
            }
        }
        if released && (self.drag.take().is_some() || self.resize.take().is_some()) { self.save_layout(); }
        if let Some((id, mask, sx, sy, wx, wy, ww, wh)) = self.resize {
            let (sw, sh) = (self.w, self.h);
            let (ddx, ddy) = (self.mx - sx, self.my - sy);
            if let Some(w) = self.windows.iter_mut().find(|w| w.id == id) {
                w.restore = None;
                if mask & 1 != 0 {
                    let nw = (ww - ddx).clamp(320, sw);
                    w.x = (wx + ww - nw).clamp(0, sw - 120);
                    w.w = nw;
                } else if mask & 2 != 0 {
                    w.w = (ww + ddx).clamp(320, sw - w.x.max(0));
                }
                if mask & 4 != 0 {
                    w.h = (wh + ddy).clamp(200, sh - TASKBAR_H - w.y.max(0));
                } else if mask & 8 != 0 {
                    let nh = (wh - ddy).clamp(200, sh - TASKBAR_H);
                    w.y = (wy + wh - nh).clamp(0, sh - TASKBAR_H - TITLE_H);
                    w.h = nh;
                }
            }
            self.dirty = true;
        }
        if let Some((id, ox, oy)) = self.drag {
            let (sw, sh) = (self.w, self.h);
            // Kinetic Magnetism: edges pull onto screen edges and other windows' edges.
            let (mut xs, mut ys) = (alloc::vec![0, sw], alloc::vec![0, sh - TASKBAR_H]);
            for o in self.windows.iter().filter(|o| o.id != id && !o.minimized) { xs.push(o.x); xs.push(o.x + o.w); ys.push(o.y); ys.push(o.y + o.h); }
            if let Some(w) = self.windows.iter_mut().find(|w| w.id == id) {
                w.restore = None;
                let nx = hkos_kernel::kinetic_fx::snap(self.mx - ox, w.w, &xs); let ny = hkos_kernel::kinetic_fx::snap(self.my - oy, w.h, &ys);
                w.x = nx.clamp(-w.w + 60, sw - 60); w.y = ny.clamp(0, sh - TASKBAR_H - TITLE_H);
            }
        }
    }

    /// State that changes visible hover styling. Ordinary movement inside the same hit target
    /// needs only a cursor present; it does not require recomposing every window and blur.
    fn hover_signature(&self) -> (Option<Icon>, Option<usize>, Option<usize>, Option<usize>) {
        if self.login.is_some() { return (None, None, None, None); }
        let taskbar = self.taskbar_layout().iter().position(|(r, _)| inside(*r, self.mx, self.my));
        let overview = if self.overview.is_some() { self.overview_layout().iter().position(|(r, _)| inside(*r, self.mx, self.my)) } else { None };
        (self.hover_icon, self.start_hover, taskbar, overview)
    }

    fn draw(&mut self) {
        let (w, h) = (self.w, self.h);
        if let Some((pid,hwnd,_))=self.fullscreen_client(){
            let mut drawn=false;
            crate::win_user::blit(pid,hwnd,|px,pw,ph|{
                drawn=hkos_kernel::win32_gui::output_blit(&mut self.canvas.buf,(w as usize,h as usize),px,(pw as usize,ph as usize));
            });
            if drawn {if self.snip.is_some() || self.capture_pending.is_some() {self.cancel_snip();} self.place_cursor();fb::present(&self.canvas);return}
        }
        let bar = self.taskbar_layout(); let dock = appearance().dock; let dock_r = self.dock_rect();
        let start_items = if self.start_open { self.start_layout() } else { Vec::new() };
        let pin_win: Vec<Option<u32>> = DOCK_PINS.iter().map(|a| self.app_window(*a)).collect();
        let mut menu = self.start_menu_rect();
        let now = crate::time::uptime_ms(); let reduced = Self::reduced();
        if let Some(l) = &self.login {
            let t = crate::drivers::rtc::local_now();
            l.draw(&mut self.canvas, &self.backdrop, &self.clock, &super::widgets::date_text(&t), reduced);
            self.place_cursor(); fb::present(&self.canvas); return;
        }
        let c = &mut self.canvas;
        c.reset_clip();
        c.buf.copy_from_slice(&self.wallpaper);
        super::widgets::draw(c, w, h, TASKBAR_H);
        // Top-left branding: HKOS mark in a glowing ring, product name and edition.
        c.soft_shadow(14, 12, 60, 60, 30, 6, 90); c.aa_disc(44, 42, 30, 0x0B1A33); c.aa_ring(44, 42, 30, 2, KG_CYAN); c.aa_ring(44, 42, 27, 1, KG_VIOLET);
        super::brand::blit_alpha(c, &self.logo_brand, 48, 20, 18);
        tx::draw(c, 86, 18, &format!("HKOS {}", &env!("CARGO_PKG_VERSION")[..3]), Face::Semibold, 20, 0xFFFFFF);
        tx::draw(c, 86, 46, "Kinetic Glass Edition", Face::Regular, 14, 0xE2EBF5);
        for &i in desktop_icons() { let (x, y) = icon_pos(i, w, h); draw_icon(c, i, x, y, self.selected_icon == Some(i) || self.multi_icons.contains(&i), self.hover_icon == Some(i)); }
        let desk_uid = session_uid();
        let desk_dir = session_desktop(desk_uid);
        for (i,(name,dir,sz)) in self.desktop_entries.iter().enumerate() {
            if let Some((x,y,ww,hh)) = desktop_item_rect(i,w,h) {
                if self.desktop_selected == Some(i) { c.fill_rounded(x,y,ww,hh,[6;4],KG_CYAN,65); }
                let mut drew_thumb = false;
                if !*dir && super::explorer_ui::is_supported_image_name(name) {
                    let full = format!("{}/{}", desk_dir.trim_end_matches('/'), name);
                    if let Some((tw, th, px)) = super::explorer_ui::cached_or_queue_thumbnail(desk_uid, &full, *sz, 32) {
                        c.fill_rounded(x+22, y+3, 36, 32, [4;4], 0x0A1424, 210);
                        c.stroke_rounded(x+22, y+3, 36, 32, 4, 1, KG_CYAN, 110);
                        let ox = x + 22 + (36 - tw as i32) / 2;
                        let oy = y + 3 + (32 - th as i32) / 2;
                        for py in 0..th {
                            for px_x in 0..tw {
                                c.put(ox + px_x as i32, oy + py as i32, px[py * tw + px_x]);
                            }
                        }
                        drew_thumb = true;
                    }
                }
                if !drew_thumb {
                    c.fill_rounded(x+24,y+5,32,28,[4;4],if *dir { KG_VIOLET } else { KG_CYAN },255);
                    if *dir { c.fill_rounded(x+24,y+1,15,8,[3;4],KG_VIOLET,255); }
                }
                tx::draw_fit(c,x+3,y+38,name,Face::Regular,12,KG_TEXT,ww-6);
            }
        }
        if let Some((x,y)) = self.marquee { let (l,t)=(x.min(self.mx),y.min(self.my)); let (ww,hh)=((x-self.mx).abs(),(y-self.my).abs()); if ww>1 && hh>1 { c.tint(l,t,ww,hh,KG_CYAN,45); c.stroke_rounded(l,t,ww,hh,0,1,KG_CYAN,255); } }
        let n = self.windows.len();
        for k in 0..n {
            let focused = k == self.windows.iter().rposition(|w| !w.minimized).unwrap_or(usize::MAX);
            let win = &self.windows[k]; if win.minimized { continue; }
            // Open animation: the window rises 18 px into place with ease-out.
            let e = if reduced { 256 } else { hkos_kernel::glass::ease_out(now.saturating_sub(win.born), 260) as i32 };
            let moved; let win = if e < 256 { let m = Window { id: win.id, title: win.title.clone(), kind: win.kind.clone(), x: win.x, y: win.y + (256 - e) * 18 / 256, w: win.w, h: win.h, minimized: false, protected: win.protected, restore: None, born: win.born, scroll: win.scroll }; moved = m; &moved } else { win };
            if matches!(win.kind, Kind::Installer) { if let Some(wz) = self.installer.as_ref() { draw_installer(c, win, focused, wz); continue; } }
            draw_window(c, win, focused, None, &self.software_store, &self.store_query, &self.media_player, &self.daily);
            if matches!(win.kind, Kind::ControlGallery) {
                let (ix, iy, iw, ih) = (win.x + 2, win.y + TITLE_H, win.w - 4, win.h - TITLE_H - 2);
                c.set_clip(ix, iy, iw, ih);
                self.gallery.draw(c, kit::active_colors(), ix, iy, iw, ih, win.scroll, &self.notif_center);
                c.reset_clip();
            } else if matches!(win.kind, Kind::Accessibility) {
                let (ix, iy, iw, ih) = (win.x + 2, win.y + TITLE_H, win.w - 4, win.h - TITLE_H - 2);
                c.set_clip(ix, iy, iw, ih);
                self.a11y.draw_panel(c, kit::active_colors(), ix, iy, iw, ih);
                c.reset_clip();
            } else if matches!(win.kind, Kind::SmartExplorer) {
                let (ix, iy, iw, ih) = (win.x + 2, win.y + TITLE_H, win.w - 4, win.h - TITLE_H - 2);
                let uid = session_uid();
                let home = session_home(uid);
                self.smart_ui.experimental.infinite_canvas = SPATIAL_OPT_IN.load(Ordering::Relaxed);
                c.set_clip(ix, iy, iw, ih);
                self.smart_ui.draw(c, kit::active_colors(), ix, iy, iw, ih, uid, &home);
                c.reset_clip();
            } else if let Kind::Files { path, entries, selected } = &win.kind {
                let (ix, iy, iw, ih) = (win.x + 2, win.y + TITLE_H, win.w - 4, win.h - TITLE_H - 2);
                c.set_clip(ix, iy, iw, ih);
                self.explorer_ui.draw(c, kit::active_colors(), ix, iy, iw, ih, path, entries, *selected, session_uid());
                c.reset_clip();
            }
            // Follow the existing opening animation without scheduling extra frames.
            if focused && !reduced && e<256 && win.w>=160 {
                let width=(win.w/5).clamp(32,112);
                let left=win.x+12+(win.w-width-24)*e/256;
                c.reset_clip();
                c.fill_rounded(left,win.y+TITLE_H-3,width,2,[1;4],KG_CYAN,(200*(256-e)/256) as u32);
            }
        }
        if let Some((src,x,y)) = &self.file_drag {
            if (self.mx-*x).abs().max((self.my-*y).abs()) >= 6 {
                c.reset_clip();
                let xx = (self.mx+12).min((w-170).max(0)); let yy = (self.my+12).min((h-TASKBAR_H-30).max(0));
                c.fill_rounded(xx,yy,160,26,[5;4],KG_NAVY,235);
                tx::draw_fit(c,xx+5,yy+4,&format!("Copy: {}",src.rsplit('/').next().unwrap_or("")),Face::Regular,12,KG_TEXT,150);
            }
        }
        // Taskbar: floating Kinetic Glass dock or full-width bar (Settings).
        c.reset_clip();
        let ap = *APPEARANCE.lock();
        let (_, pal) = active_theme();
        if let Some(dp) = &self.driver_progress {
            let bw = 340.min(w - 32);
            let bh = 104;
            let bx = (w - bw - 18).max(16);
            let by = (h - TASKBAR_H - bh - 18).max(16);
            kit::themed_card(c, pal, bx, by, bw, bh, 14, ap.alpha().max(210), (ap.blur as usize).max(6), false);
            let title = match dp.state.as_str() {
                "done" => "Driver installed",
                "error" => "Driver install failed",
                "downloading" => "Downloading driver",
                "verifying" => "Verifying driver",
                _ => "Installing driver",
            };
            tx::draw_fit(c, bx + 14, by + 12, title, Face::Semibold, 14, pal.text, bw - 28);
            let sub = format!("{} ({})", dp.driver, dp.device);
            tx::draw_fit(c, bx + 14, by + 34, &sub, Face::Regular, 12, pal.text, bw - 28);
            let file_line = format!("File: {}  ({}%)", dp.file, dp.pct);
            tx::draw_fit(c, bx + 14, by + 54, &file_line, Face::Regular, 12, pal.text, bw - 28);
            let bar_w = (bw - 28).max(16);
            c.fill_rounded(bx + 14, by + 78, bar_w, 10, [5; 4], pal.control_bg(), 220);
            let fill_w = (bar_w * dp.pct as i32 / 100).max(if dp.pct > 0 { 8 } else { 0 });
            if fill_w > 0 {
                let bar_col = if dp.state == "error" { kit::RED } else { pal.accent };
                c.fill_rounded(bx + 14, by + 78, fill_w, 10, [5; 4], bar_col, 255);
            }
        }
        {
            let (x, y, ww, hh) = dock_r;
            kit::themed_card(c, pal, x, y, ww, hh, if dock { 24 } else { 22 }, ap.alpha().max(150), (ap.blur as usize).max(4), !dock);
        }
        let top = self.windows.iter().rposition(|w| !w.minimized).map(|i| self.windows[i].id);
        let t = crate::drivers::rtc::local_now();
        let (mx, my) = (self.mx, self.my);
        for &((bx, by, bw, bh), item) in &bar {
            let hover = inside((bx, by, bw, bh), mx, my);
            let (cx, cy) = (bx + bw / 2, by + bh / 2);
            if hover { c.fill_rounded(bx, by, bw, bh, [12; 4], pal.hover_tint(), 26); }
            match item {
                Tb::Start => {
                    // Start orb: the HKOS mark in a lit glass circle.
                    let r = bw.min(bh) / 2;
                    c.soft_shadow(cx - r, cy - r, 2 * r, 2 * r, r, 6, if pal.is_light() { 45 } else { 100 });
                    c.aa_disc(cx, cy, r, if pal.is_light() { pal.control_bg() } else { pal.background });
                    c.aa_ring(cx, cy, r, 2, if self.start_open || hover { pal.focus_ring() } else { pal.accent });
                    c.aa_ring(cx, cy, r - 3, 1, pal.accent2);
                    if self.start_open {
                        c.aa_disc(cx, cy, r - 4, pal.surface);
                        // Reuse the menu opening frames. No idle redraws or GPU dependency.
                        let elapsed=now.saturating_sub(self.start_at);
                        if !reduced && elapsed<220 && r>=15 {
                            let phase=hkos_kernel::glass::ease_out(elapsed,220) as i32;
                            c.aa_ring(cx,cy,r-11+phase*8/256,1,pal.accent);
                        }
                    }
                    super::brand::blit_alpha(c, &self.logo_orb, 34, cx - 17, cy - 17);
                }
                Tb::Desk(i) => {
                    let active = i == self.desks.cur; let used = self.desks.count(&self.windows, i) > 0;
                    if active { c.fill_rounded(bx, by, bw, bh, [8; 4], pal.accent, if pal.is_light() || pal.is_high_contrast() { 235 } else { 75 }); c.stroke_rounded(bx, by, bw, bh, 8, 2, pal.accent, 255); }
                    else { c.stroke_rounded(bx, by, bw, bh, 8, 1, pal.border(false), 210); }
                    let num = format!("{}", i + 1); let fh = tx::line_h(Face::Semibold, 13);
                    let act_fg = if pal.is_light() || pal.is_high_contrast() { pal.on_accent() } else { pal.text };
                    tx::draw_center(c, cx, cy - fh / 2 - 1, bw, &num, Face::Semibold, 13, if active { act_fg } else if used { pal.text } else { pal.text2 });
                    if used { c.aa_disc(cx, by + bh - 4, 2, if active { act_fg } else { pal.accent }); }
                }
                Tb::Overview => { let on = self.overview.is_some(); let col = if on || hover { pal.accent } else { pal.text }; for k in 0..4 { let (ox, oy) = ((k % 2) * 9, (k / 2) * 7); c.stroke_rounded(cx - 9 + ox, cy - 7 + oy, 8, 6, 2, 1, col, 255); } }
                Tb::Search => { c.aa_ring(cx - 2, cy - 2, 7, 2, pal.text); c.aa_line(cx + 3, cy + 3, cx + 8, cy + 8, pal.text, 2); }
                Tb::Pin(app) => {
                    if dock { app_glyph(c, app, cx, cy, 20); } else { c.fill_rounded(cx - 19, cy - 19, 38, 38, [11; 4], app_color(app), 255); c.fill_rounded(cx - 18, cy - 18, 36, 14, [10, 10, 0, 0], 0xFFFFFF, 30); app_glyph_small_tile(c, app, cx, cy); }
                    if let Some(id) = DOCK_PINS.iter().position(|p| *p == app).and_then(|i| pin_win[i]) { let mini = self.windows.iter().any(|w| w.id == id && w.minimized); if top == Some(id) { c.fill_rounded(cx - 10, by + bh + 1, 20, 3, [1; 4], pal.accent, 255); } else { c.aa_disc(cx, by + bh + 2, 2, if mini { pal.text2 } else { pal.text }); } }
                }
                Tb::Win(id) => {
                    let Some(win) = self.windows.iter().find(|w| w.id == id) else { continue; };
                    let active = Some(id) == top;
                    window_glyph(c, &win.kind, cx, cy);
                    if active { c.fill_rounded(cx - 10, by + bh + 1, 20, 3, [1; 4], pal.accent, 255); } else { c.aa_disc(cx, by + bh + 2, 2, if win.minimized { pal.text2 } else { pal.text }); }
                }
                Tb::Sound => { let col = if ap.sounds { pal.text } else { pal.text2 }; c.fill(cx - 8, cy - 3, 4, 7, col); c.aa_line(cx - 4, cy - 3, cx + 1, cy - 8, col, 2); c.aa_line(cx - 4, cy + 4, cx + 1, cy + 9, col, 2); c.fill(cx + 1, cy - 8, 2, 17, col); if ap.sounds { c.aa_line(cx + 6, cy - 4, cx + 8, cy, col, 1); c.aa_line(cx + 8, cy, cx + 6, cy + 4, col, 1); c.aa_disc(cx + 10, cy - 9, 3, pal.warning); } else { c.aa_line(cx + 5, cy - 4, cx + 11, cy + 4, col, 1); } }
                Tb::Bell => {
                    c.fill_rounded(cx - 7, cy - 7, 14, 13, [7, 7, 1, 1], pal.text, 255); c.fill_rounded(cx - 6, cy - 6, 12, 11, [6, 6, 1, 1], pal.card_fill(), 255); c.fill(cx - 9, cy + 5, 18, 2, pal.text); c.aa_disc(cx, cy + 9, 2, pal.text);
                    let unread = self.notif_center.unread_count();
                    if unread > 0 {
                        c.aa_disc(cx + 8, cy - 8, 7, pal.error);
                        let badge = if unread > 9 { "9+".into() } else { format!("{}", unread) };
                        tx::draw_center(c, cx + 8, cy - 14, 14, &badge, Face::Semibold, 10, hkos_kernel::theme::Colors::on_color(pal.error));
                    }
                }
                Tb::Net => { let state = crate::net::connection_state(); let up = state == "Connected"; net_glyph(c, cx, cy + 5, if up { pal.text } else { pal.text2 }); if state == "Configuring" { c.aa_disc(cx + 9, cy - 8, 3, pal.warning); } else if !up { c.aa_line(cx - 8, cy - 8, cx + 8, cy + 8, pal.warning, 2); } }
                Tb::Clock => {
                    tx::draw_center(c, cx, cy - tx::line_h(Face::Semibold, 15) + 2, bw - 6, &self.clock, Face::Semibold, 15, pal.text);
                    let d = super::widgets::date_text(&t); let short: Vec<&str> = d.split(' ').collect();
                    let s = if short.len() == 4 { format!("{}, {} {} {}", &short[0][..3.min(short[0].len())], short[1], &short[2][..3.min(short[2].len())], short[3]) } else { d.clone() };
                    tx::draw_center(c, cx, cy + 3, bw - 6, &s, Face::Regular, 12, pal.text2);
                }
            }
        }
        if self.overview.is_some() { self.draw_overview(); }
        let hub_r = self.smart_hub_rect();
        let notif_r = self.notif_drawer_rect();
        let (total_list, cap_list) = self.start_list_metrics();
        let c = &mut self.canvas;
        if self.start_open {
            let e = if reduced { 256 } else { hkos_kernel::glass::ease_out(now.saturating_sub(self.start_at), 220) as i32 };
            let dy = (256 - e) * 30 / 256;
            menu.1 += dy;
            c.set_clip(0, 0, w, h - TASKBAR_H);
            draw_start(c, menu, dy, self.start_cat, &start_items, self.start_hover, &self.start_query, self.start_sel, self.start_scroll, total_list, cap_list);
            c.reset_clip();
        }
        if self.smart_hub_open {
            let (hx, hy, hw, hh) = hub_r;
            let light=reduced || self.frame_pressure>=8 || ap.blur==0;
            let inner_a = if pal.is_light() || pal.is_high_contrast() { 235 } else { 110 };
            kit::themed_card(c, pal, hx, hy, hw, hh, 20, if light { 255 } else { ap.alpha().max(185) }, if light { 0 } else { ap.blur as usize }, true);
            tx::draw(c, hx + 20, hy + 14, "Smart Hub  (Super+Space)", Face::Semibold, 15, pal.accent);
            let (sx, sy, sw, sh) = (hx + 18, hy + 42, hw - 36, 40);
            c.fill_rounded(sx, sy, sw, sh, [14; 4], pal.control_bg(), inner_a);
            c.stroke_rounded(sx, sy, sw, sh, 14, 1, pal.accent, 230);
            if self.hub_focus==0 { kit::focus_ring(c, pal, sx, sy, sw, sh, 14); }
            let ty = sy + (sh - tx::line_h(Face::Regular, 14)) / 2;
            if self.smart_hub_query.is_empty() {
                tx::draw_fit(c, sx + 14, ty, "Search apps, files, https://, ?ai, @contact, =calc\u{2026}", Face::Regular, 14, pal.text2, sw - 28);
            } else {
                let end_x = tx::draw_fit(c, sx + 14, ty, &self.smart_hub_query, Face::Regular, 14, pal.text, sw - 28);
                if self.hub_focus==0 && (reduced || (now / 500) % 2 == 0) { c.fill(end_x + 2, ty + 2, 2, tx::line_h(Face::Regular, 14) - 4, pal.accent); }
            }
            let intent_label = match self.smart_hub.classify_query(&self.smart_hub_query) {
                Some(hkos_kernel::smart_hub::HubIntent::LaunchApp(a)) => format!("Intent: Launch App \u{203a} {}", a),
                Some(hkos_kernel::smart_hub::HubIntent::FindFile(f)) => format!("Intent: Find File \u{203a} {}", f),
                Some(hkos_kernel::smart_hub::HubIntent::OpenUrl(u)) => format!("Intent: Open URL \u{203a} {}", u),
                Some(hkos_kernel::smart_hub::HubIntent::WebSearch(q)) => format!("Intent: Web Search \u{203a} {}", q),
                Some(hkos_kernel::smart_hub::HubIntent::AskAi(p)) => format!("Intent: Ask AI \u{203a} {}", p),
                Some(hkos_kernel::smart_hub::HubIntent::MessageContact { contact, .. }) => format!("Intent: Message @{}", contact),
                Some(hkos_kernel::smart_hub::HubIntent::QuickCalc(e)) => format!("Intent: Quick Calc \u{203a} {}", e),
                None => "Pinned Quick Actions (Enter to run, Esc to close)".into(),
            };
            tx::draw_fit(c, hx + 20, hy + 94, &intent_label, Face::Regular, 13, pal.accent, hw - 40);
            tx::draw(c, hx + 20, hy + 116, "Pinned", Face::Semibold, 13, pal.text2);
            for (i,act) in self.smart_hub.pinned_actions().iter().enumerate(){
                let rect=hkos_kernel::smart_hub::pinned_rect(hub_r,i);
                let (ax,ay,aw,ah)=rect;
                let hv=inside(rect,mx,my);
                c.fill_rounded(ax,ay,aw,ah,[10;4],if hv {pal.accent}else{pal.control_bg()},if hv {55}else{inner_a});
                c.stroke_rounded(ax,ay,aw,ah,10,1,if hv {pal.accent}else{pal.border(false)},220);
                if self.hub_focus==i+1 {
                    kit::focus_ring(c, pal, ax, ay, aw, ah, 10);
                    c.fill_rounded(ax+3,ay+5,3,ah-10,[1;4],pal.accent,255);
                }
                if hv {c.fill_rounded(ax+3,ay+5,3,ah-10,[1;4],pal.accent,235);}
                tx::draw_fit(c,ax+10,ay+(ah-tx::line_h(Face::Regular,13))/2,act.label,Face::Regular,13,pal.text,aw-18);
            }
        }
        if self.notif_open {
            let (nx, ny, nw, nh) = notif_r;
            let inner_a = if pal.is_light() || pal.is_high_contrast() { 235 } else { 100 };
            kit::themed_card(c, pal, nx, ny, nw, nh, 18, ap.alpha().max(185), (ap.blur as usize).max(6), true);
            tx::draw(c, nx + 16, ny + 16, "Notifications", Face::Semibold, 16, pal.text);
            let dnd = self.notif_center.is_dnd();
            let dnd_bg = if dnd { pal.accent2 } else { pal.control_bg() };
            c.fill_rounded(nx + nw - 178, ny + 14, 82, 28, [8; 4], dnd_bg, 235);
            tx::draw_center(c, nx + nw - 137, ny + 20, 78, if dnd { "DND: ON" } else { "DND: OFF" }, Face::Semibold, 12, if dnd { hkos_kernel::theme::Colors::on_color(dnd_bg) } else { pal.text });
            c.fill_rounded(nx + nw - 90, ny + 14, 76, 28, [8; 4], pal.control_bg(), 235);
            tx::draw_center(c, nx + nw - 52, ny + 20, 72, "Clear All", Face::Regular, 12, pal.text);
            c.fill(nx + 12, ny + 48, nw - 24, 1, pal.divider());
            if self.notif_center.items().is_empty() {
                tx::draw_center(c, nx + nw / 2, ny + 96, nw - 24, "No notifications", Face::Regular, 14, pal.text2);
            } else {
                for (i, n) in self.notif_center.items().iter().rev().enumerate() {
                    let iy = ny + 58 + i as i32 * 64;
                    if iy + 56 > ny + nh - 10 { break; }
                    c.fill_rounded(nx + 12, iy, nw - 24, 56, [10; 4], pal.control_bg(), if n.read { inner_a * 2 / 3 } else { inner_a });
                    if !n.read { c.aa_disc(nx + 24, iy + 18, 4, pal.accent); }
                    tx::draw_fit(c, nx + 34, iy + 9, &n.title, Face::Semibold, 13, pal.text, nw - 54);
                    tx::draw_fit(c, nx + 34, iy + 29, &n.body, Face::Regular, 12, pal.text2, nw - 54);
                }
            }
        }
        let since = now.saturating_sub(self.desk_at);
        if self.desk_at != 0 && since < 1000 {
            let a = if reduced || since < 700 { 255 } else { (255 - (since - 700) * 255 / 300) as u32 };
            let label = format!("{}  ·  {} of {}", self.desk_names[self.desks.cur], self.desks.cur + 1, WS);
            let (pw, ph) = ((tx::measure(&label, Face::Semibold, 18) + 48).clamp(260, w - 40), 86); let (px, py) = ((w - pw) / 2, (h - ph) / 2 - 40);
            c.fill_rounded(px, py, pw, ph, [18; 4], pal.surface, if pal.is_light() || pal.is_high_contrast() { a } else { a * 230 / 255 });
            c.stroke_rounded(px, py, pw, ph, 18, if pal.is_high_contrast() { 2 } else { 1 }, pal.accent, a);
            tx::draw_center(c, w / 2, py + 12, pw - 20, &label, Face::Semibold, 18, pal.text);
            let n = hkos_kernel::workspaces::COUNT as i32; let sx = w / 2 - (n * 34 - 6) / 2;
            for i in 0..n { let act = i as usize == self.desks.cur; c.fill_rounded(sx + i * 34, py + 50, 28, 18, [5; 4], if act { pal.accent } else { pal.control_bg() }, if act { a } else { a * 180 / 255 }); }
        }
        if !reduced && now.saturating_sub(self.press.0) < 240 { kit::themed_ripple(c, pal, self.press.1, self.press.2, now - self.press.0); }
        if let Some(m) = &self.context { c.reset_clip(); let ch = m.items.len() as i32 * m.row_h + 12; c.fill_rounded(m.x, m.y, m.w, ch, [8; 4], pal.surface, 255); c.stroke_rounded(m.x, m.y, m.w, ch, 8, if pal.is_high_contrast() { 2 } else { 1 }, pal.border(true), 255); for (i, (label, _)) in m.items.iter().enumerate() { if i == m.selected || inside((m.x, m.y + 6 + i as i32 * m.row_h, m.w, m.row_h), self.mx, self.my) { c.fill_rounded(m.x + 4, m.y + 6 + i as i32 * m.row_h, m.w - 8, m.row_h, [5; 4], pal.accent, 52); } tx::draw_fit(c, m.x + 12, m.y + 6 + (m.row_h - 16) / 2 + i as i32 * m.row_h, label, Face::Regular, 14, pal.text, m.w - 24); } }
        let toasts = self.notif_center.active_toasts();
        if !toasts.is_empty() && !self.notif_open {
            c.reset_clip();
            let ipal = super::gallery::GalleryHost::icon_palette(pal);
            let tw = 310.min(w - 32);
            let tx0 = (w - tw - 16).max(16);
            let mut ty0 = h - TASKBAR_H - 12;
            for n in toasts.iter().rev().take(2) {
                let th = 58;
                ty0 -= th + 8;
                if ty0 < 16 { break; }
                c.fill_rounded(tx0, ty0, tw, th, [12; 4], pal.surface, 245);
                let edge_c = match n.priority {
                    hkos_kernel::notifications::NotifPriority::Critical => pal.error,
                    hkos_kernel::notifications::NotifPriority::Warning => pal.warning,
                    _ => pal.accent,
                };
                c.stroke_rounded(tx0, ty0, tw, th, 12, 2, edge_c, 255);
                super::brand::draw_icon(c, super::brand::IconId::NotificationBell, 18, tx0 + 10, ty0 + 10, &ipal);
                tx::draw_fit(c, tx0 + 34, ty0 + 8, &n.title, Face::Semibold, 13, pal.text, tw - 44);
                tx::draw_fit(c, tx0 + 34, ty0 + 28, &n.body, Face::Regular, 12, pal.text2, tw - 44);
            }
        }
        self.wm.draw_switcher(&mut self.canvas, pal, w, h);
        self.a11y.draw_osk(&mut self.canvas, pal, w, h);
        self.a11y.draw_reader_banner(&mut self.canvas, pal, w);
        self.draw_display();
        if self.snip.is_some() || self.capture_pending.is_some() { self.snip_frame(); }
        self.place_cursor();
        fb::present(&self.canvas);
        // Creation may precede the first focused frame by seconds on software displays.
        let presented = self.focused().and_then(|w| match &w.kind {
            Kind::Win32 { pid, hwnd } if !self.start_open && self.context.is_none() => Some((*pid, *hwnd)),
            _ => None,
        });
        if self.presented_win32 != presented {
            self.presented_win32 = presented;
            if let Some((pid, hwnd)) = presented {
                crate::kprintln!("HKOS_WIN_PRESENT pid={} hwnd={:#x}", pid, hwnd);
            }
        }
    }
}

fn about_text() -> String {
    let f = crate::FEATURES.get().copied().unwrap_or_default();
    format!("HashKineticOS {} (preview)\n\nCreated by Marco Pascalini — an independent operating system written in Rust.\n\nCPU: {}\nOnline processors: {}\n\nCapabilities (preview):\n- Native HKFS2 persistence & in-OS GPT installer (UEFI/BIOS)\n- Selected Linux ELF64 & Windows PE32/PE32+ compatibility\n- Hardware, driver, and runtime coverage is actively expanding; not all third-party apps or devices are supported yet.",
        env!("CARGO_PKG_VERSION"), crate::arch::cpu::brand_str(&f), crate::arch::percpu::ONLINE.load(Ordering::Relaxed))
}

fn sysinfo_text() -> String {
    let st = crate::mm::frame::stats();
    let f = crate::FEATURES.get().copied().unwrap_or_default();
    let mut s = format!("Processor: {}\nVendor: {}  family {} model {}\nOnline CPUs: {}\nNX: {}  SMEP: {}  SMAP: {}  x2APIC: {}  invariant TSC: {}\n\nMemory: {} MiB total, {} MiB free\nKernel heap objects: {}\nUptime: {} s   Context switches: {}\n\nDevices (PCI):\n",
        crate::arch::cpu::brand_str(&f), core::str::from_utf8(&f.vendor).unwrap_or("?"), f.family, f.model, crate::arch::percpu::ONLINE.load(Ordering::Relaxed),
        f.nx, f.smep, f.smap, f.x2apic, f.invariant_tsc, st.total * 4 / 1024, st.free * 4 / 1024, crate::mm::heap::live_objects(),
        crate::time::uptime_ms() / 1000, crate::sched::SWITCHES.load(Ordering::Relaxed));
    s.push_str("  Configuration: legacy PCI segment 0; ECAM native 8/16/32-bit read API; probe opt-in\n");
    let (matched, mismatch, unavailable) = crate::drivers::pci::ecam_check();
    s.push_str(&format!("  ECAM pages mapped at boot: {} (no ECAM write callers)\n", crate::drivers::pci::ecam_mapped()));
    s.push_str(&format!("  ECAM probe enabled: {} | matched {} mismatch {} unavailable {}\n", cfg!(feature = "ecam-probe"), matched, mismatch, unavailable));
    for a in crate::acpi::mcfg_allocations() { s.push_str(&format!("  MCFG segment {} buses {}-{} base {:#x}\n", a.segment, a.start, a.end, a.base)); }
    let (reserved, registered, retired, published, in_flight) = crate::drivers::msi_vector_counts();
    s.push_str(&format!("  MSI vectors: {} reserved, {} registered, {} retired, {} published, {} callbacks in flight, 127 total (retired not reusable; activation blocked)\n", reserved, registered, retired, published, in_flight));
    if let Some((cpu, pending, servicing)) = crate::arch::apic::local_msi_snapshot() {
        s.push_str(&format!("  Local APIC {} MSI-range sample: {} pending, {} in service (local only; not drain proof)\n", cpu, pending, servicing));
    } else { s.push_str("  Local APIC MSI-range sample unavailable\n"); }
    s.push_str("  Per-CPU MSI samples (asynchronous; not drain proof):\n");
    for index in 0..crate::arch::percpu::MAX_CPUS {
        if let Some(cpu) = crate::arch::percpu::get(index) {
            if !cpu.online.load(Ordering::Acquire) { continue; }
            let tick = cpu.ticks.load(Ordering::Relaxed);
            match crate::arch::apic::cpu_msi_sample(index, tick) {
                Some((p, q, age)) if age <= 20 => s.push_str(&format!("    CPU {} APIC {}: {} pending, {} in service, age {} local ticks\n", index, cpu.apic_id, p, q, age)),
                _ => s.push_str(&format!("    CPU {} APIC {}: sample unavailable or stale\n", index, cpu.apic_id)),
            }
        }
    }
    let epoch = crate::arch::apic::msi_observation_epoch();
    let members = crate::arch::apic::msi_participants();
    let online_before = crate::arch::apic::msi_online_mask();
    let expected = members.count_ones();
    let mut summary = hkos_kernel::msi::ObservationSummary::default();
    for index in 0..crate::arch::percpu::MAX_CPUS {
        if members & (1u64 << index) == 0 { continue; }
        if let Some((p, q)) = crate::arch::apic::msi_epoch_bitmap(index, epoch) {
            summary.add(index, members, p, q);
        }
    }
    let acknowledged = summary.acknowledged.count_ones();
    let pending = summary.pending;
    let servicing = summary.servicing;
    let mut observed_vectors = alloc::vec::Vec::new();
    for vector in 0x60u8..0xe0 {
        if let Some((word, mask)) = hkos_kernel::msi::observation_vector_bit(vector) {
            if summary.active[word] & mask != 0 { observed_vectors.push(vector); }
        }
    }
    let open = crate::arch::apic::msi_observation_open(epoch);
    let clock = crate::arch::apic::msi_clock_open(epoch);
    let online_after = crate::arch::apic::msi_online_mask();
    if epoch != crate::arch::apic::msi_observation_epoch() || members != crate::arch::apic::msi_participants() {
        s.push_str("  MSI observation generation changed during collection; retry\n");
    } else {
        let state = if epoch == 0 || expected == 0 { "unavailable" }
            else if members != online_before || members != online_after { "CPU participation changed; invalid observation" }
            else if crate::arch::apic::msi_clock_fault() { "clock fault; invalid observation" }
            else if summary.complete(members) { "all observed (asynchronous)" }
            else if open { "awaiting CPUs" } else { "deadline expired" };
        if crate::arch::apic::msi_clock_fault() { s.push_str("  MSI HPET progress fault latched until reboot\n"); }
        s.push_str(match clock {
            Some(true) => "  MSI independent HPET deadline: open\n",
            Some(false) => "  MSI independent HPET deadline: expired or counter invalid\n",
            None => "  MSI independent clock unavailable; BSP timer only\n",
        });
        s.push_str(&format!("  MSI vectors observed active (diagnostic): {:02x?}; missing CPU mask {:#x}\n", observed_vectors, members & !summary.acknowledged));
        s.push_str(&format!("  MSI observation generation {}: {}/{} CPUs acknowledged; {}; observed {} pending, {} in service (not drain proof)\n", epoch, acknowledged, expected, state, pending, servicing));
    }
    let request = crate::arch::apic::current_msi_request();
    if request != 0 {
        match crate::arch::apic::msi_request_status(request) {
            Some((members, ack, active)) => s.push_str(&format!("  MSI owner-bound request vector {:#x}: CPUs {:#x}, acknowledged {:#x}, active {:#x} (diagnostic only)\n", request as u8, members, ack, active)),
            None => s.push_str("  MSI request CPU masks unavailable\n"),
        }
        if let Some((members, active)) = crate::arch::apic::msi_request_completion(request) {
            s.push_str(&format!("  MSI historical completion (owner may retrieve or consume via HAL): CPUs {:#x}, active {:#x} (not current state or drain proof)\n", members, active));
        }
        s.push_str(&format!("  MSI request state: {} (diagnostic only)\n", crate::arch::apic::msi_request_state(request)));
    } else { s.push_str("  MSI owner-bound diagnostic request: none\n"); }
    let (res_total, res_claimed, res_conflicts) = crate::drivers::pci::resource_counts();
    s.push_str(&format!("PCI resource registry: {} functions, {} owned, {} conflicts\n", res_total, res_claimed, res_conflicts));
    for bw in crate::drivers::pci::bridge_windows() {
        s.push_str(&format!("  Bridge {:02x}:{:02x}.{} sec={}..={} io={:x?} mem={:x?} pref={:x?}\n",
            bw.bus, bw.dev, bw.func, bw.secondary, bw.subordinate, bw.windows.io, bw.windows.mem, bw.windows.pref));
    }
    s.push_str("Native driver setup (detected / probe result):\n");
    s.push_str(&crate::drivers::pnp::report());
    let pci_devices = crate::drivers::pci::DEVICES.lock().clone();
    for d in &pci_devices {
        let owner_label = crate::drivers::pci::device_owner(d).unwrap_or("unclaimed");
        s.push_str(&format!("  {:02x}:{:02x}.{} {:04x}:{:04x} {} | candidate: {} | owner: {}\n", d.bus, d.dev, d.func, d.vendor, d.device, crate::drivers::pci::class_name(d.class, d.subclass), crate::drivers::pci::candidate(d), owner_label));
        if let Some(exts) = crate::drivers::pci::trusted_extents(d) {
            for ext in exts.iter().flatten() {
                s.push_str(&format!("    BAR{}: {:?} base={:#x} size={:#x} pref={}\n", ext.bar_index, ext.kind, ext.base, ext.size, ext.prefetchable));
            }
        }
        let caps = crate::drivers::pci::interrupt_caps(d);
        s.push_str(&format!("    MSI: {} | MSI-X: {} (discovery only; hardware activation gated)\n", caps.msi.is_some(), caps.msix.is_some()));
        if let Some(x) = caps.msix {
            if let Some(bars) = crate::drivers::pci::bar_descriptors(d) {
                s.push_str(&format!("    Table BAR {:?}; PBA BAR {:?}\n", bars[x.table_bar as usize], bars[x.pba_bar as usize]));
            } else { s.push_str("    BAR descriptors unavailable or changed\n"); }
            s.push_str(&format!("    MSI-X table: BAR{} + {:#x}, {} entries; PBA: BAR{} + {:#x}, {} bytes (MMIO requires exclusive device owner)\n", x.table_bar, x.table_offset, x.table_size, x.pba_bar, x.pba_offset, ((u32::from(x.table_size) + 63) / 64) * 8));
        }
        if let Some(c) = crate::drivers::pci::interrupt_controls(d) {
            s.push_str(&format!("    INTx disabled {} asserted {}; MSI enabled {:?}; MSI-X (enabled, function masked) {:?} (diagnostic, None = unknown)\n", c.intx_disabled, c.intx_asserted, c.msi_enabled, c.msix_enabled_masked));
            if let Some(v) = c.msi_vector_state {
                s.push_str(&format!("    MSI enabled vectors {} implemented {:08x} masked {:08x} pending {:08x} (diagnostic only)\n", v.enabled_vectors, v.implemented_mask, v.masked, v.pending));
            } else { s.push_str("    MSI per-vector state unsupported or unknown\n"); }
        } else { s.push_str("    PCI interrupt controls unavailable or changed\n"); }
        if let Some(r) = crate::aml::route_for_any(d.bus, d.dev, d.func) {
            s.push_str(&format!("    INTx GSI {} ({})\n", r.gsi, if r.bridge_local { "bridge-local AML _PRT route" } else if r.swizzled { "bridge-swizzled AML route" } else { "AML root route" }));
        }
    }
    let (attempts, unavailable, truncated)=crate::drivers::pci::segment_scan();
    s.push_str(&format!("Nonzero segment diagnostic scan: enabled {} attempts {} unavailable {} truncated {}\n",cfg!(feature="ecam-segment-scan"),attempts,unavailable,truncated));
    for d in crate::drivers::pci::segment_devices() {s.push_str(&format!("  {:04x}:{:02x}:{:02x}.{} {:04x}:{:04x} (diagnostic; no driver binding)\n",d.segment,d.bus,d.dev,d.func,d.vendor,d.device));}
    let (sci_on, sci_gsi, sci_irqs, pwr_btn, slp_btn) = crate::acpi::sci_stats();
    if let Some(e) = crate::acpi::fixed_event_layout() {
        s.push_str(&format!("\nACPI events: SCI {} | reduced hardware {}\nLegacy PM1a {:?}, PM1b {:?}, length {}\nFixed power button: {} | fixed sleep button: {}\nSCI active: {} (GSI {}, irqs {}, power presses {}, sleep presses {})\n", e.sci, e.hardware_reduced, e.pm1a, e.pm1b, e.event_len, e.power_button_fixed, e.sleep_button_fixed, sci_on, sci_gsi, sci_irqs, pwr_btn, slp_btn));
    } else { s.push_str("\nACPI fixed event layout unavailable\n"); }
    if let Some(g) = crate::acpi::gpe_layout() {
        s.push_str(&format!("ACPI GPE blocks: GPE0 {:?} ({}B), GPE1 {:?} ({}B, base {})\n", g.gpe0_port, g.gpe0_bytes, g.gpe1_port, g.gpe1_bytes, g.gpe1_base));
    }
    let aml_tz = crate::power_state::aml_temps();
    if aml_tz.is_empty() {
        s.push_str(&format!("Thermal: CPU DTS {:?} mC (no AML ThermalZone _TMP)\n", crate::power_state::last_cpu_temp()));
    } else {
        for (path, mc) in &aml_tz { s.push_str(&format!("Thermal {}: {}.{} C\n", path, mc / 1000, (mc.abs() % 1000) / 100)); }
    }
    let bats = crate::power_state::batteries();
    if bats.is_empty() {
        s.push_str("Battery: none detected (AC/desktop fallback)\n");
    } else {
        for (path, b) in &bats {
            s.push_str(&format!("Battery {}: {} cap={} mWh rate={} mW volt={} mV\n", path, if b.charging { "charging" } else if b.discharging { "discharging" } else { "idle" }, b.remaining_capacity, b.present_rate, b.present_voltage));
        }
    }
    s.push_str(&format!("Active legacy interrupt GSIs: {:?} (exclusive reservation before activation)\n", crate::drivers::active_legacy_gsis()));
    s.push_str(&format!("Active shared GSIs (GSI, callbacks): {:?}\n", crate::drivers::active_shared_gsis()));
    s.push_str(&format!("SCI routing: {}\n", crate::acpi::sci_route_diagnostic()));
    if let Some(e) = crate::acpi::fixed_event_layout() { s.push_str(&format!("SCI registered callbacks: {:?} (max 4; explicit sharing only)\n", crate::drivers::irq_handler_count(e.sci as u32))); }
    if let Some((w,h)) = super::fb::size() { s.push_str(&format!("\nDisplay: {} x {} (active framebuffer)\n", w,h)); }
    let gs = crate::drivers::virtio_gpu::stats();
    s.push_str(&format!("Graphics: {} (CPU rasterization)\nPresents: {}  Skipped: {}  Uploaded: {} KiB  Failures: {}\n", crate::drivers::display::backend_name(), gs.frames, gs.skipped, gs.bytes / 1024, gs.failures));
    s.push_str(&format!("\nSource SHA-256: {}\n", env!("HKOS_SOURCE_SHA256")));
    s.push_str(&format!("\nKernel build: {}\nSecurity entropy: {}\n", env!("HKOS_BUILD_ID"), crate::random::status()));
    if crate::random::status() != "hardware-seeded" { s.push_str("Secure random and new password creation require trusted entropy.\n"); }
    s.push_str(&format!("\nNetwork:\n{}\n", crate::net::info()));
    s.push_str(&format!("\nPackage index: {}\n", if crate::fs::lookup("/var/lib/hk/Packages").is_ok() { "present (use hk update to refresh; see storage status for sync errors)" } else { "not downloaded" }));
    if !crate::fs::persist::mounted() {
        s.push_str(&format!("\nLive RAM storage: temporary files; per-user quota {} MiB; free physical RAM {} MiB; changes lost on reboot.\n", crate::fs::user_quota() / (1024 * 1024), crate::mm::frame::stats().free / 256));
    }
    s.push_str("\nPhysical disks (including unmounted):\n");
    {
        let disks = crate::drivers::block::DISKS.lock();
        let mut count = 0;
        for (i, disk) in disks.iter().enumerate() {
            let disk = disk.lock();
            if disk.sectors() == 0 { continue; }
            count += 1;
            s.push_str(&format!("  Disk {}: {}\n", i, disk.describe()));
        }
        if count == 0 { s.push_str("  No block devices detected.\n"); }
    }
    s.push_str(&format!("\nPersistent storage: {}\nDrives:\n{}", crate::fs::persist::STATUS.lock().clone(), hkos_kernel::drive_letters::list_text(&crate::fs::foreign::drives())));
    s
}

/// Kinetic Glass desktop icons: frosted tile, vector icon pipeline (`ui::brand::draw_icon`), hover lift and selection ring.
fn draw_icon(c: &mut Canvas, i: Icon, x: i32, y: i32, selected: bool, hover: bool) {
    let pal = kit::active_colors();
    let effects = visual_settings();
    let lift = if hover && effects.animations_enabled && !Desktop::reduced() && !pal.is_high_contrast() { 2 } else { 0 };
    let (tx, ty) = (x + 16, y + 2 - lift);
    let eb = if hover || selected { effective_blur(4) } else { 0 };
    if effects.shadows_enabled && !pal.is_high_contrast() && !Desktop::reduced() {
        c.fill_rounded(tx+1,ty+3,40,40,[10;4],0x061831,if hover {100} else {55});
    }
    if eb > 0 && !pal.is_light() && !pal.is_high_contrast() { c.blur(tx, ty, 40, 40, eb); }
    let tile_bg = if pal.is_light() || pal.is_high_contrast() { pal.surface } else if hover { 0x1A3A6A } else { KG_NAVY };
    c.tint(tx, ty, 40, 40, tile_bg, if pal.is_light() || pal.is_high_contrast() { 235 } else { 150 });
    c.round_rect(tx, ty, 40, 40, 10, if hover || selected { pal.focus_ring() } else { pal.border(false) });
    if hover { c.round_rect(tx - 1, ty - 1, 42, 42, 11, pal.accent); }
    let id = match i {
        Icon::Computer => super::brand::IconId::Computer,
        Icon::Documents => super::brand::IconId::FolderHome,
        Icon::Network => super::brand::IconId::NetworkEthernet,
        Icon::Terminal => super::brand::IconId::Terminal,
        Icon::Install => super::brand::IconId::DriveInternal,
        Icon::Recycle => super::brand::IconId::RecycleBinEmpty,
    };
    let ipal = super::gallery::GalleryHost::icon_palette(pal);
    super::brand::draw_icon(c, id, 24, tx + 8, ty + 8, &ipal);
    let label = icon_label(i);
    if selected { c.fill_rounded(x - 8, y + 43, 88, 38, [6; 4], pal.accent, 60); c.stroke_rounded(x - 8, y + 43, 88, 38, 6, 1, pal.focus_ring(), 255); }
    // Up to two centred lines; only a label longer than that is shortened.
    let lines = tx::wrap(label, Face::Regular, 13, 84);
    let lh = tx::line_h(Face::Regular, 13);
    for (k, l) in lines.iter().take(2).enumerate() {
        let l = if k == 1 && lines.len() > 2 { tx::fit(&alloc::format!("{} {}", l, lines[2..].join(" ")), Face::Regular, 13, 84) } else { l.clone() };
        let ly = y + 46 + k as i32 * lh;
        tx::draw_center(c, x + 37, ly + 1, 88, &l, Face::Regular, 13, 0x000000);
        tx::draw_center(c, x + 36, ly, 88, &l, Face::Regular, 13, 0xFFFFFF);
    }
}

fn load_debian_packages_into_store(store: &mut hkos_kernel::software_home::SoftwareHomeStore) {
    let Ok(bytes) = crate::fs::read_all("/var/lib/hk/Packages") else { return; };
    let Ok(text) = core::str::from_utf8(&bytes) else { return; };
    let mut added = 0usize;
    for stanza in text.split("\n\n") {
        if added >= 200 { break; }
        let mut size = 0u64;
        let (mut pkg, mut ver, mut sec) = ("", "1.0", "Linux");
        for line in stanza.lines() {
            if let Some(v) = line.strip_prefix("Package: ") { pkg = v.trim(); }
            else if let Some(v) = line.strip_prefix("Version: ") { ver = v.trim(); }
            else if let Some(v) = line.strip_prefix("Section: ") { sec = v.trim(); }
            else if let Some(v) = line.strip_prefix("Size: ") { size = v.trim().parse::<u64>().unwrap_or(0).div_ceil(1024); }
        }
        if pkg.is_empty() || store.browse(None, false, "").iter().any(|l| l.id == pkg) { continue; }
        store.add_listing(hkos_kernel::software_home::StoreListing {
            id: String::from(pkg), name: String::from(pkg), version: String::from(ver),
            source: hkos_kernel::software_home::StoreSource::LinuxRepo,
            price: hkos_kernel::software_home::PriceModel::Free, size_kb: size, category: String::from(sec),
        });
        added += 1;
    }
}

fn draw_window(c: &mut Canvas, w: &Window, focused: bool, installer_text: Option<String>, store: &hkos_kernel::software_home::SoftwareHomeStore, store_query: &str, player: &hkos_kernel::media_player::YouTubePlayer, daily: &DailyAppsState) {
    c.reset_clip();
    let ap = *APPEARANCE.lock();
    let (_, pal) = active_theme();
    let inner_a = if pal.is_light() || pal.is_high_contrast() { 235 } else { 95 };
    // Kinetic Glass window: theme-driven card, divider, titlebar, and window controls.
    kit::themed_card(c, pal, w.x, w.y, w.w, w.h, 12, if focused { ap.alpha() } else { ap.alpha() * 9 / 10 }, ap.blur as usize, focused);
    c.fill(w.x + 12, w.y + TITLE_H - 1, w.w - 24, 1, pal.divider());
    let cy = w.y + TITLE_H / 2;
    let bx = w.x + w.w - 22;
    let title_disp = if w.protected { format!("{} [Protected]", w.title) } else { w.title.clone() };
    tx::draw_fit(c, w.x + 16, w.y + (TITLE_H - tx::line_h(Face::Semibold, 15)) / 2, &title_disp, Face::Semibold, 15, if focused { pal.text } else { pal.text2 }, w.w - 130);
    // Antialiased controls: close, maximize, minimize.
    let close_fg = hkos_kernel::theme::Colors::on_color(pal.error);
    c.aa_disc(bx, cy, 9, pal.error); c.aa_line(bx - 3, cy - 3, bx + 3, cy + 3, close_fg, 1); c.aa_line(bx - 3, cy + 3, bx + 3, cy - 3, close_fg, 1);
    c.aa_ring(bx - 28, cy, 9, 1, pal.text2); c.stroke_rounded(bx - 32, cy - 4, 9, 9, 2, 1, pal.text, 230);
    c.aa_ring(bx - 56, cy, 9, 1, pal.text2); c.fill(bx - 60, cy, 9, 2, pal.text);
    let (ix, iy, iw, ih) = (w.x + 2, w.y + TITLE_H, w.w - 4, w.h - TITLE_H - 2);
    c.set_clip(ix, iy, iw, ih - 6);
    match &w.kind {
        Kind::Terminal => {
            if !pal.is_light() { c.tint(ix, iy, iw, ih, 0x030712, 150); } else { c.fill(ix, iy, iw, 40, pal.surface); }
            // Display controls are local to the graphical console, not separate sessions.
            let font = TERM_FONT.load(Ordering::Relaxed) as i32;
            let light = TERM_LIGHT.load(Ordering::Relaxed) != 0 || pal.is_light();
            for (i, label) in ["Smaller", "Larger", "Theme", "Latest", "Stop", "Hold", "Jobs"] .iter().enumerate() {
                let x = ix + 10 + i as i32 * 76;
                c.fill_rounded(x, iy + 6, 70, 26, [6; 4], pal.control_bg(), 255);
                tx::draw_fit(c, x + 7, iy + 12, label, Face::Regular, 12, if i == 4 && !crate::console::foreground_active() { pal.text2 } else { pal.text }, 60);
            }
            tx::draw_fit(c, ix + 548, iy + 12, if crate::console::foreground_active() { "Foreground | Input checkpoint | Hold" } else { "Drag select | Right-click copy | Ctrl+V | shellselftest" }, Face::Regular, 12, pal.text2, (iw - 558).max(0));
            c.fill(ix + 10, iy + 38, iw - 20, 1, pal.divider());
            let (iy, ih) = (iy + 40, ih - 40);
            if light { c.fill(ix, iy, iw, ih, 0xE8EDF4); }
            let lh = tx::line_h(Face::Mono, font); let cw = tx::mono_w(font);
            let rows = (((ih - 16) / lh).max(1) as usize).min(crate::console::ROWS); let cols = (((iw - 20) / cw).max(1) as usize).min(crate::console::COLS);
            if focused { crate::console::set_dimensions(rows, cols); }
            let g = crate::console::GRID.lock();
            let mut vis: Vec<&[crate::console::Cell]> = Vec::new();
            let back = TERM_SCROLL.load(Ordering::Relaxed).min(g.lines.len().saturating_sub(rows));
            TERM_SCROLL.store(back, Ordering::Relaxed);
            let start = g.lines.len().saturating_sub(rows + 2 + back);
            for l in g.lines.iter().skip(start).take(g.lines.len() - start - back) { if l.is_empty() { vis.push(&l[..]); } else { for ch in l.chunks(cols) { vis.push(ch); } } }
            let skip = vis.len().saturating_sub(rows);
            for (r, line) in vis.iter().skip(skip).enumerate() {
                let content: alloc::string::String = line.iter().map(|cell|cell.ch).collect(); let s=content.as_str();
                let y = iy + 8 + r as i32 * lh;
                if let Some(t) = TERM_SELECTION.lock().as_ref() { if t.id == w.id && t.gen == crate::console::GENERATION.load(Ordering::Relaxed) && t.cw == cw && t.lh == lh && t.cols == cols && t.rows == rows { let (a,b)=t.range(r); if b>a { c.tint(ix+10+a as i32*cw,y,(b-a) as i32*cw,lh,0x388BFF,130); } } }
                if line.iter().any(|cell|cell.fg.is_some() || cell.bg.is_some() || cell.reverse || cell.bold || cell.underline) || !s.is_ascii() {
                    for (i,cell) in line.iter().enumerate() { let x=ix+10+i as i32*cw; let mut fg=cell.fg.unwrap_or(if light {0x172554} else {0xCFF8FF}); let mut bg=cell.bg.unwrap_or(if light {0xE8EDF4} else {0x0B1425}); if cell.reverse {core::mem::swap(&mut fg,&mut bg);} if cell.bg.is_some() || cell.reverse {c.fill(x,y,cw,lh,bg);} let mut buf=[0u8;4]; let glyph=cell.ch.encode_utf8(&mut buf); tx::draw(c,x,y,glyph,Face::Mono,font,fg); if cell.bold { tx::draw(c,x+1,y,glyph,Face::Mono,font,fg); } if cell.underline { c.fill(x,y+lh-2,cw,1,fg); } } continue;
                }
                // Kinetic Terminal colours: path prompt cyan, typed command white, errors red, warnings amber, listings soft blue.
                if let Some(p) = term_prompt_len(s) {
                    tx::draw(c, ix + 10, y, &s[..p], Face::Mono, font, if light { 0x075985 } else { 0x22D3EE });
                    tx::draw(c, ix + 10 + p as i32 * cw, y, &s[p..], Face::Mono, font, if light { 0x111827 } else { 0xFFFFFF });
                    continue;
                }
                let low = s.to_ascii_lowercase();
                let col = if low.contains("not found") || low.contains("error") || low.contains("failed") || low.contains(": e") && low.contains("usage") { kit::RED } else if low.contains("read-only") || low.contains("warning") || low.starts_with("usage") { kit::AMBER } else if s.starts_with("  ") && s.contains("<dir>") { 0xA78BFA } else if low.starts_with("moved") || low.starts_with("copied") || low.starts_with("saved") { 0x34D399 } else { 0xCFF8FF };
                tx::draw(c, ix + 10, y, s, Face::Mono, font, if light { 0x172554 } else { col });
            }
            if back > 0 { let t = format!("scrolled back {} lines - PageDown or type to return", back); let tw = tx::measure(&t, Face::Regular, 12) + 20; c.fill_rounded(ix + iw - tw - 12, iy + 6, tw, 22, [8; 4], KG_CYAN, 60); tx::draw(c, ix + iw - tw - 2, iy + 9, &t, Face::Regular, 12, KG_TEXT); }
            let r = vis.len().saturating_sub(skip).saturating_sub(1) as i32;
            let (screen, cursor_row, cursor_col) = g.cursor_position();
            let (r,lastlen) = if screen { (cursor_row.min(rows-1) as i32,cursor_col.min(cols-1) as i32) } else { (r, cursor_col.min(cols.saturating_sub(1)) as i32) };
            if g.cursor_visible && back == 0 && focused && (crate::time::uptime_ms() / 500) % 2 == 0 { c.fill(ix + 10 + lastlen * cw, iy + 8 + r * lh + 3, 2, lh - 6, KG_CYAN); }
        }
        Kind::SysInfo => { let t = sysinfo_text(); text_block(c, ix + 14, iy + 12, iw - 28, &t, pal.text); }
        Kind::Text { body } => {
            if w.title == "File transfers (live)" {
                let slots = TRANSFERS.lock();
                let mut y = iy + 12;
                for (i, s) in slots.iter().enumerate() {
                    let Some(s) = s else { continue; }; if s.uid != session_uid() { continue; }
                    if y + 66 > iy + ih { break; }
                    let width = (iw - 28).max(0);
                    let speed = if s.paused || s.done.is_some() || crate::time::uptime_ms().saturating_sub(s.sample_ms) > 1500 { 0 } else { s.speed };
                    let label = format!("Transfer {}: {} KiB | {} KiB/s{}", i+1, s.copied/1024, speed/1024, if s.paused { " (paused)" } else { "" });
                    tx::draw_fit(c, ix+14, y, &label, Face::Regular, 13, pal.text, width);
                    c.fill(ix+14, y+22, width, 8, pal.control_bg());
                    if s.total > 0 {
                        let pct = (s.copied.saturating_mul(100)/s.total).min(100);
                        c.fill(ix+14, y+22, (width as i64 * pct as i64 / 100) as i32, 8, pal.accent);
                        let eta = if speed > 0 { format!("{}s", (s.total.saturating_sub(s.copied) as u64).div_ceil(speed)) } else { "--".into() };
                        tx::draw_fit(c, ix+14, y+36, &format!("{}% | ETA {}", pct, eta), Face::Regular, 12, pal.text2, width);
                    } else { tx::draw_fit(c, ix+14, y+36, "Total unknown", Face::Regular, 12, pal.text2, width); }
                    if width >= 32 && s.history_len > 0 {
                        let peak = s.history.iter().copied().max().unwrap_or(0).max(1);
                        let step = width / 16;
                        for (j, value) in s.history.iter().enumerate() {
                            let h = (value.saturating_mul(12) / peak).min(12) as i32;
                            if h > 0 { c.fill(ix+14+j as i32*step, y+62-h, (step-1).max(1), h, pal.accent); }
                        }
                    }
                    y += 66;
                }
                if y == iy+12 { text_block(c, ix+14, y, iw-28, "No active transfers.", pal.text); }
            } else { text_block(c, ix + 14, iy + 12, iw - 28, body, pal.text); }
        }
        Kind::Programs => super::programs::draw(c, ix, iy, iw, ih),
        Kind::Devices => super::devices::draw(c, ix, iy, iw, ih),
        Kind::SupportUs => {
            let page = hkos_kernel::notifications::support_us_page();
            tx::draw_fit(c, ix + 18, iy + 14, page.title, Face::Semibold, 20, pal.accent, iw - 36);
            text_block(c, ix + 18, iy + 48, iw - 36, page.story, pal.text);
            tx::draw_fit(c, ix + 18, iy + 133, "Click an address to copy. Enter copies the GitHub Sponsors link.", Face::Regular, 13, pal.text, iw - 36);
            for (i, m) in page.methods.iter().enumerate() {
                let my = iy + 162 + i as i32 * 72;
                c.fill_rounded(ix + 18, my, iw - 36, 64, [12; 4], pal.control_bg(), inner_a);
                c.stroke_rounded(ix + 18, my, iw - 36, 64, 12, 1, pal.border(false), 220);
                tx::draw_fit(c, ix + 30, my + 10, m.label, Face::Semibold, 14, pal.accent, iw - 60);
                tx::draw_fit(c, ix + 30, my + 34, m.address, Face::Mono, 13, pal.text, iw - 60);
            }
        }
        Kind::SoftwareHome => {
            let items = store.browse(None, false, store_query);
            tx::draw_fit(c, ix + 18, iy + 10, &format!("Software Home ({} apps)  \u{2022}  Linux, Android & HashKinetic Store", items.len()), Face::Semibold, 15, pal.accent, iw - 36);
            c.fill_rounded(ix + 14, iy + 38, iw - 28, 34, [8; 4], pal.control_bg(), inner_a);
            c.stroke_rounded(ix + 14, iy + 38, iw - 28, 34, 8, 1, pal.accent, 190);
            let qtext = if store_query.is_empty() { "Filter catalog or press Enter to search Debian packages" } else { store_query };
            tx::draw_fit(c, ix + 24, iy + 46, qtext, Face::Regular, 13, if store_query.is_empty() { pal.text2 } else { pal.text }, iw - 48);
            if items.is_empty() { tx::draw_fit(c,ix+20,iy+96,"No catalog results. Press Enter to search Debian packages.",Face::Regular,13,pal.text,iw-40); }
            let list_top = iy + 86;
            let list_h = (ih - 86).max(40);
            let total_h = items.len() as i32 * 72 + 12;
            let max_scroll = (total_h - list_h).max(0);
            let sy_off = w.scroll.clamp(0, max_scroll);
            c.set_clip(ix, list_top, iw, list_h);
            for (i, item) in items.iter().enumerate() {
                let ry = list_top - sy_off + i as i32 * 72;
                if ry + 64 < list_top || ry > iy + ih { continue; }
                c.fill_rounded(ix + 14, ry, iw - 34, 62, [10; 4], pal.control_bg(), inner_a);
                c.stroke_rounded(ix + 14, ry, iw - 34, 62, 10, 1, pal.border(false), 220);
                let src = match item.source {
                    hkos_kernel::software_home::StoreSource::LinuxRepo => "Linux Repo",
                    hkos_kernel::software_home::StoreSource::AndroidStore => "Android Store",
                    hkos_kernel::software_home::StoreSource::HashKineticStore => "HashKinetic Store",
                };
                tx::draw_fit(c, ix + 26, ry + 10, &format!("{}  v{}", item.name, item.version), Face::Semibold, 14, pal.text, iw - 165);
                tx::draw_fit(c, ix + 26, ry + 34, &format!("{}  \u{2022}  {}  \u{2022}  {} KB  \u{2022}  {}", src, item.category, item.size_kb, if item.price.is_free() { "Free" } else { "Paid" }), Face::Regular, 12, pal.text2, iw - 165);
                if item.source != hkos_kernel::software_home::StoreSource::LinuxRepo {
                    tx::draw_center(c, ix+iw-82, ry+23,96,"Catalog only",Face::Regular,12,pal.text2);
                    continue;
                }
                c.fill_rounded(ix + iw - 130, ry + 14, 96, 34, [8; 4], pal.accent, 235);
                tx::draw_center(c, ix + iw - 82, ry + 23, 90, "Find package", Face::Semibold, 13, pal.on_accent());
            }
            if max_scroll > 0 {
                let track_h = (list_h - 12).max(20);
                let thumb_h = (track_h * list_h / total_h).clamp(24, track_h);
                let thumb_y = list_top + 4 + (track_h - thumb_h) * sy_off / max_scroll;
                c.fill_rounded(ix + iw - 12, list_top + 4, 5, track_h, [3; 4], pal.control_bg(), 180);
                c.fill_rounded(ix + iw - 12, thumb_y, 5, thumb_h, [3; 4], pal.accent, 200);
            }
        }
        Kind::MediaPlayer => {
            use hkos_kernel::media_player::{PlayState, WindowMode};
            tx::draw_fit(c, ix + 18, iy + 14, "YouTube Music Player", Face::Semibold, 18, pal.accent, iw - 36);
            let st = match player.state() { PlayState::Stopped => "Stopped", PlayState::Playing => "Playing", PlayState::Paused => "Paused" };
            let wm = match player.window_mode() { WindowMode::Visible => "Visible", WindowMode::MinimizedToTray => "Minimized to Tray" };
            tx::draw_fit(c, ix + 18, iy + 48, &format!("State: {}  \u{2022}  Window: {}  \u{2022}  Audio: {}  \u{2022}  Video: {}", st, wm, if player.is_audio_playing() { "ON" } else { "OFF" }, if player.is_video_playing() { "ON" } else { "OFF" }), Face::Regular, 13, pal.text, iw - 36);
            tx::draw_fit(c, ix + 18, iy + 76, "Playlist URL:", Face::Semibold, 13, pal.text2, iw - 36);
            tx::draw_fit(c, ix + 18, iy + 98, player.playlist_url(), Face::Mono, 12, pal.accent, iw - 36);
            let by = iy + 176;
            c.fill_rounded(ix + 18, by, 96, 34, [8; 4], pal.success, 235);
            tx::draw_center(c, ix + 66, by + 9, 90, "Play", Face::Semibold, 13, hkos_kernel::theme::Colors::on_color(pal.success));
            c.fill_rounded(ix + 124, by, 96, 34, [8; 4], pal.warning, 235);
            tx::draw_center(c, ix + 172, by + 9, 90, "Pause", Face::Semibold, 13, hkos_kernel::theme::Colors::on_color(pal.warning));
            c.fill_rounded(ix + 230, by, 164, 34, [8; 4], pal.accent2, 235);
            tx::draw_center(c, ix + 312, by + 9, 156, "Minimize to Tray", Face::Semibold, 13, hkos_kernel::theme::Colors::on_color(pal.accent2));
        }
        Kind::Photos { files, idx } => {
            tx::draw_fit(c, ix + 18, iy + 14, "Photos", Face::Semibold, 18, pal.accent, iw - 36);
            c.fill_rounded(ix + 20, iy + 18, 80, 30, [6; 4], pal.control_bg(), 235);
            tx::draw_center(c, ix + 60, iy + 25, 76, "Prev", Face::Semibold, 12, pal.text);
            c.fill_rounded(ix + 110, iy + 18, 80, 30, [6; 4], pal.control_bg(), 235);
            tx::draw_center(c, ix + 150, iy + 25, 76, "Next", Face::Semibold, 12, pal.text);
            if let Some(path) = files.get(*idx) {
                tx::draw_fit(c, ix + 20, iy + 58, &format!("{} ({}/{})", path, idx + 1, files.len()), Face::Regular, 13, pal.text, iw - 40);
                c.fill_rounded(ix + 20, iy + 86, iw - 40, ih - 104, [8; 4], pal.control_bg(), 180);
                if let Some((ref cp, pw, ph, ref px)) = daily.photo_cache {
                    if cp == path && pw > 0 && ph > 0 {
                        let mw = (iw - 56).max(1) as usize;
                        let mh = (ih - 120).max(1) as usize;
                        for y in 0..ph.min(mh) {
                            for x in 0..pw.min(mw) {
                                c.put(ix + 28 + x as i32, iy + 94 + y as i32, px[y * pw + x]);
                            }
                        }
                    }
                }
            } else {
                tx::draw_fit(c, ix + 20, iy + 64, "No images found in /home/user/Pictures or /home/user.", Face::Regular, 14, pal.text2, iw - 40);
            }
        }
        Kind::Paint => {
            let palette = [0x0F172A, 0xEF4444, 0xF97316, 0xEAB308, 0x22C55E, 0x0EA5E9, 0x8B5CF6, 0xFFFFFF];
            for (ci, &col) in palette.iter().enumerate() {
                let cx = ix + 20 + ci as i32 * 30;
                c.fill_rounded(cx, iy + 12, 24, 24, [4; 4], col, 255);
                if daily.paint_color == col { c.stroke_rounded(cx - 2, iy + 10, 28, 28, 5, 2, pal.accent, 255); }
            }
            c.fill_rounded(ix + 270, iy + 12, 70, 26, [6; 4], pal.control_bg(), 235);
            tx::draw_center(c, ix + 305, iy + 17, 66, "Clear", Face::Semibold, 12, pal.text);
            c.fill_rounded(ix + 350, iy + 12, 90, 26, [6; 4], pal.accent, 235);
            tx::draw_center(c, ix + 395, iy + 17, 86, "Save", Face::Semibold, 12, pal.on_accent());
            let cw = 400usize.min((iw - 40).max(1) as usize);
            let ch = 280usize.min((ih - 64).max(1) as usize);
            if daily.paint_buf.len() >= 400 * 280 {
                for y in 0..ch {
                    for x in 0..cw {
                        c.put(ix + 20 + x as i32, iy + 48 + y as i32, daily.paint_buf[y * 400 + x]);
                    }
                }
            }
        }
        Kind::Writer => {
            c.fill_rounded(ix + 20, iy + 12, 80, 28, [6; 4], pal.accent, 235);
            tx::draw_center(c, ix + 60, iy + 18, 76, "Save", Face::Semibold, 12, pal.on_accent());
            c.fill_rounded(ix + 110, iy + 12, 70, 28, [6; 4], pal.control_bg(), 235);
            tx::draw_center(c, ix + 145, iy + 18, 66, "Undo", Face::Semibold, 12, pal.text);
            c.fill_rounded(ix + 190, iy + 12, 70, 28, [6; 4], pal.control_bg(), 235);
            tx::draw_center(c, ix + 225, iy + 18, 66, "Redo", Face::Semibold, 12, pal.text);
            c.fill_rounded(ix + 20, iy + 50, iw - 40, ih - 66, [8; 4], pal.control_bg(), 200);
            for (li, line) in daily.writer_doc.as_str().lines().take(16).enumerate() {
                tx::draw_fit(c, ix + 30, iy + 60 + li as i32 * 20, line, Face::Regular, 13, pal.text, iw - 60);
            }
        }
        Kind::Calendar { year, month, day } => {
            c.fill_rounded(ix + 20, iy + 12, 100, 28, [6; 4], pal.control_bg(), 235);
            tx::draw_center(c, ix + 70, iy + 18, 96, "Export .ics", Face::Semibold, 12, pal.text);
            c.fill_rounded(ix + 130, iy + 12, 120, 28, [6; 4], pal.accent, 235);
            tx::draw_center(c, ix + 190, iy + 18, 116, "Google Sync", Face::Semibold, 12, pal.on_accent());
            c.fill_rounded(ix + 260, iy + 12, 100, 28, [6; 4], pal.success, 235);
            tx::draw_center(c, ix + 310, iy + 18, 96, "+ Add Event", Face::Semibold, 12, hkos_kernel::theme::Colors::on_color(pal.success));
            tx::draw_fit(c, ix + 375, iy + 16, &format!("{:04}-{:02}-{:02}", year, month, day), Face::Semibold, 14, pal.text, iw - 390);
            for d_num in 1..=31u8 {
                let idx = (d_num - 1) as i32;
                let gx = ix + 20 + (idx % 7) * 44;
                let gy = iy + 54 + (idx / 7) * 36;
                let sel = *day == d_num;
                c.fill_rounded(gx, gy, 40, 32, [6; 4], if sel { pal.accent } else { pal.control_bg() }, 230);
                tx::draw_center(c, gx + 20, gy + 8, 36, &format!("{}", d_num), Face::Semibold, 12, if sel { pal.on_accent() } else { pal.text });
            }
            let ey = iy + 244;
            tx::draw_fit(c, ix + 20, ey, "Events on selected day:", Face::Semibold, 13, pal.text2, iw - 40);
            for (ei, ev) in daily.calendar.events_on(*year, *month, *day).iter().take(5).enumerate() {
                tx::draw_fit(c, ix + 20, ey + 24 + ei as i32 * 22, &format!("{} {} ({})", ev.start_hm, ev.summary, ev.source), Face::Regular, 13, pal.text, iw - 40);
            }
        }
        Kind::Meetings => {
            tx::draw_fit(c, ix + 20, iy + 16, "Online Meetings (WebRTC / Browser)", Face::Semibold, 17, pal.accent, iw - 40);
            tx::draw_fit(c, ix + 20, iy + 40, "Audio: Intel HDA / AC97  |  Click a service to join:", Face::Regular, 12, pal.text2, iw - 40);
            for (i, label) in ["Join Jitsi Meet", "Join Google Meet", "Join Zoom Web", "Join Microsoft Teams"].iter().enumerate() {
                let by = iy + 64 + i as i32 * 44;
                c.fill_rounded(ix + 20, by, 220, 34, [8; 4], pal.accent, 235);
                tx::draw_center(c, ix + 130, by + 9, 210, label, Face::Semibold, 13, pal.on_accent());
            }
        }
        Kind::TaskMgr { selected, jobs, job, confirm } => { if *jobs { draw_jobs(c, ix, iy, iw, ih, job.as_ref()); } else { draw_taskmgr(c, ix, iy, iw, ih, *selected); } if let Some(token) = confirm { draw_tm_confirm(c,ix,iy,iw,ih,token.group()); } },
        Kind::ThisPc { selected } => {
            tx::draw(c, ix + 16, iy + 10, "Devices and drives", Face::Semibold, 15, pal.text);
            let drives = crate::fs::foreign::drives();
            let ipal = super::gallery::GalleryHost::icon_palette(pal);
            let first=drive_first(*selected,drives.len(),w.h);
            for (i, d) in drives.iter().enumerate().skip(first) {
                let y = iy + PC_TOP + (i-first) as i32 * PC_ROW; if y + PC_ROW > iy + ih - 30 { break; }
                let sel = *selected == i;
                c.fill_rounded(ix + 8, y, iw - 16, PC_ROW - 8, [10; 4], if sel { pal.accent } else { pal.control_bg() }, if sel { 46 } else { inner_a });
                if sel { c.stroke_rounded(ix + 8, y, iw - 16, PC_ROW - 8, 10, 1, pal.accent, 255); }
                super::brand::draw_icon(c, drive_icon(&d.vol), 24, ix + 20, y + 12, &ipal);
                c.disc(ix + 46, y + 22, 2, if d.vol.path.is_some() { pal.success } else { pal.text2 });
                let letter = d.letter.map(|l| format!("{}:", l)).unwrap_or_else(|| String::from("--"));
                let src = if d.vol.disk == usize::MAX { String::from("HKOS system") } else { format!("{} \u{2022} disk {} part {}", d.vol.fs, d.vol.disk, d.vol.part) };
                tx::draw_fit(c, ix + 66, y + 6, &format!("{}  {}", letter, src), Face::Semibold, 14, pal.text, iw - 90);
                let (bx, bw) = (ix + 66, iw - 90);
                let usage = if d.vol.disk == usize::MAX { crate::fs::persist::usage().filter(|u| u.1 > 0).map(|(u, t)| (u * 4096, t * 4096)) } else { crate::fs::foreign::usage(d.vol.disk,d.vol.part) };
                match usage {
                    Some((used, total)) => {
                        let pm = hkos_kernel::drive_letters::used_permille(used, total);
                        c.fill_rounded(bx, y + 28, bw, 8, [4; 4], pal.divider(), 255);
                        let fw = (bw.max(0) as u64 * pm as u64 / 1000) as i32; if fw > 0 { c.fill_rounded(bx, y + 28, fw, 8, [4; 4], if pm >= 900 { pal.error } else { pal.accent }, 255); }
                        tx::draw_fit(c, bx, y + 38, &format!("{}  \u{2022}  {}.{}% used  \u{2022}  {}", if d.vol.fs == "Btrfs" { format!("{} logical used / {}", hkos_kernel::drive_letters::bytes_text(used), hkos_kernel::drive_letters::bytes_text(total)) } else if d.vol.fs == "XFS" { format!("{} estimated used / {}", hkos_kernel::drive_letters::bytes_text(used), hkos_kernel::drive_letters::bytes_text(total)) } else { hkos_kernel::drive_letters::space_text(used, total) }, pm / 10, pm % 10, crate::fs::foreign::access_label(&d.vol)), Face::Regular, 12, pal.text2, bw);
                    }
                    None => {
                        let total = hkos_kernel::drive_letters::size_text(d.vol.sectors);
                        let note = if d.vol.path.is_some() { if d.vol.fs == "RAM" { String::from("Volatile system volume; no persistent capacity") } else { format!("{} total \u{2022} {} \u{2022} free unknown", total, crate::fs::foreign::access_label(&d.vol)) } } else { format!("{} total \u{2022} not mounted", total) };
                        tx::draw_fit(c, bx, y + 30, &note, Face::Regular, 12, pal.text2, bw);
                    }
                }
            }
            tx::draw_fit(c, ix + 12, iy + ih - 28, "Open mounted drives; use Installer for unavailable disks", Face::Regular, 12, pal.text2, iw - 24);
        }
        Kind::Updates { status, result } => { let t = if result.is_empty() { status.clone() } else { format!("{}\n\n{}", result, status) }; text_block(c, ix + 14, iy + 12, iw - 28, &t, pal.text); }
        Kind::Installer => { let t = installer_text.unwrap_or_default(); text_block(c, ix + 14, iy + 12, iw - 28, &t, pal.text); }
        Kind::Settings { row } => draw_settings(c, ix, iy, iw, ih, w.scroll, *row),
        Kind::ControlGallery | Kind::Accessibility | Kind::SmartExplorer => {}
        Kind::Network { form } => draw_network(c, ix, iy, iw, form),
        Kind::Win32 { pid, hwnd } => {
            // Windows program: its own client pixels, drawn 1:1 inside the Kinetic Glass frame
            // with WS_EX_LAYERED alpha/colorkey compositing when active.
            crate::win_user::blit_layered(*pid, *hwnd, |px, pw, ph, layered| {
                let max_h = ph.min(ih - 6).max(0);
                let max_w = iw.max(0).min(pw) as usize;
                for y in 0..max_h {
                    let row = &px[(y * pw) as usize..((y + 1) * pw) as usize];
                    let ty = iy + y;
                    if let Some(attrs) = layered {
                        if ty < 0 || (ty as usize) >= c.h { continue; }
                        for (x, &v) in row.iter().enumerate().take(max_w) {
                            let tx = ix + x as i32;
                            if tx < 0 || (tx as usize) >= c.w { continue; }
                            let dst = c.buf[ty as usize * c.w + tx as usize];
                            if let Some(out) = hkos_kernel::win32_gui::blend_layered_pixel(dst, v, attrs) {
                                c.put(tx, ty, out);
                            }
                        }
                    } else {
                        for (x, &v) in row.iter().enumerate().take(max_w) {
                            c.put(ix + x as i32, ty, v);
                        }
                    }
                }
            });
        }
        Kind::Wayland { conn_id, surface_id } => {
            crate::wayland_srv::surface_pixels(*conn_id, *surface_id, |px, pw, ph| {
                let max_w = iw.max(0).min(pw as i32);
                let max_h = (ih - 6).max(0).min(ph as i32);
                for y in 0..max_h {
                    let row_off = (y as usize) * (pw as usize);
                    for x in 0..max_w {
                        let v = px[row_off + x as usize];
                        let a = (v >> 24) & 0xff;
                        if a == 255 {
                            c.put(ix + x, iy + y, v & 0x00FF_FFFF);
                        } else if a > 0 {
                            let tx = ix + x;
                            let ty = iy + y;
                            if tx >= 0 && ty >= 0 && (tx as usize) < c.w && (ty as usize) < c.h {
                                let dst = c.buf[ty as usize * c.w + tx as usize];
                                c.put(tx, ty, fb::lerp(dst, v & 0x00FF_FFFF, a));
                            }
                        }
                    }
                }
            });
        }
        Kind::X11 { conn_id, window_id } => {
            crate::x11_srv::surface_pixels(*conn_id, *window_id, |px, pw, ph| {
                let max_w = iw.max(0).min(pw as i32);
                let max_h = (ih - 6).max(0).min(ph as i32);
                for y in 0..max_h {
                    let row_off = (y as usize) * (pw as usize);
                    for x in 0..max_w {
                        c.put(ix + x, iy + y, px[row_off + x as usize] & 0x00FF_FFFF);
                    }
                }
            });
        }
        Kind::Files { path, entries, selected } => {
            c.fill_rounded(ix + 8, iy + 6, iw - 16, 28, [8; 4], pal.control_bg(), inner_a); c.stroke_rounded(ix + 8, iy + 6, iw - 16, 28, 8, 1, pal.border(false), 255);
            // Breadcrumb path.
            tx::draw_fit(c, ix + 18, iy + 6 + (28 - tx::line_h(Face::Regular, 14)) / 2, &path.replace('/', " \u{203a} ").trim_start().replace("\u{203a}  ", ""), Face::Regular, 14, pal.text, iw - 40);
            let rh = 26; let mut y = iy + 42;
            let size_w = 110;
            let row = |c: &mut Canvas, y: i32, sel: bool, dir: bool, name: &str, size: &str| {
                if sel { c.fill_rounded(ix + 6, y - 2, iw - 12, rh - 2, [6; 4], pal.accent, if pal.is_light() || pal.is_high_contrast() { 220 } else { 54 }); c.stroke_rounded(ix + 6, y - 2, iw - 12, rh - 2, 6, 1, pal.accent, 255); }
                let col = if sel && (pal.is_light() || pal.is_high_contrast()) { pal.on_accent() } else { pal.text };
                let scol = if sel && (pal.is_light() || pal.is_high_contrast()) { pal.on_accent() } else { pal.text2 };
                if dir { c.fill_rounded(ix + 14, y + 4, 18, 14, [3; 4], pal.accent2, 255); c.fill_rounded(ix + 14, y + 1, 8, 5, [2, 2, 0, 0], pal.accent2, 255); }
                else { c.fill_rounded(ix + 16, y + 1, 14, 18, [2; 4], pal.accent, 230); c.fill(ix + 19, y + 7, 8, 1, pal.background); c.fill(ix + 19, y + 11, 8, 1, pal.background); }
                tx::draw_fit(c, ix + 42, y + 1, name, Face::Regular, 14, col, iw - 42 - size_w - 20);
                let sw = tx::measure(size, Face::Regular, 13); tx::draw(c, ix + iw - 16 - sw, y + 2, size, Face::Regular, 13, scol);
            };
            row(c, y, *selected == 0, true, "..", ""); y += rh;
            let visible = ((ih - 42 - 34) / rh).max(1) as usize;
            let first = file_first(*selected, entries.len(), visible);
            for (i, (name, dir, size)) in entries.iter().enumerate().skip(first).take(visible.saturating_sub(1)) {
                let sz = if *dir { format!("{} items", size) } else { hkos_kernel::drive_letters::bytes_text(*size as u64) };
                row(c, y, *selected == i + 1, *dir, name, &sz); y += rh;
            }
            let readonly = crate::fs::lookup(path).is_ok_and(|n| n.readonly);
            tx::draw_fit(c, ix + 12, iy + ih - 28, if readonly { "Read-only folder: copy out or open files" } else { "Ctrl+C / Ctrl+V  \u{2022}  Drag to copy  \u{2022}  Enter: open" }, Face::Regular, 12, if readonly { pal.warning } else { pal.text2 }, iw - 24);
        }
    }
    c.reset_clip();
    // Kinetic Focus: background windows step back behind a soft veil.
    let veil = hkos_kernel::kinetic_fx::focus_veil(focused, ap.focus);
    if veil > 0 { c.fill_rounded(w.x, w.y, w.w, w.h, [12; 4], if pal.is_light() { 0x94A3B8 } else { 0x02040C }, veil); }
}

// Kinetic Glass Midnight palette (docs/ui-reference): navy glass, cyan glow, violet accent.
const KG_NAVY: u32 = kit::NAVY; const KG_NAVY2: u32 = kit::NAVY2; const KG_CYAN: u32 = kit::CYAN; const KG_CYAN_DIM: u32 = kit::CYAN_DIM;
const KG_VIOLET: u32 = kit::VIOLET; const KG_TEXT: u32 = kit::TEXT; const KG_MUTED: u32 = kit::MUTED;

/// Installer window in the approved Kinetic Glass style: glowing glass card, step timeline, progress bar, log-style panel.
fn draw_installer(c: &mut Canvas, w: &Window, focused: bool, wz: &hkos_kernel::installer_ui::Wizard) {
    c.reset_clip();
    let (x, y, ww, hh) = (w.x, w.y, w.w, w.h);
    c.tint(x + 6, y + 8, ww, hh, 0x000000, 110); // soft shadow
    c.vgradient(x, y, ww, hh, KG_NAVY, KG_NAVY2);
    let edge = if focused { KG_CYAN } else { KG_CYAN_DIM };
    c.round_rect(x, y, ww, hh, 14, edge); c.round_rect(x + 1, y + 1, ww - 2, hh - 2, 13, lerp_c(edge, KG_NAVY, 140)); c.round_rect(x - 1, y - 1, ww + 2, hh + 2, 15, lerp_c(edge, KG_NAVY, 200));
    // Title row: HK mark + wordmark, glass close button.
    c.disc(x + 26, y + 22, 11, KG_CYAN_DIM); c.ring(x + 26, y + 22, 11, 2, KG_CYAN); tx::draw_center(c, x + 26, y + 22 - tx::line_h(Face::Semibold, 11) / 2, 20, "HK", Face::Semibold, 11, 0xFFFFFF);
    let t1 = tx::draw(c, x + 46, y + 12, "HashKinetic", Face::Semibold, 15, KG_TEXT); let t2 = tx::draw(c, t1, y + 12, "OS", Face::Semibold, 15, KG_CYAN); tx::draw(c, t2 + 10, y + 12, "Installer", Face::Regular, 15, KG_MUTED);
    let bx = x + ww - 34; c.ring(bx + 10, y + 22, 10, 1, KG_MUTED); c.aa_line(bx + 6, y + 18, bx + 14, y + 26, KG_TEXT, 1); c.aa_line(bx + 6, y + 26, bx + 14, y + 18, KG_TEXT, 1);
    // Step timeline.
    let names = ["Welcome", "Disk", "Review", "Confirm", "Install"]; let at = wz.step_index();
    let (lx, rx, ty) = (x + 70, x + ww - 70, y + 74); let gap = (rx - lx) / 4;
    c.fill(lx, ty, rx - lx, 2, 0x2A3A5C); c.fill(lx, ty, gap * at.min(4) as i32, 2, KG_CYAN);
    for (k, n) in names.iter().enumerate() {
        let cx = lx + gap * k as i32;
        if k < at { c.disc(cx, ty, 11, KG_CYAN); c.fill(cx - 5, ty, 2, 4, KG_NAVY); c.fill(cx - 3, ty + 2, 2, 3, KG_NAVY); for d in 0..7 { c.fill(cx - 1 + d, ty + 3 - d, 2, 2, KG_NAVY); } }
        else if k == at { c.disc(cx, ty, 11, KG_NAVY); c.ring(cx, ty, 11, 3, KG_CYAN); c.ring(cx, ty, 15, 1, lerp_c(KG_CYAN, KG_NAVY, 150)); }
        else { c.disc(cx, ty, 10, KG_NAVY); c.ring(cx, ty, 10, 2, 0x4A5A7C); }
        tx::draw_center(c, cx, ty + 18, gap.max(40), n, Face::Regular, 13, if k <= at { KG_TEXT } else { KG_MUTED });
    }
    // Progress bar while installing.
    let mut py = ty + 46;
    if at >= 4 {
        let (bx, bw) = (x + 40, ww - 140); let pct = if at == 5 { 100 } else { wz.pct as i32 };
        c.fill(bx, py, bw, 10, 0x142244); c.round_rect(bx - 1, py - 1, bw + 2, 12, 5, KG_CYAN_DIM);
        let fw = bw * pct / 100; if fw > 0 { for i in 0..fw { c.fill(bx + i, py, 1, 10, lerp_c(0x0EA5E9, 0x67E8F9, (i * 255 / bw.max(1)) as u32)); } }
        c.text(bx + bw + 14, py - 3, &format!("{}%", pct), KG_TEXT); py += 22;
    }
    // Glass content panel (MS-DOS-like log look from the reference).
    let (px, pw, ph) = (x + 24, ww - 48, y + hh - 20 - py);
    c.tint(px, py, pw, ph, 0x050A1C, 150); c.round_rect(px, py, pw, ph, 10, lerp_c(KG_CYAN, KG_NAVY, 90));
    c.set_clip(px + 2, py + 2, pw - 4, ph - 4);
    let body = wz.body(); let mut ly = py + 12;
    for l in body.lines() {
        let col = if l.starts_with('>') || l.starts_with("  INSTALL") { KG_CYAN } else if l.contains("Esc:") || l.contains("Enter:") || l.contains("F1:") { KG_MUTED } else if l.starts_with("Likely cause") || l.starts_with("Stopped") { 0xFCA5A5 } else { KG_TEXT };
        for wl in tx::wrap(l, Face::Mono, 13, pw - 28) { tx::draw(c, px + 14, ly, &wl, Face::Mono, 13, col); ly += tx::line_h(Face::Mono, 13); }
    }
    c.reset_clip();
}
fn lerp_c(a: u32, b: u32, t: u32) -> u32 { super::fb::lerp(a, b, t) }

/// Body text of viewer windows: monospace (keeps tables aligned), wrapped to the window width.
fn text_block(c: &mut Canvas, x: i32, y: i32, w: i32, s: &str, col: u32) {
    let lh = tx::line_h(Face::Mono, 13); let mut ly = y;
    for l in s.lines() { for wl in tx::wrap(l, Face::Mono, 13, w) { if ly > c.h as i32 { return; } tx::draw(c, x, ly, &wl, Face::Mono, 13, col); ly += lh; } }
}

/// Start menu launcher: user header with settings/restart/power, search, sections, pinned grid, recent files.
fn draw_start(c: &mut Canvas, (x, y, w, h): R, dy: i32, category: usize, items: &[(R, StartAct)], hover: Option<usize>, query: &str, sel: usize, scroll: usize, total_list: usize, cap_list: usize) {
    let ap = *APPEARANCE.lock();
    let (name, palette) = active_theme();
    if palette == hkos_kernel::theme::MIDNIGHT {
        kit::themed_card(c, palette, x, y, w, h, 22, ap.alpha().max(170), ap.blur as usize, true);
    } else {
        c.fill_rounded(x, y, w, h, [22; 4], palette.surface, 255);
        c.stroke_rounded(x, y, w, h, 22, 2, palette.text, 255);
    }
    // Avatar: gradient orb.
    for r in (0..26).rev() { c.aa_disc(x + 46, y + 42, r, super::fb::lerp(palette.accent2, palette.accent, (r * 255 / 26) as u32)); }
    c.aa_ring(x + 46, y + 42, 26, 1, 0xFFFFFF);
    tx::draw_fit(c, x + 84, y + 22, "Local user", Face::Semibold, 18, palette.text, w - 260);
    tx::draw_fit(c, x + 84, y + 46, &format!("F6  {}", name), Face::Regular, 13, palette.text2, w - 260);
    // Search field.
    let (sx, sy, sw, sh) = (x + 20, y + 84, w - 40, 42);
    c.fill_rounded(sx, sy, sw, sh, [21; 4], palette.text, 12); c.stroke_rounded(sx, sy, sw, sh, 21, 1, if query.is_empty() { palette.text2 } else { palette.accent }, 220);
    c.aa_ring(sx + 22, sy + 19, 6, 2, palette.text); c.aa_line(sx + 26, sy + 23, sx + 30, sy + 27, palette.text, 2);
    let ty = sy + (sh - tx::line_h(Face::Regular, 14)) / 2;
    if query.is_empty() { tx::draw_fit(c, sx + 42, ty, "Search apps, files and settings\u{2026}", Face::Regular, 14, palette.text2, sw - 60); }
    else { let e = tx::draw_fit(c, sx + 42, ty, query, Face::Regular, 14, palette.text, sw - 60); if (crate::time::uptime_ms() / 500) % 2 == 0 { c.fill(e + 1, ty + 2, 2, tx::line_h(Face::Regular, 14) - 4, palette.accent); } }
    c.fill(x + 190, y + 146, 1, h - 166, palette.text2);
    let home = items.iter().any(|(_, a)| matches!(a, StartAct::Recent(_))) || items.iter().filter(|(r, a)| matches!(a, StartAct::App(_)) && r.3 == 72).count() > 0;
    if home { tx::draw(c, x + 200, y + 146, "Pinned", Face::Semibold, 15, palette.text); }
    let mut list_i = 0usize; let mut recent_title = false; let mut any_app = false;
    for (k, (r, a)) in items.iter().enumerate() {
        let (rx, ry, rw, rh) = (r.0, r.1 + dy, r.2, r.3);
        let hv = hover == Some(k);
        let on = a.launch_target() && list_i == sel;
        if a.launch_target() { list_i += 1; }
        if on { c.stroke_rounded(rx, ry, rw, rh, 10, 2, palette.text, 255); }
        match a {
            StartAct::Shutdown | StartAct::Restart | StartAct::Settings | StartAct::Lock => {
                let (cx, cy) = (rx + rw / 2, ry + rh / 2);
                c.aa_disc(cx, cy, rw / 2, if hv { palette.surface } else { palette.background }); c.aa_ring(cx, cy, rw / 2, 1, if hv { palette.accent } else { palette.text2 });
                match a {
                    StartAct::Shutdown => { c.aa_ring(cx, cy + 1, 8, 2, palette.text); c.fill(cx - 4, cy - 10, 8, 6, if hv { palette.surface } else { palette.background }); c.fill(cx - 1, cy - 10, 2, 9, palette.text); }
                    StartAct::Restart => { c.aa_ring(cx, cy, 8, 2, palette.text); c.fill(cx + 2, cy - 10, 8, 6, if hv { palette.surface } else { palette.background }); c.aa_line(cx + 2, cy - 9, cx + 7, cy - 6, palette.text, 2); }
                    StartAct::Settings => { c.aa_ring(cx, cy, 6, 2, palette.text); for (ddx, ddy) in [(0, -9), (0, 9), (-9, 0), (9, 0), (-6, -6), (6, 6), (-6, 6), (6, -6)] { c.aa_disc(cx + ddx, cy + ddy, 2, palette.text); } }
                    _ => { c.fill_rounded(cx - 7, cy - 1, 14, 10, [2; 4], palette.text, 255); c.aa_ring(cx, cy - 3, 5, 2, palette.text); }
                }
            }
            StartAct::Cat(i) => {
                let on = category == *i && query.is_empty();
                if on { c.fill_rounded(rx, ry, rw, rh, [12; 4], palette.accent, 40); c.stroke_rounded(rx, ry, rw, rh, 12, 1, palette.accent, 200); } else if hv { c.fill_rounded(rx, ry, rw, rh, [12; 4], 0xFFFFFF, 20); }
                cat_glyph(c, palette.text, *i, rx + 22, ry + rh / 2);
                tx::draw_fit(c, rx + 44, ry + (rh - tx::line_h(Face::Regular, 15)) / 2, launcher::CATEGORIES[*i], Face::Regular, 15, palette.text, rw - 52);
            }
            StartAct::SoftwareHome | StartAct::MediaPlayer | StartAct::SupportUs | StartAct::Chromium | StartAct::Firefox | StartAct::Thunderbird => {
                any_app = true;
                let (tcx, tile) = (rx + rw / 2, 42);
                let (col, icon_id, label) = match a {
                    StartAct::SoftwareHome => (0x0EA5E9, super::brand::IconId::SoftwareHome, "Software Home"),
                    StartAct::MediaPlayer => (0xE11D48, super::brand::IconId::MediaPlayer, "YouTube Music"),
                    StartAct::Chromium => (0x2563EB, super::brand::IconId::Search, "Chromium"),
                    StartAct::Firefox => (0xF97316, super::brand::IconId::Search, "Firefox"),
                    StartAct::Thunderbird => (0x2563EB, super::brand::IconId::NotificationBell, "Thunderbird"),
                    _ => (0x10B981, super::brand::IconId::StatusSuccess, "Support Us"),
                };
                c.fill_rounded(tcx - tile / 2, ry, tile, tile, [12; 4], col, 255);
                c.fill_rounded(tcx - tile / 2 + 1, ry + 1, tile - 2, 16, [11, 11, 0, 0], 0xFFFFFF, 30);
                if hv { c.stroke_rounded(tcx - tile / 2 - 2, ry - 2, tile + 4, tile + 4, 14, 2, palette.accent, 255); }
                let wpal = super::brand::IconPalette { primary: 0xFFFFFF, secondary: 0xE2E8F0, accent: 0xFFFFFF, highlight: 0xFFFFFF, success: 0xFFFFFF, warning: 0xFFFFFF, error: 0xFFFFFF, on_accent: col };
                super::brand::draw_icon(c, icon_id, 22, tcx - 11, ry + 10, &wpal);
                // Defect V3 fix: enforce >= 6px clear horizontal gutter on both sides of every column edge.
                c.set_clip(rx + 6, ry + tile + 2, (rw - 12).max(16), 24);
                tx::draw_center(c, tcx, ry + tile + 6, (rw - 16).max(24), label, Face::Regular, 12, palette.text);
                c.set_clip(0, 0, c.w as i32, c.h as i32 - TASKBAR_H);
            }
            StartAct::App(app) if rh == 72 => {
                any_app = true;
                let (tcx, tile) = (rx + rw / 2, 42);
                let col = app_color(*app);
                c.fill_rounded(tcx - tile / 2, ry, tile, tile, [12; 4], col, 255);
                c.fill_rounded(tcx - tile / 2 + 1, ry + 1, tile - 2, 16, [11, 11, 0, 0], 0xFFFFFF, 30);
                if hv { c.stroke_rounded(tcx - tile / 2 - 2, ry - 2, tile + 4, tile + 4, 14, 2, palette.accent, 255); }
                let wpal = super::brand::IconPalette { primary: 0xFFFFFF, secondary: 0xE2E8F0, accent: 0xFFFFFF, highlight: 0xFFFFFF, success: 0xFFFFFF, warning: 0xFFFFFF, error: 0xFFFFFF, on_accent: col };
                super::brand::draw_icon(c, app_icon_id(*app), 22, tcx - 11, ry + 10, &wpal);
                c.set_clip(rx + 6, ry + tile + 2, (rw - 12).max(16), 24);
                tx::draw_center(c, tcx, ry + tile + 6, (rw - 16).max(24), app.short(), Face::Regular, 12, palette.text);
                c.set_clip(0, 0, c.w as i32, c.h as i32 - TASKBAR_H);
            }
            StartAct::App(app) => {
                any_app = true;

                if on || hv { c.fill_rounded(rx, ry, rw, rh, [10; 4], palette.accent, if on { 60 } else { 32 }); }
                c.fill_rounded(rx + 8, ry + rh / 2 - 12, 24, 24, [7; 4], app_color(*app), 255);
                tx::draw_fit(c, rx + 42, ry + (rh - tx::line_h(Face::Regular, 14)) / 2, app.name(), Face::Regular, 14, palette.text, rw - 50);
            }
            StartAct::Linux(i) => {
                any_app = true;

                if on || hv { c.fill_rounded(rx, ry, rw, rh, [10; 4], palette.accent, if on { 60 } else { 32 }); }
                let (iy, sz) = (ry + rh / 2 - 12, super::linux_apps::ICON_LIST as i32);
                super::linux_apps::with(|apps| if let Some(a) = apps.get(*i) {
                    match &a.icon_list {
                        Some(px) => super::brand::blit_alpha(c, px, super::linux_apps::ICON_LIST, rx + 8, iy),
                        None => { c.fill_rounded(rx + 8, iy, sz, sz, [7; 4], a.color, 255); let l: String = a.entry.name.chars().take(1).collect::<String>().to_uppercase(); tx::draw_center(c, rx + 8 + sz / 2, iy + (sz - tx::line_h(Face::Semibold, 13)) / 2, sz, &l, Face::Semibold, 13, 0xFFFFFF); }
                    }
                    tx::draw_fit(c, rx + 42, ry + (rh - tx::line_h(Face::Regular, 14)) / 2, &a.entry.name, Face::Regular, 14, palette.text, rw - 50);
                });
            }
            StartAct::Recent(p) => {
                if !recent_title { recent_title = true; tx::draw(c, rx, ry - 28, "Recent", Face::Semibold, 15, palette.text); }
                if hv { c.fill_rounded(rx - 6, ry, rw + 6, rh, [8; 4], palette.accent, 32); }
                c.fill_rounded(rx, ry + 4, 18, 22, [3; 4], 0x38BDF8, 230); c.fill(rx + 4, ry + 11, 10, 1, palette.background); c.fill(rx + 4, ry + 16, 10, 1, palette.background);
                tx::draw_fit(c, rx + 28, ry + (rh - tx::line_h(Face::Regular, 14)) / 2, p.rsplit('/').next().unwrap_or(p), Face::Regular, 14, palette.text, rw - 32);
            }
        }
    }
    if !any_app { tx::draw_fit(c, x + 204, y + 150, "No matching apps", Face::Regular, 14, palette.text2, w - 220); }
    if total_list > cap_list && cap_list > 0 {
        let track_x = x + w - 12;
        let track_y = y + 146;
        let track_h = (h - 166).max(24);
        let max_sc = total_list.saturating_sub(cap_list).max(1);
        let thumb_h = (track_h * cap_list as i32 / total_list as i32).clamp(24, track_h);
        let thumb_y = track_y + (track_h - thumb_h) * (scroll.min(max_sc) as i32) / (max_sc as i32);
        c.fill_rounded(track_x, track_y, 5, track_h, [2; 4], palette.control_bg(), 180);
        c.fill_rounded(track_x, thumb_y, 5, thumb_h, [2; 4], palette.accent, 235);
    }
    let _ = (START_GREEN, ACCENT, ACCENT_DARK, WINDOW_BG);
}
fn cat_glyph(c: &mut Canvas, col: u32, i: usize, cx: i32, cy: i32) {
    match i {
        0 => { c.aa_line(cx - 8, cy - 1, cx, cy - 8, col, 2); c.aa_line(cx, cy - 8, cx + 8, cy - 1, col, 2); c.stroke_rounded(cx - 6, cy - 2, 12, 10, 1, 2, col, 255); }
        1 => { for (dx, dy) in [(-7, -7), (1, -7), (-7, 1), (1, 1)] { c.stroke_rounded(cx + dx, cy + dy, 6, 6, 1, 2, col, 255); } }
        2 => { c.stroke_rounded(cx - 8, cy - 5, 16, 12, 2, 2, col, 255); c.fill_rounded(cx - 8, cy - 8, 7, 4, [2, 2, 0, 0], col, 255); }
        3 => { c.aa_line(cx - 4, cy - 6, cx - 9, cy, col, 2); c.aa_line(cx - 9, cy, cx - 4, cy + 6, col, 2); c.aa_line(cx + 4, cy - 6, cx + 9, cy, col, 2); c.aa_line(cx + 9, cy, cx + 4, cy + 6, col, 2); c.aa_line(cx + 2, cy - 7, cx - 2, cy + 7, col, 1); }
        _ => { c.aa_ring(cx, cy, 6, 2, col); for (dx, dy) in [(0, -9), (0, 9), (-9, 0), (9, 0)] { c.aa_disc(cx + dx, cy + dy, 2, col); } }
    }
}
fn app_glyph_small_tile(c: &mut Canvas, a: App, cx: i32, cy: i32) {
    let wc = 0xFFFFFF;
    match a {
        App::Documents => { c.stroke_rounded(cx - 8, cy - 11, 16, 22, 2, 2, wc, 255); for dy in [-5, 0, 5] { c.fill(cx - 4, cy + dy, 8, 2, wc); } }
        App::Files => { c.fill_rounded(cx - 11, cy - 6, 22, 15, [3; 4], wc, 255); c.fill_rounded(cx - 11, cy - 9, 9, 5, [2, 2, 0, 0], wc, 255); }
        App::Terminal => { c.aa_line(cx - 9, cy - 6, cx - 2, cy, wc, 2); c.aa_line(cx - 2, cy, cx - 9, cy + 6, wc, 2); c.fill(cx + 1, cy + 5, 9, 2, wc); }
        App::Settings => { c.aa_ring(cx, cy, 8, 2, wc); c.aa_disc(cx, cy, 3, wc); for (dx, dy) in [(0, -11), (0, 11), (-11, 0), (11, 0), (-8, -8), (8, 8), (-8, 8), (8, -8)] { c.aa_disc(cx + dx, cy + dy, 2, wc); } }
        App::SystemInfo => { c.stroke_rounded(cx - 11, cy - 9, 22, 15, 2, 2, wc, 255); c.fill(cx - 2, cy + 6, 4, 3, wc); c.fill(cx - 7, cy + 9, 14, 2, wc); }
        App::BootLog => { for k in 0..4 { c.fill_rounded(cx - 9, cy - 8 + k * 5, if k % 2 == 0 { 18 } else { 12 }, 2, [1; 4], wc, 255); } }
        _ => app_glyph(c, a, cx, cy, 18),
    }
}
fn app_color(a: App) -> u32 { match a { App::Files => 0xE8B54A, App::Terminal => 0x3F5A78, App::Settings => 0x64748B, App::Documents => kit::VIOLET, App::SystemInfo => kit::CYAN, App::BootLog => 0x3B82F6, App::Network => 0x0EA5E9, App::Install => kit::GREEN, App::Updates => 0x10B981, App::TaskManager => 0xF43F5E, App::Programs => kit::VIOLET, App::Devices => 0x14B8A6, App::Browser => 0x087FAD, App::About => 0x475569, App::Photos => 0xEC4899, App::Paint => 0xF97316, App::Writer => 0x2563EB, App::Calendar => 0x0EA5E9, App::Meetings => 0x10B981, App::Music => 0xE11D48, App::Vlc => 0xEA580C, App::Winamp => 0x16A34A, App::Mirc => 0x6366F1, App::Whatsapp => 0x22C55E, App::Games => 0x8B5CF6, App::OpenOffice => 0x0284C7 } }
/// White glyph for a colored launcher tile.
fn app_glyph_on_tile(c: &mut Canvas, a: App, cx: i32, cy: i32) {
    let wc = 0xFFFFFF;
    match a {
        App::Documents => { c.stroke_rounded(cx - 8, cy - 11, 16, 22, 2, 2, wc, 255); for dy in [-5, 0, 5] { c.fill(cx - 4, cy + dy, 8, 2, wc); } }
        App::Files => { c.fill_rounded(cx - 14, cy - 8, 28, 20, [3; 4], wc, 255); c.fill_rounded(cx - 14, cy - 12, 12, 6, [3, 3, 0, 0], wc, 255); }
        App::Terminal => { c.aa_line(cx - 12, cy - 8, cx - 3, cy, wc, 3); c.aa_line(cx - 3, cy, cx - 12, cy + 8, wc, 3); c.fill(cx + 1, cy + 8, 12, 3, wc); }
        App::Settings => { c.aa_ring(cx, cy, 11, 3, wc); c.aa_disc(cx, cy, 4, wc); for (dx, dy) in [(0, -14), (0, 14), (-14, 0), (14, 0), (-10, -10), (10, 10), (-10, 10), (10, -10)] { c.aa_disc(cx + dx, cy + dy, 3, wc); } }
        App::SystemInfo => { c.stroke_rounded(cx - 14, cy - 11, 28, 19, 3, 2, wc, 255); c.fill(cx - 2, cy + 8, 4, 4, wc); c.fill(cx - 8, cy + 12, 16, 2, wc); }
        App::BootLog => { for k in 0..4 { c.fill_rounded(cx - 12, cy - 10 + k * 6, if k % 2 == 0 { 24 } else { 16 }, 3, [1; 4], wc, 255); } }
        _ => app_glyph(c, a, cx, cy, 24),
    }
}
/// Outline glyph for docks and lists (size ~20 px).
fn app_glyph(c: &mut Canvas, a: App, cx: i32, cy: i32, _s: i32) {
    let p = kit::active_colors();
    match a {
        App::Documents => { c.stroke_rounded(cx - 8, cy - 10, 16, 20, 2, 2, p.accent2, 255); for dy in [-4, 0, 4] { c.fill(cx - 4, cy + dy, 8, 1, p.accent2); } }
        App::Files => { let col = 0xE8B54A; c.stroke_rounded(cx - 10, cy - 6, 20, 15, 3, 2, col, 255); c.fill_rounded(cx - 10, cy - 9, 9, 4, [2, 2, 0, 0], col, 255); }
        App::Terminal => { c.stroke_rounded(cx - 10, cy - 8, 20, 16, 3, 2, p.text, 255); c.aa_line(cx - 5, cy - 3, cx - 2, cy, p.text, 2); c.aa_line(cx - 2, cy, cx - 5, cy + 3, p.text, 2); c.fill(cx + 1, cy + 3, 5, 2, p.text); }
        App::Settings => { c.aa_ring(cx, cy, 7, 2, p.text); c.aa_disc(cx, cy, 2, p.text); for (dx, dy) in [(0, -9), (0, 9), (-9, 0), (9, 0)] { c.aa_disc(cx + dx, cy + dy, 2, p.text); } }
        App::Programs => { c.stroke_rounded(cx - 10, cy - 9, 20, 18, 3, 2, p.accent, 255); c.fill(cx - 5, cy - 4, 10, 2, p.text); c.fill(cx - 1, cy - 7, 2, 8, p.text); c.fill(cx - 5, cy + 4, 10, 2, p.text); }
        App::Devices => { c.stroke_rounded(cx - 10, cy - 8, 20, 14, 2, 2, p.accent, 255); c.fill(cx - 2, cy + 6, 4, 3, p.text); c.fill(cx - 6, cy + 9, 12, 2, p.text); }
        App::Browser => { c.aa_ring(cx, cy, 9, 2, p.accent); c.aa_line(cx-8, cy, cx+8, cy, p.accent, 1); c.aa_line(cx, cy-8, cx, cy+8, p.accent, 1); },
        App::Network => net_glyph(c, cx, cy + 6, p.text),
        App::Install => { c.aa_line(cx, cy - 8, cx, cy + 4, p.text, 2); c.aa_line(cx - 5, cy - 1, cx, cy + 4, p.text, 2); c.aa_line(cx + 5, cy - 1, cx, cy + 4, p.text, 2); c.fill(cx - 8, cy + 7, 16, 2, p.text); }
        _ => { c.aa_ring(cx, cy, 9, 2, p.text); c.aa_disc(cx, cy, 2, p.text); }
    }
}
fn window_glyph(c: &mut Canvas, k: &Kind, cx: i32, cy: i32) {
    let a = match k { Kind::Terminal => App::Terminal, Kind::Settings { .. } => App::Settings, Kind::ControlGallery | Kind::Accessibility | Kind::SmartExplorer => App::Programs, Kind::Files { .. } | Kind::ThisPc { .. } => App::Files, Kind::SysInfo => App::SystemInfo, Kind::Installer => App::Install, Kind::Text { .. } => App::About, Kind::Updates { .. } => App::Updates, Kind::Network { .. } => App::Network, Kind::Win32 { .. } | Kind::Wayland { .. } | Kind::X11 { .. } => App::Files, Kind::TaskMgr { .. } => App::TaskManager, Kind::Programs | Kind::SoftwareHome => App::Programs, Kind::Devices => App::Devices, Kind::SupportUs | Kind::MediaPlayer => App::About, Kind::Photos { .. } => App::Photos, Kind::Paint => App::Paint, Kind::Writer => App::Writer, Kind::Calendar { .. } => App::Calendar, Kind::Meetings => App::Meetings };
    app_glyph(c, a, cx, cy, 20);
}
/// Signal arcs (wired link status).
fn net_glyph(c: &mut Canvas, cx: i32, cy: i32, col: u32) {
    c.aa_disc(cx, cy, 2, col);
    for r in [6, 11] { for dx in -r..=r { let dy = isqrt_i(r * r - dx * dx); if dy * 3 > r * 2 { c.blend(cx + dx, cy - dy, col, 255); c.blend(cx + dx, cy - dy + 1, col, 160); } } }
}
fn isqrt_i(v: i32) -> i32 { if v <= 0 { 0 } else { let mut r = 0; while (r + 1) * (r + 1) <= v { r += 1; } r } }
fn app_icon_id(a: App) -> super::brand::IconId {
    use super::brand::IconId;
    match a {
        App::Files => IconId::Files,
        App::Documents => IconId::FolderHome,
        App::Terminal => IconId::Terminal,
        App::Settings => IconId::Settings,
        App::SystemInfo => IconId::Computer,
        App::BootLog => IconId::FileText,
        App::Network => IconId::NetworkEthernet,
        App::Install => IconId::DriveInternal,
        App::Updates => IconId::StatusSuccess,
        App::TaskManager => IconId::TaskManager,
        App::Programs => IconId::Programs,
        App::Devices => IconId::Computer,
        App::Browser => IconId::Search,
        App::About => IconId::StatusInfo,
        App::Photos | App::Paint => IconId::Folder,
        App::Writer | App::OpenOffice | App::Calendar => IconId::Folder,
        App::Meetings | App::Mirc | App::Whatsapp => IconId::Search,
        App::Music | App::Vlc | App::Winamp => IconId::MediaPlayer,
        App::Games => IconId::SoftwareHome,
    }
}
fn log_shell_layout(w: i32, h: i32) {
    crate::kprintln!("HKOS_LAYOUT_RECT name=taskbar x=0 y={} w={} h={}", h - TASKBAR_H, w, TASKBAR_H);
    for (name, ic) in [("icon_computer", Icon::Computer), ("icon_documents", Icon::Documents), ("icon_network", Icon::Network), ("icon_recycle", Icon::Recycle)] {
        let (x, y) = icon_pos(ic, w, h);
        crate::kprintln!("HKOS_LAYOUT_RECT name={} x={} y={} w=72 h=72", name, x, y);
    }
    for (i, &(px, py, pw, ph)) in super::widgets::panels(w, h, TASKBAR_H).iter().enumerate() {
        crate::kprintln!("HKOS_LAYOUT_RECT name=widget_panel_{} x={} y={} w={} h={}", i, px, py, pw, ph);
    }
}
static VISUAL_GOV: SpinLock<hkos_kernel::ecosystem::VisualProfileGovernor> =
    SpinLock::new(hkos_kernel::ecosystem::VisualProfileGovernor::new(hkos_kernel::ecosystem::VisualProfile::Adaptive));
static COMPOSITOR_BACKEND_NAME: SpinLock<&'static str> = SpinLock::new("SoftwareFb");
pub fn visual_settings() -> hkos_kernel::ecosystem::VisualProfileSettings { VISUAL_GOV.lock().settings() }
pub fn effective_blur(requested: usize) -> usize {
    let s = visual_settings();
    if !s.blur_enabled || Desktop::reduced() { 0 } else { requested.min(s.blur_radius as usize) }
}
fn visual_profile_label(p: hkos_kernel::ecosystem::VisualProfile) -> &'static str {
    use hkos_kernel::ecosystem::VisualProfile::*;
    match p { Adaptive => "Adaptive", UltraLegacy => "UltraLegacy", Classic => "Classic", Balanced => "Balanced", Premium => "Premium", Cinematic => "Cinematic" }
}
fn probe_compositor_caps(w: usize, h: usize) -> hkos_kernel::gpu::CompositorCaps {
    use hkos_kernel::gpu::{classify_display_adapter, CompositorCaps, DisplayAdapterInfo, DisplayBindingState};
    let adapter = crate::drivers::pci::DEVICES.lock().iter().find(|d| d.class == 3).copied().and_then(|d| {
        let info = DisplayAdapterInfo {
            bus: d.bus, device: d.dev, function: d.func,
            vendor_id: d.vendor, device_id: d.device,
            subsys_vendor_id: 0, subsys_device_id: 0,
            class: d.class, subclass: d.subclass, prog_if: d.prog_if,
        };
        let mut entry = classify_display_adapter(info)?;
        if crate::drivers::virtio_gpu::size().is_some() && d.vendor == 0x1af4 {
            entry.state = DisplayBindingState::DriverBound { driver: "virtio-gpu" };
        }
        Some(entry)
    });
    let st = crate::mm::frame::stats();
    let ram_mb = (st.total as u64 * 4) / 1024;
    let cpus = crate::arch::percpu::ONLINE.load(Ordering::Relaxed).max(1) as u8;
    let caps = CompositorCaps::probe(adapter, fb::size().is_some(), w as u32, h as u32, 0, ram_mb, cpus);
    *COMPOSITOR_BACKEND_NAME.lock() = match caps.backend {
        hkos_kernel::gpu::CompositorBackend::HardwareKms => "HardwareKms",
        hkos_kernel::gpu::CompositorBackend::VirtioGpuVirgl => "VirGL 3D",
        hkos_kernel::gpu::CompositorBackend::VirtioGpu2d => "VirtIO 2D",
        hkos_kernel::gpu::CompositorBackend::SoftwareFb => "SoftwareFb",
        hkos_kernel::gpu::CompositorBackend::Unavailable => "Unavailable",
    };
    let init_t = hkos_kernel::ecosystem::VisualPressureTelemetry {
        frame_time_ms: 16, frame_budget_ms: 16, gpu_mem_used_pct: 20, thermal_c: 55,
        on_battery: false, battery_pct: 100, has_hw_gpu: caps.supports_hw_accel(), ram_mb, cpu_cores: cpus,
    };
    VISUAL_GOV.lock().evaluate(&init_t);
    caps
}
/// Settings rows: opacity, blur, text size (tall rows with a control below), then on/off switches, then Preview/Apply/Revert bar, Locale, Visual Profile, and Control Gallery.
static ACTIVE_THEME: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static SETTINGS_PREVIEW: SpinLock<Option<hkos_kernel::appearance::AppearancePreview>> = SpinLock::new(None);
use hkos_kernel::theme::BUILTINS;
fn active_theme() -> (&'static str, hkos_kernel::theme::Colors) {
    let idx = ACTIVE_THEME.load(Ordering::Relaxed) % BUILTINS.len();
    (BUILTINS[idx].0, kit::active_colors())
}
fn with_preview<R>(f: impl FnOnce(&mut hkos_kernel::appearance::AppearancePreview) -> R) -> R {
    let mut g = SETTINGS_PREVIEW.lock();
    let pv = g.get_or_insert_with(|| {
        let mut s = hkos_kernel::appearance::UserSettings::default_for(session_uid());
        s.theme = String::from(BUILTINS[ACTIVE_THEME.load(Ordering::Relaxed) % BUILTINS.len()].0);
        s.appearance = *APPEARANCE.lock();
        hkos_kernel::appearance::AppearancePreview::new(s)
    });
    f(pv)
}
struct KernelSettingsStore;
impl hkos_kernel::appearance::SettingsStore for KernelSettingsStore {
    fn ensure_dir(&mut self, dir: &str) -> bool {
        crate::fs::lookup(dir).is_ok() || crate::fs::mkdir_as(dir, 0, 0).is_ok()
    }
    fn write_file(&mut self, path: &str, data: &[u8]) -> bool {
        crate::fs::open_as(path, crate::fs::O_WRITE | crate::fs::O_CREATE | crate::fs::O_TRUNC, 0, 0)
            .and_then(|f| f.write(data))
            .map(|n| n == data.len())
            .unwrap_or(false)
    }
    fn rename_replace(&mut self, src: &str, dst: &str) -> bool {
        crate::fs::rename_file_as(src, dst, 0, 0, false).is_ok()
    }
    fn remove_file(&mut self, path: &str) -> bool {
        crate::fs::remove_as(path, 0, 0).is_ok()
    }
    fn sync(&mut self) -> bool {
        if !crate::fs::persist::mounted() { return true; }
        crate::fs::persist::sync().is_ok()
    }
}
fn apply_user_settings_live(s: &hkos_kernel::appearance::UserSettings) {
    let idx = hkos_kernel::theme::index_by_name(&s.theme);
    ACTIVE_THEME.store(idx, Ordering::Relaxed);
    let pal = s.active_colors();
    kit::set_active_colors(pal);
    crate::win_user::notify_theme_change(!pal.is_light(), pal.is_high_contrast(), pal.accent);
    let loc = hkos_kernel::typography::Locale::parse(&s.locale).unwrap_or(hkos_kernel::typography::Locale::En);
    tx::set_locale(loc);
    apply_appearance(s.appearance, false);
}
fn save_user_settings(s: &hkos_kernel::appearance::UserSettings) -> bool {
    let mut store = KernelSettingsStore;
    let path = hkos_kernel::appearance::profile_path(s.uid);
    let ok_prof = hkos_kernel::appearance::save_profile_atomic(&mut store, &path, s).is_ok();
    let _ = hkos_kernel::appearance::save_profile_atomic(&mut store, APPEARANCE_FILE, s);
    let ok = ok_prof;
    super::widgets::notify(
        if ok && !crate::fs::persist::mounted() { "Live session settings" } else if ok { "Settings saved" } else { "Settings not saved" },
        if ok && !crate::fs::persist::mounted() { "Settings apply until restart. Use a persistent HKOS volume to keep them." } else if ok { "Theme and appearance profile stored atomically." } else { "Changes apply now but could not be written." },
    );
    crate::kprintln!(
        "HKOS_APPEARANCE_SAVED ok={} schema={} uid={} theme={} opacity={} blur={} text={} animations={} dock={} widgets={} focus={} sounds={} developer={}",
        ok, s.schema_version, s.uid, s.theme, s.appearance.opacity, s.appearance.blur, s.appearance.text_scale,
        s.appearance.animations, s.appearance.dock, s.appearance.widgets, s.appearance.focus, s.appearance.sounds, s.appearance.developer
    );
    ok
}
fn load_user_settings(uid: u32) -> hkos_kernel::appearance::UserSettings {
    use hkos_kernel::appearance::{parse_profile, profile_path, LoadStatus, UserSettings, SETTINGS_SCHEMA_VERSION};
    let ppath = profile_path(uid);
    let raw = crate::fs::read_all(&ppath).ok().or_else(|| crate::fs::read_all(APPEARANCE_FILE).ok());
    let outcome = match raw {
        Some(bytes) => parse_profile(&String::from_utf8_lossy(&bytes), uid),
        None => hkos_kernel::appearance::LoadOutcome { settings: UserSettings::default_for(uid), status: LoadStatus::Defaulted, source_version: SETTINGS_SCHEMA_VERSION },
    };
    let mut s = outcome.settings;
    s.uid = uid;
    apply_user_settings_live(&s);
    *SETTINGS_PREVIEW.lock() = Some(hkos_kernel::appearance::AppearancePreview::new(s.clone()));
    match outcome.status {
        LoadStatus::RecoveredCorrupt => {
            crate::kprintln!("HKOS_SETTINGS_RECOVERED uid={} reason=corrupt_or_truncated", uid);
            super::widgets::notify("Settings recovered", "Corrupt settings file replaced with safe defaults.");
        }
        LoadStatus::MigratedLegacy => {
            crate::kprintln!("HKOS_SETTINGS_MIGRATED uid={} from=v{} to=v{}", uid, outcome.source_version, SETTINGS_SCHEMA_VERSION);
            let mut store = KernelSettingsStore;
            let _ = hkos_kernel::appearance::save_profile_atomic(&mut store, &ppath, &s);
        }
        _ => {}
    }
    s
}
fn quick_switch_theme(dir: i32) {
    let cur = ACTIVE_THEME.load(Ordering::Relaxed);
    let next = if dir < 0 { (cur + BUILTINS.len() - 1) % BUILTINS.len() } else { (cur + 1) % BUILTINS.len() };
    let name = BUILTINS[next].0;
    let updated = with_preview(|pv| {
        let mut s = pv.active().clone();
        s.theme = String::from(name);
        pv.begin_preview(s, crate::time::uptime_ms(), 0);
        pv.commit()
    });
    apply_user_settings_live(&updated);
    save_user_settings(&updated);
    let t = hkos_kernel::theme::Theme::by_name(name);
    super::widgets::notify("Theme changed", &t.name);
}
/// Settings preview action bar: 0 = Preview (10s timed), 1 = Apply & Save, 2 = Revert.
fn settings_preview_action(action: u8) {
    let now = crate::time::uptime_ms();
    match action {
        0 => {
            let s = with_preview(|pv| {
                let cand = pv.active().clone();
                pv.begin_preview(cand, now, hkos_kernel::appearance::PREVIEW_TIMEOUT_MS)
            });
            apply_user_settings_live(&s);
            super::widgets::notify("Preview started", "Auto-reverts in 10s unless you click Apply.");
        }
        1 => {
            let s = with_preview(|pv| pv.commit());
            apply_user_settings_live(&s);
            save_user_settings(&s);
        }
        _ => {
            if let Some(prev) = with_preview(|pv| pv.revert()) {
                apply_user_settings_live(&prev);
                super::widgets::notify("Settings reverted", "Restored last saved theme and appearance.");
            }
        }
    }
}
fn poll_appearance_preview() -> bool {
    let now = crate::time::uptime_ms();
    let reverted = with_preview(|pv| pv.poll_timeout(now));
    if let Some(prev) = reverted {
        apply_user_settings_live(&prev);
        super::widgets::notify("Preview expired", "Reverted to last saved appearance.");
        return true;
    }
    false
}
static SPATIAL_OPT_IN: AtomicBool = AtomicBool::new(false);
const SETTINGS_ROWS: usize = 18;
fn settings_row_h(i: usize) -> i32 { if i < 3 { 58 } else if i == 12 { 44 } else if i == 13 { 54 } else { 40 } }
fn settings_row_y(y: i32, i: usize) -> i32 {
    let mut yy = y + 76;
    for k in 0..i { yy += if k < 3 { 58 } else if k == 13 { 54 } else { 40 }; }
    yy
}
fn draw_settings(c: &mut Canvas, x: i32, y: i32, w: i32, ih: i32, scroll: i32, row: usize) {
    let (name, palette) = active_theme();
    c.fill(x, y, w, ih, palette.surface);
    let ap = *APPEARANCE.lock();
    let now = crate::time::uptime_ms();
    let (pending, unsaved, rem_ms) = with_preview(|pv| (pv.is_pending(), pv.has_unsaved_changes(), pv.remaining_ms(now)));
    let total_h = settings_row_y(0, SETTINGS_ROWS) + 34;
    let max_scroll = (total_h - ih).max(0);
    let sy_off = scroll.clamp(0, max_scroll);
    let y0 = y - sy_off;
    let ipal = super::gallery::GalleryHost::icon_palette(palette);
    super::brand::draw_icon(c, super::brand::IconId::Settings, 20, x + 20, y0 + 16, &ipal);
    tx::draw(c, x + 46, y0 + 14, "Appearance & Themes", Face::Semibold, 22, palette.text);
    if let Some(ms) = rem_ms {
        let badge = format!("Preview: {}s (Enter: Apply / Esc: Revert)", ms.div_ceil(1000));
        let bw = tx::measure(&badge, Face::Semibold, 12) + 16;
        c.fill_rounded(x + w - bw - 20, y0 + 16, bw, 22, [8; 4], palette.warning, 230);
        tx::draw_center(c, x + w - bw / 2 - 20, y0 + 19, bw - 8, &badge, Face::Semibold, 12, hkos_kernel::theme::Colors::on_color(palette.warning));
    } else if unsaved {
        let badge = "Unsaved preview";
        let bw = tx::measure(badge, Face::Semibold, 12) + 16;
        c.fill_rounded(x + w - bw - 20, y0 + 16, bw, 22, [8; 4], palette.accent, 220);
        tx::draw_center(c, x + w - bw / 2 - 20, y0 + 19, bw - 8, badge, Face::Semibold, 12, palette.on_accent());
    }
    tx::draw_fit(c, x + 20, y0 + 46, "Glass, theme, text, taskbar, widgets, effects and sound. Scroll with mouse wheel.", Face::Regular, 12, palette.text2, w - 48);
    let labels = ["Window opacity", "Background blur", "Text size", "Animations", "Floating dock taskbar", "Desktop widgets", "Kinetic Focus (dim background windows)", "System sounds", "Developer mode (open terminal at sign-in)", "Hardware clock keeps local time (Windows dual-boot)", "Time zone", "Color theme", "Profile actions", "Language / Locale", "Visual profile", "Control Gallery", "Accessibility", "Spatial desktop (M08 Experimental)"];
    let on = [ap.animations, ap.dock, ap.widgets, ap.focus, ap.sounds, ap.developer];
    for i in 0..SETTINGS_ROWS {
        let ry = settings_row_y(y0, i);
        if ry + settings_row_h(i) < y || ry > y + ih { continue; }
        let st = if i == row { kit::State::Focused } else { kit::State::Normal };
        if i == row { c.fill_rounded(x + 10, ry - 6, w - 26, settings_row_h(i) - 4, [10; 4], palette.accent, 22); }
        if i == 17 {
            let exp_on = SPATIAL_OPT_IN.load(Ordering::Relaxed);
            tx::draw_fit(c, x + 22, ry + 4, labels[i], Face::Regular, 14, palette.text, w - 180);
            let lbl = if exp_on { "Opt-In ON" } else { "OFF (Classic)" };
            let lw = tx::measure(lbl, Face::Semibold, 12);
            tx::draw(c, x + w - 80 - lw, ry + 6, lbl, Face::Semibold, 12, if exp_on { palette.warning } else { palette.text2 });
            kit::themed_switch(c, palette, x + w - 28 - 44, ry, exp_on, st);
            continue;
        }
        if i == 16 {
            kit::themed_button(c, palette, x + 22, ry, w - 50, 28, "Open Accessibility & Adaptive UI (F8)", st);
            continue;
        }
        if i == 15 {
            kit::themed_button(c, palette, x + 22, ry, w - 50, 28, "Open Live Control Gallery (F7)", st);
            continue;
        }
        if i == 14 {
            let (cfg, act) = { let g = VISUAL_GOV.lock(); (g.configured(), g.active_tier()) };
            let backend = *COMPOSITOR_BACKEND_NAME.lock();
            let v = if cfg == hkos_kernel::ecosystem::VisualProfile::Adaptive {
                format!("Adaptive -> {} ({})", visual_profile_label(act), backend)
            } else {
                format!("{} ({})", visual_profile_label(cfg), backend)
            };
            tx::draw_fit(c, x + 22, ry + 4, labels[i], Face::Regular, 14, palette.text, w - 260);
            let vw = tx::measure(&v, Face::Semibold, 13); tx::draw(c, x + w - 28 - vw, ry + 5, &v, Face::Semibold, 13, palette.accent);
            continue;
        }
        if i == 13 {
            let loc = tx::locale();
            let v = format!("{} ({}{})", loc.display_name(), loc.code().to_ascii_uppercase(), if loc.is_rtl() { "-RTL" } else { "" });
            tx::draw_fit(c, x + 22, ry + 2, labels[i], Face::Regular, 14, palette.text, w - 230);
            let vw = tx::measure(&v, Face::Semibold, 13); tx::draw(c, x + w - 28 - vw, ry + 3, &v, Face::Semibold, 13, palette.accent);
            let sample = format!(
                "{} \u{2022} {} \u{2022} {}",
                hkos_kernel::typography::tr(loc, hkos_kernel::typography::StrKey::Appearance),
                hkos_kernel::typography::tr(loc, hkos_kernel::typography::StrKey::QuickSettings),
                hkos_kernel::typography::tr(loc, hkos_kernel::typography::StrKey::Notifications),
            );
            tx::draw_bidi(c, x + 22, ry + 26, w - 50, &sample, Face::Regular, 12, palette.text2, loc.dir());
            continue;
        }
        if i == 12 {
            let (bx, bw) = (x + 22, (w - 50 - 16) / 3);
            let p_label = match rem_ms { Some(ms) => format!("Preview ({}s)", ms.div_ceil(1000)), None => String::from("Preview 10s") };
            kit::themed_button(c, palette, bx, ry, bw, 28, &p_label, if rem_ms.is_some() { kit::State::Selected } else { st });
            kit::themed_button(c, palette, bx + bw + 8, ry, bw, 28, "Apply & Save", if unsaved || pending { kit::State::Selected } else { st });
            kit::themed_button(c, palette, bx + (bw + 8) * 2, ry, bw, 28, "Revert", if unsaved || pending { st } else { kit::State::Disabled });
            continue;
        }
        if i == 11 {
            let tname = name;
            tx::draw_fit(c, x + 22, ry + 4, labels[i], Face::Regular, 14, palette.text, w - 180);
            let vw = tx::measure(tname, Face::Semibold, 14); tx::draw(c, x + w - 28 - vw, ry + 4, tname, Face::Semibold, 14, palette.text);
            continue;
        }
        if i == 10 {
            let v = crate::drivers::rtc::CLOCK.lock().offset_text();
            tx::draw_fit(c, x + 22, ry + 4, labels[i], Face::Regular, 14, palette.text, w - 160);
            let vw = tx::measure(&v, Face::Semibold, 14); tx::draw(c, x + w - 28 - vw, ry + 4, &v, Face::Semibold, 14, palette.text);
            continue;
        }
        if i == 9 { tx::draw_fit(c, x + 22, ry + 4, labels[i], Face::Regular, 14, palette.text, w - 110); kit::themed_switch(c, palette, x + w - 28 - 44, ry, crate::drivers::rtc::CLOCK.lock().rtc_local, st); continue; }
        if i >= 3 {
            tx::draw_fit(c, x + 22, ry + 4, labels[i], Face::Regular, 14, palette.text, w - 110);
            kit::themed_switch(c, palette, x + w - 28 - 44, ry, on[i - 3], st);
            continue;
        }
        let value = match i { 0 => format!("{}%", ap.opacity), 1 => format!("{} px", ap.blur), _ => format!("{}%", ap.text_scale) };
        tx::draw_fit(c, x + 22, ry, labels[i], Face::Regular, 14, palette.text, w - 160);
        let vw = tx::measure(&value, Face::Semibold, 14); tx::draw(c, x + w - 28 - vw, ry, &value, Face::Semibold, 14, palette.text);
        let (sx, sw, sy) = (x + 22, w - 50, ry + 34);
        match i {
            0 => kit::slider(c, palette, sx, sy, sw, (ap.opacity as i32 - 40) * 1000 / 55, st),
            1 => kit::slider(c, palette, sx, sy, sw, ap.blur as i32 * 1000 / 16, st),
            _ => { let n = hkos_kernel::appearance::SCALES.len() as i32; let seg = sw / n; for (k, sc) in hkos_kernel::appearance::SCALES.iter().enumerate() { let on = *sc == ap.text_scale; kit::themed_button(c, palette, sx + k as i32 * seg + 2, sy - 12, seg - 4, 24, &format!("{}%", sc), if on { kit::State::Selected } else { kit::State::Normal }); } }
        }
    }
    tx::draw_fit(c, x + 20, settings_row_y(y0, SETTINGS_ROWS) + 6, "Up/Down: choose  \u{2022}  Left/Right: change  \u{2022}  P: Preview 10s  \u{2022}  A: Apply  \u{2022}  R/Esc: Revert", Face::Regular, 12, palette.text2, w - 48);
    if max_scroll > 0 {
        let track_h = (ih - 16).max(20);
        let thumb_h = (track_h * ih / total_h).clamp(24, track_h);
        let thumb_y = y + 8 + (track_h - thumb_h) * sy_off / max_scroll;
        c.fill_rounded(x + w - 10, y + 8, 5, track_h, [3; 4], palette.control_bg(), 180);
        c.fill_rounded(x + w - 10, thumb_y, 5, thumb_h, [3; 4], palette.accent, 200);
    }
}
/// Change setting `row` one step (dir = -1 / +1) or set it from a click fraction 0..=1000.
/// Edits stage live into `SETTINGS_PREVIEW` so the user can Apply & Save or Revert (or arm a 10s Preview).
fn adjust_setting(row: usize, dir: i32, click: Option<i32>) {
    use hkos_kernel::appearance::{SCALES, OPACITY, BLUR};
    if row == 17 {
        let next = !SPATIAL_OPT_IN.load(Ordering::Relaxed);
        SPATIAL_OPT_IN.store(next, Ordering::Relaxed);
        crate::kprintln!("HKOS_EXPERIMENTAL_SPATIAL opt_in={}", next);
        super::widgets::notify("M08 Experimental", if next { "Spatial desktop opt-in enabled (classic desktop preserved)." } else { "Returned to classic desktop." });
        return;
    }
    if row >= 15 { return; }
    if row == 14 {
        use hkos_kernel::ecosystem::VisualProfile::{self, *};
        const ALL: [VisualProfile; 6] = [Adaptive, UltraLegacy, Classic, Balanced, Premium, Cinematic];
        let mut g = VISUAL_GOV.lock();
        let cur = ALL.iter().position(|&p| p == g.configured()).unwrap_or(0);
        let next = ALL[if dir < 0 { (cur + ALL.len() - 1) % ALL.len() } else { (cur + 1) % ALL.len() }];
        g.set_profile(next);
        let act = g.active_tier();
        drop(g);
        crate::kprintln!("HKOS_VISUAL_PROFILE configured={:?} active={:?}", next, act);
        super::widgets::notify("Visual profile", visual_profile_label(next));
        return;
    }
    if row == 13 {
        let all = hkos_kernel::typography::Locale::ALL;
        let cur = all.iter().position(|&l| l == tx::locale()).unwrap_or(0);
        let next = all[if dir < 0 { (cur + all.len() - 1) % all.len() } else { (cur + 1) % all.len() }];
        let staged = with_preview(|pv| {
            let mut s = pv.active().clone();
            s.locale = String::from(next.code());
            pv.begin_preview(s, crate::time::uptime_ms(), 0)
        });
        apply_user_settings_live(&staged);
        crate::kprintln!("HKOS_LOCALE_CHANGED locale={} rtl={}", next.code(), next.is_rtl());
        super::widgets::notify("Language changed", next.display_name());
        return;
    }
    if row == 12 {
        settings_preview_action(if dir < 0 { 0 } else if dir > 0 { 1 } else { 2 });
        return;
    }
    if row == 11 {
        let cur = ACTIVE_THEME.load(Ordering::Relaxed);
        let next = if dir < 0 { (cur + BUILTINS.len() - 1) % BUILTINS.len() } else { (cur + 1) % BUILTINS.len() };
        let name = BUILTINS[next].0;
        let staged = with_preview(|pv| {
            let mut s = pv.active().clone();
            s.theme = String::from(name);
            pv.begin_preview(s, crate::time::uptime_ms(), 0)
        });
        apply_user_settings_live(&staged);
        let t = hkos_kernel::theme::Theme::by_name(name);
        super::widgets::notify("Theme preview", &t.name);
        return;
    }
    if row >= 9 {
        let mut c = *crate::drivers::rtc::CLOCK.lock();
        if row == 9 { c.rtc_local = !c.rtc_local; } else { c.step(if dir < 0 { -1 } else { 1 }); }
        let ok = crate::drivers::rtc::save_clock(c);
        if !ok { super::widgets::notify("Clock setting not saved", "It applies now but could not be written."); }
        return;
    }
    let mut a = *APPEARANCE.lock();
    let flip = click.is_some() || dir != 0;
    match row {
        0 => a.opacity = match click { Some(f) => (OPACITY.0 as i32 + (OPACITY.1 - OPACITY.0) as i32 * f / 1000) as u8, None => (a.opacity as i32 + dir * 5).clamp(0, 255) as u8 },
        1 => a.blur = match click { Some(f) => (BLUR.1 as i32 * f / 1000) as u8, None => (a.blur as i32 + dir).clamp(0, 255) as u8 },
        2 => a.text_scale = match click { Some(f) => SCALES[((f * SCALES.len() as i32 / 1000) as usize).min(SCALES.len() - 1)], None => a.next_scale(dir > 0) },
        3 => if flip { a.animations = !a.animations },
        4 => if flip { a.dock = !a.dock },
        5 => if flip { a.widgets = !a.widgets },
        6 => if flip { a.focus = !a.focus },
        7 => if flip { a.sounds = !a.sounds },
        _ => if flip { a.developer = !a.developer },
    }
    let staged = with_preview(|pv| {
        let mut s = pv.active().clone();
        s.appearance = a.clamp();
        pv.begin_preview(s, crate::time::uptime_ms(), 0)
    });
    apply_user_settings_live(&staged);
}
fn apply_appearance(a: hkos_kernel::appearance::Appearance, save: bool) {
    let a = a.clamp();
    *APPEARANCE.lock() = a;
    if !a.sounds { super::sound::clear_pending(); }
    super::boot::REDUCED_MOTION.store(!a.animations, Ordering::SeqCst);
    let dpi = fb::size().map(|(_, h)| if h >= 2000 { 200 } else if h >= 1400 { 150 } else { 100 }).unwrap_or(100);
    tx::set_scale(dpi * a.text_scale as u32 / 100);
    if save {
        let committed = with_preview(|pv| {
            let mut s = pv.active().clone();
            s.uid = session_uid();
            s.appearance = a;
            pv.begin_preview(s, crate::time::uptime_ms(), 0);
            pv.commit()
        });
        save_user_settings(&committed);
    }
}

const PC_TOP: i32 = 38; const PC_ROW: i32 = 64;
fn drive_icon(v: &hkos_kernel::drive_letters::Volume) -> super::brand::IconId {
    use hkos_kernel::drive_letters::MediumKind;
    if v.medium == MediumKind::Optical || v.fs.starts_with("ISO9660") { super::brand::IconId::DriveOptical }
    else if v.medium == MediumKind::Removable { super::brand::IconId::DriveUsb }
    else { super::brand::IconId::DriveInternal }
}
const CUR_W: usize = 18; const CUR_H: usize = 18;
impl Desktop {
    /// Save the scene pixels under the pointer, then draw the pointer on top (GFX-03).
    fn place_cursor(&mut self) {
        let (x, y) = (self.mx, self.my); self.cursor_at = (x, y);
        let c = &mut self.canvas;
        for r in 0..CUR_H { for k in 0..CUR_W { let (px, py) = (x + k as i32, y + r as i32);
            self.cursor_under[r * CUR_W + k] = if px >= 0 && py >= 0 && (px as usize) < c.w && (py as usize) < c.h { c.buf[py as usize * c.w + px as usize] } else { 0 }; } }
        for window in &self.windows {
            if let Kind::X11 {conn_id,window_id}=window.kind {
                crate::x11_srv::pointer_position(conn_id,window_id,x,y,window.x+2,window.y+TITLE_H+2);
            }
        }
        let owner = self.windows.iter().rev().find(|w| !w.minimized &&
            x >= w.x && y >= w.y && x < w.x+w.w && y < w.y+w.h)
            .and_then(|w| match &w.kind {
                Kind::Win32 { pid, .. } if y >= w.y + TITLE_H => Some(*pid),
                _ => None,
            });
        c.reset_clip();
        match crate::win_user::pointer_shape(owner, x, y) {
            0 => (),
            32513 => {
                c.fill(x,y,7,2,KG_NAVY); c.fill(x,y+14,7,2,KG_NAVY);
                c.fill(x+2,y,3,16,KG_NAVY); c.fill(x+3,y,1,16,0xffffff);
            }
            32514 | 32650 => {
                for i in 0..14 {
                    let inset = i.min(13-i);
                    c.fill(x+inset,y+i,14-2*inset,1,if i==0 || i==13 { KG_NAVY } else { KG_CYAN });
                }
            }
            32515 => {
                c.fill(x+6,y,3,15,KG_NAVY); c.fill(x,y+6,15,3,KG_NAVY);
                c.fill(x+7,y,1,15,0xffffff); c.fill(x,y+7,15,1,0xffffff);
            }
            _ => draw_cursor(c,x,y),
        }
    }
    /// Pointer-only frame: put back the saved background, draw the pointer at its new place,
    /// and copy only the coalesced `DamageList` cursor rectangles to the screen.
    fn move_cursor(&mut self) -> bool {
        let (ox, oy) = self.cursor_at; if (ox, oy) == (self.mx, self.my) { return false; }
        { let c = &mut self.canvas;
          for r in 0..CUR_H { for k in 0..CUR_W { let (px, py) = (ox + k as i32, oy + r as i32);
            if px >= 0 && py >= 0 && (px as usize) < c.w && (py as usize) < c.h { c.buf[py as usize * c.w + px as usize] = self.cursor_under[r * CUR_W + k]; } } } }
        self.place_cursor();
        let (nx, ny) = self.cursor_at;
        self.damage.add((ox, oy, CUR_W as i32, CUR_H as i32), self.w, self.h);
        self.damage.add((nx, ny, CUR_W as i32, CUR_H as i32), self.w, self.h);
        fb::present_damage(&self.canvas, &mut self.damage);
        true
    }
}
fn draw_cursor(c: &mut Canvas, x: i32, y: i32) {
    for r in 0..16 { let len = if r < 11 { r + 1 } else { 16 - r }; c.fill(x, y + r, len.max(1), 1, 0xFFFFFF); c.put(x, y + r, KG_NAVY); c.put(x + len, y + r, KG_CYAN); }
    c.fill(x, y + 16, 1, 1, 0x000000);
}

/// Frame budget for animations and deferred hover redraws (about 60 Hz).
const FRAME_MS: u64 = 16;
extern "C" fn desktop_thread(_: u64) {
    let Some((w, h)) = fb::size() else { return; };
    let mut d = Desktop::new(w, h);
    d.restore_display();
    super::boot::finish(6, super::boot::State::Ready);
    super::boot::stop();
    ACTIVE.store(true, Ordering::SeqCst);
    crate::kprintln!("HKOS_DESKTOP_READY {}x{}", d.w, d.h);
    super::sound::play(Sound::Startup);
    // Present the initial login frame before accepting queued input.
    crate::kprintln!("HKOS_LOGIN_FRAME_BEGIN");
    d.draw();
    d.dirty = false;
    if d.login.is_some() { crate::kprintln!("HKOS_LOGIN_READY"); }
    let mut login_ready_reported = d.login.is_some();
    let mut next_animation=0u64;
    let mut last_blink = 0u64; let mut last_widget_ms = crate::time::uptime_ms(); let mut last_pointer_ms = 0u64; let mut was_animating = false; let mut packages_gen = 0; let mut devices_gen = 0u64; let mut pnp_gen = 0u64;
    #[cfg(feature = "gfx-perf-test")]
    let (mut full_frames, mut pointer_frames, mut hover_changes, mut metric_second) = (0u64, 0u64, 0u64, 0u64);
    loop {
        d.display_tick();
        if poll_appearance_preview() { d.dirty = true; }
        if ASYNC_DIRTY.swap(false, Ordering::AcqRel) { d.dirty = true; }
        d.anim_clock.set_reduced_motion(Desktop::reduced());
        let _ = d.anim_clock.tick(crate::time::uptime_ms());
        if !d.notif_center.tick_toasts(crate::time::uptime_ms()).is_empty() { d.dirty = true; }
        loop {
            d.display_tick();
            let ev = EVENTS.lock().pop_front();
            match ev {
                Some(Event::Key(k)) => { d.key(k); d.dirty = true; }
                Some(Event::Mouse(mut dx, mut dy, b, wheel)) => {
                    if wheel == 0 && b == d.buttons {
                        let mut q = EVENTS.lock();
                        while let Some(&Event::Mouse(nx, ny, nb, 0)) = q.front() {
                            if nb != b { break; }
                            q.pop_front();
                            dx = dx.saturating_add(nx);
                            dy = dy.saturating_add(ny);
                        }
                    }
                    let (bb, was_dirty, before) = (d.buttons, d.dirty, d.hover_signature()); d.mouse(dx, dy, b, wheel);
                    // Plain movement within a hover target only updates the cursor. A transition
                    // schedules one full frame so entry/exit styling is still rendered.
                    if wheel == 0 && b == 0 && bb == 0 && d.drag.is_none() && !was_dirty {
                        if before != d.hover_signature() {
                            #[cfg(feature = "gfx-perf-test")]
                            { hover_changes += 1; }
                            if d.full_due == 0 { d.full_due = crate::time::uptime_ms() + FRAME_MS; }
                        }
                    }
                    else { d.dirty = true; }
                }
                None => break
            }
        }
        if d.login.is_none() { d.sync_win32(); d.sync_wayland(); d.sync_x11(); d.poll_transfers(); d.poll_extractions(); d.poll_driver_progress(crate::time::uptime_ms());
            if d.windows.iter().any(|w| w.title == "File transfers (live)") {
                let summary = transfer_summary(session_uid());
                for w in &mut d.windows { if w.title == "File transfers (live)" {
                    if let Kind::Text { body } = &mut w.kind { if *body != summary { *body = summary.clone(); d.dirty = true; } }
                } }
            }
        }
        let pg = super::programs::GENERATION.load(Ordering::Relaxed); if pg != packages_gen { packages_gen = pg; d.dirty = true; }
        let dg = super::devices::GENERATION.load(Ordering::Relaxed); if dg != devices_gen { devices_gen = dg; d.dirty = true; }
        let pnp_g = crate::drivers::pnp::GENERATION.load(Ordering::Relaxed);
        if pnp_g != pnp_gen {
            pnp_gen = pnp_g;
            super::devices::sync_pnp();
            if d.login.is_none() {
                for (title, body) in crate::drivers::pnp::take_notifications() {
                    crate::kprintln!("HKOS_PNP_NOTIFY title={}", title);
                    super::widgets::notify(&title, &body);
                }
            }
            d.dirty = true;
        }
        if crate::win_user::SHELL_REFRESH.swap(false,Ordering::AcqRel){d.refresh_desktop();d.dirty=true;}
        let wg = crate::win_user::GENERATION.load(Ordering::Relaxed); if wg != d.win32_gen { d.win32_gen = wg; d.dirty = true; }
        let wlg = crate::wayland_srv::GENERATION.load(Ordering::Relaxed); if wlg != d.wayland_gen { d.wayland_gen = wlg; d.dirty = true; }
        let x11g = crate::x11_srv::GENERATION.load(Ordering::Relaxed); if x11g != d.x11_gen { d.x11_gen = x11g; d.dirty = true; }
        let gen = crate::console::GENERATION.load(Ordering::Relaxed);
        if gen != d.console_gen {
            d.console_gen = gen;
            *TERM_SELECTION.lock() = None;
            if d.windows.iter().any(|w| matches!(w.kind, Kind::Terminal)) && d.full_due == 0 {
                d.full_due = crate::time::uptime_ms() + 33;
            }
        }
        let t = crate::drivers::rtc::local_now();
        let clock = format!("{:02}:{:02}", t.hour, t.minute);
        if clock != d.clock { d.clock = clock; d.dirty = true; }
        // Animations keep drawing; one more frame lands the final resting state even when a frame was slow.
        let anim=d.animating();
        let clock=crate::time::uptime_ms();
        if anim && (!was_animating || clock>=next_animation) {
            d.dirty=true;
            next_animation=clock.saturating_add(if d.frame_pressure>=8 {50}else{16});
        } else if !anim && was_animating {d.dirty=true}
        was_animating=anim;
        // Idle desktop: widgets refresh on a paced interval measured AFTER full frames,
        // and defer while active pointer motion is on the cursor-only fast-path.
        let widget_interval = if d.frame_pressure >= 4 || !d.caps.supports_hw_accel() { 5000 } else { 2000 };
        let pointer_active = clock.saturating_sub(last_pointer_ms) < 1500;
        if clock.saturating_sub(last_widget_ms) >= widget_interval && !pointer_active {
            last_widget_ms = clock;
            let tm = d.windows.iter().any(|w| matches!(w.kind, Kind::TaskMgr { .. }));
            if tm { tm_sample(); }
            if d.login.is_none() && (appearance().widgets || tm) { d.dirty = true; }
        }
        let blink = crate::time::uptime_ms() / 500;
        if blink != last_blink { last_blink = blink; let pv_timer = with_preview(|pv| pv.remaining_ms(crate::time::uptime_ms()).is_some()); if pv_timer || (d.smart_hub_open && d.hub_focus==0 && !d.smart_hub_query.is_empty() && !Desktop::reduced()) || d.display.is_some() || d.login.is_some() || d.focused().is_some_and(|w| matches!(w.kind, Kind::Terminal)) { d.dirty = true; } }
        if d.installer.as_ref().is_some_and(|w| w.scanning) { if let Some(v) = SCAN_RESULT.lock().take() { let w = d.installer.as_mut().unwrap(); w.disks = v; w.esp_sectors = *SCAN_ESP.lock(); w.bios_sectors = if *SCAN_BIOS.lock() { Some(hkos_kernel::installer::BIOS_BOOT_SECTORS) } else { None }; w.scanning = false; d.dirty = true; } }
        if let Some((p, pct, done, err)) = INSTALL_STATE.lock().take() { if let Some(w) = d.installer.as_mut() { w.progress = p; if pct > 0 || !done { w.pct = pct; } if done { w.running = false; w.note = err; } d.dirty = true; } }
        let now = crate::time::uptime_ms();
        if d.full_due != 0 && now >= d.full_due { d.dirty = true; }
        let cursor_moved = d.cursor_at != (d.mx, d.my);
        let fkind = hkos_kernel::damage::FramePacer::classify_frame(d.dirty, d.damage.is_empty(), cursor_moved);
        #[cfg(feature = "gfx-perf-test")]
        { match fkind { hkos_kernel::damage::FrameKind::FullRepaint => full_frames += 1, hkos_kernel::damage::FrameKind::CursorOnly => pointer_frames += 1, _ => {} } }
        match fkind {
            hkos_kernel::damage::FrameKind::FullRepaint => {
                let _ = d.pacer.try_enqueue();
                d.dirty = false; d.full_due = 0; d.damage.clear();
                d.draw();
                let end = crate::time::uptime_ms();
                let dur = end.saturating_sub(now);
                d.frame_pressure = hkos_kernel::smart_hub::frame_pressure(d.frame_pressure, dur);
                d.pacer.record_present(end, hkos_kernel::damage::FrameKind::FullRepaint);
                last_widget_ms = end;
                let st = crate::mm::frame::stats();
                let ram_mb = (st.total as u64 * 4) / 1024;
                let cpus = crate::arch::percpu::ONLINE.load(Ordering::Relaxed).max(1) as u8;
                let tel = hkos_kernel::ecosystem::VisualPressureTelemetry {
                    frame_time_ms: dur.min(u16::MAX as u64) as u16,
                    frame_budget_ms: FRAME_MS as u16,
                    gpu_mem_used_pct: 25,
                    thermal_c: 55,
                    on_battery: false,
                    battery_pct: 100,
                    has_hw_gpu: d.caps.supports_hw_accel(),
                    ram_mb,
                    cpu_cores: cpus,
                };
                VISUAL_GOV.lock().evaluate(&tel);
            }
            hkos_kernel::damage::FrameKind::PartialDamage => {
                let _ = d.pacer.try_enqueue();
                fb::present_damage(&d.canvas, &mut d.damage);
                d.pacer.record_present(crate::time::uptime_ms(), hkos_kernel::damage::FrameKind::PartialDamage);
            }
            hkos_kernel::damage::FrameKind::CursorOnly => {
                let _ = d.pacer.try_enqueue();
                if d.move_cursor() {
                    let end = crate::time::uptime_ms();
                    last_pointer_ms = end;
                    d.pacer.record_present(end, hkos_kernel::damage::FrameKind::CursorOnly);
                }
            }
            hkos_kernel::damage::FrameKind::Idle => {}
        }
        if !login_ready_reported && d.login.is_some() {
            login_ready_reported = true;
            crate::kprintln!("HKOS_LOGIN_READY");
        }
        #[cfg(feature = "gfx-perf-test")]
        { let second = crate::time::uptime_ms() / 1000; if second != metric_second { metric_second = second; crate::rawprintln!("HKOS_GFX_FRAME_STATS full={} pointer={} hover={}", full_frames, pointer_frames, hover_changes); } }
        // Sleep until input or the next deadline: a pending hover frame, an animation frame, or the 500 ms caret/clock tick.
        let next = if d.full_due != 0 { d.full_due.saturating_sub(now) } else if was_animating { FRAME_MS } else { 500 - now % 500 };
        wait_input(next.max(1));
    }
}

pub fn start() { crate::sched::spawn_kernel("desktop", desktop_thread, 0, crate::sched::PRIO_UI); }

/// Startup report for the Boot Log window; also saved for the session user to review later.
fn boot_log_report() -> String {
    let text = super::boot::export();
    let uid = session_uid();
    let docs = session_documents(uid);
    if crate::fs::lookup(&docs).is_err() { let _ = crate::fs::mkdir_as_mode(&docs, uid, uid, 0o700); }
    let path = format!("{}/boot-log.txt", docs);
    let saved = crate::fs::open_as(&path, crate::fs::O_WRITE | crate::fs::O_CREATE | crate::fs::O_TRUNC, uid, uid).and_then(|f| f.write(text.as_bytes()));
    let head = match saved { Ok(_) => alloc::format!("Saved a copy to {} (open it in My Documents).\n\n", path), Err(e) => alloc::format!("Could not save a copy ({:?}); the report is shown below.\n\n", e) };
    crate::kprintln!("HKOS_BOOT_LOG_SAVED {} bytes={} first_message={}", saved.is_ok(), text.len(), text.split("== Messages ==\n").nth(1).and_then(|m| m.lines().next()).unwrap_or(""));
    head + &text
}

/// Kinetic Midnight wallpaper: navy-to-violet sky, soft cyan/violet aurora bands and a few stars.
fn kinetic_wallpaper(wp: &mut Canvas) {
    let (w, h) = (wp.w as i32, wp.h as i32);
    wp.vgradient(0, 0, w, h, 0x060B24, 0x1B1145);
    for x in 0..w {
        // Two aurora ribbons from integer waves (kernel is soft-float: no trig).
        let t = (x * 1024 / w.max(1)) as i32;
        let wave = |p: i32, a: i32| -> i32 { let m = ((t + p) % 512 - 256).abs(); a * (256 - m) / 256 };
        let y1 = h * 30 / 100 + wave(0, h / 10) - wave(170, h / 16);
        let y2 = h * 52 / 100 + wave(300, h / 12) - wave(90, h / 20);
        for d in 0..(h / 7).max(1) {
            let a = (90 * (h / 7 - d) / (h / 7).max(1)) as u32;
            let p = y1 + d; if p >= 0 && p < h { let i = (p * w + x) as usize; wp.buf[i] = super::fb::lerp(wp.buf[i], kit::CYAN, a * 2 / 3); }
            let q = y2 - d; if q >= 0 && q < h { let i = (q * w + x) as usize; wp.buf[i] = super::fb::lerp(wp.buf[i], kit::VIOLET, a); }
        }
    }
    let mut seed = 0x9E37_79B9u32;
    for _ in 0..(w * h / 9000).max(20) {
        seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5;
        let (x, y) = ((seed % w as u32) as i32, ((seed >> 8) % (h as u32 * 2 / 3).max(1)) as i32);
        let i = (y * w + x) as usize; wp.buf[i] = super::fb::lerp(wp.buf[i], 0xFFFFFF, 120 + (seed >> 24) % 120);
    }
}
/// Current appearance settings (shared with widgets and login).
pub fn appearance() -> hkos_kernel::appearance::Appearance { *APPEARANCE.lock() }

/// Super+1..4 switches desktop; Super+Shift+1..4 (or the shifted symbol) moves the focused window there.
fn desk_key(ch: u8) -> Option<(usize, bool)> {
    match ch { b'1'..=b'4' => Some(((ch - b'1') as usize, false)), b'!' => Some((0, true)), b'@' => Some((1, true)), b'#' => Some((2, true)), b'$' => Some((3, true)), _ => None }
}

impl Desktop {
    fn all_windows(&self, d: usize) -> &Vec<Window> { if d == self.desks.cur { &self.windows } else { &self.desks.stash[d] } }
    fn save_layout(&self) {
        if self.restoring || self.login.is_some() { return; }
        let mut v = Vec::new();
        for d in 0..WS { for w in self.all_windows(d) {
            let (k, a) = match &w.kind { Kind::Terminal => ("terminal", String::new()), Kind::Files { path, .. } => ("files", path.clone()), Kind::SysInfo => ("sysinfo", String::new()), Kind::Settings { .. } => ("settings", String::new()), _ => continue };
            v.push(ws::Saved { desk: d, kind: k.to_string(), arg: a, x: w.x, y: w.y, w: w.w, h: w.h });
        } }
        let text = ws::format_layout(&self.desk_names, &v);
        if crate::fs::lookup("/home/.hkos").is_err() { let _ = crate::fs::mkdir_as("/home/.hkos", 0, 0); }
        let r = crate::fs::open_as(DESKTOPS_FILE, crate::fs::O_WRITE | crate::fs::O_CREATE | crate::fs::O_TRUNC, 0, 0).and_then(|f| f.write(text.as_bytes()));
        crate::kprintln!("HKOS_DESKTOPS_SAVED ok={} windows={}", r.is_ok(), v.len());
    }
    fn restore_layout(&mut self) {
        let Ok(b) = crate::fs::read_all(DESKTOPS_FILE) else { return; };
        let (names, saved) = ws::parse_layout(&String::from_utf8_lossy(&b));
        self.desk_names = names; self.restoring = true;
        let home = self.desks.cur;
        for s in &saved {
            self.desks.switch(&mut self.windows, s.desk);
            match s.kind.as_str() {
                "terminal" => self.open(Kind::Terminal), "sysinfo" => self.open(Kind::SysInfo), "settings" => self.open(Kind::Settings { row: 0 }),
                _ => { let p = if crate::fs::lookup(&s.arg).is_ok() { s.arg.clone() } else { session_home(session_uid()) }; self.open_files(&p); }
            }
            let (sw, sh) = (self.w, self.h - TASKBAR_H);
            if let Some(w) = self.windows.last_mut() { w.w = s.w.min(sw); w.h = s.h.min(sh); w.x = s.x.clamp(-w.w + 60, sw - 60); w.y = s.y.clamp(0, sh - TITLE_H); }
        }
        self.desks.switch(&mut self.windows, home);
        self.restoring = false; self.dirty = true;
        crate::kprintln!("HKOS_DESKTOPS_RESTORED windows={} names={}", saved.len(), self.desk_names.join("|"));
    }
    fn toggle_overview(&mut self) {
        if self.overview.take().is_some() { self.drag = None; self.dirty = true; return; }
        self.start_open = false; self.drag = None; self.context = None;
        // Downscaled wallpaper shared by the four previews.
        let (tw, th) = (320usize, (320 * self.h / self.w.max(1)) as usize);
        let mut thumb = alloc::vec![0u32; tw * th];
        for y in 0..th { for x in 0..tw { thumb[y * tw + x] = self.wallpaper[(y * self.h as usize / th) * self.w as usize + x * self.w as usize / tw]; } }
        self.overview = Some(Overview { goal: String::new(), rename: None, drag: None, thumb, tw, th, note: String::from("Drag a window onto another desktop to move it. Click a name to rename it.") });
        crate::kprintln!("HKOS_OVERVIEW open"); self.dirty = true;
    }
    /// Screen rectangles of the overview controls (goal box, Organize, four tiles with names, window cards).
    fn overview_layout(&self) -> Vec<(R, Ov)> {
        let (w, h) = (self.w, self.h); let mut v = Vec::new();
        let gw = (w - 220).min(720); let gx = (w - gw - 140) / 2;
        v.push(((gx, 92, gw, 40), Ov::Goal)); v.push(((gx + gw + 12, 92, 128, 40), Ov::Organize));
        v.push(((w - 60, 24, 36, 36), Ov::Close));
        let gap = 24; let tw = (w - gap * (WS as i32 + 1)) / WS as i32; let th = tw * (h - TASKBAR_H) / w;
        let ty = 190.max((h - TASKBAR_H - th) / 2 - 20);
        for d in 0..WS {
            let tx0 = gap + d as i32 * (tw + gap);
            v.push(((tx0, ty, tw, th), Ov::Tile(d)));
            for (i, win) in self.all_windows(d).iter().enumerate() {
                if win.minimized { continue; }
                let (x, y, ww, hh) = (tx0 + win.x.max(0) * tw / w, ty + win.y.max(0) * th / (h - TASKBAR_H), (win.w * tw / w).max(28), (win.h * th / (h - TASKBAR_H)).max(18));
                v.push(((x, y, ww.min(tx0 + tw - x), hh.min(ty + th - y)), Ov::Win(d, i)));
            }
            v.push(((tx0, ty + th + 10, tw, 30), Ov::Name(d)));
        }
        v
    }
    fn overview_hit(&self, x: i32, y: i32) -> Option<Ov> {
        // Window cards are listed before their tile; later windows are on top, so search cards in reverse first.
        let l = self.overview_layout();
        l.iter().rev().find(|(r, o)| matches!(o, Ov::Win(..)) && inside(*r, x, y)).or_else(|| l.iter().find(|(r, o)| !matches!(o, Ov::Win(..)) && inside(*r, x, y))).map(|(_, o)| *o)
    }
    fn overview_press(&mut self, x: i32, y: i32) {
        let hit = self.overview_hit(x, y); let o = self.overview.as_mut().unwrap();
        if !matches!(hit, Some(Ov::Name(_))) { if let Some((d, n)) = o.rename.take() { self.commit_rename(d, &n); } }
        let o = self.overview.as_mut().unwrap();
        match hit {
            Some(Ov::Win(d, i)) => o.drag = Some((d, i)),
            Some(Ov::Tile(d)) => { self.overview = None; self.switch_desk(d); }
            Some(Ov::Name(d)) => { if o.rename.is_none() { o.rename = Some((d, String::new())); } }
            Some(Ov::Organize) => self.organize(),
            Some(Ov::Close) => self.overview = None,
            Some(Ov::Goal) | None => {}
        }
        self.dirty = true;
    }
    fn overview_release(&mut self, x: i32, y: i32) {
        let Some((from, i)) = self.overview.as_mut().and_then(|o| o.drag.take()) else { return; };
        let target = self.overview_layout().into_iter().find(|(r, o)| matches!(o, Ov::Tile(_) | Ov::Name(_)) && inside(*r, x, y)).map(|(_, o)| match o { Ov::Tile(d) | Ov::Name(d) => d, _ => 0 });
        match target {
            Some(to) if to != from => {
                let title = self.all_windows(from).get(i).map(|w| w.title.clone()).unwrap_or_default();
                if self.desks.move_between(&mut self.windows, from, i, to) {
                    let note = format!("Moved \"{}\" to {}.", title, self.desk_names[to]);
                    crate::kprintln!("HKOS_DESKTOP_MOVE {} -> {}", from + 1, to + 1);
                    if let Some(o) = self.overview.as_mut() { o.note = note; }
                    self.save_layout();
                }
            }
            Some(d) => { if let Some(id) = self.all_windows(d).get(i).map(|w| w.id) { self.overview = None; self.switch_desk(d); self.focus(id); } }
            None => {}
        }
        self.dirty = true;
    }
    fn commit_rename(&mut self, d: usize, n: &str) {
        if n.trim().is_empty() { return; } // empty keeps the current name
        self.desk_names[d] = ws::clean_name(n, d); crate::kprintln!("HKOS_DESKTOP_RENAMED {} {}", d + 1, self.desk_names[d]); self.save_layout();
    }
    fn overview_key(&mut self, ev: KeyEvent) {
        let o = self.overview.as_mut().unwrap();
        if let Some((d, n)) = o.rename.as_mut() {
            match ev.key {
                Key::Enter => { let (d, n) = (*d, core::mem::take(n)); o.rename = None; self.commit_rename(d, &n); }
                Key::Escape => o.rename = None,
                Key::Backspace => { n.pop(); }
                Key::Char(c) if (0x20..0x7f).contains(&c) && n.len() < ws::MAX_NAME => n.push(c as char),
                _ => {}
            }
            return;
        }
        match ev.key {
            Key::Escape => self.overview = None,
            Key::Enter => self.organize(),
            Key::Backspace => { o.goal.pop(); }
            Key::Char(c) if (0x20..0x7f).contains(&c) && o.goal.len() < 120 => o.goal.push(c as char),
            _ => {}
        }
    }
    /// Organise every open window by the typed goal (offline rules in pure/workspaces.rs) and tile each desktop.
    fn organize(&mut self) {
        let goal = self.overview.as_ref().map(|o| o.goal.trim().to_string()).unwrap_or_default();
        if goal.is_empty() { if let Some(o) = self.overview.as_mut() { o.note = "Type what you want to work on first, e.g. \"write my report\".".into(); } return; }
        let mut all: Vec<Window> = Vec::new();
        for d in 0..WS { if d == self.desks.cur { all.append(&mut self.windows); } else { all.append(&mut self.desks.stash[d]); } }
        let tags: Vec<(ws::Group, &str)> = all.iter().map(|w| (match w.kind { Kind::Terminal => ws::Group::Dev, Kind::Files { .. } | Kind::ThisPc { .. } | Kind::Text { .. } => ws::Group::Files, Kind::SysInfo | Kind::Settings { .. } | Kind::ControlGallery | Kind::Accessibility | Kind::SmartExplorer | Kind::Installer | Kind::Updates { .. } | Kind::Network { .. } | Kind::TaskMgr { .. } | Kind::Programs | Kind::Devices | Kind::SupportUs | Kind::SoftwareHome | Kind::MediaPlayer | Kind::Photos { .. } | Kind::Paint | Kind::Writer | Kind::Calendar { .. } | Kind::Meetings => ws::Group::System, Kind::Win32 { .. } | Kind::Wayland { .. } | Kind::X11 { .. } => ws::Group::Files }, w.title.as_str())).collect();
        let (dest, names) = ws::plan(&goal, &tags);
        let mut sets: [Vec<Window>; WS] = Default::default();
        for (w, d) in all.into_iter().zip(dest) { sets[d].push(w); }
        let (sw, sh) = (self.w - 300, self.h - TASKBAR_H - 16);
        for set in sets.iter_mut() { let r = ws::tile(set.len(), sw - 16, sh); for (w, (x, y, ww, hh)) in set.iter_mut().zip(r) { (w.x, w.y, w.w, w.h) = (8 + x, 8 + y, ww - 8, hh - 8); w.minimized = false; w.restore = None; } }
        let cur = self.desks.cur;
        for (d, set) in sets.into_iter().enumerate() { if d == cur { self.windows = set; } else { self.desks.stash[d] = set; } }
        let moved = (0..WS).map(|d| self.desks.count(&self.windows, d)).collect::<Vec<_>>();
        self.desk_names = names;
        crate::kprintln!("HKOS_DESKTOPS_ORGANIZED goal={} counts={:?}", goal, moved);
        super::widgets::notify("Desktops organized", &format!("Windows grouped for \"{}\".", goal));
        if let Some(o) = self.overview.as_mut() { o.note = format!("Grouped for \"{}\". Windows for this goal are on {}.", goal, self.desk_names[0]); }
        self.save_layout(); self.dirty = true;
    }
    fn draw_overview(&mut self) {
        let layout = self.overview_layout();
        let (w, h) = (self.w, self.h); let (mx, my) = (self.mx, self.my); let cur = self.desks.cur;
        let o = self.overview.as_ref().unwrap();
        let wins: Vec<Vec<(String, bool)>> = (0..WS).map(|d| self.all_windows(d).iter().map(|w| (w.title.clone(), matches!(w.kind, Kind::Terminal))).collect()).collect();
        let c = &mut self.canvas;
        c.blur(0, 0, w, h - TASKBAR_H, 6); c.tint(0, 0, w, h - TASKBAR_H, 0x040A1E, 170);
        tx::draw(c, 32, 26, "Desktops", Face::Semibold, 28, KG_TEXT);
        tx::draw_fit(c, 32, 64, "Previews show where each window sits. Super+Tab or Esc closes.", Face::Regular, 13, KG_MUTED, w - 120);
        for (r, item) in &layout {
            let (x, y, rw, rh) = *r; let hover = inside(*r, mx, my);
            match *item {
                Ov::Goal => {
                    c.fill_rounded(x, y, rw, rh, [12; 4], 0xFFFFFF, 20); c.stroke_rounded(x, y, rw, rh, 12, 1, if o.rename.is_none() { KG_CYAN } else { 0x2A3A5C }, 230);
                    let (t, col) = if o.goal.is_empty() { ("What do you want to work on? e.g. write my report, debug the installer", KG_MUTED) } else { (o.goal.as_str(), KG_TEXT) };
                    let tw = tx::draw_fit(c, x + 16, y + (rh - tx::line_h(Face::Regular, 15)) / 2, t, Face::Regular, 15, col, rw - 32);
                    if o.rename.is_none() && (crate::time::uptime_ms() / 500) % 2 == 0 { let cx = if o.goal.is_empty() { x + 16 } else { x + 16 + tw }; c.fill(cx + 1, y + 10, 2, rh - 20, KG_CYAN); }
                }
                Ov::Organize => { c.fill_rounded(x, y, rw, rh, [12; 4], KG_CYAN, if hover { 255 } else { 210 }); tx::draw_center(c, x + rw / 2, y + (rh - tx::line_h(Face::Semibold, 15)) / 2, rw - 8, "Organize", Face::Semibold, 15, 0x04121F); }
                Ov::Close => { c.aa_disc(x + rw / 2, y + rh / 2, rw / 2, if hover { 0x334766 } else { 0x1C2A44 }); let (cx, cy) = (x + rw / 2, y + rh / 2); c.aa_line(cx - 6, cy - 6, cx + 6, cy + 6, KG_TEXT, 2); c.aa_line(cx + 6, cy - 6, cx - 6, cy + 6, KG_TEXT, 2); }
                Ov::Tile(d) => {
                    c.soft_shadow(x, y, rw, rh, 10, 10, 120);
                    // Scale the shared wallpaper thumbnail into the tile (nearest).
                    for yy in 0..rh { let sy = (yy as usize * o.th) / rh.max(1) as usize; for xx in 0..rw { let sx = (xx as usize * o.tw) / rw.max(1) as usize; c.put(x + xx, y + yy, o.thumb[sy * o.tw + sx]); } }
                    if d != cur { c.tint(x, y, rw, rh, 0x050B1F, 70); }
                    let drop = o.drag.is_some_and(|(f, _)| f != d) && hover;
                    c.stroke_rounded(x - 2, y - 2, rw + 4, rh + 4, 10, if d == cur || drop { 3 } else { 1 }, if drop { 0xFFFFFF } else if d == cur { KG_CYAN } else { 0x3A4E72 }, 255);
                    if wins[d].is_empty() { tx::draw_center(c, x + rw / 2, y + rh / 2 - 8, rw - 10, "No windows", Face::Regular, 13, 0xCFE0F0); }
                }
                Ov::Name(d) => {
                    let editing = o.rename.as_ref().filter(|(rd, _)| *rd == d);
                    let label = match editing { Some((_, n)) if !n.is_empty() => n.clone(), Some(_) => format!("New name for {} (Enter saves, Esc cancels)", self.desk_names[d]), None => format!("{}  {}", d + 1, self.desk_names[d]) };
                    if editing.is_some() || hover { c.fill_rounded(x, y, rw, rh, [8; 4], 0xFFFFFF, if editing.is_some() { 30 } else { 14 }); }
                    if editing.is_some() { c.stroke_rounded(x, y, rw, rh, 8, 1, KG_CYAN, 255); }
                    let lw = tx::draw_fit(c, x + 10, y + (rh - tx::line_h(Face::Semibold, 15)) / 2, &label, Face::Semibold, 15, if d == cur { KG_CYAN } else { KG_TEXT }, rw - 20);
                    if editing.is_some() && (crate::time::uptime_ms() / 500) % 2 == 0 { c.fill(x + 12 + lw, y + 6, 2, rh - 12, KG_CYAN); }
                }
                Ov::Win(d, i) => {
                    if o.drag == Some((d, i)) { continue; }
                    let (t, term) = &wins[d][i];
                    draw_card(c, x, y, rw, rh, t, *term, hover);
                }
            }
        }
        if let Some((d, i)) = o.drag { if let Some((t, term)) = wins.get(d).and_then(|v| v.get(i)) { let (_, (rw, rh)) = layout.iter().find(|(_, it)| *it == Ov::Win(d, i)).map(|(r, _)| ((), (r.2, r.3))).unwrap_or(((), (120, 70))); draw_card(c, mx - rw / 2, my - 10, rw, rh, t, *term, true); } }
        tx::draw_center(c, w / 2, h - TASKBAR_H - 44, w - 80, &o.note, Face::Regular, 14, 0xD5E2F0);
    }
}

fn draw_card(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, title: &str, term: bool, hi: bool) {
    c.fill_rounded(x, y, w, h, [5; 4], if term { 0x050B16 } else { 0x0F1E36 }, 235);
    c.fill_rounded(x, y, w, 14.min(h), [5, 5, 0, 0], 0x1A2B48, 255);
    c.stroke_rounded(x, y, w, h, 5, 1, if hi { KG_CYAN } else { 0x4A6A96 }, 255);
    c.set_clip(x + 3, y, w - 6, h); tx::draw_fit(c, x + 5, y + 1, title, Face::Regular, 10, KG_TEXT, w - 10); c.reset_clip();
}

static TERM_FONT: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(14);
static TERM_LIGHT: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
fn term_font(delta: i32) { let n = TERM_FONT.load(Ordering::Relaxed) as i32; TERM_FONT.store((n + delta).clamp(10, 22) as usize, Ordering::Relaxed); }
static TERM_SCROLL: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
/// Length of a shell prompt ("/path> " or "C:\\...> ") at the start of a terminal line.
fn term_prompt_len(s: &str) -> Option<usize> {
    if !(s.starts_with('/') || s.as_bytes().get(1) == Some(&b':')) { return None; }
    s.find("> ").filter(|&i| !s[..i].contains(' ')).map(|i| i + 2)
}

const NET_ROW_H: i32 = 38;
fn net_row_y(y: i32, i: usize) -> i32 { y + 156 + i as i32 * NET_ROW_H + if i >= hkos_kernel::netcfg::F_MODE6 { 14 } else { 0 } + if i == hkos_kernel::netcfg::F_SAVE { 14 } else { 0 } }
/// My Network: live status on top, then the editable IPv4 / IPv6 address, gateway and DNS settings.
fn draw_network(c: &mut Canvas, x: i32, y: i32, w: i32, f: &hkos_kernel::netcfg::Form) {
    use hkos_kernel::netcfg::{is_text, FIELDS, F_MODE4, F_MODE6, F_SAVE, LABELS};
    let (_, pal) = active_theme();
    tx::draw(c, x + 20, y + 12, "My Network", Face::Semibold, 22, pal.text);
    let info = crate::net::info();
    let mut ly = y + 44;
    for l in info.lines().take(4) { tx::draw_fit(c, x + 20, ly, l.trim(), Face::Regular, 12, pal.text2, w - 40); ly += 16; }
    tx::draw_fit(c, x + 20, ly, &crate::net::dns_status(), Face::Regular, 12, pal.text2, w - 40);
    tx::draw_fit(c, x + 20, ly + 16, &crate::net::lease_status(), Face::Regular, 12, pal.text2, w - 40);
    let (lw, fx) = (220.min(w / 3), x + 20 + 220.min(w / 3) + 10); let fw = (x + w - 20 - fx).max(60);
    for i in 0..FIELDS {
        let ry = net_row_y(y, i); let on = f.enabled(i); let sel = i == f.sel;
        if i == F_MODE4 || i == F_MODE6 { tx::draw(c, x + 20, ry - 16, if i == F_MODE4 { "IPv4" } else { "IPv6" }, Face::Semibold, 13, pal.accent); }
        if sel { c.fill_rounded(x + 10, ry - 4, w - 20, NET_ROW_H - 4, [10; 4], pal.accent, 22); }
        let st = if sel { kit::State::Focused } else { kit::State::Normal };
        if i == F_SAVE { kit::themed_button(c, pal, x + 20, ry, 200.min(w - 40), 28, LABELS[i], if sel { kit::State::Selected } else { kit::State::Normal }); continue; }
        tx::draw_fit(c, x + 22, ry + 6, LABELS[i], Face::Regular, 14, if on { pal.text } else { pal.text2 }, lw);
        if !is_text(i) {
            let fixed = if i == F_MODE4 { f.v4_static } else { f.v6_static };
            kit::themed_switch(c, pal, fx, ry + 2, fixed, st);
            tx::draw_fit(c, fx + 56, ry + 6, if fixed { "Fixed (manual)" } else if i == F_MODE4 { "Automatic (DHCP)" } else { "Automatic (SLAAC)" }, Face::Regular, 14, pal.text, fw - 56);
            continue;
        }
        c.fill_rounded(fx, ry, fw, 28, [8; 4], pal.control_bg(), if on { 235 } else { 110 });
        c.stroke_rounded(fx, ry, fw, 28, 8, 1, if sel { pal.focus_ring() } else { pal.border(false) }, 235);
        let t = &f.text[i];
        let hint = match i { 1 => "192.168.1.20/24", 2 => "192.168.1.1", 3 => "automatic, or 1.1.1.1, 9.9.9.9", 5 => "2001:db8::20/64", 6 => "fe80::1 (empty = router advertised)", _ => "automatic, or 2606:4700:4700::1111" };
        if !on { tx::draw_fit(c, fx + 10, ry + 6, "set automatically", Face::Regular, 13, pal.text2, fw - 20); }
        else if t.is_empty() { tx::draw_fit(c, fx + 10, ry + 6, hint, Face::Regular, 13, pal.text2, fw - 20); }
        else { let shown = tx::fit(t, Face::Mono, 13, fw - 24); tx::draw(c, fx + 10, ry + 6, &shown, Face::Mono, 13, pal.text); }
        if sel && on && (crate::time::uptime_ms() / 500) % 2 == 0 { let cw = if t.is_empty() { 0 } else { tx::measure(&tx::fit(t, Face::Mono, 13, fw - 24), Face::Mono, 13) }; c.fill(fx + 11 + cw, ry + 6, 2, 16, pal.accent); }
    }
    let my = net_row_y(y, F_SAVE) + 40;
    if !f.message.is_empty() { tx::draw_fit(c, x + 20, my, &f.message, Face::Regular, 13, if f.error { pal.warning } else { pal.success }, w - 40); }
    tx::draw_fit(c, x + 20, my + 22, "Up/Down/Tab: choose  \u{2022}  Space: switch  \u{2022}  type addresses  \u{2022}  Esc: undo edits  \u{2022}  Enter on Save", Face::Regular, 12, pal.text2, w - 40);
    tx::draw_fit(c, x + 20, my + 40, "Diagnose in Terminal: netdiag, ipconfig /all, nslookup, tracert, Test-NetConnection", Face::Regular, 12, pal.text2, w - 40);
}
fn network_save(f: &mut hkos_kernel::netcfg::Form) {
    match f.to_settings() {
        Err(e) => { f.message = e; f.error = true; }
        Ok(s) => match crate::net::save_settings(s) {
            Ok(()) => { f.message = String::from("Saved and applied. These settings are used from now on and after restart."); f.error = false; super::widgets::notify("Network settings saved", "New addresses are in use now."); }
            Err(e) => { f.message = e; f.error = true; }
        },
    }
}
#[allow(dead_code)]
/// My Network: live adapter, IPv4 and IPv6 state plus what HKOS supports and how to check it.
fn network_report() -> String {
    let mut s = crate::net::info();
    s += "\nSupported wired adapters: Intel e1000 family (82540-82547, 82571-82574), virtio-net (QEMU/KVM, legacy interface), AMD PCnet, Realtek RTL8139.\n";
    s += "Wi-Fi and Bluetooth are not supported yet.\n";
    s += "IPv4 address comes from DHCP; IPv6 uses a link-local address and SLAAC from router advertisements.\n";
    s += "To find a problem, open Terminal and run: netdiag\n"; s
}

// ---- Task Manager (model and rules in pure/taskmgr.rs) ----
const TM_TOP: i32 = 96; const TM_ROW: i32 = 26; const TM_FOOT: i32 = 80;
struct TmState { at: u64, prev: Vec<(u64, u64)>, idle: u64, rows: Vec<hkos_kernel::taskmgr::Row>, busy: u32, msg: String }
static TM: SpinLock<TmState> = SpinLock::new(TmState { at: 0, prev: Vec::new(), idle: 0, rows: Vec::new(), busy: 0, msg: String::new() });
fn idle_total() -> u64 { (0..crate::arch::percpu::ONLINE.load(Ordering::Relaxed) as usize).map(|i| crate::arch::percpu::get(i).map_or(0, |p| p.idle_ticks.load(Ordering::Relaxed))).sum() }
/// Takes a sample; CPU figures are the share since the previous sample (first sample: since boot).
fn tm_sample() {
    use hkos_kernel::taskmgr as tm;
    let now: Vec<tm::Proc> = crate::process::list().into_iter().filter(|p| !p.exited).map(|p| tm::Proc { pid: p.pid as u64, uid: p.uid, name: p.name, ticks: p.ticks, pages: p.pages, threads: p.threads }).collect();
    let (t, idle, cpus) = (crate::time::ticks(), idle_total(), (crate::arch::percpu::ONLINE.load(Ordering::Relaxed) as u64).max(1));
    let mut s = TM.lock();
    let el = t.saturating_sub(s.at);
    s.rows = tm::rows(&s.prev, &now, el, cpus);
    s.busy = tm::busy_permille(idle.saturating_sub(s.idle), el, cpus);
    s.prev = now.iter().map(|p| (p.pid, p.ticks)).collect(); s.at = t; s.idle = idle;
}
fn tm_end(sel: u64) {
    let Some(r) = TM.lock().rows.iter().find(|r| r.pid == sel).cloned() else { return };
    let caller = crate::process::SESSION_UID.load(Ordering::Relaxed);
    let msg = if !hkos_kernel::taskmgr::may_end(caller, r.uid, r.pid) { format!("Not allowed to end {} (another account's or a system task)", r.name) }
        else { match crate::process::kill(r.pid as _) { Ok(()) => { crate::kprintln!("HKOS_TASKMGR_END pid={} name={}", r.pid, r.name); format!("Ended {}", r.name) } Err(_) => format!("{} had already stopped", r.name) } };
    super::sound::play(if msg.starts_with("Ended") { Sound::FileOp } else { Sound::Error });
    TM.lock().msg = msg; tm_sample();
}
fn tm_group_action(sel: u64, sig: u32) {
    let uid = session_uid();
    let result = crate::process::get(sel as _).and_then(|p| {
        if !hkos_kernel::authorization::process_control(uid, p.uid) { return None; }
        let owner = p.pipeline_owner.load(Ordering::Acquire);
        let group = p.pipeline_group.load(Ordering::Acquire);
        if group == 0 { return None; }
        Some((group, crate::process::desktop_signal_pipeline_group(uid, owner, group, sig)))
    });
    let msg = match result {
        Some((g, Ok(n))) => format!("Job {}: request sent to {} members", g, n),
        Some((g, Err(e))) => format!("Job {}: error {}", g, e),
        None => String::from("Select an authorized native job member"),
    };
    TM.lock().msg = msg;
    tm_sample();
}
/// Keep the selected process visible, using the same viewport for painting and hit testing.
fn tm_process_first(rows: &[hkos_kernel::taskmgr::Row], selected: u64, content_h: i32) -> usize {
    let visible = ((content_h - TM_TOP - TM_FOOT) / TM_ROW).max(1) as usize;
    let index = rows.iter().position(|r| r.pid == selected).unwrap_or(0);
    index.saturating_sub(visible.saturating_sub(1)).min(rows.len().saturating_sub(visible))
}
fn draw_taskmgr(c: &mut Canvas, ix: i32, iy: i32, iw: i32, ih: i32, selected: u64) {
    use hkos_kernel::taskmgr::pct_text;
    let (_, pal) = active_theme();
    let (rows, busy, msg) = { let s = TM.lock(); (s.rows.clone(), s.busy, s.msg.clone()) };
    let st = crate::mm::frame::stats();
    let (used, total) = ((st.total - st.free) * 4096, st.total * 4096);
    tx::draw(c, ix + 16, iy + 10, &format!("CPU {}   Memory {} of {} MiB   {} processes", pct_text(busy), used >> 20, total >> 20, rows.len()), Face::Semibold, 14, pal.text);
    let bw = ((iw - 44)/2).max(1);
    let pm = if total > 0 { (used * 1000 / total) as i32 } else { 0 };
    for (x,value) in [(ix+16,busy.min(1000) as i32),(ix+28+bw,pm)] {
        c.fill_rounded(x, iy+34, bw, 8, [4;4], pal.control_bg(), 210);
        let width = bw * value / 1000;
        if width > 0 { c.fill_rounded(x,iy+34,width,8,[4;4],if value>=900 {pal.warning} else {pal.accent},255); }
    }
    let gs = crate::drivers::virtio_gpu::stats();
    tx::draw_fit(c, ix + 208, iy + 47, &format!("GPU: {} | {} presents | {} KiB", crate::drivers::display::backend_name(), gs.frames, gs.bytes / 1024), Face::Semibold, 12, pal.text, (iw - 224).max(0));
    tm_tabs(c, ix, iy, false);
    let cols = [(ix + 16, "Job / state / name"), (ix + iw - 330, "PID"), (ix + iw - 250, "CPU"), (ix + iw - 160, "Memory"), (ix + iw - 70, "Threads")];
    for (x, h) in cols { tx::draw(c, x, iy + TM_TOP - 22, h, Face::Semibold, 12, pal.text); }
    // Aggregate only visible, authorized group members. Keep process rows and
    // their existing individual termination semantics unchanged.
    let caller = crate::process::SESSION_UID.load(Ordering::Relaxed);
    let mut groups = alloc::collections::BTreeMap::new();
    let mut keys = Vec::with_capacity(rows.len());
    for r in &rows {
        let key = crate::process::get(r.pid as _).and_then(|p| {
            let group = p.pipeline_group.load(Ordering::Acquire);
            if group == 0 || !hkos_kernel::authorization::process_control(caller, p.uid) { return None; }
            Some((p.pipeline_owner.load(Ordering::Acquire), group))
        });
        if let Some(k) = key {
            let totals = groups.entry(k).or_insert((0u32, 0u64, 0usize, 0usize));
            totals.0 = totals.0.saturating_add(r.cpu_permille).min(1000);
            totals.1 = totals.1.saturating_add(r.mem_bytes);
            totals.2 = totals.2.saturating_add(r.threads);
            totals.3 += 1;
        }
        keys.push(key);
    }
    let mut states = alloc::collections::BTreeMap::new();
    let first = tm_process_first(&rows, selected, ih);
    for (i, r) in rows.iter().enumerate().skip(first) {
        let y = iy + TM_TOP + (i - first) as i32 * TM_ROW; if y + TM_ROW > iy + ih - TM_FOOT { break; }
        if r.pid == selected { c.fill_rounded(ix + 8, y, iw - 16, TM_ROW - 2, [6; 4], pal.accent, 45); }
        let label = if let Some(k) = keys[i] {
            let state = states.entry(k).or_insert_with(|| {
                match crate::process::pipeline_stop_snapshot_timed(k.0, k.1, true) {
                    Ok((bits, elapsed)) => {
                        let live = bits & 0x7fff_ffff;
                        let parked = (bits >> 31) & 0x7fff_ffff;
                        let requested = (bits >> 62) & 1 != 0;
                        let state = if !requested { "Active" } else if live != 0 && parked == live { "Parked (sample)" } else if elapsed >= 5000 { "Hold delayed" } else { "Holding" };
                        format!("{} {}/{}", state, parked, live)
                    },
                    Err(_) => String::from("Snapshot unavailable"),
                }
            });
            format!("J{} {} {}", k.1, state, r.name)
        } else { r.name.clone() };
        tx::draw_fit(c, ix + 16, y + 4, &label, Face::Regular, 13, pal.text, iw - 360);
        tx::draw(c, ix + iw - 330, y + 4, &format!("{}", r.pid), Face::Regular, 13, pal.text);
        let load = r.cpu_permille.min(1000) as i32;
        if load > 0 { c.fill(ix+iw-250,y+TM_ROW-4,(72*load/1000).max(1),2,pal.accent); }
        tx::draw(c, ix + iw - 250, y + 4, &pct_text(r.cpu_permille), Face::Regular, 13, pal.text);
        tx::draw(c, ix + iw - 160, y + 4, &format!("{}.{} MiB", r.mem_bytes >> 20, (r.mem_bytes & 0xFFFFF) * 10 >> 20), Face::Regular, 13, pal.text);
        tx::draw(c, ix + iw - 70, y + 4, &format!("{}", r.threads), Face::Regular, 13, pal.text);
    }
    let fy = iy + ih - TM_FOOT + 8;
    let summary = rows.iter().position(|r| r.pid == selected).and_then(|i| keys.get(i).copied().flatten()).and_then(|k| groups.get(&k).map(|t| format!("Job {}: {} proc, {} threads, CPU {}, {} MiB summed", k.1, t.3, t.2, pct_text(t.0), t.1 >> 20)));
    tx::draw_fit(c, ix + 16, fy + 6, if msg.is_empty() { summary.as_deref().unwrap_or("Select a program, then End task (or press Delete)") } else { &msg }, Face::Regular, 12, pal.text, iw - 190);
    c.fill_rounded(ix + iw - 142, fy, 126, 28, [8; 4], 0xF43F5E, 220);
    tx::draw_center(c, ix + iw - 142 + 63, fy + 5, 126, "End task", Face::Semibold, 13, 0xFFFFFF);
    let enabled = rows.iter().position(|r| r.pid == selected).and_then(|i| keys.get(i).copied().flatten()).is_some();
    for (x, width, label, color) in [(16, 96, "Hold job", 0xB45309), (120, 96, "Resume job", 0x047857), (224, 136, "Terminate job", 0xBE123C)] {
        c.fill_rounded(ix + x, fy + 34, width, 28, [8; 4], if enabled { color } else { 0x475569 }, 220);
        tx::draw_center(c, ix + x + width / 2, fy + 39, width, label, Face::Semibold, 12, 0xFFFFFF);
    }

}

fn tm_tabs(c: &mut Canvas, ix: i32, iy: i32, jobs: bool) {
    let (_, pal) = active_theme();
    for (x, label, active) in [(16, "Processes", !jobs), (106, "Jobs", jobs)] {
        c.fill_rounded(ix+x, iy+44, 88, 22, [5;4], if active { pal.accent } else { pal.control_bg() }, if active { if pal.is_light() || pal.is_high_contrast() { 230 } else { 90 } } else { 180 });
        let fg = if active && (pal.is_light() || pal.is_high_contrast()) { pal.on_accent() } else { pal.text };
        tx::draw_center(c, ix+x+44, iy+47, 88, label, Face::Semibold, 12, fg);
    }
}
fn tm_jobs() -> alloc::collections::BTreeMap<(u64,u64), (u32,u64,usize,usize)> {
    let rows = TM.lock().rows.clone();
    let uid = session_uid();
    let mut groups = alloc::collections::BTreeMap::new();
    for r in rows {
        if let Some(p) = crate::process::get(r.pid as _) {
            let k = (p.pipeline_owner.load(Ordering::Acquire), p.pipeline_group.load(Ordering::Acquire));
            if k.1 == 0 || !hkos_kernel::authorization::process_control(uid,p.uid) { continue; }
            let t = groups.entry(k).or_insert((0u32,0u64,0usize,0usize));
            t.0 = t.0.saturating_add(r.cpu_permille).min(1000); t.1 = t.1.saturating_add(r.mem_bytes); t.2 = t.2.saturating_add(r.threads); t.3 += 1;
        }
    }
    groups
}
fn tm_token_action(t: &crate::process::DesktopJobToken, sig: u32) {
    let msg = match crate::process::desktop_signal_job_token(session_uid(),t,sig) { Ok(n) => format!("Job {}: request sent to {} members",t.group(),n), Err(e) => format!("Job {}: refused ({})",t.group(),e) };
    TM.lock().msg = msg; tm_sample();
}
fn tm_job_action(k: (u64,u64), sig: u32) {
    if !tm_jobs().contains_key(&k) { TM.lock().msg = String::from("Job no longer available"); return; }
    let msg = match crate::process::desktop_signal_pipeline_group(session_uid(),k.0,k.1,sig) {
        Ok(n) => format!("Job {}: request sent to {} members",k.1,n), Err(e) => format!("Job {}: error {}",k.1,e),
    }; TM.lock().msg = msg; tm_sample();
}
fn draw_jobs(c: &mut Canvas, ix: i32, iy: i32, iw: i32, ih: i32, token: Option<&crate::process::DesktopJobToken>) {
    let (_, pal) = active_theme();
    let selected = token.and_then(|t| crate::process::desktop_job_token(session_uid(),t.key().0,t.key().1).ok().filter(|current| current == t).map(|_| t.key()));
    let groups = tm_jobs();
    tx::draw(c,ix+16,iy+10,&format!("{} native jobs",groups.len()),Face::Semibold,14,pal.text);
    tm_tabs(c,ix,iy,true);
    tx::draw(c,ix+16,iy+TM_TOP-22,"Job / state / processes / threads / CPU / memory",Face::Semibold,12,pal.text);
    let first = tm_job_first(&groups, selected, ih);
    for (i,(k,t)) in groups.iter().skip(first).enumerate() {
        let y=iy+TM_TOP+i as i32*TM_ROW; if y+TM_ROW>iy+ih-TM_FOOT {break;}
        if Some(*k)==selected {c.fill_rounded(ix+8,y,iw-16,TM_ROW-2,[6;4],pal.accent,45);}
        let (state, progress)=match crate::process::pipeline_stop_snapshot_timed(k.0,k.1,true) {
            Ok((b,elapsed))=> {let n=b&0x7fff_ffff; let p=(b>>31)&0x7fff_ffff;
                if b>>62&1==0 {(String::from("Active"),None)} else {
                    let label=if n!=0&&n==p {"Parked (sample)"} else if elapsed>=5000 {"Hold delayed"} else {"Holding"};
                    (format!("{} {}/{}",label,p,n),if n==0 {None} else {Some((p.min(n),n,if p==n {0x2563EB} else if elapsed>=5000 {0xEA580C} else {0xD97706}))})
                }
            },Err(_)=>(String::from("Snapshot unavailable"),None)
        };
        tx::draw_fit(c,ix+16,y+2,&format!("J{} / {} / {} proc / {} threads / {} / {} MiB",k.1,state,t.3,t.2,hkos_kernel::taskmgr::pct_text(t.0),t.1>>20),Face::Regular,13,pal.text,iw-32);
        if let Some((parked,total,color))=progress {
            let width=(iw-32).max(0);
            if width>0 {
                c.fill_rounded(ix+16,y+TM_ROW-6,width,4,[2;4],pal.control_bg(),210);
                let filled=(width as u64*parked/total) as i32;
                if filled>0 {c.fill_rounded(ix+16,y+TM_ROW-6,filled,4,[2;4],color,255);}
            }
        }
    }
    let fy=iy+ih-TM_FOOT+8; let msg=TM.lock().msg.clone();
    tx::draw_fit(c,ix+16,fy+6,if msg.is_empty(){"Select a native job"}else{&msg},Face::Regular,12,pal.text,iw-32);
    let enabled=selected.map_or(false,|k|groups.contains_key(&k));
    for (x,width,label,color) in [(16,96,"Hold job",0xB45309),(120,96,"Resume job",0x047857),(224,136,"Terminate job",0xBE123C)] {
        c.fill_rounded(ix+x,fy+34,width,28,[8;4],if enabled{color}else{0x475569},220); tx::draw_center(c,ix+x+width/2,fy+39,width,label,Face::Semibold,12,0xFFFFFF);
    }
}

fn tm_job_first(groups: &alloc::collections::BTreeMap<(u64,u64),(u32,u64,usize,usize)>, selected: Option<(u64,u64)>, ih: i32) -> usize {
    let visible = ((ih - TM_TOP - TM_FOOT) / TM_ROW).max(1) as usize;
    groups.keys().position(|k| Some(*k) == selected).map_or(0, |i| (i / visible) * visible)
}
fn tm_request(k: (u64,u64)) -> Option<crate::process::DesktopJobToken> {
    match crate::process::desktop_job_token(session_uid(),k.0,k.1) {
        Ok(t) => Some(t), Err(e) => { TM.lock().msg = format!("Job unavailable: {}",e); None }
    }
}
fn tm_confirm(token: Option<crate::process::DesktopJobToken>) {
    if let Some(t) = token { let msg = match crate::process::desktop_confirm_job(session_uid(),t) { Ok(n) => format!("Termination requested for {} members",n), Err(e) => format!("Termination refused: {}",e) }; TM.lock().msg = msg; tm_sample(); }
}
fn draw_tm_confirm(c: &mut Canvas, ix:i32, iy:i32, iw:i32, ih:i32, group:u64) {
    let y = iy+ih-TM_FOOT;
    c.fill_rounded(ix+4,y,iw-8,TM_FOOT,[6;4],0x1E293B,255);
    tx::draw_fit(c,ix+16,y+10,&format!("Terminate job J{} and its members?",group),Face::Semibold,13,0xFFFFFF,iw-32);
    for (x,label,color) in [(16,"Terminate",0xBE123C),(120,"Cancel",0x475569)] {
        c.fill_rounded(ix+x,y+42,96,28,[6;4],color,255);
        tx::draw_center(c,ix+x+48,y+47,96,label,Face::Semibold,12,0xFFFFFF);
    }
}

impl Desktop {
    // Machine-wide preference; only confirmed modes reach persistent storage.
    fn save_display(&self) {
        let path = "/home/.hkos/display-mode";
        let tmp = "/home/.hkos/display-mode.tmp";
        let text = format!("{}x{}", self.w, self.h);
        if crate::fs::lookup("/home/.hkos").is_err() { let _ = crate::fs::mkdir_as("/home/.hkos", 0, 0); }
        let written = crate::fs::open_as(tmp, crate::fs::O_WRITE | crate::fs::O_CREATE | crate::fs::O_TRUNC, 0, 0)
            .and_then(|f| f.write(text.as_bytes())).ok() == Some(text.len());
        let saved = written && crate::fs::rename_file_as(tmp, path, 0, 0, false).is_ok() && crate::fs::persist::sync().is_ok();
        super::widgets::notify(if saved {"Resolution saved"} else {"Resolution not saved"}, if saved {"Confirmed mode will be restored at startup."} else {"Mode applies now; persistent storage is unavailable or failed."});
    }
    fn restore_display(&mut self) {
        let Ok(b) = crate::fs::read_all("/home/.hkos/display-mode") else {return;};
        if b.len() > 24 {return;}
        let Ok(text) = core::str::from_utf8(&b) else {return;};
        let Some((a,b)) = text.trim().split_once('x') else {return;};
        let (Ok(w),Ok(h)) = (a.parse::<usize>(),b.parse::<usize>()) else {return;};
        if (w,h)==(self.w as usize,self.h as usize) {return;}
        let modes = crate::drivers::display::modes();
        let Some(selected) = modes.iter().position(|m| *m==(w,h)) else {return;};
        self.display=Some(DisplayDialog{modes,selected,preview:None,error:""});
        self.display_apply();
        let restored = (self.w as usize,self.h as usize)==(w,h);
        // Previously confirmed mode: no second confirmation or disk write.
        self.display=None;
        if restored { self.fit_display_windows(); }
        if restored { crate::kprintln!("HKOS_DISPLAY_RESTORED {}x{}",self.w,self.h); } else { crate::kprintln!("HKOS_DISPLAY_RESTORE_FAILED requested={}x{}",w,h); }
    }
    fn open_display(&mut self) {
        let modes=crate::drivers::display::modes();
        let selected=modes.iter().position(|m|*m==(self.w as usize,self.h as usize)).unwrap_or(0);
        self.display=Some(DisplayDialog{modes,selected,preview:None,error:""}); self.start_open=false;self.drag=None;self.dirty=true;
    }
    fn display_rect(&self)->R { let h=if self.display.as_ref().is_some_and(|d|d.preview.is_some()){174}else{(174 + self.display.as_ref().map_or(0, |d| d.modes.len() as i32)*23).min(self.h-20).max(330.min(self.h-20))}; {let w=(self.w-16).clamp(1,420);((self.w-w)/2,(self.h-h)/2,w,h)} }
    fn display_dimensions(&mut self,w:usize,h:usize) {
        self.cancel_snip(); *TERM_SELECTION.lock() = None; self.marquee = None;
        self.w=w as i32;self.h=h as i32;self.mx=self.mx.clamp(0,self.w-1);self.my=self.my.clamp(0,self.h-1);
        if let Some((id, scale, rot)) = self.topology.primary_output().map(|o| (o.id, o.scale_permille, o.rotation)) {
            let _ = self.topology.change_output_mode(id, w as u32, h as u32, 60_000, scale, rot);
        }
        self.dirty=true;
    }
    fn display_apply(&mut self) {
        let Some(mut d)=self.display.take() else{return;};
        let Some(&(w,h))=d.modes.get(d.selected) else {self.display=Some(d);return;};
        let old=(self.w as usize,self.h as usize);
        if old==(w,h){self.dirty=true;return;}
        // Allocate before changing the hardware. Retain the old buffers for allocation-free rollback.
        let buffers=(Canvas::try_new(w,h),Canvas::try_new(w,h),Canvas::try_new(w,h));
        let (Some(mut canvas),Some(wp),Some(bk))=buffers else {d.error="Not enough graphics memory.";self.display=Some(d);self.dirty=true;return;};
        let mut wallpaper=wp.buf;let mut backdrop=bk.buf;
        for y in 0..h {for x in 0..w {let i=(y*old.1/h)*old.0+x*old.0/w;wallpaper[y*w+x]=self.wallpaper[i];backdrop[y*w+x]=self.backdrop[i];}}
        canvas.buf.copy_from_slice(&wallpaper);
        let ok = crate::drivers::display::set_mode(w,h);
        crate::kprintln!("HKOS_DISPLAY_SET_MODE {}x{} ok={}", w, h, ok);
        if !ok {d.error="Graphics driver rejected this mode.";self.display=Some(d);self.dirty=true;return;}
        let previous=DisplayPreview{old,deadline:crate::time::uptime_ms().saturating_add(10000),canvas:core::mem::replace(&mut self.canvas,canvas),wallpaper:core::mem::replace(&mut self.wallpaper,wallpaper),backdrop:core::mem::replace(&mut self.backdrop,backdrop)};
        self.display_dimensions(w,h);d.preview=Some(previous);d.error="";self.display=Some(d);
    }
    fn display_finish(&mut self,keep:bool) {
        let Some(mut d)=self.display.take() else{return;};
        if let Some(p)=d.preview.take() {
            if !keep || crate::time::uptime_ms()>=p.deadline {
                if crate::drivers::display::set_mode(p.old.0,p.old.1) || fb::size()==Some(p.old) {
                    crate::kprintln!("HKOS_DISPLAY_REVERTED {}x{}", p.old.0, p.old.1);
                    self.canvas=p.canvas;self.wallpaper=p.wallpaper;self.backdrop=p.backdrop;self.display_dimensions(p.old.0,p.old.1);
                } else {d.error="Rollback failed. Restart to restore boot mode.";d.modes.clear();self.display=Some(d);}
            } else {
                self.save_display();
                self.fit_display_windows();
            }
        } self.dirty=true;
    }
    fn fit_display_windows(&mut self) {
        for win in &mut self.windows {win.w=win.w.min(self.w);win.h=win.h.min(self.h-TASKBAR_H);win.x=win.x.clamp(0,(self.w-win.w).max(0));win.y=win.y.clamp(0,(self.h-TASKBAR_H-win.h).max(0));}
    }
    fn display_tick(&mut self) {if self.display.as_ref().and_then(|d|d.preview.as_ref()).is_some_and(|p|crate::time::uptime_ms()>=p.deadline){self.display_finish(false);}}
    fn display_key(&mut self,key:Key) {
        let Some(d)=self.display.as_mut() else{return;};
        if d.preview.is_some(){match key{Key::Enter=>self.display_finish(true),Key::Escape=>self.display_finish(false),_=>{}}return;}
        match key {Key::Escape=>self.display_finish(false),Key::Enter=>self.display_apply(),Key::Up=>{d.selected=d.selected.saturating_sub(1);},Key::Down=>{d.selected=(d.selected+1).min(d.modes.len().saturating_sub(1));},_=>{}} self.dirty=true;
    }
    fn display_click(&mut self,x:i32,y:i32) {
        let (a,b,w,h)=self.display_rect();let bw=(w-60)/2;let Some(d)=self.display.as_mut() else{return;};
        if inside((a+24,b+h-44,bw,36),x,y){if d.preview.is_some(){self.display_finish(true);}else{self.display_apply();}return;}
        if inside((a+36+bw,b+h-44,bw,36),x,y){self.display_finish(false);return;}
        let rows=((h-132)/23).max(1) as usize; let first=d.selected.saturating_add(1).saturating_sub(rows);
        if d.preview.is_none() && inside((a+24,b+56,w-48,d.modes.len().saturating_sub(first).min(rows) as i32*23),x,y){d.selected=first+((y-b-56)/23) as usize;self.dirty=true;}
    }
    fn draw_display(&mut self) {
        let (x,y,w,h)=self.display_rect();let bw=(w-60)/2;let Some(d)=self.display.as_ref() else{return;};let (_, pal) = active_theme();let c=&mut self.canvas;c.reset_clip();c.tint(0,0,self.w,self.h,0,100);c.fill_rounded(x,y,w,h,[12;4],pal.surface,255);c.stroke_rounded(x,y,w,h,12,if pal.is_high_contrast(){2}else{1},pal.accent,255);
        tx::draw_fit(c,x+24,y+12,if d.preview.is_some(){"Keep this resolution?"}else{"Set resolution"},Face::Semibold,19,pal.text,w-48);
        if let Some(p)=&d.preview {let left=p.deadline.saturating_sub(crate::time::uptime_ms());tx::draw_fit(c,x+24,y+55,&format!("{} x {} - revert in {}s",self.w,self.h,left.div_ceil(1000)),Face::Regular,14,pal.text,w-48);c.fill(x+24,y+88,w-48,5,pal.control_bg());c.fill(x+24,y+88,((w-48) as u64*left.min(10000)/10000) as i32,5,pal.accent);}
        else {let rows=((h-132)/23).max(1) as usize; let first=d.selected.saturating_add(1).saturating_sub(rows); for (i,(mw,mh)) in d.modes.iter().enumerate().skip(first).take(rows){let yy=y+56+(i-first) as i32*23;if i==d.selected{c.fill(x+24,yy,w-48,23,pal.accent);}c.text(x+34,yy+3,&format!("{} x {}{}",mw,mh,if (*mw,*mh)==(self.w as usize,self.h as usize){" (current)"}else{""}),if i==d.selected{pal.on_accent()}else{pal.text});}if d.modes.len() <= 3 { let yy=y+56+d.modes.len() as i32*23+8; c.text(x+24,yy,crate::drivers::display::backend_name(),pal.text); tx::draw_fit(c,x+24,yy+22,crate::drivers::display::probe_reason(),Face::Regular,14,pal.warning,w-48); }tx::draw_fit(c,x+24,y+h-69,if d.error.is_empty() && d.modes.len()>3 { "Use arrow keys or mouse wheel to browse modes" } else { d.error },Face::Regular,14,pal.warning,w-48);}
        for (bx,label) in [(x+24,if d.preview.is_some(){"OK - Keep"}else{"Apply"}),(x+36+bw,if d.preview.is_some(){"Revert"}else{"Cancel"})]{c.fill_rounded(bx,y+h-44,bw,36,[5;4],pal.control_bg(),255);c.stroke_rounded(bx,y+h-44,bw,36,5,1,pal.border(false),230);tx::draw_fit(c,bx+8,y+h-37,label,Face::Regular,14,pal.text,bw-16);}
    }
}

// Session-local terminal clipboard; never persisted or shared across login sessions.
static TERM_CLIPBOARD: SpinLock<Vec<u8>> = SpinLock::new(Vec::new());
static TERM_SELECTION: SpinLock<Option<TermSelection>> = SpinLock::new(None);
struct TermSelection { id:u32, gen:u64, x:i32,y:i32,cw:i32,lh:i32,cols:usize,rows:usize, lines:Vec<Vec<crate::console::Cell>>, anchor:(usize,usize),end:(usize,usize),dragging:bool }
impl TermSelection {
    fn capture(w:&Window)->Self {
        let font=TERM_FONT.load(Ordering::Relaxed) as i32; let cw=tx::mono_w(font); let lh=tx::line_h(Face::Mono,font);
        let rows=((w.h-TITLE_H-2-40-16)/lh).max(1) as usize; let cols=((w.w-4-20)/cw).max(1) as usize;
        let g=crate::console::GRID.lock(); let gen=crate::console::GENERATION.load(Ordering::Relaxed);
        let back=TERM_SCROLL.load(Ordering::Relaxed).min(g.lines.len().saturating_sub(rows)); let start=g.lines.len().saturating_sub(rows+2+back);
        let mut lines=Vec::new(); for l in g.lines.iter().skip(start).take(g.lines.len()-start-back) { if l.is_empty(){lines.push(Vec::new());} else {for ch in l.chunks(cols){lines.push(ch.to_vec());}} }
        let skip=lines.len().saturating_sub(rows); lines.drain(..skip);
        Self{id:w.id,gen,x:w.x+12,y:w.y+TITLE_H+48,cw,lh,cols,rows,lines,anchor:(0,0),end:(0,0),dragging:true}
    }
    fn point(&self,x:i32,y:i32)->(usize,usize){let r=((y-self.y).max(0)/self.lh) as usize; let r=r.min(self.lines.len().saturating_sub(1)); let c=((x-self.x).max(0)/self.cw) as usize; (r,c.min(self.lines.get(r).map_or(0,|l|l.len())))}
    fn range(&self,r:usize)->(usize,usize){let a=self.anchor.min(self.end);let b=self.anchor.max(self.end);let n=self.lines.get(r).map_or(0,|l|l.len());if r<a.0||r>b.0{return(0,0)};(if r==a.0{a.1.min(n)}else{0},if r==b.0{b.1.min(n)}else{n})}
    fn text(&self)->Vec<u8>{let a=self.anchor.min(self.end);let b=self.anchor.max(self.end);let mut out=Vec::new();for r in a.0..=b.0 {if let Some(l)=self.lines.get(r){if r>a.0{out.push(b'\n');}let (x,y)=self.range(r);for cell in &l[x..y] { let mut buf=[0u8;4]; out.extend_from_slice(cell.ch.encode_utf8(&mut buf).as_bytes()); }}}out}
}

/// Map a desktop `Key` to a Linux evdev keycode (`KEY_*`) for `wl_keyboard::key`.
fn wayland_evdev_key(key: Key) -> Option<u32> {
    Some(match key {
        Key::Escape => 1,
        Key::Char(b'1' | b'!') => 2,
        Key::Char(b'2' | b'@') => 3,
        Key::Char(b'3' | b'#') => 4,
        Key::Char(b'4' | b'$') => 5,
        Key::Char(b'5' | b'%') => 6,
        Key::Char(b'6' | b'^') => 7,
        Key::Char(b'7' | b'&') => 8,
        Key::Char(b'8' | b'*') => 9,
        Key::Char(b'9' | b'(') => 10,
        Key::Char(b'0' | b')') => 11,
        Key::Char(b'-' | b'_') => 12,
        Key::Char(b'=' | b'+') => 13,
        Key::Backspace => 14,
        Key::Tab => 15,
        Key::Char(b'q' | b'Q') => 16,
        Key::Char(b'w' | b'W') => 17,
        Key::Char(b'e' | b'E') => 18,
        Key::Char(b'r' | b'R') => 19,
        Key::Char(b't' | b'T') => 20,
        Key::Char(b'y' | b'Y') => 21,
        Key::Char(b'u' | b'U') => 22,
        Key::Char(b'i' | b'I') => 23,
        Key::Char(b'o' | b'O') => 24,
        Key::Char(b'p' | b'P') => 25,
        Key::Char(b'[' | b'{') => 26,
        Key::Char(b']' | b'}') => 27,
        Key::Enter => 28,
        Key::Char(b'a' | b'A') => 30,
        Key::Char(b's' | b'S') => 31,
        Key::Char(b'd' | b'D') => 32,
        Key::Char(b'f' | b'F') => 33,
        Key::Char(b'g' | b'G') => 34,
        Key::Char(b'h' | b'H') => 35,
        Key::Char(b'j' | b'J') => 36,
        Key::Char(b'k' | b'K') => 37,
        Key::Char(b'l' | b'L') => 38,
        Key::Char(b';' | b':') => 39,
        Key::Char(b'\'' | b'"') => 40,
        Key::Char(b'`' | b'~') => 41,
        Key::Char(b'\\' | b'|') => 43,
        Key::Char(b'z' | b'Z') => 44,
        Key::Char(b'x' | b'X') => 45,
        Key::Char(b'c' | b'C') => 46,
        Key::Char(b'v' | b'V') => 47,
        Key::Char(b'b' | b'B') => 48,
        Key::Char(b'n' | b'N') => 49,
        Key::Char(b'm' | b'M') => 50,
        Key::Char(b',' | b'<') => 51,
        Key::Char(b'.' | b'>') => 52,
        Key::Char(b'/' | b'?') => 53,
        Key::Char(b' ') => 57,
        Key::F(n @ 1..=10) => 58 + n as u32,
        Key::F(11) => 87,
        Key::F(12) => 88,
        Key::PrintScreen => 99,
        Key::Home => 102,
        Key::Up => 103,
        Key::PageUp => 104,
        Key::Left => 105,
        Key::Right => 106,
        Key::End => 107,
        Key::Down => 108,
        Key::PageDown => 109,
        Key::Delete => 111,
        Key::Super => 125,
        _ => return None,
    })
}
