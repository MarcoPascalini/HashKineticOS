# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Full local test suite: host unit tests, then QEMU integration and fault tests.
param([switch]$SkipFaultTests)
. (Join-Path $PSScriptRoot 'hkos.ps1')
$root = $script:Root
$script:Steps = New-Object System.Collections.Generic.List[object]

function Invoke-TestStep([string]$Name, [scriptblock]$Action) {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    try {
        & $Action
        $sw.Stop()
        $script:Steps.Add([ordered]@{ name = $Name; status = 'passed'; duration_ms = [int64]$sw.ElapsedMilliseconds })
    } catch {
        $sw.Stop()
        $script:Steps.Add([ordered]@{ name = $Name; status = 'failed'; duration_ms = [int64]$sw.ElapsedMilliseconds; error = $_.Exception.Message })
        throw
    }
}

try {
    Invoke-TestStep 'test-terminal-prompt' { & (Join-Path $root 'scripts\test-terminal-prompt.ps1') }
    Invoke-TestStep 'test-guest-provenance' { & (Join-Path $root 'scripts\test-guest-provenance.ps1') }
    Invoke-TestStep 'cargo-test-boot-abi' { Invoke-Cargo (Join-Path $root 'boot-abi') @('test') }
    Invoke-TestStep 'cargo-test-gc' { Invoke-Cargo (Join-Path $root 'gc') @('test') }
    Invoke-TestStep 'cargo-test-kernel' { Invoke-Cargo (Join-Path $root 'kernel') @('test', '--lib') }
    Invoke-TestStep 'cargo-test-kernel-regressions' { Invoke-Cargo (Join-Path $root 'tools\kernel-regressions') @('test', '--lib', '--target-dir', (Join-Path $root 'target\kernel-regressions'), '--', '--test-threads=1') }
    Invoke-TestStep 'test-package-transaction' { & (Join-Path $root 'scripts\test-package-transaction.ps1') }
    Invoke-TestStep 'test-dashboard-selftest' { & (Join-Path $root 'scripts\test-dashboard-selftest.ps1') }
    Invoke-TestStep 'cargo-test-kernel-experimental-ntfs-write' { Invoke-Cargo (Join-Path $root 'kernel') @('test', '--lib', '--features', 'experimental-ntfs-write') }
    Invoke-TestStep 'cargo-test-kernel-ntfs-write-test' { Invoke-Cargo (Join-Path $root 'kernel') @('test', '--lib', '--features', 'ntfs-write-test') }
    Invoke-TestStep 'cargo-build-user-release' { Invoke-Cargo (Join-Path $root 'user') @('build', '--release') }
    Invoke-TestStep 'cargo-test-loader' { Invoke-Cargo $root @('test', '--lib') }
    Invoke-TestStep 'cargo-test-bios' { Invoke-Cargo (Join-Path $root 'bios') @('test', '--lib') }
    Invoke-TestStep 'cargo-test-diskguard' { Invoke-Cargo (Join-Path $root 'tools\diskguard') @('test', '--target-dir', (Join-Path $root 'target\diskguard')) }
    Invoke-TestStep 'test-screenshot' { & python (Join-Path $root 'scripts\test-screenshot.py'); if ($LASTEXITCODE -ne 0) { throw 'Screenshot checker tests failed' } }
    Invoke-TestStep 'test-ntfs-interoperability' { & python (Join-Path $root 'tools\ntfs-eval\test_interoperability.py'); if ($LASTEXITCODE -ne 0) { throw 'NTFS interoperability safety tests failed' } }
    Invoke-TestStep 'build-hkos-debug' { Build-Hkos 'debug' }
    Invoke-TestStep 'test-boot' { & (Join-Path $root 'test-boot.ps1') -NoBuild }
    Invoke-TestStep 'test-matrix' { & (Join-Path $root 'test-matrix.ps1') -NoBuild }
    Invoke-TestStep 'test-userspace' { & (Join-Path $root 'test-userspace.ps1') -NoBuild }
    Invoke-TestStep 'test-m102' { & (Join-Path $root 'test-m102.ps1') -NoBuild }
    Invoke-TestStep 'test-quota' { & (Join-Path $root 'test-quota.ps1') -NoBuild }
    Invoke-TestStep 'test-safety-uefi' { & (Join-Path $root 'test-safety.ps1') -NoBuild }
    Invoke-TestStep 'test-safety-bios' { & (Join-Path $root 'test-safety.ps1') -NoBuild -Bios }
    Invoke-TestStep 'test-storage' { & (Join-Path $root 'test-storage.ps1') -NoBuild }
    Invoke-TestStep 'test-nvme' { & (Join-Path $root 'test-nvme.ps1') -NoBuild }
    Invoke-TestStep 'test-usb' { & (Join-Path $root 'test-usb.ps1') -NoBuild }
    Invoke-TestStep 'test-bios' { & (Join-Path $root 'test-bios.ps1') -NoBuild }
    Invoke-TestStep 'test-network' { & (Join-Path $root 'test-network.ps1') -NoBuild }
    Invoke-TestStep 'test-tcp' { & (Join-Path $root 'test-tcp.ps1') -NoBuild }
    Invoke-TestStep 'test-https' { & (Join-Path $root 'test-https.ps1') -NoBuild }
    Invoke-TestStep 'test-security' { & (Join-Path $root 'test-security.ps1') -NoBuild }
    $faultTests = @('test-double-fault', 'test-page-fault', 'test-kernel-fault', 'test-kernel-panic', 'test-bad-boot-info', 'test-fault', 'test-panic')
    if (!$SkipFaultTests) {
        foreach ($t in $faultTests) { Invoke-TestStep $t { & (Join-Path $root "$t.ps1") } }
    } else {
        foreach ($t in $faultTests) {
            Write-Warning "SKIPPED: $t (-SkipFaultTests)"
            $script:Steps.Add([ordered]@{ name = $t; status = 'skipped'; reason = '-SkipFaultTests' })
        }
    }
    if ($env:HKOS_GATE_EVIDENCE) { Remove-Item -LiteralPath (Join-Path $root 'build\package-test-result.json') -ErrorAction SilentlyContinue }
    Invoke-TestStep 'package' { & (Join-Path $root 'scripts\package.ps1') }
    Invoke-TestStep 'test-package' { & (Join-Path $root 'scripts\test-package.ps1') }
    Write-Output 'All HKOS tests passed.'
} finally {
    if ($env:HKOS_GATE_EVIDENCE -and (Test-Path -LiteralPath $env:HKOS_GATE_EVIDENCE)) {
        $script:Steps | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $env:HKOS_GATE_EVIDENCE 'steps.json') -Encoding utf8
    }
}
