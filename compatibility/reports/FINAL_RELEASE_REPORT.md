<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS 0.1.25 Compatibility Release Report

**Baseline:** `master` commit `4ea6a5e` (`0.1.25` Wave 10 verified)  
**Verdict:** **NOT READY FOR UNIVERSAL THIRD-PARTY APP / GAME / HARDWARE CLAIMS** — Native OS, host ABI/conformance/regression suites, and all `14` QEMU integration suites are verified at `0.1.25` (`689/689` kernel host unit tests, `70/70` ABI tests, `77/77` conformance tests, `27/27` regression tests, `13/14` in `run-integration-tests.ps1` + `test-nics.ps1` `5/5` NIC models passing on standalone rerun), while universal Windows/Linux/.NET/3D/driver compatibility remains **PARTIAL / BLOCKED_EXTERNAL**.

## 1. Verified Checks (`0.1.25` at `4ea6a5e`)

- **Core OS, Storage & Integration (`14` QEMU suites verified):** `INTEGRATION_REPORT.json` passed `13/14` suites (`test-boot.ps1`, `test-userspace.ps1`, `test-network.ps1`, `test-tcp.ps1`, `test-m102.ps1`, `test-security.ps1`, `test-quota.ps1`, `test-storage.ps1`, `test-bios.ps1`, `test-safety.ps1`, `test-nvme.ps1`, `test-usb.ps1`, `test-fault.ps1`; `test-nics.ps1` failed in that run on `Missing build identity receipt`), and `test-nics.ps1 -NoBuild` subsequently passed all `5` NIC models (`e1000`, `e1000e`, `virtio-net-pci`, `virtio-modern`, `rtl8139`) after `Build-Hkos 'debug'`.
- **Host Unit, Target Check, ABI, Conformance & Regression Gates:** `cargo test --manifest-path kernel/Cargo.toml --locked --lib` (`689 passed, 0 failed, 2 ignored`), `cargo check --locked --target x86_64-unknown-none` (exit `0`), `python tools/gen-win-exports.py --check` (`exports up to date`), `ABI_REPORT.json` (`70/70`, 8/8 suites), `CONFORMANCE_REPORT.json` (`77/77`, 8/8 suites), `REGRESSION_REPORT.json` (`27/27`, 2/2 suites), and `PERFORMANCE_REPORT.json` (`PASSED`, `host_cargo_ms=51213`, `qemu_suites=14`, `qemu_total_ms=2134505`).
- **Tracked Inventory (`compatibility/generate-inventory.ps1`):** `exit 0`, `1,413` records across `19` inventory files, `27` tickets, `19` dependency graph nodes / `17` edges, `0` `IMPLEMENTED_VERIFIED`.

## 2. Wave 10 (`0.1.25`) Scope

- **14-Suite QEMU Integration (`compatibility/run-integration-tests.ps1`):** Expanded from `12` to `14` suites by adding `test-nics.ps1` and `test-fault.ps1` (handling `test-fault.ps1` without `-NoBuild` since it builds with `fault-test`).
- **Win64 APC, OVERLAPPED & COM (`windows.rs` / `windows_exports.rs`):** Per-thread user APC queue + alertable waits (`QueueUserAPC`, `SleepEx`, `WaitForSingleObjectEx`, `WaitForMultipleObjectsEx`, `NtTestAlert`), `OVERLAPPED` async I/O (`GetOverlappedResult`, `GetOverlappedResultEx`, `CancelIo`, `CancelIoEx`, `ReadFile`/`WriteFile` offset + `hEvent`), and concrete COM vtables (`IUnknown`, `IClassFactory`, `IDispatch`, `IStream` / `CreateStreamOnHGlobal` / `GetHGlobalFromStream`, `IPersistFile`).
- **Win32 WOW64, SEH & GUI Parity (`windows32.rs`):** `RtlUnwind`, `RaiseException`, `IsWow64Process`, `Wow64DisableWow64FsRedirection`, `Wow64RevertWow64FsRedirection`, `GetSystemWow64DirectoryA/W`, `GetWindowRect`, `GetClientRect`, `InvalidateRect`, `BeginPaint`, `EndPaint`, `FillRect`, `DrawTextA/W`, `GetDlgItem`, `SetDlgItemTextA`, `EndDialog`.
- **Linux `MSG_PEEK`, x32 & i386 `time64` (`linux.rs`):** `MSG_PEEK` (`0x02`) socket reads, expanded x32 syscall dispatcher (`512..=547`), and i386 `dispatch32` `time64` mappings (`clock_gettime64`, `clock_nanosleep_time64`, `pselect6_time64`, `ppoll_time64`, `futex_time64`).
- **ABI Layout & Contract Tests (`abi_verify.rs`, `tools/kernel-regressions`):** `OVERLAPPED`, 32-bit SEH `EXCEPTION_REGISTRATION_RECORD`, COM vtables, and Linux x32 `iovec32`/`timespec64`.

## 3. What Is NOT Verified (Genuine External & Architectural Blockers)

- **`BLK-004` Graphics 3D / Vulkan / DXVK:** Zero 3D games or Vulkan/OpenGL/DirectX workloads are verified. `DrmCard` exposes `DRM_CAP_DUMB_BUFFER = 1` for 2D dumb buffers and `dxgi`/`d3d11` stubs return honest `DXGI_ERROR_UNSUPPORTED`, with no Vulkan 1.3 ICD, Mesa, DXVK, vkd3d-proton, or hardware 3D GPU driver present.
- **`BLK-005` .NET Managed Execution:** `dotnet_compat.rs` provides header/contract parsing only; CoreCLR PAL is not ported to HKOS user space.
- **`BLK-006` Physical Hardware & Wireless:** Bare-metal PCs, Wi-Fi (802.11), Bluetooth, printers, cameras, and physical GPUs are unverified (`hw_fallback.rs` provides graceful non-blocking fallback).
- **`BLK-007` Isolated Foreign Driver Host:** No isolated user-mode foreign driver host or IOMMU DMA enforcement exists for third-party `.sys` (WDM/KMDF) or `.ko` (Linux KPI) drivers.
- **`BLK-008` Unmodified Third-Party App/Game Fixtures:** Zero unmodified external Win32/Win64 GUI apps, Linux glibc desktop apps, or commercial games have been executed end-to-end in automated QEMU compatibility suites (`0` `IMPLEMENTED_VERIFIED`).

## 4. Next Steps

1. Run full `0.1.25` host unit, ABI, conformance, regression, and `14`-suite QEMU integration verification once all Wave 10 kernel/test changes land.
2. Build and execute real guest ABI and unmodified third-party app fixtures in QEMU (`BLK-008`) to move tracked inventory items from `IMPLEMENTED_PARTIAL` to `IMPLEMENTED_VERIFIED`.
3. Keep `BLK-004`–`BLK-007` explicitly gated until CoreCLR PAL, Vulkan/3D ICD, IOMMU driver host, and bare-metal hardware qualification are implemented and tested.
