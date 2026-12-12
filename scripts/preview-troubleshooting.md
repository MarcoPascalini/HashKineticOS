<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# Troubleshooting the HKOS preview

| What you see | What to do |
|---|---|
| "integrity check failed" or "file missing" | Download the preview again; do not edit files in the folder. |
| "QEMU for Windows was not found" | Install QEMU, or run `run.ps1 -Qemu "D:\path\qemu-system-x86_64.exe"`. |
| "UEFI firmware not found" | Pass `-Firmware <path to edk2-x86_64-code.fd>` or start with `-LegacyBios`. |
| Window opens but stays black | Wait 10 s; then try `-LegacyBios` and send the console log. |
| Script blocked by execution policy | Use `Start-HKOS.cmd`, which runs the launcher with a one-time bypass. |
| Very slow | Give more resources: `-MemoryMB 2048 -Cpus 4`. Enable virtualization in firmware settings. |
| Mouse stuck in the window | Press Ctrl+Alt+G. |
| PC ignores the USB stick | Turn Secure Boot off, choose the UEFI entry for the stick, and rewrite it in DD mode. |
| USB tablet / touchscreen pointer does nothing | Only USB keyboards and relative mice are supported so far; use a normal mouse. |

When reporting a problem include `BUILD-INFO.txt` and the console log.
