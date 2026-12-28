$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'scripts/hkos.ps1')
$transcript="/home/user> HKOS_DISK_REMOVED disk=1`r`nHKOS_DRIVE_GONE disk=1 partition=0 fs=FAT16`r`nHKOS_DRIVE_LETTERS_LOADED entries=1`r`nHKOS_DRIVE letter=C fs=RAM path=/ id=none`r`nHKOS_PNP_NOTIFY title=Device removed`r`n"
if ($null -eq (Get-HkosReadyPrompt $transcript 0)) { throw 'Lost prompt after USB removal' }
foreach ($suffix in "HKOS_KERNEL_FAULT`n","HKOS_DRIVE_GONE disk=1","unexpected text`n") {
    if ($null -ne (Get-HkosReadyPrompt ($transcript+$suffix) 0)) { throw 'Accepted an incomplete or unexpected transcript' }
}
if ($null -ne (Get-HkosReadyPrompt $transcript 1)) { throw 'Reused consumed prompt' }
Write-Output 'PASS: USB shell prompt regression'
