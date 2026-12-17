<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS 0.1.27 Compatibility Release Report (Wave 12)

**Baseline:** `0.1.27` Wave 12 (previous verified baseline `0.1.26` Wave 11 at `96e21e0`)  
**Verdict:** **NOT READY FOR UNIVERSAL THIRD-PARTY APP / GAME / HARDWARE CLAIMS** — Wave 11 (`0.1.26`) passed all host unit, ABI, conformance, regression, `16/16` QEMU integration, and performance suites; Wave 12 (`0.1.27`) expands kernel/ABI coverage and QEMU integration to `18` suites (pending full post-merge `0.1.27` verification), while `BLK-004`..`BLK-008` remain **OPEN / UNVERIFIED**.

## 1. Observed Checks (`0.1.26` Verified Baseline at `96e21e0`)

- **Tracked Inventory (`compatibility/generate-inventory.ps1`):** `exit 0`, `1,435` records across `19` inventory files (`windows32-api.json` `180`, `windows64-api.json` `549`, `linux64-syscalls.json` `198`), `0` `IMPLEMENTED_VERIFIED` (pre-merge `0.1.26` tree; will reflect Wave 12 additions once Wave 12 kernel/ABI edits are merged).
- **Rust Host & Kernel Checks (`0.1.26`):** `cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/v0126-ktest` (`692 passed, 0 failed, 2 ignored`), `cargo check --locked --target x86_64-unknown-none --target-dir ../target/v0126-final-kcheck` (exit `0`), `python tools/gen-win-exports.py --check` (`exports up to date`).
- **Compatibility Test Suites (`0.1.26`):** `ABI_REPORT.json` (`73/73`, `8/8` suites), `CONFORMANCE_REPORT.json` (`80/80`, `8/8` suites), `REGRESSION_REPORT.json` (`27/27`, `2/2` suites).
- **QEMU Integration (`INTEGRATION_REPORT.json` at `0.1.26`):** `PASSED` (`16/16` suites passed, `0` failed, `0` skipped, including `test-nics.ps1` `5/5` NIC models, `test-page-fault.ps1`, and `test-network-tools.ps1`). Expanded to `18` suites in `compatibility/run-integration-tests.ps1` for `0.1.27` (pending post-merge run).
- **Performance Suite (`PERFORMANCE_REPORT.json` at `0.1.26`):** `PASSED` (`host_cargo_ms=79237`, `dx_compat::` `11/11`, `qemu_suites=16`, `qemu_total_ms=2950436`).

## 2. Wave 12 (`0.1.27`) Scope

- **18-Suite QEMU Integration (`compatibility/run-integration-tests.ps1`):** Expanded from `16` to `18` suites by adding `test-double-fault.ps1` and `test-bad-boot-info.ps1` (both with `no_build = $false`, matching their `param([int]$TimeoutSeconds = 60)` signatures).
- **Wave 12 Inventory Scanning (`compatibility/generate-inventory.ps1`):** Added scanning/module classification for Wave 12 Win64 Job/Token/SID/WaitableTimer exports (`kernel32`/`advapi32`), Win32 `advapi32`/`shlwapi`/`shell32` thunks, and Linux `prctl` (`157`/`172`), `recvmmsg` (`299`/`337`), `sendmmsg` (`307`/`345`), and `seccomp` (`317`/`354`) syscalls.
- **Wave 12 Kernel & ABI Scope (`0.1.27`):**
  - **Win64 (`windows.rs` / `windows_exports.rs`):** Job Objects (`CreateJobObjectA/W`, `OpenJobObjectA/W`, `AssignProcessToJobObject`, `QueryInformationJobObject`, `SetInformationJobObject`, `TerminateJobObject`, `IsProcessInJob`), Tokens & SIDs (`OpenProcessToken`, `OpenThreadToken`, `GetTokenInformation`, `CheckTokenMembership`, `AllocateAndInitializeSid`, `FreeSid`, `EqualSid`, `GetLengthSid`, `CopySid`), and Waitable Timers (`CreateWaitableTimerA/W/ExW`, `SetWaitableTimer`, `CancelWaitableTimer`).
  - **Win32 / WOW64 (`windows32.rs`):** `advapi32` security/token thunks, WaitableTimer & IOCP thunks, and `shlwapi`/`shell32` path helpers (`PathFileExistsA/W`, `PathCombineA/W`, `SHGetKnownFolderPath`).
  - **Linux ABI (`linux.rs`):** `sendmmsg` (`307`/`345`), `recvmmsg` (`299`/`337`), `prctl` per-process state, and `seccomp` (`317`/`354`).
  - **ABI Layout Tests (`pure/abi_verify.rs`):** `JOBOBJECT_*_LIMIT_INFORMATION`, `SID_IDENTIFIER_AUTHORITY`, `TOKEN_ELEVATION`, `TOKEN_USER`, `struct mmsghdr`, and `struct sock_fprog`.

## 3. What Is NOT Verified (Genuine External & Architectural Blockers)

- **`BLK-004` Graphics 3D / Vulkan / DXVK:** Zero 3D games or Vulkan/OpenGL/DirectX workloads are verified. `DrmCard` exposes `DRM_CAP_DUMB_BUFFER = 1` for 2D dumb buffers and `dxgi`/`d3d11` stubs return honest `DXGI_ERROR_UNSUPPORTED`, with no Vulkan 1.3 ICD, Mesa, DXVK, vkd3d-proton, or hardware 3D GPU driver present.
- **`BLK-005` .NET Managed Execution:** `dotnet_compat.rs` provides header/contract parsing only; CoreCLR PAL is not ported to HKOS user space.
- **`BLK-006` Physical Hardware & Wireless:** Bare-metal PCs, Wi-Fi (802.11), Bluetooth, printers, cameras, and physical GPUs are unverified (`hw_fallback.rs` provides graceful non-blocking fallback).
- **`BLK-007` Isolated Foreign Driver Host:** No isolated user-mode foreign driver host or IOMMU DMA enforcement exists for third-party `.sys` (WDM/KMDF) or `.ko` (Linux KPI) drivers.
- **`BLK-008` Unmodified Third-Party App/Game Fixtures:** Zero unmodified external Win32/Win64 GUI apps, Linux glibc desktop apps, or commercial games have been executed end-to-end in automated QEMU compatibility suites (`0` `IMPLEMENTED_VERIFIED`).

## 4. Next Steps

1. Build and execute real guest ABI and unmodified third-party app fixtures in QEMU (`BLK-008`) to move tracked inventory items from `IMPLEMENTED_PARTIAL` to `IMPLEMENTED_VERIFIED`.
2. Keep `BLK-004`–`BLK-007` explicitly gated until CoreCLR PAL, Vulkan/3D ICD, IOMMU driver host, and bare-metal hardware qualification are implemented and tested.
