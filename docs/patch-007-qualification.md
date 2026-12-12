# Patch 007 — M1-T4

Source changes only. Run dashboard selftest on Windows, then verify missing dependency retry, cancellation, timeout, startup failure and log retention. Confirm no orphan QEMU processes. Security protection must remain enabled. Existing test plan uses disposable image descriptions; custom plans remain trusted executable input, not a sandbox. Process-tree termination is best effort; parent exit does not prove all descendants exited. No runtime qualification claimed.
