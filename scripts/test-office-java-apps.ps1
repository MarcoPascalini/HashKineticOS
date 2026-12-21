# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Portable QEMU compatibility test for Java JDK/SDK, LibreOffice, and Apache OpenOffice
# covering every tool they provide (java/javac/jar/javap/javadoc/jshell/keytool/jdeps/jlink/jmod/jps/...,
# soffice/swriter/scalc/simpress/sdraw/smath/sbase/sweb/senddoc).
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
    throw "Fixtures directory not found. Stage jdk11/libreoffice/openoffice into build\real-app-fixtures\windows or pass -FixturesDir."
}

$jdkDir = Join-Path $FixturesDir 'jdk11'
$loDir  = Join-Path $FixturesDir 'libreoffice'
$ooDir  = Join-Path $FixturesDir 'openoffice'

# Compile a real Java test class + JAR on host using the staged/host JDK if available
$work = Join-Path $env:TEMP 'hkos-office-java-work'
New-Item -ItemType Directory -Force -Path $work | Out-Null
$javaSrc = Join-Path $work 'HelloHkos.java'
$javaJar = Join-Path $work 'HelloHkos.jar'
[System.IO.File]::WriteAllText($javaSrc, "public class HelloHkos { public static void main(String[] a) { System.out.println(`"HKOS_JAVA_HELLO_OK`"); } }`n", [System.Text.UTF8Encoding]::new($false))
$hostJavac = (Get-Command javac.exe -ErrorAction SilentlyContinue).Source
$hostJar   = (Get-Command jar.exe -ErrorAction SilentlyContinue).Source
if ($hostJavac -and $hostJar) {
    & $hostJavac -d $work $javaSrc
    if ($LASTEXITCODE -eq 0) {
        Push-Location $work
        try { & $hostJar cf $javaJar 'HelloHkos.class' } finally { Pop-Location }
    }
}

$items = @()
function Add-Item([string]$Dos, [string]$Path) {
    if ($Path -and (Test-Path -LiteralPath $Path)) {
        $script:items += @{ dos = $Dos; path = $Path }
    }
}

# Java JDK/SDK tools + runtime DLLs
$jdkTools = @(
    @{ Dos='JAVA    EXE'; Name='java.exe' },
    @{ Dos='JAVAC   EXE'; Name='javac.exe' },
    @{ Dos='JAR     EXE'; Name='jar.exe' },
    @{ Dos='JAVAP   EXE'; Name='javap.exe' },
    @{ Dos='JAVADOC EXE'; Name='javadoc.exe' },
    @{ Dos='JSHELL  EXE'; Name='jshell.exe' },
    @{ Dos='KEYTOOL EXE'; Name='keytool.exe' },
    @{ Dos='JDEPS   EXE'; Name='jdeps.exe' },
    @{ Dos='JLINK   EXE'; Name='jlink.exe' },
    @{ Dos='JMOD    EXE'; Name='jmod.exe' },
    @{ Dos='JPS     EXE'; Name='jps.exe' },
    @{ Dos='JCMD    EXE'; Name='jcmd.exe' },
    @{ Dos='JSTAT   EXE'; Name='jstat.exe' },
    @{ Dos='JSTACK  EXE'; Name='jstack.exe' },
    @{ Dos='JINFO   EXE'; Name='jinfo.exe' },
    @{ Dos='JMAP    EXE'; Name='jmap.exe' },
    @{ Dos='JARSIGN EXE'; Name='jarsigner.exe' }
)
foreach ($t in $jdkTools) { Add-Item $t.Dos (Join-Path $jdkDir $t.Name) }
Add-Item 'JLI     DLL' (Join-Path $jdkDir 'jli.dll')
Add-Item 'JVM     DLL' (Join-Path $jdkDir 'server\jvm.dll')
Add-Item 'HELLOHK JAV' $javaSrc
if (Test-Path -LiteralPath $javaJar) { Add-Item 'HELLOHK JAR' $javaJar }

# LibreOffice full tool suite
$loTools = @(
    @{ Dos='LO_SOFF EXE'; Name='soffice.exe' },
    @{ Dos='LO_WRIT EXE'; Name='swriter.exe' },
    @{ Dos='LO_CALC EXE'; Name='scalc.exe' },
    @{ Dos='LO_IMPR EXE'; Name='simpress.exe' },
    @{ Dos='LO_DRAW EXE'; Name='sdraw.exe' },
    @{ Dos='LO_MATH EXE'; Name='smath.exe' },
    @{ Dos='LO_BASE EXE'; Name='sbase.exe' },
    @{ Dos='LO_WEB  EXE'; Name='sweb.exe' },
    @{ Dos='LO_SAFE EXE'; Name='soffice_safe.exe' },
    @{ Dos='LO_SEND EXE'; Name='senddoc.exe' }
)
foreach ($t in $loTools) { Add-Item $t.Dos (Join-Path $loDir $t.Name) }

# Apache OpenOffice 4 full tool suite
$ooTools = @(
    @{ Dos='OO_SOFF EXE'; Name='soffice.exe' },
    @{ Dos='OO_WRIT EXE'; Name='swriter.exe' },
    @{ Dos='OO_CALC EXE'; Name='scalc.exe' },
    @{ Dos='OO_IMPR EXE'; Name='simpress.exe' },
    @{ Dos='OO_DRAW EXE'; Name='sdraw.exe' },
    @{ Dos='OO_MATH EXE'; Name='smath.exe' },
    @{ Dos='OO_BASE EXE'; Name='sbase.exe' },
    @{ Dos='OO_WEB  EXE'; Name='sweb.exe' },
    @{ Dos='OO_SEND EXE'; Name='senddoc.exe' }
)
foreach ($t in $ooTools) { Add-Item $t.Dos (Join-Path $ooDir $t.Name) }

$disk = Join-Path $env:TEMP 'hkos-office-java-disk.img'
$manifestFile = Join-Path $env:TEMP 'hkos-office-java-manifest.json'
$pyFile = Join-Path $env:TEMP 'hkos-office-java-mkfat.py'
$manifestJson = ($items | ConvertTo-Json -Compress)

# 64 MiB FAT32 with 4 KiB clusters (sectors_per_cluster=8 -> 128 root directory entries per cluster!)
$py = @'
import json, struct, sys

def make_fat32_disk(out_path, items):
    part_start = 2048
    total_sectors = 140 * 1024 * 2  # 140 MiB (~71k clusters at spc=4 -> valid FAT32)
    part_sectors = total_sectors - part_start
    spc = 4  # 2 KiB clusters -> 64 root dir entries in 1 cluster, >65525 clusters -> valid FAT32
    reserved = 32
    num_fats = 2
    fat_sectors = 1024
    data_start = reserved + num_fats * fat_sectors
    cluster_bytes = spc * 512

    img = bytearray(total_sectors * 512)
    struct.pack_into("<BBBBBBBBII", img, 446, 0x00, 0x20, 0x21, 0x00, 0x0C, 0xFE, 0xFF, 0xFF, part_start, part_sectors)
    img[510:512] = b"\x55\xAA"

    vbr_off = part_start * 512
    img[vbr_off:vbr_off+11] = b"\xEB\x58\x90MSDOS5.0"
    struct.pack_into("<HBHBHHBHHHII", img, vbr_off + 11,
        512, spc, reserved, num_fats, 0, 0, 0xF8, 0, 63, 255, part_start, part_sectors)
    struct.pack_into("<IHHIHH", img, vbr_off + 36, fat_sectors, 0, 0, 2, 1, 6)
    img[vbr_off + 64] = 0x80
    img[vbr_off + 66] = 0x29
    struct.pack_into("<I11s8s", img, vbr_off + 67, 0x20261220, b"HKOSOFFJAVA", b"FAT32   ")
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
        clusters_needed = max(1, (len(data) + cluster_bytes - 1) // cluster_bytes)
        first_cluster = next_cluster
        for c in range(clusters_needed):
            cur = first_cluster + c
            set_fat(cur, 0x0FFFFFFF if c + 1 == clusters_needed else cur + 1)
            cl_off = (part_start + data_start + (cur - 2) * spc) * 512
            chunk = data[c * cluster_bytes : (c + 1) * cluster_bytes]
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
if ($LASTEXITCODE -ne 0) { throw 'Failed to create Office+Java FAT32 disk image' }

function Want-Suite([string]$Key) {
    if (!$Only -or $Only.Count -eq 0) { return $true }
    return ($Only -contains $Key)
}

$cmds = @(
    'mkdir /tmp/jdk',
    'mkdir /tmp/jdk/server',
    'mkdir /tmp/lo',
    'mkdir /tmp/oo'
)

if (Want-Suite 'jdk') {
    $cmds += @(
        'cp /mnt/disk1p1/JLI.DLL /tmp/jdk/jli.dll',
        'cp /mnt/disk1p1/JVM.DLL /tmp/jdk/server/jvm.dll',
        'cp /mnt/disk1p1/HELLOHK.JAV /tmp/jdk/HelloHkos.java',
        'cp /mnt/disk1p1/HELLOHK.JAR /tmp/jdk/HelloHkos.jar'
    )
    foreach ($t in $jdkTools) {
        $dos = ($t.Dos.Substring(0,8).Trim() + '.' + $t.Dos.Substring(8,3).Trim())
        $dst = "/tmp/jdk/$($t.Name)"
        $cmds += @(
            "echo === RUN jdk/$($t.Name) ===",
            "cp /mnt/disk1p1/$dos $dst",
            "chmod 755 $dst",
            "$dst -version",
            "echo === END jdk/$($t.Name) ==="
        )
    }
}

if (Want-Suite 'libreoffice') {
    foreach ($t in $loTools) {
        $dos = ($t.Dos.Substring(0,8).Trim() + '.' + $t.Dos.Substring(8,3).Trim())
        $dst = "/tmp/lo/$($t.Name)"
        $cmds += @(
            "echo === RUN libreoffice/$($t.Name) ===",
            "cp /mnt/disk1p1/$dos $dst",
            "chmod 755 $dst",
            "$dst --version",
            "echo === END libreoffice/$($t.Name) ==="
        )
    }
}

if (Want-Suite 'openoffice') {
    foreach ($t in $ooTools) {
        $dos = ($t.Dos.Substring(0,8).Trim() + '.' + $t.Dos.Substring(8,3).Trim())
        $dst = "/tmp/oo/$($t.Name)"
        $cmds += @(
            "echo === RUN openoffice/$($t.Name) ===",
            "cp /mnt/disk1p1/$dos $dst",
            "chmod 755 $dst",
            "$dst -help",
            "echo === END openoffice/$($t.Name) ==="
        )
    }
}
$cmds += 'echo HKOS_OFFICE_JAVA_SUITE_END'

$esp = New-HkosEsp 'office-java-esp' $Profile
$log = Join-Path $script:Root 'build\office-java-apps.log'
$err = Join-Path $script:Root 'build\office-java-qemu-error.log'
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

try {
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while (-not $client -and (Get-Date) -lt $deadline) {
        try { $client = [System.Net.Sockets.TcpClient]::new('127.0.0.1', $port) } catch { Start-Sleep -Milliseconds 200 }
    }
    if (-not $client) { throw "Could not connect to QEMU serial port; see $err" }
    $stream = $client.GetStream()
    $buf = New-Object byte[] 65536
    $sb = [System.Text.StringBuilder]::new()
    $sent = 0; $promptOffset = 0; $logged = 0
    $loginSent = $false; $loginAttempts = 0; $nextLogin = [datetime]::MinValue
    $escapedHwnds = @{}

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
        if ($out -match 'HKOS_PANIC|HKOS_KERNEL_FAULT') { Write-Warning "Guest panic; see $log"; break }
        if ($out -match 'HKOS_LOGIN_READY' -and $out -notmatch 'HKOS_LOGIN_OK') {
            if (!$loginSent -or ($loginAttempts -lt 5 -and (Get-Date) -ge $nextLogin)) {
                Invoke-HkosMonitor $mon @('sendkey ret')
                $loginSent = $true; $loginAttempts++; $nextLogin = (Get-Date).AddSeconds(3)
            }
        }
        $winMatches = [regex]::Matches($out, '(?m)^HKOS_WIN_PRESENT pid=(\d+) hwnd=(0x[0-9a-fA-F]+)')
        foreach ($wm in $winMatches) {
            $wkey = "$($wm.Groups[1].Value):$($wm.Groups[2].Value)"
            if (!$escapedHwnds.ContainsKey($wkey) -and $out -notmatch "(?m)^HKOS_PROCESS_EXIT pid=$($wm.Groups[1].Value) ") {
                Invoke-HkosMonitor $mon @('sendkey esc')
                $escapedHwnds[$wkey] = $true
            }
        }
        $ready = Get-HkosReadyPrompt $out $promptOffset
        $completed = $null -ne $ready
        if ($sent -lt $cmds.Count -and $completed) {
            $promptOffset = $out.Length
            $bytes = [System.Text.Encoding]::ASCII.GetBytes($cmds[$sent] + "`r")
            $stream.Write($bytes, 0, $bytes.Length)
            $sent++
            $completed = $false
        }
        if ($out -match 'HKOS_OFFICE_JAVA_SUITE_END' -and $sent -ge $cmds.Count -and $completed) { break }
        if ($p.HasExited) { break }
        Start-Sleep -Milliseconds 150
    }
} finally {
    if ($client) { $client.Close() }
    if (!$p.HasExited) { Stop-Process -Id $p.Id -Force; [void]$p.WaitForExit(15000) }
}

if (!(Test-Path -LiteralPath $log)) { throw "Serial log not found: $log" }
$logText = Get-Content -Raw -LiteralPath $log
Write-Host "================ JAVA JDK + LIBREOFFICE + OPENOFFICE REPORT ================"
$sections = [regex]::Matches($logText, '(?ms)=== RUN ([^\r\n]+) ===(.*?)=== END \1 ===')
foreach ($sec in $sections) {
    $name = $sec.Groups[1].Value.Trim()
    $body = $sec.Groups[2].Value
    $unimpl  = @([regex]::Matches($body, '(?m)^.*HKOS_WIN_UNIMPLEMENTED.*$') | ForEach-Object { $_.Value.Trim() } | Select-Object -Unique)
    $refused = @([regex]::Matches($body, '(?m)^.*(?:HKOS_WIN_EXEC_REFUSED|HKOS_WIN_DEPENDENCY_REFUSED).*$') | ForEach-Object { $_.Value.Trim() } | Select-Object -Unique)
    $faults  = @([regex]::Matches($body, '(?m)^.*(?:HKOS_USER_FAULT|HKOS_WIN_FAULT).*$') | ForEach-Object { $_.Value.Trim() } | Select-Object -Unique)
    $exits   = @([regex]::Matches($body, '(?m)^HKOS_PROCESS_EXIT .*$') | ForEach-Object { $_.Value.Trim() })
    Write-Host "--- $name ---"
    if ($exits.Count -gt 0)   { Write-Host "  Exits:   " ($exits -join ' | ') }
    if ($refused.Count -gt 0) { foreach ($r in $refused) { Write-Host "  REFUSED: $r" } }
    if ($unimpl.Count -gt 0)  { foreach ($u in $unimpl)  { Write-Host "  UNIMPL:  $u" } }
    if ($faults.Count -gt 0)  { foreach ($f in $faults)  { Write-Host "  FAULT:   $f" } }
}
Write-Host "Full serial log: $log"
if (!$Diagnostic) {
    # A returned shell prompt and a completed batch can include failed launches.
    foreach ($suite in @('libreoffice','openoffice')) {
        if (!(Want-Suite $suite)) {continue}
        $probe=$sections | Where-Object {$_.Groups[1].Value.Trim() -eq "$suite/soffice.exe"} | Select-Object -First 1
        if (!$probe) {throw "Missing $suite launcher test. See $log"}
        $body=$probe.Groups[2].Value
        if ($body -match 'HKOS_(USER_FAULT|WIN_UNIMPLEMENTED|WIN_EXEC_REFUSED|WIN_DEPENDENCY_REFUSED)|not an executable|command not found' -or
            $body -notmatch 'HKOS_PROCESS_EXIT pid=\d+ name=soffice\.exe code=0\s' -or
            $body -notmatch '(?im)^(?:Apache )?(?:LibreOffice|OpenOffice)\s+\d+\.') {
            throw "$suite did not report a version and exit cleanly. See $log"
        }
    }

    if ($logText -notmatch 'HKOS_FOREIGN_MOUNTED disk=1 partition=1 fs=FAT32') { throw "Office+Java FAT32 disk did not mount as FAT32. See $log" }
    if ($logText -notmatch 'HKOS_OFFICE_JAVA_SUITE_END') { throw "Suite did not reach HKOS_OFFICE_JAVA_SUITE_END. See $log" }
    if ($logText -match 'HKOS_PANIC|HKOS_KERNEL_FAULT') { throw "Guest panicked. See $log" }
}
