<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS 0.1.30 Compatibility Release Report (Wave 15)

**Target:** `0.1.30` Wave 15 (in-progress integration; previous verified full-suite baseline `0.1.29` Wave 14 at `e54e794`)  
**Verdict:** **NOT READY FOR UNIVERSAL THIRD-PARTY APP / GAME / HARDWARE CLAIMS** — Wave 15 (`0.1.30`) ABI layout verification (`abi_verify` `20/20`) and inventory generation (`1,566` records, exit `0`) passed; full-suite host, conformance, regression, and QEMU integration re-verification for `0.1.30` is pending, while `BLK-004`..`BLK-008` remain **OPEN / UNVERIFIED**.

## 1. Observed Checks

- **Wave 15 Tracked Inventory (`compatibility/generate-inventory.ps1` at `0.1.30`):** `exit 0`, `1,566` records across `19` inventory files (`windows32-api.json` `225`, `windows64-api.json` `612`, `windows32-win32k.json` `35`, `windows64-win32k.json` `162`, `windows-wow64-api.json` `13`, `linux32-syscalls.json` `15`, `linux64-syscalls.json` `216`; `0` `IMPLEMENTED_VERIFIED`).
- **Wave 15 ABI Layout Unit Tests (`0.1.30`):** `cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/w15-abi abi_verify` (`20 passed, 0 failed, 0 ignored`).
- **Previous Full-Suite Baseline (`0.1.29` at `e54e794`):** `699` kernel host unit tests passed, `cargo check --target x86_64-unknown-none` exited `0`, `ABI_REPORT.json` `80/80`, `CONFORMANCE_REPORT.json` `87/87`, `REGRESSION_REPORT.json` `27/27`, `run-integration-tests.ps1` `20/22` (`test-userspace` `memtest` 2043/2053; `test-native-ext4-gate` missing `HKOS_MKE2FS`).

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

1. Complete Wave 15 (`0.1.30`) full-suite host, ABI, conformance, regression, and `22/22` QEMU integration verification (including `test-userspace` `memtest`).
2. Build and execute real guest ABI and unmodified third-party app fixtures in QEMU (`BLK-008`) to move tracked inventory items from `IMPLEMENTED_PARTIAL` to `IMPLEMENTED_VERIFIED`.
3. Keep `BLK-004`–`BLK-007` explicitly gated until CoreCLR PAL, Vulkan/3D ICD, IOMMU driver host, and bare-metal hardware qualification are implemented and tested.
