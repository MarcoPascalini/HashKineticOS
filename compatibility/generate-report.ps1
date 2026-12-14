# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
<#
.SYNOPSIS
    Generates compatibility/COMPATIBILITY_STATUS.json and
    compatibility/reports/IMPLEMENTATION_REPORT.json from the inventory and artifacts.
#>
[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$InventoryDir = Join-Path $PSScriptRoot 'inventory'
$ReportsDir = Join-Path $PSScriptRoot 'reports'
$StatusOut = Join-Path $PSScriptRoot 'COMPATIBILITY_STATUS.json'
$ImplReportOut = Join-Path $ReportsDir 'IMPLEMENTATION_REPORT.json'

if (-not (Test-Path -LiteralPath $InventoryDir)) {
    Write-Error "Inventory directory missing: $InventoryDir"
    exit 1
}
if (-not (Test-Path -LiteralPath $ReportsDir)) {
    New-Item -ItemType Directory -Path $ReportsDir -Force | Out-Null
}

$files = Get-ChildItem -LiteralPath $InventoryDir -Filter '*.json' | Sort-Object Name
if ($files.Count -ne 19) {
    Write-Error "Expected 19 inventory JSON files, found $($files.Count)"
    exit 1
}

$perFile = New-Object System.Collections.Generic.List[object]
$statusTotals = [ordered]@{
    IMPLEMENTED_VERIFIED = 0
    IMPLEMENTED_PARTIAL  = 0
    PROTOTYPE_ONLY       = 0
    STUBBED              = 0
    BLOCKED_EXTERNAL     = 0
    UNIMPLEMENTED        = 0
}
$dimTotals = [ordered]@{
    abi_verified               = 0
    semantic_behavior_verified = 0
    security_verified          = 0
    concurrency_verified       = 0
    integration_verified       = 0
    real_world_verified        = 0
}
$grandTotal = 0

foreach ($f in $files) {
    $items = @(Get-Content -LiteralPath $f.FullName -Raw | ConvertFrom-Json)
    $fileStatuses = [ordered]@{
        IMPLEMENTED_VERIFIED = 0
        IMPLEMENTED_PARTIAL  = 0
        PROTOTYPE_ONLY       = 0
        STUBBED              = 0
        BLOCKED_EXTERNAL     = 0
        UNIMPLEMENTED        = 0
    }
    foreach ($rec in $items) {
        $grandTotal++
        $fileStatuses[$rec.status]++
        $statusTotals[$rec.status]++
        foreach ($d in @($dimTotals.Keys)) {
            if ($rec.$d) { $dimTotals[$d]++ }
        }
    }
    $perFile.Add([ordered]@{
        file          = $f.Name
        total_records = $items.Count
        statuses      = $fileStatuses
    })
}

$now = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')

$statusDoc = [ordered]@{
    schema_version          = '1.0'
    generated_at            = $now
    inventory_files         = $files.Count
    total_records           = $grandTotal
    status_totals           = $statusTotals
    verification_dimensions = $dimTotals
    honest_verdict          = 'PARTIAL_IMPLEMENTATION_WITH_OPEN_VERIFICATION_GATES'
}

$implDoc = [ordered]@{
    schema_version          = '1.0'
    generated_at            = $now
    total_records           = $grandTotal
    status_totals           = $statusTotals
    verification_dimensions = $dimTotals
    inventories             = $perFile.ToArray()
}

[System.IO.File]::WriteAllText($StatusOut, ($statusDoc | ConvertTo-Json -Depth 6) + [Environment]::NewLine, [System.Text.UTF8Encoding]::new($false))
[System.IO.File]::WriteAllText($ImplReportOut, ($implDoc | ConvertTo-Json -Depth 6) + [Environment]::NewLine, [System.Text.UTF8Encoding]::new($false))

Write-Output "Generated $StatusOut and $ImplReportOut (total_records=$grandTotal)"
exit 0
