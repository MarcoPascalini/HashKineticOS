#!/usr/bin/env bash
set -euo pipefail
D=$(cd "$(dirname "$0")" && pwd)
O=${1:-/tmp/hkos-registers}; mkdir -p "$O"
cc -O2 -static -pthread "$D/linux_registers.c" -o "$O/mixlinuxregisters"
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$D/windows_registers.c" -o "$O/mixwinregisters.obj"
lld-link /lib /def:"$D/kernel32.def" /machine:x64 /out:"$O/kernel32.lib"
lld-link /subsystem:console /entry:mainCRTStartup /nodefaultlib /out:"$O/mixwinregisters.exe" "$O/mixwinregisters.obj" "$O/kernel32.lib"
