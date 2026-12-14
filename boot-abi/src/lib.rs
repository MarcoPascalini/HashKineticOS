// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
//! Versioned boot-information contract between the HKOS UEFI loader and the
//! kernel. The loader fills this structure after ExitBootServices and passes
//! a pointer using the System V calling convention. Every field is plain data;
//! pointers are physical addresses valid under the firmware identity mapping.

pub const BOOT_INFO_VERSION: u32 = 2;

/// UEFI memory descriptor types the kernel cares about.
pub mod memory_type {
    pub const LOADER_CODE: u32 = 1;
    pub const LOADER_DATA: u32 = 2;
    pub const BOOT_SERVICES_CODE: u32 = 3;
    pub const BOOT_SERVICES_DATA: u32 = 4;
    pub const RUNTIME_SERVICES_CODE: u32 = 5;
    pub const RUNTIME_SERVICES_DATA: u32 = 6;
    pub const CONVENTIONAL: u32 = 7;
    pub const UNUSABLE: u32 = 8;
    pub const ACPI_RECLAIM: u32 = 9;
    pub const ACPI_NVS: u32 = 10;
    pub const MMIO: u32 = 11;
    pub const MMIO_PORT: u32 = 12;
    pub const PAL_CODE: u32 = 13;
    pub const PERSISTENT: u32 = 14;
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct BootInfo {
    pub version: u32,
    pub size: u32,
    pub memory_map_address: u64,
    pub memory_map_bytes: u64,
    pub memory_descriptor_size: u64,
    pub framebuffer_address: u64,
    pub framebuffer_bytes: u64,
    pub framebuffer_width: u32,
    pub framebuffer_height: u32,
    pub framebuffer_stride: u32,
    /// 0 = RGB (red in the lowest byte), 1 = BGR (blue in the lowest byte).
    pub framebuffer_format: u32,
    pub initramfs_address: u64,
    pub initramfs_bytes: u64,
    pub acpi_rsdp_address: u64,
    pub live_esp_address: u64,
    pub live_esp_bytes: u64,
}

/// Layout of one UEFI memory descriptor. The real stride is
/// `memory_descriptor_size`, which may be larger than this structure.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MemoryDescriptor {
    pub kind: u32,
    pub pad: u32,
    pub physical: u64,
    pub virtual_address: u64,
    pub pages: u64,
    pub attributes: u64,
}

impl MemoryDescriptor {
    pub fn byte_len(&self) -> Option<u64> {
        self.pages.checked_mul(4096)
    }
    pub fn phys_end(&self) -> Option<u64> {
        self.physical.checked_add(self.byte_len()?)
    }
    pub fn is_page_aligned(&self) -> bool {
        self.physical & 0xfff == 0
    }
}

impl BootInfo {
    pub fn valid(&self) -> bool {
        if self.version != BOOT_INFO_VERSION || self.size as usize != core::mem::size_of::<BootInfo>() {
            return false;
        }
        let d = self.memory_descriptor_size;
        let desc_align = core::mem::align_of::<MemoryDescriptor>() as u64;
        if self.memory_map_address == 0 || d < core::mem::size_of::<MemoryDescriptor>() as u64 || d > 4096 || d % desc_align != 0 {
            return false;
        }
        if self.memory_map_bytes == 0 || self.memory_map_bytes % d != 0
            || !Self::range_fits(self.memory_map_address, self.memory_map_bytes)
            || !Self::range_fits(self.initramfs_address, self.initramfs_bytes)
            || !Self::range_fits(self.framebuffer_address, self.framebuffer_bytes) { return false; }
        if self.acpi_rsdp_address != 0 && !Self::range_fits(self.acpi_rsdp_address, 36) { return false; }
        if self.framebuffer_address != 0 {
            if self.framebuffer_address % 4 != 0 || self.framebuffer_format > 1 || self.framebuffer_width == 0 || self.framebuffer_height == 0
                || self.framebuffer_stride < self.framebuffer_width { return false; }
            let Some(need) = (self.framebuffer_stride as u64).checked_mul(self.framebuffer_height as u64)
                .and_then(|pixels| pixels.checked_mul(4)) else { return false; };
            if need > self.framebuffer_bytes { return false; }
        }
        if self.initramfs_address == 0 && self.initramfs_bytes != 0 { return false; }
        true
    }
    fn range_fits(address: u64, bytes: u64) -> bool {
        (address != 0 || bytes == 0) && bytes <= isize::MAX as u64
            && address.checked_add(bytes).and_then(|end| usize::try_from(end).ok()).is_some()
    }
    pub fn range_within_mapped(address: u64, bytes: u64, mapped_end: u64) -> bool {
        if bytes == 0 { return true; }
        Self::range_fits(address, bytes) && address.checked_add(bytes).is_some_and(|end| end <= mapped_end)
    }
    pub fn valid_for_mapped_range(&self, mapped_end: u64) -> bool {
        self.valid()
            && Self::range_within_mapped(self.memory_map_address, self.memory_map_bytes, mapped_end)
            && Self::range_within_mapped(self.initramfs_address, self.initramfs_bytes, mapped_end)
            && (self.acpi_rsdp_address == 0 || Self::range_within_mapped(self.acpi_rsdp_address, 36, mapped_end))
    }
    /// # Safety
    /// Addresses below `mapped_end` must be readable and mapped as RAM/firmware data.
    pub unsafe fn from_ptr_checked<'a>(ptr: *const BootInfo, mapped_end: u64) -> Option<&'a BootInfo> {
        if ptr.is_null() || (ptr as usize) % core::mem::align_of::<BootInfo>() != 0 { return None; }
        if !Self::range_within_mapped(ptr as u64, core::mem::size_of::<BootInfo>() as u64, mapped_end) { return None; }
        let info = &*ptr;
        if !info.valid_for_mapped_range(mapped_end) { return None; }
        Some(info)
    }
    pub fn descriptor_count(&self) -> usize {
        self.memory_map_bytes.checked_div(self.memory_descriptor_size)
            .and_then(|n| usize::try_from(n).ok()).unwrap_or(0)
    }
    fn descriptor_address(&self, index: usize, offset: u64) -> Option<usize> {
        if !self.valid() || index >= self.descriptor_count() { return None; }
        let displacement = u64::try_from(index).ok()?.checked_mul(self.memory_descriptor_size)?;
        let start = self.memory_map_address.checked_add(offset)?;
        let end = start.checked_add(self.memory_map_bytes)?;
        let address = start.checked_add(displacement)?;
        if address.checked_add(core::mem::size_of::<MemoryDescriptor>() as u64)? > end { return None; }
        usize::try_from(end).ok()?;
        usize::try_from(address).ok()
    }
    /// # Safety
    /// The memory map must still be mapped at `memory_map_address + offset` within `mapped_end`.
    pub unsafe fn descriptors_valid(&self, offset: u64, mapped_end: u64) -> bool {
        if !self.valid() { return false; }
        let Some(start) = self.memory_map_address.checked_add(offset) else { return false; };
        if !Self::range_within_mapped(start, self.memory_map_bytes, mapped_end) { return false; }
        let n = self.descriptor_count();
        for i in 0..n {
            let Some(d) = self.descriptor(i, offset) else { return false; };
            if !d.is_page_aligned() || d.phys_end().is_none() { return false; }
        }
        true
    }
    /// # Safety
    /// The memory map must still be mapped at `memory_map_address + offset`.
    pub unsafe fn descriptor(&self, index: usize, offset: u64) -> Option<MemoryDescriptor> {
        let p = self.descriptor_address(index, offset)? as *const MemoryDescriptor;
        Some(core::ptr::read_unaligned(p))
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    fn sample() -> BootInfo {
        BootInfo { version: BOOT_INFO_VERSION, size: core::mem::size_of::<BootInfo>() as u32,
            memory_map_address: 0x1000, memory_map_bytes: 480, memory_descriptor_size: 48,
            framebuffer_address: 0x8000_0000, framebuffer_bytes: 800 * 600 * 4, framebuffer_width: 800,
            framebuffer_height: 600, framebuffer_stride: 800, framebuffer_format: 1,
            initramfs_address: 0x2000, initramfs_bytes: 2048, acpi_rsdp_address: 0, live_esp_address: 0, live_esp_bytes: 0 }
    }
    #[test] fn accepts_valid() { assert!(sample().valid()); }
    #[test] fn rejects_version() { let mut b = sample(); b.version = 1; assert!(!b.valid()); }
    #[test] fn rejects_small_framebuffer() { let mut b = sample(); b.framebuffer_bytes = 10; assert!(!b.valid()); }
    #[test] fn rejects_ragged_map() { let mut b = sample(); b.memory_map_bytes = 50; assert!(!b.valid()); }
    #[test] fn rejects_memory_map_address_overflow() {
        let mut b = sample(); b.memory_map_address = u64::MAX - 479; assert!(!b.valid());
    }
    #[test] fn rejects_initramfs_address_overflow() {
        let mut b = sample(); b.initramfs_address = u64::MAX - 2047; assert!(!b.valid());
    }
    #[test] fn rejects_framebuffer_product_overflow() {
        let mut b = sample(); b.framebuffer_stride = 1 << 31; b.framebuffer_height = 1 << 31;
        // The unchecked byte product wraps exactly to zero in release mode.
        b.framebuffer_bytes = 4096; assert!(!b.valid());
    }
    #[test] fn rejects_framebuffer_range_overflow() {
        let mut b = sample(); b.framebuffer_address = u64::MAX - 100; assert!(!b.valid());
    }
    #[test] fn descriptor_access_rejects_invalid_stride_and_mapping_offset_without_dereference() {
        let mut b = sample(); b.memory_descriptor_size = 0;
        assert_eq!(b.descriptor_count(), 0); assert_eq!(b.descriptor_address(0, 0), None);
        b = sample(); assert_eq!(b.descriptor_address(0, u64::MAX), None);
        assert_eq!(b.descriptor_address(0, u64::MAX - b.memory_map_address - 100), None);
        assert_eq!(b.descriptor_address(usize::MAX, 0), None);
        assert_eq!(b.descriptor_address(9, 0x1000), Some(0x21b0));
        assert_eq!(b.descriptor_address(10, 0), None);
    }
    #[test] fn optional_absent_ranges_remain_valid_but_nonzero_lengths_need_addresses() {
        let mut b = sample(); b.initramfs_address = 0; b.initramfs_bytes = 0;
        b.framebuffer_address = 0; b.framebuffer_bytes = 0; assert!(b.valid());
        b.framebuffer_bytes = 4; assert!(!b.valid());
        b.framebuffer_bytes = 0; b.initramfs_bytes = 1; assert!(!b.valid());
    }
    #[test] fn rejects_acpi_rsdp_overflow_unaligned_stride_and_unaligned_framebuffer() {
        let mut b = sample(); b.acpi_rsdp_address = u64::MAX - 10; assert!(!b.valid());
        b = sample(); b.memory_descriptor_size = 44; assert!(!b.valid());
        b = sample(); b.framebuffer_address = 0x8000_0002; assert!(!b.valid());
    }
    #[test] fn validates_mapped_ranges_and_checked_ptr_without_unsafe_deref() {
        let mut map = [MemoryDescriptor { kind: memory_type::CONVENTIONAL, pad: 0, physical: 0x1000, virtual_address: 0, pages: 4, attributes: 0 }; 2];
        let mut b = sample();
        b.memory_map_address = map.as_ptr() as u64;
        b.memory_map_bytes = core::mem::size_of_val(&map) as u64;
        b.memory_descriptor_size = core::mem::size_of::<MemoryDescriptor>() as u64;
        b.initramfs_address = 0; b.initramfs_bytes = 0;
        let ptr = &b as *const BootInfo;
        let end = (ptr as u64 + core::mem::size_of::<BootInfo>() as u64).max(b.memory_map_address + b.memory_map_bytes);
        unsafe {
            assert!(BootInfo::from_ptr_checked(core::ptr::null(), u64::MAX).is_none());
            let unaligned = (ptr as usize + 1) as *const BootInfo;
            assert!(BootInfo::from_ptr_checked(unaligned, u64::MAX).is_none());
            assert!(BootInfo::from_ptr_checked(ptr, end - 1).is_none());
            assert!(BootInfo::from_ptr_checked(ptr, end).is_some());
            assert!(b.descriptors_valid(0, end));
            map[1].pages = u64::MAX;
            assert!(map[1].phys_end().is_none());
            assert!(!b.descriptors_valid(0, end));
            map[1].pages = 1; map[1].physical = 0x1001;
            let _ = core::hint::black_box(&map);
            assert!(!b.descriptors_valid(0, end));
        }
    }
}
