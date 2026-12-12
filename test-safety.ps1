# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
param([switch]$NoBuild, [switch]$Bios)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
if (!$NoBuild) { Build-Hkos 'debug' }
Test-HkosBoot -Name 'caller-safety' -Bios:$Bios -Commands @('safety', 'm104') -Markers @(
    'HKOS_CHANNEL_ROLLBACK_OK true',
    'HKOS_CALLER_PERMISSIONS_OK true',
    'HKOS_MAPPED_WRITEBACK_OK true',
    'HKOS_M104_OK permissions=true quota=true index=true fsck=true'
)