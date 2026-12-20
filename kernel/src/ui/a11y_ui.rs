// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Live M06 Accessibility & Adaptive UI panel (`F8` or Settings) + On-Screen Keyboard (OSK)
//! + Screen Reader overlay backed by `pure::accessibility`.
use super::brand::{self, IconId};
use super::fb::Canvas;
use super::gallery::GalleryHost;
use super::kit::{self, State};
use super::text::{self as tx, Face};
use alloc::{format, string::String};
use hkos_kernel::accessibility::{
    A11yBounds, A11yDiagnostics, A11yNode, A11yNodeId, A11yRole, A11yTree, AdaptiveUserMode,
    AudiencePreset, KeyboardNav, OnScreenKeyboard, OskLayout, ScreenReaderEngine,
    UserComplexityMode, VisualA11y,
};
use hkos_kernel::keymap::{Key, KeyEvent};
use hkos_kernel::theme::Colors;

pub const A11Y_ROWS: usize = 9;

pub struct A11yHost {
    pub tree: A11yTree,
    pub kbd: KeyboardNav,
    pub reader: ScreenReaderEngine,
    pub visual: VisualA11y,
    pub osk: OnScreenKeyboard,
    pub adaptive: AdaptiveUserMode,
    pub reset_count: u32,
    pub selected: usize,
    pub last_spoken: String,
    pub osk_typed: String,
}

impl A11yHost {
    pub fn new() -> Self {
        let mut tree = A11yTree::new();
        let _ = tree.insert_node(A11yNode::new(A11yNodeId(1), A11yRole::Window, String::from("Accessibility & Adaptive UI"), A11yBounds::new(120, 40, 620, 520)), None);
        for (idx, name) in [
            "Screen Reader Overlay", "High Contrast Mode", "Text Scale", "Reduced Motion",
            "Magnifier", "On-Screen Keyboard (OSK)", "Adaptive Complexity Mode", "Audience Preset", "Emergency Reset",
        ].iter().enumerate() {
            let role = if idx == 8 { A11yRole::Button } else { A11yRole::ToggleButton };
            let _ = tree.insert_node(A11yNode::new(A11yNodeId(10 + idx as u32), role, String::from(*name), A11yBounds::new(140, 110 + idx as i32 * 40, 560, 34)), Some(A11yNodeId(1)));
        }
        let _ = tree.set_focus(Some(A11yNodeId(10)));
        Self {
            tree,
            kbd: KeyboardNav::default(),
            reader: ScreenReaderEngine::new(),
            visual: VisualA11y::default(),
            osk: OnScreenKeyboard::default(),
            adaptive: AdaptiveUserMode::for_preset(UserComplexityMode::Standard, AudiencePreset::Default),
            reset_count: 0,
            selected: 0,
            last_spoken: String::from("Ready — press Enter/Space to toggle, E for Emergency Reset"),
            osk_typed: String::new(),
        }
    }

    fn announce_selected(&mut self) {
        let nid = A11yNodeId(10 + self.selected as u32);
        let _ = self.tree.set_focus(Some(nid));
        if let Some(node) = self.tree.node(nid).cloned() {
            self.reader.announce_node(&node);
            self.last_spoken = format!("{:?}: {}", node.role, node.name);
        }
    }

    pub fn activate_row(&mut self, row: usize, screen_h: i32) -> (Option<bool>, Option<u16>, Option<bool>) {
        // Returns optional (high_contrast, text_scale_pct, reduced_motion) live sync hints for desktop.rs
        self.selected = row.min(A11Y_ROWS - 1);
        let (mut hc, mut sc, mut rm) = (None, None, None);
        match self.selected {
            0 => {
                self.reader.enabled = !self.reader.enabled;
                if self.reader.enabled { self.announce_selected(); }
                else { self.reader.stop_now(); self.last_spoken = String::from("Screen Reader paused"); }
                crate::kprintln!("HKOS_A11Y_SCREEN_READER enabled={}", self.reader.enabled);
            }
            1 => {
                self.visual.high_contrast = !self.visual.high_contrast;
                hc = Some(self.visual.high_contrast);
                self.last_spoken = format!("High Contrast: {}", if self.visual.high_contrast { "On" } else { "Off" });
            }
            2 => {
                let next = match self.visual.text_scale_permille {
                    1000 => 1250, 1250 => 1500, 1500 => 2000, _ => 1000,
                };
                self.visual.set_text_scale(next);
                sc = Some(next / 10);
                self.last_spoken = format!("Text Scale: {}%", next / 10);
            }
            3 => {
                self.visual.reduced_motion = !self.visual.reduced_motion;
                rm = Some(self.visual.reduced_motion);
                self.last_spoken = format!("Reduced Motion: {}", if self.visual.reduced_motion { "On" } else { "Off" });
            }
            4 => {
                self.visual.magnifier.enabled = !self.visual.magnifier.enabled;
                self.last_spoken = format!("Magnifier: {}", if self.visual.magnifier.enabled { "Active (2.0x)" } else { "Off" });
            }
            5 => {
                if self.osk.visible { self.osk.hide(); }
                else { self.osk.show_for_focus(A11yBounds::new(140, 120, 400, 32), screen_h, false); }
                crate::kprintln!("HKOS_A11Y_OSK visible={}", self.osk.visible);
                self.last_spoken = format!("On-Screen Keyboard: {}", if self.osk.visible { "Visible" } else { "Hidden" });
            }
            6 => {
                let next = match self.adaptive.complexity {
                    UserComplexityMode::Simple => UserComplexityMode::Standard,
                    UserComplexityMode::Standard => UserComplexityMode::Expert,
                    UserComplexityMode::Expert => UserComplexityMode::Simple,
                };
                self.adaptive = AdaptiveUserMode::for_preset(next, self.adaptive.audience);
                self.last_spoken = format!("Complexity Mode: {:?}", next);
                crate::kprintln!("HKOS_ADAPTIVE_MODE complexity={:?} audience={:?}", self.adaptive.complexity, self.adaptive.audience);
            }
            7 => {
                let next = match self.adaptive.audience {
                    AudiencePreset::Default => AudiencePreset::Elder,
                    AudiencePreset::Elder => AudiencePreset::Child,
                    AudiencePreset::Child => AudiencePreset::Default,
                };
                self.adaptive = AdaptiveUserMode::for_preset(self.adaptive.complexity, next);
                self.visual.set_text_scale(self.adaptive.recommended_scale_permille);
                sc = Some(self.adaptive.recommended_scale_permille / 10);
                self.last_spoken = format!("Audience Preset: {:?} ({}%)", next, self.adaptive.recommended_scale_permille / 10);
            }
            _ => {
                let diag = A11yDiagnostics::emergency_reset(
                    &mut self.visual, &mut self.kbd, &mut self.reader, &mut self.osk, &mut self.tree, &mut self.reset_count,
                );
                self.adaptive = AdaptiveUserMode::for_preset(UserComplexityMode::Standard, AudiencePreset::Default);
                hc = Some(false); sc = Some(100); rm = Some(false);
                self.last_spoken = format!("Emergency Reset #{} complete", diag.emergency_reset_count);
                crate::kprintln!("HKOS_A11Y_EMERGENCY_RESET count={}", diag.emergency_reset_count);
            }
        }
        (hc, sc, rm)
    }

    pub fn on_key(&mut self, ev: KeyEvent, screen_h: i32) -> (Option<bool>, Option<u16>, Option<bool>) {
        match ev.key {
            Key::Up => { self.selected = self.selected.saturating_sub(1); self.announce_selected(); (None, None, None) }
            Key::Down => { self.selected = (self.selected + 1).min(A11Y_ROWS - 1); self.announce_selected(); (None, None, None) }
            Key::Enter | Key::Char(b' ') | Key::Left | Key::Right => self.activate_row(self.selected, screen_h),
            Key::Char(b'e') | Key::Char(b'E') => self.activate_row(8, screen_h),
            Key::Char(b'k') | Key::Char(b'K') => self.activate_row(5, screen_h),
            Key::Char(b's') | Key::Char(b'S') => self.activate_row(0, screen_h),
            _ => (None, None, None),
        }
    }

    pub fn draw_panel(&self, c: &mut Canvas, pal: Colors, x: i32, y: i32, w: i32, h: i32) {
        c.fill(x, y, w, h, pal.surface);
        let ipal = GalleryHost::icon_palette(pal);
        brand::draw_icon(c, IconId::StatusInfo, 22, x + 18, y + 14, &ipal);
        tx::draw(c, x + 48, y + 12, "Accessibility & Adaptive UI", Face::Semibold, 20, pal.text);
        let tts = format!("A11yTree: 10 nodes | Offline TTS: {:?}", self.reader.provider);
        tx::draw_fit(c, x + 18, y + 40, &tts, Face::Regular, 12, pal.text2, w - 36);
        let rows: [(&str, String, Option<bool>); A11Y_ROWS] = [
            ("Screen Reader Overlay (S)", String::new(), Some(self.reader.enabled)),
            ("High Contrast Mode", String::new(), Some(self.visual.high_contrast)),
            ("Text Scale", format!("{}%", self.visual.text_scale_permille / 10), None),
            ("Reduced Motion", String::new(), Some(self.visual.reduced_motion)),
            ("Focus Magnifier", String::new(), Some(self.visual.magnifier.enabled)),
            ("On-Screen Keyboard (K)", String::new(), Some(self.osk.visible)),
            ("Adaptive Complexity Mode", format!("{:?} (hit >= {}dp)", self.adaptive.complexity, self.adaptive.min_hit_target_dp), None),
            ("Audience Preset", format!("{:?}", self.adaptive.audience), None),
            ("Emergency Reset (E)", format!("Resets: {}", self.reset_count), None),
        ];
        for (i, (label, val, sw)) in rows.iter().enumerate() {
            let ry = y + 66 + i as i32 * 38;
            if ry + 34 > y + h - 44 { break; }
            let st = if i == self.selected { State::Focused } else { State::Normal };
            if i == self.selected { c.fill_rounded(x + 12, ry - 3, w - 24, 34, [8; 4], pal.accent, 26); }
            if i == 8 {
                kit::themed_button(c, pal, x + 18, ry, w - 36, 28, &format!("Emergency Accessibility Reset (E)  [{}]", self.reset_count), st);
            } else if let Some(on) = *sw {
                tx::draw_fit(c, x + 20, ry + 5, label, Face::Regular, 14, pal.text, w - 96);
                kit::themed_switch(c, pal, x + w - 66, ry + 2, on, st);
            } else {
                tx::draw_fit(c, x + 20, ry + 5, label, Face::Regular, 14, pal.text, w - 220);
                let vw = tx::measure(val, Face::Semibold, 13);
                tx::draw(c, x + w - 24 - vw, ry + 6, val, Face::Semibold, 13, pal.accent);
            }
        }
        // Live Speech / Diagnostics status strip
        let fy = y + h - 42;
        c.fill_rounded(x + 14, fy, w - 28, 32, [8; 4], pal.control_bg(), 235);
        c.stroke_rounded(x + 14, fy, w - 28, 32, 8, 1, pal.border(false), 210);
        let note = if self.osk_typed.is_empty() { self.last_spoken.clone() } else { format!("{} | OSK: \"{}\"", self.last_spoken, self.osk_typed) };
        tx::draw_fit(c, x + 24, fy + 7, &note, Face::Regular, 12, pal.text, w - 48);
    }

    pub fn draw_reader_banner(&self, c: &mut Canvas, pal: Colors, sw: i32) {
        if !self.reader.enabled { return; }
        let text = format!("Screen Reader: {}", self.last_spoken);
        let bw = (tx::measure(&text, Face::Semibold, 13) + 32).clamp(260, sw - 40);
        let bx = (sw - bw) / 2;
        c.reset_clip();
        c.fill_rounded(bx, 10, bw, 32, [12; 4], pal.surface, 245);
        c.stroke_rounded(bx, 10, bw, 32, 12, 2, pal.focus_ring(), 255);
        tx::draw_center(c, sw / 2, 17, bw - 20, &text, Face::Semibold, 13, pal.text);
    }

    pub fn draw_osk(&self, c: &mut Canvas, pal: Colors, sw: i32, sh: i32) {
        if !self.osk.visible { return; }
        let b = self.osk.bounds(sw, sh - 72);
        let (ox, oy, ow, oh) = (b.x + 80.min(sw / 10), b.y, (b.width - 160.min(sw / 5)).max(320), b.height.min(184));
        c.reset_clip();
        kit::themed_card(c, pal, ox, oy, ow, oh, 16, 242, 2, true);
        let mode = match self.osk.layout { OskLayout::Qwerty => "QWERTY", OskLayout::Numeric => "123", OskLayout::Symbols => "#+=" };
        tx::draw(c, ox + 16, oy + 10, &format!("HKOS On-Screen Keyboard ({})", mode), Face::Semibold, 13, pal.text);
        tx::draw_fit(c, ox + ow - 180, oy + 10, "Press K to hide", Face::Regular, 12, pal.text2, 164);
        let rows: [&[&str]; 3] = [
            &["Q","W","E","R","T","Y","U","I","O","P"],
            &["A","S","D","F","G","H","J","K","L","BKSP"],
            &["SHIFT","Z","X","C","V","B","N","M","SPACE","HIDE"],
        ];
        let pad = 6;
        for (ri, rkeys) in rows.iter().enumerate() {
            let n = rkeys.len() as i32;
            let kw = (ow - 32 - (n - 1) * pad) / n;
            let ky = oy + 36 + ri as i32 * 46;
            for (ci, k) in rkeys.iter().enumerate() {
                let kx = ox + 16 + ci as i32 * (kw + pad);
                kit::themed_button(c, pal, kx, ky, kw, 38, k, State::Normal);
            }
        }
    }

    pub fn click_osk(&mut self, mx: i32, my: i32, sw: i32, sh: i32) -> bool {
        if !self.osk.visible { return false; }
        let b = self.osk.bounds(sw, sh - 72);
        let (ox, oy, ow, oh) = (b.x + 80.min(sw / 10), b.y, (b.width - 160.min(sw / 5)).max(320), b.height.min(184));
        if mx < ox || mx >= ox + ow || my < oy || my >= oy + oh { return false; }
        let rows: [&[&str]; 3] = [
            &["Q","W","E","R","T","Y","U","I","O","P"],
            &["A","S","D","F","G","H","J","K","L","BKSP"],
            &["SHIFT","Z","X","C","V","B","N","M","SPACE","HIDE"],
        ];
        let ri = ((my - oy - 36) / 46) as usize;
        if let Some(rkeys) = rows.get(ri) {
            let n = rkeys.len() as i32;
            let ci = ((mx - ox - 16) * n / (ow - 32).max(1)).clamp(0, n - 1) as usize;
            match rkeys[ci] {
                "HIDE" => self.osk.hide(),
                "SHIFT" => self.osk.shift = !self.osk.shift,
                "BKSP" => { self.osk_typed.pop(); }
                "SPACE" => if self.osk_typed.len() < 40 { self.osk_typed.push(' '); },
                s => if let Some(ch) = s.chars().next() {
                    let typed = self.osk.type_char(ch.to_ascii_lowercase());
                    if self.osk_typed.len() < 40 { self.osk_typed.push(typed); }
                }
            }
        }
        true
    }
}
