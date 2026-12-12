# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Full local test suite: host unit tests, then QEMU integration and fault tests.
param([switch]$SkipFaultTests)
. (Join-Path $PSScriptRoot 'hkos.ps1')
$root = $script:Root
& (Join-Path $root 'scripts\test-terminal-prompt.ps1')
& (Join-Path $root 'scripts\test-guest-provenance.ps1')
Invoke-Cargo (Join-Path $root 'boot-abi') @('test')
Invoke-Cargo (Join-Path $root 'gc') @('test')
Invoke-Cargo (Join-Path $root 'kernel') @('test', '--lib')
Invoke-Cargo (Join-Path $root 'tools\kernel-regressions') @('test', '--lib', '--target-dir', (Join-Path $root 'target\kernel-regressions'), '--', '--test-threads=1')
& (Join-Path $root 'scripts\test-package-transaction.ps1')
& (Join-Path $root 'scripts\test-dashboard-selftest.ps1')
Invoke-Cargo (Join-Path $root 'kernel') @('test', '--lib', '--features', 'experimental-ntfs-write')
Invoke-Cargo (Join-Path $root 'kernel') @('test', '--lib', '--features', 'ntfs-write-test')
Invoke-Cargo (Join-Path $root 'user') @('build', '--release')
Invoke-Cargo $root @('test', '--lib')
Invoke-Cargo (Join-Path $root 'bios') @('test', '--lib')
Invoke-Cargo (Join-Path $root 'tools\diskguard') @('test', '--target-dir', (Join-Path $root 'target\diskguard'))
& python (Join-Path $root 'scripts\test-screenshot.py'); if ($LASTEXITCODE -ne 0) { throw 'Screenshot checker tests failed' }
& python (Join-Path $root 'tools\ntfs-eval\test_interoperability.py'); if ($LASTEXITCODE -ne 0) { throw 'NTFS interoperability safety tests failed' }
Build-Hkos 'debug'
& (Join-Path $root 'test-boot.ps1') -NoBuild
& (Join-Path $root 'test-matrix.ps1') -NoBuild
& (Join-Path $root 'test-userspace.ps1') -NoBuild
& (Join-Path $root 'test-m102.ps1') -NoBuild
& (Join-Path $root 'test-quota.ps1') -NoBuild
& (Join-Path $root 'test-safety.ps1') -NoBuild
& (Join-Path $root 'test-safety.ps1') -NoBuild -Bios
& (Join-Path $root 'test-storage.ps1') -NoBuild
& (Join-Path $root 'test-nvme.ps1') -NoBuild
& (Join-Path $root 'test-usb.ps1') -NoBuild
& (Join-Path $root 'test-bios.ps1') -NoBuild
& (Join-Path $root 'test-network.ps1') -NoBuild
& (Join-Path $root 'test-tcp.ps1') -NoBuild
& (Join-Path $root 'test-https.ps1') -NoBuild
& (Join-Path $root 'test-security.ps1') -NoBuild
if (!$SkipFaultTests) {
    foreach ($t in 'test-double-fault', 'test-page-fault', 'test-kernel-fault', 'test-kernel-panic', 'test-bad-boot-info', 'test-fault', 'test-panic') { & (Join-Path $root "$t.ps1") }
}
if ($env:HKOS_GATE_EVIDENCE) { Remove-Item -LiteralPath (Join-Path $root 'build\package-test-result.json') -ErrorAction SilentlyContinue }
& (Join-Path $root 'scripts\package.ps1')
& (Join-Path $root 'scripts\test-package.ps1')
Write-Output 'All HKOS tests passed.'
