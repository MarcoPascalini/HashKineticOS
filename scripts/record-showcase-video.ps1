# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Record a 30-60 second MP4 showcase video of HashKineticOS booting in QEMU and running
# Desktop, Start Menu, Explorer, and simultaneous Windows PE32 + Linux Wayland apps side-by-side.
param(
    [ValidateSet('debug', 'release')][string]$Profile = 'release',
    [switch]$NoBuild,
    [int]$TimeoutSeconds = 240,
    [string]$OutMp4 = ''
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')
if (!$NoBuild) { Build-Hkos $Profile }

$ffmpeg = 'C:\Program Files\DownloadHelper CoApp\ffmpeg.exe'
if (!(Test-Path -LiteralPath $ffmpeg)) { throw "ffmpeg.exe not found at $ffmpeg" }
if (!$OutMp4) { $OutMp4 = Join-Path $script:Root 'docs\tour\hkos-showcase.mp4' }
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $OutMp4) | Out-Null

# Reuse mixed-desktop fixtures (GUI32.EXE + WAYPROBE.ELF)
$gui32Exe = Join-Path $script:Root 'build\mixed-gui32.exe'
$wayElf = Join-Path $script:Root 'build\mixed-wayprobe.elf'
$disk = Join-Path $script:Root 'build\mixed-desktop-disk.img'
if (!(Test-Path -LiteralPath $disk)) {
    & (Join-Path $PSScriptRoot 'test-mixed-desktop.ps1') -Profile $Profile -NoBuild
}

$framesDir = Join-Path $env:TEMP 'hkos-showcase-frames'
Remove-Item -LiteralPath $framesDir -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $framesDir | Out-Null

$esp = New-HkosEsp 'showcase-esp' $Profile
$port = Get-FreePort
$mon = Get-FreePort
$qArgs = Get-QemuArgs $esp 1536 4 $disk -Net -CpuModel max
$qArgs += @('-display', 'none', '-serial', "tcp:127.0.0.1:$port,server=on,wait=on", '-monitor', "tcp:127.0.0.1:$mon,server=on,wait=off")

$err = Join-Path $script:Root 'build\showcase-qemu-err.log'
$sp = @{ FilePath = $script:Qemu; ArgumentList = $qArgs; PassThru = $true; RedirectStandardError = $err }
if (($PSVersionTable.PSEdition -eq 'Desktop') -or $IsWindows) { $sp.WindowStyle = 'Hidden' }
$proc = Start-Process @sp
$client = $null
$frameIdx = 0

function Send-Serial($s, [string]$cmd) {
    $b = [System.Text.Encoding]::ASCII.GetBytes("$cmd`n")
    $s.Write($b, 0, $b.Length)
    $s.Flush()
}
function Capture-Frame([int]$count = 1, [int]$delayMs = 450) {
    for ($i = 0; $i -lt $count; $i++) {
        $ppm = Join-Path $framesDir ("frame_{0:D4}.ppm" -f $script:frameIdx)
        Invoke-HkosMonitor $mon @("screendump $ppm")
        if (Test-Path -LiteralPath $ppm) { $script:frameIdx++ }
        Start-Sleep -Milliseconds $delayMs
    }
}

try {
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while (-not $client -and (Get-Date) -lt $deadline) {
        try { $client = [System.Net.Sockets.TcpClient]::new('127.0.0.1', $port) } catch { Start-Sleep -Milliseconds 150 }
    }
    if (-not $client) { throw "Could not connect to QEMU serial port" }
    $stream = $client.GetStream()
    $buf = New-Object byte[] 65536
    $sb = [System.Text.StringBuilder]::new()
    $loggedIn = $false

    while ((Get-Date) -lt $deadline -and -not $loggedIn) {
        while ($stream.DataAvailable) {
            $n = $stream.Read($buf, 0, $buf.Length)
            if ($n -gt 0) { [void]$sb.Append([System.Text.Encoding]::ASCII.GetString($buf, 0, $n)) }
        }
        $out = $sb.ToString()
        if ($out -match 'HKOS_BOOT_STAGE|HKOS_LOGIN_READY') { Capture-Frame 1 400 }
        if ($out -match 'HKOS_LOGIN_READY' -and $out -notmatch 'HKOS_LOGIN_OK') {
            Invoke-HkosMonitor $mon @('sendkey ret', 'sendkey h', 'sendkey k', 'sendkey o', 'sendkey s', 'sendkey ret')
            Start-Sleep -Seconds 2
        }
        if ($out -match 'HKOS_LOGIN_OK') { $loggedIn = $true }
    }
    if (!$loggedIn) { throw "Login timed out during showcase capture" }

    # Desktop + Start Menu
    Capture-Frame 6 400
    Invoke-HkosMonitor $mon @('sendkey meta_l')
    Capture-Frame 5 400
    Invoke-HkosMonitor $mon @('sendkey esc')
    Capture-Frame 3 400

    # Explorer Quick Access & Thumbnails
    Invoke-HkosMonitor $mon @('sendkey meta_l-e')
    Capture-Frame 6 450
    Invoke-HkosMonitor $mon @('sendkey alt-f4')
    Capture-Frame 3 400

    # Side-by-side Windows PE32 + Linux Wayland apps
    Send-Serial $stream "run /mnt/disk1p1/GUI32.EXE &"
    Capture-Frame 6 450
    Send-Serial $stream "run /mnt/disk1p1/WAYPROBE.ELF &"
    Capture-Frame 10 450

    # Accessibility OSK & Smart Hub
    Invoke-HkosMonitor $mon @('sendkey f8')
    Capture-Frame 4 450
    Invoke-HkosMonitor $mon @('sendkey esc')
    Capture-Frame 2 400
} finally {
    if ($client) { $client.Dispose() }
    if ($proc -and -not $proc.HasExited) { $proc.Kill() }
}

if ($frameIdx -lt 20) { throw "Too few frames captured: $frameIdx" }
$inFps = [Math]::Max(1.0, [Math]::Round($frameIdx / 42.0, 2))
& $ffmpeg -y -framerate $inFps -i (Join-Path $framesDir 'frame_%04d.ppm') -c:v libx264 -pix_fmt yuv420p -vf 'scale=1280:800:force_original_aspect_ratio=decrease,pad=1280:800:(ow-iw)/2:(oh-ih)/2,fps=24' $OutMp4
if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $OutMp4)) { throw "ffmpeg encoding failed" }
$sz = (Get-Item -LiteralPath $OutMp4).Length
Write-Host "PASS: Showcase video recorded -> $OutMp4 ($frameIdx frames, $sz bytes)"
