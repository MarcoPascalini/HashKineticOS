# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Fault-injection test: loader panic marker
param([int]$TimeoutSeconds = 60)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
Build-Hkos 'debug' '' 'panic-test'
try { Test-HkosBoot -Name 'test-panic' -Cpus 1 -TimeoutSeconds $TimeoutSeconds -AllowPanic -Markers @('HKOS_PANIC') }
finally { Build-Hkos 'debug' }
