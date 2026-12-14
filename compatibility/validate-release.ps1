# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
<#
.SYNOPSIS
    Validates compatibility release artifacts, schema conformance, and blocker gates.
#>
[CmdletBinding()]
param(
    [switch]$StrictRelease
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$requiredArtifacts = @(
    'schemas\api-record.schema.json',
    'source-manifests\sources.json',
    'COMPATIBILITY_TICKETS.json',
    'API_DEPENDENCY_GRAPH.json',
    'COMPATIBILITY_STATUS.json',
    'reports\IMPLEMENTATION_REPORT.json',
    'RELEASE_BLOCKERS.json',
    'LICENSE_COMPLIANCE.json',
    'licenses\NOTICE.md'
)

foreach ($rel in $requiredArtifacts) {
    $full = Join-Path $PSScriptRoot $rel
    if (-not (Test-Path -LiteralPath $full)) {
        Write-Error "Missing required compatibility release artifact: $rel"
        exit 1
    }
}

$valScript = Join-Path $PSScriptRoot 'validate-inventory.ps1'
& $valScript
if ($LASTEXITCODE -ne 0) {
    Write-Error "validate-inventory.ps1 failed with exit code $LASTEXITCODE"
    exit $LASTEXITCODE
}

$blockersDoc = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'RELEASE_BLOCKERS.json') -Raw | ConvertFrom-Json
$blockers = @($blockersDoc.blockers)
$critical = @($blockers | Where-Object { $_.severity -eq 'CRITICAL' }).Count

Write-Output "Release artifact check PASSED ($($requiredArtifacts.Count) artifacts present)."
Write-Output "Open release blockers: $($blockers.Count) (CRITICAL: $critical)."

if ($StrictRelease -and $blockers.Count -gt 0) {
    Write-Error "StrictRelease gate failed: $($blockers.Count) open release blockers remain."
    exit 1
}

exit 0
