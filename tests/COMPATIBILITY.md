<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# Compatibility

Sandbox QEMU boot tests cover UEFI and legacy BIOS. No physical-hardware support or native Windows/Linux application
and driver compatibility is claimed yet.

Foreign filesystem support is read-only: FAT12/16/32, exFAT, NTFS (including allocated indexes, attribute lists and
LZNT1), ext4, Btrfs and XFS. Linux-generated ext4/Btrfs/XFS images with 400-file directories and 256 KiB files pass
host tests; nested QEMU reads pass. NTFS ADS/EFS, Btrfs compression and multi-device profiles, XFS B-tree-root inodes,
and exhaustive Windows-generated images remain unsupported or unvalidated. Unsupported layouts are refused, and no
production foreign-filesystem VFS write operation exists.

Marco now requests safe read/write across these formats; this is not yet delivered.
The shared SATA/NVMe block interface does not imply support for all media or controllers:
4Kn, USB mass storage, virtio and other controller support remain separate work.

DiskGuard is a development-host Rust tool for verified copies of offline regular images,
independent of their filesystem format. Recovery creates a new image, preserves the original,
and requires the trusted backup SHA-256. Linux host tests and real ext4-image CLI recovery pass;
Windows host tests and physical-device recovery remain unverified/unimplemented.
Existing Windows/Linux disk utilities are not bundled or claimed to run under HKOS.

Experimental `DiskGuard ext4-create` now writes one new root-directory file to a new
offline ext4 image using trusted host-installed e2fsprogs. This is a development-host
operation, not native HKOS write support; NTFS/Btrfs/XFS remain gated. It preserves the
original rollback image and refuses unsafe/unvalidated layouts. See tools/diskguard/README.md.

Native ext4 allocation/mutation/JBD2 code is now present as an experimental MIT
alloc/core Rust port. Opt-in UUID-restricted QEMU SATA/NVMe/BIOS tests perform
native file/directory writes and verify shell readback, reboot and e2fsck checks.
This does not enable production VFS writes or certify physical drives. Sector-cut
tests found torn-checksum cases that require separate verified-backup restoration,
not automatic replay; changes after the backup are lost. Full non-root/ACL/backup/
physical recovery integration remains open. NTFS/Btrfs/XFS native writes are not
implemented. See ext4/README.md and ext4/UPSTREAM.md for scope and provenance.

## Release4 current qualification matrix

| Application scope | Current Windows-host evidence |
|---|---|
| Native HKOS userspace | Observed pass (`test-userspace.ps1`, QEMU 11.1.0 TCG) |
| Linux ELF and signals | Observed pass (`test-m102.ps1`, QEMU 11.1.0 TCG; selected fixtures only) |
| Windows PE32/PE32+ | Pending application-specific tests; no general compatibility claim |
| macOS applications | Not qualified |

Linux descriptor metadata has an additional kernel-level check: the current `fstat`/`statx` mapping is exhaustive over all `process::Object` kinds, including native shared-memory and event handles. `object_fstat_and_statx_cover_all_variants` verifies the serialized metadata layouts for every kind. This does not claim that a Linux application can create those native handle types or that their `fstat` path has been exercised end to end in QEMU; the current runtime fixture checks a console descriptor.

Hardware profiles, live USB boot/recovery checklists, and the separate ARM64 / Apple silicon port boundary are tracked in `HARDWARE-TEST.md`.
