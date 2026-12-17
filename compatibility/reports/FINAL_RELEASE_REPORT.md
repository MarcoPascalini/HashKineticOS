<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS 0.1.30 Compatibility Release Report (Wave 15)

**Target:** `0.1.30` Wave 15 (`master` at `b813505`; previous verified baseline `0.1.29` Wave 14 at `e54e794`)  
**Verdict:** **NOT READY FOR UNIVERSAL THIRD-PARTY APP / GAME / HARDWARE CLAIMS** — Wave 15 (`0.1.30`) host unit tests (`701/701`), bare-metal `cargo check`, `gen-win-exports.py --check`, ABI (`82/82`), conformance (`89/89`), regression (`27/27`), performance (`PASSED`), and `21/22` QEMU suites (plus `test-storage.ps1` `8/8` on isolated re-run) are verified; `BLK-004`..`BLK-008` remain **OPEN / UNVERIFIED**.

## 1. Observed Checks

- **Wave 15 Tracked Inventory (`compatibility/generate-inventory.ps1` at `0.1.30`):** `exit 0`, `1,597` records across `19` inventory files (`windows32-api.json` `228`, `windows64-api.json` `618`, `windows32-win32k.json` `50`, `windows64-win32k.json` `162`, `windows-wow64-api.json` `16`, `linux32-syscalls.json` `19`, `linux64-syscalls.json` `216`; `0` `IMPLEMENTED_VERIFIED`).
- **Kernel Host & Target Checks (`0.1.30` at `b813505`):**
  - `cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/v0130-ktest`: `701 passed, 0 failed, 2 ignored`.
  - `cargo check --locked --target x86_64-unknown-none --target-dir ../target/v0130-final-kcheck`: exited `0`.
  - `python tools/gen-win-exports.py --check`: `exports up to date` (exited `0`).
- **Compatibility Test Suites (`0.1.30` at `b813505`):**
  - `ABI_REPORT.json`: `82 passed, 0 failed, 0 ignored` (`8/8` suites).
  - `CONFORMANCE_REPORT.json`: `89 passed, 0 failed, 0 ignored` (`8/8` suites).
  - `REGRESSION_REPORT.json`: `27 passed, 0 failed, 0 ignored` (`2/2` suites: 18 `tools/kernel-regressions` + 9 `compat_mgr`).
  - `INTEGRATION_REPORT.json`: `22` QEMU suites run: `21` passed (including `test-userspace`), `1` failed (`test-storage` `storage-3` missed `mode=600` during concurrent background `HKOS_PERSIST_SYNC`); `test-storage.ps1 -NoBuild` passed `8/8` subtests on re-run.
  - `PERFORMANCE_REPORT.json`: `PASSED` (`host_cargo_ms=60532`, `qemu_suites=22`, `qemu_total_ms=5104310`, `11 passed, 0 failed` in `dx_compat::`).

## 2. Wave 15 (`0.1.30`) Scope

- **QEMU Regression & Self-Contained Suite Fixes:** `test-userspace` `memtest` 10-page recovery fix (`kernel/src/mm/vmm.rs`, `user/src/bin/memtest.rs`) and self-contained 22-suite gating in `compatibility/run-integration-tests.ps1` (gating `test-native-ext4-gate.ps1` on `HKOS_MKE2FS`).
- **Wave 15 Inventory Scanning (`compatibility/generate-inventory.ps1`):** Added scanning/module classification for Wave 15 Win64 VEH/unwind exports, Win32 `win32k`/SEH thunks, and Linux `ld.so` syscalls (`rseq`, `clone3`, `set_robust_list`, `get_robust_list`, `faccessat2`, `arch_prctl`, `set_tid_address`, `pread64`/`pwrite64`, `mprotect`).
- **Wave 15 Kernel & ABI Implementation (`0.1.30`):**
  - **Win64 (`windows.rs` / `windows_exports.rs`):** VEH/VCH (`AddVectoredExceptionHandler`, `RemoveVectoredExceptionHandler`, `AddVectoredContinueHandler`, `RemoveVectoredContinueHandler`), x64 unwind (`RtlCaptureContext`, `RtlRestoreContext`, `RtlLookupFunctionEntry`, `RtlVirtualUnwind`, `RtlAddFunctionTable`, `RtlDeleteFunctionTable`, `RtlInstallFunctionTableCallback`, `RtlUnwindEx`), and `SetUnhandledExceptionFilter` / `UnhandledExceptionFilter`.
  - **Win32 / WOW64 (`windows32.rs`):** 32-bit collided SEH unwind (`EH_COLLIDED_UNWIND` / `EH_UNWINDING`), 32-bit VEH/SEH thunks, and expanded `user32`/`gdi32` GUI parity.
  - **Linux ABI (`linux.rs`):** `glibc ld.so` startup syscalls (`rseq` `334`/`386`, `clone3` `435`, `set_robust_list` `273`/`311`, `get_robust_list` `274`/`312`, `faccessat2` `439`, `arch_prctl` `158`, `set_tid_address` `218`/`258`, `pread64`/`pwrite64`, `mprotect`).
  - **ABI Layout Tests (`pure/abi_verify.rs`):** `RUNTIME_FUNCTION` (`12B`), `UNWIND_INFO` (`4B`), `EXCEPTION_RECORD32` (`80B`) / `EXCEPTION_RECORD64` (`152B`), `EXCEPTION_POINTERS32` (`8B`) / `EXCEPTION_POINTERS64` (`16B`), `struct clone_args` (`88B`), `struct robust_list_head` (`24B`/`12B`), and `struct rseq` (`32B`, align `32`).

## 3. What Is NOT Verified (Genuine External & Architectural Blockers)

- **`BLK-004` Graphics 3D / Vulkan / DXVK:** Zero 3D games or Vulkan/OpenGL/DirectX workloads are verified. `DrmCard` exposes `DRM_CAP_DUMB_BUFFER = 1` for 2D dumb buffers and `dxgi`/`d3d11` stubs return honest `DXGI_ERROR_UNSUPPORTED`, with no Vulkan 1.3 ICD, Mesa, DXVK, vkd3d-proton, or hardware 3D GPU driver present.
- **`BLK-005` .NET Managed Execution:** `dotnet_compat.rs` provides header/contract parsing only; CoreCLR PAL is not ported to HKOS user space.
- **`BLK-006` Physical Hardware & Wireless:** Bare-metal PCs, Wi-Fi (802.11), Bluetooth, printers, cameras, and physical GPUs are unverified (`hw_fallback.rs` provides graceful non-blocking fallback).
- **`BLK-007` Isolated Foreign Driver Host:** No isolated user-mode foreign driver host or IOMMU DMA enforcement exists for third-party `.sys` (WDM/KMDF) or `.ko` (Linux KPI) drivers.
- **`BLK-008` Unmodified Third-Party App/Game Fixtures:** Zero unmodified external Win32/Win64 GUI apps, Linux glibc desktop apps, or commercial games have been executed end-to-end in automated QEMU compatibility suites (`0` `IMPLEMENTED_VERIFIED`).

## 4. Next Steps

1. Investigate/stabilize the `test-storage` `storage-3` background `HKOS_PERSIST_SYNC` timing interaction if needed so `run-integration-tests.ps1` passes `22/22` in a single unattended pass.
2. Build and execute real guest ABI and unmodified third-party app fixtures in QEMU (`BLK-008`) to move tracked inventory items from `IMPLEMENTED_PARTIAL` to `IMPLEMENTED_VERIFIED`.
3. Keep `BLK-004`–`BLK-007` explicitly gated until CoreCLR PAL, Vulkan/3D ICD, IOMMU driver host, and bare-metal hardware qualification are implemented and tested.
