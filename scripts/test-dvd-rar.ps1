param([switch]$Gui)
$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
$app=if ($Gui) {'WinRAR'} else {'UnRAR'}
$name="dvd-$app"
$dir="build/$name-esp"
New-Item -ItemType Directory -Force -Path $dir | Out-Null
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive=[IO.Compression.ZipFile]::OpenRead((Resolve-Path dvd/GAMES.ZIP).Path)
try {
    [IO.Compression.ZipFileExtensions]::ExtractToFile($archive.GetEntry("$app.exe"),(Join-Path (Resolve-Path $dir).Path "$app.exe"),$true)
} finally { $archive.Dispose() }
if (!$Gui) {
    Copy-Item build/real-app-fixtures/busybox "$dir/busybox"
    @"
import struct,zlib,pathlib
p=pathlib.Path('$dir')
def header(kind,flags,body):
    data=struct.pack('<BHH',kind,flags,len(body)+7)+body
    return struct.pack('<H',zlib.crc32(data)&65535)+data
payload=b'Extracted inside HKOS'
name=b'rar-check.txt'
body=struct.pack('<IIBIIBBHI',len(payload),len(payload),2,zlib.crc32(payload),0x5c210000,20,48,len(name),32)+name
(p/'check.rar').write_bytes(b'Rar!\x1a\x07\0'+header(115,0,bytes(6))+header(116,32768,body)+payload+header(123,16384,b''))
(p/'expected.txt').write_bytes(payload)
"@ | python -
    if ($LASTEXITCODE) {throw 'Failed to prepare archive'}
}
$commands=@("hk portable /mnt/disk0p1/$app.exe",$app,'echo RAR_DONE')
$markers=@("HKOS_PROCESS_EXIT .*name=$app\.exe code=0\b",'(?m)^RAR_DONE\s*$')
$options=@{}
if ($Gui) {
    $options.CaptureOnMarker='HKOS_WIN_PRESENT'
    # Dismiss the startup dialog before closing the main window.
    $actions=@('sendkey esc')+(@('info status')*12)+@('screendump build/rar-main.ppm','sendkey alt-f4')
    $options.MonitorSteps=@(foreach ($action in $actions) {@{After='HKOS_WIN_PRESENT';WaitForCapture=$true;Command=$action}})
    $markers+='HKOS_WIN_PRESENT'
 } else {
    $commands=@($commands[0], 'UnRAR e -y C:/mnt/disk0p1/check.rar C:/tmp/', '/mnt/disk0p1/busybox sh -c "/mnt/disk0p1/busybox cmp /tmp/rar-check.txt /mnt/disk0p1/expected.txt && echo RAR_MATCH"', 'echo RAR_DONE')
    $markers+='(?m)^RAR_MATCH\s*$'
}
Test-HkosBoot -Name $name -Profile debug -CpuModel max -Cpus 2 -MemoryMB 1536 -TimeoutSeconds 260 -Commands $commands -Markers $markers -FailurePattern 'HKOS_USER_FAULT|HKOS_KERNEL_FAULT|HKOS_CALLBACK_FAIL|HKOS_WIN_UNIMPLEMENTED|HKOS_PROCESS_EXIT [^\r\n]*code=(?!0\b)' @options

if ($Gui -and (Select-String -Quiet -Path "build/$name.log" -Pattern 'HKOS_WIN_CLASS_MISSING')) {
    throw 'WinRAR requested an unavailable window class. Inspect the guest log.'
}
