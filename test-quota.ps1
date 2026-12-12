# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Real userspace truncation/overwrite accounting through VFS syscalls.
param([switch]$NoBuild)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
if (!$NoBuild) { Build-Hkos 'debug' }
Test-HkosBoot -Name 'quota-shrink' -Commands @('m104') -Markers @(
    'HKOS_QUOTA_SHRINK_REGRESSION_OK true',
    'HKOS_M104_OK permissions=true quota=true index=true fsck=true'
)