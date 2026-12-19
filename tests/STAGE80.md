# Stage 80 — bounded recovery and resource protection
- Native copy reads and writes retry only EINTR/EAGAIN, at most three times with 10/20/30 ms delay; no blind retry of permanent errors or ambiguous I/O failures. Yield after each copy chunk and recursive traversal entry.
- VFS write and truncate reserve capacity fallibly before quota accounting or file mutation. Allocation failure maps to existing quota/storage error. This does not cover every allocation in the kernel.
- Socket write-all rejects zero progress and invalid returned counts.
- Windows CopyFile maps read failures to Win32 failure and checks complete writes. Existing overwrite semantics still risk partial destinations.
- Mixed suite runs all twelve cases even when one fails and reports aggregate failure. Existing per-pair timeout retained.
- Entropy recovery globally throttled to once per second; security state is never promoted without hardware entropy. No new entropy device implemented.
- No Rust compiler available; guest and kernel behavior unverified. Explorer remains synchronous; no complete CLR, GUI or foreign driver runtime added. Partial copies may remain. Do not retry destructive operations automatically.
