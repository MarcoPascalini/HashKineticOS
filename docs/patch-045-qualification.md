# Patch 045 — unpublished MSI cancellation

Baseline: Patch 044. Existing driver/HAL retirement calls already serialize through the IRQ-safe registry. Cancellation now accepts registered but unpublished idle slots, clears the handler and permanently retires the vector. Wrong owner, published, busy and retired slots are rejected. This relies on the existing hardware activation prohibition; future publication must preserve that invariant. No device registers are written.

Regression: updated owner and preparation tests; added synthetic published/busy rejection and no-reuse test. Not executed: Rust toolchain and QEMU unavailable. JSON parsed and ZIP CRC checked. Run `pwsh -File scripts/test.ps1` on Windows. G01-B remains open.
