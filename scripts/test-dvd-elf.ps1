param([switch]$Unresolved)
$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
$name=if ($Unresolved) {'dvd-pending'} else {'dvd-elf'}
if ($Unresolved) {python scripts/stage-dvd-elf.py --unresolved} else {python scripts/stage-dvd-elf.py}
if ($LASTEXITCODE) { throw 'ELF staging failed' }
Test-HkosBoot -Name $name -Profile debug -CpuModel max -Cpus 2 -MemoryMB 3072 -TimeoutSeconds $(if ($Unresolved) {2400} else {500}) -Commands @('/mnt/disk0p1/busybox sh /mnt/disk0p1/run.sh','echo BATCH_DONE') -Markers @('(?m)^BATCH_DONE\s*$')


$log = Get-Content "build/$name.log" -Raw
$cases = @(Get-Content build/dvd-dependencies.json -Raw | ConvertFrom-Json | Where-Object { if ($Unresolved) { $_.missing.Count -gt 0 } else { $null -ne $_.missing -and $_.missing.Count -eq 0 -and $_.archive -ne 'GAMES' } })
if (!$cases.Count) { throw 'No ELF probes found' }
$results = for ($i=0; $i -lt $cases.Count; $i++) {
    if ($log -notmatch "(?m)^RESULT_$i=(\d+)\s*$") { throw "Missing result for probe $i" }
    [pscustomobject]@{package=$cases[$i].package; path=$cases[$i].path; exitCode=[int]$Matches[1]}
}
$results | ConvertTo-Json | Set-Content "build/$name-results.json" -Encoding UTF8
$results | Format-Table
if ($log -match 'HKOS_(USER_FAULT|PANIC)' -or @($results | Where-Object exitCode -ne 0).Count) { throw "ELF probes failed. See build/$name-results.json" }
