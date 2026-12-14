<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS Compatibility Current Status

**Version:** `0.1.16`  
**Baseline Commit:** `14125df` (`master`)  
**Report Policy:** Strictly observed results only. No untested application, game, driver, or hardware accelerator is claimed as verified.

## 1. Verified Build & Host Test Baseline (`14125df`)

- **Kernel Host Unit Tests (`kernel/Cargo.toml --lib`):** `669 passed, 0 failed, 2 ignored`
- **Kernel Host Regression Suite (`tools/kernel-regressions --lib -- --test-threads=1`):** `18 passed, 0 failed, 0 ignored`
- **Bare-Metal Kernel Check (`x86_64-unknown-none`):** `exit 0`
- **Release Packaging (`scripts/package.ps1` + `mkiso.exe --uefi --verify`):**
  - `HashKineticOS-0.1.16-live.iso` (109.58 MiB): SHA-256 `753A052A2E59EEFAF95F8DF0CCAA09ED371B47F6D2601AE9769584369031C2C3`
  - `hkos-live-usb.img`: SHA-256 `4E7C80539654EE8B1F644494A703EE4474D018A3D248B4CD499ABECCF3CD0573`
  - `hkos-bios.img`: SHA-256 `13D80BD1B04F9E039369770858DB15BE6E4D2B4BA75EFF2FA4D3DF2F9F82EC14`

## 2. Subsystem Compatibility Status at `0.1.16`

| Subsystem | Status | Grounded Evidence / Remaining Gaps |
| :--- | :--- | :--- |
| **Native HKOS ELF64 & Boot/Storage** | `VERIFIED_QEMU` | UEFI + Legacy BIOS BootInfo v2, HKFS2, SMP, VirtIO/AHCI/NVMe/xHCI/e1000 verified in QEMU TCG |
| **Win64 PE32+ (`windows.rs`)** | `PARTIAL` | 649 exports in `windows_exports.rs`; 0.1.16 landed thread-local `errno`, editable `EDIT` controls, Unicode wildcard, `FILETIME`/`SetFileAttributes`, `FlushFileBuffers`/`VirtualAlloc` fixes, distinct `HeapCreate` handles, `FILE_SHARE_*` enforcement, `GetDiskFreeSpaceEx`/`GetDriveType`. Open: APCs, `OVERLAPPED`, VEH, multithreaded DLL lifecycle |
| **Win32 PE32 / WOW64 (`windows32.rs`)** | `PARTIAL` | 57 console `stdcall` APIs + bounded `SehPending` unwind. Open: `TEB32` fields, expanded Win32 surface, GUI thunking |
| **Linux x86_64 (`linux.rs`)** | `PARTIAL` | 153+ syscall arms, `/proc` UID gating, `/dev/random` entropy gating, `copy_file_range`, `flock`, `memfd_create` seals, `statfs`, `sync`/`utimensat`. Open: `DrmCard` dumb buffers (`0`), concurrent `MSG_PEEK` qualification |
| **Linux i386 (`dispatch32`)** | `PARTIAL` | 17 initial syscall arms in `dispatch32`. Full 32-bit syscall/struct translation queued in `0.1.17` |
| **.NET / DirectX / Vulkan / Games** | `CONTRACTS_ONLY` | Clean-room parsers/contracts in `pure/dotnet_compat.rs` & `pure/dx_compat.rs`; zero managed apps or 3D games verified |
| **Physical Hardware & Foreign Drivers** | `BLOCKED_EXTERNAL` | Physical bare-metal, Wi-Fi, Bluetooth, 3D GPUs, and unmodified `.sys`/`.ko` drivers are unverified |
