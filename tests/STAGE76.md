# Stage 76 — Explorer and desktop integration

Cumulative Stage 75 overlay plus complete desktop.rs and pure/drive_letters.rs from the original HKOS.zip, modified here. If your local versions of these two files have changed independently, merge those changes before overwriting. No full kernel build was possible here (Rust absent).

Changes: desktop, file/folder and drive context menus; taskbar window close menu; explicit application launch via existing PE/ELF dispatcher after session access check; Win32 right-button messages with child hit testing; checked Explorer list, preview and delete; sorted directories first; corrected scrolled row hit testing; keyboard-selected drive scrolling; byte-accurate size formatting; C: allocation usage in drives/df; recycle icon bottom right. Foreign volume free space is explicitly unknown. File previews limited to 16 KiB, but underlying filesystem can still load entire files. Context menus are not yet a complete Windows shell implementation. Run application requires execute permission and supported binary; no automatic file association.

## Acceptance on disposable VM disks
- Boot with 1 and 4 CPUs. Run mixsuite in both; run exchange separately in both orders after clearing only fixture-generated files.
- Right-click desktop, icons, folder rows, empty folder space, drive rows, window title and taskbar running window; verify menu placement and Escape/outside-click dismissal.
- Select rows beyond visible area with keyboard; click visible row and confirm correct file. Repeat for more drives than fit. Check zero-byte, 17-byte, 1536-byte files and capacity display. Verify read-only and inaccessible directories cannot be modified or read by the desktop session.
- Run a supported PE and ELF via context menu without closing the other; verify both in task manager and check CPU progress. Right-click a Win32 client and verify WM_RBUTTONDOWN/UP, including child controls; right-click must not activate a left-click button command.
- Compare C: usage against HKFS2 allocation counters; foreign capacity is not free space. Never enable foreign writes just to test this patch.

## Outstanding
CoreCLR and legacy CLR, DOS real-mode execution, full shell languages, full GUI controls and protocols, safe foreign driver hosts, DLL initialization/static TLS, clipboard, file associations, rename/copy/paste context actions, full taskbar menus, foreign free-space accounting and full storage manager. These are not implemented by this overlay. Existing fixtures compile on host; Linux sync and robust tests passed on host. No guest or Rust compilation result.
