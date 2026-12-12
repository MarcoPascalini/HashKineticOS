__declspec(dllimport) unsigned long long GetTickCount64(void);
__declspec(dllimport) void *LoadLibraryA(const char *);
__declspec(dllimport) void *GetProcAddress(void *,const char *);
__declspec(dllimport) void ExitProcess(unsigned);
__declspec(dllimport) void *GetStdHandle(unsigned long);
__declspec(dllimport) int WriteFile(void *,const void *,unsigned long,unsigned long *,void *);
typedef int (*answer_fn)(int);
void mainCRTStartup(void) {
    void *h=LoadLibraryA("hkosruntime.dll");
    if (!h) ExitProcess(1);
    answer_fn answer=(answer_fn)GetProcAddress(h,"hkos_answer");
    if (!answer || answer(25)!=42) ExitProcess(2);
    if (LoadLibraryA("hkosruntime.dll")!=h || answer(25)!=42) ExitProcess(3);
    unsigned long long start=GetTickCount64(); volatile unsigned long x=1;
    while(GetTickCount64()-start<3000) { for(unsigned i=0;i<10000;i++) x=x*1664525u+1013904223u; }
    unsigned long n=0;
    if (!WriteFile(GetStdHandle((unsigned long)-11),"WIN_RUNTIME_INIT PASS\n",22,&n,0)||n!=22) ExitProcess(4);
    ExitProcess(0);
}
