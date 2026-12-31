use super::*;
use hkos_kernel::controls::{KeyCode, KeyEvent, TreeNode, TreeViewState};
const ROOT: u32 = 0xffff0000;
const FIRST: u32 = 0xffff0001;
const LAST: u32 = 0xffff0002;
const ROW: i32 = 20;

pub(super) fn paint(c: &mut Canvas, gui: &mut g::Session, h: u64, width: i32, height: i32) {
    use crate::ui::kit;
    c.fill(0, 0, width, height, kit::SURFACE);
    let Some(t) = gui.trees.get_mut(&h) else {
        return;
    };
    let visible = t.view.visible_nodes();
    let rows = (height / ROW).max(1) as usize;
    if let Some(i) = visible.iter().position(|v| Some(v.0) == t.view.selected) {
        t.top = t.top.min(i).max((i + 1).saturating_sub(rows));
    }
    t.top = t.top.min(visible.len().saturating_sub(rows));
    for (row, &(id, depth)) in visible.iter().skip(t.top).take(rows).enumerate() {
        let Some(n) = t.view.nodes.iter().find(|n| n.id == id) else {
            continue;
        };
        let x = depth as i32 * 16 + 3;
        let y = row as i32 * ROW;
        if Some(id) == t.view.selected {
            c.fill(0, y, width, ROW, kit::CYAN_DIM);
        }
        if x + 16 >= width {
            continue;
        }
        if n.has_children {
            c.fill(x, y + 9, 9, 1, kit::TEXT);
            if !n.expanded {
                c.fill(x + 4, y + 5, 1, 9, kit::TEXT);
            }
        }
        tx::draw_fit(
            c,
            x + 14,
            y + 2,
            &n.label,
            Face::Regular,
            13,
            kit::TEXT,
            width - x - 16,
        );
    }
}

pub(super) fn message(p: &Process, h: u64, msg: u32, wp: u64, lp: u64) -> Result<u64, i64> {
    let insert = matches!(msg, 0x1100 | 0x1132);
    let read = matches!(msg, 0x110c | 0x113e);
    let update = matches!(msg, 0x110d | 0x113f);
    let wide = matches!(msg, 0x1132 | 0x113e | 0x113f);
    let mut mask = 0;
    let mut id = lp as u32;
    let mut parent = None;
    let mut after = LAST;
    let mut label = String::new();
    let mut data = 0;
    let mut children = false;
    let mut state = 0;
    let mut state_mask = 0;
    if insert || read || update {
        if lp == 0 || lp.checked_add(72).is_none() {
            return Ok(0);
        }
        let item = if insert {
            let root = get32(p, lp)?;
            if root != 0 && root != ROOT {
                parent = Some(root);
            }
            after = get32(p, lp + 8)?;
            lp + 16
        } else {
            id = get32(p, lp + 8)?;
            lp
        };
        mask = get32(p, item)?;
        if read {
            let Some((text, param, flags, branch)) = with(p, |s| {
                let t = s.gui.trees.get(&h)?;
                let n = t.view.nodes.iter().find(|n| n.id == id)?;
                let flags = (if n.expanded { 32 } else { 0 })
                    | (if t.view.selected == Some(id) { 2 } else { 0 });
                Some((n.label.clone(), *t.data.get(&id)?, flags, n.has_children))
            }) else {
                return Ok(0);
            };
            if mask & 1 != 0 {
                let ptr = w::get64(p, item + 24)?;
                let cap = get32(p, item + 32)? as i32;
                if ptr == 0 || cap <= 0 {
                    return Ok(0);
                }
                let text: String = text.chars().take(cap as usize - 1).collect();
                if w::put_str(p, ptr, cap as u64, &text, wide)?.is_err() {
                    return Ok(0);
                }
            }
            if mask & 4 != 0 {
                w::put64(p, item + 48, param)?;
            }
            if mask & 8 != 0 {
                put32(p, item + 16, flags & get32(p, item + 20)?)?;
            }
            if mask & 64 != 0 {
                put32(p, item + 44, branch as u32)?;
            }
            return Ok(1);
        }
        if mask & 1 != 0 {
            let ptr = w::get64(p, item + 24)?;
            if ptr == u64::MAX {
                return Ok(0);
            }
            if ptr != 0 {
                label = cstr(p, ptr, wide)?;
            }
        }
        if mask & 4 != 0 {
            data = w::get64(p, item + 48)?;
        }
        if mask & 8 != 0 {
            state = get32(p, item + 16)?;
            state_mask = get32(p, item + 20)?;
        }
        if mask & 64 != 0 {
            children = get32(p, item + 44)? != 0;
        }
    }
    let result = with(p, |s| {
        let t = s.gui.trees.entry(h).or_insert_with(|| g::TreeControl {
            view: TreeViewState::new(h as u32, "", Vec::new()),
            data: Default::default(),
            next: 1,
            top: 0,
        });
        let v = &mut t.view;
        if insert {
            if parent.is_some_and(|id| !t.data.contains_key(&id)) || t.next >= ROOT {
                return 0;
            }
            let pos = match after {
                0 | LAST => v.nodes.len(),
                FIRST => v
                    .nodes
                    .iter()
                    .position(|n| n.parent == parent)
                    .unwrap_or(v.nodes.len()),
                _ => match v
                    .nodes
                    .iter()
                    .position(|n| n.id == after && n.parent == parent)
                {
                    Some(i) => i + 1,
                    None => return 0,
                },
            };
            if let Some(n) = v.nodes.iter_mut().find(|n| Some(n.id) == parent) {
                n.has_children = true;
            }
            id = t.next;
            t.next += 1;
            v.nodes.insert(
                pos,
                TreeNode {
                    id,
                    parent,
                    label,
                    expanded: state & state_mask & 32 != 0,
                    has_children: children,
                    disabled: false,
                },
            );
            if state & state_mask & 2 != 0 {
                v.selected = Some(id);
            }
            t.data.insert(id, data);
            return id as u64;
        }
        if update {
            let Some(n) = v.nodes.iter_mut().find(|n| n.id == id) else {
                return 0;
            };
            if mask & 1 != 0 {
                n.label = label;
            }
            if mask & 4 != 0 {
                t.data.insert(id, data);
            }
            if mask & 64 != 0 {
                n.has_children = children;
            }
            if state_mask & 32 != 0 {
                n.expanded = state & 32 != 0;
            }
            if state_mask & 2 != 0 {
                if state & 2 != 0 {
                    v.selected = Some(id);
                } else if v.selected == Some(id) {
                    v.selected = None;
                }
            }
            return 1;
        }
        match msg {
            0x1105 => v.nodes.len() as u64,
            0x1101 => {
                if id == ROOT || id == 0 {
                    v.nodes.clear();
                    t.data.clear();
                    v.selected = None;
                    return 1;
                }
                let Some(parent) = v.nodes.iter().find(|n| n.id == id).map(|n| n.parent) else {
                    return 0;
                };
                let mut removed = alloc::collections::BTreeSet::new();
                removed.insert(id);
                // Parents always precede their children in the node vector.
                v.nodes.retain(|n| {
                    if n.id == id || n.parent.is_some_and(|k| removed.contains(&k)) {
                        removed.insert(n.id);
                        t.data.remove(&n.id);
                        false
                    } else {
                        true
                    }
                });
                if v.selected.is_some_and(|k| removed.contains(&k)) {
                    v.selected = parent;
                }
                if !v.nodes.iter().any(|n| n.parent == parent) {
                    if let Some(n) = v.nodes.iter_mut().find(|n| Some(n.id) == parent) {
                        n.has_children = false;
                        n.expanded = false;
                    }
                }
                1
            }
            0x1102 => {
                let Some(n) = v.nodes.iter_mut().find(|n| n.id == id && n.has_children) else {
                    return 0;
                };
                n.expanded = match wp {
                    1 => false,
                    2 => true,
                    3 => !n.expanded,
                    _ => return 0,
                };
                1
            }
            0x110a => {
                let pos = v.nodes.iter().position(|n| n.id == id);
                let node = pos.map(|i| &v.nodes[i]);
                match wp {
                    0 => v.nodes.iter().find(|n| n.parent.is_none()).map(|n| n.id),
                    1 => pos.and_then(|i| {
                        v.nodes[i + 1..]
                            .iter()
                            .find(|n| n.parent == v.nodes[i].parent)
                            .map(|n| n.id)
                    }),
                    2 => pos.and_then(|i| {
                        v.nodes[..i]
                            .iter()
                            .rev()
                            .find(|n| n.parent == v.nodes[i].parent)
                            .map(|n| n.id)
                    }),
                    3 => node.and_then(|n| n.parent),
                    4 => v.nodes.iter().find(|n| n.parent == Some(id)).map(|n| n.id),
                    5 => v.visible_nodes().get(t.top).map(|n| n.0),
                    9 => v.selected,
                    _ => None,
                }
                .unwrap_or(0) as u64
            }
            0x110b if wp == 9 && (id == 0 || t.data.contains_key(&id)) => {
                v.selected = (id != 0).then_some(id);
                1
            }
            g::WM_LBUTTONDOWN => {
                let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
                if y < 0 {
                    return 0;
                }
                if let Some(&(key, depth)) = v.visible_nodes().get(t.top + (y / ROW) as usize) {
                    if x < depth as i32 * 16 + 16 {
                        v.toggle_expand(key);
                    } else {
                        v.selected = Some(key);
                    }
                    s.gui.focus = h;
                }
                0
            }
            g::WM_KEYDOWN => {
                let key = match wp {
                    37 => KeyCode::Left,
                    38 => KeyCode::Up,
                    39 => KeyCode::Right,
                    40 => KeyCode::Down,
                    36 => KeyCode::Home,
                    35 => KeyCode::End,
                    _ => return 0,
                };
                v.on_key(KeyEvent {
                    key,
                    shift: false,
                    ctrl: false,
                });
                0
            }
            _ => 0,
        }
    });
    if !matches!(msg, 0x1105 | 0x110a) {
        with(p, |s| render_control(s, h));
        if matches!(msg, g::WM_LBUTTONDOWN | g::WM_KEYDOWN) {
            publish(p);
        }
    }
    Ok(result)
}
