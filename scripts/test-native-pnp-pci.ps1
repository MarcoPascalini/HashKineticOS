$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')
$disk=Join-Path $script:Root ('build/native-pnp-'+[guid]::NewGuid().ToString('N')+'.img')
$h=[IO.File]::Open($disk,'CreateNew','Write')
try {$h.SetLength(128MB)} finally {$h.Dispose()}
try {
$a=@()
foreach ($m in 'e1000e','virtio-net-pci','rtl8139','pcnet') {
 $id='n'+$a.Count
 $a+=@('-netdev',"user,id=$id",'-device',"$m,netdev=$id")
}
Test-HkosBoot -Name 'pnp-pci' -Profile release -Disk $disk -DiskBus nvme -ExtraArgs $a -TimeoutSeconds 200 -Markers @('HKOS_PNP_READY driver=nvme','HKOS_PNP_READY driver=ahci','HKOS_PNP_READY driver=e1000','HKOS_PNP_READY driver=rtl8139','HKOS_PNP_READY driver=virtio-net','HKOS_PNP_READY driver=pcnet','HKOS_BOOT_COMPLETE')
}finally {Remove-Item -LiteralPath $disk}
