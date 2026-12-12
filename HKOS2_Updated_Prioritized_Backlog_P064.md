# HKOS2 — Updated execution backlog (Release4 + Patch 064)

**Evidence cutoff:** Patch 064; user reports `pwsh -File scripts/test.ps1` passed. No raw current test logs or per-ticket acceptance receipts supplied. Patch 065 does not exist. This update preserves original requirements, IDs, dependency order and expanded master-specification crosswalk. No ticket is certified closed solely from the suite report.

## Immediate execution policy

1. Reconcile tickets 002-015 against the passing baseline and exact acceptance criteria; do not reimplement working features. Ticket 001 is closed for the current kernel source after the 2026-12-12 validation recorded below. Missing acceptance evidence stays open. This is a parallel qualification lane, not a reason to block unrelated coding.
2. Continue coding at 016 (G01-B). Deliver coherent functional milestones, preferably entire tickets when feasible. Patch 065 must address trusted PCI resource extents and ownership, safe MMIO mapping and interrupt lifecycle; finish bridge routing, ACPI events, battery/thermal/button handling and hardware fallback before closing 016. Do not activate unqualified MSI/MSI-X or claim physical qualification from QEMU.
3. Continue 017 onward in the dependency order below; prioritize storage integrity, networking/DNS, GPU/display and default device drivers as soon as prerequisites allow. Critical safety regressions preempt all lanes.
4. Deliver complete modified/new files with exact project-relative paths in incremental ZIPs against the latest accepted baseline (supersedes older cumulative-ZIP wording); integrate user-facing features into the UI, test, and record evidence. Do not repeat previous files unnecessarily.

## Status accounting

- 290 active entries: 14 implementation/acceptance reconciliation (002-015), 1 current partial implementation (016), 275 not individually reconciled. The latter may already have working code; inspect before implementing.
- 8 additional verification-only entries appended at the end; original acceptance remains mandatory.
- 299 total tracked obligations: 290 active, 1 closed (001), and 8 verification-only. This is a conservative planning register, not a new function-level source audit.

## Current ticket reconciliation (2026-12-12)

Ticket 001 was revalidated against the checked-out source and kernel tests. Its exhaustive `process::Object` mapping and Linux `fstat`/`statx` serialization are complete for the current variants. Kernel unit tests and the freestanding x86-64 kernel build passed. The standard full-build script remains blocked before compilation by access denied on `user/target/release/.cargo-lock`; isolated user, UEFI loader, and BIOS target builds passed, but the fresh isolated user binaries could not be staged into the protected path consumed by the loader build. No QEMU end-to-end fstat run for native Shm/Event handles was performed; the existing Linux runtime fixture covers the console descriptor, while the ABI unit test covers every stat kind. See ticket 001 and `STATUS.md` for exact commands and limits.


## Release4 reconciliation — preliminary source audit

Original 299 tickets; 291 retained in active implementation backlog; 8 moved to a verification-only register. No ticket is newly certified as fully qualified. Original IDs and architecture appendix are preserved. Do not treat moved tickets as release-gate waivers. If a verification fails, reopen its original ID. The audit inspected the repository inventory and selected production paths, test code and historical evidence, not every function. Unannotated tickets are retained pending individual review. Rust and QEMU are unavailable in this environment; no fresh tests were executed. The separately delivered IPC patch was not assumed applied.

## Release contract
First public release = HKOS 1.0 product milestone (independent HKOS2 codebase), not universal compatibility. Supported x86-64 UEFI PCs and Windows-hosted QEMU; VirtualBox is a separate qualification target. BIOS only if qualified. Real desktop, safe persistence, installer, internet, selected native Windows and Linux applications. No Wine or Linux kernel substitution. Foreign writes remain disabled until individually qualified. Full encryption, expanded formats, GPU vendor support and research may follow; this is a proposed prioritization, not removal of requirements.

## Mandatory instructions for every ticket
Read AGENTS.md, DECISIONS.md, STATUS.md, requirements-matrix.json and relevant source before editing. Reproduce the gap; if already fixed, run acceptance tests and record evidence instead of duplicating code. Existing code and historical passes are not fresh qualification. Follow build order user → kernel → loader; use existing scripts and pinned toolchain. Preserve user changes, existing ABI and data. Reuse mature lawful components only after provenance/license review. No destructive physical disk operations without explicit approval; disposable images only. No stubs or fabricated success. UI controls must invoke actual operations; hide/disable unqualified capabilities with explanation. Include terminal/API integration where relevant. Test positive, negative, boundary, failure, permission and regression cases; compile and boot applicable profiles. Update STATUS.md, requirements matrix, compatibility/security docs and exact test commands/results; distinguish skipped tests. Deliver incremental ZIP of complete modified/new files against the latest accepted baseline with project-relative paths; no build outputs. Stop on corruption, panic, failed build or security regression.

## Sources and limitations
Release3.zip, Patch45, Release2 audit and the repository milestone/master plans. The 198 checkbox entries are retained verbatim; audit entries are historical and overlap with gate tickets. The new tickets are explicit follow-up work. No live tracker was supplied; no fresh compilation or full function-level audit performed. The matrix is stale in places (e.g. BIOS); do not infer closure. A missing referenced HKOS_UPDATED_GATE_LIST.md is not reconstructed.

- `Release3.zip` SHA-256 `c99cacee3626df0d4839352fd2522648cc07bf569bcac52dc743490bb520bfca`
- `HKOS_Release3_Patch_45.zip` SHA-256 `a217d55b0d2e6fa96450be92718a4384dfca1507ab11bfd99472b1111c250c3e`
- `HKOS_Release2_Audit_Updated.docx` SHA-256 `30bc13ef6e94a8d65050f86e05a99d150660ce5bdfb5e84e974c2bc347d2f76e`

## Execution order
Lanes are dependency groups, not permission to delay security fixes. Within each lane inspect prerequisites first; parent gates aggregate child tickets and must not trigger duplicate implementations. Release qualification is continuous.

1. Baseline, compilation and test harness - P0, 10/10; 11 active entries (1 closed).
2. Boot, CPU and platform — P0, 10/10; 13 entries.
3. Process, memory and isolation — P0, 10/10; 14 entries.
4. Storage safety and persistence — P0, 10/10; 9 entries.
5. Security and safe networking — P0, 10/10; 8 entries.
6. Initial device and display coverage — P0, 9/10; 19 entries.
7. Installer, updates and recovery — P0, 9/10; 6 entries.
8. Desktop and file operations — P0, 9/10; 33 entries.
9. Internet, services and package runtime — P0, 9/10; 17 entries.
10. Selected Windows and Linux applications — P0, 8/10; 31 entries.
11. Public release qualification and polish — P0, 8/10; 30 entries.
12. Expanded filesystem writes and encryption — P1, 7/10; 14 entries.
13. Broader devices, graphics and compatibility — P1, 6/10; 34 entries.
14. Advanced ecosystem and performance — P2, 4/10; 37 entries.
15. Research — R&D, 0/10; 14 entries.

## Lane 01 — Baseline, compilation and test harness (P0, 10/10)

Dependencies: None; establish exact source hash and last-good preview.

### 001 - NEW-BUILD-01 Resolve non-exhaustive Object match — closed 2026-12-12

- **Source / state:** `kernel/src/linux.rs::object_kind`, `fstat`, and the `statx` descriptor path; `kernel/src/process.rs::Object`; `kernel/src/pure/linux_abi.rs::ObjectStatKind`. Current source is exhaustive and has explicit `Shm` and `Event` arms; there is no wildcard success case.
- **Implementation:** `Shm` reports its object ID and byte size as a regular file; `Event` reports the documented anonymous waitable-object metadata. `fstat` and `statx` both serialize the mapped kind through the shared ABI helpers.
- **Verification:** Focused `object_fstat_and_statx_cover_all_variants` test passed (1/1); full kernel host library suite passed (421 passed, 0 failed, 2 ignored); production kernel binary built for `x86_64-unknown-none`. Isolated userspace release build, UEFI loader compile, and BIOS compile also passed.
- **Limits:** The focused ABI test covers serialization for all nine kinds; QEMU does not currently exercise Linux `fstat` on native Shm/Event handles. The standard `scripts/build.ps1 -Profile debug` stopped before source compilation because access to `user/target/release/.cargo-lock` was denied. Loader build used the existing project user-binary inputs because the fresh isolated outputs could not be copied into the protected `user/target` path. These limits are recorded; no end-to-end runtime claim is made.

### 002 — X-A 

- **Patch 064 status:** Implementation/acceptance reconciliation; suite pass reported, individual acceptance pending.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Reconcile `STATUS.md`, `REQUIREMENTS.md`, machine-readable matrix and source; create a reviewed Git baseline without overwriting user work. Map each ID below to code, test, exact revision, owner, result, evidence, dependency and status.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 003 — X-H 

- **Patch 064 status:** Implementation/acceptance reconciliation; suite pass reported, individual acceptance pending.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Resolve contradictory status records with fresh evidence: the matrix lists BIOS as not implemented while `STATUS.md` reports QEMU BIOS boot; the matrix also describes signals more narrowly than the status report. Record exact build, test environment, date and result for each claim rather than assuming either record is authoritative.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 004 — BUILD-01 Reproducible build

- **Patch 064 status:** Implementation/acceptance reconciliation; suite pass reported, individual acceptance pending.

- **Source / state:** Release2 audit (historical); P — Cargo workspace, build-iso.ps1, scripts/build.ps1, run.ps1; no fresh build.
- **Implementation and acceptance:** Pin toolchain/deps; build BIOS/UEFI on Windows CI; publish hashes and exact source manifest.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 005 — M1-A1 

- **Patch 064 status:** Implementation/acceptance reconciliation; suite pass reported, individual acceptance pending.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Establish a reproducible Windows build, pinned toolchains and existing-source baseline; fix boot-information validation and retain the last known-good preview when a build fails. Package a launchable VM preview with integrity checks, a friendly launcher, README and troubleshooting.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 006 — M1-T1 Persistent Windows test dashboard

- **Patch 064 status:** Implementation/acceptance reconciliation; suite pass reported, individual acceptance pending.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Provide one user-visible, long-lived window for development runs. Show the current release/milestone and gate, the current build or test, elapsed time, live output and explicit queued/running/passed/failed/skipped states. Show a compact milestone overview that distinguishes implementation status from the outcome of the current run. It must remain open after completion or failure until the user closes it.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence.
- **Release4 review:** Dashboard implementation and historical Linux PowerShell selftest exist; Windows acceptance remains.

### 007 — M1-T2 Real output and evidence

- **Patch 064 status:** Implementation/acceptance reconciliation; suite pass reported, individual acceptance pending.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Stream actual build, host-test and QEMU/guest-serial messages as they occur, retaining readable scrollback and searchable saved logs. Identify each test, run and source, include its exit status and failure reason, and distinguish unrun/skipped tests from passes. Display only progress derived from real scheduled/completed steps; do not invent elapsed-time estimates or success indicators.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence.
- **Release4 review:** Dashboard logging exists; verify actual Windows live output and evidence.

### 008 — M1-T3 Viewable HKOS preview

- **Patch 064 status:** Implementation/acceptance reconciliation; suite pass reported, individual acceptance pending.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Offer a clearly labeled, persistent QEMU preview alongside the dashboard so the user can watch boot and interact with the current OS. Keep its window open for inspection after a successful interactive boot, and offer an explicit close/restart. Automated fault tests may still need separate, short-lived or headless QEMU instances; report their lifecycle and results in the persistent dashboard rather than pretending they ran in the interactive preview.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence.
- **Release4 review:** Preview controls exist; real persistent Windows QEMU preview qualification remains.

### 009 — M1-T4 Practical run controls

- **Patch 064 status:** Implementation/acceptance reconciliation; suite pass reported, individual acceptance pending.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Provide start, stop, rerun-failed and open-log controls, plus a clear indication of what is being tested and which VM or disk image is in use. Handle missing dependencies, antivirus or security-tool interference, startup failure, timeout and user cancellation with clear diagnostics; do not disable antivirus or alter its settings. Keep all disk tests confined to designated disposable images.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence.
- **Release4 review:** Dashboard controls exist; Windows cancellation and failure qualification remain.

### 010 — M1-T5 Test the dashboard itself

- **Patch 064 status:** Implementation/acceptance reconciliation; suite pass reported, individual acceptance pending.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Run a successful and a deliberately failed test, a skipped test, a QEMU startup failure and a cancellation; verify live messages, final statuses, persistent windows, scrollback and saved logs match actual process results. Confirm that viewing the preview does not suppress required automated tests and that interactive and unattended testing both remain usable on Windows.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence.
- **Release4 review:** Historical selftest passed on Linux; Windows and real preview not qualified.

### 011 — TEST-01 Regression gate

- **Patch 064 status:** Implementation/acceptance reconciliation; suite pass reported, individual acceptance pending.

- **Source / state:** Release2 audit (historical); P — scripts/test*.ps1, tools/kernel-regressions, qemu-acceptance.
- **Implementation and acceptance:** Run all applicable tests, capture serial logs; fail release on panic, corruption or regressions.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 012 — X-B 

- **Patch 064 status:** Implementation/acceptance reconciliation; suite pass reported, individual acceptance pending.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Re-run host, QEMU, integration and fault tests on the Windows host; preserve logs, screenshot, checksums and skipped/failed tests. Publish honest hardware/application matrices. Physical tests require backup and explicit approval.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

## Lane 02 — Boot, CPU and platform (P0, 10/10)

Dependencies: Lane 1; BootInfo, interrupts and platform contracts.

### 013 — BOOT-01 BIOS/UEFI, SMP

- **Patch 064 status:** Implementation/acceptance reconciliation; suite pass reported, individual acceptance pending.

- **Source / state:** Release2 audit (historical); I — src/, bios/, boot-abi/, arch/smp.rs; historical QEMU and Windows-host boot.
- **Implementation and acceptance:** Repeat 1/2/4/8 CPU tests, low RAM, EFI/BIOS, physical USB.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 014 — BOOT-02 Progress and branding

- **Patch 064 status:** Implementation/acceptance reconciliation; suite pass reported, individual acceptance pending.

- **Source / state:** Release2 audit (historical); P — ui/boot.rs, pure/boot_progress.rs; hardware stages.
- **Implementation and acceptance:** Verify actual readiness, no overlapping text, no fake percentages, logs and fallback.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 015 — G01-A 

- **Patch 064 status:** Implementation/acceptance reconciliation; suite pass reported, individual acceptance pending.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Rerun UEFI/BIOS, ACPI, framebuffer, separate kernel/initramfs, CPU detection, timers, APIC, SMP, panic, genuine double fault and memory-protection tests on Windows QEMU; compare logs to the current source and update the matrix. Confirm no physical disk writes.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 016 — G01-B 

- **Patch 064 status:** CURRENT — partial; Patch 064 baseline; see remaining work below.
- **Remaining:** Trusted BAR extent provider; cross-device resource ownership/conflict detection; safe MMIO mapping; live MSI-X table/PBA access only after authorization; masking, quiescence and cross-CPU interrupt drain; safe activation/shutdown; bridge-local routing and ACPI power/thermal/button coverage; HAL/UI integration, regression and separate physical qualification. Patch 064 only validates supplied extents; no trusted extent provider or live MMIO.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Finish PCI routing behind bridges, ACPI events, battery/thermal/button handling and hardware-specific fallback; qualify physical machines separately. Preserve safe per-CPU exception stacks and halt/report paths.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 017 — G01-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Ship tested live USB image, boot/recovery checklist and hardware matrix; keep ARM64 and Apple platform bring-up as separately tested ports, not an x86 setting.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 018 — G01-D 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Evaluate/reuse [rust-osdev UEFI](https://github.com/rust-osdev/uefi-rs), [ACPI](https://github.com/rust-osdev/acpi), existing `stable-aml` integration and firmware specifications; pin revisions and test port assumptions.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 019 — G01-E 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Harden `BootInfo::valid` and descriptor traversal against address-plus-length and framebuffer-size overflow; validate alignment, descriptor extents and actual accessible mapped ranges before dereferencing. Add malformed-map and overflow tests on both loader paths. Evidence: `boot-abi/src/lib.rs`.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence.
- **Release4 review:** BootInfo overflow and descriptor tests exist; verify actual mapped ranges and both loader paths.

### 020 — G01-F 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Provide architecture-specific PCI configuration, interrupt and memory-mapping foundations on x86-64, then separately on ARM64; verify BAR handling, PCIe capabilities and device discovery in QEMU and on approved physical machines.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 021 — M1-A10 High priority: creator-branded boot

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** When HKOS takes over from the computer's firmware/boot selection, display an original, recognizable HKOS logo with the handwritten-style byline **“by Marco Pascalini”** directly underneath. Keep it legible and proportionate across supported screen sizes, including alongside the floating icons, actual progress bar and live boot terminal. Use original artwork and properly licensed fonts; include an accessible text equivalent and reduced-motion presentation. Verify on the Windows-hosted preview and supported live-USB boot paths. Firmware and third-party boot menus can appear before HKOS and are not assumed to be under HKOS's control.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 022 — M1-A2 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Boot the actual HKOS kernel to login/desktop in Windows-hosted QEMU and from an x86-64 UEFI live USB. Validate keyboard, mouse, storage and display on each published profile; run physical tests only on selected machines and report device-specific limitations.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 023 — M1-A3 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Ship a responsive, branded startup screen driven by real subsystem states: inactive icons, initialization, success/warning/failure, reduced motion and details on request. Progress must reflect real stages; never add fake delays or fabricated percentages.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 026 — M1-A8 High priority: readable controls and failures

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Automatically scroll to the latest messages; allow the user to pause, scroll back, resume live output and toggle a larger detailed view or concise view. Keep the final failure or panic visible and provide a clear way to inspect or save diagnostics. The display must remain responsive if a component fails, and logging must not delay or prevent desktop handoff. Preserve a safe fallback when graphics are unavailable.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 027 — M1-A9 High priority: boot-screen acceptance

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Test actual event ordering and early buffering, scrolling, wrapping, clipping and legibility at low resolutions and 1920×1080; exercise success, warning, failed-device and panic paths, high log volume, concurrent events and reduced-motion mode. Capture a real boot with QEMU and verify the terminal, icons, progress and desktop transition together; repeat on the supported physical display profiles.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

## Lane 03 — Process, memory and isolation (P0, 10/10)

Dependencies: Lanes 1–2; validated syscall and allocation contracts.

### 028 — CORE-01 Scheduler and IPC

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); I — sched.rs, process.rs, ipc.rs, sync.rs; historical SMP/PI/futex tests.
- **Implementation and acceptance:** Stress, priority inversion, exit cleanup, concurrent mixed ABI, starvation tests.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 029 — CORE-02 Memory and GC

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — mm/{frame,heap,paging,vmm,page_cache,pressure,swap}.rs; gc/.
- **Implementation and acceptance:** OOM rollback, TLB shootdown, memory pressure, ASLR/W^X, NUMA and leak tests.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 030 — CORE-03 Interrupts and ACPI

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — arch/{apic,ioapic,hpet,idt}.rs, acpi.rs, aml.rs.
- **Implementation and acceptance:** IRQ/MSI, bridge routing, SCI, power/thermal/battery, physical tests.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 031 — G02-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Verify kernel/user privilege transitions, ABI versioning, syscall validation, process/thread lifetime, preemption, context/FPU/TLS switching, IPC/capabilities, waits, signals, futexes, cleanup and security boundaries under SMP stress and fuzzing.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 032 — G02-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Complete accounting, priority policy and resource quotas; resolve documented NUMA/TLB race limitations and test process failure without kernel compromise.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 033 — G02-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Evaluate [rust-osdev x86_64](https://github.com/rust-osdev/x86_64) and [Rust compiler](https://github.com/rust-lang/rust) components where useful; do not replace the original HKOS kernel with a Linux distribution.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 034 — G02-D 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Enforce a documented process-control policy before `KILL`: authorize same owner or an explicit capability, protect system services, and test unrelated users, descendants and privileged callers. Evidence: `kernel/src/syscall.rs` and `kernel/src/process.rs`. Current initial processes all inherit uid 1000, so multi-user isolation also requires a real identity/session model.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence.
- **Release4 review:** Same-owner/root process_control and host authorization regression exist. Verify protected services and identity/session semantics.

### 036 — G03-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Validate buddy/slab, W^X, demand paging, copy-on-write, page cache, quotas, leak/fragmentation, zero-on-reuse and cross-process isolation under stress.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 037 — G03-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Run real QEMU low-memory reclaim/swap/OOM recovery, corruption and process-isolation tests; resolve huge-page and TLB-shootdown restrictions and test physical NUMA before hardware claims.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 038 — G03-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Complete managed generational GC roots, safepoints, write barriers, remembered sets, finalization policy, cycle handling and pause/throughput measurements; native kernel objects retain explicit ownership.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 039 — G03-D 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Evaluate existing project `gc/` and established language runtime collectors such as [.NET runtime](https://github.com/dotnet/runtime); assess portability and licensing before integration.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 041 — G03-F 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Make partial huge-page unmapping failure atomic, or preallocate all required page-table splits before changing VMA metadata. On allocation failure verify all mappings, accounting and TLB state remain consistent. Evidence: `kernel/src/mm/vmm.rs`.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 042 — G03-G 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Provide pinned, page-aligned DMA allocations, physical/IO virtual mappings, cache coherency and mapping lifetime tracking; test boundary conditions, memory pressure and cleanup on device failure.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 043 — M1-B1 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Complete the process, memory, GC, scheduling and storage capabilities needed by M1; address the outstanding authorization, mapped-file writeback, commit recovery, quota and TCP defects in the gate register. Add fault-injection and cross-process isolation tests.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence.
- **Release4 review:** STATUS reports historical QEMU completion; do not rebuild core wholesale. Reconcile child gates and current tests.

## Lane 04 — Storage safety and persistence (P0, 10/10)

Dependencies: Lanes 1–3; block flush, ownership and recovery contracts.

### 047 — FS-01 HKFS2 (1.0 P0)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — pure/hkfs2.rs, fs/persist.rs; journal/COW, snapshots, quotas; historical tests.
- **Implementation and acceptance:** Full VFS semantics, fsck, power-cut matrix, ownership, disk-full, mount recovery.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 048 — NEW-STOR-01 Storage-backed transfers

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Current conversation / proposed continuation; Unqualified; inspect latest baseline.
- **Implementation and acceptance:** Extend fs::copy_tree_as and persist/VFS interfaces; stream bounded chunks into destination-backed temporary inode, flush and verify before publication; preserve source on failure. Test files larger than RAM, full disk, quota, cancellation, disconnect, reboot and SHA-256 equality.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 049 — NEW-STOR-02 Extended HKFS2

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Current conversation / proposed continuation; Unqualified; inspect latest baseline.
- **Implementation and acceptance:** Retain legacy HKFS2 and extended revision under one filesystem; finish mounted read/write, allocation, extent trees, alternate headers, recovery and reclamation. Test sparse 4/8/12/16 TB images and offsets above 128 GiB, corruption and power cuts. Do not auto-migrate.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 050 — FS-10 Disk management (1.0 P0)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — Drive letters, cached filesystem usage, access labels and Properties; stale-node checks (060)..
- **Implementation and acceptance:** Partition UI, capacities, safe format/mount/eject, explicit destructive confirmation.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 051 — FS-11 Persistence (1.0 P0)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — persist.rs ROOTS only /home and /trash; package payload durability not established.
- **Implementation and acceptance:** Transactional system/package persistence; reboot verifies binaries and status together.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 052 — G04-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Complete and fuzz block layer, partitioning, HKFS2 journaling/COW, mount/unmount, permissions, quotas, snapshots, indexing, trash, recovery, power-cut and backup workflows on disposable images.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 053 — G04-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement USB storage and VirtIO block, device removal safety and foreign-filesystem fallback; qualify Btrfs/XFS capabilities separately.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 054 — M1-B5 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Support safe persistence, browsing and copying of user files; foreign volumes remain read-only until their writes meet existing recovery, interoperability and power-failure gates. Provide backup/restore and clear storage status.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 055 — VB-04 Disk

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — fs/persist.rs, disk_safety.rs: 256 MiB autoformat cap.
- **Implementation and acceptance:** Show 2 GiB blank SATA disk, explicit safe provisioning; never autoformat unknown media.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

## Lane 05 — Security and safe networking (P0, 10/10)

Dependencies: Lanes 1–3; entropy and packet validation before network exposure.

### 056 — G06-D 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Validate every TCP option's full extent against the TCP header before reading it; reject a zero MSS and guarantee output loops make progress. Add checksum-valid malformed option and zero-MSS regression cases and fuzz network input. A truncated MSS option can currently index beyond the packet and panic; a zero MSS can make the transmit loop repeatedly generate empty segments while holding the connection lock. Evidence: `kernel/src/pure/net.rs`, `kernel/src/tcp.rs`.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence.
- **Release4 review:** TCP parser rejects truncated options and zero MSS; tests exist in pure/net.rs. Retain fuzzing and transmit-loop progress qualification.

### 057 — G06-E 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Validate reset sequence numbers and handshake state, implement proper zero-window behavior, and use unpredictable initial sequence numbers and collision-safe ephemeral ports; test forged resets, window reopening, sequence wrap and retransmission. Evidence: `kernel/src/tcp.rs`.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence.
- **Release4 review:** RST and zero-window implementation and tests exist; collision-safe ports and complete sequence/retransmission acceptance remain.

### 058 — G07-D 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Define fail-closed entropy semantics for user-facing random bytes and secrets. Test hardware-source failure, reseeding failure, initialization and repeated boots; avoid treating deterministic timing alone as proven cryptographic entropy. Evidence: `kernel/src/random.rs`, `kernel/src/syscall.rs`.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence.
- **Release4 review:** random.rs key_material/try_recover and historical GETRANDOM EAGAIN behavior exist; verify failure injection and degraded opt-in semantics.

### 059 — CORE-04 Security

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — audit.rs, pure/authorization.rs, process.rs, SECURITY.md.
- **Implementation and acceptance:** Threat model, syscall fuzzing, cross-user access, privilege boundaries, secure RNG.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 060 — CORE-05 Account isolation

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — ui/login.rs, pure/login.rs; STATUS.md reports home path/ownership gaps.
- **Implementation and acceptance:** Per-user desktop paths, persisted ownership, password policy and multi-user reboot tests.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 061 — G07-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement secure boot chain, signed updates/rollback prevention, TPM and recovery, capability permissions, least privilege, sandbox, audit, ASLR/NX/W^X and safe entropy failure.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 062 — G07-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Evaluate existing RustCrypto dependencies and [RustCrypto](https://github.com/RustCrypto), [rustls](https://github.com/rustls/rustls), and [TUF](https://github.com/theupdateframework/specification); verify feature flags, licenses and trusted upstream releases.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 063 — M1-B2 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Provide working local accounts/login, user data ownership, permissions, trustworthy random generation, process isolation, protected services and a clear security model. Include audited crypto and signed updates. Offer full-disk encryption in M1 only when recovery and integrity behavior are implemented and tested; clearly report its availability.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence.
- **Release4 review:** STATUS reports historical completion but explicitly notes per-user desktop paths and directory ownership gaps; retain.

## Lane 06 — Initial device and display coverage (P0, 9/10)

Dependencies: Lanes 2–3; safe DMA, IRQ and block interfaces.

### 064 — DRV-02 Virtual graphics

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — virtio_gpu.rs, display.rs.
- **Implementation and acceptance:** VBox/VMSVGA, VMware, VirtIO acceleration, resize, cursor, multi-monitor.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 065 — DRV-03 Storage controllers

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — ahci.rs, nvme.rs, block.rs, xhci.rs.
- **Implementation and acceptance:** AHCI/NVMe/IDE, 4Kn, queueing, TRIM, removable media, fault recovery.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 066 — DRV-04 Audio

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — PC speaker effects, hardware detection.
- **Implementation and acceptance:** HDA/AC97/USB/HDMI, PCM mixer, capture, per-app volume, latency tests.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 067 — DRV-06 Device Manager

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — PCI inventory and desktop reports.
- **Implementation and acceptance:** Actual driver binding, errors, safe enable/disable, update and rollback.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 068 — G05-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Build a driver broker and native ABI with per-device matching, resource arbitration, IOMMU/DMA isolation, interrupt routing, hotplug, power, signing, crash recovery and rollback. Allow native, Linux-ported and Windows-compatible drivers on different devices concurrently; never bind conflicting drivers to one device without a defined filter/share model.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 069 — G05-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Port Linux drivers individually or develop version-specific shims; assess Windows WDM/KMDF/UMDF compatibility separately. Test actual device/version/architecture combinations and licensing. Arbitrary binary drivers cannot be assumed portable; preserve safe fallback and explicit unsupported status.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 070 — G05-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Complete PCIe, USB hubs/storage, VirtIO devices, GPU/audio/input/network, Wi-Fi, Bluetooth, printers, cameras and power across a published device matrix. Test fault isolation, DMA and physical hardware.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 071 — G05-D 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** For NVIDIA CUDA assess [NVIDIA open GPU kernel modules](https://github.com/NVIDIA/open-gpu-kernel-modules), required matching firmware/user-space components and vendor terms; a Linux module alone is insufficient on HKOS. Independently validate CUDA runtime/toolkit redistribution, GPU/architecture support and actual compute tests. Assess AMD/Intel GPU stacks and appropriate vendor APIs with equivalent rigor.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 072 — G05-E 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement separate driver domains with a broker arbitrating a single device owner, DMA mappings and interrupts. Build Linux source-driver adapters against a pinned kernel API subset and a separately versioned NT driver environment; use test devices before GPU/storage. Concurrent families means different devices can run simultaneously, not that two drivers can freely control the same hardware. Windows driver signing, kernel ABI differences, proprietary firmware and vendor redistribution may prevent some drivers from working.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 073 — G05-F 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Inventory NVIDIA, AMD, Intel and virtual display PCI functions, subsystem IDs and topology; report detected versus driver-bound versus accelerated separately. Initial vendor identification is present in `kernel/src/pure/gpu.rs`; subsystem identity, topology, hardware verification and driver binding remain open.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 074 — G05-G 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement device ownership, PCI BAR reservation, safe MMIO, bus mastering controls, MSI/MSI-X routing, interrupt synchronization, hotplug and reset. Verify competing drivers cannot bind the same function and resources unwind after failed probe.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 075 — G05-H 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement and verify IOMMU DMA isolation (Intel VT-d, AMD-Vi and separately ARM SMMU as applicable), device groups and interrupt remapping. With unavailable isolation, apply an explicit restricted fallback policy; do not silently claim isolation.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 076 — G05-J 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement and test the selected Linux-compatible primitives in dependency order: object/lifetime management, allocation, synchronization and wait queues, workqueues/timers, PCI, interrupt handling, DMA/IOMMU and character-device/user-memory interfaces. Validate each against small representative drivers before attaching the GPU driver; do not assert general Linux module binary compatibility.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 077 — G05-M 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** If existing Linux kernel code cannot be reused or ported appropriately, implement HKOS-owned Linux kernel API compatibility for selected, versioned source drivers. Cover device and driver lifecycle, memory allocation, synchronization, workqueues, timers, PCI, interrupts, DMA/IOMMU, firmware, user-copy and error semantics. Validate each interface with differential tests and real selected drivers; fail unsupported calls explicitly.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 078 — M1-C4 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement working multiple monitors, resolution changes, scaling and moving windows between displays on the published supported display configurations. Exercise at least two virtual displays and a separately qualified physical setup; use 1920×1080 as the preferred live default when the display supports it, with a safe auto-detected fallback.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 079 — UI-05 Display and accessibility

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — ui/fb.rs, drivers/display.rs, pure/typography.rs.
- **Implementation and acceptance:** DPI, multi-monitor, keyboard access, screen reader, localization, screenshot tools.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 080 — VB-01 Graphics

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — drivers/display.rs: DISPI requires matching firmware base/format/size/stride; VirtIO 2D.
- **Implementation and acceptance:** Safe PCI VRAM mapping, mode readback/rollback, VBoxSVGA/VBoxVGA and VMSVGA; resize and 1024×768 tests.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 081 — VB-03 Audio

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — ui/sound.rs PC speaker; PCI audio report, amber tray.
- **Implementation and acceptance:** AC97/HDA PCM playback/capture, volume/mute; truthful tray.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 082 — VB-05 USB

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — drivers/xhci.rs BOT/UAS, port changes; no OHCI/EHCI driver identified.
- **Implementation and acceptance:** Implement OHCI/EHCI/UHCI, enumerate HID/storage, safe eject and hotplug.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

## Lane 07 — Installer, updates and recovery (P0, 9/10)

Dependencies: Lanes 4–6; durable storage and signature verification.

### 083 — CORE-07 Updates

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — pure/update.rs, updater.rs, tools/hkupdate; historical signed manifest tests.
- **Implementation and acceptance:** Verify boot-slot selection, rollback, anti-downgrade, signed key rotation and UI progress.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 084 — CORE-08 Installer

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — pure/installer*.rs, tools/hkinstall, mkliveusb, fs/persist.rs.
- **Implementation and acceptance:** Live USB, dual boot, shared ESP, explicit consent, preserve existing partitions, recovery.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 085 — G11-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Create simple bootable USB creator, live offline desktop and installer, persistent live option, hardware preflight, safe target selection with serial/capacity/system-disk protection, backup warnings and explicit destructive confirmation.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 086 — G11-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement partition previews, dual boot, encrypted installation, recovery media, updates/rollback and accessibility; test clean and existing-OS disk images, interrupted installs and signature rejection before hardware use.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 087 — G11-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Evaluate [Calamares](https://github.com/calamares/calamares) and [Ventoy](https://github.com/ventoy/Ventoy) as references/possible ports, with dependency, GPL and boot-chain review; neither automatically supports HKOS.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 088 — M1-A4 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Provide a beginner-friendly installer with live trial, device identity and capacity, a suggested partition layout, advanced edits, validation, an explicit final destructive confirmation, and a recovery path. First test on disposable disk images and interruption cases. Reuse an existing installer or partitioning component if its port and license are suitable.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

## Lane 08 — Desktop and file operations (P0, 9/10)

Dependencies: Lanes 3–6; VFS, input and display contracts.

### 090 — NEW-EXP-01 Multi-selection and batch copy

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Current conversation / proposed continuation; Unqualified; inspect latest baseline.
- **Implementation and acceptance:** Extend kernel/src/ui/desktop.rs existing file_clipboard, desktop_selected, file_drag and transfer worker; implement Ctrl+A, Ctrl/Shift-click, marquee, keyboard focus, multi-item clipboard and drag. Queue batches without dropping items; report partial failure and preserve permissions. Test Explorer, desktop, folder and drive targets, session lock and small resolution.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 091 — NEW-EXP-02 Cut, conflict resolution and undo

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Current conversation / proposed continuation; Unqualified; inspect latest baseline.
- **Implementation and acceptance:** Use existing transfer worker; same-volume atomic rename when supported; cross-volume copy, durable flush, hash verification then source removal. Replace/skip/keep both/apply all, cancel, undo only if safe, target highlighting. Never delete source after partial copy; test conflict, disconnect and crash.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 092 — G09-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Deliver a visually distinctive, polished, responsive desktop: compositor, fonts, input, window management, animations, themes, wallpaper, screensavers, original sounds and effects; software fallback and automatically reduced effects for low-end hardware. Test usability, not just screenshots.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 093 — G09-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement multi-monitor/mixed-DPI, snap, virtual desktops, live previews, drag between monitors, color, accessibility, keyboard/assistive input and localization; test screen reader and old/new hardware profiles.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 094 — G09-E 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Bring up the graphics path and display modesetting, buffer management and synchronization, then Vulkan/OpenGL on the selected GPU. Verify presentation, multiple displays, suspend/resume, device reset and software fallback. Evaluate [Mesa/Nouveau](https://docs.mesa3d.org/drivers/nouveau.html) separately from NVIDIA's driver and never bind both to the same device simultaneously.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 095 — G10-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Finish Start/search/taskbar/tray, desktop icons, context menus, notifications/calendar, settings, clipboard, drag/drop, virtual workspaces and familiar shortcuts with original assets and accessible design.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 096 — G10-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Complete graphical file manager, previews, thumbnails, associations, archives, storage usage, safe Windows/Linux volumes, network shares, trash, file transfer and search; test permissions, accessibility, localization and recovery.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 097 — G10-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement creator credit, opt-in browser channel links and donation pathways per X-E; no misleading default application or paid service.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 098 — G10-D 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Evaluate [libarchive](https://github.com/libarchive/libarchive), [AppStream](https://github.com/ximion/appstream) and accessibility components; port only after API, privilege and license review.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 099 — M1-C1 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Deliver an original, cohesive HKOS visual identity: custom colors and artwork, beautiful icons, lighter high-contrast palettes, modern shiny bars with restrained shadows, high-quality typography, wallpapers, themes and consistent sounds. Maintain accessible contrast, reduced motion and a fast fallback for low-end systems. Follow the earlier Windows XP-inspired familiarity without copying proprietary assets.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 100 — M1-C10 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Separate desktop/session services, launcher, taskbar, file manager, settings, notification service, window manager and compositor from the kernel where practical. Migrate the existing in-kernel desktop incrementally without discarding working boot paths. Define versioned IPC for surface creation, damage, input, window metadata, notifications, settings and accessibility. Use authenticated caller identity, capability-scoped handles, bounded queues and validated dimensions/strides. The compositor owns presentation and focus; clients cannot read other surfaces or inject input without explicit authorization. Use a retained scene graph or equivalent, clipping, occlusion, dirty-region rendering, buffer lifecycle and synchronization, with a reliable software framebuffer backend. Supervise shell services, preserve app processes when the shell restarts, recover window metadata and settings atomically, and offer safe-mode recovery after repeated crashes. Keep a single source of truth for theme and session configuration. Document APIs, threading, ownership, failure modes and dependency order.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 101 — M1-C11 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Place My Computer, My Documents and My Network vertically at the top-left; place Recycle Bin at the bottom-right above the taskbar by default (this refines the existing C3 ordering, not its required entries). Other shortcuts occupy remaining grid cells. Support single selection, multi-selection, rubber-band selection, keyboard traversal, rename, drag/drop, snap-to-grid, automatic arrangement, sorting, icon size and label visibility. Persist positions per user and display; recover off-screen icons after monitor removal. Desktop context menu exposes view, sort, refresh, new folder/shortcut, paste, wallpaper, themes, display settings, extend/duplicate and widgets. Desktop may show files and folders, not only launchers. Support Show Desktop and restore previous windows. My Network reports real connectivity, interfaces and supported shares rather than stale implementation messages. Widgets are optional and removable: clock, calendar, notes, CPU/GPU/RAM/storage monitor and weather only with a real opt-in data source. No advertisements or mandatory news feeds.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 102 — M1-C12 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Default to a two-column launcher: favorites/recent applications and All Applications on the left; Computer, Documents, Downloads, Network, Settings and Help on the right; account, lock and power actions at the bottom. Include categorized application tree, pinned apps, recent documents with privacy controls, drag-to-pin/reorder, keyboard navigation and optional grid/dock layouts. Search apps, files, settings, actions and supported metadata from one field; rank exact matches first, then prefixes and relevant results, support synonyms and typo tolerance. Show result type, path and source; open, reveal or invoke a supported action. Local search must work offline and enforce caller permissions at indexing and query time. Allow indexing exclusions, pause, rebuild and deletion of history. Search commands must not execute destructive operations without explicit confirmation. Launcher opens from keyboard or click, closes on Escape or outside click, and restores focus correctly. Optional live tiles use actual application data, never simulated status.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 103 — M1-C13 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Provide a bottom taskbar by default with Start, pinned/running apps, active indicators, tray and clock. Support top/bottom/left/right placement, left/center alignment, size, labels, grouping, ungrouped windows, drag reorder, auto-hide, floating or edge-attached styles and optional dock magnification. Distinguish pinned, running, active, minimized and attention states without relying on color alone. Hover previews show actual live window content where permitted; offer Peek, close and switch actions, grouped previews and privacy masking. Jump Lists expose recent files and registered app actions. Show genuine progress for transfers/downloads and meaningful unread badges. Tray supports overflow, network, volume, battery, removable devices, security and updates using actual service state. Clock opens calendar; quick settings provide supported toggles. Per-monitor taskbars can show local windows or all windows. Avoid stealing focus when notifications or background apps appear.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 104 — M1-C14 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Support move, resize from all edges/corners, minimize, maximize, restore, close, fullscreen, always-on-top, keyboard window menu, Alt+Tab, Show Desktop and focus policies. Keep windows reachable after display changes; remember geometry with scale-aware clamping. Provide edge snapping, maximize-button layout chooser, two/three-column and quadrant layouts, main-plus-sidebar, custom tiling zones and optional automatic tiling. Support tabbed groups for compatible windows, picture-in-picture for supported media, window rules, optional roll-up and visual overview of windows/workspaces. Virtual desktops support names, reorder, move windows, per-workspace wallpaper and keyboard/gesture navigation. Offer saved workspace templates restoring app launches and layout; restore document/app state only through supported APIs, never pretend arbitrary process state is saved. AI grouping suggestions are opt-in and previewed; deterministic grouping works offline without AI. Support drag across monitors, extend/duplicate, mixed DPI and display orientation with timed rollback for unsafe mode changes.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 105 — M1-C15 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Provide Home, Desktop, Documents, Downloads, Pictures, Music, Videos, Computer, Network and Trash navigation; favorites, breadcrumbs, editable address bar, back/forward/up, tabs, split/dual-pane, icon/list/details/column views and sortable configurable columns. Show drive letters C/D/E as stable user-friendly aliases for authorized volumes including Linux filesystems, alongside filesystem type, label, capacity, free space and mount state; do not confuse aliases with physical device identity. Display read-only/dirty/hibernated/unsupported volumes clearly. Implement create, copy, move, rename, delete, trash/restore, properties, associations, Open With, bulk rename with preview, file comparison, duplicate detection, metadata/tags, archive browsing/extraction and previews/thumbnails for qualified image/video/PDF/document/code formats; 3D previews only for tested decoders. Space opens Quick Look. Transfer manager shows real bytes, speed, conflicts, pause/resume where safe, cancel, retry and error details; use atomic destination publication where supported. Undo only reversible operations; permanent deletion requires confirmation. Handle network shares, removable devices, safe eject, permissions, file history and backup/restore. Secure deletion must disclose SSD/COW limitations. Sandbox thumbnail/archive parsers, prevent path traversal and decompression bombs, and never bypass foreign-volume write gates. Semantic search is optional and permission-scoped.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 106 — M1-C16 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Use stable, complete contextual menus for desktop, files, folders, drives, windows and taskbar. Common actions remain in predictable positions: Open, Open With, Preview, Cut, Copy, Paste, Rename, Delete, Compress, Share, Properties; show relevant shortcuts and disabled reasons. Extension actions are scoped and sandboxed; optional AI actions never replace ordinary commands. Menus open promptly, fit the screen, support submenus, arrows, type-to-select, Escape and outside-click dismissal. Clipboard supports text, images and file references, cut/copy state, optional searchable history and pinning, clear history and sensitive-content exclusions. Cross-personality clipboard and drag/drop use validated MIME/data contracts and permission checks. Provide drag previews, valid/invalid target feedback, copy/move modifiers and cancellation. Never silently upload clipboard contents.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 107 — M1-C17 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** One searchable Settings application covers display, appearance, sound, network, Bluetooth/devices, accounts, security/privacy, storage, power, accessibility, input, updates, gaming and optional AI. Group settings logically, provide breadcrumbs, search synonyms, inline help, apply/revert/defaults and administrative authorization where needed. Unsupported controls are absent or explicitly labeled unavailable with reason. Quick controls expose real volume, brightness where supported, network, battery, focus mode and display switching. Notification center groups by app/time, supports dismiss, history, actionable buttons, per-app permissions, quiet hours, do-not-disturb and priority alerts. Do not expose private message content on lock screen by default. Calendar supports local date/time and events where implemented. System dialogs use consistent confirmation and error patterns with actionable recovery. Updates expose actual progress, signed source, schedule, rollback and restart requirements.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 108 — M1-C18 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement a modular animation engine with interruptible, time-based transitions independent of frame rate. Default effects: hover/press feedback, menu fade, window open/close fade-scale, minimize toward taskbar, maximize/restore, snap preview and placement, shadows, live thumbnails, workspace slide, overview, drag/drop feedback, notification slide and real progress indicators. Optional effects: Genie/Magic Lamp-like minimize, dock magnification, Flip-3D-like switcher, desktop cube, wobbly windows, workspace zoom, elastic scroll, touch ripple, particles, animated wallpaper, dynamic lighting and glass/refraction-like materials. Use original implementations and names where appropriate. Provide per-effect enablement, speed/intensity and preview. Software rendering must support core transitions; expensive effects are capability-gated and may use simpler visual equivalents. Never fake hardware acceleration. Target durations: button 50–100 ms, menu 100–150 ms, tooltip 150–250 ms, window open 150–220 ms, minimize/maximize 180–250 ms, workspace/overview 200–300 ms, optional complex effects 300–450 ms. Reduced motion disables spatial movement and nonessential animation; reduced transparency uses opaque contrast-safe surfaces. Avoid blocking input, excessive flashes and continuous idle redraw.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 109 — M1-C19 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Compose a coherent original HKOS sonic signature with a short melodic motif and related variations. Supply event sounds for power-on where audio is initialized, boot complete, login/logout, shutdown, USB connect/disconnect, notification, message, warning, critical error, transfer completion, screenshot, trash empty, update completion, low battery, security alert and optional achievement. Use short, non-startling sounds, distinguish severity, avoid repetitive noise, normalize loudness and prevent clipping. Provide Signature, Classic, Professional, Futuristic, Nature, Gaming and Silent schemes; individual event selection, preview, volume, mute and restore defaults. Respect quiet hours and accessibility alternatives. Never delay boot/shutdown waiting for audio; missing audio driver means truthful silent fallback. Preserve asset licenses and original source/project files.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 110 — M1-C2 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Provide a usable login, desktop, taskbar/start launcher, system tray, notifications, search, settings, app switching, window move/resize/snap, context menus, clipboard, drag/drop, virtual workspaces and familiar keyboard shortcuts. Every visible control must perform its stated function.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 111 — M1-C20 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Ship Signature Glass (default), Classic Friendly (warm, colorful), Elegant (dock-oriented), Cyber (dark accent lighting), Performance (low-resource), Productivity (tiling/dense), Gaming (controller-friendly launcher where supported) and Touch (larger targets and gestures on qualified input). Profiles are declarative combinations of window decorations, material, taskbar position/grouping, launcher layout, icons, typography, density, sounds, wallpaper, widgets, cursor, motion and accessibility; not just wallpaper changes. Allow independent overrides, preview, apply, reset, import/export and per-user persistence. Support static/slideshow wallpaper, optional video/dynamic wallpaper and screensavers with resource limits. Theme packages must be data-only by default, schema-validated, size-limited and unable to execute code. Provide local theme gallery and import/export in M1; online marketplace requires separately secured publishing/moderation infrastructure. Preserve accessibility overrides across theme changes. Safe mode can reset a broken theme without losing documents.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 112 — M1-C21 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Extend M1-A3/A6–A10 without replacing their live terminal requirements. Use original HKOS logo and creator byline, real progress and inactive subsystem icons that animate only during actual initialization, then become stable and visibly ready. Show pending/initializing/ready/degraded/failed states for kernel, memory, storage, graphics, audio, network, security and desktop; handle parallel initialization and unknown-duration stages honestly. Maintain bounded real event log, concise/detail modes, pause/scroll and diagnostics. Login/lock screen offers user selection, avatar, password/PIN where securely implemented, supported biometrics only after qualification, keyboard layout, accessibility, network status and power actions. Never leak secrets in boot or login logs. Provide smooth desktop handoff, lock/unlock, switch user and logout with session isolation. Shutdown explains actual pending writes, apps and updates; allow cancellation where safe and never claim completion before durability. Installer uses the same visual identity, clear steps, actual progress and destructive confirmation.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 113 — M1-C22 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement keyboard-only access to all core workflows, visible focus, logical traversal, semantic accessibility tree, names/roles/states, screen reader integration, text scaling, magnifier, high contrast, reduced motion/transparency, color-vision-safe status, sticky/filter keys, on-screen keyboard and visual alternatives to sound. Support mouse, keyboard and qualified touch/controller input; gestures for overview/workspaces, scrolling and pinch where supported. Provide Windows-familiar shortcuts by default (Win, Win+E, Win+D, Alt+Tab, Alt+F4, Ctrl+C/V/X/Z, F2, Delete), optional macOS-style mappings and Linux conventions without conflicts. Allow remapping and reset; reserve secure shortcuts. Use scalable layouts, Unicode, locale-aware dates/numbers, translation resources and RTL testing. Use WCAG 2.2 AA contrast and interaction principles as a design benchmark, not an automatic desktop compliance claim; target 4.5:1 normal text, 3:1 large text and meaningful control boundaries.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 114 — M1-C23 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Provide Safe (software/solid), Lightweight (minimal motion), Balanced (shadows/limited blur), Premium (qualified acceleration/glass) and Enthusiast (optional advanced effects) rendering profiles. Detect CPU/GPU/RAM/display capabilities and choose conservative defaults with manual override and rollback. Budget textures, thumbnails, caches, animations and widget refresh; stop hidden/occluded work where safe, throttle on battery/thermal pressure, and prioritize foreground input. Support native refresh rates and independent scaling on qualified displays; target 1920×1080 live default with safe fallback, test low resolutions and high DPI; 4K/8K only when supported. Proposed targets on documented reference hardware: common input-to-visible response under 50 ms, menu response under 100 ms, cached search under 100 ms, 16.67 ms frame budget at 60 Hz and 8.33 ms at 120 Hz, lightweight shell 150–300 MB and balanced 300–600 MB incremental memory, idle CPU below 1% on modern reference hardware. Measure rather than assert; define process boundaries, workload, sampling and p50/p95/p99. Publish actual results and approved deviations; do not silently lower targets.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 115 — M1-C24 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Deliver local universal command palette, workspace snapshots/templates, visual clipboard history, searchable notifications, device dashboard, task manager and permission dashboard. Task manager shows actual per-process CPU/RAM/disk/network and GPU where counters exist, process tree, app identity, resource limits and authorized start/terminate actions; distinguish unavailable metrics from zero. Permission dashboard shows actual sandbox boundaries, grants and supported access history, with revoke controls. Add visual automation for a small set of deterministic local actions with preview, permissions, cancellation and audit. Provide universal preview and local file sharing where supported. Offer optional AI-assisted settings search, semantic file search and workspace suggestions through a narrowly scoped provider interface; basic shell functionality never requires AI, network, subscription or API key. Any enabled provider must protect keys, require consent for external data, enforce spending limits and resist untrusted content instructions. Full local model ecosystem, remote collaboration, phone pairing and distributed services remain later qualifications; do not expose fake working controls. Provide gaming focus mode and controller launcher only for qualified input/apps, without claims of universal game compatibility.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 116 — M1-C3 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Place My Computer, My Documents and My Network vertically at top-left, Recycle Bin at bottom-right, and other apps in remaining grid positions, as specified in M1-C11. Make the file manager support common file operations, search, previews where available, trash and access to supported disks.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 117 — M1-C9 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Create a distinctive HKOS visual language with optimistic, humanistic colors, tactile controls, layered surfaces, restrained glass, meaningful shadows and recognizable full-color icons. Default to a modern Windows-7-like spatial structure without cloning its artwork. Use semantic design tokens for colors, spacing, typography, elevation, borders, corner radii, focus, opacity and motion. Provide light and dark variants, accent selection, scalable vector icons with raster fallback, consistent text hierarchy, visible button boundaries, disabled/hover/pressed/selected/focused states and predictable dialog layouts. Use readable fonts with licensed fallback for multilingual text, bidirectional layout and complex shaping. Avoid excessive flatness, illegible glass, gratuitous gradients and generic monochrome icons where color aids recognition. Provide original wallpapers, lock-screen art, cursors, screensavers and logo assets. Maintain creator attribution per M1-C8. Build a component gallery demonstrating every state at multiple scales; use the same toolkit in native shell applications and installer where feasible. Foreign applications may retain their own client-area styling; do not promise to restyle arbitrary binaries.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 118 — UI-01 Desktop shell

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — ui/desktop.rs, pure/workspaces.rs, appearance.rs, theme.rs.
- **Implementation and acceptance:** Start, taskbar, tray, icons, menus, virtual desktops; all actions work at 1024×768 and high DPI.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 119 — UI-02 File Explorer

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — Live bounded FAT reads/copy-out, metadata refresh and access labels (012–019, 065); foreign mutations disabled..
- **Implementation and acceptance:** Copy/move/rename, thumbnails, progress/ETA, drag/drop, safe permissions and errors.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 120 — UI-03 Process Manager

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — pure/taskmgr.rs, ui/desktop.rs.
- **Implementation and acceptance:** Desktop/taskbar menu, Ctrl+Shift+Esc, CPU/RAM/GPU/I/O actual metrics, safe kill.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 121 — UI-04 Terminal and input

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — console.rs, linux_tty.rs, pure/keymap.rs, drivers/ps2.rs.
- **Implementation and acceptance:** ANSI/UTF8, PTY, mouse, clipboard, Windows/Linux shortcuts; MC with subshell and resize.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 122 — VB-06 Desktop/login

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — ui/desktop.rs, ui/login.rs; pins and live-session changes.
- **Implementation and acceptance:** Compare QEMU/VBox screenshots; all pins, correct aspect, branded login, responsive layout.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

## Lane 09 — Internet, services and package runtime (P0, 9/10)

Dependencies: Lanes 4–7; validated network and persistence.

### 123 — CORE-06 Services and recovery

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — process.rs, panic.rs, updater.rs; no general isolated service supervisor verified.
- **Implementation and acceptance:** Restartable services, watchdogs, crash containment and diagnostic bundles.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 124 — G06-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Complete TCP client/server, UDP, IPv4/IPv6, sockets, DHCP, DNS, routing, firewall, reconnect and diagnostics; fuzz packets, test conformance, isolation and measure latency/throughput.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 125 — G06-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Add Wi-Fi, Bluetooth, VPN, proxy, captive portal, TLS/certificate validation and user configuration using audited components; no silent network access.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 126 — G06-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Evaluate [smoltcp](https://github.com/smoltcp-rs/smoltcp) and [rustls](https://github.com/rustls/rustls) against kernel/user-space requirements, supported protocol coverage and licensing.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 127 — G08-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Build service supervision, dependency ordering, restart/backoff, audit/logging, opt-in crash reports, resource accounting, locale/time/accessibility/settings, transactional updates, backup and recovery; verify offline boot and failed-update rollback.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 128 — G08-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Provide out-of-box signed repository catalog and dependency solver for HKOS-native packages and compatible Debian/Ubuntu packages in isolated Linux personalities; distinguish architecture, ABI, package scripts, runtime dependencies and licensing. Direct repository access is not equivalent to compatibility. Do not execute arbitrary maintainer scripts with unrestricted privileges.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 129 — G08-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Provide curated free Windows applications where redistribution is allowed, plus user-supplied EXE/MSI installation in isolated prefixes. Review repository and application terms; never bundle proprietary binaries without rights.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 130 — G08-D 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement update tracking/scheduling, upstream provenance, rebootless service replacement where safe, staged kernel/driver updates, signatures, rollback and user consent as X-D. Evaluate [APT](https://salsa.debian.org/apt-team/apt), [libsolv](https://github.com/openSUSE/libsolv), [Flatpak](https://github.com/flatpak/flatpak) and [TUF](https://github.com/theupdateframework/specification); each needs platform/ABI and license assessment.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 131 — G08-E 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Package driver, firmware and matching user-space components as version-locked, signed sets with SBOM, notices, provenance, update compatibility checks, scheduled installation and rollback. Verify redistribution rights; reboot when an active kernel component cannot safely be replaced.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 132 — M1-B3 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Supply reliable internet connectivity on the initial supported virtual/physical network devices, DNS, IPv4/IPv6 as supported, TLS and clear settings/diagnostics. Validate downloads and malicious or malformed inputs. No claim of universal Wi-Fi or Bluetooth drivers.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence.
- **Release4 review:** STATUS reports QEMU networking completion; verify current acceptance and physical coverage.

### 133 — M1-B4 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Ship a simple package/update interface with signed native updates, rollback, accessible progress, manual and scheduled updates, and explicit restart/reboot when required. Provide Debian/Ubuntu repositories using separately managed archive keys, architecture/dependency resolution and isolated package execution, including a safe policy for maintainer scripts. Support a published, tested package set; extraction alone is not installation or execution.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 134 — NET-01 Wired networking

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — net.rs, tcp.rs, linux_net.rs; E1000/RTL8139/VirtIO/PCnet.
- **Implementation and acceptance:** DHCP renewal, IPv4/IPv6, DNS, TCP loss/reset, TLS, firewall, adversarial packet tests.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 135 — NET-02 Settings and tray

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — pure/netcfg.rs, ui/desktop.rs.
- **Implementation and acceptance:** Show actual driver/link/IP/DNS; reconnect, manual config, no misleading status.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 136 — PKG-01 Debian packages

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — user/src/bin/hk.rs, pure/debpkg.rs, ui/programs.rs.
- **Implementation and acceptance:** Signed indexes, dependencies, scripts under isolation, rollback, persistence; MC and real apps.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 137 — PKG-02 Native packages

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — pure/hkpkg.rs, tools/hkdata, package scripts.
- **Implementation and acceptance:** Signed package transaction, dependency/version conflict handling, remove/repair.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 138 — VB-02 Network

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); E — drivers/pcnet.rs and nic.rs; 059 START flag correction.
- **Implementation and acceptance:** PCnet II/FAST III, E1000 variants, VirtIO; DHCP/DNS/HTTPS and link recovery in VBox NAT/bridged.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 139 — X-D 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Package manager tracks native packages, compatibility runtimes, drivers, upstream versions/revisions, patches and dependencies. Discover signed releases/advisories, show update details, support manual, automatic and user-scheduled updates, offline packages, metered networks, rollback and health checks. Hot-reload/restart isolated services when safe; explain and schedule reboot when kernel, active drivers or ABI changes require it. Never promise all updates are rebootless. Use signed, expiring, rollback-resistant metadata and pinned trust roots; do not install arbitrary upstream commits without review. Candidate: [The Update Framework](https://github.com/theupdateframework/specification).
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

## Lane 10 — Selected Windows and Linux applications (P0, 8/10)

Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

### 140 — COMP-01 HKCompat (1.0 P1)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — tools/compatibility/QUALIFICATION.md; no complete GUI inventory verified.
- **Implementation and acceptance:** UI import diagnostics, per-app status, missing dependencies, crash reports; publish versioned matrix.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 141 — G12-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Deliver stable versioned native ABI, ELF loader/dynamic linker, libc/POSIX subset, terminal/shell, debugger, SDK, package manifests, graphics/audio/network APIs and documentation. Compile/run sample apps and conformance suites.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 142 — G12-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Provide isolated runtimes and right-click Run Project for PHP/Composer/Laravel, Python, Node/React, Java, .NET, Rust, C/C++, Go and feasible Swift, local databases/services, HTTPS, logs and debugging; version pinning, permissions and dependency cleanup.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 143 — G12-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Evaluate [LLVM](https://github.com/llvm/llvm-project), [Rust](https://github.com/rust-lang/rust), [.NET runtime](https://github.com/dotnet/runtime) and [Python](https://github.com/python/cpython); each requires HKOS platform ports and licensing review.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 144 — G13-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement ELF32/64, loader/linker, Linux syscall personalities, signals/futex/epoll/mmap, proc/sys, libc and dynamic library ABI, packages, permissions and architecture-specific behavior; test real CLI and GUI programs without a Linux guest on matching architecture.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 145 — G13-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Support Debian/Ubuntu repository packages with signed metadata, dependency resolution, isolated per-app environments, safe script execution, updates and compatibility reporting; never imply all packages or kernel modules work.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 146 — G13-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Evaluate [musl](https://git.musl-libc.org/cgit/musl/), [glibc](https://sourceware.org/git/?p=glibc.git), [Linux UAPI](https://github.com/torvalds/linux) and [APT](https://salsa.debian.org/apt-team/apt) for documented interfaces, license and porting—not as the HKOS kernel. Create per-syscall test matrix and reference-system differential tests.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 147 — G13-D 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Start the Linux personality with an x86-64 ELF dynamic loader, Linux syscall translation and process isolation, then differential-test syscall semantics against Linux with small programs before installing a signed Debian package and its dependency closure. Keep repository scripts sandboxed and report per-package results. Adopt Linux UAPI definitions subject to license review, not the Linux kernel as the HKOS kernel.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 148 — G13-F 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement missing Linux user/kernel-facing APIs independently when reuse is unsuitable. Maintain a per-architecture and Linux-version behavior matrix with syscall arguments, errors, concurrency and security semantics; differential-test actual Debian applications and device interfaces before recording compatibility.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 149 — G14-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Independently implement or lawfully port PE32/PE32+, NT/Win32, DLL loader, process/thread/memory, registry, COM, filesystem, GUI, IPC, networking, exception, security and synchronization semantics. No Wine runtime or Wine-derived code under the user's present constraint; assess other candidates and licenses independently. Prove matching-architecture EXE execution without Windows guest.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 150 — G14-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Support MSI/EXE, isolated prefixes, .NET and Visual C++ dependencies where lawful, installation/uninstall, sandbox, app-specific compatibility diagnostics and updates; test real GUI/CLI apps and versioned API matrix. DRM/anti-cheat/kernel drivers are separate vendor-dependent cases, never bypass them.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 151 — G14-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Evaluate [ReactOS](https://github.com/reactos/reactos) by component and provenance; its GPL obligations, dependencies and any shared Wine-derived code must be audited, and components conflicting with the no-Wine requirement must not be used. Evaluate [.NET runtime](https://github.com/dotnet/runtime) and [Windows API documentation](https://learn.microsoft.com/en-us/windows/win32/) for independent ports.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 152 — G14-D 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement a no-Wine Windows personality in vertical slices: PE loader and relocations; NT object, memory and thread model; NTDLL/Win32 process, file, registry and synchronization interfaces; then GUI, COM, installers and application runtimes. Maintain executable/API/version/architecture test matrices. Audit every ReactOS candidate for Wine provenance and license before considering reuse; do not include components that violate the no-Wine requirement.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 153 — G14-E 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement HKOS-owned NT/Win32 compatibility interfaces independently when compliant reusable code is unavailable, including ABI versioning, loader, system calls, object and process semantics, registry, synchronization, exceptions, security and graphical APIs. No Wine-derived runtime or code; use documented interfaces and independently developed tests.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 154 — G16-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Provide functioning browser, office, media, mail, calendar, PDF/image viewer, archive, calculator, terminal/editor, network and partition tools; test open/save/print, playback, browsing and offline behavior. No placeholder shortcuts.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 155 — G16-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Package and maintain upstream apps with signed updates and user-controlled scheduling; creator credit, optional channel bookmark and donations follow X-E.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 156 — G16-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Evaluate [Firefox](https://github.com/mozilla/gecko-dev), [LibreOffice](https://github.com/LibreOffice/core), [VLC](https://github.com/videolan/vlc), [Thunderbird](https://github.com/mozilla/releases-comm-central) and [7-Zip](https://github.com/ip7z/7zip); check actual upstream source, trademarks, licenses, dependencies and porting costs.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 157 — LIN-01 ELF64 (1.0 P0)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — linux.rs, pure/linux_abi.rs; historical Debian/Fedora/Alpine smoke tests.
- **Implementation and acceptance:** glibc/musl, syscalls, signals, threads, mmap, epoll, sockets, procfs, permissions.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 158 — M1-C5 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Include functional browser, text editor, terminal, calculator, PDF/image viewer, archive tool, media playback and essential settings; package office, mail and messaging applications or web integrations only when actually usable and appropriately licensed. Validate common tasks end to end. WhatsApp and other popular messaging options must be clearly labeled as native apps or web links; do not present links as installed applications.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 159 — M1-D1 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement HKOS's own Linux executable/runtime interfaces or lawfully reuse suitable components. Cover the ELF interpreter, required glibc ABI, file/memory/process/thread/signal/socket interfaces, desktop integration and isolation required by the first package set. On the same CPU architecture, run without a Linux guest; keep unsupported APIs visible.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 160 — M1-D2 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement a no-Wine Windows personality with the PE loader and the NT/Win32, GUI, filesystem, registry, synchronization and runtime interfaces actually required by the first app set. Develop missing infrastructure independently where reuse is unsuitable. Execute real Windows EXEs on matching architecture without a Windows guest; a PE parser or synthetic fixture alone does not close this item.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 161 — M1-D3 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Create a version-pinned public acceptance catalog *before* declaring the release: at least three independently sourced Windows applications including one GUI app and one console app, plus at least three Debian/Ubuntu packages including one GUI app and dependency-bearing package. Select redistributable or user-supplied binaries after checking licenses. Record exact versions, architecture, provenance, installation, run, file open/save, networking where relevant and uninstall results. Expand the list rather than silently changing the meaning of ‘works’.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 162 — M1-D4 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Provide a compatibility manager that detects package/executable architecture and prerequisites, explains missing functionality, offers isolated install locations, and tracks updates. Do not promise arbitrary EXE/MSI, DRM, anti-cheat, DirectX, Linux kernel modules or third-party drivers from a small app catalog.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 163 — M1-D5 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Support native developer essentials needed to build and test M1; .NET and additional runtimes enter the published catalog when individually working. Provide an accessible API and tests for applications and a real default software-rendering path; hardware graphics acceleration is separately qualified.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 164 — UI-06 Browser

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — desktop App::Browser opens HTTPS text preview, not full browser.
- **Implementation and acceptance:** Real HTML/CSS/JS/TLS renderer, tabs, storage, accessibility, sandbox; licensed engine port.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 165 — UI-07 Daily applications

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — native shell and utility programs; full office/browser not qualified.
- **Implementation and acceptance:** File manager, editor, calculator, media, PDF, archive and browser; documented supported set.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 166 — WIN-01 PE32+ (1.0 P0)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — windows.rs, pure/pe.rs; import thunks and loader.
- **Implementation and acceptance:** DLL graph, relocations, TLS callbacks, delay imports, exceptions, unload, real fixtures.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 167 — WIN-02 PE32 (1.0 P0)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — windows32.rs: restricted console personality, 57 API entries.
- **Implementation and acceptance:** x86 calling conventions, GUI, SEH, TLS/FLS, WOW64-equivalent boundaries.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 168 — WIN-03 NT ABI (1.0 P0)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — x86 NT 6.1 build 7601; x64 GetVersion 10.0 build 19045.
- **Implementation and acceptance:** Choose reference NT versions; reconcile PEB/TEB, offsets, loader lock, activation contexts and error semantics.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 169 — WIN-04 Core exports (1.0 P0)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — windows_exports.rs: 579 pairs (258 kernel32, 159 msvcrt, 126 user32, 36 gdi32).
- **Implementation and acceptance:** Inventory reference exports by arch/version, distinguish stub/partial/tested; ntdll/kernelbase/API sets.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 170 — WIN-05 GUI/CRT (1.0 P0)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — win_user.rs, win_crt.rs, pure/win32_gui.rs.
- **Implementation and acceptance:** Messages, dialogs, GDI, fonts, Unicode, UCRT, VC runtime; 7-Zip, PuTTY, Notepad++ qualification.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

## Lane 11 — Public release qualification and polish (P0, 8/10)

Dependencies: All preceding release-scope lanes; tests run throughout.

### 171 — CORE-09 Performance

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — pure/damage.rs, ui/fb.rs, sched.rs; BENCHMARKS.md no comparative results.
- **Implementation and acceptance:** Instrument boot stages, RAM, CPU, frame latency; optimize from measured baselines.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 172 — CORE-10 Legal release

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — LICENSES.md: repository license not selected; attributed ext4/crates.
- **Implementation and acceptance:** Select license, SPDX/SBOM, dependency/firmware review, provenance and counsel signoff.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 173 — G17-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Deliver optional local CPU/GPU/NPU inference and cloud providers, encrypted user keys, consent, spending limits, offline mode, scoped actions, previews, confirmations, audit and rollback. Defend prompt-injection and test that untrusted content cannot acquire privileges.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 174 — G17-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Integrate developer/project assistance and automation without mandatory subscription or cloud; test accessibility and provider failures.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 175 — G17-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Evaluate [llama.cpp](https://github.com/ggml-org/llama.cpp), [ONNX Runtime](https://github.com/microsoft/onnxruntime) and model-specific licenses and hardware backends.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 176 — G18-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Detect CPU/GPU/RAM/storage/battery/thermal capabilities; dynamically select supported features, resolution, effects, background work, cache and power profiles with safe fallback, user override, audit and rollback. Do not guarantee every old or unsupported device works.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 177 — G18-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement fairness, affinity/NUMA, foreground latency, resource quotas, I/O priorities, bounded prefetch/compression and safe autotuning; measure p50/p95/p99, energy, thermals, regressions and long-term responsiveness under identical workloads.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 178 — G18-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Evaluate [hwloc](https://github.com/open-mpi/hwloc) and [Google Benchmark](https://github.com/google/benchmark) as portable topology/measurement candidates; OS integration and licensing require review.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 179 — G26-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Finish supported hardware/application matrices, fuzzing, static analysis, SBOM, licensing, independent security review, accessibility/localization, signed installer, reproducible build, recovery drills and regression budgets.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 180 — G26-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Run every mandatory gate on the declared hardware and application set; publish exact evidence, known issues, support lifecycle and rollback. Keep experimental functions opt-in. No universal compatibility, performance or scientific claims without evidence.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 181 — G26-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Evaluate [Syft](https://github.com/anchore/syft), [Grype](https://github.com/anchore/grype), [cargo-audit](https://github.com/rustsec/rustsec), [OSS-Fuzz](https://github.com/google/oss-fuzz) and [TUF](https://github.com/theupdateframework/specification), with pinned versions and documented security model.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 182 — G26-D 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Build new preview artifacts in a separate staging directory, verify all checksums and boot tests, then atomically publish while retaining the last working package on any failure. Test interrupted build and publication. Evidence: `scripts/package.ps1`.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 183 — G26-E 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Preserve logs, driver/firmware/toolkit hashes and device IDs for reproducible hardware qualification. Add malicious-input, stress, fault-injection, suspend, upgrade and rollback tests; do not close a GPU item from detection or a host-only test.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 184 — M1-C25 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Establish a Desktop Experience Research Lab using working prototypes and identical tasks, not screenshots alone. Compare familiar two-column launcher, grid and dock; glass versus solid materials; animation speed; icon styles; sound schemes; floating versus tiling layouts. Measure completion time, errors, clicks, learning, perceived responsiveness, System Usability Scale, accessibility, emotional appeal, retention and willingness to recommend. Proposed evaluation weights: task efficiency 25%, emotional appeal 20%, ease of learning 20%, visual quality 15%, customization 10%, accessibility 10%; publish methodology and raw aggregate results, not fabricated satisfaction rankings. Recruit varied Windows/macOS/Linux users, nontechnical adults, older users, developers, gamers and accessibility participants; minors only with appropriate consent. Aim for 100–200 formative participants and 1,000 voluntary beta participants as research goals, not fabricated completed studies or fixed release prerequisites. M1 requires documented representative usability sessions and resolution of release-blocking issues. Collect opt-in anonymized feedback; no mandatory telemetry. Keep screenshots, videos, logs, exact build IDs and issue-to-fix evidence.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 185 — M1-C6 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Provide creator credit and About information, optional channel bookmark and donation links, subject to accurate attribution and opt-in where appropriate. Preserve original authorship and licenses for reused files.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 186 — M1-C7 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Run usability and accessibility tests with nontechnical participants: startup, login, network, two-window/two-monitor workflow, installing an app, updating, recovering a file and shutdown. Gather screenshots and signed-off issues; polish is an acceptance requirement, not just a theme.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 187 — M1-C8 Creator identity

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Carry the original HKOS logo and “by Marco Pascalini” identity consistently through the login screen, desktop About page, installer and preview launcher. The About page identifies Marco Pascalini as creator and separately credits contributors and reused open-source projects accurately. Verify layout, readability and attribution in each surface.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 188 — PERF-01 Cold boot

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); U — No comparable benchmark.
- **Implementation and acceptance:** Target ≤3 s from loader start to interactive login on defined NVMe PC; separately report firmware time, p50/p95.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 189 — PERF-02 Kernel init

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); U — Historical boot markers only.
- **Implementation and acceptance:** Target ≤500 ms on reference hardware; record stage timing, 30 cold boots.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 190 — PERF-03 Idle footprint

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); U — No measured baseline here.
- **Implementation and acceptance:** Target ≤256 MiB core desktop, ≤0.5% idle CPU; report caches and sampling interval.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 191 — PERF-04 Desktop latency

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); U — Historical cursor-only presentation count.
- **Implementation and acceptance:** Target ≤8.3 ms frame budget at 120 Hz where supported; input-to-photon and p95/p99.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 192 — PERF-05 Gaming

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); U — No FPS benchmark.
- **Implementation and acceptance:** Same hardware/settings/driver class, FPS, 1% lows, frame times, power, loading time.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 193 — PERF-06 I/O and compute

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); U — No comparative data.
- **Implementation and acceptance:** Sequential/random disk, network throughput, syscall latency, CPU/GPU kernels and energy.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 194 — REL-01 Reliability

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); U — Historical smoke and fault tests.
- **Implementation and acceptance:** Repeated boot, 24h stress, storage power cuts, fault injection, recovery and no silent corruption.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 195 — REL-02 Compatibility

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); U — Selected historical fixtures only.
- **Implementation and acceptance:** Exact binary hashes, version, architecture, logs, outcomes and unsupported APIs; mixed workloads.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 196 — X-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** For each gate research mature upstream implementations and compare license, functionality, security, maintenance, dependencies and porting effort before major new implementation. Maintain SBOM, source provenance and vulnerability/update monitoring; comply with notices and copyleft obligations.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 197 — X-E 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Define creator credit, authorship and metadata policy: About screen names Marco as creator; optional user-authorized YouTube bookmark/homepage on bundled browsers; opt-in donation links and store/monetization disclosures. Preserve actual upstream authorship, timestamps and licenses; do not falsely attribute third-party files or manufacture creation dates. Headers only where format and license permit; generated/binary files use metadata instead.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 198 — X-F 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Choose core license after reviewing dependencies and obtaining appropriate legal advice. Permissive MIT/Apache-2.0 alternatives can allow commercial services and proprietary add-ons; copyleft components impose their own obligations. Open-source licensing does not require the app store, paid support or separately licensed services to be free. Define contributor, trademark, patent, privacy and marketplace revenue terms; no license choice is implied by this backlog.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 199 — X-G 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Build hardware discovery and capability policy for AMD/Intel x86-64, ARM64 PCs/tablets and separately qualified Intel/Apple-silicon Macs. Select safe graphics, power, memory and background-service profiles automatically; expose overrides and diagnostics, benchmark under defined workloads, prevent thermal overload and recover from bad policy. Unsupported hardware must be reported, not promised to work. Track architecture-specific boot, MMU, interrupts, SMP, device firmware, driver and recovery evidence.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 200 — X-I 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** For every candidate in all 26 gate sections, record the exact upstream revision and release date, component-level license and provenance, last maintenance/security review, dependency tree, build/port assumptions, estimated effort, alternatives, evaluation test and accept/reject decision. Research links here are candidates, not an assertion that the projects have been integrated or exhaustively compared.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

## Lane 12 — Expanded filesystem writes and encryption (P1, 7/10)

Dependencies: Lane 4; qualify each format independently before enabling writes.

### 201 — FS-02 FAT12/16 (2.0 P1)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); E — fat32w.rs: live bounded reads; offline short-name file/directory writes, growth and rename (060–065). Explorer writes disabled..
- **Implementation and acceptance:** Complete LFN, cross-parent moves, recovery, formatting, writable VFS/UI; run fault and interoperability tests.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 202 — FS-03 FAT32 (1.0 P1)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); E — fat32w.rs: live reads and offline create/replace/delete/rename/offset writes (001–021); VFS writes disabled..
- **Implementation and acceptance:** Qualify writable VFS, LFN, crash recovery, flush/eject and Explorer mutations.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 203 — FS-04 exFAT (2.0 P1)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — foreignfs.rs reader; bitmap usage reporting in My Computer/Properties (007); no writes..
- **Implementation and acceptance:** Allocation bitmap, checksums, names, large files, reference interoperability.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 204 — FS-05 NTFS (2.0 P0)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); E — Experimental native NTFS; bounded $Bitmap usage reporting in UI (009); ordinary writes gated..
- **Implementation and acceptance:** Full writable VFS, journal replay, ACL, ADS, sparse/compression, hibernation refusal; Windows validation.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 205 — FS-06 ext4 (2.0 P0)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); E — Native ext4 experimental; superblock usage reporting in UI (008); production writes gated..
- **Implementation and acceptance:** Production mount, JBD2, extents, ACL, xattrs, power-loss, e2fsck interoperability.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 206 — FS-07 Btrfs (3.0 P1)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — Read-only subset; checked single-device CRC32C usage reporting (010); no writes..
- **Implementation and acceptance:** COW trees, checksums, subvolumes, compression, multi-device and recovery.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 207 — FS-08 XFS (3.0 P1)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — Read-only subset; bounded v4/v5 usage estimate (011); no log replay or writes..
- **Implementation and acceptance:** Allocation groups, log replay, B-tree roots, xfs_repair validation.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 208 — FS-09 APFS/HFS+ (3.0 P2)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — No native implementation identified.
- **Implementation and acceptance:** Documented clean-room reader first, then safe writes if qualified.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 209 — G04-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Deliver safe FAT/exFAT/NTFS/ext4 read/write progressively with dirty/hibernated read-only refusal, ACLs, checksums, journal replay, rollback, Windows/Linux reference interoperability and physical power-loss qualification. Preserve strict current opt-in experimental NTFS/ext4 safeguards; no production writes until independently validated.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 210 — G04-D 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Evaluate existing `ext4/`, [e2fsprogs](https://git.kernel.org/pub/scm/fs/ext2/e2fsprogs.git/), [ntfs-3g](https://github.com/tuxera/ntfs-3g) and [exfatprogs](https://github.com/exfatprogs/exfatprogs) for source-porting/reference tests, not automatic native support; audit GPL and filesystem recovery semantics.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 211 — G07-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Integrate disk encryption with integrity strategy and recovery keys, authenticated file encryption, Argon2id, TLS and vetted post-quantum primitives; test known-answer vectors, tampering, key rotation and recovery. Obtain independent review before security claims.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 212 — M2-D 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Expand safe filesystem writes, encryption, backup, transactional upgrades and recovery only after failure injection and Windows/Linux reference interoperability. Expand the application store with scheduled, signed, reversible updates.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 213 — NEW-CRYPT-01 HKCrypt

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Current conversation / proposed continuation; Unqualified; inspect latest baseline.
- **Implementation and acceptance:** Shared block layer AES-XTS with independent integrity, Argon2id, secure RNG, redundant headers, recovery key and encrypted boot/swap. Never ship unqualified encryption; test tamper, wrong password, interrupted writes, recovery and key rotation.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 214 — NEW-FS-01 Remaining filesystem families

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Current conversation / proposed continuation; Unqualified; inspect latest baseline.
- **Implementation and acceptance:** Add ext2/ext3, UDF, ISO9660 reader, HFS+, APFS, ReFS, ZFS and F2FS as separate qualified drivers; ISO9660 mounted read-only. For writable formats implement allocation, directory operations, timestamps, ACL mapping, flush/recovery, format and repair; reference-tool round trips and power-cut tests. Keep unsupported features read-only.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

## Lane 13 — Broader devices, graphics and compatibility (P1, 6/10)

Dependencies: Initial release gates; individual hardware and application qualification.

### 215 — DRV-01 Physical GPUs

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — No native Intel/AMD/NVIDIA 3D driver identified; VirtIO 2D only.
- **Implementation and acceptance:** PCI discovery, DRM-like resource API, command submission, DMA/IOMMU, GPU reset, signed firmware.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 216 — DRV-05 Wireless and Bluetooth

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — No dedicated Wi-Fi/Bluetooth stack identified.
- **Implementation and acceptance:** Wi-Fi WPA2/3, BLE/classic, pairing, A2DP/HFP, headset auto-switch, battery status.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 217 — DRV-07 Linux drivers (P0)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — Native HKOS drivers exist; foreign kernel ABI not established.
- **Implementation and acceptance:** Versioned source adaptation, GPL review, isolated driver hosts, DMA and IRQ contracts.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 218 — DRV-08 Windows drivers (P0)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — No WDM/KMDF/NDIS/Storport compatibility established.
- **Implementation and acceptance:** Independent NT driver ABI, IRP/PnP/power, IOMMU; no arbitrary foreign ring-0 execution.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 219 — G05-I 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Select a pinned NVIDIA open-module revision and one supported test GPU. Inventory Linux interface dependencies, C toolchain/link requirements, exported symbol contracts, kernel thread/workqueue/timer/synchronization use, PCI, DMA and UVM needs. Compare a targeted HKOS adapter with a pinned Linux compatibility layer; port only necessary code under its actual license, preserving notices.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 220 — G05-K 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Integrate the selected NVIDIA kernel component with the adapter, probe and initialize one GPU, load the matching GSP firmware where required, and test shutdown, suspend/resume, reset, device loss and recovery. Prevent DMA or interrupt activity after teardown and maintain software framebuffer fallback.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 221 — G05-L 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Build a separate Windows-driver compatibility track and broker it alongside the Linux-derived track. Specify WDM/KMDF contracts, resource isolation, signed-driver policy and supported versions; validate with a controlled test driver before vendor hardware drivers.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 222 — G05-N 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Where reusable code cannot meet requirements, implement HKOS-owned NT kernel, WDM and KMDF compatibility infrastructure for explicitly selected driver/framework versions: driver entry and unload, object/handle lifetime, device stacks and PnP, IRPs and completion/cancellation, synchronization/IRQL semantics, memory, DMA, interrupts, power and security. Test with controlled drivers and reference behavior before vendor drivers; track unsupported contracts and isolate crashes.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 223 — G09-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** GPU abstraction and accelerated Vulkan/OpenGL paths with explicit driver matrix; benchmark input latency, frame pacing, energy and memory on matched workloads.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 224 — G09-D 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Evaluate [Mesa](https://gitlab.freedesktop.org/mesa/mesa), [Vulkan Loader](https://github.com/KhronosGroup/Vulkan-Loader), [FreeType](https://gitlab.freedesktop.org/freetype/freetype) and [HarfBuzz](https://github.com/harfbuzz/harfbuzz); they require platform, graphics and license integration, not direct drop-in use.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 225 — G13-E 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement the Linux user ABI needed by the selected NVIDIA user-space libraries: ELF loader, dynamic linker, libc, device nodes, relevant ioctls, memory mappings, threads and synchronization. Inventory exact calls from pinned components and differential-test them against their supported Linux environment.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 226 — G19-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Support DirectX 9–12, DXGI, shaders, Vulkan/OpenGL, audio, controllers, launchers, shader cache, HDR/VRR, frame pacing, game mode, remote play and recording through tested components. Measure FPS, 1% lows, latency, quality, VRAM and power; distinguish generated frames.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 227 — G19-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Assess [DXVK](https://github.com/doitsujin/dxvk), [vkd3d-proton](https://github.com/HansKristian-Work/vkd3d-proton) and [DirectX Shader Compiler](https://github.com/microsoft/DirectXShaderCompiler) component by component. DXVK/vkd3d commonly target Wine/Proton environments; no-Wine policy requires proving an independent HKOS-compatible build and auditing provenance/dependencies. Do not silently bundle Wine.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 228 — G19-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Deliver NVIDIA CUDA only on supported hardware with a tested driver, matching user-space runtime/toolkit, permissions and vendor redistribution terms; also assess AMD ROCm and Intel compute alternatives. Test real kernels and versions; translation or Linux driver code alone does not establish support.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 229 — G19-D 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Prototype Direct3D over a native HKOS Vulkan stack only after the Windows personality supplies the needed interfaces. [DXVK](https://github.com/doitsujin/dxvk) targets Direct3D 8–11 and documents Wine integration; [vkd3d-proton](https://github.com/HansKristian-Work/vkd3d-proton) targets Direct3D 12 and has Wine-related build dependencies. Establish provenance and an independently supported no-Wine build before adoption. Mesa's [Zink](https://docs.mesa3d.org/drivers/zink.html) translates OpenGL to Vulkan; its D3D12 Gallium driver translates in the opposite direction and is not a Direct3D-to-Vulkan solution.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 230 — G19-E 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Prototype NVIDIA support only with a matched supported GPU, Linux-kernel compatibility/port, GSP firmware and matching NVIDIA user-space components. The [open GPU modules](https://github.com/NVIDIA/open-gpu-kernel-modules) are not a complete CUDA stack; establish licensing and redistribution separately, then test real compute kernels and device reset. Provide unsupported-device fallback.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 231 — G19-F 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Match GPU, kernel driver, firmware, NVIDIA user-space driver and CUDA toolkit versions; verify the [CUDA compatibility guidance](https://docs.nvidia.com/deploy/cuda-compatibility/) and licensing. Test device enumeration, allocation, host/device copies, kernel execution, numerical correctness, error handling and multi-process isolation on real NVIDIA hardware. Report exact combinations and unsupported configurations.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 232 — G19-G 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Qualify OpenGL, Vulkan and DirectX translation separately from CUDA; exercise real games and graphics conformance suites with measured correctness, frame timing and crash recovery. No-Wine and native-execution constraints remain in force.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 233 — GAME-01 Graphics APIs

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — No complete Direct3D/Vulkan/OpenGL implementation identified.
- **Implementation and acceptance:** DirectDraw/D3D8/9 then D3D10/11/12, DXGI, shaders, Vulkan/OpenGL; benchmark each.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 234 — GAME-02 Input/audio

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — PS/2 and USB foundation, PC speaker.
- **Implementation and acceptance:** Raw Input, DirectInput, XInput, controllers, WASAPI, XAudio2, DirectSound, spatial audio.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 235 — GAME-03 Game runtime

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — No qualified Steam/game catalog identified.
- **Implementation and acceptance:** Steam, installers, shader cache, per-game profiles, DRM/anti-cheat only with authorization.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 236 — GAME-04 Gaming performance

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — No comparative FPS/latency results.
- **Implementation and acceptance:** Frame pacing, VRR/HDR, low-latency scheduling, GPU profiling, FPS and 1% lows.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 237 — LIN-02 ELF32 (2.0 P0)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — linux_abi.rs requires ELF class 2.
- **Implementation and acceptance:** i386 loader/syscall ABI, TLS, signal frames, 32-bit libs and fixtures.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 238 — LIN-03 GUI (2.0 P0)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — ui/linux_apps.rs, Linux personality.
- **Implementation and acceptance:** X11/Wayland, GTK/Qt, clipboard, fonts, OpenGL/Vulkan, mixed GUI workloads.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 239 — M2-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Expand tested Windows GUI/CLI apps, PE32/PE32+, MSI and .NET versions, and Linux distribution/package coverage; extend API conformance, graphics, audio and service support from real failures.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 240 — M2-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Add more PC device drivers, Wi-Fi, Bluetooth, audio, printer/camera support, safe hotplug, power management and wider firmware/monitor support. Introduce Linux-derived source driver adapters and independently developed compatibility contracts when needed; test per-device ownership and DMA isolation.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 241 — M2-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Expand beyond the mandatory M1 shell baseline: qualify additional accelerated graphics hardware, advanced compositor effects, accessibility/localization coverage, touch/tablet devices, deeper application session restore and low-resource optimizations; measure real latency and usability.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 242 — M2-E 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Expand the scoped optional M1 shell intelligence into stronger development workflows and a broader AI assistant with local inference where feasible, user consent, provider-key protection, scoped actions and cost controls.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 243 — M3-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Qualify ARM64 PCs/tablets and separately Intel/Apple-silicon Macs; add user-mode cross-architecture translation where tested. List supported CPUs, devices and translated applications.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 244 — M3-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Extend Linux driver API compatibility and independently implement NT/WDM/KMDF contracts for selected versions and devices, with broker arbitration, DMA/IOMMU and crash containment. Support parallel driver families for different devices; do not promise arbitrary drivers.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 245 — M3-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Qualify Vulkan/OpenGL, DirectX paths that meet the no-Wine requirement, games and controllers on selected GPUs. Test real titles, shaders, frame pacing and recovery; report unsupported anti-cheat or DRM accurately.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 246 — PKG-03 Universal installer

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — No full MSI/MSIX/RPM/Arch/Flatpak/Snap/AppImage semantics verified.
- **Implementation and acceptance:** Format-specific trust, dependency resolution, isolation, package lifecycle; do not just extract.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 247 — WIN-06 Registry/COM (2.0 P0)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); U — No complete registry/COM implementation established; historical gaps.
- **Implementation and acceptance:** Registry ACL/persistence, COM/OLE/RPC, services, MSI, shell/common controls.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 248 — WIN-07 .NET (2.0 P0)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — tools/compatibility, tests/dotnet; historical host import diagnostic, not managed execution.
- **Implementation and acceptance:** Port CoreCLR PAL/JIT/GC; Framework separate; WinForms/WPF, ASP.NET and SDK tests.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

## Lane 14 — Advanced ecosystem and performance (P2, 4/10)

Dependencies: Qualified core; explicit resource and privacy boundaries.

### 249 — ACE-01 Compute orchestration (P1)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — CPU feature/NUMA scheduling foundations; no unified HKACE verified.
- **Implementation and acceptance:** Discover CPU/GPU/NPU/FPGA, capability registry, task graph, measured dispatch costs.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 250 — ACE-02 Adaptive performance (P1)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — sched.rs, damage tracking, memory pressure.
- **Implementation and acceptance:** Tickless/event-driven, zero-copy, affinity, thermal/energy policies, PGO/LTO benchmarks.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 251 — AI-01 HKIntelligence (P1)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — No production AI runtime verified.
- **Implementation and acceptance:** Optional local/cloud/hybrid assistant, user API keys, consent, no privileged autonomous kernel changes.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 252 — DEV-01 Native SDK (P1)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); P — user/ native runtime, tools/.
- **Implementation and acceptance:** Stable SDK, compiler/debugger, docs, graphics/compute/security APIs, scientific studio.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 253 — FAB-01 Private Compute Fabric (P2)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — No distributed accelerator fabric identified.
- **Implementation and acceptance:** Authenticated nodes, encrypted jobs, resource policy, failure recovery and metering.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 254 — G15-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Separate Apple silicon hardware boot/driver port from Darwin/Mach-O application compatibility. Implement documented interfaces and legal framework reimplementations; test Intel Mac and Apple silicon models individually. No proprietary framework redistribution.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 255 — G15-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement explicit cross-architecture translation/emulation where needed with atomics, memory-order, SIMD, JIT, exceptions, TLS and performance tests; label translation instead of claiming native execution.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 256 — G15-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Evaluate [LLVM](https://github.com/llvm/llvm-project) and [QEMU](https://github.com/qemu/qemu) for permitted compiler/translation research; investigate platform boot documentation and licensing before use.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 257 — G15-D 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Investigate [FEXCore](https://github.com/FEX-Emu/FEX/blob/main/FEXCore/Readme.md) for user-mode x86-64 to ARM64 translation. It targets AArch64 and user mode; it is not a kernel-driver translator or a ready HKOS port. Test memory ordering, faults, atomics, SIMD and JIT security before claiming a binary works.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 258 — G20-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement typed task graph, buffer ownership, CPU/GPU/NPU discovery, capability negotiation, deadlines/cancellation, cost/energy/transfer model, isolation and deterministic fallback; verify numerical equivalence, device loss and quotas.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 259 — G20-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Evaluate [OpenCL ICD Loader](https://github.com/KhronosGroup/OpenCL-ICD-Loader), [oneAPI Level Zero](https://github.com/oneapi-src/level-zero) and [ONNX Runtime](https://github.com/microsoft/onnxruntime); backends require actual drivers and independent licensing validation.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 260 — G20-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Connect the qualified CUDA path to the compute scheduler with resource limits, cancellation, device-loss handling and CPU fallback; independently validate results and benchmark end-to-end transfer costs.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 261 — G21-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement state-vector reference plus appropriate stabilizer, sparse, tensor or decision-diagram backends, circuit IR, measurement/noise, seeded sampling, resource budgets and exact/approximate labels. Compare Bell/GHZ/QFT and random circuits to independent references; no fabricated advantage.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 262 — G21-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Evaluate [Qiskit Aer](https://github.com/Qiskit/qiskit-aer), [Stim](https://github.com/quantumlib/Stim) and [QuEST](https://github.com/QuEST-Kit/QuEST) for host and HKOS portability, licenses and benchmark baselines.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 263 — G22-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Provide optional classical provider adapters, authenticated jobs, topology/calibration, transpilation, shot limits, cancellation, cost approval, simulator fallback and provenance. No paid job without explicit approval; no claim that desktop code runs on qubits.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 264 — G22-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Evaluate [Qiskit](https://github.com/Qiskit/qiskit) and provider SDKs; test mock provider first and real hardware only with authorization.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 265 — G23-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement opt-in authenticated pairing, encrypted transport, trust groups, sandboxed workers, signed tasks, quotas, cancellation, retry/checkpoint, scoped caches and revocation. Test hostile peer, network loss and verified results.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 266 — G23-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Compare local and remote performance including transfer/verification/energy; never represent remote RAM as local RAM. Evaluate [Wasmtime](https://github.com/bytecodealliance/wasmtime) and [libp2p](https://github.com/libp2p) for portable sandbox/transport with security review.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 267 — G24-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implement Android companion with visible consent, foreground restrictions, charging/Wi-Fi/battery/thermal controls, file/clipboard permission and immediate revoke; test lifecycle, loss and abuse.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 268 — G24-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Scope iOS functionality to platform-approved execution and separate macOS/Xcode signing; no rooting/jailbreaking or automatic process migration. Evaluate [Android NDK](https://github.com/android/ndk) and portable WASM runtimes.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 269 — G25-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Deliver notebook, terminal, SDK examples, visual circuit editor, experiment runner, plots, proof tooling, profiling, fabric manager and provenance; test complete reproducible workflows and accessibility.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 270 — G25-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Evaluate [JupyterLab](https://github.com/jupyterlab/jupyterlab), [Code OSS](https://github.com/microsoft/vscode), [Lean](https://github.com/leanprover/lean4) and [Jupyter kernels](https://github.com/jupyter/jupyter_client), including trademark and runtime dependencies.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 271 — M3-D 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Deliver broader developer runtimes, containers/sandboxes, mature accessibility, administration, enterprise security and resilient upgrades. Continue expanding validated Windows/Linux applications.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 272 — M4-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Qualify NVIDIA CUDA using matching supported GPUs, kernel/firmware/user-space/toolkit versions and genuine compute workloads; assess AMD/Intel compute backends with the same rigor. CUDA can ship earlier if safely completed, but is not an M1 blocker.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 273 — M4-B 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Deliver advanced universal compute, private fabric, phone integration and scientific/quantum tools where their dependencies and security models are proven. Keep optional paid providers opt-in and obtain approval for billable work.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 274 — M4-C 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Expand hardware, games and driver coverage, production-grade multi-device management, reproducible benchmarks and long-term support. Integrate research results only after independent validation and controlled upgrades.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 275 — MAC-01 Mach-O/Darwin (P0)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — No dedicated Mach-O/Darwin personality identified.
- **Implementation and acceptance:** x86-64 loader, Mach IPC, BSD syscalls, dyld, Objective-C/Swift; original fixtures.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 276 — MAC-02 Frameworks (P1)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — No complete Apple framework implementation identified.
- **Implementation and acceptance:** Foundation, AppKit, CoreGraphics/Text/Audio, Metal; no unauthorized redistribution.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 277 — MAC-03 Architecture (P1)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — Current target x86-64.
- **Implementation and acceptance:** ARM64 port and universal binaries; ARM-only apps on x86 require translation, separately labeled.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 278 — MATH-01 HKMath (P1)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — No dedicated numerical runtime identified.
- **Implementation and acceptance:** BLAS/tensors/FFT/sparse/optimization, SIMD/GPU backends, precision and reference tests.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 279 — NEW-POOL-01 HKFS2 multi-device pools

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Current conversation / proposed continuation; Unqualified; inspect latest baseline.
- **Implementation and acceptance:** Persistent device UUIDs, mixed HDD/SSD/NVMe/USB, cross-device extents, two-copy redundancy by default, degraded read, rebuild, scrub, safe add/remove/rebalance; UI health/capacity. Test loss of each device and interrupted rebuild; no silent redundancy downgrade.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 280 — Q-01 Virtual QPU (P1)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — No quantum simulator identified in source inventory.
- **Implementation and acceptance:** State vector, stabilizer, tensor networks, noisy circuits; CPU/GPU backends, reproducibility.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 281 — Q-02 Physical QPU (P1)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — No hardware/remote QPU integration identified.
- **Implementation and acceptance:** Provider adapters, circuit IR, job queue, calibration, quotas, error mitigation and consent.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 282 — Q-03 Hybrid compute (P1)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — No quantum-classical orchestration identified.
- **Implementation and acceptance:** Classical optimizer + quantum subroutine, measured end-to-end latency/cost/accuracy.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 283 — Q-04 Quantum SDK/UI (P1)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — No production SDK or quantum studio verified.
- **Implementation and acceptance:** Circuit editor, resource estimates, backend selector, job results and provenance.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 284 — Q-05 Post-quantum security (P1)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — Existing crypto foundations are not PQC qualification.
- **Implementation and acceptance:** Standardized ML-KEM/ML-DSA integration, crypto agility, migration and known-answer tests.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 285 — UX-08 Cross-device (P2)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — No complete phone/meeting/social stack verified.
- **Implementation and acceptance:** Phone file sharing, discovery, optional accounts/chat/meetings, privacy and permissions.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

## Lane 15 — Research (R&D, 0/10)

Dependencies: Independent; never blocks first release.

### 286 — R-01 Simulation research (R)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — Proposed research, not achieved.
- **Implementation and acceptance:** Adaptive representations, circuit partitioning, qudits, tensor compression; compare to best baselines.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 287 — R-02 Math discovery (R)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — Proposed research.
- **Implementation and acceptance:** AI-assisted algorithm discovery, adaptive precision, symbolic proofs, independent reproduction.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 288 — R-03 Kernel research (R)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — Proposed research.
- **Implementation and acceptance:** Predictive scheduling, heterogeneous graphs, energy-aware execution; deterministic fallback.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 289 — R-04 Quantum advantage (R)

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release2 audit (historical); N — No evidence of advantage.
- **Implementation and acceptance:** Compare best classical method vs simulator vs physical QPU, include transfer, noise, cost and uncertainty.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. Audit acceptance action; recheck current source before editing.

### 290 — R01-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Symbolic/functional states: exact small-circuit equivalence and scaling versus relevant references.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 291 — R02-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Implicit entanglement/interference and adaptive qudits: formal semantics or stated error bounds.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 292 — R03-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Hybrid tensor/sparse/neural/decision representations: include conversion, approximation and worst-case growth.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 293 — R04-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Lazy computation/dequantization: end-to-end complexity including input/output and sampling.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 294 — R05-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** New primitives/geometric computation: formal semantics, reference interpreter, independent reproduction.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 295 — R06-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Cross-workload reuse/compiler: prove purity, isolation and invalidation; measure net benefit.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 296 — R07-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Quantum-inspired optimization: compare strong classical baselines at equal quality and latency.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 297 — R08-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Cryptographic research: public/synthetic vectors, peer review and independent cryptanalysis before production proposals.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 298 — R09-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Theorem discovery: machine-check proofs where feasible, independent expert review and novelty search.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

### 299 — R10-A 

- **Patch 064 status:** Not individually reconciled; inspect existing implementation before coding.

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Promote only independently validated improvements through versioned, signed, optional modules with resource limits, security/performance gates and rollback. Research never blocks milestone 1.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence. 

## Appendix — authoritative architecture and implementation gate context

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


## Appendix — current Patch45 scope

# Release3 patch 45 — desktop and Explorer copy

Baseline: user-provided Release3.zip. Full replacement file, not a diff.

Uses existing copy_tree_as and background worker; no foreign write gates changed. Desktop is a real account-specific Desktop directory, created with user permissions. Ctrl+C/V, context menus and threshold-based copy-only drag/drop use the same worker. Same-folder keyboard paste uses existing duplicate naming; same-folder drag is ignored. Existing destination conflicts are rejected without overwrite. Desktop overflow is accessible through Open Desktop folder. Desktop refresh via F5 or context menu; successful transfers refresh matching open Explorer windows and desktop.

Manual qualification (not executed): sign in; copy a file and nested folder via keyboard and menus between Explorer windows; paste to desktop with all windows minimized; open desktop items; drag desktop item to Explorer and Explorer item to desktop, folder row and writable drive row; verify contents and source retained; reject read-only drive and recursive self-copy; cancel transfer; test duplicate paste; lock/unlock and check clipboard cleared; reboot after normal sync and verify persistence. Test small resolutions and widgets enabled. Test account isolation. Existing transfer RAM staging, symlink limitations, queue limits, and native foreign write restrictions remain. Single selected item per operation; no multi-select or external application clipboard protocol. No compiler or VM available in this environment.


## Appendix — original release specification (full context)

# HashKineticOS — release milestones and gate assignment

**Snapshot: 6 December 2026.** The product is HashKineticOS (HKOS). This release plan reorganizes the 26 existing gates into incremental product versions; it does not erase the longer-term requirements in the [complete gate register](HKOS_UPDATED_GATE_LIST.md) or declare any gate complete. Checkboxes remain open until implemented and verified.

The product-release milestones below are distinct from the original **Milestone 2 experimental research program**. That research remains separate and never blocks the first product release. A milestone can require a tested subset of a gate while the wider gate stays open for later releases.

## M1 graphical shell scope update — 6 December 2026

The M1-C expansion below incorporates the historical desktop UI/UX discussion as new requirements, not verified implementation. Existing source-review findings and gate allocations remain intact. Later releases expand hardware coverage and advanced service capabilities beyond the M1 baseline.

## Source review update — 6 December 2026

This update reviews the current source against the previously reported defects and selected M1 subsystems; it is not an exhaustive audit of every file. The repository has no tracked Git baseline, so this snapshot cannot be tied to a commit. All release and gate checkboxes remain open until their full acceptance requirements are met.

**Verified on this Windows host:** 10 boot-ABI unit tests, 6 GC unit tests, 7 host kernel-regression tests, and 97 kernel-library tests passed; 2 kernel tests were ignored because they require external filesystem images/reference tools. The preview publication transaction test passed four simulated failures and a successful replacement using temporary directories. The kernel/library test build warned that packaged user programs were missing. These are host tests, not a fresh Windows QEMU boot, a newly built preview, or physical-device qualification.

**Prior defects addressed in code and covered by selected host tests:**

- **G01-E:** BootInfo range/overflow checks and checked descriptor addressing were added; 10 boot-ABI tests passed. Mapping validity remains a caller safety responsibility, and both actual boot paths still need end-to-end testing.
- **G02-D/E:** Process control now checks same-user/root authorization, and failed process creation and handle-pair publication roll back. The host regression suite passed targeted cases; real multi-user sessions, concurrency and native execution still need verification.
- **G03-E/F:** File writeback errors now propagate and unmapping performs fallible preparation before removing VMAs. Host regressions cover load/quota failure and retry; durable `MSYNC`, huge-page allocation-failure behavior, SMP/TLB and reboot tests remain open.
- **G04-E/G:** Search checks caller permissions; global snapshots require root; filesystem sync publishes records after successful commit and retains failed intent. Host regressions cover permission, snapshot denial and sync retry; kernel HKFS2 tests cover injected commit failure. This does not certify all power-loss cases or production foreign-volume writes.
- **G04-F:** The quota helper now handles shrinking and overwrite sizes, with passing unit tests. Permanent deletion still does not decrement usage, and ordinary writes/truncation charge the caller while mapped writes charge the file owner. Decide the quota ownership and open-file/unlink policy and add cross-user, deletion and remount tests.
- **G26-D:** Preview publishing now stages a replacement and preserves a last-good copy; the Windows temporary-directory transaction test passed. A complete preview build and boot test were not run in this review.

**Remaining high-priority M1 issues:**

- **G06-D:** The TCP option parser still indexes an incomplete MSS option out of bounds; a checksum-valid malformed packet previously reproduced a panic against this unchanged code. It also accepts zero MSS, which can prevent the transmit loop from progressing. Add regressions and fix before networking is exposed to untrusted traffic.
- **G06-E/G07-D:** TCP reset handling, zero-window behavior and predictable initial sequence numbers remain unqualified; user-facing random bytes still run in degraded jitter-only mode. Define and test security behavior before a public security claim.
- **G04-F:** Fix the permanent-delete and cross-user quota inconsistencies above. **M1-C3/B3:** the desktop's My Network message says networking is unimplemented even though an e1000/TCP stack exists; replace stale UI with actual device and capability state.
- **M1-A2/A4, M1-C1–C7 and M1-D1–D5:** Windows-hosted and physical live-USB acceptance, usable installer, polished multi-monitor desktop, real Linux package execution and no-Wine Windows app execution remain open. The existing in-kernel desktop and native ELF loader are foundations, not proof of those deliverables.

The host regression harness exercises real VFS/process/VM modules with mocked hardware. Native QEMU syscall regressions and physical/storage failure testing remain separate evidence requirements. Reconcile `STATUS.md` and `requirements-matrix.json` against current source and fresh results; neither should be treated as proof of this review's unrun tests.

## The product sequence

| Release | Analogy | Intended outcome |
| --- | --- | --- |
| **M1 — HKOS 1.0: bicycle** | A real first vehicle | A polished, usable independent OS for a defined initial PC/VM and application set, with Windows-hosted preview, live USB, installer, desktop, security, selected Windows apps and Debian/Ubuntu packages. |
| **M2 — HKOS 2.0: motorcycle** | More capability and range | Broader PC support, applications, drivers, desktop acceleration, networking and productivity. |
| **M3 — HKOS 3.0: car** | Everyday replacement for more people | Broader architectures and hardware, more complete app and driver compatibility, gaming, developer/AI and recovery capabilities. |
| **M4 — HKOS 4.0: performance car** | Advanced ecosystem | Mature high-performance GPU/compute, cross-device, distributed and scientific features, on individually qualified platforms. |

These names express scope, not delivery dates. Matching the breadth of an established desktop distribution is the overall objective; it is not credible to promise every Windows or Linux program, every driver, or every piece of hardware in the first version. M1 must ship genuine selected compatibility, not a hollow showcase. Any optional virtual-machine fallback must be separately visible and labeled and cannot count as native compatibility.

## M1 — HKOS 1.0: first public release

### Public promise and boundaries

An ordinary user can download a Windows-hosted preview, run HKOS in a clearly identified virtual machine, or boot the same independent OS from live USB on supported hardware. They can try the desktop, keep their data, install it with clear confirmation, browse the web, work with files, run the published Windows app set without Wine, and install and run the published Debian/Ubuntu package set through HKOS's own Linux compatibility layer. The initial native target is x86-64 UEFI PCs and a documented set of QEMU display/storage/input devices; legacy BIOS remains a separately tested option. ARM, Apple silicon, NVIDIA CUDA, universal driver compatibility and untested applications remain later work.

Windows-hosted means the guest OS is run in a virtual machine on Windows, not that the kernel runs as an ordinary Windows process or automatically has unrestricted access to the host GPU and devices. Live USB and installed hardware boots are distinct acceptance paths. A public release has a prominent supported-hardware/app matrix and recovery instructions.

### M1-A — Boot, testing and distribution (G01, G11, G26)

- [ ] **M1-A1** Establish a reproducible Windows build, pinned toolchains and existing-source baseline; fix boot-information validation and retain the last known-good preview when a build fails. Package a launchable VM preview with integrity checks, a friendly launcher, README and troubleshooting.
- [ ] **M1-A2** Boot the actual HKOS kernel to login/desktop in Windows-hosted QEMU and from an x86-64 UEFI live USB. Validate keyboard, mouse, storage and display on each published profile; run physical tests only on selected machines and report device-specific limitations.
- [ ] **M1-A3** Ship a responsive, branded startup screen driven by real subsystem states: inactive icons, initialization, success/warning/failure, reduced motion and details on request. Progress must reflect real stages; never add fake delays or fabricated percentages.
- [ ] **M1-A10 — High priority: creator-branded boot.** When HKOS takes over from the computer's firmware/boot selection, display an original, recognizable HKOS logo with the handwritten-style byline **“by Marco Pascalini”** directly underneath. Keep it legible and proportionate across supported screen sizes, including alongside the floating icons, actual progress bar and live boot terminal. Use original artwork and properly licensed fonts; include an accessible text equivalent and reduced-motion presentation. Verify on the Windows-hosted preview and supported live-USB boot paths. Firmware and third-party boot menus can appear before HKOS and are not assumed to be under HKOS's control.
- [ ] **M1-A4** Provide a beginner-friendly installer with live trial, device identity and capacity, a suggested partition layout, advanced edits, validation, an explicit final destructive confirmation, and a recovery path. First test on disposable disk images and interruption cases. Reuse an existing installer or partitioning component if its port and license are suitable.
- [ ] **M1-A5** Offer clean shutdown and reboot. Expose suspend only after it is actually working on the stated machines; do not present hibernation or fast restore as operational until tested.
- [ ] **M1-A6 — High priority: live boot terminal.** Keep the branded boot screen, floating subsystem icons and real progress bar visible, and add an embedded, MS-DOS-inspired scrolling text panel directly beneath the progress bar. On typical screens target approximately two-thirds of screen width, centered and fully inside the display; adapt height, font, wrapping and margins for smaller resolutions so no content extends below the screen. Offer a legible high-contrast and accessible presentation.
- [ ] **M1-A7 — High priority: truthful live events.** Feed the panel from actual boot, initialization, device detection, test, warning and error events as they occur, including early events buffered before the framebuffer is ready. Preserve event order, associate events with real subsystems and show status without fabricating output, delays or success. Keep a bounded log buffer, handle concurrent producers without blocking boot, and preserve the serial/diagnostic output path. Redact passwords, keys and other secrets.
- [ ] **M1-A8 — High priority: readable controls and failures.** Automatically scroll to the latest messages; allow the user to pause, scroll back, resume live output and toggle a larger detailed view or concise view. Keep the final failure or panic visible and provide a clear way to inspect or save diagnostics. The display must remain responsive if a component fails, and logging must not delay or prevent desktop handoff. Preserve a safe fallback when graphics are unavailable.
- [ ] **M1-A9 — High priority: boot-screen acceptance.** Test actual event ordering and early buffering, scrolling, wrapping, clipping and legibility at low resolutions and 1920×1080; exercise success, warning, failed-device and panic paths, high log volume, concurrent events and reduced-motion mode. Capture a real boot with QEMU and verify the terminal, icons, progress and desktop transition together; repeat on the supported physical display profiles.

### M1-T — Live development and test visibility (high priority; G01, G26)

- [ ] **M1-T1 — Persistent Windows test dashboard.** Provide one user-visible, long-lived window for development runs. Show the current release/milestone and gate, the current build or test, elapsed time, live output and explicit queued/running/passed/failed/skipped states. Show a compact milestone overview that distinguishes implementation status from the outcome of the current run. It must remain open after completion or failure until the user closes it.
- [ ] **M1-T2 — Real output and evidence.** Stream actual build, host-test and QEMU/guest-serial messages as they occur, retaining readable scrollback and searchable saved logs. Identify each test, run and source, include its exit status and failure reason, and distinguish unrun/skipped tests from passes. Display only progress derived from real scheduled/completed steps; do not invent elapsed-time estimates or success indicators.
- [ ] **M1-T3 — Viewable HKOS preview.** Offer a clearly labeled, persistent QEMU preview alongside the dashboard so the user can watch boot and interact with the current OS. Keep its window open for inspection after a successful interactive boot, and offer an explicit close/restart. Automated fault tests may still need separate, short-lived or headless QEMU instances; report their lifecycle and results in the persistent dashboard rather than pretending they ran in the interactive preview.
- [ ] **M1-T4 — Practical run controls.** Provide start, stop, rerun-failed and open-log controls, plus a clear indication of what is being tested and which VM or disk image is in use. Handle missing dependencies, antivirus or security-tool interference, startup failure, timeout and user cancellation with clear diagnostics; do not disable antivirus or alter its settings. Keep all disk tests confined to designated disposable images.
- [ ] **M1-T5 — Test the dashboard itself.** Run a successful and a deliberately failed test, a skipped test, a QEMU startup failure and a cancellation; verify live messages, final statuses, persistent windows, scrollback and saved logs match actual process results. Confirm that viewing the preview does not suppress required automated tests and that interactive and unattended testing both remain usable on Windows.

### M1-B — Foundation, data and security (G02–G08, G26)

- [ ] **M1-B1** Complete the process, memory, GC, scheduling and storage capabilities needed by M1; address the outstanding authorization, mapped-file writeback, commit recovery, quota and TCP defects in the gate register. Add fault-injection and cross-process isolation tests.
- [ ] **M1-B2** Provide working local accounts/login, user data ownership, permissions, trustworthy random generation, process isolation, protected services and a clear security model. Include audited crypto and signed updates. Offer full-disk encryption in M1 only when recovery and integrity behavior are implemented and tested; clearly report its availability.
- [ ] **M1-B3** Supply reliable internet connectivity on the initial supported virtual/physical network devices, DNS, IPv4/IPv6 as supported, TLS and clear settings/diagnostics. Validate downloads and malicious or malformed inputs. No claim of universal Wi-Fi or Bluetooth drivers.
- [ ] **M1-B4** Ship a simple package/update interface with signed native updates, rollback, accessible progress, manual and scheduled updates, and explicit restart/reboot when required. Provide Debian/Ubuntu repositories using separately managed archive keys, architecture/dependency resolution and isolated package execution, including a safe policy for maintainer scripts. Support a published, tested package set; extraction alone is not installation or execution.
- [ ] **M1-B5** Support safe persistence, browsing and copying of user files; foreign volumes remain read-only until their writes meet existing recovery, interoperability and power-failure gates. Provide backup/restore and clear storage status.

### M1-C — A polished, familiar desktop (G09, G10, G16, G18)

- [ ] **M1-C1** Deliver an original, cohesive HKOS visual identity: custom colors and artwork, beautiful icons, lighter high-contrast palettes, modern shiny bars with restrained shadows, high-quality typography, wallpapers, themes and consistent sounds. Maintain accessible contrast, reduced motion and a fast fallback for low-end systems. Follow the earlier Windows XP-inspired familiarity without copying proprietary assets.
- [ ] **M1-C2** Provide a usable login, desktop, taskbar/start launcher, system tray, notifications, search, settings, app switching, window move/resize/snap, context menus, clipboard, drag/drop, virtual workspaces and familiar keyboard shortcuts. Every visible control must perform its stated function.
- [ ] **M1-C3** Place My Computer, My Documents and My Network vertically at top-left, Recycle Bin at bottom-right, and other apps in remaining grid positions, as specified in M1-C11. Make the file manager support common file operations, search, previews where available, trash and access to supported disks.
- [ ] **M1-C4** Implement working multiple monitors, resolution changes, scaling and moving windows between displays on the published supported display configurations. Exercise at least two virtual displays and a separately qualified physical setup; use 1920×1080 as the preferred live default when the display supports it, with a safe auto-detected fallback.
- [ ] **M1-C5** Include functional browser, text editor, terminal, calculator, PDF/image viewer, archive tool, media playback and essential settings; package office, mail and messaging applications or web integrations only when actually usable and appropriately licensed. Validate common tasks end to end. WhatsApp and other popular messaging options must be clearly labeled as native apps or web links; do not present links as installed applications.
- [ ] **M1-C6** Provide creator credit and About information, optional channel bookmark and donation links, subject to accurate attribution and opt-in where appropriate. Preserve original authorship and licenses for reused files.
- [ ] **M1-C8 — Creator identity.** Carry the original HKOS logo and “by Marco Pascalini” identity consistently through the login screen, desktop About page, installer and preview launcher. The About page identifies Marco Pascalini as creator and separately credits contributors and reused open-source projects accurately. Verify layout, readability and attribution in each surface.
- [ ] **M1-C7** Run usability and accessibility tests with nontechnical participants: startup, login, network, two-window/two-monitor workflow, installing an app, updating, recovering a file and shutdown. Gather screenshots and signed-off issues; polish is an acceptance requirement, not just a theme.


#### M1-C implementation specification — graphical shell and desktop experience

This section is normative for M1, not a collection of optional design ideas. Implement the graphical shell (desktop environment, not command-line shell) as a coherent product. The historical design analysis informs the requirements: Windows 7 for familiar interaction, XP for warmth, Aqua/macOS for polish, KDE for customization, Compiz for motion, BeOS for responsiveness, Xfce for efficiency, and modern Windows/COSMIC for multitasking. These are design references, not permission to copy assets or claims of statistically proven universal preference. All visual and auditory assets must be original or appropriately licensed. Each item below is an additional open acceptance requirement, linked to the existing gates rather than replacing them.

##### M1-C9 — Design system and visual identity (G09-A, G10-A)

- [ ] **M1-C9** Create a distinctive HKOS visual language with optimistic, humanistic colors, tactile controls, layered surfaces, restrained glass, meaningful shadows and recognizable full-color icons. Default to a modern Windows-7-like spatial structure without cloning its artwork. Use semantic design tokens for colors, spacing, typography, elevation, borders, corner radii, focus, opacity and motion. Provide light and dark variants, accent selection, scalable vector icons with raster fallback, consistent text hierarchy, visible button boundaries, disabled/hover/pressed/selected/focused states and predictable dialog layouts. Use readable fonts with licensed fallback for multilingual text, bidirectional layout and complex shaping. Avoid excessive flatness, illegible glass, gratuitous gradients and generic monochrome icons where color aids recognition. Provide original wallpapers, lock-screen art, cursors, screensavers and logo assets. Maintain creator attribution per M1-C8. Build a component gallery demonstrating every state at multiple scales; use the same toolkit in native shell applications and installer where feasible. Foreign applications may retain their own client-area styling; do not promise to restyle arbitrary binaries.

**Acceptance evidence:** Inspect actual screenshots of every component in light/dark, high contrast, 100/150/200% scaling and low-resolution modes. Verify contrast, keyboard focus, text clipping, localization, original asset provenance and consistent interaction states.

##### M1-C10 — Shell architecture and reliability (G02-A, G08-A, G09-A, G12-A)

- [ ] **M1-C10** Separate desktop/session services, launcher, taskbar, file manager, settings, notification service, window manager and compositor from the kernel where practical. Migrate the existing in-kernel desktop incrementally without discarding working boot paths. Define versioned IPC for surface creation, damage, input, window metadata, notifications, settings and accessibility. Use authenticated caller identity, capability-scoped handles, bounded queues and validated dimensions/strides. The compositor owns presentation and focus; clients cannot read other surfaces or inject input without explicit authorization. Use a retained scene graph or equivalent, clipping, occlusion, dirty-region rendering, buffer lifecycle and synchronization, with a reliable software framebuffer backend. Supervise shell services, preserve app processes when the shell restarts, recover window metadata and settings atomically, and offer safe-mode recovery after repeated crashes. Keep a single source of truth for theme and session configuration. Document APIs, threading, ownership, failure modes and dependency order.

**Acceptance evidence:** Kill and restart shell components with apps open; verify no unrelated process termination, lost saved data, stale handles or unauthorized surface access. Test malformed IPC, resource exhaustion, compositor failure and fallback.

##### M1-C11 — Desktop surface and spatial organization (G09-A, G10-A)

- [ ] **M1-C11** Place My Computer, My Documents and My Network vertically at the top-left; place Recycle Bin at the bottom-right above the taskbar by default (this refines the existing C3 ordering, not its required entries). Other shortcuts occupy remaining grid cells. Support single selection, multi-selection, rubber-band selection, keyboard traversal, rename, drag/drop, snap-to-grid, automatic arrangement, sorting, icon size and label visibility. Persist positions per user and display; recover off-screen icons after monitor removal. Desktop context menu exposes view, sort, refresh, new folder/shortcut, paste, wallpaper, themes, display settings, extend/duplicate and widgets. Desktop may show files and folders, not only launchers. Support Show Desktop and restore previous windows. My Network reports real connectivity, interfaces and supported shares rather than stale implementation messages. Widgets are optional and removable: clock, calendar, notes, CPU/GPU/RAM/storage monitor and weather only with a real opt-in data source. No advertisements or mandatory news feeds.

**Acceptance evidence:** Create, move, rename and delete shortcuts/files; reboot and change resolution; disconnect a display; verify layout, permissions, widget state and truthful network status.

##### M1-C12 — Start menu, application launcher and universal search (G10-A, G08-A)

- [ ] **M1-C12** Default to a two-column launcher: favorites/recent applications and All Applications on the left; Computer, Documents, Downloads, Network, Settings and Help on the right; account, lock and power actions at the bottom. Include categorized application tree, pinned apps, recent documents with privacy controls, drag-to-pin/reorder, keyboard navigation and optional grid/dock layouts. Search apps, files, settings, actions and supported metadata from one field; rank exact matches first, then prefixes and relevant results, support synonyms and typo tolerance. Show result type, path and source; open, reveal or invoke a supported action. Local search must work offline and enforce caller permissions at indexing and query time. Allow indexing exclusions, pause, rebuild and deletion of history. Search commands must not execute destructive operations without explicit confirmation. Launcher opens from keyboard or click, closes on Escape or outside click, and restores focus correctly. Optional live tiles use actual application data, never simulated status.

**Acceptance evidence:** Find and launch an app, locate a file, search a setting by synonym, navigate without mouse, pin/reorder, dismiss by outside click and verify cross-user search isolation.

##### M1-C13 — Taskbar, dock and system tray (G09-B, G10-A)

- [ ] **M1-C13** Provide a bottom taskbar by default with Start, pinned/running apps, active indicators, tray and clock. Support top/bottom/left/right placement, left/center alignment, size, labels, grouping, ungrouped windows, drag reorder, auto-hide, floating or edge-attached styles and optional dock magnification. Distinguish pinned, running, active, minimized and attention states without relying on color alone. Hover previews show actual live window content where permitted; offer Peek, close and switch actions, grouped previews and privacy masking. Jump Lists expose recent files and registered app actions. Show genuine progress for transfers/downloads and meaningful unread badges. Tray supports overflow, network, volume, battery, removable devices, security and updates using actual service state. Clock opens calendar; quick settings provide supported toggles. Per-monitor taskbars can show local windows or all windows. Avoid stealing focus when notifications or background apps appear.

**Acceptance evidence:** Exercise grouping, preview, Peek, progress, pinning, multi-monitor placement, auto-hide, keyboard activation and privacy restrictions with native and supported compatibility apps.

##### M1-C14 — Window management and workspaces (G09-B, G10-A)

- [ ] **M1-C14** Support move, resize from all edges/corners, minimize, maximize, restore, close, fullscreen, always-on-top, keyboard window menu, Alt+Tab, Show Desktop and focus policies. Keep windows reachable after display changes; remember geometry with scale-aware clamping. Provide edge snapping, maximize-button layout chooser, two/three-column and quadrant layouts, main-plus-sidebar, custom tiling zones and optional automatic tiling. Support tabbed groups for compatible windows, picture-in-picture for supported media, window rules, optional roll-up and visual overview of windows/workspaces. Virtual desktops support names, reorder, move windows, per-workspace wallpaper and keyboard/gesture navigation. Offer saved workspace templates restoring app launches and layout; restore document/app state only through supported APIs, never pretend arbitrary process state is saved. AI grouping suggestions are opt-in and previewed; deterministic grouping works offline without AI. Support drag across monitors, extend/duplicate, mixed DPI and display orientation with timed rollback for unsafe mode changes.

**Acceptance evidence:** Run simultaneous native/Windows/Linux GUI apps from the qualified catalog; exercise snap, tiling, overview, workspace restore, focus, fullscreen, monitor removal and keyboard-only operation. Verify no hidden modal dialogs or inaccessible windows.

##### M1-C15 — Graphical file manager and storage experience (G04, G10-B)

- [ ] **M1-C15** Provide Home, Desktop, Documents, Downloads, Pictures, Music, Videos, Computer, Network and Trash navigation; favorites, breadcrumbs, editable address bar, back/forward/up, tabs, split/dual-pane, icon/list/details/column views and sortable configurable columns. Show drive letters C/D/E as stable user-friendly aliases for authorized volumes including Linux filesystems, alongside filesystem type, label, capacity, free space and mount state; do not confuse aliases with physical device identity. Display read-only/dirty/hibernated/unsupported volumes clearly. Implement create, copy, move, rename, delete, trash/restore, properties, associations, Open With, bulk rename with preview, file comparison, duplicate detection, metadata/tags, archive browsing/extraction and previews/thumbnails for qualified image/video/PDF/document/code formats; 3D previews only for tested decoders. Space opens Quick Look. Transfer manager shows real bytes, speed, conflicts, pause/resume where safe, cancel, retry and error details; use atomic destination publication where supported. Undo only reversible operations; permanent deletion requires confirmation. Handle network shares, removable devices, safe eject, permissions, file history and backup/restore. Secure deletion must disclose SSD/COW limitations. Sandbox thumbnail/archive parsers, prevent path traversal and decompression bombs, and never bypass foreign-volume write gates. Semantic search is optional and permission-scoped.

**Acceptance evidence:** Test local and read-only foreign volumes, cross-volume copy, conflict resolution, disk full, interrupted transfer, unplug, trash restore, permission denial, malformed archives, search confidentiality and restart persistence on disposable images.

##### M1-C16 — Context menus, clipboard and direct manipulation (G10-A, G10-B)

- [ ] **M1-C16** Use stable, complete contextual menus for desktop, files, folders, drives, windows and taskbar. Common actions remain in predictable positions: Open, Open With, Preview, Cut, Copy, Paste, Rename, Delete, Compress, Share, Properties; show relevant shortcuts and disabled reasons. Extension actions are scoped and sandboxed; optional AI actions never replace ordinary commands. Menus open promptly, fit the screen, support submenus, arrows, type-to-select, Escape and outside-click dismissal. Clipboard supports text, images and file references, cut/copy state, optional searchable history and pinning, clear history and sensitive-content exclusions. Cross-personality clipboard and drag/drop use validated MIME/data contracts and permission checks. Provide drag previews, valid/invalid target feedback, copy/move modifiers and cancellation. Never silently upload clipboard contents.

**Acceptance evidence:** Test all menu actions, nested dismissal, keyboard navigation, clipboard formats, drag across windows/displays and supported app personalities, malformed payloads and private-session cleanup.

##### M1-C17 — Unified settings, notifications and quick controls (G08-A, G10-A)

- [ ] **M1-C17** One searchable Settings application covers display, appearance, sound, network, Bluetooth/devices, accounts, security/privacy, storage, power, accessibility, input, updates, gaming and optional AI. Group settings logically, provide breadcrumbs, search synonyms, inline help, apply/revert/defaults and administrative authorization where needed. Unsupported controls are absent or explicitly labeled unavailable with reason. Quick controls expose real volume, brightness where supported, network, battery, focus mode and display switching. Notification center groups by app/time, supports dismiss, history, actionable buttons, per-app permissions, quiet hours, do-not-disturb and priority alerts. Do not expose private message content on lock screen by default. Calendar supports local date/time and events where implemented. System dialogs use consistent confirmation and error patterns with actionable recovery. Updates expose actual progress, signed source, schedule, rollback and restart requirements.

**Acceptance evidence:** Change settings from search and quick controls, verify persistence and actual service effects; exercise notification permissions, focus mode, lock-screen privacy, denied admin changes and update failure.

##### M1-C18 — Motion, compositor effects and visual feedback (G09-A, G09-C, G18-A)

- [ ] **M1-C18** Implement a modular animation engine with interruptible, time-based transitions independent of frame rate. Default effects: hover/press feedback, menu fade, window open/close fade-scale, minimize toward taskbar, maximize/restore, snap preview and placement, shadows, live thumbnails, workspace slide, overview, drag/drop feedback, notification slide and real progress indicators. Optional effects: Genie/Magic Lamp-like minimize, dock magnification, Flip-3D-like switcher, desktop cube, wobbly windows, workspace zoom, elastic scroll, touch ripple, particles, animated wallpaper, dynamic lighting and glass/refraction-like materials. Use original implementations and names where appropriate. Provide per-effect enablement, speed/intensity and preview. Software rendering must support core transitions; expensive effects are capability-gated and may use simpler visual equivalents. Never fake hardware acceleration. Target durations: button 50–100 ms, menu 100–150 ms, tooltip 150–250 ms, window open 150–220 ms, minimize/maximize 180–250 ms, workspace/overview 200–300 ms, optional complex effects 300–450 ms. Reduced motion disables spatial movement and nonessential animation; reduced transparency uses opaque contrast-safe surfaces. Avoid blocking input, excessive flashes and continuous idle redraw.

**Acceptance evidence:** Capture real animations and frame timing; interrupt transitions with input, resize, close or monitor change. Verify reduced motion, software fallback, GPU loss, low-memory behavior and no idle animation overhead when disabled.

##### M1-C19 — Original system sound identity (G09-A, G16-A)

- [ ] **M1-C19** Compose a coherent original HKOS sonic signature with a short melodic motif and related variations. Supply event sounds for power-on where audio is initialized, boot complete, login/logout, shutdown, USB connect/disconnect, notification, message, warning, critical error, transfer completion, screenshot, trash empty, update completion, low battery, security alert and optional achievement. Use short, non-startling sounds, distinguish severity, avoid repetitive noise, normalize loudness and prevent clipping. Provide Signature, Classic, Professional, Futuristic, Nature, Gaming and Silent schemes; individual event selection, preview, volume, mute and restore defaults. Respect quiet hours and accessibility alternatives. Never delay boot/shutdown waiting for audio; missing audio driver means truthful silent fallback. Preserve asset licenses and original source/project files.

**Acceptance evidence:** Trigger each event from real system behavior, verify correct sound, mute, volume, missing device, device switching and no duplicated alerts. Verify visual equivalents and asset provenance.

##### M1-C20 — Complete desktop profiles and personalization (G09-A, G10-A, G18-A)

- [ ] **M1-C20** Ship Signature Glass (default), Classic Friendly (warm, colorful), Elegant (dock-oriented), Cyber (dark accent lighting), Performance (low-resource), Productivity (tiling/dense), Gaming (controller-friendly launcher where supported) and Touch (larger targets and gestures on qualified input). Profiles are declarative combinations of window decorations, material, taskbar position/grouping, launcher layout, icons, typography, density, sounds, wallpaper, widgets, cursor, motion and accessibility; not just wallpaper changes. Allow independent overrides, preview, apply, reset, import/export and per-user persistence. Support static/slideshow wallpaper, optional video/dynamic wallpaper and screensavers with resource limits. Theme packages must be data-only by default, schema-validated, size-limited and unable to execute code. Provide local theme gallery and import/export in M1; online marketplace requires separately secured publishing/moderation infrastructure. Preserve accessibility overrides across theme changes. Safe mode can reset a broken theme without losing documents.

**Acceptance evidence:** Switch every profile, customize individual tokens, restart, import/export and reject malformed themes. Verify core tasks in every profile and no inaccessible controls or settings loss.

##### M1-C21 — Boot, login, lock and shutdown experience (G01, G08-A, G09-A)

- [ ] **M1-C21** Extend M1-A3/A6–A10 without replacing their live terminal requirements. Use original HKOS logo and creator byline, real progress and inactive subsystem icons that animate only during actual initialization, then become stable and visibly ready. Show pending/initializing/ready/degraded/failed states for kernel, memory, storage, graphics, audio, network, security and desktop; handle parallel initialization and unknown-duration stages honestly. Maintain bounded real event log, concise/detail modes, pause/scroll and diagnostics. Login/lock screen offers user selection, avatar, password/PIN where securely implemented, supported biometrics only after qualification, keyboard layout, accessibility, network status and power actions. Never leak secrets in boot or login logs. Provide smooth desktop handoff, lock/unlock, switch user and logout with session isolation. Shutdown explains actual pending writes, apps and updates; allow cancellation where safe and never claim completion before durability. Installer uses the same visual identity, clear steps, actual progress and destructive confirmation.

**Acceptance evidence:** Verify real boot event synchronization, failure paths, low-resolution layout, reduced motion, multiple users, failed authentication, lock privacy, logout, shutdown with unsaved work and installer interruption.

##### M1-C22 — Accessibility, localization and input (G09-B, G26-A)

- [ ] **M1-C22** Implement keyboard-only access to all core workflows, visible focus, logical traversal, semantic accessibility tree, names/roles/states, screen reader integration, text scaling, magnifier, high contrast, reduced motion/transparency, color-vision-safe status, sticky/filter keys, on-screen keyboard and visual alternatives to sound. Support mouse, keyboard and qualified touch/controller input; gestures for overview/workspaces, scrolling and pinch where supported. Provide Windows-familiar shortcuts by default (Win, Win+E, Win+D, Alt+Tab, Alt+F4, Ctrl+C/V/X/Z, F2, Delete), optional macOS-style mappings and Linux conventions without conflicts. Allow remapping and reset; reserve secure shortcuts. Use scalable layouts, Unicode, locale-aware dates/numbers, translation resources and RTL testing. Use WCAG 2.2 AA contrast and interaction principles as a design benchmark, not an automatic desktop compliance claim; target 4.5:1 normal text, 3:1 large text and meaningful control boundaries.

**Acceptance evidence:** Complete core tasks keyboard-only and with screen reader; test 200% text, high contrast, reduced motion, long translations, RTL, alternate keyboard layouts and input disconnect/reconnect.

##### M1-C23 — Adaptive performance and rendering profiles (G09-C, G18-A/B)

- [ ] **M1-C23** Provide Safe (software/solid), Lightweight (minimal motion), Balanced (shadows/limited blur), Premium (qualified acceleration/glass) and Enthusiast (optional advanced effects) rendering profiles. Detect CPU/GPU/RAM/display capabilities and choose conservative defaults with manual override and rollback. Budget textures, thumbnails, caches, animations and widget refresh; stop hidden/occluded work where safe, throttle on battery/thermal pressure, and prioritize foreground input. Support native refresh rates and independent scaling on qualified displays; target 1920×1080 live default with safe fallback, test low resolutions and high DPI; 4K/8K only when supported. Proposed targets on documented reference hardware: common input-to-visible response under 50 ms, menu response under 100 ms, cached search under 100 ms, 16.67 ms frame budget at 60 Hz and 8.33 ms at 120 Hz, lightweight shell 150–300 MB and balanced 300–600 MB incremental memory, idle CPU below 1% on modern reference hardware. Measure rather than assert; define process boundaries, workload, sampling and p50/p95/p99. Publish actual results and approved deviations; do not silently lower targets.

**Acceptance evidence:** Benchmark cold/warm launch, idle, window drag, search, effects, two monitors and memory pressure on Windows QEMU and approved physical profiles. Compare effects on/off, report frame drops, latency, memory, CPU/GPU, energy and fallback.

##### M1-C24 — Modern productivity and system transparency (G08-A, G10-A, G12-A, G17)

- [ ] **M1-C24** Deliver local universal command palette, workspace snapshots/templates, visual clipboard history, searchable notifications, device dashboard, task manager and permission dashboard. Task manager shows actual per-process CPU/RAM/disk/network and GPU where counters exist, process tree, app identity, resource limits and authorized start/terminate actions; distinguish unavailable metrics from zero. Permission dashboard shows actual sandbox boundaries, grants and supported access history, with revoke controls. Add visual automation for a small set of deterministic local actions with preview, permissions, cancellation and audit. Provide universal preview and local file sharing where supported. Offer optional AI-assisted settings search, semantic file search and workspace suggestions through a narrowly scoped provider interface; basic shell functionality never requires AI, network, subscription or API key. Any enabled provider must protect keys, require consent for external data, enforce spending limits and resist untrusted content instructions. Full local model ecosystem, remote collaboration, phone pairing and distributed services remain later qualifications; do not expose fake working controls. Provide gaming focus mode and controller launcher only for qualified input/apps, without claims of universal game compatibility.

**Acceptance evidence:** Test actual counters, process authorization, permission revocation, offline operation, automation preview/cancel, provider denial/failure and privacy. Verify no unauthorized rearrangement, file disclosure or paid request.

##### M1-C25 — Desktop experience research and release evidence (G09, G10, G26)

- [ ] **M1-C25** Establish a Desktop Experience Research Lab using working prototypes and identical tasks, not screenshots alone. Compare familiar two-column launcher, grid and dock; glass versus solid materials; animation speed; icon styles; sound schemes; floating versus tiling layouts. Measure completion time, errors, clicks, learning, perceived responsiveness, System Usability Scale, accessibility, emotional appeal, retention and willingness to recommend. Proposed evaluation weights: task efficiency 25%, emotional appeal 20%, ease of learning 20%, visual quality 15%, customization 10%, accessibility 10%; publish methodology and raw aggregate results, not fabricated satisfaction rankings. Recruit varied Windows/macOS/Linux users, nontechnical adults, older users, developers, gamers and accessibility participants; minors only with appropriate consent. Aim for 100–200 formative participants and 1,000 voluntary beta participants as research goals, not fabricated completed studies or fixed release prerequisites. M1 requires documented representative usability sessions and resolution of release-blocking issues. Collect opt-in anonymized feedback; no mandatory telemetry. Keep screenshots, videos, logs, exact build IDs and issue-to-fix evidence.

**Acceptance evidence:** Run the M1-C7 tasks plus search, clipboard, file recovery, theme switching, accessibility, monitor changes, shell crash recovery and supported app integration. Record observed failures, retest fixes and publish limitations.

#### M1-C delivery order and definition of done

1. Inventory existing shell code, screenshots, assets, services and actual capabilities; map C1–C25 to the gate register and machine-readable requirements matrix. Preserve current working preview and create a reviewed source baseline.
2. Implement session/IPC, input, software compositor, font/layout/accessibility primitives and shared design tokens. Deliver a bootable vertical slice with actual login, desktop, launcher and one native app.
3. Implement window lifecycle, taskbar, file manager, settings, notifications, clipboard and permissions; integrate the real storage/network/process services. Test each slice in Windows QEMU before adding decoration.
4. Add multi-monitor, workspaces, tiling, previews, compatibility-app integration and recovery. Implement original artwork, themes, sounds and animation library; qualify accelerated paths separately.
5. Add personalization, adaptive profiles, productivity tools and scoped optional intelligence. Ensure offline and low-resource operation; never make external services a dependency of core desktop tasks.
6. Run automated component, integration, screenshot regression, accessibility, security, fault and performance tests; run real user sessions and fix blockers. Publish a persistent Windows test dashboard and interactive preview at every working checkpoint under M1-T.

Every C item requires implementation, automated tests where feasible, manual end-to-end verification, evidence on declared hardware, documentation and known limitations. Maintain a feature matrix with implemented/tested/unsupported/deferred states, exact build and test evidence. A screenshot, mockup, placeholder, host-only test or synthetic app is not sufficient. Core shell functions must work on the software-rendered M1 reference configuration. Hardware-dependent optional effects and input modes require a qualified configuration or an explicit unavailable state; their absence must not be hidden. Do not mark an entire parent gate complete from a tested subset. Do not advance to M2 merely because the desktop looks polished.

### M1-D — Genuine Windows and Linux app support (G12–G14, G19)

- [ ] **M1-D1** Implement HKOS's own Linux executable/runtime interfaces or lawfully reuse suitable components. Cover the ELF interpreter, required glibc ABI, file/memory/process/thread/signal/socket interfaces, desktop integration and isolation required by the first package set. On the same CPU architecture, run without a Linux guest; keep unsupported APIs visible.
- [ ] **M1-D2** Implement a no-Wine Windows personality with the PE loader and the NT/Win32, GUI, filesystem, registry, synchronization and runtime interfaces actually required by the first app set. Develop missing infrastructure independently where reuse is unsuitable. Execute real Windows EXEs on matching architecture without a Windows guest; a PE parser or synthetic fixture alone does not close this item.
- [ ] **M1-D3** Create a version-pinned public acceptance catalog *before* declaring the release: at least three independently sourced Windows applications including one GUI app and one console app, plus at least three Debian/Ubuntu packages including one GUI app and dependency-bearing package. Select redistributable or user-supplied binaries after checking licenses. Record exact versions, architecture, provenance, installation, run, file open/save, networking where relevant and uninstall results. Expand the list rather than silently changing the meaning of ‘works’.
- [ ] **M1-D4** Provide a compatibility manager that detects package/executable architecture and prerequisites, explains missing functionality, offers isolated install locations, and tracks updates. Do not promise arbitrary EXE/MSI, DRM, anti-cheat, DirectX, Linux kernel modules or third-party drivers from a small app catalog.
- [ ] **M1-D5** Support native developer essentials needed to build and test M1; .NET and additional runtimes enter the published catalog when individually working. Provide an accessible API and tests for applications and a real default software-rendering path; hardware graphics acceleration is separately qualified.

### M1 release acceptance

M1 is ready for public presentation only when all M1 items above, including the expanded M1-C9–C25 graphical shell requirements and their explicitly capability-gated variants, have passing evidence for the advertised configuration, including the live boot terminal and persistent development/test dashboard, a Windows-run preview, live USB, installation/recovery tests, two-monitor support on declared configurations, useful end-to-end desktop workflows and the real app catalog. Publish checksums, license notices/SBOM, known issues and exact support boundaries. Pass security and data-integrity checks; obtain independent review appropriate for public release. A polished pre-release preview may be shown earlier, but must be labeled as a preview and list missing features.

## M2 — HKOS 2.0: wider usability and compatibility

- [ ] **M2-A** Expand tested Windows GUI/CLI apps, PE32/PE32+, MSI and .NET versions, and Linux distribution/package coverage; extend API conformance, graphics, audio and service support from real failures.
- [ ] **M2-B** Add more PC device drivers, Wi-Fi, Bluetooth, audio, printer/camera support, safe hotplug, power management and wider firmware/monitor support. Introduce Linux-derived source driver adapters and independently developed compatibility contracts when needed; test per-device ownership and DMA isolation.
- [ ] **M2-C** Expand beyond the mandatory M1 shell baseline: qualify additional accelerated graphics hardware, advanced compositor effects, accessibility/localization coverage, touch/tablet devices, deeper application session restore and low-resource optimizations; measure real latency and usability.
- [ ] **M2-D** Expand safe filesystem writes, encryption, backup, transactional upgrades and recovery only after failure injection and Windows/Linux reference interoperability. Expand the application store with scheduled, signed, reversible updates.
- [ ] **M2-E** Expand the scoped optional M1 shell intelligence into stronger development workflows and a broader AI assistant with local inference where feasible, user consent, provider-key protection, scoped actions and cost controls.

## M3 — HKOS 3.0: broader replacement capability

- [ ] **M3-A** Qualify ARM64 PCs/tablets and separately Intel/Apple-silicon Macs; add user-mode cross-architecture translation where tested. List supported CPUs, devices and translated applications.
- [ ] **M3-B** Extend Linux driver API compatibility and independently implement NT/WDM/KMDF contracts for selected versions and devices, with broker arbitration, DMA/IOMMU and crash containment. Support parallel driver families for different devices; do not promise arbitrary drivers.
- [ ] **M3-C** Qualify Vulkan/OpenGL, DirectX paths that meet the no-Wine requirement, games and controllers on selected GPUs. Test real titles, shaders, frame pacing and recovery; report unsupported anti-cheat or DRM accurately.
- [ ] **M3-D** Deliver broader developer runtimes, containers/sandboxes, mature accessibility, administration, enterprise security and resilient upgrades. Continue expanding validated Windows/Linux applications.

## M4 — HKOS 4.0: performance and advanced ecosystem

- [ ] **M4-A** Qualify NVIDIA CUDA using matching supported GPUs, kernel/firmware/user-space/toolkit versions and genuine compute workloads; assess AMD/Intel compute backends with the same rigor. CUDA can ship earlier if safely completed, but is not an M1 blocker.
- [ ] **M4-B** Deliver advanced universal compute, private fabric, phone integration and scientific/quantum tools where their dependencies and security models are proven. Keep optional paid providers opt-in and obtain approval for billable work.
- [ ] **M4-C** Expand hardware, games and driver coverage, production-grade multi-device management, reproducible benchmarks and long-term support. Integrate research results only after independent validation and controlled upgrades.

## Gate-to-release mapping

The following existing checklists retain their IDs and wording. The shown release is the **first targeted delivery**, not a claim that the entire broad item is finished then. If an item contains broader requirements than that release's published scope, ship its M1/M2 slice first, keep the parent checkbox open and track the remaining requirements in the subsequent release. Verify each requirement against the original gate register; do not use this allocation to silently remove scope.

### M1 — first release

- [ ] **X-A** Reconcile `STATUS.md`, `REQUIREMENTS.md`, machine-readable matrix and source; create a reviewed Git baseline without overwriting user work. Map each ID below to code, test, exact revision, owner, result, evidence, dependency and status.
- [ ] **X-B** Re-run host, QEMU, integration and fault tests on the Windows host; preserve logs, screenshot, checksums and skipped/failed tests. Publish honest hardware/application matrices. Physical tests require backup and explicit approval.
- [ ] **X-C** For each gate research mature upstream implementations and compare license, functionality, security, maintenance, dependencies and porting effort before major new implementation. Maintain SBOM, source provenance and vulnerability/update monitoring; comply with notices and copyleft obligations.
- [ ] **X-D** Package manager tracks native packages, compatibility runtimes, drivers, upstream versions/revisions, patches and dependencies. Discover signed releases/advisories, show update details, support manual, automatic and user-scheduled updates, offline packages, metered networks, rollback and health checks. Hot-reload/restart isolated services when safe; explain and schedule reboot when kernel, active drivers or ABI changes require it. Never promise all updates are rebootless. Use signed, expiring, rollback-resistant metadata and pinned trust roots; do not install arbitrary upstream commits without review. Candidate: [The Update Framework](https://github.com/theupdateframework/specification).
- [ ] **X-E** Define creator credit, authorship and metadata policy: About screen names Marco as creator; optional user-authorized YouTube bookmark/homepage on bundled browsers; opt-in donation links and store/monetization disclosures. Preserve actual upstream authorship, timestamps and licenses; do not falsely attribute third-party files or manufacture creation dates. Headers only where format and license permit; generated/binary files use metadata instead.
- [ ] **X-F** Choose core license after reviewing dependencies and obtaining appropriate legal advice. Permissive MIT/Apache-2.0 alternatives can allow commercial services and proprietary add-ons; copyleft components impose their own obligations. Open-source licensing does not require the app store, paid support or separately licensed services to be free. Define contributor, trademark, patent, privacy and marketplace revenue terms; no license choice is implied by this backlog.
- [ ] **X-G** Build hardware discovery and capability policy for AMD/Intel x86-64, ARM64 PCs/tablets and separately qualified Intel/Apple-silicon Macs. Select safe graphics, power, memory and background-service profiles automatically; expose overrides and diagnostics, benchmark under defined workloads, prevent thermal overload and recover from bad policy. Unsupported hardware must be reported, not promised to work. Track architecture-specific boot, MMU, interrupts, SMP, device firmware, driver and recovery evidence.
- [ ] **X-H** Resolve contradictory status records with fresh evidence: the matrix lists BIOS as not implemented while `STATUS.md` reports QEMU BIOS boot; the matrix also describes signals more narrowly than the status report. Record exact build, test environment, date and result for each claim rather than assuming either record is authoritative.
- [ ] **X-I** For every candidate in all 26 gate sections, record the exact upstream revision and release date, component-level license and provenance, last maintenance/security review, dependency tree, build/port assumptions, estimated effort, alternatives, evaluation test and accept/reject decision. Research links here are candidates, not an assertion that the projects have been integrated or exhaustively compared.
- [ ] **G01-A** Rerun UEFI/BIOS, ACPI, framebuffer, separate kernel/initramfs, CPU detection, timers, APIC, SMP, panic, genuine double fault and memory-protection tests on Windows QEMU; compare logs to the current source and update the matrix. Confirm no physical disk writes.
- [ ] **G01-B** Finish PCI routing behind bridges, ACPI events, battery/thermal/button handling and hardware-specific fallback; qualify physical machines separately. Preserve safe per-CPU exception stacks and halt/report paths.
- [ ] **G01-C** Ship tested live USB image, boot/recovery checklist and hardware matrix; keep ARM64 and Apple platform bring-up as separately tested ports, not an x86 setting.
- [ ] **G01-D** Evaluate/reuse [rust-osdev UEFI](https://github.com/rust-osdev/uefi-rs), [ACPI](https://github.com/rust-osdev/acpi), existing `stable-aml` integration and firmware specifications; pin revisions and test port assumptions.
- [ ] **G01-E** Harden `BootInfo::valid` and descriptor traversal against address-plus-length and framebuffer-size overflow; validate alignment, descriptor extents and actual accessible mapped ranges before dereferencing. Add malformed-map and overflow tests on both loader paths. Evidence: `boot-abi/src/lib.rs`.
  - Current review: Implemented range and overflow guards; 10 host tests passed. Verify actual mappings and both boot paths.
- [ ] **G01-F** Provide architecture-specific PCI configuration, interrupt and memory-mapping foundations on x86-64, then separately on ARM64; verify BAR handling, PCIe capabilities and device discovery in QEMU and on approved physical machines.
- [ ] **G02-A** Verify kernel/user privilege transitions, ABI versioning, syscall validation, process/thread lifetime, preemption, context/FPU/TLS switching, IPC/capabilities, waits, signals, futexes, cleanup and security boundaries under SMP stress and fuzzing.
- [ ] **G02-B** Complete accounting, priority policy and resource quotas; resolve documented NUMA/TLB race limitations and test process failure without kernel compromise.
- [ ] **G02-C** Evaluate [rust-osdev x86_64](https://github.com/rust-osdev/x86_64) and [Rust compiler](https://github.com/rust-lang/rust) components where useful; do not replace the original HKOS kernel with a Linux distribution.
- [ ] **G02-D** Enforce a documented process-control policy before `KILL`: authorize same owner or an explicit capability, protect system services, and test unrelated users, descendants and privileged callers. Evidence: `kernel/src/syscall.rs` and `kernel/src/process.rs`. Current initial processes all inherit uid 1000, so multi-user isolation also requires a real identity/session model.
  - Current review: Same-user/root checks implemented; targeted host regression passed. Verify real multi-user sessions and concurrency.
- [ ] **G02-E** Roll back process registration, handles, threads and address-space resources when `fork` or channel creation fails; fault-inject every allocation and invalid output pointer, then verify table counts and frame counts return to baseline. Evidence: `kernel/src/process.rs` and `kernel/src/syscall.rs`.
  - Current review: Fork/exec and handle-pair rollback implemented; targeted host regressions passed. Verify native syscall and resource-failure paths.
- [ ] **G03-A** Validate buddy/slab, W^X, demand paging, copy-on-write, page cache, quotas, leak/fragmentation, zero-on-reuse and cross-process isolation under stress.
- [ ] **G03-B** Run real QEMU low-memory reclaim/swap/OOM recovery, corruption and process-isolation tests; resolve huge-page and TLB-shootdown restrictions and test physical NUMA before hardware claims.
- [ ] **G03-C** Complete managed generational GC roots, safepoints, write barriers, remembered sets, finalization policy, cycle handling and pause/throughput measurements; native kernel objects retain explicit ownership.
- [ ] **G03-D** Evaluate existing project `gc/` and established language runtime collectors such as [.NET runtime](https://github.com/dotnet/runtime); assess portability and licensing before integration.
- [ ] **G03-E** Propagate file-page writeback and quota errors through `MSYNC` and unmap; retain dirty data on failure. Specify whether sync means cache flush or durable storage and use the latter only after the filesystem transaction and block flush succeed. Inject disk-full, load and quota failures and verify contents after reboot. Evidence: `kernel/src/mm/vmm.rs` and `kernel/src/mm/page_cache.rs`.
  - Current review: Error propagation and retention implemented; targeted host regressions passed. Verify durable sync and reboot behavior.
- [ ] **G03-F** Make partial huge-page unmapping failure atomic, or preallocate all required page-table splits before changing VMA metadata. On allocation failure verify all mappings, accounting and TLB state remain consistent. Evidence: `kernel/src/mm/vmm.rs`.
  - Current review: Fallible preparation moved before VMA removal. Verify huge-page failure paths, SMP and TLB correctness.
- [ ] **G03-G** Provide pinned, page-aligned DMA allocations, physical/IO virtual mappings, cache coherency and mapping lifetime tracking; test boundary conditions, memory pressure and cleanup on device failure.
- [ ] **G04-A** Complete and fuzz block layer, partitioning, HKFS2 journaling/COW, mount/unmount, permissions, quotas, snapshots, indexing, trash, recovery, power-cut and backup workflows on disposable images.
- [ ] **G04-B** Deliver safe FAT/exFAT/NTFS/ext4 read/write progressively with dirty/hibernated read-only refusal, ACLs, checksums, journal replay, rollback, Windows/Linux reference interoperability and physical power-loss qualification. Preserve strict current opt-in experimental NTFS/ext4 safeguards; no production writes until independently validated.
- [ ] **G04-C** Implement USB storage and VirtIO block, device removal safety and foreign-filesystem fallback; qualify Btrfs/XFS capabilities separately.
- [ ] **G04-D** Evaluate existing `ext4/`, [e2fsprogs](https://git.kernel.org/pub/scm/fs/ext2/e2fsprogs.git/), [ntfs-3g](https://github.com/tuxera/ntfs-3g) and [exfatprogs](https://github.com/exfatprogs/exfatprogs) for source-porting/reference tests, not automatic native support; audit GPL and filesystem recovery semantics.
- [ ] **G04-E** Move synchronized-file bookkeeping to successful commit boundaries and make HKFS2 commit failures recoverable or explicitly poison the session until remount/recovery. Fault-inject every data, journal, metadata and flush step; after retry or reopen verify acknowledged changes and filesystem consistency. Evidence: `kernel/src/fs/persist.rs` and `kernel/src/pure/hkfs2.rs`.
  - Current review: Post-commit bookkeeping and retry intent implemented; host regressions and HKFS2 fault-injection tests passed. Broader crash/reopen coverage remains.
- [ ] **G04-F** Make quota accounting decrease on truncation and removal and charge the actual file owner consistently; test truncate, growth, unlink, restart and failed operations. Evidence: `kernel/src/fs/mod.rs`.
  - Current review: Shrink and overwrite size accounting added and unit-tested. Permanent deletion and caller-versus-owner charging remain unresolved.
- [ ] **G04-G** Enforce caller traversal/read permissions for indexing and search and explicit ownership/authorization for snapshot creation, enumeration and restore; revalidate targets during restore. Add cross-user confidentiality and unauthorized mutation tests. Evidence: `kernel/src/syscall.rs`, `kernel/src/fs/mod.rs`, `kernel/src/fs/persist.rs`.
  - Current review: Search authorization and root-only snapshot checks implemented; targeted host regressions passed. Verify real multi-user and race scenarios.
- [ ] **G05-A** Build a driver broker and native ABI with per-device matching, resource arbitration, IOMMU/DMA isolation, interrupt routing, hotplug, power, signing, crash recovery and rollback. Allow native, Linux-ported and Windows-compatible drivers on different devices concurrently; never bind conflicting drivers to one device without a defined filter/share model.
- [ ] **G05-C** Complete PCIe, USB hubs/storage, VirtIO devices, GPU/audio/input/network, Wi-Fi, Bluetooth, printers, cameras and power across a published device matrix. Test fault isolation, DMA and physical hardware.
- [ ] **G05-F** Inventory NVIDIA, AMD, Intel and virtual display PCI functions, subsystem IDs and topology; report detected versus driver-bound versus accelerated separately. Initial vendor identification is present in `kernel/src/pure/gpu.rs`; subsystem identity, topology, hardware verification and driver binding remain open.
- [ ] **G06-A** Complete TCP client/server, UDP, IPv4/IPv6, sockets, DHCP, DNS, routing, firewall, reconnect and diagnostics; fuzz packets, test conformance, isolation and measure latency/throughput.
- [ ] **G06-B** Add Wi-Fi, Bluetooth, VPN, proxy, captive portal, TLS/certificate validation and user configuration using audited components; no silent network access.
- [ ] **G06-C** Evaluate [smoltcp](https://github.com/smoltcp-rs/smoltcp) and [rustls](https://github.com/rustls/rustls) against kernel/user-space requirements, supported protocol coverage and licensing.
- [ ] **G06-D** Validate every TCP option's full extent against the TCP header before reading it; reject a zero MSS and guarantee output loops make progress. Add checksum-valid malformed option and zero-MSS regression cases and fuzz network input. A truncated MSS option can currently index beyond the packet and panic; a zero MSS can make the transmit loop repeatedly generate empty segments while holding the connection lock. Evidence: `kernel/src/pure/net.rs`, `kernel/src/tcp.rs`.
- [ ] **G06-E** Validate reset sequence numbers and handshake state, implement proper zero-window behavior, and use unpredictable initial sequence numbers and collision-safe ephemeral ports; test forged resets, window reopening, sequence wrap and retransmission. Evidence: `kernel/src/tcp.rs`.
- [ ] **G07-A** Implement secure boot chain, signed updates/rollback prevention, TPM and recovery, capability permissions, least privilege, sandbox, audit, ASLR/NX/W^X and safe entropy failure.
- [ ] **G07-B** Integrate disk encryption with integrity strategy and recovery keys, authenticated file encryption, Argon2id, TLS and vetted post-quantum primitives; test known-answer vectors, tampering, key rotation and recovery. Obtain independent review before security claims.
- [ ] **G07-C** Evaluate existing RustCrypto dependencies and [RustCrypto](https://github.com/RustCrypto), [rustls](https://github.com/rustls/rustls), and [TUF](https://github.com/theupdateframework/specification); verify feature flags, licenses and trusted upstream releases.
- [ ] **G07-D** Define fail-closed entropy semantics for user-facing random bytes and secrets. Test hardware-source failure, reseeding failure, initialization and repeated boots; avoid treating deterministic timing alone as proven cryptographic entropy. Evidence: `kernel/src/random.rs`, `kernel/src/syscall.rs`.
- [ ] **G08-A** Build service supervision, dependency ordering, restart/backoff, audit/logging, opt-in crash reports, resource accounting, locale/time/accessibility/settings, transactional updates, backup and recovery; verify offline boot and failed-update rollback.
- [ ] **G08-B** Provide out-of-box signed repository catalog and dependency solver for HKOS-native packages and compatible Debian/Ubuntu packages in isolated Linux personalities; distinguish architecture, ABI, package scripts, runtime dependencies and licensing. Direct repository access is not equivalent to compatibility. Do not execute arbitrary maintainer scripts with unrestricted privileges.
- [ ] **G08-C** Provide curated free Windows applications where redistribution is allowed, plus user-supplied EXE/MSI installation in isolated prefixes. Review repository and application terms; never bundle proprietary binaries without rights.
- [ ] **G08-D** Implement update tracking/scheduling, upstream provenance, rebootless service replacement where safe, staged kernel/driver updates, signatures, rollback and user consent as X-D. Evaluate [APT](https://salsa.debian.org/apt-team/apt), [libsolv](https://github.com/openSUSE/libsolv), [Flatpak](https://github.com/flatpak/flatpak) and [TUF](https://github.com/theupdateframework/specification); each needs platform/ABI and license assessment.
- [ ] **G09-A** Deliver a visually distinctive, polished, responsive desktop: compositor, fonts, input, window management, animations, themes, wallpaper, screensavers, original sounds and effects; software fallback and automatically reduced effects for low-end hardware. Test usability, not just screenshots.
- [ ] **G09-B** Implement multi-monitor/mixed-DPI, snap, virtual desktops, live previews, drag between monitors, color, accessibility, keyboard/assistive input and localization; test screen reader and old/new hardware profiles.
- [ ] **G09-C** GPU abstraction and accelerated Vulkan/OpenGL paths with explicit driver matrix; benchmark input latency, frame pacing, energy and memory on matched workloads.
- [ ] **G09-D** Evaluate [Mesa](https://gitlab.freedesktop.org/mesa/mesa), [Vulkan Loader](https://github.com/KhronosGroup/Vulkan-Loader), [FreeType](https://gitlab.freedesktop.org/freetype/freetype) and [HarfBuzz](https://github.com/harfbuzz/harfbuzz); they require platform, graphics and license integration, not direct drop-in use.
- [ ] **G10-A** Finish Start/search/taskbar/tray, desktop icons, context menus, notifications/calendar, settings, clipboard, drag/drop, virtual workspaces and familiar shortcuts with original assets and accessible design.
- [ ] **G10-B** Complete graphical file manager, previews, thumbnails, associations, archives, storage usage, safe Windows/Linux volumes, network shares, trash, file transfer and search; test permissions, accessibility, localization and recovery.
- [ ] **G10-C** Implement creator credit, opt-in browser channel links and donation pathways per X-E; no misleading default application or paid service.
- [ ] **G10-D** Evaluate [libarchive](https://github.com/libarchive/libarchive), [AppStream](https://github.com/ximion/appstream) and accessibility components; port only after API, privilege and license review.
- [ ] **G11-A** Create simple bootable USB creator, live offline desktop and installer, persistent live option, hardware preflight, safe target selection with serial/capacity/system-disk protection, backup warnings and explicit destructive confirmation.
- [ ] **G11-B** Implement partition previews, dual boot, encrypted installation, recovery media, updates/rollback and accessibility; test clean and existing-OS disk images, interrupted installs and signature rejection before hardware use.
- [ ] **G11-C** Evaluate [Calamares](https://github.com/calamares/calamares) and [Ventoy](https://github.com/ventoy/Ventoy) as references/possible ports, with dependency, GPL and boot-chain review; neither automatically supports HKOS.
- [ ] **G12-A** Deliver stable versioned native ABI, ELF loader/dynamic linker, libc/POSIX subset, terminal/shell, debugger, SDK, package manifests, graphics/audio/network APIs and documentation. Compile/run sample apps and conformance suites.
- [ ] **G12-B** Provide isolated runtimes and right-click Run Project for PHP/Composer/Laravel, Python, Node/React, Java, .NET, Rust, C/C++, Go and feasible Swift, local databases/services, HTTPS, logs and debugging; version pinning, permissions and dependency cleanup.
- [ ] **G12-C** Evaluate [LLVM](https://github.com/llvm/llvm-project), [Rust](https://github.com/rust-lang/rust), [.NET runtime](https://github.com/dotnet/runtime) and [Python](https://github.com/python/cpython); each requires HKOS platform ports and licensing review.
- [ ] **G13-A** Implement ELF32/64, loader/linker, Linux syscall personalities, signals/futex/epoll/mmap, proc/sys, libc and dynamic library ABI, packages, permissions and architecture-specific behavior; test real CLI and GUI programs without a Linux guest on matching architecture.
- [ ] **G13-B** Support Debian/Ubuntu repository packages with signed metadata, dependency resolution, isolated per-app environments, safe script execution, updates and compatibility reporting; never imply all packages or kernel modules work.
- [ ] **G13-C** Evaluate [musl](https://git.musl-libc.org/cgit/musl/), [glibc](https://sourceware.org/git/?p=glibc.git), [Linux UAPI](https://github.com/torvalds/linux) and [APT](https://salsa.debian.org/apt-team/apt) for documented interfaces, license and porting—not as the HKOS kernel. Create per-syscall test matrix and reference-system differential tests.
- [ ] **G13-D** Start the Linux personality with an x86-64 ELF dynamic loader, Linux syscall translation and process isolation, then differential-test syscall semantics against Linux with small programs before installing a signed Debian package and its dependency closure. Keep repository scripts sandboxed and report per-package results. Adopt Linux UAPI definitions subject to license review, not the Linux kernel as the HKOS kernel.
- [ ] **G13-F** Implement missing Linux user/kernel-facing APIs independently when reuse is unsuitable. Maintain a per-architecture and Linux-version behavior matrix with syscall arguments, errors, concurrency and security semantics; differential-test actual Debian applications and device interfaces before recording compatibility.
- [ ] **G14-A** Independently implement or lawfully port PE32/PE32+, NT/Win32, DLL loader, process/thread/memory, registry, COM, filesystem, GUI, IPC, networking, exception, security and synchronization semantics. No Wine runtime or Wine-derived code under the user's present constraint; assess other candidates and licenses independently. Prove matching-architecture EXE execution without Windows guest.
- [ ] **G14-B** Support MSI/EXE, isolated prefixes, .NET and Visual C++ dependencies where lawful, installation/uninstall, sandbox, app-specific compatibility diagnostics and updates; test real GUI/CLI apps and versioned API matrix. DRM/anti-cheat/kernel drivers are separate vendor-dependent cases, never bypass them.
- [ ] **G14-C** Evaluate [ReactOS](https://github.com/reactos/reactos) by component and provenance; its GPL obligations, dependencies and any shared Wine-derived code must be audited, and components conflicting with the no-Wine requirement must not be used. Evaluate [.NET runtime](https://github.com/dotnet/runtime) and [Windows API documentation](https://learn.microsoft.com/en-us/windows/win32/) for independent ports.
- [ ] **G14-D** Implement a no-Wine Windows personality in vertical slices: PE loader and relocations; NT object, memory and thread model; NTDLL/Win32 process, file, registry and synchronization interfaces; then GUI, COM, installers and application runtimes. Maintain executable/API/version/architecture test matrices. Audit every ReactOS candidate for Wine provenance and license before considering reuse; do not include components that violate the no-Wine requirement.
- [ ] **G14-E** Implement HKOS-owned NT/Win32 compatibility interfaces independently when compliant reusable code is unavailable, including ABI versioning, loader, system calls, object and process semantics, registry, synchronization, exceptions, security and graphical APIs. No Wine-derived runtime or code; use documented interfaces and independently developed tests.
- [ ] **G16-A** Provide functioning browser, office, media, mail, calendar, PDF/image viewer, archive, calculator, terminal/editor, network and partition tools; test open/save/print, playback, browsing and offline behavior. No placeholder shortcuts.
- [ ] **G16-B** Package and maintain upstream apps with signed updates and user-controlled scheduling; creator credit, optional channel bookmark and donations follow X-E.
- [ ] **G16-C** Evaluate [Firefox](https://github.com/mozilla/gecko-dev), [LibreOffice](https://github.com/LibreOffice/core), [VLC](https://github.com/videolan/vlc), [Thunderbird](https://github.com/mozilla/releases-comm-central) and [7-Zip](https://github.com/ip7z/7zip); check actual upstream source, trademarks, licenses, dependencies and porting costs.
- [ ] **G18-A** Detect CPU/GPU/RAM/storage/battery/thermal capabilities; dynamically select supported features, resolution, effects, background work, cache and power profiles with safe fallback, user override, audit and rollback. Do not guarantee every old or unsupported device works.
- [ ] **G18-B** Implement fairness, affinity/NUMA, foreground latency, resource quotas, I/O priorities, bounded prefetch/compression and safe autotuning; measure p50/p95/p99, energy, thermals, regressions and long-term responsiveness under identical workloads.
- [ ] **G18-C** Evaluate [hwloc](https://github.com/open-mpi/hwloc) and [Google Benchmark](https://github.com/google/benchmark) as portable topology/measurement candidates; OS integration and licensing require review.
- [ ] **G26-A** Finish supported hardware/application matrices, fuzzing, static analysis, SBOM, licensing, independent security review, accessibility/localization, signed installer, reproducible build, recovery drills and regression budgets.
- [ ] **G26-B** Run every mandatory gate on the declared hardware and application set; publish exact evidence, known issues, support lifecycle and rollback. Keep experimental functions opt-in. No universal compatibility, performance or scientific claims without evidence.
- [ ] **G26-C** Evaluate [Syft](https://github.com/anchore/syft), [Grype](https://github.com/anchore/grype), [cargo-audit](https://github.com/rustsec/rustsec), [OSS-Fuzz](https://github.com/google/oss-fuzz) and [TUF](https://github.com/theupdateframework/specification), with pinned versions and documented security model.
- [ ] **G26-D** Build new preview artifacts in a separate staging directory, verify all checksums and boot tests, then atomically publish while retaining the last working package on any failure. Test interrupted build and publication. Evidence: `scripts/package.ps1`.
  - Current review: Staged publication and prior-preview preservation implemented; host transaction test passed. Full package build and boot verification remain.

### M2 — wider usability

- [ ] **G05-B** Port Linux drivers individually or develop version-specific shims; assess Windows WDM/KMDF/UMDF compatibility separately. Test actual device/version/architecture combinations and licensing. Arbitrary binary drivers cannot be assumed portable; preserve safe fallback and explicit unsupported status.
- [ ] **G05-D** For NVIDIA CUDA assess [NVIDIA open GPU kernel modules](https://github.com/NVIDIA/open-gpu-kernel-modules), required matching firmware/user-space components and vendor terms; a Linux module alone is insufficient on HKOS. Independently validate CUDA runtime/toolkit redistribution, GPU/architecture support and actual compute tests. Assess AMD/Intel GPU stacks and appropriate vendor APIs with equivalent rigor.
- [ ] **G05-E** Implement separate driver domains with a broker arbitrating a single device owner, DMA mappings and interrupts. Build Linux source-driver adapters against a pinned kernel API subset and a separately versioned NT driver environment; use test devices before GPU/storage. Concurrent families means different devices can run simultaneously, not that two drivers can freely control the same hardware. Windows driver signing, kernel ABI differences, proprietary firmware and vendor redistribution may prevent some drivers from working.
- [ ] **G05-G** Implement device ownership, PCI BAR reservation, safe MMIO, bus mastering controls, MSI/MSI-X routing, interrupt synchronization, hotplug and reset. Verify competing drivers cannot bind the same function and resources unwind after failed probe.
- [ ] **G05-H** Implement and verify IOMMU DMA isolation (Intel VT-d, AMD-Vi and separately ARM SMMU as applicable), device groups and interrupt remapping. With unavailable isolation, apply an explicit restricted fallback policy; do not silently claim isolation.
- [ ] **G05-J** Implement and test the selected Linux-compatible primitives in dependency order: object/lifetime management, allocation, synchronization and wait queues, workqueues/timers, PCI, interrupt handling, DMA/IOMMU and character-device/user-memory interfaces. Validate each against small representative drivers before attaching the GPU driver; do not assert general Linux module binary compatibility.
- [ ] **G05-M** If existing Linux kernel code cannot be reused or ported appropriately, implement HKOS-owned Linux kernel API compatibility for selected, versioned source drivers. Cover device and driver lifecycle, memory allocation, synchronization, workqueues, timers, PCI, interrupts, DMA/IOMMU, firmware, user-copy and error semantics. Validate each interface with differential tests and real selected drivers; fail unsupported calls explicitly.
- [ ] **G08-E** Package driver, firmware and matching user-space components as version-locked, signed sets with SBOM, notices, provenance, update compatibility checks, scheduled installation and rollback. Verify redistribution rights; reboot when an active kernel component cannot safely be replaced.
- [ ] **G09-E** Bring up the graphics path and display modesetting, buffer management and synchronization, then Vulkan/OpenGL on the selected GPU. Verify presentation, multiple displays, suspend/resume, device reset and software fallback. Evaluate [Mesa/Nouveau](https://docs.mesa3d.org/drivers/nouveau.html) separately from NVIDIA's driver and never bind both to the same device simultaneously.
- [ ] **G17-A** Deliver optional local CPU/GPU/NPU inference and cloud providers, encrypted user keys, consent, spending limits, offline mode, scoped actions, previews, confirmations, audit and rollback. Defend prompt-injection and test that untrusted content cannot acquire privileges.
- [ ] **G17-B** Integrate developer/project assistance and automation without mandatory subscription or cloud; test accessibility and provider failures.
- [ ] **G17-C** Evaluate [llama.cpp](https://github.com/ggml-org/llama.cpp), [ONNX Runtime](https://github.com/microsoft/onnxruntime) and model-specific licenses and hardware backends.

### M3 — broader replacement

- [ ] **G05-L** Build a separate Windows-driver compatibility track and broker it alongside the Linux-derived track. Specify WDM/KMDF contracts, resource isolation, signed-driver policy and supported versions; validate with a controlled test driver before vendor hardware drivers.
- [ ] **G05-N** Where reusable code cannot meet requirements, implement HKOS-owned NT kernel, WDM and KMDF compatibility infrastructure for explicitly selected driver/framework versions: driver entry and unload, object/handle lifetime, device stacks and PnP, IRPs and completion/cancellation, synchronization/IRQL semantics, memory, DMA, interrupts, power and security. Test with controlled drivers and reference behavior before vendor drivers; track unsupported contracts and isolate crashes.
- [ ] **G15-A** Separate Apple silicon hardware boot/driver port from Darwin/Mach-O application compatibility. Implement documented interfaces and legal framework reimplementations; test Intel Mac and Apple silicon models individually. No proprietary framework redistribution.
- [ ] **G15-B** Implement explicit cross-architecture translation/emulation where needed with atomics, memory-order, SIMD, JIT, exceptions, TLS and performance tests; label translation instead of claiming native execution.
- [ ] **G15-C** Evaluate [LLVM](https://github.com/llvm/llvm-project) and [QEMU](https://github.com/qemu/qemu) for permitted compiler/translation research; investigate platform boot documentation and licensing before use.
- [ ] **G15-D** Investigate [FEXCore](https://github.com/FEX-Emu/FEX/blob/main/FEXCore/Readme.md) for user-mode x86-64 to ARM64 translation. It targets AArch64 and user mode; it is not a kernel-driver translator or a ready HKOS port. Test memory ordering, faults, atomics, SIMD and JIT security before claiming a binary works.
- [ ] **G19-A** Support DirectX 9–12, DXGI, shaders, Vulkan/OpenGL, audio, controllers, launchers, shader cache, HDR/VRR, frame pacing, game mode, remote play and recording through tested components. Measure FPS, 1% lows, latency, quality, VRAM and power; distinguish generated frames.
- [ ] **G19-B** Assess [DXVK](https://github.com/doitsujin/dxvk), [vkd3d-proton](https://github.com/HansKristian-Work/vkd3d-proton) and [DirectX Shader Compiler](https://github.com/microsoft/DirectXShaderCompiler) component by component. DXVK/vkd3d commonly target Wine/Proton environments; no-Wine policy requires proving an independent HKOS-compatible build and auditing provenance/dependencies. Do not silently bundle Wine.
- [ ] **G19-D** Prototype Direct3D over a native HKOS Vulkan stack only after the Windows personality supplies the needed interfaces. [DXVK](https://github.com/doitsujin/dxvk) targets Direct3D 8–11 and documents Wine integration; [vkd3d-proton](https://github.com/HansKristian-Work/vkd3d-proton) targets Direct3D 12 and has Wine-related build dependencies. Establish provenance and an independently supported no-Wine build before adoption. Mesa's [Zink](https://docs.mesa3d.org/drivers/zink.html) translates OpenGL to Vulkan; its D3D12 Gallium driver translates in the opposite direction and is not a Direct3D-to-Vulkan solution.
- [ ] **G19-G** Qualify OpenGL, Vulkan and DirectX translation separately from CUDA; exercise real games and graphics conformance suites with measured correctness, frame timing and crash recovery. No-Wine and native-execution constraints remain in force.
- [ ] **G25-A** Deliver notebook, terminal, SDK examples, visual circuit editor, experiment runner, plots, proof tooling, profiling, fabric manager and provenance; test complete reproducible workflows and accessibility.
- [ ] **G25-B** Evaluate [JupyterLab](https://github.com/jupyterlab/jupyterlab), [Code OSS](https://github.com/microsoft/vscode), [Lean](https://github.com/leanprover/lean4) and [Jupyter kernels](https://github.com/jupyter/jupyter_client), including trademark and runtime dependencies.

### M4 — advanced ecosystem

- [ ] **G05-I** Select a pinned NVIDIA open-module revision and one supported test GPU. Inventory Linux interface dependencies, C toolchain/link requirements, exported symbol contracts, kernel thread/workqueue/timer/synchronization use, PCI, DMA and UVM needs. Compare a targeted HKOS adapter with a pinned Linux compatibility layer; port only necessary code under its actual license, preserving notices.
- [ ] **G05-K** Integrate the selected NVIDIA kernel component with the adapter, probe and initialize one GPU, load the matching GSP firmware where required, and test shutdown, suspend/resume, reset, device loss and recovery. Prevent DMA or interrupt activity after teardown and maintain software framebuffer fallback.
- [ ] **G13-E** Implement the Linux user ABI needed by the selected NVIDIA user-space libraries: ELF loader, dynamic linker, libc, device nodes, relevant ioctls, memory mappings, threads and synchronization. Inventory exact calls from pinned components and differential-test them against their supported Linux environment.
- [ ] **G19-C** Deliver NVIDIA CUDA only on supported hardware with a tested driver, matching user-space runtime/toolkit, permissions and vendor redistribution terms; also assess AMD ROCm and Intel compute alternatives. Test real kernels and versions; translation or Linux driver code alone does not establish support.
- [ ] **G19-E** Prototype NVIDIA support only with a matched supported GPU, Linux-kernel compatibility/port, GSP firmware and matching NVIDIA user-space components. The [open GPU modules](https://github.com/NVIDIA/open-gpu-kernel-modules) are not a complete CUDA stack; establish licensing and redistribution separately, then test real compute kernels and device reset. Provide unsupported-device fallback.
- [ ] **G19-F** Match GPU, kernel driver, firmware, NVIDIA user-space driver and CUDA toolkit versions; verify the [CUDA compatibility guidance](https://docs.nvidia.com/deploy/cuda-compatibility/) and licensing. Test device enumeration, allocation, host/device copies, kernel execution, numerical correctness, error handling and multi-process isolation on real NVIDIA hardware. Report exact combinations and unsupported configurations.
- [ ] **G20-A** Implement typed task graph, buffer ownership, CPU/GPU/NPU discovery, capability negotiation, deadlines/cancellation, cost/energy/transfer model, isolation and deterministic fallback; verify numerical equivalence, device loss and quotas.
- [ ] **G20-B** Evaluate [OpenCL ICD Loader](https://github.com/KhronosGroup/OpenCL-ICD-Loader), [oneAPI Level Zero](https://github.com/oneapi-src/level-zero) and [ONNX Runtime](https://github.com/microsoft/onnxruntime); backends require actual drivers and independent licensing validation.
- [ ] **G20-C** Connect the qualified CUDA path to the compute scheduler with resource limits, cancellation, device-loss handling and CPU fallback; independently validate results and benchmark end-to-end transfer costs.
- [ ] **G21-A** Implement state-vector reference plus appropriate stabilizer, sparse, tensor or decision-diagram backends, circuit IR, measurement/noise, seeded sampling, resource budgets and exact/approximate labels. Compare Bell/GHZ/QFT and random circuits to independent references; no fabricated advantage.
- [ ] **G21-B** Evaluate [Qiskit Aer](https://github.com/Qiskit/qiskit-aer), [Stim](https://github.com/quantumlib/Stim) and [QuEST](https://github.com/QuEST-Kit/QuEST) for host and HKOS portability, licenses and benchmark baselines.
- [ ] **G22-A** Provide optional classical provider adapters, authenticated jobs, topology/calibration, transpilation, shot limits, cancellation, cost approval, simulator fallback and provenance. No paid job without explicit approval; no claim that desktop code runs on qubits.
- [ ] **G22-B** Evaluate [Qiskit](https://github.com/Qiskit/qiskit) and provider SDKs; test mock provider first and real hardware only with authorization.
- [ ] **G23-A** Implement opt-in authenticated pairing, encrypted transport, trust groups, sandboxed workers, signed tasks, quotas, cancellation, retry/checkpoint, scoped caches and revocation. Test hostile peer, network loss and verified results.
- [ ] **G23-B** Compare local and remote performance including transfer/verification/energy; never represent remote RAM as local RAM. Evaluate [Wasmtime](https://github.com/bytecodealliance/wasmtime) and [libp2p](https://github.com/libp2p) for portable sandbox/transport with security review.
- [ ] **G24-A** Implement Android companion with visible consent, foreground restrictions, charging/Wi-Fi/battery/thermal controls, file/clipboard permission and immediate revoke; test lifecycle, loss and abuse.
- [ ] **G24-B** Scope iOS functionality to platform-approved execution and separate macOS/Xcode signing; no rooting/jailbreaking or automatic process migration. Evaluate [Android NDK](https://github.com/android/ndk) and portable WASM runtimes.
- [ ] **G26-E** Preserve logs, driver/firmware/toolkit hashes and device IDs for reproducible hardware qualification. Add malicious-input, stress, fault-injection, suspend, upgrade and rollback tests; do not close a GPU item from detection or a host-only test.

### Separate research program

- [ ] **R01-A** Symbolic/functional states: exact small-circuit equivalence and scaling versus relevant references.
- [ ] **R02-A** Implicit entanglement/interference and adaptive qudits: formal semantics or stated error bounds.
- [ ] **R03-A** Hybrid tensor/sparse/neural/decision representations: include conversion, approximation and worst-case growth.
- [ ] **R04-A** Lazy computation/dequantization: end-to-end complexity including input/output and sampling.
- [ ] **R05-A** New primitives/geometric computation: formal semantics, reference interpreter, independent reproduction.
- [ ] **R06-A** Cross-workload reuse/compiler: prove purity, isolation and invalidation; measure net benefit.
- [ ] **R07-A** Quantum-inspired optimization: compare strong classical baselines at equal quality and latency.
- [ ] **R08-A** Cryptographic research: public/synthetic vectors, peer review and independent cryptanalysis before production proposals.
- [ ] **R09-A** Theorem discovery: machine-check proofs where feasible, independent expert review and novelty search.
- [ ] **R10-A** Promote only independently validated improvements through versioned, signed, optional modules with resource limits, security/performance gates and rollback. Research never blocks milestone 1.


---

# Approved scope extension — 10 December 2026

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


# Verification-only register (8 additional original tickets)

# Release4 — implemented work moved out of active coding queue

These eight entries have source implementation evidence, not fresh qualification. Original acceptance criteria remain mandatory.

### 024 — M1-A6 High priority: live boot terminal

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Keep the branded boot screen, floating subsystem icons and real progress bar visible, and add an embedded, MS-DOS-inspired scrolling text panel directly beneath the progress bar. On typical screens target approximately two-thirds of screen width, centered and fully inside the display; adapt height, font, wrapping and margins for smaller resolutions so no content extends below the screen. Offer a legible high-contrast and accessible presentation.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence.

- **Release4 source review:** kernel/src/ui/boot.rs; pure/boot_progress.rs; STATUS M1-A6.
- **Remaining verification:** Repeat low-resolution and physical display acceptance under 027.

### 025 — M1-A7 High priority: truthful live events

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Feed the panel from actual boot, initialization, device detection, test, warning and error events as they occur, including early events buffered before the framebuffer is ready. Preserve event order, associate events with real subsystems and show status without fabricating output, delays or success. Keep a bounded log buffer, handle concurrent producers without blocking boot, and preserve the serial/diagnostic output path. Redact passwords, keys and other secrets.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence.

- **Release4 source review:** kernel/src/ui/boot.rs capture; pure/boot_log.rs redaction tests; STATUS M1-A7/A9.
- **Remaining verification:** Verify current concurrency, drop accounting and redaction; loader output remains serial-only.

### 035 — G02-E 

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Roll back process registration, handles, threads and address-space resources when `fork` or channel creation fails; fault-inject every allocation and invalid output pointer, then verify table counts and frame counts return to baseline. Evidence: `kernel/src/process.rs` and `kernel/src/syscall.rs`.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence.

- **Release4 source review:** kernel/src/process.rs discard_unstarted; tools/kernel-regressions/src/tests.rs failed_channel_publication_releases_both_handles, failed_forks_and_execs_leave_no_child_or_address_space.
- **Remaining verification:** Run fresh fault injection for every allocation and output pointer; extend coverage if missing.

### 040 — G03-E 

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Propagate file-page writeback and quota errors through `MSYNC` and unmap; retain dirty data on failure. Specify whether sync means cache flush or durable storage and use the latter only after the filesystem transaction and block flush succeed. Inject disk-full, load and quota failures and verify contents after reboot. Evidence: `kernel/src/mm/vmm.rs` and `kernel/src/mm/page_cache.rs`.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence.

- **Release4 source review:** kernel/src/mm/vmm.rs writeback_page/unmap/sync; host regressions msync_and_unmap_keep_changes_on_load_failure_then_retry, page_cache_quota_failure_is_reported_without_changing_file.
- **Remaining verification:** Verify disk-full and durable reboot semantics; forced teardown limitation remains.

### 044 — G04-E 

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Move synchronized-file bookkeeping to successful commit boundaries and make HKFS2 commit failures recoverable or explicitly poison the session until remount/recovery. Fault-inject every data, journal, metadata and flush step; after retry or reopen verify acknowledged changes and filesystem consistency. Evidence: `kernel/src/fs/persist.rs` and `kernel/src/pure/hkfs2.rs`.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence.

- **Release4 source review:** kernel/src/fs/persist.rs commit_batch; pure/hkfs2.rs every_reported_commit_failure_retains_intent_for_retry; host failed_sync_keeps_unsaved_record_and_retries_actual_disk.
- **Remaining verification:** Repeat commit fault matrix on current baseline.

### 045 — G04-F 

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Make quota accounting decrease on truncation and removal and charge the actual file owner consistently; test truncate, growth, unlink, restart and failed operations. Evidence: `kernel/src/fs/mod.rs`.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence.

- **Release4 source review:** kernel/src/fs/mod.rs charge/truncate/remove_inner; host owner_pays_and_permanent_delete_releases_quota.
- **Remaining verification:** Repeat truncation, restart and failed-operation tests; trash intentionally retains charge.

### 046 — G04-G 

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Enforce caller traversal/read permissions for indexing and search and explicit ownership/authorization for snapshot creation, enumeration and restore; revalidate targets during restore. Add cross-user confidentiality and unauthorized mutation tests. Evidence: `kernel/src/syscall.rs`, `kernel/src/fs/mod.rs`, `kernel/src/fs/persist.rs`.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence.

- **Release4 source review:** kernel/src/fs/mod.rs index_search/search_directory; fs/persist.rs snapshot_create/list/restore; syscall.rs SNAPSHOT; host search_rechecks_modes_directories_and_does_not_load_denied_files.
- **Remaining verification:** Verify restore target revalidation and cross-user mutation coverage.

### 089 — M1-A5 

- **Source / state:** Release3/HKOS_RELEASE_MILESTONES_UPDATED.md; Open checkbox; current qualification not established.
- **Implementation and acceptance:** Offer clean shutdown and reboot. Expose suspend only after it is actually working on the stated machines; do not present hibernation or fast restore as operational until tested.
- **Execution:** Apply the lane prerequisites and mandatory instructions above; locate the existing implementation and record exact files, tests and evidence.

- **Release4 source review:** kernel/src/acpi.rs flush_all/clean; pure/power.rs; STATUS M1-A5.
- **Remaining verification:** Requalify shutdown/reboot and refusal paths; inspect current suspend exposure against hardware evidence.


# Latest patch evidence (051–064)

## Patch 051
Independent 64-bit HPET observation deadline where available; UI identifies BSP-only fallback. No autonomous watchdog, hardware drain or activation. Rust/QEMU tests pending.

## Patch 052
Per-CPU HPET progress monitoring latches backwards or unchanged counter across ten local ticks; invalidates observations until reboot. No hardware drain or activation. Rust/QEMU tests pending.

## Patch 053
Generation-tagged per-vector APIC IRR/ISR bitmaps and System Information active-vector diagnostics. Hardware activation and reuse remain blocked. Rust/QEMU tests pending.

## Patch 054
Generation-validated per-CPU bitmap aggregation replaces repeated per-vector UI reads; missing participants remain unknown. Hardware activation and reuse remain blocked. Rust/QEMU tests pending.

## Patch 055
Explicit future-generation MSI vector observation request API and diagnostic UI; one outstanding request, no token reuse per epoch. No production requester or drain authorization. Rust/QEMU tests pending.

## Patch 056
Explicit live MSI diagnostic request states and pure timing boundary tests. Completion is not latched and does not authorize hardware draining or activation. Rust/QEMU tests pending.

## Patch 057
Owner-checked diagnostic request creation/release serialized with MSI registry retirement; retirement cancels matching request. HAL and System Information updated. No hardware activation; Rust/QEMU tests pending.

## Patch 058
Historical MSI observation completion retained for the live token until release; timer uses try_lock, UI distinguishes historical from live state. No hardware drain or activation. Rust/QEMU tests pending.

## Patch 059
Owner-validated HAL historical completion retrieval and atomic consumption/release. Missing completion leaves request intact. No hardware drain or activation; Rust/QEMU tests pending.

## Patch 060
Read-only PCI INTx/MSI/MSI-X control diagnostics, serialized legacy configuration snapshot and identity recheck. No hardware writes or quiescence authorization. Rust/QEMU tests pending.

## Patch 061
Read-only MSI per-vector mask/pending diagnostics for 32/64-bit capabilities; UI reports unknown when unsupported or inconsistent. Rust/QEMU tests pending.

## Patch 062
Bounded MSI-X PBA word decoding and table/PBA descriptor diagnostics. No live MMIO reads: trusted BAR extents and ownership are not established. Rust/QEMU tests pending.

## Patch 063
Read-only endpoint/bridge BAR descriptor decoding, repeated serialized snapshot and MSI-X UI. No sizing writes, trusted extents, ownership or MMIO access. Rust/QEMU tests pending.

## Patch 064
Pure memory BAR extent preflight validates supplied lengths, alignment, overflow, paired BARs and intra-function overlap. No trusted extent provider, cross-device ownership or MMIO access. Rust/QEMU tests pending.


The historical pending-test notes above are retained as originally recorded; the user subsequently reported the regression suite passed on Patch 064. Individual hardware and acceptance evidence remains pending.
