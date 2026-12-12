<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS development preview

Run `run.ps1` (needs QEMU for Windows with its bundled UEFI firmware). A window
shows the HKOS desktop; the console that launched it shows the serial log.

What you can try:
- Double-click **My Computer**, **My Documents**, **My Network** or **Recycle Bin**.
- Click **start** (or press the Windows key / Ctrl+Esc); click anywhere else to close it.
- Drag windows by the title bar; Win+Left/Right snaps, Win+Up maximises, Alt+Tab, Alt+F4, Win+D.
- In **Terminal** type `help`, then try `hello`, `threads`, `ipc`, `forktest`, `memtest`, `gctest`, `fuzz`, `crash`, `ps`, `mem`.
- Click inside the QEMU window to capture the mouse; Ctrl+Alt+G releases it.

Limitations: files live in RAM and are lost on reboot; no disk, network, sound,
USB or GPU drivers yet; it is not an installer and runs no Windows, Linux or
macOS applications. Verify `SHA256SUMS.txt` before running.

## User checklist (please report results)
1. `.\scripts\doctor.ps1` passes.
2. `.\scripts\test.ps1` ends with "All HKOS tests passed." (takes several minutes under TCG).
3. `.\run-hkos.ps1`: desktop appears; Start menu opens and closes on an outside click.
4. Terminal: `help`, `threads`, `forktest`, `gctest`, `crash` behave as described.
5. Note any `HKOS_*ERROR`, `HKOS_PANIC` or `HKOS_KERNEL_FAULT` lines in the serial log.
