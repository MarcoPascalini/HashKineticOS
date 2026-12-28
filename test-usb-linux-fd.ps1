param([string]$ProjectRoot=$PSScriptRoot, [int]$TimeoutSeconds=190, [switch]$NoBuild, [switch]$WindowsGuest, [switch]$Wow64, [switch]$RegistryReboot)
$ErrorActionPreference='Stop'
. (Join-Path $ProjectRoot 'scripts/hkos.ps1')
. (Join-Path $PSScriptRoot 'scripts/usb-fixture.ps1')
if (!$NoBuild) { Build-Hkos debug }
$id=[guid]::NewGuid().ToString('N')
$disk=Join-Path $script:Root "build/fd-$id.img"
$elf=Join-Path $script:Root "build/fd-$id.elf"
$guest='linux'
$tag='LINUX'
$program='STALE'
$shortName='STALE      '
if ($WindowsGuest -or $Wow64) {
    $guest='win'
    $arch='x64'
    if ($Wow64) { $guest='wow64'; $arch='x86' }
    $tag='WIN'
    $program='STALE.EXE'
    $shortName='STALE   EXE'
    $cl=Get-ChildItem "C:\Program Files*\Microsoft Visual Studio\*\*\VC\Tools\MSVC\*\bin\Hostx64\$arch\cl.exe" | Sort-Object FullName | Select-Object -Last 1
    $lib=Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\Lib\*\um\$arch\kernel32.lib" | Sort-Object FullName | Select-Object -Last 1
    if (!$cl -or !$lib) { throw 'MSVC x64 and Windows SDK required' }
    $libs=@($lib.FullName)
    if (!$Wow64) { $libs+=Join-Path $lib.DirectoryName 'ntdll.lib'; $libs+=Join-Path $lib.DirectoryName 'ole32.lib'; $libs+=Join-Path $lib.DirectoryName 'advapi32.lib' }
    $flags=@()
    if ($RegistryReboot) { $flags+= '/DHKOS_REG_BOOT' }
    $obj="$elf.obj"
    $asmObj="$elf.unwind.obj"
    try {
        if (!$Wow64) {
            & (Join-Path $cl.DirectoryName 'ml64.exe') /nologo /c "/Fo$asmObj" (Join-Path $PSScriptRoot 'tests/unwind_transfer.asm')
            if ($LASTEXITCODE) { throw 'Unwind probe assembly failed' }
            $libs+=$asmObj
        }
        & $cl.FullName /nologo /O1 /GS- /Zl @flags "/Fo$obj" (Join-Path $PSScriptRoot 'tests/usb_fd.c') /link /nodefaultlib /entry:mainCRTStartup /subsystem:console "/out:$elf" @libs
        if ($LASTEXITCODE) { throw 'PE build failed' }
    } finally { if (Test-Path $asmObj) { Remove-Item -LiteralPath $asmObj }; if (Test-Path $obj) { Remove-Item -LiteralPath $obj } }
} else {
rustc (Join-Path $PSScriptRoot 'tests/usb_fd.rs') --target x86_64-unknown-none -C panic=abort -C opt-level=s -C relocation-model=static -C strip=symbols -o $elf
if ($LASTEXITCODE) { throw 'ELF build failed' }
}
$f=[IO.File]::Open($disk,'CreateNew')
try {
    try {
        $f.SetLength(8MB)
        Write-HkosProbeFat16 $f 8
        $code=[IO.File]::ReadAllBytes($elf)
        $clusters=[int][Math]::Ceiling($code.Length/1024.0)
        if ($clusters -lt 1 -or $clusters -gt 1024) { throw 'Unexpected probe length' }
        foreach ($fat in 1,65) {
            $f.Position=$fat*512+6
            for ($i=0;$i -lt $clusters;$i++) {
                $next=if ($i+1 -eq $clusters) {65535} else {4+$i}
                $f.Write([BitConverter]::GetBytes([uint16]$next),0,2)
            }
        }
        $entry=[byte[]]::new(32)
        [Text.Encoding]::ASCII.GetBytes($shortName).CopyTo($entry,0)
        $entry[11]=32; $entry[26]=3
        [BitConverter]::GetBytes([int]$code.Length).CopyTo($entry,28)
        $f.Position=129*512+32; $f.Write($entry,0,32)
        $f.Position=163*512; $f.Write($code,0,$code.Length)
    } finally { $f.Dispose() }
    $extra=@('-device','qemu-xhci,id=xhci','-drive',"if=none,id=target,format=raw,file=`"$disk`"",'-device','usb-storage,id=removable,bus=xhci.0,drive=target')
    if ($RegistryReboot) {
        if ($guest -ne 'win') { throw 'RegistryReboot requires WindowsGuest' }
        $volume=Join-Path $script:Root "build/hive-$id.img"
        $stream=[IO.File]::Open($volume,'CreateNew')
        try {
            $stream.SetLength(64MB)
            $stream.Dispose()
            foreach ($phase in 'write','reload') {
                $markers=@('HKOS_PERSIST_MOUNTED disk=1 fs=HKFS2','HKOS_PROCESS_EXIT pid=\d+ name=STALE\.EXE code=0\s')
                if ($phase -eq 'write') { $markers+='HKOS_REG_WRITE_OK' }
                else { $markers+=@('fs=HKFS2 restored=[1-9]','HKOS_REG_TYPES_OK','HKOS_REG_RELOAD_OK') }
                Test-HkosBoot -Name "registry-$phase" -Disk $volume -Profile debug -MemoryMB 1536 -Cpus 2 -CpuModel max -TimeoutSeconds $TimeoutSeconds -ExtraArgs $extra -Commands @("/mnt/disk2p0/$program") -Markers $markers
                if (Select-String 'HKOS_USER_FAULT|HKOS_KERNEL_FAULT|HKOS_PANIC|HKOS_WIN_UNIMPLEMENTED' (Join-Path $script:Root "build/registry-$phase.log")) { throw 'Registry guest fault' }
            }
        } finally { $stream.Dispose(); Remove-Item -LiteralPath $volume }
        return
    }
    $commands=@("/mnt/disk1p0/$program",'echo FD_DONE')
    if ($guest -eq 'win') { $commands=@("/mnt/disk1p0/$program")+$commands }
    Test-HkosBoot -Name "usb-$guest-fd" -Profile debug -MemoryMB 1536 -Cpus 2 -CpuModel max -TimeoutSeconds $TimeoutSeconds -ExtraArgs $extra -Commands $commands -MonitorSteps @(@{After="(?m)^HKOS_${tag}_FD_READY\s*$";Command='device_del removable'}) -Markers @('HKOS_DRIVE_GONE disk=1 partition=0 fs=FAT16',"(?m)^HKOS_${tag}_FD_EIO\s*$","HKOS_PROCESS_EXIT pid=\d+ name=$([regex]::Escape($program)) code=0\s",'(?m)^FD_DONE\s*$')
    $serial = Get-Content -Raw (Join-Path $script:Root "build/usb-$guest-fd.log")
    if ($guest -eq 'win' -and $serial -notmatch '(?s)HKOS_REG_WRITE_OK.*HKOS_PROCESS_EXIT pid=\d+ name=STALE\.EXE code=0\s.*HKOS_REG_RELOAD_OK.*HKOS_WIN_ENV_OK.*HKOS_FRAME_SEARCH_OK.*HKOS_FILTER_CHAIN_OK.*HKOS_C_SCOPE_OK.*HKOS_UNWIND_TRANSFER_OK.*HKOS_EVENT_FLAGS_OK.*HKOS_SUSPENDED_START_OK.*HKOS_THREAD_ALIAS_OK.*HKOS_GUID_OK.*HKOS_CRT_EXCEPTION_OK.*HKOS_CRT_BUFFER_OK.*HKOS_VM_EX_OK.*HKOS_SPARSE_RESERVE_OK.*HKOS_VM_QUERY_OK.*HKOS_JIT_VIEWS_OK.*HKOS_RESERVED_SECTION_OK.*HKOS_LARGE_VIEW_OK.*HKOS_NT_VIEW_OUTPUT_OK.*HKOS_NT_VIEW_OK.*HKOS_SECTION_ALIAS_OK.*HKOS_RX_FILE_OK.*HKOS_CRT_POSITION_OK') {
        throw 'Missing Windows memory, section or CRT position evidence'
    }
    if ($serial -match 'HKOS_USER_FAULT|HKOS_KERNEL_FAULT|HKOS_PANIC|HKOS_WIN_UNIMPLEMENTED') { throw 'Guest fault or missing API' }
    if ($serial -notmatch "(?s)HKOS_${tag}_FD_READY.*HKOS_DRIVE_GONE disk=1 partition=0 fs=FAT16.*HKOS_${tag}_FD_EIO.*HKOS_PROCESS_EXIT pid=\d+ name=$([regex]::Escape($program)) code=0\s") {
        throw 'Missing ordered open, detach, error and clean exit evidence'
    }
} finally {
    Remove-Item -LiteralPath $elf
    Remove-Item -LiteralPath $disk
}
