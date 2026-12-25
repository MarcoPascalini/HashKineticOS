# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Live QEMU acceptance for: Linux & Windows paths, google.com HTTPS, and local web server.
param(
    [ValidateSet('debug', 'release')][string]$Profile = 'release',
    [switch]$NoBuild,
    [int]$TimeoutSeconds = 180
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'hkos.ps1')
if (!$NoBuild) { Build-Hkos $Profile }

$busybox = Join-Path $script:Root 'build\real-app-fixtures\busybox'
if (!(Test-Path -LiteralPath $busybox)) { throw "Missing busybox fixture: $busybox" }

# Stage busybox directly onto the boot ESP (/mnt/disk0p1/BUSYBOX)
$esp = New-HkosEsp 'usable-os-esp' $Profile
Copy-Item -LiteralPath $busybox -Destination (Join-Path $esp 'BUSYBOX') -Force

$commands = @(
    'echo HKOS_DOC_OK > /home/user/Documents/hko_doc.txt',
    'cat C:\home\user\Documents\hko_doc.txt',
    'drives',
    'hkbrowser https://www.google.com/',
    'cp /mnt/disk0p1/BUSYBOX /tmp/busybox',
    'chmod 755 /tmp/busybox',
    'mkdir -p /tmp/www',
    'echo HKOS_LAMP_LOCAL_200 > /tmp/www/index.html',
    '/tmp/busybox httpd -p 127.0.0.1:8080 -h /tmp/www',
    'sleep 1',
    '/tmp/busybox wget -q -O - http://127.0.0.1:8080/index.html',
    'echo HKOS_USABLE_OS_DONE'
)
$markers = @(
    '(?m)^HKOS_DOC_OK\s*$',
    '(?m)^HKOS_LAMP_LOCAL_200\s*$',
    '(?m)^HKOS_USABLE_OS_DONE\s*$'
)
Test-HkosBoot -Name 'usable-os' -Profile $Profile -Net -CpuModel max -Cpus 4 -MemoryMB 1536 -TimeoutSeconds $TimeoutSeconds -Commands $commands -Markers $markers
Write-Host 'PASS: test-usable-os.ps1'
