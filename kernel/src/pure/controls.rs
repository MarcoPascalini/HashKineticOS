// Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
//! Reusable stateful retained UI control models, accessibility metadata (`A11yMeta`),
//! and `ControlGalleryState` (`#![no_std]` + `alloc`, integer-only).

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

pub use crate::notifications::InteractionState;

/// Accessibility role exposed to assistive technologies (M06 hookup).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum A11yRole {
    Button,
    TextInput,
    ComboBox,
    List,
    ListItem,
    Slider,
    Menu,
    MenuItem,
    Tooltip,
    Switch,
    CheckBox,
    TabList,
    Tab,
    ProgressBar,
    Tree,
    TreeItem,
    Table,
    Dialog,
    Splitter,
    Status,
    Alert,
}

/// Bitflag set describing accessibility states.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct A11yStateFlags(pub u32);

impl A11yStateFlags {
    pub const NONE: Self = Self(0);
    pub const DISABLED: Self = Self(1 << 0);
    pub const FOCUSED: Self = Self(1 << 1);
    pub const SELECTED: Self = Self(1 << 2);
    pub const CHECKED: Self = Self(1 << 3);
    pub const EXPANDED: Self = Self(1 << 4);
    pub const PRESSED: Self = Self(1 << 5);
    pub const BUSY: Self = Self(1 << 6);
    pub const INVALID: Self = Self(1 << 7);
    pub const READONLY: Self = Self(1 << 8);
    pub const MODAL: Self = Self(1 << 9);
    pub const INDETERMINATE: Self = Self(1 << 10);

    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn contains(self, flag: Self) -> bool {
        (self.0 & flag.0) == flag.0
    }

    pub fn from_interaction(state: InteractionState) -> Self {
        match state {
            InteractionState::Focus => Self::FOCUSED,
            InteractionState::Active => Self::PRESSED,
            InteractionState::Selected => Self::SELECTED,
            InteractionState::Disabled => Self::DISABLED,
            InteractionState::Busy => Self::BUSY,
            InteractionState::Error => Self::INVALID,
            InteractionState::Normal | InteractionState::Hover | InteractionState::Success => Self::NONE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum A11yRelationKind {
    LabelledBy,
    DescribedBy,
    Controls,
    Owns,
    ActiveDescendant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct A11yRelation {
    pub kind: A11yRelationKind,
    pub target_id: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum A11yAction {
    Click,
    Focus,
    Increment,
    Decrement,
    Expand,
    Collapse,
    Select,
    SetValue,
    Dismiss,
    Sort,
}

/// Complete accessibility descriptor for any retained control.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct A11yMeta {
    pub id: u32,
    pub role: A11yRole,
    pub name: String,
    pub value: Option<String>,
    pub states: A11yStateFlags,
    pub relations: Vec<A11yRelation>,
    pub actions: Vec<A11yAction>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyCode {
    Tab,
    BackTab,
    Enter,
    Space,
    Escape,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Char(char),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: KeyCode,
    pub shift: bool,
    pub ctrl: bool,
}

impl KeyEvent {
    pub const fn simple(key: KeyCode) -> Self {
        Self { key, shift: false, ctrl: false }
    }
    pub const fn shifted(key: KeyCode) -> Self {
        Self { key, shift: true, ctrl: false }
    }
    pub const fn ctrl(key: KeyCode) -> Self {
        Self { key, shift: false, ctrl: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerEvent {
    Move { x: i32, y: i32 },
    Down { x: i32, y: i32 },
    Up { x: i32, y: i32 },
    Leave,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortDir {
    Asc,
    Desc,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogResult {
    Confirmed,
    Cancelled,
}

/// Semantic events emitted when retained controls mutate state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ControlEvent {
    Clicked(u32),
    TextChanged(u32),
    Submitted(u32),
    SelectionChanged(u32, usize),
    ValueChanged(u32, i32),
    Toggled(u32, bool),
    MenuActivated(u32, u32),
    TabChanged(u32, usize),
    TreeToggled(u32, u32, bool),
    TableSorted(u32, usize, SortDir),
    DialogClosed(u32, DialogResult),
    SplitMoved(u32, i32),
    RetryRequested(u32),
    CancelRequested(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ButtonState {
    pub id: u32,
    pub label: String,
    pub variant: ButtonVariant,
    pub state: InteractionState,
    pub pressed: bool,
    pub click_count: u32,
    pub tooltip_id: Option<u32>,
}

impl ButtonState {
    pub fn new(id: u32, label: &str, variant: ButtonVariant) -> Self {
        Self {
            id,
            label: label.to_string(),
            variant,
            state: InteractionState::Normal,
            pressed: false,
            click_count: 0,
            tooltip_id: None,
        }
    }

    pub fn on_pointer(&mut self, ev: PointerEvent) -> Option<ControlEvent> {
        if !self.state.is_interactive() {
            self.pressed = false;
            return None;
        }
        match ev {
            PointerEvent::Move { .. } => {
                if !self.pressed && self.state == InteractionState::Normal {
                    self.state = InteractionState::Hover;
                }
                None
            }
            PointerEvent::Down { .. } => {
                self.pressed = true;
                self.state = InteractionState::Active;
                None
            }
            PointerEvent::Up { .. } => {
                let was_pressed = self.pressed;
                self.pressed = false;
                self.state = InteractionState::Hover;
                if was_pressed {
                    self.click_count = self.click_count.saturating_add(1);
                    Some(ControlEvent::Clicked(self.id))
                } else {
                    None
                }
            }
            PointerEvent::Leave => {
                self.pressed = false;
                if matches!(self.state, InteractionState::Hover | InteractionState::Active) {
                    self.state = InteractionState::Normal;
                }
                None
            }
        }
    }

    pub fn on_key(&mut self, ev: KeyEvent) -> Option<ControlEvent> {
        if !self.state.is_interactive() {
            return None;
        }
        if matches!(ev.key, KeyCode::Enter | KeyCode::Space) {
            self.click_count = self.click_count.saturating_add(1);
            Some(ControlEvent::Clicked(self.id))
        } else {
            None
        }
    }

    pub fn a11y(&self) -> A11yMeta {
        let mut states = A11yStateFlags::from_interaction(self.state);
        if self.pressed {
            states = states.with(A11yStateFlags::PRESSED);
        }
        let mut relations = Vec::new();
        if let Some(tid) = self.tooltip_id {
            relations.push(A11yRelation { kind: A11yRelationKind::DescribedBy, target_id: tid });
        }
        let actions = if self.state.is_interactive() {
            vec![A11yAction::Focus, A11yAction::Click]
        } else {
            Vec::new()
        };
        A11yMeta { id: self.id, role: A11yRole::Button, name: self.label.clone(), value: None, states, relations, actions }
    }
}

/// Retained single-line text input with UTF-8 char-indexed cursor, selection, and editing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextInputState {
    pub id: u32,
    pub label: String,
    pub placeholder: String,
    pub text: String,
    pub cursor: usize,
    pub selection_anchor: Option<usize>,
    pub max_len: usize,
    pub read_only: bool,
    pub error_text: Option<String>,
    pub state: InteractionState,
}

impl TextInputState {
    pub fn new(id: u32, label: &str, placeholder: &str) -> Self {
        Self {
            id,
            label: label.to_string(),
            placeholder: placeholder.to_string(),
            text: String::new(),
            cursor: 0,
            selection_anchor: None,
            max_len: 256,
            read_only: false,
            error_text: None,
            state: InteractionState::Normal,
        }
    }

    pub fn char_len(&self) -> usize {
        self.text.chars().count()
    }

    fn byte_index(&self, char_idx: usize) -> usize {
        self.text
            .char_indices()
            .nth(char_idx)
            .map_or(self.text.len(), |(b, _)| b)
    }

    pub fn selection_range(&self) -> Option<(usize, usize)> {
        let a = self.selection_anchor?;
        if a == self.cursor {
            None
        } else if a < self.cursor {
            Some((a, self.cursor))
        } else {
            Some((self.cursor, a))
        }
    }

    pub fn selected_text(&self) -> &str {
        match self.selection_range() {
            Some((lo, hi)) => &self.text[self.byte_index(lo)..self.byte_index(hi)],
            None => "",
        }
    }

    pub fn delete_selection(&mut self) -> bool {
        let Some((lo, hi)) = self.selection_range() else { return false; };
        let b0 = self.byte_index(lo);
        let b1 = self.byte_index(hi);
        self.text.replace_range(b0..b1, "");
        self.cursor = lo;
        self.selection_anchor = None;
        true
    }

    pub fn set_error(&mut self, msg: Option<&str>) {
        self.error_text = msg.map(ToString::to_string);
        self.state = if self.error_text.is_some() { InteractionState::Error } else { InteractionState::Normal };
    }

    pub fn on_key(&mut self, ev: KeyEvent) -> Option<ControlEvent> {
        if !self.state.is_interactive() {
            return None;
        }
        let len = self.char_len();
        if ev.ctrl {
            if let KeyCode::Char('a' | 'A') = ev.key {
                self.selection_anchor = Some(0);
                self.cursor = len;
                return None;
            }
        }
        match ev.key {
            KeyCode::Left => {
                if ev.shift {
                    if self.selection_anchor.is_none() {
                        self.selection_anchor = Some(self.cursor);
                    }
                    self.cursor = self.cursor.saturating_sub(1);
                } else if let Some((lo, _)) = self.selection_range() {
                    self.cursor = lo;
                    self.selection_anchor = None;
                } else {
                    self.cursor = self.cursor.saturating_sub(1);
                }
                None
            }
            KeyCode::Right => {
                if ev.shift {
                    if self.selection_anchor.is_none() {
                        self.selection_anchor = Some(self.cursor);
                    }
                    self.cursor = (self.cursor + 1).min(len);
                } else if let Some((_, hi)) = self.selection_range() {
                    self.cursor = hi;
                    self.selection_anchor = None;
                } else {
                    self.cursor = (self.cursor + 1).min(len);
                }
                None
            }
            KeyCode::Home => {
                if ev.shift && self.selection_anchor.is_none() {
                    self.selection_anchor = Some(self.cursor);
                } else if !ev.shift {
                    self.selection_anchor = None;
                }
                self.cursor = 0;
                None
            }
            KeyCode::End => {
                if ev.shift && self.selection_anchor.is_none() {
                    self.selection_anchor = Some(self.cursor);
                } else if !ev.shift {
                    self.selection_anchor = None;
                }
                self.cursor = len;
                None
            }
            KeyCode::Backspace if !self.read_only => {
                if self.delete_selection() {
                    return Some(ControlEvent::TextChanged(self.id));
                }
                if self.cursor > 0 {
                    let b0 = self.byte_index(self.cursor - 1);
                    let b1 = self.byte_index(self.cursor);
                    self.text.replace_range(b0..b1, "");
                    self.cursor -= 1;
                    return Some(ControlEvent::TextChanged(self.id));
                }
                None
            }
            KeyCode::Delete if !self.read_only => {
                if self.delete_selection() {
                    return Some(ControlEvent::TextChanged(self.id));
                }
                if self.cursor < len {
                    let b0 = self.byte_index(self.cursor);
                    let b1 = self.byte_index(self.cursor + 1);
                    self.text.replace_range(b0..b1, "");
                    return Some(ControlEvent::TextChanged(self.id));
                }
                None
            }
            KeyCode::Char(ch) if !self.read_only && !ev.ctrl && !ch.is_control() => {
                self.delete_selection();
                if self.char_len() < self.max_len {
                    let b = self.byte_index(self.cursor);
                    self.text.insert(b, ch);
                    self.cursor += 1;
                    return Some(ControlEvent::TextChanged(self.id));
                }
                None
            }
            KeyCode::Enter => Some(ControlEvent::Submitted(self.id)),
            _ => None,
        }
    }

    pub fn a11y(&self) -> A11yMeta {
        let mut states = A11yStateFlags::from_interaction(self.state);
        if self.read_only {
            states = states.with(A11yStateFlags::READONLY);
        }
        if self.error_text.is_some() {
            states = states.with(A11yStateFlags::INVALID);
        }
        let actions = if self.state.is_interactive() && !self.read_only {
            vec![A11yAction::Focus, A11yAction::SetValue]
        } else if self.state.is_interactive() {
            vec![A11yAction::Focus]
        } else {
            Vec::new()
        };
        A11yMeta {
            id: self.id,
            role: A11yRole::TextInput,
            name: self.label.clone(),
            value: Some(self.text.clone()),
            states,
            relations: Vec::new(),
            actions,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListItem {
    pub id: u32,
    pub label: String,
    pub detail: Option<String>,
    pub disabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListViewState {
    pub id: u32,
    pub label: String,
    pub items: Vec<ListItem>,
    pub selected: Option<usize>,
    pub state: InteractionState,
}

impl ListViewState {
    pub fn new(id: u32, label: &str, items: Vec<ListItem>) -> Self {
        let selected = items.iter().position(|it| !it.disabled);
        Self { id, label: label.to_string(), items, selected, state: InteractionState::Normal }
    }

    pub fn select(&mut self, index: usize) -> Option<ControlEvent> {
        if !self.state.is_interactive() {
            return None;
        }
        if let Some(it) = self.items.get(index) {
            if !it.disabled {
                self.selected = Some(index);
                return Some(ControlEvent::SelectionChanged(self.id, index));
            }
        }
        None
    }

    fn move_step(&mut self, dir: i32) -> Option<ControlEvent> {
        if self.items.is_empty() {
            return None;
        }
        let n = self.items.len();
        let start = self.selected.unwrap_or(if dir > 0 { n - 1 } else { 0 });
        for step in 1..=n {
            let idx = if dir > 0 { (start + step) % n } else { (start + n - (step % n)) % n };
            if !self.items[idx].disabled {
                self.selected = Some(idx);
                return Some(ControlEvent::SelectionChanged(self.id, idx));
            }
        }
        None
    }

    pub fn on_key(&mut self, ev: KeyEvent) -> Option<ControlEvent> {
        if !self.state.is_interactive() {
            return None;
        }
        match ev.key {
            KeyCode::Down => self.move_step(1),
            KeyCode::Up => self.move_step(-1),
            KeyCode::Home => self.items.iter().position(|i| !i.disabled).and_then(|i| self.select(i)),
            KeyCode::End => self.items.iter().rposition(|i| !i.disabled).and_then(|i| self.select(i)),
            _ => None,
        }
    }

    pub fn selected_label(&self) -> Option<&str> {
        self.selected.and_then(|i| self.items.get(i)).map(|it| it.label.as_str())
    }

    pub fn a11y(&self) -> A11yMeta {
        let mut relations = Vec::new();
        if let Some(idx) = self.selected {
            if let Some(it) = self.items.get(idx) {
                relations.push(A11yRelation { kind: A11yRelationKind::ActiveDescendant, target_id: it.id });
            }
        }
        A11yMeta {
            id: self.id,
            role: A11yRole::List,
            name: self.label.clone(),
            value: self.selected_label().map(ToString::to_string),
            states: A11yStateFlags::from_interaction(self.state),
            relations,
            actions: if self.state.is_interactive() { vec![A11yAction::Focus, A11yAction::Select] } else { Vec::new() },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComboBoxState {
    pub id: u32,
    pub label: String,
    pub open: bool,
    pub list: ListViewState,
    pub state: InteractionState,
}

impl ComboBoxState {
    pub fn new(id: u32, label: &str, items: Vec<ListItem>) -> Self {
        Self {
            id,
            label: label.to_string(),
            open: false,
            list: ListViewState::new(id.saturating_add(1000), label, items),
            state: InteractionState::Normal,
        }
    }

    pub fn toggle_open(&mut self) -> bool {
        if !self.state.is_interactive() {
            return false;
        }
        self.open = !self.open;
        self.open
    }

    pub fn on_key(&mut self, ev: KeyEvent) -> Option<ControlEvent> {
        if !self.state.is_interactive() {
            return None;
        }
        match ev.key {
            KeyCode::Space | KeyCode::Enter => {
                self.open = !self.open;
                if !self.open {
                    self.list.selected.map(|idx| ControlEvent::SelectionChanged(self.id, idx))
                } else {
                    None
                }
            }
            KeyCode::Escape if self.open => {
                self.open = false;
                None
            }
            KeyCode::Up | KeyCode::Down | KeyCode::Home | KeyCode::End => {
                self.list.state = self.state;
                self.list.on_key(ev).map(|_| ControlEvent::SelectionChanged(self.id, self.list.selected.unwrap_or(0)))
            }
            _ => None,
        }
    }

    pub fn a11y(&self) -> A11yMeta {
        let mut states = A11yStateFlags::from_interaction(self.state);
        if self.open {
            states = states.with(A11yStateFlags::EXPANDED);
        }
        let actions = if self.state.is_interactive() {
            vec![A11yAction::Focus, if self.open { A11yAction::Collapse } else { A11yAction::Expand }, A11yAction::Select]
        } else {
            Vec::new()
        };
        A11yMeta {
            id: self.id,
            role: A11yRole::ComboBox,
            name: self.label.clone(),
            value: self.list.selected_label().map(ToString::to_string),
            states,
            relations: vec![A11yRelation { kind: A11yRelationKind::Controls, target_id: self.list.id }],
            actions,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SliderState {
    pub id: u32,
    pub label: String,
    pub min: i32,
    pub max: i32,
    pub step: i32,
    pub value: i32,
    pub dragging: bool,
    pub state: InteractionState,
}

impl SliderState {
    pub fn new(id: u32, label: &str, min: i32, max: i32, step: i32, value: i32) -> Self {
        let hi = max.max(min);
        Self {
            id,
            label: label.to_string(),
            min,
            max: hi,
            step: step.max(1),
            value: value.clamp(min, hi),
            dragging: false,
            state: InteractionState::Normal,
        }
    }

    pub fn set_value(&mut self, v: i32) -> Option<ControlEvent> {
        let clamped = v.clamp(self.min, self.max);
        if clamped != self.value {
            self.value = clamped;
            Some(ControlEvent::ValueChanged(self.id, clamped))
        } else {
            None
        }
    }

    pub fn fraction_permille(&self) -> i32 {
        let span = (self.max - self.min) as i64;
        if span <= 0 {
            return 0;
        }
        (((self.value - self.min) as i64 * 1000) / span).clamp(0, 1000) as i32
    }

    pub fn on_pointer_on_track(&mut self, ev: PointerEvent, track_x: i32, track_w: i32) -> Option<ControlEvent> {
        if !self.state.is_interactive() || track_w <= 0 {
            self.dragging = false;
            return None;
        }
        let map_x = |x: i32| -> i32 {
            let rel = (x - track_x).clamp(0, track_w) as i64;
            let span = (self.max - self.min) as i64;
            self.min + ((rel * span + (track_w as i64 / 2)) / track_w as i64) as i32
        };
        match ev {
            PointerEvent::Down { x, .. } => {
                self.dragging = true;
                self.state = InteractionState::Active;
                self.set_value(map_x(x))
            }
            PointerEvent::Move { x, .. } if self.dragging => self.set_value(map_x(x)),
            PointerEvent::Up { x, .. } if self.dragging => {
                self.dragging = false;
                self.state = InteractionState::Hover;
                self.set_value(map_x(x))
            }
            PointerEvent::Leave if !self.dragging => {
                if self.state == InteractionState::Hover {
                    self.state = InteractionState::Normal;
                }
                None
            }
            _ => None,
        }
    }

    pub fn on_key(&mut self, ev: KeyEvent) -> Option<ControlEvent> {
        if !self.state.is_interactive() {
            return None;
        }
        match ev.key {
            KeyCode::Right | KeyCode::Up => self.set_value(self.value.saturating_add(self.step)),
            KeyCode::Left | KeyCode::Down => self.set_value(self.value.saturating_sub(self.step)),
            KeyCode::PageUp => self.set_value(self.value.saturating_add(self.step.saturating_mul(5))),
            KeyCode::PageDown => self.set_value(self.value.saturating_sub(self.step.saturating_mul(5))),
            KeyCode::Home => self.set_value(self.min),
            KeyCode::End => self.set_value(self.max),
            _ => None,
        }
    }

    pub fn a11y(&self) -> A11yMeta {
        let actions = if self.state.is_interactive() {
            vec![A11yAction::Focus, A11yAction::Increment, A11yAction::Decrement, A11yAction::SetValue]
        } else {
            Vec::new()
        };
        A11yMeta {
            id: self.id,
            role: A11yRole::Slider,
            name: self.label.clone(),
            value: Some(format!("{}", self.value)),
            states: A11yStateFlags::from_interaction(self.state),
            relations: Vec::new(),
            actions,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuItem {
    pub id: u32,
    pub label: String,
    pub shortcut: Option<String>,
    pub disabled: bool,
    pub separator: bool,
    pub checked: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuState {
    pub id: u32,
    pub label: String,
    pub open: bool,
    pub items: Vec<MenuItem>,
    pub highlighted: Option<usize>,
    pub state: InteractionState,
}

impl MenuState {
    pub fn new(id: u32, label: &str, items: Vec<MenuItem>) -> Self {
        Self { id, label: label.to_string(), open: false, items, highlighted: None, state: InteractionState::Normal }
    }

    pub fn open_menu(&mut self) {
        if !self.state.is_interactive() {
            return;
        }
        self.open = true;
        self.highlighted = self.items.iter().position(|it| !it.disabled && !it.separator);
    }

    pub fn close_menu(&mut self) {
        self.open = false;
        self.highlighted = None;
    }

    fn move_highlight(&mut self, dir: i32) {
        let n = self.items.len();
        if n == 0 {
            return;
        }
        let start = self.highlighted.unwrap_or(if dir > 0 { n - 1 } else { 0 });
        for step in 1..=n {
            let idx = if dir > 0 { (start + step) % n } else { (start + n - (step % n)) % n };
            let it = &self.items[idx];
            if !it.disabled && !it.separator {
                self.highlighted = Some(idx);
                return;
            }
        }
    }

    pub fn on_key(&mut self, ev: KeyEvent) -> Option<ControlEvent> {
        if !self.state.is_interactive() {
            return None;
        }
        if !self.open {
            if matches!(ev.key, KeyCode::Enter | KeyCode::Space | KeyCode::Down) {
                self.open_menu();
            }
            return None;
        }
        match ev.key {
            KeyCode::Down => { self.move_highlight(1); None }
            KeyCode::Up => { self.move_highlight(-1); None }
            KeyCode::Escape => { self.close_menu(); None }
            KeyCode::Enter | KeyCode::Space => {
                let idx = self.highlighted?;
                let it = self.items.get_mut(idx)?;
                if it.disabled || it.separator {
                    return None;
                }
                if let Some(ref mut chk) = it.checked {
                    *chk = !*chk;
                }
                let item_id = it.id;
                self.close_menu();
                Some(ControlEvent::MenuActivated(self.id, item_id))
            }
            _ => None,
        }
    }

    pub fn a11y(&self) -> A11yMeta {
        let mut states = A11yStateFlags::from_interaction(self.state);
        if self.open {
            states = states.with(A11yStateFlags::EXPANDED);
        }
        let mut relations = Vec::new();
        if let Some(idx) = self.highlighted {
            if let Some(it) = self.items.get(idx) {
                relations.push(A11yRelation { kind: A11yRelationKind::ActiveDescendant, target_id: it.id });
            }
        }
        A11yMeta {
            id: self.id,
            role: A11yRole::Menu,
            name: self.label.clone(),
            value: None,
            states,
            relations,
            actions: if self.state.is_interactive() { vec![A11yAction::Focus, A11yAction::Expand, A11yAction::Dismiss] } else { Vec::new() },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TooltipState {
    pub id: u32,
    pub anchor_id: u32,
    pub text: String,
    pub delay_ms: u64,
    pub hovered_since_ms: Option<u64>,
    pub visible: bool,
}

impl TooltipState {
    pub fn new(id: u32, anchor_id: u32, text: &str, delay_ms: u64) -> Self {
        Self { id, anchor_id, text: text.to_string(), delay_ms, hovered_since_ms: None, visible: false }
    }

    pub fn on_hover_start(&mut self, now_ms: u64) {
        if self.hovered_since_ms.is_none() {
            self.hovered_since_ms = Some(now_ms);
        }
        if self.delay_ms == 0 {
            self.visible = true;
        }
    }

    pub fn tick(&mut self, now_ms: u64) -> bool {
        if let Some(t0) = self.hovered_since_ms {
            if now_ms.saturating_sub(t0) >= self.delay_ms {
                self.visible = true;
            }
        }
        self.visible
    }

    pub fn dismiss(&mut self) {
        self.hovered_since_ms = None;
        self.visible = false;
    }

    pub fn a11y(&self) -> A11yMeta {
        A11yMeta {
            id: self.id,
            role: A11yRole::Tooltip,
            name: self.text.clone(),
            value: None,
            states: if self.visible { A11yStateFlags::EXPANDED } else { A11yStateFlags::NONE },
            relations: vec![A11yRelation { kind: A11yRelationKind::DescribedBy, target_id: self.anchor_id }],
            actions: vec![A11yAction::Dismiss],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToggleKind {
    Switch,
    Checkbox,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToggleState {
    pub id: u32,
    pub label: String,
    pub kind: ToggleKind,
    pub checked: bool,
    pub indeterminate: bool,
    pub state: InteractionState,
}

impl ToggleState {
    pub fn new(id: u32, label: &str, kind: ToggleKind, checked: bool) -> Self {
        Self { id, label: label.to_string(), kind, checked, indeterminate: false, state: InteractionState::Normal }
    }

    pub fn toggle(&mut self) -> Option<ControlEvent> {
        if !self.state.is_interactive() {
            return None;
        }
        self.indeterminate = false;
        self.checked = !self.checked;
        Some(ControlEvent::Toggled(self.id, self.checked))
    }

    pub fn on_key(&mut self, ev: KeyEvent) -> Option<ControlEvent> {
        if matches!(ev.key, KeyCode::Space | KeyCode::Enter) {
            self.toggle()
        } else {
            None
        }
    }

    pub fn on_pointer(&mut self, ev: PointerEvent) -> Option<ControlEvent> {
        if !self.state.is_interactive() {
            return None;
        }
        match ev {
            PointerEvent::Up { .. } => self.toggle(),
            PointerEvent::Down { .. } => { self.state = InteractionState::Active; None }
            PointerEvent::Move { .. } => {
                if self.state == InteractionState::Normal {
                    self.state = InteractionState::Hover;
                }
                None
            }
            PointerEvent::Leave => {
                if matches!(self.state, InteractionState::Hover | InteractionState::Active) {
                    self.state = InteractionState::Normal;
                }
                None
            }
        }
    }

    pub fn a11y(&self) -> A11yMeta {
        let mut states = A11yStateFlags::from_interaction(self.state);
        if self.checked {
            states = states.with(A11yStateFlags::CHECKED);
        }
        if self.indeterminate {
            states = states.with(A11yStateFlags::INDETERMINATE);
        }
        A11yMeta {
            id: self.id,
            role: match self.kind { ToggleKind::Switch => A11yRole::Switch, ToggleKind::Checkbox => A11yRole::CheckBox },
            name: self.label.clone(),
            value: Some(if self.indeterminate { "mixed" } else if self.checked { "true" } else { "false" }.to_string()),
            states,
            relations: Vec::new(),
            actions: if self.state.is_interactive() { vec![A11yAction::Focus, A11yAction::Click] } else { Vec::new() },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabItem {
    pub id: u32,
    pub title: String,
    pub disabled: bool,
    pub badge: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabsState {
    pub id: u32,
    pub label: String,
    pub tabs: Vec<TabItem>,
    pub active: usize,
    pub state: InteractionState,
}

impl TabsState {
    pub fn new(id: u32, label: &str, tabs: Vec<TabItem>) -> Self {
        let active = tabs.iter().position(|t| !t.disabled).unwrap_or(0);
        Self { id, label: label.to_string(), tabs, active, state: InteractionState::Normal }
    }

    pub fn select(&mut self, idx: usize) -> Option<ControlEvent> {
        if !self.state.is_interactive() {
            return None;
        }
        if let Some(t) = self.tabs.get(idx) {
            if !t.disabled && idx != self.active {
                self.active = idx;
                return Some(ControlEvent::TabChanged(self.id, idx));
            }
        }
        None
    }

    pub fn on_key(&mut self, ev: KeyEvent) -> Option<ControlEvent> {
        if !self.state.is_interactive() || self.tabs.is_empty() {
            return None;
        }
        let n = self.tabs.len();
        match ev.key {
            KeyCode::Right => {
                for step in 1..=n {
                    let i = (self.active + step) % n;
                    if !self.tabs[i].disabled {
                        return self.select(i);
                    }
                }
                None
            }
            KeyCode::Left => {
                for step in 1..=n {
                    let i = (self.active + n - (step % n)) % n;
                    if !self.tabs[i].disabled {
                        return self.select(i);
                    }
                }
                None
            }
            KeyCode::Home => self.tabs.iter().position(|t| !t.disabled).and_then(|i| self.select(i)),
            KeyCode::End => self.tabs.iter().rposition(|t| !t.disabled).and_then(|i| self.select(i)),
            _ => None,
        }
    }

    pub fn a11y(&self) -> A11yMeta {
        let mut relations = Vec::new();
        if let Some(t) = self.tabs.get(self.active) {
            relations.push(A11yRelation { kind: A11yRelationKind::ActiveDescendant, target_id: t.id });
        }
        A11yMeta {
            id: self.id,
            role: A11yRole::TabList,
            name: self.label.clone(),
            value: self.tabs.get(self.active).map(|t| t.title.clone()),
            states: A11yStateFlags::from_interaction(self.state),
            relations,
            actions: if self.state.is_interactive() { vec![A11yAction::Focus, A11yAction::Select] } else { Vec::new() },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgressBarState {
    pub id: u32,
    pub label: String,
    pub value_permille: u16,
    pub indeterminate: bool,
    pub state: InteractionState,
}

impl ProgressBarState {
    pub fn new(id: u32, label: &str) -> Self {
        Self { id, label: label.to_string(), value_permille: 0, indeterminate: false, state: InteractionState::Normal }
    }

    pub fn set_fraction(&mut self, done: u64, total: u64) {
        if total == 0 {
            self.value_permille = 0;
        } else {
            let clamped = done.min(total) as u128;
            self.value_permille = ((clamped * 1000) / (total as u128)).min(1000) as u16;
        }
    }

    pub fn a11y(&self) -> A11yMeta {
        let mut states = A11yStateFlags::from_interaction(self.state);
        if self.indeterminate {
            states = states.with(A11yStateFlags::BUSY).with(A11yStateFlags::INDETERMINATE);
        }
        A11yMeta {
            id: self.id,
            role: A11yRole::ProgressBar,
            name: self.label.clone(),
            value: if self.indeterminate { None } else { Some(format!("{}%", self.value_permille / 10)) },
            states,
            relations: Vec::new(),
            actions: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeNode {
    pub id: u32,
    pub parent: Option<u32>,
    pub label: String,
    pub expanded: bool,
    pub has_children: bool,
    pub disabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeViewState {
    pub id: u32,
    pub label: String,
    pub nodes: Vec<TreeNode>,
    pub selected: Option<u32>,
    pub state: InteractionState,
}

impl TreeViewState {
    pub fn new(id: u32, label: &str, nodes: Vec<TreeNode>) -> Self {
        let selected = nodes.iter().find(|n| n.parent.is_none() && !n.disabled).map(|n| n.id);
        Self { id, label: label.to_string(), nodes, selected, state: InteractionState::Normal }
    }

    /// Flattened `(node_id, depth)` list of currently visible nodes respecting expand/collapse.
    pub fn visible_nodes(&self) -> Vec<(u32, usize)> {
        // A guest can construct a deep hierarchy. Avoid recursion on the kernel stack.
        let mut children = alloc::collections::BTreeMap::new();
        for n in self.nodes.iter().rev() {
            children.entry(n.parent).or_insert_with(Vec::new).push(n);
        }
        let mut pending = Vec::new();
        let mut out = Vec::new();
        if let Some(roots) = children.remove(&None) {
            pending.extend(roots.into_iter().map(|n| (n, 0usize)));
        }
        while let Some((n, depth)) = pending.pop() {
            out.push((n.id, depth));
            if n.expanded && n.has_children {
                if let Some(group) = children.remove(&Some(n.id)) {
                    pending.extend(group.into_iter().map(|child| (child, depth + 1)));
                }
            }
        }
        out
    }

    pub fn toggle_expand(&mut self, node_id: u32) -> Option<ControlEvent> {
        if !self.state.is_interactive() {
            return None;
        }
        let n = self.nodes.iter_mut().find(|n| n.id == node_id)?;
        if n.disabled || !n.has_children {
            return None;
        }
        n.expanded = !n.expanded;
        Some(ControlEvent::TreeToggled(self.id, node_id, n.expanded))
    }

    pub fn on_key(&mut self, ev: KeyEvent) -> Option<ControlEvent> {
        if !self.state.is_interactive() {
            return None;
        }
        let vis = self.visible_nodes();
        if vis.is_empty() {
            return None;
        }
        let cur_pos = self.selected.and_then(|s| vis.iter().position(|&(id, _)| id == s)).unwrap_or(0);
        let cur_id = vis[cur_pos].0;
        match ev.key {
            KeyCode::Down => {
                for i in (cur_pos + 1)..vis.len() {
                    let nid = vis[i].0;
                    if self.nodes.iter().any(|n| n.id == nid && !n.disabled) {
                        self.selected = Some(nid);
                        return Some(ControlEvent::SelectionChanged(self.id, i));
                    }
                }
                None
            }
            KeyCode::Up => {
                for i in (0..cur_pos).rev() {
                    let nid = vis[i].0;
                    if self.nodes.iter().any(|n| n.id == nid && !n.disabled) {
                        self.selected = Some(nid);
                        return Some(ControlEvent::SelectionChanged(self.id, i));
                    }
                }
                None
            }
            KeyCode::Right => {
                let expanded = self.nodes.iter().find(|n| n.id == cur_id).map(|n| (n.has_children, n.expanded));
                match expanded {
                    Some((true, false)) => self.toggle_expand(cur_id),
                    Some((true, true)) => {
                        if let Some(child) = self.nodes.iter().find(|n| n.parent == Some(cur_id) && !n.disabled) {
                            let cid = child.id;
                            self.selected = Some(cid);
                            let idx = self.visible_nodes().iter().position(|&(id, _)| id == cid).unwrap_or(0);
                            return Some(ControlEvent::SelectionChanged(self.id, idx));
                        }
                        None
                    }
                    _ => None,
                }
            }
            KeyCode::Left => {
                let info = self.nodes.iter().find(|n| n.id == cur_id).map(|n| (n.has_children, n.expanded, n.parent));
                match info {
                    Some((true, true, _)) => self.toggle_expand(cur_id),
                    Some((_, _, Some(pid))) => {
                        self.selected = Some(pid);
                        let idx = vis.iter().position(|&(id, _)| id == pid).unwrap_or(0);
                        Some(ControlEvent::SelectionChanged(self.id, idx))
                    }
                    _ => None,
                }
            }
            KeyCode::Enter | KeyCode::Space => self.toggle_expand(cur_id),
            _ => None,
        }
    }

    pub fn a11y(&self) -> A11yMeta {
        let mut relations = Vec::new();
        let mut states = A11yStateFlags::from_interaction(self.state);
        if let Some(sid) = self.selected {
            relations.push(A11yRelation { kind: A11yRelationKind::ActiveDescendant, target_id: sid });
            if let Some(n) = self.nodes.iter().find(|n| n.id == sid) {
                if n.expanded {
                    states = states.with(A11yStateFlags::EXPANDED);
                }
            }
        }
        A11yMeta {
            id: self.id,
            role: A11yRole::Tree,
            name: self.label.clone(),
            value: self.selected.and_then(|s| self.nodes.iter().find(|n| n.id == s)).map(|n| n.label.clone()),
            states,
            relations,
            actions: if self.state.is_interactive() {
                vec![A11yAction::Focus, A11yAction::Select, A11yAction::Expand, A11yAction::Collapse]
            } else {
                Vec::new()
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableColumn {
    pub title: String,
    pub sortable: bool,
    pub width_dp: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableRow {
    pub id: u32,
    pub cells: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableState {
    pub id: u32,
    pub label: String,
    pub columns: Vec<TableColumn>,
    pub rows: Vec<TableRow>,
    pub sort_col: Option<usize>,
    pub sort_dir: SortDir,
    pub selected_row: Option<usize>,
    pub state: InteractionState,
}

impl TableState {
    pub fn new(id: u32, label: &str, columns: Vec<TableColumn>, rows: Vec<TableRow>) -> Self {
        let selected_row = if rows.is_empty() { None } else { Some(0) };
        Self { id, label: label.to_string(), columns, rows, sort_col: None, sort_dir: SortDir::Asc, selected_row, state: InteractionState::Normal }
    }

    pub fn sort_by(&mut self, col: usize) -> Option<ControlEvent> {
        if !self.state.is_interactive() || !self.columns.get(col).map_or(false, |c| c.sortable) {
            return None;
        }
        let dir = if self.sort_col == Some(col) {
            match self.sort_dir { SortDir::Asc => SortDir::Desc, SortDir::Desc => SortDir::Asc }
        } else {
            SortDir::Asc
        };
        let sel_id = self.selected_row.and_then(|i| self.rows.get(i)).map(|r| r.id);
        self.sort_col = Some(col);
        self.sort_dir = dir;
        self.rows.sort_by(|a, b| {
            let ka = a.cells.get(col).map(String::as_str).unwrap_or("");
            let kb = b.cells.get(col).map(String::as_str).unwrap_or("");
            let ord = ka.cmp(kb).then_with(|| a.id.cmp(&b.id));
            if dir == SortDir::Asc { ord } else { ord.reverse() }
        });
        if let Some(id) = sel_id {
            self.selected_row = self.rows.iter().position(|r| r.id == id);
        }
        Some(ControlEvent::TableSorted(self.id, col, dir))
    }

    pub fn on_key(&mut self, ev: KeyEvent) -> Option<ControlEvent> {
        if !self.state.is_interactive() || self.rows.is_empty() {
            return None;
        }
        let n = self.rows.len();
        let next = match ev.key {
            KeyCode::Down => Some((self.selected_row.map_or(0, |i| i + 1)).min(n - 1)),
            KeyCode::Up => Some(self.selected_row.map_or(0, |i| i.saturating_sub(1))),
            KeyCode::Home => Some(0),
            KeyCode::End => Some(n - 1),
            _ => None,
        }?;
        if self.selected_row != Some(next) {
            self.selected_row = Some(next);
            Some(ControlEvent::SelectionChanged(self.id, next))
        } else {
            None
        }
    }

    pub fn a11y(&self) -> A11yMeta {
        A11yMeta {
            id: self.id,
            role: A11yRole::Table,
            name: self.label.clone(),
            value: Some(format!("{} rows", self.rows.len())),
            states: A11yStateFlags::from_interaction(self.state),
            relations: Vec::new(),
            actions: if self.state.is_interactive() { vec![A11yAction::Focus, A11yAction::Select, A11yAction::Sort] } else { Vec::new() },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogButton {
    Confirm,
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogState {
    pub id: u32,
    pub title: String,
    pub body: String,
    pub modal: bool,
    pub open: bool,
    pub destructive: bool,
    pub confirm_label: String,
    pub cancel_label: String,
    pub focused_button: DialogButton,
    pub result: Option<DialogResult>,
}

impl DialogState {
    pub fn new(id: u32, title: &str, body: &str, destructive: bool) -> Self {
        Self {
            id,
            title: title.to_string(),
            body: body.to_string(),
            modal: true,
            open: false,
            destructive,
            confirm_label: "Confirm".to_string(),
            cancel_label: "Cancel".to_string(),
            focused_button: if destructive { DialogButton::Cancel } else { DialogButton::Confirm },
            result: None,
        }
    }

    pub fn show(&mut self) {
        self.open = true;
        self.result = None;
        self.focused_button = if self.destructive { DialogButton::Cancel } else { DialogButton::Confirm };
    }

    pub fn on_key(&mut self, ev: KeyEvent) -> Option<ControlEvent> {
        if !self.open {
            return None;
        }
        match ev.key {
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Left | KeyCode::Right => {
                self.focused_button = match self.focused_button {
                    DialogButton::Confirm => DialogButton::Cancel,
                    DialogButton::Cancel => DialogButton::Confirm,
                };
                None
            }
            KeyCode::Escape => {
                self.open = false;
                self.result = Some(DialogResult::Cancelled);
                Some(ControlEvent::DialogClosed(self.id, DialogResult::Cancelled))
            }
            KeyCode::Enter | KeyCode::Space => {
                let res = match self.focused_button {
                    DialogButton::Confirm => DialogResult::Confirmed,
                    DialogButton::Cancel => DialogResult::Cancelled,
                };
                self.open = false;
                self.result = Some(res);
                Some(ControlEvent::DialogClosed(self.id, res))
            }
            _ => None,
        }
    }

    pub fn a11y(&self) -> A11yMeta {
        let mut states = if self.open { A11yStateFlags::EXPANDED } else { A11yStateFlags::NONE };
        if self.modal {
            states = states.with(A11yStateFlags::MODAL);
        }
        A11yMeta {
            id: self.id,
            role: A11yRole::Dialog,
            name: self.title.clone(),
            value: Some(self.body.clone()),
            states,
            relations: Vec::new(),
            actions: vec![A11yAction::Focus, A11yAction::Dismiss],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitOrientation {
    Horizontal,
    Vertical,
}

/// Draggable split-pane divider enforcing minimum size constraints on both panes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitPaneState {
    pub id: u32,
    pub label: String,
    pub orientation: SplitOrientation,
    pub divider_pos: i32,
    pub min_first: i32,
    pub min_second: i32,
    pub total_size: i32,
    pub dragging: bool,
    pub state: InteractionState,
}

impl SplitPaneState {
    pub fn new(id: u32, label: &str, orientation: SplitOrientation, total_size: i32, min_first: i32, min_second: i32) -> Self {
        let mut s = Self {
            id,
            label: label.to_string(),
            orientation,
            divider_pos: total_size / 2,
            min_first: min_first.max(0),
            min_second: min_second.max(0),
            total_size: total_size.max(0),
            dragging: false,
            state: InteractionState::Normal,
        };
        s.divider_pos = s.clamp_pos(s.divider_pos);
        s
    }

    pub fn clamp_pos(&self, pos: i32) -> i32 {
        let max_first = (self.total_size - self.min_second).max(0);
        let lo = self.min_first.min(max_first);
        pos.clamp(lo, max_first)
    }

    pub fn set_total_size(&mut self, total: i32) {
        self.total_size = total.max(0);
        self.divider_pos = self.clamp_pos(self.divider_pos);
    }

    pub fn pane_sizes(&self) -> (i32, i32) {
        let first = self.clamp_pos(self.divider_pos);
        let second = (self.total_size - first).max(0);
        (first, second)
    }

    pub fn set_divider(&mut self, pos: i32) -> Option<ControlEvent> {
        if !self.state.is_interactive() {
            return None;
        }
        let clamped = self.clamp_pos(pos);
        if clamped != self.divider_pos {
            self.divider_pos = clamped;
            Some(ControlEvent::SplitMoved(self.id, clamped))
        } else {
            None
        }
    }

    pub fn on_pointer(&mut self, ev: PointerEvent, origin: i32) -> Option<ControlEvent> {
        if !self.state.is_interactive() {
            self.dragging = false;
            return None;
        }
        let coord = |x: i32, y: i32| match self.orientation {
            SplitOrientation::Horizontal => x - origin,
            SplitOrientation::Vertical => y - origin,
        };
        match ev {
            PointerEvent::Down { x, y } => {
                self.dragging = true;
                self.state = InteractionState::Active;
                self.set_divider(coord(x, y))
            }
            PointerEvent::Move { x, y } if self.dragging => self.set_divider(coord(x, y)),
            PointerEvent::Up { x, y } if self.dragging => {
                self.dragging = false;
                self.state = InteractionState::Hover;
                self.set_divider(coord(x, y))
            }
            PointerEvent::Leave if !self.dragging => {
                if self.state == InteractionState::Hover {
                    self.state = InteractionState::Normal;
                }
                None
            }
            _ => None,
        }
    }

    pub fn on_key(&mut self, ev: KeyEvent) -> Option<ControlEvent> {
        if !self.state.is_interactive() {
            return None;
        }
        match (self.orientation, ev.key) {
            (SplitOrientation::Horizontal, KeyCode::Left) | (SplitOrientation::Vertical, KeyCode::Up) => {
                self.set_divider(self.divider_pos.saturating_sub(16))
            }
            (SplitOrientation::Horizontal, KeyCode::Right) | (SplitOrientation::Vertical, KeyCode::Down) => {
                self.set_divider(self.divider_pos.saturating_add(16))
            }
            (_, KeyCode::Home) => self.set_divider(self.min_first),
            (_, KeyCode::End) => self.set_divider(self.total_size - self.min_second),
            _ => None,
        }
    }

    pub fn a11y(&self) -> A11yMeta {
        A11yMeta {
            id: self.id,
            role: A11yRole::Splitter,
            name: self.label.clone(),
            value: Some(format!("{}", self.divider_pos)),
            states: A11yStateFlags::from_interaction(self.state),
            relations: Vec::new(),
            actions: if self.state.is_interactive() {
                vec![A11yAction::Focus, A11yAction::Increment, A11yAction::Decrement]
            } else {
                Vec::new()
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusPanelKind {
    Empty,
    Loading,
    Error,
}

/// Reusable Empty / Loading / Error state surface with inline retry & cancel actions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusPanelState {
    pub id: u32,
    pub kind: StatusPanelKind,
    pub title: String,
    pub message: String,
    pub action_label: Option<String>,
    pub retryable: bool,
    pub cancelable: bool,
    pub state: InteractionState,
}

impl StatusPanelState {
    pub fn empty(id: u32, title: &str, message: &str) -> Self {
        Self {
            id,
            kind: StatusPanelKind::Empty,
            title: title.to_string(),
            message: message.to_string(),
            action_label: None,
            retryable: false,
            cancelable: false,
            state: InteractionState::Normal,
        }
    }

    pub fn loading(id: u32, title: &str, message: &str, cancelable: bool) -> Self {
        Self {
            id,
            kind: StatusPanelKind::Loading,
            title: title.to_string(),
            message: message.to_string(),
            action_label: if cancelable { Some("Cancel".to_string()) } else { None },
            retryable: false,
            cancelable,
            state: InteractionState::Busy,
        }
    }

    pub fn error(id: u32, title: &str, message: &str, retryable: bool) -> Self {
        Self {
            id,
            kind: StatusPanelKind::Error,
            title: title.to_string(),
            message: message.to_string(),
            action_label: if retryable { Some("Retry".to_string()) } else { None },
            retryable,
            cancelable: false,
            state: InteractionState::Error,
        }
    }

    pub fn trigger_action(&self) -> Option<ControlEvent> {
        match self.kind {
            StatusPanelKind::Error if self.retryable => Some(ControlEvent::RetryRequested(self.id)),
            StatusPanelKind::Loading if self.cancelable => Some(ControlEvent::CancelRequested(self.id)),
            _ => None,
        }
    }

    pub fn a11y(&self) -> A11yMeta {
        let role = if self.kind == StatusPanelKind::Error { A11yRole::Alert } else { A11yRole::Status };
        let mut states = A11yStateFlags::from_interaction(self.state);
        if self.kind == StatusPanelKind::Loading {
            states = states.with(A11yStateFlags::BUSY);
        }
        let actions = if self.retryable || self.cancelable { vec![A11yAction::Click] } else { Vec::new() };
        A11yMeta {
            id: self.id,
            role,
            name: self.title.clone(),
            value: Some(self.message.clone()),
            states,
            relations: Vec::new(),
            actions,
        }
    }
}

/// Live Control Gallery model exercising every HKOS control and interaction state
/// (`Normal`, `Focused`, `Pressed`/`Active`, `Disabled`, `Error`, `Busy`) with real
/// keyboard and pointer mutation callbacks ready for wiring into an HKOS window.
#[derive(Clone, Debug)]
pub struct ControlGalleryState {
    pub primary_btn: ButtonState,
    pub disabled_btn: ButtonState,
    pub busy_btn: ButtonState,
    pub pressed_btn: ButtonState,
    pub text_input: TextInputState,
    pub error_input: TextInputState,
    pub combo_box: ComboBoxState,
    pub list_view: ListViewState,
    pub slider: SliderState,
    pub menu: MenuState,
    pub tooltip: TooltipState,
    pub switch: ToggleState,
    pub checkbox: ToggleState,
    pub tabs: TabsState,
    pub progress: ProgressBarState,
    pub tree: TreeViewState,
    pub table: TableState,
    pub dialog: DialogState,
    pub split_pane: SplitPaneState,
    pub empty_panel: StatusPanelState,
    pub error_panel: StatusPanelState,
    pub loading_panel: StatusPanelState,
    pub focused_slot: usize,
    pub event_log: Vec<ControlEvent>,
}

impl Default for ControlGalleryState {
    fn default() -> Self {
        Self::new()
    }
}

impl ControlGalleryState {
    pub const FOCUSABLE_SLOTS: usize = 12;

    pub fn new() -> Self {
        let mut primary_btn = ButtonState::new(1, "Apply Changes", ButtonVariant::Primary);
        primary_btn.state = InteractionState::Focus;
        primary_btn.tooltip_id = Some(11);

        let mut disabled_btn = ButtonState::new(2, "Disabled Action", ButtonVariant::Secondary);
        disabled_btn.state = InteractionState::Disabled;

        let mut busy_btn = ButtonState::new(3, "Syncing...", ButtonVariant::Primary);
        busy_btn.state = InteractionState::Busy;

        let mut pressed_btn = ButtonState::new(4, "Pressed Sample", ButtonVariant::Ghost);
        pressed_btn.state = InteractionState::Active;
        pressed_btn.pressed = true;

        let text_input = TextInputState::new(5, "Display Name", "Enter name...");
        let mut error_input = TextInputState::new(6, "Mount Path", "/mnt/data");
        error_input.text = "invalid::path".to_string();
        error_input.cursor = error_input.char_len();
        error_input.set_error(Some("Path contains unsupported characters"));

        let combo_box = ComboBoxState::new(7, "Visual Profile", vec![
            ListItem { id: 701, label: "Balanced".to_string(), detail: None, disabled: false },
            ListItem { id: 702, label: "Premium Glass".to_string(), detail: None, disabled: false },
            ListItem { id: 703, label: "Ultra Legacy".to_string(), detail: None, disabled: false },
        ]);
        let list_view = ListViewState::new(8, "Recent Volumes", vec![
            ListItem { id: 801, label: "HKFS2 Root".to_string(), detail: Some("NVMe0".to_string()), disabled: false },
            ListItem { id: 802, label: "Offline Backup".to_string(), detail: Some("USB".to_string()), disabled: true },
            ListItem { id: 803, label: "Shared ext4".to_string(), detail: Some("RO".to_string()), disabled: false },
        ]);
        let slider = SliderState::new(9, "Glass Opacity", 0, 100, 5, 75);
        let menu = MenuState::new(10, "Actions Menu", vec![
            MenuItem { id: 1001, label: "Refresh".to_string(), shortcut: Some("F5".to_string()), disabled: false, separator: false, checked: None },
            MenuItem { id: 1002, label: "".to_string(), shortcut: None, disabled: false, separator: true, checked: None },
            MenuItem { id: 1003, label: "Show Hidden".to_string(), shortcut: Some("Ctrl+H".to_string()), disabled: false, separator: false, checked: Some(false) },
        ]);
        let tooltip = TooltipState::new(11, 1, "Applies gallery settings immediately", 350);
        let switch = ToggleState::new(12, "Reduced Motion", ToggleKind::Switch, false);
        let checkbox = ToggleState::new(13, "High Contrast Outline", ToggleKind::Checkbox, true);
        let tabs = TabsState::new(14, "Gallery Sections", vec![
            TabItem { id: 1401, title: "Inputs".to_string(), disabled: false, badge: None },
            TabItem { id: 1402, title: "Data".to_string(), disabled: false, badge: Some("3".to_string()) },
            TabItem { id: 1403, title: "Locked".to_string(), disabled: true, badge: None },
            TabItem { id: 1404, title: "States".to_string(), disabled: false, badge: None },
        ]);
        let mut progress = ProgressBarState::new(15, "Indexing");
        progress.set_fraction(65, 100);

        let tree = TreeViewState::new(16, "Filesystem Tree", vec![
            TreeNode { id: 1601, parent: None, label: "/home".to_string(), expanded: true, has_children: true, disabled: false },
            TreeNode { id: 1602, parent: Some(1601), label: "docs".to_string(), expanded: false, has_children: true, disabled: false },
            TreeNode { id: 1603, parent: Some(1602), label: "notes.md".to_string(), expanded: false, has_children: false, disabled: false },
            TreeNode { id: 1604, parent: None, label: "/etc".to_string(), expanded: false, has_children: false, disabled: false },
        ]);
        let table = TableState::new(17, "Processes", vec![
            TableColumn { title: "Name".to_string(), sortable: true, width_dp: 160 },
            TableColumn { title: "State".to_string(), sortable: true, width_dp: 100 },
        ], vec![
            TableRow { id: 1, cells: vec!["shell".to_string(), "Ready".to_string()] },
            TableRow { id: 2, cells: vec!["compositor".to_string(), "Active".to_string()] },
            TableRow { id: 3, cells: vec!["hkfsd".to_string(), "Idle".to_string()] },
        ]);
        let dialog = DialogState::new(18, "Confirm Reset", "Revert gallery controls to defaults?", true);
        let split_pane = SplitPaneState::new(19, "Preview Divider", SplitOrientation::Horizontal, 800, 200, 240);
        let empty_panel = StatusPanelState::empty(20, "No Items", "Drop files here to begin.");
        let error_panel = StatusPanelState::error(21, "Sync Failed", "Storage volume disconnected.", true);
        let loading_panel = StatusPanelState::loading(22, "Loading Index", "Scanning local metadata...", true);

        Self {
            primary_btn, disabled_btn, busy_btn, pressed_btn, text_input, error_input,
            combo_box, list_view, slider, menu, tooltip, switch, checkbox, tabs,
            progress, tree, table, dialog, split_pane, empty_panel, error_panel,
            loading_panel, focused_slot: 0, event_log: Vec::new(),
        }
    }

    fn apply_slot_focus(&mut self, slot: usize, focused: bool) {
        let next = if focused { InteractionState::Focus } else { InteractionState::Normal };
        let set_if_ok = |st: &mut InteractionState| {
            if st.is_interactive() && !st.is_error() {
                *st = next;
            }
        };
        match slot {
            0 => set_if_ok(&mut self.primary_btn.state),
            1 => set_if_ok(&mut self.text_input.state),
            2 => set_if_ok(&mut self.combo_box.state),
            3 => set_if_ok(&mut self.list_view.state),
            4 => set_if_ok(&mut self.slider.state),
            5 => set_if_ok(&mut self.menu.state),
            6 => set_if_ok(&mut self.switch.state),
            7 => set_if_ok(&mut self.checkbox.state),
            8 => set_if_ok(&mut self.tabs.state),
            9 => set_if_ok(&mut self.tree.state),
            10 => set_if_ok(&mut self.table.state),
            11 => set_if_ok(&mut self.split_pane.state),
            _ => {}
        }
    }

    pub fn focus_slot(&mut self, slot: usize) {
        let old = self.focused_slot;
        self.apply_slot_focus(old, false);
        self.focused_slot = slot % Self::FOCUSABLE_SLOTS;
        let cur = self.focused_slot;
        self.apply_slot_focus(cur, true);
    }

    pub fn on_key(&mut self, ev: KeyEvent) -> Option<ControlEvent> {
        if self.dialog.open {
            let out = self.dialog.on_key(ev);
            if let Some(ref e) = out { self.event_log.push(e.clone()); }
            return out;
        }
        match ev.key {
            KeyCode::Tab => {
                self.focus_slot((self.focused_slot + 1) % Self::FOCUSABLE_SLOTS);
                return None;
            }
            KeyCode::BackTab => {
                self.focus_slot((self.focused_slot + Self::FOCUSABLE_SLOTS - 1) % Self::FOCUSABLE_SLOTS);
                return None;
            }
            _ => {}
        }
        let out = match self.focused_slot {
            0 => self.primary_btn.on_key(ev),
            1 => self.text_input.on_key(ev),
            2 => self.combo_box.on_key(ev),
            3 => self.list_view.on_key(ev),
            4 => self.slider.on_key(ev),
            5 => self.menu.on_key(ev),
            6 => self.switch.on_key(ev),
            7 => self.checkbox.on_key(ev),
            8 => self.tabs.on_key(ev),
            9 => self.tree.on_key(ev),
            10 => self.table.on_key(ev),
            11 => self.split_pane.on_key(ev),
            _ => None,
        };
        if let Some(ref e) = out {
            self.event_log.push(e.clone());
        }
        out
    }

    pub fn on_pointer(&mut self, target_id: u32, ev: PointerEvent) -> Option<ControlEvent> {
        let out = match target_id {
            1 => self.primary_btn.on_pointer(ev),
            2 => self.disabled_btn.on_pointer(ev),
            3 => self.busy_btn.on_pointer(ev),
            4 => self.pressed_btn.on_pointer(ev),
            9 => self.slider.on_pointer_on_track(ev, 0, 200),
            12 => self.switch.on_pointer(ev),
            13 => self.checkbox.on_pointer(ev),
            19 => self.split_pane.on_pointer(ev, 0),
            21 if matches!(ev, PointerEvent::Up { .. }) => self.error_panel.trigger_action(),
            22 if matches!(ev, PointerEvent::Up { .. }) => self.loading_panel.trigger_action(),
            _ => None,
        };
        if let Some(ref e) = out {
            self.event_log.push(e.clone());
        }
        out
    }

    pub fn a11y_tree(&self) -> Vec<A11yMeta> {
        vec![
            self.primary_btn.a11y(),
            self.disabled_btn.a11y(),
            self.busy_btn.a11y(),
            self.pressed_btn.a11y(),
            self.text_input.a11y(),
            self.error_input.a11y(),
            self.combo_box.a11y(),
            self.list_view.a11y(),
            self.slider.a11y(),
            self.menu.a11y(),
            self.tooltip.a11y(),
            self.switch.a11y(),
            self.checkbox.a11y(),
            self.tabs.a11y(),
            self.progress.a11y(),
            self.tree.a11y(),
            self.table.a11y(),
            self.dialog.a11y(),
            self.split_pane.a11y(),
            self.empty_panel.a11y(),
            self.error_panel.a11y(),
            self.loading_panel.a11y(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_input_cursor_selection_and_editing() {
        let mut ti = TextInputState::new(1, "Name", "Type...");
        assert_eq!(ti.on_key(KeyEvent::simple(KeyCode::Char('H'))), Some(ControlEvent::TextChanged(1)));
        ti.on_key(KeyEvent::simple(KeyCode::Char('K')));
        ti.on_key(KeyEvent::simple(KeyCode::Char('O')));
        ti.on_key(KeyEvent::simple(KeyCode::Char('S')));
        assert_eq!(ti.text, "HKOS");
        assert_eq!(ti.cursor, 4);

        // Shift+Left twice selects "OS", then typing '2' replaces selection.
        ti.on_key(KeyEvent::shifted(KeyCode::Left));
        ti.on_key(KeyEvent::shifted(KeyCode::Left));
        assert_eq!(ti.selected_text(), "OS");
        ti.on_key(KeyEvent::simple(KeyCode::Char('2')));
        assert_eq!(ti.text, "HK2");

        // Ctrl+A + Backspace clears text.
        ti.on_key(KeyEvent::ctrl(KeyCode::Char('a')));
        assert_eq!(ti.selected_text(), "HK2");
        ti.on_key(KeyEvent::simple(KeyCode::Backspace));
        assert_eq!(ti.text, "");
        assert_eq!(ti.on_key(KeyEvent::simple(KeyCode::Enter)), Some(ControlEvent::Submitted(1)));
    }

    #[test]
    fn tree_table_split_and_dialog_controls() {
        let mut g = ControlGalleryState::new();

        // TreeView expand/collapse & keyboard navigation.
        assert_eq!(g.tree.visible_nodes().len(), 3); // /home, docs, /etc
        assert_eq!(g.tree.on_key(KeyEvent::simple(KeyCode::Down)), Some(ControlEvent::SelectionChanged(16, 1)));
        assert_eq!(g.tree.on_key(KeyEvent::simple(KeyCode::Right)), Some(ControlEvent::TreeToggled(16, 1602, true)));
        assert_eq!(g.tree.visible_nodes().len(), 4); // notes.md now visible
        assert_eq!(g.tree.on_key(KeyEvent::simple(KeyCode::Left)), Some(ControlEvent::TreeToggled(16, 1602, false)));
        assert_eq!(g.tree.visible_nodes().len(), 3);

        // Table sorting preserves selected row identity and toggles Asc/Desc.
        assert_eq!(g.table.sort_by(0), Some(ControlEvent::TableSorted(17, 0, SortDir::Asc)));
        assert_eq!(g.table.rows[0].cells[0], "compositor");
        assert_eq!(g.table.sort_by(0), Some(ControlEvent::TableSorted(17, 0, SortDir::Desc)));
        assert_eq!(g.table.rows[0].cells[0], "shell");

        // SplitPane enforces min_first=200 and min_second=240 inside total_size=800.
        assert_eq!(g.split_pane.on_pointer(PointerEvent::Down { x: 50, y: 0 }, 0), Some(ControlEvent::SplitMoved(19, 200)));
        assert_eq!(g.split_pane.pane_sizes(), (200, 600));
        assert_eq!(g.split_pane.on_pointer(PointerEvent::Move { x: 750, y: 0 }, 0), Some(ControlEvent::SplitMoved(19, 560)));
        assert_eq!(g.split_pane.pane_sizes(), (560, 240));
        g.split_pane.on_pointer(PointerEvent::Up { x: 560, y: 0 }, 0);
        assert!(!g.split_pane.dragging);

        // Destructive Dialog defaults focus to Cancel, Tab switches to Confirm.
        g.dialog.show();
        assert_eq!(g.dialog.focused_button, DialogButton::Cancel);
        g.on_key(KeyEvent::simple(KeyCode::Tab));
        assert_eq!(g.dialog.focused_button, DialogButton::Confirm);
        assert_eq!(g.on_key(KeyEvent::simple(KeyCode::Enter)), Some(ControlEvent::DialogClosed(18, DialogResult::Confirmed)));
        assert!(!g.dialog.open);
    }

    #[test]
    fn gallery_states_callbacks_and_a11y_metadata() {
        let mut g = ControlGalleryState::new();

        // Disabled and Busy buttons ignore pointer/key activation.
        assert_eq!(g.on_pointer(2, PointerEvent::Down { x: 1, y: 1 }), None);
        assert_eq!(g.on_pointer(2, PointerEvent::Up { x: 1, y: 1 }), None);
        assert_eq!(g.disabled_btn.click_count, 0);
        assert_eq!(g.on_pointer(3, PointerEvent::Down { x: 1, y: 1 }), None);
        assert_eq!(g.on_pointer(3, PointerEvent::Up { x: 1, y: 1 }), None);
        assert_eq!(g.busy_btn.click_count, 0);

        // Focused primary button activates via keyboard Enter.
        assert_eq!(g.on_key(KeyEvent::simple(KeyCode::Enter)), Some(ControlEvent::Clicked(1)));
        assert_eq!(g.primary_btn.click_count, 1);

        // Tab to TextInput (slot 1) -> type -> Tab to ComboBox (slot 2) -> open/select.
        g.on_key(KeyEvent::simple(KeyCode::Tab));
        assert_eq!(g.text_input.state, InteractionState::Focus);
        assert_eq!(g.on_key(KeyEvent::simple(KeyCode::Char('A'))), Some(ControlEvent::TextChanged(5)));

        g.on_key(KeyEvent::simple(KeyCode::Tab));
        g.on_key(KeyEvent::simple(KeyCode::Space));
        assert!(g.combo_box.open);
        assert_eq!(g.on_key(KeyEvent::simple(KeyCode::Down)), Some(ControlEvent::SelectionChanged(7, 1)));
        assert_eq!(g.on_key(KeyEvent::simple(KeyCode::Enter)), Some(ControlEvent::SelectionChanged(7, 1)));
        assert!(!g.combo_box.open);

        // Slider pointer drag, Toggle pointer click, Menu shortcut, Tooltip hover delay, StatusPanel actions.
        assert_eq!(g.on_pointer(9, PointerEvent::Down { x: 100, y: 5 }), Some(ControlEvent::ValueChanged(9, 50)));
        assert_eq!(g.slider.fraction_permille(), 500);
        assert_eq!(g.on_pointer(12, PointerEvent::Up { x: 5, y: 5 }), Some(ControlEvent::Toggled(12, true)));

        g.menu.open_menu();
        g.menu.on_key(KeyEvent::simple(KeyCode::Down)); // skips separator -> Show Hidden
        assert_eq!(g.menu.on_key(KeyEvent::simple(KeyCode::Enter)), Some(ControlEvent::MenuActivated(10, 1003)));
        assert_eq!(g.menu.items[2].checked, Some(true));

        g.tooltip.on_hover_start(100);
        assert!(!g.tooltip.tick(400));
        assert!(g.tooltip.tick(450));

        assert_eq!(g.on_pointer(21, PointerEvent::Up { x: 0, y: 0 }), Some(ControlEvent::RetryRequested(21)));
        assert_eq!(g.on_pointer(22, PointerEvent::Up { x: 0, y: 0 }), Some(ControlEvent::CancelRequested(22)));

        // Verify A11y tree reflects disabled, busy, pressed, focused, error/invalid, and relations.
        let a11y = g.a11y_tree();
        assert_eq!(a11y.len(), 22);
        assert!(a11y.iter().any(|m| m.id == 2 && m.states.contains(A11yStateFlags::DISABLED)));
        assert!(a11y.iter().any(|m| m.id == 3 && m.states.contains(A11yStateFlags::BUSY)));
        assert!(a11y.iter().any(|m| m.id == 4 && m.states.contains(A11yStateFlags::PRESSED)));
        assert!(a11y.iter().any(|m| m.id == 6 && m.states.contains(A11yStateFlags::INVALID)));
        assert!(a11y.iter().any(|m| m.id == 1 && m.relations.iter().any(|r| r.kind == A11yRelationKind::DescribedBy && r.target_id == 11)));
    }
}
