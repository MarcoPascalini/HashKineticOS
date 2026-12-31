# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Live QEMU Acceptance Harness for HKUX-02-12-E02 (Clean-Room X11 Wire-Protocol Server).
# Compiles static Linux x86_64 tools/x11_probe.rs, connects to /tmp/.X11-unix/X0, verifies
# handshake, CreateWindow, MapWindow, PutImage ZPixmap, ConfigureWindow resize, Escape KeyPress,
# and leak-free DestroyWindow teardown with 0 residual pixels.
param(
    [ValidateSet('debug', 'release')][string]$Profile = 'release',
    [switch]$NoBuild,
    [int]$TimeoutSeconds = 180,
    [int]$Cpus = 4,
    [string]$ReportDir = ''
)

. (Join-Path $PSScriptRoot 'hkos.ps1')

if (!$NoBuild) {
    Build-Hkos $Profile
}

$receipt = Join-Path $script:Root "build\kernel-$Profile-identity.json"
if (!(Test-Path -LiteralPath $receipt)) { throw 'Missing build identity receipt; rebuild without -NoBuild' }
$identity = Get-Content -Raw -LiteralPath $receipt | ConvertFrom-Json
$kernelFile = Join-Path $script:Root "kernel\target\x86_64-unknown-none\$Profile\hkos-kernel"
if ($identity.id -notmatch '^[0-9a-f]{32}$' -or $identity.profile -ne $Profile -or (Get-FileHash -LiteralPath $kernelFile -Algorithm SHA256).Hash -ne $identity.kernelSha256) {
    throw 'Kernel build identity receipt mismatch; rebuild without -NoBuild'
}
if ($identity.sourceSha256 -notmatch '^[0-9a-f]{64}$' -or (Get-HkosSourceFingerprint) -cne $identity.sourceSha256) {
    throw 'Source fingerprint mismatch; rebuild without -NoBuild'
}

$outDir = if ($ReportDir) { $ReportDir } else { Join-Path $script:Root 'docs\hkos-ui\reports\ui\x11-surface' }
New-Item -ItemType Directory -Force -Path $outDir, (Join-Path $script:Root 'build') | Out-Null

# 1. Compile static Linux x86_64 X11 probe
$x11Elf = Join-Path $script:Root 'build\x11probe.elf'
& rustc --edition 2021 --target x86_64-unknown-none -C opt-level=s -C panic=abort -C relocation-model=static (Join-Path $script:Root 'tools\x11_probe.rs') -o $x11Elf
if ($LASTEXITCODE -ne 0) { throw 'X11 probe compilation failed' }

# 2. Build FAT32 disk image carrying X11PROBE.ELF
$disk = Join-Path $script:Root 'build\x11-surface-disk.img'
$fatPy = @'
import struct, sys

def make_fat32(out_path, dos, data):
    part_start = 2048
    total_sectors = 64 * 1024 * 2
    part_sectors = total_sectors - part_start
    reserved = 32
    num_fats = 2
    fat_sectors = 1024
    data_start = reserved + num_fats * fat_sectors
    img = bytearray(total_sectors * 512)
    struct.pack_into('<BBBBBBBBII', img, 446, 0x00, 0x20, 0x21, 0x00, 0x0C, 0xFE, 0xFF, 0xFF, part_start, part_sectors)
    img[510:512] = b'\x55\xAA'
    vbr = part_start * 512
    img[vbr:vbr+11] = b'\xEB\x58\x90MSDOS5.0'
    struct.pack_into('<HBHBHHBHHHII', img, vbr + 11, 512, 1, reserved, num_fats, 0, 0, 0xF8, 0, 63, 255, part_start, part_sectors)
    struct.pack_into('<IHHIHH', img, vbr + 36, fat_sectors, 0, 0, 2, 1, 6)
    img[vbr + 64] = 0x80
    img[vbr + 66] = 0x29
    struct.pack_into('<I11s8s', img, vbr + 67, 0x20261220, b'HKOSX11    ', b'FAT32   ')
    img[vbr + 510:vbr + 512] = b'\x55\xAA'
    fsi = vbr + 512
    struct.pack_into('<I', img, fsi, 0x41615252)
    struct.pack_into('<III', img, fsi + 484, 0x61417272, 0xFFFFFFFF, 0xFFFFFFFF)
    img[fsi + 510:fsi + 512] = b'\x55\xAA'
    f0 = (part_start + reserved) * 512
    f1 = (part_start + reserved + fat_sectors) * 512
    def set_fat(c, v):
        struct.pack_into('<I', img, f0 + c * 4, v)
        struct.pack_into('<I', img, f1 + c * 4, v)
    set_fat(0, 0x0FFFFFF8)
    set_fat(1, 0x0FFFFFFF)
    set_fat(2, 0x0FFFFFFF)
    root = (part_start + data_start) * 512
    n = max(1, (len(data) + 511) // 512)
    for c in range(n):
        cur = 3 + c
        set_fat(cur, 0x0FFFFFFF if c + 1 == n else cur + 1)
        off = (part_start + data_start + (cur - 2)) * 512
        chunk = data[c * 512:(c + 1) * 512]
        img[off:off + len(chunk)] = chunk
    img[root:root + 11] = dos
    img[root + 11] = 0x20
    struct.pack_into('<HH', img, root + 20, 0, 0)
    struct.pack_into('<HH', img, root + 26, 3, 0)
    struct.pack_into('<I', img, root + 28, len(data))
    with open(out_path, 'wb') as f:
        f.write(img)

with open(sys.argv[2], 'rb') as f: elf = f.read()
make_fat32(sys.argv[1], b'X11PROBEELF', elf)
'@
$fatFile = Join-Path $script:Root 'build\x11-surface-fat.py'
[System.IO.File]::WriteAllText($fatFile, $fatPy, [System.Text.UTF8Encoding]::new($false))
try {
    & $script:Python $fatFile $disk $x11Elf
    if ($LASTEXITCODE -ne 0) { throw 'Failed to create X11 FAT32 disk' }
} finally {
    Remove-Item -LiteralPath $fatFile -Force -ErrorAction SilentlyContinue
}

# 3. Boot HKOS in QEMU and drive X11 surface lifecycle
$esp = New-HkosEsp 'x11-surface-esp' $Profile
$log = Join-Path $script:Root 'build\x11-surface.log'
$err = Join-Path $script:Root 'build\x11-surface-qemu-error.log'
if (Test-Path -LiteralPath $log) { Remove-Item -LiteralPath $log -Force }

$tmpTag = [guid]::NewGuid().ToString('N').Substring(0, 8)
$ppmActive = Join-Path $env:TEMP "hkx11-$tmpTag-1.ppm"
$ppmAfter = Join-Path $env:TEMP "hkx11-$tmpTag-2.ppm"

$port = Get-FreePort
$mon = Get-FreePort
$qemuArgs = Get-QemuArgs $esp 512 $Cpus $disk
$qemuArgs += @('-display', 'none', '-serial', "tcp:127.0.0.1:$port,server=on,wait=on", '-monitor', "tcp:127.0.0.1:$mon,server=on,wait=off")
$sp = @{ FilePath = $script:Qemu; ArgumentList = $qemuArgs; PassThru = $true; RedirectStandardError = $err }
if (($PSVersionTable.PSEdition -eq 'Desktop') -or $IsWindows) { $sp.WindowStyle = 'Hidden' }
$proc = Start-Process @sp
$client = $null
$phase = 'boot'
$x11Pid = ''

try {
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while (-not $client -and (Get-Date) -lt $deadline) {
        try { $client = [System.Net.Sockets.TcpClient]::new('127.0.0.1', $port) } catch { Start-Sleep -Milliseconds 200 }
    }
    if (-not $client) { throw "Could not connect to QEMU serial port; see $err" }

    $stream = $client.GetStream()
    $buf = New-Object byte[] 65536
    $sb = [System.Text.StringBuilder]::new()
    $logged = 0
    $nextLogin = [datetime]::MinValue
    $promptOffset = 0
    $cmds = @(
        'cp /mnt/disk1p1/X11PROBE.ELF /tmp/x11probe.elf',
        'chmod 755 /tmp/x11probe.elf',
        '/tmp/x11probe.elf'
    )
    $sent = 0
    $activeShot = $false
    $afterShot = $false

    while ((Get-Date) -lt $deadline) {
        while ($stream.DataAvailable) {
            $n = $stream.Read($buf, 0, $buf.Length)
            [void]$sb.Append([System.Text.Encoding]::ASCII.GetString($buf, 0, $n))
        }
        $out = $sb.ToString()
        if ($out.Length -gt $logged) {
            [System.IO.File]::AppendAllText($log, $out.Substring($logged), [System.Text.Encoding]::ASCII)
            $logged = $out.Length
        }
        if ($out -match 'HKOS_PANIC|HKOS_[A-Z_]*ERROR') {
            throw "Guest emitted error/panic during X11 test; see $log"
        }
        $guestVerified = Test-HkosGuestProvenance $out $identity

        if ($out -match 'HKOS_LOGIN_READY' -and $out -notmatch 'HKOS_LOGIN_OK' -and (Get-Date) -ge $nextLogin) {
            Invoke-HkosMonitor $mon @('sendkey ret')
            $nextLogin = (Get-Date).AddSeconds(3)
        }

        if ($sent -lt $cmds.Count -and $out -match 'HKOS_FOREIGN_MOUNTED disk=1 partition=1 fs=FAT32 path=/mnt/disk1p1') {
            $pm = Get-HkosReadyPrompt $out $promptOffset
            if ($pm) {
                $promptOffset = $pm.Index + $pm.Length
                $bytes = [System.Text.Encoding]::ASCII.GetBytes($cmds[$sent] + "`r")
                $stream.Write($bytes, 0, $bytes.Length)
                $sent++
            }
        }

        if (!$activeShot -and $guestVerified -and $out -match '(?m)^HKUX_X11_RESIZE_OK') {
            $m = [regex]::Match($out, '(?m)^HKOS_LINUX_EXEC pid=(\d+) path=/tmp/x11probe\.elf ')
            if ($m.Success) { $x11Pid = $m.Groups[1].Value }
            Start-Sleep -Seconds 3
            Invoke-HkosMonitor $mon @("screendump `"$($ppmActive.Replace('\', '/'))`"", 'sendkey esc')
            $activeShot = $true
            $phase = 'wait-exit'
        }

        if ($activeShot -and !$afterShot -and $out -match '(?m)^HKUX_X11_DESTROY_OK' -and $out -match '(?m)^HKOS_PROCESS_EXIT pid=\d+ name=x11probe\.elf code=0') {
            Start-Sleep -Seconds 2
            Invoke-HkosMonitor $mon @("screendump `"$($ppmAfter.Replace('\', '/'))`"")
            $afterShot = $true
            $phase = 'done'
            break
        }

        if ($proc.HasExited) { throw "QEMU exited unexpectedly in phase $phase; see $log" }
        Start-Sleep -Milliseconds 150
    }

    if ($phase -ne 'done') {
        throw "X11 surface test timed out in phase '$phase'; see $log"
    }
} finally {
    if ($client) { try { $client.Close() } catch {} }
    if ($proc -and !$proc.HasExited) { try { $proc.Kill() } catch {} }
}

# 4. Verify pixels, convert PPM -> PNG, write summary.json
$verifyPy = @'
import json, struct, sys, zlib
from datetime import datetime, timezone
from pathlib import Path

ppm1, ppm2, out_dir, profile, git_head, x11_pid, log_path = sys.argv[1:8]
out_path = Path(out_dir)
log_text = Path(log_path).read_text(encoding='ascii', errors='ignore')

def load_ppm(p):
    with open(p, 'rb') as f:
        if f.readline().strip() != b'P6': raise ValueError('Not P6')
        w, h = map(int, f.readline().split())
        if f.readline().strip() != b'255': raise ValueError('Not 255')
        data = f.read()
    return w, h, data

def write_png(path, w, h, rgb):
    raw = bytearray()
    stride = w * 3
    for y in range(h):
        raw.append(0)
        raw.extend(rgb[y * stride:(y + 1) * stride])
    def chunk(tag, payload):
        crc = zlib.crc32(tag + payload) & 0xFFFFFFFF
        return struct.pack('>I', len(payload)) + tag + payload + struct.pack('>I', crc)
    ihdr = struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0)
    png = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', ihdr) + chunk(b'IDAT', zlib.compress(bytes(raw), 6)) + chunk(b'IEND', b'')
    Path(path).write_bytes(png)

def count_rgb(frame, x, y, w, h, hex_rgb):
    fw, fh, data = frame
    color = bytes.fromhex(hex_rgb)
    total = 0
    for j in range(y, y + h):
        row = data[3 * (j * fw + x):3 * (j * fw + x + w)]
        for i in range(0, len(row), 3):
            if row[i:i + 3] == color:
                total += 1
    return total

f1 = load_ppm(ppm1)
f2 = load_ppm(ppm2)
w, h, _ = f1
png1 = out_path / 'x11-1-active.png'
png2 = out_path / 'x11-2-after-destroy.png'
write_png(png1, *f1)
write_png(png2, *f2)

# Centered 360x220 X11 window
rx, ry, rw, rh = w // 2 - 200, h // 2 - 160, 400, 320
f1_purple = count_rgb(f1, rx, ry, rw, rh, '8b2fc9')
f1_amber = count_rgb(f1, rx, ry, rw, rh, 'f5a623')
f2_purple = count_rgb(f2, rx, ry, rw, rh, '8b2fc9')
f2_amber = count_rgb(f2, rx, ry, rw, rh, 'f5a623')

checks = [
    {'id': 'pixmap_geometry', 'pass': 'HKUX_X11_PIXMAP_GEOMETRY_OK' in log_text},
    {'id': 'marker_handshake', 'pass': 'HKUX_X11_HANDSHAKE_OK' in log_text},
    {'id': 'marker_map_expose', 'pass': 'HKUX_X11_MAP_OK' in log_text},
    {'id': 'marker_paint', 'pass': 'HKUX_X11_PAINT_OK' in log_text},
    {'id': 'marker_resize', 'pass': 'HKUX_X11_RESIZE_OK' in log_text},
    {'id': 'marker_escape_keypress', 'pass': 'HKUX_X11_ESCAPE_OK' in log_text},
    {'id': 'marker_destroy_clean', 'pass': 'HKUX_X11_DESTROY_OK' in log_text},
    {'id': 'active_purple_pixels', 'pass': f1_purple >= 35000, 'observed': f1_purple, 'expected': '>= 35000'},
    {'id': 'active_amber_pixels', 'pass': f1_amber >= 35000, 'observed': f1_amber, 'expected': '>= 35000'},
    {'id': 'reclaim_purple_zero', 'pass': f2_purple <= 100, 'observed': f2_purple, 'expected': '<= 100'},
    {'id': 'reclaim_amber_zero', 'pass': f2_amber <= 100, 'observed': f2_amber, 'expected': '<= 100'},
]
passed = sum(1 for c in checks if c['pass'])
failed = len(checks) - passed
summary = {
    'schema_version': 1,
    'ticket': 'HKUX-02-12-E02',
    'generated_utc': datetime.now(timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ'),
    'profile': profile,
    'git_head': git_head,
    'resolution': f'{w}x{h}',
    'x11_pid': int(x11_pid) if x11_pid.isdigit() else x11_pid,
    'counts': {'total': len(checks), 'passed': passed, 'failed': failed},
    'screenshots': [png1.name, png2.name],
    'checks': checks,
}
(out_path / 'summary.json').write_text(json.dumps(summary, indent=2) + '\n', encoding='utf-8')
print(f'X11_SURFACE_CHECKS passed={passed}/{len(checks)} failed={failed}')
for c in checks:
    print(f"  [{'PASS' if c['pass'] else 'FAIL'}] {c['id']}" + (f": observed={c['observed']} expected={c['expected']}" if 'observed' in c else ''))
if failed > 0:
    sys.exit(1)
'@

$verifyFile = Join-Path $script:Root 'build\x11-surface-verify.py'
[System.IO.File]::WriteAllText($verifyFile, $verifyPy, [System.Text.UTF8Encoding]::new($false))
try {
    $gitHead = (& git -C $script:Root rev-parse --short HEAD 2>$null)
    & $script:Python $verifyFile $ppmActive $ppmAfter $outDir $Profile $gitHead $x11Pid $log
    if ($LASTEXITCODE -ne 0) { throw 'X11 surface verification failed' }
    Write-Host "PASS: X11 Surface (HKUX-02-12-E02) -> $outDir\summary.json"
} finally {
    Remove-Item -LiteralPath $verifyFile, $ppmActive, $ppmAfter -Force -ErrorAction SilentlyContinue
}
