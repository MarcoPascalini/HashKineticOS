// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! ACPI SRAT (System Resource Affinity Table): which NUMA node each CPU and memory range is on.
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CpuAffinity { pub apic_id: u32, pub node: u32 }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemAffinity { pub base: u64, pub length: u64, pub node: u32, pub hotplug: bool }
#[derive(Default, Debug)]
pub struct Srat { pub cpus: Vec<CpuAffinity>, pub memory: Vec<MemAffinity> }

impl Srat {
    pub fn node_of_apic(&self, apic_id: u32) -> Option<u32> { self.cpus.iter().find(|c| c.apic_id == apic_id).map(|c| c.node) }
    pub fn node_of_addr(&self, addr: u64) -> Option<u32> { self.memory.iter().find(|m| addr >= m.base && addr - m.base < m.length).map(|m| m.node) }
    pub fn nodes(&self) -> usize {
        let mut v: Vec<u32> = self.cpus.iter().map(|c| c.node).chain(self.memory.iter().map(|m| m.node)).collect();
        v.sort_unstable(); v.dedup(); v.len()
    }
}

fn u32le(b: &[u8], o: usize) -> u32 { u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) }
fn u64le(b: &[u8], o: usize) -> u64 { u64::from_le_bytes(b[o..o + 8].try_into().unwrap()) }

/// Parse a whole SRAT (header included). Disabled entries are skipped; malformed lengths stop parsing.
pub fn parse(t: &[u8]) -> Option<Srat> {
    if t.len() < 48 || &t[..4] != b"SRAT" { return None; }
    let len = (u32le(t, 4) as usize).min(t.len());
    let mut s = Srat::default();
    let mut p = 48;
    while p + 2 <= len {
        let (ty, l) = (t[p], t[p + 1] as usize);
        if l < 2 || p + l > len { break; }
        let e = &t[p..p + l];
        match ty {
            0 if l >= 16 => if u32le(e, 4) & 1 != 0 {
                let node = e[2] as u32 | (e[9] as u32) << 8 | (e[10] as u32) << 16 | (e[11] as u32) << 24;
                s.cpus.push(CpuAffinity { apic_id: e[3] as u32, node });
            },
            1 if l >= 40 => { let f = u32le(e, 28); if f & 1 != 0 {
                s.memory.push(MemAffinity { node: u32le(e, 2), base: u64le(e, 8), length: u64le(e, 16), hotplug: f & 2 != 0 });
            } }
            2 if l >= 24 => if u32le(e, 12) & 1 != 0 { s.cpus.push(CpuAffinity { apic_id: u32le(e, 8), node: u32le(e, 4) }); },
            _ => {}
        }
        p += l;
    }
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    fn table(entries: &[Vec<u8>]) -> Vec<u8> {
        let mut t = vec![0u8; 48]; t[..4].copy_from_slice(b"SRAT");
        for e in entries { t.extend_from_slice(e); }
        let n = t.len() as u32; t[4..8].copy_from_slice(&n.to_le_bytes()); t
    }
    fn cpu(apic: u8, node: u8, enabled: bool) -> Vec<u8> { let mut e = vec![0u8; 16]; e[0] = 0; e[1] = 16; e[2] = node; e[3] = apic; e[4] = enabled as u8; e }
    fn mem(base: u64, len: u64, node: u32) -> Vec<u8> {
        let mut e = vec![0u8; 40]; e[0] = 1; e[1] = 40; e[2..6].copy_from_slice(&node.to_le_bytes());
        e[8..16].copy_from_slice(&base.to_le_bytes()); e[16..24].copy_from_slice(&len.to_le_bytes()); e[28] = 1; e
    }
    #[test] fn two_nodes() {
        let t = table(&[cpu(0, 0, true), cpu(1, 0, true), cpu(2, 1, true), cpu(3, 1, true), cpu(4, 1, false),
            mem(0, 0x1000_0000, 0), mem(0x1000_0000, 0x1000_0000, 1)]);
        let s = parse(&t).unwrap();
        assert_eq!(s.cpus.len(), 4);
        assert_eq!(s.node_of_apic(2), Some(1)); assert_eq!(s.node_of_apic(4), None);
        assert_eq!(s.node_of_addr(0x1800_0000), Some(1)); assert_eq!(s.node_of_addr(0x10), Some(0));
        assert_eq!(s.nodes(), 2);
    }
    #[test] fn truncated_entry_stops() {
        let mut t = table(&[cpu(0, 0, true)]); t.extend_from_slice(&[0, 30, 1]);
        let n = t.len() as u32; t[4..8].copy_from_slice(&n.to_le_bytes());
        assert_eq!(parse(&t).unwrap().cpus.len(), 1);
    }
}
