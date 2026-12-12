# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Boot the full system headless and verify every platform, memory, SMP,
# scheduler and user-mode marker, plus a desktop screenshot.
param([int]$TimeoutSeconds = 120, [ValidateRange(256, 4096)][int]$MemoryMB = 512, [ValidateRange(1, 16)][int]$Cpus = 4, [string]$Profile = 'debug', [switch]$NoBuild)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
if (!$NoBuild) { Build-Hkos $Profile }
Test-HkosBoot -Name "boot-$MemoryMB-$Cpus" -Profile $Profile -MemoryMB $MemoryMB -Cpus $Cpus -TimeoutSeconds $TimeoutSeconds -Screenshot -Markers @('HKOS_BOOT_OK', 'HKOS_KERNEL_LOADED', 'HKOS_INITRAMFS_OK', 'HKOS_CPU_DISCOVERY_OK', 'HKOS_FRAMEBUFFER_DRAW_OK', 'HKOS_KERNEL_CPU_FEATURES_OK', 'HKOS_KERNEL_ENTRY_OK', 'HKOS_KERNEL_IDT_OK', 'HKOS_PAGING_OK', 'HKOS_BUDDY_OK', 'HKOS_FRAME_STRESS_OK', 'HKOS_ZERO_ON_REUSE_OK', 'HKOS_HEAP_OK', 'HKOS_KERNEL_WX_OK', 'HKOS_ACPI_OK', 'HKOS_HPET_OK', 'HKOS_AML_OK tables=[1-9][0-9]* prt=\S+ routed=[1-9][0-9]* bridge_scopes=[0-9]+', 'HKOS_PCI_IRQ 00:1f\.2 pin=1 gsi=1[6-9] bridge_local=false', 'HKOS_LAPIC_OK', 'HKOS_IOAPIC_OK', 'HKOS_VFS_OK', 'HKOS_KERNEL_TIMER_OK', "HKOS_SMP_OK started=$($Cpus - 1) online=$Cpus", 'HKOS_PCI_OK', 'HKOS_SCHED_STRESS_OK', 'HKOS_LINUX_FSTAT_OK', 'HKOS_CORE_ARCH_OK', 'HKOS_USER_MODE_OK', 'HKOS_BOOT_COMPLETE', 'HKOS_DESKTOP_READY')
# Machine without an HPET: calibration must fall back to the PIT and still boot.
Test-HkosBoot -Name "boot-nohpet" -Profile $Profile -Machine 'q35,hpet=off' -Cpus 2 -TimeoutSeconds $TimeoutSeconds -Markers @('HKOS_HPET none', 'HKOS_LAPIC_OK', 'HKOS_SMP_OK started=1 online=2', 'HKOS_BOOT_COMPLETE')
