# License and provenance

The repository includes the Apache License 2.0 in LICENSE. See offline/LICENSES.txt for the offline utility dependencies. The Rust toolchain, QEMU and firmware are third-party development dependencies; their versions and redistribution obligations require an audit before packaging. The native ext4 port contains attributed third-party MIT source as listed below.

## Third-party crates (compiled into the kernel)
- `font8x8` 0.3.1 (MIT) — public-domain-derived 8x8 bitmap font used by the desktop renderer.
  Source: https://crates.io/crates/font8x8 (retrieved 2026-12-05).
Apart from the explicitly attributed crates and native ext4 port, kernel, loader, runtime and GC implementation is original to this repository.

- `stable-aml` 0.0.3 (ACPI AML interpreter) — MIT OR Apache-2.0.

## DiskGuard development-host dependencies
- `sha2` 0.10.9 — MIT OR Apache-2.0; SHA-256 backup readback integrity.
  Source: https://crates.io/crates/sha2/0.10.9 (dependency retrieved 2026-12-06).
- `libc` 0.2.191 — MIT OR Apache-2.0; Unix no-follow/nonblocking file-open flags.
  Source: https://crates.io/crates/libc/0.2.191 (dependency retrieved 2026-12-06).
Versions and transitives are recorded in `tools/diskguard/Cargo.lock`; distribution-wide
license/SBOM audit is still required. No Windows/Linux repair utilities or proprietary
binaries were integrated or redistributed in this increment.

## Optional ext4 reference host tools
DiskGuard can invoke administrator-installed e2fsprogs `debugfs`/`e2fsck`; integration
tests also use `mke2fs`. Tested host version: 1.47.4. These are external development
dependencies, not linked/bundled binaries or HKOS ports. e2fsprogs utilities are generally
GPL-2.0; libext2fs has separate LGPL terms. A component-specific license audit is mandatory
before redistributing or porting any of them. No e2fsprogs source was incorporated.
Sources: https://e2fsprogs.sourceforge.net/ and
https://www.kernel.org/doc/html/latest/filesystems/ext4/super.html (retrieved 2026-12-06).

## Optional native ext4 source port
- `rust-fs-ext4` upstream package 0.8.0 (MIT), from
  https://github.com/antimatter-studios/rust-fs-ext4; adapted alloc/core-only code is
  in `ext4/`, with its original `LICENSE` and tarball fingerprint in `UPSTREAM.md`.
- `caseless` 0.2.2 (MIT) folding code/table adapted to alloc; `ext4/CASELESS-LICENSE`
  retains its license; upstream registry-source fingerprint is in `UPSTREAM.md`.
- `unicode-normalization` 0.1.26 (MIT OR Apache-2.0), `tinyvec` 1.13.3
  (MIT OR Apache-2.0 OR Zlib) and `bitflags` 2.13.2 (MIT OR Apache-2.0),
  resolved in `ext4/Cargo.lock`. Optional kernel dependency is enabled only for
  `ext4-write-test`. No e2fsprogs source/binaries, Linux kernel, Wine, FFI or C source
  was incorporated into this port. Full distribution-wide SBOM/license audit remains open.

## NTFS development-host evaluation
`tools/ntfs-eval` downloads and builds rust-fs-ntfs 0.11.0 at revision
`143ee2a723f6d8f9c97d7b323cd85d6a7b3463aa` (MIT OR Apache-2.0), retaining its
LICENSE-MIT, LICENSE-APACHE and Cargo.lock in the disposable upstream checkout.
The unmodified source, fixtures, dependencies and binaries are not redistributed in the
HKOS source ZIP or linked into the kernel. Host dependencies include rust-fs-core 0.5.0,
libc, serde, sha2 and log; CLI builds additionally use clap. A native port still requires
per-file/transitive license and runtime review. Optional qemu-img and ntfs-3g reference
utilities are administrator-installed development tools, not HKOS ports or bundled binaries.

## Boot branding
- HKOS logo (hexagon, HK monogram, kinetic arc): original artwork drawn procedurally in tools/brand/render.py for HashKineticOS.
- "by Marco Pascalini" byline rendered with Dancing Script, Copyright 2016 The Dancing Script Project Authors, SIL Open Font License 1.1 (tools/brand/OFL-DancingScript.txt). Only a pre-rendered bitmap ships in the kernel (kernel/assets/brand.bin).
