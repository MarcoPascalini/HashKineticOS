// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Installed Debian/Ubuntu applications in the Start menu: reads the packages' freedesktop
//! .desktop files, decodes their PNG icons once and launches them through process::spawn.
use crate::sync::SpinLock;
use alloc::{format, string::String, vec::Vec};
use hkos_kernel::desktop_entry::{self as de, Entry};

pub const DIRS: [&str; 2] = ["/usr/share/applications", "/usr/local/share/applications"];
const BIN: [&str; 5] = ["/usr/bin", "/bin", "/usr/games", "/usr/local/bin", "/usr/sbin"];
pub const ICON_LIST: usize = 24; pub const ICON_TILE: usize = 42;
pub struct LApp { pub entry: Entry, pub section: usize, pub color: u32, pub icon_list: Option<Vec<u32>>, pub icon_tile: Option<Vec<u32>> }
struct Cache { sig: Vec<(String, usize)>, apps: Vec<LApp> }
static CACHE: SpinLock<Cache> = SpinLock::new(Cache { sig: Vec::new(), apps: Vec::new() });

/// Rescan when the set of .desktop files changed (names or sizes), e.g. after `hk` installs a package.
pub fn refresh() {
    let mut sig = Vec::new();
    for d in DIRS { for (n, dir, sz) in crate::fs::list(d).unwrap_or_default() { if !dir && n.ends_with(".desktop") { sig.push((format!("{}/{}", d, n), sz)); } } }
    sig.sort(); sig.truncate(512);
    if CACHE.lock().sig == sig { return; }
    let mut apps: Vec<LApp> = Vec::new();
    for (path, _) in &sig {
        let id = path.rsplit('/').next().unwrap_or("").trim_end_matches(".desktop");
        if apps.iter().any(|a| a.entry.id == id) { continue; } // /usr/share wins over /usr/local
        let Ok(raw) = crate::fs::read_all(path) else { continue };
        let Some(e) = core::str::from_utf8(&raw).ok().and_then(|t| de::parse(id, t)) else { continue };
        if resolve(&e.exec[0]).is_none() { continue; } // package files missing: do not show a dead entry
        let icon = de::icon_candidates(&e.icon).iter().find_map(|p| crate::fs::read_all(p).ok().and_then(|d| hkos_kernel::png::decode(&d)));
        let (icon_list, icon_tile) = match icon { Some((w, h, px)) => (Some(hkos_kernel::png::scale(w, h, &px, ICON_LIST)), Some(hkos_kernel::png::scale(w, h, &px, ICON_TILE))), None => (None, None) };
        apps.push(LApp { section: de::section(&e), color: de::tile_color(id), entry: e, icon_list, icon_tile });
    }
    apps.sort_by(|a, b| a.entry.name.to_lowercase().cmp(&b.entry.name.to_lowercase()));
    crate::kprintln!("HKOS_START_LINUX_APPS count={} icons={}", apps.len(), apps.iter().filter(|a| a.icon_list.is_some()).count());
    *CACHE.lock() = Cache { sig, apps };
}
pub fn with<R>(f: impl FnOnce(&[LApp]) -> R) -> R { f(&CACHE.lock().apps) }
/// Indices shown for a query (all sections) or a Start section (1 = All Apps).
pub fn visible(query: &str, cat: usize) -> Vec<usize> {
    with(|a| a.iter().enumerate().filter(|(_, x)| if !query.is_empty() { de::matches(&x.entry, query) } else { cat == 1 || x.section == cat }).map(|(i, _)| i).collect())
}
fn resolve(cmd: &str) -> Option<String> {
    if cmd.starts_with('/') { return crate::fs::lookup(cmd).ok().map(|_| String::from(cmd)); }
    if cmd.contains('/') { return None; }
    BIN.iter().map(|d| format!("{}/{}", d, cmd)).find(|p| crate::fs::lookup(p).is_ok())
}
/// Starts the entry as the signed-in user. Returns the program name or a readable reason.
pub fn launch(i: usize) -> Result<(String, u64), String> {
    let (name, argv) = with(|a| a.get(i).map(|x| (x.entry.name.clone(), x.entry.exec.clone()))).ok_or_else(|| String::from("This app is no longer installed."))?;
    let path = resolve(&argv[0]).ok_or_else(|| format!("{} is missing its program file.", argv[0]))?;
    let mut args = String::new();
    for a in &argv[1..] { if a.contains('\'') { return Err(String::from("This app's start command is not supported.")); } args.push('\''); args.push_str(a); args.push_str("' "); }
    crate::process::spawn(&path, args.as_bytes(), 0).map(|pid| (name, pid)).map_err(|e| format!("Could not start {} (error {}).", path, -e))
}
