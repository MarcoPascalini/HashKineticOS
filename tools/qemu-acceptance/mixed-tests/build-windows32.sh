#!/usr/bin/env bash
set -euo pipefail
D=$(cd "$(dirname "$0")" && pwd)
O=${1:-/tmp/hkos-windows32}; mkdir -p "$O"
cat > "$O/kernel32.def" <<'DEF'
LIBRARY kernel32.dll
EXPORTS
_ExitProcess@4
_GetStdHandle@4
_WriteFile@20
_VirtualAlloc@16
_VirtualFree@12
_GetProcessHeap@0
_HeapAlloc@12
_HeapFree@12
_TlsAlloc@0
_TlsFree@4
_TlsGetValue@4
_TlsSetValue@8
_GetLastError@0
_HeapValidate@12
_GetProcessId@4
_CreateThread@24
_ExitThread@4
_SetLastError@4
_GetCurrentThreadId@0
_Sleep@4
_FlsAlloc@4
_FlsFree@4
_FlsGetValue@4
_FlsSetValue@8
_GetCommandLineW@0
_GetCurrentThreadStackLimits@8
_WaitForSingleObject@8
_GetExitCodeThread@8
_CloseHandle@4
_DuplicateHandle@28
_GetEnvironmentStringsW@0
_FreeEnvironmentStringsW@4
_GetStartupInfoW@4
_GetCurrentDirectoryW@8
_GetThreadId@4
DEF
lld-link /lib /machine:x86 /def:"$O/kernel32.def" /out:"$O/kernel32.lib"
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$D/windows32.c" -o "$O/windows32.obj"
lld-link /machine:x86 /subsystem:console /entry:mainCRTStartup /nodefaultlib /safeseh:no /out:"$O/mixwin32.exe" "$O/windows32.obj" "$O/kernel32.lib"
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$D/windows32_memory.c" -o "$O/windows32_memory.obj"
lld-link /machine:x86 /subsystem:console /entry:mainCRTStartup /nodefaultlib /safeseh:no /out:"$O/mixwin32memory.exe" "$O/windows32_memory.obj" "$O/kernel32.lib"
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$D/windows32_tls.c" -o "$O/windows32_tls.obj"
lld-link /machine:x86 /subsystem:console /entry:mainCRTStartup /nodefaultlib /safeseh:no /out:"$O/mixwin32tls.exe" "$O/windows32_tls.obj" "$O/kernel32.lib"
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$D/windows32_fs.c" -o "$O/windows32_fs.obj"
lld-link /machine:x86 /subsystem:console /entry:mainCRTStartup /nodefaultlib /safeseh:no /out:"$O/mixwin32fs.exe" "$O/windows32_fs.obj" "$O/kernel32.lib"
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$D/windows32_dependency.c" -o "$O/windows32_dependency.obj"
lld-link /dll /machine:x86 /entry:DllMain@12 /nodefaultlib /safeseh:no /base:0x10000000 /out:"$O/hkos32dep.dll" /implib:"$O/hkos32dep.lib" "$O/windows32_dependency.obj"
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$D/windows32_dll.c" -o "$O/windows32_dll.obj"
lld-link /machine:x86 /subsystem:console /entry:mainCRTStartup /nodefaultlib /safeseh:no /out:"$O/mixwin32dll.exe" "$O/windows32_dll.obj" "$O/hkos32dep.lib" "$O/kernel32.lib"
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$D/windows32_peb.c" -o "$O/windows32_peb.obj"
lld-link /machine:x86 /subsystem:console /entry:mainCRTStartup /nodefaultlib /safeseh:no /out:"$O/mixwin32peb.exe" "$O/windows32_peb.obj" "$O/kernel32.lib"
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$D/windows32_threads.c" -o "$O/windows32_threads.obj"
lld-link /machine:x86 /subsystem:console /entry:mainCRTStartup /nodefaultlib /safeseh:no /out:"$O/mixwin32threads.exe" "$O/windows32_threads.obj" "$O/kernel32.lib"
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$D/windows32_tebtls.c" -o "$O/windows32_tebtls.obj"
lld-link /machine:x86 /subsystem:console /entry:mainCRTStartup /nodefaultlib /safeseh:no /out:"$O/mixwin32tebtls.exe" "$O/windows32_tebtls.obj" "$O/kernel32.lib"
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$D/windows32_fls.c" -o "$O/windows32_fls.obj"
lld-link /machine:x86 /subsystem:console /entry:mainCRTStartup /nodefaultlib /safeseh:no /out:"$O/mixwin32fls.exe" "$O/windows32_fls.obj" "$O/kernel32.lib"
