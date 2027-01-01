// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Heterogeneous multi-device logical storage pool for HKFS2 (ST-FS-02).
//! Supports `Single` (concatenation), `Mirror` (N-way replication with degraded read fallback),
//! and `Stripe` (fixed stripe-unit interleaving), plus scrub and resilver (`no_std` + `alloc`,
//! checked 64-bit LBA arithmetic, zero `unsafe`).
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoolError {
    InvalidConfig,
    DuplicateMember,
    MemberNotFound,
    OutOfBounds,
    DegradedUnreadable,
    ReplicaWriteFailed,
    ReplicaFlushFailed,
    Overflow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RaidMode {
    Single,
    Mirror,
    Stripe { stripe_blocks: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberState {
    Online,
    Degraded,
    Offline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolMember {
    pub id: u32,
    pub total_blocks: u64,
    pub state: MemberState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoolConfig {
    pub block_size: u32,
    pub mode: RaidMode,
    pub members: Vec<PoolMember>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhysicalLoc {
    pub member_id: u32,
    pub lba: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScrubReport {
    pub checked_blocks: u64,
    pub mismatches: u64,
    pub unreadable_blocks: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RebalanceMove {
    pub logical_lba: u64,
    pub from: PhysicalLoc,
    pub to: PhysicalLoc,
}

#[derive(Clone, Debug)]
pub struct StoragePool {
    config: PoolConfig,
    usable: u64,
}

impl StoragePool {
    pub fn new(config: PoolConfig) -> Result<Self, PoolError> {
        if config.members.is_empty() || config.block_size < 512 || !config.block_size.is_power_of_two() {
            return Err(PoolError::InvalidConfig);
        }
        for (i, m) in config.members.iter().enumerate() {
            if m.total_blocks == 0 { return Err(PoolError::InvalidConfig); }
            if config.members[..i].iter().any(|o| o.id == m.id) { return Err(PoolError::DuplicateMember); }
        }
        let usable = match config.mode {
            RaidMode::Single => {
                let mut sum = 0u64;
                for m in &config.members {
                    sum = sum.checked_add(m.total_blocks).ok_or(PoolError::Overflow)?;
                }
                sum
            }
            RaidMode::Mirror => {
                if config.members.len() < 2 { return Err(PoolError::InvalidConfig); }
                config.members.iter().map(|m| m.total_blocks).min().unwrap_or(0)
            }
            RaidMode::Stripe { stripe_blocks } => {
                if stripe_blocks == 0 { return Err(PoolError::InvalidConfig); }
                let min_b = config.members.iter().map(|m| m.total_blocks).min().unwrap_or(0);
                let stripes_per_member = min_b / stripe_blocks;
                if stripes_per_member == 0 { return Err(PoolError::InvalidConfig); }
                stripes_per_member
                    .checked_mul(stripe_blocks).ok_or(PoolError::Overflow)?
                    .checked_mul(config.members.len() as u64).ok_or(PoolError::Overflow)?
            }
        };
        Ok(Self { config, usable })
    }

    pub fn config(&self) -> &PoolConfig { &self.config }
    pub fn usable_blocks(&self) -> u64 { self.usable }

    pub fn set_member_state(&mut self, member_id: u32, state: MemberState) -> Result<(), PoolError> {
        let m = self.config.members.iter_mut().find(|m| m.id == member_id).ok_or(PoolError::MemberNotFound)?;
        m.state = state;
        Ok(())
    }

    fn member_state(&self, member_id: u32) -> Option<MemberState> {
        self.config.members.iter().find(|m| m.id == member_id).map(|m| m.state)
    }

    /// Map a logical block address to one (Single/Stripe) or more (Mirror) physical locations.
    pub fn map_block(&self, logical_lba: u64) -> Result<Vec<PhysicalLoc>, PoolError> {
        if logical_lba >= self.usable { return Err(PoolError::OutOfBounds); }
        match self.config.mode {
            RaidMode::Single => {
                let mut rem = logical_lba;
                for m in &self.config.members {
                    if rem < m.total_blocks {
                        return Ok(alloc::vec![PhysicalLoc { member_id: m.id, lba: rem }]);
                    }
                    rem -= m.total_blocks;
                }
                Err(PoolError::OutOfBounds)
            }
            RaidMode::Mirror => {
                Ok(self.config.members.iter().map(|m| PhysicalLoc { member_id: m.id, lba: logical_lba }).collect())
            }
            RaidMode::Stripe { stripe_blocks } => {
                let n = self.config.members.len() as u64;
                let stripe_idx = logical_lba / stripe_blocks;
                let offset = logical_lba % stripe_blocks;
                let member_idx = (stripe_idx % n) as usize;
                let row = stripe_idx / n;
                let phys_lba = row.checked_mul(stripe_blocks).ok_or(PoolError::Overflow)?
                    .checked_add(offset).ok_or(PoolError::Overflow)?;
                Ok(alloc::vec![PhysicalLoc { member_id: self.config.members[member_idx].id, lba: phys_lba }])
            }
        }
    }

    /// Map a contiguous logical extent `[start_lba, start_lba + blocks)` with checked arithmetic.
    pub fn plan_extent(&self, start_lba: u64, blocks: u64) -> Result<Vec<Vec<PhysicalLoc>>, PoolError> {
        let end = start_lba.checked_add(blocks).ok_or(PoolError::Overflow)?;
        if end > self.usable { return Err(PoolError::OutOfBounds); }
        let mut out = Vec::with_capacity(blocks as usize);
        for lba in start_lba..end { out.push(self.map_block(lba)?); }
        Ok(out)
    }

    /// Read a logical block, falling back across healthy `Online` replicas in `Mirror` mode.
    pub fn read_block<F>(&self, logical_lba: u64, mut read_phys: F) -> Result<Vec<u8>, PoolError>
    where
        F: FnMut(u32, u64) -> Option<Vec<u8>>,
    {
        let locs = self.map_block(logical_lba)?;
        for loc in locs {
            if self.member_state(loc.member_id) != Some(MemberState::Online) { continue; }
            if let Some(data) = read_phys(loc.member_id, loc.lba) {
                return Ok(data);
            }
        }
        Err(PoolError::DegradedUnreadable)
    }

    /// Write a logical block across mapped physical targets.
    /// In `Mirror` mode, writes to all `Online` members, degrading any failing replica
    /// so long as at least one `Online` replica commits; fails if zero replicas succeed.
    /// In `Single` or `Stripe` mode, requires the mapped member to be `Online` and succeed.
    pub fn write_block<W>(&mut self, logical_lba: u64, data: &[u8], mut write_phys: W) -> Result<usize, PoolError>
    where
        W: FnMut(u32, u64, &[u8]) -> bool,
    {
        if data.len() != self.config.block_size as usize {
            return Err(PoolError::InvalidConfig);
        }
        let locs = self.map_block(logical_lba)?;
        match self.config.mode {
            RaidMode::Mirror => {
                let mut written = 0usize;
                let mut failed_ids = Vec::new();
                for loc in locs {
                    if self.member_state(loc.member_id) != Some(MemberState::Online) {
                        continue;
                    }
                    if write_phys(loc.member_id, loc.lba, data) {
                        written += 1;
                    } else {
                        failed_ids.push(loc.member_id);
                    }
                }
                if written == 0 {
                    return Err(PoolError::DegradedUnreadable);
                }
                for id in failed_ids {
                    let _ = self.set_member_state(id, MemberState::Degraded);
                }
                Ok(written)
            }
            RaidMode::Single | RaidMode::Stripe { .. } => {
                let loc = locs[0];
                if self.member_state(loc.member_id) != Some(MemberState::Online) {
                    return Err(PoolError::DegradedUnreadable);
                }
                if write_phys(loc.member_id, loc.lba, data) {
                    Ok(1)
                } else {
                    Err(PoolError::DegradedUnreadable)
                }
            }
        }
    }

    /// Write a block to both members of a two-member mirror.
    /// Any partial write fails the operation and degrades failed members; the
    /// caller must abort its transaction and recover before allowing new writes.
    pub fn write_two_way<W>(&mut self, logical_lba: u64, data: &[u8], mut write_phys: W) -> Result<(), PoolError>
    where
        W: FnMut(u32, u64, &[u8]) -> bool,
    {
        if data.len() != self.config.block_size as usize
            || self.config.mode != RaidMode::Mirror
            || self.config.members.len() != 2
        {
            return Err(PoolError::InvalidConfig);
        }
        let locations = self.map_block(logical_lba)?;
        if locations.len() != 2 || locations.iter().any(|loc| self.member_state(loc.member_id) != Some(MemberState::Online)) {
            return Err(PoolError::DegradedUnreadable);
        }
        let mut failed = Vec::new();
        for loc in locations {
            if !write_phys(loc.member_id, loc.lba, data) {
                failed.push(loc.member_id);
            }
        }
        if !failed.is_empty() {
            for id in failed { self.set_member_state(id, MemberState::Degraded)?; }
            return Err(PoolError::ReplicaWriteFailed);
        }
        Ok(())
    }

    /// Flush both members before a mirrored transaction may be published.
    /// A partial flush is an error even if one copy is durable.
    pub fn flush_two_way<F>(&mut self, mut flush_phys: F) -> Result<(), PoolError>
    where
        F: FnMut(u32) -> bool,
    {
        if self.config.mode != RaidMode::Mirror || self.config.members.len() != 2 {
            return Err(PoolError::InvalidConfig);
        }
        let members: Vec<u32> = self.config.members.iter().map(|m| m.id).collect();
        if members.iter().any(|id| self.member_state(*id) != Some(MemberState::Online)) {
            return Err(PoolError::DegradedUnreadable);
        }
        let mut failed = Vec::new();
        for id in members {
            if !flush_phys(id) { failed.push(id); }
        }
        if !failed.is_empty() {
            for id in failed { self.set_member_state(id, MemberState::Degraded)?; }
            return Err(PoolError::ReplicaFlushFailed);
        }
        Ok(())
    }

    /// Scrub `[start_lba, start_lba + blocks)`: verify readability and (for Mirror) replica equality.
    pub fn scrub_range<F>(&self, start_lba: u64, blocks: u64, mut read_phys: F) -> Result<ScrubReport, PoolError>
    where
        F: FnMut(u32, u64) -> Option<Vec<u8>>,
    {
        let end = start_lba.checked_add(blocks).ok_or(PoolError::Overflow)?;
        if end > self.usable { return Err(PoolError::OutOfBounds); }
        let mut rep = ScrubReport::default();
        for lba in start_lba..end {
            rep.checked_blocks += 1;
            let locs = self.map_block(lba)?;
            let mut first: Option<Vec<u8>> = None;
            let mut mismatch = false;
            for loc in locs {
                if self.member_state(loc.member_id) != Some(MemberState::Online) { continue; }
                if let Some(data) = read_phys(loc.member_id, loc.lba) {
                    if let Some(ref ref_data) = first {
                        if ref_data != &data { mismatch = true; }
                    } else {
                        first = Some(data);
                    }
                }
            }
            if first.is_none() { rep.unreadable_blocks += 1; }
            if mismatch { rep.mismatches += 1; }
        }
        Ok(rep)
    }

    /// Resilver a `Degraded` or `Offline` mirror member from any healthy `Online` peer.
    pub fn resilver_member<R, W>(
        &mut self,
        target_member: u32,
        mut read_phys: R,
        mut write_phys: W,
    ) -> Result<u64, PoolError>
    where
        R: FnMut(u32, u64) -> Option<Vec<u8>>,
        W: FnMut(u32, u64, &[u8]) -> bool,
    {
        if self.config.mode != RaidMode::Mirror { return Err(PoolError::InvalidConfig); }
        if self.member_state(target_member).is_none() { return Err(PoolError::MemberNotFound); }
        let source_id = self.config.members.iter()
            .find(|m| m.id != target_member && m.state == MemberState::Online)
            .map(|m| m.id)
            .ok_or(PoolError::DegradedUnreadable)?;
        let mut copied = 0u64;
        for lba in 0..self.usable {
            let data = read_phys(source_id, lba).ok_or(PoolError::DegradedUnreadable)?;
            if !write_phys(target_member, lba, &data) { return Err(PoolError::DegradedUnreadable); }
            copied += 1;
        }
        self.set_member_state(target_member, MemberState::Online)?;
        Ok(copied)
    }

    /// Online replacement of `old_member_id` with `new_member` (must be at least as large).
    /// Copies all physical blocks belonging to `old_member_id` (or from an online mirror peer)
    /// before swapping the member into the pool and marking it `Online`.
    pub fn replace_member<R, W>(
        &mut self,
        old_member_id: u32,
        new_member: PoolMember,
        mut read_phys: R,
        mut write_phys: W,
    ) -> Result<u64, PoolError>
    where
        R: FnMut(u32, u64) -> Option<Vec<u8>>,
        W: FnMut(u32, u64, &[u8]) -> bool,
    {
        if new_member.total_blocks == 0 {
            return Err(PoolError::InvalidConfig);
        }
        let idx = self.config.members.iter().position(|m| m.id == old_member_id)
            .ok_or(PoolError::MemberNotFound)?;
        if self.config.members.iter().enumerate().any(|(i, m)| i != idx && m.id == new_member.id) {
            return Err(PoolError::DuplicateMember);
        }
        let old = self.config.members[idx];
        if new_member.total_blocks < old.total_blocks {
            return Err(PoolError::InvalidConfig);
        }

        let (source_id, blocks_to_copy) = match self.config.mode {
            RaidMode::Mirror => {
                let src = if old.state == MemberState::Online {
                    old.id
                } else {
                    self.config.members.iter()
                        .find(|m| m.id != old.id && m.state == MemberState::Online)
                        .map(|m| m.id)
                        .ok_or(PoolError::DegradedUnreadable)?
                };
                (src, self.usable)
            }
            RaidMode::Single => {
                if old.state != MemberState::Online {
                    return Err(PoolError::DegradedUnreadable);
                }
                (old.id, old.total_blocks)
            }
            RaidMode::Stripe { .. } => {
                if old.state != MemberState::Online {
                    return Err(PoolError::DegradedUnreadable);
                }
                let per_member = self.usable / (self.config.members.len() as u64);
                (old.id, per_member)
            }
        };

        let mut copied = 0u64;
        for lba in 0..blocks_to_copy {
            let data = read_phys(source_id, lba).ok_or(PoolError::DegradedUnreadable)?;
            if !write_phys(new_member.id, lba, &data) {
                return Err(PoolError::DegradedUnreadable);
            }
            copied = copied.checked_add(1).ok_or(PoolError::Overflow)?;
        }

        let mut next_cfg = self.config.clone();
        next_cfg.members[idx] = PoolMember {
            id: new_member.id,
            total_blocks: new_member.total_blocks,
            state: MemberState::Online,
        };
        let rebuilt = StoragePool::new(next_cfg)?;
        self.config = rebuilt.config;
        self.usable = rebuilt.usable;
        Ok(copied)
    }

    /// Plan physical block moves required to rebalance from the current pool layout
    /// into `target_config` without losing any existing logical blocks.
    pub fn plan_rebalance(&self, target_config: &PoolConfig) -> Result<Vec<RebalanceMove>, PoolError> {
        let target = StoragePool::new(target_config.clone())?;
        if target.config.block_size != self.config.block_size || target.usable < self.usable {
            return Err(PoolError::InvalidConfig);
        }
        let mut moves = Vec::new();
        for lba in 0..self.usable {
            let src_locs = self.map_block(lba)?;
            let src = src_locs.iter()
                .copied()
                .find(|loc| self.member_state(loc.member_id) == Some(MemberState::Online))
                .ok_or(PoolError::DegradedUnreadable)?;
            let dst_locs = target.map_block(lba)?;
            for dst in dst_locs {
                if !src_locs.contains(&dst) {
                    moves.push(RebalanceMove { logical_lba: lba, from: src, to: dst });
                }
            }
        }
        Ok(moves)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::collections::BTreeMap;

    #[test]
    fn single_heterogeneous_mapping_and_bounds() {
        let pool = StoragePool::new(PoolConfig {
            block_size: 4096,
            mode: RaidMode::Single,
            members: alloc::vec![
                PoolMember { id: 1, total_blocks: 10, state: MemberState::Online },
                PoolMember { id: 2, total_blocks: 25, state: MemberState::Online },
            ],
        }).unwrap();
        assert_eq!(pool.usable_blocks(), 35);
        assert_eq!(pool.map_block(9).unwrap(), alloc::vec![PhysicalLoc { member_id: 1, lba: 9 }]);
        assert_eq!(pool.map_block(10).unwrap(), alloc::vec![PhysicalLoc { member_id: 2, lba: 0 }]);
        assert_eq!(pool.map_block(35), Err(PoolError::OutOfBounds));
    }

    #[test]
    fn stripe_mapping_and_capacity() {
        let pool = StoragePool::new(PoolConfig {
            block_size: 4096,
            mode: RaidMode::Stripe { stripe_blocks: 4 },
            members: alloc::vec![
                PoolMember { id: 10, total_blocks: 10, state: MemberState::Online },
                PoolMember { id: 20, total_blocks: 20, state: MemberState::Online },
            ],
        }).unwrap();
        // min_b = 10 -> 2 stripes of 4 per member -> 16 usable blocks
        assert_eq!(pool.usable_blocks(), 16);
        assert_eq!(pool.map_block(0).unwrap(), alloc::vec![PhysicalLoc { member_id: 10, lba: 0 }]);
        assert_eq!(pool.map_block(4).unwrap(), alloc::vec![PhysicalLoc { member_id: 20, lba: 0 }]);
        assert_eq!(pool.map_block(8).unwrap(), alloc::vec![PhysicalLoc { member_id: 10, lba: 4 }]);
        assert_eq!(pool.map_block(15).unwrap(), alloc::vec![PhysicalLoc { member_id: 20, lba: 7 }]);
    }

    #[test]
    fn mirror_degraded_read_fallback_and_unreadable() {
        let mut pool = StoragePool::new(PoolConfig {
            block_size: 4096,
            mode: RaidMode::Mirror,
            members: alloc::vec![
                PoolMember { id: 1, total_blocks: 8, state: MemberState::Online },
                PoolMember { id: 2, total_blocks: 16, state: MemberState::Online },
            ],
        }).unwrap();
        assert_eq!(pool.usable_blocks(), 8);
        pool.set_member_state(1, MemberState::Offline).unwrap();
        let got = pool.read_block(3, |m, lba| {
            if m == 2 && lba == 3 { Some(alloc::vec![0xDE, 0xAD]) } else { None }
        }).unwrap();
        assert_eq!(got, alloc::vec![0xDE, 0xAD]);

        pool.set_member_state(2, MemberState::Offline).unwrap();
        assert_eq!(pool.read_block(3, |_, _| Some(alloc::vec![1])), Err(PoolError::DegradedUnreadable));
    }

    #[test]
    fn mirror_scrub_detects_mismatch_and_resilver_repairs() {
        let mut pool = StoragePool::new(PoolConfig {
            block_size: 4096,
            mode: RaidMode::Mirror,
            members: alloc::vec![
                PoolMember { id: 1, total_blocks: 4, state: MemberState::Online },
                PoolMember { id: 2, total_blocks: 4, state: MemberState::Online },
            ],
        }).unwrap();
        let mut disks: BTreeMap<(u32, u64), Vec<u8>> = BTreeMap::new();
        for lba in 0..4u64 {
            disks.insert((1, lba), alloc::vec![lba as u8; 4]);
            disks.insert((2, lba), alloc::vec![lba as u8; 4]);
        }
        // Corrupt member 2 block 2
        disks.insert((2, 2), alloc::vec![0xFF; 4]);
        let rep = pool.scrub_range(0, 4, |m, lba| disks.get(&(m, lba)).cloned()).unwrap();
        assert_eq!(rep, ScrubReport { checked_blocks: 4, mismatches: 1, unreadable_blocks: 0 });

        // Mark member 2 degraded and resilver from member 1
        pool.set_member_state(2, MemberState::Degraded).unwrap();
        let snap = disks.clone();
        let copied = pool.resilver_member(
            2,
            |m, lba| snap.get(&(m, lba)).cloned(),
            |m, lba, data| { disks.insert((m, lba), data.to_vec()); true },
        ).unwrap();
        assert_eq!(copied, 4);
        let rep2 = pool.scrub_range(0, 4, |m, lba| disks.get(&(m, lba)).cloned()).unwrap();
        assert_eq!(rep2, ScrubReport { checked_blocks: 4, mismatches: 0, unreadable_blocks: 0 });
    }

    #[test]
    fn checked_arithmetic_rejects_overflow() {
        let res = StoragePool::new(PoolConfig {
            block_size: 4096,
            mode: RaidMode::Single,
            members: alloc::vec![
                PoolMember { id: 1, total_blocks: u64::MAX, state: MemberState::Online },
                PoolMember { id: 2, total_blocks: 1, state: MemberState::Online },
            ],
        });
        assert_eq!(res.unwrap_err(), PoolError::Overflow);

        let pool = StoragePool::new(PoolConfig {
            block_size: 4096,
            mode: RaidMode::Single,
            members: alloc::vec![PoolMember { id: 1, total_blocks: 10, state: MemberState::Online }],
        }).unwrap();
        assert_eq!(pool.plan_extent(u64::MAX, 2), Err(PoolError::Overflow));
    }

    #[test]
    fn online_replace_member_mirror_and_validation() {
        let mut pool = StoragePool::new(PoolConfig {
            block_size: 4096,
            mode: RaidMode::Mirror,
            members: alloc::vec![
                PoolMember { id: 1, total_blocks: 4, state: MemberState::Online },
                PoolMember { id: 2, total_blocks: 4, state: MemberState::Offline },
            ],
        }).unwrap();
        let mut disks: BTreeMap<(u32, u64), Vec<u8>> = BTreeMap::new();
        for lba in 0..4u64 {
            disks.insert((1, lba), alloc::vec![lba as u8 + 10; 4]);
        }

        // Reject smaller replacement or duplicate id.
        assert_eq!(
            pool.replace_member(2, PoolMember { id: 3, total_blocks: 2, state: MemberState::Online }, |_, _| None, |_, _, _| true),
            Err(PoolError::InvalidConfig)
        );
        assert_eq!(
            pool.replace_member(2, PoolMember { id: 1, total_blocks: 4, state: MemberState::Online }, |_, _| None, |_, _, _| true),
            Err(PoolError::DuplicateMember)
        );

        let snap = disks.clone();
        let copied = pool.replace_member(
            2,
            PoolMember { id: 3, total_blocks: 8, state: MemberState::Degraded },
            |m, lba| snap.get(&(m, lba)).cloned(),
            |m, lba, data| { disks.insert((m, lba), data.to_vec()); true },
        ).unwrap();
        assert_eq!(copied, 4);
        assert_eq!(pool.config().members[1], PoolMember { id: 3, total_blocks: 8, state: MemberState::Online });
        let rep = pool.scrub_range(0, 4, |m, lba| disks.get(&(m, lba)).cloned()).unwrap();
        assert_eq!(rep, ScrubReport { checked_blocks: 4, mismatches: 0, unreadable_blocks: 0 });
    }

    #[test]
    fn plan_rebalance_emits_only_changed_placements() {
        let pool = StoragePool::new(PoolConfig {
            block_size: 4096,
            mode: RaidMode::Mirror,
            members: alloc::vec![
                PoolMember { id: 1, total_blocks: 4, state: MemberState::Online },
                PoolMember { id: 2, total_blocks: 4, state: MemberState::Online },
            ],
        }).unwrap();

        let target = PoolConfig {
            block_size: 4096,
            mode: RaidMode::Mirror,
            members: alloc::vec![
                PoolMember { id: 1, total_blocks: 4, state: MemberState::Online },
                PoolMember { id: 2, total_blocks: 4, state: MemberState::Online },
                PoolMember { id: 3, total_blocks: 4, state: MemberState::Online },
            ],
        };
        let moves = pool.plan_rebalance(&target).unwrap();
        assert_eq!(moves.len(), 4);
        for (i, mv) in moves.iter().enumerate() {
            assert_eq!(mv.logical_lba, i as u64);
            assert_eq!(mv.from, PhysicalLoc { member_id: 1, lba: i as u64 });
            assert_eq!(mv.to, PhysicalLoc { member_id: 3, lba: i as u64 });
        }

        // Undersized target is rejected.
        let small = PoolConfig {
            block_size: 4096,
            mode: RaidMode::Mirror,
            members: alloc::vec![
                PoolMember { id: 1, total_blocks: 2, state: MemberState::Online },
                PoolMember { id: 2, total_blocks: 2, state: MemberState::Online },
            ],
        };
        assert_eq!(pool.plan_rebalance(&small), Err(PoolError::InvalidConfig));
    }

    #[test]
    fn mirror_degraded_write_marks_faulty_member_and_recovers_via_resilver() {
        let mut pool = StoragePool::new(PoolConfig {
            block_size: 512,
            mode: RaidMode::Mirror,
            members: alloc::vec![
                PoolMember { id: 1, total_blocks: 8, state: MemberState::Online },
                PoolMember { id: 2, total_blocks: 8, state: MemberState::Online },
            ],
        }).unwrap();
        let mut disks: BTreeMap<(u32, u64), Vec<u8>> = BTreeMap::new();
        let payload = alloc::vec![0x5Au8; 512];
        // Member 2 fails write -> degraded, while Member 1 commits.
        let written = pool.write_block(3, &payload, |m, lba, d| {
            if m == 2 { return false; }
            disks.insert((m, lba), d.to_vec());
            true
        }).unwrap();
        assert_eq!(written, 1);
        assert_eq!(pool.config().members[1].state, MemberState::Degraded);
        assert_eq!(pool.read_block(3, |m, lba| disks.get(&(m, lba)).cloned()).unwrap(), payload);

        // Initialize remaining blocks on member 1, resilver member 2, and verify zero scrub mismatches.
        for lba in 0..8u64 {
            disks.entry((1, lba)).or_insert_with(|| alloc::vec![lba as u8; 512]);
        }
        let snap = disks.clone();
        pool.resilver_member(
            2,
            |m, lba| snap.get(&(m, lba)).cloned(),
            |m, lba, d| { disks.insert((m, lba), d.to_vec()); true },
        ).unwrap();
        assert_eq!(pool.config().members[1].state, MemberState::Online);
        let rep = pool.scrub_range(0, 8, |m, lba| disks.get(&(m, lba)).cloned()).unwrap();
        assert_eq!(rep, ScrubReport { checked_blocks: 8, mismatches: 0, unreadable_blocks: 0 });
    }

    #[test]
    fn two_way_mirror_rejects_partial_write_or_flush() {
        let config = || PoolConfig {
            block_size: 512,
            mode: RaidMode::Mirror,
            members: alloc::vec![
                PoolMember { id: 1, total_blocks: 8, state: MemberState::Online },
                PoolMember { id: 2, total_blocks: 8, state: MemberState::Online },
            ],
        };
        let payload = alloc::vec![0xA7; 512];
        let mut pool = StoragePool::new(config()).unwrap();
        let mut written = BTreeMap::new();
        assert_eq!(pool.write_two_way(3, &payload, |member, lba, data| {
            written.insert((member, lba), data.to_vec());
            true
        }), Ok(()));
        assert_eq!(written.get(&(1, 3)), Some(&payload));
        assert_eq!(written.get(&(2, 3)), Some(&payload));
        let mut flushed = Vec::new();
        assert_eq!(pool.flush_two_way(|member| { flushed.push(member); true }), Ok(()));
        assert_eq!(flushed, alloc::vec![1, 2]);

        assert_eq!(pool.write_two_way(4, &payload, |member, _, _| member == 1), Err(PoolError::ReplicaWriteFailed));
        assert_eq!(pool.config().members[1].state, MemberState::Degraded);
        let mut attempted = false;
        assert_eq!(pool.write_two_way(5, &payload, |_, _, _| { attempted = true; true }), Err(PoolError::DegradedUnreadable));
        assert!(!attempted);

        let mut pool = StoragePool::new(config()).unwrap();
        assert_eq!(pool.flush_two_way(|member| member == 1), Err(PoolError::ReplicaFlushFailed));
        assert_eq!(pool.config().members[1].state, MemberState::Degraded);
        assert_eq!(pool.write_two_way(0, &payload, |_, _, _| true), Err(PoolError::DegradedUnreadable));

        let three_members = PoolConfig {
            members: alloc::vec![
                PoolMember { id: 1, total_blocks: 8, state: MemberState::Online },
                PoolMember { id: 2, total_blocks: 8, state: MemberState::Online },
                PoolMember { id: 3, total_blocks: 8, state: MemberState::Online },
            ],
            ..config()
        };
        let mut pool = StoragePool::new(three_members).unwrap();
        assert_eq!(pool.write_two_way(0, &payload, |_, _, _| true), Err(PoolError::InvalidConfig));
    }
}
