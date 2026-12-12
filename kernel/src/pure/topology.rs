// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! CPU topology and cache hierarchy decoding (x86-64 CPUID leaves).
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuIdRegs {
    pub eax: u32,
    pub ebx: u32,
    pub ecx: u32,
    pub edx: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TopologyInput {
    pub max_leaf: u32,
    pub max_ext_leaf: u32,
    pub leaf1: CpuIdRegs,
    pub leaf4_l1d: CpuIdRegs,
    pub leaf4_l2: CpuIdRegs,
    pub leaf4_l3: CpuIdRegs,
    /// Subleaves 0..4 of CPUID leaf 0x0B (or 0x1F when supported).
    pub ext_topo: [CpuIdRegs; 4],
    pub uses_leaf_1f: bool,
    pub ext_8: CpuIdRegs,
    pub ext_1e: CpuIdRegs,
    pub vendor: [u8; 12],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuTopologyEntry {
    pub cpu_index: usize,
    pub apic_id: u32,
    pub package_id: u32,
    pub core_id: u32,
    pub smt_id: u32,
    pub threads_per_core: u32,
    pub cores_per_package: u32,
    pub numa_node: u32,
    pub l1d_kb: u32,
    pub l2_kb: u32,
    pub l3_kb: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SystemTopologySummary {
    pub logical_cpus: usize,
    pub physical_cores: usize,
    pub packages: usize,
    pub numa_nodes: usize,
    pub smt_active: bool,
}

fn cache_kb(r: CpuIdRegs) -> u32 {
    let kind = r.eax & 0x1F;
    if kind == 0 {
        return 0;
    }
    let line = (r.ebx & 0xFFF) + 1;
    let parts = ((r.ebx >> 12) & 0x3FF) + 1;
    let ways = ((r.ebx >> 22) & 0x3FF) + 1;
    let sets = r.ecx + 1;
    let bytes = (line as u64)
        .saturating_mul(parts as u64)
        .saturating_mul(ways as u64)
        .saturating_mul(sets as u64);
    (bytes / 1024) as u32
}

/// Decode one logical CPU's topology and cache sizes from captured CPUID leaves.
pub fn decode_cpu(cpu_index: usize, apic_id: u32, numa_node: u32, input: &TopologyInput) -> CpuTopologyEntry {
    let mut smt_shift = 0u32;
    let mut core_shift = 0u32;
    let mut threads_per_core = 1u32;
    let mut logical_per_pkg = 1u32;
    let mut x2_apic = apic_id;

    let have_ext_topo = (input.uses_leaf_1f && input.max_leaf >= 0x1F)
        || (input.max_leaf >= 0x0B && (input.ext_topo[0].ebx & 0xFFFF) != 0);

    if have_ext_topo {
        for sub in &input.ext_topo {
            let level_type = (sub.ecx >> 8) & 0xFF;
            if level_type == 0 {
                break;
            }
            let shift = sub.eax & 0x1F;
            let count = sub.ebx & 0xFFFF;
            x2_apic = sub.edx;
            match level_type {
                1 => {
                    smt_shift = shift;
                    if count > 0 {
                        threads_per_core = count;
                    }
                }
                2 => {
                    core_shift = shift;
                    if count > 0 {
                        logical_per_pkg = count;
                    }
                }
                _ => {
                    core_shift = core_shift.max(shift);
                    if count > 0 {
                        logical_per_pkg = logical_per_pkg.max(count);
                    }
                }
            }
        }
    } else if &input.vendor == b"AuthenticAMD" && input.max_ext_leaf >= 0x8000_001E && input.ext_1e.ebx != 0 {
        let tpc = ((input.ext_1e.ebx >> 8) & 0xFF) + 1;
        threads_per_core = tpc.max(1);
        smt_shift = if threads_per_core > 1 { 32 - (threads_per_core - 1).leading_zeros() } else { 0 };
        let nc = ((input.ext_8.ecx & 0xFF) + 1).max(threads_per_core);
        logical_per_pkg = nc;
        core_shift = if nc > 1 { 32 - (nc - 1).leading_zeros() } else { smt_shift };
    } else if input.max_leaf >= 1 {
        let max_logical = ((input.leaf1.ebx >> 16) & 0xFF).max(1);
        let htt = (input.leaf1.edx & (1 << 28)) != 0;
        let cores = if input.max_leaf >= 4 && (input.leaf4_l1d.eax & 0x1F) != 0 {
            ((input.leaf4_l1d.eax >> 26) & 0x3F) + 1
        } else if input.max_ext_leaf >= 0x8000_0008 {
            (input.ext_8.ecx & 0xFF) + 1
        } else {
            1
        };
        logical_per_pkg = if htt { max_logical } else { 1 };
        threads_per_core = (logical_per_pkg / cores.max(1)).max(1);
        smt_shift = if threads_per_core > 1 { 32 - (threads_per_core - 1).leading_zeros() } else { 0 };
        core_shift = if logical_per_pkg > 1 { 32 - (logical_per_pkg - 1).leading_zeros() } else { smt_shift };
    }

    let eff_apic = if have_ext_topo { x2_apic } else { apic_id };
    let smt_mask = if smt_shift >= 32 { u32::MAX } else { (1u32 << smt_shift).wrapping_sub(1) };
    let pkg_shift = core_shift.max(smt_shift);
    let core_mask = if pkg_shift >= 32 { u32::MAX } else { (1u32 << pkg_shift).wrapping_sub(1) };

    let smt_id = eff_apic & smt_mask;
    let core_id = (eff_apic & core_mask) >> smt_shift.min(31);
    let package_id = if pkg_shift >= 32 { 0 } else { eff_apic >> pkg_shift };
    let cores_per_package = (logical_per_pkg / threads_per_core.max(1)).max(1);

    CpuTopologyEntry {
        cpu_index,
        apic_id: eff_apic,
        package_id,
        core_id,
        smt_id,
        threads_per_core: threads_per_core.max(1),
        cores_per_package,
        numa_node,
        l1d_kb: cache_kb(input.leaf4_l1d),
        l2_kb: cache_kb(input.leaf4_l2),
        l3_kb: cache_kb(input.leaf4_l3),
    }
}

/// Summarize system-wide sockets, physical cores, logical threads, and NUMA nodes.
pub fn summarize(entries: &[CpuTopologyEntry]) -> SystemTopologySummary {
    let mut pkgs: Vec<u32> = Vec::new();
    let mut cores: Vec<(u32, u32)> = Vec::new();
    let mut nodes: Vec<u32> = Vec::new();
    for e in entries {
        if !pkgs.contains(&e.package_id) {
            pkgs.push(e.package_id);
        }
        let key = (e.package_id, e.core_id);
        if !cores.contains(&key) {
            cores.push(key);
        }
        if !nodes.contains(&e.numa_node) {
            nodes.push(e.numa_node);
        }
    }
    SystemTopologySummary {
        logical_cpus: entries.len(),
        physical_cores: cores.len(),
        packages: pkgs.len(),
        numa_nodes: nodes.len(),
        smt_active: entries.len() > cores.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_x2apic_smt_and_cores() {
        let input = TopologyInput {
            max_leaf: 0x1F,
            uses_leaf_1f: true,
            ext_topo: [
                CpuIdRegs { eax: 1, ebx: 2, ecx: (1 << 8), edx: 5 }, // 2 threads/core, shift 1
                CpuIdRegs { eax: 3, ebx: 8, ecx: (2 << 8) | 1, edx: 5 }, // 8 logical/pkg, shift 3
                CpuIdRegs::default(),
                CpuIdRegs::default(),
            ],
            leaf4_l1d: CpuIdRegs { eax: 1, ebx: (63) | (7 << 22), ecx: 63, edx: 0 }, // 64*8*64 = 32 KiB
            ..Default::default()
        };
        let e = decode_cpu(5, 5, 1, &input);
        assert_eq!(e.package_id, 0);
        assert_eq!(e.core_id, 2);
        assert_eq!(e.smt_id, 1);
        assert_eq!(e.threads_per_core, 2);
        assert_eq!(e.cores_per_package, 4);
        assert_eq!(e.l1d_kb, 32);
        assert_eq!(e.numa_node, 1);
    }

    #[test]
    fn summarizes_multi_package_smt() {
        let list = [
            CpuTopologyEntry { cpu_index: 0, apic_id: 0, package_id: 0, core_id: 0, smt_id: 0, numa_node: 0, ..Default::default() },
            CpuTopologyEntry { cpu_index: 1, apic_id: 1, package_id: 0, core_id: 0, smt_id: 1, numa_node: 0, ..Default::default() },
            CpuTopologyEntry { cpu_index: 2, apic_id: 8, package_id: 1, core_id: 0, smt_id: 0, numa_node: 1, ..Default::default() },
            CpuTopologyEntry { cpu_index: 3, apic_id: 9, package_id: 1, core_id: 0, smt_id: 1, numa_node: 1, ..Default::default() },
        ];
        let s = summarize(&list);
        assert_eq!(s.logical_cpus, 4);
        assert_eq!(s.physical_cores, 2);
        assert_eq!(s.packages, 2);
        assert_eq!(s.numa_nodes, 2);
        assert!(s.smt_active);
    }
}
