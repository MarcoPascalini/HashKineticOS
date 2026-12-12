# 017AH — event-driven native suspension

Cumulative overlay based on 017AG, retaining the 017AF format macro fix.
Native checkpoint publishes an indefinite scheduler block then rechecks stop epoch and kill state before scheduling. Resume, replacement stop generation, interrupt and group teardown wake checkpoint waiters. Wake selection and ready queue publication occur under the scheduler lock. No new ABI. Terminal foreground caption identifies event-driven Hold.

This is not an atomic SMP user-return barrier. Threads blocked in unrelated syscalls may not reach a checkpoint promptly. No Rust build or VM test was run. Existing stoptest and threadstoptest should be run, including repeated hold/resume/terminate operations on four CPUs. Static overlay checks only.
