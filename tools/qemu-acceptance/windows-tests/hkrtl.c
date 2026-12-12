/* Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you. */
/* Exercises imported ntdll memory APIs, including overlapping copies over 64 KiB. */
typedef unsigned long DWORD; typedef void *HANDLE; typedef unsigned long long SIZE;
__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) int __stdcall WriteConsoleA(HANDLE,const void *,DWORD,DWORD *,void *);
__declspec(dllimport) void __stdcall RtlMoveMemory(void *,const void *,SIZE);
__declspec(dllimport) void __stdcall RtlCopyMemory(void *,const void *,SIZE);
__declspec(dllimport) void __stdcall RtlFillMemory(void *,SIZE,unsigned char);
__declspec(dllimport) void __stdcall RtlZeroMemory(void *,SIZE);
static volatile unsigned char data[70016], other[32];
static void put(const char *s,DWORD n) { DWORD w; WriteConsoleA(GetStdHandle((DWORD)-11),s,n,&w,0); }
int mainCRTStartup(void) {
    int ok=1;
    for (unsigned i=0;i<70000;i++) data[i]=(unsigned char)(i*7);
    RtlMoveMemory((void *)(data+3),(const void *)data,70000);
    for (unsigned i=0;i<70000;i++) if(data[i+3]!=(unsigned char)(i*7)) ok=0;
    RtlMoveMemory((void *)data,(const void *)(data+3),70000);
    for (unsigned i=0;i<70000;i++) if(data[i]!=(unsigned char)(i*7)) ok=0;
    RtlFillMemory((void *)other,32,0x5a); for(int i=0;i<32;i++) if(other[i]!=0x5a) ok=0;
    RtlCopyMemory((void *)other,(const void *)data,16); for(int i=0;i<16;i++) if(other[i]!=(unsigned char)(i*7)) ok=0;
    RtlZeroMemory((void *)other,32); for(int i=0;i<32;i++) if(other[i]) ok=0;
    if(ok){put("RTL MEMORY OK\n",14);return 0;} put("RTL MEMORY BAD\n",15);return 1;
}
