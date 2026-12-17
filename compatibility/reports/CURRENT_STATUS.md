<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS Compatibility Current Status

**Version:** `0.1.28` (Wave 13 verified at `5e64b46`; previous verified baseline `0.1.27` Wave 12 at `b295f3d` / `292ab6f`)  
**Previous Verified Baseline:** `b295f3d` (`master`, `VERSION` = `0.1.27`, Wave 12)  
**Report Policy:** Strictly observed results only. No untested application, game, driver, or hardware accelerator is claimed as verified.

## 1. Observed Build, Inventory & Verification Results

- **Tracked Inventory (`compatibility/generate-inventory.ps1` at `0.1.28`):** `exit 0`, `1,527` records across `19` inventory files (`windows32-api.json` `210`, `windows64-api.json` `592`, `linux64-syscalls.json` `214`; `0` `IMPLEMENTED_VERIFIED`).
- **Kernel Host Unit Tests (`0.1.28` at `5e64b46`):** `697 passed, 0 failed, 2 ignored` (`cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/v0128-ktest`); `cargo check --locked --target x86_64-unknown-none --target-dir ../target/v0128-final-kcheck` exited `0`; `python tools/gen-win-exports.py --check` reported `exports up to date`.
- **ABI Verification (`ABI_REPORT.json` at `0.1.28`):** `78 passed, 0 failed, 0 ignored` across `8/8` suites (`abi_verify` `16`, `pe::` `15`, `linux_abi::` `17`, `elf32::` `4`, `dotnet_compat::` `13`, `dx_compat::` `11`, `drv_wdm::` `1`, `drv_linux_kpi::` `1`).
- **Conformance Suite (`CONFORMANCE_REPORT.json` at `0.1.28`):** `85 passed, 0 failed, 0 ignored` across `8/8` suites (`pe` `15`, `linux_abi` `17`, `elf32` `4`, `win_fmt` `6`, `compat_diag` `7`, `abi_verify` `16`, `universal_installer` `2`, `kernel-regressions` `18`).
- **Regression Suite (`REGRESSION_REPORT.json` at `0.1.28`):** `27 passed, 0 failed, 0 ignored` across `2/2` suites (`18` `tools/kernel-regressions` + `9` `kernel compat_mgr`).
- **QEMU Integration (`INTEGRATION_REPORT.json` at `0.1.28`):** `PASSED` (`20/20` suites passed, `0` failed, `0` skipped — including newly added `test-panic.ps1` and `test-kernel-fault.ps1`).
- **Performance Suite (`PERFORMANCE_REPORT.json` at `0.1.28`):** `PASSED` (`host_cargo_ms=53149`, `dx_compat::` `11 passed, 0 failed, 0 ignored`, `qemu_suites=20`, `qemu_total_ms=3801204`).

## 2. Subsystem Compatibility Status (`0.1.28` Wave 13)

| Subsystem | Status | Grounded Evidence / Remaining Gaps |
| :--- | :--- | :--- |
| **Native HKOS ELF64 & Boot/Storage** | `VERIFIED_QEMU` (`0.1.28`, `20/20` suites) | UEFI + Legacy BIOS BootInfo v2, HKFS2, SMP, VirtIO/AHCI/NVMe/xHCI/e1000, transactional `universal_installer.rs`, hybrid BIOS+UEFI ISO (`HashKineticOS-0.1.28-live.iso`, `167.54 MiB`), and `20/20` QEMU suites (`test-panic.ps1`, `test-kernel-fault.ps1` included) |
| **Win64 PE32+ (`windows.rs` / `windows_exports.rs`)** | `PARTIAL` | `0.1.27` Job Objects, Tokens/SIDs, Waitable Timers, APC/alertable waits, `OVERLAPPED` async I/O, COM vtables, `SRWLock`/`ConditionVariable`, IOCP/NamedPipe + Wave 13 (`0.1.28`) `iphlpapi`, `userenv`, `psapi`, and `crypt32` (`windows64-api.json` `592` records). Open: multithreaded DLL lifecycle & external app verification (`BLK-001`, `BLK-008`) |
| **Win32 PE32 / WOW64 (`windows32.rs`)** | `PARTIAL` | `0.1.27` `stdcall` APIs + `TEB32`/`PEB32` + SEH/WOW64/GUI + Wave 13 (`0.1.28`) `psapi`, `iphlpapi`, `userenv`, and `version` thunks (`windows32-api.json` `210` records). Open: full collided SEH unwind & external app verification (`BLK-002`, `BLK-008`) |
| **Linux x86_64 & x32 (`linux.rs`)** | `PARTIAL` | `0.1.27` `sendmmsg`/`recvmmsg`, `prctl`, `seccomp`, `MSG_PEEK`, x32 `512..=547`, `memfd_create`/`copy_file_range`/`statx` + Wave 13 (`0.1.28`) `xattr` (`188..=199`), `flock` (`73`), `fadvise64` (`221`), and `fallocate` (`285`) (`linux64-syscalls.json` `214` records). Open: full `glibc ld.so` qualification & external Linux app verification (`BLK-003`, `BLK-008`) |
| **Linux i386 / ELF32 (`dispatch32` / `elf32.rs`)** | `PARTIAL` | `0.1.27` `time64`, `statx`, `recvmmsg`, `sendmmsg`, `seccomp` + Wave 13 (`0.1.28`) i386 `flock` (`143`), `xattr` (`226..237`), `fadvise64` (`250`), `fallocate` (`324`) inventory naming (`linux32-syscalls.json` `14` records). Open: full 32-bit syscall/struct translation (`BLK-003`, `BLK-008`) |
| **.NET / DirectX / Vulkan / Games** | `CONTRACTS_ONLY` / `BLOCKED_EXTERNAL` | Clean-room parsers/contracts in `pure/dotnet_compat.rs` & `pure/dx_compat.rs`; `dxgi`/`d3d11` exports return honest `DXGI_ERROR_UNSUPPORTED`. Zero managed apps or 3D games verified (`BLK-004`, `BLK-005`, `BLK-008`) |
| **Physical Hardware & Foreign Drivers** | `BLOCKED_EXTERNAL` | Physical bare-metal, Wi-Fi, Bluetooth, 3D GPUs, and unmodified `.sys`/`.ko` drivers remain unverified (`BLK-006`, `BLK-007`) |
