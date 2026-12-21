# HKOS Phase 1 recovery tests

21 December 2026. Cumulative source patch based on 570afba. The ZIP includes complete changed files, guest log excerpts, screenshots and host test output. Rebuild after extracting into the project root. No disk images, third-party packages or executables are distributed.

## Package restore

On HKFS2, hk now records compressed Debian archives, their signed release and compressed index, and a list identifying the selected package hashes. Existing standalone resource packages retain the earlier data snapshot path. On the next start init calls hk restore before starting the shell. It verifies the Debian release signature and index digest, matches the requested archive hashes, resolves dependencies and runs the normal installer checks. It does not execute installed applications or maintainer scripts. If restore fails the shell remains available. Run hk restore for error details. Large indexes add startup time and require RAM and storage.

In QEMU, build a1b77c353bb50f03ead9d5b44fa90ef8 installed java-common and ncurses-base on a blank 256 MiB data disk. With the original installation media removed, hk restored the packages and verified all 62 recorded files were accessible. The update-java-alternatives script was 3174 bytes and mode 755. This verifies executable file restoration, not execution of the Java management script or a Java runtime. See p2install.log and p2restore.log.

Build 982894e8bf0b1401ba45eb2c4a37f45f restored the same signed package, removed java-common, retained ncurses-base, and booted again. The removed executable was absent. See p2receipt.log and p2removed.log.

## Network

A local test DNS server on a QEMU virtual Ethernet segment answered mirror.test and returned a negative response for missing.test. The guest used My Network to select the server. An HTTP server bound to the host loopback served only the original signed InRelease, Packages.gz and ncurses-base archive. HKOS wget downloaded all three, hk offline verified and installed the downloaded package, and cat read the installed README. See p2lan.log, p2lan.out and the four screenshots. This was an isolated test, not public DNS or a public HTTPS mirror. The default Debian mirror previously timed out with QEMU user networking.

## Storage and application regression

Before the fix, 7z.exe i could exit zero even when the DLL would not load. The persisted DLL had BusyBox's file size and failed comparison at byte zero. See p2check.log. A sync walk could remove a streamed inode before its directory entry became visible. The final build serializes the copy through directory publication. A lazy source on the same filesystem uses the memory staging path to avoid re-entering the storage locks. That path needs sufficient free RAM.

The fresh test used Windows 7-Zip 26.06 and Linux BusyBox copied to /home/user/Applications. It compared the DLL against the source, loaded the codec library, archived welcome.txt and tested the resulting archive. On the next boot the only application file on the attached reference media was 7z.dll for byte comparison. The executable and its adjacent DLL were run from the persistent folder. A second DLL copy was made from the persistent source. The archives were recreated in /tmp on each boot. BusyBox listed the applications. See p2copy.log and p2copyboot.log.

## Remaining verification

Public hk update and hk get mc, a multi-package Debian ELF dependency chain, real hardware, power loss during multi-package upgrades and long-duration concurrent transfers remain open. The available Debian media lacked gcc-12-base required by libgcc-s1. No dependency or signature checks were disabled. Start-up revalidation does not guarantee every published package is compatible. Existing damaged files must be recopied from a trusted source.

Host suite results before the last guest-only copy lock change were 888 kernel tests passed with 2 ignored and 109 package tests passed with 1 ignored. The final storage change was exercised in QEMU. The parent reports describe earlier builds.
