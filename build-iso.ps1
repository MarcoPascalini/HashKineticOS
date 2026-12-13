param([ValidateSet('debug','release')][string]$Profile='release',[switch]$NoBuild,[string]$Version='')
$ErrorActionPreference='Stop'
if ([string]::IsNullOrWhiteSpace($Version)) {
    $vf = Join-Path $PSScriptRoot 'VERSION'
    $Version = if (Test-Path $vf) { (Get-Content -LiteralPath $vf -Raw).Trim() } else { '0.1.0' }
}
if ($Version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+(?:-[A-Za-z0-9.-]+)?$') { throw 'Invalid version' }
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
Push-Location $PSScriptRoot
try {
    if (!$NoBuild) { Build-Hkos $Profile }
    $esp = New-HkosEsp 'esp-iso' $Profile
    $iso = Join-Path $PSScriptRoot "build\HashKineticOS-$Version-live.iso"
    Invoke-Cargo (Join-Path $PSScriptRoot 'tools\mkiso') @('run', '--release', '--', '--esp', $esp, '--output', $iso, '--label', 'HASHKINETICOS', '--uefi', '--verify')
    Get-FileHash -LiteralPath $iso -Algorithm SHA256
} finally { Pop-Location }
