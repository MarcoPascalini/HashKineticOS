// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Real boot-stage animation. No synthetic progress, forced delays or login claims.
use super::fb::{self, Canvas};
use super::text::{self as tx, Face};
use crate::sync::SpinLock;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
pub use hkos_kernel::boot_progress::State;

const LABELS: [&str; 7] = ["Hardware", "Processors", "Security", "Storage", "Network", "Input", "Shell"];
static STATES: [AtomicU8; 7] = [const { AtomicU8::new(0) }; 7];
static START: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];
static ACTIVE: AtomicBool = AtomicBool::new(false);
static DRAW: SpinLock<()> = SpinLock::new(());
static DETAILS: SpinLock<[Option<alloc::string::String>; 7]> = SpinLock::new([const { None }; 7]);
static END: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];
/// Readable boot events shown in the text panel under the progress bar (newest kept).
static LOG: SpinLock<hkos_kernel::boot_progress::BootLog<512>> = SpinLock::new(hkos_kernel::boot_progress::BootLog::new());
/// Add a real boot event to the on-screen panel; the serial log is written by the caller.
pub fn log(text: &str) { push(text); }
static DROPPED_BUSY: AtomicU64 = AtomicU64::new(0);
/// Never blocks: if the log is busy (e.g. an interrupt during a frame) the line is counted as dropped.
fn push(text: &str) {
    let mut b = [0u8; 96]; let mut n = 0;
    let (keep, red) = match hkos_kernel::boot_log::redact_cut(text) { Some(i) => (&text[..i], true), None => (text, false) };
    for &c in keep.as_bytes().iter().chain(if red { b"[redacted]".iter() } else { b"".iter() }) { if n == 96 { break; } b[n] = c; n += 1; }
    let line = core::str::from_utf8(&b[..n]).unwrap_or("?");
    match LOG.try_lock() { Some(mut l) => l.push(line), None => { DROPPED_BUSY.fetch_add(1, Ordering::Relaxed); } }
}
/// Every kernel message (kprintln) also lands here, from the very first one, so messages
/// emitted before the framebuffer exists are shown once the screen is up. Allocation-free.
pub fn capture(args: core::fmt::Arguments) {
    struct W { b: [u8; 160], n: usize }
    impl core::fmt::Write for W { fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for &c in s.as_bytes() {
            if c == b'\n' { flush(self); } else if self.n < self.b.len() { self.b[self.n] = if (0x20..0x7f).contains(&c) { c } else { b'?' }; self.n += 1; }
        } Ok(()) } }
    fn flush(w: &mut W) { if w.n > 0 { let s = core::str::from_utf8(&w.b[..w.n]).unwrap_or(""); if !hkos_kernel::boot_log::is_duplicate_marker(s) { push(s); } w.n = 0; } }
    let mut w = W { b: [0; 160], n: 0 }; let _ = core::fmt::write(&mut w, args); flush(&mut w);
}
/// Last `n` kept log lines for the panic screen: never waits for the log lock and does not allocate.
pub fn last_lines(n: usize, mut f: impl FnMut(&str)) { if let Some(l) = LOG.try_lock() { let s = l.len().saturating_sub(n); for i in s..l.len() { if let Some(t) = l.get(i) { f(&t[..t.len().min(96)]); } } } }
/// Stage table + all captured messages as plain text (for the Boot Log window and the saved file).
pub fn export() -> alloc::string::String {
    let now = crate::time::uptime_ms();
    let d = DETAILS.lock().clone();
    let stages: alloc::vec::Vec<(&str, &str, alloc::string::String, alloc::string::String)> = (0..7).map(|i| {
        let st = START[i].load(Ordering::SeqCst); let en = END[i].load(Ordering::SeqCst);
        let t = if st == 0 { "-".into() } else if en == 0 { alloc::format!("{} ms so far", now.saturating_sub(st)) } else { alloc::format!("{} ms", en.saturating_sub(st)) };
        (LABELS[i], look(State::decode(STATES[i].load(Ordering::SeqCst))).1, t, d[i].clone().unwrap_or_default())
    }).collect();
    let (lines, dropped) = { let l = LOG.lock(); ((0..l.len()).filter_map(|i| l.get(i).map(alloc::string::String::from)).collect::<alloc::vec::Vec<_>>(), l.dropped) };
    hkos_kernel::boot_log::export(&stages, &lines, dropped + DROPPED_BUSY.load(Ordering::Relaxed))
}
/// Reduced motion: icons do not bounce. Details: per-stage facts and timings.
pub static REDUCED_MOTION: AtomicBool = AtomicBool::new(false);
pub static SHOW_DETAILS: AtomicBool = AtomicBool::new(false);
static VIEW: SpinLock<hkos_kernel::boot_progress::View> = SpinLock::new(hkos_kernel::boot_progress::View::new());
/// Last failed stage + its detail, kept on screen until the boot screen ends.
static LAST_FAIL: SpinLock<Option<alloc::string::String>> = SpinLock::new(None);
fn total() -> u64 { LOG.lock().total() }
/// Save the boot report now (works once storage is mounted); returns where it went.
pub fn save_report() -> Result<&'static str, &'static str> {
    const P: &str = "/home/user/Documents/boot-log.txt";
    if crate::fs::lookup("/home/user/Documents").is_err() { return Err("storage not ready yet"); }
    let r = crate::fs::open(P, crate::fs::O_WRITE | crate::fs::O_CREATE | crate::fs::O_TRUNC).and_then(|h| h.write(export().as_bytes()));
    match r { Ok(_) => Ok(P), Err(_) => Err("could not write the file") }
}

/// Record a real fact about a stage (shown in the details view and the serial log).
pub fn detail(step: usize, text: &str) {
    if step >= 7 { return; }
    crate::kprintln!("HKOS_BOOT_DETAIL step={} {}", LABELS[step], text);
    log(&alloc::format!("{}: {}", LABELS[step], text));
    DETAILS.lock()[step] = Some(alloc::string::String::from(hkos_kernel::boot_progress::utf8_prefix(text, 60)));
}
/// Boot-screen keys while it is visible: M reduced motion, D details, P/Space pause, Up/PgUp/Down/PgDn scroll,
/// End resumes live output, V larger view, S saves the report.
pub fn on_key(ev: hkos_kernel::keymap::KeyEvent) -> bool {
    if !ACTIVE.load(Ordering::SeqCst) || !ev.pressed { return false; }
    match ev.key {
        hkos_kernel::keymap::Key::Char(b'm' | b'M') => { let v = !REDUCED_MOTION.fetch_xor(true, Ordering::SeqCst); crate::kprintln!("HKOS_BOOT_REDUCED_MOTION {}", v); true }
        hkos_kernel::keymap::Key::Char(b'd' | b'D') => { let v = !SHOW_DETAILS.fetch_xor(true, Ordering::SeqCst); crate::kprintln!("HKOS_BOOT_DETAILS {}", v); true }
        hkos_kernel::keymap::Key::Char(b'p' | b'P' | b' ') => { let t = total(); let p = { let mut v = VIEW.lock(); v.toggle_pause(t); v.paused }; crate::kprintln!("HKOS_BOOT_VIEW paused={}", p); true }
        hkos_kernel::keymap::Key::Up | hkos_kernel::keymap::Key::PageUp => { let t = total(); let n = if ev.key == hkos_kernel::keymap::Key::Up { 1 } else { 10 }; let b = { let mut v = VIEW.lock(); v.scroll(t, n); v.back }; crate::kprintln!("HKOS_BOOT_VIEW back={}", b); true }
        hkos_kernel::keymap::Key::Down | hkos_kernel::keymap::Key::PageDown => { let t = total(); let n = if ev.key == hkos_kernel::keymap::Key::Down { 1 } else { 10 }; VIEW.lock().scroll(t, -n); true }
        hkos_kernel::keymap::Key::End | hkos_kernel::keymap::Key::Char(b'l' | b'L') => { VIEW.lock().resume(); crate::kprintln!("HKOS_BOOT_VIEW live"); true }
        hkos_kernel::keymap::Key::Char(b'v' | b'V') => { let l = { let mut v = VIEW.lock(); v.large = !v.large; v.large }; crate::kprintln!("HKOS_BOOT_VIEW large={}", l); true }
        hkos_kernel::keymap::Key::Char(b's' | b'S') => { match save_report() { Ok(p) => crate::kprintln!("HKOS_BOOT_REPORT_SAVED {}", p), Err(e) => crate::kprintln!("HKOS_BOOT_REPORT_NOT_SAVED {}", e) } true }
        _ => false,
    }
}

pub fn begin(step: usize) {
    let Some(s) = STATES.get(step) else { return; };
    if s.compare_exchange(State::Pending as u8, State::Loading as u8, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
        START[step].store(crate::time::uptime_ms(), Ordering::SeqCst);
        log(&alloc::format!("[ .. ] {}: starting", LABELS[step]));
    }
}
pub fn finish(step: usize, state: State) {
    let Some(s) = STATES.get(step) else { return; };
    if State::Loading.transition(state) != state || state == State::Loading { return; }
    if s.compare_exchange(State::Loading as u8, state as u8, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
        END[step].store(crate::time::uptime_ms(), Ordering::SeqCst);
        if state == State::Failed { let d = DETAILS.lock()[step].clone().unwrap_or_default(); *LAST_FAIL.lock() = Some(alloc::format!("{} failed{}{}", LABELS[step], if d.is_empty() { "" } else { ": " }, d)); }
        let tag = match state { State::Ready => "[ OK ]", State::Warning => "[WARN]", State::Unavailable => "[ -- ]", _ => "[FAIL]" };
        log(&alloc::format!("{} {}: {} ({} ms)", tag, LABELS[step], look(state).1,
            crate::time::uptime_ms().saturating_sub(START[step].load(Ordering::SeqCst))));
        crate::kprintln!("HKOS_BOOT_STAGE step={} state={:?} elapsed_ms={}", LABELS[step], state,
            crate::time::uptime_ms().saturating_sub(START[step].load(Ordering::SeqCst)));
    }
}
/// First HKOS frame after firmware hand-off: the branded screen with every stage still Waiting.
pub fn early_frame() {
    let Some((w, h)) = fb::size() else { return; };
    let mut c = Canvas::new(w, h); render(&mut c, crate::time::uptime_ms()); fb::present(&c);
}
pub fn start() {
    if fb::size().is_none() { return; }
    ACTIVE.store(true, Ordering::SeqCst);
    if cfg!(feature = "boot-screen-test") { REDUCED_MOTION.store(true, Ordering::SeqCst); }
    crate::sched::spawn_kernel("boot-display", animate, 0, crate::sched::PRIO_NORMAL);
}
/// Wait for any in-flight frame before giving the framebuffer to the shell.
pub fn stop() {
    // Screenshot builds only: keep the finished boot screen up so acceptance captures are not racy.
    if cfg!(feature = "boot-screen-test") { crate::kprintln!("HKOS_BOOT_SCREEN_HOLD"); crate::sched::sleep_ms(6000); }
    ACTIVE.store(false, Ordering::SeqCst);
    let _g = DRAW.lock();
}

fn icon(c: &mut Canvas, step: usize, x: i32, y: i32, color: u32) {
    if step == 0 { c.rect(x+4,y+4,40,40,color); c.rect(x+12,y+12,24,24,color); c.fill(x+20,y+20,8,8,color); return; }
    match step - 1 {
        0 => { c.rect(x+8,y+8,32,32,color); c.rect(x+17,y+17,14,14,color);
            for p in [12,20,28,36] { c.fill(x+p,y+2,2,6,color); c.fill(x+p,y+40,2,6,color); c.fill(x+2,y+p,6,2,color); c.fill(x+40,y+p,6,2,color); } }
        1 => { for row in 0..34 { let width = if row < 20 { 34 } else { 34-(row-20)*2 }; c.fill(x+24-width/2,y+5+row,width,1,color); }
            c.fill(x+21,y+15,6,14,0x141719); c.fill(x+17,y+19,14,6,0x141719); }
        2 => { c.rect(x+5,y+8,38,32,color); c.fill(x+10,y+13,28,2,color); c.rect(x+11,y+20,20,12,color); c.fill(x+35,y+33,3,3,color); }
        3 => { c.rect(x+18,y+2,12,12,color); c.fill(x+23,y+14,2,12,color); c.fill(x+8,y+24,32,2,color);
            for p in [2,18,34] { c.fill(x+p+5,y+24,2,6,color); c.rect(x+p,y+30,12,12,color); } }
        4 => { c.rect(x+2,y+10,44,28,color); for row in 0..3 { for col in 0..7 { c.fill(x+7+col*5,y+15+row*5,3,2,color); } } c.fill(x+15,y+32,18,2,color); }
        _ => { c.rect(x+3,y+5,42,29,color); c.fill(x+23,y+34,2,7,color); c.fill(x+12,y+41,24,2,color); }
    }
}

static BRAND: &[u8] = include_bytes!("../../assets/brand.bin");
fn blend(dst: u32, rgb: u32, a: u32) -> u32 {
    let ch = |s: u32| { let d = (dst >> s) & 255; let c = (rgb >> s) & 255; ((c * a + d * (255 - a)) / 255) << s };
    ch(16) | ch(8) | ch(0)
}
/// Original HKOS logo with the handwritten "by Marco Pascalini" byline underneath, scaled to the layout.
fn draw_brand(c: &mut Canvas, l: &hkos_kernel::boot_progress::Layout) {
    use hkos_kernel::boot_progress::sample;
    let Some(b) = hkos_kernel::boot_progress::parse_brand(BRAND) else { return; };
    let (w, h) = (c.w as i32, c.h as i32);
    let lx = (w - l.logo) / 2;
    for y in 0..l.logo { for x in 0..l.logo {
        let (px, py) = (lx + x, l.logo_y + y); if px < 0 || py < 0 || px >= w || py >= h { continue; }
        let (dx, dy, n) = (x as usize, y as usize, l.logo as usize);
        let a = sample(b.logo, b.logo_w, b.logo_h, 4, 3, dx, dy, n, n) as u32; if a == 0 { continue; }
        let rgb = (sample(b.logo, b.logo_w, b.logo_h, 4, 2, dx, dy, n, n) as u32) << 16 | (sample(b.logo, b.logo_w, b.logo_h, 4, 1, dx, dy, n, n) as u32) << 8 | sample(b.logo, b.logo_w, b.logo_h, 4, 0, dx, dy, n, n) as u32;
        let i = py as usize * c.w + px as usize; c.buf[i] = blend(c.buf[i], rgb, a);
    } }
    let bh = l.byline_h as usize; let bw = (b.by_w * bh / b.by_h).min(c.w.saturating_sub(16)); let bh = (b.by_h * bw / b.by_w).max(1);
    let bx = (w - bw as i32) / 2;
    for y in 0..bh { for x in 0..bw {
        let (px, py) = (bx + x as i32, l.byline_y + y as i32); if px < 0 || py < 0 || px >= w || py >= h { continue; }
        let a = sample(b.byline, b.by_w, b.by_h, 1, 0, x, y, bw, bh) as u32; if a == 0 { continue; }
        let i = py as usize * c.w + px as usize; c.buf[i] = blend(c.buf[i], 0xF0F3F4, a);
    } }
}
fn look(state: State) -> (u32, &'static str) {
    match state {
        State::Pending => (0x4D565A,"Waiting"), State::Loading => (super::kit::CYAN,"Loading"),
        State::Ready => (super::kit::GREEN,"Ready"), State::Warning => (super::kit::AMBER,"Limited"),
        State::Unavailable => (0x89969A,"Unavailable"), State::Failed => (super::kit::RED,"Failed"),
    }
}
fn render(c: &mut Canvas, now: u64) {
    const BG: u32 = 0x141719;
    c.buf.fill(BG);
    let l = hkos_kernel::boot_progress::layout(c.w as i32, c.h as i32, 7);
    draw_brand(c, &l);
    let title = "HashKineticOS";
    if l.show_title { tx::draw_center(c, c.w as i32 / 2, l.title_y, c.w as i32 - 32, title, Face::Semibold, 14 * l.scale.max(1) + 6, 0xF0F3F4); }
    let reduced = REDUCED_MOTION.load(Ordering::SeqCst);
    let view = *VIEW.lock();
    let mut states = [State::Pending; 7];
    for i in 0..7 {
        let state = State::decode(STATES[i].load(Ordering::SeqCst)); states[i] = state;
        let (color, status) = look(state);
        let cx = l.left + (i as i32 % l.cols) * l.cell_w + l.cell_w / 2;
        let y = l.top + (i as i32 / l.cols) * l.cell_h;
        let bounce = if state == State::Loading && !reduced { [0,2,5,8,10,8,5,2][(now/80%8) as usize] } else { 0 };
        if state == State::Loading && reduced { c.rect(cx-28, y-4, 56, 56, color); } // static "busy" frame instead of motion
        if view.large { continue; }
        if l.top + l.rows * l.cell_h > l.bar_y {
            let y = l.top + (i as i32 / 2) * 12;
            let half = c.w as i32 / 2;
            let x = 8 + (i as i32 % 2) * half;
            if y + 12 <= l.bar_y { tx::draw_fit(c, x, y, &alloc::format!("{}: {}", LABELS[i], status), Face::Regular, 9, color, half - 16); }
            continue;
        } // larger log view covers the icon row
        icon(c, i, cx-24, y-bounce, color);
        if l.compact && l.cell_h >= 76 { tx::draw_center(c, cx, y+48, l.cell_w, LABELS[i], Face::Semibold, 11, 0xD9DFE1); tx::draw_center(c, cx, y+61, l.cell_w, status, Face::Regular, 10, color); }
        else if l.compact { tx::draw_center(c, cx, y+50, l.cell_w, LABELS[i], Face::Regular, 11, color); }
        else { tx::draw_center(c, cx, y+54, 110, LABELS[i], Face::Semibold, 13, 0xD9DFE1); tx::draw_center(c, cx, y+72, 110, status, Face::Regular, 12, color); }
    }
    // Real progress: finished stages / total stages, no estimates.
    let (done, total) = hkos_kernel::boot_progress::progress(&states);
    if !view.large { c.rect(l.bar_x, l.bar_y, l.bar_w, 10, 0x4D565A);
    c.fill(l.bar_x + 1, l.bar_y + 1, (l.bar_w - 2) * done as i32 / total as i32, 8, 0x5ED8E6); }
    let mut msg = alloc::format!("{}% stages complete ({}/{})   D details   M {}   P {}   Up/Down scroll   V {}   S save", done * 100 / total, done, total, if reduced { "motion" } else { "reduced motion" }, if view.paused { "live" } else { "pause" }, if view.large { "concise" } else { "larger" });
    if let Some(i) = states.iter().position(|s| *s == State::Loading) { msg = alloc::format!("{}% stages complete ({}/{}) - {} loading   D details", done * 100 / total, done, total, LABELS[i]); }
    if tx::measure(&msg, Face::Regular, 13) > c.w as i32 - 32 { msg = alloc::format!("{}% stages complete ({}/{})  D M P V S", done * 100 / total, done, total); }
    if !view.large { tx::draw_center(c, c.w as i32 / 2, l.hint_y, c.w as i32 - 32, &msg, Face::Regular, 13, 0xB4BEC2); }
    // MS-DOS-style text panel: black box, light-grey 8x16 text, status tags in colour.
    // A failure stays on screen (above the panel) even while new messages scroll.
    let fail = LAST_FAIL.lock().clone();
    let mut l = l;
    if view.large {
        l = hkos_kernel::boot_progress::large(l, c.w as i32);
        // Keep the progress bar and hint visible above the expanded log.
        let bar_y = l.panel_y;
        c.rect(l.bar_x, bar_y, l.bar_w, 10, 0x4D565A);
        c.fill(l.bar_x + 1, bar_y + 1, (l.bar_w - 2) * done as i32 / total as i32, 8, 0x5ED8E6);
        tx::draw_center(c, c.w as i32 / 2, bar_y + 12, c.w as i32 - 16, &msg, Face::Regular, 13, 0xB4BEC2);
        l.panel_y += 32; l.panel_h = (l.panel_h - 32).max(0);
        l.panel_rows = ((l.panel_h - 12) / 16).max(0);
    }
    if l.panel_rows > 0 {
        c.fill(l.panel_x, l.panel_y, l.panel_w, l.panel_h, 0x000000);
        c.rect(l.panel_x, l.panel_y, l.panel_w, l.panel_h, 0x5ED8E6);
        let (x, mut y, cols, rows) = (l.panel_x + 6, l.panel_y + 6, l.panel_cols as usize, l.panel_rows as usize);
        if SHOW_DETAILS.load(Ordering::SeqCst) {
            let d = DETAILS.lock();
            for i in 0..7.min(rows) {
                let st = START[i].load(Ordering::SeqCst); let en = END[i].load(Ordering::SeqCst);
                let t = if st == 0 { alloc::string::String::from("-") } else if en == 0 { alloc::format!("{} ms so far", now.saturating_sub(st)) } else { alloc::format!("{} ms", en.saturating_sub(st)) };
                let line = alloc::format!("{:<10} {:<11} {:>8}  {}", LABELS[i], look(states[i]).1, t, d[i].as_deref().unwrap_or(""));
                tx::draw_fit(c, x, y, &line, Face::Mono, 12, 0xE6E6E6, l.panel_w - 12); y += 16;
            }
        } else {
            // Copy the visible rows out first so producers are never held up by drawing.
            let mut shown: alloc::vec::Vec<alloc::string::String> = alloc::vec::Vec::new();
            let rows = rows.saturating_sub(view.paused as usize + fail.is_some() as usize);
            if let Some(f) = &fail { tx::draw_fit(c, x, y, &alloc::format!("[FAIL] {}", f), Face::Mono, 12, 0xFF8A8A, l.panel_w - 12); y += 16; }
            { let log = LOG.lock(); hkos_kernel::boot_progress::view_rows(&log, view.end_index(&log), cols, rows, view.back, |r| shown.push(r.into())); }
            if view.paused { shown.push(alloc::format!("-- paused{} -- P or End: live output", if view.back > 0 { alloc::format!(", {} rows back", view.back) } else { alloc::string::String::new() })); }
            for r in &shown { let r = r.as_str(); {
                let color = if r.starts_with("[ OK ]") { 0x73E0A6 } else if r.starts_with("[WARN]") { 0xE9BB64 } else if r.starts_with("[FAIL]") { 0xFF8A8A } else { 0xE6E6E6 };
                tx::draw_fit(c, x, y, r, Face::Mono, 12, color, l.panel_w - 12); y += 16;
            } }
        }
    }
}
extern "C" fn animate(_: u64) {
    let Some((w,h)) = fb::size() else { return; };
    let mut canvas = Canvas::new(w,h);
    crate::kprintln!("HKOS_BOOT_DISPLAY_READY {}x{}",w,h);
    // Text equivalent of the branded screen for screen readers / serial consoles.
    crate::kprintln!("HKOS_BOOT_BRAND HashKineticOS logo, by Marco Pascalini");
    loop {
        {
            let _g = DRAW.lock();
            if !ACTIVE.load(Ordering::SeqCst) { return; }
            render(&mut canvas, crate::time::uptime_ms()); fb::present(&canvas);
        }
        crate::sched::sleep_ms(66);
    }
}