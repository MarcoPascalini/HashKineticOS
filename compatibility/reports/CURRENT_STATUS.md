<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS Compatibility Current Status

**Version:** `0.1.31` (Wave 16, commit `f6f6e48` on `master`)  
**Previous Verified Baseline:** `b813505` (`master`, `VERSION` = `0.1.30`, Wave 15)  
**Report Policy:** Strictly observed results only. No untested application, game, driver, or physical hardware accelerator is claimed as verified.

## 1. Observed Build, Inventory & Verification Results

- **Tracked Inventory (`compatibility/generate-inventory.ps1` at `0.1.31`):** `exit 0` (`2,201` records across `19` inventory files: `windows32-api.json` `236`, `windows64-api.json` `651`, `windows32-nt-syscalls.json` `11`, `windows64-nt-syscalls.json` `28`, `windows32-win32k.json` `50`, `windows64-win32k.json` `162`, `windows-driver-api.json` `39`, `windows-com-api.json` `19`, `windows-winrt-api.json` `8`, `windows-wow64-api.json` `16`, `directx-api.json` `79`, `dotnet-api.json` `102`, `linux32-syscalls.json` `199`, `linux64-syscalls.json` `228`, `linux-x32-syscalls.json` `231`, `linux-ioctl-api.json` `22`, `linux-driver-api.json` `33`, `linux-glibc-api.json` `34`, `linux-userspace-api.json` `53`; `0` `IMPLEMENTED_VERIFIED`).
- **Tickets & Dependency Graph (`0.1.31`):** `generate-tickets.ps1` (`27` tickets), `generate-dependency-graph.ps1` (`19` nodes, `17` edges), `generate-report.ps1` (`total_records=2201`).
- **Kernel Host & Bare-Metal Checks (`0.1.31` with all 4 new pure modules wired in `kernel/src/lib.rs`):**
  - Kernel host unit tests (`cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/v0131-ktest`): `717 passed, 0 failed, 2 ignored` (includes `hw_drivers` `5/5`, `iommu` `4/4`, `vulkan_icd` `4/4`, `clr_runtime` `3/3`).
  - Bare-metal kernel check (`cargo check --locked --target x86_64-unknown-none --target-dir ../target/v0131-final-kcheck`): exited `0`.
  - Win64 exports check (`python tools/gen-win-exports.py --check`): `exports up to date` (exit `0`).
- **Compatibility Host Suites (`0.1.31`):**
  - `ABI_REPORT.json`: `82 passed, 0 failed, 0 ignored` (`8/8` suites).
  - `CONFORMANCE_REPORT.json`: `89 passed, 0 failed, 0 ignored` (`8/8` suites).
  - `REGRESSION_REPORT.json`: `27 passed, 0 failed, 0 ignored` (`2/2` suites: `18` `tools/kernel-regressions` + `9` `compat_mgr`).
  - `PERFORMANCE_REPORT.json`: `PASSED` (`dx_compat::` `11 passed, 0 failed, 0 ignored`, `host_cargo_ms=98948`, `qemu_suites=23`, `qemu_total_ms=4917521`).
- **QEMU Integration Suites (`compatibility/run-integration-tests.ps1` at `0.1.31`):**
  - `INTEGRATION_TESTS: PASSED (passed=23/23)` (including `test-compat-e2e.ps1 -NoBuild` executing `WIN64.EXE` `HKOS_COMPAT_E2E_WIN64_OK`, `WIN32.EXE` `HKOS_COMPAT_E2E_WIN32_OK`, `LIN64.ELF` `HKOS_COMPAT_E2E_LIN64_OK` with `code=0`, `test-storage.ps1` `8/8`, `test-bios.ps1` `4/4`, `test-nics.ps1` `5/5`, `test-live-usb.ps1`).

## 2. Subsystem Compatibility Status (`0.1.31` Wave 16 Scope)

| Subsystem | Status | Grounded Evidence / Remaining Gaps |
| :--- | :--- | :--- |
| **Native HKOS ELF64 & Boot/Storage** | `VERIFIED_QEMU` | UEFI + Legacy BIOS BootInfo v2, HKFS2, SMP, VirtIO/AHCI/NVMe/xHCI/e1000, transactional `universal_installer.rs`. `23/23` passed in `0.1.31` `run-integration-tests.ps1`. Physical bare-metal boot remains unverified |
| **Win64 PE32+ (`windows.rs` / `windows_exports.rs`)** | `VERIFIED_QEMU_MINIMAL_E2E` | `651` Win64 API + `162` win32k records; Wave 16 `test-compat-e2e.ps1` verified live QEMU execution of `WIN64.EXE` (`HKOS_COMPAT_E2E_WIN64_OK`, `code=0`). Open: unmodified third-party Win64 apps (`BLK-008`) |
| **Win32 PE32 / WOW64 (`windows32.rs`)** | `VERIFIED_QEMU_MINIMAL_E2E` | `236` `windows32-api` + `50` `windows32-win32k` + `16` `windows-wow64-api` records; Wave 16 `test-compat-e2e.ps1` verified live QEMU execution of `WIN32.EXE` (`HKOS_COMPAT_E2E_WIN32_OK`, `code=0`). Open: unmodified third-party Win32 apps (`BLK-008`) |
| **Linux x86_64 & i386/x32 (`linux.rs`)** | `VERIFIED_QEMU_MINIMAL_E2E` | `228` x86_64 + `199` i386 + `231` x32 records; Wave 16 `test-compat-e2e.ps1` verified live QEMU execution of `LIN64.ELF` (`HKOS_COMPAT_E2E_LIN64_OK`, `code=0`). Open: full unmodified glibc dynamic apps (`BLK-008`) |
| **Vulkan 1.3 ICD & DirectX (`vulkan_icd.rs`)** | `PARTIAL_CLEANROOM_UNIT_VERIFIED` | `79` `directx-api.json` records: clean-room Vulkan 1.3 ICD, VirGL 3D encoder, software triangle rasterizer, and DXGI/D3D11/D3D12 adapter (`4/4` unit tests). Open: physical 3D GPU acceleration & commercial games (`BLK-004`) |
| **.NET CoreCLR PAL & CIL (`clr_runtime.rs`)** | `PARTIAL_CLEANROOM_UNIT_VERIFIED` | `102` `dotnet-api.json` records: clean-room CoreCLR PAL + ECMA-335 CIL bytecode interpreter (`3/3` unit tests). Open: full upstream CoreCLR runtime binary / P/Invoke marshaling (`BLK-005`) |
| **IOMMU & Foreign Driver Host (`iommu.rs`)** | `PARTIAL_UNIT_VERIFIED` | `39` `windows-driver-api.json` records: ACPI DMAR parser, Intel VT-d / AMD-Vi IOVA domain enforcement, isolated `.sys`/`.ko` `ForeignDriverHost`/`ForeignDriverSandbox` (`4/4` unit tests). Open: live `.sys`/`.ko` on physical IOMMU (`BLK-007`) |
| **Built-in Hardware Drivers (`hw_drivers.rs`)** | `UNIT_VERIFIED_AWAITING_BAREMETAL` | `33` `linux-driver-api.json` records + `drivers/{gpu_hw,wireless,peripherals}.rs` (`5/5` unit tests, graceful fallback). GTX 965M / Intel 7265 / Realtek 8168 awaiting physical bare-metal boot (`BLK-006`) |
| **Apple Silicon / Physical QPU / Human Usability** | `BLOCKED_EXTERNAL` | Requires unavailable Apple Silicon hardware, physical QPU hardware/credentials, and human usability participants (`G15-A`, `MAC-03`, `G22-A`, `Q-02`, `M1-C7`) |
