// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Live M07 Smart Explorer & Desktop Time Machine (`F9`) + M08 default-off `ExperimentalFlags`.
use super::brand::{self, IconId};
use super::fb::Canvas;
use super::gallery::GalleryHost;
use super::kit::{self, State};
use super::text::{self as tx, Face};
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use hkos_kernel::clipboard::CanonicalFormat;
use hkos_kernel::keymap::{Key, KeyEvent};
use hkos_kernel::smart_index::{
    ClipboardHistory, DesktopTimeMachine, FileGraph, FileVersionTimeline, IndexBudget,
    IndexRecord, LocalIndex, OrganizerAndDedup, SearchFilter, SearchHit, SmartFolderStore,
};
use hkos_kernel::spatial_desk::ExperimentalFlags;
use hkos_kernel::theme::Colors;
use hkos_kernel::wm_registry::{SessionId, SwitcherModel, WindowAbi, WindowRegistry};

pub struct SmartHost {
    pub tab: usize, // 0=Search, 1=SmartFolders/Dedup, 2=Timeline/Clipboard, 3=TimeMachine
    pub query: String,
    pub index: LocalIndex,
    pub folders: SmartFolderStore,
    pub docs_folder_id: u64,
    pub graph: FileGraph,
    pub timeline: FileVersionTimeline,
    pub clip_history: ClipboardHistory,
    pub time_machine: DesktopTimeMachine,
    pub captured_checkpoints: Vec<(u64, String, usize)>,
    pub experimental: ExperimentalFlags,
    pub last_hits: Vec<SearchHit>,
    pub status: String,
    indexed_once: bool,
}

impl SmartHost {
    pub fn new() -> Self {
        let index = LocalIndex::new(1000, IndexBudget::default());
        let mut folders = SmartFolderStore::new();
        let docs_folder_id = folders.create("Documents (.txt/.md)", SearchFilter { file_type: Some(String::from("txt")), ..SearchFilter::default() }, true);
        let mut clip_history = ClipboardHistory::new(1000, 64 * 1024, 3_600_000);
        let _ = clip_history.record(1000, CanonicalFormat::Utf8Text, WindowAbi::Native, b"HKOS Smart Clipboard ready", false, 1);
        Self {
            tab: 0,
            query: String::new(),
            index,
            folders,
            docs_folder_id,
            graph: FileGraph::new(),
            timeline: FileVersionTimeline::new(),
            clip_history,
            time_machine: DesktopTimeMachine::new(),
            captured_checkpoints: Vec::new(),
            experimental: ExperimentalFlags::all_off(),
            last_hits: Vec::new(),
            status: String::from("Offline local index (zero cloud) | Tab: Section | C: Checkpoint"),
            indexed_once: false,
        }
    }

    pub fn refresh_from_vfs(&mut self, uid: u32, home: &str) {
        self.index = LocalIndex::new(uid, IndexBudget::default());
        self.index.add_exclusion("/home/.hkos");
        let mut doc_id = 1u64;
        for dir in [home, &format!("{}/Documents", home), &format!("{}/Pictures", home)] {
            if let Ok(entries) = crate::fs::list_as(dir, uid, uid) {
                for (name, is_dir, sz) in entries.into_iter().take(32) {
                    if is_dir || name.starts_with('.') { continue; }
                    let full = format!("{}/{}", dir.trim_end_matches('/'), name);
                    let bytes = crate::fs::read_all(&full).unwrap_or_default();
                    let excerpt: String = String::from_utf8_lossy(&bytes[..bytes.len().min(160)]).into_owned();
                    let sha = hkos_kernel::crypto::sha256(&bytes);
                    let ftype = name.rsplit('.').next().unwrap_or("bin").to_ascii_lowercase();
                    let rec = IndexRecord {
                        doc_id, owner_uid: uid, path: full.clone(), file_type: ftype,
                        modified_secs: crate::time::uptime_ms() / 1000, size_bytes: sz as u64,
                        sha256: sha, mounted: true, text_excerpt: excerpt, local_embedding: None,
                    };
                    if self.index.ingest(rec).is_ok() {
                        self.timeline.enable_tracking(&full);
                        let _ = self.timeline.record_version(&full, crate::time::uptime_ms() / 1000, sha, bytes[..bytes.len().min(512)].to_vec());
                        doc_id += 1;
                    }
                }
            }
        }
        self.indexed_once = true;
        self.run_search(uid);
        crate::kprintln!("HKOS_SMART_INDEX_OK docs={} bytes={}", self.index.doc_count(), self.index.used_bytes());
    }

    pub fn run_search(&mut self, uid: u32) {
        let filter = SearchFilter { query: self.query.clone(), ..SearchFilter::default() };
        self.last_hits = self.index.hybrid_search(uid, &filter, |_id, p| crate::fs::lookup(p).is_ok()).unwrap_or_default();
    }

    pub fn capture_checkpoint(&mut self, reg: &WindowRegistry) {
        let now_s = crate::time::uptime_ms() / 1000;
        let label = format!("Checkpoint @ {}s", now_s);
        let id = self.time_machine.capture_checkpoint(reg, SessionId(1), &label, now_s, &BTreeMap::new());
        let wcnt = SwitcherModel::build(reg, SessionId(1), None, "").entries.len();
        self.captured_checkpoints.push((id, label.clone(), wcnt));
        self.status = format!("Captured Time Machine #{} ({} windows; foreign RAM restore unsupported)", id, wcnt);
        crate::kprintln!("HKOS_TIMEMACHINE_CHECKPOINT id={} windows={} label=\"{}\"", id, wcnt, label);
    }

    pub fn on_click(&mut self, mx: i32, my: i32, x: i32, y: i32, w: i32, reg: &WindowRegistry) {
        let tw = (w - 32 - 18) / 4;
        if my >= y + 58 && my < y + 86 {
            for i in 0..4 {
                let bx = x + 16 + i as i32 * (tw + 6);
                if mx >= bx && mx < bx + tw {
                    self.tab = i;
                    return;
                }
            }
        }
        if self.tab == 3 && my >= y + 96 && my < y + 132 {
            self.capture_checkpoint(reg);
        }
    }

    pub fn on_key(&mut self, ev: KeyEvent, uid: u32, home: &str, reg: &WindowRegistry) {
        if !self.indexed_once { self.refresh_from_vfs(uid, home); }
        match ev.key {
            Key::Tab => self.tab = (self.tab + 1) % 4,
            Key::F(5) => self.refresh_from_vfs(uid, home),
            Key::Char(b'c' | b'C') if self.tab == 3 => self.capture_checkpoint(reg),
            Key::Backspace if self.tab == 0 => { self.query.pop(); self.run_search(uid); }
            Key::Escape => { self.query.clear(); self.run_search(uid); }
            Key::Char(c) if self.tab == 0 && (0x20..0x7f).contains(&c) && self.query.len() < 40 => {
                self.query.push(c as char);
                self.run_search(uid);
            }
            _ => {}
        }
    }

    pub fn draw(&mut self, c: &mut Canvas, pal: Colors, x: i32, y: i32, w: i32, h: i32, uid: u32, home: &str) {
        if !self.indexed_once { self.refresh_from_vfs(uid, home); }
        c.fill(x, y, w, h, pal.surface);
        let ipal = GalleryHost::icon_palette(pal);
        brand::draw_icon(c, IconId::Search, 20, x + 16, y + 12, &ipal);
        tx::draw(c, x + 44, y + 10, "Smart Explorer & Time Machine", Face::Semibold, 19, pal.text);
        let stats = format!("Offline Index: {} docs ({} B) | M08 Spatial: {}", self.index.doc_count(), self.index.used_bytes(), if self.experimental.infinite_canvas { "Opt-In ON" } else { "OFF" });
        tx::draw_fit(c, x + 16, y + 36, &stats, Face::Regular, 12, pal.text2, w - 32);

        let tabs = ["Hybrid Search", "Smart Folders & Dedup", "Timeline & Clipboard", "Time Machine"];
        let tw = (w - 32 - 18) / 4;
        for (i, t) in tabs.iter().enumerate() {
            kit::themed_button(c, pal, x + 16 + i as i32 * (tw + 6), y + 58, tw, 28, t, if i == self.tab { State::Selected } else { State::Normal });
        }
        let by = y + 96;
        let bh = (h - 134).max(80);
        c.fill_rounded(x + 16, by, w - 32, bh, [12; 4], pal.control_bg(), 235);
        c.stroke_rounded(x + 16, by, w - 32, bh, 12, 1, pal.border(false), 210);
        match self.tab {
            0 => {
                c.fill_rounded(x + 26, by + 10, w - 52, 28, [8; 4], pal.surface, 245);
                c.stroke_rounded(x + 26, by + 10, w - 52, 28, 8, 1, pal.accent, 230);
                let q = if self.query.is_empty() { "Type to search indexed local files (Exact vs Inferred provenance)\u{2026}" } else { &self.query };
                tx::draw_fit(c, x + 36, by + 16, q, Face::Regular, 12, if self.query.is_empty() { pal.text2 } else { pal.text }, w - 72);
                for (i, hit) in self.last_hits.iter().take(((bh - 48) / 34).max(1) as usize).enumerate() {
                    let hy = by + 46 + i as i32 * 34;
                    brand::draw_icon(c, IconId::FileText, 16, x + 28, hy + 4, &ipal);
                    tx::draw_fit(c, x + 50, hy, &hit.path, Face::Semibold, 12, pal.text, w - 210);
                    tx::draw_fit(c, x + 50, hy + 16, &hit.snippet, Face::Regular, 11, pal.text2, w - 110);
                    let prov = format!("{:?} ({})", hit.provenance, hit.score_permille);
                    let pw = tx::measure(&prov, Face::Regular, 11);
                    tx::draw(c, x + w - 28 - pw, hy + 2, &prov, Face::Regular, 11, pal.accent);
                }
            }
            1 => {
                let items = self.folders.evaluate(self.docs_folder_id, &mut self.index, uid, |_id, p| crate::fs::lookup(p).is_ok()).unwrap_or_default();
                let dupes = OrganizerAndDedup::find_exact_duplicates(&self.index, uid).unwrap_or_default();
                tx::draw(c, x + 28, by + 12, &format!("Virtual Smart Folder 'Documents': {} items (deleting view never deletes sources)", items.len()), Face::Semibold, 12, pal.accent);
                for (i, it) in items.iter().take(4).enumerate() {
                    tx::draw_fit(c, x + 32, by + 36 + i as i32 * 24, &format!("- {}  ({:?})", it.path, it.provenance), Face::Regular, 12, pal.text, w - 64);
                }
                tx::draw(c, x + 28, by + 144, &format!("Exact SHA-256 Duplicate Groups: {} (dry-run only; similarity matches never auto-deleted)", dupes.len()), Face::Semibold, 12, pal.warning);
            }
            2 => {
                let clips = self.clip_history.search(uid, "", crate::time::uptime_ms()).unwrap_or_default();
                tx::draw(c, x + 28, by + 12, &format!("Universal Clipboard History ({} items, sensitive excluded) & Version Timeline", clips.len()), Face::Semibold, 12, pal.accent);
                for (i, it) in clips.iter().take(4).enumerate() {
                    let s = String::from_utf8_lossy(&it.payload);
                    tx::draw_fit(c, x + 32, by + 36 + i as i32 * 24, &format!("#{} [{:?}]: {}", it.id, it.abi, s), Face::Regular, 12, pal.text, w - 64);
                }
                tx::draw_fit(c, x + 28, by + 144, "Opt-in File Version Timeline tracks indexed document edits (untracked files report no history).", Face::Regular, 12, pal.text2, w - 56);
            }
            _ => {
                tx::draw(c, x + 28, by + 12, &format!("Desktop Time Machine ({} checkpoints) - Press C or click here to capture", self.captured_checkpoints.len()), Face::Semibold, 12, pal.accent);
                for (i, (cid, lbl, wcnt)) in self.captured_checkpoints.iter().rev().take(5).enumerate() {
                    tx::draw_fit(c, x + 32, by + 38 + i as i32 * 28, &format!("#{} {} - {} windows mapped", cid, lbl, wcnt), Face::Regular, 13, pal.text, w - 64);
                }
                tx::draw_fit(c, x + 28, by + bh - 30, "Honest boundary: restores window layout & document refs; foreign process RAM restore unsupported.", Face::Regular, 11, pal.text2, w - 56);
            }
        }
        tx::draw_fit(c, x + 16, y + h - 26, &self.status, Face::Regular, 12, pal.text2, w - 32);
    }
}
