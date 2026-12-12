# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# M1-07 (first slice): crypto known-answer self-test, CSPRNG seeding and the
# degraded-entropy path, ASLR, audit log.
param([int]$TimeoutSeconds = 120, [switch]$NoBuild)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
if (!$NoBuild) { Build-Hkos 'debug' }
# CPU with RDRAND/RDSEED: hardware-seeded.
Test-HkosBoot -Name 'security-hw' -CpuModel 'max' -TimeoutSeconds $TimeoutSeconds -Commands @('security', 'random 32', 'aslr', 'aslr', 'audit') `
    -Markers @('HKOS_CRYPTO_SELFTEST_OK provider=v1', 'HKOS_ENTROPY_OK', 'random: hardware-seeded', '(?m)^[0-9a-f]{64}\r?$', 'aslr stack=0x[0-9a-f]+', 'exec pid=\d+ parent=\d+ path=/bin/aslr')
$log = Get-Content -Raw (Join-Path $script:Root 'build\security-hw.log')
$runs = [regex]::Matches($log, 'aslr stack=(0x[0-9a-f]+) mmap=(0x[0-9a-f]+)')
if ($runs.Count -lt 2) { throw 'ASLR program did not run twice' }
if ($runs[0].Groups[1].Value -eq $runs[1].Groups[1].Value -and $runs[0].Groups[2].Value -eq $runs[1].Groups[2].Value) { throw 'ASLR: two runs got identical layouts' }
Write-Host "PASS: aslr layouts differ ($($runs[0].Groups[1].Value) vs $($runs[1].Groups[1].Value))"
# Default QEMU CPU has no RDRAND: must report degraded entropy instead of claiming hardware seeding.
Test-HkosBoot -Name 'security-degraded' -TimeoutSeconds $TimeoutSeconds -CpuModel 'qemu64,-rdrand' -Commands @('security', 'random 32') -Markers @('HKOS_ENTROPY_DEGRADED', 'random: DEGRADED', '(?m)^random: try again\r?$')
$degraded = Get-Content -Raw (Join-Path $script:Root 'build\security-degraded.log')
if ($degraded -match '(?m)^[0-9a-f]{64}\r?$' -or $degraded -match 'HKOS_ENTROPY_RECOVERED|HKOS_ENTROPY_OK') { throw 'Degraded fixture unexpectedly supplied trusted randomness' }
