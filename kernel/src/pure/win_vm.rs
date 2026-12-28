const PAGE_SIZE: u64 = 4096;
const ALLOCATION_GRANULARITY: u64 = 65536;

pub fn file_mapping_writeback_required(section_protect: u32, view_protect: u32) -> bool {
    view_protect == 4 && section_protect != 8
}

pub fn virtual_alloc_span(base: u64, size: u64, allocation_type: u32) -> Option<(u64, u64)> {
    if base == 0 || size == 0 {
        return None;
    }

    let alignment = if allocation_type & 0x2000 != 0 {
        ALLOCATION_GRANULARITY
    } else {
        PAGE_SIZE
    };
    let start = base & !(alignment - 1);
    let span = base.checked_sub(start)?.checked_add(size)?;
    let rounded = span.checked_add(PAGE_SIZE - 1)? & !(PAGE_SIZE - 1);
    let end = start.checked_add(rounded)?;
    (rounded != 0 && end > start).then_some((start, rounded))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserve_alignment_covers_original_address_range() {
        assert_eq!(
            virtual_alloc_span(0x2001_2001, 1, 0x2000),
            Some((0x2001_0000, 0x3000))
        );
        assert_eq!(
            virtual_alloc_span(0x2001_2fff, 2, 0x3000),
            Some((0x2001_0000, 0x4000))
        );
    }

    #[test]
    fn commit_alignment_uses_page_boundaries() {
        assert_eq!(
            virtual_alloc_span(0x2001_2001, 1, 0x1000),
            Some((0x2001_2000, PAGE_SIZE))
        );
        assert_eq!(
            virtual_alloc_span(0x2001_2fff, 2, 0x1000),
            Some((0x2001_2000, 2 * PAGE_SIZE))
        );
    }

    #[test]
    fn rejects_empty_or_overflowing_ranges() {
        assert_eq!(virtual_alloc_span(0x1000, 0, 0x2000), None);
        assert_eq!(virtual_alloc_span(u64::MAX - 7, 16, 0x1000), None);
    }

    #[test]
    fn file_backed_shared_writes_require_writeback_support() {
        assert!(file_mapping_writeback_required(4, 4));
        assert!(!file_mapping_writeback_required(4, 2));
        assert!(!file_mapping_writeback_required(8, 4));
    }
}
