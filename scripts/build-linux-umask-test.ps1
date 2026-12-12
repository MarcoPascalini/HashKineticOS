# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Builds a freestanding Linux syscall fixture with gcc in WSL.
param([string]$Distribution = 'Ubuntu')
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root 'target\compatibility-tests'
New-Item -ItemType Directory -Force -Path $out | Out-Null
$srcPath = (Join-Path $root 'tools\qemu-acceptance\linux-tests\umask.c').Replace('\','/')
$exePath = (Join-Path $out 'umask-test').Replace('\','/')
$src = (& wsl.exe -d $Distribution -- wslpath -a $srcPath | Out-String).Trim()
$exe = (& wsl.exe -d $Distribution -- wslpath -a $exePath | Out-String).Trim()
if (!$src -or !$exe) { throw 'WSL could not map the fixture paths.' }
& wsl.exe -d $Distribution -- gcc -nostdlib -static -fno-stack-protector -O2 '-Wl,-e,_start' -o $exe $src
if ($LASTEXITCODE -ne 0) { throw 'Linux umask fixture build failed.' }
Write-Output "Built $(Join-Path $out 'umask-test')"
