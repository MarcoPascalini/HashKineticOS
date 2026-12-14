# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
<#
.SYNOPSIS
    Runs host ABI unit tests via cargo test for PE, ELF/Linux ABI, .NET, DirectX, and Driver contracts.
#>
[CmdletBinding()]
param(
    [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot)
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$manifest = Join-Path $RepoRoot 'kernel\Cargo.toml'
if (-not (Test-Path -LiteralPath $manifest)) {
    Write-Error "Missing kernel manifest: $manifest"
    exit 1
}

$filters = @(
    'pure::pe::',
    'pure::linux_abi::',
    'pure::elf32::',
    'pure::dotnet_compat::',
    'pure::dx_compat::',
    'pure::drv_wdm::',
    'pure::drv_linux_kpi::'
)

$overallExit = 0
foreach ($f in $filters) {
    Write-Output "=== Running cargo test filter: $f ==="
    & cargo test --manifest-path $manifest --locked --lib -- $f
    if ($LASTEXITCODE -ne 0) {
        $overallExit = $LASTEXITCODE
    }
}

if ($overallExit -ne 0) {
    Write-Output "ABI_TESTS: FAILED (exit=$overallExit)"
    exit $overallExit
}

Write-Output "ABI_TESTS: PASSED (host unit ABI contract suites)"
exit 0
