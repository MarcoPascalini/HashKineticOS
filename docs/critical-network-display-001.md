# Critical networking and display 001

Baseline: HKOS8 plus cumulative shell 018M_Fixed. Normal QEMU launch previously explicitly disabled networking; now NAT is enabled by default, with -Offline opt-out. E1000 TX ring no longer overwrites a descriptor after timeout. DHCP retries when unconfigured and reacquires on observed link changes. This is not full lease renewal.

## Windows host tests

- `./run.ps1 -MemoryMB 8192 -Cpus 4 -Accel whpx -Resolution 1280x720`
- Repeat with `-NoBuild -Resolution 1920x1080` and `-Resolution auto`.
- My Computer > System Information shows actual framebuffer dimensions. Unsupported firmware modes retain the firmware mode; serial marker HKOS_DISPLAY_MODE_UNAVAILABLE. Boot-time only, UEFI only.
- My Network: verify actual adapter, DHCP address, gateway and DNS. Terminal: `ipconfig /all`, `ping 10.0.2.2 3`, `nslookup example.com`, `netdiag`.
- `./test-network.ps1 -Internet` (debug build). Repeat with `-Offline` in normal launcher to verify no adapter.

## VirtualBox

Power off VM; enable EFI, Adapter 1, Intel PRO/1000 MT Desktop (82540EM), cable connected. Test NAT first, then Bridged Adapter with the actual host NIC selected. Use existing bootable HKOS media. In bridged mode verify LAN DHCP address and gateway, ping that gateway and resolve example.com. Toggle virtual cable off/on and verify DHCP reacquisition. Host Wi-Fi bridging and LAN policies can restrict traffic. To request a boot mode put ASCII DISPLAY.CFG containing e.g. 1280x720 in the EFI boot volume root. Firmware must advertise the mode. No live resize or multi-monitor implementation yet.

No compiler or hypervisor execution performed in patch environment. HTTPS, lease renewal, runtime mode switching and guest integration remain open.
