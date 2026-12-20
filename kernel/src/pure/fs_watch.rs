// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Shared bounded directory-watch & live-refresh broker (`HKUX-05-15-E01`, `HKUX-05-15`).
//!
//! Fans out filesystem mutations (create, modify, delete, rename, mkdir, attrib) to:
//! - Linux `Inotify` subscribers (with `struct inotify_event` ABI encoding & `IN_Q_OVERFLOW`)
//! - Windows `FindFirstChangeNotificationA/W` subscribers (`FILE_NOTIFY_CHANGE_*` filtering)
//! - Desktop Explorer live-refresh generation counter
//!
//! Pure `#![no_std]` + `alloc`: strictly bounded watches & per-subscriber event queues,
//! overflow coalescing with explicit re-enumeration signaling, zero `unsafe`, zero panics.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::String;
use alloc::vec::Vec;

/// Hard cap on total registered directory watches across all subscribers.
pub const MAX_WATCHES: usize = 512;
/// Hard cap on queued events per subscriber before overflow coalescing triggers.
pub const MAX_EVENTS_PER_SUBSCRIBER: usize = 128;
/// Hard cap on concurrent watch subscribers.
pub const MAX_SUBSCRIBERS: usize = 256;

// Linux inotify event mask bits (uapi/linux/inotify.h).
pub const IN_MODIFY: u32 = 0x0000_0002;
pub const IN_ATTRIB: u32 = 0x0000_0004;
pub const IN_MOVED_FROM: u32 = 0x0000_0040;
pub const IN_MOVED_TO: u32 = 0x0000_0080;
pub const IN_CREATE: u32 = 0x0000_0100;
pub const IN_DELETE: u32 = 0x0000_0200;
pub const IN_DELETE_SELF: u32 = 0x0000_0400;
pub const IN_MOVE_SELF: u32 = 0x0000_0800;
pub const IN_Q_OVERFLOW: u32 = 0x0000_4000;
pub const IN_IGNORED: u32 = 0x0000_8000;
pub const IN_ISDIR: u32 = 0x4000_0000;

// Win32 FindFirstChangeNotification filter bits.
pub const FILE_NOTIFY_CHANGE_FILE_NAME: u32 = 0x0000_0001;
pub const FILE_NOTIFY_CHANGE_DIR_NAME: u32 = 0x0000_0002;
pub const FILE_NOTIFY_CHANGE_ATTRIBUTES: u32 = 0x0000_0004;
pub const FILE_NOTIFY_CHANGE_SIZE: u32 = 0x0000_0008;
pub const FILE_NOTIFY_CHANGE_LAST_WRITE: u32 = 0x0000_0010;
pub const FILE_NOTIFY_CHANGE_SECURITY: u32 = 0x0000_0040;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchError {
    InvalidPath,
    TooManyWatches,
    TooManySubscribers,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchEventKind {
    Create,
    Modify,
    Delete,
    RenameFrom,
    RenameTo,
    Mkdir,
    Attrib,
}

impl WatchEventKind {
    /// Translate to Linux inotify mask bits (adding `IN_ISDIR` when `is_dir` is true).
    pub const fn to_inotify_mask(self, is_dir: bool) -> u32 {
        let base = match self {
            Self::Create | Self::Mkdir => IN_CREATE,
            Self::Modify => IN_MODIFY,
            Self::Delete => IN_DELETE,
            Self::RenameFrom => IN_MOVED_FROM,
            Self::RenameTo => IN_MOVED_TO,
            Self::Attrib => IN_ATTRIB,
        };
        if is_dir { base | IN_ISDIR } else { base }
    }

    /// Translate to Win32 `FILE_NOTIFY_CHANGE_*` filter bits.
    pub const fn to_win32_filter(self, is_dir: bool) -> u32 {
        match self {
            Self::Create | Self::Delete | Self::RenameFrom | Self::RenameTo | Self::Mkdir => {
                if is_dir { FILE_NOTIFY_CHANGE_DIR_NAME } else { FILE_NOTIFY_CHANGE_FILE_NAME }
            }
            Self::Modify => FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE,
            Self::Attrib => FILE_NOTIFY_CHANGE_ATTRIBUTES | FILE_NOTIFY_CHANGE_SECURITY,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchEvent {
    pub seq: u64,
    pub watch_id: u64,
    pub kind: WatchEventKind,
    pub is_dir: bool,
    pub dir_path: String,
    pub name: String,
    pub cookie: u32,
    pub overflow: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchSpec {
    pub subscriber_id: u64,
    pub path: String,
    pub recursive: bool,
    /// Linux inotify mask filter (0 = accept all events).
    pub inotify_mask: u32,
    /// Win32 `FILE_NOTIFY_CHANGE_*` filter (0 = accept all events).
    pub win32_filter: u32,
}

/// Normalize a POSIX path by collapsing duplicate slashes and stripping trailing `/`.
pub fn normalize_path(raw: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for seg in raw.split('/') {
        match seg {
            "" | "." => {}
            ".." => { parts.pop(); }
            s => parts.push(s),
        }
    }
    if parts.is_empty() {
        String::from("/")
    } else {
        let mut out = String::new();
        for p in parts {
            out.push('/');
            out.push_str(p);
        }
        out
    }
}

/// Split a normalized path into `(parent_dir, entry_name)`.
pub fn split_parent_name(raw: &str) -> (String, String) {
    let norm = normalize_path(raw);
    if norm == "/" {
        return (String::from("/"), String::new());
    }
    match norm.rfind('/') {
        Some(0) => (String::from("/"), String::from(&norm[1..])),
        Some(pos) => (String::from(&norm[..pos]), String::from(&norm[pos + 1..])),
        None => (String::from("/"), norm),
    }
}

fn is_descendant_dir(watch_dir: &str, event_dir: &str) -> bool {
    if watch_dir == "/" {
        return event_dir.starts_with('/');
    }
    if event_dir == watch_dir {
        return true;
    }
    event_dir.starts_with(watch_dir)
        && event_dir.as_bytes().get(watch_dir.len()) == Some(&b'/')
}

/// Encode a Linux `struct inotify_event` (16-byte header + NUL-terminated 4-byte aligned name).
pub fn encode_inotify_event(wd: i32, mask: u32, cookie: u32, name: &str) -> Vec<u8> {
    let raw_name = name.as_bytes();
    let padded_len = if raw_name.is_empty() {
        0usize
    } else {
        (raw_name.len() + 1 + 3) & !3
    };
    let mut buf = alloc::vec![0u8; 16 + padded_len];
    buf[0..4].copy_from_slice(&wd.to_le_bytes());
    buf[4..8].copy_from_slice(&mask.to_le_bytes());
    buf[8..12].copy_from_slice(&cookie.to_le_bytes());
    buf[12..16].copy_from_slice(&(padded_len as u32).to_le_bytes());
    if !raw_name.is_empty() {
        buf[16..16 + raw_name.len()].copy_from_slice(raw_name);
    }
    buf
}

/// Bounded directory-watch broker shared across Native Explorer, Linux inotify, and Win32 watches.
#[derive(Clone, Debug)]
pub struct WatchBroker {
    next_watch_id: u64,
    next_seq: u64,
    next_cookie: u32,
    shell_generation: u64,
    watches: BTreeMap<u64, WatchSpec>,
    queues: BTreeMap<u64, VecDeque<WatchEvent>>,
    overflow_flags: BTreeMap<u64, bool>,
}

impl Default for WatchBroker {
    fn default() -> Self {
        Self::new()
    }
}

impl WatchBroker {
    pub const fn new() -> Self {
        Self {
            next_watch_id: 1,
            next_seq: 1,
            next_cookie: 1,
            shell_generation: 0,
            watches: BTreeMap::new(),
            queues: BTreeMap::new(),
            overflow_flags: BTreeMap::new(),
        }
    }

    pub const fn shell_generation(&self) -> u64 {
        self.shell_generation
    }

    pub fn watch_count(&self) -> usize {
        self.watches.len()
    }

    pub fn subscriber_count(&self) -> usize {
        self.queues.len()
    }

    pub fn add_watch(&mut self, mut spec: WatchSpec) -> Result<u64, WatchError> {
        if spec.path.is_empty() || !spec.path.starts_with('/') {
            return Err(WatchError::InvalidPath);
        }
        if self.watches.len() >= MAX_WATCHES {
            return Err(WatchError::TooManyWatches);
        }
        if !self.queues.contains_key(&spec.subscriber_id) && self.queues.len() >= MAX_SUBSCRIBERS {
            return Err(WatchError::TooManySubscribers);
        }
        spec.path = normalize_path(&spec.path);
        let id = self.next_watch_id;
        self.next_watch_id = self.next_watch_id.saturating_add(1);
        self.queues.entry(spec.subscriber_id).or_default();
        self.overflow_flags.entry(spec.subscriber_id).or_insert(false);
        self.watches.insert(id, spec);
        Ok(id)
    }

    pub fn update_watch_mask(&mut self, watch_id: u64, inotify_mask: u32) -> bool {
        if let Some(w) = self.watches.get_mut(&watch_id) {
            w.inotify_mask = inotify_mask;
            true
        } else {
            false
        }
    }

    pub fn remove_watch(&mut self, watch_id: u64) -> bool {
        self.watches.remove(&watch_id).is_some()
    }

    /// Remove all watches and queued events for `subscriber_id` (clean teardown on handle close).
    pub fn remove_subscriber(&mut self, subscriber_id: u64) -> usize {
        let before = self.watches.len();
        self.watches.retain(|_, w| w.subscriber_id != subscriber_id);
        self.queues.remove(&subscriber_id);
        self.overflow_flags.remove(&subscriber_id);
        before.saturating_sub(self.watches.len())
    }

    /// Emit a filesystem mutation event, fanning out to all matching watches with bounded queues.
    pub fn emit(&mut self, kind: WatchEventKind, path: &str, is_dir: bool, cookie: u32) -> usize {
        let norm = normalize_path(path);
        let (parent, name) = split_parent_name(&norm);
        self.shell_generation = self.shell_generation.saturating_add(1);
        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);

        let ino_bits = kind.to_inotify_mask(is_dir);
        let win_bits = kind.to_win32_filter(is_dir);
        let mut notified = 0usize;

        let matched: Vec<(u64, u64, String)> = self
            .watches
            .iter()
            .filter_map(|(&wid, w)| {
                let path_hit = if w.path == parent {
                    true
                } else if w.recursive && is_descendant_dir(&w.path, &parent) {
                    true
                } else {
                    w.path == norm && matches!(kind, WatchEventKind::Modify | WatchEventKind::Delete | WatchEventKind::Attrib)
                };
                if !path_hit {
                    return None;
                }
                if w.inotify_mask != 0 && (w.inotify_mask & ino_bits) == 0 {
                    return None;
                }
                if w.win32_filter != 0 && (w.win32_filter & win_bits) == 0 {
                    return None;
                }
                let ev_name = if w.path == norm { String::new() } else { name.clone() };
                Some((wid, w.subscriber_id, ev_name))
            })
            .collect();

        for (wid, sub_id, ev_name) in matched {
            let q = self.queues.entry(sub_id).or_default();
            if q.len() >= MAX_EVENTS_PER_SUBSCRIBER {
                self.overflow_flags.insert(sub_id, true);
                if let Some(back) = q.back_mut() {
                    back.overflow = true;
                }
            } else {
                q.push_back(WatchEvent {
                    seq,
                    watch_id: wid,
                    kind,
                    is_dir,
                    dir_path: parent.clone(),
                    name: ev_name,
                    cookie,
                    overflow: false,
                });
            }
            notified += 1;
        }
        notified
    }

    /// Emit a paired rename (`RenameFrom` + `RenameTo`) sharing a non-zero correlation cookie.
    pub fn emit_rename(&mut self, src: &str, dst: &str, is_dir: bool) -> (u32, usize) {
        let cookie = self.next_cookie.max(1);
        self.next_cookie = self.next_cookie.wrapping_add(1).max(1);
        let a = self.emit(WatchEventKind::RenameFrom, src, is_dir, cookie);
        let b = self.emit(WatchEventKind::RenameTo, dst, is_dir, cookie);
        (cookie, a + b)
    }

    pub fn has_pending(&self, subscriber_id: u64) -> bool {
        self.queues.get(&subscriber_id).is_some_and(|q| !q.is_empty())
            || self.overflow_flags.get(&subscriber_id).copied().unwrap_or(false)
    }

    /// Drain up to `max` queued events for `subscriber_id` and return `(events, overflowed)`.
    /// When `overflowed` is true, the caller must perform directory re-enumeration and the
    /// overflow latch is cleared once the queue is empty.
    pub fn drain_subscriber(&mut self, subscriber_id: u64, max: usize) -> (Vec<WatchEvent>, bool) {
        let mut out = Vec::new();
        if let Some(q) = self.queues.get_mut(&subscriber_id) {
            for _ in 0..max {
                if let Some(ev) = q.pop_front() {
                    out.push(ev);
                } else {
                    break;
                }
            }
        }
        let still_nonempty = self.queues.get(&subscriber_id).is_some_and(|q| !q.is_empty());
        let overflowed = if !still_nonempty {
            self.overflow_flags.insert(subscriber_id, false).unwrap_or(false)
        } else {
            self.overflow_flags.get(&subscriber_id).copied().unwrap_or(false)
        };
        (out, overflowed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hkux_05_15_fanout_linux_win32_recursive_and_rename_cookie() {
        let mut broker = WatchBroker::new();
        // Linux inotify subscriber watching /home/user/docs for create/delete/move
        let w_lin = broker
            .add_watch(WatchSpec {
                subscriber_id: 10,
                path: String::from("/home/user/docs/"),
                recursive: false,
                inotify_mask: IN_CREATE | IN_DELETE | IN_MOVED_FROM | IN_MOVED_TO,
                win32_filter: 0,
            })
            .unwrap();
        // Win32 recursive subscriber watching /home/user for file name + write changes
        let w_win = broker
            .add_watch(WatchSpec {
                subscriber_id: 20,
                path: String::from("/home/user"),
                recursive: true,
                inotify_mask: 0,
                win32_filter: FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE,
            })
            .unwrap();

        assert_eq!(broker.shell_generation(), 0);
        // Create file in /home/user/docs/notes.txt -> hits both Linux & recursive Win32
        assert_eq!(broker.emit(WatchEventKind::Create, "/home/user/docs/notes.txt", false, 0), 2);
        assert_eq!(broker.shell_generation(), 1);
        // Modify file -> filtered out for Linux (no IN_MODIFY), hits Win32 (LAST_WRITE)
        assert_eq!(broker.emit(WatchEventKind::Modify, "/home/user/docs/notes.txt", false, 0), 1);
        // Rename inside /home/user/docs -> paired cookie on both subscribers
        let (cookie, n) = broker.emit_rename("/home/user/docs/notes.txt", "/home/user/docs/final.txt", false);
        assert_ne!(cookie, 0);
        assert_eq!(n, 4);

        let (lin_evs, lin_ov) = broker.drain_subscriber(10, 16);
        assert!(!lin_ov);
        assert_eq!(lin_evs.len(), 3);
        assert_eq!(lin_evs[0].watch_id, w_lin);
        assert_eq!(lin_evs[0].kind, WatchEventKind::Create);
        assert_eq!(lin_evs[0].name, "notes.txt");
        assert_eq!(lin_evs[1].kind, WatchEventKind::RenameFrom);
        assert_eq!(lin_evs[2].kind, WatchEventKind::RenameTo);
        assert_eq!(lin_evs[1].cookie, cookie);
        assert_eq!(lin_evs[2].cookie, cookie);

        // Verify Linux struct inotify_event binary layout (16-byte header + 4-byte aligned name)
        let enc = encode_inotify_event(3, IN_CREATE, 0, "notes.txt");
        assert_eq!(enc.len(), 16 + 12); // 9 chars + NUL = 10 -> padded to 12
        assert_eq!(i32::from_le_bytes(enc[0..4].try_into().unwrap()), 3);
        assert_eq!(u32::from_le_bytes(enc[4..8].try_into().unwrap()), IN_CREATE);
        assert_eq!(u32::from_le_bytes(enc[12..16].try_into().unwrap()), 12);
        assert_eq!(&enc[16..25], b"notes.txt");
        assert_eq!(enc[25], 0);

        let (win_evs, win_ov) = broker.drain_subscriber(20, 16);
        assert!(!win_ov);
        assert_eq!(win_evs.len(), 4);
        assert_eq!(win_evs[0].watch_id, w_win);
        assert!(!broker.has_pending(10));
        assert!(!broker.has_pending(20));

        // Clean subscriber teardown frees watches & queues
        assert_eq!(broker.remove_subscriber(10), 1);
        assert_eq!(broker.remove_subscriber(20), 1);
        assert_eq!(broker.watch_count(), 0);
        assert_eq!(broker.subscriber_count(), 0);
    }

    #[test]
    fn hkux_05_15_bounded_queue_overflow_signals_reenumeration() {
        let mut broker = WatchBroker::new();
        let _w = broker
            .add_watch(WatchSpec {
                subscriber_id: 99,
                path: String::from("/tmp"),
                recursive: false,
                inotify_mask: 0,
                win32_filter: 0,
            })
            .unwrap();

        // Emit more events than MAX_EVENTS_PER_SUBSCRIBER
        for i in 0..(MAX_EVENTS_PER_SUBSCRIBER + 50) {
            let p = alloc::format!("/tmp/f{}.txt", i);
            broker.emit(WatchEventKind::Create, &p, false, 0);
        }
        assert!(broker.has_pending(99));
        let (evs, overflowed) = broker.drain_subscriber(99, MAX_EVENTS_PER_SUBSCRIBER * 2);
        assert_eq!(evs.len(), MAX_EVENTS_PER_SUBSCRIBER);
        assert!(overflowed, "overflow must signal re-enumeration");
        assert!(evs.last().unwrap().overflow);
        // After draining, overflow latch is cleared
        assert!(!broker.has_pending(99));
        let (evs2, ov2) = broker.drain_subscriber(99, 16);
        assert!(evs2.is_empty() && !ov2);

        // Invalid path rejected
        assert_eq!(
            broker.add_watch(WatchSpec {
                subscriber_id: 1,
                path: String::from("relative/path"),
                recursive: false,
                inotify_mask: 0,
                win32_filter: 0,
            }),
            Err(WatchError::InvalidPath)
        );
    }
}
