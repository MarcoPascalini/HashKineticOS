__declspec(dllimport) int __cdecl answer(void);
__declspec(dllimport) void __stdcall ExitProcess(unsigned);
void mainCRTStartup(void) { ExitProcess(answer()==42?0:1); }
