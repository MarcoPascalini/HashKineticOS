use hkos_boot_abi::memory_type as mt;

/// Sorted half-open ranges. Reserved ranges may overlap each other, but a
/// usable frame must never alias a reserved range or another RAM descriptor.
pub fn disjoint_ram(map: impl Iterator<Item = (u64, u64, bool)>) -> bool {
    let (mut high, mut ram_high, mut previous) = (0, 0, 0);
    for (start, end, ram) in map {
        if start >= end || start < previous || start < ram_high || (ram && start < high) {
            return false;
        }
        previous = start;
        high = high.max(end);
        if ram {
            ram_high = end;
        }
    }
    true
}

pub fn legacy_window(start: u64, end: u64) -> bool {
    start < end && ((start >= 0x80000 && end <= 0xa0000) || (start >= 0xe0000 && end <= 0x100000))
}

/// Verify full coverage, including every byte across descriptor boundaries.
/// BIOS E820 may mark firmware tables reserved instead of ACPI reclaimable.
pub fn firmware_span(
    start: u64,
    end: u64,
    bios: bool,
    map: impl Iterator<Item = (u64, u64, u32)>,
) -> bool {
    if start == 0 || start >= end {
        return false;
    }
    let low = bios && legacy_window(start, end);
    let mut cursor = start;
    for (lo, hi, kind) in map {
        if hi <= start {
            continue;
        }
        if lo >= end {
            break;
        }
        if lo > cursor || hi <= lo {
            return false;
        }
        match kind {
            mt::ACPI_RECLAIM | mt::ACPI_NVS => (),
            0 if low || (bios && start >= 0x100000 && end <= 0x1_0000_0000) => (),
            mt::LOADER_DATA if low => (),
            _ => return false,
        }
        cursor = cursor.max(hi);
    }
    cursor >= end
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coverage_requires_no_holes() {
        let map = [(4096, 8192, mt::ACPI_RECLAIM), (8192, 12288, mt::ACPI_NVS)];
        assert!(firmware_span(8191, 12288, false, map.into_iter()));
        assert!(!firmware_span(8191, 12289, false, map.into_iter()));
        assert!(!firmware_span(4095, 8192, false, map.into_iter()));
        assert!(!firmware_span(
            4096,
            12288,
            false,
            [(4096, 8192, 9), (8193, 12288, 10)].into_iter()
        ));
    }
    #[test]
    fn mappings_cannot_authorize_ram_or_devices() {
        for kind in [
            mt::LOADER_CODE,
            mt::CONVENTIONAL,
            mt::MMIO,
            mt::UNUSABLE,
            mt::BOOT_SERVICES_DATA,
        ] {
            assert!(!firmware_span(
                0xe0010,
                0xe0030,
                true,
                [(0xe0000, 0xf0000, kind)].into_iter()
            ));
        }
        assert!(!firmware_span(
            4096,
            8192,
            false,
            [(4096, 8192, 9), (4100, 4110, 11)].into_iter()
        ));
    }
    #[test]
    fn legacy_exceptions_are_bounded() {
        let reserved = [(0xe0000, 0x100000, 0)];
        assert!(firmware_span(0xe0000, 0xe0014, true, reserved.into_iter()));
        assert!(!firmware_span(
            0xe0000,
            0xe0014,
            false,
            reserved.into_iter()
        ));
        assert!(!legacy_window(0x9fff0, 0xa0004));
        assert!(!legacy_window(0xffff0, 0x100004));
        assert!(!firmware_span(
            0x100000,
            0x100014,
            true,
            [(0x100000, 0x101000, mt::LOADER_DATA)].into_iter()
        ));
    }
    #[test]
    fn overlap_detected_even_behind_nested_descriptor() {
        assert!(!disjoint_ram(
            [(1, 10, false), (2, 3, false), (4, 6, true)].into_iter()
        ));
        assert!(!disjoint_ram([(1, 10, true), (9, 12, false)].into_iter()));
        assert!(disjoint_ram(
            [(1, 5, false), (2, 4, false), (5, 8, true), (8, 9, true)].into_iter()
        ));
        assert!(!disjoint_ram([(9, 9, true)].into_iter()));
    }
}
