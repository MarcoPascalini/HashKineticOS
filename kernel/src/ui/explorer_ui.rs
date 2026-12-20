// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Live M05 Next-Generation File Explorer UI (`explorer_ui.rs`):
//! Multi-tab, dual-pane toggle, Windows/POSIX breadcrumbs (`ExplorerView` + `NamespaceResolver`),
//! real mounted volumes sidebar, search filter, `TransferCenter` panel, and `RecycleJournal` restore.
use super::brand::{self, IconId};
use super::fb::Canvas;
use super::gallery::GalleryHost;
use super::kit::{self, State};
use super::text::{self as tx, Face};
use alloc::{format, string::String, vec, vec::Vec};
use hkos_kernel::explorer::{self, ExplorerView, PaneId};
use hkos_kernel::namespace::CallerPersona;
use hkos_kernel::theme::Colors;
use hkos_kernel::transfer_mgr::{
    ConflictPolicy, FileOpAudit, RecycleJournal, TransferCenter, TransferItemSpec, TransferKind,
};
use hkos_kernel::namespace::CanonicalObjectId;

pub struct ExplorerHost {
    pub view: ExplorerView,
    pub persona: CallerPersona,
    pub transfers: TransferCenter,
    pub audit: FileOpAudit,
    pub recycle: RecycleJournal,
    pub show_transfers: bool,
    pub show_preview: bool,
    pub show_properties: bool,
    pub show_disks: bool,
    pub search_active: bool,
    pub secondary_entries: Vec<(String, bool, usize)>,
    pub preview_title: String,
    pub preview_body: String,
    pub properties: Option<hkos_kernel::explorer::PropertiesSummary>,
    pub disk_mgr: hkos_kernel::installer_ui::DiskManagerModel,
    pub last_recycled: Option<(String, String)>,
    pub status_note: String,
}

impl ExplorerHost {
    pub fn new() -> Self {
        let mut view = ExplorerView::new("/", Vec::new());
        let _ = view.open_tab("/home/user/Documents");
        let _ = view.switch_tab(1);
        let mut transfers = TransferCenter::new(2);
        let _ = transfers.enqueue_job(
            1000,
            TransferKind::Copy,
            vec![TransferItemSpec {
                source_id: CanonicalObjectId { mount_id: 1, object_id: 42 },
                source_path: String::from("/home/user/Documents/notes.md"),
                dest_mount_id: 2,
                dest_path: String::from("/tmp/notes-backup.md"),
                total_bytes: 128 * 1024,
                expected_sha256: Some([0x5A; 32]),
                conflict_policy: ConflictPolicy::KeepBoth,
                metadata_warnings: Vec::new(),
            }],
            0,
        );
        Self {
            view,
            persona: CallerPersona::Native,
            transfers,
            audit: FileOpAudit::new(64),
            recycle: RecycleJournal::new(64),
            show_transfers: false,
            show_preview: false,
            show_properties: false,
            show_disks: false,
            search_active: false,
            secondary_entries: Vec::new(),
            preview_title: String::new(),
            preview_body: String::new(),
            properties: None,
            disk_mgr: hkos_kernel::installer_ui::DiskManagerModel::new(Vec::new()),
            last_recycled: None,
            status_note: String::from("P: Props | F1: Disks | F4: Queue | F5: Copy | F6: Preview | Del: Trash | R: Restore"),
        }
    }

    pub fn persona_label(&self) -> &'static str {
        match self.persona {
            CallerPersona::Native => "Native",
            CallerPersona::Windows => "Win",
            CallerPersona::Posix => "POSIX",
        }
    }

    pub fn load_properties(&mut self, full_path: &str, is_dir: bool) {
        let name = String::from(full_path.rsplit('/').next().unwrap_or(full_path));
        let (size_bytes, mtime_secs, posix_mode, owner_uid, owner_gid, fs_writable) =
            match crate::fs::lookup(full_path) {
                Ok(node) => (
                    node.size() as u64,
                    node.mtime(),
                    *node.mode.lock(),
                    node.uid,
                    node.gid,
                    !node.readonly,
                ),
                Err(_) => (0, 0, 0, 0, 0, false),
            };
        let sha256_hex = if !is_dir {
            crate::fs::read_all(full_path)
                .ok()
                .map(|b| hkos_kernel::explorer::compute_sha256_hex(&b))
        } else {
            None
        };
        let fs_kind = if full_path.starts_with("/mnt/") {
            hkos_kernel::namespace::FsKind::Fat32
        } else {
            hkos_kernel::namespace::FsKind::Hkfs2
        };
        let item = hkos_kernel::explorer::FilePropertyItem {
            path: String::from(full_path),
            name,
            is_dir,
            size_bytes,
            mtime_secs,
            posix_mode,
            owner_uid,
            owner_gid,
            fs_kind,
            fs_writable,
            sha256_hex,
        };
        self.properties = Some(hkos_kernel::explorer::build_properties_summary(
            &[item],
            Some(hkos_kernel::namespace::FsKind::Fat32),
        ));
    }

    pub fn toggle_properties(&mut self, full_path: &str, is_dir: bool) {
        self.show_disks = false;
        self.show_properties = !self.show_properties;
        if self.show_properties {
            self.load_properties(full_path, is_dir);
            if let Some(prop) = &self.properties {
                let has_sha = prop.single_item.as_ref().is_some_and(|i| i.sha256_hex.is_some());
                self.status_note = format!(
                    "Properties: {} ({} warnings)",
                    full_path,
                    prop.metadata_warnings.len()
                );
                crate::kprintln!(
                    "HKOS_EXPLORER_PROPERTIES visible=true path={} items={} sha256={} warnings={}",
                    full_path,
                    prop.item_count,
                    has_sha,
                    prop.metadata_warnings.len()
                );
            }
        } else {
            self.status_note = String::from("Properties panel closed");
            crate::kprintln!("HKOS_EXPLORER_PROPERTIES visible=false");
        }
    }

    pub fn toggle_disks(&mut self) {
        self.show_disks = !self.show_disks;
        if self.show_disks {
            self.show_properties = false;
            self.show_preview = false;
            let drives = crate::fs::foreign::drives();
            let mut managed = Vec::new();
            for (idx, d) in drives.iter().enumerate() {
                let part = hkos_kernel::installer_ui::DiskPartitionInfo {
                    index: d.vol.part as u32,
                    name: d.letter.map(|c| format!("{}:", c)).unwrap_or_else(|| format!("vol-{}", idx)),
                    fs_label: d.vol.fs.clone(),
                    first_lba: 0,
                    sectors: d.vol.sectors,
                    mount_path: d.vol.path.clone(),
                    writable: d.vol.writable,
                };
                managed.push(hkos_kernel::installer_ui::ManagedDisk {
                    disk_index: idx,
                    serial: format!("hkos-vol-{}", idx),
                    capacity_bytes: d.vol.sectors.saturating_mul(512),
                    generation: 1,
                    table: hkos_kernel::installer_ui::PartitionTableKind::Gpt,
                    live_medium: d.vol.disk == usize::MAX,
                    disposable_confirmed: false,
                    partitions: vec![part],
                });
            }
            self.disk_mgr.set_disks(managed);
            self.status_note = format!("Disk Manager: {} volumes inspected (read-only)", drives.len());
            crate::kprintln!(
                "HKOS_EXPLORER_DISKS visible=true drives={} managed_disks={}",
                drives.len(),
                self.disk_mgr.disks().len()
            );
        } else {
            self.status_note = String::from("Disk Manager closed");
            crate::kprintln!("HKOS_EXPLORER_DISKS visible=false");
        }
    }

    pub fn toggle_transfers(&mut self) {
        self.show_transfers = !self.show_transfers;
        crate::kprintln!(
            "HKOS_EXPLORER_TRANSFERS visible={} jobs={}",
            self.show_transfers,
            self.transfers.jobs().len()
        );
    }

    pub fn load_preview(&mut self, full_path: &str, is_dir: bool) {
        self.preview_title = String::from(full_path.rsplit('/').next().unwrap_or(full_path));
        crate::kprintln!("HKOS_EXPLORER_PREVIEW path={} is_dir={} title={}", full_path, is_dir, self.preview_title);
        if is_dir {
            self.preview_body = format!("Directory: {}\nUse double-click or Enter to open.", full_path);
            return;
        }
        match crate::fs::read_all(full_path) {
            Ok(bytes) => {
                let sha = hkos_kernel::crypto::sha256(&bytes);
                let head = &bytes[..bytes.len().min(320)];
                let is_text = head.iter().all(|&b| b == b'\n' || b == b'\r' || b == b'\t' || (0x20..0x7f).contains(&b));
                let body = if is_text {
                    String::from_utf8_lossy(head).into_owned()
                } else {
                    let mut hex = String::from("[Binary — safe read-only hex preview]\n");
                    for b in head.iter().take(48) { hex.push_str(&format!("{:02x} ", b)); }
                    hex
                };
                self.preview_body = format!("Size: {} B | SHA256: {:02x}{:02x}{:02x}{:02x}...\n\n{}", bytes.len(), sha[0], sha[1], sha[2], sha[3], body);
            }
            Err(e) => { self.preview_body = format!("Preview unavailable: {:?}", e); }
        }
    }

    pub fn create_folder_vfs(&mut self, uid: u32, dir: &str) -> bool {
        let base = dir.trim_end_matches('/');
        for n in 1..=99 {
            let p = format!("{}/NewFolder-{}", base, n);
            if crate::fs::lookup(&p).is_err() {
                if crate::fs::mkdir_as_mode(&p, uid, uid, 0o755).is_ok() {
                    self.status_note = format!("Created folder {}", p);
                    crate::kprintln!("HKOS_EXPLORER_MKDIR path={}", p);
                    return true;
                }
            }
        }
        false
    }

    pub fn verified_copy_vfs(&mut self, uid: u32, dir: &str, name: &str) -> bool {
        let base = dir.trim_end_matches('/');
        let src = format!("{}/{}", base, name);
        let Ok(bytes) = crate::fs::read_all(&src) else { self.status_note = String::from("Copy failed: unreadable source"); return false; };
        let src_sha = hkos_kernel::crypto::sha256(&bytes);
        let dst = format!("{}/copy-{}", base, name);
        let wrote = crate::fs::open_as_mode(&dst, crate::fs::O_WRITE | crate::fs::O_CREATE | crate::fs::O_TRUNC, uid, uid, 0o644)
            .and_then(|f| f.write(&bytes)).ok() == Some(bytes.len());
        if !wrote { self.status_note = String::from("Copy failed: write error"); return false; }
        let readback = crate::fs::read_all(&dst).unwrap_or_default();
        let ok = hkos_kernel::crypto::ct_eq(&src_sha, &hkos_kernel::crypto::sha256(&readback));
        let now = crate::time::uptime_ms();
        let _ = self.transfers.enqueue_job(uid, TransferKind::Copy, vec![TransferItemSpec {
            source_id: CanonicalObjectId { mount_id: 1, object_id: now },
            source_path: src.clone(), dest_mount_id: 1, dest_path: dst.clone(),
            total_bytes: bytes.len() as u64, expected_sha256: Some(src_sha),
            conflict_policy: ConflictPolicy::KeepBoth, metadata_warnings: Vec::new(),
        }], now);
        self.status_note = format!("Verified copy -> {} (SHA-256 {})", dst, if ok { "OK" } else { "MISMATCH" });
        crate::kprintln!("HKOS_EXPLORER_COPY_VERIFIED src={} dst={} bytes={} sha256_ok={}", src, dst, bytes.len(), ok);
        ok
    }

    pub fn recycle_vfs(&mut self, uid: u32, dir: &str, name: &str) -> bool {
        let src = format!("{}/{}", dir.trim_end_matches('/'), name);
        if crate::fs::lookup("/trash").is_err() { let _ = crate::fs::mkdir_as_mode("/trash", 0, 0, 0o777); }
        let dst = format!("/trash/{}", name);
        if crate::fs::rename_file_as(&src, &dst, uid, uid, true).is_ok() {
            let now = crate::time::uptime_ms();
            self.record_recycle(uid, &src, &dst, 0, now);
            self.last_recycled = Some((src.clone(), dst));
            crate::kprintln!("HKOS_EXPLORER_RECYCLED src={}", src);
            return true;
        }
        false
    }

    pub fn restore_latest_vfs(&mut self, uid: u32) -> bool {
        let Some((orig, trash)) = self.last_recycled.take() else { return false; };
        if crate::fs::rename_file_as(&trash, &orig, uid, uid, true).is_ok() {
            self.status_note = format!("Restored {} from Recycle Bin", orig);
            crate::kprintln!("HKOS_EXPLORER_RESTORED path={}", orig);
            return true;
        }
        self.last_recycled = Some((orig, trash));
        false
    }

    pub fn cycle_persona(&mut self) {
        self.persona = match self.persona {
            CallerPersona::Native => CallerPersona::Windows,
            CallerPersona::Windows => CallerPersona::Posix,
            CallerPersona::Posix => CallerPersona::Native,
        };
        crate::kprintln!("HKOS_EXPLORER_PERSONA {:?}", self.persona);
    }

    pub fn format_display_path(&self, path: &str) -> String {
        match self.persona {
            CallerPersona::Windows => {
                if path == "/" { String::from("C:\\") }
                else { format!("C:{}", path.replace('/', "\\")) }
            }
            CallerPersona::Native | CallerPersona::Posix => String::from(path),
        }
    }

    pub fn toggle_dual_pane(&mut self, secondary_path: &str, entries: Vec<(String, bool, usize)>) {
        let next = !self.view.dual_pane().enabled;
        self.view.set_dual_pane(next, Some(secondary_path));
        self.secondary_entries = entries;
        self.status_note = if next { format!("Dual pane ON ({})", secondary_path) } else { String::from("Dual pane OFF") };
        crate::kprintln!("HKOS_EXPLORER_DUAL_PANE enabled={}", next);
    }

    pub fn record_recycle(&mut self, uid: u32, orig_path: &str, _trash_path: &str, size: u64, now_ms: u64) {
        let _ = self.recycle.recycle(
            &mut self.audit,
            uid,
            CanonicalObjectId { mount_id: 1, object_id: now_ms },
            orig_path,
            size,
            None,
            now_ms,
        );
        self.status_note = format!("Recycled {} (R to restore)", orig_path);
    }

    pub fn draw(
        &self,
        c: &mut Canvas,
        pal: Colors,
        ix: i32,
        iy: i32,
        iw: i32,
        ih: i32,
        path: &str,
        entries: &[(String, bool, usize)],
        selected: usize,
        uid: u32,
    ) {
        c.fill(ix, iy, iw, ih, pal.surface);
        let ipal = GalleryHost::icon_palette(pal);

        // 1. Tab bar + measured non-ellipsizing quick action pills (clean at 680px+ width)
        c.fill(ix, iy, iw, 34, pal.control_bg());
        let dual_on = self.view.dual_pane().enabled;
        let persona_lbl = self.persona_label();
        let pills: [(&str, State); 5] = [
            ("Split", if dual_on { State::Selected } else { State::Normal }),
            ("Queue", if self.show_transfers { State::Selected } else { State::Normal }),
            ("Preview", if self.show_preview { State::Selected } else { State::Normal }),
            ("Disks", if self.show_disks { State::Selected } else { State::Normal }),
            (persona_lbl, State::Normal),
        ];
        let mut pill_widths = [0i32; 5];
        let mut total_pills = 4i32;
        for (idx, (lbl, _)) in pills.iter().enumerate() {
            let pw = (tx::measure(lbl, Face::Semibold, 12) + 18).max(46);
            pill_widths[idx] = pw;
            total_pills += pw + 4;
        }
        let mut tx0 = ix + 8;
        for tab in self.view.tabs() {
            let active = tab.tab_id == self.view.active_tab_id();
            let tw = (tx::measure(&tab.title, Face::Semibold, 12) + 20).clamp(60, 120);
            if tx0 + tw > ix + iw - total_pills - 4 { break; }
            kit::themed_button(c, pal, tx0, iy + 4, tw, 26, &tab.title, if active { State::Selected } else { State::Normal });
            tx0 += tw + 4;
        }
        let mut px = ix + iw - total_pills;
        for (idx, (lbl, st)) in pills.iter().enumerate() {
            let pw = pill_widths[idx];
            kit::themed_button(c, pal, px, iy + 4, pw, 26, lbl, *st);
            px += pw + 4;
        }

        // 2. Breadcrumbs + Search bar
        let by = iy + 38;
        let disp = self.format_display_path(path);
        let crumbs = explorer::parse_breadcrumbs(&disp);
        c.fill_rounded(ix + 8, by, iw - 184, 28, [8; 4], pal.control_bg(), 235);
        c.stroke_rounded(ix + 8, by, iw - 184, 28, 8, 1, pal.border(false), 200);
        let mut cx = ix + 16;
        for (i, seg) in crumbs.iter().take(6).enumerate() {
            let lbl = if i == 0 { seg.label.clone() } else { format!("> {}", seg.label) };
            let sw = tx::measure(&lbl, Face::Semibold, 12) + 8;
            if cx + sw > ix + iw - 184 { break; }
            tx::draw(c, cx, by + 6, &lbl, Face::Semibold, 12, if i + 1 == crumbs.len() { pal.accent } else { pal.text });
            cx += sw;
        }
        // Search filter box
        let sx = ix + iw - 170;
        c.fill_rounded(sx, by, 162, 28, [8; 4], pal.control_bg(), 235);
        c.stroke_rounded(sx, by, 162, 28, 8, 1, if self.search_active { pal.focus_ring() } else { pal.border(false) }, 220);
        let q = self.view.search_query.as_str();
        tx::draw_fit(c, sx + 10, by + 6, if q.is_empty() { "Filter\u{2026}" } else { q }, Face::Regular, 12, if q.is_empty() { pal.text2 } else { pal.text }, 142);

        // 3. Left Mounted Drives Sidebar (real volumes from crate::fs::foreign::drives())
        let body_y = iy + 72;
        let foot_h = if self.show_transfers { 94 } else { 30 };
        let body_h = (ih - 72 - foot_h).max(60);
        let side_w = 154.min(iw / 4);
        c.fill(ix, body_y, side_w, body_h, pal.control_bg());
        c.fill(ix + side_w, body_y, 1, body_h, pal.divider());
        tx::draw(c, ix + 10, body_y + 6, "Volumes", Face::Semibold, 12, pal.text2);
        let drives = crate::fs::foreign::drives();
        for (di, d) in drives.iter().take(((body_h - 26) / 42).max(1) as usize).enumerate() {
            let dy = body_y + 26 + di as i32 * 42;
            brand::draw_icon(c, IconId::DriveInternal, 16, ix + 10, dy + 2, &ipal);
            let dlbl = match d.letter { Some(ch) => format!("{}: {}", ch, d.vol.fs), None => format!("{}", d.vol.fs) };
            tx::draw_fit(c, ix + 30, dy, &dlbl, Face::Semibold, 12, pal.text, side_w - 36);
            let usage = if d.vol.disk == usize::MAX {
                crate::fs::persist::usage().filter(|u| u.1 > 0).map(|(u, t)| (u * 4096, t * 4096))
            } else {
                crate::fs::foreign::usage(d.vol.disk, d.vol.part)
            };
            if let Some((used, total)) = usage {
                let pm = hkos_kernel::drive_letters::used_permille(used, total);
                kit::themed_progress(c, pal, ix + 10, dy + 20, side_w - 20, (pm as i32 * 256 / 1000).clamp(0, 256));
                tx::draw_fit(c, ix + 10, dy + 27, &hkos_kernel::drive_letters::space_text(used, total), Face::Regular, 10, pal.text2, side_w - 18);
            } else {
                let cap = hkos_kernel::drive_letters::size_text(d.vol.sectors);
                tx::draw_fit(c, ix + 10, dy + 18, &if d.vol.fs == "RAM" { String::from("Volatile RAM") } else { cap }, Face::Regular, 10, pal.text2, side_w - 18);
            }
        }

        // 4. Primary File List / Read-Only Disk Info / Safe Preview / Dual Pane
        let list_x = ix + side_w + 6;
        let list_w = iw - side_w - 12;
        if self.show_disks {
            c.fill_rounded(list_x, body_y, list_w, body_h, [10; 4], pal.control_bg(), 235);
            c.stroke_rounded(list_x, body_y, list_w, body_h, 10, 1, pal.border(false), 200);
            tx::draw(c, list_x + 12, body_y + 10, "Disk & Partition Manager (HKUX-05-10)", Face::Semibold, 14, pal.accent);
            tx::draw_fit(c, list_x + 12, body_y + 30, "Target serial/capacity/gen confirm required; resize & foreign-FS convert honestly disabled.", Face::Regular, 11, pal.warning, list_w - 24);
            for (di, d) in drives.iter().take(((body_h - 60) / 34).max(1) as usize).enumerate() {
                let ry = body_y + 54 + di as i32 * 34;
                let cap = if d.vol.fs == "RAM" { String::from("Volatile RAM") } else { hkos_kernel::drive_letters::size_text(d.vol.sectors) };
                let letter = d.letter.map(|ch| format!("{}:", ch)).unwrap_or_else(|| String::from("--"));
                let access = if d.vol.writable { "RW" } else { "Read-Only" };
                let mount = d.vol.path.as_deref().unwrap_or("unmounted");
                let row = format!("{}  {}  |  {}  |  {}  |  {} ({} sectors)", letter, d.vol.fs, cap, access, mount, d.vol.sectors);
                tx::draw_fit(c, list_x + 12, ry, &row, Face::Regular, 12, pal.text, list_w - 24);
                c.fill(list_x + 12, ry + 24, list_w - 24, 1, pal.divider());
            }
        } else {
            let split_right = dual_on || self.show_preview || self.show_properties;
            let pane_w = if split_right { (list_w - 8) / 2 } else { list_w };
            self.draw_pane(c, pal, &ipal, list_x, body_y, pane_w, body_h, entries, selected, self.view.dual_pane().active_pane == PaneId::Primary);
            if self.show_properties {
                let px2 = list_x + pane_w + 8;
                c.fill_rounded(px2, body_y, pane_w, body_h, [10; 4], pal.control_bg(), 235);
                c.stroke_rounded(px2, body_y, pane_w, body_h, 10, 1, pal.border(false), 200);
                tx::draw_fit(c, px2 + 10, body_y + 8, "Properties (HKUX-05-05)", Face::Semibold, 12, pal.accent, pane_w - 20);
                c.fill(px2 + 10, body_y + 28, pane_w - 20, 1, pal.divider());
                if let Some(prop) = &self.properties {
                    let mut py = body_y + 36;
                    let summary = format!("Items: {} ({} files, {} dirs) | {}", prop.item_count, prop.file_count, prop.dir_count, hkos_kernel::drive_letters::bytes_text(prop.total_bytes));
                    tx::draw_fit(c, px2 + 10, py, &summary, Face::Semibold, 11, pal.text, pane_w - 20);
                    py += 20;
                    if let Some(it) = &prop.single_item {
                        tx::draw_fit(c, px2 + 10, py, &format!("Path: {}", it.path), Face::Regular, 11, pal.text, pane_w - 20);
                        py += 18;
                        tx::draw_fit(c, px2 + 10, py, &format!("Mode: {:04o} | Owner: {}:{} | mtime: {}", it.posix_mode, it.owner_uid, it.owner_gid, it.mtime_secs), Face::Regular, 11, pal.text2, pane_w - 20);
                        py += 18;
                        if let Some(sha) = &it.sha256_hex {
                            tx::draw_fit(c, px2 + 10, py, &format!("SHA-256: {}...", &sha[..16.min(sha.len())]), Face::Regular, 11, pal.text, pane_w - 20);
                            py += 18;
                        }
                    }
                    tx::draw_fit(c, px2 + 10, py, &format!("FS Caps: R={} W={} POSIX={}", prop.fs_caps.read, prop.fs_caps.write, prop.fs_caps.posix_mode), Face::Regular, 11, pal.text2, pane_w - 20);
                    py += 18;
                    if !prop.metadata_warnings.is_empty() {
                        tx::draw_fit(c, px2 + 10, py, &format!("Cross-FS warnings: {} ({})", prop.metadata_warnings.len(), prop.metadata_warnings[0].detail), Face::Regular, 10, pal.warning, pane_w - 20);
                    }
                } else {
                    tx::draw_fit(c, px2 + 10, body_y + 40, "Select an item to inspect properties.", Face::Regular, 11, pal.text2, pane_w - 20);
                }
            } else if self.show_preview {
                let px2 = list_x + pane_w + 8;
                c.fill_rounded(px2, body_y, pane_w, body_h, [10; 4], pal.control_bg(), 235);
                c.stroke_rounded(px2, body_y, pane_w, body_h, 10, 1, pal.border(false), 200);
                let title = if self.preview_title.is_empty() { "Safe Preview (read-only)" } else { &self.preview_title };
                tx::draw_fit(c, px2 + 10, body_y + 8, title, Face::Semibold, 12, pal.accent, pane_w - 20);
                tx::draw_fit(c, px2 + 10, body_y + 26, "Zero execution; plain text/hex + SHA-256", Face::Regular, 10, pal.text2, pane_w - 20);
                c.fill(px2 + 10, body_y + 42, pane_w - 20, 1, pal.divider());
                let body = if self.preview_body.is_empty() { "Select a file and press F6 or click Preview." } else { &self.preview_body };
                tx::draw_wrapped(c, px2 + 10, body_y + 50, pane_w - 20, (body_h - 58).max(20), body, Face::Regular, 11, pal.text);
            } else if dual_on {
                let px2 = list_x + pane_w + 8;
                c.fill(px2 - 4, body_y, 1, body_h, pal.divider());
                let sec_addr = &self.view.dual_pane().secondary_address;
                tx::draw_fit(c, px2 + 6, body_y + 4, &format!("Pane 2: {}", sec_addr), Face::Semibold, 12, pal.accent, pane_w - 12);
                self.draw_pane(c, pal, &ipal, px2, body_y + 22, pane_w, body_h - 22, &self.secondary_entries, 0, self.view.dual_pane().active_pane == PaneId::Secondary);
            }
        }

        // 5. Optional Transfer Center + Recycle Restore footer
        let fy = iy + ih - foot_h;
        c.fill(ix, fy, iw, foot_h, pal.control_bg());
        c.fill(ix, fy, iw, 1, pal.divider());
        if self.show_transfers {
            let jobs = self.transfers.jobs();
            tx::draw(c, ix + 12, fy + 6, &format!("Transfer Center ({} queued/tracked, SHA-256 verified)", jobs.len()), Face::Semibold, 12, pal.accent);
            if let Some(job) = jobs.first() {
                let pct = job.percent_x10() / 10;
                tx::draw_fit(c, ix + 12, fy + 26, &format!("Job #{} ({:?}, {:?}): {}% | {} items", job.job_id, job.kind, job.state, pct, job.items.len()), Face::Regular, 12, pal.text, iw - 24);
                kit::themed_progress(c, pal, ix + 12, fy + 48, iw - 24, (pct as i32 * 256 / 100).clamp(0, 256));
            }
            let rcnt = self.recycle.entries().iter().filter(|e| e.owner_uid == uid).count();
            tx::draw_fit(c, ix + 12, fy + 66, &format!("{} | Recycle Journal: {} items", self.status_note, rcnt), Face::Regular, 11, pal.text2, iw - 24);
        } else {
            let rcnt = self.recycle.entries().iter().filter(|e| e.owner_uid == uid).count();
            let note = if path == "/trash" || rcnt > 0 {
                format!("{} | Recycle Journal: {} restorable", self.status_note, rcnt)
            } else {
                format!("{} items | {}", entries.len(), self.status_note)
            };
            tx::draw_fit(c, ix + 12, fy + 7, &note, Face::Regular, 12, pal.text2, iw - 24);
        }
    }

    fn draw_pane(
        &self,
        c: &mut Canvas,
        pal: Colors,
        ipal: &super::brand::IconPalette,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        entries: &[(String, bool, usize)],
        selected: usize,
        _active: bool,
    ) {
        let q = self.view.search_query.to_ascii_lowercase();
        let row_h = 26;
        let vis = (h / row_h).max(1) as usize;
        let first = selected.saturating_sub(vis.saturating_sub(1)).min(entries.len().saturating_sub(vis.saturating_sub(1)));
        let mut draw_row = 0usize;
        for row_idx in 0..vis {
            let i = if row_idx == 0 { 0 } else { first + row_idx };
            if i > entries.len() { break; }
            if i > 0 && !q.is_empty() && !entries[i - 1].0.to_ascii_lowercase().contains(&q) { continue; }
            let ry = y + draw_row as i32 * row_h;
            draw_row += 1;
            if i == selected { c.fill_rounded(x, ry, w, row_h - 2, [6; 4], pal.accent, 44); }
            if i == 0 {
                brand::draw_icon(c, IconId::FolderOpen, 16, x + 6, ry + 4, ipal);
                tx::draw_fit(c, x + 28, ry + 4, ".. (Parent Folder)", Face::Regular, 13, pal.text2, w - 34);
            } else {
                let (name, dir, sz) = &entries[i - 1];
                let ic = if *dir { IconId::Folder } else if name.ends_with(".exe") || name.ends_with(".elf") { IconId::FileExecutable } else if name.ends_with(".zip") || name.ends_with(".tar") || name.ends_with(".gz") { IconId::FileArchive } else { IconId::FileText };
                brand::draw_icon(c, ic, 16, x + 6, ry + 4, ipal);
                tx::draw_fit(c, x + 28, ry + 4, name, Face::Regular, 13, pal.text, w - 104);
                let meta = if *dir { String::from("Folder") } else { hkos_kernel::drive_letters::bytes_text(*sz as u64) };
                let mw = tx::measure(&meta, Face::Regular, 11);
                tx::draw(c, x + w - 8 - mw, ry + 6, &meta, Face::Regular, 11, pal.text2);
            }
        }
    }
}
