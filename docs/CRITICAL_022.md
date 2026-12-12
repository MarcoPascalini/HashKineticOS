# Patch 022 — terminal output separation

Kernel kprint/kprintln route to UART and existing bounded boot/runtime log only. Application output and input echo retain console::user_write. Existing Boot Log launcher opens System Logs, with existing report export. No prefix filtering. UART still combines application and kernel output. Raw fault output remains UART only.

Runtime acceptance: type a partial command while desktop autosaves; prompt must remain intact. Run hk update; application output must remain visible. Open Boot Log to inspect retained diagnostics. Verify host serial still receives HKOS markers. Rust build and VM testing pending.
