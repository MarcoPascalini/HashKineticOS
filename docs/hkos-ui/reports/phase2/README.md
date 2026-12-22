# HKOS Phase 2 desktop and software workflow

Base e6e75af (Phase 1 improvements). Extract the complete files over that project root, rebuild with ./scripts/build.ps1 and boot the debug profile. No executables, third-party packages or disks are included. Run python docs/hkos-ui/reports/phase2/test_thumbnail.py from the root with rustc installed for the decoder tests.

## Guest test setup

QEMU q35, 2 virtual CPUs, 1536 MiB RAM, 1280x800, UEFI, software framebuffer, no network adapter. Live RAM session. Source and kernel identity are in kernel-debug-identity.json. guest.log contains filtered serial output. Screenshots are reduced from the QEMU framebuffer.

## Using the changes

* Select a file in Documents and press F6. Uncompressed 24-bit BGR and 32-bit BGRX BMP files up to 8 MiB can render at up to 192 pixels on the longest edge. Other formats get bounded text or hex previews. The preview uses the session identity and no longer computes a full-file digest. End and Page keys follow selection. Home clears the preview on the parent row. File type icons now distinguish media, code, archives and programs regardless of extension case. PNG and JPEG have icons only.
* Desktop icons use the adaptive visual settings for lift, shadows and blur. The Motion switch turns off icon movement and blur. The high-contrast palette avoids these effects. No new GPU driver is required.
* Ctrl+Shift+Esc opens Task Manager. The left meter tracks CPU and the right meter tracks memory. Short underlines indicate per-process CPU. The values come from the existing scheduler and frame allocator statistics.
* In Software Home, use Find package for a Linux listing or type a package name and press Enter. This searches the actual package manager. Built-in catalog versions and sizes can differ from repository data. Other stores are catalog only. Opening a local .deb searches for a corresponding package, without executing the file.
* If the online index is absent, place a matching Bookworm InRelease, Packages.gz and .deb files at the root of one mounted disk. The package manager checks the signed index, shows local packages and checks the requested archive against the reviewed plan before applying. Multiple candidate volumes are refused. To prepare media, see the Phase 1 cache report. Use Tab then Enter to review a selected search result, Space to acknowledge the script warning and Enter to confirm. Escape cancels the review.

## Limitations

The media index is verified again during review and installation. This can take minutes under emulation. The test covers a data package without setup scripts. Debian maintainer scripts, public repository access, Nano's missing dependency, physical devices, GPU performance and persistence across reboot were outside this test. Software Home does not install Android or commercial software. The static catalog is not proof of package availability.

## Results on build 2d25c17133003686fe6296557e930127

7-Zip created a .7z archive and verified it. Linux BusyBox then listed the home folder and exited 0. Explorer rendered a 192 x 120 thumbnail, switched to welcome.txt with End and cleared the preview with Home. Ctrl+Shift+Esc showed two processes and Down selected the shell. The Motion switch saved animations=false.

The Software Home search for ncurses-base returned one result from /mnt/disk0p1. The graphical review, acknowledgement, confirmation and Installed refresh completed with one installed record. hk list showed version 6.4-4 and 56 files. hk check reported all paths accessible, and cat read /etc/terminfo/README. This was a file presence check, not a byte comparison. The browse through confirmation sequence took roughly three minutes on QEMU TCG.

Screenshot order: start, bitmap, text, clear, tasks, taskselect, menu, store, filter, reading, programs, review, accepted, installed, proof, motion.
