# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Friendly launcher for the packaged HashKineticOS preview: verifies integrity, finds QEMU, boots.
param([string]$Qemu = '', [string]$Firmware = '', [int]$MemoryMB = 2048, [int]$Cpus = 4, [switch]$LegacyBios, [switch]$SkipVerify,
      [ValidateSet('auto','hardware','software')][string]$Acceleration = 'auto')
$ErrorActionPreference = 'Stop'
function Fail([string]$msg) { Write-Host ""; Write-Host "HKOS preview could not start: $msg" -ForegroundColor Red; Write-Host "See TROUBLESHOOTING.md in this folder."; exit 1 }
$here = $PSScriptRoot
if (!$SkipVerify) {
    try { . (Join-Path $here 'preview-integrity.ps1'); Test-HkosPreviewIntegrity $here } catch { Fail $_.Exception.Message }
    Write-Host 'Integrity check passed.' -ForegroundColor Green
}
$qemuCandidates = @($Qemu, $env:HKOS_QEMU, 'C:\Program Files\qemu\qemu-system-x86_64.exe', 'C:\Program Files (x86)\qemu\qemu-system-x86_64.exe') | Where-Object { $_ }
$Qemu = $qemuCandidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
if (!$Qemu) { $cmd = Get-Command qemu-system-x86_64 -ErrorAction SilentlyContinue; if ($cmd) { $Qemu = $cmd.Source } }
if (!$Qemu) { Fail 'QEMU for Windows was not found. Install it from https://qemu.weilnetz.de/w64/ or pass -Qemu <path>.' }
$args_ = @('-machine', 'q35', '-m', "$MemoryMB", '-smp', "$Cpus", '-serial', 'stdio', '-nic', 'user,model=virtio-net-pci', '-device', 'virtio-rng-pci', '-device', 'virtio-gpu-pci', '-device', 'intel-hda', '-device', 'hda-duplex', '-name', 'HashKineticOS preview (virtual machine)')
$iso = Get-ChildItem -LiteralPath $here -Filter 'HashKineticOS-*-live.iso' -File | Select-Object -First 1
if ($iso) { $args_ += @('-cdrom', $iso.FullName) }
$accelerators = (& $Qemu -accel help 2>&1 | Out-String)
if ($Acceleration -eq 'hardware' -and $accelerators -notmatch '(?m)^\s*whpx\s*$') { Fail 'This QEMU build does not provide Windows hardware acceleration.' }
if ($Acceleration -ne 'software' -and $accelerators -match '(?m)^\s*whpx\s*$') {
    $args_ += @('-accel', 'whpx')
    if ($Acceleration -eq 'auto') { $args_ += @('-accel', 'tcg') }
    Write-Host $(if ($Acceleration -eq 'auto') { 'Trying Windows CPU acceleration; QEMU can fall back to software.' } else { 'Using Windows CPU acceleration.' })
} else {
    $args_ += @('-accel', 'tcg')
    Write-Host 'Using software CPU emulation.'
}
if ($LegacyBios) {
    $args_ += @('-drive', "format=raw,file=$(Join-Path $here 'hkos-bios.img'),snapshot=on")
} else {
    $fwCandidates = @($Firmware, $env:HKOS_FIRMWARE, (Join-Path (Split-Path $Qemu) 'share\edk2-x86_64-code.fd')) | Where-Object { $_ }
    $Firmware = $fwCandidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    if (!$Firmware) { Fail 'UEFI firmware (edk2-x86_64-code.fd) not found next to QEMU. Pass -Firmware <path> or use -LegacyBios.' }
    $args_ += @('-drive', "if=pflash,format=raw,readonly=on,file=$Firmware", '-drive', "format=raw,readonly=on,file=fat:$(Join-Path $here 'esp')")
}
Write-Host "Starting HashKineticOS in QEMU ($Qemu). Close the window to stop."
& $Qemu @args_
if ($LASTEXITCODE -ne 0) { Fail "QEMU exited with code $LASTEXITCODE." }
