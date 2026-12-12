# Patch 041 — MSI registry

Baseline: Release4 + cumulative 039 + incremental 040. Existing HAL signatures preserved. No callers of allocation/registration outside HAL found. Reservation is boot-lifetime and not a device-bound authorization token; device ownership, quiescence, interrupt drain, BAR mapping and activation remain pending. No hardware writes added. Test: `pwsh -File scripts/test.ps1`; pure vector test covers all 127 vectors, syscall exclusion, unreserved/duplicate registration and exhaustion. Rust, PowerShell and QEMU unavailable; tests not executed.
