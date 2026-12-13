# HashKineticOS Wave 4 Subticket Breakdown

This document decomposes the seven major `partial` and `open` runtime engineering tracks into concrete, dependency-ordered subtickets. All items below are unblocked software engineering tracks (none depend on unavailable physical hardware or proprietary vendor authorization).

---

## Track 1: Native Read/Write Filesystems (`M2-D`, `NEW-POOL-01`, `NEW-CRYPT-01`, `G07-B`)

| Subticket | Title | Dependencies | Scope & Done Criteria |
| :--- | :--- | :--- | :--- |
| `ST-FS-01` | HKFS2 crash-consistency & quota hardening | None | **[Wave 6 baseline `1618219`]** Expanded `kernel/src/pure/hkfs2.rs` fault-injection tests (power-loss replay + owner-charged quota invariants across overwrite/truncate, 57/57 `hkfs2` unit tests). |
| `ST-FS-02` | HKFS2 multi-device pools (`NEW-POOL-01`) | `ST-FS-01` | **[Wave 5 baseline `ba16a86`]** `kernel/src/pure/hkfs2_pool.rs` (`Single`/`Mirror`/`Stripe`, degraded read fallback, scrub/resilver, 5/5 unit tests); QEMU disk-discovery integration remains. |
| `ST-FS-03` | HKCrypt volume & file encryption (`NEW-CRYPT-01`, `G07-B`) | `ST-FS-01` | **[Wave 5 baseline `ba16a86`]** `kernel/src/pure/hkcrypt.rs` (HKDF-SHA256, Argon2id key wrap, 4 KiB sector AEAD, 5/5 unit tests); HKFS2 mount-path wiring & recovery escrow remain. |
| `ST-FS-04` | Native ext4 JBD2 production R/W | `ST-FS-01` | **[Wave 9 baseline `6d5706e`]** Pure `Jbd2Journal` (`begin`/`add_block`/`revoke_block`/`commit` with software CRC32C, idempotent `replay`) in `kernel/src/pure/foreign_journal.rs` (4/4 unit tests); extent/htree mutations & `e2fsck` interop remain. |
| `ST-FS-05` | Native NTFS `$LogFile` & `$Secure` R/W | `ST-FS-01` | **[Wave 9 baseline `6d5706e`]** Pure `NtfsLogFile` (dirty/hibernated refusal, LSN forward redo + reverse undo) and `NtfsSecureAcl` (explicit deny-before-allow, no MFT inference) in `kernel/src/pure/foreign_journal.rs` (4/4 unit tests); non-resident runlist & `chkdsk` interop remain. |
| `ST-FS-06` | Transactional snapshots & backup/restore | `ST-FS-02`, `ST-FS-03` | **[Wave 6 baseline `1618219`]** `kernel/src/pure/hkfs2_snap.rs` (`hkfs2::snap`: CoW `SnapshotStore`, rollback/prune/diff, CRC32 `BackupManifest`, 4/4 unit tests); live OS-upgrade wiring remains. |

---

## Track 2: Windows PE/NT/Win32 Compatibility (`G14-B`, `M2-A`, `WIN-06`, `M1-D3`, `M1-D4`)

| Subticket | Title | Dependencies | Scope & Done Criteria |
| :--- | :--- | :--- | :--- |
| `ST-WIN-01` | PE32/PE32+ loader & relocations | None | **[Wave 5 baseline `ba16a86`]** PE32+ TLS callbacks + static delay-import resolution in `kernel/src/windows.rs`; PE32/WoW64 thunk boundary remains. |
| `ST-WIN-02` | TEB/PEB, SEH & NT syscall table | `ST-WIN-01` | Populate Windows TEB/PEB (`GS:`/`FS:` base), structured/vectored exception handling (SEH/VEH), and core `ntdll` object/handle/sync syscalls. |
| `ST-WIN-03` | Registry hive & IPC/COM core (`WIN-06`) | `ST-WIN-02` | **[Wave 5 baseline `ba16a86`]** VFS-backed HKLM/HKCU `HKRG` hive persistence + COM init/GUID/CoTaskMem/CoCreateInstance in `kernel/src/windows.rs` (622 exports); full RPC/LPC and out-of-proc COM remain. |
| `ST-WIN-04` | Core Win32 `kernel32`/`advapi32` | `ST-WIN-02`, `ST-WIN-03` | **[Wave 6 baseline `1618219`]** Drive (`GetDriveType*`, `GetLogicalDriveStrings*`), temp file (`GetTempFileName*`), and fiber (`ConvertThreadToFiber*`, `CreateFiber*`, `DeleteFiber`, etc.) APIs in `kernel/src/windows.rs` (637 exports). |
| `ST-WIN-05` | Win32 GUI `user32`/`gdi32` bridge | `ST-WIN-04`, `ST-DESK-01` | Implement HWND message queues, window creation, GDI surface blitting, font rendering, and input dispatch to the HKOS compositor. |
| `ST-WIN-06` | Isolated prefixes, MSI/EXE & app catalog (`G14-B`, `M1-D3`) | `ST-WIN-04`, `ST-WIN-05` | **[Wave 9 baseline `6d5706e`]** Pure `WinPrefix`/`PrefixManager` path containment, `CompatProfile` DLL overrides, atomic `MsiPlan` commit/rollback, and `AppCatalogEntry` in `kernel/src/pure/win_prefix.rs` (4/4 unit tests); live MSI DB & 3+ Windows acceptance apps remain. |

---

## Track 3: Linux ELF, Syscalls & GUI Compatibility (`G13-B`, `G13-E`, `LIN-02`, `LIN-03`, `M2-A`)

| Subticket | Title | Dependencies | Scope & Done Criteria |
| :--- | :--- | :--- | :--- |
| `ST-LIN-01` | ELF64 dynamic linker & `musl`/`glibc` ABI (`G13-E`) | None | **[Wave 5 baseline `ba16a86`]** `timerfd` (`283`/`286`/`287`) & `signalfd` (`282`/`289`) in `kernel/src/linux_tty.rs` + `kernel/src/linux.rs`; full `vdso`/`glibc` dynamic binary coverage remains. |
| `ST-LIN-02` | ELF32 / i386 compat execution (`LIN-02`) | `ST-LIN-01` | **[Wave 7 baseline `a8dd869`]** Pure ELF32 (`EM_386`) parser + 32-bit `auxv`/16-byte-aligned stack builder in `kernel/src/pure/elf32.rs` (4/4 unit tests); `int 0x80`/compat-mode runtime dispatch remains. |
| `ST-LIN-03` | Pseudo-filesystems & device nodes | `ST-LIN-01` | **[Wave 7 `a8dd869`]** Read-only `/sys` + `/sys/class/drm/card0/dev`, `/proc/devices` (`226 drm`), `/proc/mounts` (`tmpfs /dev/shm`), and `/dev/dri/card0` (`DRM_IOCTL_GET_CAP`) in `kernel/src/linux_proc.rs` + `kernel/src/linux.rs`. |
| `ST-LIN-04` | Debian/Ubuntu `.deb` repo & isolated envs (`G13-B`) | `ST-LIN-01`, `ST-LIN-03` | **[Wave 8 baseline `e66e13f`]** Multi-arch (`Arch`, `MultiArch`) resolution helpers and per-app `SandboxPolicy` rootfs/script containment in `kernel/src/pure/hkpkg.rs` (12/12 unit tests); live Debian repo fetch/unpack remains. |
| `ST-LIN-05` | Wayland & X11 GUI bridge (`LIN-03`) | `ST-LIN-01`, `ST-DESK-01` | **[Wave 9 baseline `6d5706e`]** Pure Wayland server core (`WlShmPool`/`WlBuffer`/`WlSurface`/`XdgToplevel`/`WlSeat`) and rootless `X11WindowMap` bridge in `kernel/src/pure/wayland.rs` (5/5 unit tests); Unix-socket wire protocol & compositor surface backing remain. |

---

## Track 4: CoreCLR & .NET Runtime (`G12-B`, `G12-C`, `M1-D5`, `M2-A`)

| Subticket | Title | Dependencies | Scope & Done Criteria |
| :--- | :--- | :--- | :--- |
| `ST-NET-01` | CoreCLR PAL on HKOS | `ST-LIN-01` | **[Wave 8 baseline `e66e13f`]** Pure `PalVmManager` (reserve/commit/decommit/release, strict `W^X` JIT transitions) and sandboxed `PInvokeResolver` in `kernel/src/pure/dotnet_compat.rs` (8/8 unit tests); live CoreCLR PAL binary wiring remains. |
| `ST-NET-02` | RyuJIT, GC & CoreCLR host | `ST-NET-01` | **[Wave 8 baseline `e66e13f`]** Pure `GcSafepointCoordinator` (cooperative/preemptive transitions, STW safepoint suspend/resume, timeout abort) in `kernel/src/pure/dotnet_compat.rs` (8/8 unit tests); `corerun`/RyuJIT runtime bring-up remains. |
| `ST-NET-03` | .NET BCL & CLI smoke suite | `ST-NET-02` | **[Wave 10 baseline `1911266`]** Pure `TargetFrameworkKind` (`Net8`/`Net9`/`Net48`), `BclCapabilityProbe`, and `DotnetCliPlan` (`Build`/`Test`/`Run`/`Publish` validation & `to_argv`) in `kernel/src/pure/dotnet_compat.rs` (12/12 unit tests); live QEMU `dotnet` CLI qualification remains. |
| `ST-NET-04` | .NET desktop/Windows compat | `ST-NET-03`, `ST-WIN-05` | **[Wave 10 baseline `1911266`]** Pure `DesktopUiFramework` (`WinForms`/`Wpf`), `select_runtime_for_tfm` routing, and `ManagedWindowMap` (HWND binding, integer DPI scaling, message dispatch, deterministic close cleanup) in `kernel/src/pure/dotnet_compat.rs` (12/12 unit tests); live WinForms/WPF runtime wiring remains. |

---

## Track 5: DirectX 9–12, Vulkan & OpenGL (`G19-G`, `GAME-02`, `GAME-03`, `G09-C`)

| Subticket | Title | Dependencies | Scope & Done Criteria |
| :--- | :--- | :--- | :--- |
| `ST-GFX-01` | DRM/KMS & software rasterizer baseline | `ST-LIN-03` | **[Wave 7 baseline `a8dd869`]** Pure GEM/DRM dumb buffer manager (`GemHandle`, `DumbBuffer`, `DrmDevice` with `create_dumb`/`map_dumb`/`add_fb`/`page_flip`/`destroy_dumb`, checked overflow & per-client quotas) in `kernel/src/pure/gpu.rs` (7/7 unit tests); Mesa `llvmpipe`/`lavapipe` ICD bring-up remains. |
| `ST-GFX-02` | Vulkan WSI & compositor swapchain | `ST-GFX-01`, `ST-DESK-01` | **[Wave 7 baseline `a8dd869`]** Pure Vulkan WSI swapchain state machine (`SurfaceId`, `PresentMode::{Fifo,Mailbox,Immediate}`, `DamageRect`, `WsiSwapchain` acquire/present/vsync/out-of-date/recreate) in `kernel/src/pure/wsi.rs` (4/4 unit tests); compositor shared-memory backing remains. |
| `ST-GFX-03` | DXVK (Direct3D 9/10/11 -> Vulkan) | `ST-GFX-02`, `ST-WIN-05` | **[Wave 8 baseline `e66e13f`]** Pure D3D11/12 `ShaderLruCache` and translation state in `kernel/src/pure/dx_compat.rs` (9/9 unit tests); DXVK DLL integration on `lavapipe` remains. |
| `ST-GFX-04` | vkd3d-proton (Direct3D 12 -> Vulkan) | `ST-GFX-02`, `ST-WIN-05` | **[Wave 8 baseline `e66e13f`]** Pure `DescriptorHeap`, `RootSignature`, and `DxCommandList` lifecycle/validation in `kernel/src/pure/dx_compat.rs` (9/9 unit tests); vkd3d-proton runtime bring-up remains. |
| `ST-GFX-05` | Low-latency game input/audio & runtime (`GAME-02`, `GAME-03`) | `ST-GFX-03`, `ST-DESK-01` | **[Wave 8 baseline `e66e13f`]** Integer `GamepadState` (XInput/evdev normalization), `AudioRingBuffer`, and `FramePacingTelemetry` (1% low FPS) in `kernel/src/pure/dx_compat.rs` (9/9 unit tests); live device/audio backend wiring remains. |

---

## Track 6: Native Windows & Linux Driver Compatibility (`DRV-07`, `DRV-08`, `G05-L`, `G05-N`, `M3-B`)

| Subticket | Title | Dependencies | Scope & Done Criteria |
| :--- | :--- | :--- | :--- |
| `ST-DRV-01` | Driver broker & isolation boundary | None | **[Wave 6 baseline `1618219`]** Capability-scoped PCI/MMIO/DMA/IRQ grant checks + fault-containment/quarantine in `kernel/src/pure/kmod.rs` (`DriverBroker`, 5/5 unit tests); runtime IOMMU enforcement remains. |
| `ST-DRV-02` | Linux kernel driver KPI shim (`DRV-07`, `M3-B`) | `ST-DRV-01` | **[Wave 6 baseline `1618219`]** `kernel/src/pure/drv_linux_kpi.rs` (`PciDeviceId`, `PciDriver`, `DmaCoherentRegion`, `IrqHandler`, `WorkQueue`, `KpiRegistry` bind/unbind/teardown); QEMU virtio/e1000e wiring remains. |
| `ST-DRV-03` | NT/WDM/KMDF driver shim (`DRV-08`, `G05-L`, `G05-N`) | `ST-DRV-01` | **[Wave 6 baseline `1618219`]** `kernel/src/pure/drv_wdm.rs` (`DriverObject`, `DeviceObject`, `IrpMajor`/`Irp`/`IoStatusBlock`, `WdfDeviceConfig`, `WdmRegistry` IRP dispatch & teardown); QEMU sample driver wiring remains. |
| `ST-DRV-04` | Multi-track driver arbitration | `ST-DRV-02`, `ST-DRV-03` | **[Wave 6 baseline `1618219`]** Deterministic `DriverTrack` (`NativeRust` > `LinuxKpi` > `WdmKmdf`) arbitration in `kernel/src/pure/kmod.rs`; live PCI hotplug teardown remains. |

---

## Track 7: Desktop Integration & Daily Applications (`UI-06`, `UI-07`, `M1-C5`, `G18-A`, `G26-A`, `PKG-03`)

| Subticket | Title | Dependencies | Scope & Done Criteria |
| :--- | :--- | :--- | :--- |
| `ST-DESK-01` | Kinetic Glass compositor & surface protocol | None | **[Wave 7 baseline `a8dd869`]** `REDUCED_MOTION` deterministic zero-duration & instant-snap helpers in `kernel/src/pure/kinetic_fx.rs` (4/4 unit tests); shared-memory client surfaces remain. |
| `ST-DESK-02` | Daily productivity suite (`UI-07`, `M1-C5`) | `ST-DESK-01` | **[Wave 10 baseline `1911266`]** Pure UTF-8 `TextDocument` (bounded undo/redo, search/replace), fixed-point 10^6 `CalcEngine`, and bounds-checked PNG/BMP/WAV/PDF `MediaProbe` in `kernel/src/pure/daily_apps.rs` (3/3 unit tests); desktop UI integration remains. |
| `ST-DESK-03` | Web browser integration (`UI-06`, `G16-C`) | `ST-DESK-01`, `ST-LIN-05` | **[Wave 10 baseline `1911266`]** Pure `Origin`/`TabSandboxCaps`/`TabProcess` site-isolation & HTTPS/mixed-content enforcement and `BrowserBroker` origin-scoped permissions & download filename sanitization in `kernel/src/pure/browser_sandbox.rs` (4/4 unit tests); browser engine packaging remains. |
| `ST-DESK-04` | Accessibility, localization & sound identity (`G26-A`, `G16-A`) | `ST-DESK-01` | **[Wave 7 baseline `a8dd869`]** Complete `pure/sound.rs` event catalog (`Event::WindowSnap` + alias resolver, 3/3 tests) and `pure/theme.rs` WCAG AA/AAA contrast helpers & `FocusTokens` (4/4 tests); screen-reader & IME remain. |
| `ST-DESK-05` | Universal installer & Add/Remove Programs (`PKG-03`, `G16-B`) | `ST-LIN-04`, `ST-WIN-06`, `ST-DESK-01` | **[Wave 8 baseline `e66e13f`]** Universal `PackageFormat::{Hk, Deb, Msi, Exe}`, hash-bound `InstallReview`, and atomic `RollbackRecord` in `kernel/src/pure/hkpkg.rs` (12/12 unit tests); desktop UI integration remains. |
