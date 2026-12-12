# HKOS9 MC patch 041

Linux ABI fixes: default SHELL=/bin/sh (requires installed POSIX shell); statx recognizes console paths; access recognizes existing PTY paths; statfs reports conservative RAM-backed capacity in diskless mode and EAGAIN for a busy persistent volume. Existing foreign-mount exclusions retained. RAM capacity is an estimate, not reserved space. PTY access checks report device existence, not a guarantee of successful open.

Test: install mc, run mc -u then mc; check panel free space in live mode, console metadata and PTY access. No Rust build or runtime verification performed.
