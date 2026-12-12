# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# NEW disposable images only: boot from a torn checksum without backup restore.
param([int]$TimeoutSeconds = 120, [switch]$NoBuild,
      [ValidatePattern('^[A-Za-z0-9_.-]+\.img$')][string]$ImageName = 'native-ext4-recovery-source.img',
      [ValidateSet('SATA','NVMe')][string]$Storage = 'SATA', [switch]$Bios)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
if (!$NoBuild) { Build-Hkos 'debug' 'ext4-write-test' }
$source = Join-Path $script:Root "build\$ImageName"
$disk = Join-Path $script:Root ("build\" + $ImageName.Replace('.img','-torn.img'))
foreach ($p in @($source,"$source.backup",$disk)) { if (Test-Path -LiteralPath $p) { throw 'Refusing to replace an existing recovery fixture; choose a new ImageName.' } }
& $script:Python (Join-Path $script:Root 'scripts\create-native-ext4-test-image.py') $source
if ($LASTEXITCODE -ne 0) { throw 'Recovery fixture generation failed' }
$sourceHash = (Get-FileHash $source -Algorithm SHA256).Hash
$backupHash = (Get-FileHash "$source.backup" -Algorithm SHA256).Hash
Invoke-Cargo (Join-Path $script:Root 'ext4') @('run','--quiet','--target-dir',(Join-Path $script:Root 'target\ext4-host'),'--example','make_torn_fixture','--',$source,$disk)
if ((Get-FileHash $source -Algorithm SHA256).Hash -ne $sourceHash) { throw 'Torn fixture producer changed its source' }
$boot = @{TimeoutSeconds=$TimeoutSeconds;Bios=$Bios}
$base = '/mnt/disk1p0'
if ($Storage -eq 'NVMe') {
    $boot.ExtraArgs = @('-drive',"file=`"$disk`",format=raw,if=none,id=ext4redo",'-device','nvme,drive=ext4redo,serial=HKOSREDO')
    $base = '/mnt/disk0p0'
} else { $boot.Disk=$disk }
$tag = if ($Bios) { 'bios' } else { 'uefi' }
Test-HkosBoot @boot -Name "ext4-redo-$Storage-$tag" -Commands @("cat $base/hkos-native/persist.txt","cat $base/untouched") `
    -Markers @('HKOS_NATIVE_EXT4_RECOVERY_OK','HKOS_NATIVE_EXT4_WRITE_OK','HKOS_DESKTOP_READY','(?m)^native ext4 persistence','(?m)^Do not modify this file\.')
& $env:HKOS_E2FSCK '-f' '-n' $disk
if ($LASTEXITCODE -ne 0) { throw 'e2fsck rejected automatic recovery' }
Test-HkosBoot @boot -Name "ext4-redo-$Storage-$tag-reboot" -Commands @("cat $base/hkos-native/persist.txt") `
    -Markers @('HKOS_NATIVE_EXT4_REBOOT_OK','HKOS_DESKTOP_READY','(?m)^native ext4 persistence')
& $env:HKOS_E2FSCK '-f' '-n' $disk
if ($LASTEXITCODE -ne 0) { throw 'e2fsck rejected rebooted recovery' }
if ((Get-FileHash $source -Algorithm SHA256).Hash -ne $sourceHash -or (Get-FileHash "$source.backup" -Algorithm SHA256).Hash -ne $backupHash) { throw 'Recovery touched source or backup' }
Write-Output 'PASS: same-volume redo + JBD2 kernel recovery; no backup restored'