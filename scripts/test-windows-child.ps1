param([string]$Profile='debug')
. (Join-Path $PSScriptRoot 'hkos.ps1')
$esp=Join-Path $script:Root 'build/launch-probe-esp'
New-Item -ItemType Directory -Force $esp | Out-Null
& rustc --edition 2021 -C panic=abort -C opt-level=s -C link-arg=/ENTRY:mainCRTStartup -C link-arg=/SUBSYSTEM:CONSOLE (Join-Path $script:Root 'tools/windows_child_probe.rs') -o (Join-Path $esp 'child.exe')
if ($LASTEXITCODE) {throw 'Failed to build child process test'}
Test-HkosBoot -Name launch-probe -Profile $Profile -CpuModel max -Cpus 2 -MemoryMB 1536 -TimeoutSeconds 100 -Commands @('cp /mnt/disk0p1/child.exe /tmp/child.exe','chmod 755 /tmp/child.exe','/tmp/child.exe','echo LAUNCH_DONE') -Markers @('(?m)^LAUNCH_DONE','name=child\.exe code=42\s','name=child\.exe code=0\s')
