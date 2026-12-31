// Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
// Windows-Style Notifications Area (Action Center & Toast Queue) + Support Us One-Pager.

#[cfg(test)]
extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

pub const DEFAULT_MAX_NOTIFICATIONS: usize = 64;
pub const DEFAULT_MAX_TOASTS: usize = 4;
pub const DEFAULT_TOAST_TTL_INFO_MS: u64 = 4_500;
pub const DEFAULT_TOAST_TTL_WARNING_MS: u64 = 7_000;
pub const DEFAULT_UNDO_WINDOW_MS: u64 = 6_000;

/// Unified interaction state shared across all HKOS controls, progress tasks, and feedback surfaces.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum InteractionState {
    #[default]
    Normal,
    Hover,
    Focus,
    Active,
    Selected,
    Disabled,
    Busy,
    Error,
    Success,
}

impl InteractionState {
    /// Returns `true` when the element accepts pointer and keyboard activation.
    pub const fn is_interactive(self) -> bool {
        !matches!(self, Self::Disabled | Self::Busy)
    }

    pub const fn is_disabled(self) -> bool {
        matches!(self, Self::Disabled)
    }

    pub const fn is_busy(self) -> bool {
        matches!(self, Self::Busy)
    }

    pub const fn is_error(self) -> bool {
        matches!(self, Self::Error)
    }

    pub const fn is_focused(self) -> bool {
        matches!(self, Self::Focus)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Hover => "hover",
            Self::Focus => "focus",
            Self::Active => "active",
            Self::Selected => "selected",
            Self::Disabled => "disabled",
            Self::Busy => "busy",
            Self::Error => "error",
            Self::Success => "success",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedbackActionKind {
    Retry,
    Undo,
    Open,
    Cancel,
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToastAction {
    pub id: String,
    pub label: String,
    pub kind: FeedbackActionKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToastRecord {
    pub id: u64,
    pub shown_at_ms: u64,
    pub ttl_ms: Option<u64>,
    pub hovered: bool,
    pub action: Option<ToastAction>,
    pub acknowledged: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmationKind {
    Reversible,
    Destructive,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmationStatus {
    Pending,
    Confirmed,
    Cancelled,
    Undone,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmationPrompt {
    pub id: u64,
    pub title: String,
    pub body: String,
    pub kind: ConfirmationKind,
    pub confirm_label: String,
    pub cancel_label: String,
    pub undo_window_ms: Option<u64>,
    pub status: ConfirmationStatus,
    pub decided_at_ms: Option<u64>,
}

pub const GITHUB_SPONSORS: &str = "https://github.com/sponsors/MarcoPascalini";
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
    toast_meta: Vec<ToastRecord>,
    confirmations: Vec<ConfirmationPrompt>,
    muted_apps: Vec<String>,
    dnd: bool,
    next_id: u64,
    next_confirm_id: u64,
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
            toast_meta: Vec::new(),
            confirmations: Vec::new(),
            muted_apps: Vec::new(),
            dnd: false,
            next_id: 1,
            next_confirm_id: 1,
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
            self.toast_meta.clear();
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
        let ttl = match priority {
            NotifPriority::Info => Some(DEFAULT_TOAST_TTL_INFO_MS),
            NotifPriority::Warning => Some(DEFAULT_TOAST_TTL_WARNING_MS),
            NotifPriority::Critical => None,
        };
        self.push_with_options(app_id, title, body, priority, timestamp_ms, ttl, None)
    }

    /// Push a notification with explicit TTL and optional inline action (retry, undo, open, cancel).
    /// Critical alerts always remain sticky (`ttl_ms = None`) until explicitly acknowledged/dismissed.
    pub fn push_with_options(
        &mut self,
        app_id: &str,
        title: &str,
        body: &str,
        priority: NotifPriority,
        timestamp_ms: u64,
        ttl_ms: Option<u64>,
        action: Option<ToastAction>,
    ) -> Option<u64> {
        if self.is_app_muted(app_id) {
            return None;
        }
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1)?;

        if self.items.len() >= self.max_capacity {
            let removed = self.items.remove(0);
            self.toasts.retain(|&tid| tid != removed.id);
            self.toast_meta.retain(|m| m.id != removed.id);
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
                let evicted = self.toasts.remove(0);
                self.toast_meta.retain(|m| m.id != evicted);
            }
            let effective_ttl = if priority == NotifPriority::Critical { None } else { ttl_ms };
            self.toasts.push(id);
            self.toast_meta.push(ToastRecord {
                id,
                shown_at_ms: timestamp_ms,
                ttl_ms: effective_ttl,
                hovered: false,
                action,
                acknowledged: false,
            });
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
        self.toast_meta.retain(|m| m.id != id);
        if let Some(pos) = self.toasts.iter().position(|&tid| tid == id) {
            self.toasts.remove(pos);
            true
        } else {
            false
        }
    }

    pub fn toast_record(&self, id: u64) -> Option<&ToastRecord> {
        self.toast_meta.iter().find(|m| m.id == id)
    }

    /// Pause or resume auto-expiry while a user hovers over a toast.
    pub fn set_toast_hovered(&mut self, id: u64, hovered: bool, now_ms: u64) -> bool {
        if let Some(rec) = self.toast_meta.iter_mut().find(|m| m.id == id) {
            rec.hovered = hovered;
            if !hovered {
                rec.shown_at_ms = now_ms;
            }
            true
        } else {
            false
        }
    }

    /// Advance the nonblocking toast queue, auto-expiring non-critical, non-hovered toasts whose TTL elapsed.
    /// Returns the IDs of auto-expired toasts. Critical alerts are never auto-expired.
    pub fn tick_toasts(&mut self, now_ms: u64) -> Vec<u64> {
        let mut expired = Vec::new();
        for rec in &self.toast_meta {
            if rec.hovered {
                continue;
            }
            if let Some(ttl) = rec.ttl_ms {
                if now_ms.saturating_sub(rec.shown_at_ms) >= ttl {
                    expired.push(rec.id);
                }
            }
        }
        for &id in &expired {
            self.dismiss_toast(id);
        }
        expired
    }

    /// Trigger an inline toast action (e.g. Retry or Undo), dismissing non-critical toasts on activation.
    pub fn trigger_toast_action(&mut self, id: u64) -> Option<ToastAction> {
        let action = self.toast_meta.iter().find(|m| m.id == id)?.action.clone()?;
        let is_critical = self
            .items
            .iter()
            .find(|n| n.id == id)
            .map_or(false, |n| n.priority == NotifPriority::Critical);
        if !is_critical {
            self.dismiss_toast(id);
        }
        Some(action)
    }

    /// Return all active critical alerts that remain unacknowledged.
    pub fn active_critical_alerts(&self) -> Vec<&Notification> {
        self.toasts
            .iter()
            .filter_map(|&tid| {
                let rec = self.toast_meta.iter().find(|m| m.id == tid)?;
                if rec.acknowledged {
                    return None;
                }
                let n = self.items.iter().find(|n| n.id == tid)?;
                if n.priority == NotifPriority::Critical { Some(n) } else { None }
            })
            .collect()
    }

    pub fn has_unacknowledged_critical(&self) -> bool {
        !self.active_critical_alerts().is_empty()
    }

    /// Explicitly acknowledge and dismiss a critical alert toast.
    pub fn acknowledge_critical(&mut self, id: u64) -> bool {
        let is_crit = self
            .items
            .iter()
            .find(|n| n.id == id)
            .map_or(false, |n| n.priority == NotifPriority::Critical);
        if !is_crit {
            return false;
        }
        if let Some(rec) = self.toast_meta.iter_mut().find(|m| m.id == id) {
            rec.acknowledged = true;
        }
        self.mark_read(id)
    }

    /// Enqueue a reversible, destructive, or critical confirmation prompt.
    pub fn request_confirmation(
        &mut self,
        title: &str,
        body: &str,
        kind: ConfirmationKind,
        confirm_label: &str,
        cancel_label: &str,
        undo_window_ms: Option<u64>,
    ) -> u64 {
        let id = self.next_confirm_id;
        self.next_confirm_id = self.next_confirm_id.saturating_add(1);
        let eff_undo = match kind {
            ConfirmationKind::Reversible => undo_window_ms.or(Some(DEFAULT_UNDO_WINDOW_MS)),
            ConfirmationKind::Destructive | ConfirmationKind::Critical => None,
        };
        self.confirmations.push(ConfirmationPrompt {
            id,
            title: String::from(title),
            body: String::from(body),
            kind,
            confirm_label: String::from(confirm_label),
            cancel_label: String::from(cancel_label),
            undo_window_ms: eff_undo,
            status: ConfirmationStatus::Pending,
            decided_at_ms: None,
        });
        id
    }

    pub fn confirmation(&self, id: u64) -> Option<&ConfirmationPrompt> {
        self.confirmations.iter().find(|c| c.id == id)
    }

    pub fn pending_confirmations(&self) -> Vec<&ConfirmationPrompt> {
        self.confirmations
            .iter()
            .filter(|c| c.status == ConfirmationStatus::Pending)
            .collect()
    }

    pub fn confirm_prompt(&mut self, id: u64, now_ms: u64) -> bool {
        if let Some(c) = self.confirmations.iter_mut().find(|c| c.id == id && c.status == ConfirmationStatus::Pending) {
            c.status = ConfirmationStatus::Confirmed;
            c.decided_at_ms = Some(now_ms);
            true
        } else {
            false
        }
    }

    pub fn cancel_prompt(&mut self, id: u64, now_ms: u64) -> bool {
        if let Some(c) = self.confirmations.iter_mut().find(|c| c.id == id && c.status == ConfirmationStatus::Pending) {
            c.status = ConfirmationStatus::Cancelled;
            c.decided_at_ms = Some(now_ms);
            true
        } else {
            false
        }
    }

    pub fn can_undo_prompt(&self, id: u64, now_ms: u64) -> bool {
        let Some(c) = self.confirmations.iter().find(|c| c.id == id) else { return false; };
        if c.status != ConfirmationStatus::Confirmed {
            return false;
        }
        match (c.undo_window_ms, c.decided_at_ms) {
            (Some(win), Some(t0)) => now_ms.saturating_sub(t0) <= win,
            _ => false,
        }
    }

    pub fn undo_prompt(&mut self, id: u64, now_ms: u64) -> bool {
        if !self.can_undo_prompt(id, now_ms) {
            return false;
        }
        if let Some(c) = self.confirmations.iter_mut().find(|c| c.id == id) {
            c.status = ConfirmationStatus::Undone;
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
        self.toast_meta.clear();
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
    pub methods: [DonationMethod; 3],
}

pub fn support_us_page() -> SupportUsPage {
    SupportUsPage {
        title: "Support HashKineticOS",
        story: "HashKineticOS was created by Marco PASCALINI as a sole developer during his spare time while undergoing daily dialysis. Every donation helps keep development moving forward.",
        methods: [
            DonationMethod { label: "GitHub Sponsors", address: GITHUB_SPONSORS },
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
        assert_eq!(page.methods[0].address, "https://github.com/sponsors/MarcoPascalini");
        assert_eq!(page.methods[1].address, PAYPAL_DONATE);
        assert_eq!(page.methods[2].address, BTC_DONATE);
        assert_eq!(PAYPAL_DONATE, "marco@pascalini.com");
        assert_eq!(BTC_DONATE, "bc1qervn7xvnqsjrspy4m06jlad4626vckd4n3wcl5");
    }

    #[test]
    fn interaction_state_semantics() {
        assert!(InteractionState::Normal.is_interactive());
        assert!(InteractionState::Hover.is_interactive());
        assert!(InteractionState::Focus.is_focused());
        assert!(InteractionState::Error.is_error());
        assert!(!InteractionState::Disabled.is_interactive());
        assert!(!InteractionState::Busy.is_interactive());
        assert_eq!(InteractionState::Success.label(), "success");
    }

    #[test]
    fn toast_auto_expiry_hover_pause_and_critical_alert_distinction() {
        let mut nc = NotificationCenter::default();
        let info = nc.push("files", "Saved", "notes.txt", NotifPriority::Info, 1_000).unwrap();
        let warn = nc
            .push_with_options(
                "net",
                "Sync failed",
                "Offline",
                NotifPriority::Warning,
                1_000,
                Some(5_000),
                Some(ToastAction {
                    id: String::from("retry-sync"),
                    label: String::from("Retry"),
                    kind: FeedbackActionKind::Retry,
                }),
            )
            .unwrap();
        let crit = nc
            .push_with_options(
                "disk",
                "SMART Failure",
                "Backup immediately",
                NotifPriority::Critical,
                1_000,
                Some(100), // Ignored for critical alerts: must stay sticky!
                None,
            )
            .unwrap();

        assert!(nc.has_unacknowledged_critical());
        assert_eq!(nc.active_critical_alerts().len(), 1);

        // Hover pauses expiry on info toast.
        assert!(nc.set_toast_hovered(info, true, 5_000));
        assert!(nc.tick_toasts(5_600).is_empty());

        // Unhovering resets timer; warning toast expires at t=6_000, critical stays forever.
        assert!(nc.set_toast_hovered(info, false, 5_600));
        let expired = nc.tick_toasts(6_100);
        assert_eq!(expired, alloc::vec![warn]);
        assert!(nc.has_unacknowledged_critical());

        // Info expires after its resumed TTL; critical still remains until explicit ack.
        let expired2 = nc.tick_toasts(20_000);
        assert_eq!(expired2, alloc::vec![info]);
        assert_eq!(nc.active_toasts().len(), 1);
        assert_eq!(nc.active_toasts()[0].id, crit);
        assert!(nc.acknowledge_critical(crit));
        assert!(!nc.has_unacknowledged_critical());
        assert!(nc.active_toasts().is_empty());
    }

    #[test]
    fn inline_toast_action_and_reversible_confirmations() {
        let mut nc = NotificationCenter::default();
        let tid = nc
            .push_with_options(
                "pkg",
                "Install failed",
                "Checksum mismatch",
                NotifPriority::Warning,
                100,
                Some(5_000),
                Some(ToastAction {
                    id: String::from("retry-pkg"),
                    label: String::from("Retry"),
                    kind: FeedbackActionKind::Retry,
                }),
            )
            .unwrap();
        let act = nc.trigger_toast_action(tid).unwrap();
        assert_eq!(act.kind, FeedbackActionKind::Retry);
        assert!(nc.active_toasts().is_empty());

        let rev = nc.request_confirmation(
            "Move to Recycle Bin",
            "Move report.pdf?",
            ConfirmationKind::Reversible,
            "Move",
            "Cancel",
            Some(5_000),
        );
        let dest = nc.request_confirmation(
            "Format disk",
            "Erase all sectors?",
            ConfirmationKind::Destructive,
            "Format",
            "Cancel",
            Some(5_000),
        );
        assert_eq!(nc.pending_confirmations().len(), 2);

        assert!(nc.confirm_prompt(rev, 1_000));
        assert!(nc.can_undo_prompt(rev, 4_000));
        assert!(!nc.can_undo_prompt(rev, 6_500));
        assert!(nc.undo_prompt(rev, 4_500));
        assert_eq!(nc.confirmation(rev).unwrap().status, ConfirmationStatus::Undone);

        // Destructive confirmations cannot be undone even if undo_window_ms was supplied.
        assert!(nc.confirm_prompt(dest, 1_000));
        assert!(!nc.can_undo_prompt(dest, 1_001));
        assert!(!nc.undo_prompt(dest, 1_001));
    }
}
