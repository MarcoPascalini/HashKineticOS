# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
<#
.SYNOPSIS
    Runs QEMU integration tests (test-boot.ps1 / test-userspace.ps1) when -ExecuteQemu is specified
    and QEMU is available; otherwise reports explicit SKIPPED/BLOCKED_EXTERNAL status.
#>
[CmdletBinding()]
param(
    [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot),
    [switch]$ExecuteQemu
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$bootScript = Join-Path $RepoRoot 'test-boot.ps1'
$userScript = Join-Path $RepoRoot 'test-userspace.ps1'

if (-not (Test-Path -LiteralPath $bootScript) -or -not (Test-Path -LiteralPath $userScript)) {
    Write-Output "INTEGRATION_TESTS: BLOCKED_EXTERNAL (missing root QEMU test scripts)"
    exit 1
}

$qemu = Get-Command qemu-system-x86_64 -ErrorAction SilentlyContinue
if (-not $qemu) {
    Write-Output "INTEGRATION_TESTS: BLOCKED_EXTERNAL (qemu-system-x86_64 not found on PATH)"
    exit 0
}

if (-not $ExecuteQemu) {
    Write-Output "INTEGRATION_TESTS: SKIPPED (pass -ExecuteQemu to launch full QEMU boot/userspace runs)"
    exit 0
}

& pwsh -NoProfile -ExecutionPolicy Bypass -File $bootScript
if ($LASTEXITCODE -ne 0) {
    Write-Output "INTEGRATION_TESTS: FAILED (test-boot.ps1 exit=$LASTEXITCODE)"
    exit $LASTEXITCODE
}

& pwsh -NoProfile -ExecutionPolicy Bypass -File $userScript -NoBuild
if ($LASTEXITCODE -ne 0) {
    Write-Output "INTEGRATION_TESTS: FAILED (test-userspace.ps1 exit=$LASTEXITCODE)"
    exit $LASTEXITCODE
}

Write-Output "INTEGRATION_TESTS: PASSED"
exit 0
