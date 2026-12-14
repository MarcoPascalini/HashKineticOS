# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
<#
.SYNOPSIS
    Runs compatibility conformance tests (inventory validation, host ABI/conformance suites:
    pe, linux_abi, elf32, win_fmt, compat_diag, abi_verify, universal_installer, and kernel-regressions)
    and writes real results to compatibility/reports/CONFORMANCE_REPORT.json.
#>
[CmdletBinding()]
param(
    [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot)
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$valScript = Join-Path $PSScriptRoot 'validate-inventory.ps1'
& $valScript -RepoRoot $RepoRoot
if ($LASTEXITCODE -ne 0) {
    Write-Output "CONFORMANCE_TESTS: FAILED (inventory validation)"
    exit $LASTEXITCODE
}

$kernelManifest = Join-Path $RepoRoot 'kernel\Cargo.toml'
$regManifest = Join-Path $RepoRoot 'tools\kernel-regressions\Cargo.toml'
if (-not (Test-Path -LiteralPath $kernelManifest)) {
    Write-Output "CONFORMANCE_TESTS: BLOCKED_EXTERNAL (missing $kernelManifest)"
    exit 1
}
if (-not (Test-Path -LiteralPath $regManifest)) {
    Write-Output "CONFORMANCE_TESTS: BLOCKED_EXTERNAL (missing $regManifest)"
    exit 1
}

$targetDir = Join-Path $RepoRoot 'target\compat-abi'
$reportDir = Join-Path $RepoRoot 'compatibility\reports'
$reportPath = Join-Path $reportDir 'CONFORMANCE_REPORT.json'
if (-not (Test-Path -LiteralPath $reportDir)) {
    New-Item -ItemType Directory -Path $reportDir -Force | Out-Null
}

function Invoke-ConformanceSuite {
    param(
        [string]$Name,
        [string]$Filter,
        [string]$CommandLabel,
        [scriptblock]$Action
    )
    Write-Host "=== Running conformance suite: $Name ($Filter) ==="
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

    $status = if ($exitCode -eq 0 -and $failed -eq 0 -and $passed -gt 0) { 'PASSED' } else { 'FAILED' }
    return [ordered]@{
        name      = $Name
        filter    = $Filter
        command   = $CommandLabel
        exit_code = $exitCode
        passed    = $passed
        failed    = $failed
        ignored   = $ignored
        status    = $status
    }
}

$hostSuites = @(
    @{ name = 'pe';                  filter = 'pe::' },
    @{ name = 'linux_abi';           filter = 'linux_abi::' },
    @{ name = 'elf32';               filter = 'elf32::' },
    @{ name = 'win_fmt';             filter = 'win_fmt::' },
    @{ name = 'compat_diag';         filter = 'compat_diag::' },
    @{ name = 'abi_verify';          filter = 'abi_verify::' },
    @{ name = 'universal_installer'; filter = 'hkpkg::tests::universal' }
)

$suites = @()
foreach ($hs in $hostSuites) {
    $suiteName = $hs.name
    $suiteFilter = $hs.filter
    $cmdLabel = "cargo test --manifest-path kernel/Cargo.toml --locked --lib $suiteFilter --target-dir target/compat-abi"
    $suites += Invoke-ConformanceSuite `
        -Name $suiteName `
        -Filter $suiteFilter `
        -CommandLabel $cmdLabel `
        -Action { & cargo test --manifest-path $kernelManifest --locked --lib $suiteFilter --target-dir $targetDir }.GetNewClosure()
}

$suites += Invoke-ConformanceSuite `
    -Name 'kernel-regressions' `
    -Filter 'tools/kernel-regressions' `
    -CommandLabel 'cargo test --manifest-path tools/kernel-regressions/Cargo.toml --locked --lib -- --test-threads=1' `
    -Action { & cargo test --manifest-path $regManifest --locked --lib -- --test-threads=1 }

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
    target_dir     = 'target/compat-abi'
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
Write-Output "Wrote conformance report to $reportPath"

if ($overallExit -ne 0) {
    Write-Output "CONFORMANCE_TESTS: FAILED (exit=$overallExit, passed=$totalPassed, failed=$totalFailed)"
    exit $overallExit
}

Write-Output "CONFORMANCE_TESTS: PASSED (passed=$totalPassed, failed=$totalFailed, ignored=$totalIgnored)"
exit 0
