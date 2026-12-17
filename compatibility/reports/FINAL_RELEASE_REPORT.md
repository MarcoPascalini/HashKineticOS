<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS 0.1.32 Compatibility Release Report (Wave 17)

**Target:** `0.1.32` Wave 17 (commit `f6c1c95` on `master`; previous verified baseline `0.1.31` Wave 16 at `f6f6e48`)  
**Verdict:** **VERIFIED IN HOST + 23/23 QEMU SUITES + 5/10 REAL-APP QEMU HARNESS; NOT READY FOR UNIVERSAL THIRD-PARTY COMMERCIAL APP / PHYSICAL HARDWARE CLAIMS** — Wave 17 expands PE loader, Win32/Win64 compatibility APIs, and adds `test-real-apps.ps1`. In QEMU real-app testing, `busybox`, `hello.elf`, `RealDotNetApp.exe`, `RealDx11Demo.exe`, and `winrar-installer` pass, while `UnRAR.exe`, `Rar.exe`, `WinRAR.exe`, `TOTALCMD64.EXE`, and `tcmd-installer` fail with documented gaps. Physical bare-metal boot (`GTX 965M` / `Intel 7265` / `Realtek 8168`), Apple Silicon, physical QPU, and human usability sessions remain **OPEN / EXTERNAL**.

## 1. Observed Checks (`0.1.32` Wave 17)

- **Wave 17 Tracked Inventory & Reports (`0.1.32`):**
  - `compatibility/generate-inventory.ps1`: `exit 0`, `2,264` records across `19` inventory files (`windows32-api.json` `247`, `windows64-api.json` `700`, `windows64-win32k.json` `165`, `windows-driver-api.json` `39`, `directx-api.json` `79`, `dotnet-api.json` `102`, `linux-driver-api.json` `33`; `0` `IMPLEMENTED_VERIFIED`).
  - `compatibility/generate-tickets.ps1`: `27` tickets; `compatibility/generate-dependency-graph.ps1`: `19` nodes, `17` edges; `compatibility/generate-report.ps1`: `total_records=2264`.
- **Kernel Host & Bare-Metal Checks:**
  - `cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/v0132-ktest`: `718 passed, 0 failed, 2 ignored`.
  - `cargo check --locked --target x86_64-unknown-none --target-dir ../target/v0132-final-kcheck`: exited `0`.
  - `python tools/gen-win-exports.py --check`: `exports up to date` (exit `0`).
- **Compatibility Host Test Suites:**
  - `compatibility/run-abi-tests.ps1`: `83 passed, 0 failed, 0 ignored` (`8/8` suites).
  - `compatibility/run-conformance-tests.ps1`: `90 passed, 0 failed, 0 ignored` (`8/8` suites).
  - `compatibility/run-regression-tests.ps1`: `27 passed, 0 failed, 0 ignored` (`2/2` suites: `18` `tools/kernel-regressions` + `9` `compat_mgr`).
  - `compatibility/run-performance-tests.ps1`: `PASSED` (`dx_compat::` `11 passed, 0 failed, 0 ignored`, `host_cargo_ms=44858`, `qemu_suites=23`, `qemu_total_ms=4122592`).
- **Live QEMU Integration Suites (`compatibility/run-integration-tests.ps1`):**
  - `INTEGRATION_TESTS: PASSED (passed=23/23)`, including `test-compat-e2e.ps1 -NoBuild`, `test-storage.ps1` (`8/8`), `test-bios.ps1` (`4/4`), `test-nics.ps1` (`5/5`), and `test-live-usb.ps1`.
- **Real-App QEMU Harness (`test-real-apps.ps1 -NoBuild`):**
  - `5 / 10 passed` (`commands=59/61; markers missing: HKOS_REAL_APPS_SUITE_END`).
  - **PASS:** `busybox`, `hello.elf`, `RealDotNetApp.exe`, `RealDx11Demo.exe`, `winrar-installer` (exited `3221226505`).
  - **FAIL:** `UnRAR.exe` (`#PF addr=0x8 rip=0x14004f811 err=0x4 NoVma`, exit `-11`), `Rar.exe` (`#PF addr=0x8 rip=0x14008ab41 err=0x4 NoVma`, exit `-11`), `WinRAR.exe` (`user32.dll!SetUserObjectInformationW`, exit `3221225785`), `TOTALCMD64.EXE` (`user32.dll!OemToCharA`, exit `3221225785`), `tcmd-installer` (`Error loading cabinet.dll to unpack cab files!`).

## 2. What Remains Open / External (100% Honest Qualification Boundary)

- **`BLK-008` Unmodified Commercial Apps:** `UnRAR.exe`, `Rar.exe`, `WinRAR.exe`, `TOTALCMD64.EXE`, and `tcmd-installer` still hit the specific unimplemented API / fault gaps recorded above.
- **`BLK-006` Physical Bare-Metal Hardware:** Built-in open-source drivers (`hw_drivers.rs`, `drivers/{gpu_hw,wireless,peripherals}.rs`) pass unit tests with graceful fallback, but **GTX 965M (`10DE:1427`/`10DE:13D9`), Intel Wireless 7265 (`8086:095A`), Realtek 8168 (`10EC:8168`), and physical Wi-Fi/BT/GPU/printer/camera adapters are awaiting actual physical bare-metal boot**.
- **`BLK-004` Physical 3D GPU & Commercial Games:** `RealDx11Demo.exe` passes in QEMU and `vulkan_icd.rs` passes unit tests (`4/4`), but physical GPU hardware acceleration and commercial 3D games remain unverified.
- **`BLK-005` Full Upstream CoreCLR:** `RealDotNetApp.exe` passes in QEMU and `clr_runtime.rs` passes unit tests (`3/3`), but full upstream CoreCLR runtime binaries and P/Invoke marshaling remain unverified.
- **`BLK-007` Live Foreign `.sys`/`.ko` Drivers:** `iommu.rs` enforces DMAR/IOVA/sandbox contracts (`4/4` unit tests), but live third-party `.sys`/`.ko` binary execution on physical IOMMU hardware remains unverified.
- **External Non-x86 / Non-Technical Gates:** Apple Silicon (`G15-A`, `MAC-03`), physical QPU (`G22-A`, `Q-02`), and human usability sessions (`M1-C7`) remain `blocked_external`.
