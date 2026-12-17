# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
<#
.SYNOPSIS
    Runs 23 QEMU integration tests (test-boot.ps1 -NoBuild, test-userspace.ps1 -NoBuild,
    test-network.ps1 -NoBuild, test-tcp.ps1 -NoBuild, test-m102.ps1 -NoBuild,
    test-security.ps1 -NoBuild, test-quota.ps1 -NoBuild, test-storage.ps1 -NoBuild,
    test-bios.ps1 -NoBuild, test-safety.ps1 -NoBuild, test-nvme.ps1 -NoBuild,
    test-usb.ps1 -NoBuild, test-nics.ps1, test-fault.ps1, test-page-fault.ps1,
    test-network-tools.ps1 -NoBuild, test-double-fault.ps1, test-bad-boot-info.ps1,
    test-panic.ps1, test-kernel-fault.ps1, test-kernel-panic.ps1,
    test-compat-e2e.ps1 -NoBuild,
    test-live-usb.ps1 (or test-native-ext4-gate.ps1 when e2fsprogs is available))
    when QEMU and build artifacts exist, capturing real pass/fail/exit codes into
    compatibility/reports/INTEGRATION_REPORT.json.
#>
[CmdletBinding()]
param(
    [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot),
    [switch]$ExecuteQemu
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$reportDir = Join-Path $RepoRoot 'compatibility\reports'
$reportPath = Join-Path $reportDir 'INTEGRATION_REPORT.json'
if (-not (Test-Path -LiteralPath $reportDir)) {
    New-Item -ItemType Directory -Path $reportDir -Force | Out-Null
}

function Resolve-E2fsTool([string]$EnvName, [string]$ExeName) {
    $val = [Environment]::GetEnvironmentVariable($EnvName)
    if ($val -and (Test-Path -LiteralPath $val)) { return $val }
    $cmd = Get-Command $ExeName -ErrorAction SilentlyContinue
    if ($cmd -and (Test-Path -LiteralPath $cmd.Source)) { return $cmd.Source }
    foreach ($dir in @('C:\msys64\usr\bin', 'C:\Program Files\Git\usr\bin')) {
        $cand = Join-Path $dir "$ExeName.exe"
        if (Test-Path -LiteralPath $cand) { return $cand }
    }
    return $null
}

$mke2fsPath = Resolve-E2fsTool 'HKOS_MKE2FS' 'mke2fs'
$debugfsPath = Resolve-E2fsTool 'HKOS_DEBUGFS' 'debugfs'
$e2fsckPath = Resolve-E2fsTool 'HKOS_E2FSCK' 'e2fsck'
$hasE2fsprogs = [bool]($mke2fsPath -and $debugfsPath -and $e2fsckPath)
if ($hasE2fsprogs) {
    $env:HKOS_MKE2FS = $mke2fsPath
    $env:HKOS_DEBUGFS = $debugfsPath
    $env:HKOS_E2FSCK = $e2fsckPath
}

$ext4OrLiveUsbSuite = if ($hasE2fsprogs -and $env:HKOS_MKE2FS) {
    @{ name = 'test-native-ext4-gate'; script = 'test-native-ext4-gate.ps1'; no_build = $false }
} else {
    @{ name = 'test-live-usb'; script = 'test-live-usb.ps1'; no_build = $false }
}

$suiteSpecs = @(
    @{ name = 'test-boot';      script = 'test-boot.ps1' },
    @{ name = 'test-userspace'; script = 'test-userspace.ps1' },
    @{ name = 'test-network';   script = 'test-network.ps1' },
    @{ name = 'test-tcp';       script = 'test-tcp.ps1' },
    @{ name = 'test-m102';      script = 'test-m102.ps1' },
    @{ name = 'test-security';  script = 'test-security.ps1' },
    @{ name = 'test-quota';     script = 'test-quota.ps1' },
    @{ name = 'test-storage';   script = 'test-storage.ps1' },
    @{ name = 'test-bios';      script = 'test-bios.ps1' },
    @{ name = 'test-safety';    script = 'test-safety.ps1' },
    @{ name = 'test-nvme';      script = 'test-nvme.ps1' },
    @{ name = 'test-usb';       script = 'test-usb.ps1' },
    @{ name = 'test-nics';          script = 'test-nics.ps1'; no_build = $false },
    @{ name = 'test-fault';         script = 'test-fault.ps1'; no_build = $false },
    @{ name = 'test-page-fault';    script = 'test-page-fault.ps1'; no_build = $false },
    @{ name = 'test-network-tools'; script = 'test-network-tools.ps1' },
    @{ name = 'test-double-fault';  script = 'test-double-fault.ps1'; no_build = $false },
    @{ name = 'test-bad-boot-info'; script = 'test-bad-boot-info.ps1'; no_build = $false },
    @{ name = 'test-panic';            script = 'test-panic.ps1'; no_build = $false },
    @{ name = 'test-kernel-fault';     script = 'test-kernel-fault.ps1'; no_build = $false },
    @{ name = 'test-kernel-panic';     script = 'test-kernel-panic.ps1'; no_build = $false },
    @{ name = 'test-compat-e2e';       script = 'test-compat-e2e.ps1' },
    $ext4OrLiveUsbSuite
)

$missingScripts = @()
foreach ($spec in $suiteSpecs) {
    $p = Join-Path $RepoRoot $spec.script
    if (-not (Test-Path -LiteralPath $p)) {
        $missingScripts += $spec.script
    }
}
if ($missingScripts.Count -gt 0) {
    $report = [ordered]@{
        schema_version = '1.0'
        generated_at   = (Get-Date).ToUniversalTime().ToString('o')
        status         = 'BLOCKED_EXTERNAL'
        reason         = "Missing root QEMU test scripts: $($missingScripts -join ', ')"
        totals         = [ordered]@{ suites_run = 0; suites_passed = 0; suites_failed = 0; suites_skipped = $suiteSpecs.Count }
        suites         = @()
    }
    $report | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $reportPath -Encoding UTF8
    Write-Output "INTEGRATION_TESTS: BLOCKED_EXTERNAL (missing root QEMU test scripts: $($missingScripts -join ', '))"
    exit 1
}

$qemuPath = $null
if ($env:HKOS_QEMU -and (Test-Path -LiteralPath $env:HKOS_QEMU)) {
    $qemuPath = $env:HKOS_QEMU
} elseif (Test-Path -LiteralPath 'C:\Program Files\qemu\qemu-system-x86_64.exe') {
    $qemuPath = 'C:\Program Files\qemu\qemu-system-x86_64.exe'
} else {
    $qemuCmd = Get-Command qemu-system-x86_64 -ErrorAction SilentlyContinue
    if ($qemuCmd) { $qemuPath = $qemuCmd.Source }
}

$firmwarePath = if ($env:HKOS_FIRMWARE) { $env:HKOS_FIRMWARE } else { 'C:\Program Files\qemu\share\edk2-x86_64-code.fd' }
$requiredArtifacts = @(
    'target\x86_64-unknown-uefi\debug\hkos-boot.efi',
    'kernel\target\x86_64-unknown-none\debug\hkos-kernel',
    'bios\target\x86_64-unknown-none\debug\hkos-bios',
    'build\initramfs.tar'
)
$missingArtifacts = @()
foreach ($rel in $requiredArtifacts) {
    $full = Join-Path $RepoRoot $rel
    if (-not (Test-Path -LiteralPath $full)) {
        $missingArtifacts += $rel
    }
}

$blockReasons = @()
if (-not $qemuPath) { $blockReasons += 'qemu-system-x86_64 not found' }
if (-not (Test-Path -LiteralPath $firmwarePath)) { $blockReasons += "OVMF firmware not found ($firmwarePath)" }
if ($missingArtifacts.Count -gt 0) { $blockReasons += "missing build artifacts: $($missingArtifacts -join ', ')" }

if ($blockReasons.Count -gt 0) {
    $reason = $blockReasons -join '; '
    $skippedSuites = @()
    foreach ($spec in $suiteSpecs) {
        $useNoBuild = if ($spec.ContainsKey('no_build')) { [bool]$spec.no_build } else { $true }
        $cmdLabel = if ($useNoBuild) {
            "pwsh -NoProfile -ExecutionPolicy Bypass -File $($spec.script) -NoBuild"
        } else {
            "pwsh -NoProfile -ExecutionPolicy Bypass -File $($spec.script)"
        }
        $skippedSuites += [ordered]@{
            name        = $spec.name
            script      = $spec.script
            command     = $cmdLabel
            exit_code   = $null
            duration_ms = 0
            status      = 'BLOCKED_EXTERNAL'
        }
    }
    $report = [ordered]@{
        schema_version = '1.0'
        generated_at   = (Get-Date).ToUniversalTime().ToString('o')
        status         = 'BLOCKED_EXTERNAL'
        reason         = $reason
        qemu_path      = $qemuPath
        firmware_path  = $firmwarePath
        totals         = [ordered]@{
            suites_run     = 0
            suites_passed  = 0
            suites_failed  = 0
            suites_skipped = $suiteSpecs.Count
        }
        suites         = $skippedSuites
    }
    $report | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $reportPath -Encoding UTF8
    Write-Output "Wrote integration report to $reportPath"
    Write-Output "INTEGRATION_TESTS: BLOCKED_EXTERNAL ($reason)"
    exit 0
}

$suites = @()
$suitesPassed = 0
$suitesFailed = 0
$overallExit = 0

foreach ($spec in $suiteSpecs) {
    $scriptPath = Join-Path $RepoRoot $spec.script
    $useNoBuild = if ($spec.ContainsKey('no_build')) { [bool]$spec.no_build } else { $true }
    $cmdLabel = if ($useNoBuild) {
        "pwsh -NoProfile -ExecutionPolicy Bypass -File $($spec.script) -NoBuild"
    } else {
        "pwsh -NoProfile -ExecutionPolicy Bypass -File $($spec.script)"
    }
    Write-Output "=== Running $($spec.script)$(if ($useNoBuild) { ' -NoBuild' }) ==="
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $output = if ($useNoBuild) {
        & pwsh -NoProfile -ExecutionPolicy Bypass -File $scriptPath -NoBuild 2>&1
    } else {
        & pwsh -NoProfile -ExecutionPolicy Bypass -File $scriptPath 2>&1
    }
    $exitCode = $LASTEXITCODE
    $sw.Stop()
    $output | ForEach-Object { Write-Output $_ }

    $suiteStatus = if ($exitCode -eq 0) { 'PASSED' } else { 'FAILED' }
    if ($suiteStatus -eq 'PASSED') {
        $suitesPassed += 1
    } else {
        $suitesFailed += 1
        if ($overallExit -eq 0) {
            $overallExit = if ($exitCode -ne 0) { $exitCode } else { 1 }
        }
    }

    $suites += [ordered]@{
        name        = $spec.name
        script      = $spec.script
        command     = $cmdLabel
        exit_code   = $exitCode
        duration_ms = [int64]$sw.ElapsedMilliseconds
        status      = $suiteStatus
    }
}

$overallStatus = if ($overallExit -eq 0) { 'PASSED' } else { 'FAILED' }
$report = [ordered]@{
    schema_version = '1.0'
    generated_at   = (Get-Date).ToUniversalTime().ToString('o')
    status         = $overallStatus
    qemu_path      = $qemuPath
    firmware_path  = $firmwarePath
    totals         = [ordered]@{
        suites_run     = $suites.Count
        suites_passed  = $suitesPassed
        suites_failed  = $suitesFailed
        suites_skipped = 0
    }
    suites         = $suites
}

$report | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $reportPath -Encoding UTF8
Write-Output "Wrote integration report to $reportPath"

if ($overallExit -ne 0) {
    Write-Output "INTEGRATION_TESTS: FAILED (exit=$overallExit, passed=$suitesPassed, failed=$suitesFailed)"
    exit $overallExit
}

Write-Output "INTEGRATION_TESTS: PASSED (passed=$suitesPassed/$($suites.Count))"
exit 0
