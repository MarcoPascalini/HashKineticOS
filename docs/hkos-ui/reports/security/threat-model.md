# HKOS2 UI / Explorer / Cross-ABI Security & Fault-Injection Threat Model (`HKUX-09-07`)

**Baseline commit:** `2f3258939d9d3c55e66527845efd31f9a0b64907`
**Audit date:** 2026-12-19
**Scope:** M01–M08 security boundaries (`authorization.rs`, `ui_service.rs`, `appearance.rs`, `compositor.rs`, `wm_registry.rs`, `clipboard.rs`, `namespace.rs`, `transfer_mgr.rs`, `accessibility.rs`, `smart_index.rs`, `spatial_desk.rs`).

## 1. Trust Boundaries & Assets
- **Trusted Kernel / Shell Services:** `authorization.rs`, `UiServiceBroker`, `KernelSettingsStore` (`/home/.hkos/`), `SurfaceRegistry`, `WindowRegistry`, `ClipboardBroker`, `NamespaceResolver`, `TransferCenter`, `A11yTree`.
- **Untrusted / Semi-Trusted Clients:** Native user processes, Windows PE32+/PE32/WOW64 & .NET apps, Linux ELF64 apps, foreign filesystem volumes, drag-and-drop URIs, clipboard payloads, and malformed settings/index files.
- **High-Value Assets:** `/home/.hkos/login` (Argon2id credentials), `/home/.hkos/profile-<uid>.conf`, cross-user `/home/<other>` files, protected/password UI surface pixels & accessibility values, sensitive clipboard secrets, and persistent HKFS2/foreign volume integrity.

## 2. Boundary-by-Boundary Audit Summary

| Boundary | Module(s) | Verified Controls | Verdict |
|---|---|---|---|
| **UI Action Auth & Lock Screen** | `pure/ui_service.rs`, `pure/authorization.rs` | Lock-screen gating (`SetTextScale`/`SetLocale` only), capability mask, root-only power/snapshot/audit/pkg, same-UID process kill, bounded queues (`PureLock<T>`). | **FINDING SEC-01 (High)** |
| **Settings Persistence & Faults** | `pure/appearance.rs`, `ui/desktop.rs` | Schema v2 + FNV-1a checksum, atomic temp->sync->rename->sync, root-only `open_as(..., 0, 0)`, corrupt/truncated recovery to defaults. | **PASS** |
| **Compositor & GPU Isolation** | `pure/compositor.rs` | 75 checked/saturating ops, `MAX_SURFACE_DIM=8192`, `64 MiB` cap, per-app quotas (`32` surfaces / `128 MiB`), `ProtectedPlaceholder` zero-pixel scrub, `can_capture_surface`, unhealthy disconnect + 100% reclamation. | **PASS** |
| **Window Lifecycle & Modality** | `pure/wm_registry.rs` | Monotonic `(WindowId, generation)` rejecting stale handles & PID reuse, modal isolation (`OwnerChain`/`Application`), capture release on crash, anti-focus-steal, emergency `Alt+Tab`/`Ctrl+Esc`/`Alt+F4`. | **PASS** |
| **Cross-ABI Clipboard & DnD** | `pure/clipboard.rs` | Session isolation, DoS payload/URI caps, focus-gated read, sensitive/password exclusion + expiry, strict `file://` + percent-decode traversal checks, owner-exit cleanup. | **FINDING SEC-02 (Medium)** |
| **Cross-Platform Namespace** | `pure/namespace.rs` | `MAX_SYMLINK_DEPTH=16` (`ELOOP`), DOS reserved names w/ trailing space/dot trim, honest `UncUnavailable` & read-only caps, pre-commit `MetadataLossWarning`. | **PASS (inherits SEC-01)** |
| **Transfers, Recycle & Undo** | `pure/transfer_mgr.rs` | Staged cross-volume copy + `crypto::sha256`/`ct_eq` verify before source removal; fault/cancel retains source & marks partial dest; per-user audit/recycle checks; `PermanentDelete` marked `Irreversible`. | **PASS** |
| **Accessibility & Voice** | `pure/accessibility.rs` | `public_value()` returns `None` for protected/password fields, `announce_live_region` denies sensitive nodes, ScreenReader mutes passwords, voice dictation separated from authorized execution. | **PASS** |
| **Local Smart Index** | `pure/smart_index.rs` | Opt-in only, cross-user denial, permission-revocation pruning, approval-gated non-destructive dedup, protected/stale window recall exclusion. | **PASS** |
| **Spatial / Portals (M08)** | `pure/spatial_desk.rs` | `ExperimentalFlags::default() == all_off()`, `ProtectedCaptureDenied` for protected or non-capturable windows, `on_source_closed` immediate portal cleanup. | **PASS** |

## 3. Actionable Findings

### `SEC-01` (HIGH — Blocks `HKUX-09-07` Sign-Off)
- **Location:** `kernel/src/pure/authorization.rs:14-24` (`home_path_access`), affecting `kernel/src/pure/ui_service.rs:223` and `kernel/src/pure/namespace.rs:1079`.
- **Issue:** `home_path_access` splits only on `'/'` and matches literal `"/home/.hkos"` / `"/home/.hkos/"`. Non-canonical paths (`//home/.hkos/login`, `/home//.hkos/login`, `/home/./.hkos/login`) and Windows backslash paths (`\home\.hkos\login`, `C:\home\alice\..\.hkos\login`) bypass both `".."` detection and the root-only `/home/.hkos` guard whenever `owner_uid` is `None`.
- **Required Fix:** Normalize `'\'` -> `'/'`, strip optional leading `X:` drive prefix, reject any `".."` segment after normalization, filter empty and `"."` segments into canonical components, and require `caller_uid == 0` whenever canonical components start with `["home", ".hkos"]`. Add negative unit tests for all 5 bypass forms.

### `SEC-02` (MEDIUM — Defense-in-Depth)
- **Location:** `kernel/src/pure/clipboard.rs:241-249, 255-310`.
- **Issue:** (1) `is_windows_reserved_name` does not trim trailing spaces/dots before checking stem, allowing `"CON "` or `"NUL .txt"` through `validate_drop_path` (unlike `namespace.rs:283`). (2) `validate_drop_path` does not block `/home/.hkos` drop paths for non-root callers.
- **Required Fix:** Trim trailing `[' ', '.']` in `is_windows_reserved_name` and reject non-root drops targeting `/home/.hkos`.

### `SEC-03` (MEDIUM — Live QEMU Gate Pending Wave 2 Build)
- **Status:** `test-security.ps1` and `test-storage.ps1` are held until `@integrator`'s Wave 2 build finishes (avoiding `build/` contention). Both must pass on the Wave 2 kernel after `SEC-01` & `SEC-02` are fixed before `HKUX-09-07` can be marked `verified`.
