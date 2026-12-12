# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Explicit disposable-image native write test. NEVER pass a physical disk path.
param([int]$TimeoutSeconds = 120, [switch]$NoBuild,
      [ValidatePattern('^[A-Za-z0-9_.-]+\.img$')][string]$ImageName = 'native-ext4-test.img',
      [ValidateSet('SATA', 'NVMe')][string]$Storage = 'SATA', [switch]$Bios)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
if (!$NoBuild) { Build-Hkos 'debug' 'ext4-write-test' }
$disk = Join-Path $script:Root "build\$ImageName"
if ((Test-Path $disk) -or (Test-Path "$disk.backup")) { throw 'Refusing to replace an existing native ext4 test image/backup; choose a new build folder or preserve them elsewhere.' }
& $script:Python (Join-Path $script:Root 'scripts\create-native-ext4-test-image.py') $disk
if ($LASTEXITCODE -ne 0) { throw 'Native ext4 fixture generation failed' }
$backupHash = (Get-FileHash "$disk.backup" -Algorithm SHA256).Hash
$boot = @{ TimeoutSeconds = $TimeoutSeconds; Bios = $Bios }
$base = '/mnt/disk1p0'
if ($Storage -eq 'NVMe') {
    $boot.ExtraArgs = @('-drive', "file=`"$disk`",format=raw,if=none,id=nativeext4", '-device', 'nvme,drive=nativeext4,serial=HKOSNATIVEEXT4')
    $base = '/mnt/disk0p0'
} else { $boot.Disk = $disk }
$tag = if ($Bios) { 'bios' } else { 'uefi' }
Test-HkosBoot @boot -Name "native-ext4-$Storage-$tag-write" -Commands @("cat $base/hkos-native/persist.txt", "cat $base/untouched") -Markers @('HKOS_NATIVE_EXT4_WRITE_OK', 'HKOS_DESKTOP_READY', '(?m)^native ext4 persistence', '(?m)^Do not modify this file\.')
& $env:HKOS_E2FSCK '-f' '-n' $disk
if ($LASTEXITCODE -ne 0) { throw 'e2fsck rejected native writes' }
Test-HkosBoot @boot -Name "native-ext4-$Storage-$tag-reboot" -Commands @("cat $base/hkos-native/persist.txt") -Markers @('HKOS_NATIVE_EXT4_REBOOT_OK', 'HKOS_DESKTOP_READY', '(?m)^native ext4 persistence')
& $env:HKOS_E2FSCK '-f' '-n' $disk
if ($LASTEXITCODE -ne 0) { throw 'e2fsck rejected rebooted native image' }
if ((Get-FileHash "$disk.backup" -Algorithm SHA256).Hash -ne $backupHash) { throw 'Native test changed its backup' }