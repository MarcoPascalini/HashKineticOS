typedef unsigned U;
#define API __declspec(dllimport)
API void __stdcall ExitProcess(U);
API U __stdcall TlsAlloc(void);
API int __stdcall TlsFree(U);
API void* __stdcall TlsGetValue(U);
API int __stdcall TlsSetValue(U,void*);
API U __stdcall GetLastError(void);
void mainCRTStartup(void){U a=TlsAlloc(),b=TlsAlloc();if(a==~0u||b==~0u||a==b)ExitProcess(1);if(TlsGetValue(a)||GetLastError())ExitProcess(2);if(!TlsSetValue(a,(void*)123)||TlsGetValue(a)!=(void*)123||TlsGetValue(b))ExitProcess(3);if(!TlsFree(a)||TlsGetValue(a)||GetLastError()!=87)ExitProcess(4);if(TlsAlloc()!=a||TlsGetValue(a)||GetLastError())ExitProcess(5);ExitProcess(0);}
