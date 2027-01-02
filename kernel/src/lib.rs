// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
//! Host-testable, hardware-independent kernel logic.
extern crate alloc;
#[path = "pure/firmware_map.rs"] pub mod firmware_map;
#[cfg(test)] extern crate std;
#[path = "pure/storage.rs"] pub mod storage;
#[path = "pure/installer.rs"] pub mod installer;
#[path = "pure/usb_msc.rs"] pub mod usb_msc;
#[path = "pure/fat32w.rs"] pub mod fat32w;
#[path = "pure/installer_ui.rs"] pub mod installer_ui;
#[path = "pure/quota.rs"] pub mod quota;
#[path = "pure/authorization.rs"] pub mod authorization;
#[path = "pure/power.rs"] pub mod power;
#[path = "pure/civil_time.rs"] pub mod civil_time;
#[path = "pure/disk_safety.rs"] pub mod disk_safety;
#[path = "pure/boot_progress.rs"] pub mod boot_progress;
#[path = "pure/boot_log.rs"] pub mod boot_log;
#[path = "pure/drive_letters.rs"] pub mod drive_letters;
#[path = "pure/login.rs"] pub mod login;
#[path = "pure/update.rs"] pub mod update;
#[path = "pure/debpkg.rs"] pub mod debpkg;
#[path = "pure/hkpkg.rs"] pub mod hkpkg;
#[path = "pure/hkdb.rs"] pub mod hkdb;
#[path = "pure/linux_abi.rs"] pub mod linux_abi;
#[path = "pure/elf32.rs"] pub mod elf32;
#[path = "pure/pe.rs"] pub mod pe;
#[path = "pure/win32_gui.rs"] pub mod win32_gui;
#[path = "pure/win_fmt.rs"] pub mod win_fmt;
#[path = "pure/dotnet_compat.rs"] pub mod dotnet_compat;
#[path = "pure/dx_compat.rs"] pub mod dx_compat;
#[path = "pure/compat_mgr.rs"] pub mod compat_mgr;
#[path = "pure/glass.rs"] pub mod glass;
#[path = "pure/gpu.rs"] pub mod gpu;
#[path = "pure/wsi.rs"] pub mod wsi;
#[path = "pure/damage.rs"] pub mod damage;
#[path = "pure/typography.rs"] pub mod typography;
#[path = "pure/appearance.rs"] pub mod appearance;
#[path = "pure/theme.rs"] pub mod theme;
#[path = "pure/qoi.rs"] pub mod qoi;
#[path = "pure/workspaces.rs"] pub mod workspaces;
#[path = "pure/launcher.rs"] pub mod launcher;
#[path = "pure/taskmgr.rs"] pub mod taskmgr;
#[path = "pure/programs.rs"] pub mod programs;
#[path = "pure/devices.rs"] pub mod devices;
#[path = "pure/desktop_entry.rs"] pub mod desktop_entry;
#[path = "pure/png.rs"] pub mod png;
#[path = "pure/jpeg.rs"] pub mod jpeg;
#[path = "pure/kinetic_fx.rs"] pub mod kinetic_fx;
#[path = "pure/sound.rs"] pub mod sound;
#[path = "pure/net.rs"] pub mod net;
#[path = "pure/net6.rs"] pub mod net6;
#[path = "pure/netcfg.rs"] pub mod netcfg;
#[path = "pure/http.rs"] pub mod http;
#[path = "pure/hkfs2.rs"] pub mod hkfs2;
#[path = "pure/hkcrypt.rs"] pub mod hkcrypt;
#[path = "pure/hkfs2_pool.rs"] pub mod hkfs2_pool;
#[path = "pure/foreignfs.rs"] pub mod foreignfs;
#[path = "pure/iso9660.rs"] pub mod iso9660;
#[path = "pure/ntfs_write.rs"] pub mod ntfs_write;
#[path = "pure/ntfs_validate.rs"] pub mod ntfs_validate;
#[path = "pure/ntfs_journal.rs"] pub mod ntfs_journal;
#[cfg(feature = "experimental-ntfs-write")]
#[path = "pure/ntfs_api.rs"] pub mod ntfs_api;
#[cfg(feature = "ntfs-write-test")]
#[path = "pure/ntfs_resident.rs"] pub mod ntfs_resident;
#[path = "pure/linuxfs.rs"] pub mod linuxfs;
#[path = "pure/crypto.rs"] pub mod crypto;
#[path = "pure/buddy.rs"] pub mod buddy;
#[path = "pure/madt.rs"] pub mod madt;
#[path = "pure/keymap.rs"] pub mod keymap;
#[path = "pure/srat.rs"] pub mod srat;
#[path = "pure/memory.rs"] pub mod memory;
#[path = "pure/dma.rs"] pub mod dma;
#[path = "pure/topology.rs"] pub mod topology;
#[path = "pure/sched_policy.rs"] pub mod sched_policy;
#[path = "pure/signal.rs"] pub mod signal;
#[path = "pure/deadlock.rs"] pub mod deadlock;
#[path = "pure/mcfg.rs"] pub mod mcfg;
#[path = "pure/pci_route.rs"] pub mod pci_route;
#[path = "pure/pci_res.rs"] pub mod pci_res;
#[path = "pure/msi.rs"] pub mod msi;
#[path = "pure/power_thermal.rs"] pub mod power_thermal;
#[path = "pure/kmod.rs"] pub mod kmod;
#[path = "pure/drv_linux_kpi.rs"] pub mod drv_linux_kpi;
#[path = "pure/drv_wdm.rs"] pub mod drv_wdm;
#[path = "pure/events.rs"] pub mod events;
#[path = "pure/aarch64.rs"] pub mod aarch64;
#[path = "pure/wayland.rs"] pub mod wayland;
#[path = "pure/x11.rs"] pub mod x11;
#[path = "pure/win_prefix.rs"] pub mod win_prefix;
#[path = "pure/win_vm.rs"] pub mod win_vm;
#[path = "pure/win_registry.rs"] pub mod win_registry;
#[path = "pure/win_memory_status.rs"] pub mod win_memory_status;
#[path = "pure/win32_modules.rs"] pub mod win32_modules;
#[path = "pure/win_once.rs"] pub mod win_once;
#[path = "pure/win_critical.rs"] pub mod win_critical;
#[path = "pure/foreign_journal.rs"] pub mod foreign_journal;
#[path = "pure/daily_apps.rs"] pub mod daily_apps;
#[path = "pure/calendar_sync.rs"] pub mod calendar_sync;
#[path = "pure/browser_sandbox.rs"] pub mod browser_sandbox;
#[path = "pure/exfat.rs"] pub mod exfat;
#[path = "pure/ext4w.rs"] pub mod ext4w;
#[path = "pure/apple_optical.rs"] pub mod apple_optical;
#[path = "pure/gpu_compute.rs"] pub mod gpu_compute;
#[path = "pure/ecosystem.rs"] pub mod ecosystem;
#[path = "pure/release_qual.rs"] pub mod release_qual;
#[path = "pure/research_exp.rs"] pub mod research_exp;
#[path = "pure/hw_fallback.rs"] pub mod hw_fallback;
#[path = "pure/explorer.rs"] pub mod explorer;
#[path = "pure/fs_watch.rs"] pub mod fs_watch;
#[path = "pure/preview_providers.rs"] pub mod preview_providers;
#[path = "pure/file_picker.rs"] pub mod file_picker;
#[path = "pure/shell.rs"] pub mod shell;
#[path = "pure/software_home.rs"] pub mod software_home;
#[path = "pure/notifications.rs"] pub mod notifications;
#[path = "pure/media_player.rs"] pub mod media_player;
#[path = "pure/progress_ui.rs"] pub mod progress_ui;
#[path = "pure/smart_hub.rs"] pub mod smart_hub;
#[path = "pure/compat_diag.rs"] pub mod compat_diag;
#[path = "pure/abi_verify.rs"] pub mod abi_verify;
#[path = "pure/universal_installer.rs"] pub mod universal_installer;
#[path = "pure/hw_drivers.rs"] pub mod hw_drivers;
#[path = "pure/iommu.rs"] pub mod iommu;
#[path = "pure/vulkan_icd.rs"] pub mod vulkan_icd;
#[path = "pure/clr_runtime.rs"] pub mod clr_runtime;
pub mod clr_pe;
pub mod graphics {
    #[derive(Clone, Copy)] pub enum Format { Rgb, Bgr }
    pub struct Surface<'a> { pixels: &'a mut [u32], width: usize, height: usize, stride: usize, format: Format }
    impl<'a> Surface<'a> {
        pub fn new(pixels: &'a mut [u32], width: usize, height: usize, stride: usize, format: Format) -> Option<Self> {
            if width == 0 || height == 0 || stride < width || stride.checked_mul(height)? > pixels.len() { return None; }
            Some(Self { pixels, width, height, stride, format })
        }
        pub fn put(&mut self, x: usize, y: usize, r: u8, g: u8, b: u8) -> bool {
            if x >= self.width || y >= self.height { return false; }
            let value = match self.format { Format::Rgb => r as u32 | ((g as u32) << 8) | ((b as u32) << 16), Format::Bgr => b as u32 | ((g as u32) << 8) | ((r as u32) << 16) };
            unsafe { core::ptr::write_volatile(&mut self.pixels[y * self.stride + x], value); } true
        }
        pub fn fill_rect(&mut self, x: usize, y: usize, width: usize, height: usize, color: (u8, u8, u8)) {
            let end_x = x.saturating_add(width).min(self.width); let end_y = y.saturating_add(height).min(self.height);
            if x >= end_x || y >= end_y { return; }
            for row in y..end_y { for col in x..end_x { self.put(col, row, color.0, color.1, color.2); } }
        }
        /// Draw an 8-by-8 monochrome glyph, clipping at surface edges.
        pub fn glyph(&mut self, x: usize, y: usize, rows: &[u8; 8], color: (u8, u8, u8)) {
            for (row, bits) in rows.iter().enumerate() {
                for col in 0..8 { if bits & (0x80 >> col) != 0 { if let (Some(px), Some(py)) = (x.checked_add(col), y.checked_add(row)) { self.put(px, py, color.0, color.1, color.2); } } }
            }
        }
    }
}
pub mod acpi {
    /// Extract the local APIC address from a checksummed MADT, including an override.
    pub fn local_apic_address(table: &[u8]) -> Option<u64> {
        if table.len() < 44 || &table[..4] != b"APIC" || u32::from_le_bytes(table[4..8].try_into().ok()?) as usize != table.len() || table.iter().fold(0u8, |s, b| s.wrapping_add(*b)) != 0 { return None; }
        let mut address = u32::from_le_bytes(table[36..40].try_into().ok()?) as u64; let mut offset = 44;
        while offset < table.len() {
            if table.len() - offset < 2 { return None; } let kind = table[offset]; let len = table[offset + 1] as usize;
            if len < 2 || len > table.len() - offset { return None; }
            if kind == 5 { if len < 12 { return None; } address = u64::from_le_bytes(table[offset + 4..offset + 12].try_into().ok()?); }
            offset += len;
        }
        if address == 0 || address % 4096 != 0 { None } else { Some(address) }
    }
}
/// A bounded early allocator over a validated UEFI memory map. It never frees.
pub struct FrameAllocator<'a> { map: &'a [u8], stride: usize, offset: usize, next: u64, remaining: u64 }
/// Fixed-capacity bookkeeping for frames supplied by an exclusively owned source.
pub struct FramePool<const N: usize> { frames: [u64; N], used: [bool; N], len: usize }
impl<const N: usize> FramePool<N> {
    pub fn from_source(source: &mut FrameAllocator<'_>) -> Self {
        let mut pool = Self { frames: [0; N], used: [false; N], len: 0 };
        while pool.len < N { match source.allocate() { Some(frame) => { pool.frames[pool.len] = frame; pool.len += 1; }, None => break } }
        pool
    }
    /// Caller guarantees the frames are identity-mapped, writable, and exclusive.
    pub unsafe fn allocate_zeroed(&mut self) -> Option<u64> {
        let i = (0..self.len).find(|&i| !self.used[i])?;
        self.used[i] = true; core::ptr::write_bytes(self.frames[i] as *mut u8, 0, 4096); Some(self.frames[i])
    }
    pub fn free(&mut self, frame: u64) -> bool {
        let Some(i) = (0..self.len).find(|&i| self.frames[i] == frame) else { return false; };
        if !self.used[i] { return false; } self.used[i] = false; true
    }
}
impl<'a> FrameAllocator<'a> {
    pub fn new(map: &'a [u8], stride: usize) -> Option<Self> {
        if stride < 40 || map.is_empty() || map.len() % stride != 0 { return None; }
        for (i, a) in map.chunks_exact(stride).enumerate() {
            if u32::from_le_bytes(a[0..4].try_into().ok()?) != 7 { continue; }
            let start = u64::from_le_bytes(a[8..16].try_into().ok()?); let pages = u64::from_le_bytes(a[24..32].try_into().ok()?);
            if start == 0 || start % 4096 != 0 || pages == 0 { continue; }
            let end = start.checked_add(pages.checked_mul(4096)?)?;
            for b in map.chunks_exact(stride).take(i) {
                if u32::from_le_bytes(b[0..4].try_into().ok()?) != 7 { continue; }
                let other = u64::from_le_bytes(b[8..16].try_into().ok()?); let count = u64::from_le_bytes(b[24..32].try_into().ok()?);
                if other == 0 || other % 4096 != 0 || count == 0 { continue; }
                let other_end = other.checked_add(count.checked_mul(4096)?)?;
                if start < other_end && other < end { return None; }
            }
        }
        Some(Self { map, stride, offset: 0, next: 0, remaining: 0 })
    }
    pub fn allocate(&mut self) -> Option<u64> {
        while self.remaining == 0 && self.offset < self.map.len() {
            let d = &self.map[self.offset..self.offset + self.stride]; self.offset += self.stride;
            let kind = u32::from_le_bytes(d[0..4].try_into().ok()?);
            let start = u64::from_le_bytes(d[8..16].try_into().ok()?);
            let pages = u64::from_le_bytes(d[24..32].try_into().ok()?);
            if kind == 7 && start != 0 && start % 4096 == 0 && pages > 0 && pages.checked_mul(4096).and_then(|n| start.checked_add(n)).is_some() { self.next = start; self.remaining = pages; }
        }
        if self.remaining == 0 { return None; }
        let result = self.next; self.next = self.next.checked_add(4096)?; self.remaining -= 1; Some(result)
    }
    /// Allocate and zero a frame. Caller must ensure physical addresses are
    /// identity-mapped, writable, and exclusively owned by this allocator.
    pub unsafe fn allocate_zeroed(&mut self) -> Option<u64> {
        let frame = self.allocate()?;
        core::ptr::write_bytes(frame as *mut u8, 0, 4096);
        Some(frame)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn crosses_regions_and_exhausts() {
        let mut map = [0u8; 120];
        map[0..4].copy_from_slice(&7u32.to_le_bytes()); map[8..16].copy_from_slice(&4096u64.to_le_bytes()); map[24..32].copy_from_slice(&1u64.to_le_bytes());
        map[40..44].copy_from_slice(&7u32.to_le_bytes()); map[48..56].copy_from_slice(&3u64.to_le_bytes()); map[64..72].copy_from_slice(&1u64.to_le_bytes());
        map[80..84].copy_from_slice(&7u32.to_le_bytes()); map[88..96].copy_from_slice(&16384u64.to_le_bytes()); map[104..112].copy_from_slice(&2u64.to_le_bytes());
        let mut a = FrameAllocator::new(&map, 40).unwrap();
        assert_eq!(a.allocate(), Some(4096)); assert_eq!(a.allocate(), Some(16384)); assert_eq!(a.allocate(), Some(20480)); assert_eq!(a.allocate(), None);
        assert!(FrameAllocator::new(&map, 41).is_none());
        map[88..96].copy_from_slice(&4096u64.to_le_bytes());
        assert!(FrameAllocator::new(&map, 40).is_none());
    }
    #[test] fn pool_reuse_clears_and_rejects_bad_free() {
        #[repr(align(4096))] struct Pages([u8; 8192]);
        let mut pages = Pages([0xaa; 8192]); let start = pages.0.as_mut_ptr() as u64;
        let mut map = [0u8; 40]; map[0..4].copy_from_slice(&7u32.to_le_bytes()); map[8..16].copy_from_slice(&start.to_le_bytes()); map[24..32].copy_from_slice(&2u64.to_le_bytes());
        let mut source = FrameAllocator::new(&map, 40).unwrap(); let mut pool = FramePool::<2>::from_source(&mut source);
        let a = unsafe { pool.allocate_zeroed() }.unwrap(); let b = unsafe { pool.allocate_zeroed() }.unwrap();
        assert!(unsafe { pool.allocate_zeroed() }.is_none()); assert!(!pool.free(a + 1));
        unsafe { (a as *mut u8).write(99); } assert!(pool.free(a)); assert!(!pool.free(a));
        assert_eq!(unsafe { pool.allocate_zeroed() }, Some(a)); assert_eq!(unsafe { (a as *const u8).read() }, 0); assert!(pool.free(b));
    }
    #[test] fn surface_bounds_and_formats() {
        let mut pixels = [0u32; 8]; let mut s = crate::graphics::Surface::new(&mut pixels, 3, 2, 4, crate::graphics::Format::Rgb).unwrap();
        assert!(s.put(2, 1, 1, 2, 3)); assert!(!s.put(3, 1, 1, 2, 3)); assert_eq!(pixels[6], 0x030201);
        let mut b = crate::graphics::Surface::new(&mut pixels, 3, 2, 4, crate::graphics::Format::Bgr).unwrap(); assert!(b.put(0, 0, 1, 2, 3)); assert_eq!(pixels[0], 0x010203);
    }
    #[test] fn rectangle_clips_without_touching_padding() {
        let mut pixels = [0u32; 8]; let mut s = crate::graphics::Surface::new(&mut pixels, 3, 2, 4, crate::graphics::Format::Rgb).unwrap();
        s.fill_rect(2, 0, usize::MAX, usize::MAX, (1, 2, 3));
        assert_eq!(pixels, [0, 0, 0x030201, 0, 0, 0, 0x030201, 0]);
    }
    #[test] fn glyph_clips_and_draws_set_bits() {
        let mut pixels = [0u32; 4]; let mut s = crate::graphics::Surface::new(&mut pixels, 2, 2, 2, crate::graphics::Format::Rgb).unwrap();
        s.glyph(1, 1, &[0x80; 8], (1, 2, 3)); assert_eq!(pixels, [0, 0, 0, 0x030201]);
    }
    #[test] fn madt_apic_override_and_checksum() {
        let mut table = [0u8; 56]; table[..4].copy_from_slice(b"APIC"); table[4..8].copy_from_slice(&56u32.to_le_bytes());
        table[36..40].copy_from_slice(&0xfee00000u32.to_le_bytes()); table[44] = 5; table[45] = 12;
        table[48..56].copy_from_slice(&0xfee01000u64.to_le_bytes());
        table[9] = 0u8.wrapping_sub(table.iter().fold(0u8, |s, b| s.wrapping_add(*b)));
        assert_eq!(crate::acpi::local_apic_address(&table), Some(0xfee01000)); table[55] ^= 1; assert_eq!(crate::acpi::local_apic_address(&table), None);
    }
}

#[path = "pure/irq_registry.rs"] pub mod irq_registry;
#[path = "pure/pagefile.rs"] pub mod pagefile;
#[path = "pure/vbox_sf.rs"] pub mod vbox_sf;
#[path = "pure/layout.rs"] pub mod layout;
#[path = "pure/controls.rs"] pub mod controls;
#[path = "pure/icons.rs"] pub mod icons;
#[path = "pure/ui_service.rs"] pub mod ui_service;
#[path = "pure/compositor.rs"] pub mod compositor;
#[path = "pure/accessibility.rs"] pub mod accessibility;
#[path = "pure/wm_registry.rs"] pub mod wm_registry;
#[path = "pure/clipboard.rs"] pub mod clipboard;
#[path = "pure/smart_index.rs"] pub mod smart_index;
#[path = "pure/spatial_desk.rs"] pub mod spatial_desk;
#[path = "pure/namespace.rs"] pub mod namespace;
#[path = "pure/transfer_mgr.rs"] pub mod transfer_mgr;
