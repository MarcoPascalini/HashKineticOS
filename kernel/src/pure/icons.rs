// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Original HKOS scalable vector-primitive icon pipeline and bounded LRU raster cache.
//! Icons are described in compact integer primitives on a 24x24 viewBox (0..=240 tenths)
//! so kernel binary size stays minimal while rasterizing cleanly at 16/24/32/48/96px.
use alloc::{vec, vec::Vec};

/// Standard logical icon sizes supported across shell, taskbar, explorer, and tiles.
pub const ICON_SIZES: [u16; 5] = [16, 24, 32, 48, 96];
pub const MIN_ICON_SIZE: u16 = 8;
pub const MAX_ICON_SIZE: u16 = 128;

pub const fn clamp_icon_size(size: u16) -> u16 {
    if size < MIN_ICON_SIZE { MIN_ICON_SIZE }
    else if size > MAX_ICON_SIZE { MAX_ICON_SIZE }
    else { size }
}

/// Snap an arbitrary requested size to the nearest standard logical icon size.
pub fn snap_icon_size(requested: u16) -> u16 {
    *ICON_SIZES
        .iter()
        .min_by_key(|&&s| requested.abs_diff(s))
        .unwrap_or(&24)
}

/// Canonical HKOS icon identifiers covering shell apps, devices, folders, files, and status badges.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum IconId {
    // Shell apps
    HkosLogo, Terminal, Files, Settings, TaskManager, Programs, Notes,
    Calculator, MediaPlayer, SoftwareHome, Search, Workspaces,
    // Devices & drives
    Computer, DriveInternal, DriveUsb, DriveOptical, DriveNetwork,
    Display, Audio, AudioMuted, NetworkWifi, NetworkEthernet, Battery,
    // Folders
    Folder, FolderOpen, FolderHome, RecycleBinEmpty, RecycleBinFull,
    // File types
    FileGeneric, FileText, FileCode, FileImage, FileAudio, FileVideo, FileArchive, FileExecutable,
    // Status badges & chrome
    StatusInfo, StatusSuccess, StatusWarning, StatusError, StatusLock, NotificationBell,
    // Guaranteed fallback
    Fallback,
}

impl IconId {
    pub const ALL: &'static [IconId] = &[
        Self::HkosLogo, Self::Terminal, Self::Files, Self::Settings, Self::TaskManager,
        Self::Programs, Self::Notes, Self::Calculator, Self::MediaPlayer, Self::SoftwareHome,
        Self::Search, Self::Workspaces, Self::Computer, Self::DriveInternal, Self::DriveUsb,
        Self::DriveOptical, Self::DriveNetwork, Self::Display, Self::Audio, Self::AudioMuted,
        Self::NetworkWifi, Self::NetworkEthernet, Self::Battery, Self::Folder, Self::FolderOpen,
        Self::FolderHome, Self::RecycleBinEmpty, Self::RecycleBinFull, Self::FileGeneric,
        Self::FileText, Self::FileCode, Self::FileImage, Self::FileAudio, Self::FileVideo,
        Self::FileArchive, Self::FileExecutable, Self::StatusInfo, Self::StatusSuccess,
        Self::StatusWarning, Self::StatusError, Self::StatusLock, Self::NotificationBell,
        Self::Fallback,
    ];

    /// Resolve a string resource name to an `IconId`, guaranteeing `IconId::Fallback` if missing.
    pub fn from_name(name: &str) -> Self {
        match name.trim() {
            "hkos" | "logo" | "start" => Self::HkosLogo,
            "terminal" | "console" => Self::Terminal,
            "files" | "explorer" => Self::Files,
            "settings" | "preferences" => Self::Settings,
            "task-manager" | "taskmgr" => Self::TaskManager,
            "programs" | "apps" => Self::Programs,
            "notes" | "editor" => Self::Notes,
            "calculator" | "calc" => Self::Calculator,
            "media" | "media-player" => Self::MediaPlayer,
            "software-home" | "store" => Self::SoftwareHome,
            "search" => Self::Search,
            "workspaces" => Self::Workspaces,
            "computer" | "my-computer" => Self::Computer,
            "drive" | "drive-internal" => Self::DriveInternal,
            "drive-usb" | "usb" => Self::DriveUsb,
            "drive-optical" | "cdrom" => Self::DriveOptical,
            "drive-network" => Self::DriveNetwork,
            "display" | "monitor" => Self::Display,
            "audio" | "sound" => Self::Audio,
            "audio-muted" => Self::AudioMuted,
            "wifi" | "network-wifi" => Self::NetworkWifi,
            "ethernet" | "network-ethernet" => Self::NetworkEthernet,
            "battery" => Self::Battery,
            "folder" => Self::Folder,
            "folder-open" => Self::FolderOpen,
            "folder-home" | "home" => Self::FolderHome,
            "recycle" | "trash" | "recycle-empty" => Self::RecycleBinEmpty,
            "recycle-full" | "trash-full" => Self::RecycleBinFull,
            "file" => Self::FileGeneric,
            "file-text" | "text" => Self::FileText,
            "file-code" | "code" => Self::FileCode,
            "file-image" | "image" => Self::FileImage,
            "file-audio" => Self::FileAudio,
            "file-video" => Self::FileVideo,
            "file-archive" | "archive" => Self::FileArchive,
            "file-exec" | "executable" => Self::FileExecutable,
            "info" | "status-info" => Self::StatusInfo,
            "success" | "status-success" => Self::StatusSuccess,
            "warning" | "status-warning" => Self::StatusWarning,
            "error" | "status-error" => Self::StatusError,
            "lock" | "status-lock" => Self::StatusLock,
            "bell" | "notifications" => Self::NotificationBell,
            _ => Self::Fallback,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconTone { Primary, Secondary, Accent, Highlight, Success, Warning, Error, OnAccent }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IconPalette {
    pub primary: u32,
    pub secondary: u32,
    pub accent: u32,
    pub highlight: u32,
    pub success: u32,
    pub warning: u32,
    pub error: u32,
    pub on_accent: u32,
}

impl IconPalette {
    pub const fn midnight() -> Self {
        Self {
            primary: 0xE6F0FF, secondary: 0x7A93B8, accent: 0x3A9BFF, highlight: 0x6FD3FF,
            success: 0x34D399, warning: 0xFBBF24, error: 0xF87171, on_accent: 0x0B1526,
        }
    }
    pub const fn daylight() -> Self {
        Self {
            primary: 0x18253A, secondary: 0x5A6E8A, accent: 0x146EE0, highlight: 0x3A9BFF,
            success: 0x15803D, warning: 0xB45309, error: 0xDC2626, on_accent: 0xFFFFFF,
        }
    }
    pub const fn high_contrast() -> Self {
        Self {
            primary: 0xFFFFFF, secondary: 0xD0D8E8, accent: 0xFFD800, highlight: 0x00F0FF,
            success: 0x00FF66, warning: 0xFFD800, error: 0xFF3355, on_accent: 0x000000,
        }
    }
    pub const fn color(&self, tone: IconTone) -> u32 {
        match tone {
            IconTone::Primary => self.primary,
            IconTone::Secondary => self.secondary,
            IconTone::Accent => self.accent,
            IconTone::Highlight => self.highlight,
            IconTone::Success => self.success,
            IconTone::Warning => self.warning,
            IconTone::Error => self.error,
            IconTone::OnAccent => self.on_accent,
        }
    }
    /// Compact FNV-1a hash of the palette for cache keying.
    pub const fn hash_key(&self) -> u32 {
        let vals = [
            self.primary, self.secondary, self.accent, self.highlight,
            self.success, self.warning, self.error, self.on_accent,
        ];
        let mut h: u32 = 0x811C_9DC5;
        let mut i = 0;
        while i < vals.len() {
            h ^= vals[i];
            h = h.wrapping_mul(0x0100_0193);
            i += 1;
        }
        h
    }
}

/// Compact integer vector primitive in a 0..=240 viewBox (tenths of a 24x24 grid).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VectorOp {
    FillRect { x: u8, y: u8, w: u8, h: u8, r: u8, tone: IconTone, a: u8 },
    StrokeRect { x: u8, y: u8, w: u8, h: u8, r: u8, sw: u8, tone: IconTone, a: u8 },
    FillCircle { cx: u8, cy: u8, r: u8, tone: IconTone, a: u8 },
    StrokeCircle { cx: u8, cy: u8, r: u8, sw: u8, tone: IconTone, a: u8 },
    Line { x0: u8, y0: u8, x1: u8, y1: u8, sw: u8, tone: IconTone, a: u8 },
    FillTri { x0: u8, y0: u8, x1: u8, y1: u8, x2: u8, y2: u8, tone: IconTone, a: u8 },
}

const fn fr(x: u8, y: u8, w: u8, h: u8, r: u8, tone: IconTone, a: u8) -> VectorOp {
    VectorOp::FillRect { x, y, w, h, r, tone, a }
}
const fn sr(x: u8, y: u8, w: u8, h: u8, r: u8, sw: u8, tone: IconTone, a: u8) -> VectorOp {
    VectorOp::StrokeRect { x, y, w, h, r, sw, tone, a }
}
const fn fc(cx: u8, cy: u8, r: u8, tone: IconTone, a: u8) -> VectorOp {
    VectorOp::FillCircle { cx, cy, r, tone, a }
}
const fn sc(cx: u8, cy: u8, r: u8, sw: u8, tone: IconTone, a: u8) -> VectorOp {
    VectorOp::StrokeCircle { cx, cy, r, sw, tone, a }
}
const fn ln(x0: u8, y0: u8, x1: u8, y1: u8, sw: u8, tone: IconTone, a: u8) -> VectorOp {
    VectorOp::Line { x0, y0, x1, y1, sw, tone, a }
}
const fn ft(x0: u8, y0: u8, x1: u8, y1: u8, x2: u8, y2: u8, tone: IconTone, a: u8) -> VectorOp {
    VectorOp::FillTri { x0, y0, x1, y1, x2, y2, tone, a }
}

use IconTone as T;

pub static FALLBACK_OPS: &[VectorOp] = &[
    sr(24, 24, 192, 192, 36, 16, T::Secondary, 255),
    fr(60, 60, 120, 120, 20, T::Accent, 72),
    ln(82, 82, 158, 158, 16, T::Primary, 230),
    ln(158, 82, 82, 158, 16, T::Primary, 230),
];

/// Return the vector primitive sequence for `id` (never empty).
pub fn ops_for(id: IconId) -> &'static [VectorOp] {
    match id {
        IconId::HkosLogo => const { &[
            fr(20, 20, 200, 200, 48, T::Accent, 255),
            fr(56, 56, 26, 128, 10, T::OnAccent, 255),
            fr(158, 56, 26, 128, 10, T::OnAccent, 255),
            fr(72, 108, 96, 24, 10, T::Highlight, 255),
        ] },
        IconId::Terminal => const { &[
            fr(20, 34, 200, 172, 26, T::Secondary, 60),
            sr(20, 34, 200, 172, 26, 16, T::Primary, 255),
            ln(56, 86, 98, 118, 16, T::Highlight, 255),
            ln(98, 118, 56, 150, 16, T::Highlight, 255),
            ln(114, 150, 176, 150, 16, T::Accent, 255),
        ] },
        IconId::Files | IconId::Folder => const { &[
            fr(20, 44, 88, 36, 14, T::Accent, 255),
            fr(20, 68, 200, 134, 22, T::Accent, 220),
            fr(20, 96, 200, 106, 22, T::Highlight, 190),
        ] },
        IconId::FolderOpen => const { &[
            fr(20, 44, 84, 34, 12, T::Accent, 220),
            fr(20, 66, 196, 120, 18, T::Secondary, 140),
            fr(28, 102, 196, 96, 20, T::Highlight, 235),
        ] },
        IconId::FolderHome => const { &[
            fr(20, 46, 84, 34, 12, T::Accent, 255),
            fr(20, 70, 200, 130, 22, T::Accent, 220),
            ft(120, 94, 78, 132, 162, 132, T::OnAccent, 255),
            fr(92, 130, 56, 46, 6, T::OnAccent, 255),
        ] },
        IconId::Settings => const { &[
            sc(120, 120, 64, 22, T::Primary, 255),
            fc(120, 120, 28, T::Accent, 255),
            fr(108, 20, 24, 32, 8, T::Primary, 255),
            fr(108, 188, 24, 32, 8, T::Primary, 255),
            fr(20, 108, 32, 24, 8, T::Primary, 255),
            fr(188, 108, 32, 24, 8, T::Primary, 255),
        ] },
        IconId::TaskManager => const { &[
            sr(20, 32, 200, 176, 24, 16, T::Primary, 255),
            ln(40, 140, 82, 140, 14, T::Highlight, 255),
            ln(82, 140, 106, 76, 14, T::Success, 255),
            ln(106, 76, 138, 164, 14, T::Success, 255),
            ln(138, 164, 164, 114, 14, T::Highlight, 255),
            ln(164, 114, 200, 114, 14, T::Highlight, 255),
        ] },
        IconId::Programs | IconId::Workspaces => const { &[
            fr(26, 26, 82, 82, 18, T::Accent, 255),
            fr(132, 26, 82, 82, 18, T::Highlight, 220),
            fr(26, 132, 82, 82, 18, T::Secondary, 220),
            sr(132, 132, 82, 82, 18, 14, T::Primary, 255),
        ] },
        IconId::Notes => const { &[
            fr(36, 22, 168, 196, 22, T::Warning, 45),
            sr(36, 22, 168, 196, 22, 14, T::Primary, 255),
            ln(68, 76, 172, 76, 12, T::Accent, 255),
            ln(68, 118, 172, 118, 12, T::Secondary, 230),
            ln(68, 160, 140, 160, 12, T::Secondary, 230),
        ] },
        IconId::Calculator => const { &[
            sr(38, 20, 164, 200, 22, 14, T::Primary, 255),
            fr(60, 42, 120, 42, 10, T::Highlight, 220),
            fc(78, 116, 14, T::Primary, 240), fc(120, 116, 14, T::Primary, 240),
            fc(162, 116, 14, T::Accent, 255), fc(78, 164, 14, T::Primary, 240),
            fc(120, 164, 14, T::Primary, 240), fc(162, 164, 14, T::Accent, 255),
        ] },
        IconId::MediaPlayer => const { &[
            sc(120, 120, 92, 16, T::Accent, 255),
            ft(96, 74, 96, 166, 172, 120, T::Highlight, 255),
        ] },
        IconId::SoftwareHome => const { &[
            sr(32, 66, 176, 146, 24, 16, T::Accent, 255),
            sc(120, 66, 40, 14, T::Highlight, 255),
            fr(68, 112, 104, 62, 14, T::Accent, 180),
        ] },
        IconId::Search => const { &[
            sc(102, 102, 58, 18, T::Primary, 255),
            ln(146, 146, 206, 206, 20, T::Accent, 255),
        ] },
        IconId::Computer | IconId::Display => const { &[
            sr(20, 30, 200, 134, 20, 16, T::Primary, 255),
            fr(38, 48, 164, 98, 10, T::Accent, 110),
            fr(104, 164, 32, 28, 4, T::Secondary, 255),
            fr(68, 192, 104, 16, 8, T::Primary, 255),
        ] },
        IconId::DriveInternal => const { &[
            fr(24, 64, 192, 112, 22, T::Secondary, 70),
            sr(24, 64, 192, 112, 22, 16, T::Primary, 255),
            ln(52, 136, 146, 136, 12, T::Secondary, 230),
            fc(180, 136, 14, T::Success, 255),
        ] },
        IconId::DriveUsb => const { &[
            sr(54, 72, 132, 136, 24, 16, T::Primary, 255),
            fr(82, 24, 76, 48, 8, T::Highlight, 230),
            fr(98, 114, 44, 54, 10, T::Accent, 255),
        ] },
        IconId::DriveOptical => const { &[
            sc(120, 120, 90, 16, T::Primary, 255),
            sc(120, 120, 52, 12, T::Highlight, 180),
            fc(120, 120, 20, T::Accent, 255),
        ] },
        IconId::DriveNetwork => const { &[
            sr(36, 30, 168, 96, 18, 16, T::Primary, 255),
            fc(168, 78, 12, T::Success, 255),
            ln(120, 126, 120, 188, 14, T::Accent, 255),
            ln(44, 188, 196, 188, 16, T::Accent, 255),
        ] },
        IconId::Audio => const { &[
            fr(30, 90, 44, 60, 10, T::Primary, 255),
            ft(68, 90, 126, 44, 126, 196, T::Primary, 255),
            sc(132, 120, 44, 12, T::Highlight, 220),
            sc(132, 120, 74, 12, T::Accent, 200),
        ] },
        IconId::AudioMuted => const { &[
            fr(30, 90, 44, 60, 10, T::Secondary, 230),
            ft(68, 90, 126, 44, 126, 196, T::Secondary, 230),
            ln(150, 88, 206, 152, 16, T::Error, 255),
            ln(206, 88, 150, 152, 16, T::Error, 255),
        ] },
        IconId::NetworkWifi => const { &[
            fc(120, 186, 18, T::Highlight, 255),
            sc(120, 186, 56, 14, T::Accent, 240),
            sc(120, 186, 98, 14, T::Primary, 220),
        ] },
        IconId::NetworkEthernet => const { &[
            sr(28, 38, 184, 144, 20, 16, T::Primary, 255),
            fr(64, 66, 112, 64, 10, T::Accent, 200),
            fr(92, 130, 56, 44, 8, T::Highlight, 255),
        ] },
        IconId::Battery => const { &[
            sr(20, 62, 178, 116, 20, 16, T::Primary, 255),
            fr(198, 94, 22, 52, 8, T::Primary, 255),
            fr(44, 86, 112, 68, 10, T::Success, 255),
        ] },
        IconId::RecycleBinEmpty => const { &[
            ln(42, 60, 198, 60, 16, T::Primary, 255),
            fr(88, 34, 64, 20, 8, T::Secondary, 255),
            sr(54, 64, 132, 146, 18, 16, T::Primary, 255),
            ln(96, 96, 96, 178, 12, T::Secondary, 220),
            ln(144, 96, 144, 178, 12, T::Secondary, 220),
        ] },
        IconId::RecycleBinFull => const { &[
            ln(42, 60, 198, 60, 16, T::Primary, 255),
            fr(88, 34, 64, 20, 8, T::Accent, 255),
            fr(64, 90, 112, 110, 12, T::Accent, 170),
            sr(54, 64, 132, 146, 18, 16, T::Primary, 255),
        ] },
        IconId::FileGeneric => const { &[
            sr(44, 22, 152, 196, 20, 16, T::Primary, 255),
            ft(136, 22, 196, 82, 136, 82, T::Highlight, 230),
        ] },
        IconId::FileText => const { &[
            sr(44, 22, 152, 196, 20, 16, T::Primary, 255),
            ln(74, 88, 166, 88, 12, T::Accent, 255),
            ln(74, 126, 166, 126, 12, T::Secondary, 240),
            ln(74, 164, 136, 164, 12, T::Secondary, 240),
        ] },
        IconId::FileCode => const { &[
            sr(44, 22, 152, 196, 20, 16, T::Primary, 255),
            ln(102, 96, 72, 126, 14, T::Highlight, 255),
            ln(72, 126, 102, 156, 14, T::Highlight, 255),
            ln(138, 96, 168, 126, 14, T::Accent, 255),
            ln(168, 126, 138, 156, 14, T::Accent, 255),
        ] },
        IconId::FileImage => const { &[
            sr(30, 34, 180, 172, 22, 16, T::Primary, 255),
            fc(84, 84, 20, T::Warning, 255),
            ft(48, 184, 108, 112, 164, 184, T::Accent, 230),
            ft(116, 184, 156, 132, 194, 184, T::Highlight, 230),
        ] },
        IconId::FileAudio => const { &[
            sr(44, 22, 152, 196, 20, 16, T::Primary, 255),
            fc(96, 158, 20, T::Highlight, 255),
            ln(114, 158, 114, 78, 14, T::Accent, 255),
            ln(114, 78, 164, 92, 14, T::Accent, 255),
        ] },
        IconId::FileVideo => const { &[
            sr(30, 38, 180, 164, 22, 16, T::Primary, 255),
            ft(96, 80, 96, 160, 164, 120, T::Accent, 255),
        ] },
        IconId::FileArchive => const { &[
            sr(38, 28, 164, 184, 22, 16, T::Warning, 255),
            fr(108, 52, 24, 24, 4, T::Primary, 255),
            fr(108, 92, 24, 24, 4, T::Primary, 255),
            fr(98, 136, 44, 44, 10, T::Accent, 255),
        ] },
        IconId::FileExecutable => const { &[
            fr(30, 30, 180, 180, 30, T::Accent, 60),
            sr(30, 30, 180, 180, 30, 16, T::Accent, 255),
            ft(92, 74, 92, 166, 168, 120, T::Highlight, 255),
        ] },
        IconId::StatusInfo => const { &[
            fc(120, 120, 96, T::Accent, 255),
            fc(120, 74, 14, T::OnAccent, 255),
            fr(108, 106, 24, 66, 10, T::OnAccent, 255),
        ] },
        IconId::StatusSuccess => const { &[
            fc(120, 120, 96, T::Success, 255),
            ln(74, 124, 106, 156, 18, T::OnAccent, 255),
            ln(106, 156, 168, 86, 18, T::OnAccent, 255),
        ] },
        IconId::StatusWarning => const { &[
            ft(120, 26, 22, 206, 218, 206, T::Warning, 255),
            fr(108, 88, 24, 58, 8, T::OnAccent, 255),
            fc(120, 174, 14, T::OnAccent, 255),
        ] },
        IconId::StatusError => const { &[
            fc(120, 120, 96, T::Error, 255),
            ln(82, 82, 158, 158, 18, T::OnAccent, 255),
            ln(158, 82, 82, 158, 18, T::OnAccent, 255),
        ] },
        IconId::StatusLock => const { &[
            sc(120, 86, 42, 16, T::Primary, 255),
            fr(50, 100, 140, 108, 20, T::Accent, 255),
            fc(120, 152, 16, T::OnAccent, 255),
        ] },
        IconId::NotificationBell => const { &[
            fc(120, 106, 56, T::Accent, 255),
            fr(52, 110, 136, 54, 16, T::Accent, 255),
            fr(36, 156, 168, 20, 10, T::Highlight, 255),
            fc(120, 194, 18, T::Primary, 255),
        ] },
        IconId::Fallback => FALLBACK_OPS,
    }
}

/// Rasterized straight-alpha ARGB (`0xAARRGGBB`) icon buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RasterIcon {
    pub id: IconId,
    pub size: u16,
    pub pixels: Vec<u32>,
}

impl RasterIcon {
    pub fn byte_len(&self) -> usize {
        self.pixels.len() * core::mem::size_of::<u32>()
    }
}

#[inline]
fn in_rrect(ux: i64, uy: i64, x: i64, y: i64, w: i64, h: i64, r: i64) -> bool {
    if w <= 0 || h <= 0 || ux < x || uy < y || ux > x + w || uy > y + h {
        return false;
    }
    let rad = r.min(w / 2).min(h / 2).max(0);
    if rad == 0 { return true; }
    let (cx, cy) = if ux < x + rad && uy < y + rad { (x + rad, y + rad) }
        else if ux > x + w - rad && uy < y + rad { (x + w - rad, y + rad) }
        else if ux > x + w - rad && uy > y + h - rad { (x + w - rad, y + h - rad) }
        else if ux < x + rad && uy > y + h - rad { (x + rad, y + h - rad) }
        else { return true; };
    let (dx, dy) = (ux - cx, uy - cy);
    dx * dx + dy * dy <= rad * rad
}

#[inline]
fn in_line(ux: i64, uy: i64, x0: i64, y0: i64, x1: i64, y1: i64, hw: i64) -> bool {
    let (dx, dy) = (x1 - x0, y1 - y0);
    let len2 = dx * dx + dy * dy;
    if len2 == 0 {
        let (px, py) = (ux - x0, uy - y0);
        return px * px + py * py <= hw * hw;
    }
    let dot = ((ux - x0) * dx + (uy - y0) * dy).clamp(0, len2);
    let nx = (ux - x0) * len2 - dot * dx;
    let ny = (uy - y0) * len2 - dot * dy;
    // Compare (nx/len2)^2 + (ny/len2)^2 <= hw^2 via i128 to prevent overflow.
    let d2 = (nx as i128) * (nx as i128) + (ny as i128) * (ny as i128);
    let lim = (hw as i128) * (len2 as i128);
    d2 <= lim * lim
}

#[inline]
fn in_tri(ux: i64, uy: i64, x0: i64, y0: i64, x1: i64, y1: i64, x2: i64, y2: i64) -> bool {
    let c0 = (x1 - x0) * (uy - y0) - (y1 - y0) * (ux - x0);
    let c1 = (x2 - x1) * (uy - y1) - (y2 - y1) * (ux - x1);
    let c2 = (x0 - x2) * (uy - y2) - (y0 - y2) * (ux - x2);
    (c0 >= 0 && c1 >= 0 && c2 >= 0) || (c0 <= 0 && c1 <= 0 && c2 <= 0)
}

#[inline]
fn hit_op(op: VectorOp, ux: i64, uy: i64) -> bool {
    match op {
        VectorOp::FillRect { x, y, w, h, r, .. } =>
            in_rrect(ux, uy, x as i64 * 4, y as i64 * 4, w as i64 * 4, h as i64 * 4, r as i64 * 4),
        VectorOp::StrokeRect { x, y, w, h, r, sw, .. } => {
            let (x, y, w, h, r, sw) = (x as i64 * 4, y as i64 * 4, w as i64 * 4, h as i64 * 4, r as i64 * 4, (sw as i64 * 4).max(4));
            in_rrect(ux, uy, x, y, w, h, r) && !in_rrect(ux, uy, x + sw, y + sw, w - 2 * sw, h - 2 * sw, (r - sw).max(0))
        }
        VectorOp::FillCircle { cx, cy, r, .. } => {
            let (dx, dy, rad) = (ux - cx as i64 * 4, uy - cy as i64 * 4, r as i64 * 4);
            dx * dx + dy * dy <= rad * rad
        }
        VectorOp::StrokeCircle { cx, cy, r, sw, .. } => {
            let (dx, dy, rad, inner) = (ux - cx as i64 * 4, uy - cy as i64 * 4, r as i64 * 4, (r as i64 * 4 - (sw as i64 * 4).max(4)).max(0));
            let d2 = dx * dx + dy * dy;
            d2 <= rad * rad && d2 >= inner * inner
        }
        VectorOp::Line { x0, y0, x1, y1, sw, .. } =>
            in_line(ux, uy, x0 as i64 * 4, y0 as i64 * 4, x1 as i64 * 4, y1 as i64 * 4, (sw as i64 * 2).max(3)),
        VectorOp::FillTri { x0, y0, x1, y1, x2, y2, .. } =>
            in_tri(ux, uy, x0 as i64 * 4, y0 as i64 * 4, x1 as i64 * 4, y1 as i64 * 4, x2 as i64 * 4, y2 as i64 * 4),
    }
}

#[inline]
fn op_tone_alpha(op: VectorOp) -> (IconTone, u32) {
    match op {
        VectorOp::FillRect { tone, a, .. }
        | VectorOp::StrokeRect { tone, a, .. }
        | VectorOp::FillCircle { tone, a, .. }
        | VectorOp::StrokeCircle { tone, a, .. }
        | VectorOp::Line { tone, a, .. }
        | VectorOp::FillTri { tone, a, .. } => (tone, a as u32),
    }
}

#[inline]
fn blend_over(dst: u32, src_rgb: u32, src_a: u32) -> u32 {
    if src_a == 0 { return dst; }
    let da = (dst >> 24) & 0xFF;
    if src_a >= 255 || da == 0 {
        return (src_a.min(255) << 24) | (src_rgb & 0xFFFFFF);
    }
    let inv = 255 - src_a;
    let out_a = src_a + (da * inv + 127) / 255;
    if out_a == 0 { return 0; }
    let mix = |shift: u32| -> u32 {
        let sc = (src_rgb >> shift) & 0xFF;
        let dc = (dst >> shift) & 0xFF;
        let num = sc * src_a * 255 + dc * da * inv;
        (num / (out_a * 255)).min(255) << shift
    };
    (out_a.min(255) << 24) | mix(16) | mix(8) | mix(0)
}

/// Rasterize `id` at `size`x`size` logical px with 2x2 antialiased supersampling.
pub fn rasterize(id: IconId, size: u16, palette: &IconPalette) -> RasterIcon {
    let sz = clamp_icon_size(size) as usize;
    let ops = ops_for(id);
    let ops = if ops.is_empty() { FALLBACK_OPS } else { ops };
    let mut pixels = vec![0u32; sz * sz];
    let denom = (sz as i64) * 4;
    for py in 0..sz {
        for px in 0..sz {
            let mut acc = 0u32;
            for &op in ops {
                let mut hits = 0u32;
                for sy in 0..2i64 {
                    let uy = ((py as i64 * 4 + sy * 2 + 1) * 960) / denom;
                    for sx in 0..2i64 {
                        let ux = ((px as i64 * 4 + sx * 2 + 1) * 960) / denom;
                        if hit_op(op, ux, uy) { hits += 1; }
                    }
                }
                if hits > 0 {
                    let (tone, base_a) = op_tone_alpha(op);
                    let eff_a = (base_a * hits + 2) / 4;
                    acc = blend_over(acc, palette.color(tone), eff_a);
                }
            }
            pixels[py * sz + px] = acc;
        }
    }
    RasterIcon { id, size: sz as u16, pixels }
}

/// Rasterize by resource name; unknown names always resolve cleanly to `IconId::Fallback`.
pub fn rasterize_by_name(name: &str, size: u16, palette: &IconPalette) -> RasterIcon {
    rasterize(IconId::from_name(name), size, palette)
}

/// Straight-alpha blit of a `RasterIcon` onto an RGB (`0x00RRGGBB`) framebuffer slice with clipping.
pub fn blit_to_slice(dst: &mut [u32], dst_w: usize, dst_h: usize, icon: &RasterIcon, x: i32, y: i32) {
    let sz = icon.size as usize;
    if dst_w == 0 || dst_h == 0 || sz == 0 || dst.len() < dst_w.saturating_mul(dst_h) {
        return;
    }
    for iy in 0..sz {
        let ty = y.saturating_add(iy as i32);
        if ty < 0 || ty as usize >= dst_h { continue; }
        let row_off = ty as usize * dst_w;
        for ix in 0..sz {
            let tx = x.saturating_add(ix as i32);
            if tx < 0 || tx as usize >= dst_w { continue; }
            let src = icon.pixels[iy * sz + ix];
            let a = (src >> 24) & 0xFF;
            if a == 0 { continue; }
            let idx = row_off + tx as usize;
            if a >= 255 {
                dst[idx] = src & 0xFFFFFF;
            } else {
                let d = dst[idx];
                let inv = 255 - a;
                let ch = |s: u32| ((((d >> s) & 0xFF) * inv + ((src >> s) & 0xFF) * a) / 255) << s;
                dst[idx] = ch(16) | ch(8) | ch(0);
            }
        }
    }
}

pub const DEFAULT_CACHE_MAX_ENTRIES: usize = 64;
pub const DEFAULT_CACHE_MAX_BYTES: usize = 512 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IconCacheKey {
    pub id: IconId,
    pub size: u16,
    pub palette_hash: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct IconCacheStats {
    pub entries: usize,
    pub bytes_used: usize,
    pub max_entries: usize,
    pub max_bytes: usize,
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
}

struct CacheEntry {
    key: IconCacheKey,
    last_used: u64,
    icon: RasterIcon,
}

/// Bounded LRU raster cache for vector icons (capped by both entry count and byte budget).
pub struct IconCache {
    max_entries: usize,
    max_bytes: usize,
    bytes_used: usize,
    clock: u64,
    hits: u64,
    misses: u64,
    evictions: u64,
    entries: Vec<CacheEntry>,
}

impl IconCache {
    pub const fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            max_entries: if max_entries == 0 { 1 } else { max_entries },
            max_bytes: if max_bytes < 4096 { 4096 } else { max_bytes },
            bytes_used: 0,
            clock: 0,
            hits: 0,
            misses: 0,
            evictions: 0,
            entries: Vec::new(),
        }
    }

    pub const fn with_defaults() -> Self {
        Self::new(DEFAULT_CACHE_MAX_ENTRIES, DEFAULT_CACHE_MAX_BYTES)
    }

    pub fn len(&self) -> usize { self.entries.len() }
    pub fn is_empty(&self) -> bool { self.entries.is_empty() }
    pub fn bytes_used(&self) -> usize { self.bytes_used }

    pub fn stats(&self) -> IconCacheStats {
        IconCacheStats {
            entries: self.entries.len(),
            bytes_used: self.bytes_used,
            max_entries: self.max_entries,
            max_bytes: self.max_bytes,
            hits: self.hits,
            misses: self.misses,
            evictions: self.evictions,
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.bytes_used = 0;
    }

    fn evict_lru_one(&mut self) -> bool {
        if let Some((idx, _)) = self.entries.iter().enumerate().min_by_key(|(_, e)| e.last_used) {
            let removed = self.entries.swap_remove(idx);
            self.bytes_used = self.bytes_used.saturating_sub(removed.icon.byte_len());
            self.evictions += 1;
            true
        } else {
            false
        }
    }

    /// Fetch a cached rasterized icon or rasterize and insert into the bounded LRU cache.
    pub fn get_or_rasterize(&mut self, id: IconId, size: u16, palette: &IconPalette) -> &RasterIcon {
        let sz = clamp_icon_size(size);
        let key = IconCacheKey { id, size: sz, palette_hash: palette.hash_key() };
        self.clock = self.clock.wrapping_add(1);
        let tick = self.clock;
        if let Some(pos) = self.entries.iter().position(|e| e.key == key) {
            self.hits += 1;
            self.entries[pos].last_used = tick;
            return &self.entries[pos].icon;
        }
        self.misses += 1;
        let icon = rasterize(id, sz, palette);
        let need = icon.byte_len();
        while !self.entries.is_empty()
            && (self.entries.len() >= self.max_entries || self.bytes_used.saturating_add(need) > self.max_bytes)
        {
            if !self.evict_lru_one() { break; }
        }
        self.bytes_used = self.bytes_used.saturating_add(need);
        self.entries.push(CacheEntry { key, last_used: tick, icon });
        let idx = self.entries.len() - 1;
        &self.entries[idx].icon
    }

    /// Fetch by resource name, transparently falling back to `IconId::Fallback` if unknown.
    pub fn get_or_rasterize_named(&mut self, name: &str, size: u16, palette: &IconPalette) -> &RasterIcon {
        self.get_or_rasterize(IconId::from_name(name), size, palette)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rasterizes_core_icons_at_all_standard_sizes() {
        let pal = IconPalette::midnight();
        let sample = [
            IconId::HkosLogo, IconId::Terminal, IconId::Files, IconId::Settings,
            IconId::DriveInternal, IconId::DriveUsb, IconId::Folder, IconId::FileCode,
            IconId::StatusSuccess, IconId::StatusWarning, IconId::StatusError, IconId::Fallback,
        ];
        for &sz in &ICON_SIZES {
            for &id in &sample {
                let icon = rasterize(id, sz, &pal);
                assert_eq!(icon.size, sz);
                assert_eq!(icon.pixels.len(), (sz as usize) * (sz as usize));
                let visible = icon.pixels.iter().filter(|&&p| (p >> 24) > 0).count();
                assert!(visible > 0, "icon {id:?} at {sz}px rendered blank");
            }
        }
    }

    #[test]
    fn all_registered_icons_produce_non_empty_output_and_missing_falls_back() {
        let pal = IconPalette::daylight();
        for &id in IconId::ALL {
            let icon = rasterize(id, 24, &pal);
            assert!(icon.pixels.iter().any(|&p| (p >> 24) > 0), "{id:?} blank");
        }
        let missing = rasterize_by_name("definitely-does-not-exist-icon", 32, &pal);
        assert_eq!(missing.id, IconId::Fallback);
        assert_eq!(missing.size, 32);
        assert!(missing.pixels.iter().any(|&p| (p >> 24) > 0));
    }

    #[test]
    fn lru_cache_bounds_entries_and_bytes_and_evicts_least_recent() {
        let pal = IconPalette::midnight();
        // Entry bound test (max 3 entries)
        let mut cache = IconCache::new(3, 256 * 1024);
        let _ = cache.get_or_rasterize(IconId::Terminal, 24, &pal);
        let _ = cache.get_or_rasterize(IconId::Files, 24, &pal);
        let _ = cache.get_or_rasterize(IconId::Settings, 24, &pal);
        assert_eq!(cache.len(), 3);
        // Touch Terminal so Files becomes LRU.
        let _ = cache.get_or_rasterize(IconId::Terminal, 24, &pal);
        assert_eq!(cache.stats().hits, 1);
        // Insert 4th -> must evict Files, keeping Terminal & Settings.
        let _ = cache.get_or_rasterize(IconId::Folder, 24, &pal);
        assert_eq!(cache.len(), 3);
        assert_eq!(cache.stats().evictions, 1);
        let hits_before = cache.stats().hits;
        let _ = cache.get_or_rasterize(IconId::Terminal, 24, &pal);
        assert_eq!(cache.stats().hits, hits_before + 1, "Terminal should still be cached");
        let misses_before = cache.stats().misses;
        let _ = cache.get_or_rasterize(IconId::Files, 24, &pal);
        assert_eq!(cache.stats().misses, misses_before + 1, "Files should have been evicted");

        // Byte bound test: 96x96 = 36,864 bytes; cap at 40,000 bytes -> at most 1 96px icon cached.
        let mut tight = IconCache::new(16, 40_000);
        let _ = tight.get_or_rasterize(IconId::HkosLogo, 96, &pal);
        let _ = tight.get_or_rasterize(IconId::Computer, 96, &pal);
        assert!(tight.bytes_used() <= 40_000);
        assert_eq!(tight.len(), 1);
        assert!(tight.stats().evictions >= 1);
    }

    #[test]
    fn blit_to_slice_draws_and_clips_safely() {
        let pal = IconPalette::high_contrast();
        let icon = rasterize(IconId::StatusSuccess, 16, &pal);
        let mut fb = vec![0x0010_2030u32; 20 * 20];
        blit_to_slice(&mut fb, 20, 20, &icon, -4, 12);
        assert!(fb.iter().any(|&p| p != 0x0010_2030));
    }
}
