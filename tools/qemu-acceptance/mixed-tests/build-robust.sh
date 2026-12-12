#!/usr/bin/env bash
set -euo pipefail
D=$(cd "$(dirname "$0")" && pwd)
O=${1:-/tmp/hkos-robust}; mkdir -p "$O"
cc -O2 -static -pthread "$D/linux_robust.c" -o "$O/mixlinuxrobust"
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$D/windows_tls.c" -o "$O/windows_tls.obj"
cp "$D/kernel32.def" "$O/tls.def"
printf '%s\n' TlsAlloc TlsFree TlsSetValue TlsGetValue GetLastError SetLastError GetTickCount64 GetCurrentProcess GetCurrentThread GetCurrentProcessId GetProcessId GetThreadId GetProcessIdOfThread GetExitCodeProcess >> "$O/tls.def"
lld-link /lib /def:"$O/tls.def" /machine:x64 /out:"$O/kernel32.lib"
lld-link /subsystem:console /entry:mainCRTStartup /nodefaultlib /out:"$O/mixwintls.exe" "$O/windows_tls.obj" "$O/kernel32.lib"
