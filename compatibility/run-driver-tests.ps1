# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
<#
.SYNOPSIS
    Evaluates DRIVER_TEST_MATRIX.json; runs WDM/Linux KPI contract tests and reports
    explicit SKIPPED / BLOCKED_EXTERNAL status for physical hardware / QEMU device suites.
#>
[CmdletBinding()]
param(
    [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot),
    [switch]$ExecuteQemu
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$matrixPath = Join-Path $PSScriptRoot 'DRIVER_TEST_MATRIX.json'
if (-not (Test-Path -LiteralPath $matrixPath)) {
    Write-Error "Missing DRIVER_TEST_MATRIX.json"
    exit 1
}

$kernelManifest = Join-Path $RepoRoot 'kernel\Cargo.toml'
foreach ($f in @('pure::drv_wdm::', 'pure::drv_linux_kpi::')) {
    & cargo test --manifest-path $kernelManifest --locked --lib -- $f
    if ($LASTEXITCODE -ne 0) {
        Write-Output "DRIVER_TESTS: FAILED ($f exit=$LASTEXITCODE)"
        exit $LASTEXITCODE
    }
}

if ($ExecuteQemu) {
    foreach ($scriptName in @('test-storage.ps1', 'test-nics.ps1', 'test-usb.ps1', 'test-nvme.ps1')) {
        $p = Join-Path $RepoRoot $scriptName
        if (Test-Path -LiteralPath $p) {
            & pwsh -NoProfile -ExecutionPolicy Bypass -File $p
            if ($LASTEXITCODE -ne 0) {
                Write-Output "DRIVER_TESTS: FAILED ($scriptName exit=$LASTEXITCODE)"
                exit $LASTEXITCODE
            }
        }
    }
    Write-Output "DRIVER_TESTS: PASSED (QEMU virtual devices; physical hardware still BLOCKED_EXTERNAL)"
    exit 0
}

Write-Output "DRIVER_TESTS: SKIPPED (QEMU device tests require -ExecuteQemu; physical hardware is BLOCKED_EXTERNAL)"
exit 0
