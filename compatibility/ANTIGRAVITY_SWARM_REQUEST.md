<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# Antigravity Swarm Request — HKOS2 Compatibility & Verification

**Target Baseline:** `master` `14125df` (`VERSION` = `0.1.16`) -> `0.1.17` compatibility wave  
**Objective:** Establish a source-grounded compatibility inventory, close high-priority Windows/Linux ABI gaps, add universal binary/package diagnostics, and enforce strict evidence-based reporting.

## 1. Swarm Roles & File Ownership

| Role | Owned Paths | Primary Deliverables |
| :--- | :--- | :--- |
| **`compat-inventory`** | `compatibility/inventory/*`, `compatibility/schemas/*`, `compatibility/source-manifests/*`, `compatibility/*.ps1`, `COMPATIBILITY_TICKETS.json`, `API_DEPENDENCY_GRAPH.json`, `COMPATIBILITY_STATUS.json`, `reports/IMPLEMENTATION_REPORT.json` | 19 JSON API inventories generated from `kernel/src/`, schema & source manifest, PowerShell audit/validate/report/test-runner scripts |
| **`compat-docs`** | `compatibility/*.md`, top-level `compatibility/*.json` matrices, `compatibility/reports/*` (except `IMPLEMENTATION_REPORT.json`), `compatibility/licenses/NOTICE.md` | Authoritative specs, test matrices, license compliance, blockers, and honest status/security/performance/release reports |
| **`kernel-win64`** | `kernel/src/windows.rs` | `AUD-041` (APC queue + alertable waits), `AUD-042` (`OVERLAPPED` I/O + Win32 error mapping), `AUD-026` (VEH + `RaiseException` dispatch) |
| **`kernel-win32`** | `kernel/src/windows32.rs` | `TEB32` population (`ClientId`, `PEB32`, `LastErrorValue`), `APIS` expansion for 32-bit/WOW64 Win32 exports |
| **`kernel-linux-i386-tty`** | `kernel/src/linux.rs`, `kernel/src/console.rs` | `AUD-012` (i386 `dispatch32` expansion + struct translation), `AUD-051` (per-session controlling TTY ownership) |
| **`pure-compat-diag`** | `kernel/src/pure/compat_diag.rs`, `kernel/src/lib.rs` | Universal binary/package format detector, deduplicated `CompatDiagnostic`, topological `DepGraph::resolve`, host unit tests |

## 2. Non-Negotiable Constraints

1. **Zero Fabrication:** Never report an untested application, game, driver, or hardware accelerator as verified.
2. **Clean-Room Only:** No Wine, Proton, ReactOS, or GPL kernel code copied into HKOS2 (`compatibility/CLEAN_ROOM_POLICY.md`).
3. **Disjoint Ownership:** Each worker edits only its assigned files; `kernel/src/lib.rs` exports are coordinated cleanly.
4. **Honest Exit Codes:** All PowerShell automation must return nonzero exit codes on validation/test failures and explicit `SKIPPED`/`BLOCKED_EXTERNAL` when external fixtures or hardware are absent.
