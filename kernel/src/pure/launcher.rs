// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Start menu launcher model: the apps HKOS really ships, pinned order and search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum App { Files, Terminal, Settings, Documents, SystemInfo, BootLog, Network, Install, Updates, TaskManager, Programs, Devices, About, Browser, Photos, Paint, Writer, Calendar, Meetings, Music, Vlc, Winamp, Mirc, Whatsapp, Games, OpenOffice }
pub const ALL: [App; 26] = [App::Files, App::Documents, App::Terminal, App::Settings, App::SystemInfo, App::TaskManager, App::Programs, App::Devices, App::Network, App::BootLog, App::Install, App::Updates, App::About, App::Browser, App::Photos, App::Paint, App::Writer, App::Calendar, App::Meetings, App::Music, App::Vlc, App::Winamp, App::Mirc, App::Whatsapp, App::Games, App::OpenOffice];
pub const PINNED: [App; 6] = [App::Files, App::Terminal, App::Settings, App::Documents, App::SystemInfo, App::Browser];
impl App {
    pub fn name(self) -> &'static str { match self { App::Files => "Files", App::Terminal => "Kinetic Terminal", App::Settings => "Settings", App::Documents => "My Documents", App::SystemInfo => "System Information", App::BootLog => "Boot Log", App::Network => "My Network", App::Install => "Install HKOS", App::Updates => "HKOS Updates", App::TaskManager => "Task Manager", App::Programs => "Add/Remove Programs", App::Devices => "Device Center", App::Browser => "HKBrowser", App::About => "About HashKineticOS", App::Photos => "Photos", App::Paint => "Paint & Draw", App::Writer => "HK Writer", App::Calendar => "Calendar", App::Meetings => "Online Meetings", App::Music => "Music & YouTube", App::Vlc => "VLC Media Player", App::Winamp => "Winamp (Audacious)", App::Mirc => "mIRC (HexChat)", App::Whatsapp => "WhatsApp", App::Games => "Games & Arcade", App::OpenOffice => "OpenOffice" } }
    pub fn short(self) -> &'static str { match self { App::Terminal => "Terminal", App::SystemInfo => "System", App::Documents => "Documents", App::About => "About", App::Install => "Install", App::Updates => "Updates", App::Programs => "Programs", App::Devices => "Devices", App::Paint => "Paint", App::Vlc => "VLC", App::Winamp => "Winamp", App::Mirc => "mIRC", App::Games => "Games", a => a.name() } }
    fn keywords(self) -> &'static str { match self { App::Files => "explorer folders browse drives", App::Terminal => "shell command console prompt", App::Settings => "appearance blur opacity taskbar dock widgets developer", App::Documents => "files home", App::SystemInfo => "computer cpu memory hardware pci", App::BootLog => "startup diagnostics messages errors", App::Network => "ethernet ip dhcp internet", App::Install => "installer disk partition", App::Updates => "update upgrade rollback version signed", App::TaskManager => "processes cpu memory end kill running", App::Programs => "hk packages software install uninstall remove debian applications", App::Devices => "devices drivers hardware pnp usb pci audio gpu bluetooth", App::Browser => "internet web https browser chromium chrome", App::About => "version", App::Photos => "photos images pictures gallery viewer png jpg bmp", App::Paint => "draw paint sketch brush canvas art gimp", App::Writer => "write docs word processor text editor", App::Calendar => "calendar google sync ics caldav schedule events", App::Meetings => "meetings video call zoom meet jitsi teams webrtc", App::Music => "music audio youtube player mp3 listen", App::Vlc => "vlc video player movie media mp4 mkv", App::Winamp => "winamp music mp3 audio player audacious", App::Mirc => "mirc irc chat hexchat", App::Whatsapp => "whatsapp chat messaging web", App::Games => "games arcade suika minesweeper play", App::OpenOffice => "openoffice office writer calc docs spreadsheets" } }
}
/// Start menu sections: Home shows pinned apps and recent files; the rest filter the app list.
pub const CATEGORIES: [&str; 5] = ["Home", "All Apps", "Files", "Development", "System"];
pub fn in_category(app: App, cat: usize) -> bool {
    match cat { 2 => matches!(app, App::Files | App::Documents), 3 => matches!(app, App::Terminal | App::BootLog), 4 => matches!(app, App::Settings | App::SystemInfo | App::Network | App::Install | App::Updates | App::TaskManager | App::Programs | App::Devices | App::About | App::BootLog), _ => true }
}
/// Case-insensitive match on name, short name or keywords; every query word must match.
pub fn matches(app: App, query: &str) -> bool {
    let hay = [app.name(), app.short(), app.keywords()];
    query.split_whitespace().all(|w| hay.iter().any(|h| contains_ci(h, w)))
}
fn contains_ci(h: &str, n: &str) -> bool { let (h, n) = (h.as_bytes(), n.as_bytes()); n.is_empty() || h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n)) }
/// Apps whose name matches every word come first, then keyword-only matches (stable within each group).
pub fn search(query: &str) -> alloc::vec::Vec<App> {
    let mut v: alloc::vec::Vec<App> = ALL.iter().copied().filter(|a| matches(*a, query)).collect();
    v.sort_by_key(|a| !query.split_whitespace().all(|w| contains_ci(a.name(), w) || contains_ci(a.short(), w)));
    v
}
#[cfg(test)]
#[test] fn name_match_ranks_first() { assert_eq!(search("task")[0], App::TaskManager); assert!(search("task").contains(&App::Settings)); }
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn search_finds_by_name_and_keyword() {
        assert_eq!(search("term"), [App::Terminal]);
        assert_eq!(search("BLUR"), [App::Settings]);
        assert_eq!(search(""), ALL.to_vec());
        assert!(search("zzz").is_empty());
        assert_eq!(search("boot errors"), [App::BootLog]);
        let sys: alloc::vec::Vec<App> = ALL.iter().copied().filter(|a| in_category(*a, 4)).collect();
        assert!(sys.contains(&App::Settings) && !sys.contains(&App::Files));
        assert_eq!(ALL.iter().filter(|a| in_category(**a, 2)).count(), 2);
    }
    #[test] fn search_finds_daily_and_media_apps() {
        for q in ["winamp", "vlc", "mirc", "whatsapp", "photos", "draw", "calendar", "meetings", "games", "openoffice", "chromium"] {
            assert!(!search(q).is_empty(), "expected search hit for {}", q);
        }
    }
}
