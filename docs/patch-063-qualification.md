# Patch 063 qualification
Patch 062 files byte-verified against baseline. Added four pure decoder assertions for 64-bit pairs, bridge limits, unsupported headers and absent descriptors. Repeated config reads are diagnostic, not atomic hardware proof. No sizing probes, MMIO mappings or activation. Rust and QEMU execution unavailable. Next: independently established resource extents and ownership.
