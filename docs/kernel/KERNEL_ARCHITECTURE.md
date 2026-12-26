# HKOS Kernel Architecture (Stage 1: Complete Independent Hybrid Kernel)

- **Kernel Target**: `x86_64-unknown-none` (soft-float, no SSE in kernel; user FPU/SSE + FS base switched eagerly in `sched::schedule`).
- **Entry & Boot**: Unified `BootInfo v2` handoff from both UEFI (`loader/`) and Legacy BIOS (`bios/` + `tools/mkbios`).
- **Subsystems**:
  - **Native HKOS Core**: Memory (`BuddyCore::alloc_in` NUMA-aware), Scheduler (`sched.rs`), VFS & HKFS2 (`pure/hkfs2.rs`), Crypto (`pure/crypto.rs`), ACPI (`acpi::clean`), Installer (`pure/installer.rs`), Graphics/UI (`ui/`).
  - **Linux ABI Layer**: `kernel/src/syscall.rs`, `kernel/src/elf.rs`, `kernel/src/linux_compat.rs` (x86_64 Linux syscall dispatch, ELF64 loader, futex/epoll/namespaces/cgroups/socketpair).
  - **Windows / NT / CLR / DX Layer**: `kernel/src/windows.rs`, `kernel/src/windows32.rs`, `kernel/src/windows_exports.rs`, `kernel/src/win_crt.rs`, `kernel/src/win_user.rs`, `kernel/src/clr_pe.rs`, `kernel/src/pure/clr_runtime.rs`, `kernel/src/pure/vulkan_icd.rs` (PE32/PE32+ loader, deferred binding, Win64/Win32 exports, DXGI/D3D9/D3D11/Vulkan ICD, CoreCLR/Mono metadata).
- **Upstream Integration Policy**: Pinned upstream trees live outside the HKOS source tree in `K:\MadOS\upstream\`. Selective clean-room-adapted ports into Rust are tracked in `KERNEL_SOURCE_PROVENANCE.json` and `KERNEL_LICENSE_INVENTORY.json`.
