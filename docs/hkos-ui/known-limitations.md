# HKOS2 Desktop, Explorer & Adaptive UI — Known Limitations & Backlog Reconciliation

> The historical baseline below predates the PE32 GDI, Wayland SHM and region capture tests. See [current guest results](reports/ui/foreign-surfaces/README.md) for updated scope and limitations.

- **Baseline commit:** `2f3258939d9d3c55e66527845efd31f9a0b64907` (`Cleanup and updates.`, 2026-12-19)
- **Status authority:** `docs/hkos-ui/HKOS2-Desktop-Explorer-Adaptive-UI-Status.json` (HKUX tracker), reconciled against `docs/TICKET_STATUS.json`, `STATUS.md`, `docs/COMPATIBILITY_MATRIX.json`, `docs/FILESYSTEM_MATRIX.json`, `compatibility/COMPATIBILITY_STATUS.json`, and `compatibility/RELEASE_BLOCKERS.json`.
- **Policy:** Imported HKUX backlog tickets start as `planned` and are never marked `verified` or `verified_existing` until audited against live source paths and backed by fresh build/test/screenshot evidence.

---

## 1. Reconciliation with Existing Repository Backlog (`docs/TICKET_STATUS.json` & `STATUS.md`)

At baseline `2f3258939d9d3c55e66527845efd31f9a0b64907`, the repository already tracks **291 active tickets** in `docs/TICKET_STATUS.json` (**270 `complete`**, **21 `blocked`** on external hardware/vendor/human-usability requirements) and **2,264 compatibility inventory records** in `compatibility/COMPATIBILITY_STATUS.json` (`honest_verdict`: `PARTIAL_IMPLEMENTATION_WITH_OPEN_VERIFICATION_GATES`; `IMPLEMENTED_VERIFIED=0`, `IMPLEMENTED_PARTIAL=2114`, `PROTOTYPE_ONLY=139`, `BLOCKED_EXTERNAL=10`, `UNIMPLEMENTED=1`).

The 9 HKUX milestones (124 tickets, 303 subtickets) map onto existing lanes and modules so work **extends** existing subsystems rather than duplicating them:

| HKUX Milestone | Priority / Tickets | Overlapping Repository Lanes (`docs/TICKET_STATUS.json`) | Existing Baseline Foundation (`STATUS.md`) |
|---|---:|---|---|
| **M01** UI foundation, design system & baseline | P0 (10) | Lane 01, Lane 08, Lane 14 | Kinetic Glass theme tokens (`pure/theme.rs`), fontdue text (`ui/text.rs`), UI kit (`ui/kit.rs`), appearance persistence, `scripts/test-hkux.ps1` / `hkux-frames.py` / `hkux-state.py`. |
| **M02** Graphics, compositor, animation & rendering | P0 (15) | Lane 06, Lane 13, Lane 14 | Software framebuffer (`1280x800` default), `pure/glass.rs`, `pure/kinetic_fx.rs`, `pure/damage.rs`, `pure/gpu.rs`, clean-room `pure/vulkan_icd.rs` (host unit-tested only). |
| **M03** Desktop, taskbar, Start & notification shell | P0 (11) | Lane 02, Lane 08, Lane 14 | Desktop icons, Kinetic taskbar/dock, Start menu with search/pinned grid, right widgets/pulse, notifications, sound motifs (`pure/sound.rs`), boot screen & login lock. |
| **M04** Window management, workspaces & input | P0 (21) | Lane 08, Lane 10 | 4 virtual desktops & overview (`pure/workspaces.rs`), snap/Alt-Tab/Super shortcuts, PS/2 & xHCI input, Wayland data-device/DnD pure structures (`pure/wayland.rs`), unified compat session table (`pure/compat_mgr.rs`). |
| **M05** File explorer, storage & transfer experience | P0 (22) | Lane 04, Lane 08, Lane 12 | `pure/explorer.rs`, `pure/drive_letters.rs`, `pure/win_prefix.rs`, `pure/foreign_journal.rs`, HKFS2 + FAT32 shared-ESP + exFAT pure R/W + read-only/gated foreign FS (`docs/FILESYSTEM_MATRIX.json`). |
| **M06** Accessibility, responsive UI & hardware diversity | P0 (16) | Lane 08, Lane 11, Lane 13 | Reduced motion (`REDUCED_MOTION`), contrast/daylight theme cycling, resolution selection (`pure/gpu.rs`), non-blocking `hw_fallback`. |
| **M07** Smart explorer & intelligent workspaces | P1 (11) | Lane 08, Lane 14 | Offline keyword workspace organizer (`pure/workspaces.rs`), `LocalAiAssistantPolicy` (`pure/ecosystem.rs`), permission-checked search. |
| **M08** Advanced spatial desktop & opt-in visual features | P2 (7) | Lane 14, Lane 15 | Gated behind M01–M06 stability; `pure/research_exp.rs` default-off isolation model. |
| **M09** Engineering, performance, cross-ABI & release certification | CONTINUOUS (11) | Lane 01, Lane 10, Lane 11 | Reproducible Windows-native builds (`scripts/build.ps1`), Wave 11 41/41 `release-gate.ps1`, `test-compat-e2e.ps1`, `scripts/hkux-state.py`, `docs/hkos-ui/status_tool.py`, `docs/hkos-ui/build_patch.py`. |

---

## 2. Baseline Hardware, Environment & Execution Constraints

1. **Virtualization-only qualification (QEMU TCG on Windows host):**
   - All baseline builds and automated boot/UI/storage/compatibility runs execute under QEMU TCG on Windows (`rustc 1.95.0`, QEMU 11.1.0).
   - **Physical bare-metal hardware is UNQUALIFIED / NOT RUN**, including:
     - Physical x86-64 PCs and laptops (e.g., GTX 965M / Intel 7265 / Realtek 8168) — `BLK-006`, tickets `180`, `199`, `215`, `241`.
     - Physical Intel, AMD, and NVIDIA GPUs and proprietary GSP/CUDA stacks — tickets `215`, `219`, `220`, `228`, `230`, `231`, `241`, `260`, `272`.
     - Physical Wi-Fi, Bluetooth, printers, cameras, touchscreens, and display docks — tickets `216`, `240`.
     - Physical NUMA machines, physical BIOS/CSM hardware, ARM64/Apple Silicon Macs, companion mobile devices, and physical QPU hardware — tickets `243`, `254`, `263`, `267`, `268`, `277`, `281`.
   - Missing physical hardware must always be recorded as `NOT RUN` / `blocked`, never `verified`.

2. **Graphics, 3D Acceleration & Compositor Limits:**
   - Default QEMU desktop rendering uses a single-monitor software framebuffer (`1280x800` baseline).
   - Clean-room Vulkan 1.3 ICD, VirGL 3D encoder, software triangle rasterizer, and DXGI/D3D11/D3D12 adapters (`kernel/src/pure/vulkan_icd.rs`) are host unit-tested; live hardware GPU 3D acceleration, hardware HDR, and unmodified commercial 3D games remain unverified (`BLK-004`).
   - Live window thumbnails, per-surface damage-tracked GPU compositing, and multi-monitor mixed-DPI physical outputs are not yet end-to-end verified in QEMU.

3. **Cross-ABI Application & External Fixture Constraints (Windows PE32+/PE32/WOW64, .NET, Linux ELF):**
   - `test-compat-e2e.ps1` has verified live QEMU execution of minimal synthetic Win64 PE32+, Win32 PE32 WOW64, and Linux ELF64 binaries (`BLK-001`, `BLK-002`, `BLK-003`, `BLK-008`).
   - `kernel/src/pure/clr_runtime.rs` provides a clean-room CoreCLR PAL and ECMA-335 CIL interpreter subset (unit-tested); full upstream CoreCLR, P/Invoke marshaling, WinForms/WPF desktop apps, and legacy .NET Framework remain open (`BLK-005`).
   - Full unmodified third-party commercial Windows GUI apps, DirectX games, Debian glibc dynamic-linked GTK/Qt GUI apps, and Linux x32/i386 GUI fixtures are **not yet verified end-to-end** in the desktop shell.
   - **Redistribution rule:** Proprietary Windows binaries, vendor DLLs, firmware blobs, and non-redistributable fixtures must never be committed or packaged into cumulative ZIP patches.

4. **Filesystem Write & Interoperability Gates:**
   - Production read/write support at baseline is limited to **HKFS2** and **FAT32** (shared-ESP + exclusive R/W); **exFAT** pure module supports clean-volume R/W only; **FAT12/16** writes are exclusive/experimental (`docs/FILESYSTEM_MATRIX.json`).
   - **ext4** and **NTFS** ordinary kernel mounts are **read-only**; experimental writes remain strictly gated behind default-off Cargo features (`experimental-ntfs-write`, `ntfs-write-test`, disposable-UUID ext4 redo trailer) on disposable test images only.
   - **Btrfs, XFS, HFS+, APFS, UDF, and kernel ISO9660** are probe-only or host-builder-only at baseline.
   - Automatic boot-time blank-disk formatting is bounded to `<= 256 MiB` and requires a full zero-byte scan; foreign or damaged disks are never reformatted.

5. **Accessibility, Usability & Responsive Layout Boundaries:**
   - Human usability and accessibility sessions with nontechnical users (`186` / `M1-C7`) are externally blocked and require explicit user recruitment.
   - External screen-reader protocol bridges (Windows UIA/MSAA, Linux AT-SPI) are not yet end-to-end verified.
   - Small-screen responsive layout fixtures (e.g., `360x640`, `768x1024`) test UI layout adaptability only and **never** imply ARM/phone ABI, telephony, or mobile hardware support.

6. **Offline / Network & Intelligence Boundaries:**
   - Live internet HTTPS package repositories, remote updates, weather feeds, and external AI services are offline/unavailable at baseline.
   - Workspace organization and search must remain local-first with deterministic offline behavior; no AI provider receives unrestricted shell access.

---

## 3. Observed Baseline Test & UI Findings (2026-12-19, builds `cc1f4704` / `132a57be` debug, `c013f697` release)

Recorded from verified baseline runs (`docs/hkos-ui/reports/baseline/{build-baseline.json,performance.json,tests.json}` and `docs/hkos-ui/reports/compat-baseline/compat-tests.json`):

1. **Resolved in `HKUX-09-03` — Windows PowerShell 5.1 quoting & stale `TrackPopupMenu` assertion:**
   - Fixed in `test-compat-e2e.ps1`, `test-real-apps.ps1`, and `scripts/test-compatibility-windows.ps1` (verified `#38`).
   - All **7/7** Windows-first + Linux QEMU compatibility suites now **PASS** (`test-compat-e2e`, `-WindowsStages` 6/6, `-Forms`, `-Wpf`, `-Runtime` 2/2, `test-compatibility-windows`, `-LinuxOnly` 3/3), including rendered 1280x800 WinForms and WPF modal dialogs inside the HKOS desktop.
2. **Resolved in `HKUX-02-02` — Pointer fast-path performance gate & idle CPU under QEMU TCG:**
   - Fixed via `DamageList` + `fb::present_damage` + `FramePacer` + post-draw widget pacing (`04772700`, verified `#81`).
   - `scripts/test-pointer-performance.ps1 -Accelerator tcg` now **PASSES** with **40 cursor-only frames / 1 full frame** during blank-area motion (60/3 with hover), and desktop idle CPU dropped from **39–50%** at baseline to **0–4%**.
3. **Resolved in Wave 5 (`7791be7` / `11b749e`) — `.NET` host UCRT import stop (`HKUX-04-20`):**
   - Fixed 2-line `strtol`/`wcstoul` export match arm and added `__stdio_common_vswprintf` (1,076 verified Windows exports via `python tools/gen-win-exports.py --check`).
   - `scripts/test-dotnet-host.ps1 -Profile release` now runs unmodified Microsoft `dotnet.exe --info` (`hostfxr 10.0.16`) with **0 `HKOS_WIN_UNIMPLEMENTED`** stops, exiting cleanly with `-2147450750` (`0x80008082`) solely because managed CoreCLR runtime files are not bundled; built-in CLR runtime, WinForms, and WPF probes all PASS in QEMU.
4. **Resolved in M01 (`HKUX-01-02` / `01-03`) — All 3 baseline 1280x800 visual defects:**
   - Defect V1 (Recycle Bin / Notifications overlap): **RESOLVED** (`icon_pos(Icon::Recycle)` shifted to `x=874`, `desktop_shell` 0 overlaps / 0 overflows via `HKOS_LAYOUT_RECT`).
   - Defect V2 (Daylight dark titlebar/taskbar/widgets): **RESOLVED** (Daylight luminance `0.9566` across Settings titlebar, taskbar, and all 4 widgets; WCAG AA `9.61–17.85:1`, High Contrast AAA `13.18:1`).
   - Defect V3 (Start menu pinned label collision): **RESOLVED** (`start_label_gutters` 0 collisions).
   - **Resolved + honest M01 limitation (`HKUX-01-05`):** UBA P2/P3 first-strong base direction fixed in `ui/text.rs` (`346e2b21`, verified `#89`) so pure-LTR English labels render cleanly under `AR-RTL` while `draw_bidi` renders RTL right-aligned. Inter TTF covers EN/RO/ES natively; `AR-RTL` uses bounded bitmap fallback boxes (no Arabic TTF bundled to stay within 64 MiB UEFI `BOOT_FILE_MAX`).
   - **Open M01 persistence note (`HKUX-01-08`):** Atomic versioned v2 `KernelSettingsStore` and live 10s Preview/Auto-Revert verified in QEMU; persistent disk reboot round-trip is covered by unit tests + `test-storage.ps1` (dedicated live QEMU settings-reboot test pending).
5. **Resolved in Wave 2 (`ecae11f4`) — Debug kernel ELF size headroom (`BOOT_FILE_MAX = 64 MiB`):**
   - Configured `kernel/Cargo.toml` `[profile.dev]` `debug = "line-directives-only"` + `[profile.dev.package."*"] debug = false`.
   - Debug kernel ELF shrank from `63.17 MiB` -> **`20,702,440 B` (`19.74 MiB`)** — **`44.26 MiB` below UEFI `BOOT_FILE_MAX`** (`64 MiB`), with full `file:line` backtrace diagnostics preserved.
6. **Resolved in Wave 2 (`HKUX-09-07`) — Security findings `SEC-01`, `SEC-02`, `SEC-03`:**
   - `SEC-01` fixed in `kernel/src/pure/authorization.rs` (canonical path normalization across `/` and `\`, optional `X:` strip, `..` rejection, case-insensitive root-only `/home/.hkos` enforcement + 5 bypass unit tests).
   - `SEC-02` fixed in `kernel/src/pure/clipboard.rs` (trailing space/dot trimming for Windows reserved names + `/home/.hkos` drop-path denial + unit tests).
   - `SEC-03` closed via Wave 2 QEMU `test-security.ps1` (`security-hw`, ASLR, `security-degraded`) and `test-storage.ps1` (8/8 PASS).
7. **Remaining cross-ABI fixture, UI & hardware gaps:**
   - Simultaneous **Native HKOS + Windows PE32 GDI + Linux Wayland** coexistence (`scripts/test-mixed-desktop.ps1`, 10/10 PASS, 3 PNGs), **clean-room X11R6 wire-protocol server + Linux `x11_probe`** (`scripts/test-x11-surface.ps1`, 10/10 PASS, 2 PNGs in `docs/hkos-ui/reports/ui/x11-surface/`), and M05/M06/M07 live UI reachability (`scripts/test-explorer-a11y-smart.ps1`, 26/26 PASS, 9 PNGs) are all live-verified in QEMU.
   - Remaining missing fixtures: hardware-accelerated Linux EGL/Vulkan presentation and staged Debian GTK3/Qt GUI apps (`HKUX-02-12-E03`), Linux ELF32 `i386`/`x32` CLI/GUI fixtures, and managed upstream CoreCLR/PowerShell 7 bundles (holding `HKUX-02-13`, `04-13..21`, and M04/M05/M06/M07 release gates at `partial`/`implemented_unverified`).
   - Physical bare-metal PCs, physical Intel/AMD/NVIDIA GPUs, multi-monitor physical scanout, physical touch/pen digitizers, hardware HDR (`HdrSupport::Unsupported`), offline TTS synthesis voice provider (`Unavailable`), VirtualBox 7.2.22, and human usability sessions (`M1-C7`) remain `NOT RUN` / unavailable.
   - Minor non-blocking Wave 2 visual polish items noted by `@verifier` (#103): Explorer top pills ellipsize slightly at 680px width; desktop context menu bottom edge should clamp above taskbar when opened near `y=400`.
   - M08 spatial desktop modules (`pure/spatial_desk.rs`) remain strictly `experimental` and default-off gated behind `ExperimentalFlags`.
   - Untracked third-party binaries in `build/real-app-fixtures/` (e.g., WinRAR, TotalCmd) are excluded from patches by policy.
8. **Unmeasured performance metrics awaiting future instrumentation:**
   - Per-event p95 shell input-to-visible latency histogram, continuous window-drag FPS, live 100k-file Explorer transfer/index throughput, voice overhead, and WHPX/bare-metal GPU metrics remain unmeasured.
9. **Build provenance note:**
   - `scripts/source-baseline.py` hashes `docs/hkos-ui/`, so files in `docs/hkos-ui/` must not be modified concurrently while `scripts/build.ps1` is executing.

---

## 4. Update Log

- **2026-12-19 (baseline setup):** Initialized from commit `2f3258939d9d3c55e66527845efd31f9a0b64907`, reconciling HKUX M01–M09 against `docs/TICKET_STATUS.json` (270 complete / 21 blocked), `STATUS.md`, `docs/COMPATIBILITY_MATRIX.json`, `docs/FILESYSTEM_MATRIX.json`, and `compatibility/RELEASE_BLOCKERS.json`.
- **2026-12-19 (baseline evidence):** Recorded verified debug (`cc1f4704a3472bc3d5302ed5019269aa`) and release (`c013f69774d4297a6adbf3ab4f75c938`) baseline observations, script failures, visual defects, and missing HKUX-09-03 fixtures from `@baseline` (#10/#12/#15) and `@verifier` (#13/#16).
- **2026-12-19 (phase-0 gates verified):** `HKUX-01-01` (`docs/hkos-ui/audit-map.md` + baseline reports/8 PNGs), `HKUX-09-01` (debug+release Windows-native build/smoke + portable scripts), and `HKUX-09-02` (tracker CLI + DAG invariants) all marked `verified` following `@verifier` audits (#20, #26).
- **2026-12-19 (`HKUX-09-03` & `HKUX-09-10` verified):** Fixed PS 5.1 quoting & stale `TrackPopupMenu` assertion; 7/7 Windows-first + Linux QEMU compatibility suites passed (`132a57be`, `#37`, verified `#38`); deterministic cumulative ZIP patcher verified (`#44`).
- **2026-12-19 (M01 10/10 COMPLETE & `HKUX-09-04` verified):** Fixed `HKUX-01-05` UBA first-strong BiDi direction in `ui/text.rs` (`346e2b21`, `#87`, verified `#89`); verified `HKUX-01-05`, `HKUX-01-10` (30/30 strict QEMU + 8/8 fault-injection), and `HKUX-09-04` (`performance-comparison.json`, `#85`, verified `#86`) -> **17/124** verified (**M01 10/10**, M02 2/15, M09 5/11).
- **2026-12-20 (Wave 2 live integration verified, `ecae11f4`):** Merged M02–M08 pure foundations + `m02-gpu-abi` + `SEC-01`/`SEC-02` fixes, shrunk debug ELF to `19.74 MiB`, passed 839/839 kernel tests + 18/18 regressions + all QEMU security/storage/compat/WinForms/WPF/DX11/HKUX(30/30)/pointer(40/0) suites + 5 Wave 2 PNGs (`#102`, verified `#103`). Marked **44** additional tickets `verified` -> **61/124 verified** (M01 10/10, M02 10/15, M03 9/11, M04 10/21, M05 5/22, M06 9/16, M09 8/11); cross-ABI GUI fixtures, M07 live UI, and M08 `experimental` features honestly held.
- **2026-12-20 (Wave 3 integration — M03 complete & PE32/PE32+ GUI verified):** Integrated `shell-capture` (`a3f6667`: per-surface protected capture privacy, mixed-DPI projection, PNG clipboard, honest screen recorder unavailable state, taskbar-clamped context menu at `y=400`) and `win-compat` (`cbb4187`: `WS_EX_LAYERED` alpha/colorkey, PE32/PE64 HWND lifecycle, close veto, modal owner chain, 16-cycle surface reclamation, wide CRT) + persisted 33 deduplicated Register tickets in `docs/hkos-ui/appended-register-tickets.json`. Passed 848/848 kernel unit tests + all 7/7 QEMU release suites (`test-hkux -RegionOnly`, `test-foreign-surfaces`, `test-real-apps -WindowsStages` 6/6, `-Runtime` 2/2, `-Forms`, `-Wpf`, `-LinuxOnly` 3/3). Marked `HKUX-03-08`, `HKUX-03-11`, `HKUX-02-11`, and `HKUX-04-12` `verified` -> **65/124 verified** (**M01 10/10**, M02 11/15, **M03 11/11**, M04 11/21, M05 5/22, M06 9/16, M09 8/11).
- **2026-12-20 (Waves 2–4 integration, `v0.1.35` -> `v0.1.37`):** Landed M06 Win32 theme sync + per-app a11y + OSK routing, `pure/fs_watch.rs` (`WatchBroker`), `pure/preview_providers.rs`, `pure/file_picker.rs`, M07 live 5-tab `SmartHost` UI, `pure/wm_registry.rs` cross-ABI placement/a11y bounds, `pure/wsi.rs` `FullscreenArbiter`, `pure/compat_mgr.rs` `ShellInteropRegistry`, `pure/namespace.rs` `NamespaceProviderRegistry`, `pure/installer_ui.rs` `DiskManagerModel`, `pure/explorer.rs` `PropertiesSummary` (SHA-256 + cross-FS warnings + 680px pill polish), `pure/wayland.rs` + `wayland_srv.rs` SHM/alpha/popup teardown & honest `X11TransportProbe`, `scripts/test-legacy-resource-cert.ps1` (512 MiB / 2 vCPU PASS), `scripts/test-release-baseline.ps1` (cold-boot repro PASS), updated `HANDBOOK.md` & `DEVELOPER-CONTRACTS.md`, plus 16 Register backlog pure engines (`HK-18-01..07`, `HK-19-01`, `HK-20-01..03`, `HK-21-01..02`, `HK-22-01`, `HK-24-01..02`). Passed **881/881** kernel unit tests, **18/18** kernel regressions, and **8/8** Wave 4 QEMU release suites. Marked `HKUX-05-10` `verified` -> **66/124 verified** (**M01 10/10**, M02 11/15, **M03 11/11**, M04 11/21, M05 6/22, M06 9/16, M09 8/11); `HKUX-02-12`/`04-13`/`02-12-E02` honestly held at `partial` pending live GTK/Qt & X11 transport fixtures.
- **2026-12-20 (Wave 5 integration, `v0.1.38`):** Landed live M05/M06/M07 keyboard reachability, structured serial markers & QEMU acceptance harness (`5cbc628`: `scripts/test-explorer-a11y-smart.ps1` **26/26 PASS**, 9 PNGs in `docs/hkos-ui/reports/ui/m05-m07/`), closed the final 2 open Register Engineering tickets (`7791be7`: `HK-17-05` `CrossFamilyArbiter` in `pure/kmod.rs`, `HK-18-08` `OnlineDriverUpdateManager` in `pure/hw_drivers.rs` -> **0 open Engineering tickets** remaining in `appended-register-tickets.json`), unblocked unmodified Microsoft `dotnet.exe` UCRT imports (`11b749e`: 1,076 exports, 0 `HKOS_WIN_UNIMPLEMENTED`, `HKUX-04-20` -> `partial`), verified all **9/9** `scripts/test-register-qa.ps1 -Profile release -NoBuild -IncludeDotNetHost` suites (**PASS=9, FAIL=0, BLOCKED_EXTERNAL=0**), and verified simultaneous **Native + Windows PE32 GDI + Linux Wayland** coexistence (`f839b86`: `scripts/test-mixed-desktop.ps1` **10/10 PASS**, 3 PNGs in `docs/hkos-ui/reports/ui/mixed-desktop/`). Host checks: **883/883** kernel unit tests, **18/18** kernel regressions. Status ledger remains honestly at **66/124 verified** pending Wave 6 `HKUX-02-12-E02` (clean-room X11 server) and remaining upstream DAG gates.
- **2026-12-20 (Wave 6 integration, `v0.1.39`):** Landed **`HKUX-02-12-E02`** clean-room `#![no_std]` X11R6 wire-protocol server (`ad76b95`: `kernel/src/pure/x11.rs`, `kernel/src/x11_srv.rs`, `/tmp/.X11-unix/X0` + abstract socket in `linux_net.rs`, non-blocking `pipe_try_write` event wakeup in `linux.rs`, `Kind::X11` compositor integration in `ui/desktop.rs`, static Linux x86_64 `tools/x11_probe.rs`, and `scripts/test-x11-surface.ps1`). Full release verification in `d:\Proiecte-AI\MadOS`: **884/884** kernel unit tests, **18/18** kernel regressions, `test-x11-surface.ps1` **10/10 PASS** (2 PNGs), `test-foreign-surfaces.ps1` **PASS**, `test-mixed-desktop.ps1` **10/10 PASS** (3 PNGs), `test-explorer-a11y-smart.ps1` **26/26 PASS** (9 PNGs), and `test-register-qa.ps1 -IncludeDotNetHost` **9/9 PASS** (`FAIL=0`, `BLOCKED_EXTERNAL=0`). Marked `HKUX-02-12-E02` **`verified`** (4/4 software cross-ABI enabling tickets verified: `02-11-E01` PE32, `02-12-E01` Wayland, `02-12-E02` X11R6, `03-08-E01` region capture) and isolated hardware EGL/Vulkan + external Debian GTK3/Qt in `HKUX-02-12-E03` (`partial`), keeping `HKUX-02-12` (`partial`) and overall ledger honestly at **66/124 verified** (**M01 10/10**, M02 11/15, **M03 11/11**, M04 11/21, M05 6/22, M06 9/16, M09 8/11).
