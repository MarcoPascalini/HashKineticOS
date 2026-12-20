<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS (HKOS)

**One desktop for HKOS, Windows and Linux applications.**

HashKineticOS is a free, open-source x86-64 operating system built in Rust. It boots its own kernel and runs native HKOS applications alongside selected Windows and Linux programs.

**Preview 0.1.40** · [Try it in a VM](#try-it-in-a-virtual-machine) · [See the desktop](#desktop-tour) · [Check compatibility](#compatibility) · [Support development](#become-a-founding-supporter)

[![HKOS desktop with the Start menu open, a centered dock and quick controls on the right](docs/hkos-ui/reports/ui/wave2/hkux/screenshots/menu.png)](docs/hkos-ui/reports/ui/wave2/hkux/screenshots/menu.png)

**Try it in a few minutes.** Boot the live ISO in a disposable virtual machine, press **Ctrl+Esc** to open Start and launch Terminal. Type `/bin/offline help` to explore the tools available without a network connection.

> Physical hardware support is experimental. Keep important disks disconnected while testing.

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

**Help shape the next preview.** Star [HashKineticOS on GitHub](https://github.com/MarcoPascalini/HashKineticOS), [report an app you tried](https://github.com/MarcoPascalini/HashKineticOS/issues) or [fund the next round of testing](https://buy.stripe.com/8x214o2ojeJMfAj07X38400). A useful report includes the app version, what you tried and what happened.

## Become a Founding Supporter

**Imagine opening HKOS years from now and seeing your name among the people who helped make it possible.**

I’m building HashKineticOS independently, one line of code at a time. My dream is to create a free operating system where people can use their Windows and Linux applications together on one desktop.

I’m also undergoing daily dialysis, waiting for a kidney transplant, facing multiple surgeries and supporting my family. Every contribution gives me more time to work on HKOS, test applications and bring more hardware to life.

**HKOS will always remain free and open source.** Everyone gets the same access to drivers, application compatibility, security updates, performance improvements and accessibility features.

[❤️ Support HKOS on Stripe](https://buy.stripe.com/8x214o2ojeJMfAj07X38400) · [Other ways to contribute](#ways-to-support-hkos)

### Donation tiers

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

- **Stripe:** [![Support HKOS](https://img.shields.io/badge/Support%20HKOS-Stripe-635BFF?style=for-the-badge&logo=stripe&logoColor=white)](https://buy.stripe.com/8x214o2ojeJMfAj07X38400)
- **Bitcoin (BTC):** [bc1qervn7xvnqsjrspy4m06jlad4626vckd4n3wcl5]
- **Ethereum (ETH):** [0x1dC84D4A032B68055f8f9015807AEbb56ffD6Ee5]
- **Ripple (XRP):** [rDbXhU7ufLun8UB6dT1uzu6dpe3txEAJ2k]
- **Youtube Channel:** (https://youtube.com/@quantum-alchemy)
- **LinkedIn:** (https://www.linkedin.com/in/pascalini/)

For any software/mobile or development work in general mail me at marco@pascalini.com .
Thank you for supporting the future of independent computing!

## Try it in a virtual machine

1. Check [GitHub Releases](https://github.com/MarcoPascalini/HashKineticOS/releases) for the live ISO. If no binary is available, follow the build instructions below. Extract the ISO if it came in a ZIP.
2. Create an x86-64 VM with two virtual CPUs and 1 GiB RAM. Leave its hard disk disconnected. Attach `HashKineticOS-0.1.40-live.iso` as a virtual DVD.
3. Choose legacy BIOS or UEFI with Secure Boot disabled in the VM. Boot from the DVD.
4. Open Terminal and type `help`. Try the offline commands below. Treat the live session as temporary.

The local 0.1.40 preview ISO is 211,900,416 bytes. Its SHA-256 is `7b10cdbaa873f421076fecd5e69f1fbcce8f984e7cd9b2ca50115370b8a72296`. Check the sidecar checksum for the specific image you download. Local rebuilds can differ.

```powershell
Get-FileHash .\HashKineticOS-0.1.40-live.iso -Algorithm SHA256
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

This table separates tested examples from broader compatibility goals. The application tests use separate fixtures. Third-party applications such as WinRAR are not bundled with the live ISO.

| Area | Working examples and current limits |
| --- | --- |
| Desktop | Start menu, taskbar, file browser, terminal, multiple windows and desktop icons. Try Ctrl+Esc, Alt+Tab, Alt+F4 and Windows key + arrow keys. |
| Windows | Selected x64 PE programs and Win32 menus. Guest tests exercised RAR archive creation, UnRAR extraction, WinRAR extraction and installer launch and cancellation. Arbitrary installers and applications remain unverified. |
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

The package script builds user programs, the kernel and bootloaders, then stages and checks the preview under `dist/preview-0.1.40/`. The directory name follows [VERSION](VERSION). It contains the optical ISO, SHA-256 sidecar, raw BIOS and UEFI USB images, boot files, launcher, build identity and checksum manifest. Generated images belong in release assets.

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

If you’d like to help me keep building HKOS, [make a donation](https://buy.stripe.com/8x214o2ojeJMfAj07X38400) or [explore the planned supporter tiers](#donation-tiers). Thank you for being part of this project.
