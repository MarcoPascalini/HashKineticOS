// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Interactive HKOS Control Gallery backed by `pure::controls::ControlGalleryState`,
//! `pure::layout::LayoutTree`, `pure::notifications`, and `pure::ui_service::UiServiceBroker`.
use super::brand::{self, IconId, IconPalette};
use super::fb::Canvas;
use super::kit::{self, State};
use super::text::{self as tx, Face};
use alloc::{format, string::String, vec::Vec};
use hkos_kernel::controls::{ControlEvent, ControlGalleryState, KeyCode, KeyEvent as CKeyEvent, PointerEvent};
use hkos_kernel::keymap::{Key, KeyEvent};
use hkos_kernel::layout::{Edges, FlexSpec, LayoutKind, LayoutTree, Rect as LRect, Size as LSize};
use hkos_kernel::notifications::{
    ConfirmationKind, FeedbackActionKind, InteractionState, NotifPriority, NotificationCenter, ToastAction,
};
use hkos_kernel::theme::Colors;
use hkos_kernel::ui_service::{
    InvocationSource, UiActionId, UiActionPayload, UiServiceBroker, UiServiceEvent, UiSessionContext,
};

pub const ID_TOAST_BTN: u32 = 101;
pub const ID_CONFIRM_BTN: u32 = 102;
pub const ID_DIALOG_OK: u32 = 103;
pub const ID_DIALOG_CANCEL: u32 = 104;
pub const ID_DIALOG_UNDO: u32 = 105;

pub struct GalleryHost {
    pub state: ControlGalleryState,
    pub broker: UiServiceBroker,
    pub last_event: String,
    pub active_confirm: Option<u64>,
    pub layout_nodes: usize,
    rects: Vec<(u32, (i32, i32, i32, i32))>,
}

impl GalleryHost {
    pub fn new() -> Self {
        Self {
            state: ControlGalleryState::new(),
            broker: UiServiceBroker::with_defaults(),
            last_event: String::from("Ready — Tab/Click controls, T: Toast, C: Confirm"),
            active_confirm: None,
            layout_nodes: 0,
            rects: Vec::new(),
        }
    }

    pub fn icon_palette(p: Colors) -> IconPalette {
        IconPalette {
            primary: p.text, secondary: p.text2, accent: p.accent, highlight: p.accent2,
            success: p.success, warning: p.warning, error: p.error, on_accent: p.on_accent(),
        }
    }

    fn dispatch_service(&mut self, uid: u32, action: UiActionId, payload: UiActionPayload, notif: &mut NotificationCenter) {
        let now = crate::time::uptime_ms();
        let sess = if uid == 0 {
            UiSessionContext::root(1, InvocationSource::ShellUi)
        } else {
            UiSessionContext::user(1, uid, uid, InvocationSource::ShellUi)
        };
        match self.broker.submit(sess, action, payload, now) {
            Ok((rid, _)) => {
                self.broker.dispatch_one(|req, tok, progress| {
                    if tok.is_cancelled() { return Err(hkos_kernel::ui_service::UiServiceError::Cancelled); }
                    progress(1, 1, "completed");
                    Ok(format!("{:?} ok (req #{})", req.action, req.request_id))
                });
                for ev in self.broker.drain_events(8) {
                    if let UiServiceEvent::Completed { summary, .. } = ev {
                        self.last_event = summary.clone();
                        notif.push_with_options(
                            "gallery",
                            "UI Service Action",
                            &summary,
                            NotifPriority::Info,
                            now,
                            Some(4500),
                            Some(ToastAction { id: String::from("dismiss"), label: String::from("Dismiss"), kind: FeedbackActionKind::Cancel }),
                        );
                        crate::kprintln!("HKOS_GALLERY_SERVICE ok=true req={} {}", rid, summary);
                    }
                }
            }
            Err(err) => {
                self.last_event = format!("Denied: {:?}", err);
                notif.push_with_options("gallery", "Action Denied", &self.last_event, NotifPriority::Warning, now, Some(5000), None);
            }
        }
    }

    fn build_layout(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let mut tree = LayoutTree::new();
        let root = tree.add_node(LayoutKind::Flex(FlexSpec::column(10)));
        if let Some(n) = tree.node_mut(root) { n.padding = Edges::all(16); }
        let hdr = tree.add_leaf(LSize::new(w - 32, 34));
        let row_btns = tree.add_node(LayoutKind::Flex(FlexSpec::row(8)));
        let b1 = tree.add_leaf(LSize::new(138, 30));
        let b2 = tree.add_leaf(LSize::new(132, 30));
        let b3 = tree.add_leaf(LSize::new(136, 30));
        let b4 = tree.add_leaf(LSize::new(112, 30));
        for b in [b1, b2, b3, b4] { tree.add_child(row_btns, b); }
        let row_inputs = tree.add_node(LayoutKind::Flex(FlexSpec::row(12)));
        let in1 = tree.add_leaf(LSize::new((w - 44) / 2, 54));
        let in2 = tree.add_leaf(LSize::new((w - 44) / 2, 54));
        tree.add_child(row_inputs, in1); tree.add_child(row_inputs, in2);
        let row_tabs = tree.add_leaf(LSize::new(w - 32, 32));
        let row_mid = tree.add_node(LayoutKind::Flex(FlexSpec::row(12)));
        let left_col = tree.add_leaf(LSize::new((w - 44) / 2, 138));
        let right_col = tree.add_leaf(LSize::new((w - 44) / 2, 138));
        tree.add_child(row_mid, left_col); tree.add_child(row_mid, right_col);
        let row_act = tree.add_node(LayoutKind::Flex(FlexSpec::row(8)));
        let tbtn = tree.add_leaf(LSize::new(160, 28));
        let cbtn = tree.add_leaf(LSize::new(178, 28));
        let log_box = tree.add_leaf(LSize::new((w - 386).max(160), 28));
        for c in [tbtn, cbtn, log_box] { tree.add_child(row_act, c); }
        let foot = tree.add_leaf(LSize::new(w - 32, 74));
        for r in [hdr, row_btns, row_inputs, row_tabs, row_mid, row_act, foot] { tree.add_child(root, r); }
        let scale_permille = (tx::scale() * 10).max(1000);
        tree.layout(root, LRect::new(x, y, w, h.max(460)), scale_permille);
        self.layout_nodes = 18;
        self.rects.clear();
        let grab = |id| tree.node(id).map(|n| (n.rect.x, n.rect.y, n.rect.width, n.rect.height)).unwrap_or((x, y, 0, 0));
        self.rects.push((0, grab(hdr)));
        self.rects.push((1, grab(b1)));
        self.rects.push((4, grab(b2)));
        self.rects.push((2, grab(b3)));
        self.rects.push((3, grab(b4)));
        self.rects.push((5, grab(in1)));
        self.rects.push((6, grab(in2)));
        self.rects.push((14, grab(row_tabs)));
        self.rects.push((9, grab(left_col)));
        self.rects.push((8, grab(right_col)));
        self.rects.push((ID_TOAST_BTN, grab(tbtn)));
        self.rects.push((ID_CONFIRM_BTN, grab(cbtn)));
        self.rects.push((99, grab(log_box)));
        self.rects.push((18, grab(foot)));
    }

    fn rect_of(&self, id: u32) -> (i32, i32, i32, i32) {
        self.rects.iter().find(|(k, _)| *k == id).map_or((0, 0, 0, 0), |(_, r)| *r)
    }

    fn kit_state(s: InteractionState, pressed: bool) -> State {
        if pressed { return State::Pressed; }
        match s {
            InteractionState::Normal => State::Normal,
            InteractionState::Hover => State::Hover,
            InteractionState::Active => State::Pressed,
            InteractionState::Focus => State::Focused,
            InteractionState::Disabled => State::Disabled,
            InteractionState::Error => State::Error,
            InteractionState::Busy => State::Loading,
            InteractionState::Selected => State::Selected,
            InteractionState::Success => State::Normal,
        }
    }

    pub fn draw(&mut self, c: &mut Canvas, pal: Colors, x: i32, y: i32, w: i32, h: i32, scroll: i32, notif: &NotificationCenter) {
        c.fill(x, y, w, h, pal.surface);
        self.build_layout(x, y - scroll, w, h);
        let ipal = Self::icon_palette(pal);
        let stats = self.broker.stats();

        let (hx, hy, hw, _) = self.rect_of(0);
        brand::draw_icon(c, IconId::Programs, 24, hx, hy + 4, &ipal);
        tx::draw(c, hx + 32, hy + 2, "HKOS Control Gallery", Face::Semibold, 20, pal.text);
        let badge = format!("Layout: {} nodes | Service: {}/{} ok", self.layout_nodes, stats.completed, stats.submitted);
        let bw = tx::measure(&badge, Face::Regular, 12) + 14;
        c.fill_rounded(hx + hw - bw, hy + 6, bw, 22, [8; 4], pal.control_bg(), 235);
        c.stroke_rounded(hx + hw - bw, hy + 6, bw, 22, 8, 1, pal.border(false), 210);
        tx::draw_center(c, hx + hw - bw / 2, hy + 9, bw - 8, &badge, Face::Regular, 12, pal.text2);

        // 1. State showcase buttons: Focused, Pressed, Disabled, Busy
        let b1 = self.rect_of(1);
        kit::themed_button(c, pal, b1.0, b1.1, b1.2, b1.3, &self.state.primary_btn.label, Self::kit_state(self.state.primary_btn.state, self.state.primary_btn.pressed));
        let b2 = self.rect_of(4);
        kit::themed_button(c, pal, b2.0, b2.1, b2.2, b2.3, &self.state.pressed_btn.label, Self::kit_state(self.state.pressed_btn.state, self.state.pressed_btn.pressed));
        let b3 = self.rect_of(2);
        kit::themed_button(c, pal, b3.0, b3.1, b3.2, b3.3, &self.state.disabled_btn.label, Self::kit_state(self.state.disabled_btn.state, false));
        let b4 = self.rect_of(3);
        kit::themed_button(c, pal, b4.0, b4.1, b4.2, b4.3, &self.state.busy_btn.label, Self::kit_state(self.state.busy_btn.state, false));

        // 2. Text inputs: Normal/Focused editable + Error validation state
        let in1 = self.rect_of(5);
        tx::draw_fit(c, in1.0, in1.1, &self.state.text_input.label, Face::Semibold, 12, pal.text2, in1.2);
        let in1_foc = self.state.focused_slot == 1;
        c.fill_rounded(in1.0, in1.1 + 18, in1.2, 30, [8; 4], pal.control_bg(), 245);
        c.stroke_rounded(in1.0, in1.1 + 18, in1.2, 30, 8, if in1_foc { 2 } else { 1 }, if in1_foc { pal.focus_ring() } else { pal.border(false) }, 240);
        let t1 = if self.state.text_input.text.is_empty() { &self.state.text_input.placeholder } else { &self.state.text_input.text };
        tx::draw_fit(c, in1.0 + 10, in1.1 + 25, t1, Face::Regular, 13, if self.state.text_input.text.is_empty() { pal.text2 } else { pal.text }, in1.2 - 20);

        let in2 = self.rect_of(6);
        tx::draw_fit(c, in2.0, in2.1, &format!("{} (Error state)", self.state.error_input.label), Face::Semibold, 12, pal.error, in2.2);
        c.fill_rounded(in2.0, in2.1 + 18, in2.2, 26, [8; 4], pal.control_bg(), 245);
        c.stroke_rounded(in2.0, in2.1 + 18, in2.2, 26, 8, 2, pal.error, 255);
        tx::draw_fit(c, in2.0 + 10, in2.1 + 23, &self.state.error_input.text, Face::Regular, 13, pal.text, in2.2 - 20);
        if let Some(err) = &self.state.error_input.error_text {
            tx::draw_fit(c, in2.0 + 2, in2.1 + 46, err, Face::Regular, 11, pal.error, in2.2 - 4);
        }

        // 3. Tabs bar
        let tr = self.rect_of(14);
        let ntabs = self.state.tabs.tabs.len().max(1) as i32;
        let tw = (tr.2 - (ntabs - 1) * 6) / ntabs;
        for (i, tab) in self.state.tabs.tabs.iter().enumerate() {
            let tx0 = tr.0 + i as i32 * (tw + 6);
            let st = if tab.disabled { State::Disabled } else if i == self.state.tabs.active { State::Selected } else if self.state.focused_slot == 8 { State::Focused } else { State::Normal };
            kit::themed_button(c, pal, tx0, tr.1, tw, 28, &tab.title, st);
        }

        // 4. Mid left: Slider, Switch, Checkbox, ProgressBar
        let lc = self.rect_of(9);
        c.fill_rounded(lc.0, lc.1, lc.2, lc.3, [12; 4], pal.control_bg(), if pal.is_light() || pal.is_high_contrast() { 235 } else { 110 });
        c.stroke_rounded(lc.0, lc.1, lc.2, lc.3, 12, 1, pal.border(false), 210);
        tx::draw_fit(c, lc.0 + 12, lc.1 + 8, &format!("{}: {}%", self.state.slider.label, self.state.slider.value), Face::Semibold, 12, pal.text, lc.2 - 24);
        let sl_st = if self.state.focused_slot == 4 { State::Focused } else { State::Normal };
        kit::slider(c, pal, lc.0 + 12, lc.1 + 36, lc.2 - 24, self.state.slider.value * 10, sl_st);
        tx::draw_fit(c, lc.0 + 12, lc.1 + 54, &self.state.switch.label, Face::Regular, 13, pal.text, lc.2 - 74);
        kit::themed_switch(c, pal, lc.0 + lc.2 - 56, lc.1 + 50, self.state.switch.checked, if self.state.focused_slot == 6 { State::Focused } else { State::Normal });
        tx::draw_fit(c, lc.0 + 12, lc.1 + 84, &self.state.checkbox.label, Face::Regular, 13, pal.text, lc.2 - 54);
        let (cbx, cby) = (lc.0 + lc.2 - 32, lc.1 + 82);
        c.fill_rounded(cbx, cby, 20, 20, [5; 4], if self.state.checkbox.checked { pal.accent } else { pal.surface }, 240);
        c.stroke_rounded(cbx, cby, 20, 20, 5, if self.state.focused_slot == 7 { 2 } else { 1 }, if self.state.focused_slot == 7 { pal.focus_ring() } else { pal.border(true) }, 255);
        if self.state.checkbox.checked { tx::draw_center(c, cbx + 10, cby + 1, 18, "\u{2713}", Face::Semibold, 13, pal.on_accent()); }
        let frac = (self.state.progress.value_permille as i32 * 256 / 1000).clamp(0, 256);
        tx::draw_fit(c, lc.0 + 12, lc.1 + 110, &format!("{} ({}%)", self.state.progress.label, self.state.progress.value_permille / 10), Face::Regular, 11, pal.text2, lc.2 - 24);
        kit::themed_progress(c, pal, lc.0 + 12, lc.1 + 126, lc.2 - 24, frac);

        // 5. Mid right: ListView + ComboBox + Table preview
        let rc = self.rect_of(8);
        c.fill_rounded(rc.0, rc.1, rc.2, rc.3, [12; 4], pal.control_bg(), if pal.is_light() || pal.is_high_contrast() { 235 } else { 110 });
        c.stroke_rounded(rc.0, rc.1, rc.2, rc.3, 12, 1, pal.border(false), 210);
        let sel_profile = self.state.combo_box.list.selected.and_then(|i| self.state.combo_box.list.items.get(i)).map(|i| i.label.as_str()).unwrap_or("Balanced");
        tx::draw_fit(c, rc.0 + 12, rc.1 + 8, &format!("{}: {}", self.state.combo_box.label, sel_profile), Face::Semibold, 12, pal.accent, rc.2 - 24);
        for (i, item) in self.state.list_view.items.iter().enumerate() {
            let iy = rc.1 + 32 + i as i32 * 32;
            let sel = self.state.list_view.selected == Some(i);
            if sel { c.fill_rounded(rc.0 + 8, iy, rc.2 - 16, 28, [6; 4], pal.accent, 42); }
            let ic = if item.disabled { IconId::StatusWarning } else { IconId::DriveInternal };
            brand::draw_icon(c, ic, 16, rc.0 + 14, iy + 6, &ipal);
            let fg = if item.disabled { pal.text2 } else { pal.text };
            tx::draw_fit(c, rc.0 + 36, iy + 6, &item.label, Face::Regular, 13, fg, rc.2 - 110);
            if let Some(d) = &item.detail { tx::draw_fit(c, rc.0 + rc.2 - 66, iy + 6, d, Face::Regular, 11, pal.text2, 54); }
        }

        // 6. Action row: Toast trigger, Confirmation trigger, live status
        let tb = self.rect_of(ID_TOAST_BTN);
        kit::themed_button(c, pal, tb.0, tb.1, tb.2, tb.3, "Send Toast (T)", State::Normal);
        let cb = self.rect_of(ID_CONFIRM_BTN);
        kit::themed_button(c, pal, cb.0, cb.1, cb.2, cb.3, "Confirm Reset (C)", State::Normal);
        let lb = self.rect_of(99);
        tx::draw_fit(c, lb.0 + 4, lb.1 + 6, &format!("Events: {} | Slot {}", self.state.event_log.len(), self.state.focused_slot), Face::Regular, 12, pal.text2, lb.2 - 8);

        // 7. Footer: active ConfirmationPrompt OR live UiServiceBroker log
        let ft = self.rect_of(18);
        c.fill_rounded(ft.0, ft.1, ft.2, ft.3, [10; 4], pal.control_bg(), if pal.is_light() || pal.is_high_contrast() { 235 } else { 120 });
        let pending = self.active_confirm.and_then(|id| notif.confirmation(id));
        if let Some(prompt) = pending {
            let border = match prompt.status {
                hkos_kernel::notifications::ConfirmationStatus::Pending => pal.warning,
                hkos_kernel::notifications::ConfirmationStatus::Confirmed => pal.success,
                _ => pal.border(false),
            };
            c.stroke_rounded(ft.0, ft.1, ft.2, ft.3, 10, 2, border, 240);
            brand::draw_icon(c, IconId::StatusWarning, 18, ft.0 + 12, ft.1 + 10, &ipal);
            tx::draw_fit(c, ft.0 + 36, ft.1 + 8, &format!("{}: {}", prompt.title, prompt.body), Face::Semibold, 13, pal.text, ft.2 - 48);
            tx::draw_fit(c, ft.0 + 12, ft.1 + 32, &format!("Status: {:?}  (Y: Confirm  N: Cancel  U: Undo)", prompt.status), Face::Regular, 12, pal.text2, ft.2 - 24);
            kit::themed_button(c, pal, ft.0 + 12, ft.1 + 48, 96, 22, &prompt.confirm_label, State::Selected);
            kit::themed_button(c, pal, ft.0 + 116, ft.1 + 48, 86, 22, &prompt.cancel_label, State::Normal);
            kit::themed_button(c, pal, ft.0 + 210, ft.1 + 48, 82, 22, "Undo", State::Normal);
        } else {
            c.stroke_rounded(ft.0, ft.1, ft.2, ft.3, 10, 1, pal.border(false), 210);
            brand::draw_icon(c, IconId::StatusInfo, 18, ft.0 + 12, ft.1 + 10, &ipal);
            tx::draw_fit(c, ft.0 + 36, ft.1 + 10, &self.last_event, Face::Semibold, 13, pal.text, ft.2 - 48);
            tx::draw_fit(c, ft.0 + 12, ft.1 + 38, "Tab: Cycle Focus  \u{2022}  Enter/Space: Activate  \u{2022}  T: Nonblocking Toast  \u{2022}  C: Confirmation", Face::Regular, 12, pal.text2, ft.2 - 24);
        }
    }

    pub fn on_key(&mut self, ev: KeyEvent, uid: u32, notif: &mut NotificationCenter) {
        let now = crate::time::uptime_ms();
        match ev.key {
            Key::Char(b't') | Key::Char(b'T') if self.state.focused_slot != 1 => {
                self.dispatch_service(uid, UiActionId::ToggleQuickSetting, UiActionPayload::Text(String::from("gallery-toast")), notif);
                return;
            }
            Key::Char(b'c') | Key::Char(b'C') if self.state.focused_slot != 1 => {
                let cid = notif.request_confirmation("Confirm Reset", "Reset gallery controls to defaults?", ConfirmationKind::Reversible, "Reset", "Cancel", Some(8000));
                self.active_confirm = Some(cid);
                self.last_event = format!("Confirmation #{} pending", cid);
                return;
            }
            Key::Char(b'y') | Key::Char(b'Y') if self.active_confirm.is_some() => {
                if let Some(id) = self.active_confirm {
                    if notif.confirm_prompt(id, now) {
                        self.state = ControlGalleryState::new();
                        self.dispatch_service(uid, UiActionId::Custom(1), UiActionPayload::Text(String::from("reset-confirmed")), notif);
                    }
                }
                return;
            }
            Key::Char(b'n') | Key::Char(b'N') | Key::Escape if self.active_confirm.is_some() => {
                if let Some(id) = self.active_confirm { notif.cancel_prompt(id, now); }
                self.active_confirm = None;
                self.last_event = String::from("Confirmation cancelled");
                return;
            }
            Key::Char(b'u') | Key::Char(b'U') if self.active_confirm.is_some() => {
                if let Some(id) = self.active_confirm {
                    if notif.undo_prompt(id, now) { self.last_event = String::from("Confirmation undone within window"); }
                }
                return;
            }
            _ => {}
        }
        let code = match ev.key {
            Key::Tab if ev.shift => KeyCode::BackTab,
            Key::Tab => KeyCode::Tab,
            Key::Enter => KeyCode::Enter,
            Key::Char(b' ') => KeyCode::Space,
            Key::Escape => KeyCode::Escape,
            Key::Up => KeyCode::Up,
            Key::Down => KeyCode::Down,
            Key::Left => KeyCode::Left,
            Key::Right => KeyCode::Right,
            Key::Home => KeyCode::Home,
            Key::End => KeyCode::End,
            Key::Backspace => KeyCode::Backspace,
            Key::Delete => KeyCode::Delete,
            Key::Char(c) => KeyCode::Char(c as char),
            _ => return,
        };
        if let Some(cev) = self.state.on_key(CKeyEvent { key: code, ctrl: ev.ctrl, shift: ev.shift }) {
            self.handle_control_event(cev, uid, notif);
        }
    }

    pub fn on_click(&mut self, mx: i32, my: i32, uid: u32, notif: &mut NotificationCenter) {
        let now = crate::time::uptime_ms();
        let hit = |r: (i32, i32, i32, i32)| mx >= r.0 && mx < r.0 + r.2 && my >= r.1 && my < r.1 + r.3;
        if let Some(id) = self.active_confirm {
            let ft = self.rect_of(18);
            if hit((ft.0 + 12, ft.1 + 48, 96, 22)) {
                if notif.confirm_prompt(id, now) {
                    self.state = ControlGalleryState::new();
                    self.dispatch_service(uid, UiActionId::Custom(1), UiActionPayload::Text(String::from("reset-confirmed")), notif);
                }
                return;
            } else if hit((ft.0 + 116, ft.1 + 48, 86, 22)) {
                notif.cancel_prompt(id, now);
                self.active_confirm = None;
                self.last_event = String::from("Confirmation cancelled");
                return;
            } else if hit((ft.0 + 210, ft.1 + 48, 82, 22)) {
                if notif.undo_prompt(id, now) { self.last_event = String::from("Confirmation undone"); }
                return;
            }
        }
        if hit(self.rect_of(ID_TOAST_BTN)) {
            self.dispatch_service(uid, UiActionId::ToggleQuickSetting, UiActionPayload::Text(String::from("gallery-toast")), notif);
            return;
        }
        if hit(self.rect_of(ID_CONFIRM_BTN)) {
            let cid = notif.request_confirmation("Confirm Reset", "Reset gallery controls to defaults?", ConfirmationKind::Reversible, "Reset", "Cancel", Some(8000));
            self.active_confirm = Some(cid);
            self.last_event = format!("Confirmation #{} pending", cid);
            return;
        }
        for &(id, r) in &self.rects.clone() {
            if !hit(r) { continue; }
            match id {
                1 | 2 | 3 | 4 => {
                    self.state.focus_slot(0);
                    let _ = self.state.on_pointer(id, PointerEvent::Down { x: mx - r.0, y: my - r.1 });
                    if let Some(cev) = self.state.on_pointer(id, PointerEvent::Up { x: mx - r.0, y: my - r.1 }) {
                        self.handle_control_event(cev, uid, notif);
                    }
                }
                5 => self.state.focus_slot(1),
                14 => {
                    self.state.focus_slot(8);
                    let n = self.state.tabs.tabs.len().max(1) as i32;
                    let idx = ((mx - r.0) * n / r.2.max(1)).clamp(0, n - 1) as usize;
                    if let Some(t) = self.state.tabs.tabs.get(idx) {
                        if !t.disabled { self.state.tabs.active = idx; self.last_event = format!("Tab selected: {}", t.title); }
                    }
                }
                9 => {
                    let rel_y = my - r.1;
                    if rel_y < 48 {
                        self.state.focus_slot(4);
                        let v = ((mx - r.0 - 12) * 100 / (r.2 - 24).max(1)).clamp(0, 100);
                        self.state.slider.value = v;
                        self.state.progress.set_fraction(v as u64, 100);
                        self.dispatch_service(uid, UiActionId::Custom(2), UiActionPayload::Numeric(v as i64), notif);
                    } else if rel_y < 78 {
                        self.state.focus_slot(6);
                        let _ = self.state.on_pointer(12, PointerEvent::Down { x: 0, y: 0 });
                        if let Some(cev) = self.state.on_pointer(12, PointerEvent::Up { x: 0, y: 0 }) {
                            self.handle_control_event(cev, uid, notif);
                        }
                    } else if rel_y < 108 {
                        self.state.focus_slot(7);
                        let _ = self.state.on_pointer(13, PointerEvent::Down { x: 0, y: 0 });
                        if let Some(cev) = self.state.on_pointer(13, PointerEvent::Up { x: 0, y: 0 }) {
                            self.handle_control_event(cev, uid, notif);
                        }
                    }
                }
                8 => {
                    let rel_y = my - r.1;
                    if rel_y < 28 {
                        self.state.focus_slot(2);
                        let n = self.state.combo_box.list.items.len().max(1);
                        let next = (self.state.combo_box.list.selected.unwrap_or(0) + 1) % n;
                        let _ = self.state.combo_box.list.select(next);
                        if let Some(it) = self.state.combo_box.list.items.get(next) {
                            self.last_event = format!("Profile combo: {}", it.label);
                        }
                    } else {
                        self.state.focus_slot(3);
                        let idx = ((rel_y - 32) / 32).max(0) as usize;
                        let pick = self.state.list_view.items.get(idx).filter(|it| !it.disabled).map(|it| it.label.clone());
                        if let Some(label) = pick {
                            let _ = self.state.list_view.select(idx);
                            self.last_event = format!("Volume selected: {}", label);
                        }
                    }
                }
                _ => {}
            }
            return;
        }
    }

    fn handle_control_event(&mut self, cev: ControlEvent, uid: u32, notif: &mut NotificationCenter) {
        match cev {
            ControlEvent::Clicked(1) => self.dispatch_service(uid, UiActionId::ApplyTheme, UiActionPayload::Text(String::from("gallery-apply")), notif),
            ControlEvent::Toggled(id, on) => self.dispatch_service(uid, UiActionId::ToggleQuickSetting, UiActionPayload::Setting { key: format!("toggle-{}", id), value: format!("{}", on) }, notif),
            ControlEvent::ValueChanged(9, v) => {
                self.state.progress.set_fraction(v.clamp(0, 100) as u64, 100);
                self.dispatch_service(uid, UiActionId::Custom(2), UiActionPayload::Numeric(v as i64), notif);
            }
            other => { self.last_event = format!("ControlEvent: {:?}", other); }
        }
    }
}
