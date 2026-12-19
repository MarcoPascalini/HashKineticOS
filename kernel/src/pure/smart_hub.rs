//! Smart Hub (`Super+Space` Universal Launcher) — pure `no_std` + `alloc` logic
//! for instant file search, web navigation, AI assistant, and communication.

extern crate alloc;

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

pub const MAX_RECENT_QUERIES: usize = 16;
pub const MAX_QUERY_LEN: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HubIntent {
    LaunchApp(String),
    FindFile(String),
    OpenUrl(String),
    WebSearch(String),
    AskAi(String),
    MessageContact { contact: String, text: String },
    QuickCalc(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedAction {
    pub label: &'static str,
    pub target: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmartHub {
    pub open: bool,
    pub query: String,
    pub recent_queries: Vec<String>,
    pub pinned_actions: Vec<PinnedAction>,
    pub known_apps: Vec<String>,
    pub indexed_files: Vec<String>,
}

impl Default for SmartHub {
    fn default() -> Self {
        Self::new()
    }
}

impl SmartHub {
    pub fn new() -> Self {
        let pinned_actions = vec![
            PinnedAction { label: "Browser", target: "app://browser" },
            PinnedAction { label: "Explorer", target: "app://explorer" },
            PinnedAction { label: "Software Home", target: "app://software-home" },
            PinnedAction { label: "AI Assistant", target: "app://ai-assistant" },
            PinnedAction { label: "YouTube Player", target: "app://youtube-player" },
            PinnedAction { label: "Support Us", target: "app://support-us" },
        ];
        let known_apps = pinned_actions
            .iter()
            .map(|a| a.label.to_string())
            .collect();
        Self {
            open: false,
            query: String::new(),
            recent_queries: Vec::new(),
            pinned_actions,
            known_apps,
            indexed_files: Vec::new(),
        }
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    pub fn register_app(&mut self, name: &str) {
        let trimmed = name.trim();
        if !trimmed.is_empty()
            && !self
                .known_apps
                .iter()
                .any(|a| a.eq_ignore_ascii_case(trimmed))
        {
            self.known_apps.push(trimmed.to_string());
        }
    }

    pub fn index_file(&mut self, path: &str) {
        let trimmed = path.trim();
        if !trimmed.is_empty() && !self.indexed_files.iter().any(|f| f == trimmed) {
            self.indexed_files.push(trimmed.to_string());
        }
    }

    pub fn classify_query(&self, input: &str) -> Option<HubIntent> {
        let trimmed = clamp_str(input.trim(), MAX_QUERY_LEN);
        if trimmed.is_empty() {
            return None;
        }

        if starts_with_ignore_ascii_case(trimmed, "https://")
            || starts_with_ignore_ascii_case(trimmed, "http://")
        {
            return Some(HubIntent::OpenUrl(trimmed.to_string()));
        }

        if let Some(rest) = trimmed.strip_prefix('?') {
            let prompt = rest.trim();
            if !prompt.is_empty() {
                return Some(HubIntent::AskAi(prompt.to_string()));
            }
            return None;
        }

        if let Some(rest) = trimmed.strip_prefix('@') {
            let rest = rest.trim();
            if rest.is_empty() {
                return None;
            }
            let (contact, text) = match rest.find(char::is_whitespace) {
                Some(idx) => (rest[..idx].trim(), rest[idx..].trim()),
                None => (rest, ""),
            };
            if !contact.is_empty() {
                return Some(HubIntent::MessageContact {
                    contact: contact.to_string(),
                    text: text.to_string(),
                });
            }
            return None;
        }

        if let Some(rest) = trimmed.strip_prefix('=') {
            let expr = rest.trim();
            if !expr.is_empty() {
                return Some(HubIntent::QuickCalc(expr.to_string()));
            }
            return None;
        }

        if let Some(app) = self
            .known_apps
            .iter()
            .find(|a| a.eq_ignore_ascii_case(trimmed) || starts_with_ignore_ascii_case(a, trimmed))
        {
            return Some(HubIntent::LaunchApp(app.clone()));
        }

        if let Some(file) = self
            .indexed_files
            .iter()
            .find(|f| contains_ignore_ascii_case(f, trimmed))
        {
            return Some(HubIntent::FindFile(file.clone()));
        }

        Some(HubIntent::WebSearch(trimmed.to_string()))
    }

    pub fn submit(&mut self, input: &str) -> Option<HubIntent> {
        let trimmed = clamp_str(input.trim(), MAX_QUERY_LEN);
        let intent = self.classify_query(trimmed)?;
        self.query = trimmed.to_string();
        self.record_recent(trimmed);
        Some(intent)
    }

    pub fn pinned_actions(&self) -> &[PinnedAction] {
        &self.pinned_actions
    }

    pub fn recent_queries(&self) -> &[String] {
        &self.recent_queries
    }

    fn record_recent(&mut self, q: &str) {
        self.recent_queries.retain(|item| item != q);
        self.recent_queries.insert(0, q.to_string());
        if self.recent_queries.len() > MAX_RECENT_QUERIES {
            self.recent_queries.truncate(MAX_RECENT_QUERIES);
        }
    }
}

fn clamp_str(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    &s[..end]
}

fn starts_with_ignore_ascii_case(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len()
        && s.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

fn contains_ignore_ascii_case(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.len() > h.len() {
        return false;
    }
    let limit = h.len().saturating_sub(n.len());
    for i in 0..=limit {
        if let Some(end) = i.checked_add(n.len()) {
            if h[i..end].eq_ignore_ascii_case(n) {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_all_intents() {
        let mut hub = SmartHub::new();
        hub.index_file("/home/marco/notes/roadmap.md");

        assert_eq!(
            hub.classify_query("https://hashkinetic.org"),
            Some(HubIntent::OpenUrl("https://hashkinetic.org".into()))
        );
        assert_eq!(
            hub.classify_query("? explain virtio"),
            Some(HubIntent::AskAi("explain virtio".into()))
        );
        assert_eq!(
            hub.classify_query("@alice hello there"),
            Some(HubIntent::MessageContact {
                contact: "alice".into(),
                text: "hello there".into(),
            })
        );
        assert_eq!(
            hub.classify_query("= 21 * 2"),
            Some(HubIntent::QuickCalc("21 * 2".into()))
        );
        assert_eq!(
            hub.classify_query("browser"),
            Some(HubIntent::LaunchApp("Browser".into()))
        );
        assert_eq!(
            hub.classify_query("roadmap.md"),
            Some(HubIntent::FindFile("/home/marco/notes/roadmap.md".into()))
        );
        assert_eq!(
            hub.classify_query("rust osdev"),
            Some(HubIntent::WebSearch("rust osdev".into()))
        );
        assert_eq!(hub.classify_query("   "), None);
    }

    #[test]
    fn recent_history_is_bounded_and_deduped() {
        let mut hub = SmartHub::new();
        for i in 0..20usize {
            let q = alloc::format!("query-{i}");
            assert!(hub.submit(&q).is_some());
        }
        assert_eq!(hub.recent_queries().len(), MAX_RECENT_QUERIES);
        assert_eq!(hub.recent_queries()[0], "query-19");

        hub.submit("query-10");
        assert_eq!(hub.recent_queries().len(), MAX_RECENT_QUERIES);
        assert_eq!(hub.recent_queries()[0], "query-10");
    }

    #[test]
    fn pinned_actions_and_toggle() {
        let mut hub = SmartHub::new();
        assert!(!hub.open);
        hub.toggle();
        assert!(hub.open);
        let labels: Vec<&str> = hub.pinned_actions().iter().map(|p| p.label).collect();
        assert_eq!(
            labels,
            vec![
                "Browser",
                "Explorer",
                "Software Home",
                "AI Assistant",
                "YouTube Player",
                "Support Us",
            ]
        );
    }
}

/// Shared by drawing and pointer dispatch, including landscape layouts.
pub fn pinned_rect(panel:(i32,i32,i32,i32), index:usize)->(i32,i32,i32,i32) {
    let (x,y,w,h)=panel;
    let cols=if w<440 && h>=272 {2}else{3};
    let width=(w-36)/cols;
    let pitch=((h-146)/(6/cols)).clamp(24,52);
    (x+18+index as i32%cols*width,y+138+index as i32/cols*pitch,width-6,pitch-5)
}

#[test]
fn shortcuts_fit_and_do_not_overlap(){
    for (w,h) in [(280,304),(320,304),(440,250),(560,250),(560,220)] {
        for i in 0..6 {
            let (x,y,a,b)=pinned_rect((0,0,w,h),i);
            assert!(x>=0 && y>=0 && x+a<=w && y+b<=h);
            for j in 0..i {
                let (u,v,c,d)=pinned_rect((0,0,w,h),j);
                assert!(x+a<=u || u+c<=x || y+b<=v || v+d<=y);
            }
        }
    }
}

/// Zero selects the query field.
pub fn next_focus(current:usize,step:i32,count:usize)->usize {
    (current as i32+step).rem_euclid(count as i32+1) as usize
}
pub fn frame_pressure(previous:u8,elapsed_ms:u64)->u8 {
    match elapsed_ms {
        34.. =>previous.saturating_add(4).min(16),
        0..=19=>previous.saturating_sub(1),
        _=>previous,
    }
}
#[test]
fn keyboard_wrap_and_frame_recovery(){
    assert_eq!(next_focus(0,-1,6),6);
    assert_eq!(next_focus(6,1,6),0);
    assert_eq!(next_focus(1,2,6),3);
    let mut p=frame_pressure(frame_pressure(0,40),50);
    assert_eq!(p,8);
    assert_eq!(frame_pressure(p,25),8);
    for _ in 0..8 {p=frame_pressure(p,10)}
    assert_eq!(p,0);
}
