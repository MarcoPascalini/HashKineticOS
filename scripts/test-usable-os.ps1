# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Live QEMU acceptance for: Linux & Windows paths, google.com HTTPS, and local web server.
param(
    [ValidateSet('debug', 'release')][string]$Profile = 'release',
    [switch]$NoBuild,
    [int]$TimeoutSeconds = 180
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')
if (!$NoBuild) { Build-Hkos $Profile }

$busybox = Join-Path $script:Root 'build\real-app-fixtures\busybox'
if (!(Test-Path -LiteralPath $busybox)) { throw "Missing busybox fixture: $busybox" }

$disk = Join-Path $script:Root 'build\usable-os-disk.img'
$py = @'
import struct, sys
def make_fat32(out_path, files):
    part_start, total_sectors = 2048, 64 * 1024 * 2
    part_sectors, reserved, num_fats, fat_sectors = total_sectors - part_start, 32, 2, 1024
    data_start = reserved + num_fats * fat_sectors
    img = bytearray(total_sectors * 512)
    struct.pack_into('<BBBBBBBBII', img, 446, 0x00, 0x20, 0x21, 0x00, 0x0C, 0xFE, 0xFF, 0xFF, part_start, part_sectors)
    img[510:512] = b'\x55\xAA'
    vbr = part_start * 512
    img[vbr:vbr+11] = b'\xEB\x58\x90MSDOS5.0'
    struct.pack_into('<HBHBHHBHHHII', img, vbr + 11, 512, 1, reserved, num_fats, 0, 0, 0xF8, 0, 63, 255, part_start, part_sectors)
    struct.pack_into('<IHHIHH', img, vbr + 36, fat_sectors, 0, 0, 2, 1, 6)
    img[vbr + 64], img[vbr + 66] = 0x80, 0x29
    struct.pack_into('<I11s8s', img, vbr + 67, 0x20261225, b'HKOSUSABLE ', b'FAT32   ')
    img[vbr + 510:vbr + 512] = b'\x55\xAA'
    f0, f1 = (part_start + reserved) * 512, (part_start + reserved + fat_sectors) * 512
    def set_fat(c, v):
        struct.pack_into('<I', img, f0 + c * 4, v)
        struct.pack_into('<I', img, f1 + c * 4, v)
    set_fat(0, 0x0FFFFFF8); set_fat(1, 0x0FFFFFFF); set_fat(2, 0x0FFFFFFF)
    root, nxt = (part_start + data_start) * 512, 3
    for idx, (dos, data) in enumerate(files):
        n = max(1, (len(data) + 511) // 512)
        first = nxt
        for c in range(n):
            cur = first + c
            set_fat(cur, 0x0FFFFFFF if c + 1 == n else cur + 1)
            off = (part_start + data_start + (cur - 2)) * 512
            chunk = data[c * 512:(c + 1) * 512]
            img[off:off + len(chunk)] = chunk
        nxt += n
        d = root + idx * 32
        img[d:d + 11] = dos; img[d + 11] = 0x20
        struct.pack_into('<HH', img, d + 20, (first >> 16) & 0xFFFF, 0)
        struct.pack_into('<HH', img, d + 26, first & 0xFFFF, 0)
        struct.pack_into('<I', img, d + 28, len(data))
    open(out_path, 'wb').write(img)

make_fat32(sys.argv[1], [(b'BUSYBOX ELF', open(sys.argv[2], 'rb').read())])
'@
$pyFile = Join-Path $script:Root 'build\usable-os-fat.py'
[System.IO.File]::WriteAllText($pyFile, $py, [System.Text.UTF8Encoding]::new($false))
try { & $script:Python $pyFile $disk $busybox } finally { Remove-Item -LiteralPath $pyFile -Force -ErrorAction SilentlyContinue }

$commands = @(
    'echo HKOS_DOC_OK > /home/user/Documents/hko_doc.txt',
    'cat C:\home\user\Documents\hko_doc.txt',
    'drives',
    'hkbrowser https://www.google.com/',
    'cp /mnt/disk1p1/BUSYBOX /tmp/busybox',
    'chmod 755 /tmp/busybox',
    'mkdir -p /tmp/www',
    'echo HKOS_LAMP_LOCAL_200 > /tmp/www/index.html',
    '/tmp/busybox httpd -p 127.0.0.1:8080 -h /tmp/www',
    'sleep 1',
    '/tmp/busybox wget -q -O - http://127.0.0.1:8080/index.html',
    'echo HKOS_USABLE_OS_DONE'
)
$markers = @(
    '(?m)^HKOS_DOC_OK\s*$',
    '(?m)^HKOS_LAMP_LOCAL_200\s*$',
    '(?m)^HKOS_USABLE_OS_DONE\s*$'
)
Test-HkosBoot -Name 'usable-os' -Profile $Profile -Net -ExtraDisk $disk -CpuModel max -Cpus 4 -MemoryMB 1536 -TimeoutSeconds $TimeoutSeconds -Commands $commands -Markers $markers
Write-Host 'PASS: test-usable-os.ps1'
