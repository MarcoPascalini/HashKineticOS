# 017AX — graphical suspension progress

Jobs rows render a bounded progress bar from the same timed snapshot as the textual state. Active, zero-task and failed snapshots have no bar. Delayed requests use orange, pending amber, fully sampled parked blue. No ABI changes.

Manual test: run threadstoptest and inspect Jobs during Hold/Resume; verify bar clears on Resume, counts agree with label, and failed snapshots show no stale bar. This is observational, not an atomic SMP barrier. Compilation and VM tests not performed.
