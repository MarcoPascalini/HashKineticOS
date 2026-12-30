# Offline SDK 8.0.205 discovery and CLI startup with the local Windows 7-Zip fixture.
param(
      [int]$TimeoutSeconds=240,[ValidateSet('debug','release')][string]$Profile='debug',
      [string]$Version='8.0.34',[ValidateRange(1,8)][int]$Cpus=2)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')
$dotnet=(Get-Command dotnet.exe -ErrorAction Stop).Source
$base=Split-Path -Parent $dotnet
$shared=Join-Path $base 'shared/Microsoft.NETCore.App'
$versions=Get-ChildItem -LiteralPath $shared -Directory | Where-Object {
    $_.Name -match '^\d+\.\d+\.\d+$' -and (!$Version -or $_.Name -eq $Version) -and
    (Test-Path -LiteralPath "$base/host/fxr/$($_.Name)/hostfxr.dll")
} | Sort-Object {[version]$_.Name} -Descending
if (!$versions) {throw 'No matching shared runtime and hostfxr installed'}
$v=@($versions)[0].Name
$name='dotnet-host-'+[guid]::NewGuid().ToString('N')
$esp=Join-Path $script:Root "build/$name-esp"
$dir=Join-Path $esp 'dotnet'
New-Item -ItemType Directory -Path "$dir/host/fxr/$v","$dir/shared/Microsoft.NETCore.App" -Force | Out-Null
Copy-Item -LiteralPath $dotnet -Destination $dir
Copy-Item -LiteralPath "$base/host/fxr/$v/hostfxr.dll" -Destination "$dir/host/fxr/$v"
Copy-Item -LiteralPath "$shared/$v" -Destination "$dir/shared/Microsoft.NETCore.App" -Recurse
$guest='/mnt/disk0p1/dotnet'
$target="$dir/sdk/8.0.205"
New-Item -ItemType Directory -Path $target | Out-Null
Get-ChildItem "$base/sdk/8.0.205" -File | Copy-Item -Destination $target
Copy-Item "$base/sdk/8.0.205/Sdks" $target -Recurse
Copy-Item "$base/sdk/8.0.205/Roslyn" $target -Recurse
Copy-Item "$script:Root/build/real-app-fixtures/windows/7zip/7z.exe","$script:Root/build/real-app-fixtures/windows/7zip/7z.dll" $dir
Test-HkosBoot -Name $name -Profile $Profile -CpuModel max -Cpus $Cpus -MemoryMB 3072 -TimeoutSeconds $TimeoutSeconds -Commands @("$guest/7z.exe i","$guest/dotnet.exe --list-sdks","$guest/dotnet.exe --version","echo HOST_CHECK_FINISHED") -Markers @('(?m)^HOST_CHECK_FINISHED\s*$')

$log=Get-Content -Raw "$script:Root/build/$name.log"
if ($log -notmatch '(?m)^Formats:' -or $log -notmatch '(?m)^Codecs:' -or
    $log -notmatch '(?m)^HKOS_PROCESS_EXIT pid=\d+ name=7z\.exe code=0\s*$') {throw "7-Zip inventory failed $name"}
if ($log -match 'HKOS_USER_FAULT|HKOS_WIN_UNIMPLEMENTED|HKOS_KERNEL_FAULT' -or
    $log -notmatch '(?m)^8\.0\.205 \[' -or $log -notmatch '(?m)^8\.0\.205\s*$' -or
    [regex]::Matches($log,'(?m)^HKOS_PROCESS_EXIT pid=\d+ name=dotnet\.exe code=0\s*$').Count -ne 2) {
    throw "SDK startup failed $name"
}
