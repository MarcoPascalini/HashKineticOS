<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS Compatibility Current Status

**Version:** `0.1.32` (Wave 17, commit `f6c1c95` on `master`)  
**Previous Verified Baseline:** `f6f6e48` (`master`, `VERSION` = `0.1.31`, Wave 16)  
**Report Policy:** Strictly observed results only. No untested application, game, driver, or physical hardware accelerator is claimed as verified.

## 1. Observed Build, Inventory & Verification Results

- **Tracked Inventory (`compatibility/generate-inventory.ps1` at `0.1.32`):** `exit 0` (`2,264` records across `19` inventory files: `windows32-api.json` `247`, `windows64-api.json` `700`, `windows32-nt-syscalls.json` `11`, `windows64-nt-syscalls.json` `28`, `windows32-win32k.json` `50`, `windows64-win32k.json` `165`, `windows-driver-api.json` `39`, `windows-com-api.json` `19`, `windows-winrt-api.json` `8`, `windows-wow64-api.json` `16`, `directx-api.json` `79`, `dotnet-api.json` `102`, `linux32-syscalls.json` `199`, `linux64-syscalls.json` `228`, `linux-x32-syscalls.json` `231`, `linux-ioctl-api.json` `22`, `linux-driver-api.json` `33`, `linux-glibc-api.json` `34`, `linux-userspace-api.json` `53`; `0` `IMPLEMENTED_VERIFIED`).
- **Tickets & Dependency Graph (`0.1.32`):** `generate-tickets.ps1` (`27` tickets), `generate-dependency-graph.ps1` (`19` nodes, `17` edges), `generate-report.ps1` (`total_records=2264`).
- **Kernel Host & Bare-Metal Checks (`0.1.32`):**
  - Kernel host unit tests (`cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/v0132-ktest`): `718 passed, 0 failed, 2 ignored`.
  - Bare-metal kernel check (`cargo check --locked --target x86_64-unknown-none --target-dir ../target/v0132-final-kcheck`): exited `0`.
  - Win64 exports check (`python tools/gen-win-exports.py --check`): `exports up to date` (exit `0`).
- **Compatibility Host Suites (`0.1.32`):**
  - `ABI_REPORT.json`: `83 passed, 0 failed, 0 ignored` (`8/8` suites).
  - `CONFORMANCE_REPORT.json`: `90 passed, 0 failed, 0 ignored` (`8/8` suites).
  - `REGRESSION_REPORT.json`: `27 passed, 0 failed, 0 ignored` (`2/2` suites: `18` `tools/kernel-regressions` + `9` `compat_mgr`).
  - `PERFORMANCE_REPORT.json`: `PASSED` (`dx_compat::` `11 passed, 0 failed, 0 ignored`, `host_cargo_ms=44858`, `qemu_suites=23`, `qemu_total_ms=4122592`).
- **QEMU Integration Suites (`compatibility/run-integration-tests.ps1` at `0.1.32`):**
  - `INTEGRATION_TESTS: PASSED (passed=23/23)` (including `test-compat-e2e.ps1 -NoBuild` executing `WIN64.EXE`, `WIN32.EXE`, `LIN64.ELF`, `test-storage.ps1` `8/8`, `test-bios.ps1` `4/4`, `test-nics.ps1` `5/5`, `test-live-usb.ps1`).
- **Real-App QEMU Harness (`test-real-apps.ps1 -NoBuild` at `0.1.32`):**
  - Summary: `5 / 10 passed` (`commands=59/61; markers missing: HKOS_REAL_APPS_SUITE_END`).
  - **PASS (`5`):** `busybox`, `hello.elf`, `RealDotNetApp.exe`, `RealDx11Demo.exe`, `winrar-installer` (exited `3221226505`).
  - **FAIL (`5`):**
    - `UnRAR.exe`: `HKOS_USER_FAULT pid=8 name=UnRAR.exe #PF page fault addr=0x8 rip=0x14004f811 err=0x4 (NoVma)`, exited `-11`.
    - `Rar.exe`: `HKOS_USER_FAULT pid=9 name=Rar.exe #PF page fault addr=0x8 rip=0x14008ab41 err=0x4 (NoVma)`, exited `-11`.
    - `WinRAR.exe`: `HKOS_WIN_UNIMPLEMENTED pid=10 user32.dll!SetUserObjectInformationW`, exited `3221225785`.
    - `TOTALCMD64.EXE`: `HKOS_WIN_UNIMPLEMENTED pid=13 user32.dll!OemToCharA`, exited `3221225785`.
    - `tcmd-installer`: `HKOS_WIN_MSGBOX pid=14 caption="Error" text="Error loading cabinet.dll to unpack cab files!"`.

## 2. Subsystem Compatibility Status (`0.1.32` Wave 17 Scope)

| Subsystem | Status | Grounded Evidence / Remaining Gaps |
| :--- | :--- | :--- |
| **Native HKOS ELF64 & Boot/Storage** | `VERIFIED_QEMU` | UEFI + Legacy BIOS BootInfo v2, HKFS2, SMP, VirtIO/AHCI/NVMe/xHCI/e1000, transactional `universal_installer.rs`. `23/23` passed in `0.1.32` `run-integration-tests.ps1`. Physical bare-metal boot remains unverified |
| **Win64 PE32+ (`windows.rs` / `windows_exports.rs`)** | `VERIFIED_QEMU_REAL_APPS_PARTIAL` | `700` Win64 API + `165` win32k records; `RealDotNetApp.exe`, `RealDx11Demo.exe`, `winrar-installer` pass in QEMU (`test-real-apps.ps1`). Open: `UnRAR.exe`/`Rar.exe` `#PF addr=0x8`, `WinRAR.exe` (`SetUserObjectInformationW`), `TOTALCMD64.EXE` (`OemToCharA`), `tcmd-installer` (`cabinet.dll`) (`BLK-008`) |
| **Win32 PE32 / WOW64 (`windows32.rs`)** | `VERIFIED_QEMU_MINIMAL_E2E` | `247` `windows32-api` + `50` `windows32-win32k` + `16` `windows-wow64-api` records; `test-compat-e2e.ps1` verified live QEMU `WIN32.EXE`. Open: unmodified third-party Win32 apps (`BLK-008`) |
| **Linux x86_64 & i386/x32 (`linux.rs`)** | `VERIFIED_QEMU_REAL_APPS_PARTIAL` | `228` x86_64 + `199` i386 + `231` x32 records; `busybox` and `hello.elf` pass in QEMU (`test-real-apps.ps1`). Open: full unmodified glibc dynamic apps (`BLK-008`) |
| **Vulkan 1.3 ICD & DirectX (`vulkan_icd.rs`)** | `PARTIAL_CLEANROOM_QEMU_DEMO_VERIFIED` | `79` `directx-api.json` records; `RealDx11Demo.exe` passes in QEMU, `dx_compat` `11/11`, `vulkan_icd` `4/4`. Open: physical 3D GPU acceleration & commercial games (`BLK-004`) |
| **.NET CoreCLR PAL & CIL (`clr_runtime.rs`)** | `PARTIAL_CLEANROOM_QEMU_DEMO_VERIFIED` | `102` `dotnet-api.json` records; `RealDotNetApp.exe` passes in QEMU, `clr_runtime` `3/3`. Open: full upstream CoreCLR runtime binary / P/Invoke marshaling (`BLK-005`) |
| **IOMMU & Foreign Driver Host (`iommu.rs`)** | `PARTIAL_UNIT_VERIFIED` | `39` `windows-driver-api.json` records: ACPI DMAR parser, Intel VT-d / AMD-Vi IOVA domain enforcement, isolated `.sys`/`.ko` (`4/4` unit tests). Open: live `.sys`/`.ko` on physical IOMMU (`BLK-007`) |
| **Built-in Hardware Drivers (`hw_drivers.rs`)** | `UNIT_VERIFIED_AWAITING_BAREMETAL` | `33` `linux-driver-api.json` records + `drivers/{gpu_hw,wireless,peripherals}.rs` (`5/5` unit tests, graceful fallback). GTX 965M / Intel 7265 / Realtek 8168 awaiting physical bare-metal boot (`BLK-006`) |
| **Apple Silicon / Physical QPU / Human Usability** | `BLOCKED_EXTERNAL` | Requires unavailable Apple Silicon hardware, physical QPU hardware/credentials, and human usability participants (`G15-A`, `MAC-03`, `G22-A`, `Q-02`, `M1-C7`) |
