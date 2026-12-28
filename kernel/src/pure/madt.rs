// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Full MADT (ACPI "APIC" table) decoding into fixed-capacity arrays.

pub const MAX_CPUS: usize = 64;
pub const MAX_IOAPICS: usize = 8;
pub const MAX_OVERRIDES: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cpu { pub acpi_id: u32, pub apic_id: u32, pub enabled: bool, pub online_capable: bool }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IoApic { pub id: u8, pub address: u32, pub gsi_base: u32 }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Override { pub source: u8, pub gsi: u32, pub flags: u16 }

#[derive(Clone, Copy, Debug)]
pub struct Madt {
    pub local_apic_address: u64,
    pub pcat_compat: bool,
    pub cpus: [Cpu; MAX_CPUS], pub cpu_count: usize,
    pub ioapics: [IoApic; MAX_IOAPICS], pub ioapic_count: usize,
    pub overrides: [Override; MAX_OVERRIDES], pub override_count: usize,
    /// LINT number (0/1) used for NMI, if the table declares one.
    pub nmi_lint: Option<u8>,
    pub truncated: bool,
}

fn u16le(b: &[u8], o: usize) -> u16 { u16::from_le_bytes([b[o], b[o + 1]]) }
fn u32le(b: &[u8], o: usize) -> u32 { u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }

pub fn checksum_ok(table: &[u8]) -> bool { table.iter().fold(0u8, |s, b| s.wrapping_add(*b)) == 0 }

pub fn parse(table: &[u8]) -> Option<Madt> {
    if table.len() < 44 || &table[..4] != b"APIC" || u32le(table, 4) as usize != table.len() || !checksum_ok(table) { return None; }
    let mut m = Madt {
        local_apic_address: u32le(table, 36) as u64, pcat_compat: u32le(table, 40) & 1 != 0,
        cpus: [Cpu::default(); MAX_CPUS], cpu_count: 0,
        ioapics: [IoApic::default(); MAX_IOAPICS], ioapic_count: 0,
        overrides: [Override::default(); MAX_OVERRIDES], override_count: 0,
        nmi_lint: None, truncated: false,
    };
    let mut address_override = false;
    let mut off = 44;
    while off < table.len() {
        if table.len() - off < 2 { return None; }
        let kind = table[off]; let len = table[off + 1] as usize;
        if len < 2 || len > table.len() - off { return None; }
        let e = &table[off..off + len];
        match kind {
            0 if len >= 8 => {
                let flags = u32le(e, 4);
                let cpu = Cpu { acpi_id: e[2] as u32, apic_id: e[3] as u32, enabled: flags & 1 != 0, online_capable: flags & 2 != 0 };
                if m.cpu_count < MAX_CPUS { m.cpus[m.cpu_count] = cpu; m.cpu_count += 1; } else { m.truncated = true; }
            }
            9 if len >= 16 => {
                let flags = u32le(e, 8);
                let cpu = Cpu { acpi_id: u32le(e, 12), apic_id: u32le(e, 4), enabled: flags & 1 != 0, online_capable: flags & 2 != 0 };
                if m.cpu_count < MAX_CPUS { m.cpus[m.cpu_count] = cpu; m.cpu_count += 1; } else { m.truncated = true; }
            }
            1 if len >= 12 => {
                let io = IoApic { id: e[2], address: u32le(e, 4), gsi_base: u32le(e, 8) };
                if m.ioapic_count < MAX_IOAPICS { m.ioapics[m.ioapic_count] = io; m.ioapic_count += 1; } else { m.truncated = true; }
            }
            2 if len >= 10 => {
                let ov = Override { source: e[3], gsi: u32le(e, 4), flags: u16le(e, 8) };
                // Only ISA overrides are defined. Encoding 2 is reserved in both fields.
                if e[2] != 0 || ov.source >= 16 || ov.flags & !15 != 0 ||
                    ov.flags & 3 == 2 || (ov.flags >> 2) & 3 == 2 { return None; }
                if let Some(old) = m.overrides[..m.override_count].iter().find(|o| o.source == ov.source) {
                    if *old != ov { return None; }
                } else if m.override_count < MAX_OVERRIDES { m.overrides[m.override_count] = ov; m.override_count += 1; } else { m.truncated = true; }
            }
            4 if len >= 6 => { if e[5] <= 1 { m.nmi_lint = Some(e[5]); } }
            5 if len >= 12 && !address_override => { address_override = true; m.local_apic_address = u64::from_le_bytes(e[4..12].try_into().ok()?); }
            0 | 9 | 1 | 2 | 4 | 5 => return None,
            _ => {}
        }
        off += len;
    }
    if m.local_apic_address < 0x100000 || m.local_apic_address >= (1u64 << 46) || m.local_apic_address % 4096 != 0 { return None; }
    for (i, cpu) in m.cpus().iter().enumerate() {
        if cpu.enabled && m.cpus()[..i].iter().any(|c| c.enabled && c.apic_id == cpu.apic_id) {
            return None;
        }
    }
    for (i, io) in m.ioapics().iter().enumerate() {
        if io.address < 0x100000 || io.address % 4096 != 0 ||
            io.address as u64 == m.local_apic_address ||
            m.ioapics()[..i].iter().any(|other| other.address == io.address || other.gsi_base == io.gsi_base) {
            return None;
        }
    }
    Some(m)
}

/// Each redirection entry occupies two 8-bit register indices starting at 0x10.
pub fn ioapic_pins(version: u32, base: u32) -> Option<u32> {
    let count = ((version >> 16) & 255) + 1;
    if version & 255 == 0 || version & 255 == 255 || count > 120 { return None; }
    base.checked_add(count - 1)?;
    Some(count)
}

pub fn routes_overlap(a: u32, count_a: u32, b: u32, count_b: u32) -> bool {
    (a as u64) < b as u64 + count_b as u64 && (b as u64) < a as u64 + count_a as u64
}

impl Madt {
    pub fn cpus(&self) -> &[Cpu] { &self.cpus[..self.cpu_count] }
    pub fn ioapics(&self) -> &[IoApic] { &self.ioapics[..self.ioapic_count] }
    /// Resolve an ISA IRQ to (GSI, active_low, level_triggered).
    pub fn isa_irq(&self, irq: u8) -> (u32, bool, bool) {
        for o in &self.overrides[..self.override_count] {
            if o.source == irq {
                let polarity = o.flags & 3; let trigger = (o.flags >> 2) & 3;
                return (o.gsi, polarity == 3, trigger == 3);
            }
        }
        (irq as u32, false, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std; use std::vec::Vec;
    fn build(entries: &[&[u8]]) -> Vec<u8> {
        let mut t = std::vec![0u8; 44]; t[..4].copy_from_slice(b"APIC");
        t[36..40].copy_from_slice(&0xfee00000u32.to_le_bytes()); t[40] = 1;
        for e in entries { t.extend_from_slice(e); }
        let len = t.len() as u32; t[4..8].copy_from_slice(&len.to_le_bytes());
        let s = t.iter().fold(0u8, |a, b| a.wrapping_add(*b)); t[9] = 0u8.wrapping_sub(s); t
    }
    #[test] fn decodes_cpus_ioapic_overrides() {
        let t = build(&[&[0, 8, 0, 0, 1, 0, 0, 0], &[0, 8, 1, 2, 0, 0, 0, 0], &[1, 12, 5, 0, 0, 0, 0xc0, 0xfe, 0, 0, 0, 0], &[2, 10, 0, 0, 2, 0, 0, 0, 0, 0], &[2, 10, 0, 9, 9, 0, 0, 0, 0x0f, 0]]);
        let m = parse(&t).unwrap();
        assert_eq!(m.cpus().len(), 2); assert!(m.cpus()[0].enabled); assert!(!m.cpus()[1].enabled); assert_eq!(m.cpus()[1].apic_id, 2);
        assert_eq!(m.ioapics()[0].address, 0xfec00000);
        assert_eq!(m.isa_irq(0), (2, false, false)); assert_eq!(m.isa_irq(9), (9, true, true)); assert_eq!(m.isa_irq(1), (1, false, false));
    }
    #[test]
    fn rejects_duplicate_enabled_apic_ids_across_formats() {
        let local = [0,8,1,7,1,0,0,0];
        let mut wide = [9,16,0,0,7,0,0,0,1,0,0,0,2,0,0,0];
        assert!(parse(&build(&[&local,&wide])).is_none());
        wide[8] = 0;
        assert!(parse(&build(&[&local,&wide])).is_some());
    }
    #[test]
    fn rejects_bad_controller_addresses_and_collisions() {
        let io = [1,12,5,0,0,0,0xc0,0xfe,0,0,0,0];
        for addr in [0u32,0xfec00001,0xfee00000] {
            let mut invalid = io;
            invalid[4..8].copy_from_slice(&addr.to_le_bytes());
            assert!(parse(&build(&[&invalid])).is_none());
        }
        let mut second = io;
        second[5] = 0x10;
        assert!(parse(&build(&[&io,&second])).is_none());
        second[8] = 24;
        assert!(parse(&build(&[&io,&second])).is_some());
    }
    #[test]
    fn bounded_redirection_registers() {
        assert_eq!(ioapic_pins(0x00170011,0),Some(24));
        assert_eq!(ioapic_pins(0x00770020,0),Some(120));
        for v in [0, u32::MAX,0x00780011] { assert_eq!(ioapic_pins(v,0),None); }
        assert_eq!(ioapic_pins(0x00170011,u32::MAX-22),None);
    }
    #[test]
    fn rejects_conflicting_or_reserved_isa_overrides() {
        let good = [2,10,0,9,9,0,0,0,15,0];
        let mut bad = good;
        assert_eq!(parse(&build(&[&good,&good])).unwrap().override_count,1);
        bad[4] = 10;
        assert!(parse(&build(&[&good,&bad])).is_none());
        for (index,value) in [(2,1),(3,16),(8,2),(8,8),(8,16),(9,1)] {
            bad = good;
            bad[index] = value;
            assert!(parse(&build(&[&bad])).is_none());
        }
    }
    #[test]
    fn rejects_duplicate_local_apic_address() {
        let a = [5,12,0,0,0,0,224,254,0,0,0,0];
        assert!(parse(&build(&[&a])).is_some());
        assert!(parse(&build(&[&a,&a])).is_none());
    }
    #[test]
    fn routes_do_not_wrap_or_cross_controllers() {
        assert!(!routes_overlap(0,24,24,24));
        assert!(routes_overlap(0,24,23,24));
        assert!(routes_overlap(u32::MAX,1,u32::MAX-1,2));
        assert!(!routes_overlap(u32::MAX,1,0,24));
    }
    #[test] fn rejects_corrupt() { let mut t = build(&[&[0, 8, 0, 0, 1, 0, 0, 0]]); t[50] ^= 1; assert!(parse(&t).is_none()); let t = build(&[&[0, 3, 0]]); assert!(parse(&t).is_none()); }
}

/// Request only the bytes defined by the descriptor revision. A zero XSDT
/// address means firmware supplied only the 32-bit RSDT.
pub fn discover_root<'a>(read: impl Fn(usize) -> Option<&'a [u8]>) -> Option<(u8, u64, usize)> {
    let first = read(20)?.get(..20)?;
    if &first[..8] != b"RSD PTR " || !checksum_ok(first) { return None; }
    let revision = first[15];
    if revision >= 2 {
        let header = read(36)?.get(..36)?;
        let len = u32::from_le_bytes(header[20..24].try_into().ok()?) as usize;
        if !(36..=4096).contains(&len) { return None; }
        let full = read(len)?.get(..len)?;
        if !checksum_ok(full) { return None; }
        let xsdt = u64::from_le_bytes(full[24..32].try_into().ok()?);
        if xsdt != 0 { return Some((revision, xsdt, 8)); }
    }
    let rsdt = u32::from_le_bytes(first[16..20].try_into().ok()?);
    (rsdt != 0).then_some((revision, rsdt as u64, 4))
}

#[cfg(test)]
mod root_tests {
    use super::*;
    fn descriptor(rev: u8, rsdt: u32, xsdt: u64) -> [u8; 36] {
        let mut r = [0u8; 36];
        r[..8].copy_from_slice(b"RSD PTR ");
        r[15] = rev;
        r[16..20].copy_from_slice(&rsdt.to_le_bytes());
        r[20..24].copy_from_slice(&36u32.to_le_bytes());
        r[24..32].copy_from_slice(&xsdt.to_le_bytes());
        r[8] = r[..20].iter().fold(0u8, |a, b| a.wrapping_sub(*b));
        r[32] = r.iter().fold(0u8, |a, b| a.wrapping_sub(*b));
        r
    }
    #[test]
    fn legacy_never_reads_extension() {
        let r = descriptor(0, 4096, 0);
        assert_eq!(discover_root(|n| { assert_eq!(n, 20); r.get(..n) }), Some((0,4096,4)));
    }
    #[test]
    fn extended_prefers_wide_address_and_falls_back_when_absent() {
        for (addr, expected) in [(0, (2,4096,4)), (1u64<<34, (2,1u64<<34,8))] {
            let r = descriptor(2, 4096, addr);
            assert_eq!(discover_root(|n| r.get(..n)), Some(expected));
        }
    }
    #[test]
    fn reject_invalid_lengths_before_mapping() {
        for len in [0u32, 35, 4097, u32::MAX] {
            let mut r = descriptor(2, 4096, 0);
            r[20..24].copy_from_slice(&len.to_le_bytes());
            assert!(discover_root(|n| { assert!(n <= 36); r.get(..n) }).is_none());
        }
    }
    #[test]
    fn reject_missing_corrupt_or_unmapped_root() {
        let mut r = descriptor(2, 0, 0);
        assert!(discover_root(|n| r.get(..n)).is_none());
        r = descriptor(2,4096,0);
        for size in 0..36 { assert!(discover_root(|n| r[..size].get(..n)).is_none()); }
        r[32] ^= 1;
        assert!(discover_root(|n| r.get(..n)).is_none());
        r[32] ^= 1;
        r[8] ^= 1;
        assert!(discover_root(|n| r.get(..n)).is_none());
    }
}
