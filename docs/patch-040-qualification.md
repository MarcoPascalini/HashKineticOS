# Patch 040 — interrupt activation safety gate

Baseline: Release4 plus cumulative Patch039. No callers of either activation function found in kernel source. Prior implementations could enable bus mastering and write unverified MSI-X MMIO; both now fail closed. The pure validator checks table and PBA bounds, alignment, vector count and same-BAR overlap using independently supplied BAR lengths. No live BAR sizing or MMIO access is added. UI reports activation blocked. This is a safety gate, not completed MSI support. Run scripts/test.ps1; Rust and QEMU unavailable here. G01-B remains open.
