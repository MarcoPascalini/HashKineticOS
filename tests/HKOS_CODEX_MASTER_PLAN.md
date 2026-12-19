<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS — Codex implementation master plan
Version 1.0 | Proposed architecture | Windows development host | Original kernel

## 0. Execution contract
Build a real operating system, not a mock desktop, Linux distribution, or collection of screenshots. Preserve the existing HKOS distribution as a separate legacy project. Inspect the repository and existing specifications before modifying anything; inventory reusable assets and licenses. This specification supersedes the earlier Linux-based kernel decision, not the user-facing requirements. Never claim an API, driver, application or benchmark works without executing its test. Maintain `STATUS.md`, `REQUIREMENTS.md`, `DECISIONS.md`, `COMPATIBILITY.md`, `SECURITY.md`, `LICENSES.md`, `BENCHMARKS.md` and a machine-readable requirements-to-tests matrix. Each task must have code, tests, documentation, reproducible commands and evidence. Mark unsupported capabilities explicitly; do not silently substitute stubs. Work in small reviewable commits; preserve user changes. No destructive disk operations, paid cloud jobs, external uploads, administrator changes or reboot without approval. No secrets in source or logs. Research is never a prerequisite for milestone 1.

## 1. Product scope and architecture decisions
Target x86-64 UEFI first, then legacy BIOS and ARM64 as separate ports. Original memory-safe Rust modular kernel with narrowly audited unsafe code and C/assembly boundaries. Prefer isolated user-mode services/drivers where practical; stable syscall ABI, capability handles, asynchronous IPC and explicit version negotiation. Windows PE32/PE32+, Linux ELF32/ELF64 and macOS Mach-O compatibility are distinct projects; loader support does not imply application compatibility. Use clean-room documented interfaces and legally reusable code. No proprietary Windows/macOS binaries distributed without rights. Linux drivers are not portable merely because source exists: implement a compatibility shim or port individually, comply with GPL and other licenses; maintain provenance and obtain legal review. Physical quantum processors attach through classical controllers; no claim of executing desktop instructions on qubits. First release targets a published hardware/application matrix, not universal compatibility.

## 2. Windows host bootstrap (execute in order)
1. Inspect Windows version, architecture, free disk, RAM, virtualization flags, GPU, drivers, WSL status, Git and network. Save sanitized inventory. Recommend SSD with 150 GB free, 32 GB RAM; adapt parallelism to measured resources. Do not assume Docker is available.
2. Install missing tools using official sources and pinned versions/checksums: Git, PowerShell 7, VS Build Tools (C++ workload, Windows SDK), Rust via rustup (stable plus pinned nightly only where necessary), LLVM/Clang/LLD, CMake, Ninja, Python 3, QEMU, OVMF firmware, NASM, GDB/LLDB, 7-Zip, VS Code optional. Use `winget search` then exact package IDs; verify signatures. WSL2 Ubuntu optional for POSIX tooling, never the target OS; request approval for enabling Windows features or reboot. Prefer native Windows build path; document WSL fallback and avoid cross-filesystem build bottlenecks.
3. Configure Rust targets `x86_64-unknown-none` and `x86_64-unknown-uefi`; add rust-src, rustfmt, clippy, llvm-tools-preview as needed. Pin toolchain in rust-toolchain.toml. Use Cargo.lock, vendored dependency cache, sccache if beneficial, incremental debug builds, optimized release builds with symbols separated. Use bounded job count; benchmark build profiles rather than assuming maximum parallelism is fastest.
4. Install test tools: pytest, property-test/fuzz harnesses, cargo-nextest for host tests, cargo-fuzz on supported host, sanitizers for C/C++, QEMU GDB stub, serial log capture, screenshot capture, Wireshark optional, Syft/Grype or equivalent SBOM/scanning, Lean 4 and SageMath via WSL for milestone 2. Quantum baseline tools Qiskit Aer, Stim and tensor-network libraries in pinned isolated Python environments. Android SDK/NDK and JDK for mobile worker; iOS build/signing requires macOS/Xcode or authorized CI, cannot be completed solely on Windows.
5. Create `scripts/bootstrap.ps1`, `doctor.ps1`, `build.ps1`, `test.ps1`, `run.ps1`, `package.ps1`, `benchmark.ps1`, `clean.ps1` with noninteractive flags, dry run, error codes, logs and idempotence. Doctor checks versions and provides exact remediation. CI uses same commands. Never disable Windows security to make tooling work.

## 3. Repository and build pipeline
Use monorepo directories `kernel/`, `boot/`, `hal/`, `drivers/`, `services/`, `libs/`, `compat/{win,linux,mac}/`, `desktop/`, `apps/`, `compute/`, `quantum/`, `security/`, `fabric/`, `mobile/`, `research/`, `tests/`, `tools/`, `scripts/`, `docs/`, `assets/`, `dist/`. Define ABI schemas and IPC IDLs before consumers. Host-test pure logic independently of target. Build UEFI loader, kernel ELF, initramfs, signed package manifest and GPT/FAT ESP disk image; produce bootable ISO with appropriate UEFI/BIOS boot records when supported. Publish SHA-256 manifest, SBOM, build ID and release notes. Use reproducible timestamps and pinned inputs; verify two clean builds. Keep debug and release artifacts separate.

## 4. Windows user testing throughout development
Every phase produces a runnable preview, even if serial-only. Provide `run.ps1 -Profile legacy|standard|modern -Snapshot -Accel auto` launching QEMU with OVMF, virtual disk, serial log, virtio devices and optional WHPX if available; fall back to TCG. Example command shape: `qemu-system-x86_64 -machine q35 -m 4096 -smp 4 -drive if=pflash,format=raw,readonly=on,file=OVMF_CODE.fd -drive if=pflash,format=raw,file=OVMF_VARS_COPY.fd -drive file=hkos.qcow2,if=virtio -serial file:boot.log -snapshot`. Resolve actual firmware paths and accelerator flags in doctor; use writable per-VM firmware copy. Debug with `-S -gdb tcp:127.0.0.1:1234`; never expose debug ports externally. Add a Windows launcher with Start, Stop, Reset, RAM/CPU settings, screenshot, logs, report issue, and restore snapshot. Optional Hyper-V/VirtualBox images after compatibility testing; do not assume nested virtualization or GPU passthrough. VM profiles 1/2/4/8 GB RAM, 1–8 vCPUs; legacy GPU emulation is not a real GPU benchmark. Host-only networking default; opt-in NAT. Test installation on disposable virtual disks before USB creation. USB writer must show target serial/capacity, require confirmation and refuse system disk. Physical hardware tests require separate backup and explicit approval. Publish preview after every phase with known issues and user test checklist.

## 5. Ordered milestone 1 implementation gates

### M1-01 — Boot and platform
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: UEFI loader, memory map, ACPI, framebuffer, initramfs, serial, panic diagnostics, timer, interrupt controller, SMP discovery, CPU feature detection. Legacy BIOS later.

Acceptance gate: Boot reliably in QEMU; panic logs and deterministic boot test; no host disk writes.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-02 — Kernel execution
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: Page tables, privilege rings, syscall entry, threads, processes, preemption, context switching, IPC, capabilities, signals/events, timers, futexes, wait queues, handle lifecycle, process accounting.

Acceptance gate: User-mode isolation, SMP stress, invalid pointer and syscall fuzz tests, process exit cleanup.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-03 — Memory and garbage collection
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: Physical buddy allocator, slab allocator, virtual address spaces, demand paging, copy-on-write, page cache, bounded compressed swap, NUMA awareness, huge pages where beneficial, pressure notifications, OOM policy, quotas. Rust ownership and RAII for kernel; tracing generational GC for managed runtimes and cycle collection where appropriate; no global GC of arbitrary native pointers. Optional same-trust deduplication disabled across security domains.

Acceptance gate: Allocation stress, leak detection, fragmentation metrics, GC pause percentiles, OOM recovery, zero-on-reuse, no cross-process leakage.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-04 — Storage and filesystem
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: Block layer, GPT/MBR, virtio-blk, AHCI/NVMe, VFS, permissions, journaling or copy-on-write native FS, crash recovery, FAT/exFAT/NTFS support via vetted drivers, read-only fallback for dirty or hibernated Windows volumes, USB storage, quotas, snapshots, indexing, trash.

Acceptance gate: Power-loss simulation, filesystem fuzzing, mount/unmount, Windows interoperability on disposable images; never force-write hibernated NTFS.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-05 — Device and driver framework
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: PCI/USB enumeration, ACPI power, DMA/IOMMU, interrupt routing, signed driver packages, user-mode driver broker, hotplug, hardware IDs, ported Linux drivers where licensed and feasible, virtio network/input/GPU/audio, physical GPU/audio/Wi-Fi/printer support by matrix.

Acceptance gate: Device enumeration, hotplug, DMA isolation, driver crash recovery, published device support and fallback list.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-06 — Networking
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: IPv4/IPv6, TCP/UDP, DHCP, DNS, sockets, routing, firewall, Wi-Fi, Ethernet, Bluetooth, VPN interfaces, TLS, captive portal, proxy, network diagnostics.

Acceptance gate: Protocol conformance, packet fuzzing, firewall isolation, reconnection, throughput and latency tests.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-07 — Security foundations
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: Secure boot trust chain, signed updates, TPM integration, CSPRNG, capability permissions, least privilege, sandbox, ASLR/NX/W^X, audit, secure credentials, disk AES-XTS with integrity strategy, authenticated file encryption, password KDF Argon2id, TLS, ML-KEM/ML-DSA/SLH-DSA through vetted libraries and versioned crypto provider.

Acceptance gate: Known-answer tests, entropy failure handling, rollback prevention, tamper rejection, recovery key workflow, independent security review before production.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-08 — System services
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: Init/service supervisor, dependency graph, logging, crash reporting opt-in, time sync, locale, accessibility service, settings, package manager, transactional upgrades, backup and recovery, resource accounting.

Acceptance gate: Service restart, failed update rollback, offline boot, permissions and recovery tests.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-09 — Graphics and desktop
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: Compositor, window manager, input, fonts, GPU abstraction, software renderer fallback, multi-monitor/DPI, drag between monitors, live thumbnails, snap, virtual desktops, effects optional, themes, wallpaper, screensavers, sound scheme, accessibility, keyboard shortcuts Windows-first plus Linux/macOS.

Acceptance gate: Interactive preview; input latency, idle RAM, frame pacing, accessibility keyboard navigation, effects off on old GPUs.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-10 — Desktop shell and files
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: XP/7-familiar Start menu closes on outside click, taskbar, tray, search, context menus, My Computer/My Documents/My Network top-left and Recycle Bin bottom-right, thumbnails, file associations, drive usage, mapped safe Windows volumes, display switching, notification center, calendar, settings, clipboard, drag/drop, archives, file transfer.

Acceptance gate: User acceptance scripts, filesystem permissions, thumbnails, shortcut tests, localization and screen reader checks.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-11 — Installer and distribution
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: Branded setup, live USB, disk partition selection, dual boot only with explicit confirmation, encrypted installation, recovery media, offline mode, driver status boot splash without text overlap, update channels at hashkinetic.com/distros/ with signed metadata, stable settings migration.

Acceptance gate: Install/upgrade/rollback in VM, clean disk and existing OS scenarios, offline recovery, signature rejection.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-12 — Application runtime
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: Native SDK, libc subset then POSIX, dynamic linker, ELF loader, threading, graphics/audio/network APIs, package manifests, terminal, shell, scripting, debugger, SDK documentation.

Acceptance gate: Compile/run native sample apps, ABI conformance and SDK integration tests.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-13 — Linux compatibility
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: ELF32/64, Linux syscall translation, proc/sys virtual views, signals, futex, epoll, mmap, glibc/musl compatibility, Debian/Ubuntu package import in isolated compatible userspace where possible; never treat apt packages as native by default.

Acceptance gate: Test CLI and GUI application matrix, dependency conflicts, syscall coverage, sandbox and license review.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-14 — Windows compatibility
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: PE32/64 loader, Win32/NT API translation, registry, COM, filesystem semantics, DirectX translation, Wine-derived components where portable and licensed, WoW64 strategy, .NET and VC++ dependencies with consent and licensing, double-click EXE wizard, per-app prefixes.

Acceptance gate: Real application and game tests; report unsupported APIs, anti-cheat, DRM and kernel drivers; no security bypasses.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-15 — macOS compatibility
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: Mach-O loader, documented Darwin interfaces, framework reimplementation where legal, architecture translation only where justified; no Apple proprietary frameworks redistributed. Separate experimental coverage from stable support.

Acceptance gate: Test legally distributable samples; report unsupported Cocoa/Metal and signing dependencies; do not promise arbitrary macOS apps.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-16 — Everyday applications
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: Browser, office suite, media player, email, calendar, PDF viewer, image viewer, archive manager, partition utility, terminal, editor, calculator, network tools, VS Code/developer extensions where supported, Google productivity shortcuts, gaming launcher, optional crypto miner tools. Port existing open-source apps or provide equivalent native alternatives; Chrome/Firefox/VLC/Thunderbird availability depends on port/compatibility.

Acceptance gate: Open/save/print, playback, browsing, email, archive and development workflows; no placeholder shortcuts advertised as working apps.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-17 — AI assistant
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: Local inference with CPU/GPU/NPU detection, optional cloud provider keys stored securely, Formalini credit API integration after contract verification, offline mode, desktop and terminal assistant, command preview and approval, permission-scoped tools, optional donation links and setup media opt-in.

Acceptance gate: Offline operation, consent, redacted logs, prompt injection defenses, command sandbox, no mandatory external calls.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-18 — Adaptive performance HAPE
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: Scheduler classes, cache/NUMA affinity, foreground latency, background quotas, power/thermal policy, SIMD dispatch, profiling, bounded memory compression, I/O prioritization, JIT cache, predictive prefetch with limits, safe autotuning and rollback.

Acceptance gate: Compare matched workloads against baseline; report p50/p95/p99, energy, RAM and regressions; no fabricated gains.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-19 — Gaming HGAE
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: Vulkan/OpenGL paths, DirectX translation where available, shader cache keyed by driver/game version, dynamic resolution and upscaling for compatible titles, texture streaming, frame pacing, optional frame interpolation, game mode, remote play.

Acceptance gate: Measure FPS, 1% lows, latency, visual quality, VRAM and power; distinguish generated frames from rendered FPS; no universal speedup claim.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-20 — Universal compute API
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: Typed task graph, buffer ownership, device discovery, CPU SIMD/GPU/NPU backends, capability negotiation, cost model including transfer/queue/energy, deadlines, cancellation, deterministic fallback, explicit accuracy constraints.

Acceptance gate: Cross-backend equivalence, device loss, transfer overhead, resource quotas and benchmark-based selection.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-21 — QACE established virtual quantum runtime
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: State-vector reference, stabilizer, sparse, tensor-network and decision-diagram backends as supported; complex amplitudes, gates, qudits, measurement, noise, circuit IR, OpenQASM import/export, seeded sampling, resource estimation and exact/approximate labels.

Acceptance gate: Bell/GHZ/QFT and random circuit tests against reference libraries, fidelity and sampling tests, refuse jobs exceeding budgets; no quantum advantage claims.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-22 — Physical quantum integration
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: Classical controller adapters, local/remote providers, authenticated job submission, calibration metadata, topology, transpilation, shot limits, cancellation, results, cost approval, simulator fallback explicitly labeled.

Acceptance gate: Mock provider then authorized real hardware smoke tests; no paid jobs without approval; hardware-specific real-time control stays in controller.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-23 — Private Compute Fabric
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: Opt-in pairing via QR and authenticated keys, encrypted peer transport, capability advertisements, trust groups, task DAG scheduler, sandboxed workers, signed task bundles, resource/thermal/battery quotas, checkpoint/retry, content-addressed cache scoped to trust group, revocation and audit.

Acceptance gate: Two Windows workers then HKOS and Android; test network loss, malicious peer, cancellation, data confidentiality and actual speedup including transfer overhead.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-24 — Phone integration
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: Android companion using NDK/managed worker, ARM64 portable task format such as WASM, foreground service with visible consent, charging/Wi-Fi/battery policies, optional GPU/NPU supported APIs, iOS companion with platform-limited foreground/background tasks and separate macOS build. File sharing, clipboard opt-in, device dashboard, remote rendering where supported.

Acceptance gate: Pair/unpair, thermal stop, battery cap, offline retry, no hidden background work, no arbitrary laptop process migration; measure phone workload speed and laptop RAM savings.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-25 — Developer and scientific studio
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: Visual circuit editor, notebook, terminal, SDK examples, experiment runner, plots, proof tooling, profiling dashboard, compute fabric manager, resource budgets and job provenance.

Acceptance gate: End-to-end circuit, distributed job and reproducible benchmark workflows; accessible UI and export.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

### M1-26 — Release hardening
Dependencies: previous foundations; parallelize independent services only after ABI contracts.

Implementation: Hardware matrix, fuzzing, static analysis, SBOM, license audit, threat modeling, recovery drills, performance regressions, localization, accessibility, signed installer, reproducible builds, support documentation.

Acceptance gate: All mandatory gates pass on declared matrix; known limitations published; independent review for security-sensitive code; release candidate and rollback tested.

Deliverables: implementation, unit/integration tests, VM preview, user checklist, logs, documentation and updated traceability matrix.

## 6. Milestone 2 — research upgrades, independent of release
Create isolated research workspace, no production secrets or privileged kernel access. Use reproducible seeds, versioned datasets, baseline implementations and resource limits. Each experiment must record hypothesis, prior art, mathematical definitions, algorithm, complexity, error bounds, negative results, code and independent reproduction. AI roles: mathematician, physicist, complexity theorist, algorithm designer, literature reviewer, experimentalist, adversarial reviewer, Lean proof specialist, performance engineer and coordinator. Human approves budgets and publication. Never equate compact state descriptions with efficient measurement or gate execution.

| Gate | Research task | Promotion criterion |
|---|---|---|
| R01 | Functional/symbolic state representations; recursive DAG and algebraic compression | Exact small-circuit equivalence; scaling compared with best relevant simulator |
| R02 | Implicit entanglement and symbolic interference; adaptive qudit dimensions | Proof of preserved semantics or explicit error bounds |
| R03 | Tensor, sparse, neural and decision diagram hybrid representations | Include conversion cost, approximation error and worst-case growth |
| R04 | Lazy computation and dequantization of selected algorithms | End-to-end complexity including input/output and sampling |
| R05 | Novel computational primitives and geometric representations | Formal semantics, reference interpreter and reproducible advantage |
| R06 | Cross-workload computation reuse and adaptive compiler | Purity/side-effect proof, cache isolation, invalidation and net performance |
| R07 | Quantum-inspired optimization for scheduling, physics, pathfinding, rendering and databases | Compare against best classical algorithm at equal quality and latency |
| R08 | Cryptographic mathematics and stronger primitives | Synthetic/public test vectors only; peer review and independent cryptanalysis before any production proposal |
| R09 | Automated theorem discovery and proof checking | Machine-checked proof where feasible, independent expert review and novelty search |
| R10 | Integration and upgrade | Versioned ABI, feature flag, resource budgets, signed update, rollback and security/performance gates |

Benchmark uniform states, Bell/GHZ, Clifford, non-Clifford random circuits, QFT, synthetic search, chemistry and optimization; compare Qiskit Aer, Stim, QuEST and applicable tensor methods. Report memory, wall time, accuracy, energy, circuit depth, bond dimension and hardware. No claims of BPP=BQP or quantum advantage without appropriate proof. A failed hypothesis is a valid research outcome. No experimental encryption protects real data. Maintain research artifacts and attribution; obtain independent review before patent/publication decisions.

## 7. Release and user feedback protocol
Every preview includes bootable disk, launcher, checksum, release notes, known limitations, test checklist, serial logs and issue template. User can run without replacing Windows. Release progression: serial boot → shell → storage/network → graphical desktop → installer → apps → compatibility → optimization → quantum/fabric → hardened release. Keep a last-known-good image. Stable channel only after gates; experimental features opt-in. Track build IDs in every report. Collect telemetry only by consent. Updates use signed metadata with expiration, version checks, offline recovery and atomic rollback. Dependency updates are tested and repackaged; do not blindly import Debian/Ubuntu updates into original kernel. OS versions published via authorized hashkinetic.com/distros/ release pipeline, never automatically upload without permission.

## 8. Definition of done and immediate Codex action
Start by reading this plan and technical architecture, inventory repository and host, generate requirement IDs and dependency DAG, then implement bootstrap/doctor and M1-01. Run tests and produce the first preview before proceeding. Continue gate by gate, recording actual commands and outcomes. If blocked by hardware, licensing, vendor APIs or missing tools, document the blocker and implement only legitimate fallback. Do not mark milestone complete until the declared compatibility matrix and release gates are satisfied. Full arbitrary Windows/Linux/macOS compatibility and all physical devices are long-term goals, not guaranteed deliverables. Research never delays stable release. No implementation has been performed by this planning document.
