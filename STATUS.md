<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# Implementation status

## ISO9660 / Joliet / Rock Ridge reader and VFS integration - 2027-01-02

- Added a bounded pure ISO9660 reader in `kernel/src/pure/iso9660.rs` that scans primary/supplementary descriptors with a tolerated truncation/legacy fallback, prefers the Rock Ridge PVD tree (`SP`/`CE` continuations, `NM`, `PX`, `SL`, `TF`, relocation `CL`/`PL`/`RE`) over Joliet when present, and falls back to Joliet UTF-16BE or plain ISO names. Files are exposed as lazy extent mappings supporting multi-extent segments; no image bytes are loaded during mount.
- Optical media detected by the AHCI/SATAPI driver or block layer now report `MediumKind::Optical`. Whole-disk and MBR-partition ISO volumes mount read-only at `/mnt/dvd`, `/mnt/dvd2`, ... or `/mnt/diskDpN` with stable `iso:` identities, real capacity/usage accounting, and honest `ISO9660 (Rock Ridge)/ISO9660 (Joliet)/ISO9660` labels. Malformed media registers an unmounted `ISO9660 (invalid)` volume; failed tree publication registers `ISO9660 (unmounted)`.
- VFS reads for ISO nodes go through `read_iso_mapping`, including `read_all`/`read_range`/`read_at_node`, open handles, page-cache `read_node`, mmap faults, and controlled copy exports. Read-only enforcement rejects writes, creation, mkdir, rename, remove, and symlinks; detached media invalidates open handles and returns I/O errors instead of cached data. Explorer properties use the real ISO filesystem kind, and Explorer/Disk Manager/This PC show the optical medium and ISO read-only description.
- Evidence: pure ISO reader tests **7 passed, 0 failed**; host kernel regressions **35 passed, 0 failed** including 5 ISO integration tests (Rock Ridge precedence/metadata/symlink/multi-extent reads/properties/read-only/copy, Joliet and legacy multi-optical mounts, invalid media honesty, MBR partition-relative mount plus detach invalidation, lazy page-cache/mmap reads and I/O failures). Full kernel library tests **1005 passed, 0 failed, 2 ignored**; freestanding `cargo check --manifest-path kernel/Cargo.toml --target x86_64-unknown-none` passed.
- QEMU was not available on PATH, so boot/optical-disc boot acceptance and interactive Explorer/Disk Manager UI checks were not run. No kernel ISO write or format support is claimed.

## FAT VFAT long-name mutation follow-up - 2027-01-01

- FAT12/16 now decode validated VFAT long names for lookup/listing and support long-name file create, replace, append, truncate, rename, and delete. Legacy directory create, rename (including non-empty directories), and empty-directory delete now also handle long names. FAT32 `add_dir` and its foreign-volume mkdir adapter now publish directory LFNs before the short entry. LFN directory deletion validates `.`/`..`, rejects non-empty directories, tombstones entries before releasing clusters, and retains short-alias fallback for malformed LFN sequences.
- FAT VFS renames touching foreign mounts now refuse unsupported cross-parent/cross-volume moves instead of reporting a RAM-only move. FAT mutations remain experimental, default-off, exclusive, and non-journaled; an I/O error quarantines the volume.
- Evidence: FAT writer regression selection **21 passed**; foreign FAT VFS default-read-only/quarantine regression **1 passed**. The latter was run offline without `--locked` because the checked-in regression lockfile is stale; generated lockfile changes were removed afterward.
- Long-name Explorer folder creation now has adapter and image-level coverage, but Explorer interaction itself was not run. FAT crash recovery, reference-tool interoperability, power-loss/physical testing, and format UI remain unqualified or unimplemented; this change does not qualify production writes.

## HKFS2 transfer and revision-2 qualification — 2027-01-01

- Persistent single-file and directory VFS copies now reserve owner quota and stage under the root-protected HKFS2 copy area. Clean lazy HKFS2 sources copy blockwise without loading the source into the VFS heap; staged blocks are read back before publication. Journaled HKFS2 rename publishes the completed file/tree; single-file publication can atomically replace an existing file, while no-replace copies still refuse collisions. Abandoned staging trees are cleaned during mount recovery. Cancellation or source changes discard the unpublished stage.
- Extended revision-2 COW publication has a write/flush failure-boundary regression using separate volatile and durable mock-device state. Recovery is checked after every injected boundary and is required to remain read-only.
- Evidence: focused HKFS2 kernel tests **67 passed, 0 failed**; full kernel-regression tests **26 passed, 0 failed**. The storage-backed tests cover single-file overwrite/no-replace and a >5 MiB double-indirect directory copy while the source remains lazy; they check quota/mode/data across remount and inject cancellation plus data-commit and publication-commit failures. Durable-device transfer tests inject every copy flush failure before and after mock durability, a mid-commit write failure after partial writes, and a full mock HKFS2 test volume. Simulated power-loss recovery checks source integrity, absent-or-complete destination publication, restored owner quota, staging cleanup, and second remounts. A separate regression injects a source read failure after partial staging and verifies no destination is published, quota is restored, and the source remains intact after remount.
- Commit errors retain intent for unchanged retry. These deterministic mock-device regressions are not physical power-cut evidence and do not qualify physical >RAM transfers, physical disk-full/disconnect behavior, or reference-OS interoperability.
- Extended revision-2 now has a strict two-member COW commit transport. It keeps per-member header identity while requiring matching pool/generation/root/geometry/features, uses the pool UUID for the opt-in mirrored extent-tree namespace, and reports failure unless both members complete each write and flush. Injected failure at every member write/flush boundary recovered a valid old or new tree after simulated power loss; divergent data pages and unknown incompatible features fail closed.
- Revision-2 ownership metadata now has a feature-gated header root, bounded page codec, COW ownership-tree builder for leaf and internal nodes, and bounded physical-block owner lookup. Recovery and publication audit both trees together, require complete non-overlapping coverage of usable blocks, and verify that every tree page is owned as metadata. A bounded metadata-only rebuild reserves replacement pages from audited free space and publishes both new roots in one generation; file data and ownership assignments remain unchanged.
- Read-only revision-2 inspection now checks both header generations and their trees, reports audited free space, and fails on I/O rather than treating it as a corrupt-generation fallback. Primary storage status and secondary-volume discovery/Disk Manager show the selected generation, checked/degraded/unsupported/invalid state, and cached free space; a read-only device adapter refuses writes and flushes. A GPT-image regression verifies healthy and degraded fallback labels, selected generation, and audited free-space query for a discovered, unmounted volume, with no discovery writes. No extended volume is mounted.
- The two-index rebuild now has volatile/durable fault injection at both metadata-page writes, the metadata flush, alternate-header publication, and final flush, including flush errors reported before and after durability. Simulated power loss must recover and audit either the complete old or complete new generation.
- A multi-level ownership rebuild regression preserves 130 file-owned blocks, rebuilds both indexes across several tree pages, and verifies exact free-space and metadata accounting.
- Evidence for this increment: HKFS2 revision-2 extension tests **27 passed, 0 failed**, full kernel-regression tests **29 passed, 0 failed**, and freestanding `cargo check --manifest-path kernel/Cargo.toml --target x86_64-unknown-none` passed. Existing member-scoped revision-2 headers remain compatible with an absent ownership feature.
- Revision-2 remains unmounted and experimental: filesystem namespace/data-tree semantics, general mutations, recovery repair, production durability, formatting, and full storage UI actions remain absent. These mock-device results are not physical power-cut or interoperability qualification.

## Blank-only formatter safety — 2027-01-01

- FAT12/16/32, exFAT, and ext4 formatter entry points now scan the entire bounded target and abort before the first write if any read fails or any byte is nonzero. Tests verify dirty and unreadable targets remain byte-for-byte unchanged.
- FAT formatting now validates cluster-count geometry before writes, selects FAT type from actual cluster geometry when not forced, writes standard FAT32 FSInfo/backup boot metadata, and avoids allocating/writing zero-filled FAT tails already proven blank.
- exFAT formatting now checks all on-disk field widths and refuses a bitmap that cannot fit in its currently supported single cluster. The ext4 formatter is bounded to its single-group layout and checks block/volume geometry before scanning.
- Targeted scan-safety tests: **3 passed, 0 failed**; formatter/round-trip and geometry tests: **8 passed, 0 failed**. The disk-format script's nine filesystem/image groups: **175 passed, 0 failed, 2 ignored**. Its final kernel-regressions selector could not run because `tools/kernel-regressions/Cargo.lock` needs an update while the script passes `--locked`; the aggregate script therefore did not complete successfully. Freestanding kernel check passed.
- No format UI, reference-tool interoperability, power-cut qualification, or physical-drive test was performed. NTFS, ext2, and ext3 formatting remain unimplemented; ext4 remains experimental and unqualified.

## Compatibility audit — 2026-12-29

- Win64 registry open/create now release allocated key handles when required output writes fail; `RegCreateKeyEx` also accepts its optional disposition pointer as null.
- Win64 `RegFlushKey` now serializes and publishes the hive before syncing the mounted persistent filesystem, and reports serialization/write failures instead of claiming an unperformed flush succeeded.
- Win64 registry query/enumeration handlers now enforce the documented required data-size pointer and null reserved arguments while allowing optional type-output pointers.
- Win64 `RegQueryValueExA` now converts `REG_MULTI_SZ` data to the ANSI/UTF-8 byte representation used by other A registry queries while preserving embedded and trailing list separators.
- `REG_MULTI_SZ` conversion now rejects odd-length UTF-16 data and has focused pure tests for preserved delimiters and malformed input.
- Fresh host baseline: kernel library **919 passed, 0 failed, 2 ignored** after the compatibility changes.
- Kernel regressions: **20 passed, 0 failed** after repairing the kernel-regression scheduler mock's `spawn_user_with_gs` signature to match the real scheduler API.
- Targeted compatibility profile tests: **10 passed, 0 failed**.
- Added Win32 NT fixed-base region-span/decommit helpers and host unit coverage for aligned fixed bases, sizes, and overflow limits.
- Cabinet FDI entry points no longer return synthetic handles or success values: unsupported callback extraction returns null/failure and `Win32Error=127` instead of false success.
- 64-bit FDI extraction now refuses to report success after header-only recognition. Memory-resource notification and threadpool timer creation APIs return `ERROR_NOT_SUPPORTED` instead of synthetic handles.
- Win32 NT virtual-memory dispatch now supports fixed-address reservation/commit, decommit, and aligned region handling instead of treating every nonzero fixed allocation as success/failure-only behavior.
- PE32 and ELF32 compatibility profiles were stale: loader support exists for both in `process::spawn_native`; profiles now report `Partial` and name the remaining full-syscall/Wow64 compatibility gaps.
- Windows API documentation no longer claims threads, sections, exception dispatch, DLL resolution, COM, or GDI/DC support are absent when partial implementations exist. These remain compatibility subsets, not universal runtime claims.
- Follow-up false-success cleanup: unimplemented MSVCRT/UCRT functions (including sorting, tokenization, time conversion, stdio, and math placeholders) now fall through to the explicit unsupported-import path and are excluded from `GetProcAddress` capability reporting instead of returning fabricated zero values.
- MSVC thread-local atexit registration and CRT exception-dispatch exports no longer report success or a fabricated handler disposition without performing registration/unwinding; they now use the explicit unsupported path and are excluded from capability reporting. The freestanding kernel check passes; guest exception behavior was not run.
- MSVC CRT stream errors now persist across failed/short reads and writes, `ferror` reports the flag, and `clearerr` clears it alongside EOF; formatted and string writes no longer report full success after a short write, while `fwrite` returns its actual complete-element count. The freestanding kernel check passes; guest stdio error behavior was not run.
- MSVC CRT `fflush` now validates explicit stream handles and discards prefetched input bytes for a valid buffered stream; `fflush(NULL)` remains a no-op because output is written directly rather than buffered. Failed stream-buffer updates set the stream error indicator. The freestanding kernel check passes; guest stdio behavior was not run.
- MSVC `_wcserror_s` now formats the requested error number, reports invalid arguments and insufficient capacity with errno results, and no longer discards output-buffer failures; its messages share the existing `strerror` mapping. The freestanding kernel check passes; guest CRT behavior was not run.
- Win64 volume-information and Shlwapi path mutators now check output-buffer capacity and propagate copy faults instead of returning success after a failed string write; a source scan found no remaining discarded `put_str` results in Windows/CRT dispatch files. The freestanding kernel check passes; guest API behavior was not run.
- Win64 and PE32 `EndPaint` now require a matching active `BeginPaint` HDC; `ReleaseDC` validates and releases acquired window-DC references rather than always succeeding. Failed `BeginPaint` output writes roll back the active paint state. The focused GUI lifetime test passes **1/1**, and the freestanding kernel check passes; guest GUI behavior was not run.
- Win64 GDI text output no longer reports success for invalid or unrenderable HDCs; text measurement, metrics, `DrawText` (including `DT_CALCRECT`), and `GetDeviceCaps` validate the target, and `ExtTextOut` rejects unsupported options/spacing. Text drawing supports window- and bitmap-backed DCs. The freestanding kernel check passes; guest GDI behavior was not run.
- Win64 GDI `SetPixel` and `SetPixelV` now fail for invalid DCs and coordinates outside the backing surface rather than reporting success; the GDI model test covers success, invalid handles, and out-of-bounds coordinates.
- Win64 GDI `SetBkMode` now accepts only `TRANSPARENT`/`OPAQUE`, validates the DC target, and preserves state on invalid mode values; the GUI model regression covers transitions and rejection.
- Win64 GDI `MoveToEx` now accepts its optional null previous-position pointer and propagates failures when writing a supplied output point instead of discarding the second coordinate write.
- GDI mode setters that had no state or rendering effect (`SetTextAlign`, `SetMapMode`, `SetStretchBltMode`, and `SetROP2`) no longer return ambiguous zero values or appear implemented through `GetProcAddress`; `GdiFlush` remains available because rendering is synchronous.
- `CreateDIBSection` no longer returns an unrelated heap pointer and bitmap handle as if they shared pixels; until shared backing is implemented, the import is explicitly unsupported and excluded from capability reporting.
- GDI `CreatePen` now creates only solid and null pens supported by the renderer; unsupported styles and widths outside the renderer limit fail rather than being silently turned into solid pens.
- MSVC CRT file and locale locks now have recursive ownership, wait for competing threads, reject unowned unlocks, and release abandoned ownership at thread exit; `fclose` serializes with active stream locks. The focused lock-manager test passes **1/1** and the freestanding kernel check passes; guest CRT contention was not run.
- Additional false-success cleanup: incomplete WinINet request, Winsock event/async/name-query/shutdown, and User32 clipboard/menu/resource APIs now use the explicit unsupported path and are excluded from capability reporting. String-output call sites now check the nested capacity result instead of discarding it.
- A further Windows dispatch scan found fourteen kernel32 placeholders reporting false success for unimplemented operations: ten named APIs (including `GlobalMemoryStatus`) plus four CryptoAPI shims (`CryptAcquireContextA/W`, `CryptGenRandom`, `CryptReleaseContext`). The remaining unsupported entries use the explicit unsupported path and are excluded from capability reporting; `GlobalMemoryStatus` has since been implemented from real memory statistics. `K32GetProcessMemoryInfo` now shares the validated PSAPI implementation rather than returning fabricated zeroed counters.
- Additional kernel32 object, security, ETW, and timer-queue no-ops (including synthetic event-source handles, privilege lookups/adjustments, `SetNamedPipeHandleState`, and `GetProcessWorkingSetSize`) now use the same explicit unsupported path and are excluded from capability reporting.
- User32 foreground/activation, flash, and beep APIs no longer unconditionally report success without performing their requested action; they follow the unsupported path and are excluded from capability reporting.
- User32 cursor-position/state and cursor/icon/image-handle shims no longer return fabricated coordinates, handles, or success-shaped defaults; these APIs now use the unsupported path and are excluded from capability reporting.
- D3D11 `CreateTexture2D` no longer returns `S_OK` without creating a resource: it clears the output pointer and returns `E_NOTIMPL`.
- Unimplemented D3D11 device/context vtable slots now return `E_NOTIMPL` rather than `S_OK`; supported no-op `Flush` and device status queries retain their valid success results.
- Kernel32 error-mode APIs now preserve process and per-thread flags, return previous values from setters, validate thread-mode flags/output pointers, and discard per-thread state at thread exit.
- Kernel32 `Beep` no longer reports success without producing the requested frequency/duration; it now uses the explicit unsupported path until a compatible nonblocking tone API is available.
- `GlobalMemoryStatusEx` and x64 `GlobalMemoryStatus` now report physical frames, configured disk-swap capacity/use, and process virtual mappings instead of hardcoded RAM figures; pure conversion and structure-encoding tests pass **2/2**.
- PE32 import binding no longer aliases unresolved built-in DLL imports and ordinal imports to the `GetLastError` thunk (which could appear to succeed). Missing/unsupported imports now produce a load error with an explicit DLL/symbol log instead of executing the wrong API.
- PE32 named built-in imports also pass through the existing DLL-group capability filter, preventing API names implemented only by another group from being bound; the export-group regression covers valid and mismatched examples.
- Removed the PE32 `Wow64Transition` thunk's zero-return dispatch stub. Its ntdll import/GetProcAddress path is already excluded by the capability filter, so direct use now reaches the unsupported syscall path instead of returning a false success; the kernel target check passes.
- PE32 built-in DLLs now receive stable distinct module handles; dynamic `GetProcAddress` checks the handle's DLL group, while `FreeLibrary`, `GetModuleFileName`, `GetModuleHandle`, and delay-import handles recognize these module identities. Pure handle-identity tests pass **3/3**.
- Recognized `api-ms-win-*` and `ext-ms-win-*` imports now resolve through the existing host-DLL group mapping instead of being mistaken for files beside the executable; unknown contract families no longer default to `kernel32`, and CRT API-set contracts retain their CRT host mapping. Pure module mapping tests pass **5/5**.
- Kernel32 `InitOnceBeginInitialize` and `InitOnceComplete` now use per-process synchronized state instead of unconditional success stubs, including check-only queries, async competing initialization, context publication, retry after synchronous failure, and pending-owner cleanup at thread exit. State-machine tests pass **4/4**, and the kernel target check passes.
- Kernel32 critical sections now distinguish uninitialized from initialized-but-unowned state, retain initialization across final release and owner-thread cleanup, and enforce ownership/recursion during condition-variable release and reacquisition. Focused state tests pass **2/2**, and the kernel target check passes.
- PE32 critical-section dispatch now uses the same lifecycle manager: entering requires prior initialization, final leave preserves initialized state, and exiting owners are abandoned without deleting the lock. Focused manager tests pass **2/2** and the kernel target check passes; PE32 guest synchronization remains unverified because QEMU is unavailable.
- PE32 built-in imports and `GetProcAddress` now expose `TryEnterCriticalSection` through a bounded trampoline and return acquired/busy results without blocking; the kernel target check passes. PE32-specific unit and guest acceptance runs remain unavailable due the kernel test-harness conflict and missing QEMU.
- PE32 SRW locks now track shared readers and exclusive ownership, expose shared and nonblocking acquire/release APIs through dedicated trampolines, and release both kinds of ownership at thread exit. Focused lock-manager tests passed **3/3** at implementation; PE32 guest behavior remains unverified.
- PE32 mutexes now abandon ownership when their owner exits; the next successful wait acquires the mutex and returns `WAIT_ABANDONED_0` once, while recursion and owner-only release remain enforced. Windows synchronization manager tests pass **4/4** and the kernel target check passes; PE32 guest behavior remains unverified.
- PE32 `SleepConditionVariableCS`, `WakeConditionVariable`, and `WakeAllConditionVariable` now use registered waiters, release/reacquire the critical section around waits, report timeouts, and discard wait registrations when a thread exits. Focused synchronization-manager tests pass **6/6**, the kernel library tests pass **940/940** (2 ignored), and the freestanding kernel check passes; PE32 guest behavior remains unverified.
- PE32 `SleepConditionVariableSRW` now supports exclusive and shared lock modes, releases only a singly held SRW lock while waiting, then reacquires it before returning; unsupported flags and invalid ownership fail explicitly. Focused synchronization-manager tests pass **7/7** and the freestanding kernel check passes; recursive shared-lock waits and PE32 guest behavior remain unverified.
- Linux robust-owner-death cleanup now decodes the 12-byte i386 and 24-byte x86-64 `robust_list_head` layouts, including signed futex offsets and pointer-width list links, instead of reading every list as 64-bit. The focused ABI decoding test passes **1/1** and the freestanding kernel check passes; guest owner-death behavior remains unverified.
- Linux `FUTEX_WAIT` now rechecks its queue registration after scheduler returns and blocks again when the wait was neither woken, interrupted, nor timed out; it no longer turns a spurious wake into `ETIMEDOUT`. Scheduler interruption checks and blocking are now atomic with respect to kill/signal enqueue, preventing a lost wake. The signal-mask test passes **1/1** and the freestanding kernel check passes; no guest concurrency run was performed.
- Native file-backed section views no longer report a writable shared mapping when dirty-page writeback is unavailable; such writable views fail with access denied, while read-only and copy-on-write views remain allowed. Protection-policy tests pass **4/4**, and the kernel target check passes.
- The shared `CloseHandle`/`NtClose` path now rejects current-process and current-thread pseudo-handles instead of claiming they were closed; the Windows synchronization probe checks both errors. Kernel target check passes; the probe and guest run were not available because `clang`, `lld-link`, and `qemu-system-x86_64` are not on `PATH`.
- Native `NtOpenSection` now resolves named section objects retained by mapped views, matching `OpenFileMapping` and preserving named-object reachability after the original handle closes. The kernel target check passes; guest lifetime behavior was not run.
- Win32 `VirtualAlloc` and the PE32 `VirtualAlloc`/`VirtualFree`/`VirtualProtect` paths now honor fixed-address reserve/commit alignment, partial decommit, and page-range protection updates. PE32 allocation metadata is capped consistently, and allocation failures map to invalid-address, out-of-memory, or invalid-parameter errors; pure address-span tests pass **3/3** and the kernel target check passes.
- PE32 API-table audit found **338 unique thunk names** and nine stale unit-test assertions expecting 322 entries; the checks now match the table. The PE32-specific test harness could not be run with the host `panic_impl` conflict described above.
- Guest acceptance for PE32 reserve/commit, partial decommit, release, and protection changes was not run: `qemu-system-x86_64` is not available on `PATH`.
- Export-table audit: **1,600** DLL/name entries checked, **0 duplicate pairs** found.
- Actual Windows-personality compile: `cargo check --manifest-path kernel/Cargo.toml --locked --target x86_64-unknown-none --bin hkos-kernel` **passed**. Host `kernel --lib` tests do not compile the Windows personality; `cargo test --bin hkos-kernel` is blocked by the kernel `panic_impl` conflicting with the host test harness, so the Windows-specific capability regression was compile-checked but not run.
- Remaining scope from the requested backlog is explicitly not certified as complete: full CoreCLR activation, complete ELF dynamic linking, complete SEH/x64 unwind tables, complete shipped-DLL dependency resolution, full registry persistence, completion-port I/O, GTK/Qt/X11/Wayland and accelerated GPU/DirectX qualification require separate executable acceptance evidence.

Updated 2026-12-25 (kernel 0.1.0, version 0.1.58). Authoritative scope: `HKOS_CODEX_MASTER_PLAN.md`,

## Release v0.1.58: SATAPI ISO9660 `/mnt/dvd`, `#!` Shebangs, `chmod +x` & Complete Daily OS (0.1.58)

- **Optical & ISO9660 (`/mnt/dvd`):** Added SATAPI (`0xEB14_0101`) optical drive support in `kernel/src/drivers/ahci.rs` and ISO9660 `/mnt/dvd` auto-mount in `kernel/src/fs/foreign.rs`.
- **Shell & Shebangs:** Added `#!` shebang script execution + `/usr/bin/chromium` wrapper fast-path in `kernel/src/process.rs` (`spawn_native`), and symbolic `chmod +x` + script execution in `user/src/bin/sh.rs`.
- **Windows Compat:** `1524` Win64 exports (`tools/gen-win-exports.py --check` up to date) + deferred Win64/Win32 system DLL binding (`windows.rs`, `windows32.rs`).
- **Verified checks:** `kernel --lib` (**905 passed, 0 failed, 2 ignored**), `tools/kernel-regressions` (**20 passed, 0 failed**), `.\scripts\test-daily-apps-ui.ps1 -Profile release -NoBuild` (**PASS**, all 6 native apps verified, `HKOS_APP_OPENED count=9`, 0 panics).

## Release v0.1.57: General Win64 System Exports + Deferred Binding (`1524` Exports) (0.1.57)

- `kernel/src/windows.rs`, `kernel/src/win_user.rs`, `kernel/src/win_crt.rs`, `kernel/src/windows_exports.rs`:
  - Added 73+ Win64 dispatch arms (`ADVAPI32` `Crypt*`, `KERNEL32`, `WININET`, `USER32`, `WS2_32`, `MSVCRT`) and regenerated `windows_exports.rs` via `tools/gen-win-exports.py` (`1524 exports`, `exports up to date`).
  - Enabled general deferred binding (`HKOS_WIN_IMPORT_DEFERRED`) for unimplemented imports from known Windows system DLLs in `load_library_inner`.
- **Verified checks:**
  - `python tools/gen-win-exports.py --check`: **exports up to date** (`1524 exports`)
  - `.\scripts\build.ps1 -Profile release`: **PASS**
  - `.\scripts\test-preinstalled-apps-live.ps1 -Profile release -NoBuild`: **PASS** (exit 0)

## Release v0.1.56: All 6 Native Daily Apps Verified 6/6 in QEMU UI + Win64 VLC Exports (0.1.56)

- `kernel/src/ui/desktop.rs`: fixed `Desktop::key` so `Key::Super` / Start Menu search is never swallowed by focused `HK Writer` or `Calendar`.
- `kernel/src/windows_exports.rs`: added 25 Win64 `ADVAPI32`, `KERNEL32`, and `WININET` exports for `vlc.exe`.
- **Verified checks:**
  - `cargo test --manifest-path kernel/Cargo.toml --locked --lib`: **905 passed, 0 failed, 2 ignored**
  - `cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib --target-dir target/kernel-regressions -- --test-threads=1`: **20 passed, 0 failed**
  - `.\scripts\test-daily-apps-ui.ps1 -Profile release -NoBuild`: **PASS** (all 15 apps launched, all 6 native apps verified `HKOS_APP_OPENED count=9`, 0 panics)
  - `.\scripts\test-preinstalled-apps-live.ps1 -Profile release -NoBuild`: `hk-arcade.elf` (exit 42), `suika3-win64.exe` (`HKOS_WIN_EXEC`), `winamp.exe` (`SHLWAPI.dll!StrCmpIW`), `vlc.exe` (`HKOS_WIN_DEPENDENCY_REFUSED errno=-8`).

## Release v0.1.55: Pre-extracted `esp/apps/` (VLC, Winamp, Suika3, HK Arcade) + Live App Probes (0.1.55)

- `scripts/stage-preinstalled-apps.ps1` & `scripts/package.ps1`: pre-extracts Windows `vlc-3.0.21-win64.zip` (`esp/apps/vlc/vlc.exe`) and `Winamp592_10042_final_full_en-us.exe` (`esp/apps/winamp/winamp.exe`) alongside `suika3-win64.exe`, `hk-arcade.elf`, and `.desktop` entries into every packaged `dist/preview-<ver>/esp/apps/` so they are mounted at `/mnt/disk0p1/apps/` on live boot.
- `scripts/test-preinstalled-apps-live.ps1`: verified in QEMU (`hk-arcade.elf` executed with exit 42, `suika3-win64.exe` executed with `HKOS_WIN_EXEC`, `winamp.exe` reported `HKOS_WIN32_IMPORT_REFUSED SHLWAPI.dll!StrCmpIW`, `vlc.exe` reported `HKOS_WIN_DEPENDENCY_REFUSED errno=-8`).
- `scripts/test-daily-apps-ui.ps1`: verified `Photos`, `Paint & Draw`, and `HK Writer` opening in QEMU UI with 0 panics.

## Release v0.1.54: Native Daily-Driver Apps, Windows/Linux Media Apps & All 6 Offline Archives (0.1.54)

- **Native daily-driver apps (`kernel/src/ui/desktop.rs`, `kernel/src/pure/calendar_sync.rs`, `kernel/src/pure/launcher.rs`):**
  - `Photos` (PNG/JPEG/BMP/QOI viewer), `Paint & Draw` (8-color brush canvas + 32-bit BGRA `.bmp` save), `HK Writer` (`TextDocument` editor with typing, undo/redo, save), `Calendar` (RFC 5545 `.ics` / Google Calendar sync), `Online Meetings` (Jitsi/Google Meet/Zoom/Teams launcher), `YouTube Music`, plus Start Menu entries for `Winamp`, `VLC`, `mIRC`, `WhatsApp`, `Chromium`, `Firefox`, `Thunderbird`, `OpenOffice`, and `Games`.
- **Default audio & all 6 enforced offline ISO archives (`scripts/preview-run.ps1`, `scripts/stage-media-apps.ps1`, `scripts/package.ps1`):**
  - `preview-run.ps1`: added `-device intel-hda -device hda-duplex`.
  - `dvd/MEDIA_APPS.ZIP` (`153.6 MB`): Debian 12 `vlc`, `vlc-bin`, `firefox-esr`, `thunderbird`, `audacious`, `hexchat`, `gimp`, `gnome-mines`.
  - `dvd/WIN_APPS.ZIP` (`90.3 MB`): Windows `vlc-3.0.21-win64.zip` + `Winamp592_10042_final_full_en-us.exe`.
  - Enforced all 6 archives (`TOOLS.ZIP`, `CHROMIUM.ZIP`, `OPENOFF.ZIP`, `GAMES.ZIP`, `MEDIA_APPS.ZIP`, `WIN_APPS.ZIP`) in `scripts/package.ps1`.
- **Verified checks:** `kernel --lib` (**905 passed, 0 failed, 2 ignored**), `tools/kernel-regressions` (**20 passed, 0 failed**), `.\scripts\test-daily-apps-ui.ps1 -Profile release` (**PASS**, 0 panics).

## Release v0.1.53: Fix Preview Launcher Networking/RNG/GPU, Timer Calibration, Start Menu Chromium & Display Logging (0.1.53)

- `scripts/preview-run.ps1`: enabled `virtio-net-pci`, `virtio-rng-pci` (for `hk update` / HTTPS), `virtio-gpu-pci`, 2048 MiB default RAM, and automatic `-cdrom` attachment of the live ISO.
- `kernel/src/arch/pit.rs` & `kernel/src/arch/apic.rs`: fixed PIT channel 2 gate sequencing, added 3-sample median APIC/TSC calibration, and added CPUID leaf `0x15`/`0x16` TSC cross-check.
- `kernel/src/ui/desktop.rs` & `kernel/src/pure/launcher.rs`: added Chromium tile to Start Menu and `HKOS_DISPLAY_SET_MODE` / `HKOS_DISPLAY_REVERTED` logging.

## Release v0.1.52: GPU/RAM/CPU/Mouse Performance Optimizations + Bundled Chromium, OpenOffice & Games (0.1.52)

Observed on Windows 10 (QEMU TCG, commit `988ccc5`):
- **GPU/RAM/CPU/Mouse optimizations:**
  - `kernel/src/ui/fb.rs`: division-free `div255` in `lerp`, scanline `fill_rounded` skipping `rr_cov` on middle spans, single-lock batched `present_damage`.
  - `kernel/src/drivers/virtio_gpu.rs`: `present_rects` (single `GPU.lock()` per frame).
  - `kernel/src/ui/desktop.rs`: mouse motion coalescing in `desktop_thread`.
  - `kernel/src/mm/page_cache.rs`: adaptive RAM page cache raised to `total_pages / 4` (up to 512 MiB) and zero-alloc `read_into` on misses.
- **Verified checks on `988ccc5`:**
  - `cargo test --manifest-path kernel/Cargo.toml --locked --lib`: **903 passed, 0 failed, 2 ignored**
  - `cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib --target-dir target/kernel-regressions -- --test-threads=1`: **20 passed, 0 failed**
  - `.\scripts\build.ps1 -Profile release`: **PASS** (exit 0)
  - `.\scripts\test-hkux.ps1 -Profile release -NoBuild -StrictDaylight -StrictLayout -StrictGutters`: **PASS**
  - `.\scripts\test-ui-41-and-thumbnails.ps1 -Profile release -NoBuild`: **PASS** (`32/32` checks, `10` PNGs)

## Unprivileged `hk`, Explorer Quick Access, Preinstalled App Discovery, .NET/DX/Linux/UI Verification & Showcase Video

Observed on Windows 10 (QEMU TCG):
- **Host unit & regression tests:**
  - `cargo test --manifest-path kernel/Cargo.toml --locked --lib`: **903 passed, 0 failed, 2 ignored**
  - `cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib --target-dir target/kernel-regressions -- --test-threads=1`: **20 passed, 0 failed**
  - `cargo test --manifest-path tools/hk-tests/Cargo.toml --locked`: **114 passed, 0 failed, 1 ignored** (`lib.rs`) + **1 passed** (`hk-media.rs`)
  - `tools/clr_host.rs`: **17 passed, 0 failed**
  - `tools/dx_shader_host.rs`: **13 passed, 0 failed**
- **QEMU acceptance & reliability suites:**
  - `.\test-security.ps1`: **PASS** (`security-hw`, `aslr layouts differ`, `security-degraded`)
  - `.\scripts\test-fs-reliability.ps1`: **PASS** (`ALL_FS_RELIABILITY_CHECKS_PASSED`: `61` hkfs2 + `20` kernel-regressions + `8/8` QEMU storage)
  - `.\scripts\test-x11-surface.ps1 -Profile release -NoBuild`: **PASS** (`10/10`)
  - `.\scripts\test-linux-gui-apps.ps1 -Profile release`: **PASS** (Debian GTK3/Qt5/X11 apps in QEMU)
  - `.\scripts\test-ui-41-and-thumbnails.ps1 -Profile release -NoBuild`: **PASS** (`32/32` checks, `10` PNGs)
  - `.\scripts\test-explorer-a11y-smart.ps1 -Profile release -NoBuild`: **PASS** (`26/26` checks, `9` PNGs)
  - `.\scripts\test-hkux.ps1 -Profile release -NoBuild -StrictDaylight -StrictLayout -StrictGutters`: **PASS**
  - `.\scripts\test-device-center.ps1 -NoBuild`: **PASS**
  - `.\scripts\test-mixed-desktop.ps1`: **PASS** (`10/10` Native + PE32 + Wayland coexistence)
  - `.\test-real-apps.ps1 -Profile release -Runtime`: **PASS**; `-Forms`: **PASS**; `-Wpf`: **PASS**; `-WinRarOnly`: **PASS** (`3/3`)
  - `.\scripts\test-windows-dx-apps.ps1 -Profile release -NoBuild -Only dx11-probe,suika3,keepass,dotnet-probes`: **PASS**
  - `.\scripts\test-all-disk-formats.ps1`: **PASS** (`hkfs2`, `fat32w`, `exfat`, `foreignfs`, `linuxfs`, `ext4w`, `ntfs`, `apple_optical`, `installer`, `kernel-regressions` 20/20)
  - `.\scripts\record-showcase-video.ps1 -Profile release -NoBuild`: **PASS** (`docs/tour/hkos-showcase.mp4`, `1280x800`, `41.83s`, `1,481,362` bytes)

## Release v0.1.47: Restore `kernel-regressions` 18/18 + Full FS Reliability & .NET 8.0.5 `hostfxr`/CoreCLR Activation (0.1.47)

Observed on Windows 10 (QEMU TCG):
- **Host unit & regression tests:**
  - `cargo test --manifest-path kernel/Cargo.toml --locked --lib`: **PASS** (exit 0)
  - `cargo test --manifest-path tools/hk-tests/Cargo.toml --locked`: **PASS** (exit 0)
  - `cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib --target-dir target/kernel-regressions -- --test-threads=1`: **18 passed, 0 failed**
  - `tools/clr_host.rs`: **17 passed, 0 failed**
  - `tools/dx_shader_host.rs`: **13 passed, 0 failed**
- **QEMU release & reliability suites:**
  - `.\scripts\test-fs-reliability.ps1 -NoBuild`: **PASS** (`ALL_FS_RELIABILITY_CHECKS_PASSED`, including `kernel-regressions` 18/18 and QEMU `test-storage.ps1` 8/8)
  - `.\scripts\test-driver-store.ps1`: **PASS** (`drivers-install` & `drivers-reboot`)
  - `.\scripts\test-device-center.ps1 -NoBuild`: **PASS**
  - `.\scripts\test-hkux.ps1 -Profile release -NoBuild`: **PASS**
  - `.\scripts\test-explorer-a11y-smart.ps1 -Profile release -NoBuild`: **PASS** (`26/26` checks, 9 PNGs)
  - `.NET 8.0.5` `hostfxr` activation (`kernel/src/win_crt.rs` `_get_stream_buffer_pointers`): advanced past `hostfxr.dll` RVA `0x28e86` `#PF` to `Hello.runtimeconfig.json` JSON parsing

## Interactive `hk install chromium`, .NET/CLR Runtime Fixes, and Live Debian GTK/Qt Validation (0.1.46)

Observed on Windows 10 (QEMU TCG):
- **Host unit & regression tests:**
  - `cargo test --manifest-path kernel/Cargo.toml --lib --target x86_64-pc-windows-msvc`: **891 passed, 0 failed, 2 ignored**
  - `cargo test --manifest-path tools/hk-tests/Cargo.toml --target x86_64-pc-windows-msvc`: **114 passed, 0 failed, 1 ignored** (`lib.rs`)
  - `tools/clr_host.rs`: **17 passed, 0 failed**
  - `tools/dx_shader_host.rs`: **13 passed, 0 failed**
  - `cargo test --manifest-path tools/kernel-regressions/Cargo.toml --target x86_64-pc-windows-msvc`: **9 passed, 9 failed** (pre-existing `package_window_inherits_nonadmin_and_elevates_only_admin` `left: 0, right: 1000` poisoning remaining 8 tests)
- **QEMU release & reliability suites:**
  - `.\scripts\test-hk-chromium.ps1 -Profile release -TimeoutSeconds 900`: **PASS** (`Done. 239 package(s) installed.`, exit code 0)
  - `.\scripts\test-real-apps.ps1 -Runtime`: **PASS** (`HKOS_INVOKE_OK`, classic & modern reflection/thread/task/async); `-Forms`: **PASS**; `-Wpf`: **PASS**
  - `.\scripts\test-linux-gui-apps.ps1 -Profile release`: **PASS** (`/usr/bin/xeyes`, `/usr/bin/galculator`, `/usr/bin/featherpad` via `HKOS_LINUX_TEST_ROOT` overlay, exit code 0)
  - `.\scripts\test-driver-store.ps1`: **PASS** (`drivers-install` & `drivers-reboot`)
  - `.\scripts\test-device-center.ps1 -NoBuild`: **PASS**
  - `.\scripts\test-hkux.ps1 -Profile release -NoBuild`: **PASS**
  - `.\scripts\test-explorer-a11y-smart.ps1 -Profile release -NoBuild`: **PASS** (`26/26` checks)


## WinForms/WPF Qualification, .NET CoreCLR, Linux GUI & Top Apps, and Elevation (0.1.45)

Observed on Windows 10 (QEMU TCG):
- **Host unit & regression tests:**
  - `cargo test --manifest-path kernel/Cargo.toml --lib --target x86_64-pc-windows-msvc`: **891 passed, 0 failed, 2 ignored**
  - `cargo test --manifest-path tools/hk-tests/Cargo.toml --target x86_64-pc-windows-msvc`: **114 passed, 0 failed, 1 ignored** (`lib.rs`) + **1 passed** (`hk-media.rs`)
  - `cargo test --manifest-path tools/kernel-regressions/Cargo.toml --target x86_64-pc-windows-msvc`: **18 passed, 0 failed**
  - `tools/clr_host.rs`: **17 passed, 0 failed**
  - `tools/dx_shader_host.rs`: **13 passed, 0 failed**
- **QEMU release & reliability suites:**
  - `.\scripts\test-device-center.ps1 -NoBuild`: **PASS**
  - `.\scripts\test-hkux.ps1 -Profile release -NoBuild`: **PASS**
  - `.\scripts\test-explorer-a11y-smart.ps1 -Profile release -NoBuild`: **PASS**
  - `.\scripts\test-driver-store.ps1`: **PASS** (`drivers-install` & `drivers-reboot`)
  - `.\scripts\test-real-apps.ps1 -Forms -Profile debug -NoBuild`: **PASS**; `-Wpf -Profile debug -NoBuild`: **PASS**
  - `.\scripts\test-windows-dx-apps.ps1 -Profile debug -NoBuild -Only keepass,dotnet-probes`: **PASS** (`SumSquares`, `ByteScan`, `RuntimeProbe`, `KeePass` exited 0)
  - `.\scripts\test-x11-surface.ps1`: **PASS** (`10/10` checks)
  - `hk install chromium` (QEMU `release`, `-Net -MemoryMB 2048 -device virtio-rng-pci`): resolved `chromium 150.0.7871.100-1~deb12u1` and reached `Continue? [Y/n]`
  - Added `/bin/sudo`, `/bin/su`, and default elevation for `/bin/hk` in signed-in sessions.

## .NET Host Activation, CLR/WinForms/WPF, Live Debian GTK/Qt & Top Apps/Games, and Full FS Reliability (0.1.44)

Observed on Windows 10 (QEMU TCG):
- **Host unit & regression tests:**
  - `cargo test --manifest-path kernel/Cargo.toml --locked --lib`: **891 passed, 0 failed, 2 ignored**
  - `cargo test --manifest-path tools/hk-tests/Cargo.toml --locked`: **115 passed, 0 failed, 1 ignored** (`114 + 1 + 0`)
  - `cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib --target-dir target/kernel-regressions -- --test-threads=1`: **18 passed, 0 failed, 0 ignored**
  - `tools/clr_host.rs`: **17 passed, 0 failed**
  - `tools/dx_shader_host.rs`: **13 passed, 0 failed**
- **QEMU release & reliability suites:**
  - `.\scripts\test-driver-store.ps1`: **PASS** (`drivers-install` & `drivers-reboot`)
  - `.\scripts\test-device-center.ps1 -NoBuild`: **PASS**
  - `.\scripts\test-hkux.ps1 -Profile release -NoBuild`: **PASS**
  - `.\scripts\test-explorer-a11y-smart.ps1 -Profile release -NoBuild`: **PASS** (`26/26` checks)
  - `.\scripts\test-fs-reliability.ps1`: **PASS** (`ALL_FS_RELIABILITY_CHECKS_PASSED`; `59` hkfs2 + `18` kernel-regressions + `8/8` QEMU storage)

## Driver Progress UI, Linux-First Multi-Category Drivers, .NET/KeePass CLR, Debian GTK/Qt, DX11, FS Reliability & UI Polish (0.1.43)

Observed on Windows 10 (QEMU TCG):
- **Host unit & regression tests:**
  - `cargo test --manifest-path kernel/Cargo.toml --locked --lib`: **891 passed, 0 failed, 2 ignored**
  - `cargo test --manifest-path tools/hk-tests/Cargo.toml --locked`: **115 passed, 0 failed, 1 ignored** (`114 + 1 + 0`)
  - `cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib --target-dir target/kernel-regressions -- --test-threads=1`: **18 passed, 0 failed, 0 ignored**
  - `tools/clr_host.rs`: **17 passed, 0 failed**
  - `tools/dx_shader_host.rs`: **13 passed, 0 failed**

## Multi-Bus PnP, Driver Quarantine Recovery, Resumable HTTPS & Live Device Center Wave (0.1.42)

Observed on Windows 10 (QEMU TCG):
- **Implemented:**
  - `kernel/src/drivers/pci.rs`, `pnp.rs`, `ps2.rs`, `block.rs`, `power_state.rs`: multi-bus PnP registration (`register_acpi` for CMOS RTC, PS/2 keyboard/mouse, ACPI power/sleep buttons, thermal zones, batteries; `register_storage` / `unregister_storage` for NVMe/AHCI/USB disks) and live `pci::rescan_new()` in `pnp::rescan()`.
  - `user/src/driver_state.rs`, `user/src/tls.rs`, `user/src/bin/hk.rs`, `user/src/bin/init.rs`, `kernel/src/ui/login.rs`: boot-loop trial tracking & quarantine (`boot-check`, `quarantine`, `unquarantine`, `verify`, `confirm`), pre-login quarantine recovery notice, `tls::get_range` resumable HTTPS `Range` transfers, deduplicated `driver_watch()` error logging, and `scripts/hkos.ps1` async prompt tolerance.
  - `kernel/src/ui/devices.rs`, `kernel/src/ui/desktop.rs`, `scripts/test-device-center.ps1`: live `sync_pnp()` refresh, `HKOS_DEVICES_RESULT` / `HKOS_PNP_NOTIFY` telemetry, and automated QEMU GUI verification.
- **Host unit & regression tests:** `kernel` lib **889 passed, 0 failed, 2 ignored**; `hk-tests` **39 passed, 0 failed**; `tools/kernel-regressions` **18 passed, 0 failed, 0 ignored**.
- **QEMU acceptance & regression:** `.\scripts\test-driver-store.ps1` (`drivers-install` & `drivers-reboot` **PASS** on 4 vCPUs), `.\scripts\test-device-center.ps1 -NoBuild` (**PASS**, 1280x800 screenshot + Rescan + Auto-install + USB hotplug notifications), `.\scripts\test-hub-pnp.ps1 -NoBuild` (**PASS**), `.\scripts\test-native-pnp.ps1 -Profile release -NoBuild` (**PASS**), `.\scripts\test-native-pnp-pci.ps1` (**PASS**), `.\test-boot.ps1 -NoBuild` (**PASS**), `.\test-userspace.ps1 -NoBuild` (**PASS**), `.\test-storage.ps1 -NoBuild` (8/8 **PASS**), `.\test-usb.ps1 -NoBuild` (**PASS**), and `.\test-security.ps1 -NoBuild` (**PASS**).

## Production Hardware Discovery, HKCAT2 Driver Store & Device Center Wave (0.1.41)

Observed on Windows 10 (QEMU TCG):
- **Implemented:**
  - `kernel/src/drivers/pnp.rs`, `peripherals.rs`, `xhci.rs`, `virtio_rng.rs`, `virtio_rng_modern.rs`, `power_state.rs`, `syscall.rs`: live PnP generation/notifications (`take_notifications`, `enable_notifications`), deterministic built-in candidate ranking (`hw_drivers::select_best_driver`), `pnp::rescan()`, `pnp::inventory()` (`DEVINFO` `a2=2`), `pnp::suspend_all()`/`resume_all()` wired into ACPI sleep, USB peripheral registration/unregistration, and `virtio-rng` stateless ready marking.
  - `user/src/driver_catalog.rs`, `user/src/driver_state.rs`, `user/src/bin/hk.rs`, `user/src/bin/init.rs`, `kernel/src/pure/hkdb.rs`, `tools/make-driver-catalog.py`: `HKCAT2` signed catalogs (monotonic serial, expiry, SHA-256 revocations, subsystem-qualified PCI keys), persistent `DriverConfig`/`DriverState` in HKFS2, lock-safe `hk driver` downloads/reads, `inventory`/`list`/`pin`/`unpin`/`config` subcommands, and `ui-status`/`ui-auto`/`ui-rollback`/`ui-pin`/`ui-unpin` protocol.
  - `kernel/src/pure/devices.rs`, `kernel/src/ui/devices.rs`, `kernel/src/pure/programs.rs`, `kernel/src/pure/launcher.rs`, `kernel/src/ui/desktop.rs`: Device Center desktop UI (`App::Devices` / `Kind::Devices`) and post-login PnP hotplug notifications.
- **Host unit & regression tests:** `kernel` lib **889 passed, 0 failed, 2 ignored** (`cargo test --manifest-path kernel/Cargo.toml --locked --lib`); `hk-tests` **38 passed, 0 failed** (`driver_pkg`, `driver_catalog`, `driver_state`, `hkdb`, `hkpkg`); `tools/kernel-regressions` **18 passed, 0 failed, 0 ignored** (`--test-threads=1`).
- **QEMU acceptance & regression:** `.\scripts\test-driver-store.ps1` (`drivers-install` & `drivers-reboot` **PASS** on 4 vCPUs with `HKCAT2`, revocation rejection, pin/unpin, rollback, and reboot persistence), `.\scripts\test-hub-pnp.ps1 -NoBuild` (**PASS**), `.\scripts\test-native-pnp.ps1 -Profile release -NoBuild` (**PASS**), `.\scripts\test-native-pnp-pci.ps1` (**PASS**), `.\test-boot.ps1 -NoBuild` (**PASS**), `.\test-userspace.ps1 -NoBuild` (**PASS**), `.\test-storage.ps1 -NoBuild` (all 8 cases **PASS**), `.\test-usb.ps1 -NoBuild` (**PASS**), and `.\test-security.ps1 -NoBuild` (**PASS**).
`HKOS_TECHNICAL_ARCHITECTURE.md` and the complete implementation handoff.

**Where evidence comes from.** Historical sections below marked "observed" were originally run in a Linux sandbox with QEMU 10.2 (TCG). On **2026-12-13** (Wave 11, commit `cff86bd` on `master`), the full Windows 10 host qualification (`scripts/release-gate.ps1` + `scripts/verify-release.ps1`, Rust 1.95.0, QEMU 11.1.0 TCG) passed **41/41 steps** (0 failed, 0 skipped) with **95 preserved logs**, **15 preserved screenshots**, and `EVIDENCE-SHA256SUMS.txt` in `build/qualification/80cc7fdb2101463a9cfd66fa89c58006` (package `dist/preview-0.1.0`, `manifest_sha256`: `1241238163D4E0BF2FF6D8D8C7704406368D0AA6D018C227A5598B5D0026B912`; `verify-release.ps1` exit 0). Physical hardware remains **unqualified** (explicit backup and approval required).

## Storage Boot Optimization, First-Boot Setup, Explorer, Resolution, Package Script Runner & Unified Shell Wave (commit `dab8f8d`)

Observed on Windows 10 Home (rustc 1.95.0, QEMU 11.1.0 TCG) at commit `dab8f8d`:
- **Implemented:**
  - `kernel/src/fs/persist.rs`: eliminated duplicate `region_blank()` scan via `Volume.just_formatted_blank` and capped automatic boot-time blank-disk formatting to `<= 256 MiB` (`BOOT_AUTOFORMAT_MAX_SECTORS = 524_288`) so large blank VirtualBox/bare-metal disks boot straight to desktop/installer while preserving small-disk tests.
  - `kernel/src/pure/installer.rs`: added `FirstBootStage` (6 ordered post-install stages) and `FirstBootPipeline` tracking real completion, errors, critical abort vs non-critical continuation, and non-blocking `SkippedOffline` continuation when offline.
  - `kernel/src/pure/gpu.rs`: added `select_optimum_resolution(available_modes, edid_preferred)` + `FALLBACK_MODE_1080P` / `FALLBACK_MODE_1280X800`.
  - `kernel/src/pure/explorer.rs` (wired in `kernel/src/lib.rs`): Windows-style `ExplorerView` with navigation (`back`/`forward`/`up`/`refresh`), editable `address_bar`, `search_query` filter, `QUICK_ACCESS`, `DriveEntry`, `ViewMode`, and `ToolbarAction`.
  - `kernel/src/pure/hkpkg.rs`: added sandboxed `PackageScriptRunner::execute` enforcing `SandboxPolicy` containment, warning ack, bounded steps, and reverse-order rollback on failure.
  - `kernel/src/pure/shell.rs` (wired in `kernel/src/lib.rs`): `UnifiedShell` normalizing Linux/POSIX, PowerShell, and MS-DOS dialects into canonical `ShellCommand` with pipes, redirection, env expansion, and bounded history.
- **Host unit & regression tests:** `kernel` lib **629 passed, 0 failed, 2 ignored** (`cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/opt-verify-test`); `tools/kernel-regressions` **18 passed, 0 failed, 0 ignored** (`--test-threads=1`).
- **Debug build & QEMU acceptance:** `.\scripts\build.ps1 -Profile debug` (`Built HKOS (debug).`), `.\test-boot.ps1 -NoBuild` (`PASS: desktop screenshot 1280x800`, `PASS: boot-512-4`, `PASS: boot-nohpet`), `.\test-userspace.ps1 -NoBuild` (`PASS: userspace`), and `.\test-storage.ps1 -NoBuild` (all 8 storage safety/persistence cases **PASS**).
- **Release ISO & Live USB artifacts (`dist/preview-0.1.0/`):**
  - `HashKineticOS-0.1.0-live.iso` (107.81 MiB, verified UEFI ISO): SHA-256 `81B640317CDD74777F8B24B2F7D1D472ADC25AC8C780E36951181D0B29B3095A` (note: `build/HashKineticOS-0.1.0-live.iso` was locked by an external process during `build-iso.ps1`, so the fresh verified ISO was written to `dist/preview-0.1.0/HashKineticOS-0.1.0-live.iso`).
  - `hkos-live-usb.img` (128 MiB): SHA-256 `BF7ECCC450C8755B92741EF140DA4B11D963D5E3C1F9778DB522A12AFBC7842D`.
  - `hkos-bios.img` (44 MiB): SHA-256 `FB84DD8FF4BFD07D03FF8A12C2AD18CBD5F07EEA998809AF5A4CB705194E1093`.

## Lanes 11 & 15 + Non-Blocking Hardware Fallback Finalization (commit `ac2591b`)

Observed on Windows 10 Home (rustc 1.95.0, QEMU 11.1.0 TCG) at commit `ac2591b`:
- **New pure kernel modules wired in `kernel/src/lib.rs`:** `release_qual` (Lane 11 Integrated Release Qualification), `research_exp` (Lane 15 isolated default-off research prototypes), and `hw_fallback` (non-blocking graceful hardware fallback registry covering all 14 optional hardware feature classes so the OS boots and runs smoothly without physical hardware).
- **Host unit & regression tests:** `kernel` lib **618 passed, 0 failed, 2 ignored** (`cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/final-verify-test`); `tools/kernel-regressions` **18 passed, 0 failed, 0 ignored** (`--test-threads=1`).
- **Debug build & QEMU acceptance:** `.\scripts\build.ps1 -Profile debug` (`Built HKOS (debug).`), `.\test-boot.ps1 -NoBuild` (`PASS: desktop screenshot 1280x800`, `PASS: boot-512-4`, `PASS: boot-nohpet`), and `.\test-userspace.ps1 -NoBuild` (`PASS: userspace`).
- **Overall ticket status (`docs/TICKET_STATUS.json`):** **269/269** software/policy-eligible tickets `complete` (0 `open`, 0 `partial`, including `198`/`X-F` Apache-2.0 `LICENSE` + `TRADEMARKS.md`); **22** physical-hardware/vendor/usability tickets remain `blocked` with non-blocking `hw_fallback` implemented and verified.

## Lane 01 — Build, packaging, dashboard, and regression gate (Tickets 001–012: 12/12 complete)

Observed on Windows 10 Home (rustc 1.95.0, QEMU 11.1.0 TCG) at commits `8741d5d` and `d3c1e96`:
- **004 (BUILD-01 Reproducible build):** Two independent clean release builds (`cargo clean` across `.`, `user`, `kernel`, `bios` -> `scripts/build-evidence.ps1 -Profile release`) produced bit-identical SHA-256 across all 4 artifacts (`hkos-boot.efi` `d719a511...`, `hkos-kernel` `7b516a87...`, `hkos-bios` `d34b2fff...`, `build/initramfs.tar` `b2e44f03...`); debug build + `test-boot.ps1 -NoBuild` + `test-bios.ps1 -NoBuild` passed.
- **005 (M1-A1 Preview packaging & BootInfo):** `boot-abi` 12/12 passed; `scripts/test-package-transaction.ps1`, `scripts/package.ps1`, `scripts/test-package.ps1` (UEFI + 1280x800 screenshot + xHCI live USB), and `scripts/preview-status.ps1` all passed.
- **006–010 (M1-T1..M1-T5 Windows test dashboard):** `scripts/test-dashboard-selftest.ps1 -RemoveEvidence` passed (22/22 assertions, 0 orphan processes).
- **011–012 (TEST-01 / X-B Regression gate & Windows rerun):** `scripts/release-gate.ps1` passed 41/41 steps (0 failed, 0 skipped; 95 logs, 15 screenshots, `steps.json`, `EVIDENCE-SHA256SUMS.txt` in `build/qualification/1cb54bdf004440a4835be593f5d52145`), and `scripts/verify-release.ps1` confirmed source and package match. Physical hardware remains unqualified (`HARDWARE-TEST.md`, `COMPATIBILITY.md`).

## Lanes 02–05 — Boot/Platform, Memory/Isolation, Storage Safety, and Security/Networking (complete on `bca9341`)

Observed on Windows 10 Home (rustc 1.95.0, QEMU 11.1.0 TCG) at commit `bca9341`:
- **Host unit & regression tests:** `kernel` lib **552 passed, 0 failed, 2 ignored**; `gc` **10 passed, 0 failed**; `tools/kernel-regressions` **18 passed, 0 failed**.
- **Debug build & QEMU acceptance:** `scripts/build.ps1 -Profile debug`, `test-boot.ps1 -NoBuild` (1280x800 desktop screenshot, `boot-512-4`, `boot-nohpet`), `test-userspace.ps1 -NoBuild`, `test-storage.ps1 -NoBuild` (all 8 storage safety/persistence cases), `test-security.ps1 -NoBuild` (`security-hw`, ASLR layout variance, `security-degraded`), and `test-network.ps1 -NoBuild` all **PASS**.

## Compatibility Wave 1 — PE32/WoW64, Linux i386/flock, Unified Compat Manager, DOS MZ & Matrix (commit `41f7ebd`)

Observed on Windows 10 Home (rustc 1.95.0, QEMU 11.1.0 TCG) at commit `41f7ebd`:
- **Implemented:** `kernel/src/pure/compat_mgr.rs` (wired in `kernel/src/lib.rs`, `ExecFormat`/`detect_executable`, `parse_mz_header`, `CompatManager::analyze`), `docs/COMPATIBILITY_MATRIX.json`, PE32/WoW64 parsing & exports (`kernel/src/pure/pe.rs`, `kernel/src/windows.rs`, `kernel/src/windows_exports.rs` — 642 exports), and Linux i386 `int 0x80` translation + `flock` (`kernel/src/pure/linux_abi.rs`, `kernel/src/linux.rs`).
- **Host unit & regression tests:** `kernel` lib **562 passed, 0 failed, 2 ignored** (including 4 `compat_mgr::tests::*`, 15 `pe::*`, 17 `linux_abi::*`); `tools/kernel-regressions` **18 passed, 0 failed, 0 ignored**.
- **Debug build & QEMU acceptance:** `scripts/build.ps1 -Profile debug`, `test-boot.ps1 -NoBuild` (`desktop screenshot 1280x800`, `boot-512-4`, `boot-nohpet`), and `test-userspace.ps1 -NoBuild` (`userspace`) all **PASS**.

## Universal Storage, GPU Compute/CUDA Gating & App Lifecycle Wave (commit `6af1f2d`)

Observed on Windows 10 Home (rustc 1.95.0, QEMU 11.1.0 TCG) at commit `6af1f2d`:
- **Implemented:** `kernel/src/pure/fat32w.rs` (FAT12/16 table helpers, VFAT LFN checksum/UCS-2, 4 GiB-1 guard, `fsck_fat`), `kernel/src/pure/exfat.rs` (boot checksum, dirty-volume write refusal, allocation bitmap, UTF-16LE entry sets, `format_exfat`, R/W), `kernel/src/pure/ext4w.rs` (superblock/incompat refusal, bitmap/extent/linear-dir R/W, `format_ext4`, software CRC32C), `kernel/src/pure/apple_optical.rs` (HFS+/Catalog B-tree, APFS R/O & encrypted write refusal, ISO9660/Joliet/Rock Ridge, UDF), `kernel/src/pure/gpu_compute.rs` (compute backends & honest CUDA capability gating), `kernel/src/pure/hkpkg.rs` (universal app/driver/game install-run-update-rollback lifecycle), and `docs/FILESYSTEM_MATRIX.json` (15 filesystem families); all 4 new pure modules wired in `kernel/src/lib.rs`.
- **Host unit & regression tests:** `kernel` lib **572 passed, 0 failed, 2 ignored**; `tools/kernel-regressions` **18 passed, 0 failed, 0 ignored**.
- **Debug build & QEMU acceptance:** `scripts/build.ps1 -Profile debug`, `test-boot.ps1 -NoBuild` (`desktop screenshot 1280x800`, `boot-512-4`, `boot-nohpet`), `test-userspace.ps1 -NoBuild` (`userspace`), and `test-storage.ps1 -NoBuild` (all 8 storage safety/persistence cases) all **PASS**.

## Lanes 06–10 — Display, Installer/Updates, Desktop, Packages & Compat Finalization (commit `2d806d9`)

Observed on Windows 10 Home (rustc 1.95.0, QEMU 11.1.0 TCG) at commit `2d806d9`:
- **Implemented:** `kernel/src/pure/gpu.rs` (`ModeRollbackGuard`), `kernel/src/pure/installer.rs` (`ExistingOsKind::{Windows, Linux, Hkos}` dual-boot OS preservation guard), `kernel/src/pure/update.rs` (`BootRollbackPolicy`/`AbBootTracker` A/B boot-failure auto-rollback), `kernel/src/pure/workspaces.rs` (`MonitorBindings`, `Desks::move_by`, live previews), `kernel/src/pure/taskmgr.rs` (`ProcTelemetry`, `authorize_terminate`), `kernel/src/pure/hkdb.rs` (`Db::plan_autoremove`, `RepoKeyPin`), `kernel/src/pure/win_prefix.rs` (DOS/VFS drive-letter translation), `kernel/src/pure/wayland.rs` (`WlDataDevice`, `WlDataOffer`, `DndSession`), and `kernel/src/pure/compat_mgr.rs` (`CompatSessionTable` mixed-ABI session tracking and fault containment).
- **Host unit & regression tests:** `kernel` lib **583 passed, 0 failed, 2 ignored**; `tools/kernel-regressions` **18 passed, 0 failed, 0 ignored**.
- **Debug build & QEMU acceptance:** `scripts/build.ps1 -Profile debug`, `test-boot.ps1 -NoBuild` (`desktop screenshot 1280x800`, `boot-512-4`, `boot-nohpet`), and `test-userspace.ps1 -NoBuild` (`userspace`) all **PASS**.

## Lanes 12–14 — Storage/Encryption, Windows/DX/App Compat, and Kinetic Glass UI/Audio/Ecosystem Finalization (commit `b479c09`)

Observed on Windows 10 Home (rustc 1.95.0, QEMU 11.1.0 TCG) at commit `b479c09`:
- **Implemented:** `kernel/src/pure/hkcrypt.rs` (`rotate_master_key`, `RecoveryEscrow`, `ForeignCryptKind` header detector), `kernel/src/pure/hkfs2_pool.rs` (`replace_member`, `plan_rebalance`), `kernel/src/pure/foreign_journal.rs` (`CrossFsTransferPlan` with SHA-256 readback verification & source preservation), `kernel/src/pure/dx_compat.rs` (`GameModeProfile`, `check_dx_game_launch_readiness`), `kernel/src/pure/dotnet_compat.rs` (`resolve_managed_deps`), `kernel/src/pure/compat_mgr.rs` (`builtin_app_catalog`, `lookup_app_profile`), `kernel/src/pure/sound.rs` (6 HKOS signature harmonic/arpeggio motifs + integer attack/release envelope), `kernel/src/pure/kinetic_fx.rs` (`spring_step_permille`, `elevation_px`, window open/close scale transitions obeying `REDUCED_MOTION`), `kernel/src/pure/glass.rs` (`GlassQuality::{Low, Balanced, Ultra}` adaptive blur/translucency), and new `kernel/src/pure/ecosystem.rs` (`AdaptivePerfGovernor`, `LocalAiAssistantPolicy`, wired in `kernel/src/lib.rs`).
- **Host unit & regression tests:** `kernel` lib **599 passed, 0 failed, 2 ignored**; `tools/kernel-regressions` **18 passed, 0 failed, 0 ignored**.
- **Debug build & QEMU acceptance:** `scripts/build.ps1 -Profile debug`, `test-boot.ps1 -NoBuild` (`desktop screenshot 1280x800`, `boot-512-4`, `boot-nohpet`), and `test-userspace.ps1 -NoBuild` (`userspace`) all **PASS**.

## Hardware Auto-Driver, Official hashkinetic.com Auto-Update & Initial FOSS Bundle Wave (commit `98f7f5e`)

Observed on Windows 10 Home (rustc 1.95.0, QEMU 11.1.0 TCG) at commit `98f7f5e`:
- **Implemented:** `kernel/src/pure/kmod.rs` (`DetectedDevice`, `LinuxDriverEntry`, `AutoDriverAction`, `AutoDriverResolver::{resolve_on_boot, compatible_fallback}` for boot-time hardware detection, open-source Linux KPI driver auto-install, and safe class-compatible fallback), `kernel/src/pure/browser_sandbox.rs` (`OFFICIAL_OS_WEBSITE = "https://hashkinetic.com"`, `default_homepage_origin`), `kernel/src/pure/update.rs` (`OFFICIAL_WEBSITE`, `DEFAULT_UPDATE_BASE_URL = "https://hashkinetic.com/updates/"`, `RemoteUpdateManifest`, `AutoUpdateChecker` enforcing HTTPS-only official URL, Ed25519 signature, anti-downgrade, and A/B inactive-slot staging), `kernel/src/pure/compat_mgr.rs` (`FossBundleEntry`, `default_initial_foss_bundle` with 8 license-audited FOSS apps), and `kernel/src/pure/hkpkg.rs` (`plan_initial_bundle_install` with duplicate-ID and SHA-256 preflight validation).
- **Host unit & regression tests:** `kernel` lib **604 passed, 0 failed, 2 ignored**; `tools/kernel-regressions` **18 passed, 0 failed, 0 ignored**.
- **Debug build & QEMU acceptance:** `scripts/build.ps1 -Profile debug`, `test-boot.ps1 -NoBuild` (`desktop screenshot 1280x800`, `boot-512-4`, `boot-nohpet`), and `test-userspace.ps1 -NoBuild` (`userspace`) all **PASS**.

## Experimental NTFS filesystem write API

The alloc/core kernel-library API now exposes typed journal-protected operations only
with `experimental-ntfs-write` plus explicit runtime opt-in and non-overlapping external
reservations. The pinned offline upstream adapter uses the same Session for mutations
and Windows replay. No HKOS-created NTFS marker or reformat is required; boot identity
and volume capacity are preserved. Observed results are recorded separately in
`docs/ntfs-api-summary.json` and `NTFS-WRITE-API.md`.
The separate `ntfs-write-test` feature now wires a restricted same-size resident overwrite
into the kernel filesystem initialization path, selected only by an external opt-in journal.
Observed: 204 original + 630 API journal/recovery cases, 34 native resident fault cases;
83 default/92 API/93 native kernel tests; 49 host harness tests. UEFI QEMU whole-volume
and GPT writes/reboots pass, as does default-kernel whole-image preservation. Independent
ntfscat readback, ntfsfix --no-action and GPT fdisk inspection pass; VHDX roundtrip is exact.
Full native engine/ACL/writable-VFS and physical/Windows qualification remain open;
ordinary NTFS mounts and the native `0x0080` refusal are unchanged. The native slice supports
only the pre-existing disposable file, not create/grow/rename/unlink or pending Windows logs.

## M1-01 — Boot and platform: implementation complete for QEMU, gate pending Windows rerun

Observed (`test-boot.ps1`, fault scripts, 1/2/4/8 vCPUs, 256–512 MiB):
- Loader unchanged in behaviour; kernel now owns the machine after handoff.
- Kernel validates `BootInfo` v2 (`test-bad-boot-info.ps1` → `HKOS_BOOT_INFO_INVALID`).
- Per-CPU GDT/TSS with IST stacks (double fault, NMI, machine check); full 256-vector IDT
  with a common entry that saves every register; exceptions print vector, error code,
  CR2/CR3 and all registers; user faults kill only the process.
- **Genuine nested double fault**: `test-double-fault.ps1` switches to an unmapped stack,
  the #PF cannot be delivered, the CPU raises #DF on IST1 (`HKOS_DOUBLE_FAULT_STACK_OK`).
- Kernel page tables: HHDM at 0xFFFF800000000000 (2 MiB pages, UC for non-RAM, WT for the
  framebuffer), kernel image identity-mapped 4 KiB with W^X (`HKOS_KERNEL_WX_OK`), null page unmapped,
  NX/WP/SMEP/UMIP enabled when present.
- ACPI RSDP/XSDT/RSDT with checksums; MADT (LAPIC, x2APIC entries, IOAPIC, overrides, NMI), FADT
  (S5 sleep type parsed from DSDT for shutdown, reset register), HPET/MCFG addresses recorded.
- 8259 PIC remapped and masked; local APIC (xAPIC MMIO; x2APIC MSR mode if firmware enabled it);
  APIC timer and TSC calibrated against PIT channel 2; periodic 100 Hz timer on every CPU.
- I/O APIC routing with ISA override handling (keyboard, mouse, COM1).
- **SMP**: real-mode→long-mode trampoline below 1 MiB, INIT-SIPI-SIPI, every enabled MADT CPU
  brought online (`HKOS_SMP_OK started=3 online=4`; 8 vCPUs also observed).
- Panic path: message + frame-pointer backtrace on serial, other CPUs halted by IPI, red screen.
- Packaging: `scripts/package.ps1` (release build + SHA256SUMS) and `scripts/test-package.ps1`.

Legacy BIOS boot: observed (`test-bios.ps1`, SeaBIOS in QEMU q35 and i440fx "pc"): MBR loader -> E820 map, VBE
1280x800 framebuffer, ACPI RSDP scan -> long mode -> the same kernel; desktop reached, 4 CPUs online, a data disk
next to the BIOS boot disk was formatted and persisted while the boot disk was left untouched. Needs LBA (INT 13h
extensions) disks; not tried on real BIOS hardware or with CSM firmware.
HPET: mapped from the ACPI HPET table and used as the timer-calibration reference (observed on q35 and pc;
`q35,hpet=off` falls back to the PIT, `test-boot.ps1`).
ACPI AML: DSDT + SSDTs run by the `stable-aml` crate (stable-Rust fork of rust-osdev `aml`); `\_PIC(1)` selects APIC
mode, `\_S5` gives the soft-off sleep type, and the root bridge `_PRT` routes each bus-0 PCI function to a GSI with
trigger/polarity (observed: q35 SATA -> GSI 16 level; i440fx e1000 -> GSI 11 via link device, using the firmware
Interrupt Line when the link `_CRS` evaluates to 0). Drivers still poll; using these routes is the next M1-05 step.
Not done: _PRT behind PCI bridges, ACPI events/SCI, battery/thermal/buttons; physical-hardware validation.

## M1-02 — Kernel execution: core implemented

Observed: ring-3 processes from ELF in the initramfs, SYSCALL/SYSRET MSRs (+ `int 0x80`), preemptive
priority round-robin across CPUs, kernel and user threads, sleeping, wait queues, futexes, bounded
message channels, capability handle table with rights, process exit cleanup and reaping,
`fork`, `kill`, per-process CPU accounting, `ps`. Acceptance programs: `threads` (futex mutex across
8 threads), `ipc` (200 round trips), `fuzz` (20–50k random syscalls with hostile pointers; found and
fixed an overflow), `crash` (user write to kernel/null/code → only that process dies). Kernel SMP
stress (`HKOS_SCHED_STRESS_OK`, 16 threads).

Also observed (`m102`, 9 threads under 4 CPUs; `test-m102.ps1` with `-cpu max` and 2 NUMA nodes):
- FPU: XSAVE/XRSTOR with XCR0 = x87|SSE|AVX (AVX-512 enabled when the CPU has it), FXSAVE fallback;
  xmm0-7, per-thread MXCSR and ymm0-3 patterns survive 200-300 switches per thread (`avx=ok`).
- TLS: per-thread FS base (`SET_FS_BASE`) stays correct across switches.
- Signals: `sigaction`/`signal`/`sigreturn`, per-thread masks (`sigprocmask`, signal blocked while its
  handler runs), repeated signals queued (3 sent while masked -> 3 handler runs after unmask), uncaught
  signal terminates with -sig, SIGKILL uncatchable and refused against self.
- Priority inheritance: kernel PI locks (`pi_lock`/`pi_unlock`); a background owner observed boosted to
  the waiting interactive thread's priority (0, base 2) and dropping back to 2 after unlock; transitive
  up to 8 owners; handoff to the highest-priority waiter.
- Scheduler: per-CPU run queues, priority-ordered work stealing, NUMA-aware: SRAT parsed
  (`HKOS_NUMA nodes=2 cpu_nodes=0,0,1,1`), same-node CPUs are preferred for stealing and placement.
- Fixed an SMP deadlock (about 1 in 20 boots under host load, seen as the bios-pc hang): a CPU spun
  under the scheduler lock for a task still switching out on another CPU that needed that lock.
  After the fix: 80/80 loaded BIOS boots completed.
- NUMA memory: frames are allocated from the calling CPU's node first (falls back to any node);
  `HKOS_NUMA_ALLOC_OK nodes=2` checks each node hands out frames the SRAT places on that node.
- PI locks held by an exiting thread pass to the best waiter, which gets return value 1 (owner died).
- Priority floor per process: inherited by children, can only be raised; after `set_priority_floor(1)`
  a request for priority 0 fails with EPERM, also in a forked grandchild.
Not done in M1-02: page cache/heap memory is not migrated between nodes; which programs keep UI priority
is decided by inheritance only (no login/permission policy yet); no physical NUMA machine tested.

## M1-03 — Memory and GC: implemented

Observed: buddy allocator (orders 0–10) over all conventional + reclaimed boot-services memory, with
double-free rejection and fragmentation stats (`HKOS_FRAME_STRESS_OK`, leak check); zero-on-reuse
(`HKOS_ZERO_ON_REUSE_OK`); slab heap (8 size classes) backing Rust `alloc`; guarded kernel stacks;
per-process address spaces with VMAs, demand paging, munmap with splitting, copy-on-write with frame
refcounts (`forktest`), W^X enforced for user mmap (`memtest`); `hkos-gc` generational tracing collector
with write barrier and remembered set (host tests + `gctest` pause percentiles).
- Bounded shared file page cache with LRU eviction, eight-page sequential readahead, dirty tracking and
  writeback; `mmap_file`/`msync` passed in QEMU (`HKOS_M103_OK`).
- Compressed anonymous swap is isolated by address-space root, with swap-in on faults, slot copying across
  fork and cleanup on unmap/exit. A preallocated HKFS2-internal swap file is preferred; bounded RAM swap
  (maximum 25% of RAM) is the fallback. Host tests cover capacity, corruption and ownership; four storage
  boots observed real disk writes/readback (`HKOS_SWAP_DISK_ROUNDTRIP ok`, 2,624 slots on 64 MiB).
- Transparent 2 MiB promotion of fully resident private anonymous regions, with safe demotion for partial
  unmap, fork and reclaim. QEMU observed four promotions and four demotions with data checks and frame
  recovery; multithreaded processes are excluded from promotion/reclaim to avoid a TLB-shootdown race.
- Per-process committed-memory quotas (one-way lowering, inherited across fork), working-set and
  fragmentation reporting, four pressure levels and waitable pressure-change notifications.
- OOM triage protects init, selects the largest eligible process, audits the kill and retries the fault;
  clean file pages are reclaimed first and writable anonymous pages swapped. Host policy tests pass.

Limits: physical-machine OOM/NUMA stress has not been run. QEMU M1-03 exercises file mappings, writeback,
quotas, huge-page lifecycle and statistics; actual low-memory swap/OOM recovery is covered by host policy
tests and the disk backend by direct integration readback, not claimed as a QEMU low-memory OOM test.

## M1-A9 boot-screen acceptance (6 Dec 2026)
QEMU UEFI with EDID modes 800x600, 1024x768 and 1920x1080 (boot-fail-test build): injected Network failure shown Failed and pinned as the panel's first red line; 2x300 lines from two producers at once all reached serial intact and in order per producer (found and fixed: contended serial writes used to interleave and corrupt lines); larger view keeps logo/byline/title visible and hides the icon row. boot-panic-test at 1024x768: panic screen shows the real reason and last 11 messages, other CPUs halted. Normal build: boot -> login -> desktop handoff unchanged. Layout tests 320x240..3840x2160 for normal and larger views. Scripts: tools/qemu-acceptance/. Not done: physical display profiles, legacy BIOS screen, 320x240/640x480 in QEMU (only layout-tested).

## M1-A8 boot screen controls (6 Dec 2026)
Keys on the boot screen: P/Space pause, Up/PgUp/Down/PgDn scroll back (pauses), End or L live, V larger view, S saves the report to /home/user/Documents/boot-log.txt, D details, M reduced motion. A failed stage stays pinned as the panel's first line; the panic screen lists the last kernel messages without waiting on locks. QEMU UEFI 1280x800 (boot-screen-test hold): pause, 10 rows back, larger view, save and live observed in screenshots/serial. Host test for paused/scroll/drop/resume. Not exercised: a real failed stage or panic on screen, other resolutions, BIOS, physical PCs.

## Session lock, protected login record, installer recheck, regression harness (6 Dec 2026)
- With a screen, /bin/init (user shell) now starts only after sign-in, and keyboard/serial input is dropped while the login or lock screen is up. QEMU UEFI: serial `echo` sent at the login screen produced nothing and no shell was running; after sign-in the shell started and answered serial input. Headless boots (no screen, no login) still start the shell at once.
- `/home/.hkos` (login hash, drive letters, desktop layout) is root-only by path: non-root cannot list, read, create, change or delete there; checked creates are owned by the caller (root records are root's). Host regression test added.
- Installer: right before writing, a reviewed blank disk is scanned completely again; an interrupted install resumes only with its own intent marker and zero data outside its new partitions. The disk serial is the hardware serial from ATA/NVMe IDENTIFY, rechecked with model and size before writing; USB disks report "(no serial reported)" and are named by model.
- tools/kernel-regressions compiles again (mock disk has model/serial): 9 passed. Kernel library: 176 passed, 2 ignored. Not tested: physical disks, BIOS boot, USB serial read.

## Desktop overview, goal organiser, saved desktops, Kinetic Terminal (6 Dec 2026)
Observed in QEMU UEFI 1280x800 with an HKFS2 data disk:
- Overview (Super+Tab or the grid button): four desktop previews (wallpaper + window outlines with titles, not live window pictures); a window was dragged with the mouse from desktop 1 to 4; clicking a name renamed desktop 3 to "research".
- Organizer: the typed goal "write my notes" put Files on desktop 1 (named after the goal) and Terminal/Settings on "Development"/"System", tiled. It runs offline with keyword rules (pure/workspaces.rs); no AI model is used because HKOS has no HTTPS yet and a built-in key would be exposed.
- Saving: names and window assignments are written to /home/.hkos/desktops.conf; after a restart and sign-in they came back (3 windows, names restored).
- Terminal: Tab completion (commands and paths), Up/Down history, Ctrl+C/L/U/W, Esc, Shift+PageUp scroll-back, coloured prompt/errors/folders, Windows/Linux style command names built into the shell (dir, type, cls, copy, move, del, md, rd, tree, head, tail, wc, grep, touch, history, tasklist, taskkill, ipconfig...). These are HKOS built-ins, not real Windows or Linux programs; other Windows/Linux commands are not available.
Host tests: 175 passed (2 ignored). Not tested: BIOS, physical PCs, live-session (no disk) restore.

## Virtual desktops (6 Dec 2026)
Observed in QEMU UEFI 1280x800: four desktops with a 1-4 switcher on the taskbar (active desktop lit cyan, dot = desktop has windows), a "Desktop N of 4" indicator on each switch, Super+1..4 / Ctrl+Super+Left/Right to switch, Super+Shift+1..4 to move the focused window; opening an app already on another desktop switches there. Start now opens on Super release so Super shortcuts don't flash it. Host tests: 2 new desktop-switching tests. Not tested: mouse clicks on the switcher, dock layout, physical PCs.

## Kinetic Glass desktop, part 4: reference desktop look (6 Dec 2026)
Observed in QEMU UEFI 1280x800: Aurora Ring wallpaper (original, generated for HKOS, built in as QOI and scaled to the screen), centre HKOS mark + wordmark + tagline, top-left HKOS mark with "HKOS 0.1 / Kinetic Glass Edition", HKOS mark as the Start orb, full Kinetic taskbar (default) with app tiles, sound/network/clock/notifications tray, Start menu with header buttons, search, sections, pinned grid and recent files, right column with clock + weather slot (not set up), System Pulse ring, quick controls and real session notifications. Host tests: 169 passed (QOI decoder, launcher sections added). Not shown because not implemented: virtual desktops, weather data, GPU/battery/Bluetooth/brightness, user name from the account.

## Kinetic Glass desktop, part 3 (6 Dec 2026)
Observed in QEMU UEFI 1280x800 (debug build, 2 CPUs, live session): new Start menu (user header, typed search filtering real apps, pinned grid, files from My Documents, Restart/Shut down; Lock only with a local password), floating dock and full-width taskbar switchable in Settings, Kinetic Terminal with session tab (opens at sign-in only in developer mode), collapsible right widgets with quick controls and Kinetic Pulse (CPU from per-CPU idle ticks, memory, HKFS2 usage), Kinetic Focus veil on background windows, settings saved (`HKOS_APPEARANCE_SAVED ... dock=false`). Sound events logged (`HKOS_SOUND startup`, `login`); PC-speaker audio was not listened to. Theme tokens, launcher search, snapping, sound motif and appearance parsing have host tests (168 kernel-library tests pass, 2 ignored). Not run: window-drag snapping in QEMU, BIOS, 4K, physical hardware, performance targets. Not implemented: live thumbnails, taskbar drag/badges/context menus/auto-hide/per-monitor, terminal tabs/splits/search/copy-paste/PTY, the remaining named effects, HDA audio and sound files, weather/battery/Bluetooth/GPU readings, compositor surfaces with damage tracking.

## M1-09/M1-10 — Desktop: early interactive preview

Observed (screenshots via QEMU monitor): wallpaper, My Computer / My Documents / My Network at top-left,
Recycle Bin bottom-right, taskbar with Start button, task buttons and clock; Start menu opens on click and
closes on any outside click; windows drag, minimise, maximise, close; Win+arrows snap, Alt+Tab, Alt+F4, Win+D;
Terminal window bound to the console; file browser over the VFS with delete-to-Recycle-Bin; System
Information window. Software rendering only, one monitor, no compositor effects, no accessibility yet.

## M1-04 — Storage: first persistent storage implemented

Observed (`test-storage.ps1`, three boots on one 64 MiB disk image):
- AHCI SATA driver (polled DMA, IDENTIFY, READ/WRITE DMA EXT, FLUSH CACHE).
- GPT parsing with header and entry CRC checks; MBR parsing. A completely blank disk is initialised
  with a protective MBR + GPT and an `HKOSDATA` partition; any other disk (including the FAT boot
  disk) is logged as foreign and never written. Fresh GPTs now include backup structures.
- HKFS2 on-disk filesystem: superblock with CRC, block bitmap, inode table, directories, files up to
  ~4 GiB (direct, indirect, double-indirect blocks). Metadata changes are journaled (write-ahead,
  CRC-checked commit record, replay on mount); file data is copy-on-write into fresh blocks, and freed
  blocks are reused only after commit. A host test cuts power at every single write of a transaction and
  checks the volume always mounts with either the old or the new state.
- Only changed files are written on sync (`syncd` every 2 s, shell `sync`). A volume with a damaged
  superblock is refused, not reformatted (`test-storage.ps1` boot 4). Valid HKFS0001 snapshots are
  imported to RAM without modifying the disk; in-place migration is disabled because it destroys
  the rollback source before migration completes. Damaged legacy snapshots are refused.
- HKFS2 metadata is mounted without reading file contents. Ordinary reads load on first access; file
  mappings fetch individual 4 KiB blocks through the page cache. `stat` reports backing/loaded state.
- Non-destructive `fsck` checks geometry, reachable inodes, directory kinds, block ranges, duplicate
  references and allocated-block bitmap consistency. It reports unreachable allocated inodes but never repairs.
- Persistent uid/gid/mode bits, directory traversal/open/write permission checks, a 64 MiB per-user data
  quota, content indexing (`find`), and on-disk snapshots (`snapshot`, `snapshots`, `snapshot restore ID`).
- Foreign FAT12/16/32, exFAT, NTFS, ext4, Btrfs and XFS currently mount read-only below `/mnt`; the earlier
  read-only-first scope is superseded by Marco's safe read/write request. Writes are not enabled yet.
  NTFS handles resident/nonresident data, sparse runs,
  LZNT1, ATTRIBUTE_LIST extents, INDEX_ROOT and INDEX_ALLOCATION subnodes with update-sequence fixups.
- ext4 handles extents (including internal nodes), legacy indirect blocks, 64-bit group descriptors and directories.
  Btrfs handles chunk mapping, SINGLE/DUP profiles, internal/leaf trees, inline and uncompressed regular extents.
  XFS handles v5 short-form directories, extent directories (data blocks are scanned without trusting leaf indexes),
  packed extents and allocation-group inode translation. All imports remain bounded (8 MiB per file).
- Foreign superblocks are checked before blank-disk formatting. This fixed a QEMU-observed bug where an all-zero
  Btrfs partition-table area reached the format path; the fixed Btrfs/XFS QEMU tests compare whole-image hashes
  before and after boot and leave the volumes byte-for-byte unchanged. Encrypted NTFS, compressed Btrfs, inline
  ext4 data and unsupported multi-device Btrfs profiles fail safely rather than returning fabricated data.

Observed in sandbox QEMU 10.2: `HKOS_M104_OK permissions=true quota=true index=true fsck=true`, snapshot
create/restore, foreign FAT read-only mount, and multi-boot lazy restoration/mode/snapshot persistence.
Damaged HKFS2 superblocks remain refused. Host: 54 default unit tests pass, including NTFS allocated-index/
attribute-list/LZNT1 tests; an opt-in real-image test passes 400-file directories and exact 256 KiB files on
Linux-generated ext4, Btrfs and XFS images. QEMU reads nested files on all three Linux filesystems.
The complete `scripts/test.ps1` regression finished successfully on 2026-12-06 (exit 0): host tests,
UEFI/legacy BIOS boots, userspace, AVX/NUMA, storage/NVMe/USB, networking/TCP, security,
intentional fault tests and release-preview packaging. This is sandbox evidence, not physical-hardware certification.
Not done: exhaustive Windows-generated NTFS testing, NTFS alternate streams/EFS, Btrfs compression and multi-device
profiles, XFS B-tree-root inode format, full mount/unmount UI and snapshots UI. Physical devices and real Windows/
Linux interoperability remain untested. virtio-blk and USB storage are tracked with M1-05.

### Safe-write prerequisites (2026-12-06)
- Automatic disk/partition formatting now requires a successful full-byte zero scan, not just a zero
  header or known-signature probe. Autoformat scans are capped at 256 MiB; larger targets require a future
  explicit formatting workflow and remain untouched. Partition ranges and GPT entry sizes are bounded;
  fresh GPTs include checksummed backup entries and a backup header.
- A damaged legacy snapshot is refused and valid legacy sources are preserved (RAM import only).
  Restored paths are restricted to `/home` and `/trash`, never system files. A zeroed HKFS2 superblock with
  data elsewhere must be refused. `test-storage.ps1` now tests zero-header and unknown-tail images with
  whole-image SHA-256 preservation checks.
- SATA/NVMe reads and writes share sector-alignment, overflow and bounds checks before driver dispatch;
  this covers existing 512-byte controllers only, not new hardware support.
- `tools/diskguard` is a Rust **development-host** offline regular-image backup/verification/recovery
  tool, not an HKOS application or a physical-disk repair utility. It refuses existing destinations,
  busy images and corrupt backups, verifies source/copy readback, and recovers into a new image.
- Observed: six DiskGuard host tests pass; real ext4 image CLI backup, verification and recovery pass,
  including corrupt-backup/overwrite refusal and unchanged-original SHA-256. Kernel safety tests pass.
- Remaining: native foreign-format mutations and journal/checksum/recovery/security semantics, dirty/
  hibernated-volume policy enforcement for writes, per-format reference-OS power-loss tests, reviewed
  repair/format tool ports, physical-device recovery and independent security review. No guarantee of
  universal disk compatibility, fastest boot, or recovery after losing all backup copies is claimed.

### Foreign-write increment (2026-12-06)
- Added experimental `DiskGuard ext4-create`: Rust host orchestration creates one new root file
  (uid/gid 0, mode 0600, nonempty <=8 MiB) in a new offline whole-filesystem image. Trusted host
  e2fsprogs 1.47.4 performs mutation and independent `e2fsck -fn` checks; file dump/readback and
  original/output SHA-256 checks precede no-replace publication. Original remains the rollback image.
- No kernel/VFS write path was enabled. NTFS/Btrfs/XFS mutation backends explicitly fail closed.
  Strict tested ext4 feature masks reject unknown/read-only/security-sensitive layouts and dirty/error
  volumes. Existing files/destinations, nested paths and command-injection characters are refused.
- Observed: real existing ext4 image file creation passed; eight default host tests and six
  generated-image integration tests passed (creation/readback/recovery, overwrite refusal, dirty-state
  refusal, metadata-corruption refusal, read-only flag refusal and process termination immediately
  after a staged mutation with original/backup recovery). This is process-interruption evidence,
  not physical-media power-loss simulation. No full OS suite rerun for this host-only change.
- Remaining: native NTFS/ext4/Btrfs/XFS write engines (allocation/deletion/rename/metadata), per-format
  journal/COW/log replay, HKOS permission integration, real raw-storage power-loss/fault injection and
  Windows/Linux interoperability. Host tooling is not a port or a claim of complete write support.

### Native ext4 increment (2026-12-06)
- Added an attributed MIT pure-Rust reference-driver port in `ext4/`, adapted to
  alloc/core without host file I/O, SSE-dependent CRC or a Linux kernel. Native
  allocation, pwrite, truncate, create/mkdir, rename, unlink/rmdir, checksum and
  JBD2 commit/replay code is now available behind a conservative Session boundary.
- Session preflight is read-only, requires clean/known-feature ext4 with a clean
  internal journal and a bounded subset audit, and refuses incomplete audits.
  Permission/traversal checks honor uid/gid/mode and immutable/append-only flags;
  links, xattr-bearing mutable inodes and non-root creation are refused until
  complete security/atomic-ownership integration exists.
- Observed: nine native integration tests passed (six in the full sweep run, then
  three added sticky-directory/link/xattr security tests); 1,728 sector/flush-cut cases
  exercised seven mutations in two storage models. Of those, 33 torn-checksum
  cases refused unchanged and recovered a separate image from a verified backup;
  they did NOT automatically replay and restoration loses post-backup changes.
  The final sweep rerun passed. Normal-kernel gate boot preserved the entire
  UUID-marked foreign image unchanged and exposed it read-only; all 65 kernel
  host regression tests passed (one existing opt-in image test ignored). The full
  OS regression suite was not rerun for this increment.
- Observed: opt-in QEMU native writes, shell readback and reboot persistence pass
  on UEFI/SATA, UEFI/NVMe and legacy-BIOS/SATA; e2fsck -fn passes after each boot,
  and the separately retained full fixture backups remain unchanged.
- A larger debug ELF initially exceeded the loader's 32 MiB file bound; disabling
  the optional port's debug sections reduced the tested ELF to 29,235,968 bytes
  without increasing boot buffers. Both UEFI and BIOS tests then passed.
- NOT complete: production ext4 VFS write mounts, unprovisioned-volume torn-metadata repair,
  native full-backup management on physical drives, native non-root ownership/ACL
  integration, physical power-loss testing, malicious-image/security audit and
  arbitrary real-world ext4 layouts. Native NTFS/Btrfs/XFS mutation engines remain
  unimplemented. Production foreign mounts remain read-only; the kernel test is
  opt-in and restricted to a disposable 32 MiB test UUID, not general real drives.

### Self-contained ext4 recovery and NTFS foundation (2026-12-06)
- Added a native alloc/core whole-write redo adapter with explicit same-partition
  trailer reservation, complete zero scan, redundant geometry/UUID anchors,
  checksum/bounds/readback validation and durable payload/commit/home ordering.
  Session refuses unprotected devices; cache wrappers preserve the capability.
  It does not resize a filesystem or reformat/take existing data.
- Reopen repairs protected torn writes before primary-checksum validation, then
  replays JBD2. Native release audits and completes orphan processing before
  marking the qualified profile clean. This closes the earlier FUTURE-write tear
  gap on provisioned volumes, not damage predating provision or arbitrary media loss.
- Observed final native suite: 13 tests passed, 5,052 sector/flush interruptions
  across seven operations/two models all recovered on the same volume and passed
  e2fsck; zero backup restores. Also 96 intra-sector tears, interrupted replay,
  damaged committed payload, forged target and foreign/full trailer refusal pass.
- Observed `test-native-ext4-recovery.ps1`: genuinely invalid primary-superblock
  checksums recovered in actual QEMU kernels on UEFI/SATA, UEFI/NVMe and legacy
  BIOS/SATA; shell-visible payload and untouched-file readback, reboot persistence,
  e2fsck -fn and original/backup SHA-256 preservation pass on all three paths.
  The rerun normal-kernel gate also preserves the whole foreign image unchanged.
  A first boot exposed missing capability propagation and the recovery-marker bit
  being rejected by the clean-volume feature mask; both are fixed and rerun.
- Added the first native NTFS in-memory resident-overwrite planner: exact before-
  image/data comparison, stale-reference/metadata-record/USA bounds checks,
  sector-fixup regeneration, security/name preservation and supplied-LSN encoding.
  Five synthetic NTFS tests pass; all 70 kernel host tests pass, one existing test
  ignored. This is NOT an NTFS disk writer or a Windows interoperability result.
- Still gated: physical-drive ext4 writes, broad security/ownership/ACL integration,
  unreserved/full-size volumes, false flushes, lost/corrupt redo payloads, historical
  tears and arbitrary layouts. Other OSes cannot replay HKOS's trailer; recover in
  HKOS before handing an interrupted image to them. CRC is not authentication.
  NTFS still needs $LogFile/$Secure, dirty/hibernation policy, parent-index/time/USN
  transactions, nonresident allocation and Windows validation before writes.
  No full OS suite or physical-device/Windows test rerun for this increment.
  Save hardening: 507 accidentally staged ext4 outputs and 120 older tracked
  BIOS/mkbios outputs were excluded without deleting local binaries. Host build
  defaults and explicit commands now use the already-excluded root target folder;
  the platform-managed ignore file was not changed. The recovery command was
  rerun successfully there, and eight DiskGuard tests/five NTFS tests passed.

### NTFS native preflight and Windows image (2026-12-06)
Native bounded read-only preflight now checks boot geometry/backups, MFT run maps and mirrors,
volume flags, MFT allocation/live records, hibernation, log cleanliness/restart structures and a
security-metadata subset. It cannot grant writes or clear flags. Read-only import bugs found by
the live test were fixed: raw NTFS/empty-MBR probing, short terminal index entries/NODE-END bits,
fragmented MFT lookup and attribute flags versus instance IDs. VCN/run overflow cases are bounded.

Observed final host run: 83 tests passed, two optional image tests ignored. The real NTFS corpus
ran separately and passed, including all 697 read-failure boundaries, dirty/unknown flags,
hibernation and damaged metadata, with originals unchanged. Actual UEFI/SATA QEMU clean and
hibernated boots passed native diagnostics, refused shell writes, original file readback and
whole-image SHA-256 preservation. Reference checks were ntfsfix --no-action, not Windows chkdsk.

The provided Windows test.vhdx was read-only inspected and converted/extracted into new temporary
copies. Original hash verification passed. Its NTFS 3.1 partition has 0x0080 volume flags;
preflight refuses at Volume/VolumeFlags. This does not establish corruption, and later checks
were not claimed as run. Full writable NTFS, LFS recovery, SID/DACL enforcement, Windows flag
qualification and physical-device write/power-loss certification remain unfinished. No full OS
suite rerun. See NTFS-VALIDATION.md for commands, scope and limits.

### Upstream NTFS engine qualification (2026-12-06)
Host-only harness tools/ntfs-eval evaluates unmodified MIT/Apache rust-fs-ntfs 0.11.0 at
143ee2a723f6d8f9c97d7b323cd85d6a7b3463aa. The final complete runner exits 0, retaining
diagnostic failures rather than representing completion as write qualification.

Observed: supplied VHDX original SHA-256 unchanged; read-only upstream scan checks 40 records
with zero findings. Creation, resident overwrite, 8 KiB nonresident growth, rename and unlink
pass on disposable copies; all four completed-operation copies pass ntfsfix --no-action and
independent ntfscat verifies the grown payload. Dirty-copy mutation refusal preserves its hash.
204 sector/flush-cut and half-sector-tear cases produce 152 recovery/consistency/content failures:
create 24/36, grow 61/76, rename 42/56, unlink 25/36. 84 refuse recovery preparation; 65 return
Ok(None) while new checker findings remain (overlapping diagnostic categories). Normal error
rollback and Windows replay are not durable journalling of all new mutations. Three of four
retained damaged-create samples pass shallow ntfsfix checks, demonstrating their limits.

All 15 upstream Windows-authored interrupted-log fixtures replay successfully: 34,178 recovered
file sizes/SHA-256 hashes and complete workload inventories match Windows manifests. Clean-log
reinspection performs no additional writes. Direct replay of the retired LFS 1.1 clean template
is refused; the harness skips it rather than overriding version/dirty flags. Windows chkdsk was
not run here. 27 Rust host/parser/transport tests and three Python staging safety tests pass;
one optional image test is ignored. No full OS suite or physical power-loss test rerun.

Actual HKOS preflight still refuses the supplied 0x0080 state; its existing bounded read-only
importer refuses both the original and seeded image. The upstream std/libc/mutex code is not
linked into HKOS. Native alloc/core port, HKOS importer compatibility, account/SID/DACL policy,
durable new-write transactions and Windows/physical-device validation remain open. All normal
foreign mounts remain read-only. See NTFS-ENGINE-EVALUATION.md and docs/ntfs-engine-*.json*.

### HKOS operation-journal NTFS experiment (2026-12-06)
Pinned rust-fs-ntfs remains unmodified and host-only, including Windows crash-log replay.
An alloc/core HKOS operation layer stages every tested mutation and flush, commits a bounded,
checksummed before/final-sector payload to separately reserved storage before any home write,
and recovers HKOS intent before upstream replay. Explicit full-zero-scan provisioning takes no
space from NTFS; volume/anchor binding, bounds, readback and whole-volume digests guard recovery.
Normal foreign mounts and physical-drive writes remain disabled.

Observed on disposable copies of the supplied Windows image: all 204 original sector/flush-cut
and half-sector-tear cases pass (create 36, grow 76, rename 56, unlink 36). Another 476 journal/
extra-home-boundary cases and 154 interrupted-recovery cases pass: 834 total, zero failures,
no backup restore. Per-invocation independent write-through oracles verify entire-volume old-or-new
SHA-256, including untouched bytes; timestamps are not patched or normalized. 37 Rust tests pass,
one optional image test ignored; three Python staging tests pass. All 15 Windows replay fixtures
and 34,178 workload hashes/inventories pass again; four completed copies pass ntfsfix --no-action,
and independent ntfscat verifies the entire 8 KiB growth. Uploaded image stays read-only/preserved.

The foreground runner reached its deadline during the replay-fixture stage, AFTER completing
all 834 faults. Remaining fixtures were resumed with the identical binary/manifests; final summary
is assembled from those actual results, not reported as an uninterrupted full-run exit 0.
No native NTFS engine link/boot, full OS regression, Windows chkdsk or physical-drive test was run.
HKOS still rejects 0x0080 and its importer still rejects this image. Real caches/reordering/4Kn,
SID/DACL authorization, native integration and Windows interoperability remain blockers. An
interrupted volume must recover with its intact HKOS journal before Windows takes ownership;
missing/corrupt logs, false flushes and arbitrary historical damage are not guaranteed recoverable.
See NTFS-JOURNAL-EVALUATION.md and docs/ntfs-journal-*.json*.

### Boot display and measurements (2026-12-06)
Real processors/security/storage/network/input/shell stage states drive a bounded-rate animated icon
display. Loading icons bounce; completed icons remain lit, unavailable/degraded states are distinct.
The display task relinquishes framebuffer ownership before desktop rendering and adds no artificial
delay. `HKOS_BOOT_STAGE` logs stage elapsed milliseconds (not firmware-to-login boot time).
The current preview still enters the development desktop directly: secure accounts and shell login
are not implemented. Final full `scripts/test.ps1` passed (exit 0, 2026-12-06), including 65 kernel
tests, six DiskGuard tests, UEFI/BIOS, SATA/NVMe, USB, networking/TCP, security, deliberate fault tests,
all eight storage boots (including both legacy fixtures), and release packaging. QEMU screenshots
verify the active storage icon bouncing while the completed processor icon stays lit, followed by
the desktop. The 128 MiB blank-SATA visual run logged storage initialization at 4397 ms; this includes
full safety scans and initial formatting and is not a normal boot or a cross-OS performance benchmark.

## M1-05 — Devices: minimal

PCI enumeration (port I/O config space), PS/2 keyboard/mouse, COM1, RTC, AHCI (M1-04).
NVMe (polled admin + one I/O queue, 512-byte namespaces): observed in QEMU, `test-nvme.ps1` — HKFS2 formatted on a
blank NVMe disk and a file survived reboot. Block layer serves NVMe and SATA; 64-bit BARs above RAM are mapped uncached.
xHCI USB (polled, BIOS hand-off, port reset, address, HID boot protocol): observed `test-usb.ps1` — QEMU usb-kbd and
usb-mouse enumerated; text typed on the USB keyboard reached the shell (manual run). Shell `devices` lists PCI, disks, NIC.
Not done: USB hubs, mass storage, MSI/MSI-X and interrupts (all polled), virtio, PCIe ECAM, IOMMU, hot-plug.
Not tried on real hardware.

## M1-06 — Networking: first slice implemented

Observed (`test-network.ps1 -Internet`, QEMU user networking): e1000 driver (polled rings), DHCP lease
10.0.2.15, ARP, ICMP echo (`ping 10.0.2.2` 3/3, ping to a public host), DNS A lookup of example.com.
The OS also answers incoming pings and ARP. Shell: `ifconfig`, `ping`, `nslookup`.
Host tests cover checksums, IPv4 parse/corruption, DHCP and DNS encoding/decoding.
TCP (client): three-way handshake, MSS option, in-order receive with window, go-back-N retransmit with
exponential back-off, FIN/RST; `TcpStream` in the user runtime; shell `http`, `tcpsend`. Observed: echo
round trip to a host listener, `http example.com`, a 300 000-byte download complete, `test-tcp.ps1` (200 000 bytes).
Not done: TCP listen/accept, TIME_WAIT, out-of-order reassembly, congestion control, IPv6, TLS, IRQ-driven RX, other NICs (virtio-net, Realtek,
Intel I2xx variants beyond e1000/82574 IDs), Wi-Fi, firewall, network UI.

## M1-07 — Security foundations: first slice implemented

Observed (`test-security.ps1`): crypto provider v1 known-answer self-test at boot (SHA-256, HMAC-SHA-256
RFC 4231, ChaCha20 RFC 8439, XTS-AES IEEE 1619 vector 1, Argon2id RFC 9106 vector); kernel CSPRNG
(ChaCha20 with fast key erasure, periodic reseed) seeded from health-checked RDSEED/RDRAND plus TSC
jitter. Without a hardware RNG (default QEMU CPU) it reports DEGRADED and refuses long-term key
material; with `-cpu max` it reports hardware-seeded. If the self-test fails, random and crypto
services are disabled. ASLR of user stack and mmap base (two runs observed with different layouts).
Audit log of exec, kill, denied kill, entropy state and refused volumes. Shell: `security`, `random`,
`audit`. Implementations come from RustCrypto crates (sha2, hmac, chacha20, aes in constant-time
software mode, argon2); XTS mode is a small local wrapper checked against the IEEE vector.
Not done: Secure Boot chain, signed updates and rollback protection, TPM, disk encryption wired to
HKFS2 (AES-XTS exists, key management/recovery key workflow does not), authenticated file
encryption, user accounts and login, capability permissions beyond handle rights, sandboxing, PIE
executables (program images are still at fixed addresses), TLS, post-quantum algorithms
(ML-KEM/ML-DSA/SLH-DSA), independent security review.

## M1-08 through M1-26

### Non-resident NTFS API and interoperability increment (2026-12-06)
- Added atomic create-with-data and compare-before-extend operations to the experimental
  staged API, implemented by the pinned **host-only** engine; native runlist validation
  adds signed fragmentation, overlap, geometry and initialized-size refusal checks.
- Observed: 1,908 exhaustive home/journal sector/flush/half-sector interruption cases
  pass on a 4 MiB NTFS-3G-created disposable volume, with whole-image old-or-new checks
  and idempotent recovery. Create 8 KiB, extend to 20 KiB, stale-prefix refusal and
  non-resident deletion pass on both Linux-created and supplied Windows-created copies.
- All three completed phases for both creators pass the new fdisk/sfdisk, ntfsfix
  --no-action, ntfscat hash and ntfsls deletion checks. The previous QEMU-written
  resident GPT image also passes this checker; no new non-resident kernel boot is claimed.
  Source files remain unchanged. 96 kernel-library tests, 49 host harness tests and
  seven Python safety tests pass (two/three optional Rust tests ignored respectively).
- The 32 MiB foreground fault attempt timed out; its optimized background retry was
  cancelled, not reported complete. The final 4 MiB repeatable runner exits zero.
- Added a Windows read-only chkdsk/copy/readback runner, but **Windows chkdsk was not run**.
  Full native allocation/index/mutation/log/security integration, HKOS NTFS formatting,
  full OS regression and real-drive qualification remain unfinished. Normal mounts
  stay read-only. See NTFS-INTEROPERABILITY.md and docs/ntfs-nonresident-summary.json.

Not implemented (M1-08 has only `init` restarting the shell; M1-12 has the native `hkos_rt` runtime and shell).
No Windows, Linux or macOS application compatibility exists.

## Quota release and boot-information robustness fixes (2026-12-06)
- VFS quota accounting now subtracts shrinkage, accepts reductions even when over quota,
  and rejects overflowing growth. In-place VFS/cache overwrites pass the final logical
  size, so shorter write endpoints cannot accidentally release quota. Truncation updates
  contents, size hint and quota under one file lock before cache invalidation.
- BootInfo rejects overflowing memory-map/initramfs/framebuffer ranges and framebuffer
  byte products. Descriptor access checks multiplication, mapping-offset addition, map
  end and record bounds before dereference; zero descriptor stride safely yields zero.
  These are firmware/loader-boundary robustness fixes, not an application-exploit claim.
- Observed: formerly accepted overflowing map/initramfs reproducers now return false;
  all 10 BootInfo tests pass in debug and release, 101 kernel-library tests pass (two
  optional tests ignored), and three BIOS-library tests pass. Native user/kernel/UEFI
  builds succeed with the installed cross-toolchain. Actual UEFI QEMU user syscalls pass
  overwrite, truncate, exact quota readback and subsequent-write checks, with both
  HKOS_QUOTA_SHRINK_REGRESSION_OK true and the full HKOS_M104_OK success marker.
  test-quota.ps1 is included in scripts/test.ps1. Full OS regression, a new legacy BIOS
  boot and physical-hardware validation were not run for this focused correction.

## Caller authorization and failure-atomicity corrections (2026-12-06)
- Content search now carries the caller's uid/gid, checks directory read/search and
  ancestor traversal permissions, and checks file read rights before lazy loading.
  Removed the global content-match cache so revoked permissions and stale paths cannot
  remain searchable. The final result path is permission-checked again.
- Global snapshot create/list/restore are root-only at both syscall and persistence
  entry points. The ordinary development session is uid 1000 and receives EPERM;
  the shell now reports listing errors rather than silently treating refusal as empty.
  Snapshot paths are restricted to the persistent user roots before restoration.
- Kill and every signal delivery check same-user ownership or root; group membership
  does not grant process control. Existing self-kill and early-process protections
  remain. The kernel's trusted OOM triage retains its internal termination path.
- Failed fork/exec first-thread creation removes registration, clears inherited handles,
  and destroys the child address space. Fork flushes parent COW permission changes
  even when address-space duplication fails. Channel pair publication rolls back both
  handles on copyout failure, including partial output, while holding the table stable.
- Mapped-file writeback returns typed I/O/quota failures through MSYNC and MUNMAP.
  Unmap performs all fallible writeback preparation before dropping mappings or frames;
  reclaim skips unsavable pages. Forced process teardown logs unsaved-data errors and
  frees retained frames; it cannot promise to save data after an application exits.
- HKFS2 keeps ordered pointer blocks, metadata overlay and pending frees until commit
  succeeds; failed commit intent is frozen against further mutation until retried.
  Persistence publishes each batch's sync records and backing IDs only after commit,
  propagates lazy read errors, and rolls back failed staged operations' volatile state.
- Preview packaging uses sibling staging and checksum verification before publication,
  restores the old directory on publication failure and retains a last-good backup
  after success; no existing preview is recursively deleted before preparation.
- Observed: 107 kernel-library tests pass (two optional tests ignored), including
  retained-intent retry at each write/flush site of a bounded indirect-file transaction.
  Seven host tests execute the actual VFS/persistence/VM/process modules with mock
  hardware, including 64 failed forks and 64 failed execs with stable process/frame
  counts, 512 failed channel publications, denied foreign-owned lazy reads, quota/load
  failure retention, failed reclaim, authorized snapshot readback and sync retry.
  PowerShell 7 on Linux passes four injected preparation/publication failures and
  successful publication with the previous preview preserved.
- Native user/kernel/UEFI/BIOS builds succeeded. Four QEMU runs pass: UEFI and legacy
  BIOS actual uid-1000 permission, channel-copyout and mapped-writeback regressions,
  followed by separate reboot/readback/fsck checks on the same SATA data image.
  The existing quota/M1-04 program also passes on both boot paths.
- Not run for this request: the complete OS regression suite, a complete release
  preview build/package boot, Windows-host packaging, physical hardware or concurrent
  multi-user sign-in tests. These corrections do not qualify native foreign writes.
  See docs/security-failure-atomicity.md for the checked-path inventory and commands.

## G06-E/G07-D TCP hardening and user RNG (observed)
- RST: SYN-SENT accepts only ACK==snd_nxt; established accepts only exact rcv_nxt, in-window RSTs get a challenge ACK, others dropped.
- Zero window: no data sent; persist timer sends 1-byte probes that do not count toward the retry abort.
- ISN drawn from kernel CSPRNG; connect fails with EAGAIN if RNG unavailable.
- GETRANDOM returns EAGAIN unless hardware-seeded; flag bit0 opts into degraded entropy.
- Observed: 102 kernel-library tests passed (2 ignored), incl. rst_validation and zero_window_sends_nothing; kernel x86_64-unknown-none release build succeeded. QEMU TCP runs, full suite, BIOS and physical hardware NOT run for this change.

## M1-A1 reproducible build and preview package (observed)
- Toolchain pinned in rust-toolchain.toml (Rust 1.95.0 + none/uefi targets); kernel release build succeeded with it.
- BootInfo overflow validation and last-known-good preview retention were completed earlier (see above).
- Preview package now adds Start-HKOS.cmd, TROUBLESHOOTING.md, BUILD-INFO.txt (git revision, rustc); SHA256SUMS covers binaries, launcher and build info.
- Launcher verifies all checksums before boot, auto-finds QEMU/firmware, supports -LegacyBios. Observed under PowerShell 7 (Linux) with a stub QEMU: intact package launched, tampered image refused with exit 1. doctor.ps1 had pre-existing parse errors (try inside hashtable), fixed; all three scripts parse cleanly.
- NOT run here: package.ps1 / test-package.ps1 on Windows, real QEMU boot of the new package.

## M1-A2 live USB (partial, observed)
- New tools/mkliveusb (fatfs MIT + own GPT): reproducible 128 MiB GPT/FAT32 ESP image; readback-verified; 3 unit tests pass. fdisk shows one EFI System partition, sgdisk -v "No problems found", fsck.fat -n exit 0, INITRAMFS byte-identical. (Fixed fatfs 0.3.6 bug writing long-name entries before ./.. .)
- QEMU 10.2 + OVMF, image attached only as xHCI usb-storage stick: reached HKOS_DESKTOP_READY 1280x800 (screenshot checked); USB keyboard typed `ps` and it ran; USB mouse detected (hid=mouse). USB tablet is not supported (hid=none). Storage stage "Unavailable" (no USB mass-storage driver; system runs from RAM).
- Open for A2: no login screen exists yet; Windows-hosted run of test-live-usb.ps1 / package.ps1 not run; no physical PC USB boot; Secure Boot unsigned.

## M1-A3 startup screen (observed)
- Real-state screen: inactive (Waiting) icons, bouncing Loading, Ready/Limited/Unavailable/Failed colours and words; progress bar = finished stages / 6 (no estimates, no delays).
- Details view (D) shows each stage's state, measured duration and the real fact recorded by the kernel (CPUs online, RNG status, disks/HKFS2, network adapter, keyboard); also logged as HKOS_BOOT_DETAIL. Reduced motion (M) replaces bouncing with a static frame.
- Responsive layout is a host-tested pure function: everything fits at 320x240 up to 3840x2160 (compact mode drops labels below ~90 px cells). 104 kernel-library tests pass (2 ignored).
- QEMU UEFI 1280x800: six rapid screenshots showed real stage changes and bar 0->5 of 6; boot-screen-test feature screenshot (docs/m1-a3-boot-screen-details.png) showed details + reduced motion.
- Not verified: pressing D/M live (QEMU boot screen lasts ~0.3 s and keys sent arrived before input init); other resolutions on real QEMU/firmware; the branded logo is M1-A10; physical displays untested. Choices are not yet remembered between boots.

## M1-A10 creator-branded boot (observed)
- First HKOS frame after firmware hand-off is now the branded screen (old splash with a hard-coded 30% bar removed): original HK hexagon logo with handwritten "by Marco Pascalini" (Dancing Script, OFL) underneath, title, icons and real progress bar. Static artwork, so reduced motion needs no change; text equivalent logged as HKOS_BOOT_BRAND.
- Layout host-tested 320x240..3840x2160 (logo 36-176 px; title dropped below 300 px height). 107 kernel-library tests pass (2 ignored).
- QEMU screenshots: 800x600, 1280x800, 1920x1080 (UEFI ESP) and 1280x800 from the live-USB stick (docs/m1-a10-boot-usb.png).
- Found and fixed: 1920x1080 boot panicked (8.3 MB canvas > 4 MiB buddy max). Buddy MAX_ORDER 10->14 and alloc_in now splits blocks larger than a NUMA range; 2-node QEMU NUMA_ALLOC_OK, kernel-regressions 8/8.
- Not verified: Windows-hosted run, physical displays, legacy BIOS screen.

## M1-A4 installer, first stage (observed)
- Installer core `kernel/src/pure/installer.rs` + host front end `tools/hkinstall` for disposable images (docs/installer.md). 112 kernel-library tests pass (2 ignored), incl. 6 installer tests: layouts, kept partitions, refusals, edit validation, device-bound confirmation, every-sector cut/tear old-or-new GPT + identity preservation.
- Wrong confirmation phrase: image unchanged. Blank 512 MiB image: install + `verify` (HKFS2 fsck) OK; `sfdisk -l` shows EFI System + HKOS; `fsck.fat -n` clean on ESP.
- QEMU UEFI q35 SATA booted the installed image alone twice: GPT partitions=2, HKFS2 mounted (not reformatted), shell reached; second boot restored=5 files.
- Existing GPT with a 200 MiB Linux partition: contents SHA-256, PARTUUID and attributes unchanged; `sfdisk --verify` no errors; 3 partitions.
- Found and fixed: release kernel double-faulted (kernel stack overflow, 64 KiB) right after HKFS2 mount on every disk-backed boot; kernel stacks now 128 KiB; release live-USB + blank SATA disk then reached the shell.
- Not done: in-OS graphical installer, real block devices, ESP sharing/dual boot, disk GUID preservation, BIOS installs, physical drives, Windows run. M1-A4 remains open.
- In-OS installer screen (Start -> Install HKOS) with offline error help: 115 kernel-library tests pass (2 ignored; 3 wizard tests). QEMU UEFI release, installed image + blank 1 GiB disk: background disk check, live disk marked, blank disk review showed ESP + HKOSDATA, wrong phrase refused with explanation, F1 help explained it, correct phrase logged HKOS_INSTALLER_CONFIRMED; target disk stayed all zeros (no in-OS writes yet). Screenshot docs/m1-a4-installer-review.png.

## M1-A4 in-OS installation (6 Dec 2026)
Observed: the in-OS wizard now writes the confirmed plan: re-checks the target still matches what was reviewed, clones the live ESP with per-chunk CRC readback, formats HKFS2, publishes GPT backup-first/primary-last with a flush per write, then re-reads the table and fsck's the root. 120 kernel-library tests passed (2 ignored), incl. install/resume, changed-device refusal and interruption cuts (old-or-new table, resumable). QEMU UEFI: live image on SATA disk 0 -> blank 1 GiB SATA disk 1 via keyboard-driven wizard reached HKOS_INSTALLER_OK; `hkinstall verify` and sfdisk accepted the disk; the installed disk booted alone to HKOS_DESKTOP_READY with HKFS2 mounted. Installer restyled to Kinetic Glass (docs/m1-a4-installer-kinetic-glass.png).
Not tested: physical drives, live session booted from a USB stick (USB storage not in the block layer, so no live ESP source there), existing-GPT targets in QEMU, legacy BIOS installs, ESP sharing.
Update: USB mass storage (Bulk-Only Transport, SCSI READ/WRITE 10/16, strict CSW checks, stall recovery) on the polled xHCI driver; USB disks join the block layer after boot-time persistence selection, so they are never auto-formatted. Observed in QEMU UEFI: booted from an xHCI usb-storage live image, installed onto a blank SATA disk (HKOS_INSTALLER_OK, hkinstall verify OK), installed disk booted alone with HKFS2 mounted; USB stick + USB keyboard + mouse together reached the desktop (hid_devices=2 storage=1). 125 kernel tests passed. Not tested: physical USB sticks, UAS-only devices, hubs, 4K-sector drives (refused).

## M1-A4 hubs, UAS, legacy BIOS, shared ESP (6 Dec 2026)
Observed in QEMU:
- USB 1.1/2.0 hub enumeration (FS hub, BOT stick + USB keyboard + mouse behind it). Install from a stick behind a hub passed (`hkinstall verify` OK).
- UAS-only device (usb-uas) at SuperSpeed with streams and at high speed with READY IUs. Install from a UAS live disk passed; the live image stayed byte-identical.
- Hybrid live USB (GPT ESP + BIOS boot partition + stage 1 in the protective MBR) booted under SeaBIOS and installed. The installed disk booted under both SeaBIOS and OVMF.
- Shared ESP: on a Windows-like disk (100 MiB FAT32 ESP + data partition), the installer added only \EFI\HKOS. The data partition SHA-256 and bootmgfw.efi stayed unchanged, and fsck.fat was clean. The live loader then added a "HashKineticOS" short-form HD() boot entry and restarted into it; the disk later booted from another port.
- Tests: 130 kernel tests, plus fat32w tests with mtools/fsck.fat, including interruption cuts.
Not tested: real Windows ESPs, BitLocker/Fast Startup machines, real hubs/UAS sticks, USB 3 hubs (code path present), vendor firmware dropping boot entries (one-attempt guard, then a manual firmware boot-menu step).

## M1-A5 clean shutdown and restart (6 Dec 2026)
- Start > Shut Down / Restart now write back cached file data, commit HKFS2 and flush every disk before powering off; if any step fails, nothing is turned off and the desktop explains why (kernel/src/pure/power.rs, acpi::clean).
- Programs may request power changes only as root (non-root gets "permission denied"); unknown requests are rejected. Suspend/hibernate/fast restore are not offered.
- Observed: 135 kernel tests passed (2 ignored), incl. 5 new power/authorization tests. QEMU UEFI: Start menu Shut Down logged `HKOS_CLEAN_POWER op=Shutdown page_cache=true volume=true disks=true` after `HKOS_PERSIST_SYNC changes=3` and QEMU exited; Restart logged op=Restart; the next boot restored the saved files. `safety` regression reported `HKOS_CALLER_PERMISSIONS_OK true` with the new power checks; terminal `shutdown`/`reboot` print the refusal.
- Not tested: refusal path in a real boot (unit-tested only), legacy BIOS, physical PCs.

## M1-A6 boot text panel (6 Dec 2026)
- Branded screen, icons and progress bar unchanged; a black MS-DOS-style text panel sits directly under the progress bar: two-thirds of screen width, centred, height fitted to the space left (3-18 lines), newest lines shown, long lines wrapped at spaces. Green = OK, amber = warning, red = failure, light grey otherwise. D shows the per-stage details table inside the same panel.
- Lines come only from real stage events (start, facts, final state with measured time); 128-line bounded buffer, control characters removed. Feeding every kernel message (M1-A7) is not done yet.
- Observed: 139 kernel tests passed (2 ignored), including panel-fits-screen checks for 320x240 to 3840x2160, wrap, bounded buffer and tail tests. QEMU UEFI screenshot at 1920x1080 (docs/m1-a6-boot-terminal-1080p.png) and 1280x800 showed the panel fully on screen. Small screen sizes were checked by the layout tests only (QEMU firmware ignored the requested low resolutions). Legacy BIOS and physical displays not tested.

## M1-A7 all kernel messages + Boot Log window (6 Dec 2026)
- Every kernel message (kprintln) is also copied, in order, into a bounded 512-line boot log from the very first kernel line, so messages from before the screen exists appear in the boot panel once it is drawn. Copying never waits: a busy log counts the line as dropped (reported in exports). Serial output unchanged. Lines with password/passwd/secret/token/private key/key= are cut at the word and marked [redacted].
- Start > Boot Log shows a startup report (per-stage state/time/facts, problems found with likely cause and suggested steps, then all messages) and saves the same text to /home/user/Documents/boot-log.txt each time it is opened.
- Problem explanations are built-in offline rules; no AI model is called (HKOS has no HTTPS yet and no shared AI key may be built in; see memory "Installer AI error help").
- Observed: 143 kernel tests passed (2 ignored) incl. redaction, summary, export tests. QEMU UEFI: Start > Boot Log opened the report (docs/m1-a7-boot-log-window.png), logged `HKOS_BOOT_LOG_SAVED true bytes=3884 first_message=HKOS_KERNEL_ENTRY_OK`, i.e. the first kernel line, emitted before `HKOS_BOOT_DISPLAY_READY`. Not tested: high log volume/concurrency stress (A9), legacy BIOS, physical PCs. Loader (pre-kernel) lines are serial only.

## Drive letters + Kinetic Glass desktop first slice (M1-C26 partial) (6 Dec 2026)
- Every partition gets a drive letter whatever its format: C: = HKOS system (/), A:/B: reserved, D:..Z: for all other partitions in disk/partition order, including unreadable formats (listed "not readable yet"). Paths such as `D:\dir\file` work in every program's file calls; `drives` lists them in the terminal; My Computer shows the table. Letters follow disk order (not yet remembered per partition across hardware changes). Foreign volumes stay read-only.
- Desktop restyled toward the approved Kinetic Glass Midnight reference: aurora wallpaper (navy/violet with cyan and violet ribbons, stars), smoked-glass taskbar with HK start orb and cyan active-app glow, dark translucent windows with cyan lit edge, glass Start menu, dark file browser. Desktop icons, login screen, widgets, blur and animation are not done.
- Observed: 146 kernel tests passed (2 ignored) incl. 3 drive-letter tests. QEMU UEFI with a GPT disk holding FAT + ext4 + an empty partition: C: HKFS2, D:/E: FAT, F: ext4, G: Unknown; `ls E:` listed HELLO.TXT, `cat F:\readme.txt` printed "linux", `ls Z:` reported no such file. Screenshot docs/m1-c26-kinetic-glass-desktop-drives.png. Legacy BIOS and physical PCs not tested.

## Kinetic Glass desktop completion + persistent drive letters (observed 2026-12-06)
- Login: glass sign-in screen before the desktop (clock/date, avatar ring, password with Tab reveal, arrow button, restart / shut down / animations controls). First boot with HKFS2 asks for a new password twice; stored as Argon2id + random salt in `/home/.hkos/login` (mode 0600), refused when entropy is degraded. Wrong passwords wait 5 s after 3 failures, doubling to 300 s. Start → Lock and Win+L relock. Live (no HKFS2) sessions sign in without a password. Not yet: multiple accounts, disk encryption, privilege separation from the session user.
- Desktop: frosted glass icons (My Computer, My Documents, My Network, Terminal, Recycle Bin) with hover lift; widgets for clock + month calendar, CPUs/uptime/memory, drives, network — all live values; real box-blur (3 passes) behind windows, Start menu, taskbar, widgets and login card; ease-out window open, Start menu slide and login card rise, all disabled by reduced motion.
- Drive letters remembered per partition (GPT unique GUID, or MBR signature + start sector) in `/home/.hkos/drive-letters.conf`; absent partitions keep their letter until letters run out.
- Observed in QEMU UEFI q35 (-cpu max, 1280x800): boot 1 created password, D:/E: on disk A; boot 2 with a new disk inserted before A: wrong password refused, right one accepted, A kept D:/E:, new partitions got G:/H:; boot 3 with the new disk removed: table loaded unchanged. 159 kernel-library tests passed (2 ignored). Not run: full regression, legacy BIOS, physical PCs, login under qemu64 without RDRAND (refuses to create a password, by design).

## Kinetic Glass rendering upgrade (observed 2026-12-06)
- Typography: antialiased vector text via fontdue 0.9 (MIT/Apache, no_std) with Inter Regular/SemiBold/Light and JetBrains Mono (SIL OFL, Latin subset, licenses in kernel/assets/fonts); kerning, bounded glyph cache, mono fallback for missing glyphs, DPI × text-size scaling, measured ellipsis and word wrap (pure/typography.rs, host-tested). All desktop, login, widget, installer and boot-screen text now goes through it; the panic screen keeps the bitmap font.
- Rendering: antialiased rounded rects (per-corner radii), rings, discs, lines, soft layered shadows, shared glass card; Kinetic UI kit (ui/kit.rs) with button, slider, switch, progress and status controls and explicit states.
- Settings → Appearance: window opacity, background blur, text size (100–200%), animations; saved to /home/.hkos/appearance.conf.
- UEFI loader kernel buffer raised to 64 MiB (debug kernel is 37 MB).
- Observed in QEMU UEFI 1280×800: fonts load (HKOS_FONTS_READY), login, desktop, Start menu and Settings render; settings changes saved. 162 kernel-library tests passed (2 ignored). Not run: full regression, BIOS, 1440p/4K screens, physical PCs.
- Not done from the target spec: separate per-window compositor surfaces/damage tracking, HarfBuzz shaping (complex scripts), Noto coverage, PNG/JPEG/SVG assets, 150–250-icon library, 12 photographic wallpapers, sound identity, GPU acceleration, user-space UI isolation.

## M1-T1..T5 test dashboard (6 Dec 2026)
Observed: `scripts/test-dashboard-selftest.ps1` passed under PowerShell 7.6.5 on Linux (pass/fail/skip/timeout/cancel statuses, rerun-failed, saved logs and summary.json, token-guarded controls, preview open/close, QEMU start-failure report, dashboard stays open). Not observed: Windows PowerShell/Windows browser run, real QEMU preview window.

## M1-B3 networking: HTTPS slice (6 Dec 2026)
Observed in QEMU UEFI (`test-https.ps1`, `-cpu max`, QEMU user networking with host internet): `netdiag` PASS for adapter, DHCP address, gateway ping, DNS, clock, secure random, TCP 443 and HTTPS; `https example.com/` TLS 1.3 (TLS13_AES_128_GCM_SHA256) with verified certificate, chunked body decoded to 577 bytes with sha256 shown, saved to /home/user/example.html and read back; expired.badssl.com, wrong.host.badssl.com and self-signed.badssl.com refused with the matching certificate error; http:// refused by `https`. Without a hardware RNG (default QEMU CPU) TLS refuses to start and netdiag names the cause. Also fixed: graphical login blocked every serial QEMU test; the harness now presses Enter for live sessions (test-network -Internet, test-tcp, test-security, test-userspace pass again). Host: 187 kernel tests pass (new: civil time, HTTP framing, 50 000 random packets through DNS/DHCP/IPv4/UDP/ARP/TCP parsers). Not done: IPv6, settings UI, other NICs, TCP out-of-order reassembly, physical NICs, RTC set to local time (Windows dual-boot) not handled.

## M1-B3 networking: adapters, IPv6, TCP reassembly (6 Dec 2026)
- Drivers: Intel e1000 family (8254x/82571-4 IDs), virtio-net legacy/transitional (1af4:1000), Realtek RTL8139; polled, one adapter (drivers/nic.rs).
- IPv6: EUI-64 link-local, router solicitation, SLAAC from autonomous /64 RA prefixes, NS/NA answering and neighbor cache, ICMPv6 echo (`ping6`), RDNSS/MTU recorded. Not yet: TCP/UDP/DNS over IPv6, DAD, extension headers.
- TCP: bounded out-of-order queue (32 segments, window-trimmed), host tests incl. sequence wrap.
- Observed: kernel host tests 195 passed; `test-nics.ps1` in QEMU 10.2 UEFI passed for e1000, e1000e, virtio-net-pci and rtl8139 (DHCP, ping 3/3, SLAAC fec0::, ping6 fe80::2 2/2). Physical NICs untested.

## M1-B3 networking: My Network settings, IPv6 DNS/TCP/web, terminal tools (6 Dec 2026)
- My Network window: automatic or fixed IPv4 (address/prefix, gateway) and IPv6 (address/prefix, optional gateway), up to 3 DNS servers each; validated (pure/netcfg.rs), saved root-owned in /home/.hkos/network.conf, applied without reboot. Programs need root (NET_SETTINGS_SET).
- IPv6: UDP with mandatory checksum, DNS AAAA (over IPv4 or IPv6 servers), TCP over IPv6, HTTP/HTTPS over IPv6 (`curl -6`, `[v6]` URLs), traceroute probes (v4/v6).
- Terminal: ipconfig, ifconfig, ip, ping/-6, tracert/traceroute, nslookup/dig/host, netstat/ss, route, arp, getmac, netsh, curl/wget, nc/telnet port checks, PowerShell Get-Net*, Resolve-DnsName, Test-Connection, Test-NetConnection, Invoke-WebRequest/RestMethod, New-NetIPAddress, Set-DnsClientServerAddress (HKOS implementations; `nethelp`).
- Observed: kernel host tests (net, net6, netcfg) pass; `test-network-tools.ps1 -Internet` PASS in QEMU UEFI (e1000): ipconfig/ip/route/arp/Get-Net*, ping v4/v6, tracert -6, real AAAA answers for example.com, HTTP over IPv6 to the host (fec0::2), Test-NetConnection/nc over IPv6, HTTPS over IPv4. test-https and test-tcp still pass.
- Not observed: the My Network window itself in QEMU (not opened or saved in a test run), fixed-address operation end to end, HTTPS to an internet site over IPv6 (the test host has no IPv6 internet), test-nics on the other adapters after this change, physical NICs.

## M1-B3 complete in QEMU (6 Dec 2026)
- Modern-only virtio-net (virtio 1.0 PCI capabilities, 1af4:1041, 12-byte header) beside the legacy path.
- Hardware clock option (Settings): local-time CMOS clock for Windows dual-boot plus time-zone offset; TIME_UNIX/TLS use real UTC, desktop shows local time, ext4 timestamps use UTC (pure/civil_time.rs tests).
- Observed: `tools/qemu-acceptance/my_network.py` drove the My Network window by keyboard: fixed 10.0.2.50/24 + fec0::50/64 + 2 IPv4 / 1 IPv6 DNS saved and applied live, an invalid gateway refused without applying, then ipconfig, ping v4/v6, DNS and HTTP over IPv6 worked on the fixed addresses; clock rows saved rtc=local offset=+120. `test-nics.ps1` PASS for e1000, e1000e, virtio-net-pci, virtio-modern, rtl8139; test-network -Internet, test-network-tools -Internet, test-https, test-tcp PASS; 205 kernel host tests pass.
- Not observed: HTTPS to an internet site over IPv6 (the test host has no IPv6 internet), physical network cards, settings kept across a restart on an installed disk (live session only).

## M1-B1 — complete (QEMU/host evidence; Windows tests waived by Marco)
- Host regressions 11/11 (5 consecutive parallel runs): new fork copy-on-write memory isolation and per-user private-file isolation tests; quota reset made order-independent.
- QEMU UEFI (Linux host): test-safety, test-security, test-fault passed. Physical hardware not tested.
- M1 count: 17/73 (A1–A10, T1–T5, B1, B3; A1/A2/A4 accepted on QEMU evidence). B2 next.

## M1-B2 — complete (QEMU/host evidence)
- Multiple local accounts: first account `user` (uid 1000, admin); admin adds accounts with F2 on the sign-in screen (admin password, name, password twice); Left/Right picks the account. QEMU: wrong admin password refused, `anna` uid 1001 added, after restart admin password refused for anna and anna signed in as uid 1001.
- Session programs run as the signed-in uid; new accounts get a private /home/<name> (0700). Known gap: desktop paths still use /home/user for every account; directory ownership is not persisted, so a new home's owner is only guaranteed in the session that created it.
- Ed25519 strict verification (ed25519-dalek, soft backend) with RFC 8032 KAT in the boot self-test (HKOS_CRYPTO_SELFTEST_OK observed in QEMU).
- Full-disk encryption: not available in M1 (Marco's decision).
- M1 count: 18/73.

## M1-B4 native half — in progress
- kernel/src/pure/update.rs: signed manifest (exact-bytes signature, strict parser), channel and anti-downgrade against highest confirmed version, image size+SHA-256, A/B slots with 3 trial boots and automatic rollback, user cancel, strict state file. 4 host tests pass.
- Not yet: loader boot-slot selection, Updates window with progress, download/scheduled checks, release key provisioning.

## M1-D1 Linux runtime — first slice (6 Dec 2026)
Observed in QEMU (UEFI, q35, 2 CPUs) with `tools/qemu-acceptance/linux-setup.sh` + `linux_hello.py`: unmodified Debian 12
binaries ran on the HKOS kernel through the Linux personality with Debian's own glibc 2.36 loader (`ld-linux-x86-64.so.2`):
`hello` (greeting, `-g` argv, `--version`), coreutils `cat`, `ls` (with libselinux1 + libpcre2), `uname -a`, `pwd`, `wc`, `sort`; all exited 0.
Host tests: linux_abi (6) and real Debian/Ubuntu hello ELF checks. Not yet supported (return ENOSYS, logged as HKOS_LINUX_UNSUPPORTED):
fork/clone/execve/wait4, pipes, sockets, Linux signal handlers, threads, shared writable file mappings, symlinks, /proc beyond
/proc/self/exe, statx, non-PIE programs below the HKOS user base (e.g. busybox-static). Physical hardware not tested.

## M1-D1 Linux runtime — processes, threads, signals, pipes (6 Dec 2026)
Observed in QEMU (UEFI, q35, 2 CPUs), `linux_hello.py`: 25/25 checks passed, no kernel fault. Added and exercised:
fork/vfork/clone (processes and CLONE_THREAD threads with TLS, SETTID/CLEARTID + futex wake so `pthread_join` works),
execve/execveat in place (same pid, other threads ended, close-on-exec honoured, `#!` scripts, Linux `/bin/sh` -> dash),
wait4 (any/one child, WNOHANG, Linux status encoding), SIGCHLD to Linux parents, pipe/pipe2 (64 KiB, EOF, O_NONBLOCK,
EPIPE + SIGPIPE), rt_sigaction/rt_sigprocmask/rt_sigreturn/rt_sigsuspend/pause with real Linux rt_sigframe delivery,
kill/tkill/tgkill to other processes (same-user or root), statx, umask, mkdir/rmdir/unlink(at), chmod, fchdir, dup3,
FD_CLOEXEC, quote-aware argument splitting from the HKOS shell.
Evidence: probe `d1check` (host-built, Debian glibc at run time): 4 threads x 100000 mutex increments = 400000, SIGUSR1 handler,
blocked-then-unblocked signal, fork+exec `/bin/echo` through a pipe, exit status 7, SIGTERM-killed child, broken-pipe write = -1.
Debian dash 0.5.12: `ls | sort -r | head -n 2`, `$?` = 5 from a nested shell, `>` redirect then cat, `#!/bin/sh` script.
Host: kernel 246 tests (linux_abi 12), kernel-regressions 11/11 (harness repaired for the Linux fields).
Still open: sockets (AF_UNIX/AF_INET), real-time signals 32-64 (glibc cancellation/setxid), FPU state in signal frames,
process groups/job control/ptys, symlinks and fuller /proc, shared writable file maps, non-PIE programs below the HKOS user base,
SA_RESTART restarts. Physical hardware not tested.

## M1-D1 Linux runtime — completion slice (6 Dec 2026)
Added: real-time signals 32–64 (queued in order with si_value; sigqueue, rt_sigpending, rt_sigtimedwait),
x87/SSE/AVX state saved in signal frames (XSAVE image validated before restore), job control (process groups,
sessions, SIGSTOP/SIGTSTP/SIGCONT, waitpid WUNTRACED/WCONTINUED, kill to groups, console ^C/^Z/^\ to the
foreground group via TIOCSPGRP), symbolic links (persisted via HKFS2 mode flag; symlink/readlink/lstat, ELOOP,
initramfs links), copy-based rename, generated /proc (per-process status/stat/maps/cmdline/environ/fd/exe/task,
cpuinfo/meminfo/stat/uptime/mounts, /proc/sys/kernel), MAP_SHARED anonymous and file mappings (one frame per
object page; shm_open via /dev/shm), ftruncate, /dev/null|zero|urandom|full, sockets (AF_UNIX stream,
TCP client v4/v6, UDP v4), poll/ppoll/select/pselect6, merged-/usr program lookup.
Observed (QEMU, tools/qemu-acceptance/linux_distros.py, e1000 user networking): Fedora 40 bash 5.2/coreutils on
glibc 2.39, Alpine 3.20 BusyBox on musl 1.2.5, Debian-built D1 probes: all d1full/d1net checks passed, including
TCP to a host server, UDP echo and getaddrinfo via DNS. Kernel host tests 255 passed; regressions 11 passed.
Not done: fixed low-address (non-PIE ET_EXEC) programs are refused — the kernel image occupies 0x200000–0x7F4000
and must move to the higher half first. Also missing: hard links (EPERM), listening TCP, IPv6 UDP, netlink,
epoll/eventfd/memfd, ptys (/dev/ptmx), SIGTTIN/SIGTTOU, stop takes effect only when the blocking call returns.
Physical hardware untested.

## Add/Remove Programs on hk (7 Dec 2026)
Implemented native Start window over hk: installed/available catalogs and search, signed-list refresh,
dependency/version/download review, needed-by removal blocker, explicit skipped setup/removal-script
warning with acknowledgement, confirmed permanent removal, background bounded progress/errors.
Reviews bind the exact resolver plan and installed status; hk refuses changed state at apply time.
Repository remains Debian 12/bookworm main amd64; no Ubuntu/Fedora repository expansion.
Observed: user release, kernel debug and UEFI loader builds succeeded; pure kernel tests 295 passed,
2 ignored; actual process/VFS regressions 13 passed (including admin-only hk elevation, refusal of
a writable replacement tool and unapproved command arguments). The old regression mock was missing
the block-device unplug predicate; supplied a live-only fixture predicate, with no production change.
QEMU programs.py: 22 checks passed against Debian HTTPS in a fresh signed-in live administrator
session: signed index update, browse/search, dependency review, no apply without acknowledgement,
cancel, hello+3 dependency install, hello execution, libc6 removal refusal, confirmed hello removal,
database and executable absence, no kernel panic. Screenshots captured and inspected. Completion
markers now follow UI-state publication, avoiding test/input races while background refresh finishes.
Physical hardware and non-admin interactive desktop were not exercised; non-admin launch policy
was verified through the real process module in host regressions. Mouse automation missed an update
click in early runs; the completed workflow uses native keyboard controls and does not certify pointer
reliability. Package windows are transient. Scripts/service setup and full package rollback are absent.
This completes the requested window slice, not all of B4/M1: last reported M1 remains 14/73,
59 remaining; no unverified milestone completion is counted.

## Compatibility safety work (7 Dec 2026, Windows host)
- Linux file rename now validates before replacement and moves the existing node while holding the relevant parent-directory locks. File and symlink identity and hard links are retained; replacing a file does not send it to the Recycle Bin. Directory rename and crash-atomic persistence are not implemented by this change.
- Windows PE relocation parsing rejects arithmetic overflow, oversized or odd blocks and incomplete relocation directories.
- Observed with the installed stable Rust toolchain: user release, kernel debug, UEFI and BIOS builds succeeded; kernel host suite 296 passed, 2 ignored; process/VFS suite 14 passed; the expanded rename regression passed; PE parser suite 5 passed.
- Windows-host QEMU boot test failed at HKOS_KERNEL_FILE_ERROR: the debug kernel file was 69,773,472 bytes while the UEFI loader's BOOT_FILE_MAX is 64 MiB. No QEMU application compatibility or crash-atomicity result is claimed for these changes. Full Windows and Linux API, app and driver compatibility remains open.

## Windows-host boot and compatibility smoke tests (7 Dec 2026)
- Kernel debug profile now retains line-table debug information instead of full variable/type information; the resulting Windows-built kernel ELF was 32,071,936 bytes, under the UEFI loader's 64 MiB limit. The shared build helper rejects a kernel exceeding that limit.
- Observed with stable Rust on Windows and QEMU: UEFI boot reached the desktop and live-session shell. `test-boot.ps1` nevertheless failed its screenshot check: the captured image showed the login screen and the checker expected an older blue taskbar; its second no-HPET case did not run.
- New `scripts/test-compatibility-windows.ps1` builds a test-only image using hash-verified Alpine 3.20 packages and shipped Windows PE fixtures, then restores the normal loader/initramfs. In QEMU, fixed-address static BusyBox and dynamically linked musl BusyBox ran; a BusyBox shell created, renamed and read a file; the Windows probes reported 9 Win32 and 22 CRT checks passed and expected exit codes; the unsupported TrackPopupMenu import was reported explicitly. BusyBox also logged unsupported Linux syscall 40 and continued. This is a smoke test, not the full Linux distro and Windows GUI acceptance suites, and does not establish general app compatibility.

## Compatibility follow-up (7 Dec 2026)
- Added bounded Linux sendfile for a readable regular file to a writable console, with the input descriptor's ordinary file offset. Other output types and explicit offsets return EINVAL for application fallback; this is not complete sendfile support.
- PE import directories now require bounded descriptor and thunk terminators and reject incomplete directory metadata. Six PE parser tests passed on Windows with stable Rust, including the real executable fixture and malformed-directory cases.
- Windows-host user/kernel/UEFI/BIOS build passed. The QEMU compatibility smoke test passed again (static and dynamically linked Alpine BusyBox, file rename/read, 9 Win32 and 22 CRT checks, expected unsupported Win32 import); the earlier unsupported syscall 40 marker did not occur. One prior attempt was interrupted by a host log-file sharing collision during inspection and is not counted as a pass. Full application and driver compatibility remains open.

## Terminal compatibility slice (7 Dec 2026)
- Native terminal searches /bin, /usr/local/bin, /usr/bin and /usr/sbin for bare program names, preserves executable name case, tries .exe names, supports explicit relative and quoted executable paths, and reports discovered files with which/where. Six PowerShell-named shortcuts map to existing terminal actions and are explicitly described as shortcuts, not a PowerShell interpreter. Same-path copy/move is refused before truncation; hard-link and symlink aliases are not covered by this path-only check.
- Observed on Windows with stable Rust: user release, kernel, UEFI and BIOS builds passed. QEMU smoke test passed for Linux executable lookup, Windows .exe lookup, a relative Windows executable, Get-Location/Get-Content, same-path copy/move refusal and existing application probes (27 Win32 checks across three launches and 22 CRT checks). No registry implementation, real PowerShell interpreter or full DOS/Linux shell behavior is claimed.
- Reuse assessment: Microsoft's PowerShell is MIT-licensed but needs a functioning .NET runtime; BusyBox is GPL-2.0 and offers a shell and many Linux utilities (the test currently uses hash-pinned Alpine builds). Their separate compatibility, distribution and license requirements remain before they can be shipped. Sources: https://github.com/PowerShell/PowerShell and https://busybox.net/license.html.

## Windows initial thread and .NET diagnostic (7 Dec 2026)
- Initial PE32+ threads have x64 TEB stack bounds, self pointer and client IDs plus a partial PEB with image base; client IDs are written before thread publication. Scheduler saves/restores user GS independently of the kernel's per-CPU GS. Full TEB/PEB, extra Windows threads, registry and DLL loading remain absent.
- Windows-host build passed with stable Rust; host process/VFS regressions passed 14/14; QEMU native userspace suite passed. An MSVC-built freestanding Windows executable checked GS self pointer, stack limits and process/thread IDs through 80 sleeps. Three concurrent instances passed and exited zero in the 2-CPU QEMU compatibility test; existing Linux and Windows smoke checks also passed. This is not a full scheduler/security certification.
- .NET diagnostic: Windows already has .NET SDK 8.0.205 and runtime 10.0.15. A test-only QEMU image staged its dotnet.exe and hostfxr.dll, not the managed runtime. Before the GS change dotnet.exe faulted reading GS:0x30; afterward it reached the unsupported import api-ms-win-crt-stdio-l1-1-0.dll!__stdio_common_vsnwprintf_s and stopped. The local 10.0.15 Microsoft.NETCore.App directory is 80,039,705 bytes, exceeding the test initramfs 32 MiB limit. .NET is not installed or runnable in HKOS; the diagnostic records only the first encountered blocker.

## Compatibility API follow-up (7 Dec 2026)
- Linux sendfile now supports explicit offsets as well as the existing implicit-offset case for regular-file-to-console copies, with a 64 KiB maximum transfer per call. Other destination types still return EINVAL. A freestanding Linux syscall fixture checked explicit offset advancement, unchanged file position, implicit offset advancement, negative offset, invalid descriptors and an invalid pointer in QEMU.
- Added __stdio_common_vsnwprintf_s for a bounded ASCII/default-locale subset of the existing formatter. Unsupported syntax, length-modified strings, non-ASCII output, nondefault options/locales and invalid argument pointers fail; full UCRT wide formatting, invalid-parameter handlers and localization are not claimed. A real MSVC-built Windows fixture checked successful output, truncation, range errors, null-buffer handling, invalid arguments and unsupported formatting in QEMU. Formatter integer width/precision parsing now saturates rather than overflowing. Five formatter host tests passed; the generated Windows export list passed its check.
- Windows user/kernel/UEFI/BIOS build passed. Combined QEMU compatibility smoke test passed, including three concurrent TEB probes, the Linux sendfile probe, the Windows formatter probe and the existing Linux and Windows executable checks. The staged .NET host diagnostic now stops at unsupported kernel32.dll!RtlCaptureContext; managed runtime files were not included and .NET is not installed in HKOS.

## Application and responsiveness work (7 Dec 2026)
- Linux umask now sets and returns the per-process mask; file and directory creation apply the requested permission bits before publication, and fork/exec preserve the mask. A freestanding QEMU Linux probe checked creation modes, fork and exec. HKFS2 metadata now distinguishes zero permissions from legacy unset metadata and retains symlink/hard-link flags; real mock-disk remount regression passed. All 16 host process/VFS regressions passed. Existing HKFS2 directory-owner and broader filesystem semantics remain separate limitations.
- Windows user-mode RtlMoveMemory, RtlCopyMemory, RtlFillMemory and RtlZeroMemory transfer in bounded chunks; the MSVC-built QEMU fixture verified overlap in both directions across 64 KiB, copying, filling and zeroing. The combined Linux/Windows smoke test passed with the other existing probes. These are selected APIs, not complete Windows or Linux compatibility.
- Desktop pointer motion now requests a full frame only when visible hover state changes; plain movement otherwise uses cursor-only presentation. WHPX QEMU test with diagnostic counters: 35 cursor-only presents and 2 full frames during blank-area motion; entering an icon recorded a hover transition and full redraw. Earlier instrumentation using normal kernel logging disturbed the UI and failed its threshold; the corrected diagnostic uses serial-only output. This is a frame-work measurement on one VM, not a latency or GPU benchmark.
- The Windows preview launcher now tries QEMU WHPX CPU acceleration and falls back to TCG in auto mode; explicit hardware/software choices are available. Launcher selection tests passed, and a 4-vCPU WHPX guest reached the shell after serial output locking was corrected. An earlier 4-vCPU check reached the shell but failed a text marker because simultaneous serial writes interleaved. The desktop still uses CPU framebuffer rendering; no guest GPU driver or GPU acceleration is claimed. QEMU virtio-gpu and accelerated backends are candidates requiring guest-driver and API integration: https://www.qemu.org/docs/master/system/devices/virtio/virtio-gpu.html.

## Release4 Patch 001 — baseline reconciliation

Cumulative IPC source fix plus explicit channel/pipe statx arms. BIOS and signal matrix records reconciled against source and historical STATUS evidence. No fresh Rust build or QEMU run: tools unavailable in patch environment. Tickets 001–003 remain open pending acceptance. Source inventory: `python scripts/source-baseline.py` (save output outside repository).

## Release4 Patch 002 — BUILD-01
Shared Cargo build/run/test/check invocations enforce lockfiles. Missing required
initramfs binaries fail the loader build. Windows CI and build-evidence.ps1 record
source and output SHA-256 hashes for debug/release builds. No fresh Windows build,
QEMU run or byte-for-byte independent rebuild has been observed; BUILD-01 remains
unqualified. See docs/patch-002-qualification.md.

## Patch 003 (source only)
Preview integrity and boot evidence reconciliation implemented; Windows/QEMU qualification pending. See docs/patch-003-qualification.md.

## Patch 004 dashboard
Source changes for M1-T1/T4; JavaScript syntax checked only. Windows acceptance pending; see docs/patch-004-qualification.md.

## Patch 005 dashboard evidence
M1-T2 source changes; Windows runtime qualification pending. See docs/patch-005-qualification.md.

## Patch 006 interactive preview
M1-T3 source changes; runtime qualification pending. See docs/patch-006-qualification.md.

## Patch 007 practical controls
M1-T4 source changes: retry skipped steps, timeout visibility, cancellation exit confirmation and startup diagnostics. Windows runtime qualification pending.

## Patch 008 dashboard acceptance
Extended synthetic HTTP acceptance coverage; Windows execution and real QEMU/browser qualification pending. See docs/patch-008-qualification.md.

## Patch 009 regression gate
TEST-01 strict local suite wrapper and evidence capture added; Windows qualification pending. See docs/patch-009-qualification.md.

## Patch 010 qualification integration
Dashboard plan includes the full gate; local publication preflight checks source and package identity. No fresh Windows results. See docs/patch-010-qualification.md.

## Patch 011 — BOOT-01
Extended existing test-matrix.ps1 to 12 firmware/CPU/RAM cases with exact SMP counts, live login and screenshot checks. Integrated into dashboard and full suite. No fresh runtime results; physical USB not tested.

## Patch 012 — BOOT-02
Boot UI now labels terminal-stage progress, retains progress in expanded logs, bounds UTF-8 detail truncation, and uses compact text when icon rows cannot fit. Seven-stage layout tests updated. No fresh Rust or QEMU execution; visual and readiness qualification pending.

## Patch 013 — G01-A
Strengthened existing UEFI, BIOS and boot matrix marker requirements for payload loading, CPU features, framebuffer and memory protection. Existing dashboard and release gate run these tests. Windows runtime qualification pending; no physical disks accessed.

## Patch 014 — G01-B (partial)
Bounded PCI root swizzle candidates, desktop diagnostics and aligned AP IST allocation. Bridge-local AML routing, SCI/GPE, batteries and firmware thermal zones remain open. No fresh compilation or hardware results.

Patch 015: legacy ACPI fixed-event discovery and UI diagnostics added; tests unexecuted. G01-B remains open.

### Patch 016 — fixed ACPI button event decoding
Pure status/enable decoder and bounded acknowledgement mask added; System Information reports inactive delivery. Tests written, not executed. SCI/GPE delivery and hardware qualification remain open.

### Patch 017 — SCI candidate diagnostics
Independent PM1 bank decoding and passive IOAPIC/IRQ occupancy diagnostics integrated into System Information. No SCI activation; tests unexecuted.

### Patch 018 — bounded IRQ registry
Exclusive registration rejects replacement; explicit shared registration supports four static callbacks. IOAPIC mask helper and SCI callback-count diagnostics added. No runtime tests or SCI activation. G01-B remains open.

### Patch 019 — regression expectation corrections
User-reported Windows host run: 375 passed, 5 failed, 2 ignored. Four corruption tests incorrectly expected successful mount; now require Error::Corrupt. DNS test incorrectly expected an AAAA response to satisfy an A question; now requires rejection and separately tests matching NODATA. Production validation unchanged. Rerun pending. G01-B remains open.

### Patch 020 — host regression harness synchronization
Windows reported 26 compile errors in tools/kernel-regressions. Updated host adapters, real event module inclusion, mock memory capacity and authorization fixture via real process constructor. Production kernel unchanged. Host compile and runtime rerun pending; scheduler/personality behavior not qualified by mocks. G01-B remains blocked.

## Patch 021
Updated screenshot smoke checker for Kinetic Glass; five Python fixture tests passed locally. Windows QEMU screenshot rerun pending.

- Patch 022: runtime regression corrections; see docs/patch-022-qualification.md. Windows rerun pending.

## Patch 023 — BIOS staging
Moved staging from 256 MiB to 128 MiB with pre-copy E820 validation and kernel destination checks. GNU assembler passed; Rust/link/QEMU pending. Windows matrix previously 4 UEFI passes, first BIOS case failed. See docs/patch-023-qualification.md.

## Patch 024
Shared login readiness and TCP fixture corrections: see docs/patch-024-qualification.md. Runtime qualification pending.

## Patch 025 — build identity and degraded entropy regression
See docs/patch-025-qualification.md. Implementation delivered; runtime qualification pending.

## Patch 026 — serial prompt synchronization
Windows storage-2 confirms persistent login and file recovery; explicit sync absent. Narrow prompt detector correction and host regression added; Python equivalent replay passed, PowerShell/QEMU pending. See docs/patch-026-qualification.md.

## Patch 027
Source provenance and optional Git packaging implemented; Windows execution pending. Prior user release compilation and preview publication succeeded. See docs/patch-027-qualification.md.

## Patch 028
Regression harness checks current source fingerprint and both guest provenance markers; eight PowerShell fixtures added, execution pending. No new runtime qualification claimed.

## Patch 029 — exclusive legacy IRQ activation
User reports Patch 028 regression suite passed (raw results not supplied). Legacy IRQ ownership before hardware activation implemented; System Information and serial diagnostics added. New registry test unexecuted. G01-B remains open; see docs/patch-029-qualification.md.

## Patch 030 — shared IRQ ownership
Staged shared level-route registration and UI diagnostics implemented; no device activation. Rust and runtime qualification pending. See docs/patch-030-qualification.md.

## Patch 031 — bridge-local PCI routing candidates
Bounded common-name discovery with static _ADR matching, local _PRT lookup and UI distinction. Downstream activation remains disabled; arbitrary namespace discovery and runtime qualification pending. See docs/patch-031-qualification.md.

## Patch 032 — AML namespace discovery
Firmware device enumeration and dynamic ADR evaluation; segment-zero guard and GSI coverage. Qualification pending; see docs/patch-032-qualification.md.

## Patch 033 — MCFG validation
Validated allocation diagnostics and pure ECAM address calculation; no MMIO access enabled. Tests pending.

- Patch 034: default-off ECAM read comparison probe, existing uncached mappings only; serial/UI counts. Runtime qualification pending. No new mappings or ECAM writes.

## Patch 035
Opt-in pre-SMP ECAM mapping for known functions; UI and serial mapping counts. Archive verified; compilation and runtime pending. Writes remain disabled.

## Patch 036
Native-width PCI access and gated ECAM write primitive, no callers; AML legacy subword RMW removed. UI updated. Compilation and runtime pending. Conservative backlog closure baseline in docs/PROJECT_PROGRESS.md.

## Patch 037 — AML ownership compile fix
Windows build reported E0382 in Patch 036. Clone root into scopes to retain diagnostic ownership. Rebuild and runtime qualification pending. No ticket closure changes.

## Patch 038
Opt-in bounded nonzero-segment diagnostic enumeration and System Information display. User reports Patch 037 works. New code unqualified.

## Patch 039
MSI capability discovery bounds and cycle checks; System Information capability diagnostics. Tests pending; G01-B remains open. See docs/patch-039-qualification.md.

## Patch 040
Disabled unused unsafe MSI/MSI-X programming entry points pending ownership and BAR qualification; pure MSI-X extent/overlap validator and regression added. No runtime qualification.

## Patch 041
Single IRQ-safe MSI reservation/registration registry; rejects unreserved and duplicate registration, no vector reuse. UI counts; pure exhaustion test added. Device ownership and activation remain unqualified. Rust/QEMU tests pending.

## Patch 042
Segment/BDF-bound MSI registry, wrong-owner rejection and irreversible unpublished retirement; HAL and UI updated. No hardware activation or vector reuse. Compilation and runtime pending.

## Patch 043
Owner-checked MSI message preparation, rejects APIC IDs above 255 and reserved vectors; registered callbacks remain undispatchable until hardware publication. No publication API, hardware writes or recycling. UI published count. Compilation and runtime pending.

## Patch 044
MSI dispatch reference accounting under IRQ-safe registry lock, callbacks outside lock, checked completion and UI count. No hardware drain or activation; Rust/QEMU tests pending.

## Patch 045
Owner-checked cancellation of registered unpublished idle MSI reservations; clears callback under registry lock, retains retired vector. Published or busy slots refused. UI clarifies no reuse. Rust/QEMU tests pending. No hardware drain or activation.

## Patch 046
Read-only local APIC MSI-range IRR/ISR sampling and System Information display. Pure vector-bank boundary regression added. No remote CPU drain, device quiescence, hardware activation or recycling. Rust/QEMU tests pending.

## Patch 047
Per-CPU periodic MSI-range IRR/ISR diagnostic samples, atomic publication and UI visibility; bank reads reduced to eight per sample. No drain barrier or hardware activation. Runtime pending.

## Patch 048
BSP-issued MSI observation generations and per-CPU atomic acknowledgments, displayed in System Information. No blocking barrier or hardware drain proof. Runtime pending.

## Patch 049
BSP timer-based MSI observation deadline, late sample rejection and UI timeout reporting. No hardware drain or activation. Rust/QEMU tests pending.

## Patch 050
Freeze CPU membership at observation publication; invalidate generation while replacing membership, derive generation from BSP tick, and reject observed membership changes in System Information. Independent timeout, hardware drain and activation remain pending. Rust/QEMU not run.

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

## Patch 065 — G01-B (PCI resource extents, ownership, MMIO, interrupt drain, bridge routing, ACPI SCI/thermal/battery)
- Added `kernel/src/pure/pci_res.rs` (BAR size-mask decoding, bridge window decoding, cross-device/RAM conflict detection, exclusive device ownership, and MSI-X MMIO authorization) and wired boot-time `pci::probe_trusted_bars()` (skipping active class-3 display controllers).
- Added `paging::map_mmio_checked` and ownership-gated `pci::map_authorized_bar` / `read_msix_pba_authorized` / `read_msix_table_entry_authorized` / `set_msix_function_mask_owned`.
- Extended `msi::VectorRegistry` with `publish_qualified`, `begin_quiesce`, and `retire_drained`; added `VEC_IRQ_DRAIN` (`0xF3`) + `apic::drain_vector_barrier` + `drivers::quiesce_and_retire_msi` + `hal::irq`/`hal::pci`/`hal::power` interfaces. Unqualified MSI/MSI-X hardware activation remains refused.
- Extended `aml.rs` for multi-root `_BBN` / bridge-local routing and AML thermal zone (`_TMP`) / battery (`PNP0C0A`) discovery; added `acpi::init_sci` shared SCI fixed-button handling with task-context workqueue dispatch and hardware-reduced fallback; surfaced all diagnostics in System Information (`ui/desktop.rs`).
- Physical hardware qualification remains pending separate testing on physical PCs.

## Ticket 017 — G01-C (Live USB image, boot/recovery checklist & hardware matrix)
- `scripts/package.ps1` builds and hashes `hkos-live-usb.img` (128 MiB GPT + FAT32 ESP) alongside `hkos-bios.img` and `esp/`.
- `scripts/test-package.ps1` now verifies both the unpacked preview and a disposable QEMU xHCI `usb-storage` boot of the packaged `hkos-live-usb.img` to `HKOS_DESKTOP_READY`, recording `live_usb_sha256` in `build/package-test-result.json`.
- Updated `HARDWARE-TEST.md` and `COMPATIBILITY.md` with the boot/recovery checklist, `BOOT-01` virtual matrix status, and explicit separation of ARM64 and Apple silicon as independently tested ports rather than x86-64 settings. Physical hardware remains unqualified.

## Ticket 018 — G01-D (UEFI/ACPI/stable-aml evaluation, pinned revisions, port assumptions)
- Evaluated `rust-osdev/uefi-rs`, `rust-osdev/acpi`, and `stable-aml` in `docs/upstream-research.json` and `DECISIONS.md`.
- Pinned revisions verified: `rust-toolchain.toml` (`1.95.0`, `x86_64-unknown-none` + `x86_64-unknown-uefi`), `stable-aml = "0.0.3"` (`kernel/Cargo.lock` checksum `290e54b8df6a61a1c04153aee1c39c44c2ded223062369a51dc57fd658a08c11`), zero external crates in `hkos-boot` (`Cargo.toml`).
- Port and firmware assumptions (`BootInfo v2`, `64 MiB` boot file cap, `32 MiB` kernel window, ELF `W^X`, ACPI RSDP/XSDT/MADT/SRAT checksums) tested via `hkos-boot`, `hkos-boot-abi`, `hkos-bios`, `hkos-kernel` unit tests and QEMU UEFI/BIOS boots. Physical firmware remains unqualified.

## Ticket 019 — G01-E (BootInfo::valid and descriptor traversal hardening)
- Hardened `boot-abi/src/lib.rs`: added `MemoryDescriptor::{byte_len, phys_end, is_page_aligned}`, `BootInfo::{range_within_mapped, valid_for_mapped_range, from_ptr_checked, descriptors_valid}`, plus `acpi_rsdp_address + 36` overflow, `memory_descriptor_size` alignment, and `framebuffer_address` alignment checks.
- Updated both `src/main.rs` (UEFI loader halts on invalid `BootInfo` and reads descriptors via `boot_info.descriptor(idx, 0)` + `is_page_aligned`/`phys_end`) and `kernel/src/main.rs` (`BootInfo::from_ptr_checked` alignment/range validation before dereference).
- Added malformed-map and overflow unit tests in `boot-abi/src/lib.rs`, `src/lib.rs` (UEFI loader), and `bios/src/lib.rs` (BIOS E820 loader), and verified `test-bad-boot-info.ps1`, `test-boot.ps1`, and `test-bios.ps1`.

## Ticket 020 — G01-F (x86-64 and ARM64 PCI/interrupt/MMIO foundations)
- x86-64 PCI configuration (CF8/CFC + MCFG/ECAM), trusted BAR extent probing (`pci_res.rs`), PCIe/MSI/MSI-X capability decoding (`pci.rs`, `msi.rs`), APIC/IOAPIC/drain interrupts (`idt.rs`, `apic.rs`, `drivers/mod.rs`), and checked MMIO mapping (`paging::map_mmio_checked`) are verified in QEMU (`test-boot.ps1`, `test-nvme.ps1`, `test-usb.ps1`).
- Extended separate ARM64 architecture foundations in `kernel/src/pure/aarch64.rs` with 4-level `table_pte`, PCIe `ecam_mmio_address` bounds/alignment helpers, and GICv3 `gic_spi_irq` / `gicd_irouter_offset` helpers + `arm64_pci_ecam_and_gic_foundations` unit test.
- ARM64 QEMU/hardware boot and physical x86-64 machine qualification remain separate pending targets.

## Ticket 021 — M1-A10 (Creator-branded boot)
- Original HKOS logo + `"by Marco Pascalini"` byline (`kernel/assets/brand.bin`, OFL Inter/JetBrainsMono fonts) rendered by `kernel/src/ui/boot.rs::draw_brand`, with `HKOS_BOOT_BRAND` serial text equivalent, `REDUCED_MOTION` toggle (`M`), and `320x240..3840x2160` layout unit tests (`boot_progress`).
- Verified on Windows-hosted preview (`scripts/package.ps1` + `scripts/test-package.ps1`) and QEMU xHCI live-USB boot (`test-live-usb.ps1`).

## Ticket 022 — M1-A2 (QEMU and UEFI live-USB desktop/input/storage/display boot)
- Fixed `$script:Firmware` / path quoting in `test-live-usb.ps1` and aligned markers (`HKOS_BOOT_INFO_OK`, `HKOS_BOOT_BRAND`, `HKOS_USB_DISK`, `hid=keyboard`, `hid=mouse`, `HKOS_BOOT_COMPLETE`, `HKOS_DESKTOP_READY`) with graphical login-gated boot.
- Verified Windows-hosted QEMU UEFI (`test-boot.ps1`, `test-userspace.ps1`, `test-nvme.ps1`, `test-usb.ps1`), Legacy BIOS (`test-bios.ps1`), packaged preview (`scripts/test-package.ps1`), and QEMU xHCI live USB (`test-live-usb.ps1`). Physical machine testing remains separately gated in `HARDWARE-TEST.md`.

## Ticket 023 — M1-A3 (Responsive stage-driven startup screen)
- `kernel/src/ui/boot.rs` and `kernel/src/pure/boot_progress.rs` render the branded startup screen driven by real subsystem `State::{Pending, Loading, Ready, Warning, Unavailable, Failed}` transitions (`HKOS_BOOT_STAGE` / `HKOS_BOOT_DETAIL`), with `M` reduced-motion toggle, `D` details-on-request toggle, and real finished/total progress without fake delays.
- Verified via `boot_progress` unit tests (`13/13` passed) and `HKOS_BOOT_STAGE` / `HKOS_BOOT_DETAIL` transitions in `build/boot-512-4.log` (`test-boot.ps1`).

## Ticket 026 — M1-A8 (Readable boot controls, failure pinning, and panic/serial fallback)
- `kernel/src/ui/boot.rs` (`on_key`, `LAST_FAIL`, `save_report`, `panic_screen`), `kernel/src/pure/boot_progress.rs`, and `kernel/src/pure/boot_log.rs` provide live auto-scroll, pause/resume (`P`/`Space`, `End`/`L`), scrollback (`Up`/`PgUp`/`Down`/`PgDn`), larger view (`V`), details (`D`), diagnostics export (`S`), pinned stage failure, and non-blocking `try_lock` serial fallback when graphics are unavailable.
- Verified via `boot_progress` (`13/13`) and `boot_log` (`4/4`) unit tests and `test-boot.ps1`.

## Ticket 027 — M1-A9 (Boot-screen acceptance)
- Host unit tests (`boot_progress` `13/13`, `boot_log` `4/4`) verify early buffering/drop counts, wrapping, clipping, pause/scrollback/resume, and layout across `320x240..3840x2160`.
- Windows-hosted QEMU UEFI (`test-boot.ps1`, `test-live-usb.ps1`, `test-kernel-panic.ps1`) verifies `HKOS_BOOT_BRAND`, `HKOS_BOOT_STAGE`/`HKOS_BOOT_DETAIL` transitions (Ready, Warning, Unavailable), `HKOS_BOOT_COMPLETE`, `HKOS_DESKTOP_READY` screenshot (`1280x800`), and panic screen/halt path.
- Physical display profiles and `320x240`/`640x480` in QEMU remain layout-tested only (`tools/qemu-acceptance/` holds historical Nix-host scripts).

## Ticket 028 — CORE-01 (Scheduler and IPC)
- Verified scheduler stress (`HKOS_SCHED_STRESS_OK`, `threads 8`), priority inheritance and futex owner-death (`m102`: `pi=true ownerdied=true floor=true`, `test-m102.ps1` AVX/NUMA), RT bandwidth starvation cap (`sched_policy::tests::rt_bandwidth_caps_at_95_percent`), IPC channel round-trip and rollback (`ipc`, `safety`, `tools/kernel-regressions`), and process/thread exit cleanup (`term=true`, `crash`, `failed_forks_and_execs_leave_no_child_or_address_space`).
- Concurrent mixed ABI harness (`mixsuite` in `user/src/bin/sh.rs`) is present in userspace; dedicated mixed-ABI fixture runs (`scripts/test-compatibility-windows.ps1`) remain separate.

## Ticket 029 — CORE-02 (Memory and GC)
- Verified OOM/fork rollback (`memtest`, `tools/kernel-regressions`), memory pressure/huge-page demotion/swap (`m103`: `HKOS_M103_OK`), W^X enforcement (`HKOS_KERNEL_WX_OK`, `elf_rejects_writable_and_executable_segments_sharing_page`), NUMA SRAT allocation (`test-m102.ps1`: `HKOS_NUMA_ALLOC_OK nodes=2`, `buddy::tests::alloc_in_range`), and GC/leak checks (`gctest`: `HKOS_USER_GC_OK`, `memtest`: `HKOS_USER_MEMORY_OK`).
- Note: multithreaded processes remain excluded from huge-page promotion/reclaim pending full cross-CPU TLB shootdown qualification, and low-memory swap policy edge cases are covered in `STATUS.md` lines 115–122.

## Ticket 030 — CORE-03 (Interrupts and ACPI)
- Reconciled with Patch 065 (`016` / `G01-B`): IRQ/MSI lifecycle (`pure/msi.rs`, `VEC_IRQ_DRAIN`, `apic::drain_vector_barrier`, `drivers::quiesce_and_retire_msi`, unqualified activation blocked), multi-root `_BBN` / bridge-local `_PRT` routing (`aml.rs`, `pure/pci_route.rs`), shared SCI fixed-button dispatch (`acpi::init_sci`, `workqueue`), and ACPI thermal/battery/power-telemetry decoding (`pure/power_thermal.rs`, `power_state.rs`).
- Verified via host unit tests (`msi`, `pci_route`, `power_thermal`, `pci_res`) and QEMU (`test-boot.ps1`: `HKOS_PCI_RES_OK`, `HKOS_POWER_MGMT_OK`, `HKOS_SCI_OK`, `HKOS_CORE_ARCH_OK`, `boot-nohpet`). Physical hardware remains unqualified (`HARDWARE-TEST.md`).












## Tickets 001–015 Windows reconciliation (2026-12-11)
- **001 (`NEW-BUILD-01`)**: Unified `fstat`/`statx` across all `process::Object` variants (including `Shm` and `Event`) via `ObjectStatKind` in `kernel/src/pure/linux_abi.rs` with 15/15 `linux_abi::tests` passing.
- **004 (`BUILD-01`)**: `scripts/build-evidence.ps1` passed for both `debug` and `release` profiles (`rustc 1.95.0`).
- **006–010 (`M1-T1..T5`)**: Fixed `/api/close` listener-drain race and wired `Get-Milestones` in `scripts/test-dashboard.ps1`; `scripts/test-dashboard-selftest.ps1` passed 3/3 consecutive runs.
- **003 (`X-H`), 011–015**: Fixed `scripts/hkos.ps1` (PS 5.1 SHA256 compatibility + recovered `syncd` prompt matching), `test-nvme.ps1` (`-DiskBus nvme -CpuModel max`), `test-usb.ps1` (`route=` marker), and `kernel/src/main.rs` (`double-fault-test` warning). Observed passing Windows host/QEMU runs for host suites (`boot-abi` 10, `gc` 6, `kernel --lib` 420+2 ignored, `kernel-regressions` 16, `bios --lib` 4), `test-boot.ps1`, `test-matrix.ps1` (12/12 UEFI + BIOS q35/pc), `test-bios.ps1`, `test-userspace.ps1`, `test-storage.ps1`, `test-nvme.ps1`, `test-usb.ps1`, `test-network.ps1`, `test-tcp.ps1`, `test-https.ps1`, `test-security.ps1`, `test-double-fault.ps1`. Physical USB/PC tests and Git commit baseline (`002 / X-A`) remain pending owner review.

## Ticket 001 revalidation and closure (2026-12-12)

- **Result:** Closed (`complete`, `verified: true`). `kernel/src/linux.rs::object_kind` explicitly matches all nine `process::Object` variants (including `Shm` and `Event`) for `fstat`, `newfstatat` (`AT_EMPTY_PATH`), and descriptor `statx` (`statx_fd`, masking `fd as u32 as u64` consistently with `fstat`/`newfstatat`).
- **Host unit tests:** `cargo test --manifest-path kernel/Cargo.toml --locked --lib` passed (`421 passed, 0 failed, 2 ignored`), including `linux_abi::tests::object_fstat_and_statx_cover_all_variants`. `cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib --target-dir target/kernel-regressions -- --test-threads=1` passed (`16 passed, 0 failed`).
- **Full multi-target builds:** `scripts/build-evidence.ps1 -Profile debug` and `scripts/build-evidence.ps1 -Profile release` both passed (`rustc 1.95.0` / LLVM `22.1.2`), building `user/`, `kernel/`, `hkos-boot.efi`, `bios/`, and `build/initramfs.tar` with matching source manifests.
- **QEMU verification:** Added `kernel/src/linux.rs::fstat_selftest` (called by `selftest::core_architecture` and asserted in `test-boot.ps1`), exercising `fstat` and `statx_fd` with `copy_out`/`copy_in` on a real `Process` and `AddressSpace` across all nine `Object` variants (`Console`, `File`, `Channel`, `Pipe`, `Socket`, `Dev`, `Special`, `Shm`, `Event`) plus `EBADF` and `EFAULT`. Observed passing runs: `test-boot.ps1 -NoBuild` (`HKOS_LINUX_FSTAT_OK`, `HKOS_CORE_ARCH_OK`, `boot-512-4`, `boot-nohpet`), `test-userspace.ps1 -NoBuild`, and `test-bios.ps1 -NoBuild` (`bios-q35`, `bios-pc`, `bios-data-1`, `bios-data-2`).
- **Scope note:** Native `Shm`/`Event` handles are created by native syscalls, not Linux ELF syscalls, so QEMU covers them via the kernel-mode `linux::fstat_selftest` harness rather than a Linux ELF binary; no broader Linux application compatibility claim is implied by Ticket 001 alone.

## Ticket 002 — X-A reconciliation and reviewed Git baseline (2026-12-12)

- **Result:** Closed (`complete`, `verified: true`).
- **Documentation & matrix reconciliation:** Updated [REQUIREMENTS.md](REQUIREMENTS.md) and [requirements-matrix.json](requirements-matrix.json) to remove stale `Not implemented` / `pending` contradictions against observed `STATUS.md` evidence (`M1-01`–`M1-14`, `M1-26`, `M1-T1`, `M1-02-USERMODE`, `M1-02-SIGNALS`), and mapped all 299 ticket obligations (291 active + 8 verification-only) in [docs/TICKET_STATUS.json](docs/TICKET_STATUS.json) to `code`, `test`, `revision`, `owner`, `result`, `evidence`, `dependency`, and `status`.
- **Reviewed Git baseline:** With owner approval, staged and committed the 1,016 clean repository files on `master` as `26bfd1cb48ebc3974c0f889c0f0f30fb77f8e785`, preserving `hkos-data.raw` (4 GiB), `hkos-serial.log`, `*.zip`, `_validation_ticket001/`, `archives/`, `dist/`, `outputs/`, `target/`, and `build/` untouched on disk without modifying `.gitignore`.
- **Verified checks:** `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/test-dashboard-selftest.ps1` passed; JSON schema checks passed across all 291 active + 8 verification-only entries.

## Ticket 003 — X-H BIOS and signals reconciliation (2026-12-12)

- **Result:** Closed (`complete`, `verified: true`). Resolved historical contradictions between older matrix/requirements entries and `STATUS.md` using fresh build-matched runs on `Windows 10 Home 10.0.19045 Build 19045`, `rustc 1.95.0` (`LLVM 22.1.2`), `QEMU 11.1.0 (v11.1.0-12130-ge470268ff4)`.
- **Matched build:** `debug` build ID `955a104ff950470c87d64ecd98fd13ca` (`kernelSha256`: `538B4B63F82ED44F74B895B87A59D193B2DA84A50009B234047736664E2691DB`, `sourceSha256`: `1a663216218d9379b88a8fe98216f4394f3207783734c741bec62471b98235a7`).
- **BIOS claim (`M1-01-BIOS`):** `bios --lib` passed (`5/5`), `boot-abi` passed (`12/12`), and `test-bios.ps1 -NoBuild` passed all 4 cases (`bios-q35` with `1280x800` screenshot, `bios-pc`, `bios-data-1`, `bios-data-2`: `HKOS_BIOS_STAGE2` -> `HKOS_KERNEL_HANDOFF` -> `HKOS_SMP_OK started=3 online=4` -> `HKOS_DESKTOP_READY 1280x800` + persistent HKFS2 file across reboot). Physical BIOS/CSM hardware remains unqualified.
- **Signals claim (`M1-02-SIGNALS`):** `kernel --lib linux_abi` passed (`15/15`, covering signal masks, default-ignored SIGCHLD, and `ucontext` framing), and `test-m102.ps1` passed (`build/m102-avx-numa.log`: `HKOS_M102_OK fpu=0 avx=ok tls=0 caught=true queued=true pi=true term=true ownerdied=true floor=true`, verifying caught `SIGUSR1`, masked signal queueing, default `SIGTERM` termination, and `SIGKILL`-to-self refusal). Native HKOS signals are verified on Windows QEMU; fresh Windows-host Linux ELF signal runtime execution (`linux_distros.py` / WSL probes) remains separate (`partial` overall for `M1-02-SIGNALS`).

## Lanes 02–03 integrated qualification (Tickets 013–043 + verification-only 024, 025, 035, 040) (2026-12-12)

- **Commits:** `d36920f` (DMA subsystem `pure/dma.rs` + `mm/dma.rs` for 042/G03-G; GC safepoints/deferred finalization/metrics in `gc/src/lib.rs` + `user/src/bin/gctest.rs` for 038/G03-C), `cb71134` (upstream evaluations 033/G02-C and 039/G03-D in `docs/upstream-research.json` and `DECISIONS.md`), `9c29a8a` (`sched::exit_current` IRQ-disable race fix).
- **Integrated release gate:** `pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/release-gate.ps1` passed **41/41** steps (`0` failed, `0` skipped; `95` logs, `15` screenshots; evidence `build/qualification/6a6e4ec6390f4a55a4dd9f890ca2e911`; preview `dist/preview-0.1.0`, `manifest_sha256` `571A50C1027E5557FA385BB8BB99A22F82AA7A55F3C3AB7EBA0C566450920F43`).
- **Host unit & regression tests:** `boot-abi` (`12/12`), `bios --lib` (`5/5`), `uefi-loader` (`25/25`), `gc` (`8/8`), `kernel --lib` (`426` passed, `0` failed, including `66/66` Lane 02 platform tests and `30/30` Lane 03 core/mm/dma tests), `tools/kernel-regressions` (`16/16`), bare-metal `kernel` `cargo check --target x86_64-unknown-none` (exit 0).
- **Virtual-complete tickets (no physical-hardware blocker):** `019`, `021`, `023`, `026`, `028`, `029`, `031`, `033`, `034`, `036`, `038`, `039`, `041`, `043` (`complete`, `verified: true`).
- **Verified-virtual tickets with physical-hardware / ARM64-runtime blockers:** `013`–`018`, `020`, `022`, `027`, `030`, `032`, `037`, `042` (`partial`, `verified: true`, `result: "verified_virtual (physical hardware pending)"`; physical UEFI/BIOS/USB/PCIe/ACPI/thermal/battery/display/multi-socket-NUMA/IOMMU hardware and separate ARM64/Apple Silicon runtime port remain unqualified).
- **Verification-only register (`024`, `025`, `035`, `040`):** All 4 verified with fresh host + QEMU release-gate evidence (`024` low-res/physical display pending; `025`, `035`, `040` verified on host + QEMU).

## Wave 1 integrated qualification (Lanes 04, 05, 12 — Tickets 044–063, 201–214) (2026-12-12)

- **Commit:** `54a6e35` (`kernel/src/fs/{mod,persist}.rs`, `kernel/src/pure/{hkfs2_extended,foreignfs,linuxfs,net}.rs`, `kernel/src/tcp.rs`, `SECURITY.md`). Upstream evaluation `062` (`G07-C`, RustCrypto/rustls/TUF) recorded in `docs/upstream-research.json`.
- **Host unit & regression tests:**
  - Lane 04: `kernel --lib` (`hkfs2 storage disk_safety drive_letters usb_msc quota`) **87/87** passed (including new `hkfs2::extended::sparse_4_8_12_16_tb_high_offset_cow_corruption_and_reclaim`); `tools/diskguard` **7/7** passed (5 ignored requiring external e2fsprogs); `tools/kernel-regressions` **16/16** passed; bare-metal `cargo check --target x86_64-unknown-none` exit 0.
  - Lane 05: `kernel --lib` (`net:: net6:: netcfg:: http:: crypto:: login:: authorization::`) **54/54** passed (including new `ephemeral_port_skips_collisions_and_exhausts_cleanly` and window-reopening assertions); bare-metal `cargo check` exit 0.
  - Lane 12: `kernel --lib` (`fat32w foreignfs linuxfs ntfs_`) **46/46** passed (2 ignored), `experimental-ntfs-write` **33/33** passed (1 ignored), `ntfs-write-test` **34/34** passed (1 ignored), `python tools/ntfs-eval/test_interoperability.py` **4/4** OK; bare-metal `cargo check` exit 0.
- **QEMU verification (`.\scripts\build.ps1 -Profile debug` + `-NoBuild`):** **6/6** passed (`test-boot.ps1`, `test-storage.ps1` 8/8, `test-nvme.ps1` 2/2, `test-usb.ps1`, `test-tcp.ps1`, `test-security.ps1` hw + ASLR + degraded — all `exit=0`).
- **Wave 1 ticket counts (34 total):** **11 complete** (`044`–`049`, `052`, `054`, `056`, `057`, `062`), **20 partial** (`050`, `051`, `053`, `055`, `058`–`061`, `063`, `201`–`210`, `214`), **3 blocked** (`211`, `212`, `213` — HKCrypt block-layer encryption and M2-D parent gate).

## Wave 2 integrated qualification (Lanes 06, 07, 08 — Tickets 064–122, incl. verification-only 089) (2026-12-12)

- **Commit:** `8fc2155` (`kernel/src/lib.rs`, `kernel/src/pure/{appearance,damage,gpu,installer,installer_ui,kmod,power,sound,taskmgr,theme,update,workspaces}.rs`, `tools/hkinstall/{Cargo.lock,src/main.rs}`). Upstream evaluation `087` (`G11-C`, Calamares/Ventoy) recorded in `docs/upstream-research.json`.
- **Host unit & bare-metal checks:**
  - Combined Wave 2 `kernel --lib` (`damage:: typography:: sound:: keymap:: events:: kmod:: installer:: installer_ui:: update:: power:: appearance:: theme:: glass:: kinetic_fx:: launcher:: workspaces:: taskmgr:: desktop_entry:: qoi:: png::`): **79/79** passed (`0` failed).
  - Newly exported `kernel --lib gpu::`: **4/4** passed (`0` failed).
  - Host tools: `tools/hkinstall` bin unit tests **3/3** passed on Windows (cross-platform `file_read_exact_at`/`file_write_all_at` fix; `tests/fat32w.rs` requires Linux `mkfs.fat`/`mtools`/`fsck.fat`), `tools/mkliveusb` **3/3** passed, `tools/mkiso` **8/8** passed, `tools/hkupdate` and `tools/mkbios` compiled cleanly.
  - Bare-metal `cargo check` in `kernel/` and `user/`: **PASS** (`exit=0`, `0` errors, `0` warnings).
- **QEMU verification (`.\scripts\build.ps1 -Profile debug` + `-NoBuild`):** **3/3** passed (`test-boot.ps1` `1280x800` screenshot + `boot-512-4` + `boot-nohpet`, `test-userspace.ps1`, `test-live-usb.ps1` xHCI `usb-storage` + USB keyboard/mouse — all `exit=0`).
- **Wave 2 ticket counts (59 total: 58 backlog + 1 verification-only `089`):** **1 complete** (`087`), **58 partial** (`064`–`086`, `088`, `089` [verification-only], `090`–`122` — software/host+QEMU verified; VirtualBox/physical hardware and interactive GUI/screenshot blockers remain).

## Wave 3 integrated qualification (Lanes 09, 10, 13 — Tickets 123–139, 140–170, 215–248) & Final Backlog Reconciliation (2026-12-12)

- **Commit:** `a5754ff` (`kernel/src/lib.rs`, `user/src/debx.rs`, `kernel/src/pure/{hkdb,hkpkg,pe,linux_abi,win32_gui,win_fmt,dotnet_compat,dx_compat}.rs`, `tools/hk-tests/src/lib.rs`, `tools/compatibility/DOTNET_DIRECTX_EVAL.md`). Strictly independent HKOS compatibility personality (no Wine/Proton/Linux kernel substitution).
- **Host unit & bare-metal checks:**
  - Full `kernel --lib`: **463 passed, 0 failed, 2 ignored** (including Lane 09 `hkpkg` 9/9, `debpkg` 10/10, `hkdb` 10/10, `programs` 11/11; Lane 10 `pe` 13/13, `linux_abi` 16/16, `win32_gui` 11/11, `win_fmt` 6/6; newly wired Lane 13 `dotnet_compat` 4/4, `dx_compat` 3/3).
  - `tools/hk-tests`: **91 passed, 0 failed, 1 ignored** (`user/src/debx.rs` setuid/setgid refusal regression fixed; real Debian Bookworm & Ubuntu Noble Release metadata expiry/rollback/suite/arch checks added).
  - Bare-metal `cargo check` in `kernel/` and `user/`: **PASS** (`exit=0`, `0` warnings).
- **QEMU verification (`.\scripts\build.ps1 -Profile debug` + `-NoBuild`):** **4/4** passed (`test-boot.ps1` `1280x800` screenshot + `boot-512-4` + `boot-nohpet`, `test-userspace.ps1`, `test-network.ps1`, `test-tcp.ps1` — all `exit=0`).
- **Wave 3 & overall backlog accounting (291 active + 8 verification-only = 299 total):**
  - Lane 09 (`123`–`139`): **17 partial** (host+QEMU verified; live internet repos, Wi-Fi/BT, VirtualBox, and physical NICs remain external blockers).
  - Lane 10 (`140`–`170`): **16 partial**, **15 blocked** (PE/Linux/Win32/CRT unit+QEMU verified; third-party runtimes/browsers/MSI/public app catalog blocked externally).
  - Lane 13 (`215`–`248`): **8 partial**, **26 blocked** (`.NET` CLR/PAL + no-Wine DirectX/Vulkan/shader/frame-pacing contracts & upstream eval verified; physical GPU/ARM64/NT+Linux driver ABI/game catalog blocked externally).
  - Remaining Lanes 11 (`171`–`200`: 3 partial, 27 blocked), 14 (`249`–`285`: 3 partial, 34 blocked), and 15 (`286`–`299`: 14 blocked) reconciled with honest external/milestone blockers.
  - Overall active (291): **21 complete**, **142 partial**, **119 blocked**, **9 not_reconciled** (Lane 03 historical entries); verification-only register: **8** (7 `verification_only`, 1 `partial`).

## Wave 4 backlog reclassification & subticket breakdown (2026-12-12)

- **Baseline commit:** `6d9d106` (`docs/TICKET_STATUS.json`, `docs/SUBTICKETS.md`, `STATUS.md`, `requirements-matrix.json`).
- **Lane 03 reconciliation (`not_reconciled`: 9 -> 0):** Reconciled the 9 historical `not_reconciled` Lane 03 tickets from commit `89465ab` / `lanes02_03_tickets_013_043_qualification`:
  - **6 -> `complete`:** `031` (`G02-A`), `033` (`G02-C`), `036` (`G03-A`), `038` (`G03-C`), `039` (`G03-D`), `043` (`M1-B1`).
  - **3 -> `partial` (`verified_virtual_physical_pending`):** `032` (`G02-B`), `037` (`G03-B`), `042` (`G03-G`).
- **Individual reclassification of all 119 `blocked` tickets:** Engineering complexity, missing internal functionality, large workloads, open-source porting, evaluations, and software research are no longer marked `blocked`:
  - **24 -> `partial`** (foundations already present in repo).
  - **72 -> `open`** (unblocked engineering/evaluation/research scope not yet started).
  - **23 kept `blocked`** (strictly genuine external blockers: unavailable physical GPU/Wi-Fi/BT/printer/camera/ARM64/Mac/Android/iOS/QPU hardware, proprietary NVIDIA CUDA/GSP/Apple Xcode components, vendor redistribution/provider authorization, or explicit user intervention for legal counsel `X-F` / human usability participants `M1-C7`; exact blocker recorded in each ticket's `notes`).
- **Exact before/after counts (291 active + 8 verification-only = 299 total):**
  - **Before:** `21 complete`, `142 partial`, `0 open`, `119 blocked`, `9 not_reconciled` (`291` active + `8` verification-only = `299`).
  - **After:** `27 complete`, `169 partial`, `72 open`, `23 blocked`, `0 not_reconciled` (`291` active + `8` verification-only = `299`).
- **Subticket breakdown:** Created `docs/SUBTICKETS.md` decomposing the 7 major `partial`/`open` runtime tracks (1. Native R/W filesystems, 2. Windows PE/NT/Win32, 3. Linux ELF/syscalls/GUI, 4. CoreCLR/.NET, 5. DirectX 9–12/Vulkan/OpenGL, 6. Native Windows/Linux drivers, 7. Desktop integration) into 36 dependency-ordered subtickets.

## Wave 4 Runtime Verification (`ee3fc04`, `779edaa`)
Observed results on `master` after committing Wave 4 code (`ee3fc04`: Linux syscalls `clone3`/`openat2`/`copy_file_range`/`utimensat`/`fsync`/`fdatasync`/`fchmod`/`faccessat2`, clean-volume FAT32 VFS write/create/delete via `pure/fat32w.rs`, Windows PE32+ x64 unwind/registry/sync/CSPRNG runtime) and backlog reclassification docs (`779edaa`):
- `cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib --target-dir target/kernel-regressions -- --test-threads=1`: **PASS** (`16 passed; 0 failed`)
- `.\scripts\build.ps1 -Profile debug`: **PASS** (`Built HKOS (debug)`)
- `.\test-boot.ps1 -NoBuild`: **PASS** (`desktop screenshot 1280x800`, `boot-512-4`, `boot-nohpet`)
- `.\test-userspace.ps1 -NoBuild`: **PASS** (`userspace`)
- `.\test-storage.ps1 -NoBuild`: **PASS** (`storage-1`, `storage-2`, `storage-3`, `storage-4`, `storage-zero-header`, `storage-unknown-tail`, `storage-legacy-valid`, `storage-legacy-invalid`)

## Wave 6 Runtime Verification (`1618219`)
Observed results on `master` after committing Wave 6 code (`1618219`: `ST-FS-06` HKFS2 copy-on-write snapshot/rollback & CRC32 backup manifest `kernel/src/pure/hkfs2_snap.rs` + `ST-FS-01` power-loss replay & owner-charged quota tests in `kernel/src/pure/hkfs2.rs`; `ST-WIN-04`/`ST-WIN-05` Win32 drive/temp-file/fiber APIs in `kernel/src/windows.rs` + `kernel/src/windows_exports.rs` (637 exports); `ST-DRV-01`..`ST-DRV-04` capability-scoped `DriverBroker` + quarantine + deterministic multi-track arbitration in `kernel/src/pure/kmod.rs`, Linux KPI subset `kernel/src/pure/drv_linux_kpi.rs`, and NT/WDM/KMDF contracts `kernel/src/pure/drv_wdm.rs` wired in `kernel/src/lib.rs`):
- `cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/wave6-verify-test`: **PASS** (`483 passed; 0 failed; 2 ignored`, including `hkfs2` 57/57, `kmod` 5/5, `drv_linux_kpi` 1/1, `drv_wdm` 1/1)
- `cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib --target-dir target/kernel-regressions -- --test-threads=1`: **PASS** (`16 passed; 0 failed; 0 ignored`)
- `python tools/gen-win-exports.py --check`: **PASS** (`637 exports`, up to date)
- `.\scripts\build.ps1 -Profile debug`: **PASS** (`Built HKOS (debug)`)
- `.\test-boot.ps1 -NoBuild`: **PASS** (`desktop screenshot 1280x800`, `boot-512-4`, `boot-nohpet`)
- `.\test-userspace.ps1 -NoBuild`: **PASS** (`userspace`)
- `.\test-storage.ps1 -NoBuild`: **PASS** (`storage-1`, `storage-2`, `storage-3`, `storage-4`, `storage-zero-header`, `storage-unknown-tail`, `storage-legacy-valid`, `storage-legacy-invalid`)

## Wave 5 Runtime Verification (`ba16a86`)
Observed results on `master` after committing Wave 5 code (`ba16a86`: `ST-FS-03` HKFS2 volume/sector encryption `kernel/src/pure/hkcrypt.rs`, `ST-FS-02` heterogeneous multi-device storage pool `kernel/src/pure/hkfs2_pool.rs`, `ST-WIN-01` PE32+ TLS callbacks + static delay-import resolution, `ST-WIN-03` VFS-backed HKCU/HKLM `HKRG` registry hive persistence + COM runtime APIs, `ST-LIN-01` `timerfd`/`signalfd` syscalls `282`/`283`/`286`/`287`/`289`, `ST-LIN-03` read-only `/sys` virtual sysfs tree):
- `cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/wave5-verify-test`: **PASS** (`473 passed; 0 failed; 2 ignored`, including `hkcrypt` 5/5 and `hkfs2_pool` 5/5)
- `cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib --target-dir target/kernel-regressions -- --test-threads=1`: **PASS** (`16 passed; 0 failed; 0 ignored`)
- `python tools/gen-win-exports.py --check`: **PASS** (`622 exports`, up to date)
- `.\scripts\build.ps1 -Profile debug`: **PASS** (`Built HKOS (debug)`)
- `.\test-boot.ps1 -NoBuild`: **PASS** (`desktop screenshot 1280x800`, `boot-512-4`, `boot-nohpet`)
- `.\test-userspace.ps1 -NoBuild`: **PASS** (`userspace`)
- `.\test-storage.ps1 -NoBuild`: **PASS** (`storage-1`, `storage-2`, `storage-3`, `storage-4`, `storage-zero-header`, `storage-unknown-tail`, `storage-legacy-valid`, `storage-legacy-invalid`)

## Wave 6 Runtime Verification (`1618219`)
Observed results on `master` after committing Wave 6 code (`1618219`: `ST-FS-06` HKFS2 copy-on-write snapshot/rollback & CRC32 backup manifest `kernel/src/pure/hkfs2_snap.rs` + `ST-FS-01` power-loss replay & owner-charged quota tests in `kernel/src/pure/hkfs2.rs`; `ST-WIN-04`/`ST-WIN-05` Win32 drive/temp-file/fiber APIs in `kernel/src/windows.rs` + `kernel/src/windows_exports.rs` (637 exports); `ST-DRV-01`..`ST-DRV-04` capability-scoped `DriverBroker` + quarantine + deterministic multi-track arbitration in `kernel/src/pure/kmod.rs`, Linux KPI subset `kernel/src/pure/drv_linux_kpi.rs`, and NT/WDM/KMDF contracts `kernel/src/pure/drv_wdm.rs` wired in `kernel/src/lib.rs`):
- `cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/wave6-verify-test`: **PASS** (`483 passed; 0 failed; 2 ignored`, including `hkfs2` 57/57, `kmod` 5/5, `drv_linux_kpi` 1/1, `drv_wdm` 1/1)
- `cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib --target-dir target/kernel-regressions -- --test-threads=1`: **PASS** (`16 passed; 0 failed; 0 ignored`)
- `python tools/gen-win-exports.py --check`: **PASS** (`637 exports`, up to date)
- `.\scripts\build.ps1 -Profile debug`: **PASS** (`Built HKOS (debug)`)
- `.\test-boot.ps1 -NoBuild`: **PASS** (`desktop screenshot 1280x800`, `boot-512-4`, `boot-nohpet`)
- `.\test-userspace.ps1 -NoBuild`: **PASS** (`userspace`)
- `.\test-storage.ps1 -NoBuild`: **PASS** (`storage-1`, `storage-2`, `storage-3`, `storage-4`, `storage-zero-header`, `storage-unknown-tail`, `storage-legacy-valid`, `storage-legacy-invalid`)


## Wave 7 Runtime Verification (`a8dd869`)
Observed results on `master` after committing Wave 7 code (`a8dd869`: `ST-GFX-01` DRM/KMS GEM dumb buffer management in `kernel/src/pure/gpu.rs`, `ST-GFX-02` Vulkan WSI swapchain state machine in `kernel/src/pure/wsi.rs`, `ST-LIN-02` ELF32/i386 parser & 32-bit auxv/stack builder in `kernel/src/pure/elf32.rs`, `ST-LIN-03` `/dev/dri/card0` + `DRM_IOCTL_GET_CAP` + `/proc/devices` + `/dev/shm` tmpfs + `/sys/class/drm/card0/dev` in `kernel/src/linux.rs` & `kernel/src/linux_proc.rs`, `ST-DESK-01` `REDUCED_MOTION` deterministic zero-duration/instant-snap helpers in `kernel/src/pure/kinetic_fx.rs`, `ST-DESK-04` `Event::WindowSnap` + alias resolver + WCAG AA/AAA contrast & `FocusTokens` in `kernel/src/pure/sound.rs` & `kernel/src/pure/theme.rs`, wired in `kernel/src/lib.rs`):
- `cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/wave7-verify-test`: **PASS** (`498 passed; 0 failed; 2 ignored`, including `gpu` 7/7, `wsi` 4/4, `elf32` 4/4, `sound` 3/3, `kinetic_fx` 4/4, `theme` 4/4)
- `cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib --target-dir target/kernel-regressions -- --test-threads=1`: **PASS** (`16 passed; 0 failed; 0 ignored`)
- `.\scripts\build.ps1 -Profile debug`: **PASS** (`Built HKOS (debug)`)
- `.\test-boot.ps1 -NoBuild`: **PASS** (`desktop screenshot 1280x800`, `boot-512-4`, `boot-nohpet`)
- `.\test-userspace.ps1 -NoBuild`: **PASS** (`userspace`)
- `.\test-storage.ps1 -NoBuild`: **PASS** (`storage-1`, `storage-2`, `storage-3`, `storage-4`, `storage-zero-header`, `storage-unknown-tail`, `storage-legacy-valid`, `storage-legacy-invalid`)


## Wave 8 Runtime Verification (`e66e13f`)
Observed results on `master` after committing Wave 8 code (`e66e13f`: `ST-LIN-04` multi-arch `Arch`/`MultiArch` resolution & `SandboxPolicy` rootfs/script containment in `kernel/src/pure/hkpkg.rs`, `ST-DESK-05` universal `PackageFormat::{Hk, Deb, Msi, Exe}` `InstallReview` & atomic `RollbackRecord` in `kernel/src/pure/hkpkg.rs`, `ST-NET-01` CoreCLR PAL `PalVmManager` with strict `W^X` transitions & `PInvokeResolver` in `kernel/src/pure/dotnet_compat.rs`, `ST-NET-02` `GcSafepointCoordinator` STW safepoint/timeout-abort bridge in `kernel/src/pure/dotnet_compat.rs`, `ST-GFX-03`/`ST-GFX-04` `DescriptorHeap`, `RootSignature`, `DxCommandList`, and `ShaderLruCache` in `kernel/src/pure/dx_compat.rs`, `ST-GFX-05` `GamepadState` XInput/evdev normalization, `AudioRingBuffer`, and `FramePacingTelemetry` in `kernel/src/pure/dx_compat.rs`):
- `cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/wave8-verify-test`: **PASS** (`511 passed; 0 failed; 2 ignored`, including `hkpkg` 12/12, `dotnet_compat` 8/8, `dx_compat` 9/9)
- `cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib --target-dir target/kernel-regressions -- --test-threads=1`: **PASS** (`16 passed; 0 failed; 0 ignored`)
- `.\scripts\build.ps1 -Profile debug`: **PASS** (`Built HKOS (debug).`)
- `.\test-boot.ps1 -NoBuild`: **PASS** (`desktop screenshot 1280x800`, `boot-512-4`, `boot-nohpet`)
- `.\test-userspace.ps1 -NoBuild`: **PASS** (`userspace`)
- `.\test-storage.ps1 -NoBuild`: **PASS** (`storage-1`, `storage-2`, `storage-3`, `storage-4`, `storage-zero-header`, `storage-unknown-tail`, `storage-legacy-valid`, `storage-legacy-invalid`)

## Wave 9 Runtime Verification (`6d5706e`)
Observed results on `master` after committing Wave 9 code (`6d5706e`: `ST-FS-04` JBD2 transaction journal with software CRC32C & idempotent replay and `ST-FS-05` NTFS `$LogFile` redo/undo recovery & `$Secure` deny-before-allow ACL authorization in `kernel/src/pure/foreign_journal.rs`; `ST-WIN-06` sandboxed `WinPrefix`/`PrefixManager`, `CompatProfile` DLL overrides, atomic `MsiPlan` commit/rollback, and `AppCatalogEntry` in `kernel/src/pure/win_prefix.rs`; `ST-LIN-05` Wayland server core `WlShmPool`/`WlBuffer`/`WlSurface`/`XdgToplevel`/`WlSeat` and rootless `X11WindowMap` bridge in `kernel/src/pure/wayland.rs`, wired in `kernel/src/lib.rs`):
- `cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/wave9-verify-test`: **PASS** (`524 passed; 0 failed; 2 ignored`, including `wayland` 5/5, `win_prefix` 4/4, `foreign_journal` 4/4)
- `cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib --target-dir target/kernel-regressions -- --test-threads=1`: **PASS** (`16 passed; 0 failed; 0 ignored`)
- `.\scripts\build.ps1 -Profile debug`: **PASS** (`Built HKOS (debug).`)
- `.\test-boot.ps1 -NoBuild`: **PASS** (`desktop screenshot 1280x800`, `boot-512-4`, `boot-nohpet`)
- `.\test-userspace.ps1 -NoBuild`: **PASS** (`userspace`)
- `.\test-storage.ps1 -NoBuild`: **PASS** (`storage-1`, `storage-2`, `storage-3`, `storage-4`, `storage-zero-header`, `storage-unknown-tail`, `storage-legacy-valid`, `storage-legacy-invalid`)

## Wave 10 Runtime Verification (`1911266`)
Observed results on `master` after committing Wave 10 code (`1911266`: `ST-DESK-02` UTF-8 `TextDocument` with bounded undo/redo & search/replace, fixed-point 10^6 `CalcEngine`, and bounds-checked PNG/BMP/WAV/PDF `MediaProbe` in `kernel/src/pure/daily_apps.rs`; `ST-DESK-03` strict `Origin`/`TabSandboxCaps`/`TabProcess` site-isolation & HTTPS/mixed-content enforcement and `BrowserBroker` origin-scoped permission & download filename sanitization in `kernel/src/pure/browser_sandbox.rs`; `ST-NET-03`/`ST-NET-04` `TargetFrameworkKind`, `BclCapabilityProbe`, `DotnetCliPlan`, `DesktopUiFramework`, `select_runtime_for_tfm`, and `ManagedWindowMap` in `kernel/src/pure/dotnet_compat.rs`, wired in `kernel/src/lib.rs`):
- `cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/wave10-verify-test`: **PASS** (`535 passed; 0 failed; 2 ignored`, including `daily_apps` 3/3, `browser_sandbox` 4/4, `dotnet_compat` 12/12)
- `cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib --target-dir target/kernel-regressions -- --test-threads=1`: **PASS** (`16 passed; 0 failed; 0 ignored`)
- `.\scripts\build.ps1 -Profile debug`: **PASS** (`Built HKOS (debug).`)
- `.\test-boot.ps1 -NoBuild`: **PASS** (`desktop screenshot 1280x800`, `boot-512-4`, `boot-nohpet`)
- `.\test-userspace.ps1 -NoBuild`: **PASS** (`userspace`)
- `.\test-storage.ps1 -NoBuild`: **PASS** (`storage-1`, `storage-2`, `storage-3`, `storage-4`, `storage-zero-header`, `storage-unknown-tail`, `storage-legacy-valid`, `storage-legacy-invalid`)

### 2026-12-18 WinRAR 7.30 x64 — partial
Three debug QEMU runs of test-real-apps.ps1 advanced WinRAR.exe -? through timer suppression disable, numeric main-image resource lookup and OLE STA startup. Final run stopped on user32!GetMenu (exit 3221225785). Installer /? still raised 0xc06d007f. Suite reported 4/10 and a log sharing error. No GUI or archive operation verified. Existing menu creation and mutation placeholders require real window/menu state. Named and external resources remain open.

### 2026-12-18 Windows staged compatibility tests
Debug QEMU build ab8da622d601f844c4b75c8846dcba73, test-real-apps.ps1 -WindowsStages -TimeoutSeconds 125 passed 5/5. Requires local staged Rar.exe and UnRAR.exe 7.30 x64, Windows SDK, rustc and Framework64 csc. The test compiles menu.exe, SumSquares.cs and dx11_probe.rs. The latter two retain the old report labels RealDotNetApp and RealDx11Demo.
- Menu handle/state probe exited 0. Host menu_host.rs passed 21 tests including Wayland popup routing.
- Rar.exe compressed sample.bin with -m3. UnRAR.exe extracted it, both exited 0. SHA-256 matched 46ce273f29d323b9629ce109ca51ec01a19f3c052f77cd404698e68ea87916c8.
- Managed calculation printed 338350 once and exited 0. CIL subset only.
- DXGI factory, D3D11 device/context, visible window and swap chain created. Three Present calls counted, test-only Present excluded. No game rendering or FPS verification.
- Inventory comparison preserved all 2239 records. One host run dropped from 38.44 s to 17.81 s.
Open gaps include GUI WinRAR CreateDialogIndirectParamW, installer DialogBoxParamW, inherited shell working directory, distinct creation/access timestamps, full .NET libraries, shader and game compatibility. Windows execution-state requests are tracked per thread. No automatic sleep policy was added.

### 2026-12-18 WinRAR 7.30 x64 dialogs and bitmap support
Debug QEMU build 4090426b7cfe9a251dce30070c1d6109. test-real-apps.ps1 -WindowsStages passed 5/5 and -WinRarOnly -NoBuild passed 3/3 with the menu test common to both. The Windows probe checks modal initialization, GetDlgItem/GetWindow, coordinate conversion, Tab and EndDialog. The host menu_host suite passed 22 tests.
WinRAR.exe created test.rar and exited 0. UnRAR extracted the sample and exited 0. SHA-256 matched 5ae41df018ab1e2d5518e85a05ddc31f65c1e206dde60b44675864b6af329c57. Setup showed the license screen and returned 255 after QEMU Escape. This is a cancellation test only. The generic gap reporter also prints this expected nonzero status.
Open limits include setup installation, interactive archive browsing, custom controls, exact dialog units, owner windows, complete GDI operations, broader .NET framework support, real game rendering and GPU performance. GDI+ stream decoding uses the bounded PNG reader. The DirectX probe presents three blank frames.

### 2026-12-18 WinRAR archive list and common controls
QEMU debug build 737c0b6a069242e4ecbb581883764735. Host menu_host 24/24. Export check passed (1051 entries). Guest test-real-apps.ps1 -WindowsStages 5/5, -WinRarOnly 3/3, with menu.exe shared by both suites. The PE probe covers numeric SID conversion and field pointers, directory change waits and rearming, number formatting, file info and image lists, combo items, nested subclasses, registered messages and list-view insert/read/delete.
WinRAR.exe and the extraction verifier exited 0. Extracted sample SHA-256 b63585083c27a0e6d6abcaa6213e3de4498070452220fe086eb77bd0914c30e5. Installer cancellation exited 255. An earlier disposable VM acceptance attempt returned the installer error dialog. No completed installation observed.
Separate manual QEMU test with WinRAR 7.30 x64 opening test.rar: WebView2 unavailable, blank foreground window. After delayed Escape and Alt+F4 input the final screenshot showed test.rar (evaluation copy), menus, sample.bin, sizes and CRC. The process did not return to shell within 140 seconds. No GUI extraction or reliable close verified.
Limits include polled directory snapshots (transient changes can be missed), basic report lists without owner-data callbacks, logical icon handles, process-private recent paths and en-US number defaults. Program Files resolves to C:\home\user\Programs. No full framework or game coverage inferred from SumSquares or three blank D3D11 presents.

### 2026-12-18 WinRAR 7.30 x64 installer and configuration helper
Debug QEMU build eb1e9a66508567ed5a1c7a408d510725. Manual acceptance in a disposable guest only, no pre-created Programs directory. The installer created /home/user/Programs/WinRAR, started Uninstall.exe for setup and exited 0. Installed WinRAR.exe (3096360 bytes) matched the original SHA-256 3e0be90e34480de197968bd02b014c924bcb1b0a67a2a69ef9bef25e0db09ae1. The installed WinRAR.exe created installed.rar and the installed UnRAR.exe extracted installed-sample.bin, both exit 0. SHA-256 b63585083c27a0e6d6abcaa6213e3de4498070452220fe086eb77bd0914c30e5 matched the input. Clicking OK in setup reached the Done dialog. Enter closed it and the helper exited 0. The independent automated cancellation test still expects 255.
Host menu_host 25/25, kernel-regressions 18/18. Guest -WindowsStages 5/5, -WinRarOnly 3/3 including the shared menu.exe probe. The probe tests extended drive paths, DOS attribute round trip, shell child working directory, waiting and exit code 42, plus dialog button state. Export check passed.
Limits: extra DOS metadata is memory-only. New .exe files created by Windows programs beneath /home/user/Programs receive owner execute at creation. Shell launch is limited to open/default PE64 executables and does not provide elevation, generic document associations or full shell verbs. No reboot persistence, desktop integration, associations or uninstall verified. Setup completion panel has a blank area and some accelerator markers remain visible. Broader framework and game coverage remains open.

### 2026-12-18 WinRAR desktop archive association and clean close
Debug QEMU build cc5513a1cfcefa382e6c9e90178733cc. In a disposable VM, setup, its configuration helper, installed WinRAR creation and UnRAR extraction all exited 0. Extracted installed-sample.bin SHA-256 matched the input 496af7373c872e9a5edddaabd0b6ff678f3a4919b97be451a1b4447ee7ea6ce5. Refreshed desktop with F5 and double-clicked Desktop/installed.rar. The installed WinRAR launched as PID 8. After closing a blank foreground window with Alt+F4, the archive window showed the sample, size 9216, packed 3672. Another Alt+F4 exited 0. Previous build stopped on GetWindowPlacement.
Host menu_host 26/26, prompt checks 4/4, exports current (1058 entries). Guest -WindowsStages 5/5, -WinRarOnly 3/3 including the shared PE test for placement round-trip and invalid size. Installer cancellation 255 expected.
Automatic opening checks registered WinRAR file types and limits the executable to the first user's installed, user-owned, non-group/world-writable copy. Explorer and desktop share the handler. Explicit Open with WinRAR and ShellExecute archive dispatch have not been independently exercised. WebView2 unavailable, blank extra window remains. No GUI extraction, reboot persistence, full .NET framework or game rendering claim.

### 2026-12-19 WinRAR context extraction and Windows report-list selection
QEMU debug build ac5d058141656c3a2131758e5636c564. The disposable VM installed WinRAR 7.30 x64 and the installed copy created installed.rar. Twice invoked Extract to new folder from the desktop context menu. WinRAR PIDs 8 and 9 exited 0. Both Desktop/installed/installed-sample.bin and Desktop/installed (2)/installed-sample.bin matched input SHA-256 f0ee572dd132be701551a962e23931dc2627dc02a993059baf474bddc4dd9933. Explorer uses the same handler. Extraction runs the installed executable with overwrite disabled. A failure can leave partial files in its new directory.
Host menu_host 27/27. Guest WindowsStages 5/5, WinRarOnly 3/3 including the shared menu.exe test for selecting a report row, reading selection state and clearing it. Host checks also cover keyboard scrolling and control-click. No claim for owner-data lists, selection notifications, extraction within WinRAR's own dialog, WebView2, archive isolation, persistence after reboot, full managed runtime or commercial games.

### Managed arguments and Direct3D 11 pixel presentation
Debug guest f7f26b50087873f93817aee4890d4332 passed WindowsStages 5/5 and WinRarOnly 3/3 including intentional installer cancellation (255). Managed host tests passed 5/5 and graphics 6/6.
The C# console fixture exercises argument arrays, quoted arguments, UTF-16 string operations and loops. The Direct3D 11 probe obtains a swap chain texture and default render target view, clears and uploads padded RGBA rows, then checks four pixels per frame across three presents. Coverage is limited to this software rendering path. Full CLR, shader pipelines and game compatibility remain open.

### DXGI resizing and managed string predicates
Guest build 656261398b90288a58932e4e3e3b5653 passed WindowsStages 5/5 and WinRarOnly 3/3 including intentional installer cancellation. Managed and graphics host suites each passed 6/6.
The D3D11 test checks live texture and view rejection, unsupported format rejection, resizing to 320x240, new texture dimensions, scaled edge pixels, four presents and restoring the window dimensions. ResizeBuffers supports two RGBA8 buffers, zero flags and dimensions through 4096 per axis. Fullscreen changes, shader execution and commercial games are outside this test.
Managed String equality, inequality, static two-string Equals and IsNullOrEmpty are supported. SumSquares runs five times including quiet and help. This is a CIL subset.

### DXGI output and borderless fullscreen
QEMU build f9642ffcab809279766b8210b1785266 passed WindowsStages 5/5 and WinRarOnly 3/3 including intentional installer cancellation. Host UI 28/28, managed 6/6 and graphics 6/6.
The DX11 guest probe verifies the containing output, display bounds, count and short-buffer handling, mode matching and fullscreen state transitions. The desktop scales the focused client and maps left and right clicks to the sampled coordinates. The host test checks this mapping. Visual fullscreen presentation was not captured.
One active RGBA8 mode is exposed. Exclusive mode switching, ResizeTarget, vblank, gamma control, GPU acceleration and commercial game compatibility remain open.

### D3D11 software triangle drawing
QEMU build b3b8fd6bb9aec688099ccfba082e711e passed WindowsStages 5/5 and WinRarOnly 3/3 including intentional installer cancellation. Host graphics 8/8, UI 28/28 and managed 6/6.
The Windows probe checks Draw and 16-bit DrawIndexed via two viewport regions, background pixels, Flush and bound target lifetime through ClearState. Host tests include 32-bit indices and invalid ranges. Standalone devices no longer allocate a redundant 640x480 swap chain.
This is an HKOS software passthrough path. It expects one initialized vertex stream of float4 position and float4 RGBA, triangle list or strip, one viewport, no depth attachment and one RGBA8 back buffer target. It does not interpret shader bytecode or arbitrary input layouts. Out-of-frustum vertices reject the draw. Limits include 16 MiB per initialized buffer, 65536 vertices per draw and a conservative software work cap. No commercial games or GPU acceleration were tested.

### Direct3D 11 streaming and compact input layouts
QEMU build 5841571341699ecdaaa6bcffffbd1221 passed WindowsStages 5/5 and WinRarOnly 3/3 including intentional installer cancellation. Host graphics 9/9, UI 28/28 and managed 6/6.
The PE probe maps dynamic vertex data with WRITE_DISCARD and WRITE_NO_OVERWRITE, rejects duplicate maps, copies to a default buffer and patches byte ranges without rebinding. It verifies independent original and copied colors and tests a compiled DXBC input signature with float3 POSITION and RGBA8 COLOR using Draw and DrawIndexed.
Supported layouts use one per-vertex stream, POSITION float2/3/4 and COLOR float4 or RGBA8 UNORM with matching ISGN masks. This reads the signature only. Shader execution, general layouts, texture sampling, GPU acceleration and commercial game testing remain open.

### Programmable DXBC subset, managed paths and Linux checks
Guest build 18ecb1a8a84db48c68296ad87ac9ae53 passed WindowsStages 5/5, WinRarOnly 3/3 including intentional setup cancellation, and LinuxOnly 2/2 (BusyBox echo, basename, dirname and Debian Hello). Host graphics 12/12, managed 6/6 and UI 28/28.
The software interpreter supports limited straight-line vertex and pixel shaders with arithmetic, masks, swizzles and dot products. The Windows probe checks transformed coverage, colors and grayscale using SDK-compiled shaders. No texture sampling, general shader compatibility or hardware acceleration claim.
Managed System.IO.Path filename, stem and extension tests cover drive paths, POSIX paths and mixed separators. They do not establish full filesystem or CLR compatibility. The Start orb opening highlight uses existing frames and respects reduced motion. No physical mobile or legacy hardware testing.

### Managed file reads and drive-relative paths
Guest 3100c359bed251aedb3d6aaebd1ef87c passed WindowsStages 5/5, WinRarOnly 3/3 including setup cancellation and LinuxOnly 2/2. The seventh managed invocation checks File.Exists and reads the same file via POSIX, mixed DOS and relative names. File.ReadAllText accepts UTF-8 with optional BOM up to 65536 bytes, using parent credentials. Managed read failures stop evaluation. Full CLR exceptions and network paths remain open. Drive-relative names use the active directory on the current drive and root on other drives.

### Managed writes and large reads
Guest ace12c764d695de1c6dd8a6d4e3f2fac passed WindowsStages 5/5, WinRarOnly 3/3 including intentional setup cancellation, and LinuxOnly 2/2. BusyBox cp and sha256sum verified a guest copy against the host digest. Managed 7/7, graphics 12/12 and UI 28/28 host tests passed.
Managed File.WriteAllText and AppendAllText write UTF-8 through parent credentials. ReadAllText uses 64 KiB chunks and detects UTF-8, UTF-16 and UTF-32 BOMs. The whole decoded string still needs memory. I/O errors stop execution and interrupted writes can leave partial files. SumSquares verifies overwrite, append and larger reads through multiple path styles. The title bar accent uses existing opening frames with reduced-motion fallback. No physical mobile or older hardware validation.

### Managed binary files and adaptive resolution controls
Guest 4a681b1479da7e0a22479fd32a63498a passed WindowsStages 5/5, WinRarOnly 3/3 including intentional setup cancellation, and LinuxOnly 2/2. Debian Hello and BusyBox ran. Guest copy and rename checksums matched the host. Managed 8/8, graphics 12/12 and UI 28/28 host tests passed.
Managed Byte and Int32 arrays support indexed access, shared references and bounds checks. New array allocations have a cumulative 32 MiB interpreter budget. ReadAllBytes and WriteAllBytes use the existing credential-aware callbacks. The C# fixture round-trips 1024 bytes between DOS and POSIX names. The display settings dialog now adjusts its width and button geometry. Six widths checked arithmetically, physical touch devices untested. General CLR, GPU and Debian application coverage remains incomplete.

### ByteScan and responsive Smart Hub
Guest 8a491ac4ef2693ea9dca7e604061f87a passed WindowsStages 6/6, WinRarOnly 3/3 including intentional setup cancellation, and LinuxOnly 2/2. Nested Linux copies and rename checksums matched the source. Managed 9/9, graphics 12/12, UI 28/28 and Smart Hub 4/4 host checks passed.
Added Int32 switch, shifts, bitwise operations, unsigned comparisons, division and remainder and two-string Path.Combine. ByteScan runs on Windows and HKOS with exact output comparison. Smart Hub uses a shared compact shortcut layout and hover accent. Physical touch devices, arbitrary CLR programs and commercial games remain unverified.

### Int64 and adaptive desktop
Guest ebbed4197469da1f1d186cdc18f54409 passed WindowsStages 6/6, WinRarOnly 3/3 including intentional setup cancellation, and LinuxOnly 2/2. Debian Hello and BusyBox ran. wc verified byte count after rename. Managed 10/10, graphics 12/12, UI 28/28 and Smart Hub 5/5 host checks passed.
Added 64-bit integer operations, conversions and console output. ByteScan matched the Windows reference. Smart Hub supports keyboard focus across pinned actions. Slow frames reduce animation frequency and disable Hub blur. Physical device tests and end-to-end keyboard checks remain open. No universal .NET or Linux support claim.

## Managed desktop dialogs

HKOS now executes managed entry points in the registered child process. The CIL interpreter recognizes static WinForms and WPF MessageBox.Show calls with text, optional caption and optional button enum. The HKOS dialog blocks the caller until a selection and returns the numeric enum value. This is a limited intrinsic, without general WinForms or WPF framework loading, XAML or data binding.

Run ./test-real-apps.ps1 -Forms and ./test-real-apps.ps1 -Wpf separately. Both compiled x64 probes passed in QEMU using OKCancel and Escape. Other overloads and button combinations were not exercised. WindowsStages passed 6/6, WinRarOnly 3/3 and LinuxOnly 2/2. Rebuild before using -NoBuild after applying this patch.

## Managed editor and DXBC conditions

The Forms and Wpf suites now also construct a single TextBox, attach it via Controls.Add or Content, run Application.Run and verify the edited text after Escape. Both x64 .NET Framework probes returned Ahi in QEMU using a 10-second focus delay. This is a bounded intrinsic for one single-line control, with HKOS-specific Escape handling. General event dispatch, designer code, arbitrary CLR objects, XAML and multi-control layout are outside this subset. The editor uses software rendering with redraws on edit and cursor movement. Physical devices have not been validated.

Software DXBC adds EQ, GE, LT, NE and MOVC with lane mask tests. The LinuxOnly suite checks BusyBox dirname, realpath and expr in addition to the file-copy and dynamic ELF checks.

## Managed runtime work queue and metadata

Run ./test-real-apps.ps1 -Runtime with .NET Framework 4.x and the .NET 8 SDK installed. The suite compiles tools/RuntimeProbe.cs twice as x64 managed PE files, runs both inside HKOS, and requires expected type names, the completion marker and exit 0. Both targets passed in QEMU including explicit TaskAwaiter.OnCompleted. The WindowsStages regression passed 6/6. Run rustc --edition 2021 --test tools/clr_host.rs -o build/clr-host.exe followed by ./build/clr-host.exe for 14 host tests.

This implements a CIL subset. Type names come from TypeRef and TypeDef metadata for simple types. Handles, static Int32 fields, static void delegates, cooperative Thread.Start/Join, Task.Run(Action), Wait, Delay, IsCompleted and explicit awaiter operations share one interpreter. Ready work polls every 32 top-level instructions and at selected waits. Logical workers run to completion unless they explicitly dispatch more work. This is not a parallel thread pool. Delays and sleeps accept 0 through 60000 ms and the per-interpreter job table currently holds at most 1024 entries including completed work. Unsupported calls or worker errors can end interpretation. General assembly loading, arbitrary generic method construction, managed exception unwinding, full reflection, JIT and CoreCLR hosting remain open. Rebuild after applying the patch before using -NoBuild.

## Compiler-generated async Task and method reflection

The Runtime suite now tests optimized x64 Framework and .NET 8 compiler output with nested async Task methods. The guest runs MoveNext synchronously to suspension, retains state-machine fields, resumes after two timer deadlines and completes the outer task. Type.GetMethod looks up declared public methods by name. Invocation supports unambiguous parameterless static void or string methods with null target and argument array. Missing names yield null and unsupported or ambiguous calls fail. The reflection probe checks method name, declaring type, returned string and a shared-field update.

Both probes passed in HKOS QEMU. The Forms and Wpf suites and all six WindowsStages checks passed on the same rebuilt kernel. The CLR host suite now contains 16 tests. This subset assumes simple value-type machines and successful completion. It does not implement Task<T>, general async exceptions or finally handling, the full managed object model, parallel scheduling or arbitrary runtime dependencies. The previous queue and timer limits still apply. Rebuild before using -NoBuild.
