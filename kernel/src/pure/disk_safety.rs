// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Fail-closed checks shared by destructive storage paths. A zero header is
//! never proof that a volume is empty: every byte must have been read.
pub const MAX_AUTOFORMAT_BYTES: u64 = 2 * 1024 * 1024 * 1024;
pub const SCAN_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scan { Blank, Occupied, Io, Invalid, RequiresExplicitFormat }

pub fn blank_region(start: u64, len: u64, device_len: u64,
    read: &mut dyn FnMut(u64, &mut [u8]) -> bool) -> Scan {
    if len == 0 || start.checked_add(len).is_none_or(|end| end > device_len) {
        return Scan::Invalid;
    }
    if len > MAX_AUTOFORMAT_BYTES { return Scan::RequiresExplicitFormat; }
    let mut buffer = alloc::vec![0u8; SCAN_BYTES];
    let mut done = 0;
    while done < len {
        let n = (len - done).min(SCAN_BYTES as u64) as usize;
        buffer[..n].fill(0xff);
        if !read(start + done, &mut buffer[..n]) { return Scan::Io; }
        if buffer[..n].iter().any(|&b| b != 0) { return Scan::Occupied; }
        done += n as u64;
    }
    Scan::Blank
}

/// Validate partition extents before either reads or writes; inclusive last LBA.
pub fn partition_sectors(first: u64, last: u64, disk_sectors: u64) -> Option<u64> {
    if first > last || last >= disk_sectors { return None; }
    last.checked_sub(first)?.checked_add(1)
}

/// All supported controller implementations expose the same 512-byte contract.
pub fn sector_io_valid(lba: u64, bytes: usize, sectors: u64) -> bool {
    bytes != 0 && bytes % 512 == 0
        && lba.checked_add((bytes / 512) as u64).is_some_and(|end| end <= sectors)
}

pub fn persistent_path(path: &str) -> bool {
    (path == "/home" || path == "/trash" || path.starts_with("/home/") || path.starts_with("/trash/"))
        && !path.contains('\0') && !path.contains('\\')
        && path.split('/').skip(1).all(|p| !p.is_empty() && p != "." && p != "..")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn safety_nonzero_tail_is_not_blank() {
        let length = SCAN_BYTES as u64 * 2 + 512;
        assert_eq!(blank_region(0, length, length, &mut |offset, b| {
            b.fill(0); if offset + b.len() as u64 == length { b[b.len()-1] = 1; } true
        }), Scan::Occupied);
    }
    #[test] fn safety_read_failure_never_allows_format() {
        assert_eq!(blank_region(0, 512, 512, &mut |_, _| false), Scan::Io);
    }
    #[test] fn safety_every_byte_is_examined() {
        let mut read_bytes = 0;
        assert_eq!(blank_region(512, 65537, 66049, &mut |offset, b| {
            assert_eq!(offset, 512 + read_bytes); read_bytes += b.len() as u64;
            b.fill(0); true
        }), Scan::Blank);
        assert_eq!(read_bytes, 65537);
    }
    #[test] fn safety_large_disks_need_explicit_format() {
        assert_eq!(blank_region(0, MAX_AUTOFORMAT_BYTES + 1, MAX_AUTOFORMAT_BYTES + 1,
            &mut |_, _| panic!("must not scan without explicit format")), Scan::RequiresExplicitFormat);
    }
    #[test] fn safety_overflow_and_out_of_bounds_refused() {
        assert_eq!(blank_region(u64::MAX, 512, u64::MAX, &mut |_, _| true), Scan::Invalid);
        assert_eq!(partition_sectors(2048, 4096, 4096), None);
        assert_eq!(partition_sectors(4096, 2048, 8192), None);
        assert_eq!(partition_sectors(2048, 4095, 4096), Some(2048));
    }
    #[test] fn common_storage_contract_refuses_partial_and_out_of_range_io() {
        assert!(sector_io_valid(7, 512, 8));
        assert!(!sector_io_valid(8, 512, 8));
        assert!(!sector_io_valid(7, 1024, 8));
        assert!(!sector_io_valid(0, 511, 8));
        assert!(!sector_io_valid(0, 0, 8));
        assert!(!sector_io_valid(u64::MAX, 512, u64::MAX));
    }
    #[test] fn security_restore_cannot_escape_user_roots() {
        assert!(persistent_path("/home/user/legacy.txt"));
        assert!(persistent_path("/trash/file.txt"));
        for path in ["/bin/init", "/home/../bin/init", "/home//file", "/home/user\0/file", "/home/user\\..\\bin", "/homeevil/a"] {
            assert!(!persistent_path(path), "{path:?}");
        }
    }
}