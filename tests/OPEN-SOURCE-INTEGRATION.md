<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# Reuse-first integration catalogue

Reviewed 2026-12-06. **Discovery is not integration.** Repository metadata and selected upstream documentation were checked; no new application, package manager or compatibility runtime was installed into HKOS.

The independent Rust kernel remains the foundation. Linux ecosystem components are welcome; the Linux kernel and Wine are not adopted. Per-file licensing, dependency closure, security review, maintained upstream selection and actual HKOS tests precede a port. GitHub license labels are discovery hints, not a complete legal audit.

## Immediate priorities

1. **NTFS:** [rust-fs-ntfs](https://github.com/antimatter-studios/rust-fs-ntfs), version 0.11.0, MIT OR Apache-2.0, is now host-tested at pinned revision `143ee2a723f6d8f9c97d7b323cd85d6a7b3463aa`. Basic Windows-image copy writes pass, but 152/204 new-write interruption/tear cases fail recovery, consistency or old-or-new content checks. See `NTFS-ENGINE-EVALUATION.md`. Windows log replay is a separate capability, not durable logging of every new mutation. The library still uses std/libc/rust-fs-core/serde and is not linked into the kernel. Exclude CLI/FFI/host I/O, add durable transactions and qualify alloc/runtime/device/ACL adapters before linking. Preserve the current read-only gate and supplied Windows image.
2. **Package management:** implement a signed, isolated package staging layer first, then Debian/APT and RPM/DNF ecosystem support. Do not execute foreign maintainer scripts as HKOS root or overwrite core files.
3. **Kernel prerequisites:** finish device interrupts/USB storage, network/TLS and userspace compatibility before large desktop applications.

## Checked repository shortlist

| Upstream | Metadata license label | Intended use and remaining gate |
|---|---|---|
| [rust-osdev/acpi](https://github.com/rust-osdev/acpi) | Apache-2.0 | ACPI discovery; retain the existing stable-compatible AML integration until replacement is tested. |
| [smoltcp-rs/smoltcp](https://github.com/smoltcp-rs/smoltcp) | 0BSD | TCP/IPv6/network-stack reuse; adapter for HKOS devices, timers, buffers and concurrency. |
| [rustls/rustls](https://github.com/rustls/rustls) | Per-file review required | TLS for signed repositories and network clients; qualify alloc/runtime and software crypto provider. |
| [RustCrypto/AEADs](https://github.com/RustCrypto/AEADs) | Per-file review required | Crypto reuse already follows this ecosystem; hardware/soft-float and KAT qualification remain mandatory. |
| [tuxera/ntfs-3g](https://github.com/tuxera/ntfs-3g) | GPL-2.0 | Reference/port candidate for NTFS utilities; GPL obligations and userspace/runtime dependencies. |
| [rpm-software-management/rpm](https://github.com/rpm-software-management/rpm) | Per-file review required | RPM metadata and transactions; libraries have mixed GPL/LGPL licensing and platform dependencies. |
| [openSUSE/libsolv](https://github.com/openSUSE/libsolv) | Per-file review required | Mature DEB/RPM dependency/repository oracle; C userspace bridge or selective licensed port. |
| [prefix-dev/resolvo](https://github.com/prefix-dev/resolvo) | BSD-3-Clause | Rust SAT dependency solver candidate; must add correct Debian/RPM version semantics and conformance tests. |
| [awslabs/tough](https://github.com/awslabs/tough) | Per-file review required | TUF metadata/update candidate; not a replacement for Debian InRelease or RPM signing semantics. |
| [flatpak/flatpak](https://github.com/flatpak/flatpak) | LGPL-2.1 | Application bundles; Linux namespace/seccomp assumptions need HKOS equivalents or VM isolation. |
| [AppImage/AppImageKit](https://github.com/AppImage/AppImageKit) | Per-file review required | Bundle inspection/mounting candidate; FUSE and Linux ELF/runtime dependencies must be adapted. |
| [uutils/coreutils](https://github.com/uutils/coreutils) | MIT | Rust command utilities; requires compatible userspace filesystem/process interfaces. |
| [PowerShell/PowerShell](https://github.com/PowerShell/PowerShell) | MIT | Optional terminal environment after .NET/runtime and platform services work. |
| [dotnet/runtime](https://github.com/dotnet/runtime) | MIT | .NET execution; OS PAL, JIT, threading, memory, libc and licensing/dependency work. |
| [gfx-rs/wgpu](https://github.com/gfx-rs/wgpu) | Apache-2.0 | GPU abstraction after native GPU/Vulkan drivers and surface/window interfaces. |
| [KhronosGroup/Vulkan-Loader](https://github.com/KhronosGroup/Vulkan-Loader) | Per-file review required | Vulkan dispatch; still needs native driver ICDs and host/window integration. |
| [doitsujin/dxvk](https://github.com/doitsujin/dxvk) | Zlib | D3D9/10/11-to-Vulkan candidate; requires HKOS PE/Win32 ABI and GPU support, not Wine. |
| [HansKristian-Work/vkd3d-proton](https://github.com/HansKristian-Work/vkd3d-proton) | LGPL-2.1 | D3D12-to-Vulkan candidate; independent HKOS ABI integration and LGPL review, not a Proton/Wine runtime. |
| [libsdl-org/SDL](https://github.com/libsdl-org/SDL) | Zlib | Input/audio/window/game library after native platform backends. |
| [calamares/calamares](https://github.com/calamares/calamares) | Per-file review required | Installer concepts/component candidate; this GitHub repository is archived, so active upstream and per-file licenses must be rechecked. |
| [smartmontools/smartmontools](https://github.com/smartmontools/smartmontools) | GPL-2.0 | Drive-health tooling; ATA/NVMe pass-through, permissions and GPL userspace port required. |
| [bytecodealliance/wasmtime](https://github.com/bytecodealliance/wasmtime) | Apache-2.0 | WASM/WASI execution/sandbox candidate; adapt runtime, memory and capability interfaces. |
| [ggml-org/llama.cpp](https://github.com/ggml-org/llama.cpp) | MIT | Optional local AI runtime; C++/GPU backends and model licenses are separate qualification work. |
| [matrix-org/matrix-rust-sdk](https://github.com/matrix-org/matrix-rust-sdk) | Apache-2.0 | Optional encrypted communications; requires userspace network/storage and account/permission integration. |
| [localsend/localsend](https://github.com/localsend/localsend) | Apache-2.0 | Local-transfer UX/protocol candidate; Flutter/Dart and network discovery dependencies. |
| [rustdesk/rustdesk](https://github.com/rustdesk/rustdesk) | AGPL-3.0 | Optional remote assistance; AGPL obligations, capture/input permissions and user approval. |
| [bitcoin/bitcoin](https://github.com/bitcoin/bitcoin) | MIT | Optional wallet/node candidate; isolate keys, networking/storage and explicitly approved transactions. |
| [spesmilo/electrum](https://github.com/spesmilo/electrum) | MIT | Optional wallet candidate; Python/runtime and hardware-wallet support; no AI key access. |
| [Qiskit/qiskit](https://github.com/Qiskit/qiskit) | Apache-2.0 | Quantum developer tools; Python/native math and optional remote services, not a quantum-native desktop. |
| [qemu/qemu](https://github.com/qemu/qemu) | Per-file review required | Existing test/virtualization tooling; userspace port and virtualization drivers are separate work. |
| [microsoft/Windows-driver-samples](https://github.com/microsoft/Windows-driver-samples) | MS-PL | Driver-interface research only; MS-PL samples do not supply universal vendor-driver compatibility. |

The full metadata snapshot, including archive status and last push dates, is in `docs/upstream-research.json`. A recent commit does not prove security, reliability or native compatibility.

## Package-manager integration sequence

Debian documents that APT builds on dpkg, including package metadata and maintainer scripts. RPM provides package/transaction APIs; DNF5 uses libsolv and C++ libraries. These are real systems to reuse, not commands that currently run on the HKOS kernel. [Debian guide](https://www.debian.org/doc/manuals/debian-reference/ch02.html) · [RPM licensing/API](https://rpm.org/about) · [DNF5 architecture/licensing](https://github.com/rpm-software-management/dnf5/blob/main/doc/about.rst).

- Parse and authenticate Debian InRelease/Release/signature chains and RPM repomd/signatures with pinned trusted keys and rollback/expiry checks. HTTPS alone is insufficient.
- Implement exact architecture/ABI selection and Debian epoch/revision/tilde and RPM version comparison semantics; test the Rust resolver against dpkg/rpm/libsolv.
- Stage archives with byte/file/depth limits, path traversal/symlink/hardlink/device-node defenses and a dry-run manifest.
- Keep repository packages in isolated userspace roots and versioned dependency environments. Never let packages replace kernel, boot, credentials, drivers or recovery state.
- Require approval before installing dependencies or running sensitive scripts; foreign shell/systemd/service scripts require a compatible environment and confinement.
- Apply transactional installation/update/removal with provenance, file ownership, signature policy and rollback. Keep native HKOS updates separate from foreign package repositories.
- Only advertise installation support after real DEB/RPM corpus tests, interrupted-update recovery and executable/ABI tests pass.
- Then add offline/local installation, compatible Ubuntu sources, AppImage/Flatpak, third-party repositories and an optional marketplace.

**Not implemented:** native apt/dpkg/rpm/dnf execution, package installation, repository updates, foreign ELF/Win32 runtime compatibility or maintainer-script execution. Downloading a package does not make its application runnable.

## Additional required component families

- Disk/installer: [GParted](https://gitlab.gnome.org/GNOME/gparted) (GPLv2+), GNU Parted/libparted, GPT fdisk, dosfstools, e2fsprogs, exfatprogs, TestDisk and ntfsresize; port userspace/driver interfaces and audit recovery semantics before mutation.
- Everyday applications: Firefox/Thunderbird, LibreOffice, VLC and FFmpeg are candidates, not HKOS ports. They need libc/POSIX or their own platform backend, fonts, graphics, codecs, process/thread and network services. Review each exact distribution and codec license.
- Desktop: investigate Mesa, Wayland protocols, font/text rendering and accessibility libraries; preserve an original HKOS shell/identity rather than copying another desktop.
- Drivers: evaluate Linux driver subsets and vendor Windows drivers individually. GPL source, WDM/WDF/NDIS interfaces, firmware redistribution and isolation are separate gates; no universal bridge is assumed.
- Connectivity/mobile: evaluate LocalSend, KDE Connect and Matrix/RustDesk paths, plus Android/iOS permission and companion-app APIs.
- Compression/archives: mature ZIP/TAR/ar/CPIO, zstd, LZ4, xz, 7z and RAR readers require extraction limits, format/license review and no-replace recovery behavior.
- Languages/frameworks: port compatible runtimes/toolchains before promising PHP/Laravel, Python, JavaScript, Java, .NET, databases, IDEs or automatic project launch.
- Security/recovery: assess ClamAV, OpenPGP/TUF implementations, sandbox/capability frameworks, TPM/secure boot and post-quantum primitives; do not treat a library name as a completed security feature.

## Non-negotiable exclusions

- No Linux kernel foundation; no Wine/Proton runtime. Selected DXVK/vkd3d code is only a candidate behind HKOS’s own compatibility interfaces.
- No forced account, AI/cloud subscription, telemetry or closed marketplace. Optional services must be disableable and the OS usable offline.
- No redistribution of proprietary drivers/macOS frameworks or anti-cheat components without rights and verified compatibility.
- No claims of universal hardware/app support, fastest boot or zero-loss recovery without relevant observed tests.
- No build outputs, uploaded disk images or dependency caches in commits/source ZIPs.
