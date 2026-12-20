use alloc::{collections::BTreeMap, string::String, vec::Vec};
#[derive(Clone, Default, Debug)]
pub struct Item {
    pub id: u32,
    pub sub: u64,
    pub flags: u32,
    pub text: String,
    pub data: u64,
    pub bitmap: u64,
}
#[derive(Default)]
pub struct Menus {
    pub lists: BTreeMap<u64, Vec<Item>>,
    pub bars: BTreeMap<u64, u64>,
    pub system: BTreeMap<u64, u64>,
    pub styles: BTreeMap<u64, u32>,
    pub open: Option<(u64, u64, i32, i32, usize)>,
    pub modal: Option<(u64, Option<u32>)>,
    pub revision: u64,
    next: u64,
}
impl Menus {
    pub fn create(&mut self) -> u64 {
        if self.lists.len() >= 512 {
            return 0;
        }
        self.next += 1;
        let h = 0x30000 + self.next;
        self.lists.insert(h, Vec::new());
        h
    }
    pub fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1)
    }
    pub fn locate(&self, h: u64, id: u32, pos: bool) -> Option<(u64, usize)> {
        let mut todo = alloc::vec![h];
        while let Some(k) = todo.pop() {
            let v = self.lists.get(&k)?;
            if pos {
                return ((id as usize) < v.len()).then_some((k, id as usize));
            }
            for (i, e) in v.iter().enumerate() {
                if e.sub != 0 {
                    todo.push(e.sub)
                } else if e.id == id {
                    return Some((k, i));
                }
            }
        }
        None
    }
    pub fn attached(&self, h: u64) -> bool {
        self.bars
            .values()
            .chain(self.system.values())
            .any(|&v| v == h)
            || self.lists.values().flatten().any(|e| e.sub == h)
    }
    pub fn insert(&mut self, h: u64, i: usize, e: Item, replace: bool) -> bool {
        let Some(v) = self.lists.get(&h) else {
            return false;
        };
        if i > v.len()
            || replace && i == v.len()
            || !replace && v.len() >= 1024
            || e.text.len() > 1024
        {
            return false;
        }
        if e.sub != 0 {
            if !self.lists.contains_key(&e.sub)
                || self.attached(e.sub) && !(replace && v[i].sub == e.sub)
            {
                return false;
            }
            let mut todo = alloc::vec![e.sub];
            while let Some(k) = todo.pop() {
                if k == h {
                    return false;
                }
                todo.extend(
                    self.lists[&k]
                        .iter()
                        .filter_map(|x| (x.sub != 0).then_some(x.sub)),
                )
            }
        }
        let v = self.lists.get_mut(&h).unwrap();
        if replace {
            v[i] = e
        } else {
            v.insert(i, e)
        }
        self.changed();
        true
    }
    pub fn destroy(&mut self, h: u64) -> bool {
        if h == 0 || !self.lists.contains_key(&h) {
            return false;
        }
        self.bars.retain(|_, v| *v != h);
        self.system.retain(|_, v| *v != h);
        for v in self.lists.values_mut() {
            v.retain(|x| x.sub != h)
        }
        let mut todo = alloc::vec![h];
        while let Some(k) = todo.pop() {
            if let Some(v) = self.lists.remove(&k) {
                self.styles.remove(&k);
                todo.extend(v.iter().filter_map(|x| (x.sub != 0).then_some(x.sub)))
            }
        }
        if self.open.is_some_and(|o| !self.lists.contains_key(&o.1)) {
            self.close(0)
        }
        self.changed();
        true
    }
    pub fn close(&mut self, id: u32) {
        self.open = None;
        if let Some(m) = self.modal.as_mut() {
            m.1 = Some(id)
        }
        self.changed()
    }
    pub fn remove_window(&mut self, w: u64) {
        if self.open.is_some_and(|o| o.0 == w) {
            self.close(0)
        }
        if let Some(h) = self.bars.remove(&w) {
            self.destroy(h);
        }
        if let Some(h) = self.system.remove(&w) {
            self.destroy(h);
        }
    }
    // Standard RT_MENU template, bounded nesting. Discard all newly allocated handles on error.
    pub fn template(&mut self, b: &[u8]) -> Option<u64> {
        fn word(b: &[u8], i: &mut usize) -> Option<u16> {
            let x = u16::from_le_bytes(b.get(*i..*i + 2)?.try_into().ok()?);
            *i += 2;
            Some(x)
        }
        fn list(m: &mut Menus, b: &[u8], i: &mut usize, d: u8) -> Option<u64> {
            if d >= 12 {
                return None;
            }
            let h = m.create();
            if h == 0 {
                return None;
            }
            for n in 0..1024 {
                let f = word(b, i)?;
                let id = if f & 16 == 0 { word(b, i)? as u32 } else { 0 };
                let mut s = Vec::new();
                loop {
                    let c = word(b, i)?;
                    if c == 0 {
                        break;
                    }
                    if s.len() >= 512 {
                        return None;
                    }
                    s.push(c)
                }
                let sub = if f & 16 != 0 {
                    list(m, b, i, d + 1)?
                } else {
                    0
                };
                let flags = if sub == 0 && id == 0 && s.is_empty() {
                    0x800
                } else {
                    (f & !0x90) as u32
                };
                if !m.insert(
                    h,
                    n,
                    Item {
                        id,
                        sub,
                        flags,
                        text: String::from_utf16_lossy(&s),
                        ..Default::default()
                    },
                    false,
                ) {
                    return None;
                }
                if f & 128 != 0 {
                    return Some(h);
                }
            }
            None
        }
        let mut i = 0;
        if word(b, &mut i)? != 0 {
            return None;
        }
        let off = word(b, &mut i)? as usize;
        i += off;
        let before = 0x30000 + self.next;
        let res = list(self, b, &mut i, 0);
        if res.is_none() {
            self.lists.retain(|k, _| *k <= before)
        }
        res
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ownership() {
        let mut m = Menus::default();
        let a = m.create();
        let b = m.create();
        assert_ne!(a, b);
        assert!(m.insert(
            a,
            0,
            Item {
                sub: b,
                ..Default::default()
            },
            false
        ));
        assert!(!m.insert(
            b,
            0,
            Item {
                sub: a,
                ..Default::default()
            },
            false
        ));
        assert!(m.insert(
            b,
            0,
            Item {
                id: 44,
                ..Default::default()
            },
            false
        ));
        assert_eq!(m.locate(a, 44, false), Some((b, 0)));
        m.bars.insert(8, a);
        m.remove_window(8);
        assert!(m.lists.is_empty())
    }
    #[test]
    fn resource() {
        let mut m = Menus::default();
        let b = [0, 0, 0, 0, 144, 0, 70, 0, 0, 0, 128, 0, 9, 0, 65, 0, 0, 0];
        for n in 0..b.len() {
            assert!(m.template(&b[..n]).is_none());
            assert!(m.lists.is_empty())
        }
        let h = m.template(&b).unwrap();
        assert_eq!(m.lists[&h][0].text, "F");
        assert!(m.locate(h, 9, false).is_some())
    }
    #[test]
    fn context_menu_clamps_above_taskbar_at_y400() {
        // 1280x800 with 72px taskbar, 14 items, opened at y=400 -> bottom edge stays >= 8px above taskbar (<= 720)
        let (mx, my, mw, mh, row_h) = clamp_context_menu_rect(640, 400, 14, 1280, 800, 72, 240);
        assert_eq!(mw, 240);
        assert_eq!(row_h, 28);
        assert!(my >= 4);
        assert!(my + mh <= 800 - 72 - 8, "bottom {} exceeded taskbar top {}", my + mh, 800 - 72 - 8);
        assert!(mx + mw <= 1280 - 4);
        // Edge cases: right edge & bottom corner & small 800x600 screen
        let (ex, ey, ew, eh, _) = clamp_context_menu_rect(1270, 790, 14, 1280, 800, 72, 240);
        assert!(ex + ew <= 1280 - 4);
        assert!(ey + eh <= 800 - 72 - 8);
        let (_, sy, _, sh, srh) = clamp_context_menu_rect(300, 400, 16, 800, 600, 72, 240);
        assert!(srh >= 16);
        assert!(sy >= 4);
        assert!(sy + sh <= 600 - 72 - 8);
    }
}

/// Compute clamped desktop/window context-menu rectangle `(x, y, w, h, row_h)` so the
/// menu's bottom edge always stays cleanly above the taskbar with an 8 px margin.
pub fn clamp_context_menu_rect(
    anchor_x: i32,
    anchor_y: i32,
    item_count: usize,
    screen_w: i32,
    screen_h: i32,
    taskbar_h: i32,
    menu_w: i32,
) -> (i32, i32, i32, i32, i32) {
    let margin_top = 4;
    let margin_bottom = 8;
    let work_bottom = (screen_h.saturating_sub(taskbar_h).saturating_sub(margin_bottom)).max(48);
    let avail_h = (work_bottom - margin_top).max(44);
    let count = item_count.max(1) as i32;
    let row_h = ((avail_h - 12) / count).clamp(16, 28);
    let mh = count.saturating_mul(row_h).saturating_add(12);
    let mw = menu_w.clamp(120, (screen_w - 8).max(120));
    let max_x = (screen_w - mw - 4).max(4);
    let max_y = (work_bottom - mh).max(margin_top);
    let mx = anchor_x.clamp(4, max_x);
    let my = anchor_y.clamp(margin_top, max_y);
    (mx, my, mw, mh, row_h)
}
