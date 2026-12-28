#!/usr/bin/env bash
set -euo pipefail
D=$(cd "$(dirname "$0")" && pwd)
O=${1:-/tmp/hkos-sync}; mkdir -p "$O"
cc -O2 -static -pthread "$D/linux_sync.c" -o "$O/mixlinuxsync"
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$D/windows_sync.c" -o "$O/windows_sync.obj"
cp "$D/kernel32.def" "$O/sync.def"
printf '%s\n' AcquireSRWLockExclusive ReleaseSRWLockExclusive WakeAllConditionVariable SleepConditionVariableSRW GetLastError GetCurrentProcess GetCurrentThread >> "$O/sync.def"
lld-link /lib /def:"$O/sync.def" /machine:x64 /out:"$O/kernel32.lib"
lld-link /subsystem:console /entry:mainCRTStartup /nodefaultlib /out:"$O/mixwinsync.exe" "$O/windows_sync.obj" "$O/kernel32.lib"
