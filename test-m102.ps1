# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# M1-02 extras: AVX/XSAVE state per thread (needs a CPU model with AVX) and NUMA topology from SRAT.
param([int]$TimeoutSeconds = 240, [switch]$NoBuild)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
if (!$NoBuild) { Build-Hkos 'debug' }
$numa = @('-object', 'memory-backend-ram,id=m0,size=256M', '-object', 'memory-backend-ram,id=m1,size=256M',
          '-numa', 'node,nodeid=0,cpus=0-1,memdev=m0', '-numa', 'node,nodeid=1,cpus=2-3,memdev=m1')
Test-HkosBoot -Name 'm102-avx-numa' -CpuModel 'max' -Cpus 4 -MemoryMB 512 -ExtraArgs $numa -TimeoutSeconds $TimeoutSeconds -Commands @('m102') `
    -Markers @('HKOS_FPU mode=xsave xcr0=0x[0-9a-f]*[67ef] ', 'HKOS_NUMA nodes=2 cpu_nodes=0,0,1,1', 'HKOS_M102_OK fpu=0 avx=ok tls=0 caught=true queued=true pi=true term=true ownerdied=true floor=true', 'HKOS_NUMA_ALLOC_OK nodes=2')
