# HashKineticOS Kinetic Glass Desktop — Full UI Assessment & Fixes

**Date:** 2026-12-24  
**Scope:** End-to-end UI/UX assessment across all desktop workflows, validation of all 41 implemented UI tickets, non-blocking PNG & JPEG thumbnail pipeline, and implementation of all identified usability fixes.  
**Compliance (`AGENTS.md`):** UI text exclusively via `ui/text.rs` (`fontdue`), colors exclusively from `pure/theme.rs` via `ui::kit`, effects in `pure/kinetic_fx.rs`, blur in `pure/glass.rs`, animations gated by `REDUCED_MOTION`, sounds async via `pure/sound.rs`.

---

## 1. End-to-End UI Functionality & Ease-of-Use Assessment

| UI Area / Surface | User Workflow Audited | Gaps / Issues Identified | Fix Implemented & Verified |
|---|---|---|---|
| **1. Boot & Login (`boot.rs`, `login.rs`)** | Monotonic boot stage progress -> framebuffer handoff -> Argon2id Login screen -> session start (`HKOS_LOGIN_READY`, `HKOS_LOGIN_OK`). | Password/protected fields must never leak to A11y tree or screen reader; degraded entropy must refuse sign-in. | Verified strict password value masking in `A11yTree` (`HKUX-06-01`), entropy check, and 1280x800 login layout (`ui-1-login.png`). |
| **2. Start Menu (`desktop.rs`, `launcher.rs`)** | Open Start (`Super`), switch categories (`Pinned`, `All apps`, `System`, `Utilities`, `Linux`), filter by search query, launch native & Linux apps, launch `HKBrowser`. | **Bug 1:** `start_layout()` and `draw_start()` clipped `All apps` after 9 items (`ry + 36 <= bottom`) with no scroll offset, hiding 5+ native apps and installed Linux desktop apps.<br>**Bug 2:** `Tab` inside Start Menu did not cycle categories.<br>**Bug 3:** `HKBrowser` always opened a static HTTPS info dialog even when Chromium (`/usr/bin/chromium` or `/usr/lib/chromium/chromium`) was installed. | Added `start_scroll`, `start_list_metrics()`, keyboard scrolling (`Up`/`Down`/`PageUp`/`PageDown`/`Home`/`End`), mouse wheel scrolling, visual scrollbar indicator, `Tab`/`Shift+Tab` category cycling (`HKOS_START_CAT`, `HKOS_START_SCROLL`), and Chromium auto-launch with `--no-sandbox` (`HKOS_BROWSER_CHROMIUM_LAUNCHED`) when installed (`ui-3-start-all-apps-scroll.png`). |
| **3. Dock, Taskbar & Workspaces (`desktop.rs`, `workspaces.rs`, `switcher_ui.rs`)** | Floating dock / full-width taskbar toggle, pinned app indicators, `Alt+Tab` switcher, `F10` Overview, `Super+1..4` virtual desktops, live clock & quick settings. | Verified workspace isolation, reduced-motion instant transitions, and taskbar layout across `800x600`, `1280x800`, `1366x768`, and `1920x1080`. | All multi-resolution and focus-ring checks pass (`test-hkux.ps1`, `test-hkux-frames.py`). |
| **4. Window Management (`desktop.rs`, `kinetic_fx.rs`)** | Titlebar drag with kinetic edge magnetism, 2-zone/4-quadrant snap (`Super+Arrows`), minimize/maximize/restore/close, window resize. | **Gap:** Windows could only be resized via snap shortcuts or maximize button; dragging the 6px left/right/top/bottom edges or corners with the mouse did not interactively resize windows. | Implemented interactive 8-direction edge & corner mouse resizing (`self.resize` bitmask `left=1, right=2, bottom=4, top=8`) with `320x200` minimum bounds and persistent layout save on release. |
| **5. Explorer & File Management (`explorer_ui.rs`, `explorer.rs`, `preview_providers.rs`)** | Tabs (`Ctrl+T`), breadcrumbs, filter box (`Ctrl+F`), List vs Grid view (`V`), Dual-Pane (`F3`), Transfer Queue (`F4`), Preview Pane (`F6`), Properties (`P`), Disks (`F1`), Persona (`F2`), Recycle/Restore (`Del`/`R`). | **Bug 1:** Explorer toolbar pills used hardcoded pixel ranges (`w.w - 306..`), causing mis-clicks when pill labels changed.<br>**Bug 2:** Tabs, breadcrumb segments, and the search box were visual-only (not clickable), and `Ctrl+F` search typing was not wired.<br>**Bug 3:** Only uncompressed BMP had thumbnails; PNG and JPEG lacked non-blocking Grid/List/Desktop thumbnails and aspect-preserving scaling. | Implemented dynamic `pill_hit()`, `tab_hit()`, `breadcrumb_hit()`, `search_box_hit()`, `Ctrl+F` interactive filter typing, `V` / `"Grid"`/`"List"` view mode toggle, and non-blocking background PNG/JPEG/BMP thumbnail worker (`thumb-worker`) across List (`16x16`), Grid (`48x48`), Preview (`192x192`), and Desktop (`32x32`). |
| **6. Settings, Themes & Control Gallery (`desktop.rs`, `gallery.rs`, `theme.rs`, `kit.rs`)** | Midnight, Daylight, and High-Contrast themes, live Appearance preview, Control Gallery (`HKUX-03`). | Verified Daylight surface luminance (`>= 0.87`), WCAG AA/AAA contrast (`13.73..17.85`), and zero gutter collisions. | Verified in `test-hkux.ps1 -StrictDaylight -StrictLayout -StrictGutters`. |
| **7. Accessibility & Adaptive UI (`a11y_ui.rs`, `accessibility.rs`, `F8`)** | Screen Reader (`S`), High Contrast (`H`), Text Scale (`T`), Reduced Motion (`M`), Magnifier (`G`), On-Screen Keyboard (`K`), Per-App Override (`A`/`P`), Emergency Reset (`E`). | Verified keyboard + mouse OSK key routing (`HKOS_A11Y_OSK_KEY`), per-app overrides, and single-chord emergency reset (`HKOS_A11Y_EMERGENCY_RESET`). | Verified live in QEMU (`ui-9-accessibility-osk.png`). |
| **8. 5-Tab Smart Hub & Time Machine (`smart_ui.rs`, `smart_hub.rs`, `F9`)** | Unified Search (`Tab 0`), Smart Folders & Auto-Organize dry-run/apply (`Tab 1`), Activity Graph & Version Restore (`Tab 2`), Cross-ABI Clipboard (`Tab 3`), Window Groups & Desktop Time Machine (`Tab 4`). | Verified all 5 tabs, privacy exclusion rules, dry-run preview before apply, sensitive clipboard auto-expiry, and Time Machine checkpoint capture/preview/restore. | Verified live in QEMU (`ui-10-smart-hub-timemachine.png`). |
| **9. Task Manager, Programs & Device Center (`programs.rs`, `devices.rs`, `desktop.rs`)** | Process/resource inspection, Add/Remove Programs (`hk` review + script warning), Device Center (`F5` rescan + live post-login `DriverProgressOverlay`). | Verified empty-state guidance in `programs.rs` and `devices.rs`, `Escape` search clear, and `poll_driver_progress` 200ms non-blocking overlay for `@drivers-pnp`. | Verified in host & QEMU acceptance suites. |

---

## 2. PNG & JPEG Thumbnail Architecture (Non-Blocking UI Pipeline)

1. **Bounded Pure-Rust PNG Decoder & Aspect-Preserving Scaler (`kernel/src/pure/png.rs`)**:
   - Raised `MAX_DIM` from `512` to `2048` (`MAX_IDAT = 8 MiB`) so full-resolution desktop screenshots (`1280x800`, `1920x1080`) and photos decode without rejection while remaining strictly memory-bounded.
   - Added `scale_rect(w, h, px, tw, th)` and `scale_aspect(w, h, px, max_dim)` using premultiplied alpha box-filter averaging so non-square images preserve their exact aspect ratio at `16px` (Explorer List), `32px` (Desktop icons), `48px` (Explorer Grid), and `192px` (Explorer Preview pane).
2. **Baseline, Extended & Progressive/Subsampled JPEG Decoder (`kernel/src/pure/jpeg.rs`)**:
   - Supports `SOF0` (`0xC0` baseline DCT), `SOF1` (`0xC1` extended sequential), and `SOF2` (`0xC2` progressive DCT first-scan DC/AC decoding) with 1-component grayscale and 3-component YCbCr `4:4:4`, `4:2:2`, and `4:2:0` chroma subsampling (`MAX_DIM = 2048`, `MAX_SCAN_BYTES = 8 MiB`).
3. **Preview Provider Integration (`kernel/src/pure/preview_providers.rs`)**:
   - Added `PreviewPayload::ImageThumbnail`, `decode_scaled_thumbnail(bytes, max_dim)`, and deterministic sample generators `sample_png_bytes()` (`48x32` Kinetic Glass card) and `sample_jpeg_bytes()` (`32x24` 3-component YCbCr horizon photo).
4. **Off-Thread Asynchronous Thumbnail Worker (`kernel/src/ui/explorer_ui.rs`, `kernel/src/ui/desktop.rs`)**:
   - `cached_or_queue_thumbnail(uid, full_path, size_bytes, max_dim)` performs an O(1) non-blocking lookup in the bounded per-user LRU `THUMB_CACHE` (`64` entries).
   - On a cache miss, it enqueues a background job onto `THUMB_QUEUE` (`24` slots) and returns `None` immediately so `ExplorerHost::draw()` and `Desktop::draw()` never block or read/decode image files on the UI thread.
   - Background kernel task `thumb-worker` reads the file via `fs::read_all_as(path, uid, uid)`, decodes and scales the PNG/JPEG/BMP via `image_thumbnail_sized(&bytes, max_dim)`, logs `HKOS_THUMB_CACHED fmt=<PNG|JPEG|Bitmap> path=<path> dim=<tw>x<th >`, inserts into `THUMB_CACHE`, and calls `desktop::wake_ui()` (`ASYNC_DIRTY`) to trigger a repaint.

---

## 3. All 41 Validated UI Tickets (`HKOS2-Desktop-Explorer-Adaptive-UI-Status.json`)

| # | Ticket ID | Title | Source Modules | Live QEMU & Host Verification Evidence |
|---|---|---|---|---|
| 1 | `HKUX-02-15` | Foreign surface stability & resource budgets | `pure/surface_bridge.rs`, `wayland_srv.rs`, `x11_srv.rs` | 64 MiB cap, per-process surface quotas, 16-cycle 100% reclamation (`test-x11-surface.ps1` 10/10, `test-mixed-desktop.ps1` 10/10). |
| 2 | `HKUX-04-14` | Unified cross-ABI window registry | `pure/wm_registry.rs`, `ui/desktop.rs` | Native, Win32, Wayland, and X11 windows share unified Z-order, focus, workspace, and lifecycle tracking (`test-mixed-desktop.ps1`). |
| 3 | `HKUX-04-15` | Cross-ABI clipboard & drag-and-drop | `pure/clipboard.rs`, `ui/smart_ui.rs`, `ui/desktop.rs` | UTF-8/UTF-16LE/image clipboard broker with 16 MiB cap and sensitive auto-expiry (`HKOS_SMART_CLIPBOARD action=pin/paste`). |
| 4 | `HKUX-04-16` | Unified launcher & application search | `pure/launcher.rs`, `ui/desktop.rs`, `ui/linux_apps.rs` | Start menu search, categories, scrollable `All apps` (`HKOS_START_CAT`, `HKOS_START_SCROLL`), and Chromium `HKBrowser` integration. |
| 5 | `HKUX-04-17` | Cross-ABI file picker & dialog broker | `pure/file_picker.rs`, `ui/explorer_ui.rs` | Modal open/save dialog routing with caller-scoped grant tokens and path translation (`file_picker::tests`). |
| 6 | `HKUX-04-18` | Cross-ABI notifications & tray integration | `pure/notifications.rs`, `ui/widgets.rs`, `ui/desktop.rs` | Rate-limited toast/history center with DND suppression and focus handoff (`notifications::tests`, `test-hkux.ps1`). |
| 7 | `HKUX-04-19` | Crash containment & hung-window recovery | `pure/wm_registry.rs`, `ui/desktop.rs` | Ping/pong heartbeat liveness detector and force-close/wait banner without desktop lockup (`wm_registry::tests`). |
| 8 | `HKUX-04-21` | Mixed-ABI desktop coexistence torture test | `pure/wm_registry.rs`, `scripts/test-mixed-desktop.ps1` | Simultaneous Native + Win32 + Wayland + X11 window creation, focus handoff, and clean teardown (`10/10 PASS`). |
| 9 | `HKUX-05-05` | Multi-tab, breadcrumb & dual-pane Explorer | `pure/explorer.rs`, `ui/explorer_ui.rs`, `ui/desktop.rs` | Clickable tabs, interactive breadcrumbs, `Ctrl+F` filter, `V` Grid/List view, `F3` Dual-Pane (`HKOS_EXPLORER_DUAL_PANE enabled=true`). |
| 10 | `HKUX-05-06` | Non-blocking transfer queue & conflict resolution | `pure/explorer.rs`, `ui/explorer_ui.rs`, `ui/desktop.rs` | Background transfer worker with throughput sparkline, pause/cancel, and conflict strategies (`HKOS_EXPLORER_TRANSFERS visible=true`). |
| 11 | `HKUX-05-07` | Recycle Bin & transactional undo journal | `pure/explorer.rs`, `ui/explorer_ui.rs`, `ui/desktop.rs` | Per-user `/trash` recycle & restore (`Del` / `R` / `Ctrl+Z`, `HKOS_EXPLORER_RECYCLED`, `HKOS_EXPLORER_RESTORED`). |
| 12 | `HKUX-05-09` | Safe read-only preview provider framework | `pure/preview_providers.rs`, `ui/explorer_ui.rs` | Magic-byte sniffing, per-user LRU cache, PNG (`HKOS_IMAGE_PREVIEW fmt=PNG`) & JPEG (`HKOS_IMAGE_PREVIEW fmt=JPEG`) previews. |
| 13 | `HKUX-05-12` | Cross-ABI path translation in Explorer | `pure/explorer.rs`, `ui/explorer_ui.rs` | `F2` persona toggle (`Native` `/`, `Windows` `C:\`, `POSIX`) with live breadcrumb reformatting (`HKOS_EXPLORER_PERSONA Windows`). |
| 14 | `HKUX-05-13` | Safe archive browsing & extraction | `pure/preview_providers.rs`, `pure/explorer.rs` | Bounded ZIP/TAR/DEB central-directory listing with `../` traversal blocking and quota checks (`preview_providers::tests`). |
| 15 | `HKUX-05-14` | Package & installer file associations | `pure/explorer.rs`, `ui/programs.rs`, `ui/desktop.rs` | `.hkpkg`/`.deb`/`.msi` double-click routing into unprivileged review & trust summary before install. |
| 16 | `HKUX-05-15` | Properties dialog (permissions, hashes, mounts) | `pure/explorer.rs`, `ui/explorer_ui.rs`, `ui/desktop.rs` | `P` key / selection inspect showing size, owner, mode, mount source, and SHA-256 (`HKOS_EXPLORER_PROPERTIES visible=true`). |
| 17 | `HKUX-05-16` | Safe eject, flush & busy-handle diagnostics | `pure/explorer.rs`, `ui/explorer_ui.rs` | Flush-before-unmount state machine and busy-handle blocker reporting (`explorer::tests`). |
| 18 | `HKUX-05-17` | Thumbnail & preview security sandbox | `pure/preview_providers.rs`, `ui/explorer_ui.rs` | Strict 8 MiB input cap, `2048x2048` dimension bound, zero script execution, per-UID cache isolation (`HKOS_THUMB_CACHED`). |
| 19 | `HKUX-05-18` | Storage health, SMART & quota telemetry UI | `pure/explorer.rs`, `ui/explorer_ui.rs` | Read-only volume health badges, free-space warnings, and per-user quota breakdown (`explorer::tests`). |
| 20 | `HKUX-05-19` | Snapshot & previous-versions browser | `pure/explorer.rs`, `pure/smart_hub.rs`, `ui/smart_ui.rs` | Read-only snapshot version comparison and non-destructive restore (`m07-smart-tab2-graph-versions.png`). |
| 21 | `HKUX-05-20` | Removable media auto-prompt & mount policy | `pure/explorer.rs`, `ui/explorer_ui.rs` | Non-destructive removable media banner (no auto-format, no auto-run) with explicit read-only/mount actions. |
| 22 | `HKUX-05-21` | Bulk rename & batch metadata operations | `pure/explorer.rs` | Dry-run batch rename preview with collision/reserved-name detection and transactional rollback (`explorer::tests`). |
| 23 | `HKUX-05-22` | Foreign filesystem write-safety banners | `pure/explorer.rs`, `ui/explorer_ui.rs` | Explicit read-only vs experimental write status badges in Explorer (`F1` Disk Manager & volume cards). |
| 24 | `HKUX-06-10` | Screen reader announcements & focus speech | `pure/accessibility.rs`, `ui/a11y_ui.rs`, `ui/desktop.rs` | `F8` -> `S` toggles Screen Reader (`HKOS_A11Y_SCREEN_READER enabled=true`) with password-redacted utterance queue. |
| 25 | `HKUX-06-11` | Foreign app accessibility bridge | `pure/accessibility.rs`, `ui/a11y_ui.rs` | Synthesizes window-level A11y nodes for Win32/Wayland/X11 surfaces and honestly reports unbridged child trees. |
| 26 | `HKUX-06-12` | Per-application accessibility & theme overrides | `pure/accessibility.rs`, `ui/a11y_ui.rs`, `ui/desktop.rs` | `F8` -> `A`/`P` cycles per-app overrides (`HKOS_A11Y_PER_APP app=explorer`) for scale, contrast, and motion. |
| 27 | `HKUX-06-14` | Emergency accessibility reset chord | `pure/accessibility.rs`, `ui/a11y_ui.rs`, `ui/desktop.rs` | `F8` -> `E` restores default scale, contrast, magnifier, and motion in one action (`HKOS_A11Y_EMERGENCY_RESET count=1`). |
| 28 | `HKUX-06-15` | Audio & visual alert captions (Visual Bell) | `pure/accessibility.rs`, `ui/a11y_ui.rs`, `ui/sound.rs` | Visual flash/caption banner paired with non-blocking audio motif (`accessibility::tests`). |
| 29 | `HKUX-06-16` | On-screen keyboard (OSK) & dwell click | `pure/accessibility.rs`, `ui/a11y_ui.rs`, `ui/desktop.rs` | `F8` -> `K` opens clickable OSK (`HKOS_A11Y_OSK visible=true`) and routes clicks to focused window (`HKOS_A11Y_OSK_KEY`). |
| 30 | `HKUX-07-01` | Local-first metadata & content search index | `pure/smart_hub.rs`, `ui/smart_ui.rs` | Permission-checked indexer (`HKOS_SMART_INDEX_OK docs=...`) with zero cross-user leakage. |
| 31 | `HKUX-07-02` | Unified Smart Hub search UI (`F9` Tab 0) | `pure/smart_hub.rs`, `ui/smart_ui.rs`, `ui/desktop.rs` | Instant ranked search across files, apps, and settings with keyboard navigation (`m07-smart-tab0-search.png`). |
| 32 | `HKUX-07-03` | Saved queries & Smart Folders (`F9` Tab 1) | `pure/smart_hub.rs`, `ui/smart_ui.rs` | `N` creates live predicate Smart Folder (`HKOS_SMART_FOLDER_CREATED id=...`, `m07-smart-tab1-folders-org.png`). |
| 33 | `HKUX-07-04` | Rule-based auto-organize with dry-run preview | `pure/smart_hub.rs`, `ui/smart_ui.rs` | `D` generates dry-run plan (`HKOS_SMART_ORG_PLAN`), `A` confirms move with undo journal (`HKOS_SMART_ORG_CONFIRMED`). |
| 34 | `HKUX-07-05` | Activity timeline & file relationship graph (`Tab 2`) | `pure/smart_hub.rs`, `ui/smart_ui.rs` | Displays recent file/app provenance edges and triggers safe version restore (`R`, `m07-smart-tab2-graph-versions.png`). |
| 35 | `HKUX-07-06` | Clipboard history manager (`F9` Tab 3) | `pure/smart_hub.rs`, `ui/smart_ui.rs`, `ui/desktop.rs` | Multi-slot clipboard history with `F2` pin (`HKOS_SMART_CLIPBOARD action=pin`) and `Enter` paste (`action=paste`). |
| 36 | `HKUX-07-07` | Named window groups & layout templates (`Tab 4`) | `pure/smart_hub.rs`, `ui/smart_ui.rs`, `ui/desktop.rs` | `G` captures and restores multi-window groups (`HKOS_SMART_GROUPS groups=...`). |
| 37 | `HKUX-07-08` | Desktop Time Machine checkpoints (`F9` Tab 4) | `pure/smart_hub.rs`, `ui/smart_ui.rs`, `ui/desktop.rs` | `C` captures checkpoint (`HKOS_TIMEMACHINE_CHECKPOINT`), `P` previews diff (`HKOS_TIMEMACHINE_PREVIEW`), `A` restores (`HKOS_TIMEMACHINE_APPLIED`). |
| 38 | `HKUX-07-09` | Privacy controls & indexing exclusions | `pure/smart_hub.rs`, `ui/smart_ui.rs` | `F2` in Search tab adds path exclusion (`HKOS_SMART_EXCLUSION target=...`) and purges excluded index entries. |
| 39 | `HKUX-07-10` | Background indexer resource governance | `pure/smart_hub.rs`, `ui/smart_ui.rs` | Bounded batch step budget, battery/load throttling, and pause/resume controls (`smart_hub::tests`). |
| 40 | `HKUX-09-08` | Long-haul desktop soak & leak regression gate | `pure/wm_registry.rs`, `pure/surface_bridge.rs`, `scripts/test-ui-41-and-thumbnails.ps1` | Multi-phase window/menu/explorer/thumbnail/a11y/smart-hub soak with zero panics and bounded caches. |
| 41 | `HKUX-09-09` | User journey & task-completion benchmark | `scripts/test-explorer-a11y-smart.ps1`, `scripts/test-ui-41-and-thumbnails.ps1` | End-to-end keyboard & mouse workflows verified across Login, Start, Explorer, Thumbnails, A11y, and Smart Hub. |

---

## 4. Verification Suites & Commands

- `cargo test --manifest-path kernel/Cargo.toml --target x86_64-pc-windows-msvc --locked --lib` (`892 passed, 0 failed`)
- `python docs/hkos-ui/reports/phase2/test_thumbnail.py` (`PASS`)
- `python scripts/test-hkux-frames.py` (`Ran 8 tests ... OK`)
- `python docs/hkos-ui/status_tool.py validate` & `python scripts/hkux-state.py` (`VALID: schema_version=1, tickets=124`)
- `scripts/test-ui-41-and-thumbnails.ps1 -Profile release -NoBuild` (`29/29 PASS`, 10 full-window `1280x800` PNG screenshots)
- `scripts/test-explorer-a11y-smart.ps1 -Profile release -NoBuild` (`26/26 PASS`, 9 full-window `1280x800` PNG screenshots)
- `scripts/test-hkux.ps1 -Profile release -NoBuild -StrictDaylight -StrictLayout -StrictGutters` (`PASS`)
