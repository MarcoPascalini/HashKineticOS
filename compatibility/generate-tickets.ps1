# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
<#
.SYNOPSIS
    Generates compatibility/COMPATIBILITY_TICKETS.json from unverified/gap inventory records
    and compatibility/RELEASE_BLOCKERS.json.
#>
[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$InventoryDir = Join-Path $PSScriptRoot 'inventory'
$BlockersPath = Join-Path $PSScriptRoot 'RELEASE_BLOCKERS.json'
$OutPath = Join-Path $PSScriptRoot 'COMPATIBILITY_TICKETS.json'

if (-not (Test-Path -LiteralPath $InventoryDir)) {
    Write-Error "Inventory directory missing: $InventoryDir"
    exit 1
}

$files = Get-ChildItem -LiteralPath $InventoryDir -Filter '*.json' | Sort-Object Name
if ($files.Count -eq 0) {
    Write-Error "No inventory files found in $InventoryDir"
    exit 1
}

$tickets = New-Object System.Collections.Generic.List[object]
$idx = 1

foreach ($f in $files) {
    $items = @(Get-Content -LiteralPath $f.FullName -Raw | ConvertFrom-Json)
    $gapItems = @($items | Where-Object { $_.status -ne 'IMPLEMENTED_VERIFIED' })
    if ($gapItems.Count -eq 0) { continue }

    $byStatus = @{}
    $implFiles = New-Object System.Collections.Generic.HashSet[string]
    foreach ($g in $gapItems) {
        if ($byStatus.ContainsKey($g.status)) { $byStatus[$g.status]++ } else { $byStatus[$g.status] = 1 }
        foreach ($p in @($g.implementation_files)) { [void]$implFiles.Add($p) }
    }

    $topPrio = 'P3'
    foreach ($p in @('P0','P1','P2','P3')) {
        if ($gapItems | Where-Object { $_.priority -eq $p } | Select-Object -First 1) {
            $topPrio = $p
            break
        }
    }

    $samples = @($gapItems | Select-Object -First 8 | ForEach-Object { "$($_.module)!$($_.symbol) [$($_.status)]" })
    $ticketId = ("COMPAT-{0:D3}" -f $idx)
    $idx++

    $tickets.Add([ordered]@{
        id                  = $ticketId
        inventory_file      = $f.Name
        platform            = $gapItems[0].platform
        architecture        = $gapItems[0].architecture
        priority            = $topPrio
        status              = 'OPEN'
        total_gap_records   = $gapItems.Count
        status_breakdown    = $byStatus
        implementation_files = @($implFiles | Sort-Object)
        sample_symbols      = $samples
        acceptance_criteria = @(
            'Pass ABI and semantic behavior tests in QEMU (not host-only unit tests)',
            'Verify security bounds (copy_in/copy_out, capabilities, W^X) and SMP concurrency',
            'Update inventory verification flags via compatibility/update-inventory.ps1'
        )
    })
}

if (Test-Path -LiteralPath $BlockersPath) {
    $blkData = Get-Content -LiteralPath $BlockersPath -Raw | ConvertFrom-Json
    foreach ($b in @($blkData.blockers)) {
        $tickets.Add([ordered]@{
            id                  = $b.id
            inventory_file      = 'RELEASE_BLOCKERS.json'
            platform            = 'cross_platform'
            architecture        = 'arch_independent'
            priority            = if ($b.severity -eq 'CRITICAL') { 'P0' } else { 'P1' }
            status              = if ($b.external) { 'BLOCKED_EXTERNAL' } else { 'OPEN' }
            total_gap_records   = 0
            status_breakdown    = [ordered]@{ ($b.category) = 1 }
            implementation_files = @('compatibility/RELEASE_BLOCKERS.json')
            sample_symbols      = @($b.summary)
            acceptance_criteria = @('Resolve blocker and re-run compatibility/validate-release.ps1')
        })
    }
}

$doc = [ordered]@{
    schema_version = '1.0'
    generated_at   = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
    ticket_count   = $tickets.Count
    tickets        = $tickets.ToArray()
}

$json = $doc | ConvertTo-Json -Depth 6
[System.IO.File]::WriteAllText($OutPath, $json + [Environment]::NewLine, [System.Text.UTF8Encoding]::new($false))
Write-Output "Generated $($tickets.Count) tickets -> $OutPath"
exit 0
