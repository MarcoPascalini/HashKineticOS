//! Windows-style File Explorer view model (`no_std` + `alloc`).
//! Supports Back/Forward/Up/Refresh navigation, editable address bar, search filter,
//! sidebar quick-access + drive list, view modes, and clipboard/toolbar actions.

extern crate alloc;

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

/// Display layout mode for the main file pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    Icons,
    List,
    Details,
}

/// Supported archive formats for Explorer compression/extraction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveFormat {
    Zip,
    TarGz,
}

impl ArchiveFormat {
    /// File extension including leading dot.
    pub fn extension(self) -> &'static str {
        match self {
            ArchiveFormat::Zip => ".zip",
            ArchiveFormat::TarGz => ".tar.gz",
        }
    }
}

/// Toolbar actions supported by the Explorer view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolbarAction {
    NewFolder(String),
    Copy,
    Cut,
    Paste,
    Rename(String),
    Delete,
    Archive(ArchiveFormat),
    ExtractHere,
    Properties,
}

/// Right-click context menu actions for Explorer items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextMenuAction {
    Open,
    Copy,
    Cut,
    Paste,
    Rename,
    Delete,
    Archive(ArchiveFormat),
    ExtractHere,
    SetAsWallpaper,
    Properties,
}

/// Clipboard operation kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardOp {
    Copy,
    Cut,
}

/// Staged clipboard payload for Copy/Cut/Paste.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardState {
    pub op: ClipboardOp,
    pub source_dir: String,
    pub item_name: String,
}

/// Sidebar drive entry with capacity accounting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriveEntry {
    pub letter: char,
    pub label: String,
    pub fs_type: String,
    pub used_bytes: u64,
    pub total_bytes: u64,
}

impl DriveEntry {
    /// Remaining free bytes using checked subtraction.
    pub fn free_bytes(&self) -> u64 {
        self.total_bytes.checked_sub(self.used_bytes).unwrap_or(0)
    }
}

/// File or folder item displayed in the current directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub is_dir: bool,
    pub size_bytes: u64,
}

/// Outcome of a toolbar or context-menu action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionResult {
    Ok,
    Opened(String),
    RenamePrompt(usize),
    Archived(String),
    Extracted(String),
    WallpaperSet(String),
    Properties(FileEntry),
    NotSelected,
    EmptyClipboard,
    InvalidName,
    UnsupportedItem,
}

/// Default Windows-style quick-access sidebar locations.
pub const QUICK_ACCESS: [&str; 6] = [
    "Desktop",
    "Documents",
    "Downloads",
    "Apps",
    "/home",
    "Recycle Bin",
];

/// Stateful Windows-style File Explorer model.
#[derive(Clone, Debug)]
pub struct ExplorerView {
    pub address_bar: String,
    pub search_query: String,
    pub view_mode: ViewMode,
    pub drives: Vec<DriveEntry>,
    pub entries: Vec<FileEntry>,
    pub selected: Option<usize>,
    pub selected_indices: Vec<usize>,
    pub clipboard: Option<ClipboardState>,
    pub refresh_count: u64,
    pub dir_window: VirtualDirWindow,
    history: Vec<String>,
    history_idx: usize,
    tabs: Vec<ExplorerTab>,
    active_tab_id: u64,
    next_tab_id: u64,
    dual_pane: DualPaneState,
    saved_searches: Vec<SavedSearchView>,
    next_search_id: u64,
}

impl ExplorerView {
    /// Create a new Explorer view rooted at `initial_path` with sidebar drives.
    pub fn new(initial_path: &str, drives: Vec<DriveEntry>) -> Self {
        let start = normalize_address(initial_path);
        let initial_tab = ExplorerTab {
            tab_id: 1,
            title: tab_title_for(&start),
            address: start.clone(),
            view_mode: ViewMode::Details,
            search_query: String::new(),
            history: vec![start.clone()],
            history_idx: 0,
        };
        Self {
            address_bar: start.clone(),
            search_query: String::new(),
            view_mode: ViewMode::Details,
            drives,
            entries: Vec::new(),
            selected: None,
            selected_indices: Vec::new(),
            clipboard: None,
            refresh_count: 0,
            dir_window: VirtualDirWindow::new(DEFAULT_VIRTUAL_PAGE_SIZE),
            history: vec![start.clone()],
            history_idx: 0,
            tabs: vec![initial_tab],
            active_tab_id: 1,
            next_tab_id: 2,
            dual_pane: DualPaneState::disabled(&start),
            saved_searches: Vec::new(),
            next_search_id: 1,
        }
    }

    /// Navigate to a new address (e.g. `C:\`, `D:\`, `/home`, `Apps`, `Desktop`).
    pub fn navigate(&mut self, target: &str) {
        let next = normalize_address(target);
        if next.is_empty() || next == self.address_bar {
            return;
        }
        let trunc_len = self.history_idx.checked_add(1).unwrap_or(self.history.len());
        self.history.truncate(trunc_len);
        self.history.push(next.clone());
        self.history_idx = self.history.len().saturating_sub(1);
        self.address_bar = next;
        self.clear_selection();
        let _ = self.dir_window.begin_scan();
        self.sync_active_tab();
    }

    /// Navigate backward in history.
    pub fn back(&mut self) -> bool {
        let Some(prev_idx) = self.history_idx.checked_sub(1) else {
            return false;
        };
        self.history_idx = prev_idx;
        self.address_bar = self.history[self.history_idx].clone();
        self.clear_selection();
        let _ = self.dir_window.begin_scan();
        self.sync_active_tab();
        true
    }

    /// Navigate forward in history.
    pub fn forward(&mut self) -> bool {
        let Some(next_idx) = self.history_idx.checked_add(1) else {
            return false;
        };
        if next_idx >= self.history.len() {
            return false;
        }
        self.history_idx = next_idx;
        self.address_bar = self.history[self.history_idx].clone();
        self.clear_selection();
        let _ = self.dir_window.begin_scan();
        self.sync_active_tab();
        true
    }

    /// Navigate to the parent directory if one exists.
    pub fn up(&mut self) -> bool {
        let Some(parent) = parent_address(&self.address_bar) else {
            return false;
        };
        self.navigate(&parent);
        true
    }

    /// Trigger a directory refresh, incrementing the monotonic refresh counter.
    pub fn refresh(&mut self) -> u64 {
        self.refresh_count = self.refresh_count.checked_add(1).unwrap_or(u64::MAX);
        let _ = self.dir_window.begin_scan();
        self.refresh_count
    }

    /// Set the case-insensitive search filter query.
    pub fn set_search_query(&mut self, query: &str) {
        self.search_query = query.trim().to_string();
    }

    /// Return entries matching `search_query` (case-insensitive ASCII substring).
    pub fn visible_entries(&self) -> Vec<&FileEntry> {
        if self.search_query.is_empty() {
            return self.entries.iter().collect();
        }
        let needle = self.search_query.to_ascii_lowercase();
        self.entries
            .iter()
            .filter(|e| e.name.to_ascii_lowercase().contains(&needle))
            .collect()
    }

    /// Select a single entry by index, replacing any previous selection.
    pub fn select_single(&mut self, idx: usize) -> bool {
        if idx >= self.entries.len() {
            return false;
        }
        self.selected = Some(idx);
        self.selected_indices.clear();
        self.selected_indices.push(idx);
        true
    }

    /// Toggle an entry's membership in the multi-selection (Ctrl+Click).
    pub fn toggle_select_ctrl(&mut self, idx: usize) -> bool {
        if idx >= self.entries.len() {
            return false;
        }
        if let Some(pos) = self.selected_indices.iter().position(|&i| i == idx) {
            self.selected_indices.remove(pos);
        } else {
            self.selected_indices.push(idx);
            self.selected_indices.sort_unstable();
        }
        self.selected = self.selected_indices.last().copied();
        true
    }

    /// Select a contiguous inclusive range from the anchor to `target` (Shift+Click).
    pub fn select_range_shift(&mut self, target: usize) -> bool {
        if target >= self.entries.len() {
            return false;
        }
        let anchor = self.selected.filter(|&i| i < self.entries.len()).unwrap_or(target);
        let lo = anchor.min(target);
        let hi = anchor.max(target);
        self.selected_indices = (lo..=hi).collect();
        self.selected = Some(target);
        true
    }

    /// Select all entries in the current directory (Ctrl+A).
    pub fn select_all(&mut self) {
        self.selected_indices = (0..self.entries.len()).collect();
        self.selected = self.selected_indices.last().copied();
    }

    /// Clear all selected entries.
    pub fn clear_selection(&mut self) {
        self.selected = None;
        self.selected_indices.clear();
    }

    fn effective_selection(&self) -> Vec<usize> {
        let mut idxs: Vec<usize> = self
            .selected_indices
            .iter()
            .copied()
            .filter(|&i| i < self.entries.len())
            .collect();
        if idxs.is_empty() {
            if let Some(i) = self.selected.filter(|&i| i < self.entries.len()) {
                idxs.push(i);
            }
        }
        idxs.sort_unstable();
        idxs.dedup();
        idxs
    }

    /// Execute a toolbar action against the current selection and clipboard.
    pub fn apply_action(&mut self, action: ToolbarAction) -> ActionResult {
        match action {
            ToolbarAction::NewFolder(name) => {
                let clean = name.trim();
                if clean.is_empty() || clean.contains('/') || clean.contains('\\') {
                    return ActionResult::InvalidName;
                }
                self.entries.push(FileEntry { name: clean.to_string(), is_dir: true, size_bytes: 0 });
                ActionResult::Ok
            }
            ToolbarAction::Copy | ToolbarAction::Cut => {
                let Some(idx) = self.effective_selection().first().copied() else {
                    return ActionResult::NotSelected;
                };
                let op = if matches!(action, ToolbarAction::Copy) { ClipboardOp::Copy } else { ClipboardOp::Cut };
                self.clipboard = Some(ClipboardState {
                    op,
                    source_dir: self.address_bar.clone(),
                    item_name: self.entries[idx].name.clone(),
                });
                ActionResult::Ok
            }
            ToolbarAction::Paste => {
                let Some(clip) = self.clipboard.clone() else {
                    return ActionResult::EmptyClipboard;
                };
                self.entries.push(FileEntry { name: clip.item_name, is_dir: false, size_bytes: 0 });
                if clip.op == ClipboardOp::Cut {
                    self.clipboard = None;
                }
                ActionResult::Ok
            }
            ToolbarAction::Rename(new_name) => {
                let clean = new_name.trim();
                if clean.is_empty() || clean.contains('/') || clean.contains('\\') {
                    return ActionResult::InvalidName;
                }
                let Some(idx) = self.effective_selection().first().copied() else {
                    return ActionResult::NotSelected;
                };
                self.entries[idx].name = clean.to_string();
                ActionResult::Ok
            }
            ToolbarAction::Delete => {
                let idxs = self.effective_selection();
                if idxs.is_empty() {
                    return ActionResult::NotSelected;
                }
                for idx in idxs.into_iter().rev() {
                    self.entries.remove(idx);
                }
                self.clear_selection();
                ActionResult::Ok
            }
            ToolbarAction::Archive(fmt) => {
                let idxs = self.effective_selection();
                if idxs.is_empty() {
                    return ActionResult::NotSelected;
                }
                let mut total_size: u64 = 0;
                for &i in &idxs {
                    total_size = total_size.checked_add(self.entries[i].size_bytes).unwrap_or(u64::MAX);
                }
                let base = if idxs.len() == 1 {
                    self.entries[idxs[0]].name.clone()
                } else {
                    "Archive".to_string()
                };
                let mut archive_name = base;
                archive_name.push_str(fmt.extension());
                self.entries.push(FileEntry { name: archive_name.clone(), is_dir: false, size_bytes: total_size });
                ActionResult::Archived(archive_name)
            }
            ToolbarAction::ExtractHere => {
                let Some(idx) = self.effective_selection().first().copied() else {
                    return ActionResult::NotSelected;
                };
                let entry = &self.entries[idx];
                if entry.is_dir {
                    return ActionResult::UnsupportedItem;
                }
                let lower = entry.name.to_ascii_lowercase();
                let stem = if lower.ends_with(".tar.gz") && entry.name.len() > 7 {
                    &entry.name[..entry.name.len() - 7]
                } else if lower.ends_with(".zip") && entry.name.len() > 4 {
                    &entry.name[..entry.name.len() - 4]
                } else {
                    return ActionResult::UnsupportedItem;
                };
                let folder = stem.to_string();
                self.entries.push(FileEntry { name: folder.clone(), is_dir: true, size_bytes: 0 });
                ActionResult::Extracted(folder)
            }
            ToolbarAction::Properties => {
                let Some(idx) = self.effective_selection().first().copied() else {
                    return ActionResult::NotSelected;
                };
                ActionResult::Properties(self.entries[idx].clone())
            }
        }
    }

    /// Execute a right-click context menu action against the current selection.
    pub fn apply_context_action(&mut self, action: ContextMenuAction) -> ActionResult {
        match action {
            ContextMenuAction::Open => {
                let Some(idx) = self.effective_selection().first().copied() else {
                    return ActionResult::NotSelected;
                };
                ActionResult::Opened(self.entries[idx].name.clone())
            }
            ContextMenuAction::Copy => self.apply_action(ToolbarAction::Copy),
            ContextMenuAction::Cut => self.apply_action(ToolbarAction::Cut),
            ContextMenuAction::Paste => self.apply_action(ToolbarAction::Paste),
            ContextMenuAction::Rename => {
                let Some(idx) = self.effective_selection().first().copied() else {
                    return ActionResult::NotSelected;
                };
                ActionResult::RenamePrompt(idx)
            }
            ContextMenuAction::Delete => self.apply_action(ToolbarAction::Delete),
            ContextMenuAction::Archive(fmt) => self.apply_action(ToolbarAction::Archive(fmt)),
            ContextMenuAction::ExtractHere => self.apply_action(ToolbarAction::ExtractHere),
            ContextMenuAction::SetAsWallpaper => {
                let Some(idx) = self.effective_selection().first().copied() else {
                    return ActionResult::NotSelected;
                };
                let entry = &self.entries[idx];
                if entry.is_dir || !is_image_name(&entry.name) {
                    return ActionResult::UnsupportedItem;
                }
                ActionResult::WallpaperSet(entry.name.clone())
            }
            ContextMenuAction::Properties => self.apply_action(ToolbarAction::Properties),
        }
    }
}

fn is_image_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".bmp")
        || lower.ends_with(".webp")
}

fn normalize_address(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() == 2 && trimmed.as_bytes()[1] == b':' {
        let mut s = trimmed.to_ascii_uppercase();
        s.push('\\');
        return s;
    }
    trimmed.to_string()
}

fn parent_address(addr: &str) -> Option<String> {
    if QUICK_ACCESS.contains(&addr) || addr == "/" || (addr.len() == 3 && addr.ends_with(":\\")) {
        return None;
    }
    if let Some(pos) = addr.rfind(['\\', '/']) {
        if pos == 0 {
            return Some("/".to_string());
        }
        let prefix = &addr[..pos];
        if prefix.len() == 2 && prefix.as_bytes()[1] == b':' {
            let mut root = prefix.to_string();
            root.push('\\');
            return Some(root);
        }
        return Some(prefix.to_string());
    }
    None
}

/// Default bounded page size for virtualized high-scale directories (HKUX-05-20).
pub const DEFAULT_VIRTUAL_PAGE_SIZE: usize = 64;

/// Single clickable breadcrumb segment in the Explorer address bar (HKUX-05-02).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BreadcrumbSegment {
    pub label: String,
    pub target_path: String,
}

fn tab_title_for(addr: &str) -> String {
    let trimmed = addr.trim_end_matches(['\\', '/']);
    if trimmed.is_empty() {
        return "/".to_string();
    }
    if trimmed.len() == 2 && trimmed.as_bytes()[1] == b':' {
        let mut s = trimmed.to_string();
        s.push('\\');
        return s;
    }
    if let Some(pos) = trimmed.rfind(['\\', '/']) {
        let tail = &trimmed[pos + 1..];
        if !tail.is_empty() {
            return tail.to_string();
        }
    }
    trimmed.to_string()
}

/// Parse Windows (`C:\Users\Alice`), UNC (`\\srv\share\dir`), POSIX (`/home/alice`),
/// or Quick Access locations into navigable breadcrumb segments.
pub fn parse_breadcrumbs(addr: &str) -> Vec<BreadcrumbSegment> {
    let clean = addr.trim();
    if clean.is_empty() {
        return Vec::new();
    }
    if QUICK_ACCESS.contains(&clean) {
        return vec![BreadcrumbSegment {
            label: clean.to_string(),
            target_path: clean.to_string(),
        }];
    }
    if let Some(unc_tail) = clean.strip_prefix("\\\\") {
        let parts: Vec<&str> = unc_tail.split('\\').filter(|s| !s.is_empty()).collect();
        if parts.len() >= 2 {
            let mut root = alloc::format!("\\\\{}\\{}", parts[0], parts[1]);
            let mut out = vec![BreadcrumbSegment {
                label: root.clone(),
                target_path: root.clone(),
            }];
            for seg in parts.iter().skip(2) {
                root.push('\\');
                root.push_str(seg);
                out.push(BreadcrumbSegment {
                    label: (*seg).to_string(),
                    target_path: root.clone(),
                });
            }
            return out;
        }
    }
    let b = clean.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        let drive_root = alloc::format!("{}:\\", (b[0] as char).to_ascii_uppercase());
        let mut out = vec![BreadcrumbSegment {
            label: drive_root.clone(),
            target_path: drive_root.clone(),
        }];
        let mut cur = drive_root;
        for seg in clean[2..].split(['\\', '/']).filter(|s| !s.is_empty()) {
            if !cur.ends_with('\\') {
                cur.push('\\');
            }
            cur.push_str(seg);
            out.push(BreadcrumbSegment {
                label: seg.to_string(),
                target_path: cur.clone(),
            });
        }
        return out;
    }
    if clean.starts_with('/') {
        let mut out = vec![BreadcrumbSegment {
            label: "/".to_string(),
            target_path: "/".to_string(),
        }];
        let mut cur = String::new();
        for seg in clean.split('/').filter(|s| !s.is_empty()) {
            cur.push('/');
            cur.push_str(seg);
            out.push(BreadcrumbSegment {
                label: seg.to_string(),
                target_path: cur.clone(),
            });
        }
        return out;
    }
    vec![BreadcrumbSegment {
        label: clean.to_string(),
        target_path: clean.to_string(),
    }]
}

/// Independent navigation tab inside an [`ExplorerView`] (HKUX-05-02).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExplorerTab {
    pub tab_id: u64,
    pub title: String,
    pub address: String,
    pub view_mode: ViewMode,
    pub search_query: String,
    history: Vec<String>,
    history_idx: usize,
}

/// Active pane selector when dual-pane split view is enabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaneId {
    Primary,
    Secondary,
}

/// Optional dual-pane split-view state (HKUX-05-02).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DualPaneState {
    pub enabled: bool,
    pub active_pane: PaneId,
    pub secondary_address: String,
    pub secondary_entries: Vec<FileEntry>,
    pub secondary_selected: Option<usize>,
}

impl DualPaneState {
    pub fn disabled(initial_addr: &str) -> Self {
        Self {
            enabled: false,
            active_pane: PaneId::Primary,
            secondary_address: initial_addr.to_string(),
            secondary_entries: Vec::new(),
            secondary_selected: None,
        }
    }
}

/// Sortable column for high-scale Explorer details/list views (HKUX-05-04, HKUX-05-20).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortColumn {
    Name,
    Size,
    Modified,
    Type,
}

/// Sort ordering direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortDirection {
    Ascending,
    Descending,
}

/// Multi-column stable sort specification with optional secondary tie-breaker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortSpec {
    pub primary: (SortColumn, SortDirection),
    pub secondary: Option<(SortColumn, SortDirection)>,
    pub dirs_first: bool,
}

impl Default for SortSpec {
    fn default() -> Self {
        Self {
            primary: (SortColumn::Name, SortDirection::Ascending),
            secondary: None,
            dirs_first: true,
        }
    }
}

/// Metadata-rich entry stored inside a [`VirtualDirWindow`] page or search index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VirtualDirItem {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub modified_secs: u64,
    pub extension: String,
}

impl VirtualDirItem {
    pub fn new(name: &str, path: &str, is_dir: bool, size_bytes: u64, modified_secs: u64) -> Self {
        let extension = if is_dir {
            String::new()
        } else {
            name.rfind('.')
                .filter(|&dot| dot > 0 && dot + 1 < name.len())
                .map(|dot| name[dot + 1..].to_ascii_lowercase())
                .unwrap_or_default()
        };
        Self {
            name: name.to_string(),
            path: path.to_string(),
            is_dir,
            size_bytes,
            modified_secs,
            extension,
        }
    }
}

fn compare_column(a: &VirtualDirItem, b: &VirtualDirItem, col: SortColumn, dir: SortDirection) -> core::cmp::Ordering {
    let ord = match col {
        SortColumn::Name => a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()),
        SortColumn::Size => a.size_bytes.cmp(&b.size_bytes),
        SortColumn::Modified => a.modified_secs.cmp(&b.modified_secs),
        SortColumn::Type => a.extension.cmp(&b.extension),
    };
    match dir {
        SortDirection::Ascending => ord,
        SortDirection::Descending => ord.reverse(),
    }
}

/// Asynchronous loading state of a virtualized directory window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DirLoadState {
    Idle,
    Scanning { generation: u64 },
    Ready { generation: u64 },
    Error(String),
}

/// High-scale O(page) virtualized directory window with scan-generation cancellation token
/// and stable multi-column sorting (HKUX-05-04, HKUX-05-20).
#[derive(Clone, Debug)]
pub struct VirtualDirWindow {
    generation: u64,
    state: DirLoadState,
    total_count: usize,
    page_offset: usize,
    page_size: usize,
    sort: SortSpec,
    window: Vec<VirtualDirItem>,
}

impl VirtualDirWindow {
    pub fn new(page_size: usize) -> Self {
        Self {
            generation: 0,
            state: DirLoadState::Idle,
            total_count: 0,
            page_offset: 0,
            page_size: page_size.max(1),
            sort: SortSpec::default(),
            window: Vec::new(),
        }
    }

    /// Increment the monotonic scan-generation cancellation token, invalidating any earlier scan.
    pub fn begin_scan(&mut self) -> u64 {
        self.generation = self.generation.saturating_add(1);
        self.state = DirLoadState::Scanning { generation: self.generation };
        self.window.clear();
        self.total_count = 0;
        self.page_offset = 0;
        self.generation
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn state(&self) -> &DirLoadState {
        &self.state
    }

    pub fn total_count(&self) -> usize {
        self.total_count
    }

    pub fn page_offset(&self) -> usize {
        self.page_offset
    }

    pub fn page_size(&self) -> usize {
        self.page_size
    }

    pub fn items(&self) -> &[VirtualDirItem] {
        &self.window
    }

    pub fn sort_spec(&self) -> SortSpec {
        self.sort
    }

    pub fn set_sort(&mut self, spec: SortSpec) {
        self.sort = spec;
        Self::stable_sort_items(&mut self.window, spec);
    }

    /// Accept a bounded page of directory items ONLY if `scan_gen` matches the active generation.
    /// Stale results from a cancelled folder scan are rejected and return `false`.
    pub fn accept_page(
        &mut self,
        scan_gen: u64,
        total_count: usize,
        offset: usize,
        mut page: Vec<VirtualDirItem>,
    ) -> bool {
        if scan_gen != self.generation {
            return false;
        }
        if page.len() > self.page_size {
            page.truncate(self.page_size);
        }
        self.total_count = total_count;
        self.page_offset = offset.min(total_count);
        self.window = page;
        self.state = DirLoadState::Ready { generation: scan_gen };
        true
    }

    /// Report a scan error ONLY if `scan_gen` is still current.
    pub fn fail_scan(&mut self, scan_gen: u64, reason: &str) -> bool {
        if scan_gen != self.generation {
            return false;
        }
        self.window.clear();
        self.state = DirLoadState::Error(reason.to_string());
        true
    }

    /// Strictly O(page) borrow-slice from a large backing slice without cloning all items.
    pub fn slice_from_backing(backing: &[VirtualDirItem], offset: usize, page_size: usize) -> &[VirtualDirItem] {
        let start = offset.min(backing.len());
        let end = start.saturating_add(page_size.max(1)).min(backing.len());
        &backing[start..end]
    }

    /// Load a bounded O(page) window from `backing` if `scan_gen` is still current.
    pub fn load_page_from_backing(&mut self, scan_gen: u64, backing: &[VirtualDirItem], offset: usize) -> bool {
        if scan_gen != self.generation {
            return false;
        }
        let slice = Self::slice_from_backing(backing, offset, self.page_size);
        self.accept_page(scan_gen, backing.len(), offset, slice.to_vec())
    }

    /// Perform stable multi-column sorting (preserving relative order of equal keys).
    pub fn stable_sort_items(items: &mut [VirtualDirItem], spec: SortSpec) {
        items.sort_by(|a, b| {
            if spec.dirs_first && a.is_dir != b.is_dir {
                return if a.is_dir { core::cmp::Ordering::Less } else { core::cmp::Ordering::Greater };
            }
            let primary = compare_column(a, b, spec.primary.0, spec.primary.1);
            if primary != core::cmp::Ordering::Equal {
                return primary;
            }
            if let Some((sec_col, sec_dir)) = spec.secondary {
                compare_column(a, b, sec_col, sec_dir)
            } else {
                core::cmp::Ordering::Equal
            }
        });
    }
}

/// Structured filename/path/type/date/size filter for Explorer search & saved views (HKUX-05-08).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchFilter {
    pub name_contains: Option<String>,
    pub path_prefix: Option<String>,
    pub extension: Option<String>,
    pub is_dir: Option<bool>,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    pub min_modified_secs: Option<u64>,
    pub max_modified_secs: Option<u64>,
}

impl SearchFilter {
    pub fn matches(&self, item: &VirtualDirItem) -> bool {
        if let Some(ref needle) = self.name_contains {
            if !needle.is_empty()
                && !item.name.to_ascii_lowercase().contains(&needle.to_ascii_lowercase())
            {
                return false;
            }
        }
        if let Some(ref prefix) = self.path_prefix {
            if !prefix.is_empty() && !item.path.starts_with(prefix.as_str()) {
                return false;
            }
        }
        if let Some(ref ext) = self.extension {
            let clean = ext.trim_start_matches('.').to_ascii_lowercase();
            if !clean.is_empty() && item.extension != clean {
                return false;
            }
        }
        if let Some(want_dir) = self.is_dir {
            if item.is_dir != want_dir {
                return false;
            }
        }
        if let Some(min_sz) = self.min_size {
            if item.size_bytes < min_sz {
                return false;
            }
        }
        if let Some(max_sz) = self.max_size {
            if item.size_bytes > max_sz {
                return false;
            }
        }
        if let Some(min_t) = self.min_modified_secs {
            if item.modified_secs < min_t {
                return false;
            }
        }
        if let Some(max_t) = self.max_modified_secs {
            if item.modified_secs > max_t {
                return false;
            }
        }
        true
    }
}

/// Virtual saved search view with explicit query provenance (HKUX-05-08).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedSearchView {
    pub id: u64,
    pub name: String,
    pub filter: SearchFilter,
    pub scope_roots: Vec<String>,
    pub provenance_label: String,
}

/// Search hit carrying provenance label (e.g. `indexed:local-hkfs2` or `scan:manual`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchResultItem {
    pub item: VirtualDirItem,
    pub provenance: String,
}

/// Input channel invoking a typed Explorer action; all channels share identical authorization.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionInvocationSource {
    ContextMenu,
    Keyboard,
    Toolbar,
    CommandPalette,
    Voice,
}

/// Typed contextual file action unified across context-menu, keyboard, command palette, and voice (HKUX-05-22).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExplorerAction {
    Open,
    Copy,
    MoveTo(String),
    Rename(String),
    Delete,
    Search(String),
    Preview,
    Archive(ArchiveFormat),
    ExtractHere,
    ComputeHash,
    Properties,
    RestoreFromRecycle(u64),
}

/// Trusted caller authorization and mount-capability context for contextual actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionAuthContext {
    pub caller_uid: u32,
    pub can_read: bool,
    pub can_write: bool,
    pub fs_writable: bool,
    pub is_recycle_view: bool,
}

/// Honest availability status for a contextual action, including disabled reason when unsupported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionAvailability {
    Enabled,
    Disabled(&'static str),
}

impl ExplorerView {
    fn sync_active_tab(&mut self) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.tab_id == self.active_tab_id) {
            tab.address = self.address_bar.clone();
            tab.title = tab_title_for(&self.address_bar);
            tab.view_mode = self.view_mode;
            tab.search_query = self.search_query.clone();
            tab.history = self.history.clone();
            tab.history_idx = self.history_idx;
        }
    }

    /// Breadcrumb segments for the current `address_bar`.
    pub fn breadcrumbs(&self) -> Vec<BreadcrumbSegment> {
        parse_breadcrumbs(&self.address_bar)
    }

    pub fn tabs(&self) -> &[ExplorerTab] {
        &self.tabs
    }

    pub fn active_tab_id(&self) -> u64 {
        self.active_tab_id
    }

    /// Open a new navigation tab rooted at `path` and switch to it.
    pub fn open_tab(&mut self, path: &str) -> u64 {
        self.sync_active_tab();
        let norm = normalize_address(path);
        let id = self.next_tab_id;
        self.next_tab_id = self.next_tab_id.saturating_add(1);
        self.tabs.push(ExplorerTab {
            tab_id: id,
            title: tab_title_for(&norm),
            address: norm.clone(),
            view_mode: self.view_mode,
            search_query: String::new(),
            history: vec![norm.clone()],
            history_idx: 0,
        });
        let _ = self.switch_tab(id);
        id
    }

    /// Switch active tab, saving the outgoing tab state and cancelling any active directory scan.
    pub fn switch_tab(&mut self, tab_id: u64) -> bool {
        if tab_id == self.active_tab_id {
            return self.tabs.iter().any(|t| t.tab_id == tab_id);
        }
        self.sync_active_tab();
        let Some(target) = self.tabs.iter().find(|t| t.tab_id == tab_id).cloned() else {
            return false;
        };
        self.active_tab_id = target.tab_id;
        self.address_bar = target.address;
        self.view_mode = target.view_mode;
        self.search_query = target.search_query;
        self.history = target.history;
        self.history_idx = target.history_idx;
        self.clear_selection();
        let _ = self.dir_window.begin_scan();
        true
    }

    /// Close a tab by ID; refuses closing the last remaining tab.
    pub fn close_tab(&mut self, tab_id: u64) -> bool {
        if self.tabs.len() <= 1 {
            return false;
        }
        let Some(pos) = self.tabs.iter().position(|t| t.tab_id == tab_id) else {
            return false;
        };
        self.tabs.remove(pos);
        if self.active_tab_id == tab_id {
            let fallback = self.tabs[pos.min(self.tabs.len().saturating_sub(1))].tab_id;
            self.active_tab_id = 0;
            let _ = self.switch_tab(fallback);
        }
        true
    }

    /// Enable or disable optional dual-pane split view.
    pub fn set_dual_pane(&mut self, enabled: bool, secondary_path: Option<&str>) {
        self.dual_pane.enabled = enabled;
        if let Some(p) = secondary_path {
            self.dual_pane.secondary_address = normalize_address(p);
            self.dual_pane.secondary_selected = None;
        }
        if !enabled {
            self.dual_pane.active_pane = PaneId::Primary;
        }
    }

    pub fn set_active_pane(&mut self, pane: PaneId) -> bool {
        if pane == PaneId::Secondary && !self.dual_pane.enabled {
            return false;
        }
        self.dual_pane.active_pane = pane;
        true
    }

    pub fn dual_pane(&self) -> &DualPaneState {
        &self.dual_pane
    }

    pub fn navigate_secondary(&mut self, target: &str) {
        let next = normalize_address(target);
        if !next.is_empty() {
            self.dual_pane.secondary_address = next;
            self.dual_pane.secondary_selected = None;
        }
    }

    /// Register a virtual saved search view with explicit provenance.
    pub fn save_search_view(
        &mut self,
        name: &str,
        filter: SearchFilter,
        scope_roots: Vec<String>,
        provenance_label: &str,
    ) -> u64 {
        let id = self.next_search_id;
        self.next_search_id = self.next_search_id.saturating_add(1);
        self.saved_searches.push(SavedSearchView {
            id,
            name: name.trim().to_string(),
            filter,
            scope_roots,
            provenance_label: provenance_label.to_string(),
        });
        id
    }

    pub fn saved_searches(&self) -> &[SavedSearchView] {
        &self.saved_searches
    }

    pub fn remove_saved_search(&mut self, id: u64) -> bool {
        let before = self.saved_searches.len();
        self.saved_searches.retain(|s| s.id != id);
        self.saved_searches.len() < before
    }

    /// Run a structured [`SearchFilter`] across candidate items, tagging each hit with `provenance`.
    pub fn run_search_filter(
        items: &[VirtualDirItem],
        filter: &SearchFilter,
        provenance: &str,
    ) -> Vec<SearchResultItem> {
        items
            .iter()
            .filter(|it| filter.matches(it))
            .map(|it| SearchResultItem {
                item: it.clone(),
                provenance: provenance.to_string(),
            })
            .collect()
    }

    /// Evaluate authorization, filesystem capability, and selection prerequisites for a typed [`ExplorerAction`].
    pub fn check_explorer_action(
        &self,
        action: &ExplorerAction,
        auth: &ActionAuthContext,
    ) -> ActionAvailability {
        let sel = self.effective_selection();
        match action {
            ExplorerAction::Search(_) => {
                if !auth.can_read {
                    return ActionAvailability::Disabled("caller lacks read/search permission");
                }
                ActionAvailability::Enabled
            }
            ExplorerAction::RestoreFromRecycle(_) => {
                if !auth.is_recycle_view {
                    return ActionAvailability::Disabled("restore is only available in Recycle Bin");
                }
                if !auth.can_write || !auth.fs_writable {
                    return ActionAvailability::Disabled("restore requires write permission on writable volume");
                }
                ActionAvailability::Enabled
            }
            ExplorerAction::Open | ExplorerAction::Copy | ExplorerAction::Properties => {
                if !auth.can_read {
                    return ActionAvailability::Disabled("caller lacks read permission");
                }
                if sel.is_empty() {
                    return ActionAvailability::Disabled("no item selected");
                }
                ActionAvailability::Enabled
            }
            ExplorerAction::Preview | ExplorerAction::ComputeHash => {
                if !auth.can_read {
                    return ActionAvailability::Disabled("caller lacks read permission");
                }
                let Some(&idx) = sel.first() else {
                    return ActionAvailability::Disabled("no item selected");
                };
                if self.entries[idx].is_dir {
                    return ActionAvailability::Disabled("not supported for directories");
                }
                ActionAvailability::Enabled
            }
            ExplorerAction::MoveTo(_) | ExplorerAction::Rename(_) | ExplorerAction::Delete => {
                if !auth.fs_writable {
                    return ActionAvailability::Disabled("filesystem is read-only");
                }
                if !auth.can_write {
                    return ActionAvailability::Disabled("caller lacks write permission");
                }
                if sel.is_empty() {
                    return ActionAvailability::Disabled("no item selected");
                }
                if matches!(action, ExplorerAction::Rename(_)) && sel.len() > 1 {
                    return ActionAvailability::Disabled("rename requires a single selected item");
                }
                ActionAvailability::Enabled
            }
            ExplorerAction::Archive(_) => {
                if !auth.can_read {
                    return ActionAvailability::Disabled("caller lacks read permission");
                }
                if !auth.fs_writable || !auth.can_write {
                    return ActionAvailability::Disabled("destination is read-only or not writable");
                }
                if sel.is_empty() {
                    return ActionAvailability::Disabled("no item selected");
                }
                ActionAvailability::Enabled
            }
            ExplorerAction::ExtractHere => {
                if !auth.fs_writable || !auth.can_write {
                    return ActionAvailability::Disabled("destination is read-only or not writable");
                }
                let Some(&idx) = sel.first() else {
                    return ActionAvailability::Disabled("no item selected");
                };
                let entry = &self.entries[idx];
                let lower = entry.name.to_ascii_lowercase();
                if entry.is_dir || !(lower.ends_with(".zip") || lower.ends_with(".tar.gz")) {
                    return ActionAvailability::Disabled("selected item is not a supported archive");
                }
                ActionAvailability::Enabled
            }
        }
    }

    /// Unified handler invoked identically by context menu, keyboard, toolbar, command palette, and voice.
    pub fn invoke_explorer_action(
        &mut self,
        action: ExplorerAction,
        _source: ActionInvocationSource,
        auth: &ActionAuthContext,
    ) -> Result<ActionResult, &'static str> {
        if let ActionAvailability::Disabled(reason) = self.check_explorer_action(&action, auth) {
            return Err(reason);
        }
        match action {
            ExplorerAction::Open => Ok(self.apply_context_action(ContextMenuAction::Open)),
            ExplorerAction::Copy => Ok(self.apply_action(ToolbarAction::Copy)),
            ExplorerAction::MoveTo(_) => Ok(self.apply_action(ToolbarAction::Cut)),
            ExplorerAction::Rename(new_name) => Ok(self.apply_action(ToolbarAction::Rename(new_name))),
            ExplorerAction::Delete => Ok(self.apply_action(ToolbarAction::Delete)),
            ExplorerAction::Search(q) => {
                self.set_search_query(&q);
                Ok(ActionResult::Ok)
            }
            ExplorerAction::Preview | ExplorerAction::ComputeHash => {
                Ok(self.apply_action(ToolbarAction::Properties))
            }
            ExplorerAction::Archive(fmt) => Ok(self.apply_action(ToolbarAction::Archive(fmt))),
            ExplorerAction::ExtractHere => Ok(self.apply_action(ToolbarAction::ExtractHere)),
            ExplorerAction::Properties => Ok(self.apply_action(ToolbarAction::Properties)),
            ExplorerAction::RestoreFromRecycle(_) => Ok(ActionResult::Ok),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_drives() -> Vec<DriveEntry> {
        vec![
            DriveEntry { letter: 'C', label: "HKOS".into(), fs_type: "HKFS2".into(), used_bytes: 4096, total_bytes: 16384 },
            DriveEntry { letter: 'D', label: "Data".into(), fs_type: "FAT32".into(), used_bytes: 1024, total_bytes: 8192 },
        ]
    }

    #[test]
    fn navigation_back_forward_up_and_refresh() {
        let mut view = ExplorerView::new("C:\\Users\\Alice", sample_drives());
        assert_eq!(view.address_bar, "C:\\Users\\Alice");
        assert!(view.up());
        assert_eq!(view.address_bar, "C:\\Users");
        assert!(view.up());
        assert_eq!(view.address_bar, "C:\\");
        assert!(!view.up());

        assert!(view.back());
        assert_eq!(view.address_bar, "C:\\Users");
        assert!(view.forward());
        assert_eq!(view.address_bar, "C:\\");
        assert!(!view.forward());
        assert_eq!(view.refresh(), 1);
    }

    #[test]
    fn drive_and_apps_navigation_with_search_filter() {
        let mut view = ExplorerView::new("D:", sample_drives());
        assert_eq!(view.address_bar, "D:\\");
        assert_eq!(view.drives[0].free_bytes(), 12288);

        view.navigate("Apps");
        assert_eq!(view.address_bar, "Apps");
        view.entries = vec![
            FileEntry { name: "Terminal.app".into(), is_dir: false, size_bytes: 512 },
            FileEntry { name: "Notes.app".into(), is_dir: false, size_bytes: 256 },
        ];
        view.set_search_query("term");
        let vis = view.visible_entries();
        assert_eq!(vis.len(), 1);
        assert_eq!(vis[0].name, "Terminal.app");
    }

    #[test]
    fn toolbar_clipboard_and_view_mode_actions() {
        let mut view = ExplorerView::new("/home", sample_drives());
        view.view_mode = ViewMode::Icons;
        assert_eq!(view.apply_action(ToolbarAction::NewFolder("Projects".into())), ActionResult::Ok);
        assert_eq!(view.entries.len(), 1);

        view.selected = Some(0);
        assert_eq!(view.apply_action(ToolbarAction::Rename("Work".into())), ActionResult::Ok);
        assert_eq!(view.entries[0].name, "Work");

        assert_eq!(view.apply_action(ToolbarAction::Copy), ActionResult::Ok);
        assert_eq!(view.apply_action(ToolbarAction::Paste), ActionResult::Ok);
        assert_eq!(view.entries.len(), 2);

        view.selected = Some(1);
        assert!(matches!(view.apply_action(ToolbarAction::Properties), ActionResult::Properties(_)));
        assert_eq!(view.apply_action(ToolbarAction::Delete), ActionResult::Ok);
        assert_eq!(view.entries.len(), 1);
    }

    #[test]
    fn multi_select_single_ctrl_shift_all_and_clear() {
        let mut view = ExplorerView::new("/home", sample_drives());
        view.entries = vec![
            FileEntry { name: "a.txt".into(), is_dir: false, size_bytes: 10 },
            FileEntry { name: "b.txt".into(), is_dir: false, size_bytes: 20 },
            FileEntry { name: "c.txt".into(), is_dir: false, size_bytes: 30 },
            FileEntry { name: "d.txt".into(), is_dir: false, size_bytes: 40 },
        ];
        assert!(view.select_single(1));
        assert_eq!(view.selected_indices, vec![1]);
        assert!(!view.select_single(99));

        assert!(view.toggle_select_ctrl(3));
        assert_eq!(view.selected_indices, vec![1, 3]);
        assert!(view.toggle_select_ctrl(1));
        assert_eq!(view.selected_indices, vec![3]);

        assert!(view.select_range_shift(1));
        assert_eq!(view.selected_indices, vec![1, 2, 3]);

        view.select_all();
        assert_eq!(view.selected_indices, vec![0, 1, 2, 3]);

        view.clear_selection();
        assert!(view.selected_indices.is_empty());
        assert_eq!(view.selected, None);
    }

    #[test]
    fn archive_extract_and_context_menu_wallpaper() {
        let mut view = ExplorerView::new("/home", sample_drives());
        view.entries = vec![
            FileEntry { name: "doc.txt".into(), is_dir: false, size_bytes: 100 },
            FileEntry { name: "wall.png".into(), is_dir: false, size_bytes: 2048 },
        ];

        view.select_all();
        assert_eq!(
            view.apply_action(ToolbarAction::Archive(ArchiveFormat::Zip)),
            ActionResult::Archived("Archive.zip".into())
        );
        assert_eq!(view.entries.len(), 3);
        assert_eq!(view.entries[2].size_bytes, 2148);

        assert!(view.select_single(2));
        assert_eq!(
            view.apply_action(ToolbarAction::ExtractHere),
            ActionResult::Extracted("Archive".into())
        );
        assert_eq!(view.entries[3].name, "Archive");
        assert!(view.entries[3].is_dir);

        assert!(view.select_single(0));
        assert_eq!(
            view.apply_context_action(ContextMenuAction::Archive(ArchiveFormat::TarGz)),
            ActionResult::Archived("doc.txt.tar.gz".into())
        );
        assert_eq!(
            view.apply_context_action(ContextMenuAction::SetAsWallpaper),
            ActionResult::UnsupportedItem
        );

        assert!(view.select_single(1));
        assert_eq!(
            view.apply_context_action(ContextMenuAction::SetAsWallpaper),
            ActionResult::WallpaperSet("wall.png".into())
        );
        assert_eq!(
            view.apply_context_action(ContextMenuAction::Open),
            ActionResult::Opened("wall.png".into())
        );
        assert_eq!(
            view.apply_context_action(ContextMenuAction::Rename),
            ActionResult::RenamePrompt(1)
        );
    }

    #[test]
    fn tabs_dual_pane_and_breadcrumbs() {
        let mut view = ExplorerView::new("C:\\Users\\Alice", sample_drives());
        let crumbs = view.breadcrumbs();
        assert_eq!(crumbs.len(), 3);
        assert_eq!(crumbs[0], BreadcrumbSegment { label: "C:\\".into(), target_path: "C:\\".into() });
        assert_eq!(crumbs[1], BreadcrumbSegment { label: "Users".into(), target_path: "C:\\Users".into() });
        assert_eq!(crumbs[2], BreadcrumbSegment { label: "Alice".into(), target_path: "C:\\Users\\Alice".into() });

        let unc_crumbs = parse_breadcrumbs("\\\\filesrv\\docs\\2026");
        assert_eq!(unc_crumbs.len(), 2);
        assert_eq!(unc_crumbs[0].target_path, "\\\\filesrv\\docs");
        assert_eq!(unc_crumbs[1].label, "2026");

        let posix_crumbs = parse_breadcrumbs("/home/alice/work");
        assert_eq!(posix_crumbs.len(), 4);
        assert_eq!(posix_crumbs[0].target_path, "/");
        assert_eq!(posix_crumbs[3].target_path, "/home/alice/work");

        // Multi-tab lifecycle
        let t1 = view.active_tab_id();
        assert!(!view.close_tab(t1), "cannot close last remaining tab");
        let t2 = view.open_tab("/home/alice");
        assert_eq!(view.tabs().len(), 2);
        assert_eq!(view.address_bar, "/home/alice");
        assert!(view.switch_tab(t1));
        assert_eq!(view.address_bar, "C:\\Users\\Alice");
        assert!(view.close_tab(t2));
        assert_eq!(view.tabs().len(), 1);

        // Dual pane
        assert!(!view.set_active_pane(PaneId::Secondary));
        view.set_dual_pane(true, Some("D:\\Backup"));
        assert!(view.dual_pane().enabled);
        assert!(view.set_active_pane(PaneId::Secondary));
        assert_eq!(view.dual_pane().secondary_address, "D:\\Backup");
        view.navigate_secondary("D:\\Archive");
        assert_eq!(view.dual_pane().secondary_address, "D:\\Archive");
        view.set_dual_pane(false, None);
        assert_eq!(view.dual_pane().active_pane, PaneId::Primary);
    }

    #[test]
    fn virtualized_100k_directory_pagination_stale_scan_cancel_and_stable_sort() {
        let mut backing = Vec::with_capacity(100_000);
        for i in 0..100_000usize {
            backing.push(VirtualDirItem::new(
                &alloc::format!("file_{:06}.bin", i),
                &alloc::format!("/data/file_{:06}.bin", i),
                false,
                (i as u64) * 16,
                1_700_000_000 + (i as u64),
            ));
        }

        let mut view = ExplorerView::new("/data", sample_drives());
        let scan1 = view.dir_window.begin_scan();
        assert!(view.dir_window.load_page_from_backing(scan1, &backing, 99_950));
        assert_eq!(view.dir_window.total_count(), 100_000);
        assert_eq!(view.dir_window.items().len(), 50);
        assert_eq!(view.dir_window.items()[0].name, "file_099950.bin");
        assert_eq!(view.dir_window.items()[49].name, "file_099999.bin");

        // Rapidly change folder mid-scan: scan1 becomes stale and MUST be rejected!
        view.navigate("/other");
        let scan2 = view.dir_window.generation();
        assert!(scan2 > scan1);
        assert!(!view.dir_window.load_page_from_backing(scan1, &backing, 0));
        assert!(!view.dir_window.fail_scan(scan1, "late disconnect error"));
        assert!(view.dir_window.items().is_empty());

        // Current scan2 succeeds cleanly with O(page) window
        assert!(view.dir_window.load_page_from_backing(scan2, &backing, 128));
        assert_eq!(view.dir_window.items().len(), DEFAULT_VIRTUAL_PAGE_SIZE);
        assert_eq!(view.dir_window.items()[0].name, "file_000128.bin");

        // Stable multi-column sort (dirs first, size asc, then modified desc)
        let mut items = vec![
            VirtualDirItem::new("b.txt", "/b.txt", false, 100, 10),
            VirtualDirItem::new("a.txt", "/a.txt", false, 100, 20),
            VirtualDirItem::new("c.txt", "/c.txt", false, 100, 20),
            VirtualDirItem::new("z_dir", "/z_dir", true, 0, 5),
        ];
        VirtualDirWindow::stable_sort_items(
            &mut items,
            SortSpec {
                primary: (SortColumn::Size, SortDirection::Ascending),
                secondary: Some((SortColumn::Modified, SortDirection::Descending)),
                dirs_first: true,
            },
        );
        assert_eq!(items[0].name, "z_dir");
        // Equal primary (100) + equal secondary (20) preserves relative order: a.txt before c.txt
        assert_eq!(items[1].name, "a.txt");
        assert_eq!(items[2].name, "c.txt");
        assert_eq!(items[3].name, "b.txt");
    }

    #[test]
    fn saved_search_views_and_typed_contextual_actions_authorization() {
        let mut view = ExplorerView::new("/home/alice", sample_drives());
        let candidates = vec![
            VirtualDirItem::new("budget_2026.pdf", "/home/alice/docs/budget_2026.pdf", false, 4096, 1000),
            VirtualDirItem::new("notes.txt", "/home/alice/docs/notes.txt", false, 512, 500),
            VirtualDirItem::new("draft.pdf", "/tmp/draft.pdf", false, 8192, 1200),
        ];
        let filter = SearchFilter {
            name_contains: Some("budget".into()),
            path_prefix: Some("/home/alice".into()),
            extension: Some(".PDF".into()),
            is_dir: Some(false),
            min_size: Some(1024),
            max_size: Some(10_000),
            min_modified_secs: Some(900),
            max_modified_secs: Some(2000),
        };
        let sid = view.save_search_view("Alice PDFs", filter.clone(), vec!["/home/alice".into()], "indexed:hkfs2");
        assert_eq!(view.saved_searches().len(), 1);
        let hits = ExplorerView::run_search_filter(&candidates, &filter, "indexed:hkfs2");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].item.name, "budget_2026.pdf");
        assert_eq!(hits[0].provenance, "indexed:hkfs2");
        assert!(view.remove_saved_search(sid));

        // Typed contextual actions unified across context-menu, keyboard, and voice
        view.entries = vec![
            FileEntry { name: "folder".into(), is_dir: true, size_bytes: 0 },
            FileEntry { name: "report.txt".into(), is_dir: false, size_bytes: 256 },
        ];
        let ro_auth = ActionAuthContext {
            caller_uid: 1000,
            can_read: true,
            can_write: true,
            fs_writable: false,
            is_recycle_view: false,
        };
        let rw_auth = ActionAuthContext { fs_writable: true, ..ro_auth };

        assert!(view.select_single(0));
        // Preview/ComputeHash disabled on directory with honest reason
        assert!(matches!(view.check_explorer_action(&ExplorerAction::Preview, &rw_auth), ActionAvailability::Disabled(_)));
        // Delete via Voice on read-only FS must be refused identically to ContextMenu/Keyboard
        assert!(view.invoke_explorer_action(ExplorerAction::Delete, ActionInvocationSource::Voice, &ro_auth).is_err());
        assert!(view.invoke_explorer_action(ExplorerAction::Delete, ActionInvocationSource::Keyboard, &ro_auth).is_err());
        assert!(view.invoke_explorer_action(ExplorerAction::RestoreFromRecycle(1), ActionInvocationSource::CommandPalette, &rw_auth).is_err());

        // Valid authorized rename via Voice succeeds through exact same handler
        assert!(view.select_single(1));
        assert_eq!(
            view.invoke_explorer_action(ExplorerAction::Rename("final.txt".into()), ActionInvocationSource::Voice, &rw_auth),
            Ok(ActionResult::Ok)
        );
        assert_eq!(view.entries[1].name, "final.txt");
    }

    #[test]
    fn hkux_05_05_properties_single_multiselect_sha256_and_cross_fs_warnings() {
        let hex = compute_sha256_hex(b"hello hkos");
        assert_eq!(hex.len(), 64);
        assert!(hex.bytes().all(|b| b.is_ascii_hexdigit()));

        let f1 = FilePropertyItem {
            path: String::from("/home/user/doc.txt"),
            name: String::from("doc.txt"),
            is_dir: false,
            size_bytes: 1024,
            mtime_secs: 1_700_000_000,
            posix_mode: 0o600,
            owner_uid: 1000,
            owner_gid: 1000,
            fs_kind: crate::namespace::FsKind::Hkfs2,
            fs_writable: true,
            sha256_hex: Some(hex.clone()),
        };
        let f2 = FilePropertyItem {
            path: String::from("/home/user/photos"),
            name: String::from("photos"),
            is_dir: true,
            size_bytes: 0,
            mtime_secs: 1_700_000_100,
            posix_mode: 0o755,
            owner_uid: 1000,
            owner_gid: 1000,
            fs_kind: crate::namespace::FsKind::Hkfs2,
            fs_writable: true,
            sha256_hex: None,
        };

        // Single-file properties with FAT32 destination -> surfaces POSIX/timestamp metadata-loss warnings
        let single = build_properties_summary(&[f1.clone()], Some(crate::namespace::FsKind::Fat32));
        assert_eq!(single.item_count, 1);
        assert_eq!(single.file_count, 1);
        assert_eq!(single.dir_count, 0);
        assert_eq!(single.total_bytes, 1024);
        assert!(single.fs_caps.write && single.fs_caps.posix_mode);
        assert_eq!(single.single_item.as_ref().unwrap().sha256_hex.as_deref(), Some(hex.as_str()));
        assert!(!single.metadata_warnings.is_empty());

        // Multi-select summary aggregates files + folders accurately
        let multi = build_properties_summary(&[f1, f2], None);
        assert_eq!(multi.item_count, 2);
        assert_eq!(multi.file_count, 1);
        assert_eq!(multi.dir_count, 1);
        assert_eq!(multi.total_bytes, 1024);
        assert!(multi.single_item.is_none());
    }
}

// ============================================================================
// HKUX-05-05: Explorer Properties Summary, SHA-256 & Cross-FS Warnings
// ============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePropertyItem {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub mtime_secs: u64,
    pub posix_mode: u16,
    pub owner_uid: u32,
    pub owner_gid: u32,
    pub fs_kind: crate::namespace::FsKind,
    pub fs_writable: bool,
    pub sha256_hex: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropertiesSummary {
    pub item_count: usize,
    pub file_count: usize,
    pub dir_count: usize,
    pub total_bytes: u64,
    pub single_item: Option<FilePropertyItem>,
    pub fs_caps: crate::namespace::FsCapabilities,
    pub metadata_warnings: Vec<crate::namespace::MetadataLossWarning>,
}

/// Compute lowercase hex SHA-256 digest of `bytes` using `pure::crypto::sha256`.
pub fn compute_sha256_hex(bytes: &[u8]) -> String {
    let digest = crate::crypto::sha256(bytes);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

/// Build a single-item or multi-select Properties summary with honest `FsCapabilities`
/// and optional cross-filesystem `MetadataLossWarning` list (`HKUX-05-05`).
pub fn build_properties_summary(
    items: &[FilePropertyItem],
    dest_fs: Option<crate::namespace::FsKind>,
) -> PropertiesSummary {
    let mut file_count = 0usize;
    let mut dir_count = 0usize;
    let mut total_bytes = 0u64;
    for it in items {
        if it.is_dir {
            dir_count += 1;
        } else {
            file_count += 1;
            total_bytes = total_bytes.saturating_add(it.size_bytes);
        }
    }
    let first = items.first();
    let src_kind = first.map_or(crate::namespace::FsKind::Hkfs2, |f| f.fs_kind);
    let src_writable = first.map_or(false, |f| f.fs_writable);
    let fs_caps = crate::namespace::FsCapabilities::honest_for(src_kind, src_writable);

    let metadata_warnings = if let (Some(dst_kind), Some(f)) = (dest_fs, first) {
        let dst_caps = crate::namespace::FsCapabilities::honest_for(dst_kind, true);
        let meta = crate::namespace::FileMetadata {
            size_bytes: f.size_bytes,
            created_ns: None,
            modified_ns: Some(f.mtime_secs.saturating_mul(1_000_000_000)),
            accessed_ns: None,
            posix_uid: Some(f.owner_uid),
            posix_gid: Some(f.owner_gid),
            posix_mode: Some(f.posix_mode),
            win_attrs: 0,
            has_acl: false,
            acl_entries: Vec::new(),
            alt_streams: Vec::new(),
            is_symlink: false,
            symlink_target: None,
            hardlink_count: 1,
            is_sparse: false,
            xattrs: Vec::new(),
        };
        crate::namespace::plan_metadata_transfer_for_fs(
            &meta, src_kind, &fs_caps, dst_kind, &dst_caps,
        )
        .warnings
    } else {
        Vec::new()
    };

    PropertiesSummary {
        item_count: items.len(),
        file_count,
        dir_count,
        total_bytes,
        single_item: if items.len() == 1 { first.cloned() } else { None },
        fs_caps,
        metadata_warnings,
    }
}
