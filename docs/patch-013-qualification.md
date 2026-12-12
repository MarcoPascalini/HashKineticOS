# G01-A core platform qualification

No fresh Windows/QEMU results. Existing implementations inspected: src/main.rs, bios/src/main.rs, kernel/src/main.rs, kernel/src/selftest.rs and shared scripts/hkos.ps1.

| Area | Evidence command |
|---|---|
| Firmware, framebuffer, separate payloads, CPU, SMP, W^X, zero reuse | test-boot.ps1; test-bios.ps1; test-matrix.ps1 |
| APIC and timer fallback | test-boot.ps1 |
| Panic and exception diagnostics | test-kernel-panic.ps1; test-kernel-fault.ps1; test-page-fault.ps1 |
| Genuine nested double fault | test-double-fault.ps1 |
| Invalid BootInfo | test-bad-boot-info.ps1 |

Run `pwsh -NoProfile -File scripts/release-gate.ps1` on Windows. The existing dashboard full qualification entry runs the same gate and retains suite logs and shared boot helper captures. Do not run concurrent builds. Use only generated image files; no physical disk writes authorized. BIOS initramfs evidence is the positive kernel VFS file count, not a separate loader marker. Existing fault tests retain their original expected markers. Full fault evidence and runtime acceptance remain pending.
