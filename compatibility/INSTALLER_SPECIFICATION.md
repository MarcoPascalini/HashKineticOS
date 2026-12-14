<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS Installer & Universal Package Detection Specification

**Source Authority:** `kernel/src/pure/installer.rs`, `kernel/src/pure/installer_ui.rs`, `kernel/src/fs/persist.rs`, `kernel/src/pure/fat32w.rs`, `kernel/src/pure/compat_mgr.rs`, `kernel/src/pure/compat_diag.rs`  
**Baseline:** `master` `14125df` (`VERSION` = `0.1.16`)

## 1. OS Disk Installer (`kernel/src/pure/installer.rs`)

### 1.1 Partition & Size Constants (`14125df`)
- `SECTOR = 512`, `ALIGN = 2048` (1 MiB), `FIRST_USABLE = 34`
- `BIOS_BOOT_SECTORS = 32 MiB` (`65536` sectors)
- `MIN_ESP = 100 MiB` (`204800` sectors), `DEFAULT_ESP = 512 MiB` (`1048576` sectors)
- `MIN_ROOT = 64 MiB` (`131072` sectors)
- `BOOT_AUTOFORMAT_MAX_SECTORS = 524_288` (`256 MiB`, `kernel/src/fs/persist.rs`) — prevents automatic boot-time formatting of large blank VirtualBox/bare-metal disks.

### 1.2 Data-Loss Prevention & Atomic Publication Rules
1. **Blankness Verification:** Automatic formatting requires a complete successful zero-byte scan of the bounded target region at review and again before writing; headers alone never establish blankness.
2. **Existing OS Preservation (`ExistingOsKind::{Windows, Linux, Hkos}`):** `detect_existing_os_partitions` and `guard_dual_boot_preservation` protect Windows (`WINDOWS_BASIC_DATA_GUID`, `WINDOWS_MSR_GUID`, `WINDOWS_RECOVERY_GUID`), Linux (`LINUX_FS_GUID`, `LINUX_ROOT_X86_64_GUID`), and existing HKOS partitions.
3. **Strong Wipe Binding (`WipeBinding`):** Non-blank wipes require explicit user confirmation bound to `DiskIdentity` (device-reported serial, model, sector count) and `disk_header_digest`.
4. **GPT Atomic Publication:** Partition contents are written only inside new partitions; GPT is published backup-first, primary-header-last with disk flushes, preserving kept partitions' GUIDs and attributes.
5. **Resume Safety:** Resume is permitted only via the LBA-33 intent marker with zeros outside new partitions (`installer::execute`).
6. **ESP Naming & Shared-ESP Rule:** Live ESP is named `"HKOS EFI System"`; installed ESP is named `"EFI System Partition"` so it is not mistaken for live media. Shared-ESP installs only add `\EFI\HKOS` via `pure/fat32w.rs` (refusing dirty/foreign state). Legacy BIOS installs write stage 1 into the protective MBR only when the MBR code area is empty, preserving GRUB or existing boot code.
7. **Post-Install Pipeline (`FirstBootPipeline`):** 6 ordered `FirstBootStage` steps with critical abort vs non-critical continuation and `SkippedOffline` when offline.

## 2. Universal Application & Package Installer Format Detection

### 2.1 Format Detection (`pure/compat_mgr.rs` & `pure/compat_diag.rs`)
Content-based magic-byte and header inspection (never trusting filename extensions alone):
- **Windows Executables:** `PE32` (`0x14c`), `PE32Plus` (`0x8664`), `PE_CLR` (`IMAGE_COR20_HEADER` data directory 14 non-zero), DOS `MZ` (`parse_mz_header`).
- **Windows Installers & Archives:** `MSI_OLE2` (`D0 CF 11 E0 A1 B1 1A E1`, `pure/msi.rs`), `MSIX_ZIP` (`PK\x03\x04` with AppxManifest/MSIX markers), `CAB` (`MSCF`).
- **Linux Executables & Packages:** `ELF64` (`EI_CLASS=2`, `EM_X86_64=62`), `ELF32` (`EI_CLASS=1`, `EM_386=3`), `ELFX32` (`EI_CLASS=1`, `EM_X86_64=62`), `DEB_AR` (`!<arch>\n`, `pure/debpkg.rs` + `pure/hkpkg.rs`), `RPM` (`ED AB EE DB`), `AppImage` (ELF + `AI\x02` ISO9660/SquashFS offset).
- **Scripts:** `ShebangScript` (`#!`), `BatchScript` (`@echo off` / CRLF `.bat`/`.cmd` heuristics).

### 2.2 Sandboxed Package Execution (`PackageScriptRunner::execute`)
- Enforces `SandboxPolicy` containment, explicit user script-warning acknowledgement, bounded step count, and reverse-order rollback on failure (`kernel/src/pure/hkpkg.rs`).
- Add/Remove Programs runs fixed read-only `hk` with bounded private output in a background task, keeping package privileges out of the desktop UI.
