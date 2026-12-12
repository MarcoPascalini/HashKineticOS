# Patch 050 qualification

Diagnostic membership snapshot only. UI compares captured membership with online masks before and after collection. Generation zero invalidates transition. This is not a hotplug synchronization barrier; transient changes may escape detection. BSP timer remains the deadline source. No hardware writes or vector reuse enabled.

Required Windows tests: scripts/test.ps1; inspect System Information on 1, 2 and 4 CPU guests; confirm no false completion when an online CPU lacks acknowledgment. Rust and QEMU unavailable locally.
