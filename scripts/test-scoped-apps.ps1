$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
$name='scoped-apps'
$dir="build/$name-esp"
New-Item -ItemType Directory -Force -Path $dir | Out-Null
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive=[IO.Compression.ZipFile]::OpenRead((Resolve-Path dvd/GAMES.ZIP).Path)
try {
    foreach ($file in @('7z.exe','7z.dll')) {
        $entry=$archive.GetEntry($file)
        if (!$entry) {throw "Missing $file in GAMES.ZIP"}
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry,(Join-Path (Resolve-Path $dir).Path $file),$true)
    }
} finally { $archive.Dispose() }
Copy-Item build/real-app-fixtures/hello.elf $dir
Copy-Item build/real-app-fixtures/ld-linux-x86-64.so.2,build/real-app-fixtures/libc.so.6,build/real-app-fixtures/busybox $dir
Test-HkosBoot -Name $name -Profile debug -CpuModel max -Cpus 2 -MemoryMB 1536 -TimeoutSeconds 230 -Commands @(
'whoami',
'hk portable /mnt/disk0p1/7z.exe',
'which 7z',
'7z i',
'cp /bin/hk /tmp/localhk',
'chmod 755 /tmp/localhk',
'/tmp/localhk install /mnt/disk0p1/busybox',
'which busybox',
'busybox echo LOCAL_OK',
'hk install /mnt/disk0p1/hello.elf',
'hello.elf',
'cp /bin/hello /tmp/nativeprobe',
'hk portable /tmp/nativeprobe /tmp/absent',
'which nativeprobe',
'hk portable /tmp/nativeprobe',
'hk portable /tmp/nativeprobe',
'nativeprobe installed',
'sudo hk portable /bin/hello',
'stat /Applications/hello/hello',
'echo INSTALL_FINISHED'
) -Markers @('(?m)^INSTALL_FINISHED\s*$')

$log=Get-Content -Raw build/scoped-apps.log
foreach ($marker in @('^Discovered 7z.dll','^Discovered ld-linux-x86-64.so.2','^Discovered libc.so.6','^Formats:', '^Codecs:', '^Installed /home/user/\.local/apps/busybox/busybox', '^LOCAL_OK', '^Hello, world!', '^nativeprobe: not found','^hk portable failed: /Applications/nativeprobe already exists', "^Hello from a native HKOS program! .*args='installed'")) {
    if ($log -notmatch "(?m)$marker") {throw "Missing $marker"}
}
foreach ($app in @('7z.exe','busybox','hello.elf','nativeprobe')) {
    if ($log -notmatch ("(?m)^HKOS_PROCESS_EXIT pid=\d+ name="+[regex]::Escape($app)+" code=0\s*$")) { throw "Failed $app" }
}
if ($log -match 'HKOS_USER_FAULT|HKOS_KERNEL_FAULT') {throw 'Guest fault'}
