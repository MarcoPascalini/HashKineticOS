# HKOS — consolidated master specification

10 December 2026 | Planning baseline, not implementation certification

Independent Rust-kernel OS; free core; user control, privacy, safety, performance and compatibility. Preserve all 299 original ticket IDs (291 active and eight verification-only). The companion original backlog remains authoritative for detailed acceptance criteria. The crosswalk below adds approved discussion scope to existing owners; it is not a claim of completed code or exhaustive function-level reconciliation.

## Delivery policy
M1: stable supported x86-64 UEFI/QEMU desktop, safe storage, networking, installer/preview, core security, selected real Windows/Linux apps and essential desktop tools. M2: broader filesystems, apps, devices, recovery and AI. M3: wider architectures, graphics/gaming, enterprise and driver contracts. M4: advanced compute mesh, scientific and quantum integration. Research separate. Prioritize storage and platform dependencies; do not enable unsafe features to meet dates. Every user-facing feature needs actual UI integration, tests and cumulative complete-file ZIP patches. Existing IDs remain open until evidence supports closure.

## Requirements crosswalk and acceptance

### MS-01 — Platform and modularity

- Existing ticket owners (candidate mapping): 013,028,029,030,031,032,217,218,243,244.
- Required scope: Independent Rust kernel; x86-64 then ARM64 phones/tablets and Macs; future RISC-V; generic plug-and-play, vendor media and lawful Linux/Windows driver contracts; lazy load/unload ABI, AI, crypto and compute modules.
- Acceptance: Boot supported profiles; hotplug and DMA isolation; mixed ABI stress; measure unloaded module footprint; reject unsupported drivers safely.
- State: unqualified; inspect existing implementation before creating child tickets or editing code.

### MS-02 — Storage

- Existing ticket owners (candidate mapping): 047,049,050,051,201,202,203,204,205,206,207,208,213,214,279.
- Required scope: HKFS2 expandable pools, redundancy, compression, snapshots, encryption and recovery; FAT12/16/32, exFAT, NTFS, ext2/3/4, Btrfs, XFS, HFS+/APFS native read/write including live media; drive letters and capacity.
- Acceptance: Per-format reference interoperability and crash injection; verify pool expansion/rebuild and encrypted recovery; foreign writes remain off until qualified.
- State: unqualified; inspect existing implementation before creating child tickets or editing code.

### MS-03 — Instant Start and migration

- Existing ticket owners (candidate mapping): 008,083,084,085,086,087,088.
- Required scope: Signed Windows/Linux launcher on USB/DVD/download; preview actual HKOS in VM, live boot, dual boot, replace, recovery; automatic hardware checks, one-time UEFI boot with consent; migrate files/settings and preview state; macOS migration where supported.
- Acceptance: Test launcher on supported hosts, offline and no virtualization; verify no disk changes in preview; test encrypted disks, backup, rollback and explicit destructive consent; no guaranteed autorun.
- State: unqualified; inspect existing implementation before creating child tickets or editing code.

### MS-04 — Desktop and bundled applications

- Existing ticket owners (candidate mapping): 079,118,119,121,164,165,241.
- Required scope: Consistent themes across native and foreign apps; familiar shortcuts, multi-monitor, thumbnails, accessibility, localization, calculator, paint, editor, PDF, media, browser, email, calendar, archive, office, password manager, backup, screenshot/recording and games; reuse LibreOffice/VLC/Firefox/Thunderbird/GIMP/Krita/Blender/FreeCAD/SuperTuxKart when qualified and lawful.
- Acceptance: Launch, open/save, print and uninstall selected apps; check accessibility, themes, low-resource mode and offline usability; verify licenses and assets separately.
- State: unqualified; inspect existing implementation before creating child tickets or editing code.

### MS-05 — Task and application management

- Existing ticket owners (candidate mapping): 120,123,136,137,246,249,250.
- Required scope: Unified Windows/Linux/HKOS app inventory, install/update/repair/remove, dependencies, notifications, permissions, startup, services; task manager CPU/GPU/RAM/VRAM/I/O/network/energy, history, process tree, suspend/restart/kill, bottlenecks and mesh metrics.
- Acceptance: Compare accounting against controlled workloads; verify uninstall and rollback, protected services and permission enforcement; no fake metrics.
- State: unqualified; inspect existing implementation before creating child tickets or editing code.

### MS-06 — Guardian and recovery

- Existing ticket owners (candidate mapping): 059,060,061,062,083,211,213,284.
- Required scope: Kernel-enforced isolation across ABIs, per-app firewall, behavioral detection, ransomware containment, protected snapshots, raw disk and boot access consent, credential/wallet protection, camera/mic/location/clipboard permissions, quarantine, signed updates, verified boot, post-quantum migration; self-healing and offline recovery.
- Acceptance: Adversarial sandbox tests, benign workload false-positive tests, ransomware simulation on disposable files, snapshot recovery, signature rejection and rollback; no immunity claim.
- State: unqualified; inspect existing implementation before creating child tickets or editing code.

### MS-07 — Native compatibility and packaging

- Existing ticket owners (candidate mapping): 140,157,166,167,168,169,170,237,238,239,246,247,248,275,276,277.
- Required scope: Independent Windows PE32/PE32+ NT/Win32/COM/.NET/DirectX and Linux ELF32/64 syscall/POSIX/GUI support; macOS Mach-O/Darwin later; real application-driven API coverage; universal installers, package dependency resolution, compatibility database; no Wine or Linux kernel substitution.
- Acceptance: Run pinned real application workflows, ABI conformance, negative syscall tests, package rollback; publish per-version results and unsupported DRM/anti-cheat; cross-ISA requires translation or recompilation.
- State: unqualified; inspect existing implementation before creating child tickets or editing code.

### MS-08 — Devices and services

- Existing ticket owners (candidate mapping): 064,065,066,067,134,135,215,216,217,218,240.
- Required scope: GPU, audio, network/DNS, Wi-Fi, Bluetooth, USB, printers/scanners, cameras, VPN, discovery, sharing, remote access; power/thermal, battery, sleep/hibernate and hardware health.
- Acceptance: Physical hardware matrix, suspend/resume, hotplug, print/scan, network reconnect, thermal and battery tests; expose unsupported hardware.
- State: unqualified; inspect existing implementation before creating child tickets or editing code.

### MS-09 — Adaptive resource engine and gaming

- Existing ticket owners (candidate mapping): 171,188,189,190,191,192,193,233,234,235,236,249,250.
- Required scope: GPU compositor with fallback, dynamic CPU/GPU/RAM/VRAM/I/O/network allocation, pause effects and background work for games, restore afterwards; deterministic policies before AI; older PC optimization.
- Acceptance: Compare identical hardware and game versions against Windows/Linux; report FPS, frame times, idle memory, power, thermals and regressions; no universal superiority claim.
- State: unqualified; inspect existing implementation before creating child tickets or editing code.

### MS-10 — Compute Mesh and continuity

- Existing ticket owners (candidate mapping): 249,253,273,279,285.
- Required scope: Trusted cross-device compute/storage, encrypted universal file access, streaming, synchronization, workspace continuity, phone/tablet contribution, remote memory services and workload delegation without requiring remote desktop.
- Acceptance: Pair/revoke devices; measure latency and bandwidth, recover from disconnects, verify data integrity and isolation; remote RAM not equivalent to local; cross-ISA workloads qualified.
- State: unqualified; inspect existing implementation before creating child tickets or editing code.

### MS-11 — Enterprise and developer ecosystem

- Existing ticket owners (candidate mapping): 252,271,274,136,137,172.
- Required scope: Central management, directory/identity, VPN, policies, audit, deployment, LTS; Windows/Linux/PowerShell command environments, runtimes, SDK, cross-target packaging, containers/VMs, AI coding, documentation, community, support and bug bounty.
- Acceptance: Test fleet enrollment/revocation, offline updates, reproducible builds and cross-target artifacts; validate tenant isolation and policy enforcement.
- State: unqualified; inspect existing implementation before creating child tickets or editing code.

### MS-12 — AI, crypto and sustainable business

- Existing ticket owners (candidate mapping): 251,242,273,284.
- Required scope: Optional local/offline AI, user provider keys, Formalini credits, scoped automation; optional noncustodial wallets/exchange, blockchain verification/node management; free core, optional cloud/marketplace/enterprise services and donations.
- Acceptance: Verify offline operation, consent, cost limits, secrets isolation, transaction confirmation and no custody; no mandatory cloud account or data sales.
- State: unqualified; inspect existing implementation before creating child tickets or editing code.

### MS-13 — Science and quantum research

- Existing ticket owners (candidate mapping): 278,280,281,282,283,284,286,287,288,289,273.
- Required scope: Reproducible scientific environments, CPU/GPU/QPU abstraction, simulation, physical/remote QPU adapters, quantum SDK and experimental math/kernel research; no unsupported quantum advantage or first-OS claims.
- Acceptance: Reproduce numerical results, compare classical baselines, test provider adapters and publish limitations; research never blocks stable release.
- State: unqualified; inspect existing implementation before creating child tickets or editing code.

### MS-14 — Release trust and lifecycle

- Existing ticket owners (candidate mapping): 002,011,083,172,194,195,274.
- Required scope: Signed transactional updates, rollback, offline updates, LTS, license register/SBOM, vulnerability monitoring, public compatibility and benchmark evidence, diagnostics and support.
- Acceptance: Reject tampered updates; simulate power loss; restore previous build; publish license notices, exact test revisions and supported scope.
- State: unqualified; inspect existing implementation before creating child tickets or editing code.
