#define API __declspec(dllimport)
typedef unsigned long DWORD;
typedef void *HANDLE;
API HANDLE CreateThread(void*,unsigned long long,DWORD (*)(void*),void*,DWORD,DWORD*);
API DWORD WaitForMultipleObjects(DWORD,const HANDLE*,int,DWORD);
API int GetExitCodeThread(HANDLE,DWORD*);
API int CloseHandle(HANDLE);
API DWORD GetCurrentThreadId(void);
API void Sleep(DWORD);
API void ExitThread(DWORD);
API void ExitProcess(DWORD);
API HANDLE GetStdHandle(DWORD);
API int WriteFile(HANDLE,const void*,DWORD,DWORD*,void*);
static DWORD worker(void *arg) {
    DWORD parent=*(DWORD*)arg;
    if(GetCurrentThreadId()==parent) return 99;
    Sleep(2000); return 42;
}
static DWORD worker2(void *arg) {
    if(GetCurrentThreadId()==*(DWORD*)arg) return 98;
    Sleep(2500); ExitThread(43); return 97;
}
void mainCRTStartup(void) {
    DWORD parent=GetCurrentThreadId(), ids[2]={0,0}, codes[2]={0,0}, n=0;
    HANDLE h[2];
    h[0]=CreateThread(0,0,worker,&parent,0,&ids[0]);
    h[1]=CreateThread(0,0,worker2,&parent,0,&ids[1]);
    if(!h[0]||!h[1]||!ids[0]||!ids[1]||ids[0]==ids[1]) ExitProcess(1);
    if(WaitForMultipleObjects(2,h,1,10000)!=0) ExitProcess(2);
    if(!GetExitCodeThread(h[0],&codes[0])||!GetExitCodeThread(h[1],&codes[1])||codes[0]!=42||codes[1]!=43) ExitProcess(3);
    if(!CloseHandle(h[0])||!CloseHandle(h[1])) ExitProcess(4);
    if(!WriteFile(GetStdHandle((DWORD)-11),"WIN_THREADS PASS\n",17,&n,0)||n!=17) ExitProcess(5);
    ExitProcess(0);
}
