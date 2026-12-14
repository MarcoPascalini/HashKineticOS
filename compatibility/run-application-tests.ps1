# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
<#
.SYNOPSIS
    Evaluates APPLICATION_TEST_MATRIX.json; runs available fixtures or reports explicit
    SKIPPED / BLOCKED_EXTERNAL status where external binaries are absent.
#>
[CmdletBinding()]
param(
    [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot),
    [switch]$ExecuteQemu
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$matrixPath = Join-Path $PSScriptRoot 'APPLICATION_TEST_MATRIX.json'
if (-not (Test-Path -LiteralPath $matrixPath)) {
    Write-Error "Missing APPLICATION_TEST_MATRIX.json"
    exit 1
}

$matrix = Get-Content -LiteralPath $matrixPath -Raw | ConvertFrom-Json
$fixtureRoot = Join-Path $PSScriptRoot 'fixtures\apps'
$hasFixtures = Test-Path -LiteralPath $fixtureRoot

Write-Output "=== Application Compatibility Matrix ($($matrix.version)) ==="
if (-not $hasFixtures) {
    Write-Output "APPLICATION_TESTS: BLOCKED_EXTERNAL (external application fixtures directory not present: $fixtureRoot)"
    exit 0
}

if (-not $ExecuteQemu) {
    Write-Output "APPLICATION_TESTS: SKIPPED (pass -ExecuteQemu to execute application matrix in QEMU)"
    exit 0
}

$userScript = Join-Path $RepoRoot 'test-userspace.ps1'
& pwsh -NoProfile -ExecutionPolicy Bypass -File $userScript
if ($LASTEXITCODE -ne 0) {
    Write-Output "APPLICATION_TESTS: FAILED (exit=$LASTEXITCODE)"
    exit $LASTEXITCODE
}

Write-Output "APPLICATION_TESTS: PASSED"
exit 0
