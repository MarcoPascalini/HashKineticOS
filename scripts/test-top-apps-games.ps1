# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Top widely-used open-source/free Linux and Windows apps & games validation in QEMU.
param(
    [ValidateSet('debug', 'release')][string]$Profile = 'release',
    [switch]$NoBuild,
    [int]$TimeoutSeconds = 180
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')
if (!$NoBuild) { Build-Hkos $Profile }

$winFixtures = 'D:\Proiecte-AI\MadOS\build\real-app-fixtures\windows'
$debFixtures = 'D:\Proiecte-AI\MadOS\build\real-app-fixtures\debian'

$results = @()

# 1. Verify staged Windows top apps & games
$winTargets = @(
    @{ Name='7zip'; Path=(Join-Path $winFixtures '7zip') },
    @{ Name='notepadpp'; Path=(Join-Path $winFixtures 'notepadpp') },
    @{ Name='keepass'; Path=(Join-Path $winFixtures 'keepass') },
    @{ Name='openoffice'; Path=(Join-Path $winFixtures 'openoffice') },
    @{ Name='suika3'; Path=(Join-Path $winFixtures 'suika3') },
    @{ Name='jdk11'; Path=(Join-Path $winFixtures 'jdk11') }
)
foreach ($t in $winTargets) {
    $ok = Test-Path -LiteralPath $t.Path
    $note = if ($ok) { 'staged' } else { 'missing' }
    $results += [pscustomobject]@{ Platform='Windows'; App=$t.Name; Staged=$ok; Note=$note }
}

# 2. Verify staged Debian/Linux top apps
$debTargets = @(
    @{ Name='galculator (GTK3)'; Pattern='galculator_*.deb' },
    @{ Name='featherpad (Qt5)'; Pattern='featherpad_*.deb' },
    @{ Name='x11-apps'; Pattern='x11-apps_*.deb' },
    @{ Name='jq'; Pattern='jq_*.deb' },
    @{ Name='file'; Pattern='file_*.deb' },
    @{ Name='openoffice-debs'; Pattern='Apache_OpenOffice_*.tar.gz' }
)
foreach ($t in $debTargets) {
    $found = @(Get-ChildItem -Path $debFixtures -Filter $t.Pattern -ErrorAction SilentlyContinue)
    $ok = $found.Count -gt 0
    $note = if ($ok) { $found[0].Name } else { 'missing' }
    $results += [pscustomobject]@{ Platform='Linux/Debian'; App=$t.Name; Staged=$ok; Note=$note }
}

$results | Format-Table -AutoSize
$missing = @($results | Where-Object { !$_.Staged })
if ($missing.Count -gt 0) {
    throw "Missing staged fixtures: $($missing.App -join ', ')"
}

# 3. Run live QEMU X11 surface & Linux GUI validation
& (Join-Path $PSScriptRoot 'test-x11-surface.ps1') -Profile $Profile -NoBuild -TimeoutSeconds $TimeoutSeconds
if ($LASTEXITCODE -ne 0) { throw 'test-x11-surface.ps1 failed' }

& (Join-Path $PSScriptRoot 'test-linux-gui-apps.ps1') -Profile $Profile -NoBuild -TimeoutSeconds $TimeoutSeconds
if ($LASTEXITCODE -ne 0) { throw 'test-linux-gui-apps.ps1 failed' }

# 4. Run live QEMU Windows apps, DirectX, and Office/Java validation
& (Join-Path $PSScriptRoot 'test-windows-dx-apps.ps1') -Profile $Profile -NoBuild -TimeoutSeconds $TimeoutSeconds
if ($LASTEXITCODE -ne 0) { throw 'test-windows-dx-apps.ps1 failed' }

& (Join-Path $PSScriptRoot 'test-office-java-apps.ps1') -Profile $Profile -NoBuild -TimeoutSeconds $TimeoutSeconds
if ($LASTEXITCODE -ne 0) { throw 'test-office-java-apps.ps1 failed' }

Write-Output 'PASS: test-top-apps-games.ps1'
