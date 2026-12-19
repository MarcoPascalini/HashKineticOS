# Display persistence and presentation efficiency
Confirmed modes are stored machine-wide in /home/.hkos/display-mode via temporary file, rename and HKFS2 sync. Startup restores supported VirtIO modes; unsupported modes retain boot resolution. The launcher creates a dedicated 512 MiB data image if absent, never truncates an existing image. Use -Volatile for no data disk and -Gpu:$false for firmware graphics. Explicit boot resolution is a fallback, not an override of a supported saved mode.

VirtIO 2D presentation trims unchanged outer regions of large updates and skips identical frames. First frame and mode changes force a full upload. Rasterization remains CPU-based; this is not GPU 3D acceleration. 

Test: boot, select a different resolution and confirm; shut down normally, reboot with same data image, check restored mode. Repeat with timeout and verify previous saved mode remains. Test -Volatile and unsupported adapter. Compare serial gfx-perf-test counters and host CPU usage; no benchmark claims yet. VirtualBox requires its own persistent HKOS data disk and supported live graphics driver.
