# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
<#
.SYNOPSIS
    Generates compatibility/API_DEPENDENCY_GRAPH.json describing subsystem dependencies
    across the 19 compatibility inventory layers.
#>
[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$InventoryDir = Join-Path $PSScriptRoot 'inventory'
$OutPath = Join-Path $PSScriptRoot 'API_DEPENDENCY_GRAPH.json'

if (-not (Test-Path -LiteralPath $InventoryDir)) {
    Write-Error "Inventory directory missing: $InventoryDir"
    exit 1
}

$files = Get-ChildItem -LiteralPath $InventoryDir -Filter '*.json' | Sort-Object Name
if ($files.Count -ne 19) {
    Write-Error "Expected 19 inventory JSON files, found $($files.Count)"
    exit 1
}

$nodes = New-Object System.Collections.Generic.List[object]
foreach ($f in $files) {
    $id = [System.IO.Path]::GetFileNameWithoutExtension($f.Name)
    $items = @(Get-Content -LiteralPath $f.FullName -Raw | ConvertFrom-Json)
    $verified = @($items | Where-Object { $_.status -eq 'IMPLEMENTED_VERIFIED' }).Count
    $partial = @($items | Where-Object { $_.status -eq 'IMPLEMENTED_PARTIAL' }).Count
    $nodes.Add([ordered]@{
        id            = $id
        inventory     = $f.Name
        total_records = $items.Count
        verified      = $verified
        partial       = $partial
        readiness     = if ($items.Count -gt 0 -and $verified -eq $items.Count) { 'VERIFIED' } elseif ($partial -gt 0 -or $verified -gt 0) { 'PARTIAL' } else { 'UNVERIFIED' }
    })
}

$edges = @(
    [ordered]@{ from = 'windows64-api';      to = 'windows64-nt-syscalls'; relation = 'requires_nt_layer' },
    [ordered]@{ from = 'windows64-win32k';   to = 'windows64-api';         relation = 'requires_base_win32' },
    [ordered]@{ from = 'windows-com-api';    to = 'windows64-api';         relation = 'requires_heap_and_loader' },
    [ordered]@{ from = 'windows-winrt-api';  to = 'windows-com-api';       relation = 'requires_com_activation' },
    [ordered]@{ from = 'windows32-api';      to = 'windows32-nt-syscalls'; relation = 'requires_nt32_layer' },
    [ordered]@{ from = 'windows-wow64-api';  to = 'windows32-api';         relation = 'hosts_pe32_execution' },
    [ordered]@{ from = 'windows32-win32k';   to = 'windows-wow64-api';     relation = 'requires_wow64_thunks' },
    [ordered]@{ from = 'directx-api';        to = 'windows64-win32k';      relation = 'requires_hwnd_surface' },
    [ordered]@{ from = 'directx-api';        to = 'windows-com-api';       relation = 'requires_com_interfaces' },
    [ordered]@{ from = 'directx-api';        to = 'windows-driver-api';    relation = 'requires_gpu_driver_or_icd' },
    [ordered]@{ from = 'dotnet-api';         to = 'windows64-api';         relation = 'requires_win64_pal' },
    [ordered]@{ from = 'dotnet-api';         to = 'linux64-syscalls';      relation = 'requires_linux_pal' },
    [ordered]@{ from = 'linux-glibc-api';    to = 'linux64-syscalls';      relation = 'requires_elf64_syscalls' },
    [ordered]@{ from = 'linux-userspace-api'; to = 'linux64-syscalls';     relation = 'requires_proc_and_vfs' },
    [ordered]@{ from = 'linux-userspace-api'; to = 'linux-ioctl-api';      relation = 'requires_tty_and_drm_ioctls' },
    [ordered]@{ from = 'linux32-syscalls';   to = 'linux64-syscalls';      relation = 'translates_compat32_to_x64' },
    [ordered]@{ from = 'linux-x32-syscalls'; to = 'linux64-syscalls';      relation = 'requires_x32_abi_translation' }
)

$graph = [ordered]@{
    schema_version = '1.0'
    generated_at   = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
    node_count     = $nodes.Count
    edge_count     = $edges.Count
    nodes          = $nodes.ToArray()
    edges          = $edges
}

[System.IO.File]::WriteAllText($OutPath, ($graph | ConvertTo-Json -Depth 6) + [Environment]::NewLine, [System.Text.UTF8Encoding]::new($false))
Write-Output "Generated dependency graph ($($nodes.Count) nodes, $($edges.Count) edges) -> $OutPath"
exit 0
