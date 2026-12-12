# Patch 010 — read-only administration subsets
Cumulative over Patch 009. New shell_admin module uses existing sysinfo, drives and getuid runtime calls. No fabricated hardware data. Commands: adminhelp, lscpu, lsblk, id [-u], vmstat [-s], Get-Uptime, Get-CimInstance with three named classes. Output is native HKOS text, not full Linux or CIM semantics. Unknown switches return 2; drive syscall failures return 1. Integrated into dispatch, which, completion, help and desktop terminal header.
## Manual VM checks (not executed)
Run adminhelp, lscpu, lsblk, id -u, vmstat -s, Get-Uptime twice, Get-CimInstance Win32_LogicalDisk, and compare with sysinfo, drives and whoami. Run lscpu --invalid then pipestatus (expect 2). Verify which lscpu and tab completion. Existing commands must remain functional.
## Outstanding
USB inventory, group/session metadata, kernel log, sysctl, service and driver lifecycle, mount mutations, full output formats and PowerShell objects. No compiler or VM verification performed.
