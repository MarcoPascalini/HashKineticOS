# Patch 045
PTY /dev/tty resolves the current session slave before console fallback; TIOCSCTTY rejects masters and foreign sessions. Console fallback remains incomplete POSIX semantics. DISPI accepts matching 64-bit PCI framebuffer BARs and filters invalid mode candidates. Existing Display Settings uses this backend. No SVGA II driver or acceleration added. Compile and runtime tests pending.
