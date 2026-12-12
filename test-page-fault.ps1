# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Fault-injection test: kernel page fault reports address and error code
param([int]$TimeoutSeconds = 60)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
Build-Hkos 'debug' 'page-fault-test' ''
try { Test-HkosBoot -Name 'test-page-fault' -Cpus 1 -TimeoutSeconds $TimeoutSeconds -AllowPanic -Markers @('HKOS_PAGE_FAULT_ADDRESS=70368744177664 ERROR=0', 'HKOS_KERNEL_FAULT cpu=0 14') }
finally { Build-Hkos 'debug' }
