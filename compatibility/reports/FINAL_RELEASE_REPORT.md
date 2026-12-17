<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS 0.1.26 Compatibility Release Report

**Baseline:** `0.1.26` Wave 11 at `96e21e0` (previous verified baseline `0.1.25` at `4ea6a5e`)  
**Verdict:** **NOT READY FOR UNIVERSAL THIRD-PARTY APP / GAME / HARDWARE CLAIMS** — Wave 11 (`0.1.26`) passes all host unit, ABI, conformance, regression, `16/16` QEMU integration, and performance suites, while `BLK-004`..`BLK-008` remain **OPEN / UNVERIFIED**.

## 1. Observed Checks (`0.1.26` at `96e21e0`)

- **Tracked Inventory (`compatibility/generate-inventory.ps1` at `0.1.26`):** `exit 0`, `1,435` records across `19` inventory files (`windows32-api.json` `180`, `windows64-api.json` `549`, `linux64-syscalls.json` `198`), `0` `IMPLEMENTED_VERIFIED`.
- **Rust Host & Kernel Checks:** `cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/v0126-ktest` (`692 passed, 0 failed, 2 ignored`), `cargo check --locked --target x86_64-unknown-none --target-dir ../target/v0126-final-kcheck` (exit `0`), `python tools/gen-win-exports.py --check` (`exports up to date`).
- **Compatibility Test Suites:** `ABI_REPORT.json` (`73/73`, `8/8` suites), `CONFORMANCE_REPORT.json` (`80/80`, `8/8` suites), `REGRESSION_REPORT.json` (`27/27`, `2/2` suites).
- **QEMU Integration (`INTEGRATION_REPORT.json` at `0.1.26`):** `PASSED` (`16/16` suites passed, `0` failed, `0` skipped, including `test-nics.ps1` `5/5` NIC models, `test-page-fault.ps1`, and `test-network-tools.ps1`).
- **Performance Suite (`PERFORMANCE_REPORT.json` at `0.1.26`):** `PASSED` (`host_cargo_ms=79237`, `dx_compat::` `11/11`, `qemu_suites=16`, `qemu_total_ms=2950436`).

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

1. Build and execute real guest ABI and unmodified third-party app fixtures in QEMU (`BLK-008`) to move tracked inventory items from `IMPLEMENTED_PARTIAL` to `IMPLEMENTED_VERIFIED`.
2. Keep `BLK-004`–`BLK-007` explicitly gated until CoreCLR PAL, Vulkan/3D ICD, IOMMU driver host, and bare-metal hardware qualification are implemented and tested.
