<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS 0.1.29 Compatibility Release Report (Wave 14)

**Baseline:** `0.1.29` Wave 14 (last fully verified baseline `0.1.28` Wave 13 at `5e64b46`)  
**Verdict:** **NOT READY FOR UNIVERSAL THIRD-PARTY APP / GAME / HARDWARE CLAIMS** — `0.1.28` Wave 13 passed all host unit, ABI, conformance, regression, `20/20` QEMU integration, and performance suites; Wave 14 (`0.1.29`) expands the QEMU runner to `22` suites and inventory scanning, while `BLK-004`..`BLK-008` remain **OPEN / UNVERIFIED**.

## 1. Observed Checks

- **Tracked Inventory (`compatibility/generate-inventory.ps1` for Wave 14):** `exit 0`, `1,527` records across `19` inventory files on current `0.1.28` kernel sources (`windows32-api.json` `210`, `windows64-api.json` `592`, `linux64-syscalls.json` `214`; `0` `IMPLEMENTED_VERIFIED`).
- **Last Verified Rust Host & Kernel Checks (`0.1.28` at `5e64b46`):** `cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/v0128-ktest` (`697 passed, 0 failed, 2 ignored`), `cargo check --locked --target x86_64-unknown-none --target-dir ../target/v0128-final-kcheck` (exit `0`), `python tools/gen-win-exports.py --check` (`exports up to date`).
- **Last Verified Compatibility Test Suites (`0.1.28`):** `ABI_REPORT.json` (`78/78`, `8/8` suites), `CONFORMANCE_REPORT.json` (`85/85`, `8/8` suites), `REGRESSION_REPORT.json` (`27/27`, `2/2` suites).
- **QEMU Integration (`compatibility/run-integration-tests.ps1`):** Expanded from `20` to `22` deterministic QEMU suites (`test-kernel-panic.ps1` and `test-native-ext4-gate.ps1` added); last full run at `0.1.28` `PASSED` (`20/20` suites passed, `0` failed, `0` skipped).
- **Last Verified Performance Suite (`PERFORMANCE_REPORT.json` at `0.1.28`):** `PASSED` (`host_cargo_ms=53149`, `dx_compat::` `11/11`, `qemu_suites=20`, `qemu_total_ms=3801204`).

## 2. Wave 14 (`0.1.29`) Scope

- **22-Suite QEMU Integration (`compatibility/run-integration-tests.ps1`):** Expanded from `20` to `22` suites by adding `test-kernel-panic.ps1` (`param([int]$TimeoutSeconds = 60)`) and `test-native-ext4-gate.ps1` (`param([int]$TimeoutSeconds = 120, [ValidatePattern(...)] [string]$ImageName = 'native-ext4-gate.img')`), both with `no_build = $false`.
- **Wave 14 Inventory Scanning (`compatibility/generate-inventory.ps1`):** Added scanning/module classification for Wave 14 Win64 `dbghelp`/`secur32`/`dnsapi`/`dwmapi`/`uxtheme` exports, Win32 `dwmapi`/`uxtheme`/`secur32`/`dbghelp` thunks, and Linux `sched_getaffinity` (`204`/`242`), `sched_setaffinity` (`203`/`241`), `prlimit64` (`302`/`340`), `getrusage` (`98`/`77`), and `splice` (`275`/`313`) syscalls.
- **Wave 14 Kernel & ABI Target Scope (`0.1.29`):**
  - **Win64 (`windows.rs` / `windows_exports.rs`):** `dbghelp` (`SymInitialize`, `SymCleanup`, `SymSetOptions`, `SymGetOptions`, `SymFromAddr`, `MiniDumpWriteDump`), `secur32` (`GetUserNameExA/W`), `dnsapi` (`DnsQuery_A/W`, `DnsRecordListFree`), `dwmapi` (`DwmIsCompositionEnabled`, `DwmGetWindowAttribute`, `DwmSetWindowAttribute`, `DwmFlush`), and `uxtheme` (`IsThemeActive`, `IsAppThemed`, `OpenThemeData`, `CloseThemeData`, `SetWindowTheme`).
  - **Win32 / WOW64 (`windows32.rs`):** `dwmapi`, `uxtheme`, `secur32`, and `dbghelp` thunks (`is_builtin_dll` updated).
  - **Linux ABI (`linux.rs`):** `sched_getaffinity` (`204`/`242`), `sched_setaffinity` (`203`/`241`), `prlimit64` (`302`/`340`), `getrusage` (`98`/`77`), and `splice` (`275`/`313`).
  - **ABI Layout Tests (`pure/abi_verify.rs`):** `SYMBOL_INFO`, `DNS_RECORDW`, `MARGINS`, `struct rusage`, `struct rlimit64`, and `cpu_set_t`.

## 3. What Is NOT Verified (Genuine External & Architectural Blockers)

- **`BLK-004` Graphics 3D / Vulkan / DXVK:** Zero 3D games or Vulkan/OpenGL/DirectX workloads are verified. `DrmCard` exposes `DRM_CAP_DUMB_BUFFER = 1` for 2D dumb buffers and `dxgi`/`d3d11` stubs return honest `DXGI_ERROR_UNSUPPORTED`, with no Vulkan 1.3 ICD, Mesa, DXVK, vkd3d-proton, or hardware 3D GPU driver present.
- **`BLK-005` .NET Managed Execution:** `dotnet_compat.rs` provides header/contract parsing only; CoreCLR PAL is not ported to HKOS user space.
- **`BLK-006` Physical Hardware & Wireless:** Bare-metal PCs, Wi-Fi (802.11), Bluetooth, printers, cameras, and physical GPUs are unverified (`hw_fallback.rs` provides graceful non-blocking fallback).
- **`BLK-007` Isolated Foreign Driver Host:** No isolated user-mode foreign driver host or IOMMU DMA enforcement exists for third-party `.sys` (WDM/KMDF) or `.ko` (Linux KPI) drivers.
- **`BLK-008` Unmodified Third-Party App/Game Fixtures:** Zero unmodified external Win32/Win64 GUI apps, Linux glibc desktop apps, or commercial games have been executed end-to-end in automated QEMU compatibility suites (`0` `IMPLEMENTED_VERIFIED`).

## 4. Next Steps

1. Run full Wave 14 (`0.1.29`) host unit, ABI, conformance, regression, `22/22` QEMU integration, and inventory re-generation checks after all Wave 14 kernel/ABI changes land.
2. Build and execute real guest ABI and unmodified third-party app fixtures in QEMU (`BLK-008`) to move tracked inventory items from `IMPLEMENTED_PARTIAL` to `IMPLEMENTED_VERIFIED`.
3. Keep `BLK-004`–`BLK-007` explicitly gated until CoreCLR PAL, Vulkan/3D ICD, IOMMU driver host, and bare-metal hardware qualification are implemented and tested.
