# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
<#
.SYNOPSIS
    Runs host kernel-regressions and compatibility manager unit tests,
    and writes real results to compatibility/reports/REGRESSION_REPORT.json.
#>
[CmdletBinding()]
param(
    [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot)
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$regManifest = Join-Path $RepoRoot 'tools\kernel-regressions\Cargo.toml'
$kernelManifest = Join-Path $RepoRoot 'kernel\Cargo.toml'

if (-not (Test-Path -LiteralPath $regManifest) -or -not (Test-Path -LiteralPath $kernelManifest)) {
    Write-Error "Missing Cargo.toml manifests for regression tests"
    exit 1
}

$reportDir = Join-Path $RepoRoot 'compatibility\reports'
$reportPath = Join-Path $reportDir 'REGRESSION_REPORT.json'
if (-not (Test-Path -LiteralPath $reportDir)) {
    New-Item -ItemType Directory -Path $reportDir -Force | Out-Null
}

function Invoke-TestSuite {
    param(
        [string]$Name,
        [string]$CommandLabel,
        [scriptblock]$Action
    )
    Write-Host "=== Running $Name ==="
    $output = & $Action 2>&1
    $exitCode = $LASTEXITCODE
    $output | ForEach-Object { Write-Host $_ }

    $passed = 0
    $failed = 0
    $ignored = 0
    $text = ($output | Out-String)
    if ($text -match 'test result:\s+\w+\.\s+(\d+)\s+passed;\s+(\d+)\s+failed;\s+(\d+)\s+ignored;') {
        $passed = [int]$Matches[1]
        $failed = [int]$Matches[2]
        $ignored = [int]$Matches[3]
    }

    $status = if ($exitCode -eq 0 -and $failed -eq 0) { 'PASSED' } else { 'FAILED' }
    return [ordered]@{
        name      = $Name
        command   = $CommandLabel
        exit_code = $exitCode
        passed    = $passed
        failed    = $failed
        ignored   = $ignored
        status    = $status
    }
}

$suites = @()
$suites += Invoke-TestSuite `
    -Name 'tools/kernel-regressions' `
    -CommandLabel 'cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib -- --test-threads=1' `
    -Action { & cargo test --manifest-path $regManifest --locked --lib -- --test-threads=1 }

$suites += Invoke-TestSuite `
    -Name 'kernel compat_mgr' `
    -CommandLabel 'cargo test --manifest-path kernel/Cargo.toml --locked --lib -- compat_mgr::' `
    -Action { & cargo test --manifest-path $kernelManifest --locked --lib -- compat_mgr:: }

$totalPassed = 0
$totalFailed = 0
$totalIgnored = 0
$suitesPassed = 0
$overallExit = 0
foreach ($s in $suites) {
    $totalPassed += [int]$s.passed
    $totalFailed += [int]$s.failed
    $totalIgnored += [int]$s.ignored
    if ($s.status -eq 'PASSED') {
        $suitesPassed += 1
    } elseif ($overallExit -eq 0) {
        $overallExit = if ($s.exit_code -ne 0) { $s.exit_code } else { 1 }
    }
}

$overallStatus = if ($overallExit -eq 0) { 'PASSED' } else { 'FAILED' }
$report = [ordered]@{
    schema_version = '1.0'
    generated_at   = (Get-Date).ToUniversalTime().ToString('o')
    status         = $overallStatus
    totals         = [ordered]@{
        passed        = [int]$totalPassed
        failed        = [int]$totalFailed
        ignored       = [int]$totalIgnored
        suites_run    = $suites.Count
        suites_passed = $suitesPassed
    }
    suites         = $suites
}

$report | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $reportPath -Encoding UTF8
Write-Output "Wrote regression report to $reportPath"

if ($overallExit -ne 0) {
    Write-Output "REGRESSION_TESTS: FAILED (exit=$overallExit, passed=$totalPassed, failed=$totalFailed)"
    exit $overallExit
}

Write-Output "REGRESSION_TESTS: PASSED (passed=$totalPassed, failed=$totalFailed, ignored=$totalIgnored)"
exit 0
