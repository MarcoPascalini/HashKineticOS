// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Live M07 Smart Explorer & Desktop Time Machine (`F9`, HKUX-07-01..10) + M08 default-off `ExperimentalFlags`.
use super::brand::{self, IconId};
use super::fb::Canvas;
use super::gallery::GalleryHost;
use super::kit::{self, State};
use super::text::{self as tx, Face};
use alloc::{collections::BTreeMap, format, string::String, vec, vec::Vec};
use hkos_kernel::clipboard::CanonicalFormat;
use hkos_kernel::keymap::{Key, KeyEvent};
use hkos_kernel::smart_index::{
    CheckpointRestorePlan, ClipboardHistory, DesktopTimeMachine, FileEdge, FileGraph,
    FileVersionTimeline, IndexBudget, IndexRecord, LocalIndex, OrganizePlan, OrganizerAndDedup,
    ProposedWindowGroup, RelationKind, SearchFilter, SearchHit, SemanticGroupRule,
    SemanticWorkspace, SmartFolderStore, WindowRecall, WindowRecallHit,
};
use hkos_kernel::spatial_desk::ExperimentalFlags;
use hkos_kernel::theme::Colors;
use hkos_kernel::wm_registry::{DisplayId, DisplayWorkArea, LogicalRect, SessionId, SwitcherModel, WindowAbi, WindowRegistry};

const TYPE_FILTERS: [Option<&str>; 5] = [None, Some("txt"), Some("md"), Some("rs"), Some("png")];
const SIZE_FILTERS: [(Option<u64>, &str); 3] = [(None, "Size:Any"), (Some(1024), "Size:>1KB"), (Some(10240), "Size:>10KB")];
const EXTRA_EXCLUSIONS: [&str; 3] = ["/tmp", "/var/cache", "/home/user/Downloads"];

pub struct SmartHost {
    pub tab: usize, // 0=Search, 1=Folders/Org, 2=Graph/Versions, 3=Clipboard, 4=Workspaces/TimeMachine
    pub query: String,
    pub type_idx: usize,
    pub size_idx: usize,
    pub recent_only: bool,
    pub excl_idx: usize,
    pub selected_hit: usize,
    pub selected_folder: usize,
    pub selected_edge: usize,
    pub selected_version_file: usize,
    pub selected_clip: usize,
    pub selected_checkpoint: usize,
    pub index: LocalIndex,
    pub folders: SmartFolderStore,
    pub docs_folder_id: u64,
    pub graph: FileGraph,
    pub timeline: FileVersionTimeline,
    pub clip_history: ClipboardHistory,
    pub time_machine: DesktopTimeMachine,
    pub captured_checkpoints: Vec<(u64, String, usize)>,
    pub org_plan: Option<OrganizePlan>,
    pub proposed_groups: Vec<ProposedWindowGroup>,
    pub recall_hits: Vec<WindowRecallHit>,
    pub restore_preview: Option<CheckpointRestorePlan>,
    pub pending_open_path: Option<String>,
    pub pending_paste: Option<String>,
    pub pending_focus_title: Option<String>,
    pub pending_restore_rects: Vec<(String, i32, i32, i32, i32)>,
    pub experimental: ExperimentalFlags,
    pub last_hits: Vec<SearchHit>,
    pub status: String,
    indexed_once: bool,
    next_plan_id: u64,
}

impl SmartHost {
    pub fn new() -> Self {
        let mut index = LocalIndex::new(1000, IndexBudget::default());
        index.add_exclusion("/home/.hkos");
        let mut folders = SmartFolderStore::new();
        let docs_folder_id = folders.create(
            "Documents (.txt)",
            SearchFilter { file_type: Some(String::from("txt")), ..SearchFilter::default() },
            true,
        );
        let _ = folders.create(
            "Pictures (.png/.ppm)",
            SearchFilter { file_type: Some(String::from("png")), ..SearchFilter::default() },
            true,
        );
        let mut clip_history = ClipboardHistory::new(1000, 64 * 1024, 3_600_000);
        let _ = clip_history.record(1000, CanonicalFormat::Utf8Text, WindowAbi::Native, b"HKOS Smart Clipboard ready", false, 1);
        Self {
            tab: 0,
            query: String::new(),
            type_idx: 0,
            size_idx: 0,
            recent_only: false,
            excl_idx: 0,
            selected_hit: 0,
            selected_folder: 0,
            selected_edge: 0,
            selected_version_file: 0,
            selected_clip: 0,
            selected_checkpoint: 0,
            index,
            folders,
            docs_folder_id,
            graph: FileGraph::new(),
            timeline: FileVersionTimeline::new(),
            clip_history,
            time_machine: DesktopTimeMachine::new(),
            captured_checkpoints: Vec::new(),
            org_plan: None,
            proposed_groups: Vec::new(),
            recall_hits: Vec::new(),
            restore_preview: None,
            pending_open_path: None,
            pending_paste: None,
            pending_focus_title: None,
            pending_restore_rects: Vec::new(),
            experimental: ExperimentalFlags::all_off(),
            last_hits: Vec::new(),
            status: String::from("Offline local index (zero cloud) | Tab: Section | Enter: Open | F5: Reindex"),
            indexed_once: false,
            next_plan_id: 1,
        }
    }

    pub fn record_clipboard(&mut self, uid: u32, text: &str, abi: WindowAbi, sensitive: bool) {
        if self.clip_history.active_uid() != uid {
            let _ = self.clip_history.on_user_switch(uid);
        }
        let now = crate::time::uptime_ms().max(1);
        match self.clip_history.record(uid, CanonicalFormat::Utf8Text, abi, text.as_bytes(), sensitive, now) {
            Ok(_) => {}
            Err(_) if sensitive => {
                self.status = String::from("Clipboard: sensitive/password item excluded from history");
            }
            Err(_) => {}
        }
    }

    pub fn take_pending_open(&mut self) -> Option<String> { self.pending_open_path.take() }
    pub fn take_pending_paste(&mut self) -> Option<String> { self.pending_paste.take() }
    pub fn take_pending_focus(&mut self) -> Option<String> { self.pending_focus_title.take() }
    pub fn take_pending_restore_rects(&mut self) -> Vec<(String, i32, i32, i32, i32)> {
        core::mem::take(&mut self.pending_restore_rects)
    }

    pub fn refresh_from_vfs(&mut self, uid: u32, home: &str) {
        let kept_exclusions: Vec<String> = self.index.exclusions().to_vec();
        let was_paused = self.index.is_paused();
        self.index = LocalIndex::new(uid, IndexBudget::default());
        self.index.add_exclusion("/home/.hkos");
        for ex in kept_exclusions {
            self.index.add_exclusion(&ex);
        }
        if was_paused { self.index.pause(); }
        self.graph.clear();
        let mut doc_id = 1u64;
        let mut by_dir: BTreeMap<String, Vec<u64>> = BTreeMap::new();
        for dir in [home, &format!("{}/Documents", home), &format!("{}/Pictures", home)] {
            if let Ok(entries) = crate::fs::list_as(dir, uid, uid) {
                for (name, is_dir, sz) in entries.into_iter().take(32) {
                    if is_dir || name.starts_with('.') { continue; }
                    let full = format!("{}/{}", dir.trim_end_matches('/'), name);
                    let bytes = crate::fs::read_all(&full).unwrap_or_default();
                    let excerpt: String = String::from_utf8_lossy(&bytes[..bytes.len().min(160)]).into_owned();
                    let sha = hkos_kernel::crypto::sha256(&bytes);
                    let ftype = name.rsplit('.').next().unwrap_or("bin").to_ascii_lowercase();
                    let now_s = crate::time::uptime_ms() / 1000;
                    let rec = IndexRecord {
                        doc_id, owner_uid: uid, path: full.clone(), file_type: ftype,
                        modified_secs: now_s, size_bytes: sz as u64,
                        sha256: sha, mounted: true, text_excerpt: excerpt, local_embedding: None,
                    };
                    if self.index.ingest(rec).is_ok() {
                        self.timeline.enable_tracking(&full);
                        let _ = self.timeline.record_version(&full, now_s, sha, bytes[..bytes.len().min(512)].to_vec());
                        by_dir.entry(String::from(dir)).or_default().push(doc_id);
                        doc_id += 1;
                    }
                }
            }
        }
        // Populate bounded FileGraph (HKUX-07-05) with explicit same-project edges.
        for (dir, ids) in &by_dir {
            for pair in ids.windows(2) {
                let _ = self.graph.add_edge(FileEdge {
                    from_doc: pair[0],
                    to_doc: pair[1],
                    kind: RelationKind::SameProject,
                    inferred: false,
                    evidence: format!("Explicit co-located in {}", dir),
                });
            }
        }
        self.indexed_once = true;
        self.run_search(uid);
        crate::kprintln!("HKOS_SMART_INDEX_OK docs={} bytes={} edges={}", self.index.doc_count(), self.index.used_bytes(), self.graph.edge_count());
    }

    pub fn run_search(&mut self, uid: u32) {
        let now_s = crate::time::uptime_ms() / 1000;
        let filter = SearchFilter {
            query: self.query.clone(),
            file_type: TYPE_FILTERS[self.type_idx].map(String::from),
            min_modified_secs: if self.recent_only { Some(now_s.saturating_sub(3600)) } else { None },
            ..SearchFilter::default()
        };
        let mut hits = self.index.hybrid_search(uid, &filter, |_id, p| crate::fs::lookup(p).is_ok()).unwrap_or_default();
        if let Some(min_sz) = SIZE_FILTERS[self.size_idx].0 {
            hits.retain(|h| self.index.get_doc(h.doc_id).is_some_and(|d| d.size_bytes >= min_sz));
        }
        self.last_hits = hits;
        if self.selected_hit >= self.last_hits.len() {
            self.selected_hit = self.last_hits.len().saturating_sub(1);
        }
    }

    fn default_group_rules() -> Vec<SemanticGroupRule> {
        vec![
            SemanticGroupRule {
                name: String::from("System & Files"),
                app_id_prefixes: vec![String::from("hkos.explorer"), String::from("hkos.smart"), String::from("hkos.settings")],
                title_keywords: vec![String::from("explorer"), String::from("settings"), String::from("files")],
            },
            SemanticGroupRule {
                name: String::from("Dev & Terminal"),
                app_id_prefixes: vec![String::from("hkos.terminal"), String::from("win32."), String::from("wayland.")],
                title_keywords: vec![String::from("terminal"), String::from("win32"), String::from("wayland")],
            },
        ]
    }

    pub fn refresh_workspace_tools(&mut self, reg: &WindowRegistry) {
        self.proposed_groups = SemanticWorkspace::propose_groups(reg, SessionId(1), &Self::default_group_rules());
        self.recall_hits = WindowRecall::search(reg, SessionId(1), &self.query, &BTreeMap::new(), &[]);
    }

    pub fn capture_checkpoint(&mut self, reg: &WindowRegistry) {
        let now_s = crate::time::uptime_ms() / 1000;
        let label = format!("Checkpoint @ {}s", now_s);
        let id = self.time_machine.capture_checkpoint(reg, SessionId(1), &label, now_s, &BTreeMap::new());
        let wcnt = SwitcherModel::build(reg, SessionId(1), None, "").entries.len();
        self.captured_checkpoints.push((id, label.clone(), wcnt));
        self.selected_checkpoint = self.captured_checkpoints.len().saturating_sub(1);
        self.status = format!("Captured Time Machine #{} ({} windows; foreign RAM restore unsupported)", id, wcnt);
        crate::kprintln!("HKOS_TIMEMACHINE_CHECKPOINT id={} windows={} label=\"{}\"", id, wcnt, label);
    }

    pub fn preview_restore_selected(&mut self, screen_w: u32, screen_h: u32) {
        let Some(&(cid, _, _)) = self.captured_checkpoints.get(self.selected_checkpoint) else {
            self.status = String::from("Capture a Time Machine checkpoint first (C)");
            return;
        };
        let disp = DisplayWorkArea {
            id: DisplayId(1),
            bounds: LogicalRect::new(0, 0, screen_w, screen_h),
            work_area: LogicalRect::new(0, 0, screen_w, screen_h.saturating_sub(48)),
            scale_pct: 100,
            primary: true,
        };
        match self.time_machine.plan_restore(cid, SessionId(1), &[disp], |p| crate::fs::lookup(p).is_ok()) {
            Ok(plan) => {
                self.status = format!(
                    "Preview #{}: {} mapped, {} missing docs, {} foreign-RAM notes",
                    cid, plan.mapped_windows.len(), plan.missing_documents.len(), plan.unsupported_memory_notes.len()
                );
                crate::kprintln!(
                    "HKOS_TIMEMACHINE_PREVIEW id={} mapped={} missing={}",
                    cid,
                    plan.mapped_windows.len(),
                    plan.missing_documents.len()
                );
                self.restore_preview = Some(plan);
            }
            Err(e) => self.status = format!("Restore preview error: {:?}", e),
        }
    }

    pub fn apply_restore_preview(&mut self) {
        let Some(plan) = self.restore_preview.take() else {
            self.status = String::from("Generate a restore preview first");
            return;
        };
        self.pending_restore_rects = plan.mapped_windows.iter()
            .map(|(d, _, r)| (d.title.clone(), r.x, r.y, r.width as i32, r.height as i32))
            .collect();
        self.status = format!("Applied Time Machine #{} layout ({} windows)", plan.checkpoint_id, self.pending_restore_rects.len());
        crate::kprintln!(
            "HKOS_TIMEMACHINE_APPLIED id={} windows={}",
            plan.checkpoint_id,
            self.pending_restore_rects.len()
        );
    }

    fn toggle_exclusion(&mut self, uid: u32) {
        let target = EXTRA_EXCLUSIONS[self.excl_idx % EXTRA_EXCLUSIONS.len()];
        if self.index.is_excluded(target) {
            let _ = self.index.remove_exclusion(target);
            self.status = format!("Removed exclusion '{}' (/home/.hkos remains protected)", target);
        } else {
            self.index.add_exclusion(target);
            self.status = format!("Added exclusion '{}' & purged matching docs", target);
        }
        self.excl_idx = (self.excl_idx + 1) % EXTRA_EXCLUSIONS.len();
        self.run_search(uid);
        crate::kprintln!(
            "HKOS_SMART_EXCLUSION target={} count={}",
            target,
            self.index.exclusions().len()
        );
    }

    fn propose_org_plan(&mut self, uid: u32, home: &str) {
        let id = self.next_plan_id;
        self.next_plan_id = self.next_plan_id.saturating_add(1);
        let root = format!("{}/Organized", home.trim_end_matches('/'));
        match OrganizerAndDedup::propose_by_type(id, &self.index, uid, &root) {
            Ok(plan) => {
                self.status = format!("Dry-run plan #{}: {} actions (awaiting Confirm/Cancel)", id, plan.actions.len());
                crate::kprintln!("HKOS_SMART_ORG_PLAN id={} actions={}", id, plan.actions.len());
                self.org_plan = Some(plan);
            }
            Err(e) => self.status = format!("Organizer dry-run failed: {:?}", e),
        }
    }

    fn confirm_org_plan(&mut self) {
        let Some(ref mut plan) = self.org_plan else {
            self.status = String::from("No dry-run organization plan pending");
            return;
        };
        plan.approved = true;
        match OrganizerAndDedup::execute_approved(plan) {
            Ok(actions) => {
                let undo = OrganizerAndDedup::undo_moves(plan);
                self.status = format!("Approved plan #{}: {} steps ({} reversible undo moves)", plan.plan_id, actions.len(), undo.len());
                crate::kprintln!("HKOS_SMART_ORG_CONFIRMED id={} steps={} undo={}", plan.plan_id, actions.len(), undo.len());
            }
            Err(e) => self.status = format!("Plan execution error: {:?}", e),
        }
    }

    fn restore_selected_version_alt(&mut self, uid: u32) {
        let paths: Vec<String> = self.timeline.tracked_paths().into_iter().map(String::from).collect();
        let Some(path) = paths.get(self.selected_version_file) else {
            self.status = String::from("No tracked file selected for version restore");
            return;
        };
        let Ok(vers) = self.timeline.list_versions(path) else { return };
        let Some(latest) = vers.last() else { return };
        let alt = format!("{}.restored", path);
        if let Ok((dest, bytes)) = self.timeline.restore_as(path, latest.version_id, &alt) {
            let fl = crate::fs::O_CREATE | crate::fs::O_TRUNC | crate::fs::O_WRITE;
            match crate::fs::open_as(&dest, fl, uid, uid).and_then(|f| f.write(&bytes)) {
                Ok(_) => self.status = format!("Restored v{} to alternate path {}", latest.version_id, dest),
                Err(_) => self.status = format!("Planned restore v{} -> {} (read-only VFS)", latest.version_id, dest),
            }
            crate::kprintln!("HKOS_SMART_VERSION_RESTORE path={} version={} dest={}", path, latest.version_id, dest);
        }
    }

    pub fn on_click(&mut self, mx: i32, my: i32, x: i32, y: i32, w: i32, uid: u32, home: &str, reg: &WindowRegistry) {
        if !self.indexed_once { self.refresh_from_vfs(uid, home); }
        let tw = (w - 32 - 24) / 5;
        if my >= y + 58 && my < y + 86 {
            for i in 0..5 {
                let bx = x + 16 + i as i32 * (tw + 6);
                if mx >= bx && mx < bx + tw {
                    self.tab = i;
                    if i == 4 { self.refresh_workspace_tools(reg); }
                    return;
                }
            }
        }
        let by = y + 96;
        match self.tab {
            0 => {
                // Filter/exclusion toolbar row at by + 44..70
                if my >= by + 44 && my < by + 70 {
                    let bw = (w - 64 - 24) / 5;
                    for i in 0..5 {
                        let bx = x + 26 + i as i32 * (bw + 6);
                        if mx >= bx && mx < bx + bw {
                            match i {
                                0 => { self.type_idx = (self.type_idx + 1) % TYPE_FILTERS.len(); self.run_search(uid); }
                                1 => { self.size_idx = (self.size_idx + 1) % SIZE_FILTERS.len(); self.run_search(uid); }
                                2 => { self.recent_only = !self.recent_only; self.run_search(uid); }
                                3 => {
                                    if self.index.is_paused() { self.index.resume(); self.status = String::from("Local index resumed"); }
                                    else { self.index.pause(); self.status = String::from("Local index paused"); }
                                }
                                _ => self.toggle_exclusion(uid),
                            }
                            return;
                        }
                    }
                }
                // Clickable hit rows start at by + 80, row height 32
                if my >= by + 80 {
                    let row = ((my - (by + 80)) / 32) as usize;
                    if let Some(hit) = self.last_hits.get(row) {
                        self.selected_hit = row;
                        self.pending_open_path = Some(hit.path.clone());
                        self.status = format!("Opening {} ({:?})", hit.path, hit.provenance);
                    }
                }
            }
            1 => {
                // Smart Folder CRUD buttons at by + 10..36
                if my >= by + 10 && my < by + 36 {
                    let bw = 112;
                    if mx >= x + 26 && mx < x + 26 + bw {
                        let id = self.folders.create("Recent Rust (.rs)", SearchFilter { file_type: Some(String::from("rs")), ..SearchFilter::default() }, true);
                        self.status = format!("Created virtual Smart Folder #{} (source files untouched)", id);
                    } else if mx >= x + 26 + bw + 8 && mx < x + 26 + 2 * bw + 8 {
                        let ids: Vec<u64> = self.folders.list().iter().map(|f| f.id).collect();
                        if let Some(&fid) = ids.get(self.selected_folder) {
                            let next_ext = if self.selected_folder % 2 == 0 { "md" } else { "txt" };
                            let _ = self.folders.update(fid, &format!("Edited (.{})", next_ext), SearchFilter { file_type: Some(String::from(next_ext)), ..SearchFilter::default() }, true);
                            self.status = format!("Updated Smart Folder #{} rule to .{}", fid, next_ext);
                        }
                    } else if mx >= x + 26 + 2 * (bw + 8) && mx < x + 26 + 3 * bw + 16 {
                        let ids: Vec<u64> = self.folders.list().iter().map(|f| f.id).collect();
                        if ids.len() > 1 {
                            let idx = self.selected_folder.min(ids.len() - 1);
                            let fid = ids[idx];
                            self.folders.delete_view(fid);
                            self.selected_folder = self.selected_folder.saturating_sub(1);
                            self.status = format!("Deleted virtual Smart Folder #{} ONLY (0 source files deleted)", fid);
                        }
                    }
                    return;
                }
                // Organizer buttons at by + 178..204
                if my >= by + 178 && my < by + 204 {
                    let bw = 120;
                    if mx >= x + 26 && mx < x + 26 + bw {
                        self.propose_org_plan(uid, home);
                    } else if mx >= x + 26 + bw + 8 && mx < x + 26 + 2 * bw + 8 {
                        self.confirm_org_plan();
                    } else if mx >= x + 26 + 2 * (bw + 8) && mx < x + 26 + 3 * bw + 16 {
                        self.org_plan = None;
                        self.status = String::from("Cancelled dry-run organization plan");
                    }
                }
            }
            2 => {
                // Version restore button at by + 178..204
                if my >= by + 178 && my < by + 204 && mx >= x + 26 && mx < x + 210 {
                    self.restore_selected_version_alt(uid);
                }
            }
            3 => {
                // Clipboard buttons at by + 10..36: [Pin/Unpin] [Paste] [Clear Unpinned]
                if my >= by + 10 && my < by + 36 {
                    let clips = self.clip_history.search(uid, &self.query, crate::time::uptime_ms()).unwrap_or_default();
                    let bw = 118;
                    if mx >= x + 26 && mx < x + 26 + bw {
                        if let Some(it) = clips.get(self.selected_clip) {
                            let _ = self.clip_history.pin(uid, it.id, !it.pinned);
                            self.status = format!("Clipboard #{} {}", it.id, if !it.pinned { "pinned" } else { "unpinned" });
                        }
                    } else if mx >= x + 26 + bw + 8 && mx < x + 26 + 2 * bw + 8 {
                        if let Some(it) = clips.get(self.selected_clip) {
                            let text = String::from_utf8_lossy(&it.payload).into_owned();
                            self.pending_paste = Some(text);
                            self.status = format!("Copied clipboard #{} to active clipboard", it.id);
                        }
                    } else if mx >= x + 26 + 2 * (bw + 8) && mx < x + 26 + 3 * bw + 16 {
                        let cleared = self.clip_history.clear(uid, true).unwrap_or(0);
                        self.selected_clip = 0;
                        self.status = format!("Cleared {} unpinned clipboard items", cleared);
                    }
                    return;
                }
                if my >= by + 48 {
                    let row = ((my - (by + 48)) / 26) as usize;
                    self.selected_clip = row;
                }
            }
            _ => {
                // Tab 4: [Capture] [Preview Restore] [Apply Restore] [Propose Groups] at by + 10..36
                if my >= by + 10 && my < by + 36 {
                    let bw = (w - 64 - 18) / 4;
                    for i in 0..4 {
                        let bx = x + 26 + i as i32 * (bw + 6);
                        if mx >= bx && mx < bx + bw {
                            match i {
                                0 => self.capture_checkpoint(reg),
                                1 => self.preview_restore_selected(1280, 800),
                                2 => self.apply_restore_preview(),
                                _ => {
                                    self.refresh_workspace_tools(reg);
                                    self.status = format!("Proposed {} semantic groups & {} recall hits", self.proposed_groups.len(), self.recall_hits.len());
                                }
                            }
                            return;
                        }
                    }
                }
                if my >= by + 190 {
                    let row = ((my - (by + 190)) / 24) as usize;
                    if let Some(hit) = self.recall_hits.get(row) {
                        self.pending_focus_title = Some(hit.title.clone());
                        self.status = format!("Recalling window '{}'", hit.title);
                    }
                }
            }
        }
    }

    pub fn on_key(&mut self, ev: KeyEvent, uid: u32, home: &str, reg: &WindowRegistry) {
        if !self.indexed_once { self.refresh_from_vfs(uid, home); }
        match ev.key {
            Key::Tab => {
                self.tab = (self.tab + 1) % 5;
                if self.tab == 4 { self.refresh_workspace_tools(reg); }
                crate::kprintln!("HKOS_SMART_TAB tab={}", self.tab);
            }
            Key::F(2) if self.tab == 0 => self.toggle_exclusion(uid),
            Key::F(2) if self.tab == 3 => {
                let clips = self.clip_history.search(uid, &self.query, crate::time::uptime_ms()).unwrap_or_default();
                if let Some(it) = clips.get(self.selected_clip) {
                    let next_pin = !it.pinned;
                    let _ = self.clip_history.pin(uid, it.id, next_pin);
                    self.status = format!("Clipboard #{} {}", it.id, if next_pin { "pinned" } else { "unpinned" });
                    crate::kprintln!("HKOS_SMART_CLIPBOARD action=pin id={} pinned={}", it.id, next_pin);
                }
            }
            Key::F(5) => self.refresh_from_vfs(uid, home),
            Key::Up => match self.tab {
                0 => self.selected_hit = self.selected_hit.saturating_sub(1),
                1 => self.selected_folder = self.selected_folder.saturating_sub(1),
                2 => {
                    self.selected_edge = self.selected_edge.saturating_sub(1);
                    self.selected_version_file = self.selected_version_file.saturating_sub(1);
                }
                3 => self.selected_clip = self.selected_clip.saturating_sub(1),
                _ => self.selected_checkpoint = self.selected_checkpoint.saturating_sub(1),
            },
            Key::Down => match self.tab {
                0 => if self.selected_hit + 1 < self.last_hits.len() { self.selected_hit += 1; },
                1 => if self.selected_folder + 1 < self.folders.list().len() { self.selected_folder += 1; },
                2 => {
                    if self.selected_edge + 1 < self.graph.edge_count() { self.selected_edge += 1; }
                    if self.selected_version_file + 1 < self.timeline.tracked_paths().len() { self.selected_version_file += 1; }
                }
                3 => self.selected_clip = self.selected_clip.saturating_add(1),
                _ => if self.selected_checkpoint + 1 < self.captured_checkpoints.len() { self.selected_checkpoint += 1; },
            },
            Key::Enter if self.tab == 0 => {
                if let Some(hit) = self.last_hits.get(self.selected_hit) {
                    self.pending_open_path = Some(hit.path.clone());
                    self.status = format!("Opening {} ({:?})", hit.path, hit.provenance);
                    crate::kprintln!("HKOS_SMART_OPEN path={} hits={}", hit.path, self.last_hits.len());
                }
            }
            Key::Enter if self.tab == 3 => {
                let clips = self.clip_history.search(uid, &self.query, crate::time::uptime_ms()).unwrap_or_default();
                if let Some(it) = clips.get(self.selected_clip) {
                    let text = String::from_utf8_lossy(&it.payload).into_owned();
                    self.pending_paste = Some(text);
                    self.status = format!("Copied clipboard #{} to active clipboard", it.id);
                    crate::kprintln!("HKOS_SMART_CLIPBOARD action=paste id={}", it.id);
                }
            }
            Key::Char(b'n' | b'N') if self.tab == 1 => {
                let id = self.folders.create("Recent Rust (.rs)", SearchFilter { file_type: Some(String::from("rs")), ..SearchFilter::default() }, true);
                self.status = format!("Created virtual Smart Folder #{} (source files untouched)", id);
                crate::kprintln!("HKOS_SMART_FOLDER_CREATED id={} count={}", id, self.folders.list().len());
            }
            Key::Char(b'd' | b'D') if self.tab == 1 => self.propose_org_plan(uid, home),
            Key::Char(b'a' | b'A') if self.tab == 1 => self.confirm_org_plan(),
            Key::Char(b'c' | b'C') if self.tab == 4 => self.capture_checkpoint(reg),
            Key::Char(b'p' | b'P') if self.tab == 4 => self.preview_restore_selected(1280, 800),
            Key::Char(b'a' | b'A') if self.tab == 4 => self.apply_restore_preview(),
            Key::Char(b'g' | b'G') if self.tab == 4 => {
                self.refresh_workspace_tools(reg);
                self.status = format!("Proposed {} semantic groups & {} recall hits", self.proposed_groups.len(), self.recall_hits.len());
                crate::kprintln!("HKOS_SMART_GROUPS groups={} recall={}", self.proposed_groups.len(), self.recall_hits.len());
            }
            Key::Char(b'r' | b'R') if self.tab == 2 => self.restore_selected_version_alt(uid),
            Key::Backspace if self.tab == 0 || self.tab == 3 => {
                self.query.pop();
                self.run_search(uid);
            }
            Key::Escape => {
                self.query.clear();
                self.org_plan = None;
                self.restore_preview = None;
                self.run_search(uid);
            }
            Key::Char(c) if (self.tab == 0 || self.tab == 3) && (0x20..0x7f).contains(&c) && self.query.len() < 40 => {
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
        let stats = format!(
            "Offline Index: {} docs ({} B, {} exclusions, {}) | Graph: {} edges | M08 Spatial: {}",
            self.index.doc_count(),
            self.index.used_bytes(),
            self.index.exclusions().len(),
            if self.index.is_paused() { "Paused" } else { "Active" },
            self.graph.edge_count(),
            if self.experimental.infinite_canvas { "Opt-In ON" } else { "OFF" }
        );
        tx::draw_fit(c, x + 16, y + 36, &stats, Face::Regular, 12, pal.text2, w - 32);

        let tabs = ["Search", "Folders & Org", "Graph & Ver", "Clipboard", "Time Machine"];
        let tw = (w - 32 - 24) / 5;
        for (i, t) in tabs.iter().enumerate() {
            kit::themed_button(c, pal, x + 16 + i as i32 * (tw + 6), y + 58, tw, 28, t, if i == self.tab { State::Selected } else { State::Normal });
        }
        let by = y + 96;
        let bh = (h - 134).max(120);
        c.fill_rounded(x + 16, by, w - 32, bh, [12; 4], pal.control_bg(), 235);
        c.stroke_rounded(x + 16, by, w - 32, bh, 12, 1, pal.border(false), 210);
        match self.tab {
            0 => {
                c.fill_rounded(x + 26, by + 10, w - 52, 28, [8; 4], pal.surface, 245);
                c.stroke_rounded(x + 26, by + 10, w - 52, 28, 8, 1, pal.accent, 230);
                let q = if self.query.is_empty() { "Type to search indexed local files (Enter/click to open)\u{2026}" } else { &self.query };
                tx::draw_fit(c, x + 36, by + 16, q, Face::Regular, 12, if self.query.is_empty() { pal.text2 } else { pal.text }, w - 72);

                let type_lbl = format!("Type:{}", TYPE_FILTERS[self.type_idx].unwrap_or("All"));
                let date_lbl = if self.recent_only { "Date:Recent" } else { "Date:Any" };
                let pause_lbl = if self.index.is_paused() { "Resume Idx" } else { "Pause Idx" };
                let excl_lbl = format!("Excl:{}", self.index.exclusions().len());
                let btns = [type_lbl.as_str(), SIZE_FILTERS[self.size_idx].1, date_lbl, pause_lbl, excl_lbl.as_str()];
                let bw = (w - 64 - 24) / 5;
                for (i, lbl) in btns.iter().enumerate() {
                    kit::themed_button(c, pal, x + 26 + i as i32 * (bw + 6), by + 44, bw, 24, lbl, State::Normal);
                }

                let max_rows = ((bh - 88) / 32).max(1) as usize;
                for (i, hit) in self.last_hits.iter().take(max_rows).enumerate() {
                    let hy = by + 80 + i as i32 * 32;
                    if i == self.selected_hit {
                        c.fill_rounded(x + 24, hy - 2, w - 48, 30, [6; 4], pal.accent, 42);
                    }
                    brand::draw_icon(c, IconId::FileText, 16, x + 28, hy + 4, &ipal);
                    tx::draw_fit(c, x + 50, hy, &hit.path, Face::Semibold, 12, pal.text, w - 210);
                    tx::draw_fit(c, x + 50, hy + 15, &hit.snippet, Face::Regular, 11, pal.text2, w - 110);
                    let prov = format!("{:?} ({})", hit.provenance, hit.score_permille);
                    let pw = tx::measure(&prov, Face::Regular, 11);
                    tx::draw(c, x + w - 28 - pw, hy + 2, &prov, Face::Regular, 11, pal.accent);
                }
            }
            1 => {
                let bw = 112;
                kit::themed_button(c, pal, x + 26, by + 10, bw, 24, "+ New Rule", State::Normal);
                kit::themed_button(c, pal, x + 26 + bw + 8, by + 10, bw, 24, "Edit Rule", State::Normal);
                kit::themed_button(c, pal, x + 26 + 2 * (bw + 8), by + 10, bw, 24, "Del View Only", State::Normal);
                let views: Vec<(u64, String)> = self.folders.list().iter().map(|f| (f.id, f.name.clone())).collect();
                let active_id = views.get(self.selected_folder).map(|v| v.0).unwrap_or(self.docs_folder_id);
                let items = self.folders.evaluate(active_id, &mut self.index, uid, |_id, p| crate::fs::lookup(p).is_ok()).unwrap_or_default();
                tx::draw_fit(c, x + 28, by + 42, &format!("Virtual Smart Folders ({}) | Active: {} items (deleting view never deletes sources)", views.len(), items.len()), Face::Semibold, 12, pal.accent, w - 56);
                for (i, (vid, vname)) in views.iter().take(4).enumerate() {
                    let marker = if i == self.selected_folder { ">" } else { " " };
                    tx::draw_fit(c, x + 30, by + 64 + i as i32 * 20, &format!("{} #{} {}", marker, vid, vname), Face::Regular, 12, pal.text, w - 60);
                }
                let dupes = OrganizerAndDedup::find_exact_duplicates(&self.index, uid).unwrap_or_default();
                tx::draw_fit(c, x + 28, by + 152, &format!("Exact SHA-256 Duplicate Groups: {} (similarity never auto-deleted)", dupes.len()), Face::Semibold, 12, pal.warning, w - 56);
                let obw = 120;
                kit::themed_button(c, pal, x + 26, by + 178, obw, 24, "Dry-Run Plan", State::Normal);
                kit::themed_button(c, pal, x + 26 + obw + 8, by + 178, obw, 24, "Confirm Plan", if self.org_plan.is_some() { State::Selected } else { State::Disabled });
                kit::themed_button(c, pal, x + 26 + 2 * (obw + 8), by + 178, obw, 24, "Cancel Plan", State::Normal);
                if let Some(ref plan) = self.org_plan {
                    tx::draw_fit(c, x + 28, by + 210, &format!("Plan #{}: {} proposed actions | approved={} executed={}", plan.plan_id, plan.actions.len(), plan.approved, plan.executed), Face::Regular, 12, pal.text, w - 56);
                }
            }
            2 => {
                tx::draw_fit(c, x + 28, by + 10, &format!("File Relationship Graph ({} edges, Explicit vs Inferred provenance)", self.graph.edge_count()), Face::Semibold, 12, pal.accent, w - 56);
                for (i, e) in self.graph.edges().iter().take(4).enumerate() {
                    let from = self.index.get_doc(e.from_doc).map(|d| d.path.as_str()).unwrap_or("?");
                    let to = self.index.get_doc(e.to_doc).map(|d| d.path.as_str()).unwrap_or("?");
                    let prov = if e.inferred { "Inferred" } else { "Explicit" };
                    let marker = if i == self.selected_edge { ">" } else { " " };
                    tx::draw_fit(c, x + 30, by + 32 + i as i32 * 22, &format!("{} [{}] {:?}: {} -> {}", marker, prov, e.kind, from, to), Face::Regular, 11, pal.text, w - 60);
                }
                let tracked: Vec<String> = self.timeline.tracked_paths().into_iter().map(String::from).collect();
                tx::draw_fit(c, x + 28, by + 128, &format!("Opt-in File Version Timeline ({} tracked files; untracked report no history)", tracked.len()), Face::Semibold, 12, pal.accent, w - 56);
                if let Some(p) = tracked.get(self.selected_version_file) {
                    if let Ok(vers) = self.timeline.list_versions(p) {
                        let diff_txt = if vers.len() >= 2 {
                            self.timeline.compare(p, vers[0].version_id, vers[vers.len() - 1].version_id)
                                .map(|d| format!("diff v{}->v{}: same_hash={} delta={}B", d.from_version, d.to_version, d.identical_hash, d.size_delta))
                                .unwrap_or_default()
                        } else {
                            String::from("1 baseline snapshot recorded")
                        };
                        tx::draw_fit(c, x + 30, by + 150, &format!("{} ({} versions) | {}", p, vers.len(), diff_txt), Face::Regular, 11, pal.text, w - 60);
                    }
                }
                kit::themed_button(c, pal, x + 26, by + 178, 184, 24, "Restore to Alt Path (R)", State::Normal);
            }
            3 => {
                let bw = 118;
                kit::themed_button(c, pal, x + 26, by + 10, bw, 24, "Pin / Unpin", State::Normal);
                kit::themed_button(c, pal, x + 26 + bw + 8, by + 10, bw, 24, "Paste Selected", State::Normal);
                kit::themed_button(c, pal, x + 26 + 2 * (bw + 8), by + 10, bw, 24, "Clear Unpinned", State::Normal);
                let clips = self.clip_history.search(uid, &self.query, crate::time::uptime_ms()).unwrap_or_default();
                for (i, it) in clips.iter().take(((bh - 60) / 26).max(1) as usize).enumerate() {
                    let cy = by + 48 + i as i32 * 26;
                    if i == self.selected_clip {
                        c.fill_rounded(x + 24, cy - 2, w - 48, 24, [6; 4], pal.accent, 42);
                    }
                    let pin = if it.pinned { "[PIN] " } else { "" };
                    let s = String::from_utf8_lossy(&it.payload);
                    tx::draw_fit(c, x + 32, cy, &format!("{}#{} [{:?}]: {}", pin, it.id, it.abi, s), Face::Regular, 12, pal.text, w - 64);
                }
            }
            _ => {
                let bw = (w - 64 - 18) / 4;
                for (i, lbl) in ["Capture (C)", "Preview (P)", "Apply Restore", "Propose Groups"].iter().enumerate() {
                    kit::themed_button(c, pal, x + 26 + i as i32 * (bw + 6), by + 10, bw, 24, lbl, State::Normal);
                }
                tx::draw_fit(c, x + 28, by + 42, &format!("Time Machine Checkpoints ({}) | Semantic Groups ({})", self.captured_checkpoints.len(), self.proposed_groups.len()), Face::Semibold, 12, pal.accent, w - 56);
                for (i, (cid, lbl, wcnt)) in self.captured_checkpoints.iter().rev().take(3).enumerate() {
                    tx::draw_fit(c, x + 32, by + 64 + i as i32 * 20, &format!("#{} {} ({} windows)", cid, lbl, wcnt), Face::Regular, 12, pal.text, w - 64);
                }
                if let Some(ref plan) = self.restore_preview {
                    tx::draw_fit(c, x + 28, by + 128, &format!("Restore Preview #{}: {} mapped, {} missing docs, {} foreign-RAM notes", plan.checkpoint_id, plan.mapped_windows.len(), plan.missing_documents.len(), plan.unsupported_memory_notes.len()), Face::Semibold, 11, pal.warning, w - 56);
                } else if let Some(grp) = self.proposed_groups.first() {
                    tx::draw_fit(c, x + 28, by + 128, &format!("Semantic Group '{}': {} windows ({:?})", grp.name, grp.handles.len(), grp.provenance), Face::Regular, 11, pal.text2, w - 56);
                }
                tx::draw_fit(c, x + 28, by + 168, &format!("Window Recall ({} open non-protected matches; click to focus):", self.recall_hits.len()), Face::Semibold, 12, pal.accent, w - 56);
                for (i, hit) in self.recall_hits.iter().take(3).enumerate() {
                    tx::draw_fit(c, x + 32, by + 190 + i as i32 * 22, &format!("- {} [{} / {:?}] ({:?})", hit.title, hit.app_id, hit.abi, hit.provenance), Face::Regular, 11, pal.text, w - 64);
                }
                tx::draw_fit(c, x + 28, by + bh - 24, "Honest boundary: restores window layout & doc refs; foreign process RAM restore unsupported.", Face::Regular, 11, pal.text2, w - 56);
            }
        }
        tx::draw_fit(c, x + 16, y + h - 26, &self.status, Face::Regular, 12, pal.text2, w - 32);
    }
}
