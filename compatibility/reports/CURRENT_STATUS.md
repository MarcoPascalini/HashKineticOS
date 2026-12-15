<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS Compatibility Current Status

**Version:** `0.1.19` (waves `0.1.17`–`0.1.19` / `0.1.20` prep)  
**Baseline Commit:** `f28e004` (`master`, following `be2e323` `v0.1.19`)  
**Report Policy:** Strictly observed results only. No untested application, game, driver, or hardware accelerator is claimed as verified.

## 1. Verified Build, Host & QEMU Test Baseline (`0.1.19` at `f28e004`)

- **ABI Verification (`compatibility/reports/ABI_REPORT.json`):** `66 passed, 0 failed, 0 ignored` across `8/8` suites (`abi_verify` 4, `pe::` 15, `linux_abi::` 17, `elf32::` 4, `dotnet_compat::` 13, `dx_compat::` 11, `drv_wdm::` 1, `drv_linux_kpi::` 1).
- **Conformance Suite (`compatibility/reports/CONFORMANCE_REPORT.json`):** `73 passed, 0 failed, 0 ignored` across `8/8` suites (`pe::` 15, `linux_abi::` 17, `elf32::` 4, `win_fmt::` 6, `compat_diag::` 7, `abi_verify::` 4, `hkpkg::tests::universal` 2, `tools/kernel-regressions` 18).
- **Regression Suite (`compatibility/reports/REGRESSION_REPORT.json`):** `27 passed, 0 failed, 0 ignored` across `2/2` suites (`tools/kernel-regressions` 18, `kernel compat_mgr::` 9).
- **QEMU Integration Suite (`compatibility/reports/INTEGRATION_REPORT.json`):** `4/4` suites passed (`test-boot.ps1`, `test-userspace.ps1`, `test-network.ps1`, `test-tcp.ps1`; 0 failed, 0 skipped).
- **Tracked Inventory (`compatibility/COMPATIBILITY_STATUS.json`):** `1,306` records across `19` inventory files (`1,116` `IMPLEMENTED_PARTIAL`, `139` `PROTOTYPE_ONLY`, `11` `STUBBED`, `13` `BLOCKED_EXTERNAL`, `27` `UNIMPLEMENTED`, `0` `IMPLEMENTED_VERIFIED`).

## 2. Subsystem Compatibility Status (`0.1.19`–`0.1.20`)

| Subsystem | Status | Grounded Evidence / Remaining Gaps |
| :--- | :--- | :--- |
| **Native HKOS ELF64 & Boot/Storage** | `VERIFIED_QEMU` | UEFI + Legacy BIOS BootInfo v2, HKFS2, SMP, VirtIO/AHCI/NVMe/xHCI/e1000, transactional `universal_installer.rs` (`hkpkg::tests::universal`), and `4/4` QEMU integration suites passing |
| **Win64 PE32+ (`windows.rs` / `windows_exports.rs`)** | `PARTIAL` | `677` exports in `windows_exports.rs` (including `162` `win32k` GUI thunks tracked in `windows64-win32k.json`). Open: full APC/alertable waits, full `OVERLAPPED` I/O, VEH, multithreaded DLL lifecycle (`BLK-001`) |
| **Win32 PE32 / WOW64 (`windows32.rs`)** | `PARTIAL` | Expanded to `118` `stdcall` APIs in `windows32.rs` with `TEB32`/`PEB32` initialization and loader notifications. Open: 32-bit `win32k` GUI thunks (`10` tracked entries) and full collided SEH unwind (`BLK-002`) |
| **Linux x86_64 & x32 (`linux.rs`)** | `PARTIAL` | `185+` syscall arms, x32 `X32_SYSCALL_BIT` translation (`translate_x32_syscall`), `DRM_CAP_DUMB_BUFFER = 1`, `/proc` UID gating, `/dev/random` entropy gating, `copy_file_range`, `flock`, `memfd_create` seals, `statfs`, `sync`/`utimensat`. Open: concurrent `MSG_PEEK` qualification, full `glibc ld.so` qualification (`BLK-003`) |
| **Linux i386 / ELF32 (`dispatch32` / `elf32.rs`)** | `PARTIAL` | `39` tracked i386 syscalls (`linux32-syscalls.json`), `PT_INTERP` dynamic linking, and `PT_TLS` setup verified by `elf32::` (`4/4`). Open: full 32-bit syscall/struct translation (`BLK-003`) |
| **.NET / DirectX / Vulkan / Games** | `CONTRACTS_ONLY` / `BLOCKED_EXTERNAL` | Clean-room parsers/contracts in `pure/dotnet_compat.rs` & `pure/dx_compat.rs`; zero managed apps or 3D games verified (`BLK-004`, `BLK-005`, `BLK-008`) |
| **Physical Hardware & Foreign Drivers** | `BLOCKED_EXTERNAL` | Physical bare-metal, Wi-Fi, Bluetooth, 3D GPUs, and unmodified `.sys`/`.ko` drivers are unverified (`BLK-006`, `BLK-007`) |
