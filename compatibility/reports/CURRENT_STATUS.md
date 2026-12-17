<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS Compatibility Current Status

**Version:** `0.1.29` (Wave 14 in progress; last fully verified baseline `0.1.28` Wave 13 at `5e64b46`)  
**Previous Verified Baseline:** `5e64b46` (`master`, `VERSION` = `0.1.28`, Wave 13)  
**Report Policy:** Strictly observed results only. No untested application, game, driver, or hardware accelerator is claimed as verified.

## 1. Observed Build, Inventory & Verification Results

- **Tracked Inventory (`compatibility/generate-inventory.ps1` for Wave 14):** `exit 0` (`1,527` records across `19` inventory files on current `0.1.28` kernel sources; Wave 14 Win64/Win32/Linux scanners added and ready for Wave 14 kernel re-scan; `0` `IMPLEMENTED_VERIFIED`).
- **Last Verified Kernel Host Unit Tests (`0.1.28` at `5e64b46`):** `697 passed, 0 failed, 2 ignored` (`cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/v0128-ktest`); `cargo check --locked --target x86_64-unknown-none --target-dir ../target/v0128-final-kcheck` exited `0`; `python tools/gen-win-exports.py --check` reported `exports up to date`.
- **Last Verified ABI Verification (`ABI_REPORT.json` at `0.1.28`):** `78 passed, 0 failed, 0 ignored` across `8/8` suites (`abi_verify` `16`, `pe::` `15`, `linux_abi::` `17`, `elf32::` `4`, `dotnet_compat::` `13`, `dx_compat::` `11`, `drv_wdm::` `1`, `drv_linux_kpi::` `1`).
- **Last Verified Conformance Suite (`CONFORMANCE_REPORT.json` at `0.1.28`):** `85 passed, 0 failed, 0 ignored` across `8/8` suites (`pe` `15`, `linux_abi` `17`, `elf32` `4`, `win_fmt` `6`, `compat_diag` `7`, `abi_verify` `16`, `universal_installer` `2`, `kernel-regressions` `18`).
- **Last Verified Regression Suite (`REGRESSION_REPORT.json` at `0.1.28`):** `27 passed, 0 failed, 0 ignored` across `2/2` suites (`18` `tools/kernel-regressions` + `9` `kernel compat_mgr`).
- **QEMU Integration (`compatibility/run-integration-tests.ps1`):** Configured for `22` deterministic QEMU suites (expanded from `20` to `22` by adding `test-kernel-panic.ps1` and `test-native-ext4-gate.ps1`); last full run at `0.1.28` passed `20/20` suites (`0` failed, `0` skipped).
- **Last Verified Performance Suite (`PERFORMANCE_REPORT.json` at `0.1.28`):** `PASSED` (`host_cargo_ms=53149`, `dx_compat::` `11 passed, 0 failed, 0 ignored`, `qemu_suites=20`, `qemu_total_ms=3801204`).

## 2. Subsystem Compatibility Status (`0.1.29` Wave 14 Scope)

| Subsystem | Status | Grounded Evidence / Remaining Gaps |
| :--- | :--- | :--- |
| **Native HKOS ELF64 & Boot/Storage** | `VERIFIED_QEMU` (`0.1.28`, `20/20` suites; `22` configured) | UEFI + Legacy BIOS BootInfo v2, HKFS2, SMP, VirtIO/AHCI/NVMe/xHCI/e1000, transactional `universal_installer.rs`, hybrid BIOS+UEFI ISO (`HashKineticOS-0.1.28-live.iso`), and `22` configured QEMU suites (`test-kernel-panic.ps1` and `test-native-ext4-gate.ps1` added for `0.1.29`) |
| **Win64 PE32+ (`windows.rs` / `windows_exports.rs`)** | `PARTIAL` | `0.1.28` baseline (`iphlpapi`, `userenv`, `psapi`, `crypt32`, `592` records) + Wave 14 (`0.1.29`) target scope: `dbghelp`, `secur32`, `dnsapi`, `dwmapi`, `uxtheme` (pending Wave 14 full verification). Open: multithreaded DLL lifecycle & external app verification (`BLK-001`, `BLK-008`) |
| **Win32 PE32 / WOW64 (`windows32.rs`)** | `PARTIAL` | `0.1.28` baseline (`psapi`, `iphlpapi`, `userenv`, `version` thunks, `210` records) + Wave 14 (`0.1.29`) target scope: `dwmapi`, `uxtheme`, `secur32`, `dbghelp` thunks (pending Wave 14 full verification). Open: full collided SEH unwind & external app verification (`BLK-002`, `BLK-008`) |
| **Linux x86_64 & x32 (`linux.rs`)** | `PARTIAL` | `0.1.28` baseline (`xattr`, `flock`, `fadvise64`, `fallocate`, `214` records) + Wave 14 (`0.1.29`) target scope: `sched_getaffinity` (`204`), `sched_setaffinity` (`203`), `prlimit64` (`302`), `getrusage` (`98`), `splice` (`275`) (pending Wave 14 full verification). Open: full `glibc ld.so` qualification & external Linux app verification (`BLK-003`, `BLK-008`) |
| **Linux i386 / ELF32 (`dispatch32` / `elf32.rs`)** | `PARTIAL` | `0.1.28` baseline (`14` records) + Wave 14 (`0.1.29`) target scope: i386 `getrusage` (`77`), `sched_setaffinity` (`241`), `sched_getaffinity` (`242`), `splice` (`313`), `prlimit64` (`340`) inventory naming and syscall translation. Open: full 32-bit syscall/struct translation (`BLK-003`, `BLK-008`) |
| **.NET / DirectX / Vulkan / Games** | `CONTRACTS_ONLY` / `BLOCKED_EXTERNAL` | Clean-room parsers/contracts in `pure/dotnet_compat.rs` & `pure/dx_compat.rs`; `dxgi`/`d3d11` exports return honest `DXGI_ERROR_UNSUPPORTED`. Zero managed apps or 3D games verified (`BLK-004`, `BLK-005`, `BLK-008`) |
| **Physical Hardware & Foreign Drivers** | `BLOCKED_EXTERNAL` | Physical bare-metal, Wi-Fi, Bluetooth, 3D GPUs, and unmodified `.sys`/`.ko` drivers remain unverified (`BLK-006`, `BLK-007`) |
