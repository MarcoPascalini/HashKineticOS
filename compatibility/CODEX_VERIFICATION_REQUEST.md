<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# Codex Verification Request — HKOS2 Compatibility Audit

**Baseline Under Audit:** `master` `b813505` (`VERSION` = `0.1.30`, Wave 15) + `compatibility/` framework  
**Purpose:** Independent verification checklist for Codex / external reviewers to validate every claim in `compatibility/` against actual repository source and reproducible test runs.

## 1. Required Verification Commands

Run from repository root (`d:\Proiecte-AI\MadOS`) on Windows PowerShell 5.1 or PowerShell 7+:

1. **Kernel Host Unit Tests:**
   ```powershell
   cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/v0130-ktest
   ```
   Observed at `b813505` (`0.1.30`): `701 passed, 0 failed, 2 ignored`.

2. **Kernel Host Regression Suite:**
   ```powershell
   cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib --target-dir target/verify-reg -- --test-threads=1
   ```
   Observed at `b813505` (`0.1.30`): `18 passed, 0 failed, 0 ignored` (via `run-conformance-tests.ps1` and `run-regression-tests.ps1`).

3. **Bare-Metal Kernel Compile Check & Win64 Export Check:**
   ```powershell
   Push-Location kernel; cargo check --locked --target x86_64-unknown-none --target-dir ../target/v0130-final-kcheck; Pop-Location
   python tools/gen-win-exports.py --check
   ```
   Observed: exit `0`, `exports up to date`.

4. **Compatibility Inventory & Audit Scripts:**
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
   ```
   Observed at `0.1.30` (`b813505`):
   - Inventory/tickets/depgraph/report: exit `0` (`19` inventory files, `1597` records, `8` release blockers, `27` tickets, `19` nodes / `17` edges).
   - `ABI_REPORT.json`: `82 passed, 0 failed, 0 ignored` (`8/8` suites).
   - `CONFORMANCE_REPORT.json`: `89 passed, 0 failed, 0 ignored` (`8/8` suites).
   - `REGRESSION_REPORT.json`: `27 passed, 0 failed, 0 ignored` (`2/2` suites: 18 `tools/kernel-regressions` + 9 `compat_mgr`).
   - `INTEGRATION_REPORT.json`: `22` QEMU suites run, `21` passed (including `test-userspace`), `1` failed (`test-storage` `storage-3` missed `mode=600` during concurrent background `HKOS_PERSIST_SYNC`; `test-storage.ps1 -NoBuild` passed `8/8` on re-run).
   - `PERFORMANCE_REPORT.json`: `PASSED` (`host_cargo_ms=60532`, `qemu_suites=22`, `qemu_total_ms=5104310`, `11 passed, 0 failed` in `dx_compat::`).
   - `BLK-004`–`BLK-008` remain honestly marked `BLOCKED_EXTERNAL` / `UNVERIFIED`.

5. **Release Packaging & ISO Integrity (`0.1.30`):**
   ```powershell
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\scripts\package.ps1
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\build-iso.ps1 -Version 0.1.30
   ```

## 2. Audit Focus Areas

- Confirm `compatibility/inventory/*.json` symbols match actual definitions in `kernel/src/`.
- Confirm no document in `compatibility/` claims Wine/Proton reuse or unverified third-party app/game/driver passes (`BLK-004`–`BLK-008` remain open/unverified).
- Confirm `dxgi`/`d3d11` exports return honest `DXGI_ERROR_UNSUPPORTED` and `DrmCard` exposes only 2D dumb buffers (`DRM_CAP_DUMB_BUFFER = 1`) with no unverified 3D/Vulkan ICD claimed.
- Confirm foreign filesystem writes (FAT32, ext4, NTFS) remain gated/opt-in as documented in `AGENTS.md` and `STATUS.md`.
