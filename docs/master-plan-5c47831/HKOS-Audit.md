# HKOS audit at 5c47831

Latest local ISO 0.1.40 predates two commits. Guest logs are existing observations, not a fresh HEAD boot. The original source register and the 33 follow-up rows overlap. Follow-up statuses supersede the original status for matching IDs.

## master-abi.txt

PASS: compat-e2e (.\build\hkux4\build\compat-e2e.log)
PE32 visible=True, blue pixels=80560
PE32 visible=False, blue pixels=0
Wayland 143053 pixels=28746
Wayland 29b9c9 pixels=28756
PASS PE32 client placement, paint, dismissal and Wayland presentation

## master-nics.txt

PASS: nic-e1000 (.\build\hkux4\build\nic-e1000.log)
PASS: nic-e1000e (.\build\hkux4\build\nic-e1000e.log)
PASS: nic-virtio-net-pci (.\build\hkux4\build\nic-virtio-net-pci.log)
PASS: nic-virtio-modern (.\build\hkux4\build\nic-virtio-modern.log)
PASS: nic-rtl8139 (.\build\hkux4\build\nic-rtl8139.log)
All NIC models passed.

## master-nvme.txt

PASS: nvme-1 (.\build\hkux4\build\nvme-1.log)
PASS: nvme-2 (.\build\hkux4\build\nvme-2.log)

## master-usb.txt

PASS: usb (.\build\hkux4\build\usb.log)

## First run

Timed out after Wayland frame. Repeat with extended timeout confirmed release and clean exit.

## Host regression run

test result: ok. 18 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.38s

## Windows DX guest log

HKOS_PROCESS_EXIT pid=4 name=7z.exe code=3
HKOS_PROCESS_EXIT pid=5 name=7z.exe code=3
HKOS_PROCESS_EXIT pid=6 name=7z.exe code=3
HKOS_PROCESS_EXIT pid=7 name=7z.exe code=3
HKOS_WIN_WINDOW pid=8 hwnd=0x10010 title="7-Zip"
HKOS_WIN_WINDOW pid=9 hwnd=0x10010 title="Configurator"
HKOS_WIN_WINDOW pid=9 hwnd=0x10012 title="Load stylers.xml failed"
HKOS_PROCESS_EXIT pid=9 name=notepad++.exe code=3221225785
HKOS_PROCESS_EXIT pid=10 name=SumSquares.exe code=0
HKOS_PROCESS_EXIT pid=11 name=ByteScan.exe code=0
HKOS_ASYNC_OK
HKOS_RUNTIME_OK
HKOS_PROCESS_EXIT pid=12 name=RuntimeProbe.exe code=0
HKOS_CLR_ERROR TypeMismatch
HKOS_PROCESS_EXIT pid=13 name=KeePass.exe code=126
HKOS_PROCESS_EXIT pid=14 name=dotnet.exe code=-2147450749
HKOS_WIN_WINDOW pid=15 hwnd=0x10010 title="DX11"
HKOS_DX11_GRAY_OK
HKOS_PROCESS_EXIT pid=15 name=RealDx11Demo.exe code=0
HKOS_WIN_WINDOW pid=16 hwnd=0x10010 title="Console"
HKOS_PROCESS_EXIT pid=16 name=suika3-win64.exe code=1

## Earlier guest reports

X11 and mixed desktop each passed 10/10. Explorer/accessibility and legacy resource suites recorded PASS. Earlier NIC run passed five models. These do not certify HEAD.

## Current findings

WIN-QA-01 7z.exe exited 3 four times. 7zFM opened a window only. Check dependency staging, archive creation and round-trip hashes.
WIN-QA-02 Notepad++ reported Load stylers.xml failed and exited 3221225785. Stage the complete application tree and trace missing entry points.
NET-QA-01 KeePass failed with CLR TypeMismatch, exit 126. Trace the failing managed instruction and retest a disposable vault.
HK-12-01 dotnet.exe returned -2147450749 in the app suite and -2147450750 in the separate host probe. Inspect runtime layout and host diagnostics.
HK-21-01 suika3-win64.exe exited 1 after opening Console. Capture startup diagnostics before assessing gameplay.
HK-18-04 DeviceSetupManager receives availability and I/O results from callers. Only test construction found in tracked Rust. Wire actual installation and device operations before declaring readiness.
HK-18-01 DeviceDiscoveryRegistry construction found only in tests. Verify stable identifiers against actual bus enumeration and removal events.
HKUX-02-12-E03 Tracker next action. Qualify accelerated presentation and actual Debian GTK and Qt clients on supported hardware.

## Source inventory

378 tracked Rust files indexed. Of 2264 records, 1956 have the literal symbol text in a declared Rust file, 0 reference missing paths and 0 have no implementation path. Text matches cannot prove behavior. Aliases, macros and generated exports can also evade this check.

## Changed files since 050b0ce (Git numstat)

```
1	1	VERSION
9	6	docs/hkos-ui/DEVELOPER-CONTRACTS.md
19	10	docs/hkos-ui/HANDBOOK.md
426	167	docs/hkos-ui/HKOS2-Desktop-Explorer-Adaptive-UI-Status.json
1	1	docs/hkos-ui/SHA256SUMS.txt
840	0	docs/hkos-ui/appended-register-tickets.json
2	0	docs/hkos-ui/audit-map.md
11	3	docs/hkos-ui/known-limitations.md
28	0	docs/hkos-ui/reports/baseline/repro-baseline.json
34	0	docs/hkos-ui/reports/ui/foreign-surfaces/README.md
145	0	docs/hkos-ui/reports/ui/foreign-surfaces/manifest.json
-	-	docs/hkos-ui/reports/ui/foreign-surfaces/screenshots/Forms.png
-	-	docs/hkos-ui/reports/ui/foreign-surfaces/screenshots/PE32-before-placement.png
-	-	docs/hkos-ui/reports/ui/foreign-surfaces/screenshots/PE32.png
-	-	docs/hkos-ui/reports/ui/foreign-surfaces/screenshots/Wayland-first.png
-	-	docs/hkos-ui/reports/ui/foreign-surfaces/screenshots/Wayland.png
-	-	docs/hkos-ui/reports/ui/foreign-surfaces/screenshots/Wpf.png
-	-	docs/hkos-ui/reports/ui/foreign-surfaces/screenshots/adjusted.png
-	-	docs/hkos-ui/reports/ui/foreign-surfaces/screenshots/cancelled.png
-	-	docs/hkos-ui/reports/ui/foreign-surfaces/screenshots/dragged.png
-	-	docs/hkos-ui/reports/ui/foreign-surfaces/screenshots/dragging.png
-	-	docs/hkos-ui/reports/ui/foreign-surfaces/screenshots/region.png
-	-	docs/hkos-ui/reports/ui/foreign-surfaces/screenshots/saved.png
572	0	docs/hkos-ui/reports/ui/foreign-surfaces/tests.json
21	0	docs/hkos-ui/reports/ui/legacy-cert/summary.json
-	-	docs/hkos-ui/reports/ui/m05-m07/screenshots/m05-disk-manager.png
-	-	docs/hkos-ui/reports/ui/m05-m07/screenshots/m05-explorer-properties.png
-	-	docs/hkos-ui/reports/ui/m05-m07/screenshots/m06-a11y-emergency-reset.png
-	-	docs/hkos-ui/reports/ui/m05-m07/screenshots/m06-a11y-perapp-osk.png
-	-	docs/hkos-ui/reports/ui/m05-m07/screenshots/m07-smart-tab0-search.png
-	-	docs/hkos-ui/reports/ui/m05-m07/screenshots/m07-smart-tab1-folders-org.png
-	-	docs/hkos-ui/reports/ui/m05-m07/screenshots/m07-smart-tab2-graph-versions.png
-	-	docs/hkos-ui/reports/ui/m05-m07/screenshots/m07-smart-tab3-clipboard.png
-	-	docs/hkos-ui/reports/ui/m05-m07/screenshots/m07-smart-tab4-timemachine.png
108	0	docs/hkos-ui/reports/ui/m05-m07/summary.json
-	-	docs/hkos-ui/reports/ui/mixed-desktop/mixed-1-coexistence.png
-	-	docs/hkos-ui/reports/ui/mixed-desktop/mixed-2-after-wayland-exit.png
-	-	docs/hkos-ui/reports/ui/mixed-desktop/mixed-3-after-pe32-dismiss.png
88	0	docs/hkos-ui/reports/ui/mixed-desktop/summary.json
235	0	docs/hkos-ui/reports/ui/register-qa/summary.json
68	0	docs/hkos-ui/reports/ui/x11-surface/summary.json
-	-	docs/hkos-ui/reports/ui/x11-surface/x11-1-active.png
-	-	docs/hkos-ui/reports/ui/x11-surface/x11-2-after-destroy.png
27	0	docs/master-plan/HKOS-Priorities.html
746	0	docs/master-plan/HKOS-Priority.csv
80686	0	docs/master-plan/HKOS-Tickets.json
38	6	kernel/src/fs/mod.rs
4	0	kernel/src/lib.rs
87	15	kernel/src/linux.rs
24	13	kernel/src/linux_net.rs
1	0	kernel/src/main.rs
2	2	kernel/src/process.rs
57	0	kernel/src/pure/accessibility.rs
102	0	kernel/src/pure/authorization.rs
243	0	kernel/src/pure/boot_log.rs
56	0	kernel/src/pure/clipboard.rs
1	1	kernel/src/pure/clr_runtime.rs
125	0	kernel/src/pure/compat_mgr.rs
466	0	kernel/src/pure/compositor.rs
180	0	kernel/src/pure/debpkg.rs
226	0	kernel/src/pure/disk_safety.rs
312	0	kernel/src/pure/dx_compat.rs
155	0	kernel/src/pure/explorer.rs
615	0	kernel/src/pure/file_picker.rs
1	1	kernel/src/pure/foreignfs.rs
472	0	kernel/src/pure/fs_watch.rs
138	0	kernel/src/pure/hkpkg.rs
708	0	kernel/src/pure/hw_drivers.rs
233	0	kernel/src/pure/hw_fallback.rs
224	0	kernel/src/pure/installer_ui.rs
606	0	kernel/src/pure/kmod.rs
44	0	kernel/src/pure/menus.rs
186	0	kernel/src/pure/namespace.rs
150	0	kernel/src/pure/png.rs
821	0	kernel/src/pure/preview_providers.rs
94	0	kernel/src/pure/smart_index.rs
138	0	kernel/src/pure/spatial_desk.rs
194	0	kernel/src/pure/universal_installer.rs
201	0	kernel/src/pure/update.rs
357	1	kernel/src/pure/wayland.rs
181	9	kernel/src/pure/win32_gui.rs
212	0	kernel/src/pure/wm_registry.rs
355	0	kernel/src/pure/wsi.rs
798	0	kernel/src/pure/x11.rs
123	24	kernel/src/ui/a11y_ui.rs
480	58	kernel/src/ui/desktop.rs
190	16	kernel/src/ui/explorer_ui.rs
579	46	kernel/src/ui/smart_ui.rs
17	0	kernel/src/ui/switcher_ui.rs
76	16	kernel/src/wayland_srv.rs
90	5	kernel/src/win_crt.rs
33	0	kernel/src/win_dialog.rs
197	54	kernel/src/win_user.rs
543	43	kernel/src/windows.rs
109	9	kernel/src/windows32.rs
127	0	kernel/src/windows_exports.rs
287	0	kernel/src/x11_srv.rs
43	0	scripts/check-foreign-surfaces.py
8	1	scripts/hkos.ps1
5	4	scripts/test-dotnet-host.ps1
290	0	scripts/test-explorer-a11y-smart.ps1
28	0	scripts/test-foreign-surfaces.ps1
88	1	scripts/test-hkux.ps1
94	0	scripts/test-legacy-resource-cert.ps1
411	0	scripts/test-mixed-desktop.ps1
356	0	scripts/test-office-java-apps.ps1
313	0	scripts/test-register-qa.ps1
118	0	scripts/test-release-baseline.ps1
479	0	scripts/test-windows-dx-apps.ps1
305	0	scripts/test-x11-surface.ps1
33	5	test-compat-e2e.ps1
119	0	tools/gui32_probe.c
5	2	tools/kernel-regressions/src/lib.rs
154	0	tools/wayland_probe.rs
214	0	tools/x11_probe.rs

```