param([ValidateSet('debug','release')][string]$Profile='release',[switch]$NoBuild,[string]$Version='',[string]$BiosImage='',[string]$DvdExtras='')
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
    $esp = New-HkosEsp "esp-iso-$Version" $Profile
    $stageApps = Join-Path $PSScriptRoot 'scripts\stage-preinstalled-apps.ps1'
    if (Test-Path -LiteralPath $stageApps) { & $stageApps -EspDir $esp }
    $iso = Join-Path $PSScriptRoot "build\HashKineticOS-$Version-live.iso"
    $biosImg = $null
    if (![string]::IsNullOrWhiteSpace($BiosImage)) {
        if (!(Test-Path -LiteralPath $BiosImage -PathType Leaf)) {
            throw "BIOS image not found: $BiosImage"
        }
        $biosItem = Get-Item -LiteralPath $BiosImage
        if ($biosItem.Length -le 0) {
            throw "BIOS image is empty: $BiosImage"
        }
        $biosImg = $biosItem.FullName
    } else {
        $biosImg = New-HkosBiosImage "hkos-bios-$Profile-$Version" $Profile
    }
    $mkisoArgs = @('run', '--release','--target-dir',(Join-Path $PSScriptRoot 'build/mkiso-target'), '--', '--esp', $esp, '--output', $iso, '--label', 'HASHKINETICOS', '--uefi')
    if ($biosImg) { $mkisoArgs += @('--bios', $biosImg) }
    $mkisoArgs += '--verify'
    Invoke-Cargo (Join-Path $PSScriptRoot 'tools\mkiso') $mkisoArgs
    $dvdArgs = @((Join-Path $PSScriptRoot 'scripts/finalize-dvd.py'),$iso)
    if ($DvdExtras) { $dvdArgs += (Resolve-Path -LiteralPath $DvdExtras).Path }
    & $script:Python @dvdArgs
    if ($LASTEXITCODE -ne 0) { throw 'Optical boot finalization failed' }
    $isoSize = (Get-Item -LiteralPath $iso).Length
    if ($isoSize -gt 4700000000) {
        Remove-Item -LiteralPath $iso -Force -ErrorAction SilentlyContinue
        throw "ISO size $isoSize bytes exceeds the 4,700,000,000-byte single-layer DVD cap."
    }
    Get-FileHash -LiteralPath $iso -Algorithm SHA256
} finally { Pop-Location }
