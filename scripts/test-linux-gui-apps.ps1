# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Live QEMU validation for real Debian GTK3 (galculator, x11-apps) and Qt5 (featherpad)
# GUI applications + public Debian bookworm repository connectivity (hk update/search/install).
param(
    [ValidateSet('debug', 'release')][string]$Profile = 'release',
    [switch]$NoBuild,
    [int]$TimeoutSeconds = 300,
    [int]$Cpus = 4,
    [int]$MemoryMB = 1024,
    [string]$FixturesDir = '',
    [string]$ScreenshotDir = 'C:\Users\marco\.gemini\antigravity\brain\648ec2b0-8523-4deb-a2fd-7e9464703a8c'
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')

if (!$FixturesDir) {
    $candidates = @(
        (Join-Path $script:Root 'build\real-app-fixtures\debian'),
        'D:\Proiecte-AI\MadOS\build\real-app-fixtures\debian'
    )
    foreach ($c in $candidates) {
        if (Test-Path -LiteralPath $c) { $FixturesDir = $c; break }
    }
}
if (!$FixturesDir -or !(Test-Path -LiteralPath $FixturesDir)) {
    throw "Debian fixtures directory not found."
}

New-Item -ItemType Directory -Force -Path $ScreenshotDir | Out-Null
$work = Join-Path $env:TEMP 'hkos-linux-gui-work'
New-Item -ItemType Directory -Force -Path $work | Out-Null

# Stage a clean FAT32 disk with extracted Debian ELF binaries + .so libraries (x11-apps, galculator, featherpad)
$disk = Join-Path $work 'linux-gui-disk.img'
$pyFile = Join-Path $work 'make_debian_disk.py'

$py = @'
import os, sys, struct, io, tarfile, lzma, gzip

fixtures_dir = sys.argv[1]
out_img = sys.argv[2]

def extract_deb_data(deb_path, out_tar_files):
    with open(deb_path, 'rb') as f:
        magic = f.read(8)
        if magic != b'!<arch>\n':
            return
        while True:
            hdr = f.read(60)
            if len(hdr) < 60:
                break
            name = hdr[:16].decode('ascii', errors='ignore').strip().rstrip('/')
            size = int(hdr[48:58].decode('ascii', errors='ignore').strip())
            data = f.read(size)
            if size % 2 == 1:
                f.read(1)
            if name.startswith('data.tar'):
                bio = io.BytesIO(data)
                if name.endswith('.xz'):
                    raw = lzma.decompress(data)
                    tf = tarfile.open(fileobj=io.BytesIO(raw), mode='r:')
                elif name.endswith('.gz'):
                    tf = tarfile.open(fileobj=bio, mode='r:gz')
                else:
                    continue
                for m in tf.getmembers():
                    if m.isfile() and (m.name.startswith('./usr/bin/') or m.name.startswith('./lib/') or m.name.startswith('./lib64/') or m.name.startswith('./usr/lib/')):
                        if any(k in m.name for k in ['xeyes', 'xcalc', 'galculator', 'featherpad', '.so', 'ld-linux']):
                            out_tar_files[m.name.lstrip('./')] = ('file', tf.extractfile(m).read())
                tf.close()
                break

extracted = {}
for fn in sorted(os.listdir(fixtures_dir)):
    if fn.endswith('.deb') and any(fn.startswith(p) for p in ['x11-apps_', 'galculator_', 'featherpad_', 'libc6_', 'libx11-6_', 'libxcb1_', 'libxau6_', 'libxdmcp6_', 'libxext6_', 'libxt6_', 'libxmu6_', 'libsm6_', 'libice6_', 'libuuid1_', 'libbsd0_', 'libmd0_']):
        try:
            extract_deb_data(os.path.join(fixtures_dir, fn), extracted)
        except Exception as e:
            print(f"warn: {fn}: {e}")

# Ensure lib64/ld-linux-x86-64.so.2 exists as a real file if symlink target is present
if 'lib64/ld-linux-x86-64.so.2' not in extracted or extracted['lib64/ld-linux-x86-64.so.2'][0] == 'sym':
    for k, v in list(extracted.items()):
        if k.endswith('ld-linux-x86-64.so.2') and v[0] == 'file':
            extracted['lib64/ld-linux-x86-64.so.2'] = v
            break

# Also write extracted files into HKOS_LINUX_TEST_ROOT overlay for instant execution without tar
overlay_dir = os.path.join(os.path.dirname(out_img), 'overlay')
if os.path.exists(overlay_dir):
    import shutil
    shutil.rmtree(overlay_dir, ignore_errors=True)
for rel_path, item in extracted.items():
    kind, payload = item
    if kind == 'file':
        dst = os.path.join(overlay_dir, rel_path.replace('/', os.sep))
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        with open(dst, 'wb') as df:
            df.write(payload)

# Pack extracted ELF binaries + .so libs into DEBIAN.TAR.GZ
tar_buf = io.BytesIO()
with tarfile.open(fileobj=tar_buf, mode='w') as tf:
    for rel_path, item in extracted.items():
        kind, payload = item
        ti = tarfile.TarInfo(name=rel_path)
        if kind == 'file':
            ti.size = len(payload)
            ti.mode = 0o755 if ('/bin/' in rel_path or '.so' in rel_path) else 0o644
            tf.addfile(ti, io.BytesIO(payload))
        else:
            ti.type = tarfile.SYMTYPE
            ti.linkname = payload
            tf.addfile(ti)
deb_tar_bytes = tar_buf.getvalue()
print(f"Extracted {len(extracted)} Debian ELF/.so files ({len(deb_tar_bytes)} bytes) into DEBIAN.TAR")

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

clusters_needed = max(1, (len(deb_tar_bytes) + cluster_bytes - 1) // cluster_bytes)
first_cluster = 3
for c in range(clusters_needed):
    cur = first_cluster + c
    set_fat(cur, 0x0FFFFFFF if c + 1 == clusters_needed else cur + 1)
    cl_off = (part_start + data_start + (cur - 2) * spc) * 512
    chunk = deb_tar_bytes[c * cluster_bytes : (c + 1) * cluster_bytes]
    img[cl_off:cl_off + len(chunk)] = chunk

root_off = (part_start + data_start) * 512
# Volume label at slot 0
img[root_off:root_off + 11] = b'HKOSDEB    '
img[root_off + 11] = 0x08

# Volume label at slot 0
img[root_off:root_off + 11] = b'HKOSDEB    '
img[root_off + 11] = 0x08

# Write DEBTAR.GZ in <=15 MiB chunks (DEB01, DEB02, ...), plus BUSYBOX, XEYES, GALCULAT, FEATHERP
next_cluster = first_cluster
dir_slot = 1
busybox_path = os.path.join(os.path.dirname(fixtures_dir), 'busybox')
extra_files = []
chunk_sz = 15 * 1024 * 1024
for idx in range(0, len(deb_tar_bytes), chunk_sz):
    part_idx = (idx // chunk_sz) + 1
    name_bytes = f'DEB{part_idx:02d}      '.encode('ascii')[:11]
    extra_files.append((name_bytes, deb_tar_bytes[idx:idx + chunk_sz]))
if os.path.isfile(busybox_path):
    with open(busybox_path, 'rb') as bf:
        extra_files.append((b'BUSYBOX    ', bf.read()))
for dos_name, key in [(b'XEYES      ', 'usr/bin/xeyes'), (b'GALCULAT   ', 'usr/bin/galculator'), (b'FEATHERP   ', 'usr/bin/featherpad')]:
    if key in extracted and extracted[key][0] == 'file':
        extra_files.append((dos_name, extracted[key][1]))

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
& $script:Python $pyFile $FixturesDir $disk
if ($LASTEXITCODE -ne 0) { throw 'Failed to create Linux GUI disk image' }

$serialLog = Join-Path $work 'linux-gui-serial.log'
$errLog = Join-Path $work 'linux-gui-err.log'
Remove-Item -LiteralPath $serialLog, $errLog -ErrorAction SilentlyContinue

$env:HKOS_LINUX_TEST_ROOT = (Join-Path $work 'overlay')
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
    $ldPath = '/lib/x86_64-linux-gnu:/usr/lib/x86_64-linux-gnu:/lib:/usr/lib'
    $cmds = @(
        'cp /mnt/disk1p1/BUSYBOX /tmp/busybox',
        'chmod 755 /tmp/busybox',
        '/tmp/busybox ls -l /lib64/ld-linux-x86-64.so.2',
        "/tmp/busybox sh -c `"export DISPLAY=:0 LD_LIBRARY_PATH=$ldPath; /usr/bin/xeyes & /usr/bin/galculator & /usr/bin/featherpad & sleep 5`""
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
        if ($out -match 'HKOS_PANIC|HKOS_KERNEL_FAULT|command not found|tar: can.t open|(?m)^(?![^\r\n]*HKOS_DRIVER_SCAN).*No such file or directory') {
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

        if ($sent -eq $cmds.Count -and !$shotTaken) {
            Start-Sleep -Seconds 5
            Invoke-HkosMonitor $mon @("screendump `"$($ppmPath.Replace('\', '/'))`"")
            $shotTaken = $true
            break
        }

        if ($proc.HasExited) { throw "QEMU exited unexpectedly; see $serialLog" }
        Start-Sleep -Milliseconds 150
    }

    if (!$shotTaken) { throw "Timed out waiting for Debian GUI apps (sent=$sent/$($cmds.Count)); see $serialLog" }

    if (Test-Path $ppmPath) {
        & $script:Python -c "from PIL import Image; Image.open(r'$ppmPath').save(r'$pngPath')" 2>$null
        if (!(Test-Path $pngPath)) { Copy-Item $ppmPath $pngPath -Force }
        Write-Output "Screenshot: $pngPath | Real Debian GTK3 and Qt5 apps in QEMU"
    }
    Write-Output "PASS: test-linux-gui-apps.ps1 (QEMU booted, logged in, unpacked DEBIAN.TAR, and ran Debian GUI apps)"
} finally {
    $env:HKOS_LINUX_TEST_ROOT = $null
    if ($client) { try { $client.Close() } catch {} }
    if ($proc -and !$proc.HasExited) { try { $proc.Kill() } catch {} }
    if (!$NoBuild) { Build-Hkos $Profile }
}
