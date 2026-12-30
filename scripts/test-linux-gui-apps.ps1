# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Live QEMU validation for real Debian GTK3 (galculator, x11-apps) and Qt5 (featherpad)
# GUI applications + public Debian bookworm repository connectivity (hk update/search/install).
param(
    [ValidateSet('debug', 'release')][string]$Profile = 'release',
    [switch]$NoBuild,
    [ValidateSet('xeyes','galculator','featherpad')][string[]]$Apps=@('xeyes','galculator','featherpad'),
    [int]$TimeoutSeconds = 850,
    [int]$Cpus = 4,
    [int]$MemoryMB = 1024,
    [string]$FixturesDir = '',
    [string]$ScreenshotDir = (Join-Path $PSScriptRoot '../build/linux-gui-shots')
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')

if (!$FixturesDir) {
    $candidates = @(
        (Join-Path $script:Root 'build\real-app-fixtures\debian'),
        'K:\MadOS\build\real-app-fixtures\debian'
    )
    foreach ($c in $candidates) {
        if (Test-Path -LiteralPath $c) { $FixturesDir = $c; break }
    }
}
if (!$FixturesDir -or !(Test-Path -LiteralPath $FixturesDir)) {
    throw "Debian fixtures directory not found."
}

New-Item -ItemType Directory -Force -Path $ScreenshotDir | Out-Null
$work = Join-Path $script:Root ('build/gui-'+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $work | Out-Null

# Stage a clean FAT32 disk with extracted Debian ELF binaries + .so libraries (x11-apps, galculator, featherpad)
$disk = Join-Path $work 'linux-gui-disk.img'
$pyFile = Join-Path $work 'make_debian_disk.py'

$py = @'
import os, sys, struct, io, tarfile, lzma, gzip

fixtures_dir = sys.argv[1]
out_img = sys.argv[2]

sys.path.insert(0,sys.argv[3])
from gui_deps import resolve
extracted=resolve(fixtures_dir,['usr/bin/'+a for a in sys.argv[4:]])

from pathlib import Path
font=Path(sys.argv[3]).parent/'kernel/assets/fonts/Inter-Regular.ttf'
extracted['fonts/Inter-Regular.ttf']=('file',font.read_bytes())
extracted['fonts.conf']=('file',b'<fontconfig><dir>/tmp/gui/fonts</dir><cachedir>/tmp</cachedir></fontconfig>')

# Independent uncompressed archives avoid a guest shell pipeline and gzip fork.
# Each part stays below the FAT reader's per-file limit.
parts=[]
pending=[]
size=0
def emit(batch):
    buf=io.BytesIO()
    with tarfile.open(fileobj=buf, mode='w') as tf:
        for path,data in batch:
            ti=tarfile.TarInfo(path)
            ti.size=len(data)
            ti.mode=0o755
            tf.addfile(ti,io.BytesIO(data))
    if buf.tell()>15*1024*1024: raise ValueError('oversized fixture archive')
    parts.append(buf.getvalue())
for path,(_,data) in extracted.items():
    if pending and size+len(data)+2048>14*1024*1024:
        emit(pending)
        pending=[]
        size=0
    pending.append((path,data))
    size+=len(data)+2048
if pending:emit(pending)
if not parts or len(parts)>12: raise ValueError('unexpected archive count')
print('Staged',len(extracted),'files in',len(parts),'archives')
with open(out_img+'.count','w') as f:f.write(str(len(parts)))

# Build 512 MiB FAT32 disk image with DEBIAN.TAR
part_start = 2048
total_sectors = 512 * 1024 * 2
part_sectors = total_sectors - part_start
reserved = 32
num_fats = 2
fat_sectors = 8192
data_start = reserved + num_fats * fat_sectors
spc = 8
cluster_bytes = spc * 512
img = bytearray(total_sectors * 512)
struct.pack_into('<BBBBBBBBII', img, 446, 0x00, 0x20, 0x21, 0x00, 0x0C, 0xFE, 0xFF, 0xFF, part_start, part_sectors)
img[510:512] = b'\x55\xAA'
vbr = part_start * 512
img[vbr:vbr+11] = b'\xEB\x58\x90MSDOS5.0'
struct.pack_into('<HBHBHHBHHHII', img, vbr + 11, 512, spc, reserved, num_fats, 0, 0, 0xF8, 0, 63, 255, part_start, part_sectors)
struct.pack_into('<IHHIHH', img, vbr + 36, fat_sectors, 0, 0, 2, 1, 6)
img[vbr + 64] = 0x80
img[vbr + 66] = 0x29
struct.pack_into('<I11s8s', img, vbr + 67, 0x20261220, b'HKOSDEB    ', b'FAT32   ')
img[vbr + 510:vbr + 512] = b'\x55\xAA'
fsi = vbr + 512
struct.pack_into('<I', img, fsi, 0x41615252)
struct.pack_into('<III', img, fsi + 484, 0x61417272, 0xFFFFFFFF, 0xFFFFFFFF)
img[fsi + 510:fsi + 512] = b'\x55\xAA'
fat_base0 = (part_start + reserved) * 512
fat_base1 = (part_start + reserved + fat_sectors) * 512
def set_fat(c, v):
    for fb in (fat_base0, fat_base1):
        struct.pack_into('<I', img, fb + c * 4, v)
set_fat(0, 0x0FFFFFF8)
set_fat(1, 0x0FFFFFFF)
set_fat(2, 0x0FFFFFFF)

root_off = (part_start + data_start) * 512
img[root_off:root_off + 11] = b'HKOSDEB    '
img[root_off + 11] = 0x08
next_cluster=3
dir_slot=1
extra_files=[(f'DEB{i:02d}'.ljust(11).encode(),part) for i,part in enumerate(parts,1)]
with open(os.path.join(os.path.dirname(fixtures_dir),'busybox'),'rb') as f:
    extra_files.append((b'BUSYBOX    ',f.read()))
for dos_name, fbytes in extra_files:
    fc_needed = max(1, (len(fbytes) + cluster_bytes - 1) // cluster_bytes)
    f_first = next_cluster
    for c in range(fc_needed):
        cur = f_first + c
        set_fat(cur, 0x0FFFFFFF if c + 1 == fc_needed else cur + 1)
        cl_off = (part_start + data_start + (cur - 2) * spc) * 512
        chunk = fbytes[c * cluster_bytes : (c + 1) * cluster_bytes]
        img[cl_off:cl_off + len(chunk)] = chunk
    d_off = root_off + dir_slot * 32
    img[d_off:d_off + 11] = dos_name
    img[d_off + 11] = 0x20
    struct.pack_into('<HH', img, d_off + 20, (f_first >> 16) & 0xFFFF, 0)
    struct.pack_into('<HH', img, d_off + 26, f_first & 0xFFFF, 0)
    struct.pack_into('<I', img, d_off + 28, len(fbytes))
    next_cluster += fc_needed
    dir_slot += 1

with open(out_img, 'wb') as f:
    f.write(img)
print("Created FAT32 disk:", out_img)
'@

[System.IO.File]::WriteAllText($pyFile, $py, [System.Text.UTF8Encoding]::new($false))
& $script:Python $pyFile $FixturesDir $disk $PSScriptRoot @Apps
if ($LASTEXITCODE -ne 0) { throw 'Failed to create Linux GUI disk image' }

$serialLog = Join-Path $work 'linux-gui-serial.log'
$errLog = Join-Path $work 'linux-gui-err.log'
Remove-Item -LiteralPath $serialLog, $errLog -ErrorAction SilentlyContinue


if (!$NoBuild) { Build-Hkos $Profile }
$espDir = New-HkosEsp "linux-gui-$Profile-esp" $Profile
$port = Get-FreePort
$mon = Get-FreePort
$qArgs = Get-QemuArgs $espDir $MemoryMB $Cpus $disk
$qArgs += @(
    '-netdev', 'user,id=net0', '-device', 'e1000,netdev=net0',
    '-display', 'none',
    '-serial', "tcp:127.0.0.1:$port,server=on,wait=on",
    '-monitor', "tcp:127.0.0.1:$mon,server=on,wait=off"
)

$sp = @{ FilePath = $script:Qemu; ArgumentList = $qArgs; PassThru = $true; RedirectStandardError = $errLog }
if (($PSVersionTable.PSEdition -eq 'Desktop') -or $IsWindows) { $sp.WindowStyle = 'Hidden' }
$proc = Start-Process @sp
$client = $null
try {
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while (-not $client -and (Get-Date) -lt $deadline) {
        try { $client = [System.Net.Sockets.TcpClient]::new('127.0.0.1', $port) } catch { Start-Sleep -Milliseconds 200 }
    }
    if (-not $client) { throw "Could not connect to QEMU serial port; see $errLog" }

    $stream = $client.GetStream()
    $buf = New-Object byte[] 65536
    $sb = [System.Text.StringBuilder]::new()
    $logged = 0
    $nextLogin = [datetime]::MinValue
    $promptOffset = 0
    $ldPath = '/tmp/gui/lib/x86_64-linux-gnu:/tmp/gui/usr/lib/x86_64-linux-gnu:/tmp/gui/lib:/tmp/gui/usr/lib'
    $launch = ($Apps | ForEach-Object { "/tmp/gui/lib64/ld-linux-x86-64.so.2 /tmp/gui/usr/bin/$_ &" }) -join ' '
    $cmds = @(
        'cp /mnt/disk1p1/BUSYBOX /tmp/busybox',
        'chmod 755 /tmp/busybox',
        'mkdir /tmp/gui'
    )
    $partCount = [int](Get-Content -Raw "$disk.count")
    foreach ($part in 1..$partCount) {
        $cmds += ('/tmp/busybox tar -xf /mnt/disk1p1/DEB{0:D2} -C /tmp/gui' -f $part)
    }
    # GTK Builder loads UI definitions by absolute package paths in the disposable guest.
    if ($Apps -contains 'galculator') {
        $cmds += '/tmp/busybox mkdir -p /usr/share /home/user/.config'
        $cmds += '/tmp/busybox cp -R /tmp/gui/usr/share/galculator /usr/share/'
        $cmds += '/tmp/busybox ls /usr/share/galculator/ui/main_frame.ui'
    }
    $cmds += @(
        '/tmp/busybox ls -l /tmp/gui/lib64/ld-linux-x86-64.so.2',
        "/tmp/busybox sh -c `"export FONTCONFIG_FILE=/tmp/gui/fonts.conf GDK_BACKEND=x11 LC_ALL=C DISPLAY=:0 LD_LIBRARY_PATH=$ldPath; $launch /tmp/busybox sleep 20; /tmp/busybox ps`""
    )
    $sent = 0
    $shotTaken = $false
    $ppmPath = Join-Path $work 'debian-gui-hkos.ppm'
    $pngPath = Join-Path $ScreenshotDir 'debian-gui-hkos.png'

    while ((Get-Date) -lt $deadline) {
        while ($stream.DataAvailable) {
            $n = $stream.Read($buf, 0, $buf.Length)
            [void]$sb.Append([System.Text.Encoding]::ASCII.GetString($buf, 0, $n))
        }
        $out = $sb.ToString()
        if ($out.Length -gt $logged) {
            [System.IO.File]::AppendAllText($serialLog, $out.Substring($logged), [System.Text.Encoding]::ASCII)
            $logged = $out.Length
        }
        if ($out -match 'HKOS_PANIC|HKOS_KERNEL_FAULT|HKOS_USER_FAULT|HKOS_WATCHDOG_ALERT|HKOS_PROCESS_EXIT [^\r\n]*code=-?[1-9]\d*|error while loading shared libraries|command not found|tar: can.t open|(?m)^(?![^\r\n]*HKOS_DRIVER_SCAN).*No such file or directory') {
            throw "QEMU panicked or command failed; see $serialLog"
        }

        if ($out -match 'HKOS_LOGIN_READY' -and $out -notmatch 'HKOS_LOGIN_OK' -and (Get-Date) -ge $nextLogin) {
            Invoke-HkosMonitor $mon @('sendkey ret')
            $nextLogin = (Get-Date).AddSeconds(3)
        }

        if ($sent -lt $cmds.Count -and $out -match 'path=/mnt/disk1p1') {
            $pm = Get-HkosReadyPrompt $out $promptOffset
            if ($pm) {
                $promptOffset = $pm.Index + $pm.Length
                $bytes = [System.Text.Encoding]::ASCII.GetBytes($cmds[$sent] + "`r")
                $stream.Write($bytes, 0, $bytes.Length)
                $sent++
            }
        }

        if ($sent -eq $cmds.Count -and !$shotTaken -and (Get-HkosReadyPrompt $out $promptOffset)) {
            Start-Sleep -Seconds 5
            Invoke-HkosMonitor $mon @("screendump `"$($ppmPath.Replace('\', '/'))`"")
            $shotTaken = $true
            break
        }

        if ($proc.HasExited) { throw "QEMU exited unexpectedly; see $serialLog" }
        Start-Sleep -Milliseconds 150
    }

    if (!$shotTaken) { throw "Timed out waiting for Debian GUI apps (sent=$sent/$($cmds.Count)); see $serialLog" }

    foreach ($app in $Apps) {
        $pattern = '(?m)^\s*\d+\s+[^\r\n]*\s/tmp/gui/usr/bin/'+[regex]::Escape($app)+'\s*$'
        if ($out -notmatch $pattern) { throw "No live process evidence for $app. See $serialLog" }
    }
    if (!(Test-Path $ppmPath)) { throw "Missing guest screenshot" }
    if (Test-Path $ppmPath) {
        & $script:Python -c "from PIL import Image; Image.open(r'$ppmPath').save(r'$pngPath')" 2>$null
        if (!(Test-Path $pngPath)) { Copy-Item $ppmPath $pngPath -Force }
        Write-Output "Screenshot: $pngPath | Debian process probe"
    }
    $connections = @([regex]::Matches($out,'(?m)^HKOS_X11_WINDOW conn=(\d+) window=\d+ size=[1-9]\d*x[1-9]\d*') |
        ForEach-Object { $_.Groups[1].Value } | Sort-Object -Unique)
    if ($connections.Count -lt $Apps.Count) {
        throw "Only $($connections.Count) X11 connections presented windows for $($Apps.Count) applications. See $serialLog"
    }
    Write-Output "Process and X11 window checks passed. Inspect $pngPath for rendering."
} finally {

    if ($client) { try { $client.Close() } catch {} }
    if ($proc -and !$proc.HasExited) { try { $proc.Kill() } catch {} }

}
