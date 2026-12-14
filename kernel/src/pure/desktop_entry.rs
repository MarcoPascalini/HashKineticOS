// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! freedesktop.org Desktop Entry files (/usr/share/applications/*.desktop) for installed
//! Debian/Ubuntu software: parse, filter, map to HKOS Start sections and resolve icons.
use alloc::{string::String, vec::Vec, format};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,          // file name without .desktop
    pub name: String,
    pub comment: String,
    pub exec: Vec<String>,   // argv preserving %f, %F, %u, %U, %% field codes
    pub icon: String,
    pub categories: Vec<String>,
    pub keywords: String,
    pub terminal: bool,
}

impl Entry {
    /// Expands freedesktop field codes (`%f`, `%F`, `%u`, `%U`, `%%`) against `files`.
    pub fn expand_exec(&self, files: &[&str]) -> Vec<String> {
        let mut out = Vec::new();
        for tok in &self.exec {
            match tok.as_str() {
                "%F" | "%U" => {
                    for f in files { out.push(String::from(*f)); }
                }
                "%f" | "%u" => {
                    if let Some(f) = files.first() { out.push(String::from(*f)); }
                }
                _ => {
                    let mut s = String::new();
                    let mut it = tok.chars();
                    while let Some(c) = it.next() {
                        if c != '%' { s.push(c); continue; }
                        match it.next() {
                            Some('%') => s.push('%'),
                            Some('f' | 'u') => if let Some(f) = files.first() { s.push_str(f); },
                            Some('F' | 'U') => {
                                for (idx, f) in files.iter().enumerate() {
                                    if idx > 0 { s.push(' '); }
                                    s.push_str(f);
                                }
                            }
                            Some(x) => { s.push('%'); s.push(x); }
                            None => s.push('%'),
                        }
                    }
                    out.push(s);
                }
            }
        }
        out
    }
}

/// Parses the [Desktop Entry] group. Returns None for entries that must not appear in a menu:
/// non-Application types, NoDisplay/Hidden, OnlyShowIn without HKOS, missing Name/Exec, or bad input.
pub fn parse(id: &str, text: &str) -> Option<Entry> {
    if text.len() > 64 * 1024 { return None; }
    let mut in_main = false; let mut seen_main = false;
    let (mut name, mut comment, mut exec, mut icon, mut cats, mut kw, mut ty) = (None, String::new(), None, String::new(), String::new(), String::new(), None);
    let (mut terminal, mut hidden, mut only_show) = (false, false, None::<String>);
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') { continue; }
        if l.starts_with('[') { in_main = l == "[Desktop Entry]"; if in_main { if seen_main { return None; } seen_main = true; } continue; }
        if !in_main { continue; }
        let Some((k, v)) = l.split_once('=') else { continue };
        let (k, v) = (k.trim(), unescape(v.trim()));
        match k {
            "Type" => ty = Some(v), "Name" => name = Some(v), "Comment" => comment = v,
            "Exec" => exec = Some(v), "Icon" => icon = v, "Categories" => cats = v, "Keywords" => kw = v,
            "Terminal" => terminal = v == "true", "NoDisplay" | "Hidden" => hidden |= v == "true",
            "OnlyShowIn" => only_show = Some(v), _ => {}
        }
    }
    if ty.as_deref() != Some("Application") || hidden { return None; }
    if let Some(o) = only_show { if !o.split(';').any(|d| d.eq_ignore_ascii_case("HKOS")) { return None; } }
    let name: String = name?.chars().filter(|c| !c.is_control()).take(80).collect();
    let exec = split_exec(&exec?)?;
    if name.is_empty() || exec.is_empty() { return None; }
    Some(Entry { id: String::from(id), name, comment: comment.chars().filter(|c| !c.is_control()).take(160).collect(), exec, icon, categories: cats.split(';').filter(|c| !c.is_empty()).map(String::from).collect(), keywords: kw.replace(';', " "), terminal })
}

fn unescape(v: &str) -> String {
    let mut o = String::new(); let mut it = v.chars();
    while let Some(c) = it.next() {
        if c != '\\' { o.push(c); continue; }
        match it.next() { Some('s') => o.push(' '), Some('n') => o.push('\n'), Some('t') => o.push('\t'), Some('r') => o.push('\r'), Some('\\') => o.push('\\'), Some(x) => { o.push('\\'); o.push(x); } None => o.push('\\') }
    }
    o
}

/// Exec value -> argv: honours double quotes and backslash escapes in quotes, preserves
/// `%f`, `%F`, `%u`, `%U`, and `%%` for `Entry::expand_exec`, and drops other field codes.
pub fn split_exec(s: &str) -> Option<Vec<String>> {
    let mut out = Vec::new(); let mut cur = String::new(); let (mut q, mut any) = (false, false);
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' => { q = !q; any = true; }
            '\\' if q => { cur.push(it.next()?); }
            c if c.is_whitespace() && !q => { if any || !cur.is_empty() { out.push(core::mem::take(&mut cur)); any = false; } }
            '%' => match it.next()? {
                '%' => cur.push_str("%%"),
                f @ ('f' | 'F' | 'u' | 'U') => { cur.push('%'); cur.push(f); }
                _ => {}
            },
            c => cur.push(c),
        }
    }
    if q { return None; }
    if any || !cur.is_empty() { out.push(cur); }
    out.retain(|a| !a.is_empty());
    Some(out)
}

/// HKOS Start sections (launcher::CATEGORIES): 2 Files, 3 Development, 4 System, else 1 All Apps only.
pub fn section(e: &Entry) -> usize {
    let has = |n: &str| e.categories.iter().any(|c| c == n);
    if has("Development") { 3 } else if has("System") || has("Settings") { 4 } else if has("FileManager") || has("Office") { 2 } else { 1 }
}

pub fn matches(e: &Entry, query: &str) -> bool {
    let cats = e.categories.join(" ");
    let hay = [e.name.as_str(), e.comment.as_str(), e.keywords.as_str(), e.id.as_str(), cats.as_str()];
    query.split_whitespace().all(|w| hay.iter().any(|h| h.to_ascii_lowercase().contains(&w.to_ascii_lowercase())))
}

/// PNG icon files to try, best size first (SVG/XPM are not decoded; the caller draws a letter tile).
pub fn icon_candidates(icon: &str) -> Vec<String> {
    if icon.is_empty() || icon.contains("..") { return Vec::new(); }
    if icon.starts_with('/') { return if icon.ends_with(".png") { alloc::vec![String::from(icon)] } else { Vec::new() }; }
    if icon.contains('/') { return Vec::new(); }
    let base = icon.strip_suffix(".png").unwrap_or(icon);
    let mut v: Vec<String> = ["48x48", "64x64", "32x32", "128x128", "256x256", "24x24"].iter().map(|s| format!("/usr/share/icons/hicolor/{}/apps/{}.png", s, base)).collect();
    v.push(format!("/usr/share/pixmaps/{}.png", base));
    v
}

/// Stable tile colour from the entry id, so an app keeps its colour when it has no icon.
pub fn tile_color(id: &str) -> u32 {
    const P: [u32; 6] = [0x2563EB, 0x7C3AED, 0x0891B2, 0x059669, 0xDB2777, 0xEA580C];
    P[(id.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619)) % 6) as usize]
}

#[cfg(test)] mod tests {
    use super::*;
    const GEDIT: &str = "[Desktop Entry]\nName=Text Editor\nName[de]=Texteditor\nComment=Edit text files\nExec=gedit %U\nIcon=org.gnome.gedit\nTerminal=false\nType=Application\nCategories=GNOME;GTK;Utility;TextEditor;Development;\nKeywords=Text;Plaintext;Write;\n[Desktop Action new-window]\nName=New Window\nExec=gedit --new-window\n";
    #[test] fn parses_real_style_entry() {
        let e = parse("org.gnome.gedit", GEDIT).unwrap();
        assert_eq!(e.name, "Text Editor"); assert_eq!(e.exec, ["gedit", "%U"]); assert_eq!(e.expand_exec(&[]), ["gedit"]); assert!(!e.terminal); assert_eq!(section(&e), 3);
        assert!(matches(&e, "plaintext")); assert!(matches(&e, "TEXT edit")); assert!(!matches(&e, "browser"));
    }
    #[test] fn hidden_and_non_apps_are_skipped() {
        assert!(parse("a", "[Desktop Entry]\nType=Application\nName=A\nExec=a\nNoDisplay=true\n").is_none());
        assert!(parse("a", "[Desktop Entry]\nType=Link\nName=A\nURL=x\n").is_none());
        assert!(parse("a", "[Desktop Entry]\nType=Application\nName=A\nExec=a\nOnlyShowIn=GNOME;\n").is_none());
        assert!(parse("a", "[Desktop Entry]\nType=Application\nName=A\n").is_none());
    }
    #[test] fn exec_quoting_and_field_codes() {
        assert_eq!(split_exec("\"/opt/My App/run\" --x %F 100%%").unwrap(), ["/opt/My App/run", "--x", "%F", "100%%"]);
        assert_eq!(split_exec("sh -c \"echo \\\"hi\\\"\"").unwrap(), ["sh", "-c", "echo \"hi\""]);
        assert!(split_exec("\"unterminated").is_none());
    }
    #[test] fn expand_exec_handles_spaces_quotes_percent_and_multiple_files() {
        let e = parse(
            "app",
            "[Desktop Entry]\nType=Application\nName=App\nExec=\"/opt/My App/run\" --msg \"it's ok\" %F 100%% %%f\nTerminal=true\n",
        ).unwrap();
        assert!(e.terminal);
        assert_eq!(
            e.expand_exec(&[]),
            ["/opt/My App/run", "--msg", "it's ok", "100%", "%f"]
        );
        assert_eq!(
            e.expand_exec(&["/tmp/a file.txt", "/tmp/bob's note.txt"]),
            ["/opt/My App/run", "--msg", "it's ok", "/tmp/a file.txt", "/tmp/bob's note.txt", "100%", "%f"]
        );
        let single = parse(
            "one",
            "[Desktop Entry]\nType=Application\nName=One\nExec=viewer --open=%f %u\n",
        ).unwrap();
        assert!(!single.terminal);
        assert_eq!(
            single.expand_exec(&["/tmp/first file.txt", "/tmp/second.txt"]),
            ["viewer", "--open=/tmp/first file.txt", "/tmp/first file.txt"]
        );
    }
    #[test] fn icon_paths_refuse_traversal() {
        assert!(icon_candidates("../../etc/x").is_empty());
        assert_eq!(icon_candidates("vlc")[0], "/usr/share/icons/hicolor/48x48/apps/vlc.png");
        assert_eq!(icon_candidates("/usr/share/x.png"), ["/usr/share/x.png"]);
        assert!(icon_candidates("/usr/share/x.svg").is_empty());
    }
}
