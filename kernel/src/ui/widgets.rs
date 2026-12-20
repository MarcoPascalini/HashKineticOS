// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kinetic Glass desktop widgets (optional, collapsible right column): clock + weather slot,
//! System Pulse (CPU ring, memory, storage), quick controls and notifications.
//! Every value is read live from the kernel; nothing is illustrative.
use super::fb::Canvas;
use super::text::{self as tx, Face};
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::Ordering;
use crate::sync::SpinLock;
use hkos_kernel::theme::Colors;
pub const WIDTH: i32 = 300;

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
/// 0 = Sunday (Sakamoto).
pub fn weekday(y: i32, m: u32, d: u32) -> usize { let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4]; let y = if m < 3 { y - 1 } else { y }; ((y + y / 4 - y / 100 + y / 400 + t[(m as usize - 1) % 12] + d as i32) % 7) as usize }
#[allow(dead_code)] fn month_days(y: i32, m: u32) -> u32 { match m { 2 => if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 { 29 } else { 28 }, 4 | 6 | 9 | 11 => 30, _ => 31 } }
pub fn date_text(t: &crate::drivers::rtc::DateTime) -> String {
    if !(1..=12).contains(&t.month) || t.day == 0 { return String::from("Date unavailable"); }
    format!("{} {} {} {}", DAYS[weekday(t.year as i32, t.month as u32, t.day as u32)], t.day, MONTHS[t.month as usize - 1], t.year)
}
/// What a click on the widget column hit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit { Panel(usize), Quick(usize), Collapse, Reveal, ClearNotes }
const HEIGHTS: [i32; 4] = [164, 164, 160, 176];
pub fn width(w: i32) -> i32 { if w >= 1600 { 320 } else { WIDTH } }
/// Session notifications (title, body, hh:mm), newest first; bounded.
static NOTES: SpinLock<Vec<(String, String, String)>> = SpinLock::new(Vec::new());
pub fn notify(title: &str, body: &str) {
    let t = crate::drivers::rtc::local_now();
    let mut n = NOTES.lock(); n.insert(0, (title.into(), body.into(), format!("{:02}:{:02}", t.hour, t.minute))); n.truncate(8);
}
/// Panel rectangles, top to bottom: (x, y, w, h). Empty when hidden or the screen is too narrow.
pub fn panels(w: i32, h: i32, taskbar: i32) -> Vec<(i32, i32, i32, i32)> {
    if w < 1000 || h < 600 || !super::desktop::appearance().widgets { return Vec::new(); }
    let pw = width(w); let x = w - pw - 16; let mut y = 16; let mut v = Vec::new();
    for hh in HEIGHTS { if y + hh > h - taskbar - 8 { break; } v.push((x, y, pw, hh)); y += hh + 12; }
    v
}
fn reveal_tab(w: i32) -> (i32, i32, i32, i32) { (w - 26, 16, 26, 64) }
fn quick_cells((x, y, w, _): (i32, i32, i32, i32)) -> Vec<(i32, i32, i32, i32)> {
    let cw = (w - 32 - 12) / 3; (0..6).map(|i| (x + 16 + (i % 3) * (cw + 6), y + 40 + (i / 3) * 58, cw, 54)).collect()
}
fn clear_rect((x, y, w, _): (i32, i32, i32, i32)) -> (i32, i32, i32, i32) { (x + w - 86, y + 8, 76, 26) }
fn glass(c: &mut Canvas, p: Colors, (x, y, w, h): (i32, i32, i32, i32), title: &str) {
    let ap = super::desktop::appearance();
    super::kit::themed_card(c, p, x, y, w, h, 18, ap.alpha() * 4 / 5, ap.blur as usize, false);
    if !title.is_empty() { tx::draw_fit(c, x + 18, y + 12, title, Face::Semibold, 16, p.text, w - 110); }
}
/// CPU busy % since the previous sample: 100 - idle ticks / (elapsed ticks × online CPUs).
static CPU: SpinLock<(u64, u64, Option<u32>)> = SpinLock::new((0, 0, None));
fn cpu_pct() -> Option<u32> {
    let n = crate::arch::percpu::ONLINE.load(Ordering::Relaxed).max(1) as u64;
    let idle: u64 = (0..crate::arch::percpu::MAX_CPUS).filter_map(crate::arch::percpu::get).map(|c| c.idle_ticks.load(Ordering::Relaxed)).sum();
    let t = crate::time::ticks();
    let mut s = CPU.lock();
    let dt = t.saturating_sub(s.1);
    if s.1 == 0 { *s = (idle, t, None); } else if dt >= 20 {
        let cap = dt * n; let di = idle.saturating_sub(s.0).min(cap);
        *s = (idle, t, Some((100 - di * 100 / cap) as u32));
    }
    s.2
}
fn bar(c: &mut Canvas, p: Colors, x: i32, y: i32, w: i32, pct: Option<u32>, col: u32) {
    c.fill_rounded(x, y, w, 6, [3; 4], p.control_bg(), 220);
    if let Some(pct) = pct { let fw = w * pct.min(100) as i32 / 100; if fw > 0 { c.fill_rounded(x, y, fw.max(6), 6, [3; 4], col, 255); } }
}
pub fn draw(c: &mut Canvas, w: i32, h: i32, taskbar: i32) {
    let pal = super::kit::active_colors();
    let p = panels(w, h, taskbar);
    if p.is_empty() {
        if w >= 1000 && h >= 600 { let (x, y, tw, th) = reveal_tab(w); c.fill_rounded(x, y, tw + 12, th, [10; 4], pal.surface, if pal.is_light() || pal.is_high_contrast() { 255 } else { 205 }); c.stroke_rounded(x, y, tw + 12, th, 10, 1, pal.border(true), 255); c.aa_line(x + 16, y + 24, x + 9, y + 32, pal.accent, 2); c.aa_line(x + 9, y + 32, x + 16, y + 40, pal.accent, 2); }
        return;
    }
    let t = crate::drivers::rtc::local_now();
    let ap = super::desktop::appearance();
    let inner_a = if pal.is_light() || pal.is_high_contrast() { 235 } else { 95 };
    if let Some(&r) = p.first() {
        let (x, y, pw, _) = r;
        glass(c, pal, r, "");
        c.aa_ring(x + pw - 24, y + 22, 10, 1, pal.text2); c.aa_line(x + pw - 26, y + 17, x + pw - 21, y + 22, pal.text, 2); c.aa_line(x + pw - 21, y + 22, x + pw - 26, y + 27, pal.text, 2);
        tx::draw(c, x + 18, y + 8, &format!("{:02}:{:02}", t.hour, t.minute), Face::Semibold, 40, pal.text);
        tx::draw_fit(c, x + 20, y + 62, &date_text(&t), Face::Regular, 15, pal.text, pw - 40);
        // Weather slot: shown only once a location/provider is configured (none is built in).
        let (wx, wy, ww, wh) = (x + 14, y + 94, pw - 28, 62);
        c.fill_rounded(wx, wy, ww, wh, [12; 4], pal.control_bg(), inner_a); c.stroke_rounded(wx, wy, ww, wh, 12, 1, pal.border(false), 210);
        c.aa_disc(wx + 30, wy + 34, 9, pal.text2); c.aa_disc(wx + 42, wy + 30, 12, pal.text2); c.fill_rounded(wx + 20, wy + 34, 36, 12, [6; 4], pal.text2, 255); c.aa_disc(wx + 50, wy + 20, 6, pal.warning);
        tx::draw_fit(c, wx + 72, wy + 12, "Weather", Face::Semibold, 15, pal.text, ww - 84);
        tx::draw_fit(c, wx + 72, wy + 34, "Not set up yet", Face::Regular, 12, pal.text2, ww - 84);
    }
    if let Some(&(x, y, pw, ph)) = p.get(1) {
        glass(c, pal, (x, y, pw, ph), "System Pulse");
        let cpu = cpu_pct();
        // CPU ring.
        let (rcx, rcy, rr) = (x + 62, y + 98, 44);
        c.aa_ring(rcx, rcy, rr, 7, pal.control_bg());
        if let Some(pc) = cpu { let steps = (pc.min(100) * 120 / 100) as i32; for k in 0..steps { let (sx, sy) = ring_pt(k, 120, rr - 3); c.aa_disc(rcx + sx, rcy + sy, 3, super::fb::lerp(pal.accent, pal.accent2, (k * 255 / 120) as u32)); } }
        tx::draw_center(c, rcx, rcy - 18, 80, &cpu.map(|v| format!("{}%", v)).unwrap_or_else(|| String::from("\u{2026}")), Face::Semibold, 22, pal.text);
        tx::draw_center(c, rcx, rcy + 10, 80, "CPU", Face::Regular, 12, pal.text2);
        let st = crate::mm::frame::stats(); let used = st.total.saturating_sub(st.free);
        let (bx, bw) = (x + 124, pw - 124 - 18);
        let rows: [(&str, String, Option<u32>, u32); 3] = [
            ("CPU", cpu.map(|v| format!("{}%", v)).unwrap_or_else(|| "measuring".into()), cpu, pal.accent),
            ("Memory", format!("{} / {} MiB", used * 4 / 1024, st.total * 4 / 1024), if st.total == 0 { None } else { Some((used * 100 / st.total) as u32) }, pal.accent2),
            ("Storage", match crate::fs::persist::usage() { Some((u, t)) if t > 0 => format!("{} / {} MiB", u * 4 / 1024, t * 4 / 1024), _ => String::from(if crate::fs::persist::mounted() { "busy" } else { "in memory" }) }, crate::fs::persist::usage().filter(|u| u.1 > 0).map(|(u, t)| (u * 100 / t) as u32), pal.success)];
        for (k, (name, val, pc, col)) in rows.iter().enumerate() {
            let ry = y + 44 + k as i32 * 38;
            tx::draw(c, bx, ry, name, Face::Regular, 13, pal.text);
            let vw = tx::measure(val, Face::Regular, 12).min(bw - 60); tx::draw_fit(c, bx + bw - vw, ry + 1, val, Face::Regular, 12, pal.text2, bw - 60);
            bar(c, pal, bx, ry + 22, bw, *pc, *col);
        }
    }
    if let Some(&r) = p.get(2) {
        glass(c, pal, r, "Quick Controls");
        let net_state = crate::net::connection_state();
        let net_up = net_state == "Connected";
        let states = [Some(ap.animations), Some(ap.focus), Some(ap.dock), Some(ap.sounds), Some(ap.developer), None];
        let names = ["Motion", "Focus", "Dock", "Sound", "Developer", "Network"];
        let solid_on = pal.is_light() || pal.is_high_contrast();
        for (i, (cx, cy, cw, ch)) in quick_cells(r).into_iter().enumerate() {
            let on = states[i].unwrap_or(net_up);
            let cell_bg = if on { if solid_on { pal.accent } else { super::fb::lerp(pal.card_fill(), pal.accent, 64) } } else { pal.control_bg() };
            c.fill_rounded(cx, cy, cw, ch, [10; 4], if on { pal.accent } else { pal.control_bg() }, if on { if solid_on { 235 } else { 64 } } else { inner_a });
            c.stroke_rounded(cx, cy, cw, ch, 10, 1, if on { pal.accent } else { pal.border(false) }, 225);
            let (gx, gy) = (cx + cw / 2, cy + 13);
            let fg_on = if solid_on { pal.on_accent() } else { pal.text };
            let col = if on { fg_on } else { pal.text2 };
            match i {
                0 => { c.aa_ring(gx, gy, 7, 2, col); c.aa_disc(gx + 4, gy - 4, 2, col); }
                1 => { c.aa_ring(gx, gy, 8, 2, col); c.aa_ring(gx, gy, 4, 1, col); c.aa_disc(gx, gy, 1, col); }
                2 => { c.stroke_rounded(gx - 10, gy - 2, 20, 8, 4, 2, col, 255); }
                3 => { c.fill(gx - 7, gy - 3, 4, 6, col); c.aa_line(gx - 3, gy - 3, gx + 2, gy - 7, col, 2); c.aa_line(gx - 3, gy + 3, gx + 2, gy + 7, col, 2); c.fill(gx + 2, gy - 7, 2, 15, col); }
                4 => { c.aa_line(gx - 7, gy - 5, gx - 2, gy, col, 2); c.aa_line(gx - 2, gy, gx - 7, gy + 5, col, 2); c.fill(gx + 1, gy + 5, 7, 2, col); }
                _ => { c.aa_disc(gx, gy + 5, 2, col); c.aa_ring(gx, gy + 5, 7, 2, col); c.fill(gx - 9, gy + 6, 19, 8, cell_bg); }
            }
            let sub = if i == 5 { net_state } else if on { "On" } else { "Off" };
            tx::draw_center(c, cx + cw / 2, cy + 22, cw - 6, names[i], Face::Semibold, 11, if on { fg_on } else { pal.text });
            tx::draw_center(c, cx + cw / 2, cy + 37, cw - 6, sub, Face::Regular, 10, if on { fg_on } else { pal.text2 });
        }
    }
    if let Some(&r) = p.get(3) {
        let (x, y, pw, ph) = r;
        let notes = NOTES.lock().clone();
        glass(c, pal, r, "Notifications");
        if !notes.is_empty() {
            let bx = x + 18 + tx::measure("Notifications", Face::Semibold, 16) + 10;
            c.aa_disc(bx + 10, y + 22, 10, pal.error); tx::draw_center(c, bx + 10, y + 22 - tx::line_h(Face::Semibold, 12) / 2, 20, &format!("{}", notes.len()), Face::Semibold, 12, Colors::on_color(pal.error));
            let (cx, cy, cw, _) = clear_rect(r); tx::draw_fit(c, cx + 6, cy + 4, "Clear all", Face::Semibold, 13, pal.accent, cw - 6);
        }
        if notes.is_empty() { tx::draw_fit(c, x + 18, y + 48, "No notifications", Face::Regular, 13, pal.text2, pw - 36); }
        for (k, (title, body, time)) in notes.iter().take(2).enumerate() {
            let (nx, ny, nw, nh) = (x + 12, y + 44 + k as i32 * 64, pw - 24, 58);
            if ny + nh > y + ph - 6 { break; }
            c.fill_rounded(nx, ny, nw, nh, [12; 4], pal.control_bg(), inner_a);
            c.aa_ring(nx + 26, ny + 29, 12, 2, pal.accent); c.aa_disc(nx + 26, ny + 29, 3, pal.accent);
            let tw = tx::measure(time, Face::Regular, 12); tx::draw(c, nx + nw - 12 - tw, ny + 10, time, Face::Regular, 12, pal.text2);
            tx::draw_fit(c, nx + 50, ny + 8, title, Face::Semibold, 14, pal.text, nw - 70 - tw);
            tx::draw_fit(c, nx + 50, ny + 31, body, Face::Regular, 12, pal.text2, nw - 62);
        }
    }
}
/// Point k of n around a circle of radius r, starting at 12 o'clock (integer, soft-float kernel).
fn ring_pt(k: i32, n: i32, r: i32) -> (i32, i32) {
    // Quarter-wave sine table in 1/1024 for 0..=90 degrees in 3 degree steps (n = 120 -> 3 degrees).
    const S: [i32; 31] = [0, 54, 107, 160, 213, 265, 316, 366, 416, 464, 512, 557, 602, 644, 685, 724, 761, 796, 828, 858, 887, 912, 935, 955, 973, 989, 1001, 1011, 1018, 1022, 1024];
    let d = (k * 120 / n).rem_euclid(120); let q = d / 30; let i = d % 30;
    let (s, co) = match q { 0 => (S[i as usize], S[30 - i as usize]), 1 => (S[30 - i as usize], -S[i as usize]), 2 => (-S[i as usize], -S[30 - i as usize]), _ => (-S[30 - i as usize], S[i as usize]) };
    (s * r / 1024, -co * r / 1024)
}
pub fn hit(x: i32, y: i32, w: i32, h: i32, taskbar: i32) -> Option<Hit> {
    let p = panels(w, h, taskbar);
    if p.is_empty() { let (rx, ry, rw, rh) = reveal_tab(w); return if w >= 1000 && h >= 600 && x >= rx && x < rx + rw && y >= ry && y < ry + rh { Some(Hit::Reveal) } else { None }; }
    let i = p.iter().position(|&(px, py, pw, ph)| x >= px && x < px + pw && y >= py && y < py + ph)?;
    let (px, py, pw, _) = p[i];
    if i == 0 && x >= px + pw - 40 && y < py + 40 { return Some(Hit::Collapse); }
    if i == 2 { if let Some(k) = quick_cells(p[2]).iter().position(|&(cx, cy, cw, ch)| x >= cx && x < cx + cw && y >= cy && y < cy + ch) { return Some(Hit::Quick(k)); } }
    if i == 3 { let (cx, cy, cw, ch) = clear_rect(p[3]); if x >= cx && x < cx + cw && y >= cy && y < cy + ch { return Some(Hit::ClearNotes); } }
    Some(Hit::Panel(i))
}
pub fn clear_notes() { NOTES.lock().clear(); }
