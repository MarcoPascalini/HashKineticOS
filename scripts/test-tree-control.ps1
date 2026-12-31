$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
New-Item -ItemType Directory -Force build/tree68-esp | Out-Null
rustc -C panic=abort -O -C link-arg=/entry:start -C link-arg=/subsystem:console scripts/tree-control.rs -o build/tree68-esp/tree68.exe
if ($LASTEXITCODE) {throw 'fixture build failed'}
Test-HkosBoot -Name tree68 -Profile debug -CpuModel max -Cpus 2 -MemoryMB 1536 -TimeoutSeconds 200 -Commands @('hk portable /mnt/disk0p1/tree68.exe','tree68','echo TREE_DONE') -Markers @('HKOS_PROCESS_EXIT .*name=tree68\.exe code=0\b','(?m)^TREE_DONE\s*$') -FailurePattern 'HKOS_USER_FAULT|HKOS_KERNEL_FAULT|HKOS_WIN_UNIMPLEMENTED|HKOS_PROCESS_EXIT [^\r\n]*code=(?!0\b)'

