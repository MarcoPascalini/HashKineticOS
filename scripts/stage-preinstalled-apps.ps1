# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Stage preinstalled Chromium and Apache OpenOffice + .desktop entries into an ESP/ISO staging directory.
param(
    [Parameter(Mandatory = $true)][string]$EspDir,
    [string]$FixturesRoot = (Join-Path (Split-Path -Parent $PSScriptRoot) 'build\real-app-fixtures')
)

$ErrorActionPreference = 'Stop'
if (!(Test-Path -LiteralPath $EspDir)) { throw "ESP staging directory not found: $EspDir" }

$appsDir = Join-Path $EspDir 'apps'
$desktopDir = Join-Path $appsDir 'applications'
New-Item -ItemType Directory -Force -Path $appsDir, $desktopDir | Out-Null

# Stage Apache OpenOffice if present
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

# Stage Chromium if present
$chrSrc = Join-Path $FixturesRoot 'chromium'
if (Test-Path -LiteralPath $chrSrc) {
    $chrDst = Join-Path $appsDir 'chromium'
    New-Item -ItemType Directory -Force -Path $chrDst | Out-Null
    Copy-Item -Path (Join-Path $chrSrc '*') -Destination $chrDst -Recurse -Force -ErrorAction SilentlyContinue
    @"
[Desktop Entry]
Type=Application
Name=Chromium
Comment=Web Browser
Exec=/mnt/disk0p1/apps/chromium/chromium --no-sandbox
Categories=Network;WebBrowser;
Terminal=false
"@ | Set-Content -LiteralPath (Join-Path $desktopDir 'chromium.desktop') -Encoding Ascii
}
