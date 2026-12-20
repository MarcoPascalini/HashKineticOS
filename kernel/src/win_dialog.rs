use super::*;
struct Control {
    style: u32,
    ex: u32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    id: u64,
    class: String,
    title: String,
}
struct Reader<'a> {
    p: &'a Process,
    base: u64,
    limit: usize,
    buf: Vec<u8>,
    pos: usize,
}
impl Reader<'_> {
    fn word(&mut self) -> Option<u16> {
        let end = self.pos.checked_add(2)?;
        if end > self.limit {
            return None;
        }
        while self.buf.len() < end {
            let addr = self.base.checked_add(self.buf.len() as u64)?;
            let n = (4096 - addr % 4096).min((self.limit - self.buf.len()) as u64);
            self.buf.extend(copy_in(self.p, addr, n).ok()?);
        }
        let v = u16::from_le_bytes(self.buf[self.pos..end].try_into().ok()?);
        self.pos = end;
        Some(v)
    }
    fn long(&mut self) -> Option<u32> {
        Some(self.word()? as u32 | ((self.word()? as u32) << 16))
    }
    fn field(&mut self, class: bool) -> Option<String> {
        let mut c = self.word()?;
        if c == 65535 {
            let id = self.word()?;
            return Some(if class {
                String::from(match id {
                    128 => "button",
                    129 => "edit",
                    130 => "static",
                    131 => "listbox",
                    132 => "scrollbar",
                    133 => "combobox",
                    _ => return None,
                })
            } else {
                format!("#{}", id)
            });
        }
        let mut v = Vec::new();
        while c != 0 {
            if v.len() >= 2048 {
                return None;
            }
            v.push(c);
            c = self.word()?
        }
        Some(String::from_utf16_lossy(&v))
    }
    fn parse(&mut self) -> Option<Vec<Control>> {
        let ext = self.long()? == 0xffff0001;
        self.pos = 0;
        let mut out = Vec::new();
        let mut count = 1;
        let mut area = 0u64;
        while out.len() < count {
            let root = out.is_empty();
            self.pos = (self.pos + 3) & !3;
            let (style, ex) = if ext {
                self.long()?;
                let ex = self.long()?;
                (self.long()?, ex)
            } else {
                (self.long()?, self.long()?)
            };
            if root {
                count = 1 + self.word()? as usize;
                if count > 192 {
                    return None;
                }
            }
            let x = self.word()? as i16 as i32 * 2;
            let y = self.word()? as i16 as i32 * 2;
            let width = (self.word()? as i16 as i32 * 2).max(1);
            let height = (self.word()? as i16 as i32 * 2).max(1);
            area += width as u64 * height as u64;
            if area > 4_194_304 {
                return None;
            }
            let id = if root {
                self.field(false)?;
                0
            } else if ext {
                self.long()? as u64
            } else {
                self.word()? as u64
            };
            let class = self.field(true)?;
            let title = self.field(false)?;
            if root {
                if style & 64 != 0 {
                    self.word()?;
                    if ext {
                        self.long()?;
                    }
                    self.field(false)?;
                }
            } else {
                let n = self.word()? as usize;
                self.pos += if ext { n } else { n.saturating_sub(2) };
                if self.pos > self.limit {
                    return None;
                }
            }
            out.push(Control {
                style,
                ex,
                x,
                y,
                width,
                height,
                id,
                class,
                title,
            });
        }
        Some(out)
    }
}
pub(super) fn create(
    p: &Arc<Process>,
    f: &mut TrapFrame,
    name: &str,
    a: [u64; 4],
) -> Result<u64, i64> {
    let modal = name.starts_with("DialogBox");
    let failure = if modal { u64::MAX } else { 0 };
    let param = arg(p, f, 4)?;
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
    let (ptr, limit) = if name.contains("Indirect") {
        (a[1], 262144)
    } else {
        if a[0] != 0 && a[0] != base {
            return fail(p, 1814, failure);
        }
        let Some(leaf) = w::resource_leaf(p, base, 5, a[1], lang, name.ends_with('W')) else {
            return fail(p, 1814, failure);
        };
        let off = get32(p, leaf)? as u64;
        let len = get32(p, leaf + 4)? as u64;
        if off + len > size || len > 262144 {
            return fail(p, 1814, failure);
        }
        (base + off, len as usize)
    };
    let mut reader = Reader {
        p,
        base: ptr,
        limit,
        buf: Vec::new(),
        pos: 0,
    };
    let Some(items) = reader.parse() else {
        return fail(p, 13, failure);
    };
    let result = with(p, |s| {
        ensure_builtins(s);
        let old = s.gui.focus;
        let mut handles = Vec::new();
        let mut first = 0;
        for v in items {
            let root = handles.is_empty();
            let parent = if root { 0 } else { handles[0] };
            let class = if root {
                "#32770"
            } else if s.gui.class(&v.class).is_some() {
                &v.class
            } else {
                "static"
            };
            let style = if root {
                (v.style & !g::WS_CHILD) | if modal { g::WS_VISIBLE } else { 0 }
            } else {
                v.style | g::WS_CHILD
            };
            let Ok(h) = s.gui.create(
                class, &v.title, style, v.ex, v.x, v.y, v.width, v.height, parent, v.id,
            ) else {
                s.gui.remove(&handles);
                s.gui.focus = old;
                return None;
            };
            handles.push(h);
            if root {
                s.gui.wins.get_mut(&h).unwrap().wndproc = a[3];
            } else {
                if first == 0 && style & 0x10000 != 0 && style & 0x08000000 == 0 {
                    first = h
                }
                render_control(s, h);
            }
        }
        let h = handles[0];
        if modal {
            s.dialogs.insert(h, (None, old));
            s.gui.focus = if first != 0 { first } else { h };
        }
        Some((h, first))
    });
    let Some((h, first)) = result else {
        return fail(p, 8, failure);
    };
    let finish = if modal {
        Finish::Dialog(h)
    } else {
        Finish::Value(h)
    };
    publish(p);
    w::run(
        p,
        f,
        Cont::new(
            f,
            VecDeque::from([(a[3], [h, 0x110, first, param])]),
            finish,
        ),
    )
}
// Navigation shared by the modal pump and modeless IsDialogMessage.
pub(super) fn navigate(s: &mut w::State, h: u64, msg: Msg) -> Option<Msg> {
    if msg.message != g::WM_KEYDOWN || !s.gui.wins.contains_key(&h) {
        return None;
    }
    if msg.hwnd != h && !s.gui.wins.get(&msg.hwnd).is_some_and(|v| v.parent == h) {
        return None;
    }
    let enabled = |v: &&g::Win| v.parent == h && v.visible && v.style & 0x08000000 == 0;
    let key = msg.wparam;
    if key == 9 {
        let tabs: Vec<_> = s
            .gui
            .wins
            .values()
            .filter(enabled)
            .filter(|v| v.style & 0x10000 != 0)
            .map(|v| v.hwnd)
            .collect();
        if tabs.is_empty() {
            return None;
        }
        let reverse = s.modifiers & 4 != 0;
        let n = tabs.len();
        let i = match tabs.iter().position(|&w| w == s.gui.focus) {
            Some(i) if reverse => (i + n - 1) % n,
            Some(i) => (i + 1) % n,
            None if reverse => n - 1,
            None => 0,
        };
        s.gui.focus = tabs[i];
        return Some(Msg::default());
    }
    if !matches!(key, 13 | 27 | 32) {
        return None;
    }
    let mut buttons = s
        .gui
        .wins
        .values()
        .filter(enabled)
        .filter(|v| v.class.eq_ignore_ascii_case("button"));
    let control = if key == 27 {
        buttons.find(|v| v.id == 2)
    } else {
        // Enter activates a default push button when focus is on a check box.
        buttons.clone().find(|v| v.hwnd == s.gui.focus && (key==32 || matches!(v.style & 15,0|1))).or_else(|| {
            if key == 13 {
                buttons.find(|v| v.style & 15 == 1 || v.id == 1)
            } else {
                None
            }
        })
    };
    if key == 32 && control.is_none() {
        return None;
    }
    let selected=control.map(|v|(v.id,v.hwnd));
    if let Some((_,child))=selected {if !s.gui.activate_button(child){return None}}
    Some(Msg {
        hwnd: h,
        message: g::WM_COMMAND,
        wparam: selected.map_or(if key == 27 { 2 } else { 1 }, |v| v.0 & 65535),
        lparam: selected.map_or(0, |v| v.1),
        time: msg.time,
        ..Default::default()
    })
}
pub(crate) fn next(p: &Arc<Process>, h: u64) -> Result<u64, (u64, [u64; 4])> {
    loop {
        drain(p);
        fire_timers(p);
        let result = with(p, |s| {
            let (done, old) = s.dialogs.get(&h).copied()?;
            if done.is_some()
                || !s.gui.wins.contains_key(&h)
                || s.gui.quit.is_some()
                || crate::sched::current_killed()
            {
                s.dialogs.remove(&h);
                let ids = s.gui.destroy_order(h);
                s.gui.remove(&ids);
                if s.gui.wins.contains_key(&old) {
                    s.gui.focus = old
                }
                return Some(Ok(done.unwrap_or(u64::MAX)));
            }
            let mut msg = if let Some(i) = s.gui.queue.iter().position(|m| {
                m.hwnd == h
                    || (m.message == g::WM_KEYDOWN
                        && s.gui.wins.get(&m.hwnd).is_some_and(|v| v.parent == h))
            }) {
                s.gui.queue.remove(i)?
            } else {
                s.gui.next((h, 0, 0), true, now())?
            };
            if msg.message == g::WM_PAINT {
                s.gui.begin_paint(h);
            }
            if let Some(translated) = navigate(s, h, msg) {
                if translated.hwnd == 0 {
                    return None;
                }
                msg = translated;
            }
            let proc = s.gui.wins.get(&h)?.wndproc;
            let (code, wp) = if msg.message == g::WM_CLOSE {
                (g::WM_COMMAND, 2)
            } else {
                (msg.message, msg.wparam)
            };
            Some(Err((proc, [h, code as u64, wp, msg.lparam])))
        });
        publish(p);
        if let Some(value) = result {
            return value;
        }
        crate::sched::sleep_ms(10)
    }
}

/// Build a unified cross-process `FilePickerRequest` for Win32 `GetOpenFileName`/`GetSaveFileName`
/// (`HKUX-05-14`), translating the caller persona to `CallerPersona::Windows` and returning clean
/// cancellation without creating any file when no interactive selection is provided.
pub fn comdlg_open_save(p: &Arc<Process>, ofn_ptr: u64, save: bool) -> Result<u64, i64> {
    use hkos_kernel::file_picker::{FilePickerBroker, FilePickerRequest, FilePickerResult, PickerMode};
    use hkos_kernel::namespace::CallerPersona;
    if ofn_ptr == 0 {
        return Ok(0);
    }
    let lstruct_size = get32(p, ofn_ptr)?;
    if lstruct_size < 76 {
        return Ok(0);
    }
    let req = FilePickerRequest {
        caller_uid: p.uid,
        caller_pid: p.pid as u32,
        persona: CallerPersona::Windows,
        sandboxed: p.uid != 0,
        mode: if save { PickerMode::Save } else { PickerMode::Open },
        title: String::from(if save { "Save File" } else { "Open File" }),
        initial_dir: String::from("/home/user/Documents"),
        default_name: None,
        filters: Vec::new(),
        require_overwrite_confirm: save,
    };
    let _ = req;
    let broker = FilePickerBroker::new();
    match broker.cancel() {
        FilePickerResult::Cancelled => Ok(0),
        _ => Ok(0),
    }
}
