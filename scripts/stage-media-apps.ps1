# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Download official Debian 12 (Bookworm) amd64 .deb packages for daily media/internet apps
# and pack them into dvd/MEDIA_APPS.ZIP (cached under build/real-app-fixtures/media-apps/).
param(
    [string]$CacheDir = (Join-Path (Split-Path -Parent $PSScriptRoot) 'build\real-app-fixtures\media-apps'),
    [string]$OutZip = (Join-Path (Split-Path -Parent $PSScriptRoot) 'dvd\MEDIA_APPS.ZIP')
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
New-Item -ItemType Directory -Force -Path $CacheDir, (Split-Path -Parent $OutZip) | Out-Null

$mirror = 'https://deb.debian.org/debian'
$packages = @('vlc', 'vlc-bin', 'firefox-esr', 'thunderbird', 'audacious', 'hexchat', 'gimp', 'gnome-mines')

# Fetch Debian 12 Bookworm Packages.xz once if needed to resolve exact filenames & SHA-256
$idxXz = Join-Path $CacheDir 'Packages.xz'
$idxTxt = Join-Path $CacheDir 'Packages'
if (!(Test-Path -LiteralPath $idxTxt)) {
    Write-Host "Downloading Debian 12 Bookworm amd64 Packages.xz..."
    Invoke-WebRequest -Uri "$mirror/dists/bookworm/main/binary-amd64/Packages.xz" -OutFile $idxXz -UseBasicParsing
    & python -c "import lzma, sys; open(sys.argv[2], 'wb').write(lzma.open(sys.argv[1]).read())" $idxXz $idxTxt
    if ($LASTEXITCODE -ne 0) { throw "Failed to decompress Packages.xz" }
}

$pyResolve = @"
import sys, json
wanted = set(sys.argv[2:])
found = {}
cur = {}
with open(sys.argv[1], 'r', encoding='utf-8', errors='replace') as f:
    for line in f:
        line = line.rstrip('\n')
        if not line:
            pkg = cur.get('Package')
            if pkg in wanted and 'Filename' in cur and 'SHA256' in cur:
                found[pkg] = {'filename': cur['Filename'], 'sha256': cur['SHA256']}
            cur = {}
        elif ': ' in line and not line[0].isspace():
            k, v = line.split(': ', 1)
            cur[k] = v
print(json.dumps(found))
"@
$resolvedJson = & python -c $pyResolve $idxTxt @packages
if ($LASTEXITCODE -ne 0) { throw "Failed to parse Debian Packages index" }
$resolved = $resolvedJson | ConvertFrom-Json

$debFiles = @()
foreach ($pkg in $packages) {
    $entry = $resolved.$pkg
    if (-not $entry) { throw "Package '$pkg' not found in Debian 12 Bookworm index" }
    $rel = $entry.filename
    $expectedSha = $entry.sha256.ToLowerInvariant()
    $leaf = Split-Path -Leaf $rel
    $dest = Join-Path $CacheDir $leaf
    $needDownload = $true
    if (Test-Path -LiteralPath $dest) {
        $actual = (Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($actual -eq $expectedSha) { $needDownload = $false }
    }
    if ($needDownload) {
        Write-Host "Downloading $pkg ($leaf)..."
        Invoke-WebRequest -Uri "$mirror/$rel" -OutFile $dest -UseBasicParsing
        $actual = (Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($actual -ne $expectedSha) {
            Remove-Item -LiteralPath $dest -Force -ErrorAction SilentlyContinue
            throw "SHA256 mismatch for $leaf (expected $expectedSha, got $actual)"
        }
    }
    $debFiles += $dest
}

Compress-Archive -Path $debFiles -DestinationPath $OutZip -Force
Write-Host "Staged $($debFiles.Count) Debian 12 media/internet packages into $OutZip"

# Windows VLC 3.0.21 Win64 + Windows Winamp -> dvd/WIN_APPS.ZIP
$winRoot = Join-Path $root 'build\real-app-fixtures\windows'
$vlcDir = Join-Path $winRoot 'vlc'
$winampDir = Join-Path $winRoot 'winamp'
$winOutZip = Join-Path $root 'dvd\WIN_APPS.ZIP'
New-Item -ItemType Directory -Force -Path $vlcDir, $winampDir | Out-Null

$vlcZip = Join-Path $vlcDir 'vlc-3.0.21-win64.zip'
$vlcShaUrl = 'https://download.videolan.org/pub/videolan/vlc/3.0.21/win64/vlc-3.0.21-win64.zip.sha256'
$vlcUrl = 'https://download.videolan.org/pub/videolan/vlc/3.0.21/win64/vlc-3.0.21-win64.zip'
if (!(Test-Path -LiteralPath $vlcZip)) {
    Write-Host "Downloading Windows VLC 3.0.21 Win64..."
    Invoke-WebRequest -Uri $vlcUrl -OutFile $vlcZip -UseBasicParsing
    $shaResp = (Invoke-WebRequest -Uri $vlcShaUrl -UseBasicParsing).Content
    $shaText = if ($shaResp -is [byte[]]) { [System.Text.Encoding]::ASCII.GetString($shaResp) } else { [string]$shaResp }
    $shaLine = $shaText.Trim().Split()[0].ToLowerInvariant()
    $actual = (Get-FileHash -LiteralPath $vlcZip -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($shaLine -match '^[0-9a-f]{64}$' -and $actual -ne $shaLine) {
        Remove-Item -LiteralPath $vlcZip -Force -ErrorAction SilentlyContinue
        throw "SHA256 mismatch for vlc-3.0.21-win64.zip (expected $shaLine, got $actual)"
    }
}

$winampExe = Join-Path $winampDir 'Winamp592_10042_final_full_en-us.exe'
if (!(Test-Path -LiteralPath $winampExe)) {
    Write-Host "Downloading Windows Winamp..."
    $downloaded = $false
    foreach ($u in @(
        'https://download.winamp.com/winamp/Winamp592_10042_final_full_en-us.exe',
        'https://download.nullsoft.com/winamp/client/winamp58_3660_beta_full_en-us.exe'
    )) {
        try {
            Invoke-WebRequest -Uri $u -OutFile $winampExe -UseBasicParsing
            $bytes = [System.IO.File]::ReadAllBytes($winampExe)
            if ($bytes.Length -gt 1048576 -and $bytes[0] -eq 0x4D -and $bytes[1] -eq 0x5A) {
                $downloaded = $true
                break
            }
            Remove-Item -LiteralPath $winampExe -Force -ErrorAction SilentlyContinue
        } catch {
            Remove-Item -LiteralPath $winampExe -Force -ErrorAction SilentlyContinue
        }
    }
    if (-not $downloaded) { throw "Failed to download valid Windows Winamp installer" }
}

Compress-Archive -Path $vlcZip, $winampExe -DestinationPath $winOutZip -Force
Write-Host "Staged Windows VLC & Winamp into $winOutZip"
