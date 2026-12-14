<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS Clean-Room & Legal Compliance Policy

**Baseline:** `master` `14125df` (`VERSION` = `0.1.16`)  
**Repository License:** Apache License, Version 2.0 (`LICENSE`), subject to `TRADEMARKS.md`.

## 1. Absolute Prohibition on Wine, Proton, ReactOS, and Linux Kernel Reuse

1. **No Wine / Proton:** HashKineticOS strictly prohibits copying, linking, or bundling Wine or Proton source code or binaries (LGPL-2.1/Wine-licensed Win32/NT/DX translation layers).
2. **No ReactOS:** No ReactOS kernel, NTDLL, Win32k, or driver source code may be copied into HKOS2.
3. **No Linux Kernel Code in Ring 0:** Linux syscall numbers, `errno` values, `termios`/`ioctl` constants, and ELF `auxv` layouts are implemented purely from public ABI specifications (`kernel.org` docs, POSIX, ELF/System V ABI). No GPL-2.0-only Linux kernel source code is copied into `kernel/`.
4. **No Proprietary Runtime Redistribution:** Microsoft `.NET Framework` (2.0–4.8.1), proprietary Windows DLLs, proprietary GPU drivers/firmware, and proprietary DirectX redistributables must **never** be bundled or redistributed.

## 2. Clean-Room Engineering Methodology

1. **Specification-Driven Implementation:** Compatibility layers (`windows.rs`, `windows32.rs`, `win_crt.rs`, `win_user.rs`, `linux.rs`, `linux_net.rs`, `linux_proc.rs`, `linux_tty.rs`, `pure/*`) are written in `#![no_std]` Rust from public specifications:
   - Microsoft Learn Win32/NT API & PE/COFF specifications
   - ECMA-335 Common Language Infrastructure (CLI)
   - System V AMD64 / i386 ABI & Linux UAPI documentation
   - Khronos Vulkan 1.3 & OpenGL specifications
2. **Permissive Upstream Evaluation (`tools/compatibility/DOTNET_DIRECTX_EVAL.md`):**
   - **MIT / Apache-2.0 / BSD / Zlib:** Eligible for clean integration after security/maintenance/no_std review (`dotnet/runtime` MIT PAL, `mesa` MIT/BSD, `DirectXShaderCompiler` Apache-2.0 w/ LLVM Exception, `dxvk` zlib/libpng if compiled natively against HKOS Vulkan/Win32 without Wine).
   - **LGPL-2.1 (`vkd3d-proton`, `flatpak`):** Requires dynamic-linking compliance and no Wine/Proton dependency before any future consideration.
   - **GPL-2.0 (`ntfs-3g`, Linux kernel):** Excluded from kernel/static linking; host offline evaluation tools only.

## 3. Trademark & Attribution Rules

- Per `TRADEMARKS.md` and Apache-2.0 Section 6, "HashKinetic", "HashKineticOS", "HKOS", "HKOS2", `https://hashkinetic.com`, and official signed builds remain exclusive trademarks of **Marco PASCALINI**.
- Third-party crate licenses and attribution notices are tracked in `compatibility/LICENSE_COMPLIANCE.json` and `compatibility/licenses/NOTICE.md`.
