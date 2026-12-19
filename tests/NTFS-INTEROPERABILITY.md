<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# Non-resident NTFS operations and interoperability

## Implementation boundary

The experimental alloc/core Session API adds `CreateWithData` (one journal transaction
for creation and initial data) and `Extend` (compare authoritative prefix, append,
verify readback, then commit). Unlink already passes through the same boundary.
The concrete mutation engine is still the pinned, host-only MIT/Apache rust-fs-ntfs
adapter. It is **not a full native kernel writer**. The bounded native runlist validator
accepts fragmented signed-offset non-sparse mappings and refuses overlap, boot-cluster
data, bounds/size mismatches and invalid initialized sizes. It is not an allocator,
ownership proof, permission token or replacement for an MFT/index engine.

Normal NTFS mounts remain read-only. The existing kernel experiment still only writes
the selected same-size resident fixture. Native creation, non-resident extension/deletion,
native pending Windows-log replay, SID/DACL authorization and physical writes remain
unfinished. A foreign creator never requires reformatting or an HKOS-specific NTFS marker.
Windows-created 0x0080 volumes remain refused by native preflight, not silently qualified.

## Repeatable operation and interruption suite

Requires Rust, Python 3.12+, and optionally QEMU image tools, util-linux and NTFS-3G.
Use only offline **regular image files**, never a physical drive, mounted image or device
node. Preserve the original, the external HKOS journal and evidence. Recover interrupted
HKOS intent before handing any image to another operating system.

```powershell
# GPT Windows-created VHDX; downloads and verifies the existing pinned upstream archive.
python tools/ntfs-eval/run_nonresident.py test.vhdx NEW_WINDOWS_EVIDENCE --creator Windows --full-cuts --vhdx --qemu-img PATH_TO_QEMU_IMG

# Linux-created bare NTFS volume (formatted by NTFS-3G, NOT by HKOS).
python tools/ntfs-eval/run_nonresident.py foreign.volume.raw NEW_LINUX_EVIDENCE --creator Linux --volume --full-cuts --linux-tools --vhdx
```

The runner creates new working files; it never mutates the input. Operations create an
8 KiB file, refuse stale-prefix extension without home writes, extend to 20 KiB while
preserving the original prefix, and delete the non-resident file while preserving a
sentinel. It saves all three completed phases with expected file-hash/deletion manifests.
Generated MBR containers are host test packaging, not an HKOS formatter implementation.

The separate interruption test covers create-with-data, extend and non-resident unlink,
home/journal sector and flush cuts, half-sector tears, whole-image old-or-new hashes
against per-invocation independent oracles, and idempotent recovery. `--full-cuts`
tests every event; without it only first/middle/last events are tested (36 cases).
The existing `run.py --journal` 834-case suite remains a separate regression; these
new cases must not be reported as a rerun of that suite.

## Linux checks, including fdisk

```text
python tools/ntfs-eval/interoperability.py IMAGE.disk.raw PHASE.manifest.json NEW_LINUX_CHECKS
```

Run for each phase and each actual creator. The checker copies the image, logs
`fdisk --list` and `sfdisk --json`, validates nonoverlapping bounded 512-byte partition
ranges, extracts exactly one NTFS partition and runs `ntfsfix --no-action`, `ntfscat`
SHA256 readback and `ntfsls` deleted-file checks. Original/copy hashes must remain
unchanged. GPT and MBR are supported; 4Kn and complex overlapping extended partitions
are not qualified. `--tool-dir` accepts a directory containing **all** required tools;
otherwise use PATH. fdisk checks partition recognition, not NTFS crash consistency.
ntfsfix is a limited independent check and never substitutes for Windows chkdsk.

## Windows chkdsk

In an elevated **Windows** PowerShell session, run each completed phase:

```powershell
tools/ntfs-eval/check_interoperability_windows.ps1 -Image PHASE.vhdx -Manifest PHASE.manifest.json -WorkDirectory NEW_WINDOWS_CHECKS
```

The runner attaches only a new copy with `-Access ReadOnly`, discovers exactly one NTFS
partition, checks file SHA256 values and deleted-file absence, and runs chkdsk without
`/f`. It retains exit status/output, geometry, creator/writer provenance and original
hash verification in JSON. Never initialize or format an unrecognized disk. A failing
check is evidence to diagnose, not permission to repair the original. The suite does
not claim Windows results until this script has actually run on Windows.

Manifests identify the **actual volume creator** independently of the **actual writer**:
`HKOS-native`, `HKOS-host-experimental`, or `foreign-baseline`. Creation labels are
caller-supplied provenance, not auto-detected certificates. These same checks accept
HKOS-created volumes when a real native formatter supplies them; no such NTFS formatter
or HKOS-created-volume test is implemented here.

## Completion gates

Observed on 2026-12-06: the repeatable 4 MiB Linux-created full-cut runner exits zero
with 1,908 interruption cases and all three Linux phase checks passing. The supplied
Windows-created volume also passes the operation cycle and all three Linux phase checks.
The new checker passes on the previously QEMU-written resident GPT image. Kernel-library
96 tests, host harness 49 tests and seven Python safety tests pass. Windows chkdsk,
HKOS-created NTFS formatting, a new non-resident kernel boot and full OS regression
were not run. Larger fault attempts timed out/were cancelled and are not completed evidence.

Full native writes require an alloc/core metadata allocator and directory-index engine,
MFT/cluster bitmap transactions, $Secure authorization, native Windows log handling,
timestamp/USN semantics, bounded large-file streaming, Windows chkdsk results and
physical-media/cache/reordering/security validation. This increment does not bypass
those gates or claim production NTFS support, guaranteed recovery or improved speed.