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
    $biosCandidates = @(
        (Join-Path $PSScriptRoot "build\hkos-bios-$Profile.img"),
        (Join-Path $PSScriptRoot 'build\hkos-bios.img'),
        (Join-Path $PSScriptRoot "dist\preview-$Version\hkos-bios.img")
    )
    $biosImg = $biosCandidates | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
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
