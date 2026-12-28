const PAGE_SIZE: u64 = 4096;
const SWAP_SLOT_SIZE: u64 = 8192;

pub struct WindowsMemoryStatus {
    pub memory_load: u32,
    pub total_phys: u64,
    pub avail_phys: u64,
    pub total_pagefile: u64,
    pub avail_pagefile: u64,
    pub total_virtual: u64,
    pub avail_virtual: u64,
}

impl WindowsMemoryStatus {
    pub fn from_resources(
        total_pages: u64,
        free_pages: u64,
        swap_slots: u64,
        used_swap_slots: u64,
        total_virtual: u64,
        used_virtual: u64,
    ) -> Self {
        let total_phys = total_pages.saturating_mul(PAGE_SIZE);
        let avail_phys = free_pages.min(total_pages).saturating_mul(PAGE_SIZE);
        let swap_bytes = swap_slots.saturating_mul(SWAP_SLOT_SIZE);
        let free_swap_bytes = swap_slots
            .saturating_sub(used_swap_slots)
            .saturating_mul(SWAP_SLOT_SIZE);

        Self {
            memory_load: if total_phys == 0 {
                0
            } else {
                (((total_phys - avail_phys) as u128 * 100) / total_phys as u128) as u32
            },
            total_phys,
            avail_phys,
            total_pagefile: total_phys.saturating_add(swap_bytes),
            avail_pagefile: avail_phys.saturating_add(free_swap_bytes),
            total_virtual,
            avail_virtual: total_virtual.saturating_sub(used_virtual),
        }
    }

    pub fn extended_bytes(&self) -> [u8; 64] {
        let mut bytes = [0; 64];
        bytes[0..4].copy_from_slice(&64u32.to_le_bytes());
        bytes[4..8].copy_from_slice(&self.memory_load.to_le_bytes());
        for (offset, value) in [
            (8, self.total_phys),
            (16, self.avail_phys),
            (24, self.total_pagefile),
            (32, self.avail_pagefile),
            (40, self.total_virtual),
            (48, self.avail_virtual),
        ] {
            bytes[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    pub fn legacy_bytes(&self) -> [u8; 56] {
        let mut bytes = [0; 56];
        bytes[0..4].copy_from_slice(&56u32.to_le_bytes());
        bytes[4..8].copy_from_slice(&self.memory_load.to_le_bytes());
        for (offset, value) in [
            (8, self.total_phys),
            (16, self.avail_phys),
            (24, self.total_pagefile),
            (32, self.avail_pagefile),
            (40, self.total_virtual),
            (48, self.avail_virtual),
        ] {
            bytes[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
        }
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_physical_swap_and_virtual_memory_consistently() {
        let status = WindowsMemoryStatus::from_resources(100, 25, 10, 3, 0x10000, 0x3000);
        assert_eq!(status.memory_load, 75);
        assert_eq!(status.total_phys, 100 * PAGE_SIZE);
        assert_eq!(status.avail_phys, 25 * PAGE_SIZE);
        assert_eq!(status.total_pagefile, 100 * PAGE_SIZE + 10 * SWAP_SLOT_SIZE);
        assert_eq!(status.avail_pagefile, 25 * PAGE_SIZE + 7 * SWAP_SLOT_SIZE);
        assert_eq!(status.avail_virtual, 0xd000);
    }

    #[test]
    fn clamps_invalid_resource_counts_and_encodes_both_abis() {
        let status = WindowsMemoryStatus::from_resources(0, 1, 2, 3, 0x1000, 0x2000);
        assert_eq!(status.memory_load, 0);
        assert_eq!(status.avail_phys, 0);
        assert_eq!(status.avail_pagefile, 0);
        assert_eq!(status.avail_virtual, 0);
        assert_eq!(u32::from_le_bytes(status.extended_bytes()[0..4].try_into().unwrap()), 64);
        assert_eq!(u32::from_le_bytes(status.legacy_bytes()[0..4].try_into().unwrap()), 56);
    }
}
