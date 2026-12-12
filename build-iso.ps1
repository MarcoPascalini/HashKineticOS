param([ValidateSet('debug','release')][string]$Profile='release',[switch]$NoBuild,[string]$Version='0.1.0')
$ErrorActionPreference='Stop'
if ($Version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+(?:-[A-Za-z0-9.-]+)?$') { throw 'Invalid version' }
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
Push-Location $PSScriptRoot
try {
    if (!$NoBuild) { Build-Hkos $Profile }
    $esp = New-HkosEsp 'esp-iso' $Profile
    $iso = Join-Path $PSScriptRoot "build\HashKineticOS-$Version-live.iso"
    & $script:Cargo run --release --manifest-path (Join-Path $PSScriptRoot 'tools\mkiso\Cargo.toml') -- --esp $esp --output $iso --label HASHKINETICOS --uefi --verify
    if ($LASTEXITCODE -ne 0) { throw 'ISO generation failed' }
    Get-FileHash -LiteralPath $iso -Algorithm SHA256
} finally { Pop-Location }
