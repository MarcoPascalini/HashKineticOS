# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Real-world application compatibility test: boots HKOS2 and runs staged unmodified
# Linux static/dynamic ELF64, .NET, DirectX 11/Win32, WinRAR, and Total Commander
# binaries from a FAT32 disk, reporting PASS/FAIL and missing DLLs/exports/syscalls.
param([int]$TimeoutSeconds = 180, [int]$Cpus = 4, [string]$Profile = 'debug', [switch]$NoBuild, [switch]$WinRarOnly, [switch]$WindowsStages, [switch]$LinuxOnly,[switch]$Forms,[switch]$Wpf,[switch]$Runtime)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
if (!$NoBuild) { Build-Hkos $Profile }

$fixturesDir = Join-Path $script:Root 'build\real-app-fixtures'
if (!(Test-Path -LiteralPath $fixturesDir)) {
    throw "Missing fixtures directory: $fixturesDir"
}

$winrarInst = Get-ChildItem -LiteralPath $fixturesDir -Filter 'winrar-x64-*.exe' | Select-Object -First 1
$tcmdInst = Get-ChildItem -LiteralPath $fixturesDir -Filter 'tcmd*x64.exe' | Select-Object -First 1

$menuProbe=Join-Path $fixturesDir 'menu.exe'
& rustc --edition 2021 -C panic=abort -C opt-level=s -C link-arg=/ENTRY:mainCRTStartup -C link-arg=/SUBSYSTEM:CONSOLE (Join-Path $script:Root 'tools/menu_probe.rs') -o $menuProbe
if ($LASTEXITCODE -ne 0) { throw 'Menu probe compilation failed' }
$dxProbe=Join-Path $fixturesDir 'dxcheck.exe'
& rustc --edition 2021 -C panic=abort -C opt-level=s -C link-arg=/ENTRY:mainCRTStartup -C link-arg=/SUBSYSTEM:CONSOLE (Join-Path $script:Root 'tools/dx11_probe.rs') -o $dxProbe
if ($LASTEXITCODE -ne 0) { throw 'DX11 probe compilation failed' }
$required = @(
    @{ Name = 'menu.exe'; Dos = 'MENU    EXE'; Path = $menuProbe },
    @{ Name = 'busybox';              Dos = 'BUSYBOX ELF';  Path = (Join-Path $fixturesDir 'busybox') },
    @{ Name = 'ld-linux-x86-64.so.2'; Dos = 'LDLINUX SO2';  Path = (Join-Path $fixturesDir 'ld-linux-x86-64.so.2') },
    @{ Name = 'libc.so.6';            Dos = 'LIBC    SO6';  Path = (Join-Path $fixturesDir 'libc.so.6') },
    @{ Name = 'hello.elf';            Dos = 'HELLO   ELF';  Path = (Join-Path $fixturesDir 'hello.elf') },
    @{ Name = 'RealDotNetApp.exe';    Dos = 'DOTNET  EXE';  Path = (Join-Path $fixturesDir 'RealDotNetApp.exe') },
    @{ Name = 'RealDx11Demo.exe';     Dos = 'DX11DEMOEXE';  Path = $dxProbe },
    @{ Name = 'UnRAR.exe';            Dos = 'UNRAR   EXE';  Path = (Join-Path $fixturesDir 'rar_ext\UnRAR.exe') },
    @{ Name = 'Rar.exe';              Dos = 'RAR     EXE';  Path = (Join-Path $fixturesDir 'rar_ext\Rar.exe') },
    @{ Name = 'WinRAR.exe';           Dos = 'WINRAR  EXE';  Path = (Join-Path $fixturesDir 'rar_ext\WinRAR.exe') },
    @{ Name = 'winrar-installer';     Dos = 'WINRAR_IEXE';  Path = if ($winrarInst) { $winrarInst.FullName } else { '' } },
    @{ Name = 'TOTALCMD64.EXE';       Dos = 'TOTALCMDGZ ';  Path = (Join-Path $fixturesDir 'tc_ext\TOTALCMD64.EXE'); Gzip = $true },
    @{ Name = 'tcmd-installer';       Dos = 'TCMD_I  EXE';  Path = if ($tcmdInst) { $tcmdInst.FullName } else { '' } }
)

$focusedNames = @('menu.exe','WinRAR.exe','winrar-installer')
$stageNames = @('menu.exe','Rar.exe','UnRAR.exe','RealDotNetApp.exe','bytescan.exe','RealDx11Demo.exe')
if ($LinuxOnly) { $required=@($required | Where-Object { $_.Name -in @('busybox','hello.elf','ld-linux-x86-64.so.2','libc.so.6') }) }
if (($WindowsStages -and $WinRarOnly) -or ($LinuxOnly -and ($WindowsStages -or $WinRarOnly))) { throw 'Choose one test suite' }
if ($WindowsStages) {
    $required = @($required | Where-Object { $_.Name -in $stageNames })
    $required+=@{ Name='sample.txt'; Dos='SAMPLE  TXT'; Path=(Join-Path $script:Root 'tools/SumSquares.cs') }
    $scanner=Join-Path $fixturesDir 'bytescan.exe'
    & "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:exe /platform:x64 /optimize+ "/out:$scanner" (Join-Path $script:Root 'tools/ByteScan.cs')
    if ($LASTEXITCODE -ne 0) {throw 'ByteScan compile failed'}
    $expectedScan=@(& $scanner (Join-Path $script:Root 'tools') ByteScan.cs)
    if ($LASTEXITCODE -ne 0 -or $expectedScan.Count -ne 4) {throw 'ByteScan reference failed'}
    $required+=@{ Name='input.txt'; Dos='INPUT   TXT'; Path=(Join-Path $script:Root 'tools/ByteScan.cs') }
    $required+=@{ Name='bytescan.exe'; Dos='BYTESCANEXE'; Path=$scanner }
    $managed = Join-Path $fixturesDir 'SumSquares.exe'
    & "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:exe /platform:x64 /optimize+ "/out:$managed" (Join-Path $script:Root 'tools/SumSquares.cs')
    if ($LASTEXITCODE -ne 0) { throw 'Managed calculation compilation failed' }
    ($required | Where-Object Name -eq 'RealDotNetApp.exe').Path = $managed
}
if ($WinRarOnly) { $required = @($required | Where-Object { $_.Name -in $focusedNames -or $_.Name -eq "UnRAR.exe" }) }
$dialogTest=$Forms -or $Wpf
if ($Runtime) {
    if ($dialogTest -or $WindowsStages -or $LinuxOnly -or $WinRarOnly) {throw 'Choose one test suite'}
    $runtimeExe=Join-Path $fixturesDir 'modern.exe'
    $legacyExe=Join-Path $fixturesDir 'classic.exe'
    $sdk=Get-ChildItem "$env:ProgramFiles\dotnet\sdk\8.*" -Directory | Sort-Object Name -Descending | Select-Object -First 1
    $ref=Get-ChildItem "$env:ProgramFiles\dotnet\packs\Microsoft.NETCore.App.Ref\8.*" -Directory | Sort-Object Name -Descending | Select-Object -First 1
    $references=@(Get-ChildItem "$($ref.FullName)\ref\net8.0\*.dll" | ForEach-Object {"/r:$($_.FullName)"})
    & dotnet "$($sdk.FullName)\Roslyn\bincore\csc.dll" /nologo /nostdlib /target:exe /platform:x64 /optimize+ "/out:$runtimeExe" @references (Join-Path $script:Root 'tools/RuntimeProbe.cs')
    if ($LASTEXITCODE -ne 0) {throw 'Runtime probe compilation failed'}
    & "$env:windir\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:exe /platform:x64 /optimize+ "/out:$legacyExe" (Join-Path $script:Root 'tools/RuntimeProbe.cs')
    if ($LASTEXITCODE -ne 0) {throw 'Framework probe compilation failed'}
    $required=@(@{Name='modern.exe';Dos='MODERN  EXE';Path=$runtimeExe},@{Name='classic.exe';Dos='CLASSIC EXE';Path=$legacyExe})
}
if ($dialogTest) {
    if (($Forms -and $Wpf) -or $LinuxOnly -or $WindowsStages -or $WinRarOnly) {throw 'Choose one test suite'}
    $fx="$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319"
    $dialogExe=Join-Path $fixturesDir 'dialog.exe'
    $refs=@(if ($Wpf) { @('/define:WPF','/r:System.Xaml.dll',"/r:$fx\WPF\PresentationFramework.dll","/r:$fx\WPF\PresentationCore.dll","/r:$fx\WPF\WindowsBase.dll") } else { @('/r:System.Windows.Forms.dll') })
    & "$fx\csc.exe" /nologo /target:winexe /platform:x64 /optimize+ "/out:$dialogExe" @refs (Join-Path $script:Root 'tools/DialogProbe.cs')
    if ($LASTEXITCODE -ne 0) {throw 'Dialog compilation failed'}
    $required=@(@{Name='dialog.exe';Dos='DIALOG  EXE';Path=$dialogExe})
}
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

with open(sys.argv[2], "r", encoding="utf-8") as mf:
    make_fat32_disk(sys.argv[1], json.load(mf))
'@

if ($dialogTest) {$manifestJson='['+$manifestJson+']'}
$pyFile = Join-Path $script:Root 'build\real-apps-gen.py'
$manifestFile = Join-Path $script:Root 'build\real-apps-manifest.json'
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $pyFile) | Out-Null
[System.IO.File]::WriteAllText($pyFile, $py, [System.Text.UTF8Encoding]::new($false))
[System.IO.File]::WriteAllText($manifestFile, $manifestJson, [System.Text.UTF8Encoding]::new($false))
try {
    & $script:Python $pyFile $disk $manifestFile
    if ($LASTEXITCODE -ne 0) { throw 'Failed to generate real-apps FAT32 test disk' }
} finally {
    Remove-Item -LiteralPath $pyFile, $manifestFile -Force -ErrorAction SilentlyContinue
}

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
    '/tmp/apps/busybox basename /home/user/sample.txt',
    '/tmp/apps/busybox dirname /home/user/sample.txt',
    '/tmp/apps/busybox cp /tmp/apps/busybox /tmp/apps/copy.bin',
    '/tmp/apps/busybox sha256sum /tmp/apps/copy.bin',
    '/tmp/apps/busybox mkdir /tmp/apps/nested',
    '/tmp/apps/busybox cp /tmp/apps/copy.bin /tmp/apps/nested/check.bin',
    '/tmp/apps/busybox sha256sum /tmp/apps/nested/../nested/check.bin',
    '/tmp/apps/busybox mv /tmp/apps/copy.bin /tmp/apps/renamed.bin',
    '/tmp/apps/busybox sha256sum /tmp/apps/./renamed.bin',
    '/tmp/apps/busybox wc -c /tmp/apps/renamed.bin',
    'echo === END busybox ===',
    'echo === RUN BusyBox paths and expr ===',
    '/tmp/apps/busybox dirname /tmp/apps/nested/check.bin',
    '/tmp/apps/busybox realpath /tmp/apps/nested/.././renamed.bin',
    '/tmp/apps/busybox expr 113 + 204',
    'echo === END BusyBox paths and expr ===',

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

    'echo === RUN menu.exe ===',
    'cp /mnt/disk1p1/MENU.EXE /tmp/apps/menu.exe',
    'chmod 755 /tmp/apps/menu.exe',
    '/tmp/apps/menu.exe',
    'echo === END menu.exe ===',
    'echo === RUN WinRAR.exe ===',
    'cp /mnt/disk1p1/WINRAR.EXE /tmp/apps/WinRAR.exe',
    'chmod 755 /tmp/apps/WinRAR.exe',
    'cp /mnt/disk1p1/MENU.EXE sample.bin',
    '/tmp/apps/WinRAR.exe a -cfg- -inul -y test.rar sample.bin',
    'cp /mnt/disk1p1/UNRAR.EXE /tmp/apps/verify.exe',
    'chmod 755 /tmp/apps/verify.exe',
    'mkdir verify',
    '/tmp/apps/verify.exe e -y test.rar verify/',
    'get-filehash verify/sample.bin',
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

if ($LinuxOnly) {
    $end=[array]::IndexOf($cmds,'echo === END hello.elf ===')
    if ($end -lt 0) {throw 'Linux commands missing'}
    $cmds=$cmds[0..$end]+@('echo HKOS_REAL_APPS_SUITE_END')
}
if ($WinRarOnly) {
    $first = [array]::IndexOf($cmds,'echo === RUN menu.exe ===')
    $last = [array]::IndexOf($cmds,'echo === END winrar-installer ===')
    if ($first -lt 0 -or $last -lt $first) { throw 'WinRAR test commands missing' }
    $cmds = @('mkdir /tmp/apps') + $cmds[$first..$last] + @('echo HKOS_REAL_APPS_SUITE_END')
}
if ($WindowsStages) {
    $ordered = @('mkdir /tmp/apps','cp /mnt/disk1p1/SAMPLE.TXT /tmp/apps/sample.txt')
    foreach ($appName in $stageNames) {
        if ($appName -eq 'bytescan.exe'){
            $ordered+=@('echo === RUN bytescan.exe ===','cp /mnt/disk1p1/BYTESCAN.EXE /tmp/apps/bytescan.exe','chmod 755 /tmp/apps/bytescan.exe','cp /mnt/disk1p1/INPUT.TXT /tmp/apps/input.txt','/tmp/apps/bytescan.exe /tmp/apps input.txt','echo === END bytescan.exe ===')
            continue
        }
        $first=[array]::IndexOf($cmds,"echo === RUN $appName ===")
        $last=[array]::IndexOf($cmds,"echo === END $appName ===")
        if ($first -lt 0 -or $last -lt $first) { throw "Missing $appName commands" }
        foreach ($line in $cmds[$first..$last]) {
            switch ($line) {
                '/tmp/apps/dotnet.exe' { $ordered += @('/tmp/apps/dotnet.exe','/tmp/apps/dotnet.exe 12 "two words"','/tmp/apps/dotnet.exe 7 seven','/tmp/apps/dotnet.exe 5 quiet','/tmp/apps/dotnet.exe --help','/tmp/apps/dotnet.exe --paths','/tmp/apps/dotnet.exe --read','/tmp/apps/dotnet.exe --write','/tmp/apps/dotnet.exe --binary') }
                '/tmp/apps/Rar.exe -?' { $ordered += @('cp /mnt/disk1p1/MENU.EXE sample.bin','/tmp/apps/Rar.exe a -cfg- -m3 -y sample.rar sample.bin') }
                '/tmp/apps/UnRAR.exe -?' { $ordered += @('mkdir extracted','/tmp/apps/UnRAR.exe e -y sample.rar extracted/','get-filehash extracted/sample.bin') }
                default { $ordered += $line }
            }
        }
    }
    $cmds = $ordered + @('echo HKOS_REAL_APPS_SUITE_END')
}
$escapeTarget='/tmp/apps/winrar_inst.exe'
if ($dialogTest) {
    $escapeTarget='/tmp/apps/dialog.exe'
    $cmds=@('mkdir /tmp/apps','cp /mnt/disk1p1/DIALOG.EXE /tmp/apps/dialog.exe','chmod 755 /tmp/apps/dialog.exe','/tmp/apps/dialog.exe','echo HKOS_REAL_APPS_SUITE_END')
}
if ($Runtime) {
    $escapeTarget=''
    $cmds=@('mkdir /tmp/apps')
    foreach ($fixture in 'classic','modern') {
        $cmds+=@("cp /mnt/disk1p1/$($fixture.ToUpperInvariant()).EXE /tmp/apps/$fixture.exe","chmod 755 /tmp/apps/$fixture.exe","/tmp/apps/$fixture.exe")
    }
    $cmds+='echo HKOS_REAL_APPS_SUITE_END'
}
$escapedPid = $null
$bootErr = $null
try {
    Test-HkosBoot -Profile $Profile -EscapedPid ([ref]$escapedPid) -EscapeOnWindow $escapeTarget -Name 'real-apps' -Disk $disk -Cpus $Cpus -MemoryMB 1024 -TimeoutSeconds $TimeoutSeconds `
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
$logText = (Get-Content -Raw -LiteralPath $logPath) -replace "`r", ""
if ($Runtime) {
    if ($bootErr) {throw $bootErr}
    foreach ($fixture in 'classic','modern') {
        $section=[regex]::Match($logText,"(?ms)^HKOS_WIN_CLR_START pid=(\d+) path=/tmp/apps/$fixture\.exe .*?^HKOS_PROCESS_EXIT pid=\1 name=$fixture\.exe code=0\r?$")
        if (!$section.Success -or $section.Value -notmatch '(?ms)^HKOS\.Tests\.RuntimeProbe\r?$.*^RuntimeProbe\r?$.*^HKOS\.Tests\r?$.*^System\.Int32\r?$.*^Report\r?$.*^HKOS\.Tests\.RuntimeProbe\r?$.*^HKOS_INVOKE_OK\r?$.*^HKOS_ASYNC_OK\r?$.*^HKOS_RUNTIME_OK\r?$') {throw "Runtime validation failed for $fixture"}
        Write-Host "PASS $fixture reflection, thread, task and compiler-generated async"
    }
    return
}
if ($dialogTest) {
    $framework=if ($Wpf){'WPF'}else{'WinForms'}
    if ($bootErr -or !$escapedPid -or $logText -notmatch "(?m)^HKOS_EDITOR_OK" -or $logText -notmatch "HKOS_WIN_MSGBOX pid=$escapedPid caption=.$framework document" -or
        $logText -notmatch "HKOS_WIN_MSGBOX_RESULT pid=$escapedPid 2" -or $logText -notmatch '(?m)^HKOS_MANAGED_CANCEL_OK\r?$' -or
        $logText -notmatch "HKOS_PROCESS_EXIT pid=$escapedPid name=dialog.exe code=0") {throw "$framework modal test incomplete"}
    Write-Host "PASS $framework dialog returned Cancel and editor keyboard round-trip passed"
    return
}

$apps = @(
    @{ Name = 'busybox';           PassRegex = '(?m)^HKOS_REAL_BUSYBOX_OK\r?$' },
    @{ Name = 'hello.elf';         PassRegex = '(?m)^Hello, world!' },
    @{ Name = 'RealDotNetApp.exe'; PassRegex = '(?m)^HKOS_REAL_DOTNET_OK\r?$' },
    @{ Name = 'RealDx11Demo.exe';  PassRegex = '(?m)^HKOS_DX11_GRAY_OK\r?$' },
    @{ Name = 'UnRAR.exe';         PassRegex = 'UNRAR\s+[0-9]+\.[0-9]+' },
    @{ Name = 'Rar.exe';           PassRegex = 'RAR\s+[0-9]+\.[0-9]+' },
    @{ Name = 'menu.exe';          PassRegex = '(?m)^HKOS_PROCESS_EXIT pid=\d+ name=menu\.exe code=0\r?$' },
    @{ Name = 'WinRAR.exe';        PassRegex = '(?m)^HKOS_PROCESS_EXIT pid=\d+ name=WinRAR\.exe code=0\r?$' },
    @{ Name = 'winrar-installer';  PassRegex = '(?m)^HKOS_PROCESS_EXIT pid=\d+ name=winrar_inst\.exe code=255\r?$' },
    @{ Name = 'TOTALCMD64.EXE';    PassRegex = 'HKOS_WIN_EXEC.*TOTALCMD64\.EXE' },
    @{ Name = 'tcmd-installer';    PassRegex = 'HKOS_WIN_EXEC.*tcmd_inst\.exe' }
)

Write-Host ''
Write-Host '================ REAL APPS COMPATIBILITY REPORT ================'
if ($LinuxOnly) {
    $apps=@($apps | Where-Object { $_.Name -in @('busybox','hello.elf') })
    $apps+=@{Name='BusyBox paths and expr';PassRegex='(?ms)^/tmp/apps/nested\r?$.*^/tmp/apps/renamed\.bin\r?$.*^317\r?$'}
    $busySize=(Get-Item (Join-Path $fixturesDir 'busybox')).Length
    $busyHash=(Get-FileHash -Algorithm SHA256 (Join-Path $fixturesDir 'busybox')).Hash
    ($apps | Where-Object Name -eq 'busybox').PassRegex='(?ms)^HKOS_REAL_BUSYBOX_OK\r?$.*^sample\.txt\r?$.*^/home/user\r?$.*^'+$busyHash+'\s+/tmp/apps/copy\.bin\r?$.*^'+$busyHash+'\s+/tmp/apps/nested/\.\./nested/check\.bin\r?$.*^'+$busyHash+'\s+/tmp/apps/\./renamed\.bin\r?$.*^\s*'+$busySize+'\s+/tmp/apps/renamed\.bin\r?$'
}
if ($WinRarOnly) { $apps = @($apps | Where-Object { $_.Name -in $focusedNames }) }
if ($WindowsStages) {
    $apps+=@{Name='bytescan.exe'; PassRegex='(?m)^'+($expectedScan -join '\r?\n')+'\r?$'}
    $apps = foreach ($appName in $stageNames) { $apps | Where-Object Name -eq $appName }
    ($apps | Where-Object Name -eq 'RealDotNetApp.exe').PassRegex = '(?m)^338350\r?$'
    $expectedHash=(Get-FileHash -Algorithm SHA256 $menuProbe).Hash
}
$passed = 0
foreach ($app in $apps) {
    $n = [regex]::Escape($app.Name)
    $m = [regex]::Match($logText, "(?s)=== RUN $n ===\r?\n(.*?)(?:=== END $n ===|\z)")
    $section = if ($m.Success) { $m.Groups[1].Value } else { '' }
    $isPass = $m.Success -and ($section -match $app.PassRegex) -and ($section -notmatch 'command not found|no such file|not an executable|HKOS_WIN_EXEC_REFUSED|HKOS_WIN_DEPENDENCY_REFUSED|HKOS_USER_FAULT|HKOS_WIN_MSGBOX|missing|unresolved|unimplemented|ENOSYS|failed|error|PANIC')
    if ($WindowsStages) {
        $exe = switch ($app.Name) { 'RealDotNetApp.exe' {'dotnet.exe'} 'RealDx11Demo.exe' {'dx11demo.exe'} default {$app.Name} }
        $exitPattern='(?m)^HKOS_PROCESS_EXIT pid=\d+ name='+[regex]::Escape($exe)+' code=0\r?$'
        $isPass = $m.Success -and ($section -match $exitPattern) -and ($section -match $app.PassRegex) -and ($section -notmatch 'HKOS_USER_FAULT|HKOS_WIN_UNIMPLEMENTED|HKOS_WIN_STOPPED|HKOS_WIN_MSGBOX|PANIC')
        if ($app.Name -eq 'RealDotNetApp.exe') {
            $isPass = $isPass -and ([regex]::Matches($section,$exitPattern).Count -eq 9) -and
                ($section -match '(?ms)^338350\r?$.*^Result for two words\r?\n650\r?$.*^Result for seven\r?\n140\r?$.*^55\r?$.*^SumSquares number label\r?$.*^archive\.tar\.gz\r?\n\.gz\r?\nmixed\.case\r?$.*^HKOS_CLR_PATH_READ_OK\r?$.*^HKOS_CLR_WRITE_OK\r?$.*^HKOS_CLR_BINARY_OK\r?$') -and ($section -notmatch 'Result for quiet') -and
                ($section -notmatch 'HKOS_WIN_CLR_FAILED|HKOS_WIN_CLR_INVALID')
        }
        if ($app.Name -eq 'UnRAR.exe') { $isPass = $isPass -and ($section -match "(?m)^$expectedHash\s+/home/user/extracted/sample\.bin") }
    }
    if ($app.Name -eq 'WinRAR.exe') {
        $hash=(Get-FileHash -Algorithm SHA256 $menuProbe).Hash
        $isPass = $isPass -and ($section -match '(?m)^HKOS_PROCESS_EXIT pid=\d+ name=verify\.exe code=0\r?$') -and ($section -match "(?m)^$hash\s+/home/user/verify/sample\.bin")
    }
    if ($app.Name -eq 'winrar-installer') {
        # This test launches and cancels setup. It never accepts the license.
        $isPass = $isPass -and !$bootErr -and ($escapedPid -match '^\d+$') -and
            ($section -match "(?m)^HKOS_WIN_WINDOW pid=$escapedPid ") -and
            ($section -match "(?m)^HKOS_PROCESS_EXIT pid=$escapedPid name=winrar_inst\.exe code=255\r?$")
    }
    if ($isPass) { $passed++ }
    $status = if ($isPass) { 'PASS' } elseif ($m.Success) { 'FAIL' } else { 'NOT_REACHED' }

    $gaps = [System.Collections.Generic.List[string]]::new()
    foreach ($line in ($section -split "\r?\n")) {
        if ($line -match '(?i)HKOS_WIN_EXEC_REFUSED|HKOS_WIN_DEPENDENCY_REFUSED|HKOS_USER_FAULT|HKOS_WIN_MSGBOX|HKOS_LINUX_UNSUPPORTED|exited with code|not an executable|command not found|no such file|missing|unresolved|unimplemented|ENOSYS|unknown syscall|not found|failed|unsupported|stub') {
            $trim = $line.Trim()
            if ($trim -and !$gaps.Contains($trim)) { $gaps.Add($trim) }
        }
    }
    $label = switch ($app.Name) {
        'winrar-installer' { 'WinRAR installer launch and cancel' }
        'RealDx11Demo.exe' { 'DX11 shaders, input layout, streaming, copy, Draw and DrawIndexed, pixel readback, resize, output and fullscreen' }
        'RealDotNetApp.exe' { if ($WindowsStages) { 'SumSquares.exe' } else { $app.Name } }
        default { $app.Name }
    }
    Write-Host ("{0,-12} {1,-20}" -f $status, $label)
    foreach ($g in ($gaps | Select-Object -First 8)) {
        Write-Host "    gap: $g"
    }
}
Write-Host "Summary: $passed / $($apps.Count) passed. Log: $logPath"
if ($bootErr) {
    Write-Host "Boot/harness note: $bootErr"
}

if ($WinRarOnly -and ($bootErr -or $passed -ne $apps.Count)) { throw "WinRAR suite incomplete ($passed/$($apps.Count))" }

if ($WindowsStages -and ($bootErr -or $passed -ne $stageNames.Count)) { throw "Windows stages incomplete ($passed/$($stageNames.Count))" }

if ($LinuxOnly -and ($bootErr -or $passed -ne $apps.Count)) {throw 'Linux application tests incomplete'}
