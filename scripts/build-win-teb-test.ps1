# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
# Build the freestanding x64 Windows TEB probe with the MSVC compiler and linker.
param([string]$ToolDirectory = $env:HKOS_MSVC_TOOLS)
$ErrorActionPreference = 'Stop'
if (!$ToolDirectory) { $cl = Get-Command cl.exe -ErrorAction Stop; $ToolDirectory = Split-Path -Parent $cl.Source }
$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root 'target\compatibility-tests'
New-Item -ItemType Directory -Force -Path $out | Out-Null
$def = Join-Path $root 'tools\qemu-acceptance\windows-tests\kernel32.def'
$source = Join-Path $root 'tools\qemu-acceptance\windows-tests\hkteb.c'
$library = Join-Path $out 'hkteb-kernel32.lib'
$object = Join-Path $out 'hkteb.obj'
$program = Join-Path $out 'hkteb.exe'
& (Join-Path $ToolDirectory 'lib.exe') /nologo /machine:x64 "/def:$def" "/out:$library"
if ($LASTEXITCODE -ne 0) { throw 'Failed to build the probe import library.' }
& (Join-Path $ToolDirectory 'cl.exe') /nologo /c /O2 /GS- /Zl "/Fo$object" $source
if ($LASTEXITCODE -ne 0) { throw 'Failed to compile the TEB probe.' }
& (Join-Path $ToolDirectory 'link.exe') /nologo /nodefaultlib /subsystem:console /entry:mainCRTStartup "/out:$program" $object $library
if ($LASTEXITCODE -ne 0) { throw 'Failed to link the TEB probe.' }
Write-Output "Built $program"
