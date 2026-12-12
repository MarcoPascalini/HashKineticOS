# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Build a freestanding x64 Windows memory API probe using MSVC.
param([string]$ToolDirectory = $env:HKOS_MSVC_TOOLS)
$ErrorActionPreference = 'Stop'
if (!$ToolDirectory) { $cl = Get-Command cl.exe -ErrorAction Stop; $ToolDirectory = Split-Path -Parent $cl.Source }
$root = Split-Path -Parent $PSScriptRoot; $out = Join-Path $root 'target\compatibility-tests'
New-Item -ItemType Directory -Force -Path $out | Out-Null
$src = Join-Path $root 'tools\qemu-acceptance\windows-tests'
$k = Join-Path $out 'rtl-kernel32.lib'; $n = Join-Path $out 'rtl-ntdll.lib'
$obj = Join-Path $out 'hkrtl.obj'; $exe = Join-Path $out 'hkrtl.exe'
& (Join-Path $ToolDirectory 'lib.exe') /nologo /machine:x64 "/def:$(Join-Path $src 'kernel32.def')" "/out:$k"
if ($LASTEXITCODE -ne 0) { throw 'Failed to build kernel32 import library.' }
& (Join-Path $ToolDirectory 'lib.exe') /nologo /machine:x64 "/def:$(Join-Path $src 'ntdll-probe.def')" "/out:$n"
if ($LASTEXITCODE -ne 0) { throw 'Failed to build ntdll import library.' }
& (Join-Path $ToolDirectory 'cl.exe') /nologo /c /O2 /GS- /Zl "/Fo$obj" (Join-Path $src 'hkrtl.c')
if ($LASTEXITCODE -ne 0) { throw 'Failed to compile memory API probe.' }
& (Join-Path $ToolDirectory 'link.exe') /nologo /nodefaultlib /subsystem:console /entry:mainCRTStartup "/out:$exe" $obj $k $n
if ($LASTEXITCODE -ne 0) { throw 'Failed to link memory API probe.' }
Write-Output "Built $exe"
