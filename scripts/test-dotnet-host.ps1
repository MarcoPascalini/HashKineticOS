# Stage a private copy of an installed Microsoft runtime on a disposable QEMU ESP.
# -AppHost -Version 8.0.34 builds an SDK executable with app-local hostfxr.
# -SharedRuntime installs into the disposable guest Programs directory.
# -RollForward runs a net8.0 apphost with an explicitly selected newer runtime.
# If the target exceeds the SDK version, use Roslyn with the installed runtime
# assemblies and an older Microsoft launcher. No SDK targeting pack is emulated.
# Run after Build-Hkos. -Activation requires an SDK and checks managed output.
param([int]$TimeoutSeconds=180,[ValidateSet('debug','release')][string]$Profile='debug',
      [switch]$Activation,[string]$Version='',
      [ValidateRange(1,8)][int]$Cpus=2,[switch]$Reflection,[switch]$Async,[switch]$AppHost,[switch]$SharedRuntime,[switch]$RollForward,
      [switch]$CompilerVersion,[switch]$CompileInGuest)
# Extended probes imply activation. Async also exercises reflection.
if ($SharedRuntime -or $RollForward) { $AppHost=$true }
if ($AppHost) { $Activation=$true }
if ($Async) { $Reflection=$true }
if ($Reflection) { $Activation=$true }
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
    function New-ManagedProbe([string]$outputDir) {
        $compilerArgs=@($extra)
        if ($Reflection) {
            & $dotnet "$($sdk.FullName)/Roslyn/bincore/csc.dll" /nologo /nostdlib /target:library "/out:$outputDir/Arithmetic.dll" "/reference:$shared/$v/System.Private.CoreLib.dll" $dep
            if ($LASTEXITCODE) {throw 'Managed dependency compilation failed'}
            $compilerArgs+="/reference:$outputDir/Arithmetic.dll"
        }
        & $dotnet "$($sdk.FullName)/Roslyn/bincore/csc.dll" /nologo /nostdlib /target:exe @compilerArgs "/out:$outputDir/Hello.dll" "/reference:$shared/$v/System.Private.CoreLib.dll" "/reference:$shared/$v/System.Console.dll" "/reference:$shared/$v/System.Runtime.dll" $src
        if ($LASTEXITCODE) {throw 'Managed probe compilation failed'}
        $ver=[version]$v
        @{runtimeOptions=@{tfm="net$($ver.Major).$($ver.Minor)";rollForward="Disable";framework=@{name='Microsoft.NETCore.App';version=$v}}} |
            ConvertTo-Json -Depth 4 | Set-Content "$outputDir/Hello.runtimeconfig.json" -Encoding Ascii
    }
    $src=Join-Path $script:Root "build/$name.cs"
    $extra=@()
    $guestArgs=''
    if ($Reflection) {
        $dep=Join-Path $script:Root "build/$name-dep.cs"
        'public static class Arithmetic { public static int Sum(int n) { int sum=0; for(int i=1;i<=n;i++) sum+=i; return sum; } }' | Set-Content $dep -Encoding Ascii
        @'
using System;
using System.Threading.Tasks;
class Hello {
#if ASYNC
    static int Main(string[] args) { return Run(args).GetAwaiter().GetResult(); }
    static async Task<int> Run(string[] args) {
#else
    static int Main(string[] args) {
#endif
        if (args.Length != 1) return 1;
        Console.WriteLine("HKOS_CORECLR_HELLO_42");
        int n = int.Parse(args[0]);
        var method = typeof(Arithmetic).GetMethod("Sum");
        int result = (int)method.Invoke(null, new object[] { n });
        if (result != 703) return 2;
        Console.WriteLine("HKOS_REFLECTION_SUM_" + result);
#if ASYNC
        int main = Environment.CurrentManagedThreadId;
        int worker = await Task.Run(() => Environment.CurrentManagedThreadId);
        if (main == worker) return 3;
        await Task.Delay(20);
        Console.WriteLine("HKOS_ASYNC_OK");
#endif
        return 0;
    }
}
'@ | Set-Content $src -Encoding Ascii
        $guestArgs=' 37'
        $markers+='(?m)^HKOS_REFLECTION_SUM_703\s*$'
        if ($Async) {
            $extra+='/define:ASYNC'
            $markers+='(?m)^HKOS_ASYNC_OK\s*$'
        }
    } else {
        'class Hello { static void Main() { System.Console.WriteLine("HKOS_CORECLR_HELLO_42"); } }' | Set-Content $src -Encoding Ascii
    }
    if ($AppHost) {
        # Verify the runtime used by the managed process independently of dotnet --info.
        $probe=Get-Content -Raw -LiteralPath $src
        $probe.Replace('System.Console.WriteLine("HKOS_CORECLR_HELLO_42");','Console.WriteLine("HKOS_CORECLR_HELLO_42");').Replace('Console.WriteLine("HKOS_CORECLR_HELLO_42");','System.Console.WriteLine("HKOS_CORECLR_HELLO_42"); System.Console.WriteLine("HKOS_RUNTIME_" + System.Environment.Version); System.Console.WriteLine("HKOS_CORELIB_" + typeof(object).Assembly.Location);') |
            Set-Content -LiteralPath $src -Encoding Ascii
        $markers+="(?m)^HKOS_RUNTIME_$escaped\s*$"
        if ($SharedRuntime) {
            $markers+='(?im)^HKOS_CORELIB_C:[\\/]home[\\/]user[\\/]Programs[\\/]dotnet[\\/]shared[\\/]Microsoft\.NETCore\.App[\\/]'+$escaped+'[\\/]System\.Private\.CoreLib\.dll\s*$'
        }
        $project=Join-Path $script:Root "build/$name-sdk"
        New-Item -ItemType Directory -Path $project | Out-Null
        $files=@('Hello.exe','Hello.dll','Hello.runtimeconfig.json')
        if (!$RollForward -and ([version]$v).Major -gt ([version]$sdk.Name).Major) {
            # No matching SDK. Compile directly against the installed framework,
            # binding the DLL with Microsoft's available x64 launcher template.
            $pack=Get-ChildItem "$base/packs/Microsoft.NETCore.App.Host.win-x64" -Directory |
                Where-Object { $_.Name -match '^\d+\.\d+\.\d+$' -and ([version]$_.Name).Major -le ([version]$v).Major } |
                Sort-Object {[version]$_.Name} -Descending | Select-Object -First 1
            if (!$pack) {throw 'No installed win-x64 apphost template'}
            $out=Join-Path $project 'out'
            New-Item -ItemType Directory -Path $out | Out-Null
            New-ManagedProbe $out
            $template=Join-Path $pack.FullName 'runtimes/win-x64/native/apphost.exe'
            Add-Type -Path "$($sdk.FullName)/Microsoft.NET.HostModel.dll"
            [Microsoft.NET.HostModel.AppHost.HostWriter]::CreateAppHost($template,"$out/Hello.exe",'Hello.dll',$false,"$out/Hello.dll",$false)
            Write-Output "Direct framework target $v using launcher $($pack.Name)"
        } else {
            $files+='Hello.deps.json'
            Copy-Item $src "$project/Program.cs"
            $tfm="net$(([version]$v).Major).$(([version]$v).Minor)"
            $policy=''
            if ($RollForward) {
                if (([version]$v).Major -le 8) { throw 'RollForward requires a runtime newer than .NET 8' }
                $tfm='net8.0'
                $policy='<RollForward>Major</RollForward>'
            }
            $define=if ($Async) { 'ASYNC' } else { '' }
            $reference=''
            if ($Reflection) {
                New-Item -ItemType Directory -Path "$project/lib" | Out-Null
                Copy-Item $dep "$project/lib/Arithmetic.cs"
                "<Project Sdk=`"Microsoft.NET.Sdk`"><PropertyGroup><TargetFramework>$tfm</TargetFramework><NuGetAudit>false</NuGetAudit></PropertyGroup></Project>" |
                    Set-Content "$project/lib/Arithmetic.csproj" -Encoding Ascii
                $reference='<ItemGroup><Compile Remove="lib/**/*.cs"/><ProjectReference Include="lib/Arithmetic.csproj"/></ItemGroup>'
            }
            @"
    <Project Sdk="Microsoft.NET.Sdk">
      <PropertyGroup>
        <TargetFramework>$tfm</TargetFramework>
        <OutputType>Exe</OutputType>
        $policy
        <UseAppHost>true</UseAppHost>
        <DefineConstants>$define</DefineConstants>
        <NuGetAudit>false</NuGetAudit>
      </PropertyGroup>
      $reference
    </Project>
"@ | Set-Content "$project/Hello.csproj" -Encoding Ascii
            & $dotnet build "$project/Hello.csproj" -c Release "-p:RestoreSources=$project" -o "$project/out"
            if ($LASTEXITCODE) {throw 'Apphost build failed. Install the matching SDK and targeting pack.'}
        }
        $appDir=$dir
        if ($SharedRuntime) {
            $appDir=Join-Path $esp 'apps'
            New-Item -ItemType Directory -Path $appDir | Out-Null
            $commands+='mkdir /home/user/Programs'
            $commands+="cp -r $guest /home/user/Programs"
            $commands+="/mnt/disk0p1/apps/Hello.exe$guestArgs"
        } else {
            Copy-Item "$base/host/fxr/$v/hostfxr.dll" $dir
            $commands+="$guest/Hello.exe$guestArgs"
        }
        foreach ($file in $files) {
            Copy-Item "$project/out/$file" $appDir
        }
        if ($Reflection) { Copy-Item "$project/out/Arithmetic.dll" $appDir }
    } else {
        New-ManagedProbe $dir
        $commands+="$guest/dotnet.exe $guest/Hello.dll$guestArgs"
    }
    $markers+='(?m)^HKOS_CORECLR_HELLO_42\s*$'
}
$expected=2 + [int]($Activation -and !$AppHost)
# Use a real installed Roslyn distribution, leaving its runtime policy intact.
if ($CompilerVersion -or $CompileInGuest) {
    $compiler=Get-ChildItem "$base/sdk" -Directory | Where-Object {
        $_.Name -match '^\d+\.\d+\.\d+$' -and ([version]$_.Name).Major -le ([version]$v).Major -and
        (Test-Path "$($_.FullName)/Roslyn/bincore/csc.dll")
    } | Sort-Object {[version]$_.Name} -Descending | Select-Object -First 1
    if (!$compiler) {throw 'No compatible Roslyn installation'}
    Copy-Item "$($compiler.FullName)/Roslyn/bincore" "$dir/compiler" -Recurse
    $commands+="$guest/dotnet.exe $guest/compiler/csc.dll -version"
    $expected++
    $markers+='(?m)^\d+\.\d+\.\d+[^\r\n]* \([0-9a-f]+\)\s*$'
}
if ($CompileInGuest) {
'using System; class Example { static void Main() { Console.WriteLine("HKOS_GUEST_COMPILED_" + (17*23)); } }' | Set-Content "$dir/Example.cs" -Encoding Ascii
@"
/nologo /checksumalgorithm:SHA256 /nostdlib /target:exe /out:C:\tmp\Example.dll
/reference:D:\dotnet\shared\Microsoft.NETCore.App\$v\System.Private.CoreLib.dll
/reference:D:\dotnet\shared\Microsoft.NETCore.App\$v\System.Runtime.dll
/reference:D:\dotnet\shared\Microsoft.NETCore.App\$v\System.Console.dll
D:\dotnet\Example.cs
"@ | Set-Content "$dir/example.rsp" -Encoding Ascii
$commands+="$guest/dotnet.exe $guest/compiler/csc.dll @D:/dotnet/example.rsp"
$commands+="$guest/dotnet.exe exec --runtimeconfig D:/dotnet/compiler/csc.runtimeconfig.json C:/tmp/Example.dll"
$expected+=2
$markers+='(?m)^HKOS_GUEST_COMPILED_391\s*$'
}
$commands+='echo HOST_CHECK_FINISHED'
$finished='(?m)^HOST_CHECK_FINISHED\s*$'
Test-HkosBoot -Name $name -Profile $Profile -CpuModel max -Cpus $Cpus -MemoryMB 1536 -TimeoutSeconds $TimeoutSeconds -Commands $commands -Markers @($finished)
$log=Get-Content -Raw -LiteralPath "$script:Root/build/$name.log"
# Validate results after the command batch ends. A crashed process cannot
# produce a missing output marker once the shell has executed the final echo.
$failure = [regex]::Match($log,'(?m)(?:HKOS_KERNEL_FAULT|HKOS_PANIC|HKOS_USER_FAULT|HKOS_WIN_UNIMPLEMENTED|HKOS_WIN_EXEC_REFUSED|HKOS_WIN_IMPORT_REFUSED|HKOS_PROCESS_EXIT pid=\d+ name=(?:dotnet|Hello)\.exe code=(?!0\s*$))[^\r\n]*')
if ($failure.Success) {
    throw "Microsoft host $v failed with $($failure.Value). See build/$name.log"
}
if ($AppHost -and $log -cnotmatch '(?m)^HKOS_PROCESS_EXIT pid=\d+ name=Hello\.exe code=0\s*$') {
    throw "Missing clean apphost exit. See build/$name.log"
}
$exits = [regex]::Matches($log,'(?m)HKOS_PROCESS_EXIT pid=\d+ name=dotnet\.exe code=0\s*$')
if ($exits.Count -ne $expected) {
    throw "Expected $expected successful dotnet exits, found $($exits.Count). See build/$name.log"
}
foreach ($marker in $markers) {
    if ($log -cnotmatch $marker) { throw "Microsoft host $v missing $marker. See build/$name.log" }
}
Write-Output "PASS Microsoft host $v shared=$SharedRuntime rollForward=$RollForward apphost=$AppHost activation=$Activation reflection=$Reflection async=$Async cpus=$Cpus"
