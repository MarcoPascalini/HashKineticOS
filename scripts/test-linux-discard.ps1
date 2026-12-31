$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
New-Item -ItemType Directory -Force build/discard61-esp | Out-Null
rustc --target x86_64-unknown-none -C relocation-model=static scripts/linux-discard.rs -o build/discard61-esp/discard
if ($LASTEXITCODE) {throw 'fixture build failed'}
Test-HkosBoot -Name discard61 -Profile debug -CpuModel max -Cpus 2 -MemoryMB 1536 -TimeoutSeconds 160 -Commands @('/mnt/disk0p1/discard','echo FINISHED') -Markers @('(?m)^DISCARD_OK!\s*$','(?m)^FINISHED\s*$') -FailurePattern 'HKOS_USER_FAULT|HKOS_KERNEL_FAULT|HKOS_PROCESS_EXIT [^\r\n]*code=(?!0\b)'
