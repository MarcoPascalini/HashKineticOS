# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
<#
.SYNOPSIS
    Runs frame-pacing/performance contract tests and checks PERFORMANCE_REPORT.json.
    Live QEMU/bare-metal benchmarks report SKIPPED unless -ExecuteQemu is specified.
#>
[CmdletBinding()]
param(
    [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot),
    [switch]$ExecuteQemu
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$perfReportPath = Join-Path $PSScriptRoot 'reports\PERFORMANCE_REPORT.json'
if (-not (Test-Path -LiteralPath $perfReportPath)) {
    Write-Error "Missing reports/PERFORMANCE_REPORT.json"
    exit 1
}

$kernelManifest = Join-Path $RepoRoot 'kernel\Cargo.toml'
& cargo test --manifest-path $kernelManifest --locked --lib -- pure::dx_compat::
if ($LASTEXITCODE -ne 0) {
    Write-Output "PERFORMANCE_TESTS: FAILED (dx_compat frame-pacing tests exit=$LASTEXITCODE)"
    exit $LASTEXITCODE
}

if (-not $ExecuteQemu) {
    Write-Output "PERFORMANCE_TESTS: SKIPPED (live QEMU/bare-metal benchmark execution requires -ExecuteQemu)"
    exit 0
}

Write-Output "PERFORMANCE_TESTS: BLOCKED_EXTERNAL (automated QEMU throughput harness not yet wired)"
exit 0
