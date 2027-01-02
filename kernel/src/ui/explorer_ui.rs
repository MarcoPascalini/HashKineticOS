// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Live M05 Next-Generation File Explorer UI (`explorer_ui.rs`):
//! Multi-tab, dual-pane toggle, Windows/POSIX breadcrumbs (`ExplorerView` + `NamespaceResolver`),
//! real mounted volumes sidebar, search filter, `TransferCenter` panel, and `RecycleJournal` restore.
use super::brand::{self, IconId};
use super::fb::Canvas;
use super::gallery::GalleryHost;
use super::kit::{self, State};
use super::text::{self as tx, Face};
use alloc::{collections::BTreeMap, format, string::String, vec, vec::Vec};
use crate::sync::SpinLock;
use hkos_kernel::explorer::{self, ExplorerView, PaneId, ViewMode};
use hkos_kernel::namespace::CallerPersona;
use hkos_kernel::theme::Colors;
use hkos_kernel::transfer_mgr::{
    FileOpAudit, RecycleJournal,
};
use hkos_kernel::namespace::CanonicalObjectId;

/// Bounded per-user LRU cache of decoded & aspect-scaled thumbnails (`<= 64` entries).
static THUMB_CACHE: SpinLock<BTreeMap<(u32, String, usize, usize), (usize, usize, Vec<u32>)>> =
    SpinLock::new(BTreeMap::new());
/// Queue of `(uid, full_path, file_size, max_dim)` jobs for the background thumbnail worker.
static THUMB_QUEUE: SpinLock<Vec<(u32, String, usize, usize)>> = SpinLock::new(Vec::new());
static THUMB_WORKER_RUNNING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

pub fn is_supported_image_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".bmp")
}

pub fn ensure_sample_images(uid: u32, dir_path: &str) {
    if !dir_path.starts_with("/home/") {
        return;
    }
    let flags = crate::fs::O_WRITE | crate::fs::O_CREATE | crate::fs::O_EXCL;
    let png_path = format!("{}/kinetic-card.png", dir_path.trim_end_matches('/'));
    if crate::fs::read_all(&png_path).is_err() {
        let bytes = hkos_kernel::preview_providers::sample_png_bytes();
        if !bytes.is_empty() {
            if let Ok(f) = crate::fs::open_as_mode(&png_path, flags, uid, uid, 0o644) {
                let _ = f.write(&bytes);
            }
        }
    }
    let jpg_path = format!("{}/horizon-photo.jpg", dir_path.trim_end_matches('/'));
    if crate::fs::read_all(&jpg_path).is_err() {
        let bytes = hkos_kernel::preview_providers::sample_jpeg_bytes();
        if !bytes.is_empty() {
            if let Ok(f) = crate::fs::open_as_mode(&jpg_path, flags, uid, uid, 0o644) {
                let _ = f.write(&bytes);
            }
        }
    }
}

extern "C" fn thumb_worker(_: u64) {
    loop {
        let next = {
            let mut q = THUMB_QUEUE.lock();
            if q.is_empty() {
                THUMB_WORKER_RUNNING.store(false, core::sync::atomic::Ordering::Release);
                break;
            }
            q.remove(0)
        };
        let (uid, full_path, sz, max_dim) = next;
        let key = (uid, full_path.clone(), sz, max_dim);
        if THUMB_CACHE.lock().contains_key(&key) {
            continue;
        }
        if let Ok(bytes) = crate::fs::open_as(&full_path, 0, uid, uid).and_then(|f| {
            let len = f.node.size().min(4 << 20);
            f.read(len)
        }) {
            if let Some((fmt, w, h, px)) = image_thumbnail_sized(&bytes, max_dim) {
                let mut cache = THUMB_CACHE.lock();
                if cache.len() >= 64 {
                    if let Some(first_k) = cache.keys().next().cloned() {
                        cache.remove(&first_k);
                    }
                }
                cache.insert(key, (w, h, px));
                drop(cache);
                crate::kprintln!(
                    "HKOS_THUMB_CACHED fmt={} path={} thumb={}x{} max_dim={}",
                    fmt, full_path, w, h, max_dim
                );
                super::desktop::wake_ui();
            }
        }
        crate::sched::yield_now();
    }
    crate::sched::exit_current(0);
}

/// Non-blocking thumbnail lookup: returns cached `(tw, th, pixels)` immediately if ready,
/// or queues a background decode job on `thumb-worker` so the UI thread never blocks on disk I/O.
pub fn cached_or_queue_thumbnail(
    uid: u32,
    full_path: &str,
    size_bytes: usize,
    max_dim: usize,
) -> Option<(usize, usize, Vec<u32>)> {
    if size_bytes == 0 || size_bytes > (4 << 20) || !is_supported_image_name(full_path) {
        return None;
    }
    let key = (uid, String::from(full_path), size_bytes, max_dim);
    if let Some(entry) = THUMB_CACHE.lock().get(&key).cloned() {
        return Some(entry);
    }
    {
        let mut q = THUMB_QUEUE.lock();
        if !q.iter().any(|(u, p, s, m)| *u == uid && p == full_path && *s == size_bytes && *m == max_dim)
            && q.len() < 32
        {
            q.push((uid, String::from(full_path), size_bytes, max_dim));
        }
    }
    if !THUMB_WORKER_RUNNING.swap(true, core::sync::atomic::Ordering::AcqRel) {
        if crate::sched::spawn_kernel("thumb-worker", thumb_worker, 0, crate::sched::PRIO_NORMAL).is_none() {
            THUMB_WORKER_RUNNING.store(false, core::sync::atomic::Ordering::Release);
        }
    }
    None
}

pub struct ExplorerHost {
    pub view: ExplorerView,
    pub persona: CallerPersona,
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
    preview_source: Option<(u32,String)>,
    thumbnail: Option<(usize, usize, Vec<u32>)>,
    pub properties: Option<hkos_kernel::explorer::PropertiesSummary>,
    pub disk_mgr: hkos_kernel::installer_ui::DiskManagerModel,
    recycled_paths: Vec<(u32,u64,String,String)>,
    pub status_note: String,
}

// Decode only uncompressed BGR/BGRX. Never allocate at source resolution.
fn bmp_thumbnail(b: &[u8]) -> Option<(usize, usize, Vec<u32>)> {
    let word = |i: usize| Some(u32::from_le_bytes(b.get(i..i+4)?.try_into().ok()?));
    if b.get(..2)? != b"BM" || word(14)? < 40 || word(30)? != 0 { return None; }
    let off = word(10)? as usize;
    if off < 14 + word(14)? as usize { return None; }
    let step = match word(26)? { 0x180001 => 3, 0x200001 => 4, _ => return None };
    let (w, signed) = (word(18)? as usize, word(22)? as i32);
    let h = signed.unsigned_abs() as usize;
    if !(1..=16384).contains(&w) || !(1..=16384).contains(&h) { return None; }
    let stride = (w * step + 3) & !3;
    let data = b.get(off..off.checked_add(stride*h)?)?;
    let scale = w.max(h).max(192);
    let (tw, th) = ((w*192/scale).max(1), (h*192/scale).max(1));
    let mut pixels = Vec::with_capacity(tw*th);
    for y in 0..th {
        let row = y*h/th;
        let base = if signed < 0 { row } else { h-1-row } * stride;
        for x in 0..tw {
            let i = base + (x*w/tw)*step;
            pixels.push(u32::from_le_bytes([data[i],data[i+1],data[i+2],0]));
        }
    }
    Some((tw, th, pixels))
}

fn image_thumbnail(b: &[u8]) -> Option<(&'static str, usize, usize, Vec<u32>)> {
    image_thumbnail_sized(b, 192)
}

fn scale_argb_thumbnail_sized(w: usize, h: usize, src: &[u32], max_dim: usize) -> Option<(usize, usize, Vec<u32>)> {
    let (tw, th, scaled) = hkos_kernel::png::scale_aspect(w, h, src, max_dim.max(1))?;
    let pixels: Vec<u32> = scaled.into_iter().map(|p| p & 0x00FF_FFFF).collect();
    Some((tw, th, pixels))
}

fn scale_argb_thumbnail(w: usize, h: usize, src: &[u32]) -> Option<(usize, usize, Vec<u32>)> {
    scale_argb_thumbnail_sized(w, h, src, 192)
}

pub fn image_thumbnail_sized(b: &[u8], max_dim: usize) -> Option<(&'static str, usize, usize, Vec<u32>)> {
    if let Some((w, h, px)) = bmp_thumbnail(b) {
        if max_dim < 192 {
            if let Some((tw, th, scaled)) = scale_argb_thumbnail_sized(w, h, &px, max_dim) {
                return Some(("Bitmap", tw, th, scaled));
            }
        }
        return Some(("Bitmap", w, h, px));
    }
    if b.len() >= 8 && &b[..8] == b"\x89PNG\r\n\x1a\n" {
        if let Some((w, h, px)) = hkos_kernel::png::decode(b) {
            if let Some((tw, th, scaled)) = scale_argb_thumbnail_sized(w, h, &px, max_dim) {
                return Some(("PNG", tw, th, scaled));
            }
        }
    }
    if b.len() >= 3 && b[0] == 0xFF && b[1] == 0xD8 && b[2] == 0xFF {
        if let Some((w, h, px)) = hkos_kernel::jpeg::decode(b) {
            if let Some((tw, th, scaled)) = scale_argb_thumbnail_sized(w, h, &px, max_dim) {
                return Some(("JPEG", tw, th, scaled));
            }
        }
    }
    None
}

fn drive_icon(v: &hkos_kernel::drive_letters::Volume) -> IconId {
    use hkos_kernel::drive_letters::MediumKind;
    if v.medium == MediumKind::Optical || v.fs.starts_with("ISO9660") { IconId::DriveOptical }
    else if v.medium == MediumKind::Removable { IconId::DriveUsb }
    else { IconId::DriveInternal }
}
fn drive_medium_label(v: &hkos_kernel::drive_letters::Volume) -> &'static str {
    use hkos_kernel::drive_letters::MediumKind;
    match v.medium {
        MediumKind::Optical => "Optical",
        MediumKind::Removable => "Removable",
        MediumKind::Network => "Network",
        MediumKind::Fixed => "Fixed",
        MediumKind::Unknown => "Unknown",
    }
}
fn file_icon(name: &str) -> IconId {
    let ext = name.rsplit_once('.').map_or("",|(_,e)|e);
    let is = |kinds: &[&str]| kinds.iter().any(|e|ext.eq_ignore_ascii_case(e));
    if is(&["bmp","png","jpg","jpeg","gif","webp","svg"]) { IconId::FileImage }
    else if is(&["wav","ogg","mp3","flac"]) { IconId::FileAudio }
    else if is(&["mp4","avi","mkv","webm"]) { IconId::FileVideo }
    else if is(&["exe","elf","msi","com"]) { IconId::FileExecutable }
    else if is(&["deb","zip","tar","gz","xz","rar","7z","iso"]) { IconId::FileArchive }
    else if is(&["rs","py","c","cpp","sh","json","js","html"]) { IconId::FileCode }
    else if is(&["txt","md","log","ini","conf","csv"]) { IconId::FileText }
    else { IconId::FileGeneric }
}

impl ExplorerHost {
    pub fn new() -> Self {
        let mut view = ExplorerView::new("/", Vec::new());
        let _ = view.open_tab("/home/user/Documents");
        let _ = view.switch_tab(1);
        Self {
            view,
            persona: CallerPersona::Native,
            audit: FileOpAudit::new(64),
            recycle: RecycleJournal::new(64),
            show_transfers: false,
            show_preview: false,
            show_properties: false,
            show_disks: false,
            search_active: false,
            secondary_entries: Vec::new(),
            preview_title: String::new(),
            preview_body: String::new(), thumbnail: None, preview_source: None,
            properties: None,
            disk_mgr: hkos_kernel::installer_ui::DiskManagerModel::new(Vec::new()),
            recycled_paths: Vec::new(),
            status_note: String::from("P: Props | V: Grid/List | F1: Disks | F3: Split | F4: Queue | F6: Preview | Del/R: Trash"),
        }
    }

    pub fn toggle_view_mode(&mut self) {
        self.view.view_mode = match self.view.view_mode {
            ViewMode::Details | ViewMode::List => ViewMode::Icons,
            ViewMode::Icons => ViewMode::Details,
        };
        let mode_lbl = if self.view.view_mode == ViewMode::Icons { "Grid" } else { "Details" };
        self.status_note = format!("Explorer view mode: {}", mode_lbl);
        crate::kprintln!("HKOS_EXPLORER_VIEW mode={}", mode_lbl);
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
        let fs_kind = crate::fs::foreign::fs_kind_for_path(full_path);
        let dest_fs = crate::fs::foreign::fs_kind_for_path("/home/user");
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
            Some(dest_fs),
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

    pub fn body_height(&self, ih: i32) -> i32 {
        (ih - 72 - if self.show_transfers {94} else {30}).max(60)
    }
    pub fn shortcut_hit(&self, x: i32, y: i32, iw: i32) -> Option<&'static str> {
        if x < 0 || x >= 154.min(iw / 4) || y < 96 { return None; }
        let idx = ((y - 96) / 20) as usize;
        const SHORTCUTS: [&str; 6] = [
            "/home/user",
            "/home/user/Desktop",
            "/home/user/Documents",
            "/home/user/Downloads",
            "/home/user/Pictures",
            "/usr/share/applications",
        ];
        SHORTCUTS.get(idx).copied()
    }
    pub fn volume_hit(&self, x:i32,y:i32,iw:i32,ih:i32)->Option<usize>{
        if x<0 || x>=154.min(iw/4) || y<242 {return None;}
        let index=(y-242)/42;
        (index<((self.body_height(ih)-170)/42).max(1)).then_some(index as usize)
    }
    pub fn primary_hit(&self,x:i32,y:i32,iw:i32,ih:i32,selected:usize,entries:&[(String,bool,usize)])->Option<usize>{
        let side=154.min(iw/4);
        let width=iw-side-12;
        let width=if self.view.dual_pane().enabled || self.show_preview || self.show_properties {(width-8)/2} else {width};
        if self.show_disks || x<side+6 || x>=side+6+width || y<72 {return None;}
        let bh = self.body_height(ih);
        let q=self.view.search_query.to_ascii_lowercase();
        let filtered: Vec<usize> = core::iter::once(0usize)
            .chain((1..=entries.len()).filter(|&i| q.is_empty() || entries[i - 1].0.to_ascii_lowercase().contains(&q)))
            .collect();
        if self.view.view_mode == ViewMode::Icons {
            let cols = (width / 92).max(1) as usize;
            let rows = (bh / 84).max(1) as usize;
            let vis = cols * rows;
            let sel_pos = filtered.iter().position(|&idx| idx == selected).unwrap_or(0);
            let first = (sel_pos / vis) * vis;
            let cx = ((x - (side + 6)) / 92) as usize;
            let cy = ((y - 72) / 84) as usize;
            if cx >= cols || cy >= rows { return None; }
            return filtered.get(first + cy * cols + cx).copied();
        }
        let visible=(bh/26).max(1) as usize;
        let row=((y-72)/26) as usize;
        if row>=visible {return None;}
        if row==0 {return Some(0);}
        let start=super::desktop::file_first(selected,entries.len(),visible);
        (start+1..start+visible).filter(|i| entries.get(i-1).is_some_and(|e| q.is_empty() || e.0.to_ascii_lowercase().contains(&q))).nth(row-1)
    }

    pub fn pill_hit(&self, rx: i32, ry: i32, iw: i32) -> Option<usize> {
        if !(4..=30).contains(&ry) {
            return None;
        }
        let persona_lbl = self.persona_label();
        let view_lbl = if self.view.view_mode == ViewMode::Icons { "Grid" } else { "List" };
        let labels = [view_lbl, "Split", "Queue", "Preview", "Disks", persona_lbl];
        let mut widths = [0i32; 6];
        let mut total = 4i32;
        for (idx, lbl) in labels.iter().enumerate() {
            let pw = (tx::measure(lbl, Face::Semibold, 12) + 18).max(44);
            widths[idx] = pw;
            total += pw + 4;
        }
        let mut px = iw - total;
        for (idx, &pw) in widths.iter().enumerate() {
            if rx >= px && rx < px + pw {
                return Some(idx);
            }
            px += pw + 4;
        }
        None
    }

    pub fn tab_hit(&self, rx: i32, ry: i32, iw: i32) -> Option<u64> {
        if !(4..=30).contains(&ry) {
            return None;
        }
        let persona_lbl = self.persona_label();
        let view_lbl = if self.view.view_mode == ViewMode::Icons { "Grid" } else { "List" };
        let labels = [view_lbl, "Split", "Queue", "Preview", "Disks", persona_lbl];
        let mut total_pills = 4i32;
        for lbl in labels {
            total_pills += (tx::measure(lbl, Face::Semibold, 12) + 18).max(44) + 4;
        }
        let mut tx0 = 8i32;
        for tab in self.view.tabs() {
            let tw = (tx::measure(&tab.title, Face::Semibold, 12) + 20).clamp(60, 120);
            if tx0 + tw > iw - total_pills - 4 {
                break;
            }
            if rx >= tx0 && rx < tx0 + tw {
                return Some(tab.tab_id);
            }
            tx0 += tw + 4;
        }
        None
    }

    pub fn breadcrumb_hit(&self, rx: i32, ry: i32, iw: i32, path: &str) -> Option<String> {
        if !(38..=66).contains(&ry) || rx < 8 || rx >= iw - 176 {
            return None;
        }
        let disp = self.format_display_path(path);
        let crumbs = explorer::parse_breadcrumbs(&disp);
        let mut cx = 16i32;
        for (i, seg) in crumbs.iter().take(6).enumerate() {
            let lbl = if i == 0 { seg.label.clone() } else { format!("> {}", seg.label) };
            let sw = tx::measure(&lbl, Face::Semibold, 12) + 8;
            if cx + sw > iw - 176 {
                break;
            }
            if rx >= cx && rx < cx + sw {
                let target = if seg.target_path.starts_with("C:\\") {
                    let rest = seg.target_path[2..].replace('\\', "/");
                    if rest.is_empty() { String::from("/") } else { rest }
                } else {
                    seg.target_path.clone()
                };
                return Some(target);
            }
            cx += sw;
        }
        None
    }

    pub fn search_box_hit(&self, rx: i32, ry: i32, iw: i32) -> bool {
        (38..=66).contains(&ry) && rx >= iw - 170 && rx < iw - 8
    }

    pub fn toggle_transfers(&mut self) {
        self.show_transfers = !self.show_transfers;
        crate::kprintln!(
            "HKOS_EXPLORER_TRANSFERS visible={} jobs={}",
            self.show_transfers,
            super::desktop::active_transfers(super::desktop::session_uid())
        );
    }

    pub fn load_preview(&mut self, full_path: &str, is_dir: bool) {
        self.thumbnail = None;
        self.preview_source = Some((super::desktop::session_uid(),full_path.into()));
        self.preview_title = String::from(full_path.rsplit('/').next().unwrap_or(full_path));
        crate::kprintln!("HKOS_EXPLORER_PREVIEW path={} is_dir={} title={}", full_path, is_dir, self.preview_title);
        if is_dir {
            self.preview_body = format!("Directory: {}\nUse double-click or Enter to open.", full_path);
            return;
        }
        let uid = super::desktop::session_uid();
        match crate::fs::open_as(full_path,0,uid,uid).and_then(|f| {
            let len = f.node.size();
            let lower = self.preview_title.to_ascii_lowercase();
            let is_img = lower.ends_with(".bmp") || lower.ends_with(".png") || lower.ends_with(".jpg") || lower.ends_with(".jpeg");
            let cap = if is_img && len <= (8 << 20) { len } else { 4096 };
            f.read(cap).map(|data|(len,data))
        }) {
            Ok((len,bytes)) => {
                if let Some((fmt, w, h, pixels)) = image_thumbnail(&bytes) {
                    crate::kprintln!("HKOS_IMAGE_PREVIEW fmt={} {}x{} bytes={}", fmt, w, h, len);
                    if fmt == "Bitmap" {
                        crate::kprintln!("HKOS_BMP_PREVIEW {}x{} bytes={}",w,h,len);
                    }
                    self.thumbnail = Some((w,h,pixels));
                    self.preview_body = format!("{} | {} bytes", fmt, len);
                    return;
                }
                let head = &bytes[..bytes.len().min(320)];
                let is_text = core::str::from_utf8(head).map_or_else(|e|e.error_len().is_none(), |_|true)
                    && head.iter().all(|&b| matches!(b,9|10|13|32..=255));
                let body = if is_text {
                    String::from_utf8_lossy(head).into_owned()
                } else {
                    let mut hex = String::from("[Binary — safe read-only hex preview]\n");
                    for b in head.iter().take(48) { hex.push_str(&format!("{:02x} ", b)); }
                    hex
                };
                self.preview_body = format!("{} bytes | First {} bytes\n\n{}", len, if is_text {head.len()} else {head.len().min(48)}, body);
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

    pub fn recycle_vfs(&mut self, uid: u32, dir: &str, name: &str) -> bool {
        let src = format!("{}/{}", dir.trim_end_matches('/'), name);
        if crate::fs::lookup("/trash").is_err() { let _ = crate::fs::mkdir_as_mode("/trash", 0, 0, 0o777); }
        for n in 0..100 {
            let dst=if n==0 {format!("/trash/{}",name)} else {format!("/trash/{}-{}",n,name)};
            match crate::fs::rename_file_as(&src,&dst,uid,uid,true) {
                Ok(())=>{
                    self.record_recycle(uid,&src,&dst,0,crate::time::uptime_ms());
                    crate::kprintln!("HKOS_EXPLORER_RECYCLED src={}",src);
                    return true;
                }
                Err(crate::fs::FsError::Exists)=>continue,
                Err(_)=>return false,
            }
        }
        false
    }

    pub fn restore_latest_vfs(&mut self,uid:u32)->bool {
        let Some(pos)=self.recycled_paths.iter().rposition(|r|r.0==uid) else{return false};
        let (_,id,orig,trash)=&self.recycled_paths[pos];
        if crate::fs::rename_file_as(trash,orig,uid,uid,true).is_err(){return false;}
        let _=self.recycle.restore(uid,*id,&[1],&[],None);
        self.status_note=format!("Restored {} from Recycle Bin",orig);
        crate::kprintln!("HKOS_EXPLORER_RESTORED path={}",orig);
        self.recycled_paths.remove(pos);
        true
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
        let (id,_) = self.recycle.recycle(
            &mut self.audit,
            uid,
            CanonicalObjectId { mount_id: 1, object_id: now_ms },
            orig_path,
            size,
            None,
            now_ms,
        );
        self.recycled_paths.retain(|r|self.recycle.entries().iter().any(|e|e.recycle_id==r.1));
        self.recycled_paths.push((uid,id,String::from(orig_path),String::from(_trash_path)));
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
        let grid_on = self.view.view_mode == ViewMode::Icons;
        let view_lbl = if grid_on { "Grid" } else { "List" };
        let persona_lbl = self.persona_label();
        let pills: [(&str, State); 6] = [
            (view_lbl, if grid_on { State::Selected } else { State::Normal }),
            ("Split", if dual_on { State::Selected } else { State::Normal }),
            ("Queue", if self.show_transfers { State::Selected } else { State::Normal }),
            ("Preview", if self.show_preview { State::Selected } else { State::Normal }),
            ("Disks", if self.show_disks { State::Selected } else { State::Normal }),
            (persona_lbl, State::Normal),
        ];
        let mut pill_widths = [0i32; 6];
        let mut total_pills = 4i32;
        for (idx, (lbl, _)) in pills.iter().enumerate() {
            let pw = (tx::measure(lbl, Face::Semibold, 12) + 18).max(44);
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

        // 3. Left Quick Access & Mounted Drives Sidebar
        let body_y = iy + 72;
        let foot_h = if self.show_transfers { 94 } else { 30 };
        let body_h = self.body_height(ih);
        let side_w = 154.min(iw / 4);
        c.fill(ix, body_y, side_w, body_h, pal.control_bg());
        c.fill(ix + side_w, body_y, 1, body_h, pal.divider());
        tx::draw(c, ix + 10, body_y + 6, "Quick Access", Face::Semibold, 11, pal.text2);
        const SHORTCUTS: [(&str, &str); 6] = [
            ("Home", "/home/user"),
            ("Desktop", "/home/user/Desktop"),
            ("Documents", "/home/user/Documents"),
            ("Downloads", "/home/user/Downloads"),
            ("Pictures", "/home/user/Pictures"),
            ("Applications", "/usr/share/applications"),
        ];
        for (si, (label, target)) in SHORTCUTS.iter().enumerate() {
            let sy = body_y + 24 + si as i32 * 20;
            if path == *target {
                c.fill_rounded(ix + 6, sy, side_w - 12, 18, [5; 4], pal.accent, 38);
            }
            tx::draw_fit(c, ix + 12, sy + 2, label, if path == *target { Face::Semibold } else { Face::Regular }, 11, pal.text, side_w - 20);
        }
        let vol_y = body_y + 150;
        c.fill(ix + 8, vol_y - 4, side_w - 16, 1, pal.divider());
        tx::draw(c, ix + 10, vol_y, "Volumes", Face::Semibold, 11, pal.text2);
        let drives = crate::fs::foreign::drives();
        for (di, d) in drives.iter().take(((body_h - 170) / 42).max(1) as usize).enumerate() {
            let dy = vol_y + 20 + di as i32 * 42;
            if d.vol.path.as_deref() == Some(path) {
                c.fill_rounded(ix + 6, dy - 2, side_w - 12, 40, [6; 4], pal.accent, 28);
            }
            brand::draw_icon(c, drive_icon(&d.vol), 16, ix + 10, dy + 2, &ipal);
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
                let free = crate::fs::foreign::usage(d.vol.disk, d.vol.part)
                    .map(|(used, total)| format!("  |  {}", hkos_kernel::drive_letters::space_text(used, total)))
                    .unwrap_or_default();
                let row = format!("{}  {}  |  {}  |  {}  |  {}  |  {} ({} sectors){}", letter, d.vol.fs, drive_medium_label(&d.vol), cap, access, mount, d.vol.sectors, free);
                tx::draw_fit(c, list_x + 12, ry, &row, Face::Regular, 12, pal.text, list_w - 24);
                c.fill(list_x + 12, ry + 24, list_w - 24, 1, pal.divider());
            }
        } else {
            let split_right = dual_on || self.show_preview || self.show_properties;
            let pane_w = if split_right { (list_w - 8) / 2 } else { list_w };
            self.draw_pane(c, pal, &ipal, list_x, body_y, pane_w, body_h, path, entries, selected, uid, self.view.dual_pane().active_pane == PaneId::Primary);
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
                        tx::draw_fit(c, px2 + 10, py, &format!("FS: {:?} | Mode: {:04o} | Owner: {}:{} | mtime: {}", it.fs_kind, it.posix_mode, it.owner_uid, it.owner_gid, it.mtime_secs), Face::Regular, 11, pal.text2, pane_w - 20);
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
                let matches_selection = selected.checked_sub(1).and_then(|i| entries.get(i)).is_some_and(|(name,_,_)|
                    self.preview_source.as_ref().is_some_and(|(owner,source)| *owner == uid &&
                        source.rsplit_once('/').is_some_and(|(dir,file)|dir == path.trim_end_matches('/') && file == name)));
                let title = if !matches_selection || self.preview_title.is_empty() { "Safe Preview (read-only)" } else { &self.preview_title };
                tx::draw_fit(c, px2 + 10, body_y + 8, title, Face::Semibold, 12, pal.accent, pane_w - 20);
                tx::draw_fit(c, px2 + 10, body_y + 26, "Read only  |  PNG, JPEG, Bitmap, text or binary", Face::Regular, 10, pal.text2, pane_w - 20);
                c.fill(px2 + 10, body_y + 42, pane_w - 20, 1, pal.divider());
                let body = if !matches_selection || self.preview_body.is_empty() { "Select a file and press F6 or click Preview." } else { &self.preview_body };
                if let Some((w,h,pixels)) = self.thumbnail.as_ref().filter(|_| matches_selection) {
                    let scale = ((pane_w-20).max(0) as usize * 1024 / w).min((body_h-90).max(0) as usize * 1024 / h).min(1024);
                    let (dw,dh) = (w*scale/1024,h*scale/1024);
                    for y in 0..dh { for x in 0..dw {
                        c.put(px2+(pane_w-dw as i32)/2+x as i32,body_y+78+y as i32,pixels[(y*h/dh)*w+x*w/dw]);
                    }}
                }
                tx::draw_wrapped(c, px2 + 10, body_y + 50, pane_w - 20, (body_h - 58).max(20), body, Face::Regular, 11, pal.text);
            } else if dual_on {
                let px2 = list_x + pane_w + 8;
                c.fill(px2 - 4, body_y, 1, body_h, pal.divider());
                let sec_addr = &self.view.dual_pane().secondary_address;
                tx::draw_fit(c, px2 + 6, body_y + 4, &format!("Pane 2: {}", sec_addr), Face::Semibold, 12, pal.accent, pane_w - 12);
                self.draw_pane(c, pal, &ipal, px2, body_y + 22, pane_w, body_h - 22, sec_addr, &self.secondary_entries, 0, uid, self.view.dual_pane().active_pane == PaneId::Secondary);
            }
        }

        // 5. Optional Transfer Center + Recycle Restore footer
        let fy = iy + ih - foot_h;
        c.fill(ix, fy, iw, foot_h, pal.control_bg());
        c.fill(ix, fy, iw, 1, pal.divider());
        if self.show_transfers {
            let summary = super::desktop::transfer_summary(uid);
            for (row, line) in summary.lines().take(3).enumerate() {
                tx::draw_fit(c, ix+12, fy+5+row as i32*19, line, Face::Regular, 12, pal.text, iw-24);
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
        dir_path: &str,
        entries: &[(String, bool, usize)],
        selected: usize,
        uid: u32,
        _active: bool,
    ) {
        let q = self.view.search_query.to_ascii_lowercase();
        let base_dir = dir_path.trim_end_matches('/');
        if self.view.view_mode == ViewMode::Icons {
            let filtered: Vec<usize> = core::iter::once(0usize)
                .chain((1..=entries.len()).filter(|&i| q.is_empty() || entries[i - 1].0.to_ascii_lowercase().contains(&q)))
                .collect();
            let cols = (w / 92).max(1) as usize;
            let rows = (h / 84).max(1) as usize;
            let vis = cols * rows;
            let sel_pos = filtered.iter().position(|&idx| idx == selected).unwrap_or(0);
            let first = (sel_pos / vis) * vis;
            for (cell_idx, &i) in filtered.iter().skip(first).take(vis).enumerate() {
                let cx = x + (cell_idx % cols) as i32 * 92;
                let cy = y + (cell_idx / cols) as i32 * 84;
                if i == selected {
                    c.fill_rounded(cx + 2, cy + 2, 88, 80, [8; 4], pal.accent, 48);
                    c.stroke_rounded(cx + 2, cy + 2, 88, 80, 8, 1, pal.focus_ring(), 230);
                }
                if i == 0 {
                    brand::draw_icon(c, IconId::FolderOpen, 32, cx + 30, cy + 10, ipal);
                    tx::draw_center(c, cx + 46, cy + 50, 84, "..", Face::Semibold, 12, pal.text2);
                } else {
                    let (name, dir, sz) = &entries[i - 1];
                    let full = if base_dir.is_empty() { format!("/{}", name) } else { format!("{}/{}", base_dir, name) };
                    if !*dir && is_supported_image_name(name) {
                        if let Some((tw, th, px)) = cached_or_queue_thumbnail(uid, &full, *sz, 48) {
                            let ox = cx + 46 - (tw as i32) / 2;
                            let oy = cy + 26 - (th as i32) / 2;
                            c.stroke_rounded(ox - 1, oy - 1, tw as i32 + 2, th as i32 + 2, 4, 1, pal.border(false), 200);
                            for py in 0..th {
                                for px_x in 0..tw {
                                    c.put(ox + px_x as i32, oy + py as i32, px[py * tw + px_x]);
                                }
                            }
                        } else {
                            brand::draw_icon(c, IconId::FileImage, 32, cx + 30, cy + 10, ipal);
                        }
                    } else {
                        let ic = if *dir { IconId::Folder } else { file_icon(name) };
                        brand::draw_icon(c, ic, 32, cx + 30, cy + 10, ipal);
                    }
                    tx::draw_center(c, cx + 46, cy + 52, 84, name, Face::Regular, 11, pal.text);
                    let meta = if *dir { String::from("Folder") } else { hkos_kernel::drive_letters::bytes_text(*sz as u64) };
                    tx::draw_center(c, cx + 46, cy + 66, 84, &meta, Face::Regular, 10, pal.text2);
                }
            }
            return;
        }
        let row_h = 26;
        let vis = (h / row_h).max(1) as usize;
        let first = super::desktop::file_first(selected,entries.len(),vis);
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
                let full = if base_dir.is_empty() { format!("/{}", name) } else { format!("{}/{}", base_dir, name) };
                let mut drew_thumb = false;
                if !*dir && is_supported_image_name(name) {
                    if let Some((tw, th, px)) = cached_or_queue_thumbnail(uid, &full, *sz, 16) {
                        let ox = x + 6 + (16 - tw as i32) / 2;
                        let oy = ry + 4 + (16 - th as i32) / 2;
                        for py in 0..th {
                            for px_x in 0..tw {
                                c.put(ox + px_x as i32, oy + py as i32, px[py * tw + px_x]);
                            }
                        }
                        drew_thumb = true;
                    }
                }
                if !drew_thumb {
                    let ic = if *dir { IconId::Folder } else { file_icon(name) };
                    brand::draw_icon(c, ic, 16, x + 6, ry + 4, ipal);
                }
                tx::draw_fit(c, x + 28, ry + 4, name, Face::Regular, 13, pal.text, w - 104);
                let meta = if *dir { String::from("Folder") } else { hkos_kernel::drive_letters::bytes_text(*sz as u64) };
                let mw = tx::measure(&meta, Face::Regular, 11);
                tx::draw(c, x + w - 8 - mw, ry + 6, &meta, Face::Regular, 11, pal.text2);
            }
        }
    }
}
