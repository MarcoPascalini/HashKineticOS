# 017AW — suspension delay diagnostics

Record the monotonic start time of each stop generation and expose elapsed time with the existing validated snapshot internally. Preserve the packed syscall ABI. Both Task Manager views label incomplete stops after five seconds as Hold delayed; this is advisory and does not resume or kill tasks. Reject a snapshot if its registry identity has been replaced. This remains an optimistic snapshot, not an atomic SMP barrier.

Manual regression: run threadstoptest, stoptest and jobtest; hold a native job and check Holding/Parked, then resume and hold again. A deliberately delayed checkpoint should show Hold delayed after five seconds; a new stop generation resets the timer. Verify resume and terminate remain available. No runtime tests executed in this environment.
