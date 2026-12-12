<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# Authorization and recoverable-failure corrections

## Rules

- A user must not discover file contents or paths through search when ordinary read
  or directory access would be refused.
- Only an administrator may inspect or restore a system-wide snapshot. Applications
  may control their own user's processes, not another user's processes or services.
- A failed operation must release resources it never successfully delivered.
- Unsaved mapped changes must remain available for retry after a failed sync/unmap;
  an error must not be reported as successful storage.
- Only successful disk commits may advance the saved-file record. Failed commit
  intent must remain recoverable and must not be overwritten by a different operation.
- The last-known-good preview must survive failed replacement preparation/publication.

## Checked path inventory

All paths below were read in this correction; execution is distinguished from review.
No existing account settings, settled records, foreign volumes or permissions were migrated.

| Rule | Paths/flows checked | Result and evidence |
|---|---|---|
| Search authorization | INDEX syscall; fs::index_search; /home and /trash recursive traversal; tokens; lazy loading; VFS allowed/traverse/access; shell `find`; runtime search wrapper | Caller credentials reach search, unreadable directories/files are excluded before loading, final results are rechecked. The shared match cache was removed. Actual-module host tests exercise revoked modes, denied traversal and a foreign-owned lazy file; native QEMU executes mode revocation/readback through the syscall. |
| Snapshots | SNAPSHOT create/list/restore dispatch; persistence create/list/restore; restore system-file helpers; shell snapshot/snapshots; runtime snapshot helpers; m104 test | All three system-wide operations require root at both boundaries. Snapshot restore validates all saved paths before modifying the namespace. Listing errors propagate to the shell. Host tests restore actual saved data as root and verify uid 1000 cannot modify it; QEMU verifies all three syscall refusals for uid 1000. |
| Process control | KILL and SIGNAL, including SIGKILL; authorize_control; internal process::kill; scheduler signal queue; shell kill/runtime kill/signal; OOM triage | Both user-facing dispatches require owner uid or root. Group equality is insufficient. Self/early-process protections remain. Internal OOM termination is kernel authority, not a caller-controlled target bypass, and was reviewed without changing its policy. Actual process helper tests cover another uid, owner, root and missing PID; no native cross-account session is claimed. |
| Failed process creation | spawn first-thread failure; fork registration/first-thread failure; add_thread count rollback; VMM fork partial failure; destroy; thread reaper | Spawn/fork share unstarted-process cleanup; partial fork permission changes are shot down even on failure. Host tests execute 64 failed forks and 64 failed execs with unchanged process/frame counts, then successfully fork. Teardown no longer leaks frames if retained file writeback fails. |
| Handle publication | CHANNEL_CREATE; pair insertion; full/partial user copyout; HandleTable insert/remove; channel endpoint Drop; OPEN/DUP; CHANNEL_SEND/RECV | Pair publication removes both new slots if output fails and the first slot if second insertion fails. Space/table locks are taken in that order; the table stays stable through publication. OPEN/DUP return their handle in the syscall result and have no fallible output-copy step. SEND/RECV do not install transferred handles. Host tests cover 512 failed publications and a nearly full table; both native boots repeat 512 bad-pointer calls, a partial-copy failure, and successful send/receive afterward. |
| Mapping failures | writeback_page; MSYNC; MUNMAP; VMA splitting; file-page reclaim; page_cache write/write_node/sync/invalidate; forced destroy; runtime wrappers | MSYNC/MUNMAP return load/quota failures. Unmap keeps all affected mappings/frames on failed preparation; reclaim does not release an unsaved page. Cache sync rejects remaining dirty writeback failures. Explicit exit logs failure then discards frames: an exiting process cannot guarantee retention indefinitely. Host tests verify content, VMA/frame retention, failed reclaim, retry, quota errors and forced-exit cleanup; QEMU verifies mapped bytes through file readback. |
| Commit/sync failures | sync syscall; shell sync; syncd; sync current-file scans/removals/writes; per-batch SYNCED/backing publication; HKFS2 commit/ordered pointer writes/bitmap/overlay/pending frees; snapshot and swap commit callers | Lazy read errors no longer become a zero checksum. Each successful batch publishes only after its commit. Failed staged edits restore volatile state; failed commits retain frozen intent and retry before further mutations. Snapshot/swap callers share the retained commit implementation and propagate commit errors; system snapshot creation is administrator-only. Host tests retry actual persistence through injected flush failure, check backing publication, and remount/read data. Library tests cover each reported commit failure site in one bounded transaction, capacity failure and failed staged allocation. Existing power-cut tests also pass; this is not arbitrary-damage certification. |
| Preview preservation | package.ps1 release build, EFI/kernel/initramfs/BIOS copies, runner/readme copies and checksums; Publish-HkosPreview staging/backup/rename/finally; test-package consumer | Preparation and checksum validation finish in a same-filesystem staging directory. Prior preview remains untouched on preparation failure; final rename failure restores it. Successful replacement retains a unique last-good directory. Consumer still boots the fixed version path. PowerShell tests exercise four failures plus success; the full release package boot was not run. |

## Reproduce

From the repository root on Windows:

```powershell
cargo test --manifest-path kernel/Cargo.toml --lib --features ntfs-write-test
cargo test --manifest-path tools/kernel-regressions/Cargo.toml --target-dir target/kernel-regressions --lib -- --test-threads=1
pwsh -NoProfile -File scripts/test-package-transaction.ps1
./test-safety.ps1
./test-safety.ps1 -NoBuild -Bios
```

`scripts/test.ps1` includes these host tests and both native safety boots.
The native `safety` program is explicitly packed into the initramfs by `build.rs`.
The host harness compiles actual kernel modules; only hardware, scheduler execution
and address translation are mocked. It is not a substitute for native boot testing.

Observed here on 2026-12-06: 107 kernel-library tests, seven actual-module runtime tests,
PowerShell preservation tests, native builds, UEFI and BIOS safety boots, then separate
disk readback/fsck boots all pass. Native tests used four virtual CPUs, 512 MiB RAM and
a disposable 16 MiB SATA image. No physical drive or Windows host was used.

## Limits

Global snapshots are deliberately unavailable to the ordinary uid-1000 development
session; a future authenticated administrator/session model can expose them appropriately.
No account escalation API was added. Snapshot authorization is not a claim that the
existing multi-batch snapshot format is an atomic, fully featured backup product.

Forced process exit may still lose changes that storage refuses: the failure is now
reported, rather than silently pretending the save succeeded. Applications must handle
MSYNC/MUNMAP errors before exiting. Persistence still uses asynchronous disk sync; mapped
writeback completion into the VFS is not a promise that hardware has durably flushed it.

The complete OS regression, full release preview packaging/boot, physical media tests,
Windows-host packaging and native multi-account concurrency tests remain unrun for this
focused correction. Existing foreign-filesystem write safety gates remain unchanged.