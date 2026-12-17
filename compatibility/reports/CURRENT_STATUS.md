<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS Compatibility Current Status

**Version:** `0.1.30` (Wave 15, in-progress integration)  
**Previous Verified Baseline:** `e54e794` (`master`, `VERSION` = `0.1.29`, Wave 14)  
**Report Policy:** Strictly observed results only. No untested application, game, driver, or hardware accelerator is claimed as verified.

## 1. Observed Build, Inventory & Verification Results

- **Tracked Inventory (`compatibility/generate-inventory.ps1` at `0.1.30`):** `exit 0` (`1,566` records across `19` inventory files: `windows32-api.json` `225`, `windows64-api.json` `612`, `windows32-win32k.json` `35`, `windows64-win32k.json` `162`, `windows-wow64-api.json` `13`, `linux32-syscalls.json` `15`, `linux64-syscalls.json` `216`, `0` `IMPLEMENTED_VERIFIED`).
- **Wave 15 ABI Layout Unit Tests (`0.1.30`):** `20 passed, 0 failed, 0 ignored` (`cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/w15-abi abi_verify`, adding `RUNTIME_FUNCTION`, `UNWIND_INFO`, `EXCEPTION_RECORD32`/`64`, `EXCEPTION_POINTERS32`/`64`, `struct clone_args`, `struct robust_list_head`, and `struct rseq`).
- **Previous Full-Suite Baseline (`0.1.29` at `e54e794`, pending `0.1.30` re-verification):**
  - Kernel host unit tests: `699 passed, 0 failed, 2 ignored`; `cargo check --target x86_64-unknown-none` exited `0`; `python tools/gen-win-exports.py --check` passed.
  - `ABI_REPORT.json`: `80 passed, 0 failed, 0 ignored` (`8/8` suites); `CONFORMANCE_REPORT.json`: `87 passed, 0 failed, 0 ignored` (`8/8` suites); `REGRESSION_REPORT.json`: `27 passed, 0 failed, 0 ignored` (`2/2` suites).
  - QEMU Integration (`compatibility/run-integration-tests.ps1`): `22` suites run: `20` passed, `2` failed (`test-userspace` `memtest` 2043/2053 pages; `test-native-ext4-gate` missing `HKOS_MKE2FS` env var).
  - Performance (`PERFORMANCE_REPORT.json`): `PASSED` (`host_cargo_ms=56639`, `qemu_suites=22`, `qemu_total_ms=5498806`, `source_status=FAILED`).

## 2. Subsystem Compatibility Status (`0.1.30` Wave 15 Scope)

| Subsystem | Status | Grounded Evidence / Remaining Gaps |
| :--- | :--- | :--- |
| **Native HKOS ELF64 & Boot/Storage** | `VERIFIED_QEMU_WITH_2_OPEN_FAILURES_AT_0_1_29` | UEFI + Legacy BIOS BootInfo v2, HKFS2, SMP, VirtIO/AHCI/NVMe/xHCI/e1000, transactional `universal_installer.rs`. Wave 15 targets `test-userspace` `memtest` page recovery and self-contained `run-integration-tests.ps1` `22/22` gating (pending `0.1.30` QEMU run) |
| **Win64 PE32+ (`windows.rs` / `windows_exports.rs`)** | `PARTIAL` | `0.1.29` baseline + Wave 15 (`0.1.30`, `612` records): VEH/VCH (`AddVectoredExceptionHandler`, `AddVectoredContinueHandler`), x64 unwind (`RtlCaptureContext`, `RtlRestoreContext`, `RtlLookupFunctionEntry`, `RtlVirtualUnwind`, `RtlAddFunctionTable`, `RtlDeleteFunctionTable`, `RtlInstallFunctionTableCallback`, `RtlUnwindEx`), `SetUnhandledExceptionFilter`/`UnhandledExceptionFilter`, `abi_verify` `20/20`. Open: external app verification (`BLK-008`) |
| **Win32 PE32 / WOW64 (`windows32.rs`)** | `PARTIAL` | `0.1.29` baseline + Wave 15 (`0.1.30`, `225` `windows32-api` + `35` `windows32-win32k` + `13` `windows-wow64-api` records): 32-bit collided SEH unwind (`EH_COLLIDED_UNWIND`), 32-bit VEH/SEH thunks, and expanded `user32`/`gdi32` GUI parity. Open: external app verification (`BLK-008`) |
| **Linux x86_64 & x32 (`linux.rs`)** | `PARTIAL` | `0.1.29` baseline + Wave 15 (`0.1.30`, `216` x86_64 records): `glibc ld.so` startup syscalls (`rseq` `334`, `clone3` `435`, `set_robust_list` `273`, `get_robust_list` `274`, `faccessat2` `439`, `arch_prctl` `158`, `set_tid_address` `218`, `pread64`/`pwrite64`, `mprotect`). Open: external Linux app verification (`BLK-008`) |
| **Linux i386 / ELF32 (`dispatch32` / `elf32.rs`)** | `PARTIAL` | `0.1.29` baseline + Wave 15 (`0.1.30`, `15` records): i386 `rseq` (`386`), `clone3` (`435`), `set_robust_list` (`311`), `get_robust_list` (`312`), `faccessat2` (`439`), `set_tid_address` (`258`), `pread64`/`pwrite64` (`180`/`181`), `mprotect` (`125`). Open: full 32-bit translation & external app verification (`BLK-008`) |
| **.NET / DirectX / Vulkan / Games** | `CONTRACTS_ONLY` / `BLOCKED_EXTERNAL` | Clean-room parsers/contracts in `pure/dotnet_compat.rs` & `pure/dx_compat.rs`; `dxgi`/`d3d11` exports return honest `DXGI_ERROR_UNSUPPORTED`. Zero managed apps or 3D games verified (`BLK-004`, `BLK-005`, `BLK-008`) |
| **Physical Hardware & Foreign Drivers** | `BLOCKED_EXTERNAL` | Physical bare-metal, Wi-Fi, Bluetooth, 3D GPUs, and unmodified `.sys`/`.ko` drivers remain unverified (`BLK-006`, `BLK-007`) |
