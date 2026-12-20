// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Pure M06 Accessibility, Responsive/Touch/Gestures, and Adaptive UI contracts:
//! - HKUX-06-01 / 06-11: Semantic `A11yTree` & cross-ABI UIA/MSAA/AT-SPI adapter contracts
//! - HKUX-06-02: `KeyboardNav` (tab-order, spatial focus, sticky/filter keys, switch scan, modal escape)
//! - HKUX-06-03: `ScreenReaderEngine` (speech queue, stop-on-demand, password muting, honest offline TTS)
//! - HKUX-06-04: `VisualA11y` (high-contrast, 200% scale, magnifier, badges, color filters, reduced motion)
//! - HKUX-06-05 / 06-06 / 06-13 / 06-14 / 06-15: `TouchGestureEngine`, `ResponsiveLayout`, `OnScreenKeyboard`
//! - HKUX-06-08 / 06-12 / 06-16: `AdaptiveUserMode`, per-app overrides (user a11y priority), `A11yDiagnostics`
//! Strictly `#![no_std]` + `alloc`, integer-only (no floating-point), memory-safe, zero prod panics.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::String;
use alloc::vec::Vec;

pub const MAX_A11Y_NODES: usize = 2048;
pub const MAX_A11Y_EVENTS: usize = 256;
pub const MAX_SPEECH_QUEUE: usize = 128;
pub const MIN_TOUCH_TARGET_DP: i32 = 44;

/// Errors returned by accessibility and adaptive UI pure modules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum A11yError {
    DuplicateNode,
    NotFound,
    QuotaExceeded,
    ProtectedValueDenied,
    InvalidRange,
    UnauthorizedCommand,
    InvalidLayout,
}

// ============================================================================
// HKUX-06-01 / 06-11: Semantic Accessibility Tree & Cross-ABI Bridge Contract
// ============================================================================

/// Stable semantic node identifier in an `A11yTree`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct A11yNodeId(pub u32);

/// Semantic UI control role exposed to assistive technologies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum A11yRole {
    Window,
    Dialog,
    Pane,
    Button,
    ToggleButton,
    CheckBox,
    RadioButton,
    TextInput,
    PasswordInput,
    Label,
    Heading,
    List,
    ListItem,
    Tree,
    TreeItem,
    Menu,
    MenuItem,
    TabList,
    Tab,
    Slider,
    ProgressBar,
    Alert,
    Status,
    Toolbar,
    Link,
    ScrollArea,
}

/// Bitflag-free explicit semantic state for an accessibility node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct A11yState {
    pub enabled: bool,
    pub visible: bool,
    pub focusable: bool,
    pub focused: bool,
    pub checked: Option<bool>,
    pub expanded: Option<bool>,
    pub selected: bool,
    pub modal: bool,
    pub read_only: bool,
    pub is_protected: bool,
    pub is_password: bool,
}

impl A11yState {
    pub const fn interactive_default() -> Self {
        Self {
            enabled: true,
            visible: true,
            focusable: true,
            focused: false,
            checked: None,
            expanded: None,
            selected: false,
            modal: false,
            read_only: false,
            is_protected: false,
            is_password: false,
        }
    }

    pub const fn is_sensitive(&self) -> bool {
        self.is_protected || self.is_password
    }
}

/// Axis-aligned node bounds in logical dp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct A11yBounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl A11yBounds {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self { x, y, width, height }
    }

    pub const fn center(&self) -> (i32, i32) {
        (
            self.x.saturating_add(self.width / 2),
            self.y.saturating_add(self.height / 2),
        )
    }

    pub const fn is_valid(&self) -> bool {
        self.width > 0 && self.height > 0
    }
}

/// Semantic relation between two accessibility nodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum A11yRelation {
    LabelledBy(A11yNodeId),
    DescribedBy(A11yNodeId),
    Controls(A11yNodeId),
    Owns(A11yNodeId),
    ActiveDescendant(A11yNodeId),
}

/// Supported semantic actions invocable via keyboard, switch, or assistive bridge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum A11yAction {
    Focus,
    Invoke,
    Toggle,
    Expand,
    Collapse,
    Increment,
    Decrement,
    ScrollIntoView,
    Dismiss,
}

/// Live-region announcement politeness.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum A11yLivePoliteness {
    Off,
    Polite,
    Assertive,
}

/// Cross-ABI assistive bridge protocol family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum A11yBridgeKind {
    NativeHkos,
    Win32Uia,
    Win32Msaa,
    LinuxAtSpi,
}

/// Honest capability level for a cross-ABI accessibility adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BridgeSupportLevel {
    Full,
    PartialMetadataOnly,
    Unsupported,
}

/// Cross-ABI accessibility adapter descriptor with honest capability reporting (HKUX-06-11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct A11yBridgeContract {
    pub kind: A11yBridgeKind,
    pub support: BridgeSupportLevel,
    pub exposes_bounds: bool,
    pub exposes_actions: bool,
    pub respects_protected_mask: bool,
    pub notes: &'static str,
}

impl A11yBridgeContract {
    pub const fn native() -> Self {
        Self {
            kind: A11yBridgeKind::NativeHkos,
            support: BridgeSupportLevel::Full,
            exposes_bounds: true,
            exposes_actions: true,
            respects_protected_mask: true,
            notes: "native HKOS semantic tree",
        }
    }

    pub const fn win32_uia_honest() -> Self {
        Self {
            kind: A11yBridgeKind::Win32Uia,
            support: BridgeSupportLevel::Unsupported,
            exposes_bounds: true,
            exposes_actions: false,
            respects_protected_mask: true,
            notes: "UIA COM provider bridge not yet attached; top-level HWND bounds only",
        }
    }

    pub const fn win32_msaa_honest() -> Self {
        Self {
            kind: A11yBridgeKind::Win32Msaa,
            support: BridgeSupportLevel::Unsupported,
            exposes_bounds: true,
            exposes_actions: false,
            respects_protected_mask: true,
            notes: "MSAA IAccessible bridge not yet attached; top-level HWND bounds only",
        }
    }

    pub const fn linux_atspi_honest() -> Self {
        Self {
            kind: A11yBridgeKind::LinuxAtSpi,
            support: BridgeSupportLevel::Unsupported,
            exposes_bounds: true,
            exposes_actions: false,
            respects_protected_mask: true,
            notes: "AT-SPI D-Bus bridge not yet attached; Wayland surface bounds only",
        }
    }
}

/// One node in the semantic accessibility tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct A11yNode {
    pub id: A11yNodeId,
    pub parent: Option<A11yNodeId>,
    pub children: Vec<A11yNodeId>,
    pub role: A11yRole,
    pub name: String,
    value: Option<String>,
    pub state: A11yState,
    pub bounds: A11yBounds,
    pub tab_index: i32,
    pub live: A11yLivePoliteness,
    pub relations: Vec<A11yRelation>,
    pub actions: Vec<A11yAction>,
    pub bridge: A11yBridgeKind,
}

impl A11yNode {
    pub fn new(id: A11yNodeId, role: A11yRole, name: String, bounds: A11yBounds) -> Self {
        let mut state = A11yState::interactive_default();
        if role == A11yRole::PasswordInput {
            state.is_password = true;
        }
        Self {
            id,
            parent: None,
            children: Vec::new(),
            role,
            name,
            value: None,
            state,
            bounds,
            tab_index: 0,
            live: A11yLivePoliteness::Off,
            relations: Vec::new(),
            actions: Vec::new(),
            bridge: A11yBridgeKind::NativeHkos,
        }
    }

    /// Set the node value; protected/password nodes immediately clear any stored plaintext value.
    pub fn set_value(&mut self, value: Option<String>) {
        if self.state.is_sensitive() || self.role == A11yRole::PasswordInput {
            self.value = None;
        } else {
            self.value = value;
        }
    }

    /// Strict privacy guard: NEVER exposes raw values for protected or password nodes.
    pub fn public_value(&self) -> Option<&str> {
        if self.state.is_sensitive() || self.role == A11yRole::PasswordInput {
            None
        } else {
            self.value.as_deref()
        }
    }

    pub fn is_sensitive(&self) -> bool {
        self.state.is_sensitive() || self.role == A11yRole::PasswordInput
    }
}

/// Semantic accessibility event emitted by `A11yTree`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum A11yEvent {
    FocusChanged(Option<A11yNodeId>),
    LiveRegionAnnouncement {
        node: A11yNodeId,
        politeness: A11yLivePoliteness,
        message: String,
    },
    ValueChanged {
        node: A11yNodeId,
        /// Always `None` for protected/password nodes so values never leak over event channels.
        public_value: Option<String>,
    },
    ActionInvoked {
        node: A11yNodeId,
        action: A11yAction,
    },
}

/// Bounded semantic accessibility tree with privacy enforcement and event queue.
#[derive(Clone, Debug)]
pub struct A11yTree {
    nodes: BTreeMap<A11yNodeId, A11yNode>,
    root: Option<A11yNodeId>,
    focused: Option<A11yNodeId>,
    active_modal: Option<A11yNodeId>,
    events: VecDeque<A11yEvent>,
}

impl Default for A11yTree {
    fn default() -> Self {
        Self::new()
    }
}

impl A11yTree {
    pub fn new() -> Self {
        Self {
            nodes: BTreeMap::new(),
            root: None,
            focused: None,
            active_modal: None,
            events: VecDeque::new(),
        }
    }

    fn push_event(&mut self, ev: A11yEvent) {
        if self.events.len() >= MAX_A11Y_EVENTS {
            self.events.pop_front();
        }
        self.events.push_back(ev);
    }

    pub fn insert_node(
        &mut self,
        mut node: A11yNode,
        parent: Option<A11yNodeId>,
    ) -> Result<(), A11yError> {
        if self.nodes.len() >= MAX_A11Y_NODES {
            return Err(A11yError::QuotaExceeded);
        }
        if self.nodes.contains_key(&node.id) {
            return Err(A11yError::DuplicateNode);
        }
        if node.is_sensitive() {
            node.set_value(None);
        }
        let id = node.id;
        let is_modal = node.state.modal;
        node.parent = parent;
        if let Some(pid) = parent {
            let p = self.nodes.get_mut(&pid).ok_or(A11yError::NotFound)?;
            p.children.push(id);
        } else if self.root.is_none() {
            self.root = Some(id);
        }
        self.nodes.insert(id, node);
        if is_modal {
            self.active_modal = Some(id);
        }
        Ok(())
    }

    pub fn node(&self, id: A11yNodeId) -> Option<&A11yNode> {
        self.nodes.get(&id)
    }

    pub fn focused(&self) -> Option<A11yNodeId> {
        self.focused
    }

    pub fn active_modal(&self) -> Option<A11yNodeId> {
        self.active_modal
    }

    pub fn set_focus(&mut self, id: Option<A11yNodeId>) -> Result<(), A11yError> {
        if let Some(target) = id {
            let n = self.nodes.get(&target).ok_or(A11yError::NotFound)?;
            if !n.state.enabled || !n.state.visible || !n.state.focusable {
                return Err(A11yError::InvalidRange);
            }
        }
        if let Some(prev) = self.focused {
            if let Some(n) = self.nodes.get_mut(&prev) {
                n.state.focused = false;
            }
        }
        self.focused = id;
        if let Some(curr) = id {
            if let Some(n) = self.nodes.get_mut(&curr) {
                n.state.focused = true;
            }
        }
        self.push_event(A11yEvent::FocusChanged(id));
        Ok(())
    }

    pub fn set_node_value(
        &mut self,
        id: A11yNodeId,
        value: Option<String>,
    ) -> Result<(), A11yError> {
        let sensitive = {
            let n = self.nodes.get_mut(&id).ok_or(A11yError::NotFound)?;
            let s = n.is_sensitive();
            n.set_value(value.clone());
            s
        };
        let public_value = if sensitive { None } else { value };
        self.push_event(A11yEvent::ValueChanged { node: id, public_value });
        Ok(())
    }

    /// Announce a live-region message; protected/password nodes are strictly blocked from leaking text.
    pub fn announce_live_region(&mut self, id: A11yNodeId, message: String) -> Result<(), A11yError> {
        let n = self.nodes.get(&id).ok_or(A11yError::NotFound)?;
        if n.is_sensitive() {
            return Err(A11yError::ProtectedValueDenied);
        }
        let politeness = if n.live == A11yLivePoliteness::Off {
            A11yLivePoliteness::Polite
        } else {
            n.live
        };
        self.push_event(A11yEvent::LiveRegionAnnouncement {
            node: id,
            politeness,
            message,
        });
        Ok(())
    }

    pub fn invoke_action(&mut self, id: A11yNodeId, action: A11yAction) -> Result<(), A11yError> {
        let n = self.nodes.get(&id).ok_or(A11yError::NotFound)?;
        if !n.state.enabled || !n.actions.contains(&action) {
            return Err(A11yError::InvalidRange);
        }
        if action == A11yAction::Dismiss && self.active_modal == Some(id) {
            self.active_modal = None;
        }
        self.push_event(A11yEvent::ActionInvoked { node: id, action });
        Ok(())
    }

    pub fn clear_modal(&mut self) -> bool {
        if let Some(mid) = self.active_modal.take() {
            if let Some(n) = self.nodes.get_mut(&mid) {
                n.state.modal = false;
            }
            true
        } else {
            false
        }
    }

    pub fn is_descendant_of(&self, mut node: A11yNodeId, ancestor: A11yNodeId) -> bool {
        let mut hops = 0usize;
        while hops <= MAX_A11Y_NODES {
            if node == ancestor {
                return true;
            }
            match self.nodes.get(&node).and_then(|n| n.parent) {
                Some(p) => {
                    node = p;
                    hops += 1;
                }
                None => return false,
            }
        }
        false
    }

    /// Return focusable nodes in deterministic tab order, scoped to `active_modal` when present.
    pub fn tab_order_nodes(&self) -> Vec<A11yNodeId> {
        let mut items: Vec<(i32, A11yNodeId)> = self
            .nodes
            .values()
            .filter(|n| {
                n.state.enabled
                    && n.state.visible
                    && n.state.focusable
                    && match self.active_modal {
                        Some(m) => self.is_descendant_of(n.id, m),
                        None => true,
                    }
            })
            .map(|n| (n.tab_index, n.id))
            .collect();
        items.sort_by_key(|&(tab, id)| (tab, id));
        items.into_iter().map(|(_, id)| id).collect()
    }

    pub fn drain_events(&mut self) -> Vec<A11yEvent> {
        self.events.drain(..).collect()
    }

    pub const fn bridge_contract(kind: A11yBridgeKind) -> A11yBridgeContract {
        match kind {
            A11yBridgeKind::NativeHkos => A11yBridgeContract::native(),
            A11yBridgeKind::Win32Uia => A11yBridgeContract::win32_uia_honest(),
            A11yBridgeKind::Win32Msaa => A11yBridgeContract::win32_msaa_honest(),
            A11yBridgeKind::LinuxAtSpi => A11yBridgeContract::linux_atspi_honest(),
        }
    }
}

// ============================================================================
// HKUX-06-02: Keyboard-only, sticky/filter keys, spatial focus & switch scan
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavDirection {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModifierKey {
    Shift,
    Ctrl,
    Alt,
    Super,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StickyModState {
    Off,
    Latched,
    Locked,
}

/// Sticky Keys state machine: single tap latches for next key, double tap locks, third clears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StickyKeysState {
    pub enabled: bool,
    pub shift: StickyModState,
    pub ctrl: StickyModState,
    pub alt: StickyModState,
    pub super_key: StickyModState,
}

impl Default for StickyKeysState {
    fn default() -> Self {
        Self {
            enabled: false,
            shift: StickyModState::Off,
            ctrl: StickyModState::Off,
            alt: StickyModState::Off,
            super_key: StickyModState::Off,
        }
    }
}

impl StickyKeysState {
    fn advance(s: StickyModState) -> StickyModState {
        match s {
            StickyModState::Off => StickyModState::Latched,
            StickyModState::Latched => StickyModState::Locked,
            StickyModState::Locked => StickyModState::Off,
        }
    }

    pub fn press_modifier(&mut self, key: ModifierKey) {
        if !self.enabled {
            return;
        }
        match key {
            ModifierKey::Shift => self.shift = Self::advance(self.shift),
            ModifierKey::Ctrl => self.ctrl = Self::advance(self.ctrl),
            ModifierKey::Alt => self.alt = Self::advance(self.alt),
            ModifierKey::Super => self.super_key = Self::advance(self.super_key),
        }
    }

    /// Consume latched modifiers upon a non-modifier key press, keeping locked ones active.
    pub fn consume_for_key(&mut self) -> (bool, bool, bool, bool) {
        let active = (
            self.shift != StickyModState::Off,
            self.ctrl != StickyModState::Off,
            self.alt != StickyModState::Off,
            self.super_key != StickyModState::Off,
        );
        if self.shift == StickyModState::Latched { self.shift = StickyModState::Off; }
        if self.ctrl == StickyModState::Latched { self.ctrl = StickyModState::Off; }
        if self.alt == StickyModState::Latched { self.alt = StickyModState::Off; }
        if self.super_key == StickyModState::Latched { self.super_key = StickyModState::Off; }
        active
    }

    pub fn clear_all(&mut self) {
        self.shift = StickyModState::Off;
        self.ctrl = StickyModState::Off;
        self.alt = StickyModState::Off;
        self.super_key = StickyModState::Off;
    }
}

/// Filter Keys state machine rejecting accidental bounce presses and too-short taps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FilterKeysState {
    pub enabled: bool,
    pub bounce_ms: u64,
    pub accept_hold_ms: u64,
    last_key: Option<u32>,
    last_accept_ms: u64,
}

impl Default for FilterKeysState {
    fn default() -> Self {
        Self {
            enabled: false,
            bounce_ms: 150,
            accept_hold_ms: 50,
            last_key: None,
            last_accept_ms: 0,
        }
    }
}

impl FilterKeysState {
    pub fn accept_key(&mut self, keycode: u32, now_ms: u64, hold_duration_ms: u64) -> bool {
        if !self.enabled {
            return true;
        }
        if hold_duration_ms < self.accept_hold_ms {
            return false;
        }
        if self.last_key == Some(keycode)
            && now_ms.saturating_sub(self.last_accept_ms) < self.bounce_ms
        {
            return false;
        }
        self.last_key = Some(keycode);
        self.last_accept_ms = now_ms;
        true
    }

    pub fn reset(&mut self) {
        self.last_key = None;
        self.last_accept_ms = 0;
    }
}

/// Switch access scanning mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitchScanMode {
    Auto { step_interval_ms: u64 },
    ManualStep,
}

/// Switch-access scanning step machine over focusable nodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwitchScanner {
    pub enabled: bool,
    pub mode: SwitchScanMode,
    pub highlight_index: usize,
    pub last_step_ms: u64,
}

impl Default for SwitchScanner {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: SwitchScanMode::Auto { step_interval_ms: 1_000 },
            highlight_index: 0,
            last_step_ms: 0,
        }
    }
}

/// Unified keyboard, spatial, sticky/filter, switch-scan, and modal-escape navigator.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyboardNav {
    pub sticky: StickyKeysState,
    pub filter: FilterKeysState,
    pub scanner: SwitchScanner,
}

impl KeyboardNav {
    pub fn next_tab(&self, tree: &mut A11yTree) -> Option<A11yNodeId> {
        let order = tree.tab_order_nodes();
        if order.is_empty() {
            return None;
        }
        let next = match tree.focused().and_then(|f| order.iter().position(|&id| id == f)) {
            Some(i) => order[(i + 1) % order.len()],
            None => order[0],
        };
        let _ = tree.set_focus(Some(next));
        Some(next)
    }

    pub fn prev_tab(&self, tree: &mut A11yTree) -> Option<A11yNodeId> {
        let order = tree.tab_order_nodes();
        if order.is_empty() {
            return None;
        }
        let prev = match tree.focused().and_then(|f| order.iter().position(|&id| id == f)) {
            Some(i) => order[(i + order.len() - 1) % order.len()],
            None => order[order.len() - 1],
        };
        let _ = tree.set_focus(Some(prev));
        Some(prev)
    }

    /// Move focus spatially in `dir` to the nearest eligible node in the active scope.
    pub fn move_spatial(&self, tree: &mut A11yTree, dir: NavDirection) -> Option<A11yNodeId> {
        let current_id = tree.focused()?;
        let (cx, cy) = tree.node(current_id)?.bounds.center();
        let candidates = tree.tab_order_nodes();
        let mut best: Option<(u64, A11yNodeId)> = None;
        for id in candidates {
            if id == current_id {
                continue;
            }
            let Some(n) = tree.node(id) else { continue };
            let (nx, ny) = n.bounds.center();
            let dx = (nx as i64) - (cx as i64);
            let dy = (ny as i64) - (cy as i64);
            let (primary, cross) = match dir {
                NavDirection::Right => (dx, dy.abs()),
                NavDirection::Left => (-dx, dy.abs()),
                NavDirection::Down => (dy, dx.abs()),
                NavDirection::Up => (-dy, dx.abs()),
            };
            if primary <= 0 {
                continue;
            }
            // Weighted integer score: prioritize alignment along movement axis
            let score = (primary as u64).saturating_add((cross as u64).saturating_mul(2));
            if best.map_or(true, |(b_score, _)| score < b_score) {
                best = Some((score, id));
            }
        }
        let (_, target) = best?;
        let _ = tree.set_focus(Some(target));
        Some(target)
    }

    /// Advance switch-access scan highlight (respecting Auto interval or ManualStep).
    pub fn step_switch_scan(&mut self, tree: &mut A11yTree, now_ms: u64, manual_trigger: bool) -> Option<A11yNodeId> {
        if !self.scanner.enabled {
            return None;
        }
        let order = tree.tab_order_nodes();
        if order.is_empty() {
            return None;
        }
        match self.scanner.mode {
            SwitchScanMode::Auto { step_interval_ms } => {
                if !manual_trigger
                    && now_ms.saturating_sub(self.scanner.last_step_ms) < step_interval_ms.max(1)
                {
                    return Some(order[self.scanner.highlight_index % order.len()]);
                }
            }
            SwitchScanMode::ManualStep => {
                if !manual_trigger {
                    return Some(order[self.scanner.highlight_index % order.len()]);
                }
            }
        }
        self.scanner.highlight_index = (self.scanner.highlight_index + 1) % order.len();
        self.scanner.last_step_ms = now_ms;
        let id = order[self.scanner.highlight_index];
        let _ = tree.set_focus(Some(id));
        Some(id)
    }

    /// Activate the currently highlighted switch-scanned node via `A11yAction::Invoke`.
    pub fn activate_scanned(&self, tree: &mut A11yTree) -> Result<A11yNodeId, A11yError> {
        let id = tree.focused().ok_or(A11yError::NotFound)?;
        tree.invoke_action(id, A11yAction::Invoke)?;
        Ok(id)
    }

    /// Modal-escape guard: exits any active modal trap and restores focus to a valid node outside it.
    pub fn escape_modal(&self, tree: &mut A11yTree) -> Option<A11yNodeId> {
        let modal_id = tree.active_modal()?;
        let _ = tree.invoke_action(modal_id, A11yAction::Dismiss);
        tree.clear_modal();
        let order = tree.tab_order_nodes();
        let outside = order.iter().copied().find(|&id| !tree.is_descendant_of(id, modal_id))
            .or_else(|| order.first().copied());
        let _ = tree.set_focus(outside);
        outside
    }
}

// ============================================================================
// HKUX-06-03: Screen reader speech queue, password muting & honest TTS status
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeechKind {
    Focus,
    Role,
    Label,
    Alert,
    Progress,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeechPriority {
    Polite,
    Assertive,
    Interrupt,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpeechItem {
    pub kind: SpeechKind,
    pub priority: SpeechPriority,
    pub text: String,
    pub locale: String,
    pub rate_permille: u16,
    pub volume_pct: u8,
}

/// Honest offline TTS synthesis provider status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TtsProviderStatus {
    Unavailable { reason: &'static str },
    OfflineReady { provider_name: &'static str },
}

/// Screen reader announcement engine with locale/rate/volume, immediate stop, and password muting.
#[derive(Clone, Debug)]
pub struct ScreenReaderEngine {
    pub enabled: bool,
    pub locale: String,
    pub rate_permille: u16,
    pub volume_pct: u8,
    pub provider: TtsProviderStatus,
    active: Option<SpeechItem>,
    queue: VecDeque<SpeechItem>,
}

impl Default for ScreenReaderEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl ScreenReaderEngine {
    pub fn new() -> Self {
        Self {
            enabled: false,
            locale: String::from("en-US"),
            rate_permille: 1000,
            volume_pct: 80,
            provider: TtsProviderStatus::Unavailable {
                reason: "offline TTS synthesis provider not installed",
            },
            active: None,
            queue: VecDeque::new(),
        }
    }

    pub fn set_voice_params(&mut self, locale: &str, rate_permille: u16, volume_pct: u8) {
        if !locale.trim().is_empty() {
            self.locale = String::from(locale.trim());
        }
        self.rate_permille = rate_permille.clamp(500, 3000);
        self.volume_pct = volume_pct.min(100);
    }

    pub fn enqueue(&mut self, kind: SpeechKind, priority: SpeechPriority, text: String) {
        if !self.enabled || text.is_empty() {
            return;
        }
        let item = SpeechItem {
            kind,
            priority,
            text,
            locale: self.locale.clone(),
            rate_permille: self.rate_permille,
            volume_pct: self.volume_pct,
        };
        match priority {
            SpeechPriority::Interrupt => {
                self.queue.clear();
                self.active = Some(item);
            }
            SpeechPriority::Assertive => {
                if self.queue.len() >= MAX_SPEECH_QUEUE {
                    self.queue.pop_back();
                }
                self.queue.push_front(item);
            }
            SpeechPriority::Polite => {
                if self.queue.len() >= MAX_SPEECH_QUEUE {
                    self.queue.pop_front();
                }
                self.queue.push_back(item);
            }
        }
        if self.active.is_none() {
            self.active = self.queue.pop_front();
        }
    }

    /// Announce a focused node while automatically muting values of private/password fields.
    pub fn announce_node(&mut self, node: &A11yNode) {
        if !self.enabled {
            return;
        }
        let role_label = match node.role {
            A11yRole::Button => "button",
            A11yRole::ToggleButton => "toggle button",
            A11yRole::CheckBox => "checkbox",
            A11yRole::PasswordInput => "password field",
            A11yRole::TextInput => "text input",
            A11yRole::Alert => "alert",
            A11yRole::ProgressBar => "progress",
            A11yRole::Dialog => "dialog",
            _ => "control",
        };
        let mut msg = String::new();
        msg.push_str(&node.name);
        if !msg.is_empty() {
            msg.push_str(", ");
        }
        msg.push_str(role_label);
        if node.is_sensitive() {
            msg.push_str(", protected");
        } else if let Some(val) = node.public_value() {
            if !val.is_empty() {
                msg.push_str(", ");
                msg.push_str(val);
            }
        }
        let prio = if node.role == A11yRole::Alert {
            SpeechPriority::Assertive
        } else {
            SpeechPriority::Interrupt
        };
        self.enqueue(SpeechKind::Focus, prio, msg);
    }

    /// Immediately stop active speech and clear all pending announcements.
    pub fn stop_now(&mut self) {
        self.active = None;
        self.queue.clear();
    }

    pub fn active_speech(&self) -> Option<&SpeechItem> {
        self.active.as_ref()
    }

    pub fn pending_count(&self) -> usize {
        self.queue.len()
    }

    pub fn pop_next(&mut self) -> Option<SpeechItem> {
        let cur = self.active.take();
        self.active = self.queue.pop_front();
        cur
    }
}

// ============================================================================
// HKUX-06-04: Visual accessibility, magnifier, badges, color filters & motion
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorFilter {
    None,
    Protanopia,
    Deuteranopia,
    Tritanopia,
    Grayscale,
    Inverted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusBadgeKind {
    Ok,
    Warning,
    Error,
    Info,
    Busy,
}

/// Non-color status indicator pairing symbol + short text label so state never relies on hue alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NonColorBadge {
    pub kind: StatusBadgeKind,
    pub symbol: &'static str,
    pub label: &'static str,
}

pub const fn status_badge(kind: StatusBadgeKind) -> NonColorBadge {
    match kind {
        StatusBadgeKind::Ok => NonColorBadge { kind, symbol: "[OK]", label: "Success" },
        StatusBadgeKind::Warning => NonColorBadge { kind, symbol: "[!]", label: "Warning" },
        StatusBadgeKind::Error => NonColorBadge { kind, symbol: "[X]", label: "Error" },
        StatusBadgeKind::Info => NonColorBadge { kind, symbol: "[i]", label: "Info" },
        StatusBadgeKind::Busy => NonColorBadge { kind, symbol: "[~]", label: "Working" },
    }
}

/// Magnifier viewport following focus with explicit exit-key escape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MagnifierViewport {
    pub enabled: bool,
    pub zoom_permille: u16,
    pub view: A11yBounds,
    /// Exit shortcut keycode (e.g. Super+Escape = 0x01) that always disables magnification.
    pub exit_keycode: u32,
}

impl Default for MagnifierViewport {
    fn default() -> Self {
        Self {
            enabled: false,
            zoom_permille: 2000,
            view: A11yBounds::new(0, 0, 640, 400),
            exit_keycode: 0x01,
        }
    }
}

impl MagnifierViewport {
    pub fn set_zoom(&mut self, zoom_permille: u16) {
        self.zoom_permille = zoom_permille.clamp(1000, 4000);
    }

    /// Center viewport on `focus` and clamp inside `(screen_w, screen_h)`.
    pub fn follow_focus(&mut self, focus: A11yBounds, screen_w: i32, screen_h: i32) {
        if !self.enabled || screen_w <= 0 || screen_h <= 0 {
            return;
        }
        let z = self.zoom_permille.clamp(1000, 4000) as i64;
        let vw = (((screen_w as i64) * 1000) / z).clamp(1, screen_w as i64) as i32;
        let vh = (((screen_h as i64) * 1000) / z).clamp(1, screen_h as i64) as i32;
        let (fcx, fcy) = focus.center();
        let x = (fcx - vw / 2).clamp(0, (screen_w - vw).max(0));
        let y = (fcy - vh / 2).clamp(0, (screen_h - vh).max(0));
        self.view = A11yBounds::new(x, y, vw, vh);
    }

    /// Handle exit key press: immediately disables magnifier and resets zoom to 100%.
    pub fn handle_key(&mut self, keycode: u32) -> bool {
        if self.enabled && keycode == self.exit_keycode {
            self.enabled = false;
            self.zoom_permille = 1000;
            true
        } else {
            false
        }
    }
}

/// Visual accessibility preferences (HKUX-06-04).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisualA11y {
    pub high_contrast: bool,
    pub text_scale_permille: u16,
    pub cursor_scale_permille: u16,
    pub color_filter: ColorFilter,
    pub reduced_motion: bool,
    pub disable_transparency: bool,
    pub magnifier: MagnifierViewport,
}

impl Default for VisualA11y {
    fn default() -> Self {
        Self {
            high_contrast: false,
            text_scale_permille: 1000,
            cursor_scale_permille: 1000,
            color_filter: ColorFilter::None,
            reduced_motion: false,
            disable_transparency: false,
            magnifier: MagnifierViewport::default(),
        }
    }
}

impl VisualA11y {
    pub fn set_text_scale(&mut self, permille: u16) {
        self.text_scale_permille = permille.clamp(1000, 2000);
    }

    pub fn set_cursor_scale(&mut self, permille: u16) {
        self.cursor_scale_permille = permille.clamp(1000, 3000);
    }

    /// User reduced-motion preference always takes priority over requested animation.
    pub const fn allows_motion(&self, app_requests_motion: bool) -> bool {
        app_requests_motion && !self.reduced_motion
    }
}

// ============================================================================
// HKUX-06-05 / 06-13: Touch target sizing & configurable gesture engine
// ============================================================================

/// Expand small interactive hit targets to at least `MIN_TOUCH_TARGET_DP` (44x44 dp) around center.
pub const fn ensure_touch_target(bounds: A11yBounds) -> A11yBounds {
    let w = if bounds.width < MIN_TOUCH_TARGET_DP { MIN_TOUCH_TARGET_DP } else { bounds.width };
    let h = if bounds.height < MIN_TOUCH_TARGET_DP { MIN_TOUCH_TARGET_DP } else { bounds.height };
    let dx = (w - bounds.width) / 2;
    let dy = (h - bounds.height) / 2;
    A11yBounds::new(bounds.x.saturating_sub(dx), bounds.y.saturating_sub(dy), w, h)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TouchGesture {
    Tap,
    DoubleTap,
    LongPress,
    SwipeLeft,
    SwipeRight,
    SwipeUp,
    SwipeDown,
    EdgeSwipeLeft,
    EdgeSwipeRight,
    EdgeSwipeBottom,
    PinchIn,
    PinchOut,
    ThreeFingerUp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiAction {
    Back,
    Forward,
    Overview,
    SwitchWorkspacePrev,
    SwitchWorkspaceNext,
    OpenStart,
    ShowQuickSettings,
    ZoomIn,
    ZoomOut,
    Dismiss,
    Custom(u16),
}

/// Resolution of a touch gesture against an active scrollable application surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GestureRoute {
    SystemAction(UiAction),
    PassToAppScroll,
    Unbound,
}

/// Configurable touch gesture mapper with explicit app-scroll conflict separation.
#[derive(Clone, Debug)]
pub struct TouchGestureEngine {
    pub edge_zone_dp: i32,
    bindings: BTreeMap<TouchGesture, UiAction>,
}

impl Default for TouchGestureEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TouchGestureEngine {
    pub fn new() -> Self {
        let mut bindings = BTreeMap::new();
        bindings.insert(TouchGesture::EdgeSwipeLeft, UiAction::Back);
        bindings.insert(TouchGesture::EdgeSwipeRight, UiAction::ShowQuickSettings);
        bindings.insert(TouchGesture::EdgeSwipeBottom, UiAction::Overview);
        bindings.insert(TouchGesture::ThreeFingerUp, UiAction::Overview);
        bindings.insert(TouchGesture::PinchIn, UiAction::ZoomOut);
        bindings.insert(TouchGesture::PinchOut, UiAction::ZoomIn);
        Self { edge_zone_dp: 24, bindings }
    }

    pub fn bind(&mut self, gesture: TouchGesture, action: UiAction) {
        self.bindings.insert(gesture, action);
    }

    pub fn unbind(&mut self, gesture: TouchGesture) -> bool {
        self.bindings.remove(&gesture).is_some()
    }

    /// Route a gesture without stealing scroll from scrollable apps:
    /// inner single-finger swipes pass to app scroll when `app_owns_scroll` is true,
    /// while edge swipes starting within `edge_zone_dp` or multi-finger gestures trigger shell actions.
    pub fn route(
        &self,
        gesture: TouchGesture,
        start_x: i32,
        start_y: i32,
        screen_w: i32,
        screen_h: i32,
        app_owns_scroll: bool,
    ) -> GestureRoute {
        let is_inner_swipe = matches!(
            gesture,
            TouchGesture::SwipeLeft
                | TouchGesture::SwipeRight
                | TouchGesture::SwipeUp
                | TouchGesture::SwipeDown
        );
        if app_owns_scroll && is_inner_swipe {
            return GestureRoute::PassToAppScroll;
        }
        let in_edge = match gesture {
            TouchGesture::EdgeSwipeLeft => start_x <= self.edge_zone_dp,
            TouchGesture::EdgeSwipeRight => start_x >= screen_w.saturating_sub(self.edge_zone_dp),
            TouchGesture::EdgeSwipeBottom => start_y >= screen_h.saturating_sub(self.edge_zone_dp),
            _ => true,
        };
        if !in_edge {
            return if app_owns_scroll {
                GestureRoute::PassToAppScroll
            } else {
                GestureRoute::Unbound
            };
        }
        match self.bindings.get(&gesture).copied() {
            Some(action) => GestureRoute::SystemAction(action),
            None => GestureRoute::Unbound,
        }
    }
}

// ============================================================================
// HKUX-06-06 / 06-14 / 06-15: Responsive breakpoints, legacy fit, OSK & voice
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormFactor {
    /// Compact phone-sized viewport (`< 600` dp wide, e.g. 360x640).
    Phone,
    /// Tablet viewport (`600..1024` dp wide, e.g. 768x1024).
    Tablet,
    /// Standard desktop viewport (`>= 1024` dp wide).
    Desktop,
}

/// Safe letterbox/zoom projection for non-responsive legacy apps on compact viewports
/// (strictly x86_64/desktop layout adaptation — makes no ARM or mobile ABI claims).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LegacyAppFit {
    pub viewport_rect: A11yBounds,
    pub scale_permille: u16,
    pub letterboxed: bool,
}

/// Responsive shell layout computed from viewport dimensions and external display docking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResponsiveLayout {
    pub form_factor: FormFactor,
    pub width_dp: i32,
    pub height_dp: i32,
    pub docked_external_display: bool,
    pub single_column: bool,
    pub bottom_nav_bar: bool,
    pub show_widget_sidebar: bool,
    pub min_target_dp: i32,
}

impl ResponsiveLayout {
    pub fn evaluate(width_dp: i32, height_dp: i32, docked_external_display: bool) -> Self {
        let w = width_dp.max(320);
        let h = height_dp.max(200);
        let form_factor = if docked_external_display && w >= 1024 {
            FormFactor::Desktop
        } else if w < 600 {
            FormFactor::Phone
        } else if w < 1024 {
            FormFactor::Tablet
        } else {
            FormFactor::Desktop
        };
        Self {
            form_factor,
            width_dp: w,
            height_dp: h,
            docked_external_display,
            single_column: form_factor == FormFactor::Phone,
            bottom_nav_bar: form_factor != FormFactor::Desktop,
            show_widget_sidebar: form_factor == FormFactor::Desktop && w >= 1100,
            min_target_dp: if form_factor == FormFactor::Desktop { 32 } else { MIN_TOUCH_TARGET_DP },
        }
    }

    /// Compute aspect-preserving safe letterboxing/zoom for a fixed-size legacy app window.
    pub fn fit_legacy_app(&self, app_w: i32, app_h: i32) -> Option<LegacyAppFit> {
        if app_w <= 0 || app_h <= 0 {
            return None;
        }
        let sw = ((self.width_dp as i64) * 1000) / (app_w as i64);
        let sh = ((self.height_dp as i64) * 1000) / (app_h as i64);
        let scale = sw.min(sh).clamp(250, 2000);
        let out_w = (((app_w as i64) * scale) / 1000).clamp(1, self.width_dp as i64) as i32;
        let out_h = (((app_h as i64) * scale) / 1000).clamp(1, self.height_dp as i64) as i32;
        let x = (self.width_dp - out_w) / 2;
        let y = (self.height_dp - out_h) / 2;
        Some(LegacyAppFit {
            viewport_rect: A11yBounds::new(x, y, out_w, out_h),
            scale_permille: scale as u16,
            letterboxed: out_w < self.width_dp || out_h < self.height_dp,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OskLayout {
    Qwerty,
    Numeric,
    Symbols,
}

/// On-screen virtual keyboard state machine avoiding obscuring focused input fields (HKUX-06-14).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnScreenKeyboard {
    pub visible: bool,
    pub layout: OskLayout,
    pub shift: bool,
    pub caps_lock: bool,
    pub docked_top: bool,
    pub height_dp: i32,
}

impl Default for OnScreenKeyboard {
    fn default() -> Self {
        Self {
            visible: false,
            layout: OskLayout::Qwerty,
            shift: false,
            caps_lock: false,
            docked_top: false,
            height_dp: 220,
        }
    }
}

impl OnScreenKeyboard {
    /// Show OSK for a focused text field, flipping dock edge so it never covers `focus_bounds`.
    pub fn show_for_focus(&mut self, focus_bounds: A11yBounds, screen_h: i32, numeric: bool) {
        self.visible = true;
        self.layout = if numeric { OskLayout::Numeric } else { OskLayout::Qwerty };
        let bottom_top = screen_h.saturating_sub(self.height_dp);
        self.docked_top = focus_bounds.y.saturating_add(focus_bounds.height) > bottom_top;
    }

    pub fn hide(&mut self) {
        self.visible = false;
        self.shift = false;
    }

    pub fn bounds(&self, screen_w: i32, screen_h: i32) -> A11yBounds {
        let h = self.height_dp.min(screen_h / 2).max(120);
        let y = if self.docked_top { 0 } else { screen_h.saturating_sub(h) };
        A11yBounds::new(0, y, screen_w.max(200), h)
    }

    pub fn type_char(&mut self, ch: char) -> char {
        let upper = self.shift ^ self.caps_lock;
        self.shift = false;
        if upper && ch.is_ascii_lowercase() {
            ch.to_ascii_uppercase()
        } else {
            ch
        }
    }
}

/// Separation between plain text dictation and authorized typed command execution (HKUX-06-14).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceMode {
    Dictation,
    Command,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceAuth {
    Unverified,
    Authorized,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VoiceOutcome {
    InsertText(String),
    ExecuteAction(UiAction),
}

/// Voice-ready contract: dictation strictly emits text (never actions); commands require authorization.
pub fn route_voice_input(
    mode: VoiceMode,
    auth: VoiceAuth,
    transcript: &str,
) -> Result<VoiceOutcome, A11yError> {
    let trimmed = transcript.trim();
    if trimmed.is_empty() {
        return Err(A11yError::InvalidRange);
    }
    match mode {
        VoiceMode::Dictation => Ok(VoiceOutcome::InsertText(String::from(trimmed))),
        VoiceMode::Command => {
            if auth != VoiceAuth::Authorized {
                return Err(A11yError::UnauthorizedCommand);
            }
            let lower = trimmed.to_ascii_lowercase();
            let action = match lower.as_str() {
                "back" | "go back" => UiAction::Back,
                "forward" | "go forward" => UiAction::Forward,
                "overview" | "show windows" => UiAction::Overview,
                "start" | "open start" => UiAction::OpenStart,
                "quick settings" => UiAction::ShowQuickSettings,
                "zoom in" => UiAction::ZoomIn,
                "zoom out" => UiAction::ZoomOut,
                "close" | "dismiss" => UiAction::Dismiss,
                _ => return Err(A11yError::NotFound),
            };
            Ok(VoiceOutcome::ExecuteAction(action))
        }
    }
}

// ============================================================================
// HKUX-06-08 / 06-12 / 06-16: Adaptive user modes, per-app overrides & diagnostics
// ============================================================================

/// Explicit UI density/complexity mode selected by the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserComplexityMode {
    Simple,
    Standard,
    Expert,
}

/// Optional explicit audience preference profile (opt-in, never silent).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudiencePreset {
    Default,
    Child,
    Elder,
}

/// Adaptive UI user profile combining explicit complexity mode and audience preferences.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AdaptiveUserMode {
    pub complexity: UserComplexityMode,
    pub audience: AudiencePreset,
    pub confirm_destructive_actions: bool,
    pub show_advanced_menus: bool,
    pub simplified_navigation: bool,
    pub recommended_scale_permille: u16,
    pub min_hit_target_dp: i32,
}

impl AdaptiveUserMode {
    pub const fn for_preset(complexity: UserComplexityMode, audience: AudiencePreset) -> Self {
        let base_scale = match audience {
            AudiencePreset::Elder => 1500,
            AudiencePreset::Child => 1250,
            AudiencePreset::Default => match complexity {
                UserComplexityMode::Simple => 1250,
                UserComplexityMode::Standard | UserComplexityMode::Expert => 1000,
            },
        };
        let min_hit = match audience {
            AudiencePreset::Elder | AudiencePreset::Child => 48,
            AudiencePreset::Default => match complexity {
                UserComplexityMode::Simple => MIN_TOUCH_TARGET_DP,
                UserComplexityMode::Standard => 36,
                UserComplexityMode::Expert => 32,
            },
        };
        Self {
            complexity,
            audience,
            confirm_destructive_actions: !matches!(complexity, UserComplexityMode::Expert)
                || !matches!(audience, AudiencePreset::Default),
            show_advanced_menus: matches!(complexity, UserComplexityMode::Expert)
                && matches!(audience, AudiencePreset::Default),
            simplified_navigation: matches!(complexity, UserComplexityMode::Simple)
                || !matches!(audience, AudiencePreset::Default),
            recommended_scale_permille: base_scale,
            min_hit_target_dp: min_hit,
        }
    }
}

/// Per-application visual preference override (HKUX-06-12).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PerAppVisualOverride {
    pub app_id: String,
    pub scale_permille: Option<u16>,
    pub reduced_motion: Option<bool>,
    pub disable_transparency: Option<bool>,
    pub high_contrast: Option<bool>,
}

/// Effective resolved visual settings for an app after applying user accessibility priority.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectiveAppVisual {
    pub text_scale_permille: u16,
    pub reduced_motion: bool,
    pub disable_transparency: bool,
    pub high_contrast: bool,
}

/// Registry of per-app visual overrides where user accessibility settings ALWAYS take priority.
#[derive(Clone, Debug, Default)]
pub struct PerAppVisualRegistry {
    overrides: BTreeMap<String, PerAppVisualOverride>,
}

impl PerAppVisualRegistry {
    pub fn new() -> Self {
        Self { overrides: BTreeMap::new() }
    }

    pub fn set_override(&mut self, ov: PerAppVisualOverride) {
        self.overrides.insert(ov.app_id.clone(), ov);
    }

    pub fn remove_override(&mut self, app_id: &str) -> bool {
        self.overrides.remove(app_id).is_some()
    }

    /// Resolve effective settings: per-app overrides can tighten accessibility or increase scale,
    /// NEVER weaken user `high_contrast`, `reduced_motion`, `disable_transparency`, or shrink below user scale.
    pub fn resolve(&self, app_id: &str, user: &VisualA11y) -> EffectiveAppVisual {
        let Some(ov) = self.overrides.get(app_id) else {
            return EffectiveAppVisual {
                text_scale_permille: user.text_scale_permille,
                reduced_motion: user.reduced_motion,
                disable_transparency: user.disable_transparency,
                high_contrast: user.high_contrast,
            };
        };
        let app_scale = ov.scale_permille.map_or(user.text_scale_permille, |s| s.clamp(1000, 2000));
        EffectiveAppVisual {
            text_scale_permille: user.text_scale_permille.max(app_scale),
            reduced_motion: user.reduced_motion || ov.reduced_motion.unwrap_or(false),
            disable_transparency: user.disable_transparency || ov.disable_transparency.unwrap_or(false),
            high_contrast: user.high_contrast || ov.high_contrast.unwrap_or(false),
        }
    }
}

/// Diagnostic snapshot and emergency recovery controller for accessibility settings (HKUX-06-16).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct A11yDiagnostics {
    pub high_contrast: bool,
    pub text_scale_permille: u16,
    pub reduced_motion: bool,
    pub magnifier_active: bool,
    pub color_filter: ColorFilter,
    pub sticky_keys_active: bool,
    pub filter_keys_active: bool,
    pub switch_scan_active: bool,
    pub screen_reader_enabled: bool,
    pub tts_provider: TtsProviderStatus,
    pub osk_visible: bool,
    pub emergency_reset_count: u32,
}

impl A11yDiagnostics {
    pub fn capture(
        visual: &VisualA11y,
        kbd: &KeyboardNav,
        sr: &ScreenReaderEngine,
        osk: &OnScreenKeyboard,
        reset_count: u32,
    ) -> Self {
        Self {
            high_contrast: visual.high_contrast,
            text_scale_permille: visual.text_scale_permille,
            reduced_motion: visual.reduced_motion,
            magnifier_active: visual.magnifier.enabled,
            color_filter: visual.color_filter,
            sticky_keys_active: kbd.sticky.enabled,
            filter_keys_active: kbd.filter.enabled,
            switch_scan_active: kbd.scanner.enabled,
            screen_reader_enabled: sr.enabled,
            tts_provider: sr.provider.clone(),
            osk_visible: osk.visible,
            emergency_reset_count: reset_count,
        }
    }

    /// Emergency reset restoring safe, usable defaults without trapping the user in magnification,
    /// stuck sticky/filter keys, inverted filters, or locked modal traps.
    pub fn emergency_reset(
        visual: &mut VisualA11y,
        kbd: &mut KeyboardNav,
        sr: &mut ScreenReaderEngine,
        osk: &mut OnScreenKeyboard,
        tree: &mut A11yTree,
        reset_count: &mut u32,
    ) -> Self {
        *visual = VisualA11y::default();
        kbd.sticky.enabled = false;
        kbd.sticky.clear_all();
        kbd.filter.enabled = false;
        kbd.filter.reset();
        kbd.scanner.enabled = false;
        kbd.scanner.highlight_index = 0;
        sr.stop_now();
        sr.enabled = false;
        osk.hide();
        tree.clear_modal();
        *reset_count = reset_count.saturating_add(1);
        Self::capture(visual, kbd, sr, osk, *reset_count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn hkux_06_01_and_11_a11y_tree_privacy_and_honest_bridges() {
        let mut tree = A11yTree::new();
        let win = A11yNode::new(A11yNodeId(1), A11yRole::Window, "Login".into(), A11yBounds::new(0, 0, 800, 600));
        let mut user = A11yNode::new(A11yNodeId(2), A11yRole::TextInput, "Username".into(), A11yBounds::new(40, 80, 240, 32));
        user.relations.push(A11yRelation::LabelledBy(A11yNodeId(1)));
        let mut pass = A11yNode::new(A11yNodeId(3), A11yRole::PasswordInput, "Password".into(), A11yBounds::new(40, 130, 240, 32));
        pass.set_value(Some("top-secret-123".into()));
        let mut prot = A11yNode::new(A11yNodeId(4), A11yRole::TextInput, "API Token".into(), A11yBounds::new(40, 180, 240, 32));
        prot.state.is_protected = true;
        prot.live = A11yLivePoliteness::Assertive;

        tree.insert_node(win, None).unwrap();
        tree.insert_node(user, Some(A11yNodeId(1))).unwrap();
        tree.insert_node(pass, Some(A11yNodeId(1))).unwrap();
        tree.insert_node(prot, Some(A11yNodeId(1))).unwrap();

        // Password and protected nodes NEVER expose values through getter or events
        assert_eq!(tree.node(A11yNodeId(3)).unwrap().public_value(), None);
        tree.set_node_value(A11yNodeId(3), Some("hunter2".into())).unwrap();
        tree.set_node_value(A11yNodeId(4), Some("tok_live".into())).unwrap();
        tree.set_node_value(A11yNodeId(2), Some("alice".into())).unwrap();
        assert_eq!(tree.node(A11yNodeId(2)).unwrap().public_value(), Some("alice"));
        assert_eq!(tree.node(A11yNodeId(3)).unwrap().public_value(), None);
        assert_eq!(tree.node(A11yNodeId(4)).unwrap().public_value(), None);
        assert_eq!(tree.announce_live_region(A11yNodeId(4), "tok_live".into()), Err(A11yError::ProtectedValueDenied));
        tree.announce_live_region(A11yNodeId(2), "Valid username".into()).unwrap();

        let events = tree.drain_events();
        assert!(events.iter().any(|e| matches!(e, A11yEvent::ValueChanged { node: A11yNodeId(3), public_value: None })));
        assert!(events.iter().any(|e| matches!(e, A11yEvent::ValueChanged { node: A11yNodeId(4), public_value: None })));
        assert!(events.iter().any(|e| matches!(e, A11yEvent::ValueChanged { node: A11yNodeId(2), public_value: Some(v) } if v == "alice")));

        // Honest cross-ABI bridge capability reporting
        assert_eq!(A11yTree::bridge_contract(A11yBridgeKind::NativeHkos).support, BridgeSupportLevel::Full);
        assert_eq!(A11yTree::bridge_contract(A11yBridgeKind::Win32Uia).support, BridgeSupportLevel::Unsupported);
        assert_eq!(A11yTree::bridge_contract(A11yBridgeKind::Win32Msaa).support, BridgeSupportLevel::Unsupported);
        assert_eq!(A11yTree::bridge_contract(A11yBridgeKind::LinuxAtSpi).support, BridgeSupportLevel::Unsupported);
        assert!(A11yTree::bridge_contract(A11yBridgeKind::Win32Uia).respects_protected_mask);
    }

    #[test]
    fn hkux_06_02_keyboard_nav_spatial_sticky_filter_switch_and_modal_escape() {
        let mut tree = A11yTree::new();
        let mut root = A11yNode::new(A11yNodeId(1), A11yRole::Window, "Main".into(), A11yBounds::new(0, 0, 800, 600));
        root.state.focusable = false;
        let mut b1 = A11yNode::new(A11yNodeId(2), A11yRole::Button, "Left".into(), A11yBounds::new(20, 20, 80, 40));
        b1.actions = vec![A11yAction::Invoke];
        let mut b2 = A11yNode::new(A11yNodeId(3), A11yRole::Button, "Right".into(), A11yBounds::new(200, 20, 80, 40));
        b2.actions = vec![A11yAction::Invoke];
        let mut b3 = A11yNode::new(A11yNodeId(4), A11yRole::Button, "Below".into(), A11yBounds::new(20, 140, 80, 40));
        b3.actions = vec![A11yAction::Invoke];
        tree.insert_node(root, None).unwrap();
        tree.insert_node(b1, Some(A11yNodeId(1))).unwrap();
        tree.insert_node(b2, Some(A11yNodeId(1))).unwrap();
        tree.insert_node(b3, Some(A11yNodeId(1))).unwrap();

        let mut nav = KeyboardNav::default();
        assert_eq!(nav.next_tab(&mut tree), Some(A11yNodeId(2)));
        assert_eq!(nav.move_spatial(&mut tree, NavDirection::Right), Some(A11yNodeId(3)));
        assert_eq!(nav.move_spatial(&mut tree, NavDirection::Left), Some(A11yNodeId(2)));
        assert_eq!(nav.move_spatial(&mut tree, NavDirection::Down), Some(A11yNodeId(4)));
        assert_eq!(nav.prev_tab(&mut tree), Some(A11yNodeId(3)));

        // Sticky keys: tap -> latch -> consume clears; double tap -> lock -> persists
        nav.sticky.enabled = true;
        nav.sticky.press_modifier(ModifierKey::Shift);
        assert_eq!(nav.sticky.consume_for_key(), (true, false, false, false));
        assert_eq!(nav.sticky.consume_for_key(), (false, false, false, false));
        nav.sticky.press_modifier(ModifierKey::Ctrl);
        nav.sticky.press_modifier(ModifierKey::Ctrl);
        assert_eq!(nav.sticky.ctrl, StickyModState::Locked);
        assert_eq!(nav.sticky.consume_for_key(), (false, true, false, false));
        assert_eq!(nav.sticky.ctrl, StickyModState::Locked);

        // Filter keys: rejects too-short tap and bounce within bounce_ms
        nav.filter.enabled = true;
        nav.filter.accept_hold_ms = 50;
        nav.filter.bounce_ms = 150;
        assert!(!nav.filter.accept_key(30, 100, 20));
        assert!(nav.filter.accept_key(30, 200, 60));
        assert!(!nav.filter.accept_key(30, 300, 60)); // bounce
        assert!(nav.filter.accept_key(30, 400, 60));

        // Switch scanning steps and activates Invoke action
        nav.scanner.enabled = true;
        nav.scanner.mode = SwitchScanMode::Auto { step_interval_ms: 500 };
        let scanned = nav.step_switch_scan(&mut tree, 500, false).unwrap();
        assert_eq!(nav.activate_scanned(&mut tree), Ok(scanned));

        // Modal traps tab order until escape_modal restores outside focus
        let mut dlg = A11yNode::new(A11yNodeId(10), A11yRole::Dialog, "Confirm".into(), A11yBounds::new(100, 100, 300, 200));
        dlg.state.modal = true;
        dlg.state.focusable = false;
        dlg.actions = vec![A11yAction::Dismiss];
        let ok_btn = A11yNode::new(A11yNodeId(11), A11yRole::Button, "OK".into(), A11yBounds::new(120, 220, 80, 36));
        tree.insert_node(dlg, Some(A11yNodeId(1))).unwrap();
        tree.insert_node(ok_btn, Some(A11yNodeId(10))).unwrap();
        assert_eq!(tree.tab_order_nodes(), vec![A11yNodeId(11)]);
        let escaped = nav.escape_modal(&mut tree);
        assert_eq!(escaped, Some(A11yNodeId(2)));
        assert_eq!(tree.active_modal(), None);
    }

    #[test]
    fn hkux_06_03_and_04_screen_reader_and_visual_a11y() {
        let mut sr = ScreenReaderEngine::new();
        assert!(matches!(sr.provider, TtsProviderStatus::Unavailable { .. }));
        sr.enabled = true;
        sr.set_voice_params("fr-FR", 1400, 90);
        let mut pwd = A11yNode::new(A11yNodeId(1), A11yRole::PasswordInput, "Passphrase".into(), A11yBounds::new(0, 0, 200, 32));
        pwd.set_value(Some("secret_pw".into()));
        sr.announce_node(&pwd);
        let spoken = sr.active_speech().unwrap();
        assert_eq!(spoken.locale, "fr-FR");
        assert_eq!(spoken.rate_permille, 1400);
        assert_eq!(spoken.volume_pct, 90);
        assert!(!spoken.text.contains("secret_pw"));
        assert!(spoken.text.contains("protected"));

        sr.enqueue(SpeechKind::Progress, SpeechPriority::Polite, "50 percent".into());
        assert_eq!(sr.pending_count(), 1);
        sr.stop_now();
        assert!(sr.active_speech().is_none());
        assert_eq!(sr.pending_count(), 0);

        let mut vis = VisualA11y::default();
        vis.set_text_scale(2500);
        assert_eq!(vis.text_scale_permille, 2000);
        vis.set_cursor_scale(2000);
        assert_eq!(vis.cursor_scale_permille, 2000);
        vis.reduced_motion = true;
        assert!(!vis.allows_motion(true));
        vis.magnifier.enabled = true;
        vis.magnifier.set_zoom(2000);
        vis.magnifier.follow_focus(A11yBounds::new(1100, 700, 100, 40), 1280, 800);
        assert_eq!(vis.magnifier.view, A11yBounds::new(640, 400, 640, 400));
        assert!(vis.magnifier.handle_key(vis.magnifier.exit_keycode));
        assert!(!vis.magnifier.enabled);
        assert_eq!(status_badge(StatusBadgeKind::Error).symbol, "[X]");
    }

    #[test]
    fn hkux_06_05_06_13_14_15_touch_gestures_responsive_osk_and_voice() {
        // Touch target expansion guarantees >= 44x44 dp
        let small = A11yBounds::new(100, 100, 20, 24);
        let expanded = ensure_touch_target(small);
        assert!(expanded.width >= MIN_TOUCH_TARGET_DP && expanded.height >= MIN_TOUCH_TARGET_DP);
        assert_eq!(expanded.center(), small.center());

        // Gesture routing separates inner app scroll from edge shell gestures
        let mut ge = TouchGestureEngine::new();
        ge.bind(TouchGesture::SwipeLeft, UiAction::Forward);
        assert_eq!(ge.route(TouchGesture::SwipeLeft, 200, 300, 360, 640, true), GestureRoute::PassToAppScroll);
        assert_eq!(ge.route(TouchGesture::SwipeLeft, 200, 300, 360, 640, false), GestureRoute::SystemAction(UiAction::Forward));
        assert_eq!(ge.route(TouchGesture::EdgeSwipeLeft, 10, 300, 360, 640, true), GestureRoute::SystemAction(UiAction::Back));
        assert_eq!(ge.route(TouchGesture::EdgeSwipeLeft, 100, 300, 360, 640, true), GestureRoute::PassToAppScroll);

        // Phone (360x640), Tablet (768x1024), External Docked Desktop breakpoints + legacy letterbox fit
        let phone = ResponsiveLayout::evaluate(360, 640, false);
        assert_eq!(phone.form_factor, FormFactor::Phone);
        assert!(phone.single_column && phone.bottom_nav_bar && !phone.show_widget_sidebar);
        let tablet = ResponsiveLayout::evaluate(768, 1024, false);
        assert_eq!(tablet.form_factor, FormFactor::Tablet);
        assert!(!tablet.single_column && tablet.bottom_nav_bar);
        let docked = ResponsiveLayout::evaluate(1920, 1080, true);
        assert_eq!(docked.form_factor, FormFactor::Desktop);
        assert!(docked.show_widget_sidebar);

        let fit = phone.fit_legacy_app(800, 600).unwrap();
        assert!(fit.letterboxed);
        assert_eq!(fit.viewport_rect.width, 360);
        assert_eq!(fit.viewport_rect.height, 270);

        // OSK flips to top when focused field is near bottom
        let mut osk = OnScreenKeyboard::default();
        osk.show_for_focus(A11yBounds::new(20, 560, 300, 40), 640, false);
        assert!(osk.visible && osk.docked_top);
        assert_eq!(osk.bounds(360, 640).y, 0);
        osk.shift = true;
        assert_eq!(osk.type_char('a'), 'A');
        assert_eq!(osk.type_char('a'), 'a');

        // Voice contract: dictation never executes commands; commands require authorization
        assert_eq!(
            route_voice_input(VoiceMode::Dictation, VoiceAuth::Unverified, "open start"),
            Ok(VoiceOutcome::InsertText("open start".into()))
        );
        assert_eq!(
            route_voice_input(VoiceMode::Command, VoiceAuth::Unverified, "open start"),
            Err(A11yError::UnauthorizedCommand)
        );
        assert_eq!(
            route_voice_input(VoiceMode::Command, VoiceAuth::Authorized, "open start"),
            Ok(VoiceOutcome::ExecuteAction(UiAction::OpenStart))
        );
    }

    #[test]
    fn hkux_06_08_12_16_adaptive_modes_per_app_priority_and_emergency_reset() {
        let elder = AdaptiveUserMode::for_preset(UserComplexityMode::Simple, AudiencePreset::Elder);
        assert_eq!(elder.recommended_scale_permille, 1500);
        assert!(elder.confirm_destructive_actions && elder.simplified_navigation);
        let expert = AdaptiveUserMode::for_preset(UserComplexityMode::Expert, AudiencePreset::Default);
        assert!(expert.show_advanced_menus && !expert.confirm_destructive_actions);

        // Per-app override CANNOT weaken user high-contrast, reduced-motion, or scale
        let mut reg = PerAppVisualRegistry::new();
        reg.set_override(PerAppVisualOverride {
            app_id: "legacy-game".into(),
            scale_permille: Some(1000),
            reduced_motion: Some(false),
            disable_transparency: Some(false),
            high_contrast: Some(false),
        });
        let user = VisualA11y {
            high_contrast: true,
            text_scale_permille: 1500,
            reduced_motion: true,
            disable_transparency: true,
            ..VisualA11y::default()
        };
        let eff = reg.resolve("legacy-game", &user);
        assert_eq!(eff.text_scale_permille, 1500);
        assert!(eff.high_contrast && eff.reduced_motion && eff.disable_transparency);

        // Emergency reset recovers from magnifier + color filter + sticky/filter + modal trap
        let mut vis = user;
        vis.magnifier.enabled = true;
        vis.color_filter = ColorFilter::Inverted;
        let mut kbd = KeyboardNav::default();
        kbd.sticky.enabled = true;
        kbd.sticky.press_modifier(ModifierKey::Ctrl);
        kbd.filter.enabled = true;
        kbd.scanner.enabled = true;
        let mut sr = ScreenReaderEngine::new();
        sr.enabled = true;
        sr.enqueue(SpeechKind::Alert, SpeechPriority::Assertive, "busy".into());
        let mut osk = OnScreenKeyboard::default();
        osk.visible = true;
        let mut tree = A11yTree::new();
        let mut modal = A11yNode::new(A11yNodeId(1), A11yRole::Dialog, "Stuck".into(), A11yBounds::new(0, 0, 200, 200));
        modal.state.modal = true;
        tree.insert_node(modal, None).unwrap();

        let mut resets = 0u32;
        let diag = A11yDiagnostics::emergency_reset(&mut vis, &mut kbd, &mut sr, &mut osk, &mut tree, &mut resets);
        assert_eq!(diag.emergency_reset_count, 1);
        assert!(!diag.magnifier_active && diag.color_filter == ColorFilter::None);
        assert!(!diag.sticky_keys_active && !diag.filter_keys_active && !diag.switch_scan_active);
        assert!(!diag.screen_reader_enabled && !diag.osk_visible);
        assert_eq!(tree.active_modal(), None);
    }

    #[test]
    fn hkux_06_14_voice_dictation_vs_command_execution_split() {
        // Dictation NEVER executes commands even when transcript matches a command verb
        for auth in [VoiceAuth::Unverified, VoiceAuth::Authorized] {
            for phrase in ["close", "open start", "zoom in", "quick settings"] {
                assert_eq!(
                    route_voice_input(VoiceMode::Dictation, auth, phrase),
                    Ok(VoiceOutcome::InsertText(String::from(phrase)))
                );
            }
        }
        // Command mode strictly requires Authorized auth
        assert_eq!(
            route_voice_input(VoiceMode::Command, VoiceAuth::Unverified, "open start"),
            Err(A11yError::UnauthorizedCommand)
        );
        assert_eq!(
            route_voice_input(VoiceMode::Command, VoiceAuth::Authorized, "open start"),
            Ok(VoiceOutcome::ExecuteAction(UiAction::OpenStart))
        );
        assert_eq!(
            route_voice_input(VoiceMode::Command, VoiceAuth::Authorized, "close"),
            Ok(VoiceOutcome::ExecuteAction(UiAction::Dismiss))
        );
        assert_eq!(
            route_voice_input(VoiceMode::Command, VoiceAuth::Authorized, "unknown verb"),
            Err(A11yError::NotFound)
        );
        assert_eq!(
            route_voice_input(VoiceMode::Dictation, VoiceAuth::Authorized, "   "),
            Err(A11yError::InvalidRange)
        );
    }

    #[test]
    fn hkux_06_12_per_app_override_respects_user_a11y_priority() {
        let mut reg = PerAppVisualRegistry::new();
        reg.set_override(PerAppVisualOverride {
            app_id: String::from("terminal"),
            scale_permille: Some(1500),
            reduced_motion: Some(true),
            disable_transparency: Some(true),
            high_contrast: Some(true),
        });
        // Default user -> per-app override can tighten a11y & boost scale
        let default_user = VisualA11y::default();
        let eff_term = reg.resolve("terminal", &default_user);
        assert_eq!(eff_term.text_scale_permille, 1500);
        assert!(eff_term.high_contrast && eff_term.reduced_motion && eff_term.disable_transparency);

        // Removing override restores user baseline
        assert!(reg.remove_override("terminal"));
        let eff_after = reg.resolve("terminal", &default_user);
        assert_eq!(eff_after.text_scale_permille, 1000);
        assert!(!eff_after.high_contrast && !eff_after.reduced_motion);
    }
}
