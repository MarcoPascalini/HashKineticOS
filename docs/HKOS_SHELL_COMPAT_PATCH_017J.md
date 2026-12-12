# 017J — Group publication and failure recovery

Group metadata is initialized before publication in PROCS for explicitly grouped native children. Existing registration callers retain their interface. Wait failures now initiate group cancellation instead of leaving remaining children running indefinitely with timeout disabled. Cancellation performs five additional bounded group signal sweeps, including when direct children have exited. Terminal toolbar identifies group Stop.

Not a persistent registry or atomic shutdown barrier: group membership still resides in process records, descendant registration and thread startup can race with signaling, and independent consoles remain pending. No new syscalls. Rust and guest tests not run.

Regression: build kernel and userspace; run shellselftest, pipelifetest, nativepipe pipeproduce 1048576 | pipeverify 1048576; test Stop on a long-running pipeline and inspect ps for descendants.
