//! Lane 15 (Research & Experimental) isolated, default-off prototypes.
//!
//! Strictly `no_std` + `alloc`, zero `unsafe`, checked arithmetic, no floats.
//! Every prototype is gated behind [`ResearchFeatureGate`] (default-off) so
//! experimental code never affects production boot or runtime paths.

#[cfg(test)]
extern crate alloc;

use alloc::vec::Vec;

/// Explicit maturity classification for Lane 15 prototypes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Maturity {
    ExperimentalPrototype,
    Simulated,
}

/// Experimental feature identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResearchFeature {
    CapAttenuation,
    BoundedPrefetch,
    ZeroCopyRing,
}

impl ResearchFeature {
    const fn bit(self) -> u32 {
        match self {
            Self::CapAttenuation => 1 << 0,
            Self::BoundedPrefetch => 1 << 1,
            Self::ZeroCopyRing => 1 << 2,
        }
    }

    pub const fn maturity(self) -> Maturity {
        match self {
            Self::CapAttenuation => Maturity::ExperimentalPrototype,
            Self::BoundedPrefetch => Maturity::Simulated,
            Self::ZeroCopyRing => Maturity::ExperimentalPrototype,
        }
    }
}

/// Errors returned by experimental prototypes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResearchError {
    FeatureDisabled,
    PermissionDenied,
    InvalidConfig,
    Overflow,
    RingFull,
    RingEmpty,
}

/// Default-off opt-in gate isolating experimental features from production.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ResearchFeatureGate {
    enabled_mask: u32,
}

impl ResearchFeatureGate {
    pub const fn new() -> Self {
        Self { enabled_mask: 0 }
    }

    pub const fn is_enabled(&self, feature: ResearchFeature) -> bool {
        (self.enabled_mask & feature.bit()) != 0
    }

    pub const fn any_enabled(&self) -> bool {
        self.enabled_mask != 0
    }

    pub fn enable(&mut self, feature: ResearchFeature) {
        self.enabled_mask |= feature.bit();
    }

    pub fn disable(&mut self, feature: ResearchFeature) {
        self.enabled_mask &= !feature.bit();
    }
}

pub const RIGHT_READ: u32 = 1 << 0;
pub const RIGHT_WRITE: u32 = 1 << 1;
pub const RIGHT_EXEC: u32 = 1 << 2;
pub const RIGHT_DERIVE: u32 = 1 << 3;

/// Capability token prototype with monotonic right attenuation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapToken {
    pub object_id: u64,
    pub rights: u32,
    pub generation: u32,
}

/// Attenuates `token` rights by `mask`. Rights can only be reduced, never escalated.
pub fn attenuate_rights(
    gate: &ResearchFeatureGate,
    token: &CapToken,
    mask: u32,
) -> Result<CapToken, ResearchError> {
    if !gate.is_enabled(ResearchFeature::CapAttenuation) {
        return Err(ResearchError::FeatureDisabled);
    }
    if (token.rights & RIGHT_DERIVE) == 0 {
        return Err(ResearchError::PermissionDenied);
    }
    let next_gen = token.generation.checked_add(1).ok_or(ResearchError::Overflow)?;
    Ok(CapToken {
        object_id: token.object_id,
        rights: token.rights & mask,
        generation: next_gen,
    })
}

/// Bounded-history sequential/strided block-prefetch simulator.
#[derive(Debug, Clone)]
pub struct BoundedPrefetchSim {
    history: Vec<u64>,
    max_history: usize,
    max_prefetch: usize,
}

impl BoundedPrefetchSim {
    pub const MAX_BOUND: usize = 64;

    pub fn new(max_history: usize, max_prefetch: usize) -> Result<Self, ResearchError> {
        if max_history == 0
            || max_history > Self::MAX_BOUND
            || max_prefetch == 0
            || max_prefetch > Self::MAX_BOUND
        {
            return Err(ResearchError::InvalidConfig);
        }
        Ok(Self {
            history: Vec::with_capacity(max_history),
            max_history,
            max_prefetch,
        })
    }

    pub fn history_len(&self) -> usize {
        self.history.len()
    }

    pub fn record_and_predict(
        &mut self,
        gate: &ResearchFeatureGate,
        block: u64,
    ) -> Result<Vec<u64>, ResearchError> {
        if !gate.is_enabled(ResearchFeature::BoundedPrefetch) {
            return Err(ResearchError::FeatureDisabled);
        }
        if self.history.len() == self.max_history {
            self.history.remove(0);
        }
        self.history.push(block);

        let mut preds = Vec::new();
        if self.history.len() < 2 {
            return Ok(preds);
        }
        let prev = self.history[self.history.len() - 2];
        let stride = match block.checked_sub(prev) {
            Some(s) if s > 0 => s,
            _ => return Ok(preds),
        };
        let mut cursor = block;
        for _ in 0..self.max_prefetch {
            match cursor.checked_add(stride) {
                Some(next) => {
                    preds.push(next);
                    cursor = next;
                }
                None => break,
            }
        }
        Ok(preds)
    }
}

/// Descriptor stored in [`ZeroCopyRingProto`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RingDesc {
    pub buf_id: u32,
    pub offset: u32,
    pub len: u32,
    pub flags: u16,
}

/// Bounded lock-free-style ring descriptor prototype.
#[derive(Debug, Clone)]
pub struct ZeroCopyRingProto {
    slots: Vec<Option<RingDesc>>,
    head: usize,
    tail: usize,
    count: usize,
    capacity: usize,
}

impl ZeroCopyRingProto {
    pub const MAX_CAPACITY: usize = 256;

    pub fn new(capacity: usize) -> Result<Self, ResearchError> {
        if capacity == 0 || capacity > Self::MAX_CAPACITY {
            return Err(ResearchError::InvalidConfig);
        }
        let mut slots = Vec::with_capacity(capacity);
        slots.resize(capacity, None);
        Ok(Self {
            slots,
            head: 0,
            tail: 0,
            count: 0,
            capacity,
        })
    }

    pub const fn len(&self) -> usize {
        self.count
    }

    pub const fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn enqueue(
        &mut self,
        gate: &ResearchFeatureGate,
        desc: RingDesc,
    ) -> Result<(), ResearchError> {
        if !gate.is_enabled(ResearchFeature::ZeroCopyRing) {
            return Err(ResearchError::FeatureDisabled);
        }
        if self.count >= self.capacity {
            return Err(ResearchError::RingFull);
        }
        self.slots[self.tail] = Some(desc);
        self.tail = self.tail.checked_add(1).ok_or(ResearchError::Overflow)? % self.capacity;
        self.count = self.count.checked_add(1).ok_or(ResearchError::Overflow)?;
        Ok(())
    }

    pub fn dequeue(&mut self, gate: &ResearchFeatureGate) -> Result<RingDesc, ResearchError> {
        if !gate.is_enabled(ResearchFeature::ZeroCopyRing) {
            return Err(ResearchError::FeatureDisabled);
        }
        if self.count == 0 {
            return Err(ResearchError::RingEmpty);
        }
        let desc = self.slots[self.head].take().ok_or(ResearchError::RingEmpty)?;
        self.head = self.head.checked_add(1).ok_or(ResearchError::Overflow)? % self.capacity;
        self.count = self.count.checked_sub(1).ok_or(ResearchError::Overflow)?;
        Ok(desc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_off_gating_and_maturity() {
        let mut gate = ResearchFeatureGate::new();
        assert!(!gate.any_enabled());
        assert_eq!(ResearchFeature::CapAttenuation.maturity(), Maturity::ExperimentalPrototype);
        assert_eq!(ResearchFeature::BoundedPrefetch.maturity(), Maturity::Simulated);
        assert_eq!(ResearchFeature::ZeroCopyRing.maturity(), Maturity::ExperimentalPrototype);

        let tok = CapToken { object_id: 1, rights: RIGHT_READ | RIGHT_DERIVE, generation: 0 };
        assert_eq!(attenuate_rights(&gate, &tok, RIGHT_READ), Err(ResearchError::FeatureDisabled));

        let mut sim = BoundedPrefetchSim::new(4, 2).unwrap();
        assert_eq!(sim.record_and_predict(&gate, 10), Err(ResearchError::FeatureDisabled));

        let mut ring = ZeroCopyRingProto::new(2).unwrap();
        let d = RingDesc { buf_id: 1, offset: 0, len: 64, flags: 0 };
        assert_eq!(ring.enqueue(&gate, d), Err(ResearchError::FeatureDisabled));

        gate.enable(ResearchFeature::CapAttenuation);
        assert!(gate.is_enabled(ResearchFeature::CapAttenuation));
        gate.disable(ResearchFeature::CapAttenuation);
        assert!(!gate.any_enabled());
    }

    #[test]
    fn monotonic_capability_attenuation() {
        let mut gate = ResearchFeatureGate::new();
        gate.enable(ResearchFeature::CapAttenuation);

        let root = CapToken { object_id: 42, rights: RIGHT_READ | RIGHT_DERIVE, generation: 0 };
        let child = attenuate_rights(&gate, &root, RIGHT_READ | RIGHT_WRITE | RIGHT_EXEC).unwrap();
        assert_eq!(child.rights, RIGHT_READ); // never escalates WRITE/EXEC
        assert_eq!(child.generation, 1);
        assert_eq!(attenuate_rights(&gate, &child, RIGHT_READ), Err(ResearchError::PermissionDenied));
    }

    #[test]
    fn prefetch_bounds_and_overflow_safety() {
        assert_eq!(BoundedPrefetchSim::new(0, 2).unwrap_err(), ResearchError::InvalidConfig);
        assert_eq!(BoundedPrefetchSim::new(65, 2).unwrap_err(), ResearchError::InvalidConfig);

        let mut gate = ResearchFeatureGate::new();
        gate.enable(ResearchFeature::BoundedPrefetch);
        let mut sim = BoundedPrefetchSim::new(3, 2).unwrap();

        assert!(sim.record_and_predict(&gate, 10).unwrap().is_empty());
        assert_eq!(sim.record_and_predict(&gate, 12).unwrap(), alloc::vec![14, 16]);
        assert_eq!(sim.record_and_predict(&gate, 14).unwrap(), alloc::vec![16, 18]);
        assert_eq!(sim.record_and_predict(&gate, 16).unwrap(), alloc::vec![18, 20]);
        assert_eq!(sim.history_len(), 3); // bounded

        let mut ovf = BoundedPrefetchSim::new(2, 3).unwrap();
        ovf.record_and_predict(&gate, u64::MAX - 2).unwrap();
        assert_eq!(ovf.record_and_predict(&gate, u64::MAX - 1).unwrap(), alloc::vec![u64::MAX]);
    }

    #[test]
    fn zero_copy_ring_wrap_around() {
        assert_eq!(ZeroCopyRingProto::new(0).unwrap_err(), ResearchError::InvalidConfig);
        let mut gate = ResearchFeatureGate::new();
        gate.enable(ResearchFeature::ZeroCopyRing);
        let mut ring = ZeroCopyRingProto::new(2).unwrap();

        let d = |id| RingDesc { buf_id: id, offset: 0, len: 128, flags: 1 };
        ring.enqueue(&gate, d(1)).unwrap();
        ring.enqueue(&gate, d(2)).unwrap();
        assert_eq!(ring.enqueue(&gate, d(3)), Err(ResearchError::RingFull));

        assert_eq!(ring.dequeue(&gate).unwrap().buf_id, 1);
        ring.enqueue(&gate, d(3)).unwrap(); // wraps tail
        assert_eq!(ring.dequeue(&gate).unwrap().buf_id, 2); // wraps head
        assert_eq!(ring.dequeue(&gate).unwrap().buf_id, 3);
        assert!(ring.is_empty());
        assert_eq!(ring.dequeue(&gate), Err(ResearchError::RingEmpty));
    }
}
