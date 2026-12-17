# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Real-world application compatibility test: boots HKOS2 and runs staged unmodified
# Linux static/dynamic ELF64, .NET, DirectX 11/Win32, WinRAR, and Total Commander
# binaries from a FAT32 disk, reporting PASS/FAIL and missing DLLs/exports/syscalls.
param([int]$TimeoutSeconds = 180, [int]$Cpus = 4, [string]$Profile = 'debug', [switch]$NoBuild)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
if (!$NoBuild) { Build-Hkos $Profile }

$fixturesDir = Join-Path $script:Root 'build\real-app-fixtures'
if (!(Test-Path -LiteralPath $fixturesDir)) {
    throw "Missing fixtures directory: $fixturesDir"
}

$winrarInst = Get-ChildItem -LiteralPath $fixturesDir -Filter 'winrar-x64-*.exe' | Select-Object -First 1
$tcmdInst = Get-ChildItem -LiteralPath $fixturesDir -Filter 'tcmd*x64.exe' | Select-Object -First 1

$required = @(
    @{ Name = 'busybox';              Dos = 'BUSYBOX ELF';  Path = (Join-Path $fixturesDir 'busybox') },
    @{ Name = 'ld-linux-x86-64.so.2'; Dos = 'LDLINUX SO2';  Path = (Join-Path $fixturesDir 'ld-linux-x86-64.so.2') },
    @{ Name = 'libc.so.6';            Dos = 'LIBC    SO6';  Path = (Join-Path $fixturesDir 'libc.so.6') },
    @{ Name = 'hello.elf';            Dos = 'HELLO   ELF';  Path = (Join-Path $fixturesDir 'hello.elf') },
    @{ Name = 'RealDotNetApp.exe';    Dos = 'DOTNET  EXE';  Path = (Join-Path $fixturesDir 'RealDotNetApp.exe') },
    @{ Name = 'RealDx11Demo.exe';     Dos = 'DX11DEMOEXE';  Path = (Join-Path $fixturesDir 'RealDx11Demo.exe') },
    @{ Name = 'UnRAR.exe';            Dos = 'UNRAR   EXE';  Path = (Join-Path $fixturesDir 'rar_ext\UnRAR.exe') },
    @{ Name = 'Rar.exe';              Dos = 'RAR     EXE';  Path = (Join-Path $fixturesDir 'rar_ext\Rar.exe') },
    @{ Name = 'WinRAR.exe';           Dos = 'WINRAR  EXE';  Path = (Join-Path $fixturesDir 'rar_ext\WinRAR.exe') },
    @{ Name = 'winrar-installer';     Dos = 'WINRAR_IEXE';  Path = if ($winrarInst) { $winrarInst.FullName } else { '' } },
    @{ Name = 'TOTALCMD64.EXE';       Dos = 'TOTALCMDGZ ';  Path = (Join-Path $fixturesDir 'tc_ext\TOTALCMD64.EXE'); Gzip = $true },
    @{ Name = 'tcmd-installer';       Dos = 'TCMD_I  EXE';  Path = if ($tcmdInst) { $tcmdInst.FullName } else { '' } }
)

foreach ($item in $required) {
    if (!$item.Path -or !(Test-Path -LiteralPath $item.Path)) {
        throw "Missing staged fixture '$($item.Name)' at '$($item.Path)'"
    }
}

$disk = Join-Path $script:Root 'build\real-apps-disk.img'
$manifestJson = ($required | ForEach-Object { @{ dos = $_.Dos; path = $_.Path; gzip = [bool]$_.Gzip } } | ConvertTo-Json -Compress)

$py = @'
import gzip, json, struct, sys

def make_fat32_disk(out_path, items):
    # 64 MiB disk image: MBR at LBA 0, FAT32 partition at LBA 2048
    part_start = 2048
    total_sectors = 64 * 1024 * 2
    part_sectors = total_sectors - part_start
    reserved = 32
    num_fats = 2
    fat_sectors = 1024  # covers up to 131072 clusters (>65525 -> valid FAT32)
    data_start = reserved + num_fats * fat_sectors

    img = bytearray(total_sectors * 512)
    struct.pack_into("<BBBBBBBBII", img, 446, 0x00, 0x20, 0x21, 0x00, 0x0C, 0xFE, 0xFF, 0xFF, part_start, part_sectors)
    img[510:512] = b"\x55\xAA"

    vbr_off = part_start * 512
    img[vbr_off:vbr_off+11] = b"\xEB\x58\x90MSDOS5.0"
    struct.pack_into("<HBHBHHBHHHII", img, vbr_off + 11,
        512, 1, reserved, num_fats, 0, 0, 0xF8, 0, 63, 255, part_start, part_sectors)
    struct.pack_into("<IHHIHH", img, vbr_off + 36, fat_sectors, 0, 0, 2, 1, 6)
    img[vbr_off + 64] = 0x80
    img[vbr_off + 66] = 0x29
    struct.pack_into("<I11s8s", img, vbr_off + 67, 0x20261217, b"HKOSREALAPP", b"FAT32   ")
    img[vbr_off + 510:vbr_off + 512] = b"\x55\xAA"

    fsi = vbr_off + 512
    struct.pack_into("<I", img, fsi, 0x41615252)
    struct.pack_into("<III", img, fsi + 484, 0x61417272, 0xFFFFFFFF, 0xFFFFFFFF)
    img[fsi + 510:fsi + 512] = b"\x55\xAA"

    fat_base0 = (part_start + reserved) * 512
    fat_base1 = (part_start + reserved + fat_sectors) * 512
    def set_fat(cluster, val):
        for fb in (fat_base0, fat_base1):
            struct.pack_into("<I", img, fb + cluster * 4, val)

    set_fat(0, 0x0FFFFFF8)
    set_fat(1, 0x0FFFFFFF)
    set_fat(2, 0x0FFFFFFF)

    root_off = (part_start + data_start) * 512
    next_cluster = 3
    for idx, entry in enumerate(items):
        dos_name = entry["dos"].encode("ascii")
        assert len(dos_name) == 11, f"Bad DOS name: {dos_name}"
        with open(entry["path"], "rb") as f:
            data = f.read()
        if entry.get("gzip"):
            data = gzip.compress(data, 6)
        clusters_needed = max(1, (len(data) + 511) // 512)
        first_cluster = next_cluster
        for c in range(clusters_needed):
            cur = first_cluster + c
            set_fat(cur, 0x0FFFFFFF if c + 1 == clusters_needed else cur + 1)
            cl_off = (part_start + data_start + (cur - 2)) * 512
            chunk = data[c * 512 : (c + 1) * 512]
            img[cl_off:cl_off + len(chunk)] = chunk
        next_cluster += clusters_needed

        d_off = root_off + idx * 32
        img[d_off:d_off + 11] = dos_name
        img[d_off + 11] = 0x20
        struct.pack_into("<HH", img, d_off + 20, (first_cluster >> 16) & 0xFFFF, 0)
        struct.pack_into("<HH", img, d_off + 26, first_cluster & 0xFFFF, 0)
        struct.pack_into("<I", img, d_off + 28, len(data))

    with open(out_path, "wb") as f:
        f.write(img)

make_fat32_disk(sys.argv[1], json.loads(sys.argv[2]))
'@

& $script:Python -c $py $disk $manifestJson
if ($LASTEXITCODE -ne 0) { throw 'Failed to generate real-apps FAT32 test disk' }

$cmds = @(
    'mkdir /lib',
    'mkdir /lib64',
    'mkdir /lib/x86_64-linux-gnu',
    'mkdir /tmp/apps',
    'cp /mnt/disk1p1/LDLINUX.SO2 /lib64/ld-linux-x86-64.so.2',
    'chmod 755 /lib64/ld-linux-x86-64.so.2',
    'cp /mnt/disk1p1/LIBC.SO6 /lib/x86_64-linux-gnu/libc.so.6',
    'chmod 755 /lib/x86_64-linux-gnu/libc.so.6',
    'cp /lib/x86_64-linux-gnu/libc.so.6 /lib/libc.so.6',

    'echo === RUN busybox ===',
    'cp /mnt/disk1p1/BUSYBOX.ELF /tmp/apps/busybox',
    'chmod 755 /tmp/apps/busybox',
    '/tmp/apps/busybox echo HKOS_REAL_BUSYBOX_OK',
    'echo === END busybox ===',

    'echo === RUN hello.elf ===',
    'cp /mnt/disk1p1/HELLO.ELF /tmp/apps/hello.elf',
    'chmod 755 /tmp/apps/hello.elf',
    '/tmp/apps/hello.elf',
    'echo === END hello.elf ===',

    'echo === RUN RealDotNetApp.exe ===',
    'cp /mnt/disk1p1/DOTNET.EXE /tmp/apps/dotnet.exe',
    'chmod 755 /tmp/apps/dotnet.exe',
    '/tmp/apps/dotnet.exe',
    'echo === END RealDotNetApp.exe ===',

    'echo === RUN RealDx11Demo.exe ===',
    'cp /mnt/disk1p1/DX11DEMO.EXE /tmp/apps/dx11demo.exe',
    'chmod 755 /tmp/apps/dx11demo.exe',
    '/tmp/apps/dx11demo.exe',
    'echo === END RealDx11Demo.exe ===',

    'echo === RUN UnRAR.exe ===',
    'cp /mnt/disk1p1/UNRAR.EXE /tmp/apps/UnRAR.exe',
    'chmod 755 /tmp/apps/UnRAR.exe',
    '/tmp/apps/UnRAR.exe -?',
    'echo === END UnRAR.exe ===',

    'echo === RUN Rar.exe ===',
    'cp /mnt/disk1p1/RAR.EXE /tmp/apps/Rar.exe',
    'chmod 755 /tmp/apps/Rar.exe',
    '/tmp/apps/Rar.exe -?',
    'echo === END Rar.exe ===',

    'echo === RUN WinRAR.exe ===',
    'cp /mnt/disk1p1/WINRAR.EXE /tmp/apps/WinRAR.exe',
    'chmod 755 /tmp/apps/WinRAR.exe',
    '/tmp/apps/WinRAR.exe -?',
    'echo === END WinRAR.exe ===',

    'echo === RUN winrar-installer ===',
    'cp /mnt/disk1p1/WINRAR_I.EXE /tmp/apps/winrar_inst.exe',
    'chmod 755 /tmp/apps/winrar_inst.exe',
    '/tmp/apps/winrar_inst.exe /?',
    'echo === END winrar-installer ===',

    'echo === RUN TOTALCMD64.EXE ===',
    'cp /mnt/disk1p1/TOTALCMD.GZ /tmp/apps/TOTALCMD64.EXE.gz',
    '/tmp/apps/busybox gunzip /tmp/apps/TOTALCMD64.EXE.gz',
    'chmod 755 /tmp/apps/TOTALCMD64.EXE',
    '/tmp/apps/TOTALCMD64.EXE /?',
    'echo === END TOTALCMD64.EXE ===',

    'echo === RUN tcmd-installer ===',
    'cp /mnt/disk1p1/TCMD_I.EXE /tmp/apps/tcmd_inst.exe',
    'chmod 755 /tmp/apps/tcmd_inst.exe',
    '/tmp/apps/tcmd_inst.exe /?',
    'echo === END tcmd-installer ===',

    'echo HKOS_REAL_APPS_SUITE_END'
)

$bootErr = $null
try {
    Test-HkosBoot -Name 'real-apps' -Disk $disk -Cpus $Cpus -MemoryMB 1024 -TimeoutSeconds $TimeoutSeconds `
        -Commands $cmds `
        -Markers @(
            'HKOS_FOREIGN_MOUNTED disk=1 partition=1 fs=FAT32 path=/mnt/disk1p1',
            'HKOS_REAL_APPS_SUITE_END'
        )
} catch {
    $bootErr = $_.Exception.Message
    Write-Warning "Test-HkosBoot ended with error: $bootErr"
}

$logPath = Join-Path $script:Root 'build\real-apps.log'
if (!(Test-Path -LiteralPath $logPath)) {
    throw "Serial log not found: $logPath"
}
$logText = Get-Content -Raw -LiteralPath $logPath

$apps = @(
    @{ Name = 'busybox';           PassRegex = '(?m)^HKOS_REAL_BUSYBOX_OK\r?$' },
    @{ Name = 'hello.elf';         PassRegex = '(?m)^Hello, world!' },
    @{ Name = 'RealDotNetApp.exe'; PassRegex = '(?m)^HKOS_REAL_DOTNET_OK\r?$' },
    @{ Name = 'RealDx11Demo.exe';  PassRegex = '(?m)^HKOS_REAL_DX11_GAME_OK\r?$' },
    @{ Name = 'UnRAR.exe';         PassRegex = 'UNRAR\s+[0-9]+\.[0-9]+' },
    @{ Name = 'Rar.exe';           PassRegex = 'RAR\s+[0-9]+\.[0-9]+' },
    @{ Name = 'WinRAR.exe';        PassRegex = 'HKOS_WIN_EXEC.*WinRAR\.exe' },
    @{ Name = 'winrar-installer';  PassRegex = 'HKOS_WIN_EXEC.*winrar_inst\.exe' },
    @{ Name = 'TOTALCMD64.EXE';    PassRegex = 'HKOS_WIN_EXEC.*TOTALCMD64\.EXE' },
    @{ Name = 'tcmd-installer';    PassRegex = 'HKOS_WIN_EXEC.*tcmd_inst\.exe' }
)

Write-Host ''
Write-Host '================ REAL APPS COMPATIBILITY REPORT ================'
$passed = 0
foreach ($app in $apps) {
    $n = [regex]::Escape($app.Name)
    $m = [regex]::Match($logText, "(?s)=== RUN $n ===\r?\n(.*?)(?:=== END $n ===|\z)")
    $section = if ($m.Success) { $m.Groups[1].Value } else { '' }
    $isPass = $m.Success -and ($section -match $app.PassRegex) -and ($section -notmatch 'command not found|no such file|not an executable|HKOS_WIN_EXEC_REFUSED|HKOS_WIN_DEPENDENCY_REFUSED|HKOS_USER_FAULT|HKOS_WIN_MSGBOX|missing|unresolved|unimplemented|ENOSYS|failed|error|PANIC')
    if ($isPass) { $passed++ }
    $status = if ($isPass) { 'PASS' } elseif ($m.Success) { 'FAIL' } else { 'NOT_REACHED' }

    $gaps = [System.Collections.Generic.List[string]]::new()
    foreach ($line in ($section -split "\r?\n")) {
        if ($line -match '(?i)HKOS_WIN_EXEC_REFUSED|HKOS_WIN_DEPENDENCY_REFUSED|HKOS_USER_FAULT|HKOS_WIN_MSGBOX|HKOS_LINUX_UNSUPPORTED|exited with code|not an executable|command not found|no such file|missing|unresolved|unimplemented|ENOSYS|unknown syscall|not found|failed|unsupported|stub') {
            $trim = $line.Trim()
            if ($trim -and !$gaps.Contains($trim)) { $gaps.Add($trim) }
        }
    }
    Write-Host ("{0,-12} {1,-20}" -f $status, $app.Name)
    foreach ($g in ($gaps | Select-Object -First 8)) {
        Write-Host "    gap: $g"
    }
}
Write-Host "Summary: $passed / $($apps.Count) passed. Log: $logPath"
if ($bootErr) {
    Write-Host "Boot/harness note: $bootErr"
}
