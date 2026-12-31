use super::*;

pub(super) fn paint_toolbar(canvas: &mut Canvas, state: &w::State, hwnd: u64, ww: i32, hh: i32) {
    use crate::ui::kit;
    let gui=&state.gui;
    canvas.fill(0, 0, ww, hh, kit::SURFACE);
    let Some(buttons) = gui.toolbars.get(&hwnd) else {
        return;
    };
    let mut x = 0;
    for button in buttons {
        if x >= ww {
            break;
        }
        let width = button.width();
        if width == 0 {
            continue;
        }
        if button.style & 1 != 0 {
            canvas.fill(x + 3, 4, 1, (hh - 8).max(0), kit::MUTED);
        } else {
            if button.state & 3 != 0 {
                canvas.rect(x, 1, width - 1, hh - 2, kit::CYAN);
            }
            let mut label_y=(hh-16).max(0)/2;
            if button.image>=0 {
                let image=button.image as u32;
                let icon=gui.toolbar_images.get(&(hwnd,(image>>16) as u16))
                    .and_then(|list|state.image_lists.get(list))
                    .and_then(|list|list.2.get((image&65535) as usize))
                    .and_then(|key|state.shared_icons.get(key));
                if let Some(icon)=icon {
                    let available=if button.label.is_empty(){hh}else{hh-16};
                    let size=(icon.size as i32).min(width-4).min(available-2);
                    if size>0 {
                        let top=(available-size)/2;
                        let left=x+(width-size)/2;
                        let n=icon.size as usize;
                        for j in 0..size {
                            for i in 0..size.min(ww-left) {
                                let color=icon.pixels[(j as usize*n/size as usize)*n+i as usize*n/size as usize];
                                if color>>24!=0 {canvas.fill(left+i,top+j,1,1,color&0xffffff);}
                            }
                        }
                        label_y=available;
                    }
                }
            }
            tx::draw_fit(
                canvas,
                x + 6,
                label_y,
                &button.label,
                Face::Regular,
                13,
                if button.state & 4 != 0 {
                    kit::TEXT
                } else {
                    kit::MUTED
                },
                width - 10,
            );
        }
        x += width;
    }
}

pub(super) fn handle(p: &Process, h: u64, msg: u32, wp: u64, lp: u64) -> Result<Option<u64>, i64> {
    let class = with(p, |s| {
        s.gui.wins.get(&h).map(|w| w.class.to_ascii_lowercase())
    });
    let result = match class.as_deref() {
        Some("toolbarwindow32") => match msg {
            0x430 => with(p,|s| {
                let key=(h,wp as u16);
                if lp==0 {s.gui.toolbar_images.remove(&key).unwrap_or(0)}
                else if s.image_lists.contains_key(&lp) {s.gui.toolbar_images.insert(key,lp).unwrap_or(0)}
                else {0}
            }),
            0x431 => with(p,|s|s.gui.toolbar_images.get(&(h,wp as u16)).copied().unwrap_or(0)),
            0x41e => (wp == 32) as u64,
            0x418 => with(p, |s| s.gui.toolbars.get(&h).map_or(0, |v| v.len() as u64)),
            0x419 => with(p,|s|s.gui.toolbars.get(&h)
                .and_then(|v|v.iter().position(|b|b.command==wp as u32))
                .map_or(u64::MAX,|i|i as u64)),
            0x417 => { // TB_GETBUTTON copies the descriptor without removing it.
                if lp==0 {return Ok(Some(0));}
                let descriptor=with(p,|s| {
                    let b=s.gui.toolbars.get(&h)?.get(wp as usize)?;
                    let mut raw=[0u8;32];
                    raw[..4].copy_from_slice(&b.image.to_le_bytes());
                    raw[4..8].copy_from_slice(&b.command.to_le_bytes());
                    raw[8]=b.state;
                    raw[9]=b.style;
                    raw[16..24].copy_from_slice(&b.data.to_le_bytes());
                    raw[24..].copy_from_slice(&b.string_ref.to_le_bytes());
                    Some(raw)
                });
                let Some(raw)=descriptor else {return Ok(Some(0));};
                copy_out(p,lp,&raw)?;
                return Ok(Some(1));
            }
            0x414 | 0x444 | 0x415 | 0x443 => {
                let insert=matches!(msg,0x415|0x443);
                let count=if insert {1} else {wp};
                let Some(bytes) = count.checked_mul(32) else {
                    return Ok(Some(0));
                };
                if lp == 0 || bytes > 1024 * 1024 || lp.checked_add(bytes).is_none() {
                    return Ok(Some(0));
                }
                let mut batch = Vec::new();
                for i in 0..count {
                    let ptr = lp + 32 * i;
                    let command = get32(p, ptr + 4)?;
                    let flags = get32(p, ptr + 8)?;
                    let text = w::get64(p, ptr + 24)?;
                    let label = if text == u64::MAX || flags & 0x100 != 0 {
                        String::new()
                    } else if text < 65536 {
                        with(p, |s| {
                            s.gui
                                .choices
                                .get(&h)
                                .and_then(|c| c.items.get(text as usize))
                                .map(|v| v.0.clone())
                                .unwrap_or_default()
                        })
                    } else {
                        cstr(p, text, matches!(msg,0x443|0x444))?
                    };
                    batch.push(g::ToolButton {
                        data:w::get64(p,ptr+16)?, string_ref:text,
                        image:get32(p,ptr)? as i32,
                        command,
                        label,
                        state: flags as u8,
                        style: (flags >> 8) as u8,
                    });
                }
                with(p, |s| {
                    let buttons=s.gui.toolbars.entry(h).or_default();
                    if insert {
                        buttons.insert((wp as usize).min(buttons.len()),batch.remove(0));
                    } else {buttons.extend(batch);}
                });
                1
            }
            0x41c | 0x44d if wp == 0 && lp != 0 => {
                let wide = msg == 0x44d;
                let mut addr = lp;
                let mut strings = Vec::new();
                loop {
                    let label = cstr(p, addr, wide)?;
                    if label.is_empty() {
                        break;
                    }
                    addr = addr
                        .checked_add(if wide {
                            2 * (label.encode_utf16().count() + 1) as u64
                        } else {
                            label.len() as u64 + 1
                        })
                        .ok_or(-14i64)?;
                    if addr - lp > 1024 * 1024 {
                        return Ok(Some(u64::MAX));
                    }
                    strings.push((label, 0));
                }
                with(p, |s| {
                    let v = &mut s.gui.choices.entry(h).or_default().items;
                    let i = v.len();
                    v.extend(strings);
                    i as u64
                })
            }
            0x401 | 0x402 | 0x404 => with(p, |s| {
                let Some(button) = s
                    .gui
                    .toolbars
                    .get_mut(&h)
                    .and_then(|v| v.iter_mut().find(|b| b.command == wp as u32))
                else {
                    return 0;
                };
                let mask = match msg {
                    0x401 => 4,
                    0x402 => 1,
                    _ => 8,
                };
                if lp & 65535 != 0 {
                    button.state |= mask;
                } else {
                    button.state &= !mask;
                }
                1
            }),
            0x416 => with(p, |s| { // TB_DELETEBUTTON
                let Some(v) = s.gui.toolbars.get_mut(&h) else {
                    return 0;
                };
                if wp as usize >= v.len() {
                    return 0;
                }
                v.remove(wp as usize);
                1
            }),
            _ => return Ok(None),
        },
        Some("rebarwindow32") => match msg {
            0x401 | 0x40a if lp != 0 && lp.checked_add(48).is_some() && get32(p, lp)? >= 48 => {
                let mask = get32(p, lp + 4)?;
                if mask & 16 == 0 {
                    return Ok(Some(0));
                }
                let child = w::get64(p, lp + 32)?;
                let height = if mask & 32 != 0 {
                    get32(p, lp + 44)?.clamp(1, 4096) as i32
                } else {
                    28
                };
                with(p, |s| {
                    let Some(owner)=s.gui.wins.get(&h).map(|w|w.parent) else{return 0;};
                    let Some(control)=s.gui.wins.get_mut(&child) else{return 0;};
                    if child==h || control.parent==0 || (control.parent!=owner && control.parent!=h) {return 0;}
                    control.parent=h;
                    control.visible=true;
                    let bands = s.gui.bands.entry(h).or_default();
                    bands.retain(|(id, _)| *id != child);
                    bands.insert((wp as usize).min(bands.len()), (child, height));
                    layout(&mut s.gui, h);
                    1
                })
            }
            0x40c => with(p, |s| s.gui.bands.get(&h).map_or(0, |v| v.len() as u64)),
            0x41b => with(p, |s| {
                s.gui
                    .bands
                    .get(&h)
                    .map_or(0, |v| v.iter().map(|b| b.1 as u64).sum())
            }),
            _ => return Ok(None),
        },
        Some("comboboxex32")
            if matches!(msg, 0x401 | 0x40b) && lp != 0 && lp.checked_add(56).is_some() =>
        {
            let mask = get32(p, lp)?;
            let index = w::get64(p, lp + 8)? as usize;
            let ptr = w::get64(p, lp + 16)?;
            let label = if mask & 1 != 0 && ptr != 0 && ptr != u64::MAX {
                cstr(p, ptr, msg == 0x40b)?
            } else {
                String::new()
            };
            let data = if mask & 32 != 0 {
                w::get64(p, lp + 48)?
            } else {
                0
            };
            with(p, |s| {
                let items = &mut s.gui.choices.entry(h).or_default().items;
                let pos = index.min(items.len());
                items.insert(pos, (label, data));
                pos as u64
            })
        }
        _ => return Ok(None),
    };
    with(p, |s| render_control(s, h));
    Ok(Some(result))
}

pub(super) fn layout(gui: &mut g::Session, h: u64) {
    let Some(width) = gui.wins.get(&h).map(|w| w.w) else {
        return;
    };
    let Some(bands) = gui.bands.get(&h).cloned() else {
        return;
    };
    let mut y = 0;
    for (id, height) in bands {
        if let Some(child) = gui.wins.get_mut(&id) {
            child.x = 0;
            child.y = y;
            gui.resize(id, width, height);
            y += height;
        }
    }
}
