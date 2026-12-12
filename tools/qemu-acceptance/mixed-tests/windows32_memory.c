typedef unsigned U;
__declspec(dllimport) void __stdcall ExitProcess(U);
__declspec(dllimport) void* __stdcall VirtualAlloc(void*,U,U,U);
__declspec(dllimport) int __stdcall VirtualFree(void*,U,U);
__declspec(dllimport) void* __stdcall GetProcessHeap(void);
__declspec(dllimport) void* __stdcall HeapAlloc(void*,U,U);
__declspec(dllimport) int __stdcall HeapFree(void*,U,void*);
void mainCRTStartup(void){volatile unsigned *p=VirtualAlloc(0,4096,0x3000,4);if(!p||*p)ExitProcess(1);*p=123;if(*p!=123||!VirtualFree((void*)p,0,0x8000))ExitProcess(2);void*h=GetProcessHeap();volatile unsigned*q=HeapAlloc(h,8,32);if(!q||*q)ExitProcess(3);*q=42;if(!HeapFree(h,0,(void*)q))ExitProcess(4);ExitProcess(0);}
