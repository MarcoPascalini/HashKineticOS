// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Trusted PCI BAR extent decoding, cross-device resource conflict detection,
//! bridge window containment, and exclusive device ownership for safe MMIO.

use crate::msi::{msix_regions_valid, MsiOwner, MsixCap};

pub const MAX_DEVICES: usize = 64;
pub const MAX_CONFLICTS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarKind {
    Io,
    Mem32,
    Mem64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResourceExtent {
    pub bar_index: u8,
    pub kind: BarKind,
    pub base: u64,
    pub size: u64,
    pub prefetchable: bool,
}

impl ResourceExtent {
    pub fn end(&self) -> Option<u64> {
        self.base.checked_add(self.size)
    }

    pub fn overlaps(&self, other: &Self) -> bool {
        let is_mem_a = !matches!(self.kind, BarKind::Io);
        let is_mem_b = !matches!(other.kind, BarKind::Io);
        if is_mem_a != is_mem_b {
            return false;
        }
        let (Some(a_end), Some(b_end)) = (self.end(), other.end()) else {
            return true;
        };
        self.base < b_end && other.base < a_end
    }
}

/// Decode one BAR (or 64-bit BAR pair) from its original value and size-probe mask.
/// Returns `None` if unassigned, malformed, unaligned, or overflowing its aperture.
pub fn decode_bar_size(
    bar_index: u8,
    bar_lo: u32,
    bar_hi: Option<u32>,
    mask_lo: u32,
    mask_hi: Option<u32>,
) -> Option<ResourceExtent> {
    if bar_index >= 6 || bar_lo == u32::MAX || mask_lo == 0 || mask_lo == u32::MAX {
        return None;
    }
    if bar_lo & 1 != 0 {
        if bar_lo & 2 != 0 {
            return None;
        }
        let base = u64::from(bar_lo & !3);
        let masked = mask_lo & !3;
        if base == 0 || masked == 0 {
            return None;
        }
        let size = u64::from((!masked).wrapping_add(1));
        if size < 4 || !size.is_power_of_two() || (base & (size - 1)) != 0 {
            return None;
        }
        let end = base.checked_add(size)?;
        if end > (1u64 << 32) {
            return None;
        }
        return Some(ResourceExtent {
            bar_index,
            kind: BarKind::Io,
            base,
            size,
            prefetchable: false,
        });
    }

    let prefetchable = bar_lo & (1 << 3) != 0;
    match (bar_lo >> 1) & 3 {
        0 => {
            let base = u64::from(bar_lo & !0xF);
            let masked = mask_lo & !0xF;
            if base == 0 || masked == 0 {
                return None;
            }
            let size = u64::from((!masked).wrapping_add(1));
            if size < 16 || !size.is_power_of_two() || (base & (size - 1)) != 0 {
                return None;
            }
            let end = base.checked_add(size)?;
            if end > (1u64 << 32) {
                return None;
            }
            Some(ResourceExtent {
                bar_index,
                kind: BarKind::Mem32,
                base,
                size,
                prefetchable,
            })
        }
        2 => {
            if bar_index >= 5 {
                return None;
            }
            let b_hi = bar_hi?;
            let m_hi = mask_hi?;
            if b_hi == u32::MAX && (bar_lo & !0xF) == !0xF {
                return None;
            }
            let base = (u64::from(b_hi) << 32) | u64::from(bar_lo & !0xF);
            let mask = (u64::from(m_hi) << 32) | u64::from(mask_lo & !0xF);
            if base == 0 || mask == 0 || mask == u64::MAX {
                return None;
            }
            let size = (!mask).wrapping_add(1);
            if size < 16 || !size.is_power_of_two() || (base & (size - 1)) != 0 {
                return None;
            }
            let _end = base.checked_add(size)?;
            Some(ResourceExtent {
                bar_index,
                kind: BarKind::Mem64,
                base,
                size,
                prefetchable,
            })
        }
        _ => None,
    }
}

/// Decoded PCI-to-PCI bridge (header type 1) forwarding windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BridgeWindows {
    pub io: Option<(u64, u64)>,
    pub mem: Option<(u64, u64)>,
    pub pref: Option<(u64, u64)>,
}

impl BridgeWindows {
    /// Decode bridge windows from config dwords at 0x1C, 0x20, 0x24, 0x28, 0x2C.
    pub fn decode(reg1c: u32, reg20: u32, reg24: u32, reg28: u32, reg2c: u32) -> Self {
        let io_base_lo = (reg1c & 0xFF) as u8;
        let io_limit_lo = ((reg1c >> 8) & 0xFF) as u8;
        let io = if (io_base_lo & 0xF) <= 1 && (io_limit_lo & 0xF) <= 1 {
            let base = u64::from(io_base_lo & 0xF0) << 8;
            let limit = (u64::from(io_limit_lo & 0xF0) << 8) | 0xFFF;
            if base <= limit && (base != 0 || limit != 0xFFF) {
                limit.checked_add(1).map(|end| (base, end))
            } else {
                None
            }
        } else {
            None
        };

        let mem_base = u64::from((reg20 & 0xFFF0) as u32) << 16;
        let mem_limit = (u64::from(((reg20 >> 16) & 0xFFF0) as u32) << 16) | 0xF_FFFF;
        let mem = if mem_base <= mem_limit {
            mem_limit.checked_add(1).map(|end| (mem_base, end))
        } else {
            None
        };

        let p_base_lo = (reg24 & 0xFFF0) as u64;
        let p_limit_lo = ((reg24 >> 16) & 0xFFF0) as u64;
        let is_64 = (reg24 & 0xF) == 1 && ((reg24 >> 16) & 0xF) == 1;
        let p_base = (if is_64 { u64::from(reg28) << 32 } else { 0 }) | (p_base_lo << 16);
        let p_limit = (if is_64 { u64::from(reg2c) << 32 } else { 0 }) | (p_limit_lo << 16) | 0xF_FFFF;
        let pref = if p_base <= p_limit {
            p_limit.checked_add(1).map(|end| (p_base, end))
        } else {
            None
        };

        Self { io, mem, pref }
    }

    pub fn contains(&self, ext: &ResourceExtent) -> bool {
        let Some(end) = ext.end() else { return false; };
        match ext.kind {
            BarKind::Io => self.io.is_some_and(|(a, b)| ext.base >= a && end <= b),
            BarKind::Mem32 | BarKind::Mem64 => {
                let in_mem = self.mem.is_some_and(|(a, b)| ext.base >= a && end <= b);
                let in_pref = ext.prefetchable && self.pref.is_some_and(|(a, b)| ext.base >= a && end <= b);
                in_mem || in_pref
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictKind {
    RamOverlap,
    DeviceOverlap(MsiOwner),
    IntraFunctionOverlap,
    BridgeWindowViolation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConflictRecord {
    pub owner: MsiOwner,
    pub bar_index: u8,
    pub kind: ConflictKind,
}

#[derive(Clone, Copy)]
struct FunctionRecord {
    owner: MsiOwner,
    claimed_by: Option<&'static str>,
    extents: [Option<ResourceExtent>; 6],
    trusted: bool,
    conflict: bool,
}

impl FunctionRecord {
    const fn empty(owner: MsiOwner) -> Self {
        Self {
            owner,
            claimed_by: None,
            extents: [None; 6],
            trusted: false,
            conflict: false,
        }
    }
}

/// Cross-device PCI BAR extent and ownership registry.
pub struct ResourceRegistry {
    records: [Option<FunctionRecord>; MAX_DEVICES],
    conflicts: [Option<ConflictRecord>; MAX_CONFLICTS],
    conflict_count: usize,
}

impl ResourceRegistry {
    pub const fn new() -> Self {
        Self {
            records: [None; MAX_DEVICES],
            conflicts: [None; MAX_CONFLICTS],
            conflict_count: 0,
        }
    }

    fn record_conflict(&mut self, owner: MsiOwner, bar_index: u8, kind: ConflictKind) {
        if self.conflict_count < MAX_CONFLICTS {
            self.conflicts[self.conflict_count] = Some(ConflictRecord { owner, bar_index, kind });
            self.conflict_count += 1;
        }
    }

    fn find_idx(&self, owner: MsiOwner) -> Option<usize> {
        self.records.iter().position(|r| r.is_some_and(|rec| rec.owner == owner))
    }

    /// Register trusted BAR extents for a PCI function and verify against RAM and all prior functions.
    pub fn register_extents(
        &mut self,
        owner: MsiOwner,
        extents: &[ResourceExtent],
        ram_ranges: &[(u64, u64)],
    ) -> bool {
        let slot = if let Some(i) = self.find_idx(owner) {
            i
        } else if let Some(i) = self.records.iter().position(|r| r.is_none()) {
            i
        } else {
            return false;
        };

        let mut rec = FunctionRecord::empty(owner);
        rec.trusted = true;

        // Validate intra-function consistency, 64-bit BAR slot reservation, and RAM bounds.
        let mut occupied_slots = [false; 6];
        for ext in extents {
            let idx = ext.bar_index as usize;
            let is_mem64 = matches!(ext.kind, BarKind::Mem64);
            if ext.bar_index >= 6
                || (is_mem64 && ext.bar_index >= 5)
                || occupied_slots[idx]
                || (is_mem64 && occupied_slots[idx + 1])
                || ext.base == 0
                || ext.size == 0
                || !ext.size.is_power_of_two()
                || (ext.base & (ext.size - 1)) != 0
            {
                rec.conflict = true;
                self.record_conflict(owner, ext.bar_index, ConflictKind::IntraFunctionOverlap);
                continue;
            }
            let Some(end) = ext.end() else {
                rec.conflict = true;
                self.record_conflict(owner, ext.bar_index, ConflictKind::IntraFunctionOverlap);
                continue;
            };
            if !matches!(ext.kind, BarKind::Io)
                && ram_ranges.iter().any(|&(rs, re)| rs < end && ext.base < re)
            {
                rec.conflict = true;
                self.record_conflict(owner, ext.bar_index, ConflictKind::RamOverlap);
            }
            for prev in rec.extents.iter().flatten() {
                if ext.overlaps(prev) {
                    rec.conflict = true;
                    self.record_conflict(owner, ext.bar_index, ConflictKind::IntraFunctionOverlap);
                }
            }
            occupied_slots[idx] = true;
            if is_mem64 {
                occupied_slots[idx + 1] = true;
            }
            rec.extents[idx] = Some(*ext);
        }

        // Cross-device overlap check against all previously registered functions.
        for (other_idx, maybe_other) in self.records.iter_mut().enumerate() {
            if other_idx == slot {
                continue;
            }
            let Some(other) = maybe_other.as_mut() else {
                continue;
            };
            for ext in rec.extents.iter().flatten() {
                for o_ext in other.extents.iter().flatten() {
                    if ext.overlaps(o_ext) {
                        rec.conflict = true;
                        other.conflict = true;
                        if self.conflict_count < MAX_CONFLICTS {
                            self.conflicts[self.conflict_count] = Some(ConflictRecord {
                                owner,
                                bar_index: ext.bar_index,
                                kind: ConflictKind::DeviceOverlap(other.owner),
                            });
                            self.conflict_count += 1;
                        }
                    }
                }
            }
        }

        self.records[slot] = Some(rec);
        !rec.conflict
    }

    pub fn mark_bridge_violation(&mut self, owner: MsiOwner, bar_index: u8) {
        if let Some(i) = self.find_idx(owner) {
            if let Some(rec) = self.records[i].as_mut() {
                rec.conflict = true;
            }
        }
        self.record_conflict(owner, bar_index, ConflictKind::BridgeWindowViolation);
    }

    /// Validate all registered extents of `owner` against upstream bridge forwarding windows.
    /// Marks any out-of-window BAR as a `BridgeWindowViolation` and returns `false` on violation.
    pub fn validate_bridge_windows(&mut self, owner: MsiOwner, windows: &BridgeWindows) -> bool {
        let Some(exts) = self.extents_of(owner) else {
            return false;
        };
        let mut ok = true;
        for ext in exts.iter().flatten() {
            if !windows.contains(ext) {
                self.mark_bridge_violation(owner, ext.bar_index);
                ok = false;
            }
        }
        ok
    }

    /// Exclusively claim a PCI function for a driver. Fails if already claimed by another driver.
    pub fn claim_owner(&mut self, owner: MsiOwner, driver: &'static str) -> bool {
        let Some(idx) = self.find_idx(owner) else {
            return false;
        };
        let Some(rec) = self.records[idx].as_mut() else {
            return false;
        };
        if let Some(existing) = rec.claimed_by {
            return existing == driver;
        }
        rec.claimed_by = Some(driver);
        true
    }

    pub fn release_owner(&mut self, owner: MsiOwner, driver: &'static str) -> bool {
        let Some(idx) = self.find_idx(owner) else {
            return false;
        };
        let Some(rec) = self.records[idx].as_mut() else {
            return false;
        };
        if rec.claimed_by != Some(driver) {
            return false;
        }
        rec.claimed_by = None;
        true
    }

    pub fn owner_of(&self, owner: MsiOwner) -> Option<&'static str> {
        let idx = self.find_idx(owner)?;
        self.records[idx].and_then(|r| r.claimed_by)
    }

    pub fn is_owned_and_clean(&self, owner: MsiOwner, driver: &'static str) -> bool {
        let Some(idx) = self.find_idx(owner) else {
            return false;
        };
        let Some(rec) = self.records[idx] else {
            return false;
        };
        rec.trusted && !rec.conflict && rec.claimed_by == Some(driver)
    }

    pub fn has_conflict(&self, owner: MsiOwner) -> bool {
        self.find_idx(owner)
            .and_then(|i| self.records[i])
            .is_some_and(|r| r.conflict)
    }

    pub fn extents_of(&self, owner: MsiOwner) -> Option<[Option<ResourceExtent>; 6]> {
        let idx = self.find_idx(owner)?;
        Some(self.records[idx]?.extents)
    }

    pub fn memory_lengths_of(&self, owner: MsiOwner) -> Option<[Option<u64>; 6]> {
        let exts = self.extents_of(owner)?;
        let mut lens = [None; 6];
        for i in 0..6 {
            if let Some(e) = exts[i] {
                if !matches!(e.kind, BarKind::Io) {
                    lens[i] = Some(e.size);
                }
            }
        }
        Some(lens)
    }

    /// Authorize memory-mapped I/O access to `bar_index` ONLY for the exclusive, conflict-free owner.
    pub fn authorize_mmio(&self, owner: MsiOwner, driver: &'static str, bar_index: u8) -> Option<(u64, u64)> {
        if bar_index >= 6 || !self.is_owned_and_clean(owner, driver) {
            return None;
        }
        let exts = self.extents_of(owner)?;
        let ext = exts[bar_index as usize]?;
        if matches!(ext.kind, BarKind::Io) {
            return None;
        }
        Some((ext.base, ext.size))
    }

    /// Authorize live MSI-X table/PBA physical extents for an exclusive, conflict-free owner.
    pub fn authorize_msix_mmio(
        &self,
        owner: MsiOwner,
        driver: &'static str,
        cap: &MsixCap,
    ) -> Option<((u64, u64), (u64, u64))> {
        if !self.is_owned_and_clean(owner, driver) {
            return None;
        }
        let lens = self.memory_lengths_of(owner)?;
        if !msix_regions_valid(cap, &lens) {
            return None;
        }
        let exts = self.extents_of(owner)?;
        let t_bar = exts[cap.table_bar as usize]?;
        let p_bar = exts[cap.pba_bar as usize]?;
        let t_pa = t_bar.base.checked_add(u64::from(cap.table_offset))?;
        let p_pa = p_bar.base.checked_add(u64::from(cap.pba_offset))?;
        let t_len = u64::from(cap.table_size) * 16;
        let p_len = ((u64::from(cap.table_size) + 63) / 64) * 8;
        Some(((t_pa, t_len), (p_pa, p_len)))
    }

    pub fn conflicts(&self) -> &[Option<ConflictRecord>] {
        &self.conflicts[..self.conflict_count]
    }

    pub fn counts(&self) -> (usize, usize, usize) {
        let total = self.records.iter().flatten().count();
        let claimed = self.records.iter().flatten().filter(|r| r.claimed_by.is_some()).count();
        let conflicted = self.records.iter().flatten().filter(|r| r.conflict).count();
        (total, claimed, conflicted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_size_decoding_and_bounds() {
        // 4 KiB Mem32 at 0xFE00_0000
        assert_eq!(
            decode_bar_size(0, 0xFE00_0000, None, 0xFFFF_F000, None),
            Some(ResourceExtent { bar_index: 0, kind: BarKind::Mem32, base: 0xFE00_0000, size: 4096, prefetchable: false })
        );
        // 64 KiB prefetchable Mem64 at 0x1_0000_0000
        assert_eq!(
            decode_bar_size(0, 0x0000_000C, Some(0x1), 0xFFFF_000C, Some(0xFFFF_FFFF)),
            Some(ResourceExtent { bar_index: 0, kind: BarKind::Mem64, base: 0x1_0000_0000, size: 0x1_0000, prefetchable: true })
        );
        // 256-byte I/O at 0xC000
        assert_eq!(
            decode_bar_size(4, 0xC001, None, 0xFFFF_FF01, None),
            Some(ResourceExtent { bar_index: 4, kind: BarKind::Io, base: 0xC000, size: 256, prefetchable: false })
        );
        // Unaligned, zero base, or non-power-of-2 mask rejected
        assert_eq!(decode_bar_size(0, 0x0000_0000, None, 0xFFFF_F000, None), None);
        assert_eq!(decode_bar_size(0, 0xFE00_1000, None, 0xFFFF_0000, None), None);
        assert_eq!(decode_bar_size(0, 0xFE00_0000, None, 0xFFFF_A000, None), None);
        assert_eq!(decode_bar_size(5, 0x0000_000C, Some(0x1), 0xFFFF_F00C, Some(0xFFFF_FFFF)), None);
    }

    #[test]
    fn cross_device_conflict_and_ram_overlap_block_mmio() {
        let mut reg = ResourceRegistry::new();
        let dev_a = MsiOwner::new(0, 0, 1, 0).unwrap();
        let dev_b = MsiOwner::new(0, 0, 2, 0).unwrap();
        let dev_c = MsiOwner::new(0, 0, 3, 0).unwrap();
        let ram = [(0x10_0000u64, 0x2000_0000u64)];

        assert!(reg.register_extents(
            dev_a,
            &[ResourceExtent { bar_index: 0, kind: BarKind::Mem32, base: 0xFE00_0000, size: 0x4000, prefetchable: false }],
            &ram,
        ));
        assert!(reg.claim_owner(dev_a, "nvme"));
        assert!(!reg.claim_owner(dev_a, "other")); // exclusive ownership
        assert_eq!(reg.authorize_mmio(dev_a, "nvme", 0), Some((0xFE00_0000, 0x4000)));
        assert_eq!(reg.authorize_mmio(dev_a, "other", 0), None);

        // dev_b overlaps dev_a -> both marked conflicted and MMIO refused
        assert!(!reg.register_extents(
            dev_b,
            &[ResourceExtent { bar_index: 0, kind: BarKind::Mem32, base: 0xFE00_2000, size: 0x2000, prefetchable: false }],
            &ram,
        ));
        assert!(reg.has_conflict(dev_a));
        assert!(reg.has_conflict(dev_b));
        assert_eq!(reg.authorize_mmio(dev_a, "nvme", 0), None);

        // dev_c overlaps RAM -> marked conflicted
        assert!(!reg.register_extents(
            dev_c,
            &[ResourceExtent { bar_index: 0, kind: BarKind::Mem32, base: 0x1000_0000, size: 0x1000, prefetchable: false }],
            &ram,
        ));
        assert!(reg.has_conflict(dev_c));
    }

    #[test]
    fn bridge_window_and_msix_authorization() {
        let bw = BridgeWindows::decode(0xE0D0, 0xFEB0_FE00, 0xF011_F001, 0x1, 0x1);
        let good = ResourceExtent { bar_index: 0, kind: BarKind::Mem32, base: 0xFE00_0000, size: 0x4000, prefetchable: false };
        let bad = ResourceExtent { bar_index: 1, kind: BarKind::Mem32, base: 0xFD00_0000, size: 0x4000, prefetchable: false };
        assert!(bw.contains(&good));
        assert!(!bw.contains(&bad));

        let mut reg = ResourceRegistry::new();
        let dev = MsiOwner::new(0, 1, 0, 0).unwrap();
        assert!(reg.register_extents(dev, &[good], &[]));
        assert!(reg.claim_owner(dev, "virtio"));
        let cap = MsixCap { offset: 0x50, table_size: 4, table_bar: 0, table_offset: 0x1000, pba_bar: 0, pba_offset: 0x2000 };
        assert_eq!(
            reg.authorize_msix_mmio(dev, "virtio", &cap),
            Some(((0xFE00_1000, 64), (0xFE00_2000, 8)))
        );
        assert_eq!(reg.authorize_msix_mmio(dev, "intruder", &cap), None);
        assert!(reg.release_owner(dev, "virtio"));
        assert_eq!(reg.authorize_msix_mmio(dev, "virtio", &cap), None);
    }

    #[test]
    fn mem64_slot_collision_and_malformed_extent_rejected() {
        let mut reg = ResourceRegistry::new();
        let dev = MsiOwner::new(0, 0, 4, 0).unwrap();
        let mem64 = ResourceExtent { bar_index: 0, kind: BarKind::Mem64, base: 0x1_0000_0000, size: 0x1_0000, prefetchable: true };
        let colliding_slot = ResourceExtent { bar_index: 1, kind: BarKind::Mem32, base: 0xFE10_0000, size: 0x1000, prefetchable: false };
        assert!(!reg.register_extents(dev, &[mem64, colliding_slot], &[]));
        assert!(reg.has_conflict(dev));

        let dev2 = MsiOwner::new(0, 0, 5, 0).unwrap();
        let unaligned = ResourceExtent { bar_index: 0, kind: BarKind::Mem32, base: 0xFE00_1000, size: 0x4000, prefetchable: false };
        assert!(!reg.register_extents(dev2, &[unaligned], &[]));
        assert!(reg.has_conflict(dev2));
    }

    #[test]
    fn bridge_window_overflow_and_containment_enforcement() {
        // Max 64-bit prefetchable limit (u64::MAX) must not panic on +1.
        let bw_max = BridgeWindows::decode(0, 0x0000_FFF0, 0xFFF1_0001, 0, u32::MAX);
        assert_eq!(bw_max.pref, None);

        let bw = BridgeWindows::decode(0xE0D0, 0xFEB0_FE00, 0xF011_F001, 0x1, 0x1);
        let mut reg = ResourceRegistry::new();
        let dev = MsiOwner::new(0, 2, 0, 0).unwrap();
        let out_of_window = ResourceExtent { bar_index: 0, kind: BarKind::Mem32, base: 0xFD00_0000, size: 0x4000, prefetchable: false };
        assert!(reg.register_extents(dev, &[out_of_window], &[]));
        assert!(reg.claim_owner(dev, "xhci"));
        assert!(!reg.validate_bridge_windows(dev, &bw));
        assert!(reg.has_conflict(dev));
        assert_eq!(reg.authorize_mmio(dev, "xhci", 0), None);
        let cap = MsixCap { offset: 0x50, table_size: 4, table_bar: 0, table_offset: 0x1000, pba_bar: 0, pba_offset: 0x2000 };
        assert_eq!(reg.authorize_msix_mmio(dev, "xhci", &cap), None);
    }
}
