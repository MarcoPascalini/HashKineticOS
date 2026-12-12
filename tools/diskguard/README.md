<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HKOS DiskGuard (host tool, not an HKOS application)

Rust tool for offline **regular disk images only**, usable on the development host.
It cannot format, repair or write a physical disk and cannot make the foreign
filesystem drivers writable. It preserves the damaged original for investigation.

Stop QEMU, unmount the image and stop other writers first. File locks are advisory
on Unix: they cannot stop an uncooperative process. Use a private directory and an
independent backup device; directory permissions and storage health remain essential.
Windows testing is pending. Filesystems without hard-link support fail rather than
publishing an unverified copy. Large sparse images are copied in full.

```powershell
cargo run --manifest-path tools/diskguard/Cargo.toml --target-dir target/diskguard -- backup disk.img backup.img --offline
# Save the printed SHA-256 separately, offline and securely.
cargo run --manifest-path tools/diskguard/Cargo.toml --target-dir target/diskguard -- verify backup.img SAVED_SHA256
cargo run --manifest-path tools/diskguard/Cargo.toml --target-dir target/diskguard -- recover backup.img recovered.img SAVED_SHA256 --offline
```

The destination must not exist. A `.hkos-partial` file is not a completed backup;
an interrupted copy must be repeated to a different name. A source hash mismatch,
copy/readback failure, existing output or busy source causes failure. Recovering
always creates a new image, never replaces the damaged disk. Keep original and
backup images until the recovered image has passed filesystem and application tests.

SHA-256 detects damage against the saved trusted hash; it does not authenticate
a maliciously replaced backup/hash pair, encrypt files, or guarantee recovery after
loss of both original and backup. Linux/Windows repair tools need separately reviewed
ports or compatible host execution; neither arbitrary binaries nor a kernel are
bundled by this tool. No physical-device recovery is implemented.

Tests: `cargo test --manifest-path tools/diskguard/Cargo.toml --target-dir target/diskguard`

## Experimental ext4 file creation (Linux development host only)

`ext4-create` writes one new root-directory file to a **new image copy**, using
administrator-installed e2fsprogs `debugfs`/`e2fsck` as reference tooling.
It does not make HKOS's kernel/VFS writable. NTFS, Btrfs and XFS writes are refused.
No mounts, guest Linux kernel, Wine or physical-device writes are used.

```text
hkos-diskguard ext4-create ORIGINAL.img NEW.img PAYLOAD /new-file.txt ABS_DEBUGFS ABS_E2FSCK --offline
```

Required: stopped/unmounted whole ext4 image, trusted installed tool paths and a
private directory. Source and output hashes are printed; retain the untouched original
as the rollback image on independent storage. Only clean volumes pass; no automatic repair,
journal replay, clearing dirty flags, overwrites or formatting. The first corpus excludes
encrypted/casefolded/external-journal/shared-block/verity/bigalloc layouts. The root must
have the expected plain extent-directory flags; links and nested paths are not allowed.
The payload must be nonempty and at most 8 MiB. New files have uid/gid 0 and mode 0600;
this is an explicit privileged host operation, not HKOS per-user permissions enforcement.

Pre/post `e2fsck -fn`, payload dump/readback, private staging, original-image hashing,
tool timeouts and no-replace publication guard the operation. Process interruption
may leave `.hkos-write-*` staging files; they are **not** completed images. Reference
tools are trusted host code, not sandboxed against malicious images; use disposable
VMs for untrusted filesystem images. Windows/physical hardware testing is outstanding.

Real tests (tool paths must be installed by the host administrator):
```text
HKOS_DEBUGFS=/absolute/debugfs HKOS_E2FSCK=/absolute/e2fsck HKOS_MKE2FS=/absolute/mke2fs cargo test --manifest-path tools/diskguard/Cargo.toml --target-dir target/diskguard --test ext4_writes -- --ignored --test-threads=1
```