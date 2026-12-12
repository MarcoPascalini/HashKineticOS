#!/usr/bin/env bash
set -euo pipefail
D=$(cd "$(dirname "$0")" && pwd)
O=${1:-/tmp/hkos-dynamic}; mkdir -p "$O"
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$D/dependency.c" -o "$O/dependency.obj"
lld-link /dll /noentry /nodefaultlib /base:0x180000000 /out:"$O/hkosdep.dll" /implib:"$O/hkosdep.lib" "$O/dependency.obj"
lld-link /lib /def:"$D/kernel32.def" /machine:x64 /out:"$O/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$D/windows_dynamic.c" -o "$O/windows_dynamic.obj"
lld-link /subsystem:console /entry:mainCRTStartup /nodefaultlib /out:"$O/mixwindynamic.exe" "$O/windows_dynamic.obj" "$O/hkosdep.lib" "$O/kernel32.lib"
cc -O2 "$D/linux_dynamic.c" -ldl -o "$O/mixlinuxdynamic"
