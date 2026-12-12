# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# M1-01: legacy BIOS boot (MBR loader -> long mode -> same kernel), on q35 and the older i440fx PC.
param([int]$TimeoutSeconds = 120, [switch]$NoBuild)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
if (!$NoBuild) { Build-Hkos 'debug' }
$boot = @('HKOS_BIOS_STAGE2', 'HKOS_BIOS_LONG_MODE', 'HKOS_FRAMEBUFFER_OK', 'HKOS_ACPI_RSDP_OK', 'HKOS_KERNEL_HANDOFF', 'HKOS_KERNEL_LOADED', 'HKOS_KERNEL_CPU_FEATURES_OK', 'HKOS_KERNEL_WX_OK', 'HKOS_FRAME_STRESS_OK', 'HKOS_ZERO_ON_REUSE_OK', 'HKOS_VFS_OK initramfs_files=[1-9][0-9]*', 'HKOS_AML_OK', 'HKOS_SMP_OK started=3 online=4',
          'HKOS_BOOT_COMPLETE', 'HKOS_USER_MODE_OK', 'HKOS_DESKTOP_READY 1280x800')
Test-HkosBoot -Name 'bios-q35' -Bios -Screenshot -TimeoutSeconds $TimeoutSeconds -Markers ($boot + 'HKOS_STORAGE_FOREIGN_DISK disk=0')
Test-HkosBoot -Name 'bios-pc' -Bios -Machine 'pc' -Cpus 4 -TimeoutSeconds $TimeoutSeconds -Markers $boot
# A data disk next to the BIOS boot disk: the boot disk stays untouched, the blank disk is formatted and persists.
$disk = Join-Path $script:Root 'build\bios-data.img'
$f = [System.IO.File]::Create($disk); $f.SetLength(64MB); $f.Close()
Test-HkosBoot -Name 'bios-data-1' -Bios -Disk $disk -CpuModel max -TimeoutSeconds $TimeoutSeconds -Commands @('echo bios persist > /home/user/bios.txt', 'sync') `
    -Markers @('HKOS_STORAGE_FOREIGN_DISK disk=0', 'HKOS_FS_FORMATTED', 'saved to disk')
Test-HkosBoot -Name 'bios-data-2' -Bios -Disk $disk -CpuModel max -TimeoutSeconds $TimeoutSeconds -Commands @('cat /home/user/bios.txt') `
    -Markers @('HKOS_PERSIST_MOUNTED disk=1', '(?m)^bios persist')
