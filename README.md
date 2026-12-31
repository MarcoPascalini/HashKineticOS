<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS (HKOS)

**One desktop for HKOS, Windows and Linux applications.**

HashKineticOS is a free, open-source x86-64 operating system built in Rust. It boots its own kernel and runs native HKOS applications alongside selected Windows and Linux programs.

[![Sponsor Marco Pascalini on GitHub](https://img.shields.io/badge/Sponsor-MarcoPascalini-db61a2?style=for-the-badge&logo=githubsponsors&logoColor=white)](https://github.com/sponsors/MarcoPascalini)

**Local preview 0.1.63** · [Try it in a VM](#try-it-in-a-virtual-machine) · [Supported features](#what-hkos-already-supports) · [Work in progress](#what-were-working-on) · [See the desktop](#desktop-tour) · [Check compatibility](#compatibility) · [Support development](#become-a-founding-supporter)

[![HKOS desktop with the Start menu open, a centered dock and quick controls on the right](docs/hkos-ui/reports/ui/wave2/hkux/screenshots/menu.png)](docs/hkos-ui/reports/ui/wave2/hkux/screenshots/menu.png)

**Try it in a few minutes.** Boot the live ISO in a disposable virtual machine, press **Ctrl+Esc** to open Start and launch Terminal. Type `/bin/offline help` to explore the tools available without a network connection.

> Physical hardware support is experimental. Keep important disks disconnected while testing.

## Recent development builds

These screenshots come from HKOS running in QEMU. The tests use separate application packages and a newer kernel than the local 0.1.63 ISO.

### Extract one file with Windows 7-Zip

Open a ZIP, select a file and choose **Extract**. In the test, HKOS wrote the selected file byte for byte and left the other entry untouched. The toolbar displays all seven icons from the application resources.

| Browse the archive | Choose the extraction destination |
| --- | --- |
| [![7-Zip File Manager listing a Documents folder and a text file on the HKOS desktop](docs/images/hkos/7zip-files.png)](docs/images/hkos/7zip-files.png) | [![7-Zip extraction dialog inside HKOS](docs/images/hkos/7zip-extract.png)](docs/images/hkos/7zip-extract.png) |

### Run Linux desktop tools

| Xcalc | Xclock |
| --- | --- |
| [![Linux Xcalc calculator rendered on the HKOS desktop](docs/images/hkos/xcalc.png)](docs/images/hkos/xcalc.png) | [![Linux Xclock rendered on the HKOS desktop](docs/images/hkos/xclock.png)](docs/images/hkos/xclock.png) |

Both X11 applications passed rendering checks. A separate Linux test painted a window, resized it, received Escape and closed without leaving pixels behind.

### What changed under the hood

- **Windows graphics.** A Windows executable drew a pixel with different horizontal and vertical scales and a reversed Y axis. After switching back to ordinary screen coordinates, it read the same color at the expected location.
- **Offline dependencies.** The [DVD packaging tool](scripts/stage-dvd-dependencies.py) stages SHA-256-checked Debian packages. Across five archives, the scan found providers for every declared shared-library name in 185 original ELF targets. The full inventory covers 224 programs, helpers and scripts. In a separate guest test, HKOS installed four packages in dependency order from a local ZIP.
- **Application limits.** Chromium now exits cleanly after printing its version. Browser interaction remains unverified. WinRAR creates windows but stalls before displaying a frame, and OpenOffice still faults during startup.

## What HKOS already supports

These examples come from HKOS development builds tested in QEMU. The [compatibility table](#compatibility) gives the details for each platform.

- **A familiar desktop.** Launch apps from Start, switch windows with Alt+Tab, snap them with the Windows key and arrow keys, and inspect file properties in Explorer.
- **Accessibility and older computers.** Choose high contrast, open the on-screen keyboard or use software rendering. HKOS reached the desktop in a VM with 512 MiB of RAM.
- **Windows and Linux apps on one screen.** A 32-bit Windows program and a 64-bit Linux Wayland client ran side by side. Separate tests covered 7-Zip extraction, BusyBox and a dynamically linked Linux program.
- **Offline tools and storage.** Use the [calendar, calculator and text utilities](#offline-tools) without internet access. HKFS2 keeps files across reboots on a persistent volume.
- **USB and networking.** HKOS detects USB keyboards, mice and storage. In one test, a mouse reconnected 100 times through a hub while a second identical mouse stayed registered. A virtual Ethernet adapter obtained an address automatically and reached the gateway.
- **Signed driver packages.** With a trusted local catalog configured, HKOS can find a package for an unclaimed device, verify it and save it for later use. Package upgrades and rollback survive reboot. Running the external driver is still in development.
- **Early .NET and DirectX support.** Small test programs exercised file access, asynchronous methods, keyboard input in a text box and Direct3D 11 drawing.

## What we're working on

- **Plug-and-play on real PCs.** Activate compatible Windows and Linux drivers, verify online downloads, and expand Wi-Fi, Bluetooth, audio and graphics support.
- **More Windows and Linux applications.** Improve installer support, Debian package dependencies, GTK and Qt applications, and handling of Windows and Linux file paths.
- **Fuller .NET support.** Run more .NET Framework and modern .NET apps, including programs that use parallel tasks, WinForms designer layouts and WPF data binding.
- **Games and graphics.** Expand DirectX rendering, test real games and use GPU acceleration where available while keeping software rendering for older computers.
- **Safer disk access.** Expand read and write support across Windows and Linux filesystems and test recovery after interrupted writes or unexpected drive removal.
- **A desktop for more devices.** Improve keyboard navigation, touch controls and layouts for small screens, then validate them on older PCs, tablets and phones.

## Desktop tour

These screenshots come from HKOS development builds running in QEMU. Select any image to see it at full resolution.

### Windows and Linux, side by side

The blue window is a 32-bit Windows program drawing text with GDI. The checkerboard comes from a 64-bit Linux Wayland client. Both are running on the native HKOS desktop.

[![A blue Windows PE32 window overlaps a turquoise Linux Wayland checkerboard on the HKOS desktop](docs/hkos-ui/reports/ui/mixed-desktop/mixed-1-coexistence.png)](docs/hkos-ui/reports/ui/mixed-desktop/mixed-1-coexistence.png)

[See the Linux window close](docs/hkos-ui/reports/ui/mixed-desktop/mixed-2-after-wayland-exit.png) · [See the desktop after both close](docs/hkos-ui/reports/ui/mixed-desktop/mixed-3-after-pe32-dismiss.png) · [Inspect all 10 guest checks](docs/hkos-ui/reports/ui/mixed-desktop/summary.json)

These small test programs show how the three environments share the screen. The [compatibility table](#compatibility) covers applications tested so far and the limits you may encounter.

### Make the desktop yours

| File Explorer | Accessibility |
| --- | --- |
| [![Explorer with a file selected and its properties shown alongside the folder contents](docs/hkos-ui/reports/ui/m05-m07/screenshots/m05-explorer-properties.png)](docs/hkos-ui/reports/ui/m05-m07/screenshots/m05-explorer-properties.png) | [![HKOS accessibility settings with the on-screen keyboard open](docs/hkos-ui/reports/ui/m05-m07/screenshots/m06-a11y-perapp-osk.png)](docs/hkos-ui/reports/ui/m05-m07/screenshots/m06-a11y-perapp-osk.png) |
| Inspect file properties without leaving the folder. | Open the on-screen keyboard and adjust accessibility settings. |
| **Daylight** | **High contrast** |
| [![Light Start menu and Daylight desktop panels](docs/hkos-ui/reports/ui/wave2/hkux/screenshots/daylight.png)](docs/hkos-ui/reports/ui/wave2/hkux/screenshots/daylight.png) | [![High-contrast Start menu with outlined controls and dark desktop panels](docs/hkos-ui/reports/ui/wave2/hkux/screenshots/contrast.png)](docs/hkos-ui/reports/ui/wave2/hkux/screenshots/contrast.png) |

**Working with limited memory?** In a [512 MiB QEMU test](docs/hkos-ui/reports/ui/legacy-cert/summary.json), HKOS reached a 1280 × 800 desktop with two virtual CPUs and software rendering.

### Full HKOS slide tour

Explore **71 slides** from HKOS development builds in QEMU. Expand a chapter, then select a slide to see it at full resolution. The timestamps follow the 22-minute walkthrough.

The installer stops before writing to disk. The Linux chapter shows a DNS timeout during the Midnight Commander install and a successful BusyBox run. The [compatibility table](#compatibility) lists the limits of the application tests.

<details>
<summary><strong>Windows and Linux on one desktop</strong> · Slide 01 · 00:00</summary>

**01 · HashKineticOS**

[![An independent, open-source operating system by Marco Pascalini.](docs/tour/01-HashKineticOS.webp)](docs/tour/01-HashKineticOS.webp)

</details>

<details>
<summary><strong>The seven startup checks</strong> · Slides 02–09 · 00:12</summary>

**02 · Before login**

[![Seven icons track real startup checks. Green means ready. Amber means something is limited. Read the log below the progress bar, or open Boot Log after signing in.](docs/tour/02-Before-login.webp)](docs/tour/02-Before-login.webp)

**03 · Hardware**

[![HKOS scans the PCI bus for graphics, storage, network, audio and USB controllers. Finding a device is the first step. It still needs a compatible driver to work.](docs/tour/03-Hardware.webp)](docs/tour/03-Hardware.webp)

**04 · Processors**

[![HKOS targets 64-bit x86 PCs, including Intel and AMD systems. The kernel schedules work across available CPUs. This VM has two virtual CPUs. Wider testing on older and newer PCs is still ahead.](docs/tour/04-Processors.webp)](docs/tour/04-Processors.webp)

**05 · Security**

[![The shield tracks startup security checks, including the source of random data. The kernel checks CPU protections and separates app memory from privileged kernel memory.](docs/tour/05-Security.webp)](docs/tour/05-Security.webp)

**06 · Storage**

[![HKFS2 handles persistent HKOS storage. The tour also shows FAT16 and FAT32 media mounted read-only. NTFS and ext4 writes remain experimental. Use disposable images for testing.](docs/tour/06-Storage.webp)](docs/tour/06-Storage.webp)

**07 · Network**

[![The e1000 driver recognized a virtual Ethernet adapter. DHCP can supply an IPv4 address. IPv6 can configure itself with SLAAC. A working adapter does not guarantee internet access.](docs/tour/07-Network.webp)](docs/tour/07-Network.webp)

**08 · Input**

[![HKOS checks for a keyboard. The desktop accepts mouse input, keyboard shortcuts and an on-screen keyboard. Physical touchscreens and other device combinations still need testing.](docs/tour/08-Input.webp)](docs/tour/08-Input.webp)

**09 · Shell**

[![The final monitor icon tracks the graphical shell. The desktop brings together windows, menus, workspaces and input. A software framebuffer keeps this VM usable without an accelerated GPU.](docs/tour/09-Shell.webp)](docs/tour/09-Shell.webp)

</details>

<details>
<summary><strong>Sign in, launch apps and switch windows</strong> · Slides 10–16 · 02:49</summary>

**10 · A live session**

[![Choose Start live session to try the desktop before installing. The live user signs in without writing a new system to disk. Copy anything important to persistent storage before restarting.](docs/tour/10-A-live-session.webp)](docs/tour/10-A-live-session.webp)

**11 · The desktop**

[![My Computer, Documents and Network sit on the left. The dock holds app shortcuts and workspace numbers. The right panel shows the clock, CPU load, memory and quick controls.](docs/tour/11-The-desktop.webp)](docs/tour/11-The-desktop.webp)

**12 · Start menu**

[![Press the Windows key or Ctrl + Esc. Choose a pinned app, browse a category or type part of a name. Try Files, Settings, Terminal or System Information.](docs/tour/12-Start-menu.webp)](docs/tour/12-Start-menu.webp)

**13 · Find an app**

[![Type terminal in Start. The list narrows to Kinetic Terminal. Press Enter to launch the first match. Escape closes the menu without opening an app.](docs/tour/13-Find-an-app.webp)](docs/tour/13-Find-an-app.webp)

**14 · Right-click**

[![Right-click an empty area for new folders, display size, themes, settings and capture tools. The menu changes over a file, folder or running app.](docs/tour/14-Right-click.webp)](docs/tour/14-Right-click.webp)

**15 · Display size**

[![Choose Set resolution from the desktop menu. Scroll through the modes, select a size and choose Apply or Cancel. This session is running at 1280 × 800.](docs/tour/15-Display-size.webp)](docs/tour/15-Display-size.webp)

**16 · Switch windows**

[![Press Alt + Tab to bring up open windows. Type part of a title to filter the list. The example switches between Settings and Files.](docs/tour/16-Switch-windows.webp)](docs/tour/16-Switch-windows.webp)

</details>

<details>
<summary><strong>Choose a disk and review the installation plan</strong> · Slides 17–20 · 04:57</summary>

**17 · Install HKOS**

[![Search Start for Install HKOS. Press Enter to see candidate drives. The installer is separate from the live session. This tour uses an empty virtual disk.](docs/tour/17-Install-HKOS.webp)](docs/tour/17-Install-HKOS.webp)

**18 · Choose a disk**

[![Compare the drive size, serial number and Live USB label. Use the arrow keys to select the destination. The 4 GiB disk is our disposable target. The smaller drive holds the boot image.](docs/tour/18-Choose-a-disk.webp)](docs/tour/18-Choose-a-disk.webp)

**19 · Review the plan**

[![The review lists the EFI boot partition and the HKOS data partition. Left and Right adjust the proposed size. This example would erase the target. Escape goes back.](docs/tour/19-Review-the-plan.webp)](docs/tour/19-Review-the-plan.webp)

**20 · Final check**

[![The installer asks for a phrase tied to the selected disk. Check the target again before proceeding. We stopped here. No installation or disk erase was performed.](docs/tour/20-Final-check.webp)](docs/tour/20-Final-check.webp)

</details>

<details>
<summary><strong>Boot Log, computer details and Task Manager</strong> · Slides 21–24 · 06:11</summary>

**21 · Boot Log**

[![Search Start for Boot Log. System Logs shows each stage, its duration and detected devices. A copy is saved in Documents as boot-log.txt for troubleshooting.](docs/tour/21-Boot-Log.webp)](docs/tour/21-Boot-Log.webp)

**22 · Computer details**

[![Search for System Information to inspect the CPU, memory, uptime, PCI devices and processor protections. Compare the online CPU count with the resources assigned to your VM.](docs/tour/22-Computer-details.webp)](docs/tour/22-Computer-details.webp)

**23 · Task Manager**

[![Press Ctrl + Shift + Esc. Compare CPU, memory, thread count and process IDs. Select a process before using End task. Unsaved work may be lost.](docs/tour/23-Task-Manager.webp)](docs/tour/23-Task-Manager.webp)

**24 · Native jobs**

[![The Jobs tab groups eligible processes. Select a native job to hold it, resume it or request termination. This session has no active native jobs.](docs/tour/24-Native-jobs.webp)](docs/tour/24-Native-jobs.webp)

</details>

<details>
<summary><strong>Themes, accessibility and screenshots</strong> · Slides 25–31 · 07:29</summary>

**25 · Themes and glass**

[![Open Settings to adjust opacity, blur, text size, animations, the dock and widgets. With the desktop focused, press F6 for the next theme or Shift + F6 to go back.](docs/tour/25-Themes-and-glass.webp)](docs/tour/25-Themes-and-glass.webp)

**26 · Daylight**

[![The Daylight palette uses light surfaces for menus and widgets. The wallpaper stays in place. Open Start after switching to judge how clearly the icons and text stand out.](docs/tour/26-Daylight.webp)](docs/tour/26-Daylight.webp)

**27 · High contrast**

[![Bright outlines separate buttons and panels from the dark background. Compare the focus border and the quick controls with the Daylight view.](docs/tour/27-High-contrast.webp)](docs/tour/27-High-contrast.webp)

**28 · Accessibility**

[![Press F8 for accessibility settings. Review reduced motion, high contrast, focus magnification and app-specific overrides. Choose a target app before changing an override.](docs/tour/28-Accessibility.webp)](docs/tour/28-Accessibility.webp)

**29 · On-screen keys**

[![Enable the on-screen keyboard in Accessibility. It opens along the bottom of the desktop. Keep the text field in focus and use the pointer to choose keys.](docs/tour/29-On-screen-keys.webp)](docs/tour/29-On-screen-keys.webp)

**30 · Screen capture**

[![Print Screen captures the desktop. Win + Shift + S starts a region selection. Adjust the outline to exclude unrelated windows and private information.](docs/tour/30-Screen-capture.webp)](docs/tour/30-Screen-capture.webp)

**31 · Control gallery**

[![Press F7 to inspect buttons, checkboxes, sliders and text fields. Compare focused, disabled and pressed states. This is a developer test screen.](docs/tour/31-Control-gallery.webp)](docs/tour/31-Control-gallery.webp)

</details>

<details>
<summary><strong>Browse drives, copy files and check transfers</strong> · Slides 32–38 · 09:31</summary>

**32 · My Computer**

[![Compare drive letters, capacity and access. C is temporary memory, D is the read-only FAT32 boot volume and E is unmounted. Double-click a mounted drive to browse it.](docs/tour/32-My-Computer.webp)](docs/tour/32-My-Computer.webp)

**33 · Inside a drive**

[![The left column lists volumes. The main pane shows the folders and files on the drive you opened. D maps to /mnt/disk0p1. Double-click EFI to explore or use Parent Folder to go up.](docs/tour/33-Inside-a-drive.webp)](docs/tour/33-Inside-a-drive.webp)

**34 · File details**

[![Open Files, select a folder and press P for properties. F6 toggles the preview pane. The side panel shows the selected item’s path, type and permissions.](docs/tour/34-File-details.webp)](docs/tour/34-File-details.webp)

**35 · Copy a file**

[![In Documents, select boot-log.txt and press Ctrl + C. The highlighted row identifies the source. Open Files and navigate to a writable destination before pasting.](docs/tour/35-Copy-a-file.webp)](docs/tour/35-Copy-a-file.webp)

**36 · Paste and check**

[![In /tmp, press Ctrl + V. The report now appears alongside BusyBox. The notification confirms that copying finished. This folder is temporary. Keep the original in Documents.](docs/tour/36-Paste-and-check.webp)](docs/tour/36-Paste-and-check.webp)

**37 · Two folders**

[![F3 opens a second pane showing Documents. F4 toggles the transfer panel below the folders. Compare the source and destination while keeping the job list in view.](docs/tour/37-Two-folders.webp)](docs/tour/37-Two-folders.webp)

**38 · Disk Manager**

[![Press F1 inside Files for a volume summary. Check the filesystem, mount status and whether a drive is writable. Use this view to inspect a disk before choosing a destination.](docs/tour/38-Disk-Manager.webp)](docs/tour/38-Disk-Manager.webp)

</details>

<details>
<summary><strong>Smart Explorer, file versions and Time Machine</strong> · Slides 39–43 · 11:38</summary>

**39 · Find a file**

[![Press F9 to open Smart Explorer. In Search, enter part of a name. Narrow the results by type, size or age. The result shows the full path to welcome.txt.](docs/tour/39-Find-a-file.webp)](docs/tour/39-Find-a-file.webp)

**40 · Smart folders**

[![The Folders and Org tab groups files by rules such as recent items, documents or large pictures. Review a proposed duplicate group before deciding what to keep.](docs/tour/40-Smart-folders.webp)](docs/tour/40-Smart-folders.webp)

**41 · File versions**

[![Graph and Ver shows relationships and recorded versions for the selected item. Check the file path and revision before considering a restore. Only captured versions are available.](docs/tour/41-File-versions.webp)](docs/tour/41-File-versions.webp)

**42 · Clipboard**

[![The Clipboard tab offers Pin, Paste Selected and Clear Unpinned. Check the selected entry before pasting. This example shows a test entry, separate from the file copy we just made.](docs/tour/42-Clipboard.webp)](docs/tour/42-Clipboard.webp)

**43 · Time Machine**

[![The checkpoint view separates workspace state from file contents. Review the selected checkpoint before choosing a restore action. Keep independent backups of important files.](docs/tour/43-Time-Machine.webp)](docs/tour/43-Time-Machine.webp)

</details>

<details>
<summary><strong>Automatic and manual IP settings</strong> · Slides 44–46 · 13:12</summary>

**44 · Automatic setup**

[![Search Start for My Network. Check the adapter, link, address, gateway and DNS servers. This VM received 10.0.2.15 through DHCP. IPv6 uses automatic configuration.](docs/tour/44-Automatic-setup.webp)](docs/tour/44-Automatic-setup.webp)

**45 · Manual IP**

[![Select IPv4 assignment and press Space for Fixed. Enter the address and prefix, gateway and DNS servers. Tab moves between fields. Use values supplied by your network administrator. This example was not applied.](docs/tour/45-Manual-IP.webp)](docs/tour/45-Manual-IP.webp)

**46 · Check the link**

[![Open Kinetic Terminal and enter ipconfig. Compare the IPv4 address, subnet mask and gateway with My Network. If a site still fails, check DNS separately with nslookup.](docs/tour/46-Check-the-link.webp)](docs/tour/46-Check-the-link.webp)

</details>

<details>
<summary><strong>Edit files, identify missing drivers and check for updates</strong> · Slides 47–49 · 14:11</summary>

**47 · Edit a text file**

[![Use pwd to check the folder and ls to list its contents. Run append note.txt hello and then cat note.txt. A second append adds another line without replacing the first.](docs/tour/47-Edit-a-text-file.webp)](docs/tour/47-Edit-a-text-file.webp)

**48 · Missing drivers**

[![Run hk driver missing to list hardware IDs that still need a match. The vendor and device numbers help identify a controller. A matching, trusted driver is required before installation.](docs/tour/48-Missing-drivers.webp)](docs/tour/48-Missing-drivers.webp)

**49 · System updates**

[![HKOS Updates checks the installed system and trusted release keys. This live build refuses the update because the prerequisites are missing. The hk update command handles Debian package lists separately.](docs/tour/49-System-updates.webp)](docs/tour/49-System-updates.webp)

</details>

<details>
<summary><strong>Debian packages, Midnight Commander and BusyBox</strong> · Slides 50–53 · 15:09</summary>

**50 · Find packages**

[![Search Start for Add/Remove Programs. Choose Available, update the list and search for a package. Review changes before installing. The Installed tab here is empty in a fresh live session.](docs/tour/50-Find-packages.webp)](docs/tour/50-Find-packages.webp)

**51 · Refresh the list**

[![Run hk update to fetch Debian’s signed package index. After a successful refresh, try hk search mc and hk show mc. In this VM, DNS timed out while looking up deb.debian.org.](docs/tour/51-Refresh-the-list.webp)](docs/tour/51-Refresh-the-list.webp)

**52 · Midnight Commander**

[![Use hk get mc to request Midnight Commander and its dependencies. After installation, enter mc to launch it. The repository was unreachable in this run. The shell reports that mc is missing.](docs/tour/52-Midnight-Commander.webp)](docs/tour/52-Midnight-Commander.webp)

**53 · Run BusyBox**

[![For this standalone Linux binary, create a tools folder, copy BusyBox from the mounted drive and set execute permission with chmod 755. tools/busybox ls /home/user ran successfully without a download.](docs/tour/53-Run-BusyBox.webp)](docs/tour/53-Run-BusyBox.webp)

</details>

<details>
<summary><strong>WinRAR setup and 7-Zip archive tests</strong> · Slides 54–60 · 16:24</summary>

**54 · Windows setup**

[![Open a supported Windows setup executable and review the destination and terms. This is WinRAR setup in a disposable virtual machine. Support varies by installer and application.](docs/tour/54-Windows-setup.webp)](docs/tour/54-Windows-setup.webp)

**55 · File associations**

[![The next page offers archive types and desktop integration choices. Select only the formats you want the app to handle. Individual shell integrations still need testing.](docs/tour/55-File-associations.webp)](docs/tour/55-File-associations.webp)

**56 · Extract an archive**

[![Right-click the archive on the desktop. Choose Extract to new folder to keep its contents separate from nearby files. Check the destination before opening anything you extracted.](docs/tour/56-Extract-an-archive.webp)](docs/tour/56-Extract-an-archive.webp)

**57 · Check the result**

[![Explorer opens the extraction destination. Inspect the new folder and compare it with the archive you selected. This view shows the folder created by the extraction.](docs/tour/57-Check-the-result.webp)](docs/tour/57-Check-the-result.webp)

**58 · Portable 7-Zip**

[![This is the x64 Windows command-line build. Copy 7z.exe and 7z.dll into the same folder and give the executable run permission. We used /tmp for a disposable test.](docs/tour/58-Portable-7-Zip.webp)](docs/tour/58-Portable-7-Zip.webp)

**59 · Create an archive**

[![7z.exe a adds a file to an archive. This run compressed dx.exe into sample.7z with the real 64-bit Windows binary. The program reports one file read and a successful result.](docs/tour/59-Create-an-archive.webp)](docs/tour/59-Create-an-archive.webp)

**60 · Test the archive**

[![Run 7z.exe t with the archive path. The output shows the compression method, size and test result. The Windows process returned exit code zero.](docs/tour/60-Test-the-archive.webp)](docs/tour/60-Test-the-archive.webp)

</details>

<details>
<summary><strong>32-bit Windows graphics and Direct3D 11</strong> · Slides 61–63 · 18:35</summary>

**61 · 32-bit Windows**

[![This PE32 program uses Windows GDI to draw text and a window on the shared desktop. The x64 7-Zip example used a different executable format, PE32+.](docs/tour/61-32-bit-Windows.webp)](docs/tour/61-32-bit-Windows.webp)

**62 · 64-bit DirectX**

[![A Windows x64 test creates a Direct3D 11 device and a DXGI swap chain. Present sends the blue frame to an HKOS window. This run uses the software display fallback.](docs/tour/62-64-bit-DirectX.webp)](docs/tour/62-64-bit-DirectX.webp)

**63 · Drawing triangles**

[![The D3D11 test draws triangles, changes viewports and applies a grayscale pixel shader. It reads pixels back to check the result. The test passed. Broader shader and game compatibility is ongoing.](docs/tour/63-Drawing-triangles.webp)](docs/tour/63-Drawing-triangles.webp)

</details>

<details>
<summary><strong>WinForms, C# source and WPF</strong> · Slides 64–66 · 19:33</summary>

**64 · WinForms**

[![A C# test calls MessageBox.Show with OK and Cancel. The program checks whether Cancel returns the expected DialogResult. This is a focused Windows Forms compatibility test.](docs/tour/64-WinForms.webp)](docs/tour/64-WinForms.webp)

**65 · Inside the test**

[![The C# source compares the result with DialogResult.Cancel. An unexpected answer returns error code 7. The next part creates a Form and adds a TextBox.](docs/tour/65-Inside-the-test.webp)](docs/tour/65-Inside-the-test.webp)

**66 · WPF**

[![The WPF version asks the same question using MessageBoxButton and MessageBoxResult. It also has a separate editor test. Full Microsoft CoreCLR activation is still in development.](docs/tour/66-WPF.webp)](docs/tour/66-WPF.webp)

</details>

<details>
<summary><strong>X11, Wayland and the shared desktop</strong> · Slides 67–69 · 20:33</summary>

**67 · X11**

[![A Linux X11 test draws an orange and purple checkerboard. HKOS displays it in a desktop window. The pattern makes missing or misplaced pixels easy to spot.](docs/tour/67-X11.webp)](docs/tour/67-X11.webp)

**68 · Wayland**

[![A Wayland client submits a blue checkerboard to a surface. The desktop presents it alongside its own controls. This is a separate display path from X11.](docs/tour/68-Wayland.webp)](docs/tour/68-Wayland.webp)

**69 · Side by side**

[![A Windows GDI test and a Linux Wayland client occupy the same HKOS desktop. The shared window view works for these examples. Full app and game support remains a work in progress.](docs/tour/69-Side-by-side.webp)](docs/tour/69-Side-by-side.webp)

</details>

<details>
<summary><strong>Try HKOS and support development</strong> · Slides 70–71 · 21:26</summary>

**70 · Try the preview**

[![github.com/MarcoPascalini/HashKineticOS](docs/tour/70-Try-the-preview.webp)](docs/tour/70-Try-the-preview.webp)

**71 · Support HKOS**

[![Help Marco keep building and testing HKOS.](docs/tour/71-Support-HKOS.webp)](docs/tour/71-Support-HKOS.webp)

</details>

**Help shape the next preview.** Star [HashKineticOS on GitHub](https://github.com/MarcoPascalini/HashKineticOS), [report an app you tried](https://github.com/MarcoPascalini/HashKineticOS/issues) or [fund the next round of testing](https://buy.stripe.com/8x214o2ojeJMfAj07X38400). A useful report includes the app version, what you tried and what happened.

## Become a Founding Supporter

**Imagine opening HKOS years from now and seeing your name among the people who helped make it possible.**

I’m building HashKineticOS independently, one line of code at a time. My dream is to create a free operating system where people can use their Windows and Linux applications together on one desktop.

I’m also undergoing daily dialysis, waiting for a kidney transplant, facing multiple surgeries and supporting my family. Every contribution gives me more time to work on HKOS, test applications and bring more hardware to life.

**HKOS will always remain free and open source.** Everyone gets the same access to drivers, application compatibility, security updates, performance improvements and accessibility features.

[Sponsor me on GitHub](https://github.com/sponsors/MarcoPascalini) · [❤️ Support HKOS on Stripe](https://buy.stripe.com/8x214o2ojeJMfAj07X38400) · [Other ways to contribute](#ways-to-support-hkos)

### Donation tiers

[GitHub Sponsors is live](https://github.com/sponsors/MarcoPascalini). Choose a tier on GitHub to support my work. The recognition plans below are separate from the benefits listed on GitHub.

I’m planning a Founders Hall inside HKOS, where supporters can choose to appear by name or alias. You can also stay anonymous. Donation amounts will be private by default.

> **Program status** — Donations are open today. The tiers and benefits below are proposed and aren’t available yet. The plan is to count contributions cumulatively so smaller donations can add up over time.

| Total donated | Tier | Planned recognition and benefits |
| ---: | --- | --- |
| €1+ | 💙 Supporter | Your name or alias in the community credits |
| €10+ | 🥉 Bronze | Bronze badge and an exclusive wallpaper |
| €25+ | 🥈 Silver | Silver badge, wallpaper collection and profile customization |
| €50+ | 🥇 Gold | Gold badge, exclusive desktop theme and supporter certificate |
| €100+ | 💎 Platinum | Animated theme, personalized About screen and permanent credits |
| €250+ | 🚀 Pioneer | Founding supporter status, exclusive boot animation and roadmap voting |
| €500+ | ⭐ Founder | Dedicated Founders Hall entry, custom desktop branding and early preview access |
| €1,000+ | 👑 Visionary | Prominent permanent recognition, a personal message and website profile |
| €2,500+ | 🏛️ Patron | Company logo, sponsor profile and acknowledgment in release notes |
| €5,000+ | 🌍 Legacy Sponsor | Permanent founding partner recognition and a dedicated sponsor page |

### Ways to support HKOS

- **GitHub Sponsors:** [https://github.com/sponsors/MarcoPascalini](https://github.com/sponsors/MarcoPascalini)
- **PayPal:** `marco@pascalini.com`
- **Stripe:** [![Support HKOS](https://img.shields.io/badge/Support%20HKOS-Stripe-635BFF?style=for-the-badge&logo=stripe&logoColor=white)](https://buy.stripe.com/8x214o2ojeJMfAj07X38400)
- **Bitcoin (BTC):** `bc1qervn7xvnqsjrspy4m06jlad4626vckd4n3wcl5`
- **Ethereum / USDC (ERC-20):** `0x1dC84D4A032B68055f8f9015807AEbb56ffD6Ee5`
- **Ripple (XRP):** `rDbXhU7ufLun8UB6dT1uzu6dpe3txEAJ2k`
- **Youtube Channel:** (https://youtube.com/@quantum-alchemy)
- **LinkedIn:** (https://www.linkedin.com/in/pascalini/)

For any software/mobile or development work in general mail me at marco@pascalini.com .
Thank you for supporting the future of independent computing!

## Try it in a virtual machine

1. Check [GitHub Releases](https://github.com/MarcoPascalini/HashKineticOS/releases) for the live ISO. If no binary is available, follow the build instructions below. Extract the ISO if it came in a ZIP.
2. Create an x86-64 VM with two virtual CPUs and 1 GiB RAM. Leave its hard disk disconnected. Attach the ISO you downloaded as a virtual DVD. The local build shown here is `HashKineticOS-0.1.63-live.iso`.
3. Choose legacy BIOS or UEFI with Secure Boot disabled in the VM. Boot from the DVD.
4. Open Terminal and type `help`. Try the offline commands below. Treat the live session as temporary.

The local 0.1.63 preview ISO is 602,486,784 bytes. Its SHA-256 is `8ff2c7e87c3566aa0c016cf97265553e6876ccc151b9b9478d43fd20fd3e19dc`. Check the sidecar checksum for the specific image you download. Local rebuilds can differ.

```powershell
Get-FileHash .\HashKineticOS-0.1.63-live.iso -Algorithm SHA256
```

The full Windows preview folder also contains `Start-HKOS.cmd` for QEMU and a separate UEFI USB image. The ISO download alone does not include that launcher. Writing a raw image erases the destination USB drive.

## Offline tools

The live system includes a standalone Linux ELF utility. No downloads or account are required. The calendar uses Monday as its first day. The calculator uses integer arithmetic.

```text
/bin/offline help
/bin/offline cal 2024 2
/bin/offline calc 12 x 7
/bin/offline read /etc/version
/bin/offline count /etc/motd
/bin/offline encode Hello
/bin/offline decode SGVsbG8=
```

The DVD also carries `TOOLS.ZIP` with the executable, source and license notices. Optional DVD archives are ordinary files for extraction. They are not installed automatically.

## Compatibility

This table separates tested examples from broader compatibility goals. The application tests use separate fixtures. DVD contents vary by build. Files on the DVD are not automatically installed.

| Area | Working examples and current limits |
| --- | --- |
| Desktop | Start menu, taskbar, file browser, terminal, multiple windows and desktop icons. Try Ctrl+Esc, Alt+Tab, Alt+F4 and Windows key + arrow keys. |
| Windows | Selected x64 PE programs and Win32 menus. Guest tests exercised RAR archive creation, UnRAR extraction, 7-Zip graphical extraction and installer launch and cancellation. The current WinRAR GUI test times out. Arbitrary installers and applications remain unverified. |
| Linux | Static BusyBox and a dynamically linked ELF hello program ran in the guest. Tests exercised file copies, checksums, path normalization and basic utilities. General Debian package compatibility remains incomplete. |
| .NET | HKOS interprets a subset of CIL. x64 probes built with .NET Framework and .NET 8 exercised file I/O, type inspection, selected static method invocation, cooperative threads, task waits and nested non-generic async methods. Full CoreCLR, general exception handling, parallel managed execution and arbitrary dependencies remain open. |
| WinForms and WPF | Message boxes and a single text box passed keyboard round trips. Designer forms, general control trees, XAML and data binding remain incomplete. |
| Graphics | Software framebuffer fallback and a Direct3D 11 test covering shader execution, indexed drawing, pixel readback, resize and fullscreen. These tests do not establish game compatibility or hardware acceleration. |
| Storage | HKFS2 persistence and filesystem-specific import paths. FAT32 fixtures were used in application tests. Write support varies by format. Experimental NTFS and ext4 write tests belong on disposable images. |
| Hardware | QEMU detected PS/2 input, xHCI USB keyboard and mouse, Intel e1000 and Realtek RTL8139 adapters. Intel HD Audio initialized a codec and PCM output with a silent backend. Physical playback, network throughput and individual PC models need testing. |

The kernel includes preemptive SMP scheduling, user-mode processes, virtual memory, copy-on-write fork, threads, futexes and IPC. The managed interpreter schedules its own work cooperatively. See [development status](STATUS.md) and [design decisions](DECISIONS.md) for more detail.

## Build from source

Use Windows x64, PowerShell, Git, Python 3, Rustup and the MSVC C++ build tools. Install QEMU for Windows with its x86-64 UEFI firmware for guest tests. The first build needs access to Rust toolchains and crate dependencies. The repository pins Rust 1.95.0.

```powershell
git clone https://github.com/MarcoPascalini/HashKineticOS.git
Set-Location HashKineticOS
rustup show
rustup target add x86_64-unknown-none x86_64-unknown-uefi
.\scripts\doctor.ps1
.\scripts\package.ps1
```

The package script builds user programs, the kernel and bootloaders, then stages and checks the preview under `dist/preview-0.1.63/`. The directory name follows [VERSION](VERSION). It contains the optical ISO, SHA-256 sidecar, raw BIOS and UEFI USB images, boot files, launcher, build identity and checksum manifest. Generated images belong in release assets.

For a development boot, use `.\run-hkos.ps1` or `.\run-hkos.ps1 -Bios`. Set `HKOS_QEMU` and `HKOS_FIRMWARE` if QEMU and firmware are outside the default installation directory.

### Test a build

```powershell
.\scripts\test-dvd.ps1
.\scripts\test-dvd.ps1 -Bios
rustc --edition 2021 --test tools/clr_host.rs -o build/clr-host.exe
.\build\clr-host.exe
```

The DVD tests use the published preview folder and matching local build receipt. Run them after packaging and before editing sources. The separate [real application harness](test-real-apps.ps1) expects local test fixtures. Its managed probes also need the .NET Framework compiler and .NET 8 SDK. The optional package parser tests in `tools/hk-tests` require separate Debian and Ubuntu hello fixtures (`hello-debian.deb`, `hello-ubuntu.deb` and `hello-gz.deb`). Those package binaries are excluded from this public snapshot. Check redistribution rights before sharing external binaries.

### Project layout

| Directory | Purpose |
| --- | --- |
| [src](src), [bios](bios), [boot-abi](boot-abi) | UEFI and legacy boot paths and the shared kernel handoff |
| [kernel](kernel) | Scheduling, memory, filesystems, drivers, desktop and compatibility code |
| [user](user), [offline](offline), [gc](gc) | Native programs, offline Linux utility and tracing collector |
| [scripts](scripts), [tools](tools) | Packaging, image generators, tests and diagnostics |

## Contributing

For a bug report, include the preview version, firmware mode, CPU and RAM allocation, steps to reproduce, expected result and actual result. For application issues include the architecture and program version. Remove credentials, private paths and personal data from logs before posting.

See [LICENSE](LICENSE) for the repository license, [third-party notices](LICENSES.md) for component provenance and [offline notices](offline/LICENSES.txt) for the utility dependencies.

## Support HKOS development

If you’d like to help me keep building HKOS, [sponsor me on GitHub](https://github.com/sponsors/MarcoPascalini), [make a donation](https://buy.stripe.com/8x214o2ojeJMfAj07X38400) or [explore the planned supporter tiers](#donation-tiers). Thank you for being part of this project.
