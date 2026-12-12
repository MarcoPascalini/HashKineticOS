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
