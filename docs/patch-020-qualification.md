# Patch 020: host regression harness synchronization

Addresses user-reported E0433, E0425, E0609 and private Process construction errors. Uses real events module with mock scheduler; blocking waits and guest execution are not qualified. Native stop accounting explicitly fails if invoked. Memory fixture models 256 MiB (64 MiB logical quota, 128 MiB VFS reserve); allocation counts are approximate for higher-order pages. Authorization fixture uses register/discard_unstarted. No production changes. Rust toolchain unavailable; compile and test results pending.
