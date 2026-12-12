# 017AE — Native first-entry suspension checkpoint

The user-thread assembly trampoline now invokes the shared native suspension checkpoint before its initial trap return. Normal trap returns also recheck after possible scheduling. Existing kill checks and generation acknowledgements are reused. The stoptest late member now exits immediately if allowed to execute, rather than sleeping before exit. Terminal discovery identifies the first-entry regression.

This is not an atomic SMP suspension barrier: a policy transition can still race the final return. No multithreaded certification, dedicated graphical job manager or background-read suspension is included. Compilation and VM testing are required.
