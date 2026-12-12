# Stage 102
Kernel-owned per-task TEB lookup, FS restoration on compatibility trap return, FS base mutation rejection, dynamic TLS cleanup on thread exit. PEB fixture deliberately clears FS before a syscall. No additional thread creation or full NT layout. Kernel build and guest execution unverified.
