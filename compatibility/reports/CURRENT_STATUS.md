<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS Compatibility Current Status

**Version:** `0.1.24` (Wave 9 verified)  
**Baseline Commit:** `577617b` (`master`, `VERSION` = `0.1.24`, following `0b38c0f` / `b911ee3` `v0.1.23`)  
**Report Policy:** Strictly observed results only. No untested application, game, driver, or hardware accelerator is claimed as verified.

## 1. Verified Build, Host & QEMU Test Baseline (`0.1.24` at `577617b`)

- **Kernel Host Unit Tests (`cargo test --manifest-path kernel/Cargo.toml --locked --lib`):** `685 passed, 0 failed, 2 ignored`; `cargo check --locked --target x86_64-unknown-none` exited `0`.
- **ABI Verification (`compatibility/reports/ABI_REPORT.json`):** `66 passed, 0 failed, 0 ignored` across `8/8` suites (`abi_verify` 4, `pe::` 15, `linux_abi::` 17, `elf32::` 4, `dotnet_compat::` 13, `dx_compat::` 11, `drv_wdm::` 1, `drv_linux_kpi::` 1).
- **Conformance Suite (`compatibility/reports/CONFORMANCE_REPORT.json`):** `73 passed, 0 failed, 0 ignored` across `8/8` suites (`pe::` 15, `linux_abi::` 17, `elf32::` 4, `win_fmt::` 6, `compat_diag::` 7, `abi_verify::` 4, `hkpkg::tests::universal` 2, `tools/kernel-regressions` 18).
- **Regression Suite (`compatibility/reports/REGRESSION_REPORT.json`):** `27 passed, 0 failed, 0 ignored` across `2/2` suites (`tools/kernel-regressions` 18, `kernel compat_mgr::` 9).
- **QEMU Integration Suite (`compatibility/reports/INTEGRATION_REPORT.json`, `0.1.24`):** `12/12` suites passed (`test-boot.ps1`, `test-userspace.ps1`, `test-network.ps1`, `test-tcp.ps1`, `test-m102.ps1`, `test-security.ps1`, `test-quota.ps1`, `test-storage.ps1`, `test-bios.ps1`, `test-safety.ps1`, `test-nvme.ps1`, `test-usb.ps1`; `0` failed, `0` skipped).
- **Performance Suite (`compatibility/reports/PERFORMANCE_REPORT.json`, `0.1.24`):** `PASSED` (`host_cargo_ms=658`, `qemu_suites=12`, `qemu_total_ms=1809263`, `11 passed, 0 failed` in `dx_compat::`).
- **Tracked Inventory (`compatibility/COMPATIBILITY_STATUS.json` at `0.1.24`):** `1,389` records across `19` inventory files (`1,230` `IMPLEMENTED_PARTIAL`, `139` `PROTOTYPE_ONLY`, `1` `STUBBED`, `13` `BLOCKED_EXTERNAL`, `6` `UNIMPLEMENTED`, `0` `IMPLEMENTED_VERIFIED`).

## 2. Subsystem Compatibility Status (`0.1.24`)

| Subsystem | Status | Grounded Evidence / Remaining Gaps |
| :--- | :--- | :--- |
| **Native HKOS ELF64 & Boot/Storage** | `VERIFIED_QEMU` (`0.1.24`) | UEFI + Legacy BIOS BootInfo v2, HKFS2, SMP, VirtIO/AHCI/NVMe/xHCI/e1000, transactional `universal_installer.rs` (`hkpkg::tests::universal`), `AUD-011` hybrid BIOS+UEFI ISO (`build-iso.ps1`), and `12/12` QEMU integration suites (including `test-nvme.ps1` and `test-usb.ps1`) passing at `0.1.24` |
| **Win64 PE32+ (`windows.rs` / `windows_exports.rs`)** | `PARTIAL` | `0.1.24` verified exports including `bcrypt.dll` (`BCryptGenRandom`), `version.dll` (`GetFileVersionInfo*`, `VerQueryValue*`), `dxgi.dll` (`CreateDXGIFactory*`, honest `DXGI_ERROR_UNSUPPORTED`), and `d3d11.dll` (`D3D11CreateDevice*`, honest `DXGI_ERROR_UNSUPPORTED`). Open: full APC/alertable waits, full `OVERLAPPED` I/O, multithreaded DLL lifecycle (`BLK-001`) |
| **Win32 PE32 / WOW64 (`windows32.rs`)** | `PARTIAL` | `0.1.24` `stdcall` APIs + `TEB32`/`PEB32` initialization + `ole32.dll`, `bcrypt.dll`, and `opengl32.dll` thunks. Open: full 32-bit `win32k` GUI parity and collided SEH unwind (`BLK-002`) |
| **Linux x86_64 & x32 (`linux.rs`)** | `PARTIAL` | `0.1.24` x86_64/x32 syscall dispatch, `DRM_CAP_DUMB_BUFFER = 1`, `/proc` UID gating, `/dev/random` entropy gating, and `AUD-013` `openat2` resolve-flag enforcement (`RESOLVE_NO_SYMLINKS`, `RESOLVE_BENEATH`, `RESOLVE_IN_ROOT`). Open: concurrent `MSG_PEEK` qualification, full `glibc ld.so` qualification (`BLK-003`) |
| **Linux i386 / ELF32 (`dispatch32` / `elf32.rs`)** | `PARTIAL` | `0.1.24` `dispatch32` + `PT_INTERP`/`PT_TLS` (`elf32::` `4/4`) + `AUD-013` `gettid`, `tkill`, `tgkill`, `close_range`, and `openat2` mappings. Open: full 32-bit syscall/struct translation (`BLK-003`) |
| **.NET / DirectX / Vulkan / Games** | `CONTRACTS_ONLY` / `BLOCKED_EXTERNAL` | Clean-room parsers/contracts in `pure/dotnet_compat.rs` & `pure/dx_compat.rs`; `dxgi`/`d3d11` exports return honest `DXGI_ERROR_UNSUPPORTED`. Zero managed apps or 3D games verified (`BLK-004`, `BLK-005`, `BLK-008`) |
| **Physical Hardware & Foreign Drivers** | `BLOCKED_EXTERNAL` | Physical bare-metal, Wi-Fi, Bluetooth, 3D GPUs, and unmodified `.sys`/`.ko` drivers remain unverified (`BLK-006`, `BLK-007`) |
