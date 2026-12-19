param([ValidateSet('debug','release')] [string]$Profile='debug',[switch]$NoBuild)
. (Join-Path $PSScriptRoot 'hkos.ps1')
if (!$NoBuild) {Build-Hkos $Profile}
$prefix="hkux-$Profile"
$shot=$false
$port=Get-FreePort
$dest=Join-Path $script:Root "build/$prefix"
$esp=New-HkosEsp $prefix $Profile
$a=(Get-QemuArgs $esp 2048 2 '') + @('-display','none','-serial',"file:`"$dest.log`"",'-monitor',"tcp:127.0.0.1:$port,server=on,wait=off")
$p=Start-Process -FilePath $script:Qemu -ArgumentList $a -WindowStyle Hidden -PassThru
function Save-HkosFrame([string]$name){
Start-Sleep -Seconds 12
Invoke-HkosMonitor $port @("screendump `"$($dest.Replace('\','/'))-$name.ppm`"")
}
try{
$deadline=(Get-Date).AddSeconds(220)
while((Get-Date) -lt $deadline){
 Start-Sleep -Seconds 2
 if($p.HasExited){throw "QEMU stopped"}
 if(!(Test-Path "$dest.log")){continue}
 $log=Get-Content "$dest.log" -Raw
 if($log -match 'HKOS_LOGIN_OK'){break}
 if(!$shot -and $log -match 'HKOS_LOGIN_READY'){Save-HkosFrame login;$shot=$true;Invoke-HkosMonitor $port @('sendkey ret');Start-Sleep -Seconds 3}
}
if($log -notmatch 'HKOS_LOGIN_OK'){throw "No login"}
Save-HkosFrame desktop
Invoke-HkosMonitor $port @('sendkey ctrl-esc')
Save-HkosFrame menu
Invoke-HkosMonitor $port @('sendkey down')
Save-HkosFrame focus
Invoke-HkosMonitor $port @('sendkey f6')
Save-HkosFrame daylight
Invoke-HkosMonitor $port @('sendkey f6')
Save-HkosFrame contrast
Invoke-HkosMonitor $port @('sendkey shift-f6')
Save-HkosFrame back
Invoke-HkosMonitor $port @('sendkey home')
Start-Sleep -Seconds 1
Invoke-HkosMonitor $port @('sendkey right')
Start-Sleep -Seconds 1
Invoke-HkosMonitor $port @('sendkey right')
Save-HkosFrame selected
Invoke-HkosMonitor $port @('sendkey ret')
Save-HkosFrame settings
Invoke-HkosMonitor $port @('sendkey ctrl-esc')
Save-HkosFrame reopened
Invoke-HkosMonitor $port @('sendkey esc')
Save-HkosFrame closed
if (!(Test-HkosGuestProvenance (Get-Content "$dest.log" -Raw) (Get-Content (Join-Path $script:Root "build/kernel-$Profile-identity.json") -Raw | ConvertFrom-Json))) {throw 'Guest provenance missing'}
& $script:Python (Join-Path $PSScriptRoot 'hkux-frames.py') $dest
if ($LASTEXITCODE) {throw 'Guest frame checks failed'}
Write-Host "Inspect $dest-*.ppm for focus, contrast and Settings activation."
} finally {if(!$p.HasExited){Stop-Process -Id $p.Id}}

