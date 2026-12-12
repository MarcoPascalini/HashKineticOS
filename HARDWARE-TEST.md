<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# Real-hardware boot checklist (M1-01)

Nothing here has been run on a physical PC yet. Use a spare USB stick: writing it erases the stick.

## Make the stick
- **UEFI PCs (recommended):** write `dist\preview-<version>\hkos-live-usb.img` (GPT + FAT32 ESP) to a spare USB stick in **DD image mode** (Rufus, balenaEtcher, or `dd`), or format a stick FAT32 and copy `dist\preview-<version>\esp\*` to its root (`EFI\BOOT\BOOTX64.EFI`, `HKOSKERNEL`, `INITRAMFS`). Secure Boot must be off for now.
- **Legacy BIOS / CSM PCs:** write `dist\preview-<version>\hkos-bios.img` to the whole stick with Rufus ("DD image" mode) or `dd`. The stick then also boots on BIOS-only machines.

## Boot and recovery checklist
1. **Verify package integrity before booting:** run `preview-integrity.ps1` (or `Start-HKOS.cmd` for QEMU preview) to verify `SHA256SUMS.txt`; re-download if any hash mismatches.
2. **Non-destructive live trial:** boot from the live USB via the firmware boot menu. USB sticks join the block layer only after persistence selection, and non-blank internal disks are treated as foreign (read-only, never auto-formatted).
3. **If boot stalls or shows a black screen:** wait 10 s, verify Secure Boot is disabled, try UEFI vs Legacy BIOS/CSM mode, and collect `BUILD-INFO.txt`, the COM serial log (if available), or a photo of the screen / boot-log window.
4. **If an in-OS install is interrupted:** reboot from the live USB stick. GPT updates are published backup-first, primary-header-last, and LBA-33 intent markers only allow resume when non-target regions remain zeroed; never force-format a disk with existing partitions.
5. **If foreign filesystem data needs offline recovery:** use `tools/diskguard` on an offline regular image copy only; never write to foreign filesystems in-place from unqualified paths.

## What to record per machine
1. Make/model, CPU, RAM, firmware mode (UEFI or BIOS/CSM), disk type (SATA/NVMe/USB).
2. Does the desktop appear? Do the keyboard and mouse work (PS/2 or USB)?
3. Serial log if the machine has a COM port; otherwise a phone photo of the screen on failure.
4. In the terminal: `devices`, `security`, `ifconfig` output.

## Data safety
HKOS only formats a disk that is completely blank. Disks with Windows or Linux partitions are
reported as foreign and left untouched; still, test first on machines with nothing important on them.

## Release4 qualification matrix

| Platform | Current evidence |
|---|---|
| Windows QEMU UEFI | Observed pass (`test-boot.ps1`, `test-matrix.ps1` 4/4 UEFI cases, QEMU 11.1.0 TCG) |
| Windows QEMU BIOS | Observed pass (`test-bios.ps1`, `test-matrix.ps1` 8/8 BIOS q35/pc cases, QEMU 11.1.0 TCG) |
| QEMU SATA/NVMe/USB | Observed pass (`test-storage.ps1`, `test-nvme.ps1`, `test-usb.ps1`) |
| Physical Intel/AMD PCs | Not qualified; explicit approval and backup required |
| ARM64 / Apple silicon | Not qualified |

## BOOT-01 virtual matrix
Run `pwsh -File test-matrix.ps1` on Windows. UEFI q35, BIOS q35 and BIOS pc each use 1/2/4/8 CPUs at 256/512/512/2048 MiB respectively. Observed pass (12/12 cases on QEMU 11.1.0 TCG); virtual results never qualify physical USB or bare-metal hardware. No physical media writes are part of this test.

## Architecture and platform bring-up policy
ARM64 and Apple silicon bring-up are **separately tested ports** (requiring their own target triple, firmware/DT/ACPI/boot ABI, and platform drivers), never an x86-64 configuration setting or fallback.
