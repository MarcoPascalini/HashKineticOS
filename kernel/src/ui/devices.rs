//! Device Center (`HK-18-07`): live PnP inventory, deterministic driver match status,
//! and bounded `/bin/hk` driver store actions.
use super::{fb::Canvas, kit, text::{self as tx, Face}};
use crate::{
    drivers::pnp::{self, PnpDeviceSnapshot},
    process::{self, Handle, HandleTable, Object, PState, Process, RIGHT_READ, RIGHT_WRITE},
    sync::SpinLock,
};
use alloc::{format, string::String, sync::Arc, vec::Vec};
use core::{
    any::Any,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};
use hkos_kernel::{
    devices::{self as model, Filter, UiStatus},
    hw_fallback::DeviceSetupStage,
    keymap::{Key, KeyEvent},
    programs as pkg_proto,
};

pub static GENERATION: AtomicU64 = AtomicU64::new(0);
fn changed() {
    GENERATION.fetch_add(1, Ordering::Relaxed);
}
fn admin() -> bool {
    process::SESSION_ADMIN.load(Ordering::SeqCst)
}

struct State {
    filter: Filter,
    selected: usize,
    busy: bool,
    error: bool,
    report: String,
    devices: Vec<PnpDeviceSnapshot>,
    status: UiStatus,
}

static STATE: SpinLock<State> = SpinLock::new(State {
    filter: Filter::All,
    selected: 0,
    busy: false,
    error: false,
    report: String::new(),
    devices: Vec::new(),
    status: UiStatus {
        key_provisioned: false,
        repo: String::new(),
        catalog_serial: 0,
        revoked_count: 0,
        quarantined_count: 0,
        staged: Vec::new(),
    },
});

struct Job {
    args: String,
    uid: u32,
    admin: bool,
}
static JOB: SpinLock<Option<Job>> = SpinLock::new(None);
const MAX_OUTPUT: usize = 128 << 10;

struct Output {
    bytes: SpinLock<Vec<u8>>,
    truncated: AtomicBool,
    nb: AtomicBool,
}
impl Output {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            bytes: SpinLock::new(Vec::new()),
            truncated: AtomicBool::new(false),
            nb: AtomicBool::new(true),
        })
    }
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes.lock()).into_owned()
    }
}
impl crate::linux_tty::Special for Output {
    fn read(&self, _: &Process, _: usize) -> Result<Vec<u8>, i64> {
        Ok(Vec::new())
    }
    fn write(&self, _: &Process, data: &[u8]) -> Result<u64, i64> {
        let mut b = self.bytes.lock();
        if b.len() + data.len() > MAX_OUTPUT {
            self.truncated.store(true, Ordering::Relaxed);
            return Err(-28);
        }
        b.extend_from_slice(data);
        changed();
        Ok(data.len() as u64)
    }
    fn ready(&self, _: &Process) -> (bool, bool, bool) {
        (true, true, false)
    }
    fn nonblock(&self) -> &AtomicBool {
        &self.nb
    }
    fn stat(&self) -> (u32, u64, u64) {
        (0o600, 0, 0)
    }
    fn name(&self) -> String {
        "hk-devices-output".into()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn run(args: &str, job: &Job) -> Result<(i64, String), String> {
    if process::SESSION_UID.load(Ordering::SeqCst) != job.uid || admin() != job.admin {
        return Err("Session changed; operation refused.".into());
    }
    let out = Output::new();
    let mut handles = HandleTable::default();
    for rights in [RIGHT_READ, RIGHT_WRITE, RIGHT_WRITE] {
        handles
            .insert(Handle {
                obj: Object::Special(out.clone()),
                rights,
            })
            .map_err(|_| String::from("Could not allocate driver output handles."))?;
    }
    let p = process::spawn_package_ui(args, handles)
        .map_err(|e| format!("Could not start hk ({}).", e))?;
    let code = loop {
        let st = *p.state.lock();
        if let PState::Exited(code) = st {
            break code;
        }
        crate::sched::sleep_ms(100);
    };
    if out.truncated.load(Ordering::Relaxed) {
        return Err("hk output exceeded its safety limit.".into());
    }
    Ok((code, out.text()))
}

fn request(args: String) {
    let mut s = STATE.lock();
    if s.busy {
        return;
    }
    s.busy = true;
    s.error = false;
    *JOB.lock() = Some(Job {
        args,
        uid: process::SESSION_UID.load(Ordering::SeqCst),
        admin: admin(),
    });
    drop(s);
    changed();
    if crate::sched::spawn_kernel("hk-devices", worker, 0, 2).is_none() {
        JOB.lock().take();
        let mut s = STATE.lock();
        s.busy = false;
        s.error = true;
        s.report = "Could not start driver task.".into();
        changed();
    }
}

extern "C" fn worker(_: u64) {
    let Some(job) = JOB.lock().take() else {
        crate::sched::exit_current(0);
    };
    let result = run(&job.args, &job);
    let (code, text) = result.unwrap_or_else(|e| (1, e));
    let status_res = if job.args == "driver ui-status" {
        Some((code, text.clone()))
    } else {
        run("driver ui-status", &job).ok()
    };
    let devs = pnp::entries();
    let mut s = STATE.lock();
    s.devices = devs;
    if let Some((sc, stext)) = status_res {
        if sc == 0 {
            s.status = model::parse_ui_status(&stext);
        }
    }
    if job.args != "driver ui-status" {
        s.report = text;
        s.error = code != 0;
    } else if code != 0 {
        s.report = text;
        s.error = true;
    } else if s.report.is_empty() {
        s.report = format!(
            "Hardware: {} devices | Catalog serial: {}",
            s.devices.len(),
            s.status.catalog_serial
        );
    }
    s.busy = false;
    drop(s);
    changed();
    crate::kprintln!("HKOS_DEVICES_RESULT command={} code={}", job.args, code);
    crate::sched::exit_current(0);
}

pub fn sync_pnp() {
    let devs = pnp::entries();
    let mut s = STATE.lock();
    s.devices = devs;
    let total = filtered_count(&s);
    if s.selected >= total {
        s.selected = total.saturating_sub(1);
    }
    drop(s);
    changed();
}

pub fn open() {
    crate::kprintln!("HKOS_DEVICES_OPEN");
    let devs = pnp::entries();
    let busy = {
        let mut s = STATE.lock();
        s.devices = devs;
        s.busy
    };
    if !busy {
        request("driver ui-status".into());
    } else {
        changed();
    }
}

fn filtered_count(s: &State) -> usize {
    match s.filter {
        Filter::All => s.devices.len(),
        Filter::NeedsDriver => s
            .devices
            .iter()
            .filter(|d| {
                d.active_driver.is_none()
                    && matches!(
                        d.stage,
                        DeviceSetupStage::Detected | DeviceSetupStage::FailedOffline
                    )
            })
            .count(),
        Filter::Staged => s.status.staged.len(),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Act {
    TabAll,
    TabNeeds,
    TabStaged,
    Rescan,
    AutoInstall,
    Rollback,
    PinToggle,
}
type R = (i32, i32, i32, i32);

fn layout(w: i32, h: i32) -> Vec<(R, Act)> {
    alloc::vec![
        ((16, 10, 96, 28), Act::TabAll),
        ((120, 10, 128, 28), Act::TabNeeds),
        ((256, 10, 128, 28), Act::TabStaged),
        ((w - 116, 10, 100, 28), Act::Rescan),
        ((16, h - 44, 140, 28), Act::AutoInstall),
        ((164, h - 44, 120, 28), Act::Rollback),
        ((292, h - 44, 120, 28), Act::PinToggle),
    ]
}

fn capacity(h: i32) -> usize {
    ((h - 190).max(30) / 30) as usize
}

fn action(a: Act) {
    let mut s = STATE.lock();
    if s.busy {
        return;
    }
    let mut cmd = None;
    match a {
        Act::TabAll => {
            s.filter = Filter::All;
            s.selected = 0;
        }
        Act::TabNeeds => {
            s.filter = Filter::NeedsDriver;
            s.selected = 0;
        }
        Act::TabStaged => {
            s.filter = Filter::Staged;
            s.selected = 0;
        }
        Act::Rescan => {
            drop(s);
            let _ = pnp::rescan();
            request("driver ui-status".into());
            return;
        }
        Act::AutoInstall if admin() && s.status.key_provisioned => {
            cmd = Some("driver ui-auto".into());
        }
        Act::Rollback if admin() && s.status.key_provisioned && s.filter == Filter::Staged => {
            if let Some(drv) = s.status.staged.get(s.selected) {
                if drv.has_fallback {
                    cmd = Some(format!("driver ui-rollback {}", drv.name));
                }
            }
        }
        Act::PinToggle if admin() && s.status.key_provisioned && s.filter == Filter::Staged => {
            if let Some(drv) = s.status.staged.get(s.selected) {
                let op = if drv.pinned { "ui-unpin" } else { "ui-pin" };
                cmd = Some(format!("driver {} {}", op, drv.name));
            }
        }
        _ => {}
    }
    drop(s);
    if let Some(c) = cmd {
        request(c);
    }
    changed();
}

pub fn click(x: i32, y: i32, w: i32, h: i32) {
    let s = STATE.lock();
    if s.busy {
        return;
    }
    if let Some((_, a)) = layout(w, h)
        .iter()
        .find(|((rx, ry, rw, rh), _)| x >= *rx && x < rx + rw && y >= *ry && y < ry + rh)
    {
        let a = *a;
        drop(s);
        action(a);
        return;
    }
    let cap = capacity(h);
    if y >= 84 && y < 84 + cap as i32 * 30 {
        let total = filtered_count(&s);
        let (first, end) = pkg_proto::visible(s.selected, total, cap);
        let row = first + ((y - 84) / 30) as usize;
        drop(s);
        if row < end {
            STATE.lock().selected = row;
            changed();
        }
    }
}

pub fn key(ev: KeyEvent, h: i32) {
    let mut s = STATE.lock();
    if s.busy {
        return;
    }
    let total = filtered_count(&s);
    match ev.key {
        Key::Tab => {
            s.filter = match s.filter {
                Filter::All => Filter::NeedsDriver,
                Filter::NeedsDriver => Filter::Staged,
                Filter::Staged => Filter::All,
            };
            s.selected = 0;
        }
        Key::Up => s.selected = s.selected.saturating_sub(1),
        Key::Down => s.selected = (s.selected + 1).min(total.saturating_sub(1)),
        Key::Home => s.selected = 0,
        Key::End => s.selected = total.saturating_sub(1),
        Key::PageUp => s.selected = s.selected.saturating_sub(capacity(h)),
        Key::PageDown => s.selected = (s.selected + capacity(h)).min(total.saturating_sub(1)),
        Key::F(5) => {
            drop(s);
            action(Act::Rescan);
            return;
        }
        Key::Char(b'a' | b'A') => {
            drop(s);
            action(Act::AutoInstall);
            return;
        }
        Key::Char(b'b' | b'B') => {
            drop(s);
            action(Act::Rollback);
            return;
        }
        Key::Char(b'p' | b'P') => {
            drop(s);
            action(Act::PinToggle);
            return;
        }
        _ => return,
    }
    changed();
}

pub fn draw(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32) {
    let s = STATE.lock();
    let enabled = !s.busy;
    let selected_staged = if s.filter == Filter::Staged {
        s.status.staged.get(s.selected)
    } else {
        None
    };
    let has_fb = selected_staged.is_some_and(|d| d.has_fallback);
    let is_pinned = selected_staged.is_some_and(|d| d.pinned);

    for ((rx, ry, rw, rh), a) in layout(w, h) {
        let label = match a {
            Act::TabAll => "All devices",
            Act::TabNeeds => "Needs driver",
            Act::TabStaged => "Staged packages",
            Act::Rescan => "Rescan",
            Act::AutoInstall => "Auto-install",
            Act::Rollback => "Rollback",
            Act::PinToggle => {
                if is_pinned {
                    "Unpin"
                } else {
                    "Pin"
                }
            }
        };
        let ok = enabled
            && match a {
                Act::TabAll | Act::TabNeeds | Act::TabStaged | Act::Rescan => true,
                Act::AutoInstall => admin() && s.status.key_provisioned,
                Act::Rollback => admin() && s.status.key_provisioned && has_fb,
                Act::PinToggle => admin() && s.status.key_provisioned && selected_staged.is_some(),
            };
        let sel = (a == Act::TabAll && s.filter == Filter::All)
            || (a == Act::TabNeeds && s.filter == Filter::NeedsDriver)
            || (a == Act::TabStaged && s.filter == Filter::Staged);
        kit::button(
            c,
            x + rx,
            y + ry,
            rw,
            rh,
            label,
            if !ok {
                kit::State::Disabled
            } else if sel {
                kit::State::Selected
            } else {
                kit::State::Normal
            },
        );
    }

    let hdr = format!(
        "Key: {}  Repo: {}  Catalog serial: {}  Revoked: {}  Quarantined: {}",
        if s.status.key_provisioned { "provisioned" } else { "none" },
        if s.status.repo.is_empty() { "-" } else { &s.status.repo },
        s.status.catalog_serial,
        s.status.revoked_count,
        s.status.quarantined_count
    );
    tx::draw_fit(c, x + 16, y + 52, &hdr, Face::Regular, 12, kit::MUTED, w - 32);

    let cap = capacity(h);
    let total = filtered_count(&s);
    let (first, end) = pkg_proto::visible(s.selected, total, cap);
    if total == 0 {
        let empty_msg = match s.filter {
            Filter::All => "No PnP devices detected. Press F5 to rescan.",
            Filter::NeedsDriver => "All detected devices have drivers.",
            Filter::Staged => "No staged driver packages.",
        };
        tx::draw_fit(c, x + 20, y + 96, empty_msg, Face::Regular, 13, kit::MUTED, w - 40);
    } else if s.filter == Filter::Staged {
        for i in first..end {
            let d = &s.status.staged[i];
            let yy = y + 84 + (i - first) as i32 * 30;
            if i == s.selected {
                c.fill_rounded(x + 12, yy, w - 24, 28, [4; 4], kit::CYAN, 35);
            }
            tx::draw_fit(c, x + 20, yy + 4, &d.name, Face::Semibold, 13, kit::TEXT, w / 2 - 30);
            let kind_tag = if d.active {
                if d.name.ends_with(".ko") { "Active (Linux .ko)" } else { "Active (Windows .sys)" }
            } else {
                "Staged"
            };
            let meta = format!(
                "v{} · {} B · {}{}{}",
                d.version,
                d.bytes,
                kind_tag,
                if d.pinned { " · Pinned" } else { "" },
                if d.rollback { " · Rolled back" } else { "" }
            );
            tx::draw_fit(c, x + w / 2, yy + 4, &meta, Face::Regular, 13, kit::MUTED, w / 2 - 28);
        }
    } else {
        let list: Vec<&PnpDeviceSnapshot> = s
            .devices
            .iter()
            .filter(|d| {
                s.filter == Filter::All
                    || (d.active_driver.is_none()
                        && matches!(
                            d.stage,
                            DeviceSetupStage::Detected | DeviceSetupStage::FailedOffline
                        ))
            })
            .collect();
        for i in first..end {
            let d = list[i];
            let yy = y + 84 + (i - first) as i32 * 30;
            if i == s.selected {
                c.fill_rounded(x + 12, yy, w - 24, 28, [4; 4], kit::CYAN, 35);
            }
            let left = format!("{} · {}", d.hw_key, d.label);
            tx::draw_fit(c, x + 20, yy + 4, &left, Face::Semibold, 13, kit::TEXT, w / 2 - 20);
            let right = format!(
                "{:?} · {} · gen={}",
                d.stage,
                d.active_driver
                    .as_deref()
                    .or(d.candidate_driver.as_deref())
                    .unwrap_or("unbound"),
                d.generation
            );
            tx::draw_fit(c, x + w / 2 + 8, yy + 4, &right, Face::Regular, 13, kit::MUTED, w / 2 - 28);
        }
    }

    let foot = y + h - 102;
    let reason = model::action_explanation(
        admin(),
        s.busy,
        s.status.key_provisioned,
        has_fb,
        is_pinned,
    );
    tx::draw_fit(c, x + 16, foot, reason, Face::Regular, 12, kit::MUTED, w - 32);
    tx::draw_fit(
        c,
        x + 16,
        foot + 22,
        &s.report,
        Face::Regular,
        12,
        if s.error { kit::RED } else { kit::AMBER },
        w - 32,
    );
}
