#!/usr/bin/env bash
set -euo pipefail
D=$(cd "$(dirname "$0")" && pwd)
O=${1:-/tmp/hkos-init}; mkdir -p "$O"
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$D/dependency_init.c" -o "$O/dependency_init.obj"
lld-link /dll /entry:DllMain /nodefaultlib /base:0x190000000 /out:"$O/hkosinit.dll" /implib:"$O/hkosinit.lib" "$O/dependency_init.obj"
lld-link /lib /def:"$D/kernel32.def" /machine:x64 /out:"$O/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$D/windows_dynamic.c" -o "$O/windows_init.obj"
lld-link /subsystem:console /entry:mainCRTStartup /nodefaultlib /out:"$O/mixwininit.exe" "$O/windows_init.obj" "$O/hkosinit.lib" "$O/kernel32.lib"
