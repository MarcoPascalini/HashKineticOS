// Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
// Windows-Style Notifications Area (Action Center & Toast Queue) + Support Us One-Pager.

#[cfg(test)]
extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

pub const DEFAULT_MAX_NOTIFICATIONS: usize = 64;
pub const DEFAULT_MAX_TOASTS: usize = 4;

pub const PAYPAL_DONATE: &str = "marco@pascalini.com";
pub const BTC_DONATE: &str = "bc1qervn7xvnqsjrspy4m06jlad4626vckd4n3wcl5";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NotifPriority {
    Info,
    Warning,
    Critical,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    pub id: u64,
    pub app_id: String,
    pub title: String,
    pub body: String,
    pub priority: NotifPriority,
    pub timestamp_ms: u64,
    pub read: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationCenter {
    items: Vec<Notification>,
    toasts: Vec<u64>,
    muted_apps: Vec<String>,
    dnd: bool,
    next_id: u64,
    max_capacity: usize,
    max_toasts: usize,
}

impl Default for NotificationCenter {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_NOTIFICATIONS)
    }
}

impl NotificationCenter {
    pub fn new(max_capacity: usize) -> Self {
        Self {
            items: Vec::new(),
            toasts: Vec::new(),
            muted_apps: Vec::new(),
            dnd: false,
            next_id: 1,
            max_capacity: max_capacity.max(1),
            max_toasts: DEFAULT_MAX_TOASTS,
        }
    }

    pub fn is_dnd(&self) -> bool {
        self.dnd
    }

    pub fn set_dnd(&mut self, enabled: bool) {
        self.dnd = enabled;
        if enabled {
            self.toasts.clear();
        }
    }

    pub fn toggle_dnd(&mut self) -> bool {
        let next = !self.dnd;
        self.set_dnd(next);
        next
    }

    pub fn mute_app(&mut self, app_id: &str) {
        if !self.is_app_muted(app_id) {
            self.muted_apps.push(String::from(app_id));
        }
    }

    pub fn unmute_app(&mut self, app_id: &str) -> bool {
        if let Some(pos) = self.muted_apps.iter().position(|a| a == app_id) {
            self.muted_apps.remove(pos);
            true
        } else {
            false
        }
    }

    pub fn is_app_muted(&self, app_id: &str) -> bool {
        self.muted_apps.iter().any(|a| a == app_id)
    }

    /// Push a notification into the action center.
    /// Muted apps are dropped and return `None`.
    /// Under Do-Not-Disturb, non-critical notifications are stored silently (no toast);
    /// critical notifications still raise a toast.
    pub fn push(
        &mut self,
        app_id: &str,
        title: &str,
        body: &str,
        priority: NotifPriority,
        timestamp_ms: u64,
    ) -> Option<u64> {
        if self.is_app_muted(app_id) {
            return None;
        }
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1)?;

        if self.items.len() >= self.max_capacity {
            let removed = self.items.remove(0);
            self.toasts.retain(|&tid| tid != removed.id);
        }

        self.items.push(Notification {
            id,
            app_id: String::from(app_id),
            title: String::from(title),
            body: String::from(body),
            priority,
            timestamp_ms,
            read: false,
        });

        let show_toast = !self.dnd || priority == NotifPriority::Critical;
        if show_toast {
            if self.toasts.len() >= self.max_toasts {
                self.toasts.remove(0);
            }
            self.toasts.push(id);
        }

        Some(id)
    }

    pub fn items(&self) -> &[Notification] {
        &self.items
    }

    pub fn active_toasts(&self) -> Vec<&Notification> {
        self.toasts
            .iter()
            .filter_map(|&tid| self.items.iter().find(|n| n.id == tid))
            .collect()
    }

    pub fn dismiss_toast(&mut self, id: u64) -> bool {
        if let Some(pos) = self.toasts.iter().position(|&tid| tid == id) {
            self.toasts.remove(pos);
            true
        } else {
            false
        }
    }

    pub fn unread_count(&self) -> usize {
        self.items.iter().filter(|n| !n.read).count()
    }

    pub fn mark_read(&mut self, id: u64) -> bool {
        if let Some(n) = self.items.iter_mut().find(|n| n.id == id) {
            n.read = true;
            self.dismiss_toast(id);
            true
        } else {
            false
        }
    }

    pub fn dismiss(&mut self, id: u64) -> bool {
        self.dismiss_toast(id);
        if let Some(pos) = self.items.iter().position(|n| n.id == id) {
            self.items.remove(pos);
            true
        } else {
            false
        }
    }

    pub fn clear_all(&mut self) {
        self.items.clear();
        self.toasts.clear();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DonationMethod {
    pub label: &'static str,
    pub address: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupportUsPage {
    pub title: &'static str,
    pub story: &'static str,
    pub methods: [DonationMethod; 2],
}

pub fn support_us_page() -> SupportUsPage {
    SupportUsPage {
        title: "Support HashKineticOS",
        story: "HashKineticOS was created by Marco PASCALINI as a sole developer during his spare time while undergoing daily dialysis. Every donation helps keep development moving forward.",
        methods: [
            DonationMethod {
                label: "PayPal",
                address: PAYPAL_DONATE,
            },
            DonationMethod {
                label: "Bitcoin (BTC)",
                address: BTC_DONATE,
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_read_dismiss_and_clear() {
        let mut nc = NotificationCenter::new(3);
        let id1 = nc.push("sys", "Update", "Ready", NotifPriority::Info, 100).unwrap();
        let id2 = nc.push("mail", "Hello", "New message", NotifPriority::Warning, 200).unwrap();
        assert_eq!(nc.unread_count(), 2);
        assert_eq!(nc.active_toasts().len(), 2);

        assert!(nc.mark_read(id1));
        assert_eq!(nc.unread_count(), 1);
        assert_eq!(nc.active_toasts().len(), 1);

        assert!(nc.dismiss(id2));
        assert_eq!(nc.items().len(), 1);
        assert!(!nc.dismiss(999));

        nc.clear_all();
        assert!(nc.items().is_empty());
        assert!(nc.active_toasts().is_empty());
        assert_eq!(nc.unread_count(), 0);
    }

    #[test]
    fn dnd_and_per_app_mute_and_capacity() {
        let mut nc = NotificationCenter::new(2);
        nc.mute_app("noisy");
        assert!(nc.is_app_muted("noisy"));
        assert!(nc.push("noisy", "Spam", "Ignored", NotifPriority::Info, 10).is_none());

        assert!(nc.toggle_dnd());
        let id1 = nc.push("sys", "Bg", "Silent", NotifPriority::Info, 20).unwrap();
        assert!(nc.active_toasts().is_empty());
        let id2 = nc.push("sec", "Alert", "Critical!", NotifPriority::Critical, 30).unwrap();
        assert_eq!(nc.active_toasts().len(), 1);
        assert_eq!(nc.active_toasts()[0].id, id2);

        let id3 = nc.push("sys", "Third", "Evicts oldest", NotifPriority::Warning, 40).unwrap();
        assert_eq!(nc.items().len(), 2);
        assert!(!nc.items().iter().any(|n| n.id == id1));
        assert!(nc.items().iter().any(|n| n.id == id3));

        assert!(nc.unmute_app("noisy"));
        assert!(nc.push("noisy", "Back", "Allowed", NotifPriority::Info, 50).is_some());
    }

    #[test]
    fn support_us_page_details() {
        let page = support_us_page();
        assert!(page.title.contains("HashKineticOS"));
        assert!(page.story.contains("Marco PASCALINI"));
        assert!(page.story.contains("sole developer"));
        assert!(page.story.contains("daily dialysis"));
        assert_eq!(page.methods[0].address, PAYPAL_DONATE);
        assert_eq!(page.methods[1].address, BTC_DONATE);
        assert_eq!(PAYPAL_DONATE, "marco@pascalini.com");
        assert_eq!(BTC_DONATE, "bc1qervn7xvnqsjrspy4m06jlad4626vckd4n3wcl5");
    }
}
