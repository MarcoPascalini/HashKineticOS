# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Fault-injection test: loader invalid-opcode fault marker
param([int]$TimeoutSeconds = 60)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
Build-Hkos 'debug' '' 'fault-test'
try { Test-HkosBoot -Name 'test-fault' -Cpus 1 -TimeoutSeconds $TimeoutSeconds -AllowPanic -Markers @('HKOS_BOOT_OK', 'HKOS_BREAKPOINT_RETURN_OK\r?\nF') }
finally { Build-Hkos 'debug' }
