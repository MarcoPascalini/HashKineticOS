# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Fault-injection test: genuine nested double fault (unmapped stack) handled on IST1
param([int]$TimeoutSeconds = 60)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
Build-Hkos 'debug' 'double-fault-test' ''
try { Test-HkosBoot -Name 'test-double-fault' -Cpus 1 -TimeoutSeconds $TimeoutSeconds -AllowPanic -Markers @('HKOS_DOUBLE_FAULT_TEST_TRIGGER', 'HKOS_DOUBLE_FAULT_STACK_OK', 'HKOS_KERNEL_FAULT cpu=0 8') }
finally { Build-Hkos 'debug' }
