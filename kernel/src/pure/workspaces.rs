// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Virtual desktops: the active desktop's windows live in the caller's list, the others in `stash`.
//! Switching swaps lists, so every window rule (focus, hit-testing, drawing) applies unchanged to the active desktop.
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use alloc::format;

use crate::compositor::{
    MonitorWallpaper, ThumbnailPool, ThumbnailPrivacy, ThumbnailVisibility, WallpaperFit,
    WallpaperMedia, WallpaperPolicy,
};

pub const COUNT: usize = 4;

pub struct Desks<T> { pub cur: usize, pub stash: [Vec<T>; COUNT] }

impl<T> Desks<T> {
    pub fn new() -> Self { Desks { cur: 0, stash: [Vec::new(), Vec::new(), Vec::new(), Vec::new()] } }
    /// Make `to` active; returns false (no change) when out of range or already active.
    pub fn switch(&mut self, active: &mut Vec<T>, to: usize) -> bool {
        if to >= COUNT || to == self.cur { return false; }
        core::mem::swap(active, &mut self.stash[self.cur]);
        core::mem::swap(active, &mut self.stash[to]);
        self.cur = to; true
    }
    /// Move the window at `idx` of the active desktop onto desktop `to` (placed on top there).
    pub fn move_to(&mut self, active: &mut Vec<T>, idx: usize, to: usize) -> bool {
        if to >= COUNT || to == self.cur || idx >= active.len() { return false; }
        let w = active.remove(idx); self.stash[to].push(w); true
    }
    /// Move item `idx` of desktop `from` onto desktop `to` (on top there), whichever desktops are active.
    pub fn move_between(&mut self, active: &mut Vec<T>, from: usize, idx: usize, to: usize) -> bool {
        if from >= COUNT || to >= COUNT || from == to { return false; }
        let item = { let src = if from == self.cur { &mut *active } else { &mut self.stash[from] }; if idx >= src.len() { return false; } src.remove(idx) };
        if to == self.cur { active.push(item); } else { self.stash[to].push(item); } true
    }
    /// Number of windows on desktop `i` (the active list is passed in).
    pub fn count(&self, active: &[T], i: usize) -> usize { if i == self.cur { active.len() } else { self.stash.get(i).map_or(0, |v| v.len()) } }
    /// Desktop holding the first item matching `f` among inactive desktops.
    pub fn find(&self, f: impl Fn(&T) -> bool) -> Option<usize> { (0..COUNT).find(|&i| i != self.cur && self.stash[i].iter().any(&f)) }
    /// Move the first window matching `pred` from desktop `from` to desktop `to` (works across active/inactive desktops).
    pub fn move_by<F: Fn(&T) -> bool>(&mut self, active: &mut Vec<T>, from: usize, to: usize, pred: F) -> bool {
        if from >= COUNT || to >= COUNT || from == to { return false; }
        let idx = {
            let src = if from == self.cur { &*active } else { &self.stash[from] };
            src.iter().position(pred)
        };
        match idx {
            Some(i) => self.move_between(active, from, i, to),
            None => false,
        }
    }
}

/// Strongly typed display output identifier for multi-monitor workspace binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct MonitorId(pub u16);

/// Maps each physical/virtual monitor to an assigned workspace index (`0..COUNT`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MonitorBindings {
    map: BTreeMap<MonitorId, usize>,
}

impl MonitorBindings {
    pub fn new() -> Self { Self { map: BTreeMap::new() } }
    pub fn bind(&mut self, monitor: MonitorId, desk: usize) -> bool {
        if desk >= COUNT { return false; }
        self.map.insert(monitor, desk);
        true
    }
    pub fn unbind(&mut self, monitor: MonitorId) -> bool { self.map.remove(&monitor).is_some() }
    pub fn workspace_for(&self, monitor: MonitorId) -> Option<usize> { self.map.get(&monitor).copied() }
    pub fn monitors_on(&self, desk: usize) -> Vec<MonitorId> {
        self.map.iter().filter(|&(_, &d)| d == desk).map(|(&m, _)| m).collect()
    }
}

/// Live preview metadata for a single window inside a workspace thumbnail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowPreview {
    pub id: u64,
    pub title: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub focused: bool,
}

/// Live preview metadata for a workspace (for overview / pager rendering).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspacePreview {
    pub desk: usize,
    pub name: String,
    pub active: bool,
    pub monitors: Vec<MonitorId>,
    pub window_count: usize,
    pub windows: Vec<WindowPreview>,
}

/// Build live preview metadata for all `COUNT` workspaces.
pub fn build_previews<T>(
    desks: &Desks<T>,
    active: &[T],
    names: &[String; COUNT],
    bindings: &MonitorBindings,
    map_win: impl Fn(&T) -> WindowPreview,
) -> Vec<WorkspacePreview> {
    (0..COUNT).map(|d| {
        let slice = if d == desks.cur { active } else { &desks.stash[d] };
        let windows: Vec<WindowPreview> = slice.iter().map(&map_win).collect();
        WorkspacePreview {
            desk: d,
            name: clean_name(&names[d], d),
            active: d == desks.cur,
            monitors: bindings.monitors_on(d),
            window_count: windows.len(),
            windows,
        }
    }).collect()
}

/// One restorable window: which desktop, what it shows (`kind` + `arg`, e.g. "files" + a path) and where.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved { pub desk: usize, pub kind: String, pub arg: String, pub x: i32, pub y: i32, pub w: i32, pub h: i32 }

pub const MAX_NAME: usize = 24;
pub const MAX_SAVED: usize = 32;

pub fn default_names() -> [String; COUNT] { core::array::from_fn(|i| format!("Desktop {}", i + 1)) }

/// Printable, single-line, bounded desktop name (empty falls back to "Desktop N").
pub fn clean_name(s: &str, i: usize) -> String {
    let t: String = s.chars().filter(|c| !c.is_control()).take(MAX_NAME).collect();
    let t = t.trim(); if t.is_empty() { format!("Desktop {}", i + 1) } else { t.to_string() }
}

/// Text format (`/home/.hkos/desktops.conf`): `name <i> <text>` and `win <desk> <kind> <x> <y> <w> <h> [arg]`.
pub fn format_layout(names: &[String; COUNT], wins: &[Saved]) -> String {
    let mut o = String::from("# HKOS virtual desktops v1\n");
    for (i, n) in names.iter().enumerate() { o.push_str(&format!("name {} {}\n", i, clean_name(n, i))); }
    for w in wins.iter().take(MAX_SAVED) { o.push_str(&format!("win {} {} {} {} {} {} {}\n", w.desk, w.kind, w.x, w.y, w.w, w.h, w.arg.replace('\n', " "))); }
    o
}

/// Parse leniently: unknown or malformed lines are skipped, values are bounded.
pub fn parse_layout(t: &str) -> ([String; COUNT], Vec<Saved>) {
    let mut names = default_names(); let mut wins = Vec::new();
    for l in t.lines() {
        if let Some(r) = l.strip_prefix("name ") {
            if let Some((i, n)) = r.split_once(' ') { if let Ok(i) = i.parse::<usize>() { if i < COUNT { names[i] = clean_name(n, i); } } }
        } else if let Some(r) = l.strip_prefix("win ") {
            let mut p = r.splitn(7, ' ');
            let (Some(d), Some(k)) = (p.next().and_then(|v| v.parse::<usize>().ok()), p.next()) else { continue };
            let n: Vec<i32> = (0..4).filter_map(|_| p.next().and_then(|v| v.parse().ok())).collect();
            if d >= COUNT || n.len() != 4 || !matches!(k, "terminal" | "files" | "sysinfo" | "settings") || wins.len() >= MAX_SAVED { continue; }
            let (w, h) = (n[2].clamp(200, 8192), n[3].clamp(120, 8192));
            wins.push(Saved { desk: d, kind: k.to_string(), arg: p.next().unwrap_or("").trim().to_string(), x: n[0].clamp(-8192, 8192), y: n[1].clamp(0, 8192), w, h });
        }
    }
    (names, wins)
}

/// Window groups used by the goal organiser.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Group { Dev, Files, System, Other }
const GROUP_NAMES: [&str; 4] = ["Development", "Files", "System", "Other"];
const KEYWORDS: [(Group, &[&str]); 3] = [
    (Group::Dev, &["code", "coding", "program", "build", "debug", "develop", "dev", "terminal", "shell", "script", "compile", "test", "command", "rust"]),
    (Group::Files, &["write", "writing", "document", "documents", "doc", "docs", "read", "file", "files", "report", "notes", "edit", "organize", "organise", "photo", "photos", "study"]),
    (Group::System, &["install", "disk", "disks", "setup", "system", "settings", "configure", "hardware", "network", "partition", "update", "drive", "drives", "appearance", "theme"]),
];

/// Offline goal organiser: windows whose group (or title word) matches the goal go to desktop 1, named after the goal;
/// the rest are grouped by kind onto the following desktops. Returns the desktop per window and the new names.
pub fn plan(goal: &str, wins: &[(Group, &str)]) -> (Vec<usize>, [String; COUNT]) {
    let words: Vec<String> = goal.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1).map(|w| w.to_lowercase()).collect();
    let wanted: Vec<Group> = KEYWORDS.iter().filter(|(_, k)| words.iter().any(|w| k.contains(&w.as_str()))).map(|(g, _)| *g).collect();
    let matches = |g: Group, title: &str| wanted.contains(&g) || title.split(|c: char| !c.is_alphanumeric()).any(|t| t.len() > 2 && words.iter().any(|w| *w == t.to_lowercase()));
    let mut names = default_names(); names[0] = clean_name(goal, 0);
    let mut slot: [Option<usize>; 4] = [None; 4]; let mut next = 1;
    let mut out = Vec::new();
    for &(g, title) in wins {
        if matches(g, title) { out.push(0); continue; }
        let gi = g as usize;
        let d = match slot[gi] { Some(d) => d, None => { let d = next.min(COUNT - 1); if next < COUNT { names[d] = GROUP_NAMES[gi].to_string(); next += 1; } else { names[d] = "Other".to_string(); } slot[gi] = Some(d); d } };
        out.push(d);
    }
    (out, names)
}

/// Side-by-side tiling of `n` windows inside `w`x`h` (columns, at most 3 per row).
pub fn tile(n: usize, w: i32, h: i32) -> Vec<(i32, i32, i32, i32)> {
    if n == 0 { return Vec::new(); }
    let cols = n.min(3) as i32; let rows = ((n + 2) / 3) as i32; let (cw, rh) = (w / cols, h / rows);
    (0..n as i32).map(|i| ((i % cols) * cw, (i / cols) * rh, cw, rh)).collect()
}

/// Window snap zones for keyboard/drag snapping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapZone { Left, Right, TopLeft, TopRight, BottomLeft, BottomRight, Maximize }

/// Compute (x, y, w, h) for a snap zone inside a work area of `work_w` x `work_h`.
pub fn snap_rect(zone: SnapZone, work_w: i32, work_h: i32) -> (i32, i32, i32, i32) {
    let w = work_w.max(200);
    let h = work_h.max(120);
    let hw = w / 2;
    let hh = h / 2;
    match zone {
        SnapZone::Left => (0, 0, hw, h),
        SnapZone::Right => (hw, 0, w - hw, h),
        SnapZone::TopLeft => (0, 0, hw, hh),
        SnapZone::TopRight => (hw, 0, w - hw, hh),
        SnapZone::BottomLeft => (0, hh, hw, h - hh),
        SnapZone::BottomRight => (hw, hh, w - hw, h - hh),
        SnapZone::Maximize => (0, 0, w, h),
    }
}

/// Built-in workspace templates ("coding", "files", "system").
pub fn template_layout(name: &str, work_w: i32, work_h: i32) -> Vec<Saved> {
    let (lx, ly, lw, lh) = snap_rect(SnapZone::Left, work_w, work_h);
    let (rx, ry, rw, rh) = snap_rect(SnapZone::Right, work_w, work_h);
    match name {
        "coding" => alloc::vec![
            Saved { desk: 0, kind: "terminal".into(), arg: String::new(), x: lx, y: ly, w: lw, h: lh },
            Saved { desk: 0, kind: "files".into(), arg: "/home".into(), x: rx, y: ry, w: rw, h: rh },
        ],
        "files" => alloc::vec![
            Saved { desk: 0, kind: "files".into(), arg: "/home".into(), x: lx, y: ly, w: lw, h: lh },
            Saved { desk: 0, kind: "files".into(), arg: "/".into(), x: rx, y: ry, w: rw, h: rh },
        ],
        "system" => alloc::vec![
            Saved { desk: 0, kind: "sysinfo".into(), arg: String::new(), x: lx, y: ly, w: lw, h: lh },
            Saved { desk: 0, kind: "settings".into(), arg: String::new(), x: rx, y: ry, w: rw, h: rh },
        ],
        _ => Vec::new(),
    }
}

/// Per-monitor wallpaper metadata persisted/managed alongside workspace monitor bindings (HKUX-02-09).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorWallpaperMeta {
    pub monitor: MonitorId,
    pub fit: WallpaperFit,
    pub media: WallpaperMedia,
    pub slideshow_interval_ms: u64,
    pub animated_enabled: bool,
}

impl MonitorWallpaperMeta {
    pub fn static_default(monitor: MonitorId) -> Self {
        Self {
            monitor,
            fit: WallpaperFit::Fill,
            media: WallpaperMedia::StaticDefault,
            slideshow_interval_ms: 0,
            animated_enabled: false,
        }
    }

    pub fn into_monitor_wallpaper(&self) -> MonitorWallpaper {
        let mut cfg = MonitorWallpaper::static_default(self.monitor.0 as u32);
        cfg.fit = self.fit;
        cfg.media = self.media.clone();
        cfg.slideshow_interval_ms = self.slideshow_interval_ms;
        cfg.animated_enabled = self.animated_enabled;
        cfg
    }
}

/// Registry of per-monitor wallpaper metadata synced with `WallpaperPolicy`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MonitorWallpaperBindings {
    map: BTreeMap<MonitorId, MonitorWallpaperMeta>,
}

impl MonitorWallpaperBindings {
    pub fn new() -> Self { Self { map: BTreeMap::new() } }

    pub fn set(&mut self, meta: MonitorWallpaperMeta) {
        self.map.insert(meta.monitor, meta);
    }

    pub fn get(&self, monitor: MonitorId) -> Option<&MonitorWallpaperMeta> {
        self.map.get(&monitor)
    }

    pub fn remove(&mut self, monitor: MonitorId) -> bool {
        self.map.remove(&monitor).is_some()
    }

    pub fn apply_to_policy(&self, policy: &mut WallpaperPolicy) {
        for meta in self.map.values() {
            policy.assign_monitor(meta.into_monitor_wallpaper());
        }
    }
}

/// Window metadata used to schedule throttled live thumbnail capture across workspaces (HKUX-02-08).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkspaceThumbnailTarget {
    pub surface_id: u32,
    pub focused: bool,
    pub protected: bool,
    pub privacy_opt_out: bool,
}

/// Synchronize all active and stashed workspace windows into a `ThumbnailPool`,
/// assigning `Active`/`Inactive` on the current workspace and `Offscreen` on inactive workspaces.
pub fn sync_workspace_thumbnails<T>(
    desks: &Desks<T>,
    active: &[T],
    pool: &mut ThumbnailPool,
    now_ms: u64,
    map_target: impl Fn(&T) -> WorkspaceThumbnailTarget,
) -> usize {
    let mut synced = 0usize;
    for d in 0..COUNT {
        let slice = if d == desks.cur { active } else { &desks.stash[d] };
        let is_active_desk = d == desks.cur;
        for item in slice {
            let t = map_target(item);
            let privacy = if t.protected {
                ThumbnailPrivacy::Protected
            } else if t.privacy_opt_out {
                ThumbnailPrivacy::OptOut
            } else {
                ThumbnailPrivacy::Allowed
            };
            let visibility = if !is_active_desk {
                ThumbnailVisibility::Offscreen
            } else if t.focused {
                ThumbnailVisibility::Active
            } else {
                ThumbnailVisibility::Inactive
            };
            if pool.get(t.surface_id).is_none() {
                if pool.register(t.surface_id, privacy, visibility, now_ms).is_ok() {
                    synced += 1;
                }
            } else {
                let _ = pool.set_privacy(t.surface_id, privacy);
                let _ = pool.set_visibility(t.surface_id, visibility);
                synced += 1;
            }
        }
    }
    synced
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    #[test]
    fn switching_keeps_each_desktops_windows() {
        let mut d = Desks::new(); let mut a = vec![1, 2];
        assert!(d.switch(&mut a, 1)); assert!(a.is_empty()); a.push(7);
        assert!(d.switch(&mut a, 0)); assert_eq!(a, vec![1, 2]);
        assert!(d.switch(&mut a, 1)); assert_eq!(a, vec![7]);
        assert!(!d.switch(&mut a, 1)); assert!(!d.switch(&mut a, COUNT));
        assert_eq!(d.count(&a, 0), 2); assert_eq!(d.count(&a, 1), 1);
    }
    #[test]
    fn moving_a_window_takes_it_to_the_other_desktop() {
        let mut d = Desks::new(); let mut a = vec![1, 2, 3];
        assert!(d.move_to(&mut a, 2, 3)); assert_eq!(a, vec![1, 2]);
        assert_eq!(d.find(|w| *w == 3), Some(3));
        assert!(!d.move_to(&mut a, 0, 0)); assert!(!d.move_to(&mut a, 9, 1));
        d.switch(&mut a, 3); assert_eq!(a, vec![3]);
    }

    #[test]
    fn moving_between_inactive_desktops() {
        let mut d = Desks::new(); let mut a = vec![1];
        d.stash[2].push(5);
        assert!(d.move_between(&mut a, 2, 0, 3)); assert_eq!(d.find(|w| *w == 5), Some(3));
        assert!(d.move_between(&mut a, 3, 0, 0)); assert_eq!(a, vec![1, 5]);
        assert!(!d.move_between(&mut a, 1, 0, 2));
    }
    #[test]
    fn layout_round_trips_names_and_windows() {
        let mut names = default_names(); names[1] = "Work".into();
        let wins = vec![Saved { desk: 1, kind: "files".into(), arg: "/home/user/My Docs".into(), x: 10, y: 20, w: 500, h: 400 }];
        let (n, w) = parse_layout(&format_layout(&names, &wins));
        assert_eq!(n[1], "Work"); assert_eq!(n[0], "Desktop 1"); assert_eq!(w, wins);
    }
    #[test]
    fn layout_parser_rejects_bad_lines() {
        let (n, w) = parse_layout("name 9 X\nname 2 \x07\nwin 7 files 0 0 1 1\nwin 0 evil 0 0 300 300\nwin 0 terminal a b c d\nwin 0 terminal 1 2 3 4");
        assert_eq!(n[2], "Desktop 3"); assert_eq!(w.len(), 1); assert_eq!((w[0].w, w[0].h), (200, 120));
    }
    #[test]
    fn goal_puts_matching_windows_on_first_desktop() {
        let wins = [(Group::Dev, "Kinetic Terminal"), (Group::Files, "Files - /home/user/Documents"), (Group::System, "Settings")];
        let (d, names) = plan("write my report", &wins);
        assert_eq!(d, vec![1, 0, 2]); assert_eq!(names[0], "write my report"); assert_eq!(names[1], "Development"); assert_eq!(names[2], "System");
        let (d, _) = plan("debug the installer settings", &wins);
        assert_eq!(d, vec![0, 1, 0]);
        assert_eq!(tile(2, 1000, 600), vec![(0, 0, 500, 600), (500, 0, 500, 600)]);
    }
    #[test]
    fn snap_zones_and_templates_fit_work_area() {
        assert_eq!(snap_rect(SnapZone::Left, 1024, 720), (0, 0, 512, 720));
        assert_eq!(snap_rect(SnapZone::Right, 1025, 720), (512, 0, 513, 720));
        assert_eq!(snap_rect(SnapZone::BottomRight, 1000, 600), (500, 300, 500, 300));
        assert_eq!(snap_rect(SnapZone::Maximize, 100, 50), (0, 0, 200, 120));
        let coding = template_layout("coding", 1024, 720);
        assert_eq!(coding.len(), 2);
        assert_eq!(coding[0].kind, "terminal");
        assert_eq!(coding[1].kind, "files");
        assert!(template_layout("unknown", 1024, 720).is_empty());
    }
    #[test]
    fn monitor_bindings_move_by_and_live_previews() {
        let mut bindings = MonitorBindings::new();
        assert!(bindings.bind(MonitorId(0), 0));
        assert!(bindings.bind(MonitorId(1), 2));
        assert!(bindings.bind(MonitorId(2), 0));
        assert!(!bindings.bind(MonitorId(3), COUNT));
        assert_eq!(bindings.workspace_for(MonitorId(1)), Some(2));
        assert_eq!(bindings.monitors_on(0), vec![MonitorId(0), MonitorId(2)]);
        assert!(bindings.unbind(MonitorId(2)));
        assert_eq!(bindings.monitors_on(0), vec![MonitorId(0)]);

        let mut d = Desks::new();
        let mut active = vec![(10u64, "Term"), (20u64, "Files")];
        assert!(d.move_by(&mut active, 0, 2, |w| w.0 == 20));
        assert_eq!(active, vec![(10, "Term")]);
        assert!(!d.move_by(&mut active, 0, 2, |w| w.0 == 99));
        assert!(d.move_by(&mut active, 2, 1, |w| w.0 == 20));

        let names = default_names();
        let previews = build_previews(&d, &active, &names, &bindings, |&(id, title)| WindowPreview {
            id, title: title.into(), x: 0, y: 0, w: 400, h: 300, focused: id == 10,
        });
        assert_eq!(previews.len(), COUNT);
        assert!(previews[0].active);
        assert_eq!(previews[0].monitors, vec![MonitorId(0)]);
        assert_eq!(previews[0].window_count, 1);
        assert_eq!(previews[0].windows[0].id, 10);
        assert_eq!(previews[1].window_count, 1);
        assert_eq!(previews[1].windows[0].id, 20);
        assert_eq!(previews[2].monitors, vec![MonitorId(1)]);
    }

    #[test]
    fn workspace_thumbnail_throttling_and_per_monitor_wallpapers() {
        use crate::compositor::{AmbientConditions, ThumbnailContent, ThumbnailPoolConfig};

        let mut d = Desks::new();
        // (surface_id, focused, protected, opt_out)
        let mut active = vec![(1u32, true, false, false), (2u32, false, true, false)];
        d.stash[1].push((3u32, false, false, false));

        let mut pool = ThumbnailPool::new(ThumbnailPoolConfig::default_bounded());
        let synced = sync_workspace_thumbnails(&d, &active, &mut pool, 0, |&(sid, f, p, o)| {
            WorkspaceThumbnailTarget { surface_id: sid, focused: f, protected: p, privacy_opt_out: o }
        });
        assert_eq!(synced, 3);
        assert!(matches!(pool.get(2), Some(ThumbnailContent::ProtectedPlaceholder(_))));
        assert!(pool.needs_capture(1, 10));
        assert!(!pool.needs_capture(2, 10));
        assert!(pool.needs_capture(3, 10));

        pool.submit_capture(1, 4, 4, vec![1; 16], 10).unwrap();
        pool.submit_capture(3, 4, 4, vec![3; 16], 10).unwrap();
        pool.mark_dirty(1);
        pool.mark_dirty(3);
        // Active window (1) refreshes at 100ms, stashed workspace window (3) throttled to 5000ms
        assert!(pool.needs_capture(1, 120));
        assert!(!pool.needs_capture(3, 1_000));
        assert!(pool.needs_capture(3, 5_010));

        // Switching to desk 1 promotes window 3 to Inactive and demotes window 1 to Offscreen
        assert!(d.switch(&mut active, 1));
        sync_workspace_thumbnails(&d, &active, &mut pool, 5_010, |&(sid, f, p, o)| {
            WorkspaceThumbnailTarget { surface_id: sid, focused: f, protected: p, privacy_opt_out: o }
        });
        assert!(!pool.needs_capture(1, 2_000)); // now offscreen
        assert!(pool.needs_capture(3, 5_010));

        // Per-monitor wallpaper bindings apply cleanly to WallpaperPolicy
        let mut wmap = MonitorWallpaperBindings::new();
        let mut m0 = MonitorWallpaperMeta::static_default(MonitorId(0));
        m0.fit = WallpaperFit::Fit;
        m0.media = WallpaperMedia::Animated { asset_id: 7, target_fps: 30 };
        m0.animated_enabled = true;
        wmap.set(m0);
        let mut pol = WallpaperPolicy::default_static();
        wmap.apply_to_policy(&mut pol);
        let plan = pol.evaluate_frame(0, 1920, 1080, 1280, 800, AmbientConditions::default());
        assert!(plan.should_render && plan.animate_tick);
        assert!(wmap.remove(MonitorId(0)));
        assert!(wmap.get(MonitorId(0)).is_none());
    }
}
