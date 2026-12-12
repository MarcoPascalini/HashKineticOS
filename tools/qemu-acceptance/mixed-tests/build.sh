#!/usr/bin/env bash
set -euo pipefail
D=$(cd "$(dirname "$0")" && pwd)
O=${1:-/tmp/hkos-mixed}; mkdir -p "$O"
cc -O2 -static "$D/linux.c" -o "$O/mixlinux"
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$D/windows.c" -o "$O/mixwin.obj"
lld-link /lib /def:"$D/kernel32.def" /machine:x64 /out:"$O/kernel32.lib"
lld-link /subsystem:console /entry:mainCRTStartup /nodefaultlib /out:"$O/mixwin.exe" "$O/mixwin.obj" "$O/kernel32.lib"
cc -O2 -static -pthread "$D/linux_threads.c" -o "$O/mixlinuxthreads"
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$D/windows_threads.c" -o "$O/mixwinthreads.obj"
lld-link /subsystem:console /entry:mainCRTStartup /nodefaultlib /out:"$O/mixwinthreads.exe" "$O/mixwinthreads.obj" "$O/kernel32.lib"
