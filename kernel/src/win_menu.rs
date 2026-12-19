use super::*;
use crate::ui::kit;
use g::menus::Item;
const ROW: i32 = 24;
fn label(e: &Item) -> String {
    g::caption(&e.text)
}
fn width(e: &Item) -> i32 {
    (measure(&label(e), 13).0 + 22).clamp(30, 320)
}
pub(super) fn paint(gui: &g::Session, h: u64, px: &mut Vec<u32>) {
    let m = &gui.menus;
    let pop = m.open.filter(|o| o.0 == h);
    let bar = m.bars.get(&h).and_then(|b| m.lists.get(b));
    if bar.is_none() && pop.is_none() {
        return;
    }
    let win = &gui.wins[&h];
    let mut c = Canvas::new(0, 0);
    c.buf = core::mem::take(px);
    c.w = win.w as usize;
    c.h = win.h as usize;
    c.reset_clip();
    if let Some(items) = bar {
        c.fill(0, 0, win.w, ROW, kit::NAVY);
        let mut x = 0;
        for e in items {
            if x >= win.w {
                break;
            }
            let w = width(e);
            if pop.is_some_and(|o| o.1 == e.sub) {
                c.fill(x, 0, w, ROW, kit::CYAN_DIM)
            }
            tx::draw(
                &mut c,
                x + 10,
                4,
                &label(e),
                Face::Regular,
                13,
                if e.flags & 3 != 0 {
                    kit::MUTED
                } else {
                    kit::TEXT
                },
            );
            x += w
        }
    }
    if let Some((_, k, x, y, sel)) = pop {
        if let Some(items) = m.lists.get(&k) {
            for (i, e) in items.iter().enumerate() {
                let top = y + i as i32 * ROW;
                if top >= win.h {
                    break;
                }
                c.fill(
                    x,
                    top,
                    244,
                    ROW,
                    if i == sel {
                        kit::CYAN_DIM
                    } else {
                        kit::SURFACE
                    },
                );
                if e.flags & 0x800 != 0 {
                    c.fill(x + 8, top + 11, 228, 1, kit::MUTED);
                    continue;
                }
                let color = if e.flags & 3 != 0 {
                    kit::MUTED
                } else {
                    kit::TEXT
                };
                if e.flags & 8 != 0 {
                    tx::draw(&mut c, x + 4, top + 4, "âœ“", Face::Regular, 13, kit::CYAN);
                }
                tx::draw(&mut c, x + 22, top + 4, &label(e), Face::Regular, 13, color);
                if e.sub != 0 {
                    tx::draw(&mut c, x + 226, top + 4, "â€º", Face::Regular, 13, color);
                }
            }
        }
    }
    *px = core::mem::take(&mut c.buf);
}
fn show(gui: &mut g::Session, h: u64, k: u64, x: i32, y: i32) {
    let Some(win) = gui.wins.get(&h) else { return };
    let Some(items) = gui.menus.lists.get(&k) else {
        return;
    };
    let x = x.clamp(0, (win.w - 244).max(0));
    let y = y.clamp(0, (win.h - items.len() as i32 * ROW).max(0));
    gui.menus.open = Some((h, k, x, y, 0));
    gui.menus.changed();
    gui.post(Msg {
        hwnd: h,
        message: 0x117,
        wparam: k,
        time: now(),
        ..Default::default()
    });
}
pub(super) fn consume(gui: &mut g::Session, msg: Msg) -> bool {
    let h = msg.hwnd;
    let pop = gui.menus.open.filter(|o| o.0 == h);
    let bar = gui.menus.bars.get(&h).copied();
    let mut hit = None;
    match msg.message {
        g::WM_KEYDOWN if pop.is_some() => {
            let (_, k, x, y, i) = pop.unwrap();
            let v = &gui.menus.lists[&k];
            let n = v.len();
            match msg.wparam {
                27 | 37 => gui.menus.close(0),
                38 | 40 if n > 0 => {
                    let j = if msg.wparam == 38 {
                        (i + n - 1) % n
                    } else {
                        (i + 1) % n
                    };
                    gui.menus.open = Some((h, k, x, y, j));
                    gui.menus.changed()
                }
                13 | 39 => hit = v.get(i).map(|e| (e.clone(), x + 30, y + i as i32 * ROW)),
                _ => {}
            }
        }
        g::WM_KEYDOWN if msg.wparam == 121 && bar.is_some() => {
            hit = gui.menus.lists[&bar.unwrap()]
                .first()
                .map(|e| (e.clone(), 0, ROW))
        }
        g::WM_LBUTTONDOWN | g::WM_LBUTTONUP => {
            if let Some((_, k, x, y, _)) = pop {
                if msg.x >= x && msg.x < x + 244 && msg.y >= y {
                    let i = ((msg.y - y) / ROW) as usize;
                    hit = gui.menus.lists[&k]
                        .get(i)
                        .map(|e| (e.clone(), x + 30, y + i as i32 * ROW));
                }
            }
            if hit.is_none() && msg.y < ROW && bar.is_some() && gui.menus.modal.is_none() {
                let mut x = 0;
                for e in &gui.menus.lists[&bar.unwrap()] {
                    let end = x + width(e);
                    if msg.x >= x && msg.x < end {
                        hit = Some((e.clone(), x, ROW));
                        break;
                    }
                    x = end
                }
            } else if pop.is_none() {
                return false;
            }
            if msg.message == g::WM_LBUTTONDOWN {
                return true;
            }
            if hit.is_none() {
                gui.menus.close(0)
            }
        }
        g::WM_CLOSE if pop.is_some() => {
            gui.menus.close(0);
            return false;
        }
        _ => return false,
    }
    if let Some((e, x, y)) = hit {
        if e.flags & 0x803 == 0 {
            if e.sub != 0 {
                show(gui, h, e.sub, x, y)
            } else {
                let modal = gui.menus.modal.is_some();
                gui.menus.close(e.id);
                if !modal {
                    gui.post(Msg {
                        hwnd: h,
                        message: g::WM_COMMAND,
                        wparam: (e.id & 65535) as u64,
                        time: msg.time,
                        ..Default::default()
                    });
                }
            }
        }
    }
    true
}
pub(super) fn track(p: &Arc<Process>, h: u64, a: [u64; 4]) -> Result<u64, i64> {
    let ok = with(p, |s| {
        let gui = &mut s.gui;
        if gui.menus.modal.is_some()
            || !gui.wins.contains_key(&h)
            || !gui.menus.lists.contains_key(&a[0])
        {
            return false;
        }
        gui.menus.modal = Some((h, None));
        show(gui, h, a[0], a[2] as i32, a[3] as i32);
        true
    });
    if !ok {
        return fail(p, 87, 0);
    }
    let id = loop {
        publish(p);
        drain(p);
        let done = with(p, |s| {
            let m = &mut s.gui.menus;
            if crate::sched::current_killed() || s.gui.quit.is_some() {
                m.close(0)
            }
            let id = m.modal.and_then(|v| v.1);
            if id.is_some() {
                m.modal = None
            }
            id
        });
        if let Some(id) = done {
            break id;
        }
        crate::sched::sleep_ms(15)
    };
    publish(p);
    if a[1] & 256 != 0 {
        return Ok(id as u64);
    }
    if id != 0 && a[1] & 128 == 0 {
        with(p, |s| {
            s.gui.post(Msg {
                hwnd: h,
                message: g::WM_COMMAND,
                wparam: id as u64,
                time: now(),
                ..Default::default()
            })
        });
    }
    Ok((id != 0) as u64)
}
pub(super) fn load(p: &Process, a: [u64; 4], wide: bool) -> Result<u64, i64> {
    let (base, size, lang) = with(p, |s| {
        (
            s.image_base,
            s.image_size,
            s.thread_locales
                .get(&crate::sched::current_tid())
                .copied()
                .unwrap_or(0x409),
        )
    });
    if a[0] != 0 && a[0] != base {
        return fail(p, 1814, 0);
    }
    let Some(leaf) = w::resource_leaf(p, base, 4, a[1], lang, wide) else {
        return fail(p, 1814, 0);
    };
    let r = get32(p, leaf)? as u64;
    let n = get32(p, leaf + 4)? as u64;
    if n > 262144 || r + n > size {
        return fail(p, 1814, 0);
    }
    let bytes = copy_in(p, base + r, n)?;
    Ok(with(p, |s| s.gui.menus.template(&bytes).unwrap_or(0)))
}
pub(super) fn item_info(p: &Process, name: &str, a: [u64; 4]) -> Result<u64, i64> {
    let t = a[3];
    if t == 0 || get32(p, t)? != 80 {
        return fail(p, 87, 0);
    }
    let mask = get32(p, t + 4)?;
    let wide = name.ends_with('W');
    let insert = name.starts_with("Insert");
    let old = with(p, |s| {
        let m = &s.gui.menus;
        let (k, i) = m.locate(a[0], a[1] as u32, a[2] != 0)?;
        Some(m.lists[&k][i].clone())
    });
    if !insert && old.is_none() {
        return fail(p, 1456, 0);
    }
    let mut e = if insert {
        Item::default()
    } else {
        old.unwrap()
    };
    if name.starts_with("Get") {
        if mask & 0x110 != 0 {
            put32(p, t + 8, e.flags & 0xf64)?
        }
        if mask & 1 != 0 {
            put32(p, t + 12, e.flags & 0x108b)?
        }
        if mask & 2 != 0 {
            put32(p, t + 16, e.id)?
        }
        if mask & 4 != 0 {
            w::put64(p, t + 24, e.sub)?
        }
        if mask & 32 != 0 {
            w::put64(p, t + 48, e.data)?
        }
        if mask & 128 != 0 {
            w::put64(p, t + 72, e.bitmap)?
        }
        if mask & 0x50 != 0 {
            let ptr = w::get64(p, t + 56)?;
            let cap = get32(p, t + 64)? as usize;
            let mut len = if wide {
                e.text.encode_utf16().count()
            } else {
                e.text.len()
            };
            if ptr != 0 && cap > 0 {
                let mut b = if wide {
                    e.text
                        .encode_utf16()
                        .flat_map(u16::to_le_bytes)
                        .collect::<Vec<_>>()
                } else {
                    e.text.into_bytes()
                };
                len = len.min(cap - 1);
                let unit = if wide { 2 } else { 1 };
                b.truncate(len * unit);
                b.resize((len + 1) * unit, 0);
                copy_out(p, ptr, &b)?
            }
            put32(p, t + 64, len as u32)?
        }
        return Ok(1);
    }
    if mask & 0x110 != 0 {
        e.flags = (e.flags & !0xf64) | (get32(p, t + 8)? & 0xf64)
    }
    if mask & 1 != 0 {
        e.flags = (e.flags & !0x108b) | (get32(p, t + 12)? & 0x108b)
    }
    if mask & 2 != 0 {
        e.id = get32(p, t + 16)?
    }
    if mask & 4 != 0 {
        e.sub = w::get64(p, t + 24)?
    }
    if mask & 32 != 0 {
        e.data = w::get64(p, t + 48)?
    }
    if mask & 128 != 0 {
        e.bitmap = w::get64(p, t + 72)?
    }
    if mask & 0x50 != 0 && e.flags & 0x904 == 0 {
        let ptr = w::get64(p, t + 56)?;
        e.text = if ptr == 0 {
            String::new()
        } else {
            cstr(p, ptr, wide)?
        }
    }
    Ok(with(p, |s| {
        let m = &mut s.gui.menus;
        let Some(v) = m.lists.get(&a[0]) else {
            return false;
        };
        let (k, i) = match m.locate(a[0], a[1] as u32, a[2] != 0) {
            Some(loc) => loc,
            None if insert => (a[0], v.len()),
            None => return false,
        };
        m.insert(k, i, e, !insert)
    }) as u64)
}
pub(super) fn append(p: &Process, f: &TrapFrame, name: &str, a: [u64; 4]) -> Result<u64, i64> {
    let append = name.starts_with("Append");
    let modify = name.starts_with("Modify");
    let (flags, id, ptr) = if append {
        (a[1] as u32, a[2], a[3])
    } else {
        (a[2] as u32, a[3], arg(p, f, 4)?)
    };
    let text = if flags & 0x904 == 0 && ptr != 0 {
        cstr(p, ptr, name.ends_with('W'))?
    } else {
        String::new()
    };
    let e = Item {
        id: id as u32,
        sub: if flags & 16 != 0 { id } else { 0 },
        flags: flags & !0x410,
        text,
        data: if flags & 256 != 0 { ptr } else { 0 },
        bitmap: if flags & 4 != 0 { ptr } else { 0 },
    };
    Ok(with(p, |s| {
        let m = &mut s.gui.menus;
        let Some(v) = m.lists.get(&a[0]) else {
            return false;
        };
        let at = if append {
            None
        } else {
            m.locate(a[0], a[1] as u32, flags & 1024 != 0)
        };
        if modify && at.is_none() {
            return false;
        }
        let (k, i) = at.unwrap_or((a[0], v.len()));
        m.insert(k, i, e, modify)
    }) as u64)
}
pub(super) fn op(gui: &mut g::Session, name: &str, a: [u64; 4]) -> u64 {
    let m = &mut gui.menus;
    let h = a[0];
    let id = a[1] as u32;
    let flags = a[2] as u32;
    let bad = u32::MAX as u64;
    match name {
        "CreateMenu" | "CreatePopupMenu" => m.create(),
        "DestroyMenu" => m.destroy(h) as u64,
        "IsMenu" => m.lists.contains_key(&h) as u64,
        "GetMenu" => m.bars.get(&h).copied().unwrap_or(0),
        "SetMenu" => {
            if !gui.wins.get(&h).is_some_and(|v| v.style & g::WS_CHILD == 0) {
                return 0;
            }
            if a[1] == 0 {
                m.bars.remove(&h);
            } else {
                if !m.lists.contains_key(&a[1]) || m.attached(a[1]) && m.bars.get(&h) != Some(&a[1])
                {
                    return 0;
                }
                m.bars.insert(h, a[1]);
            }
            m.changed();
            1
        }
        "DrawMenuBar" => {
            m.changed();
            gui.wins.contains_key(&h) as u64
        }
        "GetSystemMenu" => {
            if !gui.wins.contains_key(&h) {
                return 0;
            }
            if a[1] != 0 {
                if let Some(k) = m.system.remove(&h) {
                    m.destroy(k);
                }
                return 0;
            }
            if let Some(k) = m.system.get(&h) {
                return *k;
            }
            let k = m.create();
            if k == 0 {
                return 0;
            }
            for (i, (cmd, text)) in [
                (0xf120, "Restore"),
                (0xf020, "Minimize"),
                (0xf030, "Maximize"),
                (0xf060, "Close"),
            ]
            .into_iter()
            .enumerate()
            {
                m.insert(
                    k,
                    i,
                    Item {
                        id: cmd,
                        text: text.into(),
                        ..Default::default()
                    },
                    false,
                );
            }
            m.system.insert(h, k);
            k
        }
        "GetMenuItemCount" => m.lists.get(&h).map_or(bad, |v| v.len() as u64),
        "GetSubMenu" | "GetMenuItemID" => {
            let item = m.lists.get(&h).and_then(|v| v.get(id as usize));
            if name == "GetSubMenu" {
                item.map_or(0, |e| e.sub)
            } else {
                item.filter(|e| e.sub == 0).map_or(bad, |e| e.id as u64)
            }
        }
        "EndMenu" => {
            m.close(0);
            1
        }
        _ => {
            let remove = matches!(name, "RemoveMenu" | "DeleteMenu");
            let Some((k, i)) = m.locate(h, id, flags & 1024 != 0) else {
                return if remove { 0 } else { bad };
            };
            let v = m.lists.get_mut(&k).unwrap();
            if remove {
                let sub = v.remove(i).sub;
                if name == "DeleteMenu" && sub != 0 {
                    m.destroy(sub);
                }
                m.changed();
                return 1;
            }
            let e = &mut v[i];
            if name == "GetMenuState" {
                return e.flags as u64 | if e.sub != 0 { 16 } else { 0 };
            }
            let mask = if name == "EnableMenuItem" { 3 } else { 8 };
            let old = e.flags & mask;
            e.flags = e.flags & !mask | flags & mask;
            m.changed();
            old as u64
        }
    }
}
