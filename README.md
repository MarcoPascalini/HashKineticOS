<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS (HKOS)

An independent x86-64 operating system written in Rust: a UEFI loader, a
separate preemptive SMP kernel, native user-mode programs and a desktop shell.

## Layout

| Path | What it is |
|---|---|
| `src/`, `build.rs` | UEFI loader (`BOOTX64.EFI`). Loads `\HKOSKERNEL` (ELF) and `\INITRAMFS` (ustar), exits boot services, passes `BootInfo` v2. `build.rs` packs the initramfs from `user/` binaries. |
| `bios/`, `tools/mkbios/` | Legacy BIOS loader (MBR + stage 2 assembly, 64-bit Rust stage 3) and the tool that writes `build\hkos-bios.img`, a raw bootable disk image with the same kernel and initramfs. |
| `boot-abi/` | Versioned loader→kernel contract (`BootInfo`, memory descriptors). |
| `kernel/` | The kernel (`hkos-kernel`, linked at 0x200000 with W^X segments). `src/pure/` holds host-tested logic (buddy allocator, MADT parser, keymap). |
| `user/` | `hkos_rt` user runtime (syscalls, heap, threads, futex mutex) and programs: `init`, `sh`, `hello`, `threads`, `ipc`, `forktest`, `memtest`, `gctest`, `fuzz`, `crash`. |
| `gc/` | `hkos-gc`, the generational tracing collector for managed runtimes (host-tested, used by `gctest`). |
| `scripts/hkos.ps1` | Shared PowerShell build/boot/test harness used by every `test-*.ps1`. |

## Build (Windows)

```powershell
rustup target add x86_64-unknown-none x86_64-unknown-uefi
.\scripts\doctor.ps1          # checks cargo, targets, QEMU, firmware
.\scripts\build.ps1           # user -> kernel -> loader (order matters)
.\run-hkos.ps1                # boots in a QEMU window, serial log in the console
.\run-hkos.ps1 -Bios          # same, booted through legacy BIOS from build\hkos-bios.img
.\scripts\test.ps1            # host unit tests + QEMU integration + fault tests + package
```

Paths to QEMU and firmware default to `C:\Program Files\qemu\...`; override with
`$env:HKOS_QEMU` and `$env:HKOS_FIRMWARE`. On Linux/macOS, `scripts/run-qemu.sh`
boots the same build (set `OVMF=` to your firmware), and the PowerShell
harness also runs under `pwsh`.

Build order: `user/` (`cargo build --release`) must be built before the loader,
because the loader's `build.rs` packs `user/target/x86_64-unknown-none/release/*`
into `build/initramfs.tar`.

## What works (observed in QEMU, see STATUS.md)

UEFI boot → kernel page tables with W^X and a higher-half direct map → buddy
frame allocator and slab heap → ACPI/MADT → local APIC + I/O APIC + calibrated
APIC timer → all MADT CPUs started (INIT-SIPI-SIPI) → preemptive scheduler
across CPUs → ring-3 processes with SYSCALL, demand paging, copy-on-write fork,
threads, futexes, channels, capability handles → in-RAM VFS from the initramfs
→ PS/2 keyboard/mouse → desktop with Start menu, taskbar, icons, windows,
terminal and file browser.

See `STATUS.md` for evidence and limitations and `DECISIONS.md` for design choices.
