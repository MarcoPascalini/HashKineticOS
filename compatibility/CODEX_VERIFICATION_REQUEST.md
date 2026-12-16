<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# Codex Verification Request — HKOS2 Compatibility Audit

**Baseline Under Audit:** `master` `b911ee3` (`VERSION` = `0.1.23`) + `compatibility/` framework  
**Purpose:** Independent verification checklist for Codex / external reviewers to validate every claim in `compatibility/` against actual repository source and reproducible test runs.

## 1. Required Verification Commands

Run from repository root (`d:\Proiecte-AI\MadOS`) on Windows PowerShell 5.1 or PowerShell 7+:

1. **Kernel Host Unit Tests:**
   ```powershell
   cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/verify-ktest
   ```
   Expected at `b911ee3`: `685 passed, 0 failed, 2 ignored`.

2. **Kernel Host Regression Suite:**
   ```powershell
   cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib --target-dir target/verify-reg -- --test-threads=1
   ```
   Expected at `b911ee3`: `18 passed, 0 failed, 0 ignored`.

3. **Bare-Metal Kernel Compile Check:**
   ```powershell
   Push-Location kernel; cargo check --locked --target x86_64-unknown-none --target-dir ../target/verify-kcheck; Pop-Location
   ```
   Expected: exit `0`.

4. **Compatibility Inventory & Audit Scripts:**
   ```powershell
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\compatibility\generate-inventory.ps1
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\compatibility\validate-inventory.ps1
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\compatibility\audit-compatibility.ps1
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\compatibility\run-abi-tests.ps1
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\compatibility\run-conformance-tests.ps1
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\compatibility\run-regression-tests.ps1
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\compatibility\run-integration-tests.ps1
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\compatibility\run-performance-tests.ps1
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\compatibility\validate-release.ps1
   ```
   Expected: exit `0` on inventory/schema/audit (19 inventory files, 1421 records, 8 release blockers, 27 tickets); `ABI_REPORT.json` (`66 passed, 0 failed, 0 ignored`), `CONFORMANCE_REPORT.json` (`73 passed, 0 failed, 0 ignored`), `REGRESSION_REPORT.json` (`27 passed, 0 failed, 0 ignored`: 18 `tools/kernel-regressions` + 9 `compat_mgr`), `INTEGRATION_REPORT.json` (`10 passed, 0 failed, 0 skipped`: `test-boot` [desktop 1280x800, boot-512-4, boot-nohpet], `test-userspace`, `test-network`, `test-tcp`, `test-m102` [m102-avx-numa], `test-security` [security-hw, aslr, security-degraded], `test-quota` [quota-shrink], `test-storage` [storage-1..4, zero-header, unknown-tail, legacy-valid, legacy-invalid], `test-bios` [bios-q35, bios-pc, bios-data-1, bios-data-2], `test-safety` [caller-safety] in QEMU), and `PERFORMANCE_REPORT.json` (`PASSED`, `host_cargo_ms=783`, `qemu_suites=10`, `qemu_total_ms=1278470`, `11 passed, 0 failed` in `dx_compat::`); `validate-release.ps1` must honestly report `BLOCKED_EXTERNAL` / `UNVERIFIED` for unverified apps, games, drivers, and physical hardware.

5. **Release Packaging & ISO Integrity (`0.1.23`):**
   ```powershell
   pwsh -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-release.ps1
   ```

## 2. Audit Focus Areas

- Confirm `compatibility/inventory/*.json` symbols match actual definitions in `kernel/src/`.
- Confirm no document in `compatibility/` claims Wine/Proton reuse or unverified third-party app/game/driver passes.
- Confirm `DrmCard` in `kernel/src/linux.rs` still reports `DRM_CAP_DUMB_BUFFER = 0` until `CREATE_DUMB`/`MAP_DUMB`/`DESTROY_DUMB` are implemented and QEMU-verified.
- Confirm foreign filesystem writes (FAT32, ext4, NTFS) remain gated/opt-in as documented in `AGENTS.md` and `STATUS.md`.
