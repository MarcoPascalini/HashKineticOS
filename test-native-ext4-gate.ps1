# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Normal kernel must NOT mutate even the disposable native-write UUID.
param([int]$TimeoutSeconds = 120,
      [ValidatePattern('^[A-Za-z0-9_.-]+\.img$')][string]$ImageName = 'native-ext4-gate.img')
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
Build-Hkos 'debug'
$disk = Join-Path $script:Root "build\$ImageName"
& $script:Python (Join-Path $script:Root 'scripts\create-native-ext4-test-image.py') $disk
if ($LASTEXITCODE -ne 0) { throw 'Native gate fixture generation failed' }
$before = (Get-FileHash $disk -Algorithm SHA256).Hash
Test-HkosBoot -Name 'native-ext4-gate' -Disk $disk -TimeoutSeconds $TimeoutSeconds -Commands @('cat /mnt/disk1p0/untouched') `
    -Markers @('HKOS_FOREIGN_MOUNTED .*fs=ext4.*mode=read-only', 'HKOS_DESKTOP_READY', '(?m)^Do not modify this file\.')
if ((Get-FileHash $disk -Algorithm SHA256).Hash -ne $before) { throw 'Normal kernel changed foreign data' }
$log = Get-Content (Join-Path $script:Root 'build\native-ext4-gate.log') -Raw
if ($log -match 'HKOS_NATIVE_EXT4_WRITE|HKOS_NATIVE_EXT4_REBOOT') { throw 'Native mutation feature leaked into the normal kernel' }
Write-Output 'PASS: normal kernel keeps the native-write test volume unchanged'