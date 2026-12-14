# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
<#
.SYNOPSIS
    Regenerates the compatibility inventory from kernel sources and validates the result.
#>
[CmdletBinding()]
param(
    [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot)
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$genScript = Join-Path $PSScriptRoot 'generate-inventory.ps1'
$valScript = Join-Path $PSScriptRoot 'validate-inventory.ps1'

& $genScript -RepoRoot $RepoRoot
if ($LASTEXITCODE -ne 0) {
    Write-Error "generate-inventory.ps1 failed with exit code $LASTEXITCODE"
    exit $LASTEXITCODE
}

& $valScript -RepoRoot $RepoRoot
if ($LASTEXITCODE -ne 0) {
    Write-Error "validate-inventory.ps1 failed with exit code $LASTEXITCODE"
    exit $LASTEXITCODE
}

Write-Output "Inventory updated and validated successfully."
exit 0
