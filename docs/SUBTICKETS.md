# HashKineticOS Wave 4 Subticket Breakdown

This document decomposes the seven major `partial` and `open` runtime engineering tracks into concrete, dependency-ordered subtickets. All items below are unblocked software engineering tracks (none depend on unavailable physical hardware or proprietary vendor authorization).

---

## Track 1: Native Read/Write Filesystems (`M2-D`, `NEW-POOL-01`, `NEW-CRYPT-01`, `G07-B`)

| Subticket | Title | Dependencies | Scope & Done Criteria |
| :--- | :--- | :--- | :--- |
| `ST-FS-01` | HKFS2 crash-consistency & quota hardening | None | **[Wave 6 baseline `1618219`]** Expanded `kernel/src/pure/hkfs2.rs` fault-injection tests (power-loss replay + owner-charged quota invariants across overwrite/truncate, 57/57 `hkfs2` unit tests). |
| `ST-FS-02` | HKFS2 multi-device pools (`NEW-POOL-01`) | `ST-FS-01` | **[Wave 5 baseline `ba16a86`]** `kernel/src/pure/hkfs2_pool.rs` (`Single`/`Mirror`/`Stripe`, degraded read fallback, scrub/resilver, 5/5 unit tests); QEMU disk-discovery integration remains. |
| `ST-FS-03` | HKCrypt volume & file encryption (`NEW-CRYPT-01`, `G07-B`) | `ST-FS-01` | **[Wave 5 baseline `ba16a86`]** `kernel/src/pure/hkcrypt.rs` (HKDF-SHA256, Argon2id key wrap, 4 KiB sector AEAD, 5/5 unit tests); HKFS2 mount-path wiring & recovery escrow remain. |
| `ST-FS-04` | Native ext4 JBD2 production R/W | `ST-FS-01` | Complete extent allocation, directory htree/linear mutations, and full JBD2 transaction commit/replay in `alloc`/`core` with Linux `e2fsck` interoperability tests. |
| `ST-FS-05` | Native NTFS `$LogFile` & `$Secure` R/W | `ST-FS-01` | Implement native `$LogFile` redo/undo logging, `$Secure` ACL authorization, non-resident runlist allocation, and Windows `chkdsk` interoperability verification. |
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
| `ST-WIN-06` | Isolated prefixes, MSI/EXE & app catalog (`G14-B`, `M1-D3`) | `ST-WIN-04`, `ST-WIN-05` | Implement per-app sandboxed prefixes, MSI database installer, compatibility manager (`M1-D4`), and 3+ version-pinned Windows acceptance apps. |

---

## Track 3: Linux ELF, Syscalls & GUI Compatibility (`G13-B`, `G13-E`, `LIN-02`, `LIN-03`, `M2-A`)

| Subticket | Title | Dependencies | Scope & Done Criteria |
| :--- | :--- | :--- | :--- |
| `ST-LIN-01` | ELF64 dynamic linker & `musl`/`glibc` ABI (`G13-E`) | None | **[Wave 5 baseline `ba16a86`]** `timerfd` (`283`/`286`/`287`) & `signalfd` (`282`/`289`) in `kernel/src/linux_tty.rs` + `kernel/src/linux.rs`; full `vdso`/`glibc` dynamic binary coverage remains. |
| `ST-LIN-02` | ELF32 / i386 compat execution (`LIN-02`) | `ST-LIN-01` | Implement 32-bit compatibility segment/syscall entry, 32-bit `auxv`/stack layout, and `int 0x80`/`sysenter` dispatch. |
| `ST-LIN-03` | Pseudo-filesystems & device nodes | `ST-LIN-01` | **[Wave 5 baseline `ba16a86`]** Read-only `/sys` virtual sysfs tree (`cpu/{online,possible,present}`, `kernel/osrelease`, `class/net/{lo,eth0}`) in `kernel/src/linux_proc.rs` + `kernel/src/linux.rs`; `/dev/shm` & `/dev/drm` remain. |
| `ST-LIN-04` | Debian/Ubuntu `.deb` repo & isolated envs (`G13-B`) | `ST-LIN-01`, `ST-LIN-03` | Extend `kernel/src/pure/hkpkg.rs` for signed `Release`/`Packages` metadata, multi-arch dependency resolution, and sandboxed per-app rootfs/scripts. |
| `ST-LIN-05` | Wayland & X11 GUI bridge (`LIN-03`) | `ST-LIN-01`, `ST-DESK-01` | Implement Wayland protocol server (`wl_compositor`, `xdg_shell`, `wl_shm`, `wl_seat`) and XWayland/rootless X11 bridge on the HKOS compositor. |

---

## Track 4: CoreCLR & .NET Runtime (`G12-B`, `G12-C`, `M1-D5`, `M2-A`)

| Subticket | Title | Dependencies | Scope & Done Criteria |
| :--- | :--- | :--- | :--- |
| `ST-NET-01` | CoreCLR PAL on HKOS | `ST-LIN-01` | Port or run CoreCLR Platform Abstraction Layer (virtual memory reserve/commit, RWX/W^X JIT pages, POSIX signals, threading, `dlopen`). |
| `ST-NET-02` | RyuJIT, GC & CoreCLR host | `ST-NET-01` | Bring up `corerun`/`dotnet` host, RyuJIT x86-64 codegen, workstation/server GC safepoints, and exception unwinding. |
| `ST-NET-03` | .NET BCL & CLI smoke suite | `ST-NET-02` | Qualify `System.Private.CoreLib`, file/network/crypto BCL, and `dotnet build`/`dotnet test` in QEMU. |
| `ST-NET-04` | .NET desktop/Windows compat | `ST-NET-03`, `ST-WIN-05` | Enable .NET Framework / WinForms / WPF apps over the Win32 `user32`/`gdi32` and DirectX translation layers. |

---

## Track 5: DirectX 9–12, Vulkan & OpenGL (`G19-G`, `GAME-02`, `GAME-03`, `G09-C`)

| Subticket | Title | Dependencies | Scope & Done Criteria |
| :--- | :--- | :--- | :--- |
| `ST-GFX-01` | DRM/KMS & software rasterizer baseline | `ST-LIN-03` | Expose GEM/DRM dumb buffers and bring up Mesa `llvmpipe`/`lavapipe` software OpenGL & Vulkan ICDs for deterministic QEMU qualification. |
| `ST-GFX-02` | Vulkan WSI & compositor swapchain | `ST-GFX-01`, `ST-DESK-01` | Implement `VK_KHR_surface`/`VK_KHR_swapchain` backed by HKOS compositor surfaces with vsync and damage tracking. |
| `ST-GFX-03` | DXVK (Direct3D 9/10/11 -> Vulkan) | `ST-GFX-02`, `ST-WIN-05` | Integrate DXVK DLLs into Windows prefixes; pass D3D9/10/11 triangle, shader, and render-target conformance tests on `lavapipe`. |
| `ST-GFX-04` | vkd3d-proton (Direct3D 12 -> Vulkan) | `ST-GFX-02`, `ST-WIN-05` | Integrate vkd3d-proton for D3D12 command lists, root signatures, and descriptor heaps; verify on `lavapipe`. |
| `ST-GFX-05` | Low-latency game input/audio & runtime (`GAME-02`, `GAME-03`) | `ST-GFX-03`, `ST-DESK-01` | Wire XInput/DirectInput/evdev controller mapping, low-latency audio ring buffers, and frame-pacing telemetry. |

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
| `ST-DESK-01` | Kinetic Glass compositor & surface protocol | None | Finalize multi-window damage-tracked compositor, `pure/glass.rs` blur, `pure/kinetic_fx.rs` motion with `REDUCED_MOTION`, and shared-memory client surfaces. |
| `ST-DESK-02` | Daily productivity suite (`UI-07`, `M1-C5`) | `ST-DESK-01` | Deliver integrated text editor, file manager, PDF/image viewer, archive tool, calculator, and media player using `ui/text.rs` and `pure/theme.rs`. |
| `ST-DESK-03` | Web browser integration (`UI-06`, `G16-C`) | `ST-DESK-01`, `ST-LIN-05` | Package and sandbox an open-source browser engine (e.g., Firefox/Gecko or Servo/Ladybird) with TLS, audio, and clipboard integration. |
| `ST-DESK-04` | Accessibility, localization & sound identity (`G26-A`, `G16-A`) | `ST-DESK-01` | Add screen-reader/high-contrast/keyboard-only navigation, UTF-8/IME localization, and complete `pure/sound.rs` event motifs. |
| `ST-DESK-05` | Universal installer & Add/Remove Programs (`PKG-03`, `G16-B`) | `ST-LIN-04`, `ST-WIN-06`, `ST-DESK-01` | Unify `.hk`, `.deb`, and Windows `.msi`/`.exe` installation in the read-only-reviewed Add/Remove Programs UI with signed updates and rollback. |
