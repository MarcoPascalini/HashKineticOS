# Patch 017N

Cumulative 017M overlay. Adds owner-scoped syscall 87 for group members with registered threads, 64 groups per owner and 1024 globally, fail-closed admission, gate closure on release and owner exit, strict signal argument validation, and grouptest assertions for observed descendants and zero active members. Registry locks are dropped before acquiring existing gates. Limits return EPERM through thread admission. Owner exit does not kill existing threads; zero active members is not proof of descriptor or scheduler reaping. No Rust compilation or VM testing performed.
