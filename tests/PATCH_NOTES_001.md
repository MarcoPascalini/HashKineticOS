# HKOS filesystem patch 001 — read-path correctness
Baseline: HKOS4.zip, Release/ root. Extract into the directory containing kernel/.

Changes: correct UTF-16 surrogate decoding; reject FAT geometry exceeding the device or FAT table; reject short file chains instead of exposing truncated data; handle empty files without reading a cluster; use exFAT logical sector size for offsets and validate heap bounds; avoid signed overflow on NTFS record-size exponent.

This is a partial prerequisite, not a full read/write implementation. No production write gates changed. No deletions. Rust compiler/Cargo unavailable in this environment; build and tests not run. Run existing kernel host tests and filesystem interoperability tests before applying to production.

Remaining: replace snapshot mounts with live VFS dispatch; implement and qualify FAT12/16/32 allocation, directory mutations and recovery; exFAT bitmap, entry sets and upcase handling; NTFS native log/security/index operations; ext4 production transaction integration; Btrfs COW trees, checksums and transactions; XFS allocation groups, metadata and log replay; HKFS2 full regression qualification. All require fault injection, external fsck and cross-OS round trips before enabling writes.
