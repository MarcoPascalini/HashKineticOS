# Windows-native x86 MSVC and no_std Linux x86_64 fixtures.
param([ValidateSet("debug","release")][string]$Profile="release",[switch]$NoBuild)
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
Push-Location $root
$oldPath=$env:PATH
try {
New-Item -ItemType Directory -Force build|Out-Null
$vc=(Get-ChildItem 'C:\Program Files*\Microsoft Visual Studio\*\*\VC\Tools\MSVC\*\bin\Hostx64\x86\cl.exe'|Sort-Object FullName|Select-Object -Last 1).Directory.FullName
$sdk=(Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\Lib\*\um\x86\User32.lib'|Sort-Object FullName|Select-Object -Last 1).Directory.Parent.Parent.Name
$kit="C:\Program Files (x86)\Windows Kits\10"
$env:PATH="$vc;$env:PATH"
& "$vc\cl.exe" /nologo /O1 /GS- /Zl /I"$vc\..\..\..\include" /I"$kit\Include\$sdk\um" /I"$kit\Include\$sdk\shared" /I"$kit\Include\$sdk\ucrt" /Fobuild\gui32.obj /Febuild\gui32.exe tools\gui32_probe.c /link /nodefaultlib /entry:entry /subsystem:windows /fixed /dynamicbase:no /libpath:"$kit\Lib\$sdk\um\x86" kernel32.lib user32.lib gdi32.lib
if($LASTEXITCODE){throw 'x86 compiler failed'}
rustc --edition 2021 --target x86_64-unknown-none -C opt-level=s -C panic=abort -C relocation-model=static tools/wayland_probe.rs -o build/wayprobe.elf
if($LASTEXITCODE){throw 'Linux fixture compilation failed'}
$env:PATH=$oldPath
$start=Get-Date
./test-compat-e2e.ps1 -Profile $Profile -NoBuild:$NoBuild -TimeoutSeconds 200 -Gui32 build/gui32.exe -Wayland build/wayprobe.elf
foreach($name in 'before-escape','active'){
    if((Get-Item "build/compat-e2e-$name.ppm").LastWriteTime -lt $start){throw "Stale frame $name"}
}
python scripts/check-foreign-surfaces.py
if($LASTEXITCODE){throw 'Surface regression'}
} finally {
    $env:PATH=$oldPath
    Pop-Location
}
