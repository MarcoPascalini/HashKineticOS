# Patch 046 qualification

Local APIC IRR/ISR inspection uses existing xAPIC/x2APIC read path with local interrupts disabled and restored. Samples are non-atomic with respect to incoming hardware messages and cover only the calling CPU. No device or interrupt controller writes. Zero counts never authorize publication or reuse.

Run existing host regressions and scripts/test.ps1 on Windows; inspect System Information on xAPIC and x2APIC guests. No Rust or QEMU execution available here. G01-B remains open.
