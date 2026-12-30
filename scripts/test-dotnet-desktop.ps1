# SDK-built Windows Desktop apps. Require presentation, keyboard activation and clean exit.
param([ValidateSet('WinForms','WPF')][string]$Kind='WinForms',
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
Copy-Item "$base/shared/Microsoft.WindowsDesktop.App/$v" "$dir/shared/Microsoft.WindowsDesktop.App/$v" -Recurse
$proj=Join-Path $script:Root "build/$name-src"
New-Item -ItemType Directory $proj | Out-Null
$ui=if ($Kind -eq 'WinForms') {'UseWindowsForms'} else {'UseWPF'}
"<Project Sdk=`"Microsoft.NET.Sdk`"><PropertyGroup><TargetFramework>net8.0-windows</TargetFramework><OutputType>Exe</OutputType><${ui}>true</${ui}><NuGetAudit>false</NuGetAudit></PropertyGroup></Project>" | Set-Content "$proj/Test.csproj"
$src=if($Kind -eq 'WinForms'){
'using System; using System.Windows.Forms;
class Demo { [STAThread] static void Main(){
 Console.WriteLine("HKOS_UI_START");
 var w=new Form{Text="HKOS Forms",Width=420,Height=240};
 var b=new Button{Text="Confirm",Dock=DockStyle.Bottom,Height=52};
 var l=new Label{Text="Windows Forms on HKOS",Dock=DockStyle.Top,Height=44};
 w.AcceptButton=b; w.Controls.Add(l); w.Controls.Add(b);
 b.Click+=(s,e)=>{l.Text="Confirmed";Console.WriteLine("HKOS_UI_CLICK"); w.Close();};
 w.Shown+=(s,e)=>Console.WriteLine("HKOS_UI_SHOWN"); Application.Run(w); }}'
}else{
'using System; using System.Windows; using System.Windows.Controls;
class Demo { [STAThread] static void Main(){
 Console.WriteLine("HKOS_UI_START");
 var app=new Application(); var w=new Window{Title="HKOS WPF",Width=420,Height=240};
 var b=new Button{Content="Confirm",IsDefault=true}; w.Content=b;
 b.Click+=(s,e)=>{Console.WriteLine("HKOS_UI_CLICK"); w.Close();};
 w.ContentRendered+=(s,e)=>Console.WriteLine("HKOS_UI_SHOWN"); app.Run(w); }}'
}
$src | Set-Content "$proj/Program.cs"
& $dotnet build "$proj/Test.csproj" -c Release "-p:RestoreSources=$proj" -o "$proj/out"
if($LASTEXITCODE){throw 'build failed'}
Copy-Item "$proj/out/Test.*" $dir
Test-HkosBoot -Name $name -Profile $Profile -CpuModel max -Cpus $Cpus -MemoryMB 2048 -TimeoutSeconds $TimeoutSeconds -Commands @("$guest/dotnet.exe $guest/Test.dll","echo HOST_CHECK_FINISHED") -Markers @('(?m)^HOST_CHECK_FINISHED\s*$') -CaptureOnMarker '(?m)^HKOS_UI_SHOWN' -MonitorSteps @(@{After='(?m)^HKOS_UI_SHOWN';Command='sendkey ret';WaitForCapture=$true})
$log=Get-Content -Raw "$script:Root/build/$name.log"
if(!(Test-Path "$script:Root/build/$name-active.ppm") -or $log -match 'HKOS_USER_FAULT|HKOS_KERNEL_FAULT|HKOS_WIN_UNIMPLEMENTED' -or $log -notmatch '(?m)^HKOS_WIN_PRESENT ' -or $log -notmatch '(?m)^HKOS_UI_CLICK' -or $log -notmatch 'name=dotnet.exe code=0'){throw "UI failed $name"}
