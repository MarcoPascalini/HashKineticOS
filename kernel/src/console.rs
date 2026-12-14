// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Text console: a scrollback grid rendered by the framebuffer (full-screen
//! early on, or inside the desktop terminal window) plus line-disciplined input.
use crate::sched::WaitQueue;
use crate::sync::SpinLock;
use alloc::{collections::VecDeque, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub const COLS: usize = 100;
pub const ROWS: usize = 300; // scrollback lines

#[derive(Clone, Copy)]
pub struct Cell { pub ch: char, pub fg: Option<u32>, pub bg: Option<u32>, pub reverse: bool, pub bold: bool, pub underline: bool }
impl Cell { const fn blank() -> Self { Self { ch: ' ', fg: None, bg: None, reverse: false, bold: false, underline: false } } }
const PALETTE: [u32;16] = [0x000000,0xAA0000,0x00AA00,0xAA5500,0x0000AA,0xAA00AA,0x00AAAA,0xAAAAAA,0x555555,0xFF5555,0x55FF55,0xFFFF55,0x5555FF,0xFF55FF,0x55FFFF,0xFFFFFF];
fn color256(n: usize) -> u32 { if n < 16 { PALETTE[n] } else if n < 232 { let k=n-16; let v=|x:usize| if x==0 {0} else {55+40*x}; ((v(k/36)<<16)|(v(k/6%6)<<8)|v(k%6)) as u32 } else { let v=8+10*(n.min(255)-232); (v*0x010101) as u32 } }
pub struct Grid { pub lines: VecDeque<Vec<Cell>>, pub dirty: bool, style: Cell, args: [usize;16], argc: usize, utf: [u8;4], utf_len: usize, utf_need: usize, dec: bool, pub cursor_visible: bool, mouse_mode: usize, mouse_sgr: bool, app_cursor: bool, cursor: usize, escape: u8, param: usize, extra: bool, second: usize, split: bool, row: usize, top: usize, bottom: usize, saved_pos: (usize, usize), screen: bool, saved: Option<VecDeque<Vec<Cell>>> }
pub static GRID: SpinLock<Grid> = SpinLock::new(Grid { lines: VecDeque::new(), dirty: true, style: Cell::blank(), args: [0;16], argc: 0, utf: [0;4], utf_len: 0, utf_need: 0, dec: false, cursor_visible: true, mouse_mode: 0, mouse_sgr: false, app_cursor: false, cursor: 0, escape: 0, param: 0, extra: false, second: 0, split: false, row: 0, top: 0, bottom: ROWS-1, saved_pos: (0,0), screen: false, saved: None });
pub static ENABLED: AtomicBool = AtomicBool::new(false);
pub static GENERATION: AtomicU64 = AtomicU64::new(0);

struct Input { line: Vec<u8>, ready: VecDeque<u8>, raw: bool }
static INPUT: SpinLock<Input> = SpinLock::new(Input { line: Vec::new(), ready: VecDeque::new(), raw: false });
static READERS: WaitQueue = WaitQueue::new();

pub fn enable() { ENABLED.store(true, Ordering::SeqCst); }

/// While the login screen is up, typed input (keyboard or serial) never reaches the user session.
static LOCKED: AtomicBool = AtomicBool::new(false);
static SESSION: AtomicBool = AtomicBool::new(false);
pub fn set_locked(on: bool) { LOCKED.store(on, Ordering::SeqCst); if on { let mut i = INPUT.lock(); i.line.clear(); i.ready.clear(); } }
pub fn locked() -> bool { LOCKED.load(Ordering::SeqCst) }
/// Start /bin/init (the user shell) once; with a login screen this runs only after sign-in.
pub fn start_session(uid: u32, admin: bool) {
    if SESSION.swap(true, Ordering::SeqCst) { return; }
    crate::process::SESSION_ADMIN.store(admin, Ordering::SeqCst);
    crate::process::SESSION_UID.store(uid.max(1000), Ordering::SeqCst);
    match crate::process::spawn("/bin/init", b"", 0) {
        Ok(pid) => crate::kprintln!("HKOS_USER_INIT_STARTED pid={}", pid),
        Err(e) => crate::kprintln!("HKOS_USER_INIT_ERROR {} (is the initramfs built with user programs?)", e),
    }
}

static SIZE: AtomicU64 = AtomicU64::new((30 << 32) | 100);
pub fn dimensions() -> (usize, usize) { let n = SIZE.load(Ordering::Relaxed); ((n >> 32) as usize, (n & 0xffffffff) as usize) }
static RESIZE_PENDING: SpinLock<Option<u64>> = SpinLock::new(None);
pub fn set_dimensions(rows: usize, cols: usize) {
    let size = ((rows.clamp(1, ROWS) as u64) << 32) | cols.clamp(1, COLS) as u64;
    if SIZE.swap(size, Ordering::AcqRel) != size {
        let group = FG_PGRP.load(Ordering::Acquire);
        if group != 0 { *RESIZE_PENDING.lock() = Some(group); }
        GENERATION.fetch_add(1, Ordering::Relaxed);
    }
}
pub fn take_resize_group() -> Option<u64> { RESIZE_PENDING.lock().take() }
fn screen_mode(g: &mut Grid) {
    if !g.screen { g.saved = Some(core::mem::take(&mut g.lines)); g.screen = true; g.top = 0; g.bottom = ROWS-1; g.row = 0; g.cursor = 0; }
    let (rows, _) = dimensions();
    g.lines.resize_with(rows, Vec::new); g.row = g.row.min(rows-1);
}
fn leave_screen(g: &mut Grid) {
    if g.screen { g.lines = g.saved.take().unwrap_or_default(); g.screen = false; g.mouse_mode=0; g.mouse_sgr=false; g.app_cursor=false; g.style=Cell::blank(); g.dec=false; g.cursor_visible=true; g.cursor = g.lines.back().map_or(0, |l| l.len()); }
}
fn glyph(g: &mut Grid, ch: char, cols: usize) {
    if g.cursor >= cols { put(g, b'\n'); }
    let idx = if g.screen { g.row } else { g.lines.len()-1 };
    let l = &mut g.lines[idx]; let cell = Cell { ch, ..g.style };
    if g.cursor < l.len() { l[g.cursor] = cell; } else { l.resize(g.cursor, Cell::blank()); l.push(cell); }
    g.cursor += 1;
}
fn erase_cell(g: &Grid) -> Cell { Cell { ch: ' ', ..g.style } }
impl Grid { pub fn cursor_position(&self) -> (bool, usize, usize) { (self.screen, self.row, self.cursor) } }
fn sgr(g: &mut Grid) {
    let mut i=0; while i<=g.argc { let n=g.args[i]; match n {
        0 => g.style=Cell::blank(), 1=>g.style.bold=true, 22=>g.style.bold=false, 4=>g.style.underline=true, 24=>g.style.underline=false, 7=>g.style.reverse=true, 27=>g.style.reverse=false,
        30..=37=>g.style.fg=Some(PALETTE[n-30]), 90..=97=>g.style.fg=Some(PALETTE[n-90+8]),
        40..=47=>g.style.bg=Some(PALETTE[n-40]), 100..=107=>g.style.bg=Some(PALETTE[n-100+8]),
        39=>g.style.fg=None, 49=>g.style.bg=None,
        38|48 if i+2<=g.argc && g.args[i+1]==5 => { let c=color256(g.args[i+2].min(255)); if n==38 {g.style.fg=Some(c)} else {g.style.bg=Some(c)}; i+=2; },
        38|48 if i+4<=g.argc && g.args[i+1]==2 => { let c=((g.args[i+2].min(255)<<16)|(g.args[i+3].min(255)<<8)|g.args[i+4].min(255)) as u32; if n==38 {g.style.fg=Some(c)} else {g.style.bg=Some(c)}; i+=4; },
        _=>{} } i+=1; }
}
fn put(g: &mut Grid, b: u8) {
    if g.lines.is_empty() { g.lines.push_back(Vec::new()); }
    let (rows, cols) = dimensions();
    let cols = if g.screen { cols } else { COLS };
    if g.screen { g.lines.resize_with(rows, Vec::new); g.row = g.row.min(rows-1); }
    if g.utf_need != 0 { if b & 0xc0 == 0x80 { g.utf[g.utf_len]=b; g.utf_len+=1; if g.utf_len==g.utf_need { let ch=core::str::from_utf8(&g.utf[..g.utf_len]).ok().and_then(|s|s.chars().next()).unwrap_or('�'); g.utf_need=0; glyph(g,ch,cols); } return; } g.utf_need=0; glyph(g,'�',cols); }
    if b == 0x1b { g.args=[0;16]; g.argc=0; g.escape = 1; g.param = 0; g.second = 0; g.split = false; g.extra = false; return; }
    if g.escape == 1 { if b == b'7' { g.saved_pos = (g.row,g.cursor); } else if b == b'8' { g.row = g.saved_pos.0.min(rows-1); g.cursor = g.saved_pos.1.min(cols-1); } g.escape = match b { b'[' => 2, b'(' | b')' => 3, _ => 0 }; return; }
    if g.escape == 3 { g.dec = b == b'0'; g.escape = 0; return; }
    if g.escape == 2 {
        if b.is_ascii_digit() { g.args[g.argc]=(g.args[g.argc]*10+(b-b'0') as usize).min(10000); let n = if g.split { &mut g.second } else { &mut g.param }; *n = n.saturating_mul(10).saturating_add((b-b'0') as usize).min(10000); return; }
        if b == b';' { g.argc=(g.argc+1).min(15); g.split = true; return; }
        if (0x20..=0x3f).contains(&b) { g.extra = true; return; }
        g.escape = 0;
        let n = g.param;
        let blank = erase_cell(g);
        if g.extra { if matches!(b,b'h'|b'l') { for k in 0..=g.argc { match g.args[k] { 1000|1002|1003 => { if b==b'h' { g.mouse_mode=g.args[k]; } else if g.mouse_mode==g.args[k] { g.mouse_mode=0; } }, 1006 => g.mouse_sgr=b==b'h', 1 => g.app_cursor=b==b'h', _=>{} } } } if n==25 { if b==b'h' {g.cursor_visible=true;} else if b==b'l' {g.cursor_visible=false;} } if matches!(n, 47 | 1047 | 1049) { if b == b'h' { screen_mode(g); } else if b == b'l' { leave_screen(g); } } return; }
        match b {
            b'm' => sgr(g),
            b'r' => { screen_mode(g); let top = n.max(1).min(rows)-1; let bottom = if g.second == 0 { rows-1 } else { g.second.min(rows)-1 }; if top < bottom { g.top = top; g.bottom = bottom; g.row = 0; g.cursor = 0; } },
            b's' => g.saved_pos = (g.row,g.cursor),
            b'u' => { g.row = g.saved_pos.0.min(rows-1); g.cursor = g.saved_pos.1.min(cols-1); },
            b'L' | b'M' | b'S' | b'T' if g.screen => {
                let top = g.top.min(rows-1); let bottom = g.bottom.min(rows-1).max(top);
                let start = if matches!(b,b'L'|b'M') { g.row } else { top };
                if start >= top && start <= bottom { for _ in 0..n.max(1).min(bottom-start+1) {
                    if matches!(b,b'L'|b'T') { g.lines.remove(bottom); g.lines.insert(start,alloc::vec![blank;cols]); }
                    else { g.lines.remove(start); g.lines.insert(bottom,alloc::vec![blank;cols]); }
                } }
            },
            b'@' | b'P' | b'X' => { let idx = if g.screen { g.row } else { g.lines.len()-1 }; let l = &mut g.lines[idx]; let pos = g.cursor.min(cols); let count = n.max(1).min(cols-pos); if b == b'P' { if pos < l.len() { let end = (pos+count).min(l.len()); l.drain(pos..end); } } else { if l.len() < pos { l.resize(pos,Cell::blank()); } if b == b'@' { for _ in 0..count { l.insert(pos,blank); } l.truncate(cols); } else { if l.len() < pos+count { l.resize(pos+count,Cell::blank()); } l[pos..pos+count].fill(blank); } } },
            b'H' | b'f'  => { screen_mode(g); g.row = n.max(1).min(rows)-1; g.cursor = g.second.max(1).min(cols)-1; },
            b'A' if g.screen => g.row = g.row.saturating_sub(n.max(1)),
            b'B' if g.screen => g.row = g.row.saturating_add(n.max(1)).min(rows-1),
            b'd' if g.screen => g.row = n.max(1).min(rows)-1,
            b'K' => { let idx = if g.screen { g.row } else { g.lines.len()-1 }; let l = &mut g.lines[idx]; if g.screen { l.resize(cols,blank); let pos=g.cursor.min(cols); match n { 0=>l[pos..].fill(blank), 1=>l[..pos.saturating_add(1).min(cols)].fill(blank), 2=>l.fill(blank), _=>{} } } else { match n { 0=>l.truncate(g.cursor), 1=>{let end=l.len().min(g.cursor.saturating_add(1)); l[..end].fill(blank);}, 2=>l.clear(), _=>{} } } },
            b'G' => g.cursor = n.max(1).min(cols)-1,
            b'C' => g.cursor = g.cursor.saturating_add(n.max(1)).min(cols-1),
            b'D' => g.cursor = g.cursor.saturating_sub(n.max(1)),
            b'J' if n == 2 => { g.lines.clear(); if g.screen { g.lines.resize_with(rows, || alloc::vec![blank;cols]); } else { g.lines.push_back(Vec::new()); g.cursor=0; g.row=0; } },
            b'J' if g.screen && n == 0 => { g.lines[g.row].resize(cols,blank); g.lines[g.row][g.cursor.min(cols)..].fill(blank); for l in g.lines.iter_mut().skip(g.row+1) { l.resize(cols,blank); l.fill(blank); } },
            b'J' if g.screen && n == 1 => { for l in g.lines.iter_mut().take(g.row) { l.resize(cols,blank); l.fill(blank); } g.lines[g.row].resize(cols,blank); g.lines[g.row][..g.cursor.saturating_add(1).min(cols)].fill(blank); },
            _ => {}
        }
        return;
    }
    match b {
        b'\n' => { if g.screen { if g.row == g.bottom.min(rows-1) && g.row >= g.top { let top = g.top.min(g.row); g.lines.remove(top); let blank=erase_cell(g); g.lines.insert(g.row, alloc::vec![blank;cols]); } else if g.row+1 < rows { g.row += 1; } } else { g.lines.push_back(Vec::new()); } g.cursor = 0; }
        b'\r' => g.cursor = 0,
        0x0c => { g.lines.clear(); g.lines.resize_with(if g.screen { rows } else { 1 }, Vec::new); g.cursor = 0; g.row = 0; }
        0x08 => { g.cursor = g.cursor.saturating_sub(1); }
        b'\t' => { let count = 8 - g.cursor % 8; for _ in 0..count { put(g, b' '); } }
        0..=31 | 127 => {},
        _ => {
            if b>=128 { let need=match b {0xc2..=0xdf=>2,0xe0..=0xef=>3,0xf0..=0xf4=>4,_=>0}; if need!=0 {g.utf[0]=b;g.utf_len=1;g.utf_need=need;} else {glyph(g,'�',cols);} } else { let ch=if g.dec {match b {b'q'=>'─',b'x'=>'│',b'l'=>'┌',b'k'=>'┐',b'm'=>'└',b'j'=>'┘',b't'=>'├',b'u'=>'┤',b'v'=>'┴',b'w'=>'┬',b'n'=>'┼',_=>b as char}} else {b as char}; glyph(g,ch,cols); }
        }
    }
    while g.lines.len() > ROWS { g.lines.pop_front(); }
}

pub fn write_bytes(data: &[u8]) {
    if !ENABLED.load(Ordering::Relaxed) { return; }
    let Some(mut g) = GRID.try_lock() else { return; };
    for &b in data { put(&mut g, b); }
    g.dirty = true;
    GENERATION.fetch_add(1, Ordering::Relaxed);
}
/// Write program output to both the console grid and the serial port.
pub fn user_write(data: &[u8]) {
    write_bytes(data);
    // Keep individual short writes together with kernel serial lines. Bound each critical
    // section so a large program output does not hold an IRQ-masking lock for its whole length.
    for chunk in data.chunks(256) {
        let _g = crate::serial::SERIAL.lock();
        for &b in chunk { if b == b'\n' { crate::serial::raw_byte(b'\r'); } crate::serial::raw_byte(b); }
    }
}

/// Feed a typed character (keyboard or serial) into the line discipline.
pub static INTERRUPT_GENERATION: AtomicU64 = AtomicU64::new(0);

// Single physical console: serialize native foreground leases and interrupt delivery.
static NATIVE_SUSPEND: AtomicU64 = AtomicU64::new(0);
static NATIVE_GROUP: AtomicU64 = AtomicU64::new(0);
static NATIVE_FOREGROUND: SpinLock<u64> = SpinLock::new(0);
pub fn native_foreground_active() -> bool { *NATIVE_FOREGROUND.lock() != 0 }
pub fn claim_native_foreground(pid: u64) -> Result<u64, i64> {
    let mut owner = NATIVE_FOREGROUND.lock();
    if *owner != 0 || FG_PGRP.load(Ordering::Acquire) != 0 { return Err(-16); }
    *owner = pid;
    NATIVE_GROUP.store(0, Ordering::Release);
    NATIVE_SUSPEND.store(0, Ordering::Release);
    Ok(INTERRUPT_GENERATION.load(Ordering::Acquire))
}
pub fn release_native_foreground(pid: u64) {
    let mut owner = NATIVE_FOREGROUND.lock();
    if *owner == pid { NATIVE_GROUP.store(0, Ordering::Release); *owner = 0; }
}
/// Bind the lease before the first pipeline thread can run.
pub fn bind_new_native_group(owner_pid: u64, group: u64) {
    let owner = NATIVE_FOREGROUND.lock();
    if *owner == owner_pid && NATIVE_GROUP.load(Ordering::Acquire) == 0 {
        NATIVE_GROUP.store(group, Ordering::Release);
    }
}
pub fn bind_native_group(owner_pid: u64, group: u64) -> Result<u64, i64> {
    if !crate::process::owns_pipeline_group(owner_pid, group) { return Err(-3); }
    let owner = NATIVE_FOREGROUND.lock();
    if *owner != owner_pid { return Err(-1); }
    NATIVE_GROUP.store(group, Ordering::Release);
    Ok(0)
}
fn native_read_allowed(p: &crate::process::Process, owner: u64) -> bool {
    let group = p.pipeline_group.load(Ordering::Acquire);
    if group == 0 { return owner == 0 || owner == p.pid; }
    owner != 0 && p.pipeline_owner.load(Ordering::Acquire) == owner &&
        NATIVE_GROUP.load(Ordering::Acquire) == group
}
/// Native callers may change console mode only while authorized. The lease
/// owner may restore shell mode before releasing its foreground lease.
pub fn set_raw_native(p: &crate::process::Process, raw: bool) -> Result<u64, i64> {
    let owner = NATIVE_FOREGROUND.lock();
    if *owner != p.pid && !native_read_allowed(p, *owner) { return Err(-13); }
    set_raw(raw);
    Ok(0)
}
/// Check ownership and dequeue under the same lease lock; recheck after sleeping.
pub fn read_native(p: &crate::process::Process, max: usize) -> Result<Vec<u8>, i64> {
    if max == 0 { return Ok(Vec::new()); }
    loop {
        // Park outside console locks before checking ownership or consuming input.
        crate::sched::native_user_checkpoint();
        {
            let owner = NATIVE_FOREGROUND.lock();
            if !native_read_allowed(p, *owner) { return Err(-13); }
            let mut input = INPUT.lock();
            if !input.ready.is_empty() {
                let n = max.min(input.ready.len());
                return Ok(input.ready.drain(..n).collect());
            }
        }
        if crate::sched::current_killed() { return Ok(Vec::new()); }
        crate::sched::sleep_ms(10);
    }
}
pub fn native_interrupt_generation(pid: u64) -> Result<u64, i64> {
    let owner = NATIVE_FOREGROUND.lock();
    if *owner != pid { return Err(-1); }
    Ok(INTERRUPT_GENERATION.load(Ordering::Acquire))
}
pub fn take_native_suspend(pid: u64) -> Result<u64, i64> {
    let owner = NATIVE_FOREGROUND.lock();
    if *owner != pid { return Err(-1); }
    Ok(NATIVE_SUSPEND.swap(0, Ordering::AcqRel))
}
pub fn suspend_native_foreground() -> bool {
    let owner = NATIVE_FOREGROUND.lock();
    if *owner == 0 { return false; }
    NATIVE_SUSPEND.store(1, Ordering::Release);
    true
}
// Returns true only if an active native foreground job received the interrupt.
pub fn stop_native_foreground() -> bool {
    let owner = NATIVE_FOREGROUND.lock();
    if *owner == 0 { return false; }
    INTERRUPT_GENERATION.fetch_add(1, Ordering::AcqRel);
    true
}
// Serialize Linux foreground changes with native leases. Pending signals carry their target.
static LINUX_PENDING: SpinLock<Option<(u64,u32)>> = SpinLock::new(None);
pub fn claim_linux_foreground(group: u64) -> Result<(), i64> {
    let owner = NATIVE_FOREGROUND.lock();
    if *owner != 0 { return Err(-16); }
    FG_PGRP.store(group, Ordering::Release);
    Ok(())
}
pub fn clear_linux_foreground(group: u64) {
    let _owner = NATIVE_FOREGROUND.lock();
    if FG_PGRP.compare_exchange(group, 0, Ordering::AcqRel, Ordering::Acquire).is_ok() { set_raw(false); let mut g = GRID.lock(); leave_screen(&mut g); g.dirty = true; GENERATION.fetch_add(1, Ordering::Relaxed); }
}
pub fn take_linux_job_signal() -> Option<(u64,u32)> { LINUX_PENDING.lock().take() }
pub fn foreground_active() -> bool {
    let owner = NATIVE_FOREGROUND.lock();
    *owner != 0 || FG_PGRP.load(Ordering::Acquire) != 0
}
pub fn stop_foreground() -> bool {
    let owner = NATIVE_FOREGROUND.lock();
    if *owner != 0 { INTERRUPT_GENERATION.fetch_add(1, Ordering::AcqRel); return true; }
    let group = FG_PGRP.load(Ordering::Acquire);
    if group == 0 { return false; }
    *LINUX_PENDING.lock() = Some((group,2));
    true
}
fn route_job_key(b: u8) -> bool {
    let owner = NATIVE_FOREGROUND.lock();
    if *owner != 0 {
        if b == 26 { NATIVE_SUSPEND.store(1, Ordering::Release); return true; }
        if b == 3 { INTERRUPT_GENERATION.fetch_add(1, Ordering::AcqRel); return true; }
        return false;
    }
    let group = FG_PGRP.load(Ordering::Acquire);
    if group == 0 { return false; }
    *LINUX_PENDING.lock() = Some((group, match b { 3 => 2, 26 => 20, _ => 3 }));
    true
}
/// Deliver an escape sequence atomically to raw readers; never insert it into cooked text.
pub fn input_sequence(bytes: &[u8]) {
    if locked() { return; }
    let mut i = INPUT.lock();
    if !i.raw { return; }
    i.ready.extend(bytes.iter().copied());
    drop(i);
    READERS.wake_all();
}

pub fn input(b: u8) {
    if locked() { return; }
    if matches!(b, 3 | 26 | 28) && route_job_key(b) { INPUT.lock().line.clear(); return; }
    if b == 3 { INTERRUPT_GENERATION.fetch_add(1, Ordering::AcqRel); }
    let mut wake = false;
    {
        let mut i = INPUT.lock();
        if i.raw { i.ready.push_back(b); wake = true; }
        else {
            match b {
                b'\r' | b'\n' => { let line = core::mem::take(&mut i.line); i.ready.extend(line); i.ready.push_back(b'\n'); user_write(b"\n"); wake = true; }
                0x08 | 0x7f => { if i.line.pop().is_some() { user_write(b"\x08"); crate::serial::raw_byte(b' '); crate::serial::raw_byte(0x08); } }
                0x03 => { i.line.clear(); user_write(b"^C\n"); i.ready.push_back(0x03); wake = true; }
                b if b >= 0x20 && b < 0x7f => { i.line.push(b); user_write(&[b]); }
                _ => {}
            }
        }
    }
    if wake { READERS.wake_all(); }
}

/// Foreground process group of the console when a Linux shell controls it (0 = none), and the
/// job-control signal typed for it (^C = SIGINT, ^Z = SIGTSTP, ^\\ = SIGQUIT), sent from task context.
pub static FG_PGRP: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// Session ID of the Linux session that owns the console as its controlling TTY (0 = unowned).
pub static CONTROLLING_SID: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
pub static JOB_SIGNAL: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
pub fn input_count() -> usize { INPUT.lock().ready.len() }
pub fn has_input() -> bool { input_count() != 0 }
pub fn flush_input() { let mut i=INPUT.lock(); i.ready.clear(); i.line.clear(); }
/// Noncanonical Linux reads: all four VMIN/VTIME combinations.
pub fn read_timed(max: usize, min: u8, time: u8) -> Vec<u8> {
    if max == 0 { return Vec::new(); }
    let target = max.min(min as usize);
    let interval = crate::time::ms_to_ticks(time as u64 * 100).max(1);
    let mut deadline = if min == 0 && time != 0 { Some(crate::time::ticks().saturating_add(interval)) } else { None };
    let mut seen = 0;
    loop {
        {
            let mut i = INPUT.lock();
            let n = i.ready.len();
            let now = crate::time::ticks();
            if min != 0 && time != 0 && n > seen { deadline = Some(now.saturating_add(interval)); }
            seen = n;
            if (min == 0 && (n != 0 || time == 0)) || (min != 0 && n >= target) || deadline.is_some_and(|d| now >= d) { return i.ready.drain(..max.min(n)).collect(); }
            if crate::sched::current_killed() || crate::sched::pending_signals() != 0 { return Vec::new(); }
            READERS.prepare(deadline.map(|d| d.saturating_sub(now).max(1)));
        }
        crate::sched::schedule();
        READERS.remove(crate::sched::current_tid());
    }
}
/// Blocking read of available input (at most `max` bytes, at least one).
pub fn read(max: usize) -> Vec<u8> {
    if max == 0 { return Vec::new(); }
    loop {
        {
            let mut i = INPUT.lock();
            if !i.ready.is_empty() {
                let n = max.min(i.ready.len());
                return i.ready.drain(..n).collect();
            }
            READERS.prepare(None);
        }
        crate::sched::schedule();
        if crate::sched::current_killed() { READERS.remove(crate::sched::current_tid()); return Vec::new(); }
    }
}
/// Switching to raw hands over any half-typed cooked line so keystrokes typed meanwhile are not lost.
pub fn set_raw(raw: bool) { let mut i = INPUT.lock(); if raw && !i.raw { let l = core::mem::take(&mut i.line); i.ready.extend(l); } i.raw = raw; drop(i); if !raw { let mut g=GRID.lock(); g.mouse_mode=0; g.mouse_sgr=false; g.app_cursor=false; } }

/// Report mouse events only when a raw application explicitly requests them.
pub fn raw_input_active() -> bool { INPUT.lock().raw }
pub fn mouse_reporting() -> bool { let enabled=GRID.lock().mouse_mode != 0; enabled && INPUT.lock().raw && !locked() }
pub fn mouse_event(col: usize, row: usize, old: u8, new: u8, moved: bool, wheel: i32, modifiers: usize) {
    if !mouse_reporting() { return; }
    let (mode,sgr)={let g=GRID.lock(); (g.mouse_mode,g.mouse_sgr)};
    let send=|code:usize, release:bool| {
        let code = code | (modifiers & 28);
        if sgr { let seq=alloc::format!("\x1b[<{};{};{}{}",code,col,row,if release {'m'} else {'M'}); input_sequence(seq.as_bytes()); }
        else if col<=223 && row<=223 { input_sequence(&[27,b'[',b'M',32+if release {3 | (modifiers & 28) as u8} else {code as u8},32+col as u8,32+row as u8]); }
    };
    for _ in 0..wheel.unsigned_abs().min(32) { send(if wheel > 0 {64} else {65},false); }
    for (mask,code) in [(1,0),(4,1),(2,2)] { if (old^new)&mask != 0 { send(code,new&mask==0); } }
    if moved && (old&7)==(new&7) && (mode==1003 || (mode==1002 && new&7!=0)) { let code=if new&1!=0 {0} else if new&4!=0 {1} else if new&2!=0 {2} else {3}; send(32+code,false); }
}

/// Encode xterm cursor keys, including DECCKM and modifier parameters.
pub fn cursor_key(final_byte: u8, shift: bool, alt: bool, ctrl: bool) {
    let modifier = 1 + shift as u8 + 2 * alt as u8 + 4 * ctrl as u8;
    if modifier != 1 { let seq = alloc::format!("\x1b[1;{}{}", modifier, final_byte as char); input_sequence(seq.as_bytes()); }
    else { let application = GRID.lock().app_cursor; input_sequence(&[27, if application { b'O' } else { b'[' }, final_byte]); }
}
