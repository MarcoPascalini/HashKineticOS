<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HKOS journal-protected NTFS writes — 2026-12-06

**Result: 204/204 original interruption tests and 630/630 additional journal/recovery tests pass.**
Windows crash-log replay is retained. This is a host-only disposable-image qualification,
not permission to write physical drives or a completed native NTFS driver.

## Reuse and implementation

The unmodified MIT/Apache rust-fs-ntfs 0.11.0 remains pinned to
`143ee2a723f6d8f9c97d7b323cd85d6a7b3463aa`. Its existing external fsck repair-plan journal
was inspected: it records repair units, not every ordinary mutation. HKOS's ext4 adapter
protects whole writes, while ext4 JBD2 supplies transactions; that alone cannot make
NTFS's multi-write operations atomic. HKFS2's intent/commit ordering supplies the HKOS
pattern. No second NTFS parser, Windows log engine, new dependency or upstream patch is added.

`kernel/src/pure/ntfs_journal.rs` implements the bounded alloc/core operation journal.
It uses the already-present RustCrypto SHA-256 dependency. The kernel host-library module
exports the pure logic; no native NTFS device adapter, writable VFS mount or kernel engine
link/boot is introduced. The engine still requires a std/libc/mutex/runtime port.

The host adapter wraps initial mount preparation, USN retirement, seed creation/write,
each tested operation and replaying-mount preparation. Reads see staged changes; writes
and upstream flush calls are buffered. Any engine error or panic discards uncommitted work.
A complete operation then:

1. Checks exclusive ownership/flush capability and independently reserved journal anchors.
2. Captures bounded before/final sector images and the original write/flush trace.
3. Writes and flushes a checksummed payload/header, then verifies readback.
4. Writes, flushes and verifies the commit marker **before the first home write**.
5. Applies the exact upstream write/flush sequence, flushes and verifies the whole volume.
6. Durably clears the marker; success is acknowledged only after verified retirement.

Reopen validates committed records, bounds and trace/final consistency. Substituting logged
preimages reconstructs the baseline whole-volume digest despite intermediate/torn home sectors;
untouched bytes must still match. Recovery installs final sectors, flushes, verifies the complete
result, then retires intent. HKOS recovery precedes upstream Windows `$LogFile` replay.
Torn commit/retirement markers authorize no new writes unless the complete home image is already
exactly old or final. Damaged committed payloads or unrelated volume changes fail closed.

## Reservation and limits

- The test uses a separate 2 MiB journal transport, not an NTFS file or guessed partition slack.
- Explicit provisioning reads **every byte** and requires zero content and successful I/O.
  Redundant checksummed anchors bind journal size, volume size and immutable boot-sector hash.
- Maximum 512 changed 512-byte sectors, 4,096 staged events and 512 KiB trace data;
  oversized operations are refused before any home write. The boot sector is immutable.
- The caller must keep the volume and journal exclusively owned, associated and available.
  Journal checksums detect damage; they do not provide a MAC, account permissions or anti-replay
  security. A cloned volume with identical identity is not a new authorization principal.
- This deliberately expensive whole-volume hashing is a **qualification design**, not a
  production-performance implementation or proof of faster boot/storage.

## Observed results

The same supplied Windows VHDX was opened read-only and converted/extracted into new disposable
copies. HKOS preflight still rejects `0x0080`; its read-only importer still refuses the image.
Those gates were not relaxed. The experiment deliberately uses upstream's separate test policy.

| Operation | Original sector/flush events | Original cut + half-sector-tear cases | Failures |
|---|---:|---:|---:|
| Create | 18 | 36 | 0 |
| Grow to 8 KiB | 38 | 76 | 0 |
| Rename | 28 | 56 | 0 |
| Unlink | 18 | 36 | 0 |
| **Total** | **102** | **204** | **0** |

The original home-write order/offsets/bytes and flush positions are preserved behind durable
HKOS intent. Faults bypass ordinary error-return rollback. A separate write-through oracle
receives each unmodified upstream write; its per-invocation complete image provides an independent
SHA-256 old-or-new comparison. This includes every untouched byte, not only target content.
Upstream runtime timestamps vary per invocation, so comparing to a different invocation would
be incorrect; no timestamp source is patched and no disk bytes are normalized.

Additional tests cover **476** journal payload/header/commit/retirement and extra home-flush
interruptions, plus **154** interruptions of recovery writes/flushes/retirement. Every cut is
repeated with a half-sector tear. All **834** cases recover without backup restoration, pass
whole-volume old-or-new verification and introduce no upstream checker findings. The four
completed copies pass independent `ntfsfix --no-action`; `ntfscat` verifies all 8,192 grown bytes.

- **37 Rust tests pass**, one optional external-image test ignored. Ten new journal tests cover
  reservation safety, unreadable scans, drop-without-write, boot/bounds protection, missing flush,
  identity mismatch, corrupt committed payload, unrelated damage, idempotence, limits and tears.
- **Three Python staging-safety tests pass**.
- All **15 Windows-authored interrupted-log fixtures** replay again; **34,178** workload file
  sizes/hashes and inventories match their manifests, with idempotent clean-log reinspection.
- The extracted input is byte-for-byte unchanged; the uploaded VHDX is read-only and preserved.

The foreground runner's 600-second deadline interrupted the Windows-fixture stage after the entire
834-case sweep had completed. The remaining fixtures were resumed using the same binary/manifests.
The final evidence accurately records this resumption, rather than claiming an uninterrupted
runner exit 0. Evidence: `docs/ntfs-journal-results.jsonl` and `docs/ntfs-journal-summary.json`.
No disk images, uploaded contents, generated binaries or upstream fixture archives are delivered.

## Reproduction

```text
python tools/ntfs-eval/run.py test.vhdx NEW_DISPOSABLE_OUTPUT --journal --qemu-img PATH_TO_QEMU_IMG
```

Use Python 3.12+, Rust/Cargo and qemu-img on the development host. Allocate enough time for whole-
volume hashing and the Windows fixtures. Optional `--ntfs-tools-dir TRUSTED_NTFS3G_BIN_DIRECTORY`
adds the read-only reference checks. `--journal` exits nonzero if any protected fault case fails;
omitting it retains the historical unprotected diagnostic experiment. The runner preserves originals
and uses a new output directory. Builds/cache stay under the excluded root `target/` folder.

## Still blocked before real-drive writes

No physical device, native NTFS kernel mount, Windows chkdsk or full OS regression was exercised.
The test transport models truthful write-through persistence, 512-byte sectors, flush cuts and
half-sector tears; it is not delayed-cache, reordering, false-flush, 4Kn or physical-media proof.

Native alloc/core engine integration, HKOS importer/0x0080 qualification, SID/DACL/account policy,
feature/security review, Windows chkdsk/readback and controller/physical power-loss tests remain
mandatory. A lost/corrupt journal, arbitrary historical damage or failing media is not guaranteed
recoverable. Windows cannot replay HKOS's external journal: **recover with HKOS before handing an
interrupted volume to Windows or another writer**. Production foreign mounts remain read-only.
