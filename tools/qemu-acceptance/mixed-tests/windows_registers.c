#define API __declspec(dllimport)
typedef unsigned long DWORD;
typedef void *HANDLE;
API HANDLE CreateThread(void*,unsigned long long,DWORD (*)(void*),void*,DWORD,DWORD*);
API DWORD WaitForMultipleObjects(DWORD,const HANDLE*,int,DWORD);
API int GetExitCodeThread(HANDLE,DWORD*);
API int CloseHandle(HANDLE);
API void Sleep(DWORD);
API void ExitProcess(DWORD);
API HANDLE GetStdHandle(DWORD);
API int WriteFile(HANDLE,const void*,DWORD,DWORD*,void*);
static unsigned long long teb(void) { unsigned long long v; __asm__ volatile("movq %%gs:0x30,%0":"=r"(v)::"memory"); return v; }
static DWORD worker(void *arg) {
    unsigned long long base=teb();
    if(!base||base==*(unsigned long long*)arg) return 1;
    for(int i=0;i<60;i++){ Sleep(50); if(teb()!=base) return 2; }
    return 0;
}
void mainCRTStartup(void) {
    unsigned long long parent=teb(); DWORD n=0,c=0; HANDLE h[2];
    h[0]=CreateThread(0,0,worker,&parent,0,0); h[1]=CreateThread(0,0,worker,&parent,0,0);
    if(!parent||!h[0]||!h[1]||WaitForMultipleObjects(2,h,1,10000)!=0) ExitProcess(1);
    for(int i=0;i<2;i++) if(!GetExitCodeThread(h[i],&c)||c||!CloseHandle(h[i])) ExitProcess(2);
    if(teb()!=parent||!WriteFile(GetStdHandle((DWORD)-11),"WIN_REGISTERS PASS\n",19,&n,0)||n!=19) ExitProcess(3);
    ExitProcess(0);
}
