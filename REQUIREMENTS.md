<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# Requirements and dependency order

The authoritative requirements are [HKOS_CODEX_MASTER_PLAN.md](HKOS_CODEX_MASTER_PLAN.md), [HKOS_TECHNICAL_ARCHITECTURE.md](HKOS_TECHNICAL_ARCHITECTURE.md), and [HKOS_Master_Specification.md](HKOS_Master_Specification.md). `M1-01` precedes `M1-02`; `M1-02` precedes `M1-03`; subsequent gates follow the dependency lanes in [HKOS2_Prioritized_AI_Backlog.json](HKOS2_Prioritized_AI_Backlog.json). Research gates `R01–R10` are independent of milestone 1 and are not release prerequisites.

For machine-readable qualification and per-ticket mappings, see [requirements-matrix.json](requirements-matrix.json), [docs/TICKET_STATUS.json](docs/TICKET_STATUS.json), and [STATUS.md](STATUS.md).

| ID | Requirement | Status | Observed Evidence & Current Scope |
|---|---|---|---|
| `M1-01-BOOT` | UEFI & Legacy BIOS boot (`BootInfo v2`) | Partial (QEMU pass; physical PC pending) | `test-boot.ps1`, `test-bios.ps1`, `test-matrix.ps1` (12/12 UEFI + BIOS q35/pc), `test-live-usb.ps1` |
| `M1-01-SERIAL` | Serial output, boot log & panic diagnostics | Partial (QEMU pass; physical PC pending) | `test-boot.ps1`, `test-kernel-fault.ps1`, `test-page-fault.ps1`, `test-kernel-panic.ps1`, `test-panic.ps1`, `test-fault.ps1` |
| `M1-01-PLATFORM` | ACPI/AML, framebuffer, initramfs, HPET/APIC, SMP, PCI/MSI | Partial (QEMU pass; physical PC pending) | `test-boot.ps1` (`HKOS_INITRAMFS_OK`, `HKOS_AML_OK`, `HKOS_LAPIC_OK`, `HKOS_IOAPIC_OK`, `HKOS_SMP_OK`, `HKOS_PCI_RES_OK`, `HKOS_SCI_OK`, `boot-nohpet`), `test-double-fault.ps1`, `test-bad-boot-info.ps1` |
| `M1-01-PREVIEW` | Reproducible build, test dashboard & VM preview | Partial (Windows build/preview pass; Git baseline pending owner review) | `scripts/build-evidence.ps1` (`debug` & `release`), `scripts/package.ps1`, `scripts/test-package.ps1`, `scripts/test-dashboard-selftest.ps1` (3/3) |
| `M1-02` | Kernel execution, scheduling, IPC, signals & isolation | Partial (QEMU/host pass; mixed-ABI & physical pending) | `test-userspace.ps1`, `test-m102.ps1`, `test-safety.ps1`, `tools/kernel-regressions` (16/16), `test-boot.ps1` (`HKOS_LINUX_FSTAT_OK`, `HKOS_CORE_ARCH_OK`) |
| `M1-03` | Physical/virtual memory, CoW, page cache, swap, NUMA & GC | Partial (QEMU/host pass; real low-memory OOM/physical pending) | `kernel --lib`, `gc` tests, `test-userspace.ps1` (`memtest`, `forktest`, `m103`, `gctest`), `test-storage.ps1` (disk swap), `test-m102.ps1` (NUMA) |
| `M1-04` | Storage safety, HKFS2 persistence & read-only foreign FS | Partial (QEMU/host pass; native foreign writes gated/experimental) | `test-storage.ps1`, `test-nvme.ps1`, `test-usb.ps1`, `tools/diskguard`, `ext4/` (`test-native-ext4*.ps1`), `pure/ntfs_*.rs` |
| `M1-05` | Device & driver framework (AHCI, NVMe, xHCI, VirtIO, NICs) | Partial (QEMU pass; physical hardware & IOMMU pending) | `test-boot.ps1`, `test-nvme.ps1`, `test-usb.ps1`, `test-nics.ps1`, `docs/patch-065-qualification.md` |
| `M1-06` | Networking (IPv4/IPv6, TCP/UDP, DHCP, DNS, TLS/HTTPS) | Partial (QEMU pass; physical NICs/Wi-Fi/Bluetooth pending) | `test-network.ps1`, `test-tcp.ps1`, `test-https.ps1`, `test-nics.ps1`, `test-network-tools.ps1` |
| `M1-07` | Security foundations (CSPRNG, Argon2id, Ed25519, W^X, quotas, audit) | Partial (QEMU/host pass; Secure Boot, TPM & disk encryption open) | `test-security.ps1`, `test-quota.ps1`, `tools/kernel-regressions`, `SECURITY.md` |
| `M1-08` | System services, recovery, packages (`hk` / Debian 12) & updates | Partial (QEMU/host slice pass; A/B loader slot & non-Debian repos open) | `pure/update.rs`, `pure/hkpkg.rs`, `pure/debpkg.rs`, `user/src/bin/hk.rs`, `ui/programs.rs` |
| `M1-09`–`M1-10` | Kinetic Glass desktop shell, Explorer, Task Manager, Terminal | Partial (QEMU interactive/screenshot pass; user-mode compositor open) | `test-boot.ps1` (`1280x800` screenshot), `pure/workspaces.rs`, `pure/taskmgr.rs`, `ui/desktop.rs` |
| `M1-11` | Installer, live USB & distribution | Partial (QEMU live USB & pure installer tests pass; physical install pending) | `test-live-usb.ps1`, `scripts/test-package.ps1`, `pure/installer.rs`, `HARDWARE-TEST.md` |
| `M1-12` | Native application runtime (`hkos_rt`, shell, toolchain) | Partial (native binaries & shell verified in QEMU; full SDK open) | `test-userspace.ps1`, `user/src/lib.rs`, `user/src/bin/sh.rs` |
| `M1-13` | Linux ELF64/ELF32 compatibility layer | Partial (selected static/musl/glibc fixtures in QEMU; full app matrix open) | `kernel/src/linux.rs`, `pure/linux_abi.rs`, `scripts/test-compatibility-windows.ps1`, `COMPATIBILITY.md` |
| `M1-14` | Windows PE32/PE32+ compatibility layer | Partial (early PE/CRT/TEB probes; full Win32/COM/DirectX/.NET open) | `kernel/src/windows.rs`, `windows32.rs`, `win_crt.rs`, `win_user.rs`, `scripts/test-compatibility-windows.ps1` |
| `M1-15`–`M1-25` | macOS compat, bundled apps, AI, HAPE/HGAE, compute mesh, mobile, QPU | Not implemented / Early scaffolding | Tracked in Lanes 10, 13, 14 of [HKOS2_Prioritized_AI_Backlog.json](HKOS2_Prioritized_AI_Backlog.json) |
| `M1-26` | Public release hardening, SBOM, license audit & final qualification | Partial (`LICENSES.md` & packaging checks started; full gate open) | `scripts/package.ps1`, `scripts/verify-release.ps1`, `LICENSES.md` |
| `R01`–`R10` | Milestone 2 research gates (independent of M1) | Not implemented (R&D) | Tracked in Lane 15 (`286`–`299`); does not block M1 |
