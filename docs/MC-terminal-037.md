# MC terminal compatibility 037

Adds a built-in conservative xterm terminfo entry if absent in the initramfs, with source and compiled binary. Linux default environment points to the database. Implements DECCKM application cursor mode and xterm modifier encoding for arrows/Home/End in the graphical terminal. Existing desktop shortcuts retain priority. No new mouse wheel or PTY functionality. The entry advertises eight colors and omits unsupported capabilities. Rebuild with `tic -o /tmp/hkos-ti kernel/src/fs/xterm.terminfo.src` and copy `/tmp/hkos-ti/x/xterm` to `kernel/src/fs/xterm.terminfo`.

Test: install mc, launch `mc -u`, check arrows and function keys, then launch `mc` and test subshell. Rust compilation and runtime not performed here. Static checks and terminfo decoding performed.
