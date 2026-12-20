// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Live M04 Window Switcher (`Alt+Tab` searchable MRU via `WindowRegistry` & `SwitcherModel`),
//! `ClipboardBroker` session bridge, and M03 Desktop Modes (`Work`/`Gaming`/`Entertainment`/`Presentation`/`Minimalist`).
use super::brand::{self, IconId};
use super::fb::Canvas;
use super::gallery::GalleryHost;
use super::kit::{self, State};
use super::text::{self as tx, Face};
use alloc::{format, string::String, vec::Vec};
use hkos_kernel::clipboard::{CanonicalFormat, ClipboardBroker, ClipboardPolicy, ClipboardReadResult, WireFormat};
use hkos_kernel::theme::Colors;
use hkos_kernel::wm_registry::{
    BridgeRef, DisplayId, IconId as WmIconId, LogicalRect, ModalScope, SessionId,
    SizeConstraints, SnapZone, SwitcherModel, WindowAbi, WindowCaps, WindowCreateSpec,
    WindowHandle, WindowRegistry, WindowState, WorkspaceId,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopMode { Work, Gaming, Entertainment, Presentation, Minimalist }
impl DesktopMode {
    pub const ALL: [Self; 5] = [Self::Work, Self::Gaming, Self::Entertainment, Self::Presentation, Self::Minimalist];
    pub const fn label(self) -> &'static str {
        match self {
            Self::Work => "Work", Self::Gaming => "Gaming", Self::Entertainment => "Entertainment",
            Self::Presentation => "Presentation", Self::Minimalist => "Minimalist",
        }
    }
    pub fn next(self, dir: i32) -> Self {
        let i = Self::ALL.iter().position(|&m| m == self).unwrap_or(0);
        Self::ALL[if dir < 0 { (i + Self::ALL.len() - 1) % Self::ALL.len() } else { (i + 1) % Self::ALL.len() }]
    }
}

pub struct WmBridge {
    pub registry: WindowRegistry,
    pub clipboard: ClipboardBroker,
    pub switcher_open: bool,
    pub switcher_query: String,
    pub switcher_sel: usize,
    pub desktop_mode: DesktopMode,
    pub work_area: LogicalRect,
    pub id_map: Vec<(u32, WindowHandle)>,
}

impl WmBridge {
    pub fn new() -> Self {
        Self {
            registry: WindowRegistry::new(),
            clipboard: ClipboardBroker::new(ClipboardPolicy::default()),
            switcher_open: false,
            switcher_query: String::new(),
            switcher_sel: 0,
            desktop_mode: DesktopMode::Work,
            work_area: LogicalRect::new(0, 0, 1280, 728),
            id_map: Vec::new(),
        }
    }

    pub fn sync_windows(&mut self, items: &[(u32, &str, &str, WindowAbi, i32, i32, i32, i32, bool, u16)], sw: i32, sh: i32) {
        self.registry = WindowRegistry::new();
        self.work_area = LogicalRect::new(0, 0, sw.max(320) as u32, sh.max(240) as u32);
        self.id_map.clear();
        for &(win_id, app_id, title, abi, x, y, w, h, minimized, desk) in items {
            let r = LogicalRect::new(x, y, w.max(64) as u32, h.max(48) as u32);
            let spec = WindowCreateSpec {
                owner_session: SessionId(1), pid: win_id.max(1), tid: 1,
                app_id: String::from(app_id), abi, bridge_ref: BridgeRef(win_id as u64),
                title: String::from(title), icon_id: WmIconId(0),
                client_rect: r, frame_rect: r, constraints: SizeConstraints::default(),
                display_id: DisplayId(0), workspace_id: WorkspaceId(desk),
                state: if minimized { WindowState::Minimized } else { WindowState::Visible },
                parent: None, owner: None, modal_scope: ModalScope::None,
                caps: WindowCaps::default(), transient: false, splash: false, topmost: false,
            };
            if let Ok(hnd) = self.registry.register_window(spec) {
                self.id_map.push((win_id, hnd));
            }
        }
    }

    pub fn snap_rect(&mut self, win_id: u32, zone: SnapZone) -> Option<(i32, i32, i32, i32)> {
        let hnd = self.id_map.iter().find(|(id, _)| *id == win_id).map(|(_, h)| *h)?;
        let r = self.registry.snap_window(hnd, zone, self.work_area).ok()?;
        Some((r.x, r.y, r.width as i32, r.height as i32))
    }

    pub fn copy_text(&mut self, win_id: u32, text: &str, now_ms: u64) -> bool {
        let hnd = self.id_map.iter().find(|(id, _)| *id == win_id).map(|(_, h)| *h)
            .unwrap_or(WindowHandle { id: hkos_kernel::wm_registry::WindowId(1), generation: 1 });
        self.clipboard.set_immediate_offer(
            SessionId(1), hnd, win_id.max(1), WindowAbi::Native,
            WireFormat::Mime(CanonicalFormat::Utf8Text), text.as_bytes(), false, now_ms, None,
        ).is_ok()
    }

    pub fn paste_text(&mut self, now_ms: u64) -> Option<String> {
        let hnd = WindowHandle { id: hkos_kernel::wm_registry::WindowId(1), generation: 1 };
        match self.clipboard.read(SessionId(1), hnd, WindowAbi::Native, true, WireFormat::Mime(CanonicalFormat::Utf8Text), now_ms).ok()? {
            ClipboardReadResult::Ready(bytes) => String::from_utf8(bytes).ok(),
            _ => None,
        }
    }

    pub fn copy_image_png(&mut self, win_id: u32, png_bytes: &[u8], now_ms: u64) -> Option<u64> {
        let hnd = self.id_map.iter().find(|(id, _)| *id == win_id).map(|(_, h)| *h)
            .unwrap_or(WindowHandle { id: hkos_kernel::wm_registry::WindowId(1), generation: 1 });
        self.clipboard.set_immediate_offer(
            SessionId(1), hnd, win_id.max(1), WindowAbi::Native,
            WireFormat::Mime(CanonicalFormat::PngImage), png_bytes, false, now_ms, None,
        ).ok()
    }

    pub fn paste_image_png(&mut self, now_ms: u64) -> Option<Vec<u8>> {
        let hnd = WindowHandle { id: hkos_kernel::wm_registry::WindowId(1), generation: 1 };
        match self.clipboard.read(SessionId(1), hnd, WindowAbi::Native, true, WireFormat::Mime(CanonicalFormat::PngImage), now_ms).ok()? {
            ClipboardReadResult::Ready(bytes) => Some(bytes),
            _ => None,
        }
    }

    pub fn switcher_entries(&self) -> SwitcherModel {
        SwitcherModel::build(&self.registry, SessionId(1), None, &self.switcher_query)
    }

    pub fn selected_window_id(&self) -> Option<u32> {
        let model = self.switcher_entries();
        let entry = model.entries.get(self.switcher_sel.min(model.entries.len().saturating_sub(1)))?;
        self.id_map.iter().find(|(_, h)| *h == entry.handle).map(|(id, _)| *id)
    }

    pub fn draw_switcher(&self, c: &mut Canvas, pal: Colors, sw: i32, sh: i32) {
        if !self.switcher_open { return; }
        let model = self.switcher_entries();
        let (bw, bh) = (540.min(sw - 40), (140 + (model.entries.len().min(6) as i32) * 44).min(sh - 120));
        let (bx, by) = ((sw - bw) / 2, (sh - bh) / 2 - 20);
        c.reset_clip();
        kit::themed_card(c, pal, bx, by, bw, bh, 18, 240, 4, true);
        let ipal = GalleryHost::icon_palette(pal);
        brand::draw_icon(c, IconId::Workspaces, 20, bx + 16, by + 14, &ipal);
        tx::draw(c, bx + 44, by + 12, "Window Switcher (Alt+Tab)", Face::Semibold, 16, pal.text);
        let cnt = format!("{} windows | {} groups | Mode: {}", model.entries.len(), model.groups.len(), self.desktop_mode.label());
        tx::draw_fit(c, bx + 16, by + 36, &cnt, Face::Regular, 12, pal.text2, bw - 32);
        // Live search bar
        c.fill_rounded(bx + 16, by + 58, bw - 32, 30, [10; 4], pal.control_bg(), 245);
        c.stroke_rounded(bx + 16, by + 58, bw - 32, 30, 10, 1, pal.accent, 230);
        let qtxt = if self.switcher_query.is_empty() { "Type to filter windows by title or app\u{2026}" } else { &self.switcher_query };
        tx::draw_fit(c, bx + 26, by + 65, qtxt, Face::Regular, 13, if self.switcher_query.is_empty() { pal.text2 } else { pal.text }, bw - 52);
        // MRU entries
        for (i, e) in model.entries.iter().take(6).enumerate() {
            let ey = by + 98 + i as i32 * 42;
            let sel = i == self.switcher_sel.min(model.entries.len().saturating_sub(1));
            if sel {
                c.fill_rounded(bx + 14, ey, bw - 28, 36, [10; 4], pal.accent, 52);
                c.stroke_rounded(bx + 14, ey, bw - 28, 36, 10, 2, pal.focus_ring(), 255);
            }
            let ic = match e.abi { WindowAbi::Pe32 | WindowAbi::Pe32Plus | WindowAbi::Wow64 => IconId::FileExecutable, WindowAbi::Elf64 | WindowAbi::Elf32 | WindowAbi::ElfX32 => IconId::Terminal, _ => IconId::Programs };
            brand::draw_icon(c, ic, 18, bx + 24, ey + 9, &ipal);
            tx::draw_fit(c, bx + 50, ey + 8, &e.title, Face::Semibold, 13, pal.text, bw - 180);
            let tag = format!("{:?} · D{}", e.abi, e.workspace_id.0 + 1);
            let tw = tx::measure(&tag, Face::Regular, 11);
            tx::draw(c, bx + bw - 24 - tw, ey + 10, &tag, Face::Regular, 11, pal.text2);
        }
        if model.entries.is_empty() {
            tx::draw_fit(c, bx + 24, by + 104, "No matching windows", Face::Regular, 13, pal.text2, bw - 48);
        }
        let _ = State::Normal;
    }
}
