<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS 0.1.26 Compatibility Release Report

**Baseline:** `0.1.26` Wave 11 (previous full verified baseline `0.1.25` at `4ea6a5e`)  
**Verdict:** **NOT READY FOR UNIVERSAL THIRD-PARTY APP / GAME / HARDWARE CLAIMS** — Wave 11 (`0.1.26`) expands the QEMU integration runner to `16` suites, updates `generate-inventory.ps1` (`exit 0`, `1,424` records) to dynamically evaluate the `5` `ole32` COM contracts and `WOW64_WOW64TRANSITION_32TO64` plus Wave 11 IOCP/NamedPipe/SRWLock/`memfd_create`/`copy_file_range`/`statx` symbols, and expands Win32 WOW64 & Pipe/Sync parity in `windows32.rs`, while `BLK-004`..`BLK-008` remain **OPEN / UNVERIFIED**.

## 1. Observed Checks (`0.1.26` Inventory + `0.1.25` Baseline at `4ea6a5e`)

- **Tracked Inventory (`compatibility/generate-inventory.ps1` at `0.1.26`):** `exit 0`, `1,424` records across `19` inventory files (`windows32-api.json` `180`, `windows64-api.json` `538`, `linux64-syscalls.json` `198`), `0` `IMPLEMENTED_VERIFIED`.
- **QEMU Integration Runner (`compatibility/run-integration-tests.ps1` at `0.1.26`):** Configured for `16` QEMU suites (`+test-page-fault.ps1`, `+test-network-tools.ps1 -NoBuild`, and `test-nics.ps1` without `-NoBuild` to prevent missing debug build identity receipt failures). Full `0.1.26` `16`-suite QEMU execution is pending final Wave 11 verification.
- **Last Completed Full Baseline (`0.1.25` at `4ea6a5e`):** `cargo test --manifest-path kernel/Cargo.toml --locked --lib` (`689 passed, 0 failed, 2 ignored`), `cargo check --locked --target x86_64-unknown-none` (exit `0`), `python tools/gen-win-exports.py --check` (`exports up to date`), `ABI_REPORT.json` (`70/70`, 8/8 suites), `CONFORMANCE_REPORT.json` (`77/77`, 8/8 suites), `REGRESSION_REPORT.json` (`27/27`, 2/2 suites), `INTEGRATION_REPORT.json` (`13/14` in runner + `test-nics.ps1 -NoBuild` `5/5` NIC models passing on standalone rerun), and `PERFORMANCE_REPORT.json` (`PASSED`, `host_cargo_ms=51213`, `qemu_suites=14`, `qemu_total_ms=2134505`).

## 2. Wave 11 (`0.1.26`) Scope

- **16-Suite QEMU Integration (`compatibility/run-integration-tests.ps1`):** Expanded from `14` to `16` suites by adding `test-page-fault.ps1` (without `-NoBuild`, matching its parameter signature) and `test-network-tools.ps1` (with `-NoBuild`), and fixed `test-nics.ps1` to run without `-NoBuild` so it never fails on a missing debug build identity receipt.
- **Dynamic Inventory & Wave 11 Symbol Scanning (`compatibility/generate-inventory.ps1`):** Moved the `5` `ole32` COM contracts (`IUnknown`, `IClassFactory`, `IDispatch`, `IStream`, `IPersistFile`) and `WOW64_WOW64TRANSITION_32TO64` out of hardcoded `UNIMPLEMENTED`/`STUBBED` into dynamic evaluation against `kernel/src/windows.rs` and `kernel/src/windows32.rs`, and added Wave 11 symbol scanning for IOCP, NamedPipe, SRWLock/ConditionVariable, `memfd_create` (`319`), `copy_file_range` (`326`), and `statx` (`332`/`383`).
- **Win32 WOW64 & Pipe/Sync Parity (`kernel/src/windows32.rs`):** Expanded `APIS` to `218` entries (`+11`: `Wow64Transition`, `NtQuerySystemInformation`, `NtQueryInformationProcess`, `NtClose`, `NtAllocateVirtualMemory`, `NtFreeVirtualMemory`, `CreatePipe`, `PeekNamedPipe`, `InitializeSRWLock`, `AcquireSRWLockExclusive`, `ReleaseSRWLockExclusive`) with `ntdll.dll` allowlist and pipe buffer support.

## 3. What Is NOT Verified (Genuine External & Architectural Blockers)

- **`BLK-004` Graphics 3D / Vulkan / DXVK:** Zero 3D games or Vulkan/OpenGL/DirectX workloads are verified. `DrmCard` exposes `DRM_CAP_DUMB_BUFFER = 1` for 2D dumb buffers and `dxgi`/`d3d11` stubs return honest `DXGI_ERROR_UNSUPPORTED`, with no Vulkan 1.3 ICD, Mesa, DXVK, vkd3d-proton, or hardware 3D GPU driver present.
- **`BLK-005` .NET Managed Execution:** `dotnet_compat.rs` provides header/contract parsing only; CoreCLR PAL is not ported to HKOS user space.
- **`BLK-006` Physical Hardware & Wireless:** Bare-metal PCs, Wi-Fi (802.11), Bluetooth, printers, cameras, and physical GPUs are unverified (`hw_fallback.rs` provides graceful non-blocking fallback).
- **`BLK-007` Isolated Foreign Driver Host:** No isolated user-mode foreign driver host or IOMMU DMA enforcement exists for third-party `.sys` (WDM/KMDF) or `.ko` (Linux KPI) drivers.
- **`BLK-008` Unmodified Third-Party App/Game Fixtures:** Zero unmodified external Win32/Win64 GUI apps, Linux glibc desktop apps, or commercial games have been executed end-to-end in automated QEMU compatibility suites (`0` `IMPLEMENTED_VERIFIED`).

## 4. Next Steps

1. Run full `0.1.26` host unit, ABI, conformance, regression, and `16`-suite QEMU integration verification once all Wave 11 kernel/test changes land.
2. Build and execute real guest ABI and unmodified third-party app fixtures in QEMU (`BLK-008`) to move tracked inventory items from `IMPLEMENTED_PARTIAL` to `IMPLEMENTED_VERIFIED`.
3. Keep `BLK-004`–`BLK-007` explicitly gated until CoreCLR PAL, Vulkan/3D ICD, IOMMU driver host, and bare-metal hardware qualification are implemented and tested.
