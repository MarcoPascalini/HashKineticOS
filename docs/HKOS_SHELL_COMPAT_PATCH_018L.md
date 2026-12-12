# 018L — command status and legacy utility routing

Based on 018K. Foreground POSIX lists can invoke status-aware coreutils directly with decoded arguments when no redirection is present. Native pipeline preflight missing executable returns 127; spawn failure returns 126; redirection failure returns 1. Legacy run/native and fallback execution now publish child status, 127 for ENOENT and 126 for other spawn errors. Terminal advertises posixpipetest, which includes three additional resolution checks.

Limitations: preflight resolves all stages before launching, unlike POSIX per-stage failure semantics. The legacy loader can return ENOENT for missing dependencies as well as missing executable. No PATH environment integration or general legacy dispatcher consolidation. Coreutils redirection and pipeline integration not added. Rust compiler unavailable; runtime tests not executed. The root-directory launch regression assumes root stat succeeds and spawn rejects it.
