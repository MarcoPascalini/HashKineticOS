# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Build the freestanding x64 Windows secure wide-format probe using MSVC.
param([string]$ToolDirectory = $env:HKOS_MSVC_TOOLS)
$ErrorActionPreference = 'Stop'
if (!$ToolDirectory) { $cl = Get-Command cl.exe -ErrorAction Stop; $ToolDirectory = Split-Path -Parent $cl.Source }
$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root 'target\compatibility-tests'
New-Item -ItemType Directory -Force -Path $out | Out-Null
$src = Join-Path $root 'tools\qemu-acceptance\windows-tests'
$k = Join-Path $out 'wfmt-kernel32.lib'; $u = Join-Path $out 'wfmt-ucrt.lib'
$obj = Join-Path $out 'hkwfmt.obj'; $exe = Join-Path $out 'hkwfmt.exe'
& (Join-Path $ToolDirectory 'lib.exe') /nologo /machine:x64 "/def:$(Join-Path $src 'kernel32.def')" "/out:$k"
if ($LASTEXITCODE -ne 0) { throw 'Failed to build kernel32 import library.' }
& (Join-Path $ToolDirectory 'lib.exe') /nologo /machine:x64 "/def:$(Join-Path $src 'ucrt-probe.def')" "/out:$u"
if ($LASTEXITCODE -ne 0) { throw 'Failed to build UCRT import library.' }
& (Join-Path $ToolDirectory 'cl.exe') /nologo /c /O2 /GS- /Zl "/Fo$obj" (Join-Path $src 'hkwfmt.c')
if ($LASTEXITCODE -ne 0) { throw 'Failed to compile wide-format probe.' }
& (Join-Path $ToolDirectory 'link.exe') /nologo /nodefaultlib /subsystem:console /entry:mainCRTStartup "/out:$exe" $obj $k $u
if ($LASTEXITCODE -ne 0) { throw 'Failed to link wide-format probe.' }
Write-Output "Built $exe"
