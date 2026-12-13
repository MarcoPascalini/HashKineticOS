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

/// Toolbar actions supported by the Explorer view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolbarAction {
    NewFolder(String),
    Copy,
    Cut,
    Paste,
    Rename(String),
    Delete,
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

/// Outcome of a toolbar action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionResult {
    Ok,
    Properties(FileEntry),
    NotSelected,
    EmptyClipboard,
    InvalidName,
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
        self.selected = None;
    }

    /// Navigate backward in history.
    pub fn back(&mut self) -> bool {
        let Some(prev_idx) = self.history_idx.checked_sub(1) else {
            return false;
        };
        self.history_idx = prev_idx;
        self.address_bar = self.history[self.history_idx].clone();
        self.selected = None;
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
        self.selected = None;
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
                let Some(idx) = self.selected.filter(|&i| i < self.entries.len()) else {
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
                let Some(idx) = self.selected.filter(|&i| i < self.entries.len()) else {
                    return ActionResult::NotSelected;
                };
                self.entries[idx].name = clean.to_string();
                ActionResult::Ok
            }
            ToolbarAction::Delete => {
                let Some(idx) = self.selected.filter(|&i| i < self.entries.len()) else {
                    return ActionResult::NotSelected;
                };
                self.entries.remove(idx);
                self.selected = None;
                ActionResult::Ok
            }
            ToolbarAction::Properties => {
                let Some(idx) = self.selected.filter(|&i| i < self.entries.len()) else {
                    return ActionResult::NotSelected;
                };
                ActionResult::Properties(self.entries[idx].clone())
            }
        }
    }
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
}
