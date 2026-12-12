# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Fault-injection test: kernel rejects missing/invalid boot information
param([int]$TimeoutSeconds = 60)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
Build-Hkos 'debug' 'bad-boot-info-test' ''
try { Test-HkosBoot -Name 'test-bad-boot-info' -Cpus 1 -TimeoutSeconds $TimeoutSeconds  -Markers @('HKOS_BOOT_INFO_INVALID') }
finally { Build-Hkos 'debug' }
