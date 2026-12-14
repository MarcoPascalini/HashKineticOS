# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
<#
.SYNOPSIS
    Validates all 19 compatibility/inventory/*.json files against compatibility/schemas/api-record.schema.json
    and checks source file existence and honesty invariants.
#>
[CmdletBinding()]
param(
    [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot)
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$SchemaPath = Join-Path $PSScriptRoot 'schemas\api-record.schema.json'
$InventoryDir = Join-Path $PSScriptRoot 'inventory'

if (-not (Test-Path -LiteralPath $SchemaPath)) {
    Write-Error "Schema file missing: $SchemaPath"
    exit 1
}

$schema = Get-Content -LiteralPath $SchemaPath -Raw | ConvertFrom-Json
$requiredProps = @($schema.required)
$allowedProps = @($schema.properties.PSObject.Properties.Name)

$validPlatforms = @($schema.properties.platform.enum)
$validArchs     = @($schema.properties.architecture.enum)
$validSymTypes  = @($schema.properties.symbol_type.enum)
$validPriorities = @($schema.properties.priority.enum)
$validStatuses  = @($schema.properties.status.enum)
$idPattern      = $schema.properties.id.pattern

$expectedFiles = @(
    'windows32-api.json',
    'windows64-api.json',
    'windows32-nt-syscalls.json',
    'windows64-nt-syscalls.json',
    'windows32-win32k.json',
    'windows64-win32k.json',
    'windows-driver-api.json',
    'windows-com-api.json',
    'windows-winrt-api.json',
    'windows-wow64-api.json',
    'directx-api.json',
    'dotnet-api.json',
    'linux32-syscalls.json',
    'linux64-syscalls.json',
    'linux-x32-syscalls.json',
    'linux-ioctl-api.json',
    'linux-driver-api.json',
    'linux-glibc-api.json',
    'linux-userspace-api.json'
)

$errors = New-Object System.Collections.Generic.List[string]
$globalIds = @{}
$fileCache = @{}
$totalRecords = 0

foreach ($file in $expectedFiles) {
    $path = Join-Path $InventoryDir $file
    if (-not (Test-Path -LiteralPath $path)) {
        $errors.Add("Missing inventory file: $file")
        continue
    }
    $raw = Get-Content -LiteralPath $path -Raw
    $items = $raw | ConvertFrom-Json
    if ($null -eq $items) {
        $errors.Add("Empty or null JSON in $file")
        continue
    }
    if ($items -isnot [System.Array]) {
        $items = @($items)
    }
    if ($items.Count -eq 0) {
        $errors.Add("Zero records in $file")
        continue
    }

    for ($idx = 0; $idx -lt $items.Count; $idx++) {
        $rec = $items[$idx]
        $totalRecords++
        $props = @($rec.PSObject.Properties.Name)

        foreach ($req in $requiredProps) {
            if ($props -notcontains $req) {
                $errors.Add("$file[$idx]: missing required field '$req'")
            }
        }
        foreach ($p in $props) {
            if ($allowedProps -notcontains $p) {
                $errors.Add("$file[$idx]: unexpected property '$p' (additionalProperties=false)")
            }
        }

        if ($rec.id -isnot [string] -or $rec.id.Length -lt 3 -or $rec.id -cnotmatch $idPattern) {
            $errors.Add("$file[$idx]: invalid id '$($rec.id)'")
        } else {
            if ($globalIds.ContainsKey($rec.id)) {
                $errors.Add("$file[$idx]: duplicate id '$($rec.id)' (first seen in $($globalIds[$rec.id]))")
            } else {
                $globalIds[$rec.id] = $file
            }
        }

        if ($validPlatforms -notcontains $rec.platform) { $errors.Add("$file[$idx] ($($rec.id)): invalid platform '$($rec.platform)'") }
        if ($validArchs -notcontains $rec.architecture) { $errors.Add("$file[$idx] ($($rec.id)): invalid architecture '$($rec.architecture)'") }
        if ($validSymTypes -notcontains $rec.symbol_type) { $errors.Add("$file[$idx] ($($rec.id)): invalid symbol_type '$($rec.symbol_type)'") }
        if ($validPriorities -notcontains $rec.priority) { $errors.Add("$file[$idx] ($($rec.id)): invalid priority '$($rec.priority)'") }
        if ($validStatuses -notcontains $rec.status) { $errors.Add("$file[$idx] ($($rec.id)): invalid status '$($rec.status)'") }

        if ([string]::IsNullOrWhiteSpace($rec.module)) { $errors.Add("$file[$idx] ($($rec.id)): empty module") }
        if ([string]::IsNullOrWhiteSpace($rec.symbol)) { $errors.Add("$file[$idx] ($($rec.id)): empty symbol") }

        $impFiles = @($rec.implementation_files)
        if ($impFiles.Count -eq 0) {
            $errors.Add("$file[$idx] ($($rec.id)): empty implementation_files")
        } else {
            foreach ($f in $impFiles) {
                if (-not $fileCache.ContainsKey($f)) {
                    $fileCache[$f] = Test-Path -LiteralPath (Join-Path $RepoRoot $f)
                }
                if (-not $fileCache[$f]) {
                    $errors.Add("$file[$idx] ($($rec.id)): referenced implementation_file does not exist: $f")
                }
            }
        }

        $impSyms = @($rec.implementation_symbols)
        if ($impSyms.Count -eq 0) {
            $errors.Add("$file[$idx] ($($rec.id)): empty implementation_symbols")
        }

        foreach ($boolField in @('abi_verified','semantic_behavior_verified','security_verified','concurrency_verified','integration_verified','real_world_verified')) {
            if ($rec.$boolField -isnot [bool]) {
                $errors.Add("$file[$idx] ($($rec.id)): '$boolField' must be boolean")
            }
        }

        if ($rec.status -eq 'IMPLEMENTED_VERIFIED' -and (-not $rec.abi_verified -or -not $rec.integration_verified)) {
            $errors.Add("$file[$idx] ($($rec.id)): IMPLEMENTED_VERIFIED requires abi_verified and integration_verified")
        }
        if ($rec.status -in @('UNIMPLEMENTED','STUBBED','BLOCKED_EXTERNAL','PROTOTYPE_ONLY') -and $rec.real_world_verified) {
            $errors.Add("$file[$idx] ($($rec.id)): status $($rec.status) cannot have real_world_verified=true")
        }
    }
}

if ($errors.Count -gt 0) {
    Write-Output "VALIDATION FAILED: $($errors.Count) error(s) across $($expectedFiles.Count) files ($totalRecords records):"
    $errors | Select-Object -First 30 | ForEach-Object { Write-Output "  - $_" }
    exit 1
}

Write-Output "VALIDATION PASSED: $($expectedFiles.Count) inventory files, $totalRecords records, 0 schema/honesty errors."
exit 0
