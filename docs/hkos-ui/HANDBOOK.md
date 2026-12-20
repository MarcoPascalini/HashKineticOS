# HashKineticOS (HKOS2) — Desktop, Explorer & Adaptive UI User Handbook

**Scope:** Verified live features and honest limitations at HKOS 0.1.x (Kinetic Glass Edition, covering verified M01–M09 increments).

## 1. Desktop Shell, Taskbar, Start Menu & Context Menu
- **Home Desktop:** Original aurora wallpaper with scalable vector icons (`kernel/src/pure/icons.rs`, `kernel/src/ui/brand.rs`). Default top-left icons are **My Computer**, **Documents**, and **Network**; **Recycle Bin** sits bottom-right clear of the collapsible desktop widgets column (`widgets::panels()`, avoiding overlap at 1280x800 and wider).
- **Desktop Widgets (right column on displays >= 1000x600):** Live Clock/Weather, **System Pulse** (live CPU % ring, buddy RAM used/total MiB, storage mode), **Quick Controls** (Motion, Focus, Dock, Sound, Developer mode, Network), and **Notifications** with Clear All.
- **Taskbar & Tray:** Cyan Start orb, Search trigger, 4 Workspaces (`1`–`4`), Overview button, pinned & running application groups projected from `WindowRegistry`, network/audio indicators, clock/date, and notification bell. Switch between full-width taskbar and floating dock in Settings.
- **Start Menu (`Ctrl+Esc`):** Live search bar, categories (`Home`, `All Apps`, `Files`, `Development`, `System`), pinned application grid with keyboard navigation (`Up`/`Down`/`Left`/`Right`/`Home`/`Enter`), and header actions (`Settings`, `Restart`, `Shut Down`, plus `Lock` when a password is set). Click outside or press `Escape` to close.
- **Desktop Context Menu (right-click on desktop):** Wired directly to shell services (Take screenshot, Capture region, Screen recorder [no encoder], New Terminal, Explorer, Settings, Set Resolution, Task Manager, Refresh, Theme switch) and clamped at least 8 px above the taskbar (`pure/menus.rs::clamp_context_menu_rect`).
- **Capture, Clipboard & Privacy (`HKUX-03-08`):**
  - `Win+Shift+S` or `Shift+PrtSc` (or Desktop Context Menu -> **Capture region**) opens the interactive region capture overlay: drag (forward or reverse) or adjust with `Arrows` (8 px / `Ctrl+Arrows` 1 px) and `Shift+Arrows` (resize), `Enter` to save, `Esc` to cancel without writing a file.
  - Captures save a verified PPM to `~/Pictures` AND encode an 8-bit RGB PNG (`pure/png.rs::encode_rgb`) into the system `ClipboardBroker` (`CanonicalFormat::PngImage`) with immediate readback verification.
  - **Per-surface Capture Privacy:** Toggle **Protect from capture** in any window's context menu or press `Win+Shift+P`. Protected windows display a `[Protected]` titlebar badge, scrub live thumbnails (`ThumbnailPrivacy::Protected`), and render a theme-colored placeholder pattern in screenshots with zero pixel leakage.
  - **Honest Screen Recorder:** `Win+Shift+R` or Desktop Context Menu -> **Screen recorder (no encoder)** probes `ScreenRecorderCaps::probe()` and honestly reports `UnavailableNoEncoder` without faking recording.

### Reference Verified Screenshots
- Midnight Desktop (1280x800): `docs/hkos-ui/reports/ui/m01-m02/screenshots/desktop.png`
- Daylight Full Theme Propagation: `docs/hkos-ui/reports/ui/m01-m02/screenshots/daylight.png`
- High Contrast AAA Theme: `docs/hkos-ui/reports/ui/m01-m02/screenshots/contrast.png`
- Live Control Gallery (`F7`): `docs/hkos-ui/reports/ui/m01-m02/screenshots/hkux-m01-m02-extra-control-gallery-live.png`
- Next-Gen Explorer (Tabs, Dual-Pane, `C:\` Breadcrumbs, Transfers): `docs/hkos-ui/reports/ui/wave2/screenshots/hkux-wave2-explorer-dual-transfers.png`
- Live `Alt+Tab` Window Switcher: `docs/hkos-ui/reports/ui/wave2/screenshots/hkux-wave2-snapping-switcher.png`
- Desktop Context Menu & Resolution Dialog: `docs/hkos-ui/reports/ui/wave2/screenshots/hkux-wave2-desktop-context-menu.png`, `docs/hkos-ui/reports/ui/wave2/screenshots/hkux-wave2-resolution-dialog.png`
- Accessibility & On-Screen Keyboard (`F8`): `docs/hkos-ui/reports/ui/wave2/screenshots/hkux-wave2-a11y-osk.png`

## 2. Verified Keyboard Shortcuts

| Scope | Shortcut | Action |
|---|---|---|
| **Shell** | `Ctrl+Esc` | Open / close Start menu |
| **Shell** | `Alt+Tab` | Open live searchable MRU Window Switcher |
| **Shell** | `Alt+F4` | Close focused window |
| **Shell** | `Win+Left` / `Win+Right` / `Win+Up` | Snap focused window left / right / maximize |
| **Shell** | `Win+Down` | Restore or minimize focused window |
| **Shell** | `Win+D` or `Ctrl+Alt+D` | Minimize all windows (Show Desktop) |
| **Shell** | `Win+E` / `Win+I` / `Win+T` | Open Explorer (Home) / Settings / Kinetic Terminal |
| **Shell** | `Win+Tab` | Toggle Workspace Overview |
| **Shell** | `Win+Ctrl+Left` / `Right` or `Win+1..4` | Switch virtual desktop workspace |
| **Shell** | `Win+Space` | Toggle Smart Hub |
| **Shell** | `Win+L` | Lock session (when password exists) |
| **Shell** | `F5` | Refresh desktop icons (when no window focused) |
| **Shell** | `F6` / `Shift+F6` | Cycle theme forward / backward (`Midnight`, `Daylight`, `High Contrast`) |
| **Shell** | `F7` | Open live Control Gallery (states, toasts, confirmations, UI Service) |
| **Shell** | `F8` | Open live Accessibility & Adaptive UI panel (incl. Per-App Visual Overrides) |
| **Shell** | `F9` | Open 5-tab Smart Explorer & Desktop Time Machine (`HKUX-07-01..10`) |
| **Shell** | `PrtSc` / `Alt+PrtSc` | Capture fullscreen / active window screenshot (+ PNG clipboard copy) |
| **Shell** | `Win+Shift+S` / `Shift+PrtSc` | Interactive region capture (`Arrows` move, `Shift+Arrows` resize, `Ctrl` 1px, `Enter` save, `Esc` cancel) |
| **Shell** | `Win+Shift+P` | Toggle `[Protected]` capture-exclusion privacy on focused window |
| **Shell** | `Win+Shift+R` | Probe screen recorder (honestly reports unavailable when no video encoder is present) |
| **Settings** | `P` / `A` / `R` | Preview 10s / Apply & Save / Revert appearance settings |
| **Explorer** | `Ctrl+T` | Open new Explorer tab |
| **Explorer** | `F2` / `F3` / `F4` / `F5` | Cycle Native/Windows/POSIX paths / Toggle Dual Pane / Toggle Transfers / Refresh |
| **Accessibility** | `S` / `K` / `E` | Toggle Screen Reader banner / Toggle On-Screen Keyboard / Emergency Reset |
| **Terminal** | `Ctrl++` / `Ctrl+-` / `Ctrl+0` / `Ctrl+Shift+V` | Increase / decrease / reset font size / Paste from Clipboard Broker |

## 3. Themes, Visual Profiles, Localization & Settings Recovery
- **Themes:** `Midnight` (dark), `Daylight` (light), and `High Contrast` (WCAG AAA >= 7.0:1). Switching theme updates Start menu, Settings, titlebars, taskbar, widgets, and all registered native controls immediately.
- **Settings Persistence & 10-Second Revert:** Per-user settings use versioned schema v2 (`/home/.hkos/profile-<uid>.conf`, root-only path with FNV-1a integrity trailer) saved atomically (`temp -> sync -> rename -> sync`). Use **Preview 10s** (`P`) before committing with **Apply & Save** (`A`), or **Revert** (`R`). Corrupt or truncated profiles safely fall back to defaults without breaking the desktop.
- **Localization & BiDi:** Settings supports `EN`, `RO`, `ES`, and `AR-RTL`. Latin locales render via `fontdue` (Inter TTF); RTL runs use UBA first-strong BiDi reordering without disturbing pure-LTR labels, with bounded bitmap fallback for missing glyphs (no Arabic TTF is bundled yet to preserve boot image size).
- **Visual & Performance Profiles:** Choose `Adaptive` (default), `UltraLegacy`, `Classic`, `Balanced`, `Premium`, or `Cinematic`. On software linear framebuffers (such as QEMU TCG), `CompositorCaps::probe` honestly reports `SoftwareFb` and `VisualProfileGovernor` degrades expensive blur/effects automatically while keeping all features usable. Reduced Motion disables non-essential animations in every profile.
- **Display Resolution:** Open **Set resolution** from the Desktop Context Menu (supports DISPI modes `640x480`..`2560x1440` where VRAM permits) or pre-select UEFI GOP mode via `DISPLAY.CFG` on the ESP.

## 4. Next-Generation File Explorer & Storage Safety
- **Multi-Tab & Dual-Pane Navigation:** Open multiple tabs (`Ctrl+T`), toggle side-by-side Dual Pane (`F3`), filter directory entries, and switch path spelling between Native, Windows (`C:\home\user`), and POSIX (`/home/user`) via `F2`.
- **Real Volumes Sidebar:** Displays live mounted drives (e.g., `C: RAM`, `D: FAT16` with actual free/total MiB) keyed by partition identity (`/home/.hkos/drive-letters.conf`), never raw disk order.
- **Resilient Transfers & Recycle Bin:** Cross-volume moves stage into destination, verify byte count and SHA-256 (`ct_eq`) before removing source, and retain source with marked partial destination on failure or cancel. Recycle Bin supports restore/undo for recoverable actions and honestly marks permanent deletion as **Irreversible**.
- **Data-Loss Protection:** HKOS never automatically reformats a non-blank or foreign volume; automatic boot formatting requires a full zero-byte scan of the bounded target region. Foreign filesystem writes (`ext4`, `NTFS`) remain strictly gated behind opt-in disposable test features.

## 5. Accessibility, Privacy & Optional Intelligence
- **Accessibility (`F8`):** Live semantic `A11yTree` with strict password/protected value redaction (`public_value() == None`), visual Screen Reader announcement banner (`S`; offline TTS engine honestly reports `Unavailable`), High Contrast (synced to Win32 via `WM_SYSCOLORCHANGE`/`WM_THEMECHANGED`/`SPI_GETHIGHCONTRAST` without repainting app-owned pixels), Text Size (`100%`–`200%`), Magnifier, Reduced Motion, docked QWERTY On-Screen Keyboard (`K`, routing typed keys directly to the focused window's input queue), `AdaptiveUserMode` (`Simple`/`Standard`/`Expert`), **Per-App Visual Overrides** (`PerAppVisualRegistry` with strict user-a11y priority), and one-key **Emergency Reset** (`E`).
- **Privacy & Security:** `/home/.hkos` is strictly root-only across normalized POSIX and Windows paths; cross-user home files and process signals are denied; sensitive clipboard items are excluded from history and auto-expire; protected windows cannot be captured in screenshots, thumbnails, or portals; preview providers (`pure/preview_providers.rs`) enforce magic-byte sniffing, strict no-exec for binaries, per-user LRU cache isolation, and archive traversal blocking.
- **Local-First Smart Explorer (`F9`) & Experimental Features:** The 5-tab Smart Explorer (`ui/smart_ui.rs`, `pure/smart_index.rs`) provides opt-in local hybrid search with type/size/date filters and exclusion rules, Smart Folder rule CRUD and dry-run organization previews (explicit Confirm/Cancel, never auto-deleting on similarity), `FileGraph` provenance & `FileVersionTimeline` diff/restore-to-alternate-path, searchable `ClipboardHistory` (excluding sensitive items), and `SemanticWorkspace` / `WindowRecall` / `DesktopTimeMachine` checkpoint diff & restore. M08 spatial desktop features (`pure/spatial_desk.rs`) remain strictly **off by default** (`ExperimentalFlags::all_off()`).

## 6. Cross-ABI Application Compatibility & Honest Limitations

| Capability Class | Current Verified Status | Known Limitations / Unsupported Scope |
|---|---|---|
| **Windows PE32+ (x64)** | Verified CLI (`hkwin`, `hkcrt`, `hkmsg`, `menu`, `Rar`, `UnRAR`), DX11 probe (`dxcheck`), and built-in CLR C# (`SumSquares`, `bytescan`, `classic`/`.NET Fx 4`, `modern`/`.NET 8`, WinForms & WPF modal dialogs rendered in HKOS desktop). | Host Microsoft `dotnet.exe` stops at `api-ms-win-crt-convert-l1-1-0.dll!wcstoul` (no CoreCLR JIT); not universal Win32/DirectX coverage. |
| **Windows PE32 / WOW64 (x86)** | Verified console PE32 (`WIN32.EXE`) and real MSVC x86 GUI fixture (`tools/gui32_probe.c` via `scripts/test-foreign-surfaces.ps1`: 16-cycle lifecycle, `WS_EX_LAYERED`, partial `InvalidateRect`, `SW_HIDE`/`SW_RESTORE`, focus/modal, GDI paint, Esc dismissal). | Broad third-party GDI+/Direct3D game qualification remains open. |
| **Linux ELF64 (x86_64)** | Verified static (`busybox`) and dynamic (`musl` Alpine + `glibc` `hello.elf`) CLI binaries + live Wayland SHM `xdg_toplevel` checkerboard client (`tools/wayland_probe.rs`) + `Inotify` backed by `fs::WATCH_BROKER`. | Live GTK/Qt/X11/EGL/Vulkan GUI client fixtures and `i386`/`x32` graphical qualification remain open. |
| **Hardware & Media** | Verified on Windows 10 host via QEMU 11.1.0 TCG (`SoftwareFb`, 1280x800, including 512 MiB / 2 vCPU legacy certification via `scripts/test-legacy-resource-cert.ps1`). | Physical PCs, bare-metal Intel/AMD/NVIDIA GPUs, WHPX, VirtualBox, multi-monitor physical scanout, touch/pen digitizers, hardware HDR, video screen-recording encoder, 7z inline preview, and offline TTS audio remain `NOT RUN` / unavailable. |
