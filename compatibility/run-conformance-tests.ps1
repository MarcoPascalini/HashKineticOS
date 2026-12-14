# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
<#
.SYNOPSIS
    Runs compatibility conformance tests (schema validation + kernel-regressions suite).
#>
[CmdletBinding()]
param(
    [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot)
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$valScript = Join-Path $PSScriptRoot 'validate-inventory.ps1'
& $valScript -RepoRoot $RepoRoot
if ($LASTEXITCODE -ne 0) {
    Write-Output "CONFORMANCE_TESTS: FAILED (inventory validation)"
    exit $LASTEXITCODE
}

$regManifest = Join-Path $RepoRoot 'tools\kernel-regressions\Cargo.toml'
if (-not (Test-Path -LiteralPath $regManifest)) {
    Write-Output "CONFORMANCE_TESTS: BLOCKED_EXTERNAL (missing $regManifest)"
    exit 1
}

Write-Output "=== Running tools/kernel-regressions ==="
& cargo test --manifest-path $regManifest --locked --lib -- --test-threads=1
if ($LASTEXITCODE -ne 0) {
    Write-Output "CONFORMANCE_TESTS: FAILED (kernel-regressions exit=$LASTEXITCODE)"
    exit $LASTEXITCODE
}

Write-Output "CONFORMANCE_TESTS: PASSED"
exit 0
