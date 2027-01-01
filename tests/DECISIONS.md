<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# Architecture decisions

## Experimental NTFS filesystem write API
Atomic create-with-data and compare-before-append are separate staged operations so
allocation and content publication cannot be acknowledged in independent transactions.
Interoperability evidence distinguishes actual volume creator from actual writer; the
host adapter never counts as native mutation or HKOS formatting evidence.
`experimental-ntfs-write` exports an alloc/core typed Session for create/write/rename/unlink
and Windows-log replay. Default-off runtime consent is also required. The Session validates
explicit, non-overlapping exclusive block reservations and recovers HKOS intent before
Windows replay; it never provisions automatically. Engine adapters receive only staged I/O.
Every operation includes adapter policy inspection and staged-result verification; any
engine/I/O/commit error closes the session, and swallowed staging errors cannot commit.
The separate journal leaves ordinary foreign-created NTFS boot sectors and capacity intact.
The concrete pinned upstream adapter remains offline-only; this API does not complete the
std/libc-to-kernel port or native SID/DACL authorization. The separate `ntfs-write-test`
kernel adapter commits only an explicitly selected disposable same-size resident fixture
through the same Session; strict preflight and empty/clean Windows logs are mandatory.
It preserves Windows LSNs and cached filename metadata and does not enable production mounts.


- Initial target is x86-64 UEFI and an original Rust-based kernel. Current UEFI binary is an early bootstrap; separating loader and kernel remains required.
- WSL is not the target operating system. QEMU software emulation is the current fallback because firmware virtualization reports disabled.
- Managed tracing GC is confined to managed runtimes. Existing fixed-capacity collector is experimental and not the required generational collector.
- Loader and kernel are separate binaries; `boot-abi` (BootInfo v2) is the only contract between them.
- Kernel stays linked low (0x200000, identity) so the existing loader can place it; all physical memory is reached through a higher-half direct map at 0xFFFF800000000000. Revisit (higher-half kernel) when the loader gains relocation.
- User space uses PML4 slots 1–255 (starts at 512 GiB); slot 0 (kernel identity, supervisor-only) and 256–511 are shared by every address space, with all kernel PDPTs pre-allocated so kernel mappings never need synchronising.
- User programs are built with code-model=large because they live above 4 GiB.
- Kernel SpinLock disables interrupts while held; TLB shootdown must be called with interrupts enabled and no locks held.
- Syscalls return through the same IRET path as interrupts (no SYSRET) so preemption and context switches share one frame layout.
- Dead tasks are freed by a reaper only after their kernel stack is off-CPU; process memory is destroyed when the last thread is reaped.
- Kernel-side user memory access always goes through page-table translation (copy_in/copy_out), never direct user pointers, so invalid pointers return EFAULT.
- The desktop is an in-kernel thread for this preview; moving it to a user-mode compositor is planned for M1-09.
- Kernel and user code are soft-float (x86_64-unknown-none); FPU/SSE context switching is deferred until user code needs it.

## Legacy BIOS boot (bios/, tools/mkbios)
A separate loader crate, not GRUB/Multiboot: 16-bit MBR + stage 2 in `global_asm!` (AT&T) and a 64-bit Rust stage 3
in one ELF linked at 0x7C00, flattened by `tools/mkbios` into a raw disk image (MBR partition type 0xDA so the kernel
treats the boot disk as foreign). Stage 3 builds the same BootInfo v2 the UEFI loader does (E820 converted to UEFI
memory types), so the kernel has a single entry path. Kernel ELF is staged at 32 MiB via unreal-mode copies.

## ACPI AML interpreter
Use the open-source `stable-aml` crate (`0.0.3`, MIT/Apache-2.0, fork of `rust-osdev/aml`, pinned in `kernel/Cargo.lock` with SHA-256 `290e54b8df6a61a1c04153aee1c39c44c2ded223062369a51dc57fd658a08c11`) behind `kernel/src/aml.rs` instead of writing an interpreter. Upstream `aml` 0.16 and `rust-osdev/acpi` 7 need nightly Rust; HKOS builds on pinned stable Rust `1.95.0` (`rust-toolchain.toml`).

## UEFI loader and firmware specifications (G01-D)
Evaluated `rust-osdev/uefi-rs` (MIT/Apache-2.0) against the freestanding `hkos-boot` (`src/main.rs`). Retained `hkos-boot` with zero external UEFI crates (`hkos-boot-abi` only) using explicit `#[repr(C)]` UEFI 2.x `SystemTable`/`BootServices`/`RuntimeServices`/`SimpleFs`/`LoadedImage`/GOP tables and `extern "efiapi"`. Port assumptions: `BOOT_FILE_MAX = 64 MiB`, `KERNEL_WINDOW = 32 MiB`, `4096`-byte pages, `BootInfo v2` parity between UEFI and Legacy BIOS stage 3, and ACPI `_PIC(1)` APIC interrupt routing.

## FPU state and scheduling (M1-02)
Eager XSAVE (FXSAVE fallback) on every user-task switch; the kernel is soft-float so it never clobbers user SSE state and
needs no lazy #NM trap. XSAVE/AVX is later work. Run queues are per CPU; a CPU takes its own queue first and steals
only within the same priority level, so global priority order is kept.
Priority inheritance is offered through kernel-owned PI locks keyed by (process, address) rather than by
interpreting user futex words, so the kernel always knows the owner. The scheduler never waits for a task
that is still switching out while holding its lock; it requeues it and retries.

## Memory pressure and huge pages (M1-03)
Anonymous swap prefers a preallocated HKFS2-internal file whose slot map is volatile and whose data writes
are intentionally outside the metadata WAL; stale slots are never readable after boot. RAM compression is
a bounded fallback. Fully resident private anonymous 2 MiB regions are promoted only for single-threaded
processes, avoiding cross-CPU TLB races. Demotion splits both page tables and buddy metadata before any
individual frame is released.

## Storage write-safety and recovery prerequisites
Full zero scanning replaces header-only blankness checks for autoformat targets; the
256 MiB budget prevents unbounded boot-time scanning of large drives. Unknown, unreadable
or larger targets are preserved, not reformatted. Validate partition extents and bound
GPT tables before allocation; fresh GPTs contain backup structures. Recovery is currently
an offline Rust host-image copy workflow that never replaces existing files or writes a
physical disk. A trusted SHA-256 record is required for recovery. Native foreign-format
writes require their own crash-consistency, permissions, dirty-state and interoperability
implementation; a verified image copy is not a substitute for those drivers.
Legacy HKFS0001 import is RAM-only until a backed-up migration workflow exists, preserving the
on-disk rollback source across power loss. Restore paths are restricted to the user-data roots.

## HKFS2 revision-2 mirrored COW metadata
The opt-in `FEATURE_POOL_TREE_ID` incompatible feature stores allocation-tree identities in
the pool UUID namespace, while existing revision-2 headers without it retain their member-UUID
tree encoding. A strict two-member commit transport requires distinct member UUIDs and a shared
pool UUID/capacity; both copies must agree for reads, and every write/flush attempts both members
and succeeds only if both succeed. Header copies retain per-member identities but must agree on
generation, root, geometry and feature policy. Recovery may ignore a divergent header slot only
when another common valid slot remains; unknown feature policy and foreign identities fail closed.
This transport is experimental: a feature-gated ownership-tree codec and generation audit exist,
and a bounded metadata-only COW rebuild can replace both index roots atomically without changing
file data or ownership assignments. General ownership/data mutation remains unsupported.
Read-only inspection may be surfaced in storage status and the Disk Manager, but it does not
authorize mounting, repairing, writing, creating, or formatting these volumes.

## Boot-progress display
A kernel display task observes actual per-stage state transitions and sleeps between
frames. It adds no timed splash delay and hands the framebuffer over synchronously.
Unavailable/degraded stages are not marked successful. Per-stage timing excludes firmware
and loader time; no cross-OS performance or secure-login claim follows from these markers.

## Foreign mutation validation increment
An experimental Rust host broker operates on private image copies and invokes installed
reference tools only for a narrowly validated ext4 root-file creation operation. Source
rollback preservation, feature masks, dirty-state refusal, pre/post consistency checks,
payload readback and no-replace publication are mandatory. Other format backends fail closed;
kernel mounts stay read-only. This separates reproducible format experiments from a future
native allocation/journal/permission implementation and does not import a Linux kernel.

## Native ext4 experiment
The native engine is an attributed MIT pure-Rust reference-driver port with alloc/core
adapters, software-only CRC32C, task-context locks and supplied clock/generation values.
A Session boundary performs read-only preflight and conservative permission checks;
the production VFS remains read-only and the kernel mutation test is opt-in and restricted
to a disposable UUID/size. Qualified future writes require a same-partition whole-write
redo adapter before JBD2. Its explicitly reserved, fully zero-scanned 64 KiB trailer lies
outside the declared filesystem; immutable redundant anchors bind UUID and geometry.
Durable payload/commit precede home writes; home flush/readback precede commit retirement.
The native checked recovery release audits before restoring clean state. No automatic
resize, historical-tear repair, lost-payload reconstruction or physical-drive certification
follows. Other OSes cannot replay this trailer, so HKOS must recover an interrupted volume
before it is handed to another OS. Native driver availability alone never enables general writes.

## Native NTFS write foundation
The initial alloc/core primitive plans same-size resident unnamed $DATA replacements
in memory, validates exact FILE/USA bounds and file-reference sequence, preserves security
and name metadata, and encodes sector fixups with a future transaction LSN. It has no disk
write interface. Native $LogFile, $Secure authorization, volume dirty/hibernation policy,
timestamps/parent-index/USN updates and Windows fault interoperability must precede a
writable NTFS session; a synthetic record test is not filesystem-write certification.

## NTFS write preflight and component reuse
Native read-only preflight maps MFT streams rather than assuming contiguous records, compares
mirrors, bounds transfer fixups/allocation/security metadata and refuses dirty, hibernated or
unqualified states. Reports are diagnostics, never write-authority tokens. Read-only imports
reuse the bounded MFT mapping; other legacy read support is not silently promoted to write support.
The supplied Windows image's 0x0080 state remains refused rather than guessed or cleared.
The reusable MIT/Apache-2.0 rust-fs-ntfs engine is the next port candidate; its upstream Windows
and recovery claims must be reproduced in HKOS before enabling writes.

Package ecosystems are userspace compatibility integrations, not a reason to adopt a Linux kernel.
Signed metadata, correct Debian/RPM version semantics, isolated dependency environments, approved
script execution, core-path protection and rollback precede any package installation. Repository
parsing or host apt/dnf execution alone is not native HKOS package-manager integration.

## NTFS upstream qualification boundary
Test the pinned unmodified Rust NTFS engine through a checked host BlockIo transport and
the existing HKOS pure parsers before any kernel port. Abrupt sector/flush cuts must bypass
ordinary rollback to expose missing durable transaction semantics. Windows-authored log
replay, successful basic writes and shallow ntfsfix checks cannot authorize production writes.
Keep upstream/cache/build files under excluded target or disposable temporary work directories;
deliver only the harness, provenance, evidence and HKOS source, never uploaded image contents.

## HKOS NTFS operation journal
Keep upstream NTFS parsing and Windows log replay intact. Its individual write calls are not
transactions, so the qualification adapter stages complete bounded operations in HKOS alloc/core
logic and commits final sector images before home writes. A separately reserved, fully zero-scanned
2 MiB journal is bound to immutable boot identity and geometry; no space is guessed free within NTFS.
Durable intent/home/retirement ordering, preimage reconstruction of the complete baseline hash,
validated trace bounds and final whole-image hash protect the tested transaction model. Recovery
precedes upstream Windows replay. SHA-256 is damage detection, not authentication or authorization.
The serialized upstream write/flush order is retained for exact original fault-point reproduction;
recovery installs the committed final sectors. The engine remains host-only and ordinary NTFS
mounts remain read-only until runtime, permissions, media contracts and Windows tests qualify.

## Native Add/Remove Programs on hk
Use the fixed read-only hk executable with private bounded output handles and background tasks,
not another package engine or a shell-command bridge. Shared pure protocol validates catalog rows
and operation arguments; reviewed dependency plans plus installed state are SHA-256 bound and
rechecked by hk before mutation. Script-warning acknowledgement and administrator credentials
remain mandatory. PackageKit was assessed (docs/hk-programs.md); its Linux service stack is not
a native HKOS prerequisite. Package windows are transient; durable state belongs to hk.

## Core x86-64 abstractions and managed GC (033 / G02-C, 039 / G03-D)
Evaluated `rust-osdev/x86_64` (MIT/Apache-2.0, `no_std`) for 033 (G02-C): while mature, HKOS
already maintains minimal, audited `kernel/src/arch/` and `kernel/src/mm/paging.rs` with zero
extra crate coupling; retained custom x86-64 paging/IDT and Rust toolchain `core`/`alloc`/
`compiler_builtins`. Evaluated `.NET runtime` CoreCLR GC (MIT, C++ PAL), `bdwgc` (conservative C),
and `mmtk-core` (MIT/Apache-2.0, Rust) for 039 (G03-D): retained in-tree `gc/` (`hkos-gc`,
`no_std` + `alloc`, generational nursery/old, cooperative safepoints, write barriers, remembered
sets, bounded deferred finalization, pause/throughput metrics) so native kernel objects retain
explicit ownership, with `mmtk-core` noted as a future candidate for full language VMs.

## Core OS license and trademark reservation (198 / X-F)
Selected **Apache License, Version 2.0** (`LICENSE`, Copyright 2026 Marco PASCALINI) as the
core OS source license to maximize ecosystem adoption and commercial app/driver compatibility
while keeping all **HashKinetic / HashKineticOS / HKOS** trademarks, logos, branding, and
`https://hashkinetic.com` marketplace/developer-licensing services reserved under Apache-2.0
Section 6 (`TRADEMARKS.md`).
