# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# M1-06 (first slice): e1000 + DHCP + ARP + ICMP over QEMU user networking.
# Pass -Internet to also test DNS and ping to example.com (needs host internet access).
param([int]$TimeoutSeconds = 120, [switch]$NoBuild, [switch]$Internet)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
if (!$NoBuild) { Build-Hkos 'debug' }
$cmds = @('ping 10.0.2.2 3', 'ifconfig'); $markers = @('HKOS_NIC e1000', 'HKOS_DHCP_OK ip=10\.0\.2\.15', 'inet 10\.0\.2\.15', '3 packets transmitted, 3 received')
if ($Internet) { $cmds += 'nslookup example.com'; $markers += 'Address: \d+\.\d+\.\d+\.\d+' }
Test-HkosBoot -Name 'network' -Net -TimeoutSeconds $TimeoutSeconds -Commands $cmds -Markers $markers
