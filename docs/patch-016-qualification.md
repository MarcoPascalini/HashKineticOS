# Patch 016 — G01-B fixed-event decoding

Extends the existing fixed-event layout with a pure decoder for enabled fixed power/sleep button status and a bounded write-one-to-clear mask. The decoder does not perform I/O. System Information explicitly reports inactive delivery. No SCI routing, register writes, AML execution or power actions are enabled. Per-bank invocation and hardware validation remain required before connecting the decoder to an interrupt handler.

Tests added in `kernel/src/pure/power_thermal.rs`: enabled/disabled events, unrelated bits, control-method buttons, reduced hardware and absent registers. Not executed: Rust and QEMU unavailable. Run the existing host regression and boot suite on Windows before enabling hardware delivery. Ticket 016 remains open.
