<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS Compatibility Current Status

**Version:** `0.1.30` (Wave 15, verified at `b813505`)  
**Previous Verified Baseline:** `e54e794` (`master`, `VERSION` = `0.1.29`, Wave 14)  
**Report Policy:** Strictly observed results only. No untested application, game, driver, or hardware accelerator is claimed as verified.

## 1. Observed Build, Inventory & Verification Results

- **Tracked Inventory (`compatibility/generate-inventory.ps1` at `0.1.30`):** `exit 0` (`1,597` records across `19` inventory files: `windows32-api.json` `228`, `windows64-api.json` `618`, `windows32-win32k.json` `50`, `windows64-win32k.json` `162`, `windows-wow64-api.json` `16`, `linux32-syscalls.json` `19`, `linux64-syscalls.json` `216`, `0` `IMPLEMENTED_VERIFIED`).
- **Tickets & Dependency Graph (`0.1.30`):** `27` tickets (`COMPATIBILITY_TICKETS.json`), `19` nodes / `17` edges (`API_DEPENDENCY_GRAPH.json`).
- **Kernel Host & Target Checks (`0.1.30` at `b813505`):**
  - Kernel host unit tests (`cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/v0130-ktest`): `701 passed, 0 failed, 2 ignored`.
  - Bare-metal kernel check (`cargo check --locked --target x86_64-unknown-none --target-dir ../target/v0130-final-kcheck`): exited `0`.
  - Win64 export table check (`python tools/gen-win-exports.py --check`): `exports up to date` (exited `0`).
  - `ABI_REPORT.json`: `82 passed, 0 failed, 0 ignored` (`8/8` suites); `CONFORMANCE_REPORT.json`: `89 passed, 0 failed, 0 ignored` (`8/8` suites); `REGRESSION_REPORT.json`: `27 passed, 0 failed, 0 ignored` (`2/2` suites: 18 `tools/kernel-regressions` + 9 `compat_mgr`).
- **QEMU Integration (`compatibility/run-integration-tests.ps1` at `b813505`):** `22` suites run: `21` passed (including `test-userspace`), `1` failed (`test-storage` `storage-3` missed `mode=600` during concurrent background `HKOS_PERSIST_SYNC`). On subsequent `test-storage.ps1 -NoBuild` re-run against the same `b813505` code, all `8/8` subtests (`storage-1`..`storage-legacy-invalid`) passed.
- **Performance (`PERFORMANCE_REPORT.json` at `0.1.30`):** `PASSED` (`host_cargo_ms=60532`, `qemu_suites=22`, `qemu_total_ms=5104310`, `11 passed, 0 failed` in `dx_compat::`, `source_status=FAILED` reflecting `INTEGRATION_REPORT.json`).

## 2. Subsystem Compatibility Status (`0.1.30` Wave 15 Scope)

| Subsystem | Status | Grounded Evidence / Remaining Gaps |
| :--- | :--- | :--- |
| **Native HKOS ELF64 & Boot/Storage** | `VERIFIED_QEMU_21_OF_22_PLUS_STORAGE_RERUN` | UEFI + Legacy BIOS BootInfo v2, HKFS2, SMP, VirtIO/AHCI/NVMe/xHCI/e1000, transactional `universal_installer.rs`. `test-userspace` (`memtest`) passed; `21/22` passed in `run-integration-tests.ps1` and `test-storage.ps1 -NoBuild` passed `8/8` on re-run |
| **Win64 PE32+ (`windows.rs` / `windows_exports.rs`)** | `PARTIAL` | Wave 15 (`0.1.30`, `618` records): VEH/VCH (`AddVectoredExceptionHandler`, `AddVectoredContinueHandler`), x64 unwind (`RtlCaptureContext`, `RtlRestoreContext`, `RtlLookupFunctionEntry`, `RtlVirtualUnwind`, `RtlAddFunctionTable`, `RtlDeleteFunctionTable`, `RtlInstallFunctionTableCallback`, `RtlUnwindEx`), `SetUnhandledExceptionFilter`/`UnhandledExceptionFilter`, `abi_verify` `20/20`. Open: external app verification (`BLK-008`) |
| **Win32 PE32 / WOW64 (`windows32.rs`)** | `PARTIAL` | Wave 15 (`0.1.30`, `228` `windows32-api` + `50` `windows32-win32k` + `16` `windows-wow64-api` records): 32-bit collided SEH unwind (`EH_COLLIDED_UNWIND`), 32-bit VEH/SEH thunks, and expanded `user32`/`gdi32` GUI parity. Open: external app verification (`BLK-008`) |
| **Linux x86_64 & x32 (`linux.rs`)** | `PARTIAL` | Wave 15 (`0.1.30`, `216` x86_64 records): `glibc ld.so` startup syscalls (`rseq` `334`, `clone3` `435`, `set_robust_list` `273`, `get_robust_list` `274`, `faccessat2` `439`, `arch_prctl` `158`, `set_tid_address` `218`, `pread64`/`pwrite64`, `mprotect`). Open: external Linux app verification (`BLK-008`) |
| **Linux i386 / ELF32 (`dispatch32` / `elf32.rs`)** | `PARTIAL` | Wave 15 (`0.1.30`, `19` records): i386 `rseq` (`386`), `clone3` (`435`), `set_robust_list` (`311`), `get_robust_list` (`312`), `faccessat2` (`439`), `set_tid_address` (`258`), `pread64`/`pwrite64` (`180`/`181`), `mprotect` (`125`). Open: full 32-bit translation & external app verification (`BLK-008`) |
| **.NET / DirectX / Vulkan / Games** | `CONTRACTS_ONLY` / `BLOCKED_EXTERNAL` | Clean-room parsers/contracts in `pure/dotnet_compat.rs` & `pure/dx_compat.rs`; `dxgi`/`d3d11` exports return honest `DXGI_ERROR_UNSUPPORTED`. Zero managed apps or 3D games verified (`BLK-004`, `BLK-005`, `BLK-008`) |
| **Physical Hardware & Foreign Drivers** | `BLOCKED_EXTERNAL` | Physical bare-metal, Wi-Fi, Bluetooth, 3D GPUs, and unmodified `.sys`/`.ko` drivers remain unverified (`BLK-006`, `BLK-007`) |
