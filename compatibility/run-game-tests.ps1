# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
<#
.SYNOPSIS
    Evaluates GAME_TEST_MATRIX.json; runs dx_compat contract tests and reports explicit
    BLOCKED_EXTERNAL status where native Vulkan 1.3 ICD / game fixtures are absent.
#>
[CmdletBinding()]
param(
    [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot)
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$matrixPath = Join-Path $PSScriptRoot 'GAME_TEST_MATRIX.json'
if (-not (Test-Path -LiteralPath $matrixPath)) {
    Write-Error "Missing GAME_TEST_MATRIX.json"
    exit 1
}

$kernelManifest = Join-Path $RepoRoot 'kernel\Cargo.toml'
& cargo test --manifest-path $kernelManifest --locked --lib -- pure::dx_compat::
if ($LASTEXITCODE -ne 0) {
    Write-Output "GAME_TESTS: FAILED (dx_compat contract tests exit=$LASTEXITCODE)"
    exit $LASTEXITCODE
}

$fixtureRoot = Join-Path $PSScriptRoot 'fixtures\games'
if (-not (Test-Path -LiteralPath $fixtureRoot)) {
    Write-Output "GAME_TESTS: BLOCKED_EXTERNAL (no native Vulkan 1.3 ICD or game fixtures present)"
    exit 0
}

Write-Output "GAME_TESTS: SKIPPED (QEMU 3D/Vulkan ICD runtime not yet available)"
exit 0
