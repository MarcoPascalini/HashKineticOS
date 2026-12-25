// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Unified Software Management Window, Software Home App Store, and Idle Background Update Scheduler.
//! Pure `no_std` + `alloc` logic (zero `unsafe`, checked arithmetic, no floats).

extern crate alloc;

use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Official HashKineticOS update endpoint checked for first/next-boot OS staging.
pub const OS_UPDATE_URL: &str = "https://hashkinetic.com/updates/";

/// Per-application notification policy managed from System Settings -> Software Management.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppNotifPolicy {
    AllowAll,
    Silent,
    Disabled,
}

impl AppNotifPolicy {
    pub fn next(self) -> Self {
        match self {
            Self::AllowAll => Self::Silent,
            Self::Silent => Self::Disabled,
            Self::Disabled => Self::AllowAll,
        }
    }
}

/// Origin repository or store for an application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreSource {
    LinuxRepo,
    AndroidStore,
    HashKineticStore,
}

impl StoreSource {
    pub fn endpoint(self) -> &'static str {
        match self {
            Self::LinuxRepo => "https://deb.debian.org/debian/",
            Self::AndroidStore => "https://f-droid.org/repo/",
            Self::HashKineticStore => "https://hashkinetic.com/store/",
        }
    }
}

/// Pricing model for Software Home store listings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PriceModel {
    Free,
    Paid {
        price_cents: u32,
        currency: &'static str,
    },
}

impl PriceModel {
    pub fn is_free(self) -> bool {
        matches!(self, Self::Free)
    }
}

/// An installed application entry shown in the Unified Software Management Window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledApp {
    pub id: String,
    pub name: String,
    pub version: String,
    pub available_version: Option<String>,
    pub source: StoreSource,
    pub notif: AppNotifPolicy,
    pub size_kb: u64,
}

/// Unified Software Management Window model (launched from System Settings).
#[derive(Debug, Default)]
pub struct SoftwareManagerView {
    apps: Vec<InstalledApp>,
}

impl SoftwareManagerView {
    pub fn new() -> Self {
        Self { apps: Vec::new() }
    }

    pub fn register_installed(&mut self, app: InstalledApp) -> Result<(), &'static str> {
        if self.apps.iter().any(|a| a.id == app.id) {
            return Err("already installed");
        }
        self.apps.push(app);
        Ok(())
    }

    pub fn list_apps(&self) -> &[InstalledApp] {
        &self.apps
    }

    pub fn uninstall(&mut self, id: &str) -> bool {
        if let Some(pos) = self.apps.iter().position(|a| a.id == id) {
            self.apps.remove(pos);
            true
        } else {
            false
        }
    }

    pub fn update_app(&mut self, id: &str) -> Result<&InstalledApp, &'static str> {
        let app = self.apps.iter_mut().find(|a| a.id == id).ok_or("not found")?;
        let next = app.available_version.take().ok_or("already up to date")?;
        app.version = next;
        Ok(app)
    }

    pub fn set_notif_policy(&mut self, id: &str, policy: AppNotifPolicy) -> bool {
        if let Some(app) = self.apps.iter_mut().find(|a| a.id == id) {
            app.notif = policy;
            true
        } else {
            false
        }
    }

    pub fn cycle_notif_policy(&mut self, id: &str) -> Option<AppNotifPolicy> {
        let app = self.apps.iter_mut().find(|a| a.id == id)?;
        app.notif = app.notif.next();
        Some(app.notif)
    }

    pub fn total_installed_kb(&self) -> Option<u64> {
        self.apps.iter().try_fold(0u64, |acc, a| acc.checked_add(a.size_kb))
    }

    pub fn launch_installed(&self, id: &str) -> Result<&InstalledApp, &'static str> {
        self.apps.iter().find(|a| a.id == id).ok_or("not installed")
    }
}

/// A browsable application listing in Software Home.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreListing {
    pub id: String,
    pub name: String,
    pub version: String,
    pub source: StoreSource,
    pub price: PriceModel,
    pub size_kb: u64,
    pub category: String,
}

/// Software Home App Store spanning Linux repos, Android stores, and the HashKinetic marketplace.
#[derive(Debug, Default)]
pub struct SoftwareHomeStore {
    catalog: Vec<StoreListing>,
}

impl SoftwareHomeStore {
    pub fn new() -> Self {
        Self { catalog: Vec::new() }
    }

    /// Pre-seeded catalog with offline-ready regular-user apps and developer tools.
    pub fn with_default_catalog() -> Self {
        let mut store = Self::new();
        let defaults: &[(&str, &str, &str, StoreSource, u64, &str)] = &[
            ("vlc", "VLC Media Player", "3.0.21", StoreSource::LinuxRepo, 45_000, "Media"),
            ("audacious", "Audacious (Winamp)", "4.2", StoreSource::LinuxRepo, 8_500, "Media"),
            ("chromium", "Chromium Browser", "130.0", StoreSource::LinuxRepo, 105_000, "Internet"),
            ("firefox", "Mozilla Firefox", "128.0", StoreSource::LinuxRepo, 95_000, "Internet"),
            ("thunderbird", "Mozilla Thunderbird", "128.0", StoreSource::LinuxRepo, 88_000, "Internet"),
            ("hexchat", "HexChat (mIRC)", "2.16.1", StoreSource::LinuxRepo, 6_400, "Internet"),
            ("gnome-mines", "Mines (Game)", "40.1", StoreSource::LinuxRepo, 2_800, "Games"),
            ("openoffice", "Apache OpenOffice", "4.1.15", StoreSource::LinuxRepo, 165_000, "Office"),
            ("mc", "Midnight Commander", "4.8.31", StoreSource::LinuxRepo, 4_200, "Utilities"),
            ("gimp", "GIMP", "2.10.38", StoreSource::LinuxRepo, 120_000, "Graphics"),
            ("p7zip", "7-Zip", "24.08", StoreSource::LinuxRepo, 3_800, "Utilities"),
            ("htop", "htop", "3.3.0", StoreSource::LinuxRepo, 1_200, "System"),
            ("vscode", "Visual Studio Code", "1.95.0", StoreSource::LinuxRepo, 140_000, "Developer"),
            ("android-studio", "Android Studio", "2024.2.1", StoreSource::HashKineticStore, 1_150_000, "Developer"),
            ("git", "Git", "2.47.0", StoreSource::LinuxRepo, 18_000, "Developer"),
            ("rust", "Rust/Cargo", "1.82.0", StoreSource::HashKineticStore, 320_000, "Developer"),
            ("python3", "Python 3", "3.12.7", StoreSource::LinuxRepo, 42_000, "Developer"),
            ("nodejs", "Node.js", "22.11.0", StoreSource::LinuxRepo, 68_000, "Developer"),
            ("dotnet-sdk", ".NET SDK", "8.0.403", StoreSource::LinuxRepo, 210_000, "Developer"),
        ];
        for &(id, name, version, source, size_kb, category) in defaults {
            store.add_listing(StoreListing {
                id: id.into(),
                name: name.into(),
                version: version.into(),
                source,
                price: PriceModel::Free,
                size_kb,
                category: category.into(),
            });
        }
        store
    }

    pub fn add_listing(&mut self, listing: StoreListing) {
        self.catalog.push(listing);
    }

    pub fn browse(
        &self,
        source: Option<StoreSource>,
        free_only: bool,
        query: &str,
    ) -> Vec<&StoreListing> {
        let q = query.to_ascii_lowercase();
        self.catalog
            .iter()
            .filter(|item| source.map_or(true, |s| item.source == s))
            .filter(|item| !free_only || item.price.is_free())
            .filter(|item| {
                q.is_empty()
                    || item.name.to_ascii_lowercase().contains(&q)
                    || item.category.to_ascii_lowercase().contains(&q)
            })
            .collect()
    }

    pub fn install(
        &self,
        id: &str,
        manager: &mut SoftwareManagerView,
        paid_receipt: bool,
    ) -> Result<(), &'static str> {
        let item = self.catalog.iter().find(|c| c.id == id).ok_or("listing not found")?;
        if !item.price.is_free() && !paid_receipt {
            return Err("payment required");
        }
        manager.register_installed(InstalledApp {
            id: item.id.clone(),
            name: item.name.clone(),
            version: item.version.clone(),
            available_version: None,
            source: item.source,
            notif: AppNotifPolicy::AllowAll,
            size_kb: item.size_kb,
        })
    }
}

/// Staging status for HashKineticOS system updates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OsUpdateState {
    UpToDate,
    StagedForNextBoot {
        version: String,
        url: &'static str,
    },
}

/// Record of an idle background app update dispatched to its origin source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateDispatch {
    pub app_id: String,
    pub source: StoreSource,
    pub target_version: String,
    pub endpoint: &'static str,
}

/// Idle background update scheduler for OS (next-boot staging) and per-source app updates.
#[derive(Debug)]
pub struct IdleUpdateScheduler {
    pub idle_threshold_ms: u64,
    pub os_version: String,
    pub os_state: OsUpdateState,
    pub dispatched_count: u64,
}

impl IdleUpdateScheduler {
    pub fn new(os_version: &str, idle_threshold_ms: u64) -> Self {
        Self {
            idle_threshold_ms,
            os_version: os_version.to_string(),
            os_state: OsUpdateState::UpToDate,
            dispatched_count: 0,
        }
    }

    pub fn check_os_update(&mut self, remote_version: &str) -> &OsUpdateState {
        if !remote_version.is_empty() && remote_version != self.os_version {
            self.os_state = OsUpdateState::StagedForNextBoot {
                version: remote_version.to_string(),
                url: OS_UPDATE_URL,
            };
        } else {
            self.os_state = OsUpdateState::UpToDate;
        }
        &self.os_state
    }

    pub fn is_idle(&self, idle_ms: u64, fullscreen_game: bool) -> bool {
        !fullscreen_game && idle_ms >= self.idle_threshold_ms
    }

    pub fn dispatch_idle_updates(
        &mut self,
        idle_ms: u64,
        fullscreen_game: bool,
        manager: &mut SoftwareManagerView,
    ) -> Vec<UpdateDispatch> {
        if !self.is_idle(idle_ms, fullscreen_game) {
            return Vec::new();
        }
        let pending: Vec<(String, StoreSource, String)> = manager
            .list_apps()
            .iter()
            .filter_map(|a| {
                a.available_version
                    .as_ref()
                    .map(|v| (a.id.clone(), a.source, v.clone()))
            })
            .collect();

        let mut out = Vec::new();
        for (id, source, target_version) in pending {
            if manager.update_app(&id).is_ok() {
                self.dispatched_count = self.dispatched_count.checked_add(1).unwrap_or(u64::MAX);
                out.push(UpdateDispatch {
                    app_id: id,
                    source,
                    target_version,
                    endpoint: source.endpoint(),
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_software_manager_list_update_notif_uninstall() {
        let mut mgr = SoftwareManagerView::new();
        mgr.register_installed(InstalledApp {
            id: "org.gimp.GIMP".into(),
            name: "GIMP".into(),
            version: "2.10.36".into(),
            available_version: Some("2.10.38".into()),
            source: StoreSource::LinuxRepo,
            notif: AppNotifPolicy::AllowAll,
            size_kb: 120_000,
        })
        .unwrap();

        assert_eq!(mgr.list_apps().len(), 1);
        assert_eq!(mgr.total_installed_kb(), Some(120_000));
        assert_eq!(mgr.cycle_notif_policy("org.gimp.GIMP"), Some(AppNotifPolicy::Silent));
        assert!(mgr.set_notif_policy("org.gimp.GIMP", AppNotifPolicy::Disabled));
        assert_eq!(mgr.list_apps()[0].notif, AppNotifPolicy::Disabled);

        let updated = mgr.update_app("org.gimp.GIMP").unwrap();
        assert_eq!(updated.version, "2.10.38");
        assert!(updated.available_version.is_none());

        assert!(mgr.uninstall("org.gimp.GIMP"));
        assert!(mgr.list_apps().is_empty());
    }

    #[test]
    fn test_software_home_store_browse_filter_install() {
        let mut store = SoftwareHomeStore::new();
        store.add_listing(StoreListing {
            id: "linux.vlc".into(),
            name: "VLC Media Player".into(),
            version: "3.0.21".into(),
            source: StoreSource::LinuxRepo,
            price: PriceModel::Free,
            size_kb: 45_000,
            category: "Media".into(),
        });
        store.add_listing(StoreListing {
            id: "android.signal".into(),
            name: "Signal".into(),
            version: "7.10".into(),
            source: StoreSource::AndroidStore,
            price: PriceModel::Free,
            size_kb: 62_000,
            category: "Messaging".into(),
        });
        store.add_listing(StoreListing {
            id: "hk.studio.pro".into(),
            name: "Kinetic Studio Pro".into(),
            version: "1.4.0".into(),
            source: StoreSource::HashKineticStore,
            price: PriceModel::Paid { price_cents: 1999, currency: "USD" },
            size_kb: 210_000,
            category: "Creative".into(),
        });

        assert_eq!(store.browse(None, true, "").len(), 2);
        assert_eq!(store.browse(Some(StoreSource::HashKineticStore), false, "studio").len(), 1);

        let mut mgr = SoftwareManagerView::new();
        assert_eq!(store.install("hk.studio.pro", &mut mgr, false), Err("payment required"));
        assert!(store.install("hk.studio.pro", &mut mgr, true).is_ok());
        assert!(store.install("linux.vlc", &mut mgr, false).is_ok());
        assert_eq!(mgr.list_apps().len(), 2);
    }

    #[test]
    fn test_idle_scheduler_os_stage_and_per_source_dispatch() {
        let mut sched = IdleUpdateScheduler::new("1.0.0", 300_000);
        assert_eq!(
            sched.check_os_update("1.1.0"),
            &OsUpdateState::StagedForNextBoot {
                version: "1.1.0".into(),
                url: OS_UPDATE_URL,
            }
        );

        let mut mgr = SoftwareManagerView::new();
        mgr.register_installed(InstalledApp {
            id: "linux.firefox".into(),
            name: "Firefox".into(),
            version: "128.0".into(),
            available_version: Some("129.0".into()),
            source: StoreSource::LinuxRepo,
            notif: AppNotifPolicy::AllowAll,
            size_kb: 95_000,
        })
        .unwrap();
        mgr.register_installed(InstalledApp {
            id: "hk.notes".into(),
            name: "HK Notes".into(),
            version: "1.0".into(),
            available_version: Some("1.1".into()),
            source: StoreSource::HashKineticStore,
            notif: AppNotifPolicy::Silent,
            size_kb: 12_000,
        })
        .unwrap();

        // Not idle yet, or blocked by fullscreen game.
        assert!(sched.dispatch_idle_updates(120_000, false, &mut mgr).is_empty());
        assert!(sched.dispatch_idle_updates(600_000, true, &mut mgr).is_empty());

        // Idle and not gaming: dispatches per-source updates.
        let dispatched = sched.dispatch_idle_updates(300_000, false, &mut mgr);
        assert_eq!(dispatched.len(), 2);
        assert_eq!(dispatched[0].source, StoreSource::LinuxRepo);
        assert_eq!(dispatched[0].endpoint, StoreSource::LinuxRepo.endpoint());
        assert_eq!(dispatched[1].source, StoreSource::HashKineticStore);
        assert_eq!(dispatched[1].endpoint, StoreSource::HashKineticStore.endpoint());
        assert_eq!(sched.dispatched_count, 2);
        assert_eq!(mgr.list_apps()[0].version, "129.0");
        assert_eq!(mgr.list_apps()[1].version, "1.1");
    }

    #[test]
    fn test_default_catalog_browse_install_and_launch() {
        let store = SoftwareHomeStore::with_default_catalog();
        assert_eq!(store.browse(None, true, "").len(), 19);
        assert_eq!(store.browse(None, true, "developer").len(), 7);

        let mut mgr = SoftwareManagerView::new();
        for id in ["vscode", "android-studio", "vlc", "openoffice"] {
            assert!(store.install(id, &mut mgr, false).is_ok(), "install failed for {}", id);
            let launched = mgr.launch_installed(id).expect("launch failed after install");
            assert_eq!(launched.id, id);
        }
        assert_eq!(mgr.list_apps().len(), 4);
        assert!(mgr.total_installed_kb().is_some());
        assert_eq!(mgr.launch_installed("nonexistent"), Err("not installed"));
    }
}
