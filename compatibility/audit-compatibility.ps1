# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
<#
.SYNOPSIS
    Audits compatibility inventory files, verification coverage, and release blockers.
#>
[CmdletBinding()]
param(
    [switch]$FailOnUnverifiedP0
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$InventoryDir = Join-Path $PSScriptRoot 'inventory'
$BlockersPath = Join-Path $PSScriptRoot 'RELEASE_BLOCKERS.json'

if (-not (Test-Path -LiteralPath $InventoryDir)) {
    Write-Error "Inventory directory missing: $InventoryDir"
    exit 1
}

$files = Get-ChildItem -LiteralPath $InventoryDir -Filter '*.json' | Sort-Object Name
if ($files.Count -ne 19) {
    Write-Error "Expected 19 inventory JSON files, found $($files.Count)"
    exit 1
}

$statusCounts = @{}
$platformCounts = @{}
$priorityCounts = @{}
$verifiedCounts = [ordered]@{
    abi_verified               = 0
    semantic_behavior_verified = 0
    security_verified          = 0
    concurrency_verified       = 0
    integration_verified       = 0
    real_world_verified        = 0
}

$total = 0
$p0Unverified = 0

foreach ($f in $files) {
    $items = @(Get-Content -LiteralPath $f.FullName -Raw | ConvertFrom-Json)
    foreach ($rec in $items) {
        $total++
        if ($statusCounts.ContainsKey($rec.status)) { $statusCounts[$rec.status]++ } else { $statusCounts[$rec.status] = 1 }
        if ($platformCounts.ContainsKey($rec.platform)) { $platformCounts[$rec.platform]++ } else { $platformCounts[$rec.platform] = 1 }
        if ($priorityCounts.ContainsKey($rec.priority)) { $priorityCounts[$rec.priority]++ } else { $priorityCounts[$rec.priority] = 1 }

        foreach ($dim in @($verifiedCounts.Keys)) {
            if ($rec.$dim) { $verifiedCounts[$dim]++ }
        }
        if ($rec.priority -eq 'P0' -and $rec.status -ne 'IMPLEMENTED_VERIFIED') {
            $p0Unverified++
        }
    }
}

$blockerCount = 0
if (Test-Path -LiteralPath $BlockersPath) {
    $blockers = Get-Content -LiteralPath $BlockersPath -Raw | ConvertFrom-Json
    $blockerCount = @($blockers.blockers).Count
}

Write-Output "=== HKOS2 Compatibility Audit ==="
Write-Output "Inventory files : $($files.Count)"
Write-Output "Total records   : $total"
Write-Output "Release blockers: $blockerCount"
Write-Output ""
Write-Output "By Status:"
foreach ($k in ($statusCounts.Keys | Sort-Object)) {
    Write-Output ("  {0,-24} : {1,4}" -f $k, $statusCounts[$k])
}
Write-Output ""
Write-Output "By Platform:"
foreach ($k in ($platformCounts.Keys | Sort-Object)) {
    Write-Output ("  {0,-24} : {1,4}" -f $k, $platformCounts[$k])
}
Write-Output ""
Write-Output "Verification Dimensions:"
foreach ($k in $verifiedCounts.Keys) {
    Write-Output ("  {0,-28} : {1,4} / {2}" -f $k, $verifiedCounts[$k], $total)
}

if ($FailOnUnverifiedP0 -and $p0Unverified -gt 0) {
    Write-Error "Audit failed: $p0Unverified P0 items are not IMPLEMENTED_VERIFIED."
    exit 1
}

exit 0
