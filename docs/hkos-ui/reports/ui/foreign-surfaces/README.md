# Foreign windows and region capture

This cumulative source patch applies to 050b0ce2af132a5cbb676b23b9e6f60f96ea3ec4. It contains complete files. Extract into a clean checkout at that revision. Review local edits before replacing a changed file. The manifest lists hashes and file dispositions. To roll back, restore modified files from the base revision and remove only the added files, preserving later changes.

## Reproduce

Use the repository's Windows build environment, Visual Studio x86 C tools, Windows SDK, Rust x86_64-unknown-none, Python and QEMU. The real application tests require the local fixtures under build/real-app-fixtures. The patch excludes proprietary executables and installation media. Run from the repository root in PowerShell.

```powershell
. ./scripts/hkos.ps1
Build-Hkos release
./scripts/test-foreign-surfaces.ps1 -NoBuild
./scripts/test-hkux.ps1 -Profile release -RegionOnly -NoBuild
./test-real-apps.ps1 -Profile release -NoBuild -WindowsStages
./test-real-apps.ps1 -Profile release -NoBuild -Runtime
./test-real-apps.ps1 -Profile release -NoBuild -Forms
./test-real-apps.ps1 -Profile release -NoBuild -Wpf
./test-real-apps.ps1 -Profile release -NoBuild -LinuxOnly
python docs/hkos-ui/status_tool.py validate
python scripts/hkux-state.py
```

The test logs record the exact guest IDs. The source fingerprint includes reports and tracker edits, so a fresh build of the delivered tree will have a different ID. The final guest used release build 2f08b47cc77e80719eeaf84b965fe2db in a separate source export. Earlier runs are labeled separately in tests.json.

## What the tests establish

- HKUX-02-11 uses the same process and HWND keyed compositor table for native Windows personalities. A compiled x86 MSVC application draws GDI text and a rectangle, moves to (160,180), accepts Escape and destroys its window. The client fills the expected 420 by 200 region. The next frame is checked for residual blue pixels. This does not measure kernel heap leaks.
- HKUX-02-12 exercises a Linux x86_64 ELF client using AF_UNIX, memfd and SCM_RIGHTS. It commits an XRGB checkerboard to an xdg_toplevel. The test checks both colors in the guest and waits for a successful buffer release. It uses HKOS registry IDs and exercises one negotiated protocol subset. Windows and Linux windows appear sequentially.
- HKUX-03-08 adds Capture region to the desktop menu. Win+Shift+S starts selection. Use arrows to move, Shift+arrows to resize, and Ctrl for one-pixel increments. Enter writes to the session Pictures directory. Escape cancels. The guest verifies the stored PPM header and file length. In a live session files may be volatile.
- The application regression tests cover selected menu, archive, managed runtime, WinForms, WPF, DX11 and Linux CLI behaviors. See the separate stage results. No general game, .NET, GTK, Qt, X11, Vulkan, phone, tablet or physical GPU qualification follows from these checks.

## Remaining work

The three parent tickets remain partial. Test occlusion and restore, layered windows and object reclamation under pressure. Validate compositor resizing and Linux toolkit clients. Confirm capture privacy per surface, mixed DPI, image clipboard, and recording only with a real encoder. HKUX-05-10 still needs a disposable-disk workflow. The existing My Computer view already reads the drive table and mount access labels. No storage write gates changed.
