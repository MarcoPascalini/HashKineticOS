# Patch 14 — HKFS capacity safety and pool planning

Existing HKFS2 v1 has 32-bit block pointers, 4 KiB blocks, double indirect file addressing, a fixed inode table and an eagerly loaded allocation bitmap. Mount validation limits the bitmap to 1024 blocks (128 GiB volume). Formatting previously did not enforce the same limit. This patch rejects oversized formats before any writes by the filesystem formatter (not a guarantee about callers' prior partition-table writes). Drive Properties discloses the limit. A pure capacity planner computes raw and ideal two-copy capacity for distinct physical failure domains, with checked u128 arithmetic. No pool is created or mounted.

## Required next-generation format (proposed HKFS3)
- New magic/version; retain HKFS2 reader and migration via verified copy, never reinterpret existing disks.
- 64-bit logical block addresses, 128-bit aggregate accounting, extent trees, sparse allocation groups and bounded metadata cache; no full-volume bitmap or full-file RAM allocation. At 4 KiB, 64-bit blocks theoretically address 64 ZiB; actual device and API limits are lower.
- Stable pool/member UUIDs, replicated checksummed superblocks, generation and transaction IDs, explicit membership and exclusive ownership. Normalize 512e/4Kn geometry; reject unsupported devices.
- Allocate extents across unequal HDD/SSD/NVMe members. Two-copy policy places replicas on distinct physical devices; ideal capacity is min(sum/2, sum-largest), before metadata/reserve. Reject writes if protected capacity insufficient; never silently downgrade.
- Ordered COW, durable flush barriers, replicated commit records, recovery quorum/fencing, checksums and verified repair. Degraded read/write policy must be explicit; no automatic split-brain assembly.
- Add/remove/rebalance, scrub, rebuild, replacement, SMART/health, failure-domain checks, reserved capacity, crash-safe migration and backup. One drive letter per pool; Explorer properties show raw/usable/protected capacity and health. Explicit administrator consent for destructive operations.
- Qualify with sparse virtual devices, mixed capacities, 4Kn, injected write/flush failures, device loss, power cuts, rebuild and reboot. Compare mature Btrfs/ZFS designs and licensing before selecting implementation.

Not implemented: new format, real pooled allocation, redundancy, remount UI, secondary writes or VMSVGA. Rust toolchain unavailable; tests added but not executed.
