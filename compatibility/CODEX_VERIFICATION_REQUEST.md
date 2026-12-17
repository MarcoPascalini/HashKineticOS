<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# Codex Verification Request — HKOS2 Compatibility Audit

**Baseline Under Audit:** `master` `f6c1c95` (`VERSION` = `0.1.32`, Wave 17) + `compatibility/` framework  
**Previous Verified Baseline:** `f6f6e48` (`VERSION` = `0.1.31`, Wave 16)  
**Purpose:** Independent verification checklist for Codex / external reviewers to validate every claim in `compatibility/` against actual repository source and reproducible test runs.

## 1. Required Verification Commands

Run from repository root (`d:\Proiecte-AI\MadOS`) on Windows PowerShell 5.1 or PowerShell 7+:

1. **Kernel Host Unit Tests:**
   ```powershell
   cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/v0132-ktest
   ```
   Observed at `f6c1c95` (`0.1.32`): `718 passed, 0 failed, 2 ignored`.

2. **Kernel Host Regression Suite:**
   ```powershell
   cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib --target-dir target/verify-reg -- --test-threads=1
   ```
   Observed at `0.1.32`: `18 passed, 0 failed, 0 ignored` (via `run-conformance-tests.ps1` and `run-regression-tests.ps1`).

3. **Bare-Metal Kernel Compile Check & Win64 Export Check:**
   ```powershell
   Push-Location kernel; cargo check --locked --target x86_64-unknown-none --target-dir ../target/v0132-final-kcheck; Pop-Location
   python tools/gen-win-exports.py --check
   ```
   Observed: exit `0`, `exports up to date`.

4. **Compatibility Inventory, Audit, & Real-App Scripts:**
   ```powershell
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\compatibility\generate-inventory.ps1
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\compatibility\generate-tickets.ps1
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\compatibility\generate-dependency-graph.ps1
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\compatibility\generate-report.ps1
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\compatibility\run-abi-tests.ps1
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\compatibility\run-conformance-tests.ps1
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\compatibility\run-regression-tests.ps1
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\compatibility\run-integration-tests.ps1
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\compatibility\run-performance-tests.ps1
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\test-real-apps.ps1 -NoBuild
   ```
   Observed at `0.1.32` (`f6c1c95`):
   - Inventory/tickets/depgraph/report: exit `0` (`19` inventory files, `2264` records, `8` release blockers, `27` tickets, `19` nodes / `17` edges).
   - `ABI_REPORT.json`: `83 passed, 0 failed, 0 ignored` (`8/8` suites).
   - `CONFORMANCE_REPORT.json`: `90 passed, 0 failed, 0 ignored` (`8/8` suites).
   - `REGRESSION_REPORT.json`: `27 passed, 0 failed, 0 ignored` (`2/2` suites: 18 `tools/kernel-regressions` + 9 `compat_mgr`).
   - `INTEGRATION_REPORT.json`: `23/23` QEMU suites passed (`test-compat-e2e.ps1` `PASS`, `test-storage.ps1` `8/8`, `test-bios.ps1` `4/4`, `test-nics.ps1` `5/5`, `test-live-usb.ps1` `PASS`).
   - `PERFORMANCE_REPORT.json`: `PASSED` (`host_cargo_ms=44858`, `qemu_suites=23`, `qemu_total_ms=4122592`, `11 passed, 0 failed` in `dx_compat::`).
   - `APPLICATION_REPORT.json` (`test-real-apps.ps1 -NoBuild`): `5 / 10 passed` (`busybox`, `hello.elf`, `RealDotNetApp.exe`, `RealDx11Demo.exe`, `winrar-installer` PASS; `UnRAR.exe`, `Rar.exe`, `WinRAR.exe`, `TOTALCMD64.EXE`, `tcmd-installer` FAIL with recorded gaps; `commands=59/61; markers missing: HKOS_REAL_APPS_SUITE_END`).
   - `BLK-004`–`BLK-008` and physical bare-metal qualification remain honestly marked `BLOCKED_EXTERNAL` / `UNVERIFIED`.

5. **Release Packaging & ISO Integrity (`0.1.32`):**
   ```powershell
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\scripts\package.ps1
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\build-iso.ps1 -Version 0.1.32
   ```

## 2. Audit Focus Areas

- Confirm `compatibility/inventory/*.json` symbols match actual definitions in `kernel/src/`.
- Confirm no document in `compatibility/` claims Wine/Proton reuse or unverified third-party commercial app/game/driver passes (`BLK-004`–`BLK-008` and physical bare-metal boot remain open/unverified).
- Confirm `test-real-apps.ps1` results in `APPLICATION_REPORT.json` match `build/real-apps.log` (both the 5 passing apps and the 5 failing apps' exact gaps).
- Confirm foreign filesystem writes (FAT32, ext4, NTFS) remain gated/opt-in as documented in `AGENTS.md` and `STATUS.md`.
