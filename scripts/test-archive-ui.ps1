$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
$name='archive-ui'
$dir="build/$name-esp"
New-Item -ItemType Directory -Force -Path $dir | Out-Null
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive=[IO.Compression.ZipFile]::OpenRead((Resolve-Path dvd/GAMES.ZIP).Path)
try {
    foreach ($file in @('7zFM.exe','7z.dll','7-zip.dll','License.txt')) {
        [IO.Compression.ZipFileExtensions]::ExtractToFile($archive.GetEntry($file),(Join-Path (Resolve-Path $dir).Path $file),$true)
    }
} finally { $archive.Dispose() }
try { Test-HkosBoot -Name $name -Profile debug -CpuModel max -Cpus 2 -MemoryMB 2048 -TimeoutSeconds 180 -CaptureOnMarker "HKOS_WIN_PRESENT" -MonitorSteps @(@{After='HKOS_WIN_PRESENT';WaitForCapture=$true;Command='sendkey alt-f4'}) -Commands @('hk portable /mnt/disk0p1/7zFM.exe','7zFM') -Markers @('HKOS_WIN_EXEC .*7zFM.exe','HKOS_PROCESS_EXIT .*name=7zFM.exe code=0')
} finally {
    $log = Get-Content -Raw build/archive-ui.log
    if ($log -match 'HKOS_USER_FAULT|HKOS_KERNEL_FAULT|HKOS_CALLBACK_FAIL|HKOS_WIN_UNIMPLEMENTED|HKOS_PROCESS_EXIT .*name=7zFM.exe code=(?!0\b)') {
        throw '7-Zip failed. See build/archive-ui.log'
    }
}
