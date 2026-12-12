# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Fault-injection test: kernel invalid opcode is reported with registers
param([int]$TimeoutSeconds = 60)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
Build-Hkos 'debug' 'fault-test' ''
try { Test-HkosBoot -Name 'test-kernel-fault' -Cpus 1 -TimeoutSeconds $TimeoutSeconds -AllowPanic -Markers @('HKOS_KERNEL_INVALID_OPCODE', 'vector=6') }
finally { Build-Hkos 'debug' }
