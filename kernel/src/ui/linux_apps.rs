// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Installed Debian/Ubuntu applications in the Start menu: reads the packages' freedesktop
//! .desktop files, decodes their PNG icons once and launches them through process::spawn.
use crate::sync::SpinLock;
use alloc::{format, string::String, vec::Vec};
use hkos_kernel::desktop_entry::{self as de, Entry};

const DIRS: [&str; 3] = [
    "/usr/share/applications",
    "/usr/local/share/applications",
    "/mnt/disk0p1/apps/applications",
];
const BIN: [&str; 8] = [
    "/usr/bin",
    "/bin",
    "/usr/games",
    "/usr/local/bin",
    "/usr/sbin",
    "/mnt/disk0p1/apps/chromium",
    "/mnt/disk0p1/apps/openoffice",
    "/mnt/disk0p1/apps/games",
];
pub const ICON_LIST: usize = 24; pub const ICON_TILE: usize = 42;
const HASH_CAP: usize = 8192;
pub struct LApp { pub entry: Entry, pub section: usize, pub color: u32, pub icon_list: Option<Vec<u32>>, pub icon_tile: Option<Vec<u32>> }
struct Cache { uid: u32, sig: Vec<(String, usize, u64)>, apps: Vec<LApp> }
static CACHE: SpinLock<Cache> = SpinLock::new(Cache { uid: u32::MAX, sig: Vec::new(), apps: Vec::new() });

fn fnv1a_bounded(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for &b in &bytes[..bytes.len().min(HASH_CAP)] {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Rescan when the set of .desktop files changed (names, sizes, or bounded content hash), e.g. after `hk` installs a package.
pub fn refresh() {
    let uid = super::desktop::session_uid();
    let local = format!("{}/.local", crate::linux::account_home(uid));
    let local_dirs = [format!("{}/share/applications",local),format!("{}/usr/share/applications",local)];
    let mut entries = Vec::new();
    for d in local_dirs.iter().map(String::as_str).chain(DIRS) { for (n, dir, sz) in crate::fs::list(d).unwrap_or_default() { if !dir && n.ends_with(".desktop") { entries.push((format!("{}/{}", d, n), sz)); } } }
    entries.sort_by_key(|(path,_)| !path.starts_with(&local));
    let sig: Vec<(String, usize, u64)> = entries.into_iter().map(|(path, sz)| {
        let hash = crate::fs::open(&path, 0).and_then(|f| f.read(HASH_CAP)).map(|b| fnv1a_bounded(&b)).unwrap_or(0);
        (path, sz, hash)
    }).collect();
    {
        let cache = CACHE.lock();
        if cache.uid == uid && cache.sig == sig { return; }
    }
    let mut apps: Vec<LApp> = Vec::new();
    for (path, _, _) in &sig {
        let id = path.rsplit('/').next().unwrap_or("").trim_end_matches(".desktop");
        if apps.iter().any(|a| a.entry.id == id) { continue; } // Local entries take priority.
        let Ok(raw) = crate::fs::read_all(path) else { continue };
        let Some(e) = core::str::from_utf8(&raw).ok().and_then(|t| de::parse(id, t)) else { continue };
        if resolve(&e.exec[0]).is_none() { continue; } // package files missing: do not show a dead entry
        let candidates = de::icon_candidates(&e.icon);
        let mut icons = Vec::new();
        if path.starts_with(&local) {
            for candidate in &candidates {
                icons.push(format!("{}{}",local,candidate));
                if let Some(rel) = candidate.strip_prefix("/usr/") {
                    icons.push(format!("{}/{}",local,rel));
                }
            }
        }
        icons.extend(candidates);
        let icon = icons.iter().find_map(|p| crate::fs::read_all(p).ok().and_then(|d| hkos_kernel::png::decode(&d)));
        let (icon_list, icon_tile) = match icon { Some((w, h, px)) => (Some(hkos_kernel::png::scale(w, h, &px, ICON_LIST)), Some(hkos_kernel::png::scale(w, h, &px, ICON_TILE))), None => (None, None) };
        apps.push(LApp { section: de::section(&e), color: de::tile_color(id), entry: e, icon_list, icon_tile });
    }
    apps.sort_by(|a, b| a.entry.name.to_lowercase().cmp(&b.entry.name.to_lowercase()));
    crate::kprintln!("HKOS_START_LINUX_APPS count={} icons={}", apps.len(), apps.iter().filter(|a| a.icon_list.is_some()).count());
    *CACHE.lock() = Cache { uid, sig, apps };
}
pub fn with<R>(f: impl FnOnce(&[LApp]) -> R) -> R { f(&CACHE.lock().apps) }
/// Indices shown for a query (all sections) or a Start section (1 = All Apps).
pub fn visible(query: &str, cat: usize) -> Vec<usize> {
    with(|a| a.iter().enumerate().filter(|(_, x)| if !query.is_empty() { de::matches(&x.entry, query) } else { cat == 1 || x.section == cat }).map(|(i, _)| i).collect())
}
fn resolve(cmd: &str) -> Option<String> {
    let local = format!("{}/.local",crate::linux::account_home(super::desktop::session_uid()));
    if cmd.starts_with('/') {
        if crate::fs::lookup(cmd).is_ok() { return Some(String::from(cmd)); }
        let user_cmd = format!("{}{}",local,cmd);
        return crate::fs::lookup(&user_cmd).ok().map(|_| user_cmd);
    }
    if cmd.contains('/') { return None; }
    [format!("{}/usr/bin/{}",local,cmd),format!("{}/bin/{}",local,cmd)].into_iter()
        .chain(BIN.iter().map(|d| format!("{}/{}", d, cmd))).find(|p| crate::fs::lookup(p).is_ok())
}
fn push_shell_arg(out: &mut String, arg: &str) {
    if !out.is_empty() { out.push(' '); }
    out.push('\'');
    for ch in arg.chars() {
        if ch == '\'' { out.push_str("'\\''"); } else { out.push(ch); }
    }
    out.push('\'');
}
/// Starts the entry as the signed-in user. Returns the program name and pid (0 when started in Terminal).
pub fn launch(i: usize) -> Result<(String, u64), String> {
    let (name, argv, terminal) = with(|a| a.get(i).map(|x| (x.entry.name.clone(), x.entry.expand_exec(&[]), x.entry.terminal))).ok_or_else(|| String::from("This app is no longer installed."))?;
    let cmd = argv.first().ok_or_else(|| String::from("This app has no start command."))?;
    let path = resolve(cmd).ok_or_else(|| format!("{} is missing its program file.", cmd))?;
    if terminal {
        let mut line = String::new();
        push_shell_arg(&mut line, &path);
        for a in &argv[1..] { push_shell_arg(&mut line, a); }
        line.push('\n');
        crate::console::input_sequence(line.as_bytes());
        return Ok((name, 0));
    }
    let mut args = String::new();
    for a in &argv[1..] { push_shell_arg(&mut args, a); }
    crate::process::spawn(&path, args.as_bytes(), 0).map(|pid| (name, pid)).map_err(|e| format!("Could not start {} (error {}).", path, -e))
}
