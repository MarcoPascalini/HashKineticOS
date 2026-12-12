<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# Experimental HKOS NTFS write API

The tested HKOS operation journal now backs a typed, alloc/core filesystem write API in
`kernel/src/pure/ntfs_api.rs`. The concrete adapter to the pinned MIT/Apache rust-fs-ntfs
engine is in `tools/ntfs-eval/api.rs` and **remains offline-only**. The separate native
resident-file test slice is described below. Ordinary kernel NTFS mounts remain read-only:
there is no full native upstream engine, general writable VFS, completed native
SID/DACL/account policy or physical-drive qualification.

## Two explicit gates

1. Enable `experimental-ntfs-write` to export the kernel-library API. It is not a default
   feature and has no effect on automatic mounts.
2. Supply `OptIn::Experimental` when explicitly provisioning or opening a Session.
   The default is `OptIn::Disabled`, which refuses before any write.

```powershell
cargo test --manifest-path kernel/Cargo.toml --lib --features experimental-ntfs-write
python tools/ntfs-eval/run.py test.vhdx NEW_DISPOSABLE_DIRECTORY --journal --qemu-img PATH_TO_QEMU_IMG
```

The normal `scripts/test.ps1` also tests the feature-enabled library separately from the
default library. The host harness imports the same module directly; it never enables a
native kernel mount. `--journal` now runs create, 8 KiB write, rename and unlink through
the typed API, not merely the previous harness-local transaction wrapper. Initial test
seed/USN preparation remains a journaled qualification-only helper, not a public operation.

## Compatibility with existing NTFS drives

- No HKOS-created NTFS UUID, formatter marker, partition type or NTFS reformat is required.
- The existing standard NTFS boot sector and declared capacity remain unchanged.
- A separately reserved 2 MiB journal is required; never take guessed slack, resize the
  partition or place the journal in an ordinary NTFS file through the writer it protects.
- Reservations describe underlying device identities and absolute byte ranges, supplied
  by the trusted block layer holding exclusive ownership. Same-medium ranges may be
  adjacent but never overlap; length/alignment/overflow checks run before journal writes.
  Distinct IDs must not disguise aliases of the same physical medium.
- Explicit provisioning scans every journal byte successfully and requires all zeros.
  Opening a missing, foreign or mismatched journal refuses; it never formats automatically.
- Journal anchors bind the existing volume boot-sector hash and geometry, not its creator.
  The journal must remain paired and available until durable retirement/recovery.

These properties preserve standard NTFS layout; they do **not** mean every NTFS feature,
volume state or Windows interoperability case has been qualified. HKOS native preflight
still refuses the supplied image's `0x0080` state; the host adapter uses the existing
separate upstream disposable-image policy, not a relaxation of HKOS's native gate.

## Operation and recovery ordering

The API additionally exposes atomic `CreateWithData` and compare-before-append `Extend`.
The offline adapter implements these using the pinned upstream writer inside one staged
transaction; non-resident unlink uses the existing `Unlink`. These new variants do not
extend the restricted native resident test engine. See `NTFS-INTEROPERABILITY.md` for
the reproducible non-resident operation/fault and Windows/Linux checking suites.

`Session::open` requires explicit reservations, checks runtime consent and recovers HKOS
intent. It does not auto-provision or immediately authorize filesystem operations.
The caller must execute `Operation::ReplayWindowsLog` successfully before any mutation.
Each operation invokes the trusted Engine's policy inspection, stages the entire mutation,
verifies the staged filesystem result, then commits through the tested journal. Only
durable, verified home state and journal retirement acknowledge success. Engine failures
discard uncommitted staging. I/O errors swallowed by an adapter still poison the operation;
commit failures close the Session and require reopen/recovery. Panic handling must discard
the Session; native adapters must run in task context with abort-on-panic semantics.

The Engine contract is an integration seam, not permission proof: a native adapter must
implement bounded HKOS preflight, hibernation/flags/feature refusal, Windows log support
and SID/DACL/account authorization. The offline adapter refuses dirty/hibernated volumes,
retains upstream Windows replay and refuses new staged checker findings. It is not suitable
for physical drives and must never be relabelled as native authorization.

The journal retains its tested bounds: 512 changed 512-byte sectors, 4,096 staged events,
512 KiB trace data and immutable boot sector. Oversized operations fail closed; this is
not unbounded large-file writing. Whole-volume hashing remains deliberately expensive;
there is no production-speed or universal recovery claim.

## Windows handoff

A completed, durably retired operation needs no HKOS change to NTFS's format. An interrupted
operation **must first recover through HKOS with its paired journal** before Windows or any
other writer opens the volume. Windows cannot replay HKOS's external journal. Do not
dual-mount the volume, move an interrupted volume without its journal or resume a Windows
hibernated session after external writes. Missing/corrupt journals, unrelated historical
damage, dishonest flushes and failing media remain fail-closed/unsupported conditions.

## Evidence and remaining work

API unit tests cover default-off consent, overlap, creator-neutral provisioning, missing
journals, permission denial, required Windows replay, discarded engine errors, swallowed
I/O errors and commit-error reopen/recovery. They test policy enforcement with a small
synthetic engine; they do not certify native ACL behavior.

`docs/ntfs-api-results.jsonl` and `docs/ntfs-api-summary.json` record the integrated Windows
volume fault sweep and readback results. The earlier `NTFS-JOURNAL-EVALUATION.md` remains
historical evidence of the journal itself, not a substitute for this API rerun.

Outstanding: native runtime/device/VFS port, strict HKOS original-image import/state
qualification, complete native security authorization, Windows chkdsk/interoperability,
cache/reordering/4Kn/controller/physical-power-loss tests. No physical-drive writes or
full OS regression are claimed for this change.

## Native kernel slice and Windows verification image

`ntfs-write-test` additionally compiles `kernel/src/fs/native_ntfs.rs` into the foreign
filesystem initialization path. It uses the same Session and journal against actual
kernel SATA block I/O. An external 2 MiB journal plus a separate 512-byte control sector
must explicitly bind the NTFS boot hash, volume size and full file reference. Nothing is
stored in guessed NTFS slack, and no creator-specific NTFS UUID is required. The boot
initialization owns this operation before ordinary read-only imports; it is not a new
general writable mount or a userspace write syscall.

The native engine reuses HKOS's strict preflight and resident-record planner. Only the
existing `/HKOS-NATIVE.txt`, exact before/after contents of equal length, is writable.
Create, growth, rename, unlink and pending Windows log replay are refused. Clean/empty
logs must already pass native inspection. The experiment preserves existing Windows
LSNs instead of inventing unwritten LFS transactions, and preserves filename/index size
caches and timestamps. Those caches can legally lag authoritative resident DATA; the
disposable profile checks actual DATA and preserves the cached fields, while the earlier
strict planner's policy remains unchanged. This is a content-overwrite qualification,
not complete file-write timestamp/account/USN semantics or native ACL authorization.

Observed: **834/834 integrated host interruptions**, **34/34 native resident interruptions**,
**49 host harness tests** (one optional image test ignored), **83 default / 92 API / 93 native
kernel library tests** (two optional image tests ignored), and three staging tests pass.
QEMU UEFI SATA whole-volume and GPT-partition writes/reboots pass. The standard kernel
boots with both volume and journal hashes unchanged. ntfscat reads the kernel-written
25-byte content and the preserved untouched file; ntfsfix --no-action reports success.
fdisk recognizes a standard GPT Microsoft basic-data partition. No Windows chkdsk or
physical-device test was run here, and ntfsfix is not a substitute for chkdsk.

The supplied verification VHDX contains the GPT NTFS partition actually written by the
kernel. Its partition bytes were preserved exactly during packaging; qemu-img conversion
back to raw is byte-for-byte identical. The companion journal is durably retired. The
volume was formatted by NTFS-3G and seeded using the pinned upstream host engine; **the
tested final overwrite was performed by HKOS in QEMU**, not by a host tool. This does not
claim HKOS formatting or a Windows-created native write test; the supplied Windows image's
0x0080 state remains refused by the native path.

The verification archive includes `check_windows.ps1`, which copies the VHDX to a new file,
mounts only that copy, checks both file contents and runs chkdsk without /f. Use an elevated
Windows PowerShell session. If Windows does not recognize the disk or reports errors,
retain the output and copy; **do not initialize or format it**. Windows verification is
still pending. Keep the original VHDX and external journal together for recovery.

Reproduce native fixture preparation by compiling `tools/ntfs-eval/native_fixture.rs`
with the same pinned fs_ntfs/sha2 linkage as the evaluation runner, then supplying a
32 MiB NTFS-3G-formatted offline image. The builder creates new output files only.
`tools/ntfs-eval/test_native_boot.py` runs write/reboot checks with a built test-feature
kernel, and `--normal-kernel` checks preservation with a default kernel. Pass QEMU,
UEFI code/vars, the staged ESP and trusted NTFS-3G tool directory explicitly. The checked-in
native fault tests use `HKOS_NATIVE_FIXTURE_DIR` pointing at disposable `volume.raw` and
`journal-v2.raw` files and compile the harness with `--cfg feature=\"ntfs-write-test\"`.