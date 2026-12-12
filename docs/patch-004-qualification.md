# Patch 004 — M1-T1 / M1-T4

Existing dashboard retained. Added kernel version, plan-result counts distinct from implementation status, frozen elapsed time, unique run directories, empty-plan rejection, POST-only mutation endpoints, and serialized browser polling with selection checks. Existing token check retained. Added self-test assertions for GET rejection and final timestamp.

Observed: `node --check /tmp/dashboard004.js` (script extracted from dashboard HTML) passed. JSON parsing and ZIP CRC checked during packaging. PowerShell, Rust and QEMU unavailable; run `pwsh -File scripts/test-dashboard-selftest.ps1` on Windows after successful build. Browser interaction and real preview not tested. No ticket qualified. Existing roadmap does not supply a structured milestone overview; current counts include prior outcomes during reruns, not exclusively fresh results.
