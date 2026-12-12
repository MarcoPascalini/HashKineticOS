# 017AV — suspension wake isolation

Ordinary wait-queue and signal wakeups no longer release native suspension checkpoint waits. Explicit policy recheck and kill paths retain wake capability. Group resume and generation changes retain their dedicated scheduler wake path. Desktop snapshot retry label is explicit.

Manual regression: run threadstoptest, stoptest, grouptest and jobtest on four CPUs; verify Hold remains parked during ordinary signals, Resume completes, and termination wakes stopped tasks. These tests have not been executed. This is not an atomic SMP barrier; personality transitions and concurrent policy changes still require review.
