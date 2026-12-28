// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
//! Host-testable parts of the legacy BIOS loader: E820 -> UEFI-style memory map
//! conversion and ELF64 program-header parsing.
#[cfg(test)] extern crate std;
use hkos_boot_abi::{memory_type as mt, MemoryDescriptor};

#[derive(Clone, Copy, Debug)]
pub struct E820 { pub base: u64, pub len: u64, pub kind: u32 }
/// A loader-owned range (page aligned) that overrides usable RAM.
#[derive(Clone, Copy, Debug)]
pub struct Range { pub start: u64, pub end: u64, pub kind: u32 }

const PAGE: u64 = 4096;
fn e820_kind(k: u32) -> (u32, u8) {
    match k { 1 => (mt::CONVENTIONAL, 1), 3 => (mt::ACPI_RECLAIM, 2), 4 => (mt::ACPI_NVS, 3), 5 => (mt::UNUSABLE, 4), _ => (0, 5) }
}
fn bounds(e: &E820) -> Option<(u64, u64)> {
    let end = e.base.checked_add(e.len)?;
    if e.kind == 1 { let s = e.base.checked_add(PAGE - 1)? & !(PAGE - 1); let t = end & !(PAGE - 1); if s < t { Some((s, t)) } else { None } }
    else { let s = e.base & !(PAGE - 1); let t = end.checked_add(PAGE - 1)? & !(PAGE - 1); Some((s, t)) }
}

/// Conservative firmware RAM validation: one usable record must cover the
/// complete interval, and no non-usable record may overlap it.
pub fn usable_range(map: &[E820], start: u64, end: u64) -> bool {
    start < end && map.iter().any(|e| e.kind == 1 && e.base <= start &&
        e.base.checked_add(e.len).map_or(false, |top| top >= end)) &&
        !map.iter().any(|e| e.kind != 1 && e.len != 0 && e.base < end &&
            e.base.checked_add(e.len).map_or(true, |top| top > start))
}

/// Convert a (possibly overlapping, unsorted) E820 table into sorted, non-overlapping
/// page-granular descriptors. Non-RAM types win over RAM; overrides apply only to RAM.
pub fn build(e820: &[E820], overrides: &[Range], out: &mut [MemoryDescriptor]) -> usize {
    let mut pts = [0u64; 320]; let mut np = 0;
    let mut add = |p: u64, np: &mut usize| { if *np < pts.len() { pts[*np] = p; *np += 1; } };
    for e in e820 { if let Some((s, t)) = bounds(e) { add(s, &mut np); add(t, &mut np); } }
    for r in overrides { add(r.start, &mut np); add(r.end, &mut np); }
    let pts = &mut pts[..np];
    pts.sort_unstable();
    let mut n = 0;
    for w in 0..pts.len().saturating_sub(1) {
        let (a, b) = (pts[w], pts[w + 1]);
        if a == b { continue; }
        let mut best: Option<(u32, u8)> = None;
        for e in e820 {
            if let Some((s, t)) = bounds(e) { if s <= a && b <= t { let k = e820_kind(e.kind); if best.map_or(true, |x| k.1 > x.1) { best = Some(k); } } }
        }
        let Some((mut kind, _)) = best else { continue; };
        if kind == mt::CONVENTIONAL { if let Some(r) = overrides.iter().find(|r| r.start <= a && b <= r.end) { kind = r.kind; } }
        if n > 0 { let p = &mut out[n - 1]; if p.kind == kind && p.physical + p.pages * PAGE == a { p.pages += (b - a) / PAGE; continue; } }
        if n == out.len() { break; }
        out[n] = MemoryDescriptor { kind, pad: 0, physical: a, virtual_address: 0, pages: (b - a) / PAGE, attributes: 0 };
        n += 1;
    }
    n
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Segment { pub offset: u64, pub file_size: u64, pub paddr: u64, pub mem_size: u64 }
/// Validate an x86-64 ELF executable and return (entry, PT_LOAD segments, count).
pub fn elf_segments(b: &[u8]) -> Option<(u64, [Segment; 16], usize)> {
    if b.len() < 64 || &b[..4] != b"\x7fELF" || b[4] != 2 || b[5] != 1 { return None; }
    let u16a = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
    let u64a = |o: usize| -> Option<u64> { Some(u64::from_le_bytes(b.get(o..o + 8)?.try_into().ok()?)) };
    if u16a(18) != 62 || u16a(54) != 56 { return None; }
    let entry = u64a(24)?; let phoff = u64a(32)? as usize; let count = u16a(56) as usize;
    let mut segs = [Segment::default(); 16]; let mut n = 0;
    for i in 0..count {
        let p = phoff.checked_add(i * 56)?;
        let ty = u32::from_le_bytes(b.get(p..p + 4)?.try_into().ok()?);
        if ty != 1 { continue; }
        let s = Segment { offset: u64a(p + 8)?, paddr: u64a(p + 24)?, file_size: u64a(p + 32)?, mem_size: u64a(p + 40)? };
        if s.file_size > s.mem_size || s.offset.checked_add(s.file_size)? > b.len() as u64 || n == segs.len() { return None; }
        segs[n] = s; n += 1;
    }
    if n == 0 { None } else { Some((entry, segs, n)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn d() -> [MemoryDescriptor; 32] { [MemoryDescriptor { kind: 0, pad: 0, physical: 0, virtual_address: 0, pages: 0, attributes: 0 }; 32] }
    #[test] fn typical_qemu_map() {
        let e = [E820 { base: 0, len: 0x9fc00, kind: 1 }, E820 { base: 0x9fc00, len: 0x400, kind: 2 }, E820 { base: 0xf0000, len: 0x10000, kind: 2 },
                 E820 { base: 0x100000, len: 0x7ee0000, kind: 1 }, E820 { base: 0x7fe0000, len: 0x20000, kind: 3 }];
        let o = [Range { start: 0x7000, end: 0x100000, kind: mt::LOADER_DATA }, Range { start: 0x200000, end: 0x300000, kind: mt::LOADER_CODE }];
        let mut out = d(); let n = build(&e, &o, &mut out); let m = &out[..n];
        // sorted, non-overlapping
        for w in m.windows(2) { assert!(w[0].physical + w[0].pages * 4096 <= w[1].physical); }
        assert_eq!((m[0].kind, m[0].physical, m[0].pages), (mt::CONVENTIONAL, 0, 7));
        assert_eq!((m[1].kind, m[1].physical), (mt::LOADER_DATA, 0x7000));
        assert_eq!(m[1].physical + m[1].pages * 4096, 0x9f000); // shrunk RAM, partial page goes to reserved
        assert!(m.iter().any(|x| x.kind == mt::LOADER_CODE && x.physical == 0x200000 && x.pages == 256));
        assert!(m.iter().any(|x| x.kind == mt::ACPI_RECLAIM && x.physical == 0x7fe0000));
        let conv: u64 = m.iter().filter(|x| x.kind == mt::CONVENTIONAL).map(|x| x.pages).sum();
        assert_eq!(conv, 7 + (0x7fe0000 - 0x100000) / 4096 - 256);
    }
    #[test] fn reserved_wins_over_overlapping_ram() {
        let e = [E820 { base: 0x100000, len: 0x100000, kind: 1 }, E820 { base: 0x180000, len: 0x1000, kind: 2 }];
        let mut out = d(); let n = build(&e, &[], &mut out);
        assert_eq!(n, 3); assert_eq!(out[1].kind, 0); assert_eq!(out[1].physical, 0x180000);
    }
    #[test] fn staging_and_destination_ram_bounds() {
        let ram = E820 { base: 0x100000, len: 0xfed0000, kind: 1 };
        assert!(usable_range(&[ram], 0x08000000, 0x0b000000));
        assert!(!usable_range(&[ram], 0x10000000, 0x11000000));
        let hole = E820 { base: 0x09000000, len: 4096, kind: 2 };
        assert!(!usable_range(&[ram, hole], 0x08000000, 0x0b000000));
        assert!(!usable_range(&[ram], 0x08000000, 0x08000000));
    }
    #[test] fn rejects_bad_elf() { assert!(elf_segments(b"not an elf").is_none()); let mut b = [0u8; 64]; b[..4].copy_from_slice(b"\x7fELF"); assert!(elf_segments(&b).is_none()); }
    #[test] fn rejects_overflowing_and_malformed_e820_maps() {
        let e = [
            E820 { base: u64::MAX - 1023, len: 4096, kind: 1 },
            E820 { base: 0x100000, len: 2048, kind: 1 }, // sub-page RAM: dropped
            E820 { base: 0x200000, len: 0, kind: 1 },    // empty: dropped
        ];
        let mut out = d();
        assert_eq!(build(&e, &[], &mut out), 0);
        assert!(!usable_range(&e, 0x100000, 0x101000));
        let full = [E820 { base: 0x100000, len: 0x100000, kind: 1 }; 1];
        let mut tiny: [MemoryDescriptor; 0] = [];
        assert_eq!(build(&full, &[], &mut tiny), 0);
    }
}


/// E820 can omit ROM and the EBDA. Describe only missing pages containing
/// the loader-validated RSDP. Never overwrite a firmware classification.
pub fn reserve_rsdp(map: &mut [MemoryDescriptor], count: usize, addr: u64, len: u64) -> Option<usize> {
    let end = addr.checked_add(len)?;
    if count > map.len() || addr % 16 != 0 || !(len == 20 || (36..=4096).contains(&len)) ||
        !((addr >= 0x80000 && end <= 0xa0000) || (addr >= 0xe0000 && end <= 0x100000)) {
        return None;
    }
    let mut missing = [0; 2];
    let mut n = 0;
    for page in ((addr & !(PAGE-1))..end).step_by(PAGE as usize) {
        let mut covered = false;
        for d in &map[..count] {
            let top = d.physical.checked_add(d.pages.checked_mul(PAGE)?)?;
            if d.physical < page+PAGE && page < top {
                if !matches!(d.kind, 0 | mt::ACPI_NVS | mt::ACPI_RECLAIM | mt::LOADER_DATA) {
                    return None;
                }
                covered = true;
            }
        }
        if !covered { missing[n] = page; n += 1; }
    }
    if count+n > map.len() { return None; }
    for (i,&page) in missing[..n].iter().enumerate() {
        let at = map[..count+i].partition_point(|d| d.physical < page);
        map.copy_within(at..count+i,at+1);
        map[at] = MemoryDescriptor {kind:0,pad:0,physical:page,virtual_address:0,pages:1,attributes:0};
    }
    Some(count+n)
}

#[cfg(test)]
mod rom_tests {
    use super::*;
    const EMPTY: MemoryDescriptor = MemoryDescriptor {kind:0,pad:0,physical:0,virtual_address:0,pages:0,attributes:0};
    #[test]
    fn omitted_rom_and_cross_page_descriptor() {
        let mut map=[EMPTY;3];
        map[0]=MemoryDescriptor {physical:0x100000,pages:128,kind:mt::CONVENTIONAL,..EMPTY};
        assert_eq!(reserve_rsdp(&mut map,1,0xefff0,36),Some(3));
        assert_eq!(map.map(|d|d.physical),[0xef000,0xf0000,0x100000]);
        assert_eq!(reserve_rsdp(&mut map,3,0xefff0,36),Some(3));
        assert_eq!(map[2].kind,mt::CONVENTIONAL);
    }
    #[test]
    fn reject_conflicts_and_out_of_bounds_without_changes() {
        let mut map=[MemoryDescriptor {physical:0xf0000,pages:1,kind:mt::UNUSABLE,..EMPTY};2];
        assert_eq!(reserve_rsdp(&mut map,1,0xefff0,36),None);
        assert_eq!(map[0].physical,0xf0000);
        assert_eq!(reserve_rsdp(&mut map[..1],0,0xefff0,36),None);
        for a in [0x7fff0,0x9fff0,0xdfff0,0xffff0,u64::MAX] {
            assert_eq!(reserve_rsdp(&mut map,0,a,20),None);
        }
    }
    #[test]
    fn invalid_e820_end_cannot_wrap() {
        assert_eq!(bounds(&E820 {base:u64::MAX-1,len:1,kind:1}),None);
    }
}
