$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
python scripts/stage-dvd-scripts.py
if ($LASTEXITCODE) {throw 'Failed staging scripts'}
Test-HkosBoot -Name dvd-scripts -Profile debug -CpuModel max -Cpus 2 -MemoryMB 1536 -TimeoutSeconds 580 -Commands @('/mnt/disk0p1/busybox sh /mnt/disk0p1/run.sh','echo BATCH_DONE') -Markers @('(?m)^BATCH_DONE\s*$')
$log=Get-Content build/dvd-scripts.log -Raw
$cases=Get-Content build/dvd-scripts.json -Raw | ConvertFrom-Json
$results=for ($i=0;$i -lt $cases.Count;$i++){
 if ($log -notmatch "(?m)^RESULT_$i=(\d+)\s*$") {throw "Missing result $i"}
 [pscustomobject]@{path=$cases[$i].path;package=$cases[$i].package;exitCode=[int]$Matches[1]}
}
$results | ConvertTo-Json | Set-Content build/dvd-scripts-results.json -Encoding UTF8
if ($log -match 'HKOS_(USER_FAULT|KERNEL_FAULT|PANIC)' -or @($results | Where-Object exitCode -ne 0).Count) {throw 'Launcher failures recorded in build/dvd-scripts-results.json'}
