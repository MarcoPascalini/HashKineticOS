param([string]$ProjectRoot=$PSScriptRoot,[string]$Profile='release',[Parameter(Mandatory)][string]$OpticalIso,[switch]$Bios)
$ErrorActionPreference='Stop'
. (Join-Path $ProjectRoot 'scripts/hkos.ps1')
$mode=if ($Bios) {'bios'} else {'uefi'}
$identity=Get-Content -Raw (Join-Path $ProjectRoot "build/kernel-$Profile-identity.json")|ConvertFrom-Json
$log=Join-Path $ProjectRoot "build/shutdown-$mode.log"
$mon=Get-FreePort
$iso=(Resolve-Path $OpticalIso).Path
$a=@('-machine','q35','-m','1536','-smp','2','-cpu','max','-net','none','-boot','d','-cdrom',"`"$iso`"",'-display','none','-serial',"file:`"$log`"",'-monitor',"tcp:127.0.0.1:$mon,server=on,wait=off",'-no-reboot')
if (!$Bios) { $a+=@('-drive',"if=pflash,format=raw,readonly=on,file=`"$script:Firmware`"") }
if(Test-Path $log){Remove-Item -LiteralPath $log}
$p=Start-Process -FilePath $script:Qemu -ArgumentList $a -PassThru -WindowStyle Hidden
function Wait-PowerMarker($marker) {
    $deadline=(Get-Date).AddSeconds(120)
    while ((Get-Date) -lt $deadline) {
        if ($p.HasExited) { throw 'Unexpected early exit' }
        if ((Test-Path $log) -and (Select-String -Quiet -Path $log -Pattern $marker)) {return}
        Start-Sleep -Milliseconds 300
    }
    throw "Timeout waiting for $marker"
}
try {
    Wait-PowerMarker 'HKOS_LOGIN_READY'
    Invoke-HkosMonitor $mon @('sendkey ret')
    Wait-PowerMarker 'HKOS_LOGIN_OK mode=live'
    Start-Sleep 3
    Invoke-HkosMonitor $mon @('sendkey ctrl-alt-shift-end')
    if (!$p.WaitForExit(30000) -or $p.ExitCode -ne 0) {throw 'Failed power off'}
    $out=Get-Content $log -Raw
    if (!(Test-HkosGuestProvenance $out $identity)) {throw 'Bad build identity'}
    if ($out -notmatch '(?s)HKOS_AHCI_OPTICAL.*HKOS_CLEAN_POWER op=Shutdown page_cache=true volume=true disks=true.*HKOS_SHUTDOWN' -or $out -match 'HKOS_PANIC|HKOS_KERNEL_FAULT|HKOS_REBOOT') {throw 'Missing clean shutdown evidence'}
    "PASS $mode clean power off, QEMU exited 0"
} finally {if (!$p.HasExited){Stop-Process -Id $p.Id -Force}}
