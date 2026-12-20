# HKOS2 — Revolutionary Desktop, Next-Generation Explorer and Adaptive UI
**Full Codex implementation specification • UI-first • Native Windows and Linux integration • Proposed backlog**

## 0. Paste this master instruction into Codex at the HKOS2 project root

> Fully implement the HKOS2 UI/UX scope described in this guide and its machine-readable backlog. Begin with UI-critical work: the design system, compositor, desktop, window management, Explorer and accessibility. Run the continuous engineering tickets at each applicable stage. Do not start the experimental features before the stable desktop, cross-ABI window integration, storage and adaptive accessibility gates pass.
>
> Start with HKUX-01-01. Inspect and understand the existing HKOS source tree, build workflow, native UI toolkit, graphics stack, kernel, window and input management, filesystem/VFS, Win32/Win64/WOW64 and Linux ELF compatibility services, and current backlog. Locate the real implementation paths and existing partial/full features before editing. Reconcile this guide with existing ticket identifiers and verified code; extend what exists rather than create duplicate shells, drivers, window managers, ABI layers or file managers. Preserve prior source changes and the actual project architecture.
>
> Implement every selected ticket and its subtickets to functional completion with actual native UI controls and service behavior. No web-only mockup, screenshot-only demo, invented test results, dead controls, simulated file operations or fake progress. Every new window, action, settings control, visual effect or file operation must work end to end on HKOS. Where the required backend or compatibility behavior is incomplete, create a linked enabling ticket (e.g. HKUX-04-12-B01), implement the capability in the existing subsystem, test it and resume the UI ticket. If hardware, proprietary redistributables or a reference environment are unavailable, capture the blocker honestly and continue independent work; never mark that functionality verified.
>
> Ensure Windows native x64 PE32+, Windows native x86 PE32/WOW64, Linux x86_64, x32 and i386 ELF applications are integrated with the HKOS shell where their ABI/runtime support is available. Preserve and improve current .NET/CLR, WinForms, WPF, GDI/GDI+, DirectX, Linux GTK/Qt/X11/Wayland and GPU paths. First test Windows/.NET/DirectX fixtures, then Debian/Linux graphical and CLI apps. A supported app must open inside the same real HKOS desktop, use the common window manager, compositor, taskbar, input and Explorer integration, not be replaced by a mock or silently run in a virtual machine merely to pass a native-compatibility ticket. App-owned UI remains intact; theme/scale through supported APIs, not unsupported repainting or forced imitation. Use standard Windows and Linux path semantics and preserve the caller ABI.
>
> Run continuously in dependency order, autonomously within the available session and permissions. Do not wait for me to type continue after each small task. Keep a persistent status and evidence log. Work on the next ready ticket whenever a ticket is blocked, but never misclassify partial implementation as finished. Ask for user input only when truly necessary, including irreversible operations outside disposable test fixtures or unresolved architectural/credential/hardware decisions. Do not bypass security, license, authorization, sandbox or repository policies. Use existing Windows-native build scripts; no mandatory WSL, Docker or Linux build host. Build, boot and test the actual OS in the existing QEMU/VirtualBox workflow and on available physical devices. Do not claim ARM/phone ABI support from small-screen layout tests.
>
> Each ticket must include actual test results, exact changed paths, evidence of UI interactions, regression checks (legacy and modern hardware profiles, Windows/Linux apps) and failure/rollback scenarios where appropriate. New code must not break existing functionality. End each session with current build/test status, verified/partial/blocked tickets, next ready ticket list and a cumulative downloadable ZIP patch containing complete modified/new files with project-relative paths and a checksum manifest. Include removal/migration instructions for removed paths and do not package proprietary binaries, secrets or unrelated build files.
>
> **Required first actions:** Run HKUX-01-01; as soon as possible run HKUX-09-01, HKUX-09-02 and HKUX-09-04. Then start implementing the native visual design and core compositor. After each vertical slice, boot and capture real screenshots, run the applicable acceptance tests, repair issues and continue. The priority is to make the existing HKOS desktop excellent for users before implementing advanced spatial/AI-assisted features.

## 1. Scope and success criteria

The scope is exactly the three user-facing pillars:

1. **Revolutionary desktop and window management:** desktop, taskbar, Start, context menus, window lifecycle, unified native/PE/ELF windows, tiling, multiple monitors, live thumbnails, workspaces, Desktop Time Machine, cross-app docking, portals, infinite spatial desktop, intelligent layout, semantic groups and recall.
2. **Next Generation File Explorer:** fast Explorer, all available filesystems and mountpoints, standard Windows/Linux paths, network/removable devices, tabs/dual pane, previews, robust transfers, metadata, clipboard, smart folders, semantic search, duplicate detection, relationship graph, version timeline and undo.
3. **Adaptive UI, visual effects and accessibility:** original theme, efficient compositor, safe graphics effects, hardware-adaptive render profiles, touch/pen/gestures, responsive small and large displays, DPI, keyboard controls, screen readers, localization and cross-ABI accessibility.

Future voice, natural language and intent features are enabled by shared typed UI action and accessibility interfaces; a complete conversational AI assistant is outside this focused guide. AI-assisted smart search/grouping remains optional and local-first, with deterministic alternatives. The existing OS implementation and app compatibility inventory remain authoritative for baseline status; this guide defines proposed requirements and testable work, not verified implementation status.

## 2. Execution order

| Phase | Milestones | Do not advance until |
|---|---|---|
| A1 | M01 design system + M02 compositor | Original native controls, usable legacy fallback, tested GPU/foreign surfaces. |
| A2 | M03 desktop + M04 window management | Shell is usable; native/PE/ELF windows work within the same manager, including focus, geometry, modal, clipboard and monitor behavior where supported. |
| A3 | M05 Explorer/storage | Real file operations, stable paths and file picker integration; transfer integrity and error handling. |
| A4 | M06 adaptive/accessibility | Keyboard, screen reader, touch, high contrast, DPI and device-adaptive UX validated, including available Windows/Linux apps. |
| B | M07 smart desktop/Explorer | Real, permission-aware search, versioning, smart folders/relationship graph, groups and restore; manual fallback remains. |
| C | M08 spatial desktop innovations | Opt-in gated after baseline stability; experimental portals/docking/layout/ambient effects do not compromise classic desktop. |
| Continuous | M09 engineering/test/release | Begins at baseline and follows every change; complete final certification after all enabled scope. |

UI-first means the earliest visible desktop improvements should not be delayed to construct an excessive framework. Deliver end-to-end slices in actual HKOS. Dependencies may cross milestones as indicated. Prioritize P0 then P1/P2; within each phase execute the earliest ready ticket, verify it, update the state, and proceed. Continuous tasks run as dependencies become available. Tickets ending in a release gate intentionally wait for later-numbered prerequisites; do not mark a gate complete because only the earlier items passed.

## 3. Premium visual concept and interaction requirements

Implement an original HKOS design language. Suggested starting palette: deep graphite/navy dark surfaces, clean light surfaces, restrained cobalt/teal accents and subtle optional luminous highlights. Typography must remain readable, with coherent spacing, consistent line heights, icon semantics and visible focus. Use actual text/font shaping and accessible contrast in all themes. Default to polished but lightweight effects. Let users customize themes, accent, text scale, icon size, taskbar position and layout density; never require decorative graphics. Familiar keyboard shortcuts and control semantics are encouraged, but avoid visually reproducing proprietary interfaces.

### Core UI screens and behavior

| Surface | Required design and behavior |
|---|---|
| Home desktop | Original wallpaper, icon grid with user-selectable ordering, My Computer/Documents/Network default top-left and Recycle Bin bottom-right where space allows, selection rectangle, sorting, drag, context menu, lightweight notifications. |
| Taskbar/launcher | Pinned and running application groups, icons sourced from manifests/executables where possible, live previews, tray, clock, notification status, fast search, keyboard navigation; click outside/Escape closes menus. Windows/Linux/native apps appear consistently. |
| Window chrome | Clear title and state, accessible close/min/max, resize edges, optional unified frame where client contract permits; app-owned chrome honored; no duplicate titlebars or mismatched hit regions. |
| Workspace overview | Live thumbnails, named groups and desktops, search, move/restore actions, monitor layouts; keyboard-accessible non-thumbnail list alternative. |
| Explorer | Address/breadcrumb with Windows/POSIX spellings, sidebar favorites/volumes/network, tabs + dual pane, file grid/list/detail, real capacity and mount states, thumbnails/preview pane, context menu, operation progress. |
| Transfer Center | Transfer queue, per-file and total progress, actual rate/ETA, pause/resume/cancel, conflicts and per-item retry, verification and outcome; show partial completion rather than one misleading success/failure flag. |
| Search and smart folders | Filters, keyword and optional semantic results with source path/evidence, virtual folder rule editor, no surprise movement or deletion. |
| Time Machine | Supported snapshots/checkpoints, file versions or workspace geometry, compare/preview, affected objects, restore/alternate target, clear limitations. |
| Settings | Real scale, monitor arrangement and resolution, ten-second revert, contrast, language, reduced-motion, effect profiles, accessibility preferences, per-app settings and emergency reset. |
| Experimental infinite desktop | Optional zoomable spatial canvas, group containers, live portals and suggestions; visible active target, accessible alternate navigation, instant return to conventional view. |

### Rendering profiles and resource budgets

| Profile | Implementation direction |
|---|---|
| Ultra Legacy | Software renderer/basic supported framebuffer; flat surfaces, static wallpaper, minimal transition, no blur, particles, continuous preview or AI. All core capabilities remain usable. |
| Classic | Lightweight transitions and simple shadows, bounded repaint damage, low memory; no required advanced GPU. |
| Balanced | Smooth GPU-accelerated composition if available, caching and efficient motion, adaptive quality. Recommended default when suitable. |
| Premium | Hardware-driven translucency, blur, shadows, rounded clipping, fluid transitions and high-quality icons when capabilities allow. |
| Cinematic | Explicit opt-in high-end ambient effects and procedural animation on noncritical shell surfaces; budget strictly, pause on fullscreen/idle hidden/battery modes. |
| Adaptive | Detect actual backend and performance/resource pressure; degrade decorative effects and preview rate before interrupting core UI; hysteresis, manual override and safe mode. |

Respect reduced-motion, high contrast and user preferences in ALL profiles. Do not assume a GPU exists or can accelerate every graphics API. Disabling an effect must not disable an application feature. Recover device loss or failed initialization through the existing safe render path.

### Input and accessibility

Use shared central actions and event routing for pointer, touch, pen, keyboard, accessibility and future voice. Clear keyboard focus, accessible name/role/state/value, correct tab order, screen-reader announcements and shortcuts; separate OS/global gestures from app gestures and reserve emergency exit keys. High contrast and large text must not cause overlaps. Provide configurable gestures, keyboard-only navigation, on-screen keyboard, language/IME handling, captions/feedback where appropriate, and UI scale per device. Do not equate phone-size responsive layout with native ARM, telephony or mobile-device support. A non-responsive legacy app must remain reachable via zoom, safe letterboxing or external display where supported, rather than forced resizing that breaks it.

## 4. Architecture: one HKOS desktop, all supported applications

Reconcile this logical design with the real repository. These names are proposed contracts, not actual source directory names. Extend existing components instead of building parallel systems.

~~~text
HKOS shell / Explorer / settings / workspaces / accessibility
                    |
     typed user-session actions + permission checks
                    |
           unified native window registry
       app identity, geometry, state, Z-order, focus
          /                 |                 \
native HKOS apps     Windows ABI bridge       Linux ABI bridge
                     PE32+/PE32/WOW64          ELF64/x32/i386
                     HWND, GDI, DXGI,           X11/Wayland,
                     WinForms/WPF              GTK/Qt/GL/EGL
          \                 |                 /
           compositor: surfaces, damage, input
               GPU acceleration / software fallback
                    |
         existing kernel and hardware services

Explorer -> path/namespace resolver -> VFS / filesystems / providers
         -> transfer service + catalogue/index + file picker adapters
~~~

### Mandatory cross-ABI subsystem contracts

| Contract | Implementation requirements |
|---|---|
| Window registry | Stable session/window identity, originating ABI and ownership, PID/thread, title, icon, client/frame bounds, display ID, workspace, state, parent/transient/modal, focus, z-order, lifecycle generation, capability flags; reject stale handles/IDs. |
| PE/Win32 bridge | Preserve HWND and user32/win32k semantics, correct message dispatch and lifecycle, focus/capture, parent/owner hierarchy, client/nonclient geometry, min/max/show, style flags, layered/GDI surface and supported DirectX/DXGI presentation; x86/x64 and WOW64 layout differences considered. |
| ELF/Linux bridge | Existing X11/XCB and/or Wayland display paths with correct event/configure/lifecycle and buffer ownership; supported GTK/Qt decorations, modal/transient forms, focus and OpenGL/EGL/Vulkan surfaces; no claim of protocol/backend completeness absent evidence. |
| Compositor | Shared surface scheduler, dirty rectangles, occlusion, safe alpha/format/stride, cached effects, logical/physical coordinate transforms, bounded queues, GPU reset and software fallback. App-owned drawing is not arbitrarily redrawn by shell. |
| Input | Scan and key translation, text/IME and dead keys, mouse/touch/stylus mapping, capture, focus, global shortcuts, logical coordinate transform; no event leakage across apps or sessions. |
| Clipboard/drop | One permission-aware broker, MIME/native Windows clipboard formats, file URLs/path conversion, delayed render, OLE/data offers and selection ownership where supported, bounded streaming, safe drag action negotiation. |
| File picker / associations | Shell picker service invoked through existing native/Windows common dialog/Shell/Linux portal/toolkit interfaces where supported; return correct caller-specific path/handle; custom app picker remains functional. |
| DPI and theme | HKOS tokens for native UI and frame; correctly use available system metrics, app DPI awareness, theme notification and Linux desktop settings interfaces; app custom rendering remains app-owned. |
| Accessibility | Unified semantic controls, native tree, supported Windows UIA/MSAA and Linux AT-SPI adapters. A protected or inaccessible control is not guessed or exposed. |
| Workspace/session | Persist explicit structured descriptors and available app-supported state. No arbitrary foreign process memory restoration or cross-ABI magic. |
| Filesystems | VFS capabilities and authorization are source of truth; resolve namespace by caller, preserve representable metadata and expose lossy conversion; real free space and quotas, robust staging and transfer journal. |

**Suggested interface shape (adapt to repo, not actual code):**

~~~json
{
  "window_id": "session-scoped-stable-id",
  "generation": 1,
  "owner_session": "user-session-id",
  "app_id": "resolved-application-id",
  "abi": "native|pe32plus|pe32|wow64|elf64|elfx32|elf32",
  "bridge_ref": "opaque-existing-handle",
  "client_rect_logical": {"x":0,"y":0,"width":960,"height":640},
  "display_id": "stable-display-id",
  "workspace_id": "workspace-id",
  "state":"visible|hidden|minimized|maximized|fullscreen",
  "parent_window_id": null,
  "capabilities": {
    "resize":true,"capture":false,"dock":false,
    "accessible_actions":false,"restore_session":false
  }
}
~~~

Create typed action handlers for desktop/window and file actions, carrying exact stable IDs, user/session authorization, input parameters, expected result and optional rollback. Manual UI, keyboard shortcuts, touch gestures and later voice must invoke the same handler. Never give an AI provider unrestricted shell access. Permission checks run in trusted services, not only the UI.

## 5. Explorer filesystem and data integrity

Do not replace HKFS2 or existing filesystem implementations. Audit actual support and extend missing functionality via linked backlog tickets. Target HKFS2, FAT12/16/32, exFAT, NTFS, ext4, Btrfs, XFS, mounted network/removable providers, subject to real supported backend. Report read/write capability per operation and do not pretend unsupported operations work. Show real free/used disk bytes. Remove erroneous hardcoded tiny limits only after identifying the actual code and preserving real filesystem, memory, permission and capacity limits.

Path handling must be persona-aware: standard Windows drive roots, drive-relative paths, UNC where implemented, extended paths, case rules, invalid/reserved names and supported reparse-point behavior; Linux absolute/relative, mount points, symbolic links, hardlinks, case sensitivity, mode/ownership and exact encoding semantics. Display labels are not identities. Resolve trusted canonical objects and authorize before destructive operations. Map Windows/Linux path forms only when they genuinely refer to the same mounted resource. Preserve native error status and provide human-readable explanation in Explorer.

For a move across volumes, stage copy into destination, validate byte count/hash and applicable metadata, use supported atomic completion, and then remove source only if verified. For failure/cancel, retain source and identify partial destination. Respect file sharing, locks, permissions, sparse files, ACLs, timestamps, attributes, links/reparse behavior and alternate streams only where supported. If destination cannot represent important metadata, report conversion loss before commit. No automatic overwrite, deletion of similarity matches, silent destructive filesystem conversion or untrusted executable invocation from preview.

## 6. Required test matrix and release acceptance

### Cross-platform app fixture matrix (test real apps, not mocked windows)

| Class | Minimum representative fixture behavior |
|---|---|
| Native HKOS | Core Explorer, terminal, settings, app window: open, focus, min/max/restore, resize, snap, workspace, theme, input, clipboard/file picker. |
| Windows PE32+ | Legally available simple Win64 HWND/GDI editor or test harness with menus, owned modal dialog, open/save, clipboard, resize; supported DXGI/Direct3D sample and fullscreen. |
| Windows PE32/WOW64 | 32-bit equivalent; verify calling/structure and handle compatibility in real environment; legacy DPI-unaware behavior, file/drop and application launch where supported. |
| Windows .NET | .NET Framework and modern runtime GUI examples where supported: WinForms layouts, designer-generated controls/events; WPF XAML/rendering/animation/binding, async updates and native window manager integration. Validate runtime/reflection/threading separately against existing CLR backlog; no universal .NET claim based on fixture. |
| Linux x86_64 | Debian-compatible GTK, Qt and native ELF CLI/GUI fixtures using actual supported X11/Wayland paths, OpenGL/EGL/Vulkan if implemented; terminal and chooser, file/drop, input, scale. |
| Linux x32/i386 | Equivalent legal fixture where loader/runtime genuinely supported; record architecture-specific absent libraries and ABI blockers rather than claiming pass. |
| Games/media | Supported Windows DirectX and Linux GL/Vulkan/media fixtures; fullscreen, alt-tab, display changes, audio/input, compositor recovery, preview privacy. |
| Mixed desktop | Place one native + one PE + one ELF window on same workspace; focus, drag/drop, clipboard, move monitors, groups, restore, accessibility and file transfer. |

Windows/.NET/DirectX fixture runs precede Debian tests in each applicable batch; both are required for mutually supported scenarios. Record application version/build, binary format, architecture, runtime, renderer, actual observations and evidence. Use safe user-owned or legally redistributable fixtures; do not redistribute proprietary Windows binaries or vendor assets in HKOS patches. Preserve existing compatibility inventory and add real observed missing APIs, exports/syscalls, rendering/input behavior and driver dependencies as separate tickets.

### Device and performance profiles (initial proposed targets, calibrate to baseline)

| Metric/profile | Evidence required |
|---|---|
| Legacy | Software renderer on low-resource 2 vCPU/2 GB test profile where possible; manual core UI works without AI, blur or background indexing; aim for usable 30 fps during supported window motion; record actual latency/RAM. |
| Balanced | 4 vCPU/4 GB+ profile, aim for 60 fps where supported; input remains responsive during file indexing and transfer. |
| Premium | GPU-backed modern configuration where available; target display refresh-rate rendering, optional effects independently disableable, record GPU memory and frame times. |
| Latency | Proposed p95 shell input-to-visible response under 100 ms in specified configuration; investigate regression and record actual results. |
| Idle and startup | Compare identical baseline runs; avoid constant unnecessary polling, idle AI/index off by default, measure boot/launch/idle CPU/RAM, investigate greater than 10% regression vs stable baseline. |
| Layout | 800x600, 1024x768, 1366x768, 1920x1080, 4K scaled; 360x640/768x1024 layout fixtures; monitor disconnect/reconnect, mixed DPI, rotate/mirror where supported. |
| Hardware | QEMU and VirtualBox with actual host-enabled capabilities, Intel/AMD/NVIDIA where available, old physical PC, touchscreen/tablet/display docking if available; missing hardware listed NOT RUN, not passed. |
| Explorer | Directory at scale (e.g. 100k-file fixture), larger-than-RAM copies on adequate test storage, hash/metadata, disk full, USB removal, network interruption, permissions and same/cross-volume cases. |
| Faults | Disposable VM/disk only: app crash, graphics reset, malformed surface, stale handles, failed mode change, corrupt settings/index, clipboard owner exits, file errors. |
| Access | Keyboard-only workflow, screen reader, large text/high contrast/reduced motion, touch/pen, English/Romanian/Spanish and RTL sample. |
| Security | Permission and cross-user checks, protected content, inaccessible app backend, no preview/clipboard/share leak, untrusted archive/path inputs and no unauthorized destructive actions. |

These thresholds are proposed targets, not claims about existing hardware. Establish a reproducible baseline first and document a justified budget for actual profiles. Measure rather than guess.

### Required per-ticket completion criteria

1. Inspect and map specific source/ABI/service paths and existing implementation; reconcile dependencies.
2. Implement all mandatory subtasks, real UI, authorization, error/cancel handling and fallback.
3. Add unit, protocol/ABI, integration and user interaction tests as applicable.
4. Build using existing Windows-native toolchain, boot the actual OS and exercise the changed UI. For UI layout, capture real screenshots in legacy/modern/mixed DPI tests and inspect them for clipping, overflow, legibility, focus and overlap. Do not make a decorative screenshot substitute for actual feature testing.
5. Confirm cross-ABI behaviors and storage correctness, including negative tests and disabled/unavailable capabilities.
6. Record exact commands, baseline commit, changed paths, test outputs, environment, screenshots and known limitations. Fix regressions or disable new feature safely before release.
7. Update the machine-readable status record; append new enabling tickets instead of inventing completion. Preserve cumulative ZIP patches with full files, exact paths, manifests, removal/migration notes and rollback instructions.

Status vocabulary: planned, audited, in_progress, implemented_unverified, verified, verified_existing, partial, blocked, failed, experimental, not_applicable. Not_applicable requires clear scoped justification/evidence. Only verified/verified_existing count toward verified coverage. An import that resolves to a stub is not successful runtime compatibility.

Suggested evidence output location (adapt to project conventions): docs/hkos-ui/guide.md, backlog.json, status.json, reports/ui/<build>/screenshots/, compatibility-matrix.json, performance.json, tests.json, known-limitations.md and release/HKOS-UI-cumulative-patch.zip. Track full file paths, hashes and source baseline in patch manifest; never patch unknown source blindly.

## 7. Full implementation backlog

The following lists executable tickets with implementation subtasks, dependencies, and testable acceptance criteria. IDs are proposed and should be reconciled with previous HKOS ticket identifiers rather than duplicated. Dependencies are validated as an acyclic graph. All initial statuses are planned; no repository code was inspected as part of authoring this specification.


### Backlog size

**9 milestones, 124 tickets, 303 numbered implementation subtickets, 30 original requested ideas mapped.** P0=95, P1=11, P2=7, continuous=11.

| Milestone | Priority | Tickets | Focus |
|---|---|---:|---|
| M01 | P0 | 10 | UI foundation, design system and baseline |
| M02 | P0 | 15 | Graphics, compositor, animation and rendering |
| M03 | P0 | 11 | Desktop, taskbar, Start and notification shell |
| M04 | P0 | 21 | Window management, workspaces and input |
| M05 | P0 | 22 | File explorer, storage and transfer experience |
| M06 | P0 | 16 | Accessibility, responsive UI and hardware diversity |
| M07 | P1 | 11 | Smart explorer and intelligent workspaces |
| M08 | P2 | 7 | Advanced desktop spatial innovation and opt-in visual features |
| M09 | CONTINUOUS | 11 | Engineering, performance, cross-ABI and release certification |

### M01 — UI foundation, design system and baseline (P0)

#### HKUX-01-01 — Repository audit and visual baseline

**Dependencies:** None (start here)

**Implementation subtickets:**

- [ ] **HKUX-01-01.01** — Map actual UI entry points, renderer, window manager, input, shell, explorer, settings, services and build/test scripts.
- [ ] **HKUX-01-01.02** — inventory existing behavior against this backlog.
- [ ] **HKUX-01-01.03** — boot current build and capture reference screenshots and timing.

**Acceptance criteria:** Produce code-to-ticket evidence map and baseline screenshot set; existing build/smoke results recorded; no existing work marked missing merely because naming differs.

#### HKUX-01-02 — HKOS visual identity and design tokens

**Dependencies:** HKUX-01-01

**Implementation subtickets:**

- [ ] **HKUX-01-02.01** — Define original color palettes, typography, spacing, radii, elevation, icon grid, opacity, focus and motion tokens.
- [ ] **HKUX-01-02.02** — create light/dark/high-contrast themes and resource format.

**Acceptance criteria:** A single theme change updates registered native UI controls; no hardcoded duplicate palettes in migrated components; text contrast and focus verified.

#### HKUX-01-03 — Retained UI toolkit and layout primitives

**Dependencies:** HKUX-01-02

**Implementation subtickets:**

- [ ] **HKUX-01-03.01** — Extend the existing UI toolkit with responsive flex/grid/dock/stack, scroll, clipping, measuring, constraints and consistent event routing.
- [ ] **HKUX-01-03.02** — support logical units and pixel alignment.

**Acceptance criteria:** Resize complex screens without clipping or overlap at 800x600, 1366x768, 1920x1080 and 4K scaled; test hit regions and keyboard focus.

#### HKUX-01-04 — Reusable premium controls

**Dependencies:** HKUX-01-03

**Implementation subtickets:**

- [ ] **HKUX-01-04.01** — Build actual buttons, inputs, combo/list views, sliders, menus, tooltips, toggles, tabs, progress, tree, table, dialogs, split panes and empty/error/loading states.
- [ ] **HKUX-01-04.02** — support selection and accessibility metadata.

**Acceptance criteria:** Control gallery exercises disabled, pressed, focused, error and busy states; input/edit/navigation callbacks run real state changes.

#### HKUX-01-05 — Text rendering and localization

**Dependencies:** HKUX-01-03

**Implementation subtickets:**

- [ ] **HKUX-01-05.01** — Integrate font fallback, Unicode shaping, bidirectional text, line wrapping, locale-aware dates/numbers, font scaling and resource string catalogs.
- [ ] **HKUX-01-05.02** — retain bitmap fallback for legacy paths.

**Acceptance criteria:** English, Romanian, Spanish and RTL sample strings render without clipping; long labels and missing glyphs tested; settings persist language.

#### HKUX-01-06 — Icon and resource pipeline

**Dependencies:** HKUX-01-02

**Implementation subtickets:**

- [ ] **HKUX-01-06.01** — Create original HKOS icon families for all shell apps, devices, folders, file types and statuses.
- [ ] **HKUX-01-06.02** — use scalable or multi-resolution assets with cached rasterization.
- [ ] **HKUX-01-06.03** — supply fallback icon.

**Acceptance criteria:** Assets are licensed/original; shell icons stay legible at 16, 24, 32, 48, 96 logical pixels; missing assets never make controls unusable.

#### HKUX-01-07 — Unified feedback and interaction conventions

**Dependencies:** HKUX-01-04

**Implementation subtickets:**

- [ ] **HKUX-01-07.01** — Standardize hover, focus, active, selected, disabled, busy, error, success and progress states.
- [ ] **HKUX-01-07.02** — build nonblocking toasts, confirmations and inline retry.
- [ ] **HKUX-01-07.03** — reserve alerts for critical failures.

**Acceptance criteria:** UI actions respond measurably, cancellation and pending state visible, no decorative/inert buttons; keyboard-only operation passes.

#### HKUX-01-08 — Theme, profile and settings persistence

**Dependencies:** HKUX-01-02, HKUX-01-04

**Implementation subtickets:**

- [ ] **HKUX-01-08.01** — Add versioned user settings and per-user profile storage, atomic writes, safe defaults, recovery and migration.
- [ ] **HKUX-01-08.02** — implement apply/revert preview.

**Acceptance criteria:** Theme, accent, scaling and preferences survive reboot; corrupt settings restore defaults without breaking desktop.

#### HKUX-01-09 — Shared UI service contract

**Dependencies:** HKUX-01-01, HKUX-01-04

**Implementation subtickets:**

- [ ] **HKUX-01-09.01** — Expose typed asynchronous requests, cancellation, progress/error events and lifecycle to existing services.
- [ ] **HKUX-01-09.02** — establish access checks and thread-safe state.
- [ ] **HKUX-01-09.03** — separate renderer from business logic.

**Acceptance criteria:** Long operations do not freeze shell; cancellation and errors propagate; no UI thread blocking on disk/network in representative tests.

#### HKUX-01-10 — UI component QA and visual regression harness

**Dependencies:** HKUX-01-04, HKUX-01-05, HKUX-01-06

**Implementation subtickets:**

- [ ] **HKUX-01-10.01** — Create deterministic screenshots, interaction tests, theme snapshots, resize matrix and layout diagnostics integrated with existing Windows build scripts.

**Acceptance criteria:** Baseline captures reviewed; automated overlap/overflow, focus and contrast checks flag injected faults; failed tests retain logs and screenshots.

### M02 — Graphics, compositor, animation and rendering (P0)

#### HKUX-02-01 — Compositor capability inspection and architecture

**Dependencies:** HKUX-01-01, HKUX-01-09

**Implementation subtickets:**

- [ ] **HKUX-02-01.01** — Identify actual framebuffer/GPU pathways, surface lifecycle, damage tracking and platform backend capabilities.
- [ ] **HKUX-02-01.02** — define capability probes and safe render profiles.

**Acceptance criteria:** Software and hardware backend selection is observable; no claims of unavailable acceleration; boot still works on baseline VM.

#### HKUX-02-02 — Efficient compositing and frame scheduling

**Dependencies:** HKUX-02-01

**Implementation subtickets:**

- [ ] **HKUX-02-02.01** — Implement damage regions, surface caching, vsync where supported, bounded queues, dirty-only repaint and occlusion.
- [ ] **HKUX-02-02.02** — keep input responsiveness independent of presentation.

**Acceptance criteria:** Moving windows produces no uncontrolled full-screen redraw; measure frame/input latency and desktop CPU at idle and under stress.

#### HKUX-02-03 — GPU acceleration with fallback

**Dependencies:** HKUX-02-02

**Implementation subtickets:**

- [ ] **HKUX-02-03.01** — Connect supported GPU backends and graphics primitives through the existing driver interface.
- [ ] **HKUX-02-03.02** — provide software renderer and reset/recovery.
- [ ] **HKUX-02-03.03** — avoid mandatory modern GPU features.

**Acceptance criteria:** Compositor renders equivalent controls in both backends; device-loss simulation recovers without killing apps; unknown hardware chooses safe mode.

#### HKUX-02-04 — Original premium visual effects

**Dependencies:** HKUX-02-03, HKUX-01-02

**Implementation subtickets:**

- [ ] **HKUX-02-04.01** — Implement adjustable soft shadows, subtle transparency, blur behind supported surfaces, rounded clipping, gradients and depth.
- [ ] **HKUX-02-04.02** — use caching and per-surface effect budgets.

**Acceptance criteria:** Premium profile visibly enhances shell; contrast stays readable; no effect is required to navigate; performance gate rejects runaway allocations.

#### HKUX-02-05 — Motion and transition engine

**Dependencies:** HKUX-02-02, HKUX-01-07

**Implementation subtickets:**

- [ ] **HKUX-02-05.01** — Provide interruptible easing/spring animation for opening, minimizing, maximizing, menus, focus, workspace changes and drag previews.
- [ ] **HKUX-02-05.02** — synchronize to frame clock.

**Acceptance criteria:** Rapid reversed animations settle in correct final state; reduced-motion disables nonessential animation; no input dead period.

#### HKUX-02-06 — Adaptive performance and visual profiles

**Dependencies:** HKUX-02-03, HKUX-02-04, HKUX-02-05

**Implementation subtickets:**

- [ ] **HKUX-02-06.01** — Profiles Ultra Legacy, Classic, Balanced, Premium, Cinematic and Adaptive.
- [ ] **HKUX-02-06.02** — measure frame budget, GPU memory, thermal/battery constraints when available.
- [ ] **HKUX-02-06.03** — hysteresis, manual override and safe degradation.

**Acceptance criteria:** Switch profiles without reboot or loss of work; simulated slow GPU reduces effects before shell responsiveness degrades; legacy works without GPU.

#### HKUX-02-07 — DPI, resolution and multi-screen compositor

**Dependencies:** HKUX-02-03, HKUX-01-03

**Implementation subtickets:**

- [ ] **HKUX-02-07.01** — Per-display scale, logical coordinates, fractional scaling where supported, rotation, EDID/display modes and mixed refresh rates.
- [ ] **HKUX-02-07.02** — align input and surface transforms.

**Acceptance criteria:** Mixed 100/150/200% displays preserve hit tests and placement; 800x600 to 4K resolution change does not lose windows.

#### HKUX-02-08 — Live thumbnails and previews

**Dependencies:** HKUX-02-02, HKUX-02-03

**Implementation subtickets:**

- [ ] **HKUX-02-08.01** — Capture window previews with privacy opt-out, invalidation, bounded memory and low-rate refresh for inactive clients.
- [ ] **HKUX-02-08.02** — secure/protected surfaces show placeholder.

**Acceptance criteria:** Taskbar and workspace previews update from live apps; no protected content leakage; off-screen refresh is throttled.

#### HKUX-02-09 — Background and ambient desktop rendering

**Dependencies:** HKUX-02-04, HKUX-02-06

**Implementation subtickets:**

- [ ] **HKUX-02-09.01** — Support wallpaper fit/crop, slideshow, per-monitor wallpaper, optional animated backgrounds and low-power pause.
- [ ] **HKUX-02-09.02** — provide static defaults.

**Acceptance criteria:** Animations pause in battery/focus/fullscreen mode as configured; no unnecessary GPU work on hidden wallpaper.

#### HKUX-02-11 — Windows graphics surface integration

**Dependencies:** HKUX-02-03, HKUX-02-07

**Implementation subtickets:**

- [ ] **HKUX-02-11.01** — Audit existing GDI, GDI+, DIB, layered-window and DWM-related surface paths.
- [ ] **HKUX-02-11.02** — route supported Win32/Win64 window surfaces through compositor with alpha, clip, dirty rectangles and lifetime accounting.
- [ ] **HKUX-02-11.03** — integrate supported DXGI swapchain/Direct3D presentation without copying unnecessarily.
- [ ] **HKUX-02-11.04** — preserve HWND-facing behavior.

**Acceptance criteria:** PE32 and PE32+ test windows repaint correctly after occlusion, resize and restore; layered transparency works if supported; test GDI and supported DXGI present/resize; destroy surfaces without leak.

#### HKUX-02-12 — Linux graphical surface integration

**Dependencies:** HKUX-02-03, HKUX-02-07

**Implementation subtickets:**

- [ ] **HKUX-02-12.01** — Audit existing X11/XCB and Wayland implementations or adapters, configure/resize/present lifecycle, buffer import/release, damage, alpha and decoration negotiation.
- [ ] **HKUX-02-12.02** — connect supported OpenGL/EGL/Vulkan paths to native surfaces.
- [ ] **HKUX-02-12.03** — do not silently substitute a VM or proprietary implementation.

**Acceptance criteria:** Launch available Linux GTK/Qt/X11/Wayland fixture classes; correct repaint, resize and clean buffer release; isolate unavailable protocols/backend gaps as dependency tickets.

#### HKUX-02-13 — Foreign app GPU and fullscreen presentation

**Dependencies:** HKUX-02-11, HKUX-02-12

**Implementation subtickets:**

- [ ] **HKUX-02-13.01** — Arbitrate native/foreign apps' GPU queues and swapchains, fullscreen/borderless modes, present synchronization, resolution and device-loss handling.
- [ ] **HKUX-02-13.02** — disable or bypass expensive effects for focused fullscreen when necessary.
- [ ] **HKUX-02-13.03** — keep switcher and emergency keys usable.

**Acceptance criteria:** Supported Windows DirectX and Linux GL/Vulkan samples enter/leave fullscreen, alt-tab and move monitor without hanging compositor; test software fallback and device-loss path; log unsupported feature levels.

#### HKUX-02-14 — Color, pixel format and capture correctness

**Dependencies:** HKUX-02-03, HKUX-02-07

**Implementation subtickets:**

- [ ] **HKUX-02-14.01** — Negotiate bpp/stride, RGB/BGR/alpha/premultiplication, surface transforms, scaling and supported color-space/HDR capabilities.
- [ ] **HKUX-02-14.02** — handle secure/protected content and cross-ABI thumbnail/capture rules.

**Acceptance criteria:** Fixture color/alpha gradients match reference within documented tolerance; no upside-down, black or corrupted surfaces; HDR unsupported honestly; private capture blocked.

#### HKUX-02-15 — Compositor reliability and performance isolation

**Dependencies:** HKUX-02-03, HKUX-02-11, HKUX-02-12

**Implementation subtickets:**

- [ ] **HKUX-02-15.01** — Validate dimensions/stride/buffer ownership from apps, cap surface and frame queues, disconnect unhealthy client, avoid lock inversion, track GPU surface memory by app, preserve shell independently on app/device failure.

**Acceptance criteria:** Malformed geometry and oversized surface tests fail safely; one frozen or killed app does not freeze unrelated windows; memory returns after repeated open-close cycles.

#### HKUX-02-10 — Graphics compatibility regression suite

**Dependencies:** HKUX-02-03, HKUX-02-07, HKUX-01-10, HKUX-02-11, HKUX-02-12, HKUX-02-13, HKUX-02-14, HKUX-02-15

**Implementation subtickets:**

- [ ] **HKUX-02-10.01** — Exercise existing Windows GDI/DirectX, Linux graphical clients and native HKOS surfaces on supported backends.
- [ ] **HKUX-02-10.02** — test display changes, device loss, color and input mapping.

**Acceptance criteria:** Known-good compatibility samples still work; record tested DirectX/ELF paths and unsupported features separately; renderer crash has safe fallback. Windows GDI/DXGI and Linux X11/Wayland/GL surface fixtures verified where supported; record compositing, fallback and application outcomes per ABI.

### M03 — Desktop, taskbar, Start and notification shell (P0)

#### HKUX-03-01 — Desktop spatial layout and icon rules

**Dependencies:** HKUX-01-03, HKUX-01-06, HKUX-02-02

**Implementation subtickets:**

- [ ] **HKUX-03-01.01** — Restore and improve desktop icon grid, selection rectangle, sorting, auto-arrange, drag/drop, shortcuts and per-monitor placement.
- [ ] **HKUX-03-01.02** — default top-left Computer/Documents/Network, bottom-right Recycle Bin if space permits.

**Acceptance criteria:** Icons can be selected with mouse/keyboard/touch; layout persists and recovers after resolution change; shortcuts invoke real targets.

#### HKUX-03-02 — Premium taskbar and system tray

**Dependencies:** HKUX-03-01, HKUX-02-08

**Implementation subtickets:**

- [ ] **HKUX-03-02.01** — Build running/pinned app groups, progress badges, live thumbnails, tray overflow, clock/date and configurable placement.
- [ ] **HKUX-03-02.02** — unify Windows, Linux and HKOS process identities.

**Acceptance criteria:** Launch/switch/minimize/close from taskbar; duplicates not created for same app group; tray handles removable devices, network and audio status.

#### HKUX-03-03 — Start menu and application launcher

**Dependencies:** HKUX-03-02, HKUX-01-04

**Implementation subtickets:**

- [ ] **HKUX-03-03.01** — Create discoverable app list, categories, pinned items, recent files, power controls, keyboard search and responsive sizing.
- [ ] **HKUX-03-03.02** — close when clicking outside or Escape.

**Acceptance criteria:** Search, pin/unpin, arrow navigation and launch work for installed apps; power controls request real service operations.

#### HKUX-03-04 — Context menu consistency and shortcuts

**Dependencies:** HKUX-03-01, HKUX-03-03

**Implementation subtickets:**

- [ ] **HKUX-03-04.01** — Desktop/file/window/taskbar context menus with permissions, selection context, visible shortcut labels, submenu keyboard handling and touch long press.
- [ ] **HKUX-03-04.02** — central shortcut registry.

**Acceptance criteria:** Desktop context menu includes resolution, system/process monitor, settings and refresh; shortcuts avoid conflicts and obey focus; menus close correctly. Each context operation routes through a real service; process manager/resolution commands use existing functional endpoints.

#### HKUX-03-05 — Quick settings and hardware indicators

**Dependencies:** HKUX-03-02, HKUX-01-09

**Implementation subtickets:**

- [ ] **HKUX-03-05.01** — Network, audio, Bluetooth, brightness, battery, notifications and accessible toggles backed by actual hardware service state.
- [ ] **HKUX-03-05.02** — show disconnected/unavailable states.

**Acceptance criteria:** Toggles and sliders perform reversible actions with status updates; absent hardware displays truthful state.

#### HKUX-03-06 — Notification center, history and focus

**Dependencies:** HKUX-03-02, HKUX-01-07

**Implementation subtickets:**

- [ ] **HKUX-03-06.01** — Unified notifications across supported app APIs, grouping, priority, do-not-disturb, quiet hours, action callbacks and persistent history with privacy retention.

**Acceptance criteria:** Notification actions open right target; focus mode suppresses low-priority alerts but critical ones remain; dismiss and clear persist.

#### HKUX-03-07 — Widgets and dashboard

**Dependencies:** HKUX-03-01, HKUX-03-05

**Implementation subtickets:**

- [ ] **HKUX-03-07.01** — Optional lightweight widgets for system metrics, storage, calendar, tasks and devices.
- [ ] **HKUX-03-07.02** — typed provider API, sandbox and resource budgets.
- [ ] **HKUX-03-07.03** — no mandatory network calls.

**Acceptance criteria:** Users add/remove/rearrange widgets; disabled widgets stop polling; stale data clearly marked.

#### HKUX-03-08 — Screenshot and recording foundation

**Dependencies:** HKUX-02-02, HKUX-03-04

**Implementation subtickets:**

- [ ] **HKUX-03-08.01** — Support Print Screen and region/window/fullscreen capture.
- [ ] **HKUX-03-08.02** — clipboard/file save, privacy exclusions, screen recorder only if encoder supported.
- [ ] **HKUX-03-08.03** — expose UI and keyboard commands.

**Acceptance criteria:** Screenshots match selected regions across mixed DPI; save and paste work; protected captures are excluded and recording reports unsupported devices.

#### HKUX-03-09 — Desktop modes and focus interface

**Dependencies:** HKUX-03-02, HKUX-03-06, HKUX-03-07

**Implementation subtickets:**

- [ ] **HKUX-03-09.01** — Configurable Work, Gaming, Entertainment, Presentation, Child-friendly and Minimalist layouts.
- [ ] **HKUX-03-09.02** — change notification/visual policies without terminating apps.

**Acceptance criteria:** Switch modes and restore original layout; child-friendly mode is not represented as a security boundary unless account restrictions exist; no data loss.

#### HKUX-03-10 — Shell crash resilience and startup

**Dependencies:** HKUX-03-01, HKUX-03-03, HKUX-01-08

**Implementation subtickets:**

- [ ] **HKUX-03-10.01** — Separate shell lifecycle from app sessions.
- [ ] **HKUX-03-10.02** — background service recovery, state checkpoint and watchdog backoff.
- [ ] **HKUX-03-10.03** — show safe restart options.

**Acceptance criteria:** Killing shell preserves independent app processes, restarts shell with recoverable layout; repeated failure triggers safe desktop.

#### HKUX-03-11 — First desktop quality gate

**Dependencies:** HKUX-03-01, HKUX-03-02, HKUX-03-03, HKUX-03-04, HKUX-03-05, HKUX-03-06, HKUX-03-08, HKUX-03-10

**Implementation subtickets:**

- [ ] **HKUX-03-11.01** — End-to-end boot to desktop, open settings/explorer/app, context menu, clipboard, screenshot and power interactions.
- [ ] **HKUX-03-11.02** — compare visual regression captures.

**Acceptance criteria:** All visible shell controls have real handlers or honest unavailable state; legacy 800x600 and modern 4K smoke tests pass.

### M04 — Window management, workspaces and input (P0)

#### HKUX-04-01 — Unified top-level window lifecycle

**Dependencies:** HKUX-02-02, HKUX-03-02

**Implementation subtickets:**

- [ ] **HKUX-04-01.01** — Unify native shell windows and Windows/Linux top-level application surfaces.
- [ ] **HKUX-04-01.02** — title, icons, focus, activation, min/max/restore/close and modal ownership.

**Acceptance criteria:** One of each supported application type participates in desktop/taskbar; modality and close respect app veto; orphaned surfaces cleaned up.

#### HKUX-04-02 — Window snapping, tiling and docking

**Dependencies:** HKUX-04-01, HKUX-02-07

**Implementation subtickets:**

- [ ] **HKUX-04-02.01** — Edge/corner snapping, keyboard layouts, resize handles, tiling suggestions, independent floating windows and saved snap presets.

**Acceptance criteria:** Drag and shortcut paths work on mixed monitor geometry; min-size constraints respected; snapping can be disabled.

#### HKUX-04-03 — Multi-desktop workspace manager

**Dependencies:** HKUX-04-01, HKUX-02-08

**Implementation subtickets:**

- [ ] **HKUX-04-03.01** — Add named virtual desktops, overview with live thumbnails, move/copy window grouping metadata, shortcut navigation, per-workspace wallpaper and persistence.

**Acceptance criteria:** Create/delete/rename desktops without terminating apps; move window across workspaces; restored layout maps to current monitors.

#### HKUX-04-04 — Multi-monitor continuity

**Dependencies:** HKUX-04-01, HKUX-02-07

**Implementation subtickets:**

- [ ] **HKUX-04-04.01** — Extend/duplicate mode, display menu, drag between monitors, safe reposition on disconnect, preferred monitor and display configuration transactions.

**Acceptance criteria:** Unplug primary display: windows remain reachable; move between scales correctly; display topology restores when reattached.

#### HKUX-04-05 — Resolution confirmation and recovery

**Dependencies:** HKUX-04-04, HKUX-03-04

**Implementation subtickets:**

- [ ] **HKUX-04-05.01** — Add desktop Resolution popup with available modes, preview, ten-second revert timer, Keep/Cancel and saved configuration after acceptance.

**Acceptance criteria:** Unconfirmed or failed mode automatically rolls back; confirmed choice survives reboot; safe default if monitor changes.

#### HKUX-04-06 — Window switcher and searchable overview

**Dependencies:** HKUX-04-01, HKUX-04-03

**Implementation subtickets:**

- [ ] **HKUX-04-06.01** — Alt+Tab, Win+Tab style familiar functional shortcuts with original visual design.
- [ ] **HKUX-04-06.02** — MRU, grouping, preview, keyboard navigation and title search.

**Acceptance criteria:** Rapid switching does not lose focus or activate hidden modal incorrectly; preview memory stays bounded.

#### HKUX-04-07 — Session and workspace snapshots

**Dependencies:** HKUX-04-03, HKUX-01-08

**Implementation subtickets:**

- [ ] **HKUX-04-07.01** — Save process launch descriptors, open file references if exposed, geometry, monitor topology and app-supported session restore.
- [ ] **HKUX-04-07.02** — user selects what to restore.

**Acceptance criteria:** Restore after normal logout/reboot with missing apps/files safely reported; never imply unsaved third-party memory is recoverable.

#### HKUX-04-08 — Input router and modality arbitration

**Dependencies:** HKUX-01-03, HKUX-04-01

**Implementation subtickets:**

- [ ] **HKUX-04-08.01** — Integrate mouse, keyboard, touchpad, touch, stylus and supported controllers.
- [ ] **HKUX-04-08.02** — pointer capture, drag thresholds, double-click, wheel, gestures, keyboard repeat and IME routing.

**Acceptance criteria:** Mouse selection and double-click work in desktop and apps; touch/pointer capture releases on window close; IME text entry works.

#### HKUX-04-09 — Universal drag/drop and clipboard basics

**Dependencies:** HKUX-04-08, HKUX-01-09

**Implementation subtickets:**

- [ ] **HKUX-04-09.01** — Define MIME/format conversions across shell, native, Windows and Linux paths.
- [ ] **HKUX-04-09.02** — drag files/text/images between supported apps.
- [ ] **HKUX-04-09.03** — safe clipboard ownership, size bounds and delayed rendering.

**Acceptance criteria:** Copy/paste and drag supported content across app types without losing file integrity; unsupported app adapters provide explicit failure.

#### HKUX-04-10 — Terminal interaction and console UX

**Dependencies:** HKUX-04-08, HKUX-04-09

**Implementation subtickets:**

- [ ] **HKUX-04-10.01** — Mouse text selection, right-click copy/paste, scrollback, keyboard shortcuts, tabs, split panes, optional shell selection for HKOS/MS-DOS/Linux/PowerShell as available.
- [ ] **HKUX-04-10.02** — eliminate unintended log text in interactive prompt.

**Acceptance criteria:** Selection copies exact text, paste respects shell safety; resize and long output stable; diagnostic logs separated.

#### HKUX-04-12 — Windows HWND/NT window contract

**Dependencies:** HKUX-04-01, HKUX-02-11

**Implementation subtickets:**

- [ ] **HKUX-04-12.01** — Audit Win32/Win64/WOW64 user32/win32k paths and maintain per-process/thread window IDs, ownership/parent-child, styles, visibility, z-order, focus, capture and DPI awareness.
- [ ] **HKUX-04-12.02** — map actual show/min/max/restore/close/position transitions to native WM.
- [ ] **HKUX-04-12.03** — dispatch compatible message/event sequence, never bypass guest ABI semantics.

**Acceptance criteria:** Run PE32, PE32+ and supported WOW64 HWND fixtures testing WM_CREATE/SHOWWINDOW, size/move, focus, modal owned windows, menus and close veto; record expected/observed transitions; no app-specific hardcoded result.

#### HKUX-04-13 — Linux X11/Wayland window contract

**Dependencies:** HKUX-04-01, HKUX-02-12

**Implementation subtickets:**

- [ ] **HKUX-04-13.01** — Integrate supported toplevel, transient, modal, popup, configure/ack, window states, activation, geometry, client/server decorations and protocol events.
- [ ] **HKUX-04-13.02** — map window identity to native session registry.
- [ ] **HKUX-04-13.03** — support supported X11-to-native or Wayland clients without inventing features.

**Acceptance criteria:** GTK and Qt fixtures use actual supported display protocols; validate modal/popups, maximize, close, focus, resize and input; unsupported protocol capabilities listed, not faked.

#### HKUX-04-14 — Unified application identity and taskbar projection

**Dependencies:** HKUX-04-12, HKUX-04-13, HKUX-03-02

**Implementation subtickets:**

- [ ] **HKUX-04-14.01** — Associate native/PE/ELF windows with process tree, app manifest/executable/desktop-entry identity, app-provided icon/title and status.
- [ ] **HKUX-04-14.02** — track transient windows and splash screens.
- [ ] **HKUX-04-14.03** — present coherent pin/group/launch/switch/relaunch actions and prevent ID reuse races.

**Acceptance criteria:** Open multiple instances of a native, Windows and Linux fixture; taskbar grouping and title/icon changes correct, per-window close affects right process; crashed/reused PID cannot activate wrong app.

#### HKUX-04-15 — Foreign application keyboard, IME and pointer bridge

**Dependencies:** HKUX-04-08, HKUX-04-12, HKUX-04-13

**Implementation subtickets:**

- [ ] **HKUX-04-15.01** — Translate logical coordinates, scan/key codes, modifiers, keyboard layout, pointer capture, wheel, touch and text composition into supported Win32 messages/raw input and X/Wayland events.
- [ ] **HKUX-04-15.02** — handle AltGr, dead keys, accelerators, focus, on-screen keyboard and IME.
- [ ] **HKUX-04-15.03** — avoid duplicate key delivery.

**Acceptance criteria:** Foreign editor receives exact Romanian/Spanish/English text and expected keyboard/mouse actions; key up after focus loss; popup/input capture never traps desktop; tests across mixed DPI.

#### HKUX-04-16 — Foreign app clipboard and drag/drop protocol bridge

**Dependencies:** HKUX-04-09, HKUX-04-12, HKUX-04-13, HKUX-04-15

**Implementation subtickets:**

- [ ] **HKUX-04-16.01** — Support Win32 clipboard formats/Unicode text, file drops and OLE data objects where present.
- [ ] **HKUX-04-16.02** — X11 selections and Wayland data offers where present.
- [ ] **HKUX-04-16.03** — map MIME, text encoding, file list URLs and copy/move effects through permission-aware async broker.
- [ ] **HKUX-04-16.04** — support delayed ownership and stream large payloads.
- [ ] **HKUX-04-16.05** — do not claim arbitrary OLE/Wayland interoperability.

**Acceptance criteria:** Copy Unicode text, image and safe file list in both directions native↔Windows↔Linux for supported adapters; test large payload, malicious URI/path, clipboard owner exits, cancelled drop and permissions; native user-visible conflict handling.

#### HKUX-04-17 — Foreign window geometry, DPI and theme notifications

**Dependencies:** HKUX-04-12, HKUX-04-13, HKUX-02-07, HKUX-01-08

**Implementation subtickets:**

- [ ] **HKUX-04-17.01** — Maintain client-vs-frame geometry, non-client metrics and transforms.
- [ ] **HKUX-04-17.02** — respect app-owned decorations and Windows DPI-awareness.
- [ ] **HKUX-04-17.03** — send supported DPI/configure/theme/system-color changes and handle scaling fallback.
- [ ] **HKUX-04-17.04** — expose original HKOS decoration style where contract permits.

**Acceptance criteria:** Move legacy DPI-unaware Win32 and supported per-monitor aware PE, GTK/Qt across mixed scale; no clipped titlebar or mismatched pointer; native menu/theme updates; app-owned rendering not forcibly recolored.

#### HKUX-04-18 — Cross-ABI modal, focus, Z-order and input isolation

**Dependencies:** HKUX-04-12, HKUX-04-13, HKUX-04-15

**Implementation subtickets:**

- [ ] **HKUX-04-18.01** — Model parent/owner/transient/modal scope and stacking, topmost policy, requested focus and activation timestamps.
- [ ] **HKUX-04-18.02** — prevent focus stealing, off-workspace popups and blocked input chains.
- [ ] **HKUX-04-18.03** — route safe desktop switch/emergency keys independently.

**Acceptance criteria:** Test overlapping native/PE/ELF windows, child dialogs, menus, focus-stealing fixture, stuck input and app crash; keyboard goes only to correct session/window; modal does not block unrelated application.

#### HKUX-04-19 — Application-specific shell interop and compatibility fallbacks

**Dependencies:** HKUX-04-14, HKUX-04-17, HKUX-04-18

**Implementation subtickets:**

- [ ] **HKUX-04-19.01** — Provide optional supported window adapter capabilities, taskbar progress, notification, jump/recent affordances, icons and file association.
- [ ] **HKUX-04-19.02** — fall back to generic shell metadata if app does not expose functionality.
- [ ] **HKUX-04-19.03** — report capability per ABI/app.

**Acceptance criteria:** Existing app works with generic shell even without adapter; adapter-enhanced fixture uses verified functions; no invisible or inert shell menu item claiming unavailable feature.

#### HKUX-04-20 — Managed application interoperability (.NET UI)

**Dependencies:** HKUX-04-12, HKUX-04-15, HKUX-04-17, HKUX-02-13

**Implementation subtickets:**

- [ ] **HKUX-04-20.01** — Use existing CLR/loaders and Windows compatibility code to validate WinForms controls/control events, WPF XAML/rendering/animation, managed threading/dispatcher and async updates as supported.
- [ ] **HKUX-04-20.02** — ensure native compositor sees real application windows.
- [ ] **HKUX-04-20.03** — do not implement a separate managed UI shim solely for tests.

**Acceptance criteria:** Run legally available WinForms and WPF fixtures (x86/x64/framework/runtime variants as supported), test resize/layout, input, menus/dialog, text, binding and animation; restore unsupported items to existing .NET backlog with evidence.

#### HKUX-04-21 — Window movement and accessibility across all application kinds

**Dependencies:** HKUX-04-12, HKUX-04-13, HKUX-04-17, HKUX-04-18, HKUX-04-20

**Implementation subtickets:**

- [ ] **HKUX-04-21.01** — Build end-to-end interactive fixtures that move, resize, snap, group, dock, focus and restore native, Windows and Linux windows together.
- [ ] **HKUX-04-21.02** — verify app state preservation and WM event outcomes throughout.

**Acceptance criteria:** Document capability matrix per test fixture and actual ABI; no false pass for unavailable architecture/runtime; detect regressions in foreign app event/state.

#### HKUX-04-11 — Window management release gate

**Dependencies:** HKUX-04-01, HKUX-04-02, HKUX-04-03, HKUX-04-04, HKUX-04-05, HKUX-04-06, HKUX-04-07, HKUX-04-09, HKUX-04-10, HKUX-04-12, HKUX-04-13, HKUX-04-14, HKUX-04-15, HKUX-04-16, HKUX-04-17, HKUX-04-18, HKUX-04-19, HKUX-04-20, HKUX-04-21

**Implementation subtickets:**

- [ ] **HKUX-04-11.01** — Regression suite for window lifecycle, modal/focus, monitor change, drag/drop, clipboard and console.
- [ ] **HKUX-04-11.02** — stress with many mixed ABI apps within hardware limits.

**Acceptance criteria:** No lost window, input capture leak or unrecoverable focus; geometry and app state restored to supported extent. Include Windows PE32+/PE32/WOW64 and Linux ELF64/x32/i386 capability matrix, real input/clipboard/modal/geometry evidence; unavailable cases not counted as passed.

### M05 — File explorer, storage and transfer experience (P0)

#### HKUX-05-01 — Unified namespace and path resolver

**Dependencies:** HKUX-01-01, HKUX-01-09

**Implementation subtickets:**

- [ ] **HKUX-05-01.01** — Audit existing HKFS2/FAT/NTFS/exFAT/ext4/Btrfs/XFS capabilities.
- [ ] **HKUX-05-01.02** — preserve Windows C:\ and UNC plus POSIX paths, correct case and permissions per filesystem.
- [ ] **HKUX-05-01.03** — display real mount capabilities.

**Acceptance criteria:** Resolve standard supported Windows/Linux paths, spaces, Unicode and symlinks safely; no fabricated write capability or disk size.

#### HKUX-05-02 — Explorer navigation and dual pane UI

**Dependencies:** HKUX-05-01, HKUX-01-04, HKUX-03-01

**Implementation subtickets:**

- [ ] **HKUX-05-02.01** — Breadcrumbs, editable address bar, Back/Forward/Up, sidebar drives/favorites/network, tabs, split view and keyboard traversal.
- [ ] **HKUX-05-02.02** — preserve existing file operations.

**Acceptance criteria:** Navigate real device/folder hierarchies by click, typing and shortcuts; permission errors informative; multiple explorer windows independent.

#### HKUX-05-03 — Computer and device storage view

**Dependencies:** HKUX-05-01, HKUX-03-05

**Implementation subtickets:**

- [ ] **HKUX-05-03.01** — Map recognized partitions/drives, mount points, free/used capacity, filesystem and encryption/read-write state.
- [ ] **HKUX-05-03.02** — auto-mount policy for removable media.
- [ ] **HKUX-05-03.03** — safe eject.

**Acceptance criteria:** Capacity computed from actual filesystem; USB attach/detach updates; eject blocked while in use with clear explanation.

#### HKUX-05-04 — Explorer list, grid, details and previews

**Dependencies:** HKUX-05-02, HKUX-02-03

**Implementation subtickets:**

- [ ] **HKUX-05-04.01** — Virtualized lists for large directories, thumbnail/icon modes, sort/group/filter, customizable columns and metadata.
- [ ] **HKUX-05-04.02** — asynchronous thumbnail cache, file association.

**Acceptance criteria:** Large directory stays responsive; missing thumbnail provider falls back; preview generation respects permissions and resource limits.

#### HKUX-05-08 — File search foundation and saved views

**Dependencies:** HKUX-05-02, HKUX-05-04

**Implementation subtickets:**

- [ ] **HKUX-05-08.01** — Fast filename/path/type/date/size filters, incremental indexed metadata, manual scan fallback, virtual saved searches and index exclusion settings.

**Acceptance criteria:** Find expected files across approved volumes; offline/unmounted data not falsely opened; query latency measured and result provenance shown.

#### HKUX-05-10 — Disk and partition management UX

**Dependencies:** HKUX-05-03, HKUX-01-09

**Implementation subtickets:**

- [ ] **HKUX-05-10.01** — Display real devices and partition layouts, formatting/mounting/resizing only where backend supports it.
- [ ] **HKUX-05-10.02** — destructive operations require exact target and confirmation, verify capacity and health.

**Acceptance criteria:** Operate only on disposable test disks; invalid partition changes blocked; no silent erase; unsupported tools clearly disabled.

#### HKUX-05-12 — Cross-platform path and namespace conformance

**Dependencies:** HKUX-05-01, HKUX-04-12, HKUX-04-13

**Implementation subtickets:**

- [ ] **HKUX-05-12.01** — Resolve Windows drive letters, drive-relative/root-relative paths, UNC where supported, extended-length names where supported, DOS reserved names and device syntax, and POSIX absolute/relative paths, mountpoints and case rules according to caller ABI.
- [ ] **HKUX-05-12.02** — explicitly separate display path from canonical object identity.
- [ ] **HKUX-05-12.03** — validate traversal, symlink loops and path normalization before operations.

**Acceptance criteria:** Test valid Windows/POSIX spellings for same authorized object, case-collision names, Unicode, spaces, long paths, trailing separators, invalid DOS names, UNC unavailable state, symlink traversal and cross-user denial; caller-specific errors preserved.

#### HKUX-05-05 — Full file operations and properties

**Dependencies:** HKUX-05-02, HKUX-04-09, HKUX-05-12

**Implementation subtickets:**

- [ ] **HKUX-05-05.01** — Create, rename, delete, copy, move, multi-select, drag/drop, attributes, permissions, properties, conflict dialog and cross-filesystem metadata mapping.
- [ ] **HKUX-05-05.02** — preserve raw errors.

**Acceptance criteria:** Operations verified end-to-end on each supported filesystem; failures affect only affected items; read-only mounts reject edits truthfully.

#### HKUX-05-06 — Transfer center and resilient queue

**Dependencies:** HKUX-05-05, HKUX-01-09

**Implementation subtickets:**

- [ ] **HKUX-05-06.01** — Persistent job queue, pause/resume/cancel, bounded parallelism, per-file progress, total bytes/files, speed/ETA, retry DNS/I/O where safe, partial-file handling and hash verification.
- [ ] **HKUX-05-06.02** — no hardcoded tiny quotas.

**Acceptance criteria:** Copy larger-than-RAM test files when storage allows, verify SHA-256; recover recoverable jobs across restart; injected failure retries individual item, not whole batch.

#### HKUX-05-07 — Recycle Bin and undoable file operations

**Dependencies:** HKUX-05-05, HKUX-01-08

**Implementation subtickets:**

- [ ] **HKUX-05-07.01** — Per-volume recycle/restore, safe delete policy, permanent-delete confirmation, conflict recovery, operation journals and rename/move undo.
- [ ] **HKUX-05-07.02** — don't promise reversal when data absent.

**Acceptance criteria:** Restore deleted file to original or alternate location; volume missing and name conflicts handled; non-reversible actions labeled.

#### HKUX-05-09 — File preview and archive integration

**Dependencies:** HKUX-05-04, HKUX-05-05

**Implementation subtickets:**

- [ ] **HKUX-05-09.01** — Show safe text/image/PDF/media/code previews when decoders available.
- [ ] **HKUX-05-09.02** — archive browse/extract/create using vetted libraries and safe paths.
- [ ] **HKUX-05-09.03** — open-with and default app UI.

**Acceptance criteria:** Preview without executing untrusted content; traversal archive blocked; corrupt archive gives actionable error; associations persist.

#### HKUX-05-13 — Filesystem metadata and identity preservation

**Dependencies:** HKUX-05-05, HKUX-05-12

**Implementation subtickets:**

- [ ] **HKUX-05-13.01** — Maintain stable file ID where backend supports it.
- [ ] **HKUX-05-13.02** — preserve timestamps, file size, POSIX uid/gid/mode, Windows attributes/ACLs, symlinks/reparse points, hardlinks and alternate streams only where supported.
- [ ] **HKUX-05-13.03** — map metadata deliberately on transfers and report lossy conversion.
- [ ] **HKUX-05-13.04** — do not change destination security silently.

**Acceptance criteria:** Fixture transfer between HKFS2, FAT/NTFS and supported Linux formats verifies bytes plus representable metadata; unsupported ACL/stream/link conversion is explicitly warned; no symlink target unexpectedly copied.

#### HKUX-05-14 — Cross-process file open/save dialogs and association bridge

**Dependencies:** HKUX-05-02, HKUX-05-09, HKUX-04-12, HKUX-04-13, HKUX-05-12

**Implementation subtickets:**

- [ ] **HKUX-05-14.01** — Expose consistent HKOS file picker through supported Win32 common dialog/Shell APIs, Linux portal/toolkit interfaces and native apps where existing ABI allows.
- [ ] **HKUX-05-14.02** — handle open/save/multiple selection, filters, overwrite, read/write access, recent location, caller path syntax.
- [ ] **HKUX-05-14.03** — custom app dialogs remain functional.

**Acceptance criteria:** Native app, supported Windows common dialog and GTK/Qt chooser open/save Unicode filenames with appropriate path form; cancellation leaves no file; sandboxed app receives least necessary access; custom dialogs not broken.

#### HKUX-05-15 — File watchers, refresh and concurrent operations

**Dependencies:** HKUX-05-05, HKUX-05-12

**Implementation subtickets:**

- [ ] **HKUX-05-15.01** — Connect existing directory change notifications and native/Win/Linux semantics where available.
- [ ] **HKUX-05-15.02** — refresh explorer incrementally when another app creates/renames/deletes/modifies.
- [ ] **HKUX-05-15.03** — handle watcher overflow/re-enumeration, stale selections, file-in-use and Windows share mode/POSIX unlink semantics by calling ABI.

**Acceptance criteria:** Run native, Win32 and ELF processes modifying same authorized directory; explorer refreshes stable items and selection; locked-file/conflict and race tests produce correct ABI errors, no lost data.

#### HKUX-05-16 — Advanced transfer conflict and durability policy

**Dependencies:** HKUX-05-06, HKUX-05-13, HKUX-05-15

**Implementation subtickets:**

- [ ] **HKUX-05-16.01** — Per-item policies replace/keep-both/skip/merge/compare, conflict preview, atomic rename on same volume where supported, cross-volume staged copy+verify+delete only when move succeeds, fsync where needed, preserve source on failure.
- [ ] **HKUX-05-16.02** — bounded retries distinguish transient from permanent errors.

**Acceptance criteria:** Fault at midway transfer, destination disk full, existing target, source changed, reconnect/writable network test; bytes verified, source intact if transfer fails, retry resumes recoverable work without duplicate deletion.

#### HKUX-05-17 — Secure thumbnail, content and preview providers

**Dependencies:** HKUX-05-09, HKUX-05-12

**Implementation subtickets:**

- [ ] **HKUX-05-17.01** — Provider registry for actual image, PDF, text, audio/video, document, archive and 3D previews as supported.
- [ ] **HKUX-05-17.02** — sandbox parsers, MIME sniffing limits, malware-safe no-execute policy, async timeouts and cache quota keyed by identity/version.
- [ ] **HKUX-05-17.03** — previews can be disabled or cleared.

**Acceptance criteria:** Malformed/huge file and traversal archives cannot crash or escape parser; preview updates on edit; unsupported formats show default icon without executing binary; no cross-user cache leak.

#### HKUX-05-18 — Network, removable and virtual namespace providers

**Dependencies:** HKUX-05-03, HKUX-05-12

**Implementation subtickets:**

- [ ] **HKUX-05-18.01** — Expose local, removable, authorized SMB/NFS or supported network shares and optional cloud/virtual folders via capability-aware provider.
- [ ] **HKUX-05-18.02** — reconnect, offline/stale status, read-only flags, credential storage through existing secure service.
- [ ] **HKUX-05-18.03** — never display fake free space.

**Acceptance criteria:** Attach/detach removable storage, network interrupt/reconnect, read-only share and virtual saved view; stale entries labeled, safe eject prevents active transfer, unknown capacity shown as unknown.

#### HKUX-05-19 — Explorer interoperability and real app opening

**Dependencies:** HKUX-05-14, HKUX-05-15, HKUX-04-16

**Implementation subtickets:**

- [ ] **HKUX-05-19.01** — Connect default/open-with association for PE/ELF/native, .exe/.msi/package behavior through existing installer where supported, drag/drop and launch arguments with correct quoting/path encoding, access guard and recent files.
- [ ] **HKUX-05-19.02** — distinguish executable action from preview.

**Acceptance criteria:** Double-click selected supported doc/app starts correct handler with real file accessible; cross-ABI file drop verified; malformed command/filename cannot alter command arguments; open-with and default persist.

#### HKUX-05-20 — High-scale explorer and cancellable navigation

**Dependencies:** HKUX-05-04, HKUX-05-15, HKUX-05-17

**Implementation subtickets:**

- [ ] **HKUX-05-20.01** — Paginate/virtualize large directories, cancel old scan when location changes, debounce thumbnails/watch events, bound memory/cache, lazy metadata and stable sorting.
- [ ] **HKUX-05-20.02** — offer busy/error/loading states without blocking shell.

**Acceptance criteria:** Navigate synthetic 100k-file directory with measured latency and bounded RAM, rapidly change folders while scans active, test slow/disconnected device; no stale results displayed for previous location.

#### HKUX-05-21 — File operation audit and universal recovery hooks

**Dependencies:** HKUX-05-07, HKUX-05-16

**Implementation subtickets:**

- [ ] **HKUX-05-21.01** — Keep per-user bounded operation journal with affected object identities, before/after hashes/metadata where needed, outcome and restore/compensation capability.
- [ ] **HKUX-05-21.02** — expose undo/retry per job.
- [ ] **HKUX-05-21.03** — no claim undo for permanent delete or unavailable snapshot.

**Acceptance criteria:** Restore safe rename/move/recycle batch and verify data; conflicts require explicit resolution, irrecoverable changes labeled; history purge respects user separation.

#### HKUX-05-22 — Explorer contextual actions and extensibility

**Dependencies:** HKUX-05-02, HKUX-05-19, HKUX-05-21

**Implementation subtickets:**

- [ ] **HKUX-05-22.01** — Expose typed file actions open, copy/move, rename, search, preview, archive, hash, properties, restore and optional provider actions.
- [ ] **HKUX-05-22.02** — validate permissions and current selection.
- [ ] **HKUX-05-22.03** — command palette/voice can later invoke exact same service handlers, not arbitrary shell commands.

**Acceptance criteria:** Context menu actions operate on right selection; unsupported commands disabled with reason; extension cannot bypass authorization; keyboard/touch action routes identical.

#### HKUX-05-11 — Storage release gate

**Dependencies:** HKUX-05-01, HKUX-05-03, HKUX-05-05, HKUX-05-06, HKUX-05-07, HKUX-05-08, HKUX-05-09, HKUX-05-10, HKUX-05-12, HKUX-05-13, HKUX-05-14, HKUX-05-15, HKUX-05-16, HKUX-05-17, HKUX-05-18, HKUX-05-19, HKUX-05-20, HKUX-05-21, HKUX-05-22

**Implementation subtickets:**

- [ ] **HKUX-05-11.01** — Test paths and file operations across all currently mounted formats and network storage.
- [ ] **HKUX-05-11.02** — medium disconnect, quota, full disk, >RAM transfer and permission scenarios.

**Acceptance criteria:** Actual bytes/metadata validated; report filesystem-operation coverage matrix, missing backend functionality spawned as dependency tickets. Standard Windows/POSIX path forms, real file pickers and mixed-app file watch/open/drop demonstrated; metadata and durability verified.

### M06 — Accessibility, responsive UI and hardware diversity (P0)

#### HKUX-06-01 — Accessibility tree and event bridge

**Dependencies:** HKUX-01-04, HKUX-04-01

**Implementation subtickets:**

- [ ] **HKUX-06-01.01** — Expose semantic role/name/value/state/relations/actions and focus/events for native controls.
- [ ] **HKUX-06-01.02** — connect supported Windows UIA/MSAA and Linux AT-SPI adapters.
- [ ] **HKUX-06-01.03** — respect app privacy boundaries.

**Acceptance criteria:** Automated accessibility tree can navigate shell settings/explorer; unsupported foreign controls reported, not invented; no password value exposure.

#### HKUX-06-02 — Keyboard-only and switch navigation

**Dependencies:** HKUX-06-01, HKUX-04-08

**Implementation subtickets:**

- [ ] **HKUX-06-02.01** — Tab order, spatial focus, mnemonics, accessible shortcuts, visible focus, sticky/filter keys and switch scanning.
- [ ] **HKUX-06-02.02** — escape from modal safely.

**Acceptance criteria:** Complete core shell tasks without mouse; focus never trapped unintentionally; switch input tests pass.

#### HKUX-06-03 — Screen reader and text-to-speech bridge

**Dependencies:** HKUX-06-01, HKUX-01-05

**Implementation subtickets:**

- [ ] **HKUX-06-03.01** — Speak focus, roles, labels, alerts and progress with adjustable language/rate/volume.
- [ ] **HKUX-06-03.02** — mute private fields and allow offline speech provider.

**Acceptance criteria:** Read core controls and notifications correctly; speech stops on demand, no secret contents spoken; provider absence clear.

#### HKUX-06-05 — Touch, tablet and pen interface

**Dependencies:** HKUX-04-08, HKUX-01-03

**Implementation subtickets:**

- [ ] **HKUX-06-05.01** — Finger-sized targets, touch task switcher, edge gestures, long-press context, scroll inertia, pen pressure where available, on-screen keyboard and rotation.

**Acceptance criteria:** Touch test opens apps, types, drags and navigates; desktop continues to work with mouse; orientation change respects safe areas.

#### HKUX-06-04 — Visual accessibility and color

**Dependencies:** HKUX-06-01, HKUX-02-06, HKUX-06-05

**Implementation subtickets:**

- [ ] **HKUX-06-04.01** — High-contrast themes, large text, magnifier, color filters where backend supports, cursor sizing and reduced motion.
- [ ] **HKUX-06-04.02** — avoid color-only states.

**Acceptance criteria:** Settings readable at 200% text; focus/status conveyed without color; magnifier follows selected focus and can exit.

#### HKUX-06-06 — Phone-sized and adaptive desktop layouts

**Dependencies:** HKUX-06-05, HKUX-02-07, HKUX-03-03

**Implementation subtickets:**

- [ ] **HKUX-06-06.01** — Responsive shell, launcher, settings and explorer at phone/tablet widths.
- [ ] **HKUX-06-06.02** — layout density controls and external display docking.
- [ ] **HKUX-06-06.03** — avoid claiming ARM compatibility until port exists.

**Acceptance criteria:** Test 360x640 and 768x1024 layouts plus docking; no clipped critical controls; foreign apps scaled/letterboxed safely if not responsive.

#### HKUX-06-07 — International language and input experience

**Dependencies:** HKUX-01-05, HKUX-06-02

**Implementation subtickets:**

- [ ] **HKUX-06-07.01** — Locale selection UI, input method switching, keyboard layouts, RTL mirroring, regional units, spell/translation hooks and language downloads with consent.

**Acceptance criteria:** Romanian, Spanish, English and RTL test suite; input language changes independent of system language; no missing essential strings.

#### HKUX-06-08 — Adaptive UI preferences and user modes

**Dependencies:** HKUX-06-04, HKUX-06-06, HKUX-03-09

**Implementation subtickets:**

- [ ] **HKUX-06-08.01** — Explicit Simple, Standard, Expert plus child/elder-friendly preferences.
- [ ] **HKUX-06-08.02** — customizable density, gestures and teaching affordances.
- [ ] **HKUX-06-08.03** — explain all changes and allow lock-in.

**Acceptance criteria:** Same core tasks achievable across modes; manual choice persists; no inference of disability or age without user settings.

#### HKUX-06-10 — Theme interoperability across native, Win32 and Linux clients

**Dependencies:** HKUX-06-01, HKUX-01-02, HKUX-04-17

**Implementation subtickets:**

- [ ] **HKUX-06-10.01** — Publish user-selected color, contrast, scale, font and motion preferences through supported Windows system metrics/theme interfaces and Linux settings/portal/toolkit hooks.
- [ ] **HKUX-06-10.02** — respect app preferences and custom drawing.
- [ ] **HKUX-06-10.03** — profile native chrome independently.

**Acceptance criteria:** Native controls + supported WinForms/WPF/GTK/Qt fixtures show available theme changes; detect custom-drawn/unsupported behavior; dark/high-contrast text remains visible; manual override works.

#### HKUX-06-11 — Accessible foreign app interoperability validation

**Dependencies:** HKUX-06-01, HKUX-04-12, HKUX-04-13, HKUX-04-20

**Implementation subtickets:**

- [ ] **HKUX-06-11.01** — Connect supported UIA/MSAA providers and AT-SPI/accessibility events to unified semantics, including foreign focus and selection.
- [ ] **HKUX-06-11.02** — maintain app/session permissions, actions for controls where supported, password/protected fields restricted.
- [ ] **HKUX-06-11.03** — avoid OCR guessing as default.

**Acceptance criteria:** Screen reader and keyboard exercise supported Windows and Linux app textbox/menu/list/dialog; native↔foreign focus announcements accurate; protected fields not exposed; unsupported controls listed as gaps.

#### HKUX-06-12 — Adaptive visual profiles and per-app preferences

**Dependencies:** HKUX-06-04, HKUX-06-08, HKUX-02-06, HKUX-04-17

**Implementation subtickets:**

- [ ] **HKUX-06-12.01** — Expose system and per-app scaling, reduced-motion, effect level, compatibility presentation hints and opt-in dynamic adaptation.
- [ ] **HKUX-06-12.02** — priority user accessibility over animations.
- [ ] **HKUX-06-12.03** — preserve per-app original interface and fullscreen behavior.

**Acceptance criteria:** Change profile mid-session with mixed app windows; safe fallback and manual lock-in; reduced-motion mode fully navigable; unsupported app option explained.

#### HKUX-06-13 — Gesture customization and conflict resolution

**Dependencies:** HKUX-06-02, HKUX-06-05, HKUX-04-08

**Implementation subtickets:**

- [ ] **HKUX-06-13.01** — Configurable gestures for workspaces, snapping, launcher, screenshot, search and accessibility shortcuts.
- [ ] **HKUX-06-13.02** — expose per-device supported gesture detection and thresholds, avoid conflict with app scrolling/input, route typed actions.

**Acceptance criteria:** Touchpad or touch gesture invokes actual workspace/desktop action only in configured context, app receives normal scroll/pinch when appropriate; keyboard equivalent and disable available.

#### HKUX-06-14 — On-screen keyboards, assistive interaction and voice-ready contract

**Dependencies:** HKUX-06-01, HKUX-06-02, HKUX-06-05, HKUX-04-15

**Implementation subtickets:**

- [ ] **HKUX-06-14.01** — Provide native on-screen keyboard, caret/focus text entry, accessible pointer/keyboard actions and typed UI action hooks for optional future multilingual voice layer.
- [ ] **HKUX-06-14.02** — no required AI/cloud.
- [ ] **HKUX-06-14.03** — separate dictation from command execution.

**Acceptance criteria:** On-screen keyboard types in native/PE/ELF fixture text fields where supported; command hook resolves authorized control and verifies outcome; voice capability absent does not degrade UI.

#### HKUX-06-15 — Responsive foreign app presentation and device docking

**Dependencies:** HKUX-06-06, HKUX-04-17, HKUX-06-10

**Implementation subtickets:**

- [ ] **HKUX-06-15.01** — For non-responsive desktop apps preserve logical resolution, zoom/letterbox/pan and virtual keyboard safe area.
- [ ] **HKUX-06-15.02** — for responsive apps send native supported resize events.
- [ ] **HKUX-06-15.03** — external display attach switches to desktop layout without killing windows.

**Acceptance criteria:** Phone-size viewport can reach active foreign window close/back/keyboard controls; dock to external screen, preserve supported app state; custom app layout limitation shown honestly; no ARM/mobile ABI claim.

#### HKUX-06-16 — Accessibility settings and diagnostics page

**Dependencies:** HKUX-06-04, HKUX-06-07, HKUX-06-08, HKUX-06-10, HKUX-06-11, HKUX-06-12, HKUX-06-14

**Implementation subtickets:**

- [ ] **HKUX-06-16.01** — Unify accessibility options—screen reader, magnifier, contrast, text scale, cursor, reduced motion, keyboard navigation, touch density, language/input and per-app fallback.
- [ ] **HKUX-06-16.02** — real current state, preview/apply and emergency reset.

**Acceptance criteria:** Change accessibility settings then reboot; actual service state persists; user can navigate settings with screen reader/keyboard; invalid setting safely recovered.

#### HKUX-06-09 — Accessibility and device release gate

**Dependencies:** HKUX-06-01, HKUX-06-02, HKUX-06-03, HKUX-06-04, HKUX-06-05, HKUX-06-06, HKUX-06-07, HKUX-06-08, HKUX-06-10, HKUX-06-11, HKUX-06-12, HKUX-06-13, HKUX-06-14, HKUX-06-15, HKUX-06-16

**Implementation subtickets:**

- [ ] **HKUX-06-09.01** — Test keyboard, screen reader, touch, low vision, RTL, old/modern GPU and small screens.
- [ ] **HKUX-06-09.02** — collect accessibility defects into blocking priority.

**Acceptance criteria:** Core UI navigation, install, settings, file operations and emergency/revert flows pass all applicable modes; unavailable devices documented. Test supported WinForms/WPF and GTK/Qt app accessibility, theme/DPI and device docking; disclose unimplemented interfaces and unavailable hardware.

### M07 — Smart explorer and intelligent workspaces (P1)

#### HKUX-07-01 — Local index and privacy boundary

**Dependencies:** HKUX-05-08, HKUX-05-15, HKUX-05-17, HKUX-01-09

**Implementation subtickets:**

- [ ] **HKUX-07-01.01** — Add per-user incremental metadata/full-text index via safe extraction, file identity/version, authorization recheck when querying, configurable exclusions, pause/delete/rebuild and disk/RAM budgets.
- [ ] **HKUX-07-01.02** — offline lexical search first.
- [ ] **HKUX-07-01.03** — no mandatory cloud.

**Acceptance criteria:** Find known file by name/text/source, remove on delete or revoked permission, test malicious document and index corruption; excluded content not ingested; no background overhead after pause.

#### HKUX-07-02 — Semantic file search and evidence

**Dependencies:** HKUX-07-01

**Implementation subtickets:**

- [ ] **HKUX-07-02.01** — Add optional local embedding/model provider, semantic/lexical hybrid queries, path/date/type/content filters and source previews.
- [ ] **HKUX-07-02.02** — if remote provider deliberately enabled, preview destination and minimize data.
- [ ] **HKUX-07-02.03** — distinguish inferred vs exact results.

**Acceptance criteria:** Search by meaning in English/Romanian/Spanish supported models, verify returned file and snippet; offline lexical fallback works; index permission revocation enforced.

#### HKUX-07-03 — Intelligent organization and duplicate detection

**Dependencies:** HKUX-07-01, HKUX-07-02, HKUX-05-16, HKUX-05-21

**Implementation subtickets:**

- [ ] **HKUX-07-03.01** — Propose rules and folders by project/date/type/customer, exact duplicate hashes vs similarity scores, dry-run affected items, conflict and metadata handling.
- [ ] **HKUX-07-03.02** — execute via reliable transfer service only after user approval.

**Acceptance criteria:** Mixed fixture produces labeled duplicate/proposed moves, no automatic delete based on similarity; undo supported organization; partial failure accurately reported.

#### HKUX-07-04 — Virtual Smart Folders

**Dependencies:** HKUX-07-01, HKUX-05-08

**Implementation subtickets:**

- [ ] **HKUX-07-04.01** — Saved filters and semantic search rules as virtual views with live updates, scope, user-selected display, exclude hidden/private, provider pagination.
- [ ] **HKUX-07-04.02** — distinguish virtual view deletion from deleting real data.

**Acceptance criteria:** Create "all PDFs edited this week", update on file edit, open real file; deleting smart folder cannot delete source files; unmounted result labeled.

#### HKUX-07-05 — File relationship graph

**Dependencies:** HKUX-07-01, HKUX-07-02

**Implementation subtickets:**

- [ ] **HKUX-07-05.01** — Represent permitted documents, versions, projects and explicit/inferred relationships, source evidence and graph/list view.
- [ ] **HKUX-07-05.02** — reversible user edits, link invalidation and retention.
- [ ] **HKUX-07-05.03** — bound computation.

**Acceptance criteria:** Select relation opens valid source; inference visibly labeled; source removal or denied permission removes link; graph remains navigable with keyboard.

#### HKUX-07-06 — File Time Machine and version history

**Dependencies:** HKUX-05-07, HKUX-05-21, HKUX-05-13

**Implementation subtickets:**

- [ ] **HKUX-07-06.01** — Use existing supported snapshots/journals or version store for opt-in file/folder history, retention/quotas, version lineage, compare, restore-as and restore-in-place with conflict review.
- [ ] **HKUX-07-06.02** — do not imply versions exist before tracking.

**Acceptance criteria:** Restore tracked file/folder prior version and compare bytes/metadata; insufficient disk and unavailable volume handled; untracked file honestly reports no history.

#### HKUX-07-07 — Universal clipboard history

**Dependencies:** HKUX-04-16, HKUX-05-21

**Implementation subtickets:**

- [ ] **HKUX-07-07.01** — Multiple text/image/files items, searchable history with pin/delete and preview, MIME preservation, per-item size/TTL and sensitive/password exclusions, permission-aware paste.
- [ ] **HKUX-07-07.02** — optional later device sync not required.

**Acceptance criteria:** Native/PE/ELF supported clipboard fixtures paste selected history entries, owner exit and large files handled, clear history and user switch remove access; no protected data retained.

#### HKUX-07-08 — Intelligent workspaces and semantic window grouping

**Dependencies:** HKUX-04-03, HKUX-04-07, HKUX-04-14, HKUX-07-01

**Implementation subtickets:**

- [ ] **HKUX-07-08.01** — Project descriptors containing app IDs, permitted document references, terminal profiles, user labels and tab data only if app exposes.
- [ ] **HKUX-07-08.02** — propose semantic grouping and layouts from explicit rules/authorized metadata.
- [ ] **HKUX-07-08.03** — manual control and undo.

**Acceptance criteria:** Restore mixed Windows/Linux/native project workspace; missing file/app gracefully listed; reject grouping; developer-specific project rules tested; no content indexing without opt-in.

#### HKUX-07-09 — Intelligent window recall and command search

**Dependencies:** HKUX-04-06, HKUX-04-14, HKUX-07-08, HKUX-06-11

**Implementation subtickets:**

- [ ] **HKUX-07-09.01** — Search open windows by title/app/workspace, optionally accessible permitted content and metadata.
- [ ] **HKUX-07-09.02** — result provenance, safe activation, stable window ID, keyboard/touch/voice-ready action.
- [ ] **HKUX-07-09.03** — no unrestricted background screen scraping.

**Acceptance criteria:** Find native, PE and ELF window via title, and one supported content description with evidence; stale window removed; protected or inaccessible content excluded.

#### HKUX-07-10 — Desktop Time Machine

**Dependencies:** HKUX-04-07, HKUX-07-06, HKUX-07-08

**Implementation subtickets:**

- [ ] **HKUX-07-10.01** — Version supported desktop arrangements, workspace memberships, app launch descriptors and document state only exposed by apps.
- [ ] **HKUX-07-10.02** — capture checkpoints manually/opt-in periodically.
- [ ] **HKUX-07-10.03** — restore preview maps to current monitors.
- [ ] **HKUX-07-10.04** — do not claim full arbitrary process-memory restoration.

**Acceptance criteria:** Restore checkpoint from fixture across reboot/monitor topology, report unsupported app state and missing documents; no destructive overwrite or private cross-user restoration.

#### HKUX-07-11 — Smart workspace/explorer release gate

**Dependencies:** HKUX-07-02, HKUX-07-03, HKUX-07-04, HKUX-07-05, HKUX-07-06, HKUX-07-07, HKUX-07-08, HKUX-07-09, HKUX-07-10

**Implementation subtickets:**

- [ ] **HKUX-07-11.01** — Test integrated search, file organization, virtual folders, recovery, clipboard history, semantic window grouping and restore using mixed applications.
- [ ] **HKUX-07-11.02** — compare indexing overhead on legacy hardware and disabled privacy options.

**Acceptance criteria:** Real outputs, screenshots, hashes, measured performance and capability limits captured; AI disabled retains manual desktop/explorer functionality; all permissions and undo checks pass.

### M08 — Advanced desktop spatial innovation and opt-in visual features (P2)

#### HKUX-08-01 — Infinite zoomable desktop workspace

**Dependencies:** HKUX-04-03, HKUX-04-06, HKUX-02-06, HKUX-06-06, HKUX-07-08

**Implementation subtickets:**

- [ ] **HKUX-08-01.01** — Create optional canvas with pan/zoom, semantic window clusters, minimap, spatial overview and keyboard equivalent.
- [ ] **HKUX-08-01.02** — render active surfaces selectively, use thumbnails at distance.
- [ ] **HKUX-08-01.03** — preserve conventional desktops.

**Acceptance criteria:** Navigate many mixed application windows via pointer/keyboard/touch; zoom/pan does not misroute input; back to standard desktop instantly; render memory bounded.

#### HKUX-08-02 — Cross-application docking and container workspaces

**Dependencies:** HKUX-04-18, HKUX-04-21, HKUX-07-08

**Implementation subtickets:**

- [ ] **HKUX-08-02.01** — Create host-managed layout containers with split/tab regions for unrelated compatible native/Win/Linux top-level windows.
- [ ] **HKUX-08-02.02** — preserve app-owned content, modality and focus, use actual WM surfaces rather than injecting controls.
- [ ] **HKUX-08-02.03** — detach/restore to original geometry.

**Acceptance criteria:** Dock one native, one supported PE and one ELF window together; resize/activate/undock without corrupting app or losing modal; unsupported app stays separate and explains limitation.

#### HKUX-08-03 — Live window portals

**Dependencies:** HKUX-02-08, HKUX-02-14, HKUX-04-18, HKUX-08-02

**Implementation subtickets:**

- [ ] **HKUX-08-03.01** — Optional read-only live preview or explicitly supported interactive region via surface transform.
- [ ] **HKUX-08-03.02** — secure input routing and visible target, reduced refresh for inactive.
- [ ] **HKUX-08-03.03** — privacy opt-out, protected content excluded.
- [ ] **HKUX-08-03.04** — distinguish preview from interactive mode.

**Acceptance criteria:** Portal updates from compatible app, coordinates mapped correctly if interactive authorized; protected capture test denied; closing/losing source cleanly disables portal; unsupported target not faked.

#### HKUX-08-04 — Intelligent adaptive tiling and layout suggestions

**Dependencies:** HKUX-04-02, HKUX-07-08, HKUX-06-12

**Implementation subtickets:**

- [ ] **HKUX-08-04.01** — Suggest snapping and layout based on app content/size constraints, monitor topology and user rules, not hidden forced adaptation.
- [ ] **HKUX-08-04.02** — preview target rectangles and allow accept, manual lock and undo.

**Acceptance criteria:** Mixed app size constraints respected; monitor disconnect offers reachable layout; reject suggestion preserves positions; accessibility shortcuts apply layout.

#### HKUX-08-05 — Living desktop and personalized context modes

**Dependencies:** HKUX-03-09, HKUX-06-08, HKUX-07-08, HKUX-08-04

**Implementation subtickets:**

- [ ] **HKUX-08-05.01** — Offer user-configurable profiles based on explicit time/task/device rules, optional local behavior learning.
- [ ] **HKUX-08-05.02** — preview changes and history, never infer disability or personal traits.
- [ ] **HKUX-08-05.03** — keep user-owned controls and opt-out.

**Acceptance criteria:** Switch project/gaming/presentation profile while app sessions remain active; reject/undo change; disabling learner stops collection; classic mode always available.

#### HKUX-08-06 — Premium optional ambient effects

**Dependencies:** HKUX-02-04, HKUX-02-05, HKUX-02-09, HKUX-06-12

**Implementation subtickets:**

- [ ] **HKUX-08-06.01** — Add optional high-end ambient wallpaper, dynamic light, subtle procedural particles and motion tied to noncritical shell surfaces.
- [ ] **HKUX-08-06.02** — budget intensity based on capability, battery and fullscreen.
- [ ] **HKUX-08-06.03** — ensure original assets and reduced motion.

**Acceptance criteria:** Visually verify premium profile with effects on supported GPU, no smoke test regressions, show zero excess animation after disabled; fallback on low-resource software renderer; contrast remains readable.

#### HKUX-08-07 — Experimental innovation feature gate

**Dependencies:** HKUX-08-01, HKUX-08-02, HKUX-08-03, HKUX-08-04, HKUX-08-05, HKUX-08-06

**Implementation subtickets:**

- [ ] **HKUX-08-07.01** — For each feature record hypothesis, prototype, supported ABI/app matrix, privacy and resource constraints.
- [ ] **HKUX-08-07.02** — opt-in feature flags until evidence justifies release.
- [ ] **HKUX-08-07.03** — expose honest capability-specific fallback.

**Acceptance criteria:** Usability, performance and integration evidence on actual native/PE/ELF fixtures; disable returns cleanly to stable shell; incomplete features remain off and marked partial/experimental.

### M09 — Engineering, performance, cross-ABI and release certification (CONTINUOUS)

#### HKUX-09-01 — Windows-native build and baseline smoke gates

**Dependencies:** HKUX-01-01

**Implementation subtickets:**

- [ ] **HKUX-09-01.01** — Use existing Windows scripts/toolchain, build debug/release and boot supported VM targets.
- [ ] **HKUX-09-01.02** — record clean baseline, tool versions, commits and exact commands.
- [ ] **HKUX-09-01.03** — portable harness where available.

**Acceptance criteria:** Repeat documented build from clean checkout; baseline failure logged before edits; no newly introduced WSL/Docker requirement.

#### HKUX-09-02 — Structured backlog and autonomous execution state

**Dependencies:** HKUX-01-01

**Implementation subtickets:**

- [ ] **HKUX-09-02.01** — Reconcile ticket IDs to existing repository backlog, status/evidence, dependency DAG, file ownership and run checkpoints.
- [ ] **HKUX-09-02.02** — update after every verified increment.
- [ ] **HKUX-09-02.03** — imported plan is proposed, not status evidence.

**Acceptance criteria:** Resume from status without user saying continue; no duplicate implementation or fake done; each blocked ticket records exact blocker and next action.

#### HKUX-09-03 — Test matrix, fixtures and coverage tooling

**Dependencies:** HKUX-01-01, HKUX-09-01

**Implementation subtickets:**

- [ ] **HKUX-09-03.01** — Create native unit/integration/UI/ABI fixtures, deterministic snapshots and Windows/Linux compatibility evidence.
- [ ] **HKUX-09-03.02** — test supported QEMU/VirtualBox and hardware profiles.

**Acceptance criteria:** Tests produce per-fixture result artifacts; clearly distinguish not run, blocked, failed, passed; deterministic inputs available.

#### HKUX-09-04 — Performance budgets and instrumentation

**Dependencies:** HKUX-01-01, HKUX-09-01

**Implementation subtickets:**

- [ ] **HKUX-09-04.01** — Measure cold boot, idle CPU/RAM, frame latency, input latency, app launch, file transfer, index and voice overhead.
- [ ] **HKUX-09-04.02** — compare exact same baseline runs, expose instrumentation in diagnostics.

**Acceptance criteria:** Report reproducible hardware/profile metrics and regression thresholds; no benchmark claims without runs; budget breaches block release unless reason approved.

#### HKUX-09-05 — UI and accessibility continuous regression

**Dependencies:** HKUX-01-10, HKUX-09-03

**Implementation subtickets:**

- [ ] **HKUX-09-05.01** — Run screenshots, visual layout checks, theme/keyboard/touch/RTL/DPI and focus, shell crash recovery where available.
- [ ] **HKUX-09-05.02** — retain failure images and diffs.

**Acceptance criteria:** Every UI ticket adds/extends test; regressions caught; review real rendered output before completion.

#### HKUX-09-06 — Compatibility and storage continuous regression

**Dependencies:** HKUX-04-01, HKUX-05-01, HKUX-09-03

**Implementation subtickets:**

- [ ] **HKUX-09-06.01** — Run known-good PE32+, PE32/WOW64, ELF x86_64/x32/i386 fixtures, DirectX/.NET and Debian app tests as applicable.
- [ ] **HKUX-09-06.02** — storage path and file-operation matrices.
- [ ] **HKUX-09-06.03** — preserve baseline.

**Acceptance criteria:** No unnoticed regression of previously working APIs/devices; new gaps logged per function/behavior not silently excused; blocked fixtures documented.

#### HKUX-09-07 — Security and fault-injection continuous review

**Dependencies:** HKUX-01-09, HKUX-09-03

**Implementation subtickets:**

- [ ] **HKUX-09-07.01** — Threat-model surface/input bridges, clipboard, file paths and transfer journal, accessibility and private indexing; test negative cases and fuzz malformed input in disposable VM.
- [ ] **HKUX-09-07.02** — Verify per-user/session authorization, protected capture, path traversal, malicious archive and UI actions; test kernel/renderer/app faults and stale target races.

**Acceptance criteria:** All security-sensitive new actions have authorization and negative tests; critical findings block enablement; no untrusted tests on live personal disks.

#### HKUX-09-08 — Resource and legacy hardware certification

**Dependencies:** HKUX-02-06, HKUX-06-09, HKUX-09-04

**Implementation subtickets:**

- [ ] **HKUX-09-08.01** — Test low-resource software-rendered VM, legacy GPU where available, modern GPU/high-DPI, touch/tablet and phone-size UI.
- [ ] **HKUX-09-08.02** — long idle and stress, battery simulation if available.

**Acceptance criteria:** Compare validated profiles and disclose unavailable hardware; no unnecessary AI/background dependency; thermal/battery/CPU budgets monitored.

#### HKUX-09-09 — Documentation, support and contributor assets

**Dependencies:** HKUX-09-02, HKUX-06-09

**Implementation subtickets:**

- [ ] **HKUX-09-09.01** — Update user handbook, screenshots and shortcuts for shell, Explorer and accessibility; explain cross-ABI capability and limitations, effects profiles, recovery, privacy and optional intelligence.
- [ ] **HKUX-09-09.02** — Document developer window/surface/accessibility/file-picker/action adapter contracts and actual source paths.

**Acceptance criteria:** Docs match real UI; unsupported actions listed; no outdated screenshots for changed screens.

#### HKUX-09-10 — Patch packaging and release audit

**Dependencies:** HKUX-09-02, HKUX-09-03

**Implementation subtickets:**

- [ ] **HKUX-09-10.01** — Build cumulative ZIP with complete modified/new files, precise project-relative paths, manifest/hash, tested scope, migration/removal instructions, rollback and status.
- [ ] **HKUX-09-10.02** — exclude secrets/build junk.
- [ ] **HKUX-09-10.03** — follow repository release process.

**Acceptance criteria:** Clean baseline plus patch reproduces changes; archive integrity and hashes checked; no diff-only delivery or fabricated tests; full report includes unfinished work.

#### HKUX-09-11 — Final end-to-end release benchmark and signoff

**Dependencies:** HKUX-02-10, HKUX-03-11, HKUX-04-11, HKUX-05-11, HKUX-06-09, HKUX-07-11, HKUX-08-07, HKUX-09-05, HKUX-09-06, HKUX-09-07, HKUX-09-08, HKUX-09-09, HKUX-09-10

**Implementation subtickets:**

- [ ] **HKUX-09-11.01** — Rerun all enabled production features on clean release build and installation, repeated performance benchmarks and regression matrix.
- [ ] **HKUX-09-11.02** — verify upgrade/rollback and known limitations.
- [ ] **HKUX-09-11.03** — experimental work is opt-in.

**Acceptance criteria:** Release passes mandatory production gates; experimental features unavailable or safely disabled unless validated; verified compatibility evidence and blockers delivered with release.

## 8. Original feature coverage crosswalk

All 30 ideas from the three requested sections are mapped to specific tickets.

| Original # | Idea | Ticket IDs |
|---:|---|---|
| 11 | Intelligent Workspaces | HKUX-07-08 |
| 12 | Desktop Time Machine | HKUX-07-10 |
| 13 | Infinite Desktop | HKUX-08-01 |
| 14 | Semantic Window Groups | HKUX-07-08 |
| 15 | Adaptive Window Tiling | HKUX-04-02, HKUX-08-04 |
| 16 | Cross-Application Docking | HKUX-08-02 |
| 17 | Live Window Portals | HKUX-08-03 |
| 18 | Intelligent Window Recall | HKUX-07-09 |
| 19 | Monitor Continuity | HKUX-04-04, HKUX-04-17 |
| 20 | Desktop Modes | HKUX-03-09, HKUX-06-08, HKUX-08-05 |
| 21 | Semantic File Search | HKUX-07-02 |
| 22 | File Time Machine | HKUX-07-06 |
| 23 | Intelligent File Organization | HKUX-07-03 |
| 24 | Universal File Preview | HKUX-05-04, HKUX-05-09, HKUX-05-17 |
| 25 | File Relationship Graph | HKUX-07-05 |
| 26 | Universal Clipboard | HKUX-04-09, HKUX-04-16, HKUX-07-07 |
| 27 | Smart Duplicate Detection | HKUX-07-03 |
| 28 | Intelligent Transfer Manager | HKUX-05-06, HKUX-05-16 |
| 29 | Virtual Smart Folders | HKUX-05-08, HKUX-07-04 |
| 30 | Unified Storage View | HKUX-05-03, HKUX-05-18 |
| 71 | Adaptive Interface Engine | HKUX-06-05, HKUX-06-06, HKUX-06-08, HKUX-06-15 |
| 72 | Dynamic Visual Effects | HKUX-02-04, HKUX-02-05, HKUX-08-06 |
| 73 | Intelligent Performance Scaling | HKUX-02-06, HKUX-06-12 |
| 74 | Universal Theme Engine | HKUX-01-02, HKUX-01-04, HKUX-06-10 |
| 75 | Personalized Desktop Layouts | HKUX-03-01, HKUX-03-09, HKUX-04-03, HKUX-08-05 |
| 76 | Accessibility Intelligence | HKUX-06-01, HKUX-06-04, HKUX-06-08, HKUX-06-11 |
| 77 | Gesture Language | HKUX-04-08, HKUX-06-05, HKUX-06-13 |
| 78 | Ambient Desktop | HKUX-02-09, HKUX-08-06 |
| 79 | Focus Interface | HKUX-03-06, HKUX-03-09 |
| 80 | Responsive Desktop | HKUX-06-06, HKUX-06-15 |

## 9. Validated dependency execution sequence

This is one valid topological sequence. M09 baseline jobs begin early; run other continuous checks when their dependencies are ready and after applicable changes, even before their comprehensive release-gate verification. Tickets can be done in a different ready order only if dependencies and UI-first priorities are preserved.

1. HKUX-01-01 — Repository audit and visual baseline
2. HKUX-09-01 — Windows-native build and baseline smoke gates
3. HKUX-09-02 — Structured backlog and autonomous execution state
4. HKUX-09-03 — Test matrix, fixtures and coverage tooling
5. HKUX-09-04 — Performance budgets and instrumentation
6. HKUX-01-02 — HKOS visual identity and design tokens
7. HKUX-01-03 — Retained UI toolkit and layout primitives
8. HKUX-01-04 — Reusable premium controls
9. HKUX-01-05 — Text rendering and localization
10. HKUX-01-06 — Icon and resource pipeline
11. HKUX-01-07 — Unified feedback and interaction conventions
12. HKUX-01-08 — Theme, profile and settings persistence
13. HKUX-01-09 — Shared UI service contract
14. HKUX-01-10 — UI component QA and visual regression harness
15. HKUX-02-01 — Compositor capability inspection and architecture
16. HKUX-02-02 — Efficient compositing and frame scheduling
17. HKUX-02-03 — GPU acceleration with fallback
18. HKUX-02-04 — Original premium visual effects
19. HKUX-02-05 — Motion and transition engine
20. HKUX-02-06 — Adaptive performance and visual profiles
21. HKUX-02-07 — DPI, resolution and multi-screen compositor
22. HKUX-02-08 — Live thumbnails and previews
23. HKUX-02-09 — Background and ambient desktop rendering
24. HKUX-02-11 — Windows graphics surface integration
25. HKUX-02-12 — Linux graphical surface integration
26. HKUX-02-13 — Foreign app GPU and fullscreen presentation
27. HKUX-02-14 — Color, pixel format and capture correctness
28. HKUX-02-15 — Compositor reliability and performance isolation
29. HKUX-02-10 — Graphics compatibility regression suite
30. HKUX-03-01 — Desktop spatial layout and icon rules
31. HKUX-03-02 — Premium taskbar and system tray
32. HKUX-03-03 — Start menu and application launcher
33. HKUX-03-04 — Context menu consistency and shortcuts
34. HKUX-03-05 — Quick settings and hardware indicators
35. HKUX-03-06 — Notification center, history and focus
36. HKUX-03-07 — Widgets and dashboard
37. HKUX-03-08 — Screenshot and recording foundation
38. HKUX-03-09 — Desktop modes and focus interface
39. HKUX-03-10 — Shell crash resilience and startup
40. HKUX-03-11 — First desktop quality gate
41. HKUX-04-01 — Unified top-level window lifecycle
42. HKUX-04-02 — Window snapping, tiling and docking
43. HKUX-04-03 — Multi-desktop workspace manager
44. HKUX-04-04 — Multi-monitor continuity
45. HKUX-04-05 — Resolution confirmation and recovery
46. HKUX-04-06 — Window switcher and searchable overview
47. HKUX-04-07 — Session and workspace snapshots
48. HKUX-04-08 — Input router and modality arbitration
49. HKUX-04-09 — Universal drag/drop and clipboard basics
50. HKUX-04-10 — Terminal interaction and console UX
51. HKUX-04-12 — Windows HWND/NT window contract
52. HKUX-04-13 — Linux X11/Wayland window contract
53. HKUX-04-14 — Unified application identity and taskbar projection
54. HKUX-04-15 — Foreign application keyboard, IME and pointer bridge
55. HKUX-04-16 — Foreign app clipboard and drag/drop protocol bridge
56. HKUX-04-17 — Foreign window geometry, DPI and theme notifications
57. HKUX-04-18 — Cross-ABI modal, focus, Z-order and input isolation
58. HKUX-04-19 — Application-specific shell interop and compatibility fallbacks
59. HKUX-04-20 — Managed application interoperability (.NET UI)
60. HKUX-04-21 — Window movement and accessibility across all application kinds
61. HKUX-04-11 — Window management release gate
62. HKUX-05-01 — Unified namespace and path resolver
63. HKUX-05-02 — Explorer navigation and dual pane UI
64. HKUX-05-03 — Computer and device storage view
65. HKUX-05-04 — Explorer list, grid, details and previews
66. HKUX-05-08 — File search foundation and saved views
67. HKUX-05-10 — Disk and partition management UX
68. HKUX-05-12 — Cross-platform path and namespace conformance
69. HKUX-05-05 — Full file operations and properties
70. HKUX-05-06 — Transfer center and resilient queue
71. HKUX-05-07 — Recycle Bin and undoable file operations
72. HKUX-05-09 — File preview and archive integration
73. HKUX-05-13 — Filesystem metadata and identity preservation
74. HKUX-05-14 — Cross-process file open/save dialogs and association bridge
75. HKUX-05-15 — File watchers, refresh and concurrent operations
76. HKUX-05-16 — Advanced transfer conflict and durability policy
77. HKUX-05-17 — Secure thumbnail, content and preview providers
78. HKUX-05-18 — Network, removable and virtual namespace providers
79. HKUX-05-19 — Explorer interoperability and real app opening
80. HKUX-05-20 — High-scale explorer and cancellable navigation
81. HKUX-05-21 — File operation audit and universal recovery hooks
82. HKUX-05-22 — Explorer contextual actions and extensibility
83. HKUX-05-11 — Storage release gate
84. HKUX-06-01 — Accessibility tree and event bridge
85. HKUX-06-02 — Keyboard-only and switch navigation
86. HKUX-06-03 — Screen reader and text-to-speech bridge
87. HKUX-06-05 — Touch, tablet and pen interface
88. HKUX-06-04 — Visual accessibility and color
89. HKUX-06-06 — Phone-sized and adaptive desktop layouts
90. HKUX-06-07 — International language and input experience
91. HKUX-06-08 — Adaptive UI preferences and user modes
92. HKUX-06-10 — Theme interoperability across native, Win32 and Linux clients
93. HKUX-06-11 — Accessible foreign app interoperability validation
94. HKUX-06-12 — Adaptive visual profiles and per-app preferences
95. HKUX-06-13 — Gesture customization and conflict resolution
96. HKUX-06-14 — On-screen keyboards, assistive interaction and voice-ready contract
97. HKUX-06-15 — Responsive foreign app presentation and device docking
98. HKUX-06-16 — Accessibility settings and diagnostics page
99. HKUX-06-09 — Accessibility and device release gate
100. HKUX-07-01 — Local index and privacy boundary
101. HKUX-07-02 — Semantic file search and evidence
102. HKUX-07-03 — Intelligent organization and duplicate detection
103. HKUX-07-04 — Virtual Smart Folders
104. HKUX-07-05 — File relationship graph
105. HKUX-07-06 — File Time Machine and version history
106. HKUX-07-07 — Universal clipboard history
107. HKUX-07-08 — Intelligent workspaces and semantic window grouping
108. HKUX-07-09 — Intelligent window recall and command search
109. HKUX-07-10 — Desktop Time Machine
110. HKUX-07-11 — Smart workspace/explorer release gate
111. HKUX-08-01 — Infinite zoomable desktop workspace
112. HKUX-08-02 — Cross-application docking and container workspaces
113. HKUX-08-03 — Live window portals
114. HKUX-08-04 — Intelligent adaptive tiling and layout suggestions
115. HKUX-08-05 — Living desktop and personalized context modes
116. HKUX-08-06 — Premium optional ambient effects
117. HKUX-08-07 — Experimental innovation feature gate
118. HKUX-09-05 — UI and accessibility continuous regression
119. HKUX-09-06 — Compatibility and storage continuous regression
120. HKUX-09-07 — Security and fault-injection continuous review
121. HKUX-09-08 — Resource and legacy hardware certification
122. HKUX-09-09 — Documentation, support and contributor assets
123. HKUX-09-10 — Patch packaging and release audit
124. HKUX-09-11 — Final end-to-end release benchmark and signoff

## 10. Final completion rule

Complete every production ticket to verified status or report the exact blocker and restricted supported scope. Do not equate project approval with universal API compatibility: the native Windows/Linux integration claims must follow actual fixture outcomes. Keep experimental features disabled unless the real usability, security, performance and cross-ABI gates pass.
