# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Build and boot HKOS in a QEMU window (serial log in this console).
# -Bios boots the legacy-BIOS disk image instead of UEFI.
param([int]$MemoryMB = 512, [int]$Cpus = 4, [ValidateSet('debug', 'release')][string]$Profile = 'debug', [switch]$NoBuild, [switch]$Bios)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
if (!$NoBuild) { Build-Hkos $Profile }
if ($Bios) {
    $img = New-HkosBiosImage 'hkos-bios' $Profile
    & $script:Qemu @(Get-QemuArgs '' $MemoryMB $Cpus -BiosImage $img) -serial stdio
} else {
    $esp = New-HkosEsp 'esp' $Profile
    & $script:Qemu @(Get-QemuArgs $esp $MemoryMB $Cpus) -serial stdio
}
