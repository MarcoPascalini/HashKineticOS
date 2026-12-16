<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS Compatibility Current Status

**Version:** `0.1.25` (Wave 10 scope; last full verified baseline: `0.1.24` at `577617b`)  
**Baseline Commit:** `577617b` (`master`, `VERSION` = `0.1.24`, Wave 10 `0.1.25` changes in progress / pending full QEMU verification)  
**Report Policy:** Strictly observed results only. No untested application, game, driver, or hardware accelerator is claimed as verified.

## 1. Verified Build, Host & QEMU Test Baseline (`0.1.24` at `577617b` + Wave 10 Tooling)

- **Kernel Host Unit Tests (`cargo test --manifest-path kernel/Cargo.toml --locked --lib`, `0.1.24` baseline):** `685 passed, 0 failed, 2 ignored`; `cargo check --locked --target x86_64-unknown-none` exited `0`.
- **ABI Verification (`compatibility/reports/ABI_REPORT.json`, `0.1.24` baseline):** `66 passed, 0 failed, 0 ignored` across `8/8` suites (`abi_verify` 4, `pe::` 15, `linux_abi::` 17, `elf32::` 4, `dotnet_compat::` 13, `dx_compat::` 11, `drv_wdm::` 1, `drv_linux_kpi::` 1).
- **Conformance Suite (`compatibility/reports/CONFORMANCE_REPORT.json`, `0.1.24` baseline):** `73 passed, 0 failed, 0 ignored` across `8/8` suites (`pe::` 15, `linux_abi::` 17, `elf32::` 4, `win_fmt::` 6, `compat_diag::` 7, `abi_verify::` 4, `hkpkg::tests::universal` 2, `tools/kernel-regressions` 18).
- **Regression Suite (`compatibility/reports/REGRESSION_REPORT.json`, `0.1.24` baseline):** `27 passed, 0 failed, 0 ignored` across `2/2` suites (`tools/kernel-regressions` 18, `kernel compat_mgr::` 9).
- **QEMU Integration Suite (`compatibility/reports/INTEGRATION_REPORT.json`, `0.1.24` baseline; `14`-suite runner configured for `0.1.25`):** `12/12` suites passed at `0.1.24` (`test-boot.ps1`, `test-userspace.ps1`, `test-network.ps1`, `test-tcp.ps1`, `test-m102.ps1`, `test-security.ps1`, `test-quota.ps1`, `test-storage.ps1`, `test-bios.ps1`, `test-safety.ps1`, `test-nvme.ps1`, `test-usb.ps1`). `compatibility/run-integration-tests.ps1` is now expanded to `14` suites by adding `test-nics.ps1` and `test-fault.ps1` (pending full `0.1.25` QEMU run).
- **Performance Suite (`compatibility/reports/PERFORMANCE_REPORT.json`, `0.1.24` baseline):** `PASSED` (`host_cargo_ms=658`, `qemu_suites=12`, `qemu_total_ms=1809263`, `11 passed, 0 failed` in `dx_compat::`).
- **Tracked Inventory (`compatibility/generate-inventory.ps1`, Wave 10 scan):** `generate-inventory.ps1` updated for Wave 10 Win64 APC/`OVERLAPPED`/COM, Win32 WOW64/SEH/GUI, and Linux x32/i386 `time64` scans and verified (`exit 0`, `1,391` records in pre-merge scan across `19` inventory files; `0` `IMPLEMENTED_VERIFIED` until real guest/app fixtures run under `BLK-008`).

## 2. Subsystem Compatibility Status (`0.1.25` Wave 10 Scope)

| Subsystem | Status | Grounded Evidence / Remaining Gaps |
| :--- | :--- | :--- |
| **Native HKOS ELF64 & Boot/Storage** | `VERIFIED_QEMU` (`0.1.24`), `14`-suite runner ready (`0.1.25`) | UEFI + Legacy BIOS BootInfo v2, HKFS2, SMP, VirtIO/AHCI/NVMe/xHCI/e1000, transactional `universal_installer.rs`, `AUD-011` hybrid BIOS+UEFI ISO, `12/12` QEMU suites passed at `0.1.24`; `run-integration-tests.ps1` expanded to `14` suites (`+test-nics.ps1`, `+test-fault.ps1`) for `0.1.25` |
| **Win64 PE32+ (`windows.rs` / `windows_exports.rs`)** | `PARTIAL` | `0.1.24` verified exports (`bcrypt`, `version`, `dxgi`, `d3d11`) + Wave 10 (`0.1.25`) scope: per-thread user APC queue & alertable waits (`QueueUserAPC`, `SleepEx`, `WaitForSingleObjectEx`, `WaitForMultipleObjectsEx`, `NtTestAlert`), `OVERLAPPED` async I/O (`GetOverlappedResult*`, `CancelIo*`, `ReadFile`/`WriteFile` offset + `hEvent`), and concrete COM vtables (`IUnknown`, `IClassFactory`, `IDispatch`, `IStream`, `IPersistFile`). Open: multithreaded DLL lifecycle & external app verification (`BLK-001`, `BLK-008`) |
| **Win32 PE32 / WOW64 (`windows32.rs`)** | `PARTIAL` | `0.1.24` `stdcall` APIs + `TEB32`/`PEB32` + Wave 10 (`0.1.25`) scope: 32-bit SEH/WOW64 APIs (`RtlUnwind`, `RaiseException`, `IsWow64Process`, `Wow64*FsRedirection`, `GetSystemWow64Directory*`) and expanded `user32`/`gdi32` GUI parity (`GetWindowRect`, `GetClientRect`, `InvalidateRect`, `BeginPaint`/`EndPaint`, `FillRect`, `DrawText*`, `GetDlgItem`, `SetDlgItemTextA`, `EndDialog`). Open: full collided SEH unwind & external app verification (`BLK-002`, `BLK-008`) |
| **Linux x86_64 & x32 (`linux.rs`)** | `PARTIAL` | `0.1.24` x86_64/x32 syscall dispatch & `openat2` resolve flags + Wave 10 (`0.1.25`) scope: `MSG_PEEK` (`0x02`) socket reads and expanded x32 syscall dispatcher (`512..=547`). Open: full `glibc ld.so` qualification & external Linux app verification (`BLK-003`, `BLK-008`) |
| **Linux i386 / ELF32 (`dispatch32` / `elf32.rs`)** | `PARTIAL` | `0.1.24` `dispatch32` + `PT_INTERP`/`PT_TLS` + Wave 10 (`0.1.25`) scope: i386 `time64` mappings (`clock_gettime64`, `clock_nanosleep_time64`, `pselect6_time64`, `ppoll_time64`, `futex_time64`). Open: full 32-bit syscall/struct translation (`BLK-003`, `BLK-008`) |
| **.NET / DirectX / Vulkan / Games** | `CONTRACTS_ONLY` / `BLOCKED_EXTERNAL` | Clean-room parsers/contracts in `pure/dotnet_compat.rs` & `pure/dx_compat.rs`; `dxgi`/`d3d11` exports return honest `DXGI_ERROR_UNSUPPORTED`. Zero managed apps or 3D games verified (`BLK-004`, `BLK-005`, `BLK-008`) |
| **Physical Hardware & Foreign Drivers** | `BLOCKED_EXTERNAL` | Physical bare-metal, Wi-Fi, Bluetooth, 3D GPUs, and unmodified `.sys`/`.ko` drivers remain unverified (`BLK-006`, `BLK-007`) |
