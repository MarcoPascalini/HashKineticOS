# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
<#
.SYNOPSIS
    Runs host frame-pacing/performance cargo tests with real Stopwatch timing,
    reads real measured QEMU suite durations from compatibility/reports/INTEGRATION_REPORT.json
    (re-running run-integration-tests.ps1 when -ExecuteQemu is specified), and writes
    compatibility/reports/PERFORMANCE_REPORT.json with zero fabricated metrics.
#>
[CmdletBinding()]
param(
    [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot),
    [switch]$ExecuteQemu
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$reportDir = Join-Path $RepoRoot 'compatibility\reports'
$perfReportPath = Join-Path $reportDir 'PERFORMANCE_REPORT.json'
$integrationReportPath = Join-Path $reportDir 'INTEGRATION_REPORT.json'
if (-not (Test-Path -LiteralPath $reportDir)) {
    New-Item -ItemType Directory -Path $reportDir -Force | Out-Null
}

$kernelManifest = Join-Path $RepoRoot 'kernel\Cargo.toml'
if (-not (Test-Path -LiteralPath $kernelManifest)) {
    Write-Error "Missing kernel manifest: $kernelManifest"
    exit 1
}

$targetDir = Join-Path $RepoRoot 'target\compat-perf'
$versionPath = Join-Path $RepoRoot 'VERSION'
$repoVersion = if (Test-Path -LiteralPath $versionPath) {
    (Get-Content -LiteralPath $versionPath -Raw).Trim()
} else {
    'unknown'
}

$hostTests = @()
$overallExit = 0

$cmdLabel = 'cargo test --manifest-path kernel/Cargo.toml --locked --lib --target-dir target/compat-perf -- dx_compat::'
Write-Output "=== Running $cmdLabel ==="
$sw = [System.Diagnostics.Stopwatch]::StartNew()
$output = & cargo test --manifest-path $kernelManifest --locked --lib --target-dir $targetDir -- dx_compat:: 2>&1
$cargoExit = $LASTEXITCODE
$sw.Stop()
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

$cargoStatus = if ($cargoExit -eq 0 -and $failed -eq 0) { 'PASSED' } else { 'FAILED' }
if ($cargoStatus -ne 'PASSED') {
    $overallExit = if ($cargoExit -ne 0) { $cargoExit } else { 1 }
}

$hostTests += [ordered]@{
    name        = 'dx_compat_frame_pacing'
    command     = $cmdLabel
    target_dir  = 'target/compat-perf'
    exit_code   = $cargoExit
    passed      = $passed
    failed      = $failed
    ignored     = $ignored
    duration_ms = [int64]$sw.ElapsedMilliseconds
    status      = $cargoStatus
}

if ($ExecuteQemu) {
    $integrationScript = Join-Path $PSScriptRoot 'run-integration-tests.ps1'
    if (-not (Test-Path -LiteralPath $integrationScript)) {
        Write-Error "Missing integration test runner: $integrationScript"
        exit 1
    }
    Write-Output "=== Executing QEMU integration suites for fresh timing ==="
    & pwsh -NoProfile -ExecutionPolicy Bypass -File $integrationScript -RepoRoot $RepoRoot -ExecuteQemu
    $intExit = $LASTEXITCODE
    if ($intExit -ne 0 -and $overallExit -eq 0) {
        $overallExit = $intExit
    }
}

$qemuSourceStatus = 'NOT_AVAILABLE'
$qemuSourceGeneratedAt = $null
$qemuTotalDurationMs = [int64]0
$qemuSuites = @()

if (Test-Path -LiteralPath $integrationReportPath) {
    $intReport = Get-Content -LiteralPath $integrationReportPath -Raw | ConvertFrom-Json
    if ($null -ne $intReport) {
        if ($intReport.PSObject.Properties.Name -contains 'status') {
            $qemuSourceStatus = [string]$intReport.status
        }
        if ($intReport.PSObject.Properties.Name -contains 'generated_at') {
            $qemuSourceGeneratedAt = [string]$intReport.generated_at
        }
        if ($intReport.PSObject.Properties.Name -contains 'suites' -and $null -ne $intReport.suites) {
            foreach ($s in @($intReport.suites)) {
                $dur = if ($null -ne $s.duration_ms) { [int64]$s.duration_ms } else { [int64]0 }
                $qemuTotalDurationMs += $dur
                $qemuSuites += [ordered]@{
                    name        = [string]$s.name
                    status      = [string]$s.status
                    exit_code   = $s.exit_code
                    duration_ms = $dur
                }
            }
        }
    }
}

$overallStatus = if ($overallExit -eq 0) { 'PASSED' } else { 'FAILED' }
$report = [ordered]@{
    schema_version    = '1.0'
    version           = $repoVersion
    generated_at      = (Get-Date).ToUniversalTime().ToString('o')
    status            = $overallStatus
    execute_qemu      = [bool]$ExecuteQemu
    honesty_statement = 'Records only real measured host cargo test wall-clock timing and real measured QEMU suite durations from compatibility/reports/INTEGRATION_REPORT.json. No third-party Windows/Linux application or 3D renderer benchmarks have been fabricated.'
    host_cargo_tests  = $hostTests
    qemu_suite_durations = [ordered]@{
        source_report       = 'compatibility/reports/INTEGRATION_REPORT.json'
        source_generated_at = $qemuSourceGeneratedAt
        source_status       = $qemuSourceStatus
        suite_count         = $qemuSuites.Count
        total_duration_ms   = $qemuTotalDurationMs
        suites              = $qemuSuites
    }
    unmeasured_compatibility_paths = [ordered]@{
        win32_win64_syscall_overhead = 'NOT_MEASURED'
        linux_elf32_elf64_throughput = 'NOT_MEASURED'
        dx_vulkan_frame_pacing       = 'NOT_MEASURED (pure/dx_compat.rs provides integer stats helpers only; no 3D renderer)'
        dotnet_jit_gc_latency        = 'NOT_MEASURED (no CoreCLR runtime)'
    }
}

$report | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $perfReportPath -Encoding UTF8
Write-Output "Wrote performance report to $perfReportPath"

if ($overallExit -ne 0) {
    Write-Output "PERFORMANCE_TESTS: FAILED (exit=$overallExit)"
    exit $overallExit
}

Write-Output "PERFORMANCE_TESTS: PASSED (host_cargo_ms=$($hostTests[0].duration_ms), qemu_suites=$($qemuSuites.Count), qemu_total_ms=$qemuTotalDurationMs)"
exit 0
