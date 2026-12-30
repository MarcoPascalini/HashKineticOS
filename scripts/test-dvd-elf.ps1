$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
python scripts/stage-dvd-elf.py
if ($LASTEXITCODE) { throw 'ELF staging failed' }
Test-HkosBoot -Name dvd-elf -Profile debug -CpuModel max -Cpus 2 -MemoryMB 1536 -TimeoutSeconds 500 -Commands @('/mnt/disk0p1/busybox sh /mnt/disk0p1/run.sh','echo BATCH_DONE') -Markers @('(?m)^BATCH_DONE\s*$')


$log = Get-Content build/dvd-elf.log -Raw
$cases = @(Get-Content build/dvd-dependencies.json -Raw | ConvertFrom-Json | Where-Object { $null -ne $_.missing -and $_.missing.Count -eq 0 -and $_.archive -ne 'GAMES' })
if (!$cases.Count) { throw 'No ELF probes found' }
$results = for ($i=0; $i -lt $cases.Count; $i++) {
    if ($log -notmatch "(?m)^RESULT_$i=(\d+)\s*$") { throw "Missing result for probe $i" }
    [pscustomobject]@{package=$cases[$i].package; path=$cases[$i].path; exitCode=[int]$Matches[1]}
}
$results | ConvertTo-Json | Set-Content build/dvd-elf-results.json -Encoding UTF8
$results | Format-Table
if ($log -match 'HKOS_(USER_FAULT|PANIC)' -or @($results | Where-Object exitCode -ne 0).Count) { throw 'ELF probes failed. See build/dvd-elf-results.json' }
