<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HKOS installer (M1-A4) — first stage

Status: installer core + disposable-image front end. **Not yet** an in-OS graphical installer and **not yet** allowed on real drives.

## What exists
- `kernel/src/pure/installer.rs` (no_std, host-tested): device identity, suggested layout, advanced edits (resize), validation, human summary, device-bound confirmation phrase, GPT writer, old-or-new table resolution.
- `tools/hkinstall` (host): `plan`, `install`, `verify` on regular image files only.

```
hkinstall plan    disk.img [--esp-mib N] [--root-mib N]
hkinstall install disk.img BOOTX64.EFI HKOSKERNEL INITRAMFS --confirm "INSTALL ON <serial> <sectors>" [--esp-mib N] [--root-mib N]
hkinstall verify  disk.img
```

## Suggested layout
- Blank disk (complete zero scan): 512 MiB EFI System Partition + rest HKOS (HKFS2), 1 MiB aligned.
- Disk with GPT: every existing partition kept unchanged (position, type, unique GUID, attributes, contents); HKOS goes into the largest free gap.
- Unrecognised/foreign whole-disk data or MBR: refused. Existing ESP sharing (dual boot): refused for now.

## Safety order
1. Validate plan; type the exact device-bound phrase (wrong phrase writes nothing).
2. Write ESP contents and format HKFS2 only inside new partitions; flush.
3. Publish GPT: backup entries, backup header, primary entries, protective MBR, primary header — flush after each.

Every interruption leaves old table or new table (unit test: every sector cut + half-sector tear). Before the primary header lands the old table is effective and `install` can simply be rerun.

## Reuse assessment
- Calamares (GPL-3, Qt/KPMcore, Linux userspace): not portable to HKOS kernel/desktop.
- `gpt` crate (MIT): std-only, no crash-ordered publication; HKOS already had a tested GPT parser.
- `fatfs` (MIT) reused through mkliveusb for the ESP.

## Open
In-OS installer UI with live trial hand-off, real block-device targets, ESP sharing with Windows/Linux, disk GUID preservation, BIOS installs, encryption, physical drives.

## In-OS installer screen
Start menu -> Install HKOS (keyboard: Up/Down, Enter, Esc, F1 help).
Welcome -> Disk (background scan; disk holding the HKOS EFI System partition is marked live and refused) -> Review (keep/FORMAT summary) -> Confirm (typed device phrase).
After a correct phrase the plan is accepted but **no disk is written** in this preview (`HKOS_INSTALLER_CONFIRMED` on serial); real-drive writes stay gated.
Disks without a GPT are offered as blank only after a full zero scan, and only up to 16 GiB for now.

## Error help (offline)
F1 on any step opens help prefilled with the current problem; you can type your own description. Built-in explanations cover confirmation, no free space, too small, unknown data/MBR, existing EFI partition, live USB, I/O errors, boot failures and invalid edits. No network or AI service is used; optional AI help is deferred until HKOS has HTTPS and user-chosen providers.
