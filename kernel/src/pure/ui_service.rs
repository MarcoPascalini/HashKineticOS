// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Typed asynchronous UI service contract: unified authorized actions, cancellation tokens,
//! progress/completion/failure events, and bounded thread-safe queues shared by shell UI,
//! keyboard shortcuts, touch gestures, accessibility, and voice callers.
use alloc::{
    collections::{BTreeMap, VecDeque},
    format,
    string::String,
    sync::Arc,
    vec::Vec,
};
use core::{
    cell::UnsafeCell,
    ops::{Deref, DerefMut},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

use crate::authorization;
use crate::events::{EventBus, EventTopic};

/// Input modality that invoked a UI service action.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InvocationSource {
    ShellUi,
    KeyboardShortcut,
    TouchGesture,
    VoiceCommand,
    Accessibility,
}

/// Capability bits checked alongside UID policy for typed UI actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UiCapability {
    ShellNavigate = 0,
    WindowManage = 1,
    ReadFilesystem = 2,
    WriteFilesystem = 3,
    ManageProcesses = 4,
    SystemSettings = 5,
    SystemPower = 6,
    PackageAdmin = 7,
    SecurityAdmin = 8,
}

impl UiCapability {
    pub const fn bit(self) -> u32 { 1u32 << (self as u32) }
}

pub const DEFAULT_USER_CAPS: u32 = UiCapability::ShellNavigate.bit()
    | UiCapability::WindowManage.bit()
    | UiCapability::ReadFilesystem.bit()
    | UiCapability::WriteFilesystem.bit()
    | UiCapability::ManageProcesses.bit()
    | UiCapability::SystemSettings.bit();

pub const ALL_CAPS: u32 = DEFAULT_USER_CAPS
    | UiCapability::SystemPower.bit()
    | UiCapability::PackageAdmin.bit()
    | UiCapability::SecurityAdmin.bit();

/// Typed identifiers for asynchronous UI service actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UiActionId {
    OpenApp,
    CloseWindow,
    SwitchWorkspace,
    ToggleQuickSetting,
    SearchFiles,
    CopyFiles,
    DeleteFiles,
    RefreshDirectory,
    ApplyTheme,
    SetLocale,
    SetTextScale,
    KillProcess,
    InstallPackage,
    RemovePackage,
    CaptureSystemSnapshot,
    ReadAuditLog,
    SystemRestart,
    SystemShutdown,
    Custom(u16),
}

impl UiActionId {
    pub const fn required_capability(self) -> UiCapability {
        match self {
            Self::OpenApp | Self::SwitchWorkspace | Self::ToggleQuickSetting => UiCapability::ShellNavigate,
            Self::CloseWindow => UiCapability::WindowManage,
            Self::SearchFiles | Self::RefreshDirectory => UiCapability::ReadFilesystem,
            Self::CopyFiles | Self::DeleteFiles => UiCapability::WriteFilesystem,
            Self::ApplyTheme | Self::SetLocale | Self::SetTextScale | Self::Custom(_) => UiCapability::SystemSettings,
            Self::KillProcess => UiCapability::ManageProcesses,
            Self::InstallPackage | Self::RemovePackage => UiCapability::PackageAdmin,
            Self::CaptureSystemSnapshot | Self::ReadAuditLog => UiCapability::SecurityAdmin,
            Self::SystemRestart | Self::SystemShutdown => UiCapability::SystemPower,
        }
    }

    pub const fn requires_root(self) -> bool {
        matches!(
            self,
            Self::InstallPackage
                | Self::RemovePackage
                | Self::CaptureSystemSnapshot
                | Self::ReadAuditLog
                | Self::SystemRestart
                | Self::SystemShutdown
        )
    }

    pub const fn allowed_when_locked(self) -> bool {
        matches!(self, Self::SetTextScale | Self::SetLocale)
    }
}

/// Typed payload accompanying a `UiActionRequest`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiActionPayload {
    None,
    Text(String),
    Path(String),
    Transfer { src: String, dst: String },
    ProcessTarget { pid: u32, owner_uid: u32 },
    Setting { key: String, value: String },
    Numeric(i64),
}

/// Authenticated caller context propagated through every UI service invocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiSessionContext {
    pub session_id: u64,
    pub uid: u32,
    pub gid: u32,
    pub is_locked: bool,
    pub source: InvocationSource,
    pub granted_caps: u32,
}

impl UiSessionContext {
    pub const fn root(session_id: u64, source: InvocationSource) -> Self {
        Self { session_id, uid: 0, gid: 0, is_locked: false, source, granted_caps: ALL_CAPS }
    }
    pub const fn user(session_id: u64, uid: u32, gid: u32, source: InvocationSource) -> Self {
        Self { session_id, uid, gid, is_locked: false, source, granted_caps: DEFAULT_USER_CAPS }
    }
    pub const fn with_locked(mut self, locked: bool) -> Self { self.is_locked = locked; self }
    pub const fn with_caps(mut self, caps: u32) -> Self { self.granted_caps = caps; self }
    pub const fn with_source(mut self, source: InvocationSource) -> Self { self.source = source; self }
    pub const fn has_capability(&self, cap: UiCapability) -> bool {
        self.uid == 0 || (self.granted_caps & cap.bit()) != 0
    }
}

/// Structured errors returned by the UI service contract.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiServiceError {
    PermissionDenied { action: UiActionId, uid: u32, reason: &'static str },
    SessionLocked,
    QueueFull,
    InvalidPayload(&'static str),
    Cancelled,
    Internal(String),
}

impl UiSessionContext {
    /// Enforce session lock, capability, root-only, cross-user process, and `/home/.hkos` rules.
    pub fn authorize(&self, action: UiActionId, payload: &UiActionPayload) -> Result<(), UiServiceError> {
        if self.is_locked && !action.allowed_when_locked() {
            return Err(UiServiceError::SessionLocked);
        }
        let req_cap = action.required_capability();
        if !self.has_capability(req_cap) {
            return Err(UiServiceError::PermissionDenied {
                action,
                uid: self.uid,
                reason: "missing required UI capability",
            });
        }
        match action {
            UiActionId::SystemRestart | UiActionId::SystemShutdown => {
                if !authorization::system_power(self.uid) {
                    return Err(UiServiceError::PermissionDenied {
                        action, uid: self.uid, reason: "power transitions require root",
                    });
                }
            }
            UiActionId::CaptureSystemSnapshot => {
                if !authorization::system_snapshot(self.uid) {
                    return Err(UiServiceError::PermissionDenied {
                        action, uid: self.uid, reason: "system snapshots require root",
                    });
                }
            }
            UiActionId::ReadAuditLog => {
                if !authorization::audit_log_access(self.uid) {
                    return Err(UiServiceError::PermissionDenied {
                        action, uid: self.uid, reason: "audit log requires root",
                    });
                }
            }
            UiActionId::InstallPackage | UiActionId::RemovePackage => {
                if self.uid != 0 {
                    return Err(UiServiceError::PermissionDenied {
                        action, uid: self.uid, reason: "package administration requires root",
                    });
                }
            }
            UiActionId::KillProcess => match payload {
                UiActionPayload::ProcessTarget { owner_uid, .. } => {
                    if !authorization::process_control(self.uid, *owner_uid) {
                        return Err(UiServiceError::PermissionDenied {
                            action, uid: self.uid, reason: "cannot signal another user's process",
                        });
                    }
                }
                _ => return Err(UiServiceError::InvalidPayload("KillProcess requires ProcessTarget")),
            },
            _ => {}
        }
        match payload {
            UiActionPayload::Path(p) => {
                if !authorization::home_path_access(self.uid, p, None) {
                    return Err(UiServiceError::PermissionDenied {
                        action, uid: self.uid, reason: "path access denied by home policy",
                    });
                }
            }
            UiActionPayload::Transfer { src, dst } => {
                if !authorization::home_path_access(self.uid, src, None)
                    || !authorization::home_path_access(self.uid, dst, None)
                {
                    return Err(UiServiceError::PermissionDenied {
                        action, uid: self.uid, reason: "transfer path denied by home policy",
                    });
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// Queued asynchronous UI request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiActionRequest {
    pub request_id: u64,
    pub action: UiActionId,
    pub payload: UiActionPayload,
    pub session: UiSessionContext,
    pub submitted_ms: u64,
}

/// Lock-free cooperative cancellation token shared between UI caller and worker task.
#[derive(Clone, Debug)]
pub struct CancellationToken {
    cancelled: Arc<AtomicBool>,
}

impl CancellationToken {
    pub fn new() -> Self {
        Self { cancelled: Arc::new(AtomicBool::new(false)) }
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

impl Default for CancellationToken {
    fn default() -> Self { Self::new() }
}

/// Asynchronous lifecycle events emitted back to the UI thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiServiceEvent {
    Accepted { request_id: u64, action: UiActionId, source: InvocationSource },
    Progress { request_id: u64, done: u64, total: u64, detail: String },
    Completed { request_id: u64, action: UiActionId, summary: String },
    Cancelled { request_id: u64, action: UiActionId },
    Failed { request_id: u64, action: UiActionId, error: UiServiceError },
}

/// Minimal `no_std` spinlock for host-testable thread-safe queues.
struct PureLock<T> {
    locked: AtomicBool,
    value: UnsafeCell<T>,
}
unsafe impl<T: Send> Sync for PureLock<T> {}
unsafe impl<T: Send> Send for PureLock<T> {}

struct PureGuard<'a, T>(&'a PureLock<T>);
impl<T> PureLock<T> {
    const fn new(value: T) -> Self { Self { locked: AtomicBool::new(false), value: UnsafeCell::new(value) } }
    fn lock(&self) -> PureGuard<'_, T> {
        while self.locked.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
            while self.locked.load(Ordering::Relaxed) { core::hint::spin_loop(); }
        }
        PureGuard(self)
    }
}
impl<T> Deref for PureGuard<'_, T> { type Target = T; fn deref(&self) -> &T { unsafe { &*self.0.value.get() } } }
impl<T> DerefMut for PureGuard<'_, T> { fn deref_mut(&mut self) -> &mut T { unsafe { &mut *self.0.value.get() } } }
impl<T> Drop for PureGuard<'_, T> { fn drop(&mut self) { self.0.locked.store(false, Ordering::Release); } }

pub const MAX_PENDING_REQUESTS: usize = 64;
pub const MAX_PENDING_EVENTS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct UiServiceStats {
    pub pending_requests: usize,
    pub pending_events: usize,
    pub active_tokens: usize,
    pub submitted: u64,
    pub rejected: u64,
    pub completed: u64,
    pub cancelled: u64,
    pub failed: u64,
    pub dropped_events: u64,
}

struct BrokerState {
    max_requests: usize,
    max_events: usize,
    requests: VecDeque<(UiActionRequest, CancellationToken)>,
    events: VecDeque<UiServiceEvent>,
    tokens: BTreeMap<u64, CancellationToken>,
    submitted: u64,
    rejected: u64,
    completed: u64,
    cancelled: u64,
    failed: u64,
    dropped_events: u64,
}

impl BrokerState {
    fn push_event(&mut self, ev: UiServiceEvent) {
        if self.events.len() >= self.max_events {
            self.events.pop_front();
            self.dropped_events += 1;
        }
        self.events.push_back(ev);
    }
}

/// Thread-safe bounded broker decoupling UI callers from background service workers.
pub struct UiServiceBroker {
    next_id: AtomicU64,
    state: PureLock<BrokerState>,
}

impl UiServiceBroker {
    pub fn new(max_requests: usize, max_events: usize) -> Self {
        Self {
            next_id: AtomicU64::new(1),
            state: PureLock::new(BrokerState {
                max_requests: max_requests.max(1),
                max_events: max_events.max(1),
                requests: VecDeque::new(),
                events: VecDeque::new(),
                tokens: BTreeMap::new(),
                submitted: 0,
                rejected: 0,
                completed: 0,
                cancelled: 0,
                failed: 0,
                dropped_events: 0,
            }),
        }
    }

    pub fn with_defaults() -> Self {
        Self::new(MAX_PENDING_REQUESTS, MAX_PENDING_EVENTS)
    }

    /// Authorize and enqueue an asynchronous UI action without blocking the UI thread.
    pub fn submit(
        &self,
        session: UiSessionContext,
        action: UiActionId,
        payload: UiActionPayload,
        submitted_ms: u64,
    ) -> Result<(u64, CancellationToken), UiServiceError> {
        if let Err(err) = session.authorize(action, &payload) {
            self.state.lock().rejected += 1;
            return Err(err);
        }
        let mut g = self.state.lock();
        if g.requests.len() >= g.max_requests {
            g.rejected += 1;
            return Err(UiServiceError::QueueFull);
        }
        let request_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let token = CancellationToken::new();
        let req = UiActionRequest { request_id, action, payload, session, submitted_ms };
        g.requests.push_back((req, token.clone()));
        g.tokens.insert(request_id, token.clone());
        g.submitted += 1;
        g.push_event(UiServiceEvent::Accepted { request_id, action, source: session.source });
        Ok((request_id, token))
    }

    /// Cancel an in-flight or queued request by ID.
    pub fn cancel(&self, request_id: u64) -> bool {
        let g = self.state.lock();
        if let Some(tok) = g.tokens.get(&request_id) {
            tok.cancel();
            true
        } else {
            false
        }
    }

    /// Pop the next queued request for a background worker thread.
    pub fn pop_next_request(&self) -> Option<(UiActionRequest, CancellationToken)> {
        self.state.lock().requests.pop_front()
    }

    pub fn emit_progress(&self, request_id: u64, done: u64, total: u64, detail: impl Into<String>) {
        self.state.lock().push_event(UiServiceEvent::Progress {
            request_id, done, total, detail: detail.into(),
        });
    }

    pub fn emit_completed(&self, request_id: u64, action: UiActionId, summary: impl Into<String>) {
        let mut g = self.state.lock();
        g.tokens.remove(&request_id);
        g.completed += 1;
        g.push_event(UiServiceEvent::Completed { request_id, action, summary: summary.into() });
    }

    pub fn emit_cancelled(&self, request_id: u64, action: UiActionId) {
        let mut g = self.state.lock();
        g.tokens.remove(&request_id);
        g.cancelled += 1;
        g.push_event(UiServiceEvent::Cancelled { request_id, action });
    }

    pub fn emit_failed(&self, request_id: u64, action: UiActionId, error: UiServiceError) {
        let mut g = self.state.lock();
        g.tokens.remove(&request_id);
        g.failed += 1;
        g.push_event(UiServiceEvent::Failed { request_id, action, error });
    }

    /// Non-blocking drain of up to `max` service events for the UI thread.
    pub fn drain_events(&self, max: usize) -> Vec<UiServiceEvent> {
        let mut g = self.state.lock();
        let take = max.min(g.events.len());
        let mut out = Vec::with_capacity(take);
        for _ in 0..take {
            if let Some(ev) = g.events.pop_front() { out.push(ev); }
        }
        out
    }

    /// Pop and run one queued request with cooperative cancellation and progress callbacks.
    pub fn dispatch_one<F>(&self, handler: F) -> bool
    where
        F: FnOnce(&UiActionRequest, &CancellationToken, &dyn Fn(u64, u64, &str)) -> Result<String, UiServiceError>,
    {
        let Some((req, token)) = self.pop_next_request() else { return false; };
        if token.is_cancelled() {
            self.emit_cancelled(req.request_id, req.action);
            return true;
        }
        let rid = req.request_id;
        let progress = |done: u64, total: u64, detail: &str| {
            self.emit_progress(rid, done, total, detail);
        };
        match handler(&req, &token, &progress) {
            Ok(summary) => {
                if token.is_cancelled() {
                    self.emit_cancelled(rid, req.action);
                } else {
                    self.emit_completed(rid, req.action, summary);
                }
            }
            Err(UiServiceError::Cancelled) => self.emit_cancelled(rid, req.action),
            Err(err) => self.emit_failed(rid, req.action, err),
        }
        true
    }

    /// Mirror a `UiServiceEvent` onto the kernel `EventBus` under `EventTopic::UiService`.
    pub fn forward_event_to_bus(bus: &mut EventBus, now_ms: u64, ev: &UiServiceEvent) -> u64 {
        let (code, msg) = match ev {
            UiServiceEvent::Accepted { request_id, action, source } =>
                (*request_id, format!("accepted {:?} via {:?}", action, source)),
            UiServiceEvent::Progress { request_id, done, total, detail } =>
                (*request_id, format!("progress {}/{} {}", done, total, detail)),
            UiServiceEvent::Completed { request_id, action, summary } =>
                (*request_id, format!("completed {:?}: {}", action, summary)),
            UiServiceEvent::Cancelled { request_id, action } =>
                (*request_id, format!("cancelled {:?}", action)),
            UiServiceEvent::Failed { request_id, action, error } =>
                (*request_id, format!("failed {:?}: {:?}", action, error)),
        };
        bus.publish(now_ms, EventTopic::UiService, code, msg)
    }

    pub fn stats(&self) -> UiServiceStats {
        let g = self.state.lock();
        UiServiceStats {
            pending_requests: g.requests.len(),
            pending_events: g.events.len(),
            active_tokens: g.tokens.len(),
            submitted: g.submitted,
            rejected: g.rejected,
            completed: g.completed,
            cancelled: g.cancelled,
            failed: g.failed,
            dropped_events: g.dropped_events,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_uid_capabilities_lock_and_path_policies() {
        let broker = UiServiceBroker::with_defaults();
        let user = UiSessionContext::user(1, 1000, 1000, InvocationSource::ShellUi);
        let root = UiSessionContext::root(2, InvocationSource::KeyboardShortcut);

        // Root-only power & package & audit actions denied to regular user.
        assert!(matches!(
            broker.submit(user, UiActionId::SystemShutdown, UiActionPayload::None, 10),
            Err(UiServiceError::PermissionDenied { action: UiActionId::SystemShutdown, uid: 1000, .. })
        ));
        assert!(matches!(
            broker.submit(user, UiActionId::InstallPackage, UiActionPayload::Text("vim".into()), 11),
            Err(UiServiceError::PermissionDenied { .. })
        ));
        assert!(matches!(
            broker.submit(user, UiActionId::ReadAuditLog, UiActionPayload::None, 12),
            Err(UiServiceError::PermissionDenied { .. })
        ));
        assert!(broker.submit(root, UiActionId::SystemShutdown, UiActionPayload::None, 13).is_ok());

        // Cross-user KillProcess denied; own-user allowed.
        assert!(matches!(
            broker.submit(user, UiActionId::KillProcess, UiActionPayload::ProcessTarget { pid: 9, owner_uid: 1001 }, 14),
            Err(UiServiceError::PermissionDenied { .. })
        ));
        assert!(broker.submit(user, UiActionId::KillProcess, UiActionPayload::ProcessTarget { pid: 9, owner_uid: 1000 }, 15).is_ok());

        // /home/.hkos denied for non-root, allowed for root.
        assert!(matches!(
            broker.submit(user, UiActionId::DeleteFiles, UiActionPayload::Path("/home/.hkos/login".into()), 16),
            Err(UiServiceError::PermissionDenied { .. })
        ));
        assert!(broker.submit(root, UiActionId::DeleteFiles, UiActionPayload::Path("/home/.hkos/login".into()), 17).is_ok());

        // Locked session rejects general actions but allows accessibility text scale.
        let locked = user.with_locked(true);
        assert_eq!(
            broker.submit(locked, UiActionId::OpenApp, UiActionPayload::Text("files".into()), 18).unwrap_err(),
            UiServiceError::SessionLocked
        );
        assert!(broker.submit(locked, UiActionId::SetTextScale, UiActionPayload::Numeric(150), 19).is_ok());

        // Stripped capability denied.
        let no_write = user.with_caps(UiCapability::ReadFilesystem.bit());
        assert!(matches!(
            broker.submit(no_write, UiActionId::CopyFiles, UiActionPayload::Transfer { src: "/home/a".into(), dst: "/home/b".into() }, 20),
            Err(UiServiceError::PermissionDenied { .. })
        ));
    }

    #[test]
    fn propagates_progress_completion_and_forwards_to_event_bus() {
        let broker = UiServiceBroker::with_defaults();
        let sources = [
            InvocationSource::ShellUi,
            InvocationSource::KeyboardShortcut,
            InvocationSource::TouchGesture,
            InvocationSource::VoiceCommand,
        ];
        for (i, src) in sources.iter().enumerate() {
            let ctx = UiSessionContext::user(10, 1000, 1000, *src);
            broker.submit(ctx, UiActionId::CopyFiles, UiActionPayload::Transfer {
                src: "/home/alice/a.bin".into(),
                dst: "/home/alice/b.bin".into(),
            }, 100 + i as u64).unwrap();
        }
        assert!(broker.dispatch_one(|req, tok, progress| {
            assert_eq!(req.action, UiActionId::CopyFiles);
            assert!(!tok.is_cancelled());
            progress(50, 100, "halfway");
            progress(100, 100, "flushed");
            Ok(String::from("copied 100 bytes"))
        }));
        let events = broker.drain_events(32);
        assert!(events.iter().any(|e| matches!(e, UiServiceEvent::Accepted { source: InvocationSource::VoiceCommand, .. })));
        assert!(events.iter().any(|e| matches!(e, UiServiceEvent::Progress { done: 50, total: 100, .. })));
        assert!(events.iter().any(|e| matches!(e, UiServiceEvent::Completed { action: UiActionId::CopyFiles, .. })));

        let mut bus = EventBus::new();
        for ev in &events {
            UiServiceBroker::forward_event_to_bus(&mut bus, 200, ev);
        }
        assert_eq!(bus.since(0, Some(EventTopic::UiService), 64).len(), events.len());
    }

    #[test]
    fn cancellation_stops_queued_and_in_flight_actions() {
        let broker = UiServiceBroker::with_defaults();
        let ctx = UiSessionContext::user(1, 1000, 1000, InvocationSource::ShellUi);

        // Pre-dispatch cancellation skips handler completely.
        let (id1, _tok1) = broker.submit(ctx, UiActionId::SearchFiles, UiActionPayload::Text("*.rs".into()), 1).unwrap();
        assert!(broker.cancel(id1));
        let mut ran = false;
        assert!(broker.dispatch_one(|_, _, _| { ran = true; Ok(String::new()) }));
        assert!(!ran);

        // Mid-execution cancellation via token stops handler cleanly.
        let (id2, tok2) = broker.submit(ctx, UiActionId::SearchFiles, UiActionPayload::Text("*.txt".into()), 2).unwrap();
        assert!(broker.dispatch_one(|_, tok, progress| {
            progress(1, 10, "scanning");
            tok2.cancel();
            if tok.is_cancelled() { return Err(UiServiceError::Cancelled); }
            Ok(String::from("done"))
        }));
        let events = broker.drain_events(32);
        assert!(events.iter().any(|e| matches!(e, UiServiceEvent::Cancelled { request_id, .. } if *request_id == id1)));
        assert!(events.iter().any(|e| matches!(e, UiServiceEvent::Cancelled { request_id, .. } if *request_id == id2)));
        assert_eq!(broker.stats().active_tokens, 0);
    }

    #[test]
    fn bounded_queues_and_multithreaded_dispatch_are_safe() {
        let broker = Arc::new(UiServiceBroker::new(2, 4));
        let ctx = UiSessionContext::user(1, 1000, 1000, InvocationSource::TouchGesture);
        broker.submit(ctx, UiActionId::RefreshDirectory, UiActionPayload::Path("/home/alice".into()), 1).unwrap();
        broker.submit(ctx, UiActionId::RefreshDirectory, UiActionPayload::Path("/home/alice".into()), 2).unwrap();
        assert_eq!(
            broker.submit(ctx, UiActionId::RefreshDirectory, UiActionPayload::Path("/home/alice".into()), 3).unwrap_err(),
            UiServiceError::QueueFull
        );

        let worker_broker = Arc::clone(&broker);
        let handle = std::thread::spawn(move || {
            let mut processed = 0usize;
            while worker_broker.dispatch_one(|_, _, progress| {
                progress(1, 2, "step1");
                progress(2, 2, "step2");
                Ok(String::from("ok"))
            }) {
                processed += 1;
            }
            processed
        });
        assert_eq!(handle.join().unwrap(), 2);
        let st = broker.stats();
        assert_eq!(st.completed, 2);
        assert!(st.pending_events <= 4);
        assert!(st.dropped_events >= 1);
    }
}
