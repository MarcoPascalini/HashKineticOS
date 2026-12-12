# Patch 001 — qualification register

| Ticket | Source/evidence | State | Dependency / next test |
|---|---|---|---|
| 001 | kernel/src/linux.rs, linux_net.rs, linux_proc.rs; process.rs, ipc.rs, events.rs | Source fix; unqualified | Build user/kernel/loader/BIOS; native IPC descriptor stat and readiness tests still needed |
| 002 | requirements-matrix.json, REQUIREMENTS.md, STATUS.md, scripts/source-baseline.py | Partial | Review Git baseline with owner; map remaining tickets individually |
| 003 | bios/src, kernel/src/linux.rs, user/src/bin/m102.rs, historical STATUS.md | Records reconciled; unqualified | Run test-bios.ps1 and test-m102.ps1 on Windows |

Run from project root in PowerShell:

```powershell
python scripts/source-baseline.py | Set-Content -Encoding utf8 ../HKOS-source-manifest.json
python scripts/source-baseline.py --verify ../HKOS-source-manifest.json
.\scripts\build.ps1 -Profile release
.\test-bios.ps1
.\test-m102.ps1
```

Stop on failure. No physical disk operations. Existing dashboard remains unchanged. No Git history created or overwritten. No fresh Rust or QEMU tests were run in patch environment. Historical results are not fresh passes. Native IPC stat metadata uses synthetic anonymous-object metadata; Linux ABI behavior requires guest tests.
