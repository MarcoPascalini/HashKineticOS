<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# Rust NTFS engine qualification — 2026-12-06

**Decision: useful reuse candidate, not safe to enable for HKOS real-drive writes.**
This is a development-host evaluation of unmodified upstream code, not a kernel port,
Windows chkdsk certification, physical power-loss test or claim of full NTFS support.

The subsequent HKOS-journal experiment is documented in [NTFS-JOURNAL-EVALUATION.md](NTFS-JOURNAL-EVALUATION.md): all original 204 cases and 630 additional journal/recovery cases pass. The unprotected results below remain the historical baseline; production writes are still disabled.

## Reproducible upstream identity

- Repository: https://github.com/antimatter-studios/rust-fs-ntfs
- Revision: `143ee2a723f6d8f9c97d7b323cd85d6a7b3463aa` (2026-12-05).
- Manifest version: 0.11.0; MIT OR Apache-2.0, both license files present.
- Pinned GitHub archive SHA-256:
  `7e053e3242132b3cd48cf01d050d9d8c7514ba778e50620174fa5c55e0a526ef`.
- Built with Rust 1.95.0; upstream Cargo.lock and `--locked` are retained by the runner.
- Source/dependency downloads and generated binaries remain outside source deliveries.

The host library uses `std`, mutexes, host file I/O and libc errno values. Its offset-based
BlockIo interface is adaptable to HKOS, but replacing those facilities and qualifying
alloc/core, software-only code and device flush/ownership contracts is still required.
No native HKOS link/boot of this engine was attempted or claimed.

## Supplied Windows VHDX

Only new disposable raw copies and in-memory after-images were mutated. The uploaded VHDX
was opened read-only; its SHA-256 is checked before and after the complete runner.
The single GPT NTFS partition is extracted with GPT header/table CRC and range checks.
No user file contents, uploaded image or source-image hash is bundled in evidence deliveries.

- HKOS's actual read-only preflight refuses the existing 0x0080 volume state at
  `Volume/VolumeFlags`. No flag is cleared or gate relaxed.
- Upstream read-only check reports 40 allocated FILE records, zero findings and
  `Clean(CheckpointOnly)` log state. Upstream accepts its own writable-mount preflight.
  This difference does not qualify 0x0080 for HKOS or establish complete safety.
- Resident file creation/write/readback succeeds. Completed create, 8 KiB nonresident
  growth, variable-length rename and unlink each report zero upstream findings.
- Independent ntfs-3g `ntfscat` reads the created resident file correctly.
- Independent ntfscat also verifies all 8,192 bytes of the completed nonresident growth;
  ntfsfix --no-action accepts all four completed-operation copies.
- A separately dirtied disposable copy is refused by upstream before creation; its complete
  hash remains unchanged after refusal. The original VHDX hash also remains unchanged.
- The existing bounded HKOS import path refuses this original image; successful upstream
  reads are not silently reported as HKOS VFS compatibility.

## New writes are not the same as Windows log replay

The write-through test device uses the real upstream `BlockIo` API, checked bounds and
512-byte sector pieces. A panic at each sector/flush boundary simulates abrupt power loss;
it deliberately bypasses normal error-return rollback. A second sweep applies half of the
cut sector piece before stopping. This is one truthful write-through persistence model,
not a complete disk-cache/reordering/4Kn or physical-media simulation.

After each cut the device is reopened with upstream replaying-mount preflight and checked
for new findings relative to the clean seeded baseline. Target-file old-or-new content is
also checked. Untouched-file exhaustive hashes, all NTFS features and arbitrary initial
layouts are not covered. Deletion may validly leave the target absent.

| Operation | Sector/flush events | Cases (cut + tear) | Failed recovery/consistency/content |
|---|---:|---:|---:|
| Create | 18 | 36 | 24 |
| Grow to 8 KiB | 38 | 76 | 61 |
| Rename | 28 | 56 | 42 |
| Unlink | 18 | 36 | 25 |
| **Total** | **102** | **204** | **152** |

Of the failing cases, 84 refuse replaying-mount preparation. In 65 cases preparation
returns `Ok(None)` while the checker still finds new damage. The categories overlap;
102 failing cases also fail the permitted old-or-new target readback check.
Examples include torn USA fixups in FILE records, allocated records without valid in-use
headers, and allocation bitmap/run-list inconsistencies. No backup restoration is used.

The upstream source explicitly states in `write.rs` that rename uses two record writes
with no journal between them. Its normal error-return rollback is not durable crash undo.
Existing Windows $LogFile replay and an externally journalled fsck repair-plan facility
must not be mistaken for a transaction log protecting every new filesystem mutation.

`ntfsfix --no-action` accepts three of four retained failed-create samples despite upstream checker
findings: its shallow boot/MFT-mirror checks do not certify the rest of the volume.
Windows chkdsk and Windows readback were not available in this environment.

## Tests and reproduction

The harness includes four concrete transport safety tests (overflow/bounds, read-only
refusal, sector-cut persistence and half-sector tears). Together with the imported HKOS
NTFS/parser tests, the observed host run passes 27 tests with one optional image test ignored.
Three Python staging tests additionally pass: symlink refusal, invalid GPT CRC refusal and
out-of-disk partition refusal, all preserving the source and creating no extracted output.
No kernel, BIOS, loader, or production filesystem write path is changed by this increment;
the full OS regression suite is not rerun.

Install Python 3.12 or later, Rust/Cargo and qemu-img on the development host. Use an offline image,
not a live drive. The output directory must not exist. Network is required once to obtain
the pinned upstream source and dependencies; no account or online service is needed to run
cached tests. Upstream fixtures are downloaded test data, not redistributed in the source ZIP.

```text
python tools/ntfs-eval/run.py test.vhdx NEW_DISPOSABLE_OUTPUT --qemu-img PATH_TO_QEMU_IMG
```

Optional `--ntfs-tools-dir TRUSTED_NTFS3G_BIN_DIRECTORY` adds read-only reference checks
and independent 8 KiB readback. The runner preserves originals, writes JSONL fault evidence
and summary JSON, and retains disposable samples. A successful runner exit means the
evaluation completed, **not** that the engine passed write qualification; read the failure
counts and gates in the summary.

All **15** upstream Windows-authored interrupted-log fixtures replay successfully in memory:
**34,178** workload file sizes/SHA-256 hashes and complete workload inventories match the
Windows manifests. This includes wrapped logs, undo/open transactions, index VCNs, quota
updates, small clusters and MFT growth. Reinspection finds no pending work and produces no
additional writes. The raw replay primitive refuses the retired clean LFS 1.1 template;
the harness correctly checks log state and does not force replay or clear dirty flags.
These are real comparisons to upstream Windows-authored reference data, not a new chkdsk
run on Marco's image or tests of HKOS-originated mutations on Windows.

The complete final runner exits 0 with the above diagnostic failures recorded; the source
VHDX hash is unchanged. Machine-readable evidence is in `docs/ntfs-engine-results.jsonl`
and `docs/ntfs-engine-summary.json`. The fixture manifests/images remain upstream test data.

## Blockers before writable HKOS integration

1. Durable transaction/undo semantics for all new mutations, sector tears and interrupted
   recovery; successful post-error rollback alone is insufficient.
2. HKOS alloc/core/runtime/locking/crypto/device adapter and task-context integration.
3. HKOS SID/DACL/account authorization, security stream validation and feature qualification.
4. Existing Windows-image HKOS read-only import compatibility and 0x0080 qualification.
5. Windows chkdsk/readback, cache/reordering/sector-size/controller fault matrix and physical
   power-loss testing, with exclusive ownership and verified truthful flushes.

Keep normal NTFS mounts read-only. Reuse and qualify the demonstrated replay/parsing code
before attempting to replace the independent HKOS kernel or inventing another parser.