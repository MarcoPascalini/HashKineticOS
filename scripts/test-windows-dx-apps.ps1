# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Portable QEMU compatibility test for real-world Windows PE, .NET, and DirectX apps.
# Uses a FAT32 test disk (/mnt/disk1p1) and short $env:TEMP screendump paths.
param(
    [int]$TimeoutSeconds = 300,
    [int]$Cpus = 4,
    [int]$MemoryMB = 1024,
    [string]$Profile = 'debug',
    [switch]$NoBuild,
    [string]$FixturesDir = '',
    [string]$ScreenshotDir = '',
    [switch]$Diagnostic,
    [string[]]$Only = @()
)

. (Join-Path $PSScriptRoot 'hkos.ps1')
if (!$NoBuild) { Build-Hkos $Profile }

if (!$FixturesDir) {
    $candidates = @(
        (Join-Path $script:Root 'build\real-app-fixtures\windows'),
        'D:\Proiecte-AI\MadOS\build\real-app-fixtures\windows'
    )
    foreach ($c in $candidates) {
        if (Test-Path -LiteralPath $c) { $FixturesDir = $c; break }
    }
}
if (!$FixturesDir -or !(Test-Path -LiteralPath $FixturesDir)) {
    throw "Windows/DX fixtures directory not found. Stage fixtures into build\real-app-fixtures\windows or pass -FixturesDir."
}

$probeWork = Join-Path $env:TEMP 'hkos-win-dx-probes'
New-Item -ItemType Directory -Force -Path $probeWork | Out-Null

# Compile in-repo DX11 and .NET probes
$dxProbe = Join-Path $probeWork 'RealDx11Demo.exe'
& rustc --edition 2021 -C panic=abort -C opt-level=s -C link-arg=/ENTRY:mainCRTStartup -C link-arg=/SUBSYSTEM:CONSOLE (Join-Path $script:Root 'tools\dx11_probe.rs') -o $dxProbe
if ($LASTEXITCODE -ne 0) { throw 'DX11 probe compilation failed' }

$fx = "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319"
$csc = Join-Path $fx 'csc.exe'
$hasCsc = Test-Path -LiteralPath $csc
$sumExe = Join-Path $probeWork 'SumSquares.exe'
$byteExe = Join-Path $probeWork 'ByteScan.exe'
$rtExe = Join-Path $probeWork 'RuntimeProbe.exe'
$dlgExe = Join-Path $probeWork 'DialogProbe.exe'
if ($hasCsc) {
    & $csc /nologo /target:exe /platform:x64 /optimize+ "/out:$sumExe" (Join-Path $script:Root 'tools\SumSquares.cs')
    if ($LASTEXITCODE -ne 0) { throw 'SumSquares.cs compilation failed' }
    & $csc /nologo /target:exe /platform:x64 /optimize+ "/out:$byteExe" (Join-Path $script:Root 'tools\ByteScan.cs')
    if ($LASTEXITCODE -ne 0) { throw 'ByteScan.cs compilation failed' }
    & $csc /nologo /target:exe /platform:x64 /optimize+ "/out:$rtExe" (Join-Path $script:Root 'tools\RuntimeProbe.cs')
    if ($LASTEXITCODE -ne 0) { throw 'RuntimeProbe.cs compilation failed' }
    & $csc /nologo /target:winexe /platform:x64 /optimize+ '/r:System.Windows.Forms.dll' "/out:$dlgExe" (Join-Path $script:Root 'tools\DialogProbe.cs')
    if ($LASTEXITCODE -ne 0) { throw 'DialogProbe.cs compilation failed' }
}

$dotnetHost = (Get-Command dotnet.exe -ErrorAction SilentlyContinue).Source
$hostfxr = $null
if ($dotnetHost) {
    $fxrRoot = Join-Path (Split-Path -Parent $dotnetHost) 'host\fxr'
    if (Test-Path -LiteralPath $fxrRoot) {
        $hostfxr = Get-ChildItem -LiteralPath $fxrRoot -Filter 'hostfxr.dll' -Recurse -ErrorAction SilentlyContinue | Sort-Object FullName -Descending | Select-Object -First 1 -ExpandProperty FullName
    }
}

# Build FAT32 manifest
$items = @()
function Add-DiskItem([string]$Dos, [string]$Path) {
    if ($Path -and (Test-Path -LiteralPath $Path)) {
        $script:items += @{ dos = $Dos; path = $Path }
    }
}

Add-DiskItem 'SAMPLE  TXT' (Join-Path $script:Root 'tools\SumSquares.cs')
Add-DiskItem '7Z      EXE' (Join-Path $FixturesDir '7zip\7z.exe')
Add-DiskItem '7Z      DLL' (Join-Path $FixturesDir '7zip\7z.dll')
Add-DiskItem '7ZFM    EXE' (Join-Path $FixturesDir '7zip\7zFM.exe')
Add-DiskItem 'STYLERS XML' (Join-Path $FixturesDir 'notepadpp\stylers.model.xml')
Add-DiskItem 'LANGS   XML' (Join-Path $FixturesDir 'notepadpp\langs.model.xml')
Add-DiskItem 'LOCAL   XML' (Join-Path $FixturesDir 'notepadpp\doLocalConf.xml')
Add-DiskItem 'NPP     EXE' (Join-Path $FixturesDir 'notepadpp\notepad++.exe')
Add-DiskItem 'KEEPASS EXE' (Join-Path $FixturesDir 'keepass\KeePass.exe')
Add-DiskItem 'SUIKA3  EXE' (Join-Path $FixturesDir 'suika3\suika3-win64.exe')
Add-DiskItem 'DX11DEMOEXE' $dxProbe
if ($hasCsc) {
    Add-DiskItem 'SUMSQ   EXE' $sumExe
    Add-DiskItem 'BYTESCANEXE' $byteExe
    Add-DiskItem 'RTPROBE EXE' $rtExe
    Add-DiskItem 'DIALOG  EXE' $dlgExe
}
if ($dotnetHost) {
    Add-DiskItem 'DOTNET  EXE' $dotnetHost
    if ($hostfxr) { Add-DiskItem 'HOSTFXR DLL' $hostfxr }
}

$disk = Join-Path $env:TEMP 'hkos-win-dx-disk.img'
$manifestFile = Join-Path $env:TEMP 'hkos-win-dx-manifest.json'
$pyFile = Join-Path $env:TEMP 'hkos-win-dx-mkfat.py'
$manifestJson = ($items | ConvertTo-Json -Compress)
if ($items.Count -eq 1) { $manifestJson = '[' + $manifestJson + ']' }

$py = @'
import json, struct, sys

def make_fat32_disk(out_path, items):
    # 64 MiB FAT32 disk image: MBR at LBA 0, FAT32 partition at LBA 2048
    part_start = 2048
    total_sectors = 64 * 1024 * 2
    part_sectors = total_sectors - part_start
    reserved = 32
    num_fats = 2
    fat_sectors = 1024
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
    struct.pack_into("<I11s8s", img, vbr_off + 67, 0x20261220, b"HKOSWINDX  ", b"FAT32   ")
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

with open(sys.argv[2], "r", encoding="utf-8") as mf:
    make_fat32_disk(sys.argv[1], json.load(mf))
'@

[System.IO.File]::WriteAllText($pyFile, $py, [System.Text.UTF8Encoding]::new($false))
[System.IO.File]::WriteAllText($manifestFile, $manifestJson, [System.Text.UTF8Encoding]::new($false))
& $script:Python $pyFile $disk $manifestFile
if ($LASTEXITCODE -ne 0) { throw 'Failed to create FAT32 disk image' }

function Want-Suite([string]$Key) {
    if (!$Only -or $Only.Count -eq 0) { return $true }
    return ($Only -contains $Key)
}

$cmds = @(
    'mkdir /tmp/apps',
    'cp /mnt/disk1p1/SAMPLE.TXT /tmp/apps/sample.txt'
)

if (Want-Suite '7z') {
    $cmds += @(
        'echo === RUN 7z.exe ===',
        'cp /mnt/disk1p1/7Z.EXE /tmp/apps/7z.exe',
        'cp /mnt/disk1p1/7Z.DLL /tmp/apps/7z.dll',
        'chmod 755 /tmp/apps/7z.exe',
        '/tmp/apps/7z.exe i',
        '/tmp/apps/7z.exe a /tmp/apps/test.7z /tmp/apps/sample.txt',
        '/tmp/apps/7z.exe t /tmp/apps/test.7z',
        'mkdir /tmp/apps/7zout',
        '/tmp/apps/7z.exe x -y -o/tmp/apps/7zout /tmp/apps/test.7z',
        'get-filehash /tmp/apps/sample.txt',
        'get-filehash /tmp/apps/7zout/sample.txt',
        'echo === END 7z.exe ==='
    )
}
if (Want-Suite '7zfm') {
    $cmds += @(
        'echo === RUN 7zFM.exe ===',
        'cp /mnt/disk1p1/7Z.DLL /tmp/apps/7z.dll',
        'cp /mnt/disk1p1/7ZFM.EXE /tmp/apps/7zFM.exe',
        'chmod 755 /tmp/apps/7zFM.exe',
        '/tmp/apps/7zFM.exe &',
        'echo === END 7zFM.exe ==='
    )
}
if (Want-Suite 'npp') {
    $cmds += @(
        'echo === RUN notepad++.exe ===',
        'cp /mnt/disk1p1/NPP.EXE /tmp/apps/notepad++.exe',
        'cp /mnt/disk1p1/STYLERS.XML /tmp/apps/stylers.xml',
        'cp /mnt/disk1p1/LANGS.XML /tmp/apps/langs.xml',
        'cp /mnt/disk1p1/LOCAL.XML /tmp/apps/doLocalConf.xml',
        'chmod 755 /tmp/apps/notepad++.exe',
        '/tmp/apps/notepad++.exe -multiInst -nosession /tmp/apps/sample.txt &',
        'echo === END notepad++.exe ==='
    )
}
if ($hasCsc -and (Want-Suite 'dotnet-probes')) {
    $cmds += @(
        'echo === RUN SumSquares.exe ===',
        'cp /mnt/disk1p1/SUMSQ.EXE /tmp/apps/SumSquares.exe',
        'chmod 755 /tmp/apps/SumSquares.exe',
        '/tmp/apps/SumSquares.exe 12 "two words"',
        'echo === END SumSquares.exe ===',
        'echo === RUN ByteScan.exe ===',
        'cp /mnt/disk1p1/BYTESCAN.EXE /tmp/apps/ByteScan.exe',
        'chmod 755 /tmp/apps/ByteScan.exe',
        '/tmp/apps/ByteScan.exe /tmp/apps sample.txt',
        'echo === END ByteScan.exe ===',
        'echo === RUN RuntimeProbe.exe ===',
        'cp /mnt/disk1p1/RTPROBE.EXE /tmp/apps/RuntimeProbe.exe',
        'chmod 755 /tmp/apps/RuntimeProbe.exe',
        '/tmp/apps/RuntimeProbe.exe',
        'echo === END RuntimeProbe.exe ==='
    )
}
if (Want-Suite 'keepass') {
    $cmds += @(
        'echo === RUN KeePass.exe ===',
        'cp /mnt/disk1p1/KEEPASS.EXE /tmp/apps/KeePass.exe',
        'chmod 755 /tmp/apps/KeePass.exe',
        '/tmp/apps/KeePass.exe --help',
        'echo === END KeePass.exe ==='
    )
}
if ($dotnetHost -and (Want-Suite 'dotnet-host')) {
    $cmds += @(
        'echo === RUN dotnet.exe ===',
        'cp /mnt/disk1p1/DOTNET.EXE /tmp/apps/dotnet.exe',
        $(if ($hostfxr) { 'mkdir -p /tmp/apps/host/fxr/8.0.0'; 'cp /mnt/disk1p1/HOSTFXR.DLL /tmp/apps/host/fxr/8.0.0/hostfxr.dll' }),
        'chmod 755 /tmp/apps/dotnet.exe',
        '/tmp/apps/dotnet.exe --info',
        'echo === END dotnet.exe ==='
    )
}
if (Want-Suite 'dx11-probe') {
    $cmds += @(
        'echo === RUN RealDx11Demo.exe ===',
        'cp /mnt/disk1p1/DX11DEMO.EXE /tmp/apps/RealDx11Demo.exe',
        'chmod 755 /tmp/apps/RealDx11Demo.exe',
        '/tmp/apps/RealDx11Demo.exe',
        'echo === END RealDx11Demo.exe ==='
    )
}
if (Want-Suite 'suika3') {
    $cmds += @(
        'echo === RUN suika3-win64.exe ===',
        'cp /mnt/disk1p1/SUIKA3.EXE /tmp/apps/suika3-win64.exe',
        'chmod 755 /tmp/apps/suika3-win64.exe',
        '/tmp/apps/suika3-win64.exe',
        'echo === END suika3-win64.exe ==='
    )
}
$cmds += 'echo HKOS_WIN_DX_SUITE_END'

function Convert-PpmToPng([string]$PpmPath, [string]$PngPath) {
    $convPy = @'
import struct, sys, zlib
data = open(sys.argv[1], 'rb').read()
assert data[:2] == b'P6', 'Expected binary PPM P6'
i = 2
def next_tok():
    global i
    while i < len(data) and data[i] in b' \t\r\n#':
        if data[i] == ord('#'):
            while i < len(data) and data[i] != ord('\n'): i += 1
        else:
            i += 1
    j = i
    while j < len(data) and data[j] not in b' \t\r\n': j += 1
    tok = data[i:j]; i = j; return tok
w = int(next_tok()); h = int(next_tok()); m = int(next_tok())
i += 1
raw = data[i:i + w * h * 3]
def chunk(tag, body):
    return struct.pack('>I', len(body)) + tag + body + struct.pack('>I', zlib.crc32(tag + body) & 0xffffffff)
rows = b''.join(b'\x00' + raw[y*w*3:(y+1)*w*3] for y in range(h))
png = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(rows, 6)) + chunk(b'IEND', b'')
open(sys.argv[2], 'wb').write(png)
'@
    & $script:Python -c $convPy $PpmPath $PngPath
    if ($LASTEXITCODE -ne 0) { throw "Failed to convert $PpmPath to $PngPath" }
}

# Boot QEMU directly so we control short $env:TEMP screendump paths and GUI Escape handling.
$esp = New-HkosEsp 'win-dx-apps-esp' $Profile
$log = Join-Path $script:Root 'build\win-dx-apps.log'
$err = Join-Path $script:Root 'build\win-dx-apps-qemu-error.log'
if (Test-Path -LiteralPath $log) { Remove-Item -LiteralPath $log -Force }
$port = Get-FreePort
$mon = Get-FreePort
$qemuArgs = (Get-QemuArgs $esp $MemoryMB $Cpus $disk -CpuModel 'max') + @(
    '-display', 'none',
    '-serial', "tcp:127.0.0.1:$port,server=on,wait=on",
    '-monitor', "tcp:127.0.0.1:$mon,server=on,wait=off"
)
$sp = @{ FilePath = $script:Qemu; ArgumentList = $qemuArgs; PassThru = $true; RedirectStandardError = $err }
if (($PSVersionTable.PSEdition -eq 'Desktop') -or $IsWindows) { $sp.WindowStyle = 'Hidden' }
$p = Start-Process @sp
$client = $null
$capturedShots = @()

try {
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while (-not $client -and (Get-Date) -lt $deadline) {
        try { $client = [System.Net.Sockets.TcpClient]::new('127.0.0.1', $port) } catch { Start-Sleep -Milliseconds 200 }
    }
    if (-not $client) { throw "Could not connect to QEMU serial port; see $err" }
    $stream = $client.GetStream()
    $buf = New-Object byte[] 65536
    $sb = [System.Text.StringBuilder]::new()
    $sent = 0
    $promptOffset = 0
    $logged = 0
    $loginSent = $false
    $loginAttempts = 0
    $nextLogin = [datetime]::MinValue
    $escapedPids = @{}
    $dxShotTaken = $false
    $cmdSentAt = Get-Date
    $lastPromptNudge = [datetime]::MinValue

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
        if ($out -match 'HKOS_PANIC|HKOS_KERNEL_FAULT') {
            Write-Warning "Guest kernel panic/fault detected; see $log"
            break
        }
        if ($out -match 'HKOS_LOGIN_READY' -and $out -notmatch 'HKOS_LOGIN_OK') {
            if (!$loginSent -or ($loginAttempts -lt 5 -and (Get-Date) -ge $nextLogin)) {
                Invoke-HkosMonitor $mon @('sendkey ret')
                $loginSent = $true; $loginAttempts++; $nextLogin = (Get-Date).AddSeconds(3)
            }
        }
        # Capture screenshot on DX11 present or GUI window present, and send Escape to dismiss modal/GUI windows
        if ($ScreenshotDir -and !$dxShotTaken -and $out -match 'HKOS_DX11_GRAY_OK') {
            New-Item -ItemType Directory -Force -Path $ScreenshotDir | Out-Null
            $tmpPpm = Join-Path $env:TEMP 'hkos_wdx_dx11.ppm'
            Start-Sleep -Seconds 2
            Invoke-HkosMonitor $mon @("screendump `"$($tmpPpm.Replace('\', '/'))`"")
            $pngOut = Join-Path $ScreenshotDir 'win-dx-dx11-probe.png'
            Convert-PpmToPng $tmpPpm $pngOut
            $capturedShots += $pngOut
            $dxShotTaken = $true
        }
        $winMatches = [regex]::Matches($out, '(?m)^HKOS_WIN_PRESENT pid=(\d+) hwnd=(0x[0-9a-fA-F]+)')
        foreach ($wm in $winMatches) {
            $gpid = $wm.Groups[1].Value
            $ghwnd = $wm.Groups[2].Value
            $wkey = "${gpid}:${ghwnd}"
            if (!$escapedPids.ContainsKey($wkey) -and $out -notmatch "(?m)^HKOS_PROCESS_EXIT pid=$gpid ") {
                if ($ScreenshotDir) {
                    New-Item -ItemType Directory -Force -Path $ScreenshotDir | Out-Null
                    $tmpPpm = Join-Path $env:TEMP "hkos_wdx_p${gpid}_${ghwnd}.ppm"
                    Start-Sleep -Seconds 1
                    Invoke-HkosMonitor $mon @("screendump `"$($tmpPpm.Replace('\', '/'))`"")
                    $pngOut = Join-Path $ScreenshotDir "win-dx-gui-pid${gpid}-${ghwnd}.png"
                    Convert-PpmToPng $tmpPpm $pngOut
                    $capturedShots += $pngOut
                }
                Invoke-HkosMonitor $mon @('sendkey esc')
                $escapedPids[$wkey] = $true
                # Refresh shell prompt after background GUI telemetry lines.
                $cr = [System.Text.Encoding]::ASCII.GetBytes("`r")
                $stream.Write($cr, 0, $cr.Length)
            }
        }

        $ready = Get-HkosReadyPrompt $out $promptOffset
        $completed = $null -ne $ready
        if (!$completed -and $sent -lt $cmds.Count -and $out.Length -gt $promptOffset) {
            # Background GUI apps (e.g. 7zFM.exe) can emit HKOS_WIN_PRESENT repaints after `/home/user> `,
            # hiding the bare prompt from Get-HkosReadyPrompt. Send a bare CR to refresh the prompt.
            $tail = $out.Substring($promptOffset)
            if ($tail -match '(?m)^/[^\r\n>\x1b]*[>$] ' -and ((Get-Date) - $lastPromptNudge).TotalSeconds -ge 3) {
                $cr = [System.Text.Encoding]::ASCII.GetBytes("`r")
                $stream.Write($cr, 0, $cr.Length)
                $lastPromptNudge = Get-Date
            }
        }
        if ($sent -lt $cmds.Count -and $completed) {
            # Give background GUI apps up to 6s to present before advancing to the next section.
            $prevCmd = if ($sent -gt 0) { $cmds[$sent - 1] } else { '' }
            $waitSeconds = 6
            if ($prevCmd -match '^/tmp/apps/(7zFM|notepad\+\+)\.exe .*&$') {
                $waitSeconds = 45
                $segment = $out.Substring($promptOffset)
                if ($segment -match 'HKOS_WIN_EXEC pid=(\d+) ') {
                    $appPid = $Matches[1]
                    if ($segment -match "HKOS_(PROCESS_EXIT|WIN_PRESENT|USER_FAULT) pid=$appPid ") { $waitSeconds = 6 }
                }
            }
            if ($prevCmd.EndsWith('&') -and ((Get-Date) - $cmdSentAt).TotalSeconds -lt $waitSeconds) {
                Start-Sleep -Milliseconds 300
                continue
            }
            $promptOffset = $out.Length
            $bytes = [System.Text.Encoding]::ASCII.GetBytes($cmds[$sent] + "`r")
            $stream.Write($bytes, 0, $bytes.Length)
            $sent++
            $cmdSentAt = Get-Date
            $completed = $false
        }
        if ($out -match 'HKOS_WIN_DX_SUITE_END' -and $sent -ge $cmds.Count -and $completed) {
            if ($ScreenshotDir) {
                New-Item -ItemType Directory -Force -Path $ScreenshotDir | Out-Null
                $tmpPpm = Join-Path $env:TEMP 'hkos_wdx_final.ppm'
                Start-Sleep -Seconds 1
                Invoke-HkosMonitor $mon @("screendump `"$($tmpPpm.Replace('\', '/'))`"")
                $pngOut = Join-Path $ScreenshotDir 'win-dx-suite-final.png'
                Convert-PpmToPng $tmpPpm $pngOut
                $capturedShots += $pngOut
            }
            break
        }
        if ($p.HasExited) { break }
        Start-Sleep -Milliseconds 200
    }
} finally {
    if ($client) { $client.Close() }
    if (!$p.HasExited) { Stop-Process -Id $p.Id -Force; [void]$p.WaitForExit(15000) }
}

if (!(Test-Path -LiteralPath $log)) { throw "Serial log not found: $log" }
$logText = Get-Content -Raw -LiteralPath $log

Write-Host "================ WINDOWS / .NET / DIRECTX REPORT ================"
$sections = [regex]::Matches($logText, '(?ms)=== RUN ([^\r\n]+) ===(.*?)=== END \1 ===')
foreach ($sec in $sections) {
    $name = $sec.Groups[1].Value.Trim()
    $body = $sec.Groups[2].Value
    $unimpl = @([regex]::Matches($body, '(?m)^.*HKOS_WIN_UNIMPLEMENTED.*$') | ForEach-Object { $_.Value.Trim() } | Select-Object -Unique)
    $refused = @([regex]::Matches($body, '(?m)^.*(?:HKOS_WIN_EXEC_REFUSED|HKOS_WIN_DEPENDENCY_REFUSED).*$') | ForEach-Object { $_.Value.Trim() } | Select-Object -Unique)
    $stopped = @([regex]::Matches($body, '(?m)^.*HKOS_WIN_STOPPED.*$') | ForEach-Object { $_.Value.Trim() } | Select-Object -Unique)
    $faults = @([regex]::Matches($body, '(?m)^.*(?:HKOS_USER_FAULT|HKOS_WIN_CLR_FAIL|HKOS_CLR_ERROR|HKOS_WIN_CLR_UNSUPPORTED|HKOS_WIN_FAULT).*$') | ForEach-Object { $_.Value.Trim() } | Select-Object -Unique)
    $exits = @([regex]::Matches($body, '(?m)^HKOS_PROCESS_EXIT .*$') | ForEach-Object { $_.Value.Trim() })
    Write-Host "--- APP: $name ---"
    if ($exits.Count -gt 0) { Write-Host "  Exits:   " ($exits -join ' | ') }
    if ($refused.Count -gt 0) { foreach ($r in $refused) { Write-Host "  REFUSED: $r" } }
    if ($unimpl.Count -gt 0) { foreach ($u in $unimpl) { Write-Host "  UNIMPL:  $u" } }
    if ($stopped.Count -gt 0) { foreach ($s in $stopped) { Write-Host "  STOPPED: $s" } }
    if ($faults.Count -gt 0) { foreach ($f in $faults) { Write-Host "  FAULT:   $f" } }
}
if ($capturedShots.Count -gt 0) {
    Write-Host "Screenshots captured:"
    foreach ($s in $capturedShots) { Write-Host "  $s" }
}
Write-Host "Full serial log: $log"

if (!$Diagnostic) {
    if ($logText -notmatch 'HKOS_WIN_DX_SUITE_END') { throw "Suite did not reach HKOS_WIN_DX_SUITE_END. See $log" }
    if ($logText -match 'HKOS_PANIC|HKOS_KERNEL_FAULT') { throw "Guest panicked during suite. See $log" }
    if ((Want-Suite 'dx11-probe') -and $logText -notmatch 'HKOS_DX11_GRAY_OK') { throw "RealDx11Demo.exe did not report HKOS_DX11_GRAY_OK. See $log" }
    if ($hasCsc -and (Want-Suite 'dotnet-probes')) {
        if ($logText -notmatch 'HKOS_RUNTIME_OK') { throw "RuntimeProbe.exe did not report HKOS_RUNTIME_OK. See $log" }
        if ($logText -notmatch 'name=SumSquares\.exe code=0') { throw "SumSquares.exe did not exit 0. See $log" }
        if ($logText -notmatch 'name=ByteScan\.exe code=0') { throw "ByteScan.exe did not exit 0. See $log" }
    }
    if (Want-Suite '7z') {
        $expected=(Get-FileHash -LiteralPath (Join-Path $script:Root 'tools/SumSquares.cs') -Algorithm SHA256).Hash
        if ([regex]::Matches($logText,'(?m)^HKOS_PROCESS_EXIT pid=\d+ name=7z\.exe code=0\s*$').Count -ne 4 -or
            [regex]::Matches($logText,"(?i)$expected").Count -lt 2) {
            throw "7-Zip failed to list, create, test or round-trip the sample file. See $log"
        }
    }
    if (Want-Suite '7zfm') {
        if ($logText -notmatch 'HKOS_WIN_EXEC pid=(\d+) path=/tmp/apps/7zFM\.exe ') { throw '7-Zip File Manager did not start' }
        $fmPid = $Matches[1]
        if ($logText -notmatch "HKOS_WIN_PRESENT pid=$fmPid " -or
            $logText -match "HKOS_(WIN_UNIMPLEMENTED|USER_FAULT) pid=$fmPid |HKOS_PROCESS_EXIT pid=$fmPid .* code=(?!0\b)") {
            throw "7-Zip File Manager failed to present or terminated abnormally. See $log"
        }
    }
    if (Want-Suite 'npp') {
        if ($logText -notmatch 'HKOS_WIN_EXEC pid=(\d+) path=/tmp/apps/notepad\+\+\.exe ') {throw 'Notepad++ did not start'}
        $editorPid=$Matches[1]
        if ($logText -notmatch "HKOS_WIN_WINDOW pid=$editorPid .*title=.*sample\.txt" -or
            $logText -notmatch "HKOS_WIN_PRESENT pid=$editorPid " -or
            $logText -match "HKOS_(WIN_UNIMPLEMENTED|USER_FAULT) pid=$editorPid ") {
            throw "Notepad++ did not present the sample document. See $log"
        }
    }
    if (Want-Suite 'suika3') {
        if ($logText -notmatch 'Cannot open file "main\.ray"') { throw "suika3-win64.exe did not reach engine startup. See $log" }
    }
}
