// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Cross-process File Open/Save Picker & App Association Bridge (`HKUX-05-14`, `HKUX-05-19`).
//!
//! Provides:
//! - Unified `FilePickerRequest` / `FilePickerResult` / `FilePickerBroker` supporting Open,
//!   OpenMulti, and Save modes, extension filtering, overwrite confirmation, bounded per-user
//!   recent locations, `CallerPersona` path translation (Native/Posix/Windows), clean
//!   cancellation (no file created, no grants issued), and least-privilege `AccessGrant` tokens
//!   for sandboxed callers.
//! - `AppAssociationRegistry` with persistent default & Open-With handlers, explicit distinction
//!   between read-only preview vs executable launch, persona path translation, and safe argument
//!   quoting that rejects command-injection payloads in filenames.
//!
//! Pure `#![no_std]` + `alloc`: zero `unsafe`, zero panics.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::namespace::CallerPersona;

pub const MAX_RECENT_LOCATIONS: usize = 16;
pub const MAX_MULTI_SELECT: usize = 64;
pub const MAX_ASSOCIATIONS_PER_EXT: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerError {
    InvalidPath,
    ProtectedPathDenied,
    FilterMismatch,
    TooManySelections,
    UnsafeArgument,
    HandlerNotFound,
    ExecutionConsentRequired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerMode {
    Open,
    OpenMulti,
    Save,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileFilter {
    pub label: String,
    /// Lowercase extensions without leading dot (e.g. `"txt"`, `"png"`, or `"*"` for all).
    pub extensions: Vec<String>,
}

impl FileFilter {
    pub fn matches(&self, path: &str) -> bool {
        if self.extensions.is_empty() || self.extensions.iter().any(|e| e == "*") {
            return true;
        }
        let Some(ext) = extension_of(path) else {
            return false;
        };
        self.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext))
    }
}

pub fn extension_of(path: &str) -> Option<&str> {
    let base = path.rsplit('/').next().unwrap_or(path);
    let dot = base.rfind('.')?;
    if dot == 0 || dot + 1 >= base.len() {
        return None;
    }
    Some(&base[dot + 1..])
}

/// Validate and canonicalize a POSIX path for picker/launch use; denies `..`, NUL, control chars,
/// and non-root access to `/home/.hkos`.
pub fn validate_picker_path(raw: &str, caller_uid: u32) -> Result<String, PickerError> {
    if raw.is_empty() || raw.len() > 1024 {
        return Err(PickerError::InvalidPath);
    }
    if raw.bytes().any(|b| b == 0 || b < 0x20 || b == 0x7F) {
        return Err(PickerError::InvalidPath);
    }
    let norm_slashes = raw.replace('\\', "/");
    if !norm_slashes.starts_with('/') {
        return Err(PickerError::InvalidPath);
    }
    let mut segs: Vec<&str> = Vec::new();
    for seg in norm_slashes.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(PickerError::InvalidPath);
        }
        segs.push(seg);
    }
    if segs.is_empty() {
        return Err(PickerError::InvalidPath);
    }
    if caller_uid != 0
        && segs.len() >= 2
        && segs[0].eq_ignore_ascii_case("home")
        && segs[1].eq_ignore_ascii_case(".hkos")
    {
        return Err(PickerError::ProtectedPathDenied);
    }
    Ok(format!("/{}", segs.join("/")))
}

/// Translate a canonical HKOS path into the caller's ABI persona representation.
pub fn format_path_for_persona(canonical: &str, persona: CallerPersona) -> String {
    match persona {
        CallerPersona::Native | CallerPersona::Posix => String::from(canonical),
        CallerPersona::Windows => {
            let trimmed = canonical.trim_start_matches('/');
            let bytes = trimmed.as_bytes();
            if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'/' {
                let drive = (bytes[0] as char).to_ascii_uppercase();
                let rest = trimmed[3..].replace('/', "\\");
                format!("{}:\\{}", drive, rest)
            } else {
                let rest = trimmed.replace('/', "\\");
                format!("Z:\\{}", rest)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePickerRequest {
    pub caller_uid: u32,
    pub caller_pid: u32,
    pub persona: CallerPersona,
    pub sandboxed: bool,
    pub mode: PickerMode,
    pub title: String,
    pub initial_dir: String,
    pub default_name: Option<String>,
    pub filters: Vec<FileFilter>,
    pub require_overwrite_confirm: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectedFile {
    pub canonical_path: String,
    pub persona_path: String,
}

/// Least-privilege file access grant issued to a sandboxed caller only for explicitly selected files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessGrant {
    pub grant_id: u64,
    pub caller_uid: u32,
    pub caller_pid: u32,
    pub canonical_path: String,
    pub read: bool,
    pub write: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilePickerResult {
    Cancelled,
    NeedsOverwriteConfirmation { canonical_path: String },
    Selected { items: Vec<SelectedFile>, grants: Vec<AccessGrant> },
}

/// Cross-process File Open/Save Picker broker managing per-user recent locations and grants.
#[derive(Clone, Debug, Default)]
pub struct FilePickerBroker {
    next_grant_id: u64,
    recent_by_uid: BTreeMap<u32, Vec<String>>,
    active_grants: Vec<AccessGrant>,
}

impl FilePickerBroker {
    pub const fn new() -> Self {
        Self {
            next_grant_id: 1,
            recent_by_uid: BTreeMap::new(),
            active_grants: Vec::new(),
        }
    }

    pub fn recent_locations(&self, uid: u32) -> &[String] {
        self.recent_by_uid.get(&uid).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn grants(&self) -> &[AccessGrant] {
        &self.active_grants
    }

    pub fn revoke_grants_for_pid(&mut self, pid: u32) -> usize {
        let before = self.active_grants.len();
        self.active_grants.retain(|g| g.caller_pid != pid);
        before.saturating_sub(self.active_grants.len())
    }

    /// Cancel an active picker request cleanly: creates no file and issues zero access grants.
    pub fn cancel(&self) -> FilePickerResult {
        FilePickerResult::Cancelled
    }

    fn record_recent(&mut self, uid: u32, canonical_path: &str) {
        let dir = match canonical_path.rfind('/') {
            Some(0) | None => String::from("/"),
            Some(pos) => String::from(&canonical_path[..pos]),
        };
        let list = self.recent_by_uid.entry(uid).or_default();
        list.retain(|d| d != &dir);
        list.insert(0, dir);
        if list.len() > MAX_RECENT_LOCATIONS {
            list.truncate(MAX_RECENT_LOCATIONS);
        }
    }

    /// Complete a picker request with user-chosen candidate path(s).
    /// `target_exists` indicates whether the destination already exists (for Save overwrite checks);
    /// `overwrite_confirmed` must be `true` to proceed past `NeedsOverwriteConfirmation`.
    pub fn complete(
        &mut self,
        req: &FilePickerRequest,
        chosen_paths: &[&str],
        target_exists: bool,
        overwrite_confirmed: bool,
    ) -> Result<FilePickerResult, PickerError> {
        if chosen_paths.is_empty() {
            return Ok(FilePickerResult::Cancelled);
        }
        let max_sel = match req.mode {
            PickerMode::Open | PickerMode::Save => 1,
            PickerMode::OpenMulti => MAX_MULTI_SELECT,
        };
        if chosen_paths.len() > max_sel {
            return Err(PickerError::TooManySelections);
        }

        let mut canonicals = Vec::with_capacity(chosen_paths.len());
        for &raw in chosen_paths {
            let canon = validate_picker_path(raw, req.caller_uid)?;
            if !req.filters.is_empty() && !req.filters.iter().any(|f| f.matches(&canon)) {
                return Err(PickerError::FilterMismatch);
            }
            canonicals.push(canon);
        }

        if req.mode == PickerMode::Save
            && req.require_overwrite_confirm
            && target_exists
            && !overwrite_confirmed
        {
            return Ok(FilePickerResult::NeedsOverwriteConfirmation {
                canonical_path: canonicals[0].clone(),
            });
        }

        let mut items = Vec::with_capacity(canonicals.len());
        let mut grants = Vec::new();
        for canon in canonicals {
            self.record_recent(req.caller_uid, &canon);
            let persona_path = format_path_for_persona(&canon, req.persona);
            if req.sandboxed {
                let gid = self.next_grant_id.max(1);
                self.next_grant_id = gid.saturating_add(1);
                let grant = AccessGrant {
                    grant_id: gid,
                    caller_uid: req.caller_uid,
                    caller_pid: req.caller_pid,
                    canonical_path: canon.clone(),
                    read: true,
                    write: req.mode == PickerMode::Save,
                };
                self.active_grants.push(grant.clone());
                grants.push(grant);
            }
            items.push(SelectedFile { canonical_path: canon, persona_path });
        }

        Ok(FilePickerResult::Selected { items, grants })
    }
}

// ============================================================================
// HKUX-05-19: Explorer Open-With, Default Associations & Safe Launch Quoting
// ============================================================================

/// Distinguishes safe read-only preview from executable application launch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchAction {
    Preview,
    ExecuteApp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppHandler {
    pub app_id: String,
    pub display_name: String,
    pub exec_path: String,
    pub persona: CallerPersona,
    pub action: LaunchAction,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchPlan {
    pub app_id: String,
    pub exec_path: String,
    pub argv: Vec<String>,
    pub quoted_cmdline: String,
    pub persona: CallerPersona,
    pub action: LaunchAction,
}

/// Validate and quote a single argument for safe display/Win32 command-line handoff.
/// Strictly rejects NUL, CR/LF, and shell command-injection metacharacters (`;`, `|`, `&`,
/// backtick, `$(`, `<`, `>`).
pub fn safe_quote_arg(arg: &str) -> Result<String, PickerError> {
    if arg.is_empty() || arg.len() > 1024 {
        return Err(PickerError::UnsafeArgument);
    }
    if arg.bytes().any(|b| {
        b == 0
            || b == b'\r'
            || b == b'\n'
            || b < 0x20
            || b == 0x7F
            || matches!(b, b';' | b'|' | b'&' | b'`' | b'<' | b'>')
    }) || arg.contains("$(")
    {
        return Err(PickerError::UnsafeArgument);
    }
    let needs_quotes = arg.contains(' ') || arg.contains('"') || arg.contains('\t');
    if !needs_quotes {
        return Ok(String::from(arg));
    }
    let mut out = String::with_capacity(arg.len() + 4);
    out.push('"');
    for ch in arg.chars() {
        if ch == '"' {
            out.push_str("\\\"");
        } else {
            out.push(ch);
        }
    }
    out.push('"');
    Ok(out)
}

/// File association & Open-With registry with default persistence and safe launch planning.
#[derive(Clone, Debug, Default)]
pub struct AppAssociationRegistry {
    handlers: BTreeMap<String, AppHandler>,
    by_ext: BTreeMap<String, Vec<String>>,
    defaults: BTreeMap<String, String>,
}

impl AppAssociationRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_handler(&mut self, handler: AppHandler, extensions: &[&str]) {
        let id = handler.app_id.clone();
        self.handlers.insert(id.clone(), handler);
        for &ext in extensions {
            let key = ext.trim_start_matches('.').to_ascii_lowercase();
            let list = self.by_ext.entry(key.clone()).or_default();
            if !list.contains(&id) && list.len() < MAX_ASSOCIATIONS_PER_EXT {
                list.push(id.clone());
            }
            self.defaults.entry(key).or_insert_with(|| id.clone());
        }
    }

    pub fn set_default(&mut self, ext: &str, app_id: &str) -> Result<(), PickerError> {
        if !self.handlers.contains_key(app_id) {
            return Err(PickerError::HandlerNotFound);
        }
        let key = ext.trim_start_matches('.').to_ascii_lowercase();
        let list = self.by_ext.entry(key.clone()).or_default();
        if !list.iter().any(|x| x == app_id) && list.len() < MAX_ASSOCIATIONS_PER_EXT {
            list.push(String::from(app_id));
        }
        self.defaults.insert(key, String::from(app_id));
        Ok(())
    }

    pub fn open_with_candidates(&self, path: &str) -> Vec<&AppHandler> {
        let Some(ext) = extension_of(path) else {
            return Vec::new();
        };
        let key = ext.to_ascii_lowercase();
        let Some(ids) = self.by_ext.get(&key) else {
            return Vec::new();
        };
        ids.iter().filter_map(|id| self.handlers.get(id)).collect()
    }

    pub fn default_for_path(&self, path: &str) -> Option<&AppHandler> {
        let ext = extension_of(path)?.to_ascii_lowercase();
        let id = self.defaults.get(&ext)?;
        self.handlers.get(id)
    }

    /// Build a safe, injection-proof `LaunchPlan` for opening `file_path` with `app_id`
    /// (or the registered default when `app_id` is `None`).
    /// Executable launches require `explicit_exec_consent == true` when targeting executable extensions.
    pub fn plan_launch(
        &self,
        file_path: &str,
        caller_uid: u32,
        app_id: Option<&str>,
        explicit_exec_consent: bool,
    ) -> Result<LaunchPlan, PickerError> {
        let canonical = validate_picker_path(file_path, caller_uid)?;
        let _ = safe_quote_arg(&canonical)?;
        let handler = match app_id {
            Some(id) => self.handlers.get(id).ok_or(PickerError::HandlerNotFound)?,
            None => self.default_for_path(&canonical).ok_or(PickerError::HandlerNotFound)?,
        };
        let is_exec_ext = extension_of(&canonical).is_some_and(|e| {
            e.eq_ignore_ascii_case("exe")
                || e.eq_ignore_ascii_case("bat")
                || e.eq_ignore_ascii_case("cmd")
                || e.eq_ignore_ascii_case("sh")
                || e.eq_ignore_ascii_case("elf")
        });
        if is_exec_ext && handler.action == LaunchAction::ExecuteApp && !explicit_exec_consent {
            return Err(PickerError::ExecutionConsentRequired);
        }
        let target_arg = format_path_for_persona(&canonical, handler.persona);
        let quoted_exec = safe_quote_arg(&handler.exec_path)?;
        let quoted_target = safe_quote_arg(&target_arg)?;
        Ok(LaunchPlan {
            app_id: handler.app_id.clone(),
            exec_path: handler.exec_path.clone(),
            argv: vec![handler.exec_path.clone(), target_arg],
            quoted_cmdline: format!("{} {}", quoted_exec, quoted_target),
            persona: handler.persona,
            action: handler.action,
        })
    }

    /// Serialize default associations (`ext=app_id\n`) for atomic config persistence.
    pub fn serialize_defaults(&self) -> String {
        let mut out = String::new();
        for (ext, id) in &self.defaults {
            out.push_str(ext);
            out.push('=');
            out.push_str(id);
            out.push('\n');
        }
        out
    }

    /// Restore persisted default associations (ignoring unknown handlers cleanly).
    pub fn load_defaults(&mut self, text: &str) -> usize {
        let mut applied = 0usize;
        for line in text.lines() {
            if let Some((ext, id)) = line.split_once('=') {
                if self.set_default(ext.trim(), id.trim()).is_ok() {
                    applied += 1;
                }
            }
        }
        applied
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hkux_05_14_picker_open_save_overwrite_cancel_persona_and_sandbox_grants() {
        let mut broker = FilePickerBroker::new();
        let save_req = FilePickerRequest {
            caller_uid: 1000,
            caller_pid: 42,
            persona: CallerPersona::Windows,
            sandboxed: true,
            mode: PickerMode::Save,
            title: String::from("Save Document"),
            initial_dir: String::from("/home/user/Documents"),
            default_name: Some(String::from("report.txt")),
            filters: vec![FileFilter { label: String::from("Text"), extensions: vec![String::from("txt")] }],
            require_overwrite_confirm: true,
        };

        // Cancel leaves zero grants and zero recent entries
        assert_eq!(broker.cancel(), FilePickerResult::Cancelled);
        assert!(broker.grants().is_empty());
        assert!(broker.recent_locations(1000).is_empty());

        // Filter mismatch rejected
        assert_eq!(
            broker.complete(&save_req, &["/home/user/Documents/pic.png"], false, false),
            Err(PickerError::FilterMismatch)
        );
        // Non-root /home/.hkos denied
        assert_eq!(
            broker.complete(&save_req, &["/home/.hkos/login.txt"], false, false),
            Err(PickerError::ProtectedPathDenied)
        );

        // Existing target requires overwrite confirmation before issuing grant
        let res = broker.complete(&save_req, &["/home/user/Documents/report.txt"], true, false).unwrap();
        assert_eq!(
            res,
            FilePickerResult::NeedsOverwriteConfirmation {
                canonical_path: String::from("/home/user/Documents/report.txt")
            }
        );
        assert!(broker.grants().is_empty());

        // Confirmed Save translates to Windows persona and issues least-privilege RW grant
        let res2 = broker.complete(&save_req, &["/home/user/Documents/report.txt"], true, true).unwrap();
        match res2 {
            FilePickerResult::Selected { items, grants } => {
                assert_eq!(items.len(), 1);
                assert_eq!(items[0].persona_path, "Z:\\home\\user\\Documents\\report.txt");
                assert_eq!(grants.len(), 1);
                assert!(grants[0].read && grants[0].write);
            }
            other => panic!("expected Selected, got {:?}", other),
        }
        assert_eq!(broker.recent_locations(1000), &["/home/user/Documents"]);

        // OpenMulti issues read-only grants for sandboxed caller; exit revokes all
        let multi_req = FilePickerRequest {
            mode: PickerMode::OpenMulti,
            persona: CallerPersona::Posix,
            filters: vec![],
            ..save_req
        };
        let mres = broker
            .complete(&multi_req, &["/home/user/a.txt", "/home/user/b.png"], false, false)
            .unwrap();
        match mres {
            FilePickerResult::Selected { items, grants } => {
                assert_eq!(items.len(), 2);
                assert_eq!(grants.len(), 2);
                assert!(grants.iter().all(|g| g.read && !g.write));
            }
            other => panic!("expected Selected, got {:?}", other),
        }
        assert_eq!(broker.revoke_grants_for_pid(42), 3);
        assert!(broker.grants().is_empty());
    }

    #[test]
    fn hkux_05_19_associations_open_with_persistence_and_injection_rejection() {
        let mut reg = AppAssociationRegistry::new();
        reg.register_handler(
            AppHandler {
                app_id: String::from("hkos-preview"),
                display_name: String::from("HKOS Text Preview"),
                exec_path: String::from("/bin/preview"),
                persona: CallerPersona::Native,
                action: LaunchAction::Preview,
            },
            &["txt", "md"],
        );
        reg.register_handler(
            AppHandler {
                app_id: String::from("win-notepad"),
                display_name: String::from("Notepad (Win32)"),
                exec_path: String::from("C:\\Windows\\notepad.exe"),
                persona: CallerPersona::Windows,
                action: LaunchAction::ExecuteApp,
            },
            &["txt"],
        );
        reg.register_handler(
            AppHandler {
                app_id: String::from("win-runner"),
                display_name: String::from("Windows Runner"),
                exec_path: String::from("/bin/winrun"),
                persona: CallerPersona::Windows,
                action: LaunchAction::ExecuteApp,
            },
            &["exe"],
        );

        assert_eq!(reg.open_with_candidates("/home/user/a.txt").len(), 2);
        assert_eq!(reg.default_for_path("/home/user/a.txt").unwrap().app_id, "hkos-preview");

        // Switch default to Win32 handler, round-trip persistence, and verify persona + quoting
        reg.set_default("txt", "win-notepad").unwrap();
        let saved = reg.serialize_defaults();
        assert!(saved.contains("txt=win-notepad"));
        reg.set_default("txt", "hkos-preview").unwrap();
        assert_eq!(reg.load_defaults(&saved), 3);
        assert_eq!(reg.default_for_path("/home/user/my notes.txt").unwrap().app_id, "win-notepad");

        let plan = reg.plan_launch("/home/user/my notes.txt", 1000, None, false).unwrap();
        assert_eq!(plan.argv, vec!["C:\\Windows\\notepad.exe", "Z:\\home\\user\\my notes.txt"]);
        assert_eq!(plan.quoted_cmdline, "C:\\Windows\\notepad.exe \"Z:\\home\\user\\my notes.txt\"");

        // Command-injection payloads in filenames are strictly rejected
        for evil in [
            "/home/user/a;rm -rf /.txt",
            "/home/user/a|cat /etc/passwd.txt",
            "/home/user/$(whoami).txt",
            "/home/user/a&calc.txt",
        ] {
            assert_eq!(reg.plan_launch(evil, 1000, None, false), Err(PickerError::UnsafeArgument));
        }

        // Executable launch requires explicit execution consent
        assert_eq!(
            reg.plan_launch("/home/user/app.exe", 1000, None, false),
            Err(PickerError::ExecutionConsentRequired)
        );
        assert!(reg.plan_launch("/home/user/app.exe", 1000, None, true).is_ok());
    }
}
