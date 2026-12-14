# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
<#
.SYNOPSIS
    Runs host kernel-regressions and compatibility manager unit tests.
#>
[CmdletBinding()]
param(
    [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot)
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$regManifest = Join-Path $RepoRoot 'tools\kernel-regressions\Cargo.toml'
$kernelManifest = Join-Path $RepoRoot 'kernel\Cargo.toml'

if (-not (Test-Path -LiteralPath $regManifest) -or -not (Test-Path -LiteralPath $kernelManifest)) {
    Write-Error "Missing Cargo.toml manifests for regression tests"
    exit 1
}

Write-Output "=== Running tools/kernel-regressions ==="
& cargo test --manifest-path $regManifest --locked --lib -- --test-threads=1
if ($LASTEXITCODE -ne 0) {
    Write-Output "REGRESSION_TESTS: FAILED (kernel-regressions exit=$LASTEXITCODE)"
    exit $LASTEXITCODE
}

Write-Output "=== Running kernel pure::compat_mgr tests ==="
& cargo test --manifest-path $kernelManifest --locked --lib -- pure::compat_mgr::
if ($LASTEXITCODE -ne 0) {
    Write-Output "REGRESSION_TESTS: FAILED (compat_mgr exit=$LASTEXITCODE)"
    exit $LASTEXITCODE
}

Write-Output "REGRESSION_TESTS: PASSED"
exit 0
