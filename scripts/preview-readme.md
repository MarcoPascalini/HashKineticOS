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
Boot the PC from the stick through its UEFI boot menu. Use a disposable machine with important drives disconnected. Secure Boot must be off (HKOS is not signed yet).
Tested so far only in QEMU as a USB 3 stick; real PCs are untested.

## What you can try
- My Computer, My Documents, My Network, Recycle Bin and Terminal on the desktop.
- Start menu (Windows key / Ctrl+Esc), window drag, Win+arrows snapping, Alt+Tab, Alt+F4.
- In Terminal type `help`.

## Limitations
Networking is off in this launcher. Treat live sessions as temporary. Selected Windows, Linux and managed test applications run. General binary compatibility and foreign filesystem writes remain experimental. `BUILD-INFO.txt` names the exact source revision and toolchain.
Problems: see `TROUBLESHOOTING.md`.

## Offline tools and boot media

Boot the live ISO as an optical disc under x86-64 UEFI or BIOS. Use the separate raw USB image for a USB drive. In the terminal run /bin/offline help to find the calculator, calendar, file reader, counter and Base64 converter. The toolkit is a standalone Linux ELF. TOOLS.ZIP on the optical disc contains the executable, source and notices. Additional DVD archives are ordinary ISO files for external access. They are not auto-installed.

Build releases with ./scripts/package.ps1. Optional ZIP archives in the project dvd directory use unique eight-character or shorter ASCII names (letters, digits and underscore). TOOLS.ZIP is reserved. The DVD limit is 4,700,000,000 bytes including boot images and padding. Use multiple ZIPs for data above the single-extent size limit. Boot-critical files must fit the separate 32 MiB initramfs buffer.

## Support HKOS

[Sponsor Marco Pascalini on GitHub](https://github.com/sponsors/MarcoPascalini) to help fund development and hardware testing. HKOS is free to use.
