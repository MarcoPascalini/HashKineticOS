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
    history: Vec<String>,
    history_idx: usize,
}

impl ExplorerView {
    /// Create a new Explorer view rooted at `initial_path` with sidebar drives.
    pub fn new(initial_path: &str, drives: Vec<DriveEntry>) -> Self {
        let start = normalize_address(initial_path);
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
            history: vec![start],
            history_idx: 0,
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
    }

    /// Navigate backward in history.
    pub fn back(&mut self) -> bool {
        let Some(prev_idx) = self.history_idx.checked_sub(1) else {
            return false;
        };
        self.history_idx = prev_idx;
        self.address_bar = self.history[self.history_idx].clone();
        self.clear_selection();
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
}
