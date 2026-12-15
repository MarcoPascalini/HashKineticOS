<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS 0.1.19–0.1.20 Compatibility Release Report

**Baseline:** `master` commit `f28e004` (`VERSION` = `0.1.19`, following `be2e323` Wave 4.1)  
**Verdict:** **NOT READY FOR UNIVERSAL THIRD-PARTY APP / GAME / HARDWARE CLAIMS** — Verified as an independent QEMU-tested OS release (`4/4` QEMU integration suites, `66/66` ABI tests, `73/73` conformance tests, `27/27` regression tests). Universal Windows/Linux/.NET/3D/driver compatibility remains **PARTIAL / BLOCKED_EXTERNAL**.

## 1. What Is Verified (`0.1.19` at `f28e004`)

- **Core OS, Storage & Integration (`4/4` QEMU):** `INTEGRATION_REPORT.json` passes `4/4` suites (`test-boot.ps1`, `test-userspace.ps1`, `test-network.ps1`, `test-tcp.ps1`). UEFI + Legacy BIOS boot, SMP, HKFS2 persistence, and transactional `universal_installer.rs` (`hkpkg::tests::universal`) are verified.
- **Host ABI, Conformance & Regression Gates:** `ABI_REPORT.json` (`66/66`, 8/8 suites), `CONFORMANCE_REPORT.json` (`73/73`, 8/8 suites), and `REGRESSION_REPORT.json` (`27/27`, 2/2 suites) all pass.
- **0.1.17–0.1.19 Compatibility Expansion:**
  - **Win64:** `677` exports in `windows_exports.rs` (including `162` `win32k` GUI thunks).
  - **Win32 / WOW64:** `118` `stdcall` APIs in `windows32.rs` with `TEB32`/`PEB32` initialization and loader notifications.
  - **Linux x86_64 / x32 / i386:** `185+` x86_64 syscall arms, `X32_SYSCALL_BIT` syscall translation, ELF32/i386 `PT_INTERP` + `PT_TLS` execution, and `DRM_CAP_DUMB_BUFFER = 1` for 2D dumb buffers.

## 2. What Is NOT Verified (Genuine External & Architectural Blockers)

- **`BLK-004` Graphics 3D / Vulkan / DXVK:** Zero 3D games or Vulkan/OpenGL/DirectX workloads are verified. `DrmCard` now exposes `DRM_CAP_DUMB_BUFFER = 1` for 2D dumb buffers, but no Vulkan 1.3 ICD, Mesa, DXVK, vkd3d-proton, or hardware 3D GPU driver is present.
- **`BLK-005` .NET Managed Execution:** `dotnet_compat.rs` provides header/contract parsing only; CoreCLR PAL is not ported to HKOS user space.
- **`BLK-006` Physical Hardware & Wireless:** Bare-metal PCs, Wi-Fi (802.11), Bluetooth, printers, cameras, and physical GPUs are unverified (`hw_fallback.rs` provides graceful non-blocking fallback).
- **`BLK-007` Isolated Foreign Driver Host:** No isolated user-mode foreign driver host or IOMMU DMA enforcement exists for third-party `.sys` (WDM/KMDF) or `.ko` (Linux KPI) drivers.
- **`BLK-008` Unmodified Third-Party App/Game Fixtures:** Zero unmodified external Win32/Win64 GUI apps, Linux glibc desktop apps, or commercial games have been executed end-to-end in automated QEMU compatibility suites (`0` `IMPLEMENTED_VERIFIED` out of `1,306` tracked inventory items).

## 3. Next Steps (`0.1.20`+ Wave)

1. Build and execute real guest ABI and unmodified third-party app fixtures in QEMU (`BLK-008`) to move tracked inventory items from `IMPLEMENTED_PARTIAL` to `IMPLEMENTED_VERIFIED`.
2. Close remaining internal Win64/Win32/Linux gaps (`BLK-001`–`BLK-003`: APC/OVERLAPPED/VEH, 32-bit `win32k` thunks, full `glibc ld.so` qualification).
3. Keep `BLK-004`–`BLK-007` explicitly gated until CoreCLR PAL, Vulkan/3D ICD, IOMMU driver host, and bare-metal hardware qualification are implemented and tested.
