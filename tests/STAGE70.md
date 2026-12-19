Stage 70: cross-ABI clock correctness
- Linux clock IDs interpreted as signed 32-bit values; monotonic clocks use existing nanosecond source; thread CPU clock uses current thread scheduler ticks rather than process aggregate. Resolution reflects source granularity (not a guarantee of accuracy). Raw/boottime remain approximations; realtime remains millisecond RTC-derived.
- Windows QPC/QPF output copy failures return BOOL failure and error 87 rather than kernel error.
- Extended existing TLS/robust mixed fixtures with clock checks. All fixtures compiled; Linux robust fixture passed on host. No Rust compiler or HKOS guest validation. Thread CPU query currently uses scheduler snapshot, not optimized.
- Preserve source-only cumulative overlay. DLL initialization and static TLS remain unsupported.
