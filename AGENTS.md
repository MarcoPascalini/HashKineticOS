<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# AGENTS
- This repo is HashKineticOS (Rust OS), not a web app. Build order: user/ -> kernel/ -> loader (root); loader build.rs packs user binaries into the initramfs.
- Legacy BIOS boot lives in bios/ (MBR+stage2 asm in src/boot.s, stage 3 Rust) and tools/mkbios (image builder); it must hand the kernel the same BootInfo v2 as the UEFI loader so there is one kernel entry path.
- Design decisions live in DECISIONS.md; status/evidence in STATUS.md (report only observed results).
- Kernel crypto uses RustCrypto crates in software mode (`aes_force_soft`, `chacha20_force_soft` in kernel/.cargo/config.toml) because the kernel target has no SSE; keep new crypto behind kernel/src/pure/crypto.rs with KATs in `self_test`.
- Persistent data lives in HKFS2 (kernel/src/pure/hkfs2.rs); never reformat a volume that is not blank or legacy HKFS0001 (data-loss rule, covered by test-storage.ps1).
- User FPU/SSE + FS base are switched eagerly in sched::schedule (kernel stays soft-float); signals are delivered only in sched::on_trap_exit to user frames.
- Frame allocation prefers the current CPU's NUMA node via BuddyCore::alloc_in over SRAT ranges (one buddy, no per-node metadata copies); priority 0 is gated by a per-process inherited, raise-only prio_floor.
- Automatic formatting requires a complete successful zero-byte scan of the bounded target region; headers alone cannot establish blankness, preventing foreign/damaged data loss.
- Disk recovery tools operate only on offline regular image files; foreign writes remain gated until each format's mutation and recovery semantics pass fault-injection and interoperability tests.
- Boot animation reads monotonic real stage states in a bounded-rate kernel task; synchronize framebuffer handoff before shell drawing and add no artificial startup delay.
- Experimental foreign mutations run on private offline image copies with rollback and no-replace publication; host tools are not native HKOS write support.
- Native ext4 is an alloc/core Rust port with software CRC32C and caller-supplied runtime values; call it only in task context with exclusive device ownership and abort-on-panic semantics, never from IRQs.
- Native ext4 kernel writes remain gated by the opt-in disposable-UUID test feature and require a validated, explicitly reserved same-partition redo trailer before JBD2 replay; no resize, historical-tear repair or physical-drive certification is implied.
- Production NTFS writes require native $LogFile, $Secure authorization and Windows interoperability; only the separate disposable resident-overwrite test feature may commit bounded after-images through HKOS journaling, never infer permission from a valid MFT record.
- Route ext4 and disk-tool host builds, including crate-local Cargo defaults, to the already-excluded root target folder and omit all generated outputs from source deliveries; the platform-managed ignore file must not be edited.
- Before major functionality, research mature upstream alternatives and assess licensing, maintenance, security, dependencies and portability; integrate and test appropriate reuse before inventing another engine.
- Experimental NTFS writes stage entire bounded operations in the alloc/core HKOS journal with exclusive separately reserved storage; recover HKOS intent before upstream Windows log replay, and never enable production writes from host fault-test results.
- Keep the typed NTFS session API behind a default-off Cargo feature and runtime opt-in; require non-overlapping explicit reservations and staged-only engine access so foreign-created volumes retain standard layout and failed operations cannot bypass journaling.
- Native NTFS tests need a boot-bound opt-in journal, unchanged preflight and clean Windows logs; only same-size resident fixtures are writable natively, everything else stays with the host-only upstream engine.
- Use the host-tested quota size-delta helper for VFS accounting and pass final logical sizes from overwrites; keep truncation and its quota delta under the same file lock to prevent stale shrink accounting.
- Search checks caller read/traverse rights before loading content; system snapshots require root, and kill/signals require same-user ownership or root to avoid cross-user disclosure and mutation.
- Retain failed writeback mappings and HKFS2 intent; retry commits unchanged and publish sync records/backings only after success so failures cannot silently discard data.
- Roll back unstarted processes and unpublished handle pairs; stage preview replacements beside the destination and preserve the prior package so resource/copy failures leave recoverable state.
- Host runtime regressions include the real VFS/process/VM modules with mock hardware in tools/kernel-regressions; native syscall regressions must also be listed in the loader's initramfs program list so QEMU runs shipped code.
- Quota is charged to the file owner for every write path (syscall, truncate, mapped writeback); Recycle Bin keeps the charge and permanent delete releases it, so cross-user writes cannot shift cost to the writer.
- Installer writes partition contents only inside new partitions and publishes GPT backup-first, primary-header-last with flushes, keeping kept partitions' GUIDs/attributes, so any interruption leaves the old or new table (kernel/src/pure/installer.rs tests).
- In-OS installs go through installer::execute (pure, host-tested): recheck reviewed state, clone live ESP named "HKOS EFI System", installed ESP named "EFI System Partition" so it is not mistaken for live media.
- USB mass storage is BOT/SCSI on the polled xHCI driver; USB disks join DISKS only after persistence selection so boot never formats them; non-512-byte blocks are refused.
- Other languages (C/C++ via cc/bindgen, Python, Go and Java (JVM) and others in user space) may be integrated when a mature library beats a rewrite; keep license, ABI and sandbox boundaries explicit and the kernel core in Rust.
- Shared-ESP installs only add \EFI\HKOS via kernel/src/pure/fat32w.rs (refuses dirty/foreign state); the live loader adds a short-form HD() boot entry once per install with a reboot-loop guard.
- Legacy BIOS installs use a GPT BIOS boot partition + stage 1 in the protective MBR, only when the MBR code area is empty; existing boot code (GRUB) is always preserved.
- USB hubs are enumerated recursively with route strings/TT in xHCI slot contexts; UAS uses one stream (tag 1) at SuperSpeed and READY IUs at high speed.
- Shutdown/restart go through acpi::clean: page cache, HKFS2 and disk flush must all succeed or power-off is refused; the POWER syscall is root-only and suspend stays hidden until tested.
- Boot log: serial::_print feeds ui::boot's bounded log via allocation-free try_lock capture (never blocks; drops counted), redaction in pure/boot_log.rs; help is offline until HTTPS + user-chosen AI.
- UI text only via ui/text.rs (fontdue, OFL fonts, fit/wrap); colors only from pure/theme.rs via ui::kit; effects in pure/kinetic_fx.rs; sounds = pure/sound.rs motif, async task (never blocks UI/boot). Login: Argon2id /home/.hkos/login, refuse degraded entropy, sync before sign-in. Drive letters (pure/drive_letters.rs, X: paths in user_path) keyed by partition identity in /home/.hkos/drive-letters.conf, never disk order. Blur = integer pure/glass.rs; animations obey REDUCED_MOTION.
- Graphical boots keep console input locked and start /bin/init only after sign-in (console::start_session); `/home/.hkos` is root-only by path because directory ownership is not persisted.
- Installer blank verdicts need a full zero scan at review and again before writing; resume only via the LBA-33 intent marker with zeros outside new partitions; disk identity uses the device-reported serial.
- Test dashboard: HttpListener page, plan.json steps in child pwsh, token-guarded POSTs; covered by test-dashboard-selftest.ps1.
- hk resolver (pure/hkpkg.rs) backtracks within a work budget, checks Conflicts/Breaks both ways, plans only safe hashed items; .gz = miniz_oxide + own CRC/ISIZE checks (bounded, no_std).
- Ticket execution rule: always finish a ticket completely (implementation + all required unit, syscall/integration, and build/boot acceptance tests + status/evidence updates) before moving on; if a ticket blocks another ticket, prioritize the blocker first.

<!-- LOVABLE:BEGIN -->
- Add/Remove Programs runs the fixed read-only hk with bounded private output in a background task; hk rechecks a hash-bound dependency/status review and the UI requires script-warning acknowledgement, keeping package privileges out of the desktop.
<!-- LOVABLE:END -->
