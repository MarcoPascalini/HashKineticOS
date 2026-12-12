# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# M1-05: xHCI controller with USB HID boot keyboard and mouse.
param([int]$TimeoutSeconds = 120, [switch]$NoBuild)
. (Join-Path $PSScriptRoot 'scripts\hkos.ps1')
if (!$NoBuild) { Build-Hkos 'debug' }
Test-HkosBoot -Name 'usb' -ExtraArgs @('-device', 'qemu-xhci', '-device', 'usb-kbd', '-device', 'usb-mouse') -TimeoutSeconds $TimeoutSeconds `
    -Markers @('HKOS_USB_DEVICE port=\d+ route=0x[0-9a-f]+ slot=\d+ speed=\d id=0627:0001 hid=keyboard', 'hid=mouse', 'HKOS_XHCI_OK ports=\d+ hid_devices=2 storage=\d+', 'HKOS_BOOT_COMPLETE')
