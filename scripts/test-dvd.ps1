param([switch]$Bios)
. (Join-Path $PSScriptRoot 'hkos.ps1')
$version=(Get-Content (Join-Path $script:Root 'VERSION') -Raw).Trim()
$directory=Join-Path $script:Root "dist/preview-$version"
. (Join-Path $PSScriptRoot 'preview-integrity.ps1')
Test-HkosPreviewIntegrity $directory
$iso=Join-Path $directory "HashKineticOS-$version-live.iso"
$mode=if ($Bios) {'bios'} else {'uefi'}
$cmds=@('/bin/offline help','/bin/offline calc 12 x 7','/bin/offline cal 2024 2',
 '/bin/offline read /etc/version','/bin/offline count /etc/version','/bin/offline encode Hello','/bin/offline decode SGVsbG8=','echo DVD_TEST_DONE')
$markers=@('HKOS_BOOT_COMPLETE','Offline tools for HKOS','(?m)^= 84\r?$','February 2024',
 "(?m)^$([regex]::Escape($version))\r?$",'1 lines, 1 words','(?m)^SGVsbG8=\r?$','(?m)^Hello\r?$','(?m)^DVD_TEST_DONE\r?$')
Test-HkosBoot -OpticalIso $iso -Bios:$Bios -Profile release -Name "dvd-$mode" -TimeoutSeconds 260 -Cpus 2 -MemoryMB 512 -Commands $cmds -Markers $markers
