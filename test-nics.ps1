# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# M1-B3: the same network checks on every supported adapter model (QEMU user networking).
# Each model must come up, get DHCP, answer ping over IPv4, get an IPv6 SLAAC address and answer ping6 to the router.
param([int]$TimeoutSeconds = 150, [switch]$NoBuild, [string[]]$Models = @('e1000', 'e1000e', 'virtio-net-pci', 'virtio-modern', 'rtl8139'))
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
if (!$NoBuild) { Build-Hkos 'debug' }
$driver = @{ 'e1000' = 'e1000'; 'e1000e' = 'e1000'; 'virtio-net-pci' = 'virtio-net'; 'virtio-modern' = 'virtio-net 1af4:1041 modern'; 'rtl8139' = 'rtl8139' }
$failed = @()
foreach ($m in $Models) {
    # virtio-modern: a virtio 1.0 device with the legacy I/O interface switched off (PCI ID 1af4:1041).
    $net = @{ Net = $true }; if ($m -eq 'virtio-modern') { $net = @{ ExtraArgs = @('-netdev', 'user,id=n0', '-device', 'virtio-net-pci,netdev=n0,disable-legacy=on') } } else { $env:HKOS_NIC_MODEL = $m }
    try {
        Test-HkosBoot -Name "nic-$m" @net -TimeoutSeconds $TimeoutSeconds -Commands @('ping 10.0.2.2 3', 'ping6 fe80::2 2', 'ifconfig') `
            -Markers @("HKOS_NIC $($driver[$m])", 'HKOS_DHCP_OK ip=10\.0\.2\.15', 'HKOS_IPV6_SLAAC addr=fec0::', '3 packets transmitted, 3 received', '2 packets transmitted, 2 received', 'inet6 fec0::')
    } catch { $failed += $m; Write-Host "FAIL $m : $_" }
    finally { Remove-Item Env:HKOS_NIC_MODEL -ErrorAction SilentlyContinue }
}
if ($failed) { throw "NIC models failed: $($failed -join ', ')" }
Write-Host 'All NIC models passed.'
