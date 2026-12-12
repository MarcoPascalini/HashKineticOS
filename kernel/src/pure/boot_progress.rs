// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Observable boot-step lifecycle; completed steps cannot regress to loading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum State { Pending, Loading, Ready, Warning, Unavailable, Failed }
impl State {
    pub fn decode(v: u8) -> Self { match v { 1 => Self::Loading, 2 => Self::Ready, 3 => Self::Warning, 4 => Self::Unavailable, 5 => Self::Failed, _ => Self::Pending } }
    pub fn transition(self, next: Self) -> Self {
        match (self, next) {
            (Self::Pending, Self::Loading) => next,
            (Self::Loading, Self::Ready | Self::Warning | Self::Unavailable | Self::Failed) => next,
            _ => self,
        }
    }
}
/// Finished vs total stages: only terminal states count, so the bar never runs ahead of reality.
pub fn utf8_prefix(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) { end -= 1; }
    &text[..end]
}
pub fn progress(states: &[State]) -> (usize, usize) {
    (states.iter().filter(|s| matches!(s, State::Ready | State::Warning | State::Unavailable | State::Failed)).count(), states.len())
}
/// Boot-screen geometry for a screen size; every element stays fully on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout { pub scale: i32, pub cols: i32, pub rows: i32, pub cell_w: i32, pub cell_h: i32, pub left: i32, pub top: i32,
    pub compact: bool, pub show_title: bool, pub logo: i32, pub logo_y: i32, pub byline_h: i32, pub byline_y: i32, pub title_y: i32, pub bar_x: i32, pub bar_y: i32, pub bar_w: i32, pub hint_y: i32, pub details_y: i32,
    /// Text panel under the progress bar: pixel box and character grid (8x16 cells).
    pub panel_x: i32, pub panel_y: i32, pub panel_w: i32, pub panel_h: i32, pub panel_cols: i32, pub panel_rows: i32 }
pub fn layout(w: i32, h: i32, steps: i32) -> Layout {
    let scale = if w >= 1600 && h >= 900 { 4 } else if w >= 480 && h >= 400 { 3 } else { 2 };
    let tiny = h < 300; // very small screens: one row of icons, no text title (the logo carries the name)
    let cols = if w >= 800 || (tiny && w >= steps * 48) { steps } else { (w / 48).max(1).min(steps) };
    let rows = (steps + cols - 1) / cols;
    let cell_w = (w / cols).min(160);
    let logo = if tiny { 24 } else if h >= 900 && w >= 1200 { 176 } else if h >= 600 { 128 } else if h >= 400 { 88 } else if !tiny { 56 } else { 36 };
    let byline_h = (logo / 3).max(18);
    let title_h = if tiny { 0 } else { 8 * scale };
    let brand_h = logo + 6 + byline_h + 10;
    // Reserve at least a 3-line text panel (plus frame) so it never falls below the screen.
    let panel_min = 3 * 16 + 12;
    let fixed = brand_h + title_h + 52 + 48 + panel_min;
    let cell_h = (if h >= 600 { 112 } else { 96 }).min((h - fixed) / rows).max(64);
    let compact = cell_h < 90; // compact labels where vertical space permits
    let block = fixed + rows * cell_h;
    let top0 = ((h - block) / 2).max(8);
    let logo_y = top0; let byline_y = logo_y + logo + 6;
    let title_y = byline_y + byline_h + 10; let top = if tiny { byline_y + byline_h + 6 } else { title_y + title_h + 40 };
    let bar_y = (top + rows * cell_h).min((h - if tiny { 100 } else { 112 }).max(12)); let bar_w = (w * 2 / 3).min(cols * cell_w).max(64.min(w - 16));
    let hint_y = bar_y + if tiny { 14 } else { 24 };
    let panel_w = (w * 2 / 3).max((w - 16).min(320)).min(w - 8);
    let panel_x = (w - panel_w) / 2; let panel_y = hint_y + if tiny { 18 } else { 20 };
    let room = h - 8 - panel_y; // everything below the hint, minus a bottom margin
    let panel_rows = ((room - 12) / 16).clamp(0, 18);
    let panel_h = if panel_rows > 0 { panel_rows * 16 + 12 } else { 0 };
    let panel_cols = ((panel_w - 12) / 8).max(1);
    Layout { panel_x, panel_y, panel_w, panel_h, panel_cols, panel_rows, scale, cols, rows, cell_w, cell_h, compact, show_title: !tiny, logo, logo_y, byline_h, byline_y, left: (w - cols * cell_w) / 2, top, title_y, bar_x: (w - bar_w) / 2, bar_y, bar_w,
        hint_y, details_y: panel_y + 6 }
}
/// Bounded boot log: newest `N` lines are kept; older lines are dropped and counted.
pub struct BootLog<const N: usize> { lines: [([u8; 96], u8); N], next: usize, len: usize, pub dropped: u64 }
impl<const N: usize> BootLog<N> {
    pub const fn new() -> Self { Self { lines: [([0; 96], 0); N], next: 0, len: 0, dropped: 0 } }
    /// Append one event line; non-printable bytes become '?', long lines are cut at 96 bytes.
    pub fn push(&mut self, text: &str) {
        let mut b = [0u8; 96]; let mut n = 0;
        for &c in text.as_bytes().iter().take(96) { b[n] = if (0x20..0x7f).contains(&c) { c } else { b'?' }; n += 1; }
        if self.len == N { self.dropped += 1; } else { self.len += 1; }
        self.lines[self.next] = (b, n as u8); self.next = (self.next + 1) % N;
    }
    pub fn len(&self) -> usize { self.len }
    /// i-th oldest kept line.
    pub fn get(&self, i: usize) -> Option<&str> {
        if i >= self.len { return None; }
        let (b, n) = &self.lines[(self.next + N - self.len + i) % N];
        core::str::from_utf8(&b[..*n as usize]).ok()
    }
}
/// Larger log view: the panel grows up over the stage icons and spans the screen width, keeping brand/title visible.
pub fn large(mut l: Layout, w: i32) -> Layout {
    if l.panel_rows == 0 { return l; }
    let title_bottom = if l.show_title { l.title_y + (14 * l.scale.max(1) + 6) * 3 / 2 + 8 } else { 0 };
    let top = (l.top - 8).max(l.byline_y + l.byline_h).max(title_bottom).max(8).min(l.panel_y); let grow = l.panel_y - top;
    l.panel_y = top; l.panel_h += grow; l.panel_rows = (l.panel_h - 12) / 16; l.panel_x = 8.min(w / 40); l.panel_w = w - 2 * l.panel_x; l.panel_cols = ((l.panel_w - 12) / 8).max(1); l
}
/// Split `text` into display rows of at most `cols` characters, breaking at spaces when possible.
pub fn wrap(text: &str, cols: usize, mut out: impl FnMut(&str)) {
    let cols = cols.max(1); let mut rest = text;
    loop {
        if rest.len() <= cols { out(rest); return; }
        let cut = rest[..=cols].rfind(' ').filter(|&i| i > 0).unwrap_or(cols);
        out(&rest[..cut]); rest = rest[cut..].trim_start_matches(' ');
        if rest.is_empty() { return; }
    }
}
/// Last `rows` display rows of the log after wrapping (oldest first).
pub fn tail_rows<const N: usize>(log: &BootLog<N>, cols: usize, rows: usize, out: impl FnMut(&str)) { view_rows(log, log.len(), cols, rows, 0, out) }
/// Total pushed lines (kept + dropped): a stable position for pausing even after old lines drop out.
impl<const N: usize> BootLog<N> { pub fn total(&self) -> u64 { self.dropped + self.len as u64 } }
/// Boot-log viewer state: live follows new lines; paused freezes at `end` (absolute line count); `back` scrolls rows up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View { pub paused: bool, pub end: u64, pub back: usize, pub large: bool }
impl View {
    pub const fn new() -> View { View { paused: false, end: 0, back: 0, large: false } }
    pub fn pause(&mut self, total: u64) { if !self.paused { self.paused = true; self.end = total; } }
    pub fn toggle_pause(&mut self, total: u64) { if self.paused { self.resume(); } else { self.pause(total); } }
    /// Scrolling back pauses (so lines do not move while reading); forward to the bottom keeps it paused until resume.
    pub fn scroll(&mut self, total: u64, up: isize) { self.pause(total); self.back = if up >= 0 { self.back.saturating_add(up as usize).min(4096) } else { self.back.saturating_sub(up.unsigned_abs()) }; }
    pub fn resume(&mut self) { self.paused = false; self.back = 0; }
    /// Kept-line index the view ends at (exclusive).
    pub fn end_index<const N: usize>(&self, log: &BootLog<N>) -> usize { if !self.paused { log.len() } else { self.end.saturating_sub(log.dropped).min(log.len() as u64) as usize } }
}
/// `rows` display rows ending `back` rows above kept-line index `end` (oldest first).
pub fn view_rows<const N: usize>(log: &BootLog<N>, end: usize, cols: usize, rows: usize, back: usize, mut out: impl FnMut(&str)) {
    if rows == 0 { return; }
    let end = end.min(log.len()); let rows_all = rows + back;
    let mut need = rows_all; let mut first = end;
    while first > 0 && need > 0 { first -= 1; let mut k = 0; wrap(log.get(first).unwrap_or(""), cols, |_| k += 1); need = need.saturating_sub(k); }
    let total = { let mut t = 0usize; for i in first..end { wrap(log.get(i).unwrap_or(""), cols, |_| t += 1); } t };
    let mut skip = total.saturating_sub(rows_all); let mut left = rows.min(total.saturating_sub(skip));
    for i in first..end { wrap(log.get(i).unwrap_or(""), cols, |r| { if skip > 0 { skip -= 1; } else if left > 0 { left -= 1; out(r); } }); }
}
/// Parsed boot branding (kernel/assets/brand.bin from tools/brand/render.py).
pub struct Brand<'a> { pub logo_w: usize, pub logo_h: usize, pub logo: &'a [u8], pub by_w: usize, pub by_h: usize, pub byline: &'a [u8] }
pub fn parse_brand(b: &[u8]) -> Option<Brand<'_>> {
    if b.get(0..4)? != b"HKBR" { return None; }
    let u = |o: usize| -> Option<usize> { Some(u16::from_le_bytes([*b.get(o)?, *b.get(o + 1)?]) as usize) };
    let (lw, lh) = (u(4)?, u(6)?); let le = 8usize.checked_add(lw.checked_mul(lh)?.checked_mul(4)?)?;
    let logo = b.get(8..le)?; let (bw, bh) = (u(le)?, u(le + 2)?);
    let byline = b.get(le + 4..le + 4 + bw.checked_mul(bh)?)?;
    if lw == 0 || lh == 0 || bw == 0 || bh == 0 { return None; }
    Some(Brand { logo_w: lw, logo_h: lh, logo, by_w: bw, by_h: bh, byline })
}
/// Box-filtered sample of an 8-bit channel image at destination pixel (dx,dy) of a dw x dh scaling.
pub fn sample(src: &[u8], sw: usize, sh: usize, stride: usize, ch: usize, dx: usize, dy: usize, dw: usize, dh: usize) -> u8 {
    let x0 = dx * sw / dw; let x1 = ((dx + 1) * sw / dw).max(x0 + 1).min(sw);
    let y0 = dy * sh / dh; let y1 = ((dy + 1) * sh / dh).max(y0 + 1).min(sh);
    let mut sum = 0u32; let mut n = 0u32;
    for y in y0..y1 { for x in x0..x1 { sum += src[(y * sw + x) * stride + ch] as u32; n += 1; } }
    (sum / n.max(1)) as u8
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn layout_fits_every_screen() {
        for (w, h) in [(320, 240), (640, 480), (800, 600), (1024, 768), (1280, 800), (1920, 1080), (3840, 2160)] {
            let l = layout(w, h, 7);
            assert!(l.left >= 0 && l.left + l.cols * l.cell_w <= w, "{w}x{h} icons");
            assert!(l.title_y >= 0 && l.bar_x >= 0 && l.bar_x + l.bar_w <= w, "{w}x{h} bar");
            assert!(l.hint_y + 16 <= h, "{w}x{h} hint below screen");
            assert!(l.logo_y >= 0 && l.logo <= w && l.byline_y > l.logo_y + l.logo - 1 && l.title_y >= l.byline_y + l.byline_h, "{w}x{h} brand");
            assert!(l.top - 12 >= 0 && l.cell_w >= 48, "{w}x{h} cells");
        }
    }
    #[test] fn larger_view_stays_inside_the_screen_and_below_the_title() {
        for (w, h) in [(320, 240), (640, 480), (800, 600), (1024, 768), (1280, 800), (1920, 1080), (3840, 2160)] {
            let n = layout(w, h, 7); let l = large(n, w);
            assert!(l.panel_x >= 0 && l.panel_x + l.panel_w <= w && l.panel_y + l.panel_h <= h, "{w}x{h} inside");
            assert!(l.panel_rows >= n.panel_rows && l.panel_rows * 16 + 12 <= l.panel_h, "{w}x{h} rows fit");
            assert!(l.panel_cols * 8 + 12 <= l.panel_w && l.panel_y >= l.byline_y + l.byline_h && (!l.show_title || l.panel_y > l.title_y), "{w}x{h} cols / brand");
        }
    }
    #[test] fn text_panel_sits_under_the_bar_and_inside_the_screen() {
        for (w, h) in [(320, 240), (640, 480), (800, 600), (1024, 768), (1280, 800), (1920, 1080), (3840, 2160)] {
            let l = layout(w, h, 7);
            assert!(l.panel_y > l.bar_y + 10 && l.panel_y >= l.hint_y + 16, "{w}x{h} below bar and hint");
            assert!(l.panel_x >= 0 && l.panel_x + l.panel_w <= w, "{w}x{h} width");
            assert!(l.panel_y + l.panel_h <= h, "{w}x{h} bottom");
            assert!(l.panel_rows >= 3, "{w}x{h} at least three readable lines {l:?}");
            assert!((l.panel_cols * 8 + 12) <= l.panel_w);
        }
        let l = layout(1920, 1080, 6); assert_eq!(l.panel_w, 1280, "two-thirds width on 1080p");
        assert_eq!(l.panel_x, 320, "centered");
    }
    #[test] fn paused_view_stays_put_while_new_lines_arrive_and_scrolls_back() {
        let mut log: BootLog<8> = BootLog::new(); for i in 0..5 { log.push(&alloc::format!("l{}", i)); }
        let mut v = View::new(); v.pause(log.total());
        log.push("l5"); log.push("l6");
        let mut got = alloc::vec::Vec::new(); view_rows(&log, v.end_index(&log), 20, 2, v.back, |r| got.push(alloc::string::String::from(r)));
        assert_eq!(got, ["l3", "l4"], "paused view ignores new lines");
        v.scroll(log.total(), 2); got.clear(); view_rows(&log, v.end_index(&log), 20, 2, v.back, |r| got.push(r.into()));
        assert_eq!(got, ["l1", "l2"]);
        v.scroll(log.total(), 99); got.clear(); view_rows(&log, v.end_index(&log), 20, 2, v.back, |r| got.push(r.into()));
        assert_eq!(got, ["l0", "l1"], "scrolling stops at the oldest page");
        for i in 7..12 { log.push(&alloc::format!("l{}", i)); } // old lines drop out of the ring
        assert_eq!(v.end_index(&log), 1, "pause position survives drops");
        v.resume(); got.clear(); view_rows(&log, v.end_index(&log), 20, 2, v.back, |r| got.push(r.into()));
        assert_eq!(got, ["l10", "l11"], "resume follows live output");
    }
    #[test] fn wrap_breaks_at_spaces_and_hard_cuts_long_words() {
        let mut v = alloc::vec::Vec::new(); wrap("Storage ready in 98 ms", 10, |r| v.push(alloc::string::String::from(r)));
        assert_eq!(v, ["Storage", "ready in", "98 ms"]);
        let mut v = alloc::vec::Vec::new(); wrap("abcdefghij", 4, |r| v.push(alloc::string::String::from(r)));
        assert_eq!(v, ["abcd", "efgh", "ij"]);
        let mut n = 0; wrap("", 5, |_| n += 1); assert_eq!(n, 1);
    }
    #[test] fn log_keeps_newest_lines_and_counts_dropped() {
        let mut l = BootLog::<3>::new(); for t in ["a", "b", "c", "d"] { l.push(t); }
        assert_eq!((l.len(), l.get(0), l.get(2), l.dropped), (3, Some("b"), Some("d"), 1));
        l.push("bad\u{1b}[2J"); assert!(l.get(2).unwrap().starts_with("bad?"), "control bytes are not passed to the screen");
    }
    #[test] fn tail_shows_latest_wrapped_rows_only() {
        let mut l = BootLog::<8>::new(); l.push("one"); l.push("two three four"); l.push("five");
        let mut v = alloc::vec::Vec::new(); tail_rows(&l, 5, 3, |r| v.push(alloc::string::String::from(r)));
        assert_eq!(v, ["three", "four", "five"]);
    }
    #[test] fn shipped_brand_parses_and_rejects_truncation() {
        let b = include_bytes!("../../assets/brand.bin");
        let br = parse_brand(b).expect("brand");
        assert_eq!((br.logo_w, br.logo_h), (192, 192)); assert!(br.by_w > br.by_h * 3);
        assert!(parse_brand(&b[..b.len() - 1]).is_none()); assert!(parse_brand(b"HKBR").is_none());
    }
    #[test] fn box_sample_averages() { let s = [0u8, 255, 255, 0]; assert_eq!(sample(&s, 2, 2, 1, 0, 0, 0, 1, 1), 127); assert_eq!(sample(&s, 2, 2, 1, 0, 1, 0, 2, 2), 255); }
    #[test] fn utf8_prefix_preserves_boundaries() {
        assert_eq!(utf8_prefix("abé界", 3), "ab");
        assert_eq!(utf8_prefix("abé界", 4), "abé");
        assert_eq!(utf8_prefix("abé界", 99), "abé界");
    }
    #[test] fn progress_counts_only_finished_stages() {
        assert_eq!(progress(&[State::Pending, State::Loading, State::Ready]), (1, 3));
        assert_eq!(progress(&[State::Failed, State::Unavailable, State::Warning]), (3, 3));
        assert_eq!(progress(&[State::Pending; 6]), (0, 6));
    }
    #[test] fn completed_steps_remain_completed() {
        let ready = State::Pending.transition(State::Loading).transition(State::Ready);
        assert_eq!(ready.transition(State::Loading), State::Ready);
        assert_eq!(ready.transition(State::Pending), State::Ready);
    }
    #[test] fn unavailable_and_failed_are_not_success() {
        assert_eq!(State::Loading.transition(State::Unavailable), State::Unavailable);
        assert_eq!(State::Loading.transition(State::Failed), State::Failed);
        assert_ne!(State::Failed, State::Ready);
    }
}