# Patch 11 — bounded HKFS2 block I/O

Shared checked block-to-sector translation for primary writable and secondary read-only adapters. Validate entire filesystem block range against current device capacity under the device lock before I/O; reject overflow, out-of-range blocks and truncated devices. Primary flush also checks capacity. Added boundary regression test. Secondary write and flush remain refused; no writable mount or exclusive ownership added. No UI change because access modes are unchanged. Rust compilation and runtime tests not performed.
