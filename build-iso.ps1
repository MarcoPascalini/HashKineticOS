param([ValidateSet('debug','release')][string]$Profile='release',[switch]$NoBuild,[string]$Version='',[string]$BiosImage='')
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
        $biosCandidates = @(
            (Join-Path (Split-Path -Parent $esp) 'hkos-bios.img'),
            (Join-Path (Split-Path -Parent $iso) 'hkos-bios.img'),
            (Join-Path $PSScriptRoot "build\hkos-bios-$Profile.img"),
            (Join-Path $PSScriptRoot 'build\hkos-bios.img'),
            (Join-Path $PSScriptRoot "dist\preview-$Version\hkos-bios.img")
        ) | Select-Object -Unique
        $biosImg = $biosCandidates | Where-Object {
            (Test-Path -LiteralPath $_ -PathType Leaf) -and ((Get-Item -LiteralPath $_).Length -gt 0)
        } | Select-Object -First 1
    }
    $mkisoArgs = @('run', '--release', '--', '--esp', $esp, '--output', $iso, '--label', 'HASHKINETICOS', '--uefi')
    if ($biosImg) { $mkisoArgs += @('--bios', $biosImg) }
    $mkisoArgs += '--verify'
    Invoke-Cargo (Join-Path $PSScriptRoot 'tools\mkiso') $mkisoArgs
    $isoSize = (Get-Item -LiteralPath $iso).Length
    if ($isoSize -gt 4700000000) {
        Remove-Item -LiteralPath $iso -Force -ErrorAction SilentlyContinue
        throw "ISO size $isoSize bytes exceeds the 4,700,000,000-byte single-layer DVD cap."
    }
    Get-FileHash -LiteralPath $iso -Algorithm SHA256
} finally { Pop-Location }
