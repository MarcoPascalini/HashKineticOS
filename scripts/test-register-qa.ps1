# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Portable Windows PowerShell 5.1 Cross-ABI & Register Qualification runner.
# Runs Windows-first, .NET (Runtime/WinForms/WPF), DX11/DXBC shader, and Linux/Wayland suites
# and writes a machine-readable qualification ledger to docs/hkos-ui/reports/ui/register-qa/summary.json.
param(
    [ValidateSet('debug', 'release')][string]$Profile = 'release',
    [switch]$NoBuild,
    [int]$TimeoutSeconds = 200,
    [switch]$IncludeDotNetHost,
    [string]$OutputPath = ''
)

. (Join-Path $PSScriptRoot 'hkos.ps1')

if (!$NoBuild) {
    Build-Hkos $Profile
}

$fixturesDir = Join-Path $script:Root 'build\real-app-fixtures'
if (!(Test-Path -LiteralPath $fixturesDir)) {
    New-Item -ItemType Directory -Force -Path $fixturesDir | Out-Null
}

$reportDir = if ($OutputPath) { Split-Path -Parent $OutputPath } else { Join-Path $script:Root 'docs\hkos-ui\reports\ui\register-qa' }
$summaryFile = if ($OutputPath) { $OutputPath } else { Join-Path $reportDir 'summary.json' }
New-Item -ItemType Directory -Force -Path $reportDir | Out-Null

$suites = @()

function Invoke-QaSuite {
    param(
        [string]$Id,
        [string]$Category,
        [string]$CommandLabel,
        [scriptblock]$Action
    )
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $status = 'PASS'
    $detail = ''
    try {
        $global:LASTEXITCODE = 0
        & $Action | Out-Host
        if ($LASTEXITCODE -and $LASTEXITCODE -ne 0) {
            $status = 'FAIL'
            $detail = "Non-zero exit code: $LASTEXITCODE"
        } else {
            $detail = 'Passed'
        }
    } catch {
        $status = 'FAIL'
        $detail = $_.Exception.Message
    }
    $sw.Stop()
    return [ordered]@{
        id = $Id
        category = $Category
        command = $CommandLabel
        status = $status
        duration_sec = [math]::Round($sw.Elapsed.TotalSeconds, 2)
        detail = $detail
    }
}

function New-BlockedSuite {
    param(
        [string]$Id,
        [string]$Category,
        [string]$CommandLabel,
        [string]$Reason
    )
    return [ordered]@{
        id = $Id
        category = $Category
        command = $CommandLabel
        status = 'BLOCKED_EXTERNAL'
        duration_sec = 0.0
        detail = $Reason
    }
}

# 1. DX11 / DXBC host shader rasterization test (tools/dx_shader_host.rs)
$suites += Invoke-QaSuite -Id 'dx-shader-host' -Category 'DX11' -CommandLabel 'rustc --test tools/dx_shader_host.rs' -Action {
    $exe = Join-Path $script:Root 'build\dx_shader_host.exe'
    & rustc --edition 2021 --test (Join-Path $script:Root 'tools\dx_shader_host.rs') -o $exe
    if ($LASTEXITCODE -ne 0) { throw "dx_shader_host compile failed ($LASTEXITCODE)" }
    & $exe
    if ($LASTEXITCODE -ne 0) { throw "dx_shader_host tests failed ($LASTEXITCODE)" }
}

# 2. Core cross-ABI E2E (Win64 PE32+, Win32 PE32 WOW64, Linux ELF64)
$suites += Invoke-QaSuite -Id 'compat-e2e' -Category 'Cross-ABI' -CommandLabel "test-compat-e2e.ps1 -Profile $Profile -NoBuild" -Action {
    & (Join-Path $script:Root 'test-compat-e2e.ps1') -Profile $Profile -NoBuild -TimeoutSeconds $TimeoutSeconds
}

# 3. Foreign GUI surfaces (MSVC PE32 GDI + Rust no_std Wayland SHM)
$suites += Invoke-QaSuite -Id 'foreign-surfaces' -Category 'Cross-ABI-GUI' -CommandLabel "scripts/test-foreign-surfaces.ps1 -Profile $Profile -NoBuild" -Action {
    & (Join-Path $script:Root 'scripts\test-foreign-surfaces.ps1') -Profile $Profile -NoBuild
}

# 4. .NET Runtime probe (.NET 8 + .NET Framework 4.x)
$hasNet8Sdk = $null -ne (Get-ChildItem "$env:ProgramFiles\dotnet\sdk\8.*" -Directory -ErrorAction SilentlyContinue | Select-Object -First 1)
$hasFxCsc = Test-Path -LiteralPath "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
if ($hasNet8Sdk -and $hasFxCsc) {
    $suites += Invoke-QaSuite -Id 'real-apps-runtime' -Category 'DotNet' -CommandLabel "test-real-apps.ps1 -Runtime -Profile $Profile -NoBuild" -Action {
        & (Join-Path $script:Root 'test-real-apps.ps1') -Runtime -Profile $Profile -NoBuild -TimeoutSeconds $TimeoutSeconds
    }
} else {
    $suites += New-BlockedSuite -Id 'real-apps-runtime' -Category 'DotNet' -CommandLabel "test-real-apps.ps1 -Runtime -Profile $Profile -NoBuild" -Reason 'Missing .NET 8 SDK or .NET Framework 4.x csc.exe on host'
}

# 5. WinForms modal dialog probe
if ($hasFxCsc) {
    $suites += Invoke-QaSuite -Id 'real-apps-forms' -Category 'DotNet-WinForms' -CommandLabel "test-real-apps.ps1 -Forms -Profile $Profile -NoBuild" -Action {
        & (Join-Path $script:Root 'test-real-apps.ps1') -Forms -Profile $Profile -NoBuild -TimeoutSeconds $TimeoutSeconds
    }
} else {
    $suites += New-BlockedSuite -Id 'real-apps-forms' -Category 'DotNet-WinForms' -CommandLabel "test-real-apps.ps1 -Forms -Profile $Profile -NoBuild" -Reason 'Missing .NET Framework 4.x csc.exe on host'
}

# 6. WPF modal dialog probe
if ($hasFxCsc) {
    $suites += Invoke-QaSuite -Id 'real-apps-wpf' -Category 'DotNet-WPF' -CommandLabel "test-real-apps.ps1 -Wpf -Profile $Profile -NoBuild" -Action {
        & (Join-Path $script:Root 'test-real-apps.ps1') -Wpf -Profile $Profile -NoBuild -TimeoutSeconds $TimeoutSeconds
    }
} else {
    $suites += New-BlockedSuite -Id 'real-apps-wpf' -Category 'DotNet-WPF' -CommandLabel "test-real-apps.ps1 -Wpf -Profile $Profile -NoBuild" -Reason 'Missing .NET Framework 4.x csc.exe on host'
}

# 7. WindowsStages (menu.exe, Rar.exe, UnRAR.exe, SumSquares.exe, ByteScan.exe, dx11_probe)
$winStageFixtures = @(
    (Join-Path $fixturesDir 'rar_ext\Rar.exe'),
    (Join-Path $fixturesDir 'rar_ext\UnRAR.exe')
)
$missingWin = @($winStageFixtures | Where-Object { !(Test-Path -LiteralPath $_) })
if ($missingWin.Count -eq 0 -and $hasFxCsc) {
    $suites += Invoke-QaSuite -Id 'real-apps-windows-stages' -Category 'Windows-First' -CommandLabel "test-real-apps.ps1 -WindowsStages -Profile $Profile -NoBuild" -Action {
        & (Join-Path $script:Root 'test-real-apps.ps1') -WindowsStages -Profile $Profile -NoBuild -TimeoutSeconds $TimeoutSeconds
    }
} else {
    $suites += New-BlockedSuite -Id 'real-apps-windows-stages' -Category 'Windows-First' -CommandLabel "test-real-apps.ps1 -WindowsStages -Profile $Profile -NoBuild" -Reason ("Missing external fixtures: " + (($missingWin | ForEach-Object { Split-Path -Leaf $_ }) -join ', '))
}

# 8. LinuxOnly (busybox, hello.elf, ld-linux-x86-64.so.2, libc.so.6)
$linuxFixtures = @(
    (Join-Path $fixturesDir 'busybox'),
    (Join-Path $fixturesDir 'hello.elf'),
    (Join-Path $fixturesDir 'ld-linux-x86-64.so.2'),
    (Join-Path $fixturesDir 'libc.so.6')
)
$missingLin = @($linuxFixtures | Where-Object { !(Test-Path -LiteralPath $_) })
if ($missingLin.Count -eq 0) {
    $suites += Invoke-QaSuite -Id 'real-apps-linux-only' -Category 'Linux' -CommandLabel "test-real-apps.ps1 -LinuxOnly -Profile $Profile -NoBuild" -Action {
        & (Join-Path $script:Root 'test-real-apps.ps1') -LinuxOnly -Profile $Profile -NoBuild -TimeoutSeconds $TimeoutSeconds
    }
} else {
    $suites += New-BlockedSuite -Id 'real-apps-linux-only' -Category 'Linux' -CommandLabel "test-real-apps.ps1 -LinuxOnly -Profile $Profile -NoBuild" -Reason ("Missing external fixtures: " + (($missingLin | ForEach-Object { Split-Path -Leaf $_ }) -join ', '))
}

# 9. Optional Microsoft .NET host diagnostic probe (HKUX-04-20)
if ($IncludeDotNetHost) {
    $suites += Invoke-QaSuite -Id 'dotnet-host-probe' -Category 'DotNet-Host-Diagnostic' -CommandLabel "scripts/test-dotnet-host.ps1 -Profile $Profile" -Action {
        & (Join-Path $script:Root 'scripts\test-dotnet-host.ps1') -Profile $Profile -TimeoutSeconds $TimeoutSeconds
    }
}

$suiteMap = @{}
foreach ($s in $suites) { $suiteMap[$s.id] = $s }

function Get-SuiteStatus([string]$Id) {
    if ($suiteMap.ContainsKey($Id)) { return $suiteMap[$Id].status }
    return 'NOT_RUN'
}

$winStagesSt = Get-SuiteStatus 'real-apps-windows-stages'
$compatSt = Get-SuiteStatus 'compat-e2e'
$foreignSt = Get-SuiteStatus 'foreign-surfaces'
$runtimeSt = Get-SuiteStatus 'real-apps-runtime'
$formsSt = Get-SuiteStatus 'real-apps-forms'
$wpfSt = Get-SuiteStatus 'real-apps-wpf'
$dxHostSt = Get-SuiteStatus 'dx-shader-host'
$linSt = Get-SuiteStatus 'real-apps-linux-only'

$tickets = [ordered]@{
    'WIN-QA-01' = [ordered]@{
        title = 'WinRAR and 7-Zip'
        status = if ($winStagesSt -eq 'PASS') { 'PARTIAL_VERIFIED' } elseif ($winStagesSt -eq 'FAIL') { 'FAIL' } else { 'BLOCKED_EXTERNAL' }
        evidence_suites = @('real-apps-windows-stages', 'compat-e2e', 'foreign-surfaces')
        notes = if ($winStagesSt -eq 'PASS') { 'Rar.exe/UnRAR.exe CLI stages passed in QEMU; interactive 7-Zip/WinRAR GUI archive fixtures remain external.' } else { 'External WinRAR/7-Zip binaries not present in build/real-app-fixtures; PE32/PE64 baseline covered by compat-e2e and foreign-surfaces.' }
    }
    'WIN-QA-02' = [ordered]@{
        title = 'Notepad++'
        status = 'BLOCKED_EXTERNAL'
        evidence_suites = @('compat-e2e', 'foreign-surfaces')
        notes = "Third-party Notepad++ PE32/PE32+ binaries are not bundled; Win32 PE32 GUI + PE64 baseline is $compatSt/$foreignSt."
    }
    'NET-QA-01' = [ordered]@{
        title = 'KeePass WinForms'
        status = if ($formsSt -eq 'PASS' -and $runtimeSt -eq 'PASS') { 'PARTIAL_VERIFIED' } elseif ($formsSt -eq 'FAIL' -or $runtimeSt -eq 'FAIL') { 'FAIL' } else { 'BLOCKED_EXTERNAL' }
        evidence_suites = @('real-apps-forms', 'real-apps-runtime')
        notes = "WinForms modal dialog probe=$formsSt, CLR runtime probe=$runtimeSt; third-party KeePass vault fixture not bundled."
    }
    'NET-QA-02' = [ordered]@{
        title = 'ILSpy WPF'
        status = if ($wpfSt -eq 'PASS' -and $runtimeSt -eq 'PASS') { 'PARTIAL_VERIFIED' } elseif ($wpfSt -eq 'FAIL' -or $runtimeSt -eq 'FAIL') { 'FAIL' } else { 'BLOCKED_EXTERNAL' }
        evidence_suites = @('real-apps-wpf', 'real-apps-runtime')
        notes = "WPF modal dialog probe=$wpfSt, CLR runtime probe=$runtimeSt; third-party ILSpy assembly fixture not bundled."
    }
    'NET-QA-03' = [ordered]@{
        title = 'PowerShell 7'
        status = 'BLOCKED_EXTERNAL'
        evidence_suites = @('real-apps-runtime')
        notes = 'Unmodified PowerShell 7 / upstream CoreCLR runtime bundle not staged; built-in CLR runtime probe covers ECMA-335 subset.'
    }
    'DX-QA-01' = [ordered]@{
        title = 'Direct3D reference scenes'
        status = if ($dxHostSt -eq 'PASS' -and $winStagesSt -eq 'PASS') { 'PARTIAL_VERIFIED' } elseif ($dxHostSt -eq 'FAIL' -or $winStagesSt -eq 'FAIL') { 'FAIL' } elseif ($dxHostSt -eq 'PASS') { 'PARTIAL_HOST_VERIFIED' } else { 'BLOCKED_EXTERNAL' }
        evidence_suites = @('dx-shader-host', 'real-apps-windows-stages')
        notes = "DXBC VS/PS + D3D11 software rasterizer host test=$dxHostSt, QEMU dx11_probe (via WindowsStages)=$winStagesSt; D3D9/D3D10 and physical GPU device-loss remain open."
    }
    'LIN-QA-01' = [ordered]@{
        title = 'BusyBox, nano and mc'
        status = if ($linSt -eq 'PASS' -and $compatSt -eq 'PASS') { 'PARTIAL_VERIFIED' } elseif ($linSt -eq 'FAIL' -or $compatSt -eq 'FAIL') { 'FAIL' } else { 'BLOCKED_EXTERNAL' }
        evidence_suites = @('real-apps-linux-only', 'compat-e2e', 'foreign-surfaces')
        notes = "LinuxOnly (busybox+glibc)=$linSt, compat-e2e ELF64=$compatSt, Wayland SHM=$foreignSt; interactive Debian nano/mc fixtures not bundled."
    }
    'LIN-QA-02' = [ordered]@{
        title = 'Mousepad and Thunar'
        status = 'BLOCKED_EXTERNAL'
        evidence_suites = @('foreign-surfaces')
        notes = 'Requires staged Debian GTK3/X11/Wayland GUI binaries.'
    }
    'LIN-QA-03' = [ordered]@{
        title = 'Kate and Qt'
        status = 'BLOCKED_EXTERNAL'
        evidence_suites = @('foreign-surfaces')
        notes = 'Requires staged Debian Qt/KDE GUI binaries.'
    }
    'HW-QA-01' = [ordered]@{
        title = 'USB hubs and HID'
        status = 'NOT_RUN'
        evidence_suites = @()
        notes = 'Requires physical nested USB hub and HID hardware for 50-cycle hotplug/sleep qualification.'
    }
    'UX-QA-03' = [ordered]@{
        title = 'Device setup experience'
        status = 'NOT_RUN'
        evidence_suites = @()
        notes = 'Unit-tested via DeviceSetupManager (HK-18-03..07) and OnlineDriverUpdateManager (HK-18-08); live physical hotplug UI run pending.'
    }
    'WIN-QA-03' = [ordered]@{
        title = 'LibreOffice and VLC'
        status = 'BLOCKED_EXTERNAL'
        evidence_suites = @()
        notes = 'Third-party LibreOffice and VLC binaries not bundled.'
    }
    'DX-QA-02' = [ordered]@{
        title = 'Direct3D 12 workload'
        status = 'BLOCKED_EXTERNAL'
        evidence_suites = @()
        notes = 'Requires licensed D3D12 game build and hardware GPU.'
    }
    'GAME-QA-01' = [ordered]@{
        title = 'OpenTTD and SuperTuxKart'
        status = 'BLOCKED_EXTERNAL'
        evidence_suites = @()
        notes = 'Third-party Windows/Linux game builds not bundled.'
    }
    'GAME-QA-02' = [ordered]@{
        title = 'Xonotic and 0 A.D.'
        status = 'BLOCKED_EXTERNAL'
        evidence_suites = @()
        notes = 'Third-party game builds not bundled.'
    }
    'HKUX-02-13' = [ordered]@{
        title = 'Hardware/GPU DX11 & Vulkan surface integration'
        status = if ($dxHostSt -eq 'PASS') { 'PARTIAL' } else { 'FAIL' }
        evidence_suites = @('dx-shader-host', 'real-apps-windows-stages')
        notes = "DXBC shader decode + D3D11 software rasterizer=$dxHostSt; live physical GPU acceleration remains BLOCKED_EXTERNAL."
    }
    'HKUX-04-20' = [ordered]@{
        title = '.NET / WinForms / WPF cross-ABI qualification'
        status = if ($runtimeSt -eq 'PASS' -and $formsSt -eq 'PASS' -and $wpfSt -eq 'PASS') { 'PARTIAL_VERIFIED' } elseif ($runtimeSt -eq 'FAIL' -or $formsSt -eq 'FAIL' -or $wpfSt -eq 'FAIL') { 'FAIL' } else { 'BLOCKED_EXTERNAL' }
        evidence_suites = @('real-apps-runtime', 'real-apps-forms', 'real-apps-wpf')
        notes = "Runtime=$runtimeSt, WinForms=$formsSt, WPF=$wpfSt; upstream Microsoft dotnet.exe hostfxr diagnostic remains separate."
    }
}

$passedCount = @($suites | Where-Object { $_.status -eq 'PASS' }).Count
$failedCount = @($suites | Where-Object { $_.status -eq 'FAIL' }).Count
$blockedCount = @($suites | Where-Object { $_.status -eq 'BLOCKED_EXTERNAL' }).Count

$summary = [ordered]@{
    schema_version = 1
    generated_utc = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
    profile = $Profile
    git_head = (& git -C $script:Root rev-parse --short HEAD 2>$null)
    counts = [ordered]@{
        suites_total = $suites.Count
        suites_passed = $passedCount
        suites_failed = $failedCount
        suites_blocked_external = $blockedCount
    }
    suites = $suites
    tickets = $tickets
}

$json = $summary | ConvertTo-Json -Depth 6
[System.IO.File]::WriteAllText($summaryFile, $json + "`n", [System.Text.UTF8Encoding]::new($false))
Write-Host "Register QA ledger written to: $summaryFile (PASS=$passedCount FAIL=$failedCount BLOCKED_EXTERNAL=$blockedCount)"

if ($failedCount -gt 0) {
    throw "Register QA runner had $failedCount failing suite(s). See $summaryFile"
}
