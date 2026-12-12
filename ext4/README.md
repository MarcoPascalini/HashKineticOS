# Experimental native HKOS ext4 engine

Pure Rust `no_std`/alloc port of the MIT `rust-fs-ext4` driver (see UPSTREAM.md
and LICENSE). Includes native allocation, file writes, directory mutation,
metadata checksums, JBD2 transaction/replay and a subset consistency auditor.
It does not import a Linux kernel, a host runtime, C code or Wine.

## Safety boundary

Production foreign VFS mounts are **still read-only**. The kernel adapter is
compiled only with `ext4-write-test` and writes only a 32 MiB disposable image
with the designated test UUID. Never attach valuable disks to this test build.

`session::Session` performs read-only preflight: clean superblock and journal,
strict feature masks, checksum validation and bounded native audit. It refuses
truncated audits, dirty/error volumes and unknown layouts; it does not repair,
format or clear flags to authorize writes. Calls require an exclusively owned,
unmounted device; the session is not Sync. Do not call this engine from IRQs.

The session checks uid/gid/mode and traversal, refuses link traversal and
ACL/xattr-bearing mutable inodes, and honors immutable/append-only restrictions.
Non-root creation is deliberately refused until ownership can be initialized in
the SAME metadata transaction; create-then-chown is not safe. Full HKOS account,
ACL, supplementary-group, concurrency and mount-management integration remains
unfinished. A subset auditor is not equivalent to the Linux e2fsck checker.

The port uses software CRC32C, BTree maps, alloc Arc, spin locks and caller-provided
clock/generation values. Kernel panics abort: unwinding through this driver is not
supported. The default runtime has no host clock; writes use mount_with_runtime.

## Automatic torn-write recovery on provisioned volumes

`redo_device::RedoDevice` makes each 512..4096-byte native write recoverable
before JBD2 handles the complete filesystem operation. A checksummed whole-write
after-image is flushed and verified, its commit is flushed and verified, and only
then is the home write issued. The commit remains until home flush/readback
completes; interrupted replay can repeat safely. Any I/O error retires the handle.
Reads/writes are serialized, and the buffer cache preserves the protection capability.

Provisioning is explicit. The declared ext4 filesystem must end before the last
64 KiB of its partition/image; that entire region must be successfully scanned
as zero before claiming it. Redundant checksummed anchors bind size, geometry
and UUID. Existing, foreign, conflicting and invalid reservations fail closed.
There is no resize, allocated-block theft, formatting or external-backup restore.
`Session::open` refuses devices without this protection. The opt-in fixture maker
creates a smaller filesystem inside its unchanged 32 MiB image to reserve space.

On reopen, same-volume redo repairs a committed torn primary/journal/metadata
write before ext4 validates checksums; JBD2 then replays committed transactions.
`finish_native_recovery` marks the qualified volume clean only after orphan
processing and the bounded native audit succeed. Ordinary `finish` retains its
original-state semantics. Production mounts remain read-only.

Observed: all 13 native tests pass, including 5,052 sector/flush cuts across seven
mutations and two storage models, 96 intra-sector tears, repeated interruption of
replay, damaged-payload and forged-target refusal. Every operation-cut case
recovers on the SAME image and passes e2fsck; backup restores: zero. QEMU boots
from an invalid primary checksum recover, perform shell-visible writes and reboot
on UEFI/SATA, UEFI/NVMe and legacy BIOS/SATA, with e2fsck and preserved-source/
backup checks after each run.

This protects FUTURE writes made through the provisioned adapter, not historical
unprotected tears. It assumes truthful flush barriers and exclusive device ownership.
CRC detects corruption, not malicious forgery. Damaged committed payloads, lost
anchors or unrelated corruption refuse; they cannot be reconstructed from missing
information. A subset auditor is not full e2fsck. No physical-device power-loss,
Windows testing, arbitrary write reordering or universal compatibility is claimed.
Other OSes do not understand the HKOS redo trailer: recover with HKOS before
mounting/resizing an interrupted volume elsewhere. Clean released images pass
e2fsck, but cross-OS interrupted-mount interoperability is NOT established.
Native NTFS/Btrfs/XFS write mounts remain disabled.

## Tests

Install trusted e2fsprogs on the development host and set absolute paths:
`HKOS_MKE2FS`, `HKOS_E2FSCK`, `HKOS_DEBUGFS`.

```text
CARGO_TARGET_DIR=target/native-ext4 cargo test --manifest-path ext4/Cargo.toml --test native_ext4 -j 2 -- --test-threads=1
```

Explicit QEMU disposable SATA test:

```powershell
.\test-native-ext4.ps1
.\test-native-ext4.ps1 -NoBuild -Storage NVMe -ImageName native-nvme.img
.\test-native-ext4.ps1 -NoBuild -Bios -ImageName native-bios.img
.\test-native-ext4-gate.ps1
.\test-native-ext4-recovery.ps1
.\test-native-ext4-recovery.ps1 -NoBuild -Storage NVMe -ImageName recovery-nvme.img
.\test-native-ext4-recovery.ps1 -NoBuild -Bios -ImageName recovery-bios.img
```

This creates a new fixture and backup, builds the opt-in kernel, performs native
mutations, reads the result through the shell, reboots, reads again and runs
e2fsck. Existing fixture/backup destinations are refused, not overwritten. Normal
builds omit the feature. Do not use raw device paths. NTFS/Btrfs/XFS writes cannot
be enabled by this feature.