<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS Universal Compatibility — Master Execution Plan

**Baseline:** `master` commit `14125df` (`VERSION` = `0.1.16`)  
**Policy:** Clean-room Rust implementation only. No Wine, no Proton, no ReactOS, and no Linux kernel code reuse (`compatibility/CLEAN_ROOM_POLICY.md`).  
**Honesty Rule:** Implementation in source code or passing host unit tests never counts as runtime, application, game, or hardware verification. Every claim is gated by `compatibility/DEFINITION_OF_DONE.md`.

## 1. Architecture & Personality Overview

HashKineticOS (HKOS2) is an independent x86_64 Rust operating system kernel (`kernel/`) with:
- **UEFI + Legacy BIOS unified boot** (`src/`, `bios/`, `tools/mkbios/`) handing `BootInfo` v2 (`boot-abi/`) to a single kernel entry path.
- **Native HKFS2 storage** (`kernel/src/pure/hkfs2.rs`) with copy-on-write safety, snapshots (`hkfs2_snap.rs`), pools (`hkfs2_pool.rs`), and encryption (`hkcrypt.rs`).
- **Windows PE32+ (x86_64) personality** (`kernel/src/windows.rs`, `windows_exports.rs`, `win_crt.rs`, `win_user.rs`, `pure/pe.rs`, `pure/win32_gui.rs`, `pure/win_fmt.rs`): 649 exported Win32/NT/CRT/User32/GDI32/COM symbols at `14125df`, isolated per-process `AddressSpace`, handle table, fibers, TLS, and GDI/USER windowing.
- **Windows PE32 (x86 / WOW64) personality** (`kernel/src/windows32.rs`): restricted console-mode PE32 loader with 57 `stdcall` APIs in `APIS`, bounded x86 SEH registration-chain dispatch (`SehPending`), and `USER_CS32` compat execution.
- **Linux x86_64 & i386 compat32 personality** (`kernel/src/linux.rs`, `linux_net.rs`, `linux_proc.rs`, `linux_tty.rs`, `pure/linux_abi.rs`, `pure/elf32.rs`): 153+ syscall arms in `dispatch64`, initial 17-entry `dispatch32` translation table, `/proc` pseudo-filesystem, BSD/Linux sockets, PTY/TTY discipline, and `DrmCard` (dumb-buffer capability honestly reported as `0` until implemented).
- **Managed & Graphics Contract Layers** (`kernel/src/pure/dotnet_compat.rs`, `dx_compat.rs`, `gpu_compute.rs`, `wayland.rs`): clean-room ECMA-335 CLR header/BSJB/TFM parser and PAL contracts; Direct3D 8–12 / DXGI / Vulkan 1.3 / OpenGL 4.6 capability contracts and shader-cache hashing (no live 3D ICD or CoreCLR runtime shipped yet).
- **Driver ABI Contract Layers** (`kernel/src/pure/drv_wdm.rs`, `drv_linux_kpi.rs`, `kmod.rs`, `hw_fallback.rs`): clean-room WDM/KMDF and Linux KPI contract structures plus 14-class non-blocking hardware fallback registry (`hw_fallback.rs`). Foreign kernel-mode binaries are **not** executed in ring 0.

## 2. Workstreams & Lanes

| Workstream | Scope | Key Files (`14125df` baseline) | Current State |
| :--- | :--- | :--- | :--- |
| **WS-1: Inventory & Automation** | Automated symbol scanning, schema validation, ticket/graph/report generation, test runners | `compatibility/*.ps1`, `compatibility/inventory/*.json`, `compatibility/schemas/` | Active (`compat-inventory`) |
| **WS-2: Win64 PE32+ Runtime** | Alertable waits/APC (`AUD-041`), `OVERLAPPED` I/O & Win32 error mapping (`AUD-042`), `RaiseException`/VEH (`AUD-026`), DLL multithreaded lifecycle (`AUD-033`), FILETIME/sharing/heap/EDIT (`0.1.16` landed) | `kernel/src/windows.rs`, `win_crt.rs`, `win_user.rs`, `windows_exports.rs` | `0.1.16` partial; `0.1.17` in progress |
| **WS-3: Win32 PE32 / WOW64** | `TEB32` fields (`ClientId`, `PEB32`, `LastErrorValue`), expand `APIS` beyond 57 entries, GUI/WOW64 thunking | `kernel/src/windows32.rs` | `0.1.16` console subset; `0.1.17` in progress |
| **WS-4: Linux x86_64 / i386 / TTY** | Expand `dispatch32` beyond 17 syscalls (`AUD-012`), per-session controlling TTY (`AUD-051`), `MSG_PEEK` concurrency (`AUD-030`), DRM dumb buffers (`AUD-029`) | `kernel/src/linux.rs`, `linux_net.rs`, `linux_proc.rs`, `linux_tty.rs`, `console.rs` | `0.1.16` partial; `0.1.17` in progress |
| **WS-5: Universal Diagnostics & Packages** | Content-based format detector (`compat_diag.rs`), topological dependency resolver, `.deb`/`.msi`/`.hkpkg` unified pipeline | `kernel/src/pure/compat_mgr.rs`, `compat_diag.rs`, `hkpkg.rs`, `debpkg.rs`, `msi.rs` | `0.1.16` parsers/resolver; `compat_diag.rs` in progress |
| **WS-6: .NET / DirectX / Vulkan** | Port MIT `dotnet/runtime` PAL; integrate user-space Mesa/Lavapipe/DXVK/vkd3d-proton against native Vulkan 1.3 ICD | `kernel/src/pure/dotnet_compat.rs`, `dx_compat.rs`, `gpu_compute.rs` | Contracts only; runtime/ICD blocked |
| **WS-7: Drivers & Hardware** | User-mode driver host isolation, IOMMU DMA, VirtIO GPU hardening (`AUD-031`), physical NIC/Wi-Fi/GPU qualification | `kernel/src/pure/drv_wdm.rs`, `drv_linux_kpi.rs`, `hw_fallback.rs`, `drivers/` | QEMU VirtIO/e1000/xHCI tested; physical HW unverified |

## 3. Verification Gates (Summary)

1. **Host Unit Gate:** `cargo test --manifest-path kernel/Cargo.toml --locked --lib` (669 passed, 0 failed, 2 ignored at `14125df`).
2. **Host Kernel-Regression Gate:** `cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib -- --test-threads=1` (18 passed, 0 failed at `14125df`).
3. **Bare-Metal Compile Gate:** `cargo check --locked --target x86_64-unknown-none` in `kernel/` (exit 0 at `14125df`).
4. **Release Packaging Gate:** `scripts/package.ps1` + `mkiso.exe --uefi --verify` (verified `0.1.16` ISO, live USB, and BIOS images).
5. **QEMU & Real-World Compatibility Gate:** ABI fixtures, conformance tests, multi-app concurrent QEMU runs, and hardware-in-the-loop tests (see `compatibility/DEFINITION_OF_DONE.md`).
