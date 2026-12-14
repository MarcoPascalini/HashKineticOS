<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS 0.1.16 Compatibility Release Report

**Baseline:** `master` commit `14125df` (`VERSION` = `0.1.16`)  
**Verdict:** **NOT READY FOR UNIVERSAL THIRD-PARTY APP / GAME / HARDWARE CLAIMS** — Verified as an independent QEMU-tested OS release (`669` kernel lib tests, `18` kernel-regressions, `x86_64-unknown-none` build, and verified UEFI ISO / Live USB / BIOS images). Universal Windows/Linux/.NET/3D/driver compatibility remains **PARTIAL / BLOCKED_EXTERNAL**.

## 1. What Is Verified (`0.1.16` at `14125df`)

- **Core OS & Storage:** UEFI + Legacy BIOS boot, SMP, HKFS2 persistence, installer safety (`MIN_ESP` / `EspSize` fix in `14125df`), and QEMU virtual storage/network/2D display.
- **0.1.16 Compatibility Hardening:** Thread-local Win32 CRT `errno`, editable `EDIT` controls, Unicode wildcard matching, `FILETIME`/`SetFileAttributes`, `FlushFileBuffers`/`VirtualAlloc` fixes, distinct `HeapCreate` handles, `FILE_SHARE_*` sharing enforcement, foreign `GetDiskFreeSpaceEx`/`GetDriveType`, `/proc` UID gating, `/dev/random` entropy gating, `copy_file_range`, `flock`, `memfd_create` seals, `statfs`, and `sync`/`utimensat`.

## 2. What Is NOT Verified (Explicit Blockers)

- **Unmodified Third-Party Applications:** Zero external Win32/Win64 GUI apps, Linux glibc desktop apps (Firefox/Thunderbird), or MSI installers have been qualified end-to-end on the shipped ISO.
- **Games & 3D Graphics Acceleration:** Zero 3D games or Vulkan/OpenGL/DirectX workloads are verified. `DrmCard` reports `DRM_CAP_DUMB_BUFFER = 0`; no Vulkan ICD, Mesa, DXVK, or hardware 3D GPU driver is present.
- **.NET Managed Execution:** `dotnet_compat.rs` is header/contract parsing only; CoreCLR PAL is not yet ported.
- **Physical Hardware & Foreign Drivers:** Bare-metal PCs, Wi-Fi, Bluetooth, printers, cameras, and third-party `.sys`/`.ko` drivers are unverified (`hw_fallback.rs` provides graceful non-blocking fallback).

## 3. Next Steps (`0.1.17` Wave)

1. Land Win64 APC/alertable waits (`AUD-041`), `OVERLAPPED` I/O (`AUD-042`), and VEH (`AUD-026`).
2. Populate `TEB32` and expand `windows32.rs` `APIS` beyond 57 entries.
3. Expand Linux i386 `dispatch32` (`AUD-012`) and per-session controlling TTY (`AUD-051`).
4. Land `pure/compat_diag.rs` universal format detector and topological dependency resolver.
5. Build and run real guest ABI/app fixture suites in QEMU using `compatibility/run-*.ps1`.
