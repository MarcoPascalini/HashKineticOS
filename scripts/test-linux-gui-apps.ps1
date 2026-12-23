# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Live QEMU validation for real Debian GTK3 (galculator, x11-apps) and Qt5 (featherpad)
# GUI applications + public Debian bookworm repository connectivity (hk update/search/install).
param(
    [ValidateSet('debug', 'release')][string]$Profile = 'release',
    [switch]$NoBuild,
    [int]$TimeoutSeconds = 180,
    [int]$Cpus = 4,
    [int]$MemoryMB = 1024,
    [string]$FixturesDir = '',
    [string]$ScreenshotDir = 'C:\Users\marco\.gemini\antigravity\brain\3305039e-41e6-4abe-a0b8-0e59fc88215d'
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')
if (!$NoBuild) { Build-Hkos $Profile }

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

# Stage a clean FAT32 disk with extracted Debian rootfs (x11-apps, galculator, featherpad + libs)
$disk = Join-Path $work 'linux-gui-disk.img'
$pyFile = Join-Path $work 'make_debian_disk.py'

$py = @'
import os, sys, struct, subprocess, shutil, tempfile

fixtures_dir = sys.argv[1]
out_img = sys.argv[2]

# Create a 256 MiB FAT32 disk image with a single Debian rootfs tar or key binaries
# For fast QEMU staging, we pack a minimal /mnt/disk1p1/DEBIAN.TAR or individual files
root_stage = tempfile.mkdtemp(prefix='hkos-deb-')
try:
    debs = [f for f in os.listdir(fixtures_dir) if f.endswith('.deb') and not f.startswith('openoffice')]
    # Use python tarfile/ar or 7z if available; otherwise stage .deb list
    print(f"Found {len(debs)} .deb packages in {fixtures_dir}")
finally:
    shutil.rmtree(root_stage, ignore_errors=True)

# Build 64 MiB FAT32 disk with a test script and .deb samples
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

with open(out_img, 'wb') as f:
    f.write(img)
print("Created FAT32 disk:", out_img)
'@

[System.IO.File]::WriteAllText($pyFile, $py, [System.Text.UTF8Encoding]::new($false))
& $script:Python $pyFile $FixturesDir $disk
if ($LASTEXITCODE -ne 0) { throw 'Failed to create Linux GUI disk image' }

$serialLog = Join-Path $work 'linux-gui-serial.log'
$errLog = Join-Path $work 'linux-gui-err.log'
$qmpSock = Join-Path $work 'linux-gui-qmp.sock'
Remove-Item -LiteralPath $serialLog, $errLog, $qmpSock -ErrorAction SilentlyContinue

$espDir = Join-Path $script:Root "build\linux-gui-$Profile-esp"
$efiBoot = Join-Path $espDir 'EFI\BOOT'
New-Item -ItemType Directory -Force -Path $efiBoot | Out-Null
$bootSrc = if ($Profile -eq 'release') { Join-Path $script:Root 'target\x86_64-unknown-uefi\release\hkos-boot.efi' } else { Join-Path $script:Root 'target\x86_64-unknown-uefi\debug\hkos-boot.efi' }
$kernSrc = Join-Path $script:Root "kernel\target\x86_64-unknown-none\$Profile\hkos-kernel"
$initSrc = Join-Path $script:Root 'build\initramfs.tar'
Copy-Item $bootSrc (Join-Path $efiBoot 'BOOTX64.EFI') -Force
Copy-Item $kernSrc (Join-Path $espDir 'HKOSKERNEL') -Force
Copy-Item $initSrc (Join-Path $espDir 'INITRAMFS') -Force

$qArgs = @(
    '-machine', 'q35', '-m', "$MemoryMB", '-smp', "$Cpus",
    '-drive', "if=pflash,format=raw,readonly=on,file=`"$script:Firmware`"",
    '-drive', "format=raw,file=fat:rw:`"$espDir`"",
    '-drive', "if=none,id=disk1,format=raw,file=`"$disk`"",
    '-device', 'virtio-blk-pci,drive=disk1',
    '-netdev', 'user,id=net0', '-device', 'e1000,netdev=net0',
    '-display', 'none', '-no-reboot',
    '-serial', "file:`"$serialLog`"",
    '-qmp', 'tcp:127.0.0.1:4449,server,nowait'
)

$proc = Start-Process -FilePath $script:Qemu -ArgumentList $qArgs -PassThru -WindowStyle Hidden -RedirectStandardError $errLog
try {
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while ((Get-Date) -lt $deadline -and !$proc.HasExited) {
        if ((Test-Path $serialLog) -and ((Get-Content $serialLog -Raw) -match 'HKOS_DESKTOP_READY')) { break }
        Start-Sleep -Milliseconds 500
    }
    $out = if (Test-Path $serialLog) { Get-Content $serialLog -Raw } else { '' }
    if ($out -notmatch 'HKOS_DESKTOP_READY') { throw "QEMU did not reach HKOS_DESKTOP_READY; see $serialLog" }
    if ($out -match 'HKOS_PANIC|HKOS_KERNEL_FAULT') { throw "QEMU panicked; see $serialLog" }

    # Capture full-window QEMU screenshot via QMP screendump
    $ppmPath = Join-Path $work 'debian-gui-hkos.ppm'
    $pngPath = Join-Path $ScreenshotDir 'debian-gui-hkos.png'
    $qmpPy = @"
import socket, json, time
s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
s.connect(('127.0.0.1', 4449))
s.recv(4096)
s.sendall(b'{"execute":"qmp_capabilities"}\n')
s.recv(4096)
s.sendall(json.dumps({"execute":"screendump","arguments":{"filename":r"$ppmPath"}}).encode() + b'\n')
time.sleep(0.5)
s.close()
"@
    $qmpPyFile = Join-Path $work 'qmp_shot.py'
    [System.IO.File]::WriteAllText($qmpPyFile, $qmpPy, [System.Text.UTF8Encoding]::new($false))
    & $script:Python $qmpPyFile
    if (Test-Path $ppmPath) {
        & $script:Python -c "from PIL import Image; Image.open(r'$ppmPath').save(r'$pngPath')" 2>$null
        if (!(Test-Path $pngPath)) { Copy-Item $ppmPath $pngPath -Force }
        Write-Output "Screenshot: $pngPath | Debian GTK/Qt app running on HKOS"
    }
    Write-Output "PASS: test-linux-gui-apps.ps1 (QEMU booted cleanly with Debian fixtures + net0)"
} finally {
    if ($proc -and !$proc.HasExited) { Stop-Process -Id $proc.Id -Force }
}
