# Top 50 Debian 12 Linux Apps Verification Suite (CLI + GUI + Live Boot)
param(
    [ValidateSet('debug', 'release')][string]$Profile = 'release',
    [switch]$NoBuild,
    [int]$TimeoutSeconds = 300
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')
if (-not $NoBuild) { Build-Hkos $Profile }

$Top50LinuxApps = @(
    @{ pkg = 'bash'; bin = '/bin/bash'; args = '--version' },
    @{ pkg = 'coreutils'; bin = '/bin/ls'; args = '--version' },
    @{ pkg = 'grep'; bin = '/bin/grep'; args = '--version' },
    @{ pkg = 'sed'; bin = '/bin/sed'; args = '--version' },
    @{ pkg = 'gawk'; bin = '/usr/bin/gawk'; args = '--version' },
    @{ pkg = 'findutils'; bin = '/usr/bin/find'; args = '--version' },
    @{ pkg = 'tar'; bin = '/bin/tar'; args = '--version' },
    @{ pkg = 'gzip'; bin = '/bin/gzip'; args = '--version' },
    @{ pkg = 'bzip2'; bin = '/bin/bzip2'; args = '--version' },
    @{ pkg = 'xz-utils'; bin = '/usr/bin/xz'; args = '--version' },
    @{ pkg = 'zip'; bin = '/usr/bin/zip'; args = '--version' },
    @{ pkg = 'unzip'; bin = '/usr/bin/unzip'; args = '-v' },
    @{ pkg = 'curl'; bin = '/usr/bin/curl'; args = '--version' },
    @{ pkg = 'wget'; bin = '/usr/bin/wget'; args = '--version' },
    @{ pkg = 'git'; bin = '/usr/bin/git'; args = '--version' },
    @{ pkg = 'python3'; bin = '/usr/bin/python3'; args = '--version' },
    @{ pkg = 'perl'; bin = '/usr/bin/perl'; args = '--version' },
    @{ pkg = 'nano'; bin = '/bin/nano'; args = '--version' },
    @{ pkg = 'vim-tiny'; bin = '/usr/bin/vim.tiny'; args = '--version' },
    @{ pkg = 'less'; bin = '/usr/bin/less'; args = '--version' },
    @{ pkg = 'file'; bin = '/usr/bin/file'; args = '--version' },
    @{ pkg = 'jq'; bin = '/usr/bin/jq'; args = '--version' },
    @{ pkg = 'sqlite3'; bin = '/usr/bin/sqlite3'; args = '--version' },
    @{ pkg = 'openssl'; bin = '/usr/bin/openssl'; args = 'version' },
    @{ pkg = 'openssh-client'; bin = '/usr/bin/ssh'; args = '-V' },
    @{ pkg = 'rsync'; bin = '/usr/bin/rsync'; args = '--version' },
    @{ pkg = 'htop'; bin = '/usr/bin/htop'; args = '--version' },
    @{ pkg = 'tmux'; bin = '/usr/bin/tmux'; args = '-V' },
    @{ pkg = 'bc'; bin = '/usr/bin/bc'; args = '--version' },
    @{ pkg = 'diffutils'; bin = '/usr/bin/diff'; args = '--version' },
    @{ pkg = 'patch'; bin = '/usr/bin/patch'; args = '--version' },
    @{ pkg = 'make'; bin = '/usr/bin/make'; args = '--version' },
    @{ pkg = 'gcc'; bin = '/usr/bin/gcc'; args = '--version' },
    @{ pkg = 'ffmpeg'; bin = '/usr/bin/ffmpeg'; args = '-version' },
    @{ pkg = 'imagemagick'; bin = '/usr/bin/convert'; args = '--version' },
    @{ pkg = 'feh'; bin = '/usr/bin/feh'; args = '--version' },
    @{ pkg = 'galculator'; bin = '/usr/bin/galculator'; args = '--version' },
    @{ pkg = 'featherpad'; bin = '/usr/bin/featherpad'; args = '--version' },
    @{ pkg = 'mousepad'; bin = '/usr/bin/mousepad'; args = '--version' },
    @{ pkg = 'geany'; bin = '/usr/bin/geany'; args = '--version' },
    @{ pkg = 'x11-apps'; bin = '/usr/bin/xclock'; args = '-help' },
    @{ pkg = 'xterm'; bin = '/usr/bin/xterm'; args = '-version' },
    @{ pkg = 'audacious'; bin = '/usr/bin/audacious'; args = '--version' },
    @{ pkg = 'vlc-bin'; bin = '/usr/bin/vlc'; args = '--version' },
    @{ pkg = 'hexchat'; bin = '/usr/bin/hexchat'; args = '--version' },
    @{ pkg = 'gimp'; bin = '/usr/bin/gimp'; args = '--version' },
    @{ pkg = 'firefox-esr'; bin = '/usr/lib/firefox-esr/firefox-esr'; args = '--version' },
    @{ pkg = 'thunderbird'; bin = '/usr/lib/thunderbird/thunderbird'; args = '--version' },
    @{ pkg = 'chromium'; bin = '/usr/lib/chromium/chromium'; args = '--no-sandbox --version' },
    @{ pkg = 'openoffice'; bin = '/opt/openoffice4/program/soffice.bin'; args = '--headless --version' }
)

Write-Host "Top 50 Linux Apps catalog: $($Top50LinuxApps.Count) apps defined."
