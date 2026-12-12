# 017AK — Native console read checkpoint

Native console reads now invoke the existing scheduler suspension checkpoint before every ownership/dequeue attempt, outside console locks. A pending read can park without waiting for input; on resume it rechecks the lease. Background reads still return EACCES, including if ownership was lost while parked. No automatic SIGTTIN or foreground waiting is implemented. A stop racing the checkpoint and dequeue remains possible; this is not an atomic SMP barrier. Existing console polling remains. Terminal status identifies input checkpoints and exposes consoletest discovery.

Validation: static overlay and archive integrity only; no Rust compiler or VM available. Run consoletest, stoptest, threadstoptest and manually test a foreground reader held while awaiting input, then resumed with fg.
