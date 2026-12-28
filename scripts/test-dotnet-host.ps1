# Stage a private copy of an installed Microsoft runtime on a disposable QEMU ESP.
# Run after Build-Hkos. -Activation requires an SDK and checks managed output.
param([int]$TimeoutSeconds=180,[ValidateSet('debug','release')][string]$Profile='debug',
      [switch]$Activation,[string]$Version='')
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
$commands=@("$guest/dotnet.exe --info","$guest/dotnet.exe --list-runtimes")
$escaped=[regex]::Escape($v)
$markers=@("(?m)^\s*Version:\s+$escaped\s*$","(?m)^Microsoft\.NETCore\.App $escaped \[")
if ($Activation) {
    $sdk=Get-ChildItem "$base/sdk" -Directory | Where-Object {
        $_.Name -match '^\d+\.\d+\.\d+$' -and (Test-Path "$($_.FullName)/Roslyn/bincore/csc.dll")
    } | Sort-Object {[version]$_.Name} -Descending | Select-Object -First 1
    if (!$sdk) {throw 'A .NET SDK with Roslyn is required for -Activation'}
    $src=Join-Path $script:Root "build/$name.cs"
    'class Hello { static void Main() { System.Console.WriteLine("HKOS_CORECLR_HELLO_42"); } }' | Set-Content $src -Encoding Ascii
    & $dotnet "$($sdk.FullName)/Roslyn/bincore/csc.dll" /nologo /nostdlib /target:exe "/out:$dir/Hello.dll" "/reference:$shared/$v/System.Private.CoreLib.dll" "/reference:$shared/$v/System.Console.dll" "/reference:$shared/$v/System.Runtime.dll" $src
    if ($LASTEXITCODE) {throw 'Managed probe compilation failed'}
    $ver=[version]$v
    @{runtimeOptions=@{tfm="net$($ver.Major).$($ver.Minor)";framework=@{name='Microsoft.NETCore.App';version=$v}}} |
        ConvertTo-Json -Depth 4 | Set-Content "$dir/Hello.runtimeconfig.json" -Encoding Ascii
    $commands+="$guest/dotnet.exe $guest/Hello.dll"
    $markers+='(?m)^HKOS_CORECLR_HELLO_42\s*$'
}
$expected=$commands.Count
$commands+='echo HOST_CHECK_FINISHED'
$markers+='(?m)^HOST_CHECK_FINISHED\s*$'
Test-HkosBoot -Name $name -Profile $Profile -CpuModel max -Cpus 2 -MemoryMB 1536 -TimeoutSeconds $TimeoutSeconds -Commands $commands -Markers $markers
$log=Get-Content -Raw -LiteralPath "$script:Root/build/$name.log"
if ([regex]::Matches($log,'(?m)HKOS_PROCESS_EXIT pid=\d+ name=dotnet\.exe code=0\s*$').Count -ne $expected -or
    $log -match 'HKOS_KERNEL_FAULT|HKOS_PANIC|HKOS_USER_FAULT|HKOS_WIN_UNIMPLEMENTED|HKOS_WIN_EXEC_REFUSED') {
    throw "Microsoft host check failed. See build/$name.log"
}
