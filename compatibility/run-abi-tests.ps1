# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
<#
.SYNOPSIS
    Runs host ABI unit tests via cargo test for abi_verify, PE, ELF/Linux ABI, .NET, DirectX, and Driver contracts,
    and writes real results to compatibility/reports/ABI_REPORT.json.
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

$targetDir = Join-Path $RepoRoot 'target\compat-abi'
$reportDir = Join-Path $RepoRoot 'compatibility\reports'
$reportPath = Join-Path $reportDir 'ABI_REPORT.json'
if (-not (Test-Path -LiteralPath $reportDir)) {
    New-Item -ItemType Directory -Path $reportDir -Force | Out-Null
}

$filters = @(
    'abi_verify',
    'pe::',
    'linux_abi::',
    'elf32::',
    'dotnet_compat::',
    'dx_compat::',
    'drv_wdm::',
    'drv_linux_kpi::'
)

$overallExit = 0
$totalPassed = 0
$totalFailed = 0
$totalIgnored = 0
$suitesPassed = 0
$suites = @()

foreach ($f in $filters) {
    Write-Output "=== Running cargo test filter: $f ==="
    $output = & cargo test --manifest-path $manifest --locked --lib $f --target-dir $targetDir 2>&1
    $exitCode = $LASTEXITCODE
    $output | ForEach-Object { Write-Output $_ }

    $passed = 0
    $failed = 0
    $ignored = 0
    $text = ($output | Out-String)
    if ($text -match 'test result:\s+\w+\.\s+(\d+)\s+passed;\s+(\d+)\s+failed;\s+(\d+)\s+ignored;') {
        $passed = [int]$Matches[1]
        $failed = [int]$Matches[2]
        $ignored = [int]$Matches[3]
    }

    $totalPassed += $passed
    $totalFailed += $failed
    $totalIgnored += $ignored

    $suiteStatus = if ($exitCode -eq 0 -and $failed -eq 0) { 'PASSED' } else { 'FAILED' }
    if ($suiteStatus -eq 'PASSED') {
        $suitesPassed += 1
    } else {
        $overallExit = if ($exitCode -ne 0) { $exitCode } else { 1 }
    }

    $suites += [ordered]@{
        filter    = $f
        exit_code = $exitCode
        passed    = $passed
        failed    = $failed
        ignored   = $ignored
        status    = $suiteStatus
    }
}

$overallStatus = if ($overallExit -eq 0) { 'PASSED' } else { 'FAILED' }
$report = [ordered]@{
    schema_version = '1.0'
    generated_at   = (Get-Date).ToUniversalTime().ToString('o')
    command        = 'cargo test --manifest-path kernel/Cargo.toml --locked --lib abi_verify --target-dir target/compat-abi'
    target_dir     = 'target/compat-abi'
    status         = $overallStatus
    totals         = [ordered]@{
        passed        = $totalPassed
        failed        = $totalFailed
        ignored       = $totalIgnored
        suites_run    = $suites.Count
        suites_passed = $suitesPassed
    }
    suites         = $suites
}

$report | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $reportPath -Encoding UTF8
Write-Output "Wrote ABI report to $reportPath"

if ($overallExit -ne 0) {
    Write-Output "ABI_TESTS: FAILED (exit=$overallExit, passed=$totalPassed, failed=$totalFailed)"
    exit $overallExit
}

Write-Output "ABI_TESTS: PASSED (passed=$totalPassed, failed=$totalFailed, ignored=$totalIgnored)"
exit 0
