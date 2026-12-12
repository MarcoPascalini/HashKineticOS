# Patch 062 qualification
Baseline: Patch 061 files byte-compared. Adds pure PBA word bounds and tail masking, seven regression assertions, descriptor UI. Existing PCI code has no trusted BAR extent/ownership registry; do not probe BAR sizes on active devices or map arbitrary MMIO. No hardware reads of PBA, writes, activation or drain proof. JSON and ZIP checked; Rust/QEMU not run.
