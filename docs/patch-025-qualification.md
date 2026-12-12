# Patch 025 qualification

Build-Hkos assigns a unique kernel build ID, embedded by Cargo and printed at kernel entry. The receipt is published after successful builds and binds the kernel ELF SHA-256 to that ID. Shared boot tests reject mismatched IDs and missing IDs on desktop boots. This is build-instance provenance, not a source revision signature; -NoBuild does not detect source edits after compilation. Pre-kernel negative tests retain their existing acceptance paths.

Initial login frame is drawn before draining queued input; frame-begin and readiness markers distinguish rendering from earlier boot. System Information shows build ID and entropy restrictions. The degraded test explicitly selects qemu64 without RDRAND and exercises secure GETRANDOM refusal. Hardware-seeded test remains unchanged. No persistent password creation or recovery transition is qualified here.

Validation: source inspection and archive integrity only. Rust, PowerShell and QEMU unavailable in authoring environment. Run test-security.ps1 without -NoBuild first, then full regression suite.
