# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Build user programs, kernel and UEFI loader (debug by default).
param([ValidateSet('debug', 'release')][string]$Profile = 'debug')
. (Join-Path $PSScriptRoot 'hkos.ps1')
Build-Hkos $Profile
Write-Output "Built HKOS ($Profile)."
