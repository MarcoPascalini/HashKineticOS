# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Stage preinstalled Chromium, Apache OpenOffice, and Windows/Linux free games into ESP & dvd/.
param(
    [Parameter(Mandatory = $true)][string]$EspDir,
    [string]$FixturesRoot = (Join-Path (Split-Path -Parent $PSScriptRoot) 'build\real-app-fixtures')
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (!(Test-Path -LiteralPath $EspDir)) { throw "ESP staging directory not found: $EspDir" }

$appsDir = Join-Path $EspDir 'apps'
$desktopDir = Join-Path $appsDir 'applications'
$gamesDir = Join-Path $appsDir 'games'
$dvdDir = Join-Path $root 'dvd'
New-Item -ItemType Directory -Force -Path $appsDir, $desktopDir, $gamesDir, $dvdDir | Out-Null

# 1. Apache OpenOffice (ESP + dvd/OPENOFF.ZIP)
$ooWin = Join-Path $FixturesRoot 'windows\openoffice'
if (Test-Path -LiteralPath $ooWin) {
    $ooDst = Join-Path $appsDir 'openoffice'
    New-Item -ItemType Directory -Force -Path $ooDst | Out-Null
    Copy-Item -Path (Join-Path $ooWin '*') -Destination $ooDst -Recurse -Force -ErrorAction SilentlyContinue
    @"
[Desktop Entry]
Type=Application
Name=OpenOffice Writer
Comment=Word processor
Exec=/mnt/disk0p1/apps/openoffice/swriter.exe
Categories=Office;
Terminal=false
"@ | Set-Content -LiteralPath (Join-Path $desktopDir 'openoffice-writer.desktop') -Encoding Ascii
    @"
[Desktop Entry]
Type=Application
Name=OpenOffice Calc
Comment=Spreadsheet
Exec=/mnt/disk0p1/apps/openoffice/scalc.exe
Categories=Office;
Terminal=false
"@ | Set-Content -LiteralPath (Join-Path $desktopDir 'openoffice-calc.desktop') -Encoding Ascii
}
$ooDebs = Join-Path $FixturesRoot 'debian\openoffice-debs'
if (Test-Path -LiteralPath $ooDebs) {
    Compress-Archive -Path (Join-Path $ooDebs '*.deb') -DestinationPath (Join-Path $dvdDir 'OPENOFF.ZIP') -Force
}

# 2. Chromium (.desktop + dvd/CHROMIUM.ZIP if staged)
@"
[Desktop Entry]
Type=Application
Name=Chromium
Comment=Web Browser
Exec=/usr/bin/chromium --no-sandbox
Categories=Network;WebBrowser;
Terminal=false
"@ | Set-Content -LiteralPath (Join-Path $desktopDir 'chromium.desktop') -Encoding Ascii
$chrSrc = Join-Path $FixturesRoot 'chromium'
if (Test-Path -LiteralPath $chrSrc) {
    $chrDst = Join-Path $appsDir 'chromium'
    New-Item -ItemType Directory -Force -Path $chrDst | Out-Null
    Copy-Item -Path (Join-Path $chrSrc '*') -Destination $chrDst -Recurse -Force -ErrorAction SilentlyContinue
    Compress-Archive -Path (Join-Path $chrSrc '*') -DestinationPath (Join-Path $dvdDir 'CHROMIUM.ZIP') -Force
}

# 3. Windows & Linux Free Games (Suika3 + HK Arcade + Debian GUI apps in dvd/GAMES.ZIP)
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
$debGames = @(Get-ChildItem -Path (Join-Path $FixturesRoot 'debian') -Filter '*.deb' -ErrorAction SilentlyContinue | Where-Object { $_.Name -match '^(x11-apps|galculator|featherpad)_' })
if ($debGames.Count -gt 0) {
    Compress-Archive -Path $debGames.FullName -DestinationPath (Join-Path $dvdDir 'GAMES.ZIP') -Force
}
