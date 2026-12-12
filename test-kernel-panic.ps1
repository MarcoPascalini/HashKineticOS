# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Fault-injection test: kernel panic path prints message and backtrace
param([int]$TimeoutSeconds = 60)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
Build-Hkos 'debug' 'panic-test' ''
try { Test-HkosBoot -Name 'test-kernel-panic' -Cpus 1 -TimeoutSeconds $TimeoutSeconds -AllowPanic -Markers @('HKOS_PANIC cpu=0', 'intentional kernel panic test', 'backtrace:') }
finally { Build-Hkos 'debug' }
