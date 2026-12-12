# Patch 047 qualification

Samples every tenth local timer tick, no IPI or waiting. Counts exclude vector 0x80. Atomic publication avoids torn counts. Local tick age cannot detect a stopped CPU; concurrent sampling may appear unavailable. Not a synchronized snapshot or drain proof. Verify 1/4 CPU QEMU System Information and timer regression, then physical xAPIC/x2APIC. No Rust/QEMU execution in sandbox.
