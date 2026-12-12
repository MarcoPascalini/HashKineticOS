# Boot an isolated, verified package with an embedded framebuffer and absolute pointer.
param([Parameter(Mandatory)][string]$Package,[Parameter(Mandatory)][int]$Port)
$ErrorActionPreference='Stop'
. (Join-Path (Split-Path $PSScriptRoot) 'hkos.ps1')
. (Join-Path (Split-Path $PSScriptRoot) 'preview-integrity.ps1')
Test-HkosPreviewIntegrity $Package
if (!(Test-Path -LiteralPath $script:Qemu)) { throw "QEMU missing: $script:Qemu" }
if (!(Test-Path -LiteralPath $script:Firmware)) { throw "Firmware missing: $script:Firmware" }
$esp=Join-Path $Package 'esp'
$args_=@('-machine','q35','-m','1024','-smp','4','-display','none','-monitor','none','-serial','stdio','-net','none','-device','qemu-xhci','-device','usb-tablet','-qmp',"tcp:127.0.0.1:$Port,server=on,wait=off",'-drive',"if=pflash,format=raw,readonly=on,file=$script:Firmware",'-drive',"format=raw,readonly=on,file=fat:$esp",'-no-reboot')
$accels=(& $script:Qemu -accel help 2>&1 | Out-String)
if ($accels -match '(?m)^\s*whpx\s*$') { $args_+=@('-accel','whpx') }
$args_+=@('-accel','tcg')
Write-Output 'Starting embedded QEMU preview (isolated read-only boot media).'
& $script:Qemu @args_
exit $LASTEXITCODE
