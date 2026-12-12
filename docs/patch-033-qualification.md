# Patch 033 — MCFG validation
Checks allocation shape, checksum, alignment, overflow and logical/physical overlap. ECAM address calculation is pure; no MMIO activation or driver ABI changes. UI lists validated allocations. Three Rust fixtures added, not executed (toolchain unavailable). Multiple root routing and ECAM mapping remain pending.
