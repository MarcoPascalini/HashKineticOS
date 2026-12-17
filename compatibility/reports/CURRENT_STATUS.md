<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS Compatibility Current Status

**Version:** `0.1.27` (Wave 12 in-progress; verified baseline `0.1.26` Wave 11 at `96e21e0`)  
**Previous Verified Baseline:** `96e21e0` (`master`, `VERSION` = `0.1.26`, Wave 11)  
**Report Policy:** Strictly observed results only. No untested application, game, driver, or hardware accelerator is claimed as verified.

## 1. Observed Build, Inventory & Verification Results (`0.1.26` Verified Baseline at `96e21e0`)

- **Tracked Inventory (`compatibility/generate-inventory.ps1` at `0.1.26`):** `exit 0`, `1,435` records across `19` inventory files (`windows32-api.json` `180`, `windows64-api.json` `549`, `linux64-syscalls.json` `198`; `1,282` `IMPLEMENTED_PARTIAL`, `139` `PROTOTYPE_ONLY`, `0` `STUBBED`, `13` `BLOCKED_EXTERNAL`, `1` `UNIMPLEMENTED`, `0` `IMPLEMENTED_VERIFIED`).
- **Kernel Host Unit Tests:** `692 passed, 0 failed, 2 ignored` (`cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/v0126-ktest`); `cargo check --locked --target x86_64-unknown-none --target-dir ../target/v0126-final-kcheck` exited `0`; `python tools/gen-win-exports.py --check` reported `exports up to date`.
- **ABI Verification (`ABI_REPORT.json`):** `73 passed, 0 failed, 0 ignored` across `8/8` suites (`abi_verify` `11`, `pe::` `15`, `linux_abi::` `17`, `elf32::` `4`, `dotnet_compat::` `13`, `dx_compat::` `11`, `drv_wdm::` `1`, `drv_linux_kpi::` `1`).
- **Conformance Suite (`CONFORMANCE_REPORT.json`):** `80 passed, 0 failed, 0 ignored` across `8/8` suites (`pe` `15`, `linux_abi` `17`, `elf32` `4`, `win_fmt` `6`, `compat_diag` `7`, `abi_verify` `11`, `universal_installer` `2`, `kernel-regressions` `18`).
- **Regression Suite (`REGRESSION_REPORT.json`):** `27 passed, 0 failed, 0 ignored` across `2/2` suites (`18` `tools/kernel-regressions` + `9` `kernel compat_mgr`).
- **QEMU Integration (`INTEGRATION_REPORT.json` at `0.1.26`):** `PASSED` (`16/16` suites passed, `0` failed, `0` skipped: `test-boot`, `test-userspace`, `test-network`, `test-tcp`, `test-m102`, `test-security`, `test-quota`, `test-storage`, `test-bios`, `test-safety`, `test-nvme`, `test-usb`, `test-nics` [5/5 NIC models], `test-fault`, `test-page-fault`, `test-network-tools`). Runner (`compatibility/run-integration-tests.ps1`) is now expanded to `18` suites for Wave 12 (`0.1.27`) by adding `test-double-fault.ps1` and `test-bad-boot-info.ps1` (both `no_build = $false`); `18/18` QEMU execution is pending post-merge `0.1.27` verification.
- **Performance Suite (`PERFORMANCE_REPORT.json` at `0.1.26`):** `PASSED` (`host_cargo_ms=79237`, `dx_compat::` `11 passed, 0 failed, 0 ignored`, `qemu_suites=16`, `qemu_total_ms=2950436`).

## 2. Subsystem Compatibility Status (`0.1.27` Wave 12 Scope)

| Subsystem | Status | Grounded Evidence / Remaining Gaps |
| :--- | :--- | :--- |
| **Native HKOS ELF64 & Boot/Storage** | `VERIFIED_QEMU` (`0.1.26`, `16/16` suites; `18` configured for `0.1.27`) | UEFI + Legacy BIOS BootInfo v2, HKFS2, SMP, VirtIO/AHCI/NVMe/xHCI/e1000, transactional `universal_installer.rs`, `AUD-011` hybrid BIOS+UEFI ISO (`HashKineticOS-0.1.26-live.iso`, `168.00 MiB`); `run-integration-tests.ps1` expanded to `18` suites (`+test-double-fault.ps1`, `+test-bad-boot-info.ps1`) |
| **Win64 PE32+ (`windows.rs` / `windows_exports.rs`)** | `PARTIAL` | `0.1.26` APC/alertable waits, `OVERLAPPED` async I/O, concrete COM vtables, `SRWLock`/`ConditionVariable`, IOCP/NamedPipe + Wave 12 (`0.1.27` scope) Job Objects, Tokens/SIDs, and Waitable Timers (`generate-inventory.ps1` updated to scan Wave 12 exports). Open: multithreaded DLL lifecycle & external app verification (`BLK-001`, `BLK-008`) |
| **Win32 PE32 / WOW64 (`windows32.rs`)** | `PARTIAL` | `0.1.26` `stdcall` APIs + `TEB32`/`PEB32` + SEH/WOW64/GUI + `APIS` `218` entries + Wave 12 (`0.1.27` scope) `advapi32` security/token thunks, WaitableTimer/IOCP thunks, and `shlwapi`/`shell32` path helpers (`generate-inventory.ps1` updated to classify `advapi32`, `shlwapi`, and `SHGetKnownFolderPath`). Open: full collided SEH unwind & external app verification (`BLK-002`, `BLK-008`) |
| **Linux x86_64 & x32 (`linux.rs`)** | `PARTIAL` | `0.1.26` `MSG_PEEK` + x32 `512..=547` + `memfd_create`/`copy_file_range`/`statx` + Wave 12 (`0.1.27` scope) `sendmmsg`/`recvmmsg`, `prctl`, and `seccomp` (`generate-inventory.ps1` updated to name `157` `prctl`, `299` `recvmmsg`, `307` `sendmmsg`, `317` `seccomp`). Open: full `glibc ld.so` qualification & external Linux app verification (`BLK-003`, `BLK-008`) |
| **Linux i386 / ELF32 (`dispatch32` / `elf32.rs`)** | `PARTIAL` | `0.1.26` `time64` & `statx` (`383 => 332`) mappings + Wave 12 (`0.1.27` scope) i386 `recvmmsg` (`337`), `sendmmsg` (`345`), `seccomp` (`354`) inventory naming. Open: full 32-bit syscall/struct translation (`BLK-003`, `BLK-008`) |
| **.NET / DirectX / Vulkan / Games** | `CONTRACTS_ONLY` / `BLOCKED_EXTERNAL` | Clean-room parsers/contracts in `pure/dotnet_compat.rs` & `pure/dx_compat.rs`; `dxgi`/`d3d11` exports return honest `DXGI_ERROR_UNSUPPORTED`. Zero managed apps or 3D games verified (`BLK-004`, `BLK-005`, `BLK-008`) |
| **Physical Hardware & Foreign Drivers** | `BLOCKED_EXTERNAL` | Physical bare-metal, Wi-Fi, Bluetooth, 3D GPUs, and unmodified `.sys`/`.ko` drivers remain unverified (`BLK-006`, `BLK-007`) |
