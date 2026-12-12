<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS development preview

This is a development preview of HashKineticOS running in a clearly identified
virtual machine (QEMU) on Windows. It is not a certified release.

## Start
1. Install QEMU for Windows (it includes the UEFI firmware).
2. Double-click **Start-HKOS.cmd**. It checks every file against
   `SHA256SUMS.txt` first and refuses to start a damaged download.
3. Old-PC (legacy BIOS) mode: `Start-HKOS.cmd -LegacyBios`.

The QEMU window shows the HKOS boot screen and desktop; the console window
shows the serial log. Click inside QEMU to capture the mouse; Ctrl+Alt+G releases it.

## Live USB (real PC, UEFI)
`hkos-live-usb.img` is a raw disk image. Write it to a USB stick you can erase
with Rufus (choose **DD image mode**) or balenaEtcher; this erases the stick.
Boot the PC from the stick through its UEFI boot menu. HKOS runs from memory and
does not touch internal disks. Secure Boot must be off (HKOS is not signed yet).
Tested so far only in QEMU as a USB 3 stick; real PCs are untested.

## What you can try
- My Computer, My Documents, My Network, Recycle Bin and Terminal on the desktop.
- Start menu (Windows key / Ctrl+Esc), window drag, Win+arrows snapping, Alt+Tab, Alt+F4.
- In Terminal type `help`.

## Limitations
Networking is off in this preview launcher, files are not kept between runs, and
no Windows, Linux or macOS applications run yet. Foreign disks (NTFS, ext4, Btrfs,
XFS) are read-only. `BUILD-INFO.txt` names the exact source revision and toolchain.
Problems: see `TROUBLESHOOTING.md`.
