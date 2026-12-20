// Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
//! Retained UI layout primitives (`#![no_std]` + `alloc`, integer-only).
//! Supports responsive Flex, Grid, Dock, Stack, and Scroll containers,
//! Min/Max/Preferred constraints, clip-rect intersection, DPI scaling
//! (`scale_permille` with integer pixel alignment), hit-testing, and
//! keyboard focus/tab-order routing.

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

/// Default DPI scale (100% = 1000 permille).
pub const SCALE_100: u32 = 1000;
/// 125% DPI scale.
pub const SCALE_125: u32 = 1250;
/// 150% DPI scale.
pub const SCALE_150: u32 = 1500;
/// 200% DPI scale (HiDPI / 4K).
pub const SCALE_200: u32 = 2000;

/// Scale a logical coordinate/length (`dp`) into aligned physical pixels (`px`)
/// using integer half-up rounding.
pub fn dp_to_px(dp: i32, scale_permille: u32) -> i32 {
    let s = scale_permille.max(250) as i64;
    let v = dp as i64;
    let scaled = if v >= 0 {
        (v.saturating_mul(s).saturating_add(500)) / 1000
    } else {
        -(((-v).saturating_mul(s).saturating_add(500)) / 1000)
    };
    scaled.clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

/// Convert a physical pixel value back to logical `dp` with integer half-up rounding.
pub fn px_to_dp(px: i32, scale_permille: u32) -> i32 {
    let s = scale_permille.max(250) as i64;
    let v = px as i64;
    let half = s / 2;
    let res = if v >= 0 {
        (v.saturating_mul(1000).saturating_add(half)) / s
    } else {
        -(((-v).saturating_mul(1000).saturating_add(half)) / s)
    };
    res.clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Size {
    pub width: i32,
    pub height: i32,
}

impl Size {
    pub const ZERO: Self = Self { width: 0, height: 0 };

    pub const fn new(width: i32, height: i32) -> Self {
        Self {
            width: if width < 0 { 0 } else { width },
            height: if height < 0 { 0 } else { height },
        }
    }

    pub fn scale(self, scale_permille: u32) -> Self {
        Self::new(
            dp_to_px(self.width, scale_permille),
            dp_to_px(self.height, scale_permille),
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edges {
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub left: i32,
}

impl Edges {
    pub const ZERO: Self = Self { top: 0, right: 0, bottom: 0, left: 0 };

    pub const fn all(v: i32) -> Self {
        let v = if v < 0 { 0 } else { v };
        Self { top: v, right: v, bottom: v, left: v }
    }

    pub const fn symmetric(horizontal: i32, vertical: i32) -> Self {
        let h = if horizontal < 0 { 0 } else { horizontal };
        let v = if vertical < 0 { 0 } else { vertical };
        Self { top: v, right: h, bottom: v, left: h }
    }

    pub const fn new(top: i32, right: i32, bottom: i32, left: i32) -> Self {
        Self {
            top: if top < 0 { 0 } else { top },
            right: if right < 0 { 0 } else { right },
            bottom: if bottom < 0 { 0 } else { bottom },
            left: if left < 0 { 0 } else { left },
        }
    }

    pub const fn horizontal(self) -> i32 {
        self.left.saturating_add(self.right)
    }

    pub const fn vertical(self) -> i32 {
        self.top.saturating_add(self.bottom)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const EMPTY: Self = Self { x: 0, y: 0, width: 0, height: 0 };

    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width: if width < 0 { 0 } else { width },
            height: if height < 0 { 0 } else { height },
        }
    }

    pub const fn right(self) -> i32 {
        self.x.saturating_add(self.width)
    }

    pub const fn bottom(self) -> i32 {
        self.y.saturating_add(self.height)
    }

    pub const fn is_empty(self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    pub const fn size(self) -> Size {
        Size::new(self.width, self.height)
    }

    pub const fn origin(self) -> Point {
        Point::new(self.x, self.y)
    }

    pub const fn center(self) -> Point {
        Point::new(self.x.saturating_add(self.width / 2), self.y.saturating_add(self.height / 2))
    }

    pub const fn contains(self, p: Point) -> bool {
        !self.is_empty()
            && p.x >= self.x
            && p.x < self.right()
            && p.y >= self.y
            && p.y < self.bottom()
    }

    pub fn intersect(self, other: Rect) -> Rect {
        if self.is_empty() || other.is_empty() {
            return Rect::EMPTY;
        }
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = self.right().min(other.right());
        let y1 = self.bottom().min(other.bottom());
        if x1 <= x0 || y1 <= y0 {
            Rect::EMPTY
        } else {
            Rect::new(x0, y0, x1 - x0, y1 - y0)
        }
    }

    pub fn intersects(self, other: Rect) -> bool {
        !self.intersect(other).is_empty()
    }

    pub fn contains_rect(self, inner: Rect) -> bool {
        if inner.is_empty() {
            return true;
        }
        !self.is_empty()
            && inner.x >= self.x
            && inner.y >= self.y
            && inner.right() <= self.right()
            && inner.bottom() <= self.bottom()
    }

    pub fn inset(self, e: Edges) -> Rect {
        Rect::new(
            self.x.saturating_add(e.left),
            self.y.saturating_add(e.top),
            self.width.saturating_sub(e.horizontal()).max(0),
            self.height.saturating_sub(e.vertical()).max(0),
        )
    }

    /// Scale logical rect into integer-aligned physical pixels preserving edge continuity.
    pub fn scale(self, scale_permille: u32) -> Rect {
        let x0 = dp_to_px(self.x, scale_permille);
        let y0 = dp_to_px(self.y, scale_permille);
        let x1 = dp_to_px(self.right(), scale_permille);
        let y1 = dp_to_px(self.bottom(), scale_permille);
        Rect::new(x0, y0, (x1 - x0).max(0), (y1 - y0).max(0))
    }
}

/// Measuring constraints (`Min`, `Max`, and optional `Preferred` logical size).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Constraints {
    pub min: Size,
    pub max: Size,
    pub preferred: Option<Size>,
}

impl Default for Constraints {
    fn default() -> Self {
        Self::UNBOUNDED
    }
}

impl Constraints {
    pub const UNBOUNDED: Self = Self {
        min: Size::ZERO,
        max: Size { width: i32::MAX / 4, height: i32::MAX / 4 },
        preferred: None,
    };

    pub const fn loose(max: Size) -> Self {
        Self { min: Size::ZERO, max, preferred: None }
    }

    pub const fn tight(size: Size) -> Self {
        Self { min: size, max: size, preferred: Some(size) }
    }

    pub const fn new(min: Size, max: Size, preferred: Option<Size>) -> Self {
        Self { min, max, preferred }
    }

    pub fn clamp(self, s: Size) -> Size {
        let max_w = self.max.width.max(self.min.width);
        let max_h = self.max.height.max(self.min.height);
        Size::new(
            s.width.clamp(self.min.width, max_w),
            s.height.clamp(self.min.height, max_h),
        )
    }

    pub fn intersect(self, parent: Constraints) -> Constraints {
        let min_w = self.min.width.max(parent.min.width);
        let min_h = self.min.height.max(parent.min.height);
        let max_w = self.max.width.min(parent.max.width).max(min_w);
        let max_h = self.max.height.min(parent.max.height).max(min_h);
        Constraints {
            min: Size::new(min_w, min_h),
            max: Size::new(max_w, max_h),
            preferred: self.preferred.or(parent.preferred),
        }
    }

    pub fn deflate(self, e: Edges) -> Constraints {
        let h = e.horizontal();
        let v = e.vertical();
        let min_w = self.min.width.saturating_sub(h).max(0);
        let min_h = self.min.height.saturating_sub(v).max(0);
        let max_w = self.max.width.saturating_sub(h).max(min_w);
        let max_h = self.max.height.saturating_sub(v).max(min_h);
        Constraints {
            min: Size::new(min_w, min_h),
            max: Size::new(max_w, max_h),
            preferred: self.preferred.map(|p| Size::new(p.width.saturating_sub(h), p.height.saturating_sub(v))),
        }
    }
}

/// Handle identifying a node inside a [`LayoutTree`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlexDirection {
    Row,
    Column,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Justify {
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlexSpec {
    pub direction: FlexDirection,
    pub wrap: bool,
    pub gap: i32,
    pub cross_gap: i32,
    pub justify: Justify,
    pub align: Align,
}

impl Default for FlexSpec {
    fn default() -> Self {
        Self::row(0)
    }
}

impl FlexSpec {
    pub const fn row(gap: i32) -> Self {
        Self {
            direction: FlexDirection::Row,
            wrap: false,
            gap,
            cross_gap: gap,
            justify: Justify::Start,
            align: Align::Stretch,
        }
    }

    pub const fn column(gap: i32) -> Self {
        Self {
            direction: FlexDirection::Column,
            wrap: false,
            gap,
            cross_gap: gap,
            justify: Justify::Start,
            align: Align::Stretch,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FlexItem {
    pub grow: u16,
    pub shrink: u16,
    pub basis: Option<i32>,
    pub align_self: Option<Align>,
}

impl FlexItem {
    pub const fn fixed() -> Self {
        Self { grow: 0, shrink: 0, basis: None, align_self: None }
    }

    pub const fn flexible(grow: u16, shrink: u16) -> Self {
        Self { grow, shrink, basis: None, align_self: None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Track {
    Fixed(i32),
    Fr(u16),
    Auto,
    MinMax { min: i32, max: i32 },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GridSpec {
    pub columns: Vec<Track>,
    pub rows: Vec<Track>,
    pub col_gap: i32,
    pub row_gap: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridItem {
    pub col: Option<usize>,
    pub row: Option<usize>,
    pub col_span: usize,
    pub row_span: usize,
}

impl Default for GridItem {
    fn default() -> Self {
        Self { col: None, row: None, col_span: 1, row_span: 1 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DockSpec {
    pub gap: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DockEdge {
    Top,
    Bottom,
    Left,
    Right,
    #[default]
    Fill,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StackSpec {
    pub align_x: Align,
    pub align_y: Align,
}

impl Default for StackSpec {
    fn default() -> Self {
        Self { align_x: Align::Stretch, align_y: Align::Stretch }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScrollSpec {
    pub horizontal: bool,
    pub vertical: bool,
    pub offset: Point,
    pub content_size: Size,
}

impl ScrollSpec {
    pub const fn vertical() -> Self {
        Self { horizontal: false, vertical: true, offset: Point::new(0, 0), content_size: Size::ZERO }
    }

    pub const fn both() -> Self {
        Self { horizontal: true, vertical: true, offset: Point::new(0, 0), content_size: Size::ZERO }
    }

    pub fn max_offset(&self, viewport: Size) -> Point {
        Point::new(
            if self.horizontal { (self.content_size.width - viewport.width).max(0) } else { 0 },
            if self.vertical { (self.content_size.height - viewport.height).max(0) } else { 0 },
        )
    }

    pub fn clamp_offset(&mut self, viewport: Size) {
        let max = self.max_offset(viewport);
        self.offset.x = self.offset.x.clamp(0, max.x);
        self.offset.y = self.offset.y.clamp(0, max.y);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutKind {
    Leaf(Size),
    Flex(FlexSpec),
    Grid(GridSpec),
    Dock(DockSpec),
    Stack(StackSpec),
    Scroll(ScrollSpec),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutNode {
    pub id: NodeId,
    pub tag: u32,
    pub kind: LayoutKind,
    pub padding: Edges,
    pub margin: Edges,
    pub constraints: Constraints,
    pub flex_item: FlexItem,
    pub grid_item: GridItem,
    pub dock_edge: DockEdge,
    pub z_index: i16,
    pub stack_offset: Point,
    pub visible: bool,
    pub interactive: bool,
    pub focusable: bool,
    pub tab_index: i32,
    pub children: Vec<NodeId>,
    pub measured: Size,
    pub rect: Rect,
    pub clip_rect: Rect,
    pub physical_rect: Rect,
    pub physical_clip: Rect,
}

impl LayoutNode {
    pub fn new(id: NodeId, kind: LayoutKind) -> Self {
        Self {
            id,
            tag: 0,
            kind,
            padding: Edges::ZERO,
            margin: Edges::ZERO,
            constraints: Constraints::UNBOUNDED,
            flex_item: FlexItem::default(),
            grid_item: GridItem::default(),
            dock_edge: DockEdge::Fill,
            z_index: 0,
            stack_offset: Point::new(0, 0),
            visible: true,
            interactive: true,
            focusable: false,
            tab_index: 0,
            children: Vec::new(),
            measured: Size::ZERO,
            rect: Rect::EMPTY,
            clip_rect: Rect::EMPTY,
            physical_rect: Rect::EMPTY,
            physical_clip: Rect::EMPTY,
        }
    }
}

/// Retained UI layout tree with measure/arrange/clip/DPI/hit-test/focus routing.
#[derive(Clone, Debug, Default)]
pub struct LayoutTree {
    nodes: Vec<LayoutNode>,
    scale_permille: u32,
}

impl LayoutTree {
    pub fn new() -> Self {
        Self { nodes: Vec::new(), scale_permille: SCALE_100 }
    }

    pub fn scale_permille(&self) -> u32 {
        self.scale_permille
    }

    pub fn add_node(&mut self, kind: LayoutKind) -> NodeId {
        let id = NodeId(self.nodes.len() as u32);
        self.nodes.push(LayoutNode::new(id, kind));
        id
    }

    pub fn add_leaf(&mut self, size: Size) -> NodeId {
        self.add_node(LayoutKind::Leaf(size))
    }

    pub fn add_child(&mut self, parent: NodeId, child: NodeId) -> bool {
        let pi = parent.0 as usize;
        let ci = child.0 as usize;
        if pi >= self.nodes.len() || ci >= self.nodes.len() || parent == child {
            return false;
        }
        if !self.nodes[pi].children.contains(&child) {
            self.nodes[pi].children.push(child);
        }
        true
    }

    pub fn remove_child(&mut self, parent: NodeId, child: NodeId) -> bool {
        let Some(node) = self.nodes.get_mut(parent.0 as usize) else { return false; };
        if let Some(pos) = node.children.iter().position(|&c| c == child) {
            node.children.remove(pos);
            true
        } else {
            false
        }
    }

    pub fn node(&self, id: NodeId) -> Option<&LayoutNode> {
        self.nodes.get(id.0 as usize)
    }

    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut LayoutNode> {
        self.nodes.get_mut(id.0 as usize)
    }

    /// Update a Scroll container's offset (clamped against its viewport & content bounds).
    pub fn set_scroll_offset(&mut self, id: NodeId, x: i32, y: i32) -> Option<Point> {
        let node = self.nodes.get_mut(id.0 as usize)?;
        let viewport = node.rect.inset(node.padding).size();
        if let LayoutKind::Scroll(ref mut s) = node.kind {
            s.offset = Point::new(x, y);
            s.clamp_offset(viewport);
            Some(s.offset)
        } else {
            None
        }
    }

    pub fn scroll_by(&mut self, id: NodeId, dx: i32, dy: i32) -> Option<Point> {
        let (ox, oy) = match self.nodes.get(id.0 as usize)?.kind {
            LayoutKind::Scroll(s) => (s.offset.x, s.offset.y),
            _ => return None,
        };
        self.set_scroll_offset(id, ox.saturating_add(dx), oy.saturating_add(dy))
    }

    /// Run a complete measure -> arrange -> clip -> DPI scaling pass.
    pub fn layout(&mut self, root: NodeId, viewport_logical: Rect, scale_permille: u32) {
        self.scale_permille = scale_permille.max(250);
        if (root.0 as usize) >= self.nodes.len() {
            return;
        }
        let root_constraints = Constraints::tight(viewport_logical.size());
        self.measure_node(root, root_constraints);
        self.arrange_node(root, viewport_logical, viewport_logical);
    }

    fn visible_children(&self, id: NodeId) -> Vec<NodeId> {
        self.nodes[id.0 as usize]
            .children
            .iter()
            .copied()
            .filter(|&c| self.nodes.get(c.0 as usize).map_or(false, |n| n.visible))
            .collect()
    }

    fn measure_node(&mut self, id: NodeId, incoming: Constraints) -> Size {
        let idx = id.0 as usize;
        if !self.nodes[idx].visible {
            self.nodes[idx].measured = Size::ZERO;
            return Size::ZERO;
        }
        let padding = self.nodes[idx].padding;
        let own_c = self.nodes[idx].constraints;
        let eff = own_c.intersect(incoming);
        let inner_c = eff.deflate(padding);
        let kind = self.nodes[idx].kind.clone();
        let children = self.visible_children(id);

        let content_size = match kind {
            LayoutKind::Leaf(intrinsic) => {
                let pref = own_c.preferred.unwrap_or(intrinsic);
                inner_c.clamp(pref)
            }
            LayoutKind::Flex(spec) => self.measure_flex(&children, spec, inner_c),
            LayoutKind::Grid(spec) => self.measure_grid(&children, &spec, inner_c),
            LayoutKind::Dock(spec) => self.measure_dock(&children, spec, inner_c),
            LayoutKind::Stack(_) => {
                let mut w = 0i32;
                let mut h = 0i32;
                for &cid in &children {
                    let m = self.nodes[cid.0 as usize].margin;
                    let cs = self.measure_node(cid, Constraints::loose(inner_c.max).deflate(m));
                    w = w.max(cs.width.saturating_add(m.horizontal()));
                    h = h.max(cs.height.saturating_add(m.vertical()));
                }
                Size::new(w, h)
            }
            LayoutKind::Scroll(spec) => {
                let child_max = Size::new(
                    if spec.horizontal { Constraints::UNBOUNDED.max.width } else { inner_c.max.width },
                    if spec.vertical { Constraints::UNBOUNDED.max.height } else { inner_c.max.height },
                );
                let mut cw = 0i32;
                let mut ch = 0i32;
                for &cid in &children {
                    let m = self.nodes[cid.0 as usize].margin;
                    let cs = self.measure_node(cid, Constraints::loose(child_max).deflate(m));
                    cw = cw.max(cs.width.saturating_add(m.horizontal()));
                    ch = ch.saturating_add(cs.height.saturating_add(m.vertical()));
                }
                if let LayoutKind::Scroll(ref mut s) = self.nodes[idx].kind {
                    s.content_size = Size::new(cw, ch);
                }
                Size::new(cw.min(inner_c.max.width), ch.min(inner_c.max.height))
            }
        };

        let raw = Size::new(
            content_size.width.saturating_add(padding.horizontal()),
            content_size.height.saturating_add(padding.vertical()),
        );
        let final_size = eff.clamp(own_c.preferred.map_or(raw, |p| Size::new(p.width.max(raw.width).min(eff.max.width), p.height.max(raw.height).min(eff.max.height))));
        self.nodes[idx].measured = final_size;
        final_size
    }

    fn measure_flex(&mut self, children: &[NodeId], spec: FlexSpec, inner_c: Constraints) -> Size {
        let is_row = spec.direction == FlexDirection::Row;
        let max_main = if is_row { inner_c.max.width } else { inner_c.max.height };
        let gap = spec.gap.max(0);
        let cross_gap = spec.cross_gap.max(0);

        let mut total_main = 0i32;
        let mut total_cross = 0i32;
        let mut line_main = 0i32;
        let mut line_cross = 0i32;
        let mut line_count = 0usize;

        for &cid in children {
            let m = self.nodes[cid.0 as usize].margin;
            let basis = self.nodes[cid.0 as usize].flex_item.basis;
            let mut child_c = Constraints::loose(inner_c.max).deflate(m);
            if let Some(b) = basis {
                let b = b.max(0);
                if is_row {
                    child_c.preferred = Some(Size::new(b, child_c.preferred.map_or(0, |p| p.height)));
                } else {
                    child_c.preferred = Some(Size::new(child_c.preferred.map_or(0, |p| p.width), b));
                }
            }
            let cs = self.measure_node(cid, child_c);
            let outer_main = if is_row { cs.width + m.horizontal() } else { cs.height + m.vertical() };
            let outer_cross = if is_row { cs.height + m.vertical() } else { cs.width + m.horizontal() };

            let needed = if line_count == 0 { outer_main } else { line_main + gap + outer_main };
            if spec.wrap && line_count > 0 && needed > max_main {
                total_main = total_main.max(line_main);
                total_cross = total_cross.saturating_add(line_cross).saturating_add(cross_gap);
                line_main = outer_main;
                line_cross = outer_cross;
                line_count = 1;
            } else {
                line_main = needed;
                line_cross = line_cross.max(outer_cross);
                line_count += 1;
            }
        }
        total_main = total_main.max(line_main);
        total_cross = total_cross.saturating_add(line_cross);

        if is_row {
            Size::new(total_main.min(inner_c.max.width), total_cross.min(inner_c.max.height))
        } else {
            Size::new(total_cross.min(inner_c.max.width), total_main.min(inner_c.max.height))
        }
    }

    fn resolve_tracks(tracks: &[Track], auto_sizes: &[i32], available: i32, gap: i32) -> Vec<i32> {
        let count = tracks.len();
        if count == 0 {
            return Vec::new();
        }
        let total_gaps = gap.max(0).saturating_mul((count as i32).saturating_sub(1));
        let budget = available.saturating_sub(total_gaps).max(0);
        let mut sizes = vec![0i32; count];
        let mut fr_total = 0i64;

        for (i, &t) in tracks.iter().enumerate() {
            let auto_sz = auto_sizes.get(i).copied().unwrap_or(0).max(0);
            match t {
                Track::Fixed(v) => sizes[i] = v.max(0),
                Track::Auto => sizes[i] = auto_sz,
                Track::MinMax { min, max } => {
                    let lo = min.max(0);
                    let hi = max.max(lo);
                    sizes[i] = auto_sz.clamp(lo, hi);
                }
                Track::Fr(w) => {
                    sizes[i] = 0;
                    fr_total += (w.max(1)) as i64;
                }
            }
        }

        let used: i32 = sizes.iter().copied().fold(0, i32::saturating_add);
        let free = budget.saturating_sub(used).max(0);

        if fr_total > 0 && free > 0 {
            let mut distributed = 0i32;
            let mut last_fr = None;
            for (i, &t) in tracks.iter().enumerate() {
                if let Track::Fr(w) = t {
                    let share = ((free as i64 * (w.max(1) as i64)) / fr_total) as i32;
                    sizes[i] = share;
                    distributed += share;
                    last_fr = Some(i);
                }
            }
            if let Some(last) = last_fr {
                sizes[last] += free - distributed;
            }
        } else if free > 0 {
            // Expand MinMax tracks up to their max if space remains.
            let mut rem = free;
            let expandable: Vec<usize> = tracks
                .iter()
                .enumerate()
                .filter_map(|(i, &t)| match t {
                    Track::MinMax { max, .. } if max > sizes[i] => Some(i),
                    _ => None,
                })
                .collect();
            if !expandable.is_empty() {
                let per = rem / (expandable.len() as i32);
                for &i in &expandable {
                    if let Track::MinMax { max, .. } = tracks[i] {
                        let add = per.min(max - sizes[i]).min(rem);
                        sizes[i] += add;
                        rem -= add;
                    }
                }
            }
        }

        // If fixed/auto tracks exceed budget, shrink proportionally down to min/0 so children never overflow container.
        let sum: i32 = sizes.iter().copied().fold(0, i32::saturating_add);
        if sum > budget && sum > 0 {
            let deficit = sum - budget;
            let mut trimmed = 0i32;
            for i in 0..count {
                let cut = ((deficit as i64 * sizes[i] as i64) / sum as i64) as i32;
                let min_v = match tracks[i] {
                    Track::MinMax { min, .. } => min.max(0).min(sizes[i]),
                    _ => 0,
                };
                let actual = cut.min(sizes[i] - min_v);
                sizes[i] -= actual;
                trimmed += actual;
            }
            let mut left = deficit - trimmed;
            for i in (0..count).rev() {
                if left <= 0 {
                    break;
                }
                let cut = left.min(sizes[i]);
                sizes[i] -= cut;
                left -= cut;
            }
        }
        sizes
    }

    fn grid_placements(&self, children: &[NodeId], cols: usize) -> Vec<(NodeId, usize, usize, usize, usize)> {
        let cols = cols.max(1);
        let mut cursor_col = 0usize;
        let mut cursor_row = 0usize;
        let mut out = Vec::with_capacity(children.len());
        for &cid in children {
            let gi = self.nodes[cid.0 as usize].grid_item;
            let cspan = gi.col_span.max(1).min(cols);
            let rspan = gi.row_span.max(1);
            let (c, r) = match (gi.col, gi.row) {
                (Some(col), Some(row)) => (col.min(cols - 1), row),
                (Some(col), None) => (col.min(cols - 1), cursor_row),
                (None, Some(row)) => (cursor_col.min(cols - 1), row),
                (None, None) => {
                    if cursor_col + cspan > cols {
                        cursor_col = 0;
                        cursor_row += 1;
                    }
                    let pos = (cursor_col, cursor_row);
                    cursor_col += cspan;
                    if cursor_col >= cols {
                        cursor_col = 0;
                        cursor_row += 1;
                    }
                    pos
                }
            };
            out.push((cid, c, r, cspan.min(cols - c), rspan));
        }
        out
    }

    fn measure_grid(&mut self, children: &[NodeId], spec: &GridSpec, inner_c: Constraints) -> Size {
        let cols = spec.columns.len().max(1);
        let placements = self.grid_placements(children, cols);
        let max_row = placements.iter().map(|&(_, _, r, _, rs)| r + rs).max().unwrap_or(0);
        let rows = spec.rows.len().max(max_row).max(1);

        let mut col_auto = vec![0i32; cols];
        let mut row_auto = vec![0i32; rows];
        for &(cid, c, r, cs, rs) in &placements {
            let m = self.nodes[cid.0 as usize].margin;
            let sz = self.measure_node(cid, Constraints::loose(inner_c.max).deflate(m));
            let ow = sz.width + m.horizontal();
            let oh = sz.height + m.vertical();
            if cs == 1 && c < cols {
                col_auto[c] = col_auto[c].max(ow);
            }
            if rs == 1 && r < rows {
                row_auto[r] = row_auto[r].max(oh);
            }
        }
        let col_tracks = if spec.columns.is_empty() { vec![Track::Fr(1)] } else { spec.columns.clone() };
        let mut row_tracks = spec.rows.clone();
        while row_tracks.len() < rows {
            row_tracks.push(Track::Auto);
        }
        let cw = Self::resolve_tracks(&col_tracks, &col_auto, inner_c.max.width, spec.col_gap);
        let rh = Self::resolve_tracks(&row_tracks, &row_auto, inner_c.max.height, spec.row_gap);
        let w = cw.iter().copied().fold(0i32, i32::saturating_add)
            .saturating_add(spec.col_gap.max(0).saturating_mul((cols as i32).saturating_sub(1)));
        let h = rh.iter().copied().fold(0i32, i32::saturating_add)
            .saturating_add(spec.row_gap.max(0).saturating_mul((rows as i32).saturating_sub(1)));
        Size::new(w.min(inner_c.max.width), h.min(inner_c.max.height))
    }

    fn measure_dock(&mut self, children: &[NodeId], spec: DockSpec, inner_c: Constraints) -> Size {
        let mut rem_w = inner_c.max.width;
        let mut rem_h = inner_c.max.height;
        let mut used_w = 0i32;
        let mut used_h = 0i32;
        let gap = spec.gap.max(0);
        for (idx, &cid) in children.iter().enumerate() {
            let edge = self.nodes[cid.0 as usize].dock_edge;
            let m = self.nodes[cid.0 as usize].margin;
            let cs = self.measure_node(cid, Constraints::loose(Size::new(rem_w, rem_h)).deflate(m));
            let ow = cs.width + m.horizontal();
            let oh = cs.height + m.vertical();
            let add_gap = if idx + 1 < children.len() { gap } else { 0 };
            match edge {
                DockEdge::Top | DockEdge::Bottom => {
                    let take = oh.min(rem_h);
                    used_h = used_h.saturating_add(take).saturating_add(add_gap);
                    rem_h = rem_h.saturating_sub(take + add_gap).max(0);
                    used_w = used_w.max(ow);
                }
                DockEdge::Left | DockEdge::Right => {
                    let take = ow.min(rem_w);
                    used_w = used_w.saturating_add(take).saturating_add(add_gap);
                    rem_w = rem_w.saturating_sub(take + add_gap).max(0);
                    used_h = used_h.max(oh);
                }
                DockEdge::Fill => {
                    used_w = used_w.max(rem_w.min(ow));
                    used_h = used_h.max(rem_h.min(oh));
                }
            }
        }
        Size::new(used_w.min(inner_c.max.width), used_h.min(inner_c.max.height))
    }

    fn set_hidden_rects(&mut self, id: NodeId) {
        let idx = id.0 as usize;
        self.nodes[idx].rect = Rect::EMPTY;
        self.nodes[idx].clip_rect = Rect::EMPTY;
        self.nodes[idx].physical_rect = Rect::EMPTY;
        self.nodes[idx].physical_clip = Rect::EMPTY;
        let children = self.nodes[idx].children.clone();
        for c in children {
            self.set_hidden_rects(c);
        }
    }

    fn arrange_node(&mut self, id: NodeId, bounds: Rect, parent_clip: Rect) {
        let idx = id.0 as usize;
        if !self.nodes[idx].visible {
            self.set_hidden_rects(id);
            return;
        }
        let scale = self.scale_permille;
        let clip = bounds.intersect(parent_clip);
        self.nodes[idx].rect = bounds;
        self.nodes[idx].clip_rect = clip;
        self.nodes[idx].physical_rect = bounds.scale(scale);
        self.nodes[idx].physical_clip = clip.scale(scale);

        let padding = self.nodes[idx].padding;
        let content_rect = bounds.inset(padding);
        let child_clip = content_rect.intersect(clip);
        let kind = self.nodes[idx].kind.clone();
        let all_children = self.nodes[idx].children.clone();
        for &cid in &all_children {
            if !self.nodes[cid.0 as usize].visible {
                self.set_hidden_rects(cid);
            }
        }
        let children = self.visible_children(id);

        match kind {
            LayoutKind::Leaf(_) => {}
            LayoutKind::Flex(spec) => self.arrange_flex(&children, spec, content_rect, child_clip),
            LayoutKind::Grid(spec) => self.arrange_grid(&children, &spec, content_rect, child_clip),
            LayoutKind::Dock(spec) => self.arrange_dock(&children, spec, content_rect, child_clip),
            LayoutKind::Stack(spec) => self.arrange_stack(&children, spec, content_rect, child_clip),
            LayoutKind::Scroll(_) => self.arrange_scroll(id, &children, content_rect, child_clip),
        }
    }

    fn arrange_flex(&mut self, children: &[NodeId], spec: FlexSpec, area: Rect, clip: Rect) {
        if children.is_empty() {
            return;
        }
        let is_row = spec.direction == FlexDirection::Row;
        let avail_main = if is_row { area.width } else { area.height };
        let avail_cross = if is_row { area.height } else { area.width };
        let gap = spec.gap.max(0);
        let cross_gap = spec.cross_gap.max(0);

        let mut lines: Vec<Vec<NodeId>> = Vec::new();
        let mut cur_line: Vec<NodeId> = Vec::new();
        let mut cur_main = 0i32;

        for &cid in children {
            let n = &self.nodes[cid.0 as usize];
            let outer_main = if is_row {
                n.flex_item.basis.unwrap_or(n.measured.width) + n.margin.horizontal()
            } else {
                n.flex_item.basis.unwrap_or(n.measured.height) + n.margin.vertical()
            };
            let needed = if cur_line.is_empty() { outer_main } else { cur_main + gap + outer_main };
            if spec.wrap && !cur_line.is_empty() && needed > avail_main {
                lines.push(cur_line);
                cur_line = vec![cid];
                cur_main = outer_main;
            } else {
                cur_line.push(cid);
                cur_main = needed;
            }
        }
        if !cur_line.is_empty() {
            lines.push(cur_line);
        }

        let single_line = lines.len() == 1;
        let mut cross_cursor = 0i32;
        for line in &lines {
            let n_items = line.len();
            let gaps_total = gap.saturating_mul((n_items as i32).saturating_sub(1));
            let budget = avail_main.saturating_sub(gaps_total).max(0);

            let mut main_sizes: Vec<i32> = Vec::with_capacity(n_items);
            let mut min_mains: Vec<i32> = Vec::with_capacity(n_items);
            let mut max_mains: Vec<i32> = Vec::with_capacity(n_items);
            let mut grows: Vec<i64> = Vec::with_capacity(n_items);
            let mut shrinks: Vec<i64> = Vec::with_capacity(n_items);
            let mut line_cross = 0i32;

            for &cid in line {
                let node = &self.nodes[cid.0 as usize];
                let (base, mn, mx, cross) = if is_row {
                    (
                        node.flex_item.basis.unwrap_or(node.measured.width) + node.margin.horizontal(),
                        node.constraints.min.width + node.margin.horizontal(),
                        node.constraints.max.width.saturating_add(node.margin.horizontal()),
                        node.measured.height + node.margin.vertical(),
                    )
                } else {
                    (
                        node.flex_item.basis.unwrap_or(node.measured.height) + node.margin.vertical(),
                        node.constraints.min.height + node.margin.vertical(),
                        node.constraints.max.height.saturating_add(node.margin.vertical()),
                        node.measured.width + node.margin.horizontal(),
                    )
                };
                main_sizes.push(base.max(0));
                min_mains.push(mn.max(0));
                max_mains.push(mx.max(mn.max(0)));
                grows.push(node.flex_item.grow as i64);
                shrinks.push(node.flex_item.shrink as i64);
                line_cross = line_cross.max(cross);
            }
            if single_line {
                line_cross = avail_cross;
            } else {
                line_cross = line_cross.min((avail_cross - cross_cursor).max(0));
            }

            let sum: i32 = main_sizes.iter().copied().fold(0, i32::saturating_add);
            if sum < budget {
                let free = budget - sum;
                let total_grow: i64 = grows.iter().sum();
                if total_grow > 0 {
                    let mut given = 0i32;
                    let mut last = None;
                    for i in 0..n_items {
                        if grows[i] > 0 {
                            let add = ((free as i64 * grows[i]) / total_grow) as i32;
                            let clamped = add.min((max_mains[i] - main_sizes[i]).max(0));
                            main_sizes[i] += clamped;
                            given += clamped;
                            last = Some(i);
                        }
                    }
                    if let Some(i) = last {
                        let rem = (free - given).min((max_mains[i] - main_sizes[i]).max(0));
                        main_sizes[i] += rem;
                    }
                }
            } else if sum > budget {
                let mut deficit = sum - budget;
                let total_shrink: i64 = shrinks.iter().sum();
                for i in 0..n_items {
                    if deficit <= 0 {
                        break;
                    }
                    let weight = if total_shrink > 0 { shrinks[i] } else { main_sizes[i] as i64 };
                    let denom = if total_shrink > 0 { total_shrink } else { sum.max(1) as i64 };
                    let cut = ((deficit as i64 * weight) / denom) as i32;
                    let can_cut = (main_sizes[i] - min_mains[i]).max(0);
                    let actual = cut.min(can_cut).min(deficit);
                    main_sizes[i] -= actual;
                    deficit -= actual;
                }
                for i in (0..n_items).rev() {
                    if deficit <= 0 {
                        break;
                    }
                    let actual = deficit.min(main_sizes[i]);
                    main_sizes[i] -= actual;
                    deficit -= actual;
                }
            }

            let used: i32 = main_sizes.iter().copied().fold(0, i32::saturating_add) + gaps_total;
            let free = (avail_main - used).max(0);
            let (mut main_cursor, extra_gap) = match spec.justify {
                Justify::Start => (0, 0),
                Justify::Center => (free / 2, 0),
                Justify::End => (free, 0),
                Justify::SpaceBetween if n_items > 1 => (0, free / ((n_items - 1) as i32)),
                Justify::SpaceAround => {
                    let step = free / (n_items as i32);
                    (step / 2, step)
                }
                Justify::SpaceEvenly => {
                    let step = free / ((n_items + 1) as i32);
                    (step, step)
                }
                _ => (0, 0),
            };

            for (i, &cid) in line.iter().enumerate() {
                let m = self.nodes[cid.0 as usize].margin;
                let align = self.nodes[cid.0 as usize].flex_item.align_self.unwrap_or(spec.align);
                let measured = self.nodes[cid.0 as usize].measured;
                let outer_main = main_sizes[i];
                let desired_cross = if is_row {
                    measured.height + m.vertical()
                } else {
                    measured.width + m.horizontal()
                };
                let (c_off, outer_cross) = match align {
                    Align::Start => (0, desired_cross.min(line_cross)),
                    Align::Center => {
                        let c = desired_cross.min(line_cross);
                        ((line_cross - c) / 2, c)
                    }
                    Align::End => {
                        let c = desired_cross.min(line_cross);
                        (line_cross - c, c)
                    }
                    Align::Stretch => (0, line_cross),
                };
                let outer_rect = if is_row {
                    Rect::new(area.x + main_cursor, area.y + cross_cursor + c_off, outer_main, outer_cross)
                } else {
                    Rect::new(area.x + cross_cursor + c_off, area.y + main_cursor, outer_cross, outer_main)
                };
                let inner_rect = outer_rect.inset(m);
                self.arrange_node(cid, inner_rect, clip);
                main_cursor = main_cursor.saturating_add(outer_main).saturating_add(gap).saturating_add(extra_gap);
            }
            cross_cursor = cross_cursor.saturating_add(line_cross).saturating_add(cross_gap);
        }
    }

    fn arrange_grid(&mut self, children: &[NodeId], spec: &GridSpec, area: Rect, clip: Rect) {
        if children.is_empty() {
            return;
        }
        let cols = spec.columns.len().max(1);
        let placements = self.grid_placements(children, cols);
        let max_row = placements.iter().map(|&(_, _, r, _, rs)| r + rs).max().unwrap_or(0);
        let rows = spec.rows.len().max(max_row).max(1);

        let mut col_auto = vec![0i32; cols];
        let mut row_auto = vec![0i32; rows];
        for &(cid, c, r, cs, rs) in &placements {
            let n = &self.nodes[cid.0 as usize];
            if cs == 1 && c < cols {
                col_auto[c] = col_auto[c].max(n.measured.width + n.margin.horizontal());
            }
            if rs == 1 && r < rows {
                row_auto[r] = row_auto[r].max(n.measured.height + n.margin.vertical());
            }
        }
        let col_tracks = if spec.columns.is_empty() { vec![Track::Fr(1)] } else { spec.columns.clone() };
        let mut row_tracks = spec.rows.clone();
        while row_tracks.len() < rows {
            row_tracks.push(Track::Auto);
        }
        let col_w = Self::resolve_tracks(&col_tracks, &col_auto, area.width, spec.col_gap);
        let row_h = Self::resolve_tracks(&row_tracks, &row_auto, area.height, spec.row_gap);

        let mut col_x = vec![area.x; cols];
        for i in 1..cols {
            col_x[i] = col_x[i - 1].saturating_add(col_w[i - 1]).saturating_add(spec.col_gap.max(0));
        }
        let mut row_y = vec![area.y; rows];
        for i in 1..rows {
            row_y[i] = row_y[i - 1].saturating_add(row_h[i - 1]).saturating_add(spec.row_gap.max(0));
        }

        for (cid, c, r, cs, rs) in placements {
            let mut w = 0i32;
            for i in c..(c + cs).min(cols) {
                w = w.saturating_add(col_w[i]);
            }
            w = w.saturating_add(spec.col_gap.max(0).saturating_mul((cs as i32).saturating_sub(1)));
            let mut h = 0i32;
            for i in r..(r + rs).min(rows) {
                h = h.saturating_add(row_h[i]);
            }
            h = h.saturating_add(spec.row_gap.max(0).saturating_mul((rs as i32).saturating_sub(1)));
            let cell = Rect::new(col_x[c], row_y[r], w, h);
            let m = self.nodes[cid.0 as usize].margin;
            self.arrange_node(cid, cell.inset(m), clip);
        }
    }

    fn arrange_dock(&mut self, children: &[NodeId], spec: DockSpec, area: Rect, clip: Rect) {
        let mut rem = area;
        let gap = spec.gap.max(0);
        for (i, &cid) in children.iter().enumerate() {
            let edge = self.nodes[cid.0 as usize].dock_edge;
            let m = self.nodes[cid.0 as usize].margin;
            let measured = self.nodes[cid.0 as usize].measured;
            let ow = (measured.width + m.horizontal()).min(rem.width);
            let oh = (measured.height + m.vertical()).min(rem.height);
            let apply_gap = if i + 1 < children.len() { gap } else { 0 };

            let outer = match edge {
                DockEdge::Top => {
                    let r = Rect::new(rem.x, rem.y, rem.width, oh);
                    let step = (oh + apply_gap).min(rem.height);
                    rem = Rect::new(rem.x, rem.y + step, rem.width, rem.height - step);
                    r
                }
                DockEdge::Bottom => {
                    let r = Rect::new(rem.x, rem.bottom() - oh, rem.width, oh);
                    let step = (oh + apply_gap).min(rem.height);
                    rem = Rect::new(rem.x, rem.y, rem.width, rem.height - step);
                    r
                }
                DockEdge::Left => {
                    let r = Rect::new(rem.x, rem.y, ow, rem.height);
                    let step = (ow + apply_gap).min(rem.width);
                    rem = Rect::new(rem.x + step, rem.y, rem.width - step, rem.height);
                    r
                }
                DockEdge::Right => {
                    let r = Rect::new(rem.right() - ow, rem.y, ow, rem.height);
                    let step = (ow + apply_gap).min(rem.width);
                    rem = Rect::new(rem.x, rem.y, rem.width - step, rem.height);
                    r
                }
                DockEdge::Fill => rem,
            };
            self.arrange_node(cid, outer.inset(m), clip);
        }
    }

    fn arrange_stack(&mut self, children: &[NodeId], spec: StackSpec, area: Rect, clip: Rect) {
        for &cid in children {
            let n = &self.nodes[cid.0 as usize];
            let m = n.margin;
            let off = n.stack_offset;
            let cw = (n.measured.width + m.horizontal()).min(area.width);
            let ch = (n.measured.height + m.vertical()).min(area.height);
            let (x, w) = match spec.align_x {
                Align::Start => (area.x, cw),
                Align::Center => (area.x + (area.width - cw) / 2, cw),
                Align::End => (area.right() - cw, cw),
                Align::Stretch => (area.x, area.width),
            };
            let (y, h) = match spec.align_y {
                Align::Start => (area.y, ch),
                Align::Center => (area.y + (area.height - ch) / 2, ch),
                Align::End => (area.bottom() - ch, ch),
                Align::Stretch => (area.y, area.height),
            };
            let outer = Rect::new(x.saturating_add(off.x), y.saturating_add(off.y), w, h);
            self.arrange_node(cid, outer.inset(m), clip);
        }
    }

    fn arrange_scroll(&mut self, id: NodeId, children: &[NodeId], viewport: Rect, clip: Rect) {
        let mut total_w = 0i32;
        let mut total_h = 0i32;
        for &cid in children {
            let n = &self.nodes[cid.0 as usize];
            total_w = total_w.max(n.measured.width + n.margin.horizontal());
            total_h = total_h.saturating_add(n.measured.height + n.margin.vertical());
        }
        let offset = if let LayoutKind::Scroll(ref mut s) = self.nodes[id.0 as usize].kind {
            s.content_size = Size::new(total_w, total_h);
            s.clamp_offset(viewport.size());
            s.offset
        } else {
            Point::new(0, 0)
        };
        let scroll_clip = viewport.intersect(clip);
        let mut cy = viewport.y.saturating_sub(offset.y);
        for &cid in children {
            let n = &self.nodes[cid.0 as usize];
            let m = n.margin;
            let cw = if matches!(self.nodes[id.0 as usize].kind, LayoutKind::Scroll(s) if s.horizontal) {
                (n.measured.width + m.horizontal()).max(viewport.width)
            } else {
                viewport.width
            };
            let ch = n.measured.height + m.vertical();
            let outer = Rect::new(viewport.x.saturating_sub(offset.x), cy, cw, ch);
            self.arrange_node(cid, outer.inset(m), scroll_clip);
            cy = cy.saturating_add(ch);
        }
    }

    /// Hit-test a logical point against the laid-out tree (front-to-back respecting z-order & clip rects).
    pub fn hit_test(&self, root: NodeId, point: Point) -> Option<NodeId> {
        let idx = root.0 as usize;
        let node = self.nodes.get(idx)?;
        if !node.visible || !node.clip_rect.contains(point) {
            return None;
        }
        let mut order: Vec<(usize, NodeId)> = node.children.iter().copied().enumerate().collect();
        order.sort_by(|&(ia, a), &(ib, b)| {
            let za = self.nodes[a.0 as usize].z_index;
            let zb = self.nodes[b.0 as usize].z_index;
            zb.cmp(&za).then_with(|| ib.cmp(&ia))
        });
        for (_, cid) in order {
            if let Some(hit) = self.hit_test(cid, point) {
                return Some(hit);
            }
        }
        if node.interactive { Some(root) } else { None }
    }

    /// Hit-test a physical pixel coordinate by converting to logical `dp` via the active DPI scale.
    pub fn hit_test_physical(&self, root: NodeId, physical: Point) -> Option<NodeId> {
        let logical = Point::new(
            px_to_dp(physical.x, self.scale_permille),
            px_to_dp(physical.y, self.scale_permille),
        );
        self.hit_test(root, logical)
    }

    /// Return all interactive nodes under a logical point, front-to-back.
    pub fn hit_test_all(&self, root: NodeId, point: Point) -> Vec<NodeId> {
        let mut hits = Vec::new();
        self.collect_hits(root, point, &mut hits);
        hits
    }

    fn collect_hits(&self, id: NodeId, point: Point, out: &mut Vec<NodeId>) {
        let Some(node) = self.nodes.get(id.0 as usize) else { return; };
        if !node.visible || !node.clip_rect.contains(point) {
            return;
        }
        let mut order: Vec<(usize, NodeId)> = node.children.iter().copied().enumerate().collect();
        order.sort_by(|&(ia, a), &(ib, b)| {
            let za = self.nodes[a.0 as usize].z_index;
            let zb = self.nodes[b.0 as usize].z_index;
            zb.cmp(&za).then_with(|| ib.cmp(&ia))
        });
        for (_, cid) in order {
            self.collect_hits(cid, point, out);
        }
        if node.interactive {
            out.push(id);
        }
    }

    /// Collect all visible, focusable nodes ordered by `(tab_index, pre_order)`.
    pub fn focus_order(&self, root: NodeId) -> Vec<NodeId> {
        let mut raw: Vec<(i32, usize, NodeId)> = Vec::new();
        let mut seq = 0usize;
        self.collect_focusable(root, &mut seq, &mut raw);
        raw.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        raw.into_iter().map(|(_, _, id)| id).collect()
    }

    fn collect_focusable(&self, id: NodeId, seq: &mut usize, out: &mut Vec<(i32, usize, NodeId)>) {
        let Some(node) = self.nodes.get(id.0 as usize) else { return; };
        if !node.visible {
            return;
        }
        if node.focusable && !node.rect.is_empty() {
            out.push((node.tab_index, *seq, id));
            *seq += 1;
        }
        for &cid in &node.children {
            self.collect_focusable(cid, seq, out);
        }
    }

    /// Detect any overlapping sibling pairs inside a non-Stack container.
    pub fn sibling_overlaps(&self, parent: NodeId) -> Vec<(NodeId, NodeId, Rect)> {
        let Some(node) = self.nodes.get(parent.0 as usize) else { return Vec::new(); };
        if matches!(node.kind, LayoutKind::Stack(_)) {
            return Vec::new();
        }
        let vis = self.visible_children(parent);
        let mut out = Vec::new();
        for i in 0..vis.len() {
            let a = self.nodes[vis[i].0 as usize].rect;
            for j in (i + 1)..vis.len() {
                let b = self.nodes[vis[j].0 as usize].rect;
                let inter = a.intersect(b);
                if !inter.is_empty() {
                    out.push((vis[i], vis[j], inter));
                }
            }
        }
        out
    }

    /// Recursively check for any sibling overlaps across all non-Stack containers under `root`.
    pub fn all_overlaps(&self, root: NodeId) -> Vec<(NodeId, NodeId, Rect)> {
        let mut out = Vec::new();
        self.collect_overlaps(root, &mut out);
        out
    }

    fn collect_overlaps(&self, id: NodeId, out: &mut Vec<(NodeId, NodeId, Rect)>) {
        let Some(node) = self.nodes.get(id.0 as usize) else { return; };
        if !node.visible {
            return;
        }
        out.extend(self.sibling_overlaps(id));
        for &cid in &node.children {
            self.collect_overlaps(cid, out);
        }
    }

    /// Find visible nodes whose laid-out rect was unintentionally clipped (ignoring descendants of Scroll containers).
    pub fn unintentional_clips(&self, root: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        self.collect_clips(root, false, &mut out);
        out
    }

    fn collect_clips(&self, id: NodeId, inside_scroll: bool, out: &mut Vec<NodeId>) {
        let Some(node) = self.nodes.get(id.0 as usize) else { return; };
        if !node.visible {
            return;
        }
        if !inside_scroll && !node.rect.is_empty() && node.clip_rect != node.rect {
            out.push(id);
        }
        let next_scroll = inside_scroll || matches!(node.kind, LayoutKind::Scroll(_));
        for &cid in &node.children {
            self.collect_clips(cid, next_scroll, out);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusDir {
    Up,
    Down,
    Left,
    Right,
}

/// Keyboard focus and tab-order router operating over a [`LayoutTree`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FocusRouter {
    focused: Option<NodeId>,
}

impl FocusRouter {
    pub const fn new() -> Self {
        Self { focused: None }
    }

    pub const fn focused(&self) -> Option<NodeId> {
        self.focused
    }

    pub fn set_focus(&mut self, id: Option<NodeId>) {
        self.focused = id;
    }

    pub fn focus_next(&mut self, tree: &LayoutTree, root: NodeId) -> Option<NodeId> {
        let order = tree.focus_order(root);
        if order.is_empty() {
            self.focused = None;
            return None;
        }
        let next = match self.focused.and_then(|f| order.iter().position(|&id| id == f)) {
            Some(i) => order[(i + 1) % order.len()],
            None => order[0],
        };
        self.focused = Some(next);
        self.focused
    }

    pub fn focus_prev(&mut self, tree: &LayoutTree, root: NodeId) -> Option<NodeId> {
        let order = tree.focus_order(root);
        if order.is_empty() {
            self.focused = None;
            return None;
        }
        let prev = match self.focused.and_then(|f| order.iter().position(|&id| id == f)) {
            Some(i) => order[(i + order.len() - 1) % order.len()],
            None => *order.last().unwrap(),
        };
        self.focused = Some(prev);
        self.focused
    }

    /// Spatial focus navigation (Arrow keys) picking the nearest candidate in `dir`.
    pub fn focus_dir(&mut self, tree: &LayoutTree, root: NodeId, dir: FocusDir) -> Option<NodeId> {
        let order = tree.focus_order(root);
        let cur = match self.focused {
            Some(id) if order.contains(&id) => id,
            _ => return self.focus_next(tree, root),
        };
        let cur_c = tree.node(cur)?.rect.center();
        let mut best: Option<(i64, NodeId)> = None;
        for cand in order {
            if cand == cur {
                continue;
            }
            let c = tree.node(cand)?.rect.center();
            let dx = (c.x - cur_c.x) as i64;
            let dy = (c.y - cur_c.y) as i64;
            let valid = match dir {
                FocusDir::Right => dx > 0 && dx.abs() >= dy.abs() / 2,
                FocusDir::Left => dx < 0 && dx.abs() >= dy.abs() / 2,
                FocusDir::Down => dy > 0 && dy.abs() >= dx.abs() / 2,
                FocusDir::Up => dy < 0 && dy.abs() >= dx.abs() / 2,
            };
            if !valid {
                continue;
            }
            let dist2 = dx * dx + dy * dy;
            if best.map_or(true, |(b, _)| dist2 < b) {
                best = Some((dist2, cand));
            }
        }
        if let Some((_, id)) = best {
            self.focused = Some(id);
            Some(id)
        } else {
            self.focused
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_responsive_shell() -> (LayoutTree, NodeId, Vec<NodeId>) {
        let mut t = LayoutTree::new();
        let root = t.add_node(LayoutKind::Dock(DockSpec { gap: 4 }));
        t.node_mut(root).unwrap().padding = Edges::all(8);

        let topbar = t.add_node(LayoutKind::Flex(FlexSpec {
            direction: FlexDirection::Row,
            wrap: false,
            gap: 8,
            cross_gap: 0,
            justify: Justify::SpaceBetween,
            align: Align::Center,
        }));
        t.node_mut(topbar).unwrap().dock_edge = DockEdge::Top;
        t.node_mut(topbar).unwrap().constraints = Constraints::new(Size::new(0, 36), Size::new(10000, 44), Some(Size::new(0, 40)));
        t.add_child(root, topbar);

        let title = t.add_leaf(Size::new(140, 28));
        let search = t.add_leaf(Size::new(220, 28));
        t.node_mut(search).unwrap().flex_item = FlexItem::flexible(1, 1);
        t.node_mut(search).unwrap().constraints = Constraints::new(Size::new(80, 28), Size::new(420, 32), None);
        t.node_mut(search).unwrap().focusable = true;
        t.node_mut(search).unwrap().tab_index = 1;
        let bell = t.add_leaf(Size::new(36, 28));
        t.node_mut(bell).unwrap().focusable = true;
        t.node_mut(bell).unwrap().tab_index = 2;
        t.add_child(topbar, title);
        t.add_child(topbar, search);
        t.add_child(topbar, bell);

        let taskbar = t.add_node(LayoutKind::Flex(FlexSpec {
            direction: FlexDirection::Row,
            wrap: false,
            gap: 6,
            cross_gap: 0,
            justify: Justify::Center,
            align: Align::Center,
        }));
        t.node_mut(taskbar).unwrap().dock_edge = DockEdge::Bottom;
        t.node_mut(taskbar).unwrap().constraints = Constraints::new(Size::new(0, 44), Size::new(10000, 48), Some(Size::new(0, 44)));
        t.add_child(root, taskbar);
        for i in 0..4 {
            let pin = t.add_leaf(Size::new(44, 32));
            t.node_mut(pin).unwrap().focusable = true;
            t.node_mut(pin).unwrap().tab_index = 20 + i;
            t.add_child(taskbar, pin);
        }

        let sidebar = t.add_node(LayoutKind::Flex(FlexSpec::column(6)));
        t.node_mut(sidebar).unwrap().dock_edge = DockEdge::Left;
        t.node_mut(sidebar).unwrap().padding = Edges::all(6);
        t.node_mut(sidebar).unwrap().constraints = Constraints::new(Size::new(160, 0), Size::new(220, 10000), Some(Size::new(180, 0)));
        t.add_child(root, sidebar);
        let mut focus_nodes = vec![search, bell];
        for i in 0..4 {
            let nav = t.add_leaf(Size::new(150, 32));
            t.node_mut(nav).unwrap().focusable = true;
            t.node_mut(nav).unwrap().tab_index = 10 + i;
            t.add_child(sidebar, nav);
            focus_nodes.push(nav);
        }

        let main_grid = t.add_node(LayoutKind::Grid(GridSpec {
            columns: vec![
                Track::MinMax { min: 140, max: 600 },
                Track::MinMax { min: 140, max: 600 },
                Track::Fr(1),
            ],
            rows: vec![Track::Fr(1), Track::Fr(1)],
            col_gap: 10,
            row_gap: 10,
        }));
        t.node_mut(main_grid).unwrap().dock_edge = DockEdge::Fill;
        t.node_mut(main_grid).unwrap().padding = Edges::all(8);
        t.add_child(root, main_grid);
        for _ in 0..6 {
            let card = t.add_leaf(Size::new(120, 90));
            t.node_mut(card).unwrap().focusable = true;
            t.add_child(main_grid, card);
        }

        (t, root, focus_nodes)
    }

    #[test]
    fn responsive_matrix_zero_overlap_and_zero_clipping() {
        let matrix = [
            (800, 600, SCALE_100),
            (1366, 768, SCALE_100),
            (1920, 1080, SCALE_100),
            (1920, 1080, SCALE_125),
            (3840, 2160, SCALE_200),
        ];
        for (phys_w, phys_h, scale) in matrix {
            let logical_w = px_to_dp(phys_w, scale);
            let logical_h = px_to_dp(phys_h, scale);
            let (mut tree, root, _) = build_responsive_shell();
            tree.layout(root, Rect::new(0, 0, logical_w, logical_h), scale);

            assert!(
                tree.all_overlaps(root).is_empty(),
                "found overlaps at {}x{} @ {}permille: {:?}",
                phys_w, phys_h, scale, tree.all_overlaps(root)
            );
            assert!(
                tree.unintentional_clips(root).is_empty(),
                "found clipping at {}x{} @ {}permille: {:?}",
                phys_w, phys_h, scale, tree.unintentional_clips(root)
            );
            let r = tree.node(root).unwrap();
            assert_eq!(r.physical_rect.width, phys_w);
            assert_eq!(r.physical_rect.height, phys_h);
        }
    }

    #[test]
    fn flex_wrap_grow_and_shrink() {
        let mut t = LayoutTree::new();
        let row = t.add_node(LayoutKind::Flex(FlexSpec {
            direction: FlexDirection::Row,
            wrap: true,
            gap: 10,
            cross_gap: 8,
            justify: Justify::Start,
            align: Align::Start,
        }));
        let a = t.add_leaf(Size::new(120, 30));
        let b = t.add_leaf(Size::new(120, 30));
        let c = t.add_leaf(Size::new(120, 30));
        t.add_child(row, a);
        t.add_child(row, b);
        t.add_child(row, c);

        // Width 260 fits a (120) + gap (10) + b (120) = 250 on line 1, wraps c to line 2.
        t.layout(row, Rect::new(0, 0, 260, 120), SCALE_100);
        assert_eq!(t.node(a).unwrap().rect, Rect::new(0, 0, 120, 30));
        assert_eq!(t.node(b).unwrap().rect, Rect::new(130, 0, 120, 30));
        assert_eq!(t.node(c).unwrap().rect, Rect::new(0, 38, 120, 30));
        assert!(t.all_overlaps(row).is_empty());

        // Single line grow test.
        let g = t.add_node(LayoutKind::Flex(FlexSpec::row(10)));
        let g1 = t.add_leaf(Size::new(50, 20));
        let g2 = t.add_leaf(Size::new(50, 20));
        t.node_mut(g1).unwrap().flex_item = FlexItem::flexible(1, 1);
        t.node_mut(g2).unwrap().flex_item = FlexItem::flexible(2, 1);
        t.add_child(g, g1);
        t.add_child(g, g2);
        t.layout(g, Rect::new(0, 0, 400, 40), SCALE_100);
        assert_eq!(t.node(g1).unwrap().rect.width, 146);
        assert_eq!(t.node(g2).unwrap().rect.width, 244);
        assert_eq!(t.node(g2).unwrap().rect.right(), 400);
    }

    #[test]
    fn grid_tracks_and_spans() {
        let mut t = LayoutTree::new();
        let g = t.add_node(LayoutKind::Grid(GridSpec {
            columns: vec![Track::Fixed(100), Track::Fr(1), Track::Fr(2)],
            rows: vec![Track::Fixed(40), Track::Fr(1)],
            col_gap: 10,
            row_gap: 10,
        }));
        let header = t.add_leaf(Size::new(50, 40));
        t.node_mut(header).unwrap().grid_item = GridItem { col: Some(0), row: Some(0), col_span: 3, row_span: 1 };
        let nav = t.add_leaf(Size::new(100, 100));
        t.node_mut(nav).unwrap().grid_item = GridItem { col: Some(0), row: Some(1), col_span: 1, row_span: 1 };
        let body = t.add_leaf(Size::new(100, 100));
        t.node_mut(body).unwrap().grid_item = GridItem { col: Some(1), row: Some(1), col_span: 2, row_span: 1 };
        t.add_child(g, header);
        t.add_child(g, nav);
        t.add_child(g, body);

        t.layout(g, Rect::new(0, 0, 420, 250), SCALE_100);
        assert_eq!(t.node(header).unwrap().rect, Rect::new(0, 0, 420, 40));
        assert_eq!(t.node(nav).unwrap().rect, Rect::new(0, 50, 100, 200));
        assert_eq!(t.node(body).unwrap().rect, Rect::new(110, 50, 310, 200));
        assert!(t.all_overlaps(g).is_empty());
    }

    #[test]
    fn stack_z_order_and_scroll_clip_hit_testing() {
        let mut t = LayoutTree::new();
        let stack = t.add_node(LayoutKind::Stack(StackSpec::default()));
        let scroll = t.add_node(LayoutKind::Scroll(ScrollSpec::vertical()));
        t.node_mut(scroll).unwrap().z_index = 1;
        t.add_child(stack, scroll);

        let mut items = Vec::new();
        for _ in 0..5 {
            let item = t.add_leaf(Size::new(200, 40));
            t.add_child(scroll, item);
            items.push(item);
        }

        let overlay = t.add_leaf(Size::new(100, 50));
        t.node_mut(overlay).unwrap().z_index = 10;
        t.node_mut(overlay).unwrap().constraints = Constraints::tight(Size::new(100, 50));
        t.node_mut(overlay).unwrap().stack_offset = Point::new(50, 10);
        t.node_mut(stack).unwrap().kind = LayoutKind::Stack(StackSpec { align_x: Align::Start, align_y: Align::Start });
        t.add_child(stack, overlay);

        t.layout(stack, Rect::new(0, 0, 200, 100), SCALE_200);
        // Overlay covers (50..150, 10..60) with higher z-index.
        assert_eq!(t.hit_test(stack, Point::new(60, 20)), Some(overlay));
        // Physical hit test at 200% scale: logical (60, 20) -> physical (120, 40).
        assert_eq!(t.hit_test_physical(stack, Point::new(120, 40)), Some(overlay));
        // Point outside overlay hits item 0 inside scroll viewport.
        assert_eq!(t.hit_test(stack, Point::new(10, 20)), Some(items[0]));
        // Item 4 is below viewport (y = 160..200), so its clip_rect is empty.
        assert!(t.node(items[4]).unwrap().clip_rect.is_empty());

        // Scroll past max (content=200, viewport=100 => max_y=100).
        let clamped = t.set_scroll_offset(scroll, 50, 999).unwrap();
        assert_eq!(clamped, Point::new(0, 100));
        t.layout(stack, Rect::new(0, 0, 200, 100), SCALE_200);
        assert!(t.node(items[0]).unwrap().clip_rect.is_empty());
        assert_eq!(t.hit_test(stack, Point::new(10, 80)), Some(items[4]));
    }

    #[test]
    fn focus_tab_order_hidden_skip_and_directional_navigation() {
        let mut t = LayoutTree::new();
        let grid = t.add_node(LayoutKind::Grid(GridSpec {
            columns: vec![Track::Fr(1), Track::Fr(1)],
            rows: vec![Track::Fr(1), Track::Fr(1)],
            col_gap: 10,
            row_gap: 10,
        }));
        let a = t.add_leaf(Size::new(80, 40));
        let b = t.add_leaf(Size::new(80, 40));
        let c = t.add_leaf(Size::new(80, 40));
        let d = t.add_leaf(Size::new(80, 40));
        for &(id, tab) in &[(a, 2), (b, 1), (c, 4), (d, 3)] {
            t.node_mut(id).unwrap().focusable = true;
            t.node_mut(id).unwrap().tab_index = tab;
            t.add_child(grid, id);
        }
        t.layout(grid, Rect::new(0, 0, 200, 100), SCALE_100);

        let mut router = FocusRouter::new();
        assert_eq!(router.focus_next(&t, grid), Some(b)); // tab 1
        assert_eq!(router.focus_next(&t, grid), Some(a)); // tab 2
        assert_eq!(router.focus_next(&t, grid), Some(d)); // tab 3
        assert_eq!(router.focus_next(&t, grid), Some(c)); // tab 4
        assert_eq!(router.focus_next(&t, grid), Some(b)); // wraps
        assert_eq!(router.focus_prev(&t, grid), Some(c)); // reverse wrap

        // Spatial navigation: a is top-left, b top-right, c bottom-left, d bottom-right.
        router.set_focus(Some(a));
        assert_eq!(router.focus_dir(&t, grid, FocusDir::Right), Some(b));
        assert_eq!(router.focus_dir(&t, grid, FocusDir::Down), Some(d));
        assert_eq!(router.focus_dir(&t, grid, FocusDir::Left), Some(c));
        assert_eq!(router.focus_dir(&t, grid, FocusDir::Up), Some(a));

        // Hiding a node removes it from focus order.
        t.node_mut(d).unwrap().visible = false;
        t.layout(grid, Rect::new(0, 0, 200, 100), SCALE_100);
        assert_eq!(t.focus_order(grid), vec![b, a, c]);
    }
}
