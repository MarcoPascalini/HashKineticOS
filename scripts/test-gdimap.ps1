$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
New-Item -ItemType Directory -Force build/gdimap-esp | Out-Null
rustc -C panic=abort -O -C link-arg=/entry:start -C link-arg=/subsystem:console scripts/gdimap.rs -o build/gdimap-esp/gdimap.exe
if ($LASTEXITCODE) {throw 'fixture build failed'}
Test-HkosBoot -Name gdimap -Profile debug -CpuModel max -Cpus 2 -MemoryMB 1536 -TimeoutSeconds 200 -Commands @('hk portable /mnt/disk0p1/gdimap.exe','gdimap','echo MAP_DONE') -Markers @('HKOS_PROCESS_EXIT .*name=gdimap\.exe code=0\b','(?m)^MAP_DONE\s*$') -FailurePattern 'HKOS_USER_FAULT|HKOS_KERNEL_FAULT|HKOS_WIN_UNIMPLEMENTED|HKOS_PROCESS_EXIT [^\r\n]*code=(?!0\b)'
