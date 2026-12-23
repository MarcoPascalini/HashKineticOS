// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Add/Remove Programs: all package knowledge and mutation stays in the shipped hk process.
use super::{fb::Canvas, kit, text::{self as tx, Face}};
use crate::{sync::SpinLock, process::{self, Handle, HandleTable, Object, Process, PState, RIGHT_READ, RIGHT_WRITE}};
use alloc::{format, string::String, sync::Arc, vec::Vec};
use core::{any::Any, sync::atomic::{AtomicBool, AtomicU64, Ordering}};
use hkos_kernel::{programs as model, keymap::{Key, KeyEvent}};
pub static GENERATION: AtomicU64 = AtomicU64::new(0);
fn changed() { GENERATION.fetch_add(1, Ordering::Relaxed); }
fn admin() -> bool { process::SESSION_ADMIN.load(Ordering::SeqCst) }
struct State {
    available: bool, query: String, offset: usize, total: usize, rows: Vec<model::Row>, selected: usize,
    busy: bool, report: String, error: bool, review: Option<(String, String, String)>, accepted: bool,
    search_focus: bool, scroll: usize, review_scroll: usize,
}
static STATE: SpinLock<State> = SpinLock::new(State { available: false, query: String::new(), offset: 0, total: 0, rows: Vec::new(), selected: 0, busy: false, report: String::new(), error: false, review: None, accepted: false, search_focus: true, scroll: 0, review_scroll: 0 });
struct Job { args: String, uid: u32, admin: bool }
static JOB: SpinLock<Option<Job>> = SpinLock::new(None);
const MAX_OUTPUT: usize = 256 << 10;
struct Output { bytes: SpinLock<Vec<u8>>, truncated: AtomicBool, nb: AtomicBool }
impl Output { fn new() -> Arc<Self> { Arc::new(Self { bytes: SpinLock::new(Vec::new()), truncated: AtomicBool::new(false), nb: AtomicBool::new(true) }) } fn text(&self) -> String { String::from_utf8_lossy(&self.bytes.lock()).into_owned() } }
impl crate::linux_tty::Special for Output {
    fn read(&self, _: &Process, _: usize) -> Result<Vec<u8>, i64> { Ok(Vec::new()) }
    fn write(&self, _: &Process, data: &[u8]) -> Result<u64, i64> {
        let mut b = self.bytes.lock(); if b.len() + data.len() > MAX_OUTPUT { self.truncated.store(true, Ordering::Relaxed); return Err(-28); }
        b.extend_from_slice(data); changed(); Ok(data.len() as u64)
    }
    fn ready(&self, _: &Process) -> (bool,bool,bool) { (true,true,false) }
    fn nonblock(&self) -> &AtomicBool { &self.nb }
    fn stat(&self) -> (u32,u64,u64) { (0o600,0,0) }
    fn name(&self) -> String { "hk-ui-output".into() }
    fn as_any(&self) -> &dyn Any { self }
}
static LIVE: SpinLock<Option<Arc<Output>>> = SpinLock::new(None);
fn run(args: &str, job: &Job, live: bool) -> Result<(i64,String), String> {
    if process::SESSION_UID.load(Ordering::SeqCst) != job.uid || admin() != job.admin { return Err("Session changed; operation refused.".into()); }
    let out = Output::new(); let mut handles = HandleTable::default();
    for rights in [RIGHT_READ, RIGHT_WRITE, RIGHT_WRITE] { handles.insert(Handle { obj: Object::Special(out.clone()), rights }).map_err(|_| String::from("Could not allocate package output handles."))?; }
    if live { *LIVE.lock() = Some(out.clone()); }
    let p = process::spawn_package_ui(args, handles).map_err(|e| format!("Could not start hk ({}).", e))?;
    let code = loop { let st = *p.state.lock(); if let PState::Exited(code) = st { break code; } crate::sched::sleep_ms(100); };
    if out.truncated.load(Ordering::Relaxed) { return Err("hk output exceeded its safety limit; no review can be confirmed.".into()); }
    Ok((code,out.text()))
}
fn browse_args(s: &State) -> String { format!("ui-browse {} {} {}", if s.available { "available" } else { "installed" }, model::hex(&s.query), s.offset) }
fn request(args: String) {
    let mut s = STATE.lock(); if s.busy { return; }
    s.busy = true; s.error = false; s.report = if args.starts_with("ui-browse available") { "Reading packages. Signed media verification may take a few minutes.".into() } else { "Working...".into() }; s.review = None; s.accepted = false; s.review_scroll = 0;
    *JOB.lock() = Some(Job { args, uid: process::SESSION_UID.load(Ordering::SeqCst), admin: admin() });
    drop(s); changed();
    if crate::sched::spawn_kernel("hk-window", worker, 0, 2).is_none() { JOB.lock().take(); let mut s = STATE.lock(); s.busy = false; s.error = true; s.report = "Could not start package task. Try again.".into(); changed(); }
}
fn refresh() { let args = browse_args(&STATE.lock()); request(args); }
pub fn find_available(query: &str) -> bool {
    let args = {
        let mut s = STATE.lock();
        if s.busy || s.review.is_some() { return false; }
        s.available = true;
        s.query = query.into();
        s.rows.clear();
        s.selected = 0;
        s.offset = 0;
        s.total = 0;
        s.scroll = 0;
        s.search_focus = true;
        browse_args(&s)
    };
    crate::kprintln!("HKOS_PROGRAMS_SEARCH query={}",query);
    request(args);
    true
}
pub fn open() { crate::kprintln!("HKOS_PROGRAMS_OPEN"); if !STATE.lock().busy { refresh(); } }
extern "C" fn worker(_: u64) {
    let Some(job) = JOB.lock().take() else { crate::sched::exit_current(0); };
    let result = run(&job.args, &job, !job.args.starts_with("ui-browse"));
    *LIVE.lock() = None;
    let (code,mut text) = result.unwrap_or_else(|e| (1,e));
    if job.args.starts_with("ui-browse") {
        let mut s = STATE.lock();
        if code == 0 { if let Some(c) = model::catalog(&text) { s.total = c.total; s.rows = c.rows; s.selected = 0; s.scroll = 0; s.report = if s.rows.is_empty() { "No matching packages.".into() } else { String::new() }; } else { s.error = true; s.rows.clear(); s.report = "Invalid package catalog response.".into(); } }
        else { s.error = true; s.rows.clear(); s.total = 0; s.report = text; }
        s.busy = false;
    } else {
        let is_plan = job.args.starts_with("ui-plan");
        if code == 0 && job.args.starts_with("ui-apply install ") {
            let mut s = STATE.lock();
            s.available=false; s.query.clear(); s.offset=0; s.selected=0;
        }
        if !is_plan { // Refresh real installed state even after a partial/failing operation; keep its exact report.
            let args = browse_args(&STATE.lock());
            let catalog = run(&args,&job,false).ok().filter(|(code,_)|*code == 0).and_then(|(_,b)|model::catalog(&b));
            let mut s = STATE.lock();
            s.selected=0; s.scroll=0;
            if let Some(c) = catalog {
                crate::kprintln!("HKOS_PROGRAMS_REFRESH installed={} rows={}",!s.available,c.rows.len());
                s.total=c.total; s.rows=c.rows;
            } else {
                s.total=0; s.rows.clear();
                text.push_str("\nPackage list could not be refreshed. Select the tab again.");
            }
        }
        let mut s = STATE.lock(); s.busy = false; s.error = code != 0; s.report = text;
        if is_plan && code == 0 { if let Some(token) = model::review_token(&s.report) { let a: Vec<&str> = job.args.split_whitespace().collect(); s.review = Some((a[1].into(),a[2].into(),token)); s.search_focus = false; } }
    }
    changed();
    crate::kprintln!("HKOS_PROGRAMS_RESULT command={} code={}", job.args.split_whitespace().next().unwrap_or(""), code);
    crate::sched::exit_current(0);
}
#[derive(Clone,Copy,PartialEq)] enum Act { Installed, Available, Update, Search, Find, Previous, Next, Review, Accept, Confirm, Cancel, Up, Down, ListUp, ListDown }
type R = (i32,i32,i32,i32);
fn layout(w: i32,h: i32,review: bool) -> Vec<(R,Act)> {
    if review { return alloc::vec![((16,h-88,w-32,30),Act::Accept),((16,h-44,120,30),Act::Cancel),((w-156,h-44,140,30),Act::Confirm),((w-90,12,32,28),Act::Up),((w-50,12,32,28),Act::Down)]; }
    alloc::vec![((16,10,116,30),Act::Installed),((140,10,116,30),Act::Available),((w-156,10,140,30),Act::Update),((16,52,w-128,30),Act::Search),((w-104,52,88,30),Act::Find),((16,h-44,36,30),Act::Previous),((60,h-44,36,30),Act::Next),((104,h-44,32,30),Act::ListUp),((144,h-44,32,30),Act::ListDown),((w-156,h-44,140,30),Act::Review)]
}
fn capacity(h: i32) -> usize { ((h - 270).max(30) / 30) as usize }
fn action(a: Act) {
    let mut s = STATE.lock(); if s.busy { return; }
    let mut cmd = None;
    match a {
        Act::Installed | Act::Available => { s.available=a==Act::Available; s.offset=0; s.query.clear(); s.search_focus=true; cmd=Some(browse_args(&s)); }
        Act::Update if admin() => cmd=Some("update".into()),
        Act::Search => s.search_focus=true,
        Act::Find => { s.offset=0; cmd=Some(browse_args(&s)); }
        Act::Previous if s.offset>=model::PAGE => { s.offset-=model::PAGE; cmd=Some(browse_args(&s)); }
        Act::Next if s.offset+model::PAGE<s.total => { s.offset+=model::PAGE; cmd=Some(browse_args(&s)); }
        Act::Review if admin() => { if let Some(row)=s.rows.get(s.selected) { cmd=Some(format!("ui-plan {} {}", if s.available { "install" } else { "remove" },row.name)); } }
        Act::ListUp => { s.selected=s.selected.saturating_sub(1); s.search_focus=false; }
        Act::ListDown => { s.selected=(s.selected+1).min(s.rows.len().saturating_sub(1)); s.search_focus=false; }
        Act::Accept => s.accepted=!s.accepted,
        Act::Confirm if model::can_confirm(admin(),s.busy,s.accepted,s.review.as_ref().map(|r|r.2.as_str())) => { if let Some((op,name,token))=&s.review { cmd=Some(format!("ui-apply {} {} {}",op,name,token)); } }
        Act::Cancel => { s.review=None; s.accepted=false; s.report="Cancelled; no package changes were made.".into(); }
        Act::Up => s.review_scroll=s.review_scroll.saturating_sub(1),
        Act::Down => s.review_scroll=s.review_scroll.saturating_add(1),
        _ => {}
    }
    drop(s); if let Some(cmd)=cmd { request(cmd); } changed();
}
pub fn click(x:i32,y:i32,w:i32,h:i32) {
    let s=STATE.lock(); if s.busy { return; } let review=s.review.is_some();
    if let Some((_,a))=layout(w,h,review).iter().find(|((rx,ry,rw,rh),_)| x>=*rx && x<rx+rw && y>=*ry && y<ry+rh) { let a=*a; drop(s); action(a); return; }
    if !review && y>=108 && y<108+capacity(h) as i32*30 {
        let (first,end)=model::visible(s.selected,s.rows.len(),capacity(h)); let row=first+((y-108)/30) as usize;
        drop(s); if row<end { let mut s=STATE.lock(); s.selected=row; s.search_focus=false; } changed();
    }
}
pub fn key(ev: KeyEvent,h:i32) {
    let mut s=STATE.lock(); if s.busy { return; }
    if s.review.is_some() {
        let a=match ev.key { Key::Escape=>Act::Cancel,Key::Char(b' ')=>Act::Accept,Key::Enter=>Act::Confirm,Key::Up|Key::PageUp=>Act::Up,Key::Down|Key::PageDown=>Act::Down,_=>return }; drop(s); action(a); return;
    }
    if ev.ctrl { let a=match ev.key { Key::Char(b'i')=>Some(Act::Installed), Key::Char(b'a')=>Some(Act::Available), Key::Char(b'u')=>Some(Act::Update), Key::Char(b'f')=>Some(Act::Search), Key::Char(b'r')=>Some(Act::Review), _=>None }; if let Some(a)=a { drop(s); action(a); return; } }
    match ev.key {
        Key::Escape if s.search_focus && !s.query.is_empty() => { s.query.clear(); s.offset = 0; drop(s); action(Act::Find); return; }
        Key::Tab => s.search_focus=!s.search_focus,
        Key::Char(c) if s.search_focus && (32..127).contains(&c) && s.query.len()<80 => { s.query.push(c as char); }
        Key::Backspace if s.search_focus => { s.query.pop(); }
        Key::Enter if s.search_focus => { drop(s); action(Act::Find); return; }
        Key::Enter | Key::Delete => { drop(s); action(Act::Review); return; }
        Key::Down => { s.search_focus=false; s.selected=(s.selected+1).min(s.rows.len().saturating_sub(1)); }
        Key::Up => { s.search_focus=false; s.selected=s.selected.saturating_sub(1); }
        Key::PageDown if ev.ctrl => { drop(s); action(Act::Next); return; }
        Key::PageUp if ev.ctrl => { drop(s); action(Act::Previous); return; }
        Key::PageDown => s.scroll=s.scroll.saturating_add(capacity(h)),
        Key::PageUp => s.scroll=s.scroll.saturating_sub(capacity(h)),
        Key::F(5) => { drop(s); refresh(); return; }
        _=>{}
    }
    changed();
}
fn control(c:&mut Canvas,x:i32,y:i32,w:i32,h:i32,label:&str,enabled:bool,selected:bool) { kit::button(c,x,y,w,h,label,if !enabled {kit::State::Disabled} else if selected {kit::State::Selected} else {kit::State::Normal}); }
pub fn draw(c:&mut Canvas,x:i32,y:i32,w:i32,h:i32) {
    let s=STATE.lock(); let review=s.review.is_some(); let enabled=!s.busy;
    if review {
        tx::draw(c,x+16,y+16,"Review package changes",Face::Semibold,16,kit::TEXT);
        let mut lines=Vec::new(); for l in s.report.lines().filter(|l| !l.starts_with("Review: ")) { lines.extend(tx::wrap(l,Face::Regular,14,w-44)); }
        let cap=((h-210).max(20)/tx::line_h(Face::Regular,14)) as usize;
        let first=s.review_scroll.min(lines.len().saturating_sub(cap));
        for (i,l) in lines.iter().skip(first).take(cap).enumerate() { tx::draw_fit(c,x+16,y+50+i as i32*tx::line_h(Face::Regular,14),l,Face::Regular,14,kit::TEXT,w-44); }
        tx::draw_wrapped(c,x+16,y+h-148,w-32,52,"Setup/removal scripts are skipped. Some applications may remain unconfigured or not work; removal can leave settings behind.",Face::Regular,13,kit::AMBER);
        for ((rx,ry,rw,rh),a) in layout(w,h,true) { let (label,ok)=match a { Act::Accept=>(if s.accepted {"[x] I understand: setup/removal scripts will NOT run"} else {"[ ] I understand: setup/removal scripts will NOT run"},enabled),Act::Confirm=>("Confirm",model::can_confirm(admin(),s.busy,s.accepted,s.review.as_ref().map(|r|r.2.as_str()))),Act::Cancel=>("Cancel",enabled),Act::Up=>("↑",first>0),_ =>("↓",first+cap<lines.len()) }; control(c,x+rx,y+ry,rw,rh,label,ok,a==Act::Accept&&s.accepted); }
        return;
    }
    for ((rx,ry,rw,rh),a) in layout(w,h,false) {
        let label=match a { Act::Installed=>"Installed",Act::Available=>"Available",Act::Update=>"Update list",Act::Search=>if s.query.is_empty(){"Search packages"}else{&s.query},Act::Find=>"Search",Act::Previous=>"←",Act::Next=>"→",Act::ListUp=>"↑",Act::ListDown=>"↓",_=>if s.available{"Review install"}else{"Review remove"} };
        let ok=enabled&&match a {Act::Update|Act::Review=>admin()&&(a==Act::Update||!s.rows.is_empty()),Act::Previous=>s.offset>=model::PAGE,Act::Next=>s.offset+model::PAGE<s.total,Act::ListUp=>s.selected>0,Act::ListDown=>s.selected+1<s.rows.len(),_=>true};
        control(c,x+rx,y+ry,rw,rh,label,ok,(a==Act::Installed&&!s.available)||(a==Act::Available&&s.available)||(a==Act::Search&&s.search_focus));
    }
    tx::draw_fit(c,x+16,y+88,&format!("Debian 12 · main · amd64    {} matching packages{}",s.total,if admin(){""}else{" · Administrator required for changes"}),Face::Regular,12,kit::MUTED,w-32);
    let cap=capacity(h); let (first,end)=model::visible(s.selected,s.rows.len(),cap);
    if s.rows.is_empty() && !s.busy {
        tx::draw_fit(c, x + 20, y + 116, "No packages match your filter. Press Ctrl+I (Installed) or Ctrl+A (Available).", Face::Regular, 13, kit::MUTED, w - 40);
    }
    for i in first..end { let r=&s.rows[i]; let yy=y+108+(i-first) as i32*30;
        if i==s.selected { c.fill_rounded(x+12,yy,w-24,28,[4;4],kit::CYAN,35); }
        tx::draw_fit(c,x+20,yy+4,&r.name,Face::Semibold,13,kit::TEXT,w/2-30);
        tx::draw_fit(c,x+w/2,yy+4,&format!("{}{}",r.version,if r.installed{" · Installed"}else{""}),Face::Regular,13,kit::MUTED,w/2-28);
    }
    let foot=y+h-160;
    if let Some(r)=s.rows.get(s.selected) { tx::draw_fit(c,x+16,foot,&r.description,Face::Regular,13,kit::TEXT,w-32); tx::draw_fit(c,x+16,foot+22,&format!("Dependencies: {}",if r.depends.is_empty(){"none declared"}else{&r.depends}),Face::Regular,12,kit::MUTED,w-32); }
    let live=LIVE.lock().as_ref().map(|o|o.text());
    let report=live.as_deref().filter(|t|!t.is_empty()).unwrap_or(&s.report);
    let mut lines=Vec::new(); for l in report.lines(){lines.extend(tx::wrap(l,Face::Regular,12,w-32));}
    let first=lines.len().saturating_sub(3+s.scroll);
    for (i,l) in lines.iter().skip(first).take(3).enumerate(){tx::draw_fit(c,x+16,foot+45+i as i32*16,l,Face::Regular,12,if s.error{kit::RED}else{kit::AMBER},w-32);}
    tx::draw_fit(c,x+190,y+h-36,&format!("{}–{} of {}{}",if s.rows.is_empty(){0}else{s.offset+1},s.offset+s.rows.len(),s.total,if s.busy{" · Working…"}else{""}),Face::Regular,12,kit::MUTED,(w-350).max(1));
}
