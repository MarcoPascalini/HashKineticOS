#!/usr/bin/env bash
set -euo pipefail
D=$(cd "$(dirname "$0")" && pwd)
O=${1:-/tmp/hkos-runtime-init}; mkdir -p "$O"
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$D/dependency_runtime.c" -o "$O/dependency_runtime.obj"
lld-link /dll /entry:DllMain /nodefaultlib /base:0x1a0000000 /out:"$O/hkosruntime.dll" "$O/dependency_runtime.obj"
cp "$D/kernel32.def" "$O/runtime-kernel32.def"
printf '\nLoadLibraryA\nGetProcAddress\n' >> "$O/runtime-kernel32.def"
lld-link /lib /def:"$O/runtime-kernel32.def" /machine:x64 /out:"$O/runtime-kernel32.lib"
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$D/windows_runtime_init.c" -o "$O/windows_runtime_init.obj"
lld-link /subsystem:console /entry:mainCRTStartup /nodefaultlib /out:"$O/mixwinruntime.exe" "$O/windows_runtime_init.obj" "$O/runtime-kernel32.lib"
