# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# DirectX 11, DXBC shader host, and Suika3 compatibility test runner.
param(
    [switch]$NoBuild,
    [string]$ScreenshotDir = ''
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$probeOut = Join-Path $env:TEMP 'dx_shader_host.exe'

Write-Host '=== 1. Host DXBC / Vulkan ICD shader tests (tools/dx_shader_host.rs) ==='
& rustc --edition 2021 --test (Join-Path $root 'tools\dx_shader_host.rs') -o $probeOut
if ($LASTEXITCODE -ne 0) { throw 'dx_shader_host.rs compilation failed' }
& $probeOut
if ($LASTEXITCODE -ne 0) { throw 'dx_shader_host.rs tests failed' }

Write-Host '=== 2. QEMU DirectX 11 & Suika3 tests (dx11-probe, suika3) ==='
$dxArgs = @{
    Only = @('dx11-probe', 'suika3')
}
if ($NoBuild) { $dxArgs['NoBuild'] = $true }
if ($ScreenshotDir) { $dxArgs['ScreenshotDir'] = $ScreenshotDir }

& (Join-Path $PSScriptRoot 'test-windows-dx-apps.ps1') @dxArgs
if ($LASTEXITCODE -ne 0) { throw 'test-windows-dx-apps.ps1 failed' }

Write-Host 'HKOS_DX_GPU_SUITE_OK'
