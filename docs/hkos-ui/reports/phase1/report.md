# HKOS Phase 1 verification

See [cache/README.md](cache/README.md) for offline recovery and [media/README.md](media/README.md) for current network and media tests, [recovery/README.md](recovery/README.md) for recovery tests and [offline/README.md](offline/README.md) for the earlier data package tests. The earlier 7-Zip exit-code checks did not prove codec loading. See the later archive and integrity tests.

21 December 2026 · QEMU q35, x86-64 UEFI, 2 vCPUs, 1536 MiB, e1000 user networking. Base commit 570afba. The ZIP contains full files relative to the repository root.

## Explorer and storage

1. From Files, click D and then C. The FAT32 directory and RAM root appeared (mount.png and ram.png).
2. In Documents, select welcome.txt and press Ctrl+C. Navigate to /tmp and press Ctrl+V. The 82-byte copy completed. F5 created Copy (1) - welcome.txt alongside it. Delete and Ctrl+Z removed and restored the duplicate (paste, dup, del and restore). F4 started with zero jobs.
3. Install on the blank disposable 4 GiB disk. The installer reported verification success. Disconnect live media and boot the installed disk. Create a test profile, choose Daylight and Apply in Settings, write phaseone to persist.txt and sync. After a second cold boot, password login, Daylight and the file contents survived (verified, saved and readback).
4. Cut welcome.txt from Documents. Paste into the read-only root failed visibly. Retry in the home folder succeeded. Reading the destination returned the welcome text (moved and move2).

The above checks used the first build. Subsequent changes save the quick theme shortcut directly and check the original archive mode before stripping privileged bits. See the final build receipt and logs alongside this report.

## Networking and packages

The VM obtained DHCP configuration. On the installed guest hk update timed out resolving deb.debian.org three times and returned an actionable error (offline.png). No signed index was fetched. Successful online installation, recovery after connectivity returns and persistent installed package launch remain open. No trust checks were bypassed. The error alone does not isolate a host, guest or upstream cause.

The host kernel suite passed 886 tests with 2 ignored. The package suite initially exposed a privileged archive mode validation failure. After the fix 107 passed with 1 ignored. Host tests do not establish guest installation success.

## Remaining checks

Exercise right-click and drag-and-drop at multiple scroll positions and resolutions, large concurrent transfers, multi-item restore conflicts and physical hardware. Use copy, verify and then delete for moves between volumes. Only file recycling was tested. Do not rely on undo for directory deletion.

## Earlier build c0fcde738cf8def7ded60d99f90f9208

With the previous live kernel and the installed HKFS2 data volume attached, F6 saved High Contrast without Apply. A fresh VM boot with the same media restored High Contrast (quicktheme and quickreadback). The installed EFI system partition itself retains the initial build.

In a separate guest, Windows 7-Zip x64 ran the information command and Linux BusyBox then listed /home/user. Both exited 0. The subsequent hk get mc failed on DNS with exit 1. The automation pass marker only covers those app exits and shell recovery. It does not indicate that Midnight Commander installed.
