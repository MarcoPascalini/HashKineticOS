$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
New-Item -ItemType Directory -Force build/schedattr76-esp | Out-Null
rustc --target x86_64-unknown-none -C relocation-model=static scripts/linux-sched-attr.rs -o build/schedattr76-esp/schedattr
if ($LASTEXITCODE) {throw 'fixture build failed'}
Test-HkosBoot -Name schedattr76 -Profile debug -CpuModel max -Cpus 2 -MemoryMB 1536 -TimeoutSeconds 160 -Commands @('/mnt/disk0p1/schedattr','echo FINISHED') -Markers @('(?m)^SCHEDATTR_OK\s*$','(?m)^FINISHED\s*$') -FailurePattern 'HKOS_USER_FAULT|HKOS_KERNEL_FAULT|HKOS_PROCESS_EXIT [^\r\n]*code=(?!0\b)'

