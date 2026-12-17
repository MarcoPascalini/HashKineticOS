<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS 0.1.28 Compatibility Release Report (Wave 13)

**Baseline:** `0.1.28` Wave 13 (previous verified baseline `0.1.27` Wave 12 at `b295f3d` / `292ab6f`)  
**Verdict:** **NOT READY FOR UNIVERSAL THIRD-PARTY APP / GAME / HARDWARE CLAIMS** — `0.1.27` Wave 12 passed all host unit, ABI, conformance, regression, `18/18` QEMU integration, and performance suites. Wave 13 (`0.1.28`) inventory generation (`1,504` records, `exit 0`) and `20`-suite QEMU runner expansion are complete (full `0.1.28` verification pending), while `BLK-004`..`BLK-008` remain **OPEN / UNVERIFIED**.

## 1. Observed Checks

- **Tracked Inventory (`compatibility/generate-inventory.ps1` at Wave 13):** `exit 0`, `1,504` records across `19` inventory files (`windows32-api.json` `210`, `windows64-api.json` `572`, `linux64-syscalls.json` `214`; `0` `IMPLEMENTED_VERIFIED`).
- **Rust Host & Kernel Checks (`0.1.27` verified baseline):** `cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/v0127-ktest` (`695 passed, 0 failed, 2 ignored`), `cargo check --locked --target x86_64-unknown-none --target-dir ../target/v0127-final-kcheck` (exit `0`), `python tools/gen-win-exports.py --check` (`exports up to date`). (`0.1.28` full check pending.)
- **Compatibility Test Suites (`0.1.27` verified baseline):** `ABI_REPORT.json` (`76/76`, `8/8` suites), `CONFORMANCE_REPORT.json` (`83/83`, `8/8` suites), `REGRESSION_REPORT.json` (`27/27`, `2/2` suites). (`0.1.28` run pending.)
- **QEMU Integration (`INTEGRATION_REPORT.json`):** `0.1.27` `PASSED` (`18/18` suites passed, `0` failed, `0` skipped); `compatibility/run-integration-tests.ps1` now configures `20` suites (`0.1.28` run pending).
- **Performance Suite (`PERFORMANCE_REPORT.json` at `0.1.27` verified baseline):** `PASSED` (`host_cargo_ms=53365`, `dx_compat::` `11/11`, `qemu_suites=18`, `qemu_total_ms=3260058`). (`0.1.28` run pending.)

## 2. Wave 13 (`0.1.28`) Scope

- **20-Suite QEMU Integration (`compatibility/run-integration-tests.ps1`):** Expanded from `18` to `20` suites by adding `test-panic.ps1` and `test-kernel-fault.ps1` (both with `no_build = $false`, matching their `param([int]$TimeoutSeconds = 60)` signatures).
- **Wave 13 Inventory Scanning (`compatibility/generate-inventory.ps1`):** Added scanning/module classification for Wave 13 Win64 `iphlpapi`/`userenv`/`psapi`/`crypt32` exports, Win32 `psapi`/`iphlpapi`/`userenv`/`version` thunks, and Linux `xattr` (`188..=199`/`226..237`), `flock` (`73`/`143`), `fadvise64` (`221`/`250`), and `fallocate` (`285`/`324`) syscalls (including inclusive range arm parsing in `dispatch64`).
- **Wave 13 Kernel & ABI Scope (`0.1.28`):**
  - **Win64 (`windows.rs` / `windows_exports.rs`):** `iphlpapi` (`GetAdaptersAddresses`, `GetAdaptersInfo`, `GetBestInterface`, `GetNetworkParams`), `userenv` (`GetUserProfileDirectoryA/W`, `CreateEnvironmentBlock`, `DestroyEnvironmentBlock`), `psapi` (`GetProcessMemoryInfo`, `EnumProcesses`, `EnumProcessModules`, `GetModuleFileNameExA/W`, `GetModuleBaseNameA/W`), and `crypt32` (`CryptProtectData`, `CryptUnprotectData`, `CertOpenSystemStoreA/W`, `CertCloseStore`).
  - **Win32 / WOW64 (`windows32.rs`):** `psapi`, `iphlpapi`, `userenv`, and `version` thunks (`is_builtin_dll` updated).
  - **Linux ABI (`linux.rs`):** `xattr` (`188..=199` / `226..237`), `flock` (`73`/`143`), `fallocate` (`285`/`324`), and `fadvise64` (`221`/`250`).
  - **ABI Layout Tests (`pure/abi_verify.rs`):** `PROCESS_MEMORY_COUNTERS`, `PROCESS_MEMORY_COUNTERS_EX`, `DATA_BLOB`, `VS_FIXEDFILEINFO`, `struct flock`, `struct flock64`, and `struct nlmsghdr`.

## 3. What Is NOT Verified (Genuine External & Architectural Blockers)

- **`BLK-004` Graphics 3D / Vulkan / DXVK:** Zero 3D games or Vulkan/OpenGL/DirectX workloads are verified. `DrmCard` exposes `DRM_CAP_DUMB_BUFFER = 1` for 2D dumb buffers and `dxgi`/`d3d11` stubs return honest `DXGI_ERROR_UNSUPPORTED`, with no Vulkan 1.3 ICD, Mesa, DXVK, vkd3d-proton, or hardware 3D GPU driver present.
- **`BLK-005` .NET Managed Execution:** `dotnet_compat.rs` provides header/contract parsing only; CoreCLR PAL is not ported to HKOS user space.
- **`BLK-006` Physical Hardware & Wireless:** Bare-metal PCs, Wi-Fi (802.11), Bluetooth, printers, cameras, and physical GPUs are unverified (`hw_fallback.rs` provides graceful non-blocking fallback).
- **`BLK-007` Isolated Foreign Driver Host:** No isolated user-mode foreign driver host or IOMMU DMA enforcement exists for third-party `.sys` (WDM/KMDF) or `.ko` (Linux KPI) drivers.
- **`BLK-008` Unmodified Third-Party App/Game Fixtures:** Zero unmodified external Win32/Win64 GUI apps, Linux glibc desktop apps, or commercial games have been executed end-to-end in automated QEMU compatibility suites (`0` `IMPLEMENTED_VERIFIED`).

## 4. Next Steps

1. Build and execute real guest ABI and unmodified third-party app fixtures in QEMU (`BLK-008`) to move tracked inventory items from `IMPLEMENTED_PARTIAL` to `IMPLEMENTED_VERIFIED`.
2. Keep `BLK-004`–`BLK-007` explicitly gated until CoreCLR PAL, Vulkan/3D ICD, IOMMU driver host, and bare-metal hardware qualification are implemented and tested.
