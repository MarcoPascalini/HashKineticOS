<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS Compatibility Current Status

**Version:** `0.1.29` (Wave 14 at `e54e794`, `master`)  
**Previous Verified Baseline:** `5e64b46` (`master`, `VERSION` = `0.1.28`, Wave 13)  
**Report Policy:** Strictly observed results only. No untested application, game, driver, or hardware accelerator is claimed as verified.

## 1. Observed Build, Inventory & Verification Results

- **Tracked Inventory (`compatibility/generate-inventory.ps1`):** `exit 0` (`1,565` records across `19` inventory files: `windows32-api.json` `225`, `windows64-api.json` `612`, `linux32-syscalls.json` `15`, `linux64-syscalls.json` `216`; `1,412` `IMPLEMENTED_PARTIAL`, `139` `PROTOTYPE_ONLY`, `13` `BLOCKED_EXTERNAL`, `1` `UNIMPLEMENTED`, `0` `IMPLEMENTED_VERIFIED`).
- **Kernel Host Unit Tests (`0.1.29` at `e54e794`):** `699 passed, 0 failed, 2 ignored` (`cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/v0129-ktest`); `cargo check --locked --target x86_64-unknown-none --target-dir ../target/v0129-final-kcheck` exited `0`; `python tools/gen-win-exports.py --check` reported `exports up to date`.
- **ABI Verification (`ABI_REPORT.json` at `0.1.29`):** `80 passed, 0 failed, 0 ignored` across `8/8` suites (`abi_verify` `18`, `pe::` `15`, `linux_abi::` `17`, `elf32::` `4`, `dotnet_compat::` `13`, `dx_compat::` `11`, `drv_wdm::` `1`, `drv_linux_kpi::` `1`).
- **Conformance Suite (`CONFORMANCE_REPORT.json` at `0.1.29`):** `87 passed, 0 failed, 0 ignored` across `8/8` suites (`pe` `15`, `linux_abi` `17`, `elf32` `4`, `win_fmt` `6`, `compat_diag` `7`, `abi_verify` `18`, `universal_installer` `2`, `kernel-regressions` `18`).
- **Regression Suite (`REGRESSION_REPORT.json` at `0.1.29`):** `27 passed, 0 failed, 0 ignored` across `2/2` suites (`18` `tools/kernel-regressions` + `9` `kernel compat_mgr`).
- **QEMU Integration (`compatibility/run-integration-tests.ps1` at `0.1.29`):** `22` suites run: `20` passed, `2` failed, `0` skipped (`INTEGRATION_REPORT.json` `FAILED`, exit `1`). Passed: `test-boot`, `test-network`, `test-tcp`, `test-m102`, `test-security`, `test-quota`, `test-storage`, `test-bios`, `test-safety`, `test-nvme`, `test-usb`, `test-nics`, `test-fault`, `test-page-fault`, `test-network-tools`, `test-double-fault`, `test-bad-boot-info`, `test-panic`, `test-kernel-fault`, `test-kernel-panic`. Failed: `test-userspace` (`memtest` recovered `2043` of `2053` pages -> `HKOS_USER_MEMORY_ERROR`) and `test-native-ext4-gate` (`KeyError: 'HKOS_MKE2FS'` host fixture env var unset).
- **Performance Suite (`PERFORMANCE_REPORT.json` at `0.1.29`):** `PASSED` (`host_cargo_ms=56639`, `dx_compat::` `11 passed, 0 failed, 0 ignored`, `qemu_suites=22`, `qemu_total_ms=5498806`, `source_status=FAILED` from `INTEGRATION_REPORT.json`).

## 2. Subsystem Compatibility Status (`0.1.29` Wave 14 Scope)

| Subsystem | Status | Grounded Evidence / Remaining Gaps |
| :--- | :--- | :--- |
| **Native HKOS ELF64 & Boot/Storage** | `VERIFIED_QEMU_WITH_2_OPEN_FAILURES` (`0.1.29`, `20/22` suites) | UEFI + Legacy BIOS BootInfo v2, HKFS2, SMP, VirtIO/AHCI/NVMe/xHCI/e1000, transactional `universal_installer.rs`, hybrid BIOS+UEFI ISO (`HashKineticOS-0.1.29-live.iso`), `20/22` QEMU suites passed (`test-userspace` `memtest` 2043/2053 leak check failed; `test-native-ext4-gate` failed on missing `HKOS_MKE2FS` env var) |
| **Win64 PE32+ (`windows.rs` / `windows_exports.rs`)** | `PARTIAL` | `0.1.28` baseline + Wave 14 (`0.1.29`, `612` records): `dbghelp`, `secur32`, `dnsapi`, `dwmapi`, `uxtheme` host-tested (`abi_verify` `18/18`, `pe::` `15/15`, `gen-win-exports.py --check` passed). Open: multithreaded DLL lifecycle & external app verification (`BLK-001`, `BLK-008`) |
| **Win32 PE32 / WOW64 (`windows32.rs`)** | `PARTIAL` | `0.1.28` baseline + Wave 14 (`0.1.29`, `225` records): `dwmapi`, `uxtheme`, `secur32`, `dbghelp` thunks. Open: full collided SEH unwind & external app verification (`BLK-002`, `BLK-008`) |
| **Linux x86_64 & x32 (`linux.rs`)** | `PARTIAL` | `0.1.28` baseline + Wave 14 (`0.1.29`, `216` x86_64 records): `sched_getaffinity` (`204`), `sched_setaffinity` (`203`), `prlimit64` (`302`), `getrusage` (`98`), `splice` (`275`). Open: full `glibc ld.so` qualification & external Linux app verification (`BLK-003`, `BLK-008`) |
| **Linux i386 / ELF32 (`dispatch32` / `elf32.rs`)** | `PARTIAL` | `0.1.28` baseline + Wave 14 (`0.1.29`, `15` records): i386 `getrusage` (`77`), `sched_setaffinity` (`241`), `sched_getaffinity` (`242`), `splice` (`313`), `prlimit64` (`340`). Open: full 32-bit syscall/struct translation (`BLK-003`, `BLK-008`) |
| **.NET / DirectX / Vulkan / Games** | `CONTRACTS_ONLY` / `BLOCKED_EXTERNAL` | Clean-room parsers/contracts in `pure/dotnet_compat.rs` & `pure/dx_compat.rs`; `dxgi`/`d3d11` exports return honest `DXGI_ERROR_UNSUPPORTED`. Zero managed apps or 3D games verified (`BLK-004`, `BLK-005`, `BLK-008`) |
| **Physical Hardware & Foreign Drivers** | `BLOCKED_EXTERNAL` | Physical bare-metal, Wi-Fi, Bluetooth, 3D GPUs, and unmodified `.sys`/`.ko` drivers remain unverified (`BLK-006`, `BLK-007`) |
