# HKOS DirectX, Vulkan/OpenGL & .NET Upstream Evaluation (Lane 13)

> **Architecture rule**: HKOS strictly prohibits Wine, Proton, or Linux kernel substitution. All evaluations below assess clean-room or permissible upstream components that can run on native HKOS kernels/drivers without Wine/Proton.

## 1. Component-by-Component Upstream Evaluation

| Component | Upstream Role | License | No-Wine Compliant? | Exact HKOS Blockers |
| :--- | :--- | :--- | :--- | :--- |
| **DXVK** (`doitsujin/dxvk`) | D3D8/9/10/11 -> Vulkan translation | zlib/libpng (permissive) | **Conditional** — C++ source is standalone, *not* Wine-licensed, but its Windows DLL builds expect Win32/DXGI/COM host surfaces. Can be compiled against HKOS's native Win32/Vulkan personality without Wine. | Requires (1) native HKOS Vulkan 1.3 ICD & loader (`DRV-01`, `G09-C`), (2) Win32 GUI/DXGI swapchain & COM (`WIN-06`), (3) C++20 user-space runtime + threading. |
| **vkd3d-proton** (`HansKristian-Work/vkd3d-proton`) | D3D12 -> Vulkan 1.3 translation | LGPL-2.1 | **Conditional** — LGPL-2.1 permits dynamic linking; however, upstream targets Proton/Wine Win32/DXGI conventions. Must be evaluated against native HKOS Vulkan 1.3 + Win32 COM without bundling Wine/Proton. | Requires (1) native HKOS Vulkan 1.3 ICD with descriptor indexing, timeline semaphores & dynamic rendering, (2) Win32 COM/DXGI (`WIN-06`), (3) DXIL->SPIR-V compiler path. |
| **Mesa** (`freedesktop/mesa`) | OpenGL, Vulkan (RADV/ANV/NVK/Lavapipe), Gallium | MIT / BSD | **Yes** — Pure user-space graphics stack; Lavapipe provides a CPU Vulkan reference path before physical GPU drivers exist. | Requires (1) HKOS user-space C/C++ + LLVM (for Lavapipe/RADV/ACO), (2) DRM/KMS-equivalent buffer/fence ioctl surface for physical GPUs (`DRV-01`, `G09-D`), (3) WSI (window system integration) backend for HKOS compositor. |
| **DirectX Shader Compiler (DXC)** (`microsoft/DirectXShaderCompiler`) | HLSL -> DXIL / SPIR-V | Apache-2.0 with LLVM Exception | **Yes** — Standalone compiler library/tool. | Requires C++17 + LLVM user-space toolchain; only needed for runtime HLSL compilation (precompiled DXBC/DXIL shaders are hashed via `kernel/src/pure/dx_compat.rs`). |
| **CoreCLR / .NET Runtime + PAL** (`dotnet/runtime`) | Modern .NET Core / .NET 5–9+ managed execution | MIT | **Yes** — MIT-licensed with an explicit Platform Abstraction Layer (PAL). | Requires (1) W^X JIT memory (`VirtualAlloc`/`VirtualProtect`) + 64-bit reserve/commit, (2) stop-the-world GC thread suspension & futex/condvar, (3) SEH/hardware null-ref signal handling, (4) dynamic library loading (`dlopen`/P/Invoke). Tracked in `kernel/src/pure/dotnet_compat.rs`. |
| **Legacy .NET Framework 2.0–4.8.1** | Windows-only CLR 2.0/4.0, WinForms, WPF, WCF | Proprietary (Microsoft Windows) | **No (redistribution prohibited)** — Cannot ship Microsoft's proprietary binaries; requires clean-room/MIT-compatible runtime or explicit unsupported-with-diagnostic classification. | Blocked on proprietary runtime + full Windows Registry/COM (`WIN-06`) + GDI+/WPF. `dotnet_compat.rs` explicitly distinguishes `FrameworkLegacy` from `CoreClr` so HKOS never misclassifies legacy assemblies. |

## 2. Clean-Room Contracts Implemented in Wave 3 (Lane 13)

- `kernel/src/pure/dotnet_compat.rs`: `no_std` + `alloc` PE32/PE32+ `IMAGE_COR20_HEADER` parser, `BSJB` metadata root version extractor, TFM & runtime-family classifier (`CoreClr` vs `FrameworkLegacy` vs `NativeAot`), and honest CoreCLR PAL contract table.
- `kernel/src/pure/dx_compat.rs`: `no_std` + `alloc` versioned Direct3D 8–12 / DXGI / Vulkan 1.3 / OpenGL 4.6 capability matrix, DXBC/DXIL/SPIR-V format detection & deterministic 128-bit shader-cache key hashing, and integer-only frame-pacing (avg, median, p99 / 1%-low, p99.9 / 0.1%-low, stutter count) stats helper.

## 3. External & Hardware Blockers Summary (Tickets 215–248)

- **Physical GPUs & NVIDIA/CUDA (215, 219–220, 223–225, 228, 230–232, 241)**: Blocked on physical GPU hardware-in-the-loop qualification, native 3D kernel drivers (Intel/AMD/NVIDIA), and matching firmware/user-space ICDs.
- **Wireless, Bluetooth, Printers, Cameras (216, 240)**: Blocked on hardware-specific radio/firmware/driver stacks (802.11, HCI/L2CAP, IPP/USB-printer, UVC).
- **Foreign Driver ABIs (217–218, 221–222, 244)**: Blocked on Linux kernel driver ABI and clean-room NT/WDM/KMDF/NDIS/Storport kernel contracts.
- **DirectX, Gaming & Performance (226–227, 229, 233–236, 245)**: Contracts, shader-cache hashing, and frame-pacing stats are implemented in `dx_compat.rs`; live 3D rendering and Steam/game catalog execution remain blocked on native Vulkan ICD + Win32 GUI/COM (`WIN-06`).
- **Linux ELF32 / GUI & Universal Installer (237–238, 246)**: Owned outside Lane 13's exclusive files (`linux_abi.rs`, `hkpkg.rs`, `debpkg.rs`); remain partial/blocked on 32-bit compatibility mode and MSI/RPM/Flatpak semantics.
- **.NET & Windows App Compatibility (239, 247–248)**: Clean-room CLR header/TFM/PAL contracts are implemented in `dotnet_compat.rs`; managed execution remains blocked on CoreCLR PAL porting and `WIN-06` Registry/COM.
- **ARM64 / Mac & M2-E Shell Intelligence (242–243)**: Blocked on physical ARM64/Apple-silicon hardware qualification and higher-level shell/AI integration.
