# Boot a disposable BIOS disk with no network or shared folders.
param([string]$ProjectRoot=(Split-Path -Parent $PSScriptRoot),
      [string]$VBox="$env:ProgramFiles\Oracle\VirtualBox\VBoxManage.exe",
      [ValidateSet('debug','release')][string]$Profile='debug',
      [int]$TimeoutSeconds=180)
$ErrorActionPreference='Stop'
. (Join-Path $ProjectRoot 'scripts/hkos.ps1')
function Invoke-HkosVBox {
    $out = & $VBox @args 2>&1
    if ($LASTEXITCODE -ne 0) { throw ($out -join [Environment]::NewLine) }
    return $out
}
$id=[guid]::NewGuid().ToString()
$name="HKOS-test-$id"
$work=Join-Path $script:Root "build/$name"
New-Item -ItemType Directory -Path $work | Out-Null
$log=Join-Path $work 'serial.log'
$disk=Join-Path $work 'test.vdi'
$identity=Get-Content -Raw (Join-Path $script:Root "build/kernel-$Profile-identity.json") | ConvertFrom-Json
$kernel=Join-Path $script:Root "kernel/target/x86_64-unknown-none/$Profile/hkos-kernel"
if ((Get-FileHash $kernel).Hash -ne $identity.kernelSha256 -or (Get-HkosSourceFingerprint) -cne $identity.sourceSha256) {
    throw 'Rebuild HKOS before VirtualBox verification'
}
$img=New-HkosBiosImage "$name/disk" $Profile
$registered=$false
$started=$false
try {
    Invoke-HkosVBox createvm --name $name --uuid $id --ostype Other_64 --basefolder $work --register | Out-Null
    $registered=$true
    Invoke-HkosVBox modifyvm $id --memory 1024 --cpus 2 --ioapic on --firmware bios --graphicscontroller vboxvga --vram 32 --nic1 none --boot1 disk --boot2 none --boot3 none --boot4 none --uart1 0x3F8 4 --uartmode1 file $log | Out-Null
    Invoke-HkosVBox convertfromraw $img $disk --format VDI | Out-Null
    Invoke-HkosVBox storagectl $id --name IDE --add ide --controller PIIX4 | Out-Null
    Invoke-HkosVBox storageattach $id --storagectl IDE --port 0 --device 0 --type hdd --medium $disk | Out-Null
    Invoke-HkosVBox startvm $id --type headless | Out-Null
    $started=$true
    $deadline=(Get-Date).AddSeconds($TimeoutSeconds)
    do {
        Start-Sleep 2
        if (!(Test-Path -LiteralPath $log)) { continue }
        $out=Get-Content -Raw -LiteralPath $log
        if (!$out) { continue }
        if ($out -match 'HKOS_PANIC|HKOS_KERNEL_FAULT|HKOS_SCHED_STRESS_ERROR') { throw "Kernel failure in $log" }
        if ($out -match 'HKOS_BOOT_COMPLETE' -and $out -match 'HKOS_SMP_OK started=1 online=2' -and
            $out -match 'HKOS_SCHED_STRESS_OK' -and (Test-HkosGuestProvenance $out $identity)) {
            if ($Profile -eq 'debug' -and $out -notmatch 'HKOS_TABLE_OOM_OK cases=7 leaked=0') { throw 'Missing allocation check' }
            Write-Output "PASS: VirtualBox BIOS kernel boot $log"
            return
        }
    } while ((Get-Date) -lt $deadline)
    throw "VirtualBox boot timeout in $log"
} finally {
    if ($started) { Invoke-HkosVBox controlvm $id poweroff | Out-Null }
    if ($registered) { Invoke-HkosVBox unregistervm $id | Out-Null }
}
