/* Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you. */
/* Calls the secure wide UCRT API through a real x64 import and Windows va_list layout. */
typedef unsigned long DWORD; typedef void *HANDLE; typedef unsigned short WCHAR; typedef unsigned long long U64;
__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) int __stdcall WriteConsoleA(HANDLE,const void *,DWORD,DWORD *,void *);
__declspec(dllimport) int __cdecl __stdio_common_vsnwprintf_s(U64,WCHAR *,U64,U64,const WCHAR *,void *,void *);
static void put(const char *s,DWORD n) { DWORD w; WriteConsoleA(GetStdHandle((DWORD)-11),s,n,&w,0); }
int mainCRTStartup(void) {
    WCHAR b[16]; U64 args[1]={42};
    const WCHAR fmt[]={'%','d',0};
    int ok=__stdio_common_vsnwprintf_s(0,b,16,15,fmt,0,args)==2 && b[0]=='4' && b[1]=='2' && !b[2];
    ok &= __stdio_common_vsnwprintf_s(0,b,2,(U64)-1,fmt,0,args)==-1 && b[0]=='4' && !b[1];
    ok &= __stdio_common_vsnwprintf_s(0,b,2,2,fmt,0,args)==-1 && !b[0];
    ok &= __stdio_common_vsnwprintf_s(0,0,0,0,fmt,0,args)==0;
    b[0]='x'; ok &= __stdio_common_vsnwprintf_s(0,b,16,15,fmt,0,(void *)1)==-1 && !b[0];
    { const WCHAR unsupported[]={'%','l','s',0}; b[0]='x'; ok &= __stdio_common_vsnwprintf_s(0,b,16,15,unsupported,0,args)==-1 && !b[0]; }
    if(ok){put("WFMT OK\n",8);return 0;} put("WFMT BAD\n",9);return 1;
}
