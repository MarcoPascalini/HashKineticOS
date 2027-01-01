param([string]$ToolDirectory=$env:HKOS_MSVC_TOOLS)
$ErrorActionPreference='Stop'
. ./scripts/hkos.ps1
if (!$ToolDirectory) {
    $ToolDirectory=(Get-ChildItem 'C:\Program Files*\Microsoft Visual Studio\*\*\VC\Tools\MSVC\*\bin\Hostx64\x64\cl.exe' | Sort-Object FullName | Select-Object -Last 1).DirectoryName
}
$esp='build/search80-esp'
New-Item -ItemType Directory -Force "$esp/plugins" | Out-Null
@"
LIBRARY kernel32.dll
EXPORTS
SetDefaultDllDirectories
SetDllDirectoryW
LoadLibraryA
LoadLibraryExA
GetProcAddress
ExitProcess
GetLastError
SetLastError
FlsAlloc
FlsSetValue
FlsGetValue2
"@ | Set-Content build/search80.def -Encoding ascii
@"
typedef unsigned long DWORD;
__declspec(dllimport) int SetDefaultDllDirectories(DWORD);
__declspec(dllimport) int SetDllDirectoryW(const unsigned short*);
__declspec(dllimport) void *LoadLibraryA(const char*);
__declspec(dllimport) void *LoadLibraryExA(const char*,void*,DWORD);
__declspec(dllimport) void *GetProcAddress(void*,const char*);
__declspec(dllimport) void ExitProcess(DWORD);
__declspec(dllimport) DWORD GetLastError(void);
__declspec(dllimport) void SetLastError(DWORD);
__declspec(dllimport) DWORD FlsAlloc(void*);
__declspec(dllimport) int FlsSetValue(DWORD,void*);
__declspec(dllimport) void *FlsGetValue2(DWORD);
void mainCRTStartup(void) {
    DWORD k=FlsAlloc(0);
    if(k==0xffffffff || !FlsSetValue(k,(void*)42)) ExitProcess(10);
    SetLastError(123);
    if(FlsGetValue2(k)!=(void*)42 || GetLastError()!=123) ExitProcess(11);
    if(SetDefaultDllDirectories(0) || GetLastError()!=87) ExitProcess(12);
    if(!SetDllDirectoryW(L"C:/mnt/disk0p1/plugins")) ExitProcess(13);
    if(!SetDefaultDllDirectories(0x200) || LoadLibraryA("addon.dll")) ExitProcess(14);
    if(!SetDefaultDllDirectories(0x400)) ExitProcess(15);
    if(LoadLibraryExA("addon.dll",0,0x200)) ExitProcess(16);
    if(!SetDllDirectoryW(0) || LoadLibraryA("addon.dll")) ExitProcess(17);
    if(!SetDllDirectoryW(L"C:/mnt/disk0p1/plugins")) ExitProcess(18);
    void *h=LoadLibraryA("addon.dll");
    if(!h) ExitProcess(19);
    int (*fn)(void)=(int(*)(void))GetProcAddress(h,"answer");
    if(!fn || fn()!=42) ExitProcess(20);
    ExitProcess(0);
}
"@ | Set-Content build/search80.c -Encoding ascii
'int __declspec(dllexport) answer(void){return 42;}' | Set-Content build/addon80.c -Encoding ascii
& "$ToolDirectory/lib.exe" /nologo /machine:x64 /def:build/search80.def /out:build/search80.lib
if ($LASTEXITCODE) {throw 'import library failed'}
& "$ToolDirectory/cl.exe" /nologo /c /GS- /Zl /Fo:build\ build/search80.c build/addon80.c
if ($LASTEXITCODE) {throw 'probe compilation failed'}
& "$ToolDirectory/link.exe" /nologo /nodefaultlib /dll /noentry /dynamicbase /out:$esp/plugins/addon.dll build/addon80.obj
if ($LASTEXITCODE) {throw 'DLL link failed'}
& "$ToolDirectory/link.exe" /nologo /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:$esp/search80.exe build/search80.obj build/search80.lib
if ($LASTEXITCODE) {throw 'EXE link failed'}
Test-HkosBoot -Name search80 -Profile debug -CpuModel max -Cpus 2 -MemoryMB 1536 -TimeoutSeconds 160 -Commands @('/mnt/disk0p1/search80.exe','echo SEARCH_DONE') -Markers @('name=search80\.exe code=0\b','(?m)^SEARCH_DONE\s*$') -FailurePattern 'HKOS_USER_FAULT|HKOS_KERNEL_FAULT|HKOS_WIN_UNIMPLEMENTED|HKOS_PROCESS_EXIT .*code=(?!0\b)'
