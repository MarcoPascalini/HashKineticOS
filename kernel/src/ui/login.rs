// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kinetic Glass login screen (docs/ui-reference/image.png): glass card on the blurred aurora,
//! avatar ring, password with reveal, arrow button, restart / power / motion controls.
//! The password is checked with Argon2id (pure/login.rs); the record lives in HKFS2.
use super::fb::Canvas;
use super::text::{self as tx, Face};
use alloc::{string::String, vec::Vec};
use hkos_kernel::keymap::{Key, KeyEvent};
use hkos_kernel::login as rec;

pub const RECORD: &str = "/home/.hkos/login";
use super::kit::{CYAN, VIOLET, NAVY, TEXT, MUTED, RED};

pub enum AddStep { Admin, Name, Pw, Confirm }
pub enum Mode { Create { first: Option<String> }, Unlock(Vec<rec::Account>, usize), Add { list: Vec<rec::Account>, sel: usize, step: AddStep, name: String, first: String }, Live }
pub struct Login { pub mode: Mode, input: String, reveal: bool, pub msg: String, failures: u32, wait_until: u64, pub shown_at: u64, pub busy: bool }
pub enum Outcome { Stay, SignedIn, Power(hkos_kernel::power::Op), ToggleMotion }

/// Writes the account list (root-owned, 0600) and, for a new account, its home folder; syncs to disk.
/// On any failure the previous file contents are restored so sign-in keeps working.
fn save(list: &[rec::Account], new: Option<&rec::Account>) -> bool {
    use crate::fs::{O_WRITE, O_CREATE, O_TRUNC};
    if crate::fs::lookup("/home/.hkos").is_err() { let _ = crate::fs::mkdir_as("/home/.hkos", 0, 0); }
    let old = crate::fs::read_all(RECORD).ok();
    let write = |b: &[u8]| crate::fs::open_as(RECORD, O_WRITE | O_CREATE | O_TRUNC, 0, 0).and_then(|h| h.write(b)).and_then(|_| crate::fs::chmod_as(RECORD, 0o600, 0, 0));
    let mut ok = write(rec::format_accounts(list).as_bytes()).is_ok();
    if ok { if let Some(a) = new {
        let h = rec::home(a);
        ok = crate::fs::lookup(&h).is_err() && crate::fs::mkdir_owned_system(&h, a.uid, a.uid).is_ok() && crate::fs::chmod_as(&h, 0o700, a.uid, a.uid).is_ok();
    } }
    ok = ok && crate::fs::persist::sync().is_ok();
    if !ok { match old { Some(b) => { let _ = write(&b); } None => { let _ = crate::fs::remove(RECORD); } } let _ = crate::fs::persist::sync(); }
    ok
}

impl Login {
    /// The account that signed in (uid, gid); live sessions use the default user.
    /// Live (no saved accounts) sessions are the single local user and count as administrator.
    pub fn session_admin(&self) -> bool { match &self.mode { Mode::Unlock(l, s) => l[*s].admin, Mode::Live => true, _ => false } }
    pub fn session_uid(&self) -> u32 { match &self.mode { Mode::Unlock(l, s) => l[*s].uid, _ => rec::FIRST_UID } }
    pub fn new() -> Login {
        let mode = if !crate::fs::persist::mounted() { Mode::Live } else {
            match crate::fs::read_all(RECORD).ok().and_then(|b| rec::parse_accounts(&String::from_utf8_lossy(&b))) { Some(l) => Mode::Unlock(l, 0), None => Mode::Create { first: None } }
        };
        let mut msg: String = match &mode { Mode::Live => "Live session: nothing is saved to a disk, so there is no password.".into(), Mode::Create { .. } => "Choose a password for this computer (at least 6 characters).".into(), _ => String::new() };
        if let Ok(b) = crate::fs::read_all(hkos_kernel::hkdb::DRIVER_STATE) {
            if b.len() <= (256 << 10) {
                let q = String::from_utf8_lossy(&b).lines().filter(|l| l.starts_with("quarantine ")).count();
                if q > 0 {
                    if !msg.is_empty() { msg.push(' '); }
                    msg.push_str(&alloc::format!("Driver recovery: {} quarantined version(s) rolled back.", q));
                }
            }
        }
        Login { mode, input: String::new(), reveal: false, msg, failures: 0, wait_until: 0, shown_at: crate::time::uptime_ms(), busy: false }
    }
    pub fn needs_busy_frame(&self, ev: &KeyEvent) -> bool { ev.pressed && ev.key == Key::Enter && matches!(self.mode, Mode::Unlock(..) | Mode::Create { first: Some(_) } | Mode::Add { step: AddStep::Admin | AddStep::Confirm, .. }) }
    pub fn key(&mut self, ev: KeyEvent) -> Outcome {
        if !ev.pressed { return Outcome::Stay; }
        match ev.key {
            Key::Char(c) if !matches!(self.mode, Mode::Live) && (0x20..0x7f).contains(&c) && self.input.len() < rec::MAX_LEN => self.input.push(c as char),
            Key::Backspace => { self.input.pop(); }
            Key::Escape => { self.input.clear(); if let Mode::Add { list, sel, .. } = &mut self.mode { let (l, s) = (core::mem::take(list), *sel); self.mode = Mode::Unlock(l, s); self.msg.clear(); } }
            Key::Tab => { if !matches!(self.mode, Mode::Live) { self.reveal = !self.reveal; } },
            Key::Enter => return self.submit(),
            Key::Left | Key::Right => if let Mode::Unlock(l, sel) = &mut self.mode { if l.len() > 1 { *sel = if ev.key == Key::Right { (*sel + 1) % l.len() } else { (*sel + l.len() - 1) % l.len() }; self.input.clear(); self.failures = 0; self.msg.clear(); } },
            Key::F(2) => if let Mode::Unlock(l, sel) = &self.mode {
                if l[*sel].admin { let (list, sel) = (l.clone(), *sel); self.mode = Mode::Add { list, sel, step: AddStep::Admin, name: String::new(), first: String::new() }; self.input.clear(); self.msg = "Add account: type the administrator password. Esc cancels.".into(); }
                else { self.msg = "Only an administrator can add accounts.".into(); }
            },
            _ => {}
        }
        Outcome::Stay
    }
    fn submit(&mut self) -> Outcome {
        self.busy = false;
        let pw = core::mem::take(&mut self.input);
        match &mut self.mode {
            Mode::Live => { crate::kprintln!("HKOS_LOGIN_OK mode=live"); Outcome::SignedIn }
            Mode::Create { first } => match first.take() {
                None => { if let Err(e) = rec::check_new(&pw, &pw) { self.msg = e.into(); } else { *first = Some(pw); self.msg = "Type the same password again to confirm.".into(); crate::kprintln!("HKOS_LOGIN_CONFIRM_REQUIRED"); } Outcome::Stay }
                Some(f) => {
                    if let Err(e) = rec::check_new(&f, &pw) { self.msg = alloc::format!("{} Start again.", e); return Outcome::Stay; }
                    let mut salt = [0u8; 16];
                    if crate::random::key_material(&mut salt).is_err() { self.msg = "No trusted random source; password not created.".into(); return Outcome::Stay; }
                    let Some(r) = rec::create(&f, salt) else { self.msg = "Could not secure the password (out of memory).".into(); return Outcome::Stay; };
                    let list = alloc::vec![rec::Account { name: "user".into(), uid: rec::FIRST_UID, admin: true, rec: r }];
                    if !save(&list, None) { self.msg = "Could not save the password to disk; nothing was changed.".into(); return Outcome::Stay; }
                    crate::kprintln!("HKOS_LOGIN_CREATED saved=true synced=true");
                    self.mode = Mode::Unlock(list, 0); self.msg.clear(); crate::kprintln!("HKOS_LOGIN_OK mode=new-password uid=1000"); Outcome::SignedIn
                }
            },
            Mode::Add { list, sel, step, name, first } => {
                match step {
                    AddStep::Admin => { if rec::verify(&list[*sel].rec, &pw) { *step = AddStep::Name; self.msg = "Name for the new account (lower-case letters, digits, - or _).".into(); } else { self.msg = "Wrong administrator password. Esc cancels.".into(); } }
                    AddStep::Name => match rec::check_name(&pw, list) { Ok(()) => { *name = pw; *step = AddStep::Pw; self.msg = alloc::format!("Password for {} (at least 6 characters).", name); } Err(e) => self.msg = e.into() },
                    AddStep::Pw => match rec::check_new(&pw, &pw) { Ok(()) => { *first = pw; *step = AddStep::Confirm; self.msg = "Type the same password again to confirm.".into(); } Err(e) => self.msg = e.into() },
                    AddStep::Confirm => {
                        if let Err(e) = rec::check_new(first, &pw) { *step = AddStep::Pw; self.msg = alloc::format!("{} Type the password again.", e); return Outcome::Stay; }
                        let mut salt = [0u8; 16];
                        if crate::random::key_material(&mut salt).is_err() { self.msg = "No trusted random source; account not created.".into(); return Outcome::Stay; }
                        let Some(r) = rec::create(first, salt) else { self.msg = "Could not secure the password (out of memory).".into(); return Outcome::Stay; };
                        let acct = rec::Account { name: core::mem::take(name), uid: rec::next_uid(list), admin: false, rec: r };
                        let mut next = list.clone(); next.push(acct.clone());
                        if !save(&next, Some(&acct)) { self.msg = "Could not save the new account to disk; nothing was changed.".into(); return Outcome::Stay; }
                        crate::kprintln!("HKOS_ACCOUNT_ADDED name={} uid={}", acct.name, acct.uid);
                        let i = next.len() - 1; self.mode = Mode::Unlock(next, i); self.msg = alloc::format!("Account {} added. Type its password to sign in.", acct.name);
                    }
                }
                Outcome::Stay
            }
            Mode::Unlock(l, sel) => {
                let r = &l[*sel].rec;
                let now = crate::time::uptime_ms();
                if now < self.wait_until { self.msg = alloc::format!("Too many attempts. Try again in {} s.", (self.wait_until - now).div_ceil(1000)); return Outcome::Stay; }
                if rec::verify(r, &pw) { self.failures = 0; self.msg.clear(); crate::kprintln!("HKOS_LOGIN_OK mode=password uid={}", l[*sel].uid); return Outcome::SignedIn; }
                self.failures += 1; let wait = rec::wait_secs(self.failures); self.wait_until = now + wait * 1000;
                crate::kprintln!("HKOS_LOGIN_FAILED attempts={} wait_s={}", self.failures, wait);
                self.msg = if wait > 0 { alloc::format!("Wrong password. Wait {} s before trying again.", wait) } else { "Wrong password.".into() };
                Outcome::Stay
            }
        }
    }
    /// Lock again (Win+L / sign out): clears what was typed.
    pub fn relock(&mut self) { self.input.clear(); self.reveal = false; self.msg.clear(); self.shown_at = crate::time::uptime_ms(); }

    fn layout(w: i32, h: i32) -> (i32, i32, i32, i32) { let cw = 440.min(w - 20); let ch = 380.min(h - 80); ((w - cw) / 2, (h - ch) / 2 + 20, cw, ch) }
    fn controls(w: i32, h: i32) -> [(i32, i32); 3] { [(w - 150, h - 44), (w - 100, h - 44), (w - 50, h - 44)] }
    pub fn click(&mut self, x: i32, y: i32, w: i32, h: i32) -> Outcome {
        let (cx, cy, cw, _) = Self::layout(w, h);
        let (fx, fy) = (cx + 40, cy + 200);
        if (x - (fx + cw - 80 + 18)).abs() <= 18 && (y - (fy + 18)).abs() <= 18 { return self.submit(); }
        if matches!(self.mode, Mode::Live) && x >= fx && x < fx + cw - 80 && y >= fy && y < fy + 36 { return self.submit(); }
        if !matches!(self.mode, Mode::Live) && x >= fx + cw - 80 - 34 && x < fx + cw - 80 && y >= fy && y < fy + 36 { self.reveal = !self.reveal; return Outcome::Stay; }
        for (i, (bx, by)) in Self::controls(w, h).into_iter().enumerate() {
            if (x - bx).abs() <= 18 && (y - by).abs() <= 18 {
                return match i { 0 => Outcome::Power(hkos_kernel::power::Op::Restart), 1 => Outcome::Power(hkos_kernel::power::Op::Shutdown), _ => Outcome::ToggleMotion };
            }
        }
        Outcome::Stay
    }
    /// True while something on screen moves (entry animation, avatar glow).
    pub fn animating(&self, reduced: bool) -> bool { !reduced && crate::time::uptime_ms() - self.shown_at < 4000 }

    pub fn draw(&self, c: &mut Canvas, backdrop: &[u32], clock: &str, date: &str, reduced: bool) {
        let (w, h) = (c.w as i32, c.h as i32);
        c.reset_clip(); c.buf.copy_from_slice(backdrop);
        let now = crate::time::uptime_ms();
        let e = if reduced { 256 } else { hkos_kernel::glass::ease_out(now - self.shown_at, 450) as i32 };
        // Clock above the card.
        tx::draw_center(c, w / 2, 28, w - 40, clock, Face::Light, 64, TEXT);
        tx::draw_center(c, w / 2, 28 + tx::line_h(Face::Light, 64), w - 40, date, Face::Regular, 16, MUTED);
        let (x, y0, cwid, ch) = Self::layout(w, h);
        let y = y0 + (256 - e) * 40 / 256;
        // Frosted card: blur what is behind it, then tint and glow.
        let ap = super::desktop::appearance();
        super::kit::card(c, x, y, cwid, ch, 20, ap.alpha().min(200), (ap.blur as usize).max(4), true);
        // HK hexagon mark + wordmark.
        c.aa_disc(x + 34, y + 30, 13, NAVY); c.aa_ring(x + 34, y + 30, 13, 2, CYAN); tx::draw_center(c, x + 34, y + 30 - tx::line_h(Face::Semibold, 11) / 2, 22, "HK", Face::Semibold, 11, 0xFFFFFF);
        let t1 = tx::draw(c, x + 56, y + 20, "HashKinetic", Face::Semibold, 15, TEXT); tx::draw(c, t1, y + 20, "OS", Face::Semibold, 15, CYAN);
        // Avatar with a breathing glow ring.
        let (ax, ay) = (x + cwid / 2, y + 110);
        let pulse = if reduced { 0 } else { ((now / 40) % 50) as i32 }; let glow = if pulse < 25 { pulse } else { 50 - pulse };
        c.aa_disc(ax, ay, 46 + glow / 6, super::fb::lerp(NAVY, CYAN, 40 + glow as u32 * 3));
        c.aa_disc(ax, ay, 42, 0x1A1446); c.aa_ring(ax, ay, 42, 3, CYAN); c.aa_ring(ax, ay, 37, 1, VIOLET);
        tx::draw_center(c, ax, ay - tx::line_h(Face::Light, 36) / 2, 70, "U", Face::Light, 36, TEXT);
        let name: String = match &self.mode { Mode::Live => "Live user".into(), Mode::Unlock(l, s) if l.len() > 1 => alloc::format!("<  {}  >", l[*s].name), Mode::Unlock(l, s) => l[*s].name.clone(), Mode::Add { .. } => "New account".into(), _ => "user".into() };
        let name = name.as_str();
        tx::draw_center(c, ax, y + 158, cwid - 40, name, Face::Semibold, 22, TEXT);
        // Password field + reveal + arrow button.
        let (fx, fy, fw) = (x + 40, y + 200, cwid - 80);
        c.fill_rounded(fx, fy, fw, 36, [12; 4], 0xFFFFFF, 22); c.stroke_rounded(fx, fy, fw, 36, 12, 1, if self.busy { VIOLET } else { CYAN }, if self.busy { 255 } else { 150 });
        let shown: String = match self.mode {
            Mode::Live => "Start live session".into(),
            _ if self.busy => "Checking...".into(),
            _ if self.input.is_empty() => match self.mode { Mode::Create { first: Some(_) } => "Confirm password".into(), Mode::Create { .. } => "New password".into(), Mode::Add { step: AddStep::Admin, .. } => "Administrator password".into(), Mode::Add { step: AddStep::Name, .. } => "Account name".into(), Mode::Add { step: AddStep::Pw, .. } => "New password".into(), Mode::Add { .. } => "Confirm password".into(), _ => "Password".into() },
            Mode::Add { step: AddStep::Name, .. } => self.input.clone(),
            _ if self.reveal => self.input.clone(),
            _ => "*".repeat(self.input.len()),
        };
        let col = if matches!(self.mode, Mode::Live) { TEXT } else if self.input.is_empty() || self.busy { MUTED } else { TEXT };
        // Show the end of what was typed so the caret stays inside the field.
        let maxw = fw - 56; let mut tail: String = shown.clone();
        while tx::measure(&tail, Face::Regular, 14) > maxw { tail.remove(0); }
        let ty = fy + (36 - tx::line_h(Face::Regular, 14)) / 2;
        let end = if matches!(self.mode, Mode::Live) {
            tx::draw_center(c, fx + fw / 2, ty, fw - 16, &tail, Face::Regular, 14, col); fx
        } else { tx::draw(c, fx + 14, ty, &tail, Face::Regular, 14, col) };
        if !matches!(self.mode, Mode::Live) && !self.busy && (now / 500) % 2 == 0 && !self.input.is_empty() { c.fill(end + 1, fy + 9, 2, 18, CYAN); }
        if !matches!(self.mode, Mode::Live) { let ex = fx + fw - 30; c.ring(ex, fy + 18, 7, 1, if self.reveal { CYAN } else { MUTED }); c.disc(ex, fy + 18, 2, if self.reveal { CYAN } else { MUTED }); }
        let (bx, by) = (fx + fw + 18, fy + 18);
        c.aa_disc(bx, by, 18, 0x0E6F8A); c.aa_ring(bx, by, 18, 2, CYAN);
        c.aa_line(bx - 7, by, bx + 6, by, 0xFFFFFF, 2); c.aa_line(bx + 1, by - 6, bx + 7, by, 0xFFFFFF, 2); c.aa_line(bx + 1, by + 6, bx + 7, by, 0xFFFFFF, 2);
        // Message + hints.
        let m = if self.msg.is_empty() { match &self.mode { Mode::Unlock(l, _) if l.len() > 1 => "Enter: sign in   Left/Right: account   F2: add account", Mode::Unlock(..) => "Enter: sign in   Tab: show/hide   F2: add account", Mode::Live => "Click Start live session or press Enter.", _ => "Enter: sign in   Tab: show/hide password" } } else { &self.msg };
        let mcol = if self.msg.starts_with("Wrong") || self.msg.starts_with("Too many") || self.msg.starts_with("Could not") || self.msg.starts_with("No trusted") || self.msg.starts_with("Only") || self.msg.contains("Start again") { RED } else { MUTED };
        let lines = tx::wrap(m, Face::Regular, 13, cwid - 48);
        for (i, l) in lines.iter().take(3).enumerate() { tx::draw_center(c, x + cwid / 2, fy + 48 + i as i32 * tx::line_h(Face::Regular, 13), cwid - 48, l, Face::Regular, 13, mcol); }
        tx::draw_center(c, x + cwid / 2, y + ch - 30, cwid - 32, if matches!(self.mode, Mode::Live) { "Temporary session. No persistent volume mounted." } else { "Local sign-in. Disk contents are not encrypted yet." }, Face::Regular, 12, 0x6C7FA2);
        // Restart / power / motion controls (bottom right).
        for (i, (bx, by)) in Self::controls(w, h).into_iter().enumerate() {
            c.blur(bx - 18, by - 18, 36, 36, 4); c.fill_rounded(bx - 18, by - 18, 37, 37, [18; 4], NAVY, 160); c.aa_ring(bx, by, 18, 1, 0x3B5C8A);
            match i {
                0 => { c.ring(bx, by, 8, 2, TEXT); c.fill(bx + 4, by - 10, 6, 4, NAVY); c.fill(bx + 6, by - 10, 5, 2, TEXT); }
                1 => { c.ring(bx, by, 8, 2, TEXT); c.fill(bx - 3, by - 12, 6, 8, NAVY); c.fill(bx - 1, by - 12, 2, 10, TEXT); }
                _ => { c.ring(bx, by, 7, 2, if reduced { MUTED } else { CYAN }); c.disc(bx, by, 2, TEXT); }
            }
        }
        let hint = if reduced { "Animations off" } else { "Animations on" };
        let hw = tx::measure(hint, Face::Regular, 12); tx::draw(c, w - 32 - hw, h - 84, hint, Face::Regular, 12, MUTED);
        tx::draw_fit(c, 16, h - 30, "Restart and Shut Down save all data first.", Face::Regular, 12, 0x6C7FA2, w / 2);
    }
}
