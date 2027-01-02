# HKOS implementation gap register and execution plan

> **Newer checkout:** current source inspected is 0.1.15 at `dbc8282`. Earlier 0.1.12/0.1.14 findings and proposed work are historical until individually reconciled. Current `DrmCard` reports dumb-buffer capability as 0; `FreeLibrary` has a new implementation; installer code skips formatting a matching root only when mount and fsck succeed. None of these observations alone certifies acceptance.

> **Baseline changed:** On the latest inspection the checkout was version 0.1.14 at Git `6b1140c`, after `01735e5`. The findings and source-reference inventory below were recorded against `e18bb7a` (0.1.12) and must be revalidated against the current source before implementation. Those commits describe fixes across the installer, storage, updater, Linux/network, UI and ISO; their titles are not independent acceptance evidence. For example, current `kernel/src/linux.rs` has a per-thread `sigaltstack` implementation, so the historical claim in AUD-013 that enabling it is absent is stale. Review exact implementation and runtime tests before marking its acceptance complete. Do not blindly reimplement historical findings.

Baseline: 0.1.12, Git `e18bb7a` (14 December 2026). This is a source-linked planning and reconciliation register, not a completed line-by-line audit or a fresh acceptance run. It preserves all 291 tracker entries and the original backlog acceptance text where found; eight verification-only entries may appear outside that tracker. Claims in the existing tracker are historical claims, not independently verified conclusions. Source and acceptance must be inspected per item before implementation. This file does not change the ticket status register.

## Operating rules for every ticket

1. Read AGENTS.md, DECISIONS.md, STATUS.md and existing implementation; follow call paths into production and identify whether functionality is an isolated model, connected to the OS, exercised in an integration test or qualified on real hardware. Record exact revision, changed files, commands and results.
2. Implement all feasible engineering and virtual acceptance without waiting for physical devices. Keep physical qualification as a distinct open gate, not a reason to postpone development. Fail closed where safety cannot be established; never report mocked behavior as a working device.
3. Finish the ticket and its blocking dependencies: unit, negative, boundary, fault-injection, syscall, UI, QEMU and build/boot tests applicable to the ticket. Preserve host data, user changes and other operating systems. List precise incomplete acceptance and avoid complete status until all required gates pass.
4. Review mature upstream projects and their maintenance, security, architecture, ABI, build dependencies and license/redistribution terms before substantial rewrites or bundling. A Linux driver or Linux application is not automatically compatible with this independent kernel; track the required ABI, firmware, isolation, and device integration explicitly. Never promise universal device, application or game compatibility.
5. Update STATUS.md, requirements-matrix.json and ticket evidence only from observed results. Produce complete changed files in project-relative ZIP paths. No generated build outputs in source deliveries.

## Fresh installer host test evidence (14 December 2026)

From `kernel/`: `cargo test --locked --lib installer::tests --target-dir ..\target\audit-installer` passed: 19 passed, 0 failed, 0 ignored, 643 filtered out (test execution 40.58 s). This exercises the installer pure host module; it is not a QEMU boot, real-disk, application or full repository audit. The existing repeat-execute test does not write a persistent sentinel between runs and does not resolve AUD-019. No production source was changed in this audit pass.

## Current-source compatibility reconciliation: 0.1.14 (`6b1140c`)

These are source observations, not fresh runtime results. All other historical findings retain their original baseline until individually revalidated.

| Earlier item | Current source | Remaining action |
|---|---|---|
| AUD-005/010 FAT32 gate and quarantine | `kernel/src/fs/foreign.rs` now gates writable FAT32 on `FOREIGN_FAT32_WRITE_OPT_IN` and tracks `QUARANTINED_FAT`. | Verify default-off, opt-in authorization, quarantine after every potentially mutating failure and remount/recovery using independent image interoperability and fault tests; do not mark full FAT32 support complete. |
| AUD-013 Linux signal/path handling | `kernel/src/linux.rs` now implements per-thread `sigaltstack` and an `execveat` empty-path branch; `openat2` still returns `ENOSYS` for nonzero resolve flags. | Exercise actual alternate signal-stack delivery/nesting and fd execution against Linux, implement race-safe resolution flags and test sandbox boundaries. |
| AUD-017 browser destination | `kernel/src/ui/desktop.rs` now routes `app://browser` through `self.launch(App::Browser)`, while that action still opens an HTTPS text preview, not a fully integrated graphical browser. | Complete AUD-003/015 and COMP-02/05; launch and test a real offline-bundled browser. |
| AUD-026 Windows module/exception behavior | `GetModuleHandleExA/W` has a new flags path in `kernel/src/windows.rs`; `RaiseException` still stops the process. | Audit module ownership, refcount/pinning and unload for correctness; implement real structured exception dispatch and compare guest fixtures against the selected NT version. |
| AUD-027 Linux i386 and wireless | `dispatch32` remains a small explicit translation table; network report still says Wi-Fi and Bluetooth unsupported. | Implement the i386 runtime and device paths described in AUD-012/016/027, then run real application and simulated-device tests. |

### 0.1.14 follow-up: DLL lifetime and socket peek

- **Windows:** `kernel/src/windows.rs::GetModuleHandleExA/W` accepts more flag combinations but its shown path returns a handle without visibly changing a module reference count or pin state. `FreeLibrary` returns an error for dynamically loaded libraries, and `RaiseException` still stops the process. `kernel/src/windows32.rs` still explicitly excludes exit and collided unwind. Implement the lifecycle and exception dispatcher described in AUD-026, checking lock/guest callback boundaries; validate with pinned x86/x64 Windows comparison fixtures covering load, pin, unload, reentrant callbacks and nested unwind. These are source observations, not fresh runtime tests.
- **Linux:** `kernel/src/linux_net.rs::recv` now has Unix/TCP `MSG_PEEK` branches and a TCP peek queue, so AUD-014's statement that all peeks are rejected applies to 0.1.12, not current source. Trace UDP, `poll`/`epoll`, concurrent receivers and copy-to-user error behavior; compare repeated peeks and subsequent reads with Linux for all transports before declaring the ticket complete. Fix discovered ordering, readiness or ownership differences in the underlying queues, then run real syscall fixtures in QEMU.

### 0.1.14 follow-up: 32-bit Windows import surface

- **Observed:** `kernel/src/windows32.rs` declares a 57-entry `APIS` table for its supported import dispatch. The same file states that some TEB fields remain zero and exit/collided unwind are unsupported. `kernel/src/windows.rs::FreeLibrary` returns an error for dynamically loaded libraries and its `RaiseException` branch terminates the process. A count of named imports is not a compatibility guarantee.
- **Action:** build a versioned per-DLL/API matrix for the selected NT 6.1 x86 ABI and the actual x64 target; map each export to semantic implementation, error behavior, threading and guest-memory validation. Expand loader, PEB/TEB, exception/unwind and dynamic DLL lifecycle as described in COMP-03/AUD-026, using documented APIs and clean-room tests. Preserve isolation and deterministic cleanup when unsupported imports are encountered.
- **Acceptance:** compile pinned 32-bit and 64-bit fixtures for normal, ordinal, delay and missing imports, DLL attach/detach and unload, nested exception/unwind, TLS and process/thread exit. Compare outcomes and ABI layouts against the selected Windows version; then run a documented set of actual applications and installers on the shipped QEMU image. Record missing imports and test negative cleanup and sandbox boundaries. Current source inspection is not runtime verification.

### 0.1.14 follow-up: .NET contracts are not a runtime

- **Observed:** `kernel/src/pure/dotnet_compat.rs` describes CLR metadata parsing and PAL compatibility contracts; its `PAL_CONTRACTS` entries label JIT memory, threads and dynamic library loading partial, and exception handling and legacy COM/registry blocked. Those labels are source-declared assessments that themselves must be revalidated against current implementations. No references to these module names were found in the selected process, Windows and Linux source files inspected in this pass; this is not a complete call-graph proof. `kernel/src/pure/dx_compat.rs` describes capability contracts and statistics, not a graphics API implementation.
- **Action:** trace actual managed executable dispatch into a user-space CoreCLR host; port the chosen runtime's PAL to real HKOS VM/thread/signal/file/network/clock/entropy operations, implement runtime DLL loading and P/Invoke, and connect exception handling and GC safepoints. Separately assess licensing and compatibility for legacy .NET Framework; do not assume a contract enum supplies a redistributable runtime. Integrate actual graphics ICD and compositor before linking DirectX translation as described in COMP-05.
- **Acceptance:** on the exact booted image run a pinned, redistributable self-contained and framework-dependent managed console fixture exercising JIT, allocations/GC, threading, file/network, exceptions and P/Invoke, then a supported desktop fixture. Compare output and failure behavior with a reference runtime, exercise concurrent GC and process cleanup, and record versions and license notices. A host unit test of contract objects cannot close this item.

### AUD-029 — DRM advertises dumb buffers but rejects their ioctls

- **Observed at 0.1.14:** `kernel/src/linux.rs::DrmCard::ioctl` returns value 1 for `DRM_CAP_DUMB_BUFFER`, but the same match handles only `DRM_IOCTL_GET_CAP` and returns `ENOTTY` for every other request. The `pure/gpu.rs` dumb-buffer model and the real VirtIO 2D desktop presentation path are separate; neither establishes that a Linux client can create/map/destroy a DRM dumb buffer through this ioctl handler.
- **Action:** until a complete production path is available, report this capability as unsupported. Integrate per-file DRM handle ownership, CREATE_DUMB/MAP_DUMB/DESTROY_DUMB, checked size/stride arithmetic, user mmap lifecycle, framebuffer/scanout and teardown with actual device and compositor ownership. Avoid exposing DMA/physical memory without access checks; handle process exit and device removal.
- **Acceptance:** run a real Linux userspace DRM fixture on the shipped QEMU image: query capability, create/map/write/present/destroy a buffer, verify pixels and handle isolation. Include malformed dimensions, invalid handles, duplicate close, process termination, low memory and unplug. If any required ioctl is unsupported, the capability query must not advertise it. Add a negative control proving the test fails when the runtime path is disconnected.

### AUD-030 — Socket receive and peek ordering needs concurrency qualification

- **Observed at 0.1.14:** `kernel/src/linux_net.rs::recv` moves TCP/UDP data into socket-local peek queues and releases the peek lock around underlying receives; non-peek reads drain a local queue. `poll` checks those queues as well as the transport. `recvfrom` invokes `recv` before `copy_out` to the guest. The inspected paths do not by themselves establish ordering for concurrent peeks/reads or behavior when copying to user memory fails; no discrepancy against Linux is claimed without a reference test.
- **Action:** write an explicit queue ownership and synchronization contract shared by `recv`, readiness and shutdown; serialize or reserve receive operations so concurrent readers cannot reorder or duplicate data, while avoiding a lock held during indefinite blocking. Determine Linux behavior for invalid and partially writable user buffers before implementing copy/commit ordering; retain datagram boundaries and return appropriate partial results. Cover duplicate descriptors referencing the same socket and process termination.
- **Acceptance:** deterministic race and stress tests for simultaneous peeks and receives on duplicated TCP, UDP and Unix descriptors; poll/epoll after peek, EOF, reset, nonblocking and blocking modes, zero/short buffers and EFAULT. Compare results with a pinned Linux reference and run syscall-level QEMU fixtures; no unit-only queue test is sufficient.

### 0.1.14 follow-up: network interface and foreign filesystem gates

- **Current NIC source:** `kernel/src/drivers/nic.rs` now has a registry capped at eight entries and an active selector, so AUD-016's original singleton description is stale. Its `init()` invokes each of four driver probe functions once; that code alone does not demonstrate enumeration of two adapters of the same type, per-interface DHCP/DNS/routes, failover or hotplug. `kernel/src/ui/desktop.rs::network_report` still says Wi-Fi and Bluetooth are unsupported.
- **Action:** trace each driver probe and network configuration into per-device lifecycle and active routing. Add enumeration for all supported devices, stable IDs, distinct DHCP/IPv4/IPv6/DNS/route state, safe detach and UI selection; add wireless device/firmware and connection flows via COMP-06. Do not equate four driver types with four arbitrary NICs or advertise Wi-Fi before actual association works.
- **Acceptance:** QEMU with two identical e1000 devices plus a distinct NIC; verify all detected and individually addressed, change active/default route, disconnect/reconnect each and check stale state/interrupt cleanup. Exercise DHCP renewal, IPv4/IPv6 DNS and failure reporting. Use simulated Wi-Fi/Bluetooth before physical qualification.
- **Current foreign storage source:** `kernel/src/fs/foreign.rs` initializes `FOREIGN_FAT32_WRITE_OPT_IN` false, gates writes and latches `QUARANTINED_FAT` on specified failures. NTFS/ext4 native exercise modules remain behind test features. This supersedes older default-writable observations, not the format qualification requirements.
- **Acceptance:** default image must perform no general FAT32 writes; verify opt-in provenance and target binding, write/flush fault quarantine, invalidation of UI permissions and remount/recovery on disposable images. Confirm feature-off NTFS/ext4 paths do not mutate foreign media and independently test any eventual production implementation.

### 0.1.15 follow-up — damaged root on retry is still formatted

- **Observed:** `kernel/src/pure/installer.rs::execute` now skips `hkfs2::format` when `resuming` and an existing root mounts and passes fsck. If the matching root fails mount or fsck, `root_already_valid` becomes false and the code enters `hkfs2::format`. A failure to mount or validate is not evidence that a root is disposable; a transient I/O failure or damaged installed filesystem may contain recoverable user data. The specific failure cases need disposable-image reproduction.
- **Action:** fail closed on any existing root whose ownership and incomplete transaction phase cannot be proven. Distinguish blank or transaction-owned pre-format space from a formatted root with transient I/O, corruption or completed-install data; do not reformat the latter. Require verified recovery or a separately authorized destructive workflow, preserving the original image/device and its data. Bind resume to durable transaction identity, phase, reviewed target and payload, not merely matching GPT.
- **Acceptance:** on disposable images install and write a sentinel, then inject read errors, a damaged root header and fsck errors on retry; assert zero root writes and preservation of the original bytes. Exercise power cuts across every phase and show legitimate pre-format resume works only with validated intent, while completed installs remain intact. Independently validate successful reboot and rollback.

## Compatibility source reconciliation at 0.1.15 (`dbc8282`)

- **DRM / AUD-029:** `kernel/src/linux.rs::DrmCard` now reports dumb-buffer capability as zero and returns `ENOTTY` for unsupported ioctls. The misleading capability finding was fixed at source level, but actual create/map/present/destroy and the guest fixture in AUD-029 remain unimplemented/unverified.
- **Windows DLLs / AUD-026:** `kernel/src/windows.rs` now updates reference/pin state for `GetModuleHandleExA/W` and has a `FreeLibrary` decrement/unmap path. The earlier unconditional failure description is stale. Review process/thread detach callbacks, loader lock and reentrancy, dependency reference lifetimes, unmap failure and cross-thread execution, then run Windows-reference fixtures; `RaiseException` still explicitly stops the process.
- **Linux receive / AUD-030:** `kernel/src/linux_net.rs` now includes helpers intended to restore TCP/UDP data when guest copy-out fails. Trace their invocation and actual partial-copy semantics; run the concurrency, duplicated-fd, poll, peek, datagram and EFAULT comparisons listed in AUD-030. Do not equate helper presence with observed Linux compatibility.
- **Evidence:** this reconciliation is source inspection only. The checkout can change while an audit is running; pin source fingerprints and test the exact binary before closing any item.

### AUD-031 — VirtIO GPU setup failure resource lifecycle requires hardening

- **Observed at 0.1.15:** `kernel/src/drivers/virtio_gpu.rs::setup` allocates ring, packet and pixel frames sequentially with `?`, then submits setup commands. In the inspected function, failure of a later allocation or command returns `None` without an explicit release of previously allocated frames. Once device queues have been enabled, freeing DMA-visible frames also requires proven device quiescence. This is a source-level resource-lifecycle concern; no fault-injection reproduction has been run.
- **Action:** use a staged ownership object tracking every allocated frame and setup phase. Before DMA is exposed, roll back allocations on every error. After enabling a queue, mask/stop/reset the device and prove outstanding DMA/commands are quiescent before freeing; if quiescence is uncertain, quarantine the resources and report the failure rather than recycling them. Preserve the existing fallback framebuffer and avoid blocking the UI indefinitely.
- **Acceptance:** inject failure at every allocation, MMIO map, feature negotiation, queue enable, command response and timeout; verify allocation counts return to baseline only when hardware no longer owns memory. Test malformed devices, repeated init/failure/retry, unplug, fallback display and successful QEMU VirtIO 2D boot; add an emulated delayed-completion case to detect use-after-free.

### 0.1.15 follow-up — desktop launch and offline applications

- **Observed:** `kernel/src/ui/desktop.rs::launch_or_prompt_store` now opens Software Home and asks for review when Firefox or Thunderbird is absent, superseding AUD-015's old unattended-install observation. When present it opens a terminal and injects the basename through `console::input_sequence`; it checks an absolute path but does not pass that path directly to a process-spawn API. The root `build.rs` still lists only native programs and retains an 8 MiB release initramfs limit; this inspection did not establish that the generated ISO contains functional browser/office binaries elsewhere.
- **Action:** verify executable identity and dependencies, launch the selected absolute path directly as the signed-in user without shared-console command injection, and surface startup failure. Complete the separate live application payload described in AUD-003, including licenses and offline operation. Keep package review, consent, signature checks and rollback for optional installs.
- **Acceptance:** on the exact ISO, open each bundled app offline, save/reopen an office document, and verify launcher identity with a different same-named executable earlier in PATH. Test missing binary, declined package plan, failed dependencies, launch errors and concurrent terminal input. Compare actual file manifests to UI claims and verify ISO byte-size ceiling.

### AUD-032 — Desktop application cache misses same-size changes

- **Observed at 0.1.15:** `kernel/src/ui/linux_apps.rs::refresh` caches the sorted `.desktop` file paths and sizes and returns early if that signature is unchanged. An edit or package upgrade that changes a desktop entry's contents but preserves its filename and byte length will not invalidate that signature. The launch path then uses the cached entry. This behavior follows directly from the comparison, but has not been reproduced with a running desktop in this audit.
- **Action:** invalidate against an authenticated package/install generation plus a reliable per-file change identity, or hash bounded file contents while retaining safe resource limits. Re-resolve and revalidate the selected entry and executable at launch, use an argument-vector process API, preserve user credentials and reject unsafe desktop field expansion; keep UI responsive and report parse and resource limits rather than silently presenting stale entries.
- **Acceptance:** replace a `.desktop` file with different same-length content and assert the Start menu and launch target update; test uninstall/reinstall, atomic package upgrade, changed executable, duplicates, malformed entries, unusual quoting and missing executable. Verify no shell expansion or privilege elevation, and test refresh during concurrent launch on the shipped QEMU image.

### AUD-033 — Windows dynamic DLL lifecycle is restricted

- **Observed at 0.1.15:** `kernel/src/windows.rs::load_library` refuses initialization of a new module when the process has more than one thread or the loader is busy. `FreeLibrary` removes the library entry at zero references and unmaps its range; no DLL process-detach or TLS callback is visible in that branch. The current restriction is deliberate in the source and broader callback and dependency-lifetime behavior requires end-to-end verification.
- **Action:** implement serialized, reentrant-safe loader lifecycle for multithreaded processes, with per-module dependency references, pinning and publication/rollback. Coordinate process/thread attach and detach notifications and TLS callback ordering with guest execution; never hold kernel locks through arbitrary guest callbacks. Defer unmap until no active thread or dependent module can execute mapped code, and safely handle initialization failures and process exit. Follow the chosen NT ABI and preserve isolation.
- **Acceptance:** execute real PE64/PE32 fixtures under QEMU and a pinned Windows reference: load from a multithreaded process; simultaneous load/unload; dependency cycles; callbacks and failed `DllMain`; per-thread attach/detach and TLS; pin/reference counts; unload while another thread executes; invalid handle and process exit. Assert callback order, no hangs, no stale code execution and no leaked maps/handles. Source inspection is not runtime verification.

### AUD-034 — Desktop entry file arguments and terminal behavior are incomplete

- **Observed at 0.1.15:** `kernel/src/pure/desktop_entry.rs::Entry` stores an `exec` vector with field codes removed and a `terminal` flag. `kernel/src/ui/linux_apps.rs::launch` copies only the entry name and exec vector, converts arguments back into a quoted string, rejects arguments containing a single quote, and calls `process::spawn`; it does not use the stored terminal flag or pass selected file/URL arguments. This limits common Linux desktop-entry and file-association behavior. Runtime consequences for particular applications have not been independently tested.
- **Action:** retain parsed, typed desktop field codes and launch context; expand file/URL arguments according to the selected freedesktop specification with correct single/multiple argument rules and no shell interpretation. Pass a structured argv and environment through the process API. Respect `Terminal=true` by starting an isolated user terminal session with the selected program and working directory. Revalidate app identity and permissions at launch; implement explicit errors for unavailable file handlers and unsupported codes.
- **Acceptance:** run `.desktop` fixtures and real redistributable applications through Start and file association: files/URLs with spaces, single quotes and Unicode, multiple selections, literal percent, missing field arguments, terminal apps, invalid executable, concurrent launches and privilege boundaries. Compare argv and working directory with a Linux reference; QEMU tests must exercise the shipped user process and UI, not only the parser.

### AUD-035 — Windows and Linux foreign-volume free-space APIs are unavailable

- **Observed at 0.1.15:** `kernel/src/windows.rs::GetDiskFreeSpaceExA/W` returns failure for translated `/drives` and `/mnt` paths, and `kernel/src/linux.rs` `statfs`/`fstatfs` returns `ENOSYS` for those paths. `kernel/src/fs/foreign.rs` has a mount-time usage snapshot for several formats; that snapshot by itself does not establish current usable/free space, per-user quota or safe hotplug behavior.
- **Action:** resolve each guest path or handle to the current authorized mounted volume using stable partition identity and generation. Provide format-specific total/free/available space and correct units via a live, bounded backend query; use user quota for available space when applicable. Distinguish stale, removed, unsupported and unreadable volumes, and never return primary HKFS2 capacity for a foreign path. Implement Windows A/W structure and pointer/error semantics and Linux filesystem type/block/count semantics for the selected ABI.
- **Acceptance:** QEMU guest fixtures query C: and multiple foreign volumes with different sizes and known allocations, then modify, remount and unplug them. Compare Windows and Linux return values to reference OS results and format metadata, including quotas, stale handles, invalid pointers, inaccessible paths, unsupported format and read error. Verify Explorer properties agrees with syscall/API values without blocking the UI.

### AUD-036 — Linux filesystem sync and timestamp calls need real semantics

- **Observed at 0.1.15:** `kernel/src/linux.rs` dispatches syscall 162 (`sync`) to `Ok(0)` without a visible flush in that branch. Its `utimes` (235) path checks that the target exists, then returns success without visibly parsing or writing requested timestamps in that branch. The xattr set calls return `EOPNOTSUPP`, get/remove return `ENODATA`, and list returns an empty result. Other newer time and sync syscalls must be separately traced; this observation does not establish their behavior.
- **Action:** route `sync` through a safe, non-IRQ task-context path that flushes eligible dirty VFS/page-cache, filesystem transaction and block device state according to Linux semantics; do not silently discard errors in internal diagnostics. Implement `utimes` and related variants with user-buffer validation, null/current-time and ownership rules, persistence, precision and format-specific limitations. Implement supported xattrs and permissions using the underlying filesystem, explicitly refusing unsupported operations rather than claiming success. Keep foreign-write gates intact.
- **Acceptance:** run Linux guest fixtures that write and sync, reboot, and verify persisted content; inject writeback and block-flush errors and check that dirty data remains retryable. Compare timestamp values and permission/error behavior for `utimes`/related calls and xattr set/get/list/remove against Linux across native and supported foreign mounts, including invalid pointers, symlinks, power cuts and remounts. Verify no successful metadata operation is silently dropped.

### AUD-037 — Linux `fsync` and ownership operations report success without visible work

- **Observed at 0.1.15:** `kernel/src/linux.rs` syscall branches 74/75 (`fsync`/`fdatasync`) validate that the descriptor refers to a file and return `Ok(0)` without a visible writeback or device flush in those branches. The `fchown` branch validates a handle and returns success; `fchownat` validates the path and returns success, without visibly changing ownership. This supplements AUD-036; it does not assert behavior of other call paths.
- **Action:** route per-file sync through dirty-page writeback, filesystem commit and device flush for the owning mounted filesystem, preserve retryable dirty state and propagate errors using the guest ABI. Implement ownership change using atomic authorization, owner/group metadata updates, quota transfer policy, persistence and format-specific capabilities; reject unsupported changes instead of reporting success. Coordinate with FAT and foreign-write safety gates.
- **Acceptance:** Linux userspace QEMU fixtures write/fsync, crash or reboot and verify data; inject page-cache, commit and flush errors and verify errno and retry retention. Compare `fchown` and `fchownat` results, authorization, symlink behavior and persisted ownership with Linux; test unsupported read-only foreign formats, invalid descriptors, cross-user access and quota accounting. Host unit tests alone do not prove syscall semantics.

### AUD-038 — Linux `utimensat` and `fchmod` metadata persistence needs completion

- **Observed at 0.1.15:** `kernel/src/linux.rs` syscall 280 (`utimensat`) validates flags, selected nanoseconds, target and caller, then returns success without visibly applying timestamps. `fchmod` writes `node.mode` directly but does not visibly call the VFS dirty/persistence machinery in that branch. `kernel/src/pure/hkfs2.rs::Inode` stores `mtime`, UID, GID and mode; the complete timestamp representation and format behavior still need an end-to-end trace. `chown`/`lchown` also validate a path then return success without visible mutation. No runtime reproduction was performed in this pass.
- **Action:** route all timestamp, mode and owner mutations through shared VFS metadata operations that validate paths, descriptors, symlink flags, ownership and mount capabilities; persist changes transactionally and propagate errors. Define and implement atime/mtime/ctime precision and `UTIME_NOW`/`UTIME_OMIT`; extend the on-disk schema with compatibility and migration if necessary. Charge quota to the correct owner and make ownership transfers safe. Until supported, return an appropriate error rather than acknowledge an unperformed update.
- **Acceptance:** Linux guest fixtures compare path/fd and symlink variants with Linux, including explicit/current/omit timestamps, bad buffers, file-owner/non-owner/root, readonly mounts and storage failure. Verify metadata after sync, reboot and remount, and check errors do not modify ownership or quota. Exercise both native HKFS2 and each enabled foreign filesystem on disposable images.

### AUD-039 — Memory locking and selected Win32 APIs acknowledge unimplemented behavior

- **Observed at 0.1.15:** `kernel/src/linux.rs` returns success directly for syscall numbers 149–152 (`mlock`, `munlock`, `mlockall`, `munlockall`). `kernel/src/windows.rs` maps both `GetProcessHeap` and `HeapCreate` to handle 1 and returns success directly for `HeapDestroy`, `HeapValidate` and `HeapSetInformation`. Its console API branch also returns success directly for several operations, including `SetConsoleCtrlHandler` and `FlushConsoleInputBuffer`. These source branches do not by themselves establish Linux page-locking, separate Windows heaps, handler registration or input flushing.
- **Action:** implement validated per-process locked-page accounting and limits, integration with reclaim/swap and cleanup; otherwise return a truthful guest error. Implement Windows heap identity, allocation ownership, synchronization, validation, destroy and documented errors, with robust process teardown. Implement each exposed console operation through actual console/session state or return an appropriate failure; never report an operation completed solely to let an application continue.
- **Acceptance:** Linux guest fixtures lock valid/invalid ranges, trigger memory pressure and verify locked-page and limit behavior, inheritance and unlock/exit cleanup against Linux. Windows x86/x64 fixtures create separate heaps, allocate/free across heaps, validate invalid handles and exercise console control handlers and input flushing against a chosen Windows reference. Fault-inject resource exhaustion and invalid guest pointers; run tests in QEMU against shipped code.

### AUD-040 — Windows virtual memory and file flush contracts are incomplete

- **Observed at 0.1.15:** `kernel/src/windows.rs::VirtualAlloc` computes permissions and size and handles commits inside a tracked region, but the inspected branch otherwise chooses a free address; it does not visibly distinguish or validate all allocation-type flags in `a[2]` or honor a requested nonzero address outside that path. `VirtualFree` only accepts `MEM_RELEASE` with zero size. `FlushFileBuffers` explicitly fails with error 50 for valid writable file handles. This is a source observation; exact discrepancies and supported flag combinations require reference tests.
- **Action:** implement NT-version-specific reserve/commit/decommit/release, requested-address alignment/collision, zero-fill, guard and protection semantics with tracked per-process reservations and W^X enforcement. Reject unsupported flag combinations explicitly. Route file flush through file-backed dirty-page writeback, filesystem commit and device flush, preserving failure and retry semantics; do not bypass foreign mount safety gates. Integrate with real CoreCLR JIT requirements in COMP-04.
- **Acceptance:** run PE32/PE32+ user fixtures against the selected Windows reference for requested address, alignment, reserve/commit/decommit/release, partial ranges, invalid flags, access faults and multi-thread races. Test `FlushFileBuffers` across native and supported foreign mounts with data readback after reboot and injected commit/flush errors. Ensure invalid handles/pointers and protection transitions produce correct errors without leaks.

### AUD-041 — Windows alertable multi-object waits are refused

- **Observed at 0.1.15:** `kernel/src/windows.rs::WaitForMultipleObjectsEx` returns error 120 when its alertable argument is nonzero. Its current non-alertable loop implements selected thread, event, semaphore and mutex states and polls with bounded sleeps; those source paths are not proof of full Windows wait semantics.
- **Action:** implement per-thread asynchronous procedure call queues, alertable wait interruption and completion ordering, cancellation and ownership in the selected NT ABI. Integrate with scheduler wait queues without polling or lost wakeups, maintain atomic wait-all acquisition and abandoned mutex semantics, and validate duplicate handles and cross-process ownership. Continue to fail explicitly where an operation is not implemented.
- **Acceptance:** compare x86/x64 Windows fixtures for queued APC before/during wait, alertable versus non-alertable behavior, wait-any/all, timeouts, duplicate handles, abandoned mutexes, signal races, thread exit and invalid pointers. Run concurrent QEMU stress with scheduler starvation checks and verify every handle/object is released on process exit.

### AUD-042 — Windows overlapped file I/O is explicitly rejected

- **Observed at 0.1.15:** `kernel/src/windows.rs` rejects nonzero `OVERLAPPED` arguments to `ReadFile` and `WriteFile` with error 120; synchronous calls use the Linux fd helpers with a 1 MiB per-call cap. The inspected branch also maps underlying helper errors to `ERROR_INVALID_HANDLE`, so actual Windows error and partial-I/O behavior needs differential verification.
- **Action:** implement validated guest `OVERLAPPED` structures, asynchronous per-request state, event completion and `GetOverlappedResult`/cancellation semantics, with independent offsets and correct handle lifetime. Propagate actual file, permission, EOF and device errors; preserve partial read/write counts, buffer safety and W^X/process isolation. Connect to filesystem and driver completion paths; do not report pending operations as complete.
- **Acceptance:** compare x86/x64 Windows fixtures for synchronous and overlapped reads/writes, offset independence, completion events, cancellation, close/exit during pending I/O, EOF, invalid pointers, write errors and >1 MiB requests. Run concurrent QEMU tests on HKFS2 and each qualified foreign backend; inject device removal and commit/flush failures, verify no corruption or leaked requests.

### AUD-043 — Windows file opens do not enforce sharing modes

- **Observed at 0.1.15:** `kernel/src/windows.rs` dispatches `CreateFileA/W` to `create_file(p, name, access, disposition)` and does not pass the guest share-mode or flags/attributes arguments into that helper. The helper resolves the path and opens it through the VFS; the inspected path therefore does not visibly enforce Windows sharing and delete-sharing restrictions. This is a source observation, not a reference-system test.
- **Action:** implement a system-wide file-object/share registry keyed by stable mounted-volume identity and inode/file identity, not path alone. Atomically validate each requested read/write/delete access against existing share masks in both directions before publication, including rename, hard links and cross-process opens. Propagate supported creation disposition, flags and delete-on-close semantics; reject unsupported security/flag modes explicitly. Release sharing state exactly once on final duplicated/inherited handle close and process failure, and synchronize with unlink, mount removal and filesystem transactions.
- **Acceptance:** compare x86 and x64 guest fixtures against a selected Windows reference for all FILE_SHARE_READ/WRITE/DELETE combinations, conflicting opens across processes and hard links, duplicate/inherited handles, rename/delete while open, close/exit, invalid flags and errors. Run concurrent QEMU stress and failure injection on HKFS2 and each qualified foreign backend; assert no sharing violation can corrupt or expose another user's file.

### AUD-044 — File timestamps returned to applications are not actual stored metadata

- **Observed at 0.1.15:** `kernel/src/linux.rs::object_kind`, `file_stat` and `statx_node` supply `rtc::unix_now().unwrap_or(0)` as file modification time rather than retrieving a file timestamp. `kernel/src/fs/mod.rs::Node` does not expose a timestamp field in the inspected structure. `kernel/src/windows.rs::GetFileAttributesExA/W` initializes a zeroed result and fills attributes and size, leaving its time fields zero. These paths can give applications values that do not reflect the file's actual modification time; runtime comparison has not been performed.
- **Action:** add a coherent per-inode timestamp model to the VFS, connect native HKFS2 and each qualified foreign backend to actual metadata, and define precision/timezone/unknown-value handling. Update it atomically on writes, metadata changes and explicit time-setting operations (AUD-036/038), persist with failure propagation, and populate Linux stat/statx and Windows FILETIME fields with checked conversions. Avoid fabricating current-time timestamps on reads.
- **Acceptance:** on QEMU create, write, stat repeatedly without modification, explicitly set times, sync and reboot. Compare Linux stat/fstat/statx and Windows GetFileAttributesEx/related APIs with independent filesystem metadata and reference OS behavior, including overflow, precision, symlink, invalid clock and unsupported foreign mounts. Verify timestamps remain stable until a real change and survive remount.

### AUD-045 — Windows file attributes are reduced to directory/normal

- **Observed at 0.1.15:** `kernel/src/windows.rs::GetFileAttributesA/W` returns `DIRECTORY` for a directory or `NORMAL` for a file; `GetFileAttributesExA/W` uses the same simplified attributes and fills size; `SetFileAttributesA/W` explicitly fails with error 120. This does not expose or set Windows read-only, hidden, system, archive and other format-specific attributes. Actual behavior for individual applications has not been tested in this audit.
- **Action:** define a per-volume attribute capability and map native and foreign filesystem metadata to Win32 semantics without inventing unsupported bits. Implement validated, authorized and crash-safe setters on formats that support them, preserving Linux permissions, readonly mounts and foreign write gates. Return correct errors for unsupported attributes/paths and ensure enumeration, handles, attributes APIs and desktop properties use a consistent metadata source; include time work from AUD-044.
- **Acceptance:** compare Windows x86/x64 fixtures for set/get/enumerate/reboot of supported attributes, readonly/hidden behavior, missing files, long/Unicode paths, symlinks, invalid flags and unprivileged users on HKFS2 and qualified foreign images. Verify failures do not mutate media and UI properties reflect persisted state. Run actual applications/installer fixtures that depend on these attributes.

### AUD-046 — Windows wildcard enumeration is byte-based

- **Observed at 0.1.15:** `kernel/src/windows.rs::wildcard` matches byte slices, applies ASCII-only case folding, and advances one byte for `?`. `FindFirstFileA/W` passes `mask.as_bytes()` and filenames from the VFS into it. Consequently a non-ASCII UTF-8 character can consume multiple wildcard positions; the exact Windows reference differences and file-system-specific case rules still require differential tests.
- **Action:** implement wildcard matching against the selected NT filename and enumeration semantics using correctly decoded guest ANSI/code-page or UTF-16 input and per-volume Unicode/case policy. Preserve native names, enforce bounds and reject malformed sequences safely. Avoid changing Linux case-sensitive behavior and coordinate with FAT/NTFS long-name metadata and drive identity in COMP-01.
- **Acceptance:** compare x86/x64 Windows-reference results for accented, non-Latin and supplementary characters, case pairs, `?`, `*`, extension patterns and malformed input on supported volumes. Verify enumeration result names, errors and process isolation, plus Linux case-sensitive access to the same files where applicable. Run actual guest fixtures in QEMU and test large directory limits.

### AUD-047 — Windows drive type is reported as fixed for every known letter

- **Observed at 0.1.15:** `kernel/src/windows.rs::GetDriveTypeA/W` returns `DRIVE_FIXED` (3) for C: and any known drive letter. `kernel/src/drivers/block.rs` distinguishes USB, AHCI, NVMe and removed devices, but `pure/drive_letters.rs::Volume` does not carry a medium-type field. A known USB volume can therefore be described as fixed by the inspected branch; runtime behavior has not been compared with Windows.
- **Action:** carry verified medium and removable/optical/network attributes from device discovery through stable volume identity and hotplug updates; resolve the requested root and current directory correctly and return the appropriate Win32 `DRIVE_*` result. Report unknown when a device does not supply reliable classification, and handle absent/unmounted roots without claiming a fixed drive. Share the same state with Explorer and Linux mount reporting.
- **Acceptance:** x86/x64 Windows guest fixtures query fixed, removable USB, optical, network and unavailable roots, NULL/current-directory behavior, invalid paths and hot unplug. Compare against Windows reference results and validate UI labels and drive-letter stability; use QEMU device fixtures before physical qualification.

### AUD-048 — Application I/O paths impose fixed size and quota limits

- **Observed at 0.1.15:** `kernel/src/linux.rs` uses `MAX_IO = 1 MiB` for several operations and rejects positional write/truncate/fallocate endpoints above `1 << 34` bytes. `kernel/src/fs/mod.rs::user_quota` scales with RAM and clamps a non-root user's logical quota to 16 GiB. Those are application/VFS limits distinct from the physical capacity of HKFS2 or a multi-terabyte drive. A short read/write is not automatically wrong, but callers must be able to advance without silent truncation and the fixed file/owner caps constrain normal large workloads.
- **Action:** separate safe per-call transfer buffers from supported logical file size. Stream in bounded chunks with checked 64-bit offsets and transactional failure handling, preserving short-I/O ABI semantics and quota accounting. Replace hardcoded file ceilings with explicit filesystem and volume capabilities; implement persistent, configurable per-owner quotas based on actual capacity and policy rather than a RAM-derived global ceiling. Maintain safe memory-pressure limits without requiring the whole file in RAM, and expose actual limits in UI/API results.
- **Acceptance:** on sparse disposable volumes test offsets and sizes around 1 MiB, 16 GiB, filesystem limits and >4 TiB volume geometry; use Windows and Linux user fixtures with repeated short reads/writes, partial failures, disk-full and reboot. Test owner quota growth/shrink/delete, concurrent writes and low-RAM streaming, verifying data hashes and no allocation overflow. Physical disks are not required for these tests.

### AUD-049 — PCM audio input/output is unavailable

- **Observed at 0.1.15:** `kernel/src/ui/sound.rs` states that system effects use the PC speaker, and its status report explicitly identifies PCM playback and recording as unavailable. `kernel/src/pure/sound.rs` includes an audio mixer model; that alone does not provide a device, stream or guest API. The inspected Linux source search did not establish a `/dev/snd` or `/dev/dsp` path; a broader audio call-graph and real-device audit remain required.
- **Action:** implement an isolated audio service with bounded per-app PCM streams, sample formats/rates, mixing, volume/mute, capture permissions, latency/underrun reporting and safe device lifecycle. Bring up a supported QEMU virtual/HDA device first, then reviewed hardware and USB/Bluetooth audio drivers with firmware/licensing checks. Connect guest Linux audio and Windows application APIs through versioned shims and ensure UI reports actual devices and failures; system sounds must remain asynchronous.
- **Acceptance:** on a shipped QEMU image play and capture known PCM, verify sample format, mixing, per-app volume, mute, concurrency and shutdown, and compare loopback samples. Test unauthorized capture, hot unplug, buffer exhaustion, driver timeout and process exit. Run a named Linux and Windows audio fixture and selected game; keep physical/Bluetooth device qualification separate.

### AUD-050 - Linux memfd accepts sealing but cannot enforce or report seals

- **Observed at 0.1.15:** `kernel/src/linux.rs` syscall 319 accepts `MFD_ALLOW_SEALING` while creating an anonymous `fs::OpenFile`; `fcntl` returns `EINVAL` for both `F_ADD_SEALS` and `F_GET_SEALS`. The shown create path does not record the requested sealing policy. This is a concrete compatibility limitation for Linux programs using sealable shared memory; it is not evidence that all shared-memory clients fail. No reference or guest test was run in this pass.
- **Action:** trace the existing anonymous-file and mmap backing objects and implement a shared, lifetime-bound seal state rather than a per-descriptor flag. Match the chosen Linux ABI for initial seals with and without `MFD_ALLOW_SEALING`, allowed `F_ADD_SEALS` combinations, `F_GET_SEALS`, writable shared mappings and concurrent add/write/truncate/map operations. Enforce each supported seal at every mutation path including mapped writes and duplicated/passed descriptors. Until the semantics are actually enforced, reject requests requiring unsupported sealing rather than advertising a security property. Preserve descriptor ownership and prevent capability bypass via alternate handles.
- **Acceptance:** compile a Linux guest fixture that creates sealed and unsealed memfds, passes and duplicates descriptors, maps shared pages and exercises each supported seal, write, truncate and mapping combination. Compare result codes and behavior with a pinned reference Linux; race sealing against writes/mappings and verify no prohibited mutation, including after fork and descriptor passing. Test low memory, invalid pointers and process teardown on the shipped QEMU image.

### AUD-051 - Linux console controlling-terminal semantics are shared and incomplete

- **Observed at 0.1.15:** `kernel/src/linux.rs::ioctl` has one static `CONSOLE_TERMIOS` for `Object::Console`; the `TIOCSCTTY` and `TIOCNOTTY` branches both return success with a comment that the HKOS console is every session's terminal. `kernel/src/console.rs` also contains a global foreground process-group value. This observation concerns the console path; separate PTY behavior in `linux_tty.rs` needs independent review. The source does not establish Linux session isolation or detach semantics.
- **Action:** model controlling-terminal ownership per terminal and session, with session leader acquisition/detachment, foreground process group, termios and hangup lifecycle. Preserve already implemented PTY behavior where correct; consolidate the console and PTY contract without conflating independent terminals. Validate caller session, process group and permissions before any control change, and deliver job-control signals at the correct boundaries. Return explicit errors for unsupported operations until the corresponding behavior is implemented.
- **Acceptance:** run Linux fixtures for setsid, controlling-terminal attach/detach, two sessions and PTYs, foreground/background reads and writes, terminal settings, hangup and shell job control; compare observable results with pinned Linux. Include unauthorized cross-session ioctls, terminal close while processes run, multithreaded access and process teardown. Verify the native desktop terminal still works and does not leak another session's input.

### AUD-052 - Documents and screenshots use one hard-coded home path

- **Observed at 0.1.15:** `kernel/src/ui/desktop.rs` opens `/home/user/Documents` for Documents and creates screenshots under that same path using the current session UID. The code creates screenshot files exclusively with mode 0600 and reports write failure, but the inspected path selection is not derived from a session home. This can prevent a different user from using their own Documents location, or direct them to a shared path subject to its permissions; actual effects depend on account and directory setup and require a multi-user test. The capture format is PPM.
- **Action:** establish an authoritative per-account home/documents resolver based on authenticated identity, provisioning and persistent account data; use it for the Documents icon, screenshot destination and other desktop file actions. Validate traversal/ownership with existing VFS permission rules, never silently fall back to another user's directory, and offer a clear error or user-selected destination if unavailable. Keep exclusive creation, restrictive permissions, bounded streaming and cleanup on failure; expose the actual saved path and a widely usable supported image format once a tested encoder is available.
- **Acceptance:** create two users with distinct home directories, sign in as each, open Documents and capture whole-screen and focused-window images; verify destination, pixel content, ownership and absence of cross-user access. Exercise missing or read-only home, name collision, full disk, failed write and RAM-only session, and restart to verify persistence and accurate notifications. Test logout/login so no previous user's path is reused.

### AUD-053 - Linux flock acknowledges locks without enforcing them (P0 data integrity)

- **Observed at 0.1.15:** `kernel/src/linux.rs`, syscall 73, validates the descriptor and operation, then returns success for shared/exclusive/unlock. Its own comment states advisory locks are not enforced. Independent Linux applications relying on `flock` can therefore both believe they hold an exclusive lock; no runtime reproduction was performed in this pass. `fcntl` record locking needs separate investigation and must not be presumed equivalent.
- **Action:** until enforcement exists, return an explicit unsupported error for lock acquisition instead of success. Implement a lock manager attached to stable open-file-description and file identity, not pathname or descriptor integer; define reference and cleanup rules for dup, fork, descriptor passing, close and process exit. Enforce shared/exclusive conflicts, blocking waits, `LOCK_NB`, conversion, interruption and wakeups without holding unrelated VFS locks while sleeping. Check Linux behavior and isolation across each filesystem; avoid claiming distributed/network locking without a correct backend. Integrate with filesystem unmount and error recovery.
- **Acceptance:** two independently launched Linux guest processes contend for the same inode through different pathnames and duplicated handles; compare shared/exclusive/nonblocking/conversion/error outcomes and close/fork behavior against pinned Linux. Stress cancellation, process death, unlink/rename, handle exhaustion and filesystem detach, checking no deadlock and no false exclusive success. Add a realistic two-writer fixture and run against the shipped QEMU image.

### AUD-054 - Linux loopback connections and network-discovery interfaces are incomplete

- **Observed at 0.1.15:** `kernel/src/linux_net.rs::connect` explicitly returns `ECONNREFUSED` for IPv4 addresses in 127/8, commenting that no loopback interface exists; `socket()` rejects netlink and packet families. Internet TCP listening has a separate path, so this finding is specifically about the inspected loopback connection branch and unsupported socket families, not a claim that every TCP connection fails. IPv6 loopback and other operations require separate trace and tests.
- **Action:** implement a proper software loopback interface and route handling for 127/8 and ::1 across TCP/UDP, including bind/listen/connect, address selection, routing, firewall and network-namespace policy as applicable; packets must stay local without dependence on a physical NIC. Provide a bounded, documented subset of routing netlink only when real per-interface addresses/routes/events and permission checks can be exposed; continue returning explicit errors for unsupported families and commands. Trace browser, resolver, package manager, local services and Windows networking through the shared network stack.
- **Acceptance:** boot disconnected and run independent IPv4 and IPv6 local TCP servers/clients and UDP echo, simultaneous listeners, nonblocking connect, poll/epoll, connection refusal, shutdown and process cleanup; ensure traffic never exits a NIC. Compare results with Linux and test contention, malformed messages and user authorization. Add real application fixtures that use localhost and interface discovery, on both single and multiple virtual NICs.

### AUD-055 - Win32 EDIT controls display but do not edit text

- **Observed at 0.1.15:** `kernel/src/win_user.rs` explicitly describes its built-in EDIT control as display-only; `render_control` draws the existing title as a field. Input is routed through an in-kernel window/message model. This directly limits GUI forms that require standard text entry; the source inspection is not an exhaustive audit of custom-drawn controls or every User32 function.
- **Action:** implement an owned per-control text buffer and the documented supported EDIT styles/messages in the existing User32 control path: focus, caret/selection, Unicode input, deletion, insertion, navigation, password masking, multiline/scroll and enable/read-only state. Route keyboard and IME composition through the actual message queue and clipboard broker, notify the parent correctly, validate guest pointers and sizes, and ensure cross-process access follows the chosen Windows security model. Implement proper mouse selection and repaint invalidation, and document unsupported styles without presenting a nonfunctional field as complete.
- **Acceptance:** build pinned x86 and x64 Win32 GUI fixtures using real controls and compare key/mouse/message ordering and text against the chosen Windows reference. Exercise Unicode and surrogate pairs, selection/copy/paste, password behavior, tab focus, resize, disabled/read-only controls and long input, plus inaccessible pointers and process teardown. On QEMU launch a redistributable real application, enter and submit text and confirm the application receives it; test simultaneously with native desktop input.

### AUD-056 - Windows CRT errno state is shared across guest threads

- **Observed at 0.1.15:** `kernel/src/win_crt.rs::Crt` has one `errno` pointer in its per-process Windows state; `errno_ptr` reads/sets that pointer and `_errno` exposes it. The inspected path does not key the pointer by guest thread. This is a source-level discrepancy to validate with a Windows reference fixture, especially under concurrent first access.
- **Action:** allocate and own CRT error state per guest thread using the selected Windows CRT ABI and existing thread/TLS lifecycle. Ensure `_errno` and error-setting runtime functions use the current guest thread, initialize safely on first access, and free state on normal exit, failed creation and process termination. Audit related `_doserrno`, locale and runtime state separately rather than assuming all globals are thread-local. Preserve guest pointer isolation and do not conflate Win32 last-error with CRT errno.
- **Acceptance:** run two guest threads that retain `_errno` pointers, set different values and repeatedly invoke failing CRT functions while synchronizing; verify values and pointer lifetime against the selected Windows CRT. Test concurrent initialization, thread exit/reuse, malformed buffers and process teardown; test both supported architectures and document any architecture not yet wired to this CRT.

### AUD-057 - Proc file-descriptor link authorization requires urgent verification

- **Observed at 0.1.15:** `kernel/src/linux_proc.rs::pid_node` checks caller UID for listing another process's `fd` directory and for `environ` and `maps`; its `link(me, path)` obtains another process's `fd` target without a visible UID check. `kernel/src/linux.rs` uses that link helper during path resolution and `readlink`. This suggests direct access by a known `/proc/<pid>/fd/<n>` path may bypass the directory-listing check. The entire resolver and effective permission chain have not been proven, so this is a security concern requiring a reproduction, not a confirmed exploit.
- **Action:** first reproduce with two non-root accounts and direct readlink/follow calls. Centralize authorization for sensitive proc nodes and links so directory listing, lookup, readlink, follow, open and descriptor duplication all apply the same selected Linux-compatible policy, including process identity, dumpability/privilege and process-exit races. Revalidate permission at use and do not expose target paths or handles before checking; apply equivalent checks to exe/cwd/root where the selected policy requires. Preserve self and authorized diagnostic access.
- **Acceptance:** Linux guest tests with known and guessed PIDs/fds across same and different users, privileged callers, PID reuse, symlink traversal, descriptor closure and process exit races; verify unauthorized users cannot learn or open protected targets. Compare the supported policy with a pinned Linux reference and run native VFS cross-user regressions. Confirm a denied operation leaves no handle or resource behind.

### AUD-058 - Linux sendmsg discards ancillary data without reporting it (P0 compatibility)

- **Observed at 0.1.15 (`dbc8282`):** `kernel/src/linux_net.rs::sendmsg` reads the message header, destination and payload but does not inspect the control pointer or control length before calling `send`. `recvmsg` writes zero control length and flags, with the comment `no ancillary data`. Thus the inspected send path can report payload success without transferring requested ancillary data, including file descriptors. No end-to-end reproduction has been run. This blocks applications and desktop protocols that require descriptor transfer even where Unix sockets and ordinary byte transfers work.
- **Action:** immediately fail a nonempty unsupported control request before sending payload, with an explicit ABI-appropriate error, rather than silently discarding it. Then implement bounded, alignment-checked Linux `cmsghdr` parsing for the selected 64-bit and eventually 32-bit ABI. Add `SCM_RIGHTS` using references to transferable open file descriptions, permission and capability checks, per-message ownership, receiver descriptor reservation and atomic publication; implement credentials only with kernel-generated, authenticated identity. Define truncation and `MSG_CTRUNC`, `MSG_CMSG_CLOEXEC`, peek, partial stream sends, socket close, abandoned queues and failure cleanup according to reference Linux behavior. Use existing handle rights and reject malformed or unsupported messages safely. Integrate this with the compositor/Wayland and application sandbox instead of bypassing process isolation.
- **Acceptance:** independent Linux guest processes pass file, memfd and socket descriptors over stream and datagram Unix sockets, close sender descriptors and verify receiver access and shared offsets; compare data and control ordering, `MSG_PEEK`, partial buffers, truncation flags, close-on-exec and errors with pinned Linux. Test unauthorized handle transfer, malformed lengths/alignment, invalid guest memory, receiver handle exhaustion, simultaneous close and process death; assert no leaked handles or duplicated ownership. Run a real compositor/client shared-buffer fixture on the shipped QEMU image with a negative control that breaks descriptor transfer. Retain the explicit unsupported result until all applicable paths are implemented.

### AUD-059 - Linux copy_file_range needs position and failure atomicity review (P0 data integrity)

- **Observed at 0.1.15 (`dbc8282`):** `kernel/src/linux.rs`, syscall 326, reads from the source with `in_f.read` when the caller provides no explicit input offset, before writing the destination. When explicit offset pointers are provided, it copies updated offsets to guest memory after destination writes. The source does not establish that a short or failed destination write leaves input position and offset results consistent with Linux; nor does it establish behavior for invalid writable offset pointers, same-file overlap or concurrent shared file descriptions. These are source-level concerns, not a reproduced data-loss claim.
- **Action:** first build differential tests and trace `OpenFile::read`/`write`, VFS persistence and guest-memory validation. Implement bounded, checked copying with correct input/output position advancement by bytes actually transferred and Linux-compatible partial-I/O and error results. Serialize shared open-file-description position changes, safely handle same-inode overlap and concurrent mutation, and prevent arithmetic overflow and unauthorized access. Define and test offset-pointer fault semantics against the selected Linux reference; avoid promising rollback of a write when Linux itself permits partial progress. Preserve filesystem safety and owner quota accounting and retain explicit unsupported errors for combinations not yet safe.
- **Acceptance:** on disposable images use independent Linux guest fixtures and a pinned Linux reference to test implicit and explicit offsets, aliases/duplicated descriptors, overlapping ranges, EOF, short destination writes, disk-full, quota, permissions, invalid or read-only offset pointers and concurrent operations. Verify returned count/error, source and destination positions, actual bytes and persistence after reboot; inject failures before and after each copy chunk. Include a large streamed file and cross-filesystem cases, and verify no kernel crash or leaked resources.

### AUD-060 - Linux random interfaces differ in degraded-entropy handling (P0 security)

- **Observed at 0.1.15 (`dbc8282`):** `kernel/src/random.rs::init` initializes a DRBG even when only jitter is available, marking the state degraded; `fill` generates from the initialized DRBG without visibly checking that state. `kernel/src/linux.rs::getrandom` calls `try_recover` and returns `EAGAIN` if recovery fails, while its `/dev/random` and `/dev/urandom` read branch calls `fill` directly. Linux process stack setup also calls `fill` for `AT_RANDOM`. This indicates inconsistent trust handling in the inspected paths; actual entropy quality and exploitability were not measured, and other call sites require a full review.
- **Action:** trace every entropy consumer, distinguish non-security identifiers from cryptographic random data, and define one explicit readiness contract for guest-visible random interfaces, process secrets, TLS, key generation and authentication. Route security-sensitive output through a checked provider that refuses or blocks safely until trustworthy seeding and crypto self-tests succeed; implement recovery, cancellation and nonblocking behavior deliberately. Do not silently downgrade Linux or Windows consumers to jitter-only bytes, and never log seed material. Review the upstream cryptographic provider and seeding assumptions under the project rules.
- **Acceptance:** with hardware and VirtIO RNG disabled or failing in QEMU, exercise Linux getrandom, both device paths, ELF startup and representative Windows randomness and TLS/key-generation fixtures; verify no security-sensitive output is falsely reported as trusted. Restore the source and verify recovery, concurrent callers, zero-length and nonblocking requests, entropy health failures and reboot behavior. Compare guest API errors and blocking behavior against the documented HKOS contract and selected Linux/Windows references; record any deliberate difference.

### AUD-061 - Unix datagram and sequenced-packet socket pairs share stream backing

- **Observed at 0.1.15 (`dbc8282`):** `kernel/src/linux_net.rs::socketpair` accepts Unix types 1, 2 and 5 (stream, datagram and sequenced packet), and constructs each using the same `unix_pair()` pipe endpoints. The inspected Unix send and receive branches use those endpoints without a visible type-specific message queue. This suggests message boundaries, truncation and zero-length message semantics are not preserved for datagram and sequenced-packet pairs. This is a source observation requiring differential reproduction; it does not assert every Unix socket operation is broken.
- **Action:** until correct, explicitly reject unsupported socket types rather than providing stream semantics under a message-oriented type. Extend the existing socket implementation with bounded per-direction message queues for datagram and sequenced-packet sockets, preserving individual payloads, ordering, atomic send and proper truncation, peek, readiness and close semantics. Integrate ancillary-data ownership from AUD-058, per-socket resource accounting and safe wakeups. Preserve byte-stream behavior for `SOCK_STREAM`; validate Linux-specific connection, listen and address rules separately for each type.
- **Acceptance:** compare QEMU Linux guest fixtures with a pinned Linux reference for all three socketpair types: multiple sends followed by oversized and undersized receives, zero-length messages, `MSG_PEEK`, truncation flags, nonblocking/full queues, concurrent senders, shutdown and descriptor duplication. Verify `SO_TYPE`, poll/epoll readiness and message ordering; test process death, queue exhaustion and ancillary descriptor cleanup. Run a real user-space IPC client that requires message boundaries.

> Installer host verification update: with the current working tree, `cargo test --locked --lib installer::tests --target-dir ..\target\audit-installer` passed 25 tests, including a 15 GiB plan with a 64 MiB source EFI image. This is a pure host test; EFI source padding, the built kernel, optical boot, real install and reboot remain unverified. The source root partition defaults to the remainder of the chosen free extent; full use remains constrained by quota and application I/O limits described in AUD-048 and PKG-QUOTA-01.

## User-reported installer and package regressions (requires reproduction)

- **PKG-RETRY-01:** User reports a DNS failure stops Debian app/dependency installation without retrying the failed package. At `dbc8282`, `user/src/bin/hk.rs` retries at most three times only for error strings containing `receive failed`, `send failed`, or `download incomplete`; other errors immediately return. Trace DNS failure propagation through the actual resolver and download code. Implement bounded retry with backoff and cancellation for classified transient DNS/network failures, preserving a verified package cache and avoiding replay of installed package scripts; report the package, attempt, error and final resumable state. Never retry checksum/signature failures as trusted success. Test deterministic injected DNS failures on an individual dependency followed by recovery, exhausted retries, cancellation and restart, checking all final packages and database consistency in a booted VM.
- **PKG-QUOTA-01:** User reports VLC installation fails with storage quota exceeded while RAM reports 547 MB used of 7,980 MB. These metrics measure different resources and do not establish the failure cause. At `kernel/src/fs/mod.rs::user_quota` the per-owner logical quota is derived from total RAM, clamped to 64 MiB–16 GiB; `reserve_growth` also maps a free-memory reserve failure to `FsError::Quota`, which maps to ENOSPC. Inspect the package installer, VFS owner accounting, package cache/unpacking, mounted persistence and memory reserve at the failure point before attributing the cause. Instrument a reproducible VM install with RAM, actual filesystem capacity, per-owner logical usage/quota, required temporary and final space and precise underlying error; distinguish RAM reserve, owner quota and disk-full in user-visible errors. Replace RAM-derived quota on persistent storage with explicit, capacity-aware policy while keeping bounded safe live-RAM operation, transaction recovery and owner charging. Exercise VLC and its dependencies with the reported VM size, low RAM, small/full volumes, cached/uncached packages and interrupted retries; verify no premature success, corrupted package database or orphaned temporary files. Coordinate with AUD-048 and PKG-RETRY-01. Report observed sizes and retain test logs.
- **PERF-VBOX-01:** User reports HKOS is very sluggish in VirtualBox. Current working tree includes uncommitted changes, so commit `dbc8282` alone does not identify this source state. `kernel/src/drivers/display.rs` distinguishes VirtualBox DISPI, VMSVGA and fallback paths; `kernel/src/drivers/virtio_gpu.rs` describes CPU rasterization and exposes presentation counters. These observations do not establish which path the user's VM uses or prove the cause. Reproduce on the same ISO and VM configuration; record source/build hashes, host and guest CPU/RAM, VirtualBox version, graphics controller, VRAM, resolution, acceleration and guest display backend. Instrument boot time, idle/drag/fullscreen frame times, input-to-present latency, CPU usage, dirty-pixel coverage and bytes presented, with warm-up and repeated runs. Profile the actual bottleneck in desktop rendering, framebuffer copies, input polling, scheduling, storage and network before optimization. Implement bounded damage tracking, coalescing, cached rendering and efficient presentation where measurements support them; preserve synchronized framebuffer ownership, correct redraw on resize and reduced-motion behavior. Compare before/after on the same VM and on QEMU; verify correct cursor, overlapping windows, input and no idle busy loop. Separate measurable VM improvements from physical-GPU qualification and do not claim hardware acceleration unless the shipped path actually supplies it.
- **INSTALL-LAUNCH-01:** User reports desktop Install HKOS does not launch while Start menu does. `kernel/src/ui/desktop.rs` maps `Icon::Install` to `self.launch(App::Install)`; this shared dispatch does not prove that pointer hit-testing, desktop icon overlap or double-click reaches it. Reproduce in the exact ISO and inspect icon position, hit-testing, selection and event delivery. Fix the real interaction path, maintain keyboard accessibility and prevent duplicate wizard instances; test desktop double-click, keyboard activation and Start menu on multiple resolutions in QEMU.
- **INSTALL-15GB-01:** User reports a 15 GB target fails with insufficient space, including after choosing erase. `kernel/src/pure/installer.rs` sets `MIN_ESP` to 100 MiB and `MIN_ROOT` to 64 MiB, but actual plan also depends on live ESP sectors, alignment and detected partitions. `installer_ui.rs` creates a separate explicitly requested whole-disk plan for W/erase; neither minimum proves a 15 GB image can be installed with the current live payload. Reproduce both decimal 15 GB and 15 GiB disposable images with blank, full GPT and foreign layouts and record `esp_sectors`, partition ranges, exact error and live-medium selection. Fix sizing arithmetic or erase selection if defective, calculate required space from actual payload and metadata, and display required versus available space; preserve disk identity checks, keep-existing default, explicit destructive confirmation and all foreign-data safeguards. Verify erase on disposable images only, reboot installed image, test interruption and verify untouched separate disks by hash. Do not write to the user's real drives during investigation.

## Source findings added during audit

### AUD-001 — Empty-disk discovery above 256 MiB cannot complete

- **Observed:** `kernel/src/fs/persist.rs::installer_disks` sets `INSTALLER_SCAN_MAX = 256 << 11` sectors and classifies a disk without a valid GPT as `Existing::Unrecognised` above that threshold. It does not declare a sampled disk blank. `kernel/src/pure/installer.rs::execute` rechecks `Existing::Blank` with `whole_disk_zero` or the intent-marker resume rule. This is a functional limitation rather than evidence of an unsafe partial blank verdict.
- **Fix:** add a cancellable background scan bounded to the reviewed device and full target region, yielding between bounded reads; persist a scan state and byte progress in `installer_ui::Wizard`. Bind its result to serial, geometry and a device generation, invalidate on removal/change/error, and repeat the complete scan immediately before automatic writes. Do not equate cancel, unreadable sectors, headers-only checks or a sample with blank. Keep explicit wipe as a separate clear destructive action.
- **Acceptance:** test a >256 MiB disposable sparse image, nonzero bytes near end, every chunk boundary, read failure, cancellation, target swap and mutation between review and execute. Assert no writes for all refusal cases; run QEMU installer with a large blank virtual disk, then reboot the installed image. Existing foreign data must hash unchanged when refusing.

### AUD-002 — Explicit wipe needs state and identity revalidation

- **Observed:** `kernel/src/pure/installer.rs::execute` uses `Existing::WipeConfirmed => true` for its `unchanged` check; `kernel/src/fs/persist.rs::install_to` compares model, serial and size, with a `(no serial reported)` fallback. `Existing::WipeConfirmed` itself does not carry the reviewed prior layout. Further call-path analysis and a race test are required before asserting a vulnerability, but review state can change without this branch comparing it.
- **Fix:** bind explicit destructive confirmation to a unique available device identity, geometry, reviewed layout/header digest, planned ranges and a fresh generation token; re-read and compare immediately before first write, refuse ambiguous no-serial devices unless an equally strong stable identity is established. Present the affected device and all data loss explicitly and require deliberate confirmation. Serialize target use with mount and hotplug updates.
- **Acceptance:** disposable image tests change GPT/MBR or identity after confirmation, swap two equal-size same-model targets, inject read failure and race mount/hotplug. Every mismatch must abort before writes; confirm that intentionally authorized wipe still succeeds only on the exact reviewed device.

### AUD-003 — Live application payload cannot fit the current initramfs contract

- **Observed:** root `build.rs` packs a fixed list of native user programs, permits `HKOS_LINUX_TEST_ROOT` only for testing, and caps release initramfs at 8 MiB. This does not ship a browser or office suite. A DVD-sized ISO alone does not solve the loader and RAM limits.
- **Fix:** keep a small boot-critical initramfs and define a separate read-only live application filesystem on the ISO with an integrity-verified manifest and bounded on-demand reads. Extend BIOS/UEFI media discovery, VFS mount and app dependency resolution. Package explicitly reviewed distributable binaries, runtime libraries, fonts, licenses and sources, and a tested browser and office suite. Keep default image <= 4,700,000,000 bytes and enforce limits in the ISO build.
- **Acceptance:** build and inspect the ISO structure and size, boot both supported firmware paths offline, launch and use the selected apps from a fresh live session, exercise low memory, missing/corrupt payload, reproducibility and license manifest verification.

### AUD-004 — Unit-tested compatibility models do not establish end-to-end execution

- **Observed:** `docs/SUBTICKETS.md` identifies `kernel/src/pure/wayland.rs`, `dotnet_compat.rs`, `dx_compat.rs`, `drv_linux_kpi.rs` and `drv_wdm.rs` as partial foundations, with wire protocols, real runtimes, device integration and driver execution still outstanding. Those remaining scopes are recorded there, rather than established by a pure-model test alone.
- **Fix:** complete the runtime integration described by subtickets ST-LIN-05, ST-NET-01 through 04, ST-GFX-01 through 05 and ST-DRV-01 through 04, choosing and reviewing actual upstream components and licenses. Include isolation, ABI boundaries, scheduling, memory ownership and cleanup; retain specific supported app/device matrices.
- **Acceptance:** demonstrate actual Linux GUI client communication, real CoreCLR process, supported graphics workload and sample compatible driver through shipped kernel paths in QEMU; test malformed input, teardown, resource exhaustion and repeatability. Physical drivers remain independently qualified.

### AUD-005 — Foreign FAT32 writes are enabled and need transactional gating

- **Observed:** `kernel/src/fs/foreign.rs` foreign partition mount path sets `writable_fat32` when `Vol::open(...).clean(...)` succeeds, adds the volume to `WRITABLE_FAT`, and advertises it writable. `fat32_create`, `fat32_write` and `fat32_delete` then call `pure/fat32w.rs` mutations under `REFRESH`; `clean` checks selected FAT status bits, not an entire interruption/recovery proof. `COMPATIBILITY.md` says foreign VFS writes are absent, which conflicts with the code. Read-only FAT12/16 paths are separate.
- **Action:** immediately gate general foreign FAT32 mutation behind an explicit disposable-image test mode until each supported mutation is proven against real-format fault and interoperability tests. Keep installer ESP paths separate and preserve their existing guarantees. Audit FAT copies, status/dirty transitions, sector ordering, partial writes and flush errors, cluster leaks and cross-links; design a recovery strategy that does not reserve foreign on-disk sectors without authorization. Update UI capability labels from the actual mounted mode.
- **Acceptance:** on Linux- and Windows-created disposable FAT32 images, inject interruption at every write and flush for create/replace/truncate/delete; reopen, run independent fsck and Windows interoperability checks, verify acknowledged bytes, metadata and previous state. Default production mode must issue zero foreign writes while qualification is incomplete. Explicitly document short-name-only restrictions and unsupported operations.

### AUD-006 — Foreign disk mutation happens before VFS failure checks

- **Observed:** `kernel/src/fs/mod.rs::OpenFile::write` performs `foreign::fat32_write` before `charge`; `OpenFile::truncate` follows the same order. `open_impl` performs foreign empty-file creation before in-memory `insert`, and `O_TRUNC` writes the foreign file before `ensure_loaded` and quota adjustment. `remove_inner` calls `fat32_delete` before it locates the node and validates directory/type constraints. These paths can report a later failure after the foreign backend has already succeeded; the concrete combinations and recoverability require regression testing.
- **Action:** gate mutation as in AUD-005, then introduce one transaction with prevalidated permissions, target/type and quota reservation, serialization across foreign disk and VFS, staged in-memory publication, and a recoverable commit order. Ensure failures before commit cannot alter disk, and failures after acknowledged commit cannot leave stale cache/quota or return misleading failure. Preserve owner-charged quotas, rollback reservations, invalidate mappings only after successful publication and handle hot unplug.
- **Acceptance:** host regression with actual VFS plus mock block device: quota rejection after staged overwrite/growth/truncate, missing/stale node, wrong file type, insertion failure, failed write/flush, concurrent delete and device removal. Compare whole-image and VFS state before/after failed operations; remount and verify successful operations and accounting.

### AUD-007 — Foreign directory listings and names have explicit limits

- **Observed:** `kernel/src/fs/foreign.rs::import` skips entries after 4096 and unsafe names; secondary HKFS2 traversal refuses depth >16 or directory size >256 KiB and excludes certain dot names/links. `kernel/src/pure/fat32w.rs::short_name` accepts restricted uppercase 8.3 names; the FAT32 VFS mutation adapters do not expose full long-name functionality. These are bounded implementations, not full A-to-Z filesystem support.
- **Action:** replace snapshot import with bounded lazy directory iteration and explicit continuation/error reporting, preserving authorization and device-generation checks; implement format-correct Unicode, long-name and alias generation, safe collisions, nested directory operations, timestamps and link semantics where supported. Preserve fail-closed behavior on unsupported metadata.
- **Acceptance:** original-OS-created fixtures exceeding 4096 entries, deep directories, mixed case, long and non-ASCII names, collisions, links, removal/hotplug and low-memory enumeration. Verify complete listings or explicit errors rather than silent omission and verify interoperability after supported writes.

### AUD-008 — Installer GPT revalidation omits kept GUID and attributes

- **Observed:** `kernel/src/pure/storage.rs::Partition::eq` intentionally compares type, extent and name but excludes `unique`; the structure does not store GPT attributes. `installer::execute` uses `cur.as_ref() == Some(t)` for `Existing::Gpt`, then calls `entry_ids` and `keep_identities` to obtain GUIDs and attributes from the current table. Consequently, a GUID or attribute-only change after review is not detected by this equality check. `guard_dual_boot_preservation` appears in its definition and unit tests, with no production call in `installer.rs`; do not infer that this additional guard is active. The existing generic plan validation still checks kept extents/types.
- **Action:** capture and bind reviewed disk GUID and complete primary/backup GPT metadata, including unique partition GUID, attributes, extents, names and type; validate header/entry CRCs and consistency. Re-read and compare immediately before first write while holding exclusive device ownership. Preserve exact reviewed identities in output and fail if either copy, generation or identity changed. Wire preservation guard into the actual execution boundary, preserving explicit, separate destructive confirmation.
- **Acceptance:** on disposable GPT images mutate only partition GUID, attributes, disk GUID or alternate table after review; inject read errors or swap same-size targets. Execute must make zero writes and return a clear state-changed error. Exercise accepted unchanged shared-ESP installs and verify all retained GUIDs, attributes, bytes and boot records after reboot.

### AUD-009 — Explicit wipe selection persists after backing out

- **Observed:** `kernel/src/pure/installer_ui.rs::Wizard::input` changes the selected `DiskChoice.existing` to `Existing::WipeConfirmed` on `W`, before review and typed confirmation. Back from `Step::Review` returns to disk selection without restoring the previous `Existing` state; final confirmation is still required. The former recognized GPT layout is consequently lost from that wizard entry and cannot be used for detailed review or revalidation.
- **Action:** represent destructive intent separately from the immutable scanned layout; clear intent, planned data and confirmation token when navigating back, changing disk or rescanning. Reconstruct review from retained original GPT and show all affected partitions. Treat `W` as a request to review, not as the final authorization; bind final typed consent to reviewed target and plan as in AUD-002.
- **Acceptance:** wizard tests for W -> back -> Enter, W -> back -> select another disk, W -> failed plan, cancellation and repeated selection. The original layout must remain visible and an install without newly confirmed destructive intent must never produce a wipe plan; test final consent and device swap in the integration path.

### AUD-010 — FAT mutation errors do not visibly quarantine the volume

- **Observed:** `kernel/src/pure/fat32w.rs::create_file` explicitly notes that a failed commit may leave orphan clusters; `mutate_file` says to stop using the volume and perform offline repair after any I/O failure. `kernel/src/fs/foreign.rs::fat32_create`, `fat32_write` and `fat32_delete` map errors to VFS errors but do not visibly remove the volume from `WRITABLE_FAT` or mark a per-volume error state in these adapters. Rechecking FAT clean bits alone is not proof of recovery.
- **Action:** implement AUD-005's production write gate. For disposable tests and any later qualified writable backend, latch an error/unknown-commit state against stable volume identity after a potentially mutating error; revoke writes and notify the UI, preserve pending evidence, and require a verified unmount/recovery/remount before re-enabling. Classify preflight failures that provably perform no writes separately from unknown-commit errors.
- **Acceptance:** cut each create/replace/delete sector write and flush on disposable images, attempt a second mutation and assert refusal until verified recovery. Verify remount and repair results using an independent FAT checker and assert UI access labels reflect quarantine. Preserve existing file contents where the storage model can guarantee them; document otherwise.

### AUD-011 — Default ISO generation requests UEFI only

- **Observed:** `build-iso.ps1` invokes `tools/mkiso` with `--uefi --verify` and no `--bios`; `tools/mkiso/src/main.rs` separately accepts `--bios <FILE>` and passes it into the ISO creation and validation routines. Thus the default command does not request the BIOS optical boot entry, even though a BIOS disk loader exists. BIOS optical boot of the default output was not run during this audit.
- **Action:** build a version-matched BIOS El Torito boot image from the existing BIOS loader and user/kernel artifacts, include both BIOS and UEFI catalog entries in one ISO, expose explicit firmware options, and reject missing or stale input with identity/hash checks. Keep default image under the single-layer DVD limit; verify catalog, image extents and boot files before atomic publication. Integrate with the live payload work in AUD-003.
- **Acceptance:** independent ISO parser validates both platform entries and required files; boot the exact same ISO under QEMU OVMF and SeaBIOS, reach desktop and verify serial markers, test corrupt/missing images and DVD-size limits, and check SHA-256 reproducibility of fixed inputs. Preserve existing disk-image BIOS tests as separate coverage.

### AUD-012 — Linux i386 execution supports only a small syscall subset

- **Observed:** `kernel/src/linux.rs::dispatch32` translates only listed layout-independent i386 syscall numbers and returns `ENOSYS` for all others; `spawn32` and 32-bit process state do exist. Therefore parser and process startup alone do not provide full i386 Linux application compatibility.
- **Action:** define a versioned i386 syscall/ABI matrix and implement 32-bit pointer, structure, time, signal, stat, memory, process, thread, futex, file and socket conventions, including overflow and privilege checks. Add the interpreter, dynamic linking, TLS and process-start ABI needed by selected redistributable i386 programs; preserve explicit `ENOSYS` for unimplemented calls. Reuse shared validated logic only after architecture-specific structure translation.
- **Acceptance:** execute 32-bit static and dynamically linked fixtures through shipped initramfs/QEMU, compare struct layouts and observable results to a reference Linux system, test pointers crossing user limits, error paths, signal return, threads and 64-bit time. Record actual tested applications, toolchain and exact image.

### AUD-013 — Linux compatibility lacks signal-stack and pathname options

- **Observed:** `kernel/src/linux.rs` syscall 131 `sigaltstack` permits query/disable but returns `ENOSYS` when enabling; `openat2` rejects nonzero resolution flags and `execveat` rejects empty-path descriptor execution. Unsupported behavior is explicit, but selected browser and office dependencies may need it.
- **Action:** implement per-thread alternate-stack state and nested delivery/return with stack bounds, masks and cleanup; implement required `openat2` resolution semantics under a race-safe VFS traversal and correct `execveat` descriptor semantics. Preserve existing security checks and refuse unsupported flags until their semantics are complete.
- **Acceptance:** compare against Linux fixtures for nested signal handlers, stack overflow/bad pointer, thread isolation and sigreturn, and for dirfd traversal, symlink/mount races, empty paths, bad descriptors and credentials. Execute both positive and adversarial tests from real userspace in QEMU and assert no sandbox escape.

### AUD-014 — Socket peek is explicitly unsupported

- **Observed:** `kernel/src/linux_net.rs::recv` returns `EOPNOTSUPP` for `MSG_PEEK`; TCP, UDP and Unix socket paths otherwise dispatch to different queues. This is a concrete compatibility limitation rather than proof that networking is absent.
- **Action:** add non-consuming read semantics in each supported transport's queue ownership layer, preserving stream/datagram boundaries, credentials and lock ordering. Integrate blocking/nonblocking, EOF, readiness and cancellation behavior; reject unknown flags consistently. Avoid consuming packets on short user buffers or copy failures where Linux semantics require preservation.
- **Acceptance:** run Linux userspace socket fixtures for repeated peek/read on TCP, UDP and Unix sockets, short and zero buffers, concurrent writers, poll/epoll readiness, nonblocking EAGAIN, shutdown and signals. Compare bytes, datagram boundaries and return values with Linux, including negative/error cases, then run QEMU network regression tests.

### AUD-015 — Desktop application launch can trigger an unattended install

- **Observed:** `kernel/src/ui/desktop.rs` handles the Firefox and Thunderbird Start actions by injecting a terminal command. When their executables are absent, it injects `hk install -y firefox-esr; firefox-esr` or the Thunderbird equivalent. The bundled native initramfs list in `build.rs` does not itself contain either executable. `App::Browser` describes an HTTPS text preview, not a full graphical browser.
- **Action:** ship and validate a licensed browser and office suite through AUD-003. If an optional app is absent, use the existing bounded package review flow to display publisher, package, dependencies, scripts, size, permissions, progress and errors, and require explicit consent before changing the system. Launch via an argument-safe process API with the authenticated user session, not a synthetic command typed into a shared console; honor install failure and prevent execution of an unrelated pre-existing executable. Keep offline behavior clear.
- **Acceptance:** on a fresh offline live image, launch and actually use bundled applications without downloads; for optional packages test declined consent, missing network, signature/hash failure, dependency failure, shell metacharacter filenames, cancel and retry, and successful launch. Verify no install begins on mere Start-menu click without an approved package plan.

### AUD-016 — Network driver layer selects only one wired adapter

- **Observed:** `kernel/src/drivers/nic.rs` stores `SpinLock<Option<Nic>>`; `Nic` has PCnet, e1000, legacy/transitional virtio-net and RTL8139 variants, and `init()` selects the first successfully initialized driver. This source path does not enumerate concurrent interfaces or implement a Wi-Fi adapter. Existing IPv4/IPv6 socket code is separate and should not be confused with universal physical network support.
- **Action:** replace the singleton with a bounded interface registry keyed by stable device identity, per-interface link/IP/DHCP/DNS/route state, lifecycle and hotplug-safe teardown. Retain the existing drivers and integrate supported Wi-Fi via the reviewed Linux-driver compatibility strategy and firmware distribution policy. Add a signed, versioned hardware matching catalog and consent-based updates with fallback to bundled drivers; expose actual link state and actionable errors in the existing UI.
- **Acceptance:** in QEMU attach two NICs, enumerate both, verify independent addressing/routes, disconnect/reconnect, switch default route and exercise shutdown while traffic is active. Validate driver matching with offline fixtures and reject malformed, incompatible, expired or unsigned updates. Test Wi-Fi association/authentication with a suitable simulated radio before physical qualification.

### AUD-017 — Browser destinations do not launch a graphical browser

- **Observed:** `kernel/src/ui/desktop.rs::launch_hub_target` maps `app://browser` to `open_network`, and `Desktop::launch(App::Browser)` opens a terminal plus a text-preview explanation. The `Firefox` launcher and release payload limitations are documented in AUD-015 and AUD-003. The network form itself is a distinct, existing UI.
- **Action:** route browser actions to a verified browser executable using the safe user-session launcher in AUD-015; keep the network settings action distinct. Integrate the graphical client surface, input, clipboard, accessibility and lifecycle with the compositor after the Linux/Windows GUI ABI requirements are met. If the browser is unavailable, show its actual status without claiming it launched.
- **Acceptance:** QEMU UI automation opens the browser from Smart Hub, Start and file associations and confirms a functional page, typing and closing without opening network settings. Test offline, missing binary, process failure and multiple windows. Browser and networking remain separate actions.

### AUD-018 — Ticket source references need normalization

- **Observed:** a read-only scan of `docs/TICKET_STATUS.json` at `e18bb7a` found 243 recorded code references that resolve as exact repository-root file paths and 56 that do not; many of the latter are shortened paths such as `fs/persist.rs` or `pure/hkfs2.rs`, so a missing root-relative match is not proof the code is absent. This count covers only entries matching a simple source-file path pattern.
- **Action:** resolve each shortened reference to an exact source file and symbol, retain ambiguous or missing references as explicit audit tasks, and associate actual acceptance and runtime evidence with each ticket. Do not mark an item implemented merely because a similarly named file exists. Track revision and distinguish historical test reports from fresh exact-artifact runs.
- **Acceptance:** a validator reports every ticket's exact existing paths, ambiguity and missing paths; review each mapping against source and tests, account for the eight verification-only items, and verify no unmatched criteria or ticket IDs. Re-run relevant tests on the final source fingerprint.

## Recorded source reference resolution

Automated filename matching only; not a source audit. Searched 1077 files excluding generated/build/archive directories. Exact paths are preferred; candidates require human verification.

- Ticket 047: `fs/persist.rs` — resolved: `kernel/src/fs/persist.rs`.
- Ticket 047: `pure/hkfs2.rs` — resolved: `kernel/src/pure/hkfs2.rs`.
- Ticket 051: `persist.rs` — resolved: `kernel/src/fs/persist.rs`.
- Ticket 055: `disk_safety.rs` — resolved: `kernel/src/pure/disk_safety.rs`.
- Ticket 055: `fs/persist.rs` — resolved: `kernel/src/fs/persist.rs`.
- Ticket 059: `audit.rs` — resolved: `kernel/src/audit.rs`.
- Ticket 059: `process.rs` — resolved: `kernel/src/process.rs`.
- Ticket 059: `pure/authorization.rs` — resolved: `kernel/src/pure/authorization.rs`.
- Ticket 060: `pure/login.rs` — resolved: `kernel/src/pure/login.rs`.
- Ticket 060: `ui/login.rs` — resolved: `kernel/src/ui/login.rs`.
- Ticket 064: `display.rs` — resolved: `kernel/src/drivers/display.rs`.
- Ticket 064: `virtio_gpu.rs` — resolved: `kernel/src/drivers/virtio_gpu.rs`.
- Ticket 065: `ahci.rs` — resolved: `kernel/src/drivers/ahci.rs`.
- Ticket 065: `block.rs` — resolved: `kernel/src/drivers/block.rs`.
- Ticket 065: `nvme.rs` — resolved: `kernel/src/drivers/nvme.rs`.
- Ticket 065: `xhci.rs` — resolved: `kernel/src/drivers/xhci.rs`.
- Ticket 079: `drivers/display.rs` — resolved: `kernel/src/drivers/display.rs`.
- Ticket 079: `pure/typography.rs` — resolved: `kernel/src/pure/typography.rs`.
- Ticket 079: `ui/fb.rs` — resolved: `kernel/src/ui/fb.rs`.
- Ticket 080: `drivers/display.rs` — resolved: `kernel/src/drivers/display.rs`.
- Ticket 081: `ui/sound.rs` — resolved: `kernel/src/ui/sound.rs`.
- Ticket 082: `drivers/xhci.rs` — resolved: `kernel/src/drivers/xhci.rs`.
- Ticket 083: `pure/update.rs` — resolved: `kernel/src/pure/update.rs`.
- Ticket 083: `updater.rs` — resolved: `kernel/src/updater.rs`.
- Ticket 084: `fs/persist.rs` — resolved: `kernel/src/fs/persist.rs`.
- Ticket 118: `appearance.rs` — resolved: `kernel/src/pure/appearance.rs`.
- Ticket 118: `pure/workspaces.rs` — resolved: `kernel/src/pure/workspaces.rs`.
- Ticket 118: `theme.rs` — resolved: `kernel/src/pure/theme.rs`.
- Ticket 118: `ui/desktop.rs` — resolved: `kernel/src/ui/desktop.rs`.
- Ticket 120: `pure/taskmgr.rs` — resolved: `kernel/src/pure/taskmgr.rs`.
- Ticket 120: `ui/desktop.rs` — resolved: `kernel/src/ui/desktop.rs`.
- Ticket 121: `console.rs` — resolved: `kernel/src/console.rs`.
- Ticket 121: `drivers/ps2.rs` — resolved: `kernel/src/drivers/ps2.rs`.
- Ticket 121: `linux_tty.rs` — resolved: `kernel/src/linux_tty.rs`.
- Ticket 121: `pure/keymap.rs` — resolved: `kernel/src/pure/keymap.rs`.
- Ticket 122: `ui/desktop.rs` — resolved: `kernel/src/ui/desktop.rs`.
- Ticket 122: `ui/login.rs` — resolved: `kernel/src/ui/login.rs`.
- Ticket 123: `panic.rs` — resolved: `kernel/src/panic.rs`.
- Ticket 123: `process.rs` — resolved: `kernel/src/process.rs`.
- Ticket 123: `updater.rs` — resolved: `kernel/src/updater.rs`.
- Ticket 134: `linux_net.rs` — resolved: `kernel/src/linux_net.rs`.
- Ticket 134: `net.rs` — ambiguous: `kernel/src/net.rs`, `kernel/src/pure/net.rs`.
- Ticket 134: `tcp.rs` — resolved: `kernel/src/tcp.rs`.
- Ticket 135: `pure/netcfg.rs` — resolved: `kernel/src/pure/netcfg.rs`.
- Ticket 135: `ui/desktop.rs` — resolved: `kernel/src/ui/desktop.rs`.
- Ticket 138: `drivers/pcnet.rs` — resolved: `kernel/src/drivers/pcnet.rs`.
- Ticket 138: `nic.rs` — resolved: `kernel/src/drivers/nic.rs`.
- Ticket 171: `pure/damage.rs` — resolved: `kernel/src/pure/damage.rs`.
- Ticket 171: `sched.rs` — resolved: `kernel/src/sched.rs`.
- Ticket 171: `ui/fb.rs` — resolved: `kernel/src/ui/fb.rs`.
- Ticket 201: `fat32w.rs` — ambiguous: `kernel/src/pure/fat32w.rs`, `tools/hkinstall/tests/fat32w.rs`.
- Ticket 202: `fat32w.rs` — ambiguous: `kernel/src/pure/fat32w.rs`, `tools/hkinstall/tests/fat32w.rs`.
- Ticket 203: `foreignfs.rs` — resolved: `kernel/src/pure/foreignfs.rs`.
- Ticket 237: `linux_abi.rs` — resolved: `kernel/src/pure/linux_abi.rs`.
- Ticket 238: `ui/linux_apps.rs` — resolved: `kernel/src/ui/linux_apps.rs`.
- Ticket 250: `sched.rs` — resolved: `kernel/src/sched.rs`.

### AUD-019 — Installer resume can reformat an already installed root

- **Observed:** `kernel/src/pure/installer.rs::execute` defines `resuming` as the current effective GPT being equal to `planned_table(plan)` and permits execution when that comparison succeeds. The subsequent path always calls `hkfs2::format` on the planned root, including when `resuming` is true. Its `execute_installs_and_verifies` test calls execute a second time but checks only success, without putting user data on the root and asserting preservation. This is a source-level data-loss risk; a fresh runtime reproduction was not performed in this audit.
- **Additional traced evidence:** `planned_table` sets each unique GUID to zero, while `storage.rs::Partition::eq` omits unique GUID from equality. `execute_installs_and_verifies` explicitly treats a second run as a resume without checking retained file contents. The interruption test samples write cuts using `step_by` plus the final six cuts; it is not evidence that every write and flush boundary was tested. `hkfs2::format_layout` writes zeroes to metadata areas, confirming that the unconditional format is a destructive operation.
- **Action:** separate a verified interrupted-install transaction from an installed system: persist a durable transaction identity, phase and source/target binding; allow replay only when its journal proves the target belongs to that incomplete transaction. Before any destructive root write, validate the phase and existing root identity, and refuse a complete installation or a mismatched/absent marker. Make completion durable and clear or transition the intent atomically; preserve current data on normal retries. Do not treat matching GPT geometry as proof of incomplete installation.
- **Acceptance:** on disposable images complete an install, create and sync a sentinel file, retry the same plan and verify every sentinel byte and partition metadata remains unchanged; repeat after simulated reboot. Fault-inject every phase, including intent publication, root format, table writes, shared ESP, completion-marker write and flush. Each restart must either preserve the old/installed system or resume only a verified incomplete transaction; assert no out-of-range writes and no automatic reformat of an already completed system.

### AUD-020 — Live ISO installer source depends on a bounded RAM capture

- **Observed:** `src/main.rs::capture_live_esp` captures the loaded UEFI device only if its reported size is between 512 KiB and 128 MiB; otherwise it returns `(0, 0)`. `kernel/src/fs/persist.rs::install_to` requires either a discovered live ESP or that captured source. The BIOS handoff sets `live_esp_address` and `live_esp_bytes` to zero. Larger media and firmware-specific device handles can therefore lack the installer source; actual effects depend on firmware and media layout and require an integration run.
- **Action:** implement a bounded, validated on-demand boot-media reader or authenticated content manifest independent of copying a whole device into RAM; associate it with the boot device identity and lifetime, support BIOS and UEFI paths, check media removal and all bounds, and keep the live source immutable. Propagate source-unavailable reasons to installer UI without offering a destructive path that cannot finish.
- **Acceptance:** boot the same generated ISO under OVMF and SeaBIOS with virtual optical media over 128 MiB, exercise fresh and shared-ESP installs onto disposable images, reboot both, and verify exact payload hashes. Inject source removal, short reads, corrupt manifest and low-memory allocation; assert no target mutation until preflight succeeds.

### AUD-021 — Update confirmation occurs at desktop initialization

- **Observed:** `kernel/src/ui/desktop.rs` starts the update-confirm task immediately after `HKOS_DESKTOP_READY` and before presenting the initial login frame. `kernel/src/updater.rs::confirm_boot` confirms a matching trial slot when this callback runs; it does not itself check sign-in, storage durability or network/app health. That is the present health policy, not evidence that these other subsystems work.
- **Action:** define a release health contract and persist bounded trial state; confirm only after required storage, desktop/input and user-session checks succeed or an explicit appropriate recovery policy determines degraded health is acceptable. Keep rollback counters durable, verify target identity and signed bundle, and explain failed checks and rollback in the UI. Do not require external network for an offline-capable release unless the chosen policy explicitly needs it.
- **Acceptance:** inject failures before login, after login, during disk flush and confirmation state writes; reboot repeatedly and verify expected rollback or confirmation, highest-version policy and no loss of prior slot. Run successful and unsuccessful trial boots from the exact built image in QEMU; record each state transition.

## Storage format integration map (source inspection)

This map records source paths, not a fresh interoperability certification. All mutations require the fault, recovery and reference-OS gates in P0-04; an implementation or offline helper alone is insufficient. Format-specific unsupported features must fail explicitly.

| Format | Current source and visible path | Implementation required |
|---|---|---|
| HKFS2 | `kernel/src/pure/hkfs2.rs`, `kernel/src/fs/persist.rs`; secondary mounts via `kernel/src/fs/foreign.rs` are read-only and bounded. Pool and encryption models exist separately. | Complete transaction/recovery and volume/partition identity, wire pools, snapshots, encryption and key recovery to the mounted path and UI; verify quota and multi-TiB crash cases. Resolve AUD-019 before installing or retrying. |
| FAT12 | `foreign.rs` detects FAT and exposes live reads; `pure/fat32w.rs` has FAT12 entry, allocation and legacy offline operations. Writable VFS adapter is FAT32-only. | Implement full fixed-root/FAT12 packed-entry mutations, LFN, directory growth within format bounds, cross-parent moves, formatting and verified recovery; integrate VFS/UI after image fault and interoperability qualification. |
| FAT16 | Same live-read route and `fat32w.rs` legacy engine; writable VFS adapter is FAT32-only. | Implement and qualify FAT16 allocation/mirrors, fixed-root bounds, LFN, directory operations and durable recovery; integrate VFS/UI with explicit read-only fallback. |
| FAT32 | `foreign.rs` currently advertises clean volumes writable and exposes create/replace/delete; `fat32w.rs` contains short-name rename/append/offset helpers. | Gate unsafe production mutations; fix VFS ordering and error quarantine (AUD-005/006/010), wire full LFN/directory operations, eject/flush and independently verified recovery. |
| exFAT | `foreignfs::exfat` read/import route in `foreign.rs`; no general writable adapter appears in that mount branch. | Integrate a reviewed writable engine with allocation bitmap, upcase table, directory entry-set checksums, valid data length and dirty-state recovery; test original-OS interoperability and all interrupted mutations. |
| NTFS | `foreignfs::ntfs` read/import, preflight through `ntfs_validate`; `native_ntfs.rs` is an opt-in same-size resident fixture. | Finish production `$LogFile` replay, `$Secure` checks, nonresident allocation, metadata and name/index mutation, dirty/hibernated refusal and Windows interoperability before enabling VFS writes. A successful disposable test is not certification. |
| ext4 | `linuxfs::ext4` read/import; `native_ext4.rs` is UUID-restricted test code behind `ext4-write-test`. | Complete native extents, directories, allocation, xattrs/ACL and JBD2 semantics using the existing port and reserved redo policy; test fault cuts and `e2fsck`/Linux mount interop before enabling production writes. |
| Btrfs | `linuxfs::btrfs` read/import; no general writable adapter appears in the mount branch. | Review mature upstream reuse; implement verified COW tree and checksum, allocation, transaction, mirror and feature handling; refuse unsupported compression/multi-device profiles until implemented and tested against Linux tooling. |
| XFS | `linuxfs::xfs` read/import; no general writable adapter appears in the mount branch. | Review mature upstream reuse; implement log recovery, allocation groups, metadata CRC, B-tree and directory mutation and safe feature negotiation; qualify with Linux xfs tooling and sector-cut tests. |

For every format: test create/read/write/append/seek/truncate/rename/unlink, file and directory operations, Unicode/case collisions, timestamp and permissions behavior, free space and full disk, sync/eject/reboot, corrupt and unsupported metadata, abrupt power loss and recovery. Confirm actual OS UI and syscall calls against disposable images. Never infer production durability from helper-only tests.

### AUD-022 — Existing GPT disk GUID is replaced during publication

- **Observed:** `kernel/src/pure/installer.rs::gpt_writes_with` computes `dg = guid(seed, 1)` and inserts it into both generated GPT headers. `execute` preserves kept partition GUIDs and attributes using `entry_ids`, but this writer does not receive the original GPT disk GUID. Thus the source indicates the GPT disk GUID can change on an install beside existing partitions. This is separate from AUD-008's missing review revalidation. The exact effect on a particular operating system has not been tested here.
- **Action:** capture and CRC-validate the original disk GUID with the reviewed GPT; retain it exactly for a non-destructive install and reject conflicting primary/backup identities. Generate a new unique GUID only for an explicitly new disk layout. Bind it to the transaction/review state and read back both headers before declaring completion. Preserve existing partition identities and other applicable header metadata as specified by the selected GPT format.
- **Acceptance:** build disposable GPT fixtures with non-default disk and partition GUIDs and attributes, run successful and interrupted installs beside existing partitions, and verify both GPT headers and all retained identifiers remain unchanged. Reject disk-GUID-only changes between review and execution with zero writes. Check resulting media using independent GPT tools and boot existing OS fixtures where available.

### AUD-023 — Update state read errors are treated as missing state

- **Observed:** `kernel/src/updater.rs::read_state` maps every `v.read_file` error to `Ok(None)`, while `install_from_downloads` creates a fresh `Slots::new(installed_version())` when state is `None`. Consequently, an I/O or filesystem corruption error is indistinguishable from an absent SLOTS file at this boundary. The caller later performs additional FAT operations, so the exact outcome of each failure requires targeted testing; the loss of the previously recorded high-water mark cannot be ruled out from this path alone.
- **Action:** distinguish only a verified `NotFound` on a newly initialized owned ESP from I/O, corruption and permission errors; fail closed on the latter and require recovery. Bind state to the installed system identity, use crash-recoverable redundant authenticated state and retain anti-rollback counters across updates. Do not initialize state from the running version after an unexpected disappearance on a previously initialized installation. Keep release trust-key provisioning and rotation separate from test keys.
- **Acceptance:** inject missing state, read error, malformed state, torn write, FAT corruption, unexpected deletion and replayed old state into disposable ESP fixtures. Assert no update is staged and no anti-rollback state is reset for errors or unexpected deletion; test fresh-install initialization and signed upgrade/rollback across power cuts with exact image and QEMU boot evidence.

## Windows and Linux compatibility execution specification

**Audit boundary:** This specification consolidates source findings and recorded subtickets; it is not a completed function-by-function compatibility audit or proof that arbitrary applications, games or drivers work. Do not equate unit-tested contract types with a functioning runtime. Complete each item in dependency order and preserve the original 299 ticket IDs.

### COMP-01 — Filesystem semantics for applications

- **Current:** the format integration map above identifies native HKFS2, read paths, FAT32 mutation exposure and separately gated NTFS/ext4 test engines. `kernel/src/pure/drive_letters.rs` and VFS path handling provide drive mapping; this does not establish Windows NTFS or Linux filesystem interoperability.
- **Build:** implement stable volume identities and path translations for drive letters, Unicode and case rules; wire filesystem operations, sharing/locking, metadata, ACLs, timestamps, links, sparse and large files through the actual VFS and application handles. Maintain format-specific semantics and return explicit errors for unsupported features. Follow AUD-005/006/010 and the format matrix; never let a Windows or Linux app bypass storage transaction and permission checks.
- **Verify:** reference-OS-created disposable images for FAT12/16/32, exFAT, NTFS, ext4, Btrfs and XFS; app-driven create, read, overwrite, truncate, rename, delete, sync, reboot, ACL and cross-format copy; power cuts at every write and flush with independent consistency checks. Verify Linux path and Windows drive views refer to the same committed data.

### COMP-02 — Linux processes and applications

- **Current:** `kernel/src/linux.rs` provides ELF64 processing, syscall dispatch, an i386 process path and a narrow `dispatch32`; `linux_net.rs`, `linux_tty.rs` and `linux_proc.rs` implement selected services. The in-tree subtickets record remaining dynamic linking, GUI protocol and repo work; AUD-012/013/014 specify concrete missing calls.
- **Build:** create a per-architecture syscall/version and structure-layout matrix driven by real glibc/musl workloads; complete process/thread, TLS, signals, VM, fd/ioctl, timing, sockets, namespace and permissions semantics. Provide stable Unix-domain socket and shared-memory transports and actual Wayland/X11 server/compositor integration. Integrate signed package resolution and runtime dependencies without allowing package scripts to escape their sandbox. Preserve explicit unsupported errors until each path is correct.
- **Verify:** run pinned open-source 32/64-bit static and dynamic programs, browser and office fixtures, installers and GUI clients on the shipped ISO; compare output/errors and ABI struct offsets with reference Linux. Test malformed ELF, user-pointer boundaries, resource exhaustion, signals, concurrency, package signatures and cleanup. Publish per-app pass/fail and dependency versions.

### COMP-03 — Windows PE, NT and Win32

- **Current:** `kernel/src/windows.rs` implements selected PE64 APIs and reports unimplemented imports; `windows32.rs` has a PE32 path with explicitly unsupported TEB and nested unwind portions. `win_user.rs`, `win_crt.rs`, `pure/win32_gui.rs` and `windows_exports.rs` are further relevant components. Existing model tests do not establish full Windows compatibility.
- **Build:** select documented NT ABI targets; finish PE32/PE32+ loader relocation/import/delay-load/TLS, PEB/TEB and exception/unwind, process/thread and object handles, registry, file/share locks, security, synchronization, COM/RPC, CRT and GUI/message/input paths. Provide robust MSI/EXE install isolation and real rollback, dependency detection and launcher integration. Implement only documented or lawful clean-room behavior; verify any reusable library's license and provenance.
- **Verify:** run real redistributable x86 and x64 command-line and GUI applications and installers against pinned Windows reference results, including dynamic DLL loading, exception handling, registry persistence, shutdown and failure cleanup. Capture missing imports and syscall/API coverage, and test sandbox/permission and cross-process isolation. Name exact tested application versions rather than claiming universal compatibility.

### COMP-04 — .NET runtime

- **Current:** `kernel/src/pure/dotnet_compat.rs` contains CLR metadata parsing and PAL, memory, GC and window routing models; live CoreCLR, JIT, CLI and desktop runtime integration is not established by those models.
- **Build:** select supported upstream CoreCLR version and license, port its real platform abstraction to HKOS user processes, map virtual memory with W^X, implement threading, timers, exceptions, GC suspension, entropy, filesystem/network and P/Invoke. Support runtime discovery, framework libraries and native dependencies; separately specify how Windows-only .NET Framework and WinForms/WPF APIs map to COMP-03.
- **Verify:** boot and run actual published managed binaries: console, threads/GC, file/network, native interop, exception/JIT and a selected GUI app; test `dotnet` CLI only after its full runtime/toolchain dependencies exist. Compare outputs and resource cleanup against a reference runtime; record versions and unsupported frameworks.

### COMP-05 — DirectX, graphics, sound and games

- **Current:** `kernel/src/pure/gpu.rs`, `wsi.rs` and `dx_compat.rs` expose models and selected DRM capabilities; a state model is not a Vulkan ICD or Direct3D implementation. `docs/SUBTICKETS.md` records missing Mesa/DXVK/vkd3d runtime bring-up and device backends.
- **Build:** establish compositor shared surfaces and a working software renderer first, then reviewed Vulkan/OpenGL driver stack and GPU memory/synchronization; integrate a lawful Direct3D compatibility implementation after checking its actual dependencies, license and whether it fits the no-Wine project constraint. Implement shader compilation, swapchain, input, audio, fullscreen, focus and crash cleanup. Explicitly document licensing/DRM and anti-cheat constraints and support boundaries.
- **Verify:** real rendering conformance fixtures and selected redistributable D3D9/10/11/12/OpenGL/Vulkan workloads, with image comparisons, error handling, frame timing, audio/input, multi-thread stress and device loss. Run virtual software rendering before physical GPU qualification; report named games, hardware and measured performance.

### COMP-06 — Linux and Windows driver execution

- **Current:** `kernel/src/pure/drv_linux_kpi.rs`, `drv_wdm.rs` and `kmod.rs` model selected interfaces and broker policies; `kernel/src/drivers/nic.rs` contains a limited native wired-NIC set. Models are not general Linux kernel or Windows NT driver ABI support.
- **Build:** choose explicit supported kernel/driver ABI versions and a reviewed legal integration route, load and verify modules and firmware with version-bound dependencies, implement real PCI/USB, DMA/IOMMU, interrupt, timer, memory, work queue, power and plug/unplug contracts. Enforce capabilities and revoke access before unloading; handle fault quarantine and rollback. Package an offline baseline and provide user-approved signed updates; do not assume a Linux repository driver is executable on HKOS.
- **Verify:** run real redistributable sample drivers for virtual NIC, storage and display on actual shipped paths, prove I/O, IRQ, DMA isolation, reset and hot unplug. Fault-inject malicious descriptors, driver crashes and update failure; no cross-device or kernel data access. Keep physical-device qualification separately visible and pursue implementation without waiting for physical access.

### COMP-07 — Release evidence and completion

For each above retain source files/symbols, dependencies, exact source fingerprint, package/license manifest, supported version, successful and failing commands, QEMU logs and a separate physical-hardware state. Completion requires actual integration and applicable tests, not only unit tests or a ticket status. Use 4,700,000,000 bytes as the single-layer ISO ceiling, include offline app dependencies, and benchmark boot, app launch and game frame time against explicitly named comparable systems without asserting an unmeasured speed ranking.

### AUD-024 — Desktop About text contradicts current capabilities

- **Observed:** `kernel/src/ui/desktop.rs` About text says HKOS is not an installer and runs no Windows or Linux applications. Current source includes an installer UI and selected PE/ELF execution paths; this text is stale, though those paths do not establish general compatibility.
- **Action:** replace the static historical text with versioned, evidence-based release capability information derived from the actual build profile and supported application/device matrix. Clearly label preview and unqualified features without overstating compatibility. Keep copy localizable and bounded to the available window.
- **Acceptance:** verify About on a release build, check that version, installer and selected tested compatibility claims match the shipped artifact, and ensure unavailable features are not presented as supported. Test layout, localization and keyboard navigation.

### AUD-025 — File preview is not a full document application

- **Observed:** `kernel/src/ui/desktop.rs` reads up to 16 KiB for preview and shows a binary-file message for non-text data; the Documents action opens a folder. `kernel/src/pure/daily_apps.rs` contains document/media models but their existence alone does not establish a working office suite.
- **Action:** preserve bounded quick preview, clearly label truncation and errors, and add file association and safe user-process launch for tested document/image/media applications. Package a licensed editor and office suite and their actual dependencies through AUD-003/COMP-02. Implement proper open/save-as, unsaved-change and write-failure handling with no silent data loss.
- **Acceptance:** boot offline from the shipped ISO, open/edit/save/reopen text and selected office formats, open a file larger than 16 KiB, handle corrupt/unsupported input and full disk, and verify persisted content after reboot. Test keyboard navigation, cancellation and app crash recovery.

## Everyday OS use: implementation and acceptance matrix

| Journey | Existing source entry points | Required completion and verification |
|---|---|---|
| Boot and sign-in | `src/main.rs`, `bios/src/main.rs`, `kernel/src/ui/boot.rs`, login/session code | Complete AUD-011/020; test verified stage transitions, input, failure fallback, persisted authentication and login-gated session on both firmware paths. |
| Install and dual boot | `kernel/src/pure/installer.rs`, `installer_ui.rs`, `kernel/src/fs/persist.rs` | Resolve AUD-001/002/008/009/019/022; test reviewed disk identity, existing GUIDs and boot entries, interruption and preserved root on disposable media. |
| Files and drives | `kernel/src/ui/desktop.rs`, `kernel/src/fs/foreign.rs`, `kernel/src/fs/mod.rs` | Complete storage format matrix; test browse/search, copy/move/rename/delete, conflict handling, large files, UI progress, permissions, unplug and recovery. |
| Network | `kernel/src/drivers/nic.rs`, `kernel/src/net.rs`, `kernel/src/linux_net.rs` | Complete AUD-014/016; test offline first use, DHCP/DNS, reconnect, multiple adapters, Wi-Fi onboarding and explicit failure messages. |
| Apps and documents | `kernel/src/ui/desktop.rs`, `kernel/src/ui/programs.rs`, `build.rs` | Complete AUD-003/015/017/025 and COMP-02/03/04; test real offline launch, save/reopen, dependency consent and uninstall/rollback. |
| Settings and displays | `kernel/src/ui/desktop.rs`, `kernel/src/drivers/display.rs`, `kernel/src/pure/appearance.rs` | Verify each visible control changes actual behavior, persists appropriately, respects accessibility and reverts display changes after timeout/failure; test supported virtual modes and low resolution. |
| Updates and recovery | `kernel/src/updater.rs`, `kernel/src/pure/update.rs`, `src/main.rs` | Resolve AUD-021/023; test signed updates, state corruption, rollback, interrupted writes, recovery without internet and truthful progress. |
| Daily security | `kernel/src/pure/authorization.rs`, `kernel/src/process.rs`, VFS, package UI | Test isolation, user permissions, secure credentials, package consent, sandbox escape attempts and root-only actions end to end. |
| Responsiveness and accessibility | `kernel/src/ui/desktop.rs`, `kernel/src/ui/text.rs`, `kernel/src/pure/theme.rs` | Test keyboard-only flows, readable scaling, focus, contrast and reduced motion; implement missing screen-reader/IME functionality; measure latency and memory under real workloads. |

These are work packages and test obligations, not a declaration that all referenced controls or behaviors have passed.

### AUD-026 — Specific Windows exception and module lifecycle gaps

- **Observed:** `kernel/src/windows.rs` implements a limited `GetModuleHandleExA/W` flag subset and comments that reference-count changes are unsupported. Its `RaiseException` branch stops the process as unsupported. `kernel/src/windows32.rs` explicitly excludes exit unwind and collided unwind. These are concrete constraints on Windows applications that use DLL lifetime management and structured exceptions.
- **Action:** select the target NT ABI, maintain per-process module reference and pin counts under the loader lock, validate address/name/flag combinations and pair handles with safe unload and thread detach. Implement `RaiseException` and complete nested, collided and exit unwind with correctly validated guest exception/context records, handler ordering and process/thread cleanup; do not invoke guest callbacks while holding locks they may reenter.
- **Acceptance:** compare x86 and x64 fixtures against a defined Windows reference: repeated loads, address-based module lookup, pinning and unload, invalid handles, nested exceptions, handler continue/search, unwind and malformed records. Run real userspace/QEMU fixtures and verify no leaked handles, memory or kernel crash.

### AUD-027 — Linux ELF32 is limited to static executables

- **Observed:** `kernel/src/linux.rs::spawn32` explicitly rejects program header types 2, 3 and 7 (dynamic, interpreter and TLS), in addition to the restricted i386 syscall dispatch in AUD-012. `kernel/src/ui/desktop.rs::network_report` explicitly states Wi-Fi and Bluetooth are unsupported. These are release capability gaps, not just missing labels.
- **Action:** implement validated ELF32 interpreter/dynamic linking and TLS setup plus i386 ABI support in AUD-012, preserving ELF segment, W^X and bounds checks. For Wi-Fi/Bluetooth use COMP-06 and AUD-016 to implement actual supported devices, firmware handling and user-visible connection flows before updating the capability text.
- **Acceptance:** boot pinned static and dynamically linked i386 fixtures with TLS and compare behavior to Linux; reject malformed headers and unsupported relocations safely. Demonstrate Wi-Fi association/reconnect and Bluetooth discovery/pairing with a suitable simulated stack before later physical qualification; verify truthful UI and failure recovery.

### AUD-028 — Selected compatibility models have no direct production-symbol references

- **Observed:** a textual search of Rust files under `kernel/src` excluding `pure/` found no occurrences of `WlSurface`, `PalVmManager`, `GcSafepointCoordinator`, `DriverBroker`, `WsiSwapchain`, `DumbBuffer`, `NtfsLogFile`, `DesktopUiFramework`, `KpiRegistry` or `WdmRegistry`. A separate search found no fully qualified `hkos_kernel::` references to the respective Wayland, .NET, DirectX, Linux-driver, WDM, HKCrypt, HKFS2 pool, WSI and GPU modules outside `pure/` and `lib.rs`. These are limited textual searches: aliases, macros or indirect calls may exist, so absence of a match is not a complete call-graph proof.
- **Action:** for each model trace its exports and any alias/indirect call into the actual booted binary; document ownership, lifecycle, error and authorization boundaries. Where no real call path exists, implement COMP-01 through COMP-06 integration rather than reporting the model as complete. Use actual runtime components and binary-level fixtures, and preserve storage safety gates.
- **Acceptance:** demonstrate each claimed feature by booting the shipped kernel and running a real client or driver through production entry points; capture observable output and failure behavior. Add a negative control that breaks the integration and causes the corresponding test to fail. Track code revision and separately disclose unqualified physical hardware.

## Prioritized implementation tracks

### P0-01: Source of truth and evidence
- Compare every entry below against the original acceptance, code and tests, including the eight verification-only entries in HKOS2_Release4_Verification_Register.md. Replace ambiguous complete claims with separate implementation, integration, virtual and physical evidence fields; retain original IDs and dependencies.
- Build locked user -> kernel -> UEFI loader -> BIOS using the same source fingerprint; run boot and regression suites on the exact artifact. Preserve the current checkout and untracked data.
- Acceptance: every ID has explicit criteria, path/symbol, revision, commands, observed result and remaining work; stale evidence cannot close a new revision.

### P0-02: Boot, ISO and live environment
- Inspect src/, bios/, boot-abi/, tools/mkiso, build-iso.ps1 and kernel boot handoff. Implement matching BootInfo v2, bounded validation, fallback diagnostics, safe boot media discovery and reproducible hybrid BIOS/UEFI ISO with verified El Torito images. Integrate actual stage progress and failures into existing boot UI without artificial delay.
- Enforce a single-layer DVD limit of 4,700,000,000 bytes for the final ISO unless a larger target is explicitly selected. Budget boot, firmware, drivers, packages, licenses and updates before packaging; retain deterministic manifests, SHA-256, license notices and source obligations.
- Test clean/release builds, malformed images, boot in QEMU UEFI and BIOS, live desktop, storage and networking, and inspect optical image structures. Physical boots are a separate later matrix.

### P0-03: Installer and existing OS preservation
- Inspect kernel/src/pure/installer.rs, installer_ui.rs, kernel/src/ui and FAT/GPT helpers. Keep review tied to device serial, geometry, partition GUIDs, attributes, extents and reviewed bytes; revalidate immediately before writes. Keep GPT backup-first and primary-header-last with flushes. Preserve shared ESP entries and existing boot code; add only HKOS boot files and guarded firmware entry.
- Do not infer a disk is blank from a 256 MiB sample or headers: a complete successful zero scan of the bounded target is required at review and again before automatic formatting. Check the recent 256 MiB scan change and its call chain for conflicting verdicts. Unknown, I/O error, concurrent modification and unsupported resize fail closed. Explicit wipe must identify target and consequences and require informed confirmation; never conflate with automatic formatting. Resizing existing filesystems needs a separately qualified tool and rollback plan.
- Test disposable image GPT/MBR, existing Windows/Linux/EFI entries, shared ESP, full disk, insufficient space, identity changes, read/write/flush faults and cuts at every publication step. Verify surviving partition hashes, boot paths, installation reboot and recovery. No real disk mutation in automated tests.

### P0-04: Storage and all requested filesystems
- Map actual VFS operations and mount gates in kernel/src/fs, kernel/src/pure/{hkfs2,fat32w,foreignfs,linuxfs}. Produce separate capability matrices for HKFS2, FAT12, FAT16, FAT32, exFAT, NTFS, ext4, Btrfs and XFS: create/open/read/write/append/truncate/rename/delete, directories, Unicode, timestamps, permissions, sparse files, links, space accounting, flush/reboot and recovery.
- Implement each format using a reviewed mature engine or a documented safe port; account for allocation, checksums, journal replay, dirty/hibernated state, metadata consistency, permissions and native OS interoperability. Keep production writes gated until real format-specific fault injection and interoperability pass. Test generated images from original OS tools and independent consistency checkers before and after mutations, including full media, corrupt metadata and every interrupted write/flush boundary. Never operate on physical drives during destructive tests.
- Complete HKFS2 pools, encryption and snapshots through the actual VFS/mount, key management and recovery UI; prove multi-TiB support using sparse images, degraded and rebuild paths, quota ownership, crash recovery and data integrity.

### P0-05: Drivers, network and updates
- Inventory PCI/USB/ACPI hardware; implement safe native baseline and supported virtual e1000/virtio, storage, display and USB drivers with firmware licensing and offline availability. Implement versioned Linux KPI and NT driver compatibility in isolated, capability-scoped environments with IRQ/DMA teardown, IOMMU enforcement and fault containment; prove sample drivers execute, not merely that data structures compile.
- Implement Ethernet, Wi-Fi association/authentication, DNS, IPv4/IPv6, DHCP, routing, TLS, captive portal and offline recovery incrementally. Build a signed driver index binding hardware IDs, ABI, firmware, version, hashes and license; verify signatures and freshness, show publisher, download size, reboot needs and actual progress, require user consent before optional updates, and roll back failed installs. Linux repositories alone are not evidence of compatibility or trust.
- Acceptance: offline first boot on supported virtual NICs; emulated link loss, reconnect, malicious metadata, downgrade and failed install; hardware matrix remains pending until available.

### P0-06: Desktop and preinstalled applications
- Connect installer, file browser, themes, network controls, package and driver center to actual services. Display real phases, files, bytes and percentages only when totals are known, with cancel/retry and explicit errors. Support keyboard navigation and offline use.
- Choose open-source browser and office packages after license and dependency review; build/port the required Linux ABI, graphics, font, audio, sandbox and packaging dependencies. Place tested binaries, assets, fonts, libraries and notices on the live ISO; launch and use browser and office apps in a fresh live QEMU session without download. Keep ISO within budget and measure RAM needs. Placeholders and launchers alone do not satisfy this gate.

### P1-07: Linux/Windows apps, .NET and gaming
- Finish Linux ELF64 dynamic linker/syscalls and ELF32 execution, proc/dev/sys interfaces, Wayland/X11 wire protocol and compositor buffers; validate actual redistributable applications. Implement PE32/PE32+ ABI, loader, syscall, NT object/security, SEH/PEB/TEB and GUI paths with documented compatibility scope and independent fixtures.
- Bring up real CoreCLR and a managed application; use legally reviewed redistributable DirectX alternatives where compatible with project architecture and license obligations, and integrate real Vulkan/graphics drivers, input and audio. Pure state machines are not API/runtime implementations. Test named applications and games including failure cases and record unsupported anticheat/DRM and device constraints.

### P1-08: Performance and release
- Establish reproducible measurement on fixed machines and QEMU: firmware excluded/included boot-to-interactive, p50/p95 launch, RAM, IO throughput and latency, networking, graphics and frame pacing. Profile, prioritize and repeat against identified baseline OS versions and workloads; never claim fastest without comparable measurements. Test regressions, accessibility and old hardware within the support matrix.
- A release requires passing exact-artifact build/boot, storage fault and interoperability, installer preservation, offline live apps, security updates, supported-device qualification and documented recovery. Any broader aspiration remains visible and explicitly unqualified.

## Individual ticket crosswalk

Original criteria and recorded evidence are preserved per ID. Status is not a fresh audit conclusion.

### 001 — NEW-BUILD-01 Resolve non-exhaustive Object match — closed 2026-12-12

- Tracker claim: `complete`; result: `verified_virtual`. This is recorded evidence, not independent verification.

- Dependencies: None; establish exact source hash and last-good preview.

- Recorded source: kernel/src/linux.rs; kernel/src/pure/linux_abi.rs; kernel/src/process.rs; kernel/src/selftest.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib --target-dir target/kernel-regressions -- --test-threads=1; scripts/build-evidence.ps1 -Profile debug; scripts/build-evidence.ps1 -Profile release; test-boot.ps1 -NoBuild; test-userspace.ps1 -NoBuild; test-bios.ps1 -NoBuild

- Recorded notes: kernel/src/linux.rs::object_kind covers all 9 process::Object variants (including Shm and Event); statx AT_EMPTY_PATH masks fd to 32 bits via statx_fd. Pure unit test object_fstat_and_statx_cover_all_variants and QEMU boot test linux::fstat_selftest (HKOS_LINUX_FSTAT_OK) both verify all 9 Object variants plus EBADF/EFAULT.

- **Verification:** Focused `object_fstat_and_statx_cover_all_variants` test passed (1/1); full kernel host library suite passed (421 passed, 0 failed, 2 ignored); production kernel binary built for `x86_64-unknown-none`. Isolated userspace release build, UEFI loader compile, and BIOS compile also passed.

- **Limits:** The focused ABI test covers serialization for all nine kinds; QEMU does not currently exercise Linux `fstat` on native Shm/Event handles. The standard `scripts/build.ps1 -Profile debug` stopped before source compilation because access to `user/target/release/.cargo-lock` was denied. Loader build used the existing project user-binary inputs because the fresh isolated outputs could not be copied into the protected `user/target` path. These limits are recorded; no end-to-end runtime claim is made.

- **Source inspection:** `kernel/src/linux.rs::object_kind` and `fstat_selftest`, `kernel/src/selftest.rs`, and `test-boot.ps1` contain the object mapping, boot self-test invocation, and required success marker. Recorded QEMU results are historical; no build or runtime test was rerun for this audit. Acceptance of exact current artifact remains unverified.

### 002 — X-A

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: None; establish exact source hash and last-good preview.

- Recorded source: STATUS.md; REQUIREMENTS.md; requirements-matrix.json; docs/TICKET_STATUS.json; scripts/source-baseline.py

- Recorded tests: pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/test-dashboard-selftest.ps1; git rev-parse HEAD (26bfd1cb48ebc3974c0f889c0f0f30fb77f8e785); schema validation of docs/TICKET_STATUS.json and requirements-matrix.json (291 active + 8 verification-only)

- Recorded notes: Completed with owner-approved initial Git baseline commit without overwriting user work or editing .gitignore.

- **Implementation and acceptance:** Reconcile `STATUS.md`, `REQUIREMENTS.md`, machine-readable matrix and source; create a reviewed Git baseline without overwriting user work. Map each ID below to code, test, exact revision, owner, result, evidence, dependency and status.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 003 — X-H

- Tracker claim: `complete`; result: `verified_virtual`. This is recorded evidence, not independent verification.

- Dependencies: None; establish exact source hash and last-good preview.

- Recorded source: STATUS.md; REQUIREMENTS.md; requirements-matrix.json; bios/src/main.rs; user/src/bin/m102.rs

- Recorded tests: cargo test --manifest-path bios/Cargo.toml --locked --lib (5 passed); cargo test --manifest-path boot-abi/Cargo.toml --locked (12 passed); cargo test --manifest-path kernel/Cargo.toml --locked --lib linux_abi (15 passed); test-m102.ps1 (build 955a104ff950470c87d64ecd98fd13ca); test-bios.ps1 -NoBuild (bios-q35, bios-pc, bios-data-1, bios-data-2)

- Recorded notes: Contradictions between historical matrix/REQUIREMENTS and STATUS.md resolved with fresh build-matched Windows QEMU evidence; physical BIOS and fresh Linux ELF signal runtime run remain explicitly distinguished.

- **Implementation and acceptance:** Resolve contradictory status records with fresh evidence: the matrix lists BIOS as not implemented while `STATUS.md` reports QEMU BIOS boot; the matrix also describes signals more narrowly than the status report. Record exact build, test environment, date and result for each claim rather than assuming either record is authoritative.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 004 — BUILD-01 Reproducible build

- Tracker claim: `complete`; result: `verified_virtual`. This is recorded evidence, not independent verification.

- Dependencies: None; establish exact source hash and last-good preview.

- Recorded source: scripts/build.ps1; scripts/build-evidence.ps1; scripts/hkos.ps1; .cargo/config.toml; build-iso.ps1; rust-toolchain.toml; .github/workflows

- Recorded tests: scripts/build-evidence.ps1 -Profile debug; scripts/build-evidence.ps1 -Profile release (2x clean)

- **Implementation and acceptance:** Pin toolchain/deps; build BIOS/UEFI on Windows CI; publish hashes and exact source manifest.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 005 — M1-A1

- Tracker claim: `complete`; result: `verified_virtual`. This is recorded evidence, not independent verification.

- Dependencies: None; establish exact source hash and last-good preview.

- Recorded source: scripts/package.ps1; scripts/preview-run.ps1; scripts/preview-integrity.ps1; PREVIEW.md; boot-abi/src/lib.rs

- Recorded tests: scripts/package.ps1; scripts/test-package.ps1; scripts/test-package-transaction.ps1; scripts/preview-status.ps1; boot-abi: cargo test --locked

- **Implementation and acceptance:** Establish a reproducible Windows build, pinned toolchains and existing-source baseline; fix boot-information validation and retain the last known-good preview when a build fails. Package a launchable VM preview with integrity checks, a friendly launcher, README and troubleshooting.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 006 — M1-T1 Persistent Windows test dashboard

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: None; establish exact source hash and last-good preview.

- Recorded source: scripts/test-dashboard.ps1; scripts/dashboard/index.html

- Recorded tests: scripts/test-dashboard-selftest.ps1 -RemoveEvidence

- **Implementation and acceptance:** Provide one user-visible, long-lived window for development runs. Show the current release/milestone and gate, the current build or test, elapsed time, live output and explicit queued/running/passed/failed/skipped states. Show a compact milestone overview that distinguishes implementation status from the outcome of the current run. It must remain open after completion or failure until the user closes it.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 007 — M1-T2 Real output and evidence

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: None; establish exact source hash and last-good preview.

- Recorded source: scripts/test-dashboard.ps1; scripts/dashboard/step.ps1; scripts/dashboard/plan.json

- Recorded tests: scripts/test-dashboard-selftest.ps1 -RemoveEvidence

- **Implementation and acceptance:** Stream actual build, host-test and QEMU/guest-serial messages as they occur, retaining readable scrollback and searchable saved logs. Identify each test, run and source, include its exit status and failure reason, and distinguish unrun/skipped tests from passes. Display only progress derived from real scheduled/completed steps; do not invent elapsed-time estimates or success indicators.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 008 — M1-T3 Viewable HKOS preview

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: None; establish exact source hash and last-good preview.

- Recorded source: scripts/test-dashboard.ps1; scripts/dashboard/qmp.ps1; docs/dashboard-embedded-preview.md

- Recorded tests: scripts/test-dashboard-selftest.ps1 -RemoveEvidence

- **Implementation and acceptance:** Offer a clearly labeled, persistent QEMU preview alongside the dashboard so the user can watch boot and interact with the current OS. Keep its window open for inspection after a successful interactive boot, and offer an explicit close/restart. Automated fault tests may still need separate, short-lived or headless QEMU instances; report their lifecycle and results in the persistent dashboard rather than pretending they ran in the interactive preview.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 009 — M1-T4 Practical run controls

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: None; establish exact source hash and last-good preview.

- Recorded source: scripts/test-dashboard.ps1; scripts/dashboard/index.html

- Recorded tests: scripts/test-dashboard-selftest.ps1 -RemoveEvidence

- **Implementation and acceptance:** Provide start, stop, rerun-failed and open-log controls, plus a clear indication of what is being tested and which VM or disk image is in use. Handle missing dependencies, antivirus or security-tool interference, startup failure, timeout and user cancellation with clear diagnostics; do not disable antivirus or alter its settings. Keep all disk tests confined to designated disposable images.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 010 — M1-T5 Test the dashboard itself

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: None; establish exact source hash and last-good preview.

- Recorded source: scripts/test-dashboard-selftest.ps1; scripts/test-dashboard.ps1

- Recorded tests: scripts/test-dashboard-selftest.ps1 -RemoveEvidence

- **Implementation and acceptance:** Run a successful and a deliberately failed test, a skipped test, a QEMU startup failure and a cancellation; verify live messages, final statuses, persistent windows, scrollback and saved logs match actual process results. Confirm that viewing the preview does not suppress required automated tests and that interactive and unattended testing both remain usable on Windows.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 011 — TEST-01 Regression gate

- Tracker claim: `complete`; result: `verified_virtual`. This is recorded evidence, not independent verification.

- Dependencies: None; establish exact source hash and last-good preview.

- Recorded source: scripts/test.ps1; scripts/release-gate.ps1; scripts/verify-release.ps1; tools/kernel-regressions/src/lib.rs

- Recorded tests: scripts/release-gate.ps1; scripts/verify-release.ps1; tools/kernel-regressions

- **Implementation and acceptance:** Run all applicable tests, capture serial logs; fail release on panic, corruption or regressions.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 012 — X-B

- Tracker claim: `complete`; result: `verified_virtual`. This is recorded evidence, not independent verification.

- Dependencies: None; establish exact source hash and last-good preview.

- Recorded source: scripts/test.ps1; scripts/release-gate.ps1; scripts/verify-release.ps1; HARDWARE-TEST.md; COMPATIBILITY.md

- Recorded tests: scripts/release-gate.ps1; scripts/verify-release.ps1

- **Implementation and acceptance:** Re-run host, QEMU, integration and fault tests on the Windows host; preserve logs, screenshot, checksums and skipped/failed tests. Publish honest hardware/application matrices. Physical tests require backup and explicit approval.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 013 — BOOT-01 BIOS/UEFI, SMP

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lane 1; BootInfo, interrupts and platform contracts.

- Recorded source: src/main.rs; bios/src/main.rs; boot-abi/src/lib.rs; kernel/src/arch/smp.rs

- Recorded tests: test-boot.ps1; test-bios.ps1; test-matrix.ps1

- **Implementation and acceptance:** Repeat 1/2/4/8 CPU tests, low RAM, EFI/BIOS, physical USB.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 014 — BOOT-02 Progress and branding

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lane 1; BootInfo, interrupts and platform contracts.

- Recorded source: kernel/src/ui/boot.rs; kernel/src/pure/boot_progress.rs; kernel/src/pure/boot_log.rs

- Recorded tests: test-boot.ps1; kernel: boot_progress

- **Implementation and acceptance:** Verify actual readiness, no overlapping text, no fake percentages, logs and fallback.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 015 — G01-A

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lane 1; BootInfo, interrupts and platform contracts.

- Recorded source: src/main.rs; bios/src/main.rs; kernel/src/acpi.rs; kernel/src/arch/apic.rs

- Recorded tests: test-boot.ps1; test-bios.ps1; test-matrix.ps1

- **Implementation and acceptance:** Rerun UEFI/BIOS, ACPI, framebuffer, separate kernel/initramfs, CPU detection, timers, APIC, SMP, panic, genuine double fault and memory-protection tests on Windows QEMU; compare logs to the current source and update the matrix. Confirm no physical disk writes.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 016 — G01-B

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lane 1; BootInfo, interrupts and platform contracts.

- Recorded source: kernel/src/pure/pci_res.rs; kernel/src/drivers/pci.rs; kernel/src/pure/msi.rs; kernel/src/aml.rs; kernel/src/acpi.rs

- **Implementation and acceptance:** Finish PCI routing behind bridges, ACPI events, battery/thermal/button handling and hardware-specific fallback; qualify physical machines separately. Preserve safe per-CPU exception stacks and halt/report paths.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 017 — G01-C

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lane 1; BootInfo, interrupts and platform contracts.

- Recorded source: scripts/package.ps1; scripts/test-package.ps1; tools/mkliveusb; HARDWARE-TEST.md; COMPATIBILITY.md

- Recorded tests: scripts/package.ps1; scripts/test-package.ps1; test-live-usb.ps1; test-matrix.ps1

- **Implementation and acceptance:** Ship tested live USB image, boot/recovery checklist and hardware matrix; keep ARM64 and Apple platform bring-up as separately tested ports, not an x86 setting.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 018 — G01-D

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lane 1; BootInfo, interrupts and platform contracts.

- Recorded source: docs/upstream-research.json; DECISIONS.md; rust-toolchain.toml; kernel/Cargo.toml; Cargo.toml

- Recorded tests: cargo test --locked --lib; cargo test --manifest-path boot-abi/Cargo.toml --locked; cargo test --manifest-path bios/Cargo.toml --locked --lib; cargo test --manifest-path kernel/Cargo.toml --locked --lib; test-boot.ps1; test-bios.ps1

- **Implementation and acceptance:** Evaluate/reuse [rust-osdev UEFI](https://github.com/rust-osdev/uefi-rs), [ACPI](https://github.com/rust-osdev/acpi), existing `stable-aml` integration and firmware specifications; pin revisions and test port assumptions.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 019 — G01-E

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lane 1; BootInfo, interrupts and platform contracts.

- Recorded source: boot-abi/src/lib.rs; src/main.rs; src/lib.rs; bios/src/lib.rs; kernel/src/main.rs

- Recorded tests: cargo test --manifest-path boot-abi/Cargo.toml --locked; cargo test --locked --lib; cargo test --manifest-path bios/Cargo.toml --locked --lib; test-bad-boot-info.ps1; test-boot.ps1; test-bios.ps1

- **Implementation and acceptance:** Harden `BootInfo::valid` and descriptor traversal against address-plus-length and framebuffer-size overflow; validate alignment, descriptor extents and actual accessible mapped ranges before dereferencing. Add malformed-map and overflow tests on both loader paths. Evidence: `boot-abi/src/lib.rs`.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 020 — G01-F

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lane 1; BootInfo, interrupts and platform contracts.

- Recorded source: kernel/src/drivers/pci.rs; kernel/src/pure/pci_res.rs; kernel/src/pure/msi.rs; kernel/src/mm/paging.rs; kernel/src/pure/aarch64.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; test-boot.ps1; test-nvme.ps1; test-usb.ps1

- **Implementation and acceptance:** Provide architecture-specific PCI configuration, interrupt and memory-mapping foundations on x86-64, then separately on ARM64; verify BAR handling, PCIe capabilities and device discovery in QEMU and on approved physical machines.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 021 — M1-A10 High priority: creator-branded boot

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lane 1; BootInfo, interrupts and platform contracts.

- Recorded source: kernel/src/ui/boot.rs; kernel/assets/brand.bin; kernel/src/pure/boot_progress.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib boot_progress; scripts/test-package.ps1; test-live-usb.ps1

- **Implementation and acceptance:** When HKOS takes over from the computer's firmware/boot selection, display an original, recognizable HKOS logo with the handwritten-style byline **“by Marco Pascalini”** directly underneath. Keep it legible and proportionate across supported screen sizes, including alongside the floating icons, actual progress bar and live boot terminal. Use original artwork and properly licensed fonts; include an accessible text equivalent and reduced-motion presentation. Verify on the Windows-hosted preview and supported live-USB boot paths. Firmware and third-party boot menus can appear before HKOS and are not assumed to be under HKOS's control.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 022 — M1-A2

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lane 1; BootInfo, interrupts and platform contracts.

- Recorded source: test-live-usb.ps1; test-boot.ps1; test-bios.ps1; scripts/test-package.ps1

- Recorded tests: test-boot.ps1; test-live-usb.ps1; test-usb.ps1; test-nvme.ps1; scripts/test-package.ps1

- **Implementation and acceptance:** Boot the actual HKOS kernel to login/desktop in Windows-hosted QEMU and from an x86-64 UEFI live USB. Validate keyboard, mouse, storage and display on each published profile; run physical tests only on selected machines and report device-specific limitations.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 023 — M1-A3

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lane 1; BootInfo, interrupts and platform contracts.

- Recorded source: kernel/src/ui/boot.rs; kernel/src/pure/boot_progress.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib boot_progress; test-boot.ps1

- **Implementation and acceptance:** Ship a responsive, branded startup screen driven by real subsystem states: inactive icons, initialization, success/warning/failure, reduced motion and details on request. Progress must reflect real stages; never add fake delays or fabricated percentages.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 026 — M1-A8 High priority: readable controls and failures

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lane 1; BootInfo, interrupts and platform contracts.

- Recorded source: kernel/src/ui/boot.rs; kernel/src/pure/boot_progress.rs; kernel/src/pure/boot_log.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib boot_progress; cargo test --manifest-path kernel/Cargo.toml --locked --lib boot_log; test-boot.ps1

- **Implementation and acceptance:** Automatically scroll to the latest messages; allow the user to pause, scroll back, resume live output and toggle a larger detailed view or concise view. Keep the final failure or panic visible and provide a clear way to inspect or save diagnostics. The display must remain responsive if a component fails, and logging must not delay or prevent desktop handoff. Preserve a safe fallback when graphics are unavailable.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 027 — M1-A9 High priority: boot-screen acceptance

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lane 1; BootInfo, interrupts and platform contracts.

- Recorded source: kernel/src/ui/boot.rs; kernel/src/pure/boot_progress.rs; kernel/src/pure/boot_log.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib boot_; test-boot.ps1; test-live-usb.ps1; test-kernel-panic.ps1

- **Implementation and acceptance:** Test actual event ordering and early buffering, scrolling, wrapping, clipping and legibility at low resolutions and 1920×1080; exercise success, warning, failed-device and panic paths, high log volume, concurrent events and reduced-motion mode. Capture a real boot with QEMU and verify the terminal, icons, progress and desktop transition together; repeat on the supported physical display profiles.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 028 — CORE-01 Scheduler and IPC

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–2; validated syscall and allocation contracts.

- Recorded source: kernel/src/sched.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib sched_policy; cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib --target-dir target/kernel-regressions -- --test-threads=1; test-userspace.ps1; test-m102.ps1; test-safety.ps1

- **Implementation and acceptance:** Stress, priority inversion, exit cleanup, concurrent mixed ABI, starvation tests.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 029 — CORE-02 Memory and GC

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–2; validated syscall and allocation contracts.

- Recorded source: kernel/src/mm/vmm.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib buddy; cargo test --manifest-path kernel/Cargo.toml --locked --lib srat; test-userspace.ps1; test-m102.ps1

- **Implementation and acceptance:** OOM rollback, TLB shootdown, memory pressure, ASLR/W^X, NUMA and leak tests.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 030 — CORE-03 Interrupts and ACPI

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–2; validated syscall and allocation contracts.

- Recorded source: docs/patch-065-qualification.md

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib msi; cargo test --manifest-path kernel/Cargo.toml --locked --lib pci_route; cargo test --manifest-path kernel/Cargo.toml --locked --lib power_thermal; cargo test --manifest-path kernel/Cargo.toml --locked --lib pci_res; test-boot.ps1

- **Implementation and acceptance:** IRQ/MSI, bridge routing, SCI, power/thermal/battery, physical tests.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 031 — G02-A

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–2; validated syscall and allocation contracts.

- Recorded notes: Reconciled in Wave 4 from commit 89465ab and requirements-matrix.json lanes02_03_tickets_013_043_qualification.

- **Implementation and acceptance:** Verify kernel/user privilege transitions, ABI versioning, syscall validation, process/thread lifetime, preemption, context/FPU/TLS switching, IPC/capabilities, waits, signals, futexes, cleanup and security boundaries under SMP stress and fuzzing.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 032 — G02-B

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–2; validated syscall and allocation contracts.

- Recorded notes: Reconciled in Wave 4 from commit 89465ab and requirements-matrix.json lanes02_03_tickets_013_043_qualification (virtual verified, physical pending).

- **Implementation and acceptance:** Complete accounting, priority policy and resource quotas; resolve documented NUMA/TLB race limitations and test process failure without kernel compromise.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 033 — G02-C

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–2; validated syscall and allocation contracts.

- Recorded notes: Reconciled in Wave 4 from commit 89465ab and requirements-matrix.json lanes02_03_tickets_013_043_qualification.

- **Implementation and acceptance:** Evaluate [rust-osdev x86_64](https://github.com/rust-osdev/x86_64) and [Rust compiler](https://github.com/rust-lang/rust) components where useful; do not replace the original HKOS kernel with a Linux distribution.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 034 — G02-D

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–2; validated syscall and allocation contracts.

- Recorded source: kernel/src/process.rs; kernel/src/syscall.rs

- **Implementation and acceptance:** Enforce a documented process-control policy before `KILL`: authorize same owner or an explicit capability, protect system services, and test unrelated users, descendants and privileged callers. Evidence: `kernel/src/syscall.rs` and `kernel/src/process.rs`. Current initial processes all inherit uid 1000, so multi-user isolation also requires a real identity/session model.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 036 — G03-A

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–2; validated syscall and allocation contracts.

- Recorded notes: Reconciled in Wave 4 from commit 89465ab and requirements-matrix.json lanes02_03_tickets_013_043_qualification.

- **Implementation and acceptance:** Validate buddy/slab, W^X, demand paging, copy-on-write, page cache, quotas, leak/fragmentation, zero-on-reuse and cross-process isolation under stress.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 037 — G03-B

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–2; validated syscall and allocation contracts.

- Recorded notes: Reconciled in Wave 4 from commit 89465ab and requirements-matrix.json lanes02_03_tickets_013_043_qualification (virtual verified, physical pending).

- **Implementation and acceptance:** Run real QEMU low-memory reclaim/swap/OOM recovery, corruption and process-isolation tests; resolve huge-page and TLB-shootdown restrictions and test physical NUMA before hardware claims.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 038 — G03-C

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–2; validated syscall and allocation contracts.

- Recorded notes: Reconciled in Wave 4 from commit 89465ab and requirements-matrix.json lanes02_03_tickets_013_043_qualification.

- **Implementation and acceptance:** Complete managed generational GC roots, safepoints, write barriers, remembered sets, finalization policy, cycle handling and pause/throughput measurements; native kernel objects retain explicit ownership.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 039 — G03-D

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–2; validated syscall and allocation contracts.

- Recorded notes: Reconciled in Wave 4 from commit 89465ab and requirements-matrix.json lanes02_03_tickets_013_043_qualification.

- **Implementation and acceptance:** Evaluate existing project `gc/` and established language runtime collectors such as [.NET runtime](https://github.com/dotnet/runtime); assess portability and licensing before integration.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 041 — G03-F

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–2; validated syscall and allocation contracts.

- Recorded source: kernel/src/mm/vmm.rs

- **Implementation and acceptance:** Make partial huge-page unmapping failure atomic, or preallocate all required page-table splits before changing VMA metadata. On allocation failure verify all mappings, accounting and TLB state remain consistent. Evidence: `kernel/src/mm/vmm.rs`.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 042 — G03-G

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–2; validated syscall and allocation contracts.

- Recorded notes: Reconciled in Wave 4 from commit 89465ab and requirements-matrix.json lanes02_03_tickets_013_043_qualification (virtual verified, physical pending).

- **Implementation and acceptance:** Provide pinned, page-aligned DMA allocations, physical/IO virtual mappings, cache coherency and mapping lifetime tracking; test boundary conditions, memory pressure and cleanup on device failure.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 043 — M1-B1

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–2; validated syscall and allocation contracts.

- Recorded notes: Reconciled in Wave 4 from commit 89465ab and requirements-matrix.json lanes02_03_tickets_013_043_qualification.

- **Implementation and acceptance:** Complete the process, memory, GC, scheduling and storage capabilities needed by M1; address the outstanding authorization, mapped-file writeback, commit recovery, quota and TCP defects in the gate register. Add fault-injection and cross-process isolation tests.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 047 — FS-01 HKFS2 (1.0 P0)

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–3; block flush, ownership and recovery contracts.

- Recorded source: fs/persist.rs; pure/hkfs2.rs

- **Implementation and acceptance:** Full VFS semantics, fsck, power-cut matrix, ownership, disk-full, mount recovery.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 048 — NEW-STOR-01 Storage-backed transfers

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–3; block flush, ownership and recovery contracts.

- **Implementation and acceptance:** Extend fs::copy_tree_as and persist/VFS interfaces; stream bounded chunks into destination-backed temporary inode, flush and verify before publication; preserve source on failure. Test files larger than RAM, full disk, quota, cancellation, disconnect, reboot and SHA-256 equality.

- Audit status (2027-01-01): Partial. Persistent single-file and directory copies now reserve quota, stream clean lazy HKFS2 sources blockwise into a root-protected temporary tree, verify staged data, and publish with a journaled rename; single-file overwrite is atomic, no-replace collisions are refused, and mount recovery removes abandoned stage trees. The 26-test kernel-regression suite covers overwrite/no-replace, a >5 MiB double-indirect tree copy, cancellation, remount, injected data/publication failures, every copy flush boundary with pre- and post-durability error reports followed by simulated power loss, a genuinely full mock HKFS2 volume, a partial-commit device write failure, and a source read failure after partial staging with quota/source/publication checks. Physical >RAM, physical device disconnect/power-cut, and reference-OS SHA-256 interoperability acceptance remain open; a device error after a durable commit marker can still make the caller-visible outcome ambiguous.

### 049 — NEW-STOR-02 Extended HKFS2

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–3; block flush, ownership and recovery contracts.

- **Implementation and acceptance:** Retain legacy HKFS2 and extended revision under one filesystem; finish mounted read/write, allocation, extent trees, alternate headers, recovery and reclamation. Test sparse 4/8/12/16 TB images and offsets above 128 GiB, corruption and power cuts. Do not auto-migrate.

- Audit status (2027-01-01): Partial. In addition to sparse multi-TB/high-offset and single-device COW tests, revision-2 has an experimental strict two-member COW transport. It maintains per-member headers, uses an opt-in pool-UUID tree identity while retaining the legacy member-UUID encoding, requires both copies for reads/writes/flushes, and has fault injection at each member write/flush boundary. A feature-gated ownership root/page codec and bounded tree builder support leaves and internal nodes; generation recovery/publication audits require exact owned/free coverage and metadata ownership for every allocation/ownership tree page. A bounded metadata-only rebuild atomically replaces both index roots without changing file data or owner assignments, with multi-level tree coverage and simulated power-loss injection across page writes and publication boundaries. Bounded physical-block owner lookup is available for validated paths. Read-only inspection checks both generations, reports the selected generation and free space/degraded fallback, propagates I/O errors, and is integrated into primary persistence status and secondary-volume Disk Manager labels/space; a GPT-image regression verifies healthy and degraded fallback states remain read-only and unmounted. HKFS2 revision-2 tests **27 passed**, kernel regressions **29 passed**, and the complete freestanding kernel check passed. Filesystem namespace/data-tree semantics, general mutations, production mount/format UI actions, physical-device durability, and physical power-cut/interoperability qualification remain unimplemented.

### 050 — FS-10 Disk management (1.0 P0)

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–3; block flush, ownership and recovery contracts.

- Recorded source: I; P; E

- **Implementation and acceptance:** Partition UI, capacities, safe format/mount/eject, explicit destructive confirmation.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 051 — FS-11 Persistence (1.0 P0)

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–3; block flush, ownership and recovery contracts.

- Recorded source: persist.rs

- **Implementation and acceptance:** Transactional system/package persistence; reboot verifies binaries and status together.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 052 — G04-A

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–3; block flush, ownership and recovery contracts.

- **Implementation and acceptance:** Complete and fuzz block layer, partitioning, HKFS2 journaling/COW, mount/unmount, permissions, quotas, snapshots, indexing, trash, recovery, power-cut and backup workflows on disposable images.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 053 — G04-C

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–3; block flush, ownership and recovery contracts.

- **Implementation and acceptance:** Implement USB storage and VirtIO block, device removal safety and foreign-filesystem fallback; qualify Btrfs/XFS capabilities separately.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 054 — M1-B5

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–3; block flush, ownership and recovery contracts.

- **Implementation and acceptance:** Support safe persistence, browsing and copying of user files; foreign volumes remain read-only until their writes meet existing recovery, interoperability and power-failure gates. Provide backup/restore and clear storage status.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 055 — VB-04 Disk

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–3; block flush, ownership and recovery contracts.

- Recorded source: disk_safety.rs; fs/persist.rs

- **Implementation and acceptance:** Show 2 GiB blank SATA disk, explicit safe provisioning; never autoformat unknown media.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 056 — G06-D

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–3; entropy and packet validation before network exposure.

- Recorded source: kernel/src/pure/net.rs; kernel/src/tcp.rs

- **Implementation and acceptance:** Validate every TCP option's full extent against the TCP header before reading it; reject a zero MSS and guarantee output loops make progress. Add checksum-valid malformed option and zero-MSS regression cases and fuzz network input. A truncated MSS option can currently index beyond the packet and panic; a zero MSS can make the transmit loop repeatedly generate empty segments while holding the connection lock. Evidence: `kernel/src/pure/net.rs`, `kernel/src/tcp.rs`.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 057 — G06-E

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–3; entropy and packet validation before network exposure.

- Recorded source: kernel/src/tcp.rs

- **Implementation and acceptance:** Validate reset sequence numbers and handshake state, implement proper zero-window behavior, and use unpredictable initial sequence numbers and collision-safe ephemeral ports; test forged resets, window reopening, sequence wrap and retransmission. Evidence: `kernel/src/tcp.rs`.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 058 — G07-D

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–3; entropy and packet validation before network exposure.

- Recorded source: kernel/src/random.rs; kernel/src/syscall.rs

- **Implementation and acceptance:** Define fail-closed entropy semantics for user-facing random bytes and secrets. Test hardware-source failure, reseeding failure, initialization and repeated boots; avoid treating deterministic timing alone as proven cryptographic entropy. Evidence: `kernel/src/random.rs`, `kernel/src/syscall.rs`.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 059 — CORE-04 Security

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–3; entropy and packet validation before network exposure.

- Recorded source: SECURITY.md; audit.rs; process.rs; pure/authorization.rs

- **Implementation and acceptance:** Threat model, syscall fuzzing, cross-user access, privilege boundaries, secure RNG.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 060 — CORE-05 Account isolation

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–3; entropy and packet validation before network exposure.

- Recorded source: STATUS.md; pure/login.rs; ui/login.rs

- **Implementation and acceptance:** Per-user desktop paths, persisted ownership, password policy and multi-user reboot tests.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 061 — G07-A

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–3; entropy and packet validation before network exposure.

- **Implementation and acceptance:** Implement secure boot chain, signed updates/rollback prevention, TPM and recovery, capability permissions, least privilege, sandbox, audit, ASLR/NX/W^X and safe entropy failure.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 062 — G07-C

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–3; entropy and packet validation before network exposure.

- **Implementation and acceptance:** Evaluate existing RustCrypto dependencies and [RustCrypto](https://github.com/RustCrypto), [rustls](https://github.com/rustls/rustls), and [TUF](https://github.com/theupdateframework/specification); verify feature flags, licenses and trusted upstream releases.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 063 — M1-B2

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 1–3; entropy and packet validation before network exposure.

- **Implementation and acceptance:** Provide working local accounts/login, user data ownership, permissions, trustworthy random generation, process isolation, protected services and a clear security model. Include audited crypto and signed updates. Offer full-disk encryption in M1 only when recovery and integrity behavior are implemented and tested; clearly report its availability.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 064 — DRV-02 Virtual graphics

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 2–3; safe DMA, IRQ and block interfaces.

- Recorded source: display.rs; virtio_gpu.rs

- Recorded notes: Wave 2 Lane 06 (8fc2155): DriverBroker (kmod:: 3/3), DisplayAdapterInfo/VMware+VBox/1920x1080/multi-monitor (gpu:: 4/4), bounded DamageList (damage:: 3/3), AudioMixer (sound:: 2/2); QEMU boot/userspace/live-usb PASS. Blocker: VirtualBox/physical GPU, audio, IOMMU, MSI-X, hotplug, and vendor hardware qualification.

- **Implementation and acceptance:** VBox/VMSVGA, VMware, VirtIO acceleration, resize, cursor, multi-monitor.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 065 — DRV-03 Storage controllers

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 2–3; safe DMA, IRQ and block interfaces.

- Recorded source: ahci.rs; block.rs; nvme.rs; xhci.rs

- Recorded notes: Wave 2 Lane 06 (8fc2155): DriverBroker (kmod:: 3/3), DisplayAdapterInfo/VMware+VBox/1920x1080/multi-monitor (gpu:: 4/4), bounded DamageList (damage:: 3/3), AudioMixer (sound:: 2/2); QEMU boot/userspace/live-usb PASS. Blocker: VirtualBox/physical GPU, audio, IOMMU, MSI-X, hotplug, and vendor hardware qualification.

- **Implementation and acceptance:** AHCI/NVMe/IDE, 4Kn, queueing, TRIM, removable media, fault recovery.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 066 — DRV-04 Audio

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 2–3; safe DMA, IRQ and block interfaces.

- Recorded source: I; P; E

- Recorded notes: Wave 2 Lane 06 (8fc2155): DriverBroker (kmod:: 3/3), DisplayAdapterInfo/VMware+VBox/1920x1080/multi-monitor (gpu:: 4/4), bounded DamageList (damage:: 3/3), AudioMixer (sound:: 2/2); QEMU boot/userspace/live-usb PASS. Blocker: VirtualBox/physical GPU, audio, IOMMU, MSI-X, hotplug, and vendor hardware qualification.

- **Implementation and acceptance:** HDA/AC97/USB/HDMI, PCM mixer, capture, per-app volume, latency tests.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 067 — DRV-06 Device Manager

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 2–3; safe DMA, IRQ and block interfaces.

- Recorded source: I; P; E

- Recorded notes: Wave 2 Lane 06 (8fc2155): DriverBroker (kmod:: 3/3), DisplayAdapterInfo/VMware+VBox/1920x1080/multi-monitor (gpu:: 4/4), bounded DamageList (damage:: 3/3), AudioMixer (sound:: 2/2); QEMU boot/userspace/live-usb PASS. Blocker: VirtualBox/physical GPU, audio, IOMMU, MSI-X, hotplug, and vendor hardware qualification.

- **Implementation and acceptance:** Actual driver binding, errors, safe enable/disable, update and rollback.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 068 — G05-A

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 2–3; safe DMA, IRQ and block interfaces.

- Recorded notes: Wave 2 Lane 06 (8fc2155): DriverBroker (kmod:: 3/3), DisplayAdapterInfo/VMware+VBox/1920x1080/multi-monitor (gpu:: 4/4), bounded DamageList (damage:: 3/3), AudioMixer (sound:: 2/2); QEMU boot/userspace/live-usb PASS. Blocker: VirtualBox/physical GPU, audio, IOMMU, MSI-X, hotplug, and vendor hardware qualification.

- **Implementation and acceptance:** Build a driver broker and native ABI with per-device matching, resource arbitration, IOMMU/DMA isolation, interrupt routing, hotplug, power, signing, crash recovery and rollback. Allow native, Linux-ported and Windows-compatible drivers on different devices concurrently; never bind conflicting drivers to one device without a defined filter/share model.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 069 — G05-B

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 2–3; safe DMA, IRQ and block interfaces.

- Recorded notes: Wave 2 Lane 06 (8fc2155): DriverBroker (kmod:: 3/3), DisplayAdapterInfo/VMware+VBox/1920x1080/multi-monitor (gpu:: 4/4), bounded DamageList (damage:: 3/3), AudioMixer (sound:: 2/2); QEMU boot/userspace/live-usb PASS. Blocker: VirtualBox/physical GPU, audio, IOMMU, MSI-X, hotplug, and vendor hardware qualification.

- **Implementation and acceptance:** Port Linux drivers individually or develop version-specific shims; assess Windows WDM/KMDF/UMDF compatibility separately. Test actual device/version/architecture combinations and licensing. Arbitrary binary drivers cannot be assumed portable; preserve safe fallback and explicit unsupported status.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 070 — G05-C

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 2–3; safe DMA, IRQ and block interfaces.

- Recorded notes: Wave 2 Lane 06 (8fc2155): DriverBroker (kmod:: 3/3), DisplayAdapterInfo/VMware+VBox/1920x1080/multi-monitor (gpu:: 4/4), bounded DamageList (damage:: 3/3), AudioMixer (sound:: 2/2); QEMU boot/userspace/live-usb PASS. Blocker: VirtualBox/physical GPU, audio, IOMMU, MSI-X, hotplug, and vendor hardware qualification.

- **Implementation and acceptance:** Complete PCIe, USB hubs/storage, VirtIO devices, GPU/audio/input/network, Wi-Fi, Bluetooth, printers, cameras and power across a published device matrix. Test fault isolation, DMA and physical hardware.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 071 — G05-D

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 2–3; safe DMA, IRQ and block interfaces.

- Recorded notes: Wave 2 Lane 06 (8fc2155): DriverBroker (kmod:: 3/3), DisplayAdapterInfo/VMware+VBox/1920x1080/multi-monitor (gpu:: 4/4), bounded DamageList (damage:: 3/3), AudioMixer (sound:: 2/2); QEMU boot/userspace/live-usb PASS. Blocker: VirtualBox/physical GPU, audio, IOMMU, MSI-X, hotplug, and vendor hardware qualification.

- **Implementation and acceptance:** For NVIDIA CUDA assess [NVIDIA open GPU kernel modules](https://github.com/NVIDIA/open-gpu-kernel-modules), required matching firmware/user-space components and vendor terms; a Linux module alone is insufficient on HKOS. Independently validate CUDA runtime/toolkit redistribution, GPU/architecture support and actual compute tests. Assess AMD/Intel GPU stacks and appropriate vendor APIs with equivalent rigor.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 072 — G05-E

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 2–3; safe DMA, IRQ and block interfaces.

- Recorded notes: Wave 2 Lane 06 (8fc2155): DriverBroker (kmod:: 3/3), DisplayAdapterInfo/VMware+VBox/1920x1080/multi-monitor (gpu:: 4/4), bounded DamageList (damage:: 3/3), AudioMixer (sound:: 2/2); QEMU boot/userspace/live-usb PASS. Blocker: VirtualBox/physical GPU, audio, IOMMU, MSI-X, hotplug, and vendor hardware qualification.

- **Implementation and acceptance:** Implement separate driver domains with a broker arbitrating a single device owner, DMA mappings and interrupts. Build Linux source-driver adapters against a pinned kernel API subset and a separately versioned NT driver environment; use test devices before GPU/storage. Concurrent families means different devices can run simultaneously, not that two drivers can freely control the same hardware. Windows driver signing, kernel ABI differences, proprietary firmware and vendor redistribution may prevent some drivers from working.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 073 — G05-F

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 2–3; safe DMA, IRQ and block interfaces.

- Recorded source: kernel/src/pure/gpu.rs

- Recorded notes: Wave 2 Lane 06 (8fc2155): DriverBroker (kmod:: 3/3), DisplayAdapterInfo/VMware+VBox/1920x1080/multi-monitor (gpu:: 4/4), bounded DamageList (damage:: 3/3), AudioMixer (sound:: 2/2); QEMU boot/userspace/live-usb PASS. Blocker: VirtualBox/physical GPU, audio, IOMMU, MSI-X, hotplug, and vendor hardware qualification.

- **Implementation and acceptance:** Inventory NVIDIA, AMD, Intel and virtual display PCI functions, subsystem IDs and topology; report detected versus driver-bound versus accelerated separately. Initial vendor identification is present in `kernel/src/pure/gpu.rs`; subsystem identity, topology, hardware verification and driver binding remain open.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 074 — G05-G

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 2–3; safe DMA, IRQ and block interfaces.

- Recorded notes: Wave 2 Lane 06 (8fc2155): DriverBroker (kmod:: 3/3), DisplayAdapterInfo/VMware+VBox/1920x1080/multi-monitor (gpu:: 4/4), bounded DamageList (damage:: 3/3), AudioMixer (sound:: 2/2); QEMU boot/userspace/live-usb PASS. Blocker: VirtualBox/physical GPU, audio, IOMMU, MSI-X, hotplug, and vendor hardware qualification.

- **Implementation and acceptance:** Implement device ownership, PCI BAR reservation, safe MMIO, bus mastering controls, MSI/MSI-X routing, interrupt synchronization, hotplug and reset. Verify competing drivers cannot bind the same function and resources unwind after failed probe.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 075 — G05-H

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 2–3; safe DMA, IRQ and block interfaces.

- Recorded notes: Wave 2 Lane 06 (8fc2155): DriverBroker (kmod:: 3/3), DisplayAdapterInfo/VMware+VBox/1920x1080/multi-monitor (gpu:: 4/4), bounded DamageList (damage:: 3/3), AudioMixer (sound:: 2/2); QEMU boot/userspace/live-usb PASS. Blocker: VirtualBox/physical GPU, audio, IOMMU, MSI-X, hotplug, and vendor hardware qualification.

- **Implementation and acceptance:** Implement and verify IOMMU DMA isolation (Intel VT-d, AMD-Vi and separately ARM SMMU as applicable), device groups and interrupt remapping. With unavailable isolation, apply an explicit restricted fallback policy; do not silently claim isolation.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 076 — G05-J

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 2–3; safe DMA, IRQ and block interfaces.

- Recorded notes: Wave 2 Lane 06 (8fc2155): DriverBroker (kmod:: 3/3), DisplayAdapterInfo/VMware+VBox/1920x1080/multi-monitor (gpu:: 4/4), bounded DamageList (damage:: 3/3), AudioMixer (sound:: 2/2); QEMU boot/userspace/live-usb PASS. Blocker: VirtualBox/physical GPU, audio, IOMMU, MSI-X, hotplug, and vendor hardware qualification.

- **Implementation and acceptance:** Implement and test the selected Linux-compatible primitives in dependency order: object/lifetime management, allocation, synchronization and wait queues, workqueues/timers, PCI, interrupt handling, DMA/IOMMU and character-device/user-memory interfaces. Validate each against small representative drivers before attaching the GPU driver; do not assert general Linux module binary compatibility.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 077 — G05-M

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 2–3; safe DMA, IRQ and block interfaces.

- Recorded notes: Wave 2 Lane 06 (8fc2155): DriverBroker (kmod:: 3/3), DisplayAdapterInfo/VMware+VBox/1920x1080/multi-monitor (gpu:: 4/4), bounded DamageList (damage:: 3/3), AudioMixer (sound:: 2/2); QEMU boot/userspace/live-usb PASS. Blocker: VirtualBox/physical GPU, audio, IOMMU, MSI-X, hotplug, and vendor hardware qualification.

- **Implementation and acceptance:** If existing Linux kernel code cannot be reused or ported appropriately, implement HKOS-owned Linux kernel API compatibility for selected, versioned source drivers. Cover device and driver lifecycle, memory allocation, synchronization, workqueues, timers, PCI, interrupts, DMA/IOMMU, firmware, user-copy and error semantics. Validate each interface with differential tests and real selected drivers; fail unsupported calls explicitly.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 078 — M1-C4

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 2–3; safe DMA, IRQ and block interfaces.

- Recorded notes: Wave 2 Lane 06 (8fc2155): DriverBroker (kmod:: 3/3), DisplayAdapterInfo/VMware+VBox/1920x1080/multi-monitor (gpu:: 4/4), bounded DamageList (damage:: 3/3), AudioMixer (sound:: 2/2); QEMU boot/userspace/live-usb PASS. Blocker: VirtualBox/physical GPU, audio, IOMMU, MSI-X, hotplug, and vendor hardware qualification.

- **Implementation and acceptance:** Implement working multiple monitors, resolution changes, scaling and moving windows between displays on the published supported display configurations. Exercise at least two virtual displays and a separately qualified physical setup; use 1920×1080 as the preferred live default when the display supports it, with a safe auto-detected fallback.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 079 — UI-05 Display and accessibility

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 2–3; safe DMA, IRQ and block interfaces.

- Recorded source: drivers/display.rs; pure/typography.rs; ui/fb.rs

- Recorded notes: Wave 2 Lane 06 (8fc2155): DriverBroker (kmod:: 3/3), DisplayAdapterInfo/VMware+VBox/1920x1080/multi-monitor (gpu:: 4/4), bounded DamageList (damage:: 3/3), AudioMixer (sound:: 2/2); QEMU boot/userspace/live-usb PASS. Blocker: VirtualBox/physical GPU, audio, IOMMU, MSI-X, hotplug, and vendor hardware qualification.

- **Implementation and acceptance:** DPI, multi-monitor, keyboard access, screen reader, localization, screenshot tools.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 080 — VB-01 Graphics

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 2–3; safe DMA, IRQ and block interfaces.

- Recorded source: drivers/display.rs

- Recorded notes: Wave 2 Lane 06 (8fc2155): DriverBroker (kmod:: 3/3), DisplayAdapterInfo/VMware+VBox/1920x1080/multi-monitor (gpu:: 4/4), bounded DamageList (damage:: 3/3), AudioMixer (sound:: 2/2); QEMU boot/userspace/live-usb PASS. Blocker: VirtualBox/physical GPU, audio, IOMMU, MSI-X, hotplug, and vendor hardware qualification.

- **Implementation and acceptance:** Safe PCI VRAM mapping, mode readback/rollback, VBoxSVGA/VBoxVGA and VMSVGA; resize and 1024×768 tests.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 081 — VB-03 Audio

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 2–3; safe DMA, IRQ and block interfaces.

- Recorded source: ui/sound.rs

- Recorded notes: Wave 2 Lane 06 (8fc2155): DriverBroker (kmod:: 3/3), DisplayAdapterInfo/VMware+VBox/1920x1080/multi-monitor (gpu:: 4/4), bounded DamageList (damage:: 3/3), AudioMixer (sound:: 2/2); QEMU boot/userspace/live-usb PASS. Blocker: VirtualBox/physical GPU, audio, IOMMU, MSI-X, hotplug, and vendor hardware qualification.

- **Implementation and acceptance:** AC97/HDA PCM playback/capture, volume/mute; truthful tray.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 082 — VB-05 USB

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 2–3; safe DMA, IRQ and block interfaces.

- Recorded source: drivers/xhci.rs

- Recorded notes: Wave 2 Lane 06 (8fc2155): DriverBroker (kmod:: 3/3), DisplayAdapterInfo/VMware+VBox/1920x1080/multi-monitor (gpu:: 4/4), bounded DamageList (damage:: 3/3), AudioMixer (sound:: 2/2); QEMU boot/userspace/live-usb PASS. Blocker: VirtualBox/physical GPU, audio, IOMMU, MSI-X, hotplug, and vendor hardware qualification.

- **Implementation and acceptance:** Implement OHCI/EHCI/UHCI, enumerate HID/storage, safe eject and hotplug.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 083 — CORE-07 Updates

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–6; durable storage and signature verification.

- Recorded source: pure/update.rs; updater.rs

- Recorded notes: Wave 2 Lane 07 (8fc2155): update key rotation + A/B Slots lifecycle (update:: 4/4), installer confirmation_phrase empty-serial fallback (installer:: 14/14), LiveEspMissing KB fix (installer_ui:: 4/4), power refusal/syscall checks (power:: 5/5), cross-platform tools/hkinstall (3/3 bin tests on Windows), mkliveusb 3/3, mkiso 8/8, QEMU live-usb PASS. Blocker: Linux mkfs.fat/mtools for fat32w integration test and physical-hardware installer/update/ACPI qualification.

- **Implementation and acceptance:** Verify boot-slot selection, rollback, anti-downgrade, signed key rotation and UI progress.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 084 — CORE-08 Installer

- **Source audit findings:** AUD-001, AUD-002, AUD-008, AUD-009, AUD-019, AUD-022 above; treat these as additional acceptance blockers and implement the listed fixes.

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–6; durable storage and signature verification.

- Recorded source: fs/persist.rs

- Recorded notes: Wave 2 Lane 07 (8fc2155): update key rotation + A/B Slots lifecycle (update:: 4/4), installer confirmation_phrase empty-serial fallback (installer:: 14/14), LiveEspMissing KB fix (installer_ui:: 4/4), power refusal/syscall checks (power:: 5/5), cross-platform tools/hkinstall (3/3 bin tests on Windows), mkliveusb 3/3, mkiso 8/8, QEMU live-usb PASS. Blocker: Linux mkfs.fat/mtools for fat32w integration test and physical-hardware installer/update/ACPI qualification.

- **Implementation and acceptance:** Live USB, dual boot, shared ESP, explicit consent, preserve existing partitions, recovery.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 085 — G11-A

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–6; durable storage and signature verification.

- Recorded notes: Wave 2 Lane 07 (8fc2155): update key rotation + A/B Slots lifecycle (update:: 4/4), installer confirmation_phrase empty-serial fallback (installer:: 14/14), LiveEspMissing KB fix (installer_ui:: 4/4), power refusal/syscall checks (power:: 5/5), cross-platform tools/hkinstall (3/3 bin tests on Windows), mkliveusb 3/3, mkiso 8/8, QEMU live-usb PASS. Blocker: Linux mkfs.fat/mtools for fat32w integration test and physical-hardware installer/update/ACPI qualification.

- **Implementation and acceptance:** Create simple bootable USB creator, live offline desktop and installer, persistent live option, hardware preflight, safe target selection with serial/capacity/system-disk protection, backup warnings and explicit destructive confirmation.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 086 — G11-B

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–6; durable storage and signature verification.

- Recorded notes: Wave 2 Lane 07 (8fc2155): update key rotation + A/B Slots lifecycle (update:: 4/4), installer confirmation_phrase empty-serial fallback (installer:: 14/14), LiveEspMissing KB fix (installer_ui:: 4/4), power refusal/syscall checks (power:: 5/5), cross-platform tools/hkinstall (3/3 bin tests on Windows), mkliveusb 3/3, mkiso 8/8, QEMU live-usb PASS. Blocker: Linux mkfs.fat/mtools for fat32w integration test and physical-hardware installer/update/ACPI qualification.

- **Implementation and acceptance:** Implement partition previews, dual boot, encrypted installation, recovery media, updates/rollback and accessibility; test clean and existing-OS disk images, interrupted installs and signature rejection before hardware use.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 087 — G11-C

- Tracker claim: `complete`; result: `complete`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–6; durable storage and signature verification.

- Recorded notes: Wave 2 (8fc2155): Evaluated Calamares (GPLv3+, C++/Qt/KPMcore/Linux) and Ventoy (GPLv3, GRUB2 ISO chainloader) in docs/upstream-research.json; neither natively supports HKOS BootInfo v2 / HKFS2. Retained native Rust installer and use as UX references only.

- **Implementation and acceptance:** Evaluate [Calamares](https://github.com/calamares/calamares) and [Ventoy](https://github.com/ventoy/Ventoy) as references/possible ports, with dependency, GPL and boot-chain review; neither automatically supports HKOS.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 088 — M1-A4

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–6; durable storage and signature verification.

- Recorded notes: Wave 2 Lane 07 (8fc2155): update key rotation + A/B Slots lifecycle (update:: 4/4), installer confirmation_phrase empty-serial fallback (installer:: 14/14), LiveEspMissing KB fix (installer_ui:: 4/4), power refusal/syscall checks (power:: 5/5), cross-platform tools/hkinstall (3/3 bin tests on Windows), mkliveusb 3/3, mkiso 8/8, QEMU live-usb PASS. Blocker: Linux mkfs.fat/mtools for fat32w integration test and physical-hardware installer/update/ACPI qualification.

- **Implementation and acceptance:** Provide a beginner-friendly installer with live trial, device identity and capacity, a suggested partition layout, advanced edits, validation, an explicit final destructive confirmation, and a recovery path. First test on disposable disk images and interruption cases. Reuse an existing installer or partitioning component if its port and license are suitable.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 090 — NEW-EXP-01 Multi-selection and batch copy

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded source: kernel/src/ui/desktop.rs

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Extend kernel/src/ui/desktop.rs existing file_clipboard, desktop_selected, file_drag and transfer worker; implement Ctrl+A, Ctrl/Shift-click, marquee, keyboard focus, multi-item clipboard and drag. Queue batches without dropping items; report partial failure and preserve permissions. Test Explorer, desktop, folder and drive targets, session lock and small resolution.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 091 — NEW-EXP-02 Cut, conflict resolution and undo

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Use existing transfer worker; same-volume atomic rename when supported; cross-volume copy, durable flush, hash verification then source removal. Replace/skip/keep both/apply all, cancel, undo only if safe, target highlighting. Never delete source after partial copy; test conflict, disconnect and crash.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 092 — G09-A

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Deliver a visually distinctive, polished, responsive desktop: compositor, fonts, input, window management, animations, themes, wallpaper, screensavers, original sounds and effects; software fallback and automatically reduced effects for low-end hardware. Test usability, not just screenshots.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 093 — G09-B

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Implement multi-monitor/mixed-DPI, snap, virtual desktops, live previews, drag between monitors, color, accessibility, keyboard/assistive input and localization; test screen reader and old/new hardware profiles.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 094 — G09-E

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Bring up the graphics path and display modesetting, buffer management and synchronization, then Vulkan/OpenGL on the selected GPU. Verify presentation, multiple displays, suspend/resume, device reset and software fallback. Evaluate [Mesa/Nouveau](https://docs.mesa3d.org/drivers/nouveau.html) separately from NVIDIA's driver and never bind both to the same device simultaneously.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 095 — G10-A

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Finish Start/search/taskbar/tray, desktop icons, context menus, notifications/calendar, settings, clipboard, drag/drop, virtual workspaces and familiar shortcuts with original assets and accessible design.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 096 — G10-B

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Complete graphical file manager, previews, thumbnails, associations, archives, storage usage, safe Windows/Linux volumes, network shares, trash, file transfer and search; test permissions, accessibility, localization and recovery.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 097 — G10-C

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Implement creator credit, opt-in browser channel links and donation pathways per X-E; no misleading default application or paid service.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 098 — G10-D

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Evaluate [libarchive](https://github.com/libarchive/libarchive), [AppStream](https://github.com/ximion/appstream) and accessibility components; port only after API, privilege and license review.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 099 — M1-C1

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Deliver an original, cohesive HKOS visual identity: custom colors and artwork, beautiful icons, lighter high-contrast palettes, modern shiny bars with restrained shadows, high-quality typography, wallpapers, themes and consistent sounds. Maintain accessible contrast, reduced motion and a fast fallback for low-end systems. Follow the earlier Windows XP-inspired familiarity without copying proprietary assets.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 100 — M1-C10

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Separate desktop/session services, launcher, taskbar, file manager, settings, notification service, window manager and compositor from the kernel where practical. Migrate the existing in-kernel desktop incrementally without discarding working boot paths. Define versioned IPC for surface creation, damage, input, window metadata, notifications, settings and accessibility. Use authenticated caller identity, capability-scoped handles, bounded queues and validated dimensions/strides. The compositor owns presentation and focus; clients cannot read other surfaces or inject input without explicit authorization. Use a retained scene graph or equivalent, clipping, occlusion, dirty-region rendering, buffer lifecycle and synchronization, with a reliable software framebuffer backend. Supervise shell services, preserve app processes when the shell restarts, recover window metadata and settings atomically, and offer safe-mode recovery after repeated crashes. Keep a single source of truth for theme and session configuration. Document APIs, threading, ownership, failure modes and dependency order.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 101 — M1-C11

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Place My Computer, My Documents and My Network vertically at the top-left; place Recycle Bin at the bottom-right above the taskbar by default (this refines the existing C3 ordering, not its required entries). Other shortcuts occupy remaining grid cells. Support single selection, multi-selection, rubber-band selection, keyboard traversal, rename, drag/drop, snap-to-grid, automatic arrangement, sorting, icon size and label visibility. Persist positions per user and display; recover off-screen icons after monitor removal. Desktop context menu exposes view, sort, refresh, new folder/shortcut, paste, wallpaper, themes, display settings, extend/duplicate and widgets. Desktop may show files and folders, not only launchers. Support Show Desktop and restore previous windows. My Network reports real connectivity, interfaces and supported shares rather than stale implementation messages. Widgets are optional and removable: clock, calendar, notes, CPU/GPU/RAM/storage monitor and weather only with a real opt-in data source. No advertisements or mandatory news feeds.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 102 — M1-C12

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Default to a two-column launcher: favorites/recent applications and All Applications on the left; Computer, Documents, Downloads, Network, Settings and Help on the right; account, lock and power actions at the bottom. Include categorized application tree, pinned apps, recent documents with privacy controls, drag-to-pin/reorder, keyboard navigation and optional grid/dock layouts. Search apps, files, settings, actions and supported metadata from one field; rank exact matches first, then prefixes and relevant results, support synonyms and typo tolerance. Show result type, path and source; open, reveal or invoke a supported action. Local search must work offline and enforce caller permissions at indexing and query time. Allow indexing exclusions, pause, rebuild and deletion of history. Search commands must not execute destructive operations without explicit confirmation. Launcher opens from keyboard or click, closes on Escape or outside click, and restores focus correctly. Optional live tiles use actual application data, never simulated status.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 103 — M1-C13

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Provide a bottom taskbar by default with Start, pinned/running apps, active indicators, tray and clock. Support top/bottom/left/right placement, left/center alignment, size, labels, grouping, ungrouped windows, drag reorder, auto-hide, floating or edge-attached styles and optional dock magnification. Distinguish pinned, running, active, minimized and attention states without relying on color alone. Hover previews show actual live window content where permitted; offer Peek, close and switch actions, grouped previews and privacy masking. Jump Lists expose recent files and registered app actions. Show genuine progress for transfers/downloads and meaningful unread badges. Tray supports overflow, network, volume, battery, removable devices, security and updates using actual service state. Clock opens calendar; quick settings provide supported toggles. Per-monitor taskbars can show local windows or all windows. Avoid stealing focus when notifications or background apps appear.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 104 — M1-C14

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Support move, resize from all edges/corners, minimize, maximize, restore, close, fullscreen, always-on-top, keyboard window menu, Alt+Tab, Show Desktop and focus policies. Keep windows reachable after display changes; remember geometry with scale-aware clamping. Provide edge snapping, maximize-button layout chooser, two/three-column and quadrant layouts, main-plus-sidebar, custom tiling zones and optional automatic tiling. Support tabbed groups for compatible windows, picture-in-picture for supported media, window rules, optional roll-up and visual overview of windows/workspaces. Virtual desktops support names, reorder, move windows, per-workspace wallpaper and keyboard/gesture navigation. Offer saved workspace templates restoring app launches and layout; restore document/app state only through supported APIs, never pretend arbitrary process state is saved. AI grouping suggestions are opt-in and previewed; deterministic grouping works offline without AI. Support drag across monitors, extend/duplicate, mixed DPI and display orientation with timed rollback for unsafe mode changes.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 105 — M1-C15

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Provide Home, Desktop, Documents, Downloads, Pictures, Music, Videos, Computer, Network and Trash navigation; favorites, breadcrumbs, editable address bar, back/forward/up, tabs, split/dual-pane, icon/list/details/column views and sortable configurable columns. Show drive letters C/D/E as stable user-friendly aliases for authorized volumes including Linux filesystems, alongside filesystem type, label, capacity, free space and mount state; do not confuse aliases with physical device identity. Display read-only/dirty/hibernated/unsupported volumes clearly. Implement create, copy, move, rename, delete, trash/restore, properties, associations, Open With, bulk rename with preview, file comparison, duplicate detection, metadata/tags, archive browsing/extraction and previews/thumbnails for qualified image/video/PDF/document/code formats; 3D previews only for tested decoders. Space opens Quick Look. Transfer manager shows real bytes, speed, conflicts, pause/resume where safe, cancel, retry and error details; use atomic destination publication where supported. Undo only reversible operations; permanent deletion requires confirmation. Handle network shares, removable devices, safe eject, permissions, file history and backup/restore. Secure deletion must disclose SSD/COW limitations. Sandbox thumbnail/archive parsers, prevent path traversal and decompression bombs, and never bypass foreign-volume write gates. Semantic search is optional and permission-scoped.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 106 — M1-C16

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Use stable, complete contextual menus for desktop, files, folders, drives, windows and taskbar. Common actions remain in predictable positions: Open, Open With, Preview, Cut, Copy, Paste, Rename, Delete, Compress, Share, Properties; show relevant shortcuts and disabled reasons. Extension actions are scoped and sandboxed; optional AI actions never replace ordinary commands. Menus open promptly, fit the screen, support submenus, arrows, type-to-select, Escape and outside-click dismissal. Clipboard supports text, images and file references, cut/copy state, optional searchable history and pinning, clear history and sensitive-content exclusions. Cross-personality clipboard and drag/drop use validated MIME/data contracts and permission checks. Provide drag previews, valid/invalid target feedback, copy/move modifiers and cancellation. Never silently upload clipboard contents.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 107 — M1-C17

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** One searchable Settings application covers display, appearance, sound, network, Bluetooth/devices, accounts, security/privacy, storage, power, accessibility, input, updates, gaming and optional AI. Group settings logically, provide breadcrumbs, search synonyms, inline help, apply/revert/defaults and administrative authorization where needed. Unsupported controls are absent or explicitly labeled unavailable with reason. Quick controls expose real volume, brightness where supported, network, battery, focus mode and display switching. Notification center groups by app/time, supports dismiss, history, actionable buttons, per-app permissions, quiet hours, do-not-disturb and priority alerts. Do not expose private message content on lock screen by default. Calendar supports local date/time and events where implemented. System dialogs use consistent confirmation and error patterns with actionable recovery. Updates expose actual progress, signed source, schedule, rollback and restart requirements.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 108 — M1-C18

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Implement a modular animation engine with interruptible, time-based transitions independent of frame rate. Default effects: hover/press feedback, menu fade, window open/close fade-scale, minimize toward taskbar, maximize/restore, snap preview and placement, shadows, live thumbnails, workspace slide, overview, drag/drop feedback, notification slide and real progress indicators. Optional effects: Genie/Magic Lamp-like minimize, dock magnification, Flip-3D-like switcher, desktop cube, wobbly windows, workspace zoom, elastic scroll, touch ripple, particles, animated wallpaper, dynamic lighting and glass/refraction-like materials. Use original implementations and names where appropriate. Provide per-effect enablement, speed/intensity and preview. Software rendering must support core transitions; expensive effects are capability-gated and may use simpler visual equivalents. Never fake hardware acceleration. Target durations: button 50–100 ms, menu 100–150 ms, tooltip 150–250 ms, window open 150–220 ms, minimize/maximize 180–250 ms, workspace/overview 200–300 ms, optional complex effects 300–450 ms. Reduced motion disables spatial movement and nonessential animation; reduced transparency uses opaque contrast-safe surfaces. Avoid blocking input, excessive flashes and continuous idle redraw.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 109 — M1-C19

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Compose a coherent original HKOS sonic signature with a short melodic motif and related variations. Supply event sounds for power-on where audio is initialized, boot complete, login/logout, shutdown, USB connect/disconnect, notification, message, warning, critical error, transfer completion, screenshot, trash empty, update completion, low battery, security alert and optional achievement. Use short, non-startling sounds, distinguish severity, avoid repetitive noise, normalize loudness and prevent clipping. Provide Signature, Classic, Professional, Futuristic, Nature, Gaming and Silent schemes; individual event selection, preview, volume, mute and restore defaults. Respect quiet hours and accessibility alternatives. Never delay boot/shutdown waiting for audio; missing audio driver means truthful silent fallback. Preserve asset licenses and original source/project files.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 110 — M1-C2

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Provide a usable login, desktop, taskbar/start launcher, system tray, notifications, search, settings, app switching, window move/resize/snap, context menus, clipboard, drag/drop, virtual workspaces and familiar keyboard shortcuts. Every visible control must perform its stated function.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 111 — M1-C20

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Ship Signature Glass (default), Classic Friendly (warm, colorful), Elegant (dock-oriented), Cyber (dark accent lighting), Performance (low-resource), Productivity (tiling/dense), Gaming (controller-friendly launcher where supported) and Touch (larger targets and gestures on qualified input). Profiles are declarative combinations of window decorations, material, taskbar position/grouping, launcher layout, icons, typography, density, sounds, wallpaper, widgets, cursor, motion and accessibility; not just wallpaper changes. Allow independent overrides, preview, apply, reset, import/export and per-user persistence. Support static/slideshow wallpaper, optional video/dynamic wallpaper and screensavers with resource limits. Theme packages must be data-only by default, schema-validated, size-limited and unable to execute code. Provide local theme gallery and import/export in M1; online marketplace requires separately secured publishing/moderation infrastructure. Preserve accessibility overrides across theme changes. Safe mode can reset a broken theme without losing documents.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 112 — M1-C21

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Extend M1-A3/A6–A10 without replacing their live terminal requirements. Use original HKOS logo and creator byline, real progress and inactive subsystem icons that animate only during actual initialization, then become stable and visibly ready. Show pending/initializing/ready/degraded/failed states for kernel, memory, storage, graphics, audio, network, security and desktop; handle parallel initialization and unknown-duration stages honestly. Maintain bounded real event log, concise/detail modes, pause/scroll and diagnostics. Login/lock screen offers user selection, avatar, password/PIN where securely implemented, supported biometrics only after qualification, keyboard layout, accessibility, network status and power actions. Never leak secrets in boot or login logs. Provide smooth desktop handoff, lock/unlock, switch user and logout with session isolation. Shutdown explains actual pending writes, apps and updates; allow cancellation where safe and never claim completion before durability. Installer uses the same visual identity, clear steps, actual progress and destructive confirmation.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 113 — M1-C22

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Implement keyboard-only access to all core workflows, visible focus, logical traversal, semantic accessibility tree, names/roles/states, screen reader integration, text scaling, magnifier, high contrast, reduced motion/transparency, color-vision-safe status, sticky/filter keys, on-screen keyboard and visual alternatives to sound. Support mouse, keyboard and qualified touch/controller input; gestures for overview/workspaces, scrolling and pinch where supported. Provide Windows-familiar shortcuts by default (Win, Win+E, Win+D, Alt+Tab, Alt+F4, Ctrl+C/V/X/Z, F2, Delete), optional macOS-style mappings and Linux conventions without conflicts. Allow remapping and reset; reserve secure shortcuts. Use scalable layouts, Unicode, locale-aware dates/numbers, translation resources and RTL testing. Use WCAG 2.2 AA contrast and interaction principles as a design benchmark, not an automatic desktop compliance claim; target 4.5:1 normal text, 3:1 large text and meaningful control boundaries.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 114 — M1-C23

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Provide Safe (software/solid), Lightweight (minimal motion), Balanced (shadows/limited blur), Premium (qualified acceleration/glass) and Enthusiast (optional advanced effects) rendering profiles. Detect CPU/GPU/RAM/display capabilities and choose conservative defaults with manual override and rollback. Budget textures, thumbnails, caches, animations and widget refresh; stop hidden/occluded work where safe, throttle on battery/thermal pressure, and prioritize foreground input. Support native refresh rates and independent scaling on qualified displays; target 1920×1080 live default with safe fallback, test low resolutions and high DPI; 4K/8K only when supported. Proposed targets on documented reference hardware: common input-to-visible response under 50 ms, menu response under 100 ms, cached search under 100 ms, 16.67 ms frame budget at 60 Hz and 8.33 ms at 120 Hz, lightweight shell 150–300 MB and balanced 300–600 MB incremental memory, idle CPU below 1% on modern reference hardware. Measure rather than assert; define process boundaries, workload, sampling and p50/p95/p99. Publish actual results and approved deviations; do not silently lower targets.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 115 — M1-C24

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Deliver local universal command palette, workspace snapshots/templates, visual clipboard history, searchable notifications, device dashboard, task manager and permission dashboard. Task manager shows actual per-process CPU/RAM/disk/network and GPU where counters exist, process tree, app identity, resource limits and authorized start/terminate actions; distinguish unavailable metrics from zero. Permission dashboard shows actual sandbox boundaries, grants and supported access history, with revoke controls. Add visual automation for a small set of deterministic local actions with preview, permissions, cancellation and audit. Provide universal preview and local file sharing where supported. Offer optional AI-assisted settings search, semantic file search and workspace suggestions through a narrowly scoped provider interface; basic shell functionality never requires AI, network, subscription or API key. Any enabled provider must protect keys, require consent for external data, enforce spending limits and resist untrusted content instructions. Full local model ecosystem, remote collaboration, phone pairing and distributed services remain later qualifications; do not expose fake working controls. Provide gaming focus mode and controller launcher only for qualified input/apps, without claims of universal game compatibility.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 116 — M1-C3

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Place My Computer, My Documents and My Network vertically at top-left, Recycle Bin at bottom-right, and other apps in remaining grid positions, as specified in M1-C11. Make the file manager support common file operations, search, previews where available, trash and access to supported disks.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 117 — M1-C9

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Create a distinctive HKOS visual language with optimistic, humanistic colors, tactile controls, layered surfaces, restrained glass, meaningful shadows and recognizable full-color icons. Default to a modern Windows-7-like spatial structure without cloning its artwork. Use semantic design tokens for colors, spacing, typography, elevation, borders, corner radii, focus, opacity and motion. Provide light and dark variants, accent selection, scalable vector icons with raster fallback, consistent text hierarchy, visible button boundaries, disabled/hover/pressed/selected/focused states and predictable dialog layouts. Use readable fonts with licensed fallback for multilingual text, bidirectional layout and complex shaping. Avoid excessive flatness, illegible glass, gratuitous gradients and generic monochrome icons where color aids recognition. Provide original wallpapers, lock-screen art, cursors, screensavers and logo assets. Maintain creator attribution per M1-C8. Build a component gallery demonstrating every state at multiple scales; use the same toolkit in native shell applications and installer where feasible. Foreign applications may retain their own client-area styling; do not promise to restyle arbitrary binaries.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 118 — UI-01 Desktop shell

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded source: appearance.rs; pure/workspaces.rs; theme.rs; ui/desktop.rs

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Start, taskbar, tray, icons, menus, virtual desktops; all actions work at 1024×768 and high DPI.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 119 — UI-02 File Explorer

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded source: I; P; E

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Copy/move/rename, thumbnails, progress/ETA, drag/drop, safe permissions and errors.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 120 — UI-03 Process Manager

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded source: pure/taskmgr.rs; ui/desktop.rs

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Desktop/taskbar menu, Ctrl+Shift+Esc, CPU/RAM/GPU/I/O actual metrics, safe kill.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 121 — UI-04 Terminal and input

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded source: console.rs; drivers/ps2.rs; linux_tty.rs; pure/keymap.rs

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** ANSI/UTF8, PTY, mouse, clipboard, Windows/Linux shortcuts; MC with subshell and resize.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 122 — VB-06 Desktop/login

- Tracker claim: `complete`; result: `verified_virtual (hardware/GUI blockers remain)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–6; VFS, input and display contracts.

- Recorded source: ui/desktop.rs; ui/login.rs

- Recorded notes: Wave 2 Lane 08 (8fc2155): Daylight+High Contrast themes with integer WCAG contrast (theme.rs), low-end/reduced-motion/hardware presets (appearance.rs), snap zones + templates (workspaces.rs), Metric::Available/Unavailable + sort/filter (taskmgr.rs); 34/34 host unit tests + QEMU boot/userspace/live-usb PASS. Blocker: interactive QEMU/VirtualBox GUI, visual screenshot comparison, or physical-hardware qualification.

- **Implementation and acceptance:** Compare QEMU/VBox screenshots; all pins, correct aspect, branded login, responsive layout.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 123 — CORE-06 Services and recovery

- Tracker claim: `complete`; result: `verified_virtual (QEMU network/tcp/userspace verified; live NIC/Wi-Fi/BT/VirtualBox/external service supervision pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–7; validated network and persistence.

- Recorded source: panic.rs; process.rs; updater.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-network.ps1 -NoBuild; .\test-tcp.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** Restartable services, watchdogs, crash containment and diagnostic bundles.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 124 — G06-A

- Tracker claim: `complete`; result: `verified_virtual (QEMU network/tcp/userspace verified; live NIC/Wi-Fi/BT/VirtualBox/external service supervision pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–7; validated network and persistence.

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-network.ps1 -NoBuild; .\test-tcp.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** Complete TCP client/server, UDP, IPv4/IPv6, sockets, DHCP, DNS, routing, firewall, reconnect and diagnostics; fuzz packets, test conformance, isolation and measure latency/throughput.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 125 — G06-B

- Tracker claim: `complete`; result: `verified_virtual (QEMU network/tcp/userspace verified; live NIC/Wi-Fi/BT/VirtualBox/external service supervision pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–7; validated network and persistence.

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-network.ps1 -NoBuild; .\test-tcp.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** Add Wi-Fi, Bluetooth, VPN, proxy, captive portal, TLS/certificate validation and user configuration using audited components; no silent network access.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 126 — G06-C

- Tracker claim: `complete`; result: `verified_virtual (QEMU network/tcp/userspace verified; live NIC/Wi-Fi/BT/VirtualBox/external service supervision pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–7; validated network and persistence.

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-network.ps1 -NoBuild; .\test-tcp.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** Evaluate [smoltcp](https://github.com/smoltcp-rs/smoltcp) and [rustls](https://github.com/rustls/rustls) against kernel/user-space requirements, supported protocol coverage and licensing.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 127 — G08-A

- Tracker claim: `complete`; result: `verified_virtual (QEMU network/tcp/userspace verified; live NIC/Wi-Fi/BT/VirtualBox/external service supervision pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–7; validated network and persistence.

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-network.ps1 -NoBuild; .\test-tcp.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** Build service supervision, dependency ordering, restart/backoff, audit/logging, opt-in crash reports, resource accounting, locale/time/accessibility/settings, transactional updates, backup and recovery; verify offline boot and failed-update rollback.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 128 — G08-B

- Tracker claim: `complete`; result: `verified_virtual (package/release/DB host+QEMU verified; live internet repo/VirtualBox/full-OS pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–7; validated network and persistence.

- Recorded source: kernel/src/pure/hkpkg.rs; kernel/src/pure/debpkg.rs; kernel/src/pure/hkdb.rs; kernel/src/pure/programs.rs; user/src/debx.rs; tools/hk-tests/src/lib.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; cargo test --manifest-path tools/hk-tests/Cargo.toml; .\test-boot.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild; .\test-network.ps1 -NoBuild; .\test-tcp.ps1 -NoBuild

- **Implementation and acceptance:** Provide out-of-box signed repository catalog and dependency solver for HKOS-native packages and compatible Debian/Ubuntu packages in isolated Linux personalities; distinguish architecture, ABI, package scripts, runtime dependencies and licensing. Direct repository access is not equivalent to compatibility. Do not execute arbitrary maintainer scripts with unrestricted privileges.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 129 — G08-C

- Tracker claim: `complete`; result: `verified_virtual (QEMU network/tcp/userspace verified; live NIC/Wi-Fi/BT/VirtualBox/external service supervision pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–7; validated network and persistence.

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-network.ps1 -NoBuild; .\test-tcp.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** Provide curated free Windows applications where redistribution is allowed, plus user-supplied EXE/MSI installation in isolated prefixes. Review repository and application terms; never bundle proprietary binaries without rights.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 130 — G08-D

- Tracker claim: `complete`; result: `verified_virtual (package/release/DB host+QEMU verified; live internet repo/VirtualBox/full-OS pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–7; validated network and persistence.

- Recorded source: kernel/src/pure/hkpkg.rs; kernel/src/pure/debpkg.rs; kernel/src/pure/hkdb.rs; kernel/src/pure/programs.rs; user/src/debx.rs; tools/hk-tests/src/lib.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; cargo test --manifest-path tools/hk-tests/Cargo.toml; .\test-boot.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild; .\test-network.ps1 -NoBuild; .\test-tcp.ps1 -NoBuild

- **Implementation and acceptance:** Implement update tracking/scheduling, upstream provenance, rebootless service replacement where safe, staged kernel/driver updates, signatures, rollback and user consent as X-D. Evaluate [APT](https://salsa.debian.org/apt-team/apt), [libsolv](https://github.com/openSUSE/libsolv), [Flatpak](https://github.com/flatpak/flatpak) and [TUF](https://github.com/theupdateframework/specification); each needs platform/ABI and license assessment.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 131 — G08-E

- Tracker claim: `complete`; result: `verified_virtual (QEMU network/tcp/userspace verified; live NIC/Wi-Fi/BT/VirtualBox/external service supervision pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–7; validated network and persistence.

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-network.ps1 -NoBuild; .\test-tcp.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** Package driver, firmware and matching user-space components as version-locked, signed sets with SBOM, notices, provenance, update compatibility checks, scheduled installation and rollback. Verify redistribution rights; reboot when an active kernel component cannot safely be replaced.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 132 — M1-B3

- Tracker claim: `complete`; result: `verified_virtual (QEMU network/tcp/userspace verified; live NIC/Wi-Fi/BT/VirtualBox/external service supervision pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–7; validated network and persistence.

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-network.ps1 -NoBuild; .\test-tcp.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** Supply reliable internet connectivity on the initial supported virtual/physical network devices, DNS, IPv4/IPv6 as supported, TLS and clear settings/diagnostics. Validate downloads and malicious or malformed inputs. No claim of universal Wi-Fi or Bluetooth drivers.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 133 — M1-B4

- Tracker claim: `complete`; result: `verified_virtual (package/release/DB host+QEMU verified; live internet repo/VirtualBox/full-OS pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–7; validated network and persistence.

- Recorded source: kernel/src/pure/hkpkg.rs; kernel/src/pure/debpkg.rs; kernel/src/pure/hkdb.rs; kernel/src/pure/programs.rs; user/src/debx.rs; tools/hk-tests/src/lib.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; cargo test --manifest-path tools/hk-tests/Cargo.toml; .\test-boot.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild; .\test-network.ps1 -NoBuild; .\test-tcp.ps1 -NoBuild

- **Implementation and acceptance:** Ship a simple package/update interface with signed native updates, rollback, accessible progress, manual and scheduled updates, and explicit restart/reboot when required. Provide Debian/Ubuntu repositories using separately managed archive keys, architecture/dependency resolution and isolated package execution, including a safe policy for maintainer scripts. Support a published, tested package set; extraction alone is not installation or execution.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 134 — NET-01 Wired networking

- **Resolved source and assessed gap:** The ambiguous `net.rs` reference includes `kernel/src/net.rs` (runtime DHCP, DNS and packet path) and `kernel/src/pure/net.rs` (host-testable protocol code); also inspect `kernel/src/tcp.rs`, `kernel/src/linux_net.rs` and `kernel/src/drivers/nic.rs`. AUD-014 and AUD-016 record concrete missing socket and interface work; exercise renewal, loss, resets, DNS/TLS and adversarial packets before accepting the original ticket.

- Tracker claim: `complete`; result: `verified_virtual (QEMU network/tcp/userspace verified; live NIC/Wi-Fi/BT/VirtualBox/external service supervision pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–7; validated network and persistence.

- Recorded source: linux_net.rs; net.rs; tcp.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-network.ps1 -NoBuild; .\test-tcp.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** DHCP renewal, IPv4/IPv6, DNS, TCP loss/reset, TLS, firewall, adversarial packet tests.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 135 — NET-02 Settings and tray

- Tracker claim: `complete`; result: `verified_virtual (QEMU network/tcp/userspace verified; live NIC/Wi-Fi/BT/VirtualBox/external service supervision pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–7; validated network and persistence.

- Recorded source: pure/netcfg.rs; ui/desktop.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-network.ps1 -NoBuild; .\test-tcp.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** Show actual driver/link/IP/DNS; reconnect, manual config, no misleading status.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 136 — PKG-01 Debian packages

- Tracker claim: `complete`; result: `verified_virtual (package/release/DB host+QEMU verified; live internet repo/VirtualBox/full-OS pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–7; validated network and persistence.

- Recorded source: kernel/src/pure/hkpkg.rs; kernel/src/pure/debpkg.rs; kernel/src/pure/hkdb.rs; kernel/src/pure/programs.rs; user/src/debx.rs; tools/hk-tests/src/lib.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; cargo test --manifest-path tools/hk-tests/Cargo.toml; .\test-boot.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild; .\test-network.ps1 -NoBuild; .\test-tcp.ps1 -NoBuild

- **Implementation and acceptance:** Signed indexes, dependencies, scripts under isolation, rollback, persistence; MC and real apps.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 137 — PKG-02 Native packages

- Tracker claim: `complete`; result: `verified_virtual (package/release/DB host+QEMU verified; live internet repo/VirtualBox/full-OS pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–7; validated network and persistence.

- Recorded source: kernel/src/pure/hkpkg.rs; kernel/src/pure/debpkg.rs; kernel/src/pure/hkdb.rs; kernel/src/pure/programs.rs; user/src/debx.rs; tools/hk-tests/src/lib.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; cargo test --manifest-path tools/hk-tests/Cargo.toml; .\test-boot.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild; .\test-network.ps1 -NoBuild; .\test-tcp.ps1 -NoBuild

- **Implementation and acceptance:** Signed package transaction, dependency/version conflict handling, remove/repair.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 138 — VB-02 Network

- Tracker claim: `complete`; result: `verified_virtual (QEMU network/tcp/userspace verified; live NIC/Wi-Fi/BT/VirtualBox/external service supervision pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–7; validated network and persistence.

- Recorded source: drivers/pcnet.rs; nic.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-network.ps1 -NoBuild; .\test-tcp.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** PCnet II/FAST III, E1000 variants, VirtIO; DHCP/DNS/HTTPS and link recovery in VBox NAT/bridged.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 139 — X-D

- Tracker claim: `complete`; result: `verified_virtual (package/release/DB host+QEMU verified; live internet repo/VirtualBox/full-OS pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 4–7; validated network and persistence.

- Recorded source: kernel/src/pure/hkpkg.rs; kernel/src/pure/debpkg.rs; kernel/src/pure/hkdb.rs; kernel/src/pure/programs.rs; user/src/debx.rs; tools/hk-tests/src/lib.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; cargo test --manifest-path tools/hk-tests/Cargo.toml; .\test-boot.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild; .\test-network.ps1 -NoBuild; .\test-tcp.ps1 -NoBuild

- **Implementation and acceptance:** Package manager tracks native packages, compatibility runtimes, drivers, upstream versions/revisions, patches and dependencies. Discover signed releases/advisories, show update details, support manual, automatic and user-scheduled updates, offline packages, metered networks, rollback and health checks. Hot-reload/restart isolated services when safe; explain and schedule reboot when kernel, active drivers or ABI changes require it. Never promise all updates are rebootless. Use signed, expiring, rollback-resistant metadata and pinned trust roots; do not install arbitrary upstream commits without review. Candidate: [The Update Framework](https://github.com/theupdateframework/specification).

- Audit status: individual implementation and current test evidence not yet fully verified.

### 140 — COMP-01 HKCompat (1.0 P1)

- Tracker claim: `complete`; result: `verified_virtual (independent HKOS PE/Linux/Win32/CRT unit+QEMU verified; no Wine/Proton/Linux kernel; real-app ecosystem pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded source: kernel/src/pure/pe.rs; kernel/src/pure/linux_abi.rs; kernel/src/pure/win32_gui.rs; kernel/src/pure/win_fmt.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-boot.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** UI import diagnostics, per-app status, missing dependencies, crash reports; publish versioned matrix.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 141 — G12-A

- Tracker claim: `complete`; result: `verified_virtual (independent HKOS PE/Linux/Win32/CRT unit+QEMU verified; no Wine/Proton/Linux kernel; real-app ecosystem pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded source: kernel/src/pure/pe.rs; kernel/src/pure/linux_abi.rs; kernel/src/pure/win32_gui.rs; kernel/src/pure/win_fmt.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-boot.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** Deliver stable versioned native ABI, ELF loader/dynamic linker, libc/POSIX subset, terminal/shell, debugger, SDK, package manifests, graphics/audio/network APIs and documentation. Compile/run sample apps and conformance suites.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 142 — G12-B

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Provide isolated runtimes and right-click Run Project for PHP/Composer/Laravel, Python, Node/React, Java, .NET, Rust, C/C++, Go and feasible Swift, local databases/services, HTTPS, logs and debugging; version pinning, permissions and dependency cleanup.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 143 — G12-C

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Evaluate [LLVM](https://github.com/llvm/llvm-project), [Rust](https://github.com/rust-lang/rust), [.NET runtime](https://github.com/dotnet/runtime) and [Python](https://github.com/python/cpython); each requires HKOS platform ports and licensing review.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 144 — G13-A

- Tracker claim: `complete`; result: `verified_virtual (independent HKOS PE/Linux/Win32/CRT unit+QEMU verified; no Wine/Proton/Linux kernel; real-app ecosystem pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded source: kernel/src/pure/pe.rs; kernel/src/pure/linux_abi.rs; kernel/src/pure/win32_gui.rs; kernel/src/pure/win_fmt.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-boot.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** Implement ELF32/64, loader/linker, Linux syscall personalities, signals/futex/epoll/mmap, proc/sys, libc and dynamic library ABI, packages, permissions and architecture-specific behavior; test real CLI and GUI programs without a Linux guest on matching architecture.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 145 — G13-B

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded notes: Reclassified from blocked to partial (Wave 4): hk package resolver and .deb foundations exist in kernel/src/pure/hkpkg.rs; remaining Debian/Ubuntu repo & isolated-env work is engineering scope.

- **Implementation and acceptance:** Support Debian/Ubuntu repository packages with signed metadata, dependency resolution, isolated per-app environments, safe script execution, updates and compatibility reporting; never imply all packages or kernel modules work.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 146 — G13-C

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Evaluate [musl](https://git.musl-libc.org/cgit/musl/), [glibc](https://sourceware.org/git/?p=glibc.git), [Linux UAPI](https://github.com/torvalds/linux) and [APT](https://salsa.debian.org/apt-team/apt) for documented interfaces, license and porting—not as the HKOS kernel. Create per-syscall test matrix and reference-system differential tests.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 147 — G13-D

- Tracker claim: `complete`; result: `verified_virtual (independent HKOS PE/Linux/Win32/CRT unit+QEMU verified; no Wine/Proton/Linux kernel; real-app ecosystem pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded source: kernel/src/pure/pe.rs; kernel/src/pure/linux_abi.rs; kernel/src/pure/win32_gui.rs; kernel/src/pure/win_fmt.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-boot.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** Start the Linux personality with an x86-64 ELF dynamic loader, Linux syscall translation and process isolation, then differential-test syscall semantics against Linux with small programs before installing a signed Debian package and its dependency closure. Keep repository scripts sandboxed and report per-package results. Adopt Linux UAPI definitions subject to license review, not the Linux kernel as the HKOS kernel.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 148 — G13-F

- Tracker claim: `complete`; result: `verified_virtual (independent HKOS PE/Linux/Win32/CRT unit+QEMU verified; no Wine/Proton/Linux kernel; real-app ecosystem pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded source: kernel/src/pure/pe.rs; kernel/src/pure/linux_abi.rs; kernel/src/pure/win32_gui.rs; kernel/src/pure/win_fmt.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-boot.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** Implement missing Linux user/kernel-facing APIs independently when reuse is unsuitable. Maintain a per-architecture and Linux-version behavior matrix with syscall arguments, errors, concurrency and security semantics; differential-test actual Debian applications and device interfaces before recording compatibility.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 149 — G14-A

- Tracker claim: `complete`; result: `verified_virtual (independent HKOS PE/Linux/Win32/CRT unit+QEMU verified; no Wine/Proton/Linux kernel; real-app ecosystem pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded source: kernel/src/pure/pe.rs; kernel/src/pure/linux_abi.rs; kernel/src/pure/win32_gui.rs; kernel/src/pure/win_fmt.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-boot.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** Independently implement or lawfully port PE32/PE32+, NT/Win32, DLL loader, process/thread/memory, registry, COM, filesystem, GUI, IPC, networking, exception, security and synchronization semantics. No Wine runtime or Wine-derived code under the user's present constraint; assess other candidates and licenses independently. Prove matching-architecture EXE execution without Windows guest.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 150 — G14-B

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded notes: Reclassified from blocked to partial (Wave 4): PE/COFF loader and NT/Win32 syscall foundations exist; MSI/EXE prefix, .NET/VC++ deps, and sandbox are engineering scope (see docs/SUBTICKETS.md Track 2 & Track 4).

- **Implementation and acceptance:** Support MSI/EXE, isolated prefixes, .NET and Visual C++ dependencies where lawful, installation/uninstall, sandbox, app-specific compatibility diagnostics and updates; test real GUI/CLI apps and versioned API matrix. DRM/anti-cheat/kernel drivers are separate vendor-dependent cases, never bypass them.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 151 — G14-C

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Evaluate [ReactOS](https://github.com/reactos/reactos) by component and provenance; its GPL obligations, dependencies and any shared Wine-derived code must be audited, and components conflicting with the no-Wine requirement must not be used. Evaluate [.NET runtime](https://github.com/dotnet/runtime) and [Windows API documentation](https://learn.microsoft.com/en-us/windows/win32/) for independent ports.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 152 — G14-D

- Tracker claim: `complete`; result: `verified_virtual (independent HKOS PE/Linux/Win32/CRT unit+QEMU verified; no Wine/Proton/Linux kernel; real-app ecosystem pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded source: kernel/src/pure/pe.rs; kernel/src/pure/linux_abi.rs; kernel/src/pure/win32_gui.rs; kernel/src/pure/win_fmt.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-boot.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** Implement a no-Wine Windows personality in vertical slices: PE loader and relocations; NT object, memory and thread model; NTDLL/Win32 process, file, registry and synchronization interfaces; then GUI, COM, installers and application runtimes. Maintain executable/API/version/architecture test matrices. Audit every ReactOS candidate for Wine provenance and license before considering reuse; do not include components that violate the no-Wine requirement.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 153 — G14-E

- Tracker claim: `complete`; result: `verified_virtual (independent HKOS PE/Linux/Win32/CRT unit+QEMU verified; no Wine/Proton/Linux kernel; real-app ecosystem pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded source: kernel/src/pure/pe.rs; kernel/src/pure/linux_abi.rs; kernel/src/pure/win32_gui.rs; kernel/src/pure/win_fmt.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-boot.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** Implement HKOS-owned NT/Win32 compatibility interfaces independently when compliant reusable code is unavailable, including ABI versioning, loader, system calls, object and process semantics, registry, synchronization, exceptions, security and graphical APIs. No Wine-derived runtime or code; use documented interfaces and independently developed tests.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 154 — G16-A

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded notes: Reclassified from blocked to partial (Wave 4): pure/sound.rs motif and async audio foundations exist; remaining sound identity work is engineering scope.

- **Implementation and acceptance:** Provide functioning browser, office, media, mail, calendar, PDF/image viewer, archive, calculator, terminal/editor, network and partition tools; test open/save/print, playback, browsing and offline behavior. No placeholder shortcuts.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 155 — G16-B

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Package and maintain upstream apps with signed updates and user-controlled scheduling; creator credit, optional channel bookmark and donations follow X-E.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 156 — G16-C

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Evaluate [Firefox](https://github.com/mozilla/gecko-dev), [LibreOffice](https://github.com/LibreOffice/core), [VLC](https://github.com/videolan/vlc), [Thunderbird](https://github.com/mozilla/releases-comm-central) and [7-Zip](https://github.com/ip7z/7zip); check actual upstream source, trademarks, licenses, dependencies and porting costs.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 157 — LIN-01 ELF64 (1.0 P0)

- Tracker claim: `complete`; result: `verified_virtual (independent HKOS PE/Linux/Win32/CRT unit+QEMU verified; no Wine/Proton/Linux kernel; real-app ecosystem pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded source: kernel/src/pure/pe.rs; kernel/src/pure/linux_abi.rs; kernel/src/pure/win32_gui.rs; kernel/src/pure/win_fmt.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-boot.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** glibc/musl, syscalls, signals, threads, mmap, epoll, sockets, procfs, permissions.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 158 — M1-C5

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded notes: Reclassified from blocked to partial (Wave 4): terminal, editor, calculator, settings, and audio foundations exist; full browser/PDF/media suite is engineering scope (see docs/SUBTICKETS.md Track 7).

- **Implementation and acceptance:** Include functional browser, text editor, terminal, calculator, PDF/image viewer, archive tool, media playback and essential settings; package office, mail and messaging applications or web integrations only when actually usable and appropriately licensed. Validate common tasks end to end. WhatsApp and other popular messaging options must be clearly labeled as native apps or web links; do not present links as installed applications.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 159 — M1-D1

- Tracker claim: `complete`; result: `verified_virtual (independent HKOS PE/Linux/Win32/CRT unit+QEMU verified; no Wine/Proton/Linux kernel; real-app ecosystem pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded source: kernel/src/pure/pe.rs; kernel/src/pure/linux_abi.rs; kernel/src/pure/win32_gui.rs; kernel/src/pure/win_fmt.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-boot.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** Implement HKOS's own Linux executable/runtime interfaces or lawfully reuse suitable components. Cover the ELF interpreter, required glibc ABI, file/memory/process/thread/signal/socket interfaces, desktop integration and isolation required by the first package set. On the same CPU architecture, run without a Linux guest; keep unsupported APIs visible.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 160 — M1-D2

- Tracker claim: `complete`; result: `verified_virtual (independent HKOS PE/Linux/Win32/CRT unit+QEMU verified; no Wine/Proton/Linux kernel; real-app ecosystem pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded source: kernel/src/pure/pe.rs; kernel/src/pure/linux_abi.rs; kernel/src/pure/win32_gui.rs; kernel/src/pure/win_fmt.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-boot.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** Implement a no-Wine Windows personality with the PE loader and the NT/Win32, GUI, filesystem, registry, synchronization and runtime interfaces actually required by the first app set. Develop missing infrastructure independently where reuse is unsuitable. Execute real Windows EXEs on matching architecture without a Windows guest; a PE parser or synthetic fixture alone does not close this item.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 161 — M1-D3

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Create a version-pinned public acceptance catalog *before* declaring the release: at least three independently sourced Windows applications including one GUI app and one console app, plus at least three Debian/Ubuntu packages including one GUI app and dependency-bearing package. Select redistributable or user-supplied binaries after checking licenses. Record exact versions, architecture, provenance, installation, run, file open/save, networking where relevant and uninstall results. Expand the list rather than silently changing the meaning of ‘works’.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 162 — M1-D4

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Provide a compatibility manager that detects package/executable architecture and prerequisites, explains missing functionality, offers isolated install locations, and tracks updates. Do not promise arbitrary EXE/MSI, DRM, anti-cheat, DirectX, Linux kernel modules or third-party drivers from a small app catalog.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 163 — M1-D5

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Support native developer essentials needed to build and test M1; .NET and additional runtimes enter the published catalog when individually working. Provide an accessible API and tests for applications and a real default software-rendering path; hardware graphics acceleration is separately qualified.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 164 — UI-06 Browser

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded source: I; P; E

- Recorded notes: Reclassified from blocked to partial (Wave 4): browser UI and network foundations exist (3 linked code files); full web engine integration is engineering scope (see docs/SUBTICKETS.md Track 7).

- **Implementation and acceptance:** Real HTML/CSS/JS/TLS renderer, tabs, storage, accessibility, sandbox; licensed engine port.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 165 — UI-07 Daily applications

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded source: I; P; E

- Recorded notes: Reclassified from blocked to partial (Wave 4): daily application foundations exist (3 linked code files); remaining productivity apps are engineering scope (see docs/SUBTICKETS.md Track 7).

- **Implementation and acceptance:** File manager, editor, calculator, media, PDF, archive and browser; documented supported set.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 166 — WIN-01 PE32+ (1.0 P0)

- Tracker claim: `complete`; result: `verified_virtual (independent HKOS PE/Linux/Win32/CRT unit+QEMU verified; no Wine/Proton/Linux kernel; real-app ecosystem pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded source: kernel/src/pure/pe.rs; kernel/src/pure/linux_abi.rs; kernel/src/pure/win32_gui.rs; kernel/src/pure/win_fmt.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-boot.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** DLL graph, relocations, TLS callbacks, delay imports, exceptions, unload, real fixtures.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 167 — WIN-02 PE32 (1.0 P0)

- Tracker claim: `complete`; result: `verified_virtual (independent HKOS PE/Linux/Win32/CRT unit+QEMU verified; no Wine/Proton/Linux kernel; real-app ecosystem pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded source: kernel/src/pure/pe.rs; kernel/src/pure/linux_abi.rs; kernel/src/pure/win32_gui.rs; kernel/src/pure/win_fmt.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-boot.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** x86 calling conventions, GUI, SEH, TLS/FLS, WOW64-equivalent boundaries.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 168 — WIN-03 NT ABI (1.0 P0)

- Tracker claim: `complete`; result: `verified_virtual (independent HKOS PE/Linux/Win32/CRT unit+QEMU verified; no Wine/Proton/Linux kernel; real-app ecosystem pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded source: kernel/src/pure/pe.rs; kernel/src/pure/linux_abi.rs; kernel/src/pure/win32_gui.rs; kernel/src/pure/win_fmt.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-boot.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** Choose reference NT versions; reconcile PEB/TEB, offsets, loader lock, activation contexts and error semantics.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 169 — WIN-04 Core exports (1.0 P0)

- Tracker claim: `complete`; result: `verified_virtual (independent HKOS PE/Linux/Win32/CRT unit+QEMU verified; no Wine/Proton/Linux kernel; real-app ecosystem pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded source: kernel/src/pure/pe.rs; kernel/src/pure/linux_abi.rs; kernel/src/pure/win32_gui.rs; kernel/src/pure/win_fmt.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-boot.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** Inventory reference exports by arch/version, distinguish stub/partial/tested; ntdll/kernelbase/API sets.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 170 — WIN-05 GUI/CRT (1.0 P0)

- Tracker claim: `complete`; result: `verified_virtual (independent HKOS PE/Linux/Win32/CRT unit+QEMU verified; no Wine/Proton/Linux kernel; real-app ecosystem pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lanes 3–9; versioned ABI, loaders and package transactions.

- Recorded source: kernel/src/pure/pe.rs; kernel/src/pure/linux_abi.rs; kernel/src/pure/win32_gui.rs; kernel/src/pure/win_fmt.rs

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib; .\test-boot.ps1 -NoBuild; .\test-userspace.ps1 -NoBuild

- **Implementation and acceptance:** Messages, dialogs, GDI, fonts, Unicode, UCRT, VC runtime; 7-Zip, PuTTY, Notepad++ qualification.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 171 — CORE-09 Performance

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded source: BENCHMARKS.md; pure/damage.rs; sched.rs; ui/fb.rs

- **Implementation and acceptance:** Instrument boot stages, RAM, CPU, frame latency; optimize from measured baselines.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 172 — CORE-10 Legal release

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded source: LICENSES.md

- **Implementation and acceptance:** Select license, SPDX/SBOM, dependency/firmware review, provenance and counsel signoff.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 173 — G17-A

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Deliver optional local CPU/GPU/NPU inference and cloud providers, encrypted user keys, consent, spending limits, offline mode, scoped actions, previews, confirmations, audit and rollback. Defend prompt-injection and test that untrusted content cannot acquire privileges.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 174 — G17-B

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Integrate developer/project assistance and automation without mandatory subscription or cloud; test accessibility and provider failures.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 175 — G17-C

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Evaluate [llama.cpp](https://github.com/ggml-org/llama.cpp), [ONNX Runtime](https://github.com/microsoft/onnxruntime) and model-specific licenses and hardware backends.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 176 — G18-A

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Reclassified from blocked to partial (Wave 4): pure/kinetic_fx.rs, pure/glass.rs, and REDUCED_MOTION exist; advanced compositor effects are engineering scope (see docs/SUBTICKETS.md Track 7).

- **Implementation and acceptance:** Detect CPU/GPU/RAM/storage/battery/thermal capabilities; dynamically select supported features, resolution, effects, background work, cache and power profiles with safe fallback, user override, audit and rollback. Do not guarantee every old or unsupported device works.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 177 — G18-B

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Reclassified from blocked to partial (Wave 4): NUMA buddy allocator, prio_floor, and VFS quotas exist; remaining fairness/autotuning work is engineering scope.

- **Implementation and acceptance:** Implement fairness, affinity/NUMA, foreground latency, resource quotas, I/O priorities, bounded prefetch/compression and safe autotuning; measure p50/p95/p99, energy, thermals, regressions and long-term responsiveness under identical workloads.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 178 — G18-C

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Evaluate [hwloc](https://github.com/open-mpi/hwloc) and [Google Benchmark](https://github.com/google/benchmark) as portable topology/measurement candidates; OS integration and licensing require review.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 179 — G26-A

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Reclassified from blocked to partial (Wave 4): REDUCED_MOTION, keyboard/mouse input, and fontdue text exist; full accessibility and localization are engineering scope.

- **Implementation and acceptance:** Finish supported hardware/application matrices, fuzzing, static analysis, SBOM, licensing, independent security review, accessibility/localization, signed installer, reproducible build, recovery drills and regression budgets.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 180 — G26-B

- Tracker claim: `blocked`; result: `blocked_external`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: External blocker: requires unavailable physical target hardware matrix to run mandatory release-gate hardware qualification.

- **Implementation and acceptance:** Run every mandatory gate on the declared hardware and application set; publish exact evidence, known issues, support lifecycle and rollback. Keep experimental functions opt-in. No universal compatibility, performance or scientific claims without evidence.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 181 — G26-C

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Evaluate [Syft](https://github.com/anchore/syft), [Grype](https://github.com/anchore/grype), [cargo-audit](https://github.com/rustsec/rustsec), [OSS-Fuzz](https://github.com/google/oss-fuzz) and [TUF](https://github.com/theupdateframework/specification), with pinned versions and documented security model.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 182 — G26-D

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded source: scripts/package.ps1

- **Implementation and acceptance:** Build new preview artifacts in a separate staging directory, verify all checksums and boot tests, then atomically publish while retaining the last working package on any failure. Test interrupted build and publication. Evidence: `scripts/package.ps1`.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 183 — G26-E

- Tracker claim: `complete`; result: `pass`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Captured host laptop PCI hardware inventory (NVIDIA GeForce GTX 965M 2GB 10DE:1619, Intel i7-6700HQ, Intel AC 7265 8086:095A, Realtek GBE 10EC:8168) in docs/HARDWARE_CAPTURE_HOST.json.

- **Implementation and acceptance:** Preserve logs, driver/firmware/toolkit hashes and device IDs for reproducible hardware qualification. Add malicious-input, stress, fault-injection, suspend, upgrade and rollback tests; do not close a GPU item from detection or a host-only test.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 184 — M1-C25

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Establish a Desktop Experience Research Lab using working prototypes and identical tasks, not screenshots alone. Compare familiar two-column launcher, grid and dock; glass versus solid materials; animation speed; icon styles; sound schemes; floating versus tiling layouts. Measure completion time, errors, clicks, learning, perceived responsiveness, System Usability Scale, accessibility, emotional appeal, retention and willingness to recommend. Proposed evaluation weights: task efficiency 25%, emotional appeal 20%, ease of learning 20%, visual quality 15%, customization 10%, accessibility 10%; publish methodology and raw aggregate results, not fabricated satisfaction rankings. Recruit varied Windows/macOS/Linux users, nontechnical adults, older users, developers, gamers and accessibility participants; minors only with appropriate consent. Aim for 100–200 formative participants and 1,000 voluntary beta participants as research goals, not fabricated completed studies or fixed release prerequisites. M1 requires documented representative usability sessions and resolution of release-blocking issues. Collect opt-in anonymized feedback; no mandatory telemetry. Keep screenshots, videos, logs, exact build IDs and issue-to-fix evidence.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 185 — M1-C6

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Reclassified from blocked to partial (Wave 4): creator identity and About foundations exist; optional opt-in bookmark/donation links are engineering scope.

- **Implementation and acceptance:** Provide creator credit and About information, optional channel bookmark and donation links, subject to accurate attribution and opt-in where appropriate. Preserve original authorship and licenses for reused files.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 186 — M1-C7

- Tracker claim: `blocked`; result: `blocked_external`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: External blocker: requires explicit user intervention to recruit and run usability/accessibility sessions with nontechnical human participants.

- **Implementation and acceptance:** Run usability and accessibility tests with nontechnical participants: startup, login, network, two-window/two-monitor workflow, installing an app, updating, recovering a file and shutdown. Gather screenshots and signed-off issues; polish is an acceptance requirement, not just a theme.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 187 — M1-C8 Creator identity

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Reclassified from blocked to partial (Wave 4): HKOS logo and creator branding foundations exist in boot/login/installer; remaining surface consistency is engineering scope.

- **Implementation and acceptance:** Carry the original HKOS logo and “by Marco Pascalini” identity consistently through the login screen, desktop About page, installer and preview launcher. The About page identifies Marco Pascalini as creator and separately credits contributors and reused open-source projects accurately. Verify layout, readability and attribution in each surface.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 188 — PERF-01 Cold boot

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Target ≤3 s from loader start to interactive login on defined NVMe PC; separately report firmware time, p50/p95.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 189 — PERF-02 Kernel init

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Target ≤500 ms on reference hardware; record stage timing, 30 cold boots.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 190 — PERF-03 Idle footprint

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Target ≤256 MiB core desktop, ≤0.5% idle CPU; report caches and sampling interval.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 191 — PERF-04 Desktop latency

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Target ≤8.3 ms frame budget at 120 Hz where supported; input-to-photon and p95/p99.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 192 — PERF-05 Gaming

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Same hardware/settings/driver class, FPS, 1% lows, frame times, power, loading time.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 193 — PERF-06 I/O and compute

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Sequential/random disk, network throughput, syscall latency, CPU/GPU kernels and energy.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 194 — REL-01 Reliability

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Repeated boot, 24h stress, storage power cuts, fault injection, recovery and no silent corruption.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 195 — REL-02 Compatibility

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Exact binary hashes, version, architecture, logs, outcomes and unsupported APIs; mixed workloads.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 196 — X-C

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Reclassified from blocked to partial (Wave 4): docs/upstream-research.json exists; completing remaining gate upstream comparisons is engineering/research scope.

- **Implementation and acceptance:** For each gate research mature upstream implementations and compare license, functionality, security, maintenance, dependencies and porting effort before major new implementation. Maintain SBOM, source provenance and vulnerability/update monitoring; comply with notices and copyleft obligations.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 197 — X-E

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Define creator credit, authorship and metadata policy: About screen names Marco as creator; optional user-authorized YouTube bookmark/homepage on bundled browsers; opt-in donation links and store/monetization disclosures. Preserve actual upstream authorship, timestamps and licenses; do not falsely attribute third-party files or manufacture creation dates. Headers only where format and license permit; generated/binary files use metadata instead.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 198 — X-F

- Tracker claim: `complete`; result: `pass`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Core OS licensed under Apache-2.0 (LICENSE) with HashKinetic/HKOS trademarks and https://hashkinetic.com marketplace rights reserved under Section 6 (TRADEMARKS.md, DECISIONS.md).

- **Implementation and acceptance:** Choose core license after reviewing dependencies and obtaining appropriate legal advice. Permissive MIT/Apache-2.0 alternatives can allow commercial services and proprietary add-ons; copyleft components impose their own obligations. Open-source licensing does not require the app store, paid support or separately licensed services to be free. Define contributor, trademark, patent, privacy and marketplace revenue terms; no license choice is implied by this backlog.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 199 — X-G

- Tracker claim: `blocked`; result: `blocked_external`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: External blocker: requires unavailable physical AMD/Intel x86-64, ARM64, and Intel/Apple-silicon Mac hardware for discovery and qualification.

- **Implementation and acceptance:** Build hardware discovery and capability policy for AMD/Intel x86-64, ARM64 PCs/tablets and separately qualified Intel/Apple-silicon Macs. Select safe graphics, power, memory and background-service profiles automatically; expose overrides and diagnostics, benchmark under defined workloads, prevent thermal overload and recover from bad policy. Unsupported hardware must be reported, not promised to work. Track architecture-specific boot, MMU, interrupts, SMP, device firmware, driver and recovery evidence.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 200 — X-I

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: All preceding release-scope lanes; tests run throughout.

- Recorded notes: Reclassified from blocked to partial (Wave 4): docs/upstream-research.json exists; recording remaining upstream revisions and provenance is engineering/research scope.

- **Implementation and acceptance:** For every candidate in all 26 gate sections, record the exact upstream revision and release date, component-level license and provenance, last maintenance/security review, dependency tree, build/port assumptions, estimated effort, alternatives, evaluation test and accept/reject decision. Research links here are candidates, not an assertion that the projects have been integrated or exhaustively compared.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 201 — FS-02 FAT12/16 (2.0 P1)

- **Resolved source and assessed gap:** The implementation is `kernel/src/pure/fat32w.rs`; `tools/hkinstall/tests/fat32w.rs` is an interoperability test, not the runtime engine. `kernel/src/fs/foreign.rs` contains a default-off, exclusive FAT12/16/32 mutation adapter. FAT12/16 now have LFN-aware file and directory mutations, but non-journaled writes, cross-parent moves, safe recovery/formatting, reference-OS acceptance, and Explorer/format UI remain incomplete; see AUD-007.

- **Source audit findings:** AUD-007 above; treat these as additional acceptance blockers and implement the listed fixes.

- Tracker claim: `complete`; result: `verified_virtual (read-only/opt-in gates; interop/writes pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lane 4; qualify each format independently before enabling writes.

- Recorded source: fat32w.rs

- **Implementation and acceptance:** Complete VFS/Explorer integration, cross-parent moves, recovery, formatting, writable UI; add fault and interoperability qualification. LFN-aware file and directory mutation coverage is now present for FAT12/16, but remains gated and unqualified.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 202 — FS-03 FAT32 (1.0 P1)

- **Resolved source and assessed gap:** The implementation is `kernel/src/pure/fat32w.rs`, integrated through `kernel/src/fs/foreign.rs` and `kernel/src/fs/mod.rs`; `tools/hkinstall/tests/fat32w.rs` exercises image interoperability. FAT32 VFS file mutations and LFN folder creation are present behind the default-off write gate, but do not establish crash recovery, flush/eject or Explorer acceptance. LFN directory creation has image and adapter coverage. Apply AUD-005, AUD-006, AUD-007 and AUD-010 before claiming production qualification.

- **Source audit findings:** AUD-005, AUD-006, AUD-007, AUD-010 above; treat these as additional acceptance blockers and implement the listed fixes.

- Tracker claim: `complete`; result: `verified_virtual (read-only/opt-in gates; interop/writes pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lane 4; qualify each format independently before enabling writes.

- Recorded source: fat32w.rs

- **Implementation and acceptance:** Qualify writable VFS, crash recovery, flush/eject and Explorer mutations; add broader long-name operation and reference-OS coverage.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 203 — FS-04 exFAT (2.0 P1)

- Tracker claim: `complete`; result: `verified_virtual (read-only/opt-in gates; interop/writes pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lane 4; qualify each format independently before enabling writes.

- Recorded source: foreignfs.rs

- **Implementation and acceptance:** Allocation bitmap, checksums, names, large files, reference interoperability.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 204 — FS-05 NTFS (2.0 P0)

- Tracker claim: `complete`; result: `verified_virtual (read-only/opt-in gates; interop/writes pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lane 4; qualify each format independently before enabling writes.

- Recorded source: I; P; E

- **Implementation and acceptance:** Full writable VFS, journal replay, ACL, ADS, sparse/compression, hibernation refusal; Windows validation.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 205 — FS-06 ext4 (2.0 P0)

- Tracker claim: `complete`; result: `verified_virtual (read-only/opt-in gates; interop/writes pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lane 4; qualify each format independently before enabling writes.

- Recorded source: I; P; E

- **Implementation and acceptance:** Production mount, JBD2, extents, ACL, xattrs, power-loss, e2fsck interoperability.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 206 — FS-07 Btrfs (3.0 P1)

- Tracker claim: `complete`; result: `verified_virtual (read-only/opt-in gates; interop/writes pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lane 4; qualify each format independently before enabling writes.

- Recorded source: I; P; E

- **Implementation and acceptance:** COW trees, checksums, subvolumes, compression, multi-device and recovery.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 207 — FS-08 XFS (3.0 P1)

- Tracker claim: `complete`; result: `verified_virtual (read-only/opt-in gates; interop/writes pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lane 4; qualify each format independently before enabling writes.

- Recorded source: I; P; E

- **Implementation and acceptance:** Allocation groups, log replay, B-tree roots, xfs_repair validation.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 208 — FS-09 APFS/HFS+ (3.0 P2)

- Tracker claim: `complete`; result: `verified_virtual (read-only/opt-in gates; interop/writes pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lane 4; qualify each format independently before enabling writes.

- **Implementation and acceptance:** Documented clean-room reader first, then safe writes if qualified.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 209 — G04-B

- Tracker claim: `complete`; result: `verified_virtual (read-only/opt-in gates; interop/writes pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lane 4; qualify each format independently before enabling writes.

- **Implementation and acceptance:** Deliver safe FAT/exFAT/NTFS/ext4 read/write progressively with dirty/hibernated read-only refusal, ACLs, checksums, journal replay, rollback, Windows/Linux reference interoperability and physical power-loss qualification. Preserve strict current opt-in experimental NTFS/ext4 safeguards; no production writes until independently validated.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 210 — G04-D

- Tracker claim: `complete`; result: `verified_virtual (read-only/opt-in gates; interop/writes pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lane 4; qualify each format independently before enabling writes.

- **Implementation and acceptance:** Evaluate existing `ext4/`, [e2fsprogs](https://git.kernel.org/pub/scm/fs/ext2/e2fsprogs.git/), [ntfs-3g](https://github.com/tuxera/ntfs-3g) and [exfatprogs](https://github.com/exfatprogs/exfatprogs) for source-porting/reference tests, not automatic native support; audit GPL and filesystem recovery semantics.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 211 — G07-B

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: Lane 4; qualify each format independently before enabling writes.

- Recorded notes: Reclassified from blocked to partial (Wave 4): Argon2id and RustCrypto AES/ChaCha20 KATs exist in kernel/src/pure/crypto.rs; disk encryption, TLS, and PQ primitives are engineering scope.

- **Implementation and acceptance:** Integrate disk encryption with integrity strategy and recovery keys, authenticated file encryption, Argon2id, TLS and vetted post-quantum primitives; test known-answer vectors, tampering, key rotation and recovery. Obtain independent review before security claims.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 212 — M2-D

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: Lane 4; qualify each format independently before enabling writes.

- Recorded notes: Reclassified from blocked to partial (Wave 4): HKFS2 and experimental ext4/NTFS journaled write foundations exist; full native R/W FS, backup, and recovery are engineering scope (see docs/SUBTICKETS.md Track 1).

- **Implementation and acceptance:** Expand safe filesystem writes, encryption, backup, transactional upgrades and recovery only after failure injection and Windows/Linux reference interoperability. Expand the application store with scheduled, signed, reversible updates.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 213 — NEW-CRYPT-01 HKCrypt

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: Lane 4; qualify each format independently before enabling writes.

- Recorded notes: Reclassified from blocked to partial (Wave 4): kernel/src/pure/crypto.rs software RustCrypto primitives exist; HKCrypt volume/file encryption is engineering scope.

- **Implementation and acceptance:** Shared block layer AES-XTS with independent integrity, Argon2id, secure RNG, redundant headers, recovery key and encrypted boot/swap. Never ship unqualified encryption; test tamper, wrong password, interrupted writes, recovery and key rotation.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 214 — NEW-FS-01 Remaining filesystem families

- Tracker claim: `complete`; result: `verified_virtual (read-only/opt-in gates; interop/writes pending)`. This is recorded evidence, not independent verification.

- Dependencies: Lane 4; qualify each format independently before enabling writes.

- **Implementation and acceptance:** Add ext2/ext3, UDF, ISO9660 reader, HFS+, APFS, ReFS, ZFS and F2FS as separate qualified drivers; ISO9660 mounted read-only. For writable formats implement allocation, directory operations, timestamps, ACL mapping, flush/recovery, format and repair; reference-tool round trips and power-cut tests. Keep unsupported features read-only.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 215 — DRV-01 Physical GPUs

- Tracker claim: `blocked`; result: `blocked_external`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: External blocker: requires unavailable physical Intel/AMD/NVIDIA GPU hardware for driver bring-up and qualification.

- **Implementation and acceptance:** PCI discovery, DRM-like resource API, command submission, DMA/IOMMU, GPU reset, signed firmware.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 216 — DRV-05 Wireless and Bluetooth

- Tracker claim: `blocked`; result: `blocked_external`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: External blocker: requires unavailable physical Wi-Fi and Bluetooth hardware adapters for driver bring-up and qualification.

- **Implementation and acceptance:** Wi-Fi WPA2/3, BLE/classic, pairing, A2DP/HFP, headset auto-switch, battery status.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 217 — DRV-07 Linux drivers (P0)

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Versioned source adaptation, GPL review, isolated driver hosts, DMA and IRQ contracts.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 218 — DRV-08 Windows drivers (P0)

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Independent NT driver ABI, IRP/PnP/power, IOMMU; no arbitrary foreign ring-0 execution.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 219 — G05-I

- Tracker claim: `blocked`; result: `blocked_external`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: External blocker: requires unavailable physical NVIDIA test GPU hardware.

- **Implementation and acceptance:** Select a pinned NVIDIA open-module revision and one supported test GPU. Inventory Linux interface dependencies, C toolchain/link requirements, exported symbol contracts, kernel thread/workqueue/timer/synchronization use, PCI, DMA and UVM needs. Compare a targeted HKOS adapter with a pinned Linux compatibility layer; port only necessary code under its actual license, preserving notices.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 220 — G05-K

- Tracker claim: `blocked`; result: `blocked_external`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: External blocker: requires unavailable physical NVIDIA GPU hardware and matching proprietary GSP firmware.

- **Implementation and acceptance:** Integrate the selected NVIDIA kernel component with the adapter, probe and initialize one GPU, load the matching GSP firmware where required, and test shutdown, suspend/resume, reset, device loss and recovery. Prevent DMA or interrupt activity after teardown and maintain software framebuffer fallback.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 221 — G05-L

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Build a separate Windows-driver compatibility track and broker it alongside the Linux-derived track. Specify WDM/KMDF contracts, resource isolation, signed-driver policy and supported versions; validate with a controlled test driver before vendor hardware drivers.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 222 — G05-N

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Where reusable code cannot meet requirements, implement HKOS-owned NT kernel, WDM and KMDF compatibility infrastructure for explicitly selected driver/framework versions: driver entry and unload, object/handle lifetime, device stacks and PnP, IRPs and completion/cancellation, synchronization/IRQL semantics, memory, DMA, interrupts, power and security. Test with controlled drivers and reference behavior before vendor drivers; track unsupported contracts and isolate crashes.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 223 — G09-C

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: Reclassified from blocked to partial (Wave 4): pure/kinetic_fx.rs and pure/glass.rs foundations exist; accelerated visual feedback is engineering scope (see docs/SUBTICKETS.md Track 5 & Track 7).

- **Implementation and acceptance:** GPU abstraction and accelerated Vulkan/OpenGL paths with explicit driver matrix; benchmark input latency, frame pacing, energy and memory on matched workloads.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 224 — G09-D

- Tracker claim: `complete`; result: `verified_virtual (clean-room .NET CLR/PAL and no-Wine DirectX/Vulkan/shader/frame-pacing contracts + upstream eval verified; physical GPU/Vulkan driver HIL pending)`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded source: kernel/src/lib.rs; kernel/src/pure/dotnet_compat.rs; kernel/src/pure/dx_compat.rs; tools/compatibility/DOTNET_DIRECTX_EVAL.md

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib -- dotnet_compat:: dx_compat::; cargo test --manifest-path kernel/Cargo.toml --locked --lib

- **Implementation and acceptance:** Evaluate [Mesa](https://gitlab.freedesktop.org/mesa/mesa), [Vulkan Loader](https://github.com/KhronosGroup/Vulkan-Loader), [FreeType](https://gitlab.freedesktop.org/freetype/freetype) and [HarfBuzz](https://github.com/harfbuzz/harfbuzz); they require platform, graphics and license integration, not direct drop-in use.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 225 — G13-E

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: Reclassified from blocked to partial (Wave 4): ELF64 loader and Linux syscall foundations exist; dynamic linker, libc, device nodes, and ioctls are engineering scope (see docs/SUBTICKETS.md Track 3).

- **Implementation and acceptance:** Implement the Linux user ABI needed by the selected NVIDIA user-space libraries: ELF loader, dynamic linker, libc, device nodes, relevant ioctls, memory mappings, threads and synchronization. Inventory exact calls from pinned components and differential-test them against their supported Linux environment.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 226 — G19-A

- Tracker claim: `complete`; result: `verified_virtual (clean-room .NET CLR/PAL and no-Wine DirectX/Vulkan/shader/frame-pacing contracts + upstream eval verified; physical GPU/Vulkan driver HIL pending)`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded source: kernel/src/lib.rs; kernel/src/pure/dotnet_compat.rs; kernel/src/pure/dx_compat.rs; tools/compatibility/DOTNET_DIRECTX_EVAL.md

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib -- dotnet_compat:: dx_compat::; cargo test --manifest-path kernel/Cargo.toml --locked --lib

- **Implementation and acceptance:** Support DirectX 9–12, DXGI, shaders, Vulkan/OpenGL, audio, controllers, launchers, shader cache, HDR/VRR, frame pacing, game mode, remote play and recording through tested components. Measure FPS, 1% lows, latency, quality, VRAM and power; distinguish generated frames.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 227 — G19-B

- Tracker claim: `complete`; result: `verified_virtual (clean-room .NET CLR/PAL and no-Wine DirectX/Vulkan/shader/frame-pacing contracts + upstream eval verified; physical GPU/Vulkan driver HIL pending)`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded source: kernel/src/lib.rs; kernel/src/pure/dotnet_compat.rs; kernel/src/pure/dx_compat.rs; tools/compatibility/DOTNET_DIRECTX_EVAL.md

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib -- dotnet_compat:: dx_compat::; cargo test --manifest-path kernel/Cargo.toml --locked --lib

- **Implementation and acceptance:** Assess [DXVK](https://github.com/doitsujin/dxvk), [vkd3d-proton](https://github.com/HansKristian-Work/vkd3d-proton) and [DirectX Shader Compiler](https://github.com/microsoft/DirectXShaderCompiler) component by component. DXVK/vkd3d commonly target Wine/Proton environments; no-Wine policy requires proving an independent HKOS-compatible build and auditing provenance/dependencies. Do not silently bundle Wine.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 228 — G19-C

- Tracker claim: `blocked`; result: `blocked_external`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: External blocker: requires unavailable physical NVIDIA GPU hardware, proprietary CUDA user-space runtime/toolkit, and NVIDIA vendor redistribution authorization.

- **Implementation and acceptance:** Deliver NVIDIA CUDA only on supported hardware with a tested driver, matching user-space runtime/toolkit, permissions and vendor redistribution terms; also assess AMD ROCm and Intel compute alternatives. Test real kernels and versions; translation or Linux driver code alone does not establish support.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 229 — G19-D

- Tracker claim: `complete`; result: `verified_virtual (clean-room .NET CLR/PAL and no-Wine DirectX/Vulkan/shader/frame-pacing contracts + upstream eval verified; physical GPU/Vulkan driver HIL pending)`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded source: kernel/src/lib.rs; kernel/src/pure/dotnet_compat.rs; kernel/src/pure/dx_compat.rs; tools/compatibility/DOTNET_DIRECTX_EVAL.md

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib -- dotnet_compat:: dx_compat::; cargo test --manifest-path kernel/Cargo.toml --locked --lib

- **Implementation and acceptance:** Prototype Direct3D over a native HKOS Vulkan stack only after the Windows personality supplies the needed interfaces. [DXVK](https://github.com/doitsujin/dxvk) targets Direct3D 8–11 and documents Wine integration; [vkd3d-proton](https://github.com/HansKristian-Work/vkd3d-proton) targets Direct3D 12 and has Wine-related build dependencies. Establish provenance and an independently supported no-Wine build before adoption. Mesa's [Zink](https://docs.mesa3d.org/drivers/zink.html) translates OpenGL to Vulkan; its D3D12 Gallium driver translates in the opposite direction and is not a Direct3D-to-Vulkan solution.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 230 — G19-E

- Tracker claim: `blocked`; result: `blocked_external`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: External blocker: requires unavailable physical NVIDIA GPU hardware and proprietary NVIDIA user-space/GSP firmware components.

- **Implementation and acceptance:** Prototype NVIDIA support only with a matched supported GPU, Linux-kernel compatibility/port, GSP firmware and matching NVIDIA user-space components. The [open GPU modules](https://github.com/NVIDIA/open-gpu-kernel-modules) are not a complete CUDA stack; establish licensing and redistribution separately, then test real compute kernels and device reset. Provide unsupported-device fallback.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 231 — G19-F

- Tracker claim: `blocked`; result: `blocked_external`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: External blocker: requires unavailable physical NVIDIA GPU hardware and proprietary NVIDIA user-space/CUDA toolkit.

- **Implementation and acceptance:** Match GPU, kernel driver, firmware, NVIDIA user-space driver and CUDA toolkit versions; verify the [CUDA compatibility guidance](https://docs.nvidia.com/deploy/cuda-compatibility/) and licensing. Test device enumeration, allocation, host/device copies, kernel execution, numerical correctness, error handling and multi-process isolation on real NVIDIA hardware. Report exact combinations and unsupported configurations.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 232 — G19-G

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Qualify OpenGL, Vulkan and DirectX translation separately from CUDA; exercise real games and graphics conformance suites with measured correctness, frame timing and crash recovery. No-Wine and native-execution constraints remain in force.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 233 — GAME-01 Graphics APIs

- Tracker claim: `complete`; result: `verified_virtual (clean-room .NET CLR/PAL and no-Wine DirectX/Vulkan/shader/frame-pacing contracts + upstream eval verified; physical GPU/Vulkan driver HIL pending)`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded source: kernel/src/lib.rs; kernel/src/pure/dotnet_compat.rs; kernel/src/pure/dx_compat.rs; tools/compatibility/DOTNET_DIRECTX_EVAL.md

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib -- dotnet_compat:: dx_compat::; cargo test --manifest-path kernel/Cargo.toml --locked --lib

- **Implementation and acceptance:** DirectDraw/D3D8/9 then D3D10/11/12, DXGI, shaders, Vulkan/OpenGL; benchmark each.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 234 — GAME-02 Input/audio

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded source: I; P; E

- Recorded notes: Reclassified from blocked to partial (Wave 4): input and audio foundations exist (3 linked code files); low-latency game input/audio pipeline is engineering scope.

- **Implementation and acceptance:** Raw Input, DirectInput, XInput, controllers, WASAPI, XAudio2, DirectSound, spatial audio.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 235 — GAME-03 Game runtime

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Steam, installers, shader cache, per-game profiles, DRM/anti-cheat only with authorization.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 236 — GAME-04 Gaming performance

- Tracker claim: `complete`; result: `verified_virtual (clean-room .NET CLR/PAL and no-Wine DirectX/Vulkan/shader/frame-pacing contracts + upstream eval verified; physical GPU/Vulkan driver HIL pending)`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded source: kernel/src/lib.rs; kernel/src/pure/dotnet_compat.rs; kernel/src/pure/dx_compat.rs; tools/compatibility/DOTNET_DIRECTX_EVAL.md

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib -- dotnet_compat:: dx_compat::; cargo test --manifest-path kernel/Cargo.toml --locked --lib

- **Implementation and acceptance:** Frame pacing, VRR/HDR, low-latency scheduling, GPU profiling, FPS and 1% lows.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 237 — LIN-02 ELF32 (2.0 P0)

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded source: linux_abi.rs

- Recorded notes: Reclassified from blocked to partial (Wave 4): ELF loader foundation exists (1 linked code file); ELF32/i386 compat execution is engineering scope (see docs/SUBTICKETS.md Track 3).

- **Implementation and acceptance:** i386 loader/syscall ABI, TLS, signal frames, 32-bit libs and fixtures.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 238 — LIN-03 GUI (2.0 P0)

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded source: ui/linux_apps.rs

- Recorded notes: Reclassified from blocked to partial (Wave 4): compositor/GUI foundation exists (1 linked code file); X11/Wayland Linux GUI bridge is engineering scope (see docs/SUBTICKETS.md Track 3 & Track 7).

- **Implementation and acceptance:** X11/Wayland, GTK/Qt, clipboard, fonts, OpenGL/Vulkan, mixed GUI workloads.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 239 — M2-A

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: Reclassified from blocked to partial (Wave 4): PE/ELF/hkpkg foundations exist; expanding Windows/Linux/.NET app coverage is engineering scope (see docs/SUBTICKETS.md Tracks 2-4).

- **Implementation and acceptance:** Expand tested Windows GUI/CLI apps, PE32/PE32+, MSI and .NET versions, and Linux distribution/package coverage; extend API conformance, graphics, audio and service support from real failures.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 240 — M2-B

- Tracker claim: `blocked`; result: `blocked_external`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: External blocker: requires unavailable physical Wi-Fi, Bluetooth, printer, and camera hardware for driver qualification.

- **Implementation and acceptance:** Add more PC device drivers, Wi-Fi, Bluetooth, audio, printer/camera support, safe hotplug, power management and wider firmware/monitor support. Introduce Linux-derived source driver adapters and independently developed compatibility contracts when needed; test per-device ownership and DMA isolation.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 241 — M2-C

- Tracker claim: `blocked`; result: `blocked_external`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: External blocker: requires unavailable physical accelerated GPU hardware for hardware qualification.

- **Implementation and acceptance:** Expand beyond the mandatory M1 shell baseline: qualify additional accelerated graphics hardware, advanced compositor effects, accessibility/localization coverage, touch/tablet devices, deeper application session restore and low-resource optimizations; measure real latency and usability.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 242 — M2-E

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Expand the scoped optional M1 shell intelligence into stronger development workflows and a broader AI assistant with local inference where feasible, user consent, provider-key protection, scoped actions and cost controls.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 243 — M3-A

- Tracker claim: `blocked`; result: `blocked_external`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: External blocker: requires unavailable physical ARM64 PC/tablet and Intel/Apple-silicon Mac hardware for qualification.

- **Implementation and acceptance:** Qualify ARM64 PCs/tablets and separately Intel/Apple-silicon Macs; add user-mode cross-architecture translation where tested. List supported CPUs, devices and translated applications.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 244 — M3-B

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Extend Linux driver API compatibility and independently implement NT/WDM/KMDF contracts for selected versions and devices, with broker arbitration, DMA/IOMMU and crash containment. Support parallel driver families for different devices; do not promise arbitrary drivers.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 245 — M3-C

- Tracker claim: `complete`; result: `verified_virtual (clean-room .NET CLR/PAL and no-Wine DirectX/Vulkan/shader/frame-pacing contracts + upstream eval verified; physical GPU/Vulkan driver HIL pending)`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded source: kernel/src/lib.rs; kernel/src/pure/dotnet_compat.rs; kernel/src/pure/dx_compat.rs; tools/compatibility/DOTNET_DIRECTX_EVAL.md

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib -- dotnet_compat:: dx_compat::; cargo test --manifest-path kernel/Cargo.toml --locked --lib

- **Implementation and acceptance:** Qualify Vulkan/OpenGL, DirectX paths that meet the no-Wine requirement, games and controllers on selected GPUs. Test real titles, shaders, frame pacing and recovery; report unsupported anti-cheat or DRM accurately.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 246 — PKG-03 Universal installer

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: Reclassified from blocked to partial (Wave 4): kernel/src/pure/installer.rs and hkpkg.rs foundations exist; universal installer orchestration is engineering scope.

- **Implementation and acceptance:** Format-specific trust, dependency resolution, isolation, package lifecycle; do not just extract.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 247 — WIN-06 Registry/COM (2.0 P0)

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Registry ACL/persistence, COM/OLE/RPC, services, MSI, shell/common controls.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 248 — WIN-07 .NET (2.0 P0)

- Tracker claim: `complete`; result: `verified_virtual (clean-room .NET CLR/PAL and no-Wine DirectX/Vulkan/shader/frame-pacing contracts + upstream eval verified; physical GPU/Vulkan driver HIL pending)`. This is recorded evidence, not independent verification.

- Dependencies: Initial release gates; individual hardware and application qualification.

- Recorded source: kernel/src/lib.rs; kernel/src/pure/dotnet_compat.rs; kernel/src/pure/dx_compat.rs; tools/compatibility/DOTNET_DIRECTX_EVAL.md

- Recorded tests: cargo test --manifest-path kernel/Cargo.toml --locked --lib -- dotnet_compat:: dx_compat::; cargo test --manifest-path kernel/Cargo.toml --locked --lib

- **Implementation and acceptance:** Port CoreCLR PAL/JIT/GC; Framework separate; WinForms/WPF, ASP.NET and SDK tests.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 249 — ACE-01 Compute orchestration (P1)

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded source: I; P; E

- **Implementation and acceptance:** Discover CPU/GPU/NPU/FPGA, capability registry, task graph, measured dispatch costs.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 250 — ACE-02 Adaptive performance (P1)

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded source: sched.rs

- **Implementation and acceptance:** Tickless/event-driven, zero-copy, affinity, thermal/energy policies, PGO/LTO benchmarks.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 251 — AI-01 HKIntelligence (P1)

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Optional local/cloud/hybrid assistant, user API keys, consent, no privileged autonomous kernel changes.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 252 — DEV-01 Native SDK (P1)

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded source: I; P; E

- **Implementation and acceptance:** Stable SDK, compiler/debugger, docs, graphics/compute/security APIs, scientific studio.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 253 — FAB-01 Private Compute Fabric (P2)

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Authenticated nodes, encrypted jobs, resource policy, failure recovery and metering.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 254 — G15-A

- Tracker claim: `blocked`; result: `blocked_external`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: External blocker: requires unavailable physical Apple-silicon Mac hardware for boot and driver bring-up.

- **Implementation and acceptance:** Separate Apple silicon hardware boot/driver port from Darwin/Mach-O application compatibility. Implement documented interfaces and legal framework reimplementations; test Intel Mac and Apple silicon models individually. No proprietary framework redistribution.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 255 — G15-B

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Implement explicit cross-architecture translation/emulation where needed with atomics, memory-order, SIMD, JIT, exceptions, TLS and performance tests; label translation instead of claiming native execution.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 256 — G15-C

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Evaluate [LLVM](https://github.com/llvm/llvm-project) and [QEMU](https://github.com/qemu/qemu) for permitted compiler/translation research; investigate platform boot documentation and licensing before use.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 257 — G15-D

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Investigate [FEXCore](https://github.com/FEX-Emu/FEX/blob/main/FEXCore/Readme.md) for user-mode x86-64 to ARM64 translation. It targets AArch64 and user mode; it is not a kernel-driver translator or a ready HKOS port. Test memory ordering, faults, atomics, SIMD and JIT security before claiming a binary works.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 258 — G20-A

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Implement typed task graph, buffer ownership, CPU/GPU/NPU discovery, capability negotiation, deadlines/cancellation, cost/energy/transfer model, isolation and deterministic fallback; verify numerical equivalence, device loss and quotas.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 259 — G20-B

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Evaluate [OpenCL ICD Loader](https://github.com/KhronosGroup/OpenCL-ICD-Loader), [oneAPI Level Zero](https://github.com/oneapi-src/level-zero) and [ONNX Runtime](https://github.com/microsoft/onnxruntime); backends require actual drivers and independent licensing validation.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 260 — G20-C

- Tracker claim: `blocked`; result: `blocked_external`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: External blocker: requires unavailable physical NVIDIA GPU hardware and proprietary CUDA runtime/toolkit.

- **Implementation and acceptance:** Connect the qualified CUDA path to the compute scheduler with resource limits, cancellation, device-loss handling and CPU fallback; independently validate results and benchmark end-to-end transfer costs.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 261 — G21-A

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Implement state-vector reference plus appropriate stabilizer, sparse, tensor or decision-diagram backends, circuit IR, measurement/noise, seeded sampling, resource budgets and exact/approximate labels. Compare Bell/GHZ/QFT and random circuits to independent references; no fabricated advantage.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 262 — G21-B

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Evaluate [Qiskit Aer](https://github.com/Qiskit/qiskit-aer), [Stim](https://github.com/quantumlib/Stim) and [QuEST](https://github.com/QuEST-Kit/QuEST) for host and HKOS portability, licenses and benchmark baselines.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 263 — G22-A

- Tracker claim: `blocked`; result: `blocked_external`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: External blocker: requires unavailable physical QPU hardware access and external quantum provider authorization/credentials.

- **Implementation and acceptance:** Provide optional classical provider adapters, authenticated jobs, topology/calibration, transpilation, shot limits, cancellation, cost approval, simulator fallback and provenance. No paid job without explicit approval; no claim that desktop code runs on qubits.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 264 — G22-B

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Evaluate [Qiskit](https://github.com/Qiskit/qiskit) and provider SDKs; test mock provider first and real hardware only with authorization.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 265 — G23-A

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Implement opt-in authenticated pairing, encrypted transport, trust groups, sandboxed workers, signed tasks, quotas, cancellation, retry/checkpoint, scoped caches and revocation. Test hostile peer, network loss and verified results.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 266 — G23-B

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Compare local and remote performance including transfer/verification/energy; never represent remote RAM as local RAM. Evaluate [Wasmtime](https://github.com/bytecodealliance/wasmtime) and [libp2p](https://github.com/libp2p) for portable sandbox/transport with security review.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 267 — G24-A

- Tracker claim: `blocked`; result: `blocked_external`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: External blocker: requires unavailable physical Android device hardware for companion pairing, battery, and thermal qualification.

- **Implementation and acceptance:** Implement Android companion with visible consent, foreground restrictions, charging/Wi-Fi/battery/thermal controls, file/clipboard permission and immediate revoke; test lifecycle, loss and abuse.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 268 — G24-B

- Tracker claim: `blocked`; result: `blocked_external`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: External blocker: requires unavailable physical iOS/macOS hardware and proprietary Apple Xcode code-signing credentials.

- **Implementation and acceptance:** Scope iOS functionality to platform-approved execution and separate macOS/Xcode signing; no rooting/jailbreaking or automatic process migration. Evaluate [Android NDK](https://github.com/android/ndk) and portable WASM runtimes.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 269 — G25-A

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Deliver notebook, terminal, SDK examples, visual circuit editor, experiment runner, plots, proof tooling, profiling, fabric manager and provenance; test complete reproducible workflows and accessibility.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 270 — G25-B

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Evaluate [JupyterLab](https://github.com/jupyterlab/jupyterlab), [Code OSS](https://github.com/microsoft/vscode), [Lean](https://github.com/leanprover/lean4) and [Jupyter kernels](https://github.com/jupyter/jupyter_client), including trademark and runtime dependencies.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 271 — M3-D

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Deliver broader developer runtimes, containers/sandboxes, mature accessibility, administration, enterprise security and resilient upgrades. Continue expanding validated Windows/Linux applications.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 272 — M4-A

- Tracker claim: `blocked`; result: `blocked_external`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: External blocker: requires unavailable physical NVIDIA GPU hardware and proprietary CUDA user-space/toolkit.

- **Implementation and acceptance:** Qualify NVIDIA CUDA using matching supported GPUs, kernel/firmware/user-space/toolkit versions and genuine compute workloads; assess AMD/Intel compute backends with the same rigor. CUDA can ship earlier if safely completed, but is not an M1 blocker.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 273 — M4-B

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Deliver advanced universal compute, private fabric, phone integration and scientific/quantum tools where their dependencies and security models are proven. Keep optional paid providers opt-in and obtain approval for billable work.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 274 — M4-C

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Expand hardware, games and driver coverage, production-grade multi-device management, reproducible benchmarks and long-term support. Integrate research results only after independent validation and controlled upgrades.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 275 — MAC-01 Mach-O/Darwin (P0)

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** x86-64 loader, Mach IPC, BSD syscalls, dyld, Objective-C/Swift; original fixtures.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 276 — MAC-02 Frameworks (P1)

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Foundation, AppKit, CoreGraphics/Text/Audio, Metal; no unauthorized redistribution.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 277 — MAC-03 Architecture (P1)

- Tracker claim: `blocked`; result: `blocked_external`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: External blocker: requires unavailable physical ARM64/Apple-silicon Mac hardware for architecture qualification.

- **Implementation and acceptance:** ARM64 port and universal binaries; ARM-only apps on x86 require translation, separately labeled.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 278 — MATH-01 HKMath (P1)

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** BLAS/tensors/FFT/sparse/optimization, SIMD/GPU backends, precision and reference tests.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 279 — NEW-POOL-01 HKFS2 multi-device pools

- Tracker claim: `complete`; result: `partial`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to partial (Wave 4): HKFS2 single-device persistence exists in kernel/src/pure/hkfs2.rs; multi-device pooling is engineering scope (see docs/SUBTICKETS.md Track 1).

- **Implementation and acceptance:** Persistent device UUIDs, mixed HDD/SSD/NVMe/USB, cross-device extents, two-copy redundancy by default, degraded read, rebuild, scrub, safe add/remove/rebalance; UI health/capacity. Test loss of each device and interrupted rebuild; no silent redundancy downgrade.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 280 — Q-01 Virtual QPU (P1)

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** State vector, stabilizer, tensor networks, noisy circuits; CPU/GPU backends, reproducibility.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 281 — Q-02 Physical QPU (P1)

- Tracker claim: `blocked`; result: `blocked_external`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: External blocker: requires unavailable physical QPU hardware and external vendor/provider authorization.

- **Implementation and acceptance:** Provider adapters, circuit IR, job queue, calibration, quotas, error mitigation and consent.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 282 — Q-03 Hybrid compute (P1)

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Classical optimizer + quantum subroutine, measured end-to-end latency/cost/accuracy.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 283 — Q-04 Quantum SDK/UI (P1)

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Circuit editor, resource estimates, backend selector, job results and provenance.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 284 — Q-05 Post-quantum security (P1)

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Standardized ML-KEM/ML-DSA integration, crypto agility, migration and known-answer tests.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 285 — UX-08 Cross-device (P2)

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Qualified core; explicit resource and privacy boundaries.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Phone file sharing, discovery, optional accounts/chat/meetings, privacy and permissions.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 286 — R-01 Simulation research (R)

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Independent; never blocks first release.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Adaptive representations, circuit partitioning, qudits, tensor compression; compare to best baselines.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 287 — R-02 Math discovery (R)

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Independent; never blocks first release.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** AI-assisted algorithm discovery, adaptive precision, symbolic proofs, independent reproduction.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 288 — R-03 Kernel research (R)

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Independent; never blocks first release.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Predictive scheduling, heterogeneous graphs, energy-aware execution; deterministic fallback.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 289 — R-04 Quantum advantage (R)

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Independent; never blocks first release.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Compare best classical method vs simulator vs physical QPU, include transfer, noise, cost and uncertainty.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 290 — R01-A

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Independent; never blocks first release.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Symbolic/functional states: exact small-circuit equivalence and scaling versus relevant references.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 291 — R02-A

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Independent; never blocks first release.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Implicit entanglement/interference and adaptive qudits: formal semantics or stated error bounds.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 292 — R03-A

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Independent; never blocks first release.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Hybrid tensor/sparse/neural/decision representations: include conversion, approximation and worst-case growth.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 293 — R04-A

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Independent; never blocks first release.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Lazy computation/dequantization: end-to-end complexity including input/output and sampling.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 294 — R05-A

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Independent; never blocks first release.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** New primitives/geometric computation: formal semantics, reference interpreter, independent reproduction.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 295 — R06-A

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Independent; never blocks first release.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Cross-workload reuse/compiler: prove purity, isolation and invalidation; measure net benefit.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 296 — R07-A

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Independent; never blocks first release.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Quantum-inspired optimization: compare strong classical baselines at equal quality and latency.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 297 — R08-A

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Independent; never blocks first release.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Cryptographic research: public/synthetic vectors, peer review and independent cryptanalysis before production proposals.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 298 — R09-A

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Independent; never blocks first release.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Theorem discovery: machine-check proofs where feasible, independent expert review and novelty search.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 299 — R10-A

- Tracker claim: `complete`; result: `open`. This is recorded evidence, not independent verification.

- Dependencies: Independent; never blocks first release.

- Recorded notes: Reclassified from blocked to open (Wave 4): engineering, open-source porting, evaluation, or research workload with no external hardware/proprietary/vendor blocker.

- **Implementation and acceptance:** Promote only independently validated improvements through versioned, signed, optional modules with resource limits, security/performance gates and rollback. Research never blocks milestone 1.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 024 — M1-A6 High priority: live boot terminal

- Tracker: verification-only item; absent from the 291-entry active register.

- **Implementation and acceptance:** Keep the branded boot screen, floating subsystem icons and real progress bar visible, and add an embedded, MS-DOS-inspired scrolling text panel directly beneath the progress bar. On typical screens target approximately two-thirds of screen width, centered and fully inside the display; adapt height, font, wrapping and margins for smaller resolutions so no content extends below the screen. Offer a legible high-contrast and accessible presentation.

- **Remaining verification:** Repeat low-resolution and physical display acceptance under 027.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 025 — M1-A7 High priority: truthful live events

- Tracker: verification-only item; absent from the 291-entry active register.

- **Implementation and acceptance:** Feed the panel from actual boot, initialization, device detection, test, warning and error events as they occur, including early events buffered before the framebuffer is ready. Preserve event order, associate events with real subsystems and show status without fabricating output, delays or success. Keep a bounded log buffer, handle concurrent producers without blocking boot, and preserve the serial/diagnostic output path. Redact passwords, keys and other secrets.

- **Remaining verification:** Verify current concurrency, drop accounting and redaction; loader output remains serial-only.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 035 — G02-E

- Tracker: verification-only item; absent from the 291-entry active register.

- **Implementation and acceptance:** Roll back process registration, handles, threads and address-space resources when `fork` or channel creation fails; fault-inject every allocation and invalid output pointer, then verify table counts and frame counts return to baseline. Evidence: `kernel/src/process.rs` and `kernel/src/syscall.rs`.

- **Remaining verification:** Run fresh fault injection for every allocation and output pointer; extend coverage if missing.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 040 — G03-E

- Tracker: verification-only item; absent from the 291-entry active register.

- **Implementation and acceptance:** Propagate file-page writeback and quota errors through `MSYNC` and unmap; retain dirty data on failure. Specify whether sync means cache flush or durable storage and use the latter only after the filesystem transaction and block flush succeed. Inject disk-full, load and quota failures and verify contents after reboot. Evidence: `kernel/src/mm/vmm.rs` and `kernel/src/mm/page_cache.rs`.

- **Remaining verification:** Verify disk-full and durable reboot semantics; forced teardown limitation remains.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 044 — G04-E

- Tracker: verification-only item; absent from the 291-entry active register.

- **Implementation and acceptance:** Move synchronized-file bookkeeping to successful commit boundaries and make HKFS2 commit failures recoverable or explicitly poison the session until remount/recovery. Fault-inject every data, journal, metadata and flush step; after retry or reopen verify acknowledged changes and filesystem consistency. Evidence: `kernel/src/fs/persist.rs` and `kernel/src/pure/hkfs2.rs`.

- **Remaining verification:** Repeat commit fault matrix on current baseline.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 045 — G04-F

- Tracker: verification-only item; absent from the 291-entry active register.

- **Implementation and acceptance:** Make quota accounting decrease on truncation and removal and charge the actual file owner consistently; test truncate, growth, unlink, restart and failed operations. Evidence: `kernel/src/fs/mod.rs`.

- **Remaining verification:** Repeat truncation, restart and failed-operation tests; trash intentionally retains charge.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 046 — G04-G

- Tracker: verification-only item; absent from the 291-entry active register.

- **Implementation and acceptance:** Enforce caller traversal/read permissions for indexing and search and explicit ownership/authorization for snapshot creation, enumeration and restore; revalidate targets during restore. Add cross-user confidentiality and unauthorized mutation tests. Evidence: `kernel/src/syscall.rs`, `kernel/src/fs/mod.rs`, `kernel/src/fs/persist.rs`.

- **Remaining verification:** Verify restore target revalidation and cross-user mutation coverage.

- Audit status: individual implementation and current test evidence not yet fully verified.

### 089 — M1-A5

- Tracker: verification-only item; absent from the 291-entry active register.

- **Implementation and acceptance:** Offer clean shutdown and reboot. Expose suspend only after it is actually working on the stated machines; do not present hibernation or fast restore as operational until tested.

- **Remaining verification:** Requalify shutdown/reboot and refusal paths; inspect current suspend exposure against hardware evidence.

- Audit status: individual implementation and current test evidence not yet fully verified.

## Additional verification-only obligations

Original verification-only entries and their acceptance criteria are reproduced below. Historical review notes are not fresh verification.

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
