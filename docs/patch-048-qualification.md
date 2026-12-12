# Patch 048 qualification

BSP advances a common generation every 20 local ticks. Each CPU samples once per observed generation, publishing counts and generation in one atomic word. Missing acknowledgments remain unknown; UI rejects a collection spanning a generation change. No new IPI or blocking wait. Acknowledgments are not simultaneous, do not prove stable CPU membership, and cannot prove device quiescence or detect a stopped BSP. MSI activation and reuse remain disabled.

Windows acceptance: run scripts/test.ps1, then inspect System Information in 1- and 4-CPU QEMU boots; verify generations advance and acknowledgments converge during normal operation. Missing or superseded generations must not authorize activation. Rust and QEMU unavailable here; no runtime qualification claimed.
