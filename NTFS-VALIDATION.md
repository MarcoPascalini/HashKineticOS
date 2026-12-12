<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# Native NTFS validation increment

This is write **preflight**, not a writable NTFS driver or certification of physical drives.
The native inspector only has a read interface. A successful report has no write-permission
token, flag-clearing operation or repair method. Existing NTFS mounts stay read-only.

## Implemented checks

- Bounded NTFS 3.1 geometry and declared backup-boot-sector consistency.
- USA transfer validation, bounded MFT mapping pairs, fragmented MFT reads and mirror comparison.
- Dirty and unqualified volume-state flags refuse write eligibility; no flags are cleared.
- Complete bounded MFT bitmap/live-record inspection; incomplete reads or scan budgets refuse.
- Critical allocation bounds/overlap/bitmap checks, nonresident stream bounds and bad-cluster refusal.
- Root hibernation-file detection using the volume's case table; active, unknown or short headers refuse.
- A fresh log is recognized only after a complete successful 0xff scan of its initialized stream.
- Conservative LFS 1.1 restart-page, USA, bounds, clean-state, client-chain and copy-consistency checks.
- Bounded self-relative security-descriptor checks, $SDS hashes/duplicate copies and referenced IDs.
  $SII/$SDH roots are checked structurally, **not** fully audited or used to authorize writes.
- Stage-specific refusals distinguish boot, mirror, flags, security, allocation, record and log failures.

The read-only importer also now follows MFT run mapping, handles short terminal index entries with
the correct NODE/END bits, reads attribute flags rather than instance IDs, and rejects overflowing
mapping lengths/VCNs. Whole NTFS volumes are no longer mistaken for empty MBR partition tables.

## Observed evidence

- 83 kernel host tests passed; two optional image tests were skipped by the default run.
- The real NTFS corpus passed separately: clean data, dirty/other flags (including 0x0080), backup
  mismatch, mirror mismatch, torn metadata, bitmap/security/log damage, truncated images,
  mixed-case hibernation files, inactive zero headers and incomplete budgets.
- Every one of 697 read-interruption boundaries refused without changing image bytes.
- Reference `ntfsfix --no-action` checks preserved the clean originals; this is not Windows chkdsk.
- Actual UEFI/SATA QEMU kernels checked a clean image and blocked a hibernated image, refused shell
  writes, read the original file back and preserved each complete image's SHA-256.
- The supplied Windows `test.vhdx` was inspected read-only, converted into a new temporary raw copy,
  and its NTFS partition inspected. Original upload SHA-256 verification passed afterwards.

### Windows image result

The VHDX has a 100 MiB virtual disk and a GPT NTFS partition beginning at LBA 128.
The NTFS volume is version 3.1, uses 512-byte sectors/4096-byte clusters/1024-byte FILE records,
and has volume-state flag **0x0080**. Native preflight refuses at `Volume/VolumeFlags` because that
state is not qualified yet. This is **not** a claim that the disk is dirty or damaged. No flag was
cleared, no repair ran, and checks after the refusal stage were not claimed as completed.

## Development-host commands

Stop other users of an image before inspecting it. The host inspector refuses symlinks and device
files. It accepts a raw NTFS partition image, not a VHDX container or a full GPT disk directly.
Container/partition extraction is performed into a new temporary copy; never modify the source.

```text
cargo run --manifest-path kernel/Cargo.toml --target-dir target/ntfs-host --example ntfs_preflight -- RAW_NTFS_IMAGE
cargo test --manifest-path kernel/Cargo.toml --lib -j 2
cargo test --manifest-path kernel/Cargo.toml --lib ntfs_validate::image_tests -j 2 -- --ignored --test-threads=1 --nocapture
```

The optional corpus requires absolute, trusted `HKOS_MKNTFS`, `HKOS_NTFSCP` and `HKOS_NTFSFIX`
paths on the development host. It creates disposable regular images and never targets a drive.
Reference programs are not native HKOS ports and are not bundled with the kernel.

## Still required before real-drive writes

1. Port/qualify the reusable Rust NTFS engine after the host evaluation in `NTFS-ENGINE-EVALUATION.md`; its new mutations failed 152 of 204 interruption/tear cases, so availability alone cannot authorize writes.
2. Qualify Windows state flags, LFS versions/client reconciliation and complete redo/undo recovery.
3. Full $Secure/$SII/$SDH validation and HKOS account/SID/DACL enforcement.
4. Atomic allocation, data/index/time/USN updates, rollback and bounded hostile-image handling.
5. Exclusive device ownership, truthful flushes, recovery across interrupted writes and restored sessions.
6. Windows chkdsk/readback/fault interoperability, SATA/NVMe/other-device tests and physical power-loss tests.

No NTFS write gate is relaxed by this increment. CRC/hash consistency is not authentication;
read-only preflight cannot prove that a writable filesystem is safe under every future failure.
The full OS regression suite was not rerun for this increment.