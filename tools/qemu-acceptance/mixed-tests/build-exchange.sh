#!/usr/bin/env bash
set -euo pipefail
D=$(cd "$(dirname "$0")" && pwd)
O=${1:-/tmp/hkos-exchange}; mkdir -p "$O"
cc -O2 -static "$D/linux_exchange.c" -o "$O/mixlinuxexchange"
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$D/windows_exchange.c" -o "$O/windows_exchange.obj"
printf 'LIBRARY KERNEL32.dll\nEXPORTS\nCreateFileA\nWriteFile\nReadFile\nCloseHandle\nGetTickCount64\nExitProcess\nGetFileAttributesA\nGetFileAttributesExA\nGetFileSizeEx\nGetLastError\nGetFullPathNameA\nGetModuleFileNameA\nGetTempPathA\nGetLogicalDrives\nGetDiskFreeSpaceExA\n' > "$O/exchange.def"
lld-link /lib /def:"$O/exchange.def" /machine:x64 /out:"$O/exchange.lib"
lld-link /subsystem:console /entry:mainCRTStartup /nodefaultlib /out:"$O/mixwinexchange.exe" "$O/windows_exchange.obj" "$O/exchange.lib"
