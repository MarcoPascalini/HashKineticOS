# Patch 064 qualification
Patch 063 files byte-verified before editing. Added pure arithmetic preflight and regression assertions; UI explicitly reports missing trusted extent provider. No hardware writes or mappings. Cross-device ownership and firmware/allocator extent discovery remain outstanding. Run scripts/test.ps1 on Windows; Rust and QEMU unavailable here.
