# Patch 032
Namespace traversal and dynamic ADR use the uploaded stable-aml 0.0.3 public APIs. Root HID recognition supports PNP0A03/08 string and EISA integer. Segment and base bus zero only; unsupported PCI accesses refused. Present invalid local PRT stops fallback. IOAPIC coverage required. First supported root only; no downstream activation. Rust and runtime tests not executed.
