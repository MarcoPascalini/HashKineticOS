. "$PSScriptRoot/../scripts/assert-app-run.ps1"
$cmds=@('/apps/a.exe --help','/apps/b.elf')
$ok=@"
HKOS_WIN_EXEC pid=4 path=/apps/a.exe base=0x100
HKOS_PROCESS_EXIT pid=4 name=a.exe code=0
HKOS_LINUX_EXEC pid=5 path=/apps/b.elf interp=none
HKOS_PROCESS_EXIT pid=5 name=b.elf code=0
"@
Assert-HkosAppRun $ok $cmds $true
foreach ($bad in @($ok.Replace('code=0','code=-11'),$ok.Replace('pid=4 name','pid=8 name'),$ok.Replace('code=0','code=1'),$ok.Replace('HKOS_WIN_EXEC','HKOS_USER_FAULT'),$ok.Substring(0,35),($ok+" HKOS_PANIC"))) {
 $failed=$false
 try {Assert-HkosAppRun $bad $cmds $true} catch {$failed=$true}
 if (!$failed){throw "Incorrect pass: $bad"}
}
try {Assert-HkosAppRun $ok $cmds $false;throw 'Missed timeout'} catch {if($_ -notmatch 'Incomplete'){throw}}
'PASS app guard'
