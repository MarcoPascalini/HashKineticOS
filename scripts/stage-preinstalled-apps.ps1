# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Stage preinstalled Chromium, 64-bit Linux Apache OpenOffice, and Windows/Linux free games into ESP & dvd/.
param(
    [Parameter(Mandatory = $true)][string]$EspDir,
    [string]$FixturesRoot = (Join-Path (Split-Path -Parent $PSScriptRoot) 'build\real-app-fixtures')
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (!(Test-Path -LiteralPath $FixturesRoot) -and (Test-Path -LiteralPath 'K:\MadOS\build\real-app-fixtures')) {
    $FixturesRoot = 'K:\MadOS\build\real-app-fixtures'
}
if (!(Test-Path -LiteralPath $EspDir)) { throw "ESP staging directory not found: $EspDir" }

$appsDir = Join-Path $EspDir 'apps'
$desktopDir = Join-Path $appsDir 'applications'
$gamesDir = Join-Path $appsDir 'games'
$dvdDir = Join-Path $root 'dvd'
New-Item -ItemType Directory -Force -Path $appsDir, $desktopDir, $gamesDir, $dvdDir | Out-Null

# 1. 64-bit Linux Apache OpenOffice 4.1.15 (.desktop + dvd/OPENOFF.ZIP)
@"
[Desktop Entry]
Type=Application
Name=OpenOffice Writer
Comment=Word processor
Exec=/opt/openoffice4/program/swriter
Categories=Office;
Terminal=false
"@ | Set-Content -LiteralPath (Join-Path $desktopDir 'openoffice-writer.desktop') -Encoding Ascii
@"
[Desktop Entry]
Type=Application
Name=OpenOffice Calc
Comment=Spreadsheet
Exec=/opt/openoffice4/program/scalc
Categories=Office;
Terminal=false
"@ | Set-Content -LiteralPath (Join-Path $desktopDir 'openoffice-calc.desktop') -Encoding Ascii
$ooDebs = Join-Path $FixturesRoot 'debian\openoffice-debs'
if (Test-Path -LiteralPath $ooDebs) {
    Compress-Archive -Path (Join-Path $ooDebs '*.deb') -DestinationPath (Join-Path $dvdDir 'OPENOFF.ZIP') -Force
}

# 2. Chromium (.desktop + dvd/CHROMIUM.ZIP)
@"
[Desktop Entry]
Type=Application
Name=Chromium
Comment=Web Browser
Exec=/usr/lib/chromium/chromium --no-sandbox --disable-gpu --disable-dev-shm-usage
Categories=Network;WebBrowser;
Terminal=false
"@ | Set-Content -LiteralPath (Join-Path $desktopDir 'chromium.desktop') -Encoding Ascii
$chrSrc = Join-Path $FixturesRoot 'chromium'
if (Test-Path -LiteralPath $chrSrc) {
    $chrFiles = @(Get-ChildItem -LiteralPath $chrSrc -File -ErrorAction SilentlyContinue)
    if ($chrFiles.Count -gt 0) {
        Compress-Archive -Path $chrFiles.FullName -DestinationPath (Join-Path $dvdDir 'CHROMIUM.ZIP') -Force
    }
}

# 3. Windows & Linux Free Games + Archive Tools (Suika3 + HK Arcade + Debian GUI apps + WinRAR/7z)
$suika = Join-Path $FixturesRoot 'windows\suika3\suika3-win64.exe'
if (Test-Path -LiteralPath $suika) {
    Copy-Item -LiteralPath $suika -Destination (Join-Path $gamesDir 'suika3-win64.exe') -Force
    @"
[Desktop Entry]
Type=Application
Name=Suika3 (Windows Game)
Comment=Free Windows puzzle game
Exec=/mnt/disk0p1/apps/games/suika3-win64.exe
Categories=Game;
Terminal=false
"@ | Set-Content -LiteralPath (Join-Path $desktopDir 'suika3.desktop') -Encoding Ascii
}
$arcade = Join-Path $root 'build\hk-arcade.elf'
if (Test-Path -LiteralPath $arcade) {
    Copy-Item -LiteralPath $arcade -Destination (Join-Path $gamesDir 'hk-arcade.elf') -Force
    @"
[Desktop Entry]
Type=Application
Name=HK Arcade (Linux Wayland)
Comment=Free Linux Wayland arcade game
Exec=/mnt/disk0p1/apps/games/hk-arcade.elf
Categories=Game;
Terminal=false
"@ | Set-Content -LiteralPath (Join-Path $desktopDir 'hk-arcade.desktop') -Encoding Ascii
}
$gameInputs = @()
$debGames = @(Get-ChildItem -Path (Join-Path $FixturesRoot 'debian') -Filter '*.deb' -ErrorAction SilentlyContinue | Where-Object { $_.Name -match '^(x11-apps|galculator|featherpad)_' })
if ($debGames.Count -gt 0) { $gameInputs += @($debGames | ForEach-Object { $_.FullName }) }
foreach ($tool in @('rar_ext\WinRAR.exe', 'rar_ext\UnRAR.exe', 'windows\7zip\7z.exe', 'windows\7zip\7z.dll', 'windows\7zip\7zFM.exe', 'windows\7zip\7-zip.dll', 'windows\7zip\License.txt')) {
    $p = Join-Path $FixturesRoot $tool
    if (Test-Path -LiteralPath $p) { $gameInputs += $p }
}
if ($gameInputs.Count -gt 0) {
    Compress-Archive -Path $gameInputs -DestinationPath (Join-Path $dvdDir 'GAMES.ZIP') -Force
}

# 3b. Pre-extract Windows VLC 3.0.21 Win64 & Windows Winamp into esp/apps/{vlc,winamp}
$vlcZip = Join-Path $FixturesRoot 'windows\vlc\vlc-3.0.21-win64.zip'
$vlcOut = Join-Path $appsDir 'vlc'
if ((Test-Path -LiteralPath $vlcZip) -and !(Test-Path -LiteralPath (Join-Path $vlcOut 'vlc.exe'))) {
    $vlcTmp = Join-Path $appsDir '_vlc_tmp'
    Remove-Item -LiteralPath $vlcTmp -Recurse -Force -ErrorAction SilentlyContinue
    Expand-Archive -LiteralPath $vlcZip -DestinationPath $vlcTmp -Force
    $inner = Get-ChildItem -LiteralPath $vlcTmp -Directory | Select-Object -First 1
    New-Item -ItemType Directory -Force -Path $vlcOut | Out-Null
    if ($inner) {
        Copy-Item -Path (Join-Path $inner.FullName '*') -Destination $vlcOut -Recurse -Force
    }
    Remove-Item -LiteralPath $vlcTmp -Recurse -Force -ErrorAction SilentlyContinue
}
Remove-Item -LiteralPath (Join-Path $vlcOut 'locale'), (Join-Path $vlcOut 'sdk') -Recurse -Force -ErrorAction SilentlyContinue
$winampExe = Join-Path $FixturesRoot 'windows\winamp\Winamp592_10042_final_full_en-us.exe'
$sevenZ = Join-Path $FixturesRoot 'windows\7zip\7z.exe'
$winampOut = Join-Path $appsDir 'winamp'
if ((Test-Path -LiteralPath $winampExe) -and !(Test-Path -LiteralPath (Join-Path $winampOut 'winamp.exe'))) {
    New-Item -ItemType Directory -Force -Path $winampOut | Out-Null
    if (Test-Path -LiteralPath $sevenZ) {
        & $sevenZ x "-o$winampOut" $winampExe -y | Out-Null
    }
    if (!(Test-Path -LiteralPath (Join-Path $winampOut 'winamp.exe'))) {
        Copy-Item -LiteralPath $winampExe -Destination (Join-Path $winampOut 'winamp.exe') -Force
    }
}
$sharedDir = Join-Path $winampOut 'Shared'
if (Test-Path -LiteralPath $sharedDir) {
    Copy-Item -Path (Join-Path $sharedDir '*.dll') -Destination $winampOut -Force -ErrorAction SilentlyContinue
}

# 4. Media, Internet & Chat Debian 12 packages (dvd/MEDIA_APPS.ZIP + .desktop entries)
$stageMedia = Join-Path $PSScriptRoot 'stage-media-apps.ps1'
if (Test-Path -LiteralPath $stageMedia) { & $stageMedia }
foreach ($pair in @(
    @('vlc.desktop', 'VLC Media Player', '/usr/bin/vlc', 'AudioVideo;'),
    @('audacious.desktop', 'Winamp (Audacious)', '/usr/bin/audacious', 'AudioVideo;'),
    @('firefox-esr.desktop', 'Firefox', '/usr/bin/firefox-esr', 'Network;WebBrowser;'),
    @('thunderbird.desktop', 'Thunderbird', '/usr/bin/thunderbird', 'Network;Email;'),
    @('hexchat.desktop', 'mIRC (HexChat)', '/usr/bin/hexchat', 'Network;'),
    @('gimp.desktop', 'GIMP', '/usr/bin/gimp', 'Graphics;'),
    @('vlc-win64.desktop', 'VLC Media Player (Windows)', '/mnt/disk0p1/apps/vlc/vlc.exe', 'AudioVideo;'),
    @('winamp-win.desktop', 'Winamp (Windows)', '/mnt/disk0p1/apps/winamp/winamp.exe', 'AudioVideo;'),
    @('whatsapp.desktop', 'WhatsApp Web', '/usr/lib/chromium/chromium --no-sandbox --disable-gpu --disable-dev-shm-usage https://web.whatsapp.com', 'Network;')
)) {
@"
[Desktop Entry]
Type=Application
Name=$($pair[1])
Exec=$($pair[2])
Categories=$($pair[3])
Terminal=false
"@ | Set-Content -LiteralPath (Join-Path $desktopDir $pair[0]) -Encoding Ascii
}
