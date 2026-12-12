// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! PCI MSI (cap 0x05) and MSI-X (cap 0x11) capability decoding and x86 APIC encoding.

pub const CAP_MSI: u8 = 0x05;
pub const CAP_MSIX: u8 = 0x11;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MsiCap {
    pub offset: u8,
    pub is_64bit: bool,
    pub per_vector_mask: bool,
    pub max_vectors: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MsixCap {
    pub offset: u8,
    pub table_size: u16,
    pub table_bar: u8,
    pub table_offset: u32,
    pub pba_bar: u8,
    pub pba_offset: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PciInterruptCaps {
    pub msi: Option<MsiCap>,
    pub msix: Option<MsixCap>,
}

/// Walk the PCI capability list via `read32(offset)` and decode MSI/MSI-X descriptors.
pub fn parse_caps(mut read32: impl FnMut(u8) -> u32) -> PciInterruptCaps {
    let mut out = PciInterruptCaps::default();
    let status = read32(0x04) >> 16;
    if status & 0x10 == 0 {
        return out;
    }
    let mut ptr = read32(0x34) as u8;
    let mut seen = [false; 64];
    for _ in 0..48 {
        if !(0x40..=0xFC).contains(&ptr) || ptr & 3 != 0 || seen[(ptr / 4) as usize] {
            break;
        }
        seen[(ptr / 4) as usize] = true;
        let hdr = read32(ptr);
        let id = (hdr & 0xFF) as u8;
        let next = (hdr >> 8) as u8;
        let ctrl = (hdr >> 16) as u16;
        match id {
            CAP_MSI if out.msi.is_none() => {
                let is_64bit = ctrl & (1 << 7) != 0;
                let per_vector_mask = ctrl & (1 << 8) != 0;
                let bytes = 10u16 + if is_64bit { 4 } else { 0 } + if per_vector_mask { 10 } else { 0 };
                let mmc = (ctrl >> 1) & 0x7;
                if ptr as u16 + bytes > 256 || mmc > 5 { break; }
                out.msi = Some(MsiCap {
                    offset: ptr,
                    is_64bit,
                    per_vector_mask,
                    max_vectors: 1u8 << mmc,
                });
            }
            CAP_MSIX if out.msix.is_none() && ptr <= 0xF4 => {
                let table = read32(ptr + 4);
                let pba = read32(ptr + 8);
                let table_bar = (table & 0x7) as u8;
                let pba_bar = (pba & 0x7) as u8;
                if table_bar < 6 && pba_bar < 6 {
                    out.msix = Some(MsixCap {
                        offset: ptr,
                        table_size: (ctrl & 0x07FF) + 1,
                        table_bar,
                        table_offset: table & !0x7,
                        pba_bar,
                        pba_offset: pba & !0x7,
                    });
                }
            }
            _ => {}
        }
        if next == 0 || next == ptr {
            break;
        }
        ptr = next;
    }
    out
}

/// Read-only control snapshot. Absence of a decoded capability is not proof
/// of absence on malformed hardware. Never use this as a drain authorization.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InterruptControls {
    pub intx_disabled: bool,
    pub intx_asserted: bool,
    pub msi_enabled: Option<bool>,
    pub msi_vector_state: Option<MsiVectorState>,
    pub msix_enabled_masked: Option<(bool, bool)>,
}
/// Raw implemented MSI mask and pending bits, not a quiescence guarantee.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MsiVectorState {
    pub enabled_vectors: u8,
    pub implemented_mask: u32,
    pub masked: u32,
    pub pending: u32,
}
fn msi_vector_state(cap: MsiCap, hdr: u32, read: &mut impl FnMut(u8) -> u32) -> Option<MsiVectorState> {
    let ctrl = (hdr >> 16) as u16;
    let mmc = (ctrl >> 1) & 7;
    let mme = (ctrl >> 4) & 7;
    if !cap.per_vector_mask || ctrl & (1 << 8) == 0 || (ctrl & (1 << 7) != 0) != cap.is_64bit || mmc > 5 || mme > mmc || (1u8 << mmc) != cap.max_vectors { return None; }
    let offset = u16::from(cap.offset) + if cap.is_64bit { 16 } else { 12 };
    if offset + 8 > 256 { return None; }
    let implemented_mask = u32::MAX >> (32 - u32::from(cap.max_vectors));
    let masked = read(offset as u8) & implemented_mask;
    let pending = read((offset + 4) as u8) & implemented_mask;
    if read(cap.offset) != hdr || read(offset as u8) & implemented_mask != masked || read((offset + 4) as u8) & implemented_mask != pending { return None; }
    Some(MsiVectorState { enabled_vectors: if ctrl & 1 != 0 { 1u8 << mme } else { 0 }, implemented_mask, masked, pending })
}
pub fn interrupt_controls(expected_id: u32, mut read: impl FnMut(u8) -> u32) -> Option<InterruptControls> {
    if expected_id as u16 == 0xffff || expected_id as u16 == 0 || read(0) != expected_id { return None; }
    let command = read(4);
    if command == u32::MAX { return None; }
    let caps = parse_caps(&mut read);
    let mut state = InterruptControls { intx_disabled: command & (1 << 10) != 0,
        intx_asserted: command & (1 << 19) != 0, msi_enabled: None, msi_vector_state: None, msix_enabled_masked: None };
    if let Some(cap) = caps.msi {
        let hdr = read(cap.offset);
        if hdr == u32::MAX || hdr as u8 != CAP_MSI { return None; }
        state.msi_enabled = Some(hdr & (1 << 16) != 0);
        state.msi_vector_state = msi_vector_state(cap, hdr, &mut read);
    }
    if let Some(cap) = caps.msix {
        let hdr = read(cap.offset);
        if hdr == u32::MAX || hdr as u8 != CAP_MSIX { return None; }
        state.msix_enabled_masked = Some((hdr & (1 << 31) != 0, hdr & (1 << 30) != 0));
    }
    if read(0) != expected_id || read(4) != command { return None; }
    Some(state)
}

#[cfg(test)]
#[test]
fn interrupt_control_snapshot() {
    let mut cfg = [0u32; 64];
    cfg[0] = 0x12348086;
    cfg[1] = (1 << 20) | (1 << 19) | (1 << 10);
    cfg[0x34 / 4] = 0x40;
    cfg[0x40 / 4] = 0x00015005;
    cfg[0x50 / 4] = 0xc0000011;
    let state = interrupt_controls(cfg[0], |off| cfg[off as usize / 4]).unwrap();
    assert!(state.intx_disabled && state.intx_asserted);
    assert_eq!(state.msi_enabled, Some(true));
    assert_eq!(state.msix_enabled_masked, Some((true, true)));
    assert!(interrupt_controls(0x56788086, |off| cfg[off as usize / 4]).is_none());
    cfg[1] = u32::MAX;
    assert!(interrupt_controls(cfg[0], |off| cfg[off as usize / 4]).is_none());
}

/// Validate both MSI-X regions against independently established memory BAR lengths.
/// None means the BAR is absent, I/O, a high half, or has no trusted extent.
/// This is arithmetic validation only; it does not authorize MMIO or interrupts.
pub fn msix_regions_valid(cap: &MsixCap, lengths: &[Option<u64>; 6]) -> bool {
    if !(1..=2048).contains(&cap.table_size) || cap.table_offset & 7 != 0 || cap.pba_offset & 7 != 0 { return false; }
    let Some(Some(table_len)) = lengths.get(cap.table_bar as usize) else { return false; };
    let Some(Some(pba_len)) = lengths.get(cap.pba_bar as usize) else { return false; };
    let table_start = u64::from(cap.table_offset);
    let pba_start = u64::from(cap.pba_offset);
    let table_end = table_start + u64::from(cap.table_size) * 16;
    let pba_end = pba_start + ((u64::from(cap.table_size) + 63) / 64) * 8;
    table_end <= *table_len && pba_end <= *pba_len &&
        (cap.table_bar != cap.pba_bar || table_end <= pba_start || pba_end <= table_start)
}

/// Decode a PBA word only within the advertised MSI-X table size.
/// The caller must independently establish BAR ownership and safe MMIO access.
pub fn msix_pending_word(table_size: u16, word: u16, raw: u64) -> Option<u64> {
    if !(1..=2048).contains(&table_size) { return None; }
    let first = u32::from(word) * 64;
    if first >= u32::from(table_size) { return None; }
    let bits = u32::from(table_size) - first;
    Some(if bits >= 64 { raw } else { raw & ((1u64 << bits) - 1) })
}

#[test]
fn msix_pending_word_bounds() {
    assert_eq!(msix_pending_word(65, 0, u64::MAX), Some(u64::MAX));
    assert_eq!(msix_pending_word(65, 1, u64::MAX), Some(1));
    assert_eq!(msix_pending_word(65, 2, 0), None);
    assert_eq!(msix_pending_word(2048, 31, u64::MAX), Some(u64::MAX));
    assert_eq!(msix_pending_word(2048, 32, 0), None);
    assert_eq!(msix_pending_word(0, 0, 0), None);
    assert_eq!(msix_pending_word(2049, 0, 0), None);
}

/// Encode x86 APIC MSI address and data words for fixed edge-triggered delivery.
pub const fn encode_x86_msi(dest_apic_id: u32, vector: u8, edge: bool) -> Option<(u64, u32)> {
    if dest_apic_id > 255 || !VectorRegistry::valid(vector) { return None; }
    let addr = 0xFEE0_0000u64 | (((dest_apic_id & 0xFF) as u64) << 12);
    let data = (vector as u32) | if edge { 0 } else { (1 << 15) | (1 << 14) };
    Some((addr, data))
}

/// Register bank and bit for a local APIC ISR/IRR vector. Only MSI vectors
/// owned by the registry's allocation range are eligible for this diagnostic.
pub const fn local_apic_vector_bit(vector: u8) -> Option<(u32, u32)> {
    if !VectorRegistry::valid(vector) { return None; }
    Some(((vector as u32 / 32) * 0x10, 1u32 << (vector % 32)))
}

/// Boot-lifetime reservations. No recycling until device quiescence and IRQ drain
/// are implemented. The caller serializes all access with an IRQ-safe lock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MsiOwner { segment: u16, bus: u8, device: u8, function: u8 }
impl MsiOwner {
    pub const fn new(segment: u16, bus: u8, device: u8, function: u8) -> Option<Self> {
        if device >= 32 || function >= 8 { return None; }
        Some(Self { segment, bus, device, function })
    }
}
#[derive(Clone, Copy)]
struct Slot { owner: MsiOwner, handler: Option<fn()>, retired: bool, published: bool, quiescing: bool, in_flight: u32 }
pub struct VectorRegistry { slots: [Option<Slot>; 256] }
impl VectorRegistry {
    pub const fn new() -> Self { Self { slots: [None; 256] } }
    pub const fn valid(v: u8) -> bool { (v >= 0x60 && v < 0x80) || (v >= 0x81 && v < 0xe0) }
    pub fn reserve(&mut self, owner: MsiOwner) -> Option<u8> {
        for v in 0x60u8..0xe0 {
            if Self::valid(v) && self.slots[v as usize].is_none() {
                self.slots[v as usize] = Some(Slot { owner, handler: None, retired: false, published: false, quiescing: false, in_flight: 0 });
                return Some(v);
            }
        }
        None
    }
    pub fn owns_live(&self, owner: MsiOwner, v: u8) -> bool {
        self.slots[v as usize].is_some_and(|slot| slot.owner == owner && !slot.retired)
    }
    pub fn owns_observation(&self, owner: MsiOwner, token: u64) -> bool {
        let epoch = token >> 8;
        epoch != 0 && epoch <= (u64::MAX >> 16) && self.owns_live(owner, token as u8)
    }
    pub fn register(&mut self, owner: MsiOwner, v: u8, handler: fn()) -> bool {
        let Some(slot) = self.slots[v as usize].as_mut() else { return false; };
        if slot.owner != owner || slot.retired || slot.quiescing || slot.handler.is_some() { return false; }
        slot.handler = Some(handler);
        true
    }
    /// Cancel only an unpublished reservation. Never recycle its vector.
    pub fn retire_unpublished(&mut self, owner: MsiOwner, v: u8) -> bool {
        let Some(slot) = self.slots[v as usize].as_mut() else { return false; };
        if slot.owner != owner || slot.retired || slot.published || slot.quiescing || slot.in_flight != 0 { return false; }
        slot.handler = None;
        slot.retired = true;
        true
    }
    /// Prepare a single-vector message only for its registered owner.
    pub fn prepare(&self, owner: MsiOwner, v: u8, apic_id: u32) -> Option<(u64, u32)> {
        let slot = self.slots[v as usize]?;
        if slot.owner != owner || slot.retired || slot.published || slot.quiescing || slot.handler.is_none() { return None; }
        encode_x86_msi(apic_id, v, true)
    }
    /// Publish a registered callback only when the device is explicitly qualified.
    /// Unqualified devices are always refused.
    pub fn publish_qualified(&mut self, owner: MsiOwner, v: u8, device_qualified: bool) -> bool {
        if !device_qualified { return false; }
        let Some(slot) = self.slots[v as usize].as_mut() else { return false; };
        if slot.owner != owner || slot.retired || slot.published || slot.quiescing || slot.handler.is_none() {
            return false;
        }
        slot.published = true;
        true
    }
    /// Begin teardown: reject new dispatches immediately while tracking in-flight handlers.
    pub fn begin_quiesce(&mut self, owner: MsiOwner, v: u8) -> bool {
        let Some(slot) = self.slots[v as usize].as_mut() else { return false; };
        if slot.owner != owner || slot.retired || !slot.published || slot.quiescing { return false; }
        slot.quiescing = true;
        true
    }
    pub fn in_flight_for(&self, v: u8) -> u32 {
        self.slots[v as usize].map_or(0, |s| s.in_flight)
    }
    /// Complete teardown ONLY after quiescing, zero in-flight callbacks, and confirmed hardware drain.
    pub fn retire_drained(&mut self, owner: MsiOwner, v: u8, hardware_drained: bool) -> bool {
        if !hardware_drained { return false; }
        let Some(slot) = self.slots[v as usize].as_mut() else { return false; };
        if slot.owner != owner || slot.retired || !slot.quiescing || slot.in_flight != 0 { return false; }
        slot.published = false;
        slot.quiescing = false;
        slot.handler = None;
        slot.retired = true;
        true
    }
    /// Acquire a dispatch reference while holding the registry lock. The callback
    /// must run outside that lock; completion must reacquire it.
    pub fn begin_dispatch(&mut self, v: u8) -> Option<fn()> {
        let slot = self.slots[v as usize].as_mut()?;
        if !slot.published || slot.quiescing || slot.retired { return None; }
        let handler = slot.handler?;
        slot.in_flight = slot.in_flight.checked_add(1)?;
        Some(handler)
    }
    pub fn end_dispatch(&mut self, v: u8) -> bool {
        let Some(slot) = self.slots[v as usize].as_mut() else { return false; };
        let Some(n) = slot.in_flight.checked_sub(1) else { return false; };
        slot.in_flight = n;
        true
    }
    /// Software callback count only: zero does not establish hardware drain.
    pub fn in_flight_count(&self) -> u64 {
        self.slots.iter().flatten().map(|s| u64::from(s.in_flight)).sum()
    }
    pub fn published_count(&self) -> usize { self.slots.iter().flatten().filter(|s| s.published).count() }
    pub fn counts(&self) -> (usize, usize, usize) {
        (self.slots.iter().flatten().count(), self.slots.iter().flatten().filter(|s| s.handler.is_some()).count(), self.slots.iter().flatten().filter(|s| s.retired).count())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn local_apic_vector_bank_boundaries() {
        use super::local_apic_vector_bit as bit;
        assert_eq!(bit(0x60), Some((0x30, 1)));
        assert_eq!(bit(0x7f), Some((0x30, 0x80000000)));
        assert_eq!(bit(0x80), None);
        assert_eq!(bit(0x81), Some((0x40, 2)));
        assert_eq!(bit(0xdf), Some((0x60, 0x80000000)));
        assert_eq!(bit(0xe0), None);
        assert_eq!(bit(0x5f), None);
    }

    use super::*;

    #[test]
    fn vector_reservation_and_exhaustion() {
        fn callback() {}
        let mut r = VectorRegistry::new();
        let owner = MsiOwner::new(0, 0, 1, 0).unwrap();
        assert!(!r.register(owner, 0x60, callback));
        assert!(!r.register(owner, 0x80, callback));
        for expected in (0x60u8..0xe0).filter(|v| *v != 0x80) {
            assert_eq!(r.reserve(owner), Some(expected));
            assert!(r.begin_dispatch(expected).is_none());
            assert!(r.register(owner, expected, callback));
            assert!(!r.register(owner, expected, callback));
            assert!(r.begin_dispatch(expected).is_none());
            assert!(r.prepare(owner, expected, 0).is_some());
        }
        assert_eq!(r.reserve(owner), None);
        assert_eq!(r.counts(), (127, 127, 0));
        assert!(r.begin_dispatch(0x80).is_none());
    }
    #[test]
    fn owner_and_retirement() {
        fn callback() {}
        let a = MsiOwner::new(0, 1, 2, 3).unwrap();
        let b = MsiOwner::new(1, 1, 2, 3).unwrap();
        assert!(MsiOwner::new(0, 0, 32, 0).is_none());
        assert!(MsiOwner::new(0, 0, 0, 8).is_none());
        let mut r = VectorRegistry::new();
        let v = r.reserve(a).unwrap();
        assert!(!r.register(b, v, callback));
        assert!(!r.retire_unpublished(b, v));
        assert!(r.retire_unpublished(a, v));
        assert!(!r.retire_unpublished(a, v));
        assert!(!r.register(a, v, callback));
        assert!(r.begin_dispatch(v).is_none());
        let w = r.reserve(a).unwrap();
        assert_ne!(v, w);
        assert!(r.register(a, w, callback));
        assert!(r.retire_unpublished(a, w));
        assert_eq!(r.counts(), (2, 0, 2));
    }
    #[test]
    fn preparation_is_owner_checked_and_not_publication() {
        fn callback() {}
        let a = MsiOwner::new(0, 0, 1, 0).unwrap();
        let b = MsiOwner::new(0, 0, 2, 0).unwrap();
        let mut r = VectorRegistry::new();
        let v = r.reserve(a).unwrap();
        assert_eq!(r.prepare(a, v, 0), None);
        assert!(r.register(a, v, callback));
        assert_eq!(r.prepare(b, v, 0), None);
        assert_eq!(r.prepare(a, v, 256), None);
        assert_eq!(r.prepare(a, 0x80, 0), None);
        assert_eq!(r.prepare(a, v, 255), Some((0xFEEF_F000, u32::from(v))));
        assert!(r.begin_dispatch(v).is_none());
        assert_eq!(r.published_count(), 0);
        assert!(r.retire_unpublished(a, v));
        assert_eq!(r.prepare(a, v, 0), None);
        assert_eq!(encode_x86_msi(0, 0x80, true), None);
    }
    #[test]
    fn cancellation_refuses_published_or_busy_slots() {
        fn callback() {}
        let a = MsiOwner::new(0, 0, 1, 0).unwrap();
        let b = MsiOwner::new(0, 0, 2, 0).unwrap();
        let mut r = VectorRegistry::new();
        let v = r.reserve(a).unwrap();
        assert!(r.register(a, v, callback));
        assert!(!r.retire_unpublished(b, v));
        r.slots[v as usize].as_mut().unwrap().published = true;
        assert!(!r.retire_unpublished(a, v));
        assert!(r.begin_dispatch(v).is_some());
        // Synthetic inconsistent state must still fail closed.
        r.slots[v as usize].as_mut().unwrap().published = false;
        assert!(!r.retire_unpublished(a, v));
        assert!(r.end_dispatch(v));
        assert!(r.retire_unpublished(a, v));
        assert!(!r.register(a, v, callback));
        assert!(r.begin_dispatch(v).is_none());
        assert_eq!(r.counts(), (1, 0, 1));
        assert_ne!(r.reserve(a), Some(v));
    }
    #[test]
    fn dispatch_accounting_and_overflow() {
        fn callback() {}
        let owner = MsiOwner::new(0, 0, 1, 0).unwrap();
        let mut r = VectorRegistry::new();
        let v = r.reserve(owner).unwrap();
        assert!(r.register(owner, v, callback));
        assert!(r.begin_dispatch(v).is_none());
        assert!(!r.end_dispatch(v));
        // Synthetic publication only: production has no publication API.
        r.slots[v as usize].as_mut().unwrap().published = true;
        assert!(r.begin_dispatch(v).is_some());
        assert!(r.begin_dispatch(v).is_some());
        assert_eq!(r.in_flight_count(), 2);
        assert!(r.end_dispatch(v));
        assert!(r.end_dispatch(v));
        assert!(!r.end_dispatch(v));
        assert_eq!(r.in_flight_count(), 0);
        r.slots[v as usize].as_mut().unwrap().in_flight = u32::MAX;
        assert!(r.begin_dispatch(v).is_none());
        assert_eq!(r.in_flight_count(), u64::from(u32::MAX));
    }
    #[test]
    fn msix_extent_and_overlap() {
        let mut c = MsixCap { offset: 0x50, table_size: 65, table_bar: 0, table_offset: 0, pba_bar: 0, pba_offset: 1040 };
        let mut bars = [None; 6];
        bars[0] = Some(1056);
        assert!(msix_regions_valid(&c, &bars));
        bars[0] = Some(1055);
        assert!(!msix_regions_valid(&c, &bars));
        bars[0] = Some(4096);
        c.pba_offset = 1032;
        assert!(!msix_regions_valid(&c, &bars));
        c.pba_bar = 1;
        assert!(!msix_regions_valid(&c, &bars));
        bars[1] = Some(4096);
        assert!(msix_regions_valid(&c, &bars));
        c.table_size = 0;
        assert!(!msix_regions_valid(&c, &bars));
        c.table_size = 65;
        c.table_bar = 6;
        assert!(!msix_regions_valid(&c, &bars));
    }
    #[test]
    fn rejects_invalid_msi_layout_and_pointer() {
        for (ptr, ctrl) in [(0xfcu8, 0u16), (0xf4, 1 << 7), (0xec, (1 << 7) | (1 << 8)), (0x50, 6 << 1), (0x51, 0)] {
            let mut cfg = [0u32; 64];
            cfg[1] = 0x0010 << 16;
            cfg[0x34 / 4] = ptr as u32;
            cfg[(ptr / 4) as usize] = CAP_MSI as u32 | ((ctrl as u32) << 16);
            assert!(parse_caps(|off| cfg[(off / 4) as usize]).msi.is_none());
        }
    }
    #[test]
    fn stops_on_capability_cycle() {
        let mut cfg = [0u32; 64];
        cfg[1] = 0x0010 << 16;
        cfg[0x34 / 4] = 0x50;
        cfg[0x50 / 4] = 1 | (0x60 << 8);
        cfg[0x60 / 4] = 1 | (0x50 << 8);
        let mut reads = 0;
        let caps = parse_caps(|off| { reads += 1; cfg[(off / 4) as usize] });
        assert_eq!(reads, 4);
        assert_eq!(caps, PciInterruptCaps::default());
    }
    #[test]
    fn parses_msi_and_msix_caps() {
        let mut cfg = [0u32; 64];
        cfg[0x04 / 4] = 0x0010 << 16; // Capabilities List bit
        cfg[0x34 / 4] = 0x50;
        // MSI 64-bit at 0x50, next 0x70, ctrl bit7=1, MMC=2 (4 vectors)
        cfg[0x50 / 4] = (CAP_MSI as u32) | (0x70 << 8) | (((1 << 7) | (2 << 1)) << 16);
        // MSI-X at 0x70, next 0, table_size=4 (encoded 3), BAR 2 + 0x2000, PBA BAR 2 + 0x3000
        cfg[0x70 / 4] = (CAP_MSIX as u32) | (3 << 16);
        cfg[0x74 / 4] = 0x2000 | 2;
        cfg[0x78 / 4] = 0x3000 | 2;
        let caps = parse_caps(|off| cfg[(off / 4) as usize]);
        let msi = caps.msi.unwrap();
        assert_eq!(msi.offset, 0x50);
        assert!(msi.is_64bit);
        assert_eq!(msi.max_vectors, 4);
        let msix = caps.msix.unwrap();
        assert_eq!(msix.table_size, 4);
        assert_eq!(msix.table_bar, 2);
        assert_eq!(msix.table_offset, 0x2000);
        assert_eq!(encode_x86_msi(3, 0x62, true), Some((0xFEE0_3000, 0x62)));
    }
}

/// BSP timer-based observation window; not a hardware drain guarantee.
pub const OBSERVATION_PERIOD: u64 = 20;
pub const OBSERVATION_DEADLINE: u64 = 10;
pub fn observation_open(epoch: u64, bsp_tick: u64) -> bool {
    epoch != 0 && epoch.checked_mul(OBSERVATION_PERIOD)
        .and_then(|start| bsp_tick.checked_sub(start))
        .is_some_and(|age| age < OBSERVATION_DEADLINE)
}
#[cfg(test)]
#[test]
fn observation_deadline_boundaries() {
    assert!(!observation_open(0, 0));
    assert!(!observation_open(2, 39));
    assert!(observation_open(2, 40));
    assert!(observation_open(2, 49));
    assert!(!observation_open(2, 50));
    assert!(!observation_open(u64::MAX, u64::MAX));
}

/// 100 ms independent observation window. A backwards counter fails closed.
pub fn hardware_observation_open(start: u64, now: u64, period_fs: u64) -> bool {
    period_fs != 0 && period_fs <= 100_000_000 && now.checked_sub(start)
        .is_some_and(|age| (age as u128) * (period_fs as u128) < 100_000_000_000_000u128)
}
#[cfg(test)]
#[test]
fn hardware_observation_boundaries() {
    assert!(hardware_observation_open(0, 999_999, 100_000_000));
    assert!(!hardware_observation_open(0, 1_000_000, 100_000_000));
    assert!(!hardware_observation_open(10, 9, 100_000_000));
    assert!(!hardware_observation_open(0, u64::MAX, 100_000_000));
    assert!(!hardware_observation_open(0, 0, 0));
    assert!(!hardware_observation_open(0, 0, 100_000_001));
}

/// Detect backwards movement or no progress for ten local timer ticks.
/// Local timer progress is required; this cannot detect a total machine stall.
pub fn observation_clock_fault(last: u64, now: u64, progress_tick: u64, tick: u64) -> bool {
    now < last || tick < progress_tick || (now == last && tick - progress_tick >= OBSERVATION_DEADLINE)
}
#[cfg(test)]
#[test]
fn observation_clock_progress_boundaries() {
    assert!(!observation_clock_fault(100, 100, 20, 29));
    assert!(observation_clock_fault(100, 100, 20, 30));
    assert!(!observation_clock_fault(100, 101, 20, 30));
    assert!(observation_clock_fault(100, 99, 20, 21));
    assert!(observation_clock_fault(100, 101, 20, 19));
}

/// Index and bit in the packed two-word MSI observation bitmap.
pub const fn observation_vector_bit(vector: u8) -> Option<(usize, u64)> {
    if !VectorRegistry::valid(vector) { return None; }
    let offset = (vector - 0x60) as usize;
    Some((offset / 64, 1u64 << (offset % 64)))
}
#[cfg(test)]
#[test]
fn observation_vector_boundaries() {
    assert_eq!(observation_vector_bit(0x5f), None);
    assert_eq!(observation_vector_bit(0x60), Some((0, 1)));
    assert_eq!(observation_vector_bit(0x80), None);
    assert_eq!(observation_vector_bit(0x9f), Some((0, 1u64 << 63)));
    assert_eq!(observation_vector_bit(0xa0), Some((1, 1)));
    assert_eq!(observation_vector_bit(0xdf), Some((1, 1u64 << 63)));
    assert_eq!(observation_vector_bit(0xe0), None);
}

/// Aggregate diagnostic samples; absent participants must never imply idle.
#[derive(Default)]
pub struct ObservationSummary {
    pub acknowledged: u64,
    pub pending: u32,
    pub servicing: u32,
    pub active: [u64; 2],
}
impl ObservationSummary {
    pub fn add(&mut self, index: usize, members: u64, mut p: [u64; 2], mut q: [u64; 2]) {
        if index >= 64 { return; }
        let bit = 1u64 << index;
        if members & bit == 0 || self.acknowledged & bit != 0 { return; }
        // 0x80 is reserved for the system call ABI.
        p[0] &= !(1u64 << 32);
        q[0] &= !(1u64 << 32);
        self.acknowledged |= bit;
        for i in 0..2 {
            self.pending += p[i].count_ones();
            self.servicing += q[i].count_ones();
            self.active[i] |= p[i] | q[i];
        }
    }
    pub fn complete(&self, members: u64) -> bool {
        members != 0 && self.acknowledged == members
    }
}
#[cfg(test)]
#[test]
fn observation_summary_missing_and_duplicate() {
    let mut s = ObservationSummary::default();
    assert!(!s.complete(0));
    s.add(0, 3, [1 | (1 << 32), 0], [0, 2]);
    assert!(!s.complete(3));
    s.add(0, 3, [8, 0], [0, 0]);
    s.add(2, 3, [8, 0], [0, 0]);
    s.add(64, 3, [8, 0], [0, 0]);
    assert_eq!(s.active, [1, 2]);
    s.add(1, 3, [1, 0], [0, 0]);
    assert!(s.complete(3));
    assert_eq!((s.pending, s.servicing), (2, 1));
}

/// Encode a request for a strictly future periodic observation. Zero is reserved.
pub fn observation_request(vector: u8, bsp_tick: u64) -> Option<u64> {
    observation_vector_bit(vector)?;
    let epoch = (bsp_tick / OBSERVATION_PERIOD).checked_add(1)?;
    if epoch > (u64::MAX >> 16) { return None; }
    Some((epoch << 8) | vector as u64)
}

#[cfg(test)]
#[test]
fn observation_request_boundaries() {
    assert_eq!(observation_request(0x60, 19), Some(0x160));
    assert_eq!(observation_request(0x60, 20), Some(0x260));
    assert_eq!(observation_request(0x80, 20), None);
    assert_eq!(observation_request(0xdf, u64::MAX), None);
}

/// Diagnostic request timing, independent of the current published generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestPhase { Waiting, Open, Expired, Invalid }
pub fn request_phase(token: u64, tick: u64) -> RequestPhase {
    let epoch = token >> 8;
    if epoch == 0 || epoch > (u64::MAX >> 16) || observation_vector_bit(token as u8).is_none() {
        return RequestPhase::Invalid;
    }
    let Some(start) = epoch.checked_mul(OBSERVATION_PERIOD) else { return RequestPhase::Invalid; };
    if tick < start { RequestPhase::Waiting }
    else if observation_open(epoch, tick) { RequestPhase::Open }
    else { RequestPhase::Expired }
}
#[cfg(test)]
#[test]
fn request_phase_boundaries() {
    use RequestPhase::*;
    let token = observation_request(0x60, 20).unwrap();
    assert_eq!(request_phase(token, 39), Waiting);
    assert_eq!(request_phase(token, 40), Open);
    assert_eq!(request_phase(token, 49), Open);
    assert_eq!(request_phase(token, 50), Expired);
    assert_eq!(request_phase(0, 40), Invalid);
    assert_eq!(request_phase(0x280, 40), Invalid);
}

#[test]
fn observation_owner_validation() {
    let mut r = VectorRegistry::new();
    let a = MsiOwner::new(0, 0, 1, 0).unwrap();
    let b = MsiOwner::new(0, 0, 2, 0).unwrap();
    assert!(!r.owns_live(a, 0x60));
    let v = r.reserve(a).unwrap();
    assert!(r.owns_live(a, v));
    let token = observation_request(v, 20).unwrap();
    assert!(r.owns_observation(a, token));
    assert!(!r.owns_observation(b, token));
    assert!(!r.owns_observation(a, v as u64));
    assert!(!r.owns_observation(a, u64::MAX));
    assert!(!r.owns_live(b, v));
    assert!(r.retire_unpublished(a, v));
    assert!(!r.owns_live(a, v));
    assert!(!r.owns_observation(a, token));
}

/// Only a nonempty, fully acknowledged membership can yield a historical result.
pub fn observation_complete(members: u64, ack: u64, active: u64) -> bool {
    members != 0 && members == ack && active & !members == 0
}

#[test]
fn historical_observation_completion() {
    assert!(!observation_complete(0, 0, 0));
    assert!(!observation_complete(3, 1, 0));
    assert!(!observation_complete(3, 3, 4));
    assert!(observation_complete(3, 3, 0));
    assert!(observation_complete(3, 3, 2));
}

#[cfg(test)]
#[test]
fn msi_mask_pending_layouts() {
    for wide in [false, true] {
        let mut cfg = [0u32; 64];
        let cap = MsiCap { offset: 0x40, is_64bit: wide, per_vector_mask: true, max_vectors: 32 };
        let hdr = 5 | ((0x100u32 | (if wide { 0x80 } else { 0 }) | 0x5b) << 16);
        cfg[16] = hdr;
        let idx = if wide { 20 } else { 19 };
        cfg[idx] = u32::MAX;
        cfg[idx+1] = 0x80000001;
        let state = msi_vector_state(cap, hdr, &mut |off| cfg[off as usize / 4]).unwrap();
        assert_eq!(state.enabled_vectors, 32);
        assert_eq!(state.masked, u32::MAX);
        assert_eq!(state.pending, 0x80000001);
        assert!(msi_vector_state(MsiCap { offset: 0xf8, ..cap }, hdr, &mut |_| 0).is_none());
        assert!(msi_vector_state(MsiCap { per_vector_mask: false, ..cap }, hdr, &mut |_| 0).is_none());
    }
}

/// Read-only BAR descriptor decoding. Addresses are not resource extents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarDescriptor { Unknown, Io(u32), Memory32(u32), Memory64(u64), UpperHalf }

pub fn decode_bars(header: u8, raw: [u32; 6]) -> [BarDescriptor; 6] {
    use BarDescriptor::*;
    let mut out = [Unknown; 6];
    let count = match header & 0x7f { 0 => 6, 1 => 2, _ => 0 };
    let mut i = 0;
    while i < count {
        let v = raw[i];
        if v == u32::MAX { i += 1; continue; }
        if v & 1 != 0 {
            if v & 2 == 0 && v & !3 != 0 { out[i] = Io(v & !3); }
        } else {
            match (v >> 1) & 3 {
                0 if v & !15 != 0 => out[i] = Memory32(v & !15),
                2 if i + 1 < count => {
                    let base = (u64::from(raw[i+1]) << 32) | u64::from(v & !15);
                    if base != 0 && raw[i+1] != u32::MAX { out[i] = Memory64(base); }
                    out[i+1] = UpperHalf;
                    i += 1;
                }
                _ => {}
            }
        }
        i += 1;
    }
    out
}

#[test]
fn bar_descriptor_boundaries() {
    use BarDescriptor::*;
    assert_eq!(decode_bars(0, [0x1004, 1, 0x2001, 0, 0, 4]), [Memory64(0x100001000), UpperHalf, Io(0x2000), Unknown, Unknown, Unknown]);
    assert_eq!(decode_bars(1, [0x1000, 4, 0x3000, 0, 0, 0]), [Memory32(0x1000), Unknown, Unknown, Unknown, Unknown, Unknown]);
    assert_eq!(decode_bars(2, [0x1000; 6]), [Unknown; 6]);
    assert_eq!(decode_bars(0, [4, 0, u32::MAX, 0, 0, 0]), [Unknown, UpperHalf, Unknown, Unknown, Unknown, Unknown]);
}

/// Validate externally supplied memory BAR lengths. No discovery or ownership
/// is implied: callers must obtain lengths from a trusted resource allocator.
pub fn memory_bar_extents(bars: &[BarDescriptor; 6], lengths: &[Option<u64>; 6]) -> Option<[(u64, u64); 6]> {
    let mut ranges = [(0, 0); 6];
    for i in 0..6 {
        let Some(len) = lengths[i] else { continue; };
        let base = match bars[i] {
            BarDescriptor::Memory32(b) => u64::from(b),
            BarDescriptor::Memory64(b) if i < 5 && bars[i+1] == BarDescriptor::UpperHalf => b,
            _ => return None,
        };
        if base == 0 || len < 16 || !len.is_power_of_two() || base & (len - 1) != 0 { return None; }
        let end = base.checked_add(len)?;
        if matches!(bars[i], BarDescriptor::Memory32(_)) && end > (1u64 << 32) { return None; }
        if ranges[..i].iter().any(|&(a,b)| a < b && a < end && base < b) { return None; }
        ranges[i] = (base, end);
    }
    Some(ranges)
}

/// Arithmetic preflight only; does not grant MMIO access.
pub fn msix_extent_preflight(cap: &MsixCap, bars: &[BarDescriptor; 6], lengths: &[Option<u64>; 6]) -> bool {
    memory_bar_extents(bars, lengths).is_some() && msix_regions_valid(cap, lengths)
}

#[test]
fn memory_bar_extent_validation() {
    use BarDescriptor::*;
    let bars = [Memory32(0x1000), Memory32(0x1800), Memory64(0x100000000), UpperHalf, Io(0x2000), Unknown];
    let mut lengths = [Some(0x800), Some(0x800), Some(0x1000), None, None, None];
    assert!(memory_bar_extents(&bars, &lengths).is_some());
    let cap = MsixCap { offset: 0x50, table_size: 64, table_bar: 0, table_offset: 0, pba_bar: 1, pba_offset: 0 };
    assert!(msix_extent_preflight(&cap, &bars, &lengths));
    lengths[0] = Some(0x1000);
    assert!(memory_bar_extents(&bars, &lengths).is_none());
    lengths[0] = Some(0x800);
    lengths[3] = Some(16);
    assert!(memory_bar_extents(&bars, &lengths).is_none());
    lengths[3] = None;
    lengths[4] = Some(16);
    assert!(memory_bar_extents(&bars, &lengths).is_none());
    lengths[4] = None;
    lengths[0] = None;
    assert!(!msix_extent_preflight(&cap, &bars, &lengths));
    assert!(memory_bar_extents(&[Memory32(0xfffff000), Unknown, Unknown, Unknown, Unknown, Unknown], &[Some(0x1000), None, None, None, None, None]).is_some());
    assert!(memory_bar_extents(&[Memory64(u64::MAX - 15), UpperHalf, Unknown, Unknown, Unknown, Unknown], &[Some(16), None, None, None, None, None]).is_none());
}

#[test]
fn qualified_publication_quiesce_and_drain_lifecycle() {
    fn handler() {}
    let owner = MsiOwner::new(0, 0, 4, 0).unwrap();
    let other = MsiOwner::new(0, 0, 5, 0).unwrap();
    let mut r = VectorRegistry::new();
    let v = r.reserve(owner).unwrap();
    assert!(!r.publish_qualified(owner, v, true)); // not registered yet
    assert!(r.register(owner, v, handler));
    assert!(!r.publish_qualified(owner, v, false)); // unqualified device refused
    assert!(!r.publish_qualified(other, v, true)); // wrong owner refused
    assert!(r.publish_qualified(owner, v, true));
    assert_eq!(r.published_count(), 1);
    assert!(r.begin_dispatch(v).is_some());
    assert_eq!(r.in_flight_for(v), 1);
    assert!(!r.retire_unpublished(owner, v));
    assert!(!r.retire_drained(owner, v, true)); // must quiesce first
    assert!(r.begin_quiesce(owner, v));
    assert!(r.begin_dispatch(v).is_none()); // new dispatches blocked while quiescing
    assert!(!r.retire_drained(owner, v, true)); // in_flight == 1 blocks retire
    assert!(r.end_dispatch(v));
    assert_eq!(r.in_flight_for(v), 0);
    assert!(!r.retire_drained(owner, v, false)); // hardware drain required
    assert!(r.retire_drained(owner, v, true));
    assert_eq!(r.published_count(), 0);
    assert!(!r.owns_live(owner, v));
}
