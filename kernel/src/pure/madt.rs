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
                if m.override_count < MAX_OVERRIDES { m.overrides[m.override_count] = ov; m.override_count += 1; } else { m.truncated = true; }
            }
            4 if len >= 6 => { if e[5] <= 1 { m.nmi_lint = Some(e[5]); } }
            5 if len >= 12 => { m.local_apic_address = u64::from_le_bytes(e[4..12].try_into().ok()?); }
            0 | 9 | 1 | 2 | 4 | 5 => return None,
            _ => {}
        }
        off += len;
    }
    if m.local_apic_address == 0 || m.local_apic_address % 4096 != 0 { return None; }
    Some(m)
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
    #[test] fn rejects_corrupt() { let mut t = build(&[&[0, 8, 0, 0, 1, 0, 0, 0]]); t[50] ^= 1; assert!(parse(&t).is_none()); let t = build(&[&[0, 3, 0]]); assert!(parse(&t).is_none()); }
}
